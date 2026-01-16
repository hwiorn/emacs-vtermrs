#![allow(dead_code)]

use anyhow::Result;
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;

use crate::backend::libvterm::LibvtermBackend;
use crate::backend::VtBackend;
use crate::event::{create_event_channel, SharedEventChannel, TermEvent};
use crate::renderer::BatchRenderer;

pub struct Term {
    pub backend: Arc<RwLock<LibvtermBackend>>,
    pub event_channel: SharedEventChannel,
    pub renderer: Mutex<BatchRenderer>,
    pub width: u16,
    pub height: u16,
}

impl Term {
    pub fn new(backend: LibvtermBackend, rows: u16, cols: u16) -> Result<Self> {
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        let backend = Arc::new(RwLock::new(backend));

        Ok(Self {
            backend,
            event_channel,
            renderer: Mutex::new(BatchRenderer::new()),
            width: cols,
            height: rows,
        })
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.width = cols;
        self.height = rows;
        self.backend.write().resize(rows, cols)?;
        Ok(())
    }

    pub fn write_input(&self, data: &[u8]) -> Result<()> {
        self.backend.write().process_input(data)?;
        Ok(())
    }

    pub fn read_output(&self, buf: &mut [u8]) -> usize {
        self.backend.write().output_read(buf)
    }

    pub fn drain_events(&self) -> Vec<TermEvent> {
        self.event_channel.drain()
    }

    pub fn has_pending_events(&self) -> bool {
        self.event_channel.has_pending()
    }
}
