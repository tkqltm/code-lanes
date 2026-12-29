; Jsonnet

; 정의 — local f(x) = … · local f = function(x) … · 객체 칸 f(x):: … · f: function(x) …
(bind . (ident) @name . (params)) @def.function
(field (field_name (ident) @name) (params)) @def.method
(field (field_name [(string) (verbatim_string)] @name) (params)) @def.method
(field (field_name (ident) @name) . (visibility) . (function_expr)) @def.method
; 값의 이름(찾기에만 나열 — @def.value): 파일 머리 · 객체의 local x = …. 함수 안의 것은 읽개가 버린다(이름 없는 함수는 lang.json value_block).
; 같은 줄에서 import 를 받은 이름은 별칭이라 나열하지 않는다(다른 언어의 가져오기 별칭과 같다)
(bind (ident) @name) @def.value

; 부름 — f(x) · lib.f(x) · self.f(x) · $.f(x). 두 단 넘는 길은 잡지 않는다
((ident_ref (ident) @name) . (suffix_apply) @call (#not-eq? @name "std"))
; x 가 가져온 별칭이 아니면 잇지 않는다(@recv.type — 값 이름만 보고 짐작하지 않는다. 거의 밖 라이브러리의 하위 객체다)
((ident_ref (ident) @recv.type) . (suffix_index (ident) @name) . (suffix_apply) @call (#not-eq? @recv.type "std"))
([(literal) (dollar)] @recv . (suffix_index (ident) @name) . (suffix_apply) @call (#any-of? @recv "self" "super" "$"))

; 가져오기 — import · importstr · importbin. local x = import … 는 x 를 별칭으로(같은 노드의 두 매치는 join 으로 하나)
(import_expr [(string) (verbatim_string)] @path) @import
(bind . (ident) @alias . (import_expr "import" [(string) (verbatim_string)] @path) @import)
; local g = (import 'x') · (import 'x') + { … } · import 'x' + { … } — 가져온 객체를 넓힌 것도 그 파일의 별칭
(bind . (ident) @alias . (parened (import_expr "import" [(string) (verbatim_string)] @path) @import))
(bind . (ident) @alias . (binary_expr lhs: (parened (import_expr "import" [(string) (verbatim_string)] @path) @import)))
(bind . (ident) @alias . (binary_expr lhs: (import_expr "import" [(string) (verbatim_string)] @path) @import))
