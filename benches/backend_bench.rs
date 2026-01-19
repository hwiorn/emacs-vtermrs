use std::time::Instant;

#[path = "../src/backend/mod.rs"]
mod backend;

#[path = "../src/scrollback.rs"]
mod scrollback;

#[path = "../src/image_storage.rs"]
mod image_storage;

#[path = "../src/osc_interceptor.rs"]
mod osc_interceptor;

#[path = "../src/event.rs"]
mod event;

use backend::VtBackend;
use osc_interceptor::OscInterceptor;

const ROWS: u16 = 24;
const COLS: u16 = 80;
const ITERATIONS: u32 = 1000;

fn bench_process_input<B: VtBackend>(name: &str) {
    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    let test_data = b"Hello, World!\r\n\x1b[32mGreen text\x1b[0m\r\n";

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        backend.process_input(test_data).unwrap();
    }
    let elapsed = start.elapsed();

    println!(
        "{}: process_input {} iterations in {:?} ({:.2} ops/sec)",
        name,
        ITERATIONS,
        elapsed,
        ITERATIONS as f64 / elapsed.as_secs_f64()
    );
}

fn bench_get_cell<B: VtBackend>(name: &str) {
    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    backend
        .process_input(b"Hello, World!\r\n\x1b[32mGreen text\x1b[0m\r\n")
        .unwrap();

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        for row in 0..ROWS as i32 {
            for col in 0..COLS {
                let _ = backend.get_cell(row, col);
            }
        }
    }
    let elapsed = start.elapsed();
    let total_cells = ITERATIONS as u64 * ROWS as u64 * COLS as u64;

    println!(
        "{}: get_cell {} cells in {:?} ({:.2} cells/sec)",
        name,
        total_cells,
        elapsed,
        total_cells as f64 / elapsed.as_secs_f64()
    );
}

fn bench_large_output<B: VtBackend>(name: &str) {
    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    let mut large_data = Vec::with_capacity(10000);
    for i in 0..100 {
        large_data.extend_from_slice(format!("Line {}: ", i).as_bytes());
        large_data
            .extend_from_slice(b"Lorem ipsum dolor sit amet, consectetur adipiscing elit.\r\n");
    }

    let start = Instant::now();
    for _ in 0..100 {
        backend.process_input(&large_data).unwrap();
    }
    let elapsed = start.elapsed();
    let total_bytes = large_data.len() * 100;

    println!(
        "{}: large_output {} bytes in {:?} ({:.2} MB/sec)",
        name,
        total_bytes,
        elapsed,
        (total_bytes as f64 / 1_000_000.0) / elapsed.as_secs_f64()
    );
}

fn bench_get_rows_batch<B: VtBackend>(name: &str) {
    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    backend
        .process_input(b"Hello, World!\r\n\x1b[32mGreen text\x1b[0m\r\n")
        .unwrap();

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let _ = backend.get_rows_batch(0, ROWS as i32);
    }
    let elapsed = start.elapsed();

    println!(
        "{}: get_rows_batch {} iterations in {:?} ({:.2} ops/sec)",
        name,
        ITERATIONS,
        elapsed,
        ITERATIONS as f64 / elapsed.as_secs_f64()
    );
}

fn bench_resize<B: VtBackend>(name: &str) {
    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    backend.process_input(b"Some initial content\r\n").unwrap();

    let start = Instant::now();
    for i in 0..ITERATIONS {
        let new_rows = 20 + (i % 20) as u16;
        let new_cols = 60 + (i % 40) as u16;
        backend.resize(new_rows, new_cols).unwrap();
    }
    let elapsed = start.elapsed();

    println!(
        "{}: resize {} iterations in {:?} ({:.2} ops/sec)",
        name,
        ITERATIONS,
        elapsed,
        ITERATIONS as f64 / elapsed.as_secs_f64()
    );
}

