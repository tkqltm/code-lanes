; 정의 — 커스텀 속성(--x: …)과 @keyframes 는 가리킴(var() · animation)이 닿는 이름이라 부를 수 있는 갈래로
((declaration (property_name) @name) @def.macro (#match? @name "^--"))
(keyframes_statement (keyframes_name) @name) @def.function
; 얼개 — 맨 앞의 클래스 · id 선택자(과녁이 아니다)
(rule_set (selectors (class_selector (class_name) @name) @def.const))
(rule_set (selectors (id_selector (id_name) @name) @def.const))

; 가리킴 — var(--x) · var(--x, 대신값)
((call_expression (function_name) @_f (arguments . (plain_value) @name @call)) (#eq? @_f "var"))
; animation-name: a, b · animation: 1s ease a
((declaration (property_name) @_p (plain_value) @name @call)
  (#match? @_p "^(-[a-z]+-)?animation(-name)?$")
  (#not-any-of? @name "none" "initial" "inherit" "unset" "revert" "infinite" "linear" "ease" "ease-in" "ease-out" "ease-in-out" "step-start" "step-end" "forwards" "backwards" "both" "normal" "reverse" "alternate" "alternate-reverse" "running" "paused"))

; 가져오기 — @import "x.css" · @import url(x.css) · composes: a from "x.css"(CSS modules)
((import_statement . (string_value) @path) @import (#not-match? @path "^[\"'](data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((import_statement . (call_expression (function_name) @_f (arguments . (string_value) @path))) @import
  (#eq? @_f "url") (#not-match? @path "^[\"'](data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((import_statement . (call_expression (function_name) @_f (arguments . (plain_value) @path))) @import
  (#eq? @_f "url") (#not-match? @path "^(data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((declaration (property_name) @_p (string_value) @path) @import
  (#eq? @_p "composes") (#not-match? @path "^[\"'](data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
; 파일 가리킴 — url(그림 · 글꼴). 바깥 주소 · data: · #조각은 뺀다
((declaration (call_expression (function_name) @_f (arguments . (string_value) @path))) @import
  (#eq? @_f "url") (#not-match? @path "^[\"'](#|data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((declaration (call_expression (function_name) @_f (arguments . (plain_value) @path))) @import
  (#eq? @_f "url") (#not-match? @path "^(#|data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
