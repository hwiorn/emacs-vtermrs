#[cfg(feature = "backend-ghostty")]
use ghostty_vt::{encode_key_named, KeyModifiers, Terminal};

#[cfg(feature = "backend-ghostty")]
use unicode_width::UnicodeWidthChar;

use super::{
    Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, UnderlineStyle, VtBackend,
};
use anyhow::Result;

#[cfg(feature = "backend-ghostty")]
use crate::event::EventSender;

#[cfg(feature = "backend-ghostty")]
use crate::scrollback::ScrollbackLine;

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
    default_fg: (u8, u8, u8),
    default_bg: (u8, u8, u8),
    prev_alt_screen: bool,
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
        self.default_fg = fg;
        self.default_bg = bg;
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

    fn color_from_flags(&self, r: u8, g: u8, b: u8, color_flags: u8, is_fg: bool) -> Color {
        let default_bit = if is_fg { 0x01 } else { 0x02 };

        let color = if color_flags & default_bit != 0 {
            Color::Default
        } else {
            Color::Rgb(r, g, b)
        };

        // Debug: log color conversion for first few cells
        static mut DEBUG_COUNT: u32 = 0;
        unsafe {
            if DEBUG_COUNT < 20 {
                if let Ok(mut f) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open("/tmp/vtermrs-ghostty-color.log")
                {
                    use std::io::Write;
                    let _ = writeln!(
                        f,
                        "[color_from_flags] is_fg={}, r={}, g={}, b={}, color_flags={:#04x}, default_bit={:#04x}, result={:?}",
                        is_fg, r, g, b, color_flags, default_bit, color
                    );
                }
                DEBUG_COUNT += 1;
            }
        }

        color
    }

    pub fn get_row_text(&self, row: u16) -> String {
        self.terminal.dump_viewport_row(row).unwrap_or_default()
    }

    pub fn get_row_style_runs(&self, row: u16) -> Vec<ghostty_vt::StyleRun> {
        self.terminal
            .dump_viewport_row_style_runs(row)
            .unwrap_or_default()
    }

    pub fn get_row_combined(&self, row: u16) -> Option<ghostty_vt::RowData> {
        self.terminal.dump_viewport_row_combined(row).ok()
    }

    pub fn get_rows_batch(&self, start_row: u16, end_row: u16) -> Vec<ghostty_vt::RowData> {
        self.terminal
            .dump_viewport_rows_batch(start_row, end_row)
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

    pub fn is_alt_screen(&self) -> bool {
        self.terminal.is_alt_screen()
    }

    fn make_cell_from_style(&self, c: char, style: Option<&ghostty_vt::CellStyle>) -> Cell {
        let (fg, bg, attrs) = if let Some(s) = style {
            let fg = self.color_from_flags(s.fg.r, s.fg.g, s.fg.b, s.color_flags, true);
            let bg = self.color_from_flags(s.bg.r, s.bg.g, s.bg.b, s.color_flags, false);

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
            chars: {
                let mut chars = ['\0'; 6];
                chars[0] = c;
                chars
            },
            char_count: 1,
            width: c.width().unwrap_or(1) as u8,
            fg,
            bg,
            attrs,
            underline_style: UnderlineStyle::None,
            underline_color: None,
        }
    }

    fn get_viewport_row_cells(&self, row: u16) -> Vec<Cell> {
        let cols = self.cols;
        let cells_data = self.terminal.get_cells_batch(row, row + 1, cols);

        if cells_data.is_empty() {
            return vec![Cell::new(' '); cols as usize];
        }

        cells_data
            .into_iter()
            .map(|cell_data| {
                let fg = self.color_from_flags(
                    cell_data.fg.r,
                    cell_data.fg.g,
                    cell_data.fg.b,
                    cell_data.color_flags,
                    true,
                );
                let bg = self.color_from_flags(
                    cell_data.bg.r,
                    cell_data.bg.g,
                    cell_data.bg.b,
                    cell_data.color_flags,
                    false,
                );

                let mut attrs = CellAttrs::empty();
                if cell_data.flags & 0x02 != 0 {
                    attrs |= CellAttrs::BOLD;
                }
                if cell_data.flags & 0x04 != 0 {
                    attrs |= CellAttrs::ITALIC;
                }
                if cell_data.flags & 0x08 != 0 {
                    attrs |= CellAttrs::UNDERLINE;
                }
                if cell_data.flags & 0x01 != 0 {
                    attrs |= CellAttrs::REVERSE;
                }
                if cell_data.flags & 0x40 != 0 {
                    attrs |= CellAttrs::STRIKE;
                }

                let mut chars = ['\0'; 6];
                chars[0] = cell_data.char;

                Cell {
                    chars,
                    char_count: 1,
                    width: cell_data.width,
                    fg,
                    bg,
                    attrs,
                    underline_style: UnderlineStyle::None,
                    underline_color: None,
                }
            })
            .collect()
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
            default_fg: (255, 255, 255),
            default_bg: (0, 0, 0),
            prev_alt_screen: false,
        })
    }

    fn process_input(&mut self, data: &[u8]) -> Result<()> {
        self.terminal
            .feed(data)
            .map_err(|e| anyhow::anyhow!("Failed to feed data to terminal: {}", e))?;

        let scrollback_delta = self.terminal.take_scrollback_delta();
        if scrollback_delta > 0 {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("/tmp/vtermrs-ghostty-scrollback.log")
            {
                use std::io::Write;
                let _ = writeln!(
                    f,
                    "[scrollback] delta={}, scrollback_len={}",
                    scrollback_delta,
                    self.terminal.scrollback_len()
                );
            }

            for i in 0..scrollback_delta {
                let sb_index = (scrollback_delta - 1 - i) as u32;
                let text = self
                    .terminal
                    .dump_scrollback_row(sb_index)
                    .unwrap_or_default();
                let styles = self
                    .terminal
                    .dump_scrollback_row_cell_styles(sb_index)
                    .unwrap_or_default();

                let chars: Vec<char> = text.chars().collect();
                let cells: Vec<Cell> = (0..self.cols)
                    .map(|col| {
                        let c = chars.get(col as usize).copied().unwrap_or(' ');
                        let style = styles.get(col as usize);
                        self.make_cell_from_style(c, style)
                    })
                    .collect();

                let line = ScrollbackLine {
                    cells,
                    wrapped: false,
                };

                if let Some(ref tx) = self.event_tx {
                    tx.send(crate::event::TermEvent::ScrollbackPush(line));
                }
            }
        }

        let current_alt_screen = self.terminal.is_alt_screen();
        if current_alt_screen != self.prev_alt_screen {
            if let Some(ref tx) = self.event_tx {
                tx.send(crate::event::TermEvent::AltScreenChanged(
                    current_alt_screen,
                ));
            }
            self.prev_alt_screen = current_alt_screen;
            self.full_redraw = true;
        }

        if let Ok(dirty) = self.terminal.take_dirty_viewport_rows(self.rows) {
            if !dirty.is_empty() {
                // Filter out invalid row numbers
                self.dirty_rows = dirty.into_iter().filter(|&r| r < self.rows).collect();
                if !self.dirty_rows.is_empty() {
                    if let Ok(mut f) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("/tmp/vtermrs-ghostty-dirty.log")
                    {
                        use std::io::Write;
                        let cursor = self.terminal.cursor_position();
                        let _ = writeln!(
                            f,
                            "[process_input] dirty_rows={:?}, cursor={:?}, rows={}",
                            self.dirty_rows, cursor, self.rows
                        );
                    }
                    self.is_invalidated = true;
                }
            }
        }

        Ok(())
    }

    fn get_cell(&self, row: i32, col: u16) -> Cell {
        if row < 0 || row >= self.rows as i32 {
            return Cell::new(' ');
        }

        let cell_data = self.terminal.get_cell_at(row as u16, col);

        let fg = self.color_from_flags(
            cell_data.fg.r,
            cell_data.fg.g,
            cell_data.fg.b,
            cell_data.color_flags,
            true,
        );
        let bg = self.color_from_flags(
            cell_data.bg.r,
            cell_data.bg.g,
            cell_data.bg.b,
            cell_data.color_flags,
            false,
        );

        let mut attrs = CellAttrs::empty();
        if cell_data.flags & 0x02 != 0 {
            attrs |= CellAttrs::BOLD;
        }
        if cell_data.flags & 0x04 != 0 {
            attrs |= CellAttrs::ITALIC;
        }
        if cell_data.flags & 0x08 != 0 {
            attrs |= CellAttrs::UNDERLINE;
        }
        if cell_data.flags & 0x01 != 0 {
            attrs |= CellAttrs::REVERSE;
        }
        if cell_data.flags & 0x40 != 0 {
            attrs |= CellAttrs::STRIKE;
        }

        let mut chars = ['\0'; 6];
        chars[0] = cell_data.char;

        Cell {
            chars,
            char_count: 1,
            width: cell_data.width,
            fg,
            bg,
            attrs,
            underline_style: UnderlineStyle::None,
            underline_color: None,
        }
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("/tmp/vtermrs-render.log")
        {
            use std::io::Write;
            let _ = writeln!(
                f,
                "[ghostty resize] {}x{} -> {}x{}, setting full_redraw=true",
                self.rows, self.cols, rows, cols
            );
        }
        self.terminal
            .resize(cols, rows)
            .map_err(|e| anyhow::anyhow!("Failed to resize terminal: {}", e))?;
        self.rows = rows;
        self.cols = cols;
        self.full_redraw = true;
        self.is_invalidated = true;
        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        let pos = self
            .terminal
            .cursor_position()
            .map(|(col, row)| CursorPos {
                row: row.saturating_sub(1),
                col: col.saturating_sub(1),
            })
            .unwrap_or(CursorPos { row: 0, col: 0 });

        // Clamp cursor to valid range
        CursorPos {
            row: pos.row.min(self.rows.saturating_sub(1)),
            col: pos.col.min(self.cols.saturating_sub(1)),
        }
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

        // Clamp to valid range
        let start = start.min(self.rows.saturating_sub(1));
        let end = end.min(self.rows);

        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("/tmp/vtermrs-ghostty-debug.log")
        {
            use std::io::Write;
            let _ = writeln!(
                f,
                "[get_damage] rows={}, dirty_rows={:?}, start={}, end={}",
                self.rows, self.dirty_rows, start, end
            );
        }

        DamageRegion {
            start_row: start,
            end_row: end,
            is_full_redraw: false,
        }
    }

    fn clear_damage(&mut self) {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("/tmp/vtermrs-render.log")
        {
            use std::io::Write;
            let _ = writeln!(
                f,
                "[ghostty clear_damage] full_redraw was {}, dirty_rows count was {}",
                self.full_redraw,
                self.dirty_rows.len()
            );
        }

        // Clear dirty flags in ghostty
        self.terminal.clear_damage(self.rows);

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

    fn get_screen_cell(&self, row: u16, col: u16) -> Cell {
        if row >= self.rows || col >= self.cols {
            return Cell::new(' ');
        }
        let batch = self.get_screen_rows_batch(row, row + 1);
        if batch.is_empty() || col as usize >= batch[0].len() {
            Cell::new(' ')
        } else {
            batch[0][col as usize].clone()
        }
    }

    fn get_screen_line(&self, row: u16) -> Vec<Cell> {
        if row >= self.rows {
            return vec![Cell::new(' '); self.cols as usize];
        }

        let batch = self.get_screen_rows_batch(row, row + 1);
        if batch.is_empty() {
            vec![Cell::new(' '); self.cols as usize]
        } else {
            batch[0].clone()
        }
    }

    fn is_screen_eol(&self, row: u16, col: u16) -> bool {
        if row >= self.rows {
            return true;
        }

        let row_text = self.terminal.dump_viewport_row(row).unwrap_or_default();
        let chars: Vec<char> = row_text.chars().collect();

        for i in (col as usize)..chars.len() {
            if chars.get(i).copied().unwrap_or(' ') != ' ' {
                return false;
            }
        }
        true
    }

    fn is_alt_screen(&self) -> bool {
        self.terminal.is_alt_screen()
    }

    fn get_screen_rows_batch(&self, start_row: u16, end_row: u16) -> Vec<Vec<Cell>> {
        let cols = self.cols;

        let cells_data = self.terminal.get_cells_batch(start_row, end_row, cols);

        if start_row == 0 && !cells_data.is_empty() {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("/tmp/vtermrs-render.log")
            {
                use std::io::Write;
                let _ = writeln!(
                    f,
                    "[get_cells_batch] screen rows {}-{}, cells_data.len()={}",
                    start_row,
                    end_row,
                    cells_data.len()
                );
            }
        }

        if cells_data.is_empty() {
            return (start_row..end_row)
                .map(|_| vec![Cell::new(' '); cols as usize])
                .collect();
        }

        cells_data
            .chunks(cols as usize)
            .map(|row_cells| {
                let mut result = Vec::with_capacity(row_cells.len());

                for cell_data in row_cells.iter() {
                    let fg = self.color_from_flags(
                        cell_data.fg.r,
                        cell_data.fg.g,
                        cell_data.fg.b,
                        cell_data.color_flags,
                        true,
                    );
                    let bg = self.color_from_flags(
                        cell_data.bg.r,
                        cell_data.bg.g,
                        cell_data.bg.b,
                        cell_data.color_flags,
                        false,
                    );

                    let mut attrs = CellAttrs::empty();
                    if cell_data.flags & 0x02 != 0 {
                        attrs |= CellAttrs::BOLD;
                    }
                    if cell_data.flags & 0x04 != 0 {
                        attrs |= CellAttrs::ITALIC;
                    }
                    if cell_data.flags & 0x08 != 0 {
                        attrs |= CellAttrs::UNDERLINE;
                    }
                    if cell_data.flags & 0x01 != 0 {
                        attrs |= CellAttrs::REVERSE;
                    }
                    if cell_data.flags & 0x40 != 0 {
                        attrs |= CellAttrs::STRIKE;
                    }

                    let mut chars = ['\0'; 6];
                    chars[0] = cell_data.char;

                    result.push(Cell {
                        chars,
                        char_count: if cell_data.char == '\0' { 0 } else { 1 },
                        width: cell_data.width,
                        fg,
                        bg,
                        attrs,
                        underline_style: UnderlineStyle::None,
                        underline_color: None,
                    });
                }
                result
            })
            .collect()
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

    fn get_screen_cell(&self, _row: u16, _col: u16) -> Cell {
        Cell::new(' ')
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

    fn is_alt_screen(&self) -> bool {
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

    fn get_screen_rows_batch(&self, _start_row: u16, _end_row: u16) -> Vec<Vec<Cell>> {
        vec![vec![Cell::new(' '); self.cols as usize]; (_end_row - _start_row) as usize]
    }

    fn get_screen_line(&self, _row: u16) -> Vec<Cell> {
        vec![Cell::new(' '); self.cols as usize]
    }
}

#[cfg(feature = "backend-ghostty")]
unsafe impl Send for GhosttyBackend {}
#[cfg(feature = "backend-ghostty")]
unsafe impl Sync for GhosttyBackend {}
