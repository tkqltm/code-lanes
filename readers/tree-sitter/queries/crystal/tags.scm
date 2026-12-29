; 이 문법(tree-sitter-crystal 0.1)은 class · def · 부름 · 대입 · 글만 안다.
; module · struct · lib · macro · def self.x · A::B · 블록 · if 는 못 읽어 낱말 문장 · ERROR 로 쪼개진다 — 쪼개진 꼴을 보고 줍는다.

; 정의
(class_declaration name: (identifier) @name) @def.class
(class_declaration name: (identifier) @name superclass: (identifier) @base) @def.class
((method_definition name: (identifier) @name) @def.function (#not-eq? @name "self"))
; def self.x — 이름이 몸 첫 문장으로 밀려난다
((method_definition name: (identifier) @_s body: (body . (expression_statement value: [(identifier) @name (call . name: (identifier) @name)]))) @def.function (#eq? @_s "self"))
; 매개변수에 기본값 · & · * 가 있으면 이름이 몸 첫 대입으로 밀려난다(self 뒤 ERROR 가 '.' 하나일 때만)
((method_definition name: (identifier) @_s . (ERROR) @_e . body: (body . (assignment . name: (identifier) @name))) @def.function (#eq? @_s "self") (#eq? @_e "."))
; def self.x(a : T) : R · def self.x : R — 이름이 self 뒤 ERROR('.' 로 시작) 의 첫 마디로 들어간다
((method_definition name: (identifier) @_s . (ERROR . [(identifier) @name (expression_statement value: [(identifier) @name (call . name: (identifier) @name)]) (assignment . name: (identifier) @name)]) @_e) @def.function (#eq? @_s "self") (#match? @_e "^[.]"))
; def 가 method_definition 이 되지 못하고 ERROR 에 흩어진 꼴 — def · self · '.' · 이름 / ERROR 끝 def 다음 self.이름(…)
(ERROR "def" . (identifier) @_s . (identifier) @name @def.function (#eq? @_s "self"))
((ERROR "def" .) . (expression_statement value: (call (identifier) @_s . name: (identifier) @name)) @def.function (#eq? @_s "self"))
; module · struct · enum · lib 이름(몸은 못 묶는다), macro · fun 이름
; 부모 없이 쓴 형제 꼴은 ERROR 아래(파일 뿌리가 ERROR 인 때 등)에서 맞지 않아 (ERROR …) 판을 따로 둔다((_ …) 도 ERROR 를 잡지 못한다)
((expression_statement value: (identifier) @_k) . (expression_statement value: (identifier) @name) @def.module @listed (#eq? @_k "module"))
((expression_statement value: (identifier) @_k) . (expression_statement value: (identifier) @name) @def.class (#any-of? @_k "struct" "enum" "lib"))
((expression_statement value: (identifier) @_k) . (expression_statement value: [(identifier) @name (call . name: (identifier) @name)]) @def.macro (#eq? @_k "macro"))
((expression_statement value: (identifier) @_k) . (expression_statement value: (call . name: (identifier) @name)) @def.function (#eq? @_k "fun"))
(ERROR (expression_statement value: (identifier) @_k) . (expression_statement value: (identifier) @name) @def.module @listed (#eq? @_k "module"))
(ERROR (expression_statement value: (identifier) @_k) . (expression_statement value: (identifier) @name) @def.class (#any-of? @_k "struct" "enum" "lib"))
(ERROR (expression_statement value: (identifier) @_k) . (expression_statement value: [(identifier) @name (call . name: (identifier) @name)]) @def.macro (#eq? @_k "macro"))
(ERROR (expression_statement value: (identifier) @_k) . (expression_statement value: (call . name: (identifier) @name)) @def.function (#eq? @_k "fun"))
; module A::B · struct A::B — "A" ":" ":B" 가 ERROR 하나로 묶인다. 그 ERROR 글이 꼭 A::B 꼴일 때만 이름으로 쓴다
((expression_statement value: (identifier) @_k) . (ERROR) @name @def.module @listed (#eq? @_k "module") (#match? @name "^[A-Z][A-Za-z0-9_]*(::[A-Z][A-Za-z0-9_]*)+$"))
((expression_statement value: (identifier) @_k) . (ERROR) @name @def.class (#any-of? @_k "struct" "enum" "lib") (#match? @name "^[A-Z][A-Za-z0-9_]*(::[A-Z][A-Za-z0-9_]*)+$"))
; module Foo(T) · struct Foo(T) — 이름이 부름으로 읽힌다
((expression_statement value: (identifier) @_k) . (expression_statement value: (call . name: (identifier) @name arguments: (arguments))) @def.module @listed (#eq? @_k "module") (#match? @name "^[A-Z]"))
((expression_statement value: (identifier) @_k) . (expression_statement value: (call . name: (identifier) @name arguments: (arguments))) @def.class (#eq? @_k "struct") (#match? @name "^[A-Z]"))

; 부름 — Foo.new 는 만들기
((call . name: (identifier) @name) @call (#not-any-of? @name "new" "require" "include" "extend" "raise" "property" "getter" "setter" "record"))
((call (identifier) @recv name: (identifier) @name) @call (#not-eq? @name "new"))
((call (identifier) @name name: (identifier) @_n) @new (#eq? @_n "new") (#match? @name "^[A-Z]"))
; A::B.f() 는 "A" · ":B" · "f()" 로 쪼개진다 — 받는 쪽 없는 부름으로 잘못 잇지 않게 ":B" 를 받는 쪽으로 단다
(_ (type) @recv . (expression_statement value: (call . name: (identifier) @name)) @call (#not-any-of? @name "new" "require" "include" "extend" "raise" "property" "getter" "setter" "record"))
(_ (ERROR (type) @recv .) . (expression_statement value: (call . name: (identifier) @name)) @call (#not-any-of? @name "new" "require" "include" "extend" "raise" "property" "getter" "setter" "record"))
(ERROR (type) @recv . (expression_statement value: (call . name: (identifier) @name)) @call (#not-any-of? @name "new" "require" "include" "extend" "raise" "property" "getter" "setter" "record"))
(ERROR (ERROR (type) @recv .) . (expression_statement value: (call . name: (identifier) @name)) @call (#not-any-of? @name "new" "require" "include" "extend" "raise" "property" "getter" "setter" "record"))

; 변수 타입 — x = Foo.new · 매개변수 x : Foo
(assignment name: (identifier) @name value: (call (identifier) @type name: (identifier) @_n) (#eq? @_n "new") (#match? @type "^[A-Z]")) @var
(parameter name: (identifier) @name (identifier) @type (#match? @type "^[A-Z]")) @var

; 가져오기 — require "./x"(이 문법은 require 와 글을 두 문장으로 읽는다).
; require 는 이름을 묶지 않고 그 파일을 다 연다(@open) — 파일 이름이 받는 쪽 별칭이 되지 않게
((expression_statement value: (identifier) @_r) . (expression_statement value: (string) @path @open) @import (#eq? @_r "require"))
(ERROR (expression_statement value: (identifier) @_r) . (expression_statement value: (string) @path @open) @import (#eq? @_r "require"))
((call . name: (identifier) @_r arguments: (arguments . (string) @path @open)) @import (#eq? @_r "require"))
