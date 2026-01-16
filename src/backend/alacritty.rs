use super::{Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, VtBackend};
use anyhow::Result;

#[cfg(feature = "backend-alacritty")]
use alacritty_terminal::term::Term;
#[cfg(feature = "backend-alacritty")]
use alacritty_terminal::tty::Pty;
#[cfg(feature = "backend-alacritty")]
use parking_lot::RwLock;

pub struct AlacrittyBackend {
    #[cfg(feature = "backend-alacritty")]
    term: RwLock<Term<()>>,
    rows: u16,
    cols: u16,
}

impl VtBackend for AlacrittyBackend {
    fn new(rows: u16, cols: u16) -> Result<Self> {
        #[cfg(feature = "backend-alacritty")]
        {
            use alacritty_terminal::term::Config;
            let config = Config::default();
            let size = alacritty_terminal::term::SizeInfo::new(
                cols as f32,
                rows as f32,
                1.0,   // cell_width
                1.0,   // cell_height
                0.0,   // padding_x
                0.0,   // padding_y
                false, // dynamic_title
            );
            let term = Term::new(config, &size, ());
            Ok(Self {
                term: RwLock::new(term),
                rows,
                cols,
            })
        }
        #[cfg(not(feature = "backend-alacritty"))]
        {
            Ok(Self { rows, cols })
        }
    }

    fn process_input(&mut self, data: &[u8]) -> Result<()> {
        #[cfg(feature = "backend-alacritty")]
        {
            let mut term = self.term.write();
            for byte in data {
                term.advance(*byte);
            }
        }
        Ok(())
    }

    fn get_cell(&self, row: i32, col: u16) -> Cell {
        #[cfg(feature = "backend-alacritty")]
        {
            use alacritty_terminal::index::{Column, Line};
            use unicode_width::UnicodeWidthChar;

            let term = self.term.read();
            let grid = term.grid();

            // Convert to alacritty's coordinate system
            let line = Line(row);
            let column = Column(col as usize);

            if let Some(cell) = grid.get(line).and_then(|row| row.get(column)) {
                let c = cell.c;
                let fg = convert_color(&cell.fg);
                let bg = convert_color(&cell.bg);
                let attrs = convert_attrs(&cell.flags);

                return Cell {
                    char: c,
                    width: c.width().unwrap_or(1) as u8,
                    fg,
                    bg,
                    attrs,
                };
            }
        }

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

        #[cfg(feature = "backend-alacritty")]
        {
            let mut term = self.term.write();
            let size = alacritty_terminal::term::SizeInfo::new(
                cols as f32,
                rows as f32,
                1.0,
                1.0,
                0.0,
                0.0,
                false,
            );
            term.resize(size);
        }

        Ok(())
    }

    fn get_cursor(&self) -> CursorPos {
        #[cfg(feature = "backend-alacritty")]
        {
            let term = self.term.read();
            let cursor = term.cursor();
            return CursorPos {
                row: cursor.point.line.0 as u16,
                col: cursor.point.column.0 as u16,
            };
        }

        #[cfg(not(feature = "backend-alacritty"))]
        CursorPos { row: 0, col: 0 }
    }

    fn is_eol(&self, row: i32, col: u16) -> bool {
        // Alacritty doesn't have explicit EOL markers
        // We can check if all cells after this position are spaces
        false
    }

    fn get_title(&self) -> Option<String> {
        #[cfg(feature = "backend-alacritty")]
        {
            let term = self.term.read();
            return term.title().map(|s| s.to_string());
        }

        #[cfg(not(feature = "backend-alacritty"))]
        None
    }

    fn get_directory(&self) -> Option<String> {
        // Alacritty doesn't track working directory
        None
    }

    fn get_damage(&self) -> DamageRegion {
        // For now, return full screen damage
        // TODO: Track actual damage regions
        DamageRegion {
            start_row: 0,
            end_row: self.rows,
            is_full_redraw: true,
        }
    }

    fn clear_damage(&mut self) {
        // TODO: Implement damage tracking
    }

    fn keyboard_unichar(&mut self, _c: char, _modifiers: Modifiers) {
        // TODO: Implement keyboard input encoding
    }

    fn keyboard_key(&mut self, _key: TermKey, _modifiers: Modifiers) {
        // TODO: Implement keyboard input encoding
    }

    fn keyboard_start_paste(&mut self) {
        // TODO: Implement paste mode
    }

    fn keyboard_end_paste(&mut self) {
        // TODO: Implement paste mode
    }

    fn output_read(&mut self, _buf: &mut [u8]) -> usize {
        // Alacritty doesn't buffer output for us
        // This would need to be handled differently
        0
    }

    fn get_rows(&self) -> u16 {
        self.rows
    }

    fn get_cols(&self) -> u16 {
        self.cols
    }
}

#[cfg(feature = "backend-alacritty")]
fn convert_color(color: &alacritty_terminal::vte::ansi::Color) -> Color {
    use alacritty_terminal::vte::ansi::Color as AColor;
    use alacritty_terminal::vte::ansi::NamedColor;

    match color {
        AColor::Named(NamedColor::Foreground) | AColor::Named(NamedColor::Background) => {
            Color::Default
        }
        AColor::Named(named) => {
            let idx = match named {
                NamedColor::Black => 0,
                NamedColor::Red => 1,
                NamedColor::Green => 2,
                NamedColor::Yellow => 3,
                NamedColor::Blue => 4,
                NamedColor::Magenta => 5,
                NamedColor::Cyan => 6,
                NamedColor::White => 7,
                NamedColor::BrightBlack => 8,
                NamedColor::BrightRed => 9,
                NamedColor::BrightGreen => 10,
                NamedColor::BrightYellow => 11,
                NamedColor::BrightBlue => 12,
                NamedColor::BrightMagenta => 13,
                NamedColor::BrightCyan => 14,
                NamedColor::BrightWhite => 15,
                _ => return Color::Default,
            };
            Color::Indexed(idx)
        }
        AColor::Spec(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
        AColor::Indexed(idx) => Color::Indexed(*idx),
    }
}

#[cfg(feature = "backend-alacritty")]
fn convert_attrs(flags: &alacritty_terminal::term::cell::Flags) -> CellAttrs {
    use alacritty_terminal::term::cell::Flags;

    let mut attrs = CellAttrs::empty();

    if flags.contains(Flags::BOLD) {
        attrs |= CellAttrs::BOLD;
    }
    if flags.contains(Flags::ITALIC) {
        attrs |= CellAttrs::ITALIC;
    }
    if flags.contains(Flags::UNDERLINE) {
        attrs |= CellAttrs::UNDERLINE;
    }
    if flags.contains(Flags::STRIKEOUT) {
        attrs |= CellAttrs::STRIKE;
    }
    if flags.contains(Flags::INVERSE) {
        attrs |= CellAttrs::REVERSE;
    }

    attrs
}
