; 정의 — def 함수
(function_definition name: (identifier) @name) @def.function

; 정의 — 파일 맨 위 대입. rule() · macro() · provider() · 다른 이름 다시 묶기(`go_library = _go_library`)는 부를 수 있는 이름이다
(module (expression_statement
  (assignment left: (identifier) @name right: (call function: (_) @_f)) @def.function)
  (#not-eq? @_f "struct"))
(module (expression_statement
  (assignment left: (identifier) @name right: [(identifier) (attribute)]) @def.function))
; 여러 이름에 한꺼번에 묶기 — `foo, _foo = rule_and_macro(…)`
(module (expression_statement
  (assignment left: (pattern_list (identifier) @name)) @def.function))
(module (expression_statement
  (assignment left: (identifier) @name
    right: [(string) (concatenated_string) (list) (dictionary) (tuple) (integer) (float) (true) (false) (none)
            (binary_operator) (conditional_expression) (list_comprehension) (dictionary_comprehension) (subscript)]) @def.const))
; 이름공간 — `paths = struct(basename = _basename, …)`: struct 이름이 담는 곳, 칸 이름이 그 안의 정의(`paths.basename(x)`)
(module (expression_statement
  (assignment left: (identifier) @name right: (call function: (identifier) @_f)) @def.module)
  (#eq? @_f "struct"))
(module (expression_statement
  (assignment left: (identifier)
    right: (call function: (identifier) @_f
      arguments: (argument_list (keyword_argument name: (identifier) @name) @def.function))))
  (#eq? @_f "struct"))

; 부름 — load 는 가져오기라 뺀다. 내장(rule · glob · select …)은 같은 이름 정의를 불러오지 않았으면 잇지 않는다
((call function: (identifier) @name) @call
  (#not-eq? @name "load"))
(call function: (attribute object: (_) @recv attribute: (identifier) @name)) @call

; 가져오기 — load("//pkg:file.bzl", "a", b = "c"). 이 저장소 뿌리에서 찾는 꼬리표(// · @// · @@//)는 모듈 이름으로(: 와 @ 를 / 로 나눔)
((call function: (identifier) @_l
   arguments: (argument_list . (string (string_content) @module) (string (string_content) @item))) @import
  (#eq? @_l "load") (#match? @module "^@{0,2}//"))
((call function: (identifier) @_l
   arguments: (argument_list . (string (string_content) @module)
     (keyword_argument name: (identifier) @item value: (string (string_content) @item.name)))) @import
  (#eq? @_l "load") (#match? @module "^@{0,2}//"))
; 같은 꾸러미 꼬리표(":file.bzl") · 옛 상대 꼬리표("file.bzl")는 쓴 파일 폴더에서. @repo// 는 다른 저장소라 잡지 않는다
((call function: (identifier) @_l
   arguments: (argument_list . (string (string_content) @path) (string (string_content) @item))) @import
  (#eq? @_l "load") (#not-match? @path "^(@|//)"))
((call function: (identifier) @_l
   arguments: (argument_list . (string (string_content) @path)
     (keyword_argument name: (identifier) @item value: (string (string_content) @item.name)))) @import
  (#eq? @_l "load") (#not-match? @path "^(@|//)"))

; 가리킴 — MODULE.bazel 의 use_extension("//go:extensions.bzl", "go_sdk") · use_repo_rule(…) 첫 인자(.bzl 파일)
((call function: (identifier) @_f
   arguments: (argument_list . (string (string_content) @module))) @import
  (#any-of? @_f "use_extension" "use_repo_rule") (#match? @module "^@{0,2}//"))

; 가리킴 — BUILD 의 맨 위 규칙 부름에서 srcs · src · hdrs · data … 에 적은 파일(있는 파일일 때만 줄이 된다. 과녁 이름 ":lib" 은 파일이 아니라 잇지 않는다).
; .bzl 함수 몸 안(매크로)의 글은 그 매크로를 부른 BUILD 꾸러미 기준이라 잡지 않는다 — 맨 위 부름만
(module (expression_statement (call arguments: (argument_list
  ((keyword_argument name: (identifier) @_k
     value: [(list (string (string_content) @path) @import) (string (string_content) @path) @import])
    (#any-of? @_k "srcs" "src" "hdrs" "textual_hdrs" "data" "embedsrcs")
    (#not-match? @path "^(@|//)"))))))
(module (expression_statement (call arguments: (argument_list
  ((keyword_argument name: (identifier) @_k
     value: [(list (string (string_content) @module) @import) (string (string_content) @module) @import])
    (#any-of? @_k "srcs" "src" "hdrs" "textual_hdrs" "data" "embedsrcs")
    (#match? @module "^@{0,2}//"))))))
