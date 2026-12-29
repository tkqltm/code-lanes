; Fortran — module · program · submodule 가 담는 곳. 함수 부름 f(x) 와 배열 a(i) 는 꼴이 같아 이 파일에서 선언한 변수 이름은 상수 정의로 적어 둔다
; (같은 파일 정의와 같은 이름의 부름은 잇지 않으니 지역 배열 · 매개변수 함수가 저장소 함수로 잘못 가지 않는다).

; 담는 곳
(module (module_statement (name) @name)) @def.module
(submodule (submodule_statement (name) @name)) @def.module
(program (program_statement (name) @name)) @def.module
; 같은 이름 줄을 찾기(find)에 나오는 정의로도 — module · submodule · program 은 저장소 안에서 이름이 하나뿐인 단위다.
; 갈래를 method 로 둔다: 클래스 · 함수로 적으면 같은 이름의 외부 프로시저를 부르는 줄(call impl(x))이 둘로 갈려 확정이 사라진다
; (module impl · program reset 을 더하자 그 줄이 ambiguous 로 바뀌었다). method 는 받는 쪽 없는 부름의 후보가 아니라 그 줄이 그대로다.
; 정의 범위를 이름 노드 하나로 잡아 안쪽 선언의 담는 곳은 그대로다(위 module 줄도 그대로)
(module (module_statement (name) @name @def.method))
(submodule (submodule_statement (name) @name @def.method))
(program (program_statement (name) @name @def.method))

; 부프로그램 — 맨 위 · contains 아래 · 전처리 갈래 안은 몸, interface 안은 원형
(translation_unit (subroutine (subroutine_statement name: (name) @name)) @def.function)
(translation_unit (function (function_statement name: (name) @name)) @def.function)
(internal_procedures (subroutine (subroutine_statement name: (name) @name)) @def.function)
(internal_procedures (function (function_statement name: (name) @name)) @def.function)
(internal_procedures (module_procedure (module_procedure_statement name: (name) @name)) @def.function)
(preproc_if (subroutine (subroutine_statement name: (name) @name)) @def.function)
(preproc_if (function (function_statement name: (name) @name)) @def.function)
(preproc_ifdef (subroutine (subroutine_statement name: (name) @name)) @def.function)
(preproc_ifdef (function (function_statement name: (name) @name)) @def.function)
(preproc_else (subroutine (subroutine_statement name: (name) @name)) @def.function)
(preproc_else (function (function_statement name: (name) @name)) @def.function)
(interface (subroutine (subroutine_statement name: (name) @name)) @def.proto)
(interface (function (function_statement name: (name) @name)) @def.proto)
; 이름 붙은 interface(겹쳐 쓰기 묶음) — 부르는 이름
(interface (interface_statement (name) @name)) @def.proto

; 파생 타입과 타입에 묶은 프로시저(procedure :: area => circle_area 의 area)
(derived_type_definition (derived_type_statement (type_name) @name)) @def.class
(derived_type_definition (derived_type_statement base: (base_type_specifier (identifier) @base) (type_name) @name)) @def.class
(derived_type_procedures (procedure_statement declarator: (binding (binding_name (identifier) @name))) @def.method)
(derived_type_procedures (procedure_statement declarator: (method_name) @name) @def.method)

; 이 파일에서 선언한 변수(배열 a(i) · 매개변수 함수 f(x) 를 부름으로 잇지 않게)
(variable_declaration declarator: (identifier) @name) @def.const
(variable_declaration declarator: (sized_declarator (identifier) @name)) @def.const
(variable_declaration declarator: (init_declarator left: [(identifier) @name (sized_declarator (identifier) @name)])) @def.const
(variable_declaration declarator: (pointer_init_declarator left: [(identifier) @name (sized_declarator (identifier) @name)])) @def.const
(variable_declaration declarator: (data_declarator left: [(identifier) @name (sized_declarator (identifier) @name)])) @def.const

; 변수 타입 — type(circle) :: c · class(shape) :: s
(variable_declaration type: (derived_type name: (type_name) @type) declarator: [(identifier) @name (sized_declarator (identifier) @name) (init_declarator left: (identifier) @name) (pointer_init_declarator left: (identifier) @name)]) @var

; 부름 — call s(x) · call obj%m(x) · y = f(x)
(subroutine_call subroutine: (identifier) @name) @call
(subroutine_call subroutine: (derived_type_member_expression (_) @recv . (type_member) @name)) @call
(call_expression . (identifier) @name) @call
(call_expression . (derived_type_member_expression (_) @recv . (type_member) @name)) @call

; 가져오기 — use m · use m, only: a, b => c · include 'x.inc' · #include "x.h" · submodule (부모)
;   use, intrinsic :: m 은 컴파일러 것이라 잇지 않는다. 표준 내장 모듈 이름(iso_fortran_env · iso_c_binding · ieee_*)은 use, non_intrinsic :: 일 때만 저장소에서 찾는다
((use_statement . (module_name) @module .) @import @open (#not-match? @import "(?i)^use\\s*,\\s*(non_)?intrinsic") (#not-match? @module "(?i)^(iso_fortran_env|iso_c_binding|ieee_arithmetic|ieee_exceptions|ieee_features)$"))
((use_statement (module_name) @module (use_alias)) @import @open (#not-match? @import "(?i)^use\\s*,\\s*(non_)?intrinsic") (#not-match? @module "(?i)^(iso_fortran_env|iso_c_binding|ieee_arithmetic|ieee_exceptions|ieee_features)$"))
((use_statement (module_name) @module (included_items [(identifier) @item (use_alias (local_name) @item)])) @import (#not-match? @import "(?i)^use\\s*,\\s*(non_)?intrinsic") (#not-match? @module "(?i)^(iso_fortran_env|iso_c_binding|ieee_arithmetic|ieee_exceptions|ieee_features)$"))
((use_statement . (module_name) @module .) @import @open (#match? @import "(?i)^use\\s*,\\s*non_intrinsic"))
((use_statement (module_name) @module (use_alias)) @import @open (#match? @import "(?i)^use\\s*,\\s*non_intrinsic"))
((use_statement (module_name) @module (included_items [(identifier) @item (use_alias (local_name) @item)])) @import (#match? @import "(?i)^use\\s*,\\s*non_intrinsic"))
(include_statement path: (filename) @path) @import @open
(preproc_include path: [(string_literal) (system_lib_string)] @path) @import @open
(submodule_statement ancestor: (module_name) @module) @import @open
