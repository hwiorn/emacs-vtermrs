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

    fn color_from_flags(&self, r: u8, g: u8, b: u8, color_flags: u8, palette_idx: u8, is_fg: bool) -> Color {
        let default_bit = if is_fg { 0x01 } else { 0x02 };
        if color_flags & default_bit != 0 {
            Color::Default
        } else {
            let palette_bit = if is_fg { 0x04 } else { 0x08 };
            if color_flags & palette_bit != 0 {
                Color::Indexed(palette_idx)
            } else {
                Color::Rgb(r, g, b)
            }
        }
    }

    fn underline_from_flags(color_flags: u8) -> UnderlineStyle {
        match (color_flags >> 4) & 0x07 {
            1 => UnderlineStyle::Single,
            2 => UnderlineStyle::Double,
            3 => UnderlineStyle::Curly,
            4 => UnderlineStyle::Dotted,
            5 => UnderlineStyle::Dashed,
            _ => UnderlineStyle::None,
        }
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
        let (fg, bg, attrs, ul_style) = if let Some(s) = style {
            let fg = self.color_from_flags(s.fg.r, s.fg.g, s.fg.b, s.color_flags, s.fg_palette_idx, true);
            let bg = self.color_from_flags(s.bg.r, s.bg.g, s.bg.b, s.color_flags, s.bg_palette_idx, false);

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
            if s.flags & 0x10 != 0 {
                attrs |= CellAttrs::DIM;
            }
            if s.flags & 0x20 != 0 {
                attrs |= CellAttrs::CONCEAL;
            }

            (fg, bg, attrs, Self::underline_from_flags(s.color_flags))
        } else {
            (Color::Default, Color::Default, CellAttrs::empty(), UnderlineStyle::None)
        };

        Cell {
            chars: {
                let mut chars = ['\0'; 6];
                chars[0] = c;
                chars
            },
            // Fix #18b: char_count=0 for null chars, consistent with get_screen_rows_batch
            char_count: if c == '\0' { 0 } else { 1 },
            width: c.width().unwrap_or(1) as u8,
            fg,
            bg,
            attrs,
            underline_style: ul_style,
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
            .enumerate()
            .map(|(col_idx, cell_data)| {
                let col = col_idx as u16;
                let fg = self.color_from_flags(cell_data.fg.r, cell_data.fg.g, cell_data.fg.b, cell_data.color_flags, cell_data.fg_palette_idx, true);
                let bg = self.color_from_flags(cell_data.bg.r, cell_data.bg.g, cell_data.bg.b, cell_data.color_flags, cell_data.bg_palette_idx, false);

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
                if cell_data.flags & 0x10 != 0 {
                    attrs |= CellAttrs::DIM;
                }
                if cell_data.flags & 0x20 != 0 {
                    attrs |= CellAttrs::CONCEAL;
                }

                let underline_color = self.terminal.get_cell_underline_color(row, col)
                    .map(|(r, g, b)| Color::Rgb(r, g, b));

                let extra_cps = self.terminal.get_cell_grapheme(row, col);
                let mut chars = ['\0'; 6];
                chars[0] = cell_data.char;
                let mut char_count: u8 = if cell_data.char == '\0' { 0 } else { 1 };
                for (i, cp) in extra_cps.iter().enumerate().take(5) {
                    chars[1 + i] = *cp;
                    char_count += 1;
                }

                Cell {
                    chars,
                    char_count,
                    width: cell_data.width,
                    fg,
                    bg,
                    attrs,
                    underline_style: Self::underline_from_flags(cell_data.color_flags),
                    underline_color,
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
            let scrollback_len = self.terminal.scrollback_len();
            for i in 0..scrollback_delta {
                // Read newly added lines at the END of scrollback history
                // index 0 = oldest line, scrollback_len-1 = newest
                let sb_index = (scrollback_len as i32 - scrollback_delta + i) as u32;
                let text = self
                    .terminal
                    .dump_scrollback_row(sb_index)
                    .unwrap_or_default();
                let styles = self
                    .terminal
                    .dump_scrollback_row_cell_styles(sb_index)
                    .unwrap_or_default();

                // Fix #18: Map characters to columns correctly for wide chars.
                // Characters and styles are indexed by character position,
                // but we need one Cell per column. Wide chars (width=2) occupy
                // two column slots: the char cell + a spacer cell (width=0).
                let chars: Vec<char> = text.chars().collect();
                let mut cells: Vec<Cell> = Vec::with_capacity(self.cols as usize);
                let mut char_idx = 0usize;
                let mut col = 0u16;
                while col < self.cols {
                    let c = chars.get(char_idx).copied().unwrap_or(' ');
                    let style = styles.get(char_idx);
                    let cell = self.make_cell_from_style(c, style);
                    let char_width = cell.width;
                    cells.push(cell);
                    col += 1;
                    // Insert spacer cells for wide characters
                    if char_width > 1 {
                        for _ in 1..char_width {
                            if col < self.cols {
                                cells.push(Cell {
                                    chars: ['\0'; 6],
                                    char_count: 0,
                                    width: 0,
                                    fg: Color::Default,
                                    bg: Color::Default,
                                    attrs: CellAttrs::empty(),
                                    underline_style: UnderlineStyle::None,
                                    underline_color: None,
                                });
                                col += 1;
                            }
                        }
                    }
                    char_idx += 1;
                }
                // Pad remaining columns with spaces
                while cells.len() < self.cols as usize {
                    cells.push(Cell::new(' '));
                }

                // Row 0 in viewport is the line about to scroll off.
                // If it was wrapped, the scrollback line is a continuation.
                let wrapped = self.terminal.row_is_wrapped(0);
                let line = ScrollbackLine {
                    cells,
                    wrapped,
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

        let fg = self.color_from_flags(cell_data.fg.r, cell_data.fg.g, cell_data.fg.b, cell_data.color_flags, cell_data.fg_palette_idx, true);
        let bg = self.color_from_flags(cell_data.bg.r, cell_data.bg.g, cell_data.bg.b, cell_data.color_flags, cell_data.bg_palette_idx, false);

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
        if cell_data.flags & 0x10 != 0 {
            attrs |= CellAttrs::DIM;
        }
        if cell_data.flags & 0x20 != 0 {
            attrs |= CellAttrs::CONCEAL;
        }

        let underline_color = self.terminal.get_cell_underline_color(row as u16, col)
            .map(|(r, g, b)| Color::Rgb(r, g, b));

        let extra_cps = self.terminal.get_cell_grapheme(row as u16, col);
        let mut chars = ['\0'; 6];
        chars[0] = cell_data.char;
        let mut char_count: u8 = if cell_data.char == '\0' { 0 } else { 1 };
        for (i, cp) in extra_cps.iter().enumerate().take(5) {
            chars[1 + i] = *cp;
            char_count += 1;
        }

        Cell {
            chars,
            char_count,
            width: cell_data.width,
            fg,
            bg,
            attrs,
            underline_style: Self::underline_from_flags(cell_data.color_flags),
            underline_color,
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
        self.terminal.get_title()
    }

    fn get_directory(&self) -> Option<String> {
        self.terminal.get_pwd().and_then(|url| {
            // OSC 7 sends "file://hostname/path" — extract just the path
            if let Some(rest) = url.strip_prefix("file://") {
                // Skip the hostname part (find the next '/')
                if let Some(slash_pos) = rest.find('/') {
                    Some(rest[slash_pos..].to_string())
                } else {
                    Some(rest.to_string())
                }
            } else {
                // Not a file:// URL, return as-is
                Some(url)
            }
        })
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

        DamageRegion {
            start_row: start,
            end_row: end,
            is_full_redraw: false,
        }
    }

    fn clear_damage(&mut self) {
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
                13 => "f13",
                14 => "f14",
                15 => "f15",
                16 => "f16",
                17 => "f17",
                18 => "f18",
                19 => "f19",
                20 => "f20",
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

        // DECCKM: In application cursor mode, unmodified arrow keys use SS3 sequences
        let app_cursor = self.terminal.is_app_cursor_keys();
        if app_cursor && !mods.shift && !mods.control && !mods.alt {
            let ss3_char = match key {
                TermKey::Up => Some('A'),
                TermKey::Down => Some('B'),
                TermKey::Right => Some('C'),
                TermKey::Left => Some('D'),
                TermKey::Home => Some('H'),
                TermKey::End => Some('F'),
                _ => None,
            };
            if let Some(ch) = ss3_char {
                self.output_buffer.extend_from_slice(&[0x1b, b'O', ch as u8]);
                return;
            }
        }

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

        if cells_data.is_empty() {
            return (start_row..end_row)
                .map(|_| vec![Cell::new(' '); cols as usize])
                .collect();
        }

        cells_data
            .chunks(cols as usize)
            .enumerate()
            .map(|(row_offset, row_cells)| {
                let cur_row = start_row + row_offset as u16;
                let mut result = Vec::with_capacity(row_cells.len());

                for (col_idx, cell_data) in row_cells.iter().enumerate() {
                    let col = col_idx as u16;
                    let fg = self.color_from_flags(cell_data.fg.r, cell_data.fg.g, cell_data.fg.b, cell_data.color_flags, cell_data.fg_palette_idx, true);
                    let bg = self.color_from_flags(cell_data.bg.r, cell_data.bg.g, cell_data.bg.b, cell_data.color_flags, cell_data.bg_palette_idx, false);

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
                    if cell_data.flags & 0x10 != 0 {
                        attrs |= CellAttrs::DIM;
                    }
                    if cell_data.flags & 0x20 != 0 {
                        attrs |= CellAttrs::CONCEAL;
                    }

                    let underline_color = self.terminal.get_cell_underline_color(cur_row, col)
                        .map(|(r, g, b)| Color::Rgb(r, g, b));

                    let extra_cps = self.terminal.get_cell_grapheme(cur_row, col);
                    let mut chars = ['\0'; 6];
                    chars[0] = cell_data.char;
                    let mut char_count: u8 = if cell_data.char == '\0' { 0 } else { 1 };
                    for (i, cp) in extra_cps.iter().enumerate().take(5) {
                        chars[1 + i] = *cp;
                        char_count += 1;
                    }

                    result.push(Cell {
                        chars,
                        char_count,
                        width: cell_data.width,
                        fg,
                        bg,
                        attrs,
                        underline_style: Self::underline_from_flags(cell_data.color_flags),
                        underline_color,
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
