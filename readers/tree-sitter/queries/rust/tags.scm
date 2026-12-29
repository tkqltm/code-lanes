; 정의
; 함수. 반환형이 타입 이름 하나(Foo · Foo<T> · &Foo · &mut Foo)이면 @ret 로 담는다(lang.json return_type — 부름 결과를 거치는 받는 쪽을 반환형으로 푼다).
; Self(&Self · &mut Self)는 impl 안에서만 그 impl 의 타입을 @ret 로 담는다. 한 함수가 아래 패턴 가운데 하나에만 들도록 반환형의 갈래(tree-sitter-rust 0.24 의 _type)를
; 모두 나눈다 — 겹치면 같은 정의를 둘로 읽어 @ret 가 있는 쪽이 버려질 수 있다. 저장소 밖 타입(Option · Result · Vec)과 타입 매개변수(T)는 resolve 가 풀지 않는다.
(function_item name: (identifier) @name !return_type) @def.function
(function_item name: (identifier) @name return_type: (type_identifier) @ret (#not-eq? @ret "Self")) @def.function
(function_item name: (identifier) @name return_type: (generic_type) @ret) @def.function
(function_item name: (identifier) @name return_type: (reference_type type: [(type_identifier) (generic_type)] @ret (#not-eq? @ret "Self"))) @def.function
(function_item name: (identifier) @name return_type: [(abstract_type) (array_type) (bounded_type) (dynamic_type) (function_type) (macro_invocation) (metavariable) (never_type) (pointer_type) (primitive_type) (removed_trait_bound) (scoped_type_identifier) (tuple_type) (unit_type)]) @def.function
(function_item name: (identifier) @name return_type: (reference_type type: [(abstract_type) (array_type) (bounded_type) (dynamic_type) (function_type) (macro_invocation) (metavariable) (never_type) (pointer_type) (primitive_type) (reference_type) (removed_trait_bound) (scoped_type_identifier) (tuple_type) (unit_type)])) @def.function
(impl_item type: (_) @ret body: (declaration_list (function_item name: (identifier) @name return_type: [(type_identifier) @_s (reference_type type: (type_identifier) @_s)] (#eq? @_s "Self")) @def.function))
(trait_item body: (declaration_list (function_item name: (identifier) @name return_type: [(type_identifier) @_s (reference_type type: (type_identifier) @_s)] (#eq? @_s "Self")) @def.function))
(struct_item name: (type_identifier) @name) @def.class
(enum_item name: (type_identifier) @name) @def.class
(union_item name: (type_identifier) @name) @def.class
(trait_item name: (type_identifier) @name) @def.interface
(type_item name: (type_identifier) @name) @def.type
(mod_item name: (identifier) @name body: (_)) @def.module
(macro_definition name: (identifier) @name) @def.macro

; impl 몸 = 그 타입 아래(트레이트 impl 도 타입 쪽)
(impl_item type: [(type_identifier) @name
                  (generic_type type: (type_identifier) @name)
                  (scoped_type_identifier name: (type_identifier) @name)]) @scope

; 부름 — a::b::f() 는 이름 자리의 한정어가 받는 쪽
(call_expression function: (identifier) @name) @call
(call_expression function: (scoped_identifier) @name) @call
(call_expression function: (field_expression value: (_) @recv field: (field_identifier) @name)) @call
(call_expression function: (generic_function function: [(identifier) (scoped_identifier)] @name)) @call
(call_expression function: (generic_function function: (field_expression value: (_) @recv field: (field_identifier) @name))) @call

; 가져오기 — use 나무는 목록 안에 목록이 든다(`use crate::{dir::{A, B}, git::C}`). lang.json join "::" 이 같은 @import 노드를 잡은 @module 조각들(둘러싼 경로들)을
; 글 차례로 "::" 로 잇는다. 깊이 1 은 use 선언 전체(@import)에, 깊이 2 · 3 은 한 목록(또는 한 항목)을 @import 로 둬 그 안 항목을 한 가져오기로 모은다.
(use_declaration argument: [(scoped_identifier) (identifier)] @module) @import
(use_declaration argument: (use_as_clause path: (_) @module alias: (identifier) @alias)) @import
(use_declaration argument: (use_wildcard [(scoped_identifier) (identifier) (crate) (self) (super)] @module) @open) @import
(mod_item !body name: (identifier) @module) @import

; 깊이 1 — `use P::{ … }`
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (identifier) @item))) @import
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (self) @import)))
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (scoped_identifier path: (_) @module name: (identifier) @item) @import)))
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (use_as_clause path: (identifier) @item.name alias: (identifier) @item)))) @import
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (use_as_clause path: (scoped_identifier path: (_) @module name: (identifier) @item.name) alias: (identifier) @item) @import)))

; 깊이 2 — `use P::{ Q::{ … } }`
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (scoped_use_list path: (_) @module list: (use_list (identifier) @item)) @import)))
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (scoped_use_list path: (_) @module list: (use_list (self) @import)))))
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (scoped_use_list path: (_) @module list: (use_list (scoped_identifier path: (_) @module name: (identifier) @item) @import)))))
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (scoped_use_list path: (_) @module list: (use_list (use_as_clause path: (identifier) @item.name alias: (identifier) @item))) @import)))

; 깊이 3 — `use P::{ Q::{ R::{ … } } }`
(use_declaration argument: (scoped_use_list path: (_) @module list: (use_list (scoped_use_list path: (_) @module list: (use_list (scoped_use_list path: (_) @module list: (use_list (identifier) @item)) @import)))))

; 타입을 적은 이름 — lang.json new_assign: 이름을 정한 자리(@bound)가 그 함수 안에서 모두 같은 타입을 적은 것일 때만 `x.f()` 를 그 타입 메서드로 잇는다.
; 매개변수 `x: Foo` · `x: &Foo` · `x: &mut Foo` · `x: Foo<T>` 와 `let x: Foo`. 타입 이름 하나만 잡는다(경로 `a::Foo` · `Option<Foo>` 의 Foo · impl · dyn 은 모르는 정함).
(parameter pattern: (identifier) @name type: (type_identifier) @type) @made
(parameter pattern: (identifier) @name type: (generic_type type: (type_identifier) @type)) @made
(parameter pattern: (identifier) @name type: (reference_type type: (type_identifier) @type)) @made
(parameter pattern: (identifier) @name type: (reference_type type: (generic_type type: (type_identifier) @type))) @made
(let_declaration pattern: (identifier) @name type: (type_identifier) @type) @made
(let_declaration pattern: (identifier) @name type: (generic_type type: (type_identifier) @type)) @made
(let_declaration pattern: (identifier) @name type: (reference_type type: (type_identifier) @type)) @made
(let_declaration pattern: (identifier) @name type: (reference_type type: (generic_type type: (type_identifier) @type))) @made
; 이름을 정하는 모든 자리(구조 풀기 · 매개변수 · 클로저 매개변수 · if let / while let · for · match 갈래 · let else) — 하나라도 다른 정함이 섞이면 잇지 않는다
(let_declaration pattern: (_) @bound)
(parameter pattern: (_) @bound)
(closure_parameters) @bound
(let_condition pattern: (_) @bound)
(for_expression pattern: (_) @bound)
(match_pattern . (_) @bound)

; 값의 이름(찾기에만 나열 — @def.value): const · static(impl · trait 안까지), enum 의 갈래. 닫힘을 담았으면 함수다(lang.json func_values)
(const_item name: (identifier) @name value: (_)? @from) @def.value
(static_item name: (identifier) @name value: (_)? @from) @def.value
(enum_variant name: (identifier) @name) @def.value
; 값의 이름 끝
