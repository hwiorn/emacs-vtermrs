#[cfg(test)]
mod ls_downloads_tests {
    use crate::backend::{Cell, VtBackend};
    use crate::renderer::BatchRenderer;
    use std::process::Command;
    use unicode_normalization::UnicodeNormalization;

    /// Diagnostic test to inspect cell contents for NFD Korean input
    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_nfd_cell_inspection() {
        use parking_lot::RwLock;
        use std::sync::Arc;

        let rows = 5;
        let cols = 20;
        let mut backend = crate::backend::wezterm::WeztermBackend::new(rows, cols).unwrap();

        // NFD "무제 폴더" - each syllable decomposed
        // 무 = ㅁ(U+1106) + ㅜ(U+116E)
        // 제 = ㅈ(U+110C) + ㅔ(U+1166)
        // 폴 = ㅍ(U+1111) + ㅗ(U+1169) + ㄹ(U+11AF)
        // 더 = ㄷ(U+1103) + ㅓ(U+1165)
        let nfd_input =
            "\u{1106}\u{116E}\u{110C}\u{1166} \u{1111}\u{1169}\u{11AF}\u{1103}\u{1165}\r\n";
        backend.process_input(nfd_input.as_bytes()).unwrap();

        println!("\n=== Wezterm NFD Cell Inspection (processed) ===");
        let row_cells = backend.get_screen_line(0);
        for (col, cell) in row_cells.iter().enumerate().take(15) {
            let chars_str: String = cell
                .chars
                .iter()
                .take(cell.char_count as usize)
                .filter(|&&c| c != '\0')
                .collect();
            let codepoints: Vec<String> = chars_str
                .chars()
                .map(|c| format!("U+{:04X}", c as u32))
                .collect();
            println!(
                "Col {:02}: char='{}' codepoints={:?} width={} char_count={}",
                col, chars_str, codepoints, cell.width, cell.char_count
            );
        }

        let renderer = BatchRenderer::new();
        let row_hash = renderer.render_cells_to_hash(&row_cells);
        println!("\nRenderer output: '{}'", row_hash.content);
        println!("Expected: '무제 폴더'");
    }

    /// Test with NFC (pre-composed) Korean to see if Wezterm handles it correctly
    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_nfc_cell_inspection() {
        let rows = 5;
        let cols = 20;
        let mut backend = crate::backend::wezterm::WeztermBackend::new(rows, cols).unwrap();

        let nfc_input = "무제 폴더\r\n";
        backend.process_input(nfc_input.as_bytes()).unwrap();

        println!("\n=== Wezterm NFC Cell Inspection ===");
        let row_cells = backend.get_screen_line(0);
        for (col, cell) in row_cells.iter().enumerate().take(15) {
            let chars_str: String = cell
                .chars
                .iter()
                .take(cell.char_count as usize)
                .filter(|&&c| c != '\0')
                .collect();
            let codepoints: Vec<String> = chars_str
                .chars()
                .map(|c| format!("U+{:04X}", c as u32))
                .collect();
            println!(
                "Col {:02}: char='{}' codepoints={:?} width={} char_count={}",
                col, chars_str, codepoints, cell.width, cell.char_count
            );
        }

        let renderer = BatchRenderer::new();
        let row_hash = renderer.render_cells_to_hash(&row_cells);
        println!("\nRenderer output: '{}'", row_hash.content);
        println!("Expected: '무제 폴더'");
    }

    /// Test raw Wezterm cell data to understand how it stores NFD jamos
    #[cfg(feature = "backend-wezterm")]
    #[test]
    fn test_wezterm_raw_nfd_cells() {
        use parking_lot::RwLock;
        use std::sync::Arc;
        use wezterm_term::TerminalConfiguration;

        #[derive(Debug)]
        struct TestConfig;
        impl TerminalConfiguration for TestConfig {
            fn scrollback_size(&self) -> usize {
                1000
            }
            fn color_palette(&self) -> wezterm_term::color::ColorPalette {
                wezterm_term::color::ColorPalette::default()
            }
        }

        let size = wezterm_term::TerminalSize {
            rows: 5,
            cols: 20,
            pixel_width: 0,
            pixel_height: 0,
            dpi: 0,
        };

        let config = Arc::new(TestConfig);
        let mut terminal =
            wezterm_term::Terminal::new(size, config, "test", "1.0", Box::<Vec<u8>>::default());

        // NFD "무제 폴더" - same as the other test
        let nfd_input =
            "\u{1106}\u{116E}\u{110C}\u{1166} \u{1111}\u{1169}\u{11AF}\u{1103}\u{1165}\r\n";
        terminal.advance_bytes(nfd_input.as_bytes());

        println!("\n=== Raw Wezterm NFD Cell Data ===");
        let screen = terminal.screen_mut();
        let phys_row = screen.scrollback_or_visible_row(0);
        let line = screen.line_mut(phys_row);

        println!("Line len: {}", line.len());
        for col in 0..15 {
            if let Some(cell) = line.get_cell(col) {
                let text = cell.str();
                let width = cell.width();
                let codepoints: Vec<String> = text
                    .chars()
                    .map(|c| format!("U+{:04X}", c as u32))
                    .collect();
                println!(
                    "Raw Col {:02}: text='{}' codepoints={:?} width={}",
                    col, text, codepoints, width
                );
            } else {
                println!("Raw Col {:02}: None", col);
            }
        }
    }

