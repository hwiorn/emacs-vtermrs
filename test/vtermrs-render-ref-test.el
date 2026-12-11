;;; vtermrs-render-ref-test.el --- Automated Rendering Reference & Cross-Backend Differential Tests -*- lexical-binding: t; -*-

;;; Commentary:
;; Modeled after Alacritty's Ref Tests, Ghostty's esctest2 protocol suite,
;; and cross-backend differential testing: feeds raw ANSI/VT byte streams
;; through all 4 compiled VT backends (libvtermrs, ghostty, wezterm, alacritty)
;; into real Emacs buffers and verifies:
;;   1. Exact rendered text grid (row by row, column by column)
;;   2. Exact Emacs face attributes (:foreground, :background, :weight, :slant, :underline, :strike-through)
;;   3. Cross-backend visual parity (all 4 backends match the reference oracle)
;;   4. Zero `erase-buffer' flicker on incremental TUI updates

;;; Code:

(require 'ert)
(require 'cl-lib)
(require 'subr-x)
(require 'vtermrs)

(defconst vtermrs-ref--backends '(libvtermrs ghostty wezterm alacritty))

(defun vtermrs-ref--face-at (pos)
  "Return the rendered face plist at POS (from text-property or overlay)."
  (or (get-text-property pos 'face)
      (cl-some (lambda (o) (overlay-get o 'face)) (overlays-at pos))))

(defun vtermrs-ref--row-text (row)
  "Return trimmed text of 0-based buffer ROW."
  (save-excursion
    (goto-char (point-min))
    (forward-line row)
    (string-trim-right
     (buffer-substring-no-properties (line-beginning-position) (line-end-position)))))

(defun vtermrs-ref--render-stream (backend rows cols chunks)
  "Render CHUNKS through BACKEND in a ROWS x COLS temp buffer.
Returns a plist (:text :rows :faces) captured from the live Emacs buffer."
  (let ((vtermrs-backend backend))
    (with-temp-buffer
      (let ((term (vtermrs--new rows cols 500 nil nil nil nil nil))
            (inhibit-read-only t))
        (dolist (chunk chunks)
          (vtermrs--write-input term chunk)
          (vtermrs--redraw term))
        (let* ((text (buffer-string))
               (row-list (cl-loop for r from 0 below (count-lines (point-min) (point-max))
                                  collect (vtermrs-ref--row-text r)))
               (face-runs nil))
          (save-excursion
            (goto-char (point-min))
            (while (< (point) (point-max))
              (let ((f (vtermrs-ref--face-at (point)))
                    (ch (char-after (point))))
                (when (and f (not (eq ch ?\n)) (not (eq ch ?\s)))
                  (push (cons (char-to-string ch) f) face-runs)))
              (forward-char 1)))
          (list :text text :rows row-list :faces (nreverse face-runs)))))))

;;; 1. SGR TrueColor, 256-color, Bold, Italic, Underline, Strike-through
(ert-deftest vtermrs-ref-sgr-colors-and-attributes ()
  "Ref test: 24-bit RGB, 256-color, bold, italic, underline, strike across all 4 backends."
  (let ((stream (list
                 (concat
                  "\033[H"
                  "\033[38;2;12;180;240;48;2;30;40;50mRGB\033[0m "
                  "\033[1;3;4;9mATTR\033[0m "
                  "\033[38;5;196;48;5;235mC256\033[0m"))))
    (dolist (b vtermrs-ref--backends)
      (let ((vtermrs-backend b))
        (with-temp-buffer
          (let ((term (vtermrs--new 6 60 100 nil nil nil nil nil))
                (inhibit-read-only t))
            (dolist (c stream)
              (vtermrs--write-input term c)
              (vtermrs--redraw term))
            (should (equal (vtermrs-ref--row-text 0) "RGB ATTR C256"))
            ;; Verify RGB foreground & background
            (goto-char (point-min))
            (should (search-forward "RGB" nil t))
            (let ((f (vtermrs-ref--face-at (match-beginning 0))))
              (should (listp f))
              (should (equal (upcase (plist-get f :foreground)) "#0CB4F0"))
              (should (equal (upcase (plist-get f :background)) "#1E2832")))
            ;; Verify bold + italic + underline + strike-through
            (should (search-forward "ATTR" nil t))
            (let ((f (vtermrs-ref--face-at (match-beginning 0))))
              (should (eq (plist-get f :weight) 'bold))
              (should (eq (plist-get f :slant) 'italic))
              (should (plist-get f :underline))
              (should (plist-get f :strike-through)))
            ;; Verify exact 256-color cube (196 = #FF0000) and grayscale (235 = #262626)
            (should (search-forward "C256" nil t))
            (let ((f (vtermrs-ref--face-at (match-beginning 0))))
              (should (equal (upcase (plist-get f :foreground)) "#FF0000"))
              (should (equal (upcase (plist-get f :background)) "#262626")))))))))

;;; 2. DECSTBM Scroll Region (vim / tmux / htop fixed header & footer)
(ert-deftest vtermrs-ref-decstbm-scroll-region ()
  "Ref test: DECSTBM scroll region preserves fixed header and footer rows on all 4 backends."
  (let ((stream (list
                 "\033[1;1HHEADER-ROW-0"
                 "\033[8;1HFOOTER-ROW-7"
                 "\033[2;7r"         ; Scroll region: 1-based rows 2..7 (0-based 1..6)
                 "\033[2;1H"
                 "S1\r\nS2\r\nS3\r\nS4\r\nS5\r\nS6\r\nS7\r\nS8")))
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 8 40 stream))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "HEADER-ROW-0"))
        (should (equal (nth 1 rows) "S3"))
        (should (equal (nth 6 rows) "S8"))
        (should (equal (nth 7 rows) "FOOTER-ROW-7"))))))

;;; 3. Box-drawing TUI frame (htop / btop style layout + colored bar)
(ert-deftest vtermrs-ref-box-drawing-tui-frame ()
  "Ref test: Unicode box drawing + colored progress bars align identically on all 4 backends."
  (let ((frame (concat
                "\033[H"
                "┌────────────────────┐\r\n"
                "│ \033[32mCPU\033[0m [\033[1;31m|||||\033[0m   62%] │\r\n"
                "└────────────────────┘")))
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 5 30 (list frame)))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "┌────────────────────┐"))
        (should (equal (nth 1 rows) "│ CPU [|||||   62%] │"))
        (should (equal (nth 2 rows) "└────────────────────┘"))))))

;;; 4. CJK Wide Characters + Partial Overwrite
(ert-deftest vtermrs-ref-cjk-wide-chars-and-overwrite ()
  "Ref test: Korean, Japanese, Chinese wide chars render cleanly without column drift."
  (let ((stream (list
                 "\033[1;1H\033[32m한글\033[0m \033[33m日本語\033[0m \033[36m中文测试\033[0m END"
                 "\033[2;1H가나다라"
                 "\033[2;3HXY")))  ; Overwrite '나' (cols 3-4) with ASCII "XY"
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 4 40 stream))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "한글 日本語 中文测试 END"))
        (should (equal (nth 1 rows) "가XY다라"))))))

;;; 5. esctest Core Editing Primitives (ICH, DCH, ECH, IL, DL, EL)
(ert-deftest vtermrs-ref-esctest-editing-primitives ()
  "Ref test: ICH (@), DCH (P), ECH (X), EL (K), IL (L), DL (M) match across all 4 backends."
  (let ((stream (list
                 "\033[1;1HABCDEFGH"
                 "\033[1;3H\033[2@"   ; ICH 2 at col 3 -> "AB  CDEFGH"
                 "\033[2;1H12345678"
                 "\033[2;3H\033[2P"   ; DCH 2 at col 3 -> "125678"
                 "\033[3;1HXXXXXXXX"
                 "\033[3;3H\033[3X"   ; ECH 3 at col 3 -> "XX   XXX"
                 "\033[4;1HKEEP_DROP"
                 "\033[4;5H\033[K"))) ; EL 0 at col 5 -> "KEEP"
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 6 30 stream))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "AB  CDEFGH"))
        (should (equal (nth 1 rows) "125678"))
        (should (equal (nth 2 rows) "XX   XXX"))
        (should (equal (nth 3 rows) "KEEP"))))))

;;; 6. Alternate Screen Roundtrip Preserves Primary Screen & Scrollback
(ert-deftest vtermrs-ref-alt-screen-roundtrip ()
  "Ref test: Entering and exiting ?1049h/l restores primary screen and scrollback on all 4 backends."
  (let ((stream (list
                 (mapconcat (lambda (i) (format "PRIMARY-LINE-%02d" i))
                            (number-sequence 1 12) "\r\n")
                 "\033[?1049h\033[H\033[35mALT-SCREEN-TUI\033[0m"
                 "\033[?1049l")))
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 6 40 stream))
             (text (plist-get res :text)))
        (should (string-match-p "PRIMARY-LINE-01" text))
        (should (string-match-p "PRIMARY-LINE-12" text))
        (should-not (string-match-p "ALT-SCREEN-TUI" text))))))

;;; 7. Cross-Backend Differential Oracle (ghostty == alacritty == wezterm == libvtermrs)
(ert-deftest vtermrs-ref-cross-backend-differential-oracle ()
  "Differential oracle: all 4 backends must render identical text for a complex ANSI+CJK recording."
  (let* ((recording
          (list
           "\033[H\033[1;34mdrwxr-xr-x\033[0m  5 user  staff   160B \033[36m프로젝트\033[0m/\r\n"
           "\033[32m-rwxr-xr-x\033[0m  1 user  staff   7.1M \033[1;32mvtermrs\033[0m\r\n"
           "\033[38;2;255;165;0mWARN\033[0m: 日本語 & 中文 & ASCII OK\r\n"
           "\033[2;34H\033[31mUPDATED\033[0m"))
         (oracle (vtermrs-ref--render-stream 'ghostty 6 60 recording))
         (oracle-rows (plist-get oracle :rows)))
    (dolist (b '(alacritty wezterm libvtermrs))
      (let* ((got (vtermrs-ref--render-stream b 6 60 recording))
             (got-rows (plist-get got :rows)))
        (should (equal got-rows oracle-rows))))))

;;; 8. Zero-Flicker Incremental TUI Updates (20 live dashboard ticks)
(ert-deftest vtermrs-ref-zero-flicker-incremental-tui ()
  "Ref test: 20 incremental TUI updates must trigger 0 `erase-buffer' calls on all 4 backends."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 8 50 100 nil nil nil nil nil))
              (inhibit-read-only t)
              (erase-count 0))
          ;; Initial dashboard frame
          (vtermrs--write-input term "\033[H=== DASHBOARD ===\r\nCPU:  0%\r\nMEM: 10%")
          (vtermrs--redraw term)
          (let ((orig-erase (symbol-function 'erase-buffer)))
            (cl-letf (((symbol-function 'erase-buffer)
                       (lambda ()
                         (cl-incf erase-count)
                         (funcall orig-erase))))
              (dotimes (tick 20)
                (vtermrs--write-input
                 term
                 (format "\033[2;6H\033[32m%2d%%\033[0m\033[3;6H\033[33m%2d%%\033[0m"
                         (* tick 5) (+ 10 tick)))
                (vtermrs--redraw term))))
          (should (= erase-count 0))
          (should (equal (vtermrs-ref--row-text 0) "=== DASHBOARD ==="))
          (should (equal (vtermrs-ref--row-text 1) "CPU: 95%"))
          (should (equal (vtermrs-ref--row-text 2) "MEM: 29%")))))))

