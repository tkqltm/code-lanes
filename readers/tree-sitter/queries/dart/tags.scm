; 정의 — class · mixin · enum · extension type 은 담는 곳, extension 은 그 타입 아래(@scope)
(class_declaration name: (identifier) @name) @def.class
(class_declaration name: (identifier) @name superclass: (superclass type: (type) @base)) @def.class
(class_declaration name: (identifier) @name superclass: (superclass (mixins (type) @base))) @def.class
(class_declaration name: (identifier) @name interfaces: (interfaces (type) @base.iface)) @def.class
(mixin_declaration name: (identifier) @name) @def.class
(mixin_declaration name: (identifier) @name (type) @base) @def.class
(enum_declaration name: (identifier) @name) @def.class
(extension_type_declaration name: (extension_type_name (identifier) @name)) @def.class
(extension_declaration class: (type) @name) @scope
(function_declaration signature: (function_signature name: (identifier) @name)) @def.function
(method_declaration signature: (method_signature (function_signature name: (identifier) @name))) @def.method
(declaration (function_signature name: (identifier) @name)) @def.method
; 이름 붙은 생성자 Foo.named() · factory Foo.make()
(method_declaration signature: (method_signature (constructor_signature name: (identifier) "." name: (identifier) @name))) @def.method
(method_declaration signature: (method_signature (factory_constructor_signature name: (identifier) "." name: (identifier) @name))) @def.method
(type_alias . (type_identifier) @name) @def.type
; 이름 붙은 extension X on T — 이름은 형으로. 범위는 이름 쪽만(extension 안 메서드의 담는 곳이 확장한 형에서 바뀌지 않게). 이름 없는 `extension on T` 는 이름이 없다
(extension_declaration name: (identifier) @name @def.type)
; setter — `x.value = v` 로 쓰는 이름(맨 위 · 클래스 안 · extension 안). getter 는 부르는 것이 아니라(`x.value`) 읽는 값이라 정의로 읽지 않는다 — 읽으면 `x.to(…)` 같은 부름이 getter 로 잘못 간다
[(setter_declaration signature: (setter_signature name: (identifier) @name)) (external_setter_declaration signature: (setter_signature name: (identifier) @name))] @def.function
(method_declaration signature: (method_signature (setter_signature name: (identifier) @name))) @def.method
(declaration (setter_signature name: (identifier) @name)) @def.method
; 이름 없는 생성자 Foo(…) { … } · Foo(…); · const Foo(…) — 클래스 이름과 같은 이름의 메서드. Foo.named(…) 는 점 뒤 이름이라 여기서 읽지 않는다(factory 만 위에서 읽는다 — 읽으면 named 라는 이름의 다른 부름이 생성자로 후보에 올랐다)
(method_declaration signature: (method_signature [(constructor_signature . (identifier) @name . (formal_parameter_list)) (factory_constructor_signature . (identifier) @name . (formal_parameter_list))])) @def.method
(declaration [(constructor_signature . (identifier) @name . (formal_parameter_list)) (constant_constructor_signature . (identifier) @name . (formal_parameter_list))]) @def.method

; 부름 — Foo() 도 부름(클래스 과녁)
(call_expression function: (identifier) @name) @call
(call_expression function: (member_expression object: _ @recv property: (identifier) @name)) @call
(call_expression function: (null_aware_member_expression object: _ @recv property: (identifier) @name)) @call
(cascade . (identifier) @recv (cascade_section (cascade_call_expression property: (identifier) @name) @call))
(new_expression type: (type) @name) @new
(const_object_expression type: (type) @name) @new

