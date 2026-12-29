; 꾸러미 — namespace A.B; · namespace A.B { } (파일의 첫 것)
(file_scoped_namespace_declaration name: [(identifier) (qualified_name)] @name) @package
(namespace_declaration name: [(identifier) (qualified_name)] @name) @package

; 정의
(class_declaration name: (identifier) @name) @def.class
(class_declaration name: (identifier) @name (base_list [(identifier) (qualified_name) (generic_name)] @base)) @def.class
(class_declaration name: (identifier) @name (base_list (primary_constructor_base_type type: (_) @base))) @def.class
(struct_declaration name: (identifier) @name) @def.class
(struct_declaration name: (identifier) @name (base_list [(identifier) (qualified_name) (generic_name)] @base)) @def.class
(record_declaration name: (identifier) @name) @def.class
(record_declaration name: (identifier) @name (base_list [(identifier) (qualified_name) (generic_name)] @base)) @def.class
(record_declaration name: (identifier) @name (base_list (primary_constructor_base_type type: (_) @base))) @def.class
(interface_declaration name: (identifier) @name) @def.interface
(interface_declaration name: (identifier) @name (base_list [(identifier) (qualified_name) (generic_name)] @base)) @def.interface
(enum_declaration name: (identifier) @name) @def.class
; 타입 매개변수가 붙은 정의(class Foo<T>)도 Foo 와 다른 타입이라 @twin
(class_declaration name: (identifier) @name (type_parameter_list) @twin) @def.class
(struct_declaration name: (identifier) @name (type_parameter_list) @twin) @def.class
(record_declaration name: (identifier) @name (type_parameter_list) @twin) @def.class
(interface_declaration name: (identifier) @name (type_parameter_list) @twin) @def.interface
(method_declaration name: (identifier) @name) @def.method
(constructor_declaration name: (identifier) @name) @def.method
(local_function_statement name: (identifier) @name) @def.function

; 부름
(invocation_expression function: [(identifier) (generic_name)] @name) @call
(invocation_expression function: (member_access_expression expression: _ @recv name: [(identifier) (generic_name)] @name)) @call
(invocation_expression function: (conditional_access_expression condition: _ @recv (member_binding_expression name: [(identifier) (generic_name)] @name))) @call
(object_creation_expression type: [(identifier) (qualified_name)] @name) @new
; 타입 인자가 붙은 만들기(new List<T>())는 같은 이름의 인자 없는 클래스와 다른 타입이다 — @twin (lang.json new_scoped_unique)
(object_creation_expression type: (generic_name (identifier) @name) @twin) @new

