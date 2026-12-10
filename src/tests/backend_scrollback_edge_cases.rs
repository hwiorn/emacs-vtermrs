//! Deep scrollback management & backend regression test suite inspired by
//! `dakra/ghostel` (`ghostel-render-test.el`, `ghostel-scroll-test.el`) and
//! `rwc9u/emacs-libgterm`.
//!
//! Every scenario runs identically across all 4 VT backends:
//! `libvtermrs`, `wezterm`, `ghostty`, and `alacritty`.

#[cfg(test)]
mod scrollback_edge_cases {
    use crate::backend::{CellAttrs, Color, VtBackend};
    use crate::event::{create_event_channel, EventSender, TermEvent};
    use crate::scrollback::ScrollbackLine;

    trait EdgeTestBackend: VtBackend {
        fn attach_events(&mut self, tx: EventSender);
    }

    #[cfg(feature = "backend-libvtermrs")]
    impl EdgeTestBackend for crate::backend::libvtermrs::LibvtermrsBackend {
        fn attach_events(&mut self, tx: EventSender) {
            self.set_event_sender(tx);
        }
    }

    #[cfg(feature = "backend-wezterm")]
    impl EdgeTestBackend for crate::backend::wezterm::WeztermBackend {
        fn attach_events(&mut self, tx: EventSender) {
            self.set_event_sender(tx);
        }
    }

    #[cfg(feature = "backend-ghostty")]
    impl EdgeTestBackend for crate::backend::ghostty::GhosttyBackend {
        fn attach_events(&mut self, tx: EventSender) {
            self.set_event_sender(tx);
        }
    }

    #[cfg(feature = "backend-alacritty")]
    impl EdgeTestBackend for crate::backend::alacritty::AlacrittyBackend {
        fn attach_events(&mut self, tx: EventSender) {
            self.set_event_sender(tx);
        }
    }

    fn drain_scrollback_lines(events: &[TermEvent]) -> Vec<ScrollbackLine> {
        let mut out = Vec::new();
        for ev in events {
            match ev {
                TermEvent::ScrollbackPush(line) => out.push(line.clone()),
                TermEvent::ScrollbackPushBatch(batch) => out.extend(batch.iter().cloned()),
                _ => {}
            }
        }
        out
    }

    fn line_to_string(line: &ScrollbackLine) -> String {
        let s: String = line
            .cells
            .iter()
            .filter(|c| c.width > 0)
            .map(|c| {
                let ch = c.char();
                if ch == '\0' { ' ' } else { ch }
            })
            .collect();
        s.trim_end().to_string()
    }

    fn drain_scrollback_strings(events: &[TermEvent]) -> Vec<String> {
        drain_scrollback_lines(events)
            .iter()
            .map(line_to_string)
            .collect()
    }

    fn write_numbered_lines<B: EdgeTestBackend>(b: &mut B, prefix: &str, count: usize) {
        let mut data = String::new();
        for i in 0..count {
            data.push_str(&format!("{}-{:04}\r\n", prefix, i));
        }
        b.process_input(data.as_bytes()).unwrap();
    }

    /// 1. DECSTBM sub-region scrolling (\x1b[2;9r) must NOT push lines to scrollback.
    /// Inspired by `ghostel-test-region-scroll-keeps-materialized-scrollback`.
    fn run_decstbm_subregion_does_not_pollute_scrollback<B: EdgeTestBackend>() {
        let mut b = B::new(10, 40).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        // Set scroll region to rows 2..9 (1-based) — leaving row 1 and row 10 fixed.
        b.process_input(b"\x1b[2;9r\x1b[2;1H").unwrap();
        for i in 0..30 {
            b.process_input(format!("REGION-{:02}\r\n", i).as_bytes())
                .unwrap();
        }
        let sb = drain_scrollback_strings(&ch.drain());
        assert!(
            sb.is_empty(),
            "DECSTBM sub-region scrolling must NOT emit scrollback lines, got {} lines: {:?}",
            sb.len(),
            &sb[..sb.len().min(5)]
        );

        // Reset scroll region to full screen (\x1b[r) and verify normal scrollback works again.
        b.process_input(b"\x1b[r\x1b[10;1H").unwrap();
        write_numbered_lines(&mut b, "FULL", 20);
        let sb_after = drain_scrollback_strings(&ch.drain());
        assert!(
            sb_after.len() >= 10,
            "Full-screen scrolling after resetting DECSTBM must emit scrollback, got {}",
            sb_after.len()
        );
    }

