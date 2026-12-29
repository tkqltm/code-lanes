; 정의 — 메시지(BO_)와 그 안 신호(SG_), 노드(BU_), 값 표(VAL_TABLE_), 환경 변수(EV_), 신호 타입(SGTYPE_), 속성 정의(BA_DEF_).
; 문법의 이름(dbc_identifier)은 32 글자에서 끊긴다 — 꼭 32 글자인 이름은 더 긴 이름의 앞토막일 수 있어 뺀다
; 숫자로 시작하는 이름(2017_5 · 5_SEC_…)은 문법이 숫자 뒤 토막만 이름으로 읽는다 — 키워드 · 번호 바로 뒤에 이름 글자가 온 것만
((message (message_name) @name) @def.class
  (#not-match? @name "^[A-Za-z0-9_]{32}$")
  (#match? @def.class "^BO_[ \t]+[0-9]+[ \t]+[A-Za-z_]"))
; 신호는 주인 메시지가 위 거르기를 지난 것만 — 빼면 주인 칸이 빈 신호가 나온다
((message (message_name) @_m (signal (signal_name) @name) @def.const @listed) @_msg
  (#not-match? @_m "^[A-Za-z0-9_]{32}$")
  (#match? @_msg "^BO_[ \t]+[0-9]+[ \t]+[A-Za-z_]")
  (#not-match? @name "^[A-Za-z0-9_]{32}$")
  (#match? @def.const "^SG_[ \t]+[A-Za-z_]"))
((nodes (node_name) @name @def.module)
  (#not-match? @name "^[A-Za-z0-9_]{32}$"))
((value_table (value_table_name) @name) @def.type
  (#not-match? @name "^[A-Za-z0-9_]{32}$"))
((environment_variable (env_var_name) @name) @def.const
  (#not-match? @name "^[A-Za-z0-9_]{32}$"))
((signal_type (signal_type_name) @name) @def.type
  (#not-match? @name "^[A-Za-z0-9_]{32}$"))
; 속성 이름은 따옴표 안 전체가 식별자일 때만 — "NWM-WakeupAllowed" 는 문법이 뒤토막만 읽는다
((attribute_definition (attribute_name (dbc_identifier) @name) @_an) @def.const
  (#match? @_an "^\"[A-Za-z_][A-Za-z0-9_]*\"$")
  (#not-match? @name "^[A-Za-z0-9_]{32}$"))

; 가리킴 — opendbc 생성기(generator.py)의 CM_ "IMPORT 파일.dbc"; — 쓴 파일 폴더의 그 파일을 앞에 붙여 새 DBC 를 만든다
((comment (char_string) @path) @import
  (#match? @import "^CM_[ \t]+\"IMPORT ")
  (#match? @path "^\"IMPORT [^ \"/]+[.]dbc\"$"))
; 머리(VERSION · NS_ · BS_ · BU_)가 없는 조각 파일은 문법이 통째로 못 읽어(ERROR) 그 안 낱말에서 찾는다 —
; CM_ 바로 뒤 글만(CM_ BO_ 1 "IMPORT …" 는 아니다). @_cm 을 달지 않으면 tree-sitter 가 첫 짝만 낸다
((ERROR "CM_" @_cm . (char_string) @path @import)
  (#match? @path "^\"IMPORT [^ \"/]+[.]dbc\"$"))
