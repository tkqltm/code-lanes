; 어셈블리(tree-sitter-asm 0.24 — 여러 방언을 느슨하게 읽는 문법: GNU as · NASM · RGBDS(Game Boy) …).
; 문법은 명령을 (instruction kind: (word) 인자…) 로만 준다 — 지시어 · 매크로 이름도 모두 kind 낱말이라 글로 가른다.
; '.' 으로 시작하는 이름(RGBDS .loop · GNU as .Lfoo — 둘러싼 전역 이름 아래 지역 이름)은 정의 · 부름 모두 뺀다:
; 파일마다 같은 .loop 가 수없이 있어 다른 파일의 것으로 잇게 된다.

; 정의 — 이름표(label) `Foo:` · `Foo::` · `label Foo`
; 숫자로 시작하는 이름(GNU as `1:` 지역 이름표 · 매크로 인자 `\1Foo::` 의 남은 조각)과 매크로 인자 · 글 끼우기가 든 이름표(`Foo_\1:` · `{X}:`)는 뺀다
((label (ident) @name) @def.function (#not-match? @name "^[.0-9]") (#not-match? @def.function "[\\\\{}]"))
(label name: (word) @name) @def.function

; 정의 — 이름표 뒤에 같은 줄 명령(`Foo:: ds 2` · `Foo: INCBIN "x"` · `Foo:: call Bar`).
; 문법이 이름표로 읽지 못하고 이름을 kind 로, ':' 를 못 읽은 자리(ERROR)로 준다 — 그 ERROR 가 ':' 로 시작하는 것만 이름표로 본다.
; 자료 지시어(db · dw · ds · INCBIN …)가 뒤따르면 값(const), MACRO 면 매크로(옛 꼴 `name: MACRO`), 나머지는 함수.
((instruction kind: (word) @name . (ERROR) @_e . (ident) @_n) @def.const
  (#match? @_e "^:")
  (#not-match? @name "^[0-9]")
  (#match? @_n "^(db|dw|dl|dd|dq|ds|dc|dn|dt|dz|byte|word|long|quad|INCBIN|incbin|DB|DW|DL|DD|DQ|DS|RB|RW|RL|rb|rw|rl|resb|resw|resd|resq|times)$"))
((instruction kind: (word) @name . (ERROR) @_e . (ident) @_n) @def.macro
  (#match? @_e "^:")
  (#not-match? @name "^[0-9]")
  (#match? @_n "^(MACRO|macro)$"))
((instruction kind: (word) @name . (ERROR) @_e . (ident) @_n) @def.function
  (#match? @_e "^:")
  (#not-match? @name "^[0-9]")
  (#not-match? @_n "^(db|dw|dl|dd|dq|ds|dc|dn|dt|dz|byte|word|long|quad|INCBIN|incbin|DB|DW|DL|DD|DQ|DS|RB|RW|RL|rb|rw|rl|resb|resw|resd|resq|times|MACRO|macro)$"))

; 정의 — 콜론 없는 이름표(NASM · MASM): 자료 `msg db "hi", 0` 는 값, MASM `main PROC` 은 함수, `name MACRO` 는 매크로.
; 이것을 정의로 두지 않으면 아래 매크로 쓰기 부름이 다른 파일의 같은 이름으로 잇는다.
((instruction kind: (word) @name . (ident) @_d) @def.const
  (#not-match? @name "^[0-9]")
  (#match? @_d "^(db|dw|dd|dq|dt|DB|DW|DD|DQ|DT|resb|resw|resd|resq|BYTE|WORD|DWORD|QWORD)$"))
((instruction kind: (word) @name . (ident) @_p) @def.function (#match? @_p "^(PROC|proc)$"))
((instruction kind: (word) @name . (ident) @_m) @def.macro (#not-match? @name "^(MACRO|macro)$") (#match? @_m "^(MACRO|macro)$"))

; 정의 — 매크로: RGBDS `MACRO name` · NASM `%macro name n`(% 는 못 읽은 자리로 떨어지고 뒤는 같은 꼴) · GNU as `.macro name`
((instruction kind: (word) @_k . (ident) @name) @def.macro (#match? @_k "^(MACRO|macro)$"))
((meta kind: (meta_ident) @_k . (ident) @name) @def.macro (#eq? @_k ".macro"))

; 정의 — 값: RGBDS `DEF X EQU 1` · `X EQU 1` · NASM `X equ 1` · GNU as `.equ X, 1` · `.set X, 1` · `const X 1`(문법의 const 꼴 — RGBDS const 매크로도 이리 읽힌다)
((instruction kind: (word) @_k . (ident) @name) @def.const (#eq? @_k "DEF") (#not-match? @name "^\\."))
((instruction kind: (word) @name . (ident) @_e) @def.const (#match? @_e "^(EQU|equ|EQUS|equs|SET|set)$"))
((meta kind: (meta_ident) @_k . (ident) @name) @def.const (#match? @_k "^\\.(equ|set|equiv|eqv)$"))
(const name: (word) @name) @def.const

; 가져오기 · 가리킴 — RGBDS `INCLUDE "a.asm"` · `INCBIN "a.bin"` · NASM `%include "a.inc"` · `incbin "a.bin"`
((instruction kind: (word) @_k . (string) @path) @import (#match? @_k "^(INCLUDE|include|INCBIN|incbin)$"))
; 이름표 뒤 같은 줄(`Foo_Blocks: INCBIN "maps/x.blk"`) — kind 는 이름표, 지시어는 ':' 뒤 낱말
((instruction (ERROR) @_e . (ident) @_k . (string) @path) @import (#match? @_e "^:") (#match? @_k "^(INCLUDE|include|INCBIN|incbin)$"))
; GNU as `.include "a.s"` · `.incbin "a.bin"`
((meta kind: (meta_ident) @_k . (string) @path) @import (#match? @_k "^\\.(include|incbin)$"))

; 부름 — 부르기 · 건너뛰기 명령의 과녁 이름(조건 nz · z 같은 앞 인자도 잡히지만 그런 이름의 정의가 없어 잇지 않는다).
; 레지스터 간접(`jp hl` · `call *%eax`)도 이름이 정의가 아니라 잇지 않는다. 매크로 인자 · 글 끼우기가 든 줄(`jp \1_Foo` · `call {X}`)은 이름이 잘려 뺀다.
((instruction kind: (word) @_k (ident) @name) @call
  (#match? @_k "^(call|CALL|callq|calll|lcall|bl|BL|blx|jal|jsr|JSR|bsr|rcall|acall|jmp|JMP|jp|JP|jr|JR|ljmp|bra|BRA|b|B|j|farcall|callfar|callab|callba|homecall|predef|predef_jump|jpfar|farjp)$")
  (#not-match? @name "^[.0-9]")
  (#not-match? @call "[\\\\{}]"))
((instruction (ERROR) @_e . (ident) @_k (ident) @name) @call
  (#match? @_e "^:")
  (#match? @_k "^(call|CALL|callq|calll|lcall|bl|BL|blx|jal|jsr|JSR|bsr|rcall|acall|jmp|JMP|jp|JP|jr|JR|ljmp|bra|BRA|b|B|j|farcall|callfar|callab|callba|homecall|predef|predef_jump|jpfar|farjp)$")
  (#not-match? @name "^[.0-9]")
  (#not-match? @call "[\\\\{}]"))

; 부름 — 매크로 쓰기: 명령 자리 낱말(kind)을 그 이름의 정의로 잇는다(CPU 명령 ld · mov 는 그런 이름의 정의가 없어 잇지 않는다).
; 해석기는 부를 수 있는 종류를 가리지 않아 같은 이름 이름표로도 간다 — ASM86 `stack stackseg 800` 같은 지시어 줄(lang.json note)
((instruction kind: (word) @name) @call (#not-match? @name "^[0-9]") (#not-match? @name "^(INCLUDE|include|INCBIN|incbin|MACRO|macro|DEF|SECTION|section)$"))
((instruction (ERROR) @_e . (ident) @name) @call (#match? @_e "^:"))
