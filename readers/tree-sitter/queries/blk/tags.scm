; 정의 — 맨 위 블록(module) · 맨 위 값(const)과 맨 위 블록 바로 아래의 블록(module). 이름은 블록 · 값 이름(따옴표 이름은 따옴표를 뗀다).
; @ 로 시작하는 이름(@override: · @delete: · @clone-last: · @delete-all 따위)은 합치기 지시라 정의가 아니다 — 그 블록 안 블록도 뺀다
((root_block (block name: [(identifier) (string)] @name) @def.module)
  (#not-match? @name "^[\"']?@"))
((root_block (parameter name: [(identifier) (string)] @name) @def.const)
  (#not-match? @name "^[\"']?@"))
((root_block (block name: [(identifier) (string)] @_p (block name: [(identifier) (string)] @name) @def.module))
  (#not-match? @_p "^[\"']?@")
  (#not-match? @name "^[\"']?@"))

; 가리킴 — include 파일(따옴표 있든 없든). 쓴 파일 폴더 기준, 저장소에 없으면 줄 없음.
; #/ (뿌리) · %이름/ (붙인 폴더) 로 시작하는 경로는 이 저장소 안 자리를 모르니 잇지 않는다
((include file: [(string) (value)] @path) @import
  (#not-match? @path "^[\"']?[#%]"))

; 가리킴 — 맨 위 import:t="x.blk"(틀 파일 가져오기, 어느 .blk 파일이든). 맨 위 값만, .blk 로 끝나는 글만.
; 블록 안 import 값 · %이름/ · #/ 경로는 잇지 않는다
((root_block (parameter name: (identifier) @_k value: (string) @path) @import)
  (#eq? @_k "import")
  (#match? @path "[.]blk[\"']?$")
  (#not-match? @path "^[\"']?[#%]"))
