; Apache Avro IDL — import idl "x.avdl" 로 가져온 파일의 이름 붙은 타입(record · error · enum · fixed)이 보인다(가져온 파일이 가져온 것도).
; 타입 쓰기는 @new(타입만 과녁). 기본 타입(int · string …)과 아는 논리 타입(date · uuid · decimal …)은 문법이 따로 읽어 잡히지 않는다.

; 정의 — protocol 이름은 타입 자리에 쓰지 않으니 얼개에만(def.const). protocol 안 타입도 맨 위 이름이라 이름 노드만 정의로(담는 곳이 되지 않게)
(protocol_declaration name: (identifier) @name @def.const @listed)
(record_declaration name: (identifier) @name) @def.class
(error_declaration name: (identifier) @name) @def.class
(enum_declaration name: (identifier) @name) @def.type
(fixed_declaration (call_expression (identifier) @name)) @def.type
(fixed_declaration (identifier) @name) @def.type
; 앞에 annotation 이 붙은 fixed(@namespace("x") fixed F(16);)는 문법이 메시지로 읽는다 — 돌려주는 값 자리에 낱말 'fixed', (16) 은 못 읽은 매개변수.
; 그 꼴은 type 으로 돌리고 메시지에서 뺀다
; 낱말 경계는 Avro 이름 글자(Idl.g4 의 XID_Continue)로 가른다 — Структураfixed · a‿fixed 같은 타입 이름의 메시지는 남는다
((rpc_message_declaration (return_value (logical_type (identifier) @_kw)) name: (identifier) @name) @def.type
  (#eq? @_kw "fixed"))
((rpc_message_declaration (return_value) @_ret name: (identifier) @name) @def.method
  (#not-match? @_ret "(^|[^\\p{XID_Continue}])fixed$"))

; 타입 쓰기 — 필드 · 매개변수 · 돌려주는 값 · array · map · union · ? 안, throws, schema 주 타입.
; 문법이 못 읽은 자리(여러 annotation 뒤 protocol · 점 든 이름)에서 낱말이 타입 자리로 잡히는 것을 뺀다
((logical_type (identifier) @name) @new
  (#not-any-of? @name "protocol" "record" "error" "enum" "fixed" "import" "schema" "namespace" "array" "map" "union" "void" "throws" "oneway" "idl"))
(throw_statement (identifier) @name) @new
(schema_declaration (identifier) @name) @new

; 가져오기 — import idl · schema · protocol "경로"(쓴 파일 폴더에서 먼저)
(import_declaration (literal_type (string) @path)) @import
