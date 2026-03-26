#![allow(dead_code)]

use crate::backend::{Cell, CellAttrs, Color};

#[cfg(feature = "backend-libvterm")]
use crate::backend::vterm_ffi::VTermScreenCell;

#[derive(Debug, Clone)]
pub struct ScrollbackLine {
    pub cells: Vec<Cell>,
    pub wrapped: bool,
}

impl ScrollbackLine {
    pub fn new(cols: usize) -> Self {
        Self {
            cells: vec![Cell::new(' '); cols],
            wrapped: false,
        }
    }

    #[cfg(feature = "backend-libvterm")]
    pub fn from_vterm_cells(cells: &[VTermScreenCell]) -> Self {
        Self::from_vterm_cells_with_state(cells, std::ptr::null_mut())
    }

    #[cfg(feature = "backend-libvterm")]
    pub fn from_vterm_cells_with_state(
        cells: &[VTermScreenCell],
        vterm_state: *mut crate::backend::vterm_ffi::VTermState,
    ) -> Self {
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

                let fg = convert_vterm_color_with_state(&c.fg, vterm_state);
                let bg = convert_vterm_color_with_state(&c.bg, vterm_state);

                Cell {
                    chars,
                    char_count: char_count as u8,
                    width: c.width.max(1) as u8,
                    fg,
                    bg,
                    attrs: convert_vterm_attrs(&c.attrs),
                    underline_style: super::backend::UnderlineStyle::None,
                    underline_color: None,
                }
            })
            .collect();

        Self {
            cells: converted,
            wrapped: false,
        }
    }

    #[cfg(feature = "backend-libvterm")]
    #[allow(unused_imports)]
    pub fn to_vterm_cells(&self, cells: *mut VTermScreenCell, cols: usize) {
        use crate::backend::vterm_ffi::{VTermColor, VTermScreenCellAttrs};

        unsafe {
            for i in 0..cols.min(self.cells.len()) {
                let cell = &self.cells[i];
                let out = &mut *cells.add(i);

                for j in 0..6 {
                    out.chars[j] = cell.chars[j] as u32;
                }
                out.width = cell.width as i8;
                out.fg = color_to_vterm(&cell.fg);
                out.bg = color_to_vterm(&cell.bg);
                out.attrs = attrs_to_vterm(&cell.attrs);
            }

            for i in self.cells.len()..cols {
                let out = &mut *cells.add(i);
                for j in 0..6 {
                    out.chars[j] = 0;
                }
                out.width = 1;
            }
        }
    }
}

#[cfg(feature = "backend-libvterm")]
pub(crate) fn convert_vterm_color(c: &crate::backend::vterm_ffi::VTermColor) -> Color {
    const VTERM_COLOR_IS_INDEXED: u8 = 0x01;
    const VTERM_COLOR_IS_DEFAULT_FG: u8 = 0x02;
    const VTERM_COLOR_IS_DEFAULT_BG: u8 = 0x04;

    unsafe {
        let type_ = c.type_;

        if (type_ & VTERM_COLOR_IS_DEFAULT_FG) != 0 || (type_ & VTERM_COLOR_IS_DEFAULT_BG) != 0 {
            return Color::Default;
        }

        if (type_ & VTERM_COLOR_IS_INDEXED) != 0 {
            return Color::Indexed(c.indexed.idx);
        }

        let rgb = c.rgb;
        Color::Rgb(rgb.red, rgb.green, rgb.blue)
    }
}

/// Converts VTermColor to Color with indexed-to-RGB resolution via vterm_state.
///
/// CRITICAL: DEFAULT flags must be checked BEFORE vterm_state_convert_color_to_rgb()
/// because that C function clears them (type &= TYPE_MASK where TYPE_MASK=0x01).
#[cfg(feature = "backend-libvterm")]
pub(crate) fn convert_vterm_color_with_state(
    c: &crate::backend::vterm_ffi::VTermColor,
    vterm_state: *mut crate::backend::vterm_ffi::VTermState,
) -> Color {
    use crate::backend::vterm_ffi::vterm_state_convert_color_to_rgb;

    const VTERM_COLOR_IS_DEFAULT_FG: u8 = 0x02;
    const VTERM_COLOR_IS_DEFAULT_BG: u8 = 0x04;

    unsafe {
        let type_ = c.type_;
        let is_default =
            (type_ & VTERM_COLOR_IS_DEFAULT_FG) != 0 || (type_ & VTERM_COLOR_IS_DEFAULT_BG) != 0;

        if is_default {
            return Color::Default;
        }

        if vterm_state.is_null() {
            return convert_vterm_color(c);
        }

        let mut color = *c;
        vterm_state_convert_color_to_rgb(vterm_state, &mut color);
        let rgb = color.rgb;
        Color::Rgb(rgb.red, rgb.green, rgb.blue)
    }
}

