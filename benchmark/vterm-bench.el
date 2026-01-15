;;; vterm-bench.el --- Benchmarks for vterm rendering strategies -*- lexical-binding: t -*-

(require 'ert)
(require 'cl-lib)

(defvar vterm-bench-dir (file-name-directory (or load-file-name buffer-file-name)))
(add-to-list 'load-path (expand-file-name ".." vterm-bench-dir))

(require 'vterm-module)

(unless (fboundp 'vterm--flush-output)
  (defun vterm--flush-output (_output) nil))
(unless (fboundp 'vterm--invalidate)
  (defun vterm--invalidate () nil))
(unless (fboundp 'vterm--get-color)
  (defun vterm--get-color (idx _args)
    (nth (mod idx 16)
         '("#000000" "#E00000" "#00E000" "#E0E000"
           "#0000E0" "#E000E0" "#00E0E0" "#E0E0E0"
           "#808080" "#FF0000" "#00FF00" "#FFFF00"
           "#0000FF" "#FF00FF" "#00FFFF" "#FFFFFF"))))

;;; ============================================================
;;; Benchmark Infrastructure
;;; ============================================================

(defvar vterm-bench-results nil
  "Alist of (test-name . ((metric . value) ...)).")

(defmacro vterm-bench-measure (name iterations &rest body)
  "Measure BODY execution over ITERATIONS, record under NAME.
Variable `it' is bound to current iteration index (0-based)."
  (declare (indent 2))
  `(let* ((gc-cons-threshold most-positive-fixnum)
          (start-time (float-time))
          (start-gc gcs-done)
          (start-gc-time gc-elapsed))
     (dotimes (it ,iterations)
       ,@body)
     (let* ((elapsed (- (float-time) start-time))
            (gc-count (- gcs-done start-gc))
            (gc-time (- gc-elapsed start-gc-time))
            (ops-per-sec (/ (float ,iterations) elapsed)))
       (push (list ,name
                   :iterations ,iterations
                   :total-time elapsed
                   :ops-per-sec ops-per-sec
                   :gc-count gc-count
                   :gc-time gc-time)
             vterm-bench-results)
       (list :elapsed elapsed :ops-per-sec ops-per-sec))))

(defun vterm-bench-report ()
  "Print benchmark results."
  (message "\n%s" (make-string 70 ?=))
  (message "VTERM BENCHMARK RESULTS")
  (message "%s" (make-string 70 ?=))
  (dolist (result (reverse vterm-bench-results))
    (let ((name (car result))
          (props (cdr result)))
      (message "\n[%s]" name)
      (message "  Iterations: %d" (plist-get props :iterations))
      (message "  Total time: %.4f sec" (plist-get props :total-time))
      (message "  Ops/sec:    %.0f" (plist-get props :ops-per-sec))
      (message "  GC count:   %d" (plist-get props :gc-count))
      (message "  GC time:    %.4f sec" (plist-get props :gc-time))))
  (message "\n%s" (make-string 70 ?=)))

;;; ============================================================
;;; Rendering Strategy Implementations (for comparison)
;;; ============================================================

(defun vterm-bench--render-overlay (buffer text face-plist start-col)
  "Render TEXT with FACE-PLIST using overlay at START-COL in BUFFER."
  (with-current-buffer buffer
    (goto-char (point-min))
    (forward-char start-col)
    (let ((start (point))
          (end (+ (point) (length text))))
      (delete-region start (min end (line-end-position)))
      (insert text)
      (let ((ov (make-overlay start (point))))
        (overlay-put ov 'face face-plist)
        ov))))

(defun vterm-bench--render-text-property (buffer text face-plist start-col)
  "Render TEXT with FACE-PLIST using text-property at START-COL in BUFFER."
  (with-current-buffer buffer
    (goto-char (point-min))
    (forward-char start-col)
    (let ((start (point))
          (end (+ (point) (length text))))
      (delete-region start (min end (line-end-position)))
      (insert (propertize text 'face face-plist)))))

(defun vterm-bench--render-full-screen-overlay (buffer rows cols cells)
  "Render full screen using overlays. CELLS is ((text . face) ...)."
  (with-current-buffer buffer
    (remove-overlays)
    (erase-buffer)
    (dotimes (row rows)
      (dotimes (col cols)
        (let* ((cell (nth (+ (* row cols) col) cells))
               (char (car cell))
               (face (cdr cell))
               (start (point)))
          (insert char)
          (when face
            (let ((ov (make-overlay start (point))))
              (overlay-put ov 'face face)))))
      (unless (= row (1- rows))
        (insert "\n")))))

(defun vterm-bench--render-full-screen-text-property (buffer rows cols cells)
  "Render full screen using text-properties. CELLS is ((text . face) ...)."
  (with-current-buffer buffer
    (erase-buffer)
    (let ((text (make-string (* rows (1+ cols)) ?\s))
          (pos 0))
      (dotimes (row rows)
        (dotimes (col cols)
          (let* ((cell (nth (+ (* row cols) col) cells))
                 (char (aref (car cell) 0)))
            (aset text pos char)
            (cl-incf pos)))
        (when (< row (1- rows))
          (aset text pos ?\n)
          (cl-incf pos)))
      (insert text)
      (setq pos 1)
      (dotimes (row rows)
        (dotimes (col cols)
          (let* ((cell (nth (+ (* row cols) col) cells))
                 (face (cdr cell)))
            (when face
              (put-text-property pos (1+ pos) 'face face))
            (cl-incf pos)))
        (cl-incf pos)))))

(defun vterm-bench--render-full-screen-text-property-batch (buffer rows cols cells)
  "Render full screen using batched text-properties (span-based)."
  (with-current-buffer buffer
    (erase-buffer)
    (let ((text-parts nil)
          (spans nil)
          (pos 1))
      (dotimes (row rows)
        (let ((line-start pos)
              (current-face nil)
              (span-start pos)
              (line-text ""))
          (dotimes (col cols)
            (let* ((cell (nth (+ (* row cols) col) cells))
                   (char (car cell))
                   (face (cdr cell)))
              (unless (equal face current-face)
                (when (and current-face (> pos span-start))
                  (push (list span-start pos current-face) spans))
                (setq current-face face
                      span-start pos))
              (setq line-text (concat line-text char))
              (cl-incf pos)))
          (when (and current-face (> pos span-start))
            (push (list span-start pos current-face) spans))
          (push line-text text-parts)
          (unless (= row (1- rows))
            (push "\n" text-parts)
            (cl-incf pos))))
      (insert (apply #'concat (nreverse text-parts)))
      (dolist (span (nreverse spans))
        (put-text-property (nth 0 span) (nth 1 span) 'face (nth 2 span))))))

;;; ============================================================
;;; Scenario: Progress Bar (single line updates)
;;; ============================================================

(ert-deftest vterm-bench-progress-bar-overlay ()
  "Benchmark: Progress bar updates using overlays."
  (let ((buf (generate-new-buffer " *bench-overlay*"))
        (iterations 1000))
    (unwind-protect
        (progn
          (with-current-buffer buf
            (insert (make-string 80 ?\s)))
          (let ((result (vterm-bench-measure "progress-bar-overlay" iterations
                          (let ((pct (mod it 100)))
                            (vterm-bench--render-overlay
                             buf
                             (format "[%s%s] %3d%%"
                                     (make-string pct ?#)
                                     (make-string (- 100 pct) ?-)
                                     pct)
                             '(:foreground "#00FF00")
                             0)))))
            (message "Progress bar (overlay) x%d: %.3f sec (%.0f ops/sec)"
                     iterations
                     (plist-get result :elapsed)
                     (plist-get result :ops-per-sec))
            (should (> (plist-get result :ops-per-sec) 100))))
      (kill-buffer buf))))

(ert-deftest vterm-bench-progress-bar-text-property ()
  "Benchmark: Progress bar updates using text-properties."
  (let ((buf (generate-new-buffer " *bench-text-prop*"))
        (iterations 1000))
    (unwind-protect
        (progn
          (with-current-buffer buf
            (insert (make-string 80 ?\s)))
          (let ((result (vterm-bench-measure "progress-bar-text-property" iterations
                          (let ((pct (mod it 100)))
                            (vterm-bench--render-text-property
                             buf
                             (format "[%s%s] %3d%%"
                                     (make-string pct ?#)
                                     (make-string (- 100 pct) ?-)
                                     pct)
                             '(:foreground "#00FF00")
                             0)))))
            (message "Progress bar (text-prop) x%d: %.3f sec (%.0f ops/sec)"
                     iterations
                     (plist-get result :elapsed)
                     (plist-get result :ops-per-sec))
            (should (> (plist-get result :ops-per-sec) 100))))
      (kill-buffer buf))))

;;; ============================================================
;;; Scenario: Alt Screen (full screen updates like ratatui/htop)
;;; ============================================================

(defun vterm-bench--generate-colored-screen (rows cols)
  "Generate test screen data with mixed colors."
  (let ((cells nil)
        (colors '(nil
                  (:foreground "#FF0000")
                  (:foreground "#00FF00")
                  (:foreground "#0000FF")
                  (:foreground "#FFFF00" :background "#000080"))))
    (dotimes (row rows)
      (dotimes (col cols)
        (push (cons (string (+ ?A (mod (+ row col) 26)))
                    (nth (mod (+ row col) (length colors)) colors))
              cells)))
    (nreverse cells)))

(ert-deftest vterm-bench-fullscreen-overlay ()
  "Benchmark: Full screen render using overlays (alt-screen scenario)."
  (let* ((buf (generate-new-buffer " *bench-fullscreen-ov*"))
         (rows 24)
         (cols 80)
         (cells (vterm-bench--generate-colored-screen rows cols))
         (iterations 50))
    (unwind-protect
        (let ((result (vterm-bench-measure "fullscreen-overlay" iterations
                        (vterm-bench--render-full-screen-overlay buf rows cols cells))))
          (message "Full screen overlay %dx%d x%d: %.3f sec (%.1f fps)"
                   rows cols iterations
                   (plist-get result :elapsed)
                   (plist-get result :ops-per-sec))
          (should (> (plist-get result :ops-per-sec) 1)))
      (kill-buffer buf))))

(ert-deftest vterm-bench-fullscreen-text-property ()
  "Benchmark: Full screen render using text-properties (alt-screen scenario)."
  (let* ((buf (generate-new-buffer " *bench-fullscreen-tp*"))
         (rows 24)
         (cols 80)
         (cells (vterm-bench--generate-colored-screen rows cols))
         (iterations 50))
    (unwind-protect
        (let ((result (vterm-bench-measure "fullscreen-text-property" iterations
                        (vterm-bench--render-full-screen-text-property buf rows cols cells))))
          (message "Full screen text-prop %dx%d x%d: %.3f sec (%.1f fps)"
                   rows cols iterations
                   (plist-get result :elapsed)
                   (plist-get result :ops-per-sec))
          (should (> (plist-get result :ops-per-sec) 1)))
      (kill-buffer buf))))

(ert-deftest vterm-bench-fullscreen-text-property-batch ()
  "Benchmark: Full screen render using batched text-properties."
  (let* ((buf (generate-new-buffer " *bench-fullscreen-batch*"))
         (rows 24)
         (cols 80)
         (cells (vterm-bench--generate-colored-screen rows cols))
         (iterations 50))
    (unwind-protect
        (let ((result (vterm-bench-measure "fullscreen-text-property-batch" iterations
                        (vterm-bench--render-full-screen-text-property-batch buf rows cols cells))))
          (message "Full screen text-prop-batch %dx%d x%d: %.3f sec (%.1f fps)"
                   rows cols iterations
                   (plist-get result :elapsed)
                   (plist-get result :ops-per-sec))
          (should (> (plist-get result :ops-per-sec) 1)))
      (kill-buffer buf))))

;;; ============================================================
;;; Scenario: Partial Update (damage-based rendering)
;;; ============================================================

(ert-deftest vterm-bench-partial-update-overlay ()
  "Benchmark: Partial screen update (10% of screen) using overlays."
  (let* ((buf (generate-new-buffer " *bench-partial-ov*"))
         (rows 24)
         (cols 80)
         (iterations 200))
    (unwind-protect
        (progn
          (with-current-buffer buf
            (dotimes (_ rows)
              (insert (make-string cols ?\s) "\n")))
          (let ((result (vterm-bench-measure "partial-update-overlay" iterations
                          (with-current-buffer buf
                            (let* ((start-row (mod it (- rows 3)))
                                   (ov-start (+ 1 (* start-row (1+ cols))))
                                   (ov-end (+ ov-start cols)))
                              (remove-overlays ov-start ov-end)
                              (let ((ov (make-overlay ov-start ov-end)))
                                (overlay-put ov 'face '(:background "#004000"))))))))
            (message "Partial update (overlay) x%d: %.3f sec (%.0f ops/sec)"
                     iterations
                     (plist-get result :elapsed)
                     (plist-get result :ops-per-sec))
            (should (> (plist-get result :ops-per-sec) 100))))
      (kill-buffer buf))))

(ert-deftest vterm-bench-partial-update-text-property ()
  "Benchmark: Partial screen update (10% of screen) using text-properties."
  (let* ((buf (generate-new-buffer " *bench-partial-tp*"))
         (rows 24)
         (cols 80)
         (iterations 200))
    (unwind-protect
        (progn
          (with-current-buffer buf
            (dotimes (_ rows)
              (insert (make-string cols ?\s) "\n")))
          (let ((result (vterm-bench-measure "partial-update-text-property" iterations
                          (with-current-buffer buf
                            (let* ((start-row (mod it (- rows 3)))
                                   (pos-start (+ 1 (* start-row (1+ cols))))
                                   (pos-end (+ pos-start cols)))
                              (put-text-property pos-start pos-end 'face '(:background "#004000")))))))
            (message "Partial update (text-prop) x%d: %.3f sec (%.0f ops/sec)"
                     iterations
                     (plist-get result :elapsed)
                     (plist-get result :ops-per-sec))
            (should (> (plist-get result :ops-per-sec) 100))))
      (kill-buffer buf))))

;;; ============================================================
;;; vtermrs Integration Benchmarks
;;; ============================================================

(ert-deftest vterm-bench-vtermrs-write-throughput ()
  "Benchmark: vtermrs write input throughput."
  (let ((term (vterm--new 24 80 1000 nil nil nil nil nil))
        (iterations 1000)
        (data "Hello World! This is a test string for throughput measurement.\n"))
    (unwind-protect
        (let ((result (vterm-bench-measure "vtermrs-write-throughput" iterations
                        (vterm--write-input term data))))
          (let ((bytes-per-sec (* (plist-get result :ops-per-sec) (length data))))
            (message "vtermrs write throughput: %.2f MB/sec"
                     (/ bytes-per-sec 1048576.0))
            (should (> bytes-per-sec 1000000))))
      (setq term nil))))

(ert-deftest vterm-bench-vtermrs-redraw ()
  "Benchmark: vtermrs redraw performance."
  (with-temp-buffer
    (let ((term (vterm--new 24 80 1000 nil nil nil nil nil))
          (iterations 100))
      (unwind-protect
          (progn
            (vterm--write-input term "\033[2J\033[H")
            (vterm--write-input term (make-string (* 24 80) ?X))
            (let ((result (vterm-bench-measure "vtermrs-redraw" iterations
                            (vterm--redraw term))))
              (message "vtermrs redraw x%d: %.3f sec (%.1f fps)"
                       iterations
                       (plist-get result :elapsed)
                       (plist-get result :ops-per-sec))
              (should (> (plist-get result :ops-per-sec) 10))))
        (setq term nil)))))

(ert-deftest vterm-bench-vtermrs-colored-output ()
  "Benchmark: vtermrs colored output processing."
  (with-temp-buffer
    (let ((term (vterm--new 24 80 1000 nil nil nil nil nil))
          (iterations 500)
          (colored-line "\033[31mRed\033[32mGreen\033[34mBlue\033[0m Normal\n"))
      (unwind-protect
          (let ((result (vterm-bench-measure "vtermrs-colored-output" iterations
                          (vterm--write-input term colored-line))))
            (message "vtermrs colored output x%d: %.3f sec (%.0f lines/sec)"
                     iterations
                     (plist-get result :elapsed)
                     (plist-get result :ops-per-sec))
            (should (> (plist-get result :ops-per-sec) 1000)))
        (setq term nil)))))

(ert-deftest vterm-bench-vtermrs-alt-screen-simulation ()
  "Benchmark: Simulate ratatui-like alt screen updates (uses text-property fast path)."
  (with-temp-buffer
    (let ((term (vterm--new 24 80 1000 nil nil nil nil nil))
          (iterations 50))
      (unwind-protect
          (progn
            (vterm--write-input term "\033[?1049h")
            (let ((result (vterm-bench-measure "vtermrs-alt-screen-sim" iterations
                            (vterm--write-input term "\033[2J\033[H")
                            (dotimes (row 24)
                              (vterm--write-input term
                                                  (format "\033[%d;1H\033[4%dm%s\033[0m"
                                                          (1+ row)
                                                          (mod row 8)
                                                          (make-string 80 (+ ?A (mod row 26))))))
                            (vterm--redraw term))))
              (message "vtermrs alt-screen (text-prop fast path) x%d: %.3f sec (%.1f fps)"
                       iterations
                       (plist-get result :elapsed)
                       (plist-get result :ops-per-sec))
              (should (> (plist-get result :ops-per-sec) 30)))
            (vterm--write-input term "\033[?1049l"))
        (setq term nil)))))

;;; ============================================================
;;; Frame Coalescing Tests
;;; ============================================================

(ert-deftest vterm-bench-frame-coalescing-effect ()
  "Benchmark: Measure effect of frame coalescing on rapid updates."
  (with-temp-buffer
    (let ((term (vterm--new 24 80 1000 nil nil nil nil nil))
          (iterations 100)
          (rapid-updates 10))
      (unwind-protect
          (progn
            (let* ((start-time (float-time))
                   (render-count 0))
              (dotimes (_ iterations)
                (dotimes (_ rapid-updates)
                  (vterm--write-input term "X"))
                (vterm--redraw term)
                (cl-incf render-count))
              (let* ((elapsed (- (float-time) start-time))
                     (updates-per-sec (/ (* iterations rapid-updates 1.0) elapsed))
                     (renders-per-sec (/ render-count elapsed)))
                (message "Frame coalescing test:")
                (message "  Total updates: %d (%d batches x %d)"
                         (* iterations rapid-updates) iterations rapid-updates)
                (message "  Actual renders: %d" render-count)
                (message "  Updates/sec: %.0f" updates-per-sec)
                (message "  Renders/sec: %.0f" renders-per-sec)
                (message "  Coalescing ratio: %.1fx"
                         (/ (* iterations rapid-updates 1.0) render-count))
                (should (> updates-per-sec 1000)))))
        (setq term nil)))))

;;; ============================================================
;;; Comparison Summary
;;; ============================================================

(ert-deftest vterm-bench-summary ()
  "Print benchmark comparison summary."
  :expected-result :passed
  (vterm-bench-report)
  (message "\n=== RENDERING STRATEGY RECOMMENDATIONS ===")
  (message "Progress bar (tqdm, npm): Use OVERLAY (partial updates)")
  (message "Alt screen (ratatui, htop): Use TEXT-PROPERTY (batch)")
  (message "Mixed content: Use HYBRID (overlay for cursor line, text-prop for rest)")
  (message "Rapid updates: Use FRAME COALESCING (60fps cap)")
  (should t))

(provide 'vterm-bench)
;;; vterm-bench.el ends here
