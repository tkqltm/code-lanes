; Verilog · SystemVerilog — module 은 클래스, 모듈 넣기(instantiation)는 new, `include 는 경로 가져오기.
; 이 문법은 같은 꼴(이름 이름 (…))을 module · udp · checker 넣기로 갈라 읽는다: 셋 다 모듈 넣기로 본다.
; 절차 블록 안의 task 부름 f(x); 는 checker 넣기로 읽힌다: statement 아래의 것은 부름으로 본다.

; ---- 정의 ----
; module · class · function … 과 그 담는 곳은 코드가 낱말로 읽는다(lang.json shape, extract/sv.rs) — 여기에는 매크로만
(text_macro_definition (text_macro_name (text_macro_identifier (simple_identifier) @name))) @def.macro

; 클래스 타입 변수: C obj; → obj.m() 을 C 의 메서드로
(data_declaration (data_type_or_implicit1 (data_type (class_type (class_identifier (simple_identifier) @type) .))) (list_of_variable_decl_assignments (variable_decl_assignment . (simple_identifier) @name))) @var

; ---- 모듈 넣기 ----
(module_instantiation . (simple_identifier) @name) @new
(udp_instantiation . (simple_identifier) @name) @new
(concurrent_assertion_item (checker_instantiation (checker_identifier (simple_identifier) @name)) @new)
(interface_instantiation (interface_identifier (simple_identifier) @name)) @new
(program_instantiation (program_identifier (simple_identifier) @name)) @new

; ---- 부름 ----
; 괄호가 붙은 것만: 괄호 없는 tf_call 은 끝 이름표(endfunction : f)와 깨진 식의 이름이다(ibex 18 줄 모두 부름이 아니었다)
; new(…) 는 이 문법에서 tf_call 로 읽힌다 — 생성자는 변수 타입을 몰라 잇지 않는다. 정의 첫 줄이 tf_call 로 읽힌 것은 코드가 버린다(extract/sv.rs is_call)
((tf_call . (simple_identifier) @name (list_of_arguments_parent)) @call (#not-eq? @name "new"))
(statement_item (checker_instantiation (checker_identifier (simple_identifier) @name)) @call)
; 블록 첫머리의 f(x); 는 타입 없는 변수 선언 다음 ERROR( (x) )로 깨진다 — 타입 없는 선언은 없으니 부름이다
((data_declaration . (list_of_variable_decl_assignments . (variable_decl_assignment . (simple_identifier) @name .) .) . (ERROR) @_p) @call (#match? @_p "^\\(") (#not-eq? @name "new"))
; 상수 식 안의 f(x)(localparam AW = clog2(D) · [f(x)-1:0])는 이 문법에서 ERROR(f) 다음 ( … ) 로 깨진다
(_ (ERROR . (simple_identifier) @name .) @call . (_) @_args (#match? @_args "^\\("))
; pkg::f(x) 도 깨진다. 상수 식 안에서는 ERROR(class_type pkg::f) 다음 ( … ): 한정된 이름 그대로.
(_ (ERROR . (class_type . (class_identifier) . (class_identifier) .) @name .) @call . (_) @_args (#match? @_args "^\\("))
; 식 안에서는 let_expression(pkg::f) 다음 ERROR(인자) — 이름 하나로 묶인 노드가 없어 pkg 를 받는 쪽으로 단다.
; pkg 는 값이 아니라 꾸러미 이름(@recv.type) — 그 꾸러미(package · class)에서 찾고, 저장소 밖 꾸러미면 멈춘다
(let_expression (package_scope (package_identifier (simple_identifier) @recv.type)) . (simple_identifier) @name . (ERROR)) @call
; obj.m(…) — 괄호 없는 a.b.c(계층 이름 · 구조체 필드)도 method_call 로 읽히므로 인자 목록이 있는 것만
(method_call (primary) @recv (method_call_body (method_identifier [(simple_identifier) @name (method_identifier (simple_identifier) @name)]) (list_of_arguments_parent))) @call
(method_call (implicit_class_handle) @recv (method_call_body (method_identifier [(simple_identifier) @name (method_identifier (simple_identifier) @name)]) (list_of_arguments_parent))) @call
; 매크로 `FOO(…). 괄호 없는 `FOO(simple_text_macro_usage)는 값으로 펼쳐지는 것이라 부름으로 잡지 않는다
; (12-11 ibex: `CSR_ADDR 12 · `IGNORED_CSRS 2 · `DEBUG_CSRS 2 줄이 부름 선으로 그려짐 — 식 안 `gmv(x) 3 줄도 이 꼴로 읽혀 함께 빠진다)
(text_macro_usage (text_macro_identifier (simple_identifier) @name)) @call

; ---- 가져오기 ----
(include_compiler_directive (double_quoted_string) @path) @import @open
((package_import_item (package_identifier (simple_identifier) @module) .) @import @open)
(package_import_item (package_identifier (simple_identifier) @module) . (simple_identifier) @item) @import
