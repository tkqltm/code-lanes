; Arduino 스케치(.ino) — 문법이 C++ 를 넓힌 것이라 cpp/tags.scm 을 그대로 옮기고 둘을 더했다: 원형에서 객체 만들기 빼기 · 부름에서 Serial 빼기.
; 정의 — 몸 있는 함수. 클래스 몸 안의 것은 그 클래스 메서드, 밖의 `void Foo::bar()` 는 이름 앞 조각이 담는 곳.
; 소멸자(~X) · 연산자(operator==)는 부르는 이름이 아니라 뺀다.
(function_definition declarator: (function_declarator declarator: [(identifier) (field_identifier)] @name)) @def.function
(function_definition declarator: (pointer_declarator declarator: (function_declarator declarator: [(identifier) (field_identifier)] @name))) @def.function
(function_definition declarator: (pointer_declarator declarator: (pointer_declarator declarator: (function_declarator declarator: [(identifier) (field_identifier)] @name)))) @def.function
(function_definition declarator: (reference_declarator (function_declarator declarator: [(identifier) (field_identifier)] @name))) @def.function
(function_definition declarator: (function_declarator declarator: (qualified_identifier) @name) (#match? @name "::") (#not-match? @name "~|\\boperator\\b")) @def.function
(function_definition declarator: (pointer_declarator declarator: (function_declarator declarator: (qualified_identifier) @name)) (#match? @name "::") (#not-match? @name "~|\\boperator\\b")) @def.function
(function_definition declarator: (pointer_declarator declarator: (pointer_declarator declarator: (function_declarator declarator: (qualified_identifier) @name))) (#match? @name "::") (#not-match? @name "~|\\boperator\\b")) @def.function
(function_definition declarator: (reference_declarator (function_declarator declarator: (qualified_identifier) @name)) (#match? @name "::") (#not-match? @name "~|\\boperator\\b")) @def.function
; `__device__ Foo<T> f(…)` 처럼 모르는 낱말이 앞에 오면 문법이 `Foo<T> f` 를 :: 없는 한정 이름으로 읽는다 — 이름만
(function_definition declarator: (function_declarator declarator: (qualified_identifier scope: (template_type) name: (identifier) @name) @_q) (#not-match? @_q "::")) @def.function

; 원형(몸 없음) — 이름공간 · 파일 높이의 함수 선언(머리 파일). 클래스 몸 안의 메서드 선언(field_declaration)은 잡지 않는다:
; 몸이 따로 있는 메서드를 머리 파일 선언으로 잇게 되고, 같은 이름 메서드가 여럿이면 몸으로 못 옮긴다.
; 부모 노드를 적어 두는 까닭: 내보내기 매크로 클래스(아래)는 몸이 함수 몸처럼 읽혀 그 안 메서드 선언이 declaration 으로 나온다.
; 객체 만들기 `BLESerial ble(BLE_REQ, BLE_RDY);` 는 인자가 모두 낱말 하나라 문법이 이름 없는 매개변수의 원형으로 읽는다(인자가 parameter_declaration type: (type_identifier)).
; 그래서 원형으로 남기는 것은 아래 가운데 하나가 있을 때만이다: 이름 앞에 * · & / 빈 괄호 / 괄호 안에 낱말 아닌 글자(* & : < [ …)나 '타입 이름' 두 낱말 /
; 괄호 안의 기본 타입 낱말(void int byte …) / 앞 타입의 기본 타입 낱말 — 앞 타입은 꺾쇠 < > · :: 같은 낱말 아닌 글자가 나오면 그 뒤를 안 본다(`Foo<int> obj(PIN);` 객체를 빼려고).
; 그래서 괄호 안이 기본 타입 아닌 꾸밈 없는 낱말 하나씩뿐이고(const · * · & · :: · < > 없음, 매개변수 이름 없음) 돌려주는 타입이 사용자 타입이거나(`Foo f(Bar);`) 기본 타입 낱말이 꺾쇠 · :: 뒤에만 있는(`std::vector<int> f(Bar);`) 원형은 객체와 못 갈라 같이 빠진다.
(translation_unit (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto (#match? @def.proto "^[^(]*[*&]|\\(\\s*\\)|\\([^)]*([^\\w\\s,)]|\\w\\s+\\w)|(^[\\w\\s]*|\\([^)]*)\\b(void|bool|boolean|char|short|int|long|float|double|signed|unsigned|byte|word|size_t|u?int(8|16|32|64)_t)\\b"))
(declaration_list (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto (#match? @def.proto "^[^(]*[*&]|\\(\\s*\\)|\\([^)]*([^\\w\\s,)]|\\w\\s+\\w)|(^[\\w\\s]*|\\([^)]*)\\b(void|bool|boolean|char|short|int|long|float|double|signed|unsigned|byte|word|size_t|u?int(8|16|32|64)_t)\\b"))
(linkage_specification (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto (#match? @def.proto "^[^(]*[*&]|\\(\\s*\\)|\\([^)]*([^\\w\\s,)]|\\w\\s+\\w)|(^[\\w\\s]*|\\([^)]*)\\b(void|bool|boolean|char|short|int|long|float|double|signed|unsigned|byte|word|size_t|u?int(8|16|32|64)_t)\\b"))
(preproc_ifdef (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto (#match? @def.proto "^[^(]*[*&]|\\(\\s*\\)|\\([^)]*([^\\w\\s,)]|\\w\\s+\\w)|(^[\\w\\s]*|\\([^)]*)\\b(void|bool|boolean|char|short|int|long|float|double|signed|unsigned|byte|word|size_t|u?int(8|16|32|64)_t)\\b"))
(preproc_if (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto (#match? @def.proto "^[^(]*[*&]|\\(\\s*\\)|\\([^)]*([^\\w\\s,)]|\\w\\s+\\w)|(^[\\w\\s]*|\\([^)]*)\\b(void|bool|boolean|char|short|int|long|float|double|signed|unsigned|byte|word|size_t|u?int(8|16|32|64)_t)\\b"))
(preproc_else (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto (#match? @def.proto "^[^(]*[*&]|\\(\\s*\\)|\\([^)]*([^\\w\\s,)]|\\w\\s+\\w)|(^[\\w\\s]*|\\([^)]*)\\b(void|bool|boolean|char|short|int|long|float|double|signed|unsigned|byte|word|size_t|u?int(8|16|32|64)_t)\\b"))
(preproc_elif (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto (#match? @def.proto "^[^(]*[*&]|\\(\\s*\\)|\\([^)]*([^\\w\\s,)]|\\w\\s+\\w)|(^[\\w\\s]*|\\([^)]*)\\b(void|bool|boolean|char|short|int|long|float|double|signed|unsigned|byte|word|size_t|u?int(8|16|32|64)_t)\\b"))

; 클래스 · 구조체 · 공용체(부모는 @base) · 열거 · 이름공간
(class_specifier name: [(type_identifier) (template_type)] @name body: (_)) @def.class
(class_specifier name: [(type_identifier) (template_type)] @name (base_class_clause [(type_identifier) (qualified_identifier) (template_type)] @base) body: (_)) @def.class
(struct_specifier name: [(type_identifier) (template_type)] @name body: (_)) @def.class
(struct_specifier name: [(type_identifier) (template_type)] @name (base_class_clause [(type_identifier) (qualified_identifier) (template_type)] @base) body: (_)) @def.class
(union_specifier name: (type_identifier) @name body: (_)) @def.class
(enum_specifier name: (type_identifier) @name body: (_)) @def.type
; `class FOO_EXPORT Bar : public Base {` — 내보내기 매크로가 끼면 문법이 함수 정의로 잘못 읽는다(매크로가 클래스 이름, Bar 가 함수 이름)
(function_definition type: [(class_specifier name: (type_identifier) @_m !body) (struct_specifier name: (type_identifier) @_m !body)] declarator: (identifier) @name body: (compound_statement) (#match? @_m "^[A-Z][A-Z0-9_]*$")) @def.class
(function_definition type: [(class_specifier name: (type_identifier) @_m !body) (struct_specifier name: (type_identifier) @_m !body)] declarator: (identifier) @name (ERROR [(type_identifier) (identifier) (qualified_identifier) (template_type)] @base) body: (compound_statement) (#match? @_m "^[A-Z][A-Z0-9_]*$")) @def.class
(namespace_definition name: [(namespace_identifier) (nested_namespace_specifier)] @name) @def.module

; 함수 꼴 매크로
(preproc_function_def name: (identifier) @name) @def.macro

; 부름 — ns::f() · Foo::bar() 는 이름 자리의 한정어가 받는 쪽. std:: 는 표준 라이브러리라 뺀다.
(call_expression function: (identifier) @name) @call
(call_expression function: (qualified_identifier) @name (#not-match? @name "^(::)?std::")) @call
(call_expression function: (template_function name: (identifier) @name)) @call
; Arduino 코어의 Serial · Serial1 … · SerialUSB 는 스케치 저장소에 없는 보드 쪽 객체다 — Serial.begin() 이 저장소의 같은 이름 메서드로 가지 않게 뺀다
; (12-15 arduino-examples: 이 조건이 없으면 begin 부름 60 줄이 모두 ArduinoISP 의 BitBangedSPI::begin 으로 갔다. 그 가운데 Serial · Serial1 52 줄을 이 조건이 없앤다. 남는 8 줄은 Keyboard · Mouse).
(call_expression function: (field_expression argument: (_) @recv field: (field_identifier) @name) (#not-match? @recv "^Serial([0-9]|USB)?$")) @call
(call_expression function: (field_expression argument: (_) @recv field: (template_method name: (field_identifier) @name))) @call
(call_expression function: (field_expression argument: (_) @recv field: (dependent_name (template_method name: (field_identifier) @name)))) @call

; 만들기 — new Foo(…) · std::make_unique<Foo>(…) · make_shared<Foo>(…)
(new_expression type: [(type_identifier) (qualified_identifier) (template_type)] @name) @new
(call_expression function: (qualified_identifier name: (template_function name: (identifier) @_f arguments: (template_argument_list . (type_descriptor type: [(type_identifier) (qualified_identifier)] @name)))) (#any-of? @_f "make_unique" "make_shared")) @new
(call_expression function: (template_function name: (identifier) @_f arguments: (template_argument_list . (type_descriptor type: [(type_identifier) (qualified_identifier)] @name))) (#any-of? @_f "make_unique" "make_shared")) @new

; 변수 타입 — 지역 변수 · 필드(포인터 · 참조 포함). 똑똑한 포인터는 안의 타입.
(declaration type: [(type_identifier) (qualified_identifier) (template_type)] @type
  declarator: [(identifier) @name
               (pointer_declarator declarator: (identifier) @name)
               (reference_declarator (identifier) @name)
               (init_declarator declarator: (identifier) @name)
               (init_declarator declarator: (pointer_declarator declarator: (identifier) @name))
               (init_declarator declarator: (reference_declarator (identifier) @name))]
  (#not-match? @type "_ptr<")) @var
(field_declaration type: [(type_identifier) (qualified_identifier) (template_type)] @type
  declarator: [(field_identifier) @name
               (pointer_declarator declarator: (field_identifier) @name)
               (reference_declarator (field_identifier) @name)]
  (#not-match? @type "_ptr<")) @var
; 매개변수 타입은 읽지 않는다. 변수 표가 파일 하나에 하나라 매개변수까지 넣으면 같은 이름(result · key · s)이 함수마다 다른 타입으로
; 부딪혀 그 이름이 표에서 빠지고, 그 뒤 메서드 이름 하나로 잇는 틀린 줄이 는다(12-10 leveldb: 바뀐 줄 표본 20 가운데 8 틀림).
; (전에 있던 `([(parameter_declaration) …] type: …)` 꼴은 "그 노드 다음 형제" 라는 뜻이라 원래 아무것도 잡지 않았다.) 함수 단위 변수 표가 생기면 넣는다.
(declaration type: (placeholder_type_specifier)
  declarator: (init_declarator declarator: [(identifier) @name (pointer_declarator declarator: (identifier) @name)]
                               value: (new_expression type: [(type_identifier) (qualified_identifier) (template_type)] @type))) @var
; std::unique_ptr<Foo> p · std::shared_ptr<Foo> p
(declaration
  type: [(template_type name: (type_identifier) @_t arguments: (template_argument_list . (type_descriptor type: [(type_identifier) (qualified_identifier)] @type)))
         (qualified_identifier name: (template_type name: (type_identifier) @_t arguments: (template_argument_list . (type_descriptor type: [(type_identifier) (qualified_identifier)] @type))))]
  declarator: [(identifier) @name
               (init_declarator declarator: (identifier) @name)
               (reference_declarator (identifier) @name)]
  (#any-of? @_t "unique_ptr" "shared_ptr")) @var
(field_declaration
  type: [(template_type name: (type_identifier) @_t arguments: (template_argument_list . (type_descriptor type: [(type_identifier) (qualified_identifier)] @type)))
         (qualified_identifier name: (template_type name: (type_identifier) @_t arguments: (template_argument_list . (type_descriptor type: [(type_identifier) (qualified_identifier)] @type))))]
  declarator: (field_identifier) @name
  (#any-of? @_t "unique_ptr" "shared_ptr")) @var
; auto p = std::make_unique<Foo>(…)
(declaration type: (placeholder_type_specifier)
  declarator: (init_declarator declarator: (identifier) @name
                               value: (call_expression function: [(qualified_identifier name: (template_function name: (identifier) @_f arguments: (template_argument_list . (type_descriptor type: [(type_identifier) (qualified_identifier)] @type))))
                                                                  (template_function name: (identifier) @_f arguments: (template_argument_list . (type_descriptor type: [(type_identifier) (qualified_identifier)] @type)))]))
  (#any-of? @_f "make_unique" "make_shared")) @var

; 넣기 — 파일 이름을 다 연다(@open). 파일 이름 줄기(gelu.h 의 gelu)를 가져온 이름으로 치지 않게.
(preproc_include path: [(string_literal) (system_lib_string)] @path @open) @import
