; Duper(.duper) 는 자료 꼴 — 가져오기 · 부름이 없다. 정의만 읽는다.
; 정의 — 값이 객체 { … }(또는 Name({ … }) 처럼 이름표 붙은 객체)인 열쇠를 절(module)로. 깊이는 가리지 않는다:
; 이 문법은 뿌리도 duper_value 라 '맨 위' 를 질의로 가를 수 없다. 겹친 절은 읽개가 바깥 절 이름을 앞에 붙인다(repository.rule).
; 값이 글 · 수 · 배열 · 튜플인 열쇠와 빈 열쇠 "" 는 정의로 내지 않는다
(object_entry (object_key [(plain_key) @name (quoted_string (quoted_content) @name) (raw_string (raw_content) @name)])
  (duper_value [(object) (identified_value (object))])) @def.module
