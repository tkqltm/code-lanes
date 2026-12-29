; 정의 — 이름 붙은 목표식 · 제약식(Subject To · Lazy Constraints · User Cuts) · 일반 제약식 · SOS 묶음.
; 변수는 쓰는 자리에서 생기는 것이라(Bounds · Generals 는 선언이 아니라 성질 적기) 정의로 잡지 않는다.
(named_objective name: (objective_name) @name) @def.const
(constraint name: (constraint_name) @name) @def.const
(general_constraint name: (constraint_name) @name) @def.const
(sos_constraint_header name: (sos_name) @name) @def.const
