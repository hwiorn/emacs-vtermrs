//! Ghostty VT backend using gpui-ghostty's custom Zig bindings.
//! Unlike ghostty-sys crate, this doesn't require Metal/GUI dependencies.

#[cfg(feature = "backend-ghostty")]
use ghostty_vt::{encode_key_named, KeyModifiers, Terminal};

use super::{Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, VtBackend};
use anyhow::Result;

#[cfg(feature = "backend-ghostty")]
use crate::event::EventSender;

#[cfg(feature = "backend-ghostty")]
struct RowCache {
    row: i32,
    chars: Vec<char>,
    styles: Vec<ghostty_vt::CellStyle>,
}

#[cfg(feature = "backend-ghostty")]
pub struct GhosttyBackend {
    terminal: Terminal,
    rows: u16,
    cols: u16,
    output_buffer: Vec<u8>,
    dirty_rows: Vec<u16>,
    full_redraw: bool,
    is_invalidated: bool,
    event_tx: Option<EventSender>,
    row_cache: std::cell::RefCell<Option<RowCache>>,
}

#[cfg(not(feature = "backend-ghostty"))]
pub struct GhosttyBackend {
    rows: u16,
    cols: u16,
}

#[cfg(feature = "backend-ghostty")]
impl GhosttyBackend {
    pub fn set_event_sender(&mut self, tx: EventSender) {
        self.event_tx = Some(tx);
    }

    pub fn is_invalidated(&self) -> bool {
        self.is_invalidated
    }

    pub fn clear_invalidated(&mut self) {
        self.is_invalidated = false;
    }

    pub fn set_default_colors(&mut self, fg: (u8, u8, u8), bg: (u8, u8, u8)) {
        self.terminal.set_default_colors(
            ghostty_vt::Rgb {
                r: fg.0,
                g: fg.1,
                b: fg.2,
            },
            ghostty_vt::Rgb {
                r: bg.0,
                g: bg.1,
                b: bg.2,
            },
        );
    }

    pub fn get_row_text(&self, row: u16) -> String {
        self.terminal.dump_viewport_row(row).unwrap_or_default()
    }

    pub fn get_row_style_runs(&self, row: u16) -> Vec<ghostty_vt::StyleRun> {
        self.terminal
            .dump_viewport_row_style_runs(row)
            .unwrap_or_default()
    }

    pub fn hyperlink_at(&self, col: u16, row: u16) -> Option<String> {
        self.terminal.hyperlink_at(col, row)
    }

    pub fn scroll_viewport(&mut self, delta: i32) -> Result<()> {
        self.terminal
            .scroll_viewport(delta)
            .map_err(|e| anyhow::anyhow!("scroll failed: {}", e))
    }
}

#[cfg(not(feature = "backend-ghostty"))]
impl GhosttyBackend {
    pub fn set_event_sender(&mut self, _tx: crate::event::EventSender) {}
    pub fn is_invalidated(&self) -> bool {
        false
    }
    pub fn clear_invalidated(&mut self) {}
}

