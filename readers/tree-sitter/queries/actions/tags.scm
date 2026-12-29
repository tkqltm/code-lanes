; 정의 — 할 일(깊이 0~5)의 별칭(=이름)은 function, 제목은 const.
; 제목은 가리킴에 쓰지 않는다(명세: 앞선 일은 별칭 · UUID 로만 찾는다) — const 는 부름 과녁이 아니라 < 제목 이 제목에 닿지 않는다
; 정의는 할 일 노드 전체가 아니라 별칭 · 제목 노드에 붙인다 — 할 일 전체에 붙이면 자식 할 일의 별칭이 부모 '함수' 안 정의가 되어 같은 파일의 부모 밖에서 닿지 않는다
[
  (root_action (alias value: (alias_name) @name) @def.function)
  (depth1_action (alias value: (alias_name) @name) @def.function)
  (depth2_action (alias value: (alias_name) @name) @def.function)
  (depth3_action (alias value: (alias_name) @name) @def.function)
  (depth4_action (alias value: (alias_name) @name) @def.function)
  (depth5_action (alias value: (alias_name) @name) @def.function)
]

([
  (root_action name: (name) @name @def.const)
  (depth1_action name: (name) @name @def.const)
  (depth2_action name: (name) @name @def.const)
  (depth3_action name: (name) @name @def.const)
  (depth4_action name: (name) @name @def.const)
  (depth5_action name: (name) @name @def.const)
]
  (#not-match? @name "\t"))

; 부름 — 앞선 일 < 별칭. 경로(a/b) · 꼴 붙은 것(a: · c:) · # UUID 는 잡지 않는다
((predecessor value: (predecessor_reference (predecessor_name) @name)) @call
  (#match? @name "^[A-Za-z0-9_-]+$"))
