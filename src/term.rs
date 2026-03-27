#![allow(dead_code)]

use anyhow::Result;
use parking_lot::{Mutex, RwLock};
use std::sync::Arc;
use unicode_normalization::UnicodeNormalization;

use crate::backend::VtBackend;
use crate::event::{create_event_channel, SharedEventChannel, TermEvent};
use crate::osc_interceptor::OscInterceptor;
use crate::renderer::BatchRenderer;
use crate::scrollback::{RingScrollback, ScrollbackLine};

pub trait BackendExt: VtBackend {
    fn set_event_sender(&mut self, tx: crate::event::EventSender);
    fn is_invalidated(&self) -> bool;
    fn clear_invalidated(&mut self);

    fn graphics_protocols(&self) -> crate::backend::graphics::GraphicsProtocols {
        crate::backend::graphics::GraphicsProtocols::empty()
    }
    fn drain_images(&mut self) -> Vec<crate::backend::graphics::DecodedImage> {
        Vec::new()
    }
}

pub struct Term<B: BackendExt + Send + Sync + 'static> {
    pub backend: Arc<RwLock<B>>,
    pub scrollback: Arc<RwLock<RingScrollback>>,
    pub event_channel: SharedEventChannel,
    pub renderer: Mutex<BatchRenderer>,
    pub interceptor: Mutex<OscInterceptor>,
    pub width: u16,
    pub height: u16,
    pub directory: RwLock<Option<String>>,
}

