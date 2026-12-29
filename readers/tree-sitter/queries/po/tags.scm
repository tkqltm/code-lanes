; 정의 — 번역 항목마다 msgid 글(한 줄 msgid 만). 머리(빈 msgid) · 여러 줄 msgid · #~ 지운 항목은 잡지 않는다
(message (msgid . (string) @name .)) @def.const

; 가리킴 — #: 원본 자리 줄이 줄 번호 없는 경로 하나일 때(xgettext --add-location=file 꼴)만 그 파일로.
; 쓴 파일 폴더, 없으면 저장소 뿌리에서 찾는다. 기본 꼴(경로:줄 · 한 줄에 여럿)은 질의로 나누지 못해 잡지 않는다
((reference (text) @path) @import
  (#match? @path "^\\s*[^ \t:]+\\s*$")
  (#not-match? @path "/\\s*$"))
