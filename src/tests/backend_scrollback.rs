//! Tests for backend scrollback handling with large output
//!
//! These tests verify that scrollback works correctly when:
//! 1. Output exceeds backend's internal scrollback buffer
//! 2. Large amounts of data are processed at once
//! 3. Scrollback events are properly emitted

#![allow(dead_code)]

#[cfg(test)]
mod backend_scrollback_tests {
    use crate::backend::VtBackend;
    use crate::event::{create_event_channel, TermEvent};
    use crate::scrollback::ScrollbackLine;

    const ROWS: u16 = 24;
    const COLS: u16 = 80;

    fn generate_lines(num_lines: usize) -> Vec<u8> {
        let mut output = Vec::new();
        for i in 0..num_lines {
            output.extend_from_slice(format!("LINE-{:04}\r\n", i).as_bytes());
        }
        output
    }

    fn generate_scrollback_output(scrollback_lines: usize, rows: u16) -> Vec<u8> {
        generate_lines(scrollback_lines + rows as usize)
    }

    /// Extract scrollback lines from events, handling both Push and PushBatch
    fn extract_scrollback_lines(events: &[TermEvent]) -> Vec<&ScrollbackLine> {
        let mut lines = Vec::new();
        for event in events {
            match event {
                TermEvent::ScrollbackPush(line) => lines.push(line),
                TermEvent::ScrollbackPushBatch(batch) => {
                    for line in batch {
                        lines.push(line);
                    }
                }
                _ => {}
            }
        }
        lines
    }

    /// Count scrollback events (both Push and PushBatch)
    fn count_scrollback_lines(events: &[TermEvent]) -> usize {
        let mut count = 0;
        for event in events {
            match event {
                TermEvent::ScrollbackPush(_) => count += 1,
                TermEvent::ScrollbackPushBatch(batch) => count += batch.len(),
                _ => {}
            }
        }
        count
    }

    #[cfg(feature = "backend-libvterm")]
    mod libvterm_tests {
        use super::*;
        use crate::backend::libvterm::LibvtermBackend;

        #[test]
        fn test_libvterm_scrollback_events() {
            let mut backend = LibvtermBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            // Generate 50 lines of scrollback
            let output = generate_scrollback_output(50, ROWS);
            backend.process_input(&output).unwrap();

            // Collect scrollback events
            let events = event_channel.drain();
            let scrollback_pushes: Vec<_> = events
                .iter()
                .filter_map(|e| match e {
                    TermEvent::ScrollbackPush(line) => Some(line),
                    _ => None,
                })
                .collect();

            assert!(
                scrollback_pushes.len() >= 50,
                "Should have at least 50 ScrollbackPush events, got {}",
                scrollback_pushes.len()
            );

            let first_line: String = scrollback_pushes[0]
                .cells
                .iter()
                .map(|c| c.char())
                .collect::<String>()
                .trim()
                .to_string();
            assert!(
                first_line.starts_with("LINE-0000"),
                "First scrollback line should be LINE-0000, got '{}'",
                first_line
            );

            let line_49: String = scrollback_pushes[49]
                .cells
                .iter()
                .map(|c| c.char())
                .collect::<String>()
                .trim()
                .to_string();
            assert!(
                line_49.starts_with("LINE-0049"),
                "Line 49 should be LINE-0049, got '{}'",
                line_49
            );
        }

