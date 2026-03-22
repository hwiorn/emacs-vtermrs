use crate::backend::{
    Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, UnderlineStyle, VtBackend,
};
use anyhow::Result;

#[cfg(feature = "backend-alacritty")]
use crate::event::{EventSender, TermEvent};
#[cfg(feature = "backend-alacritty")]
use crate::scrollback::ScrollbackLine;
#[cfg(feature = "backend-alacritty")]
use alacritty_terminal::grid::Dimensions;
#[cfg(feature = "backend-alacritty")]
use alacritty_terminal::index::{Column, Line, Point};
#[cfg(feature = "backend-alacritty")]
use alacritty_terminal::term::cell::Flags;
#[cfg(feature = "backend-alacritty")]
use alacritty_terminal::term::{Config, Term};
#[cfg(feature = "backend-alacritty")]
use alacritty_terminal::vte::ansi::Processor;
#[cfg(feature = "backend-alacritty")]
use parking_lot::RwLock;
#[cfg(feature = "backend-alacritty")]
use std::sync::Arc;

/// Size information for terminal dimensions
#[cfg(feature = "backend-alacritty")]
#[derive(Debug, Clone, Copy)]
struct TermSize {
    columns: usize,
    screen_lines: usize,
}

#[cfg(feature = "backend-alacritty")]
impl TermSize {
    fn new(columns: usize, screen_lines: usize) -> Self {
        Self {
            columns,
            screen_lines,
        }
    }
}

