//! libvterm-rs backend - Pure Rust implementation of libvterm

use super::{
    Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, UnderlineStyle, VtBackend,
};
use anyhow::Result;

#[cfg(feature = "backend-libvtermrs")]
use libvterm_rs::{
    vterm_input_write, vterm_obtain_screen, vterm_obtain_state, vterm_screen_enable_altscreen,
    vterm_screen_flush_damage, vterm_screen_get_cell, vterm_screen_is_eol, vterm_screen_reset,
    vterm_screen_set_callbacks, vterm_screen_set_damage_merge, vterm_set_size, vterm_set_utf8,
    vterm_state_set_default_colors, VTerm, VTermColor, VTermDamageSize, VTermPos, VTermProp,
    VTermRect, VTermScreen, VTermScreenCallbacks, VTermScreenCell, VTermState, VTermValue,
};

use crate::event::{EventSender, TermEvent};
use crate::scrollback::ScrollbackLine;
use parking_lot::RwLock;
use std::os::raw::{c_int, c_void};

#[cfg(feature = "backend-libvtermrs")]
struct CallbackContext {
    state: RwLock<BackendState>,
    event_tx: RwLock<Option<EventSender>>,
    vterm_state: *mut VTermState,
    cols: u16,
}

#[cfg(feature = "backend-libvtermrs")]
struct BackendState {
    damage: DamageRegion,
    cursor: CursorPos,
    is_invalidated: bool,
    scrollback: Vec<ScrollbackLine>,
    alt_screen: bool,
}

#[cfg(feature = "backend-libvtermrs")]
pub struct LibvtermrsBackend {
    vt: *mut VTerm,
    screen: *mut VTermScreen,
    #[allow(dead_code)]
    state: *mut VTermState,
    ctx: *mut CallbackContext,
    rows: u16,
    cols: u16,
    output_buffer: Vec<u8>,
    _callbacks: Box<VTermScreenCallbacks>,
}

#[cfg(not(feature = "backend-libvtermrs"))]
pub struct LibvtermrsBackend {
    damage: RwLock<DamageRegion>,
    rows: u16,
    cols: u16,
}

unsafe impl Send for LibvtermrsBackend {}
unsafe impl Sync for LibvtermrsBackend {}

#[cfg(feature = "backend-libvtermrs")]
impl LibvtermrsBackend {
    #[inline]
    fn ctx(&self) -> &CallbackContext {
        unsafe { &*self.ctx }
    }

    pub fn set_event_sender(&mut self, tx: EventSender) {
        *self.ctx().event_tx.write() = Some(tx);
    }

    pub fn is_invalidated(&self) -> bool {
        self.ctx().state.read().is_invalidated
    }

    pub fn clear_invalidated(&mut self) {
        self.ctx().state.write().is_invalidated = false;
    }

    pub fn set_default_colors(&mut self, fg: (u8, u8, u8), bg: (u8, u8, u8)) {
        unsafe {
            let fg_color = VTermColor::rgb(fg.0, fg.1, fg.2);
            let bg_color = VTermColor::rgb(bg.0, bg.1, bg.2);
            vterm_state_set_default_colors(self.state, &fg_color, &bg_color);
        }
    }

    fn convert_color(c: &VTermColor) -> Color {
        if c.is_default_fg() || c.is_default_bg() {
            return Color::Default;
        }
        if c.is_indexed() {
            if let Some(idx) = c.get_index() {
                return Color::Indexed(idx);
            }
        }
        if let Some((r, g, b)) = c.get_rgb() {
            return Color::Rgb(r, g, b);
        }
        Color::Default
    }

