; 정의 — [attr]이름 … 은 여러 속성을 묶은 매크로 속성
(macro_definition name: (attribute_name) @name) @def.macro

; 가리킴 — 속성 줄의 속성 이름(같은 이름 [attr] 정의가 있을 때만 줄이 난다). -x · !x · x=값 꼴도 이름만
(attribute_rule (attribute name: (attribute_name) @name @call))
; 매크로 정의 안에서 다른 매크로를 쓰는 것
(macro_definition (attribute name: (attribute_name) @name @call))

; 가리킴 — 와일드카드 없는 경로 패턴은 그 파일 폴더 기준의 파일 하나. 점으로 시작하는 파일 · 폴더(/ 로 끝남)는 뺀다
((attribute_rule pattern: (pattern) @path) @import
  (#not-match? @path "[*?\\[\"\\\\]")
  (#not-match? @path "/$")
  (#not-match? @path "(^|/)[.][^/]*$"))
