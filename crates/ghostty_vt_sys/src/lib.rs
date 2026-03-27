#[repr(C)]
pub struct ghostty_vt_bytes_t {
    pub ptr: *const u8,
    pub len: usize,
}

/// Cell data for direct cell access - matches Zig CellData struct
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ghostty_vt_cell_data_t {
    /// UTF-8 encoded character (up to 4 bytes, null-padded)
    pub char_bytes: [u8; 4],
    /// Number of valid bytes in char_bytes
    pub char_len: u8,
    /// Cell width (1 for normal, 2 for wide chars)
    pub width: u8,
    /// Foreground color RGB
    pub fg_r: u8,
    pub fg_g: u8,
    pub fg_b: u8,
    /// Background color RGB
    pub bg_r: u8,
    pub bg_g: u8,
    pub bg_b: u8,
    /// Style flags
    pub flags: u8,
    /// Color type flags:
    /// bit 0: fg is default (1) or not (0)
    /// bit 1: bg is default (1) or not (0)
    /// bit 2: fg is palette index (1) or RGB (0) - if not default
    /// bit 3: bg is palette index (1) or RGB (0) - if not default
    /// bits 4-6: underline style (0=none, 1=single, 2=double, 3=curly, 4=dotted, 5=dashed)
    /// bit 7: reserved
    pub color_flags: u8,
    pub fg_palette_idx: u8,
    pub bg_palette_idx: u8,
}

pub const PINNED_GHOSTTY_TAG: &str = "main (250877eff)";
pub const PINNED_ZIG_VERSION: &str = "0.15.2";