fn bench_korean_output<B: VtBackend>(name: &str) {
    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    // Korean text with spaces (the pattern that caused the bug)
    let korean_data =
        "무제 폴더\r\nLG하이텔레v1_prompt.xlsx\r\n한글 테스트 파일.txt\r\n".as_bytes();

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        backend.process_input(korean_data).unwrap();
    }
    let elapsed = start.elapsed();
    let total_bytes = korean_data.len() as u64 * ITERATIONS as u64;

    println!(
        "{}: korean_output {} bytes in {:?} ({:.2} MB/sec)",
        name,
        total_bytes,
        elapsed,
        (total_bytes as f64 / 1_000_000.0) / elapsed.as_secs_f64()
    );
}

fn bench_korean_cell_extraction<B: VtBackend>(name: &str) {
    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    // Fill screen with Korean text
    let korean_line = "가나다라마바사아자차카타파하 테스트\r\n";
    for _ in 0..ROWS {
        backend.process_input(korean_line.as_bytes()).unwrap();
    }

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let rows = backend.get_screen_rows_batch(0, ROWS);
        for row in &rows {
            let mut text = String::new();
            let mut prev_width = 0u8;
            for cell in row {
                if cell.width == 0 {
                    continue;
                }
                if prev_width > 1 && cell.char_count == 1 && cell.chars[0] == ' ' {
                    prev_width = cell.width;
                    continue;
                }
                for i in 0..cell.char_count as usize {
                    if cell.chars[i] != '\0' {
                        text.push(cell.chars[i]);
                    }
                }
                prev_width = cell.width;
            }
            std::hint::black_box(&text);
        }
    }
    let elapsed = start.elapsed();

    println!(
        "{}: korean_cell_extraction {} iterations in {:?} ({:.2} ops/sec)",
        name,
        ITERATIONS,
        elapsed,
        ITERATIONS as f64 / elapsed.as_secs_f64()
    );
}

fn bench_ls_style_output<B: VtBackend>(name: &str) {
    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    // Simulates ls -lah output with Korean filenames
    let ls_output = concat!(
        "-rw-r--r--  1 user  staff  1.2K Jan 19 12:00 무제 폴더\r\n",
        "-rw-r--r--  1 user  staff   16K Mar 27  2025 LG하이텔레v1_prompt.xlsx\r\n",
        "-rw-r--r--  1 user  staff   12K Nov 26 10:42 LLMflow_입력변수_20251125.xlsx\r\n",
        "-rw-r--r--  1 user  staff  4.5K Dec 15 09:30 고도화 라피치 디파이 상세 분석.pptx\r\n",
        "drwxr-xr-x  5 user  staff   160 Jan 10 14:22 2차 고도화-변경개발-\r\n",
    );

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        backend.process_input(ls_output.as_bytes()).unwrap();
    }
    let elapsed = start.elapsed();
    let total_bytes = ls_output.len() as u64 * ITERATIONS as u64;

    println!(
        "{}: ls_style_output {} bytes in {:?} ({:.2} MB/sec)",
        name,
        total_bytes,
        elapsed,
        (total_bytes as f64 / 1_000_000.0) / elapsed.as_secs_f64()
    );
}

