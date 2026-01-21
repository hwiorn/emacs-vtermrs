//! vtermrs: tmux-like terminal session manager
//!
//! Usage:
//!   vtermrs              # Create new session and attach interactively
//!   vtermrs -d           # Start server in daemon mode
//!   vtermrs ls           # List all sessions
//!   vtermrs a [session]  # Attach to session (or most recent)
//!   vtermrs attach [session]
//!   vtermrs kill <session>
//!   vtermrs new          # Create new session and attach

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use portable_pty::{CommandBuilder, PtySize};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

// Import from the library crate
use emacs_vtermrs::backend::wezterm::WeztermBackend;
use emacs_vtermrs::backend::{Cell, CellAttrs, Color, VtBackend};
use emacs_vtermrs::event::TermEvent;
use emacs_vtermrs::osc_interceptor::OscInterceptor;
use emacs_vtermrs::scrollback::RingScrollback;

#[derive(Parser)]
#[command(name = "vtermrs")]
#[command(about = "tmux-like terminal session manager for Emacs vtermrs")]
#[command(version)]
struct Cli {
    /// Run server in daemon mode (background)
    #[arg(short = 'd', long = "daemon")]
    daemon: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// List all sessions
    #[command(visible_alias = "ls")]
    List,

    /// Attach to an existing session
    #[command(visible_alias = "a")]
    Attach {
        /// Session ID or name to attach (defaults to most recent)
        session: Option<String>,

        /// Force attach even if session has other clients
        #[arg(short, long)]
        force: bool,
    },

    /// Create a new session
    New {
        /// Session name (defaults to numeric ID)
        #[arg(short, long)]
        name: Option<String>,

        /// Shell to use (defaults to $SHELL or /bin/sh)
        #[arg(short, long)]
        shell: Option<String>,

        /// Working directory
        #[arg(short = 'c', long)]
        cwd: Option<String>,

        /// Don't attach after creating
        #[arg(short = 'd', long)]
        detached: bool,
    },

    /// Kill a session
    Kill {
        /// Session ID or name to kill
        session: String,
    },

