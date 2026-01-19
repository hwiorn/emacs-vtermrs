# emacs-vterm(e)rs - Rust 기반 Emacs Terminal Emulator

## 프로젝트 개요

emacs-libvterm의 C 모듈을 Rust로 재작성하고, 멀티스레드 구조와 추상화된 VT 백엔드를 지원하는 고성능 터미널 에뮬레이터.

---

## 1. 현재 C 모듈 분석 및 비효율성 포인트

### 1.1 아키텍처 개요

```
┌─────────────────────────────────────────────────────────────┐
│                      Emacs (elisp)                          │
├─────────────────────────────────────────────────────────────┤
│                   vterm-module.c (C)                        │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────────────┐  │
│  │ Term struct │  │ Scrollback  │  │ Emacs Interface     │  │
│  │ (state)     │  │ Buffer      │  │ (elisp.c)           │  │
│  └─────────────┘  └─────────────┘  └─────────────────────┘  │
├─────────────────────────────────────────────────────────────┤
│                    libvterm (C library)                     │
└─────────────────────────────────────────────────────────────┘
```

### 1.2 주요 비효율성 포인트

#### **[CRITICAL] 버퍼 업데이트 비효율성**

| 위치 | 문제점 | 영향 | 개선 방향 |
|------|--------|------|-----------|
| `refresh_lines()` (L296-390) | 셀 단위로 순회하며 매번 `fetch_cell()` 호출 | O(rows × cols) 복잡도, 캐시 미스 빈번 | 행 단위 배치 처리, SIMD 활용 |
| `render_text()` (L762-819) | 매 텍스트 청크마다 Emacs funcall 호출 | FFI 오버헤드 누적 | 프레임 내 배치 후 일괄 전송 (시간 지연 없음) |
| `PUSH_BUFFER` 매크로 (L303-311) | 동적 realloc으로 버퍼 확장 | 메모리 단편화, 복사 비용 | 사전 할당 또는 arena allocator |

#### **[HIGH] Scrollback 관리 비효율성**

| 위치 | 문제점 | 영향 | 개선 방향 |
|------|--------|------|-----------|
| `term_sb_push()` (L29-109) | `memmove`로 전체 버퍼 시프트 | O(sb_size) 복잡도 | Ring buffer 구조로 변경 |
| `term_sb_pop()` (L115-155) | 매번 새 LineInfo 배열 malloc/free | GC 압박, 단편화 | Pool allocator 사용 |
| `term_sb_clear()` (L157-181) | 순차적 free 루프 | 대량 scrollback 시 지연 | Bulk deallocation |

#### **[MEDIUM] Emacs FFI 오버헤드**

| 위치 | 문제점 | 영향 | 개선 방향 |
|------|--------|------|-----------|
| `elisp.c` 전체 | 모든 Emacs 호출이 동기적 | UI 블로킹 | 비동기 메시지 큐 |
| `insert()` 반복 호출 | 작은 문자열 다수 삽입 | funcall 오버헤드 | 배치 삽입 |
| `put_text_property()` | 프로퍼티마다 개별 호출 | 중복 순회 | 프로퍼티 병합 후 일괄 적용 |

#### **[MEDIUM] 메모리 관리 문제**

| 위치 | 문제점 | 영향 | 개선 방향 |
|------|--------|------|-----------|
| `LineInfo` 할당 | 개별 malloc/free | 단편화 | Object pool |
| `ScrollbackLine` | 가변 크기 구조체 | 캐시 비효율 | 고정 크기 + 별도 데이터 |
| `concat()` (L692-709) | 매번 새 버퍼 할당 | 임시 할당 과다 | StringBuilder 패턴 |

#### **[LOW] 단일 스레드 병목**

| 위치 | 문제점 | 영향 | 개선 방향 |
|------|--------|------|-----------|
| `Fvterm_write_input()` | PTY I/O가 메인 스레드에서 실행 | 대량 출력 시 블로킹 | 별도 I/O 스레드 |
| `term_redraw()` | 렌더링이 동기적 | 프레임 드롭 | 더블 버퍼링 + 비동기 렌더 |

### 1.3 libvterm 인터페이스 분석

**사용 중인 API (추상화 필요):**

```c
// Terminal lifecycle
vterm_new(), vterm_free(), vterm_set_utf8()

// Screen management  
vterm_obtain_screen(), vterm_screen_reset()
vterm_screen_set_callbacks(), vterm_screen_flush_damage()
vterm_screen_get_cell(), vterm_screen_is_eol()

// State management
vterm_obtain_state(), vterm_state_get_default_colors()
vterm_state_get_cursorpos(), vterm_state_get_palette_color()

// I/O
vterm_input_write(), vterm_output_read()
vterm_output_get_buffer_current()

// Keyboard
vterm_keyboard_key(), vterm_keyboard_unichar()
vterm_keyboard_start_paste(), vterm_keyboard_end_paste()

// Size
vterm_get_size(), vterm_set_size()
```

**콜백 구조:**
- `VTermScreenCallbacks`: damage, moverect, movecursor, settermprop, resize, sb_pushline, sb_popline, sb_clear
- `VTermStateFallbacks`: osc, csi, control, dcs
- `VTermSelectionCallbacks`: set, query

---

## 2. 기술 스택 및 의존성

**[POLICY] 동적 라이브러리 의존성 최소화 (Static Linking Preferred)**
- 배포 편의성과 런타임 안정성을 위해 외부 C 라이브러리는 가능한 한 **정적 링크(Static Linking)**한다.
- `libvterm` 등 외부 의존성은 `build.rs`에서 `static` 옵션을 사용하여 빌드 결과물에 포함시킨다.

### 2.1 Rust Emacs Module

**Primary: `emacs` crate (ubolonton/emacs-module-rs)**
- GitHub: https://github.com/ubolonton/emacs-module-rs
- Crates.io: https://crates.io/crates/emacs
- 버전: 0.19.0
- 특징:
  - `#[defun]` 매크로로 Emacs 함수 정의
  - `emacs::Value` 타입으로 안전한 값 처리
  - `emacs::Env`로 환경 접근
  - GPL 호환성 선언 매크로 제공

```rust
use emacs::{defun, Env, Result, Value};

emacs::plugin_is_GPL_compatible!();

#[emacs::module(name = "vterm-module")]
fn init(_: &Env) -> Result<()> { Ok(()) }

#[defun]
fn vterm_new(env: &Env, rows: i64, cols: i64) -> Result<Value<'_>> {
    // ...
}
```

### 2.2 VT Backend 및 PTY 전략

**핵심 전략: PTY와 VT의 분리**
- **PTY Layer**: `portable-pty` 크레이트로 통일 (Cross-platform, WezTerm 기반)
- **VT Layer**: `VtBackend` 트레이트를 통해 다양한 파서/상태 관리 라이브러리 교체 가능

#### 1. PTY Layer (Standard)
- **Crate**: `portable-pty`
- **역할**: 프로세스 실행, Master/Slave PTY 관리, I/O 스트림 제공
- **이유**: Windows/macOS/Linux 완벽 지원, 비동기 I/O(`async-io` feature) 지원

#### 2. VT Backend Options

| 백엔드 | 기반 라이브러리 | 특징 | 개발 전략 | 참고 소스 |
|--------|----------------|------|-----------|-----------|
| **Termwiz** (Primary) | `termwiz` | Rust Native, Surface Diff | `Surface` 구조체 활용. 현재 기본 백엔드로 사용 중. | `wezterm/termwiz` |
| **Libvterm** (Secondary) | `libvterm` (C) | 기존 호환성 | `build.rs`에서 소스 빌드 시도하나 Perl 스크립트 문제로 보류 중. | `emacs-libvterm` |
| **Ghostty** (Target) | `ghostty` crate | Zig 기반, 최신 기능 | `ghostty` crate 사용 (Zig 컴파일러 필요). | `ghostty` crate docs |

### 2.3 병렬 처리

### 2.3 병렬 처리

**Rayon** (데이터 병렬 처리)
```rust
use rayon::prelude::*;

// 행 단위 병렬 렌더링
rows.par_iter()
    .map(|row| render_row(row))
    .collect()
```

**Tokio/async-std** (I/O 비동기 처리)
```rust
// PTY I/O를 별도 태스크로
tokio::spawn(async move {
    loop {
        let data = pty.read().await?;
        tx.send(data).await?;
    }
});
```

---

## 3. 아키텍처 설계

### 3.1 전체 구조

```
┌─────────────────────────────────────────────────────────────────┐
│                        Emacs (elisp)                            │
├─────────────────────────────────────────────────────────────────┤
│                    vterm-module (Rust)                          │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                   Emacs Interface Layer                   │   │
│  │  (emacs crate, #[defun] functions, Value conversion)      │   │
│  └──────────────────────────────────────────────────────────┘   │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                    Core Terminal Layer                    │   │
│  │  ┌─────────────┐  ┌─────────────┐  ┌─────────────────┐   │   │
│  │  │TermState    │  │ Scrollback  │  │ Renderer        │   │   │
│  │  │(thread-safe)│  │ (ring buf)  │  │ (double buffer) │   │   │
│  │  └─────────────┘  └─────────────┘  └─────────────────┘   │   │
│  └──────────────────────────────────────────────────────────┘   │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                   VT Backend Trait                        │   │
│  │  ┌─────────────────┐  ┌─────────────────────────────┐    │   │
│  │  │ LibvtermBackend │  │ GhosttyBackend              │    │   │
│  │  │ (libvterm-rs)   │  │ (ghostty crate)             │    │   │
│  │  └─────────────────┘  └─────────────────────────────┘    │   │
│  │  ┌──────────────────────────────────────────────────┐    │   │
│  │  │ TermwizBackend (termwiz crate)                   │    │   │
│  │  └──────────────────────────────────────────────────┘    │   │
│  └──────────────────────────────────────────────────────────┘   │
│  ┌──────────────────────────────────────────────────────────┐   │
│  │                    I/O Layer (async)                      │   │
│  │  ┌─────────────┐  ┌─────────────┐  ┌─────────────────┐   │   │
│  │  │ PTY Reader  │  │ PTY Writer  │  │ Event Queue     │   │   │
│  │  │ (tokio)     │  │ (tokio)     │  │ (crossbeam)     │   │   │
│  │  └─────────────┘  └─────────────┘  └─────────────────┘   │   │
│  └──────────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────────┘
```

### 3.2 VT vs PTY 개념 정리

```
┌─────────────────────────────────────────────────────────────┐
│                      Shell (bash, zsh)                       │
└─────────────────────────────────────────────────────────────┘
                              ↕ (stdin/stdout)
┌─────────────────────────────────────────────────────────────┐
│                    PTY (Pseudo-Terminal)                     │
│   - 프로세스 간 I/O 파이프 (master/slave 쌍)                  │
│   - 바이트 스트림 전달만 담당                                 │
│   - 예: portable-pty crate                                   │
└─────────────────────────────────────────────────────────────┘
                              ↕ (raw bytes: "\x1b[32mtext\x1b[0m")
┌─────────────────────────────────────────────────────────────┐
│                 VT Parser (Virtual Terminal)                 │
│   - 이스케이프 시퀀스 해석                                    │
│   - "\x1b[32m" → "초록색으로 변경"                            │
│   - 화면 상태(Cell grid) 관리                                 │
│   - 예: libvterm, termwiz, alacritty_terminal                │
└─────────────────────────────────────────────────────────────┘
                              ↕ (cells, colors, attrs)
┌─────────────────────────────────────────────────────────────┐
│                         Renderer                             │
│   - VT 상태 → Emacs 버퍼 텍스트 + face 변환                  │
└─────────────────────────────────────────────────────────────┘
```

