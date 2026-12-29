; 정의 — program 이름(모듈), 상태 묶음 ss(상태를 담는 곳), 상태 state, 함수 정의(SNL 2.x funcdef), 구조체, 함수 꼴 매크로
(program name: (identifier) @name) @def.module @listed
(state_set name: (identifier) @name) @def.class
(state name: (identifier) @name) @def.method
(funcdef (declarator (function_declarator declarator: (identifier) @name))) @def.function
(funcdef (declarator (pointer_declarator (function_declarator declarator: (identifier) @name)))) @def.function
(funcdef (declarator (pointer_declarator (pointer_declarator (function_declarator declarator: (identifier) @name))))) @def.function
; 원형(몸 없는 앞선 선언 void f(int x);)
(declaration (init_declarator (declarator (function_declarator declarator: (identifier) @name)))) @def.proto
(declaration (init_declarator (declarator (pointer_declarator (function_declarator declarator: (identifier) @name))))) @def.proto
(structdef name: (identifier) @name) @def.type
(preproc_function_def name: (identifier) @name) @def.macro

; 부름 — f(…)
(call_expression function: (identifier) @name) @call

; 넣기 — #include "x.st" · "x.h"(C 전처리기가 snc 앞에서 붙인다)
(preproc_include path: (string_literal) @path) @import

; 끼워 넣은 C — %{ … }% 와 %% 줄(%%#include "x.h" 도 여기)
(c_code) @embed.c
