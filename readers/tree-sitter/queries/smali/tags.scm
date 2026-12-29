; Smali(dex 어셈블리) — 파일 하나에 클래스 하나, 이름은 늘 온전한 꼴(Lcom/foo/Bar;)로 적는다.
; 클래스 이름 노드를 통째로 이름으로 잡는다 — lang.json seps "/" ";" 로 나눠 Lcom.foo.Bar 가 되고 끝 조각 Bar 가 이름, 앞(Lcom.foo)이 담는 곳이 된다.

; 정의 — 인터페이스(접근자에 interface)
(class_definition (class_directive (access_modifiers) @_m (class_identifier) @name) (#match? @_m "interface")) @def.interface
(class_definition (class_directive (access_modifiers) @_m (class_identifier) @name) (implements_directive (class_identifier) @base) (#match? @_m "interface")) @def.interface
; 정의 — 클래스(.super 부모 · .implements 인터페이스)
(class_definition (class_directive (access_modifiers)? @_m (class_identifier) @name) (#not-match? @_m "interface")) @def.class
(class_definition (class_directive (access_modifiers)? @_m (class_identifier) @name) (super_directive (class_identifier) @base) (#not-match? @_m "interface")) @def.class
(class_definition (class_directive (access_modifiers)? @_m (class_identifier) @name) (implements_directive (class_identifier) @base) (#not-match? @_m "interface")) @def.class
; 메서드 — 매개변수 타입 목록을 @args 로(겹이름 고르기)
(method_definition (method_signature (method_identifier) @name (parameters)? @args)) @def.method

; 부름 — invoke-* 의 과녁 클래스(@recv.type)와 메서드 이름.
; 주석 값 · const-method-handle 안 메서드 가리킴은 부름이 아니라 잡지 않는다. new-instance 는 바로 뒤 <init> 부름이 잇는다.
(expression (opcode) @_op (body (full_method_signature (class_identifier) @recv.type (method_signature (method_identifier) @name (parameters)? @args))) (#match? @_op "^invoke")) @call
