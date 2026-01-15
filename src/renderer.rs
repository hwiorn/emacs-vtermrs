use emacs::{Env, IntoLisp, Result, Value};
use crate::backend::{VtBackend, CellAttrs, Color, DamageRegion, CursorPos};

pub struct BatchRenderer {
    last_cursor: CursorPos,
    initialized: bool,
}

impl BatchRenderer {
    pub fn new() -> Self {
        Self {
            last_cursor: CursorPos { row: 0, col: 0 },
            initialized: false,
        }
    }

    pub fn render_and_flush(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        damage: &DamageRegion,
    ) -> Result<()> {
        if !damage.is_full_redraw {
            return Ok(());
        }

        let rows = backend.get_rows();
        let cols = backend.get_cols();
        let cursor = backend.get_cursor();
        
        let start_row = damage.start_row.min(rows);
        let end_row = damage.end_row.min(rows);
        
        if end_row <= start_row {
            return Ok(());
        }

        let start_line = (start_row as i64) + 1;
        let lines_to_delete = (end_row - start_row) as i64;
        
        env.call("vterm--goto-line", [start_line.into_lisp(env)?])?;
        let start_pos = env.call("point", [])?;
        
        if lines_to_delete > 0 {
            env.call("forward-line", [lines_to_delete.into_lisp(env)?])?;
        }
        let end_pos = env.call("point", [])?;
        
        env.call("remove-overlays", [start_pos, end_pos])?;
        env.call("delete-region", [start_pos, end_pos])?;
        env.call("goto-char", [start_pos])?;

        for row in start_row..end_row {
            self.render_line_with_overlays(env, backend, row, cols)?;
            
            if row < end_row - 1 || end_row < rows {
                env.call("insert", ["\n".into_lisp(env)?])?;
            }
        }

        self.move_cursor(env, cursor)?;
        self.last_cursor = cursor;
        self.initialized = true;
        
        Ok(())
    }

    fn render_line_with_overlays(
        &self,
        env: &Env,
        backend: &dyn VtBackend,
        row: u16,
        cols: u16,
    ) -> Result<()> {
        let mut col = 0u16;
        let mut text_buf = String::with_capacity(cols as usize);
        let mut spans: Vec<(usize, usize, Color, Color, CellAttrs)> = Vec::new();
        
        let mut span_start = 0usize;
        let mut last_fg = Color::Default;
        let mut last_bg = Color::Default;
        let mut last_attrs = CellAttrs::empty();
        let mut first_cell = true;
        
        while col < cols {
            let cell = backend.get_cell(row, col);
            
            let attrs_changed = !first_cell && (
                cell.fg != last_fg 
                || cell.bg != last_bg 
                || cell.attrs != last_attrs
            );

            if attrs_changed {
                let span_end = text_buf.len();
                if span_end > span_start {
                    spans.push((span_start, span_end, last_fg.clone(), last_bg.clone(), last_attrs));
                }
                span_start = span_end;
            }
            
            last_fg = cell.fg.clone();
            last_bg = cell.bg.clone();
            last_attrs = cell.attrs;
            first_cell = false;
            
            if cell.char == '\0' {
                if self.is_eol(backend, row, col, cols) {
                    break;
                }
                text_buf.push(' ');
            } else {
                text_buf.push(cell.char);
            }
            
            col += cell.width.max(1) as u16;
        }

        let span_end = text_buf.len();
        if span_end > span_start {
            spans.push((span_start, span_end, last_fg, last_bg, last_attrs));
        }

        let line_start = env.call("point", [])?;
        env.call("insert", [text_buf.into_lisp(env)?])?;
        
        for (start, end, fg, bg, attrs) in spans {
            let has_props = fg != Color::Default 
                || bg != Color::Default 
                || !attrs.is_empty();
            
            if !has_props {
                continue;
            }

            let ov_start = env.call("+", [line_start, (start as i64).into_lisp(env)?])?;
            let ov_end = env.call("+", [line_start, (end as i64).into_lisp(env)?])?;
            
            let overlay = env.call("make-overlay", [ov_start, ov_end])?;
            
            let face = self.build_face(env, &fg, &bg, &attrs)?;
            if face.is_not_nil() {
                env.call("overlay-put", [overlay, env.intern("face")?, face])?;
            }
        }

        Ok(())
    }

    fn is_eol(&self, backend: &dyn VtBackend, row: u16, start_col: u16, cols: u16) -> bool {
        for col in start_col..cols {
            let cell = backend.get_cell(row, col);
            if cell.char != '\0' {
                return false;
            }
        }
        true
    }

    fn build_face<'a>(
        &self,
        env: &'a Env,
        fg: &Color,
        bg: &Color,
        attrs: &CellAttrs,
    ) -> Result<Value<'a>> {
        let mut props: Vec<Value> = Vec::with_capacity(16);

        if let Some(fg_val) = self.color_to_value(env, fg)? {
            props.push(env.intern(":foreground")?);
            props.push(fg_val);
        }

        if let Some(bg_val) = self.color_to_value(env, bg)? {
            props.push(env.intern(":background")?);
            props.push(bg_val);
        }

        if attrs.contains(CellAttrs::BOLD) {
            props.push(env.intern(":weight")?);
            props.push(env.intern("bold")?);
        }

        if attrs.contains(CellAttrs::ITALIC) {
            props.push(env.intern(":slant")?);
            props.push(env.intern("italic")?);
        }

        if attrs.contains(CellAttrs::UNDERLINE) {
            props.push(env.intern(":underline")?);
            props.push(env.intern("t")?);
        }

        if attrs.contains(CellAttrs::STRIKE) {
            props.push(env.intern(":strike-through")?);
            props.push(env.intern("t")?);
        }

        if attrs.contains(CellAttrs::REVERSE) {
            props.push(env.intern(":inverse-video")?);
            props.push(env.intern("t")?);
        }

        if props.is_empty() {
            return env.intern("nil");
        }

        env.call("list", &props)
    }

    fn color_to_value<'a>(&self, env: &'a Env, color: &Color) -> Result<Option<Value<'a>>> {
        match color {
            Color::Default => Ok(None),
            Color::Indexed(idx) => {
                let args = env.call("list", &[])?;
                let result = env.call("vterm--get-color", [(*idx as i64).into_lisp(env)?, args])?;
                if result.is_not_nil() {
                    Ok(Some(result))
                } else {
                    Ok(None)
                }
            }
            Color::Rgb(r, g, b) => {
                let color_str = format!("#{:02X}{:02X}{:02X}", r, g, b);
                Ok(Some(color_str.into_lisp(env)?))
            }
        }
    }

    fn move_cursor(&self, env: &Env, cursor: CursorPos) -> Result<()> {
        let line = (cursor.row as i64) + 1;
        let col = cursor.col as i64;
        
        env.call("vterm--goto-line", [line.into_lisp(env)?])?;
        
        if col > 0 {
            env.call("forward-char", [col.into_lisp(env)?])?;
        }
        
        Ok(())
    }
}
