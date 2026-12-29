; 정의 — 빌드 단계(FROM … AS 이름)
(from_instruction as: (image_alias) @name) @def.module
; 같은 이름 줄을 찾기(find)에 나오는 정의로도 — 단계 이름은 COPY --from=… · FROM <단계> · --target 이 가리키는 이름이다.
; 정의 범위를 이름 노드 하나로 잡은 별도 패턴이라 위 module 줄은 그대로이고, 갈래는 method 라 다른 줄의 부름 후보가 되지 않는다(클래스 · 함수로 적으면 같은 이름 부름이 후보 둘로 갈린다)
(from_instruction as: (image_alias) @name @def.method)

; 가져오기 — COPY · ADD 가 빌드 맥락에서 집어 오는 파일. 뒤에 경로가 하나 더 있는 것만 잡는다(맨 끝은 이미지 안 목적지).
; --from=… 이 붙은 줄은 다른 단계 · 다른 이미지의 파일이라 통째로 뺀다. $변수 · 주소(://) 도 뺀다.
; 마지막 술어: 이어쓰기(\) 없이 줄이 넘어간 명령은 뺀다 — 줄 끝에 빈칸이 있으면 문법이 다음 명령의 낱말까지 경로로 읽는다.
((copy_instruction (path) @path (path)) @import
  (#not-match? @import "[ \t\n]--from=")
  (#not-match? @path "[$]|://")
  (#not-match? @import "(^|\n)[ \t]*[^#\\\\\n \t]([^\n]*[^\\\\\n \t])?[ \t]*\n"))
((add_instruction (path) @path (path)) @import
  (#not-match? @path "[$]|://")
  (#not-match? @import "(^|\n)[ \t]*[^#\\\\\n \t]([^\n]*[^\\\\\n \t])?[ \t]*\n"))
