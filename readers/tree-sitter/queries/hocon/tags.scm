; 정의 — 키(field). 값의 처음이나 끝이 { … } 이면 얼개(module: `a { }` · `b = ${a} { }`), 아니면 값(const).
; 점 키 a.b.c 는 a.b 안의 c. 빈칸이 든 키("q k" · 따옴표 없는 a b)는 읽개가 빈칸을 떼어 이름이 바뀌고,
; 따옴표 안에 점이 든 키("a.b.c" 는 키 하나)는 읽개가 점에서 나누므로 뺀다
((field key: (path) @name value: (value . (object))) @def.module
  (#not-match? @name "\\s|\"[^\"]*[.][^\"]*\""))
((field key: (path) @name value: (value . [(array) (string) (multiline_string) (number) (true) (false) (null) (substitution) (unquoted_string)] (object) .)) @def.module
  (#not-match? @name "\\s|\"[^\"]*[.][^\"]*\""))
((field key: (path) @name value: (value . [(array) (string) (multiline_string) (number) (true) (false) (null) (substitution) (unquoted_string)] .)) @def.const
  (#not-match? @name "\\s|\"[^\"]*[.][^\"]*\""))
((field key: (path) @name value: (value . [(array) (string) (multiline_string) (number) (true) (false) (null) (substitution) (unquoted_string)] [(array) (string) (multiline_string) (number) (true) (false) (null) (substitution) (unquoted_string)] .)) @def.const
  (#not-match? @name "\\s|\"[^\"]*[.][^\"]*\""))

; 가리킴 — include "x" · include required("x"): 쓴 파일 폴더 기준(확장자가 없으면 .conf · .json · .properties 를 붙여 본다)
; file() · classpath() · url() 은 잡지 않는다. 주소(x:) · / 로 시작하는 경로도 뺀다
((include !kind resource: (string) @path) @import
  (#not-match? @path "^\"([A-Za-z][A-Za-z0-9+.-]+:|/)"))
