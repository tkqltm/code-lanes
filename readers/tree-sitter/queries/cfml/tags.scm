; 정의 — <cffunction name="f">
((cf_function_tag (cf_attribute (cf_attribute_name) @_n (quoted_cf_attribute_value . (attribute_value) @name .))) @def.method
  (#match? @_n "^(?i)name$"))

; 끼워 넣은 cfscript — 스크립트 꼴 컴포넌트(component { … }) · <cfscript> 몸은 cfscript 질의가 읽는다
(component_file (cf_component_content) @embed.cfscript)
(cf_script_tag (cf_script_content) @embed.cfscript)

; 끼워 넣은 JS — 화면(.cfm)의 <script> 몸. type 이 없거나 JS 인 것만(text/template · application/json 은 읽지 않는다).
; 몸 가운데 #…# · <cfif> 가 끼면 그 앞뒤가 따로 나뉜 script_text 다
((script_element (start_tag . (tag_name) . (tag_attributes (attribute (attribute_name) @_n))* .) (script_text) @embed.javascript)
  (#not-match? @_n "^(?i)type$")
  (#match? @embed.javascript "\\S"))
((script_element (start_tag (tag_attributes (attribute (attribute_name) @_n (quoted_attribute_value . (attribute_value) @_t .)))) (script_text) @embed.javascript)
  (#match? @_n "^(?i)type$")
  (#match? @_t "^(?i)(module|text/javascript|application/javascript|application/x-javascript|text/ecmascript)$")
  (#match? @embed.javascript "\\S"))

; 넣기 — <cfinclude template> 는 그 파일의 함수를 이 파일로 들인다(@open). <cfmodule> 은 따로 도는 것이라 열지 않는다.
; 값에 #…# 이 섞이면 경로를 모른다(따옴표 안이 attribute_value 하나일 때만)
((cf_selfclose_tag (cf_attribute (cf_attribute_name) @_n (quoted_cf_attribute_value . (attribute_value) @path @open .))) @import
  (#match? @import "^(?i)<cfinclude[ \t\r\n]")
  (#match? @_n "^(?i)template$"))
((cf_tag (_ (cf_tag_name) @_t (cf_tag_attributes (cf_attribute (cf_attribute_name) @_n (quoted_cf_attribute_value . (attribute_value) @path .))))) @import
  (#match? @_t "^(?i)module$")
  (#match? @_n "^(?i)template$"))

; 물려받기 — extends · implements 의 점 이름(a.b.Base)은 그 컴포넌트 파일. 부모의 함수는 받는 쪽 없이 부른다(@open)
((cf_component_open_tag (cf_tag_attributes (cf_attribute (cf_attribute_name) @_n (quoted_cf_attribute_value . (attribute_value) @module @open .)))) @import
  (#match? @_n "^(?i)(extends|implements)$")
  (#match? @module "^[A-Za-z0-9_.]+$"))

; 가리키기 — 컴포넌트를 이름으로 만드는 자리(함수를 들이지 않는다)
(new_expression constructor: [(identifier) (member_expression)] @module) @import
((call_expression function: (identifier) @_f arguments: (arguments . (string (string_fragment) @_t) . (string . (string_fragment) @module .))) @import
  (#match? @_f "^(?i)createObject$")
  (#match? @_t "^(?i)component$")
  (#match? @module "^[A-Za-z0-9_.]+$"))
((cf_selfclose_tag (cf_attribute (cf_attribute_name) @_n (quoted_cf_attribute_value . (attribute_value) @module .))) @import
  (#match? @import "^(?i)<cfobject[ \t\r\n]")
  (#match? @_n "^(?i)component$")
  (#match? @module "^[A-Za-z0-9_.]+$"))
((cf_tag (_ (cf_tag_name) @_t (cf_tag_attributes (cf_attribute (cf_attribute_name) @_n (quoted_cf_attribute_value . (attribute_value) @module .))))) @import
  (#match? @_t "^(?i)(invoke|object)$")
  (#match? @_n "^(?i)component$")
  (#match? @module "^[A-Za-z0-9_.]+$"))

; 부름
((call_expression function: (identifier) @name) @call
  (#not-match? @name "^(?i)createObject$"))
(call_expression function: (member_expression object: (_) @recv property: (property_identifier) @name)) @call
; <cfinvoke component="a.b.C" method="f"> — 그 컴포넌트의 f
((cf_tag (_ (cf_tag_name) @_t (cf_tag_attributes (cf_attribute (cf_attribute_name) @_c (quoted_cf_attribute_value . (attribute_value) @recv .))) (cf_tag_attributes (cf_attribute (cf_attribute_name) @_m (quoted_cf_attribute_value . (attribute_value) @name .))))) @call
  (#match? @_t "^(?i)invoke$")
  (#match? @_c "^(?i)component$")
  (#match? @_m "^(?i)method$"))

; 변수 타입 — x = new a.b.C() · x = createObject("component","a.b.C") (.init() 을 붙여도)
((assignment_expression left: (identifier) @name right: (new_expression constructor: (identifier) @type)) @var)
((assignment_expression left: (identifier) @name right: (new_expression constructor: (member_expression property: (property_identifier) @type))) @var)
((assignment_expression left: (member_expression object: (identifier) @_o property: (property_identifier) @name) right: (new_expression constructor: (identifier) @type)) @var
  (#match? @_o "^(?i)(variables|this|local)$"))
((assignment_expression left: (member_expression object: (identifier) @_o property: (property_identifier) @name) right: (new_expression constructor: (member_expression property: (property_identifier) @type))) @var
  (#match? @_o "^(?i)(variables|this|local)$"))
((assignment_expression left: (identifier) @name right: (call_expression function: (identifier) @_f arguments: (arguments . (string (string_fragment) @_t) . (string . (string_fragment) @type .)))) @var
  (#match? @_f "^(?i)createObject$")
  (#match? @_t "^(?i)component$"))
; .init() 을 붙인 꼴
((assignment_expression left: (identifier) @name right: (call_expression function: (member_expression object: (call_expression function: (identifier) @_f arguments: (arguments . (string (string_fragment) @_t) . (string . (string_fragment) @type .))) property: (property_identifier) @_i))) @var
  (#match? @_f "^(?i)createObject$")
  (#match? @_t "^(?i)component$")
  (#match? @_i "^(?i)init$"))
((assignment_expression left: (member_expression object: (identifier) @_o property: (property_identifier) @name) right: (call_expression function: (member_expression object: (call_expression function: (identifier) @_f arguments: (arguments . (string (string_fragment) @_t) . (string . (string_fragment) @type .))) property: (property_identifier) @_i))) @var
  (#match? @_o "^(?i)(variables|this|local)$")
  (#match? @_f "^(?i)createObject$")
  (#match? @_t "^(?i)component$")
  (#match? @_i "^(?i)init$"))
; Java 객체 — 타입을 'java'(저장소 밖)로 적어, 그 변수에 대고 부르는 이름이 컴포넌트 함수로 이어지지 않게 한다
((assignment_expression left: (identifier) @name right: (call_expression function: (identifier) @_f arguments: (arguments . (string (string_fragment) @type)))) @var
  (#match? @_f "^(?i)createObject$")
  (#match? @type "^(?i)java$"))
((assignment_expression left: (identifier) @name right: (call_expression function: (member_expression object: (call_expression function: (identifier) @_f arguments: (arguments . (string (string_fragment) @type)))))) @var
  (#match? @_f "^(?i)createObject$")
  (#match? @type "^(?i)java$"))
