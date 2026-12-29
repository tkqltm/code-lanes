; 이 문법은 부모 종류를 다 적은 무늬를 짓는 값이 크다(type · function_literal 아래 하나에 0.2초) — 자리로 가려지는 안쪽 부모는 `_` 로 둔다

; 모듈 이름 = 파일 이름공간
(module_declaration (module_fqn) @name) @package

; 정의
; 매개변수 목록을 @args 로(덮어쓰기 고르기 — = 는 기본값). 남는 인자를 받는 정의(int[] a... · 틀 매개변수 T...)는 수를 세지 않는다 —
; lang.json 의 rest 로 "..." 를 보면 부름 쪽 글자(q{ … ... … } · "loading...")에도 걸려 인자 수가 끝없는 부름이 된다
(function_declaration (identifier) @name) @def.function
(function_declaration (identifier) @name . (parameters) @args (#not-match? @args "\\.\\.\\.")) @def.function
(function_declaration (identifier) @name . (template_parameters) @_tp . (parameters) @args (#not-match? @args "\\.\\.\\.") (#not-match? @_tp "\\.\\.\\.")) @def.function
(class_declaration (identifier) @name) @def.class
(class_declaration (identifier) @name (base_class [(identifier) (_ . (identifier))] @base)) @def.class
(struct_declaration (identifier) @name) @def.class
(union_declaration (identifier) @name) @def.class
(interface_declaration (identifier) @name) @def.interface
(interface_declaration (identifier) @name (base_class [(identifier) (_ . (identifier))] @base)) @def.interface
(enum_declaration (identifier) @name) @def.type
; 찾기에만 나오는 정의 — 틀(template X(T) · mixin template X) · 모듈이나 클래스 자리의 상수 enum X = … · 모듈 맨 위의 alias X = …. 함수 · unittest 안의 것은 지역 이름이라,
; 클래스 안 `alias visit = Base.visit;` 는 부모의 겹이름을 끌어오는 줄이라 뺀다
(template_declaration (identifier) @name) @def.type @listed
(mixin_template_declaration (identifier) @name) @def.type @listed
((manifest_constant (manifest_declarator . (identifier) @name @def.const @listed)) @_d (#in-kind? @_d "source_file" "module_def" "aggregate_body" "conditional_declaration" "attribute_declaration" "template_declaration" "mixin_template_declaration"))
((alias_declaration (alias_initializer . (identifier) @name @def.type @listed)) @_d (#in-kind? @_d "source_file" "module_def"))

; 부름 — a.b.f() 는 type 노드에 이름이 늘어서 온다(앞 조각이 받는 쪽). 템플릿 f!T() 는 이름만.
; 인자 수는 named_arguments 의 자식 수
(call_expression . (identifier) @name (named_arguments)? @args) @call
(call_expression . (type) @name (named_arguments)? @args (#not-match? @name "[!(\\[]")) @call
(call_expression . (_ . (template_instance . (identifier) @name) .) (named_arguments)? @args) @call
((call_expression . (_ (identifier) @recv . (template_instance . (identifier) @name) .) @_t (named_arguments)? @args) @call (#not-match? @_t "^(\\(|\\w+\\s*=>)"))
(call_expression . (property_expression (_) @recv . (identifier) @name .) (named_arguments)? @args) @call
(call_expression . (property_expression (_) @recv . (template_instance . (identifier) @name) .) (named_arguments)? @args) @call
; new Foo(…)
(new_expression (type) @name (#not-match? @name "[!(\\[]")) @new
(new_expression (_ . (template_instance . (identifier) @name))) @new

; 변수 타입 — Foo x · Foo* x(점으로 그대로 부른다) · 매개변수 Foo x · auto x = new Foo · auto x = cast(Foo) y · foreach (Foo x; xs) · if (Foo x = f()). Foo[] · Foo[string] 는 Foo 가 아니라 뺀다
((variable_declaration (type . (identifier) @type .) @_t (declarator . (identifier) @name) @var) (#match? @_t "^\\w+\\s*\\*?$"))
; 매개변수는 몸이 있는 함수의 것만 — `void delegate(Store x) cb` 의 x 는 이 자리의 변수가 아니다. 함수 글자 `(Store x) { … }` 는 문법이 매개변수 마디 없이 타입과 이름을 나란히 둔다
([(function_declaration (parameters (_ (_ . (identifier) @type .) @_t (identifier) @name) @var)) (constructor (parameters (_ (_ . (identifier) @type .) @_t (identifier) @name) @var))] (#match? @_t "^\\w+\\s*\\*?$"))
((function_literal (_ . (identifier) @type .) @_t . (identifier) @name @var) (#match? @_t "^\\w+\\s*\\*?$"))
(auto_declaration variable: (identifier) @name value: (_ . (new_expression (_ . (identifier) @type .)))) @var
(auto_declaration variable: (identifier) @name value: (new_expression (_ . (identifier) @type .))) @var
; auto x = cast(Foo) y — 적은 타입이 곧 x 의 타입이다
((auto_declaration variable: (identifier) @name value: (cast_expression (cast) . (_ . (identifier) @type .) @_t)) @var (#match? @_t "^\\w+\\s*\\*?$"))
((foreach_type (type . (identifier) @type .) @_t (identifier) @name) @var (#match? @_t "^\\w+\\s*\\*?$"))
((if_condition (type . (identifier) @type .) @_t . (identifier) @name) @var (#match? @_t "^\\w+\\s*\\*?$"))
; 값 이름(@value) — 이름을 정하는 자리 모두. 부른 자리에서 보이는 가장 가까운 선언에 타입이 적혀 있어야 typed-var-strict 다(lang.json var_scopes)
(declarator . (identifier) @name) @value
(auto_declaration variable: (identifier) @name) @value
(function_declaration (parameters (parameter (type) (identifier) @name) @value))
(constructor (parameters (parameter (type) (identifier) @name) @value))
(function_literal (_ (_)) . (identifier) @name @value)
; `(a, b) => …` — 타입 없는 매개변수를 문법은 타입 자리의 이름으로 읽는다
((function_literal (_ . (identifier) @name .) @value) (#match? @name "^[a-z_]"))
(foreach_type (identifier) @name) @value
(if_condition (identifier) @name . (_) .) @value
(catch_statement (type) (identifier) @name) @value
(function_literal . (identifier) @name) @value

; 가져오기 — import a.b; (이름을 다 연다) · import a.b : x, y; (고른 이름은 마지막 모듈 것) · import m = a.b;
(import_declaration (imported !alias (module_fqn) @module) . (imported)) @import
(import_declaration (imported !alias (module_fqn) @module) .) @import
(import_declaration (imported !alias (module_fqn) @module) . (import_bind . (identifier) @item)) @import
(import_declaration (imported !alias (module_fqn) @module) . (import_bind) (import_bind . (identifier) @item)) @import
(import_declaration (imported alias: (identifier) @alias (module_fqn) @module)) @import
