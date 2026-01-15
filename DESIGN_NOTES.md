# Backend Design & API Mapping Notes

이 문서는 `VtBackend` 트레이트가 각 실제 라이브러리(`libvterm`, `termwiz`, `ghostty`)와 어떻게 매핑되는지 분석하고 설계를 구체화하기 위해 작성됨.

---

## 1. VtBackend Trait Definition (Draft)

```rust
pub trait VtBackend: Send + Sync {
    fn new(rows: u16, cols: u16) -> Result<Self> where Self: Sized;
    fn process_input(&mut self, data: &[u8]) -> Result<()>; // PTY -> VT
    fn get_cell(&self, row: i32, col: i32) -> Cell;         // VT -> Renderer
    fn resize(&mut self, rows: u16, cols: u16) -> Result<()>;
    fn get_cursor(&self) -> CursorPos;
    // ... (기타 상태 조회)
}
```

---

## 2. Backend Implementation Analysis

### A. LibvtermBackend (`libvterm-rs`)

기존 C 코드와 가장 유사한 구조.

| VtBackend Method | libvterm API (C/Rust Wrapper) | 비고 |
|------------------|-------------------------------|------|
| `new` | `vterm_new(rows, cols)` | `VTerm*` 핸들 생성 |
| `process_input` | `vterm_input_write(vt, data, len)` | 바이트 스트림 주입 |
| `get_cell` | `vterm_screen_get_cell(screen, pos, &cell)` | `VTermScreenCell` -> `Cell` 변환 필요 |
| `resize` | `vterm_set_size(vt, rows, cols)` | |
| `get_cursor` | `vterm_state_get_cursorpos(state, &pos)` | |

**구현 전략:**
- `libvterm-rs`가 `VTerm`, `VTermScreen`, `VTermState` 포인터를 안전하게 감싸야 함.
- Thread-safety(`Send`/`Sync`)를 위해 `RwLock<VTerm>` 사용 권장 (렌더링 시 Read Lock, 입력 처리 시 Write Lock).

### B. TermwizBackend (`termwiz`)

WezTerm의 엔진. 파서와 화면 상태가 분리되어 있어 접착 코드가 필요함.

| VtBackend Method | termwiz API | 구현 로직 |
|------------------|-------------|-----------|
| `new` | `Surface::new(rows, cols)`<br>`Parser::new()` | `struct TermwizBackend { surface: RwLock<Surface>, parser: Parser }` |
| `process_input` | `parser.parse(data, |action| surface.write().add_change(action))` | 파서의 액션을 Surface에 적용 (Write Lock) |
| `get_cell` | `surface.read().screen_lines[row].cells[col]` | `ScreenLine` 내부 접근 (Read Lock) |
| `resize` | `surface.write().resize(rows, cols)` | |
| `get_cursor` | `surface.read().cursor_position()` | |

**특이사항:**
- `termwiz`는 `Change`라는 변경 로그를 제공함. 이를 활용하면 `get_damage` 구현 시 전체 스캔 없이 변경된 부분만 정확히 알 수 있음 (최적화 포인트).
- `Surface`는 자체적으로 스크롤백을 관리하지 않을 수 있음 (설정 확인 필요).

### C. GhosttyBackend (`ghostty` crate / C-ABI)

Zig로 작성되었으나 C ABI를 통해 연동.

| VtBackend Method | ghostty C-ABI (예상) | 비고 |
|------------------|----------------------|------|
| `new` | `ghostty_vt_new(rows, cols)` | |
| `process_input` | `ghostty_vt_write(vt, data, len)` | |
| `get_cell` | `ghostty_vt_get_cell(vt, row, col)` | |
| `resize` | `ghostty_vt_resize(vt, rows, cols)` | |

**구현 전략:**
- `ghostty` crate가 제공하는 Safe Rust 래퍼를 우선 사용.
- 만약 crate가 GUI 런타임까지 포함하여 무겁다면, `ghostty-sys` 레벨에서 VT만 추출하여 사용.

---

## 3. Data Structure Mapping

### `Cell` 구조체 통일

각 백엔드의 Cell 표현이 다르므로, 우리만의 공통 `Cell` 구조체로 변환 비용이 발생함.

```rust
pub struct Cell {
    pub char: char,      // Primary character
    pub fg: Color,
    pub bg: Color,
    pub flags: CellFlags, // bold, italic, etc.
}
```

- **libvterm**: `VTermScreenCell.chars` (u32 배열) -> `char` (첫 번째만 사용하거나 조합형 처리)
- **termwiz**: `termwiz::cell::Cell` -> `Cell` 변환 (속성 매핑)
- **ghostty**: `GhosttyCell` -> `Cell` 변환

---

## 4. 결론 및 검증

- **가능성**: 3가지 백엔드 모두 `VtBackend` 트레이트로 추상화 가능함.
- **Termwiz의 장점**: `Surface`의 `changes()` API를 통해 `get_damage`를 O(1)에 가깝게 구현 가능. (libvterm은 O(rows) 스캔 필요).
- **스레드 모델**: `VtBackend` 구현체 내부에 `RwLock`을 두어 `Send + Sync`를 보장해야 함. 렌더링 스레드는 `read()`, 입력 스레드는 `write()`로 경합 최소화.
