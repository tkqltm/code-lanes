; Integer BASIC(tree-sitter-integerbasic 3.0 — 애플 II 의 첫 줄 번호 BASIC).
; 정의는 없다: DEF FN 이 없고(함수는 ABS · PEEK 같은 내장뿐), 서브루틴(GOSUB 100)은 이름이 아니라 줄 번호다.
; 가리킴 — DOS 명령 글의 CHAIN · RUN 뒤 프로그램 이름. DOS 명령은 Ctrl-D(\x04)로 시작하는 글을 PRINT 한다.
; 1) 글 안에 Ctrl-D 를 바로 쓴 꼴: PRINT "^DCHAIN X"
((string) @import @path
  (#match? @path "^\"\\x04(CHAIN|[Cc]hain|RUN|[Rr]un) [^,\"]+\"$"))
; 2) Ctrl-D 를 담은 글 변수(흔히 D$) 바로 뒤의 글: PRINT D$;"CHAIN X" — 변수 값은 보지 못하므로 짐작이다
; 마지막 줄 끝에 줄 바꿈이 없으면 문법이 그 줄을 ERROR 로 읽고 ; 를 다른 노드로 둔다 — ERROR 안 같은 차례도 본다
((statement (str_name) . [(sep_print_str) (sep_print_int) (sep_print_null)] . (string) @path) @import
  (#match? @path "^\"(CHAIN|[Cc]hain|RUN|[Rr]un) [^,\"]+\"$"))
((ERROR (str_name) . [(sep_print_str) (sep_print_int) (sep_print_null)] . (string) @path) @import
  (#match? @path "^\"(CHAIN|[Cc]hain|RUN|[Rr]un) [^,\"]+\"$"))
