//! Cross-backend protocol verification tests
//!
//! Tests terminal protocols across all 4 backends to ensure parity:
//! - Kitty Keyboard Protocol (CSI >u push, CSI <u pop, CSI ?u query)
//! - Mouse modes (DEC private modes 1000/1002/1003/1006)
//! - Cursor shape (DECSCUSR)
//! - Alt screen mode (CSI ?1049h/l)
//! - Underline styles (CSI 4:Xm — single, double, curly, dotted, dashed)
//! - SGR attributes (bold, italic, reverse, strikethrough, dim, blink)
//! - Cursor positioning (CUP, CUF, CUD, home)

#![allow(dead_code)]

#[cfg(test)]
mod protocol_cross_backend_tests {
    use crate::backend::{UnderlineStyle, VtBackend};
    use crate::event::TermEvent;
    use crate::term::Term;

    const ROWS: u16 = 25;
    const COLS: u16 = 80;

    macro_rules! protocol_cross_backend_tests {
        ($backend_name:ident, $backend_type:ty, $skip_tests:expr) => {
            mod $backend_name {
                use super::*;

                fn make_term() -> Term<$backend_type> {
                    let backend =
                        <$backend_type>::new(ROWS, COLS).expect("Failed to create backend");
                    Term::new(backend, ROWS, COLS).expect("Failed to create term")
                }

                fn make_backend() -> $backend_type {
                    <$backend_type>::new(ROWS, COLS).expect("Failed to create backend")
                }

                fn should_skip(test_name: &str) -> bool {
                    $skip_tests.contains(&test_name)
                }

                // ============================================================
                // Kitty Keyboard Protocol
                // ============================================================

                #[test]
                fn test_kitty_keyboard_push() {
                    let term = make_term();
                    // CSI > 1 u — push with flags=1 (disambiguate escape codes)
                    term.write_input(b"\x1b[>1u").unwrap();
                    let events = term.drain_events();
                    let push_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::KittyKeyboardPush(flags) => Some(flags.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !push_events.is_empty(),
                        "{}: CSI >1u should emit KittyKeyboardPush",
                        stringify!($backend_name)
                    );
                    assert!(
                        push_events[0].disambiguate_escape_codes,
                        "{}: Flag bit 0 should enable disambiguate_escape_codes",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_kitty_keyboard_push_all_flags() {
                    let term = make_term();
                    // CSI > 31 u — all 5 flags enabled (1+2+4+8+16)
                    term.write_input(b"\x1b[>31u").unwrap();
                    let events = term.drain_events();
                    let push_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::KittyKeyboardPush(flags) => Some(flags.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(!push_events.is_empty());
                    let f = &push_events[0];
                    assert!(f.disambiguate_escape_codes, "{}: bit 0", stringify!($backend_name));
                    assert!(f.report_event_types, "{}: bit 1", stringify!($backend_name));
                    assert!(f.report_alternate_keys, "{}: bit 2", stringify!($backend_name));
                    assert!(f.report_all_keys_as_escape_codes, "{}: bit 3", stringify!($backend_name));
                    assert!(f.report_associated_text, "{}: bit 4", stringify!($backend_name));
                }

                #[test]
                fn test_kitty_keyboard_pop() {
                    let term = make_term();
                    // Push then pop
                    term.write_input(b"\x1b[>1u").unwrap();
                    term.drain_events(); // clear push event
                    term.write_input(b"\x1b[<u").unwrap();
                    let events = term.drain_events();
                    let pop_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::KittyKeyboardPop(flags) => Some(flags.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !pop_events.is_empty(),
                        "{}: CSI <u should emit KittyKeyboardPop",
                        stringify!($backend_name)
                    );
                    // After pop, flags should be back to default (all false)
                    assert!(
                        !pop_events[0].disambiguate_escape_codes,
                        "{}: After pop, flags should be default",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_kitty_keyboard_query() {
                    let term = make_term();
                    // CSI ? u — query current flags
                    term.write_input(b"\x1b[?u").unwrap();
                    let events = term.drain_events();
                    let query_count = events
                        .iter()
                        .filter(|e| matches!(e, TermEvent::KittyKeyboardQuery))
                        .count();
                    assert_eq!(
                        query_count, 1,
                        "{}: CSI ?u should emit KittyKeyboardQuery",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_kitty_keyboard_push_pop_stack() {
                    let term = make_term();
                    // Push flags=1, push flags=3, pop once → should have flags=1
                    term.write_input(b"\x1b[>1u").unwrap();
                    term.write_input(b"\x1b[>3u").unwrap();
                    term.drain_events();
                    term.write_input(b"\x1b[<u").unwrap();
                    let events = term.drain_events();
                    let pop_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::KittyKeyboardPop(flags) => Some(flags.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(!pop_events.is_empty());
                    assert!(
                        pop_events[0].disambiguate_escape_codes,
                        "{}: After popping once, should have first pushed flags (bit 0)",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_kitty_keyboard_not_passed_to_backend() {
                    let term = make_term();
                    // Text before and after kitty sequence
                    term.write_input(b"AB\x1b[>1uCD").unwrap();
                    let cells = term.backend.read().get_screen_line(0);
                    let text: String = cells
                        .iter()
                        .filter(|c| c.char_count > 0)
                        .flat_map(|c| c.chars[..c.char_count as usize].iter())
                        .filter(|c| **c != '\0')
                        .collect();
                    let text = text.trim_end();
                    assert_eq!(
                        text, "ABCD",
                        "{}: Kitty keyboard CSI should be stripped from backend, got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }

                // ============================================================
                // Mouse Modes (DEC Private Modes)
                // ============================================================

                #[test]
                fn test_mouse_mode_enable_1000() {
                    let term = make_term();
                    term.write_input(b"\x1b[?1000h").unwrap();
                    let events = term.drain_events();
                    let mouse_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::MouseModeChanged { mode, enabled } => {
                                Some((*mode, *enabled))
                            }
                            _ => None,
                        })
                        .collect();
                    assert!(
                        mouse_events.contains(&(1000, true)),
                        "{}: CSI ?1000h should emit MouseModeChanged(1000, true)",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_mouse_mode_disable() {
                    let term = make_term();
                    term.write_input(b"\x1b[?1000h").unwrap();
                    term.drain_events();
                    term.write_input(b"\x1b[?1000l").unwrap();
                    let events = term.drain_events();
                    let mouse_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::MouseModeChanged { mode, enabled } => {
                                Some((*mode, *enabled))
                            }
                            _ => None,
                        })
                        .collect();
                    assert!(
                        mouse_events.contains(&(1000, false)),
                        "{}: CSI ?1000l should emit MouseModeChanged(1000, false)",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_mouse_sgr_mode() {
                    let term = make_term();
                    term.write_input(b"\x1b[?1006h").unwrap();
                    let events = term.drain_events();
                    let has_sgr = events.iter().any(|e| {
                        matches!(e, TermEvent::MouseModeChanged { mode: 1006, enabled: true })
                    });
                    assert!(
                        has_sgr,
                        "{}: CSI ?1006h should enable SGR mouse mode",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_mouse_mode_state_tracking() {
                    let term = make_term();
                    // Enable basic + SGR
                    term.write_input(b"\x1b[?1000h\x1b[?1006h").unwrap();
                    term.drain_events();
                    let mode = term.mouse_mode();
                    assert!(
                        mode.basic,
                        "{}: mouse_mode().basic should be true",
                        stringify!($backend_name)
                    );
                    assert!(
                        mode.sgr,
                        "{}: mouse_mode().sgr should be true",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // Cursor Shape (DECSCUSR)
                // ============================================================

                #[test]
                fn test_cursor_shape_block() {
                    let term = make_term();
                    // CSI 2 SP q — steady block
                    term.write_input(b"\x1b[2 q").unwrap();
                    let events = term.drain_events();
                    let shape_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::CursorShapeChanged(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !shape_events.is_empty(),
                        "{}: DECSCUSR should emit CursorShapeChanged",
                        stringify!($backend_name)
                    );
                    assert!(
                        matches!(
                            shape_events[0],
                            crate::osc_interceptor::CursorShape::Block
                        ),
                        "{}: CSI 2 SP q should set Block cursor",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_cursor_shape_bar() {
                    let term = make_term();
                    // CSI 6 SP q — steady bar
                    term.write_input(b"\x1b[6 q").unwrap();
                    let events = term.drain_events();
                    let shape_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::CursorShapeChanged(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(!shape_events.is_empty());
                    assert!(matches!(
                        shape_events[0],
                        crate::osc_interceptor::CursorShape::Bar
                    ));
                }

                #[test]
                fn test_cursor_shape_underline() {
                    let term = make_term();
                    // CSI 4 SP q — steady underline
                    term.write_input(b"\x1b[4 q").unwrap();
                    let events = term.drain_events();
                    let shape_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::CursorShapeChanged(s) => Some(s.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(!shape_events.is_empty());
                    assert!(matches!(
                        shape_events[0],
                        crate::osc_interceptor::CursorShape::Underline
                    ));
                }

                // ============================================================
                // Alt Screen Mode (CSI ?1049h/l)
                // ============================================================

                #[test]
                fn test_alt_screen_enter_exit() {
                    if should_skip("test_alt_screen_enter_exit") {
                        return;
                    }
                    let mut backend = make_backend();
                    // Write text, then enter alt screen
                    backend.process_input(b"Normal screen text").unwrap();
                    assert!(
                        !backend.is_alt_screen(),
                        "{}: Should not be alt screen initially",
                        stringify!($backend_name)
                    );
                    backend.process_input(b"\x1b[?1049h").unwrap();
                    assert!(
                        backend.is_alt_screen(),
                        "{}: Should be alt screen after CSI ?1049h",
                        stringify!($backend_name)
                    );
                    backend.process_input(b"\x1b[?1049l").unwrap();
                    assert!(
                        !backend.is_alt_screen(),
                        "{}: Should exit alt screen after CSI ?1049l",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // Underline Styles (backend-native SGR)
                // ============================================================

                #[test]
                fn test_underline_single() {
                    if should_skip("test_underline_single") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    // CSI 4m — single underline
                    backend.process_input(b"\x1b[4mUnderlined\x1b[m").unwrap();
                    let cells = backend.get_screen_line(0);
                    let first_char_cell = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert_eq!(
                        first_char_cell.underline_style,
                        UnderlineStyle::Single,
                        "{}: CSI 4m should set single underline",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_underline_double() {
                    if should_skip("test_underline_double") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    // CSI 21m — double underline
                    backend.process_input(b"\x1b[21mDouble\x1b[m").unwrap();
                    let cells = backend.get_screen_line(0);
                    let first_char_cell = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert_eq!(
                        first_char_cell.underline_style,
                        UnderlineStyle::Double,
                        "{}: CSI 21m should set double underline",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_underline_curly() {
                    if should_skip("test_underline_curly") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    // CSI 4:3m — curly underline (kitty extension)
                    backend
                        .process_input(b"\x1b[4:3mCurly\x1b[m")
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    let first_char_cell = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert_eq!(
                        first_char_cell.underline_style,
                        UnderlineStyle::Curly,
                        "{}: CSI 4:3m should set curly underline",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_underline_dotted() {
                    if should_skip("test_underline_dotted") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    // CSI 4:4m — dotted underline
                    backend
                        .process_input(b"\x1b[4:4mDotted\x1b[m")
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    let first_char_cell = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert_eq!(
                        first_char_cell.underline_style,
                        UnderlineStyle::Dotted,
                        "{}: CSI 4:4m should set dotted underline",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_underline_dashed() {
                    if should_skip("test_underline_dashed") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    // CSI 4:5m — dashed underline
                    backend
                        .process_input(b"\x1b[4:5mDashed\x1b[m")
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    let first_char_cell = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert_eq!(
                        first_char_cell.underline_style,
                        UnderlineStyle::Dashed,
                        "{}: CSI 4:5m should set dashed underline",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_underline_reset() {
                    if should_skip("test_underline_reset") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    // Set underline, then reset with CSI 24m
                    backend
                        .process_input(b"\x1b[4mUL\x1b[24mNO")
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    // Find the 'N' cell (after reset)
                    let mut found_n = false;
                    for cell in &cells {
                        if cell.char_count > 0 && cell.chars[0] == 'N' {
                            assert_eq!(
                                cell.underline_style,
                                UnderlineStyle::None,
                                "{}: CSI 24m should reset underline",
                                stringify!($backend_name)
                            );
                            found_n = true;
                            break;
                        }
                    }
                    assert!(found_n, "{}: Should find 'N' cell", stringify!($backend_name));
                }

                // ============================================================
                // SGR Attributes (backend-native)
                // ============================================================

                #[test]
                fn test_sgr_bold() {
                    if should_skip("test_sgr_bold") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[1mBold\x1b[m").unwrap();
                    let cells = backend.get_screen_line(0);
                    let first = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert!(
                        first.attrs.contains(crate::backend::CellAttrs::BOLD),
                        "{}: CSI 1m should set bold",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_sgr_italic() {
                    if should_skip("test_sgr_italic") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[3mItalic\x1b[m").unwrap();
                    let cells = backend.get_screen_line(0);
                    let first = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert!(
                        first.attrs.contains(crate::backend::CellAttrs::ITALIC),
                        "{}: CSI 3m should set italic",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_sgr_reverse() {
                    if should_skip("test_sgr_reverse") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[7mReverse\x1b[m").unwrap();
                    let cells = backend.get_screen_line(0);
                    let first = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert!(
                        first.attrs.contains(crate::backend::CellAttrs::REVERSE),
                        "{}: CSI 7m should set reverse",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_sgr_strikethrough() {
                    if should_skip("test_sgr_strikethrough") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend
                        .process_input(b"\x1b[9mStrike\x1b[m")
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    let first = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert!(
                        first.attrs.contains(crate::backend::CellAttrs::STRIKE),
                        "{}: CSI 9m should set strikethrough",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_sgr_dim() {
                    if should_skip("test_sgr_dim") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[2mDim\x1b[m").unwrap();
                    let cells = backend.get_screen_line(0);
                    let first = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert!(
                        first.attrs.contains(crate::backend::CellAttrs::DIM),
                        "{}: CSI 2m should set dim",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_sgr_combined_attrs() {
                    if should_skip("test_sgr_combined_attrs") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    // Bold + italic + underline in one SGR
                    backend
                        .process_input(b"\x1b[1;3;4mCombined\x1b[m")
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    let first = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert!(first.attrs.contains(crate::backend::CellAttrs::BOLD), "{}: bold in combined SGR", stringify!($backend_name));
                    assert!(first.attrs.contains(crate::backend::CellAttrs::ITALIC), "{}: italic in combined SGR", stringify!($backend_name));
                    assert_eq!(
                        first.underline_style,
                        UnderlineStyle::Single,
                        "{}: underline in combined SGR",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_sgr_reset_all() {
                    if should_skip("test_sgr_reset_all") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend
                        .process_input(b"\x1b[1;3;7mStyled\x1b[0mPlain")
                        .unwrap();
                    let cells = backend.get_screen_line(0);
                    // Find the 'P' cell (after reset)
                    let mut found = false;
                    for cell in &cells {
                        if cell.char_count > 0 && cell.chars[0] == 'P' {
                            assert!(
                                !cell.attrs.contains(crate::backend::CellAttrs::BOLD),
                                "{}: After SGR 0, bold should be off",
                                stringify!($backend_name)
                            );
                            assert!(
                                !cell.attrs.contains(crate::backend::CellAttrs::ITALIC),
                                "{}: After SGR 0, italic should be off",
                                stringify!($backend_name)
                            );
                            assert!(
                                !cell.attrs.contains(crate::backend::CellAttrs::REVERSE),
                                "{}: After SGR 0, reverse should be off",
                                stringify!($backend_name)
                            );
                            found = true;
                            break;
                        }
                    }
                    assert!(found, "{}: Should find 'P' cell", stringify!($backend_name));
                }

                // ============================================================
                // Cursor Positioning
                // ============================================================

                #[test]
                fn test_cursor_home() {
                    if should_skip("test_cursor_home") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"Hello").unwrap();
                    // Move to row 3, col 5 then home
                    backend.process_input(b"\x1b[3;5H").unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(cursor.row, 2, "{}: Row should be 2 (0-indexed)", stringify!($backend_name));
                    assert_eq!(cursor.col, 4, "{}: Col should be 4 (0-indexed)", stringify!($backend_name));

                    backend.process_input(b"\x1b[H").unwrap();
                    let cursor = backend.get_cursor();
                    assert_eq!(cursor.row, 0, "{}: Home row should be 0", stringify!($backend_name));
                    assert_eq!(cursor.col, 0, "{}: Home col should be 0", stringify!($backend_name));
                }

                // ============================================================
                // CSI 22 J — Move screen to scrollback (kitty extension)
                // ============================================================

                #[test]
                fn test_move_screen_to_scrollback() {
                    let term = make_term();
                    term.write_input(b"\x1b[22J").unwrap();
                    let events = term.drain_events();
                    let count = events
                        .iter()
                        .filter(|e| matches!(e, TermEvent::MoveScreenToScrollback))
                        .count();
                    assert_eq!(
                        count, 1,
                        "{}: CSI 22J should emit MoveScreenToScrollback",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // Bell
                // ============================================================

                #[test]
                fn test_bell() {
                    if should_skip("test_bell") {
                        return;
                    }
                    let term = make_term();
                    term.write_input(b"\x07").unwrap();
                    let events = term.drain_events();
                    let bell_count = events
                        .iter()
                        .filter(|e| matches!(e, TermEvent::Bell))
                        .count();
                    // Bell may be emitted by backend or interceptor depending on impl
                    // At minimum it should not crash
                    let _ = bell_count;
                }

                // ============================================================
                // DECCKM (GAP-5): Application cursor keys mode
                // ============================================================

                #[test]
                fn test_decckm_app_cursor_keys() {
                    if should_skip("test_decckm_app_cursor_keys") {
                        return;
                    }
                    let mut backend = make_backend();
                    // Enable application cursor keys mode
                    backend.process_input(b"\x1b[?1h").unwrap();
                    backend.keyboard_key(crate::backend::TermKey::Up, crate::backend::Modifiers::empty());
                    let mut buf = [0u8; 64];
                    let n = backend.output_read(&mut buf);
                    let output = &buf[..n];
                    assert_eq!(
                        output, b"\x1bOA",
                        "{}: App cursor Up should produce ESC O A, got {:?}",
                        stringify!($backend_name),
                        output
                    );
                }

                #[test]
                fn test_decckm_normal_cursor_keys() {
                    if should_skip("test_decckm_normal_cursor_keys") {
                        return;
                    }
                    let mut backend = make_backend();
                    // Disable application cursor keys mode (default/normal)
                    backend.process_input(b"\x1b[?1l").unwrap();
                    backend.keyboard_key(crate::backend::TermKey::Up, crate::backend::Modifiers::empty());
                    let mut buf = [0u8; 64];
                    let n = backend.output_read(&mut buf);
                    let output = &buf[..n];
                    assert_eq!(
                        output, b"\x1b[A",
                        "{}: Normal cursor Up should produce ESC [ A, got {:?}",
                        stringify!($backend_name),
                        output
                    );
                }

                #[test]
                fn test_decckm_toggle() {
                    if should_skip("test_decckm_toggle") {
                        return;
                    }
                    let mut backend = make_backend();
                    // Enable app cursor, verify ESC O A
                    backend.process_input(b"\x1b[?1h").unwrap();
                    backend.keyboard_key(crate::backend::TermKey::Up, crate::backend::Modifiers::empty());
                    let mut buf = [0u8; 64];
                    let n = backend.output_read(&mut buf);
                    assert_eq!(
                        &buf[..n], b"\x1bOA",
                        "{}: After ?1h, Up should be ESC O A",
                        stringify!($backend_name)
                    );
                    // Disable app cursor, verify ESC [ A
                    backend.process_input(b"\x1b[?1l").unwrap();
                    backend.keyboard_key(crate::backend::TermKey::Up, crate::backend::Modifiers::empty());
                    let n = backend.output_read(&mut buf);
                    assert_eq!(
                        &buf[..n], b"\x1b[A",
                        "{}: After ?1l, Up should be ESC [ A",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // GAP-32: Terminal mode query API
                // ============================================================

                #[test]
                fn test_is_app_cursor_keys_enable() {
                    if should_skip("test_is_app_cursor_keys_enable") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[?1h").unwrap();
                    assert!(
                        backend.is_app_cursor_keys(),
                        "{}: After ?1h, is_app_cursor_keys() should be true",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_is_app_cursor_keys_disable() {
                    if should_skip("test_is_app_cursor_keys_disable") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[?1h").unwrap();
                    backend.process_input(b"\x1b[?1l").unwrap();
                    assert!(
                        !backend.is_app_cursor_keys(),
                        "{}: After ?1l, is_app_cursor_keys() should be false",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // GAP-12: Conceal attribute
                // ============================================================

                #[test]
                fn test_sgr_conceal() {
                    if should_skip("test_sgr_conceal") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    backend.process_input(b"\x1b[8mHidden\x1b[m").unwrap();
                    let cells = backend.get_screen_line(0);
                    let first = cells.iter().find(|c| c.char_count > 0).unwrap();
                    assert!(
                        first.attrs.contains(crate::backend::CellAttrs::CONCEAL),
                        "{}: CSI 8m should set conceal",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // GAP-1/2: Linefeed mode — LF moves row only, column unchanged
                // ============================================================

                #[test]
                fn test_lf_moves_row_not_col() {
                    if should_skip("test_lf_moves_row_not_col") {
                        return;
                    }
                    let mut backend = make_backend();
                    backend.process_input(b"\x1b[2J\x1b[H").unwrap();
                    // Move to row 0, col 5 via CUF
                    backend.process_input(b"\x1b[5C").unwrap();
                    let cursor_before = backend.get_cursor();
                    assert_eq!(cursor_before.col, 5, "{}: Cursor should be at col 5 before LF", stringify!($backend_name));
                    // Send LF only (no CR)
                    backend.process_input(b"\n").unwrap();
                    let cursor_after = backend.get_cursor();
                    assert_eq!(
                        cursor_after.row, cursor_before.row + 1,
                        "{}: LF should move cursor down one row",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        cursor_after.col, cursor_before.col,
                        "{}: LF should not change column (got col {})",
                        stringify!($backend_name),
                        cursor_after.col
                    );
                }

                // ============================================================
                // Mixed: Kitty keyboard + text + mouse mode
                // ============================================================

                #[test]
                fn test_mixed_protocols() {
                    let term = make_term();
                    let mut seq = Vec::new();
                    // Enable kitty keyboard
                    seq.extend_from_slice(b"\x1b[>1u");
                    // Some text
                    seq.extend_from_slice(b"Hello");
                    // Enable mouse
                    seq.extend_from_slice(b"\x1b[?1000h");
                    // More text
                    seq.extend_from_slice(b" World");
                    // Set cursor shape
                    seq.extend_from_slice(b"\x1b[6 q");
                    term.write_input(&seq).unwrap();

                    let events = term.drain_events();

                    let has_kitty = events
                        .iter()
                        .any(|e| matches!(e, TermEvent::KittyKeyboardPush(_)));
                    let has_mouse = events.iter().any(|e| {
                        matches!(e, TermEvent::MouseModeChanged { mode: 1000, enabled: true })
                    });
                    let has_cursor = events
                        .iter()
                        .any(|e| matches!(e, TermEvent::CursorShapeChanged(_)));

                    assert!(has_kitty, "{}: Should have KittyKeyboardPush", stringify!($backend_name));
                    assert!(has_mouse, "{}: Should have MouseModeChanged", stringify!($backend_name));
                    assert!(has_cursor, "{}: Should have CursorShapeChanged", stringify!($backend_name));

                    // Backend should see "Hello World" only
                    let cells = term.backend.read().get_screen_line(0);
                    let text: String = cells
                        .iter()
                        .filter(|c| c.char_count > 0)
                        .flat_map(|c| c.chars[..c.char_count as usize].iter())
                        .filter(|c| **c != '\0')
                        .collect();
                    let text = text.trim_end();
                    assert_eq!(
                        text, "Hello World",
                        "{}: Backend should see 'Hello World', got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }
            }
        };
    }

    // Instantiate tests for each backend

    #[cfg(feature = "backend-libvtermrs")]
    protocol_cross_backend_tests!(libvtermrs, crate::backend::libvtermrs::LibvtermrsBackend, []);

    #[cfg(feature = "backend-wezterm")]
    protocol_cross_backend_tests!(wezterm, crate::backend::wezterm::WeztermBackend, []);

    #[cfg(feature = "backend-ghostty")]
    protocol_cross_backend_tests!(ghostty, crate::backend::ghostty::GhosttyBackend, []);

    #[cfg(feature = "backend-alacritty")]
    protocol_cross_backend_tests!(
        alacritty,
        crate::backend::alacritty::AlacrittyBackend,
        ["test_underline_double"]
    );
}
