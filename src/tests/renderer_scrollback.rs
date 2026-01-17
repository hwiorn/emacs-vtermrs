#![allow(dead_code)]

#[cfg(test)]
mod renderer_scrollback_tests {
    use crate::backend::{
        Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, VtBackend,
    };
    use crate::renderer::BatchRenderer;
    use crate::scrollback::ScrollbackLine;
    use crate::terminal_state::TerminalState;
    use anyhow::Result;

    const ROWS: u16 = 5;
    const COLS: u16 = 20;

    struct MockBackend {
        rows: u16,
        cols: u16,
        screen: Vec<Vec<Cell>>,
        cursor: CursorPos,
    }

    impl MockBackend {
        fn new_mock(rows: u16, cols: u16) -> Self {
            let screen = (0..rows)
                .map(|_| {
                    (0..cols)
                        .map(|_| Cell {
                            char: ' ',
                            width: 1,
                            fg: Color::Default,
                            bg: Color::Default,
                            attrs: CellAttrs::empty(),
                        })
                        .collect()
                })
                .collect();

            Self {
                rows,
                cols,
                screen,
                cursor: CursorPos { row: 0, col: 0 },
            }
        }

        fn set_line(&mut self, row: u16, text: &str) {
            for (col, ch) in text.chars().enumerate() {
                if col < self.cols as usize && (row as usize) < self.screen.len() {
                    self.screen[row as usize][col].char = ch;
                }
            }
        }
    }

    impl VtBackend for MockBackend {
        fn new(rows: u16, cols: u16) -> Result<Self> {
            Ok(Self::new_mock(rows, cols))
        }

        fn process_input(&mut self, _data: &[u8]) -> Result<()> {
            Ok(())
        }

        fn get_screen_cell(&self, row: u16, col: u16) -> Cell {
            if (row as usize) < self.screen.len() && (col as usize) < self.cols as usize {
                self.screen[row as usize][col as usize].clone()
            } else {
                Cell {
                    char: ' ',
                    width: 1,
                    fg: Color::Default,
                    bg: Color::Default,
                    attrs: CellAttrs::empty(),
                }
            }
        }

        fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
            self.rows = rows;
            self.cols = cols;
            Ok(())
        }

        fn get_cursor(&self) -> CursorPos {
            self.cursor
        }

        fn is_screen_eol(&self, _row: u16, _col: u16) -> bool {
            true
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

    fn create_scrollback_line(text: &str, cols: u16) -> ScrollbackLine {
        let mut cells: Vec<Cell> = text
            .chars()
            .map(|c| Cell {
                char: c,
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
            })
            .collect();

        while cells.len() < cols as usize {
            cells.push(Cell {
                char: ' ',
                width: 1,
                fg: Color::Default,
                bg: Color::Default,
                attrs: CellAttrs::empty(),
            });
        }

        ScrollbackLine {
            cells,
            wrapped: false,
        }
    }

    #[test]
    fn test_renderer_scrollback_state() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);
        let mut renderer = BatchRenderer::new();

        assert!(
            !renderer.is_alt_screen(),
            "Should not be in alt screen initially"
        );

        for i in 0..20 {
            let line = create_scrollback_line(&format!("line-{:03}", i), COLS);
            state.push_scrollback_line(line);
        }

        let sb_len = state.scrollback_len();
        assert_eq!(sb_len, 20, "Should have 20 scrollback lines");

