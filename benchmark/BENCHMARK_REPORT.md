# VTerm Rendering Benchmark Report

**Generated:** 2026-01-16 01:16:33  
**Emacs Version:** 30.2  
**System:** darwin

## Single-Line Progress Bar Styles

| Style | Description | FPS | Example |
|-------|-------------|----:|--------|
| **git** | Git clone/fetch | 28,056 | `Receiving objects: 45% (450/1000)` |
| **rsync** | rsync file transfer | 27,922 | `1,234,567  45%  12.34MB/s  0:00:05` |
| **apt** | Debian apt/dpkg | 27,105 | `Progress: [45%] [####........]` |
| **wget** | GNU wget downloader | 26,067 | `45% [============>         ] 1.2M/s` |
| **cargo** | Rust cargo build | 25,749 | `   Compiling [============>    ]` |
| **yarn** | Yarn/npm with spinner | 24,378 | `⠹ Installing packages...` |
| **tqdm** | Python tqdm library | 23,467 | `███████░░░░░░░░░░░░░░░░░░░░░░░░` |
| **pip** | Python pip installer | 22,642 | `████████████░░░░░░░░░░░░░░░░░░░` |
| **rich** | Python rich library | 21,778 | `━━━━━━━━━━━━━━━─────────────────` |

## Multi-Line Progress Bar Styles

| Style | Description | Bars | FPS |
|-------|-------------|-----:|----:|
| **multi-tqdm** | tqdm multi-progress (15 bars) | 15 | 8,470 |
| **docker** | Docker pull (8 layers) | 8 | 15,810 |

## Rendering Strategy Comparison

| Scenario | Method | Ops/sec |
|----------|--------|--------:|
| Single line update | Overlay | 996,351 |
| Single line update | Text-property | 1,049,626 |
| Full screen update | Overlay | 23,519 |
| Full screen update | Text-property | 28,248 |

### Analysis

- **Single line updates:** Text-property is **1.1x faster**
- **Full screen updates:** Text-property is **1.2x faster**

## Frame Coalescing Effect

| Mode | Updates | Renders | Effective FPS | Ratio |
|------|--------:|--------:|--------------:|------:|
| no-coalescing | 1000 | 1000 | 33308 | 1.0x |
| with-coalescing | 1000 | 63 | 5129 | 15.9x |

### Why Frame Coalescing is Always Needed

Frame coalescing should **always be enabled** because:

1. **Cannot detect "rapid updates"** - Terminal has no way to know if updates are from tqdm (1000/sec) or user typing (2/sec)
2. **No downside** - Coalescing at 144fps is imperceptible to humans
3. **Massive CPU savings** - Reduces render calls by 10-100x during rapid output

```
Without coalescing:  1000 updates/sec → 1000 renders → CPU 100%
With coalescing:     1000 updates/sec →  144 renders → CPU ~14%  (default)
With 60fps:          1000 updates/sec →   60 renders → CPU ~6%
With 30fps:          1000 updates/sec →   30 renders → CPU ~3%
```

## Frame Rate Configuration

Configure via `vterm-ext-frame-rate` or `M-x vterm-ext-set-frame-rate`:

| FPS | Use Case | CPU Usage (at 1000 updates/sec) |
|----:|----------|--------------------------------:|
| 144 | High refresh monitors (default) | ~14% |
| 60 | Standard monitors | ~6% |
| 30 | Battery saving | ~3% |
| 0 | Disabled (not recommended) | 100% |

## Recommendations

| Use Case | Recommended Method | Reason |
|----------|-------------------|--------|
| Progress bars (tqdm, npm, cargo) | Overlay | Partial line updates |
| TUI apps (htop, ratatui) | Text-property (batch) | Full screen redraw |
| Multi-line progress | Overlay | Line-by-line updates |
| Any rapid output | Frame coalescing (144fps default) | Always enable |
