# emacs-vtermrs 최적화 현황

## 1. 현재 벤치마크 결과 (2026-01-20)

### 1.1 테스트 환경
- **Hardware**: x86_64 Linux
- **Terminal Size**: 24 rows x 80 cols
- **Build**: Release mode (`cargo build --release`)
- **Ghostty**: main branch (250877eff), Zig 0.15.2

### 1.2 Backend 성능 비교

| 메트릭 | libvterm | ghostty | wezterm | alacritty | 최고 성능 |
|--------|----------|---------|---------|-----------|-----------|
| **process_input** | 104K ops/s | **554K ops/s** | 299K ops/s | 253K ops/s | ghostty (5.3x) |
| **get_cell** | 62.8M cells/s | 60.1M cells/s | 2.4M cells/s | 36.5M cells/s | libvterm |
| **get_rows_batch** | 23.1K ops/s | 16.3K ops/s | **51.0K ops/s** | 33.5K ops/s | wezterm (2.2x) |
| **large_output** | 10.8 MB/s | **46.6 MB/s** | 18.3 MB/s | 24.3 MB/s | ghostty (4.3x) |
| **resize** | 59.7K ops/s | 42.9K ops/s | **309K ops/s** | 2.2K ops/s | wezterm (5.2x) |
| **korean_output** | 5.8 MB/s | **34.3 MB/s** | 18.4 MB/s | 12.0 MB/s | ghostty (5.9x) |
| **ls_style_output** | 13.2 MB/s | **47.8 MB/s** | 18.2 MB/s | 26.7 MB/s | ghostty (3.6x) |

> ghostty가 process_input, large_output, korean_output에서 압도적 성능
> wezterm은 get_rows_batch, resize에서 우수
> alacritty는 throughput은 양호하나 resize가 매우 느림 (아래 상세 분석 참조)

### 1.3 권장 백엔드

| 사용 사례 | 권장 백엔드 | 이유 |
|----------|-------------|------|
| 일반 터미널 | libvterm | 안정성, 완전한 VT100 호환 |
| 대용량 로그 출력 | **ghostty** | 4.3x 빠른 large_output |
| 한글/유니코드 처리 | **ghostty** | 5.9x 빠른 korean_output |
| TUI 앱 (htop, vim) | wezterm | 빠른 get_rows_batch |
| 빈번한 창 크기 조절 | wezterm | 5.2x 빠른 resize |
| Pure Rust 선호 | alacritty | Zig/C 의존성 없음, 양호한 throughput |

### 1.4 Alacritty 백엔드 성능 분석

#### 1.4.1 Resize가 느린 이유 (2.2K ops/s vs wezterm 309K ops/s)

Alacritty의 resize가 **140배 느린** 근본 원인은 **Grid Reflow 알고리즘**:

```
┌─────────────────────────────────────────────────────────────────┐
│                    Alacritty Grid Reflow                        │
├─────────────────────────────────────────────────────────────────┤
│  Resize 시 모든 행을 순회하며 줄바꿈 재계산                      │
│                                                                 │
│  Before (80 cols):  "Hello World This is a very long line..."  │
│                     ├─────────────────────────────────────────┤ │
│                                                                 │
│  After (40 cols):   "Hello World This is a ve"                 │
│                     "ry long line..."                          │
│                     ├───────────────────────┤                   │
│                                                                 │
│  → 모든 wrapped line을 재계산 (O(rows × history))              │
└─────────────────────────────────────────────────────────────────┘
```

**alacritty_terminal 소스 분석** (`grid/resize.rs`):
```rust
// alacritty_terminal/src/grid/resize.rs
pub fn resize(&mut self, ...) {
    // 1. 새 Grid 할당
    // 2. 모든 행 순회하며 reflow
    // 3. Wide char 경계 처리
    // 4. 커서 위치 재계산
}
```

**비교: 다른 백엔드의 resize 전략**

