#![allow(dead_code)]

use anyhow::Result;
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;

use crate::backend::VtBackend;
use crate::event::{create_event_channel, SharedEventChannel, TermEvent};
use crate::osc_interceptor::OscInterceptor;
use crate::renderer::BatchRenderer;
use crate::scrollback::{RingScrollback, ScrollbackLine};

pub trait BackendExt: VtBackend {
    fn set_event_sender(&mut self, tx: crate::event::EventSender);
    fn is_invalidated(&self) -> bool;
    fn clear_invalidated(&mut self);
}

pub struct Term<B: BackendExt + Send + Sync + 'static> {
    pub backend: Arc<RwLock<B>>,
    pub scrollback: Arc<RwLock<RingScrollback>>,
    pub event_channel: SharedEventChannel,
    pub renderer: Mutex<BatchRenderer>,
    pub interceptor: Mutex<OscInterceptor>,
    pub width: u16,
    pub height: u16,
}

impl<B: BackendExt + Send + Sync + 'static> Term<B> {
    pub fn new(mut backend: B, rows: u16, cols: u16) -> Result<Self> {
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        let mut interceptor = OscInterceptor::new();
        interceptor.set_event_sender(event_channel.sender());

        let backend = Arc::new(RwLock::new(backend));
        let scrollback = Arc::new(RwLock::new(RingScrollback::new(10000)));

        Ok(Self {
            backend,
            scrollback,
            event_channel,
            renderer: Mutex::new(BatchRenderer::new()),
            interceptor: Mutex::new(interceptor),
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
        let filtered = self.interceptor.lock().process(data);
        if !filtered.is_empty() {
            self.backend.write().process_input(&filtered)?;
        }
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

    pub fn push_scrollback(&self, line: ScrollbackLine) {
        self.scrollback.write().push(line);
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.read().len()
    }

    pub fn get_scrollback_line(&self, index: usize) -> Option<ScrollbackLine> {
        self.scrollback.read().get(index).cloned()
    }

    pub fn get_scrollback_lines_batch(&self, start: usize, end: usize) -> Vec<ScrollbackLine> {
        let guard = self.scrollback.read();
        (start..end).filter_map(|i| guard.get(i).cloned()).collect()
    }

    pub fn clear_scrollback(&self) {
        self.scrollback.write().clear();
    }

    pub fn pop_scrollback(&self) -> Option<ScrollbackLine> {
        self.scrollback.write().pop()
    }

    pub fn mouse_mode(&self) -> crate::osc_interceptor::MouseMode {
        self.interceptor.lock().mouse_mode().clone()
    }

    pub fn kitty_keyboard_flags(&self) -> crate::osc_interceptor::KittyKeyboardFlags {
        self.interceptor.lock().kitty_keyboard_flags().clone()
    }

    pub fn encode_mouse_event(&self, event: &crate::osc_interceptor::MouseEvent) -> Vec<u8> {
        self.interceptor.lock().encode_mouse_event(event)
    }

    pub fn set_mouse_mode(&self, mode: u16, enabled: bool) {
        self.interceptor.lock().set_mouse_mode(mode, enabled);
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
