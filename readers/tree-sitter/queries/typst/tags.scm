; 정의 — 파일 맨 위의 #let 만(모듈이 내보내는 이름). 함수 · 코드 블록 · 내용 블록 안 let 은 그 안에서만 보이는 이름이라 뺀다
(source_file (code (let_binding name: (identifier) @name) @def.function))
; let f = (x) => … 도 부를 수 있는 함수다(같은 자리 const 패턴과 겹치면 function 이 남는다)
(source_file (code (let_binding pattern: (identifier) @name value: (closure)) @def.function))
(source_file (code (let_binding pattern: (identifier) @name) @def.const @listed))
; let (a, b) = … — 풀어 묶은 이름
(source_file (code (let_binding pattern: (array (identifier) @name)) @def.const @listed))

; 부름 — f(x) · f[내용] · m.f(x)
(call function: (identifier) @name) @call
; 받는 쪽은 이름 하나만(m.f). 모듈에는 메서드가 없으니 a.b.f · x.at(0).f 는 하위 모듈 · 값의 것이라 m 파일에서 찾으면 틀린다
((call function: (field_access object: (identifier) @recv field: (identifier) @name)) @call (#not-eq? @name "with"))
; f.with(…) · m.f.with(…) 는 f 를 쓰는 것이다(인자를 미리 채운 함수 — with 는 함수의 내장 메서드) — #show: tmpl.with(title: …)
((call function: (field_access object: (identifier) @name field: (identifier) @_w)) @call (#eq? @_w "with"))
((call function: (field_access object: (field_access object: (identifier) @recv field: (identifier) @name) field: (identifier) @_w)) @call (#eq? @_w "with"))
; #show: tmpl — 뒤 내용 전체를 tmpl 에 넘겨 부른다
(show_rule transform: (identifier) @name) @call

; 가져오기 — 글 경로만(꾸러미 "@preview/x:1.0" 은 저장소 밖). 가져온 이름 · * 는 그 모듈의 이름이 되어 다시 내보내진다(@export)
; #import "a.typ" — 파일 이름(a)이 모듈 이름이 된다(path_alias). ": *" 는 아래 패턴 몫
((module_import source: (string) @path .) @import (#not-match? @import "\\*$"))
(module_import source: (string) @path alias: (identifier) @alias) @import
(module_import source: (string) @path ":" (identifier) @item) @import @export
(module_import source: (string) @path ":" (import_path) @item) @import @export
(module_import source: (string) @path ":" (renamed_import_item path: (_) @item.name alias: (identifier) @item)) @import @export
(module_import source: (string) @path "*" @item) @import @export
; #import themes.simple: * — 이름에서 가져오기. 그 이름 길과 꼬리가 같은 파일(themes/simple.typ)이 저장소에 하나뿐이면 그 파일의 이름을 연다
(module_import source: (field_access) @module "*" @item) @import @export
; #include "a.typ" — 그 파일의 내용을 끼운다(이름은 묶지 않는다). 경로 글을 @alias 로도 달아 파일 이름(a)이 모듈 이름으로 묶이지 않게 한다(path_alias 는 별칭 없는 가져오기만 묶는다)
(module_include source: (string) @path @alias) @import

; 파일 가리킴 — 그림 · 자료 · 참고 문헌 · wasm 꾸러미를 글 경로로 읽는 내장 함수의 첫 인자
; 경로 글을 @alias 로도 단다(include 와 같은 까닭 — image("image.png") 뒤 image(…) 가 그 그림 파일로 가지 않게)
((call function: (identifier) @_f arguments: (arguments . (string) @path @alias)) @import
  (#any-of? @_f "image" "read" "json" "yaml" "toml" "csv" "xml" "cbor" "bibliography" "plugin"))
