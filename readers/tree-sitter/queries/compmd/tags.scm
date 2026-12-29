; 정의 — 컴포넌트 · 함수 정의 울타리(```compmd component=card · ```jsx component=chart · ```compmd function=f).
; 첫 낱말이 정의 언어(compmd · jsx · tsx · svelte · js · ts)일 때만 정의다(spec §7: 다른 언어 울타리는 component= 가 있어도 그냥 글).
; signature 가 붙은 울타리는 몸 없이 꼴만 적은 것(호스트 · 다른 파일이 몸을 준다)이라 몸통 없는 선언(proto)으로 둔다
((fenced_code_block
   (info_string (language) @_l (param key: (param_key name: (param_name) @_k) value: (bare_value) @name)) @_i) @def.class
  (#any-of? @_l "compmd" "jsx" "tsx" "svelte" "js" "ts")
  (#eq? @_k "component")
  (#not-match? @_i "\\ssignature(\\s|\\{|$)"))
((fenced_code_block
   (info_string (language) @_l (param key: (param_key name: (param_name) @_k) value: (bare_value) @name)) @_i) @def.proto
  (#any-of? @_l "compmd" "jsx" "tsx" "svelte" "js" "ts")
  (#any-of? @_k "component" "function")
  (#match? @_i "\\ssignature(\\s|\\{|$)"))
((fenced_code_block
   (info_string (language) @_l (param key: (param_key name: (param_name) @_k) value: (bare_value) @name)) @_i) @def.function
  (#eq? @_l "compmd")
  (#eq? @_k "function")
  (#not-match? @_i "\\ssignature(\\s|\\{|$)"))

; 정의 — 제목(# 꼴 · 밑줄 꼴). markdown 과 같다. 이름은 제목 글(빈칸은 빠진다)
(atx_heading heading_content: (inline) @name) @def.module
(setext_heading heading_content: (paragraph (inline) @name)) @def.module

; 부름 — 컴포넌트 쓰기 ::: card { … } · :: chart[…] { … }. 같은 파일의 정의로만 잇는다(가져오기는 앞머리 YAML 이라 못 읽는다).
; ::: /card(닫는 줄) · :: #footer(슬롯)는 부름이 아니다
(container_opener name: (component_name) @name) @call
(component_leaf name: (component_name) @name) @call

; 가리킴 — 컴포넌트 줄의 파일 값(spec §7.3 file · url 값, 쓴 파일 폴더 기준). 값이 file 인지는 정의의 signature 에 적혀
; 질의로 못 보므로 둘만 잡는다: 흔한 이름 src · href · url · file 의 확장자 있는 상대 경로({src=installs.csv} · {href=harbour.comp.md}),
; 그 밖의 이름은 ./ · ../ 로 시작하는 경로만({before=./images/a.svg}). {title=logo.png} 같은 다른 값은 잡지 않는다.
; 주소(http: · //) · #조각 · / 로 시작 · {{ }} 끼움 · ( ) 식 값은 뺀다. 저장소에 없는 파일은 줄이 없다
([(component_leaf (param_list (param key: (param_key name: (param_name) @_k) value: [(bare_value) (string)] @path)))
  (container_opener (param_list (param key: (param_key name: (param_name) @_k) value: [(bare_value) (string)] @path)))] @import
  (#any-of? @_k "src" "href" "url" "file")
  (#match? @path "^[\"']?[^\"'{}()\\s]+\\.[A-Za-z0-9]+[\"']?$")
  (#not-match? @path "^[\"']?(#|/|[A-Za-z][A-Za-z0-9+.-]*:)"))
([(component_leaf (param_list (param key: (param_key name: (param_name) @_k) value: [(bare_value) (string)] @path)))
  (container_opener (param_list (param key: (param_key name: (param_name) @_k) value: [(bare_value) (string)] @path)))] @import
  (#not-any-of? @_k "src" "href" "url" "file")
  (#match? @path "^[\"']?\\.\\.?/[^\"'{}()\\s]+[\"']?$"))

; 가리킴 — 참조 링크 정의 [이름]: 경로 의 상대 경로. markdown 과 같다
((link_reference_definition (link_destination) @path) @import
  (#not-match? @path "^<?(#|//|[A-Za-z][A-Za-z0-9+.-]*:)"))
