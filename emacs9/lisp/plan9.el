;;; plan9.el --- defaults for 9front  -*- lexical-binding:t -*-

;; Copyright (C) 2027 Artem Khramov
;; Part of emacs9, GNU Emacs for 9front.  It is not part of GNU Emacs.

;; This program is free software: you can redistribute it and/or modify
;; it under the terms of the GNU General Public License as published by
;; the Free Software Foundation, either version 3 of the License, or
;; (at your option) any later version.

;; This program is distributed in the hope that it will be useful,
;; but WITHOUT ANY WARRANTY; without even the implied warranty of
;; MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
;; GNU General Public License for more details.

;; You should have received a copy of the GNU General Public License
;; along with this program.  If not, see <https://www.gnu.org/licenses/>.

;;; Commentary:

;; Loaded before Emacs is dumped, for what Plan 9 does in another way.

;;; Code:

(require 'ls-lisp)

;; Plan 9's ls has other options and another format.
(setq ls-lisp-use-insert-directory-program nil
      ls-lisp-verbosity nil)

;; There are neither links nor owners by number, and rename is done by copying
;; where it has to be.
(setq backup-by-copying-when-linked nil
      create-lockfiles nil
      delete-by-moving-to-trash nil)

;; There are no pseudo-terminals.
(setq process-connection-type nil)

(setq-default shell-file-name "/bin/rc"
              shell-command-switch "-c"
              explicit-shell-file-name "/bin/rc")
(defvar explicit-rc-args '("-i"))

;; 9front's grep has -n, and there is no find but this.
(setq-default grep-command "grep -n "
              grep-use-null-device nil
              diff-command "/bin/ape/diff"
              find-program "walk")

;; The window is drawn without the help of a toolkit, so Emacs shows its own
;; tooltips, and asks for files and fonts in the minibuffer.
(setq use-system-tooltips nil
      use-file-dialog nil)
(fmakunbound 'x-select-font)

(defun plan9-set-up ()
  "Find out what is only known when Emacs runs."
  (setq shell-file-name "/bin/rc"
        exec-path (append '("/bin" "/bin/ape") (list exec-directory)))
  (setenv "PAGER" "cat"))

(add-hook 'after-init-hook #'plan9-set-up -90)

(provide 'plan9)

;;; plan9.el ends here
