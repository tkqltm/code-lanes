; 모듈 이름 = 파일 이름공간(-module(m)). 함수는 메서드가 아니라 함수로 둔다 —
; 받는 쪽 m 이 작은 글자라 메서드로 두면 밖 모듈 부름(quicer:accept)이 저장소의 아무 accept 로 간다
(module_attribute name: (atom) @name) @package
; 인자 수(arity) — f/1 과 f/2 는 다른 함수다. 절마다 매개변수 목록을 @args 로 단다(lang.json overload 가 같은 수의 절을 고른다)
(fun_decl clause: (function_clause name: (atom) @name args: (expr_args) @args)) @def.function
(pp_define lhs: (macro_lhs name: (_) @name)) @def.macro

; 부름 — f(x) · m:f(x) · fun m:f/1 · fun f/1 · ?MACRO
(call expr: (atom) @name args: (expr_args) @args) @call
((remote module: (remote_module module: (atom) @recv) fun: (call expr: (atom) @name args: (expr_args) @args)) @call (#match? @recv "^[a-z]"))
; Mod:f() · ?MODULE:f() — 받는 쪽을 달아 둬서(풀리지 않는다) 안쪽 f() 가 받는 쪽 없는 부름으로 새지 않게
(remote module: (remote_module module: [(var) (macro_call_expr)] @recv) fun: (call expr: (atom) @name)) @call
((external_fun module: (module name: (atom) @recv) fun: (atom) @name) @call (#match? @recv "^[a-z]"))
(internal_fun fun: (atom) @name) @call
; fun f/2 · fun m:f/2 — 수가 글로 적혀 있으면 그 수(?ARITY 같은 매크로면 모름)
((external_fun module: (module name: (atom) @recv) fun: (atom) @name arity: (arity value: (integer) @arity)) @call (#match? @recv "^[a-z]"))
(internal_fun fun: (atom) @name arity: (arity value: (integer) @arity)) @call
(macro_call_expr name: (_) @name) @call

; 가져오기 — -include 는 머리 파일의 매크로 · 레코드를 다 연다
(pp_include file: (string) @path @open) @import
(pp_include_lib file: (string) @path @open) @import
(import_attribute module: (atom) @module funs: (fa fun: (atom) @item)) @import
(behaviour_attribute name: (atom) @module) @import
; 가져오기 문 없이 쓰는 m:f() · fun m:f/1 — 그 줄이 모듈 m 에 기댄다(밖 모듈이면 거기서 멈춘다). 이름은 열지 않는다
((remote module: (remote_module module: (atom) @module)) @import (#match? @module "^[a-z]"))
((external_fun module: (module name: (atom) @module)) @import (#match? @module "^[a-z]"))
