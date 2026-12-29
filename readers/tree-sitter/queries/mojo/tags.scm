; 정의 — fn · def 는 struct · trait · __extension 몸 안이면 메서드
(function_definition name: (_) @name) @def.function
; 인자 수(겹이름 고르기, lang.json overload) — 첫 매개변수가 self 인 메서드는 세지 않는다(부름 o.f(x) 는 self 를 안 적어 한 칸 어긋난다 → 모름)
(function_definition name: (_) @name parameters: (parameters) @args (#not-match? @args "^\\([^,)]*\\bself\\b")) @def.function
(struct_definition name: (_) @name) @def.class
(struct_definition name: (_) @name traits: (conformance_list (conformance (identifier) @base))) @def.class
(enum_definition name: (_) @name) @def.class
(trait_definition name: (_) @name) @def.interface
(trait_definition name: (_) @name traits: (conformance_list (conformance (identifier) @base))) @def.interface
(extension_definition name: (_) @name) @scope
; alias · comptime 상수는 파일 맨 위와 struct · trait · enum · __extension 몸에 적은 것만(함수 몸 안 것은 그 함수의 지역 이름)
(module (assignment binding: ["alias" "comptime"] left: (pattern [(identifier) @name (parametric_pattern (identifier) @name)])) @def.const @listed)
(struct_definition body: (block (assignment binding: ["alias" "comptime"] left: (pattern [(identifier) @name (parametric_pattern (identifier) @name)])) @def.const))
(trait_definition body: (block (assignment binding: ["alias" "comptime"] left: (pattern [(identifier) @name (parametric_pattern (identifier) @name)])) @def.const))
(enum_definition body: (block (assignment binding: ["alias" "comptime"] left: (pattern [(identifier) @name (parametric_pattern (identifier) @name)])) @def.const))
(extension_definition body: (block (assignment binding: ["alias" "comptime"] left: (pattern [(identifier) @name (parametric_pattern (identifier) @name)])) @def.const))

; 부름 — Foo() 도 부름(struct 과녁). f[T](x) · List[Int]() 처럼 매개변수를 단 부름도
(call function: (identifier) @name) @call
(call function: (attribute object: (_) @recv attribute: (identifier) @name)) @call
(call function: (subscript value: (identifier) @name)) @call
(call function: (subscript value: (attribute object: (_) @recv attribute: (identifier) @name))) @call
; 인자 수(겹이름 고르기) — 인자 글에 * 가 든 부름(a * b · *xs)은 세지 않는다(모름 → 인자 수로 못 가르면 overload-file).
; rest '*' 는 글로 보므로 세면 가변 판만 맞는 것으로 쳐서, 가변 판이 없으면 첫 정의 줄로 간다
(call function: (identifier) @name arguments: (argument_list) @args (#not-match? @args "\\*")) @call
(call function: (attribute object: (_) @recv attribute: (identifier) @name) arguments: (argument_list) @args (#not-match? @args "\\*")) @call
(call function: (subscript value: (identifier) @name) arguments: (argument_list) @args (#not-match? @args "\\*")) @call
(call function: (subscript value: (attribute object: (_) @recv attribute: (identifier) @name)) arguments: (argument_list) @args (#not-match? @args "\\*")) @call

; 변수 타입 — 매개변수 x: Foo · var x: Foo[T] · var x = Foo(…)
; 타입 매개변수로 적은 매개변수(fn f[W: Writer](mut w: W))는 W 대신 묶은 trait(Writer)를 타입으로 — 한 글자 W · T 는 그냥 타입으로 잡지 않는다
; (한 파일에 w: W · w: T 가 섞이면 타입이 엇갈려 버려지고 저장소의 같은 이름 메서드로 짐작해 가던 것을 막는다)
(parameter name: (identifier) @name type: (identifier) @type (#not-match? @type "^[A-Z]$")) @var
(function_definition
  type_parameters: (type_parameters (parameter name: (identifier) @_tp type: (identifier) @type))
  parameters: (parameters (parameter name: (identifier) @name type: (identifier) @_pt))
  (#eq? @_tp @_pt)) @var
(parameter name: (identifier) @name type: (subscript value: (identifier) @type)) @var
(assignment left: (pattern (identifier) @name) type: (identifier) @type) @var
(assignment left: (pattern (identifier) @name) type: (subscript value: (identifier) @type)) @var
(assignment left: (pattern (identifier) @name) right: (call function: (identifier) @type) (#match? @type "^[A-Z]")) @var
(assignment left: (pattern (identifier) @name) right: (call function: (subscript value: (identifier) @type)) (#match? @type "^[A-Z]")) @var
(assignment left: (pattern (identifier) @name) right: (call function: (attribute attribute: (identifier) @type)) (#match? @type "^[A-Z]")) @var

; 가져오기
(import_statement (dotted_name) @module) @import
(import_statement (aliased_import name: (dotted_name) @module alias: (identifier) @alias)) @import
(import_from_statement module: (_) @module (dotted_name) @item) @import
(import_from_statement module: (_) @module (aliased_import name: (dotted_name) @item.name alias: (identifier) @item)) @import
(import_from_statement module: (_) @module (wildcard_import) @item) @import

; 이름에 대입 — 모듈 수준 것만 쓴다(lang.json module.rebind_out)
(assignment left: (pattern (identifier) @rebind) right: (_))
