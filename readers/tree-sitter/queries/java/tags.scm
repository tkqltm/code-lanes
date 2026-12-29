; 꾸러미
(package_declaration [(identifier) (scoped_identifier)] @name) @package

; 정의
(class_declaration name: (identifier) @name) @def.class
(class_declaration name: (identifier) @name superclass: (superclass [(type_identifier) (scoped_type_identifier) (generic_type)] @base)) @def.class
; 인터페이스 부모는 @base.iface 로 따로 적는다(lang.json class_first — 상위 클래스 사슬을 먼저 본다)
(class_declaration name: (identifier) @name interfaces: (super_interfaces (type_list [(type_identifier) (scoped_type_identifier) (generic_type)] @base.iface))) @def.class
(interface_declaration name: (identifier) @name) @def.interface
(interface_declaration name: (identifier) @name (extends_interfaces (type_list [(type_identifier) (scoped_type_identifier) (generic_type)] @base.iface))) @def.interface
(enum_declaration name: (identifier) @name) @def.class
(enum_declaration name: (identifier) @name interfaces: (super_interfaces (type_list [(type_identifier) (scoped_type_identifier) (generic_type)] @base.iface))) @def.class
(record_declaration name: (identifier) @name) @def.class
(record_declaration name: (identifier) @name interfaces: (super_interfaces (type_list [(type_identifier) (scoped_type_identifier) (generic_type)] @base.iface))) @def.class
(annotation_type_declaration name: (identifier) @name) @def.interface
; private 타입은 자식 클래스가 안쪽 타입으로 물려받지 않는다(lang.json class_first)
(class_declaration (modifiers "private" @private) name: (identifier) @name) @def.class
(enum_declaration (modifiers "private" @private) name: (identifier) @name) @def.class
(record_declaration (modifiers "private" @private) name: (identifier) @name) @def.class
(interface_declaration (modifiers "private" @private) name: (identifier) @name) @def.interface
; 반환형을 @ret 로(lang.json return_type — 부름 결과를 거치는 받는 쪽을 반환형으로 푼다). 매개변수 목록을 @args 로(겹이름 고르기 — 가변 인자 String... xs 는 lang.json arity.rest_kinds)
(method_declaration type: (_) @ret name: (identifier) @name parameters: (formal_parameters) @args) @def.method
(constructor_declaration name: (identifier) @name parameters: (formal_parameters) @args) @def.method
; @interface 의 원소(`String key() default "";`)는 인자 없는 메서드다 — `ann.key()` 가 닿는 곳. ")" 는 이름 있는 자식이 없어 인자 0 개로 센다.
; 애너테이션 타입의 값으로만 부르므로 받는 쪽 타입을 모르는 부름의 후보에는 넣지 않는다(@def.element — value · id 처럼 흔한 이름이 엉뚱한 부름을 받는다)
(annotation_type_element_declaration type: (_) @ret name: (identifier) @name ")" @args) @def.element

; 부름
(method_invocation !object name: (identifier) @name arguments: (argument_list) @args) @call
(method_invocation object: (_) @recv name: (identifier) @name arguments: (argument_list) @args) @call
(object_creation_expression type: [(type_identifier) (scoped_type_identifier)] @name) @new
(object_creation_expression type: (generic_type [(type_identifier) (scoped_type_identifier)] @name)) @new
(method_reference . [(identifier) (type_identifier) (field_access) (scoped_type_identifier)] @recv . (identifier) @name) @call

; 변수 타입
(local_variable_declaration type: [(type_identifier) (scoped_type_identifier) (generic_type)] @type declarator: (variable_declarator name: (identifier) @name)) @var
(field_declaration type: [(type_identifier) (scoped_type_identifier) (generic_type)] @type declarator: (variable_declarator name: (identifier) @name)) @var
(formal_parameter type: [(type_identifier) (scoped_type_identifier) (generic_type)] @type name: (identifier) @name) @var
(enhanced_for_statement type: [(type_identifier) (scoped_type_identifier) (generic_type)] @type name: (identifier) @name) @var
(local_variable_declaration type: (type_identifier) @_v declarator: (variable_declarator name: (identifier) @name value: (object_creation_expression type: [(type_identifier) (scoped_type_identifier) (generic_type)] @type)) (#eq? @_v "var")) @var

; 가져오기 — static 은 마지막 조각이 고른 이름
(import_declaration [(identifier) (scoped_identifier)] @module) @import
(import_declaration "static" (scoped_identifier scope: (_) @module name: (identifier) @item)) @import
(import_declaration (scoped_identifier) @module (asterisk) @open) @import

; 값 이름(@value) — 이름을 정하는 모든 자리(지역 변수 · 필드 · 매개변수 · 람다 매개변수 · catch · 확장 for · 자원 · 패턴).
; 타입을 적은 선언(@var)의 수와 같아야 그 이름의 타입이 파일 어디서나 한 가지다(lang.json bare_local)
(variable_declarator name: (identifier) @name) @value
(formal_parameter name: (identifier) @name) @value
(spread_parameter (variable_declarator name: (identifier) @name)) @value
(inferred_parameters (identifier) @name) @value
(lambda_expression parameters: (identifier) @name) @value
(catch_formal_parameter name: (identifier) @name) @value
(enhanced_for_statement name: (identifier) @name) @value
(resource name: (identifier) @name) @value
(receiver_parameter (identifier) @name) @value

; 값의 이름(찾기에만 나열 — @def.value): static 필드 · 인터페이스의 상수 · enum 의 원소. 람다를 담은 필드는 함수다(@def.held)
(field_declaration (modifiers "static") declarator: (variable_declarator name: (identifier) @name) @def.value)
(constant_declaration declarator: (variable_declarator name: (identifier) @name) @def.value)
(enum_constant name: (identifier) @name) @def.value
(field_declaration declarator: (variable_declarator name: (identifier) @name value: (lambda_expression) @from) @def.held)
(constant_declaration declarator: (variable_declarator name: (identifier) @name value: (lambda_expression) @from) @def.held)
; 값의 이름 끝
