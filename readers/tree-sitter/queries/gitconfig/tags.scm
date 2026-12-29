; 정의 — [절] 과 그 안의 키(키의 담는 곳은 그 절). [절 "아래절"] 은 아래절 이름이 정의다(delta 의 [delta "my-theme"] · [remote "origin"]).
; [includeIf "조건"] 의 조건은 이름이 아니라 빼고, 절 밖 키(문법상 틀린 꼴)도 뺀다
(section (section_header name: (section_name (name_text) @name) !subsection)) @def.module
((section (section_header name: (section_name) @_s subsection: (subsection (subsection_text) @name))) @def.module
  (#not-match? @_s "^[Ii][Nn][Cc][Ll][Uu][Dd][Ee][Ii][Ff]$"))

; [alias] 의 키는 git 명령(git s → status -s)이라 함수, 나머지 키는 값
((section (section_header name: (section_name) @_s) (variable name: (variable_name (name_text) @name)) @def.function)
  (#match? @_s "^[Aa][Ll][Ii][Aa][Ss]$"))
((section (section_header name: (section_name) @_s) (variable name: (variable_name (name_text) @name)) @def.const)
  (#not-match? @_s "^[Aa][Ll][Ii][Aa][Ss]$"))

; 가리킴 — [include] · [includeIf "…"] 의 path = 파일. git 은 상대 경로를 그 설정 파일 폴더 기준으로 읽는다.
; ~ · / · %( 로 시작하는 것(집 폴더 · 절대 경로 · 설치 앞머리)은 저장소 밖이라 뺀다. 없는 파일이면 줄이 없다.
; 점으로 시작하는 파일(.gitconfig.local)은 가져오기 줄의 이름이 비게 되어 뺀다(gitignore 와 같은 관례)
((section (section_header name: (section_name) @_s)
   (variable name: (variable_name) @_k value: (value) @path) @import)
  (#match? @_s "^[Ii][Nn][Cc][Ll][Uu][Dd][Ee]([Ii][Ff])?$")
  (#match? @_k "^[Pp][Aa][Tt][Hh]$")
  (#not-match? @path "^[\"]?[ \t]*([~/]|%[(])")
  (#not-match? @path "(^[\"]?[ \t]*|/)[.][^/.][^/]*[\" \t]*$"))
