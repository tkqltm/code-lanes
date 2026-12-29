; 정의 — module 이 담는 곳. function f(…) · f(…) = … · struct · abstract type · macro
(module_definition name: (identifier) @name) @def.module
(function_definition (signature [
  (call_expression . (identifier) @name)
  (typed_expression . (call_expression . (identifier) @name))
  (where_expression . [(call_expression . (identifier) @name) (typed_expression . (call_expression . (identifier) @name))])])) @def.function
(assignment . [
  (call_expression . (identifier) @name)
  (where_expression . (call_expression . (identifier) @name))] (operator) @_eq (#eq? @_eq "=")) @def.function
; 몸 어딘가를 문법이 못 읽으면(elseif :def! == ast[1] · for i = 1:2:n 따위) 함수 전체가 ERROR 로 풀린다 — 머리 function f(…) 는 남아 있으니 거기서 정의를 되찾는다
(ERROR "function" . (signature [
  (call_expression . (identifier) @name)
  (typed_expression . (call_expression . (identifier) @name))
  (where_expression . [(call_expression . (identifier) @name) (typed_expression . (call_expression . (identifier) @name))])]) @def.function)
; function Base.get(…) — 다른 모듈의 함수에 메서드를 더한다. 점이 든 이름 통째로 이름 칸에 두어 Base 가 담는 곳이 되게 한다(맨 이름 get 으로 적으면 다른 파일의 get 부름이 이 메서드로 잘못 간다)
(function_definition (signature [
  (call_expression . (field_expression) @name)
  (typed_expression . (call_expression . (field_expression) @name))
  (where_expression . [(call_expression . (field_expression) @name) (typed_expression . (call_expression . (field_expression) @name))])])) @def.function
; function PriorityQueue{K,V,O}(…) — 형 매개변수가 붙은 만들개
(function_definition (signature [
  (call_expression . (parametrized_type_expression . (identifier) @name))
  (typed_expression . (call_expression . (parametrized_type_expression . (identifier) @name)))
  (where_expression . [(call_expression . (parametrized_type_expression . (identifier) @name)) (typed_expression . (call_expression . (parametrized_type_expression . (identifier) @name)))])])) @def.function
(struct_definition (type_head [(identifier) @name (parametrized_type_expression . (identifier) @name)])) @def.class
(struct_definition (type_head (binary_expression . [(identifier) @name (parametrized_type_expression . (identifier) @name)]
  (operator) . [(identifier) @base (parametrized_type_expression . (identifier) @base) (field_expression) @base]))) @def.class
(abstract_definition (type_head [(identifier) @name (binary_expression . (identifier) @name)])) @def.type
; 매크로 @weights 와 함수 weights 는 이름 칸이 같아도 다른 이름이다 — 짝 표시(@twin)가 같은 것끼리만 잇는다(lang.json twin_apart)
(macro_definition (signature (call_expression . (identifier) @name))) @def.macro @twin

; 부름 — f(x) · M.f(x) · @m
(call_expression . (identifier) @name (#not-any-of? @name "include" "println" "print" "error" "throw" "length" "push!" "isempty" "string")) @call
(call_expression . (field_expression value: (_) @recv . (identifier) @name)) @call
(macrocall_expression (macro_identifier (identifier) @name)
  (#not-any-of? @name "time" "show" "test" "testset" "test_throws" "inbounds" "assert" "info" "warn" "debug" "error" "eval" "inline" "kwdef" "enum" "view" "views" "__DIR__" "__FILE__" "sprintf" "printf" "doc" "static" "async" "spawn" "threads" "simd" "nospecialize" "generated" "assert")) @call @twin

; 저장소에 정의가 하나뿐이어도 그 정의라고 못 박을 수 없는 이름은 추정으로 내린다.
; 1) Base · Statistics · LinearAlgebra 가 내보내는 이름 — import Base: size 뒤 size(w::W) = … 로 넓힌 메서드가 저장소에 하나 있어도 size(x) 는 대개 원래 것이다
(call_expression . (identifier) @unsure (#any-of? @unsure
  "lt" "less" "isless" "isequal" "cmp" "size" "axes" "ndims" "eltype" "keytype" "valtype" "sum" "prod" "mean" "mean!" "std" "stdm" "var" "varm" "median" "median!" "middle" "quantile" "quantile!"
  "cor" "cov" "minimum" "maximum" "extrema" "findmin" "findmax" "argmin" "argmax" "min" "max" "minmax" "clamp" "any" "all" "count" "map" "map!" "foreach" "filter" "filter!" "reduce" "mapreduce"
  "foldl" "foldr" "accumulate" "accumulate!" "cumsum" "cumsum!" "cumprod" "cumprod!" "diff" "broadcast" "broadcast!" "collect" "iterate" "copy" "copy!" "copyto!" "deepcopy" "similar" "convert"
  "promote" "promote_rule" "promote_type" "reinterpret" "reshape" "vec" "get" "get!" "getindex" "setindex!" "haskey" "getkey" "delete!" "deleteat!" "insert!" "splice!" "pop!" "popat!" "popfirst!"
  "pushfirst!" "append!" "prepend!" "empty" "empty!" "keys" "values" "pairs" "merge" "merge!" "mergewith" "mergewith!" "in" "union" "union!" "intersect" "intersect!" "setdiff" "setdiff!" "symdiff"
  "symdiff!" "issubset" "isdisjoint" "issetequal" "unique" "unique!" "allunique" "first" "last" "firstindex" "lastindex" "eachindex" "nextind" "prevind" "view" "parent" "sizehint!" "resize!" "fill"
  "fill!" "zeros" "ones" "zero" "one" "oneunit" "iszero" "isone" "rand" "rand!" "randn" "randn!" "shuffle" "shuffle!" "sort" "sort!" "sortperm" "sortperm!" "issorted" "searchsorted"
  "searchsortedfirst" "searchsortedlast" "partialsort" "partialsort!" "partialsortperm" "reverse" "reverse!" "rotl90" "rotr90" "circshift" "permutedims" "transpose" "adjoint" "dot" "norm" "normalize"
  "normalize!" "cross" "inv" "det" "show" "display" "print" "println" "repr" "summary" "dump" "write" "read" "read!" "readline" "readlines" "eachline" "open" "close" "flush" "seek" "position" "eof"
  "lock" "unlock" "trylock" "wait" "notify" "put!" "take!" "fetch" "schedule" "yield" "isopen" "isready" "bind" "reset" "run" "kill" "abs" "abs2" "sign" "signbit" "exp" "exp2" "exp10" "expm1" "log"
  "log2" "log10" "log1p" "sqrt" "cbrt" "sin" "cos" "tan" "sinh" "cosh" "tanh" "hypot" "floor" "ceil" "round" "trunc" "div" "fld" "cld" "mod" "rem" "divrem" "fldmod" "mod1" "fld1" "gcd" "lcm" "isnan"
  "isinf" "isfinite" "real" "imag" "conj" "angle" "float" "big" "widen" "typemin" "typemax" "eps" "hash" "objectid" "isvalid" "length" "step" "stride" "strides" "pointer" "ndigits" "digits"
  "bitstring" "parse" "tryparse" "string" "join" "split" "rsplit" "replace" "strip" "lstrip" "rstrip" "chomp" "chop" "startswith" "endswith" "contains" "occursin" "match" "eachmatch" "findfirst"
  "findlast" "findnext" "findprev" "findall" "uppercase" "lowercase" "titlecase" "lpad" "rpad" "textwidth" "identity" "ifelse" "invoke" "applicable" "hasmethod" "which" "methods" "nameof"
  "fieldnames" "getfield" "setfield!" "getproperty" "setproperty!" "propertynames" "hasproperty" "hasfield" "isa" "typeof" "isdefined" "isassigned" "coalesce" "something" "skipmissing" "ismissing"
  "isnothing" "nonmissingtype" "only" "stack" "cat" "hcat" "vcat" "hvcat" "repeat" "zip" "enumerate" "cycle" "take" "drop" "flatten" "partition" "product" "time" "sleep" "exit" "cd" "pwd" "mkdir"
  "mkpath" "rm" "mv" "cp" "stat" "isfile" "isdir" "ispath" "joinpath" "basename" "dirname" "abspath" "relpath" "realpath" "splitext" "expanduser" "tempname" "mktemp" "mktempdir" "include" "eval"
  "esc" "gensym" "rethrow" "showerror" "backtrace" "finalizer" "finalize" "gc"))
; 2) 한두 글자 이름과 함수 매개변수에 흔한 이름 — map 처럼 함수를 받아 부르는 f(x) 가 다른 파일의 f 로 가면 안 된다
(call_expression . (identifier) @unsure (#match? @unsure "^(..?|func|fun|pred|cond|init|step|callback|handler|body|block|closure|kernel|metric|dist|loss|rule|by|key|val|value|next)!?$"))

; 가져오기 — include("x.jl") 는 그 자리에 붙여 넣으니 이름을 다 연다(@open)
(call_expression . (identifier) @_i @open (argument_list . (string_literal (content) @path) .) (#eq? @_i "include")) @import
(call_expression . (identifier) @_i @open
  (argument_list . (call_expression . (identifier) @_j (argument_list . (macrocall_expression) . (string_literal (content) @path) .)) .)
  (#eq? @_i "include") (#eq? @_j "joinpath")) @import
; using M 은 내보낸 이름을 연다, import M 은 M.f 로만(@alias). .M · ..M 은 앞 점을 떼고 모듈 이름으로 찾는다
(using_statement [(identifier) (scoped_identifier)] @module) @import
(using_statement (import_path [(identifier) (scoped_identifier)] @module)) @import
(import_statement (identifier) @module @alias) @import
(import_statement (scoped_identifier (identifier) @alias .) @module) @import
(import_statement (import_path [(identifier) @module @alias (scoped_identifier (identifier) @alias .) @module])) @import
(import_statement (import_alias . (_) @module (identifier) @alias .)) @import
; using M: f, g · import M: f as g
(using_statement (selected_import . [(identifier) (scoped_identifier)] @module [(identifier) @item (import_alias (identifier) @item .)])) @import
(import_statement (selected_import . [(identifier) (scoped_identifier)] @module [(identifier) @item (import_alias (identifier) @item .)])) @import
(using_statement (selected_import . (import_path [(identifier) (scoped_identifier)] @module) [(identifier) @item (import_alias (identifier) @item .)])) @import
(import_statement (selected_import . (import_path [(identifier) (scoped_identifier)] @module) [(identifier) @item (import_alias (identifier) @item .)])) @import

; 값의 이름(찾기에만 나열 — @def.value): 모듈 · 파일의 const · global · 대입, @enum 의 원소(@enum 의 이름은 형). 함수 · let · 되풀이 안의 것은 읽개가 버린다(lang.json value_block). 함수 글을 담았으면 함수다(func_values)
(assignment . [(identifier) (typed_expression)] @name (_) @from .) @def.value
(macrocall_expression (macro_identifier) @_e (macro_argument_list . (_) (identifier) @name @def.value) (#any-of? @_e "@enum" "@enumx"))
(macrocall_expression (macro_identifier) @_e (macro_argument_list . [(identifier) (typed_expression)] @name) (#any-of? @_e "@enum" "@enumx")) @def.alias
; `@enum Color begin red; green = 2 end`(@enumx 는 이름을 Color.red 로 부르는 꾸러미의 것) 의 원소. 맨 위의 begin 묶음은 거의 매크로의 몸이고 가장 흔한 `@testset "…" begin … end` 는 변수를 가두므로, 그 밖의 묶음 안 값은 나열하지 않는다(value_block)
(macrocall_expression (macro_identifier) @_e (macro_argument_list (compound_statement [(identifier) @name @def.value @listed (assignment . (identifier) @name) @def.value @listed])) (#any-of? @_e "@enum" "@enumx"))
; 값의 이름 끝
