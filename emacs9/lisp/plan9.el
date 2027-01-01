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

;; The size of the window is rio's business: without a menu bar there is more
;; room for text, not a smaller window.
(setq frame-inhibit-implied-resize t)

;; Programs only share local sockets with those that they have started, but
;; emacsclient may be started by anything.
(setq-default server-use-tcp t)

(defun plan9-open-tls-stream (name buffer host port)
  "Open a TLS connection with 9front's tlsclient(8).
NAME, BUFFER, HOST and PORT are as for `open-network-stream'.
Like all of 9front, this does not check whose certificate it is."
  (unless (string-match-p "\\`[[:alnum:].:_-]+\\'" host)
    (error "Not the name of a host: %s" host))
  (make-process :name name :buffer buffer :noquery t
                :connection-type 'pipe :coding 'binary
                :command (list "rc" "-c" "exec tlsclient -n $1 tcp!$1!$2 >[2]/dev/null"
                               host (format "%s" port))))

;; For a program without GnuTLS Emacs has this function, which wants
;; GnuTLS' own program.
(advice-add 'open-tls-stream :override #'plan9-open-tls-stream)

;; These are only https if there is GnuTLS.
(with-eval-after-load 'package
  (dolist (archive package-archives)
    (setcdr archive (replace-regexp-in-string "\\`http:" "https:" (cdr archive)))))

;; Ghostel, a terminal, has a native module, which is built in here.  Its file
;; only stands for it.  9front has no pseudo-terminals, on which ghostel runs
;; its programs: emacs-console does what they would.
(setq-default ghostel-module-directory "/sys/lib/emacs9/modules/"
              ghostel-use-native-pty nil)

(defun plan9-unquote (text)
  "The words in TEXT, which `shell-quote-argument' has made."
  (let (words)
    (with-temp-buffer
      (insert text)
      (goto-char (point-min))
      (while (progn (skip-chars-forward " ") (not (eobp)))
        (let ((word ""))
          (while (looking-at "\\\\\\(\\(?:.\\|\n\\)\\)\\|'\\([^']*\\)'\\|\\([^ '\\\\]+\\)")
            (setq word (concat word (or (match-string 1) (match-string 2) (match-string 3))))
            (goto-char (match-end 0)))
          (push word words)
          ;; An open quote, which does not happen
          (unless (looking-at " \\|\\'") (goto-char (point-max))))))
    (nreverse words)))

(defun plan9-terminal-command (command rows columns)
  "COMMAND for `make-process', to run on a terminal of ROWS and COLUMNS.
On Unix ghostel has a shell set the terminal up with stty, and then start
the program.  Nil if COMMAND is not like that."
  (when (and (equal (seq-take command 2) '("/bin/sh" "-c"))
             (string-match "\\`stty [^;]*; \\(?:printf '[^']*'; \\)?exec " (nth 2 command)))
    (append (list "/sys/lib/emacs9/bin/emacs-console"
                  (number-to-string rows) (number-to-string columns))
            (plan9-unquote (substring (nth 2 command) (match-end 0))))))

(defvar ghostel--term-rows)
(defvar ghostel--term-cols)

(defun plan9-make-process (f &rest args)
  "Call F, which is `make-process', with ARGS, but give ghostel a terminal."
  (let ((command (and (eq (plist-get args :connection-type) 'pty)
                      (not (plist-get args :file-handler))
                      (plan9-terminal-command (plist-get args :command)
                                              (or (bound-and-true-p ghostel--term-rows) 24)
                                              (or (bound-and-true-p ghostel--term-cols) 80)))))
    (if (not command)
        (apply f args)
      (let ((process (apply f (plist-put (plist-put (copy-sequence args) :command command)
                                         :connection-type 'pipe))))
        (process-put process 'plan9-terminal t)
        process))))

(defun plan9-set-process-window-size (f process height width)
  "Call F, or tell PROCESS of HEIGHT and WIDTH if it is an emacs-console."
  (if (not (and (processp process) (process-get process 'plan9-terminal)))
      (funcall f process height width)
    (when (process-live-p process)
      (process-send-string process (format "\e[8;%d;%dt" height width))
      t)))

(with-eval-after-load 'ghostel
  (advice-add 'make-process :around #'plan9-make-process)
  (advice-add 'set-process-window-size :around #'plan9-set-process-window-size))

(defun plan9-set-up ()
  "Find out what is only known when Emacs runs."
  (setq shell-file-name "/bin/rc"
        exec-path (append '("/bin" "/bin/ape") (list exec-directory)))
  (setenv "PAGER" "cat"))

(add-hook 'after-init-hook #'plan9-set-up -90)

(provide 'plan9)

;;; plan9.el ends here