;;; 9. OSC 10/11 Foreground/Background Color Query (Vim dark/light auto-detection)
(ert-deftest vtermrs-ref-osc11-background-color-query ()
  "Ref test: OSC 10/11 color queries must reply with 16-bit rgb:RRRR/GGGG/BBBB even when unset."
  (with-temp-buffer
    (let ((vtermrs--term 'dummy-term)
          (vtermrs--process 'dummy-proc)
          (vtermrs--foreground-color nil)
          (vtermrs--background-color nil)
          (sent nil))
      (cl-letf (((symbol-function 'process-send-string)
                 (lambda (_proc str) (push str sent))))
        (vtermrs--handle-color-query 'background nil)
        (vtermrs--handle-color-query 'foreground nil)
        (setq sent (nreverse sent))
        (should (= (length sent) 2))
        (should (string-match-p "\\`\e\\]11;rgb:[0-9a-f]\\{4\\}/[0-9a-f]\\{4\\}/[0-9a-f]\\{4\\}\e\\\\\\'"
                                (nth 0 sent)))
        (should (string-match-p "\\`\e\\]10;rgb:[0-9a-f]\\{4\\}/[0-9a-f]\\{4\\}/[0-9a-f]\\{4\\}\e\\\\\\'"
                                (nth 1 sent)))))))

;;; 10. Emacs Theme ANSI-16 Palette Sync
(ert-deftest vtermrs-ref-theme-ansi-palette-sync ()
  "Ref test: `vtermrs--set-ansi-palette' updates rendered ANSI-16 colors cleanly."
  (let ((custom-palette (list "#111111" "#AA2233" "#22BB44" "#CCAA22"
                              "#3366CC" "#9944AA" "#22AAAA" "#DDDDDD"
                              "#555555" "#FF5566" "#55FF77" "#FFEE55"
                              "#6699FF" "#CC77DD" "#55DDDD" "#FFFFFF")))
    (unwind-protect
        (progn
          (should (vtermrs--set-ansi-palette custom-palette))
          (let ((vtermrs-backend 'ghostty))
            (with-temp-buffer
              (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
                    (inhibit-read-only t))
                (vtermrs--write-input term "\033[H\033[34mBLUE\033[0m")
                (vtermrs--redraw term)
                (goto-char (point-min))
                (should (search-forward "BLUE" nil t))
                (let ((f (vtermrs-ref--face-at (match-beginning 0))))
                  (should (equal (upcase (plist-get f :foreground)) "#3366CC")))))))
      (vtermrs--sync-theme-palette))))

;;; 11. Inline TUI Redraw (Claude Code / Codex / Agy style: ?2026 sync, rounded borders, spinners, CSI A + CSI J)
(ert-deftest vtermrs-ref-inline-tui-claude-codex-agy ()
  "Ref test: Inline TUI with ?2026 sync output, rounded boxes, spinners, and CSI A/J redraws."
  (let ((frames
         (list
          ;; Prior scrollback + initial inline menu
          (concat
           (mapconcat (lambda (i) (format "history-line-%02d" i)) (number-sequence 1 12) "\r\n")
           "\r\n"
           "\033[?2026h\033[?25l"
           "\033[38;2;217;119;87m╭────────────────────────╮\033[0m\r\n"
           "\033[38;2;217;119;87m│\033[0m ⠋ \033[1mClaude / Agy / Codex\033[0m \033[38;2;217;119;87m│\033[0m\r\n"
           "\033[38;2;217;119;87m╰────────────────────────╯\033[0m\r\n"
           "> Option 1 (한글)\r\n"
           "  Option 2 (日本語)"
           "\033[?2026l")
          ;; In-place redraw moving cursor up 4 rows + erase to end + update selection & spinner
          (concat
           "\033[?2026h\r\033[4A\033[0J"
           "\033[38;2;217;119;87m╭────────────────────────╮\033[0m\r\n"
           "\033[38;2;217;119;87m│\033[0m ⠙ \033[1mClaude / Agy / Codex\033[0m \033[38;2;217;119;87m│\033[0m\r\n"
           "\033[38;2;217;119;87m╰────────────────────────╯\033[0m\r\n"
           "  Option 1 (한글)\r\n"
           "> Option 2 (日本語)"
           "\033[?25h\033[?2026l"))))
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 8 40 frames))
             (txt (plist-get res :text)))
        (should (string-match-p "history-line-01" txt))
        (should (string-match-p "╭────────────────────────╮" txt))
        (should (string-match-p "⠙ Claude / Agy / Codex" txt))
        (should (string-match-p "> Option 2 (日本語)" txt))
        ;; Old spinner frame must be replaced, not duplicated
        (should-not (string-match-p "⠋ Claude" txt))))))

;;; 12. BCE (Background Color Erase) Full-Width Statusline in Alt-Screen (Vim / htop)
(ert-deftest vtermrs-ref-bce-colored-statusline-not-trimmed ()
  "Ref test: Styled trailing spaces (BCE statuslines / highlight bars) must NOT be trimmed in alt-screen."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          ;; Alt-screen Vim/htop statusline with RGB background filled to end-of-line via CSI K
          (vtermrs--write-input term "\033[?1049h\033[1;1H\033[48;2;30;40;50m-- INSERT --\033[K\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (let* ((line (buffer-substring-no-properties (line-beginning-position) (line-end-position)))
                 (last-col-pos (1- (line-end-position)))
                 (face-at-end (vtermrs-ref--face-at last-col-pos)))
            (should (= (length line) 40))
            (should (equal (upcase (plist-get face-at-end :background)) "#1E2832"))))))))

