; 자리(필드)로 가려지는 안쪽 부모는 `_` 로 둔다 — 부모 종류를 다 적은 무늬는 짓는 값이 크다
; 정의 — class A::B 는 A 가 담는 곳. 여러 파일에서 다시 연 클래스 · 모듈도 같은 이름으로 모인다
; module 은 함수 · 클래스가 아니라 @listed 로 찾기에 나열한다(다시 연 module Rack 도 파일마다 한 줄)
(class name: [(constant) (scope_resolution)] @name) @def.class
(class name: [(constant) (scope_resolution)] @name superclass: (superclass [(constant) (scope_resolution)] @base)) @def.class
(module name: [(constant) (scope_resolution)] @name) @def.module @listed
; include · extend · prepend 한 모듈은 부모처럼(받는 쪽 없는 부름을 거기서 찾는다)
(class name: [(constant) (scope_resolution)] @name
  body: (_ (_ !receiver method: (identifier) @_i arguments: (_ [(constant) (scope_resolution)] @base)))
  (#any-of? @_i "include" "prepend")) @def.class
(class name: [(constant) (scope_resolution)] @name
  body: (_ (_ !receiver method: (identifier) @_i arguments: (_ [(constant) (scope_resolution)] @base.extend)))
  (#eq? @_i "extend")) @def.class
(module name: [(constant) (scope_resolution)] @name
  body: (_ (_ !receiver method: (identifier) @_i arguments: (_ [(constant) (scope_resolution)] @base)))
  (#any-of? @_i "include" "prepend")) @def.module @listed
(module name: [(constant) (scope_resolution)] @name
  body: (_ (_ !receiver method: (identifier) @_i arguments: (_ [(constant) (scope_resolution)] @base.extend)))
  (#eq? @_i "extend")) @def.module @listed
(method name: (_) @name) @def.function
(singleton_method name: (_) @name) @def.function @single
; class << self 안의 def 도 클래스 자신의 메서드(@single)다
(singleton_class value: (self) body: (_ (method name: (_) @name) @def.function @single))
(alias name: (identifier) @name) @def.function
; attr_reader · attr_accessor 가 만든 읽기 메서드(attr_writer 는 `a=` 라 아니다) · alias_method :새이름, :옛이름 의 새 이름 — 몸 없이 기호 자리가 정의다
(call !receiver method: (identifier) @_a arguments: (_ (simple_symbol) @name @def.function) (#any-of? @_a "attr_reader" "attr_accessor"))
(call !receiver method: (identifier) @_a arguments: (_ . (simple_symbol) @name @def.function) (#eq? @_a "alias_method"))
; class << self 안의 attr · alias_method 는 클래스 자신의 메서드(@single)다
(singleton_class value: (self) body: (_ (_ !receiver method: (identifier) @_a arguments: (_ (simple_symbol) @name @def.function @single)) (#any-of? @_a "attr_reader" "attr_accessor")))
(singleton_class value: (self) body: (_ (_ !receiver method: (identifier) @_a arguments: (_ . (simple_symbol) @name @def.function @single)) (#eq? @_a "alias_method")))

; 부름 — 받는 쪽 없는 부름은 self 의 메서드(같은 클래스의 다른 파일 · 부모 · 섞은 모듈)
(call !receiver method: (identifier) @name
  (#not-any-of? @name "require" "require_relative" "load" "autoload" "include" "extend" "prepend" "attr_accessor" "attr_reader" "attr_writer" "private" "protected" "public" "module_function" "private_constant" "raise" "puts" "print" "p" "lambda" "proc" "loop" "new")) @call
(call receiver: (_) @recv method: (identifier) @name (#not-eq? @name "new")) @call
; 뒤에 다른 문장이 오는 맨 이름(값으로 쓰이지 않으니 메서드 부름)
(body_statement (identifier) @name @call . (_) (#not-any-of? @name "private" "protected" "public" "module_function"))
(block_body (identifier) @name @call . (_) (#not-any-of? @name "private" "protected" "public" "module_function"))
(then (identifier) @name @call . (_) (#not-any-of? @name "private" "protected" "public" "module_function"))
(else (identifier) @name @call . (_) (#not-any-of? @name "private" "protected" "public" "module_function"))
; 클래스 · 모듈 몸의 문장 부름(@body) — self 가 그 클래스 · 모듈이다. 블록 · 인자 · 메서드 몸 안은 아니다(instance_eval 같은 것이 self 를 바꾼다)
(class body: (_ (_ !receiver method: (identifier) @name
  (#not-any-of? @name "require" "require_relative" "load" "autoload" "include" "extend" "prepend" "attr_accessor" "attr_reader" "attr_writer" "private" "protected" "public" "module_function" "private_constant" "raise" "puts" "print" "p" "lambda" "proc" "loop" "new")) @call @body))
(module body: (_ (_ !receiver method: (identifier) @name
  (#not-any-of? @name "require" "require_relative" "load" "autoload" "include" "extend" "prepend" "attr_accessor" "attr_reader" "attr_writer" "private" "protected" "public" "module_function" "private_constant" "raise" "puts" "print" "p" "lambda" "proc" "loop" "new")) @call @body))
; 만든 값 대입 — x = Foo.new · x = A::B.new(…). 지역 변수 이름을 정하는 모든 자리(@bound)를 함께 적는다 — 하나라도 놓치면 틀린 선이 되니 넉넉히
(assignment left: (identifier) @name right: (_ receiver: [(constant) (scope_resolution)] @type method: (identifier) @_n (#eq? @_n "new"))) @made
(assignment left: (_) @bound)
(operator_assignment left: (_) @bound)
(method_parameters) @bound
(block_parameters) @bound
(lambda_parameters) @bound
(for pattern: (_) @bound)
(exception_variable (_) @bound)
(in_clause pattern: (_) @bound)
(match_pattern pattern: (_) @bound)
(test_pattern pattern: (_) @bound)
; 인스턴스 변수 — 한 클래스 안에서(spec 파일은 파일에서) @x 에 넣는 자리가 모두 같은 Foo.new 일 때만 그 타입이다(new-ivar). nil 은 세지 않는다. 쓰는 모든 자리와 밖에서 넣는 길을 @field.bound 로
(assignment left: (instance_variable) @name right: (_ receiver: [(constant) (scope_resolution)] @type method: (identifier) @_n (#eq? @_n "new"))) @field
(operator_assignment left: (instance_variable) @name operator: "||=" right: (_ receiver: [(constant) (scope_resolution)] @type method: (identifier) @_n (#eq? @_n "new"))) @field
(assignment left: (instance_variable) @name right: (nil) @type) @field
(assignment left: (instance_variable) @name) @field.bound
(operator_assignment left: (instance_variable) @name) @field.bound
(left_assignment_list (instance_variable) @name) @field.bound
(destructured_left_assignment (instance_variable) @name) @field.bound
(rest_assignment (instance_variable) @name) @field.bound
(exception_variable (instance_variable) @name) @field.bound
(for pattern: (instance_variable) @name) @field.bound
(call !receiver method: (identifier) @_a arguments: (_ (simple_symbol) @name) (#any-of? @_a "attr_accessor" "attr_writer")) @field.bound
(call method: (identifier) @_a arguments: (_ . (simple_symbol) @name) (#eq? @_a "instance_variable_set")) @field.bound
; Foo.new · A::B.new
(call receiver: [(constant) (scope_resolution)] @name method: (identifier) @_n (#eq? @_n "new")) @new

; 가져오기 — require_relative 는 쓴 파일 폴더에서, require 는 lib · test · spec 에서. 파일 이름을 다 연다
(call !receiver method: (identifier) @_r @open arguments: (_ . (string . (string_content) @path .) .) (#eq? @_r "require_relative")) @import
(call !receiver method: (identifier) @_r @open arguments: (_ . (string . (string_content) @module .) .) (#eq? @_r "require")) @import

; 값의 이름(찾기에만 나열 — @def.value): 상수 · 전역 변수. 람다를 담았으면 함수다(`->(x) { … }` · `lambda { … }` · `proc { … }`)
(assignment left: [(constant) (global_variable) (scope_resolution)] @name right: (_) @from) @def.value
(operator_assignment left: [(constant) (global_variable)] @name) @def.value
(left_assignment_list (constant) @name @def.value)
((assignment left: [(constant) (global_variable) (scope_resolution)] @name right: (call) @_c) @def.held (#match? @_c "^(lambda|proc)\\s*(\\{|do\\b)"))
; 값의 이름 끝
