; 정의 — 맨 위 노드(몸이 있으면 모듈, 없으면 값)와 그 바로 아래의 몸 있는 노드. 이름은 노드 이름.
; /- 로 꺼 둔 노드는 첫 자식이 node_comment 라 닻(.)에 걸리지 않는다. (타입) 붙은 노드는 잡지 않는다
(document (node . (identifier) @name (node_children)) @def.module)
((document (node . (identifier) @name !children) @def.const)
  (#not-eq? @name "include"))
(document (node . (identifier) (node_children (node . (identifier) @name (node_children)) @def.module)))

; 가리킴 — 인자 글이 .kdl 로 끝나면 그 파일(include "x.kdl" 따위). 쓴 파일 폴더 기준, 없으면 줄 없음.
; 노드 이름(include)은 가리지 않는다: (node (node_field …)) 꼴의 질의는 이 문법에서 끝나지 않는다
((node_field (value (string (string_fragment) @path))) @import
  (#match? @path "[.]kdl$"))
