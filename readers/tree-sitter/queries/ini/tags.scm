; 정의 — [절] 과 그 안의 키. 문법이 들여 쓴 이어지는 줄을 키로 읽는 일이 있어, 키 이름일 수 없는 꼴
; (-v · .git, · numpy>=1.0 같은 선택지 · 목록 · 판 조건)은 뺀다
(section (section_name (text) @name)) @def.module
((setting (setting_name) @name) @def.const
  (#match? @name "^[^-\"'][^\"']*$")
  (#not-match? @name ",$")
  (#match? @def.const "^[^=\r\n]*=")
  (#not-match? @def.const "^[^=]*[<>~!=]="))

; 가리킴 — 값 전체가 상대 파일 경로 꼴(흔한 확장자)이면 그 파일로. 저장소에 없으면 줄이 없다
((setting (setting_value) @path) @import
  (#match? @path "^[ \t]*([.][.]?/)*([A-Za-z0-9_.-]+/)*[A-Za-z0-9_][A-Za-z0-9_.-]*[.](ini|cfg|conf|toml|txt|md|rst|py|json|yaml|yml|sh|xml|in)[ \t\r\n]*$"))