    /// Start server (foreground)
    Server,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
enum ClientMessage {
    Create {
        name: Option<String>,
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
    Ping,
}

/// Serializable cell attributes for Frame protocol
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
struct SerializableCellAttrs {
    #[serde(rename = "B", skip_serializing_if = "is_false")]
    bold: bool,
    #[serde(rename = "I", skip_serializing_if = "is_false")]
    italic: bool,
    #[serde(rename = "U", skip_serializing_if = "is_false")]
    underline: bool,
    #[serde(rename = "K", skip_serializing_if = "is_false")]
    blink: bool,
    #[serde(rename = "R", skip_serializing_if = "is_false")]
    reverse: bool,
    #[serde(rename = "S", skip_serializing_if = "is_false")]
    strikethrough: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl From<CellAttrs> for SerializableCellAttrs {
    fn from(attrs: CellAttrs) -> Self {
        Self {
            bold: attrs.contains(CellAttrs::BOLD),
            italic: attrs.contains(CellAttrs::ITALIC),
            underline: attrs.contains(CellAttrs::UNDERLINE),
            blink: attrs.contains(CellAttrs::BLINK),
            reverse: attrs.contains(CellAttrs::REVERSE),
            strikethrough: attrs.contains(CellAttrs::STRIKE),
        }
    }
}

/// Serializable color for Frame protocol
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(tag = "t")]
enum SerializableColor {
    #[serde(rename = "D")]
    Default,
    #[serde(rename = "I")]
    Indexed {
        #[serde(rename = "i")]
        index: u8,
    },
    #[serde(rename = "R")]
    Rgb { r: u8, g: u8, b: u8 },
}

impl From<Color> for SerializableColor {
    fn from(color: Color) -> Self {
        match color {
            Color::Default => SerializableColor::Default,
            Color::Indexed(i) => SerializableColor::Indexed { index: i },
            Color::Rgb(r, g, b) => SerializableColor::Rgb { r, g, b },
        }
    }
}

/// Serializable cell for Frame protocol
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
struct SerializableCell {
    #[serde(rename = "c")]
    char: char, // Single char instead of String to reduce allocations
    #[serde(rename = "f")]
    fg: SerializableColor,
    #[serde(rename = "b")]
    bg: SerializableColor,
    #[serde(rename = "a")]
    attrs: SerializableCellAttrs,
    #[serde(rename = "w")]
    width: u8,
}

impl From<Cell> for SerializableCell {
    fn from(cell: Cell) -> Self {
        Self {
            char: cell.char(),
            fg: cell.fg.into(),
            bg: cell.bg.into(),
            attrs: cell.attrs.into(),
            width: cell.width,
        }
    }
}

/// Row with hash for diff detection
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RowData {
    #[serde(rename = "i")]
    index: u16,
    #[serde(rename = "h")]
    hash: u64,
    #[serde(rename = "c")]
    cells: Vec<SerializableCell>,
}

/// Frame data sent to clients (diff-based)
#[derive(Debug, Clone, Serialize, Deserialize)]
struct FrameData {
    #[serde(rename = "r")]
    rows: Vec<RowData>,
    #[serde(rename = "cr")]
    cursor_row: u16,
    #[serde(rename = "cc")]
    cursor_col: u16,
    #[serde(rename = "cv")]
    cursor_visible: bool,
    #[serde(rename = "t", skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(rename = "d", skip_serializing_if = "Option::is_none")]
    directory: Option<String>,
    #[serde(rename = "nr")]
    num_rows: u16,
    #[serde(rename = "nc")]
    num_cols: u16,
    #[serde(rename = "full")]
    is_full_frame: bool,
}

/// Terminal events sent to clients
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event_type")]
enum SerializableTermEvent {
    Bell,
    TitleChanged { title: String },
    DirectoryChanged { path: String },
    ClipboardSet { data: String },
    // Add more as needed
}

#[derive(Debug, Serialize, Deserialize, Clone)]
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
    /// Raw output (for backward compatibility with CLI)
    Output {
        data: Vec<u8>,
    },
    /// Rendered frame data (for Emacs client)
    Frame {
        frame: FrameData,
        events: Vec<SerializableTermEvent>,
    },
    SessionExit {
        session_id: String,
    },
    Sessions {
        sessions: Vec<SessionInfo>,
    },
    Error {
        code: String,
        message: String,
    },
    Ok,
    Pong,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionInfo {
    id: String,
    name: Option<String>,
    shell: String,
    cwd: String,
    created: String,
    last_attached: Option<String>,
    attached_clients: usize,
    alive: bool,
}

/// Client mode determines what kind of output they receive
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientMode {
    /// Raw PTY output (for CLI clients)
    Raw,
    /// Rendered frame data (for Emacs clients)
    Frame,
}

struct AttachedClient {
    writer: Arc<Mutex<UnixStream>>,
    mode: ClientMode,
}

struct Session {
    id: String,
    name: Option<String>,
    shell: String,
    cwd: String,
    created: chrono::DateTime<chrono::Utc>,
    last_attached: Option<chrono::DateTime<chrono::Utc>>,
    pty_pair: portable_pty::PtyPair,
    pty_writer: Box<dyn Write + Send>,
    child: Option<Box<dyn portable_pty::Child + Send + Sync>>,
    rows: u16,
    cols: u16,
    attached_clients: Vec<AttachedClient>,
    backend: Arc<Mutex<WeztermBackend>>,
    interceptor: Arc<Mutex<OscInterceptor>>,
    #[allow(dead_code)]
    scrollback: Arc<Mutex<RingScrollback>>,
    pending_events: Arc<Mutex<Vec<TermEvent>>>,
    row_hashes: Vec<u64>,
}

impl Session {
    fn new(
        id: String,
        name: Option<String>,
        shell: String,
        args: Vec<String>,
        cwd: String,
        env: HashMap<String, String>,
        rows: u16,
        cols: u16,
    ) -> Result<Self> {
        let pty_system = portable_pty::native_pty_system();
        let pty_pair = pty_system
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("Failed to create PTY")?;

        let mut cmd = CommandBuilder::new(&shell);
        cmd.args(args);
        cmd.cwd(&cwd);
        for (key, value) in env {
            cmd.env(key, value);
        }

        let child = pty_pair
            .slave
            .spawn_command(cmd)
            .context("Failed to spawn shell")?;

        let pty_writer = pty_pair
            .master
            .take_writer()
            .context("Failed to get PTY writer")?;

        // Initialize VT backend
        let backend =
            WeztermBackend::new(rows, cols).context("Failed to create wezterm backend")?;

        Ok(Self {
            id,
            name,
            shell,
            cwd,
            created: chrono::Utc::now(),
            last_attached: None,
            pty_pair,
            pty_writer,
            child: Some(child),
            rows,
            cols,
            attached_clients: Vec::new(),
            backend: Arc::new(Mutex::new(backend)),
            interceptor: Arc::new(Mutex::new(OscInterceptor::new())),
            scrollback: Arc::new(Mutex::new(RingScrollback::new(10000))),
            pending_events: Arc::new(Mutex::new(Vec::new())),
            row_hashes: vec![0; rows as usize],
        })
    }

    fn is_alive(&mut self) -> bool {
        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(_)) => false,
                Ok(None) => true,
                Err(_) => false,
            }
        } else {
            false
        }
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.rows = rows;
        self.cols = cols;
        self.pty_pair
            .master
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("Failed to resize PTY")?;

        self.backend.lock().unwrap().resize(rows, cols)?;
        self.row_hashes.resize(rows as usize, 0);
        self.row_hashes.fill(0);