fn test_keyboard<B: VtBackend>(name: &str) {
    use backend::{Modifiers, TermKey};

    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    println!("{}: Keyboard encoding test", name);

    // Test backspace
    backend.keyboard_key(TermKey::Backspace, Modifiers::empty());
    let mut buf = [0u8; 64];
    let n = backend.output_read(&mut buf);
    println!(
        "  Backspace -> {:?} (hex: {:02x?})",
        String::from_utf8_lossy(&buf[..n]),
        &buf[..n]
    );

    // Test arrow up
    backend.keyboard_key(TermKey::Up, Modifiers::empty());
    let n = backend.output_read(&mut buf);
    println!(
        "  Up -> {:?} (hex: {:02x?})",
        String::from_utf8_lossy(&buf[..n]),
        &buf[..n]
    );

    // Test arrow down
    backend.keyboard_key(TermKey::Down, Modifiers::empty());
    let n = backend.output_read(&mut buf);
    println!(
        "  Down -> {:?} (hex: {:02x?})",
        String::from_utf8_lossy(&buf[..n]),
        &buf[..n]
    );

    // Test arrow left
    backend.keyboard_key(TermKey::Left, Modifiers::empty());
    let n = backend.output_read(&mut buf);
    println!(
        "  Left -> {:?} (hex: {:02x?})",
        String::from_utf8_lossy(&buf[..n]),
        &buf[..n]
    );

    // Test arrow right
    backend.keyboard_key(TermKey::Right, Modifiers::empty());
    let n = backend.output_read(&mut buf);
    println!(
        "  Right -> {:?} (hex: {:02x?})",
        String::from_utf8_lossy(&buf[..n]),
        &buf[..n]
    );

    // Test Enter (as unichar \r)
    backend.keyboard_unichar('\r', Modifiers::empty());
    let n = backend.output_read(&mut buf);
    println!(
        "  Enter (\\r) -> {:?} (hex: {:02x?})",
        String::from_utf8_lossy(&buf[..n]),
        &buf[..n]
    );

    // Test 'a'
    backend.keyboard_unichar('a', Modifiers::empty());
    let n = backend.output_read(&mut buf);
    println!(
        "  'a' -> {:?} (hex: {:02x?})",
        String::from_utf8_lossy(&buf[..n]),
        &buf[..n]
    );

    // Test Ctrl+C
    backend.keyboard_unichar('c', Modifiers::CTRL);
    let n = backend.output_read(&mut buf);
    println!(
        "  Ctrl+C -> {:?} (hex: {:02x?})",
        String::from_utf8_lossy(&buf[..n]),
        &buf[..n]
    );
}

fn compare_cells<B: VtBackend>(name: &str) {
    let mut backend = B::new(ROWS, COLS).expect("Failed to create backend");

    backend
        .process_input(b"Hello\x1b[32mGreen\x1b[0m World\r\n")
        .unwrap();

    let rows = backend.get_rows_batch(0, 1);
    if let Some(row) = rows.first() {
        let mut style_changes = 0;
        let mut last_fg = backend::Color::Default;
        let mut last_bg = backend::Color::Default;

        for (i, cell) in row.iter().enumerate().take(20) {
            if cell.fg != last_fg || cell.bg != last_bg {
                style_changes += 1;
                last_fg = cell.fg.clone();
                last_bg = cell.bg.clone();
            }
            print!("{}: {:?}/{:?} ", i, cell.fg, cell.bg);
        }
        println!();
        println!(
            "{}: {} style changes in first 20 cells",
            name, style_changes
        );
    }
}

// =============================================================================
// OSC Interceptor Benchmarks
// =============================================================================

fn bench_interceptor_plain_text() {
    let mut interceptor = OscInterceptor::new();

    // Plain text without any escape sequences
    let plain_text = b"Hello, World! This is plain text without any escape sequences.\r\n";

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let _ = interceptor.process(plain_text);
    }
    let elapsed = start.elapsed();
    let total_bytes = plain_text.len() as u64 * ITERATIONS as u64;

    println!(
        "interceptor: plain_text {} bytes in {:?} ({:.2} MB/sec)",
        total_bytes,
        elapsed,
        (total_bytes as f64 / 1_000_000.0) / elapsed.as_secs_f64()
    );
}

fn bench_interceptor_mixed_escapes() {
    let mut interceptor = OscInterceptor::new();

    // Mixed content: text + SGR (colors) + cursor movement
    let mixed_data = b"Hello \x1b[32mGreen\x1b[0m \x1b[1;31mBold Red\x1b[0m text\r\n\x1b[2J\x1b[H";

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let _ = interceptor.process(mixed_data);
    }
    let elapsed = start.elapsed();
    let total_bytes = mixed_data.len() as u64 * ITERATIONS as u64;

    println!(
        "interceptor: mixed_escapes {} bytes in {:?} ({:.2} MB/sec)",
        total_bytes,
        elapsed,
        (total_bytes as f64 / 1_000_000.0) / elapsed.as_secs_f64()
    );
}

