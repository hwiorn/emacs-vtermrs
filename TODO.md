# TODO

## Completed

### ✅ Rayon 병렬 렌더링 Thread-Safety
**해결됨**: `snapshot_screen()` 및 `snapshot_damage()` 메서드를 `VtBackend` trait에 추가.
- 단일 스레드에서 모든 cell을 `ScreenSnapshot`으로 수집
- `ScreenSnapshot`은 `Send + Sync`이므로 Rayon에서 안전하게 병렬 처리 가능
- `BatchRenderer`가 snapshot 기반으로 동작하도록 업데이트됨

### ✅ settermprop callback 구현
**해결됨**: `settermprop_callback` 구현 완료.
- `VTERM_PROP_TITLE`: 타이틀 변경 이벤트 (`TermEvent::TitleChanged`)
- `VTERM_PROP_CURSORVISIBLE`: 커서 가시성 변경 (`TermEvent::CursorVisibilityChanged`)
- `VTERM_PROP_ALTSCREEN`: 대체 화면 전환 (`TermEvent::AltScreenChanged`)
- `VTERM_PROP_REVERSE`: 역상 비디오 모드 (`TermEvent::ReverseVideoChanged`)

### ✅ bell callback 구현
**해결됨**: `bell_callback` 구현 완료. `TermEvent::Bell` 이벤트 발생.

## High Priority

### Emacs 27 Fallback
`open_channel`은 Emacs 28+에서만 사용 가능. Emacs 27 지원을 위해 timer polling fallback 필요.

**해결 방안:**
```elisp
(if (fboundp 'make-pipe-process)
    ;; Emacs 28+: open_channel 사용
    (vterm--setup-channel)
  ;; Emacs 27: timer polling
  (run-at-time 0 0.01 #'vterm--poll))
```

## Medium Priority

### resize callback 구현
터미널 크기 변경 시 콜백 처리.

## Low Priority

### termwiz/ghostty 백엔드 완성
현재 stub 구현만 있음. 실제 기능 구현 필요.

### Windows 지원
`open_channel` 대신 Windows용 알림 메커니즘 구현 필요.
- `PostMessage` with `WM_INPUTLANGCHANGE` 또는
- Named pipe 사용

### ✅ 성능 벤치마크
**완료**: `run_bench.sh` 및 `benchmark/vterm-bench.el` 추가.

벤치마크 결과 (2026-01-16):
| 시나리오 | Overlay | Text-Property | 비고 |
|---------|---------|---------------|------|
| Full screen 24x80 | 116 fps | 55 fps | Overlay 2x 빠름 |
| Partial update | 299K ops/s | 1.19M ops/s | Text-prop 4x 빠름 |
| Progress bar | 17.8K ops/s | 291K ops/s | Text-prop 16x 빠름 |
| vtermrs write | 5.3 MB/s | - | - |
| vtermrs redraw | 200K fps | - | - |

## Fast Rendering Optimization Plan

### Phase 1: Frame Coalescing (Elisp only)
**목표**: 빠른 연속 업데이트를 하나로 병합하여 불필요한 redraw 방지

```elisp
(defvar vterm--render-timer nil)
(defvar vterm--render-pending nil)
(defvar vterm--frame-interval 0.016)  ; 60fps max

(defun vterm--schedule-render ()
  (setq vterm--render-pending t)
  (unless vterm--render-timer
    (setq vterm--render-timer
          (run-at-time vterm--frame-interval nil #'vterm--do-render))))
```

**상태**: 미구현
**난이도**: 낮음
**효과**: 높음 (ratatui 같은 고속 TUI에서 CPU 사용량 대폭 감소)

### Phase 2: Damage-based Diff Rendering
**목표**: 변경된 셀만 업데이트

```rust
struct CellCache {
    cells: Vec<Vec<CachedCell>>,
    generation: u64,
}

struct CachedCell {
    cell: Cell,
    dirty: bool,
}
```

**상태**: 미구현
**난이도**: 중간
**효과**: 중간 (partial update 시나리오에서 효과적)

### Phase 3: Alt Screen Fast Path (Text-Property)
**목표**: Alt screen에서 text-property 기반 배치 렌더링

벤치마크 결과 분석:
- Full screen: Overlay가 2x 빠름 (기존 텍스트 위에 속성만 덮어씌움)
- Partial/Progress: Text-prop이 4-16x 빠름 (overlay 생성/삭제 오버헤드 없음)

**전략**: 
- Normal screen: Overlay 유지 (scrollback과 호환)
- Alt screen: Text-property 사용 (매 프레임 전체 교체)

```rust
fn render_alt_screen(&self, env: &Env, backend: &dyn VtBackend) -> Result<()> {
    let frame = self.build_frame_string(backend);
    env.call("erase-buffer", [])?;
    env.call("insert", [frame.text])?;
    for span in frame.spans {
        env.call("put-text-property", [span.start, span.end, "face", span.face])?;
    }
}
```

**상태**: 미구현
**난이도**: 중간
**효과**: 높음 (ratatui, htop 등에서 체감 성능 향상)

### Phase 4: Pre-rendering in Rust
**목표**: Rust에서 frame 데이터 준비, Elisp에서 적용만

```rust
#[defun]
fn get_prerendered_frame(env: &Env, term: Value) -> Result<Value> {
    // Returns: (text . spans-vector)
    // spans-vector: [[start end fg bg attrs] ...]
}
```

**상태**: 미구현
**난이도**: 높음
**효과**: 중간 (FFI 호출 횟수 감소)

## Notes

### Thread-Safety 요약

| 컴포넌트 | Thread-Safe | 비고 |
|----------|-------------|------|
| EventChannel | ✅ | crossbeam-channel + AtomicBool |
| RingScrollback | ✅ | RwLock으로 보호 |
| libvterm FFI | ❌ | 단일 스레드에서만 호출 |
| ScreenSnapshot | ✅ | 불변 데이터, Rayon 병렬 처리 가능 |
| termwiz Surface | ✅ | Rust native |

### Emacs API 버전 요구사항

| 기능 | 최소 버전 |
|------|-----------|
| Dynamic modules | Emacs 25 |
| open_channel | Emacs 28 |