        Ok(())
    }

    fn process_pty_output(&mut self, data: &[u8]) -> Result<()> {
        // Process through OSC interceptor first
        let filtered = self.interceptor.lock().unwrap().process(data);

        // Then through VT backend
        if !filtered.is_empty() {
            self.backend.lock().unwrap().process_input(&filtered)?;
        }

        Ok(())
    }

    fn get_frame(&mut self, force_full: bool) -> FrameData {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let backend = self.backend.lock().unwrap();
        let cursor = backend.get_cursor();

        let mut changed_rows = Vec::new();

        for row_idx in 0..self.rows {
            let cells: Vec<SerializableCell> = (0..self.cols)
                .map(|col| backend.get_screen_cell(row_idx, col).into())
                .collect();

            let mut hasher = DefaultHasher::new();
            cells.hash(&mut hasher);
            let new_hash = hasher.finish();

            let old_hash = self.row_hashes.get(row_idx as usize).copied().unwrap_or(0);

            if force_full || new_hash != old_hash {
                if let Some(h) = self.row_hashes.get_mut(row_idx as usize) {
                    *h = new_hash;
                }
                changed_rows.push(RowData {
                    index: row_idx,
                    hash: new_hash,
                    cells,
                });
            }
        }

        FrameData {
            rows: changed_rows,
            cursor_row: cursor.row,
            cursor_col: cursor.col,
            cursor_visible: true,
            title: backend.get_title(),
            directory: backend.get_directory(),
            num_rows: self.rows,
            num_cols: self.cols,
            is_full_frame: force_full,
        }
    }

    fn drain_events(&self) -> Vec<SerializableTermEvent> {
        let mut events = self.pending_events.lock().unwrap();
        let result: Vec<SerializableTermEvent> = events
            .drain(..)
            .filter_map(|e| match e {
                TermEvent::Bell => Some(SerializableTermEvent::Bell),
                TermEvent::TitleChanged(title) => {
                    Some(SerializableTermEvent::TitleChanged { title })
                }
                TermEvent::DirectoryChanged(path) => {
                    Some(SerializableTermEvent::DirectoryChanged { path })
                }
                TermEvent::ClipboardSet { data, .. } => {
                    Some(SerializableTermEvent::ClipboardSet { data })
                }
                _ => None,
            })
            .collect();
        result
    }

    fn to_info(&mut self) -> SessionInfo {
        SessionInfo {
            id: self.id.clone(),
            name: self.name.clone(),
            shell: self.shell.clone(),
            cwd: self.cwd.clone(),
            created: self.created.to_rfc3339(),
            last_attached: self.last_attached.map(|t| t.to_rfc3339()),
            attached_clients: self.attached_clients.len(),
            alive: self.is_alive(),
        }
    }
}

type Sessions = Arc<Mutex<HashMap<String, Session>>>;

struct Server {
    sessions: Sessions,
    socket_path: PathBuf,
    next_id: Arc<Mutex<u64>>,
}

