; Nickel

; 정의 — let f = fun x => … · 레코드 칸 f = fun x => …(f | T = fun … 처럼 꼬리표가 붙어도). a.b = fun … 은 b 가 a 아래.
; 파일은 레코드 하나를 내는 모듈처럼 쓰이므로 맨 위 레코드 칸 함수는 받는 쪽 없는 함수(function)로 적는다
(let_binding pat: (pattern (ident) @name) t1: (term (uni_term (fun_expr)))) @def.function
(field_def path: (field_path) @name t: (term (uni_term (fun_expr)))) @def.function
; 계약(contract) — 큰 글자로 시작하는 이름에 레코드 · 적용 값(let Port = std.contract.from_predicate … · Job = { … })
((let_binding pat: (pattern (ident) @name) t1: (term (uni_term (infix_expr (applicative [(record_operand (atom (uni_record))) (applicative)]))))) @def.type
  (#match? @name "^[A-Z]"))
((field_def path: (field_path) @name t: (term (uni_term (infix_expr (applicative [(record_operand (atom (uni_record))) (applicative)]))))) @def.type
  (#match? @name "^[A-Z]"))
; 레코드 값 안의 칸은 그 이름 아래(sub = { f = fun … } 의 f 는 sub.f — 맨 위 f 와 섞이지 않게)
(field_def path: (field_path) @name t: (term (uni_term (infix_expr (applicative (record_operand (atom (uni_record)))))))) @scope
(let_binding pat: (pattern (ident) @name) t1: (term (uni_term (infix_expr (applicative (record_operand (atom (uni_record)))))))) @scope

; 부름 — f x · lib.f x(받는 쪽 이름 하나만) · x |> f · x |> lib.f. 두 단 넘는 길(nix.builtins.f)과 std.* 는 잡지 않는다
(applicative t1: (applicative . (record_operand (atom (ident) @name)))) @call
((applicative t1: (applicative . (record_operand (record_operation_chain t: (record_operand (atom (ident) @recv.type)) id: (ident) @name)))) @call
  (#not-eq? @recv.type "std"))
(infix_expr op: (infix_b_op_6 "|>") t2: (infix_expr . (applicative . (record_operand (atom (ident) @name))) @call))
((infix_expr op: (infix_b_op_6 "|>") t2: (infix_expr . (applicative . (record_operand (record_operation_chain t: (record_operand (atom (ident) @recv.type)) id: (ident) @name))) @call))
  (#not-eq? @recv.type "std"))

; 가져오기 — import "x.ncl"(json · yaml · toml · 글 파일도). let x = import … · 칸 x = import … 는 x 를 별칭으로(같은 노드의 매치는 join 으로 하나)
(applicative "import" (static_string) @path) @import
(let_binding pat: (pattern (ident) @alias) t1: (term (uni_term (infix_expr (applicative "import" (static_string) @path) @import))))
(field_def path: (field_path . (field_path_elem (ident) @alias) .) t: (term (uni_term (infix_expr (applicative "import" (static_string) @path) @import))))
; 풀어 받기 — let { f, .. } = import "x.ncl" 의 f 는 고른 이름으로 그 파일의 칸 f 로 잇는다.
; 바꿔 묶은 g = h(칸 g 를 지역 이름 h 로)는 잡지 않는다 — 경로 가져오기는 h 를 이름 그대로 찾아, 가져온 파일에 칸 h 가 있으면 틀리게 이었다
(let_binding pat: (pattern (record_pattern (field_pattern id: (ident) @item !pat))) t1: (term (uni_term (infix_expr (applicative "import" (static_string) @path) @import))))