    fn cell_from_vterm(cell: &VTermScreenCell) -> Cell {
        let mut chars = ['\0'; 6];
        let mut char_count = 0u8;

        for (i, &ch) in cell.chars.iter().enumerate() {
            if ch == 0 {
                break;
            }
            if let Some(c) = char::from_u32(ch) {
                if i < 6 {
                    chars[i] = c;
                    char_count += 1;
                }
            }
        }

        let width = cell.width as u8;
        let attrs = cell.attrs;

        let mut cell_attrs = CellAttrs::empty();
        if attrs.bold() {
            cell_attrs |= CellAttrs::BOLD;
        }
        if attrs.italic() {
            cell_attrs |= CellAttrs::ITALIC;
        }
        if attrs.underline() > 0 {
            cell_attrs |= CellAttrs::UNDERLINE;
        }
        if attrs.strike() {
            cell_attrs |= CellAttrs::STRIKE;
        }
        if attrs.reverse() {
            cell_attrs |= CellAttrs::REVERSE;
        }
        if attrs.blink() {
            cell_attrs |= CellAttrs::BLINK;
        }
        // Note: conceal/invisible is not in CellAttrs bitflags

        let underline_style = match attrs.underline() {
            0 => UnderlineStyle::None,
            1 => UnderlineStyle::Single,
            2 => UnderlineStyle::Double,
            3 => UnderlineStyle::Curly,
            4 => UnderlineStyle::Dotted,
            5 => UnderlineStyle::Dashed,
            _ => UnderlineStyle::Single,
        };

        Cell {
            chars,
            char_count,
            width,
            fg: Self::convert_color(&cell.fg),
            bg: Self::convert_color(&cell.bg),
            attrs: cell_attrs,
            underline_style,
            underline_color: None,
        }
    }

    /// Generate escape sequence for a key with modifiers
    fn key_to_bytes(key: TermKey, mods: Modifiers, app_cursor: bool) -> Vec<u8> {
        let mut result = Vec::new();
        let alt = mods.contains(Modifiers::ALT);

        if alt {
            result.push(0x1b);
        }

        match key {
            TermKey::Enter => result.push(0x0d),
            TermKey::Tab => result.push(0x09),
            TermKey::Backspace => result.push(0x7f),
            TermKey::Escape => result.push(0x1b),
            TermKey::Up if app_cursor => result.extend_from_slice(b"\x1bOA"),
            TermKey::Down if app_cursor => result.extend_from_slice(b"\x1bOB"),
            TermKey::Right if app_cursor => result.extend_from_slice(b"\x1bOC"),
            TermKey::Left if app_cursor => result.extend_from_slice(b"\x1bOD"),
            TermKey::Up => result.extend_from_slice(b"\x1b[A"),
            TermKey::Down => result.extend_from_slice(b"\x1b[B"),
            TermKey::Right => result.extend_from_slice(b"\x1b[C"),
            TermKey::Left => result.extend_from_slice(b"\x1b[D"),
            TermKey::Home if app_cursor => result.extend_from_slice(b"\x1bOH"),
            TermKey::End if app_cursor => result.extend_from_slice(b"\x1bOF"),
            TermKey::Home => result.extend_from_slice(b"\x1b[H"),
            TermKey::End => result.extend_from_slice(b"\x1b[F"),
            TermKey::PageUp => result.extend_from_slice(b"\x1b[5~"),
            TermKey::PageDown => result.extend_from_slice(b"\x1b[6~"),
            TermKey::Insert => result.extend_from_slice(b"\x1b[2~"),
            TermKey::Delete => result.extend_from_slice(b"\x1b[3~"),
            TermKey::Function(n) => {
                let seq = match n {
                    1 => b"\x1bOP".as_slice(),
                    2 => b"\x1bOQ",
                    3 => b"\x1bOR",
                    4 => b"\x1bOS",
                    5 => b"\x1b[15~",
                    6 => b"\x1b[17~",
                    7 => b"\x1b[18~",
                    8 => b"\x1b[19~",
                    9 => b"\x1b[20~",
                    10 => b"\x1b[21~",
                    11 => b"\x1b[23~",
                    12 => b"\x1b[24~",
                    _ => b"",
                };
                result.extend_from_slice(seq);
            }
            TermKey::Keypad(n) => {
                result.push(b'0' + n);
            }
            TermKey::KeypadPlus => result.push(b'+'),
            TermKey::KeypadMinus => result.push(b'-'),
            TermKey::KeypadMult => result.push(b'*'),
            TermKey::KeypadDivide => result.push(b'/'),
            TermKey::KeypadEqual => result.push(b'='),
            TermKey::KeypadPeriod => result.push(b'.'),
            TermKey::KeypadComma => result.push(b','),
            TermKey::KeypadEnter => result.push(0x0d),
        }
        result
    }

