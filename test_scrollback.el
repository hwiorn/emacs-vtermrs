;;; test_scrollback.el --- Test scrollback synchronization

(add-to-list 'load-path (file-name-directory load-file-name))
(require 'vtermrs)

(defun test-scrollback-overflow ()
  "Test scrollback with buffer overflow."
  (interactive)
  (let ((buf (get-buffer-create "*vtermrs-test*")))
    (with-current-buffer buf
      (vtermrs-mode)
      (sit-for 1)  ; Wait for shell to start
      
      ;; Generate output that overflows the screen
      (message "Generating 50 lines of output...")
      (process-send-string vtermrs--process "for i in {1..50}; do echo \"Line $i: $(date)\"; done\n")
      (sit-for 2)  ; Wait for output
      
      ;; Check scrollback state
      (message "Buffer has %d lines" (count-lines (point-min) (point-max)))
      (message "Point at %d, point-max at %d" (point) (point-max))
      
      ;; Scroll up
      (message "Scrolling up...")
      (goto-char (point-min))
      (sit-for 1)
      
      ;; Scroll down
      (message "Scrolling down...")
      (goto-char (point-max))
      (sit-for 1)
      
      (message "Test complete. Check for desync messages in stderr."))
    (switch-to-buffer buf)))

(defun test-scrollback-ls ()
  "Test scrollback with ls -lah."
  (interactive)
  (let ((buf (get-buffer-create "*vtermrs-test-ls*")))
    (with-current-buffer buf
      (vtermrs-mode)
      (sit-for 1)
      
      (message "Running ls -lah in /usr/bin...")
      (process-send-string vtermrs--process "cd /usr/bin && ls -lah\n")
      (sit-for 2)
      
      (message "Buffer has %d lines" (count-lines (point-min) (point-max)))
      
      ;; Scroll up to see scrollback
      (message "Scrolling up...")
      (goto-char (point-min))
      (forward-line 5)
      (sit-for 1)
      
      ;; Scroll down
      (message "Scrolling down...")
      (goto-char (point-max))
      (sit-for 1)
      
      (message "Test complete. Buffer should be stable."))
    (switch-to-buffer buf)))

(message "Test functions loaded:")
(message "  M-x test-scrollback-overflow")
(message "  M-x test-scrollback-ls")
(message "Watch stderr for [vtermrs] Scrollback desync messages")
