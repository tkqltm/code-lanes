; 정의 — 몸 있는 fn(extern fn 선언은 C 쪽 것이라 뺀다)
(function_declaration name: (identifier) @name body: (_)) @def.function
; const Foo = struct { … } · enum · union · opaque — 안의 fn 은 Foo 의 메서드
(variable_declaration (identifier) @name [(struct_declaration) (enum_declaration) (union_declaration) (opaque_declaration)]) @def.class
; fn List(comptime T: type) type { return struct { … }; } — 안의 fn 은 List 아래
(function_declaration name: (identifier) @name type: (builtin_type) @_t body: (block (expression_statement (return_expression (struct_declaration)))) (#eq? @_t "type")) @scope

; 부름 · 만들기(Foo{ … })
(call_expression function: (identifier) @name) @call
(call_expression function: (field_expression object: (_) @recv member: (identifier) @name)) @call
(struct_initializer . (identifier) @name) @new
(struct_initializer . (field_expression object: (_) @recv member: (identifier) @name)) @new

; 변수 타입 — x: Foo · x: *Foo · 필드 · 매개변수, var x = Foo.init(…)
(variable_declaration (identifier) @name type: [(identifier) @type (pointer_type (identifier) @type) (field_expression) @type]) @var
(parameter name: (identifier) @name type: [(identifier) @type (pointer_type (identifier) @type) (field_expression) @type]) @var
(container_field name: (identifier) @name type: [(identifier) @type (pointer_type (identifier) @type) (field_expression) @type]) @var
(variable_declaration (identifier) @name [(call_expression function: (field_expression object: (identifier) @type member: (identifier) @_m))
                                         (try_expression (call_expression function: (field_expression object: (identifier) @type member: (identifier) @_m)))]
  (#eq? @_m "init")) @var

; 가져오기 — const x = @import("x.zig") 는 그 파일에 x 라는 이름, const R = @import("x.zig").R 은 고른 이름.
; "std" · build.zig 꾸러미 이름은 파일이 아니라 밖으로 본다.
(variable_declaration (identifier) @alias (builtin_function (builtin_identifier) @_b (arguments . (string (string_content) @path))) (#eq? @_b "@import")) @import
(variable_declaration (identifier) (field_expression object: (builtin_function (builtin_identifier) @_b (arguments . (string (string_content) @path))) member: (identifier) @item) (#eq? @_b "@import")) @import
(using_namespace_declaration (builtin_function (builtin_identifier) @_b (arguments . (string (string_content) @path @open))) (#eq? @_b "@import")) @import

; 받는 쪽을 끝까지 따라가 증명하기(lang.json prove) — 적은 타입과 정한 값을 칸 글로 적는다(src/extract/chain.rs)
(function_declaration name: (identifier) @name type: (_) @ret body: (_)) @def.function
; 이름을 정하는 자리 — const · var · 매개변수. 묶음에 바로 적은 const 는 아래 @member 가 가져간다
(variable_declaration . (identifier) @name) @local
(variable_declaration . (identifier) @name type: (_) @type) @local
(variable_declaration . (identifier) @name !type "=" . (_) @from) @local
(parameter name: (identifier) @name) @local
(parameter name: (identifier) @name type: (_) @type) @local
; |x| — if · while 은 조건의 값, for 는 첫 목록의 원소, 그 밖(catch · switch · else)은 모름
(payload (identifier) @name) @local
(if_statement condition: (_) @from . (payload . (identifier) @name)) @local
(if_expression condition: (_) @from . (payload . (identifier) @name)) @local
(while_statement condition: (_) @from . (payload . (identifier) @name)) @local
(while_expression condition: (_) @from . (payload . (identifier) @name)) @local
(for_statement . (_) @from (payload . (identifier) @name)) @local
(for_expression . (_) @from (payload . (identifier) @name)) @local
; 묶음(파일 · struct · enum · union · opaque)에 바로 적은 const · var 와 필드
(source_file (variable_declaration . (identifier) @name type: (_) @type) @member)
(source_file (variable_declaration . (identifier) @name !type "=" . (_) @from) @member)
(struct_declaration (variable_declaration . (identifier) @name type: (_) @type) @member)
(struct_declaration (variable_declaration . (identifier) @name !type "=" . (_) @from) @member)
(enum_declaration (variable_declaration . (identifier) @name type: (_) @type) @member)
(enum_declaration (variable_declaration . (identifier) @name !type "=" . (_) @from) @member)
(union_declaration (variable_declaration . (identifier) @name type: (_) @type) @member)
(union_declaration (variable_declaration . (identifier) @name !type "=" . (_) @from) @member)
(opaque_declaration (variable_declaration . (identifier) @name type: (_) @type) @member)
(opaque_declaration (variable_declaration . (identifier) @name !type "=" . (_) @from) @member)
(container_field name: (identifier) @name type: (_) @type) @member
; 이름 없는 묶음(필드 타입 · 돌려주는 값) 안의 것은 둘러싼 묶음의 것이 아니다
[(struct_declaration) (enum_declaration) (union_declaration) (opaque_declaration)] @blur
(variable_declaration "=" . [(struct_declaration) (enum_declaration) (union_declaration) (opaque_declaration)] @blur.not)
(function_declaration type: (builtin_type) @_t body: (block (expression_statement (return_expression (struct_declaration) @blur.not))) (#eq? @_t "type"))

; 값의 이름(찾기에만 나열 — @def.value): 파일 · 묶음(struct · union · enum)의 const · var, enum 의 칸, error 의 이름
(source_file (variable_declaration . (identifier) @name) @def.value)
([(struct_declaration (variable_declaration . (identifier) @name) @def.value) (union_declaration (variable_declaration . (identifier) @name) @def.value) (enum_declaration (variable_declaration . (identifier) @name) @def.value) (opaque_declaration (variable_declaration . (identifier) @name) @def.value)])
(enum_declaration (container_field name: (identifier) @name) @def.value)
(error_set_declaration (identifier) @name @def.value)
; 값의 이름 끝