    /// Generate escape sequence for a unicode character with modifiers
    fn unichar_to_bytes(c: char, mods: Modifiers) -> Vec<u8> {
        let mut result = Vec::new();
        let ctrl = mods.contains(Modifiers::CTRL);
        let alt = mods.contains(Modifiers::ALT);

        if alt {
            result.push(0x1b);
        }

        if ctrl && c.is_ascii_alphabetic() {
            let ctrl_char = (c.to_ascii_uppercase() as u8) - b'A' + 1;
            result.push(ctrl_char);
        } else {
            let mut buf = [0u8; 4];
            let s = c.encode_utf8(&mut buf);
            result.extend_from_slice(s.as_bytes());
        }
        result
    }
}

#[cfg(feature = "backend-libvtermrs")]
unsafe extern "C" fn damage_callback(rect: VTermRect, user: *mut c_void) -> c_int {
    if user.is_null() {
        #[cfg(debug_assertions)]
        eprintln!("[libvtermrs] damage_callback: user is null");
        return 0;
    }
    let ctx = unsafe { &*(user as *const CallbackContext) };
    let mut guard = ctx.state.write();

    let start = rect.start_row as u16;
    let end = rect.end_row as u16;

    #[cfg(debug_assertions)]
    eprintln!(
        "[libvtermrs] damage_callback: rows {}-{}, was_invalidated={}",
        start, end, guard.is_invalidated
    );

    if guard.damage.end_row > guard.damage.start_row {
        guard.damage.start_row = guard.damage.start_row.min(start);
        guard.damage.end_row = guard.damage.end_row.max(end);
    } else {
        guard.damage.start_row = start;
        guard.damage.end_row = end;
    }
    guard.is_invalidated = true;

    if let Some(ref tx) = *ctx.event_tx.read() {
        let _ = tx.send(TermEvent::Damage {
            start_row: start,
            end_row: end,
        });
    }
    1
}

#[cfg(feature = "backend-libvtermrs")]
unsafe extern "C" fn movecursor_callback(
    pos: VTermPos,
    _oldpos: VTermPos,
    _visible: c_int,
    user: *mut c_void,
) -> c_int {
    if user.is_null() {
        return 0;
    }
    let ctx = unsafe { &*(user as *const CallbackContext) };
    let mut guard = ctx.state.write();
    guard.cursor.row = pos.row as u16;
    guard.cursor.col = pos.col as u16;
    1
}

