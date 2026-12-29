; CEL(Common Expression Language) 파일은 식 하나다 — 정의 · 가져오기 문법이 없다.
; 정의는 없다: 함수 · 매크로(size · has · map …)는 CEL 을 품은 프로그램(Go · Java · C++ 의 환경 설정)이 이름 글로 등록한다.
; 그래서 부름만 적는다. 같은 언어 안에 과녁 정의가 없으니 지도 선은 나지 않는다(다른 언어의 같은 이름 함수에도 잇지 않는다 — 다른 family).

; 부름 — 받는 쪽 없는 함수 size(x) · has(a.b) · int(x)
(call_expression function: (identifier) @name) @call
; 받는 쪽 있는 부름 — a.b.startsWith(x) · a.map(x, …)(받는 쪽이 목록 · 맵 글이면 읽개가 받는 쪽으로 쓰지 않는다)
(call_expression function: (member_expression object: (_) @recv member: (identifier) @name)) @call