unsafe extern "C" {
    pub fn ghostty_vt_terminal_new(cols: u16, rows: u16) -> *mut core::ffi::c_void;
    pub fn ghostty_vt_terminal_free(terminal: *mut core::ffi::c_void);

    pub fn ghostty_vt_terminal_set_default_colors(
        terminal: *mut core::ffi::c_void,
        fg_r: u8,
        fg_g: u8,
        fg_b: u8,
        bg_r: u8,
        bg_g: u8,
        bg_b: u8,
    );

    pub fn ghostty_vt_terminal_feed(
        terminal: *mut core::ffi::c_void,
        bytes: *const u8,
        len: usize,
    ) -> core::ffi::c_int;

    pub fn ghostty_vt_terminal_resize(
        terminal: *mut core::ffi::c_void,
        cols: u16,
        rows: u16,
    ) -> core::ffi::c_int;

    pub fn ghostty_vt_terminal_scroll_viewport(
        terminal: *mut core::ffi::c_void,
        delta_lines: i32,
    ) -> core::ffi::c_int;

    pub fn ghostty_vt_terminal_scroll_viewport_top(
        terminal: *mut core::ffi::c_void,
    ) -> core::ffi::c_int;

    pub fn ghostty_vt_terminal_scroll_viewport_bottom(
        terminal: *mut core::ffi::c_void,
    ) -> core::ffi::c_int;

    pub fn ghostty_vt_terminal_cursor_position(
        terminal: *mut core::ffi::c_void,
        col_out: *mut u16,
        row_out: *mut u16,
    ) -> bool;

    pub fn ghostty_vt_terminal_dump_viewport(
        terminal: *mut core::ffi::c_void,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_terminal_dump_viewport_row(
        terminal: *mut core::ffi::c_void,
        row: u16,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_terminal_dump_viewport_row_cell_styles(
        terminal: *mut core::ffi::c_void,
        row: u16,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_terminal_dump_viewport_row_style_runs(
        terminal: *mut core::ffi::c_void,
        row: u16,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_terminal_take_dirty_viewport_rows(
        terminal: *mut core::ffi::c_void,
        rows: u16,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_terminal_clear_damage(terminal: *mut core::ffi::c_void, rows: u16);

    pub fn ghostty_vt_terminal_take_viewport_scroll_delta(terminal: *mut core::ffi::c_void) -> i32;

    pub fn ghostty_vt_terminal_hyperlink_at(
        terminal: *mut core::ffi::c_void,
        col: u16,
        row: u16,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_terminal_get_title(
        terminal: *mut core::ffi::c_void,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_terminal_get_pwd(
        terminal: *mut core::ffi::c_void,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_encode_key_named(
        name: *const u8,
        name_len: usize,
        modifiers: u16,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_bytes_free(bytes: ghostty_vt_bytes_t);

    /// Free CellData array returned by get_cells_batch
    /// MUST be used instead of ghostty_vt_bytes_free for CellData arrays
    pub fn ghostty_vt_cells_free(bytes: ghostty_vt_bytes_t);

    // Scrollback API
    pub fn ghostty_vt_terminal_scrollback_len(terminal: *mut core::ffi::c_void) -> u32;

    pub fn ghostty_vt_terminal_dump_scrollback_row(
        terminal: *mut core::ffi::c_void,
        index: u32,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_terminal_dump_scrollback_row_cell_styles(
        terminal: *mut core::ffi::c_void,
        index: u32,
    ) -> ghostty_vt_bytes_t;

    pub fn ghostty_vt_terminal_take_scrollback_delta(terminal: *mut core::ffi::c_void) -> i32;

    // ============================================================
    // Efficient Cell Access API (NEW)
    // ============================================================

    /// Get a single cell at (row, col) - most efficient for random access
    pub fn ghostty_vt_terminal_get_cell_at(
        terminal: *mut core::ffi::c_void,
        row: u16,
        col: u16,
    ) -> ghostty_vt_cell_data_t;

    /// Get all cells in a row range as a flat CellData array
    /// Returns (end_row - start_row) * cols cells
    /// Much faster than calling get_cell_at for each cell
    pub fn ghostty_vt_terminal_get_cells_batch(
        terminal: *mut core::ffi::c_void,
        start_row: u16,
        end_row: u16,
    ) -> ghostty_vt_bytes_t;

    /// Get row with text and styles combined in one call
    /// Format: [text_len: u32][text: u8...][padding][styles: CellStyle...]
    pub fn ghostty_vt_terminal_dump_viewport_row_combined(
        terminal: *mut core::ffi::c_void,
        row: u16,
    ) -> ghostty_vt_bytes_t;

    /// Batch dump multiple rows at once - reduces FFI call overhead
    /// Format: [row_count: u16][row0_data][row1_data]...
    pub fn ghostty_vt_terminal_dump_viewport_rows_batch(
        terminal: *mut core::ffi::c_void,
        start_row: u16,
        end_row: u16,
    ) -> ghostty_vt_bytes_t;

    /// Get terminal dimensions
    pub fn ghostty_vt_terminal_get_size(
        terminal: *mut core::ffi::c_void,
        cols_out: *mut u16,
        rows_out: *mut u16,
    ) -> bool;

    /// Check if terminal is in alternate screen mode
    pub fn ghostty_vt_terminal_is_alt_screen(terminal: *mut core::ffi::c_void) -> bool;

    /// Get the underline color for a cell. has_color=0 means no underline color set.
    pub fn ghostty_vt_terminal_get_cell_underline_color(
        terminal: *mut core::ffi::c_void,
        row: u16,
        col: u16,
    ) -> ghostty_vt_underline_color_t;

    /// Get extra combining codepoints for a cell (grapheme cluster data).
    /// count=0 means no combining characters. codepoints are beyond the primary one.
    pub fn ghostty_vt_terminal_get_cell_grapheme(
        terminal: *mut core::ffi::c_void,
        row: u16,
        col: u16,
    ) -> ghostty_vt_grapheme_data_t;

    pub fn ghostty_vt_terminal_is_app_cursor_keys(
        terminal: *mut core::ffi::c_void,
    ) -> bool;

    pub fn ghostty_vt_terminal_row_is_wrapped(
        terminal: *mut core::ffi::c_void,
        row: u16,
    ) -> bool;

    /// Check if cursor is visible (DECTCEM, mode 25)
    pub fn ghostty_vt_terminal_is_cursor_visible(terminal: *mut core::ffi::c_void) -> bool;

    /// Get cursor style: 0=default, 1=block, 2=underline, 3=bar
    pub fn ghostty_vt_terminal_cursor_style(terminal: *mut core::ffi::c_void) -> u8;

    /// Check if reverse video mode is active (DECSCNM, mode 5)
    pub fn ghostty_vt_terminal_is_reverse_video(terminal: *mut core::ffi::c_void) -> bool;

    /// Query arbitrary terminal mode by number
    pub fn ghostty_vt_terminal_is_mode_enabled(
        terminal: *mut core::ffi::c_void,
        mode_num: u16,
        is_ansi: bool,
    ) -> bool;

    // ============================================================
    // Kitty Graphics Protocol API
    // ============================================================

    /// Get the number of active kitty image placements
    pub fn ghostty_vt_terminal_kitty_placements_count(
        terminal: *mut core::ffi::c_void,
    ) -> u32;

    /// Get all kitty image placements as a binary buffer of KittyPlacementInfo structs.
    /// Only includes placements visible in the current viewport.
    /// The returned bytes must be freed with ghostty_vt_bytes_free.
    pub fn ghostty_vt_terminal_get_kitty_placements(
        terminal: *mut core::ffi::c_void,
    ) -> ghostty_vt_bytes_t;

    /// Get the raw image data for a given image ID.
    /// The returned bytes must be freed with ghostty_vt_bytes_free.
    pub fn ghostty_vt_terminal_get_kitty_image_data(
        terminal: *mut core::ffi::c_void,
        image_id: u32,
    ) -> ghostty_vt_bytes_t;

    /// Check if kitty graphics state has changed since last clear
    pub fn ghostty_vt_terminal_kitty_graphics_dirty(
        terminal: *mut core::ffi::c_void,
    ) -> bool;

    /// Clear the kitty graphics dirty flag
    pub fn ghostty_vt_terminal_kitty_graphics_clear_dirty(
        terminal: *mut core::ffi::c_void,
    );
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ghostty_vt_underline_color_t {
    /// 0 = no underline color (default), 1 = has color
    pub has_color: u8,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ghostty_vt_grapheme_data_t {
    /// Number of extra codepoints (0 = no combining chars)
    pub count: u8,
    /// Extra codepoints beyond the primary one (u21 values stored as u32)
    pub codepoints: [u32; 8],
}

/// C-compatible kitty image placement info, matches Zig KittyPlacementInfo
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct KittyPlacementInfo {
    pub image_id: u32,
    pub placement_id: u32,
    pub screen_row: u16,
    pub screen_col: u16,
    pub source_x: u32,
    pub source_y: u32,
    pub source_width: u32,
    pub source_height: u32,
    pub display_columns: u32,
    pub display_rows: u32,
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub z_index: i32,
    pub is_virtual: bool,
}