impl Server {
    fn new(socket_path: PathBuf) -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            socket_path,
            next_id: Arc::new(Mutex::new(0)),
        }
    }

    fn generate_id(&self) -> String {
        let mut id = self.next_id.lock().unwrap();
        let result = format!("{}", *id);
        *id += 1;
        result
    }

    fn start_pty_reader(&self, session_id: String) {
        let sessions = Arc::clone(&self.sessions);

        thread::spawn(move || {
            let mut pty_reader = {
                let mut sessions_lock = sessions.lock().unwrap();
                if let Some(session) = sessions_lock.get_mut(&session_id) {
                    match session.pty_pair.master.try_clone_reader() {
                        Ok(r) => r,
                        Err(_) => return,
                    }
                } else {
                    return;
                }
            };

            let mut buf = [0u8; 8192];
            let mut coalesce_buf = Vec::with_capacity(32768);
            let mut last_frame_time = std::time::Instant::now();
            const FRAME_INTERVAL: Duration = Duration::from_micros(6944); // ~144fps

            loop {
                match pty_reader.read(&mut buf) {
                    Ok(0) => {
                        broadcast_to_session(
                            &sessions,
                            &session_id,
                            &ServerMessage::SessionExit {
                                session_id: session_id.clone(),
                            },
                            None,
                        );
                        break;
                    }
                    Ok(n) => {
                        let data = &buf[..n];
                        coalesce_buf.extend_from_slice(data);

                        let now = std::time::Instant::now();
                        let should_send_frame = now.duration_since(last_frame_time)
                            >= FRAME_INTERVAL
                            || coalesce_buf.len() >= 16384;

                        let (raw_msg, frame_msg) = {
                            let mut sessions_lock = sessions.lock().unwrap();
                            if let Some(session) = sessions_lock.get_mut(&session_id) {
                                if let Err(e) = session.process_pty_output(&coalesce_buf) {
                                    eprintln!("[vtermrs] Error processing PTY output: {}", e);
                                }

                                let raw = ServerMessage::Output {
                                    data: coalesce_buf.clone(),
                                };

                                let frame = if should_send_frame {
                                    let f = session.get_frame(false);
                                    let events = session.drain_events();
                                    Some(ServerMessage::Frame { frame: f, events })
                                } else {
                                    None
                                };

                                (Some(raw), frame)
                            } else {
                                (None, None)
                            }
                        };

                        coalesce_buf.clear();

                        if let Some(msg) = raw_msg {
                            broadcast_to_session(
                                &sessions,
                                &session_id,
                                &msg,
                                Some(ClientMode::Raw),
                            );
                        }

                        if let Some(msg) = frame_msg {
                            last_frame_time = now;
                            broadcast_to_session(
                                &sessions,
                                &session_id,
                                &msg,
                                Some(ClientMode::Frame),
                            );
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if !coalesce_buf.is_empty() {
                            let frame_msg = {
                                let mut sessions_lock = sessions.lock().unwrap();
                                if let Some(session) = sessions_lock.get_mut(&session_id) {
                                    if let Err(e) = session.process_pty_output(&coalesce_buf) {
                                        eprintln!("[vtermrs] Error processing PTY output: {}", e);
                                    }

                                    broadcast_to_session(
                                        &sessions,
                                        &session_id,
                                        &ServerMessage::Output {
                                            data: coalesce_buf.clone(),
                                        },
                                        Some(ClientMode::Raw),
                                    );

                                    let f = session.get_frame(false);
                                    let events = session.drain_events();
                                    Some(ServerMessage::Frame { frame: f, events })
                                } else {
                                    None
                                }
                            };

                            coalesce_buf.clear();
                            last_frame_time = std::time::Instant::now();

                            if let Some(msg) = frame_msg {
                                broadcast_to_session(
                                    &sessions,
                                    &session_id,
                                    &msg,
                                    Some(ClientMode::Frame),
                                );
                            }
                        }
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(_) => {
                        broadcast_to_session(
                            &sessions,
                            &session_id,
                            &ServerMessage::SessionExit {
                                session_id: session_id.clone(),
                            },
                            None,
                        );
                        break;
                    }
                }
            }
        });
    }

    fn cleanup_dead_sessions(&self) {
        let mut sessions = self.sessions.lock().unwrap();
        let dead_ids: Vec<String> = sessions
            .iter_mut()
            .filter_map(|(id, s)| {
                if !s.is_alive() && s.attached_clients.is_empty() {
                    Some(id.clone())
                } else {
                    None
                }
            })
            .collect();

        for id in dead_ids {
            eprintln!("[vtermrs] Cleaning up dead session: {}", id);
            sessions.remove(&id);
        }
    }

    fn handle_client(&self, stream: UnixStream) -> Result<()> {
        let peer_id = format!("{:?}", stream.peer_addr());
        eprintln!("[vtermrs] Client connected: {}", peer_id);

        stream.set_nonblocking(false)?;
        stream.set_write_timeout(Some(Duration::from_secs(5))).ok();

        let mut reader = BufReader::new(stream.try_clone()?);
        let writer = Arc::new(Mutex::new(stream));
        let mut line = String::new();
        let mut attached_session: Option<String> = None;
        let mut client_mode = ClientMode::Raw; // Default to raw for CLI

        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    eprintln!("[vtermrs] Client disconnected: {}", peer_id);
                    break;
                }
                Ok(_) => {
                    let msg: ClientMessage = match serde_json::from_str(&line) {
                        Ok(msg) => msg,
                        Err(e) => {
                            eprintln!("[vtermrs] Invalid message: {}", e);
                            send_message(
                                &writer,
                                &ServerMessage::Error {
                                    code: "INVALID_MESSAGE".to_string(),
                                    message: format!("Failed to parse message: {}", e),
                                },
                            )?;
                            continue;
                        }
                    };

                    let response =
                        self.handle_message(msg, &writer, &mut attached_session, &mut client_mode)?;
                    send_message(&writer, &response)?;
                }
                Err(e) => {
                    eprintln!("[vtermrs] Read error: {}", e);
                    break;
                }
            }
        }

        if let Some(session_id) = attached_session {
            let mut sessions = self.sessions.lock().unwrap();
            if let Some(session) = sessions.get_mut(&session_id) {
                session
                    .attached_clients
                    .retain(|c| !Arc::ptr_eq(&c.writer, &writer));
            }
        }

        self.cleanup_dead_sessions();

        Ok(())
    }

    fn find_session_id(&self, id_or_name: &str) -> Option<String> {
        let sessions = self.sessions.lock().unwrap();

        if sessions.contains_key(id_or_name) {
            return Some(id_or_name.to_string());
        }

        for (id, session) in sessions.iter() {
            if session.name.as_deref() == Some(id_or_name) {
                return Some(id.clone());
            }
        }

        None
    }

    fn handle_message(
        &self,
        msg: ClientMessage,
        writer: &Arc<Mutex<UnixStream>>,
        attached_session: &mut Option<String>,
        client_mode: &mut ClientMode,
    ) -> Result<ServerMessage> {
        match msg {
            ClientMessage::Ping => Ok(ServerMessage::Pong),
            ClientMessage::Create {
                name,
                shell,
                args,
                cwd,
                env,
                rows,
                cols,
            } => {
                if let Some(ref n) = name {
                    let sessions = self.sessions.lock().unwrap();
                    for session in sessions.values() {
                        if session.name.as_deref() == Some(n) {
                            return Ok(ServerMessage::Error {
                                code: "NAME_EXISTS".to_string(),
                                message: format!("Session name '{}' already exists", n),
                            });
                        }
                    }
                }

                let session_id = self.generate_id();
                let session =
                    Session::new(session_id.clone(), name, shell, args, cwd, env, rows, cols)?;

                {
                    let mut sessions = self.sessions.lock().unwrap();
                    sessions.insert(session_id.clone(), session);
                }

                self.start_pty_reader(session_id.clone());

                eprintln!("[vtermrs] Created session: {}", session_id);
                Ok(ServerMessage::Created { session_id })
            }
            ClientMessage::Attach { session_id, .. } => {
                let actual_id = self
                    .find_session_id(&session_id)
                    .ok_or_else(|| anyhow::anyhow!("Session '{}' not found", session_id))?;

                let mut sessions = self.sessions.lock().unwrap();
                if let Some(session) = sessions.get_mut(&actual_id) {
                    session.last_attached = Some(chrono::Utc::now());
                    session.attached_clients.push(AttachedClient {
                        writer: Arc::clone(writer),
                        mode: *client_mode,
                    });
                    *attached_session = Some(actual_id.clone());

                    let rows = session.rows;
                    let cols = session.cols;

                    drop(sessions);

                    eprintln!("[vtermrs] Attached to session: {}", actual_id);
                    Ok(ServerMessage::Attached {
                        session_id: actual_id,
                        rows,
                        cols,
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
                    session
                        .attached_clients
                        .retain(|c| !Arc::ptr_eq(&c.writer, writer));
                }
                *attached_session = None;
                eprintln!("[vtermrs] Detached from session: {}", session_id);
                Ok(ServerMessage::Ok)
            }
            ClientMessage::List => {
                let mut sessions = self.sessions.lock().unwrap();
                let session_list: Vec<SessionInfo> =
                    sessions.values_mut().map(|s| s.to_info()).collect();

                Ok(ServerMessage::Sessions {
                    sessions: session_list,
                })
            }
            ClientMessage::Kill { session_id } => {
                let actual_id = self.find_session_id(&session_id);

                let mut sessions = self.sessions.lock().unwrap();
                let id_to_remove = actual_id.unwrap_or(session_id.clone());

                if sessions.remove(&id_to_remove).is_some() {
                    eprintln!("[vtermrs] Killed session: {}", id_to_remove);
                    Ok(ServerMessage::Ok)
                } else {
                    Ok(ServerMessage::Error {
                        code: "SESSION_NOT_FOUND".to_string(),
                        message: format!("Session {} does not exist", session_id),
                    })
                }
            }
            ClientMessage::Input { session_id, data } => {
                let mut sessions = self.sessions.lock().unwrap();
                if let Some(session) = sessions.get_mut(&session_id) {
                    session.pty_writer.write_all(&data)?;
                    session.pty_writer.flush()?;
                    Ok(ServerMessage::Ok)
                } else {
                    Ok(ServerMessage::Error {
                        code: "SESSION_NOT_FOUND".to_string(),
                        message: format!("Session {} does not exist", session_id),
                    })
                }
            }
            ClientMessage::Resize {
                session_id,
                rows,
                cols,
            } => {
                let mut sessions = self.sessions.lock().unwrap();
                if let Some(session) = sessions.get_mut(&session_id) {
                    session.resize(rows, cols)?;
                    Ok(ServerMessage::Ok)
                } else {
                    Ok(ServerMessage::Error {
                        code: "SESSION_NOT_FOUND".to_string(),
                        message: format!("Session {} does not exist", session_id),
                    })
                }
            }
        }
    }

    fn run(&self) -> Result<()> {
        if self.socket_path.exists() {
            std::fs::remove_file(&self.socket_path).context("Failed to remove old socket")?;
        }

        let listener =
            UnixListener::bind(&self.socket_path).context("Failed to bind Unix socket")?;

        eprintln!("[vtermrs] Listening on: {}", self.socket_path.display());
        eprintln!("[vtermrs] Server started successfully");

        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let sessions = Arc::clone(&self.sessions);
                    let socket_path = self.socket_path.clone();
                    let next_id = Arc::clone(&self.next_id);

                    thread::spawn(move || {
                        let server = Server {
                            sessions,
                            socket_path,
                            next_id,
                        };
                        if let Err(e) = server.handle_client(stream) {
                            eprintln!("[vtermrs] Client error: {}", e);
                        }
                    });
                }
                Err(e) => {
                    eprintln!("[vtermrs] Connection error: {}", e);
                }
            }
        }

        Ok(())
    }
}

