; 정의
(function_definition name: (identifier) @name) @def.function
; extern "lib" · extern module "m" 안의 C 함수 선언 — 몸이 없지만 Agentica 에서 부르는 이름이다
(extern_function_definition name: (identifier) @name) @def.function
(struct_definition name: (type_identifier) @name) @def.class
(enum_definition name: (type_identifier) @name) @def.class
(type_alias_definition name: (type_identifier) @name) @def.type
(callback_definition name: (type_identifier) @name) @def.type
(resource_definition name: (type_identifier) @name) @def.type
(module_resource_definition name: (type_identifier) @name) @def.type
(constant_definition name: (type_identifier) @name) @def.const
; module Name … end — 안의 정의는 Name.f 로 부른다
(module_block name: (type_identifier) @name) @def.module

; 가져오기 — import Alias from "path" · import {a, B as C} from "path"
; 경로는 쓴 파일 폴더에서 푼다(확장자 없음, .agc 를 붙인다). std/ · pkg/ 는 lang.json 에서 밖으로 돌린다.
; 확장자를 붙인 경로("lib.agc") · 마지막 조각에 점이 있는 경로("." · "..") · / 로 끝나는 경로는 CHECK-IMPORT-PATH 오류라 잡지 않는다
((import alias: (type_identifier) @alias path: (string . (string_content) @path .)) @import (#not-match? @path "(^|/)[^/]*[.][^/]*$|/$"))
((import names: (import_list (import_name name: (_) @item !rename)) path: (string . (string_content) @path .)) @import (#not-match? @path "(^|/)[^/]*[.][^/]*$|/$"))
((import names: (import_list (import_name name: (_) @item.name rename: (_) @item)) path: (string . (string_content) @path .)) @import (#not-match? @path "(^|/)[^/]*[.][^/]*$|/$"))

; 부름 — f(x) · f do … end · Alias.f(x) · Alias.f(인자 없이 괄호 없는 모듈 함수 부름) · x |> f(a) 의 오른쪽도 call 노드다
; 사용자 메서드가 없는 언어라 값.m() (method_call · safe_method_call) 은 내장 메서드나 Fn 칸 부름이다 — 잡지 않는다
(call !module function: (identifier) @name) @call
(call module: (type_identifier) @recv.type function: (identifier) @name) @call
; 함수 값 &f · &Alias.f
(function_reference !module name: (identifier) @name) @call
(function_reference module: (type_identifier) @recv.type name: (identifier) @name) @call

; 만들기 — Point(x: 1) · Alias.Point(x: 1) (세 조각 A.B.C(…) 는 잡지 않는다)
(construct type: (type_identifier) @name) @new
(construct type: (type_path . (type_identifier) @recv.type . (type_identifier) @name .)) @new
