use crate::backend::{
    Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, UnderlineStyle, VtBackend,
};
use anyhow::Result;

#[cfg(feature = "backend-wezterm")]
use crate::event::{EventSender, TermEvent};
#[cfg(feature = "backend-wezterm")]
use crate::scrollback::ScrollbackLine;
#[cfg(feature = "backend-wezterm")]
use parking_lot::{Mutex, RwLock};
#[cfg(feature = "backend-wezterm")]
use std::sync::Arc;

#[cfg(feature = "backend-wezterm")]
struct SharedWriter(Arc<Mutex<Vec<u8>>>);

#[cfg(feature = "backend-wezterm")]
impl std::io::Write for SharedWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(feature = "backend-wezterm")]
#[derive(Debug)]
struct WeztermConfig {
    scrollback_size: usize,
    custom_fg: Option<(u8, u8, u8)>,
    custom_bg: Option<(u8, u8, u8)>,
}

#[cfg(feature = "backend-wezterm")]
impl wezterm_term::TerminalConfiguration for WeztermConfig {
    fn scrollback_size(&self) -> usize {
        self.scrollback_size
    }

    fn color_palette(&self) -> wezterm_term::color::ColorPalette {
        let mut palette = wezterm_term::color::ColorPalette::default();
        if let Some((r, g, b)) = self.custom_fg {
            palette.foreground = wezterm_term::color::RgbColor::new_8bpc(r, g, b).into();
        }
        if let Some((r, g, b)) = self.custom_bg {
            palette.background = wezterm_term::color::RgbColor::new_8bpc(r, g, b).into();
        }
        palette
    }
}

#[cfg(feature = "backend-wezterm")]
struct SharedConfig(RwLock<WeztermConfig>);

#[cfg(feature = "backend-wezterm")]
impl std::fmt::Debug for SharedConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedConfig").finish()
    }
}

#[cfg(feature = "backend-wezterm")]
impl wezterm_term::TerminalConfiguration for SharedConfig {
    fn scrollback_size(&self) -> usize {
        self.0.read().scrollback_size
    }

    fn color_palette(&self) -> wezterm_term::color::ColorPalette {
        self.0.read().color_palette()
    }
}

pub struct WeztermBackend {
    #[cfg(feature = "backend-wezterm")]
    terminal: Arc<RwLock<wezterm_term::Terminal>>,
    #[cfg(feature = "backend-wezterm")]
    config: Arc<SharedConfig>,
    rows: u16,
    cols: u16,
    #[cfg(feature = "backend-wezterm")]
    output_buffer: Vec<u8>,
    #[cfg(feature = "backend-wezterm")]
    writer_buf: Arc<Mutex<Vec<u8>>>,
    #[cfg(feature = "backend-wezterm")]
    is_invalidated: bool,
    #[cfg(feature = "backend-wezterm")]
    event_tx: Option<EventSender>,
    #[cfg(feature = "backend-wezterm")]
    prev_scrollback_len: usize,
    #[cfg(feature = "backend-wezterm")]
    damage: DamageRegion,
    #[cfg(feature = "backend-wezterm")]
    last_render_seqno: usize,
    #[cfg(feature = "backend-wezterm")]
    prev_alt_screen: bool,
    #[cfg(feature = "backend-wezterm")]
    prev_cursor_visible: bool,
    #[cfg(feature = "backend-wezterm")]
    prev_cursor_shape: u8,
    #[cfg(feature = "backend-wezterm")]
    prev_reverse_video: bool,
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

    pub fn extract_visible_images(&mut self) -> Vec<crate::backend::graphics::DecodedImage> {
        use crate::backend::graphics::*;
        use wezterm_term::image::ImageDataType;

        let mut images = Vec::new();
        let rows = self.rows;
        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();

        for row_idx in 0..rows {
            let phys_row = screen.scrollback_or_visible_row(row_idx as i32);
            let line = screen.line_mut(phys_row);

            for cell_ref in line.visible_cells() {
                if let Some(image_cells) = cell_ref.attrs().images() {
                    for image_cell in &image_cells {
                        let image_data = image_cell.image_data();
                        let data_guard = image_data.data();

                        let (pixel_width, pixel_height, format) = match &*data_guard {
                            ImageDataType::Rgba8 { width, height, .. } => {
                                (Some(*width), Some(*height), DecodedImageFormat::Rgba)
                            }
                            _ => (None, None, DecodedImageFormat::Png),
                        };
                        drop(data_guard);

                        let id = image_cell.image_id().unwrap_or(0) as u64;

                        let protocol = if image_cell.image_id().is_some() {
                            ImageProtocol::Kitty {
                                image_id: image_cell.image_id(),
                                placement_id: image_cell.placement_id(),
                            }
                        } else {
                            ImageProtocol::Sixel
                        };

                        images.push(DecodedImage {
                            id,
                            source: None,
                            pixel_width,
                            pixel_height,
                            display_rows: None,
                            display_cols: None,
                            screen_row: row_idx,
                            screen_col: cell_ref.cell_index() as u16,
                            format,
                            protocol,
                        });
                    }
                }
            }
        }

        images
    }

