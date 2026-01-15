# TODO

## High Priority

### Rayon 병렬 렌더링 Thread-Safety
libvterm은 thread-safe하지 않아서 Rayon 병렬 렌더링 시 race condition 발생 가능.

**현재 문제:**
```rust
// 여러 스레드에서 동시에 호출 - 위험!
rows.par_iter().map(|row| backend.get_cell(row, col))
```

**해결 방안:**
1. 스냅샷 방식 - 단일 스레드에서 모든 cell을 먼저 수집 후 병렬 처리
```rust
// 단일 스레드에서 cell 수집
let cells: Vec<Vec<Cell>> = (0..rows)
    .map(|row| (0..cols).map(|col| backend.get_cell(row, col)).collect())
    .collect();

// 이제 병렬 처리 가능
let rendered: Vec<String> = cells.par_iter()
    .map(|row_cells| render_row(row_cells))
    .collect();
```

2. VtBackend trait에 `snapshot_screen()` 메서드 추가
```rust
pub trait VtBackend: Send + Sync {
    fn snapshot_screen(&self) -> ScreenSnapshot;
}
```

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

### settermprop callback 구현
현재 `settermprop` callback이 None으로 설정되어 있음. 터미널 속성 변경 (title, icon 등) 처리 필요.

### bell callback 구현
벨 소리 이벤트 처리 (`TermEvent::Bell` 사용).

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
| termwiz Surface | ✅ | Rust native |

### Emacs API 버전 요구사항

| 기능 | 최소 버전 |
|------|-----------|
| Dynamic modules | Emacs 25 |
| open_channel | Emacs 28 |