    /// Diagnostic test to inspect cell contents for NFD Korean input with Libvterm
    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_nfd_cell_inspection() {
        let rows = 5;
        let cols = 20;
        let mut backend = crate::backend::libvterm::LibvtermBackend::new(rows, cols).unwrap();

        // NFD "무제 폴더" - 무=U+1106+U+116E, 제=U+110C+U+1166, 폴=U+1111+U+1169+U+11AF, 더=U+1103+U+1165
        let nfd_input =
            "\u{1106}\u{116E}\u{110C}\u{1166} \u{1111}\u{1169}\u{11AF}\u{1103}\u{1165}\r\n";
        backend.process_input(nfd_input.as_bytes()).unwrap();

        println!("\n=== Libvterm NFD Cell Inspection ===");
        let row_cells = backend.get_screen_line(0);
        for (col, cell) in row_cells.iter().enumerate().take(15) {
            let chars_str: String = cell
                .chars
                .iter()
                .take(cell.char_count as usize)
                .filter(|&&c| c != '\0')
                .collect();
            let codepoints: Vec<String> = chars_str
                .chars()
                .map(|c| format!("U+{:04X}", c as u32))
                .collect();
            println!(
                "Col {:02}: char='{}' codepoints={:?} width={} char_count={}",
                col, chars_str, codepoints, cell.width, cell.char_count
            );
        }

        let renderer = BatchRenderer::new();
        let row_hash = renderer.render_cells_to_hash(&row_cells);
        println!("\nRenderer output: '{}'", row_hash.content);
        println!("Expected: '무제 폴더'");
    }

    /// Diagnostic test to inspect cell contents for NFD Korean input with Ghostty
    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_nfd_cell_inspection() {
        let rows = 5;
        let cols = 20;
        let mut backend = crate::backend::ghostty::GhosttyBackend::new(rows, cols).unwrap();

        // NFD "무제 폴더" - 무=U+1106+U+116E, 제=U+110C+U+1166, 폴=U+1111+U+1169+U+11AF, 더=U+1103+U+1165
        let nfd_input =
            "\u{1106}\u{116E}\u{110C}\u{1166} \u{1111}\u{1169}\u{11AF}\u{1103}\u{1165}\r\n";
        backend.process_input(nfd_input.as_bytes()).unwrap();

        println!("\n=== Ghostty NFD Cell Inspection ===");
        let row_cells = backend.get_screen_line(0);
        for (col, cell) in row_cells.iter().enumerate().take(15) {
            let chars_str: String = cell
                .chars
                .iter()
                .take(cell.char_count as usize)
                .filter(|&&c| c != '\0')
                .collect();
            let codepoints: Vec<String> = chars_str
                .chars()
                .map(|c| format!("U+{:04X}", c as u32))
                .collect();
            println!(
                "Col {:02}: char='{}' codepoints={:?} width={} char_count={}",
                col, chars_str, codepoints, cell.width, cell.char_count
            );
        }

        let renderer = BatchRenderer::new();
        let row_hash = renderer.render_cells_to_hash(&row_cells);
        println!("\nRenderer output: '{}'", row_hash.content);
        println!("Expected: '무제 폴더'");
    }

    /// Test with NFC (pre-composed) Korean to see if Ghostty handles it correctly
    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_nfc_cell_inspection() {
        let rows = 5;
        let cols = 20;
        let mut backend = crate::backend::ghostty::GhosttyBackend::new(rows, cols).unwrap();

        let nfc_input = "무제 폴더\r\n";
        backend.process_input(nfc_input.as_bytes()).unwrap();

        println!("\n=== Ghostty NFC Cell Inspection ===");
        let row_cells = backend.get_screen_line(0);
        for (col, cell) in row_cells.iter().enumerate().take(15) {
            let chars_str: String = cell
                .chars
                .iter()
                .take(cell.char_count as usize)
                .filter(|&&c| c != '\0')
                .collect();
            let codepoints: Vec<String> = chars_str
                .chars()
                .map(|c| format!("U+{:04X}", c as u32))
                .collect();
            println!(
                "Col {:02}: char='{}' codepoints={:?} width={} char_count={}",
                col, chars_str, codepoints, cell.width, cell.char_count
            );
        }

        let renderer = BatchRenderer::new();
        let row_hash = renderer.render_cells_to_hash(&row_cells);
        println!("\nRenderer output: '{}'", row_hash.content);
        println!("Expected: '무제 폴더'");
    }

