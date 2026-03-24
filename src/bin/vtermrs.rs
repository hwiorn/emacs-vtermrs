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
use clap::{Parser, Subcommand, ValueEnum};
use crossbeam_channel::{bounded, Sender};
use portable_pty::{CommandBuilder, PtySize};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use emacs_vtermrs::backend::{Cell, CellAttrs, Color, VtBackend};
use emacs_vtermrs::event::TermEvent;
use emacs_vtermrs::frame_protocol::{
    BinaryCell, BinaryColor, BinaryFrameData, BinaryRowData, BinaryTermEvent,
};
use emacs_vtermrs::osc_interceptor::OscInterceptor;
use emacs_vtermrs::scrollback::RingScrollback;

#[cfg(feature = "backend-alacritty")]
use emacs_vtermrs::backend::alacritty::AlacrittyBackend;
#[cfg(feature = "backend-ghostty")]
use emacs_vtermrs::backend::ghostty::GhosttyBackend;
#[cfg(feature = "backend-libvtermrs")]
use emacs_vtermrs::backend::libvtermrs::LibvtermrsBackend;
#[cfg(feature = "backend-wezterm")]
use emacs_vtermrs::backend::wezterm::WeztermBackend;

#[cfg(not(any(
    feature = "backend-wezterm",
    feature = "backend-libvtermrs",
    feature = "backend-ghostty",
    feature = "backend-alacritty"
)))]
compile_error!(
    "vtermrs binary requires at least one backend feature: \
     backend-libvtermrs, backend-wezterm, backend-ghostty, or backend-alacritty"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum BackendType {
    #[cfg(feature = "backend-wezterm")]
    Wezterm,
    #[cfg(feature = "backend-libvtermrs")]
    Libvtermrs,
    #[cfg(feature = "backend-ghostty")]
    Ghostty,
    #[cfg(feature = "backend-alacritty")]
    Alacritty,
}

impl Default for BackendType {
    fn default() -> Self {
        #[cfg(feature = "backend-wezterm")]
        return BackendType::Wezterm;
        #[cfg(all(feature = "backend-libvtermrs", not(feature = "backend-wezterm")))]
        return BackendType::Libvtermrs;
        #[cfg(all(
            feature = "backend-ghostty",
            not(feature = "backend-wezterm"),
            not(feature = "backend-libvtermrs")
        ))]
        return BackendType::Ghostty;
        #[cfg(all(
            feature = "backend-alacritty",
            not(feature = "backend-wezterm"),
            not(feature = "backend-libvtermrs"),
            not(feature = "backend-ghostty")
        ))]
        return BackendType::Alacritty;
    }
}

fn create_backend(
    backend_type: BackendType,
    rows: u16,
    cols: u16,
) -> Result<Box<dyn VtBackend + Send>> {
    match backend_type {
        #[cfg(feature = "backend-wezterm")]
        BackendType::Wezterm => Ok(Box::new(WeztermBackend::new(rows, cols)?)),
        #[cfg(feature = "backend-libvtermrs")]
        BackendType::Libvtermrs => Ok(Box::new(LibvtermrsBackend::new(rows, cols)?)),
        #[cfg(feature = "backend-ghostty")]
        BackendType::Ghostty => Ok(Box::new(GhosttyBackend::new(rows, cols)?)),
        #[cfg(feature = "backend-alacritty")]
        BackendType::Alacritty => Ok(Box::new(AlacrittyBackend::new(rows, cols)?)),
    }
}

#[derive(Parser)]
#[command(name = "vtermrs")]
#[command(about = "tmux-like terminal session manager for Emacs vtermrs")]
#[command(version)]
struct Cli {
    /// Run server in daemon mode (background)
    #[arg(short = 'd', long = "daemon")]
    daemon: bool,