fn send_message(writer: &Arc<Mutex<UnixStream>>, msg: &ServerMessage) -> Result<()> {
    let json = serde_json::to_string(msg)?;
    let mut stream = writer.lock().unwrap();
    stream.write_all(json.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;
    Ok(())
}

fn broadcast_to_session(
    sessions: &Sessions,
    session_id: &str,
    msg: &ServerMessage,
    target_mode: Option<ClientMode>,
) {
    let clients: Vec<AttachedClient> = {
        let sessions_lock = sessions.lock().unwrap();
        if let Some(session) = sessions_lock.get(session_id) {
            session
                .attached_clients
                .iter()
                .filter(|c| target_mode.map_or(true, |m| c.mode == m))
                .map(|c| AttachedClient {
                    writer: Arc::clone(&c.writer),
                    mode: c.mode,
                })
                .collect()
        } else {
            return;
        }
    };

    let mut failed_indices = Vec::new();
    for (idx, client) in clients.iter().enumerate() {
        if send_message(&client.writer, msg).is_err() {
            failed_indices.push(idx);
        }
    }

    if !failed_indices.is_empty() {
        let mut sessions_lock = sessions.lock().unwrap();
        if let Some(session) = sessions_lock.get_mut(session_id) {
            // Remove failed clients by comparing Arc pointers
            let failed_writers: Vec<_> = failed_indices
                .iter()
                .filter_map(|&idx| clients.get(idx).map(|c| Arc::clone(&c.writer)))
                .collect();

            session
                .attached_clients
                .retain(|c| !failed_writers.iter().any(|fw| Arc::ptr_eq(&c.writer, fw)));
        }
    }
}

fn get_socket_path() -> PathBuf {
    let username = std::env::var("USER").unwrap_or_else(|_| "unknown".to_string());
    let socket_name = format!("vtermrs-{}.sock", username);
    std::env::temp_dir().join(socket_name)
}

fn server_is_running(socket_path: &PathBuf) -> bool {
    if !socket_path.exists() {
        return false;
    }

    match UnixStream::connect(socket_path) {
        Ok(mut stream) => {
            stream.set_read_timeout(Some(Duration::from_secs(1))).ok();
            stream.set_write_timeout(Some(Duration::from_secs(1))).ok();

            let msg = serde_json::to_string(&ClientMessage::Ping).unwrap();
            if stream.write_all(msg.as_bytes()).is_err()
                || stream.write_all(b"\n").is_err()
                || stream.flush().is_err()
            {
                return false;
            }

            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            if reader.read_line(&mut line).is_ok() {
                matches!(
                    serde_json::from_str::<ServerMessage>(&line),
                    Ok(ServerMessage::Pong)
                )
            } else {
                false
            }
        }
        Err(_) => false,
    }
}

fn ensure_server_running(socket_path: &PathBuf) -> Result<()> {
    if server_is_running(socket_path) {
        return Ok(());
    }

    let socket_path_clone = socket_path.clone();

    match unsafe { libc::fork() } {
        -1 => bail!("Failed to fork"),
        0 => {
            unsafe {
                libc::setsid();

                let dev_null = libc::open(b"/dev/null\0".as_ptr() as *const i8, libc::O_RDWR);
                if dev_null >= 0 {
                    libc::dup2(dev_null, 0);
                    libc::dup2(dev_null, 1);
                    libc::dup2(dev_null, 2);
                    if dev_null > 2 {
                        libc::close(dev_null);
                    }
                }
            }

            let server = Server::new(socket_path_clone);
            let _ = server.run();
            std::process::exit(0);
        }
        _pid => {
            for _ in 0..50 {
                thread::sleep(Duration::from_millis(100));
                if server_is_running(socket_path) {
                    return Ok(());
                }
            }
            bail!("Server failed to start within 5 seconds");
        }
    }
}

fn connect_to_server(socket_path: &PathBuf) -> Result<UnixStream> {
    UnixStream::connect(socket_path).context("Failed to connect to server")
}

struct Client {
    stream: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Client {
    fn new(socket_path: &PathBuf) -> Result<Self> {
        let stream = connect_to_server(socket_path)?;
        let reader = BufReader::new(stream.try_clone()?);
        Ok(Self { stream, reader })
    }

    fn send(&mut self, msg: &ClientMessage) -> Result<ServerMessage> {
        let json = serde_json::to_string(msg)?;
        self.stream.write_all(json.as_bytes())?;
        self.stream.write_all(b"\n")?;
        self.stream.flush()?;

        let mut line = String::new();
        self.reader.read_line(&mut line)?;
        serde_json::from_str(&line).context("Failed to parse server response")
    }
}

fn get_terminal_size() -> (u16, u16) {
    termion::terminal_size().unwrap_or((80, 24))
}

fn get_default_shell() -> String {
    std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string())
}

fn cmd_list(socket_path: &PathBuf) -> Result<()> {
    ensure_server_running(socket_path)?;

    let mut client = Client::new(socket_path)?;
    let response = client.send(&ClientMessage::List)?;

    match response {
        ServerMessage::Sessions { sessions } => {
            if sessions.is_empty() {
                println!("No sessions.");
            } else {
                println!(
                    "{:<4} {:<12} {:<8} {:<25} {:<8} {}",
                    "ID", "Name", "Shell", "CWD", "Status", "Clients"
                );
                println!("{}", "-".repeat(75));
                for s in sessions {
                    let status = if s.alive { "alive" } else { "dead" };
                    let shell_name = std::path::Path::new(&s.shell)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or(s.shell.clone());
                    let cwd_short = if s.cwd.len() > 23 {
                        format!("...{}", &s.cwd[s.cwd.len() - 20..])
                    } else {
                        s.cwd.clone()
                    };
                    let name = s.name.as_deref().unwrap_or("-");
                    println!(
                        "{:<4} {:<12} {:<8} {:<25} {:<8} {}",
                        s.id, name, shell_name, cwd_short, status, s.attached_clients
                    );
                }
            }
        }
        ServerMessage::Error { code, message } => {
            bail!("Error [{}]: {}", code, message);
        }
        _ => bail!("Unexpected response"),
    }

    Ok(())
}

fn cmd_kill(socket_path: &PathBuf, session_id: &str) -> Result<()> {
    ensure_server_running(socket_path)?;

    let mut client = Client::new(socket_path)?;
    let response = client.send(&ClientMessage::Kill {
        session_id: session_id.to_string(),
    })?;

    match response {
        ServerMessage::Ok => {
            println!("Session {} killed.", session_id);
        }
        ServerMessage::Error { code, message } => {
            bail!("Error [{}]: {}", code, message);
        }
        _ => bail!("Unexpected response"),
    }

    Ok(())
}

fn cmd_new(
    socket_path: &PathBuf,
    name: Option<String>,
    shell: Option<String>,
    cwd: Option<String>,
    detached: bool,
) -> Result<()> {
    ensure_server_running(socket_path)?;

    let shell = shell.unwrap_or_else(get_default_shell);
    let cwd = cwd.unwrap_or_else(|| {
        std::env::current_dir()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| "/".to_string())
    });

    let (cols, rows) = get_terminal_size();

    let mut client = Client::new(socket_path)?;
    let response = client.send(&ClientMessage::Create {
        name: name.clone(),
        shell: shell.clone(),
        args: vec![],
        cwd: cwd.clone(),
        env: std::env::vars().collect(),
        rows,
        cols,
    })?;

    match response {
        ServerMessage::Created { session_id } => {
            if detached {
                let display = name.unwrap_or(session_id);
                println!("Created session: {}", display);
            } else {
                drop(client);
                cmd_attach(socket_path, Some(session_id), true)?;
            }
        }
        ServerMessage::Error { code, message } => {
            bail!("Error [{}]: {}", code, message);
        }
        _ => bail!("Unexpected response"),
    }

    Ok(())
}

