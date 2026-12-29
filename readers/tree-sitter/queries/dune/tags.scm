; 정의 — library 의 (name x) · (public_name a.b), executable · test 의 (name x) · executables · tests 의 (names a b)
(stanza
  (stanza_name) @_k
  (stanza_field name: (field_name) @_f (module_name) @name)
  (#eq? @_k "library")
  (#eq? @_f "name")) @def.class
(stanza
  (stanza_name) @_k
  (stanza_field name: (field_name) @_f (public_name) @name)
  (#eq? @_k "library")
  (#eq? @_f "public_name")
  (#not-eq? @name "-")) @def.class
(stanza
  (stanza_name) @_k
  (stanza_field name: (field_name) @_f (module_name) @name)
  (#any-of? @_k "executable" "executables" "test" "tests")
  (#any-of? @_f "name" "names")) @def.function
; dune-project 의 (package (name x))
(stanza
  (stanza_name) @_k
  (stanza_field name: (field_name) @_f (package_name) @name)
  (#eq? @_k "package")
  (#eq? @_f "name")) @def.const

; 가져오기 — (libraries a (re_export b)) 의 라이브러리 이름을 그 이름(또는 public_name)을 정의한 dune 파일로
(stanza_field
  name: (field_name) @_f
  (library_name) @module @import
  (#any-of? @_f "libraries" "re_export"))

; 끼워 넣기 — (include dune.inc) 는 그 파일 글을 이 자리에 넣는다
(stanza
  (stanza_name) @_k
  (file_name) @path
  (#eq? @_k "include")) @import

; 전처리기 — (preprocess (pps ppx_a ppx_b -flag)) 의 ppx 라이브러리 이름(-로 시작하는 깃발 · %{…} 는 빼고)
(stanza_field
  name: (field_name) @_f
  (sexp . (sexp) @_p (sexp) @module @import)
  (#any-of? @_f "preprocess" "lint")
  (#any-of? @_p "pps" "staged_pps")
  (#not-match? @module "^[-%(\".]|/"))
