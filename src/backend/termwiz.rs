use super::{Cell, CursorPos, DamageRegion, Modifiers, TermKey, VtBackend};
use anyhow::Result;

#[cfg(feature = "backend-termwiz")]
use parking_lot::{Mutex, RwLock};

#[cfg(feature = "backend-termwiz")]
use termwiz::escape::parser::Parser;
#[cfg(feature = "backend-termwiz")]
use termwiz::surface::Surface;

pub struct TermwizBackend {
    #[cfg(feature = "backend-termwiz")]
    surface: RwLock<Surface>,
    #[cfg(feature = "backend-termwiz")]
    parser: Mutex<Parser>,
    rows: u16,
    cols: u16,
}

impl VtBackend for TermwizBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        Ok(Self {
            #[cfg(feature = "backend-termwiz")]
            surface: RwLock::new(Surface::new(rows as usize, cols as usize)),
            #[cfg(feature = "backend-termwiz")]
            parser: Mutex::new(Parser::new()),
            rows,
            cols,
        })
    }

    fn process_input(&mut self, _data: &[u8]) -> Result<()> {
        #[cfg(feature = "backend-termwiz")]
        {
            let mut parser = self.parser.lock();
            let mut _surface = self.surface.write();

            parser.parse(_data, |_action| {});
        }
        Ok(())
    }

    fn get_cell(&self, _row: i32, _col: u16) -> Cell {
        Cell {
            char: ' ',
            width: 1,
            fg: crate::backend::Color::Default,
            bg: crate::backend::Color::Default,
            attrs: crate::backend::CellAttrs::empty(),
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
