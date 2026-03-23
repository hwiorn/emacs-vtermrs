//! Cross-backend OSC protocol verification tests
//!
//! OSC sequences are intercepted by OscInterceptor in Term.write_input()
//! before reaching the backend. These tests verify that:
//! 1. OSC events are correctly emitted via TermEvent
//! 2. The OSC data is correctly parsed
//! 3. Behavior is identical across all backends

#![allow(dead_code)]

#[cfg(test)]
mod osc_cross_backend_tests {
    use crate::backend::VtBackend;
    use crate::event::TermEvent;
    use crate::term::{BackendExt, Term};

    const ROWS: u16 = 25;
    const COLS: u16 = 80;

    fn create_term<B: BackendExt + Send + Sync + 'static>(backend: B) -> Term<B> {
        Term::new(backend, ROWS, COLS).expect("Failed to create term")
    }

    fn drain_matching_events<B: BackendExt + Send + Sync + 'static>(
        term: &Term<B>,
        filter: impl Fn(&TermEvent) -> bool,
    ) -> Vec<TermEvent> {
        term.drain_events()
            .into_iter()
            .filter(|e| filter(e))
            .collect()
    }

    macro_rules! osc_cross_backend_tests {
        ($backend_name:ident, $backend_type:ty) => {
            mod $backend_name {
                use super::*;

                fn make_term() -> Term<$backend_type> {
                    let backend =
                        <$backend_type>::new(ROWS, COLS).expect("Failed to create backend");
                    create_term(backend)
                }

                // ============================================================
                // OSC 0 - Set icon name and window title
                // ============================================================

                #[test]
                fn test_osc_0_title_ascii() {
                    let term = make_term();
                    // OSC 0 ; <title> BEL
                    term.write_input(b"\x1b]0;My Terminal Title\x07")
                        .unwrap();
                    let events = term.drain_events();
                    let title_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::WindowTitleChanged(t) => Some(t.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !title_events.is_empty(),
                        "{}: OSC 0 should emit WindowTitleChanged",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        title_events[0], "My Terminal Title",
                        "{}: Title mismatch",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_osc_0_title_unicode() {
                    let term = make_term();
                    // Korean title via OSC 0
                    term.write_input("\\x1b]0;터미널 제목\x07".as_bytes())
                        .unwrap();
                    // Use raw bytes to avoid escaping issues
                    let mut seq = Vec::new();
                    seq.extend_from_slice(b"\x1b]0;");
                    seq.extend_from_slice("터미널 제목".as_bytes());
                    seq.push(0x07);

                    let term = make_term();
                    term.write_input(&seq).unwrap();
                    let events = term.drain_events();
                    let title_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::WindowTitleChanged(t) => Some(t.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !title_events.is_empty(),
                        "{}: OSC 0 with Unicode should emit WindowTitleChanged",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        title_events[0], "터미널 제목",
                        "{}: Unicode title mismatch",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_osc_0_emits_icon_name_too() {
                    let term = make_term();
                    term.write_input(b"\x1b]0;TestTitle\x07").unwrap();
                    let events = term.drain_events();
                    let icon_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::IconNameChanged(t) => Some(t.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !icon_events.is_empty(),
                        "{}: OSC 0 should also emit IconNameChanged",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        icon_events[0], "TestTitle",
                        "{}: Icon name mismatch",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // OSC 2 - Set window title only
                // ============================================================

                #[test]
                fn test_osc_2_window_title() {
                    let term = make_term();
                    term.write_input(b"\x1b]2;Window Title Only\x07")
                        .unwrap();
                    let events = term.drain_events();
                    let title_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::WindowTitleChanged(t) => Some(t.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !title_events.is_empty(),
                        "{}: OSC 2 should emit WindowTitleChanged",
                        stringify!($backend_name)
                    );
                    assert_eq!(title_events[0], "Window Title Only");

                    // OSC 2 should NOT emit IconNameChanged
                    let icon_count = events
                        .iter()
                        .filter(|e| matches!(e, TermEvent::IconNameChanged(_)))
                        .count();
                    assert_eq!(
                        icon_count, 0,
                        "{}: OSC 2 should NOT emit IconNameChanged",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // OSC 1 - Set icon name only
                // ============================================================

                #[test]
                fn test_osc_1_icon_name() {
                    let term = make_term();
                    term.write_input(b"\x1b]1;IconOnly\x07").unwrap();
                    let events = term.drain_events();
                    let icon_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::IconNameChanged(t) => Some(t.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !icon_events.is_empty(),
                        "{}: OSC 1 should emit IconNameChanged",
                        stringify!($backend_name)
                    );
                    assert_eq!(icon_events[0], "IconOnly");

                    // OSC 1 should NOT emit WindowTitleChanged
                    let title_count = events
                        .iter()
                        .filter(|e| matches!(e, TermEvent::WindowTitleChanged(_)))
                        .count();
                    assert_eq!(
                        title_count, 0,
                        "{}: OSC 1 should NOT emit WindowTitleChanged",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // OSC 7 - Working directory
                // ============================================================

                #[test]
                fn test_osc_7_directory() {
                    let term = make_term();
                    term.write_input(b"\x1b]7;file://localhost/home/user/projects\x07")
                        .unwrap();
                    let events = term.drain_events();
                    let dir_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::DirectoryChanged(d) => Some(d.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !dir_events.is_empty(),
                        "{}: OSC 7 should emit DirectoryChanged",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        dir_events[0], "/home/user/projects",
                        "{}: Directory path mismatch",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_osc_7_directory_no_hostname() {
                    let term = make_term();
                    // Some shells send file:///path without hostname
                    term.write_input(b"\x1b]7;file:///tmp/test\x07")
                        .unwrap();
                    let events = term.drain_events();
                    let dir_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::DirectoryChanged(d) => Some(d.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !dir_events.is_empty(),
                        "{}: OSC 7 without hostname should emit DirectoryChanged",
                        stringify!($backend_name)
                    );
                    assert_eq!(dir_events[0], "/tmp/test");
                }

                #[test]
                fn test_osc_7_directory_url_encoded() {
                    let term = make_term();
                    // URL-encoded path with spaces
                    term.write_input(
                        b"\x1b]7;file://host/home/user/my%20project\x07",
                    )
                    .unwrap();
                    let events = term.drain_events();
                    let dir_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::DirectoryChanged(d) => Some(d.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !dir_events.is_empty(),
                        "{}: OSC 7 with URL encoding should emit DirectoryChanged",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        dir_events[0], "/home/user/my project",
                        "{}: URL-encoded spaces should be decoded",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // OSC 52 - Clipboard
                // ============================================================

                #[test]
                fn test_osc_52_clipboard_set() {
                    let term = make_term();
                    // OSC 52 ; c ; <base64-data> ST
                    // "Hello" in base64 = "SGVsbG8="
                    term.write_input(b"\x1b]52;c;SGVsbG8=\x07").unwrap();
                    let events = term.drain_events();
                    let clip_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::ClipboardSet { data, .. } => Some(data.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !clip_events.is_empty(),
                        "{}: OSC 52 should emit ClipboardSet",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        clip_events[0], "Hello",
                        "{}: Clipboard data mismatch",
                        stringify!($backend_name)
                    );
                }

                #[test]
                fn test_osc_52_clipboard_query() {
                    let term = make_term();
                    // OSC 52 ; c ; ? ST — query clipboard
                    term.write_input(b"\x1b]52;c;?\x07").unwrap();
                    let events = term.drain_events();
                    let query_count = events
                        .iter()
                        .filter(|e| matches!(e, TermEvent::ClipboardQuery(_)))
                        .count();
                    assert_eq!(
                        query_count, 1,
                        "{}: OSC 52 with '?' should emit ClipboardQuery",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // OSC 133 - Shell integration
                // ============================================================

                #[test]
                fn test_osc_133_prompt_start() {
                    let term = make_term();
                    term.write_input(b"\x1b]133;A\x07").unwrap();
                    let events = term.drain_events();
                    let shell_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::ShellIntegration(mark) => Some(mark.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !shell_events.is_empty(),
                        "{}: OSC 133;A should emit ShellIntegration(PromptStart)",
                        stringify!($backend_name)
                    );
                    assert!(matches!(
                        shell_events[0],
                        crate::osc_interceptor::ShellIntegrationMark::PromptStart
                    ));
                }

                #[test]
                fn test_osc_133_command_finished_with_exit_code() {
                    let term = make_term();
                    term.write_input(b"\x1b]133;D;0\x07").unwrap();
                    let events = term.drain_events();
                    let shell_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::ShellIntegration(mark) => Some(mark.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !shell_events.is_empty(),
                        "{}: OSC 133;D;0 should emit CommandFinished",
                        stringify!($backend_name)
                    );
                    match &shell_events[0] {
                        crate::osc_interceptor::ShellIntegrationMark::CommandFinished {
                            exit_code,
                        } => {
                            assert_eq!(
                                *exit_code,
                                Some(0),
                                "{}: Exit code should be 0",
                                stringify!($backend_name)
                            );
                        }
                        other => panic!(
                            "{}: Expected CommandFinished, got {:?}",
                            stringify!($backend_name),
                            other
                        ),
                    }
                }

                #[test]
                fn test_osc_133_full_sequence() {
                    let term = make_term();
                    // Simulate a full shell integration cycle:
                    // PromptStart → PromptEnd → CommandStart → CommandFinished
                    term.write_input(b"\x1b]133;A\x07$ ls\x1b]133;B\x07\x1b]133;C\x07file1 file2\r\n\x1b]133;D;0\x07").unwrap();
                    let events = term.drain_events();
                    let shell_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::ShellIntegration(mark) => Some(mark.clone()),
                            _ => None,
                        })
                        .collect();
                    assert_eq!(
                        shell_events.len(),
                        4,
                        "{}: Full shell integration cycle should produce 4 events, got {}",
                        stringify!($backend_name),
                        shell_events.len()
                    );
                    assert!(matches!(
                        shell_events[0],
                        crate::osc_interceptor::ShellIntegrationMark::PromptStart
                    ));
                    assert!(matches!(
                        shell_events[1],
                        crate::osc_interceptor::ShellIntegrationMark::PromptEnd
                    ));
                    assert!(matches!(
                        shell_events[2],
                        crate::osc_interceptor::ShellIntegrationMark::CommandStart
                    ));
                    assert!(matches!(
                        shell_events[3],
                        crate::osc_interceptor::ShellIntegrationMark::CommandFinished {
                            exit_code: Some(0)
                        }
                    ));
                }

                // ============================================================
                // OSC 8 - Hyperlinks
                // ============================================================

                #[test]
                fn test_osc_8_hyperlink() {
                    let term = make_term();
                    // Start hyperlink, then end it
                    term.write_input(
                        b"\x1b]8;;https://example.com\x07Click here\x1b]8;;\x07",
                    )
                    .unwrap();
                    let events = term.drain_events();
                    let link_starts: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::HyperlinkStart(h) => Some(h.clone()),
                            _ => None,
                        })
                        .collect();
                    let link_ends = events
                        .iter()
                        .filter(|e| matches!(e, TermEvent::HyperlinkEnd))
                        .count();
                    assert!(
                        !link_starts.is_empty(),
                        "{}: OSC 8 should emit HyperlinkStart",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        link_starts[0].uri, "https://example.com",
                        "{}: Hyperlink URI mismatch",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        link_ends, 1,
                        "{}: Should have one HyperlinkEnd",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // OSC 9 - Desktop notification (iTerm2 growl)
                // ============================================================

                #[test]
                fn test_osc_9_notification() {
                    let term = make_term();
                    term.write_input(b"\x1b]9;Build complete!\x07").unwrap();
                    let events = term.drain_events();
                    let notif_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::Notification(n) => Some(n.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !notif_events.is_empty(),
                        "{}: OSC 9 should emit Notification",
                        stringify!($backend_name)
                    );
                    assert_eq!(
                        notif_events[0].body, "Build complete!",
                        "{}: Notification body mismatch",
                        stringify!($backend_name)
                    );
                }

                // ============================================================
                // OSC with ST terminator (ESC \) instead of BEL
                // ============================================================

                #[test]
                fn test_osc_st_terminator() {
                    let term = make_term();
                    // Use ESC \ (ST) instead of BEL to terminate
                    term.write_input(b"\x1b]0;ST Title\x1b\\").unwrap();
                    let events = term.drain_events();
                    let title_events: Vec<_> = events
                        .iter()
                        .filter_map(|e| match e {
                            TermEvent::WindowTitleChanged(t) => Some(t.clone()),
                            _ => None,
                        })
                        .collect();
                    assert!(
                        !title_events.is_empty(),
                        "{}: OSC with ST terminator should work",
                        stringify!($backend_name)
                    );
                    assert_eq!(title_events[0], "ST Title");
                }

                // ============================================================
                // OSC does NOT pass through to backend
                // ============================================================

                #[test]
                fn test_osc_not_passed_to_backend() {
                    let term = make_term();
                    // Write some text, then OSC title, then more text
                    term.write_input(b"Hello\x1b]0;SomeTitle\x07World")
                        .unwrap();
                    // The backend should see "HelloWorld" (OSC stripped)
                    let cells = term.backend.read().get_screen_line(0);
                    let text: String = cells
                        .iter()
                        .filter(|c| c.char_count > 0)
                        .flat_map(|c| c.chars[..c.char_count as usize].iter())
                        .filter(|c| **c != '\0')
                        .collect();
                    let text = text.trim_end();
                    assert_eq!(
                        text, "HelloWorld",
                        "{}: Backend should see 'HelloWorld' (OSC stripped), got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }

                // ============================================================
                // Mixed: OSC + normal text + CSI interleaved
                // ============================================================

                #[test]
                fn test_mixed_osc_csi_text() {
                    let term = make_term();
                    // Title OSC + colored text + directory OSC + more text
                    let mut seq = Vec::new();
                    seq.extend_from_slice(b"\x1b]0;MyShell\x07");
                    seq.extend_from_slice(b"\x1b[31m"); // red fg
                    seq.extend_from_slice(b"Red");
                    seq.extend_from_slice(b"\x1b[0m"); // reset
                    seq.extend_from_slice(b"\x1b]7;file:///tmp\x07");
                    seq.extend_from_slice(b" Normal");
                    term.write_input(&seq).unwrap();

                    let events = term.drain_events();

                    // Check title event
                    let has_title = events.iter().any(|e| {
                        matches!(e, TermEvent::WindowTitleChanged(t) if t == "MyShell")
                    });
                    assert!(
                        has_title,
                        "{}: Should have WindowTitleChanged(MyShell)",
                        stringify!($backend_name)
                    );

                    // Check directory event
                    let has_dir = events.iter().any(|e| {
                        matches!(e, TermEvent::DirectoryChanged(d) if d == "/tmp")
                    });
                    assert!(
                        has_dir,
                        "{}: Should have DirectoryChanged(/tmp)",
                        stringify!($backend_name)
                    );

                    // Backend should show "Red Normal" (OSC stripped, CSI passed through)
                    let cells = term.backend.read().get_screen_line(0);
                    let text: String = cells
                        .iter()
                        .filter(|c| c.char_count > 0)
                        .flat_map(|c| c.chars[..c.char_count as usize].iter())
                        .filter(|c| **c != '\0')
                        .collect();
                    let text = text.trim_end();
                    assert_eq!(
                        text, "Red Normal",
                        "{}: Backend should show 'Red Normal', got '{}'",
                        stringify!($backend_name),
                        text
                    );
                }
            }
        };
    }

    // Instantiate tests for each backend

    #[cfg(feature = "backend-libvtermrs")]
    osc_cross_backend_tests!(libvtermrs, crate::backend::libvtermrs::LibvtermrsBackend);

    #[cfg(feature = "backend-wezterm")]
    osc_cross_backend_tests!(wezterm, crate::backend::wezterm::WeztermBackend);

    #[cfg(feature = "backend-ghostty")]
    osc_cross_backend_tests!(ghostty, crate::backend::ghostty::GhosttyBackend);

    #[cfg(feature = "backend-alacritty")]
    osc_cross_backend_tests!(alacritty, crate::backend::alacritty::AlacrittyBackend);
}
