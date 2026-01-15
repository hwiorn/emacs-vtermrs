use anyhow::Result;
use parking_lot::RwLock;
use super::{VtBackend, Cell, CursorPos, DamageRegion};

#[cfg(feature = "backend-libvterm")]
use super::vterm_ffi as vterm;

pub struct LibvtermBackend {
    #[cfg(feature = "backend-libvterm")]
    vt: RwLock<*mut vterm::VTerm>, // Raw pointer to VTerm
}

// VTerm pointer is Send/Sync if we protect it with RwLock
unsafe impl Send for LibvtermBackend {}
unsafe impl Sync for LibvtermBackend {}

impl VtBackend for LibvtermBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        #[cfg(feature = "backend-libvterm")]
        unsafe {
            let vt = vterm::vterm_new(rows as i32, cols as i32);
            vterm::vterm_set_utf8(vt, 1);
            
            Ok(Self {
                vt: RwLock::new(vt),
            })
        }
        #[cfg(not(feature = "backend-libvterm"))]
        unreachable!()
    }

    fn process_input(&mut self, data: &[u8]) -> Result<()> {
        #[cfg(feature = "backend-libvterm")]
        {
            let vt = *self.vt.write();
            unsafe {
                vterm::vterm_input_write(vt, data.as_ptr() as *const _, data.len());
            }
        }
        Ok(())
    }

    fn get_cell(&self, row: u16, col: u16) -> Cell {
        // TODO: Implement cell conversion
        Cell {
            char: ' ',
            width: 1,
            fg: crate::backend::Color::Default,
            bg: crate::backend::Color::Default,
            attrs: crate::backend::CellAttrs::empty(),
        }
    }
    
    // ... other methods ...
    fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        #[cfg(feature = "backend-libvterm")]
        {
            let vt = *self.vt.write();
            unsafe {
                vterm::vterm_set_size(vt, rows as i32, cols as i32);
            }
        }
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

impl Drop for LibvtermBackend {
    fn drop(&mut self) {
        #[cfg(feature = "backend-libvterm")]
        unsafe {
            let vt = *self.vt.get_mut();
            vterm::vterm_free(vt);
        }
    }
}
