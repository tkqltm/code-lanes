; 정의 — {{#*inline "이름"}} … {{/inline}} 은 그 자리에서 쓰는 조각 틀(inline partial)
((inline_partial (inline_partial_open (string_literal) @name)) @def.macro)

; 가져오기 — {{> 이름}} · {{> "경로"}} · {{#> 틀}} 의 첫 칸(조각 틀 이름). 뒤따르는 글 · 이름=값 은 인자라 보지 않는다.
; @partial-block 은 Handlebars 가 넣어 주는 것이지 파일이 아니다. {{> (이름 만드는 식)}} 은 돌려 봐야 알아 잡지 않는다.
; 이름 뒤가 바로 }} 이거나 인자일 때만 — {{> icons/lock}} 처럼 / 를 쓴 맨 이름은 이 문법이 icons 에서 끊고 나머지를 못 읽은 자리(ERROR)로 두니 잡지 않는다
([(partial . [(string_literal) (path_expression)] @path .) (partial_block_open . [(string_literal) (path_expression)] @path .)] @import
  (#not-match? @path "^@"))
([(partial . [(string_literal) (path_expression)] @path . [(hash_pair) (path_expression) (string_literal) (number_literal) (boolean_literal) (null_literal) (subexpression)])
  (partial_block_open . [(string_literal) (path_expression)] @path . [(hash_pair) (path_expression) (string_literal) (number_literal) (boolean_literal) (null_literal) (subexpression)])] @import
  (#not-match? @path "^@"))