#[cfg(feature = "backend-libvtermrs")]
unsafe extern "C" fn settermprop_callback(
    prop: VTermProp,
    val: *mut VTermValue,
    user: *mut c_void,
) -> c_int {
    if user.is_null() || val.is_null() {
        return 0;
    }
    let ctx = unsafe { &*(user as *const CallbackContext) };

    match prop {
        VTermProp::AltScreen => {
            let active = unsafe { (*val).boolean } != 0;
            ctx.state.write().alt_screen = active;
            if let Some(ref tx) = *ctx.event_tx.read() {
                let _ = tx.send(TermEvent::AltScreenChanged(active));
            }
        }
        VTermProp::CursorVisible => {
            let visible = unsafe { (*val).boolean } != 0;
            if let Some(ref tx) = *ctx.event_tx.read() {
                let _ = tx.send(TermEvent::CursorVisibilityChanged(visible));
            }
        }
        VTermProp::Reverse => {
            let active = unsafe { (*val).boolean } != 0;
            if let Some(ref tx) = *ctx.event_tx.read() {
                let _ = tx.send(TermEvent::ReverseVideoChanged(active));
            }
        }
        VTermProp::Title => {
            let frag = unsafe { (*val).string };
            if !frag.str_.is_null() && frag.len > 0 {
                let bytes = unsafe { std::slice::from_raw_parts(frag.str_ as *const u8, frag.len as usize) };
                if let Ok(title) = std::str::from_utf8(bytes) {
                    if let Some(ref tx) = *ctx.event_tx.read() {
                        let _ = tx.send(TermEvent::TitleChanged(title.to_string()));
                    }
                }
            }
        }
        VTermProp::CursorShape => {
            let shape_val = unsafe { (*val).number };
            let shape = match shape_val {
                1 => crate::osc_interceptor::CursorShape::Block,
                2 => crate::osc_interceptor::CursorShape::Underline,
                3 => crate::osc_interceptor::CursorShape::Bar,
                _ => crate::osc_interceptor::CursorShape::Default,
            };
            if let Some(ref tx) = *ctx.event_tx.read() {
                let _ = tx.send(TermEvent::CursorShapeChanged(shape));
            }
        }
        _ => {}
    }
    1
}

#[cfg(feature = "backend-libvtermrs")]
unsafe extern "C" fn bell_callback(user: *mut c_void) -> c_int {
    if user.is_null() {
        return 0;
    }
    let ctx = unsafe { &*(user as *const CallbackContext) };
    if let Some(ref tx) = *ctx.event_tx.read() {
        let _ = tx.send(TermEvent::Bell);
    }
    1
}

#[cfg(feature = "backend-libvtermrs")]
unsafe extern "C" fn sb_pushline_callback(
    cols: c_int,
    cells: *const VTermScreenCell,
    user: *mut c_void,
) -> c_int {
    if user.is_null() || cells.is_null() {
        return 0;
    }
    let ctx = unsafe { &*(user as *const CallbackContext) };
    let cells_slice = unsafe { std::slice::from_raw_parts(cells, cols as usize) };

    let line = scrollback_line_from_libvtermrs_cells(cells_slice, ctx.vterm_state);

    if let Some(ref tx) = *ctx.event_tx.read() {
        let _ = tx.send(TermEvent::ScrollbackPush(line.clone()));
    }

    ctx.state.write().scrollback.push(line);
    1
}

#[cfg(feature = "backend-libvtermrs")]
unsafe extern "C" fn sb_popline_callback(
    cols: c_int,
    cells: *mut VTermScreenCell,
    user: *mut c_void,
) -> c_int {
    if user.is_null() || cells.is_null() {
        return 0;
    }
    let ctx = unsafe { &*(user as *const CallbackContext) };
    let mut guard = ctx.state.write();

    if let Some(line) = guard.scrollback.pop() {
        scrollback_line_to_libvtermrs_cells(&line, cells, cols as usize);
        1
    } else {
        0
    }
}

#[cfg(feature = "backend-libvtermrs")]
unsafe extern "C" fn sb_clear_callback(user: *mut c_void) -> c_int {
    if user.is_null() {
        return 0;
    }
    let ctx = unsafe { &*(user as *const CallbackContext) };
    ctx.state.write().scrollback.clear();
    1
}

