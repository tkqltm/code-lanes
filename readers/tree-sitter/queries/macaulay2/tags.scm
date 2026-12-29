; 정의 — 맨 위의 f = (…) -> … · f = method(…) · T = new Type of X
(source_file [(cell (assignment left: (symbol) @name right: (lambda_expression)) @def.function)
              (muted (assignment left: (symbol) @name right: (lambda_expression)) @def.function)])
(source_file [(cell (assignment left: (symbol) @name right: (binary_expression right: (lambda_expression))) @def.function)
              (muted (assignment left: (symbol) @name right: (binary_expression right: (lambda_expression))) @def.function)])
(source_file [(cell (assignment left: (symbol) @name right: (binary_expression left_operand: (symbol) @_m)) @def.function)
              (muted (assignment left: (symbol) @name right: (binary_expression left_operand: (symbol) @_m)) @def.function)]
  (#eq? @_m "method"))
(source_file [(cell (assignment left: (symbol) @name right: (new_statement parent: (_) @base)) @def.class)
              (muted (assignment left: (symbol) @name right: (new_statement parent: (_) @base)) @def.class)])
; 맨 위의 g = f 1 · g = f(x) · g = f (부름 결과나 다른 이름을 담은 값) — 무엇인지 모르니 부를 수 없는 정의(const)로 그 파일 이름만 가린다
(source_file [(cell (assignment left: (symbol) @name right: (binary_expression left_operand: (symbol) @_m operator: "SPACE")) @def.const)
              (muted (assignment left: (symbol) @name right: (binary_expression left_operand: (symbol) @_m operator: "SPACE")) @def.const)]
  (#not-eq? @_m "method"))
(source_file [(cell (assignment left: (symbol) @name right: (symbol)) @def.const)
              (muted (assignment left: (symbol) @name right: (symbol)) @def.const)])

; 매개변수 · := 지역 이름 · for 변수 — 부를 수 없는 정의(const)로 적어 그 파일의 같은 이름 부름이 다른 파일 함수로 가지 않게
(lambda_expression parameters: (symbol) @name @def.const)
(lambda_expression parameters: (_ (symbol) @name @def.const))
(lambda_expression parameters: (_ (_ (symbol) @name @def.const)))
(local_assignment left: (symbol) @name @def.const)
(local_structured_binding binding_pack: (_ (symbol) @name @def.const))
(for_loop variable: (symbol) @name @def.const)

; 부름 — f x · f(x). needs · load 같은 싣기는 가져오기로만 낸다
(binary_expression left_operand: (symbol) @name operator: "SPACE"
  (#not-any-of? @name "needs" "load" "input" "needsPackage" "loadPackage")) @call

; 메서드 설치 f X := … · f X = … 의 왼쪽 f X — 부르는 자리가 아니라 그 함수에 메서드를 더하는 자리다. 줄은 내되 확정하지 않는다(@unsure). 오른쪽의 부름은 그대로
[(binary_installation left: (binary_expression) @unsure)
 (binary_assignment left: (binary_expression) @unsure)]

; 가져오기 — needs "x.m2" · load "x.m2" · input "x.m2"
(binary_expression left_operand: (symbol) @_f operator: "SPACE" right: (string_literal (string_content) @path)
  (#any-of? @_f "needs" "load" "input")) @import
(binary_expression left_operand: (symbol) @_f operator: "SPACE" right: (string_literal (string_content) @module)
  (#any-of? @_f "needsPackage" "loadPackage")) @import
