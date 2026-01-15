pub mod termwiz;
pub mod libvterm;
pub mod ghostty;
mod vterm_ffi;

use anyhow::Result;
use bitflags::bitflags;

/// Common interface for all VT backends (libvterm, termwiz, ghostty)
/// This trait abstracts the parsing and state management of the terminal.
pub trait VtBackend: Send + Sync {
    /// Create a new backend instance with the given dimensions
    fn new(rows: u16, cols: u16) -> Result<Self> where Self: Sized;

    /// Process input bytes from the PTY (Parsing)
    /// This updates the internal state of the terminal.
    fn process_input(&mut self, data: &[u8]) -> Result<()>;

    /// Get the cell at the specified position
    /// Used by the renderer to draw the terminal to Emacs buffer.
    fn get_cell(&self, row: u16, col: u16) -> Cell;

    /// Resize the terminal
    fn resize(&mut self, rows: u16, cols: u16) -> Result<()>;

    /// Get the current cursor position
    fn get_cursor(&self) -> CursorPos;

    /// Check if the line ends at the given column (optimization for rendering)
    fn is_eol(&self, row: u16, col: u16) -> bool;

    /// Get the title of the terminal
    fn get_title(&self) -> Option<String>;

    /// Get the current working directory (if supported via OSC 7)
    fn get_directory(&self) -> Option<String>;

    /// Get the damaged region since the last clear_damage call
    fn get_damage(&mut self) -> DamageRegion;

    /// Clear the damage tracking
    fn clear_damage(&mut self);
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
