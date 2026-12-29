; 정의 — 파일 맨 위 "name"(꾸러미 이름)과 module.name(HarmonyOS 모듈 이름). 다른 열쇠는 정의로 내지 않는다.
((file (object (member name: (_) @_k value: (string) @name) @def.module))
  (#match? @_k "^[\"']?name[\"']?$"))
((file (object (member name: (_) @_k value: (object (member name: (_) @_n value: (string) @name) @def.module))))
  (#match? @_k "^[\"']?module[\"']?$")
  (#match? @_n "^[\"']?name[\"']?$"))

; 가리킴 — 저장소 안 파일 · 폴더를 가리키는 값: ./ · ../ 로 시작하거나 file: 이 붙은 상대 경로(file:// 주소는 아니다)
((member value: (string) @path) @import
  (#match? @path "^[\"'](file:)?[.][.]?/|^[\"']file:[^/]"))
((array (string) @path @import)
  (#match? @path "^[\"'](file:)?[.][.]?/|^[\"']file:[^/]"))
