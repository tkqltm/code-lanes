; 정의 — define 은 함수, declare 는 몸통 없는 선언, @전역 · alias 는 값, ifunc 는 함수, %이름 = type 은 타입
; 번호 이름(%4 · @0 — 이름 없는 타입 · 전역)은 지도에서 뜻이 없어 값 · 타입에서는 뺀다
(fn_define (function_header name: (global_var) @name)) @def.function
(declare (function_header name: (global_var) @name)) @def.proto
((global_global . (global_var) @name) @def.const @listed (#not-match? @name "^@[0-9]+$"))
((alias . (global_var) @name) @def.const @listed (#not-match? @name "^@[0-9]+$"))
(ifunc . (global_var) @name) @def.function
((global_type . (local_var) @name) @def.type (#not-match? @name "^%[0-9]+$"))

; 부름 — call · invoke · callbr 의 과녁이 @이름일 때만(%값 · 인라인 asm 은 이름이 없다).
; 파일마다 따로인 모듈이라 다른 파일로는 잇지 않는다(lang.json scope file, 가져오기 없음) — 같은 파일 부름(defs --local)에만 쓰인다
(instruction_call callee: (value (var (global_var) @name))) @call
(instruction_invoke callee: (value (var (global_var) @name))) @call
(instruction_callbr callee: (value (var (global_var) @name))) @call
