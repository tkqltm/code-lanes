; 정의는 없다 — 적힌 꾸러미 이름(torch · numpy …)은 밖에서 받아 오는 것이지 이 저장소가 정의한 것이 아니다(go.mod 의 require 와 같다).
; 가리킴 — -r · --requirement · -c · --constraint 뒤의 파일. pip 는 이 경로를 쓴 파일 폴더 기준으로 잇는다(req_file.py 의 os.path.join(dirname(filename), …)).
; 주소(https:// · file:) · 환경 변수(${X}) · 절대 경로(/…)는 뺀다. -e · 맨 경로 줄(./pkg)은 pip 가 실행한 폴더 기준이라 잡지 않는다
((global_opt (option) @_o [(path) (quoted_string)] @path) @import
  (#match? @_o "^(-r|-c|--requirement|--constraint)$")
  (#not-match? @path "[:$]|^[\"']?/"))
