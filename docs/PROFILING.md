# Performance Profiling Guide

This guide explains how to profile emacs-vtermrs backends to identify performance bottlenecks.

## Quick Start

```bash
# Profile all backends and generate flamegraph
./scripts/run_perf.sh -f

# Profile specific backend
./scripts/run_perf.sh -f libvtermrs

# Get CPU statistics
./scripts/run_perf.sh -s all
```

## Requirements

### Linux perf

```bash
# Ubuntu/Debian
sudo apt install linux-tools-common linux-tools-$(uname -r)

# Fedora
sudo dnf install perf

# Arch
sudo pacman -S perf
```

### Kernel Permissions

For full profiling capabilities:

```bash
# Temporary (until reboot)
echo -1 | sudo tee /proc/sys/kernel/perf_event_paranoid

# Permanent
echo 'kernel.perf_event_paranoid = -1' | sudo tee /etc/sysctl.d/99-perf.conf
sudo sysctl --system
```

### Flamegraph Tools

```bash
# Install inferno (recommended)
cargo install inferno

# Or install flamegraph-rs
cargo install flamegraph
```

## Usage

### Basic Profiling

```bash
# Profile all enabled backends
./scripts/run_perf.sh

# Profile specific backend
./scripts/run_perf.sh libvtermrs
./scripts/run_perf.sh wezterm
./scripts/run_perf.sh alacritty
```

### Generate Flamegraph

```bash
# Profile and generate interactive SVG flamegraph
./scripts/run_perf.sh -f libvtermrs

# Open in browser
firefox perf-output/*_flamegraph.svg
```

### CPU Statistics

```bash
# Get detailed CPU counter statistics
./scripts/run_perf.sh -s all
```

Output includes:
- Cycles and instructions (IPC)
- Cache references and misses
- Branch predictions and misses
- L1 data cache statistics

### Profile OSC Interceptor

```bash
# Profile terminal protocol handling
./scripts/run_perf.sh -i
./scripts/run_perf.sh -f -i  # with flamegraph
```

## Output Files

All output is saved to `perf-output/` directory:

| File | Description |
|------|-------------|
| `*_report.txt` | perf report text output (top functions by CPU%) |
| `*_stat.txt` | CPU counter statistics |
| `*_flamegraph.svg` | Interactive flamegraph (open in browser) |
| `*.perf.data` | Raw perf data (can be re-analyzed) |

## Reading Flamegraphs

Flamegraphs visualize where CPU time is spent:

- **Width** = time spent in function (wider = more time)
- **Height** = call stack depth
- **Color** = random (no meaning)
- **Click** to zoom into a function
- **Search** (Ctrl+F) to highlight functions

### Common Patterns

**Flat top**: CPU bound in a single function
```
┌─────────────────────────────────────┐
│           hot_function()            │
├─────────────────────────────────────┤
│              caller()               │
```

**Jagged top**: Time spread across many functions
```
┌───┐ ┌───┐ ┌───┐ ┌───┐ ┌───┐ ┌───┐
│ a │ │ b │ │ c │ │ d │ │ e │ │ f │
├───┴─┴───┴─┴───┴─┴───┴─┴───┴─┴───┤
│              caller()              │
```

## Profiling Tips

### 1. Use Release/Profiling Build

Debug builds have different performance characteristics:

```bash
# Script automatically uses profiling profile
cargo build --profile profiling --bin backend_bench
```

### 2. Warm Up

Run benchmarks multiple times to warm up caches:

```bash
# Run benchmark once to warm up, then profile
./target/profiling/backend_bench
./scripts/run_perf.sh -f libvtermrs
```

### 3. Isolate CPU

For consistent results, isolate CPU cores:

```bash
# Run on specific CPU
taskset -c 0 ./scripts/run_perf.sh libvtermrs
```

### 4. Disable Frequency Scaling

```bash
# Set performance governor
sudo cpupower frequency-set -g performance
```

## Interpreting Results

### perf report

```
# Overhead  Command          Shared Object        Symbol
# ........  ...............  ...................  ......................
    25.00%  backend_bench    libemacs_vtermrs.so  [.] process_input
    15.00%  backend_bench    libemacs_vtermrs.so  [.] get_cell
    10.00%  backend_bench    libc.so.6            [.] memcpy
```

- **Overhead**: Percentage of total samples
- **Command**: Process name
- **Shared Object**: Library containing the function
- **Symbol**: Function name

### perf stat

```
 Performance counter stats for './backend_bench':

     10,000,000,000      cycles                    # 3.5 GHz
      8,000,000,000      instructions              # 0.80 IPC
        500,000,000      cache-references
         50,000,000      cache-misses              # 10.0% of all cache refs
```

Key metrics:
- **IPC** (Instructions Per Cycle): Higher is better (max ~4-6 on modern CPUs)
- **Cache miss rate**: Lower is better (<5% is good)
- **Branch miss rate**: Lower is better (<2% is good)

## Example Analysis

### Finding Hot Functions

```bash
./scripts/run_perf.sh -f libvtermrs
```

If flamegraph shows `memcpy` taking 20% of time:
1. Check if data is being copied unnecessarily
2. Consider using references or `Cow<T>`
3. Look for opportunities to use `copy_from_slice` instead

### Comparing Backends

```bash
# Profile each backend
./scripts/run_perf.sh -f libvtermrs
./scripts/run_perf.sh -f wezterm
./scripts/run_perf.sh -f alacritty

# Compare flamegraphs side by side
```

### Memory Access Patterns

```bash
# Check cache behavior
./scripts/run_perf.sh -s libvtermrs
```

High cache miss rate suggests:
- Data structures not cache-friendly
- Random access patterns
- Consider restructuring data layout

## Troubleshooting

### "Permission denied" errors

```bash
echo -1 | sudo tee /proc/sys/kernel/perf_event_paranoid
```

### No symbols in flamegraph

Ensure debug symbols are available:

```bash
# Check Cargo.toml has debug info for profiling
[profile.profiling]
inherits = "release"
debug = true
strip = false
```

### Flamegraph is empty

Check perf data was recorded:

```bash
perf report -i perf-output/*.perf.data
```

### "cycles:u" not supported

Some VMs don't support hardware counters. Use software events:

```bash
perf record -e cpu-clock -g -- ./target/profiling/backend_bench
```

## See Also

- [OPTIMIZATION.md](OPTIMIZATION.md) - Optimization techniques used
- [Brendan Gregg's Flamegraph](https://www.brendangregg.com/flamegraphs.html)
- [perf wiki](https://perf.wiki.kernel.org/)
