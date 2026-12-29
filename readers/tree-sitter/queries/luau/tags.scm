; 정의 — function M.f · function M:f 는 M 이 담는 곳(메서드)
((function_declaration name: [(dot_index_expression) (method_index_expression)] @name) @def.function (#not-match? @def.function "^local"))
; function f() 는 파일 맨 위(chunk · ERROR 바로 아래)일 때만 다른 파일 부름의 과녁. 함수 몸 · if 몸(block) 안이면 그 코드가 돌 때 생기는 전역이라 그 파일 것(const)
; (chunk · ERROR 를 [(chunk) (ERROR)] 한 묶음으로 쓰면 '아래'가 아니라 '옆'이 되어 react-lua 맞는 줄을 잃는다 — 따로 쓴다)
(chunk (function_declaration name: (identifier) @name) @def.function (#not-match? @def.function "^local"))
(ERROR (function_declaration name: (identifier) @name) @def.function (#not-match? @def.function "^local"))
(block (function_declaration name: (identifier) @name) @def.const @listed (#not-match? @def.const "^local"))
(chunk (assignment_statement
  (variable_list . name: [(identifier) (dot_index_expression)] @name)
  (expression_list . value: (function_definition))) @def.function)
(block (assignment_statement
  (variable_list . name: [(identifier) (dot_index_expression)] @name)
  (expression_list . value: (function_definition))) @def.function)
; local function f · local f = function — 그 파일 것
(function_declaration "local" name: (identifier) @name) @def.const @listed
(variable_declaration (assignment_statement (variable_list . name: (identifier) @name) (expression_list . value: (function_definition)))) @def.const @listed
; 표 칸 f = function — 파일 맨 위 return { … } · local M = { … } · M = { … } 의 표만
(chunk (return_statement (expression_list (table_constructor (field name: (identifier) @name value: (function_definition)) @def.function))))
(chunk (variable_declaration (assignment_statement (expression_list . value: (table_constructor (field name: (identifier) @name value: (function_definition)) @def.function)))))
(chunk (assignment_statement (expression_list . value: (table_constructor (field name: (identifier) @name value: (function_definition)) @def.function))))
; type X = … · export type X<T> = …
(type_definition name: (identifier) @name) @def.type
(type_definition name: (generic_type . (identifier) @name)) @def.type

; 부름
(function_call name: (identifier) @name
  (#not-any-of? @name "require" "print" "warn" "pairs" "ipairs" "type" "typeof" "tostring" "tonumber" "error" "assert" "pcall" "xpcall" "select" "setmetatable" "getmetatable" "rawget" "rawset" "rawequal" "rawlen" "unpack" "next" "collectgarbage" "loadstring" "getfenv" "setfenv" "newproxy" "gcinfo" "tick" "time" "wait" "delay" "spawn" "elapsedTime")) @call
(function_call name: (dot_index_expression table: (_) @recv field: (identifier) @name)
  (#not-match? @recv "^(table|string|math|os|coroutine|debug|utf8|bit32|buffer|vector|task|game|workspace|script|Instance|Enum|Vector2|Vector3|Vector2int16|Vector3int16|CFrame|Color3|UDim|UDim2|Rect|Ray|Region3|BrickColor|TweenInfo|NumberRange|NumberSequence|NumberSequenceKeypoint|ColorSequence|ColorSequenceKeypoint|PhysicalProperties|Random|DateTime|RaycastParams|OverlapParams|Font|Axes|Faces|SharedTable)([.:]|$)")) @call
(function_call name: (method_index_expression table: (_) @recv method: (identifier) @name)
  (#not-match? @recv "^(table|string|math|os|coroutine|debug|utf8|bit32|buffer|vector|task|game|workspace|script|Instance|Enum)([.:]|$)")
  (#not-any-of? @name "byte" "char" "find" "format" "gmatch" "gsub" "len" "lower" "match" "rep" "reverse" "sub" "upper" "split")) @call

; 가져오기 — 같은 require 부름을 잡은 매치들은 join 으로 한 가져오기가 된다
; local m = require(…) — m 이 그 파일
(assignment_statement
  (variable_list . name: (identifier) @alias .)
  (expression_list . value: (function_call name: (identifier) @_r) @import .)
  (#eq? @_r "require"))
; local m = require(…) :: T — 타입 단언을 씌운 것도 같다
(assignment_statement
  (variable_list . name: (identifier) @alias .)
  (expression_list . value: (cast_expression . (function_call name: (identifier) @_r) @import) .)
  (#eq? @_r "require"))
; require("./a") · require("../a") · require("@self/a")
((function_call name: (identifier) @_r arguments: (arguments . (string content: (string_content) @path) .)) @import (#eq? @_r "require"))
; Roblox 인스턴스 경로 require(script.Parent.A.B) — 앞 script(.Parent)* 를 한 조각으로 잡아 prefix_map 이 ./ · ../ 로 바꾼다
; (.Parent 다섯 이상은 prefix_map 에 없어 밖으로 본다. init.luau 의 script 는 폴더 자신인데 파일 폴더로 본다 — lang.json note)
((function_call name: (identifier) @_r arguments: (arguments . (dot_index_expression table: (_) @path @_a field: (identifier) @path @_t) .)) @import
  (#eq? @_r "require") (#match? @_a "^script(\\.Parent)*$") (#not-eq? @_t "Parent"))
((function_call name: (identifier) @_r arguments: (arguments . (dot_index_expression table: (dot_index_expression table: (_) @path @_a field: (identifier) @path @_t) field: (identifier) @path) .)) @import
  (#eq? @_r "require") (#match? @_a "^script(\\.Parent)*$") (#not-eq? @_t "Parent"))
((function_call name: (identifier) @_r arguments: (arguments . (dot_index_expression table: (dot_index_expression table: (dot_index_expression table: (_) @path @_a field: (identifier) @path @_t) field: (identifier) @path) field: (identifier) @path) .)) @import
  (#eq? @_r "require") (#match? @_a "^script(\\.Parent)*$") (#not-eq? @_t "Parent"))
