; 정의 — 라벨(& 로 가리키는 이름). 라벨 없는 노드는 얼개만(부를 수 없는 module)
(node label: (identifier) @name) @def.class
((node !label name: (identifier) @name) @def.module (#not-eq? @name "/"))
(preproc_def name: (identifier) @name) @def.macro
(preproc_function_def name: (identifier) @name) @def.macro
; &label { … } 덮어쓰기 안의 정의는 그 라벨 아래
(node name: (reference label: (identifier) @name)) @scope

; 가리킴 — &label(덮어쓰기 · 속성 값 · /delete-node/) · 값 자리의 매크로
(reference label: (identifier) @name @call)
(integer_cells (identifier) @name @call)
(call_expression function: (identifier) @name) @call

; 가져오기 — #include · /include/ · /incbin/
(preproc_include path: (string_literal) @path) @import
(preproc_include path: (system_lib_string) @path) @import
(dtsi_include path: (string_literal) @path) @import
(incbin filename: (string_literal) @path) @import