    /// 2. CSI 3 J (erase scrollback) followed by refilling to the SAME count must capture new lines.
    /// Inspired by `ghostel-test-scrollback-csi3j-then-refill` and `scrollback-csi3j-refill-same-count`.
    fn run_csi3j_clear_then_refill_same_count<B: EdgeTestBackend>() {
        let mut b = B::new(10, 40).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        write_numbered_lines(&mut b, "OLD", 25);
        let sb1 = drain_scrollback_strings(&ch.drain());
        assert!(sb1.len() >= 15);

        // Clear scrollback + screen
        b.process_input(b"\x1b[3J\x1b[2J\x1b[H").unwrap();
        let _ = ch.drain();

        // Refill with the EXACT same number of lines (25)
        write_numbered_lines(&mut b, "NEW", 25);
        let sb2 = drain_scrollback_strings(&ch.drain());
        assert!(
            sb2.len() >= 15,
            "After CSI 3 J, refilling same count must still emit scrollback (got {})",
            sb2.len()
        );
        assert!(
            sb2.iter().any(|l| l.starts_with("NEW-0000")),
            "Refilled scrollback must contain NEW-0000, got {:?}",
            &sb2[..sb2.len().min(5)]
        );
    }

    /// 3. Full terminal reset (RIS: ESC c) followed by new output must continue capturing scrollback.
    /// Inspired by `ghostel-test-full-reset-clears-everything`.
    fn run_full_reset_ris_then_scrollback<B: EdgeTestBackend>() {
        let mut b = B::new(10, 40).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        write_numbered_lines(&mut b, "PRE", 25);
        let _ = ch.drain();

        // Full reset (RIS)
        b.process_input(b"\x1bc").unwrap();
        let _ = ch.drain();

        // Write new lines after RIS
        write_numbered_lines(&mut b, "POST", 25);
        let sb = drain_scrollback_strings(&ch.drain());
        assert!(
            sb.len() >= 15,
            "Scrollback must still be captured after RIS (\\x1bc), got {}",
            sb.len()
        );
        assert!(
            sb.iter().any(|l| l.starts_with("POST-0000")),
            "Scrollback after RIS must contain POST-0000, got {:?}",
            &sb[..sb.len().min(5)]
        );
    }

    /// 4. Bulk single-call output exceeding 10,000 lines must not stall or lose tail lines.
    /// Inspired by `ghostel-test-scrollback-eviction-bulk`.
    fn run_scrollback_bulk_single_burst<B: EdgeTestBackend>() {
        let mut b = B::new(10, 40).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        let mut bulk = String::with_capacity(120_000);
        for i in 0..10_200 {
            bulk.push_str(&format!("BULK-{:05}\r\n", i));
        }
        b.process_input(bulk.as_bytes()).unwrap();

        let sb = drain_scrollback_strings(&ch.drain());
        assert!(
            sb.len() >= 10_000,
            "Bulk burst of 10,200 lines must capture >= 10,000 scrollback lines, got {}",
            sb.len()
        );
        assert!(
            sb.last().map(|s| s.starts_with("BULK-101")).unwrap_or(false),
            "Last scrollback line in bulk burst should be near BULK-101xx, got {:?}",
            sb.last()
        );
    }

    /// 5. Wide characters (Korean/CJK) + SGR colors/attrs preserved accurately in scrollback.
    fn run_scrollback_preserves_wide_chars_and_colors<B: EdgeTestBackend>() {
        let mut b = B::new(5, 40).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        // Write colored Korean line on row 0, then push it into scrollback
        b.process_input("\x1b[1;38;2;12;34;56m한글ABC\x1b[0m\r\n".as_bytes())
            .unwrap();
        write_numbered_lines(&mut b, "PAD", 10);

        let lines = drain_scrollback_lines(&ch.drain());
        assert!(!lines.is_empty());
        let first = &lines[0];
        assert_eq!(line_to_string(first), "한글ABC");
        assert_eq!(first.cells[0].char(), '한');
        assert_eq!(first.cells[0].width, 2);
        assert_eq!(first.cells[1].width, 0, "scrollback wide-char continuation must have width 0");
        assert_eq!(first.cells[2].char(), '글');
        assert_eq!(first.cells[2].width, 2);
        assert_eq!(first.cells[3].width, 0);
        assert_eq!(first.cells[4].char(), 'A');
        assert_eq!(first.cells[4].width, 1);
        assert!(first.cells[0].attrs.contains(CellAttrs::BOLD));
        assert_eq!(first.cells[0].fg, Color::Rgb(12, 34, 56));
    }