#[cfg(feature = "backend-libvtermrs")]
fn scrollback_line_from_libvtermrs_cells(
    cells: &[VTermScreenCell],
    vterm_state: *mut VTermState,
) -> ScrollbackLine {
    use libvterm_rs::vterm_state_get_default_colors;

    let mut default_fg = VTermColor::default();
    let mut default_bg = VTermColor::default();
    if !vterm_state.is_null() {
        unsafe {
            vterm_state_get_default_colors(vterm_state, &mut default_fg, &mut default_bg);
        }
    }

    let converted: Vec<Cell> = cells
        .iter()
        .map(|c| {
            let mut chars = ['\0'; 6];
            let mut char_count = 0;
            while char_count < 6 && c.chars[char_count] != 0 {
                if let Some(ch) = char::from_u32(c.chars[char_count]) {
                    chars[char_count] = ch;
                }
                char_count += 1;
            }

            let fg = convert_libvtermrs_color(&c.fg, &default_fg, true);
            let bg = convert_libvtermrs_color(&c.bg, &default_bg, false);

            Cell {
                chars,
                char_count: char_count as u8,
                width: (c.width as u8).max(1),
                fg,
                bg,
                attrs: convert_libvtermrs_attrs(&c.attrs),
                underline_style: UnderlineStyle::None,
                underline_color: None,
            }
        })
        .collect();

    ScrollbackLine {
        cells: converted,
        wrapped: false,
    }
}

#[cfg(feature = "backend-libvtermrs")]
fn convert_libvtermrs_color(color: &VTermColor, default_color: &VTermColor, is_fg: bool) -> Color {
    if color.is_default_fg() || color.is_default_bg() {
        return Color::Default;
    }
    if color.is_indexed() {
        if let Some(idx) = color.get_index() {
            return Color::Indexed(idx);
        }
    }
    if let Some((r, g, b)) = color.get_rgb() {
        return Color::Rgb(r, g, b);
    }
    Color::Default
}

#[cfg(feature = "backend-libvtermrs")]
fn convert_libvtermrs_attrs(attrs: &libvterm_rs::VTermScreenCellAttrs) -> CellAttrs {
    let mut cell_attrs = CellAttrs::empty();
    if attrs.bold() {
        cell_attrs |= CellAttrs::BOLD;
    }
    if attrs.italic() {
        cell_attrs |= CellAttrs::ITALIC;
    }
    if attrs.underline() > 0 {
        cell_attrs |= CellAttrs::UNDERLINE;
    }
    if attrs.strike() {
        cell_attrs |= CellAttrs::STRIKE;
    }
    if attrs.reverse() {
        cell_attrs |= CellAttrs::REVERSE;
    }
    if attrs.blink() {
        cell_attrs |= CellAttrs::BLINK;
    }
    cell_attrs
}

#[cfg(feature = "backend-libvtermrs")]
fn scrollback_line_to_libvtermrs_cells(
    line: &ScrollbackLine,
    cells: *mut VTermScreenCell,
    cols: usize,
) {
    unsafe {
        for i in 0..cols.min(line.cells.len()) {
            let cell = &line.cells[i];
            let out = &mut *cells.add(i);

            for j in 0..6 {
                out.chars[j] = cell.chars[j] as u32;
            }
            out.width = cell.width as i8;
            out.fg = color_to_libvtermrs(&cell.fg);
            out.bg = color_to_libvtermrs(&cell.bg);
        }

        for i in line.cells.len()..cols {
            let out = &mut *cells.add(i);
            for j in 0..6 {
                out.chars[j] = 0;
            }
            out.width = 1;
        }
    }
}

#[cfg(feature = "backend-libvtermrs")]
fn color_to_libvtermrs(color: &Color) -> VTermColor {
    match color {
        Color::Default => VTermColor::default(),
        Color::Indexed(idx) => VTermColor::indexed(*idx),
        Color::Rgb(r, g, b) => VTermColor::rgb(*r, *g, *b),
    }
}

