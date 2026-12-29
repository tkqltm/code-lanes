; Mage(tree-sitter-mage 0.4.0) — 맨 위 문장만 정의로 본다. 블록 { … } 안의 이름 : 값 · 이름 = 값 은 그 블록의 지역 이름이다.
; 정의 — 이름 : { … } (값이 블록이면 함수), 이름 : 값(상수). a.b : … 는 a 아래의 b.
(source_file (constant_assignment name: [(identifier) (member)] @name value: (source)) @def.function)
(source_file (constant_assignment name: [(identifier) (member)] @name
  value: [(identifier) (member) (call) (parenthesize)
          (binary) (octal) (decimal) (hexadecimal) (integer) (single_quoted) (double_quoted)
          (additive) (subtractive) (multiplicative) (divisive) (modulo)
          (less_than) (greater_than) (less_than_or_equal) (greater_than_or_equal) (equal) (not_equal)]) @def.const)
; 이름 = { … } 도 블록을 값으로 하면 함수다. 이름 = 값(변수)은 다시 넣을 수 있어 정의로 잡지 않는다
(source_file (variable_assignment name: [(identifier) (member)] @name value: (source)) @def.function)

; 부름 — f a, b · io.print x (인자 없는 이름 f 만 쓴 것은 값인지 부름인지 문법으로 가를 수 없어 잡지 않는다)
(call name: (identifier) @name) @call
(call name: (member object: (_) @recv property: (identifier) @name)) @call