    pub fn set_default_colors(&mut self, fg: (u8, u8, u8), bg: (u8, u8, u8)) {
        let mut config = self.config.0.write();
        config.custom_fg = Some(fg);
        config.custom_bg = Some(bg);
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
        if attrs.intensity() == Intensity::Half {
            cell_attrs |= CellAttrs::DIM;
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
        if attrs.invisible() {
            cell_attrs |= CellAttrs::CONCEAL;
        }
        cell_attrs
    }

    fn convert_underline_color(attrs: &wezterm_term::CellAttributes) -> Option<Color> {
        match attrs.underline_color() {
            wezterm_term::color::ColorAttribute::Default => None,
            wezterm_term::color::ColorAttribute::PaletteIndex(idx) => Some(Color::Indexed(idx)),
            wezterm_term::color::ColorAttribute::TrueColorWithDefaultFallback(c)
            | wezterm_term::color::ColorAttribute::TrueColorWithPaletteFallback(c, _) => {
                let (r, g, b, _) = c.to_srgb_u8();
                Some(Color::Rgb(r, g, b))
            }
        }
    }

    #[cfg(feature = "backend-wezterm")]
    fn convert_underline_style(underline: wezterm_term::Underline) -> UnderlineStyle {
        use wezterm_term::Underline;
        match underline {
            Underline::None => UnderlineStyle::None,
            Underline::Single => UnderlineStyle::Single,
            Underline::Double => UnderlineStyle::Double,
            Underline::Curly => UnderlineStyle::Curly,
            Underline::Dotted => UnderlineStyle::Dotted,
            Underline::Dashed => UnderlineStyle::Dashed,
        }
    }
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

        let config = Arc::new(SharedConfig(RwLock::new(WeztermConfig {
            scrollback_size: 10000,
            custom_fg: None,
            custom_bg: None,
        })));

        let writer_buf: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let terminal = wezterm_term::Terminal::new(
            size,
            config.clone(),
            "vtermrs",
            "1.0",
            Box::new(SharedWriter(writer_buf.clone())),
        );

        Ok(Self {
            terminal: Arc::new(RwLock::new(terminal)),
            config,
            rows,
            cols,
            output_buffer: Vec::with_capacity(256),
            writer_buf,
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
            prev_cursor_visible: true,
            prev_cursor_shape: 0,
            prev_reverse_video: false,
        })
    }