#[cfg(feature = "backend-alacritty")]
impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.screen_lines
    }

    fn screen_lines(&self) -> usize {
        self.screen_lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

/// Void event listener that discards all events
#[cfg(feature = "backend-alacritty")]
#[derive(Debug, Clone, Copy)]
struct VoidListener;

#[cfg(feature = "backend-alacritty")]
impl alacritty_terminal::event::EventListener for VoidListener {
    fn send_event(&self, _event: alacritty_terminal::event::Event) {}
}

pub struct AlacrittyBackend {
    #[cfg(feature = "backend-alacritty")]
    term: Arc<RwLock<Term<VoidListener>>>,
    #[cfg(feature = "backend-alacritty")]
    parser: RwLock<Processor>,
    rows: u16,
    cols: u16,
    #[cfg(feature = "backend-alacritty")]
    output_buffer: Vec<u8>,
    #[cfg(feature = "backend-alacritty")]
    is_invalidated: bool,
    #[cfg(feature = "backend-alacritty")]
    event_tx: Option<EventSender>,
    #[cfg(feature = "backend-alacritty")]
    prev_scrollback_len: usize,
    #[cfg(feature = "backend-alacritty")]
    prev_alt_screen: bool,
}

#[cfg(feature = "backend-alacritty")]
impl AlacrittyBackend {
    pub fn set_event_sender(&mut self, tx: EventSender) {
        self.event_tx = Some(tx);
    }

    pub fn is_invalidated(&self) -> bool {
        self.is_invalidated
    }

    pub fn clear_invalidated(&mut self) {
        self.is_invalidated = false;
    }

    fn convert_color(color: &alacritty_terminal::vte::ansi::Color) -> Color {
        use alacritty_terminal::vte::ansi::Color as AColor;
        use alacritty_terminal::vte::ansi::NamedColor;

        match color {
            AColor::Named(NamedColor::Foreground) | AColor::Named(NamedColor::Background) => {
                Color::Default
            }
            AColor::Named(named) => {
                let idx = match named {
                    NamedColor::Black => 0,
                    NamedColor::Red => 1,
                    NamedColor::Green => 2,
                    NamedColor::Yellow => 3,
                    NamedColor::Blue => 4,
                    NamedColor::Magenta => 5,
                    NamedColor::Cyan => 6,
                    NamedColor::White => 7,
                    NamedColor::BrightBlack => 8,
                    NamedColor::BrightRed => 9,
                    NamedColor::BrightGreen => 10,
                    NamedColor::BrightYellow => 11,
                    NamedColor::BrightBlue => 12,
                    NamedColor::BrightMagenta => 13,
                    NamedColor::BrightCyan => 14,
                    NamedColor::BrightWhite => 15,
                    _ => return Color::Default,
                };
                Color::Indexed(idx)
            }
            AColor::Spec(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
            AColor::Indexed(idx) => Color::Indexed(*idx),
        }
    }

    fn convert_attrs(flags: Flags) -> CellAttrs {
        let mut attrs = CellAttrs::empty();

        if flags.contains(Flags::BOLD) {
            attrs |= CellAttrs::BOLD;
        }
        if flags.contains(Flags::ITALIC) {
            attrs |= CellAttrs::ITALIC;
        }
        if flags.contains(Flags::UNDERLINE)
            || flags.contains(Flags::DOUBLE_UNDERLINE)
            || flags.contains(Flags::UNDERCURL)
            || flags.contains(Flags::DOTTED_UNDERLINE)
            || flags.contains(Flags::DASHED_UNDERLINE)
        {
            attrs |= CellAttrs::UNDERLINE;
        }
        if flags.contains(Flags::STRIKEOUT) {
            attrs |= CellAttrs::STRIKE;
        }
        if flags.contains(Flags::INVERSE) {
            attrs |= CellAttrs::REVERSE;
        }

        attrs
    }

    fn convert_underline_style(flags: Flags) -> UnderlineStyle {
        if flags.contains(Flags::UNDERCURL) {
            UnderlineStyle::Curly
        } else if flags.contains(Flags::DOUBLE_UNDERLINE) {
            UnderlineStyle::Double
        } else if flags.contains(Flags::DOTTED_UNDERLINE) {
            UnderlineStyle::Dotted
        } else if flags.contains(Flags::DASHED_UNDERLINE) {
            UnderlineStyle::Dashed
        } else if flags.contains(Flags::UNDERLINE) {
            UnderlineStyle::Single
        } else {
            UnderlineStyle::None
        }
    }

    fn cell_from_alacritty(cell: &alacritty_terminal::term::cell::Cell) -> Cell {
        use unicode_width::UnicodeWidthChar;

        let c = cell.c;
        let fg = Self::convert_color(&cell.fg);
        let bg = Self::convert_color(&cell.bg);
        let attrs = Self::convert_attrs(cell.flags);
        let underline_style = Self::convert_underline_style(cell.flags);

        let mut chars = ['\0'; 6];
        chars[0] = c;
        let mut char_count = 1u8;

        if let Some(zerowidth) = cell.zerowidth() {
            for (i, extra) in zerowidth.iter().take(5).enumerate() {
                chars[i + 1] = *extra;
                char_count += 1;
            }
        }

        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            0
        } else {
            c.width().unwrap_or(1) as u8
        };

        // Fix #19b: spacer cells and null chars should have char_count=0
        if width == 0 || c == '\0' {
            char_count = 0;
        }

        Cell {
            chars,
            char_count,
            width,
            fg,
            bg,
            attrs,
            underline_style,
            underline_color: None,
        }
    }
}

#[cfg(feature = "backend-alacritty")]
impl VtBackend for AlacrittyBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        let size = TermSize::new(cols as usize, rows as usize);
        let config = Config::default();
        let term = Term::new(config, &size, VoidListener);

        Ok(Self {
            term: Arc::new(RwLock::new(term)),
            parser: RwLock::new(Processor::new()),
            rows,
            cols,
            output_buffer: Vec::with_capacity(256),
            is_invalidated: true,
            event_tx: None,
            prev_scrollback_len: 0,
            prev_alt_screen: false,
        })
    }

    fn process_input(&mut self, data: &[u8]) -> Result<()> {
        {
            let mut term = self.term.write();
            let mut parser = self.parser.write();

            parser.advance(&mut *term, data);

            let history_size = term.history_size();
            if history_size > self.prev_scrollback_len {
                let delta = history_size - self.prev_scrollback_len;
                let cols = self.cols as usize;
                let grid = term.grid();

                let mut lines_to_send = Vec::with_capacity(delta);

                // Fix #19: Iterate oldest-first (matching wezterm) so scrollback
                // ring buffer receives lines in chronological order.
                for i in (0..delta).rev() {
                    let line = Line(-(i as i32 + 1));
                    let mut cells = Vec::with_capacity(cols);

                    for col in 0..cols {
                        let point = Point::new(line, Column(col));
                        let cell = &grid[point];
                        cells.push(Self::cell_from_alacritty(cell));
                    }

                    lines_to_send.push(ScrollbackLine {
                        cells,
                        wrapped: false,
                    });
                }

                if let Some(tx) = &self.event_tx {
                    let _ = tx.send(TermEvent::ScrollbackPushBatch(lines_to_send));
                }
                self.prev_scrollback_len = history_size;
            }
        }

        // Detect alt-screen transitions (same pattern as ghostty backend)
        let current_alt_screen = self.is_alt_screen();
        if current_alt_screen != self.prev_alt_screen {
            if let Some(ref tx) = self.event_tx {
                let _ = tx.send(TermEvent::AltScreenChanged(current_alt_screen));
            }
            self.prev_alt_screen = current_alt_screen;
        }

        self.is_invalidated = true;
        Ok(())
    }

    fn get_screen_cell(&self, row: u16, col: u16) -> Cell {
        if row >= self.rows || col >= self.cols {
            return Cell::new(' ');
        }

        let term = self.term.read();
        let grid = term.grid();
        let point = Point::new(Line(row as i32), Column(col as usize));
        let cell = &grid[point];
        Self::cell_from_alacritty(cell)
    }

    fn get_screen_line(&self, row: u16) -> Vec<Cell> {
        if row >= self.rows {
            return vec![Cell::new(' '); self.cols as usize];
        }

        let term = self.term.read();
        let grid = term.grid();
        let line = Line(row as i32);
        let cols = self.cols as usize;

        grid[line][..]
            .iter()
            .take(cols)
            .map(|cell| Self::cell_from_alacritty(cell))
            .collect()
    }

    fn get_screen_rows_batch(&self, start_row: u16, end_row: u16) -> Vec<Vec<Cell>> {
        let term = self.term.read();
        let grid = term.grid();
        let cols = self.cols as usize;

        (start_row..end_row)
            .map(|row| {
                let line = Line(row as i32);
                grid[line][..]
                    .iter()
                    .take(cols)
                    .map(|cell| Self::cell_from_alacritty(cell))
                    .collect()
            })
            .collect()
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.rows = rows;
        self.cols = cols;

        let size = TermSize::new(cols as usize, rows as usize);
        let mut term = self.term.write();
        term.resize(size);
        self.is_invalidated = true;

        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        let term = self.term.read();
        let grid = term.grid();
        let cursor = grid.cursor.point;
        CursorPos {
            row: cursor.line.0 as u16,
            col: cursor.column.0 as u16,
        }
    }

    fn is_screen_eol(&self, row: u16, col: u16) -> bool {
        let term = self.term.read();
        let grid = term.grid();
        let line = Line(row as i32);

        let row_slice = &grid[line][..];
        for c in (col as usize..self.cols as usize).rev() {
            if row_slice[c].c != ' ' && row_slice[c].c != '\0' {
                return col as usize > c;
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
        if self.is_invalidated {
            DamageRegion {
                start_row: 0,
                end_row: self.rows,
                is_full_redraw: true,
            }
        } else {
            DamageRegion::default()
        }
    }

    fn clear_damage(&mut self) {
        self.is_invalidated = false;
    }

    fn is_alt_screen(&self) -> bool {
        use alacritty_terminal::term::TermMode;
        let term = self.term.read();
        term.mode().contains(TermMode::ALT_SCREEN)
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
        use alacritty_terminal::term::TermMode;

        let app_cursor = self.term.read().mode().contains(TermMode::APP_CURSOR);

        let base_seq: &[u8] = match key {
            TermKey::Enter => b"\r",
            TermKey::Tab => b"\t",
            TermKey::Backspace => b"\x7f",
            TermKey::Escape => b"\x1b",
            TermKey::Up if app_cursor => b"\x1bOA",
            TermKey::Down if app_cursor => b"\x1bOB",
            TermKey::Right if app_cursor => b"\x1bOC",
            TermKey::Left if app_cursor => b"\x1bOD",
            TermKey::Up => b"\x1b[A",
            TermKey::Down => b"\x1b[B",
            TermKey::Right => b"\x1b[C",
            TermKey::Left => b"\x1b[D",
            TermKey::Insert => b"\x1b[2~",
            TermKey::Delete => b"\x1b[3~",
            TermKey::Home if app_cursor => b"\x1bOH",
            TermKey::End if app_cursor => b"\x1bOF",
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
            TermKey::Keypad(0) => b"\x1bOp",
            TermKey::Keypad(1) => b"\x1bOq",
            TermKey::Keypad(2) => b"\x1bOr",
            TermKey::Keypad(3) => b"\x1bOs",
            TermKey::Keypad(4) => b"\x1bOt",
            TermKey::Keypad(5) => b"\x1bOu",
            TermKey::Keypad(6) => b"\x1bOv",
            TermKey::Keypad(7) => b"\x1bOw",
            TermKey::Keypad(8) => b"\x1bOx",
            TermKey::Keypad(9) => b"\x1bOy",
            TermKey::KeypadPlus => b"\x1bOk",
            TermKey::KeypadMinus => b"\x1bOm",
            TermKey::KeypadMult => b"\x1bOj",
            TermKey::KeypadDivide => b"\x1bOo",
            TermKey::KeypadEqual => b"\x1bOX",
            TermKey::KeypadPeriod => b"\x1bOn",
            TermKey::KeypadComma => b"\x1bOl",
            TermKey::KeypadEnter => b"\x1bOM",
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
}

#[cfg(feature = "backend-alacritty")]
unsafe impl Send for AlacrittyBackend {}
#[cfg(feature = "backend-alacritty")]
unsafe impl Sync for AlacrittyBackend {}

#[cfg(not(feature = "backend-alacritty"))]
impl AlacrittyBackend {
    pub fn set_event_sender(&mut self, _tx: crate::event::EventSender) {}
    pub fn is_invalidated(&self) -> bool {
        false
    }
    pub fn clear_invalidated(&mut self) {}
}

#[cfg(not(feature = "backend-alacritty"))]
impl VtBackend for AlacrittyBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        Ok(Self { rows, cols })
    }

    fn process_input(&mut self, _data: &[u8]) -> Result<()> {
        Ok(())
    }

    fn get_screen_cell(&self, _row: u16, _col: u16) -> Cell {
        Cell::new(' ')
    }

    fn get_screen_line(&self, _row: u16) -> Vec<Cell> {
        vec![Cell::new(' '); self.cols as usize]
    }

    fn get_screen_rows_batch(&self, start_row: u16, end_row: u16) -> Vec<Vec<Cell>> {
        vec![vec![Cell::new(' '); self.cols as usize]; (end_row - start_row) as usize]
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
