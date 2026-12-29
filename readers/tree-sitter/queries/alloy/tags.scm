; Alloy 6 (문법 sloplint-grammar-alloy 0.1.5)
; 이름공간: 한 파일이 모듈 하나. open 한 모듈의 이름은 한정어 없이도(가져온 모듈 이름이 겹치지 않으면) 쓴다 → open_import.
; 한정 이름은 a/b 꼴이라 seps 는 "/" 하나(. 은 관계 잇기 연산이다).

; 정의
(sig_decl names: (name_list (name) @name)) @def.class
(field_decl (name_list (name) @name)) @def.const
(enum_decl name: (name) @name) @def.type
(enum_decl (name_list (name) @name @def.const))
(pred_decl name: (name) @name) @def.function
(fun_decl name: (name) @name) @def.function
; assert 는 check 명령이 이름으로 부른다
(assert_decl name: (name) @name) @def.function
(fact_decl name: (name) @name) @def.const @listed
(let_decl name: (name) @name) @def.macro

; 가져오기 — open a/b/c [T] as x. 경로는 모듈 뿌리 기준이고, 뿌리는 쓴 파일 폴더에서 module 이름의 / 수만큼 위 폴더다.
; open 한 모듈의 이름은 별칭이 있어도 한정어 없이 쓸 수 있다(@open)
; module 이름에 / 가 없거나 module 선언이 없는 파일: 뿌리 = 쓴 파일 폴더 → @path(쓴 파일 폴더에서 찾는다)
((source_file (open_decl "open" @open name: (qual_name) @path !alias) @import) @_f (#not-match? @_f "(?m)^[ \t]*module[ \t\r\n]+[^ \t\r\n\\[]*/"))
((source_file (open_decl "open" @open name: (qual_name) @path alias: (name) @alias) @import) @_f (#not-match? @_f "(?m)^[ \t]*module[ \t\r\n]+[^ \t\r\n\\[]*/"))
; module 이름에 / 가 든 파일: 뿌리가 위 폴더라 쓴 파일 폴더에서 찾으면 틀린다 → @module(저장소 뿌리 → 경로 꼬리, 모두 짐작)
((source_file (open_decl "open" @open name: (qual_name) @module !alias) @import) @_f (#match? @_f "(?m)^[ \t]*module[ \t\r\n]+[^ \t\r\n\\[]*/"))
((source_file (open_decl "open" @open name: (qual_name) @module alias: (name) @alias) @import) @_f (#match? @_f "(?m)^[ \t]*module[ \t\r\n]+[^ \t\r\n\\[]*/"))

; 부름 — 상자 잇기 f[x] · m/f[x] 의 머리(pred · fun · 관계). 같은 꼴로 쓰는 필드 · 지역 이름도 여기 걸리지만
; 정의를 찾지 못하면 줄을 내지 않는다
(box_join_expression . (qual_name) @name) @call
; run f · check a 의 이름
(command name: (qual_name) @name) @call
(command name: (name) @name) @call

; sig A extends B · sig A in B + C — 부모 sig 를 가리킴
(sig_extension (sig_ref (qual_name) @name) @new)
(sig_extension (sig_ref_union (sig_ref (qual_name) @name) @new))
