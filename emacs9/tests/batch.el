;;; batch.el --- what Emacs needs of 9front  -*- lexical-binding:t -*-

;; Copyright (C) 2027 Artem Khramov
;; Part of emacs9, GNU Emacs for 9front.
;; SPDX-License-Identifier: GPL-3.0-or-later

;;; Code:

(defmacro try (name form)
  "Print whether FORM, which is what NAME says, gives something."
  `(let ((got (condition-case e (cons ,form nil) (error (cons nil e)))))
     (message "%s %s: %S" (if (car got) "PASS" "FAIL") ,name (or (cdr got) (car got)))))

(defun wait-until (f)
  "Call F until it gives something, for at most ten seconds."
  (let (it)
    (with-timeout (10 nil)
      (while (not (setq it (funcall f))) (accept-process-output nil 0.05))
      it)))

(try "knows the system" (eq system-type 'plan9))
(try "shell" (equal (shell-command-to-string "echo hi") "hi\n"))
(try "program" (member "/sys" (process-lines "ls" "/")))
(try "exit status" (eql (call-process "rc" nil nil nil "-c" "exit no") 1))
(try "folder" (with-current-buffer (dired-noselect "/sys/lib/emacs9")
                (string-match "emacs.pdmp" (buffer-string))))
(try "file" (progn (write-region "håp ☃\n" nil "/tmp/x")
                   (with-temp-buffer (insert-file-contents "/tmp/x")
                                     (equal (buffer-string) "håp ☃\n"))))
;; In /tmp there would be no backup.
(try "save" (let ((file (expand-file-name "~/emacs9-test")))
              (write-region "old" nil file)
              (with-current-buffer (find-file-noselect file)
                (insert "new ")
                (save-buffer)
                (and (not (buffer-modified-p)) (file-exists-p (concat file "~"))))))
(try "talk to a program"
     (let* ((out "") ended
            (p (make-process :name "c" :command '("cat")
                             :filter (lambda (_ s) (setq out (concat out s)))
                             :sentinel (lambda (_ s) (setq ended s)))))
       (process-send-string p "round trip\n")
       (process-send-eof p)
       (wait-until (lambda () ended))
       (equal out "round trip\n")))
(try "stop a program"
     (let ((p (start-process "s" nil "sleep" "100")))
       (sleep-for 0.2)
       (delete-process p)
       (wait-until (lambda () (memq (process-status p) '(signal exit))))))
(try "timer" (let (x) (run-at-time 0.1 nil (lambda () (setq x t))) (wait-until (lambda () x))))
(try "user" (and (equal user-login-name (getenv "user")) (file-directory-p "~")))
(try "network"
     (let ((got ""))
       (make-network-process :name "s" :server t :host "127.0.0.1" :service 7777
                             :filter (lambda (p x) (process-send-string p (upcase x))))
       (process-send-string (make-network-process :name "c" :host "127.0.0.1" :service 7777
                                                  :filter (lambda (_ x) (setq got x)))
                            "abc")
       (wait-until (lambda () (equal got "ABC")))))
(try "compile Lisp" (progn (write-region "(defun foo (x) (* x 2))" nil "/tmp/f.el")
                           (byte-compile-file "/tmp/f.el")
                           (load "/tmp/f.elc")
                           (= (foo 21) 42)))
(try "M-x compile" (with-current-buffer (compile "echo x.c:3: bad")
                     (wait-until (lambda () (string-match "finished" (buffer-string))))))
(try "M-x grep" (with-current-buffer (grep "grep -n Code /sys/lib/emacs9/lisp/simple.el /dev/null")
                  (wait-until (lambda () (string-match "finished with" (buffer-string))))))
(try "M-x shell" (with-current-buffer (shell)
                   (process-send-string nil "echo from rc\n")
                   (wait-until (lambda () (string-match "^.*from rc" (buffer-string))))))
(try "manual" (progn (info "(emacs)Intro") (string-match "extensible" (buffer-string))))
(try "help" (string-match "simple.el" (save-window-excursion (describe-function 'kill-line)
                                                             (with-current-buffer "*Help*" (buffer-string)))))

;;; batch.el ends here