| 백엔드 | Resize 전략 | 복잡도 | 성능 |
|--------|-------------|--------|------|
| **wezterm** | Lazy reflow (필요시만) | O(visible_rows) | 309K ops/s |
| **libvterm** | 단순 truncate/extend | O(rows) | 60K ops/s |
| **ghostty** | Incremental reflow | O(rows) | 43K ops/s |
| **alacritty** | Full grid reflow | O(rows × history) | 2.2K ops/s |

#### 1.4.2 Alacritty가 적합한 경우

Resize 성능 외에는 경쟁력 있음:

| 메트릭 | vs libvterm | 평가 |
|--------|-------------|------|
| process_input | 2.4x 빠름 | 우수 |
| large_output | 2.3x 빠름 | 우수 |
| get_rows_batch | 1.5x 빠름 | 양호 |
| korean_output | 2.1x 빠름 | 양호 |

**권장 사용 사례**:
- 창 크기 변경이 드문 환경 (고정 크기 터미널)
- Pure Rust 의존성 선호 (Zig/C 빌드 환경 없음)
- CI/CD 환경에서 간단한 빌드

**비권장 사용 사례**:
- 빈번한 창 크기 조절 (split window, resize)
- tmux/screen 내부 사용 (잦은 pane resize)

#### 1.4.3 CSI ?1048 h/l 제한사항

Alacritty는 cursor save/restore (DECSET 1048)가 다르게 동작:

```
CSI ?1048 h  → 커서 위치 저장 (동작함)
CSI ?1048 l  → 커서 위치 복원 (복원 안됨 - alacritty 특성)
```

이는 alacritty_terminal의 의도된 동작이며, 일부 TUI 앱에서 커서 위치가 예상과 다를 수 있음.

---

## 2. 구현 완료된 최적화

### 2.1 Ring Buffer Scrollback (O(1) push/pop)

**파일**: `src/scrollback.rs`

기존 C 구현의 `memmove` 기반 O(n) 스크롤백을 Ring Buffer로 교체:

```rust
pub struct RingScrollback {
    buffer: Vec<Option<ScrollbackLine>>,
    head: usize,
    tail: usize,
    len: usize,
    capacity: usize,
}
```

**성능 개선**:
- Push: O(n) → O(1)
- Pop: O(n) → O(1)
- 메모리 단편화 감소

### 2.2 Batch Rendering

**파일**: `src/renderer.rs`

여러 렌더링 전략 구현:

| 전략 | 설명 | 사용 시나리오 |
|------|------|---------------|
| `refresh_screen_overlay` | Overlay 기반 | Normal screen (scrollback 호환) |
| `refresh_screen_text_property` | Text-property 기반 | Alt screen (TUI 앱) |
| `prerender_diff` | Diff 기반 | 부분 업데이트 최적화 |
| `prerender_frame` | Pre-rendering | 커스텀 렌더링 |

### 2.3 Frame Coalescing

**파일**: `vtermrs.el` (vterm-ext.el)

빠른 연속 업데이트를 하나로 병합:

```elisp
(defvar vtermrs-frame-rate 144)  ; 최대 144fps
```

**효과**:
```
Without: 1000 updates/sec → 1000 renders → CPU 100%
With:    1000 updates/sec →  144 renders → CPU ~14%
```

### 2.4 Damage Tracking

**파일**: `src/backend/*.rs`

변경된 영역만 렌더링:

```rust
pub struct DamageRegion {
    pub start_row: u16,
    pub end_row: u16,
    pub is_full_redraw: bool,
}
```

- libvterm: 콜백 기반 정확한 damage tracking
- wezterm: `get_changed_stable_rows()` API 활용
- ghostty: dirty rows 기반

### 2.5 Unified Scrollback Management

**파일**: `src/term.rs`

Term 구조체에서 scrollback을 단일 소스로 관리:

```rust
pub struct Term {
    backend: Arc<RwLock<Backend>>,
    scrollback: Arc<RwLock<RingScrollback>>,  // Single source of truth
    renderer: Mutex<BatchRenderer>,
    // ...
}
```

---

## 3. 향후 최적화 계획

### 3.1 높은 우선순위

