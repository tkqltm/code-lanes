; 클래스 — 부모가 있는 @interface 가 정의(부모 없는 것은 클래스 확장 `@interface Foo ()` · 카테고리라 담는 곳만)
(class_interface . (identifier) @name superclass: (identifier) @base) @def.class
(class_interface !superclass . (identifier) @name) @scope
(protocol_declaration . (identifier) @name) @def.interface
; @implementation Foo · @implementation Foo (Cat) 몸의 메서드는 Foo 아래
(class_implementation . (identifier) @name) @scope
; 찾기에는 @implementation 줄도 나온다 — 부름 풀이가 못 보는 나열 정의라 클래스가 둘로 갈리지 않는다(정의는 머리 파일 @interface 하나)
(class_implementation . (identifier) @name) @def.type @listed
; 문법이 길을 잃어 `@implementation Foo` · `@interface Foo : Bar` 가 낱말로 흩어진 자리 — 어디까지가 그 클래스인지 모르므로 담는 곳으로 쓰지 않고 이름만 찾기에 낸다
(ERROR "@implementation" . (identifier) @name @def.type @listed)
[(declaration (ERROR "@implementation") . (identifier) @name @def.type @listed) (function_definition (ERROR "@implementation") . (identifier) @name @def.type @listed)]
(ERROR "@interface" . (identifier) @name @def.type @listed . ":" . (identifier))