#[cfg(feature = "backend-libvterm")]
pub(crate) fn convert_vterm_attrs(
    a: &crate::backend::vterm_ffi::VTermScreenCellAttrs,
) -> CellAttrs {
    let mut attrs = CellAttrs::empty();
    if a.bold() {
        attrs |= CellAttrs::BOLD;
    }
    if a.italic() {
        attrs |= CellAttrs::ITALIC;
    }
    if a.underline() != 0 {
        attrs |= CellAttrs::UNDERLINE;
    }
    if a.blink() {
        attrs |= CellAttrs::BLINK;
    }
    if a.reverse() {
        attrs |= CellAttrs::REVERSE;
    }
    if a.strike() {
        attrs |= CellAttrs::STRIKE;
    }
    if a.dim() {
        attrs |= CellAttrs::DIM;
    }
    if a.conceal() {
        attrs |= CellAttrs::CONCEAL;
    }
    attrs
}

#[cfg(feature = "backend-libvterm")]
fn color_to_vterm(c: &Color) -> crate::backend::vterm_ffi::VTermColor {
    use crate::backend::vterm_ffi::{VTermColor, VTermColorIndexed, VTermColorRgb};
    match c {
        Color::Default => VTermColor { type_: 0x02 },
        Color::Indexed(i) => VTermColor {
            indexed: VTermColorIndexed {
                type_: 0x01,
                idx: *i,
            },
        },
        Color::Rgb(r, g, b) => VTermColor {
            rgb: VTermColorRgb {
                type_: 0x00,
                red: *r,
                green: *g,
                blue: *b,
            },
        },
    }
}

#[cfg(feature = "backend-libvterm")]
fn attrs_to_vterm(a: &CellAttrs) -> crate::backend::vterm_ffi::VTermScreenCellAttrs {
    use crate::backend::vterm_ffi::VTermScreenCellAttrs;
    let mut bits: u32 = 0;
    if a.contains(CellAttrs::BOLD) {
        bits |= 1 << 0;
    }
    if a.contains(CellAttrs::UNDERLINE) {
        bits |= 1 << 1;
    }
    if a.contains(CellAttrs::ITALIC) {
        bits |= 1 << 3;
    }
    if a.contains(CellAttrs::BLINK) {
        bits |= 1 << 4;
    }
    if a.contains(CellAttrs::REVERSE) {
        bits |= 1 << 5;
    }
    if a.contains(CellAttrs::STRIKE) {
        bits |= 1 << 7;
    }
    VTermScreenCellAttrs::from_bits(bits)
}

pub struct RingScrollback {
    buffer: Vec<Option<ScrollbackLine>>,
    head: usize,
    tail: usize,
    len: usize,
    capacity: usize,
}

impl RingScrollback {
    pub fn new(capacity: usize) -> Self {
        let mut buffer = Vec::with_capacity(capacity);
        buffer.resize_with(capacity, || None);
        Self {
            buffer,
            head: 0,
            tail: 0,
            len: 0,
            capacity,
        }
    }

    pub fn push(&mut self, line: ScrollbackLine) {
        self.buffer[self.head] = Some(line);
        self.head = (self.head + 1) % self.capacity;

        if self.len < self.capacity {
            self.len += 1;
        } else {
            self.tail = (self.tail + 1) % self.capacity;
        }
    }

    pub fn pop(&mut self) -> Option<ScrollbackLine> {
        if self.len == 0 {
            return None;
        }

        self.head = (self.head + self.capacity - 1) % self.capacity;
        self.len -= 1;
        self.buffer[self.head].take()
    }

