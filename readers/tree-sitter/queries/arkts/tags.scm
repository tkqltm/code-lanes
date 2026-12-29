; ArkTS — TypeScript 질의(queries/typescript/tags.scm)를 옮기고 ArkTS 것(struct · UI 부품 · import lazy · 앞 점 속성)을 더했다.

; 정의
(function_declaration name: (identifier) @name) @def.function
(generator_function_declaration name: (identifier) @name) @def.function
(method_definition name: [(property_identifier) (private_property_identifier)] @name) @def.method
(variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)]) @def.function
; memo(() => …) · React.memo(function …) · useCallback(() => …) 같은 감싼 함수 — 부름 이름이 받은 함수를 그대로 함수 값으로 돌려주는 감싸개 목록에 있을 때만.
; items.reduce((a, b) => …) · Array.from(…, () => …) · p.then(() => …) 처럼 값을 받는 변수는 정의가 아니다(목록 밖 이름은 감싼 함수여도 못 잡는다 — 저장소 안에서 직접 만든 감싸개 등)
(variable_declarator name: (identifier) @name value: (_ function: (identifier) @_w arguments: (_ [(arrow_function) (function_expression)])) (#match? @_w "^(memo|forwardRef|useCallback|observer|debounce|throttle|memoize[0-9]*|once|lazy|createSelector|createAsyncThunk|cached|curry|wrap|bind)$")) @def.function
(variable_declarator name: (identifier) @name value: (_ function: (_ property: (_) @_w) arguments: (_ [(arrow_function) (function_expression)])) (#match? @_w "^(memo|forwardRef|useCallback|observer|debounce|throttle|memoize[0-9]*|once|lazy|createSelector|createAsyncThunk|cached|curry|wrap|bind)$")) @def.function
; Object.assign(() => …, { … }) · Object.assign(function …, { … }) — 첫 인자가 함수면 그 함수에 속성을 붙여 그대로 돌려준다. 첫 인자가 객체이거나 둘째 이후 인자가 함수면 값이다
(variable_declarator name: (identifier) @name value: (_ function: (_ object: (identifier) @_o property: (_) @_p) arguments: (_ . [(arrow_function) (function_expression)])) (#eq? @_o "Object") (#eq? @_p "assign")) @def.function
; 파일 맨 위 const api = { get: () => … } — 객체가 담는 곳(타입), 안의 함수는 그 메서드. 함수 안 · 인자 자리 객체는 정의가 아니다
(program (lexical_declaration (variable_declarator name: (identifier) @name value: (object)) @def.type))
(program (variable_declaration (variable_declarator name: (identifier) @name value: (object)) @def.type))
(program (export_statement declaration: (lexical_declaration (variable_declarator name: (identifier) @name value: (object)) @def.type)))
(program (lexical_declaration (variable_declarator value: (object (pair key: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.function))))
(program (variable_declaration (variable_declarator value: (object (pair key: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.function))))
(program (export_statement declaration: (lexical_declaration (variable_declarator value: (object (pair key: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.function)))))
; module.exports = { f: () => … } — 내보낸 함수(받는 쪽 없이 가져와 부른다)
(program (expression_statement (assignment_expression left: (member_expression) right: (object (pair key: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.function))))
(assignment_expression left: (_ property: (property_identifier) @name) right: [(arrow_function) (function_expression)]) @def.function
; 자기 클래스 이름을 돌려주는 메서드(`static getInstance(): Foo` · `add(): Foo`)만 반환형(@ret)을 담는다(lang.json return_type — 부름 결과를 거치는 받는 쪽
; `Foo.getInstance().run()` 을 앞 부름의 반환형으로 푼다). 반환형이 그 클래스 이름과 같을 때만이라 읽개가 이 파일 안 그 클래스로 풀어 가져온 타입 · 같은 폴더 타입과 헷갈리지 않는다.
; 같은 메서드를 아래 일반 패턴도 잡는데, 정의 합치기가 종류 순(Function 이 Method 보다 앞)으로 앞 것을 남기므로 @ret 를 단 이쪽이 @def.function 으로 남는다(클래스 안이라 Method 가 된다)
(class_declaration name: (type_identifier) @_cls body: (class_body (method_definition name: [(property_identifier) (private_property_identifier)] @name return_type: (type_annotation [(type_identifier) @ret (generic_type name: (type_identifier) @ret)])) @def.function) (#eq? @ret @_cls))
(class_declaration name: (type_identifier) @name) @def.class
(class_declaration name: (type_identifier) @name (class_heritage (extends_clause value: (_) @base))) @def.class
(abstract_class_declaration name: (type_identifier) @name) @def.class
(abstract_class_declaration name: (type_identifier) @name (class_heritage (extends_clause value: (_) @base))) @def.class
(interface_declaration name: (type_identifier) @name) @def.interface
(public_field_definition name: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.method
(internal_module name: (identifier) @name) @def.module

; 만든 값 · 타입을 적은 값(lang.json new_assign) — ArkTS 는 변수의 타입이 선언에서 정해지고 그 뒤 바뀌지 않는다. `const x = new Foo()` 뿐 아니라 `let x: Foo = …` · `x as Foo` ·
; 매개변수 `(x: Foo)` 도 적힌 타입이 곧 정적 타입이다. `Foo | null` · `Foo | undefined` 는 메서드를 부를 수 있는 쪽이 Foo 하나뿐이라 Foo 로 본다(다른 유니온 · 배열은 적지 않는다).
; 타입 이름은 가져온 파일의 맨 위 클래스로만 풀린다 — 밖 꾸러미의 같은 이름 클래스로 가지 않는다.
; 매개변수는 몸이 있는 함수의 것만이다 — 함수 타입 `done: (x: Foo) => void` 속의 x 는 이 함수의 변수가 아니다
(variable_declarator name: (identifier) @name !type value: (new_expression constructor: [(identifier) (member_expression)] @type)) @made
(variable_declarator name: (identifier) @name !type value: (as_expression [(type_identifier) @type (generic_type name: (type_identifier) @type)] .)) @made
(variable_declarator name: (identifier) @name type: (type_annotation [(type_identifier) @type (nested_type_identifier) @type (generic_type name: (type_identifier) @type) (union_type . (type_identifier) @type . (literal_type [(null) (undefined)]) .)])) @made
; 함수는 몸(body)이 있는 것으로 안다. 이 파일의 `_` 는 노드 종류를 늘어놓는 대신 적은 것이다 — 종류를 다 적으면 질의를 짓는 일이 절반 늘어 작은 저장소에서 읽는 시간을 먹는다. 다만 `_` 로 시작하는 꼴은 모든 노드에서 맞춰 보니 이것 하나만 둔다
(_ parameters: (formal_parameters (_ pattern: (identifier) @name type: (type_annotation [(type_identifier) @type (nested_type_identifier) @type (generic_type name: (type_identifier) @type) (union_type . (type_identifier) @type . (literal_type [(null) (undefined)]) .)])) @made) body: (_))
; 파일 맨 위 변수 · 가져온 이름은 만든 값으로 보지 않는다(@bound.file) — 읽개는 이름이 보이는 블록을 가리지 않아, 끝난 콜백 · 블록 안의 같은 이름이 그 뒤 부름의 타입이 된다
(program (_ (variable_declarator name: (_) @bound.file)))
(program (export_statement (_ (variable_declarator name: (_) @bound.file))))
(import_specifier !alias name: (identifier) @bound.file)
(import_specifier alias: (identifier) @bound.file)
(import_clause (identifier) @bound.file)
; 변수 이름을 정하는 모든 자리 — 같은 함수 안에서 하나라도 타입을 모르는 자리가 있으면 그 이름은 타입이 없다(콜백 매개변수가 같은 이름을 가린 것)
(variable_declarator name: (_) @bound)
(formal_parameters) @bound
(arrow_function parameter: (identifier) @bound)
(for_in_statement left: (_) @bound)
(catch_clause parameter: (_) @bound)

; 필드 타입(lang.json field_types) — `private x: Foo` · `@State x: Foo = …` · `x = new Foo()` · `x?: Foo` · `x: Foo | null` · `constructor(private x: Foo)`. 정적 타입이라 뒤의 대입(this.x = …)은 보지 않는다
(class_body (_ name: (_) @name type: (type_annotation [(type_identifier) @type (nested_type_identifier) @type (generic_type name: (type_identifier) @type) (union_type . (type_identifier) @type . (literal_type [(null) (undefined)]) .)])) @field)
(struct_body (_ name: (_) @name type: (type_annotation [(type_identifier) @type (nested_type_identifier) @type (generic_type name: (type_identifier) @type) (union_type . (type_identifier) @type . (literal_type [(null) (undefined)]) .)])) @field)
(class_body (_ name: (_) @name !type value: (new_expression constructor: (_) @type)) @field)
(struct_body (_ name: (_) @name !type value: (new_expression constructor: (_) @type)) @field)
(public_field_definition name: (_) @name) @field.bound
(required_parameter (accessibility_modifier) pattern: (identifier) @name type: (type_annotation [(type_identifier) @type (nested_type_identifier) @type (generic_type name: (type_identifier) @type) (union_type . (type_identifier) @type . (literal_type [(null) (undefined)]) .)])) @field
(required_parameter (accessibility_modifier) pattern: (identifier) @name) @field.bound

; 부름
(call_expression function: (identifier) @name) @call
(call_expression function: (member_expression object: (_) @recv property: (property_identifier) @name)) @call
(new_expression constructor: (identifier) @name) @new
(new_expression constructor: (member_expression object: (_) @recv property: (property_identifier) @name)) @new
; 함수를 값으로 넘김(onClick={f} · arr.map(f)) — 가져온 함수 이름일 때만 이어진다
(arguments (identifier) @name) @call

; 가져오기
; import './x' 처럼 이름 없이 들여오는 것도 그 파일에 기댄다(받는 쪽 이름은 묶지 않는다)
(import_statement source: (string) @path) @import
(import_statement (import_clause (identifier) @alias) source: (string) @path) @import
(import_statement (import_clause (namespace_import (identifier) @alias)) source: (string) @path) @import
(import_statement (import_clause (named_imports (import_specifier name: (_) @item !alias))) source: (string) @path) @import
(import_statement (import_clause (named_imports (import_specifier alias: (identifier) @item))) source: (string) @path) @import
(export_statement (export_clause (export_specifier name: (_) @item)) source: (string) @path) @import
(export_statement "*" @open source: (string) @path) @import
(variable_declarator name: (identifier) @alias value: (call_expression function: (identifier) @_r arguments: (arguments (string) @path)) (#eq? @_r "require")) @import
(variable_declarator name: (object_pattern (shorthand_property_identifier_pattern) @item) value: (call_expression function: (identifier) @_r arguments: (arguments (string) @path)) (#eq? @_r "require")) @import
(call_expression function: (import) arguments: (arguments (string) @path)) @import
; const { f } = await import('./m') — 고른 이름
(variable_declarator name: (object_pattern (shorthand_property_identifier_pattern) @item) value: (await_expression (call_expression function: (import) arguments: (arguments (string) @path)))) @import

; ── ArkTS 에만 있는 것 ──
; 정의 — struct(UI 부품) · @interface(주석 선언) · enum · type
(struct_declaration name: (type_identifier) @name) @def.class
(annotation_declaration name: (type_identifier) @name) @def.interface
(enum_declaration name: (identifier) @name) @def.type
(type_alias_declaration name: (type_identifier) @name) @def.type

; 부름 — build() 안 UI 부품. 뒤에 { … } 가 붙은 꼴(Child() { … })
(arkui_component_expression function: (identifier) @name !property) @call
(arkui_component_expression function: (identifier) @recv property: (property_identifier) @name) @call

; 앞 점 속성(.fontSize(1) — @Extend · @Styles · stateStyles 몸)은 부품의 속성이지 이름만으로 부른 함수가 아니다.
; 받는 쪽을 모르는 값(그 식 전체)으로 덮어, 같은 이름의 가져온 함수로 잇지 않는다.
((leading_dot_expression expression: (call_expression function: (identifier) @name) @call) @recv)

; 가져오기 — import lazy { X } from './x' (몸이 lazy_import_statement 안에 든다)
(import_statement (lazy_import_statement source: (string) @path)) @import
(import_statement (lazy_import_statement (import_clause (identifier) @alias) source: (string) @path)) @import
(import_statement (lazy_import_statement (import_clause (namespace_import (identifier) @alias)) source: (string) @path)) @import
(import_statement (lazy_import_statement (import_clause (named_imports (import_specifier name: (_) @item !alias))) source: (string) @path)) @import
(import_statement (lazy_import_statement (import_clause (named_imports (import_specifier alias: (identifier) @item))) source: (string) @path)) @import
; export * as ns from './x'
(export_statement (namespace_export) source: (string) @path) @import

; HarmonyOS SDK 모듈(@kit.… · @ohos.… — 점이 붙는 것. @ohos/axios 같은 꾸러미는 아니다)에서 고른 이름은 저장소 밖 이름이다.
; 받는 쪽 이름으로도 묶어, `Want.create()` 가 저장소의 같은 이름 class Want 로 가지 않게 한다.
((import_statement (import_clause (named_imports (import_specifier name: (identifier) @alias !alias))) source: (string) @path) @import
  (#match? @path "^[\"']@(kit|ohos|system|hms)[.]"))
((import_statement (import_clause (named_imports (import_specifier alias: (identifier) @alias))) source: (string) @path) @import
  (#match? @path "^[\"']@(kit|ohos|system|hms)[.]"))
