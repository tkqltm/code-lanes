; DreamMaker — 타입 길 /a/b/c 의 조각마다 노드가 하나다(type_definition 이 뿌리, subtype_definition 이 그 밑).
; 자식이 하나뿐이고 그것이 하위 타입 · proc · 잎 이름이면 길의 앞 조각일 뿐이라 담는 곳(@scope)만 — 정의가 아니다.
; 변수를 적었거나 자식이 둘 이상이거나 자식이 없으면 그 타입의 정의(@def.type — class 로 하면 부름 x.say() 가 같은 이름 타입으로 이어진다), 바로 위 조각이 부모(@base).
; 큰 글자 매크로(VAR_PRIVATE/list/x) · 변수 꾸밈말(static · global …) · list 는 타입이 아니다.
((type_definition . (identifier) @name . [(subtype_definition) (proc_definition) (proc_override) (verb_definition) (identifier)] .) @scope (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((subtype_definition . (identifier) @name . [(subtype_definition) (proc_definition) (proc_override) (verb_definition) (identifier)] .) @scope (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((type_definition . (identifier) @name . [(var_assignment) (var_definition)] .) @def.type (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((type_definition . (identifier) @name . (_) . (_)) @def.type (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((type_definition . (identifier) @name .) @def.type (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((type_definition . (identifier) @base (subtype_definition . (identifier) @name . [(var_assignment) (var_definition)] .) @def.type) (#not-match? @base "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$") (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((type_definition . (identifier) @base (subtype_definition . (identifier) @name . (_) . (_)) @def.type) (#not-match? @base "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$") (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((type_definition . (identifier) @base name: (identifier) @name @def.type) (#not-match? @base "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$") (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((subtype_definition . (identifier) @base (subtype_definition . (identifier) @name . [(var_assignment) (var_definition)] .) @def.type) (#not-match? @base "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$") (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((subtype_definition . (identifier) @base (subtype_definition . (identifier) @name . (_) . (_)) @def.type) (#not-match? @base "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$") (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))
((subtype_definition . (identifier) @base name: (identifier) @name @def.type) (#not-match? @base "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$") (#not-match? @name "^([A-Z][A-Z0-9_]*|static|global|tmp|const|final|list)$"))

; proc · verb
; 몸 없는 proc_override 는 못 읽은 자리 뒤 문장(to_chat(a, b))이나 타입 몸의 매크로(COOLDOWN_DECLARE(x))가 잘못 읽힌 것이 많아 뺀다
(proc_override name: (identifier) @name (block (_))) @def.method
; 부모를 정한다(문법상 이 셋뿐) — 못 읽은 자리(ERROR) 밑의 부름 ASSERT(x) 가 proc 정의로 잡히지 않게
(source_file (proc_definition name: (identifier) @name) @def.function)
(type_definition (proc_definition name: (identifier) @name) @def.function)
(subtype_definition (proc_definition name: (identifier) @name) @def.function)
(verb_definition name: (identifier) @name) @def.method

; #define
(preproc_def name: (identifier) @name) @def.macro
(preproc_function_def name: (identifier) @name) @def.macro

; #include "code\x.dm"
(preproc_include path: (file_literal) @path) @import

; 변수 타입: var/datum/thing/x · var/mob/M = … · 매개변수 mob/living/L
(var_type root: (identifier) @type name: (identifier) @name) @var
(var_type root: (identifier) @type (var_assignment name: (identifier) @name)) @var
(var_subtype . (identifier) @type name: (identifier) @name) @var
(var_subtype . (identifier) @type (var_assignment name: (identifier) @name)) @var
(inline_var_definition (type (identifier) @type . (identifier) @name .)) @var

; 부름
(call_expression function: (identifier) @name) @call
(call_expression function: (field_expression argument: (_) @recv field: (identifier) @name)) @call
(call_expression function: (search_expression argument: (_) @recv field: (identifier) @name)) @call
(new_expression (type_literal (type) @name)) @new
