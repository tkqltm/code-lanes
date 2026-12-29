; GYP(.gyp · .gypi) — 파이썬 꼴 사전 글. 열쇠 이름은 따옴표째 견준다('x' · "x" 둘 다)

; 정의 — targets 목록 안 사전 하나가 과녁, 이름은 그 사전의 target_name 값. 변수가 든 이름(<(x) · >(x) · $(x))은 뺀다
((entry key: (string) @_k
   value: (list (dictionary (entry key: (string) @_n
     value: (string . (string_literal (string_delimiter) . (string_content) @name . (string_delimiter)) .))) @def.function))
  (#match? @_k "^['\"]targets['\"]$")
  (#match? @_n "^['\"]target_name['\"]$")
  (#not-match? @name "[<>$]"))

; 정의 — variables 사전의 열쇠(끝의 % 는 '없을 때만 넣는 기본값' 표시). 안에 겹쳐 쓴 variables 열쇠는 뺀다
((entry key: (string) @_k
   value: (dictionary (entry key: (string . (string_literal (string_delimiter) . (string_content) @name . (string_delimiter)) .)) @def.const))
  (#match? @_k "^['\"]variables['\"]$")
  (#not-match? @name "^variables$")
  (#not-match? @name "[<>$]"))

; 가리킴 — includes(글을 그대로 끼워 넣는 .gypi) · sources(소스 파일). 쓴 파일 폴더 기준 상대 경로. 변수 · 명령이 든 글은 뺀다
((entry key: (string) @_k
   value: (list (string . (string_literal (string_delimiter) . (string_content) @path . (string_delimiter)) .) @import))
  (#match? @_k "^['\"](includes|sources)['\"]$")
  (#not-match? @path "[<>$]"))

; 부름 — dependencies 의 이름만 쓴 과녁('lib' = 같은 파일 · 끼워 넣은 .gypi 의 target_name). 'x.gyp:lib' 꼴은 경로와 과녁 이름을 나눌 수 없어 뺀다
((entry key: (string) @_k
   value: (list (string . (string_literal (string_delimiter) . (string_content) @name . (string_delimiter)) .) @call))
  (#match? @_k "^['\"](dependencies|export_dependent_settings)['\"]$")
  (#match? @name "^[A-Za-z0-9_.+-]+$"))
