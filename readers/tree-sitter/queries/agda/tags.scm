; 모듈 이름 = 파일 이름공간
(source_file (module (module_name (qid) @name)) @package)
; 머리가 못 읽은 자리(ERROR) 안에 든 파일(머리에 매개변수를 여러 줄로 적은 Algebra.Definitions · 앞에서 읽기가 어긋난 Function.Bundles) — 파일의 첫 module 이 머리다(꾸러미는 처음 찾은 것 하나만 쓴다). 점 든 이름만: 안쪽 모듈(Ops)은 점이 없는데 머리를 못 찾은 파일에서 꾸러미가 되면 틀린다
((ERROR (module (module_name (qid) @name)) @package) (#match? @name "\\."))
((ERROR "module" . (qid) @name) @package (#match? @name "\\."))

; 몸이 붙지 않은 module(파일 머리 · 문법이 몸을 밖으로 흘린 안쪽 module)은 이름만 나열한다. 몸이 붙은 것은 아래 @def.module 이 읽는다.
; @def.module 로 두면 파일 이름과 같은 타입(Functor.agda 안의 Functor)을 가리는 이 파일의 정의가 되어 부름 풀이가 달라진다 — 나열만 하는 자리는 type 뿐이다
((module (module_name (qid) @name @def.type @listed) .) (#not-eq? @name "_"))
((module (module_name (qid) @name @def.type @listed) [(typed_binding) (untyped_binding)] .) (#not-eq? @name "_"))
; 머리 끝에 주석이 붙은 것(매개변수마다 `-- 설명`) · infix 줄까지만 읽고 몸을 흘린 것 · 머리째 못 읽은 자리에 든 것
((module (module_name (qid) @name @def.type @listed) (comment) .) @_m (#not-eq? @name "_") (#match? @_m "\\swhere\\s*$"))
((module (module_name (qid) @name @def.type @listed) . (infix) .) (#not-eq? @name "_"))
((ERROR "module" . (qid) @name @def.type @listed) (#not-eq? @name "_"))

; 정의 — 이름 거르기(아래 #not-match 셋): 줄 긋기 · 화살표만의 글(잘못 읽힌 자리에서 나온다 — <→≢ · ×≡ 처럼 연산 기호로만 지은 이름의 서명은 읽는다. 가리킴 쪽은 연산자와 못 갈라 그대로 뺀다) · 한 글자(와 xs) 이름(변수다 · 정의 쪽은 n1 · f2 처럼 ASCII 숫자가 붙은 서명은 읽는다). < > ' 로 시작 · 끝나거나 [ ] 가 든 이름(<-trans · foo')은 lang.json ident · keep_ends 로 그대로 읽는다
(data (data_name) @name @def.class)
(data_signature (data_name) @name @def.proto)
(record (record_name (qid) @name)) @def.class
(record_signature (record_name (qid) @name)) @def.proto
(module (module_name (qid) @name) [(function) (data) (record) (private) (postulate) (open) (module) (module_macro)]) @def.module @listed
(module_macro (module_name (qid) @name)) @def.module @listed

; private variable 묶음 바로 뒤의 data · record · module — 문법이 그 낱말만 묶음 끝의 ERROR 로 떼고 머리를 함수로 읽는다(생성자 · 필드는 그 함수의 where 안에 든다)
((private (ERROR) @_k .) . (function (lhs (function_name . (atom (qid) @name @def.class)))) (#eq? @_k "data"))
((private (ERROR) @_k .) . (function (lhs (function_name . (atom (qid) @name)))) @def.class (#eq? @_k "record"))
((private (ERROR) @_k .) . (function (lhs (function_name . (atom (qid) @name)))) @def.module @listed (#eq? @_k "module") (#not-eq? @name "_"))
((private (ERROR) @_k .) . (function (where (function (lhs (function_name . (atom (qid) @name) .))) @def.function)) (#eq? @_k "data") (#not-match? @name "^[-=|→:;]+$"))

; 머리는 읽었는데 뒤가 어긋나 못 읽은 자리에 남은 data · record — 못 읽은 자리는 파일 끝까지 가기도 하니 이름만 정의 노드로 잡는다
(ERROR "data" . (data_name) @name @def.class)
(ERROR "record" . (qid) @name @def.class)

; 문법이 이름만 있는 함수와 `:` 로 시작하는 함수 둘로 가른 서명 — private variable 묶음 바로 뒤의 `f : T` 와, `:` 를 다음 줄에 쓴 것. 이름 하나뿐이고 = 도 없는 것에 `:` 가 바로 이어질 때만 서명이다.
; 바로 앞이 몸을 흘린 private · where 면 밖에서 부를 수 없는 이름이라 아래에서 나열만 한다
([(source_file (_) @_b . (function (lhs . (_) @name)) @def.function . (function (lhs . (_) @_t)))
  (module (_) @_b . (function (lhs . (_) @name)) @def.function . (function (lhs . (_) @_t)))
  (ERROR (_) @_b . (function (lhs . (_) @name)) @def.function . (function (lhs . (_) @_t)))]
 (#eq? @_t ":") (#match? @def.function "^\\S+\\s*$") (#not-match? @_b "^(private|where)\\s*$")
 (#not-match? @name "^[-=|→:;]+$|^([a-zA-IK-Zℓ]|[a-z]s)[₀-₉′']*$|^_$"))
(([(private) (function)] @_b . (function (lhs . (_) @name)) @def.const @listed . (function (lhs . (_) @_t)))
 (#eq? @_t ":") (#match? @def.const "^\\S+\\s*$") (#match? @_b "^(private|where)\\s*$") (#not-match? @name "^_$"))

; 함수 서명 `f : T` — 이름이 하나인 것만(잘못 읽힌 줄은 낱말 여럿이 이름 자리에 온다)
([(source_file (function (lhs (function_name . (atom (qid) @name) .))) @def.function)
  (mutual (function (lhs (function_name . (atom (qid) @name) .))) @def.function)
  (abstract (function (lhs (function_name . (atom (qid) @name) .))) @def.function)
  (instance (function (lhs (function_name . (atom (qid) @name) .))) @def.function)
  (macro (function (lhs (function_name . (atom (qid) @name) .))) @def.function)
  (postulate (function (lhs (function_name . (atom (qid) @name) .))) @def.function)
  (module (function (lhs (function_name . (atom (qid) @name) .))) @def.function)
  (record_declarations_block (function (lhs (function_name . (atom (qid) @name) .))) @def.function)
  (ERROR (function (lhs (function_name . (atom (qid) @name) .))) @def.function)]
 (#not-match? @name "^[-=|→:;]+$|^([a-zA-IK-Zℓ]|[a-z]s)[₀-₉′']*$"))
; 생성자 — data 안(`Left Center Right : T` 처럼 여럿)
((data (function (lhs (function_name (atom (qid) @name)))) @def.function)
 (#not-match? @name "^[-=|→:;]+$"))
; private · where 안 — 밖에서 부를 수 없으니 과녁이 아니고(const) 같은 이름의 가져온 것을 가린다
((private (function (lhs (function_name (atom (qid) @name)))) @def.const @listed))
((where (function (lhs (function_name (atom (qid) @name)))) @def.const @listed))
(generalize (signature (field_name) @name) @def.const @listed)
; 레코드 필드. 문법이 둘째 record 부터 몸을 못 읽어 필드가 맨 바깥으로 나온다 — 그런 것은 과녁에서 뺀다(const)
((record_declarations_block (fields (signature (field_name) @name) @def.function)))
([(source_file (fields (signature (field_name) @name) @def.const)) (ERROR (fields (signature (field_name) @name) @def.const))])
((type_signature (field_name) @name) @def.function)
((record_constructor (id) @name) @def.function)
((pattern (id) @name) @def.function)

; 가리킴 — 식 · 타입 안의 이름. 같은 걸러내기(연산 기호만 · 한 글자 · xs · [] · List.[] — 모듈이 내장 목록의 빈 것을 다시 내보낸 것일 수 있다)
; to 는 다음 줄에 쓴 renaming (a to b) 이 식으로 읽힌 것이 대부분이라 뺀다
((expr (atom (qid) @name) @call)
 (#not-match? @name "^[-+*=<>|≤≥≡≢≈≅≃∼∘∙·×⊎⊕⊗⊖∣∤∈∉∋⊆⊇⊂⊃∪∩∧∨→←↔↦⇒⇔∷$#&%^~!?/;:]+$|\\.[-+*=<>|≤≥≡≢≈∘∙·×⊎∣∸∨∧∷$^!?/]+$|^([a-zA-IK-Zℓ]|[a-z]s)[0-9₀-₉′']*$|^(.*\\.)?[\\[\\]]+$")
 (#not-eq? @name "to"))

; 가져오기
(open (import (module_name (qid) @module))) @import
((open "open" @open (import)) @import (#not-match? @import "\\busing\\s*\\("))
(open (import) (import_directive "using" (id) @item)) @import
(open (import) (import_directive (renaming . (id) @item.name (id) @item))) @import
(open (import) (import_directive "public") @export) @import
((open (import) . (atom (qid) @_as) . (atom (qid) @alias)) @import (#eq? @_as "as"))
(source_file (import (module_name (qid) @module @alias)) @import)
(module (import (module_name (qid) @module @alias)) @import)
(private (import (module_name (qid) @module @alias)) @import)
; 문법이 `import M as N` 을 못 읽는다 — ERROR 안의 import 와 바로 뒤에 잘못 읽힌 `as N` 절을 합친다
(source_file (ERROR (import (module_name (qid) @module)) @import))
(((ERROR (import (module_name (qid) @module)) @import) . (function (lhs (_) (_) @alias)) @_f) (#match? @_f "^as\\s"))
