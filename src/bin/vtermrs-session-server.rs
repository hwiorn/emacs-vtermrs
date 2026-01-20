//! vtermrs-session-server: Session management server for vtermrs
//!
//! This server manages terminal sessions independently of Emacs,
//! allowing sessions to survive Emacs crashes and be shared across
//! multiple Emacs instances.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

/// IPC message types
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
enum ClientMessage {
    Create {
        shell: String,
        args: Vec<String>,
        cwd: String,
        env: HashMap<String, String>,
        rows: u16,
        cols: u16,
    },
    Attach {
        session_id: String,
        force: bool,
    },
    Detach {
        session_id: String,
    },
    Input {
        session_id: String,
        data: Vec<u8>,
    },
    Resize {
        session_id: String,
        rows: u16,
        cols: u16,
    },
    List,
    Kill {
        session_id: String,
    },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
enum ServerMessage {
    Created {
        session_id: String,
    },
    Attached {
        session_id: String,
        rows: u16,
        cols: u16,
    },
    Output {
        session_id: String,
        data: Vec<u8>,
    },
    Event {
        session_id: String,
        event: String,
    },
    Sessions {
        sessions: Vec<SessionInfo>,
    },
    Error {
        code: String,
        message: String,
    },
    Ok,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionInfo {
    id: String,
    shell: String,
    cwd: String,
    title: String,
    created: String,
    last_attached: Option<String>,
    attached_clients: usize,
    alive: bool,
}

/// Session state
struct Session {
    id: String,
    shell: String,
    cwd: String,
    title: String,
    created: chrono::DateTime<chrono::Utc>,
    last_attached: Option<chrono::DateTime<chrono::Utc>>,
    attached_clients: Vec<String>,
    // TODO: Add PTY and backend here
}

impl Session {
    fn new(id: String, shell: String, cwd: String) -> Self {
        Self {
            id,
            shell,
            cwd,
            title: String::new(),
            created: chrono::Utc::now(),
            last_attached: None,
            attached_clients: Vec::new(),
        }
    }

    fn to_info(&self) -> SessionInfo {
        SessionInfo {
            id: self.id.clone(),
            shell: self.shell.clone(),
            cwd: self.cwd.clone(),
            title: self.title.clone(),
            created: self.created.to_rfc3339(),
            last_attached: self.last_attached.map(|t| t.to_rfc3339()),
            attached_clients: self.attached_clients.len(),
            alive: true, // TODO: Check actual process state
        }
    }
}

/// Server state
struct Server {
    sessions: Arc<Mutex<HashMap<String, Session>>>,
    socket_path: PathBuf,
}

impl Server {
    fn new(socket_path: PathBuf) -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            socket_path,
        }
    }

    fn handle_client(&self, mut stream: UnixStream) -> Result<()> {
        let peer_addr = stream
            .peer_addr()
            .ok()
            .and_then(|addr| addr.as_pathname().map(|p| p.to_string_lossy().to_string()))
            .unwrap_or_else(|| "unknown".to_string());

        eprintln!("[vtermrs-server] Client connected: {}", peer_addr);

        let mut reader = BufReader::new(stream.try_clone()?);
        let mut line = String::new();

        loop {
            line.clear();
            let n = reader.read_line(&mut line)?;
            if n == 0 {
                eprintln!("[vtermrs-server] Client disconnected: {}", peer_addr);
                break;
            }

            let msg: ClientMessage = match serde_json::from_str(&line) {
                Ok(msg) => msg,
                Err(e) => {
                    eprintln!("[vtermrs-server] Invalid message: {}", e);
                    let error = ServerMessage::Error {
                        code: "INVALID_MESSAGE".to_string(),
                        message: format!("Failed to parse message: {}", e),
                    };
                    self.send_message(&mut stream, &error)?;
                    continue;
                }
            };

            let response = self.handle_message(msg, &peer_addr)?;
            self.send_message(&mut stream, &response)?;
        }

        Ok(())
    }

