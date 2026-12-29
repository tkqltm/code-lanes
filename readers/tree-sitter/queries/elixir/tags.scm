; 정의 — defmodule A.B 는 이름이 A.B(안의 def 는 그 모듈 것)
(call target: (identifier) @_k (arguments . (alias) @name) (#eq? @_k "defmodule")) @def.module @listed
(call target: (identifier) @_k (arguments . (alias) @name) (#eq? @_k "defprotocol")) @def.interface
; 인자 수(arity) — f/1 과 f/2 는 다른 함수다. 매개변수 목록을 @args 로(기본값 `b \\ 1` 은 lang.json arity.opt), 괄호 없는 `def k` 는 이름 노드를 @args 로 달아 0
(call
  target: (identifier) @_k
  (arguments . [(call target: (identifier) @name (arguments)? @args)
                (binary_operator left: (call target: (identifier) @name (arguments)? @args) operator: "when")
                (identifier) @name @args])
  (#any-of? @_k "def" "defp" "defmacro" "defmacrop" "defguard" "defguardp" "defdelegate" "defn" "defnp")) @def.function
; defimpl P, for: T — 안의 def 는 T 아래(프로토콜 P 의 선언과 섞이지 않게)
(call target: (identifier) @_k (arguments . (alias) (keywords (pair key: (keyword) @_for value: (alias) @name))) (#eq? @_k "defimpl") (#match? @_for "^for:")) @scope

; 부름 — f(x) · x |> f() (정의 · 흐름 낱말은 빼고). 인자 목록을 @args 로, do … end 는 인자 하나 더, a |> f(b) 는 a 가 첫 인자
((call target: (identifier) @name (arguments)? @args (do_block)? @arg) @call
 (#not-any-of? @name "def" "defp" "defmacro" "defmacrop" "defguard" "defguardp" "defdelegate" "defn" "defnp" "defmodule" "defprotocol" "defimpl" "defstruct" "defexception" "defoverridable" "alias" "import" "require" "use" "if" "unless" "case" "cond" "with" "for" "try" "receive" "quote" "unquote" "unquote_splicing" "raise" "reraise" "throw" "super" "fn"))
((binary_operator left: (_) @arg operator: "|>" right: (call target: (identifier) @name (arguments)? @args)) @call
 (#not-any-of? @name "def" "defp" "defmacro" "defmacrop" "defguard" "defguardp" "defdelegate" "defn" "defnp" "defmodule" "defprotocol" "defimpl" "defstruct" "defexception" "defoverridable" "alias" "import" "require" "use" "if" "unless" "case" "cond" "with" "for" "try" "receive" "quote" "unquote" "unquote_splicing" "raise" "reraise" "throw" "super" "fn"))
; A.B.f(x) — 받는 쪽이 모듈 이름일 때만(변수 · :erlang 모듈은 빼고)
(call target: (dot left: (alias) @recv right: (identifier) @name) (arguments)? @args (do_block)? @arg) @call
(binary_operator left: (_) @arg operator: "|>" right: (call target: (dot left: (alias) @recv right: (identifier) @name) (arguments)? @args)) @call
; 부름이 아닌 자리 — 타입 선언(`@spec f(x) :: t`) 안 전부와 속성 이름(`@doc "…"` · `@limit 5`). 속성 값 안의 부름(`@opts f()` 의 f)은 부름이다
((unary_operator operator: "@" operand: (call target: (identifier) @_k)) @nocall (#any-of? @_k "spec" "type" "typep" "opaque" "callback" "macrocallback"))
(unary_operator operator: "@" operand: (call target: (identifier) @nocall))
; &f/1 — 수가 글로 적혀 있으면 그 수
(unary_operator operator: "&" operand: (binary_operator left: (identifier) @name operator: "/")) @call
(unary_operator operator: "&" operand: (binary_operator left: (identifier) @name operator: "/" right: (integer) @arity)) @call
; %A.B{…} — 구조체는 그 모듈
(map (struct (alias) @name)) @new

; 가져오기
; alias A.B — 고른 이름 B(별칭으로 두면 B.C.f() 를 B 파일에서 찾는다). B.f() 는 아는 모듈 이름 B 로 찾고, 같은 끝 이름이 여럿이면 이 B 로 좁힌다
(call target: (identifier) @_k (arguments . (alias) @module @item .) (#eq? @_k "alias")) @import
; alias A.B, as: C
(call target: (identifier) @_k (arguments . (alias) @module . (keywords (pair key: (keyword) @_as value: (alias) @alias))) (#eq? @_k "alias") (#match? @_as "^as:")) @import
; require · use — 그 모듈에 기댈 뿐 이름을 열지도 별칭을 만들지도 않는다(같은 끝 이름 좁히기에만)
(call target: (identifier) @_k (arguments . (alias) @module @item) (#any-of? @_k "require" "use")) @import
; import A.B — 이름을 다 연다 / only: [f: 1] 은 고른 이름만
(call target: (identifier) @_k (arguments . (alias) @module @open .) (#eq? @_k "import")) @import
(call target: (identifier) @_k (arguments . (alias) @module @open . (keywords (pair key: (keyword) @_o))) (#eq? @_k "import") (#match? @_o "^except:")) @import
(call target: (identifier) @_k (arguments . (alias) @module @open . (keywords (pair key: (keyword) @_o value: (atom)))) (#eq? @_k "import") (#match? @_o "^only:")) @import
(call target: (identifier) @_k (arguments . (alias) @module . (keywords (pair key: (keyword) @_o value: (list (keywords (pair key: (keyword) @item)))))) (#eq? @_k "import") (#match? @_o "^only:")) @import

; 값의 이름(찾기에만 나열 — @def.value): 모듈 속성(`@timeout 5000`)과 타입(`@type t :: …`). 언어와 시험 틀이 뜻을 정해 둔 속성은 이름이 아니다
((unary_operator operator: "@" operand: (call target: (identifier) @name (arguments))) @def.value (#not-any-of? @name "moduledoc" "doc" "typedoc" "shortdoc" "spec" "type" "typep" "opaque" "callback" "macrocallback" "optional_callbacks" "impl" "behaviour" "derive" "enforce_keys" "compile" "dialyzer" "before_compile" "after_compile" "after_verify" "on_definition" "on_load" "external_resource" "deprecated" "since" "vsn" "nifs" "fallback_to_any" "protocol" "for" "tag" "moduletag" "describetag"))
((unary_operator operator: "@" operand: (call target: (identifier) @_t (arguments (binary_operator left: (_) @name)))) @def.alias (#any-of? @_t "type" "typep" "opaque"))
; 값의 이름 끝