    fn process_input(&mut self, data: &[u8]) -> Result<()> {
        // Collect events to send after the lock is released to avoid potential deadlocks.
        let mut events_to_send: Vec<TermEvent> = Vec::new();

        {
            let mut terminal = self.terminal.write();
            terminal.advance_bytes(data);

            // Drain any terminal responses (DA1, DSR, etc.) written to the shared writer
            {
                let mut wbuf = self.writer_buf.lock();
                if !wbuf.is_empty() {
                    self.output_buffer.append(&mut *wbuf);
                }
            }

            // --- Scrollback ---
            let current_scrollback = terminal.screen().scrollback_rows();
            let visible_rows = terminal.get_size().rows;
            let actual_scrollback = current_scrollback.saturating_sub(visible_rows);

            if actual_scrollback > self.prev_scrollback_len {
                let delta = actual_scrollback - self.prev_scrollback_len;

                let screen = terminal.screen_mut();
                let mut lines_to_send = Vec::with_capacity(delta);
                let cols = self.cols as usize;

                for i in (0..delta).rev() {
                    let row_index = -(i as i32 + 1);
                    let phys_row = screen.scrollback_or_visible_row(row_index);
                    let line = screen.line_mut(phys_row);
                    let line_ref: &wezterm_term::Line = &*line;

                    let mut cells = Vec::with_capacity(cols);
                    let mut col = 0usize;

                    for cell_ref in line_ref.visible_cells() {
                        if col >= cols {
                            break;
                        }
                        let mut chars = ['\0'; 6];
                        let mut char_count = 0;
                        for ch in cell_ref.str().chars().take(6) {
                            chars[char_count] = ch;
                            char_count += 1;
                        }
                        let attrs = cell_ref.attrs();
                        let width = cell_ref.width() as u8;
                        cells.push(Cell {
                            chars,
                            char_count: char_count as u8,
                            width,
                            fg: Self::convert_color(attrs.foreground()),
                            bg: Self::convert_color(attrs.background()),
                            attrs: Self::convert_attrs(attrs),
                            underline_style: Self::convert_underline_style(attrs.underline()),
                            underline_color: Self::convert_underline_color(attrs),
                        });
                        col += width as usize;
                    }

                    while cells.len() < cols {
                        cells.push(Cell::new(' '));
                    }

                    lines_to_send.push(ScrollbackLine {
                        cells,
                        wrapped: line_ref.last_cell_was_wrapped(),
                    });
                }

                events_to_send.push(TermEvent::ScrollbackPushBatch(lines_to_send));
                self.prev_scrollback_len = actual_scrollback;
            }

            // --- Alt-screen transitions ---
            let current_alt_screen = terminal.is_alt_screen_active();
            if current_alt_screen != self.prev_alt_screen {
                events_to_send.push(TermEvent::AltScreenChanged(current_alt_screen));
                self.prev_alt_screen = current_alt_screen;
            }

            // --- Cursor visibility, shape, and reverse video ---
            {
                let cursor = terminal.cursor_pos();

                // Cursor visibility (DECTCEM)
                let cursor_visible =
                    cursor.visibility == wezterm_surface::CursorVisibility::Visible;
                if cursor_visible != self.prev_cursor_visible {
                    events_to_send.push(TermEvent::CursorVisibilityChanged(cursor_visible));
                    self.prev_cursor_visible = cursor_visible;
                }

                // Cursor shape (DECSCUSR)
                let shape_val = match cursor.shape {
                    wezterm_surface::CursorShape::BlinkingUnderline
                    | wezterm_surface::CursorShape::SteadyUnderline => 2u8,
                    wezterm_surface::CursorShape::BlinkingBar
                    | wezterm_surface::CursorShape::SteadyBar => 3,
                    _ => 1, // Default, BlinkingBlock, SteadyBlock
                };
                if shape_val != self.prev_cursor_shape {
                    let shape = match shape_val {
                        1 => crate::osc_interceptor::CursorShape::Block,
                        2 => crate::osc_interceptor::CursorShape::Underline,
                        3 => crate::osc_interceptor::CursorShape::Bar,
                        _ => crate::osc_interceptor::CursorShape::Default,
                    };
                    events_to_send.push(TermEvent::CursorShapeChanged(shape));
                    self.prev_cursor_shape = shape_val;
                }

                // Reverse video (DECSCNM)
                let reverse_video = terminal.get_reverse_video();
                if reverse_video != self.prev_reverse_video {
                    events_to_send.push(TermEvent::ReverseVideoChanged(reverse_video));
                    self.prev_reverse_video = reverse_video;
                }
            }

            // --- Incremental damage via seqno tracking ---
            let current_seqno = terminal.current_seqno();
            if current_seqno > self.last_render_seqno {
                let screen = terminal.screen_mut();
                let mut min_row: Option<u16> = None;
                let mut max_row: u16 = 0;
                for row_idx in 0..self.rows {
                    let phys_row = screen.scrollback_or_visible_row(row_idx as i32);
                    let line = screen.line_mut(phys_row);
                    let line_ref: &wezterm_term::Line = &*line;
                    if line_ref.current_seqno() > self.last_render_seqno {
                        if min_row.is_none() {
                            min_row = Some(row_idx);
                        }
                        max_row = row_idx + 1;
                    }
                }
                if let Some(start) = min_row {
                    self.is_invalidated = true;
                    self.damage = DamageRegion {
                        start_row: start,
                        end_row: max_row,
                        is_full_redraw: false,
                    };
                }
            }
        } // write lock released here

        // Send all collected events now that the lock is released.
        if let Some(ref tx) = self.event_tx {
            for event in events_to_send {
                let _ = tx.send(event);
            }
        }

        Ok(())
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

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        // Skip no-op resizes to prevent infinite render loops.
        // Without this guard, window-size-change-functions firing during image
        // redisplay would trigger redundant resizes that reset the cooldown
        // counter, creating a cycle that never terminates.
        if rows == self.rows && cols == self.cols {
            return Ok(());
        }
        let mut terminal = self.terminal.write();
        let size = wezterm_term::TerminalSize {
            rows: rows as usize,
            cols: cols as usize,
            pixel_width: 0,
            pixel_height: 0,
            dpi: 0,
        };
        terminal.resize(size);
        self.rows = rows;
        self.cols = cols;
        self.is_invalidated = true;
        self.damage = DamageRegion {
            start_row: 0,
            end_row: rows,
            is_full_redraw: true,
        };
        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        let terminal = self.terminal.read();
        let pos = terminal.cursor_pos();
        CursorPos {
            row: pos.y as u16,
            col: pos.x as u16,
        }
    }

