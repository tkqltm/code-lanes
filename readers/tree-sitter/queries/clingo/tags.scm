; 정의 — 규칙 머리(규칙 · 고르기 · 모으기 · 조건 붙은 머리)의 술어. 같은 술어를 여러 규칙이 정의한다(인자 수로 가른다)
; 몸 없는 사실(node(1). edge(1,2).)은 정의로 잡지 않는다 — 문제 자료 파일에 수십만 줄이 있어 정의 표를 채운다
(rule head: (literal atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) body: (_)) @def.function
(rule head: (disjunction (literal atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @def.function))
(rule head: (disjunction (conditional_literal literal: (literal atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @def.function)))
(rule head: (set_aggregate (set_aggregate_elements (set_aggregate_element literal: (literal atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @def.function))))
(rule head: (head_aggregate (head_aggregate_elements (head_aggregate_element literal: (literal atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @def.function))))
; #external p(X). — 밖에서 참 · 거짓을 주는 술어
(external atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @def.function
; #const n = 3. · #program step(t).
(const name: (identifier) @name) @def.const @listed
(program name: (identifier) @name) @def.module @listed

; 가리킴 — 규칙 몸 · 조건 · 몸 쪽 모으기 안의 술어
(body (body_literal atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @call)
(body (body_literal atom: (set_aggregate (set_aggregate_elements (set_aggregate_element literal: (literal atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @call)))))
(body (conditional_literal literal: (literal atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @call))
(condition (literal atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @call)
; #show p/2. · #project p/1. · #heuristic p(X). [...] · #project p(X).
(show_signature signature: (signature name: (identifier) @name arity: (number) @arity)) @call
(project_signature signature: (signature name: (identifier) @name arity: (number) @arity)) @call
(heuristic atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @call
(project_atom atom: (symbolic_atom name: (identifier) @name arguments: (terms)? @args)) @call

; 가져오기 — #include "a.lp". (#include <incmode>. 은 clingo 안에 든 것이라 잡지 않는다)
(include (string) @path) @import