#[cfg(feature = "backend-libvtermrs")]
impl VtBackend for LibvtermrsBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        let vt = VTerm::new(rows as c_int, cols as c_int);
        let vt_ptr = Box::into_raw(vt);

        vterm_set_utf8(vt_ptr, 1);

        let state = vterm_obtain_state(vt_ptr);
        let screen = vterm_obtain_screen(vt_ptr);

        vterm_screen_enable_altscreen(screen, 1);
        vterm_screen_reset(screen, 1);
        // Match C libvterm: use Scroll damage mode so the entire scroll region
        // is reported as damaged after a scroll, not just the cleared bottom row.
        vterm_screen_set_damage_merge(screen, VTermDamageSize::Scroll);

        let ctx = Box::new(CallbackContext {
            state: RwLock::new(BackendState {
                damage: DamageRegion::default(),
                cursor: CursorPos { row: 0, col: 0 },
                is_invalidated: true,
                scrollback: Vec::new(),
                alt_screen: false,
            }),
            event_tx: RwLock::new(None),
            vterm_state: state,
            cols,
        });
        let ctx_ptr = Box::into_raw(ctx);

        let callbacks = Box::new(VTermScreenCallbacks {
            damage: Some(damage_callback),
            moverect: None,
            movecursor: Some(movecursor_callback),
            settermprop: Some(settermprop_callback),
            bell: Some(bell_callback),
            resize: None,
            sb_pushline: Some(sb_pushline_callback),
            sb_popline: Some(sb_popline_callback),
            sb_clear: Some(sb_clear_callback),
        });

        unsafe {
            vterm_screen_set_callbacks(screen, callbacks.as_ref(), ctx_ptr as *mut c_void);
        }

        Ok(Self {
            vt: vt_ptr,
            screen,
            state,
            ctx: ctx_ptr,
            rows,
            cols,
            output_buffer: Vec::new(),
            _callbacks: callbacks,
        })
    }

    fn process_input(&mut self, data: &[u8]) -> Result<()> {
        #[cfg(debug_assertions)]
        eprintln!(
            "[libvtermrs] process_input: {} bytes, is_invalidated_before={}",
            data.len(),
            self.is_invalidated()
        );

        vterm_input_write(
            self.vt,
            data.as_ptr() as *const std::os::raw::c_char,
            data.len(),
        );
        vterm_screen_flush_damage(self.screen);

        #[cfg(debug_assertions)]
        eprintln!(
            "[libvtermrs] process_input: after flush, is_invalidated={}",
            self.is_invalidated()
        );

        Ok(())
    }

    fn get_screen_cell(&self, row: u16, col: u16) -> Cell {
        if row >= self.rows || col >= self.cols {
            return Cell::new(' ');
        }

        let pos = VTermPos {
            row: row as c_int,
            col: col as c_int,
        };
        let mut cell = VTermScreenCell::default();

        if vterm_screen_get_cell(self.screen, pos, &mut cell) == 0 {
            return Cell::new(' ');
        }

        Self::cell_from_vterm(&cell)
    }

    fn get_screen_line(&self, row: u16) -> Vec<Cell> {
        if row >= self.rows {
            return vec![Cell::new(' '); self.cols as usize];
        }

        let mut cells = Vec::with_capacity(self.cols as usize);
        for col in 0..self.cols {
            cells.push(self.get_screen_cell(row, col));
        }
        cells
    }

    fn get_screen_rows_batch(&self, start_row: u16, end_row: u16) -> Vec<Vec<Cell>> {
        (start_row..end_row)
            .map(|row| self.get_screen_line(row))
            .collect()
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.rows = rows;
        self.cols = cols;
        vterm_set_size(self.vt, rows as c_int, cols as c_int);
        self.ctx().state.write().is_invalidated = true;
        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        self.ctx().state.read().cursor
    }

    fn is_screen_eol(&self, row: u16, col: u16) -> bool {
        let pos = VTermPos {
            row: row as c_int,
            col: col as c_int,
        };
        vterm_screen_is_eol(self.screen, pos) != 0
    }

    fn is_alt_screen(&self) -> bool {
        self.ctx().state.read().alt_screen
    }

    fn get_title(&self) -> Option<String> {
        None
    }

    fn get_directory(&self) -> Option<String> {
        None
    }

    fn get_damage(&self) -> DamageRegion {
        let guard = self.ctx().state.read();
        if guard.is_invalidated {
            DamageRegion {
                start_row: guard.damage.start_row,
                end_row: guard.damage.end_row,
                is_full_redraw: guard.damage.start_row == 0 && guard.damage.end_row >= self.rows,
            }
        } else {
            DamageRegion::default()
        }
    }

    fn clear_damage(&mut self) {
        let mut guard = self.ctx().state.write();
        guard.damage = DamageRegion::default();
        guard.is_invalidated = false;
    }

    fn keyboard_key(&mut self, key: TermKey, mods: Modifiers) {
        let app_cursor = unsafe { (*self.state).is_application_cursor_keys() };
        let bytes = Self::key_to_bytes(key, mods, app_cursor);
        self.output_buffer.extend_from_slice(&bytes);
    }

    fn keyboard_unichar(&mut self, c: char, mods: Modifiers) {
        let bytes = Self::unichar_to_bytes(c, mods);
        self.output_buffer.extend_from_slice(&bytes);
    }

    fn keyboard_start_paste(&mut self) {
        self.output_buffer.extend_from_slice(b"\x1b[200~");
    }

    fn keyboard_end_paste(&mut self) {
        self.output_buffer.extend_from_slice(b"\x1b[201~");
    }

    fn output_read(&mut self, buf: &mut [u8]) -> usize {
        let mut vterm_buf = vec![0u8; 4096];
        let vterm_len = libvterm_rs::vterm_output_read(
            self.vt,
            vterm_buf.as_mut_ptr() as *mut std::os::raw::c_char,
            vterm_buf.len(),
        );
        if vterm_len > 0 {
            self.output_buffer
                .extend_from_slice(&vterm_buf[..vterm_len]);
        }

        let len = self.output_buffer.len().min(buf.len());
        if len > 0 {
            buf[..len].copy_from_slice(&self.output_buffer[..len]);
            self.output_buffer.drain(..len);
        }
        len
    }

    fn get_rows(&self) -> u16 {
        self.rows
    }

    fn get_cols(&self) -> u16 {
        self.cols
    }
}