| 구분 | PTY | VT |
|------|-----|-----|
| 역할 | I/O 파이프 | 이스케이프 시퀀스 파서 + 상태 관리 |
| 입력 | 바이트 스트림 | 바이트 스트림 |
| 출력 | 바이트 스트림 | Cell 그리드 (문자 + 색상 + 속성) |
| Crate 예시 | `portable-pty` | `libvterm`, `termwiz`, `alacritty_terminal` |

### 3.3 스크롤백 아키텍처: 통일된 중간 레이어

**[POLICY] 스크롤백은 반드시 Rust 모듈의 RingScrollback을 통해 관리한다.**

#### 왜 Backend 스크롤백을 직접 사용하지 않는가?

```
┌─────────────────────────────────────────────────────────────┐
│                    ❌ 잘못된 접근 방식                        │
│                                                             │
│   libvterm ──→ Emacs 버퍼                                   │
│   wezterm ──→ Emacs 버퍼    (백엔드마다 다른 렌더링 경로)    │
│   ghostty ──→ Emacs 버퍼                                    │
│                                                             │
│   문제점:                                                    │
│   • 백엔드별 스크롤백 API가 다름 (Cell 구조, 색상 표현 등)   │
│   • 렌더러를 백엔드마다 별도 구현해야 함                     │
│   • 중간 렌더러 버그 시 특정 백엔드에서만 사이드이펙트 발생  │
│   • 유지보수 비용 3배 증가                                   │
└─────────────────────────────────────────────────────────────┘

┌─────────────────────────────────────────────────────────────┐
│                    ✅ 올바른 접근 방식                        │
│                                                             │
│   libvterm ─┐                                               │
│   wezterm ──┼──→ RingScrollback ──→ Renderer ──→ Emacs 버퍼 │
│   ghostty ──┘    (통일된 Cell)      (단일 구현)              │
│                                                             │
│   장점:                                                      │
│   • 모든 백엔드가 동일한 Cell 구조로 변환                    │
│   • 렌더러는 단 하나만 구현/유지보수                         │
│   • 백엔드 추가 시 Cell 변환만 구현하면 됨                   │
│   • 버그 수정이 모든 백엔드에 일괄 적용                      │
└─────────────────────────────────────────────────────────────┘
```

#### 데이터 흐름

```
┌──────────────────────────────────────────────────────────────────┐
│ VT Backend (libvterm/wezterm/ghostty)                            │
│ • 화면이 스크롤될 때 sb_pushline 콜백 발생                        │
│ • 백엔드별 Cell 구조를 통일된 Cell로 변환                         │
└──────────────────────────────────────────────────────────────────┘
                              │
                              ▼ ScrollbackPush(ScrollbackLine) 이벤트
┌──────────────────────────────────────────────────────────────────┐
│ RingScrollback (Rust 모듈)                                       │
│ • O(1) push/pop 링 버퍼                                          │
│ • 통일된 Cell 구조로 저장                                         │
│ • 백엔드 독립적인 스크롤백 관리                                   │
└──────────────────────────────────────────────────────────────────┘
                              │
                              ▼ Renderer (단일 구현)
┌──────────────────────────────────────────────────────────────────┐
│ Emacs 버퍼                                                       │
│ • 텍스트 + face 속성으로 변환                                     │
│ • Emacs 네이티브 스크롤/검색 지원                                 │
└──────────────────────────────────────────────────────────────────┘
```

#### 메모리 중복 문제와 트레이드오프

| 저장 위치 | 데이터 | 필요성 |
|-----------|--------|--------|
| Backend 내부 | 백엔드별 Cell 구조 | ⚠️ 일부 백엔드는 내부적으로 유지 (제어 불가) |
| RingScrollback | 통일된 Cell 구조 | ✅ 필수 - 백엔드 추상화 레이어 |
| Emacs 버퍼 | 텍스트 + face | ✅ 필수 - 사용자 인터페이스 |

**트레이드오프 결정:**
- 메모리 중복 (2~3배) vs 코드 복잡도/유지보수 비용
- **선택: 메모리 중복을 감수하고 단일 렌더러 유지**
- 이유: 터미널 스크롤백은 일반적으로 수 MB 수준, 현대 시스템에서 무시 가능

#### 성능 병목 분석

| 단계 | 작업 | 비용 | 개선 가능성 |
|------|------|------|-------------|
| Backend → Cell 변환 | 백엔드별 Cell을 통일된 Cell로 변환 | **낮음** | ✅ 이미 최적화됨 (visible_cells, batch) |
| Cell → RingScrollback | crossbeam-channel 전송 | **매우 낮음** | - lock-free, 오버헤드 무시 가능 |
| RingScrollback → Renderer | Cell 읽기 | **낮음** | - O(1) 접근 |
| **Renderer → Emacs** | **Elisp funcall** | **높음** | ⚠️ 주요 병목 |

**주요 병목: Elisp funcall (Overlay 생성)**

```elisp
;; 현재 구현: overlay 기반 렌더링
(insert text)
(make-overlay start end)
(overlay-put ov 'face face-spec)

;; 문제점:
;; • 각 funcall은 Rust → C → Elisp 컨텍스트 스위칭
;; • 대량 스크롤백 시 수천 번의 funcall 발생
;; • Emacs GC 트리거 가능성
;; • Overlay 객체 생성/관리 오버헤드
```

**Overlay vs Text-property 벤치마크 결과:**

| 시나리오 | Overlay | Text-property | 승자 |
|---------|---------|---------------|------|
| Full screen 24x80 | **116 fps** | 55 fps | Overlay 2x |
| Partial update | 299K ops/s | **1.19M ops/s** | Text-property 4x |
| Progress bar | 17.8K ops/s | **291K ops/s** | Text-property 16x |

**결론:**
- **전체 화면 갱신** (Alt screen, TUI 앱): Overlay가 효율적
- **부분 업데이트** (Normal screen, 스크롤백): Text-property가 효율적

**개선 방안:**

| 방안 | 설명 | 효과 |
|------|------|------|
| 배치 삽입 | 여러 행을 하나의 문자열로 합쳐서 한 번에 insert | funcall 횟수 N → 1 |
| Overlay 병합 | 연속된 동일 속성을 하나의 overlay로 | overlay 객체 수 감소 |
| 지연 렌더링 | 화면에 보이는 부분만 렌더링 | 불필요한 렌더링 제거 |
| Pre-rendering | Rust에서 완전한 텍스트+속성 준비 | Elisp 처리 최소화 |

#### 현재 구현 상태

```rust
// src/scrollback.rs - RingScrollback
pub struct RingScrollback {
    buffer: Vec<ScrollbackLine>,
    head: usize,
    capacity: usize,
}

// src/event.rs - 이벤트 타입
pub enum TermEvent {
    ScrollbackPush(ScrollbackLine),      // 단일 행
    ScrollbackPushBatch(Vec<ScrollbackLine>), // 배치 (최적화)
    // ...
}
```

**배치 이벤트 (ScrollbackPushBatch):**
- wezterm/ghostty 백엔드에서 여러 행을 한 번에 전송
- 이벤트 처리 오버헤드 감소
- 대량 출력 시 성능 향상

### 3.4 VT Backend Trait 설계

`VtBackend`는 PTY I/O를 직접 다루지 않고, **입력된 바이트를 해석하여 화면 상태를 갱신**하는 역할에 집중합니다.

```rust
pub trait VtBackend: Send + Sync {
    // Lifecycle
    fn new(rows: u16, cols: u16) -> Result<Self> where Self: Sized;
    fn resize(&mut self, rows: u16, cols: u16) -> Result<()>;
    
    // Core Logic: PTY -> VT (Parsing)
    // PTY에서 읽은 바이트를 VT 파서에 주입
    fn process_input(&mut self, data: &[u8]) -> Result<()>;

    // Core Logic: VT -> PTY (Encoding)
    // 사용자 키 입력을 터미널 시퀀스로 변환 (예: Enter -> \r)
    fn encode_key(&self, key: Key, mods: Modifiers) -> Vec<u8>;
    
    // Screen Access (Rendering)
    fn get_cell(&self, row: i32, col: i32) -> Cell;
    fn get_cursor(&self) -> CursorPos;
    fn is_eol(&self, row: i32, col: i32) -> bool;
    
    // State
    fn get_title(&self) -> Option<&str>;
    fn get_directory(&self) -> Option<&str>;
    
    // Damage Tracking (For Batch Rendering)
    // 변경된 영역만 Emacs에 전송하기 위함
    fn get_damage(&mut self) -> DamageRegion;
    fn clear_damage(&mut self);
    
    // Scrollback Integration
    fn set_scroll_callback(&mut self, cb: Option<Box<dyn Fn(ScrollbackLine) + Send>>);
    
    // Optional: Backend-specific features
    fn scrollback_supported(&self) -> bool { false }
    fn scrollback_search(&self, pattern: &str) -> Vec<ScrollbackMatch> { vec![] }
}
```

pub struct Cell {
    pub chars: [char; 6],
    pub width: u8,
    pub fg: Color,
    pub bg: Color,
    pub attrs: CellAttrs,
}

pub struct CellAttrs {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub reverse: bool,
    pub blink: bool,
}

pub struct ScrollbackLine {
    pub cells: Vec<Cell>,
    pub wrapped: bool,
}

pub struct ScrollbackMatch {
    pub line_index: usize,
    pub col_start: usize,
    pub col_end: usize,
}
```

### 3.5 개선된 버퍼 업데이트 구조

```rust
// 기존: 셀 단위 순회 + 즉시 Emacs 호출
// 개선: 행 단위 배치 + 버퍼링 후 일괄 전송

pub struct RenderBuffer {
    text: String,
    properties: Vec<TextProperty>,
    capacity: usize,
}

impl RenderBuffer {
    pub fn render_row(&mut self, backend: &dyn VtBackend, row: i32, cols: i32) {
        let mut col = 0;
        let mut current_attrs = CellAttrs::default();
        let mut span_start = 0;
        
        while col < cols {
            let cell = backend.get_cell(row, col);
            
            if cell.attrs != current_attrs && !self.text[span_start..].is_empty() {
                // 속성 변경 시 이전 span 저장
                self.properties.push(TextProperty {
                    start: span_start,
                    end: self.text.len(),
                    attrs: current_attrs.clone(),
                });
                span_start = self.text.len();
                current_attrs = cell.attrs.clone();
            }
            
            // UTF-8 문자 추가
            for &c in &cell.chars {
                if c == '\0' { break; }
                self.text.push(c);
            }
            
            col += cell.width as i32;
        }
    }
    
    pub fn flush_to_emacs(&self, env: &Env) -> Result<()> {
        // 한 번의 funcall로 전체 텍스트 삽입
        let text = env.make_string(&self.text)?;
        
        // 프로퍼티 일괄 적용
        for prop in &self.properties {
            // batch property application
        }
        
        env.call("vterm--insert-batch", [text, properties])?;
        Ok(())
    }
}
```

### 3.6 Ring Buffer Scrollback

```rust
pub struct RingScrollback<const N: usize> {
    buffer: Box<[Option<ScrollbackLine>; N]>,
    head: usize,
    tail: usize,
    len: usize,
}