    pub fn get(&self, index: usize) -> Option<&ScrollbackLine> {
        if index >= self.len {
            return None;
        }

        let actual_index = (self.head + self.capacity - 1 - index) % self.capacity;
        self.buffer[actual_index].as_ref()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get_oldest_range(&self, start: usize, count: usize) -> Vec<ScrollbackLine> {
        if start >= self.len {
            return Vec::new();
        }
        let end = (start + count).min(self.len);
        let mut result = Vec::with_capacity(end - start);
        for idx in start..end {
            let internal_idx = (self.tail + idx) % self.capacity;
            if let Some(line) = self.buffer[internal_idx].as_ref() {
                result.push(line.clone());
            }
        }
        result
    }

    pub fn clear(&mut self) {
        for item in &mut self.buffer {
            *item = None;
        }
        self.head = 0;
        self.tail = 0;
        self.len = 0;
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Truncate or pad all existing scrollback lines to `new_cols` columns.
    ///
    /// This is not full reflow, but it prevents rendering artifacts after a
    /// terminal resize by ensuring every line has exactly `new_cols` cells.
    pub fn resize_columns(&mut self, new_cols: u16) {
        let new_cols = new_cols as usize;
        for slot in &mut self.buffer {
            if let Some(line) = slot.as_mut() {
                let current = line.cells.len();
                if current > new_cols {
                    line.cells.truncate(new_cols);
                } else if current < new_cols {
                    line.cells
                        .resize_with(new_cols, || Cell::new(' '));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ring_buffer_push_pop() {
        let mut rb = RingScrollback::new(3);

        let line1 = ScrollbackLine::new(10);
        let line2 = ScrollbackLine::new(10);
        let line3 = ScrollbackLine::new(10);

        rb.push(line1);
        assert_eq!(rb.len(), 1);

        rb.push(line2);
        assert_eq!(rb.len(), 2);

        rb.push(line3);
        assert_eq!(rb.len(), 3);

        let _ = rb.pop();
        assert_eq!(rb.len(), 2);
    }

    #[test]
    fn test_ring_buffer_overflow() {
        let mut rb = RingScrollback::new(2);

        rb.push(ScrollbackLine::new(10));
        rb.push(ScrollbackLine::new(10));
        rb.push(ScrollbackLine::new(10));

        assert_eq!(rb.len(), 2);
    }

    #[test]
    fn test_ring_buffer_get() {
        let mut rb = RingScrollback::new(10);

        for i in 0..5 {
            let mut line = ScrollbackLine::new(10);
            line.cells[0].chars[0] = char::from_digit(i as u32, 10).unwrap();
            rb.push(line);
        }

        assert_eq!(rb.get(0).unwrap().cells[0].chars[0], '4');
        assert_eq!(rb.get(1).unwrap().cells[0].chars[0], '3');
        assert_eq!(rb.get(4).unwrap().cells[0].chars[0], '0');
    }

    #[test]
    fn test_resize_columns_truncate() {
        let mut rb = RingScrollback::new(5);
        rb.push(ScrollbackLine::new(10));
        rb.push(ScrollbackLine::new(10));
        rb.resize_columns(6);
        assert_eq!(rb.get(0).unwrap().cells.len(), 6);
        assert_eq!(rb.get(1).unwrap().cells.len(), 6);
    }

    #[test]
    fn test_resize_columns_pad() {
        let mut rb = RingScrollback::new(5);
        rb.push(ScrollbackLine::new(4));
        rb.resize_columns(8);
        assert_eq!(rb.get(0).unwrap().cells.len(), 8);
        assert_eq!(rb.get(0).unwrap().cells[7].chars[0], ' ');
    }

    #[test]
    fn test_resize_columns_noop_same_width() {
        let mut rb = RingScrollback::new(5);
        rb.push(ScrollbackLine::new(10));
        rb.resize_columns(10);
        assert_eq!(rb.get(0).unwrap().cells.len(), 10);
    }

    #[test]
    fn test_get_oldest_range_ordering() {
        let mut rb = RingScrollback::new(5);
        for i in 0..5 {
            let mut line = ScrollbackLine::new(1);
            line.cells[0].chars[0] = char::from_digit(i as u32, 10).unwrap();
            rb.push(line);
        }

        let slice = rb.get_oldest_range(1, 3);
        let chars: Vec<char> = slice.iter().map(|l| l.cells[0].chars[0]).collect();
        assert_eq!(chars, vec!['1', '2', '3']);
    }
}
