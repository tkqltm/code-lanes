; Clojure — 모두 목록이라 머리 낱말과 자리로 가른다. 이름은 sym_name 만(^:private 같은 메타는 sym_lit 안에 든다).

; 이름공간
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit name: (sym_name) @name) (#eq? @_h "ns")) @package
(list_lit . (sym_lit name: (sym_name) @_h) . (quoting_lit value: (sym_lit name: (sym_name) @name)) (#eq? @_h "in-ns")) @package

; 정의
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit name: (sym_name) @name)
  (#any-of? @_h "defn" "defn-" "defmulti" "definline" "defroutes")) @def.function
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit name: (sym_name) @name) (#eq? @_h "defmacro")) @def.macro
; (def x v) — 값이 목록(fn · partial · comp · 부름 결과)이면 부를 수 있는 것으로, 나머지는 값(const). 같은 자리는 앞 종류(function)만 남는다
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit name: (sym_name) @name)
  (#any-of? @_h "def" "defonce")) @def.const @listed
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit name: (sym_name) @name) . (list_lit) .
  (#any-of? @_h "def" "defonce")) @def.function
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit name: (sym_name) @name) . (str_lit) . (list_lit) .
  (#any-of? @_h "def" "defonce")) @def.function
; 프로토콜 — 메서드는 이름공간의 함수다. 이름 자리만 정의 노드로 잡아 메서드가 그 안에 담기지 않게 한다
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit name: (sym_name) @name) @def.interface
  (#any-of? @_h "defprotocol" "definterface"))
(list_lit . (sym_lit name: (sym_name) @_h) (list_lit . (sym_lit name: (sym_name) @name)) @def.function
  (#eq? @_h "defprotocol"))
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit name: (sym_name) @name) @def.class
  (#any-of? @_h "defrecord" "deftype"))

; 가리킴 — 구현하는 프로토콜 · 늘리는 타입
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit) . (vec_lit)
  value: (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name) @new
  (#any-of? @_h "defrecord" "deftype"))
(list_lit . (sym_lit name: (sym_name) @_h)
  value: (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name) @new
  (#any-of? @_h "reify" "extend-type" "extend-protocol"))
; defmethod 는 부름 풀이에서는 정의가 아니라 그 다중 메서드를 가리킨다. 찾기에는 같은 이름의 구현으로 나열한다(@listed — 이름이 같은 defmulti 곁에 나온다)
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit namespace: (sym_ns)? name: (sym_name) @name) @def.const @listed
  (#eq? @_h "defmethod"))
(list_lit . (sym_lit name: (sym_name) @_h) . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name) @call
  (#eq? @_h "defmethod"))

; 부름 — 목록이 식 자리에 있을 때만. 맨 위
(source (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
; 목록 안의 목록 — 바깥 머리가 낱말이면, 메서드 구현 · 지역 함수 묶음 · 선언 목록을 받는 머리는 뺀다
(list_lit . (sym_lit name: (sym_name) @_p)
  value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call
  (#not-any-of? @_p "defprotocol" "definterface" "defrecord" "deftype" "reify" "extend-type" "extend-protocol" "proxy")
  (#not-match? @name "^[.]"))
(list_lit . (kwd_lit name: (kwd_name) @_k)
  value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call
  (#not-any-of? @_k "import" "require" "require-macros" "use" "refer-clojure" "gen-class")
  (#not-match? @name "^[.]"))
(list_lit . [(list_lit) (anon_fn_lit)]
  value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call
  (#not-match? @name "^[.]"))
; 메서드 구현 · 지역 함수의 몸은 머리가 그 메서드 이름인 목록이라 위 둘째 패턴에 걸린다
(vec_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
(map_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
(set_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
(anon_fn_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
(anon_fn_lit . value: (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name) @call (#not-match? @name "^([.]|%)"))
(syn_quoting_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
(unquoting_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
(unquote_splicing_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
(derefing_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
(read_cond_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
(splicing_read_cond_lit value: (list_lit . (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name)) @call (#not-match? @name "^[.]"))
; 실 꿰기에 낱말로 늘어놓은 함수 (-> x foo bar)
(list_lit . (sym_lit name: (sym_name) @_t) . (_)
  value: (sym_lit namespace: (sym_ns)? @recv.type name: (sym_name) @name) @call
  (#any-of? @_t "->" "->>" "some->" "some->>") (#not-match? @name "^[.]"))

; 가져오기 — (:require [a.b :as b :refer [f g]] a.c) · (:use …) · (require '[a.b]). 같은 [ ] 를 잡은 매치는 join 으로 하나가 된다
(list_lit . (kwd_lit name: (kwd_name) @_k)
  value: (vec_lit . value: (sym_lit name: (sym_name) @module)) @import
  (#any-of? @_k "require" "require-macros"))
(list_lit . (kwd_lit name: (kwd_name) @_k)
  value: (vec_lit . value: (sym_lit name: (sym_name) @module) value: (kwd_lit name: (kwd_name) @_a) . value: (sym_lit name: (sym_name) @alias)) @import
  (#any-of? @_k "require" "require-macros" "use") (#any-of? @_a "as" "as-alias"))
(list_lit . (kwd_lit name: (kwd_name) @_k)
  value: (vec_lit . value: (sym_lit name: (sym_name) @module) value: (kwd_lit name: (kwd_name) @_a) . value: (vec_lit value: (sym_lit name: (sym_name) @item))) @import
  (#any-of? @_k "require" "require-macros" "use") (#any-of? @_a "refer" "refer-macros" "only"))
(list_lit . (kwd_lit name: (kwd_name) @_k)
  value: (vec_lit . value: (sym_lit name: (sym_name) @module) value: (kwd_lit name: (kwd_name) @_a) . value: (kwd_lit name: (kwd_name) @_all)) @import @open
  (#any-of? @_k "require" "require-macros") (#eq? @_a "refer") (#eq? @_all "all"))
(list_lit . (kwd_lit name: (kwd_name) @_k) value: (sym_lit name: (sym_name) @module) @import
  (#any-of? @_k "require" "require-macros"))
(list_lit . (kwd_lit name: (kwd_name) @_k) value: (sym_lit name: (sym_name) @module) @import @open
  (#eq? @_k "use"))
; (:use [a.b]) 처럼 :only 없이 벡터만 — 다 연다
(list_lit . (kwd_lit name: (kwd_name) @_k)
  value: (vec_lit . value: (sym_lit name: (sym_name) @module) .) @import @open
  (#eq? @_k "use"))
(list_lit . (kwd_lit name: (kwd_name) @_k)
  value: (vec_lit . value: (sym_lit name: (sym_name) @module)) @import
  (#eq? @_k "use"))
(list_lit . (sym_lit name: (sym_name) @_r)
  value: (quoting_lit value: (vec_lit . value: (sym_lit name: (sym_name) @module)) @import)
  (#any-of? @_r "require" "use"))
(list_lit . (sym_lit name: (sym_name) @_r)
  value: (quoting_lit value: (vec_lit . value: (sym_lit name: (sym_name) @module) value: (kwd_lit name: (kwd_name) @_a) . value: (sym_lit name: (sym_name) @alias)) @import)
  (#any-of? @_r "require" "use") (#eq? @_a "as"))
(list_lit . (sym_lit name: (sym_name) @_r)
  value: (quoting_lit value: (vec_lit . value: (sym_lit name: (sym_name) @module) value: (kwd_lit name: (kwd_name) @_a) . value: (vec_lit value: (sym_lit name: (sym_name) @item))) @import)
  (#any-of? @_r "require" "use") (#any-of? @_a "refer" "only"))
(list_lit . (sym_lit name: (sym_name) @_r) value: (quoting_lit value: (sym_lit name: (sym_name) @module) @import)
  (#any-of? @_r "require" "use"))