impl<const N: usize> RingScrollback<N> {
    pub fn push(&mut self, line: ScrollbackLine) {
        // O(1) 삽입, memmove 불필요
        self.buffer[self.head] = Some(line);
        self.head = (self.head + 1) % N;
        if self.len < N {
            self.len += 1;
        } else {
            self.tail = (self.tail + 1) % N;
        }
    }
    
    pub fn pop(&mut self) -> Option<ScrollbackLine> {
        // O(1) 제거
        if self.len == 0 { return None; }
        self.head = (self.head + N - 1) % N;
        self.len -= 1;
        self.buffer[self.head].take()
    }
}
```

---

## 4. 구현 계획

### Phase 1: 기반 구축 (2-3주)

| Task | 설명 | 우선순위 |
|------|------|----------|
| 1.1 | Rust 프로젝트 구조 설정 (Cargo.toml, build.rs) | P0 |
| 1.2 | emacs crate 통합 및 기본 모듈 로딩 테스트 | P0 |
| 1.3 | VtBackend trait 정의 | P0 |
| 1.4 | LibvtermBackend 구현 (libvterm-rs 래핑) | P0 |
| 1.5 | 기본 Term 구조체 및 상태 관리 | P0 |

### Phase 2: 핵심 기능 (3-4주)

| Task | 설명 | 우선순위 |
|------|------|----------|
| 2.1 | Emacs 인터페이스 함수 구현 (vterm--new, vterm--update 등) | P0 |
| 2.2 | Ring buffer scrollback 구현 | P1 |
| 2.3 | 배치 렌더링 시스템 구현 | P1 |
| 2.4 | PTY I/O 비동기화 (tokio) | P1 |
| 2.5 | 기존 vterm.el과 호환성 테스트 | P0 |

### Phase 3: 성능 최적화 (2-3주)

| Task | 설명 | 우선순위 |
|------|------|----------|
| 3.1 | 더블 버퍼링 렌더러 구현 | P1 |
| 3.2 | 행 단위 병렬 렌더링 (Rayon) | P2 |
| 3.3 | Object pool allocator 적용 | P2 |
| 3.4 | 벤치마크 및 프로파일링 | P1 |

### Phase 4: Ghostty 백엔드 (3-4주)

| Task | 설명 | 우선순위 |
|------|------|----------|
| 4.1 | `ghostty` crate 통합 및 Zig 빌드 설정 | P1 |
| 4.2 | GhosttyBackend 구현 | P1 |
| 4.3 | 백엔드 런타임 선택 기능 | P2 |
| 4.4 | Ghostty 고유 기능 지원 (이미지, 하이퍼링크 등) | P2 |

### Phase 5: 안정화 및 배포 (2주)

| Task | 설명 | 우선순위 |
|------|------|----------|
| 5.1 | 에러 처리 강화 | P0 |
| 5.2 | 문서화 | P1 |
| 5.3 | CI/CD 설정 | P1 |
| 5.4 | MELPA 패키징 | P2 |

---

## 5. 파일 구조

```
emacs-vtermrs/
├── Cargo.toml
├── build.rs
├── src/
│   ├── lib.rs                 # 모듈 진입점
│   ├── emacs_interface.rs     # Emacs 함수 정의 (#[defun])
│   ├── term.rs                # Term 구조체 및 상태 관리
│   ├── scrollback.rs          # Ring buffer scrollback
│   ├── renderer.rs            # 배치 렌더링 시스템
│   ├── backend/
│   │   ├── mod.rs             # VtBackend trait
│   │   ├── libvterm.rs        # libvterm 백엔드
│   │   └── ghostty.rs         # ghostty 백엔드
│   ├── io/
│   │   ├── mod.rs
│   │   ├── pty.rs             # PTY 관리
│   │   └── async_io.rs        # 비동기 I/O
│   └── utils/
│       ├── mod.rs
│       ├── utf8.rs            # UTF-8 유틸리티
│       └── color.rs           # 색상 변환
├── vterm.el                   # Emacs Lisp 인터페이스 (기존 호환)
└── tests/
    ├── integration_tests.rs
    └── benchmark.rs
```

---

## 6. 성능 목표

| 메트릭 | 현재 (C) | 목표 (Rust) | 개선율 |
|--------|----------|-------------|--------|
| 대량 출력 처리 (cat large_file) | ~50MB/s | ~200MB/s | 4x |
| 스크롤백 push/pop | O(n) | O(1) | n배 |
| 메모리 사용량 (10k scrollback) | ~40MB | ~25MB | 40% 감소 |
| 렌더링 지연 | ~16ms | ~4ms | 4x |
| Emacs funcall 횟수/프레임 | ~100+ | ~10 | 10x 감소 |

---

## 7. 리스크 및 대응

| 리스크 | 영향 | 대응 |
|--------|------|------|
| libghostty-vt 미공개 | Phase 4 지연 | libvterm 백엔드 우선 완성, vte crate 대안 |
| emacs crate 버그 | 개발 지연 | 직접 패치 또는 raw FFI 폴백 |
| Emacs 버전 호환성 | 사용자 제한 | Emacs 27+ 타겟, 조건부 컴파일 |
| 성능 목표 미달 | 가치 감소 | 점진적 최적화, 프로파일링 기반 개선 |

---

## 8. 현재 구현 상태 및 변경 이력

### 8.1 아키텍처 결정 사항

**PTY 관리: Emacs 위임 방식 채택**

초기에는 Rust에서 PTY를 직접 관리하려 했으나, 기존 `vterm.el`과의 호환성을 위해 **Emacs가 PTY를 관리**하는 방식으로 변경했습니다.

```
[현재 아키텍처]

