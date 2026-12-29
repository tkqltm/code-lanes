; 정의 — 절 제목(밑줄 · 윗줄 꼴). 이름은 제목 글(빈칸은 빠진다). ` ( [ " ' { 가 남는 제목은 엔진이 이름으로 받지 않아 빠진다.
; 이 문법의 section 은 제목 줄만 담고 몸을 담지 않아 담는 곳이 없다
(section (title) @name) @def.module

; 가리킴 — include · literalinclude · image · figure 의 파일 경로(쓴 파일 폴더 기준, / 로 시작하면 저장소 뿌리).
; 주소(http: · //) · <isonum.txt> 같은 docutils 표준 넣기 파일은 뺀다. |이름| image:: 꼴(바꿔 넣기 정의 안)도 같다
((directive name: (type) @_t body: (body . (arguments) @path)) @import
  (#any-of? @_t "include" "literalinclude" "image" "figure")
  (#not-match? @path "^(<|#|//|[A-Za-z][A-Za-z0-9+.-]*:)"))
; csv-table · raw 의 :file: 경로
((directive name: (type) @_t body: (body (options (field (field_name) @_f (field_body) @path)))) @import
  (#any-of? @_t "csv-table" "raw")
  (#match? @_f "^:?file:?$")
  (#not-match? @path "^(<|#|//|[A-Za-z][A-Za-z0-9+.-]*:)"))
; 바깥 링크 대상 .. _이름: 경로 의 상대 경로. 주소 · mailto: · // · #조각 · 다른 대상 이름(끝이 _)은 뺀다
((target link: (link) @path) @import
  (#not-match? @path "^(#|//|[A-Za-z][A-Za-z0-9+.-]*:)")
  (#not-match? @path "_$"))
