; 정의 — contract · interface · library 가 담는 곳, is A, B 가 부모. library 는 부름의 과녁이 아니라 module 이고 이름만 찾기에 나열한다(@listed)
(contract_declaration name: (identifier) @name) @def.class
(contract_declaration name: (identifier) @name (inheritance_specifier ancestor: (user_defined_type) @base)) @def.class
(interface_declaration name: (identifier) @name) @def.interface
(interface_declaration name: (identifier) @name (inheritance_specifier ancestor: (user_defined_type) @base)) @def.interface
(library_declaration name: (identifier) @name) @def.module @listed
(struct_declaration name: (identifier) @name) @def.class
; event · error 선언 — emit X(…) · revert X(…) 로 쓰는 이름. 부를 수 있는 정의가 아니라 type 으로 적는다(같은 이름의 형 바꾸기 · 함수 부름이 이리로 가지 않게)
(event_definition name: (identifier) @name) @def.type
(error_declaration name: (identifier) @name) @def.type
; 매개변수는 정의 노드에 바로 붙은 parameter(돌려주는 값은 return_type_definition 안) — lang.json arity.kinds 로 센다(덮어쓰기 고르기)
(function_definition name: (identifier) @name) @def.function @args
(modifier_definition name: (identifier) @name) @def.function @args
; 이름 없는 몸 — 그 안의 부름이 파일 맨 위 것으로 적히지 않게 열쇠말을 이름으로 둔다. 이름으로 부르는 것이 아니라
; 받는 쪽을 모르는 부름(p.receive())의 후보에 넣지 않는다(@def.element). 옛 꼴 function() 은 이름이 될 글이 없어 뺀다
(constructor_definition "constructor" @name) @def.element @args
(fallback_receive_definition ["receive" "fallback"] @name) @def.element @args

; 부름 — 받는 쪽 없는 부름은 자기 계약 · 부모 것과 {고른 이름}만(bare=self). Foo(x) 는 형 바꾸기일 수도 있다
; (인터페이스는 부를 수 있는 과녁이 아니라 잇지 않는다). emit · revert 는 뺀다
; 인자는 부름 노드에 바로 붙은 call_argument, f({a: 1, b: 2}) 는 그 안의 call_struct_argument 수
(call_expression function: (expression (identifier) @name)) @call @args
(call_expression function: (expression (identifier) @name) (call_argument (call_struct_argument)) @args) @call
((call_expression function: (expression (member_expression object: (_) @recv property: (identifier) @name))) @call @args (#not-match? @recv "^[A-Z][A-Za-z0-9_]*\\("))
((call_expression function: (expression (member_expression object: (_) @recv property: (identifier) @name)) (call_argument (call_struct_argument)) @args) @call (#not-match? @recv "^[A-Z][A-Za-z0-9_]*\\("))
; IFoo(addr).f() — 형 바꾼 타입이 받는 쪽
((call_expression function: (expression (member_expression object: (expression (call_expression function: (expression (identifier) @recv) . (call_argument) .)) property: (identifier) @name))) @call @args (#match? @recv "^[A-Z]"))
(call_expression function: (expression (new_expression name: (type_name) @name))) @new
; new A.B() 는 이 문법에서 (new A).B() 로 읽힌다 — A 를 받는 쪽, B 를 만드는 타입으로
(call_expression function: (expression (member_expression object: (expression (new_expression name: (type_name) @recv)) property: (identifier) @name))) @new
; 함수에 붙인 modifier(onlyOwner) · 생성자의 부모 생성자 Base(1)(만들기로 — 부모에서 찾지 않고 가져온 것에서)
((modifier_invocation . (identifier) @name) @call @args (#match? @name "^[a-z_]"))
((modifier_invocation . (identifier) @name) @new (#match? @name "^[A-Z]"))

; 변수 타입
(variable_declaration type: (type_name (user_defined_type) @type) name: (identifier) @name) @var
(state_variable_declaration type: (type_name (user_defined_type) @type) name: (identifier) @name) @var
(parameter type: (type_name (user_defined_type) @type) name: (identifier) @name) @var

; 가져오기 — import "x.sol" 은 그 파일(과 그 파일이 가져온 것)의 이름을 다 연다(@open),
; import {A, B as C} from 는 고른 이름, import * as X from · import "x" as X 는 별칭
(import_directive !import_name !alias source: (string) @path @open) @import
(import_directive import_name: (identifier) @item source: (string) @path) @import
(import_directive import_name: (identifier) alias: (identifier) @item source: (string) @path) @import
(import_directive !import_name alias: (identifier) @alias source: (string) @path) @import
(import_directive !import_name source: (string) @path alias: (identifier) @alias) @import

; 값의 이름(찾기에만 나열 — @def.value): 파일 · 계약의 constant, immutable, enum 의 원소.
; enum · type X is Y 는 별칭으로 둔다 — 아는 타입이 되면 using Lib for Mode 로 붙인 m.f() 가 그 타입에서 멈춰 Lib 를 못 찾는다.
; 보통 상태 변수는 뺀다 — 다른 언어의 static 아닌 필드와 같다
(constant_variable_declaration name: (identifier) @name) @def.value
(state_variable_declaration ["constant" (immutable)] name: (identifier) @name) @def.value
(enum_body (enum_value) @name @def.value)
(user_defined_type_definition name: (identifier) @name) @def.alias
(enum_declaration name: (identifier) @name) @def.alias
(enum_declaration name: (identifier) @name) @scope
; 값의 이름 끝
