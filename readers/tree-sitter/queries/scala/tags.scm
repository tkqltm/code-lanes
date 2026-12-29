; 꾸러미
(package_clause name: (package_identifier) @name) @package

; 정의 — object 도 이름으로 부르는 담는 곳(Foo.bar)이라 클래스로 둔다. object 는 `new Foo` 가 닿는 클래스가 아니라 @twin(lang.json new_scoped_unique)
(class_definition name: (identifier) @name) @def.class
(class_definition name: (identifier) @name extend: (extends_clause type: [(type_identifier) (stable_type_identifier)] @base)) @def.class
(class_definition name: (identifier) @name extend: (extends_clause type: (generic_type type: [(type_identifier) (stable_type_identifier)] @base))) @def.class
(object_definition name: (identifier) @name) @def.class @twin
(object_definition name: (identifier) @name extend: (extends_clause type: [(type_identifier) (stable_type_identifier)] @base)) @def.class @twin
(object_definition name: (identifier) @name extend: (extends_clause type: (generic_type type: [(type_identifier) (stable_type_identifier)] @base))) @def.class @twin
(trait_definition name: (identifier) @name) @def.interface
(trait_definition name: (identifier) @name extend: (extends_clause type: [(type_identifier) (stable_type_identifier)] @base)) @def.interface
(trait_definition name: (identifier) @name extend: (extends_clause type: (generic_type type: [(type_identifier) (stable_type_identifier)] @base))) @def.interface
(enum_definition name: (identifier) @name) @def.class
(function_definition name: (identifier) @name) @def.function
(function_declaration name: (identifier) @name) @def.function

