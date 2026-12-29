; GraphQL — 타입 이름은 한 이름공간, fragment 는 따로다. 타입 쓰기는 @new(타입만 과녁), fragment · directive 쓰기는 @call(macro 만 — 타입은 부를 수 없는 종류)

; 정의
(object_type_definition (name) @name) @def.type
(interface_type_definition (name) @name) @def.interface
(input_object_type_definition (name) @name) @def.type
(enum_type_definition (name) @name) @def.type
(scalar_type_definition (name) @name) @def.type
(union_type_definition (name) @name) @def.type
(fragment_definition (fragment_name (name) @name)) @def.macro
(directive_definition (name) @name) @def.macro
; 이름 붙은 질의 · 바꾸기는 얼개에만(가리키는 곳이 없다)
(operation_definition (name) @name) @def.const

; 타입 쓰기(기본 스칼라는 뺀다)
((named_type (name) @name) @new (#not-any-of? @name "String" "Int" "Float" "Boolean" "ID"))
; extend 는 정의가 아니라 그 타입을 가리킨다
(object_type_extension (name) @name) @new
(interface_type_extension (name) @name) @new
(input_object_type_extension (name) @name) @new
(enum_type_extension (name) @name) @new
(scalar_type_extension (name) @name) @new
(union_type_extension (name) @name) @new

(fragment_spread (fragment_name (name) @name)) @call
((directive (name) @name) @call (#not-any-of? @name "include" "skip" "deprecated" "specifiedBy" "client"))

; #import "./x.graphql" (graphql-tag/loader · vite-plugin-graphql)
((comment) @path @import @open (#match? @path "^#\\s*import\\s+(\\*\\s+from\\s+)?[\"']"))