;;; 13. DEC Mode 2026 Synchronized Output (prevents blank/torn intermediate TUI frames)
(ert-deftest vtermrs-ref-dec-2026-synchronized-output-no-blank-frame ()
  "Ref test: Clear+redraw split across chunks inside ?2026h..?2026l must never flash blank."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[?1049h\033[HSTABLE-CONTENT")
          (vtermrs--redraw term)
          (should (string-match-p "STABLE-CONTENT" (buffer-string)))
          ;; Chunk 1: begin sync update + erase entire screen (mid-frame!)
          (vtermrs--write-input term "\033[?2026h\033[H\033[2J")
          (vtermrs--redraw term)
          ;; Screen must NOT flash blank while ?2026h is open
          (should (string-match-p "STABLE-CONTENT" (buffer-string)))
          ;; Chunk 2: draw new frame + end sync update
          (vtermrs--write-input term "\033[HNEW-ATOMIC-FRAME\033[?2026l")
          (vtermrs--redraw term)
          (should (string-match-p "NEW-ATOMIC-FRAME" (buffer-string)))
          (should-not (string-match-p "STABLE-CONTENT" (buffer-string))))))))

;;; 14. DECTCEM (?25l / ?25h) Cursor Visibility Sync
(ert-deftest vtermrs-ref-dectcem-cursor-visibility-hide-show ()
  "Ref test: ?25l hides Emacs cursor-type and ?25h restores it."
  (let ((vtermrs-backend 'ghostty))
    (with-temp-buffer
      (let ((term (vtermrs--new 6 40 50 nil nil nil nil nil))
            (vtermrs--term nil)
            (vtermrs--cursor-shape 'box)
            (cursor-type 'box))
        (setq vtermrs--term term)
        (vtermrs--write-input term "\033[?25l")
        (vtermrs--handle-events (vtermrs--poll-events term))
        (should (null cursor-type))
        (vtermrs--write-input term "\033[?25h")
        (vtermrs--handle-events (vtermrs--poll-events term))
        (should (eq cursor-type 'box))))))

;;; 15. Reverse Video (SGR 7) + IL/DL/RI Scroll Ops (Vim k/Ctrl-U & statusline)
(ert-deftest vtermrs-ref-reverse-video-and-il-dl-ri ()
  "Ref test: SGR 7 reverse video, IL (CSI L), DL (CSI M), and RI (ESC M) across all 4 backends."
  (let ((stream (list
                 "\033[1;1HROW-1\r\nROW-2\r\nROW-3\r\nROW-4"
                 "\033[2;1H\033[1LINSERTED"    ; IL 1 at row 2 -> shifts ROW-2.. down
                 "\033[4;1H\033[1M"            ; DL 1 at row 4 -> removes ROW-3
                 "\033[5;1H\033[7mREV-STATUS\033[0m")))
    (dolist (b vtermrs-ref--backends)
      (let ((vtermrs-backend b))
        (with-temp-buffer
          (let ((term (vtermrs--new 6 40 50 nil nil nil nil nil))
                (inhibit-read-only t))
            (dolist (c stream)
              (vtermrs--write-input term c)
              (vtermrs--redraw term))
            (should (equal (vtermrs-ref--row-text 0) "ROW-1"))
            (should (equal (vtermrs-ref--row-text 1) "INSERTED"))
            (should (equal (vtermrs-ref--row-text 2) "ROW-2"))
            (should (equal (vtermrs-ref--row-text 3) "ROW-4"))
            (should (equal (vtermrs-ref--row-text 4) "REV-STATUS"))
            (goto-char (point-min))
            (should (search-forward "REV-STATUS" nil t))
            (let ((f (vtermrs-ref--face-at (match-beginning 0))))
              (should (plist-get f :inverse-video)))))))))

;;; 16. SGR 2 Dim/Faint Rendering (Claude Code / Codex / Agy / zsh-autosuggestions)
(ert-deftest vtermrs-ref-sgr-dim-faint ()
  "Ref test: SGR 2 (dim/faint) renders :weight light and dimmed foreground on ghostty/wezterm/alacritty."
  (dolist (b '(ghostty wezterm alacritty))
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[H\033[2mDIM-HINT\033[0m NORMAL")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "DIM-HINT" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (eq (plist-get f :weight) 'light))
            (should (equal (upcase (plist-get f :foreground)) "#808080"))))))))

;;; 17. Normal-Screen Curly Underline & Underline Color (Neovim/Vim/Claude LSP diagnostics)
(ert-deftest vtermrs-ref-normal-screen-curly-underline-color ()
  "Ref test: Curly underline (SGR 4:3) + underline color (SGR 58;2) render on normal screen."
  (dolist (b '(ghostty wezterm alacritty))
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          ;; Initial render so subsequent update takes normal-screen text-property path
          (vtermrs--write-input term "\033[Hinit\r\n")
          (vtermrs--redraw term)
          (vtermrs--write-input term "\033[2;1H\033[4:3m\033[58;2;255;85;85mDIAG\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "DIAG" nil t))
          (let* ((f (vtermrs-ref--face-at (match-beginning 0)))
                 (ul (plist-get f :underline)))
            (should (listp ul))
            (should (eq (plist-get ul :style) 'wave))
            (should (equal (upcase (plist-get ul :color)) "#FF5555"))))))))

;;; 18. Shift+Return Multi-Line Input for Claude Code / Codex / Agy
(ert-deftest vtermrs-ref-shift-return-binding ()
  "Ref test: Shift+Return sends CSI u \\e[13;2u under Kitty keyboard and \\e\\r otherwise."
  (should (eq (lookup-key vtermrs-mode-map [S-return]) #'vtermrs-send-shift-return))
  (let ((sent nil)
        (vtermrs--term 'dummy-term))
    (cl-letf (((symbol-function 'vtermrs-send-string)
               (lambda (s) (push s sent)))
              ((symbol-function 'vtermrs--get-kitty-keyboard-flags)
               (lambda (_term) 1)))
      (vtermrs-send-shift-return)
      (should (equal (car sent) "\e[13;2u")))
    (setq sent nil)
    (cl-letf (((symbol-function 'vtermrs-send-string)
               (lambda (s) (push s sent)))
              ((symbol-function 'vtermrs--get-kitty-keyboard-flags)
               (lambda (_term) 0)))
      (vtermrs-send-shift-return)
      (should (equal (car sent) "\e\r")))))

;;; 19. Server Mode Default-Color Reverse Video (vim/less/htop statusline)
(ert-deftest vtermrs-ref-server-mode-default-reverse-video ()
  "Ref test: Server mode cell with reverse=t and default colors must set :inverse-video t."
  (let ((face (vtermrs--server-cell-to-face '((c . "X") (a . ((R . t)))))))
    (should (eq (plist-get face :inverse-video) t))))

;;; 20. Server Mode Yank Works Without Local `vtermrs--term'
(ert-deftest vtermrs-ref-server-mode-yank ()
  "Ref test: `vtermrs-yank' in server mode sends clipboard text via `vtermrs--server-send-input'."
  (let ((vtermrs--server-mode t)
        (vtermrs--term nil)
        (sent nil))
    (cl-letf (((symbol-function 'current-kill) (lambda (_n &optional _do-not-move) "pasted-text"))
              ((symbol-function 'vtermrs--server-send-input) (lambda (s) (push s sent))))
      (vtermrs-yank)
      (should (equal sent '("pasted-text"))))))

;;; 21. Mouse Click Falls Back to Emacs Focus/Selection When Mouse Tracking Is Off
(ert-deftest vtermrs-ref-mouse-down-fallback-when-disabled ()
  "Ref test: `vtermrs-mouse-down' falls back to `mouse-set-point' when mouse mode is off."
  (let ((vtermrs--term nil)
        (called nil))
    (cl-letf (((symbol-function 'vtermrs-mouse-enabled-p) (lambda () nil))
              ((symbol-function 'event-modifiers) (lambda (_e) '(click)))
              ((symbol-function 'mouse-set-point) (lambda (_e) (setq called 'set-point))))
      (vtermrs-mouse-down '(mouse-1 nil))
      (should (eq called 'set-point)))))

;;; 22. DEC Special Graphics (ESC ( 0 -> Box Drawing) Across ALL 4 Backends
(ert-deftest vtermrs-ref-dec-special-graphics-all-4-backends ()
  "Ref test: ESC ( 0 lqqqk ESC ( B renders ┌───┐ across all 4 backends including libvtermrs."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream b 4 20 (list "\033[H\033(0lqqqk\033(B")))
           (row0 (nth 0 (plist-get res :rows))))
      (should (equal row0 "┌───┐")))))

;;; 23. OSC 7 Directory Change: URL-Decoded UTF-8 & Trailing Slash
(ert-deftest vtermrs-ref-osc7-directory-url-decode-and-trailing-slash ()
  "Ref test: OSC 7 handler URL-decodes spaces/Korean and ensures trailing slash on `default-directory'."
  (let* ((base (make-temp-file "vtermrs-osc7-" t))
         (sub (expand-file-name "한글 폴더" base))
         (encoded (concat (directory-file-name base) "/%ED%95%9C%EA%B8%80%20%ED%8F%B4%EB%8D%94")))
    (unwind-protect
        (progn
          (make-directory sub t)
          (with-temp-buffer
            (vtermrs--handle-directory-changed encoded)
            (should (equal (file-truename default-directory)
                           (file-name-as-directory (file-truename sub))))
            (should (string-suffix-p "/" default-directory))))
      (delete-directory base t))))

;;; 24. OSC 52 Clipboard Safe in Non-GUI / TTY Emacs (-nw)
(ert-deftest vtermrs-ref-osc52-clipboard-safe-in-tty-emacs ()
  "Ref test: OSC 52 clipboard set must not error in TTY Emacs and must populate `kill-ring'."
  (let ((vtermrs-enable-osc52-clipboard t)
        (interprogram-cut-function nil)
        (kill-ring nil))
    (cl-letf (((symbol-function 'display-graphic-p) (lambda (&optional _d) nil))
              ((symbol-function 'gui-set-selection)
               (lambda (&rest _) (error "gui-set-selection must not be called in TTY"))))
      (vtermrs--handle-clipboard-set 'clipboard "한글 클립보드 OK")
      (should (equal (car kill-ring) "한글 클립보드 OK")))))

;;; 25. Copy Mode Freezes Redraws & Flushes Pending Output on Exit
(ert-deftest vtermrs-ref-copy-mode-freezes-and-resumes ()
  "Ref test: `vtermrs-copy-mode' pauses redraws while active and flushes on exit."
  (let ((vtermrs-backend 'ghostty))
    (with-temp-buffer
      (let ((term (vtermrs--new 6 40 50 nil nil nil nil nil))
            (vtermrs--term nil)
            (vtermrs--render-pending nil)
            (inhibit-read-only t))
        (setq vtermrs--term term)
        (vtermrs--write-input term "\033[HBEFORE-COPY")
        (vtermrs--redraw term)
        (should (string-match-p "BEFORE-COPY" (buffer-string)))
        ;; Enter copy mode -> new output must NOT overwrite frozen buffer
        (vtermrs-copy-mode 1)
        (should vtermrs-copy-mode)
        (vtermrs--write-input term "\033[HAFTER-COPY")
        (setq vtermrs--render-pending t)
        (vtermrs--do-render)
        (should (string-match-p "BEFORE-COPY" (buffer-string)))
        (should-not (string-match-p "AFTER-COPY" (buffer-string)))
        ;; Exit copy mode -> pending output flushes immediately
        (vtermrs-copy-mode -1)
        (should-not vtermrs-copy-mode)
        (should (string-match-p "AFTER-COPY" (buffer-string)))))))

;;; 26. Combining Marks / NFD Hangul + Emoji Face Span Alignment (NFC off-by-1 check)
(ert-deftest vtermrs-ref-combining-marks-and-emoji-face-alignment ()
  "Ref test: Face spans after NFD combining marks (e + U+0301 -> é) and emoji must not shift."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          ;; Initial render so 2nd write uses normal-screen text-property block renderer
          (vtermrs--write-input term "\033[Hinit\r\n")
          (vtermrs--redraw term)
          ;; e + combining acute (2 codepoints -> 1 NFC char é) followed immediately by RED
          (vtermrs--write-input term "\033[2;1He\u0301\033[38;2;255;0;0mRED\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "RED" nil t))
          ;; Check 'R' (first char of RED) AND 'D' (last char of RED) both have #FF0000
          (let ((f-r (vtermrs-ref--face-at (match-beginning 0)))
                (f-d (vtermrs-ref--face-at (1- (match-end 0)))))
            (should (equal (upcase (or (plist-get f-r :foreground) "")) "#FF0000"))
            (should (equal (upcase (or (plist-get f-d :foreground) "")) "#FF0000"))))))))

;;; 27. Tab Stops (\t) Across All 4 Backends
(ert-deftest vtermrs-ref-tabs-alignment ()
  "Ref test: Standard 8-column tab stops align identically across all 4 backends."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream b 4 40 (list "\033[1;1HA\tB\tC")))
           (row0 (nth 0 (plist-get res :rows))))
      (should (equal row0 "A       B       C")))))

;;; 28. All 5 Underline Styles (Single, Double, Curly, Dotted, Dashed) + Reset
(ert-deftest vtermrs-ref-all-5-underline-styles ()
  "Ref test: SGR 4:1..5 render line/double-line/wave/dots/dashes and 4:0 clears underline."
  (dolist (b '(ghostty wezterm alacritty))
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 60 50 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[Hinit\r\n")
          (vtermrs--redraw term)
          (vtermrs--write-input
           term
           "\033[2;1H\033[4:2mDBL\033[4:3mWAV\033[4:4mDOT\033[4:5mDSH\033[4:0mPLN")
          (vtermrs--redraw term)
          (dolist (pair '(("DBL" . double-line)
                          ("WAV" . wave)
                          ("DOT" . dots)
                          ("DSH" . dashes)))
            (goto-char (point-min))
            (should (search-forward (car pair) nil t))
            (let* ((f (vtermrs-ref--face-at (match-beginning 0)))
                   (ul (plist-get f :underline)))
              (should (eq (plist-get ul :style) (cdr pair)))))
          (goto-char (point-min))
          (should (search-forward "PLN" nil t))
          (should-not (plist-get (vtermrs-ref--face-at (match-beginning 0)) :underline)))))))

;;; 29. ITU T.416 Colon-Separated TrueColor (38:2::R:G:B & 48:2::R:G:B)
(ert-deftest vtermrs-ref-itu-colon-truecolor ()
  "Ref test: ITU T.416 colon-separated RGB fg/bg (used by Neovim/Vim/btop) renders exact hex."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[H\033[38:2::255:128:64m\033[48:2::16:32:48mITU\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "ITU" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (equal (upcase (plist-get f :foreground)) "#FF8040"))
            (should (equal (upcase (plist-get f :background)) "#102030"))))))))

;;; 30. Normal-Screen BCE Full-Width Background Preservation
(ert-deftest vtermrs-ref-normal-screen-bce-background ()
  "Ref test: Normal-screen BCE background fill via CSI K spans full width without being trimmed."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[Hinit\r\n")
          (vtermrs--redraw term)
          (vtermrs--write-input term "\033[2;1H\033[48;2;40;50;60mBAR\033[K\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (forward-line 1)
          (let* ((line (buffer-substring-no-properties (line-beginning-position) (line-end-position)))
                 (last-pos (1- (line-end-position)))
                 (f (vtermrs-ref--face-at last-pos)))
            (should (= (length line) 40))
            (should (equal (upcase (or (plist-get f :background) "")) "#28323C"))))))))

;;; 31. Partial Overwrite Clears Old Face Properties (No Stale Color Leak)
(ert-deftest vtermrs-ref-partial-overwrite-clears-stale-face ()
  "Ref test: Overwriting bold red text with plain text must clear all previous face properties."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[1;1H\033[1;31mDANGER\033[0m")
          (vtermrs--redraw term)
          (vtermrs--write-input term "\033[1;1HSAFE  ")
          (vtermrs--redraw term)
          (should (equal (vtermrs-ref--row-text 0) "SAFE"))
          (goto-char (point-min))
          (should (search-forward "SAFE" nil t))
          (should (null (vtermrs-ref--face-at (match-beginning 0)))))))))

;;; 32. Split CSI Sequence Across Two PTY Chunks
(ert-deftest vtermrs-ref-split-csi-across-chunks ()
  "Ref test: Colon-SGR CSI split mid-sequence across two write-input chunks still renders exact RGB."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          ;; Split \033[38:2::10:200:30m right in the middle of the parameters
          (vtermrs--write-input term "\033[H\033[38:2::10:")
          (vtermrs--write-input term "200:30mSPLIT\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "SPLIT" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (equal (upcase (or (plist-get f :foreground) "")) "#0AC81E"))))))))

;;; 33. Zstd Cold-Tier Scrollback (>1,300 lines) Full Restore After Alt-Screen Exit
(ert-deftest vtermrs-ref-zstd-cold-scrollback-alt-screen-restore ()
  "Ref test: Exiting alt-screen restores both zstd-compressed cold scrollback and hot lines."
  (let ((vtermrs-backend 'ghostty))
    (with-temp-buffer
      (let ((term (vtermrs--new 6 40 3000 nil nil nil nil nil))
            (inhibit-read-only t))
        ;; Push 1,400 lines so oldest lines spill into zstd cold blocks (>1024+256)
        (let ((bulk (mapconcat (lambda (i) (format "zstd-row-%04d" i))
                               (number-sequence 1 1400) "\r\n")))
          (vtermrs--write-input term bulk)
          (vtermrs--redraw term))
        ;; Enter alt-screen then exit alt-screen -> forces full scrollback restore from cold+hot
        (vtermrs--write-input term "\033[?1049h\033[HALT\033[?1049l")
        (vtermrs--redraw term)
        (let ((txt (buffer-string)))
          (should (string-match-p "zstd-row-0001" txt))
          (should (string-match-p "zstd-row-1400" txt))
          (should-not (string-match-p "^ALT$" txt)))))))

;;; 34. macOS NFD Hangul (6 Jamo -> 2 Syllables) + Following RGB Face Alignment
(ert-deftest vtermrs-ref-nfd-hangul-face-alignment ()
  "Ref test: NFD decomposed Hangul (한글 = 6 Jamo) followed by RGB text keeps exact face alignment."
  (dolist (b '(ghostty wezterm alacritty))
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[Hinit\r\n")
          (vtermrs--redraw term)
          ;; NFD "한글": U+1112 U+1161 U+11AB U+1100 U+1173 U+11AF
          (vtermrs--write-input
           term
           "\033[2;1H\u1112\u1161\u11ab\u1100\u1173\u11af\033[38;2;0;200;100mGREEN\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "GREEN" nil t))
          (let ((f-first (vtermrs-ref--face-at (match-beginning 0)))
                (f-last (vtermrs-ref--face-at (1- (match-end 0)))))
            (should (equal (upcase (or (plist-get f-first :foreground) "")) "#00C864"))
            (should (equal (upcase (or (plist-get f-last :foreground) "")) "#00C864"))))))))

;;; 35. Bright ANSI Colors (SGR 90-97 fg & 100-107 bg)
(ert-deftest vtermrs-ref-sgr-bright-colors-90-107 ()
  "Ref test: Bright ANSI fg (91) and bg (104) map to palette indices 9 and 12 across all 4 backends."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 50 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[H\033[91;104mBRIGHT\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "BRIGHT" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (equal (upcase (or (plist-get f :foreground) "")) "#D54E53"))
            (should (equal (upcase (or (plist-get f :background) "")) "#7AA6DA"))))))))

;;; 36. Wide CJK Character Wrapping at Last Column (10-col grid, 9 ASCII + wide '한' + 'Z')
(ert-deftest vtermrs-ref-wide-char-last-column-wrap ()
  "Ref test: Wide char at last column wraps cleanly to next row without dropping characters."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream b 4 10 (list "\033[1;1H123456789한Z")))
           (rows (plist-get res :rows)))
      (if (eq b 'wezterm)
          ;; Known upstream tattoy-wezterm-term behavior (performer.rs): places a
          ;; double-width glyph at col N-1 and sets wrap_next for the following glyph.
          ;; Verify zero characters are dropped.
          (progn
            (should (equal (nth 0 rows) "123456789한"))
            (should (equal (nth 1 rows) "Z")))
        (should (equal (nth 0 rows) "123456789"))
        (should (equal (nth 1 rows) "한Z"))))))

;;; 37. SU (CSI S) and SD (CSI T) Inside DECSTBM Scroll Region
(ert-deftest vtermrs-ref-su-sd-inside-decstbm ()
  "Ref test: CSI S (scroll up) and CSI T (scroll down) respect DECSTBM margins on all 4 backends."
  (let ((stream (list
                 "\033[1;1HHEAD\r\nR1\r\nR2\r\nR3\r\nR4\r\nFOOT"
                 "\033[2;5r"     ; Margins: rows 2..5 (0-based 1..4)
                 "\033[1S"       ; Scroll up 1 -> R2, R3, R4, ""
                 "\033[1T")))    ; Scroll down 1 -> "", R2, R3, R4
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 6 20 stream))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "HEAD"))
        (should (equal (nth 1 rows) ""))
        (should (equal (nth 2 rows) "R2"))
        (should (equal (nth 3 rows) "R3"))
        (should (equal (nth 4 rows) "R4"))
        (should (equal (nth 5 rows) "FOOT"))))))

;;; 38. EL (CSI 0/1/2 K) and ED (CSI 0/1 J) Erase Modes
(ert-deftest vtermrs-ref-el-and-ed-erase-modes ()
  "Ref test: EL 0/1/2 and ED 0/1 erase the exact expected regions across all 4 backends."
  (let ((stream (list
                 "\033[1;1HAAAAABBBBB\r\nCCCCCDDDDD\r\nEEEEEFFFFF\r\nGGGGGHHHHH"
                 "\033[1;6H\033[0K"    ; EL 0 -> "AAAAA"
                 "\033[2;5H\033[1K"    ; EL 1 -> "     DDDDD"
                 "\033[3;3H\033[2K"    ; EL 2 -> ""
                 "\033[4;6H\033[0J"))) ; ED 0 -> "GGGGG"
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 5 20 stream))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "AAAAA"))
        (should (equal (nth 1 rows) "     DDDDD"))
        (should (equal (nth 2 rows) ""))
        (should (equal (nth 3 rows) "GGGGG"))))))

;;; 39. REP (CSI n b — Repeat Preceding Graphic Char, used by ncurses/vim/htop with xterm-256color)
(ert-deftest vtermrs-ref-rep-csi-b ()
  "Ref test: REP (CSI 9 b after '-') produces 10 dashes across all 4 backends."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream b 4 30 (list "\033[1;1H-\033[9bX")))
           (row0 (nth 0 (plist-get res :rows))))
      (should (equal row0 "----------X")))))

;;; 40. Resize Inside Alt-Screen Then Exit Restores Scrollback Cleanly
(ert-deftest vtermrs-ref-resize-inside-alt-screen-and-exit ()
  "Ref test: Resizing while inside ?1049h alt-screen and then exiting ?1049l preserves scrollback."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 40 200 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           (mapconcat (lambda (i) (format "SB-%02d" i)) (number-sequence 1 15) "\r\n"))
          (vtermrs--redraw term)
          ;; Enter alt screen, resize to 8x50, draw, then exit alt screen
          (vtermrs--write-input term "\033[?1049h\033[HALT-RESIZED")
          (vtermrs--redraw term)
          (vtermrs--set-size term 8 50)
          (vtermrs--redraw term)
          (vtermrs--write-input term "\033[?1049l")
          (vtermrs--redraw term)
          (let ((txt (buffer-string)))
            (should (string-match-p "SB-01" txt))
            (should (string-match-p "SB-15" txt))
            (should-not (string-match-p "ALT-RESIZED" txt))))))))

