; 꾸러미
(package_header (qualified_identifier) @name) @package

; 정의 — interface 는 class_declaration 에 "interface" 가 붙은 것. companion object 는 담는 곳으로 두지 않는다(Foo.create() 가 Foo 의 것)
(class_declaration "class" name: (identifier) @name) @def.class
(class_declaration "class" name: (identifier) @name (delegation_specifiers (delegation_specifier [(user_type) @base (constructor_invocation (user_type) @base)]))) @def.class
(class_declaration "interface" name: (identifier) @name) @def.interface
(class_declaration "interface" name: (identifier) @name (delegation_specifiers (delegation_specifier (user_type) @base))) @def.interface
(object_declaration name: (identifier) @name) @def.class
(object_declaration name: (identifier) @name (delegation_specifiers (delegation_specifier [(user_type) @base (constructor_invocation (user_type) @base)]))) @def.class
(function_declaration [(user_type) (nullable_type)]? @owner . name: (identifier) @name . (function_value_parameters) @args) @def.function
(function_declaration [(user_type) (nullable_type)]? @owner . name: (identifier) @name . (function_value_parameters) . [(user_type) (nullable_type)] @ret) @def.function

; 부름 — 받는 쪽 없는 부름(Foo() · topFun())은 @new 로 단다: 다른 파일에서는 맨 함수 · 클래스만 과녁이고
; 다른 클래스의 메서드가 아니다(apply { } 같은 표준 함수가 같은 꾸러미 남의 메서드로 이어지지 않게)
(call_expression . (identifier) @name) @new
(call_expression . (navigation_expression (_) @recv . (identifier) @name .)) @call
; 인자 수 — 괄호 안의 것 · 뒤따르는 람다 하나(`f(1) { … }` 는 부름 노드가 두 겹)
(call_expression . (identifier) @name (value_arguments) @args) @new
(call_expression . (identifier) @name (annotated_lambda) @arg) @new
(call_expression . (call_expression . (identifier) @name (value_arguments) @args) (annotated_lambda) @arg) @new
(call_expression . (navigation_expression (_) @recv . (identifier) @name .) (value_arguments) @args) @call
(call_expression . (navigation_expression (_) @recv . (identifier) @name .) (annotated_lambda) @arg) @call
(call_expression . (call_expression . (navigation_expression (_) @recv . (identifier) @name .) (value_arguments) @args) (annotated_lambda) @arg) @call
(callable_reference [(user_type) (nullable_type)] @recv (identifier) @name) @call
(callable_reference . (identifier) @name) @new
; 부모 생성자 부름 — class Repo : Base() · object : Foo(1) {} (괄호 있는 것만: 인터페이스 · 주석 @Foo(…) 는 아니다)
(delegation_specifier (constructor_invocation (user_type) @name)) @new

; 변수 타입 — x: Foo · val x = Foo()
(variable_declaration (identifier) @name [(user_type) (nullable_type)] @type) @var
(parameter (identifier) @name [(user_type) (nullable_type)] @type) @var
(class_parameter (identifier) @name [(user_type) (nullable_type)] @type) @var
((property_declaration (variable_declaration (identifier) @name .) (call_expression . (identifier) @type)) @var (#match? @type "^[A-Z]"))

; 가져오기 — import a.b.C · import a.b.* · import a.b.C as D
((import (qualified_identifier) @module .) @import (#not-match? @import "\\*"))
(import (qualified_identifier) @module "*" @open) @import
(import (qualified_identifier) @module (identifier) @alias) @import

; 타입으로 증명하기(lang.json prove) — 이름을 정하는 모든 자리. 놓치면 바깥 것으로 보아 틀린 선이 되니 넉넉히
(variable_declaration (identifier) @name) @local
(variable_declaration (identifier) @name . [(user_type) (nullable_type)] @type) @local
(property_declaration (variable_declaration (identifier) @name .) "=" . (_) @from) @local
(when_subject (variable_declaration (identifier) @name .) "=" . (_) @from) @local
(parameter (identifier) @name) @local
(parameter (identifier) @name . [(user_type) (nullable_type)] @type) @local
(catch_block (identifier) @name . (user_type) @type) @local
(setter (identifier) @name) @local
; 타입 검사 뒤에는 그 이름의 타입이 좁혀진다(smart cast) — 모르는 것으로
(is_expression left: (identifier) @name) @local
(as_expression left: (identifier) @name) @local
(when_expression (when_subject (identifier) @name) (when_entry condition: (type_test))) @local
; 필드 · 속성
(class_body (property_declaration (variable_declaration (identifier) @name)) @member)
(class_body (property_declaration (variable_declaration (identifier) @name . [(user_type) (nullable_type)] @type)) @member)
(class_body (property_declaration (variable_declaration (identifier) @name .) "=" . (_) @from) @member)
(class_parameter ["val" "var"] (identifier) @name) @member
(class_parameter ["val" "var"] (identifier) @name . [(user_type) (nullable_type)] @type) @member
(type_parameter (identifier) @tparam)
; 람다 안에서는 받는 쪽(this)이 바뀌었을 수 있다 — 받는 쪽 없는 람다를 받는 표준 함수와, 받는 쪽 없이 부른 apply · run(그대로 this 다)만 빼고
((call_expression . (identifier) @_f (annotated_lambda (lambda_literal) @blur.not)) (#any-of? @_f "apply" "run"))
(lambda_literal) @blur
(object_literal (class_body) @blur)
((call_expression . [(identifier) @_f (navigation_expression (identifier) @_f .)] (annotated_lambda (lambda_literal) @blur.not))
  (#any-of? @_f "let" "also" "use" "forEach" "forEachIndexed" "map" "mapIndexed" "mapNotNull" "mapTo" "mapKeys" "mapValues" "filter" "filterNot" "filterIndexed" "filterTo" "flatMap" "any" "all" "none" "count" "first" "firstOrNull" "last" "lastOrNull" "single" "singleOrNull" "find" "findLast" "indexOfFirst" "indexOfLast" "sortedBy" "sortedByDescending" "sortBy" "groupBy" "associate" "associateBy" "associateWith" "partition" "sumOf" "sumBy" "maxBy" "minBy" "maxByOrNull" "minByOrNull" "maxOf" "minOf" "fold" "foldIndexed" "reduce" "zip" "joinToString" "joinTo" "takeIf" "takeUnless" "takeWhile" "dropWhile" "removeAll" "removeIf" "retainAll" "onEach" "distinctBy" "getOrPut" "getOrElse" "getOrDefault" "ifEmpty" "ifBlank" "repeat" "lazy" "require" "requireNotNull" "check" "checkNotNull" "synchronized" "withLock" "computeIfAbsent" "chunked" "windowed" "assertFailsWith" "assertThrows"))

; 값의 이름(찾기에만 나열 — @def.value): 맨 위 val · var, object · companion object 안의 것, enum 의 원소, typealias. 람다를 담았으면 함수다(@def.held)
(source_file (property_declaration (variable_declaration (identifier) @name)) @def.value)
(object_declaration (class_body (property_declaration (variable_declaration (identifier) @name)) @def.value))
(companion_object (class_body (property_declaration (variable_declaration (identifier) @name)) @def.value))
(enum_entry (identifier) @name) @def.value
(type_alias type: (identifier) @name) @def.alias
(property_declaration (variable_declaration (identifier) @name) [(lambda_literal) (anonymous_function)] @from) @def.held
; 값의 이름 끝
