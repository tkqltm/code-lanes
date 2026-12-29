; 정의 — 메시지(hello = …)와 용어(-brand = …). 용어 이름은 앞 '-' 까지 이름이다(부를 때도 { -brand } 로 쓴다).
; 종류를 def.macro 로 둔 까닭: 끌어 쓰는 자리(부름)가 닿는 갈래(callable)여야 한다(kconfig 와 같은 관례). 메시지 · 용어는 이름 붙인 글 조각이다.
; Fluent 규칙대로 메시지는 값이나 속성(.attr)이, 용어는 값이 있어야 정의다(빈 'key =' 는 못 쓰는 항목).
; 정의 글이 '이름 =' 으로 시작할 때만 — 문법이 못 읽은 자리를 건너뛰고 만든 가짜 정의(FreeMarker '<#assign x = 1>' 의 assign)는 뺀다
((message id: (identifier) @name value: (pattern)) @def.macro
  (#match? @def.macro "^[A-Za-z][A-Za-z0-9_-]*[ \t]*="))
((message id: (identifier) @name !value attributes: (attributes)) @def.macro
  (#match? @def.macro "^[A-Za-z][A-Za-z0-9_-]*[ \t]*="))
((term id: (term_identifier) @name value: (pattern)) @def.macro
  (#match? @def.macro "^-[A-Za-z][A-Za-z0-9_-]*[ \t]*="))

; 부름 — 다른 메시지 · 용어를 끌어 쓰는 자리 { other } · { other.attr } · { -brand } · { -brand(case: "x") }.
; 어느 파일끼리 한 묶음(bundle)인지는 프로그램 코드가 정하므로 같은 파일 안에서만 잇는다(lang.json scope=file).
; NUMBER() · DATETIME() 같은 함수는 프로그램 쪽(JS · Rust)에 있어 잡지 않는다
(message_reference id: (identifier) @name) @call
(term_reference id: (term_identifier) @name) @call