;;; 41. DECOM (Origin Mode ?6h/?6l) with DECSTBM
(ert-deftest vtermrs-ref-decom-origin-mode ()
  "Ref test: CSI ?6h makes CUP 1;1H relative to DECSTBM top margin, ?6l restores absolute origin."
  (let ((stream (list
                 "\033[1;1HTOP\r\nR2\r\nR3\r\nR4\r\nR5\r\nBOT"
                 "\033[3;5r"        ; Margins rows 3..5 (0-based 2..4)
                 "\033[?6h"         ; Enable DECOM (origin mode)
                 "\033[1;1HORIG"    ; Must write at row 3 (0-based 2)
                 "\033[?6l"         ; Disable DECOM
                 "\033[1;1HABS")))  ; Must write at row 1 (0-based 0)
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 6 20 stream))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "ABS"))
        (should (equal (nth 1 rows) "R2"))
        (should (equal (nth 2 rows) "ORIG"))
        (should (equal (nth 5 rows) "BOT"))))))

;;; 42. Selective SGR Attribute Reset (22/23/24/27/29/39/49)
(ert-deftest vtermrs-ref-selective-sgr-reset ()
  "Ref test: SGR 22/23/24/27/29/39/49 clear only their specific attribute, preserving others."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 60 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           (concat
            "\033[H"
            "\033[1;3;4;7;9;38;2;255;0;0;48;2;0;0;255mALL"
            "\033[22mNOBOLD"
            "\033[23mNOITAL"
            "\033[24mNOUL"
            "\033[27mNOREV"
            "\033[29mNOSTR"
            "\033[39mDEFFG"
            "\033[49mDEFBG"
            "\033[0m"))
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "ALL" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (eq (plist-get f :weight) 'bold))
            (should (eq (plist-get f :slant) 'italic))
            (should (plist-get f :underline))
            (should (eq (plist-get f :strike-through) t))
            (should (eq (plist-get f :inverse-video) t))
            (should (equal (downcase (or (plist-get f :foreground) "")) "#ff0000"))
            (should (equal (downcase (or (plist-get f :background) "")) "#0000ff")))
          (should (search-forward "NOBOLD" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should-not (eq (plist-get f :weight) 'bold))
            (should (eq (plist-get f :slant) 'italic)))
          (should (search-forward "NOITAL" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should-not (eq (plist-get f :slant) 'italic))
            (should (plist-get f :underline)))
          (should (search-forward "NOUL" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should-not (plist-get f :underline))
            (should (eq (plist-get f :strike-through) t)))
          (should (search-forward "NOREV" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should-not (plist-get f :inverse-video))
            (should (equal (downcase (or (plist-get f :foreground) "")) "#ff0000"))
            (should (equal (downcase (or (plist-get f :background) "")) "#0000ff")))
          (should (search-forward "NOSTR" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should-not (eq (plist-get f :strike-through) t))
            (should (equal (downcase (or (plist-get f :foreground) "")) "#ff0000")))
          (should (search-forward "DEFFG" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should-not (equal (downcase (or (plist-get f :foreground) "")) "#ff0000"))
            (should (equal (downcase (or (plist-get f :background) "")) "#0000ff")))
          (should (search-forward "DEFBG" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should-not (equal (downcase (or (plist-get f :background) "")) "#0000ff"))))))))

;;; 43. Wide CJK Character Half-Overwrite (splitting a wide char cleanly clears its twin cell)
(ert-deftest vtermrs-ref-wide-char-half-overwrite ()
  "Ref test: Overwriting the first or second column of a CJK wide char clears its other half."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream
                 b 4 20
                 (list "\033[1;1H가나다"
                       "\033[1;2HX"      ; Overwrite 2nd half of '가' -> " X나다"
                       "\033[2;1H가나다"
                       "\033[2;1HY")))   ; Overwrite 1st half of '가' -> "Y 나다"
           (rows (plist-get res :rows)))
      (should (equal (nth 0 rows) " X나다"))
      (should (equal (nth 1 rows) "Y 나다")))))

