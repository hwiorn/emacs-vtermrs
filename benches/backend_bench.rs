use std::time::Instant;

#[path = "../src/backend/mod.rs"]
mod backend;

#[path = "../src/scrollback.rs"]
mod scrollback;

#[path = "../src/osc_interceptor.rs"]
mod osc_interceptor;

#[path = "../src/event.rs"]
mod event;

use backend::VtBackend;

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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let run_keyboard_test = args.iter().any(|a| a == "--keyboard" || a == "-k");
    let run_cell_compare = args.iter().any(|a| a == "--cells" || a == "-c");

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
