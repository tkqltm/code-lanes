; IEC 61131-3 Structured Text — 가져오기 없이 POU(PROGRAM · FUNCTION · FUNCTION_BLOCK · INTERFACE)와 TYPE 이 저장소(한 PLC 프로젝트) 전체에서 보인다.
; FUNCTION_BLOCK 은 클래스(METHOD 를 담고 EXTENDS · IMPLEMENTS 가 부모), PROGRAM 은 prg() 로 부를 수 있는 클래스로 적는다.

; ---- 정의 ----
(program_declaration name: (identifier) @name) @def.class
; 이름이 첫 자식이어야 한다 — 문법이 모르는 꼴(반환 타입 없는 FUNCTION main)은 뒤의 변수 이름을 함수 이름으로 잘못 읽는다
(function_declaration . name: (identifier) @name) @def.function
; 그 꼴은 FUNCTION 바로 뒤 ERROR 안 첫 이름이 함수 이름이다
(function_declaration . (ERROR . (identifier) @name)) @def.function
(function_block_declaration name: (identifier) @name) @def.class
(function_block_declaration name: (identifier) @name extends: (_) @base) @def.class
(function_block_declaration name: (identifier) @name implements: (_) @base) @def.class
; rusty 사투리 PROPERTY_GET · PROPERTY_SET 을 문법이 INTERFACE 이름으로 잘못 읽는다 — 그 이름은 뺀다
((interface_declaration name: (identifier) @name) @def.interface (#not-match? @name "^(?i)property_(get|set)$"))
((interface_declaration name: (identifier) @name extends: (_) @base) @def.interface (#not-match? @name "^(?i)property_(get|set)$"))
(method_declaration name: (identifier) @name) @def.method
(method_signature name: (identifier) @name) @def.method
(type_definition name: (identifier) @name) @def.type
; 속성(PROPERTY)은 괄호 없이 읽고 쓰는 값이라 부를 수 없는 정의로 적는다
(property_declaration name: (identifier) @name) @def.const
(property_signature name: (identifier) @name) @def.const
; 변수 · 매개변수 이름 — 부를 수 없는 정의로 적어 둔다: FB 인스턴스 부름 inst(IN := x) 가 다른 파일의 같은 이름 함수로 가지 않게
(variable_declaration names: (identifier) @name) @def.const

; ---- 변수 타입 — inst : MyFB; 의 inst.M() · p : REF_TO MyFB; 의 p^.M() 을 MyFB 의 메서드로 ----
(variable_declaration names: (identifier) @name type: [(identifier) (qualified_identifier)] @type) @var
(variable_declaration names: (identifier) @name type: [(reference_type target: [(identifier) (qualified_identifier)] @type) (pointer_type target: [(identifier) (qualified_identifier)] @type)]) @var

; ---- 가리킴 — 변수 타입으로 쓴 사용자 타입(FB 인스턴스 만들기 · 구조체 · 별칭) ----
(variable_declaration type: [(identifier) (qualified_identifier)] @name) @new

; ---- 부름 ----
(call_expression function: (identifier) @name arguments: (argument_list) @args) @call
(call_expression function: (member_access_expression object: [(identifier) (qualified_identifier) (member_access_expression) (index_expression) (call_expression) (parenthesized_expression)] @recv member: (identifier) @name) arguments: (argument_list) @args) @call
; THIS^.M() · SUPER^.M() — 받는 쪽은 THIS · SUPER 글만
(call_expression function: (member_access_expression object: (dereference_expression pointer: [(this_expression) (super_expression)] @recv) member: (identifier) @name) arguments: (argument_list) @args) @call
; p^.M() — 받는 쪽은 포인터 변수 p(그 타입은 위 변수 타입)
(call_expression function: (member_access_expression object: (dereference_expression pointer: (identifier) @recv) member: (identifier) @name) arguments: (argument_list) @args) @call

; ---- 가져오기 — NAMESPACE 안 정의와 USING(3판). 이름공간을 연다 ----
(namespace_declaration name: (_) @name) @def.module
(using_directive namespace: (_) @module @import @open)