fn cmd_attach(socket_path: &PathBuf, session_id: Option<String>, force: bool) -> Result<()> {
    ensure_server_running(socket_path)?;

    let session_id = match session_id {
        Some(id) => id,
        None => {
            let mut client = Client::new(socket_path)?;
            let response = client.send(&ClientMessage::List)?;
            match response {
                ServerMessage::Sessions { sessions } => {
                    if sessions.is_empty() {
                        bail!(
                            "No sessions available. Create one with 'vtermrs new' or just 'vtermrs'."
                        );
                    }
                    sessions
                        .iter()
                        .filter(|s| s.alive)
                        .max_by_key(|s| s.last_attached.clone())
                        .or_else(|| sessions.first())
                        .map(|s| s.id.clone())
                        .ok_or_else(|| anyhow::anyhow!("No sessions available"))?
                }
                _ => bail!("Failed to list sessions"),
            }
        }
    };

    let mut client = Client::new(socket_path)?;

    let response = client.send(&ClientMessage::Attach {
        session_id: session_id.clone(),
        force,
    })?;

    let (session_id, rows, cols) = match response {
        ServerMessage::Attached {
            session_id,
            rows,
            cols,
        } => (session_id, rows, cols),
        ServerMessage::Error { code, message } => {
            bail!("Error [{}]: {}", code, message);
        }
        _ => bail!("Unexpected response"),
    };

    let (term_cols, term_rows) = get_terminal_size();
    if term_rows != rows || term_cols != cols {
        let _ = client.send(&ClientMessage::Resize {
            session_id: session_id.clone(),
            rows: term_rows,
            cols: term_cols,
        });
    }

    let _ = client.send(&ClientMessage::Input {
        session_id: session_id.clone(),
        data: vec![b'\n'],
    });

    interactive_session(client, &session_id)?;

    Ok(())
}

