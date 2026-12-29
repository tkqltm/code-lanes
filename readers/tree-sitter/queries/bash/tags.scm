; 정의
(function_definition name: (word) @name) @def.function

; 부름 — 명령 이름(밖 명령 rm · grep 은 저장소에 같은 이름 함수가 없으면 잇지 않는다)
(command name: (command_name (word) @name) (#not-any-of? @name "source" "." "echo" "printf" "cd" "test" "[" "eval" "exec" "export" "set" "unset" "shift" "exit" "return" "local" "read")) @call

; pwd · sort · find 를 덮는 함수는 한 운영체제에서만 만드는 것(git 의 git-sh-setup.sh · t/test-lib.sh 의 MINGW 갈래)이라 다른 파일의 pwd · sort · find 는 대개 셸이나 밖 명령이다 — 줄은 내되 추정으로 둔다
((command name: (command_name (word) @unsure)) (#any-of? @unsure "pwd" "sort" "find"))

; 가져오기 — source x.sh · . x.sh (쓴 파일 폴더 → 저장소 뿌리). 함수를 다 연다
(command name: (command_name (word) @_s) . argument: [(word) (raw_string) (string)] @path (#any-of? @_s "source" ".")) @import
; "$DIR/lib/x.sh" · "$(dirname "$0")/x.sh" — 변수 뒤 글만 남겨 경로 꼬리로 찾는다. @tail = 앞을 모르는 글(읽지 않는 파일에는 잇지 않는다)
(command name: (command_name (word) @_s) . argument: (string [(expansion) (simple_expansion) (command_substitution)] . (string_content) @path @tail .) (#any-of? @_s "source" ".")) @import
(command name: (command_name (word) @_s) . argument: (concatenation [(expansion) (simple_expansion) (command_substitution)] . (word) @path @tail .) (#any-of? @_s "source" ".")) @import
; "$DIR"/lib/x.sh · "${BASH_IT}"/vendor/x.sh — 따옴표로 싼 변수 하나 뒤에 따옴표 없이 붙은 글만 남겨 경로 꼬리로 찾는다(앞을 모르는 글이라 @tail)
(command name: (command_name (word) @_s) . argument: (concatenation (string . [(expansion) (simple_expansion) (command_substitution)] .) . (word) @path @tail .) (#any-of? @_s "source" ".")) @import

; 값의 이름(찾기에만 나열 — @def.value): 함수 밖의 변수와 alias. 함수 · 명령 앞(`FOO=1 cmd`) · 딸린 셸의 것은 읽개가 버린다(lang.json value_block)
(variable_assignment name: (variable_name) @name) @def.value
(declaration_command ["declare" "typeset"] (variable_name) @name @def.value)
((command name: (command_name) @_a . argument: [(concatenation) (word)] @name @def.value @listed) (#eq? @_a "alias") (#match? @name "="))
; 값의 이름 끝
