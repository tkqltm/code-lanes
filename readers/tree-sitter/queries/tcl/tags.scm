; Tcl — proc · namespace eval · TclOO 클래스 정의, 명령 부름, source · package require 가져오기.
; 이름 거르개: 글자 · _ 로 시작하고 :: 로만 나눈 이름(앞 :: 는 절대 이름). .top.f 같은 창 경로 · %W · $x · 못 읽은 자리의 부스러기는 뺀다.
; 이름 자리가 이어 붙인 낱말(proc interp$n · [namespace current]::f)이면 첫 · 끝 조각만 잡히지 않게 앞뒤 닻(.)을 단다.

; 정의
(procedure . name: (simple_word) @name . arguments: (_)
  (#match? @name "^(::)?[A-Za-z_][A-Za-z0-9_]*(::[A-Za-z_][A-Za-z0-9_]*)*(::)?$")) @def.function
; namespace eval ns { … } — 안의 proc · 부름이 ns 아래에 든다. 파일 맨 위 · 다른 namespace eval 몸 · if 몸의 것은 모듈 정의다
; (ns::f 부름을 아는 이름으로 찾고, package require ns 의 과녁이 된다)
([
   (source_file (namespace (word_list . (simple_word) @_e . (simple_word) @name . (braced_word) .)) @def.module)
   (namespace (word_list (braced_word (namespace (word_list . (simple_word) @_e . (simple_word) @name . (braced_word) .)) @def.module) .))
   (if consequence: (braced_word (namespace (word_list . (simple_word) @_e . (simple_word) @name . (braced_word) .)) @def.module))
   (else consequence: (braced_word (namespace (word_list . (simple_word) @_e . (simple_word) @name . (braced_word) .)) @def.module))
 ]
  (#eq? @_e "eval")
  (#match? @name "^(::)?[A-Za-z_][A-Za-z0-9_]*(::[A-Za-z_][A-Za-z0-9_]*)*$"))
; proc 몸 · 시험 몸 · 다른 해석기(i eval { … }) 안의 것은 담는 곳만 — 시험이 만든 이름공간이 꾸러미 과녁이 되지 않게
([
   (procedure body: (braced_word (namespace (word_list . (simple_word) @_e . (simple_word) @name . (braced_word) .)) @scope))
   (command arguments: (word_list (braced_word (namespace (word_list . (simple_word) @_e . (simple_word) @name . (braced_word) .)) @scope)))
   (command_substitution (namespace (word_list . (simple_word) @_e . (simple_word) @name . (braced_word) .)) @scope)
 ]
  (#eq? @_e "eval")
  (#match? @name "^(::)?[A-Za-z_][A-Za-z0-9_]*(::[A-Za-z_][A-Za-z0-9_]*)*$"))
; TclOO — oo::class create C ?{ superclass B; method m {…} {…} }?
(command . name: (simple_word) @_c . arguments: (word_list . (simple_word) @_k . (simple_word) @name)
  (#any-of? @_c "oo::class" "::oo::class") (#eq? @_k "create")
  (#match? @name "^(::)?[A-Za-z_][A-Za-z0-9_]*(::[A-Za-z_][A-Za-z0-9_]*)*$")) @def.class
(command . name: (simple_word) @_c . arguments: (word_list . (simple_word) @_k . (simple_word) @name .
    (braced_word (command . name: (simple_word) @_s . arguments: (word_list (simple_word) @base))))
  (#any-of? @_c "oo::class" "::oo::class") (#eq? @_k "create") (#eq? @_s "superclass")
  (#match? @name "^(::)?[A-Za-z_][A-Za-z0-9_]*(::[A-Za-z_][A-Za-z0-9_]*)*$")) @def.class
; oo::define C { method … } — 안의 method 가 C 아래에 든다
(command . name: (simple_word) @_c . arguments: (word_list . (simple_word) @name . (braced_word) .)
  (#any-of? @_c "oo::define" "::oo::define")) @scope
; oo::define C method m {…} {…}
(command . name: (simple_word) @_c . arguments: (word_list . (simple_word) @owner . (simple_word) @_m . (simple_word) @name . (_) . (braced_word) .)
  (#any-of? @_c "oo::define" "::oo::define") (#eq? @_m "method")
  (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$")) @def.method
; 클래스 몸 안 method m {…} {…}
(command . name: (simple_word) @_m . arguments: (word_list . (simple_word) @name . (_) . (braced_word) .)
  (#eq? @_m "method")
  (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$")) @def.method

; 부름 — 스크립트로 도는 자리의 명령만 잡는다. Tcl 은 { } 가 글(목록)이기도 해서 문법이 모든 { } 안을 명령으로 읽는다:
;  test 조건 {cookiejar} · glob -types {r f} · -result {…} 의 첫 낱말이 부름이 되지 않게, 아래 자리의 { } 만 스크립트로 본다.
;  내장 명령(Tcl · TclOO · Tk 의 C 명령)은 같은 이름 proc 이 있어도(시험이 덮어쓴 것) 잇지 않는다.
;  my m 은 자기 객체 메서드(self 부름), C new 는 만들기. 갈래마다 다른 조건 이름표(@_ns · @_any …)는 그 갈래에서만 잡혀 다른 갈래에는 걸리지 않는다.
(
  [
   ; 파일 맨 위
   (source_file [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new])
   ; [ … ] 안 — 부모 종류(문법 node-types.json 에서 [ … ] 를 품을 수 있는 것)마다 적는다. 따옴표 글(quoted_word) · 못 읽은 자리(ERROR)
   ;  바로 밑의 [ … ] 는 그 글에 [ 가 든 주석 줄(줄 처음 · ; 뒤의 #)이 있으면 잡지 않는다: 따옴표 안 ] ("<%\[^>]>") 를 문법이 못 읽으면
   ;  뒤의 따옴표 짝이 어긋나, 주석 줄이 가짜 따옴표 글 · ERROR 안에 들어가 그 [ns::f] 가 부름이 된다(tcl tests/http.test:665).
   ;  그 가짜 글 안의 진짜 부름도 함께 빠진다.
   (array_index (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (binop_expr (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (braced_word_simple (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (catch (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (command (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (else (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (elseif (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (expr (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (finally (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (foreach (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (global (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (if (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (procedure (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (regexp (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (set (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (ternary_expr (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (try (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (unary_expr (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (while (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (word_list (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (quoted_word (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new])) @_qw
   (ERROR (command_substitution [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new])) @_err
   ; proc 몸
   (procedure body: (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   ; namespace eval · code · inscope 몸(끝 { })
   (namespace (word_list . (simple_word) @_ns (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]) .))
   ; if · elseif · else 몸
   (if consequence: (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (elseif consequence: (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (else consequence: (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   ; while · foreach 몸(끝 { })
   (while (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]) .)
   (foreach (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]) .)
   ; try · on error · finally 몸, catch 첫 { }
   (try (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (finally (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   (catch . (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   ; after · uplevel · eval · time · timerate · for 의 모든 { }
   (command . name: (simple_word) @_any arguments: (word_list (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new])))
   ; method · constructor · destructor · lmap · bind 의 끝 { }
   (command . name: (simple_word) @_last arguments: (word_list (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]) .))
   ; dict for · map · with · update 의 끝 { }
   (command . name: (simple_word) @_dict arguments: (word_list . (simple_word) @_dsub (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]) .))
   ; -body · -setup · -cleanup · -command · -…command 뒤 { }
   (word_list (simple_word) @_opt . (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]))
   ; switch … { 무늬 { 몸 } … } 의 몸
   (command . name: (simple_word) @_sw arguments: (word_list (braced_word (command arguments: (word_list (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new])))) .))
   ; test 이름 설명 { 몸 } 결과 — 셋째가 조건 목록 꼴({unix !knownBug}: 한 줄의 이름 · ! && || 만)이면 몸이 아니다
   (command . name: (simple_word) @_t4 arguments: (word_list . (simple_word) . [(braced_word) (quoted_word)] . (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]) @_b3))
   ; test 이름 설명 조건 { 몸 } 결과
   (command . name: (simple_word) @_t5 arguments: (word_list . (simple_word) . [(braced_word) (quoted_word)] . (braced_word) . (braced_word [(command . name: (simple_word) @name . arguments: (word_list)) @call
        (command . name: (simple_word) @name .) @call
        (command . name: (simple_word) @recv . arguments: (word_list . (simple_word) @name)) @call
        (command . name: (simple_word) @name . arguments: (word_list . (simple_word) @_new)) @new]) . (_) .))
  ]
  (#match? @name "^(::)?[A-Za-z_][A-Za-z0-9_]*(::[A-Za-z_][A-Za-z0-9_]*)*(::)?$")
  (#not-any-of? @name
    "after" "append" "apply" "array" "binary" "break" "catch" "cd" "chan" "clock" "close" "concat"
    "const" "continue" "coroutine" "dict" "encoding" "eof" "error" "eval" "exec" "exit" "expr" "fblocked"
    "fconfigure" "fcopy" "file" "fileevent" "flush" "for" "foreach" "format" "gets" "glob" "global" "if"
    "incr" "info" "interp" "join" "lappend" "lassign" "ledit" "lindex" "linsert" "list" "llength" "lmap"
    "load" "lpop" "lrange" "lremove" "lrepeat" "lreplace" "lreverse" "lsearch" "lseq" "lset" "lsort" "namespace"
    "open" "package" "pid" "proc" "puts" "pwd" "read" "regexp" "regsub" "rename" "return" "scan"
    "seek" "set" "socket" "source" "split" "string" "subst" "switch" "tailcall" "tell" "throw" "time"
    "timerate" "trace" "try" "unload" "unset" "update" "uplevel" "upvar" "variable" "vwait" "while" "yield"
    "yieldto" "zlib" "my" "self" "next" "nextto" "oo::class" "oo::define" "oo::objdefine" "oo::object" "oo::copy" "method"
    "classmethod" "constructor" "destructor" "superclass" "mixin" "filter" "forward" "export" "unexport" "deletemethod" "renamemethod" "initialise"
    "initialize" "private" "bell" "bind" "bindtags" "button" "canvas" "checkbutton" "clipboard" "destroy" "entry" "event"
    "focus" "font" "frame" "grab" "grid" "image" "label" "labelframe" "listbox" "lower" "menu" "menubutton"
    "message" "option" "pack" "panedwindow" "place" "radiobutton" "raise" "scale" "scrollbar" "selection" "send" "spinbox"
    "text" "tk" "tkwait" "toplevel" "winfo" "wm" "ttk::button" "ttk::checkbutton" "ttk::combobox" "ttk::entry" "ttk::frame" "ttk::label"
    "ttk::labelframe" "ttk::menubutton" "ttk::notebook" "ttk::panedwindow" "ttk::progressbar" "ttk::radiobutton" "ttk::scale" "ttk::scrollbar" "ttk::separator" "ttk::sizegrip" "ttk::spinbox" "ttk::style"
    "ttk::treeview")
  (#eq? @recv "my") (#eq? @_new "new")
  (#any-of? @_ns "eval" "code" "inscope")
  (#any-of? @_any "after" "uplevel" "eval" "time" "timerate" "for")
  (#any-of? @_last "method" "classmethod" "constructor" "destructor" "lmap" "bind")
  (#eq? @_dict "dict") (#any-of? @_dsub "for" "map" "with" "update")
  (#match? @_opt "^-([a-z]*command|body|setup|cleanup|script)$")
  (#eq? @_sw "switch")
  (#eq? @_t4 "test") (#not-match? @_b3 "^[{][A-Za-z0-9_:!&|() \t]*[}]$")
  (#eq? @_t5 "test")
  (#not-match? @_qw "[\n;][ \t]*#[^\n]*\\[") (#not-match? @_err "[\n;][ \t]*#[^\n]*\\["))

; 가져오기
; source x.tcl — 경로 글 그대로
(command . name: (simple_word) @_s . arguments: (word_list . (simple_word) @path .)
  (#eq? @_s "source")) @import
; source [file join <폴더> x.tcl] — 폴더 자리([file dirname [info script]] · $dir …)는 읽지 않고 끝 조각만 쓴 파일 폴더 → 뿌리 → 경로 꼬리로 찾는다
(command . name: (simple_word) @_s . arguments: (word_list . (command_substitution (command . name: (simple_word) @_f . arguments: (word_list . (simple_word) @_j (_) (simple_word) @path .))) .)
  (#eq? @_s "source") (#eq? @_f "file") (#eq? @_j "join")) @import
; package require name ?version? — package provide name 을 적은 파일(꾸러미 이름)로. 스크립트로 도는 자리의 것만 잡는다:
;  package ifneeded x v { … } 의 글은 꾸러미 x 를 실을 때 도는 x 의 것이라 이 파일의 가져오기가 아니다(명령 { } 인자 가운데 package 의 것은 뺀다)
([
   (source_file (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import)
   (ERROR (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import)
   (ERROR (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (command_substitution (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import)
   (procedure body: (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (if consequence: (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (elseif consequence: (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (else consequence: (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (while (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (foreach (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (try (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (finally (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (catch (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import))
   (namespace (word_list (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import)))
   (command . name: (simple_word) @_pp arguments: (word_list (braced_word (command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @module)) @import)))
 ]
  (#eq? @_p "package") (#eq? @_r "require") (#not-eq? @_pp "package")
  (#match? @module "^(::)?[A-Za-z_][A-Za-z0-9_]*(::[A-Za-z_][A-Za-z0-9_]*)*$"))
; package provide name version — 이 파일이 그 꾸러미(version 없는 package provide name 은 묻기라 뺀다)
(command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r . (simple_word) @name . (_))
  (#eq? @_p "package") (#eq? @_r "provide")
  (#match? @name "^(::)?[A-Za-z_][A-Za-z0-9_]*(::[A-Za-z_][A-Za-z0-9_]*)*$")) @package
; pkgIndex.tcl — package ifneeded name version [list source ?-encoding e? [file join $dir x.tcl]] 은 그 파일을 싣는다
(command . name: (simple_word) @_p . arguments: (word_list . (simple_word) @_r
    (command_substitution (command . name: (simple_word) @_l . arguments: (word_list . (simple_word) @_s
      (command_substitution (command . name: (simple_word) @_f . arguments: (word_list . (simple_word) @_j (_) (simple_word) @path .))) .))))
  (#eq? @_p "package") (#eq? @_r "ifneeded") (#eq? @_l "list") (#eq? @_s "source") (#eq? @_f "file") (#eq? @_j "join")) @import
