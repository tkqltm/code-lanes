; iRules — 정의: proc. when EVENT { } 는 사건 손잡이라 부를 수 있는 이름이 아니어서 정의로 잡지 않는다.
(procedure
  name: (simple_word) @name) @def.function

; 부름: iRules 에서 proc 는 call 로만 부른다 — call f · call rule::f · call /Common/rule::f.
; 다른 명령(HTTP::uri · log · set …)은 내장 명령이라 잡지 않는다.
(command
  name: (simple_word) @_c
  arguments: (word_list . (simple_word) @name)
  (#eq? @_c "call")) @call
