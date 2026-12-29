; 모듈 이름 = 파일 이름공간(module A::B where · interface module I where)
(module name: (module_name [(identifier) (qualified_name)] @name)) @package
(interface_module name: (module_name [(identifier) (qualified_name)] @name)) @package

; 정의 — 머리 없는 파일 · module 몸 · private 몸의 것. submodule 몸 안 것은 그 하위 모듈의 것(담는 곳)이라
; 이 파일을 가져온 쪽에서 받는 쪽 없이 닿지 않는다. where 안 함수는 아래 const
((source_file (function name: (identifier) @name) @def.function))
((declarations (function name: (identifier) @name) @def.function))
((private (function name: (identifier) @name) @def.function))
((source_file (property name: (identifier) @name) @def.function))
((declarations (property name: (identifier) @name) @def.function))
((private (property name: (identifier) @name) @def.function))
((source_file (primitive name: (identifier) @name) @def.function))
((declarations (primitive name: (identifier) @name) @def.function))
((private (primitive name: (identifier) @name) @def.function))
((source_file (foreign name: (identifier) @name) @def.function))
((declarations (foreign name: (identifier) @name) @def.function))
((private (foreign name: (identifier) @name) @def.function))
; 타입 이름 — type T = … · type T a = … · type constraint C a = … · newtype T = { … } · enum T = …
((source_file (type_synonym name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.type))
((declarations (type_synonym name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.type))
((private (type_synonym name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.type))
((source_file (constraint_synonym name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.type))
((declarations (constraint_synonym name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.type))
((private (constraint_synonym name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.type))
((source_file (newtype name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.class))
((declarations (newtype name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.class))
((private (newtype name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.class))
; enum 은 이름 노드만 정의로 — 몸 전체로 잡으면 생성자가 그 안 메서드가 되어 받는 쪽 없이 닿지 않는다
((source_file (enum name: [(identifier) @name @def.class (type_application constructor: (identifier) @name @def.class)])))
((declarations (enum name: [(identifier) @name @def.class (type_application constructor: (identifier) @name @def.class)])))
((private (enum name: [(identifier) @name @def.class (type_application constructor: (identifier) @name @def.class)])))
; enum 생성자 = 부를 수 있는 함수(Some x)
((enum (constructor [(identifier) @name (type_application constructor: (identifier) @name)]) @def.function))
; 하위 모듈 · 하위 인터페이스 = 담는 곳. 하위 모듈은 정의(이름 노드만)와 클래스 같은 담는 곳(@scope)을 따로 잡는다 —
; 모듈 정의로 몸을 담으면 그 안 함수가 이름공간 함수(맨 위)가 되어 이 파일을 가져온 쪽에서 닿는다.
; @scope 는 노드 전체로 — 몸만 잡으면 module T15 안 submodule A 가 한정 이름 T15.A 가 되어 맨 위 모듈 T15::A(다른 파일)와 겹쳐
; import T15::A 를 못 푼다(표본 6 줄). 그래서 정의 목록의 담는 곳에 제 이름이 붙는다(A 의 담는 곳 A)
(submodule name: (module_name [(identifier) (qualified_name)] @name @def.module @listed))
(submodule name: (module_name [(identifier) (qualified_name)] @name)) @scope
(interface_submodule name: (identifier) @name) @def.interface
; parameter 몸 · interface 몸의 이름 원형 — 펑터가 받는 값(몸이 없는 선언)
((parameter (signature_declaration name: (identifier) @name) @def.function))
((signature (signature_declaration name: (identifier) @name) @def.function))
((parameter (type_parameter name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.type))
((signature (type_parameter name: [(identifier) @name (type_application constructor: (identifier) @name)]) @def.type))
; where 안 이름 — 밖에서 부를 수 없으니 과녁은 아니고(const) 같은 이름 가져온 함수를 가리기만 한다
((local_declarations (function name: (identifier) @name) @def.const))

; 부름 — f a b 의 머리(이름 · M::f)
((application function: [(identifier) (qualified_name)] @name) @call)

; 가져오기 — import M as X 는 X::f 로만 쓴다(이름을 열지 않음)
(import module: (module_name [(identifier) (qualified_name)] @module) alias: (module_name) @alias) @import
; import M · import interface I — 이름을 다 연다
(import module: (module_name [(identifier) (qualified_name)] @module) !alias !list) @import
; import M hiding (…) — 이름을 다 연다
(import module: (module_name [(identifier) (qualified_name)] @module) !alias list: (import_list "hiding")) @import
; import M (f, g) — 고른 이름만
((import module: (module_name [(identifier) (qualified_name)] @module) !alias list: (import_list (identifier) @item)) @import
 (#not-match? @import "\\bhiding\\b"))
; import submodule M — 같은 파일 안 하위 모듈이라 잇지 않는다
; module N = F { X } · submodule N = F where … — 펑터 F 를 가리킨다. 이름은 열지 않고 N::f 를 F 로(별칭 N)
(module name: (module_name) @alias functor: (module_name [(identifier) (qualified_name)] @module)) @import
(submodule name: (module_name) @alias functor: (module_name [(identifier) (qualified_name)] @module)) @import
(interface_module name: (module_name) @alias functor: (module_name [(identifier) (qualified_name)] @module)) @import
(interface_submodule name: (identifier) @alias functor: (module_name [(identifier) (qualified_name)] @module)) @import
; 펑터 인자 { X } · { n = X } — 그 모듈을 가리키기만 한다(제 이름을 별칭으로 — 열리지 않게)
(module_arguments (module_name [(identifier) (qualified_name)] @module @alias) @import)
(named_module_argument value: (module_name [(identifier) (qualified_name)] @module @alias) @import)
; include "B.cry" — 그 파일을 끼워 넣는다
(include path: (string) @path) @import
