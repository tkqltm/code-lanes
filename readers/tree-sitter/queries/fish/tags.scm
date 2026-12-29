; 정의 — function 이름 … end
(function_definition name: [(word) (concatenation)] @name) @def.function
; alias 이름 '명령' 은 함수를 만든다(이름=값 꼴은 잡지 않는다). 파일 맨 위 · if 안의 것만 — `type -q gsed; and alias sed gsed`
; 처럼 조건에 매단 바꿔 끼우기는 저장소의 모든 sed 를 그리로 긋게 된다
((program (command name: (word) @_a . argument: (word) @name . argument: (_)) @def.function)
  (#eq? @_a "alias")
  (#match? @name "^[^-=][^=]*$"))
((if_statement (command name: (word) @_a . argument: (word) @name . argument: (_)) @def.function)
  (#eq? @_a "alias")
  (#match? @name "^[^-=][^=]*$"))

; 부름 — 명령 이름. 예약어 · 내장 명령(builtin -n)과 source 는 뺀다 — 시험 파일이 내장 명령을 흉내 낸 함수(function commandline)가
; 하나뿐이면 저장소의 모든 commandline 이 그리로 가기 때문이다(12-14 fish-shell)
((command name: (word) @name) @call
  (#not-any-of? @name "source" "." ":" "[" "_" "abbr" "and" "argparse" "begin" "bg" "bind" "block" "break" "breakpoint" "builtin" "case" "cd" "command" "commandline" "complete" "contains" "continue" "count" "disown" "echo" "else" "emit" "end" "eval" "exec" "exit" "false" "fg" "for" "function" "functions" "history" "if" "jobs" "math" "not" "or" "path" "printf" "pwd" "random" "read" "realpath" "return" "set" "set_color" "status" "string" "switch" "test" "time" "true" "type" "ulimit" "wait" "while"))

; 저장소에 정의가 하나뿐이어도 밖 프로그램일 수 있는 이름은 추정으로 내린다 — seq · sort · pkgutil 처럼 _ : . 이 없는 이름은 시험이 흉내 낸 함수나
; 없을 때만 만드는 대신 함수로 잘못 간다. xdg-open 처럼 - 만 든 이름과 밖 프로그램으로 아는 _ 이름, 시험 틀이 부르는 갈고리 이름도 그렇다
((command name: (word) @unsure) (#not-match? @unsure "[_:.]"))
((command name: (word) @unsure) (#match? @unsure "^(system_profiler|sw_vers|vm_stat|pg_.*|mysql_.*|fish_indent|fish_key_reader|(before|after)_(all|each))$"))

; 가져오기 — source x.fish · . x.fish
((command name: (word) @_s . argument: [(word) (single_quote_string) (double_quote_string)] @path) @import
  (#any-of? @_s "source" "."))
; (status dirname)/x.fish · (dirname (status -f))/x.fish — 쓴 파일 폴더(lang.json prefix_map)
((command name: (word) @_s . argument: (concatenation . (command_substitution)) @path) @import
  (#any-of? @_s "source" ".")
  (#match? @path "^\\((status |dirname [(]status )"))
; $dir/x.fish — 변수 뒤 글만 남겨 경로 꼬리로 찾는다. 변수가 어느 폴더인지 모르니 @module(파일 이름 꼬리)로 잡아 늘 짐작(import-suffix)이 되게
((command name: (word) @_s . argument: (concatenation . (variable_expansion) . (word) @module .) ) @import
  (#any-of? @_s "source" "."))
