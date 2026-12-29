; Bloblang

; 정의 — map 이름 { … } · map "이름" { … }. let 은 이 매핑 안 값이라 정의로 적지 않는다
; 따옴표 이름에 빈칸 · < > . : @ $ & * ! ? ' ` 가 있으면 잡지 않는다 — 읽개의 이름 다듬기(extract.rs unquote_but · normalize_qual)가 이 글자를 떼거나 나눠 다른 map(map "q map" → qmap, map "'y'" → y)으로 잇게 되는데, Bento 는 이름을 글자 그대로 찾는다
(map_definition name: [(identifier) (string)] @name (#not-match? @name "[\\s<>.:@$&*!?'`]")) @def.function

; 부름 — x.apply("이름"): 글자 하나만 받은 것만(apply(this.name) 처럼 값으로 고르는 것은 잡지 않는다).
; 맨 apply("이름") 은 잡지 않는다 — Bento 에는 apply 가 메서드로만 있고 함수로는 없다(query/methods.go)
; uppercase() · map_each() 같은 나머지 부름은 내장 함수 · 메서드라 잡지 않는다
(call_expression
  function: (member_expression property: (identifier) @_m (#eq? @_m "apply"))
  (argument_list . (string) @name . (#not-match? @name "[\\s<>.:@$&*!?'`]"))) @call

; 가져오기 — import "./a.blobl"(그 파일의 map 을 다 받는다) · from "./a.blobl"(그 파일을 통째로 매핑으로 쓴다)
(import_statement path: (string) @path) @import
(from_statement path: (string) @path) @import
