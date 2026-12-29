; 정의
(function_declaration name: (identifier) @name) @def.function
(generator_function_declaration name: (identifier) @name) @def.function
(method_definition name: [(property_identifier) (private_property_identifier)] @name) @def.method
(variable_declarator name: (identifier) @name value: [(arrow_function) (function_expression)]) @def.function
; const f = (function () … ) — 괄호만 씌운 함수다. 바로 부른 것(`(() => …)()`)은 값이라 아니다
(variable_declarator name: (identifier) @name value: (parenthesized_expression [(arrow_function) (function_expression)])) @def.function
; memo(() => …) · React.memo(function …) · useCallback(() => …) 같은 감싼 함수 — 부름 이름이 받은 함수를 그대로 함수 값으로 돌려주는 감싸개 목록에 있을 때만.
; items.reduce((a, b) => …) · Array.from(…, () => …) · p.then(() => …) 처럼 값을 받는 변수는 정의가 아니다(목록 밖 이름은 감싼 함수여도 못 잡는다 — 저장소 안에서 직접 만든 감싸개 등)
(variable_declarator name: (identifier) @name value: (call_expression function: (identifier) @_w arguments: (arguments [(arrow_function) (function_expression)])) (#match? @_w "^(memo|forwardRef|useCallback|observer|debounce|throttle|memoize[0-9]*|once|lazy|createSelector|createAsyncThunk|cached|curry|wrap|bind)$")) @def.function
(variable_declarator name: (identifier) @name value: (call_expression function: (member_expression property: (property_identifier) @_w) arguments: (arguments [(arrow_function) (function_expression)])) (#match? @_w "^(memo|forwardRef|useCallback|observer|debounce|throttle|memoize[0-9]*|once|lazy|createSelector|createAsyncThunk|cached|curry|wrap|bind)$")) @def.function
; Object.assign(() => …, { … }) · Object.assign(function …, { … }) — 첫 인자가 함수면 그 함수에 속성을 붙여 그대로 돌려준다. 첫 인자가 객체이거나 둘째 이후 인자가 함수면 값이다
(variable_declarator name: (identifier) @name value: (call_expression function: (member_expression object: (identifier) @_o property: (property_identifier) @_p) arguments: (arguments . [(arrow_function) (function_expression)])) (#eq? @_o "Object") (#eq? @_p "assign")) @def.function
; 파일 맨 위 const api = { get: () => … } — 객체가 담는 곳(타입), 안의 함수는 그 메서드. 함수 안 · 인자 자리 객체는 정의가 아니다
(program (lexical_declaration (variable_declarator name: (identifier) @name value: (object)) @def.type))
(program (variable_declaration (variable_declarator name: (identifier) @name value: (object)) @def.type))
(program (export_statement declaration: (lexical_declaration (variable_declarator name: (identifier) @name value: (object)) @def.type)))
(program (lexical_declaration (variable_declarator value: (object (pair key: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.function))))
(program (variable_declaration (variable_declarator value: (object (pair key: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.function))))
(program (export_statement declaration: (lexical_declaration (variable_declarator value: (object (pair key: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.function)))))
; module.exports = { f: () => … } — 내보낸 함수(받는 쪽 없이 가져와 부른다)
(program (expression_statement (assignment_expression left: (member_expression) right: (object (pair key: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.function))))
(assignment_expression left: (member_expression property: (property_identifier) @name) right: [(arrow_function) (function_expression)]) @def.function
(class_declaration name: (identifier) @name) @def.class
(class_declaration name: (identifier) @name (class_heritage (_) @base)) @def.class
(class name: (identifier) @name) @def.class
(field_definition property: (property_identifier) @name value: [(arrow_function) (function_expression)]) @def.method

; 값의 이름(찾기에만 나열 — @def.value): 맨 위 변수 · 상수(풀어 받은 이름까지), exports.x = …, 클래스 static 필드. 함수 안의 것은 읽개가 버린다(lang.json value_block).
; 함수를 담았으면 함수다(lang.json func_values). 객체의 열쇠에 담긴 함수(`actions: { load: async () => … }` · `getUser: asyncHandler(async …)`)와 `app.f = wrap(…)` 는 @def.held
(variable_declarator name: (identifier) @name value: (_)? @from) @def.value
(variable_declarator name: [(object_pattern [(shorthand_property_identifier_pattern) @name @def.value (pair_pattern value: (identifier) @name @def.value)]) (array_pattern (identifier) @name @def.value)])
(expression_statement (assignment_expression left: (member_expression) @name right: (_) @from) @def.value (#match? @name "^(module\\.)?exports\\.[A-Za-z0-9_$]+$"))
(expression_statement (assignment_expression left: (member_expression) @name right: (call_expression) @from) @def.held)
(field_definition "static" property: (property_identifier) @name value: (_)? @from) @def.value
(pair key: (property_identifier) @name value: [(arrow_function) (function_expression) (call_expression)] @from) @def.held
; 값의 이름 끝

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
(import_statement (import_clause (namespace_import "*" @item.name (identifier) @alias)) source: (string) @path) @import
(import_statement (import_clause (named_imports (import_specifier name: _ @item !alias))) source: (string) @path) @import
; 바꿔 묶은 이름은 진짜 이름과 짝지어
(import_statement (import_clause (named_imports (import_specifier name: _ @item.name alias: (identifier) @item))) source: (string) @path) @import
(export_statement (export_clause (export_specifier name: _ @item !alias)) source: (string) @path) @import @export
(export_statement (export_clause (export_specifier name: _ @item.name alias: _ @item)) source: (string) @path) @import @export
(export_statement (namespace_export "*" @item.name (_) @item) source: (string) @path) @import @export
(export_statement "*" @open source: (string) @path) @import @export
(variable_declarator name: (identifier) @alias value: (call_expression function: (identifier) @_r arguments: (arguments (string) @path)) (#eq? @_r "require")) @import
(variable_declarator name: (object_pattern (shorthand_property_identifier_pattern) @item) value: (call_expression function: (identifier) @_r arguments: (arguments (string) @path)) (#eq? @_r "require")) @import
(call_expression function: (import) arguments: (arguments (string) @path)) @import
(call_expression function: (import) arguments: (arguments (template_string . (string_fragment) @path .))) @import
; const { f } = await import('./m') — 고른 이름
(variable_declarator name: (object_pattern (shorthand_property_identifier_pattern) @item) value: (await_expression (call_expression function: (import) arguments: (arguments (string) @path)))) @import
; 함수 안 require('./x') — 그 함수를 부를 때 그 파일이 불려 돈다. 묶는 이름이 없는 꼴(return require('./x') · require('./x').run())도 잇는다
(call_expression function: (identifier) @_r arguments: (arguments . (string) @path) (#eq? @_r "require")) @import.late

; JSX 부품 쓰기
(jsx_opening_element name: (identifier) @name) @call
(jsx_self_closing_element name: (identifier) @name) @call
(jsx_opening_element name: (member_expression object: (_) @recv property: (property_identifier) @name)) @call
(jsx_self_closing_element name: (member_expression object: (_) @recv property: (property_identifier) @name)) @call
(jsx_expression (identifier) @name) @call

; 만든 값 대입(lang.json new_assign) — `const x = new Foo()` · `let x = new m.Foo()` 로 변수가 한 클래스의 값이 된다. 적어 둔 타입(`const x: Base = new Foo()`)이 있으면 만든 값이 아니다(적은 타입이 정적 타입이다)
(variable_declarator name: (identifier) @name value: (new_expression constructor: (identifier) @type)) @made
(variable_declarator name: (identifier) @name value: (new_expression constructor: (member_expression) @type)) @made
; 선언 없는 대입(`x = …`)은 바깥 변수에 쓰므로 파일 어디에선가 정하는 이름(@bound.file)으로 센다 — 만든 값 대입으로 쓰지 않는다
; 변수 이름을 정하는 모든 자리 — 놓치면 틀린 선이 되니 넉넉히(속성 · 아래첨자 · 부름 속은 빼고 안의 이름을 모두 적는다)
(variable_declarator name: (_) @bound)
(assignment_expression left: (_) @bound.file)
(augmented_assignment_expression left: (_) @bound.file)
(formal_parameters) @bound
(arrow_function parameter: (identifier) @bound)
(for_in_statement left: (_) @bound)
(catch_clause parameter: (_) @bound)
; 선언만 해 두고 다른 함수(beforeEach)에서 넣는 변수(lang.json new_assign_wide) — `let x;` · `x = null` 은 타입을 정하지 않는 자리(@type 없는 @made), `x = new Foo()` 는 만든 값
(variable_declarator name: (identifier) @name !value) @made
(variable_declarator name: (identifier) @name value: [(null) (undefined)]) @made
(assignment_expression left: (identifier) @name right: [(null) (undefined)]) @made
(assignment_expression left: (identifier) @name right: (new_expression constructor: [(identifier) (member_expression)] @type)) @made
; 언어에 든 값(lang.json literal_types · builtin_types) — 받는 쪽이 이것이면 저장소 안 과녁이 없다
(variable_declarator name: (identifier) @name value: [(array) (regex) (string) (template_string) (number)] @type) @made
; document.createElement('div') — 붙임표 없는 이름은 브라우저에 든 요소다(붙임표가 있으면 저장소가 만든 요소일 수 있다)
(variable_declarator name: (identifier) @name value: (call_expression function: (member_expression object: (identifier) @_o property: (property_identifier) @type) arguments: (arguments . (string (string_fragment) @_s) .)) (#eq? @_o "document") (#eq? @type "createElement") (#match? @_s "^[a-z0-9]+$")) @made
; 필드 타입(lang.json field_types) — 클래스 안에서 this.x 에 쓰는 자리가 모두 같은 `new Foo()` 일 때(null · undefined 가 끼면 field-type-none). 쓰는 모든 자리를 @field.bound 로
(assignment_expression left: (member_expression object: (this) property: [(property_identifier) (private_property_identifier)] @name) right: (new_expression constructor: [(identifier) (member_expression)] @type)) @field
(assignment_expression left: (member_expression object: (this) property: [(property_identifier) (private_property_identifier)] @name) right: [(null) (undefined) (array) (regex) (string) (template_string) (number)] @type) @field
(field_definition property: [(property_identifier) (private_property_identifier)] @name value: (new_expression constructor: [(identifier) (member_expression)] @type)) @field
(field_definition property: [(property_identifier) (private_property_identifier)] @name value: [(null) (undefined) (array) (regex) (string) (template_string) (number)] @type) @field
(field_definition property: [(property_identifier) (private_property_identifier)] @name value: (_)) @field.bound
(assignment_expression left: (member_expression object: (this) property: [(property_identifier) (private_property_identifier)] @name)) @field.bound
(augmented_assignment_expression left: (member_expression object: (this) property: [(property_identifier) (private_property_identifier)] @name)) @field.bound
; this 가 새로 묶이는 몸(lang.json self_scoped) — function · 객체의 메서드 · 이름 없는 클래스. 화살표 함수는 바깥의 this 를 그대로 쓴다
[(function_declaration) (function_expression) (generator_function_declaration) (generator_function)] @blur
(object (method_definition) @blur)
(class !name) @blur
; 전역에 내놓는 이름 — window.utils = require('./utils'). 안 가져온 이름 utils 가 무엇인지 아는 근거다(lang.json qual_proof)
(assignment_expression left: (member_expression object: (identifier) @_g property: (property_identifier) @name) (#match? @_g "^(window|globalThis|global)$")) @global
