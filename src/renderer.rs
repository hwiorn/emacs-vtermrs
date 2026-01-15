use crate::backend::{CellAttrs, Color, CursorPos, DamageRegion, VtBackend};
use emacs::{Env, IntoLisp, Result, Value};

pub struct BatchRenderer {
    last_cursor: CursorPos,
    linenum: i64,
    sb_current: i64,
    sb_pending: i64,
    initialized: bool,
    alt_screen: bool,
    saved_sb_current: i64,
}

impl BatchRenderer {
    pub fn new() -> Self {
        Self {
            last_cursor: CursorPos { row: 0, col: 0 },
            linenum: 0,
            sb_current: 0,
            sb_pending: 0,
            initialized: false,
            alt_screen: false,
            saved_sb_current: 0,
        }
    }

    pub fn add_scrollback_pending(&mut self, count: i64) {
        self.sb_pending += count;
    }

    pub fn handle_resize(&mut self, new_height: i64) {
        if self.initialized {
            self.linenum = self.sb_current + new_height;
        }
    }

    pub fn set_alt_screen(&mut self, active: bool, height: i64) -> bool {
        let changed = active != self.alt_screen;
        if active && !self.alt_screen {
            self.saved_sb_current = self.sb_current;
            self.sb_current = 0;
            self.sb_pending = 0;
            self.linenum = height;
        } else if !active && self.alt_screen {
            self.sb_current = self.saved_sb_current;
            self.linenum = self.sb_current + height;
        }
        self.alt_screen = active;
        changed
    }

    pub fn is_alt_screen(&self) -> bool {
        self.alt_screen
    }

    fn row_to_linenr(&self, row: i32) -> i64 {
        row as i64 + self.sb_current + 1
    }

    pub fn render_and_flush(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        damage: &DamageRegion,
    ) -> Result<()> {
        let height = backend.get_rows() as i64;
        let cols = backend.get_cols();
        let cursor = backend.get_cursor();

        if !self.initialized {
            self.linenum = height;
            self.sb_current = 0;
            env.call("erase-buffer", [])?;
            env.call("remove-overlays", [])?;
            self.refresh_lines(env, backend, 0, height as i32, cols)?;
            self.initialized = true;
        }

        self.refresh_scrollback(env, backend, height, cols)?;
        self.refresh_screen(env, backend, damage, height, cols)?;
        self.adjust_cursor(env, cursor)?;
        self.last_cursor = cursor;

        Ok(())
    }

    fn refresh_scrollback(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        height: i64,
        cols: u16,
    ) -> Result<()> {
        if self.sb_pending > 0 {
            let insert_linenr = self.sb_current + 1;
            self.goto_line(env, insert_linenr)?;

            for i in 0..self.sb_pending {
                let sb_index = (self.sb_pending - 1 - i) as i32;
                let row = -(sb_index + 1);
                self.render_line(env, backend, row, cols)?;
                env.call("insert", ["\n".into_lisp(env)?])?;
            }

            self.sb_current += self.sb_pending;
            self.linenum += self.sb_pending;
            self.sb_pending = 0;

            let max_linenum = self.sb_current + height;
            let del_cnt = self.linenum - max_linenum;
            if del_cnt > 0 {
                let del_linenr = max_linenum + 1;
                self.goto_line(env, del_linenr)?;
                self.delete_lines(env, del_cnt)?;
                self.linenum = max_linenum;
            }
        }
        Ok(())
    }

    fn refresh_screen(
        &mut self,
        env: &Env,
        backend: &dyn VtBackend,
        damage: &DamageRegion,
        height: i64,
        cols: u16,
    ) -> Result<()> {
        let start_row = (damage.start_row as i64).min(height) as i32;
        let end_row = (damage.end_row as i64).min(height) as i32;

        if end_row <= start_row {
            return Ok(());
        }

        if self.alt_screen && damage.is_full_redraw {
            return self.refresh_screen_text_property(env, backend, height as i32, cols);
        }

        self.delete_overlays_in_region(env, start_row, end_row)?;

        let linenr = self.row_to_linenr(start_row);
        self.goto_line(env, linenr)?;

        let lines_to_delete = (end_row - start_row) as i64;
        self.delete_lines(env, lines_to_delete)?;

        self.refresh_lines(env, backend, start_row, end_row, cols)?;

        Ok(())
    }

    fn refresh_screen_text_property(
        &self,
        env: &Env,
        backend: &dyn VtBackend,
        rows: i32,
        cols: u16,
    ) -> Result<()> {
        let mut text = String::with_capacity((rows as usize) * (cols as usize + 1));
        let mut spans: Vec<(usize, usize, Color, Color, CellAttrs)> = Vec::new();

        let mut pos = 0usize;
        for row in 0..rows {
            let mut col = 0u16;
            let mut span_start = pos;
            let mut last_fg = Color::Default;
            let mut last_bg = Color::Default;
            let mut last_attrs = CellAttrs::empty();
            let mut first_cell = true;

            while col < cols {
                let cell = backend.get_cell(row, col);

                if !first_cell
                    && (cell.fg != last_fg || cell.bg != last_bg || cell.attrs != last_attrs)
                {
                    if pos > span_start {
                        spans.push((
                            span_start,
                            pos,
                            last_fg.clone(),
                            last_bg.clone(),
                            last_attrs,
                        ));
                    }
                    span_start = pos;
                }

                last_fg = cell.fg.clone();
                last_bg = cell.bg.clone();
                last_attrs = cell.attrs;
                first_cell = false;

                let ch = if cell.char == '\0' { ' ' } else { cell.char };
                text.push(ch);
                pos += ch.len_utf8();

                col += cell.width.max(1) as u16;
            }

            if pos > span_start {
                spans.push((
                    span_start,
                    pos,
                    last_fg.clone(),
                    last_bg.clone(),
                    last_attrs,
                ));
            }

            if row < rows - 1 {
                text.push('\n');
                pos += 1;
            }
        }

        env.call("erase-buffer", [])?;
        env.call("insert", [text.as_str().into_lisp(env)?])?;

        for (start, end, fg, bg, attrs) in spans {
            let face = self.build_face(env, &fg, &bg, &attrs)?;
            if face.is_not_nil() {
                let start_pos = (start + 1) as i64;
                let end_pos = (end + 1) as i64;
                env.call(
                    "put-text-property",
                    [
                        start_pos.into_lisp(env)?,
                        end_pos.into_lisp(env)?,
                        env.intern("face")?,
                        face,
                    ],
                )?;
            }
        }

        Ok(())
    }

