; Ada — 명세(.ads)의 꾸러미만 모듈 정의다. 몸(.adb)의 꾸러미는 정의도 담는 곳도 아니다:
;   둘 다 정의면 with 가 두 파일을 가리켜 줄이 나지 않고, 몸이 담는 곳이면 Pkg.F 가 명세 · 몸 두 곳이 되어 후보로만 남는다.
; 명세의 부프로그램 선언은 원형(proto), 몸은 함수 — 원형으로 찾은 부름은 몸이 한 파일에만 있으면 그리로 간다.

; 꾸러미
(package_declaration name: (_) @name) @def.module @listed
(generic_instantiation "package" name: (_) @name) @def.module @listed

; 부프로그램 — 매개변수 수(덮어쓰기 고르기): 이름 노드(셀 자식 없음 = 0)와 formal_part 를 @args 로 단다(lang.json arity: 묶음 B, C : T 는 이름 수, := 는 기본값)
(subprogram_declaration [(procedure_specification name: (_) @name @args (formal_part)? @args) (function_specification name: (_) @name @args (formal_part)? @args)]) @def.proto
(generic_subprogram_declaration [(procedure_specification name: (_) @name @args (formal_part)? @args) (function_specification name: (_) @name @args (formal_part)? @args)]) @def.proto
(subprogram_body [(procedure_specification name: (_) @name @args (formal_part)? @args) (function_specification name: (_) @name @args (formal_part)? @args)]) @def.function
(expression_function_declaration (function_specification name: (_) @name @args (formal_part)? @args)) @def.function
(null_procedure_declaration (procedure_specification name: (_) @name @args (formal_part)? @args)) @def.function
(subprogram_renaming_declaration [(procedure_specification name: (_) @name @args (formal_part)? @args) (function_specification name: (_) @name @args (formal_part)? @args)] callable_entity_name: (identifier)? @renamed) @def.function @renaming
(entry_declaration entry_name: (identifier) @name) @def.proto
(entry_body (identifier) @name) @def.function

; 타입 — 부를 수 없는 정의(타입 바꾸기 T (X) · 배열 A (I) 가 부름 꼴이라 잇지 않게)
(full_type_declaration . (identifier) @name) @def.type
(private_type_declaration . (identifier) @name) @def.type
(private_extension_declaration . (identifier) @name) @def.type
(incomplete_type_declaration . (identifier) @name) @def.type
(subtype_declaration . (identifier) @name) @def.type
(task_type_declaration . (identifier) @name) @def.type
(protected_type_declaration . (identifier) @name) @def.type
(single_protected_declaration . (identifier) @name) @def.type
(single_task_declaration . (identifier) @name) @def.type

; 부름 — Foo; · Foo (X); · Pkg.Foo (X) · X := F (Y). 인자 수는 이름 노드(0)와 actual_parameter_part 의 parameter_association 수
(procedure_call_statement name: (identifier) @name @args (actual_parameter_part)? @args) @call
(procedure_call_statement name: (selected_component prefix: (_) @recv selector_name: (identifier) @name @args) (actual_parameter_part)? @args) @call
(function_call name: (identifier) @name @args (actual_parameter_part)? @args) @call
(function_call name: (selected_component prefix: (_) @recv selector_name: (identifier) @name @args) (actual_parameter_part)? @args) @call
; 틀 꺼내 쓰기 — package P is new G (…)
(generic_instantiation generic_name: [(identifier) (selected_component)] @name) @new

; 가져오기 — with A.B, C; 는 A.B.F 꼴로만 보이게 하고, use A.B; 가 이름을 연다(use type · use all type 은 연산자 · 그 타입 것만이라 뺀다)
(with_clause [(identifier) (selected_component)] @module @import)
(use_clause !is_type [(identifier) (selected_component)] @module @import @open)
; 꾸러미 바꿔 부르기 — package TIO renames Ada.Text_IO; 뒤의 TIO.F 는 그 꾸러미 것
(package_renaming_declaration name: (_) @alias package_name: (_) @module) @import
