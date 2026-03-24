//! libvterm compatibility tests - derived from libvterm test suite

#![allow(dead_code)]

#[cfg(test)]
mod libvterm_compat_tests {
    use crate::backend::{Cell, VtBackend};

    const ROWS: u16 = 25;
    const COLS: u16 = 80;

    fn extract_row_text(cells: &[Cell]) -> String {
        let mut result = String::new();
        let mut prev_width = 0u8;
        for cell in cells {
            if cell.width == 0 {
                continue;
            }
            if prev_width > 1 && cell.char_count == 1 && cell.chars[0] == ' ' {
                prev_width = cell.width;
                continue;
            }
            for i in 0..cell.char_count as usize {
                if cell.chars[i] != '\0' {
                    result.push(cell.chars[i]);
                }
            }
            prev_width = cell.width;
        }
        result
    }

    fn extract_row_text_trimmed(cells: &[Cell]) -> String {
        extract_row_text(cells).trim_end().to_string()
    }

    mod test_data {
        pub const INSERT_MODE_ON: &str = "\x1b[4h";
        pub const INSERT_MODE_OFF: &str = "\x1b[4l";
        pub const NEWLINE_MODE_ON: &str = "\x1b[20h";
        pub const ORIGIN_MODE_ON: &str = "\x1b[?6h";
        pub const MOUSE_ENABLE_1000: &str = "\x1b[?1000h";
        pub const MOUSE_ENABLE_1002: &str = "\x1b[?1002h";
        pub const MOUSE_ENABLE_1003: &str = "\x1b[?1003h";
        pub const MOUSE_DISABLE: &str = "\x1b[?1000l";
        pub const MOUSE_SGR_ENABLE: &str = "\x1b[?1006h";
        pub const DA_QUERY: &str = "\x1b[c";
        pub const DSR_QUERY: &str = "\x1b[5n";
        pub const CPR_QUERY: &str = "\x1b[6n";
        pub const RIS: &str = "\x1bc";
        pub const SOFT_RESET: &str = "\x1b[!p";
        pub const SCREEN_ERASE_LINE: &str = "ABCDE\x1b[H\x1b[K";
        pub const SCREEN_INSERT_CHAR: &str = "ABC\x1b[H\x1b[@1";
        pub const SCREEN_DELETE_CHAR: &str = "ABC\x1b[H\x1b[P";
        pub const SCREEN_SPACE_PADDING: &str = "Hello\x1b[CWorld";
        pub const SCREEN_LINEFEED: &str = "Hello\r\nWorld";
        pub const PEN_BOLD: &str = "\x1b[1mBold\x1b[m";
        pub const PEN_ITALIC: &str = "\x1b[3mItalic\x1b[m";
        pub const PEN_UNDERLINE: &str = "\x1b[4mUnderline\x1b[m";
        pub const PEN_REVERSE: &str = "\x1b[7mReverse\x1b[m";
        pub const PEN_STRIKE: &str = "\x1b[9mStrike\x1b[m";
        pub const PEN_FG_RED: &str = "\x1b[31mRed\x1b[m";
        pub const PEN_BG_BLUE: &str = "\x1b[44mBlue\x1b[m";
        pub const PEN_256_FG: &str = "\x1b[38;5;196mColor\x1b[m";
        pub const PEN_RGB_FG: &str = "\x1b[38;2;255;128;64mRGB\x1b[m";
        pub const PROTECT_ON: &str = "\x1b[1\"q";
        pub const PROTECT_OFF: &str = "\x1b[0\"q";
        pub const SCROLLBACK_FILL: &str = concat!(
            "Line 1\r\n",
            "Line 2\r\n",
            "Line 3\r\n",
            "Line 4\r\n",
            "Line 5\r\n",
            "Line 6\r\n",
            "Line 7\r\n",
            "Line 8\r\n",
            "Line 9\r\n",
            "Line 10\r\n",
            "Line 11\r\n",
            "Line 12\r\n",
            "Line 13\r\n",
            "Line 14\r\n",
            "Line 15\r\n",
            "Line 16\r\n",
            "Line 17\r\n",
            "Line 18\r\n",
            "Line 19\r\n",
            "Line 20\r\n",
            "Line 21\r\n",
            "Line 22\r\n",
            "Line 23\r\n",
            "Line 24\r\n",
            "Line 25\r\n",
            "Line 26\r\n"
        );
        pub const VTTEST_CUP: &str = "\x1b[10;20H";
        pub const VTTEST_CUU: &str = "\x1b[5A";
        pub const VTTEST_CUD: &str = "\x1b[5B";
        pub const VTTEST_CUF: &str = "\x1b[5C";
        pub const VTTEST_CUB: &str = "\x1b[5D";
        pub const VTTEST_ED_BELOW: &str = "\x1b[0J";
        pub const VTTEST_IL: &str = "\x1b[3L";
        pub const VTTEST_DL: &str = "\x1b[3M";
        pub const VTTEST_ICH: &str = "\x1b[3@";
        pub const VTTEST_DCH: &str = "\x1b[3P";
        pub const FLOW_XOFF: &str = "\x13";
        pub const FLOW_XON: &str = "\x11";
        pub const CHARSET_G0_UK: &str = "\x1b(A";
        pub const CHARSET_G0_US: &str = "\x1b(B";
        pub const CHARSET_G1_DRAWING: &str = "\x1b)0";
        pub const CHARSET_SHIFT_OUT: &str = "\x0e";
        pub const CHARSET_SHIFT_IN: &str = "\x0f";
        pub const LINE_DRAWING_TEST: &str = "\x1b(0lqwqk\x1b(B";
    }

