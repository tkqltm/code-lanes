; 정의 — @mixin 은 type, @function 은 macro 로 종류를 나눈다. 읽개는 new 부름(@include)을 type · function 정의에만,
; 보통 부름(f() · animation 이름)을 부를 수 있는 정의(type 아님)에만 잇는다 — 같은 이름 mixin · 함수가 섞이지 않는다.
; mixin 이 담는 곳(holder)이 되어 안쪽 %x · @keyframes 가 바깥에서 안 보이는 것은 lang.json flat 으로 막는다
(mixin_statement name: (identifier) @name) @def.type
(function_statement name: (identifier) @name) @def.macro
; 몸을 문법이 다 못 읽은 mixin · 함수 — 머리만 깨진 자리에 남는다. 이름 노드만 정의로 삼는다(깨진 자리 전체로 삼으면 뒤에 오는 정의가 다 그 안에 든다)
(ERROR "@mixin" . (identifier) @name @def.type)
(ERROR "@function" . (identifier) @name @def.macro)
; 맨 위 변수($x: …) — 모듈 멤버. 이름에 $ 를 남겨(lang.json ident) 같은 이름 mixin · 함수와 가른다
((stylesheet (declaration (property_name) @name) @def.macro) (#match? @name "^\\$"))
; 자리표시 선택자(%x) — @extend 가 가리킨다
(rule_set (selectors (placeholder) @name)) @def.macro
; @keyframes — macro 라 @include 가 닿지 않는다. 사용자 속성(--x)은 정의로 두지 않는다 — 표본에서 글로 적은 선언은 대개 덮어쓰기(시험 · 고대비 모드)였다
(keyframes_statement (keyframes_name) @name) @def.macro

; 지역 이름 — 매개변수 · @each · @for 변수 · 블록 안 변수. 과녁이 아니고(const) 이 파일의 같은 이름 쓰임을 바깥 변수로 잇지 않게 막는다
(parameter . (variable) @name) @def.const
(each_statement key: (variable) @name) @def.const
(each_statement value: (variable) @name) @def.const
(for_statement . (variable) @name) @def.const
((block (declaration (property_name) @name) @def.const) (#match? @name "^\\$"))

; 부름 — @include 이름 · 이름공간.이름. new 로 잡아 mixin(type)에만 잇는다
(include_statement (identifier) @name) @new
; 함수 부름 f(…) · ns.f(…) — 내장 함수(rgba · map.get …)는 저장소에 정의가 없어 줄이 없다
(call_expression (function_name) @name) @call
; @extend %x
(extend_statement (placeholder) @name) @call
; 변수 쓰임 $x · ns.$x — 정의 자리(매개변수 이름 · 반복 변수 · 이름 붙인 인자의 이름 · show/hide)는 뺀다
[
  (declaration (variable) @name)
  (nested_declaration (variable) @name)
  (binary_expression (variable) @name)
  (unary_expression (variable) @name)
  (interpolation (variable) @name)
  (list_value (variable) @name)
  (parenthesized_value (variable) @name)
  (grid_value (variable) @name)
  (return_statement (variable) @name)
  (debug_statement (variable) @name)
  (warn_statement (variable) @name)
  (error_statement (variable) @name)
  (while_statement (variable) @name)
  (at_root_statement (variable) @name)
  (extend_statement (variable) @name)
  (postcss_statement (variable) @name)
  (feature_query (variable) @name)
  (range_query (variable) @name)
  (attribute_selector (variable) @name)
  (parameter default: (variable) @name)
  (argument value: (variable) @name)
  (map_pair key: (variable) @name)
  (map_pair value: (variable) @name)
  (if_statement condition: (variable) @name)
  (else_if_clause condition: (variable) @name)
  (for_statement from: (variable) @name)
  (for_statement through: (variable) @name)
  (for_statement to: (variable) @name)
  (each_statement "in" . (variable) @name)
  (arguments (variable) @name . [")" "," ";" "..."])
] @call

; 가져오기 — @use "x"(이름공간 x) · @use "x" as y · @use "x" as *(다 엶). sass: 내장 모듈 · 바깥 주소는 뺀다
((use_statement . (string_value) @path .) @import
  (#not-match? @path "^[\"']([a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((use_statement . (string_value) @path . (with_clause)) @import
  (#not-match? @path "^[\"']([a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((use_statement . (string_value) @path . (as_clause (namespace_name) @alias)) @import
  (#not-match? @path "^[\"']([a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((use_statement . (string_value) @path . (as_clause "*") @open) @import
  (#not-match? @path "^[\"']([a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
; @forward "x" — 다시 내보내기(이 파일을 연 쪽이 x 의 이름까지 본다)
((forward_statement . (string_value) @path) @import @export
  (#not-match? @path "^[\"']([a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
; @import "a", "b" — 옛 꼴. 그 파일 이름을 다 열고, 이 파일을 연 쪽에도 넘긴다(@export — 글을 끼워 넣는 것이라).
; url() · 바깥 주소는 CSS 가져오기
((import_statement (string_value) @path) @import @open @export
  (#not-match? @path "^[\"']([a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((import_statement . (call_expression (function_name) @_f (arguments . (string_value) @path))) @import
  (#eq? @_f "url") (#not-match? @path "^[\"'](data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((import_statement . (call_expression (function_name) @_f (arguments . (plain_value) @path))) @import
  (#eq? @_f "url") (#not-match? @path "^(data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
; 파일 가리킴 — url(그림 · 글꼴). 바깥 주소 · data: · #조각은 뺀다
((declaration (call_expression (function_name) @_f (arguments . (string_value) @path))) @import
  (#eq? @_f "url") (#not-match? @path "^[\"'](#|data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))
((declaration (call_expression (function_name) @_f (arguments . (plain_value) @path))) @import
  (#eq? @_f "url") (#not-match? @path "^(#|data:|[a-zA-Z][a-zA-Z0-9+.-]*:|//)"))

; @keyframes 가리킴 — animation 의 이름(CSS 질의와 같다)
((declaration (property_name) @_p [(plain_value) (identifier)] @name @call)
  (#match? @_p "^(-[a-z]+-)?animation(-name)?$")
  (#not-any-of? @name "none" "initial" "inherit" "unset" "revert" "infinite" "linear" "ease" "ease-in" "ease-out" "ease-in-out" "step-start" "step-end" "forwards" "backwards" "both" "normal" "reverse" "alternate" "alternate-reverse" "running" "paused"))