;;; 44. ICH (CSI @) and DCH (CSI P) Line Editing
(ert-deftest vtermrs-ref-ich-dch-line-editing ()
  "Ref test: CSI P (DCH) and CSI @ (ICH) shift characters accurately on all 4 backends."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream
                 b 4 20
                 (list "\033[1;1HABCDEFGH"
                       "\033[1;3H\033[2P"     ; Delete C,D -> "ABEFGH"
                       "\033[1;3H\033[2@XY"))) ; Insert 2 blanks & write XY -> "ABXYEFGH"
           (row0 (nth 0 (plist-get res :rows))))
      (should (equal row0 "ABXYEFGH")))))

;;; 45. ECH (CSI X) Erase Characters In-Place with BCE
(ert-deftest vtermrs-ref-ech-with-bce ()
  "Ref test: CSI 3 X erases 3 chars in-place without shifting and applies current bg color."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 20 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[1;1HABCDEFGH\033[1;3H\033[48;2;10;20;30m\033[3X\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (let ((line (buffer-substring-no-properties (point-min) (line-end-position))))
            (should (equal (string-trim-right line) "AB   FGH")))
          ;; Column 2 (0-based, i.e., first erased space) must have BCE background #0a141e
          (let ((f (vtermrs-ref--face-at (+ (point-min) 2))))
            (should (equal (downcase (or (plist-get f :background) "")) "#0a141e"))))))))

