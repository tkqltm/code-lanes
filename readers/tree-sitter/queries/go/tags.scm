; 정의 — 메서드는 받는 쪽 타입이 담는 곳(@owner), 받는 쪽 변수는 @selfname
; 반환형이 타입 이름 하나(Foo)나 그 포인터(*Foo)이면 @ret 로 담는다(lang.json return_type — 부름 결과를 거치는 받는 쪽을 반환형으로 푼다).
; 한정 이름(pkg.T) · 조각 · 여러 값 · 제네릭 타입은 담지 않는다. 타입 매개변수가 있는 함수 · 제네릭 받는 타입의 메서드는 T 가 타입 이름이 아니라서 @ret 를 달지 않는다
(function_declaration !type_parameters name: (identifier) @name result: [(type_identifier) @ret (pointer_type (type_identifier) @ret)]?) @def.function
(function_declaration name: (identifier) @name type_parameters: (_)) @def.function
(method_declaration
  receiver: (parameter_list
    (parameter_declaration
      name: (identifier)? @selfname
      type: [(type_identifier) @owner
             (pointer_type (type_identifier) @owner)]))
  name: (field_identifier) @name
  result: [(type_identifier) @ret (pointer_type (type_identifier) @ret)]?) @def.method
(method_declaration
  receiver: (parameter_list
    (parameter_declaration
      name: (identifier)? @selfname
      type: [(generic_type type: (type_identifier) @owner)
             (pointer_type (generic_type type: (type_identifier) @owner))]))
  name: (field_identifier) @name) @def.method
(type_spec name: (type_identifier) @name type: (struct_type)) @def.class
(type_spec name: (type_identifier) @name type: (interface_type)) @def.interface
(type_spec name: (type_identifier) @name) @def.type

; 값의 이름(찾기에만 나열 — @def.value): 꾸러미의 변수 · 상수. 함수 안의 것은 읽개가 버린다(lang.json value_block). `var h = withUser(func(w, r) …)` 처럼 함수를 담았으면 함수다(func_values)
(var_spec . name: (identifier) @name value: (expression_list . (_) @from .)?) @def.value
(var_spec name: (identifier) . "," . name: (identifier) @name) @def.value
(const_spec name: (identifier) @name) @def.value
; 구조체 글의 칸에 담긴 함수(`var cmd = &cobra.Command{ RunE: func(…) … }`) — 함수 몸 안의 것은 그 함수의 것이라 뺀다(func_values.block)
(keyed_element . (literal_element (identifier) @name) . (literal_element [(func_literal) (call_expression)] @from)) @def.held
; 값의 이름 끝

; 값 이름(@value) — 받는 쪽 이름이 이것이면 변수이지 같은 이름 타입이 아니다(lang.json qual_var: `func endSpan(span *Span) { span.End() }`).
; 함수 · 메서드 · 함수 literal 의 매개변수 · 받는 쪽 · 이름 붙은 결과, :=, var, const, range, type switch, select 받기.
; 인터페이스 메서드 · 함수 타입의 매개변수 이름은 값이 아니라 잡지 않는다
(function_declaration parameters: (parameter_list [(parameter_declaration name: (identifier) @name) (variadic_parameter_declaration name: (identifier) @name)])) @value
(function_declaration result: (parameter_list (parameter_declaration name: (identifier) @name))) @value
(method_declaration receiver: (parameter_list (parameter_declaration name: (identifier) @name))) @value
(method_declaration parameters: (parameter_list [(parameter_declaration name: (identifier) @name) (variadic_parameter_declaration name: (identifier) @name)])) @value
(method_declaration result: (parameter_list (parameter_declaration name: (identifier) @name))) @value
(func_literal parameters: (parameter_list [(parameter_declaration name: (identifier) @name) (variadic_parameter_declaration name: (identifier) @name)])) @value
(func_literal result: (parameter_list (parameter_declaration name: (identifier) @name))) @value
(short_var_declaration left: (expression_list (identifier) @name)) @value
(var_spec name: (identifier) @name) @value
(const_spec name: (identifier) @name) @value
(range_clause left: (expression_list (identifier) @name)) @value
(type_switch_statement alias: (expression_list (identifier) @name)) @value
(receive_statement left: (expression_list (identifier) @name)) @value

; 부름
(call_expression function: (identifier) @name) @call
(call_expression function: (selector_expression operand: (_) @recv field: (field_identifier) @name)) @call

; 가져오는 이름 — 별칭 없는 가져오기는 경로 끝 조각이 아니라 이 이름으로 묶인다(`github.com/x/hcl/v2` 의 package hcl). 꾸러미 열쇠는 폴더 그대로.
; 가져올 수 없는 꾸러미 이름은 묶지 않는다: package main(프로그램)과 밖 시험 꾸러미 x_test — 폴더에 섞인 //go:build ignore 생성 프로그램
; (strconv/makeisprint.go 의 package main)이 main 을 묶어 가져온 쪽의 main() 이 그 파일로 가지 않게
((package_clause (package_identifier) @name) @bind (#not-eq? @name "main") (#not-match? @name "_test$"))

; 가져오기 — 별칭 없으면 과녁 꾸러미의 package 이름(없으면 마지막 조각)이 이름
(import_spec !name path: (_) @module) @import
(import_spec name: (package_identifier) @alias path: (_) @module) @import
(import_spec name: (dot) @open path: (_) @module) @import
