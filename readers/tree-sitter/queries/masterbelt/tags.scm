; 정의
(func_decl name: (identifier) @name (param_list) @args) @def.function
(method_decl name: (identifier) @name (param_list) @args) @def.method
(interface_member name: (identifier) @name) @def.method
(const_decl name: (identifier) @name) @def.const @listed
(enum_member name: (identifier) @name) @def.const
(type_decl name: (identifier) @name) @def.type
(enum_decl name: (identifier) @name) @def.type
(master_decl name: (identifier) @name) @def.class
(interface_decl name: (identifier) @name) @def.interface
; 부모: interface A : B · type T = … impl I { … } — 이름 하나인 것만(geo.I · I<T> 는 뺀다)
(interface_decl name: (identifier) @name (interface_parents (type_name . (identifier) @base .))) @def.interface
(type_decl name: (identifier) @name (impl_block interface: (type_name . (identifier) @base .))) @def.type
(enum_decl name: (identifier) @name (impl_block interface: (type_name . (identifier) @base .))) @def.type

; 가져오기 — use x from "a.belt" · use { A, B } from "a.belt" · use * from "a.belt" · pub use … (다시 내보내기)
(use_decl (identifier) @alias source: (string) @path) @import
(use_decl (use_list (identifier) @item) source: (string) @path) @import
(use_decl "*" @open source: (string) @path) @import
(use_decl "pub" @export (use_list (identifier) @item) source: (string) @path) @import
(use_decl "pub" @export "*" @open source: (string) @path) @import

; 변수 타입: const x: T · let x: T · 매개변수 x: T · const x = T{ … }
(const_decl name: (identifier) @name (type_clause type: (type_name . (identifier) @type .))) @var
(let_stmt name: (identifier) @name (type_clause type: (type_name . (identifier) @type .))) @var
(param name: (identifier) @name type: (type_name . (identifier) @type .)) @var
(const_decl name: (identifier) @name (initializer value: (record_literal type: (identifier) @type))) @var
(let_stmt name: (identifier) @name (initializer value: (record_literal type: (identifier) @type))) @var

; 부름
(call_expr callee: (value_ref (identifier) @name) (arguments) @args) @call
(call_expr callee: (member_expr receiver: (_) @recv member: _ @name) (arguments) @args) @call
; 만들기: T{ … }
(record_literal type: (identifier) @name) @new
