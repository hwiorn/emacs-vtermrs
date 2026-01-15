use anyhow::Result;
use parking_lot::{RwLock, Mutex};
use super::{VtBackend, Cell, CursorPos, DamageRegion};

#[cfg(feature = "backend-termwiz")]
use termwiz::surface::Surface;
#[cfg(feature = "backend-termwiz")]
use termwiz::escape::parser::Parser;

pub struct TermwizBackend {
    #[cfg(feature = "backend-termwiz")]
    surface: RwLock<Surface>,
    #[cfg(feature = "backend-termwiz")]
    parser: Mutex<Parser>, // Parser is not Sync, so we use Mutex
}

impl VtBackend for TermwizBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        // TODO: Initialize Surface and Parser
        Ok(Self {
            #[cfg(feature = "backend-termwiz")]
            surface: RwLock::new(Surface::new(rows as usize, cols as usize)),
            #[cfg(feature = "backend-termwiz")]
            parser: Mutex::new(Parser::new()),
        })
    }

    fn process_input(&mut self, data: &[u8]) -> Result<()> {
        #[cfg(feature = "backend-termwiz")]
        {
            let mut parser = self.parser.lock();
            let mut surface = self.surface.write();
            
            parser.parse(data, |_action| {
                // TODO: Convert Action to Change and apply to surface
                // surface.add_change(action);
            });
        }
        Ok(())
    }

    fn get_cell(&self, _row: u16, _col: u16) -> Cell {
        // TODO: Convert termwiz cell to generic Cell (Read Lock)
        // Dummy implementation for now
        Cell {
            char: ' ',
            width: 1,
            fg: crate::backend::Color::Default,
            bg: crate::backend::Color::Default,
            attrs: crate::backend::CellAttrs::empty(),
        }
    }

    fn resize(&mut self, _rows: u16, _cols: u16) -> Result<()> {
        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        CursorPos { row: 0, col: 0 }
    }

    fn is_eol(&self, _row: u16, _col: u16) -> bool {
        false
    }

    fn get_title(&self) -> Option<String> {
        None
    }

    fn get_directory(&self) -> Option<String> {
        None
    }

    fn get_damage(&mut self) -> DamageRegion {
        DamageRegion::default()
    }

    fn clear_damage(&mut self) {
    }
}
