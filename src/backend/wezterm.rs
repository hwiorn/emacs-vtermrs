use super::{Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, VtBackend};
use anyhow::Result;

#[cfg(feature = "backend-wezterm")]
use crate::event::{EventSender, TermEvent};

#[cfg(feature = "backend-wezterm")]
use crate::scrollback::ScrollbackLine;

#[cfg(feature = "backend-wezterm")]
use std::sync::Arc;

#[cfg(feature = "backend-wezterm")]
use parking_lot::RwLock;

#[cfg(feature = "backend-wezterm")]
#[derive(Debug)]
struct WeztermConfig {
    scrollback_size: usize,
}

#[cfg(feature = "backend-wezterm")]
impl wezterm_term::TerminalConfiguration for WeztermConfig {
    fn scrollback_size(&self) -> usize {
        self.scrollback_size
    }

    fn color_palette(&self) -> wezterm_term::color::ColorPalette {
        wezterm_term::color::ColorPalette::default()
    }
}

#[cfg(feature = "backend-wezterm")]
pub struct WeztermBackend {
    terminal: Arc<RwLock<wezterm_term::Terminal>>,
    rows: u16,
    cols: u16,
    output_buffer: Vec<u8>,
    is_invalidated: bool,
    event_tx: Option<EventSender>,
    prev_scrollback_len: usize,
    damage: DamageRegion,
    last_render_seqno: usize,
    prev_alt_screen: bool,
}

#[cfg(not(feature = "backend-wezterm"))]
pub struct WeztermBackend {
    rows: u16,
    cols: u16,
}

#[cfg(feature = "backend-wezterm")]
impl WeztermBackend {
    pub fn set_event_sender(&mut self, tx: EventSender) {
        self.event_tx = Some(tx);
    }

    pub fn is_invalidated(&self) -> bool {
        self.is_invalidated
    }

    pub fn clear_invalidated(&mut self) {
        self.is_invalidated = false;
    }

    pub fn set_default_colors(&mut self, _fg: (u8, u8, u8), _bg: (u8, u8, u8)) {
        // TODO: wezterm-term color configuration via palette
    }

    fn send_event(&self, event: TermEvent) {
        if let Some(ref tx) = self.event_tx {
            tx.send(event);
        }
    }

    fn convert_color(attr: wezterm_term::color::ColorAttribute) -> Color {
        match attr {
            wezterm_term::color::ColorAttribute::Default => Color::Default,
            wezterm_term::color::ColorAttribute::PaletteIndex(idx) => Color::Indexed(idx),
            wezterm_term::color::ColorAttribute::TrueColorWithDefaultFallback(c)
            | wezterm_term::color::ColorAttribute::TrueColorWithPaletteFallback(c, _) => {
                let (r, g, b, _) = c.to_srgb_u8();
                Color::Rgb(r, g, b)
            }
        }
    }

    fn convert_attrs(attrs: &wezterm_term::CellAttributes) -> CellAttrs {
        use wezterm_term::{Blink, Intensity, Underline};

        let mut cell_attrs = CellAttrs::empty();
        if attrs.intensity() == Intensity::Bold {
            cell_attrs |= CellAttrs::BOLD;
        }
        if attrs.italic() {
            cell_attrs |= CellAttrs::ITALIC;
        }
        if attrs.underline() != Underline::None {
            cell_attrs |= CellAttrs::UNDERLINE;
        }
        if attrs.blink() != Blink::None {
            cell_attrs |= CellAttrs::BLINK;
        }
        if attrs.reverse() {
            cell_attrs |= CellAttrs::REVERSE;
        }
        if attrs.strikethrough() {
            cell_attrs |= CellAttrs::STRIKE;
        }
        cell_attrs
    }

