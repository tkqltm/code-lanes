; 정의 — 함수(setup · teardown 같은 걸이 함수와 `f() { # @test` 꼴 시험 함수도). @test "이름" { } 블록은 잡지 않는다 — 이름의 빈칸 · 점 · 따옴표가 이름 다듬기에서 깨진다
(function_definition name: (word) @name) @def.function

; 부름 — 명령 이름(밖 명령 · bats 가 주는 명령은 같은 이름 함수가 없으면 잇지 않는다)
(command name: (command_name (word) @name) (#not-any-of? @name "source" "." "echo" "printf" "cd" "test" "[" "eval" "exec" "export" "set" "unset" "shift" "exit" "return" "local" "read" "run" "load" "skip" "bats_load_library" "bats_require_minimum_version" "bats_pipe" "command" "builtin")) @call
; run f … · run -0 f … · run ! f … — run 이 부르는 함수(앞 선택지는 둘까지 건너뛴다)
(command name: (command_name (word) @_r) . argument: (word) @name (#eq? @_r "run") (#not-match? @name "^[-!]") (#not-any-of? @name "run" "load" "skip" "bats_load_library" "bats_require_minimum_version" "bats_pipe" "command" "builtin" "exec" "eval")) @call
(command name: (command_name (word) @_r) . argument: (_) @_o . argument: (word) @name (#eq? @_r "run") (#match? @_o "^[-!]") (#not-match? @name "^[-!]") (#not-any-of? @name "run" "load" "skip" "bats_load_library" "bats_require_minimum_version" "bats_pipe" "command" "builtin" "exec" "eval")) @call
(command name: (command_name (word) @_r) . argument: (_) @_o . argument: (_) @_p . argument: (word) @name (#eq? @_r "run") (#match? @_o "^[-!]") (#match? @_p "^[-!]") (#not-match? @name "^[-!]") (#not-any-of? @name "run" "load" "skip" "bats_load_library" "bats_require_minimum_version" "bats_pipe" "command" "builtin" "exec" "eval")) @call

; 가져오기 — load x: 시험 파일 폴더의 x.bash(없으면 x). 함수를 다 연다. 변수 든 경로 · / 로 시작하는 경로는 잡지 않는다
(command name: (command_name (word) @_s) . argument: [(word) (raw_string)] @path (#eq? @_s "load") (#not-match? @path "^'?/") (#not-match? @path "\\$")) @import
(command name: (command_name (word) @_s) . argument: (string . (string_content) @path .) (#eq? @_s "load") (#not-match? @path "^/") (#not-match? @path "\\$")) @import