fn interactive_session(client: Client, session_id: &str) -> Result<()> {
    use std::os::fd::BorrowedFd;

    eprint!(
        "[vtermrs] Attached to session {}. Press Ctrl+B d to detach.\r\n",
        session_id
    );

    let stdin_fd = 0i32;
    let stdin_borrowed = unsafe { BorrowedFd::borrow_raw(stdin_fd) };

    let original_termios = nix::sys::termios::tcgetattr(&stdin_borrowed)?;
    let original_stdin_flags = unsafe { libc::fcntl(stdin_fd, libc::F_GETFL) };

    let mut raw_termios = original_termios.clone();
    nix::sys::termios::cfmakeraw(&mut raw_termios);
    nix::sys::termios::tcsetattr(
        &stdin_borrowed,
        nix::sys::termios::SetArg::TCSANOW,
        &raw_termios,
    )?;

    unsafe {
        let flags = original_stdin_flags | libc::O_NONBLOCK;
        libc::fcntl(stdin_fd, libc::F_SETFL, flags);
    }

    let result = run_interactive_loop(client, session_id);

    let stdin_borrowed = unsafe { BorrowedFd::borrow_raw(stdin_fd) };
    let _ = nix::sys::termios::tcsetattr(
        &stdin_borrowed,
        nix::sys::termios::SetArg::TCSANOW,
        &original_termios,
    );
    unsafe {
        libc::fcntl(stdin_fd, libc::F_SETFL, original_stdin_flags);
    }

    result
}

