; 정의 — 함수 · 타입 · 변수 · 매개변수 · 출력 · 리소스(심볼 이름) · 모듈
; 변수 · 매개변수 · 출력 · 리소스 · 모듈은 이 파일 안 이름이고 다른 파일 부름의 과녁이 아니다(부를 수 없다). 찾기(find)가 이름을 나열하도록 @listed 만 단다
; (클래스로 올리면 같은 이름 가리킴이 파일 안 모호 이음으로 번져 지도 자료 · 읽는 메모리가 크게 늘었다)
(user_defined_function name: (identifier) @name) @def.function
(type_declaration . (identifier) @name) @def.class
(variable_declaration . (identifier) @name) @def.const @listed
; 타입을 적은 변수(`var x bool = false`)는 문법이 모른다 — 이름은 못 읽은 자리에, 기본 타입 이름은 이름 자리에 든다
(variable_declaration . (ERROR . (identifier) @name .) . (identifier)) @def.const @listed
(parameter_declaration . (identifier) @name) @def.const @listed
(output_declaration . (identifier) @name) @def.const @listed
(resource_declaration . (identifier) @name . (string)) @def.const @listed
(module_declaration . (identifier) @name) @def.module @listed
; 문법이 못 읽은 자리(ERROR) — 타입 끝 ? 뒤 줄바꿈의 import · x.?y 접근 때문에 선언 머리가 오류 속에 든다. 머리 낱말은 낱말로도 이름 글자로도 나온다
; resourceInput<…> · resourceOutput<…> · resourceId 의 앞 여덟 글자를 머리 낱말 resource 로 끊어 읽은 것(남은 Input · Output · Id)과
; 설명 글이 풀려 나온 낱말("the resource ID of …" · "deploy the module to")은 이름이 아니다
((ERROR ["param" "var" "output" "resource"] . (identifier) @name) @def.const @listed
 (#not-match? @name "^(Input|Output|Id|ID|to|of|in|is|for|the|and|or|that|with|as|on|by|from|if)$"))
((ERROR "module" . (identifier) @name) @def.module @listed
 (#not-match? @name "^(to|of|in|is|for|the|and|or|that|with|as|on|by|from|if)$"))
((ERROR (identifier) @_k . (identifier) @name) @def.const @listed
 (#any-of? @_k "param" "var" "output" "resource")
 (#not-match? @name "^(Input|Output|Id|ID|to|of|in|is|for|the|and|or|that|with|as|on|by|from|if)$"))
((ERROR (identifier) @_k . (identifier) @name) @def.module @listed
 (#eq? @_k "module")
 (#not-match? @name "^(to|of|in|is|for|the|and|or|that|with|as|on|by|from|if)$"))

; 가져오기 — 저장소 파일 경로만 풀린다(br: · ts: 레지스트리 주소는 밖)
(module_declaration (string . (string_content) @path .)) @import
(using_statement (string . (string_content) @path .)) @import
; import { a, b as c } from 'x.bicep' — 고른 이름만 · import * as ns from 'x.bicep'
; 앞 기호에 이름표(@_s)를 달아야 셋째부터의 이름도 잡힌다 — 이름표 없는 단계는 tree-sitter 가 처음 맞은 "," 하나만 본다
(import_functionality ["{" ","] @_s . (identifier) @item . ["," "}"] (string . (string_content) @path .)) @import
(import_functionality (identifier) @item.name . "as" . (identifier) @item (string . (string_content) @path .)) @import
; 쉼표 없이 줄바꿈으로 나눈 이름들은 문법이 하나만 읽고 나머지를 못 읽은 자리로 둔다. as 앞의 본디 이름도 고른 이름으로 들지만, 그 이름을 이 파일에서 따로 정했으면 이 파일 것이 이긴다
(import_functionality "{" . (identifier) @item . (ERROR) (string . (string_content) @path .)) @import
(import_functionality (ERROR (identifier) @item) (string . (string_content) @path .)) @import
(import_functionality (ERROR (identifier) @item.name . "as" . (identifier) @item) (string . (string_content) @path .)) @import
(import_functionality (ERROR) . (identifier) @item . "}" (string . (string_content) @path .)) @import
(import_functionality "*" . "as" . (identifier) @alias (string . (string_content) @path .)) @import
; 파일 내용을 읽어 넣는 함수의 첫 인자(가리킴)
((call_expression function: (identifier) @_f arguments: (arguments . (string . (string_content) @path .))) @import
 (#any-of? @_f "loadTextContent" "loadJsonContent" "loadFileAsBase64" "loadYamlContent"))

; 부름 — f() · ns.f()
(call_expression function: (identifier) @name) @call
(call_expression function: (member_expression object: (identifier) @recv property: (property_identifier) @name)) @call

; 가리킴 — 타입 이름(사용자 타입 · 가져온 타입)
(type (identifier) @name @call)
; T? — 뒤에 다른 줄이 오면 문법이 T 를 삼항식의 조건으로 읽기도 한다(`a: T?` 다음 줄의 `b: U`). 진짜 조건 자리의 이름도 같은 가리킴이다
(nullable_type (identifier) @name @call)
(ternary_expression condition: (identifier) @name @call)
(type (member_expression object: (identifier) @recv property: (property_identifier) @name)) @call
(union_type (identifier) @name @call)
(type_declaration . (identifier) (identifier) @name @call)

; 가리킴 — 값 자리의 이름. 고른 이름 · 이름공간으로 가져온 것만 이어진다(scope=file, 이 파일 이름은 빼고)
(object_property ":" (identifier) @name @call)
(arguments (identifier) @name @call)
(interpolation (identifier) @name @call)
(array (identifier) @name @call)
(binary_expression left: (identifier) @name @call)
(binary_expression right: (identifier) @name @call)
(unary_expression argument: (identifier) @name @call)
(ternary_expression consequence: (identifier) @name @call)
(ternary_expression alternative: (identifier) @name @call)
(variable_declaration . (identifier) (identifier) @name @call)
(output_declaration (type) (identifier) @name @call)
(parameter_declaration (type) (identifier) @name @call)
(member_expression object: (identifier) @name @call)
(member_expression object: (identifier) @recv property: (property_identifier) @name) @call
(subscript_expression object: (identifier) @name @call)

; 못 읽은 자리가 파일 끝까지 번진 것(resourceInput<'…'>.a.b? 뒤) — 그 글을 처음부터 다시 읽어 뒤따르는 선언을 찾는다. 줄 첫머리에 선언이 있는 것만
((ERROR) @embed.bicep
 (#match? @embed.bicep "\n(param|var|output|resource|module|type|func|import|@[A-Za-z]+[(])"))
; 타입 끝 ? 뒤 줄바꿈의 선언을 삼항식으로 읽은 것(`param lock lockType?` 다음 줄의 `var x = {`) — 뒤따르는 선언이 타입 노드 안에 삼켜졌다. 그 글도 다시 읽는다
((type) @embed.bicep
 (#match? @embed.bicep "\n(param|var|output|resource|module|type|func)[ \t]+[A-Za-z_]"))
; 못 읽은 자리를 처음부터 다시 읽으면 같은 데서 막힐 때가 있다 — 그 안의 덩이만 따로 읽으면 깨진 머리를 지나간다
((ERROR (_) @embed.bicep)
 (#match? @embed.bicep "\n(param|var|output|resource|module|type|func)[ \t]+[A-Za-z_]"))
