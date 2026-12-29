; 정의 — class_name 이 있는 파일은 파일 전체가 그 클래스(담는 곳), extends 가 부모
(source (class_name_statement name: (name) @name)) @def.class
(source (class_name_statement name: (name) @name) (extends_statement (type) @base)) @def.class
(source (class_name_statement name: (name) @name extends: (extends_statement (type) @base))) @def.class
(source (extends_statement (type) @base) (class_name_statement name: (name) @name)) @def.class
(class_definition name: (name) @name) @def.class
(class_definition name: (name) @name extends: (extends_statement (type) @base)) @def.class
(function_definition name: (name) @name) @def.function

; 부름 — 받는 쪽 없는 부름은 자기 클래스 · 부모 것(bare=self). a.b.c() 는 바로 앞 조각 b 를 받는 쪽으로
((call . (identifier) @name) @call (#not-any-of? @name "preload" "load"))
((attribute . (_) @recv . (attribute_call . (identifier) @name)) @call (#not-eq? @name "new"))
((attribute (_) (_) @recv . (attribute_call . (identifier) @name)) @call (#not-eq? @name "new"))
((attribute (identifier) @name . (attribute_call . (identifier) @_n)) @new (#eq? @_n "new"))

; 변수 타입
(variable_statement name: (name) @name type: (type) @type) @var
((variable_statement name: (name) @name value: (attribute (identifier) @type . (attribute_call . (identifier) @_n))) @var (#eq? @_n "new"))
(typed_parameter (identifier) @name type: (type) @type) @var
(typed_default_parameter (identifier) @name type: (type) @type) @var

; 가져오기 — const X = preload("res://x.gd") 는 별칭, 그냥 preload(…) · extends "…" 는 그 파일을 본다(res:// = 프로젝트 뿌리)
((const_statement name: (name) @alias value: (call . (identifier) @_f arguments: (arguments . (string) @path))) @import (#any-of? @_f "preload" "load") (#match? @path "\\.gd[\"']$"))
((variable_statement name: (name) @alias value: (call . (identifier) @_f arguments: (arguments . (string) @path))) @import (#any-of? @_f "preload" "load") (#match? @path "\\.gd[\"']$"))
((call . (identifier) @_f arguments: (arguments . (string) @path @open)) @import (#any-of? @_f "preload" "load") (#match? @path "\\.gd[\"']$"))
(extends_statement (string) @path @open) @import
