use std::os::raw::{c_int, c_void, c_char, c_uchar, c_ulong};

#[repr(C)]
pub struct VTerm { _private: [u8; 0] }
#[repr(C)]
pub struct VTermState { _private: [u8; 0] }
#[repr(C)]
pub struct VTermScreen { _private: [u8; 0] }

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VTermPos {
    pub row: c_int,
    pub col: c_int,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VTermRect {
    pub start_row: c_int,
    pub end_row: c_int,
    pub start_col: c_int,
    pub end_col: c_int,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VTermColor {
    pub type_: u8,
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub index: u8,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VTermScreenCell {
    pub chars: [u32; 6],
    pub width: c_char,
    pub attrs: VTermScreenCellAttrs,
    pub fg: VTermColor,
    pub bg: VTermColor,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct VTermScreenCellAttrs {
    pub bold: u8,
    pub underline: u8,
    pub italic: u8,
    pub blink: u8,
    pub reverse: u8,
    pub conceal: u8,
    pub strike: u8,
    pub font: u8,
    pub dwl: u8,
    pub dhl: u8,
}

#[link(name = "vterm")]
unsafe extern "C" {
    pub fn vterm_new(rows: c_int, cols: c_int) -> *mut VTerm;
    pub fn vterm_free(vt: *mut VTerm);
    pub fn vterm_set_size(vt: *mut VTerm, rows: c_int, cols: c_int);
    pub fn vterm_set_utf8(vt: *mut VTerm, is_utf8: c_int);
    
    pub fn vterm_input_write(vt: *mut VTerm, bytes: *const c_char, len: usize) -> usize;
    
    pub fn vterm_obtain_screen(vt: *mut VTerm) -> *mut VTermScreen;
    pub fn vterm_screen_get_cell(screen: *mut VTermScreen, pos: VTermPos, cell: *mut VTermScreenCell) -> c_int;
    
    pub fn vterm_obtain_state(vt: *mut VTerm) -> *mut VTermState;
    pub fn vterm_state_get_cursorpos(state: *mut VTermState, pos: *mut VTermPos);
}
