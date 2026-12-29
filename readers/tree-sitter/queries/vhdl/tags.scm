; VHDL — entity 는 클래스, 꾸러미(package)는 모듈, 부품 넣기(instantiation)는 new.
; 꾸러미 몸(package body)은 담는 것으로 적지 않는다: 몸의 함수는 이름만으로 적고, 명세의 선언(proto)으로 찾은 부름은 몸으로 넘어간다.

; ---- 정의 ----
(entity_declaration entity: (identifier) @name) @def.class

(package_declaration package: (identifier) @name) @def.module
(package_instantiation_declaration package: (identifier) @name) @def.module

; 이름 줄만 따로 — 찾기(find)에 나오는 갈래로. 정의 범위를 이름 노드 하나로 잡아 안쪽 선언의 담는 곳이 바뀌지 않는다.
; 구조(architecture)는 entity 마다 이름이 다른 구현체, 꾸러미 선언(package)과 몸(package body)은 각각 자기 줄이다(위 module 줄은 그대로).
; 갈래는 method 로 둔다: 클래스로 적으면 구조 이름이 entity 이름(architecture counter of counter)이나 부름 이름과 같을 때
; 부품 넣기(new) · 이름 하나로 찾는 부름이 후보 둘이 되어 확정이 사라진다. method 는 그 후보가 아니다.
(architecture_definition architecture: (identifier) @name @def.method)
(package_declaration package: (identifier) @name @def.method)
(package_definition package: (identifier) @name @def.method)

(subprogram_declaration (function_specification function: (identifier) @name)) @def.proto
(subprogram_declaration (procedure_specification procedure: (identifier) @name)) @def.proto
(subprogram_definition (function_specification function: (identifier) @name)) @def.function
(subprogram_definition (procedure_specification procedure: (identifier) @name)) @def.function

(type_declaration type: (identifier) @name) @def.type
(subtype_declaration type: (identifier) @name) @def.type

; 신호 · 변수 · 상수 · 포트 · 인자 이름 — 같은 파일의 배열 a(0) 을 부름으로 잇지 않게
(signal_declaration (identifier_list (identifier) @name)) @def.const
(variable_declaration (identifier_list (identifier) @name)) @def.const
(constant_declaration (identifier_list (identifier) @name)) @def.const
(interface_declaration (identifier_list (identifier) @name)) @def.const
(alias_declaration . (identifier) @name) @def.const

; ---- 부품 넣기: u0 : entity work.counter … / u1 : half port map … / u2 : component half … ----
(component_instantiation_statement (instantiated_unit entity: (name . (identifier) @name .))) @new
(component_instantiation_statement (instantiated_unit entity: (name (selection (identifier) @name) .))) @new
(component_instantiation_statement component: (name . (identifier) @name .)) @new
(component_instantiation_statement (instantiated_unit component: (name . (identifier) @name .))) @new

; ---- 부름 ----
; 식 안의 f(x) · pkg.f(x) · work.pkg.f(x) — 괄호 없는 함수 부름은 신호 읽기와 같은 꼴이라 보지 않는다
(simple_expression (name . (identifier) @name . (parenthesis_group)) @call)
(simple_expression (name . (identifier) @recv . (selection (identifier) @name) . (parenthesis_group)) @call)
(simple_expression (name (selection (identifier) @recv) . (selection (identifier) @name) . (parenthesis_group)) @call)

; 프로시저 부름 문장(괄호가 없어도 부름)
(procedure_call_statement (name . (identifier) @name .) @call)
(procedure_call_statement (name . (identifier) @recv . (selection (identifier) @name) .) @call)
(procedure_call_statement (name (selection (identifier) @recv) . (selection (identifier) @name) .) @call)
(procedure_call_statement (name . (identifier) @name . (parenthesis_group) .) @call)
(procedure_call_statement (name . (identifier) @recv . (selection (identifier) @name) . (parenthesis_group) .) @call)
(procedure_call_statement (name (selection (identifier) @recv) . (selection (identifier) @name) . (parenthesis_group) .) @call)
(concurrent_procedure_call_statement (name . (identifier) @name .) @call)
(concurrent_procedure_call_statement (name . (identifier) @recv . (selection (identifier) @name) .) @call)
(concurrent_procedure_call_statement (name (selection (identifier) @recv) . (selection (identifier) @name) .) @call)
(concurrent_procedure_call_statement (name . (identifier) @name . (parenthesis_group) .) @call)
(concurrent_procedure_call_statement (name . (identifier) @recv . (selection (identifier) @name) . (parenthesis_group) .) @call)
(concurrent_procedure_call_statement (name (selection (identifier) @recv) . (selection (identifier) @name) . (parenthesis_group) .) @call)

; ---- 가져오기: use work.pkg.all 은 이름을 열고, use work.pkg 는 pkg. 로 쓰게, use work.pkg.f 는 f 하나 ----
(use_clause (selected_name_list (selected_name package: (identifier) @module (ALL)) @import @open))
(use_clause (selected_name_list (selected_name package: (identifier) @module . (identifier) @item .) @import))
(use_clause (selected_name_list (selected_name package: (identifier) @module .) @import))
