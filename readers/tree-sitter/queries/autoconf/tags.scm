; 다른 매크로의 인자 안에서 들여 쓴 부름은 문법이 macro_name 마디에 앞 공백 · 줄바꿈까지 넣어 준다. 그래서 이름은 앞 공백을 허용해 맞춘다.
; 가져오기 · 가리킴은 줄 번호를 부름 마디 시작에서 가져가므로, 줄바꿈이 이름에 든 꼴(쉼표 뒤 줄바꿈 + 들여 쓰기)은 한 줄 앞을 가리키게 되어 공백 · 탭만 허용한다
; 정의 — m4 매크로: AC_DEFUN([이름], …) · AC_DEFUN_ONCE · m4_define · m4_defun · m4_defun_once · m4_define_default.
; 첫 인자가 [이름] 또는 이름 하나뿐일 때만(쉼표 · 닫는 괄호 앞까지). [HAVE_]$1 · [HAVE_]m4_toupper(…) 처럼 이어 붙여 만든 이름은 뺀다
((macro_call
   name: (macro_name) @_m
   arguments: (argument_list . [(m4_quoted (code) @name) (code) @name]) @_a) @def.macro
  (#match? @_m "^[[:space:]]*(AC_DEFUN|AC_DEFUN_ONCE|m4_define|m4_defun|m4_defun_once|m4_define_default)$")
  (#match? @_a "^(\\[[A-Za-z_][A-Za-z0-9_]*\\]|[A-Za-z_][A-Za-z0-9_]*)[ \t]*(,|$)"))
; 정의 — 이름 붙은 값: AC_DEFINE · AC_DEFINE_UNQUOTED(config.h 의 C 매크로 이름) · AC_SUBST · AC_ARG_VAR(출력 변수 @X@) · AM_CONDITIONAL(Makefile.am 의 if 조건)
((macro_call
   name: (macro_name) @_m
   arguments: (argument_list . [(m4_quoted (code) @name) (code) @name]) @_a) @def.const
  (#match? @_m "^[[:space:]]*(AC_DEFINE|AC_DEFINE_UNQUOTED|AC_SUBST|AC_ARG_VAR|AM_CONDITIONAL)$")
  (#match? @_a "^(\\[[A-Za-z_][A-Za-z0-9_]*\\]|[A-Za-z_][A-Za-z0-9_]*)[ \t]*(,|$)"))

; 가져오기 — m4_include · m4_sinclude · include · sinclude 의 파일(인자가 경로 하나일 때만). $ 변수가 든 경로는 뺀다
((macro_call
   name: (macro_name) @_m
   arguments: (argument_list . [(m4_quoted . (code) @path .) (code) @path] .)) @import
  (#match? @_m "^[ \t]*(m4_include|m4_sinclude|include|sinclude)$")
  (#match? @path "^[A-Za-z0-9_.~+/-]+$"))
; 가리킴 — AC_CONFIG_SRCDIR([소스 파일]) · AC_CONFIG_SUBDIRS([폴더 하나]) → 그 폴더의 configure.ac · configure.in
((macro_call
   name: (macro_name) @_m
   arguments: (argument_list . [(m4_quoted . (code) @path .) (code) @path] .)) @import
  (#match? @_m "^[ \t]*(AC_CONFIG_SRCDIR|AC_CONFIG_SUBDIRS)$")
  (#match? @path "^[A-Za-z0-9_.~+/-]+$"))
