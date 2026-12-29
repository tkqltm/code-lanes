; 정의 — 맨 위 · 모듈 몸(struct)의 let 만(let … in 안 것은 가리기용 const)
(compilation_unit (value_definition (let_binding pattern: (value_name) @name) @def.function))
(structure (value_definition (let_binding pattern: (value_name) @name) @def.function))
(let_expression (value_definition (let_binding pattern: (value_name) @name) @def.const))
(external (value_name) @name) @def.function
(module_binding (module_name) @name body: (structure)) @def.module @listed
(module_binding (module_name) @name body: (functor body: (structure))) @def.module @listed
; 펑터가 만든 모듈 · 몸 없는 선언(module type 안의 module X : sig … end) — .mli 와 같게 센다. 범위는 sig 가 아니면 이름 쪽만(담는 곳이 바뀌지 않게)
(module_binding (module_name) @name @def.module @listed body: (module_application))
(module_binding (module_name) @name body: (typed_module_expression module: (structure))) @def.module @listed
(module_binding (module_name) @name module_type: (signature) !body) @def.module @listed
(module_binding (module_name) @name @def.module @listed module_type: [(module_type_path) (module_type_of) (module_type_constraint)] !body)
; module S = Store · module M = A.B.C — 별칭도 이 이름의 모듈 정의
(module_binding (module_name) @name body: [(module_path) (extended_module_path)]) @def.module @listed
(module_type_definition (module_type_name) @name) @def.interface
(type_definition (type_binding name: (type_constructor) @name) @def.type)
(class_definition (class_binding (class_name) @name) @def.class)
; obj#m 은 읽지 않는다 — 모듈 안 함수도 메서드로 세어져 unique-method 가 엉뚱한 모듈 함수로 간다

; 부름 — 이름 자리의 M.N.f 는 앞이 한정어(모듈)
(application_expression function: (value_path) @name) @call
(infix_expression operator: (rel_operator) @_op right: (value_path) @name (#eq? @_op "|>")) @call
(infix_expression left: (value_path) @name operator: (concat_operator) @_op (#eq? @_op "@@")) @call
(new_expression (class_path) @name) @new
; 가져오기와 이름 자리(open · include · 별칭 · 펑터 · let … in · 매개변수)는 질의가 아니라 나무를 한 번 걸어 읽는다(lang.json module_scopes — src/extract/ml.rs)

; 값의 이름(찾기에만 나열 — @def.value): 생성자(예외까지)
(constructor_declaration . (constructor_name) @name) @def.value
; 값의 이름 끝
