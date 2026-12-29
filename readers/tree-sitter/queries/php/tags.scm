; 이름공간 — namespace A\B; (파일 전체)
(namespace_definition name: (namespace_name) @name) @package

; 정의
(function_definition name: (name) @name) @def.function
(method_declaration name: (name) @name) @def.method
(class_declaration name: (name) @name) @def.class
(class_declaration name: (name) @name (base_clause [(name) (qualified_name)] @base)) @def.class
(class_declaration name: (name) @name (class_interface_clause [(name) (qualified_name)] @base)) @def.class
; 클래스 몸의 use T; = 트레이트를 섞어 넣음(부모처럼 찾는다)
(class_declaration name: (name) @name body: (declaration_list (use_declaration [(name) (qualified_name)] @base))) @def.class
(interface_declaration name: (name) @name) @def.interface
(interface_declaration name: (name) @name (base_clause [(name) (qualified_name)] @base)) @def.interface
(trait_declaration name: (name) @name) @def.class
(trait_declaration name: (name) @name body: (declaration_list (use_declaration [(name) (qualified_name)] @base))) @def.class
(enum_declaration name: (name) @name) @def.class

; 부름 — 이름공간을 붙인 함수 이름(\foo() · A\foo())은 끝 이름만(함수는 저장소 전체에서 찾는다)
(function_call_expression function: (name) @name) @call
(function_call_expression function: (qualified_name (name) @name)) @call
; $obj->m() · $this->m() · $obj?->m() — 받는 쪽은 값
(member_call_expression object: (_) @recv name: (name) @name) @call
(nullsafe_member_call_expression object: (_) @recv name: (name) @name) @call
; A::m() · \B\A::m() · self::m() · parent::m() — 받는 쪽 자리가 값 자리와 같아서, 클래스 이름 A 는 "A 타입 변수"로 적어 둔다(아래 변수 타입)
(scoped_call_expression scope: [(name) (relative_scope)] @recv name: (name) @name) @call
(scoped_call_expression scope: (qualified_name (name) @recv) name: (name) @name) @call
; new A · new \B\A — 끝 이름(self · static · parent 는 빼고)
((object_creation_expression (name) @name) @new
  (#not-any-of? @name "self" "static" "parent"))
(object_creation_expression (qualified_name (name) @name)) @new

; 변수 타입 — A::m() 의 A 는 A 타입(그 클래스와 부모에서 m 을 찾는다)
((scoped_call_expression scope: (name) @name @type) @var
  (#not-any-of? @name "self" "static" "parent"))
(scoped_call_expression scope: (qualified_name (name) @name @type)) @var
; 변수 타입 — 매개변수 · 속성 · $x = new A
(simple_parameter type: [(named_type) (optional_type (named_type))] @type name: (variable_name) @name) @var
(property_promotion_parameter type: [(named_type) (optional_type (named_type))] @type name: (variable_name) @name) @var
(property_declaration type: [(named_type) (optional_type (named_type))] @type (property_element name: (variable_name) @name)) @var
(assignment_expression left: (variable_name) @name right: (object_creation_expression [(name) (qualified_name)] @type)) @var

; 가져오기 — include · require(_once) "x.php": 글자 그대로 쓴 경로(쓴 파일 폴더 → 저장소 뿌리)
(include_expression [(string . (string_content) .) (encapsed_string . (string_content) .)] @path) @import
(include_once_expression [(string . (string_content) .) (encapsed_string . (string_content) .)] @path) @import
(require_expression [(string . (string_content) .) (encapsed_string . (string_content) .)] @path) @import
(require_once_expression [(string . (string_content) .) (encapsed_string . (string_content) .)] @path) @import
(include_expression (parenthesized_expression [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
(include_once_expression (parenthesized_expression [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
(require_expression (parenthesized_expression [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
(require_once_expression (parenthesized_expression [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import

; 가져오기 — 앞 값을 모르는 경로 식: 대문자 상수(__DIR__ 포함) · dirname(__FILE__) · $_SERVER['DOCUMENT_ROOT'] · $DOCUMENT_ROOT 뒤에 "/x.php".
; "/" 로 시작하는 글만 받고, lang.json path.prefix_map 이 그 "/" 를 저장소 밖으로 돌려 경로 꼬리 찾기(import-suffix)로만 잇는다.
((include_expression (binary_expression left: (name) @_c right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#match? @_c "^[A-Z_][A-Z0-9_]*$") (#match? @path "^.[/]"))
((include_once_expression (binary_expression left: (name) @_c right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#match? @_c "^[A-Z_][A-Z0-9_]*$") (#match? @path "^.[/]"))
((require_expression (binary_expression left: (name) @_c right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#match? @_c "^[A-Z_][A-Z0-9_]*$") (#match? @path "^.[/]"))
((require_once_expression (binary_expression left: (name) @_c right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#match? @_c "^[A-Z_][A-Z0-9_]*$") (#match? @path "^.[/]"))
((include_expression (parenthesized_expression (binary_expression left: (name) @_c right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#match? @_c "^[A-Z_][A-Z0-9_]*$") (#match? @path "^.[/]"))
((include_once_expression (parenthesized_expression (binary_expression left: (name) @_c right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#match? @_c "^[A-Z_][A-Z0-9_]*$") (#match? @path "^.[/]"))
((require_expression (parenthesized_expression (binary_expression left: (name) @_c right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#match? @_c "^[A-Z_][A-Z0-9_]*$") (#match? @path "^.[/]"))
((require_once_expression (parenthesized_expression (binary_expression left: (name) @_c right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#match? @_c "^[A-Z_][A-Z0-9_]*$") (#match? @path "^.[/]"))
((include_expression (binary_expression left: (function_call_expression function: (name) @_d arguments: (arguments . (argument (name) @_f) .)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_d "dirname") (#eq? @_f "__FILE__") (#match? @path "^.[/]"))
((include_once_expression (binary_expression left: (function_call_expression function: (name) @_d arguments: (arguments . (argument (name) @_f) .)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_d "dirname") (#eq? @_f "__FILE__") (#match? @path "^.[/]"))
((require_expression (binary_expression left: (function_call_expression function: (name) @_d arguments: (arguments . (argument (name) @_f) .)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_d "dirname") (#eq? @_f "__FILE__") (#match? @path "^.[/]"))
((require_once_expression (binary_expression left: (function_call_expression function: (name) @_d arguments: (arguments . (argument (name) @_f) .)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_d "dirname") (#eq? @_f "__FILE__") (#match? @path "^.[/]"))
((include_expression (parenthesized_expression (binary_expression left: (function_call_expression function: (name) @_d arguments: (arguments . (argument (name) @_f) .)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_d "dirname") (#eq? @_f "__FILE__") (#match? @path "^.[/]"))
((include_once_expression (parenthesized_expression (binary_expression left: (function_call_expression function: (name) @_d arguments: (arguments . (argument (name) @_f) .)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_d "dirname") (#eq? @_f "__FILE__") (#match? @path "^.[/]"))
((require_expression (parenthesized_expression (binary_expression left: (function_call_expression function: (name) @_d arguments: (arguments . (argument (name) @_f) .)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_d "dirname") (#eq? @_f "__FILE__") (#match? @path "^.[/]"))
((require_once_expression (parenthesized_expression (binary_expression left: (function_call_expression function: (name) @_d arguments: (arguments . (argument (name) @_f) .)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_d "dirname") (#eq? @_f "__FILE__") (#match? @path "^.[/]"))
((include_expression (binary_expression left: (subscript_expression (variable_name) (string (string_content) @_v)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((include_once_expression (binary_expression left: (subscript_expression (variable_name) (string (string_content) @_v)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((require_expression (binary_expression left: (subscript_expression (variable_name) (string (string_content) @_v)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((require_once_expression (binary_expression left: (subscript_expression (variable_name) (string (string_content) @_v)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((include_expression (parenthesized_expression (binary_expression left: (subscript_expression (variable_name) (string (string_content) @_v)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((include_once_expression (parenthesized_expression (binary_expression left: (subscript_expression (variable_name) (string (string_content) @_v)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((require_expression (parenthesized_expression (binary_expression left: (subscript_expression (variable_name) (string (string_content) @_v)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((require_once_expression (parenthesized_expression (binary_expression left: (subscript_expression (variable_name) (string (string_content) @_v)) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))

; register_globals 때의 $DOCUMENT_ROOT . "/x.php"
((include_expression (binary_expression left: (variable_name (name) @_v) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((include_expression (parenthesized_expression (binary_expression left: (variable_name (name) @_v) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((include_once_expression (binary_expression left: (variable_name (name) @_v) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((include_once_expression (parenthesized_expression (binary_expression left: (variable_name (name) @_v) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((require_expression (binary_expression left: (variable_name (name) @_v) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((require_expression (parenthesized_expression (binary_expression left: (variable_name (name) @_v) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((require_once_expression (binary_expression left: (variable_name (name) @_v) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path)) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))
((require_once_expression (parenthesized_expression (binary_expression left: (variable_name (name) @_v) right: [(string . (string_content) .) (encapsed_string . (string_content) .)] @path))) @import
  (#eq? @_v "DOCUMENT_ROOT") (#match? @path "^.[/]"))

; use A\B\C; · use A\B\C as D; — 클래스 하나(끝 이름 · 별칭이 받는 쪽 이름). 이름을 다 열지는 않는다.
(namespace_use_declaration !type (namespace_use_clause !type !alias (qualified_name (name) @alias) @module)) @import
(namespace_use_declaration !type (namespace_use_clause !type !alias (name) @alias @module)) @import
(namespace_use_declaration !type (namespace_use_clause !type [(qualified_name) (name)] @module alias: (name) @alias)) @import
; use A\B\{C, D as E}; — 묶음(고른 이름)
(namespace_use_declaration !type (namespace_name) @module body: (namespace_use_group (namespace_use_clause !type !alias (name) @item))) @import
(namespace_use_declaration !type (namespace_name) @module body: (namespace_use_group (namespace_use_clause !type alias: (name) @item))) @import
; use function A\B\f; · use function A\B\{f, g};
(namespace_use_declaration (namespace_use_clause type: "function" (qualified_name prefix: (namespace_name) @module (name) @item))) @import
(namespace_use_declaration type: "function" (namespace_name) @module body: (namespace_use_group (namespace_use_clause (name) @item))) @import

; 만든 값 대입(lang.json new_assign) — `$x = new Foo(…)` 로 변수가 한 클래스의 값이 된다. 한정 이름(`new \A\Foo`) · `new self|static|parent` · `new $c` 는 타입을 모르는 정함이다
((assignment_expression left: (variable_name) @name right: (object_creation_expression (name) @type)) @made
  (#not-any-of? @type "self" "static" "parent"))
; 변수 이름을 정하는 모든 자리 — 놓치면 틀린 선이 되니 넉넉히(왼쪽 · `list` · 참조 대입 · 매개변수 · foreach · catch · static · use · unset · 증감)
(assignment_expression left: (_) @bound)
(augmented_assignment_expression left: (_) @bound)
(reference_assignment_expression left: (_) @bound right: (_) @bound)
(update_expression argument: (_) @bound)
(formal_parameters) @bound
(foreach_statement (variable_name) @bound)
(foreach_statement (pair) @bound)
(foreach_statement (by_ref) @bound)
(catch_clause name: (variable_name) @bound)
(static_variable_declaration name: (variable_name) @bound)
(anonymous_function_use_clause) @bound
(unset_statement (_) @bound)
(global_declaration (variable_name) @bound.file)

; 타입으로 증명하기(lang.json prove) — 반환형
(function_definition name: (name) @name return_type: [(named_type) (optional_type) (union_type)] @ret) @def.function
(method_declaration name: (name) @name return_type: [(named_type) (optional_type) (union_type)] @ret) @def.method
; 이름을 정하는 모든 자리 — 한 함수에서 정한 자리가 모두 같은 타입일 때만 쓰니 넉넉히. instanceof 뒤에는 타입이 좁혀지니 모르는 것으로
(assignment_expression left: (variable_name) @name right: (_) @from) @local
(assignment_expression left: (list_literal) @local)
(augmented_assignment_expression left: (variable_name) @name) @local
(reference_assignment_expression left: (variable_name) @name) @local
(reference_assignment_expression right: (variable_name) @name) @local
(update_expression argument: (variable_name) @name) @local
(simple_parameter name: (variable_name) @name) @local
(simple_parameter type: [(named_type) (optional_type) (union_type)] @type name: (variable_name) @name) @local
(variadic_parameter name: (variable_name) @name) @local
(property_promotion_parameter name: (variable_name) @name) @local
(property_promotion_parameter type: [(named_type) (optional_type) (union_type)] @type name: (variable_name) @name) @local
(foreach_statement . (_) . [(variable_name) (pair) (by_ref) (list_literal)] @local)
(catch_clause name: (variable_name) @name) @local
(catch_clause type: (type_list . (named_type) @type .) name: (variable_name) @name) @local
(static_variable_declaration name: (variable_name) @name) @local
(anonymous_function_use_clause) @local
(unset_statement (variable_name) @name) @local
(global_declaration (variable_name) @name) @local
(binary_expression left: (variable_name) @name operator: "instanceof") @local
; 속성 · 생성자에서 올린 속성
(property_declaration (property_element name: (variable_name) @name)) @member
(property_declaration type: [(named_type) (optional_type) (union_type)] @type (property_element name: (variable_name) @name)) @member
(property_promotion_parameter name: (variable_name) @name @member)
(property_promotion_parameter type: [(named_type) (optional_type) (union_type)] @type name: (variable_name) @name @member)
; 이름 없는 클래스 몸의 $this 는 바깥 클래스가 아니다
(anonymous_class body: (declaration_list) @blur)

; 값의 이름(찾기에만 나열 — @def.value): const · define() · enum 의 경우 · static 속성 · 맨 위 변수. 함수 글을 담았으면 함수다(lang.json func_values)
(const_element . (name) @name) @def.value
(function_call_expression function: (name) @_d arguments: (arguments . (argument [(string (string_content) @name) (encapsed_string (string_content) @name)])) (#any-of? @_d "define" "DEFINE")) @def.value
(enum_case name: (name) @name) @def.value
(property_declaration (static_modifier) (property_element name: (variable_name (name) @name)) @def.value)
(program (expression_statement (assignment_expression left: (variable_name (name) @name) right: (_) @from) @def.value))
; 값의 이름 끝
