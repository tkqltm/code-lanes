; LambdaMOO(MOO). 이 문법(tree-sitter-lambdamoo 0.2.5)은 동사 몸(verb 안 코드)만 읽는다 — 동사 · 객체 머리 문법이 없다.
; 그래서 객체 정의 파일(objdef 꼴: object X … method f owner: Y … endmethod … endobject)의 머리는 못 읽은 자리(ERROR)가 되고,
; 그 안에 낱말 노드로 남은 `method f` · `verb f` 두 낱말이 붙은 곳만 정의로 본다(MOO 코드에서 두 이름이 붙어 나오는 꼴은 없다).
; 정의 노드는 이름 노드 하나다 — ERROR 노드의 범위는 동사 몸과 맞지 않아(여러 동사를 덮거나 머리에서 끊김) 끝 줄 · 담는 곳으로 쓰지 않는다.
; `method verb owner: X`(이름이 verb)는 ERROR 가 `verb owner` 를 붙여 주므로 owner 는 이름에서 뺀다.
; 따옴표 이름(verb "take get" · verb "l*ook")은 별명 여럿 · 줄임표(*)가 든 글이라 이름으로 쓰지 않는다.
(ERROR (identifier) @_kw . (identifier) @name @def.method (#any-of? @_kw "method" "verb") (#not-eq? @name "owner"))