fn bench_interceptor_osc_sequences() {
    let mut interceptor = OscInterceptor::new();

    // OSC sequences that get intercepted
    let osc_data =
        b"\x1b]52;c;SGVsbG8gV29ybGQ=\x07\x1b]7;file:///home/user\x07\x1b]0;Window Title\x07";

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let _ = interceptor.process(osc_data);
    }
    let elapsed = start.elapsed();

    println!(
        "interceptor: osc_sequences {} iterations in {:?} ({:.2} ops/sec)",
        ITERATIONS,
        elapsed,
        ITERATIONS as f64 / elapsed.as_secs_f64()
    );
}

fn bench_interceptor_mouse_mode() {
    let mut interceptor = OscInterceptor::new();

    // Mouse mode enable/disable sequences
    let mouse_data = b"\x1b[?1000h\x1b[?1006h\x1b[?1003h\x1b[?1003l\x1b[?1006l\x1b[?1000l";

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let _ = interceptor.process(mouse_data);
    }
    let elapsed = start.elapsed();

    println!(
        "interceptor: mouse_mode {} iterations in {:?} ({:.2} ops/sec)",
        ITERATIONS,
        elapsed,
        ITERATIONS as f64 / elapsed.as_secs_f64()
    );
}

fn bench_interceptor_large_passthrough() {
    let mut interceptor = OscInterceptor::new();

    // Large data that passes through (simulating TUI app output)
    let mut large_data = Vec::with_capacity(100_000);
    for i in 0..1000 {
        large_data.extend_from_slice(format!("\x1b[{};1HLine {:04}: ", i % 24 + 1, i).as_bytes());
        large_data.extend_from_slice(b"Lorem ipsum dolor sit amet, consectetur adipiscing elit.");
        large_data.extend_from_slice(b"\x1b[K"); // Clear to end of line
    }

    let start = Instant::now();
    for _ in 0..100 {
        let _ = interceptor.process(&large_data);
    }
    let elapsed = start.elapsed();
    let total_bytes = large_data.len() * 100;

    println!(
        "interceptor: large_passthrough {} bytes in {:?} ({:.2} MB/sec)",
        total_bytes,
        elapsed,
        (total_bytes as f64 / 1_000_000.0) / elapsed.as_secs_f64()
    );
}

fn bench_interceptor_kitty_keyboard() {
    let mut interceptor = OscInterceptor::new();

    // Kitty keyboard protocol sequences
    let kitty_data = b"\x1b[>1u\x1b[?u\x1b[<u\x1b[>5u\x1b[<u";

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let _ = interceptor.process(kitty_data);
    }
    let elapsed = start.elapsed();

    println!(
        "interceptor: kitty_keyboard {} iterations in {:?} ({:.2} ops/sec)",
        ITERATIONS,
        elapsed,
        ITERATIONS as f64 / elapsed.as_secs_f64()
    );
}

