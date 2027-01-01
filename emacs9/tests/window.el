;;; window.el --- says what happens in a window  -*- lexical-binding:t -*-

;; Copyright (C) 2027 Artem Khramov
;; Part of emacs9, GNU Emacs for 9front.
;; SPDX-License-Identifier: GPL-3.0-or-later

;;; Commentary:

;; vm_test.py presses the keys and the buttons, and reads this on the serial line.

;;; Code:

(defun say (format &rest args)
  (write-region (concat (apply #'format format args) "\n") nil "/dev/eia0" t 'quiet))

(defmacro on (key &rest body)
  (declare (indent 1))
  `(global-set-key [,key] (lambda () (interactive) ,@body)))

(defun say-size ()
  (say "size %dx%d of %d focus %s" (frame-pixel-width) (frame-pixel-height) (length (frame-list))
       (frame-focus-state)))

(on f2 (say "line <%s>" (buffer-substring (line-beginning-position) (line-end-position))))
(on f3 (say-size))
(on f4 (say "snarf <%s>" (shell-command-to-string "cat /dev/snarf")))
(on f5 (say "dialog %s" (x-popup-dialog t '("Really?" ("Yes" . yes) ("No" . no)))))
(on f6 (write-region "resize -r 100 100 800 600" nil "/dev/wctl" nil 'quiet)
    (run-with-timer 1 nil #'say-size))
(on f7 (say "loop") (condition-case nil (while t) (quit (say "stopped"))))
(on f8 (shell-command "echo -n from rio >/dev/snarf") (yank) (say "yanked"))
(on f9 (say "place %d %d" (line-number-at-pos) (line-number-at-pos (window-start))))
(on f10 (menu-bar-mode -1) (tool-bar-mode -1)
    (run-with-timer 1 nil (lambda () (say "text from %d" (nth 1 (window-pixel-edges (frame-root-window)))))))
(add-hook 'show-paren-mode-hook (lambda () (say "parentheses %s" show-paren-mode)))
(say "ready %s" window-system)

;;; window.el ends here
