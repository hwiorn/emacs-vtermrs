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

### ✅ Emacs 27 Fallback
**해결됨**: `vtermrs--async-channel-available-p`에서 Emacs 버전 체크.
- Emacs 28+: `open_channel` 사용 (즉시 알림)
- Emacs 27: 자동으로 timer polling 사용 (frame coalescing과 통합)

## Medium Priority

### vtermrs-session-server PTY 통합
네이티브 세션 서버 완성을 위한 PTY 통합.
- `src/bin/vtermrs-session-server.rs`의 TODO 항목 구현
- `portable-pty` 통합
- VT backend 인스턴스 생성
- PTY ↔ Backend 데이터 흐름

### libvtermrs 기본 색상 설정
`src/backend/libvtermrs.rs` line 76 구현.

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

### ✅ Phase 1: Frame Coalescing (Elisp only)
**목표**: 빠른 연속 업데이트를 하나로 병합하여 불필요한 redraw 방지

**구현 완료**: `vterm-ext.el`에 추가
- `vterm-ext-frame-rate`: 최대 프레임 레이트 설정 (기본 60fps)
- `vterm-ext--schedule-render`: 타이머 기반 렌더 스케줄링
- `vterm-ext--do-render`: 실제 렌더 실행

**상태**: ✅ 완료
**난이도**: 낮음
**효과**: 높음 (ratatui 같은 고속 TUI에서 CPU 사용량 대폭 감소)

### ✅ Phase 2: Damage-based Diff Rendering
**목표**: 변경된 행만 업데이트

**구현 완료**: `src/renderer.rs`
- `RowHash`: 행 내용의 해시값 + 실제 내용 + face spans 저장
- `prerender_diff()`: 이전 프레임과 비교하여 변경된 행만 반환
- `render_diff_and_flush()`: 변경된 행만 Emacs 버퍼에 적용

**API**: `vterm--redraw-diff`

**상태**: ✅ 완료
**난이도**: 중간
**효과**: 중간 (부분 업데이트 시 성능 향상)

### ✅ Phase 3: Alt Screen Fast Path (Text-Property)
**목표**: Alt screen에서 text-property 기반 배치 렌더링

**구현 완료**: `src/renderer.rs`의 `refresh_screen_text_property()`
- Alt screen + full redraw 시 자동으로 text-property 방식 사용
- 전체 화면을 한 번에 문자열로 생성 후 insert
- span 단위로 face 속성 적용

**전략**: 
- Normal screen: Overlay 유지 (scrollback과 호환)
- Alt screen: Text-property 사용 (매 프레임 전체 교체)

**상태**: ✅ 완료
**난이도**: 중간
**효과**: 높음 (ratatui, htop 등에서 체감 성능 향상)

### ✅ Phase 4: Pre-rendering in Rust
**목표**: Rust에서 frame 데이터 준비, Elisp에서 적용만

**구현 완료**: `src/renderer.rs` + `src/lib.rs`
- `PrerenderedFrame`: 텍스트 + face spans + 커서 위치
- `prerender_frame()`: 전체 프레임을 Rust에서 준비
- `vterm--get-prerendered-frame`: Elisp에서 호출 가능한 API

**반환 형식** (Elisp):
```elisp
(text spans-vector cursor-cons)
;; text: "Hello World\nLine 2"
;; spans: [[0 5 ":foreground \"#FF0000\""] [6 11 ":weight bold"]]
;; cursor: (0 . 5)
```

**상태**: ✅ 완료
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
