#![allow(dead_code)]

pub mod alacritty;
pub mod ghostty;
pub mod libvterm;
pub mod vterm_ffi;
pub mod wezterm;

use anyhow::Result;
use bitflags::bitflags;

pub trait VtBackend: Send + Sync {
    fn new(rows: u16, cols: u16) -> Result<Self>
    where
        Self: Sized;

    fn process_input(&mut self, data: &[u8]) -> Result<()>;

    fn get_screen_cell(&self, row: u16, col: u16) -> Cell;

    fn get_screen_line(&self, row: u16) -> Vec<Cell> {
        (0..self.get_cols())
            .map(|col| self.get_screen_cell(row, col))
            .collect()
    }

    fn get_screen_rows_batch(&self, start_row: u16, end_row: u16) -> Vec<Vec<Cell>> {
        (start_row..end_row)
            .map(|row| self.get_screen_line(row))
            .collect()
    }

    #[deprecated(note = "Use get_screen_cell instead. This method will be removed.")]
    fn get_cell(&self, row: i32, col: u16) -> Cell {
        if row >= 0 {
            self.get_screen_cell(row as u16, col)
        } else {
            Cell {
                char: ' ',
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
            }
        }
    }

    #[deprecated(note = "Use get_screen_rows_batch instead. This method will be removed.")]
    fn get_rows_batch(&self, start_row: i32, end_row: i32) -> Vec<Vec<Cell>> {
        let cols = self.get_cols();
        (start_row..end_row)
            .map(|row| {
                if row >= 0 {
                    self.get_screen_line(row as u16)
                } else {
                    vec![
                        Cell {
                            char: ' ',
                            width: 1,
                            fg: Color::Default,
                            bg: Color::Default,
                            attrs: CellAttrs::empty(),
                        };
                        cols as usize
                    ]
                }
            })
            .collect()
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()>;
    fn get_cursor(&self) -> CursorPos;
    fn is_screen_eol(&self, row: u16, col: u16) -> bool;

    #[deprecated(note = "Use is_screen_eol instead")]
    fn is_eol(&self, row: i32, col: u16) -> bool {
        if row >= 0 {
            self.is_screen_eol(row as u16, col)
        } else {
            true
        }
    }

    fn get_title(&self) -> Option<String>;
    fn get_directory(&self) -> Option<String>;
    fn get_damage(&self) -> DamageRegion;
    fn clear_damage(&mut self);
    fn is_alt_screen(&self) -> bool {
        false
    }

    fn scrollback_len(&self) -> usize {
        0
    }

    fn get_scrollback_line(&self, _index: usize) -> Option<Vec<Cell>> {
        None
    }

    /// Get multiple scrollback lines in a single call (batch API)
    /// Returns lines from start_index to end_index (exclusive)
    /// Index 0 is the newest scrollback line
    fn get_scrollback_lines_batch(&self, start_index: usize, end_index: usize) -> Vec<Vec<Cell>> {
        (start_index..end_index)
            .filter_map(|i| self.get_scrollback_line(i))
            .collect()
    }

    fn keyboard_unichar(&mut self, c: char, modifiers: Modifiers);
    fn keyboard_key(&mut self, key: TermKey, modifiers: Modifiers);
    fn keyboard_start_paste(&mut self);
    fn keyboard_end_paste(&mut self);
    fn keyboard_string(&mut self, s: &str) {
        for c in s.chars() {
            self.keyboard_unichar(c, Modifiers::empty());
        }
    }

    fn output_read(&mut self, buf: &mut [u8]) -> usize;

    fn get_rows(&self) -> u16;
    fn get_cols(&self) -> u16;

    fn snapshot_screen(&self) -> ScreenSnapshot {
        let rows = self.get_rows();
        let cols = self.get_cols();
        let cursor = self.get_cursor();

        let cells: Vec<Vec<Cell>> = (0..rows).map(|row| self.get_screen_line(row)).collect();

        ScreenSnapshot {
            cells,
            rows,
            cols,
            cursor,
        }
    }

    fn snapshot_damage(&self, damage: &DamageRegion) -> ScreenSnapshot {
        let rows = self.get_rows();
        let cols = self.get_cols();
        let cursor = self.get_cursor();

        let start = damage.start_row;
        let end = damage.end_row.min(rows);

        let cells: Vec<Vec<Cell>> = (start..end).map(|row| self.get_screen_line(row)).collect();

        ScreenSnapshot {
            cells,
            rows: end - start,
            cols,
            cursor,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorPos {
    pub row: u16,
    pub col: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub char: char,
    pub width: u8,
    pub fg: Color,
    pub bg: Color,
    pub attrs: CellAttrs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Color {
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct CellAttrs: u8 {
        const BOLD      = 0b00000001;
        const ITALIC    = 0b00000010;
        const UNDERLINE = 0b00000100;
        const BLINK     = 0b00001000;
        const REVERSE   = 0b00010000;
        const STRIKE    = 0b00100000;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DamageRegion {
    pub start_row: u16,
    pub end_row: u16,
    pub is_full_redraw: bool,
}

impl Default for DamageRegion {
    fn default() -> Self {
        Self {
            start_row: 0,
            end_row: 0,
            is_full_redraw: false,
        }
    }
}

pub struct ScreenSnapshot {
    pub cells: Vec<Vec<Cell>>,
    pub rows: u16,
    pub cols: u16,
    pub cursor: CursorPos,
}

impl ScreenSnapshot {
    pub fn get_cell(&self, row: i32, col: u16) -> &Cell {
        static EMPTY_CELL: Cell = Cell {
            char: ' ',
            width: 1,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
        };

        if row < 0 {
            return &EMPTY_CELL;
        }

        self.cells
            .get(row as usize)
            .and_then(|r| r.get(col as usize))
            .unwrap_or(&EMPTY_CELL)
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct Modifiers: u8 {
        const SHIFT = 0b001;
        const ALT   = 0b010;
        const CTRL  = 0b100;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermKey {
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Function(u8),
    Keypad(u8),
    KeypadPlus,
    KeypadMinus,
    KeypadMult,
    KeypadDivide,
    KeypadEqual,
    KeypadPeriod,
    KeypadComma,
    KeypadEnter,
}