#[cfg(feature = "backend-libvtermrs")]
impl Drop for LibvtermrsBackend {
    fn drop(&mut self) {
        unsafe {
            // Clear callbacks first to prevent any potential use-after-free
            // if vterm_free triggers any cleanup that invokes callbacks
            if !self.screen.is_null() {
                vterm_screen_set_callbacks(self.screen, std::ptr::null(), std::ptr::null_mut());
            }
            // Now safe to drop vt (which owns screen and state)
            if !self.vt.is_null() {
                libvterm_rs::vterm_free(self.vt);
            }
            // Finally drop the callback context
            if !self.ctx.is_null() {
                let _ = Box::from_raw(self.ctx);
            }
        }
    }
}

#[cfg(not(feature = "backend-libvtermrs"))]
impl LibvtermrsBackend {
    pub fn set_event_sender(&mut self, _tx: EventSender) {}
    pub fn is_invalidated(&self) -> bool {
        false
    }
    pub fn clear_invalidated(&mut self) {}
    pub fn set_default_colors(&mut self, _fg: (u8, u8, u8), _bg: (u8, u8, u8)) {}
}

#[cfg(not(feature = "backend-libvtermrs"))]
impl VtBackend for LibvtermrsBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        Ok(Self {
            damage: RwLock::new(DamageRegion::default()),
            rows,
            cols,
        })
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
        (start_row..end_row)
            .map(|_| vec![Cell::new(' '); self.cols as usize])
            .collect()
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
        true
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

    fn keyboard_key(&mut self, _key: TermKey, _mods: Modifiers) {}

    fn keyboard_unichar(&mut self, _c: char, _mods: Modifiers) {}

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

#[cfg(all(test, feature = "backend-libvtermrs"))]
mod tests {
    use super::*;

