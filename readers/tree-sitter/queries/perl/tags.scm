; 꾸러미 = 클래스(담는 곳). package Foo; 꼴은 몸이 없으니 뒤에 오는 sub 에 @owner 로 단다
(package_statement (package_name) @name) @def.class
(_ (package_statement !body (package_name) @owner) (function_definition name: (identifier) @name) @def.method)
(function_definition name: (identifier) @name) @def.function
; (_) 는 못 읽은 자리(ERROR)를 잡지 않는다 — 문법이 한 곳을 못 읽으면 큰 파일은 통째로 ERROR 하나로 묶인다(libwww-perl UserAgent.pm). 같은 것을 ERROR 로 한 번 더
(ERROR (package_statement !body (package_name) @owner) @_o (function_definition name: (identifier) @name) @def.method)
; 못 읽은 자리에 남은 `sub 이름` — 문법이 sub 를 앞 조각에 남기고 이름을 부름으로 읽는다. sub 글 바로 뒤(.) 이름만 정의로 적는다.
; 부품마다 이름표(@_x)를 단다 — 이름표 없는 단계는 tree-sitter 가 뒤 형제로 다시 시도하지 않아 짝을 놓친다
; } sub 이름 … — sub 가 앞 ERROR 조각의 끝 글(범위는 머리 줄)
(ERROR (ERROR) @_s . (call_expression_with_bareword !package_name function_name: (identifier) @name) @def.function (#match? @_s "(^|[\\s;}])sub$"))
(ERROR (package_statement !body (package_name) @owner) @_o (ERROR) @_s . (call_expression_with_bareword !package_name function_name: (identifier) @name) @def.method (#match? @_s "(^|[\\s;}])sub$"))
; sub 이름 { … } — 몸이 인자로 읽힌 것(범위는 몸)
(ERROR (ERROR) @_s . (call_expression_with_spaced_args . (call_expression_with_bareword !package_name function_name: (identifier) @name) . (block) @def.function) (#match? @_s "(^|[\\s;}])sub$"))
(ERROR (package_statement !body (package_name) @owner) @_o (ERROR) @_s . (call_expression_with_spaced_args . (call_expression_with_bareword !package_name function_name: (identifier) @name) . (block) @def.method) (#match? @_s "(^|[\\s;}])sub$"))
(ERROR "sub" @_s . (call_expression_with_spaced_args . (call_expression_with_bareword !package_name function_name: (identifier) @name) . (block) @def.function))
(ERROR (package_statement !body (package_name) @owner) @_o "sub" @_s . (call_expression_with_spaced_args . (call_expression_with_bareword !package_name function_name: (identifier) @name) . (block) @def.method))
; sub a { … } sub b { … } — 앞 몸 뒤의 sub 가 앞 부름의 인자로 붙은 것
(ERROR (call_expression_with_spaced_args (arguments (keywords_in_hash_key) @_s .) @_a .) @_p . (call_expression_with_spaced_args . (call_expression_with_bareword !package_name function_name: (identifier) @name) . (block) @def.function) (#eq? @_s "sub"))
(ERROR (package_statement !body (package_name) @owner) @_o (call_expression_with_spaced_args (arguments (keywords_in_hash_key) @_s .) @_a .) @_p . (call_expression_with_spaced_args . (call_expression_with_bareword !package_name function_name: (identifier) @name) . (block) @def.method) (#eq? @_s "sub"))
; sub 이름 ($$) — sub 가 이름으로 읽힌 것
(ERROR (identifier) @_s . (identifier) @name @def.function (#eq? @_s "sub"))
(ERROR (package_statement !body (package_name) @owner) @_o (identifier) @_s . (identifier) @name @def.method (#eq? @_s "sub"))
(ERROR (identifier) @_s . (call_expression_with_spaced_args . (call_expression_with_bareword !package_name function_name: (identifier) @name) @def.function) (#eq? @_s "sub"))
(ERROR (package_statement !body (package_name) @owner) @_o (identifier) @_s . (call_expression_with_spaced_args . (call_expression_with_bareword !package_name function_name: (identifier) @name) @def.method) (#eq? @_s "sub"))
(ERROR (identifier) @_s . (call_expression_with_bareword !package_name function_name: (identifier) @name) @def.function (#eq? @_s "sub"))
(ERROR (package_statement !body (package_name) @owner) @_o (identifier) @_s . (call_expression_with_bareword !package_name function_name: (identifier) @name) @def.method (#eq? @_s "sub"))
; 못 읽은 조각 하나에 `sub 이름` 이 통째로 든 것 · 앞 sub 의 몸 안으로 말려 든 것
((ERROR "sub" @_s . (identifier) @name @def.function .) @_e (#match? @_e "(^|[\\s;}])sub\\s+\\w+$"))
((ERROR (package_statement !body (package_name) @owner) @_o "sub" @_s . (identifier) @name @def.method .) @_e (#match? @_e "(^|[\\s;}])sub\\s+\\w+$"))
(ERROR "sub" @_s . (identifier) @name . (block) @def.function)
(ERROR (package_statement !body (package_name) @owner) @_o "sub" @_s . (identifier) @name . (block) @def.method)
(ERROR "}" @_a . "sub" @_s . (identifier) @name @def.function . "{" @_b)
(ERROR (package_statement !body (package_name) @owner) @_o "}" @_a . "sub" @_s . (identifier) @name @def.method . "{" @_b)
(ERROR ";" @_a . "sub" @_s . (identifier) @name @def.function . "{" @_b)
(ERROR (package_statement !body (package_name) @owner) @_o ";" @_a . "sub" @_s . (identifier) @name @def.method . "{" @_b)
((identifier) @_s . (identifier) @name @def.function (#eq? @_s "sub"))
((identifier) @_s . (call_expression_with_spaced_args . (call_expression_with_bareword !package_name function_name: (identifier) @name) @def.function) (#eq? @_s "sub"))
((identifier) @_s . (call_expression_with_bareword !package_name function_name: (identifier) @name) @def.function (#eq? @_s "sub"))
; 부모 — use base qw(…) · use parent qw(…) · use parent 'Foo' · use parent -norequire, 'Foo'
; (따옴표 글은 안쪽 노드가 없어 글 통째로 잡고 lang.json base_unquote 로 따옴표를 뗀다)
(_ (package_statement !body (package_name) @name) @def.class
  (use_no_statement package_name: (package_name) @_b (word_list_qw (list_item) @base)) (#any-of? @_b "base" "parent"))
(_ (package_statement !body (package_name) @name) @def.class
  (use_parent_statement (word_list_qw (list_item) @base)))
(_ (package_statement !body (package_name) @name) @def.class
  (use_no_statement package_name: (package_name) @_b [(string_single_quoted) (string_double_quoted)] @base) (#any-of? @_b "base" "parent"))
(_ (package_statement !body (package_name) @name) @def.class
  (use_parent_statement [(string_single_quoted) (string_double_quoted)] @base))
; 못 읽은 자리로 묶인 파일의 부모
(ERROR (package_statement !body (package_name) @name) @def.class
  (use_no_statement package_name: (package_name) @_b (word_list_qw (list_item) @base)) (#any-of? @_b "base" "parent"))
(ERROR (package_statement !body (package_name) @name) @def.class
  (use_parent_statement (word_list_qw (list_item) @base)))
(ERROR (package_statement !body (package_name) @name) @def.class
  (use_no_statement package_name: (package_name) @_b [(string_single_quoted) (string_double_quoted)] @base) (#any-of? @_b "base" "parent"))
(ERROR (package_statement !body (package_name) @name) @def.class
  (use_parent_statement [(string_single_quoted) (string_double_quoted)] @base))

; 부름 — f() · Foo::Bar::f() · $obj->m() · Foo::Bar->m() · $self->SUPER::m()
;  받는 쪽 없는 부름은 괄호 · 인자가 붙은 것만(맨 이름은 해시 열쇠 · 클래스 이름 글과 가리지 못한다). 내장 함수는 같은 이름 sub 가 있어도 내장이 불린다
(call_expression_with_args_with_brackets (call_expression_with_bareword !package_name function_name: (identifier) @name)
  (#not-any-of? @name "delete" "exists" "defined" "undef" "push" "pop" "shift" "unshift" "splice" "keys" "values" "each" "print" "printf" "sprintf" "say" "die" "warn" "return" "ref" "bless" "open" "close" "binmode" "read" "write" "join" "split" "map" "grep" "sort" "reverse" "length" "substr" "index" "rindex" "lc" "uc" "lcfirst" "ucfirst" "time" "local" "eval" "do" "require" "wantarray" "scalar" "exit" "sleep" "chomp" "chop" "chr" "ord" "hex" "oct" "abs" "int" "sqrt" "rand" "srand" "unlink" "mkdir" "rmdir" "opendir" "readdir" "closedir" "select" "sysread" "syswrite" "sysopen" "seek" "tell" "eof" "stat" "lstat" "caller" "pos" "quotemeta" "pack" "unpack" "wait" "waitpid" "system" "exec" "fork" "kill" "alarm" "chmod" "chown" "rename" "glob" "getc" "vec" "lock" "tie" "untie" "tied" "send" "recv" "socket" "connect" "bind" "listen" "accept" "shutdown" "fileno" "flock" "truncate" "fcntl" "ioctl" "pipe" "umask" "chdir" "localtime" "gmtime" "times" "exp" "log" "sin" "cos" "atan2" "sprintf" "lc" "qw" "not" "defined" "utime" "link" "symlink" "readlink" "format" "study" "dump" "goto" "last" "next" "redo")) @call
(call_expression_with_spaced_args (call_expression_with_bareword !package_name function_name: (identifier) @name)
  (#not-any-of? @name "delete" "exists" "defined" "undef" "push" "pop" "shift" "unshift" "splice" "keys" "values" "each" "print" "printf" "sprintf" "say" "die" "warn" "return" "ref" "bless" "open" "close" "binmode" "read" "write" "join" "split" "map" "grep" "sort" "reverse" "length" "substr" "index" "rindex" "lc" "uc" "lcfirst" "ucfirst" "time" "local" "eval" "do" "require" "wantarray" "scalar" "exit" "sleep" "chomp" "chop" "chr" "ord" "hex" "oct" "abs" "int" "sqrt" "rand" "srand" "unlink" "mkdir" "rmdir" "opendir" "readdir" "closedir" "select" "sysread" "syswrite" "sysopen" "seek" "tell" "eof" "stat" "lstat" "caller" "pos" "quotemeta" "pack" "unpack" "wait" "waitpid" "system" "exec" "fork" "kill" "alarm" "chmod" "chown" "rename" "glob" "getc" "vec" "lock" "tie" "untie" "tied" "send" "recv" "socket" "connect" "bind" "listen" "accept" "shutdown" "fileno" "flock" "truncate" "fcntl" "ioctl" "pipe" "umask" "chdir" "localtime" "gmtime" "times" "exp" "log" "sin" "cos" "atan2" "sprintf" "lc" "qw" "not" "defined" "utime" "link" "symlink" "readlink" "format" "study" "dump" "goto" "last" "next" "redo")) @call
(call_expression_with_args_with_brackets (call_expression_with_bareword package_name: (package_name) @recv.type function_name: (identifier) @name)) @call
(call_expression_with_spaced_args (call_expression_with_bareword package_name: (package_name) @recv.type function_name: (identifier) @name)) @call
;  $base->m 의 $base 는 값이다 — 꾸러미 Foo::Base 의 끝 이름(base)과 글자가 같아도 그 꾸러미로 가지 않게 이름 받는 쪽만 @recv.type(lang.json value_recv)
(method_invocation object: (_) @recv (arrow_operator) . function_name: (identifier) @name) @call
((method_invocation object_return_value: (_) @recv (arrow_operator) . function_name: (identifier) @name) @call (#not-kind? @recv "package_variable" "method_invocation"))
(method_invocation object_return_value: (package_variable) @recv.type (arrow_operator) . function_name: (identifier) @name) @call
; Foo->new(…)->m() — new 가 돌려준 것은 Foo 의 값이니 m 은 Foo 에서 찾는다. 다른 메서드가 돌려준 값은 타입을 모른다(Foo->get->m)
(method_invocation object_return_value: (method_invocation package_name: (_) @recv.type function_name: (identifier) @_n) (arrow_operator) . function_name: (identifier) @name
  (#eq? @_n "new")) @call
(method_invocation object_return_value: (method_invocation function_name: (identifier) @_n) @recv (arrow_operator) . function_name: (identifier) @name
  (#not-eq? @_n "new")) @call
(method_invocation object_return_value: (method_invocation !package_name function_name: (identifier) @_n) @recv (arrow_operator) . function_name: (identifier) @name
  (#eq? @_n "new")) @call
(method_invocation package_name: (_) @recv.type (arrow_operator) . function_name: (identifier) @name) @call
(method_invocation (super) @recv function_name: (identifier) @name) @call

; 변수에 든 만든 값(my $x = Foo::Bar->new(…))과 제 꾸러미 이름으로 부른 자리는 나무를 걸어 모은다(src/extract/perl.rs, lang.json new_vars)

; 가져오기 — use Foo::Bar qw(a b) 는 고른 이름, 목록 없는 use Foo::Bar; 는 @EXPORT 를 다 연다고 본다
(use_no_statement package_name: (package_name) @module (word_list_qw (list_item) @item)
  (#not-any-of? @module "base" "parent" "lib" "constant" "vars" "overload" "feature" "strict" "warnings")) @import
(use_no_statement package_name: (package_name) @module .
  (#not-any-of? @module "base" "parent" "lib" "constant" "vars" "overload" "feature" "strict" "warnings" "utf8" "integer" "bytes" "open" "fields" "if")) @import
; use Foo () · use base qw(Foo) 는 파일만 싣고 이름을 열지 않는다(@alias 를 목록 노드에 달아 이름을 열지 않게)
(use_no_statement package_name: (package_name) @module . (array) @alias .) @import
(use_no_statement package_name: (package_name) @_b (word_list_qw (list_item) @module) @alias (#any-of? @_b "base" "parent")) @import
(use_parent_statement (word_list_qw (list_item) @module) @alias) @import
; use parent 'Foo' · use base "Foo" — 그 파일을 싣는다(-norequire 가 앞에 있으면 싣지 않으니 뺀다)
(use_no_statement package_name: (package_name) @_b [(string_single_quoted) (string_double_quoted)] @module @alias (#any-of? @_b "base" "parent")) @import
(use_parent_statement . [(string_single_quoted) (string_double_quoted)] @module @alias) @import
(require_statement package_name: (package_name) @module) @import
(call_expression_with_spaced_args (call_expression_with_bareword function_name: (identifier) @_d)
  args: (arguments . [(string_single_quoted) (string_double_quoted)] @path .) (#any-of? @_d "do" "require")) @import
