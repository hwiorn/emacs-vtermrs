use std::time::Instant;

#[path = "../src/backend/mod.rs"]
mod backend;

#[path = "../src/scrollback.rs"]
mod scrollback;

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

fn main() {
    println!("=== VT Backend Benchmarks ===\n");

    #[cfg(feature = "backend-libvterm")]
    {
        use backend::libvterm::LibvtermBackend;
        println!("--- LibvtermBackend ---");
        bench_process_input::<LibvtermBackend>("libvterm");
        bench_get_cell::<LibvtermBackend>("libvterm");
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
