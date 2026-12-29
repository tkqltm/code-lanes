; GAP 은 이름공간이 하나(전역)다. 전역 이름을 묶는 꼴만 정의로 읽는다.
; 글로 적은 이름은 글자 · 숫자 · _ · @ 로만 된 것만 — "IsBound." · "[]" · "\\=" 같은 연산 이름은 f(x) 꼴로 부르지 않는다

; InstallGlobalFunction(F, function … end) · InstallGlobalFunction("F", …) — DeclareGlobalFunction("F") 은 이름만 잡아 두는 선언이라
; 정의로 읽지 않는다(.gd 와 .gi 두 곳에 같은 이름이 생겨 부름이 갈리지 않게)
(call function: (identifier) @_f arguments: (argument_list . [(identifier) @name (string (string_content) @name)]) (#eq? @_f "InstallGlobalFunction") (#match? @name "^[A-Za-z_@][A-Za-z_@0-9]*$")) @def.function
; 연산 · 속성 · 성질 · 만들개 · 동의어 · 거르개 — 메서드(InstallMethod)는 여럿이라 정의는 선언한 곳이다
(call function: (identifier) @_f arguments: (argument_list . (string (string_content) @name)) (#match? @_f "^Declare(Operation|OperationKernel|Attribute|AttributeKernel|AttributeSuppCT|Property|PropertyKernel|PropertySuppCT|Constructor|ConstructorKernel|TagBasedOperation|Synonym|SynonymAttr|ObsoleteSynonym|Filter)$") (#match? @name "^[A-Za-z_@][A-Za-z_@0-9]*$")) @def.function
; 범주 · 표현 — 부를 수 있는 거르개이면서 타입 노릇을 한다
(call function: (identifier) @_f arguments: (argument_list . (string (string_content) @name)) (#match? @_f "^Declare(Category|CategoryKernel|Representation|RepresentationKernel)$") (#match? @name "^[A-Za-z_@][A-Za-z_@0-9]*$")) @def.class
; 전역 값
(call function: (identifier) @_f arguments: (argument_list . (string (string_content) @name)) (#match? @_f "^(DeclareGlobalVariable|DeclareInfoClass|BindConstant)$") (#match? @name "^[A-Za-z_@][A-Za-z_@0-9]*$")) @def.const @listed
; BindGlobal("F", function … end) · BindGlobal("F", G)(다른 함수의 새 이름) 은 함수, 그 밖의 값은 상수. 값은 마지막 인자(사이 주석을 건너려고)
(call function: (identifier) @_f arguments: (argument_list . (string (string_content) @name) [(function) (atomic_function) (lambda) (identifier)] .) (#match? @_f "^(BindGlobal|BIND_GLOBAL)$") (#match? @name "^[A-Za-z_@][A-Za-z_@0-9]*$")) @def.function
(call function: (identifier) @_f arguments: (argument_list . (string (string_content) @name) (_) @_v .) (#match? @_f "^(BindGlobal|BIND_GLOBAL)$") (#match? @name "^[A-Za-z_@][A-Za-z_@0-9]*$") (#not-match? @_v "^(atomic\\s+)?function[\\s(]|^[A-Za-z_@0-9]+\\s*->|^\\{[^}]*\\}\\s*->|^[A-Za-z_@][A-Za-z_@0-9]*$|^#")) @def.const @listed
(call function: (identifier) @_f arguments: (argument_list . (string (string_content) @name) (bool) .) (#match? @_f "^(BindGlobal|BIND_GLOBAL)$") (#match? @name "^[A-Za-z_@][A-Za-z_@0-9]*$")) @def.const @listed
; 파일 맨 위 F := function … end;
(source_file (assignment_statement left: (identifier) @name right: [(function) (atomic_function) (lambda)]) @def.function)
; 파일 맨 위 R.F := function … end; · R.S.F := … — 전역 레코드 칸에 담은 함수. 담는 곳은 바로 앞 레코드 이름
(source_file (assignment_statement left: (record_selector variable: [(identifier) @owner (record_selector selector: (identifier) @owner)] selector: (identifier) @name) right: [(function) (atomic_function) (lambda)]) @def.method)

; 가져오기 — 파일을 읽어 그 안 전역 이름을 만든다. ReadLib 은 lib/, ReadGrp 은 grp/, ReadGapRoot 는 뿌리, Read 는 지금 폴더 기준
(call function: (identifier) @_f arguments: (argument_list . (string (string_content) @path) .) (#match? @_f "^(Read|ReadLib|RereadLib|ReadGapRoot|ReadGrp)$")) @import

; 부름 — f(x). r.f(x) · r!.f(x) 같은 레코드 칸 함수는 받는 쪽 값을 몰라 잡지 않는다
(call function: (identifier) @name) @call
