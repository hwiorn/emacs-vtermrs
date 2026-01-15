use anyhow::Result;
use parking_lot::{RwLock, Mutex};
use std::sync::Arc;
use std::io::{Read, Write};
use std::thread;

use crate::backend::VtBackend;
use crate::io::pty::Pty;
use crate::renderer::RenderBuffer;

pub struct Term {
    pub backend: Arc<RwLock<Box<dyn VtBackend>>>,
    pub pty_writer: Mutex<Box<dyn Write + Send>>,
    pub render_buffer: Mutex<RenderBuffer>,
    pub width: u16,
    pub height: u16,
    _pty: Arc<Mutex<Pty>>, // Keep PTY alive
}

impl Term {
    pub fn new(backend: Box<dyn VtBackend>, rows: u16, cols: u16) -> Result<Self> {
        let backend = Arc::new(RwLock::new(backend));
        
        // Spawn PTY
        // TODO: Get shell from Emacs config or default
        let mut pty = Pty::spawn(cols, rows, "/bin/bash", &[])?;
        let pty_writer = pty.take_writer()?;
        let mut pty_reader = pty.try_clone_reader()?;
        
        let pty = Arc::new(Mutex::new(pty));
        
        // Spawn background thread for reading PTY output
        let backend_clone = backend.clone();
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                match pty_reader.read(&mut buf) {
                    Ok(0) => break, // EOF
                    Ok(n) => {
                        // Process input in backend (Write lock)
                        if let Err(e) = backend_clone.write().process_input(&buf[..n]) {
                            eprintln!("Error processing input: {}", e);
                        }
                    }
                    Err(_) => break, // Error
                }
            }
        });

        Ok(Self {
            backend,
            pty_writer: Mutex::new(pty_writer),
            render_buffer: Mutex::new(RenderBuffer::new()),
            width: cols,
            height: rows,
            _pty: pty,
        })
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.width = cols;
        self.height = rows;
        self.backend.write().resize(rows, cols)?;
        self._pty.lock().resize(rows, cols)?;
        Ok(())
    }

    pub fn write_input(&self, data: &[u8]) -> Result<()> {
        self.pty_writer.lock().write_all(data)?;
        self.pty_writer.lock().flush()?;
        Ok(())
    }
}