; 메서드 — 이름은 셀렉터 첫 조각(initWithName:age: 는 initWithName). @interface 의 메서드 선언은 정의로 치지 않는다(몸으로 잇는다).
(method_definition (method_type) . (identifier) @name) @def.method
(method_definition . (identifier) @name) @def.method
; 앞 어디선가 클래스 몸을 못 읽으면(@property … AF_API_AVAILABLE(…);) 그 뒤 메서드는 몸 `{` 가 낱개로 남은 선언으로 읽힌다 — `{` 가 있으면 정의다(@interface 의 선언에는 없다)
(method_declaration (method_type) . (identifier) @name (ERROR) @_b (#match? @_b "^\\{")) @def.method
; 문법이 길을 잃은 자리의 메서드 — `#ifdef` · `#ifndef` 로 감싼 메서드, 못 읽은 C++ 문장 뒤의 메서드는 머리 `- (T)이름` 을 형 바꾼 값의 빼기(부호) 식으로 읽고
; 그 뒤에 몸을 따로 둔다. 문장 머리의 `- (T)이름` 바로 뒤에 `;` 없이 몸 `{ … }` 이 오는 C 코드는 없으니 메서드 머리다(몸이 없는 선언과 `-(int)x;` 식은 `;` 로 끝나니 거른다).
; 범위는 몸이다 — 몸 안의 부름이 이 메서드의 것이 된다. `const` · `noexcept` 따위는 C++ 연산자 정의(`operator+(T) const {`)의 뒤 낱말이다
([(expression_statement [(unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name)) (binary_expression left: (unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name))) (call_expression function: (unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name)))]) (ERROR [(unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name)) (binary_expression left: (unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name)))])] @_h . (compound_statement) @def.method (#not-match? @_h ";$") (#not-any-of? @name "const" "noexcept" "override" "final" "volatile" "mutable" "load" "initialize"))
; 매개변수가 여럿이면 뒤 조각(`with:(T)x`)이 이름표 문장 · 선언 · 식으로 나뉘어 몸 앞에 끼인다 — `;` 로 끝난 조각이 끼면 앞 것은 선언이다
([(expression_statement (binary_expression left: (unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name)))) (ERROR (unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name)))] @_h . [(labeled_statement) (declaration) (expression_statement)]+ @_m . (compound_statement) @def.method (#not-match? @_h ";$") (#not-match? @_m ";$") (#not-any-of? @name "const" "noexcept" "override" "final" "volatile" "mutable" "load" "initialize"))
((ERROR (unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name))) . (function_definition) @def.method (#not-any-of? @name "const" "noexcept" "override" "final" "volatile" "mutable" "load" "initialize"))
; 머리 낱말이 못 읽은 자리에 낱개로 흩어진 것 — 메서드 형 · 이름 · 매개변수 바로 뒤가 `{` 다. 몸의 끝을 모르니 이름만
(ERROR (method_type) . (identifier) @name @def.method . [(method_parameter) (identifier)]* . "{" (#not-any-of? @name "const" "noexcept" "override" "final" "volatile" "mutable" "load" "initialize"))
; `+ (void)load` · `+ (void)initialize` 는 실행기가 부른다 — 부르는 글이 없는데 정의로 두면 C++ `x.load()` 가 저장소에 하나인 이름이라고 이리로 온다. 찾기에만 낸다
([(expression_statement (unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name))) (ERROR (unary_expression operator: ["-" "+"] argument: (cast_expression value: (identifier) @name)))] @_h . (compound_statement) @def.const @listed (#not-match? @_h ";$") (#any-of? @name "load" "initialize"))
(ERROR (method_type) . (identifier) @name @def.const @listed . "{" (#any-of? @name "load" "initialize"))

; C 함수 · 원형 · 함수 꼴 매크로. 타입 바로 뒤에 선언자가 와야 한다(.) — 문법이 매크로에서 길을 잃으면
; `[x isEqualToString:NSStringFromSelector(…)]` · `completionHandler(a, b);` 를 타입과 선언자 사이에 ERROR 를 낀 정의로 읽는다.
; 다만 `NS_ASSUME_NONNULL_BEGIN` 다음 선언은 매크로가 타입, 진짜 타입(NSString)이 ERROR 낱말 하나로 끼어 나온다 — 그건 받는다.
(function_definition type: (_) . declarator: (function_declarator declarator: (identifier) @name) (#not-any-of? @name "if" "while" "for" "switch" "return" "sizeof")) @def.function
(function_definition type: (_) . declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))) @def.function
(declaration type: (_) . declarator: (function_declarator declarator: (identifier) @name)) @def.proto
(declaration type: (_) . declarator: (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))) @def.proto
(function_definition type: (_) (ERROR) @_e . declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))] (#match? @_e "^[A-Za-z_][A-Za-z0-9_]*$")) @def.function
(declaration type: (_) (ERROR) @_e . declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name))] (#match? @_e "^[A-Za-z_][A-Za-z0-9_]*$")) @def.proto
(preproc_function_def name: (identifier) @name) @def.macro

; 메시지 보내기 [obj sel:…] — 첫 셀렉터 조각. [Foo alloc] · [Foo new] 는 Foo 만들기, [Foo class] 는 NSObject 것이라 뺀다.
(message_expression receiver: (_) @recv . method: (identifier) @name (#not-any-of? @name "alloc" "new" "class")) @call
(message_expression receiver: (identifier) @name . method: (identifier) @_m (#any-of? @_m "alloc" "new")) @new
; C 함수 부름
(call_expression function: (identifier) @name) @call

; 변수 타입 — Foo *x = … · 매개변수 (Foo *)x · @property Foo *x · 인스턴스 변수
(declaration type: (type_identifier) @type
  declarator: [(pointer_declarator declarator: (identifier) @name)
               (init_declarator declarator: (pointer_declarator declarator: (identifier) @name))]) @var
(method_parameter (method_type (type_name (type_identifier) @type)) (identifier) @name) @var
(struct_declaration . (type_identifier) @type (struct_declarator (pointer_declarator declarator: (identifier) @name))) @var
; C 함수 · 블록의 매개변수 (Foo *x) · for (Foo *x in xs)
(parameter_declaration type: (type_identifier) @type declarator: (pointer_declarator declarator: (identifier) @name)) @var
(for_statement type: (type_identifier) @type (pointer_declarator declarator: (identifier) @name)) @var

; #import · #include — 파일 이름을 다 연다. @import 모듈(시스템 프레임워크)은 보지 않는다.
(preproc_include path: [(string_literal) (system_lib_string)] @path @open) @import

; 만든 값 대입(lang.json new_assign) — `Foo *x = [[Foo alloc] init…];` · `Foo *x = [Foo new];` : 초기값이 있는 선언만(`x = …` 다시 대입 · 선언만 한 변수는 타입을 모르는 정함 — ivar · 속성은 먼저 쓴 값이 다른 타입일 수 있다)
(declaration declarator: (init_declarator declarator: (pointer_declarator declarator: (identifier) @name) value: (message_expression receiver: (message_expression receiver: (identifier) @type method: (identifier) @_a) method: (identifier) @_i)) (#eq? @_a "alloc") (#match? @_i "^init")) @made
(declaration declarator: (init_declarator declarator: (pointer_declarator declarator: (identifier) @name) value: (message_expression receiver: (identifier) @type method: (identifier) @_n)) (#eq? @_n "new")) @made
; 변수 이름을 정하는 모든 자리(선언자 · 다시 대입 · 메서드 · 블록 매개변수 · for in · @catch)
(declaration declarator: [(identifier) (pointer_declarator) (function_declarator) (array_declarator) (parenthesized_declarator)] @bound)
(init_declarator declarator: (_) @bound)
(assignment_expression left: (_) @bound)
(update_expression argument: (_) @bound)
(method_parameter) @bound
(parameter_declaration) @bound
(for_statement (pointer_declarator) @bound)
(catch_clause (type_name) @bound)

; 값의 이름(찾기에만 나열 — @def.value): 함수 밖의 변수, enum 의 원소, 값이 있는 매크로. 이름은 선언자의 맨 안쪽이다..
; 문장 몸 안의 것은 읽개가 버린다(lang.json value_block)
(declaration declarator: (_) @name @def.value)
(enumerator name: (identifier) @name) @def.value @listed
(preproc_def name: (identifier) @name value: (_)) @def.value @listed
; 값의 이름 끝
