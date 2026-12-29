; 정의
(function_definition name: (word) @name) @def.function

; 부름 — 명령 이름(bash 와 같다). source 는 설치되는 기계의 길이라 잇지 않는다
(command name: (command_name (word) @name) (#not-any-of? @name "source" "." "echo" "printf" "cd" "test" "[" "eval" "exec" "export" "set" "unset" "shift" "exit" "return" "local" "read")) @call