#[cfg(feature = "backend-ghostty")]
impl VtBackend for GhosttyBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        let terminal = Terminal::new(cols, rows)
            .map_err(|e| anyhow::anyhow!("Failed to create ghostty terminal: {}", e))?;

        Ok(Self {
            terminal,
            rows,
            cols,
            output_buffer: Vec::with_capacity(256),
            dirty_rows: Vec::new(),
            full_redraw: true,
            is_invalidated: true,
            event_tx: None,
            row_cache: std::cell::RefCell::new(None),
        })
    }

    fn process_input(&mut self, data: &[u8]) -> Result<()> {
        self.terminal
            .feed(data)
            .map_err(|e| anyhow::anyhow!("Failed to feed data to terminal: {}", e))?;

        let scrollback_delta = self.terminal.take_scrollback_delta();
        if scrollback_delta > 0 {
            if let Some(ref tx) = self.event_tx {
                for _ in 0..scrollback_delta {
                    tx.send(crate::event::TermEvent::ScrollbackPush);
                }
            }
        }

        if let Ok(dirty) = self.terminal.take_dirty_viewport_rows(self.rows) {
            if !dirty.is_empty() {
                self.dirty_rows = dirty;
                self.is_invalidated = true;
                *self.row_cache.borrow_mut() = None;
            }
        }

        Ok(())
    }

    fn get_cell(&self, row: i32, col: u16) -> Cell {
        let empty_cell = Cell {
            char: ' ',
            width: 1,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
        };

        if row >= self.rows as i32 {
            return empty_cell;
        }

        let mut cache = self.row_cache.borrow_mut();
        let need_fetch = cache.as_ref().map_or(true, |c| c.row != row);

        if need_fetch {
            let (row_text, styles) = if row < 0 {
                let sb_index = (-row - 1) as u32;
                let text = self
                    .terminal
                    .dump_scrollback_row(sb_index)
                    .unwrap_or_default();
                let styles = self
                    .terminal
                    .dump_scrollback_row_cell_styles(sb_index)
                    .unwrap_or_default();
                (text, styles)
            } else {
                let text = self
                    .terminal
                    .dump_viewport_row(row as u16)
                    .unwrap_or_default();
                let styles = self
                    .terminal
                    .dump_viewport_row_cell_styles(row as u16)
                    .unwrap_or_default();
                (text, styles)
            };

            *cache = Some(RowCache {
                row,
                chars: row_text.chars().collect(),
                styles,
            });
        }

        let cached = cache.as_ref().unwrap();
        let c = cached.chars.get(col as usize).copied().unwrap_or(' ');
        let style = cached.styles.get(col as usize);

        let (fg, bg, attrs) = if let Some(s) = style {
            let fg = Color::Rgb(s.fg.r, s.fg.g, s.fg.b);
            let bg = Color::Rgb(s.bg.r, s.bg.g, s.bg.b);

            let mut attrs = CellAttrs::empty();
            if s.flags & 0x02 != 0 {
                attrs |= CellAttrs::BOLD;
            }
            if s.flags & 0x04 != 0 {
                attrs |= CellAttrs::ITALIC;
            }
            if s.flags & 0x08 != 0 {
                attrs |= CellAttrs::UNDERLINE;
            }
            if s.flags & 0x01 != 0 {
                attrs |= CellAttrs::REVERSE;
            }
            if s.flags & 0x40 != 0 {
                attrs |= CellAttrs::STRIKE;
            }

            (fg, bg, attrs)
        } else {
            (Color::Default, Color::Default, CellAttrs::empty())
        };

        Cell {
            char: c,
            width: 1,
            fg,
            bg,
            attrs,
        }
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.terminal
            .resize(cols, rows)
            .map_err(|e| anyhow::anyhow!("Failed to resize terminal: {}", e))?;
        self.rows = rows;
        self.cols = cols;
        self.full_redraw = true;
        self.is_invalidated = true;
        *self.row_cache.borrow_mut() = None;
        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        self.terminal
            .cursor_position()
            .map(|(col, row)| CursorPos {
                row: row.saturating_sub(1),
                col: col.saturating_sub(1),
            })
            .unwrap_or(CursorPos { row: 0, col: 0 })
    }

    fn is_eol(&self, row: i32, col: u16) -> bool {
        if row < 0 || row >= self.rows as i32 {
            return true;
        }

        let row_text = self
            .terminal
            .dump_viewport_row(row as u16)
            .unwrap_or_default();
        let chars: Vec<char> = row_text.chars().collect();

        for i in (col as usize)..chars.len() {
            if chars.get(i).copied().unwrap_or(' ') != ' ' {
                return false;
            }
        }
        true
    }

    fn get_title(&self) -> Option<String> {
        None
    }

    fn get_directory(&self) -> Option<String> {
        None
    }

    fn get_damage(&self) -> DamageRegion {
        if self.full_redraw {
            return DamageRegion {
                start_row: 0,
                end_row: self.rows,
                is_full_redraw: true,
            };
        }

        if self.dirty_rows.is_empty() {
            return DamageRegion::default();
        }

        let start = *self.dirty_rows.iter().min().unwrap_or(&0);
        let end = self.dirty_rows.iter().max().map(|&r| r + 1).unwrap_or(0);

        DamageRegion {
            start_row: start,
            end_row: end,
            is_full_redraw: false,
        }
    }

    fn clear_damage(&mut self) {
        self.dirty_rows.clear();
        self.full_redraw = false;
    }

    fn keyboard_unichar(&mut self, c: char, modifiers: Modifiers) {
        let mut buf = [0u8; 4];
        let s = c.encode_utf8(&mut buf);

        if modifiers.contains(Modifiers::CTRL) && c.is_ascii_alphabetic() {
            let ctrl_char = (c.to_ascii_lowercase() as u8) - b'a' + 1;
            self.output_buffer.push(ctrl_char);
            return;
        }

        if modifiers.contains(Modifiers::ALT) {
            self.output_buffer.push(0x1b);
        }

        self.output_buffer.extend_from_slice(s.as_bytes());
    }

    fn keyboard_key(&mut self, key: TermKey, modifiers: Modifiers) {
        let key_name = match key {
            TermKey::Enter => "enter",
            TermKey::Tab => "tab",
            TermKey::Backspace => "backspace",
            TermKey::Escape => "escape",
            TermKey::Up => "up",
            TermKey::Down => "down",
            TermKey::Left => "left",
            TermKey::Right => "right",
            TermKey::Insert => "insert",
            TermKey::Delete => "delete",
            TermKey::Home => "home",
            TermKey::End => "end",
            TermKey::PageUp => "pageup",
            TermKey::PageDown => "pagedown",
            TermKey::Function(n) => match n {
                1 => "f1",
                2 => "f2",
                3 => "f3",
                4 => "f4",
                5 => "f5",
                6 => "f6",
                7 => "f7",
                8 => "f8",
                9 => "f9",
                10 => "f10",
                11 => "f11",
                12 => "f12",
                _ => return,
            },
            _ => return,
        };

        let mods = KeyModifiers {
            shift: modifiers.contains(Modifiers::SHIFT),
            control: modifiers.contains(Modifiers::CTRL),
            alt: modifiers.contains(Modifiers::ALT),
            super_key: false,
        };

        if let Some(encoded) = encode_key_named(key_name, mods) {
            self.output_buffer.extend_from_slice(&encoded);
        }
    }

    fn keyboard_start_paste(&mut self) {
        self.output_buffer.extend_from_slice(b"\x1b[200~");
    }

    fn keyboard_end_paste(&mut self) {
        self.output_buffer.extend_from_slice(b"\x1b[201~");
    }

    fn keyboard_string(&mut self, s: &str) {
        self.output_buffer.extend_from_slice(s.as_bytes());
    }

    fn output_read(&mut self, buf: &mut [u8]) -> usize {
        let len = self.output_buffer.len().min(buf.len());
        buf[..len].copy_from_slice(&self.output_buffer[..len]);
        self.output_buffer.drain(..len);
        len
    }

    fn get_rows(&self) -> u16 {
        self.rows
    }

    fn get_cols(&self) -> u16 {
        self.cols
    }

    fn supports_scrollback(&self) -> bool {
        true
    }

    fn scrollback_len(&self) -> usize {
        self.terminal.scrollback_len() as usize
    }
}