    fn compute_damage(&mut self) {
        let terminal = self.terminal.read();
        let current_seqno = terminal.current_seqno();

        if self.last_render_seqno == current_seqno {
            self.damage = DamageRegion {
                start_row: self.rows,
                end_row: 0,
                is_full_redraw: false,
            };
            return;
        }

        let screen = terminal.screen();
        let visible_range = 0..(self.rows as isize);
        let changed_rows = screen.get_changed_stable_rows(visible_range, self.last_render_seqno);
        let cursor_row = terminal.cursor_pos().y as u16;

        drop(terminal);
        self.last_render_seqno = current_seqno;

        if changed_rows.is_empty() {
            // Even if no rows changed, always include cursor row
            self.damage = DamageRegion {
                start_row: cursor_row,
                end_row: (cursor_row + 1).min(self.rows),
                is_full_redraw: false,
            };
        } else if changed_rows.len() as u16 >= self.rows / 2 {
            self.damage = DamageRegion {
                start_row: 0,
                end_row: self.rows,
                is_full_redraw: true,
            };
        } else {
            let min_row = *changed_rows.iter().min().unwrap_or(&0) as u16;
            let max_row = (*changed_rows.iter().max().unwrap_or(&0) + 1) as u16;
            // Always include cursor row in damage region
            let min_with_cursor = min_row.min(cursor_row);
            let max_with_cursor = max_row.max(cursor_row + 1);
            self.damage = DamageRegion {
                start_row: min_with_cursor,
                end_row: max_with_cursor.min(self.rows),
                is_full_redraw: false,
            };
        }
    }
}

#[cfg(not(feature = "backend-wezterm"))]
impl WeztermBackend {
    pub fn set_event_sender(&mut self, _tx: crate::event::EventSender) {}
    pub fn is_invalidated(&self) -> bool {
        false
    }
    pub fn clear_invalidated(&mut self) {}
    pub fn set_default_colors(&mut self, _fg: (u8, u8, u8), _bg: (u8, u8, u8)) {}
}

