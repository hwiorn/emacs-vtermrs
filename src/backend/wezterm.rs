use super::{Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, VtBackend};
use anyhow::Result;

pub struct WeztermBackend {
    rows: u16,
    cols: u16,
}

impl WeztermBackend {
    pub fn set_event_sender(&mut self, _tx: crate::event::EventSender) {}
    pub fn is_invalidated(&self) -> bool {
        false
    }
    pub fn clear_invalidated(&mut self) {}
    pub fn set_default_colors(&mut self, _fg: (u8, u8, u8), _bg: (u8, u8, u8)) {}
}

impl VtBackend for WeztermBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        Ok(Self { rows, cols })
    }

    fn process_input(&mut self, _data: &[u8]) -> Result<()> {
        Ok(())
    }

    fn get_cell(&self, _row: i32, _col: u16) -> Cell {
        Cell {
            char: ' ',
            width: 1,
            fg: Color::Default,
            bg: Color::Default,
            attrs: CellAttrs::empty(),
        }
    }

    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        self.rows = rows;
        self.cols = cols;
        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        CursorPos { row: 0, col: 0 }
    }

    fn is_eol(&self, _row: i32, _col: u16) -> bool {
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

unsafe impl Send for WeztermBackend {}
unsafe impl Sync for WeztermBackend {}
