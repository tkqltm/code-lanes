; VB.NET — Namespace 가 꾸러미, Imports 가 가져오기.
; VB 는 큰 · 작은 글자를 가리지 않지만 이름은 글자 그대로 견준다(lang.json note — 편집기가 선언의 글자로 맞춰 쓴다).

; 꾸러미 — Namespace A.B (파일의 첫 것)
(namespace_block name: [(identifier) (qualified_name)] @name) @package

; 정의 — Class · Structure · Interface 는 담는 곳. Inherits · Implements 는 부모
(class_block name: (identifier) @name) @def.class
(class_block name: (identifier) @name [(inherits_statement [(identifier) (qualified_name)] @base) (implements_statement [(identifier) (qualified_name)] @base)]) @def.class
(class_block name: (identifier) @name [(inherits_statement (generic_name name: (identifier) @base)) (implements_statement (generic_name name: (identifier) @base))]) @def.class
(structure_block name: (identifier) @name) @def.class
(structure_block name: (identifier) @name (implements_statement [(identifier) (qualified_name)] @base)) @def.class
(structure_block name: (identifier) @name (implements_statement (generic_name name: (identifier) @base))) @def.class
(interface_block name: (identifier) @name) @def.interface
(interface_block name: (identifier) @name (inherits_statement [(identifier) (qualified_name)] @base)) @def.interface
(interface_block name: (identifier) @name (inherits_statement (generic_name name: (identifier) @base))) @def.interface
(enum_block name: (identifier) @name) @def.type
(delegate_declaration name: (identifier) @name) @def.type

; Module(표준 모듈)은 담는 곳이지만 클래스가 아니다 — 그 안 Sub · Function 은 이름공간 맨 위 함수처럼 받는 쪽 없이 부른다
(module_block name: (identifier) @name) @def.module @listed

; Sub · Function — @def.function 으로 적으면 클래스 안은 메서드, Module 안은 맨 위 함수(top)가 된다.
; 매개변수 목록을 @args 로(Overloads 고르기 — Optional 은 기본값, ParamArray 는 남는 인자. lang.json arity). 목록이 없으면 모름
(method_declaration name: (identifier) @name parameters: (parameter_list)? @args) @def.function
(method_signature name: (identifier) @name parameters: (parameter_list)? @args) @def.function
(declare_declaration name: (identifier) @name parameters: (parameter_list)? @args) @def.function
(constructor_declaration name: _ @name parameters: (parameter_list)? @args) @def.function
; Property — 매개변수 있는 속성 Item(i) 은 부름 꼴로 쓴다(자기 클래스의 속성 부름이 남의 같은 이름 함수로 가지 않게).
; @args 를 달지 않는다 — x.Items(0) 은 속성 읽기 뒤 칸 고르기라 인자 수가 매개변수 수와 맞지 않는다(arity_walk 가 버리지 않게)
(property_declaration name: (identifier) @name) @def.function
(property_signature name: (identifier) @name) @def.function