;;; 46. IL (CSI L) and DL (CSI M) Inside DECSTBM Scroll Region
(ert-deftest vtermrs-ref-il-dl-inside-decstbm ()
  "Ref test: CSI L (insert line) and CSI M (delete line) stay strictly within DECSTBM margins."
  (let ((stream (list
                 "\033[1;1HHEAD\r\nL1\r\nL2\r\nL3\r\nL4\r\nFOOT"
                 "\033[2;5r"        ; Margins rows 2..5 (L1..L4)
                 "\033[3;1H\033[1L" ; Insert blank line at row 3 -> L1, "", L2, L3 (L4 pushed out)
                 "\033[2;1H\033[1M" ; Delete row 2 (L1) -> "", L2, L3, ""
                 )))
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 6 20 stream))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "HEAD"))
        (should (equal (nth 1 rows) ""))
        (should (equal (nth 2 rows) "L2"))
        (should (equal (nth 3 rows) "L3"))
        (should (equal (nth 4 rows) ""))
        (should (equal (nth 5 rows) "FOOT"))))))

;;; 47. Tab Stops with Colored Text (no literal \t expansion or face drift)
(ert-deftest vtermrs-ref-tab-stops-with-colors ()
  "Ref test: Tab aligns to column 8 as spaces and preserves RGB face colors across all 4 backends."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 30 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[1;1H\033[38;2;255;0;0mAB\t\033[38;2;0;255;0mCD\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (let ((line (buffer-substring-no-properties (point-min) (line-end-position))))
            (should-not (string-match-p "\t" line))
            (should (equal (string-trim-right line) "AB      CD")))
          (should (search-forward "CD" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (equal (downcase (or (plist-get f :foreground) "")) "#00ff00"))))))))

;;; 48. SGR 58/59 (Underline Color Set & Reset) on First-Frame Full Rebuild
(ert-deftest vtermrs-ref-sgr59-underline-color-reset ()
  "Ref test: SGR 4:3 + 58;2;255;0;0 renders curly underline (+ color) on full rebuild and 59 resets color."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term "\033[1;1H\033[4:3;58;2;255;0;0mRED\033[59mDEF\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "RED" nil t))
          (let* ((f (vtermrs-ref--face-at (match-beginning 0)))
                 (ul (plist-get f :underline)))
            (should (listp ul))
            (should (eq (plist-get ul :style) 'wave))
            ;; C libvterm ABI does not store underline_color, but must preserve :style wave
            ;; (and must not misparse the 0 in 58;2;255;0;0 as SGR 0 reset).
            (unless (eq b 'libvtermrs)
              (should (equal (downcase (or (plist-get ul :color) "")) "#ff0000"))))
          (should (search-forward "DEF" nil t))
          (let* ((f (vtermrs-ref--face-at (match-beginning 0)))
                 (ul (plist-get f :underline)))
            (should ul)
            (should-not (equal (downcase (or (and (listp ul) (plist-get ul :color)) ""))
                               "#ff0000"))))))))

