; 정의 — 레시피 · 변수 · (불안정 기능) 사용자 함수
(recipe name: (identifier) @name) @def.function
(assignment name: (identifier) @name) @def.const
(function_definition name: (identifier) @name) @def.function

; 부름 — 레시피 의존(a: b c · (d x)) · alias 의 과녁. env_var() 같은 식 속 함수 부름은 레시피가 아니라 잡지 않는다
(dependency name: (namepath) @name) @call
(alias target: (namepath) @name) @call

; 가져오기 — import 'x.just'
(import path: (string) @path) @import
; mod 이름 ['경로'] — 그 이름을 받는 쪽(이름::레시피)으로 묶는다
(module name: (identifier) @alias path: (string) @path) @import
(module !path name: (identifier) @path @alias) @import