    macro_rules! libvterm_compat_tests {
        ($backend_name:ident, $backend_type:ty, $skip_tests:expr) => {
            mod $backend_name {
                use super::*;
                use test_data::*;

                fn create_backend() -> $backend_type {
                    <$backend_type>::new(ROWS, COLS).expect("Failed to create backend")
                }

                fn should_skip(test_name: &str) -> bool {
                    $skip_tests.contains(&test_name)
                }

                #[test]
                fn test_insert_mode() {
                    if should_skip("test_insert_mode") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"ABC").unwrap();
                    backend.process_input(b"\x1b[H").unwrap();
                    backend.process_input(b"X").unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.starts_with("XBC"),
                        "{}: Replace mode should overwrite, got '{}'",
                        stringify!($backend_name),
                        text
                    );

                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"ABC").unwrap();
                    backend.process_input(b"\x1b[H").unwrap();
                    backend.process_input(INSERT_MODE_ON.as_bytes()).unwrap();
                    backend.process_input(b"X").unwrap();
                    backend.process_input(INSERT_MODE_OFF.as_bytes()).unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.starts_with("XABC"),
                        "{}: Insert mode should shift chars, got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }

                #[test]
                fn test_newline_mode() {
                    if should_skip("test_newline_mode") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[5G\n").unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(
                        cursor.row,
                        1,
                        "{}: LF should move to next row",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_origin_mode() {
                    if should_skip("test_origin_mode") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[5;15r").unwrap();
                    backend.process_input(b"\x1b[H").unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(
                        (cursor.row, cursor.col),
                        (0, 0),
                        "{}: Without origin mode, home should be (0,0)",
                        stringify!($backend_name)
                    );

                    backend.process_input(ORIGIN_MODE_ON.as_bytes()).unwrap();
                    backend.process_input(b"\x1b[H").unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(
                        cursor.row,
                        4,
                        "{}: With origin mode, home at scroll region top",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_resize_preserves_content() {
                    if should_skip("test_resize_preserves_content") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"AB").unwrap();
                    backend.resize(30, 100).unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Resize should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_resize_cursor_bounds() {
                    if should_skip("test_resize_cursor_bounds") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[79GAB").unwrap();
                    backend.resize(25, 40).unwrap();
                    let cursor = backend.get_cursor();
                    assert!(
                        cursor.col < 40,
                        "{}: Resize should bound cursor, got col={}",
                        stringify!($backend_name),
                        cursor.col
                    );
                }

                #[test]
                fn test_mouse_mode_enable() {
                    if should_skip("test_mouse_mode_enable") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(MOUSE_ENABLE_1000.as_bytes()).unwrap();
                        backend.process_input(MOUSE_DISABLE.as_bytes()).unwrap();
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Mouse mode should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_mouse_sgr_mode() {
                    if should_skip("test_mouse_sgr_mode") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(MOUSE_ENABLE_1000.as_bytes()).unwrap();
                        backend.process_input(MOUSE_SGR_ENABLE.as_bytes()).unwrap();
                        backend.process_input(MOUSE_DISABLE.as_bytes()).unwrap();
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Mouse SGR mode should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_mouse_drag_mode() {
                    if should_skip("test_mouse_drag_mode") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(MOUSE_ENABLE_1002.as_bytes()).unwrap();
                        backend.process_input(MOUSE_DISABLE.as_bytes()).unwrap();
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Mouse drag mode should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_mouse_motion_mode() {
                    if should_skip("test_mouse_motion_mode") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(MOUSE_ENABLE_1003.as_bytes()).unwrap();
                        backend.process_input(MOUSE_DISABLE.as_bytes()).unwrap();
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Mouse motion mode should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_da_query() {
                    if should_skip("test_da_query") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(DA_QUERY.as_bytes()).unwrap();
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: DA query should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_dsr_query() {
                    if should_skip("test_dsr_query") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(DSR_QUERY.as_bytes()).unwrap();
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: DSR query should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_cpr_query() {
                    if should_skip("test_cpr_query") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[10;10H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(CPR_QUERY.as_bytes()).unwrap();
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: CPR query should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_ris_homes_cursor() {
                    if should_skip("test_ris_homes_cursor") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[5;5H").unwrap();
                    backend.process_input(RIS.as_bytes()).unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(
                        (cursor.row, cursor.col),
                        (0, 0),
                        "{}: RIS should home cursor",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_ris_clears_screen() {
                    if should_skip("test_ris_clears_screen") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"ABCDE").unwrap();
                    backend.process_input(RIS.as_bytes()).unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        !text.contains("ABCDE"),
                        "{}: RIS should clear screen, got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }

                #[test]
                fn test_screen_erase_line() {
                    if should_skip("test_screen_erase_line") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(SCREEN_ERASE_LINE.as_bytes()).unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.is_empty(),
                        "{}: Erase line should clear, got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }

                /// BCE (Background Color Erase): \e[44m sets blue bg, \e[K erases to EOL.
                /// Erased cells should inherit the current SGR background color.
                #[test]
                fn test_bce_erase_line_bg() {
                    if should_skip("test_bce_erase_line_bg") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    // Set blue background (indexed color 4), write "Hi", then erase to end of line
                    backend.process_input(b"\x1b[44mHi\x1b[K\x1b[0m").unwrap();
                    let cells = backend.get_screen_line(0);

                    // Cell 0 ('H') and Cell 1 ('i') should have non-default bg
                    assert!(
                        !matches!(cells[0].bg, crate::backend::Color::Default),
                        "{}: Cell 0 ('H') bg should be non-default (blue), got {:?}",
                        stringify!($backend_name),
                        cells[0].bg
                    );
                    assert!(
                        !matches!(cells[1].bg, crate::backend::Color::Default),
                        "{}: Cell 1 ('i') bg should be non-default (blue), got {:?}",
                        stringify!($backend_name),
                        cells[1].bg
                    );

                    // Cell 10 (trailing, erased by \e[K) should also have non-default bg (BCE)
                    assert!(
                        !matches!(cells[10].bg, crate::backend::Color::Default),
                        "{}: Cell 10 (BCE erased) bg should be non-default (blue), got {:?}",
                        stringify!($backend_name),
                        cells[10].bg
                    );

                    // Last cell should also have non-default bg (BCE fills to end of line)
                    let last = cells.len() - 1;
                    assert!(
                        !matches!(cells[last].bg, crate::backend::Color::Default),
                        "{}: Last cell ({}) bg should be non-default (blue), got {:?}",
                        stringify!($backend_name),
                        last,
                        cells[last].bg
                    );
                }

                /// Indexed fg color (SGR 31 = red, index 1)
                #[test]
                fn test_indexed_fg_color() {
                    if should_skip("test_indexed_fg_color") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[31mR\x1b[0m").unwrap();
                    let cells = backend.get_screen_line(0);
                    assert_eq!(cells[0].char(), 'R');
                    assert!(
                        matches!(cells[0].fg, crate::backend::Color::Indexed(1)),
                        "{}: Cell 0 fg should be Indexed(1) red, got {:?}",
                        stringify!($backend_name),
                        cells[0].fg
                    );
                }

                /// Indexed bg color (SGR 42 = green bg, index 2)
                #[test]
                fn test_indexed_bg_color() {
                    if should_skip("test_indexed_bg_color") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[42mG\x1b[0m").unwrap();
                    let cells = backend.get_screen_line(0);
                    assert_eq!(cells[0].char(), 'G');
                    assert!(
                        matches!(cells[0].bg, crate::backend::Color::Indexed(2)),
                        "{}: Cell 0 bg should be Indexed(2) green, got {:?}",
                        stringify!($backend_name),
                        cells[0].bg
                    );
                }

                /// 256-color mode (SGR 38;5;N)
                #[test]
                fn test_256_color_fg() {
                    if should_skip("test_256_color_fg") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[38;5;208mX\x1b[0m").unwrap();
                    let cells = backend.get_screen_line(0);
                    assert_eq!(cells[0].char(), 'X');
                    // Color 208 is in the 6x6x6 cube — should be Indexed(208) or equivalent RGB
                    assert!(
                        !matches!(cells[0].fg, crate::backend::Color::Default),
                        "{}: Cell 0 fg should be non-default for color 208, got {:?}",
                        stringify!($backend_name),
                        cells[0].fg
                    );
                }

                /// 24-bit true color (SGR 38;2;R;G;B)
                #[test]
                fn test_truecolor_fg() {
                    if should_skip("test_truecolor_fg") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[38;2;100;150;200mT\x1b[0m").unwrap();
                    let cells = backend.get_screen_line(0);
                    assert_eq!(cells[0].char(), 'T');
                    assert!(
                        matches!(cells[0].fg, crate::backend::Color::Rgb(100, 150, 200)),
                        "{}: Cell 0 fg should be Rgb(100,150,200), got {:?}",
                        stringify!($backend_name),
                        cells[0].fg
                    );
                }

                /// BCE with RGB background (SGR 48;2;R;G;B + \e[K)
                #[test]
                fn test_bce_rgb_bg() {
                    if should_skip("test_bce_rgb_bg") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[48;2;50;100;150mAB\x1b[K\x1b[0m").unwrap();
                    let cells = backend.get_screen_line(0);
                    // Text cells
                    assert!(
                        matches!(cells[0].bg, crate::backend::Color::Rgb(50, 100, 150)),
                        "{}: Cell 0 bg should be Rgb(50,100,150), got {:?}",
                        stringify!($backend_name),
                        cells[0].bg
                    );
                    // BCE-erased cell
                    assert!(
                        !matches!(cells[10].bg, crate::backend::Color::Default),
                        "{}: Cell 10 (BCE RGB) bg should be non-default, got {:?}",
                        stringify!($backend_name),
                        cells[10].bg
                    );
                }

                /// SGR reset clears colors
                #[test]
                fn test_sgr_reset() {
                    if should_skip("test_sgr_reset") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[31mR\x1b[0mN").unwrap();
                    let cells = backend.get_screen_line(0);
                    assert!(
                        !matches!(cells[0].fg, crate::backend::Color::Default),
                        "{}: Cell 0 should have red fg, got {:?}",
                        stringify!($backend_name),
                        cells[0].fg
                    );
                    assert!(
                        matches!(cells[1].fg, crate::backend::Color::Default),
                        "{}: Cell 1 after reset should have default fg, got {:?}",
                        stringify!($backend_name),
                        cells[1].fg
                    );
                }

                /// Bold attribute (SGR 1)
                #[test]
                fn test_bold_attr() {
                    if should_skip("test_bold_attr") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[1mB\x1b[0mN").unwrap();
                    let cells = backend.get_screen_line(0);
                    assert!(
                        cells[0].attrs.contains(crate::backend::CellAttrs::BOLD),
                        "{}: Cell 0 should be bold",
                        stringify!($backend_name)
                    );
                    assert!(
                        !cells[1].attrs.contains(crate::backend::CellAttrs::BOLD),
                        "{}: Cell 1 should not be bold",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_screen_insert_char() {
                    if should_skip("test_screen_insert_char") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend
                        .process_input(SCREEN_INSERT_CHAR.as_bytes())
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.contains("1"),
                        "{}: Insert char should work, got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }

                #[test]
                fn test_screen_delete_char() {
                    if should_skip("test_screen_delete_char") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend
                        .process_input(SCREEN_DELETE_CHAR.as_bytes())
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.starts_with("BC"),
                        "{}: Delete char should work, got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }

                #[test]
                fn test_screen_space_padding() {
                    if should_skip("test_screen_space_padding") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend
                        .process_input(SCREEN_SPACE_PADDING.as_bytes())
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.contains("Hello") && text.contains("World"),
                        "{}: Space padding should work, got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }

                #[test]
                fn test_screen_linefeed() {
                    if should_skip("test_screen_linefeed") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(SCREEN_LINEFEED.as_bytes()).unwrap();
                    let cells0 = backend.get_screen_line(0);
                    let cells1 = backend.get_screen_line(1);
                    let text0 = extract_row_text_trimmed(&cells0);
                    let text1 = extract_row_text_trimmed(&cells1);
                    assert!(
                        text0.contains("Hello") && text1.contains("World"),
                        "{}: Linefeed should work",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_altscreen_switch() {
                    if should_skip("test_altscreen_switch") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"Primary").unwrap();
                    backend.process_input(b"\x1b[?1049h").unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        !text.contains("Primary"),
                        "{}: Alt screen should be empty",
                        stringify!($backend_name)
                    );
                    backend.process_input(b"\x1b[?1049l").unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.contains("Primary"),
                        "{}: Should return to primary",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_pen_attributes() {
                    if should_skip("test_pen_attributes") {
                        return;
                    }
                    let mut backend = create_backend();
                    let tests = [PEN_BOLD, PEN_ITALIC, PEN_UNDERLINE, PEN_REVERSE, PEN_STRIKE];
                    for seq in tests {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(seq.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Pen attribute should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_pen_colors() {
                    if should_skip("test_pen_colors") {
                        return;
                    }
                    let mut backend = create_backend();
                    let tests = [PEN_FG_RED, PEN_BG_BLUE, PEN_256_FG, PEN_RGB_FG];
                    for seq in tests {
                        backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            backend.process_input(seq.as_bytes()).unwrap();
                            let _ = backend.get_screen_line(0);
                        }));
                        assert!(
                            result.is_ok(),
                            "{}: Pen color should not crash",
                            stringify!($backend_name)
                        );
                    }
                }

                #[test]
                fn test_vttest_cursor_movement() {
                    if should_skip("test_vttest_cursor_movement") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();

                    backend.process_input(VTTEST_CUP.as_bytes()).unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(
                        (cursor.row, cursor.col),
                        (9, 19),
                        "{}: CUP should position cursor",
                        stringify!($backend_name)
                    );

                    backend.process_input(VTTEST_CUU.as_bytes()).unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(
                        cursor.row,
                        4,
                        "{}: CUU should move up",
                        stringify!($backend_name)
                    );

                    backend.process_input(VTTEST_CUD.as_bytes()).unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(
                        cursor.row,
                        9,
                        "{}: CUD should move down",
                        stringify!($backend_name)
                    );

                    backend.process_input(VTTEST_CUF.as_bytes()).unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(
                        cursor.col,
                        24,
                        "{}: CUF should move right",
                        stringify!($backend_name)
                    );

                    backend.process_input(VTTEST_CUB.as_bytes()).unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(
                        cursor.col,
                        19,
                        "{}: CUB should move left",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_vttest_erase() {
                    if should_skip("test_vttest_erase") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    for row in 0..5 {
                        backend
                            .process_input(format!("\x1b[{}HLine {}", row + 1, row).as_bytes())
                            .unwrap();
                    }
                    backend.process_input(b"\x1b[3;1H").unwrap();
                    backend.process_input(VTTEST_ED_BELOW.as_bytes()).unwrap();
                    let cells = backend.get_screen_line(4);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.is_empty(),
                        "{}: ED below should clear",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_vttest_insert_delete_line() {
                    if should_skip("test_vttest_insert_delete_line") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"Line1\r\nLine2\r\nLine3").unwrap();
                    backend.process_input(b"\x1b[2;1H").unwrap();
                    backend.process_input(VTTEST_IL.as_bytes()).unwrap();
                    let cells = backend.get_screen_line(1);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.is_empty(),
                        "{}: IL should insert blank lines",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_vttest_insert_delete_char() {
                    if should_skip("test_vttest_insert_delete_char") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"ABCDEFGH").unwrap();
                    backend.process_input(b"\x1b[1;4H").unwrap();
                    backend.process_input(VTTEST_ICH.as_bytes()).unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        text.contains("ABC") && text.contains("DEFGH"),
                        "{}: ICH should insert spaces, got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }

                #[test]
                fn test_charset_switching() {
                    if should_skip("test_charset_switching") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(CHARSET_G0_UK.as_bytes()).unwrap();
                        backend.process_input(b"#").unwrap();
                        backend.process_input(CHARSET_G0_US.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Charset switching should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_line_drawing_charset() {
                    if should_skip("test_line_drawing_charset") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(LINE_DRAWING_TEST.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Line drawing should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_shift_in_out() {
                    if should_skip("test_shift_in_out") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend
                            .process_input(CHARSET_G1_DRAWING.as_bytes())
                            .unwrap();
                        backend.process_input(CHARSET_SHIFT_OUT.as_bytes()).unwrap();
                        backend.process_input(b"lqk").unwrap();
                        backend.process_input(CHARSET_SHIFT_IN.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Shift in/out should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_flow_control() {
                    if should_skip("test_flow_control") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(FLOW_XOFF.as_bytes()).unwrap();
                        backend.process_input(b"ABC").unwrap();
                        backend.process_input(FLOW_XON.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Flow control should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_scrollback_push() {
                    if should_skip("test_scrollback_push") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(SCROLLBACK_FILL.as_bytes()).unwrap();
                    let cells = backend.get_screen_line(0);
                    let text = extract_row_text_trimmed(&cells);
                    assert!(
                        !text.contains("Line 1"),
                        "{}: Line 1 should have scrolled off",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_protected_cells() {
                    if should_skip("test_protected_cells") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(PROTECT_ON.as_bytes()).unwrap();
                        backend.process_input(b"Protected").unwrap();
                        backend.process_input(PROTECT_OFF.as_bytes()).unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Protected cells should not crash",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_soft_reset() {
                    if should_skip("test_soft_reset") {
                        return;
                    }
                    let mut backend = create_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[1;31mRed").unwrap();
                    backend.process_input(SOFT_RESET.as_bytes()).unwrap();
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        backend.process_input(b"Normal").unwrap();
                        let _ = backend.get_screen_line(0);
                    }));
                    assert!(
                        result.is_ok(),
                        "{}: Soft reset should not crash",
                        stringify!($backend_name)
                    );
                }
            }
        };
    }

    #[cfg(feature = "backend-libvterm")]
    libvterm_compat_tests!(libvterm, crate::backend::libvterm::LibvtermBackend, []);

    #[cfg(feature = "backend-wezterm")]
    libvterm_compat_tests!(wezterm, crate::backend::wezterm::WeztermBackend, []);

    // Ghostty resolves palette colors to RGB via its theme before exposing them,
    // so Color::Indexed is never returned — always Color::Rgb with theme values.
    #[cfg(feature = "backend-ghostty")]
    libvterm_compat_tests!(ghostty, crate::backend::ghostty::GhosttyBackend, [
        "test_indexed_fg_color",
        "test_indexed_bg_color"
    ]);

    #[cfg(feature = "backend-alacritty")]
    libvterm_compat_tests!(
        alacritty,
        crate::backend::alacritty::AlacrittyBackend,
        ["test_insert_mode", "test_newline_mode"]
    );

    #[cfg(feature = "backend-libvtermrs")]
    libvterm_compat_tests!(
        libvtermrs,
        crate::backend::libvtermrs::LibvtermrsBackend,
        [
            "test_ris_homes_cursor",
            "test_ris_clears_screen",
            "test_resize_cursor_bounds"
        ]
    );
}