;;; 49. 256-Color Cube & Grayscale Ramp Boundary Exact Hex Values
(ert-deftest vtermrs-ref-256color-cube-and-grayscale ()
  "Ref test: 256-color indices 16, 196, 231, 232, 255 map to exact xterm hex values."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           (concat "\033[H"
                   "\033[38;5;16mA"     ; #000000
                   "\033[38;5;196mB"    ; #ff0000
                   "\033[38;5;231mC"    ; #ffffff
                   "\033[38;5;232mD"    ; #080808
                   "\033[38;5;255mE"    ; #eeeeee
                   "\033[0m"))
          (vtermrs--redraw term)
          (goto-char (point-min))
          (dolist (pair '(("A" . "#000000")
                          ("B" . "#ff0000")
                          ("C" . "#ffffff")
                          ("D" . "#080808")
                          ("E" . "#eeeeee")))
            (should (search-forward (car pair) nil t))
            (let ((f (vtermrs-ref--face-at (match-beginning 0))))
              (should (equal (downcase (or (plist-get f :foreground) ""))
                             (cdr pair))))))))))

;;; 50. Emoji + Variation Selector (U+FE0F) Face Span Alignment
(ert-deftest vtermrs-ref-emoji-variation-selector-face-alignment ()
  "Ref test: Emoji and variation selector U+FE0F do not shift trailing RGB face spans."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           "\033[H\033[38;2;255;200;0m⚠️ \033[38;2;0;255;128mWARN\033[0m \033[38;2;100;150;255m🚀 OK\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "WARN" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (equal (downcase (or (plist-get f :foreground) "")) "#00ff80")))
          (should (search-forward "OK" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (equal (downcase (or (plist-get f :foreground) "")) "#6496ff"))))))))

;;; 51. Partial Damage Update With Active Scrollback Preserves Both Scrollback and Visible Rows
(ert-deftest vtermrs-ref-partial-damage-with-scrollback ()
  "Ref test: Partial row update after scrollback push keeps scrollback intact and updates exact row."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 40 200 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           (mapconcat (lambda (i) (format "ROW-%02d" i)) (number-sequence 1 20) "\r\n"))
          (vtermrs--redraw term)
          ;; Now update only visible row 3 (partial damage path, no scrollback change)
          (vtermrs--write-input term "\033[3;1H\033[2K\033[38;2;255;128;0mPATCHED-ROW3\033[0m")
          (vtermrs--redraw term)
          (let ((txt (buffer-string)))
            (should (string-match-p "ROW-01" txt))
            (should (string-match-p "ROW-14" txt))
            (should (string-match-p "PATCHED-ROW3" txt))
            (should (string-match-p "ROW-20" txt)))
          (goto-char (point-min))
          (should (search-forward "PATCHED-ROW3" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (equal (downcase (or (plist-get f :foreground) "")) "#ff8000"))))))))

;;; 52. RIS (ESC c — Full Terminal Reset) Clears Screen, Margins, and Attributes
(ert-deftest vtermrs-ref-ris-full-reset ()
  "Ref test: ESC c (RIS) resets screen content, scroll margins, and active SGR attributes."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 30 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           "\033[1;31;44mDIRTY\033[2;4r\033cCLEAN")
          (vtermrs--redraw term)
          (let ((txt (buffer-string)))
            (should-not (string-match-p "DIRTY" txt))
            (should (string-match-p "CLEAN" txt)))
          (goto-char (point-min))
          (should (search-forward "CLEAN" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should-not (eq (plist-get f :weight) 'bold))
            (should-not (equal (downcase (or (plist-get f :foreground) "")) "#ff0000"))))))))

;;; 53. SGR 7 (Reverse Video) With Default Foreground/Background
(ert-deftest vtermrs-ref-sgr7-reverse-default-colors ()
  "Ref test: SGR 7 with default fg/bg sets :inverse-video t on both full rebuild and partial redraw."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 100 nil nil nil nil nil))
              (inhibit-read-only t))
          ;; Full rebuild frame
          (vtermrs--write-input term "\033[1;1H\033[7mREV1\033[27mNORM1")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "REV1" nil t))
          (should (eq (plist-get (vtermrs-ref--face-at (match-beginning 0)) :inverse-video) t))
          (should (search-forward "NORM1" nil t))
          (should-not (plist-get (vtermrs-ref--face-at (match-beginning 0)) :inverse-video))
          ;; Partial damage frame
          (vtermrs--write-input term "\033[2;1H\033[7mREV2\033[27mNORM2")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "REV2" nil t))
          (should (eq (plist-get (vtermrs-ref--face-at (match-beginning 0)) :inverse-video) t))
          (should (search-forward "NORM2" nil t))
          (should-not (plist-get (vtermrs-ref--face-at (match-beginning 0)) :inverse-video)))))))

;;; 54. DECAWM (Auto-Wrap Mode Off ?7l / On ?7h)
(ert-deftest vtermrs-ref-decawm-no-wrap ()
  "Ref test: CSI ?7l clamps output at last column without wrapping; ?7h restores wrap."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream
                 b 4 10
                 (list "\033[?7l\033[1;1H123456789ABCDE"
                       "\033[?7h\033[3;1H1234567890XY")))
           (rows (plist-get res :rows)))
      (should (equal (nth 0 rows) "123456789E"))
      (should (equal (nth 1 rows) ""))
      (should (equal (nth 2 rows) "1234567890"))
      (should (equal (nth 3 rows) "XY")))))

;;; 55. IRM (Insert Mode CSI 4h / Replace Mode CSI 4l)
(ert-deftest vtermrs-ref-irm-insert-mode ()
  "Ref test: CSI 4h inserts characters shifting existing text right; CSI 4l restores replace."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream
                 b 4 20
                 (list "\033[1;1HABCDE"
                       "\033[1;2H\033[4hXY\033[4l"
                       "Z")))
           (row0 (nth 0 (plist-get res :rows))))
      (should (equal row0 "AXYZCDE")))))

;;; 56. DECSC/DECRC (ESC 7 / ESC 8) Saves & Restores Both Cursor Position AND SGR Attributes
(ert-deftest vtermrs-ref-decsc-decrc-cursor-and-sgr ()
  "Ref test: ESC 7 / ESC 8 restores both cursor coordinates and active SGR fg/bold attributes."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 40 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           (concat "\033[1;1H\033[1;38;2;255;0;0mAA"
                   "\0337"                   ; Save cursor (row 1, col 3) + bold red
                   "\033[3;5H\033[0mPLAIN"   ; Move to row 3 col 5, reset attrs
                   "\0338"                   ; Restore cursor (row 1, col 3) + bold red
                   "BB\033[0m"))
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (equal (string-trim-right (buffer-substring-no-properties
                                             (line-beginning-position) (line-end-position)))
                         "AABB"))
          (should (search-forward "BB" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should (eq (plist-get f :weight) 'bold))
            (should (equal (downcase (or (plist-get f :foreground) "")) "#ff0000"))))))))

;;; 57. RI (ESC M Reverse Index) at Top Margin of DECSTBM Scroll Region
(ert-deftest vtermrs-ref-ri-at-decstbm-top ()
  "Ref test: ESC M at top margin scrolls DECSTBM region down 1 without touching header/footer."
  (let ((stream (list
                 "\033[1;1HHEAD\r\nR1\r\nR2\r\nR3\r\nR4\r\nFOOT"
                 "\033[2;5r"
                 "\033[2;1H\033M"
                 "NEW")))
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 6 20 stream))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "HEAD"))
        (should (equal (nth 1 rows) "NEW"))
        (should (equal (nth 2 rows) "R1"))
        (should (equal (nth 3 rows) "R2"))
        (should (equal (nth 4 rows) "R3"))
        (should (equal (nth 5 rows) "FOOT"))))))