impl<B: BackendExt + Send + Sync + 'static> Term<B> {
    pub fn new(mut backend: B, rows: u16, cols: u16) -> Result<Self> {
        Self::with_scrollback(backend, rows, cols, 10000)
    }

    pub fn with_scrollback(
        mut backend: B,
        rows: u16,
        cols: u16,
        max_scrollback: usize,
    ) -> Result<Self> {
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        let mut interceptor = OscInterceptor::new();
        interceptor.set_event_sender(event_channel.sender());
        interceptor.set_backend_protocols(backend.graphics_protocols());

        let backend = Arc::new(RwLock::new(backend));
        let capacity = max_scrollback.max(100); // minimum 100 lines
        let scrollback = Arc::new(RwLock::new(RingScrollback::new(capacity)));

        Ok(Self {
            backend,
            scrollback,
            event_channel,
            renderer: Mutex::new(BatchRenderer::new()),
            interceptor: Mutex::new(interceptor),
            width: cols,
            height: rows,
            directory: RwLock::new(None),
        })
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.width = cols;
        self.height = rows;
        self.backend.write().resize(rows, cols)?;
        self.scrollback.write().resize_columns(cols);
        Ok(())
    }

    pub fn write_input(&self, data: &[u8]) -> Result<()> {
        let filtered = self.interceptor.lock().process(data);
        if filtered.is_empty() {
            return Ok(());
        }

        // Safely normalize only non-ASCII sequences to NFC to fix macOS NFD issue
        let mut normalized = Vec::with_capacity(filtered.len());
        let mut i = 0;
        while i < filtered.len() {
            if filtered[i] < 0x80 {
                // ASCII / Escape sequences - pass through
                normalized.push(filtered[i]);
                i += 1;
            } else {
                // Potential UTF-8 sequence - collect and normalize
                let mut chunk = Vec::new();
                while i < filtered.len() && filtered[i] >= 0x80 {
                    chunk.push(filtered[i]);
                    i += 1;
                }
                if let Ok(s) = std::str::from_utf8(&chunk) {
                    let nfc: String = s.nfc().collect();
                    normalized.extend_from_slice(nfc.as_bytes());
                } else {
                    normalized.extend_from_slice(&chunk);
                }
            }
        }

        self.backend.write().process_input(&normalized)?;
        Ok(())
    }

    pub fn take_pending_responses(&self) -> Vec<Vec<u8>> {
        self.interceptor.lock().take_pending_responses()
    }

    pub fn set_supports_graphics(&self, supports: bool) {
        self.interceptor.lock().set_supports_graphics(supports);
    }

    pub fn set_cell_height(&self, height: u32) {
        self.interceptor.lock().set_cell_height(height);
    }

    pub fn clear_resize_pending(&self) {
        self.renderer.lock().clear_resize_pending();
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

    pub fn set_directory(&self, dir: String) {
        *self.directory.write() = Some(dir);
    }

    pub fn get_directory(&self) -> Option<String> {
        self.directory.read().clone()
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

    // NOTE: graphics_protocols() intentionally returns empty (default) until the
    // native image rendering pipeline is complete (drain_backend_images → PPM → renderer).
    // When enabled, images would bypass the interceptor but get dropped in drain_backend_images.
    // The GraphicsCapable impl exists and is ready — just uncomment these overrides
    // once the pixel→PPM conversion pipeline in lib.rs is implemented.
    //
    // fn graphics_protocols(&self) -> crate::backend::graphics::GraphicsProtocols {
    //     crate::backend::graphics::GraphicsProtocols::KITTY
    // }
    // fn drain_images(&mut self) -> Vec<crate::backend::graphics::DecodedImage> {
    //     use crate::backend::graphics::GraphicsCapable;
    //     GraphicsCapable::drain_images(self)
    // }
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

    // NOTE: graphics_protocols() intentionally returns empty (default) until the
    // native image rendering pipeline is complete. See Ghostty comment above.
    //
    // fn graphics_protocols(&self) -> crate::backend::graphics::GraphicsProtocols {
    //     use crate::backend::graphics::GraphicsProtocols;
    //     GraphicsProtocols::KITTY | GraphicsProtocols::SIXEL | GraphicsProtocols::ITERM2
    // }
    // fn drain_images(&mut self) -> Vec<crate::backend::graphics::DecodedImage> {
    //     self.extract_visible_images()
    // }
}

#[cfg(feature = "backend-libvtermrs")]
use crate::backend::libvtermrs::LibvtermrsBackend;

#[cfg(feature = "backend-libvtermrs")]
impl BackendExt for LibvtermrsBackend {
    fn set_event_sender(&mut self, tx: crate::event::EventSender) {
        LibvtermrsBackend::set_event_sender(self, tx);
    }

    fn is_invalidated(&self) -> bool {
        LibvtermrsBackend::is_invalidated(self)
    }

    fn clear_invalidated(&mut self) {
        LibvtermrsBackend::clear_invalidated(self);
    }
}

#[cfg(feature = "backend-alacritty")]
use crate::backend::alacritty::AlacrittyBackend;

#[cfg(feature = "backend-alacritty")]
impl BackendExt for AlacrittyBackend {
    fn set_event_sender(&mut self, tx: crate::event::EventSender) {
        AlacrittyBackend::set_event_sender(self, tx);
    }

    fn is_invalidated(&self) -> bool {
        AlacrittyBackend::is_invalidated(self)
    }

    fn clear_invalidated(&mut self) {
        AlacrittyBackend::clear_invalidated(self);
    }
}

fn normalize_input_to_nfc(data: &[u8]) -> Vec<u8> {
    let Ok(text) = std::str::from_utf8(data) else {
        return data.to_vec();
    };

    let mut result = Vec::with_capacity(data.len());
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // Escape sequence starts
            result.push(b'\x1b');
            // We need to collect the rest of the escape sequence without normalization
            while let Some(&next_c) = chars.peek() {
                if next_c.is_ascii_alphabetic() || next_c == '\\' || next_c == '\x07' {
                    result.extend(chars.next().unwrap().to_string().as_bytes());
                    break;
                }
                result.extend(chars.next().unwrap().to_string().as_bytes());
            }
        } else {
            // Normal text - collect until next escape and normalize
            let mut chunk = String::new();
            chunk.push(c);
            while let Some(&next_c) = chars.peek() {
                if next_c == '\x1b' {
                    break;
                }
                chunk.push(chars.next().unwrap());
            }
            let normalized: String = chunk.nfc().collect();
            result.extend_from_slice(normalized.as_bytes());
        }
    }

    result
}

