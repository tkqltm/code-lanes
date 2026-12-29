; 정의 — 매크로 이름을 정하는 자리: global · 그냥 { P=값 } 의 왼쪽 이름과 pattern { P, R } 머리의 이름.
; 따옴표로 쓴 이름 · 매크로가 든 이름은 뺀다(이름 글자가 아니다)
((definition variable: (identifier) @name) @def.const
  (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$"))
((pattern_variables (identifier) @name @def.const)
  (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$"))

; 가리킴 — file "x.template" { … } 의 틀 파일.
; 1) 매크로가 없는 경로: 쓴 파일 폴더에서(msi -I 의 첫 자리), 없으면 경로 꼬리가 같은 파일 하나(짐작)
((db_template file: (string) @path) @import
  (#not-match? @path "[$]"))
; 2) $(TOP)/db/x.db — 이 저장소가 빌드해 db/ 에 까는 파일. 원본은 어느 *App/Db 에 같은 이름으로 있다 → 이름으로만 찾는다(짐작)
((db_template file: (string) @path) @import
  (#match? @path "^\"?[$][({]TOP[)}]/db/[^$/]+\"?$"))
; 3) "$(X)/어느/폴더/x.db" — 매크로 뒤 경로 꼬리가 같은 파일(짐작). $(X)/db/ 는 그 모듈이 빌드해 까는 곳이라 원본 자리를 모른다 — 잇지 않는다
((db_template file: (string (quoted_string . (macro_expansion) . (quoted_string_text_fragment) @path .))) @import
  (#match? @path "^/[^$]+$")
  (#not-match? @path "^/db/"))