; 변수 타입 — Foo x · Foo? x · var x = new Foo() · 필드 · 속성 · 매개변수 · foreach · out Foo x
(variable_declaration type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type (variable_declarator name: (identifier) @name)) @var
(variable_declaration type: (implicit_type) (variable_declarator name: (identifier) @name (object_creation_expression type: [(identifier) (qualified_name) (generic_name)] @type))) @var
(property_declaration type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @var
(parameter type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @var
(foreach_statement type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type left: (identifier) @name) @var
(declaration_expression type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @var

; 가져오기 — using A.B; 는 이름공간을 연다 · using static A.B.C; 는 그 타입 · using X = A.B.C; 는 별칭
((using_directive !name [(identifier) (qualified_name)] @module @open) @import
  (#not-match? @import "^(global\\s+)?using\\s+(static|unsafe)\\s")
  (#not-match? @module "^(System|Microsoft)(\\.|$)"))
((using_directive !name [(identifier) (qualified_name)] @module) @import
  (#match? @import "^(global\\s+)?using\\s+static\\s"))
(using_directive name: (identifier) @alias [(identifier) (qualified_name) (generic_name)] @module) @import

; 타입으로 증명하기(lang.json prove) — 인자 수 · 반환형
(method_declaration name: (identifier) @name parameters: (parameter_list) @args) @def.method
(method_declaration returns: [(identifier) (qualified_name) (generic_name) (nullable_type)] @ret name: (identifier) @name) @def.method
(constructor_declaration name: (identifier) @name parameters: (parameter_list) @args) @def.method
(local_function_statement name: (identifier) @name parameters: (parameter_list) @args) @def.function
(local_function_statement type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @ret name: (identifier) @name) @def.function
(invocation_expression function: [(identifier) (generic_name)] @name arguments: (argument_list) @args) @call
(invocation_expression function: (member_access_expression expression: _ @recv name: [(identifier) (generic_name)] @name) arguments: (argument_list) @args) @call
(invocation_expression function: (conditional_access_expression condition: _ @recv (member_binding_expression name: [(identifier) (generic_name)] @name)) arguments: (argument_list) @args) @call
; 이름을 정하는 모든 자리 — 놓치면 바깥 것(필드)으로 보아 틀린 선이 되니 넉넉히
(variable_declarator name: (identifier) @name) @local
(variable_declaration type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type (variable_declarator name: (identifier) @name)) @local
(variable_declaration type: (implicit_type) (variable_declarator name: (identifier) @name "=" . (_) @from)) @local
(tuple_pattern) @local
(parameter name: (identifier) @name) @local
(parameter type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @local
(parameter_list name: (identifier) @name) @local
((implicit_parameter) @name) @local
(foreach_statement left: (identifier) @name) @local
(foreach_statement type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type left: (identifier) @name) @local
(catch_declaration name: (identifier) @name) @local
(catch_declaration type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @local
(declaration_pattern) @local
(declaration_pattern type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @local
(recursive_pattern name: (_) @name) @local
(var_pattern) @local
(declaration_expression name: (_) @name) @local
(declaration_expression type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @local
(from_clause name: (identifier) @name) @local
(let_clause . (identifier) @name) @local
(join_clause . (identifier) @name) @local
(join_into_clause (identifier) @name) @local
(query_expression (identifier) @name) @local
; 필드 · 속성 · record 와 클래스 머리의 매개변수
(field_declaration (variable_declaration (variable_declarator name: (identifier) @name))) @member
(field_declaration (variable_declaration type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type (variable_declarator name: (identifier) @name))) @member
(event_field_declaration (variable_declaration (variable_declarator name: (identifier) @name))) @member
(event_declaration name: (identifier) @name) @member
(enum_member_declaration name: (identifier) @name) @member
(property_declaration name: (identifier) @name) @member
(property_declaration type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @member
(class_declaration (parameter_list (parameter name: (identifier) @name) @member))
(class_declaration (parameter_list (parameter type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @member))
(struct_declaration (parameter_list (parameter name: (identifier) @name) @member))
(struct_declaration (parameter_list (parameter type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @member))
(record_declaration (parameter_list (parameter name: (identifier) @name) @member))
(record_declaration (parameter_list (parameter type: [(identifier) (qualified_name) (generic_name) (nullable_type)] @type name: (identifier) @name) @member))
(type_parameter name: (identifier) @tparam)
; 타입 매개변수가 붙은 메서드와 타입 인자를 적은 부름 — `M<T>(x)` 는 앞엣것만 부른다
(method_declaration name: (identifier) @name type_parameters: (type_parameter_list) @twin) @def.method
(invocation_expression function: (generic_name) @name @twin) @call
(invocation_expression function: (member_access_expression expression: _ @recv name: (generic_name) @name @twin)) @call
(invocation_expression function: (conditional_access_expression condition: _ @recv (member_binding_expression name: (generic_name) @name @twin))) @call

; 값의 이름(찾기에만 나열 — @def.value): const · static 필드, enum 의 원소. 람다를 담은 필드는 함수다(@def.held)
(field_declaration (modifier) @_m (variable_declaration (variable_declarator name: (identifier) @name) @def.value) (#any-of? @_m "const" "static"))
; #if 로 찢긴 클래스의 필드는 지역 선언으로 읽힌다 — public 따위가 붙으면 지역일 수 없다
(local_declaration_statement (modifier) @_a (modifier) @_m (variable_declaration (variable_declarator name: (identifier) @name) @def.value) (#any-of? @_a "public" "private" "internal" "protected") (#any-of? @_m "const" "static"))
(enum_member_declaration name: (identifier) @name) @def.value
(field_declaration (variable_declaration (variable_declarator name: (identifier) @name [(lambda_expression) (anonymous_method_expression)] @from) @def.held))
; 값의 이름 끝
