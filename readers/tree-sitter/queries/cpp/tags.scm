; 정의 — 몸 있는 함수. 클래스 몸 안의 것은 그 클래스 메서드, 밖의 `void Foo::bar()` 는 이름 앞 조각이 담는 곳.
; 소멸자(~X) · 연산자(operator==)는 부르는 이름이 아니라 뺀다.
; 시험 틀의 매크로(TEST_F(Suite, Name) { … })는 함수 머리처럼 읽히지만 정의가 아니다 — 이름 목록으로 뺀다
(function_definition declarator: (function_declarator declarator: [(identifier) (field_identifier)] @name)
  (#not-any-of? @name "TEST" "TEST_F" "TEST_P" "TYPED_TEST" "TYPED_TEST_P" "TEST_CASE" "TEST_CASE_METHOD" "TEMPLATE_TEST_CASE" "SCENARIO" "TEST_SUITE" "BOOST_AUTO_TEST_CASE" "BOOST_FIXTURE_TEST_CASE" "ZTEST" "ZTEST_F" "ZTEST_USER" "START_TEST")) @def.function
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
(translation_unit (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto)
(declaration_list (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto)
(linkage_specification (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto)
(preproc_ifdef (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto)
(preproc_if (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto)
(preproc_else (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto)
(preproc_elif (declaration declarator: [(function_declarator declarator: (identifier) @name) (pointer_declarator declarator: (function_declarator declarator: (identifier) @name)) (reference_declarator (function_declarator declarator: (identifier) @name))]) @def.proto)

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
(call_expression function: (field_expression argument: (_) @recv field: (field_identifier) @name)) @call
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

; 값 이름(@value) — 받는 쪽 없는 부름 `f()` 의 f 가 이 함수(또는 파일 맨 위)에서 정한 값 이름이면 같은 이름 함수가 아니라 그 값을 부르는 것이다(lang.json bare_local):
; 람다를 담은 변수 `auto clone = [&](auto&& t) {…}; clone(x)` · 매개변수(함수 포인터 · std::function) · 지역 변수 · 필드. 이때 self-type 은 self-type-loose(짐작)로 내린다.
(init_declarator declarator: [(identifier) @name (pointer_declarator declarator: (identifier) @name) (reference_declarator (identifier) @name)]) @value
(declaration declarator: [(identifier) @name (pointer_declarator declarator: (identifier) @name) (reference_declarator (identifier) @name)]) @value
(parameter_declaration declarator: [(identifier) @name (pointer_declarator declarator: (identifier) @name) (reference_declarator (identifier) @name)]) @value
(optional_parameter_declaration declarator: [(identifier) @name (pointer_declarator declarator: (identifier) @name) (reference_declarator (identifier) @name)]) @value
(for_range_loop declarator: [(identifier) @name (reference_declarator (identifier) @name)]) @value
(field_declaration declarator: [(field_identifier) @name (pointer_declarator declarator: (field_identifier) @name) (reference_declarator (field_identifier) @name)]) @value

; 값의 이름(찾기에만 나열 — @def.value): 함수 밖의 변수(이름공간 · #if 안까지), 클래스의 static 변수, enum 의 원소, 값이 있는 매크로, using · typedef 별칭.
; 이름은 선언자의 맨 안쪽이다. 람다를 담았으면 함수다(@def.held)
(declaration declarator: (_) @name @def.value)
(declaration declarator: (init_declarator declarator: (_) @name value: (lambda_expression)) @def.held)
(field_declaration (storage_class_specifier "static") declarator: (_) @name @def.value @listed)
(enumerator name: (identifier) @name) @def.value @listed
(preproc_def name: (identifier) @name value: (_)) @def.value @listed
(alias_declaration name: (type_identifier) @name) @def.alias
(type_definition declarator: (_) @name @def.alias)
; 값의 이름 끝
