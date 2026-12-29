; 꾸러미 — package a.b.c (끝에 ; 를 붙인 드문 꼴은 이름에 ; 가 섞여 빼었다)
((namespaceStatement) @name @package (#not-match? @name ";"))

; 정의 — 부모 · 구현한 타입은 @base(제네릭 · 앞 꾸러미는 읽개가 뗀다)
(gClass name: (id) @name) @def.class
(gClass name: (id) @name (type) @base) @def.class
(gInterfaceOrStructure name: (id) @name) @def.interface
(gInterfaceOrStructure name: (id) @name (type) @base) @def.interface
(gEnum name: (id) @name) @def.class
(gEnum name: (id) @name (type) @base) @def.class
; enhancement E : T — 몸 안의 받는 쪽 없는 부름은 늘린 타입 T 의 것이기도 해서 T 를 부모로 둔다
(gEnhancement name: (id) @name (type) @base) @def.class
(start (functionDefn . (id) @name) @def.function)
(declaration (functionDefn . (id) @name) @def.method)
(propertyDefn . (id) @name) @def.method

; 부름 — 이 문법은 a.b(x) 를 한 노드로 묶지 않고 머리 · .b · (x) 를 나란한 형제로 둔다
; 받는 쪽 없는 f(x): 머리 이름 바로 뒤가 인자
((id) @name @call . (indirectMemberAccess1 . (arguments)))
; x.f(x) · this.f(x) · Foo.f(x): 머리 바로 뒤 .f, 그 뒤가 인자. a.b.f() 처럼 받는 쪽이 여러 조각이면 노드 하나로 못 잡아 내지 않는다
([(id) (thisSuperExpr)] @recv . (indirectMemberAccess1 (id) @name @call) . (indirectMemberAccess1 . (arguments)))
; 만들기 new Foo(x) · new a.b.Foo<T>(x)
(newExpr (id) @name . (typeArguments)? . (arguments)) @new

; 변수 타입 — var x : Foo · 매개변수 x : Foo · var x = new Foo()
(localVarStatement . (id) @name type: (type) @type) @var
(fieldDefn . (id) @name type: (type) @type) @var
(parameterDeclaration . (id) @name type: (type) @type) @var
(localVarStatement . (id) @name value: (newExpr (id) @type . (typeArguments)? . (arguments))) @var
(fieldDefn . (id) @name value: (newExpr (id) @type . (typeArguments)? . (arguments))) @var

; 가져오기 — uses a.b.C · uses a.b.* · uses a.b.C#f(String) · uses a.b.C#*
; 조각 id 마다 한 매치가 나와 lang.json join 으로 잇는다. # 뒤 이름은 조각이 아니라 고른 이름
(usesStatement "uses" . (id) @module) @import
(usesStatement "." . (id) @module) @import
(usesStatement wildcard: (wildcard) @open) @import
(usesStatement member: (wildcard) @open) @import
(usesStatement member: (id) @item) @import
