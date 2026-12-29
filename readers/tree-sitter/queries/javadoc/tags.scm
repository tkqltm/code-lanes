; 정의 없음 — 문서 주석은 아무것도 정의하지 않는다(어느 선언에 붙은 주석인지도 이 문법은 모른다)

; 가리킴 — {@link a.b.X} · {@link X#m} · {@value X#F} · @see a.b.X 의 타입 이름(a.b.X 는 꾸러미 a.b 의 X)
(reference (type) @name @call)
; {@link X} · @see X — # 없는 이름 하나는 문법이 member 로 읽는다. 큰 글자로 시작하는 것만 타입으로 본다(#m · m 은 이 클래스의 멤버)
((reference (member (identifier) @name)) @call
  (#match? @call "^[A-Z]")
  (#match? @name "^[A-Z]"))
; X#F · X#m — 타입 X 의 멤버. X#m(A, B) 는 매개변수 수로 겹이름을 가린다(m() 은 0, 괄호 없는 m 은 모름)
(reference (type) @recv (member (identifier) @name)) @call
(reference (type) @recv (member (method (identifier) @name (parameters) @args))) @call
((reference (type) @recv (member (method (identifier) @name) @args)) @call
  (#match? @args "\\(\\s*\\)$"))
; @throws · @exception · @uses · @provides · @serialField 의 타입
(throws_tag exception_type: (type) @name @call)
(uses_tag service_type: (type) @name @call)
(provides_tag service_type: (type) @name @call)
(serial_field_tag field_type: (type) @name @call)
