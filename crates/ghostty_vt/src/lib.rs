use std::ffi::c_void;
use std::fmt;
use std::ptr::NonNull;

pub use ghostty_vt_sys::KittyPlacementInfo;

#[derive(Debug)]
pub enum Error {
    CreateFailed,
    FeedFailed(i32),
    ScrollFailed(i32),
    DumpFailed,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::CreateFailed => write!(f, "terminal create failed"),
            Error::FeedFailed(code) => write!(f, "terminal feed failed: {code}"),
            Error::ScrollFailed(code) => write!(f, "terminal scroll failed: {code}"),
            Error::DumpFailed => write!(f, "terminal dump failed"),
        }
    }
}

impl std::error::Error for Error {}

pub struct Terminal {
    ptr: NonNull<c_void>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellStyle {
    pub fg: Rgb,
    pub bg: Rgb,
    pub flags: u8,
    pub color_flags: u8,
    pub fg_palette_idx: u8,
    pub bg_palette_idx: u8,
}

#[derive(Clone, Debug)]
pub struct CellData {
    pub char: char,
    pub width: u8,
    pub fg: Rgb,
    pub bg: Rgb,
    pub flags: u8,
    pub color_flags: u8,
    pub fg_palette_idx: u8,
    pub bg_palette_idx: u8,
}

impl Default for CellData {
    fn default() -> Self {
        Self {
            char: ' ',
            width: 1,
            fg: Rgb {
                r: 0xFF,
                g: 0xFF,
                b: 0xFF,
            },
            bg: Rgb { r: 0, g: 0, b: 0 },
            flags: 0,
            color_flags: 0x03,
            fg_palette_idx: 0,
            bg_palette_idx: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RowData {
    pub text: String,
    pub styles: Vec<CellStyle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StyleRun {
    pub start_col: u16,
    pub end_col: u16,
    pub fg: Rgb,
    pub bg: Rgb,
    pub flags: u8,
    pub color_flags: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub super_key: bool,
}

impl KeyModifiers {
    fn bits(self) -> u16 {
        let mut bits = 0u16;
        if self.shift {
            bits |= 0x0001;
        }
        if self.control {
            bits |= 0x0002;
        }
        if self.alt {
            bits |= 0x0004;
        }
        if self.super_key {
            bits |= 0x0008;
        }
        bits
    }
}

pub fn encode_key_named(name: &str, modifiers: KeyModifiers) -> Option<Vec<u8>> {
    if name.is_empty() {
        return None;
    }

    let bytes = unsafe {
        ghostty_vt_sys::ghostty_vt_encode_key_named(name.as_ptr(), name.len(), modifiers.bits())
    };
    if bytes.ptr.is_null() || bytes.len == 0 {
        return None;
    }

    let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
    let out = slice.to_vec();
    unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
    Some(out)
}

impl Terminal {
    pub fn new(cols: u16, rows: u16) -> Result<Self, Error> {
        let ptr = unsafe { ghostty_vt_sys::ghostty_vt_terminal_new(cols, rows) };
        let ptr = NonNull::new(ptr).ok_or(Error::CreateFailed)?;
        Ok(Self { ptr })
    }

    pub fn set_default_colors(&mut self, fg: Rgb, bg: Rgb) {
        unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_set_default_colors(
                self.ptr.as_ptr(),
                fg.r,
                fg.g,
                fg.b,
                bg.r,
                bg.g,
                bg.b,
            )
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let rc = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_feed(self.ptr.as_ptr(), bytes.as_ptr(), bytes.len())
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(Error::FeedFailed(rc))
        }
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<(), Error> {
        let rc =
            unsafe { ghostty_vt_sys::ghostty_vt_terminal_resize(self.ptr.as_ptr(), cols, rows) };
        if rc == 0 {
            Ok(())
        } else {
            Err(Error::ScrollFailed(rc))
        }
    }

    pub fn dump_viewport(&self) -> Result<String, Error> {
        let bytes = unsafe { ghostty_vt_sys::ghostty_vt_terminal_dump_viewport(self.ptr.as_ptr()) };
        if bytes.ptr.is_null() {
            return Err(Error::DumpFailed);
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let s = String::from_utf8_lossy(slice).into_owned();
        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Ok(s)
    }

    pub fn dump_viewport_row(&self, row: u16) -> Result<String, Error> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_dump_viewport_row(self.ptr.as_ptr(), row)
        };
        if bytes.ptr.is_null() {
            return Err(Error::DumpFailed);
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let s = String::from_utf8_lossy(slice).into_owned();
        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Ok(s)
    }

    pub fn dump_viewport_row_cell_styles(&self, row: u16) -> Result<Vec<CellStyle>, Error> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_dump_viewport_row_cell_styles(
                self.ptr.as_ptr(),
                row,
            )
        };
        if bytes.ptr.is_null() {
            return Err(Error::DumpFailed);
        }
        if bytes.len == 0 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Ok(Vec::new());
        }
        if bytes.len % 10 != 0 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Err(Error::DumpFailed);
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let mut out = Vec::with_capacity(bytes.len / 10);
        for chunk in slice.chunks_exact(10) {
            out.push(CellStyle {
                fg: Rgb {
                    r: chunk[0],
                    g: chunk[1],
                    b: chunk[2],
                },
                bg: Rgb {
                    r: chunk[3],
                    g: chunk[4],
                    b: chunk[5],
                },
                flags: chunk[6],
                color_flags: chunk[7],
                fg_palette_idx: chunk[8],
                bg_palette_idx: chunk[9],
            });
        }

        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Ok(out)
    }

    pub fn dump_viewport_row_style_runs(&self, row: u16) -> Result<Vec<StyleRun>, Error> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_dump_viewport_row_style_runs(self.ptr.as_ptr(), row)
        };
        if bytes.ptr.is_null() {
            return Err(Error::DumpFailed);
        }
        if bytes.len == 0 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Ok(Vec::new());
        }
        if bytes.len % 12 != 0 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Err(Error::DumpFailed);
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let mut out = Vec::with_capacity(bytes.len / 12);
        for chunk in slice.chunks_exact(12) {
            out.push(StyleRun {
                start_col: u16::from_ne_bytes([chunk[0], chunk[1]]),
                end_col: u16::from_ne_bytes([chunk[2], chunk[3]]),
                fg: Rgb {
                    r: chunk[4],
                    g: chunk[5],
                    b: chunk[6],
                },
                bg: Rgb {
                    r: chunk[7],
                    g: chunk[8],
                    b: chunk[9],
                },
                flags: chunk[10],
                color_flags: chunk[11],
            });
        }

        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Ok(out)
    }

    pub fn take_dirty_viewport_rows(&mut self, rows: u16) -> Result<Vec<u16>, Error> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_take_dirty_viewport_rows(self.ptr.as_ptr(), rows)
        };
        if bytes.ptr.is_null() || bytes.len == 0 {
            return Ok(Vec::new());
        }
        if bytes.len % 2 != 0 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Err(Error::DumpFailed);
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let mut out = Vec::with_capacity(bytes.len / 2);
        for chunk in slice.chunks_exact(2) {
            out.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Ok(out)
    }

    pub fn clear_damage(&mut self, rows: u16) {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_clear_damage(self.ptr.as_ptr(), rows) }
    }

    pub fn take_viewport_scroll_delta(&mut self) -> i32 {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_take_viewport_scroll_delta(self.ptr.as_ptr()) }
    }

    pub fn cursor_position(&self) -> Option<(u16, u16)> {
        let mut col: u16 = 0;
        let mut row: u16 = 0;
        let ok = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_cursor_position(
                self.ptr.as_ptr(),
                &mut col as *mut u16,
                &mut row as *mut u16,
            )
        };
        ok.then_some((col, row))
    }

    pub fn hyperlink_at(&self, col: u16, row: u16) -> Option<String> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_hyperlink_at(self.ptr.as_ptr(), col, row)
        };
        if bytes.ptr.is_null() || bytes.len == 0 {
            return None;
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let s = String::from_utf8_lossy(slice).into_owned();
        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Some(s)
    }

    /// Get the current window title set via OSC 0/2, if any.
    pub fn get_title(&self) -> Option<String> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_get_title(self.ptr.as_ptr())
        };
        if bytes.ptr.is_null() || bytes.len == 0 {
            return None;
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let s = String::from_utf8_lossy(slice).into_owned();
        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Some(s)
    }

    /// Get the current working directory set via OSC 7, if any.
    /// Returns the raw URL string (e.g. "file:///home/user/dir").
    pub fn get_pwd(&self) -> Option<String> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_get_pwd(self.ptr.as_ptr())
        };
        if bytes.ptr.is_null() || bytes.len == 0 {
            return None;
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let s = String::from_utf8_lossy(slice).into_owned();
        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Some(s)
    }

    pub fn scroll_viewport(&mut self, delta_lines: i32) -> Result<(), Error> {
        let rc = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_scroll_viewport(self.ptr.as_ptr(), delta_lines)
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(Error::ScrollFailed(rc))
        }
    }

    pub fn scroll_viewport_top(&mut self) -> Result<(), Error> {
        let rc =
            unsafe { ghostty_vt_sys::ghostty_vt_terminal_scroll_viewport_top(self.ptr.as_ptr()) };
        if rc == 0 {
            Ok(())
        } else {
            Err(Error::ScrollFailed(rc))
        }
    }

    pub fn scroll_viewport_bottom(&mut self) -> Result<(), Error> {
        let rc = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_scroll_viewport_bottom(self.ptr.as_ptr())
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(Error::ScrollFailed(rc))
        }
    }

    pub fn scrollback_len(&self) -> u32 {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_scrollback_len(self.ptr.as_ptr()) }
    }

    pub fn dump_scrollback_row(&self, index: u32) -> Result<String, Error> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_dump_scrollback_row(self.ptr.as_ptr(), index)
        };
        if bytes.ptr.is_null() {
            return Err(Error::DumpFailed);
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let s = String::from_utf8_lossy(slice).into_owned();
        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Ok(s)
    }

    pub fn dump_scrollback_row_cell_styles(&self, index: u32) -> Result<Vec<CellStyle>, Error> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_dump_scrollback_row_cell_styles(
                self.ptr.as_ptr(),
                index,
            )
        };
        if bytes.ptr.is_null() {
            return Err(Error::DumpFailed);
        }
        if bytes.len == 0 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Ok(Vec::new());
        }
        if bytes.len % 10 != 0 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Err(Error::DumpFailed);
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let mut out = Vec::with_capacity(bytes.len / 10);
        for chunk in slice.chunks_exact(10) {
            out.push(CellStyle {
                fg: Rgb {
                    r: chunk[0],
                    g: chunk[1],
                    b: chunk[2],
                },
                bg: Rgb {
                    r: chunk[3],
                    g: chunk[4],
                    b: chunk[5],
                },
                flags: chunk[6],
                color_flags: chunk[7],
                fg_palette_idx: chunk[8],
                bg_palette_idx: chunk[9],
            });
        }

        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Ok(out)
    }

    pub fn take_scrollback_delta(&mut self) -> i32 {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_take_scrollback_delta(self.ptr.as_ptr()) }
    }

    pub fn get_cell_at(&self, row: u16, col: u16) -> CellData {
        let raw =
            unsafe { ghostty_vt_sys::ghostty_vt_terminal_get_cell_at(self.ptr.as_ptr(), row, col) };

        let char_slice = &raw.char_bytes[..raw.char_len as usize];
        let c = std::str::from_utf8(char_slice)
            .ok()
            .and_then(|s| s.chars().next())
            .unwrap_or(' ');

        CellData {
            char: c,
            width: raw.width,
            fg: Rgb {
                r: raw.fg_r,
                g: raw.fg_g,
                b: raw.fg_b,
            },
            bg: Rgb {
                r: raw.bg_r,
                g: raw.bg_g,
                b: raw.bg_b,
            },
            flags: raw.flags,
            color_flags: raw.color_flags,
            fg_palette_idx: raw.fg_palette_idx,
            bg_palette_idx: raw.bg_palette_idx,
        }
    }

    pub fn get_cells_batch(&self, start_row: u16, end_row: u16, cols: u16) -> Vec<CellData> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_get_cells_batch(
                self.ptr.as_ptr(),
                start_row,
                end_row,
            )
        };

        if bytes.ptr.is_null() || bytes.len == 0 {
            return Vec::new();
        }

        let cell_size = std::mem::size_of::<ghostty_vt_sys::ghostty_vt_cell_data_t>();
        let num_cells = bytes.len / cell_size;
        let expected_cells = (end_row - start_row) as usize * cols as usize;

        if num_cells != expected_cells {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Vec::new();
        }

        let raw_cells = unsafe {
            std::slice::from_raw_parts(
                bytes.ptr as *const ghostty_vt_sys::ghostty_vt_cell_data_t,
                num_cells,
            )
        };

        let result: Vec<CellData> = raw_cells
            .iter()
            .map(|raw| {
                let char_slice = &raw.char_bytes[..raw.char_len as usize];
                let c = std::str::from_utf8(char_slice)
                    .ok()
                    .and_then(|s| s.chars().next())
                    .unwrap_or(' ');

                CellData {
                    char: c,
                    width: raw.width,
                    fg: Rgb {
                        r: raw.fg_r,
                        g: raw.fg_g,
                        b: raw.fg_b,
                    },
                    bg: Rgb {
                        r: raw.bg_r,
                        g: raw.bg_g,
                        b: raw.bg_b,
                    },
                    flags: raw.flags,
                    color_flags: raw.color_flags,
                    fg_palette_idx: raw.fg_palette_idx,
                    bg_palette_idx: raw.bg_palette_idx,
                }
            })
            .collect();

        unsafe { ghostty_vt_sys::ghostty_vt_cells_free(bytes) };
        result
    }

    pub fn dump_viewport_row_combined(&self, row: u16) -> Result<RowData, Error> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_dump_viewport_row_combined(self.ptr.as_ptr(), row)
        };
        if bytes.ptr.is_null() {
            return Err(Error::DumpFailed);
        }
        if bytes.len < 4 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Err(Error::DumpFailed);
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };

        let text_len = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]) as usize;
        let text_padded_len = (text_len + 3) & !3;

        if bytes.len < 4 + text_padded_len {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Err(Error::DumpFailed);
        }

        let text = String::from_utf8_lossy(&slice[4..4 + text_len]).into_owned();

        let styles_start = 4 + text_padded_len;
        let styles_slice = &slice[styles_start..];

        if styles_slice.len() % 10 != 0 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Err(Error::DumpFailed);
        }

        let mut styles = Vec::with_capacity(styles_slice.len() / 10);
        for chunk in styles_slice.chunks_exact(10) {
            styles.push(CellStyle {
                fg: Rgb {
                    r: chunk[0],
                    g: chunk[1],
                    b: chunk[2],
                },
                bg: Rgb {
                    r: chunk[3],
                    g: chunk[4],
                    b: chunk[5],
                },
                flags: chunk[6],
                color_flags: chunk[7],
                fg_palette_idx: chunk[8],
                bg_palette_idx: chunk[9],
            });
        }

        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Ok(RowData { text, styles })
    }

    pub fn dump_viewport_rows_batch(
        &self,
        start_row: u16,
        end_row: u16,
    ) -> Result<Vec<RowData>, Error> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_dump_viewport_rows_batch(
                self.ptr.as_ptr(),
                start_row,
                end_row,
            )
        };
        if bytes.ptr.is_null() || bytes.len < 2 {
            return Err(Error::DumpFailed);
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let row_count = u16::from_le_bytes([slice[0], slice[1]]) as usize;

        let mut rows = Vec::with_capacity(row_count);
        let mut offset = 2;

        for _ in 0..row_count {
            if offset + 2 > slice.len() {
                break;
            }

            let text_len = u16::from_le_bytes([slice[offset], slice[offset + 1]]) as usize;
            offset += 2;

            if offset + text_len > slice.len() {
                break;
            }

            let text = String::from_utf8_lossy(&slice[offset..offset + text_len]).into_owned();
            offset += text_len;

            if offset + 2 > slice.len() {
                break;
            }

            let cell_count = u16::from_le_bytes([slice[offset], slice[offset + 1]]) as usize;
            offset += 2;

            let styles_len = cell_count * 10;
            if offset + styles_len > slice.len() {
                break;
            }

            let mut styles = Vec::with_capacity(cell_count);
            for chunk in slice[offset..offset + styles_len].chunks_exact(10) {
                styles.push(CellStyle {
                    fg: Rgb {
                        r: chunk[0],
                        g: chunk[1],
                        b: chunk[2],
                    },
                    bg: Rgb {
                        r: chunk[3],
                        g: chunk[4],
                        b: chunk[5],
                    },
                    flags: chunk[6],
                    color_flags: chunk[7],
                    fg_palette_idx: chunk[8],
                    bg_palette_idx: chunk[9],
                });
            }
            offset += styles_len;

            rows.push(RowData { text, styles });
        }

        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Ok(rows)
    }

    pub fn get_size(&self) -> (u16, u16) {
        let mut cols: u16 = 0;
        let mut rows: u16 = 0;
        unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_get_size(self.ptr.as_ptr(), &mut cols, &mut rows);
        }
        (cols, rows)
    }

    pub fn is_alt_screen(&self) -> bool {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_is_alt_screen(self.ptr.as_ptr()) }
    }

    /// Returns the underline color for the cell at (row, col), if one is set.
    /// Returns None if the cell uses the default (no explicit underline color).
    pub fn get_cell_underline_color(&self, row: u16, col: u16) -> Option<(u8, u8, u8)> {
        let result = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_get_cell_underline_color(self.ptr.as_ptr(), row, col)
        };
        if result.has_color != 0 {
            Some((result.r, result.g, result.b))
        } else {
            None
        }
    }

    /// Returns extra combining codepoints for the cell at (row, col).
    /// Returns an empty Vec if the cell has no combining characters.
    /// The returned codepoints are BEYOND the primary codepoint.
    pub fn get_cell_grapheme(&self, row: u16, col: u16) -> Vec<char> {
        let result = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_get_cell_grapheme(self.ptr.as_ptr(), row, col)
        };
        if result.count == 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(result.count as usize);
        for i in 0..result.count as usize {
            if let Some(c) = char::from_u32(result.codepoints[i]) {
                out.push(c);
            }
        }
        out
    }

    /// Query DECCKM (application cursor keys) mode state.
    pub fn is_app_cursor_keys(&self) -> bool {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_is_app_cursor_keys(self.ptr.as_ptr()) }
    }

    /// Check if a viewport row ends with a soft wrap (line continuation).
    pub fn row_is_wrapped(&self, row: u16) -> bool {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_row_is_wrapped(self.ptr.as_ptr(), row) }
    }

    /// Query cursor visibility (DECTCEM, mode 25).
    pub fn is_cursor_visible(&self) -> bool {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_is_cursor_visible(self.ptr.as_ptr()) }
    }

    /// Get cursor style: 0=default, 1=block, 2=underline, 3=bar.
    pub fn cursor_style(&self) -> u8 {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_cursor_style(self.ptr.as_ptr()) }
    }

    /// Query reverse video mode (DECSCNM, mode 5).
    pub fn is_reverse_video(&self) -> bool {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_is_reverse_video(self.ptr.as_ptr()) }
    }

    /// Query arbitrary terminal mode by number.
    pub fn is_mode_enabled(&self, mode_num: u16, is_ansi: bool) -> bool {
        unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_is_mode_enabled(
                self.ptr.as_ptr(),
                mode_num,
                is_ansi,
            )
        }
    }

    // ============================================================
    // Kitty Graphics Protocol
    // ============================================================

    /// Get the number of active kitty image placements.
    pub fn kitty_placements_count(&self) -> u32 {
        unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_kitty_placements_count(self.ptr.as_ptr())
        }
    }

    /// Get all visible kitty image placements with their metadata.
    pub fn get_kitty_placements(&self) -> Vec<KittyPlacementInfo> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_get_kitty_placements(self.ptr.as_ptr())
        };
        if bytes.ptr.is_null() || bytes.len == 0 {
            return Vec::new();
        }

        let info_size = std::mem::size_of::<KittyPlacementInfo>();
        if bytes.len % info_size != 0 {
            unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
            return Vec::new();
        }

        let count = bytes.len / info_size;
        let slice = unsafe {
            std::slice::from_raw_parts(bytes.ptr as *const KittyPlacementInfo, count)
        };
        let result = slice.to_vec();
        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        result
    }

    /// Get the raw image data for a kitty image by ID.
    /// Returns None if the image doesn't exist or has no data.
    pub fn get_kitty_image_data(&self, image_id: u32) -> Option<Vec<u8>> {
        let bytes = unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_get_kitty_image_data(
                self.ptr.as_ptr(),
                image_id,
            )
        };
        if bytes.ptr.is_null() || bytes.len == 0 {
            return None;
        }

        let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
        let result = slice.to_vec();
        unsafe { ghostty_vt_sys::ghostty_vt_bytes_free(bytes) };
        Some(result)
    }

    /// Check if kitty graphics state has changed since last clear.
    pub fn kitty_graphics_dirty(&self) -> bool {
        unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_kitty_graphics_dirty(self.ptr.as_ptr())
        }
    }

    /// Clear the kitty graphics dirty flag.
    pub fn kitty_graphics_clear_dirty(&mut self) {
        unsafe {
            ghostty_vt_sys::ghostty_vt_terminal_kitty_graphics_clear_dirty(self.ptr.as_ptr())
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        unsafe { ghostty_vt_sys::ghostty_vt_terminal_free(self.ptr.as_ptr()) }
    }
}

pub fn terminal_new(cols: u16, rows: u16) -> Result<Terminal, Error> {
    Terminal::new(cols, rows)
}
