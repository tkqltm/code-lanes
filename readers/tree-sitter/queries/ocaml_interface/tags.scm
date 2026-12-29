; 정의 — 몸 없는 선언
(value_specification (value_name) @name) @def.proto
(external (value_name) @name) @def.proto
(type_definition (type_binding name: (type_constructor) @name) @def.type)
(module_definition (module_binding (module_name) @name module_type: (signature)) @def.module @listed)
; module X : S · module X : module type of Y · module X : S with … — sig 가 아닌 모듈 타입을 단 모듈 선언. 범위는 이름 쪽만(안에 든 정의의 담는 곳이 바뀌지 않게). 찾기에도 모듈로 나열한다
(module_definition (module_binding (module_name) @name @def.module @listed module_type: [(module_type_path) (module_type_of) (module_type_constraint)]))
; module X := Y · module X = Y — 다른 모듈로 바꿔 묶은 이름(아래 가져오기도 겸한다). 찾기가 이름을 나열하도록 이름 자리만 @listed 모듈로 단다
(module_definition (module_binding (module_name) @name @def.module @listed body: [(module_path) (extended_module_path)]))
(module_type_definition (module_type_name) @name) @def.interface
(class_definition (class_binding (class_name) @name) @def.class)
(class_type_definition (class_type_binding (class_type_name) @name) @def.class)

; 가져오기 — open · include 는 이름을 연다
(open_module_signature module: (extended_module_path) @module @open) @import
; include M.S · include module type of M — M 에 기댄다(이름은 이 인터페이스 것이 되니 열지 않는다)
(include_module_type module_type: (module_type_path (extended_module_path . (module_name) @module))) @import
(include_module_type module_type: (module_type_of module: [(module_path) (extended_module_path)] @module)) @import
; module S = Store
(module_binding (module_name) @alias body: [(module_path) (extended_module_path)] @module) @import

; 값의 이름(찾기에만 나열 — @def.value): 생성자(예외까지)
(constructor_declaration . (constructor_name) @name) @def.value
; 값의 이름 끝
