; 모듈 이름 = 파일 이름공간
(header module: (module) @name) @package

; 정의 — 맨 위 것만(where · let 안 함수는 빼고). 여러 줄 정의는 첫 줄이 남는다
(declarations (function name: (variable) @name) @def.function)
(declarations (bind name: (variable) @name) @def.function)
(declarations (data_type name: (name) @name) @def.class)
(declarations (newtype name: (name) @name) @def.class)
(declarations (type_synonym name: (name) @name) @def.type)
(declarations (type_family name: (name) @name) @def.type)
(declarations (class name: (name) @name) @def.interface)
; 레코드 필드 = 맨 위 함수(필드 고르개)
(fields (field name: (field_name (variable) @name)) @def.function)
; class 안 메서드 원형 = 그 class 의 메서드(부르는 곳이 잇는 과녁)
(class_declarations (signature name: (variable) @name) @def.function)
(declarations (foreign_import (signature name: (variable) @name)) @def.function)
; where · let 안 이름 — 밖에서 부를 수 없으니 과녁은 아니고(const) 같은 이름 가져온 함수를 가리기만 한다
(local_binds [(function name: (variable) @name) (bind name: (variable) @name)] @def.const)

; 부름 — f a b 는 apply 가 겹치므로 가장 안쪽 머리만
(apply function: (variable) @name) @call
(apply function: (qualified module: (module) @recv id: (variable) @name)) @call
; do 안 홀로 선 동작(initialize · O.go) · x <- act
(exp [(variable) @name (qualified module: (module) @recv id: (variable) @name)]) @call
(bind expression: [(variable) @name (qualified module: (module) @recv id: (variable) @name)]) @call
; f $ x · x & f · f <$> x
(infix left_operand: [(variable) @name (qualified module: (module) @recv id: (variable) @name)] operator: (operator) @_op (#any-of? @_op "$" "$!" "<$>" "<$" "=<<")) @call
(infix operator: (operator) @_op right_operand: [(variable) @name (qualified module: (module) @recv id: (variable) @name)] (#any-of? @_op "&" "<&>" ">>=")) @call
; a `f` b
(infix operator: (infix_id [(variable) @name (qualified module: (module) @recv id: (variable) @name)])) @call
; 생성자 — Foo x · Foo { .. } (data 이름과 같은 생성자만 이어진다)
(apply function: (constructor) @name) @new
(apply function: (qualified module: (module) @recv id: (constructor) @name)) @new
(record expression: (constructor) @name) @new
(record expression: (qualified module: (module) @recv id: (constructor) @name)) @new

; 가져오기 — qualified(앞 · 뒤 어느 쪽이든)는 이름을 열지 않는다
; import qualified M — M.f 로만 쓴다(모듈 이름 자체를 별칭으로 — 열리지 않게)
((import module: (module) @module @alias !alias) @import (#match? @import "\\bqualified\\b"))
; import [qualified] M as X — X.f
(import module: (module) @module alias: (module) @alias) @import
; import M · import M as X · import M hiding (…) — 이름을 다 연다
((import module: (module) @module !names) @import (#not-match? @import "\\bqualified\\b"))
((import module: (module) @module "hiding") @import (#not-match? @import "\\bqualified\\b"))
; import M (f, T(..)) — 고른 이름만
((import module: (module) @module names: (import_list name: (import_name [variable: (variable) type: (name)] @item))) @import
 (#not-match? @import "\\b(qualified|hiding)\\b"))

; 값의 이름(찾기에만 나열 — @def.value): 자료 생성자
(data_constructor (_ name: (constructor) @name)) @def.value
(newtype_constructor name: (constructor) @name) @def.value
(gadt_constructor name: (constructor) @name) @def.value
; 값의 이름 끝