    fn is_screen_eol(&self, row: u16, col: u16) -> bool {
        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();
        let phys_row = screen.scrollback_or_visible_row(row as i32);
        let line = screen.line_mut(phys_row);
        col as usize >= line.len()
    }

    fn get_title(&self) -> Option<String> {
        let terminal = self.terminal.read();
        Some(terminal.get_title().to_string())
    }

    fn get_directory(&self) -> Option<String> {
        let terminal = self.terminal.read();
        terminal.get_current_dir().map(|url| url.path().to_string())
    }

    fn get_damage(&self) -> DamageRegion {
        if self.damage.is_full_redraw || self.damage.end_row > self.damage.start_row {
            self.damage.clone()
        } else {
            DamageRegion::default()
        }
    }

    fn clear_damage(&mut self) {
        self.is_invalidated = false;
        let current_seqno = self.terminal.read().current_seqno();
        self.last_render_seqno = current_seqno;
        self.damage = DamageRegion::default();
    }

    fn is_alt_screen(&self) -> bool {
        self.terminal.read().is_alt_screen_active()
    }

    fn is_app_cursor_keys(&self) -> bool {
        self.terminal.read().is_application_cursor_keys()
    }

    fn is_reverse_video(&self) -> bool {
        self.terminal.read().get_reverse_video()
    }