    /// 6. Resize grow (10->25) & shrink (25->10) with existing scrollback must keep
    /// screen writable past old height AND continue capturing subsequent scrollback cleanly.
    /// Catches libvterm-rs `on_resize` not propagating to VTermScreen + stale scrollback counters.
    fn run_resize_grow_and_shrink_with_scrollback<B: EdgeTestBackend>() {
        let mut b = B::new(10, 40).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        write_numbered_lines(&mut b, "INIT", 25);
        let _ = ch.drain();

        // Grow height from 10 to 25 and write to row 20 (past old height 10!)
        b.resize(25, 80).unwrap();
        b.process_input(b"\x1b[21;1HROW20_VISIBLE\r\n").unwrap();
        let row20: String = b
            .get_screen_line(20)
            .iter()
            .filter(|c| c.width > 0)
            .map(|c| {
                let ch = c.char();
                if ch == '\0' { ' ' } else { ch }
            })
            .collect();
        assert!(
            row20.trim_end().starts_with("ROW20_VISIBLE"),
            "After growing 10->25, row 20 must be readable, got {:?}",
            row20.trim_end()
        );

        // Shrink back to 10x40 and push new scrollback lines
        b.resize(10, 40).unwrap();
        let _ = ch.drain();
        write_numbered_lines(&mut b, "AFTER", 20);
        let sb = drain_scrollback_strings(&ch.drain());
        assert!(
            sb.iter().any(|l| l.starts_with("AFTER-0000")),
            "Scrollback after grow+shrink resize must capture AFTER-0000, got {:?}",
            &sb[..sb.len().min(5)]
        );
    }

    /// 7. Alt-screen mode (?1049, universal across all 4 backends) must never push alt content
    /// into scrollback and never duplicate primary scrollback on exit.
    fn run_alt_screen_all_modes_no_scrollback_leak<B: EdgeTestBackend>() {
        let mut b = B::new(10, 40).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        write_numbered_lines(&mut b, "PRI", 20);
        let _ = ch.drain();

        b.process_input(b"\x1b[?1049h").unwrap();
        assert!(b.is_alt_screen());
        // Flood alt screen with 30 lines
        write_numbered_lines(&mut b, "ALTFLOOD", 30);
        let sb_alt = drain_scrollback_strings(&ch.drain());
        assert!(
            sb_alt.is_empty(),
            "Alt screen output must NOT emit scrollback, got {} lines",
            sb_alt.len()
        );

        b.process_input(b"\x1b[?1049l").unwrap();
        assert!(!b.is_alt_screen());
        let sb_exit = drain_scrollback_strings(&ch.drain());
        assert!(
            sb_exit.is_empty(),
            "Exiting alt screen must NOT duplicate primary scrollback, got {} lines",
            sb_exit.len()
        );
    }

    /// Legacy alt-screen modes (?47, ?1047) supported by libvtermrs, wezterm, and ghostty
    /// (alacritty_terminal 0.26 only maps ?1049).
    fn run_legacy_alt_screen_modes_no_scrollback_leak<B: EdgeTestBackend>() {
        let mut b = B::new(10, 40).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        write_numbered_lines(&mut b, "PRI", 20);
        let _ = ch.drain();

        for (enter, exit) in [
            (&b"\x1b[?47h"[..], &b"\x1b[?47l"[..]),
            (&b"\x1b[?1047h"[..], &b"\x1b[?1047l"[..]),
        ] {
            b.process_input(enter).unwrap();
            assert!(b.is_alt_screen());
            write_numbered_lines(&mut b, "ALTFLOOD", 25);
            assert!(drain_scrollback_strings(&ch.drain()).is_empty());
            b.process_input(exit).unwrap();
            assert!(!b.is_alt_screen());
            assert!(drain_scrollback_strings(&ch.drain()).is_empty());
        }
    }

    /// 8. CSI 2 J (clear visible screen) followed by new output must keep capturing scrollback.
    fn run_csi2j_clear_screen_keeps_scrollback_working<B: EdgeTestBackend>() {
        let mut b = B::new(10, 40).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        write_numbered_lines(&mut b, "BEFORE", 20);
        let sb1 = drain_scrollback_strings(&ch.drain());
        assert!(sb1.len() >= 10);

        b.process_input(b"\x1b[2J\x1b[H").unwrap();
        let _ = ch.drain();

        write_numbered_lines(&mut b, "AFTER2J", 20);
        let sb2 = drain_scrollback_strings(&ch.drain());
        assert!(
            sb2.iter().any(|l| l.starts_with("AFTER2J-0000")),
            "Scrollback after CSI 2 J must capture AFTER2J-0000, got {:?}",
            &sb2[..sb2.len().min(5)]
        );
    }

