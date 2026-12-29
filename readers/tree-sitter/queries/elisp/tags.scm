; Emacs Lisp — defun · defsubst · defmacro 는 문법이 따로 읽고, 나머지는 목록이라 머리 낱말과 자리로 가른다.

; 꾸러미(feature)
((list . (symbol) @_h . (quote (symbol) @name)) @package (#eq? @_h "provide"))

; 정의
(function_definition name: (symbol) @name) @def.function
(macro_definition name: (symbol) @name) @def.macro
((list . (symbol) @_h . (symbol) @name) @def.function
  (#any-of? @_h "cl-defun" "cl-defsubst" "cl-defgeneric" "cl-defmethod" "define-inline" "iter-defun" "define-minor-mode" "define-derived-mode" "define-globalized-minor-mode" "define-global-minor-mode" "define-compilation-mode" "define-generic-mode" "transient-define-prefix" "transient-define-suffix" "transient-define-infix" "transient-define-argument" "easy-mmode-define-minor-mode"))
((list . (symbol) @_h . (symbol) @name) @def.macro (#eq? @_h "cl-defmacro"))
((list . (symbol) @_h . (quote (symbol) @name)) @def.function (#any-of? @_h "defalias" "define-obsolete-function-alias" "fset"))
((list . (symbol) @_h . (symbol) @name) @def.type (#any-of? @_h "cl-defstruct" "defclass"))
((list . (symbol) @_h . (list . (symbol) @name)) @def.type (#eq? @_h "cl-defstruct"))
; 변수 — defvar · defconst · defcustom · defvar-local (부를 수 없는 값). 값이 없는 `(defvar x)` 는 다른 파일 변수를 컴파일러에 알리는 선언이라 정의가 아니다 —
; 읽으면 같은 이름의 함수(`(defvar foo-mode)` 와 `(foo-mode 1)`)를 부르는 줄이 이 파일 안 정의에 막혀 다른 파일 함수로 못 간다
(special_form ["defvar" "defconst"] . (symbol) @name . (_)) @def.const @listed
((list . (symbol) @_h . (symbol) @name . (_)) @def.const @listed (#any-of? @_h "defcustom" "defvar-local" "defvar" "defconst"))
; cl-flet · cl-labels 의 지역 함수 이름 — 부를 수 없는 정의로 적어 이 파일의 같은 이름 부름이 다른 파일로 가지 않게
((list . (symbol) @_h . (list (list . (symbol) @name) @def.const))
  (#any-of? @_h "cl-flet" "cl-flet*" "cl-labels" "cl-macrolet"))

; 부름 — 맨 위
(source_file (list . (symbol) @name) @call)
; 함수 · 매크로 몸(매개변수 목록 뒤)
(function_definition parameters: (_) (list . (symbol) @name) @call)
(macro_definition parameters: (_) (list . (symbol) @name) @call)
; 특수 꼴 — 인자를 그대로 계산하는 것
(special_form ["and" "or" "if" "progn" "prog1" "prog2" "setq" "setq-default" "save-excursion" "save-restriction" "save-current-buffer" "unwind-protect" "while" "catch" "defvar" "defconst" "interactive"]
  (list . (symbol) @name) @call)
; let · let* — 몸과 묶는 값
(special_form ["let" "let*"] . (_) (list . (symbol) @name) @call)
(special_form ["let" "let*"] . (list (list . (symbol) . (list . (symbol) @name) @call)))
; lambda 몸
(special_form "lambda" . (_) (list . (symbol) @name) @call)
; cond 갈래의 시험과 몸
(special_form "cond" (list (list . (symbol) @name) @call))
; condition-case — 지키는 식과 손잡이 몸(손잡이 머리는 조건 이름)
(special_form "condition-case" . (_) . (list . (symbol) @name) @call)
(special_form "condition-case" . (_) . (_) (list (list . (symbol) @name) @call))
; 목록 안의 목록 — 묶기 · 갈래를 받는 머리는 뺀다
((list . (symbol) @_p (list . (symbol) @name) @call)
  (#not-any-of? @_p "dolist" "dotimes" "cl-dolist" "cl-dotimes" "when-let" "when-let*" "if-let" "if-let*" "and-let*" "pcase" "pcase-exhaustive" "pcase-let" "pcase-let*" "pcase-dolist" "pcase-lambda" "cl-letf" "cl-letf*" "cl-flet" "cl-flet*" "cl-labels" "cl-macrolet" "cl-symbol-macrolet" "seq-let" "cl-destructuring-bind" "cl-multiple-value-bind" "cl-multiple-value-setq" "named-let" "with-slots" "cl-do" "cl-do*" "cl-loop" "cl-case" "cl-ecase" "cl-typecase" "cl-etypecase" "cl-defun" "cl-defmacro" "cl-defsubst" "cl-defmethod" "cl-defgeneric" "cl-defstruct" "defclass" "define-inline" "iter-defun" "transient-define-prefix" "transient-define-suffix" "transient-define-infix" "transient-define-argument" "ert-deftest" "declare" "declare-function" "rx" "rx-to-string" "-let" "-let*" "-when-let" "-when-let*" "-if-let" "-if-let*" "-lambda"))
; 첫 자리가 묶기인 머리의 몸
((list . (symbol) @_p . (_) (list . (symbol) @name) @call)
  (#any-of? @_p "dolist" "dotimes" "cl-dolist" "cl-dotimes" "when-let" "when-let*" "if-let" "if-let*" "and-let*" "pcase-let" "pcase-let*" "pcase-dolist" "cl-letf" "cl-letf*" "cl-flet" "cl-flet*" "cl-labels" "cl-macrolet" "cl-symbol-macrolet" "seq-let" "cl-destructuring-bind" "cl-multiple-value-bind" "cl-multiple-value-setq" "with-slots" "-let" "-let*" "-when-let" "-when-let*" "-if-let" "-if-let*" "-lambda" "pcase-lambda"))
; (dolist (x (f)) …) 의 값 식
((list . (symbol) @_p . (list . (symbol) . (list . (symbol) @name) @call))
  (#any-of? @_p "dolist" "dotimes" "cl-dolist" "cl-dotimes"))
; (when-let ((x (f))) …) 의 값 식
((list . (symbol) @_p . (list (list . (_) . (list . (symbol) @name) @call)))
  (#any-of? @_p "when-let" "when-let*" "if-let" "if-let*" "and-let*" "pcase-let" "pcase-let*" "cl-letf" "cl-letf*" "-let" "-let*" "-when-let" "-when-let*" "-if-let" "-if-let*"))
; (cl-flet ((f (x) 몸)) …) 의 지역 함수 몸
((list . (symbol) @_p . (list (list . (_) . (_) (list . (symbol) @name) @call)))
  (#any-of? @_p "cl-flet" "cl-flet*" "cl-labels" "cl-macrolet"))
; 이름 · 매개변수 목록 뒤의 몸
((list . (symbol) @_p . (_) . (_) (list . (symbol) @name) @call)
  (#any-of? @_p "cl-defun" "cl-defmacro" "cl-defsubst" "cl-defmethod" "cl-defgeneric" "define-inline" "iter-defun" "transient-define-prefix" "transient-define-suffix" "transient-define-infix" "transient-define-argument" "ert-deftest" "named-let"))
; pcase · case — 보는 식과 갈래 몸(갈래 머리는 꼴)
((list . (symbol) @_p . (list . (symbol) @name) @call)
  (#any-of? @_p "pcase" "pcase-exhaustive" "cl-case" "cl-ecase" "cl-typecase" "cl-etypecase"))
((list . (symbol) @_p . (_) (list . (_) (list . (symbol) @name) @call))
  (#any-of? @_p "pcase" "pcase-exhaustive" "cl-case" "cl-ecase" "cl-typecase" "cl-etypecase"))
; cl-loop — 낱말 바로 뒤의 식(for · as · with 뒤는 풀어 담는 꼴이라 뺀다)
((list . (symbol) @_p (symbol) @_k . (list . (symbol) @name) @call)
  (#eq? @_p "cl-loop") (#not-any-of? @_k "for" "as" "with" "and"))
; 틀(backquote) · 쉼표로 푸는 식 — 매크로가 펼치는 부름
; 틀 머리는 안에 , 로 끼운 것이 있을 때만(버전 표 `(x . "1.0") 같은 글자 자료 · pcase 꼴은 뺀다)
(function_definition (quote "`" (list . (symbol) @name [(unquote) (unquote_splice) (list (unquote)) (list (unquote_splice))]) @call))
(macro_definition (quote "`" (list . (symbol) @name [(unquote) (unquote_splice) (list (unquote)) (list (unquote_splice))]) @call))
((list . (symbol) @_p (quote "`" (list . (symbol) @name [(unquote) (unquote_splice) (list (unquote)) (list (unquote_splice))]) @call))
  (#not-any-of? @_p "pcase" "pcase-exhaustive" "pcase-let" "pcase-let*"))
(special_form (quote "`" (list . (symbol) @name [(unquote) (unquote_splice) (list (unquote)) (list (unquote_splice))]) @call))
(unquote (list . (symbol) @name) @call)
(unquote_splice (list . (symbol) @name) @call)
; 함수를 값으로 — #'f · (funcall 'f …)
(function_quote (symbol) @name) @call
((list . (symbol) @_f . (quote "'" (symbol) @name) @call)
  (#any-of? @_f "funcall" "apply" "mapcar" "mapc" "mapconcat" "advice-add" "run-with-timer" "run-with-idle-timer"))

; 가져오기
((list . (symbol) @_h . (quote (symbol) @module)) @import (#eq? @_h "require"))
((list . (symbol) @_h . (symbol) @module) @import (#eq? @_h "use-package"))
((list . (symbol) @_h . (string) @path) @import @open (#any-of? @_h "load" "load-file"))
((list . (symbol) @_h . (quote (symbol) @item) . (string) @path) @import (#eq? @_h "autoload"))
((list . (symbol) @_h . (symbol) @item . (string) @path) @import (#eq? @_h "declare-function"))
