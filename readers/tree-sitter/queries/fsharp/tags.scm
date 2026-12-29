; 꾸러미 — namespace A.B (module A.B 는 아래에서 담는 곳)
(namespace name: (long_identifier) @name) @package

; 이 문법은 부모 종류를 다 적은 무늬를 짓는 값이 크다 — 자리로 가려지는 안쪽 부모(declaration_expression · function_or_value_defn)는 `_` 로 둔다
; 정의 — 모듈
(named_module name: (long_identifier) @name) @def.module @listed
; module M = A.B 는 별칭이라 정의가 아니다(아래 가져오기)
((module_defn (identifier) @name) @def.module @listed
  (#not-match? @def.module "\\A[^\\n=]*=[ \\t]*[A-Za-z_][A-Za-z0-9_.']*[ \\t]*\\z"))

; 타입 — type Foo(...) = … · 레코드 · 합 타입 · 인터페이스. 정의 마디는 타입 하나다 — type_definition 은 `type A = … and B = …` 를 통째로 담아, 그것을 달면 A 의 멤버가 B 아래로 간다
(type_definition (anon_type_defn (type_name type_name: (_) @name)) @def.class)
(type_definition (anon_type_defn (type_name type_name: (_) @name) block: (class_inherits_decl block: (simple_type) @base)) @def.class)
(type_definition (anon_type_defn (type_name type_name: (_) @name) block: (interface_implementation (simple_type) @base)) @def.class)
(type_definition (record_type_defn (type_name type_name: (_) @name)) @def.class)
(type_definition (union_type_defn (type_name type_name: (_) @name)) @def.class)
(type_definition (interface_type_defn (type_name type_name: (_) @name)) @def.interface)
(type_definition (enum_type_defn (type_name type_name: (_) @name)) @def.class)
; 약칭(type Foo = int -> string) · delegate — 몸이 없는 타입 이름
(type_definition [(type_abbrev_defn (type_name type_name: (_) @name)) (delegate_type_defn (type_name type_name: (_) @name))] @def.type @listed)
; 몸 없는 타입(`[<Measure>] type m` · 머리와 만들개 사이에 주석이 낀 것)과, 뒤가 깨져 못 읽은 타입의 머리 — 이름만. 풀이가 보면 단위 `m` 이 변수 m 을 타입으로 만든다
; 못 읽은 자리의 `type X with`(덧붙임)는 X 의 정의가 아니라 "=" · 만들개 인자가 바로 이어지는 것만
(type_definition (type_declaration (type_name type_name: (_) @name)) @def.alias)
(ERROR "type" . (type_name type_name: (_) @name) @def.alias . ["=" (primary_constr_args)])
; 합 타입의 경우 · enum 의 원소(찾기에만 나열). `type Step = int` 도 문법은 경우 하나로 읽는다 — | 도 of 도 없으면 약칭이라 거른다
((union_type_cases (union_type_case . (identifier) @name) @def.value) @_c (#match? @_c "\\||\\bof\\b") (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$"))
((enum_type_case . (identifier) @name) @def.value (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$"))
; type Foo with … 는 담는 곳만
(type_definition (type_extension (type_name type_name: (_) @name))) @scope

; 멤버 — member this.M(...) 의 this 는 그 몸 안에서 자기
(member_defn (method_or_prop_defn name: (property_or_ident instance: (identifier) @selfname method: (identifier) @name))) @def.method
(member_defn (method_or_prop_defn name: (property_or_ident . (identifier) @name .))) @def.method
(member_defn (member_signature . (identifier) @name)) @def.method

; 타입 바로 아래 let 함수(and 로 이은 것 · static let 까지)는 그 타입 안에서만 보인다 — 이름만 나열하고 부름은 받지 않는다. 값은 static let 만(다른 언어의 static 필드와 같게 — 인스턴스 필드는 뺀다)
((type_extension_elements (_ (function_declaration_left (identifier) @name)) @def.const @listed) (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$"))
((value_declaration (_ (function_declaration_left (identifier) @name)) @def.const @listed) (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$"))
((value_declaration (_ (value_declaration_left (identifier_pattern) @name)) @def.value) (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$"))

; 모듈 · 스크립트 바로 아래 let 함수만(함수 몸 안의 let 은 밖에서 못 본다)
(named_module (_ (_ (function_declaration_left (identifier) @name)) @def.function))
(module_defn (_ (_ (function_declaration_left (identifier) @name)) @def.function))
(file (_ (_ (function_declaration_left (identifier) @name)) @def.function))

; 밖의 라이브러리를 부르는 선언 — [<DllImport(…)>] extern int Beep(int hz)
(extern_binding name: (identifier) @name) @def.function

; #if … #endif 안에 든 것도 모듈 바로 아래다. [<Obsolete>] 를 단 것은 이름만 보인다 — 새 판(다른 [<AutoOpen>] 모듈의 같은 이름)이 부름을 받는데 옛 것이 앞줄이라 과녁을 빼앗는다
((named_module (preproc_if [(_ (_ (function_declaration_left (identifier) @name))) @def.function (preproc_else (_ (_ (function_declaration_left (identifier) @name))) @def.function)]))
  (#not-match? @def.function "\\A\\s*\\[<[^\\n]*Obsolete"))
((named_module (preproc_if [(_ (_ (function_declaration_left (identifier) @name))) @def.const @listed (preproc_else (_ (_ (function_declaration_left (identifier) @name))) @def.const @listed)]))
  (#match? @def.const "\\A\\s*\\[<[^\\n]*Obsolete"))
((module_defn (preproc_if [(_ (_ (function_declaration_left (identifier) @name))) @def.function (preproc_else (_ (_ (function_declaration_left (identifier) @name))) @def.function)]))
  (#not-match? @def.function "\\A\\s*\\[<[^\\n]*Obsolete"))
((module_defn (preproc_if [(_ (_ (function_declaration_left (identifier) @name))) @def.const @listed (preproc_else (_ (_ (function_declaration_left (identifier) @name))) @def.const @listed)]))
  (#match? @def.const "\\A\\s*\\[<[^\\n]*Obsolete"))
((file (preproc_if [(_ (_ (function_declaration_left (identifier) @name))) @def.function (preproc_else (_ (_ (function_declaration_left (identifier) @name))) @def.function)]))
  (#not-match? @def.function "\\A\\s*\\[<[^\\n]*Obsolete"))
((file (preproc_if [(_ (_ (function_declaration_left (identifier) @name))) @def.const @listed (preproc_else (_ (_ (function_declaration_left (identifier) @name))) @def.const @listed)]))
  (#match? @def.const "\\A\\s*\\[<[^\\n]*Obsolete"))
; #if 때문에 못 읽은 자리(ERROR)가 모듈 바로 아래에 있으면 그 안의 let 함수도 모듈 것
((module_defn (ERROR [(_ (_ (function_declaration_left (identifier) @name))) @def.function (_ (function_declaration_left (identifier) @name)) @def.function (preproc_if (_ (_ (function_declaration_left (identifier) @name))) @def.function)]) @_e) (#match? @_e "^#if"))
((named_module (ERROR [(_ (_ (function_declaration_left (identifier) @name))) @def.function (_ (function_declaration_left (identifier) @name)) @def.function (preproc_if (_ (_ (function_declaration_left (identifier) @name))) @def.function)]) @_e) (#match? @_e "^#if"))

; 값 — 모듈 · 스크립트 바로 아래 let x = 값 (부를 수 있는 것이 아니라 const · 겹따옴표 이름 · 이상한 머리는 뺀다)
((named_module (_ (_ (value_declaration_left (identifier_pattern) @name) body: _ @_b) @def.const @listed)) (#match? @name "^[A-Za-z_][A-Za-z0-9_']*$") (#not-kind? @_b "function_expression" "fun_expression"))
((module_defn (_ (_ (value_declaration_left (identifier_pattern) @name) body: _ @_b) @def.const @listed)) (#match? @name "^[A-Za-z_][A-Za-z0-9_']*$") (#not-kind? @_b "function_expression" "fun_expression"))
((file (_ (_ (value_declaration_left (identifier_pattern) @name) body: _ @_b) @def.const @listed)) (#match? @name "^[A-Za-z_][A-Za-z0-9_']*$") (#not-kind? @_b "function_expression" "fun_expression"))
; let f = function | … · let f = fun x -> … 는 let f x = … 와 같은 함수다. 큰 글자 이름(let Result = function …)은 이름만 — 값의 속성 부름(t.Result x)이 그 함수로 짐작된다
((_ (_ (value_declaration_left (identifier_pattern) @name) body: [(function_expression) (fun_expression)]) @def.function) @_d
  (#in-kind? @_d "named_module" "module_defn" "file") (#match? @name "^[a-z_][A-Za-z0-9_']*$"))
((_ (_ (value_declaration_left (identifier_pattern) @name) body: [(function_expression) (fun_expression)]) @def.const @listed) @_d
  (#in-kind? @_d "named_module" "module_defn" "file") (#match? @name "^[A-Z][A-Za-z0-9_']*$"))
; let a, b = 짝 · let (a, b) = 짝 — 함수 안의 것은 지역 이름이라 바로 위가 모듈 · 스크립트인 것만. `let (Some x), y` 의 Some x 는 이름이 아니라 거른다
((_ (_ (value_declaration_left [(repeat_pattern (identifier_pattern) @name @def.const @listed) (paren_pattern (repeat_pattern (identifier_pattern) @name @def.const @listed))]))) @_d
  (#in-kind? @_d "named_module" "module_defn" "file") (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$"))
; #if … #endif 안에 든 값도 모듈 바로 아래다
((preproc_if [(_ (_ (value_declaration_left (identifier_pattern) @name)) @def.const @listed) (preproc_else (_ (_ (value_declaration_left (identifier_pattern) @name)) @def.const @listed))]) @_d
  (#in-kind? @_d "named_module" "module_defn" "file") (#match? @name "^[A-Za-z_][A-Za-z0-9_']*$"))
; 활성 패턴 let (|Even|Odd|) n = … — 이름 하나하나(찾기에만 나열). 식 자리의 (|Even|Odd|) 는 쓰는 곳이라 let 머리만, 함수 안의 것은 지역 이름이라 뺀다
((_ (_ [(function_declaration_left (_ (active_pattern_op_name) @name @def.value)) (value_declaration_left (_ (_ (_ (active_pattern_op_name) @name @def.value))))])) @_d
  (#in-kind? @_d "named_module" "module_defn" "file" "ERROR") (#match? @name "^[A-Za-z_][A-Za-z0-9_]*$"))

; 파일 전체가 못 읽은 자리(ERROR)인 파일(#if 로 갈린 머리 따위에서 문법이 끝내 포기한 것) — 조각은 그대로 있어 맨 위 것을 줍는다.
; ERROR 글이 namespace · module · open 으로 시작할 때만 파일 뿌리로 본다(함수 몸 안 작은 ERROR 의 지역 let 을 줍지 않게)
; 이름공간(namespace)은 줍지 않는다 — 꾸러미가 생기면 같은 꾸러미의 `type Assert with …` 덧붙임으로 남의 Assert.AreEqual 까지 확정된다(FSharpPlus 시험 파일에서 봄)
((ERROR "module" . (access_modifier)? . (long_identifier) @name) @def.module @listed)
((ERROR "module" . (access_modifier)? . (identifier) @name @def.module @listed . "=" . (_) @_n) @_e (#match? @_e "^(?:\\s+|//[^\\n]*|\\(\\*(?s:.*?)\\*\\)|\\[<[^\\n]*>\\]|#[^\\n]*)*(?:namespace|module|open)\\b") (#not-match? @_n "^[A-Za-z_][A-Za-z0-9_.']*$"))
((ERROR (_ (_ (function_declaration_left (identifier) @name)) @def.function)) @_e (#match? @_e "^(?:\\s+|//[^\\n]*|\\(\\*(?s:.*?)\\*\\)|\\[<[^\\n]*>\\]|#[^\\n]*)*(?:namespace|module|open)\\b"))
((ERROR (_ (function_declaration_left (identifier) @name)) @def.function) @_e (#match? @_e "^(?:\\s+|//[^\\n]*|\\(\\*(?s:.*?)\\*\\)|\\[<[^\\n]*>\\]|#[^\\n]*)*(?:namespace|module|open)\\b"))
; 모듈 중간부터 못 읽은 파일 — 뒤쪽 ERROR 가 let 으로 시작하고 그 안에 들여 쓴 let 함수가 하나도 없으면, 남은 함수 조각은 모두 모듈 것이다(첫 조각은 앞이 잘린 자리라 뺀다)
((file (ERROR (_) . (function_or_value_defn (function_declaration_left (identifier) @name)) @def.function) @_e)
  (#match? @_e "^(?:\\[<[^\\n]*>\\]\\s*)?let\\b") (#not-match? @_e "\\n[ \\t]+(?:let|and)\\s+(?:(?:rec|inline|mutable|private|internal|public)\\s+)*(?:\\(|``|[\\w']+(?:[(<]|[ \\t]+[\\w`'(\\[{?]))"))

; 예외 — exception E of int (타입 이름 자리만 · 몸의 멤버를 품지 않게)
(exception_definition exception_name: (long_identifier) @name @def.type)

; 자동 속성 — member val X = 값
(member_defn "val" (property_or_ident . (identifier) @name .)) @def.const @listed

; 부름 — f x · M.f x · obj.M(x) · x |> f · Foo() (큰 글자 맨 이름은 만들기)
((application_expression . (long_identifier_or_op) @name) @call (#not-match? @name "^[A-Z][A-Za-z0-9_']*$"))
((application_expression . (long_identifier_or_op) @name) @new (#match? @name "^[A-Z][A-Za-z0-9_']*$"))
(application_expression . (dot_expression base: (_) @recv field: (long_identifier_or_op) @name)) @call
((infix_expression (infix_op) @_op . (long_identifier_or_op) @name .) @call (#eq? @_op "|>"))

; 변수 타입 — (x: Foo) · let x = Foo() · let x = new Foo()
(typed_pattern (identifier_pattern) @name (simple_type) @type) @var
((function_or_value_defn (_ . (identifier_pattern) @name) body: (application_expression . (long_identifier_or_op) @type)) @var (#match? @type "^[A-Z][A-Za-z0-9_']*$"))
((function_or_value_defn (_ . (identifier_pattern) @name) body: (prefixed_expression (application_expression . (long_identifier_or_op) @type))) @var (#match? @type "^[A-Z][A-Za-z0-9_']*$"))

; 묶은 이름 — 매개변수 · match 무늬 · 지역 let 이 연 모듈의 같은 이름 함수를 가린다(lang.json hide_scopes). 큰 글자로 시작하는 것은 합 타입의 경우다
((argument_patterns (long_identifier) @name @hide) (#match? @name "^[a-z_][A-Za-z0-9_']*$"))
((identifier_pattern . (long_identifier_or_op) @name) @hide (#not-in-kind? @hide "value_declaration_left") (#match? @name "^[a-z_][A-Za-z0-9_']*$"))
((as_pattern (identifier) @name @hide) (#match? @name "^[a-z_]"))
((type_check_pattern (identifier) @name @hide) (#match? @name "^[a-z_]"))
((for_expression (identifier) @name @hide) (#match? @name "^[a-z_]"))
((declaration_expression (identifier) @name @hide) (#match? @name "^[a-z_]"))
; let f x = … in … 의 f 는 몸이 아니라 뒤에서 보인다. rec 이면 몸에서도
((function_declaration_left . (identifier) @name @hide.out) (#match? @name "^[a-z_]"))
((value_declaration_left . (identifier_pattern . (long_identifier_or_op) @name .) @hide.out) (#match? @name "^[a-z_][A-Za-z0-9_']*$"))
((value_declaration_left . (_ (identifier_pattern . (long_identifier_or_op) @name .) @hide.out)) (#match? @name "^[a-z_][A-Za-z0-9_']*$"))
((value_declaration_left . (paren_pattern (_ (identifier_pattern . (long_identifier_or_op) @name .) @hide.out))) (#match? @name "^[a-z_][A-Za-z0-9_']*$"))
((declaration_expression (function_or_value_defn "rec" (function_declaration_left . (identifier) @name @hide)) in: (_)) (#match? @name "^[a-z_]"))

; 가져오기 — open A.B · module M = A.B · #load "x.fsx"
((import_decl (long_identifier) @module) @import
  (#not-match? @module "^(System|Microsoft)(\\.|$)"))
(module_abbrev (identifier) @alias (long_identifier) @module) @import
((module_defn (identifier) @alias block: [(dot_expression) (long_identifier_or_op)] @module) @import
  (#match? @import "\\A[^\\n=]*=[ \\t]*[A-Za-z_][A-Za-z0-9_.']*[ \\t]*\\z"))
((fsi_directive_decl (string) @path) @import (#match? @import "^#load"))