    fn handle_message(&self, msg: ClientMessage, client_id: &str) -> Result<ServerMessage> {
        match msg {
            ClientMessage::Create { shell, cwd, .. } => {
                let session_id = format!("session-{}", uuid::Uuid::new_v4());
                let session = Session::new(session_id.clone(), shell, cwd);

                let mut sessions = self.sessions.lock().unwrap();
                sessions.insert(session_id.clone(), session);

                eprintln!("[vtermrs-server] Created session: {}", session_id);
                Ok(ServerMessage::Created { session_id })
            }
            ClientMessage::Attach { session_id, force } => {
                let mut sessions = self.sessions.lock().unwrap();
                if let Some(session) = sessions.get_mut(&session_id) {
                    if !force && !session.attached_clients.is_empty() {
                        return Ok(ServerMessage::Error {
                            code: "ALREADY_ATTACHED".to_string(),
                            message: "Session already has attached clients".to_string(),
                        });
                    }

                    session.attached_clients.push(client_id.to_string());
                    session.last_attached = Some(chrono::Utc::now());

                    eprintln!("[vtermrs-server] Attached to session: {}", session_id);
                    Ok(ServerMessage::Attached {
                        session_id,
                        rows: 24, // TODO: Get from actual PTY
                        cols: 80,
                    })
                } else {
                    Ok(ServerMessage::Error {
                        code: "SESSION_NOT_FOUND".to_string(),
                        message: format!("Session {} does not exist", session_id),
                    })
                }
            }
            ClientMessage::Detach { session_id } => {
                let mut sessions = self.sessions.lock().unwrap();
                if let Some(session) = sessions.get_mut(&session_id) {
                    session.attached_clients.retain(|c| c != client_id);
                    eprintln!("[vtermrs-server] Detached from session: {}", session_id);
                    Ok(ServerMessage::Ok)
                } else {
                    Ok(ServerMessage::Error {
                        code: "SESSION_NOT_FOUND".to_string(),
                        message: format!("Session {} does not exist", session_id),
                    })
                }
            }
            ClientMessage::List => {
                let sessions = self.sessions.lock().unwrap();
                let session_list: Vec<SessionInfo> =
                    sessions.values().map(|s| s.to_info()).collect();

                Ok(ServerMessage::Sessions {
                    sessions: session_list,
                })
            }
            ClientMessage::Kill { session_id } => {
                let mut sessions = self.sessions.lock().unwrap();
                if sessions.remove(&session_id).is_some() {
                    eprintln!("[vtermrs-server] Killed session: {}", session_id);
                    Ok(ServerMessage::Ok)
                } else {
                    Ok(ServerMessage::Error {
                        code: "SESSION_NOT_FOUND".to_string(),
                        message: format!("Session {} does not exist", session_id),
                    })
                }
            }
            ClientMessage::Input { session_id, data } => {
                // TODO: Forward input to PTY
                eprintln!(
                    "[vtermrs-server] Input for session {}: {} bytes",
                    session_id,
                    data.len()
                );
                Ok(ServerMessage::Ok)
            }
            ClientMessage::Resize {
                session_id,
                rows,
                cols,
            } => {
                // TODO: Resize PTY
                eprintln!(
                    "[vtermrs-server] Resize session {}: {}x{}",
                    session_id, rows, cols
                );
                Ok(ServerMessage::Ok)
            }
        }
    }

    fn send_message(&self, stream: &mut UnixStream, msg: &ServerMessage) -> Result<()> {
        let json = serde_json::to_string(msg)?;
        stream.write_all(json.as_bytes())?;
        stream.write_all(b"\n")?;
        stream.flush()?;
        Ok(())
    }

    fn run(&self) -> Result<()> {
        // Remove old socket if exists
        if self.socket_path.exists() {
            std::fs::remove_file(&self.socket_path).context("Failed to remove old socket")?;
        }

        let listener =
            UnixListener::bind(&self.socket_path).context("Failed to bind Unix socket")?;

        eprintln!(
            "[vtermrs-server] Listening on: {}",
            self.socket_path.display()
        );
        eprintln!("[vtermrs-server] Server started successfully");

        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let server = Server {
                        sessions: Arc::clone(&self.sessions),
                        socket_path: self.socket_path.clone(),
                    };

                    thread::spawn(move || {
                        if let Err(e) = server.handle_client(stream) {
                            eprintln!("[vtermrs-server] Client error: {}", e);
                        }
                    });
                }
                Err(e) => {
                    eprintln!("[vtermrs-server] Connection error: {}", e);
                }
            }
        }

        Ok(())
    }
}

fn get_socket_path() -> PathBuf {
    let username = std::env::var("USER").unwrap_or_else(|_| "unknown".to_string());
    let socket_name = format!("vtermrs-{}.sock", username);
    std::env::temp_dir().join(socket_name)
}

fn main() -> Result<()> {
    eprintln!("[vtermrs-server] Starting vtermrs session server...");

    let socket_path = get_socket_path();
    let server = Server::new(socket_path);

    // Handle Ctrl+C gracefully
    let socket_path_clone = server.socket_path.clone();
    ctrlc::set_handler(move || {
        eprintln!("\n[vtermrs-server] Shutting down...");
        let _ = std::fs::remove_file(&socket_path_clone);
        std::process::exit(0);
    })
    .context("Failed to set Ctrl+C handler")?;

    server.run()
}
