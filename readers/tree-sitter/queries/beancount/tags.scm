; 정의 — open 이 계정을, commodity 가 통화를 만든다. 가리킴 줄이 닿는 갈래(callable)여야 해서 def.class
(open account: (account) @name) @def.class
(commodity currency: (currency) @name) @def.class

; 가리킴 — 거래 분개 · close · balance · pad · note · document · custom 의 계정
(posting account: (account) @name @call)
(close account: (account) @name @call)
(balance account: (account) @name @call)
(pad account: (account) @name @call)
(pad from_account: (account) @name @call)
(note account: (account) @name @call)
(document account: (account) @name @call)
(custom_value (account) @name @call)
(key_value (value (account) @name @call))
; 통화 — open 의 제약 통화와 price 의 두 통화만(금액마다 내면 줄이 통화 파일로만 몰린다)
(open (currency) @name @call)
(price currency: (currency) @name @call)
(price amount: (amount (currency) @name @call))

; 가져오기 — include "파일" (쓴 파일 폴더 기준). * 가 든 글은 잡지 않는다
((include (string) @path) @import (#not-match? @path "[*?\\[]"))
