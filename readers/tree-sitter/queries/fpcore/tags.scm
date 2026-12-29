; FPCore — 이름 있는 (FPCore 이름 (인자…) 속성… 몸) 이 정의다.
; 이름 없는 (FPCore (x) …) 는 정의로 잡지 않는다 — :name "…" 은 보여 주는 이름 글이지 부를 이름이 아니다.
(fpcore name: (symbol) @name) @def.function

; 부름 — 머리가 낱말(symbol)인 목록 (f x y) 은 이름 있는 FPCore 를 부른 것이다.
; 표준 연산(+ · sin · ref …)은 문법이 operation 노드로 따로 읽어 잡히지 않는다. :precision (float 15 256) 같은 속성 값은 data_list 라 잡히지 않는다.
(application operator: (symbol) @name) @call
