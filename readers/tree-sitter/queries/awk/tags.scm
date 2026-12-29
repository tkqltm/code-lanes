; 정의 — function f() · func f()
(function_definition name: [(identifier) (qualified_name)] @name) @def.function

; 부름 — f(…). 내장 함수(builtin_function)와 간접 부름(@fn() — 이름이 변수에 든다)은 잡지 않는다
(function_call name: [(identifier) (qualified_name)] @name) @call
; gawk 에 딸린 C 확장(@load "ordchr" · "readfile" …)이 주는 이름은 같은 이름 함수가 저장소에 하나 있어도 그것인지 모른다 — 짐작까지만
((function_call name: (identifier) @unsure)
  (#any-of? @unsure "ord" "chr" "readfile" "fnmatch" "fork" "wait" "waitpid" "stat" "statvfs" "fts" "chdir" "gettimeofday" "sleep" "reada" "writea"))

; 가져오기 — gawk @include "x.awk" · @nsinclude "x.awk". @load 는 C 확장이라 저장소 밖
(include_directive path: (directive_string (directive_text) @path)) @import
(nsinclude_directive path: (directive_string (directive_text) @path)) @import
