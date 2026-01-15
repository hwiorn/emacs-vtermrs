use anyhow::Result;
use parking_lot::{RwLock, Mutex};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::io::{Read, Write};
use std::thread;

use crate::backend::VtBackend;
use crate::backend::libvterm::LibvtermBackend;
use crate::io::pty::Pty;
use crate::renderer::BatchRenderer;
use crate::event::{SharedEventChannel, TermEvent, create_event_channel};

pub struct Term {
    pub backend: Arc<RwLock<LibvtermBackend>>,
    pub event_channel: SharedEventChannel,
    pty_writer: Mutex<Box<dyn Write + Send>>,
    pub renderer: Mutex<BatchRenderer>,
    pub width: u16,
    pub height: u16,
    running: Arc<AtomicBool>,
    _pty: Arc<Mutex<Pty>>,
}

impl Term {
    pub fn new(backend: LibvtermBackend, rows: u16, cols: u16) -> Result<Self> {
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());
        
        let backend = Arc::new(RwLock::new(backend));
        
        let mut pty = Pty::spawn(cols, rows, "/bin/bash", &[])?;
        let pty_writer = pty.take_writer()?;
        let mut pty_reader = pty.try_clone_reader()?;
        
        let pty = Arc::new(Mutex::new(pty));
        let running = Arc::new(AtomicBool::new(true));
        
        let backend_clone = backend.clone();
        let running_clone = running.clone();
        let event_sender = event_channel.sender();
        
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while running_clone.load(Ordering::Relaxed) {
                match pty_reader.read(&mut buf) {
                    Ok(0) => {
                        event_sender.send(TermEvent::ProcessExited(0));
                        break;
                    }
                    Ok(n) => {
                        if let Err(e) = backend_clone.write().process_input(&buf[..n]) {
                            eprintln!("vterm: error processing input: {}", e);
                        }
                    }
                    Err(e) => {
                        if e.kind() != std::io::ErrorKind::Interrupted {
                            event_sender.send(TermEvent::ProcessExited(-1));
                            break;
                        }
                    }
                }
            }
        });

        Ok(Self {
            backend,
            event_channel,
            pty_writer: Mutex::new(pty_writer),
            renderer: Mutex::new(BatchRenderer::new()),
            width: cols,
            height: rows,
            running,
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

    pub fn write_to_pty(&self, data: &[u8]) -> Result<()> {
        let mut writer = self.pty_writer.lock();
        writer.write_all(data)?;
        writer.flush()?;
        Ok(())
    }

    pub fn flush_backend_output(&self) -> Result<()> {
        let mut buf = [0u8; 4096];
        loop {
            let n = self.backend.write().output_read(&mut buf);
            if n == 0 {
                break;
            }
            self.write_to_pty(&buf[..n])?;
        }
        Ok(())
    }

    pub fn drain_events(&self) -> Vec<TermEvent> {
        self.event_channel.drain()
    }

    pub fn has_pending_events(&self) -> bool {
        self.event_channel.has_pending()
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }
}