    /// 9. Soft-wrapped long line (> cols) scrolled into scrollback must not lose characters.
    fn run_soft_wrapped_long_line_in_scrollback<B: EdgeTestBackend>() {
        let mut b = B::new(5, 20).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        // 35-char line wraps across 2 rows on a 20-col terminal
        b.process_input(b"0123456789ABCDEFGHIJabcdefghijklmno\r\n")
            .unwrap();
        write_numbered_lines(&mut b, "FILL", 10);

        let sb = drain_scrollback_strings(&ch.drain());
        assert!(sb.len() >= 2);
        assert_eq!(sb[0], "0123456789ABCDEFGHIJ");
        assert_eq!(sb[1], "abcdefghijklmno");
    }

    /// 10. Repeated small 1-line scrolls must emit exactly 1 line each in order (no off-by-one).
    fn run_single_line_incremental_scrollback_no_off_by_one<B: EdgeTestBackend>() {
        let mut b = B::new(5, 30).unwrap();
        let ch = create_event_channel();
        b.attach_events(ch.sender());

        // Fill 5 rows (0..4) without scrolling
        b.process_input(b"L0\r\nL1\r\nL2\r\nL3\r\nL4").unwrap();
        let sb0 = drain_scrollback_strings(&ch.drain());
        assert!(sb0.is_empty(), "Filling screen without scrolling should emit 0 scrollback lines");

        // Now trigger exactly 1 scroll at a time and verify L0, L1, L2, L3, L4 emerge in exact order
        for step in 0..5 {
            b.process_input(format!("\r\nNEW{}", step).as_bytes())
                .unwrap();
            let sb = drain_scrollback_strings(&ch.drain());
            assert_eq!(
                sb,
                vec![format!("L{}", step)],
                "Step {} must emit exactly [L{}], got {:?}",
                step,
                step,
                sb
            );
        }
    }

    macro_rules! scrollback_edge_suite {
        ($mod_name:ident, $backend_ty:ty) => {
            mod $mod_name {
                use super::*;

                #[test]
                fn decstbm_subregion_no_scrollback() {
                    run_decstbm_subregion_does_not_pollute_scrollback::<$backend_ty>();
                }
                #[test]
                fn csi3j_clear_then_refill_same_count() {
                    run_csi3j_clear_then_refill_same_count::<$backend_ty>();
                }
                #[test]
                fn full_reset_ris_then_scrollback() {
                    run_full_reset_ris_then_scrollback::<$backend_ty>();
                }
                #[test]
                fn scrollback_bulk_single_burst() {
                    run_scrollback_bulk_single_burst::<$backend_ty>();
                }
                #[test]
                fn scrollback_wide_chars_and_colors() {
                    run_scrollback_preserves_wide_chars_and_colors::<$backend_ty>();
                }
                #[test]
                fn resize_grow_and_shrink_with_scrollback() {
                    run_resize_grow_and_shrink_with_scrollback::<$backend_ty>();
                }
                #[test]
                fn alt_screen_all_modes_no_scrollback_leak() {
                    run_alt_screen_all_modes_no_scrollback_leak::<$backend_ty>();
                }
                #[test]
                fn csi2j_clear_screen_keeps_scrollback_working() {
                    run_csi2j_clear_screen_keeps_scrollback_working::<$backend_ty>();
                }
                #[test]
                fn soft_wrapped_long_line_in_scrollback() {
                    run_soft_wrapped_long_line_in_scrollback::<$backend_ty>();
                }
                #[test]
                fn single_line_incremental_no_off_by_one() {
                    run_single_line_incremental_scrollback_no_off_by_one::<$backend_ty>();
                }
            }
        };
    }

    #[cfg(feature = "backend-libvtermrs")]
    scrollback_edge_suite!(libvtermrs, crate::backend::libvtermrs::LibvtermrsBackend);

    #[cfg(feature = "backend-wezterm")]
    scrollback_edge_suite!(wezterm, crate::backend::wezterm::WeztermBackend);

    #[cfg(feature = "backend-ghostty")]
    scrollback_edge_suite!(ghostty, crate::backend::ghostty::GhosttyBackend);

    #[cfg(feature = "backend-alacritty")]
    scrollback_edge_suite!(alacritty, crate::backend::alacritty::AlacrittyBackend);

    #[cfg(feature = "backend-libvtermrs")]
    #[test]
    fn libvtermrs_legacy_alt_screen_47_1047() {
        run_legacy_alt_screen_modes_no_scrollback_leak::<crate::backend::libvtermrs::LibvtermrsBackend>();
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn wezterm_legacy_alt_screen_47_1047() {
        run_legacy_alt_screen_modes_no_scrollback_leak::<crate::backend::wezterm::WeztermBackend>();
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn ghostty_legacy_alt_screen_47_1047() {
        run_legacy_alt_screen_modes_no_scrollback_leak::<crate::backend::ghostty::GhosttyBackend>();
    }
}
