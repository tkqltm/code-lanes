; 꾸러미
(package_declaration [(identifier) (scoped_identifier)] @name) @package

; 정의
(class_declaration name: (identifier) @name) @def.class
(class_declaration name: (identifier) @name superclass: (superclass [(type_identifier) (scoped_type_identifier)] @base)) @def.class
(class_declaration name: (identifier) @name superclass: (superclass (generic_type [(type_identifier) (scoped_type_identifier)] @base))) @def.class
(class_declaration name: (identifier) @name interfaces: (super_interfaces (type_list [(type_identifier) (scoped_type_identifier)] @base))) @def.class
(class_declaration name: (identifier) @name interfaces: (super_interfaces (type_list (generic_type [(type_identifier) (scoped_type_identifier)] @base)))) @def.class
; `extends Foo` 글 전체도 부모로 하나 더 적는다 — 어디에도 없는 이름(extendsFoo)이라, 변수의 타입에 없는 메서드를 부모에서 찾은 줄은 확정(typed-var-strict)이
; 되지 못하고 추정으로 남는다. 이 문법은 클래스 안 메서드를 자주 못 읽어(제 것이 있는데 부모 것으로 감) 부모 이름이 밖 타입과 겹치기도 한다(java.nio 의 Path)
(class_declaration name: (identifier) @name superclass: (superclass) @base) @def.class
(class_declaration name: (identifier) @name interfaces: (super_interfaces) @base) @def.class
(interface_declaration name: (identifier) @name (extends_interfaces) @base) @def.interface
(interface_declaration name: (identifier) @name) @def.interface
(interface_declaration name: (identifier) @name (extends_interfaces (type_list [(type_identifier) (scoped_type_identifier)] @base))) @def.interface
(enum_declaration name: (identifier) @name) @def.class
(record_declaration name: (identifier) @name) @def.class
(annotation_type_declaration name: (identifier) @name) @def.interface
; 이 문법은 부모 · 갈래 종류를 다 적은 무늬를 짓고 맞추는 값이 크다 — 자리(필드)로 가려지는 부모는 `_` 로, 종류 갈래는 `#kind?` 로 뒤에 본다
; 매개변수 목록과 부름의 인자 목록을 @args 로(lang.json arity — 겹이름은 인자 수로 가른다. `String x = 1` 처럼 기본값 있는 매개변수는 빼도 되는 자리)
; 타입 없는 매개변수가 섞인 목록 `f(a, b)` 는 한 매개변수(타입 a 이름 b)로 읽히므로 인자 수를 세지 않는다(lang.json arity.bare_unknown)
(method_declaration name: (identifier) @name parameters: (formal_parameters) @args (#not-match? @name "^_Q_+$")) @def.method
; Spock 시험 `def '문자열'() { … }` 는 생성자로 읽혀 이름이 키워드 def 로 나온다 — 정의가 아니다.
; 읽기 전에 메서드 이름 자리의 글은 `_Q___` 로 바뀌어 오므로(extract::fix_quotes) 그 이름의 메서드도 정의가 아니다
(constructor_declaration name: (identifier) @name parameters: (formal_parameters) @args (#not-eq? @name "def")) @def.method
(function_definition name: (identifier) @name) @def.function

; 못 읽은 자리에서 되찾는 정의 — 이 문법은 Java 문법을 고친 것이라 몸 하나를 못 읽으면(`assert x` · `?.` · 괄호 없는 부름) 클래스 전체가 ERROR 가 되고
; 머리 `class Foo` 와 메서드 머리 `Foo bar(…)` 만 낱개로 남는다. 머리 글이 그대로 남은 꼴만 정의로 본다.
; ERROR 가 파일 전체(꾸러미 · 가져오기 줄까지)이거나 파일 끝까지이면 그 노드가 곧 클래스 몸이다
(ERROR . [(line_comment) (block_comment)]* . [(package_declaration) (import_declaration)] ["class" "interface"] . (identifier) @name) @def.class
(ERROR . [(line_comment) (block_comment)]* . [(package_declaration) (import_declaration)] "class" . (identifier) @name . (superclass [(type_identifier) (scoped_type_identifier) (generic_type)] @base)) @def.class
(ERROR . [(line_comment) (block_comment)]* . [(package_declaration) (import_declaration)] "class" . (identifier) @name [(superclass) (super_interfaces)] @base) @def.class
(ERROR . [(line_comment) (block_comment)]* . [(package_declaration) (import_declaration)] "class" . (identifier) @name (super_interfaces (type_list [(type_identifier) (scoped_type_identifier) (generic_type)] @base))) @def.class
(program (ERROR ["class" "interface"] . (identifier) @name) @def.class .)
(program (ERROR "class" . (identifier) @name . (superclass [(type_identifier) (scoped_type_identifier) (generic_type)] @base)) @def.class .)
(program (ERROR "class" . (identifier) @name [(superclass) (super_interfaces)] @base) @def.class .)
(program (ERROR "class" . (identifier) @name (super_interfaces (type_list [(type_identifier) (scoped_type_identifier) (generic_type)] @base))) @def.class .)
; 그 밖의 ERROR 는 어디까지가 몸인지 모른다 — 이름만
(program (ERROR ["class" "interface"] . (identifier) @name @def.class) . (_))
(ERROR (ERROR ["class" "interface"] . (identifier) @name @def.class))
; 메서드 머리 — 타입 이름 ( 매개변수 ) { 가 그대로 남은 꼴(`throws X {` · `extends X {` · if (…) { 는 이름 글자로 거른다)
((ERROR (_) @_ty . (identifier) @name @def.method . (formal_parameters) @args . ["{" (closure) (block)]) (#match? @name "^[a-z_$]") (#not-match? @name "^(_Q_+|if|for|while|switch|catch|do|else|return|assert|throw|try|synchronized)$") (#kind? @_ty "type_identifier" "void_type" "boolean_type" "integral_type" "floating_point_type" "generic_type" "array_type" "annotated_type"))
((local_variable_declaration declarator: (_ name: (identifier) @name @def.method !value)) . (ERROR . (formal_parameters) @args) . [(block) (_ (closure))] (#match? @name "^[a-z_$]") (#not-match? @name "^(_Q_+|if|for|while|switch|catch|do|else|return|assert|throw|try|synchronized)$"))
((juxt_function_call name: (identifier) @_t args: (_ . (identifier) @name @def.method .)) . (ERROR . (formal_parameters) @args) . (block) (#match? @_t "^[A-Z]") (#match? @name "^[a-z_$]") (#not-match? @name "^(_Q_+|if|for|while|switch|catch|do|else|return|assert|throw|try|synchronized)$"))
((ERROR (identifier) @_t . (method_invocation !object name: (identifier) @name @def.method body: (closure))) (#match? @_t "^[A-Z]") (#match? @name "^[a-z_$]") (#not-match? @name "^(_Q_+|if|for|while|switch|catch|do|else|return|assert|throw|try|synchronized)$"))
; trait Foo { … } 는 `trait` 타입의 변수와 닫힘 블록으로 읽힌다
((local_variable_declaration type: (type_identifier) @_t declarator: (_ name: (identifier) @name !value)) @def.interface . (_ (closure)) (#eq? @_t "trait"))
((local_variable_declaration type: (type_identifier) @_t declarator: (_ name: (identifier) @name !value)) . (_ (closure) @scope) (#eq? @_t "trait"))

; 부름
(method_invocation !object name: (identifier) @name arguments: (argument_list)? @args) @call
(method_invocation object: (_) @recv name: (identifier) @name arguments: (argument_list)? @args) @call
; 뒤에 붙는 닫힘 블록 `f(x) { … }` 는 인자 하나를 더 받는다
(method_invocation !object name: (identifier) @name arguments: (argument_list)? @args body: (closure) @arg) @call
(method_invocation object: (_) @recv name: (identifier) @name arguments: (argument_list)? @args body: (closure) @arg) @call
((object_creation_expression type: (_) @name) @new (#kind? @name "type_identifier" "scoped_type_identifier"))
((object_creation_expression type: (generic_type . (_) @name)) @new (#kind? @name "type_identifier" "scoped_type_identifier"))

; 변수 타입 — Foo x · def x = new Foo() (타입 자리의 def 와 괄호 없는 부름을 잘못 읽은 println x 는 빼려고 큰 글자 타입만)
((local_variable_declaration type: (_) @type declarator: (_ name: (identifier) @name)) @var (#match? @type "^([a-z_]\\w*\\.)*[A-Z]") (#kind? @type "type_identifier" "scoped_type_identifier" "generic_type"))
((field_declaration type: (_) @type declarator: (_ name: (identifier) @name)) @var (#match? @type "^([a-z_]\\w*\\.)*[A-Z]") (#kind? @type "type_identifier" "scoped_type_identifier" "generic_type"))
; 매개변수는 제 메서드에 붙은 것만 — ERROR 바로 밑에 낱개로 남은 매개변수 목록은 어느 몸의 것인지 몰라 파일 전체에 보이는 이름이 된다
([(method_declaration parameters: (_ (formal_parameter type: _ @type name: (identifier) @name) @var)) (constructor_declaration parameters: (_ (formal_parameter type: _ @type name: (identifier) @name) @var)) (function_definition parameters: (_ (formal_parameter type: _ @type name: (identifier) @name) @var)) (lambda_expression parameters: (_ (formal_parameter type: _ @type name: (identifier) @name) @var))] (#kind? @type "type_identifier" "scoped_type_identifier" "generic_type") (#match? @type "^([a-z_]\\w*\\.)*[A-Z]"))
((enhanced_for_statement type: (_) @type name: (identifier) @name) @var (#match? @type "^([a-z_]\\w*\\.)*[A-Z]") (#kind? @type "type_identifier" "scoped_type_identifier" "generic_type"))
((local_variable_declaration type: (type_identifier) @_v declarator: (_ name: (identifier) @name value: (_ type: (_) @type) @_n)) @var (#eq? @_v "def") (#kind? @type "type_identifier" "scoped_type_identifier" "generic_type") (#kind? @_n "object_creation_expression"))
((field_declaration type: (type_identifier) @_v declarator: (_ name: (identifier) @name value: (_ type: (_) @type) @_n)) @var (#eq? @_v "def") (#kind? @type "type_identifier" "scoped_type_identifier" "generic_type") (#kind? @_n "object_creation_expression"))
; 지역의 def x = new Foo() · def x = (Foo) y 는 타입 자리가 비어 있다(위의 `type: def` 는 필드 꼴)
((local_variable_declaration !type declarator: (_ name: (identifier) @name value: (_ type: (_) @type) @_n)) @var (#kind? @type "type_identifier" "scoped_type_identifier" "generic_type") (#kind? @_n "object_creation_expression" "cast_expression"))
; def x = … as Foo(`as Foo` 는 타입 `as` 의 변수 하나로 읽힌다) · Spock 의 def x = Mock(Foo) · Spy(new Foo())
((local_variable_declaration !type declarator: (_ name: (identifier) @name)) @var . (local_variable_declaration type: (type_identifier) @_as declarator: (_ name: (identifier) @type)) (#eq? @_as "as") (#match? @type "^[A-Z]"))
((local_variable_declaration !type declarator: (_ name: (identifier) @name value: (method_invocation !object name: (identifier) @_m arguments: (_ . (identifier) @type)))) @var (#match? @_m "^(Groovy)?(Mock|Stub|Spy)$") (#match? @type "^[A-Z]"))
((local_variable_declaration !type declarator: (_ name: (identifier) @name value: (method_invocation !object name: (identifier) @_m arguments: (_ . (_ type: (_) @type) @_n)))) @var (#match? @_m "^(Groovy)?(Mock|Stub|Spy)$") (#kind? @type "type_identifier" "scoped_type_identifier" "generic_type") (#kind? @_n "object_creation_expression"))
; 닫힘 블록의 타입 적은 매개변수 { Foo x -> … } 는 괄호 없는 부름 `Foo x` 로 읽힌다
((closure . (juxt_function_call name: (identifier) @type args: (_ . (identifier) @name .)) . (lambda_expression !parameters)) @var (#match? @type "^[A-Z]"))

; 값 이름(@value) — 이름을 정하는 자리. 부른 자리에서 보이는 선언에 타입이 적혀 있어야 typed-var-strict 다(lang.json var_scopes)
(local_variable_declaration !type declarator: (_ name: (identifier) @name)) @value
((local_variable_declaration type: (_) @_t declarator: (_ name: (identifier) @name)) @value (#not-match? @_t "^(as|trait)$"))
((field_declaration type: (_) @_t declarator: (_ name: (identifier) @name)) @value (#not-eq? @_t "def"))
[(method_declaration parameters: (_ (formal_parameter name: (identifier) @name) @value)) (constructor_declaration parameters: (_ (formal_parameter name: (identifier) @name) @value)) (function_definition parameters: (_ (formal_parameter name: (identifier) @name) @value)) (lambda_expression parameters: (_ (formal_parameter name: (identifier) @name) @value))]
(spread_parameter (variable_declarator name: (identifier) @name)) @value
(inferred_parameters (identifier) @name) @value
(lambda_expression parameters: (identifier) @name) @value
(catch_formal_parameter name: (identifier) @name) @value
(enhanced_for_statement name: (identifier) @name) @value
(resource name: (identifier) @name) @value
(closure . (juxt_function_call args: (_ (identifier) @name)) . (lambda_expression)) @value
; 문법이 못 읽은 자리의 이름 — for (def x in xs) · 타입 없는 catch (ex)
((ERROR . (identifier) @name . (identifier) @_in) @value (#eq? @_in "in"))
((method_invocation name: (identifier) @_c arguments: (_ . (identifier) @name .)) @value (#eq? @_c "catch"))
; 타입 없는 매개변수 — f(x) 는 ERROR 로, f(x, y) · f(x = 1) 은 타입 자리에 이름이 온다. 그 이름은 여기서 타입을 모른다(같은 이름 필드의 타입으로 잇지 않는다)
(formal_parameters (ERROR (type_identifier) @name)) @value
((formal_parameter type: (type_identifier) @name) @value (#match? @name "^[a-z_]"))

; 가져오기 — import a.b.C · a.b.* · static a.b.C.f · a.b.C as D
((import_declaration . [(identifier) (scoped_identifier)] @module .) @import (#not-match? @import "^import\\s+static"))
(import_declaration "static" (scoped_identifier scope: (_) @module name: (identifier) @item) .) @import
(import_declaration (scoped_identifier) @module (asterisk) @open) @import
(import_declaration (scoped_identifier) @module . (identifier) @alias) @import

; 값의 이름(찾기에만 나열 — @def.value): 스크립트 맨 위의 변수 · enum 의 원소. static 필드는 글로 읽는다(lang.json static_lines). 클로저를 담았으면 함수다(@def.held)
(local_variable_declaration declarator: (variable_declarator name: (identifier) @name value: (_)) @def.value)
(assignment_expression left: (identifier) @name) @def.value
(enum_constant name: (identifier) @name) @def.value @listed
(field_declaration declarator: (variable_declarator name: (identifier) @name value: [(closure) (lambda_expression)] @from) @def.held)
(local_variable_declaration declarator: (variable_declarator name: (identifier) @name value: [(closure) (lambda_expression)] @from) @def.held)
(assignment_expression left: (identifier) @name right: [(closure) (lambda_expression)] @from) @def.held
; 값의 이름 끝
