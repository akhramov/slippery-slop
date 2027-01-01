;;; batch.el --- what Emacs needs of 9front  -*- lexical-binding:t -*-

;; Copyright (C) 2027 Artem Khramov
;; Part of emacs9, GNU Emacs for 9front.
;; SPDX-License-Identifier: GPL-3.0-or-later

;;; Code:

(defmacro try (name form)
  "Print whether FORM, which is what NAME says, gives something."
  `(let ((got (condition-case e (cons ,form nil) (error (cons nil e)))))
     (message "%s %s: %S" (if (car got) "PASS" "FAIL") ,name (or (cdr got) (car got)))))

(defmacro should-fail (form)
  "The error of FORM."
  `(condition-case e (progn ,form nil) (error e)))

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
;; The server says back what it gets.  Its key and certificate are made here.
(try "TLS"
     (let ((got ""))
       (shell-command (concat "cd /tmp; auth/rsagen -t 'service=tls owner=*' >key && "
                              "auth/rsa2x509 'C=NO CN=localhost' key | auth/pemencode CERTIFICATE >cert && "
                              "cat key >/mnt/factotum/ctl"))
       (start-process "tls" nil "aux/listen1" "-t" "tcp!*!4443" "/bin/tlssrv" "-c" "/tmp/cert" "/bin/cat")
       (sleep-for 1)
       (let ((c (open-network-stream "c" nil "127.0.0.1" 4443 :type 'tls)))
         (set-process-filter c (lambda (_ x) (setq got (concat got x))))
         (process-send-string c "secret\n")
         (wait-until (lambda () (equal got "secret\n"))))))
(try "https for packages" (progn (require 'package)
                                 (seq-every-p (lambda (a) (string-prefix-p "https:" (cdr a))) package-archives)))
;; /bin/git is a folder of programs.
(try "folder is no program" (and (file-directory-p "/bin/git")
                                 (not (executable-find "git"))
                                 (eq 'file-missing (car (should-fail (call-process "git"))))))
(try "threads" (equal 42 (thread-join (make-thread (lambda () 42)))))
(try "emacsclient"
     (progn (require 'server)
            (server-start)
            (let* ((out "") (p (make-process :name "e" :command '("/sys/lib/emacs9/bin/emacsclient" "-e" "(* 6 7)")
                                             :filter (lambda (_ x) (setq out (concat out x))))))
              (wait-until (lambda () (not (process-live-p p))))
              (string-match "^42$" out))))
(try "ghostel's module" (progn (module-load "/sys/lib/emacs9/modules/ghostel-module.so")
                               (string= (ghostel--module-version)
                                        (string-trim (with-temp-buffer
                                                       (insert-file-contents "/sys/lib/emacs9/modules/ghostel-module.version")
                                                       (buffer-string))))))
;; As ghostel starts a program.
(defun terminal (program)
  (plan9-make-process #'make-process :name "t" :buffer (generate-new-buffer "t") :connection-type 'pty
                      :command (list "/bin/sh" "-c" (concat "stty -echo 2>/dev/null; printf '\033[H'; exec " program))))
(try "terminal"
     (let ((p (terminal "rc -c echo\\ size\\ \\`\\{cat\\ /env/COLS\\}\\;read\\;exit\\ no")))
       (with-current-buffer (process-buffer p)
         (and (wait-until (lambda () (string-search "size 80\r\n" (buffer-string))))
              (progn (process-send-string p "tyx\d\r") t)
              (wait-until (lambda () (= (process-exit-status p) 1)))
              (string-search "ty\r\n" (buffer-string))))))
;; What ghostel quotes comes out as it was.
(try "words for a terminal"
     (let ((words '("rc" "-c" "a; b 'c' \"d\" \\\\ $x\ne" "" "å")))
       (equal words (plan9-unquote (mapconcat #'shell-quote-argument words " ")))))
(try "no such program"
     (let ((p (terminal "nothing-of-this-name")))
       ;; Emacs sees the end of the output before that of the program.
       (wait-until (lambda () (= (process-exit-status p) 127)))))
;; One that ends must not touch the next, which may get its place in the memory that they share.
(try "many terminals"
     (let ((wrong 0))
       (dotimes (_ 100)
         (let ((p (terminal "nothing-of-this-name")))
           (wait-until (lambda () (not (process-live-p p))))
           (unless (= (process-exit-status p) 127) (setq wrong (1+ wrong)))))
       (= wrong 0)))
(try "nothing is left of a terminal"
     (let ((p (terminal "sleep 4321"))
           (sleeps (lambda () (string-search "sleep 4321" (shell-command-to-string "ps -a")))))
       (and (wait-until sleeps)
            (progn (delete-process p) t)
            (wait-until (lambda () (not (funcall sleeps)))))))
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
