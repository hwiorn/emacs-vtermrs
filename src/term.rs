#![allow(dead_code)]

use anyhow::Result;
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;

use crate::backend::VtBackend;
use crate::event::{create_event_channel, SharedEventChannel, TermEvent};
use crate::renderer::BatchRenderer;

pub trait BackendExt: VtBackend {
    fn set_event_sender(&mut self, tx: crate::event::EventSender);
    fn is_invalidated(&self) -> bool;
    fn clear_invalidated(&mut self);
}

pub struct Term<B: BackendExt + Send + Sync + 'static> {
    pub backend: Arc<RwLock<B>>,
    pub event_channel: SharedEventChannel,
    pub renderer: Mutex<BatchRenderer>,
    pub width: u16,
    pub height: u16,
}

impl<B: BackendExt + Send + Sync + 'static> Term<B> {
    pub fn new(mut backend: B, rows: u16, cols: u16) -> Result<Self> {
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

use crate::backend::libvterm::LibvtermBackend;

impl BackendExt for LibvtermBackend {
    fn set_event_sender(&mut self, tx: crate::event::EventSender) {
        LibvtermBackend::set_event_sender(self, tx);
    }

    fn is_invalidated(&self) -> bool {
        LibvtermBackend::is_invalidated(self)
    }

    fn clear_invalidated(&mut self) {
        LibvtermBackend::clear_invalidated(self);
    }
}

#[cfg(feature = "backend-ghostty")]
use crate::backend::ghostty::GhosttyBackend;

#[cfg(feature = "backend-ghostty")]
impl BackendExt for GhosttyBackend {
    fn set_event_sender(&mut self, tx: crate::event::EventSender) {
        GhosttyBackend::set_event_sender(self, tx);
    }

    fn is_invalidated(&self) -> bool {
        GhosttyBackend::is_invalidated(self)
    }

    fn clear_invalidated(&mut self) {
        GhosttyBackend::clear_invalidated(self);
    }
}

#[cfg(feature = "backend-wezterm")]
use crate::backend::wezterm::WeztermBackend;

#[cfg(feature = "backend-wezterm")]
impl BackendExt for WeztermBackend {
    fn set_event_sender(&mut self, tx: crate::event::EventSender) {
        WeztermBackend::set_event_sender(self, tx);
    }

    fn is_invalidated(&self) -> bool {
        WeztermBackend::is_invalidated(self)
    }

    fn clear_invalidated(&mut self) {
        WeztermBackend::clear_invalidated(self);
    }
}
