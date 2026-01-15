use emacs::{Env, IntoLisp, Result, Value};
use rayon::prelude::*;
use crate::backend::{VtBackend, CellAttrs, Color, Cell, DamageRegion};

#[derive(Clone)]
struct TextSpan {
    text: String,
    fg: Color,
    bg: Color,
    attrs: CellAttrs,
}

#[derive(Clone)]
struct RenderedRow {
    spans: Vec<TextSpan>,
}

impl RenderedRow {
    fn new() -> Self {
        Self { spans: Vec::with_capacity(16) }
    }
}

pub struct RenderBuffer {
    rows: Vec<RenderedRow>,
    capacity: usize,
}

impl RenderBuffer {
    pub fn new() -> Self {
        Self {
            rows: Vec::with_capacity(64),
            capacity: 4096,
        }
    }

    pub fn render_damage(
        &mut self,
        backend: &dyn VtBackend,
        damage: &DamageRegion,
    ) {
        if !damage.is_full_redraw {
            return;
        }

        let start = damage.start_row as usize;
        let end = damage.end_row as usize;
        let cols = backend.get_cols();

        self.rows.clear();
        
        let row_indices: Vec<u16> = (start..end).map(|r| r as u16).collect();
        
        let rendered_rows: Vec<RenderedRow> = row_indices
            .par_iter()
            .map(|&row| {
                render_single_row(backend, row, cols)
            })
            .collect();

        self.rows = rendered_rows;
    }

    pub fn render_full(
        &mut self,
        backend: &dyn VtBackend,
    ) {
        let rows = backend.get_rows();
        let cols = backend.get_cols();

        self.rows.clear();
        
        let row_indices: Vec<u16> = (0..rows).collect();
        
        let rendered_rows: Vec<RenderedRow> = row_indices
            .par_iter()
            .map(|&row| {
                render_single_row(backend, row, cols)
            })
            .collect();

        self.rows = rendered_rows;
    }

    pub fn flush_to_emacs(&self, env: &Env) -> Result<()> {
        if self.rows.is_empty() {
            return Ok(());
        }

        env.call("erase-buffer", [])?;

        for row in &self.rows {
            for span in &row.spans {
                if span.text.is_empty() {
                    continue;
                }

                let text_val = span.text.clone().into_lisp(env)?;
                
                let has_props = span.fg != Color::Default 
                    || span.bg != Color::Default 
                    || !span.attrs.is_empty();

                if has_props {
                    let start = env.call("point", [])?;
                    env.call("insert", [text_val])?;
                    let end = env.call("point", [])?;
                    
                    apply_text_properties(env, start, end, &span.fg, &span.bg, &span.attrs)?;
                } else {
                    env.call("insert", [text_val])?;
                }
            }
            
            let newline = "\n".into_lisp(env)?;
            env.call("insert", [newline])?;
        }

        Ok(())
    }

    pub fn flush_damage_to_emacs(
        &self,
        env: &Env,
        damage: &DamageRegion,
    ) -> Result<()> {
        if self.rows.is_empty() || !damage.is_full_redraw {
            return Ok(());
        }

        let start_line = (damage.start_row as i64) + 1;
        env.call("goto-line", [start_line.into_lisp(env)?])?;
        
        let lines_to_delete = (damage.end_row - damage.start_row) as i64;
        if lines_to_delete > 0 {
            let start_pos = env.call("point", [])?;
            env.call("forward-line", [lines_to_delete.into_lisp(env)?])?;
            let end_pos = env.call("point", [])?;
            env.call("delete-region", [start_pos, end_pos])?;
        }

        for row in &self.rows {
            for span in &row.spans {
                if span.text.is_empty() {
                    continue;
                }

                let text_val = span.text.clone().into_lisp(env)?;
                
                let has_props = span.fg != Color::Default 
                    || span.bg != Color::Default 
                    || !span.attrs.is_empty();

                if has_props {
                    let start = env.call("point", [])?;
                    env.call("insert", [text_val])?;
                    let end = env.call("point", [])?;
                    
                    apply_text_properties(env, start, end, &span.fg, &span.bg, &span.attrs)?;
                } else {
                    env.call("insert", [text_val])?;
                }
            }
            
            let newline = "\n".into_lisp(env)?;
            env.call("insert", [newline])?;
        }

        Ok(())
    }
}

fn render_single_row(backend: &dyn VtBackend, row: u16, cols: u16) -> RenderedRow {
    let mut rendered = RenderedRow::new();
    let mut current_span = TextSpan {
        text: String::with_capacity(cols as usize),
        fg: Color::Default,
        bg: Color::Default,
        attrs: CellAttrs::empty(),
    };

    let mut col = 0u16;
    while col < cols {
        let cell = backend.get_cell(row, col);
        
        let attrs_changed = cell.fg != current_span.fg 
            || cell.bg != current_span.bg 
            || cell.attrs != current_span.attrs;

        if attrs_changed && !current_span.text.is_empty() {
            rendered.spans.push(current_span);
            current_span = TextSpan {
                text: String::with_capacity((cols - col) as usize),
                fg: cell.fg.clone(),
                bg: cell.bg.clone(),
                attrs: cell.attrs,
            };
        } else if current_span.text.is_empty() {
            current_span.fg = cell.fg.clone();
            current_span.bg = cell.bg.clone();
            current_span.attrs = cell.attrs;
        }

        if cell.char == '\0' || (backend.is_eol(row, col) && cell.char == ' ') {
            break;
        }

        current_span.text.push(cell.char);
        col += cell.width as u16;
    }

    if !current_span.text.is_empty() {
        rendered.spans.push(current_span);
    }

    rendered
}

fn apply_text_properties(
    env: &Env,
    start: Value,
    end: Value,
    fg: &Color,
    bg: &Color,
    attrs: &CellAttrs,
) -> Result<()> {
    let mut props: Vec<Value> = Vec::with_capacity(16);

    if let Some(fg_str) = color_to_string(fg) {
        props.push(env.intern(":foreground")?);
        props.push(fg_str.into_lisp(env)?);
    }

    if let Some(bg_str) = color_to_string(bg) {
        props.push(env.intern(":background")?);
        props.push(bg_str.into_lisp(env)?);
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

    if !props.is_empty() {
        let face_props = env.call("list", &props)?;
        env.call("put-text-property", [
            start,
            end,
            env.intern("font-lock-face")?,
            face_props,
        ])?;
    }

    Ok(())
}

fn color_to_string(color: &Color) -> Option<String> {
    match color {
        Color::Default => None,
        Color::Indexed(idx) => {
            Some(format!("color-{}", idx))
        }
        Color::Rgb(r, g, b) => {
            Some(format!("#{:02X}{:02X}{:02X}", r, g, b))
        }
    }
}

pub struct BatchRenderer {
    buffer: RenderBuffer,
}

impl BatchRenderer {
    pub fn new() -> Self {
        Self {
            buffer: RenderBuffer::new(),
        }
    }

    pub fn render_and_flush(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        damage: &DamageRegion,
    ) -> Result<()> {
        if damage.is_full_redraw && damage.start_row == 0 && damage.end_row == backend.get_rows() {
            self.buffer.render_full(backend);
            self.buffer.flush_to_emacs(env)?;
        } else if damage.is_full_redraw {
            self.buffer.render_damage(backend, damage);
            self.buffer.flush_damage_to_emacs(env, damage)?;
        }
        Ok(())
    }
}
