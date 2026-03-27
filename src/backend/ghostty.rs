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
    prev_cursor_visible: bool,
    prev_cursor_shape: u8,
    prev_reverse_video: bool,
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

    fn color_from_flags(&self, r: u8, g: u8, b: u8, color_flags: u8, _palette_idx: u8, is_fg: bool) -> Color {
        let default_bit = if is_fg { 0x01 } else { 0x02 };
        if color_flags & default_bit != 0 {
            // Use Ghostty's palette flag to distinguish true default from BCE:
            // - default_bit=1 + palette_bit=1: BCE (background color erase) — use RGB
            // - default_bit=1 + palette_bit=0: truly default color
            // This avoids fragile RGB equality checks that could false-positive
            // if a theme color coincidentally matches the default.
            let palette_bit = if is_fg { 0x04 } else { 0x08 };
            if color_flags & palette_bit != 0 {
                Color::Rgb(r, g, b)
            } else {
                Color::Default
            }
        } else {
            // Always use the resolved RGB values from Ghostty's theme.
            // Color::Indexed would be resolved through vtermrs's hardcoded palette
            // which doesn't match Ghostty's actual theme colors (e.g., Ghostty green
            // index 2 = (181,189,104) vs hardcoded #00E000).
            Color::Rgb(r, g, b)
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
            // GAP-13/14: blink is not encoded in the Zig flags byte.
            // The Zig `resolveStyle` only packs: inverse(0x01), bold(0x02),
            // italic(0x04), underline(0x08), faint(0x10), invisible(0x20),
            // strikethrough(0x40). No blink bit is available via this API.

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
            // GAP-46/47: underline color is not available for scrollback rows.
            // The `get_cell_underline_color` FFI call uses viewport coordinates
            // only; CellStyle (from dump_scrollback_row_cell_styles) does not
            // carry underline color. A new Zig API for scrollback underline
            // color would be required to fix this gap.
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
            prev_cursor_visible: true,
            prev_cursor_shape: 1, // block
            prev_reverse_video: false,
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

                // Fix GAP-18: use `i` instead of hardcoded 0 so that when
                // multiple rows scroll at once each row gets its own wrap flag.
                // row_is_wrapped uses viewport coordinates; row `i` in the
                // loop corresponds to the i-th scrolled viewport row.
                let wrapped = self.terminal.row_is_wrapped(i as u16);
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

        // Detect cursor visibility changes (DECTCEM)
        {
            let cursor_visible = self.terminal.is_cursor_visible();
            if cursor_visible != self.prev_cursor_visible {
                if let Some(ref tx) = self.event_tx {
                    tx.send(crate::event::TermEvent::CursorVisibilityChanged(cursor_visible));
                }
                self.prev_cursor_visible = cursor_visible;
            }
        }

        // Detect cursor shape changes (DECSCUSR)
        {
            let style = self.terminal.cursor_style();
            if style != self.prev_cursor_shape {
                let shape = match style {
                    1 => crate::osc_interceptor::CursorShape::Block,
                    2 => crate::osc_interceptor::CursorShape::Underline,
                    3 => crate::osc_interceptor::CursorShape::Bar,
                    _ => crate::osc_interceptor::CursorShape::Default,
                };
                if let Some(ref tx) = self.event_tx {
                    tx.send(crate::event::TermEvent::CursorShapeChanged(shape));
                }
                self.prev_cursor_shape = style;
            }
        }

        // Detect reverse video changes (DECSCNM)
        {
            let reverse_video = self.terminal.is_reverse_video();
            if reverse_video != self.prev_reverse_video {
                if let Some(ref tx) = self.event_tx {
                    tx.send(crate::event::TermEvent::ReverseVideoChanged(reverse_video));
                }
                self.prev_reverse_video = reverse_video;
            }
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

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        if rows == self.rows && cols == self.cols {
            return Ok(());
        }
        self.terminal
            .resize(cols, rows)
            .map_err(|e| anyhow::anyhow!("Failed to resize terminal: {}", e))?;
        self.rows = rows;
        self.cols = cols;
        // Ghostty internally reflows text on resize (when wraparound mode is on).
        // Drain any scrollback delta produced by reflow so our next process_input
        // sees a clean state. The full_redraw will rebuild the buffer from scratch.
        let _reflow_delta = self.terminal.take_scrollback_delta();
        self.full_redraw = true;
        self.is_invalidated = true;
        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        // Ghostty reports cursor coordinates as 1-based (row 1, col 1 = top-left).
        // vtermrs uses 0-based coordinates throughout, so subtract 1 from each.
        // `saturating_sub(1)` guards against an unexpected zero value from the
        // FFI layer without panicking.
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
        for c in col..self.cols {
            let cell = self.terminal.get_cell_at(row, c);
            if cell.char != ' ' && cell.char != '\0' {
                return false;
            }
            let bg_default = cell.color_flags & 0x02 != 0;
            if !bg_default {
                return false;
            }
        }
        true
    }

    fn is_alt_screen(&self) -> bool {
        self.terminal.is_alt_screen()
    }

    fn is_app_cursor_keys(&self) -> bool {
        self.terminal.is_app_cursor_keys()
    }

    fn is_reverse_video(&self) -> bool {
        self.terminal.is_reverse_video()
    }

    fn is_cursor_visible(&self) -> bool {
        self.terminal.is_cursor_visible()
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

// SAFETY: The terminal handle is an FFI-opaque pointer to a Zig-allocated
// terminal object. All access is serialized by the `Arc<RwLock<B>>` wrapper
// in `Term<B>`. All other fields (`output_buffer`, state flags, etc.) are
// plain Rust types with no shared mutable state.
#[cfg(feature = "backend-ghostty")]
unsafe impl Send for GhosttyBackend {}
#[cfg(feature = "backend-ghostty")]
unsafe impl Sync for GhosttyBackend {}

#[cfg(feature = "backend-ghostty")]
impl super::graphics::GraphicsCapable for GhosttyBackend {
    fn supported_protocols(&self) -> super::graphics::GraphicsProtocols {
        super::graphics::GraphicsProtocols::KITTY
    }

    fn drain_images(&mut self) -> Vec<super::graphics::DecodedImage> {
        if !self.terminal.kitty_graphics_dirty() {
            return Vec::new();
        }
        self.terminal.kitty_graphics_clear_dirty();
        self.get_visible_placements()
    }

    fn get_visible_placements(&self) -> Vec<super::graphics::DecodedImage> {
        let placements = self.terminal.get_kitty_placements();
        if placements.is_empty() {
            return Vec::new();
        }

        let mut images = Vec::with_capacity(placements.len());
        for p in &placements {
            if p.is_virtual {
                continue;
            }

            let source = self
                .terminal
                .get_kitty_image_data(p.image_id)
                .map(|data| crate::image_storage::ImageSource::Inline(data));

            images.push(super::graphics::DecodedImage {
                id: ((p.image_id as u64) << 32) | (p.placement_id as u64),
                source,
                pixel_width: if p.pixel_width > 0 {
                    Some(p.pixel_width)
                } else {
                    None
                },
                pixel_height: if p.pixel_height > 0 {
                    Some(p.pixel_height)
                } else {
                    None
                },
                display_rows: if p.display_rows > 0 {
                    Some(p.display_rows)
                } else {
                    None
                },
                display_cols: if p.display_columns > 0 {
                    Some(p.display_columns)
                } else {
                    None
                },
                screen_row: p.screen_row,
                screen_col: p.screen_col,
                format: super::graphics::DecodedImageFormat::Rgba,
                protocol: super::graphics::ImageProtocol::Kitty {
                    image_id: Some(p.image_id),
                    placement_id: if p.placement_id != 0 {
                        Some(p.placement_id)
                    } else {
                        None
                    },
                },
            });
        }
        images
    }
}

#[cfg(all(test, feature = "backend-ghostty"))]
mod ghostty_tests {
    use super::*;

    #[test]
    fn test_ghostty_color_flags_indexed() {
        // Feed ANSI indexed color sequences and check color_flags
        let mut backend = GhosttyBackend::new(80, 24).unwrap();
        // \e[31m = fg red (ANSI index 1), \e[42m = bg green (ANSI index 2)
        // \e[38;5;9m = fg bright red (index 9), \e[48;5;4m = bg blue (index 4)
        // \e[38;2;255;128;0m = fg true color RGB
        backend
            .process_input(b"\x1b[31mA\x1b[42mB\x1b[0m \x1b[38;5;9mD\x1b[48;5;4mE\x1b[0m \x1b[38;2;255;128;0mG\x1b[0m")
            .unwrap();

        let cells = backend.get_viewport_row_cells(0);
        for (i, cell) in cells.iter().take(8).enumerate() {
            let c = if cell.char_count > 0 { cell.chars[0] } else { ' ' };
            eprintln!(
                "col={} char={:?} fg={:?} bg={:?}",
                i, c, cell.fg, cell.bg
            );
        }

        // col 0: 'A' - fg should be Rgb (resolved from palette index 1), bg Default
        assert!(
            matches!(cells[0].fg, Color::Rgb(_, _, _)),
            "Expected Rgb for \\e[31m (palette index 1), got {:?}",
            cells[0].fg
        );

        // col 1: 'B' - fg Rgb (index 1), bg Rgb (index 2)
        assert!(
            matches!(cells[1].bg, Color::Rgb(_, _, _)),
            "Expected bg Rgb for \\e[42m (palette index 2), got {:?}",
            cells[1].bg
        );

        // col 3: 'D' - fg Rgb (resolved from palette index 9) via \e[38;5;9m
        assert!(
            matches!(cells[3].fg, Color::Rgb(_, _, _)),
            "Expected Rgb for \\e[38;5;9m (palette index 9), got {:?}",
            cells[3].fg
        );

        // col 4: 'E' - bg Rgb (resolved from palette index 4) via \e[48;5;4m
        assert!(
            matches!(cells[4].bg, Color::Rgb(_, _, _)),
            "Expected bg Rgb for \\e[48;5;4m (palette index 4), got {:?}",
            cells[4].bg
        );

        // col 6: 'G' - fg should be Rgb(255, 128, 0) or similar true color
        assert!(
            matches!(cells[6].fg, Color::Rgb(255, 128, 0)),
            "Expected Rgb(255,128,0) for \\e[38;2;255;128;0m, got {:?}",
            cells[6].fg
        );
    }

    #[test]
    fn test_ghostty_bce_color_consistency() {
        // BCE (Background Color Erase): set bg color, write text, erase to EOL
        // The erased cells should have the SAME color type as the text cells
        let mut backend = GhosttyBackend::new(80, 24).unwrap();
        // \e[42m = bg green (index 2), write "AB", then \e[K = erase to end of line
        backend
            .process_input(b"\x1b[42mAB\x1b[K")
            .unwrap();

        let cells = backend.get_viewport_row_cells(0);

        // col 0: 'A' with bg green
        eprintln!("col=0 char=A bg={:?}", cells[0].bg);
        // col 1: 'B' with bg green
        eprintln!("col=1 char=B bg={:?}", cells[1].bg);
        // col 2: ' ' (BCE erased) with bg green
        eprintln!("col=2 char=<space> bg={:?}", cells[2].bg);
        // col 10: ' ' (BCE erased) with bg green
        eprintln!("col=10 char=<space> bg={:?}", cells[10].bg);

        // Text cell bg
        let text_bg = &cells[0].bg;
        // BCE erased cell bg
        let bce_bg = &cells[2].bg;

        // Both should be the same color representation
        eprintln!("text_bg={:?} bce_bg={:?}", text_bg, bce_bg);

        // Raw cell data check
        let raw_text = backend.terminal.get_cell_at(0, 0);
        let raw_bce = backend.terminal.get_cell_at(0, 2);
        eprintln!(
            "raw text: color_flags=0x{:02x} bg_palette_idx={} bg=({},{},{})",
            raw_text.color_flags, raw_text.bg_palette_idx,
            raw_text.bg.r, raw_text.bg.g, raw_text.bg.b
        );
        eprintln!(
            "raw bce:  color_flags=0x{:02x} bg_palette_idx={} bg=({},{},{})",
            raw_bce.color_flags, raw_bce.bg_palette_idx,
            raw_bce.bg.r, raw_bce.bg.g, raw_bce.bg.b
        );

        // The critical assertion: text and BCE cells must produce the same Color
        assert_eq!(
            format!("{:?}", text_bg),
            format!("{:?}", bce_bg),
            "BCE cell bg color must match text cell bg color"
        );
    }

    #[test]
    fn test_ghostty_bce_256color_and_truecolor() {
        let mut backend = GhosttyBackend::new(80, 24).unwrap();
        // Row 0: 256-color bg (index 208 = orange) + BCE
        // Row 1: True color bg + BCE
        backend
            .process_input(b"\x1b[48;5;208mX\x1b[K\r\n\x1b[48;2;100;150;200mY\x1b[K")
            .unwrap();

        let row0 = backend.get_viewport_row_cells(0);
        let row1 = backend.get_viewport_row_cells(1);

        let raw_text_r0 = backend.terminal.get_cell_at(0, 0);
        let raw_bce_r0 = backend.terminal.get_cell_at(0, 5);
        let raw_text_r1 = backend.terminal.get_cell_at(1, 0);
        let raw_bce_r1 = backend.terminal.get_cell_at(1, 5);

        eprintln!("--- 256-color (index 208) ---");
        eprintln!("text: bg={:?} flags=0x{:02x} palette_idx={}", row0[0].bg, raw_text_r0.color_flags, raw_text_r0.bg_palette_idx);
        eprintln!("bce:  bg={:?} flags=0x{:02x} palette_idx={}", row0[5].bg, raw_bce_r0.color_flags, raw_bce_r0.bg_palette_idx);

        eprintln!("--- True color (100,150,200) ---");
        eprintln!("text: bg={:?} flags=0x{:02x} palette_idx={}", row1[0].bg, raw_text_r1.color_flags, raw_text_r1.bg_palette_idx);
        eprintln!("bce:  bg={:?} flags=0x{:02x} palette_idx={}", row1[5].bg, raw_bce_r1.color_flags, raw_bce_r1.bg_palette_idx);

        // 256-color: text and BCE should match
        assert_eq!(
            format!("{:?}", row0[0].bg), format!("{:?}", row0[5].bg),
            "256-color BCE mismatch: text={:?} bce={:?}", row0[0].bg, row0[5].bg
        );

        // True color: text and BCE should match
        assert_eq!(
            format!("{:?}", row1[0].bg), format!("{:?}", row1[5].bg),
            "True color BCE mismatch: text={:?} bce={:?}", row1[0].bg, row1[5].bg
        );
    }
}