    /// VT backend to use
    #[arg(short = 'b', long = "backend", value_enum, default_value_t = BackendType::default())]
    backend: BackendType,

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
        #[serde(default)]
        backend: Option<BackendType>,
    },
    Attach {
        session_id: String,
        force: bool,
    },
    AttachBinary {
        session_id: String,
        force: bool,
    },
    AttachRaw {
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
    /// Sent by client after processing viewport dump to start receiving PTY stream
    ReadyForStream {
        session_id: String,
    },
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

fn hash_row(cells: &[SerializableCell]) -> u64 {
    use xxhash_rust::xxh3::xxh3_64;

    let mut buf = Vec::with_capacity(cells.len() * 16);
    for cell in cells {
        let c = cell.char as u32;
        buf.extend_from_slice(&c.to_le_bytes());
        buf.push(cell.width);
        match &cell.fg {
            SerializableColor::Default => buf.push(0),
            SerializableColor::Indexed { index } => {
                buf.push(1);
                buf.push(*index);
            }
            SerializableColor::Rgb { r, g, b } => {
                buf.push(2);
                buf.extend_from_slice(&[*r, *g, *b]);
            }
        }
        match &cell.bg {
            SerializableColor::Default => buf.push(0),
            SerializableColor::Indexed { index } => {
                buf.push(1);
                buf.push(*index);
            }
            SerializableColor::Rgb { r, g, b } => {
                buf.push(2);
                buf.extend_from_slice(&[*r, *g, *b]);
            }
        }
        let attrs_byte = (cell.attrs.bold as u8)
            | ((cell.attrs.italic as u8) << 1)
            | ((cell.attrs.underline as u8) << 2)
            | ((cell.attrs.blink as u8) << 3)
            | ((cell.attrs.reverse as u8) << 4)
            | ((cell.attrs.strikethrough as u8) << 5);
        buf.push(attrs_byte);
    }
    xxh3_64(&buf)
}

fn hash_binary_row(cells: &[BinaryCell]) -> u64 {
    use xxhash_rust::xxh3::xxh3_64;

    let mut buf = Vec::with_capacity(cells.len() * 16);
    for cell in cells {
        buf.extend_from_slice(&cell.char_code.to_le_bytes());
        buf.push(cell.width);
        match &cell.fg {
            BinaryColor::Default => buf.push(0),
            BinaryColor::Indexed(i) => {
                buf.push(1);
                buf.push(*i);
            }
            BinaryColor::Rgb(r, g, b) => {
                buf.push(2);
                buf.extend_from_slice(&[*r, *g, *b]);
            }
        }
        match &cell.bg {
            BinaryColor::Default => buf.push(0),
            BinaryColor::Indexed(i) => {
                buf.push(1);
                buf.push(*i);
            }
            BinaryColor::Rgb(r, g, b) => {
                buf.push(2);
                buf.extend_from_slice(&[*r, *g, *b]);
            }
        }
        let attrs_byte = (cell.attrs.bold as u8)
            | ((cell.attrs.italic as u8) << 1)
            | ((cell.attrs.underline as u8) << 2)
            | ((cell.attrs.blink as u8) << 3)
            | ((cell.attrs.reverse as u8) << 4)
            | ((cell.attrs.strikethrough as u8) << 5);
        buf.push(attrs_byte);
    }
    xxh3_64(&buf)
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
    /// Rendered frame data as JSON (for Emacs clients, legacy)
    Frame,
    /// Rendered frame data as rkyv binary (for Emacs clients, fast)
    FrameBinary,
}

struct AttachedClient {
    writer: Arc<Mutex<UnixStream>>,
    mode: ClientMode,
}

#[allow(dead_code)]
enum PtyCommand {
    Write(Vec<u8>),
    Resize { rows: u16, cols: u16 },
    Shutdown,
}

struct RowHashCache {
    hashes: Vec<AtomicU64>,
}

impl RowHashCache {
    fn new(rows: usize) -> Self {
        let mut hashes = Vec::with_capacity(rows);
        for _ in 0..rows {
            hashes.push(AtomicU64::new(0));
        }
        Self { hashes }
    }

    fn get(&self, row: usize) -> u64 {
        self.hashes
            .get(row)
            .map(|h| h.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    fn set(&self, row: usize, hash: u64) {
        if let Some(h) = self.hashes.get(row) {
            h.store(hash, Ordering::Relaxed);
        }
    }

    fn clear_all(&self) {
        for h in &self.hashes {
            h.store(0, Ordering::Relaxed);
        }
    }
}

struct Session {
    id: String,
    name: Option<String>,
    shell: String,
    cwd: String,
    created: chrono::DateTime<chrono::Utc>,
    last_attached: Option<chrono::DateTime<chrono::Utc>>,
    pty_master: Arc<Mutex<Box<dyn portable_pty::MasterPty + Send>>>,
    pty_writer: Arc<parking_lot::Mutex<Box<dyn Write + Send>>>,
    child: Option<Box<dyn portable_pty::Child + Send + Sync>>,
    rows: u16,
    cols: u16,
    attached_clients: Vec<AttachedClient>,
    backend: Arc<parking_lot::RwLock<Box<dyn VtBackend + Send>>>,
    interceptor: Arc<parking_lot::Mutex<OscInterceptor>>,
    #[allow(dead_code)]
    scrollback: Arc<parking_lot::Mutex<RingScrollback>>,
    pending_events: Arc<parking_lot::Mutex<Vec<TermEvent>>>,
    row_hashes: Arc<RowHashCache>,
    #[allow(dead_code)]
    pty_cmd_tx: Sender<PtyCommand>,
    shutdown: Arc<AtomicBool>,
    #[allow(dead_code)]
    backend_type: BackendType,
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
        backend_type: BackendType,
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

        let backend = create_backend(backend_type, rows, cols)?;
        let (pty_cmd_tx, _pty_cmd_rx) = bounded::<PtyCommand>(256);

        let pty_writer = pty_pair
            .master
            .take_writer()
            .context("Failed to get PTY writer")?;

        Ok(Self {
            id,
            name,
            shell,
            cwd,
            created: chrono::Utc::now(),
            last_attached: None,
            pty_master: Arc::new(Mutex::new(pty_pair.master)),
            pty_writer: Arc::new(parking_lot::Mutex::new(pty_writer)),
            child: Some(child),
            rows,
            cols,
            attached_clients: Vec::new(),
            backend: Arc::new(parking_lot::RwLock::new(backend)),
            interceptor: Arc::new(parking_lot::Mutex::new(OscInterceptor::new())),
            scrollback: Arc::new(parking_lot::Mutex::new(RingScrollback::new(10000))),
            pending_events: Arc::new(parking_lot::Mutex::new(Vec::new())),
            row_hashes: Arc::new(RowHashCache::new(rows as usize)),
            pty_cmd_tx,
            shutdown: Arc::new(AtomicBool::new(false)),
            backend_type,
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
        self.pty_master
            .lock()
            .unwrap()
            .resize(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .context("Failed to resize PTY")?;

        self.backend.write().resize(rows, cols)?;
        self.row_hashes.clear_all();

        Ok(())
    }

    fn process_pty_output(&self, data: &[u8]) -> Result<()> {
        let filtered = self.interceptor.lock().process(data);

        if !filtered.is_empty() {
            self.backend.write().process_input(&filtered)?;
        }

        Ok(())
    }

    fn get_frame(&self, force_full: bool) -> FrameData {
        let backend = self.backend.read();
        let cursor = backend.get_cursor();

        let mut changed_rows = Vec::with_capacity(self.rows as usize);

        for row_idx in 0..self.rows {
            let cells: Vec<SerializableCell> = (0..self.cols)
                .map(|col| backend.get_screen_cell(row_idx, col).into())
                .collect();

            let new_hash = hash_row(&cells);
            let old_hash = self.row_hashes.get(row_idx as usize);

            if force_full || new_hash != old_hash {
                self.row_hashes.set(row_idx as usize, new_hash);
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
        let mut events = self.pending_events.lock();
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

    fn get_binary_frame(&self, force_full: bool) -> BinaryFrameData {
        let backend = self.backend.read();
        let cursor = backend.get_cursor();

        let mut changed_rows = Vec::with_capacity(self.rows as usize);

        for row_idx in 0..self.rows {
            let cells: Vec<BinaryCell> = (0..self.cols)
                .map(|col| backend.get_screen_cell(row_idx, col).into())
                .collect();

            let new_hash = hash_binary_row(&cells);
            let old_hash = self.row_hashes.get(row_idx as usize);

            if force_full || new_hash != old_hash {
                self.row_hashes.set(row_idx as usize, new_hash);
                changed_rows.push(BinaryRowData {
                    index: row_idx,
                    hash: new_hash,
                    cells,
                });
            }
        }

        let events: Vec<BinaryTermEvent> = {
            let mut pending = self.pending_events.lock();
            pending
                .drain(..)
                .filter_map(|e| match e {
                    TermEvent::Bell => Some(BinaryTermEvent::Bell),
                    TermEvent::TitleChanged(title) => Some(BinaryTermEvent::TitleChanged(title)),
                    TermEvent::DirectoryChanged(path) => {
                        Some(BinaryTermEvent::DirectoryChanged(path))
                    }
                    TermEvent::ClipboardSet { data, .. } => {
                        Some(BinaryTermEvent::ClipboardSet(data))
                    }
                    _ => None,
                })
                .collect()
        };

        BinaryFrameData {
            rows: changed_rows,
            cursor_row: cursor.row,
            cursor_col: cursor.col,
            cursor_visible: true,
            title: backend.get_title(),
            directory: backend.get_directory(),
            num_rows: self.rows,
            num_cols: self.cols,
            is_full_frame: force_full,
            events,
        }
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

type Sessions = Arc<parking_lot::RwLock<HashMap<String, Session>>>;

struct Server {
    sessions: Sessions,
    socket_path: PathBuf,
    next_id: Arc<AtomicU64>,
    default_backend: BackendType,
}

impl Server {
    fn new(socket_path: PathBuf, default_backend: BackendType) -> Self {
        Self {
            sessions: Arc::new(parking_lot::RwLock::new(HashMap::new())),
            socket_path,
            next_id: Arc::new(AtomicU64::new(0)),
            default_backend,
        }
    }

    fn generate_id(&self) -> String {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        format!("{}", id)
    }

    fn start_pty_reader(&self, session_id: String) {
        let sessions = Arc::clone(&self.sessions);

        thread::spawn(move || {
            let (pty_reader, shutdown_flag) = {
                let sessions_lock = sessions.read();
                if let Some(session) = sessions_lock.get(&session_id) {
                    let master = session.pty_master.lock().unwrap();
                    match master.try_clone_reader() {
                        Ok(r) => (r, Arc::clone(&session.shutdown)),
                        Err(_) => return,
                    }
                } else {
                    return;
                }
            };

            let mut pty_reader = pty_reader;
            let mut buf = [0u8; 8192];
            let mut coalesce_buf = Vec::with_capacity(32768);
            let mut last_frame_time = std::time::Instant::now();
            const FRAME_INTERVAL: Duration = Duration::from_micros(6944); // ~144fps

            loop {
                if shutdown_flag.load(Ordering::Relaxed) {
                    break;
                }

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
                            let sessions_lock = sessions.read();
                            if let Some(session) = sessions_lock.get(&session_id) {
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

                        if should_send_frame {
                            last_frame_time = now;
                            if let Some(msg) = frame_msg {
                                broadcast_to_session(
                                    &sessions,
                                    &session_id,
                                    &msg,
                                    Some(ClientMode::Frame),
                                );
                            }
                            let sessions_lock = sessions.read();
                            if let Some(session) = sessions_lock.get(&session_id) {
                                let binary_frame = session.get_binary_frame(false);
                                drop(sessions_lock);
                                broadcast_binary_frame(&sessions, &session_id, &binary_frame);
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if !coalesce_buf.is_empty() {
                            let (frame_msg, binary_frame) = {
                                let sessions_lock = sessions.read();
                                if let Some(session) = sessions_lock.get(&session_id) {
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
                                    let bf = session.get_binary_frame(false);
                                    (Some(ServerMessage::Frame { frame: f, events }), Some(bf))
                                } else {
                                    (None, None)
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
                            if let Some(bf) = binary_frame {
                                broadcast_binary_frame(&sessions, &session_id, &bf);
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
        let mut sessions = self.sessions.write();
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
            if let Some(session) = sessions.get(&id) {
                session.shutdown.store(true, Ordering::Relaxed);
            }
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
        let mut client_mode = ClientMode::Raw;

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

                    // AttachRaw needs special handling: send Attached response
                    // and viewport dump BEFORE adding client to attached_clients,
                    // to prevent the PTY reader from broadcasting raw output
                    // (which contains alt-screen cursor positioning) to the client
                    // while it's still in normal screen mode.
                    if let ClientMessage::AttachRaw {
                        ref session_id,
                        force,
                    } = msg
                    {
                        self.handle_attach_raw(
                            session_id,
                            force,
                            &writer,
                            &mut client_mode,
                            &mut attached_session,
                        )?;
                        continue;
                    }

                    let response =
                        self.handle_message(msg, &writer, &mut attached_session, &mut client_mode)?;
                    send_message(&writer, &response)?;

                    // After Attach, send initial full frame so the client
                    // sees the current viewport immediately.
                    if matches!(response, ServerMessage::Attached { .. })
                        && client_mode == ClientMode::Frame
                    {
                        if let Some(ref sid) = attached_session {
                            let sessions = self.sessions.read();
                            if let Some(session) = sessions.get(sid) {
                                let frame = session.get_frame(true);
                                let events = session.drain_events();
                                let frame_msg =
                                    ServerMessage::Frame { frame, events };
                                drop(sessions);
                                let _ = send_message(&writer, &frame_msg);
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[vtermrs] Read error: {}", e);
                    break;
                }
            }
        }

        if let Some(session_id) = attached_session {
            let mut sessions = self.sessions.write();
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
        let sessions = self.sessions.read();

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

    fn handle_attach(
        &self,
        session_id: &str,
        writer: &Arc<Mutex<UnixStream>>,
        client_mode: &mut ClientMode,
        attached_session: &mut Option<String>,
        requested_mode: ClientMode,
    ) -> Result<ServerMessage> {
        let actual_id = self
            .find_session_id(session_id)
            .ok_or_else(|| anyhow::anyhow!("Session '{}' not found", session_id))?;

        let mut sessions = self.sessions.write();
        if let Some(session) = sessions.get_mut(&actual_id) {
            session.last_attached = Some(chrono::Utc::now());
            *client_mode = requested_mode;
            session.attached_clients.push(AttachedClient {
                writer: Arc::clone(writer),
                mode: *client_mode,
            });
            *attached_session = Some(actual_id.clone());

            let rows = session.rows;
            let cols = session.cols;

            drop(sessions);

            eprintln!(
                "[vtermrs] Attached to session: {} (mode: {:?})",
                actual_id, requested_mode
            );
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

    /// Handle AttachRaw with deferred client registration.
    /// Sends Attached response + viewport dump BEFORE adding the client
    /// to attached_clients, preventing the PTY reader from sending raw
    /// output to the client while it's still in normal screen mode.
    fn handle_attach_raw(
        &self,
        session_id: &str,
        _force: bool,
        writer: &Arc<Mutex<UnixStream>>,
        client_mode: &mut ClientMode,
        attached_session: &mut Option<String>,
    ) -> Result<()> {
        let actual_id = self
            .find_session_id(session_id)
            .ok_or_else(|| anyhow::anyhow!("Session '{}' not found", session_id))?;

        // Phase 1: Read session state and generate viewport dump (read lock only)
        let (rows, cols, viewport_data) = {
            let sessions = self.sessions.read();
            if let Some(session) = sessions.get(&actual_id) {
                let rows = session.rows;
                let cols = session.cols;
                let backend = session.backend.read();
                let cursor = backend.get_cursor();
                let is_alt = backend.is_alt_screen();

                let mut buf = Vec::with_capacity((rows as usize) * 256);

                if is_alt {
                    // Toggle alt screen off then on to force a clean state.
                    // If the client terminal was already in alt screen (from a
                    // previous attach that didn't clean up), \x1b[?1049h alone
                    // is a no-op in tmux (saved_grid != NULL → early return).
                    // Leaving first ensures fresh entry with cleared buffer.
                    buf.extend_from_slice(b"\x1b[?1049l\x1b[?1049h");
                }
                buf.extend_from_slice(b"\x1b[H\x1b[2J\x1b[0m");

                let mut prev_fg = Color::Default;
                let mut prev_bg = Color::Default;
                let mut prev_attrs = CellAttrs::empty();

                let all_rows = backend.get_screen_rows_batch(0, rows);
                for (row_idx, row_cells) in all_rows.iter().enumerate() {
                    let _ = write!(buf, "\x1b[{};1H", row_idx + 1);
                    for cell in row_cells {
                        if cell.width == 0 {
                            continue;
                        }
                        if cell.fg != prev_fg || cell.bg != prev_bg || cell.attrs != prev_attrs {
                            let _ = write!(buf, "\x1b[0");
                            if cell.attrs.contains(CellAttrs::BOLD) {
                                buf.extend_from_slice(b";1");
                            }
                            if cell.attrs.contains(CellAttrs::ITALIC) {
                                buf.extend_from_slice(b";3");
                            }
                            if cell.attrs.contains(CellAttrs::UNDERLINE) {
                                buf.extend_from_slice(b";4");
                            }
                            if cell.attrs.contains(CellAttrs::BLINK) {
                                buf.extend_from_slice(b";5");
                            }
                            if cell.attrs.contains(CellAttrs::REVERSE) {
                                buf.extend_from_slice(b";7");
                            }
                            if cell.attrs.contains(CellAttrs::STRIKE) {
                                buf.extend_from_slice(b";9");
                            }
                            match &cell.fg {
                                Color::Default => {}
                                Color::Indexed(n) => {
                                    let _ = write!(buf, ";38;5;{}", n);
                                }
                                Color::Rgb(r, g, b) => {
                                    let _ = write!(buf, ";38;2;{};{};{}", r, g, b);
                                }
                            }
                            match &cell.bg {
                                Color::Default => {}
                                Color::Indexed(n) => {
                                    let _ = write!(buf, ";48;5;{}", n);
                                }
                                Color::Rgb(r, g, b) => {
                                    let _ = write!(buf, ";48;2;{};{};{}", r, g, b);
                                }
                            }
                            buf.push(b'm');
                            prev_fg = cell.fg.clone();
                            prev_bg = cell.bg.clone();
                            prev_attrs = cell.attrs;
                        }
                        if cell.char_count > 0 {
                            let mut char_buf = [0u8; 4];
                            for i in 0..cell.char_count as usize {
                                if cell.chars[i] != '\0' {
                                    let s = cell.chars[i].encode_utf8(&mut char_buf);
                                    buf.extend_from_slice(s.as_bytes());
                                }
                            }
                        } else {
                            buf.push(b' ');
                        }
                    }
                }

                let _ = write!(buf, "\x1b[0m\x1b[{};{}H", cursor.row + 1, cursor.col + 1);

                (rows, cols, buf)
            } else {
                send_message(
                    writer,
                    &ServerMessage::Error {
                        code: "SESSION_NOT_FOUND".to_string(),
                        message: format!("Session {} does not exist", session_id),
                    },
                )?;
                return Ok(());
            }
        };

        // Phase 2: Send Attached response + viewport dump atomically
        // (before client is in attached_clients, so PTY reader can't interleave)
        send_message(
            writer,
            &ServerMessage::Attached {
                session_id: actual_id.clone(),
                rows,
                cols,
            },
        )?;
        send_message(
            writer,
            &ServerMessage::Output {
                data: viewport_data,
            },
        )?;

        // Phase 3: DON'T add client to attached_clients yet.
        // The client must first process the viewport dump, then send
        // ReadyForStream to start receiving live PTY output. This
        // prevents the PTY reader from racing with the viewport dump.
        *client_mode = ClientMode::Raw;
        *attached_session = Some(actual_id.clone());
        eprintln!(
            "[vtermrs] Attached to session: {} (mode: Raw, awaiting ReadyForStream)",
            actual_id
        );

        Ok(())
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
                backend,
            } => {
                let backend_type = backend.unwrap_or(self.default_backend);
                if let Some(ref n) = name {
                    let sessions = self.sessions.read();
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
                let session = Session::new(
                    session_id.clone(),
                    name,
                    shell,
                    args,
                    cwd,
                    env,
                    rows,
                    cols,
                    backend_type,
                )?;

                {
                    let mut sessions = self.sessions.write();
                    sessions.insert(session_id.clone(), session);
                }

                self.start_pty_reader(session_id.clone());

                eprintln!(
                    "[vtermrs] Created session: {} (backend: {:?})",
                    session_id, backend_type
                );
                Ok(ServerMessage::Created { session_id })
            }
            ClientMessage::Attach { session_id, .. } => {
                self.handle_attach(&session_id, writer, client_mode, attached_session, ClientMode::Frame)
            }
            ClientMessage::AttachBinary { session_id, .. } => {
                self.handle_attach(&session_id, writer, client_mode, attached_session, ClientMode::FrameBinary)
            }
            ClientMessage::AttachRaw { .. } => {
                // AttachRaw is intercepted in handle_client() before handle_message()
                // to implement the two-phase attach protocol (deferred client registration).
                // If this arm is reached, it means a code refactor broke the interception.
                unreachable!("AttachRaw must be handled in handle_client loop, not handle_message")
            }
            ClientMessage::Detach { session_id } => {
                let mut sessions = self.sessions.write();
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
                let mut sessions = self.sessions.write();
                let session_list: Vec<SessionInfo> =
                    sessions.values_mut().map(|s| s.to_info()).collect();

                Ok(ServerMessage::Sessions {
                    sessions: session_list,
                })
            }
            ClientMessage::Kill { session_id } => {
                let actual_id = self.find_session_id(&session_id);

                let mut sessions = self.sessions.write();
                let id_to_remove = actual_id.unwrap_or(session_id.clone());

                if let Some(session) = sessions.get(&id_to_remove) {
                    session.shutdown.store(true, Ordering::Relaxed);
                }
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
                let sessions = self.sessions.read();
                if let Some(session) = sessions.get(&session_id) {
                    let mut writer = session.pty_writer.lock();
                    if writer.write_all(&data).is_ok() {
                        let _ = writer.flush();
                    }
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
                let mut sessions = self.sessions.write();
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
            ClientMessage::ReadyForStream { session_id } => {
                let actual_id = self.find_session_id(&session_id)
                    .unwrap_or(session_id.clone());
                let mut sessions = self.sessions.write();
                if let Some(session) = sessions.get_mut(&actual_id) {
                    session.last_attached = Some(chrono::Utc::now());
                    session.attached_clients.push(AttachedClient {
                        writer: Arc::clone(writer),
                        mode: ClientMode::Raw,
                    });
                    eprintln!(
                        "[vtermrs] Client now streaming session: {}",
                        actual_id
                    );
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
        eprintln!("[vtermrs] Default backend: {:?}", self.default_backend);
        eprintln!("[vtermrs] Server started successfully");

        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let sessions = Arc::clone(&self.sessions);
                    let socket_path = self.socket_path.clone();
                    let default_backend = self.default_backend;
                    let next_id = Arc::clone(&self.next_id);

                    thread::spawn(move || {
                        let server = Server {
                            sessions,
                            socket_path,
                            next_id,
                            default_backend,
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

fn send_binary_frame(writer: &Arc<Mutex<UnixStream>>, frame: &BinaryFrameData) -> Result<()> {
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(frame)?;
    let len = bytes.len() as u32;
    let mut stream = writer.lock().unwrap();
    stream.write_all(&len.to_le_bytes())?;
    stream.write_all(&bytes)?;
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
        let sessions_lock = sessions.read();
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

    remove_failed_clients(sessions, session_id, &clients, &failed_indices);
}

fn broadcast_binary_frame(sessions: &Sessions, session_id: &str, frame: &BinaryFrameData) {
    let clients: Vec<AttachedClient> = {
        let sessions_lock = sessions.read();
        if let Some(session) = sessions_lock.get(session_id) {
            session
                .attached_clients
                .iter()
                .filter(|c| c.mode == ClientMode::FrameBinary)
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
        if send_binary_frame(&client.writer, frame).is_err() {
            failed_indices.push(idx);
        }
    }

    remove_failed_clients(sessions, session_id, &clients, &failed_indices);
}

fn remove_failed_clients(
    sessions: &Sessions,
    session_id: &str,
    clients: &[AttachedClient],
    failed_indices: &[usize],
) {
    if !failed_indices.is_empty() {
        let mut sessions_lock = sessions.write();
        if let Some(session) = sessions_lock.get_mut(session_id) {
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

fn ensure_server_running(socket_path: &PathBuf, backend: BackendType) -> Result<()> {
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

            let server = Server::new(socket_path_clone, backend);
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

fn cmd_list(socket_path: &PathBuf, backend: BackendType) -> Result<()> {
    ensure_server_running(socket_path, backend)?;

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

fn cmd_kill(socket_path: &PathBuf, session_id: &str, backend: BackendType) -> Result<()> {
    ensure_server_running(socket_path, backend)?;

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
    backend: BackendType,
) -> Result<()> {
    ensure_server_running(socket_path, backend)?;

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
        env: std::env::vars_os()
            .filter_map(|(k, v)| {
                Some((k.into_string().ok()?, v.into_string().ok()?))
            })
            .collect(),
        rows,
        cols,
        backend: Some(backend),
    })?;

    match response {
        ServerMessage::Created { session_id } => {
            if detached {
                let display = name.unwrap_or(session_id);
                println!("Created session: {}", display);
            } else {
                drop(client);
                cmd_attach(socket_path, Some(session_id), true, backend)?;
            }
        }
        ServerMessage::Error { code, message } => {
            bail!("Error [{}]: {}", code, message);
        }
        _ => bail!("Unexpected response"),
    }

    Ok(())
}

fn cmd_attach(
    socket_path: &PathBuf,
    session_id: Option<String>,
    force: bool,
    backend: BackendType,
) -> Result<()> {
    ensure_server_running(socket_path, backend)?;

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

    let response = client.send(&ClientMessage::AttachRaw {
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

    // Print attach info before viewport dump overwrites the screen
    // After AttachRaw, the server sends Attached (consumed above) followed by
    // Output{viewport_dump} in the BufReader buffer. Read it NOW before anything
    // else can interleave — the viewport dump must be written to stdout atomically
    // before the PTY reader starts broadcasting new output to this client.
    // NOTE: eprint is deferred until AFTER viewport dump to avoid shell text
    // appearing on the alt screen before the clear sequence.
    {
        let mut viewport_line = String::new();
        client.reader.read_line(&mut viewport_line)?;
        if let Ok(ServerMessage::Output { data }) = serde_json::from_str(&viewport_line) {
            let mut stdout = std::io::stdout();
            stdout.write_all(&data)?;
            stdout.flush()?;
        }
    }

    // Tell server we're ready to receive live PTY output.
    // This adds us to attached_clients — AFTER viewport dump is on screen.
    {
        let json = serde_json::to_string(&ClientMessage::ReadyForStream {
            session_id: session_id.clone(),
        })?;
        client.stream.write_all(json.as_bytes())?;
        client.stream.write_all(b"\n")?;
        client.stream.flush()?;
    }

    // Send resize fire-and-forget (don't use client.send which reads a response)
    let (term_cols, term_rows) = get_terminal_size();
    if term_rows != rows || term_cols != cols {
        let json = serde_json::to_string(&ClientMessage::Resize {
            session_id: session_id.clone(),
            rows: term_rows,
            cols: term_cols,
        })?;
        client.stream.write_all(json.as_bytes())?;
        client.stream.write_all(b"\n")?;
        client.stream.flush()?;
    }

    interactive_session(client, &session_id)?;

    Ok(())
}

fn interactive_session(client: Client, session_id: &str) -> Result<()> {
    use std::os::fd::BorrowedFd;

    // Print attach message BEFORE raw mode — the viewport dump (already written
    // to stdout in cmd_attach) will have overwritten this if in alt screen.
    // In normal screen mode, htop's next refresh will overwrite it.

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
    let reader = client.reader;
    let mut stream = client.stream;

    // Drain any data buffered in BufReader before switching to raw fd reads.
    // This is critical: during attach handshake, the server may send Output
    // messages (e.g., htop redraw from SIGWINCH bounce) that get buffered in
    // BufReader. If we don't drain them, they're lost when we switch to raw reads.
    let buffered = reader.buffer().to_vec();
    drop(reader);

    let mut line_buf = Vec::with_capacity(4096);
    // Process buffered data: extract complete lines and handle Output messages
    if !buffered.is_empty() {
        for &byte in &buffered {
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
                                let _ = stdout.write_all(b"\r\n[vtermrs] Session exited.\r\n");
                                let _ = stdout.flush();
                                return Ok(());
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
        // line_buf may contain a partial line — keep it for the poll loop
    }

    stream.set_nonblocking(true)?;

    let stream_fd = stream.as_raw_fd();
    let stdin_fd = 0i32;

    let mut read_buf = [0u8; 8192];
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

fn run_server_foreground(socket_path: PathBuf, backend: BackendType) -> Result<()> {
    let server = Server::new(socket_path.clone(), backend);

    let socket_path_clone = socket_path.clone();
    ctrlc::set_handler(move || {
        eprintln!("\n[vtermrs] Shutting down...");
        let _ = std::fs::remove_file(&socket_path_clone);
        std::process::exit(0);
    })?;

    server.run()
}

fn run_server_daemon(socket_path: PathBuf, backend: BackendType) -> Result<()> {
    if server_is_running(&socket_path) {
        println!("Server is already running at {}", socket_path.display());
        return Ok(());
    }

    use daemonize::Daemonize;

    let daemonize = Daemonize::new().working_directory("/tmp").umask(0o077);

    match daemonize.start() {
        Ok(_) => {
            let server = Server::new(socket_path, backend);
            server.run()
        }
        Err(e) => bail!("Failed to daemonize: {}", e),
    }
}

fn main() -> Result<()> {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }

    let cli = Cli::parse_from(std::env::args_os());
    let socket_path = get_socket_path();
    let backend = cli.backend;

    if cli.daemon {
        return run_server_daemon(socket_path, backend);
    }

    match cli.command {
        Some(Commands::List) => cmd_list(&socket_path, backend),
        Some(Commands::Attach { session, force }) => {
            cmd_attach(&socket_path, session, force, backend)
        }
        Some(Commands::New {
            name,
            shell,
            cwd,
            detached,
        }) => cmd_new(&socket_path, name, shell, cwd, detached, backend),
        Some(Commands::Kill { session }) => cmd_kill(&socket_path, &session, backend),
        Some(Commands::Server) => run_server_foreground(socket_path, backend),
        None => cmd_new(&socket_path, None, None, None, false, backend),
    }
}
