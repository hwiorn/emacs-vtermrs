use emacs::{Env, IntoLisp, Result};
use crate::backend::{VtBackend, CellAttrs, Color};

pub struct RenderBuffer {
    text: String,
    properties: Vec<TextProperty>,
}

struct TextProperty {
    start: usize,
    end: usize,
    attrs: CellAttrs,
    fg: Color,
    bg: Color,
}

impl RenderBuffer {
    pub fn new() -> Self {
        Self {
            text: String::with_capacity(4096),
            properties: Vec::with_capacity(128),
        }
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.properties.clear();
    }

    pub fn render_row(&mut self, backend: &dyn VtBackend, row: u16, cols: u16) {
        let mut current_attrs = CellAttrs::empty();
        let mut current_fg = Color::Default;
        let mut current_bg = Color::Default;
        let mut span_start = self.text.len();

        for col in 0..cols {
            let cell = backend.get_cell(row, col);
            
            // Check if attributes changed
            let attrs_changed = cell.attrs != current_attrs || cell.fg != current_fg || cell.bg != current_bg;
            
            if attrs_changed {
                if span_start < self.text.len() {
                    // Push previous span
                    self.properties.push(TextProperty {
                        start: span_start,
                        end: self.text.len(),
                        attrs: current_attrs,
                        fg: current_fg.clone(),
                        bg: current_bg.clone(),
                    });
                }
                span_start = self.text.len();
                current_attrs = cell.attrs;
                current_fg = cell.fg;
                current_bg = cell.bg;
            }

            self.text.push(cell.char);
            
            // Handle wide characters (skip next cells if width > 1)
            // This logic depends on how backend handles wide chars.
            // For now, simple iteration.
        }

        // Push final span
        if span_start < self.text.len() {
            self.properties.push(TextProperty {
                start: span_start,
                end: self.text.len(),
                attrs: current_attrs,
                fg: current_fg,
                bg: current_bg,
            });
        }
        
        // Add newline at end of row
        self.text.push('\n');
    }

    pub fn flush_to_emacs(&self, env: &Env) -> Result<()> {
        if self.text.is_empty() {
            return Ok(());
        }

        let text_val = self.text.clone().into_lisp(env)?;
        
        // We need an elisp helper to apply batch properties
        // For now, just insert text
        env.call("insert", [text_val])?;
        
        // TODO: Apply properties
        // This requires converting TextProperty to Emacs values and calling add-text-properties
        
        Ok(())
    }
}
