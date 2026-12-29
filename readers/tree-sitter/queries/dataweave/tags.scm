; DataWeave

; 정의 — fun f(…) = … · type T = … · var f = (x) -> … (어디에 있든), 맨 위 머리의 var x = …(모듈이 내주는 값)
(fun_directive name: (identifier) @name) @def.function
(type_directive name: (identifier) @name) @def.type
(var_directive name: (identifier) @name value: (lambda_expression)) @def.function
; fun · var 를 담는 곳으로 — 그 안 do { } 의 fun · 람다 var · type 은 안쪽 것(top 아님)이 되어 다른 파일의 받는 쪽 없는 부름이 닿지 않고,
; 같은 파일 정의로는 남아 가져온 같은 이름을 가린다. 머리로 좁히면(document (header …)) 이 가림이 없어져 틀린 줄이 생긴다
(fun_directive name: (identifier) @name) @scope
(var_directive name: (identifier) @name) @scope
(document (header (var_directive name: (identifier) @name
  value: [(object) (array) (string) (number) (boolean) (null) (regex) (date_time) (identifier) (module_path)
          (anonymous_parameter) (parenthesized_expression) (unary_expression) (binary_expression) (infix_call)
          (as_expression) (is_expression) (default_expression) (if_expression) (unless_expression) (match_expression)
          (do_expression) (call_expression) (member_expression) (descendant_expression) (multi_descendant_expression)
          (multi_value_expression) (attribute_expression) (key_expression) (metadata_expression) (namespace_expression)
          (null_safe_selector) (index_expression) (filter_selector_expression)]) @def.const))

; 부름 — f(x) · M::f(x) · a::b::M::f(x) · 가운데 부름 a f b
(call_expression function: (identifier) @name) @call
(call_expression function: (module_path) @name) @call
(infix_call function: (identifier) @name) @call

; 가져오기 — import M · import M as X · import f, g from M · import * from M (같은 노드의 매치들은 join 으로 하나)
(import_directive module: (_) @module) @import
(import_directive alias: (identifier) @alias) @import
(import_directive (identifier) @item . ["," "from"]) @import
(import_directive "*" @open) @import

; 가져오지 않고 온 이름으로 부른 모듈 — a::b::M::f(x) 의 a::b::M (끝 조각 f 를 뺀 조각들을 join 으로 잇는다).
; 조각이 셋 이상일 때만 — 두 조각 M::f 의 M 은 가져온 모듈의 끝 이름(import dw::core::Arrays 뒤 Arrays::sum)일 수 있다
(call_expression function: (module_path (identifier) @module . "::" . (identifier) . "::") @import)
(call_expression function: (module_path (identifier) "::" (identifier) @module . "::" . (identifier) .) @import)