    #[test]
    fn test_color_persistence_through_backend() {
        let mut backend = LibvtermrsBackend::new(24, 80).unwrap();

        backend.process_input(b"\x1b[31mRED\x1b[0m").unwrap();

        let cell = backend.get_screen_cell(0, 0);
        assert_eq!(cell.char(), 'R');
        assert!(
            matches!(cell.fg, Color::Indexed(1)),
            "Expected red (indexed 1), got {:?}",
            cell.fg
        );

        backend.process_input(b"\nNormal text").unwrap();

        let cell = backend.get_screen_cell(0, 0);
        assert_eq!(cell.char(), 'R');
        assert!(
            matches!(cell.fg, Color::Indexed(1)),
            "Red cell should still be red after newline, got {:?}",
            cell.fg
        );
    }

    #[test]
    fn test_color_after_scroll() {
        let mut backend = LibvtermrsBackend::new(5, 80).unwrap();

        backend.process_input(b"\x1b[32mGREEN\x1b[0m").unwrap();

        let cell = backend.get_screen_cell(0, 0);
        assert!(
            matches!(cell.fg, Color::Indexed(2)),
            "Expected green (indexed 2), got {:?}",
            cell.fg
        );

        for i in 0..10 {
            backend
                .process_input(format!("\nLine {}", i).as_bytes())
                .unwrap();
        }

        let _cell = backend.get_screen_cell(0, 0);
    }

    #[test]
    fn test_default_color_detection() {
        let mut backend = LibvtermrsBackend::new(24, 80).unwrap();

        backend.process_input(b"Default").unwrap();

        let cell = backend.get_screen_cell(0, 0);
        assert_eq!(cell.char(), 'D');
        assert!(
            matches!(cell.fg, Color::Default),
            "Expected default color, got {:?}",
            cell.fg
        );

        backend.process_input(b"\x1b[31mRed").unwrap();

        let cell = backend.get_screen_cell(0, 7);
        assert_eq!(cell.char(), 'R');
        assert!(
            matches!(cell.fg, Color::Indexed(1)),
            "Expected red, got {:?}",
            cell.fg
        );

        backend.process_input(b"\x1b[0mNormal").unwrap();

        let cell = backend.get_screen_cell(0, 10);
        assert_eq!(cell.char(), 'N');
        assert!(
            matches!(cell.fg, Color::Default),
            "Expected default after reset, got {:?}",
            cell.fg
        );

        let cell = backend.get_screen_cell(0, 0);
        assert!(
            matches!(cell.fg, Color::Default),
            "Original default should still be default, got {:?}",
            cell.fg
        );

        let cell = backend.get_screen_cell(0, 7);
        assert!(
            matches!(cell.fg, Color::Indexed(1)),
            "Red should still be red, got {:?}",
            cell.fg
        );
    }

    #[test]
    fn test_alt_screen_detection() {
        let mut backend = LibvtermrsBackend::new(24, 80).unwrap();
        let event_channel = crate::event::create_event_channel();
        backend.set_event_sender(event_channel.sender());

        assert!(!backend.is_alt_screen(), "Should start in normal screen");

        // Enter alt screen (smcup)
        backend.process_input(b"\x1b[?1049h").unwrap();
        assert!(backend.is_alt_screen(), "Should be in alt screen after \\e[?1049h");

        // Check that AltScreenChanged event was emitted
        let events = event_channel.drain();
        assert!(
            events.iter().any(|e| matches!(e, crate::event::TermEvent::AltScreenChanged(true))),
            "Expected AltScreenChanged(true) in events, got {:?}",
            events
        );

        // Leave alt screen (rmcup)
        backend.process_input(b"\x1b[?1049l").unwrap();
        assert!(!backend.is_alt_screen(), "Should be back in normal screen after \\e[?1049l");

        let events = event_channel.drain();
        assert!(
            events.iter().any(|e| matches!(e, crate::event::TermEvent::AltScreenChanged(false))),
            "Expected AltScreenChanged(false) in events, got {:?}",
            events
        );
    }
}
