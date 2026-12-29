; 정의 — {% macro 이름(…) %} 는 매크로. {% block 이름 %} 은 얼개에만 낸다(def.const — 부름의 과녁이 아니다)
((statement (keyword) @_k . (identifier) @name) @def.macro (#eq? @_k "macro"))
((statement (keyword) @_k . (identifier) @name) @def.const (#eq? @_k "block"))

; 가져오기 — include · extends "x". 뒤에 연산자가 붙은 글("a/" ~ name)은 경로가 아니다
((statement (keyword) @_k . (string) @path . [(statement_end) (identifier) (keyword)]) @import
  (#any-of? @_k "include" "extends"))
; {% import "x" as m %} — as 는 이 문법에서 keyword 가 아니라 identifier
((statement (keyword) @_k . (string) @path . (identifier) @_as . (identifier) @alias) @import
  (#eq? @_k "import") (#eq? @_as "as"))
; {% from "x" import a, b as c %} — 이름마다 한 일치(lang.json join 으로 한 가져오기에 모은다)
((statement (keyword) @_k . (string) @path (keyword) @_i) @import
  (#eq? @_k "from") (#eq? @_i "import"))
; 뒤가 as 인 이름(바꾸기 전 이름)은 이 파일에서 부를 수 없으니 잡지 않는다
((statement (keyword) @_k . (string) @path (keyword) @_i (identifier) @item . [(operator) (statement_end)]) @import
  (#eq? @_k "from") (#eq? @_i "import"))
((statement (keyword) @_k . (string) @path (keyword) @_i (identifier) @item . (identifier) @_w) @import
  (#eq? @_k "from") (#eq? @_i "import") (#any-of? @_w "with" "without"))
((statement (keyword) @_k . (string) @path (keyword) @_i (identifier) @item.name . (identifier) @_as . (identifier) @item) @import
  (#eq? @_k "from") (#eq? @_i "import") (#eq? @_as "as"))

; 부름 — 이름 바로 뒤가 ( 로 시작하는 연산자. {{ m.f(…) }} 는 m 이 받는 쪽
((expression (identifier) @name @call . (operator) @_o) (#match? @_o "^[(]"))
((expression (dotted_identifier) @name @call . (operator) @_o) (#match? @_o "^[(]"))
((statement (keyword) @_k (identifier) @name @call . (operator) @_o) (#match? @_o "^[(]") (#not-any-of? @_k "macro" "block"))
((statement (keyword) @_k (dotted_identifier) @name @call . (operator) @_o) (#match? @_o "^[(]") (#not-any-of? @_k "macro" "block"))
; 거르개 · 시험(x | default(…) · x is divisibleby(…))은 파이썬 것이지 매크로가 아니다 — 타입 받는 쪽으로 눌러 둔다
((expression (filter_operator) @recv.type . (identifier) @name @call))
((statement (filter_operator) @recv.type . (identifier) @name @call))
((expression (identifier) @recv.type . (identifier) @name @call) (#eq? @recv.type "is"))
((statement (keyword) @recv.type . (identifier) @name @call) (#eq? @recv.type "is"))
