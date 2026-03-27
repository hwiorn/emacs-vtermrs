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
use alacritty_terminal::term::{Config, Term, TermDamage};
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

/// Shared event listener that captures title/bell/cursor changes via interior mutability
#[cfg(feature = "backend-alacritty")]
#[derive(Debug, Clone)]
struct SharedListener {
    title: Arc<RwLock<Option<String>>>,
    bell_pending: Arc<std::sync::atomic::AtomicBool>,
    cursor_blinking_changed: Arc<std::sync::atomic::AtomicBool>,
    output_pending: Arc<RwLock<Vec<u8>>>,
}

#[cfg(feature = "backend-alacritty")]
impl alacritty_terminal::event::EventListener for SharedListener {
    fn send_event(&self, event: alacritty_terminal::event::Event) {
        match event {
            alacritty_terminal::event::Event::Title(title) => {
                *self.title.write() = Some(title);
            }
            alacritty_terminal::event::Event::ResetTitle => {
                *self.title.write() = None;
            }
            alacritty_terminal::event::Event::Bell => {
                self.bell_pending.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            alacritty_terminal::event::Event::CursorBlinkingChange => {
                self.cursor_blinking_changed.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            alacritty_terminal::event::Event::PtyWrite(data) => {
                self.output_pending.write().extend_from_slice(data.as_bytes());
            }
            _ => {}
        }
    }
}

pub struct AlacrittyBackend {
    #[cfg(feature = "backend-alacritty")]
    term: Arc<RwLock<Term<SharedListener>>>,
    #[cfg(feature = "backend-alacritty")]
    listener: SharedListener,
    #[cfg(feature = "backend-alacritty")]
    parser: RwLock<Processor>,
    rows: u16,
    cols: u16,
    #[cfg(feature = "backend-alacritty")]
    output_buffer: Vec<u8>,
    #[cfg(feature = "backend-alacritty")]
    damage: Option<DamageRegion>,
    #[cfg(feature = "backend-alacritty")]
    event_tx: Option<EventSender>,
    #[cfg(feature = "backend-alacritty")]
    prev_scrollback_len: usize,
    #[cfg(feature = "backend-alacritty")]
    prev_alt_screen: bool,
    #[cfg(feature = "backend-alacritty")]
    prev_cursor_visible: bool,
    #[cfg(feature = "backend-alacritty")]
    prev_cursor_shape: u8,
    #[cfg(feature = "backend-alacritty")]
    default_fg: Option<(u8, u8, u8)>,
    #[cfg(feature = "backend-alacritty")]
    default_bg: Option<(u8, u8, u8)>,
}

#[cfg(feature = "backend-alacritty")]
impl AlacrittyBackend {
    pub fn set_event_sender(&mut self, tx: EventSender) {
        self.event_tx = Some(tx);
    }

    pub fn is_invalidated(&self) -> bool {
        self.damage.is_some()
    }

    pub fn clear_invalidated(&mut self) {
        self.damage = None;
    }

    pub fn set_default_colors(&mut self, fg: (u8, u8, u8), bg: (u8, u8, u8)) {
        self.default_fg = Some(fg);
        self.default_bg = Some(bg);
    }

    fn convert_color(
        color: &alacritty_terminal::vte::ansi::Color,
        default_fg: Option<(u8, u8, u8)>,
        default_bg: Option<(u8, u8, u8)>,
    ) -> Color {
        use alacritty_terminal::vte::ansi::Color as AColor;
        use alacritty_terminal::vte::ansi::NamedColor;

        match color {
            AColor::Named(NamedColor::Foreground) => match default_fg {
                Some((r, g, b)) => Color::Rgb(r, g, b),
                None => Color::Default,
            },
            AColor::Named(NamedColor::Background) => match default_bg {
                Some((r, g, b)) => Color::Rgb(r, g, b),
                None => Color::Default,
            },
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
        if flags.contains(Flags::DIM) {
            attrs |= CellAttrs::DIM;
        }
        if flags.contains(Flags::HIDDEN) {
            attrs |= CellAttrs::CONCEAL;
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

    fn cell_from_alacritty(
        cell: &alacritty_terminal::term::cell::Cell,
        default_fg: Option<(u8, u8, u8)>,
        default_bg: Option<(u8, u8, u8)>,
    ) -> Cell {
        use unicode_width::UnicodeWidthChar;

        let c = cell.c;
        let fg = Self::convert_color(&cell.fg, default_fg, default_bg);
        let bg = Self::convert_color(&cell.bg, default_fg, default_bg);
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

        let underline_color = cell.underline_color().map(|c| Self::convert_color(&c, default_fg, default_bg));

        Cell {
            chars,
            char_count,
            width,
            fg,
            bg,
            attrs,
            underline_style,
            underline_color,
        }
    }
}

#[cfg(feature = "backend-alacritty")]
impl VtBackend for AlacrittyBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        let size = TermSize::new(cols as usize, rows as usize);
        let config = Config::default();
        let listener = SharedListener {
            title: Arc::new(RwLock::new(None)),
            bell_pending: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cursor_blinking_changed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            output_pending: Arc::new(RwLock::new(Vec::new())),
        };
        let term = Term::new(config, &size, listener.clone());

        Ok(Self {
            term: Arc::new(RwLock::new(term)),
            listener,
            parser: RwLock::new(Processor::new()),
            rows,
            cols,
            output_buffer: Vec::with_capacity(256),
            damage: Some(DamageRegion {
                start_row: 0,
                end_row: rows,
                is_full_redraw: true,
            }),
            event_tx: None,
            prev_scrollback_len: 0,
            prev_alt_screen: false,
            prev_cursor_visible: true,
            prev_cursor_shape: 1, // Block
            default_fg: None,
            default_bg: None,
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
                        cells.push(Self::cell_from_alacritty(cell, self.default_fg, self.default_bg));
                    }

                    // Check WRAPLINE flag on the last column of this line
                    let last_col_point = Point::new(line, Column(cols.saturating_sub(1)));
                    let wrapped = grid[last_col_point].flags.contains(Flags::WRAPLINE);

                    lines_to_send.push(ScrollbackLine {
                        cells,
                        wrapped,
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

        // Emit bell event if triggered during this input
        if self.listener.bell_pending.swap(false, std::sync::atomic::Ordering::Relaxed) {
            if let Some(ref tx) = self.event_tx {
                let _ = tx.send(TermEvent::Bell);
            }
        }

        // Detect cursor visibility changes (DECTCEM)
        {
            use alacritty_terminal::term::TermMode;
            let cursor_visible = self.term.read().mode().contains(TermMode::SHOW_CURSOR);
            if cursor_visible != self.prev_cursor_visible {
                if let Some(ref tx) = self.event_tx {
                    let _ = tx.send(TermEvent::CursorVisibilityChanged(cursor_visible));
                }
                self.prev_cursor_visible = cursor_visible;
            }
        }

        // Detect cursor shape changes (DECSCUSR)
        {
            use alacritty_terminal::vte::ansi::CursorShape as ACursorShape;
            let style = self.term.read().cursor_style();
            let shape_val: u8 = match style.shape {
                ACursorShape::Underline => 2,
                ACursorShape::Beam => 3,
                _ => 1, // Block, HollowBlock, Hidden → default block
            };
            if shape_val != self.prev_cursor_shape {
                let shape = match shape_val {
                    2 => crate::osc_interceptor::CursorShape::Underline,
                    3 => crate::osc_interceptor::CursorShape::Bar,
                    _ => crate::osc_interceptor::CursorShape::Block,
                };
                if let Some(ref tx) = self.event_tx {
                    let _ = tx.send(TermEvent::CursorShapeChanged(shape));
                }
                self.prev_cursor_shape = shape_val;
            }
        }

        // Collect per-line damage from alacritty's damage tracking API.
        {
            let mut term = self.term.write();
            let new_damage = match term.damage() {
                TermDamage::Full => DamageRegion {
                    start_row: 0,
                    end_row: self.rows,
                    is_full_redraw: true,
                },
                TermDamage::Partial(iter) => {
                    let mut start_row = u16::MAX;
                    let mut end_row: u16 = 0;
                    let mut any_damaged = false;
                    for bounds in iter {
                        let line = bounds.line as u16;
                        if line < start_row {
                            start_row = line;
                        }
                        if line + 1 > end_row {
                            end_row = line + 1;
                        }
                        any_damaged = true;
                    }
                    if any_damaged {
                        DamageRegion {
                            start_row,
                            end_row: end_row.min(self.rows),
                            is_full_redraw: false,
                        }
                    } else {
                        DamageRegion::default()
                    }
                }
            };
            term.reset_damage();

            // Merge with any existing damage (e.g. from a previous uncleared damage).
            self.damage = Some(match self.damage.take() {
                None => new_damage,
                Some(prev) => {
                    if prev.is_full_redraw || new_damage.is_full_redraw {
                        DamageRegion {
                            start_row: 0,
                            end_row: self.rows,
                            is_full_redraw: true,
                        }
                    } else if new_damage.start_row == new_damage.end_row {
                        // new_damage is empty (no damage), keep previous
                        prev
                    } else {
                        DamageRegion {
                            start_row: prev.start_row.min(new_damage.start_row),
                            end_row: prev.end_row.max(new_damage.end_row),
                            is_full_redraw: false,
                        }
                    }
                }
            });
        }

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
        Self::cell_from_alacritty(cell, self.default_fg, self.default_bg)
    }

    fn get_screen_line(&self, row: u16) -> Vec<Cell> {
        if row >= self.rows {
            return vec![Cell::new(' '); self.cols as usize];
        }

        let default_fg = self.default_fg;
        let default_bg = self.default_bg;
        let term = self.term.read();
        let grid = term.grid();
        let line = Line(row as i32);
        let cols = self.cols as usize;

        grid[line][..]
            .iter()
            .take(cols)
            .map(|cell| Self::cell_from_alacritty(cell, default_fg, default_bg))
            .collect()
    }

    fn get_screen_rows_batch(&self, start_row: u16, end_row: u16) -> Vec<Vec<Cell>> {
        let default_fg = self.default_fg;
        let default_bg = self.default_bg;
        let term = self.term.read();
        let grid = term.grid();
        let cols = self.cols as usize;

        (start_row..end_row)
            .map(|row| {
                let line = Line(row as i32);
                grid[line][..]
                    .iter()
                    .take(cols)
                    .map(|cell| Self::cell_from_alacritty(cell, default_fg, default_bg))
                    .collect()
            })
            .collect()
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        if rows == self.rows && cols == self.cols {
            return Ok(());
        }
        self.rows = rows;
        self.cols = cols;

        let size = TermSize::new(cols as usize, rows as usize);
        let mut term = self.term.write();
        term.resize(size);
        term.reset_damage();
        self.damage = Some(DamageRegion {
            start_row: 0,
            end_row: rows,
            is_full_redraw: true,
        });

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
        self.listener.title.read().clone()
    }

    fn get_directory(&self) -> Option<String> {
        None
    }

    fn get_damage(&self) -> DamageRegion {
        self.damage.clone().unwrap_or_default()
    }

    fn clear_damage(&mut self) {
        self.damage = None;
    }

    fn is_alt_screen(&self) -> bool {
        use alacritty_terminal::term::TermMode;
        let term = self.term.read();
        term.mode().contains(TermMode::ALT_SCREEN)
    }

    fn is_app_cursor_keys(&self) -> bool {
        use alacritty_terminal::term::TermMode;
        self.term.read().mode().contains(TermMode::APP_CURSOR)
    }

    fn is_cursor_visible(&self) -> bool {
        use alacritty_terminal::term::TermMode;
        self.term.read().mode().contains(TermMode::SHOW_CURSOR)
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
        let shift = modifiers.contains(Modifiers::SHIFT);
        let alt = modifiers.contains(Modifiers::ALT);
        let ctrl = modifiers.contains(Modifiers::CTRL);
        let mod_param: u8 = 1 + (shift as u8) + (alt as u8 * 2) + (ctrl as u8 * 4);
        let has_csi_mod = mod_param > 1;

        // Simple keys (no modifier encoding)
        match key {
            TermKey::Enter => { self.output_buffer.push(0x0d); return; }
            TermKey::Tab => { self.output_buffer.push(0x09); return; }
            TermKey::Backspace => { self.output_buffer.push(0x7f); return; }
            TermKey::Escape => { self.output_buffer.push(0x1b); return; }
            _ => {}
        }

        // Arrow/Home/End: DECCKM + CSI modifier encoding
        match key {
            TermKey::Up | TermKey::Down | TermKey::Right | TermKey::Left
            | TermKey::Home | TermKey::End => {
                let ch = match key {
                    TermKey::Up => 'A', TermKey::Down => 'B',
                    TermKey::Right => 'C', TermKey::Left => 'D',
                    TermKey::Home => 'H', TermKey::End => 'F',
                    _ => unreachable!(),
                };
                if has_csi_mod {
                    self.output_buffer.extend_from_slice(
                        format!("\x1b[1;{}{}", mod_param, ch).as_bytes(),
                    );
                } else if app_cursor {
                    self.output_buffer.extend_from_slice(&[0x1b, b'O', ch as u8]);
                } else {
                    self.output_buffer.extend_from_slice(&[0x1b, b'[', ch as u8]);
                }
                return;
            }
            _ => {}
        }

        // Tilde keys: Insert/Delete/PageUp/PageDown with modifier encoding
        match key {
            TermKey::Insert | TermKey::Delete | TermKey::PageUp | TermKey::PageDown => {
                let num = match key {
                    TermKey::Insert => 2, TermKey::Delete => 3,
                    TermKey::PageUp => 5, TermKey::PageDown => 6,
                    _ => unreachable!(),
                };
                if has_csi_mod {
                    self.output_buffer.extend_from_slice(
                        format!("\x1b[{};{}~", num, mod_param).as_bytes(),
                    );
                } else {
                    self.output_buffer.extend_from_slice(
                        format!("\x1b[{}~", num).as_bytes(),
                    );
                }
                return;
            }
            _ => {}
        }

        // Function keys F1-F20 with modifier encoding
        if let TermKey::Function(n) = key {
            let (code, is_ss3) = match n {
                1 => (0, true), 2 => (1, true), 3 => (2, true), 4 => (3, true),
                5 => (15, false), 6 => (17, false), 7 => (18, false), 8 => (19, false),
                9 => (20, false), 10 => (21, false), 11 => (23, false), 12 => (24, false),
                13 => (25, false), 14 => (26, false), 15 => (28, false), 16 => (29, false),
                17 => (31, false), 18 => (32, false), 19 => (33, false), 20 => (34, false),
                _ => return,
            };
            if is_ss3 && !has_csi_mod {
                let ch = b"PQRS"[code as usize];
                self.output_buffer.extend_from_slice(&[0x1b, b'O', ch]);
            } else if is_ss3 && has_csi_mod {
                let ch = b"PQRS"[code as usize];
                self.output_buffer.extend_from_slice(
                    format!("\x1b[1;{}{}", mod_param, ch as char).as_bytes(),
                );
            } else if has_csi_mod {
                self.output_buffer.extend_from_slice(
                    format!("\x1b[{};{}~", code, mod_param).as_bytes(),
                );
            } else {
                self.output_buffer.extend_from_slice(
                    format!("\x1b[{}~", code).as_bytes(),
                );
            }
            return;
        }

        // Keypad keys (no modifier encoding)
        let kp_seq: &[u8] = match key {
            TermKey::Keypad(0) => b"\x1bOp", TermKey::Keypad(1) => b"\x1bOq",
            TermKey::Keypad(2) => b"\x1bOr", TermKey::Keypad(3) => b"\x1bOs",
            TermKey::Keypad(4) => b"\x1bOt", TermKey::Keypad(5) => b"\x1bOu",
            TermKey::Keypad(6) => b"\x1bOv", TermKey::Keypad(7) => b"\x1bOw",
            TermKey::Keypad(8) => b"\x1bOx", TermKey::Keypad(9) => b"\x1bOy",
            TermKey::KeypadPlus => b"\x1bOk", TermKey::KeypadMinus => b"\x1bOm",
            TermKey::KeypadMult => b"\x1bOj", TermKey::KeypadDivide => b"\x1bOo",
            TermKey::KeypadEqual => b"\x1bOX", TermKey::KeypadPeriod => b"\x1bOn",
            TermKey::KeypadComma => b"\x1bOl", TermKey::KeypadEnter => b"\x1bOM",
            _ => return,
        };
        self.output_buffer.extend_from_slice(kp_seq);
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
        // Drain any PtyWrite responses buffered by the event listener
        {
            let mut pending = self.listener.output_pending.write();
            if !pending.is_empty() {
                self.output_buffer.append(&mut *pending);
            }
        }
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

// SAFETY: All shared state (`term`, `listener`, `parser`) uses
// `Arc<RwLock<..>>` or `Arc<AtomicBool>`, making every field `Send + Sync`.
// Access is additionally serialized by the `Arc<RwLock<B>>` wrapper in
// `Term<B>`.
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
    pub fn set_default_colors(&mut self, _fg: (u8, u8, u8), _bg: (u8, u8, u8)) {}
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

#[cfg(all(test, feature = "backend-alacritty"))]
mod tests {
    use super::*;
    use crate::backend::VtBackend;

    /// Sending DA1 (`\x1b[c`) must produce a non-empty response via output_read.
    #[test]
    fn pty_write_da1_response() {
        let mut backend = AlacrittyBackend::new(24, 80).expect("create backend");
        // Send Primary Device Attributes query
        backend.process_input(b"\x1b[c").expect("process input");
        let mut buf = [0u8; 256];
        let n = backend.output_read(&mut buf);
        assert!(n > 0, "expected DA1 response from backend, got 0 bytes");
        // Response must start with ESC [ ? (CSI ?)
        assert_eq!(buf[0], 0x1b, "expected ESC start");
        assert_eq!(buf[1], b'[', "expected [");
        assert_eq!(buf[2], b'?', "expected ?");
    }

    /// set_default_colors() must be reflected in cell fg/bg when the terminal
    /// uses Named Foreground/Background colors (the default color pair).
    #[test]
    fn set_default_colors_applied_to_cells() {
        let mut backend = AlacrittyBackend::new(24, 80).expect("create backend");
        backend.set_default_colors((255, 0, 0), (0, 0, 255));

        // Write a character with default colors (no explicit SGR color set).
        // Reset attributes first to ensure we're using default fg/bg.
        backend.process_input(b"\x1b[m").expect("reset attrs");
        backend.process_input(b"A").expect("write char");

        let cell = backend.get_screen_cell(0, 0);
        assert_eq!(
            cell.fg,
            Color::Rgb(255, 0, 0),
            "expected fg to be Color::Rgb(255,0,0) after set_default_colors, got {:?}",
            cell.fg
        );
        assert_eq!(
            cell.bg,
            Color::Rgb(0, 0, 255),
            "expected bg to be Color::Rgb(0,0,255) after set_default_colors, got {:?}",
            cell.bg
        );
    }
}
