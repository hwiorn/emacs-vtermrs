//! Integration tests for the renderer
//!
//! These tests verify that the renderer correctly handles various output scenarios
//! across different backends, ensuring no truncation or duplication occurs.

#[cfg(test)]
mod renderer_integration_tests {
    use crate::backend::{Cell, VtBackend};
    use crate::renderer::{BatchRenderer, RowHash};

    const ROWS: u16 = 24;
    const COLS: u16 = 80;

    /// Helper to create a renderer and backend
    fn setup_renderer<B: VtBackend + 'static>(rows: u16, cols: u16) -> (BatchRenderer, B) {
        let backend = B::new(rows, cols).expect("Failed to create backend");
        let renderer = BatchRenderer::new();
        (renderer, backend)
    }

    /// Test data for LS output with Korean filenames
    const LS_KOREAN_OUTPUT: &[u8] = b"total 0\r\ndrwxr-xr-x  2 user  staff   64 Jan 18 15:00 \xeb\xac\xb4\xec\xa0\x9c \xed\x8f\xb4\xeb\x8d\x94\r\n-rw-r--r--  1 user  staff    0 Jan 18 15:00 \xea\xb3\xa0\xeb\x8f\x84\xed\x99\x94 \xeb\xac\xb8\xec\x84\x9c \xec\x83\x81\xec\x84\xb8 \xeb\xb6\x84\xec\x84\x9d.pptx\r\n";

    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_renderer_ls_korean_libvterm() {
        let (renderer, mut backend) =
            setup_renderer::<crate::backend::libvterm::LibvtermBackend>(ROWS, COLS);
        backend.process_input(LS_KOREAN_OUTPUT).unwrap();

        let row2_hash = renderer.render_row_to_hash(&backend, 1);
        assert!(
            row2_hash.content.contains("무제 폴더"),
            "libvterm: Row 2 should contain '무제 폴더', got '{}'",
            row2_hash.content
        );

        let row3_hash = renderer.render_row_to_hash(&backend, 2);
        assert!(
            row3_hash.content.contains("고도화 문서"),
            "libvterm: Row 3 should contain '고도화 문서', got '{}'",
            row3_hash.content
        );
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_renderer_ls_korean_wezterm() {
        let (renderer, mut backend) =
            setup_renderer::<crate::backend::wezterm::WeztermBackend>(ROWS, COLS);
        backend.process_input(LS_KOREAN_OUTPUT).unwrap();

        let row2_hash = renderer.render_row_to_hash(&backend, 1);
        assert!(
            row2_hash.content.contains("무제 폴더"),
            "wezterm: Row 2 should contain '무제 폴더', got '{}'",
            row2_hash.content
        );

        let row3_hash = renderer.render_row_to_hash(&backend, 2);
        assert!(
            row3_hash.content.contains("고도화 문서"),
            "wezterm: Row 3 should contain '고도화 문서', got '{}'",
            row3_hash.content
        );
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_renderer_ls_korean_ghostty() {
        let (renderer, mut backend) =
            setup_renderer::<crate::backend::ghostty::GhosttyBackend>(ROWS, COLS);
        backend.process_input(LS_KOREAN_OUTPUT).unwrap();

        // Check row 2 (index 1)
        let row2_hash = renderer.render_row_to_hash(&backend, 1);
        println!("Ghostty Row 2 content: '{}'", row2_hash.content);
        assert!(
            row2_hash.content.contains("무제 폴더"),
            "ghostty: Row 2 should contain '무제 폴더', got '{}'",
            row2_hash.content
        );

        // Check row 3 (index 2)
        let row3_hash = renderer.render_row_to_hash(&backend, 2);
        println!("Ghostty Row 3 content: '{}'", row3_hash.content);
        assert!(
            row3_hash.content.contains("고도화 문서"),
            "ghostty: Row 3 should contain '고도화 문서', got '{}'",
            row3_hash.content
        );
    }

    /// Test data for large log output
    fn generate_large_log(lines: usize) -> Vec<u8> {
        let mut output = Vec::new();
        for i in 0..lines {
            let line = format!(
                "LOG LINE {:04} - Some data with \x1b[31mcolor\x1b[0m and 한글\r\n",
                i
            );
            output.extend_from_slice(line.as_bytes());
        }
        output
    }

    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_renderer_large_log_libvterm() {
        let (renderer, mut backend) =
            setup_renderer::<crate::backend::libvterm::LibvtermBackend>(ROWS, COLS);
        let log = generate_large_log(100);
        backend.process_input(&log).unwrap();

        // Check row 10 (should be visible)
        let row_hash = renderer.render_row_to_hash(&backend, 10);
        println!("Row 10 content: '{}'", row_hash.content);
        assert!(
            row_hash.content.contains("LOG LINE"),
            "libvterm: Row 10 should contain log data, got '{}'",
            row_hash.content
        );
        assert!(
            row_hash.content.contains("한글"),
            "libvterm: Row 10 should contain Korean"
        );
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_renderer_large_log_ghostty() {
        let (renderer, mut backend) =
            setup_renderer::<crate::backend::ghostty::GhosttyBackend>(ROWS, COLS);
        let log = generate_large_log(100);
        backend.process_input(&log).unwrap();

        let row_hash = renderer.render_row_to_hash(&backend, 10);
        println!("Row 10 content: '{}'", row_hash.content);
        assert!(
            row_hash.content.contains("LOG LINE"),
            "ghostty: Row 10 should contain log data, got '{}'",
            row_hash.content
        );
        assert!(
            row_hash.content.contains("한글"),
            "ghostty: Row 10 should contain Korean"
        );
    }

    /// Test data for TUI frame (htop-like)
    const TUI_FRAME: &[u8] = b"\x1b[H\x1b[2J\x1b[1;1HHTOP - 15:00:00\r\n\x1b[2;1HCPU [====      ] 40.0%\r\n\x1b[3;1HMEM [=======   ] 70.0%\r\n\x1b[4;1H-----------------------\r\n\x1b[5;1H  PID USER      PRI  NI  VIRT   RES   SHR S  CPU% MEM%   TIME+  Command\r\n\x1b[6;1H 1234 root       20   0  1.2G  100M  50M S   5.0  1.0   0:01.23 /usr/bin/emacs\r\n";

    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_renderer_tui_frame_libvterm() {
        let (renderer, mut backend) =
            setup_renderer::<crate::backend::libvterm::LibvtermBackend>(ROWS, COLS);
        backend.process_input(TUI_FRAME).unwrap();

        let row1 = renderer.render_row_to_hash(&backend, 0);
        assert!(
            row1.content.contains("HTOP"),
            "libvterm: Row 1 should contain HTOP"
        );

        let row2 = renderer.render_row_to_hash(&backend, 1);
        assert!(
            row2.content.contains("CPU ["),
            "libvterm: Row 2 should contain CPU bar"
        );

        let row6 = renderer.render_row_to_hash(&backend, 5);
        assert!(
            row6.content.contains("/usr/bin/emacs"),
            "libvterm: Row 6 should contain command"
        );
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_renderer_tui_frame_ghostty() {
        let (renderer, mut backend) =
            setup_renderer::<crate::backend::ghostty::GhosttyBackend>(ROWS, COLS);
        backend.process_input(TUI_FRAME).unwrap();

        let row1 = renderer.render_row_to_hash(&backend, 0);
        assert!(
            row1.content.contains("HTOP"),
            "ghostty: Row 1 should contain HTOP"
        );

        let row2 = renderer.render_row_to_hash(&backend, 1);
        assert!(
            row2.content.contains("CPU ["),
            "ghostty: Row 2 should contain CPU bar"
        );
    }

    /// Robustness tests for renderer's cell-to-string logic
    #[test]
    fn test_renderer_wide_char_robustness() {
        let renderer = BatchRenderer::new();
        let mut cells = vec![Cell::new(' '); 10];

        // Case 1: Libvterm style (Wide char + Width 0)
        // [('무', w2), ('\0', w0), ('제', w2), ('\0', w0)]
        cells[0] = Cell {
            chars: ['무', '\0', '\0', '\0', '\0', '\0'],
            char_count: 1,
            width: 2,
            ..Cell::new(' ')
        };
        cells[1] = Cell {
            chars: ['\0'; 6],
            char_count: 0,
            width: 0,
            ..Cell::new(' ')
        };
        cells[2] = Cell {
            chars: ['제', '\0', '\0', '\0', '\0', '\0'],
            char_count: 1,
            width: 2,
            ..Cell::new(' ')
        };
        cells[3] = Cell {
            chars: ['\0'; 6],
            char_count: 0,
            width: 0,
            ..Cell::new(' ')
        };

        let hash = renderer.render_cells_to_hash(&cells);
        assert_eq!(
            hash.content.trim(),
            "무제",
            "Renderer should handle Libvterm style wide chars"
        );

        // Case 2: Normalized style (Wide char + Width 0 with space)
        let mut cells2 = vec![Cell::new(' '); 10];
        cells2[0] = Cell {
            chars: ['무', '\0', '\0', '\0', '\0', '\0'],
            char_count: 1,
            width: 2,
            ..Cell::new(' ')
        };
        cells2[1] = Cell {
            chars: [' ', '\0', '\0', '\0', '\0', '\0'],
            char_count: 0,
            width: 0,
            ..Cell::new(' ')
        };

        let hash2 = renderer.render_cells_to_hash(&cells2);
        assert_eq!(
            hash2.content.trim(),
            "무",
            "Renderer should handle normalized wide chars"
        );
    }
}