#[cfg(not(feature = "backend-ghostty"))]
impl VtBackend for GhosttyBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        Ok(Self { rows, cols })
    }

    fn process_input(&mut self, _data: &[u8]) -> Result<()> {
        Ok(())
    }

    fn get_cell(&self, _row: i32, _col: u16) -> Cell {
        Cell {
            char: ' ',
            width: 1,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
        }
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.rows = rows;
        self.cols = cols;
        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        CursorPos { row: 0, col: 0 }
    }

    fn is_eol(&self, _row: i32, _col: u16) -> bool {
        false
    }

    fn get_title(&self) -> Option<String> {
        None
    }

    fn get_directory(&self) -> Option<String> {
        None
    }

    fn get_damage(&self) -> DamageRegion {
        DamageRegion::default()
    }

    fn clear_damage(&mut self) {}

    fn keyboard_unichar(&mut self, _c: char, _modifiers: Modifiers) {}
    fn keyboard_key(&mut self, _key: TermKey, _modifiers: Modifiers) {}
    fn keyboard_start_paste(&mut self) {}
    fn keyboard_end_paste(&mut self) {}

    fn output_read(&mut self, _buf: &mut [u8]) -> usize {
        0
    }

    fn get_rows(&self) -> u16 {
        self.rows
    }

    fn get_cols(&self) -> u16 {
        self.cols
    }
}

#[cfg(feature = "backend-ghostty")]
unsafe impl Send for GhosttyBackend {}
#[cfg(feature = "backend-ghostty")]
unsafe impl Sync for GhosttyBackend {}