; 변수 타입
(initialized_variable_declaration (type) @type name: (identifier) @name) @var
(initialized_variable_declaration name: (identifier) @name value: (call_expression function: (identifier) @type) (#match? @type "^[A-Z]")) @var
(initialized_variable_declaration name: (identifier) @name value: [(new_expression type: (type) @type) (const_object_expression type: (type) @type)]) @var
(declaration (type) @type (initialized_identifier_list (initialized_identifier name: (identifier) @name))) @var
(declaration (type) @type (identifier_list (identifier) @name)) @var
(top_level_variable_declaration (type) @type (initialized_identifier_list (initialized_identifier name: (identifier) @name))) @var
(initialized_identifier name: (identifier) @name value: (call_expression function: (identifier) @type) (#match? @type "^[A-Z]")) @var
(formal_parameter (type) @type name: (identifier) @name) @var

; 가져오기 — 앞 붙이지 않은 import 는 그 파일 이름을 다 연다(@open — 파일 이름이 받는 쪽 별칭이 되지 않게), show 는 고른 이름, as 는 별칭.
; package:<이름>/ 은 그 꾸러미 lib/ 인데 꾸러미 이름을 몰라 밖으로 본다(dart: 도 밖).
((import_specification !alias uri: [(configurable_uri . (uri) @path @open) (uri) @path @open]) @import (#not-match? @import "\\sshow\\s"))
(import_specification !alias uri: [(configurable_uri . (uri) @path) (uri) @path] (combinator "show" (identifier)+ @item)) @import
(import_specification uri: [(configurable_uri . (uri) @path) (uri) @path] alias: (identifier) @alias) @import
; export — 다시 내보내기(show 없으면 다), part · part of — 한 라이브러리라 서로 다 보인다
; hide 가 달린 것은 @export 를 달지 않는다 — 감춘 이름까지 넘어간 것으로 보일 수 있어, 바로 연 파일로만 둔다
((library_export uri: (configurable_uri . (uri) @path) @open) @import @export (#not-match? @import "\\s(show|hide)\\s"))
((library_export uri: (configurable_uri . (uri) @path) @open) @import (#match? @import "\\shide\\s"))
((library_export uri: (configurable_uri . (uri) @path) (combinator "show" (identifier)+ @item)) @import @export)
; 감춘 이름은 이 파일에서 연 파일의 것이 아니다 — 타입으로 증명하지 않는다
(combinator "hide" (identifier) @tparam)
(part_directive uri: (uri) @path @open) @import @export
(part_of_directive (uri) @path @open) @import

; 만든 값 대입(lang.json new_assign) — `final x = Foo(…);` · `var x = new Foo();` · `const x = Foo()` · `late final x = Foo()`: 적어 둔 타입 없이(키워드가 이름 바로 앞)
(initialized_variable_declaration ["final" "var" "const"] . name: (identifier) @name value: (call_expression function: (identifier) @type) (#match? @type "^[A-Z]")) @made
(initialized_variable_declaration ["final" "var" "const"] . name: (identifier) @name value: [(new_expression type: (type) @type) (const_object_expression type: (type) @type)]) @made
; 변수 이름을 정하는 모든 자리 — 놓치면 틀린 선이 되니 넉넉히(선언 · 필드 · 매개변수 · for · catch · 패턴 · 다시 대입. `x.y = …` · `x[0] = …` 는 x 를 다시 정하지 않는다)
(initialized_variable_declaration name: (identifier) @bound)
(initialized_identifier name: (identifier) @bound)
(static_final_declaration name: (identifier) @bound)
(identifier_list (identifier) @bound)
(formal_parameter_list) @bound
(for_statement name: (identifier) @bound)
(catch_clause (identifier) @bound)
(variable_pattern name: (identifier) @bound)
(pattern_variable_declaration) @bound
(assignable_expression . (identifier) @bound .)

; 타입으로 증명하기(lang.json prove) — 반환형
(function_declaration signature: (function_signature return_type: (type) @ret name: (identifier) @name)) @def.function
(method_declaration signature: (method_signature (function_signature return_type: (type) @ret name: (identifier) @name))) @def.method
(declaration (function_signature return_type: (type) @ret name: (identifier) @name)) @def.method
; 이름을 정하는 모든 자리 — 놓치면 바깥 것(필드)으로 보아 틀린 선이 되니 넉넉히
(initialized_variable_declaration name: (identifier) @name) @local
(initialized_variable_declaration (type) @type name: (identifier) @name) @local
(initialized_variable_declaration ["final" "var" "const" "late"] . name: (identifier) @name . "=" . value: (_) @from) @local
(local_variable_declaration (initialized_variable_declaration (identifier) @name) @local)
(initialized_identifier name: (identifier) @name) @local
(static_final_declaration name: (identifier) @name) @local
(formal_parameter) @local
(formal_parameter (type) @type name: (identifier) @name) @local
(for_statement name: (identifier) @name) @local
(for_statement (type) @type name: (identifier) @name) @local
(catch_clause) @local
(variable_pattern name: (identifier) @name) @local
(pattern_variable_declaration) @local
(local_function_declaration (function_signature name: (identifier) @name)) @local
; `is` 뒤에는 타입이 좁혀진다 — 모르는 것으로
(type_test_expression . (identifier) @name) @local
; 필드 · getter · 맨 위 변수
(declaration (initialized_identifier_list (initialized_identifier name: (identifier) @name))) @member
(declaration (type) @type (initialized_identifier_list (initialized_identifier name: (identifier) @name))) @member
(declaration ["final" "var" "late" "static" "covariant"] . (initialized_identifier_list (initialized_identifier name: (identifier) @name . "=" . value: (_) @from))) @member
(declaration (static_final_declaration_list (static_final_declaration name: (identifier) @name))) @member
(declaration (type) @type (static_final_declaration_list (static_final_declaration name: (identifier) @name))) @member
(declaration ["final" "const" "static"] . (static_final_declaration_list (static_final_declaration name: (identifier) @name . "=" . value: (_) @from))) @member
(declaration (identifier_list (identifier) @name)) @member
(declaration (type) @type (identifier_list (identifier) @name)) @member
(method_signature (getter_signature name: (identifier) @name)) @member
(method_signature (getter_signature return_type: (type) @type name: (identifier) @name)) @member
(declaration (getter_signature name: (identifier) @name)) @member
(declaration (getter_signature return_type: (type) @type name: (identifier) @name)) @member
(enum_entry name: (identifier) @name) @member
(top_level_variable_declaration (initialized_identifier_list (initialized_identifier name: (identifier) @name))) @member
(top_level_variable_declaration (type) @type (initialized_identifier_list (initialized_identifier name: (identifier) @name))) @member
(top_level_variable_declaration (static_final_declaration_list (static_final_declaration name: (identifier) @name))) @member
(top_level_variable_declaration (type) @type (static_final_declaration_list (static_final_declaration name: (identifier) @name))) @member
(top_level_variable_declaration !type (static_final_declaration_list (static_final_declaration name: (identifier) @name . "=" . value: (_) @from))) @member
(top_level_variable_declaration !type (initialized_identifier_list (initialized_identifier name: (identifier) @name . "=" . value: (_) @from))) @member
(type_parameter name: (type_identifier) @tparam)

; 값의 이름(찾기에만 나열 — @def.value): 맨 위 변수, 클래스의 static 변수, enum 의 원소, 옛 꼴 typedef. 함수 글이나 그것을 받은 부름을 담았으면 함수다(lang.json func_values)
(top_level_variable_declaration (static_final_declaration_list (static_final_declaration name: (identifier) @name value: (_)? @from) @def.value))
(top_level_variable_declaration (initialized_identifier_list (initialized_identifier name: (identifier) @name value: (_)? @from) @def.value))
(declaration "static" (static_final_declaration_list (static_final_declaration name: (identifier) @name value: (_)? @from) @def.value))
(declaration "static" (initialized_identifier_list (initialized_identifier name: (identifier) @name value: (_)? @from) @def.value))
(enum_entry name: (identifier) @name) @def.value
[(type_alias (type) . (type_identifier) @name . (formal_parameter_list)) (type_alias "typedef" . (type_identifier) @name)] @def.alias
; 값의 이름 끝
