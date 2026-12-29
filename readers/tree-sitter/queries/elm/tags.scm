; 모듈 이름 = 파일 이름공간
(module_declaration name: (upper_case_qid) @name) @package

; 정의 — 맨 위 것(let 안 이름은 가리기용 const)
(file (value_declaration functionDeclarationLeft: (function_declaration_left (lower_case_identifier) @name)) @def.function)
(let_in_expr (value_declaration functionDeclarationLeft: (function_declaration_left (lower_case_identifier) @name)) @def.const)
(port_annotation name: (lower_case_identifier) @name) @def.function
(type_declaration name: (upper_case_identifier) @name) @def.class
(type_alias_declaration name: (upper_case_identifier) @name) @def.type

; 부름 — f x · A.B.f x(이름 자리의 앞은 모듈) · x |> f · f <| x
(function_call_expr target: (value_expr name: (value_qid) @name)) @call
(bin_op_expr (operator) @_op . (value_expr name: (value_qid) @name) (#eq? @_op "|>")) @call
(bin_op_expr (value_expr name: (value_qid) @name) . (operator) @_op (#eq? @_op "<|")) @call

; 가져오기 — import A.B 만으로는 A.B.f 로만 쓴다(모듈 이름 자체가 별칭)
(import_clause moduleName: (upper_case_qid) @module @alias !asClause) @import
; import A.B as X — X.f (A.B.f 는 못 쓴다)
(import_clause moduleName: (upper_case_qid) @module asClause: (as_clause name: (upper_case_identifier) @alias)) @import
; exposing (f, g) — 고른 이름 / exposing (..) — 다 연다
(import_clause moduleName: (upper_case_qid) @module exposing: (exposing_list (exposed_value (lower_case_identifier) @item))) @import
(import_clause moduleName: (upper_case_qid) @module exposing: (exposing_list doubleDot: (double_dot) @open)) @import