; 변수 · 필드 · 매개변수 이름 — 부를 수 없는 정의로 적어 둔다: 배열 칸 arr(i) · 기본 속성 list(i) 가 Foo(x) 부름과 꼴이 같아서,
; 같은 이름의 가져온 함수로 잇지 않게(Pascal 과 같은 꾀). 이름이 타입 이름과 같으면(ByVal Modifiers As Modifiers) 적지 않는다 —
; 적으면 그 파일의 New Modifiers() 가 같은 이름 정의에 막혀 클래스로 가지 않는다
((variable_declarator name: (identifier) @name type: (_) @_t) @def.const (#not-eq? @name @_t))
((variable_declarator name: (identifier) @name !type value: (object_creation_expression type: (_) @_t)) @def.const (#not-eq? @name @_t))
(variable_declarator name: (identifier) @name !type !value) @def.const
((parameter name: (identifier) @name type: (_) @_t) @def.const (#not-eq? @name @_t))
(parameter name: (identifier) @name !type) @def.const

; 부름 — Foo(x) · obj.Foo(x) · Foo(Of T)(x). 인자 수는 괄호 목록의 자식 수
; With 블록의 .Foo() 는 받는 쪽(object)이 없어 잡지 않는다
(invocation_expression function: (identifier) @name arguments: (argument_list) @args) @call
(invocation_expression function: (generic_name name: (identifier) @name) arguments: (argument_list) @args) @call
(invocation_expression function: (member_access_expression object: (_) @recv member: (identifier) @name) arguments: (argument_list) @args) @call
(invocation_expression function: (member_access_expression object: (_) @recv member: (generic_name name: (identifier) @name)) arguments: (argument_list) @args) @call
; 괄호 없는 문장 부름 — Foo · obj.Foo · Call Foo(인자 0 — 이름 노드는 자식이 없다). 식 안의 괄호 없는 x = obj.Foo 는 속성 읽기와 꼴이 같아 잡지 않는다
(expression_statement (identifier) @name @args) @call
(expression_statement (member_access_expression object: (_) @recv member: (identifier) @name @args)) @call
(call_statement (identifier) @name @args) @call
(call_statement (member_access_expression object: (_) @recv member: (identifier) @name @args)) @call

; 만들기 — New Foo() · New A.B.Foo() · New Foo(Of T)()
(object_creation_expression type: [(identifier) (qualified_name)] @name) @new
(object_creation_expression type: (generic_name name: (identifier) @name)) @new
(object_creation_expression type: (qualified_name qualifier: (_) @recv name: (generic_name name: (identifier) @name))) @new

; 변수 타입 — Dim x As Foo · Dim x As New Foo() · Dim x = New Foo() · 필드 · 매개변수 · 속성.
; String · Integer 같은 기본 타입도 적는다 — 저장소 밖 타입이라 s.Replace() · s.Contains() 가 저장소의 같은 이름 메서드
; (Microsoft.VisualBasic Strings.Replace · Collection.Contains)로 가지 않고 멈춘다.
; 한정 이름 제네릭 Mono.Collections.Generic.Collection(Of T) 은 적지 않는다 — 끝 이름(Collection)만 남아 저장소의 같은 이름 클래스로 간다
(variable_declarator name: (identifier) @name type: [(identifier) (qualified_name) (primitive_type)] @type) @var
(variable_declarator name: (identifier) @name type: (generic_name name: (identifier) @type)) @var
(variable_declarator name: (identifier) @name !type value: (object_creation_expression type: [(identifier) (qualified_name)] @type)) @var
(variable_declarator name: (identifier) @name !type value: (object_creation_expression type: (generic_name name: (identifier) @type))) @var
(parameter name: (identifier) @name type: [(identifier) (qualified_name) (primitive_type)] @type) @var
(parameter name: (identifier) @name type: (generic_name name: (identifier) @type)) @var
(property_declaration name: (identifier) @name type: [(identifier) (qualified_name) (primitive_type)] @type) @var
(property_declaration name: (identifier) @name type: (generic_name name: (identifier) @type)) @var

; 가져오기 — Imports A.B 는 그 이름공간 · Module 을 연다 · Imports R = A.B.C 는 별칭.
; System 으로 시작하는 것은 밖으로 본다(저장소의 Namespace System 메꿈 · 시험 파일로 모든 Imports System 이 이어지지 않게).
; Microsoft 는 막지 않는다 — Microsoft.VisualBasic · Microsoft.CodeAnalysis 를 짓는 저장소가 VB 로 쓰여 있다
((imports_clause !alias name: [(identifier) (qualified_name)] @module @open) @import
  (#not-match? @module "^(?i:system)(\\.|$)"))
((imports_clause alias: (identifier) @alias name: [(identifier) (qualified_name)] @module) @import
  (#not-match? @module "^(?i:system)(\\.|$)"))

; 클래스 밖에 홀로 선 Sub · Function(ASP.NET <script runat="server"> 몸)은 문법이 받지 않아 통째로 못 읽은 자리(ERROR)가 된다 — 이름만 정의로 건진다.
; 맨 앞 Sub 는 문법이 이름(identifier)으로 읽는다. @_k 를 달지 않으면 첫 짝만 나온다. End Sub 뒤의 Sub 를 이름으로 잡지 않게 낱말을 거른다
((ERROR ["Sub" "Function"] @_k . (identifier) @name @def.function) (#not-match? @name "^(?i:sub|function|end|protected|private|public|friend|shared)$"))
((ERROR (identifier) @_k . (identifier) @name @def.function) (#match? @_k "^(?i:sub|function)$") (#not-match? @name "^(?i:sub|function|end|protected|private|public|friend|shared)$"))