    /// Test NFD input through Term (which should normalize to NFC)
    #[cfg(feature = "backend-ghostty")]
    #[test]
    fn test_ghostty_term_nfd_normalization() {
        let rows = 5;
        let cols = 20;
        let backend = crate::backend::ghostty::GhosttyBackend::new(rows, cols).unwrap();
        let term = crate::term::Term::new(backend, rows, cols).unwrap();

        // NFD "무제 폴더" - should be normalized to NFC by Term::write_input
        let nfd_input =
            "\u{1106}\u{116E}\u{110C}\u{1166} \u{1111}\u{1169}\u{11AF}\u{1103}\u{1165}\r\n";
        term.write_input(nfd_input.as_bytes()).unwrap();

        println!("\n=== Ghostty Term NFD->NFC Normalization Test ===");
        let backend = term.backend.read();
        let row_cells = backend.get_screen_line(0);
        for (col, cell) in row_cells.iter().enumerate().take(15) {
            let chars_str: String = cell
                .chars
                .iter()
                .take(cell.char_count as usize)
                .filter(|&&c| c != '\0')
                .collect();
            let codepoints: Vec<String> = chars_str
                .chars()
                .map(|c| format!("U+{:04X}", c as u32))
                .collect();
            println!(
                "Col {:02}: char='{}' codepoints={:?} width={} char_count={}",
                col, chars_str, codepoints, cell.width, cell.char_count
            );
        }

        let renderer = BatchRenderer::new();
        let row_hash = renderer.render_cells_to_hash(&row_cells);
        println!("\nRenderer output: '{}'", row_hash.content);
        println!("Expected: '무제 폴더'");

        assert!(
            row_hash.content.contains("무제 폴더"),
            "Term should normalize NFD to NFC, got '{}'",
            row_hash.content
        );
    }

    #[cfg(feature = "backend-ghostty")]
    #[test]
    #[ignore = "Known limitation: byte-by-byte NFD streaming cannot be normalized"]
    fn test_ghostty_streaming_nfd_handling() {
        let rows = 10;
        let cols = 80;
        let backend = crate::backend::ghostty::GhosttyBackend::new(rows, cols).unwrap();
        let term = crate::term::Term::new(backend, rows, cols).unwrap();

        let nfd_input = "\u{1106}\u{1161}\u{110C}\u{1166}";
        let bytes = nfd_input.as_bytes();

        for b in bytes {
            term.write_input(&[*b]).unwrap();
        }

        let row_hash = term
            .renderer
            .lock()
            .render_row_to_hash(&*term.backend.read(), 0);
        println!("Streaming NFD Test Result: '{}'", row_hash.content);

        assert!(
            row_hash.content.contains("무제"),
            "Should correctly render '무제' even when streamed, got '{}'",
            row_hash.content
        );
    }

    #[cfg(feature = "backend-wezterm")]
    #[test]
    #[ignore = "reads local /Users/gglee/Downloads which blocks on macOS TCC / fails on CI"]
    fn test_wezterm_ls_downloads_actual() {
        let rows = 40;
        let cols = 100;
        let backend = crate::backend::wezterm::WeztermBackend::new(rows, cols).unwrap();

        let output = Command::new("ls")
            .args(["-lah", "/Users/gglee/Downloads"])
            .output()
            .expect("failed to execute ls");

        let mut backend = backend;
        backend.process_input(&output.stdout).unwrap();

        println!("\n--- Wezterm Actual LS Output ---");
        for r in 0..rows {
            let row_cells = backend.get_screen_line(r as u16);
            let mut row_text = String::new();
            for cell in row_cells {
                // In Wezterm, continuation cells have width 0
                if cell.width > 0 {
                    for i in 0..cell.char_count as usize {
                        row_text.push(cell.chars[i]);
                    }
                }
            }
            if !row_text.trim().is_empty() {
                println!("Row {:02}: '{}'", r, row_text);
                if row_text.contains("무제 폴더") {
                    println!("FOUND: 무제 폴더 at row {}", r);
                }
            }
        }
    }

    #[cfg(feature = "backend-libvterm")]
    #[test]
    fn test_libvterm_ls_downloads_actual() {
        let rows = 40;
        let cols = 100;
        let backend = crate::backend::libvterm::LibvtermBackend::new(rows, cols).unwrap();

        let output = Command::new("ls")
            .args(["-lah", "/Users/gglee/Downloads"])
            .output()
            .expect("failed to execute ls");

        let mut backend = backend;
        backend.process_input(&output.stdout).unwrap();

        println!("\n--- Libvterm Actual LS Output ---");
        for r in 0..rows {
            let row_cells = backend.get_screen_line(r as u16);
            let mut row_text = String::new();
            for cell in row_cells {
                if cell.width > 0 {
                    for i in 0..cell.char_count as usize {
                        row_text.push(cell.chars[i]);
                    }
                }
            }
            if !row_text.trim().is_empty() {
                println!("Row {:02}: '{}'", r, row_text);
                if row_text.contains("무제 폴더") {
                    println!("FOUND: 무제 폴더 at row {}", r);
                }
            }
        }
    }
}
