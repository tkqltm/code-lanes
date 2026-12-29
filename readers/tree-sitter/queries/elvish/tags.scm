; 정의 — fn 이름 {|…| … }
(function_definition name: [(identifier) (bareword) (string)] @name) @def.function
; var 이름~ = … 는 그 이름으로 부를 수 있는 함수를 만든다(이름 끝 ~ 는 lang.json seps 가 뗀다)
((variable_declaration (lhs . (identifier) @name .)) @def.function
  (#match? @name "~$"))

; 부름 — 명령 머리 이름. 모듈 이름:함수(str:join · util:f)는 받는 쪽이 모듈 이름(seps ":").
; 변수($f) · 경로(./x) · 글은 잡지 않는다. 함수가 아닌 특수 꼴(and · or · coalesce · pragma)은 뺀다
((command head: (identifier) @name) @call
  (#not-any-of? @name "and" "or" "coalesce" "pragma"))

; 가져오기 — use ./x · use ../x(쓴 파일 폴더) · use a/b/c(라이브러리 폴더: 경로 꼬리로만 짐작) [별칭]
; 줄은 경로 노드에서 — 이 문법은 주석 줄 바로 뒤 문장의 첫 낱말(use · 명령 머리)이 주석 줄에서 시작한다고 낸다.
; 내장 · 함께 오는 모듈(str · re · path …)은 저장소 파일이 아니니 뺀다
((import . [(bareword) (string)] @path @import .)
  (#not-any-of? @path "builtin" "doc" "epm" "file" "flag" "math" "md" "os" "path" "platform" "re" "readline-binding" "runtime" "store" "str" "unix" "daemon" "edit" "e"))
((import . [(bareword) (string)] @path @import . [(bareword) (string)] @alias .)
  (#not-any-of? @path "builtin" "doc" "epm" "file" "flag" "math" "md" "os" "path" "platform" "re" "readline-binding" "runtime" "store" "str" "unix" "daemon" "edit" "e"))
