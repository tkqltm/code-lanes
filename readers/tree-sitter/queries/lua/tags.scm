; 정의 — function M.f · function M:f 는 M 이 담는 곳(메서드)
((function_declaration name: [(identifier) (dot_index_expression) (method_index_expression)] @name) @def.function (#not-match? @def.function "^local"))
(chunk (assignment_statement
  (variable_list . name: [(identifier) (dot_index_expression)] @name)
  (expression_list . value: (function_definition))) @def.function)
(block (assignment_statement
  (variable_list . name: [(identifier) (dot_index_expression)] @name)
  (expression_list . value: (function_definition))) @def.function)
; local function f · local f = function — 그 파일 것: 이 파일 안 이름만 가리고 다른 파일 부름의 과녁은 아니다. 찾기(find)는 이름을 나열한다(@listed)
(function_declaration "local" name: (identifier) @name) @def.const @listed
(variable_declaration (assignment_statement (variable_list . name: (identifier) @name) (expression_list . value: (function_definition)))) @def.const @listed
; 표 칸 f = function — 파일 맨 위 return { … } · local M = { … } · M = { … } 의 표만(m.f() 로 부르는 모듈 함수).
; 함수 인자로 넘긴 표(busted handling { finally = function … })의 칸은 그 자리의 값이라 정의로 보지 않는다
(chunk (return_statement (expression_list (table_constructor (field name: (identifier) @name value: (function_definition)) @def.function))))
(chunk (variable_declaration (assignment_statement (expression_list . value: (table_constructor (field name: (identifier) @name value: (function_definition)) @def.function)))))
(chunk (assignment_statement (expression_list . value: (table_constructor (field name: (identifier) @name value: (function_definition)) @def.function))))

; 부름 — 표준 표(table · string · math …)와 내장 함수는 저장소 것이 아니다
(function_call name: (identifier) @name
  (#not-any-of? @name "require" "print" "pairs" "ipairs" "type" "tostring" "tonumber" "error" "assert" "pcall" "xpcall" "select" "setmetatable" "getmetatable" "rawget" "rawset" "rawequal" "rawlen" "unpack" "next" "collectgarbage" "load" "loadstring" "loadfile" "dofile" "module")) @call
(function_call name: (dot_index_expression table: (_) @recv field: (identifier) @name)
  (#not-match? @recv "^(table|string|math|os|io|coroutine|debug|utf8|package|bit|bit32|jit|ffi|vim|ngx)([.:]|$)")) @call
; s:match(…) 같은 글 메서드는 표준 string 것
(function_call name: (method_index_expression table: (_) @recv method: (identifier) @name)
  (#not-match? @recv "^(table|string|math|os|io|coroutine|debug|utf8|package|bit|bit32|jit|ffi|vim|ngx)([.:]|$)")
  (#not-any-of? @name "byte" "char" "find" "format" "gmatch" "gsub" "len" "lower" "match" "rep" "reverse" "sub" "upper")) @call

; 가져오기 — local m = require("a.b") 는 m 이 그 파일, 받지 않은 require 는 전역 이름을 연다
(assignment_statement
  (variable_list . name: (identifier) @alias .)
  (expression_list . value: (function_call name: (identifier) @_r arguments: (arguments . (string content: (string_content) @module) .)) .)
  (#eq? @_r "require")) @import
; local ok, lfs = pcall(require, "lfs")
(assignment_statement
  (variable_list . name: (identifier) . name: (identifier) @alias .)
  (expression_list . value: (function_call name: (identifier) @_p arguments: (arguments . (identifier) @_r . (string content: (string_content) @module) .)) .)
  (#eq? @_p "pcall") (#eq? @_r "require")) @import
(chunk (function_call name: (identifier) @_r arguments: (arguments . (string content: (string_content) @module) .) (#eq? @_r "require")) @import)
(block (function_call name: (identifier) @_r arguments: (arguments . (string content: (string_content) @module) .) (#eq? @_r "require")) @import)

; 다시 내보내기 — 파일이 돌려주는 표의 칸에 다른 모듈(또는 제 표)의 칸을 그대로 넣는 맨 위 줄(dir.path = core.path). 부름은 그 정의까지 따라간다(forward).
; 아래 줄은 이름 · 칸에 쓰는 자리를 모두 센다 — 칸이나 모듈 이름에 두 번 쓰면 무엇이 남는지 모르니 잇지 않는다
(chunk
  (assignment_statement
    (variable_list . name: (dot_index_expression table: (identifier) @_t field: (identifier)) @name .)
    (expression_list . value: (dot_index_expression table: (identifier) field: (identifier)) @from .)) @forward
  (return_statement (expression_list . (identifier) @_r .))
  (#eq? @_t @_r))
(variable_list name: [(identifier) (dot_index_expression table: (identifier) field: (identifier))] @name) @forward
(parameters name: (identifier) @name) @forward
(for_numeric_clause name: (identifier) @name) @forward
(function_declaration name: (identifier) @name) @forward

; 파일 손잡이(lang.json builtin_types) — io.open · io.popen · io.tmpfile 이 준 값의 메서드(f:write)는 표준 것이라 저장소 안 과녁이 없다
(variable_declaration (assignment_statement
  (variable_list . name: (identifier) @name)
  (expression_list . value: (function_call name: (dot_index_expression) @type))) (#any-of? @type "io.open" "io.popen" "io.tmpfile")) @made
(variable_declaration (assignment_statement
  (variable_list . name: (identifier) @name)
  (expression_list . value: (function_call name: (identifier) @_a arguments: (arguments . [(function_call name: (dot_index_expression) @type) (parenthesized_expression (function_call name: (dot_index_expression) @type))]))))
  (#eq? @_a "assert") (#any-of? @type "io.open" "io.popen" "io.tmpfile")) @made
; 이름을 정하는 자리 — 선언 없는 대입은 바깥 변수에 쓰므로 파일 어디에선가 정하는 이름(@bound.file)
(variable_declaration (assignment_statement (variable_list name: (identifier) @bound)))
(variable_declaration (variable_list name: (identifier) @bound))
(chunk (assignment_statement (variable_list name: (identifier) @bound.file)))
(block (assignment_statement (variable_list name: (identifier) @bound.file)))
(for_generic_clause (variable_list name: (identifier) @bound))
(for_numeric_clause name: (identifier) @bound)
(parameters name: (identifier) @bound)

; 값의 이름(찾기에만 나열 — @def.value): 함수 밖의 변수와 표의 칸(`M.VERSION = …`). 함수 안의 것은 읽개가 버린다(lang.json value_block). 함수 글을 받은 부름(`M.f = wrap(function() … end)`)을 담았으면 함수다(func_values)
(assignment_statement (variable_list . name: [(identifier) (dot_index_expression)] @name) (expression_list . value: (_) @from)) @def.value
(assignment_statement (variable_list name: [(identifier) (dot_index_expression)] @name)) @def.value
(variable_declaration (variable_list name: (identifier) @name)) @def.value
; 값의 이름 끝
