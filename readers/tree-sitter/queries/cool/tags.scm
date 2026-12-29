; COOL(Classroom Object-Oriented Language). 가져오기가 없다 — 모든 클래스가 한 프로그램에 함께 든다.

; 정의
(class_item name: (type_identifier) @name) @def.class
(class_item name: (type_identifier) @name inherits: [(type_identifier) (primitive_type)] @base) @def.class
(method_declaration name: (identifier) @name parameters: (parameters) @args) @def.method

; 부름 — f(x) 는 self 의 메서드, e.f(x) 는 e 의 타입 것, e@T.f(x) 는 T 의 것(정적 부름)
(dispatch_expression !value method: (identifier) @name arguments: (arguments) @args) @call
(dispatch_expression value: [(identifier) (self)] @recv !type method: (identifier) @name arguments: (arguments) @args) @call
(dispatch_expression type: [(type_identifier) (primitive_type)] @recv.type method: (identifier) @name arguments: (arguments) @args) @call
; (new T).f() — 만든 것의 타입이 받는 쪽
(dispatch_expression value: (parenthesized_expression (new_expression type: [(type_identifier) (primitive_type)] @recv.type)) !type method: (identifier) @name arguments: (arguments) @args) @call
(dispatch_expression value: (new_expression type: [(type_identifier) (primitive_type)] @recv.type) !type method: (identifier) @name arguments: (arguments) @args) @call
(new_expression type: (type_identifier) @name) @new

; 변수 타입: 속성 · 매개변수 · let · case 갈래
(attribute_declaration name: (field_identifier) @name type: [(type_identifier) (primitive_type)] @type) @var
(parameter name: (identifier) @name type: [(type_identifier) (primitive_type)] @type) @var
(binding name: (identifier) @name type: [(type_identifier) (primitive_type)] @type) @var
(case_pattern name: (identifier) @name type: [(type_identifier) (primitive_type)] @type) @var
