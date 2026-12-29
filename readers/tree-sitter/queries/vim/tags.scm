; 정의 — function! Name() · function! g:Name() 은 전역 이름, function! foo#bar#Name() 은 autoload 이름(# 까지 통째로 한 이름 —
; Vim 함수 이름은 저장소 전체에서 하나라서 같은 이름이면 같은 함수다)
(function_declaration name: (identifier) @name) @def.function
(function_declaration name: (scoped_identifier (scope) @_sc (identifier) @name) (#eq? @_sc "g:")) @def.function
; function! s:Name() — 그 파일 안에서만 보이는 이름. s: 를 이름에 남겨 다른 파일의 같은 전역 이름과 섞이지 않게 한다
(function_declaration name: (scoped_identifier) @name (#match? @name "^s:")) @def.function
; dict 함수 function! s:obj.method() dict — obj 가 담는 곳
(function_declaration name: (field_expression value: (_) @owner field: (identifier) @name)) @def.method

; 부름 — 사용자 전역 함수는 큰 글자로 시작하고 autoload 함수에는 # 이 든다.
; 작은 글자 낱이름(len · get · has …)은 내장 함수라 잡지 않는다. l: · a: · b: 같은 변수에 담은 함수(funcref)도 잡지 않는다
(call_expression function: (identifier) @name (#match? @name "^([A-Z]|[A-Za-z_][A-Za-z0-9_]*#)")) @call
(call_expression function: (scoped_identifier (scope) @_sc (identifier) @name) (#eq? @_sc "g:")) @call
(call_expression function: (scoped_identifier) @name (#match? @name "^s:")) @call
; dict 함수 부름 obj.method() · self.method()
(call_expression function: (field_expression value: (_) @recv field: (identifier) @name)) @call

; 가리킴 — 함수 이름을 글로 적은 자리도 그 함수를 부르는 줄로 낸다.
; autoload 이름 글 하나뿐인 글: function('foo#Bar') · {'callback': 'foo#Bar'} · sort(l, 'foo#Cmp') · exists('*foo#Bar')
((string_literal) @call @name (#match? @name "^['\"][*]?[A-Za-z_][A-Za-z0-9_]*(#[A-Za-z0-9_]+)+['\"]$"))
; 전역 이름은 function('Foo') · funcref('Foo') · call('Foo', …) 의 첫 인자일 때만
(call_expression function: (identifier) @_f . (string_literal) @name (#any-of? @_f "function" "funcref" "call") (#match? @name "^['\"][A-Z][A-Za-z0-9_]*['\"]$")) @call

; command! Foo call foo#Bar() — 명령 몸은 문법이 글로만 두므로 다시 Vim script 로 읽는다
(command_statement repl: (command) @embed.vim)

; 가져오기 — runtime[!] plugin/x.vim (runtimepath 기준이라 저장소 뿌리 · .vim · vim · nvim 폴더에서 찾는다).
; source x.vim 은 잡지 않는다: 상대 경로가 지금 작업 폴더(cwd) 기준이라 저장소 안 어느 파일인지 정할 수 없다
(runtime_statement (filenames (filename) @path)) @import
