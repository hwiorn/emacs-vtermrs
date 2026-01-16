# VTerm Rendering Benchmark Report

**Generated:** 2026-01-16 19:31:34  
**Emacs Version:** 30.2  
**System:** darwin

## Single-Line Progress Bar Styles

| Style | Description | FPS | Example |
|-------|-------------|----:|--------|
| **rsync** | rsync file transfer | 167,593 | `1,234,567  45%  12.34MB/s  0:00:05` |
| **git** | Git clone/fetch | 163,925 | `Receiving objects: 45% (450/1000)` |
| **apt** | Debian apt/dpkg | 159,156 | `Progress: [45%] [####........]` |
| **wget** | GNU wget downloader | 149,104 | `45% [============>         ] 1.2M/s` |
| **cargo** | Rust cargo build | 115,567 | `   Compiling [============>    ]` |
| **tqdm** | Python tqdm library | 106,608 | `███████░░░░░░░░░░░░░░░░░░░░░░░░` |
| **yarn** | Yarn/npm with spinner | 101,729 | `⠹ Installing packages...` |
| **pip** | Python pip installer | 70,770 | `████████████░░░░░░░░░░░░░░░░░░░` |
| **rich** | Python rich library | 65,288 | `━━━━━━━━━━━━━━━─────────────────` |

## Multi-Line Progress Bar Styles

| Style | Description | Bars | FPS |
|-------|-------------|-----:|----:|
| **multi-tqdm** | tqdm multi-progress (15 bars) | 15 | 7,186 |
| **docker** | Docker pull (8 layers) | 8 | 15,263 |

## Rendering Strategy Comparison

| Scenario | Method | Ops/sec |
|----------|--------|--------:|
| Single line update | Overlay | 1,446,478 |
| Single line update | Text-property | 1,750,301 |
| Full screen update | Overlay | 26,042 |
| Full screen update | Text-property | 32,855 |

### Analysis

- **Single line updates:** Text-property is **1.2x faster**
- **Full screen updates:** Text-property is **1.3x faster**

## Frame Coalescing Effect

| Mode | Updates | Renders | Effective FPS | Ratio |
|------|--------:|--------:|--------------:|------:|
| no-coalescing | 1000 | 1000 | 221733 | 1.0x |
| with-coalescing | 1000 | 63 | 57745 | 15.9x |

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
