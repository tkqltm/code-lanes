; 정의 — 객체 안 function · signal(부를 수 있는 것) · property · enum · inline component · id
; function 을 method 로 두지 않는다: 받는 쪽(id)이 누구인지 모르는 부름이 다른 파일의 같은 이름 함수로 짐작되어 가지 않게(unique-method)
(function_declaration name: (identifier) @name) @def.function
(generator_function_declaration name: (identifier) @name) @def.function
(ui_signal name: (identifier) @name) @def.function
; property 는 부를 수 없는 이름이라 const 로 두고, 찾기(find)가 이름을 나열하도록 @listed 만 단다
(ui_property name: (identifier) @name) @def.const @listed
(enum_declaration name: (identifier) @name) @def.type
(ui_inline_component name: (identifier) @name) @def.class
((ui_binding name: (identifier) @_id value: (expression_statement (identifier) @name)) @def.const (#eq? @_id "id"))

; 부름 — 바인딩 · 함수 몸의 JS 식
(call_expression function: (identifier) @name) @call
(call_expression function: (member_expression object: (_) @recv property: (property_identifier) @name)) @call
(new_expression constructor: (identifier) @name) @new
(new_expression constructor: (member_expression object: (_) @recv property: (property_identifier) @name)) @new
; 객체 만들기 Foo { } · P.Foo { } · Behavior on x { } — 같은 파일 inline component 와 "별칭.이름" 만 이어진다(파일 이름 = 타입 이름은 못 읽는다)
(ui_object_definition type_name: (identifier) @name) @new
(ui_object_definition type_name: (nested_identifier (_) @recv . (identifier) @name)) @new
(ui_object_definition_binding type_name: (identifier) @name) @new
(ui_object_definition_binding type_name: (nested_identifier (_) @recv . (identifier) @name)) @new

; 가져오기 — import "폴더" · import "x.js" as X(쓴 파일 폴더 기준). qrc: · http: 같은 주소와 / 로 시작하는 절대 경로는 뺀다
((ui_import source: (string) @path !alias) @import (#not-match? @path "^[\"'](/|[a-zA-Z][a-zA-Z0-9+.-]*:)"))
((ui_import source: (string) @path alias: (identifier) @alias) @import (#not-match? @path "^[\"'](/|[a-zA-Z][a-zA-Z0-9+.-]*:)"))
; import QtQuick.Controls 2.15 as QQC2 — 모듈 이름(qmldir · CMake 가 정하는 것이라 저장소 파일로 풀지 않는다)
(ui_import source: [(identifier) (nested_identifier)] @module !alias) @import
(ui_import source: [(identifier) (nested_identifier)] @module alias: (identifier) @alias) @import

; 파일 가리킴 — Qt.resolvedUrl("x") · Qt.createComponent("x.qml") 와 source: "x.png" 꼴 바인딩(쓴 파일 폴더 기준).
; 주소(qrc: · image: · http:) · 절대 경로 · 확장자 없는 글(아이콘 이름 "document-new")은 뺀다
((call_expression function: (member_expression object: (identifier) @_qt property: (property_identifier) @_f) arguments: (arguments . (string) @path .)) @import
  (#eq? @_qt "Qt") (#eq? @_f "resolvedUrl") (#not-match? @path "^[\"'](/|[a-zA-Z][a-zA-Z0-9+.-]*:)"))
((call_expression function: (member_expression object: (identifier) @_qt property: (property_identifier) @_f) arguments: (arguments . (string) @path .)) @import
  (#eq? @_qt "Qt") (#eq? @_f "createComponent") (#match? @path "\\.qml[\"']$") (#not-match? @path "^[\"'](/|[a-zA-Z][a-zA-Z0-9+.-]*:)"))
((ui_binding name: (identifier) @_p value: (expression_statement (string) @path)) @import
  (#eq? @_p "source") (#match? @path "\\.[A-Za-z0-9]+[\"']$") (#not-match? @path "^[\"'](/|[a-zA-Z][a-zA-Z0-9+.-]*:)"))
((ui_binding name: (nested_identifier (identifier) @_p .) value: (expression_statement (string) @path)) @import
  (#eq? @_p "source") (#match? @path "\\.[A-Za-z0-9]+[\"']$") (#not-match? @path "^[\"'](/|[a-zA-Z][a-zA-Z0-9+.-]*:)"))
