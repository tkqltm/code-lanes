; Pascal · Delphi · Free Pascal — unit 이름이 꾸러미, uses 가 가져오기.
; 클래스 · 레코드는 타입으로 적는다 — 형 바꾸기 TFoo(x) 가 부름 꼴이라 클래스를 부를 수 있는 정의로 두면 잘못 잇는다.

; 꾸러미
(unit (moduleName) @name) @package
(program (moduleName) @name) @package
(library (moduleName) @name) @package

; 타입 — class(TBase, IFoo) 의 부모
(declType name: (identifier) @name type: (declClass)) @def.type
(declType name: (identifier) @name type: (declClass parent: (typeref) @base)) @def.type
(declType name: (identifier) @name type: (declIntf)) @def.interface
(declType name: (identifier) @name type: (declIntf parent: (typeref) @base)) @def.interface
;   class helper for X · record helper for X — X 에 붙인 메서드 묶음
(declType name: (identifier) @name type: (declHelper)) @def.type
; 타입 별칭 TFoo = Unit.TFoo; — 부모 자리에 원래 타입. 그 이름을 uses 한 unit 이 다시 내놓는 것을 qual_visible 이 한 번 건너 본다
(declType name: (identifier) @name type: (type (typeref) @base)) @def.type

; 부프로그램 — 몸 있는 것(procedure TFoo.Bar; 는 TFoo 의 메서드) · 몸 없는 선언(interface 절 · 클래스 안 · forward)
; 매개변수 목록을 @args 로(덮어쓰기 고르기 — 묶음 B, C: T 는 이름 수, = 는 기본값). 목록이 없으면 모름
(defProc header: (declProc name: (_) @name args: (declArgs)? @args)) @def.function
(declProc name: (_) @name args: (declArgs)? @args) @def.proto

; 못 읽은 자리(ERROR) — {$IF} 갈래가 문장 · 선언을 가르면 문법이 낱말만 늘어놓는다. 그 낱말 차례에서 정의를 줍는다
;   function TFoo.Bar — 몸 쪽 머리. 이 문법은 깨진 자리의 function 을 이름으로 읽기도 한다
((ERROR (identifier) @_k . (identifier) @owner . (identifier) @name @def.proto) @_e (#match? @_k "^(?i:function|procedure|constructor|destructor)$") (#not-match? @_e "(?im)^\\s*(class\\s+)?(function|procedure|constructor|destructor)\\s+[A-Za-z0-9_]+\\s*[^A-Za-z0-9_.\\s]"))
;   TFoo = class … · TFoo = record …
(ERROR (identifier) @name @def.type . (kEq) . [(kClass) (kRecord) (kInterface)])

; 매개변수 · 변수 · 필드 이름 — 부를 수 없는 정의로 적어 둔다: 콜백 매개변수 Next() 같은 부름을 같은 이름의 저장소 함수로 잇지 않게
(declArg name: (identifier) @name) @def.const
(declVar name: (identifier) @name) @def.const
(declField name: (identifier) @name) @def.const

; 변수 · 매개변수 타입 — x: TFoo 의 x.Bar 를 TFoo 의 메서드로
(declVar name: (identifier) @name type: (type (typeref (identifier) @type))) @var
(declArg name: (identifier) @name type: (type (typeref (identifier) @type))) @var
(declField name: (identifier) @name type: (type (typeref (identifier) @type))) @var

; 부름 — Foo(x) · Obj.Bar(x) · TFoo.Create(x) · 괄호 없는 문장 Foo; · inherited Bar
; 인자 수: 괄호 목록(exprArgs)의 자식 수, 괄호 없는 부름은 이름 노드(자식 없음 = 0)
(exprCall entity: (identifier) @name args: (exprArgs)? @args) @call
(exprCall entity: (exprDot lhs: (_) @recv rhs: (identifier) @name) args: (exprArgs)? @args) @call
(statement . (identifier) @name @args .) @call
; 괄호 없는 메서드 부름 Obj.Count 는 필드 읽기와 꼴이 같다 — 받는 쪽 타입 · 단위에 그 이름의 부를 정의가 있을 때만 이어진다
(exprDot lhs: (_) @recv rhs: (identifier) @name @args) @call
(inherited (kInherited) @recv (identifier) @name) @call

; 가져오기 — uses A, B.C; 는 그 단위 이름을 다 연다. 한정어로는 온 이름(B.C.F)만 쓴다 — 마지막 조각(C.F)은 변수 이름일 수 있다
(declUses (moduleName) @module @alias @import) @open
