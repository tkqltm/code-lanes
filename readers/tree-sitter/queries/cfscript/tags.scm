; CFScript — .cfs, 그리고 cfml 질의가 끼워 넣은 스크립트 컴포넌트(.cfc 의 component { … })와 <cfscript> 몸.
; 가져오기 · 부름을 푸는 손잡이(lang.json)는 cfml 과 같게 둔다.

; 정의 — 함수. 몸이 없는 것(interface · abstract)은 선언
(function_declaration name: (identifier) @name body: (_)) @def.method
(function_declaration name: (identifier) @name !body) @def.proto
; 몸 없는 선언(interface)의 이름 줄도 찾기에 나오는 정의로 — 이름 노드 하나를 정의 범위로 잡은 별도 method 패턴이라 위 proto 줄은 그대로다
(function_declaration name: (identifier) @name @def.method !body)
; variables.f = function() … · this.f = () => … 도 그 컴포넌트의 함수다(함수 안 지역 var 는 아니다)
((assignment_expression left: (member_expression object: (identifier) @_o property: (property_identifier) @name) right: [(function_expression) (arrow_function)]) @def.method
  (#match? @_o "^(?i)(variables|this)$"))

; 물려받기 — component extends="a.b.Base" · interface extends="…": 그 컴포넌트 파일. 부모의 함수는 받는 쪽 없이 부른다(@open).
; 쉼표로 여럿 적은 것은 나누지 못해 잡지 않는다
((component (component_attribute (identifier) @_n (string . (string_fragment) @module @open .)) @import)
  (#match? @_n "^(?i)(extends|implements)$")
  (#match? @module "^[A-Za-z0-9_.]+$"))

; 넣기 — include "x.cfm"; 은 그 파일의 함수를 이 파일로 들인다. 값에 #…# 이 섞이면 경로를 모른다
(include_statement (string . (string_fragment) @path @open .)) @import
((include_statement (parameter_attribute (identifier) @_n (string . (string_fragment) @path @open .))) @import
  (#match? @_n "^(?i)template$"))

; 가리키기 — 컴포넌트를 이름으로 만드는 자리 · import a.b.C
(import_statement source: [(import_path) (identifier)] @module) @import
(import_statement source: (string . (string_fragment) @module .)) @import
(new_expression !prefix constructor: [(identifier) (member_expression)] @module) @import
(new_expression !prefix constructor: (string . (string_fragment) @module .)) @import
((call_expression function: (identifier) @_f arguments: (arguments . (string . (string_fragment) @_t .) . (string . (string_fragment) @module .))) @import
  (#match? @_f "^(?i)createObject$")
  (#match? @_t "^(?i)component$")
  (#match? @module "^[A-Za-z0-9_.]+$"))

; 부름
((call_expression function: (identifier) @name) @call
  (#not-match? @name "^(?i)createObject$"))
(call_expression function: (member_expression object: (_) @recv property: (property_identifier) @name)) @call

; 변수 타입 — x = new a.b.C() · x = createObject("component", "a.b.C")
((assignment_expression left: (identifier) @name right: (new_expression constructor: (identifier) @type)) @var)
((assignment_expression left: (identifier) @name right: (new_expression constructor: (member_expression property: (property_identifier) @type))) @var)
((variable_declarator name: (identifier) @name value: (new_expression constructor: (identifier) @type)) @var)
((variable_declarator name: (identifier) @name value: (new_expression constructor: (member_expression property: (property_identifier) @type))) @var)
((assignment_expression left: (member_expression object: (identifier) @_o property: (property_identifier) @name) right: (new_expression constructor: (identifier) @type)) @var
  (#match? @_o "^(?i)(variables|this|local)$"))
((assignment_expression left: (member_expression object: (identifier) @_o property: (property_identifier) @name) right: (new_expression constructor: (member_expression property: (property_identifier) @type))) @var
  (#match? @_o "^(?i)(variables|this|local)$"))
((assignment_expression left: (identifier) @name right: (call_expression function: (identifier) @_f arguments: (arguments . (string) . (string . (string_fragment) @type .)))) @var
  (#match? @_f "^(?i)createObject$"))
((variable_declarator name: (identifier) @name value: (call_expression function: (identifier) @_f arguments: (arguments . (string) . (string . (string_fragment) @type .)))) @var
  (#match? @_f "^(?i)createObject$"))
