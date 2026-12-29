; 정의 — 이름이 첫 identifier(앞에 @(attr) 가 올 수 있다). 꾸러미 이름(package x)은 쓰지 않는다: 꾸러미 = 폴더.
(procedure_declaration (identifier) @name) @def.function
(overloaded_procedure_declaration . (identifier) @name) @def.function
(overloaded_procedure_declaration (attributes) . (identifier) @name) @def.function
(struct_declaration . (identifier) @name) @def.class
(struct_declaration (attributes) . (identifier) @name) @def.class
(union_declaration . (identifier) @name) @def.type
(union_declaration (attributes) . (identifier) @name) @def.type
(enum_declaration . (identifier) @name) @def.type
(enum_declaration (attributes) . (identifier) @name) @def.type

; 부름 — f() · pkg.f() · a.b.f()(받는 쪽은 앞 조각).
(call_expression function: (identifier) @name) @call
(member_expression . (_) @recv . (call_expression function: (identifier) @name)) @call
; p->f() — 받는 쪽을 달아 두어(같은 이름 노드의 받는 쪽 없는 부름을 덮는다) 같은 꾸러미 함수로 잇지 않게
(selector_call_expression function: (_) @recv (call_expression function: (identifier) @name)) @call
; 만들기 Foo{…} · pkg.Foo{…}
(struct . (identifier) @name) @new
(member_expression . (_) @recv . (struct . (identifier) @name)) @new

; 가져오기 — import "dir" · import x "dir". core: · base: · vendor: · system: 모음은 밖.
(import_declaration !alias (string (string_content) @path)) @import
(import_declaration alias: (identifier) @alias (string (string_content) @path)) @import
