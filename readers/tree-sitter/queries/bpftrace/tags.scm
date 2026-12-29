; 정의 — macro f($a, b, @c) { … } (bpftrace 의 사용자 함수는 macro 뿐이다)
(macro_definition name: (identifier) @name parameters: (macro_parameters) @args) @def.macro

; 부름 — f(…). kfunc::f(…) · helper::f(…) 는 커널 · BPF 도우미라 저장소 밖이니 잡지 않는다(!namespace).
; 내장 함수(printf · count · hist …)는 이 파일 · 가져온 파일에 같은 이름 macro 가 없으면 이어지지 않는다(scope file)
(call_expression !namespace function: (identifier) @name arguments: (arguments) @args) @call

; 가져오기 — import "x.bt"; · import "x.bpf.c"; · import "x.h"; (쓴 파일 폴더 기준 경로)
(import_statement (string_literal (string_content) @path)) @import
