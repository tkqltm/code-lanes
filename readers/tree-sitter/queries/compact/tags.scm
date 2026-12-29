; 정의 — module 이 담는 곳. circuit 은 함수, witness(몸통 없이 밖 TypeScript 가 채우는 것)는 proto,
; struct 는 class(만들기 T { … } 의 과녁 — 같은 이름 module 보다 먼저 고르게), enum · type 별칭은 타입, contract(밖 계약의 circuit 목록)는 interface 와 그 circuit 은 proto
(mdefn name: (module_name) @name) @def.module @listed
(cdefn id: (function_name) @name) @def.function
(wdecl id: (function_name) @name) @def.proto
(struct name: (struct_name) @name) @def.class
(enumdef name: (enum_name) @name) @def.type
(type_alias_declaration name: (type_name) @name) @def.type
(ecdecl name: (contract_name) @name) @def.interface
(ecdecl_circuit id: (id) @name) @def.proto

; 부름 — f(x) · f<T>(x) 와 map(f, v) · fold(f, a, v) 의 f. struct 만들기 Point { … } 도 부름으로 잡는다 — @new 로 잡으면
; 같은 파일의 같은 이름 module(module Uint256 { struct Uint256 … })로 가므로, 부를 수 있는 종류(class)만 보는 부름 길로 보낸다.
; x.f(…) 는 ledger 의 기본 타입(Counter · Map …) 연산 · 밖 계약 부름이라 잡지 않는다(저장소의 같은 이름 circuit 으로 가면 틀림)
(function_call_term fun: (fun id: (id) @name)) @call
(map_term fun: (fun id: (id) @name)) @call
(fold_term fun: (fun id: (id) @name)) @call
(struct_term tref: (tref id: (id) @name)) @call

; 가져오기 — import "./x" 는 그 파일의 이름을 다 연다. prefix P_ 를 붙이면 이름이 P_f 로 바뀌므로 열지 않는다(가져오기 줄만).
; import { a, b as c } from "./x" 는 고른 이름. import M; 은 M.compact 파일(쓴 파일 폴더)로 — 컴파일러도 이름을 파일로 찾는다
; (같은 파일 앞의 module M 이면 그 파일이 없어 줄이 안 나온다. CompactStandardLibrary 는 저장소 밖).
; include "x" 는 글을 그 자리에 넣으니 다 연다
(idecl !selection id: (import_name [(file) (id)] @path @open) !prefix) @import
(idecl id: (import_name [(file) (id)] @path) prefix: (prefix)) @import
(idecl selection: (import_selection (import_element id: (id) @item !alias)) id: (import_name [(file) (id)] @path) !prefix) @import
(idecl selection: (import_selection (import_element id: (id) @item.name alias: (id) @item)) id: (import_name [(file) (id)] @path) !prefix) @import
(incld file: (file) @path @open) @import
