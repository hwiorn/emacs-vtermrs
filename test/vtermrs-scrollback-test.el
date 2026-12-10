;;; vtermrs-scrollback-test.el --- ERT regression tests for 4-backend scrollback & rendering -*- lexical-binding: t; -*-

(require 'ert)
(require 'cl-lib)
(require 'vtermrs)

(defconst vtermrs-test--all-backends '(libvtermrs wezterm ghostty alacritty)
  "All 4 VT backends tested for scrollback and rendering conformance in Emacs.")

(defun vtermrs-test--run-with-backend (backend fn)
  "Create a temporary vtermrs buffer with BACKEND and call FN with the term handle."
  (with-temp-buffer
    (let* ((vtermrs-backend backend)
           (term (vtermrs--new 10 40 1000 nil nil nil nil nil)))
      (funcall fn term))))

(ert-deftest vtermrs-scrollback-4backends-multiline-refresh ()
  "Multi-line scroll must render both scrollback lines and updated visible screen rows."
  (dolist (backend vtermrs-test--all-backends)
    (vtermrs-test--run-with-backend
     backend
     (lambda (term)
       (let ((lines (mapconcat (lambda (i) (format "SB-LINE-%03d\r\n" i))
                               (number-sequence 0 39)
                               "")))
         (vtermrs--write-input term (concat lines "VISIBLE-END\r\n"))
         (vtermrs--redraw-force term)
         (let ((txt (buffer-substring-no-properties (point-min) (point-max))))
           (should (string-match-p "SB-LINE-000" txt))
           (should (string-match-p "SB-LINE-039" txt))
           (should (string-match-p "VISIBLE-END" txt))
           (should (> (count-lines (point-min) (point-max)) 35))))))))

(ert-deftest vtermrs-scrollback-4backends-resize-grow-past-old-height ()
  "Growing terminal height after scrollback must render rows past the old height."
  (dolist (backend vtermrs-test--all-backends)
    (vtermrs-test--run-with-backend
     backend
     (lambda (term)
       (let ((lines (mapconcat (lambda (i) (format "PRE-%02d\r\n" i))
                               (number-sequence 0 24)
                               "")))
         (vtermrs--write-input term lines)
         (vtermrs--redraw-force term)
         ;; Grow from 10x40 to 25x80 and write on row 21 (past old height 10)
         (vtermrs--set-size term 25 80)
         (vtermrs--write-input term "\x1b[21;1HROW20_EMACS_OK\r\n")
         (vtermrs--redraw-force term)
         (let ((txt (buffer-substring-no-properties (point-min) (point-max))))
           (should (string-match-p "ROW20_EMACS_OK" txt))))))))

(ert-deftest vtermrs-scrollback-4backends-alt-screen-no-duplication ()
  "Alt-screen enter/exit must not duplicate primary scrollback lines in Emacs buffer."
  (dolist (backend vtermrs-test--all-backends)
    (vtermrs-test--run-with-backend
     backend
     (lambda (term)
       (let ((lines (mapconcat (lambda (i) (format "PRI-%02d\r\n" i))
                               (number-sequence 0 19)
                               "")))
         (vtermrs--write-input term lines)
         (vtermrs--redraw-force term)
         (let ((lines-before (count-lines (point-min) (point-max))))
           (vtermrs--write-input term "\x1b[?1049hALT-CONTENT\r\n\x1b[?1049l")
           (vtermrs--redraw-force term)
           (let ((lines-after (count-lines (point-min) (point-max))))
             (should (<= lines-after (+ lines-before 2))))))))))

(ert-deftest vtermrs-scrollback-4backends-korean-color-face-alignment ()
  "Colored Korean UTF-8 text must have Emacs face applied at exact character positions."
  (dolist (backend vtermrs-test--all-backends)
    (vtermrs-test--run-with-backend
     backend
     (lambda (term)
       (vtermrs--write-input term "한글앞 \x1b[32m초록색\x1b[0m 뒤\r\n")
       (vtermrs--redraw-force term)
       (goto-char (point-min))
       (should (search-forward "초록색" nil t))
       (let* ((start (match-beginning 0))
              (end (match-end 0))
              (ovs (overlays-at start))
              (tp (get-text-property start 'face)))
         (should (or tp (cl-some (lambda (o) (overlay-get o 'face)) ovs)))
         ;; Character after "초록색" (" 뒤") should NOT carry the green face
         (let ((after-ovs (overlays-at end))
               (after-tp (get-text-property end 'face)))
           (should-not (or after-tp (cl-some (lambda (o) (overlay-get o 'face)) after-ovs)))))))))

(provide 'vtermrs-scrollback-test)
;;; vtermrs-scrollback-test.el ends here
