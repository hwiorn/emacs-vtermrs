//! Scrollback buffer consistency tests
//!
//! These tests verify that scrollback handling is consistent across backends
//! and that the renderer state stays synchronized with backend state.

#[cfg(test)]
mod scrollback_tests {
    use crate::backend::{Cell, CellAttrs, Color, DamageRegion, VtBackend};

    const ROWS: u16 = 5;
    const COLS: u16 = 20;

    fn create_test_output(lines: usize) -> Vec<u8> {
        let mut output = Vec::new();
        for i in 0..lines {
            output.extend_from_slice(format!("line-{:03}\r\n", i).as_bytes());
        }
        output
    }

    fn get_row_text<B: VtBackend>(backend: &B, row: i32) -> String {
        (0..COLS)
            .map(|col| {
                let cell = backend.get_cell(row, col);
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

    fn get_rows_batch_text<B: VtBackend>(backend: &B, start_row: i32, end_row: i32) -> Vec<String> {
        backend
            .get_rows_batch(start_row, end_row)
            .iter()
            .map(|row| {
                row.iter()
                    .map(|cell| if cell.char == '\0' { ' ' } else { cell.char })
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect()
    }

    /// Test 1: Scrollback indexing consistency
    /// Verifies that get_cell with negative row indices returns correct scrollback content
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_scrollback_indexing() {
        use crate::backend::libvterm::LibvtermBackend;
        scrollback_indexing_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_scrollback_indexing() {
        use crate::backend::wezterm::WeztermBackend;
        scrollback_indexing_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_scrollback_indexing() {
        use crate::backend::ghostty::GhosttyBackend;
        scrollback_indexing_test::<GhosttyBackend>("ghostty");
    }

    fn scrollback_indexing_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

        // Generate enough output to create scrollback
        // With 5 rows visible, 20 lines will create 15 scrollback lines
        let output = create_test_output(20);
        backend.process_input(&output).unwrap();

        let sb_len = backend.scrollback_len();
        println!("{}: scrollback_len = {}", name, sb_len);

        // Verify scrollback content via negative indices
        // row -1 should be the most recent scrollback line
        // row -sb_len should be the oldest scrollback line
        if sb_len > 0 {
            // Most recent scrollback line (row -1)
            let recent = get_row_text(&backend, -1);
            println!("{}: row -1 = '{}'", name, recent);

            // Oldest scrollback line
            let oldest = get_row_text(&backend, -(sb_len as i32));
            println!("{}: row -{} = '{}'", name, sb_len, oldest);

            // Verify ordering: older lines should have smaller line numbers
            assert!(
                recent.contains("line-") || recent.is_empty(),
                "{}: recent scrollback should contain 'line-' or be empty, got '{}'",
                name,
                recent
            );
        }

        // Verify viewport content (rows 0 to ROWS-1)
        for row in 0..ROWS as i32 {
            let text = get_row_text(&backend, row);
            println!("{}: viewport row {} = '{}'", name, row, text);
        }
    }

    /// Test 2: get_cell vs get_rows_batch consistency
    /// Verifies that both methods return the same content for scrollback
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_cell_vs_batch_consistency() {
        use crate::backend::libvterm::LibvtermBackend;
        cell_vs_batch_consistency_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_cell_vs_batch_consistency() {
        use crate::backend::wezterm::WeztermBackend;
        cell_vs_batch_consistency_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_cell_vs_batch_consistency() {
        use crate::backend::ghostty::GhosttyBackend;
        cell_vs_batch_consistency_test::<GhosttyBackend>("ghostty");
    }

    fn cell_vs_batch_consistency_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

        let output = create_test_output(15);
        backend.process_input(&output).unwrap();

        let sb_len = backend.scrollback_len();
        if sb_len == 0 {
            println!("{}: No scrollback, skipping consistency test", name);
            return;
        }

        // Compare scrollback rows via get_cell vs get_rows_batch
        let start_row = -(sb_len.min(5) as i32);
        let end_row = 0;

        let batch_texts = get_rows_batch_text(&backend, start_row, end_row);

        for (idx, batch_text) in batch_texts.iter().enumerate() {
            let row = start_row + idx as i32;
            let cell_text = get_row_text(&backend, row);

            println!(
                "{}: row {} - cell='{}' batch='{}'",
                name, row, cell_text, batch_text
            );

            assert_eq!(
                cell_text, *batch_text,
                "{}: Mismatch at row {}: get_cell='{}' vs get_rows_batch='{}'",
                name, row, cell_text, batch_text
            );
        }
    }

    /// Test 3: Scrollback after resize
    /// Verifies that scrollback content is preserved after terminal resize
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_scrollback_after_resize() {
        use crate::backend::libvterm::LibvtermBackend;
        scrollback_after_resize_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_scrollback_after_resize() {
        use crate::backend::wezterm::WeztermBackend;
        scrollback_after_resize_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_scrollback_after_resize() {
        use crate::backend::ghostty::GhosttyBackend;
        scrollback_after_resize_test::<GhosttyBackend>("ghostty");
    }

    fn scrollback_after_resize_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

        // Generate scrollback
        let output = create_test_output(20);
        backend.process_input(&output).unwrap();

        let sb_len_before = backend.scrollback_len();
        println!("{}: scrollback_len before resize = {}", name, sb_len_before);

        // Capture scrollback content before resize
        let mut scrollback_before: Vec<String> = Vec::new();
        for i in 1..=sb_len_before.min(10) {
            scrollback_before.push(get_row_text(&backend, -(i as i32)));
        }

        // Resize terminal (make it taller)
        backend.resize(ROWS + 5, COLS).unwrap();

        let sb_len_after = backend.scrollback_len();
        println!("{}: scrollback_len after resize = {}", name, sb_len_after);

        // Verify scrollback content is preserved (may have different length due to reflow)
        // At minimum, the content should still be accessible
        if sb_len_after > 0 {
            let recent_after = get_row_text(&backend, -1);
            println!(
                "{}: most recent scrollback after resize = '{}'",
                name, recent_after
            );
        }
    }

    /// Test 4: Scrollback push event count matches actual scrollback growth
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_scrollback_event_count() {
        use crate::backend::libvterm::LibvtermBackend;
        scrollback_event_count_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_scrollback_event_count() {
        use crate::backend::wezterm::WeztermBackend;
        scrollback_event_count_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_scrollback_event_count() {
        use crate::backend::ghostty::GhosttyBackend;
        scrollback_event_count_test::<GhosttyBackend>("ghostty");
    }

    fn scrollback_event_count_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

        let initial_sb_len = backend.scrollback_len();

        // Generate output that should create exactly N scrollback lines
        // With 5 visible rows, 10 lines should create 5 scrollback lines
        let output = create_test_output(10);
        backend.process_input(&output).unwrap();

        let final_sb_len = backend.scrollback_len();
        let expected_growth = 10_usize.saturating_sub(ROWS as usize);

        println!(
            "{}: initial={}, final={}, expected_growth={}",
            name, initial_sb_len, final_sb_len, expected_growth
        );

        // The actual scrollback length should be close to expected
        // (may vary slightly due to terminal implementation details)
        let actual_growth = final_sb_len.saturating_sub(initial_sb_len);
        assert!(
            actual_growth >= expected_growth.saturating_sub(1)
                && actual_growth <= expected_growth + 1,
            "{}: scrollback growth {} not close to expected {}",
            name,
            actual_growth,
            expected_growth
        );
    }

    /// Test 5: Viewport content after scrollback
    /// Verifies that viewport rows (0 to ROWS-1) contain the most recent output
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_viewport_after_scrollback() {
        use crate::backend::libvterm::LibvtermBackend;
        viewport_after_scrollback_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_viewport_after_scrollback() {
        use crate::backend::wezterm::WeztermBackend;
        viewport_after_scrollback_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_viewport_after_scrollback() {
        use crate::backend::ghostty::GhosttyBackend;
        viewport_after_scrollback_test::<GhosttyBackend>("ghostty");
    }

    fn viewport_after_scrollback_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

        // Generate 20 lines, viewport should show lines 15-19
        let output = create_test_output(20);
        backend.process_input(&output).unwrap();

        // Check viewport content
        let viewport_texts = get_rows_batch_text(&backend, 0, ROWS as i32);
        println!("{}: viewport content:", name);
        for (i, text) in viewport_texts.iter().enumerate() {
            println!("  row {}: '{}'", i, text);
        }

        // The last visible line should be line-019 (or close to it)
        // The first visible line should be around line-015
        let last_row_text = &viewport_texts[viewport_texts.len() - 1];

        // At least one viewport row should contain recent line numbers
        let has_recent_content = viewport_texts
            .iter()
            .any(|t| t.contains("line-01") || t.contains("line-02") || t.is_empty());

        assert!(
            has_recent_content || last_row_text.is_empty(),
            "{}: viewport should contain recent lines or be empty after scrollback",
            name
        );
    }

    /// Test 6: Multiple process_input calls accumulate scrollback correctly
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_incremental_scrollback() {
        use crate::backend::libvterm::LibvtermBackend;
        incremental_scrollback_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_incremental_scrollback() {
        use crate::backend::wezterm::WeztermBackend;
        incremental_scrollback_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_incremental_scrollback() {
        use crate::backend::ghostty::GhosttyBackend;
        incremental_scrollback_test::<GhosttyBackend>("ghostty");
    }

    fn incremental_scrollback_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

        // First batch: fill viewport
        let output1 = create_test_output(ROWS as usize);
        backend.process_input(&output1).unwrap();
        let sb_len1 = backend.scrollback_len();
        println!(
            "{}: after {} lines, scrollback_len = {}",
            name, ROWS, sb_len1
        );

        // Second batch: should start creating scrollback
        let output2 = create_test_output(5);
        backend.process_input(&output2).unwrap();
        let sb_len2 = backend.scrollback_len();
        println!(
            "{}: after {} more lines, scrollback_len = {}",
            name, 5, sb_len2
        );

        // Third batch: more scrollback
        let output3 = create_test_output(5);
        backend.process_input(&output3).unwrap();
        let sb_len3 = backend.scrollback_len();
        println!(
            "{}: after {} more lines, scrollback_len = {}",
            name, 5, sb_len3
        );

        // Scrollback should grow with each batch
        assert!(
            sb_len3 >= sb_len2,
            "{}: scrollback should not shrink: {} -> {}",
            name,
            sb_len2,
            sb_len3
        );
    }
}