        #[test]
        fn test_libvterm_large_output() {
            let mut backend = LibvtermBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(500, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_count = events
                .iter()
                .filter(|e| matches!(e, TermEvent::ScrollbackPush(_)))
                .count();

            assert!(
                scrollback_count >= 500,
                "Should have at least 500 ScrollbackPush events, got {}",
                scrollback_count
            );
        }

        #[test]
        fn test_libvterm_scrollback_order() {
            let mut backend = LibvtermBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(100, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let lines: Vec<String> = events
                .iter()
                .filter_map(|e| match e {
                    TermEvent::ScrollbackPush(line) => {
                        Some(line.cells.iter().map(|c| c.char()).collect::<String>())
                    }
                    _ => None,
                })
                .collect();

            for (i, line) in lines.iter().take(100).enumerate() {
                let expected = format!("LINE-{:04}", i);
                assert!(
                    line.trim().starts_with(&expected),
                    "Line {} should start with '{}', got '{}'",
                    i,
                    expected,
                    line.trim()
                );
            }
        }
    }

    #[cfg(feature = "backend-wezterm")]
    mod wezterm_tests {
        use super::*;
        use crate::backend::wezterm::WeztermBackend;

        #[test]
        fn test_wezterm_scrollback_events() {
            let mut backend = WeztermBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(50, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_pushes = extract_scrollback_lines(&events);

            assert!(
                scrollback_pushes.len() >= 50,
                "Should have at least 50 scrollback lines, got {}",
                scrollback_pushes.len()
            );
        }

        #[test]
        fn test_wezterm_large_output() {
            let mut backend = WeztermBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(500, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_count = count_scrollback_lines(&events);

            assert!(
                scrollback_count >= 500,
                "Should have at least 500 scrollback lines, got {}",
                scrollback_count
            );
        }

        #[test]
        fn test_wezterm_scrollback_order() {
            let mut backend = WeztermBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(100, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_lines = extract_scrollback_lines(&events);
            let lines: Vec<String> = scrollback_lines
                .iter()
                .map(|line| line.cells.iter().map(|c| c.char()).collect::<String>())
                .collect();

            for (i, line) in lines.iter().take(100).enumerate() {
                let expected = format!("LINE-{:04}", i);
                assert!(
                    line.trim().starts_with(&expected),
                    "Line {} should start with '{}', got '{}'",
                    i,
                    expected,
                    line.trim()
                );
            }
        }

        #[test]
        fn test_wezterm_output_exceeds_internal_buffer() {
            let mut backend = WeztermBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(200, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_count = count_scrollback_lines(&events);

            assert!(
                scrollback_count >= 200,
                "Should capture at least 200 scrollback lines via events, got {}",
                scrollback_count
            );
        }
    }

    #[cfg(feature = "backend-ghostty")]
    mod ghostty_tests {
        use super::*;
        use crate::backend::ghostty::GhosttyBackend;

        #[test]
        fn test_ghostty_scrollback_events() {
            let mut backend = GhosttyBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(50, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_count = events
                .iter()
                .filter(|e| matches!(e, TermEvent::ScrollbackPush(_)))
                .count();

            assert!(
                scrollback_count >= 50,
                "Should have at least 50 ScrollbackPush events, got {}",
                scrollback_count
            );
        }

        #[test]
        fn test_ghostty_large_output() {
            let mut backend = GhosttyBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(500, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_count = events
                .iter()
                .filter(|e| matches!(e, TermEvent::ScrollbackPush(_)))
                .count();

            assert!(
                scrollback_count >= 500,
                "Should have at least 500 ScrollbackPush events, got {}",
                scrollback_count
            );
        }
    }

    #[cfg(feature = "backend-alacritty")]
    mod alacritty_tests {
        use super::*;
        use crate::backend::alacritty::AlacrittyBackend;

        #[test]
        fn test_alacritty_scrollback_events() {
            let mut backend = AlacrittyBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(50, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_count = count_scrollback_lines(&events);

            assert!(
                scrollback_count >= 50,
                "Should have at least 50 scrollback lines, got {}",
                scrollback_count
            );
        }

        #[test]
        fn test_alacritty_large_output() {
            let mut backend = AlacrittyBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(500, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_count = count_scrollback_lines(&events);

            assert!(
                scrollback_count >= 500,
                "Should have at least 500 scrollback lines, got {}",
                scrollback_count
            );
        }

        #[test]
        fn test_alacritty_scrollback_content() {
            let mut backend = AlacrittyBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            let output = generate_scrollback_output(100, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_lines = extract_scrollback_lines(&events);
            let lines: Vec<String> = scrollback_lines
                .iter()
                .map(|line| line.cells.iter().map(|c| c.char()).collect::<String>())
                .collect();

            assert!(!lines.is_empty(), "Should have scrollback lines");

            for line in lines.iter() {
                assert!(
                    line.trim().starts_with("LINE-"),
                    "Each line should start with 'LINE-', got '{}'",
                    line.trim()
                );
            }
        }
    }

    #[cfg(feature = "backend-libvterm")]
    mod integration_tests {
        use super::*;
        use crate::backend::libvterm::LibvtermBackend;
        use crate::term::Term;

        #[test]
        fn test_term_scrollback_integration() {
            let backend = LibvtermBackend::new(ROWS, COLS).unwrap();
            let term = Term::new(backend, ROWS, COLS).unwrap();

            let output = generate_scrollback_output(100, ROWS);
            term.write_input(&output).unwrap();

            let events = term.drain_events();
            for event in events {
                if let TermEvent::ScrollbackPush(line) = event {
                    term.push_scrollback(line);
                }
            }

            assert!(
                term.scrollback_len() >= 100,
                "Term.scrollback should have at least 100 lines, got {}",
                term.scrollback_len()
            );

            let sb_len = term.scrollback_len();
            if let Some(oldest) = term.get_scrollback_line(sb_len - 1) {
                let text: String = oldest.cells.iter().map(|c| c.char()).collect();
                assert!(
                    text.trim().starts_with("LINE-0000"),
                    "Oldest line (index {}) should be LINE-0000, got '{}'",
                    sb_len - 1,
                    text.trim()
                );
            }

            if let Some(newest) = term.get_scrollback_line(0) {
                let text: String = newest.cells.iter().map(|c| c.char()).collect();
                assert!(
                    text.trim().starts_with("LINE-009") || text.trim().starts_with("LINE-010"),
                    "Newest line should be LINE-009x or LINE-010x, got '{}'",
                    text.trim()
                );
            }
        }

        #[test]
        fn test_term_scrollback_large_output() {
            let backend = LibvtermBackend::new(ROWS, COLS).unwrap();
            let term = Term::new(backend, ROWS, COLS).unwrap();

            let output = generate_scrollback_output(5000, ROWS);
            term.write_input(&output).unwrap();

            let events = term.drain_events();
            for event in events {
                if let TermEvent::ScrollbackPush(line) = event {
                    term.push_scrollback(line);
                }
            }

            assert!(
                term.scrollback_len() >= 5000,
                "Term.scrollback should have at least 5000 lines, got {}",
                term.scrollback_len()
            );
        }
    }

    #[cfg(feature = "backend-libvtermrs")]
    mod libvtermrs_tests {
        use super::*;
        use crate::backend::libvtermrs::LibvtermrsBackend;

        #[test]
        fn test_libvtermrs_scrollback_events() {
            let mut backend = LibvtermrsBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            // Generate 50 lines of scrollback (50 + 24 rows = 74 lines)
            let output = generate_scrollback_output(50, ROWS);
            backend.process_input(&output).unwrap();

            let events = event_channel.drain();
            let scrollback_count = count_scrollback_lines(&events);

            assert!(
                scrollback_count >= 50,
                "Should have at least 50 scrollback events, got {}",
                scrollback_count
            );
        }

        #[test]
        fn test_libvtermrs_scrollback_events_simple() {
            // Minimal test: just newlines to trigger scroll
            let mut backend = LibvtermrsBackend::new(ROWS, COLS).unwrap();
            let event_channel = create_event_channel();
            backend.set_event_sender(event_channel.sender());

            // Fill screen then overflow by 10
            let mut data = Vec::new();
            for _ in 0..(ROWS + 10) {
                data.extend_from_slice(b"hello\r\n");
            }
            backend.process_input(&data).unwrap();

            let events = event_channel.drain();
            let scrollback_count = count_scrollback_lines(&events);
            eprintln!("libvtermrs simple scrollback: events={}, scrollback_count={}", events.len(), scrollback_count);
            for (i, e) in events.iter().enumerate() {
                match e {
                    TermEvent::ScrollbackPush(_) => eprintln!("  event[{}]: ScrollbackPush", i),
                    TermEvent::ScrollbackPushBatch(b) => eprintln!("  event[{}]: ScrollbackPushBatch({})", i, b.len()),
                    TermEvent::Damage { start_row, end_row } => eprintln!("  event[{}]: Damage({}-{})", i, start_row, end_row),
                    _ => eprintln!("  event[{}]: {:?}", i, std::mem::discriminant(e)),
                }
            }

            assert!(
                scrollback_count >= 10,
                "Should have at least 10 scrollback events, got {}",
                scrollback_count
            );
        }
    }
}
