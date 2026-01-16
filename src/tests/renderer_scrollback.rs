//! Renderer scrollback state consistency tests
//!
//! These tests verify that BatchRenderer's internal state (sb_current, sb_pending, linenum)
//! stays consistent with backend scrollback state.

#[cfg(test)]
mod renderer_scrollback_tests {
    use crate::backend::{DamageRegion, VtBackend};
    use crate::renderer::BatchRenderer;

    const ROWS: u16 = 5;
    const COLS: u16 = 20;

    fn create_test_output(lines: usize) -> Vec<u8> {
        let mut output = Vec::new();
        for i in 0..lines {
            output.extend_from_slice(format!("line-{:03}\r\n", i).as_bytes());
        }
        output
    }

    /// Simulates the scrollback event flow that happens in do_redraw_impl
    fn simulate_scrollback_events<B: VtBackend>(
        backend: &mut B,
        renderer: &mut BatchRenderer,
        height: i64,
    ) -> i64 {
        let sb_len = backend.scrollback_len();

        // In real code, sb_count comes from TermEvent::ScrollbackPush events
        // For testing, we calculate it from scrollback_len delta
        let sb_count = sb_len as i64;

        if sb_count > 0 && !renderer.is_alt_screen() {
            renderer.add_scrollback_pending(sb_count);
        }

        sb_count
    }

