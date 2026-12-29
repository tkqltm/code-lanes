; 정의 — 몸 있는 함수
(function_definition declarator: (function_declarator declarator: (identifier) @name)) @def.function
(function_definition declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))) @def.function
(function_definition declarator: (pointer_declarator declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)))) @def.function
; 원형(몸 없음)
(declaration declarator: (function_declarator declarator: (identifier) @name)) @def.proto
(declaration declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))) @def.proto
(declaration declarator: (pointer_declarator declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)))) @def.proto
; 함수 꼴 매크로
(preproc_function_def name: (identifier) @name) @def.macro

; 구조체 · 공용체 · 열거형 — 몸이 있는 것만(`struct foo;` 앞선 선언 · `struct foo x;` 변수 꼴은 정의가 아니다). 범위는 이름 쪽만: 몸 전체로 잡으면 몸 안에 든 함수 꼴 매크로(musl 의 `static const struct x { #define E(..) .. } …`)가 이 구조체에 담겨 같은 이름 정의의 후보에서 빠지고, 부름이 다른 파일의 정의로 잘못 이어진다
(struct_specifier name: (type_identifier) @name @def.type body: (_))
(union_specifier name: (type_identifier) @name @def.type body: (_))
(enum_specifier name: (type_identifier) @name @def.type body: (_))
; typedef 로 새로 만든 이름(`typedef struct { … } name_t;` · `typedef int (*cb_t)(int);` · `typedef char buf_t[8];`) — 정의 범위는 이름 쪽만(감싼 struct 몸 안의 이름이 이 typedef 에 담기지 않게)
(type_definition declarator: (type_identifier) @name @def.type)
(type_definition declarator: (pointer_declarator declarator: (type_identifier) @name) @def.type)
(type_definition declarator: (array_declarator declarator: (type_identifier) @name) @def.type)
(type_definition declarator: (function_declarator declarator: (parenthesized_declarator (pointer_declarator declarator: (type_identifier) @name))) @def.type)

; 부름
(call_expression function: (identifier) @name) @call
(call_expression function: (parenthesized_expression (identifier) @name)) @call

; 넣기
(preproc_include path: [(string_literal) (system_lib_string)] @path) @import

; 값의 이름(찾기에만 나열 — @def.value): 함수 밖의 변수(#if 안까지), enum 의 원소, 값이 있는 매크로. 이름은 선언자의 맨 안쪽이다.
(declaration declarator: (_) @name @def.value)
(enumerator name: (identifier) @name) @def.value @listed
(preproc_def name: (identifier) @name value: (_)) @def.value @listed
; 값의 이름 끝