; 부름 — 큰 글자로 시작하는 맨 부름은 만들기(case class · companion apply)
((call_expression function: (identifier) @name) @call (#match? @name "^[a-z_]"))
((call_expression function: (identifier) @name) @new (#match? @name "^[A-Z]"))
(call_expression function: (generic_function function: (identifier) @name)) @call
(call_expression function: (field_expression value: (_) @recv field: (identifier) @name)) @call
(call_expression function: (generic_function function: (field_expression value: (_) @recv field: (identifier) @name))) @call
; 괄호 없는 부름 obj.size · 가운데 놓는 부름 a op b (값 필드는 정의가 아니라 잇지 않는다)
(field_expression value: (_) @recv field: (identifier) @name) @call
(infix_expression left: (_) @recv operator: (identifier) @name) @call
(instance_expression [(type_identifier) (stable_type_identifier)] @name) @new
(instance_expression (generic_type type: [(type_identifier) (stable_type_identifier)] @name)) @new

; 변수 타입 — x: Foo · val x = Foo(…) · val x = new Foo
(val_definition pattern: (identifier) @name type: [(type_identifier) (stable_type_identifier)] @type) @var
(val_definition pattern: (identifier) @name type: (generic_type type: [(type_identifier) (stable_type_identifier)] @type)) @var
(var_definition pattern: (identifier) @name type: [(type_identifier) (stable_type_identifier)] @type) @var
(var_definition pattern: (identifier) @name type: (generic_type type: [(type_identifier) (stable_type_identifier)] @type)) @var
(parameter name: (identifier) @name type: [(type_identifier) (stable_type_identifier)] @type) @var
(parameter name: (identifier) @name type: (generic_type type: [(type_identifier) (stable_type_identifier)] @type)) @var
(class_parameter name: (identifier) @name type: [(type_identifier) (stable_type_identifier)] @type) @var
(class_parameter name: (identifier) @name type: (generic_type type: [(type_identifier) (stable_type_identifier)] @type)) @var
((val_definition pattern: (identifier) @name !type value: (call_expression function: (identifier) @type)) @var (#match? @type "^[A-Z]"))
(val_definition pattern: (identifier) @name !type value: (instance_expression [(type_identifier) (stable_type_identifier)] @type)) @var
(val_definition pattern: (identifier) @name !type value: (instance_expression (generic_type type: [(type_identifier) (stable_type_identifier)] @type))) @var

; 가져오기 — 문법이 import 경로(a.b.c)를 조각 노드로만 준다. 조각마다 한 매치로 잡고, lang.json join 이 같은 @import 노드의 조각을 "." 로 잇는다.
; import a.b.C · import a.b._ · import a.b.{C, D, _}
(import_declaration (identifier) @module) @import
(import_declaration (namespace_wildcard) @open) @import
(import_declaration (namespace_selectors (identifier) @item)) @import
; 고른 이름마다 a.b.C 로도 따로 — 클래스 · object 파일로 가는 가져오기 줄과 그 이름(C.f() · new C)
(import_declaration (identifier) @module (namespace_selectors (identifier) @module @import))
(import_declaration (namespace_selectors (namespace_wildcard) @open)) @import
; import a.b.{D => E} · import a.b.D as E(Scala 3) — 바꾼 이름마다 따로: 경로에 D 를 잇고 E 가 별칭
(import_declaration (identifier) @module (namespace_selectors (arrow_renamed_identifier name: (identifier) @module alias: (identifier) @alias) @import))
(import_declaration (identifier) @module (as_renamed_identifier name: (identifier) @module alias: (identifier) @alias) @import)

; 타입으로 증명하기(lang.json prove) — 첫 매개변수 목록의 수 · 반환형
(function_definition name: (identifier) @name . (parameters) @args) @def.function
(function_definition name: (identifier) @name . (type_parameters) . (parameters) @args) @def.function
(function_declaration name: (identifier) @name . (parameters) @args) @def.function
(function_declaration name: (identifier) @name . (type_parameters) . (parameters) @args) @def.function
(function_definition name: (identifier) @name return_type: [(type_identifier) (stable_type_identifier) (generic_type)] @ret) @def.function
(function_declaration name: (identifier) @name return_type: [(type_identifier) (stable_type_identifier) (generic_type)] @ret) @def.function
((call_expression function: (identifier) @name arguments: (arguments) @args) @call (#match? @name "^[a-z_]"))
((call_expression function: (identifier) @name arguments: [(block) (case_block)] @arg) @call (#match? @name "^[a-z_]"))
(call_expression function: (generic_function function: (identifier) @name) arguments: (arguments) @args) @call
(call_expression function: (field_expression value: (_) @recv field: (identifier) @name) arguments: (arguments) @args) @call
(call_expression function: (field_expression value: (_) @recv field: (identifier) @name) arguments: [(block) (case_block)] @arg) @call
(call_expression function: (generic_function function: (field_expression value: (_) @recv field: (identifier) @name)) arguments: (arguments) @args) @call
(call_expression function: (generic_function function: (field_expression value: (_) @recv field: (identifier) @name)) arguments: [(block) (case_block)] @arg) @call
; 이름을 정하는 모든 자리 — 놓치면 바깥 것(필드)으로 보아 틀린 선이 되니 넉넉히
(val_definition pattern: (_) @local)
(val_definition pattern: (identifier) @name type: [(type_identifier) (stable_type_identifier) (generic_type)] @type) @local
(val_definition pattern: (identifier) @name !type value: (_) @from) @local
(var_definition pattern: (_) @local)
(var_definition pattern: (identifier) @name type: [(type_identifier) (stable_type_identifier) (generic_type)] @type) @local
(var_definition pattern: (identifier) @name !type value: (_) @from) @local
(parameter name: (identifier) @name) @local
(parameter name: (identifier) @name type: [(type_identifier) (stable_type_identifier) (generic_type)] @type) @local
(binding name: (_) @name) @local
(binding name: (identifier) @name type: [(type_identifier) (stable_type_identifier) (generic_type)] @type) @local
(lambda_expression parameters: (identifier) @name) @local
(lambda_expression parameters: (_) @local)
(case_clause pattern: (_) @local)
(typed_pattern pattern: (identifier) @name type: [(type_identifier) (stable_type_identifier) (generic_type)] @type) @local
(enumerator . (_) @local)
(self_type (identifier) @name) @local
; 필드 — val · var 와 클래스 매개변수
; (val_definition · var_definition 만 `pattern:` 을 갖는다. 종류를 적으면 질의 짓는 시간이 는다)
(template_body (_ pattern: (_) @member))
(template_body (_ pattern: (identifier) @name type: (_) @type) @member)
(template_body (_ pattern: (identifier) @name !type value: (_) @from) @member)
(val_declaration name: (identifier) @name) @member
(val_declaration name: (identifier) @name type: [(type_identifier) (stable_type_identifier) (generic_type)] @type) @member
(var_declaration name: (identifier) @name) @member
(var_declaration name: (identifier) @name type: [(type_identifier) (stable_type_identifier) (generic_type)] @type) @member
(class_parameter name: (identifier) @name) @member
(class_parameter name: (identifier) @name type: [(type_identifier) (stable_type_identifier) (generic_type)] @type) @member
(type_parameters name: (identifier) @tparam)
; 이름 없는 클래스 몸(`new Foo { … }`)의 this 는 바깥 클래스가 아니다
(instance_expression (template_body) @blur)

; 값의 이름(찾기에만 나열 — @def.value): object · package object · 맨 위의 val · var, enum 의 경우, type. 함수 글을 담은 val 은 함수다(@def.held)
(compilation_unit [(val_definition pattern: (identifier) @name) (var_definition pattern: (identifier) @name)] @def.value)
(object_definition body: (template_body [(val_definition pattern: (identifier) @name) (var_definition pattern: (identifier) @name)] @def.value))
(package_object body: (template_body [(val_definition pattern: (identifier) @name) (var_definition pattern: (identifier) @name)] @def.value))
(simple_enum_case name: (identifier) @name) @def.value
(full_enum_case name: (identifier) @name) @def.value
(type_definition name: (type_identifier) @name) @def.alias
(val_definition pattern: (identifier) @name value: [(lambda_expression) (case_block) (block . (lambda_expression) .)]) @def.held
; 값의 이름 끝