    fn is_cursor_visible(&self) -> bool {
        let terminal = self.terminal.read();
        let cursor = terminal.cursor_pos();
        cursor.visibility == wezterm_surface::CursorVisibility::Visible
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
        // GAP-42 (fixed): query DECCKM state directly from wezterm_term.
        let app_cursor_keys = self.terminal.read().is_application_cursor_keys();
        let alt = modifiers.contains(Modifiers::ALT);
        let shift = modifiers.contains(Modifiers::SHIFT);
        let ctrl = modifiers.contains(Modifiers::CTRL);

        // CSI modifier parameter: 1 + shift + alt*2 + ctrl*4
        let mod_param: u8 = 1 + (shift as u8) + (alt as u8 * 2) + (ctrl as u8 * 4);
        let has_csi_mod = mod_param > 1;

        if app_cursor_keys {
            let app_seq: Option<&[u8]> = match key {
                TermKey::Up => Some(b"\x1bOA"),
                TermKey::Down => Some(b"\x1bOB"),
                TermKey::Right => Some(b"\x1bOC"),
                TermKey::Left => Some(b"\x1bOD"),
                TermKey::Home => Some(b"\x1bOH"),
                TermKey::End => Some(b"\x1bOF"),
                _ => None,
            };
            if let Some(seq) = app_seq {
                if has_csi_mod {
                    // Convert SS3 sequences to CSI with modifier when modifiers present
                    let letter = seq[seq.len() - 1];
                    let csi_seq = format!("\x1b[1;{}{}", mod_param, letter as char);
                    self.output_buffer.extend_from_slice(csi_seq.as_bytes());
                } else {
                    if alt {
                        self.output_buffer.push(0x1b);
                    }
                    self.output_buffer.extend_from_slice(seq);
                }
                return;
            }
        }

        // CSI modifier sequences for arrow keys and cursor movement keys
        if has_csi_mod {
            let csi_seq: Option<String> = match key {
                TermKey::Up => Some(format!("\x1b[1;{}A", mod_param)),
                TermKey::Down => Some(format!("\x1b[1;{}B", mod_param)),
                TermKey::Right => Some(format!("\x1b[1;{}C", mod_param)),
                TermKey::Left => Some(format!("\x1b[1;{}D", mod_param)),
                TermKey::Home => Some(format!("\x1b[1;{}H", mod_param)),
                TermKey::End => Some(format!("\x1b[1;{}F", mod_param)),
                TermKey::Insert => Some(format!("\x1b[2;{}~", mod_param)),
                TermKey::Delete => Some(format!("\x1b[3;{}~", mod_param)),
                TermKey::PageUp => Some(format!("\x1b[5;{}~", mod_param)),
                TermKey::PageDown => Some(format!("\x1b[6;{}~", mod_param)),
                TermKey::Function(n) => {
                    let (code, is_ss3) = match n {
                        1 => (0, true), 2 => (1, true), 3 => (2, true), 4 => (3, true),
                        5 => (15, false), 6 => (17, false), 7 => (18, false), 8 => (19, false),
                        9 => (20, false), 10 => (21, false), 11 => (23, false), 12 => (24, false),
                        13 => (25, false), 14 => (26, false), 15 => (28, false), 16 => (29, false),
                        17 => (31, false), 18 => (32, false), 19 => (33, false), 20 => (34, false),
                        _ => (0, false),
                    };
                    if n >= 1 && n <= 20 {
                        if is_ss3 {
                            let ch = b"PQRS"[code as usize] as char;
                            Some(format!("\x1b[1;{}{}", mod_param, ch))
                        } else {
                            Some(format!("\x1b[{};{}~", code, mod_param))
                        }
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(seq) = csi_seq {
                self.output_buffer.extend_from_slice(seq.as_bytes());
                return;
            }
        }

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
            TermKey::Function(13) => b"\x1b[25~",
            TermKey::Function(14) => b"\x1b[26~",
            TermKey::Function(15) => b"\x1b[28~",
            TermKey::Function(16) => b"\x1b[29~",
            TermKey::Function(17) => b"\x1b[31~",
            TermKey::Function(18) => b"\x1b[32~",
            TermKey::Function(19) => b"\x1b[33~",
            TermKey::Function(20) => b"\x1b[34~",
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
        // Drain any pending writer bytes first
        {
            let mut wbuf = self.writer_buf.lock();
            if !wbuf.is_empty() {
                self.output_buffer.append(&mut *wbuf);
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

    fn get_screen_rows_batch(&self, start_row: u16, end_row: u16) -> Vec<Vec<Cell>> {
        let cols = self.cols as usize;
        let mut terminal = self.terminal.write();
        let screen = terminal.screen_mut();

        (start_row..end_row)
            .map(|row| {
                let phys_row = screen.scrollback_or_visible_row(row as i32);
                let line = screen.line_mut(phys_row);

                // Use cells_mut() for O(1) slice access (VecStorage is already Vec<Cell>)
                // This avoids the O(n) visible_cells().find() pattern
                let wez_cells = line.cells_mut();
                let cell_count = wez_cells.len().min(cols);

                let mut result = vec![Cell::new(' '); cols];

                let mut col = 0;
                while col < cell_count {
                    let wez_cell = &wez_cells[col];
                    let width = wez_cell.width();

                    // Skip placeholder cells (width 0) that follow wide characters
                    if width == 0 {
                        col += 1;
                        continue;
                    }

                    let mut chars = ['\0'; 6];
                    let mut char_count = 0;
                    for ch in wez_cell.str().chars().take(6) {
                        chars[char_count] = ch;
                        char_count += 1;
                    }
                    let attrs = wez_cell.attrs();

                    result[col] = Cell {
                        chars,
                        char_count: char_count as u8,
                        width: width as u8,
                        fg: Self::convert_color(attrs.foreground()),
                        bg: Self::convert_color(attrs.background()),
                        attrs: Self::convert_attrs(attrs),
                        underline_style: Self::convert_underline_style(attrs.underline()),
                        underline_color: Self::convert_underline_color(attrs),
                    };

                    col += 1;
                }
                result
            })
            .collect()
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

#[cfg(not(feature = "backend-wezterm"))]
impl VtBackend for WeztermBackend {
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

    fn get_screen_rows_batch(&self, _start_row: u16, _end_row: u16) -> Vec<Vec<Cell>> {
        vec![vec![Cell::new(' '); self.cols as usize]; (_end_row - _start_row) as usize]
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

// SAFETY: All shared state uses `Arc<RwLock<..>>` or `Arc<Mutex<..>>` for
// interior mutability, making every field `Send + Sync`. The `terminal` field
// is `Arc<RwLock<wezterm_term::Terminal>>`. Access is additionally serialized
// by the `Arc<RwLock<B>>` wrapper in `Term<B>`.
#[cfg(feature = "backend-wezterm")]
unsafe impl Send for WeztermBackend {}
#[cfg(feature = "backend-wezterm")]
unsafe impl Sync for WeztermBackend {}

#[cfg(all(test, feature = "backend-wezterm"))]
mod tests {
    use super::*;

    fn make_backend(rows: u16, cols: u16) -> WeztermBackend {
        WeztermBackend::new(rows, cols).expect("failed to create WeztermBackend")
    }

    /// Initial get_damage should be full_redraw covering all rows.
    #[test]
    fn test_initial_damage_is_full_redraw() {
        let backend = make_backend(25, 80);
        let damage = backend.get_damage();
        assert!(damage.is_full_redraw, "initial damage should be full_redraw");
        assert_eq!(damage.start_row, 0);
        assert_eq!(damage.end_row, 25);
    }

    /// After clear_damage, writing to row 0 should produce incremental damage
    /// covering only that row, not the whole screen.
    #[test]
    fn test_incremental_damage_after_write() {
        let mut backend = make_backend(25, 80);
        // Clear the initial full-redraw damage
        backend.clear_damage();
        // Verify no damage pending
        let d = backend.get_damage();
        assert!(!d.is_full_redraw, "no damage after clear");
        assert_eq!(d.start_row, d.end_row, "empty damage after clear");

        // Write "hello" to row 0 (cursor starts at 0,0)
        backend.process_input(b"hello").unwrap();
        let d = backend.get_damage();
        assert!(!d.is_full_redraw, "incremental write should NOT be full_redraw");
        assert!(d.end_row > d.start_row, "damage should cover at least one row");
        assert!(
            d.end_row <= 25,
            "damage end_row should not exceed terminal rows"
        );
        // Row 0 must be covered
        assert!(d.start_row == 0, "row 0 should be in damage range");
    }

    /// After clear_damage with no further writes, get_damage should be empty.
    #[test]
    fn test_no_damage_after_clear_with_no_writes() {
        let mut backend = make_backend(25, 80);
        // Clear initial full-redraw
        backend.clear_damage();
        // Write something and clear again
        backend.process_input(b"hello").unwrap();
        backend.clear_damage();
        // No more writes — damage should be empty
        let d = backend.get_damage();
        assert!(!d.is_full_redraw, "no full_redraw after second clear");
        assert_eq!(
            d.start_row, d.end_row,
            "damage should be empty after clear with no writes"
        );
    }

    /// Verify the writer drain mechanism works: responses written by wezterm
    /// are available through output_read().
    #[test]
    fn test_da1_response_is_drained_to_output() {
        let mut backend = make_backend(25, 80);
        // Send DA1 query — wezterm should respond with ESC [ ? ... c
        backend.process_input(b"\x1b[c").unwrap();
        let mut buf = [0u8; 256];
        let n = backend.output_read(&mut buf);
        // Wezterm may or may not produce a DA1 response depending on internal
        // state, but if it does, verify the drain mechanism captured it
        if n > 0 {
            assert_eq!(buf[0], b'\x1b', "response should start with ESC");
        }
        // Also verify direct writer mechanism: push bytes and drain
        {
            let mut wbuf = backend.writer_buf.lock();
            wbuf.extend_from_slice(b"\x1b[?62c");
        }
        let n = backend.output_read(&mut buf);
        assert_eq!(n, 6, "manually injected writer bytes should be drained");
        assert_eq!(&buf[..6], b"\x1b[?62c");
    }

    /// resize() should produce a full_redraw damage region.
    #[test]
    fn test_resize_produces_full_redraw() {
        let mut backend = make_backend(25, 80);
        backend.clear_damage();
        backend.resize(30, 80).unwrap();
        let d = backend.get_damage();
        assert!(d.is_full_redraw, "resize should produce full_redraw");
        assert_eq!(d.start_row, 0);
        assert_eq!(d.end_row, 30);
    }

    /// WeztermBackend should have extract_visible_images method.
    #[test]
    fn test_extract_visible_images_empty() {
        let mut backend = make_backend(25, 80);
        let images = backend.extract_visible_images();
        assert!(images.is_empty(), "no images on fresh terminal");
    }
}
