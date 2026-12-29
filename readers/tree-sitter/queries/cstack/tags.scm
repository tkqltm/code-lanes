; CrateStack 스키마(.cstack) — 선언만 있는 스키마 말이다. 부름이 없다(procedure 는 여기서 선언만 하고 Rust 로 짓는다).
; 이 문법(tree-sitter-cstack 0.1.0)은 part · part of · import 줄을 모른다(못 읽은 자리가 된다) — 가져오기는 그리지 않는다.

; 정의
(model_declaration name: (identifier) @name) @def.class
(view_declaration name: (identifier) @name) @def.class
(type_declaration name: (identifier) @name) @def.type
(enum_declaration name: (identifier) @name) @def.type
(auth_block name: (identifier) @name) @def.type
(mixin_declaration name: (identifier) @name) @def.interface
(procedure_declaration name: (identifier) @name) @def.function
; datasource · extension 은 얼개에만(가리키는 곳이 없다)
(datasource_block name: (identifier) @name) @def.const @listed
(extension_block name: (identifier) @name) @def.const @listed

; 타입으로 쓴 이름(필드 · 매개변수 · 돌려주는 타입 · Page<T> 안) · view 의 from · @use(믹스인)
((type name: (type_identifier) @name) @new
  (#not-any-of? @name "String" "Boolean" "Int" "BigInt" "Float" "Decimal" "DateTime" "Json" "Bytes" "Uuid" "Cuid" "SmallInt" "Integer" "Vector" "Geography" "Geometry" "Page" "CursorPage" "PageInput" "CursorPageInput" "FindMany"))
(view_declaration source: (identifier) @name @new)
(use_directive mixin: (identifier) @name @new)
