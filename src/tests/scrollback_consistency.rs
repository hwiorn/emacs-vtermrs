#![allow(dead_code)]

#[cfg(test)]
mod scrollback_tests {
    use crate::backend::{
        Cell, CellAttrs, Color, CursorPos, DamageRegion, Modifiers, TermKey, VtBackend,
    };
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
                .map(|r| {
                    (0..cols)
                        .map(|c| Cell {
                            char: if r == 0 && c < 10 {
                                ('A' as u8 + c as u8) as char
                            } else {
                                ' '
                            },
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

    fn get_row_text(state: &TerminalState, row: i32) -> String {
        (0..COLS)
            .map(|col| {
                let cell = state.get_cell(row, col);
                if cell.char == '\0' {
                    ' '
                } else {
                    cell.char
                }
            })
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    #[test]
    fn test_scrollback_indexing() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..20 {
            let line = create_scrollback_line(&format!("line-{:03}", i), COLS);
            state.push_scrollback_line(line);
        }

        let sb_len = state.scrollback_len();
        assert_eq!(sb_len, 20, "Should have 20 scrollback lines");

        let recent = get_row_text(&state, -1);
        assert!(
            recent.starts_with("line-019"),
            "Most recent should be line-019, got '{}'",
            recent
        );

        let oldest = get_row_text(&state, -(sb_len as i32));
        assert!(
            oldest.starts_with("line-000"),
            "Oldest should be line-000, got '{}'",
            oldest
        );
    }

    #[test]
    fn test_scrollback_batch_consistency() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..10 {
            let line = create_scrollback_line(&format!("line-{:03}", i), COLS);
            state.push_scrollback_line(line);
        }

        let sb_len = state.scrollback_len();
        let batch = state.get_rows_batch(-(sb_len as i32), 0);

        assert_eq!(batch.len(), sb_len, "Batch should have {} rows", sb_len);

        for (i, row) in batch.iter().enumerate() {
            let text: String = row
                .iter()
                .map(|c| c.char)
                .collect::<String>()
                .trim_end()
                .to_string();
            let expected = format!("line-{:03}", i);
            assert!(
                text.starts_with(&expected),
                "Row {} should start with '{}', got '{}'",
                i,
                expected,
                text
            );
        }
    }

    #[test]
    fn test_scrollback_screen_boundary() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..5 {
            let line = create_scrollback_line(&format!("sb-{}", i), COLS);
            state.push_scrollback_line(line);
        }

        let batch = state.get_rows_batch(-5, 5);
        assert_eq!(batch.len(), 10, "Should get 10 rows (-5 to 4)");

        for i in 0..5 {
            let text: String = batch[i]
                .iter()
                .map(|c| c.char)
                .collect::<String>()
                .trim_end()
                .to_string();
            assert!(
                text.starts_with("sb-"),
                "Scrollback row {} should start with 'sb-', got '{}'",
                i,
                text
            );
        }

        let screen_row_0: String = batch[5]
            .iter()
            .map(|c| c.char)
            .collect::<String>()
            .trim_end()
            .to_string();
        assert!(
            screen_row_0.starts_with("ABCDEFGHIJ"),
            "Screen row 0 should have mock data, got '{}'",
            screen_row_0
        );
    }

    #[test]
    fn test_scrollback_index_stability() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..5 {
            let line = create_scrollback_line(&format!("batch1-{}", i), COLS);
            state.push_scrollback_line(line);
        }

        let oldest_before = get_row_text(&state, -(state.scrollback_len() as i32));
        assert!(
            oldest_before.starts_with("batch1-0"),
            "Oldest should be batch1-0"
        );

        for i in 0..3 {
            let line = create_scrollback_line(&format!("batch2-{}", i), COLS);
            state.push_scrollback_line(line);
        }

        let oldest_after = get_row_text(&state, -(state.scrollback_len() as i32));
        assert!(
            oldest_after.starts_with("batch1-0"),
            "Oldest should still be batch1-0 after adding more lines"
        );

        let newest = get_row_text(&state, -1);
        assert!(newest.starts_with("batch2-2"), "Newest should be batch2-2");
    }

    #[test]
    fn test_scrollback_order() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..10 {
            let line = create_scrollback_line(&format!("{}", i), COLS);
            state.push_scrollback_line(line);
        }

        let sb_len = state.scrollback_len();
        assert_eq!(sb_len, 10);

        for i in 0..10 {
            let row = -(sb_len as i32) + i as i32;
            let text = get_row_text(&state, row);
            let expected = format!("{}", i);
            assert!(
                text.starts_with(&expected),
                "Row {} should start with '{}', got '{}'",
                row,
                expected,
                text
            );
        }
    }

    #[test]
    fn test_scrollback_clear() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..10 {
            let line = create_scrollback_line(&format!("line-{}", i), COLS);
            state.push_scrollback_line(line);
        }

        assert_eq!(state.scrollback_len(), 10);

        state.clear_scrollback();
        assert_eq!(state.scrollback_len(), 0);

        let cell = state.get_cell(-1, 0);
        assert_eq!(
            cell.char, ' ',
            "After clear, negative rows should return empty cells"
        );
    }

    #[test]
    fn test_scrollback_pop() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 1000);

        for i in 0..5 {
            let line = create_scrollback_line(&format!("{}", i), COLS);
            state.push_scrollback_line(line);
        }

        assert_eq!(state.scrollback_len(), 5);

        let popped = state.pop_scrollback().unwrap();
        assert_eq!(
            popped.cells[0].char, '4',
            "Pop should return most recent (4)"
        );
        assert_eq!(state.scrollback_len(), 4);

        let popped = state.pop_scrollback().unwrap();
        assert_eq!(
            popped.cells[0].char, '3',
            "Pop should return next most recent (3)"
        );
        assert_eq!(state.scrollback_len(), 3);
    }

    #[test]
    fn test_scrollback_capacity() {
        let backend = Box::new(MockBackend::new_mock(ROWS, COLS));
        let mut state = TerminalState::new(backend, 100);

        for i in 0..150 {
            let line = create_scrollback_line(&format!("{:03}", i), COLS);
            state.push_scrollback_line(line);
        }

        let sb_len = state.scrollback_len();
        assert!(
            sb_len <= 100,
            "Scrollback should not exceed capacity, got {}",
            sb_len
        );

        let oldest = get_row_text(&state, -(sb_len as i32));
        assert!(
            !oldest.starts_with("000"),
            "Oldest lines should have been evicted"
        );
    }
}
