; VBA(.bas 표준 모듈 · .cls 클래스 모듈 · .frm 폼) — 가져오기 글이 없다. 이름은 큰 · 작은 글자를 가리지 않는다.
; 파일 이름표 Attribute VB_Name = "X" 가 모듈 · 클래스 이름이고 파일 전체가 그 안에 든다(뿌리 노드를 정의 노드로).
; 문법이 파일 전체를 못 읽으면 뿌리가 ERROR 다 — 그때도 뿌리 바로 밑의 VB_Name 을 쓴다.

; 표준 모듈(.bas) — 안의 Public 프로시저는 받는 쪽 없이 어디서나 부른다
(source_file (attribute_statement name: (dotted_name) @_n value: (literal (string_literal) @name)) (#eq? @_n "VB_Name")) @def.module @listed
(ERROR . (attribute_statement name: (dotted_name) @_n value: (literal (string_literal) @name)) (#eq? @_n "VB_Name")) @def.module @listed
; 클래스 모듈(VERSION 1.0 CLASS 머리) · 폼(.frm 머리 VERSION 5.00 Begin … End 는 못 읽어 ERROR — VB_Creatable 같은 클래스 이름표로 가린다).
; 같은 뿌리에 모듈 · 클래스가 함께 잡히면 클래스가 남는다
(source_file (class_header) (attribute_statement name: (dotted_name) @_n value: (literal (string_literal) @name)) (#eq? @_n "VB_Name")) @def.class
(ERROR (class_header) (attribute_statement name: (dotted_name) @_n value: (literal (string_literal) @name)) (#eq? @_n "VB_Name")) @def.class
(source_file (attribute_statement name: (dotted_name) @_n value: (literal (string_literal) @name)) (attribute_statement name: (dotted_name) @_m) (#eq? @_n "VB_Name") (#match? @_m "^VB_(Creatable|PredeclaredId|Exposed|GlobalNameSpace)$")) @def.class
(ERROR (attribute_statement name: (dotted_name) @_n value: (literal (string_literal) @name)) (attribute_statement name: (dotted_name) @_m) (#eq? @_n "VB_Name") (#match? @_m "^VB_(Creatable|PredeclaredId|Exposed|GlobalNameSpace)$")) @def.class

; 프로시저 — 꾸밈말 없음 · Public · Friend 는 밖에서 부르는 것, Private 는 메서드로 적어 다른 파일의 받는 쪽 없는 부름이 닿지 않게
(sub_declaration . ["Sub" "Static"] name: (identifier) @name) @def.function
(function_declaration . ["Function" "Static"] name: (identifier) @name) @def.function
(property_declaration . ["Property" "Static"] name: (identifier) @name) @def.function
(declare_statement . "Declare" name: (identifier) @name) @def.function
(sub_declaration . (access_modifier) @_a name: (identifier) @name (#not-match? @_a "^[Pp][Rr][Ii][Vv][Aa][Tt][Ee]$")) @def.function
(function_declaration . (access_modifier) @_a name: (identifier) @name (#not-match? @_a "^[Pp][Rr][Ii][Vv][Aa][Tt][Ee]$")) @def.function
(property_declaration . (access_modifier) @_a name: (identifier) @name (#not-match? @_a "^[Pp][Rr][Ii][Vv][Aa][Tt][Ee]$")) @def.function
(declare_statement . (access_modifier) @_a name: (identifier) @name (#not-match? @_a "^[Pp][Rr][Ii][Vv][Aa][Tt][Ee]$")) @def.function
(sub_declaration . (access_modifier) @_a name: (identifier) @name (#match? @_a "^[Pp][Rr][Ii][Vv][Aa][Tt][Ee]$")) @def.method
(function_declaration . (access_modifier) @_a name: (identifier) @name (#match? @_a "^[Pp][Rr][Ii][Vv][Aa][Tt][Ee]$")) @def.method
(property_declaration . (access_modifier) @_a name: (identifier) @name (#match? @_a "^[Pp][Rr][Ii][Vv][Aa][Tt][Ee]$")) @def.method
(declare_statement . (access_modifier) @_a name: (identifier) @name (#match? @_a "^[Pp][Rr][Ii][Vv][Aa][Tt][Ee]$")) @def.method

; 사용자 타입 · 열거
(type_declaration name: (identifier) @name) @def.type
(enum_declaration name: (identifier) @name) @def.type
(enum_member name: (identifier) @name) @def.const

; 상수 · 변수 · 매개변수 — 부를 수 없는 정의로 적어 배열 색인 a(i) · 필드 읽기가 다른 파일의 같은 이름 함수로 가지 않게
(const_declarator name: (identifier) @name) @def.const @listed
(variable_declarator name: (identifier) @name) @def.const
(parameter name: (identifier) @name) @def.const
; 문법이 못 읽은 자리(ERROR) 안에는 꾸밈말(access_modifier 또는 맨 낱말 Public · Private · Friend) · 낱말 · 이름만 남는다 — 정의 노드는 이름 노드 자신(뿌리 ERROR 를 정의로 잡으면 모듈 · 클래스 밖으로 나간다)
; 모듈 맨 위 Public · Private 변수(x As T) · Event 이름 · WithEvents 변수
(ERROR [(access_modifier) "Public" "Private" "Friend"] . (identifier) @name @def.const . "As")
(ERROR [(access_modifier) "Public" "Private" "Friend"] . (identifier) @_k . (identifier) @name @def.const (#match? @_k "^(?i:event|withevents)$"))
; 프로시저 머리만 남은 것(Public Function Foo(…) — 몸은 못 읽음). 꾸밈말이 바로 앞에 있는 것만(Exit Function 뒤 이름을 잡지 않게)
(ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . ["Function" "Sub"] . (identifier) @name @def.function (#not-match? @_a "^(?i:private)$"))
(ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . "Property" . ["Get" "Let" "Set"] . (identifier) @name @def.function (#not-match? @_a "^(?i:private)$"))
(ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . ["Function" "Sub"] . (identifier) @name @def.method (#match? @_a "^(?i:private)$"))
(ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . "Property" . ["Get" "Let" "Set"] . (identifier) @name @def.method (#match? @_a "^(?i:private)$"))
(ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . ["Function" "Sub"] . (index_expression object: (identifier) @name @def.function) (#not-match? @_a "^(?i:private)$"))
(ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . ["Function" "Sub"] . (index_expression object: (identifier) @name @def.method) (#match? @_a "^(?i:private)$"))
; 머리가 "Public Function" 만 든 작은 ERROR 로 끊기고 이름(인자)이 바로 뒤 문장으로 읽힌 것 — ERROR 가 Function · Sub 로 끝날 때만
; (이름까지 ERROR 에 든 Function Foo() As T 의 T 를 이름으로 잡지 않게).
; Property 는 ERROR 글이 Property Get · Let · Set 으로 끝날 때만 — 끝 닻(.)은 이름 없는 낱말을 건너뛰어 Property Get Object() As IUnknown 의
; IUnknown(타입)을 잡는다(Object 가 낱말 노드라). 이 꼴로 표본에서 22 개를 더 잡았다(12-14, 모두 그 줄의 Property 이름 — 스크립트 대조).
; 같은 이름 클래스 사본 가운데 이 머리만 못 읽던 사본(stdVBA tests/lib/Test.cls:89 FullTest)이 빠져 다른 사본 하나로 실선이 그어지던 것을 막는다
(_ (ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . ["Function" "Sub"] .) . (call_statement target: [(identifier) @name @def.function (index_expression object: (identifier) @name @def.function)]) (#not-match? @_a "^(?i:private)$"))
(_ (ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . ["Function" "Sub"] .) . (call_statement target: [(identifier) @name @def.method (index_expression object: (identifier) @name @def.method)]) (#match? @_a "^(?i:private)$"))
(_ (ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . "Property" . ["Get" "Let" "Set"]) @_e . (call_statement target: [(identifier) @name @def.function (index_expression object: (identifier) @name @def.function)]) (#match? @_e "(?i)property[ \\t]+(get|let|set)$") (#not-match? @_a "^(?i:private)$"))
(_ (ERROR [(access_modifier) "Public" "Private" "Friend"] @_a . "Property" . ["Get" "Let" "Set"]) @_e . (call_statement target: [(identifier) @name @def.method (index_expression object: (identifier) @name @def.method)]) (#match? @_e "(?i)property[ \\t]+(get|let|set)$") (#match? @_a "^(?i:private)$"))

; 변수 · 매개변수 · 필드 타입 — Dim x As Foo · x As New Foo 의 x.M 을 Foo 의 메서드로
(variable_declarator name: (identifier) @name (as_clause type: (type_expression (dotted_name) @type))) @var
(parameter name: (identifier) @name (as_clause type: (type_expression (dotted_name) @type))) @var
; Dim x As Object · ByVal x As Object(늦은 묶기 — 무엇이든 담는다): 이름 하나를 두 타입(Object · 제 이름)으로 적는다. extract 는 한 파일에서
; 타입이 둘인 이름을 버리니(lang.json 에 type_imports 가 꺼져 있을 때) x 는 이 파일에서 늘 타입을 모르는 변수가 된다 — 변수 타입이 파일 단위라
; 다른 프로시저의 x As IFoo 가 이 프로시저의 x.M 을 IFoo 실선으로 잇던 것을 막는다(12-14 stdVBA stdWebSocket.cls:499 listener.Run → stdICallable).
; Object 하나만 적으면 저장소 밖 타입으로 보고 x.M 을 아예 안 잇는다 — 전처럼 짐작(unique-method · ambiguous)으로 가게 둘로 적는다.
; 이 줄들은 이름을 버리게만 하므로 잘못 걸려도 실선이 늘지 않는다(맞는 줄을 잃을 뿐)
(variable_declarator name: (identifier) @name (as_clause type: (type_expression (builtin_type) @type)) (#match? @type "^(?i:object)$")) @var
(variable_declarator name: (identifier) @name @type (as_clause type: (type_expression (builtin_type) @_t)) (#match? @_t "^(?i:object)$")) @var
(parameter name: (identifier) @name (as_clause type: (type_expression (builtin_type) @type)) (#match? @type "^(?i:object)$")) @var
(parameter name: (identifier) @name @type (as_clause type: (type_expression (builtin_type) @_t)) (#match? @_t "^(?i:object)$")) @var
; 문법이 못 읽은 자리(모듈 맨 위 Public x As Object · 못 읽은 프로시저 안 Dim)에서는 Object 가 이름 없는 낱말이다
(ERROR (identifier) @name . "As" . "Object" @type) @var
(ERROR (identifier) @name @type . "As" . "Object") @var
(ERROR [(access_modifier) "Public" "Private" "Friend"] . (identifier) @name . "As" . (identifier) @type) @var
(ERROR [(access_modifier) "Public" "Private" "Friend"] . (identifier) @_k . (identifier) @name . "As" . (identifier) @type (#match? @_k "^(?i:withevents)$")) @var
; 문법이 못 읽은 프로시저 머리 · 몸 안의 매개변수 · Dim(ByVal x As Foo) — ERROR 안에 이름 · As · 타입 낱말만 남는다
(ERROR (identifier) @name . "As" . (identifier) @type) @var
; 매개변수가 "ByVal x As" 만 든 작은 ERROR 로 끊기고 타입 이름이 바로 뒤에 오는 것(As 가 낱말로 읽히기도 한다)
((_ (ERROR (identifier) @name .) @_e . (identifier) @type) @var (#match? @_e "(?i)[ \\t]as$"))
((_ (ERROR (identifier) @name . (identifier) @_as .) . (identifier) @type) @var (#match? @_as "^(?i:as)$"))

; 부름 — Foo a, b · Call Foo(a) · Foo(a)(배열 색인과 꼴이 같다) · obj.M a · obj.M(a) · obj.Prop(속성 프로시저 부름)
; Me.X 는 잡지 않는다 — 이 클래스 것뿐이라(VBA 에는 물려받기가 없다) 다른 파일 줄이 아니고, 이 파일에 정의가 없으면(문법이 못 읽은 정의 · Public 필드)
; 다른 클래스로 짐작하게 된다. Me.Client.X 는 잡는다(Me 를 떼고 필드 Client 의 타입으로)
; 인자 없는 문장 r.Send 는 문법이 "r 을 .Send 인자로 부름" 으로 읽는다 — 빈칸 없이 붙은 것은 r 을 부름으로 보지 않고 받는 쪽 r 의 Send 로(With 안 MsgBox .Name 은 MsgBox 부름)
((call_statement target: (identifier) @name) @call @_s (#not-match? @_s "^[A-Za-z_][A-Za-z0-9_]*[.]"))
((call_statement target: (identifier) @recv (argument_list . (member_access_expression !object member: (identifier) @name) .)) @call @_s (#match? @_s "^[A-Za-z_][A-Za-z0-9_]*[.]") (#not-match? @recv "^(?i:err|debug|application|vba|excel|word|office|access|outlook|powerpoint|thisworkbook|thisdocument|activeworkbook|activesheet|activecell|activedocument|activewindow|activepresentation|selection|workbooks|worksheets|sheets|documents|strings|interaction|information|conversion|datetime|filesystem|math)([.(]|$)") (#not-match? @recv "^(?i:me)$"))
(index_expression object: (identifier) @name) @call
; 한 줄 If … Then a.F 처럼 문법이 못 읽은 자리에서 낱말이 받는 쪽으로 붙은 것(첫 괄호 앞에 빈칸 · := 가 든 것, 닫는 괄호 뒤 빈칸과 낱말이 오는 것)은 잡지 않는다
((member_access_expression object: [(identifier) (member_access_expression) (index_expression)] @recv member: (identifier) @name) @call @_m (#not-match? @recv "^(?i:err|debug|application|vba|excel|word|office|access|outlook|powerpoint|thisworkbook|thisdocument|activeworkbook|activesheet|activecell|activedocument|activewindow|activepresentation|selection|workbooks|worksheets|sheets|documents|strings|interaction|information|conversion|datetime|filesystem|math)([.(]|$)") (#not-match? @recv "^(?i:me)$") (#not-match? @_m "^[^(]*([ \\t]|:=)|[)][ \\t]+[A-Za-z]"))
; 내장 개체(Err.Raise · Debug.Print · Application.Run …)는 저장소에 그 이름 모듈 · 클래스가 있을 때만 — 이름 하나뿐인 다른 메서드로 짐작하지 않는다
(member_access_expression object: (identifier) @recv.type member: (identifier) @name (#match? @recv.type "^(?i:err|debug|application|vba|excel|word|office|access|outlook|powerpoint|thisworkbook|thisdocument|activeworkbook|activesheet|activecell|activedocument|activewindow|activepresentation|selection|workbooks|worksheets|sheets|documents|strings|interaction|information|conversion|datetime|filesystem|math)$")) @call

; 만들기 — New Foo · As New Foo
(new_expression (type_expression (dotted_name) @name)) @new
(as_clause "New" type: (type_expression (dotted_name) @name)) @new