;;; 58. IND (ESC D) and NEL (ESC E) Inside DECSTBM Scroll Region
(ert-deftest vtermrs-ref-ind-nel-inside-decstbm ()
  "Ref test: ESC D (IND) preserves column and ESC E (NEL) resets to col 1, scrolling DECSTBM."
  (let ((stream (list
                 "\033[1;1HHEAD\r\nR1\r\nR2\r\nR3\r\nR4\r\nFOOT"
                 "\033[2;5r"
                 "\033[5;4H\033DX"    ; IND at bottom margin col 4 -> scrolls up, writes X at row 5 col 4
                 "\033EY")))        ; NEL at bottom margin -> scrolls up, writes Y at row 5 col 1
    (dolist (b vtermrs-ref--backends)
      (let* ((res (vtermrs-ref--render-stream b 6 20 stream))
             (rows (plist-get res :rows)))
        (should (equal (nth 0 rows) "HEAD"))
        (should (equal (nth 1 rows) "R3"))
        (should (equal (nth 2 rows) "R4"))
        (should (equal (nth 3 rows) "   X"))
        (should (equal (nth 4 rows) "Y"))
        (should (equal (nth 5 rows) "FOOT"))))))

;;; 59. CNL (CSI E), CPL (CSI F), CHA (CSI G), VPA (CSI d)
(ert-deftest vtermrs-ref-cnl-cpl-cha-vpa ()
  "Ref test: CSI E/F/G/d cursor positioning primitives match across all 4 backends."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream
                 b 5 20
                 (list "\033[1;5HA"
                       "\033[2EB"     ; Row 3 col 1 -> B
                       "\033[1FC"     ; Row 2 col 1 -> C
                       "\033[6GD"     ; Row 2 col 6 -> D
                       "\033[4dE")))  ; Row 4 col 7 (kept col after D) -> E
           (rows (plist-get res :rows)))
      (should (equal (nth 0 rows) "    A"))
      (should (equal (nth 1 rows) "C    D"))
      (should (equal (nth 2 rows) "B"))
      (should (equal (nth 3 rows) "      E")))))

;;; 60. CSI 3 J (Erase Scrollback) + CSI 2 J (Clear Screen)
(ert-deftest vtermrs-ref-csi-3j-erase-scrollback ()
  "Ref test: CSI 3 J + CSI 2 J clears both scrollback history and visible screen."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 40 200 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           (mapconcat (lambda (i) (format "OLD-SB-%02d" i)) (number-sequence 1 20) "\r\n"))
          (vtermrs--redraw term)
          (should (string-match-p "OLD-SB-01" (buffer-string)))
          (vtermrs--write-input term "\033[3J\033[2J\033[HFRESH")
          (vtermrs--redraw term)
          (let ((txt (buffer-string)))
            (should-not (string-match-p "OLD-SB-01" txt))
            (should (string-match-p "FRESH" txt))))))))

;;; 61. OSC 8 Hyperlink Does Not Leak Bytes or Shift Surrounding RGB Faces
(ert-deftest vtermrs-ref-osc8-hyperlink-clean-faces ()
  "Ref test: OSC 8 hyperlink sequences do not leak URL text or corrupt surrounding RGB faces."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 50 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           "\033[1;1H\033[38;2;255;0;0mPRE \033]8;;https://example.com\033\\LINK\033]8;;\033\\ \033[38;2;0;255;0mPOST\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (let ((line (string-trim-right (buffer-substring-no-properties
                                          (line-beginning-position) (line-end-position)))))
            (should (equal line "PRE LINK POST")))
          (should (search-forward "PRE" nil t))
          (should (equal (downcase (or (plist-get (vtermrs-ref--face-at (match-beginning 0)) :foreground) "")) "#ff0000"))
          (should (search-forward "POST" nil t))
          (should (equal (downcase (or (plist-get (vtermrs-ref--face-at (match-beginning 0)) :foreground) "")) "#00ff00")))))))

;;; 62. OSC 2 Window Title (UTF-8 Korean) Does Not Leak Into Screen Buffer
(ert-deftest vtermrs-ref-osc2-title-no-leak ()
  "Ref test: OSC 2 title with Korean UTF-8 does not leak characters into the rendered screen."
  (dolist (b vtermrs-ref--backends)
    (let* ((res (vtermrs-ref--render-stream
                 b 4 40
                 (list "\033[1;1H\033]2;터미널 타이틀\007VISIBLE")))
           (row0 (nth 0 (plist-get res :rows))))
      (should (equal row0 "VISIBLE")))))

;;; 63. DECSTR (CSI ! p — Soft Terminal Reset)
(ert-deftest vtermrs-ref-decstr-soft-reset ()
  "Ref test: CSI ! p resets SGR attributes and DECSTBM scroll margins cleanly."
  ;; Note: alacritty_terminal 0.25 does not implement DECSTR (CSI ! p).
  (dolist (b '(libvtermrs ghostty wezterm))
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 30 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           "\033[1;31m\033[2;4r\033[!p\033[1;1HSOFT")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "SOFT" nil t))
          (let ((f (vtermrs-ref--face-at (match-beginning 0))))
            (should-not (eq (plist-get f :weight) 'bold))
            (should-not (equal (downcase (or (plist-get f :foreground) "")) "#ff0000"))))))))

;;; 64. SGR 2 (Dim) -> SGR 1 (Bold) -> SGR 22 (Normal) Transitions
(ert-deftest vtermrs-ref-sgr-dim-bold-normal-transitions ()
  "Ref test: SGR 2 -> SGR 1 -> SGR 22 transitions work cleanly on full rebuild and partial redraw."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 40 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[1;1H\033[2mDIM\033[1mBLD\033[22mNRM\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "DIM" nil t))
          (should (eq (plist-get (vtermrs-ref--face-at (match-beginning 0)) :weight) 'light))
          (should (search-forward "BLD" nil t))
          (should (eq (plist-get (vtermrs-ref--face-at (match-beginning 0)) :weight) 'bold))
          (should (search-forward "NRM" nil t))
          (should-not (plist-get (vtermrs-ref--face-at (match-beginning 0)) :weight)))))))

;;; 65. Multi-Chunk Incremental Partial Damage Over Colored CJK Lines
(ert-deftest vtermrs-ref-multichunk-partial-damage-cjk ()
  "Ref test: Repeated incremental updates across colored CJK rows preserve exact text and RGB faces."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 6 40 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input
           term
           "\033[1;1H가나다\r\n라마바\r\n사아자\r\n차카타\r\n파하A\r\n끝")
          (vtermrs--redraw term)
          (vtermrs--write-input term "\033[2;1H\033[2K\033[38;2;255;0;0m수정2행\033[0m")
          (vtermrs--redraw term)
          (vtermrs--write-input term "\033[4;1H\033[2K\033[38;2;0;255;0m수정4행\033[0m")
          (vtermrs--redraw term)
          (vtermrs--write-input term "\033[6;1H\033[2K\033[38;2;0;128;255m수정6행\033[0m")
          (vtermrs--redraw term)
          (goto-char (point-min))
          (should (search-forward "가나다" nil t))
          (should (search-forward "수정2행" nil t))
          (should (equal (downcase (or (plist-get (vtermrs-ref--face-at (match-beginning 0)) :foreground) "")) "#ff0000"))
          (should (search-forward "사아자" nil t))
          (should (search-forward "수정4행" nil t))
          (should (equal (downcase (or (plist-get (vtermrs-ref--face-at (match-beginning 0)) :foreground) "")) "#00ff00"))
          (should (search-forward "파하A" nil t))
          (should (search-forward "수정6행" nil t))
          (should (equal (downcase (or (plist-get (vtermrs-ref--face-at (match-beginning 0)) :foreground) "")) "#0080ff")))))))

;;; 66. Emacs Point Cursor Placement After CJK Wide Characters
(ert-deftest vtermrs-ref-cursor-point-after-cjk ()
  "Ref test: After writing '가나A', Emacs point lands right after 'A' (char offset 3, not col 5)."
  (dolist (b vtermrs-ref--backends)
    (let ((vtermrs-backend b))
      (with-temp-buffer
        (let ((term (vtermrs--new 4 30 100 nil nil nil nil nil))
              (inhibit-read-only t))
          (vtermrs--write-input term "\033[1;1H가나A")
          (vtermrs--redraw term)
          ;; Buffer starts at point-min (1): '가' at 1, '나' at 2, 'A' at 3, cursor at 4.
          (should (= (point) (+ (point-min) 3)))
          (should (equal (char-before (point)) ?A)))))))

(provide 'vtermrs-render-ref-test)
;;; vtermrs-render-ref-test.el ends here