fn find_escape_sequence_end(bytes: &[u8], start: usize) -> usize {
    if start >= bytes.len() || bytes[start] != 0x1b {
        return start;
    }

    let mut i = start + 1;
    if i >= bytes.len() {
        return i;
    }

    match bytes[i] {
        b'[' => {
            i += 1;
            while i < bytes.len() {
                let b = bytes[i];
                i += 1;
                if (0x40..=0x7e).contains(&b) {
                    break;
                }
            }
        }
        b']' => {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == 0x07 {
                    i += 1;
                    break;
                }
                if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                    i += 2;
                    break;
                }
                i += 1;
            }
        }
        b'P' | b'X' | b'^' | b'_' => {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                    i += 2;
                    break;
                }
                i += 1;
            }
        }
        0x20..=0x2f => {
            i += 1;
            while i < bytes.len() && (0x20..=0x2f).contains(&bytes[i]) {
                i += 1;
            }
            if i < bytes.len() && (0x30..=0x7e).contains(&bytes[i]) {
                i += 1;
            }
        }
        _ => {
            i += 1;
        }
    }

    i
}

fn find_next_escape_or_end(bytes: &[u8], start: usize) -> usize {
    for i in start..bytes.len() {
        if bytes[i] == 0x1b {
            return i;
        }
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_normalization::UnicodeNormalization;

    #[test]
    fn test_nfc_normalization_plain_text() {
        // NFD Korean "가" = U+1100 (ᄀ) + U+1161 (ᅡ) -> NFC "가" = U+AC00
        // Create NFD manually: 3 bytes for ᄀ + 3 bytes for ᅡ = 6 bytes
        let nfd: String = "가".nfd().collect();
        let nfd_bytes = nfd.as_bytes();

        assert_eq!(nfd_bytes.len(), 6, "NFD input should be 6 bytes");
        assert_eq!(nfd.chars().count(), 2, "NFD should have 2 codepoints");

        let result = normalize_input_to_nfc(nfd_bytes);
        let result_str = std::str::from_utf8(&result).unwrap();

        assert_eq!(result.len(), 3, "NFC output should be 3 bytes");
        assert_eq!(result_str.chars().count(), 1, "NFC should be single char");
    }

    #[test]
    fn test_nfc_normalization_with_escape_sequences() {
        // ESC[32m + NFD "가" + ESC[0m
        let nfd_korean: String = "가".nfd().collect();
        let mut input = Vec::new();
        input.extend_from_slice(b"\x1b[32m");
        input.extend_from_slice(nfd_korean.as_bytes());
        input.extend_from_slice(b"\x1b[0m");

        let result = normalize_input_to_nfc(&input);

        assert!(result.starts_with(b"\x1b[32m"));
        assert!(result.ends_with(b"\x1b[0m"));

        let text_start = 5;
        let text_end = result.len() - 4;
        let text = std::str::from_utf8(&result[text_start..text_end]).unwrap();
        assert_eq!(text.chars().count(), 1, "Korean should be single NFC char");
    }

    #[test]
    fn test_nfc_normalization_preserves_ascii() {
        let input = b"Hello, World!";
        let result = normalize_input_to_nfc(input);
        assert_eq!(result, input.to_vec());
    }

    #[test]
    fn test_nfc_normalization_preserves_osc_sequences() {
        let input = b"\x1b]7;file:///path/to/dir\x07";
        let result = normalize_input_to_nfc(input);
        assert_eq!(result, input.to_vec());
    }

    #[test]
    fn test_nfc_normalization_complex_filename() {
        let nfd_filename: String = "한글파일.txt".nfd().collect();
        let mut input = Vec::new();
        input.extend_from_slice(b"-rw-r--r--  1 user  staff  1234 Jan 18 ");
        input.extend_from_slice(nfd_filename.as_bytes());
        input.extend_from_slice(b"\n");

        let result = normalize_input_to_nfc(&input);
        let result_str = std::str::from_utf8(&result).unwrap();

        assert!(result.len() < input.len(), "NFC should be shorter than NFD");
        assert!(result_str.contains("한글파일.txt"));
    }
}
