; 정의
(function_definition name: (identifier) @name) @def.function
(class_definition name: (identifier) @name) @def.class
(class_definition
  name: (identifier) @name
  superclasses: (argument_list [(identifier) (attribute)] @base)) @def.class

; 부름 — Foo() 도 부름(클래스 과녁)
(call function: (identifier) @name) @call
(call function: (attribute object: (_) @recv attribute: (identifier) @name)) @call

; 가져오기
(import_statement name: (dotted_name) @module) @import
(import_statement name: (aliased_import name: (dotted_name) @module alias: (identifier) @alias)) @import
(import_from_statement module_name: (_) @module name: (dotted_name) @item) @import
(import_from_statement module_name: (_) @module name: (aliased_import name: (dotted_name) @item.name alias: (identifier) @item)) @import
(import_from_statement module_name: (_) @module (wildcard_import) @item) @import

; 이름에 대입 — 모듈 수준 것만 쓴다(lang.json module.rebind_out). 가져온 뒤의 대입은 그 파일의 속성을 바꾼다
(assignment left: (identifier) @rebind right: (_))
(assignment left: (pattern_list (identifier) @rebind) right: (_))
(assignment left: (tuple_pattern (identifier) @rebind) right: (_))

; 만든 값 대입(lang.json new_assign) — `x = Foo()` · `x = m.Foo()` 로 변수가 한 클래스의 값이 된다. 적어 둔 타입(`x: Base = Foo()`)이 있으면 만든 값이 아니다(적은 타입이 정적 타입이다)
(assignment left: (identifier) @name !type right: (call function: (identifier) @type)) @made
(assignment left: (identifier) @name !type right: (call function: (attribute) @type)) @made
; 변수 이름을 정하는 모든 자리 — 놓치면 틀린 선이 되니 넉넉히(속성 · 아래첨자 · 부름 속은 빼고 안의 이름을 모두 적는다)
(assignment left: (_) @bound)
(augmented_assignment left: (_) @bound)
(named_expression name: (_) @bound)
(parameters) @bound
(lambda_parameters) @bound
(for_statement left: (_) @bound)
(for_in_clause left: (_) @bound)
(as_pattern alias: (_) @bound)
(except_clause (identifier) @bound)
(case_clause (case_pattern) @bound)
(delete_statement (_) @bound)
(global_statement (identifier) @bound.file)
(nonlocal_statement (identifier) @bound.file)

; 필드 타입(lang.json field_types) — 클래스 본문 `x: Foo` · `x = Foo()`, 메서드 안 `self.x = Foo()` · `self.x: Foo = …` · 매개변수를 그대로 담는 `self.x = x`(x: Foo).
; 필드에 쓰는 모든 자리를 @field.bound 로 적는다 — 한 자리라도 타입을 모르면(None · 다른 부름 · 풀어 담기 · +=) 그 필드는 타입이 없다. 타입은 이름 하나 · `m.Foo` 만(Optional[Foo] · "Foo" 문자열은 모르는 자리)
(class_definition body: (block (expression_statement (assignment left: (identifier) @name type: (type [(identifier) (attribute)] @type)) @field)))
(class_definition body: (block (expression_statement (assignment left: (identifier) @name !type right: (call function: [(identifier) (attribute)] @type)) @field)))
(class_definition body: (block (expression_statement (assignment left: (identifier) @name) @field.bound)))
(class_definition body: (block (expression_statement (augmented_assignment left: (identifier) @name) @field.bound)))
(assignment left: (attribute object: (identifier) @_s attribute: (identifier) @name) type: (type [(identifier) (attribute)] @type) (#match? @_s "^(self|cls)$")) @field
(assignment left: (attribute object: (identifier) @_s attribute: (identifier) @name) !type right: (call function: [(identifier) (attribute)] @type) (#match? @_s "^(self|cls)$")) @field
; `self.x = None` · 클래스 본문 `x = None` — 타입이 없는 자리지만 다른 자리가 한 타입이면 그 타입으로 본다(방식 field-type-none). @type 글이 "None" 이면 extract 가 중립으로 센다
(assignment left: (attribute object: (identifier) @_s attribute: (identifier) @name) !type right: (none) @type (#match? @_s "^(self|cls)$")) @field
(class_definition body: (block (expression_statement (assignment left: (identifier) @name !type right: (none) @type) @field)))
(function_definition parameters: (parameters [(typed_parameter (identifier) @_p type: (type [(identifier) (attribute)] @type)) (typed_default_parameter name: (identifier) @_p type: (type [(identifier) (attribute)] @type))]) body: (block (expression_statement (assignment left: (attribute object: (identifier) @_s attribute: (identifier) @name) right: (identifier) @_v) @field)) (#eq? @_v @_p) (#match? @_s "^(self|cls)$"))
(assignment left: (attribute object: (identifier) @_s attribute: (identifier) @name) (#match? @_s "^(self|cls)$")) @field.bound
(augmented_assignment left: (attribute object: (identifier) @_s attribute: (identifier) @name) (#match? @_s "^(self|cls)$")) @field.bound
(assignment left: (pattern_list (attribute object: (identifier) @_s attribute: (identifier) @name)) (#match? @_s "^(self|cls)$")) @field.bound
(assignment left: (tuple_pattern (attribute object: (identifier) @_s attribute: (identifier) @name)) (#match? @_s "^(self|cls)$")) @field.bound
(for_statement left: [(attribute object: (identifier) @_s attribute: (identifier) @name) (pattern_list (attribute object: (identifier) @_s attribute: (identifier) @name))] (#match? @_s "^(self|cls)$")) @field.bound
(for_in_clause left: [(attribute object: (identifier) @_s attribute: (identifier) @name) (pattern_list (attribute object: (identifier) @_s attribute: (identifier) @name))] (#match? @_s "^(self|cls)$")) @field.bound
(as_pattern_target (attribute object: (identifier) @_s attribute: (identifier) @name) (#match? @_s "^(self|cls)$")) @field.bound
(delete_statement (attribute object: (identifier) @_s attribute: (identifier) @name) (#match? @_s "^(self|cls)$")) @field.bound

; 값의 이름(찾기에만 나열 — @def.value): 모듈의 변수(맨 위 if · try 안까지) · 클래스의 변수. 함수 안의 것은 읽개가 버린다(lang.json value_block). lambda 를 담았으면 함수다(func_values)
(assignment left: (identifier) @name right: (_) @from) @def.value
(assignment left: (pattern_list (identifier) @name @def.value))
(type_alias_statement left: (type [(identifier) @name (generic_type . (identifier) @name)])) @def.alias
; 값의 이름 끝