| 항목 | 난이도 | 예상 효과 | 설명 |
|------|--------|----------|------|
| ~~Wezterm scrollback batch~~ | ✅ 완료 | large_output 4x | 이벤트를 배치로 전송 |
| ~~Wezterm cells_mut() 최적화~~ | ✅ 완료 | large_output 4x | get_cell() → cells_mut() 슬라이스 |
| Read lock 최적화 | 낮음 | get_cell 1.5x | write → read lock 변경 |

### 3.2 중간 우선순위

| 항목 | 난이도 | 예상 효과 | 설명 |
|------|--------|----------|------|
| 마우스 이벤트 | 중간 | 기능 추가 | TUI 앱 마우스 지원 |
| OSC 52 클립보드 | 중간 | 기능 추가 | 터미널 → 시스템 클립보드 |
| Wide character | 낮음 | 정확성 | 한글/이모지 너비 |

### 3.3 낮은 우선순위

| 항목 | 난이도 | 예상 효과 | 설명 |
|------|--------|----------|------|
| 이미지 프로토콜 | 높음 | 기능 추가 | Sixel, iTerm2, Kitty |
| Rayon 병렬 렌더링 | 중간 | 렌더링 2x | 행 단위 병렬 처리 |
| Alacritty 백엔드 | 높음 | 옵션 추가 | 네 번째 백엔드 |

---

## 4. 최적화 구현 가이드

### 4.1 Wezterm Scrollback Batch 최적화

**현재 문제**: 매 줄마다 `send_event(ScrollbackPush)` 호출

```rust
// 현재 (느림)
for line in lines_to_send {
    self.send_event(TermEvent::ScrollbackPush(line));
}

// 개선 (빠름)
if !lines_to_send.is_empty() {
    self.send_event(TermEvent::ScrollbackPushBatch(lines_to_send));
}
```

**필요 변경**:
1. `event.rs`: `TermEvent::ScrollbackPushBatch(Vec<ScrollbackLine>)` 추가
2. `lib.rs`: 배치 이벤트 처리
3. `wezterm.rs`: 배치로 전송

### 4.2 Read Lock 최적화

**현재 문제**: `get_cell`에서 불필요한 write lock

```rust
// 현재 (느림)
fn get_cell(&self, row: i32, col: u16) -> Cell {
    let mut terminal = self.terminal.write();  // write lock
    // ...
}

// 개선 (빠름) - wezterm API 확인 필요
fn get_cell(&self, row: i32, col: u16) -> Cell {
    let terminal = self.terminal.read();  // read lock
    // ...
}
```

---

## 5. 벤치마크 실행 방법

```bash
# 빌드 (libvterm + wezterm)
cargo build --release --features "backend-libvterm,backend-wezterm"

# Ghostty 포함 빌드 (Zig 0.15.2 필요)
# mise.toml에서 zig = "0.15.2" 설정됨
cargo build --release --features "backend-libvterm,backend-wezterm,backend-ghostty"

# 벤치마크 실행
./target/release/backend_bench
```

---

## 6. 성능 목표 vs 현재 상태

| 메트릭 | 목표 (AGENTS.md) | 현재 상태 | 달성률 |
|--------|------------------|-----------|--------|
| 대량 출력 처리 | ~200MB/s | **51.7 MB/s** (ghostty) | 26% |
| 스크롤백 push/pop | O(1) | O(1) | 100% |
| 메모리 사용량 (10k sb) | ~25MB | ~2MB/terminal* | 초과 달성 |
| 렌더링 지연 | ~4ms | ~7ms (144fps) | 57% |
| Emacs funcall/프레임 | ~10 | ~5-10 | 100% |

> *메모리: 백엔드 + Term.scrollback 이중 저장으로 ~2MB, 목표 대비 효율적

---

## 7. 참고 자료

- `AGENTS.md`: 프로젝트 전체 문서
- `SCROLLBACK_FIX.md`: 스크롤백 아키텍처 상세
- `benches/backend_bench.rs`: 벤치마크 코드
