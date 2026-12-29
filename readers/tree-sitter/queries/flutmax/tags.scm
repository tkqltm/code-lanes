; 정의 — 이름 있는 값: 포트(in · out) · wire · 나눠 받는 wire · msg · feedback · state
(port_declaration name: (plain_identifier) @name) @def.const @listed
(wire_declaration name: (plain_identifier) @name) @def.const @listed
(destructuring_wire names: (identifier_list (plain_identifier) @name) @def.const @listed)
(msg_declaration name: (plain_identifier) @name) @def.const @listed
(feedback_declaration name: (plain_identifier) @name) @def.const @listed
(state_declaration name: (plain_identifier) @name) @def.const @listed

; 가리킴 — 같은 폴더의 추상화(abstraction) 파일: oscillator(x) → oscillator.flutmax.
; 컴파일러는 별칭(add · sub · mul · dvd · mod · rsub · rdvd · rmod · gt · lt · gte · lte · eq · neq, ~ 붙은 것도, 그리고 and · or · lshift · rshift)을
; 먼저 Max 객체로 바꾸고, 바뀌지 않은 이름만 같은 폴더 파일 이름(확장자 뺀 것)에서 찾는다.
; 이름 바로 뒤에 ( 가 와야 한다: 못 읽은 자리에서 saw~(frequency: mul~(…)) 의 frequency 가 (ERROR) 를 사이에 둔 부름으로 잡히는 것을 막는다.
((object_call object: (object_name) @path . "(") @import
  (#match? @path "^[A-Za-z_]")
  (#not-match? @path "^((add|sub|mul|dvd|mod|rsub|rdvd|rmod|gt|lt|gte|lte|eq|neq)~?|and|or|lshift|rshift)$"))
; gen~ · mc.gen~ · rnbo~ 의 첫 인자(이름 또는 "이름")는 같은 폴더의 하위 패치 파일
((object_call object: (object_name) @_o arguments: (argument_list . [(identifier (plain_identifier)) (string)] @path)) @import
  (#match? @_o "^((mc\\.)?gen~|rnbo~)$"))