        renderer.add_scrollback_pending(sb_len as i64);
    }

    #[test]
    fn test_renderer_multiple_updates() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);
        let mut renderer = BatchRenderer::new();

        let mut total_sb_events = 0i64;

        for cycle in 0..5 {
            for i in 0..10 {
                let line = create_scrollback_line(&format!("cycle{}-line{}", cycle, i), COLS);
                state.push_scrollback_line(line);
            }

            let delta = 10i64;
            if !renderer.is_alt_screen() {
                renderer.add_scrollback_pending(delta);
                total_sb_events += delta;
            }
        }

        let final_sb_len = state.scrollback_len();
        assert_eq!(final_sb_len, 50, "Should have 50 scrollback lines");
        assert_eq!(total_sb_events, 50, "Should have 50 total events");
    }

    #[test]
    fn test_renderer_resize() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);
        let mut renderer = BatchRenderer::new();

        for i in 0..20 {
            let line = create_scrollback_line(&format!("line-{:03}", i), COLS);
            state.push_scrollback_line(line);
        }

        let sb_len_before = state.scrollback_len();
        assert_eq!(sb_len_before, 20);

        let new_rows = ROWS + 5;
        state.resize(new_rows, COLS).unwrap();
        renderer.handle_resize(new_rows as i64);

        let sb_len_after = state.scrollback_len();
        assert_eq!(
            sb_len_after, 20,
            "Scrollback should be preserved after resize"
        );
    }

    #[test]
    fn test_renderer_alt_screen() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);
        let mut renderer = BatchRenderer::new();

        for i in 0..20 {
            let line = create_scrollback_line(&format!("line-{:03}", i), COLS);
            state.push_scrollback_line(line);
        }

        let sb_len = state.scrollback_len();
        renderer.add_scrollback_pending(sb_len as i64);

        let changed = renderer.set_alt_screen(true, ROWS as i64);
        assert!(changed, "Alt screen should have changed");
        assert!(renderer.is_alt_screen(), "Should be in alt screen");

        let changed = renderer.set_alt_screen(false, ROWS as i64);
        assert!(changed, "Alt screen should have changed back");
        assert!(!renderer.is_alt_screen(), "Should not be in alt screen");

        let sb_len_after = state.scrollback_len();
        assert_eq!(
            sb_len_after, 20,
            "Scrollback should be preserved after alt screen toggle"
        );
    }

    #[test]
    fn test_terminal_state_scrollback_access() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..10 {
            let line = create_scrollback_line(&format!("line-{:03}", i), COLS);
            state.push_scrollback_line(line);
        }

        assert_eq!(state.scrollback_len(), 10);
        assert_eq!(state.total_lines(), 10 + ROWS as usize);

        let cell = state.get_cell(-1, 0);
        assert_eq!(
            cell.char, 'l',
            "Most recent scrollback line should start with 'l'"
        );

        let cell = state.get_cell(-10, 0);
        assert_eq!(
            cell.char, 'l',
            "Oldest scrollback line should start with 'l'"
        );

        let cell = state.get_cell(0, 0);
        assert_eq!(cell.char, ' ', "Screen row 0 should be empty");
    }

    #[test]
    fn test_terminal_state_scrollback_ordering() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..5 {
            let line = create_scrollback_line(&format!("{}", i), COLS);
            state.push_scrollback_line(line);
        }

        assert_eq!(
            state.get_cell(-1, 0).char,
            '4',
            "row -1 should be most recent (4)"
        );
        assert_eq!(state.get_cell(-2, 0).char, '3', "row -2 should be 3");
        assert_eq!(state.get_cell(-3, 0).char, '2', "row -3 should be 2");
        assert_eq!(state.get_cell(-4, 0).char, '1', "row -4 should be 1");
        assert_eq!(
            state.get_cell(-5, 0).char,
            '0',
            "row -5 should be oldest (0)"
        );
    }

    #[test]
    fn test_terminal_state_get_rows_batch() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..3 {
            let line = create_scrollback_line(&format!("sb{}", i), COLS);
            state.push_scrollback_line(line);
        }

        let batch = state.get_rows_batch(-3, 2);
        assert_eq!(batch.len(), 5, "Should get 5 rows (-3 to 1)");

        assert_eq!(batch[0][0].char, 's', "row -3 should start with 's'");
        assert_eq!(batch[1][0].char, 's', "row -2 should start with 's'");
        assert_eq!(batch[2][0].char, 's', "row -1 should start with 's'");
        assert_eq!(batch[3][0].char, ' ', "row 0 should be empty");
        assert_eq!(batch[4][0].char, ' ', "row 1 should be empty");
    }
}
