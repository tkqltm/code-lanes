; 정의 — 규칙 과녁(all: · build:). 패턴 규칙(%.o) · 특수 과녁(.PHONY …) · 변수가 든 과녁($(X)/a)은 뺀다.
; 과녁 목록이 '\' 없이 줄을 넘으면 뺀다 — 문법이 define 안의 define 따위를 못 읽으면 뒤따르는 설명 글 · 레시피 · 이어쓰기 줄 · 대입 줄을
; 줄바꿈을 건너 한 과녁 목록으로 묶는다(openwrt/packages 가짜 209 개 모두 이 꼴)
((rule (targets (word) @name) @_t) @def.function
  (#not-match? @_t "(^|[^\\\\])\n")
  (#not-match? @name "[%*?]")
  (#not-match? @name "^[.][A-Z_]+$"))
; define 이름 … endef — 여러 줄 변수(call · eval 로 부르는 덩이). 몸 글은 문법이 읽지 않는다
(define_directive name: (word) @name) @def.macro
; 못 읽은 자리 뒤에서는 define 머리줄이 뒤 규칙의 과녁 목록에 뭉친다("endef define EVAL $(if …"). define 낱말 바로 뒤 낱말은 그 덩이 이름이다.
; 이름 바로 뒤에 변수가 붙은 것(define Package/$(1))은 이름이 앞 토막뿐이라 뺀다
([(targets [(word) @_d (concatenation (word) @_d .)] . (word) @name @def.macro)
  (list [(word) @_d (concatenation (word) @_d .)] . (word) @name @def.macro)] (#eq? @_d "define"))
([(targets [(word) @_d (concatenation (word) @_d .)] . (concatenation . (word) @name @def.macro) @_c)
  (list [(word) @_d (concatenation (word) @_d .)] . (concatenation . (word) @name @def.macro) @_c)] (#eq? @_d "define") (#match? @_c "^[^\\s$]+\\s"))
; 그 덩이의 마지막 과녁이 제 줄에 혼자 있고 앞 줄이 '\' 로 끝나지 않으면 그 줄은 진짜 규칙(이름:)이거나 대입(이름:=)이다.
; endef 로 닫히지 않은 define 뒤의 줄은 덩이 몸의 글이라 뺀다
((rule (targets [(word) @name @def.function (concatenation (word) @name @def.function .)] .) @_t) @_r
  (#match? @_t "[^\\\\]\n[A-Za-z0-9_][A-Za-z0-9_./-]*$")
  (#not-match? @_t "(^|\n)[ \t]*define[ \t][^\n]*\n([^e\n][^\n]*\n|\n)*[^\n]*$")
  (#match? @_r "\n[A-Za-z0-9_][A-Za-z0-9_./-]*[ \t]*::?[^:=]"))
((rule (targets [(word) @name @def.macro (concatenation (word) @name @def.macro .)] .) @_t) @_r
  (#match? @_t "[^\\\\]\n[A-Za-z0-9_][A-Za-z0-9_./-]*$")
  (#not-match? @_t "(^|\n)[ \t]*define[ \t][^\n]*\n([^e\n][^\n]*\n|\n)*[^\n]*$")
  (#match? @_r "\n[A-Za-z0-9_][A-Za-z0-9_./-]*[ \t]*:="))
; 변수 — NAME = · := · ?= · += · ::= · != (과녁별 변수 target: NAME = 도). make 의 변수는 펼쳐 쓰는 매크로라 macro 로 둔다.
; 빈칸 없는 X+= 는 문법이 이름을 'X+' · 연산자를 '=' 로 줘 뺀다 — 대입 글에서 첫 '=' 바로 앞이 '+' 이고 그 앞이 빈칸이 아닐 때만.
; c++ := g++ · X+ = y 처럼 + 로 끝나는 진짜 이름은 낸다(X?= · X!= 의 ? · ! 는 읽개가 떼어 X 로 남는다). endef · endif 따위가 이름이면
; 문법이 못 읽은 자리 뒤에 지시어를 이름으로 잘못 잡은 것이라 뺀다
((variable_assignment name: (word) @name) @def.macro
  (#not-match? @def.macro "^[^=]*[^\\s=][+]=")
  (#not-match? @name "^(endef|endif|else|define)$"))
(shell_assignment name: (word) @name) @def.macro
; VPATH 대입은 문법이 variable_assignment 가 아니라 따로 VPATH_assignment 로 준다(libopencm3 44 줄)
(VPATH_assignment name: "VPATH" @name) @def.macro

; 부름 — $(call NAME) 의 NAME. 문법이 쉼표로 인자를 나누지 않아 $(call NAME,x) 의 첫 인자는 "NAME,x" 한 덩이 — 쉼표 없는 것만
((function_call function: "call" (arguments . (text) @name)) @call (#match? @name "^[^,]+$"))
; 변수 쓰기 — $(NAME) · ${NAME} · $(NAME:a=b). $$(…) 는 셸 글이라 뺀다
((variable_reference (word) @name) @call (#match? @call "^[$][({]"))
((substitution_reference text: (word) @name) @call (#match? @call "^[$][({]"))
; 규칙 앞 조건(prerequisites) — 다른 과녁 이름
((rule normal: (prerequisites (word) @name @call)) (#not-match? @name "[%*?]"))
((rule order_only: (prerequisites (word) @name @call)) (#not-match? @name "[%*?]"))

; 가져오기 — include · -include · sinclude 의 파일 이름(낱말마다 한 줄). 변수 · 와일드카드가 든 이름은 뺀다
((include_directive filenames: (list (word) @path @import)) (#not-match? @path "[%*?]"))

; 곧바로 펼치는 자리(@eager) — make 는 이 자리를 읽을 때 변수를 펼치므로 그 줄보다 뒤에 include 로 들어오는 파일의 정의는 아직 없다.
; include_order 가 앞선 줄의 변수 쓰기를 뒤 include 의 정의에 확정으로 잇지 않는다. 나중에 펼치는 자리(= · ?= · 레시피 · define 몸)는 넣지 않는다.
; := · ::= · != 대입 · ifeq · ifneq · ifdef · ifndef 조건 · include 줄 · 맨 위 $(eval …) · $(shell …) · 규칙의 과녁 · 앞 조건
((variable_assignment operator: [":=" "::="]) @eager)
(shell_assignment) @eager
(ifeq_directive) @eager
(ifneq_directive) @eager
(ifdef_directive) @eager
(ifndef_directive) @eager
(include_directive) @eager
(makefile (function_call) @eager)
(makefile (shell_function) @eager)
(conditional consequence: (function_call) @eager)
(conditional consequence: (shell_function) @eager)
(rule (targets) @eager)
(rule normal: (prerequisites) @eager)
(rule order_only: (prerequisites) @eager)
; X += … 는 X 를 앞 줄에서 := 로 먼저 정했을 때만 곧바로 펼친다(읽개 코드가 글로 본다 — 탭으로 시작해 문법이 레시피로 읽는 줄도 센다).
; = · ?= · != 로 정했거나 처음이면 나중에 펼친다
(variable_assignment name: (word) @name operator: "+=") @eager