fn bench_interceptor_hyperlinks() {
    let mut interceptor = OscInterceptor::new();

    // OSC 8 hyperlinks
    let hyperlink_data =
        b"\x1b]8;id=link1;https://example.com\x07Click here\x1b]8;;\x07 for more info";

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let _ = interceptor.process(hyperlink_data);
    }
    let elapsed = start.elapsed();

    println!(
        "interceptor: hyperlinks {} iterations in {:?} ({:.2} ops/sec)",
        ITERATIONS,
        elapsed,
        ITERATIONS as f64 / elapsed.as_secs_f64()
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let run_keyboard_test = args.iter().any(|a| a == "--keyboard" || a == "-k");
    let run_cell_compare = args.iter().any(|a| a == "--cells" || a == "-c");
    let run_interceptor = args.iter().any(|a| a == "--interceptor" || a == "-i");

    if run_interceptor {
        println!("=== OSC Interceptor Benchmarks ===\n");
        bench_interceptor_plain_text();
        bench_interceptor_mixed_escapes();
        bench_interceptor_osc_sequences();
        bench_interceptor_mouse_mode();
        bench_interceptor_kitty_keyboard();
        bench_interceptor_hyperlinks();
        bench_interceptor_large_passthrough();
        println!();
        return;
    }

    if run_cell_compare {
        println!("=== Cell Comparison Test ===\n");

        #[cfg(feature = "backend-libvterm")]
        {
            use backend::libvterm::LibvtermBackend;
            compare_cells::<LibvtermBackend>("libvterm");
            println!();
        }

        #[cfg(feature = "backend-ghostty")]
        {
            use backend::ghostty::GhosttyBackend;
            compare_cells::<GhosttyBackend>("ghostty");
            println!();
        }

        #[cfg(feature = "backend-wezterm")]
        {
            use backend::wezterm::WeztermBackend;
            compare_cells::<WeztermBackend>("wezterm");
            println!();
        }

        return;
    }

    if run_keyboard_test {
        println!("=== Keyboard Encoding Test ===\n");

        #[cfg(feature = "backend-libvterm")]
        {
            use backend::libvterm::LibvtermBackend;
            test_keyboard::<LibvtermBackend>("libvterm");
            println!();
        }

        #[cfg(feature = "backend-ghostty")]
        {
            use backend::ghostty::GhosttyBackend;
            test_keyboard::<GhosttyBackend>("ghostty");
            println!();
        }

        #[cfg(feature = "backend-wezterm")]
        {
            use backend::wezterm::WeztermBackend;
            test_keyboard::<WeztermBackend>("wezterm");
            println!();
        }

        return;
    }

    println!("=== VT Backend Benchmarks ===\n");

    #[cfg(feature = "backend-libvterm")]
    {
        use backend::libvterm::LibvtermBackend;
        println!("--- LibvtermBackend ---");
        bench_process_input::<LibvtermBackend>("libvterm");
        bench_get_cell::<LibvtermBackend>("libvterm");
        bench_get_rows_batch::<LibvtermBackend>("libvterm");
        bench_large_output::<LibvtermBackend>("libvterm");
        bench_resize::<LibvtermBackend>("libvterm");
        bench_korean_output::<LibvtermBackend>("libvterm");
        bench_korean_cell_extraction::<LibvtermBackend>("libvterm");
        bench_ls_style_output::<LibvtermBackend>("libvterm");
        println!();
    }

    #[cfg(feature = "backend-ghostty")]
    {
        use backend::ghostty::GhosttyBackend;
        println!("--- GhosttyBackend ---");
        bench_process_input::<GhosttyBackend>("ghostty");
        bench_get_cell::<GhosttyBackend>("ghostty");
        bench_get_rows_batch::<GhosttyBackend>("ghostty");
        bench_large_output::<GhosttyBackend>("ghostty");
        bench_resize::<GhosttyBackend>("ghostty");
        bench_korean_output::<GhosttyBackend>("ghostty");
        bench_korean_cell_extraction::<GhosttyBackend>("ghostty");
        bench_ls_style_output::<GhosttyBackend>("ghostty");
        println!();
    }

    #[cfg(feature = "backend-wezterm")]
    {
        use backend::wezterm::WeztermBackend;
        println!("--- WeztermBackend ---");
        bench_process_input::<WeztermBackend>("wezterm");
        bench_get_cell::<WeztermBackend>("wezterm");
        bench_get_rows_batch::<WeztermBackend>("wezterm");
        bench_large_output::<WeztermBackend>("wezterm");
        bench_resize::<WeztermBackend>("wezterm");
        bench_korean_output::<WeztermBackend>("wezterm");
        bench_korean_cell_extraction::<WeztermBackend>("wezterm");
        bench_ls_style_output::<WeztermBackend>("wezterm");
        println!();
    }

    #[cfg(not(any(
        feature = "backend-libvterm",
        feature = "backend-ghostty",
        feature = "backend-wezterm"
    )))]
    {
        println!("No backends enabled. Run with --features backend-libvterm, --features backend-ghostty, or --features backend-wezterm");
    }
}
