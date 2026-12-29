; 정의 — class · struct · enum · actor 는 담는 곳, extension 은 담는 곳만(@scope)
(class_declaration declaration_kind: ["class" "struct" "enum" "actor"] name: (type_identifier) @name) @def.class
(class_declaration declaration_kind: ["class" "struct" "enum" "actor"] name: (type_identifier) @name (inheritance_specifier inherits_from: (user_type) @base)) @def.class
(protocol_declaration name: (type_identifier) @name) @def.interface
(protocol_declaration name: (type_identifier) @name (inheritance_specifier inherits_from: (user_type) @base)) @def.interface
(class_declaration declaration_kind: "extension" name: (user_type) @name) @scope
; 매개변수는 함수 노드의 바로 아래 자식이고 기본값은 그 뒤 `= 값` 이다(@args — 인자 수, prove)
(function_declaration name: (simple_identifier) @name) @def.function @args
(protocol_function_declaration name: (simple_identifier) @name) @def.method @args
(init_declaration name: "init" @name) @def.method @args
(typealias_declaration name: (type_identifier) @name) @def.type

; 부름 — Foo() 도 부름(클래스 과녁), a.b.f() 의 a.b 가 받는 쪽
(call_expression (simple_identifier) @name (call_suffix)) @call
(call_expression (_ target: (_) @recv suffix: (_ suffix: (simple_identifier) @name)) (call_suffix)) @call
(constructor_expression constructed_type: (user_type) @name) @new

; 변수 타입 — let x: Foo · let x = Foo() · 매개변수 x: Foo
; (이 문법은 타입 자리를 type: 로 적어 두고 실제로는 name: 으로 달아서, 필드 없이 쓴다)
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name) (type_annotation (user_type) @type)) @var
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name) (type_annotation (optional_type (user_type) @type))) @var
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name) value: (call_expression (simple_identifier) @type (call_suffix)) (#match? @type "^[A-Z]")) @var
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name) value: (constructor_expression constructed_type: (user_type) @type)) @var
(parameter name: (simple_identifier) @name (user_type) @type) @var
(parameter name: (simple_identifier) @name (optional_type (user_type) @type)) @var

; 가져오기 — 모듈(저장소 밖 · 타깃 통째)이라 파일로 풀지 않는다
(import_declaration (identifier) @module) @import

; 만든 값 대입(lang.json new_assign) — `let x = Foo(…)` · `var x = Foo()`: 적어 둔 타입 없이(`=` 이 이름 바로 뒤) 대문자로 시작하는 이름을 부른 값. 타입을 아는 변수는 위 @var 가 맡는다
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name) . "=" value: (call_expression . (simple_identifier) @type . (call_suffix)) (#match? @type "^[A-Z]")) @made
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name) . "=" value: (constructor_expression constructed_type: (user_type . (type_identifier) @type .))) @made
; 변수 이름을 정하는 모든 자리 — 놓치면 틀린 선이 되니 넉넉히(패턴 · 매개변수 · 클로저 매개변수 · if/guard/while let · 다시 대입)
(pattern) @bound
(parameter) @bound
(lambda_parameter) @bound
(lambda_function_type) @bound
(_ bound_identifier: (simple_identifier) @bound)
(assignment target: (directly_assignable_expression) @bound)

; 타입으로 증명하기(lang.json prove). 반환형과 `f(a) { … }` 의 바깥 클로저는 코드가 읽는다(extract/typed.rs arrow_ret · trailing).
; 이 문법은 부모 종류와 필드를 다 적은 패턴 하나가 질의 짓는 시간을 0.1초씩 늘린다 — 필드 이름으로 가려지는 자리는 종류를 `_` 로 둔다
; 괄호 안의 것과 뒤따르는 클로저를 함께 센다
(call_expression (simple_identifier) @name (call_suffix (value_arguments) @args) @args) @call
(call_expression (simple_identifier) @name (call_suffix . (lambda_literal)) @args) @call
(call_expression (_ target: (_) @recv suffix: (_ suffix: (simple_identifier) @name)) (call_suffix (value_arguments) @args) @args) @call
(call_expression (_ target: (_) @recv suffix: (_ suffix: (simple_identifier) @name)) (call_suffix . (lambda_literal)) @args) @call
; 이름을 정하는 모든 자리 — 놓치면 바깥 것으로 보아 틀린 선이 되니 넉넉히
(pattern) @local
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name) (type_annotation (_) @type)) @local
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name .) . "=" . value: (_) @from) @local
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name .) . "=" . value: (as_expression (_) @type .)) @local
(parameter name: (simple_identifier) @name) @local
(parameter name: (simple_identifier) @name (_) @type .) @local
(lambda_parameter) @local
(lambda_parameter name: (simple_identifier) @name (_) @type .) @local
(capture_list_item) @local
(_ bound_identifier: (simple_identifier) @name) @local
(_ bound_identifier: (simple_identifier) @name . "=" . condition: (_) @from) @local
(_ bound_identifier: (simple_identifier) @name . "=" . condition: (as_expression (_) @type .)) @local
(if_statement bound_identifier: (simple_identifier) @name @from . ["," "{"]) @local
(guard_statement bound_identifier: (simple_identifier) @name @from . ["," (else)]) @local
(assignment target: (directly_assignable_expression . (simple_identifier) .) @local)
; 필드 · 속성
(class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @member)
(class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name) (type_annotation (_) @type)) @member)
(class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name .) . "=" . value: (_) @from) @member)
(enum_class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @member)
(enum_class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name) (type_annotation (_) @type)) @member)
(enum_class_body (property_declaration name: (pattern bound_identifier: (simple_identifier) @name .) . "=" . value: (_) @from) @member)
(protocol_property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @member
(protocol_property_declaration name: (pattern bound_identifier: (simple_identifier) @name) (type_annotation (_) @type)) @member
(type_parameter . (type_identifier) @tparam)
(associatedtype_declaration name: (type_identifier) @tparam)

; 값의 이름(찾기에만 나열 — @def.value): 맨 위 let · var, static · class 속성, enum 의 경우. 닫힘을 담은 속성은 함수다(@def.held)
(source_file (property_declaration name: (pattern bound_identifier: (simple_identifier) @name)) @def.value)
(class_body (property_declaration (modifiers (property_modifier) @_s) name: (pattern bound_identifier: (simple_identifier) @name)) @def.value (#any-of? @_s "static" "class"))
(enum_class_body (property_declaration (modifiers (property_modifier) @_s) name: (pattern bound_identifier: (simple_identifier) @name)) @def.value (#any-of? @_s "static" "class"))
(enum_entry name: (simple_identifier) @name) @def.value
(property_declaration name: (pattern bound_identifier: (simple_identifier) @name) value: (lambda_literal) @from) @def.held
; 값의 이름 끝
