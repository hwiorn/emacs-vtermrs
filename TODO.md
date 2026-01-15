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

### 성능 벤치마크
- 대용량 출력 처리 속도 측정
- 스크롤백 push/pop 성능 측정
- 렌더링 지연 측정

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