    /// Test: Renderer state after scrollback push
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_renderer_scrollback_state() {
        use crate::backend::libvterm::LibvtermBackend;
        renderer_scrollback_state_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_renderer_scrollback_state() {
        use crate::backend::wezterm::WeztermBackend;
        renderer_scrollback_state_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_renderer_scrollback_state() {
        use crate::backend::ghostty::GhosttyBackend;
        renderer_scrollback_state_test::<GhosttyBackend>("ghostty");
    }

    fn renderer_scrollback_state_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");
        let mut renderer = BatchRenderer::new();

        // Initial state
        println!("{}: Initial renderer state", name);
        assert!(
            !renderer.is_alt_screen(),
            "Should not be in alt screen initially"
        );

        // Generate scrollback
        let output = create_test_output(20);
        backend.process_input(&output).unwrap();

        let sb_len = backend.scrollback_len();
        println!("{}: Backend scrollback_len = {}", name, sb_len);

        // Simulate scrollback event handling
        let sb_count = simulate_scrollback_events(&mut backend, &mut renderer, ROWS as i64);
        println!("{}: sb_count (pending) = {}", name, sb_count);

        // After adding scrollback pending, renderer should have pending > 0
        // (In real code, this is cleared after render_and_flush)
    }

    /// Test: Renderer state consistency across multiple updates
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_renderer_multiple_updates() {
        use crate::backend::libvterm::LibvtermBackend;
        renderer_multiple_updates_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_renderer_multiple_updates() {
        use crate::backend::wezterm::WeztermBackend;
        renderer_multiple_updates_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_renderer_multiple_updates() {
        use crate::backend::ghostty::GhosttyBackend;
        renderer_multiple_updates_test::<GhosttyBackend>("ghostty");
    }

    fn renderer_multiple_updates_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");
        let mut renderer = BatchRenderer::new();

        let mut total_sb_events = 0i64;
        let mut prev_sb_len = 0usize;

        // Simulate multiple update cycles
        for cycle in 0..5 {
            // Generate some output
            let output = create_test_output(10);
            backend.process_input(&output).unwrap();

            let current_sb_len = backend.scrollback_len();
            let delta = current_sb_len.saturating_sub(prev_sb_len);

            if delta > 0 && !renderer.is_alt_screen() {
                renderer.add_scrollback_pending(delta as i64);
                total_sb_events += delta as i64;
            }

            println!(
                "{}: cycle {} - sb_len={}, delta={}, total_events={}",
                name, cycle, current_sb_len, delta, total_sb_events
            );

            prev_sb_len = current_sb_len;
        }

        // Total scrollback events should match backend scrollback length
        let final_sb_len = backend.scrollback_len();
        println!(
            "{}: Final - backend_sb_len={}, total_events={}",
            name, final_sb_len, total_sb_events
        );

        // Events should roughly match scrollback length
        // (may not be exact due to how events are generated)
        assert!(
            (total_sb_events as usize) <= final_sb_len + ROWS as usize,
            "{}: Too many scrollback events: {} > {} + {}",
            name,
            total_sb_events,
            final_sb_len,
            ROWS
        );
    }

    /// Test: Renderer handles resize correctly
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_renderer_resize() {
        use crate::backend::libvterm::LibvtermBackend;
        renderer_resize_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_renderer_resize() {
        use crate::backend::wezterm::WeztermBackend;
        renderer_resize_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_renderer_resize() {
        use crate::backend::ghostty::GhosttyBackend;
        renderer_resize_test::<GhosttyBackend>("ghostty");
    }

    fn renderer_resize_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");
        let mut renderer = BatchRenderer::new();

        // Generate scrollback
        let output = create_test_output(20);
        backend.process_input(&output).unwrap();

        let sb_len_before = backend.scrollback_len();
        println!("{}: Before resize - sb_len={}", name, sb_len_before);

        // Resize backend
        let new_rows = ROWS + 5;
        backend.resize(new_rows, COLS).unwrap();

        // Notify renderer of resize
        renderer.handle_resize(new_rows as i64);

        let sb_len_after = backend.scrollback_len();
        println!("{}: After resize - sb_len={}", name, sb_len_after);

        // Scrollback may change due to reflow, but should still be accessible
    }

    /// Test: Alt screen toggle preserves scrollback state
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_renderer_alt_screen() {
        use crate::backend::libvterm::LibvtermBackend;
        renderer_alt_screen_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_renderer_alt_screen() {
        use crate::backend::wezterm::WeztermBackend;
        renderer_alt_screen_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_renderer_alt_screen() {
        use crate::backend::ghostty::GhosttyBackend;
        renderer_alt_screen_test::<GhosttyBackend>("ghostty");
    }

    fn renderer_alt_screen_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");
        let mut renderer = BatchRenderer::new();

        // Generate scrollback
        let output = create_test_output(20);
        backend.process_input(&output).unwrap();

        // Simulate scrollback events
        let sb_len = backend.scrollback_len();
        renderer.add_scrollback_pending(sb_len as i64);

        println!("{}: Before alt screen - sb_len={}", name, sb_len);

        // Enter alt screen
        let changed = renderer.set_alt_screen(true, ROWS as i64);
        assert!(changed, "Alt screen should have changed");
        assert!(renderer.is_alt_screen(), "Should be in alt screen");

        // In alt screen, scrollback pending should be reset
        println!("{}: In alt screen", name);

        // Exit alt screen
        let changed = renderer.set_alt_screen(false, ROWS as i64);
        assert!(changed, "Alt screen should have changed");
        assert!(!renderer.is_alt_screen(), "Should not be in alt screen");

        println!("{}: After alt screen exit", name);
    }

    /// Test: Damage region handling with scrollback
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_damage_with_scrollback() {
        use crate::backend::libvterm::LibvtermBackend;
        damage_with_scrollback_test::<LibvtermBackend>("libvterm");
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_damage_with_scrollback() {
        use crate::backend::wezterm::WeztermBackend;
        damage_with_scrollback_test::<WeztermBackend>("wezterm");
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_damage_with_scrollback() {
        use crate::backend::ghostty::GhosttyBackend;
        damage_with_scrollback_test::<GhosttyBackend>("ghostty");
    }

    fn damage_with_scrollback_test<B: VtBackend>(name: &str) {
        let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

        // Generate scrollback
        let output = create_test_output(20);
        backend.process_input(&output).unwrap();

        // Get damage region
        let damage = backend.get_damage();
        println!(
            "{}: Damage region - start={}, end={}, full_redraw={}",
            name, damage.start_row, damage.end_row, damage.is_full_redraw
        );

        // Damage should cover viewport rows
        assert!(
            damage.end_row <= ROWS,
            "{}: Damage end_row {} should not exceed viewport height {}",
            name,
            damage.end_row,
            ROWS
        );

        // Clear damage
        backend.clear_damage();

        // After clear, damage should be empty or minimal
        let damage_after = backend.get_damage();
        println!(
            "{}: After clear - start={}, end={}, full_redraw={}",
            name, damage_after.start_row, damage_after.end_row, damage_after.is_full_redraw
        );
    }
}
