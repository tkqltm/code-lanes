; 정의 — epicsEnvSet NAME VALUE · epicsEnvSet("NAME", "VALUE") 의 이름(셸 변수 · 매크로)
((command
   name: (command_name) @_c
   .
   (argument) @name) @def.const
  (#eq? @_c "epicsEnvSet")
  (#match? @name "^[\"']?[A-Za-z_][A-Za-z0-9_.-]*[\"']?$"))

; 가리킴 — < 파일(다른 명령 파일을 읽어 돌림). 매크로가 없는 경로만 쓴 파일 폴더 기준으로
((source . (path) @path) @import
  (#not-match? @import "\\$"))

; 가리킴 — < $(X)/a/b.cmd: 매크로 뒤 경로 꼬리로만 찾는다(prefix_map 이 / 를 뿌리 밖으로 보내 import-suffix, 짐작)
((source (path) @path) @import
  (#match? @import "^<[ \t]*[$][({][A-Za-z0-9_]+[)}]/[^$]+$")
  (#match? @path "^/"))

; 가리킴 — 파일을 읽는 명령의 첫 인자(매크로 없는 글만)
((command
   name: (command_name) @_c
   .
   (argument) @path) @import
  (#any-of? @_c "dbLoadRecords" "dbLoadTemplate" "dbLoadDatabase" "iocshLoad" "runScript" "iocsh" "create_monitor_set" "create_triggered_set" "create_periodic_set" "create_manual_set")
  (#not-match? @path "\\$"))