#[cfg(feature = "backend-wezterm")]
impl VtBackend for WeztermBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        let size = wezterm_term::TerminalSize {
            rows: rows as usize,
            cols: cols as usize,
            pixel_width: 0,
            pixel_height: 0,
            dpi: 0,
        };

        let config = Arc::new(WeztermConfig {
            scrollback_size: 10000,
        });

        let terminal =
            wezterm_term::Terminal::new(size, config, "vtermrs", "1.0", Box::<Vec<u8>>::default());

        Ok(Self {
            terminal: Arc::new(RwLock::new(terminal)),
            rows,
            cols,
            output_buffer: Vec::with_capacity(256),
            is_invalidated: true,
            event_tx: None,
            prev_scrollback_len: 0,
            damage: DamageRegion {
                start_row: 0,
                end_row: rows,
                is_full_redraw: true,
            },
            last_render_seqno: 0,
            prev_alt_screen: false,
        })
    }

    fn process_input(&mut self, data: &[u8]) -> Result<()> {
        {
            let mut terminal = self.terminal.write();
            terminal.advance_bytes(data);

            let current_scrollback = terminal.screen().scrollback_rows();
            let visible_rows = terminal.get_size().rows;
            let actual_scrollback = current_scrollback.saturating_sub(visible_rows);

            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("/tmp/vtermrs-render.log")
            {
                use std::io::Write;
                let _ = writeln!(
                    f,
                    "[wezterm process_input] current_sb={}, visible={}, actual={}, prev={}",
                    current_scrollback, visible_rows, actual_scrollback, self.prev_scrollback_len
                );
            }

            if actual_scrollback > self.prev_scrollback_len {
                let delta = actual_scrollback - self.prev_scrollback_len;
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open("/tmp/vtermrs-render.log")
                {
                    use std::io::Write;
                    let _ = writeln!(
                        f,
                        "[wezterm process_input] scrollback_delta={}, actual={}, prev={}, visible_rows={}",
                        delta, actual_scrollback, self.prev_scrollback_len, visible_rows
                    );
                }

                let screen = terminal.screen_mut();
                let mut lines_to_send = Vec::with_capacity(delta);

                for i in (0..delta).rev() {
                    let row_index = -(i as i32 + 1);
                    let phys_row = screen.scrollback_or_visible_row(row_index);
                    let line = screen.line_mut(phys_row);

                    // Debug: log first 40 chars of this line
                    let first_chars: String = (0..40.min(line.len()))
                        .filter_map(|col| line.get_cell(col).and_then(|c| c.str().chars().next()))
                        .collect();
                    if let Ok(mut f) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("/tmp/vtermrs-render.log")
                    {
                        use std::io::Write;
                        let _ = writeln!(
                            f,
                            "[wezterm read] i={}, row_index={}, phys_row={}, content={:?}",
                            i,
                            row_index,
                            phys_row,
                            first_chars.trim()
                        );
                    }

                    let cells: Vec<Cell> = (0..self.cols)
                        .map(|col| {
                            if col as usize >= line.len() {
                                return Cell {
                                    char: ' ',
                                    width: 1,
                                    fg: Color::Default,
                                    bg: Color::Default,
                                    attrs: CellAttrs::empty(),
                                };
                            }
                            match line.get_cell(col as usize) {
                                Some(c) => {
                                    let ch = c.str().chars().next().unwrap_or(' ');
                                    let attrs = c.attrs();
                                    Cell {
                                        char: ch,
                                        width: c.width() as u8,
                                        fg: Self::convert_color(attrs.foreground()),
                                        bg: Self::convert_color(attrs.background()),
                                        attrs: Self::convert_attrs(attrs),
                                    }
                                }
                                None => Cell {
                                    char: ' ',
                                    width: 1,
                                    fg: Color::Default,
                                    bg: Color::Default,
                                    attrs: CellAttrs::empty(),
                                },
                            }
                        })
                        .collect();

                    lines_to_send.push(ScrollbackLine {
                        cells,
                        wrapped: false,
                    });
                }

                drop(terminal);
                for line in lines_to_send {
                    self.send_event(TermEvent::ScrollbackPush(line));
                }
                self.prev_scrollback_len = actual_scrollback;
                self.damage = DamageRegion {
                    start_row: 0,
                    end_row: self.rows,
                    is_full_redraw: false,
                };
                self.is_invalidated = true;
                return Ok(());
            }
        }

        {
            let terminal = self.terminal.read();
            let current_alt_screen = terminal.is_alt_screen_active();
            if current_alt_screen != self.prev_alt_screen {
                drop(terminal);
                self.send_event(TermEvent::AltScreenChanged(current_alt_screen));
                self.prev_alt_screen = current_alt_screen;
                self.damage = DamageRegion {
                    start_row: 0,
                    end_row: self.rows,
                    is_full_redraw: true,
                };
            }
        }

        self.compute_damage();
        self.is_invalidated = true;
        Ok(())
    }

    fn get_cell(&self, row: i32, col: u16) -> Cell {
        if row < 0 {
            return Cell {
                char: ' ',
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
            };
        }

        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();
        let phys_row = screen.scrollback_or_visible_row(row);
        let line = screen.line_mut(phys_row);

        if col as usize >= line.len() {
            return Cell {
                char: ' ',
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
            };
        }

        let cell = line.get_cell(col as usize);
        match cell {
            Some(c) => {
                let ch: char = c.str().chars().next().unwrap_or(' ');
                let attrs = c.attrs();

                Cell {
                    char: ch,
                    width: c.width() as u8,
                    fg: Self::convert_color(attrs.foreground()),
                    bg: Self::convert_color(attrs.background()),
                    attrs: Self::convert_attrs(attrs),
                }
            }
            None => Cell {
                char: ' ',
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
            },
        }
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        let size = wezterm_term::TerminalSize {
            rows: rows as usize,
            cols: cols as usize,
            pixel_width: 0,
            pixel_height: 0,
            dpi: 0,
        };

        let mut terminal = self.terminal.write();
        terminal.resize(size);
        drop(terminal);

        self.rows = rows;
        self.cols = cols;
        self.last_render_seqno = 0;
        self.damage = DamageRegion {
            start_row: 0,
            end_row: rows,
            is_full_redraw: true,
        };
        self.is_invalidated = true;
        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        let terminal = self.terminal.read();
        let cursor = terminal.cursor_pos();
        CursorPos {
            row: cursor.y as u16,
            col: cursor.x as u16,
        }
    }

    fn is_eol(&self, row: i32, col: u16) -> bool {
        if row < 0 {
            return true;
        }

        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();

        for c in col as usize..self.cols as usize {
            if let Some(cell) = screen.get_cell(c, row as i64) {
                let ch = cell.str().chars().next().unwrap_or(' ');
                if ch != ' ' && ch != '\0' {
                    return false;
                }
            }
        }
        true
    }

    fn get_title(&self) -> Option<String> {
        let terminal = self.terminal.read();
        let title = terminal.get_title();
        if title.is_empty() {
            None
        } else {
            Some(title.to_string())
        }
    }

    fn get_directory(&self) -> Option<String> {
        let terminal = self.terminal.read();
        terminal.get_current_dir().map(|u| u.to_string())
    }

    fn get_damage(&self) -> DamageRegion {
        self.damage.clone()
    }

    fn clear_damage(&mut self) {
        self.damage = DamageRegion::default();
    }

    fn keyboard_unichar(&mut self, c: char, modifiers: Modifiers) {
        if modifiers.contains(Modifiers::CTRL) {
            let ctrl_char = match c {
                'a'..='z' => Some((c as u8) - b'a' + 1),
                'A'..='Z' => Some((c as u8) - b'A' + 1),
                '@' => Some(0),
                '[' => Some(27),
                '\\' => Some(28),
                ']' => Some(29),
                '^' => Some(30),
                '_' => Some(31),
                _ => None,
            };
            if let Some(byte) = ctrl_char {
                if modifiers.contains(Modifiers::ALT) {
                    self.output_buffer.push(0x1b);
                }
                self.output_buffer.push(byte);
                return;
            }
        }

        if modifiers.contains(Modifiers::ALT) {
            self.output_buffer.push(0x1b);
        }

        let mut buf = [0u8; 4];
        let encoded = c.encode_utf8(&mut buf);
        self.output_buffer.extend_from_slice(encoded.as_bytes());
    }

    fn keyboard_key(&mut self, key: TermKey, modifiers: Modifiers) {
        let base_seq: &[u8] = match key {
            TermKey::Enter => b"\r",
            TermKey::Tab => b"\t",
            TermKey::Backspace => b"\x7f",
            TermKey::Escape => b"\x1b",
            TermKey::Up => b"\x1b[A",
            TermKey::Down => b"\x1b[B",
            TermKey::Right => b"\x1b[C",
            TermKey::Left => b"\x1b[D",
            TermKey::Insert => b"\x1b[2~",
            TermKey::Delete => b"\x1b[3~",
            TermKey::Home => b"\x1b[H",
            TermKey::End => b"\x1b[F",
            TermKey::PageUp => b"\x1b[5~",
            TermKey::PageDown => b"\x1b[6~",
            TermKey::Function(1) => b"\x1bOP",
            TermKey::Function(2) => b"\x1bOQ",
            TermKey::Function(3) => b"\x1bOR",
            TermKey::Function(4) => b"\x1bOS",
            TermKey::Function(5) => b"\x1b[15~",
            TermKey::Function(6) => b"\x1b[17~",
            TermKey::Function(7) => b"\x1b[18~",
            TermKey::Function(8) => b"\x1b[19~",
            TermKey::Function(9) => b"\x1b[20~",
            TermKey::Function(10) => b"\x1b[21~",
            TermKey::Function(11) => b"\x1b[23~",
            TermKey::Function(12) => b"\x1b[24~",
            _ => return,
        };

        if modifiers.contains(Modifiers::ALT) && !base_seq.starts_with(b"\x1b") {
            self.output_buffer.push(0x1b);
        }

        self.output_buffer.extend_from_slice(base_seq);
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

    fn get_screen_cell(&self, row: u16, col: u16) -> Cell {
        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();
        let phys_row = screen.scrollback_or_visible_row(row as i32);
        let line = screen.line_mut(phys_row);

        if col as usize >= line.len() {
            return Cell {
                char: ' ',
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
            };
        }

        let cell = line.get_cell(col as usize);
        match cell {
            Some(c) => {
                let ch: char = c.str().chars().next().unwrap_or(' ');
                let attrs = c.attrs();

                Cell {
                    char: ch,
                    width: c.width() as u8,
                    fg: Self::convert_color(attrs.foreground()),
                    bg: Self::convert_color(attrs.background()),
                    attrs: Self::convert_attrs(attrs),
                }
            }
            None => Cell {
                char: ' ',
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
            },
        }
    }

    fn is_screen_eol(&self, row: u16, col: u16) -> bool {
        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();

        for c in col as usize..self.cols as usize {
            if let Some(cell) = screen.get_cell(c, row as i64) {
                let ch = cell.str().chars().next().unwrap_or(' ');
                if ch != ' ' && ch != '\0' {
                    return false;
                }
            }
        }
        true
    }

    fn is_alt_screen(&self) -> bool {
        let terminal = self.terminal.read();
        terminal.is_alt_screen_active()
    }

    fn scrollback_len(&self) -> usize {
        self.prev_scrollback_len
    }

    fn get_scrollback_line(&self, index: usize) -> Option<Vec<Cell>> {
        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();
        let sb_len = self.prev_scrollback_len;

        if index >= sb_len {
            return None;
        }

        let row_index = -((sb_len - index) as i32);
        let phys_row = screen.scrollback_or_visible_row(row_index);
        let line = screen.line_mut(phys_row);

        let cols = self.cols;
        let cells: Vec<Cell> = (0..cols)
            .map(|col| {
                if col as usize >= line.len() {
                    return Cell {
                        char: ' ',
                        width: 1,
                        fg: Color::Default,
                        bg: Color::Default,
                        attrs: CellAttrs::empty(),
                    };
                }
                match line.get_cell(col as usize) {
                    Some(c) => {
                        let ch: char = c.str().chars().next().unwrap_or(' ');
                        let attrs = c.attrs();
                        Cell {
                            char: ch,
                            width: c.width() as u8,
                            fg: Self::convert_color(attrs.foreground()),
                            bg: Self::convert_color(attrs.background()),
                            attrs: Self::convert_attrs(attrs),
                        }
                    }
                    None => Cell {
                        char: ' ',
                        width: 1,
                        fg: Color::Default,
                        bg: Color::Default,
                        attrs: CellAttrs::empty(),
                    },
                }
            })
            .collect();

        Some(cells)
    }

    fn get_scrollback_lines_batch(&self, start_index: usize, end_index: usize) -> Vec<Vec<Cell>> {
        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();
        let sb_len = self.prev_scrollback_len;
        let cols = self.cols;

        (start_index..end_index)
            .filter_map(|index| {
                if index >= sb_len {
                    return None;
                }

                let row_index = -((sb_len - index) as i32);
                let phys_row = screen.scrollback_or_visible_row(row_index);
                let line = screen.line_mut(phys_row);

                let cells: Vec<Cell> = (0..cols)
                    .map(|col| {
                        if col as usize >= line.len() {
                            return Cell {
                                char: ' ',
                                width: 1,
                                fg: Color::Default,
                                bg: Color::Default,
                                attrs: CellAttrs::empty(),
                            };
                        }
                        match line.get_cell(col as usize) {
                            Some(c) => {
                                let ch: char = c.str().chars().next().unwrap_or(' ');
                                let attrs = c.attrs();
                                Cell {
                                    char: ch,
                                    width: c.width() as u8,
                                    fg: Self::convert_color(attrs.foreground()),
                                    bg: Self::convert_color(attrs.background()),
                                    attrs: Self::convert_attrs(attrs),
                                }
                            }
                            None => Cell {
                                char: ' ',
                                width: 1,
                                fg: Color::Default,
                                bg: Color::Default,
                                attrs: CellAttrs::empty(),
                            },
                        }
                    })
                    .collect();

                Some(cells)
            })
            .collect()
    }

    fn get_screen_rows_batch(&self, start_row: u16, end_row: u16) -> Vec<Vec<Cell>> {
        let cols = self.cols;
        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();

        (start_row..end_row)
            .map(|row| {
                let phys_row = screen.scrollback_or_visible_row(row as i32);
                let line = screen.line_mut(phys_row);

                (0..cols)
                    .map(|col| {
                        if col as usize >= line.len() {
                            return Cell {
                                char: ' ',
                                width: 1,
                                fg: Color::Default,
                                bg: Color::Default,
                                attrs: CellAttrs::empty(),
                            };
                        }
                        match line.get_cell(col as usize) {
                            Some(c) => {
                                let ch: char = c.str().chars().next().unwrap_or(' ');
                                let attrs = c.attrs();
                                Cell {
                                    char: ch,
                                    width: c.width() as u8,
                                    fg: Self::convert_color(attrs.foreground()),
                                    bg: Self::convert_color(attrs.background()),
                                    attrs: Self::convert_attrs(attrs),
                                }
                            }
                            None => Cell {
                                char: ' ',
                                width: 1,
                                fg: Color::Default,
                                bg: Color::Default,
                                attrs: CellAttrs::empty(),
                            },
                        }
                    })
                    .collect()
            })
            .collect()
    }
}

#[cfg(not(feature = "backend-wezterm"))]
impl VtBackend for WeztermBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        Ok(Self { rows, cols })
    }

    fn process_input(&mut self, _data: &[u8]) -> Result<()> {
        Ok(())
    }

    fn get_screen_cell(&self, _row: u16, _col: u16) -> Cell {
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

    fn is_screen_eol(&self, _row: u16, _col: u16) -> bool {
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

#[cfg(feature = "backend-wezterm")]
unsafe impl Send for WeztermBackend {}
#[cfg(feature = "backend-wezterm")]
unsafe impl Sync for WeztermBackend {}

#[cfg(not(feature = "backend-wezterm"))]
unsafe impl Send for WeztermBackend {}
#[cfg(not(feature = "backend-wezterm"))]
unsafe impl Sync for WeztermBackend {}