fn run_interactive_loop(client: Client, session_id: &str) -> Result<()> {
    use std::os::unix::io::AsRawFd;

    let session_id_owned = session_id.to_string();
    let mut stream = client.stream;

    stream.set_nonblocking(true)?;

    let stream_fd = stream.as_raw_fd();
    let stdin_fd = 0i32;

    let mut read_buf = [0u8; 8192];
    let mut line_buf = Vec::with_capacity(4096);
    let mut input_buf = [0u8; 1024];
    let mut escape_state = 0u8;

    setup_sigwinch_handler_simple(&session_id_owned);

    loop {
        let mut poll_fds = [
            libc::pollfd {
                fd: stdin_fd,
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: stream_fd,
                events: libc::POLLIN,
                revents: 0,
            },
        ];

        let poll_result = unsafe { libc::poll(poll_fds.as_mut_ptr(), 2, 100) };

        if poll_result < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                if RESIZE_FLAG.swap(false, Ordering::SeqCst) {
                    let (cols, rows) = get_terminal_size();
                    let json = serde_json::to_string(&ClientMessage::Resize {
                        session_id: session_id_owned.clone(),
                        rows,
                        cols,
                    })?;
                    stream.write_all(json.as_bytes())?;
                    stream.write_all(b"\n")?;
                    stream.flush()?;
                }
                continue;
            }
            break;
        }

        if poll_fds[1].revents & libc::POLLIN != 0 {
            match stream.read(&mut read_buf) {
                Ok(0) => break,
                Ok(n) => {
                    for &byte in &read_buf[..n] {
                        if byte == b'\n' {
                            if let Ok(line) = std::str::from_utf8(&line_buf) {
                                if let Ok(msg) = serde_json::from_str::<ServerMessage>(line) {
                                    match msg {
                                        ServerMessage::Output { data } => {
                                            let mut stdout = std::io::stdout();
                                            let _ = stdout.write_all(&data);
                                            let _ = stdout.flush();
                                        }
                                        ServerMessage::SessionExit { .. } => {
                                            let mut stdout = std::io::stdout();
                                            let _ = stdout
                                                .write_all(b"\r\n[vtermrs] Session exited.\r\n");
                                            let _ = stdout.flush();
                                            return Ok(());
                                        }
                                        ServerMessage::Frame { .. } => {
                                            // CLI doesn't use Frame messages
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            line_buf.clear();
                        } else {
                            line_buf.push(byte);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => break,
            }
        }

        if poll_fds[1].revents & (libc::POLLHUP | libc::POLLERR) != 0 {
            break;
        }

        if poll_fds[0].revents & libc::POLLIN != 0 {
            let n = unsafe {
                libc::read(
                    stdin_fd,
                    input_buf.as_mut_ptr() as *mut libc::c_void,
                    input_buf.len(),
                )
            };

            if n > 0 {
                let data = &input_buf[..n as usize];
                let mut should_detach = false;

                for &byte in data {
                    if escape_state == 1 {
                        if byte == b'd' {
                            should_detach = true;
                            break;
                        }
                        escape_state = 0;
                    } else if byte == 0x02 {
                        escape_state = 1;
                        continue;
                    }
                }

                if should_detach {
                    let mut stdout = std::io::stdout();
                    let _ = stdout.write_all(
                        format!(
                            "\r\n[vtermrs] Detached from session {}.\r\n",
                            session_id_owned
                        )
                        .as_bytes(),
                    );
                    let _ = stdout.flush();

                    let json = serde_json::to_string(&ClientMessage::Detach {
                        session_id: session_id_owned.clone(),
                    })?;
                    let _ = stream.write_all(json.as_bytes());
                    let _ = stream.write_all(b"\n");
                    let _ = stream.flush();
                    return Ok(());
                }

                let json = serde_json::to_string(&ClientMessage::Input {
                    session_id: session_id_owned.clone(),
                    data: data.to_vec(),
                })?;
                stream.write_all(json.as_bytes())?;
                stream.write_all(b"\n")?;
                stream.flush()?;
            } else if n == 0 {
                break;
            }
        }
    }

    Ok(())
}

fn setup_sigwinch_handler_simple(session_id: &str) {
    unsafe {
        RESIZE_SESSION_ID = Some(session_id.to_string());
        libc::signal(libc::SIGWINCH, handle_sigwinch as usize);
    }
}

static RESIZE_FLAG: AtomicBool = AtomicBool::new(false);
static mut RESIZE_SESSION_ID: Option<String> = None;

extern "C" fn handle_sigwinch(_: i32) {
    RESIZE_FLAG.store(true, Ordering::SeqCst);
}

fn run_server_foreground(socket_path: PathBuf) -> Result<()> {
    let server = Server::new(socket_path.clone());

    let socket_path_clone = socket_path.clone();
    ctrlc::set_handler(move || {
        eprintln!("\n[vtermrs] Shutting down...");
        let _ = std::fs::remove_file(&socket_path_clone);
        std::process::exit(0);
    })?;

    server.run()
}

fn run_server_daemon(socket_path: PathBuf) -> Result<()> {
    if server_is_running(&socket_path) {
        println!("Server is already running at {}", socket_path.display());
        return Ok(());
    }

    use daemonize::Daemonize;

    let daemonize = Daemonize::new().working_directory("/tmp").umask(0o077);

    match daemonize.start() {
        Ok(_) => {
            let server = Server::new(socket_path);
            server.run()
        }
        Err(e) => bail!("Failed to daemonize: {}", e),
    }
}

fn main() -> Result<()> {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }

    let cli = Cli::parse();
    let socket_path = get_socket_path();

    if cli.daemon {
        return run_server_daemon(socket_path);
    }

    match cli.command {
        Some(Commands::List) => cmd_list(&socket_path),
        Some(Commands::Attach { session, force }) => cmd_attach(&socket_path, session, force),
        Some(Commands::New {
            name,
            shell,
            cwd,
            detached,
        }) => cmd_new(&socket_path, name, shell, cwd, detached),
        Some(Commands::Kill { session }) => cmd_kill(&socket_path, &session),
        Some(Commands::Server) => run_server_foreground(socket_path),
        None => cmd_new(&socket_path, None, None, None, false),
    }
}