    fn delete_overlays_in_region(&self, env: &Env, start_row: i32, end_row: i32) -> Result<()> {
        let start_linenr = self.row_to_linenr(start_row);
        let end_linenr = self.row_to_linenr(end_row);

        self.goto_line(env, start_linenr)?;
        let start_pos = env.call("point", [])?;

        self.goto_line(env, end_linenr)?;
        let end_pos = env.call("line-end-position", [])?;

        env.call("remove-overlays", [start_pos, end_pos])?;
        Ok(())
    }

    fn refresh_lines(
        &self,
        env: &Env,
        backend: &dyn VtBackend,
        start_row: i32,
        end_row: i32,
        cols: u16,
    ) -> Result<()> {
        let height = backend.get_rows() as i32;

        for row in start_row..end_row {
            self.render_line(env, backend, row, cols)?;

            let is_screen_last_row = row == height - 1;
            if !is_screen_last_row {
                env.call("insert", ["\n".into_lisp(env)?])?;
            }
        }
        Ok(())
    }

    fn goto_line(&self, env: &Env, linenr: i64) -> Result<()> {
        env.call("goto-char", [env.call("point-min", [])?])?;
        if linenr > 1 {
            env.call("forward-line", [(linenr - 1).into_lisp(env)?])?;
        }
        Ok(())
    }

    fn delete_lines(&self, env: &Env, count: i64) -> Result<()> {
        if count <= 0 {
            return Ok(());
        }
        let start = env.call("point", [])?;
        env.call("forward-line", [count.into_lisp(env)?])?;
        let end = env.call("point", [])?;
        env.call("delete-region", [start, end])?;
        Ok(())
    }

    fn adjust_cursor(&self, env: &Env, cursor: CursorPos) -> Result<()> {
        let linenr = self.row_to_linenr(cursor.row as i32);
        self.goto_line(env, linenr)?;

        if cursor.col > 0 {
            let line_end = env.call("line-end-position", [])?;
            let current = env.call("point", [])?;
            let available: i64 = env.call("-", [line_end, current])?.into_rust()?;
            let move_cols = (cursor.col as i64).min(available);
            if move_cols > 0 {
                env.call("forward-char", [move_cols.into_lisp(env)?])?;
            }
        }

        Ok(())
    }

    fn render_line(&self, env: &Env, backend: &dyn VtBackend, row: i32, cols: u16) -> Result<()> {
        let line_start = env.call("point", [])?;
        let mut col = 0u16;
        let mut last_cell = backend.get_cell(row, 0);
        let mut span_start_pos: i64 = env.call("point", [])?.into_rust()?;
        let mut buffer = String::with_capacity(cols as usize * 4);

        while col < cols {
            let cell = backend.get_cell(row, col);

            if !self.compare_cells(&cell, &last_cell) && !buffer.is_empty() {
                env.call("insert", [buffer.as_str().into_lisp(env)?])?;
                let current_pos: i64 = env.call("point", [])?.into_rust()?;
                self.create_overlay(env, span_start_pos, current_pos, &last_cell)?;
                span_start_pos = current_pos;
                buffer.clear();
            }

            last_cell = cell.clone();

            if cell.char == '\0' {
                if self.is_eol(backend, row, col, cols) {
                    break;
                }
                buffer.push(' ');
            } else {
                buffer.push(cell.char);
            }

            col += cell.width.max(1) as u16;
        }

        if !buffer.is_empty() {
            env.call("insert", [buffer.as_str().into_lisp(env)?])?;
            let current_pos: i64 = env.call("point", [])?.into_rust()?;
            self.create_overlay(env, span_start_pos, current_pos, &last_cell)?;
        }

        Ok(())
    }

    fn create_overlay(
        &self,
        env: &Env,
        start: i64,
        end: i64,
        cell: &crate::backend::Cell,
    ) -> Result<()> {
        let face = self.build_face(env, &cell.fg, &cell.bg, &cell.attrs)?;
        if face.is_not_nil() {
            let overlay = env.call("make-overlay", [start.into_lisp(env)?, end.into_lisp(env)?])?;
            env.call("overlay-put", [overlay, env.intern("face")?, face])?;
        }
        Ok(())
    }

    fn is_eol(&self, backend: &dyn VtBackend, row: i32, start_col: u16, cols: u16) -> bool {
        let mut col = start_col;
        while col < cols {
            let cell = backend.get_cell(row, col);
            if cell.char != '\0' {
                return false;
            }
            col += cell.width.max(1) as u16;
        }
        true
    }

    fn compare_cells(&self, a: &crate::backend::Cell, b: &crate::backend::Cell) -> bool {
        a.fg == b.fg && a.bg == b.bg && a.attrs == b.attrs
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
}