┌─────────────────────────────────────────────────────────────┐
│                      Emacs (elisp)                          │
│  ┌─────────────────────────────────────────────────────┐    │
│  │  vterm-mode                                          │    │
│  │  - make-process로 shell 실행                         │    │
│  │  - process filter (vterm--filter)로 출력 수신        │    │
│  │  - process-send-string으로 입력 전송                 │    │
│  └─────────────────────────────────────────────────────┘    │
│                           │                                  │
│                           ▼                                  │
│  ┌─────────────────────────────────────────────────────┐    │
│  │  vterm-module (Rust)                                 │    │
│  │  - VT 파싱만 담당 (libvterm)                         │    │
│  │  - 키보드 입력 → 이스케이프 시퀀스 변환              │    │
│  │  - 화면 상태 관리 및 렌더링                          │    │
│  └─────────────────────────────────────────────────────┘    │
└─────────────────────────────────────────────────────────────┘
```

**데이터 흐름:**

1. **Shell → Emacs → Rust (출력)**
   ```
   Shell stdout → Emacs process filter → vterm--write-input → libvterm parser → Screen state
   ```

2. **User → Rust → Emacs → Shell (입력)**
   ```
   Key press → vterm--update → libvterm keyboard → output_read() → vterm--flush-output → Shell stdin
   ```

### 8.2 VT Backend 구현 상태

| Backend | 상태 | 설명 | 사용 방법 |
|---------|------|------|-----------|
| **libvterm** | ✅ 완료 | C 라이브러리 FFI 래핑, 안정적이고 완전한 VT100/ANSI 지원 | `(setq vtermrs-backend 'libvterm)` (기본값) |
| **ghostty** | ✅ 완료 | Zig 기반 VT 파서, 직접 cell 접근 API로 최적화, 대용량 출력 4.3x 빠름 | `(setq vtermrs-backend 'ghostty)` |
| **wezterm** | ✅ 완료 | `tattoy-wezterm-term` 기반, process_input 4x 빠름, 대용량 출력 1.6x 빠름 | `(setq vtermrs-backend 'wezterm)` |
| **alacritty** | 🚧 Stub | API 변경으로 인한 호환성 문제. `Term`, `Grid`, `SizeInfo` 등의 API 재조사 필요 | 향후 구현 예정 |

**Ghostty 빌드 방법:**
```bash
# Zig 0.14.1 필요 (ghostty v1.2.3 호환)
ZIG=~/.local/share/mise/installs/zig/0.14.1/bin/zig \
  cargo build --release --features backend-ghostty
```

**Backend 선택 메커니즘:**
```elisp
;; vtermrs.el에서 설정
(setq vtermrs-backend 'libvterm)  ; 기본값
(setq vtermrs-backend 'ghostty)   ; 70x 최적화된 get_cell
(setq vtermrs-backend 'wezterm)   ; 4x 빠른 process_input
(setq vtermrs-backend 'alacritty) ; 미구현 (stub)
```

**현재 권장사항:**
- **프로덕션 사용**: `libvterm` (안정적, 완전 구현)
- **대용량 로그/출력**: `ghostty` (115.6 MB/sec, 4.3x 빠름)
- **빠른 VT 파싱**: `ghostty` (1.19M ops/sec, 4.6x 빠름)
- **균형잡힌 성능**: `wezterm` (process_input 4x, large_output 1.6x 빠름)
- **개발 중**: `alacritty` (stub 구현만 존재)

**Ghostty 백엔드 최적화 (2026-01-16):**
- 직접 cell 접근 API 추가: `get_cell_at()`, `dump_viewport_row_combined()`, `dump_viewport_rows_batch()`
- row_cache 제거로 메모리 오버헤드 감소
- 성능: process_input 1.19M ops/sec, large_output 115.6 MB/sec
- 상세 내용: `GHOSTTY_OPTIMIZATION.md` 참조

**Ghostty 라이브러리 구조:**
| 라이브러리 | 기능 | macOS 빌드 | 비고 |
|-----------|------|------------|------|
| `libghostty-vt` | VT 파싱만 (OSC, SGR, Key) | ✅ 가능 | 터미널 상태 관리 없음 |
| `libghostty` | 전체 터미널 (상태 관리 포함) | ❌ 불가 | Metal/GUI 의존성 필수 |

`libghostty` (전체 라이브러리)는 Metal 렌더링과 강하게 결합되어 있어 macOS에서 headless 빌드가 불가능합니다.
Linux에서는 빌드 가능하지만 macOS에서 실행할 수 없습니다.

### 8.3 구현 완료 항목

| 항목 | 파일 | 설명 |
|------|------|------|
| VtBackend trait | `src/backend/mod.rs` | 추상화된 VT 백엔드 인터페이스 |
| LibvtermBackend | `src/backend/libvterm.rs` | libvterm FFI 래핑 (완전 구현) |
| GhosttyBackend | `src/backend/ghostty.rs` | 완전 구현 (직접 cell 접근 API, 4.3x 빠른 대용량 출력) |
| WeztermBackend | `src/backend/wezterm.rs` | 완전 구현 (tattoy-wezterm-term 기반, 4x 빠른 process_input) |
| AlacrittyBackend | `src/backend/alacritty.rs` | 스텁 구현 (API 호환성 문제) |
| Ring buffer scrollback | `src/scrollback.rs` | O(1) push/pop 스크롤백 |
| Event channel | `src/event.rs` | crossbeam 기반 비동기 이벤트 |
| Batch renderer | `src/renderer.rs` | 다양한 렌더링 전략 (normal, row-diff, char-diff) |
| Emacs interface | `src/lib.rs` | vtermrs--new, vtermrs--update 등 |
| vtermrs.el | `vtermrs.el` | 독립 실행 가능한 Emacs 패키지 |
| vtermrs-compat.el | `vtermrs-compat.el` | vterm.el 호환 레이어 |
| ERT 테스트 | `test/vterm-test.el` | 117개 테스트 케이스 |
| OSC Interceptor | `src/osc_interceptor.rs` | Backend-agnostic 터미널 프로토콜 핸들러 |
| ImageStorage | `src/image_storage.rs` | 대용량 이미지 처리 (청크 스트리밍, FIFO eviction) |

### 8.4 OSC/CSI Interceptor 구현 상태 (2026-01-18)

Backend에 독립적으로 터미널 프로토콜을 처리하는 인터셉터 모듈.

**아키텍처:**
```
PTY Output → OscInterceptor → Backend (libvterm/wezterm/ghostty)
                   │
                   ▼
            TermEvent 발생 → Elisp Handler
```

**지원 프로토콜:**

| 프로토콜 | 상태 | 설명 | Elisp Handler |
|----------|------|------|---------------|
| OSC 0 | ✅ | 아이콘 이름 + 창 제목 | `vtermrs--handle-icon-name`, `vtermrs--handle-title` |
| OSC 1 | ✅ | 아이콘 이름만 | `vtermrs--handle-icon-name` |
| OSC 2 | ✅ | 창 제목만 | `vtermrs--handle-title` |
| OSC 4 | ✅ | 팔레트 색상 설정/쿼리 | `vtermrs--handle-color-changed/query` |
| OSC 7 | ✅ | 디렉토리 변경 (file:// URL) | `vtermrs--handle-directory-changed` |
| OSC 8 | ✅ | 하이퍼링크 (id, uri) | `vtermrs--handle-hyperlink-start/end` |
| OSC 9 | ✅ | 데스크톱 알림 (ConEmu) | `vtermrs--handle-notification` |
| OSC 10-12 | ✅ | 전경/배경/커서 색상 | `vtermrs--handle-color-changed/query` |
| OSC 17, 19 | ✅ | 선택 영역 색상 | `vtermrs--handle-color-changed/query` |
| OSC 22 | ✅ | 커서 모양 (block/underline/bar) | `vtermrs--handle-cursor-shape` |
| OSC 52 | ✅ | 클립보드 (set/query) | `vtermrs--handle-clipboard-set/query` |
| OSC 99 | ✅ | 커스텀 오디오 프로토콜 | `vtermrs--handle-audio-data` |
| OSC 104 | ✅ | 팔레트 색상 리셋 | `vtermrs--handle-color-changed` |
| OSC 110-112 | ✅ | 전경/배경/커서 색상 리셋 | `vtermrs--handle-color-changed` |
| OSC 117, 119 | ✅ | 선택 영역 색상 리셋 | `vtermrs--handle-color-changed` |
| OSC 133 | ✅ | 쉘 통합 (FinalTerm/iTerm2) | `vtermrs--handle-shell-integration` |
| OSC 777 | ✅ | rxvt 알림 | `vtermrs--handle-notification` |
| OSC 1337 | ✅ | iTerm2 (이미지, 파일, 배지 등) | `vtermrs--handle-inline-image`, `vtermrs--handle-file-transfer` |
| OSC 3008 | ✅ | systemd 계층적 컨텍스트 시그널링 | `vtermrs--handle-context-start/end` |
| Kitty Graphics | ✅ | APC G 시퀀스 (청크 전송 지원) | `vtermrs--handle-kitty-image` |
| Kitty Keyboard | ✅ | CSI > u (push), CSI < u (pop), CSI ? u (query) | 내부 상태 관리 |
| Mouse Mode | ✅ | DEC 1000/1002/1003/1005/1006/1015/1016 | `vtermrs--mouse-event-to-terminal` |

**마우스 이벤트 인코딩:**

| 모드 | 설명 | 인코딩 |
|------|------|--------|
| Normal | 기본 마우스 모드 | `ESC [ M Cb Cx Cy` |
| SGR | 확장 좌표 지원 | `ESC [ < Cb ; Cx ; Cy M/m` |
| URXVT | 대형 터미널 지원 | `ESC [ Cb ; Cx ; Cy M` |

**Elisp 키바인딩:**
```elisp
;; vtermrs-mode-map에 추가됨
[mouse-1], [mouse-2], [mouse-3]
[down-mouse-1], [down-mouse-2], [down-mouse-3]
[drag-mouse-1], [drag-mouse-2], [drag-mouse-3]
[wheel-up], [wheel-down]
```

**벤치마크 결과:**

| 시나리오 | 처리량 | 비고 |
|----------|--------|------|
| Plain text passthrough | 265 MB/sec | 이스케이프 시퀀스 없음 |
| Mixed escapes | 120 MB/sec | SGR + 커서 이동 |
| Large passthrough (TUI) | 553 MB/sec | 대량 데이터 처리 |
| OSC sequences | 2.4M ops/sec | 클립보드, 디렉토리 등 |
| Mouse mode | 1.6M ops/sec | 모드 전환 |
| Kitty keyboard | 14.6M ops/sec | 키보드 프로토콜 |
| Hyperlinks | 2.5M ops/sec | OSC 8 |

**벤치마크 실행:**
```bash
cargo build --release --bin backend_bench --features "backend-libvterm,backend-wezterm"
./target/release/backend_bench --interceptor
```

### 8.5 Kitty Protocol 구현 상태 (2026-01-19)

Kitty 터미널의 확장 프로토콜 지원 현황.

#### 8.5.1 구현 완료된 기능

**Underline Styles (CSI 4:Xm, CSI 58m, CSI 59m)**

| 기능 | 상태 | 설명 | 구현 위치 |
|------|------|------|-----------|
| CSI 4:0m | ✅ | Underline off | `UnderlineStyle::None` |
| CSI 4:1m | ✅ | Single underline | `UnderlineStyle::Single` |
| CSI 4:2m | ✅ | Double underline | `UnderlineStyle::Double` |
| CSI 4:3m | ✅ | Curly underline (wavy) | `UnderlineStyle::Curly` |
| CSI 4:4m | ✅ | Dotted underline | `UnderlineStyle::Dotted` |
| CSI 4:5m | ✅ | Dashed underline | `UnderlineStyle::Dashed` |
| CSI 58:2:r:g:bm | ⚠️ | Underline RGB color | 파싱 완료, 백엔드 통합 필요 |
| CSI 58:5:Nm | ⚠️ | Underline indexed color | 파싱 완료, 백엔드 통합 필요 |
| CSI 59m | ⚠️ | Reset underline color | 파싱 완료, 백엔드 통합 필요 |

**구현 상세:**
```rust
// src/backend/mod.rs
pub enum UnderlineStyle {
    None,
    Single,   // CSI 4:1m or CSI 4m
    Double,   // CSI 4:2m
    Curly,    // CSI 4:3m (wavy, for IDE error highlighting)
    Dotted,   // CSI 4:4m
    Dashed,   // CSI 4:5m
}

pub struct Cell {
    pub underline_style: UnderlineStyle,
    pub underline_color: Option<Color>,
    // ...
}
```

**백엔드 지원:**
- ✅ **libvterm**: CSI 4:0-3m 지원 (libvterm API 제한)
- ✅ **wezterm**: CSI 4:0-5m 완전 지원
- ⚠️ **ghostty**: Stub 구현 (항상 None 반환)

**Elisp 렌더링 (미구현):**
```elisp
;; TODO: src/renderer.rs에서 구현 필요
;; UnderlineStyle → Emacs face 매핑:
;; - Single  → :underline t
;; - Double  → :underline (:style double-line)
;; - Curly   → :underline (:style wave)
;; - Dotted  → :underline (:style dotted)
;; - Dashed  → :underline (:style dashed)
```

**CSI 확장 시퀀스**

| 시퀀스 | 상태 | 설명 | 이벤트 |
|--------|------|------|--------|
| CSI 22 J | ✅ | 화면 내용을 스크롤백으로 이동 | `TermEvent::MoveScreenToScrollback` |
| CSI n + T | ✅ | 스크롤백에서 n행 복원 (unscroll) | `TermEvent::Unscroll(u16)` |

**구현 위치:**
- `src/osc_interceptor.rs`: CSI 시퀀스 파싱
- `src/event.rs`: 이벤트 정의
- `vtermrs.el`: Elisp 핸들러 (미구현)

**Kitty Graphics Protocol (APC G)**

| 기능 | 상태 | 설명 |
|------|------|------|
| 이미지 전송 | ✅ | APC G 시퀀스 파싱, 청크 전송 지원 |
| 이미지 렌더링 | ⚠️ | 파싱 완료, Elisp 렌더링 미구현 |
| 이미지 삭제 | ✅ | 파싱 완료 |
| 이미지 쿼리 | ✅ | 파싱 완료 |

**Kitty Keyboard Protocol**

| 기능 | 상태 | 설명 |
|------|------|------|
| CSI > u | ✅ | Push keyboard mode |
| CSI < u | ✅ | Pop keyboard mode |
| CSI ? u | ✅ | Query keyboard mode |
| Enhanced key events | ✅ | 내부 상태 관리 |

#### 8.5.2 미구현 기능 (향후 작업)

**Kitty Graphics Protocol - 고급 기능**

| 기능 | 우선순위 | 설명 |
|------|----------|------|
| 공유 메모리 전송 | 낮음 | 대용량 이미지 최적화 |
| 애니메이션 GIF | 낮음 | 프레임 단위 렌더링 |
| 이미지 배치 제어 | 중간 | z-index, 투명도 등 |

**Kitty Remote Control Protocol**

| 기능 | 우선순위 | 설명 |
|------|----------|------|
| 창 관리 | 낮음 | 창 생성/삭제/이동 |
| 레이아웃 제어 | 낮음 | 탭, 분할 화면 |
| 텍스트 가져오기 | 중간 | 화면/스크롤백 내용 추출 |

**OSC 99 고급 알림 (Kitty 확장)**

| 기능 | 상태 | 설명 |
|------|------|------|
| 기본 알림 | ✅ | OSC 9/777로 지원 |
| 버튼 추가 | ❌ | 알림에 액션 버튼 |
| 아이콘 지정 | ❌ | 커스텀 아이콘 |
| 닫기 이벤트 | ❌ | 알림 닫힘 감지 |

**현재 구현 (기본 알림):**
```rust
// src/osc_interceptor.rs
// OSC 9;body 또는 OSC 777;notify;title;body
TermEvent::Notification { title, body }
```

**Kitty 확장 (미구현):**
```
OSC 99 ; i=<id> : p=error : a=<action> : <body> ST
```

#### 8.5.3 렌더러 통합 작업 (TODO)

**필요 작업:**

1. **Underline Style 렌더링** (`src/renderer.rs`)
   ```rust
   // render_line_from_cells()에서 구현 필요
   let face_spec = match cell.underline_style {
       UnderlineStyle::None => "",
       UnderlineStyle::Single => ":underline t",
       UnderlineStyle::Double => ":underline (:style double-line)",
       UnderlineStyle::Curly => ":underline (:style wave)",
       UnderlineStyle::Dotted => ":underline (:style dotted)",
       UnderlineStyle::Dashed => ":underline (:style dashed)",
   };
   ```

2. **Underline Color 렌더링**
   ```rust
   if let Some(color) = cell.underline_color {
       // :underline (:color "#RRGGBB" :style ...)
   }
   ```

3. **CSI 22 J / CSI +T Elisp 핸들러** (`vtermrs.el`)
   ```elisp
   (defun vtermrs--handle-move-screen-to-scrollback ()
     "Move current screen content to scrollback.")
   
   (defun vtermrs--handle-unscroll (count)
     "Restore COUNT lines from scrollback to screen.")
   ```

#### 8.5.4 테스트 커버리지

**단위 테스트 (src/backend/mod.rs):**
- ✅ `test_underline_style_from_sgr_param`
- ✅ `test_underline_style_to_sgr_param`
- ✅ `test_underline_style_is_underlined`
- ✅ `test_underline_style_roundtrip`
- ✅ `test_cell_new_has_default_underline`
- ✅ `test_underline_style_default`

**단위 테스트 (src/osc_interceptor.rs):**
- ✅ `test_csi_22_j_move_screen_to_scrollback`
- ✅ `test_csi_unscroll_default`
- ✅ `test_csi_unscroll_with_count`

**통합 테스트 (필요):**
- ⚠️ Underline style 렌더링 E2E 테스트
- ⚠️ CSI 22 J / CSI +T 동작 테스트

### 8.6 libvterm 콜백 구현 상태

| 콜백 | 상태 | 이벤트 |
|------|------|--------|
| damage | ✅ | `TermEvent::Damage` |
| moverect | ✅ | damage 영역 확장 |
| movecursor | ✅ | `TermEvent::CursorMoved` |
| settermprop | ✅ | `TermEvent::TitleChanged`, `CursorVisibilityChanged`, `AltScreenChanged`, `ReverseVideoChanged` |
| bell | ✅ | `TermEvent::Bell` |
| resize | ❌ | 미구현 |
| sb_pushline | ✅ | `TermEvent::ScrollbackPush` |
| sb_popline | ✅ | 스크롤백 복원 |
| sb_clear | ✅ | 스크롤백 초기화 |

### 8.7 Thread-Safety 설계

| 컴포넌트 | Thread-Safe | 구현 방식 |
|----------|-------------|-----------|
| EventChannel | ✅ | `crossbeam-channel` + `AtomicBool` |
| RingScrollback | ✅ | 내부 `Vec` (단일 소유권) |
| LibvtermBackend | ⚠️ | `RwLock`으로 보호, 단일 스레드 접근 권장 |
| ScreenSnapshot | ✅ | 불변 데이터, Rayon 병렬 처리 가능 |
| CallbackContext | ✅ | `Box::into_raw` + `RwLock<BackendState>` |

**Rayon 병렬 렌더링 안전성:**
```rust
// libvterm은 thread-safe하지 않으므로 snapshot 방식 사용
let snapshot = backend.snapshot_screen();  // 단일 스레드에서 수집
(0..snapshot.rows).into_par_iter()         // 병렬 처리 안전
    .map(|row| render_row_from_snapshot(&snapshot, row))
    .collect()
```

### 8.8 vterm.el 수정 사항

`vterm-send-key` 함수에서 `vterm--update` 반환값을 process에 전송하도록 수정:

```elisp
(defun vterm-send-key (key &optional shift meta ctrl accept-proc-output)
  (when vterm--term
    (let ((output (vterm--update vterm--term key shift meta ctrl)))
      (when (and output (stringp output) vterm--process)
        (vterm--flush-output output)))  ;; 추가된 부분
    ...))
```

**추가 수정 사항:**

`vterm--filter` 함수에서 `vterm--invalidate` 호출 추가:

```elisp
;; vterm--filter 끝부분
(vterm--update vterm--term)
(vterm--invalidate)))  ;; 추가됨 - 화면 갱신 트리거
```

이 수정이 없으면 shell 출력이 VT 파서에 전달되어도 Emacs 버퍼가 업데이트되지 않습니다.

### 8.9 PTY 초기화 (중요)

vtermrs.el에서 shell을 시작할 때 반드시 `stty sane` 설정이 필요합니다:

```elisp
;; 올바른 방식 (vtermrs.el)
(make-process
 :command (list "/bin/sh" "-c"
                (format "stty -nl sane %s erase ^? rows %d columns %d >/dev/null && exec %s"
                        (if (eq system-type 'berkeley-unix) "" "iutf8")
                        height width shell))
 :connection-type 'pty
 ...)
```

**왜 필요한가?**
- `stty sane`은 `onlcr` (Output NL-CR) 옵션을 활성화
- 이 옵션이 없으면 `\n` (LF)이 `\r\n` (CR-LF)으로 변환되지 않음
- 터미널에서 `\n`은 커서를 아래로만 이동시키고, column 0으로 리셋하지 않음
- 결과적으로 출력이 계단식으로 표시되는 버그 발생

### 8.10 알려진 이슈 및 향후 작업

1. ~~**Shell이 시작되지 않는 문제**~~: 해결됨. `vterm-send-key`에서 키보드 출력을 process에 전송하고, `vterm--filter`에서 `vterm--invalidate` 호출.

2. ~~**터미널 출력이 계단식으로 표시되는 문제**~~: 해결됨. `stty sane` 설정 추가로 `onlcr` 활성화.

3. **Emacs 27 지원**: `open_channel`은 Emacs 28+ 전용. timer polling fallback 필요.

4. **Windows 지원**: 현재 Unix 전용. `open_channel` 대체 메커니즘 필요.

5. **키 반복 시 입력 지연 (청크 업데이트)**: 키를 길게 누르고 있을 때 문자가 하나씩 나오지 않고 청크 단위로 업데이트되는 현상.
   - **원인**: Emacs 이벤트 루프에서 키 이벤트가 process filter보다 우선순위가 높음
   - **현재 상태**: `accept-process-output`으로 키 입력 후 즉시 shell 응답을 처리하도록 개선했으나, `redisplay`가 키 반복 중에는 실행되지 않음
   - **근본 원인**: Emacs의 `redisplay`는 pending input이 있으면 화면 갱신을 건너뜀
   - **향후 조사 필요**: 원본 C vterm의 동작 방식 분석

6. **Alternative Backend 구현 과제**:
   - **Ghostty**: ✅ 완료. 70x 최적화된 get_cell, 완전한 scrollback 지원
   - **Wezterm**: ✅ 완료. 4.2x 빠른 process_input, 1.6x 빠른 large_output
   - **Alacritty**: 🚧 Stub. `alacritty_terminal` 크레이트의 API가 크게 변경됨
   - **권장사항**: libvterm (안정적), wezterm (고성능), ghostty (최적화) 중 선택

### 8.11 알려진 백엔드 제한사항 및 테스트 제외 케이스

아래는 각 백엔드에서 알려진 제한사항과 이로 인해 제외되거나 수정된 테스트 케이스입니다.
향후 백엔드 업데이트 시 이 케이스들을 다시 테스트해야 합니다.

#### LibvtermBackend 제한사항

| 제한사항 | 설명 | 테스트 영향 | 향후 작업 |
|----------|------|-------------|-----------|
| **CSI 파라미터 개수 제한** | 20개 이상의 파라미터를 가진 CSI 시퀀스에서 SIGSEGV 발생 | `ESC_MANY_PARAMS`를 10개로 제한 | libvterm 업스트림 버그 리포트 또는 입력 검증 추가 |
| **Thread-safety** | libvterm은 thread-safe하지 않음 | 병렬 테스트 시 `--test-threads=1` 필요할 수 있음 | RwLock으로 보호 중, 단일 스레드 접근 권장 |

**원본 테스트 데이터 (제외됨):**
```rust
// 20개 파라미터 - libvterm에서 SIGSEGV 발생
pub const ESC_VERY_LONG_PARAMS: &str = "\x1b[1;2;3;4;5;6;7;8;9;10;11;12;13;14;15;16;17;18;19;20m";

// 현재 사용 중 (10개 파라미터 - 안전)
pub const ESC_MANY_PARAMS: &str = "\x1b[1;2;3;4;5;6;7;8;9;10m";
```

#### GhosttyBackend 제한사항

| 제한사항 | 설명 | 테스트 영향 | 향후 작업 |
|----------|------|-------------|-----------|
| **Wide char continuation cells** | 와이드 문자 후 continuation cell이 일관되지 않게 반환됨 | `skip_next` 플래그로 우회 | ghostty 업스트림 확인 필요 |
| **NFD 스트리밍** | 바이트 단위 NFD 입력 시 정규화 불가 | `test_ghostty_streaming_nfd_handling` ignored | 청크 단위 처리로 해결 가능 |
| **get_title/get_directory** | 항상 None 반환 | 기능 테스트 제외 | ghostty API 확인 필요 |

**Ignored 테스트:**
```rust
#[ignore = "Known limitation: byte-by-byte NFD streaming cannot be normalized"]
fn test_ghostty_streaming_nfd_handling() { ... }
```

#### WeztermBackend 제한사항

| 제한사항 | 설명 | 테스트 영향 | 향후 작업 |
|----------|------|-------------|-----------|
| **get_cell RwLock 오버헤드** | 매 호출마다 write lock 획득 | 벤치마크에서 38x 느림 | `get_screen_rows_batch` 사용 권장 |
| **Damage tracking** | 항상 전체 화면 redraw | 부분 업데이트 최적화 불가 | wezterm 포크 필요 |

#### 유니코드 특수문자 테스트 커버리지

다음 카테고리의 유니코드 특수문자에 대한 테스트가 추가되었습니다 (2026-01-19):

| 카테고리 | 테스트 항목 | 목적 |
|----------|-------------|------|
| **Control Characters** | NULL, BELL, BACKSPACE, DELETE, raw ESC | 터미널 크래시 방지 |
| **BIDI Overrides** | LRO, RLO, LRI, RLI, FSI, nested | 텍스트 방향 공격 방지 |
| **Homoglyphs** | Cyrillic 'а', Greek 'ο' | 시각적 스푸핑 감지 |
| **Zero-width** | ZWSP, ZWNJ, ZWJ, Word Joiner, BOM | 숨겨진 콘텐츠 처리 |
| **Combining Bombs** | 10, 20, 100개 combining marks | DoS 공격 방지 |
| **Emoji** | Variation selectors, keycaps, flags, ZWJ sequences | 이모지 렌더링 |
| **Private Use Area** | Basic, Supplementary A/B | 커스텀 글리프 처리 |
| **Escape Injection** | Clear screen, cursor home, title, hyperlink, mouse, alt screen | 보안 테스트 |
| **Malformed Sequences** | Incomplete, nested, very long params | 파서 견고성 |
| **Invalid UTF-8** | Surrogate pairs, overlong, truncated, out-of-range | UTF-8 디코더 견고성 |
| **SGR Attributes** | Underline styles, overline, 256-color, RGB, combined | 텍스트 속성 렌더링 |
| **DCS/APC Sequences** | Sixel, DECRQSS, Kitty graphics | 특수 프로토콜 처리 |
| **Cursor Movement** | Beyond boundaries, negative positions | 경계 조건 처리 |
| **Tab Handling** | Simple, many tabs, with Unicode | 탭 문자 처리 |
| **Scroll Region** | Set/reset scroll region | 스크롤 영역 처리 |
| **Character Sets** | G0/G1 special graphics, SO/SI | 문자셋 전환 |
| **Mode Switches** | Insert, replace, origin, autowrap | 터미널 모드 전환 |
| **Line Wrapping** | Wide char at boundary, wrap multiple | 줄바꿈 경계 조건 |

**테스트 통계 (2026-01-19):**
- 총 유니코드 테스트: 258개 (백엔드당 86개 × 3)
- 크로스 백엔드 비교 테스트: 7개
- 총 Rust 테스트: 377개

### 8.12 테스트 실행 방법

```bash
# Rust 단위 테스트
cargo test

# 단일 스레드로 실행 (libvterm 안정성)
cargo test -- --test-threads=1

# 특정 백엔드만 테스트
cargo test --features backend-libvterm
cargo test --features backend-ghostty
cargo test --features backend-wezterm

# ERT 테스트
./run_test.sh

# 또는 직접 실행
emacs -Q --batch -L . -L test -l ert -l vterm-test.el -f ert-run-tests-batch-and-exit
```

---

## 9. 렌더링 최적화 전략

TUI 앱(ratatui, htop 등)의 빠른 렌더링을 위한 4가지 최적화 전략:

### 9.1 Phase 1: Frame Coalescing ✅

**목표**: 빠른 연속 업데이트를 하나로 병합하여 불필요한 redraw 방지

**구현**: `vterm-ext.el`
- `vterm-ext-frame-rate`: 최대 프레임 레이트 (기본 144fps)
- `vterm-ext--schedule-render`: 타이머 기반 렌더 스케줄링

**효과**:
```
Without coalescing:  1000 updates/sec → 1000 renders → CPU 100%
With coalescing:     1000 updates/sec →  144 renders → CPU ~14%
```

### 9.2 Phase 2: Diff-based Rendering ✅

**목표**: 변경된 행만 업데이트하여 렌더링 비용 절감

**구현**: `src/renderer.rs`
- `RowHash`: 행 내용의 해시값 + 실제 내용 + face spans 저장
- `prerender_diff()`: 이전 프레임과 비교하여 변경된 행만 반환
- `render_diff_and_flush()`: 변경된 행만 Emacs 버퍼에 적용

**알고리즘**:
```rust
for row in damage_region {
    let new_hash = render_row_to_hash(backend, row);
    if prev_rows[row] != new_hash {
        changed_rows.push((row, new_hash));
        prev_rows[row] = new_hash;
    }
}
```

**API**: `vterm--redraw-diff`

### 9.3 Phase 3: Alt Screen Fast Path ✅

**목표**: Alt screen에서 text-property 기반 배치 렌더링

**구현**: `src/renderer.rs`의 `refresh_screen_text_property()`
- Alt screen + full redraw 시 자동으로 text-property 방식 사용
- 전체 화면을 한 번에 문자열로 생성 후 insert
- span 단위로 face 속성 적용

**전략** (벤치마크 기반):
| 화면 모드 | 업데이트 타입 | 렌더링 방식 | 이유 |
|-----------|--------------|-------------|------|
| Normal screen | 전체 갱신 | Overlay | 전체 화면 갱신 2x 빠름 |
| Normal screen | 부분 업데이트 | Text-property | 부분 업데이트 4x 빠름 |
| Alt screen | 전체 갱신 | Overlay | 전체 화면 갱신 2x 빠름 |
| Alt screen | 부분 업데이트 | Text-property | 부분 업데이트 4x 빠름 |

### 9.4 Phase 4: Pre-rendering in Rust ✅

**목표**: Rust에서 frame 데이터 준비, Elisp에서 적용만

**구현**: `src/renderer.rs` + `src/lib.rs`
- `PrerenderedFrame`: 텍스트 + face spans + 커서 위치
- `prerender_frame()`: 전체 프레임을 Rust에서 준비
- `vterm--get-prerendered-frame`: Elisp에서 호출 가능한 API

**데이터 구조**:
```rust
pub struct PrerenderedFrame {
    pub text: String,                           // 전체 텍스트
    pub spans: Vec<(usize, usize, String)>,     // (start, end, face_spec)
    pub cursor: (u16, u16),                     // (row, col)
}
```

**반환 형식** (Elisp):
```elisp
(text spans-vector cursor-cons)
;; text: "Hello World\nLine 2"
;; spans: [[0 5 ":foreground \"#FF0000\""] [6 11 ":weight bold"]]
;; cursor: (0 . 5)
```

### 9.5 벤치마크 결과

| 시나리오 | Overlay | Text-Property | Diff |
|---------|---------|---------------|------|
| Full screen 24x80 | 116 fps | 55 fps | - |
| Partial update | 299K ops/s | 1.19M ops/s | - |
| Progress bar | 17.8K ops/s | 291K ops/s | - |
| Alt screen (ratatui) | - | 2,361 fps | - |

### 9.6 현재 적용된 최적화 전략 맵

#### API별 렌더링 전략

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                         vtermrs--redraw (기본)                               │
├─────────────────────────────────────────────────────────────────────────────┤
│  Alt Screen?                                                                │
│      ├── Full Redraw ──→ apply_prerendered_frame()                         │
│      │                   • Pre-rendering (Rust에서 준비)                     │
│      │                   • 1 insert (전체 텍스트) + N overlay               │
│      │                   • Funcall: 3 + N (vs ~96 row-by-row)              │
│      │                                                                      │
│      └── Partial ──────→ refresh_damaged_rows_text_property()              │
│                          • Text-property 방식, 변경된 행만                   │
│                                                                             │
│  Normal Screen?                                                             │
│      ├── Full Redraw ──→ render_line_from_cells() (row-by-row)             │
│      │                   • Overlay 방식, 스크롤백 포함                       │
│      │                                                                      │
│      └── Partial ──────→ refresh_damaged_rows_text_property()              │
│                          • Text-property 방식                               │
└─────────────────────────────────────────────────────────────────────────────┘

┌─────────────────────────────────────────────────────────────────────────────┐
│                         vtermrs--redraw-diff (Row-diff)                     │
├─────────────────────────────────────────────────────────────────────────────┤
│  Alt Screen + Full ────→ render_and_flush_with_scrollback() (fallback)     │
│  Otherwise ────────────→ render_diff_and_flush_with_scrollback()           │
│                          • Row hash 비교, 변경된 행만 렌더링                 │
└─────────────────────────────────────────────────────────────────────────────┘

┌─────────────────────────────────────────────────────────────────────────────┐
│                         vtermrs--redraw-char-diff (Char-diff)               │
├─────────────────────────────────────────────────────────────────────────────┤
│  Alt Screen + Full ────→ render_and_flush_with_scrollback() (fallback)     │
│  Otherwise ────────────→ render_char_diff_and_flush_with_scrollback()      │
│                          • 문자 단위 diff (similar crate)                   │
│                          • TextOp: Delete/Insert, OverlayOp: Remove/Add    │
└─────────────────────────────────────────────────────────────────────────────┘
```

#### 요약 테이블

| API | Alt Screen Full | Alt Screen Partial | Normal Full | Normal Partial |
|-----|-----------------|-------------------|-------------|----------------|
| `vtermrs--redraw` | **Pre-rendering** | Text-property | Overlay row-by-row | Text-property |
| `vtermrs--redraw-diff` | Fallback | **Row-diff** + Overlay | Fallback | **Row-diff** + Overlay |
| `vtermrs--redraw-char-diff` | Fallback | **Char-diff** | Fallback | **Char-diff** |

#### 최적화 기법 정리

| 기법 | 설명 | 적용 위치 | 효과 |
|------|------|----------|------|
| **Pre-rendering** | Rust에서 전체 프레임 준비, 일괄 적용 | Alt screen full | Funcall 96 → 3+N |
| **Text-property** | `put-text-property`로 face 적용 | Partial updates | Overlay보다 4x 빠름 |
| **Overlay** | `make-overlay`로 face 적용 | Full redraw | 전체 갱신 시 2x 빠름 |
| **Row-diff** | 행 해시 비교, 변경된 행만 렌더링 | `redraw-diff` API | 불필요한 렌더링 제거 |
| **Char-diff** | 문자 단위 diff, 최소 변경만 적용 | `redraw-char-diff` API | 미세 변경 최적화 |
| **Batch** | `get_screen_rows_batch()`로 행 일괄 수집 | 모든 렌더링 | FFI 호출 감소 |

### 9.7 사용 권장

| 사용 사례 | 권장 방식 | API |
|----------|----------|-----|
| 일반 터미널 | Overlay + Frame Coalescing | `vtermrs--redraw` |
| TUI 앱 (htop, ratatui) | Pre-rendering (자동) | `vtermrs--redraw` |
| 부분 업데이트 최적화 | Row-diff rendering | `vtermrs--redraw-diff` |
| 미세 변경 최적화 | Char-diff rendering | `vtermrs--redraw-char-diff` |
| 커스텀 렌더링 | Pre-rendering API | `vtermrs--get-prerendered-frame` |

### 9.8 Alt Screen 벤치마크 결과 (2026-01-17)

| Backend | Alt Screen Full | Alt Screen Partial | 비고 |
|---------|-----------------|-------------------|------|
| libvterm | 7,841 fps | **122,105 fps** | Partial 15.6x 빠름 |
| wezterm | 8,254 fps | **63,015 fps** | Partial 7.6x 빠름 |
| ghostty | **9,966 fps** | 26,336 fps | Full에서 가장 빠름 |

---

## 10. 스크롤백 구현 (2026-01-18 업데이트)

- Rust `RingScrollback` + Elisp 버퍼 “전체 복사” 기본은 유지하지만, **가상 스크롤백** 슬라이딩 윈도우를 도입(Elisp):
  - 상단 근접 시 `vtermrs--get-scrollback-slice`로 이전 라인 배치 로드 (lazy load)
  - 바닥 복귀 시 `vtermrs--trim-old-lines`로 앞부분 삭제하여 버퍼 크기 유지
  - 상태: `vtermrs--sb-window-start/limit`, `vtermrs--sb-max-buffer-lines`, `vtermrs--sb-chunk-size`, `vtermrs--sb-scroll-guard`
  - 디바운스: `vtermrs--schedule-virtual-scroll`(20ms)
- Rust API 추가: `get_scrollback_slice(start,count)`, `get_scrollback_len()`
- ERT: 가상 스크롤백 lazy-load/trim 커버리지 추가 (107/107 통과)

### 10.1 현재 구현 방식: 전체 복사 (Full Copy)

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                           스크롤백 데이터 흐름                                │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                             │
│  Backend (libvterm/wezterm/ghostty)                                         │
│      │                                                                      │
│      │ sb_pushline 콜백                                                     │
│      ▼                                                                      │
│  RingScrollback (Rust)                 Emacs Buffer                         │
│  ┌─────────────────────┐               ┌─────────────────────┐              │
│  │ capacity: 1000      │               │ 스크롤백 행 1       │              │
│  │ (vtermrs-max-       │   ──────→     │ 스크롤백 행 2       │              │
│  │  scrollback)        │   전부 복사   │ ...                 │              │
│  │                     │               │ 스크롤백 행 N       │              │
│  │ O(1) push/pop       │               ├─────────────────────┤              │
│  └─────────────────────┘               │ 화면 행 1 (row 0)   │              │
│                                        │ ...                 │              │
│                                        │ 화면 행 24          │              │
│                                        └─────────────────────┘              │
│                                                                             │
└─────────────────────────────────────────────────────────────────────────────┘
```

### 10.2 동작 방식

| 이벤트 | 동작 | 코드 위치 |
|--------|------|----------|
| 새 스크롤백 행 발생 | Rust RingScrollback에 push + Emacs 버퍼에 insert | `refresh_scrollback_from_ring()` |
| 위로 스크롤 | 이미 버퍼에 있음 (추가 작업 없음) | Emacs 네이티브 스크롤 |
| 아래로 스크롤 | 이미 버퍼에 있음 (삭제 없음) | Emacs 네이티브 스크롤 |
| 스크롤백 초기화 | Rust + Emacs 버퍼 모두 클리어 | `clear_scrollback()` |

### 10.3 설정

```elisp
(setq vtermrs-max-scrollback 1000)  ; 기본값: 1000행
```

### 10.4 메모리 사용량

| 컴포넌트 | 저장 위치 | 용량 |
|----------|----------|------|
| RingScrollback | Rust 힙 | `vtermrs-max-scrollback` 행 |
| Emacs 버퍼 | Emacs 힙 | 스크롤백 + 화면 (전부) |
| **총 메모리** | | **약 2배** (Rust + Emacs 중복) |

### 10.5 제한사항 및 향후 개선 (업데이트)

**현재 상태 (2026-01-18):**
- **가상 스크롤백 지원**: 슬라이딩 윈도우 + lazy load + trim 구현 완료 (Elisp)
- Rust RingScrollback + Elisp 버퍼 중복 저장은 동일 (메모리 2배 수준)
- Alt screen에는 가상 스크롤 적용 안 함 (스크롤백 없음)

**잔여 제한사항:**
- 검색/조작은 “버퍼에 적재된 범위”에 한정 (버퍼 밖 scrollback 검색 미지원)
- 매우 큰 scrollback 시 Elisp overlay 비용은 여전히 존재

**향후 개선 후보:**

| 방안 | 설명 | 복잡도 |
|------|------|--------|
| **Rust 전용 검색 API** | 버퍼 밖 scrollback을 검색/부분 로드 | 중간 |
| **Overlay 최적화** | overlay batch/merge 또는 text-property 전환 | 중간 |
| **메모리 트레이드오프 옵션** | 버퍼 보존 라인 수/슬라이딩 윈도우 크기 설정 노출 | 낮음 |

---

## 11. Backend 벤치마크 결과

### 11.1 테스트 환경

- **Hardware**: Apple Silicon (M-series)
- **OS**: macOS
- **Terminal Size**: 24 rows × 80 cols
- **Iterations**: 1000 (process_input, resize), 100 (large_output)
- **Build**: Release mode (`cargo build --release`)

### 10.2 벤치마크 결과 (2025-01-16)

| 메트릭 | libvterm | wezterm | 비교 |
|--------|----------|---------|------|
| **process_input** | 257,050 ops/sec | 1,075,058 ops/sec | **wezterm 4.2x 빠름** |
| **get_cell** | 177,642,296 cells/sec | 157,774,272 cells/sec | libvterm 1.1x 빠름 |
| **large_output** | 26.69 MB/sec | 42.88 MB/sec | **wezterm 1.6x 빠름** |
| **resize** | 80,070 ops/sec | 418,284 ops/sec | **wezterm 5.2x 빠름** |

### 10.3 상세 결과 (3회 평균)

```
=== LibvtermBackend ===
process_input: 257,050 ops/sec (3.89ms / 1000 iterations)
get_cell:      177,642,296 cells/sec (10.80ms / 1,920,000 cells)
large_output:  26.69 MB/sec (25.06ms / 669KB)
resize:        80,070 ops/sec (12.49ms / 1000 iterations)

=== WeztermBackend ===
process_input: 1,075,058 ops/sec (0.93ms / 1000 iterations)
get_cell:      157,774,272 cells/sec (12.17ms / 1,920,000 cells)
large_output:  42.88 MB/sec (15.61ms / 669KB)
resize:        418,284 ops/sec (2.39ms / 1000 iterations)
```

### 10.4 분석

#### Wezterm이 빠른 영역:
- **process_input (4.2x)**: Pure Rust 구현으로 FFI 오버헤드 없음
- **large_output (1.6x)**: 효율적인 VT 파서 구현
- **resize (5.2x)**: 내부 버퍼 재할당 최적화

#### Libvterm이 빠른 영역:
- **get_cell (1.1x)**: C 라이브러리의 직접 메모리 접근이 약간 빠름
  - wezterm은 `RwLock` 획득 + `screen_mut()` 호출 필요

### 10.5 권장 사용 시나리오

| 시나리오 | 권장 백엔드 | 이유 |
|----------|-------------|------|
| 일반 터미널 사용 | libvterm | 안정성, 완전한 VT100 호환 |
| 대용량 로그 출력 | wezterm | 1.6x 빠른 처리량 |
| TUI 앱 (htop, vim) | wezterm | 빠른 process_input |
| 빈번한 창 크기 조절 | wezterm | 5.2x 빠른 resize |
| 호환성 중시 | libvterm | 검증된 C 라이브러리 |

### 10.6 벤치마크 실행 방법

```bash
# libvterm + wezterm 벤치마크
cargo build --release --bin backend_bench --features "backend-libvterm,backend-wezterm"
./target/release/backend_bench

# ghostty 포함 (Zig 빌드 필요)
./build_ghostty.sh
export GHOSTTY_LOCATION=$(pwd)/ghostty-lib/lib
cargo build --release --bin backend_bench --features "backend-libvterm,backend-ghostty,backend-wezterm"
./target/release/backend_bench
```

---

## 11. Backend 미구현 사항 및 개선점

### 11.1 LibvtermBackend (Production Ready ✅)

**구현 완료:**
- ✅ 모든 VtBackend trait 메서드
- ✅ 스크롤백 (RingScrollback으로 관리)
- ✅ 키보드 입력 인코딩 (libvterm API 사용)
- ✅ Damage tracking (콜백 기반)
- ✅ Title/Directory OSC 지원
- ✅ 색상 변환 (Indexed, RGB, Default)

**미구현/개선점:**
| 항목 | 상태 | 설명 |
|------|------|------|
| 메모리 중복 | ⚠️ | libvterm + Rust 양쪽에 스크롤백 데이터 저장 |
| FFI 오버헤드 | ⚠️ | 모든 호출이 C FFI를 통과 |
| Hyperlink 지원 | ❌ | OSC 8 하이퍼링크 미구현 |
| 이미지 프로토콜 | ❌ | Sixel, iTerm2 이미지 미지원 |

### 11.2 WeztermBackend (Production Ready ✅)

**구현 완료:**
- ✅ 모든 VtBackend trait 메서드
- ✅ 스크롤백 (wezterm 내부 관리, 효율적)
- ✅ 키보드 입력 인코딩 (수동 이스케이프 시퀀스)
- ✅ Damage tracking (전체 화면 기반)
- ✅ Title/Directory 지원
- ✅ 색상/속성 변환
- ✅ Scrollback batch 최적화 (ScrollbackPushBatch 이벤트)
- ✅ visible_cells() 이터레이터 사용 (CellStorage 변환 비용 제거)

**미구현/개선점:**
| 항목 | 상태 | 설명 |
|------|------|------|
| `set_default_colors` | 🚧 TODO | 색상 팔레트 설정 미구현 (line 63) |
| Damage 최적화 | ⚠️ | 항상 전체 화면 redraw, 부분 업데이트 미지원 |
| `get_cell` RwLock | ⚠️ | 매 호출마다 write lock 획득 (성능 영향) |
| Hyperlink 지원 | ❌ | wezterm은 지원하나 API 미노출 |
| 이미지 프로토콜 | ❌ | wezterm은 지원하나 API 미노출 |
| Keypad 키 | ⚠️ | Function 키만 구현, Keypad 키 미구현 |
| **Scrollback 성능** | ⚠️ | ghostty 대비 80% 수준 (30.7 vs 38.5 MB/s) |

**Scrollback 성능 분석 (2026-01-17):**

현재 wezterm large_output: **30.7 MB/s** (ghostty: 38.5 MB/s, 80% 수준)

| 최적화 | 상태 | 효과 |
|--------|------|------|
| ScrollbackPushBatch | ✅ 완료 | 이벤트 전송 N→1 |
| visible_cells() 사용 | ✅ 완료 | CellStorage 변환 비용 제거 |
| #[inline(always)] | ✅ 완료 | 함수 호출 오버헤드 감소 |

**추가 최적화 필요 (tattoy-wezterm-term 포크 필요):**

ghostty가 빠른 이유:
1. `dump_scrollback_row()` - 문자열 한 번에 반환
2. `dump_scrollback_row_cell_styles()` - 스타일 배열 한 번에 반환
3. 비트 플래그 직접 접근 (`s.flags & 0x02`)

wezterm 포크 시 추가할 API:
```rust
// tattoy-wezterm-surface/src/line/line.rs에 추가
impl Line {
    /// Dump line as (text, styles) tuple for efficient scrollback export
    pub fn dump_for_scrollback(&self) -> (Cow<str>, Vec<CellStyleSnapshot>) {
        let text = self.as_str();  // CellStorage::C일 때 zero-copy
        let styles: Vec<CellStyleSnapshot> = self.visible_cells()
            .map(|c| CellStyleSnapshot {
                fg: c.attrs().foreground(),
                bg: c.attrs().background(),
                flags: c.attrs().as_packed_flags(),  // 새로 추가 필요
            })
            .collect();
        (text, styles)
    }
}

// CellAttributes에 추가
impl CellAttributes {
    /// Pack attributes into a single u16 for fast comparison
    #[inline]
    pub fn as_packed_flags(&self) -> u16 {
        let mut flags = 0u16;
        if self.intensity() == Intensity::Bold { flags |= 0x01; }
        if self.italic() { flags |= 0x02; }
        if self.underline() != Underline::None { flags |= 0x04; }
        if self.blink() != Blink::None { flags |= 0x08; }
        if self.reverse() { flags |= 0x10; }
        if self.strikethrough() { flags |= 0x20; }
        flags
    }
}
```

**예상 효과:** ghostty 수준 (38+ MB/s) 달성 가능

**최적화 시도 이력 (2026-01-17):**

| 시도 | 변경 사항 | 결과 | 분석 |
|------|-----------|------|------|
| Baseline | visible_cells() + inline hints | 31.11 MB/s | 현재 최적 상태 |
| resize() 사용 | while loop → Vec::resize() | 30.93 MB/s | 미미한 차이 (오차 범위) |
| as_str() 최적화 | 전체 텍스트 추출 후 chars 인덱싱 | 28.83 MB/s | **악화** - chars().collect() 오버헤드 |

**결론:**
- 현재 구현은 이미 wezterm API 한계 내에서 최적화됨
- ghostty와의 23% 성능 차이는 **API 설계 차이**에서 기인:
  - ghostty: `dump_scrollback_row()` - 한 번에 전체 행 반환
  - wezterm: `visible_cells()` - 셀 단위 이터레이터
- **추가 최적화는 tattoy-wezterm-surface 포크 필요**

### 11.3 GhosttyBackend (Production Ready ✅)

**구현 완료:**
- ✅ 모든 VtBackend trait 메서드
- ✅ 스크롤백 (ghostty 내부 관리)
- ✅ 키보드 입력 인코딩 (ghostty_vt API)
- ✅ Damage tracking (dirty rows 기반)
- ✅ Row cache (70x 성능 향상)
- ✅ Hyperlink 지원 (`hyperlink_at`)
- ✅ Viewport 스크롤 (`scroll_viewport`)

**미구현/개선점:**
| 항목 | 상태 | 설명 |
|------|------|------|
| `get_title` | ❌ | 항상 None 반환 (ghostty API 미노출?) |
| `get_directory` | ❌ | 항상 None 반환 |
| Wide character width | ⚠️ | 항상 width=1 반환, 실제 너비 미반영 |
| 이미지 프로토콜 | ❌ | ghostty는 지원하나 API 미노출 |
| Ctrl+특수문자 | ⚠️ | 알파벳만 처리, `@[\]^_` 미처리 |

**개선 제안:**
```rust
// Wide character 너비 계산
fn get_cell(&self, row: i32, col: u16) -> Cell {
    // 현재: width: 1 (고정)
    // 개선: unicode_width::UnicodeWidthChar 사용
    let width = c.width().unwrap_or(1) as u8;
}
```

### 11.4 AlacrittyBackend (Stub ❌)

**구현 완료:**
- ✅ 기본 구조체 정의
- ✅ `new`, `resize`, `get_cursor`, `get_title`
- ✅ 색상/속성 변환 함수

**미구현 (TODO):**
| 항목 | 상태 | 설명 |
|------|------|------|
| `process_input` | 🚧 | 바이트 단위 처리, 비효율적 |
| `keyboard_unichar` | ❌ | TODO 주석만 존재 |
| `keyboard_key` | ❌ | TODO 주석만 존재 |
| `keyboard_start_paste` | ❌ | TODO 주석만 존재 |
| `keyboard_end_paste` | ❌ | TODO 주석만 존재 |
| `output_read` | ❌ | 항상 0 반환 |
| `is_eol` | ❌ | 항상 false 반환 |
| `get_damage` | ⚠️ | 항상 전체 화면 반환 |
| `clear_damage` | ❌ | 빈 구현 |
| Scrollback | ❌ | 미구현 |
| `get_directory` | ❌ | 항상 None |

**구현 필요 사항:**
1. `alacritty_terminal` API 재조사 (버전 호환성)
2. 키보드 입력 → 이스케이프 시퀀스 변환
3. Output buffer 관리
4. Damage tracking 구현

### 11.5 공통 개선점

| 항목 | 영향 백엔드 | 설명 |
|------|-------------|------|
| 이미지 프로토콜 | 전체 | ✅ 구현 완료 (2026-01-19) - 파싱 + 대용량 처리 + Elisp 렌더링 |
| OSC 52 클립보드 | 전체 | ✅ 구현 완료 (2026-01-18) - OSC Interceptor |
| Mouse 이벤트 | 전체 | ✅ 구현 완료 (2026-01-18) - OSC Interceptor |
| Alt screen 최적화 | 전체 | ✅ 구현 완료 - Pre-rendering |
| Unicode 정규화 | 전체 | ✅ 구현 완료 (2026-01-18) - Cell 구조체 개선 |
| 대용량 이미지 처리 | 전체 | ✅ 구현 완료 (2026-01-19) - ImageStorage 모듈 |

---

## 12. 향후 구현 계획

### 12.1 구현 우선순위 테이블

| 기능 | 구현 레이어 | 난이도 | 우선순위 | 설명 |
|------|-------------|--------|----------|------|
| Wezterm Damage 최적화 | Backend | 낮음 | **높음** | 부분 업데이트로 렌더링 성능 향상 |
| 마우스 이벤트 | vtermrs.el + lib.rs + Backend | 중간 | - | ✅ 구현 완료 (2026-01-18) - OSC Interceptor |
| OSC 52 클립보드 | Backend + lib.rs + vtermrs.el | 중간 | - | ✅ 구현 완료 (2026-01-18) - OSC Interceptor |
| Ghostty wide char | Backend | 낮음 | 중간 | 한글/이모지 너비 정확히 표시 |
| Wezterm Keypad 키 | Backend | 낮음 | 낮음 | 숫자패드 키 지원 |
| Unicode 정규화 | Backend (Cell 구조체) | 중간 | - | ✅ 구현 완료 (2026-01-18) |
| 이미지 프로토콜 | Backend + lib.rs + vtermrs.el | **높음** | - | ✅ 구현 완료 (2026-01-19) - 파싱 + 대용량 처리 + Elisp 렌더링 |
| Alacritty 전체 구현 | Backend | 높음 | 낮음 | 네 번째 백엔드 옵션 |

### 12.2 공통 기능 구현 가이드

#### 12.2.1 이미지 및 파일 전송 프로토콜 (iTerm2, Kitty)

터미널에서 이미지를 표시하거나 파일을 전송하기 위한 프로토콜.

**1. iTerm2 프로토콜 (OSC 1337)**
- **이미지 표시**: `ESC ] 1337 ; File = [args] : base64_data ^G`
- **파일 다운로드**: `inline=0` 인자를 사용하여 터미널에서 로컬로 파일 전송.
- **파일 업로드 (Drag & Drop)**: 
    - Emacs의 `drag-n-drop` 이벤트를 캡처.
    - 파일을 읽어 base64로 인코딩.
    - 쉘에 `cat <<EOF | base64 -d > filename ...` 식의 명령어를 주입하거나 전용 수신 스크립트 활용.

**2. Kitty 그래픽 프로토콜 (APC/DCS G)**
- iTerm2보다 복잡하지만 강력함 (공유 메모리 지원 등).
- `APC G [args] ; base64_data ST` 형식.

**구현 전략:**
- **Rust**: OSC/APC 시퀀스 파싱 및 데이터 추출.
- **Elisp**: `insert-image` 또는 overlay를 사용하여 이미지 렌더링.
- **필요 크레이트**: `base64` (필수), `image` (이미지 크기 계산 및 변환용).

#### 12.2.2 마우스 및 입력 프로토콜

TUI 앱에서 마우스 클릭, 드래그, 스크롤을 사용하는 기능.

**구현 레이어:**
- **Elisp**: `mouse-1`, `wheel-up` 등 이벤트를 터미널 좌표로 변환.
- **Rust**: 마우스 모드(SGR 등)를 추적하고 이스케이프 시퀀스 생성.
- **기존 계획**: 12.2.3 섹션 참조.

#### 12.2.3 Kitty 제어 프로토콜 (Remote Control)

Kitty 터미널을 외부에서 제어하기 위한 프로토콜.

- **방식**: 이스케이프 시퀀스 또는 Unix 도메인 소켓.
- **기능**: 창 생성, 레이아웃 변경, 텍스트 가져오기 등.
- **필요 크레이트**: `serde_json` (일부 메시지가 JSON 형식).

#### 12.2.4 Unicode 정규화 (조합 문자) ✅

악센트 등 조합 문자(combining characters)를 올바르게 처리하기 위해 Cell 구조체를 개선했습니다.

**개선된 Cell 구조체:**
```rust
pub struct Cell {
    pub chars: [char; 6],  // 기본 문자 + 최대 5개 조합 문자
    pub char_count: u8,    // 실제 문자 수
    pub width: u8,
    pub fg: Color,
    pub bg: Color,
    pub attrs: CellAttrs,
}
```

**구현 완료 (2026-01-18):**
- ✅ **VtBackend trait**: Cell 구조체 변경 및 `Cell::new()`, `Cell::char()` 편의 메서드 추가.
- ✅ **LibvtermBackend**: `VTermScreenCell.chars[6]` 데이터를 모두 추출하여 저장.
- ✅ **WeztermBackend**: `wezterm_term::Cell.str()`에서 최대 6개의 문자를 추출하여 저장.
- ✅ **GhosttyBackend**: 기본 문자 지원.
- ✅ **Renderer**: `chars` 배열을 순회하며 전체 문자열을 구성하도록 수정.
- ✅ **Scrollback**: `ScrollbackLine` 및 변환 로직 업데이트.
- ✅ **Tests**: 모든 단위 테스트 및 ERT 테스트가 새로운 Cell 구조에 맞게 업데이트됨.

#### 12.2.5 세션 관리 (tmux-like, Detach/Attach)

Emacs가 종료되어도 터미널 프로세스를 유지하고 나중에 다시 연결하는 기능.

- **핵심 라이브러리**: `diss` (https://github.com/yazgoo/diss)
- **메커니즘**:
    - Rust 모듈 내에서 별도의 세션 관리 스레드 또는 데몬 프로세스 운영.
    - PTY Master를 세션 관리자가 소유.
    - Emacs 버퍼는 세션 관리자에 "Attach"하여 화면 상태를 동기화.
- **필요 크레이트**: `diss`, `tokio` (비동기 IPC용).

#### 12.2.6 오디오 재생 프로토콜 (Custom OSC)

이미지 프로토콜과 유사하게 오디오 데이터를 전송받아 터미널 내에서 재생 버튼을 제공하는 기능.

**구현 전략:**
- **프로토콜**: iTerm2의 파일 전송 프로토콜(`OSC 1337`)을 확장하거나 커스텀 OSC 시퀀스 사용.
    - 예: `ESC ] 1337 ; File = name=sound.mp3;inline=1;type=audio : <base64> ^G`
- **Rust (Backend/Module)**:
    - OSC 시퀀스 파싱 및 base64 데이터 추출.
    - **메모리 최적화**: 대용량 오디오 데이터는 `RingScrollback`에 직접 저장하지 않고, 즉시 Emacs로 이벤트를 발생시킨 후 폐기.
    - `TermEvent::AudioFile { name, data }` 정의.
- **Elisp (vtermrs.el)**:
    - 이벤트를 수신하여 데이터를 로컬 임시 디렉토리(`/tmp/vtermrs-audio-...`)에 저장.
    - 터미널 버퍼의 현재 위치에 `[▶ Play: filename]` 형태의 버튼 삽입 (`make-button` 활용).
    - 버튼 클릭 시 외부 플레이어(`afplay`, `paplay`, `vlc` 등) 또는 Emacs `play-sound` 함수를 호출하여 재생.

**필요 크레이트:**
- `base64`: 데이터 디코딩용.
- `tempfile`: (선택 사항) Rust 레벨에서 임시 파일 관리가 필요할 경우.

**주의사항:**
- **스크롤백**: 오디오 버튼 자체는 스크롤백에 남겨두되, 원본 데이터는 파일 경로만 참조하도록 하여 메모리 낭비 방지.
- **보안**: 실행 파일이 오디오로 위장하여 전송될 가능성에 대비해 확장자 및 MIME 타입 검증 필요.

---

## 13. 참고 자료


- [emacs-module-rs](https://github.com/ubolonton/emacs-module-rs)
- [libvterm-rs](https://github.com/ajh/libvterm-rs)
- [vte crate](https://crates.io/crates/vte)
- [libghostty-vt announcement](https://mitchellh.com/writing/libghostty-is-coming)
- [Emacs Dynamic Modules](https://www.gnu.org/software/emacs/manual/html_node/elisp/Dynamic-Modules.html)
- [Original emacs-libvterm](https://github.com/akermu/emacs-libvterm)
- [tattoy-wezterm-term](https://crates.io/crates/tattoy-wezterm-term) - WezTerm fork for embedding
- [shadow-terminal](https://github.com/tattoy-org/shadow-terminal) - Reference implementation using tattoy-wezterm-term
