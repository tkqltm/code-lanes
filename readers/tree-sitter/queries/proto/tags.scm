; 꾸러미
(package (full_ident) @name) @package

; 정의 — message · enum 은 필드 타입으로 쓰이는 이름, service 안 rpc 는 메서드
(message (message_name (identifier) @name)) @def.class
(enum (enum_name (identifier) @name)) @def.class
(service (service_name (identifier) @name)) @def.interface
(rpc (rpc_name (identifier) @name)) @def.method

; 쓰기 — 필드 · map 값 · rpc 요청 · 응답 타입(a.b.Money 는 끝 이름으로, 가져온 파일에서 찾는다)
; 한정 이름(Order.Item · acme.v1.Money)은 통째로 — 앞 조각이 받는 쪽(담는 메시지 · 꾸러미)
(type (message_or_enum_type) @name) @call
(rpc (message_or_enum_type) @name @call)

; 가져오기 — import "a/b.proto" · import public · import weak
(import path: (string) @path) @import
