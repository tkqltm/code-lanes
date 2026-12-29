; 정의
(function name: (identifier) @name) @def.function
(external_function name: (identifier) @name) @def.function
(type_definition (type_name name: (type_identifier) @name)) @def.class
(type_alias (type_name name: (type_identifier) @name)) @def.type
(constant name: (identifier) @name) @def.const
; let 이름은 가리기용(const) — 같은 이름 가져온 함수로 새지 않게
(let pattern: (identifier) @name) @def.const

; 부름 — f(x) · m.f(x) · x |> f · x |> m.f
(function_call function: (identifier) @name) @call
(function_call function: (field_access record: (identifier) @recv field: (label) @name)) @call
(binary_expression operator: "|>" right: (identifier) @name) @call
(binary_expression operator: "|>" right: (field_access record: (identifier) @recv field: (label) @name)) @call

; 가져오기 — import a/b 는 b.f 로(고른 이름이 있어도 b.f 는 쓸 수 있다), as c 면 c.f 로만
(import module: (module) @module !alias) @import
(import module: (module) @module alias: (identifier) @alias) @import
; import a/b.{f, g as h} — 고른 이름
(import module: (module) @module imports: (unqualified_imports (unqualified_import name: (identifier) @item !alias))) @import
(import module: (module) @module imports: (unqualified_imports (unqualified_import name: (identifier) alias: (identifier) @item))) @import
