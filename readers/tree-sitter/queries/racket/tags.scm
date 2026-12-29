; Racket — 모든 목록이 같은 꼴(list)이라 머리 낱말과 자리로 가른다.
; 부름은 ( 로 여는 목록만 — [ ] 는 묶기 · 갈래(let · cond · match)에 쓰는 관례라 부름이 아니다.

; 정의 — (define (f x) …) · (define ((f a) b) …)(함수를 돌려주는 함수) · (define f (lambda …)) · 클래스 안 define/public …
(list . (symbol) @_d . (list . (symbol) @name) (#match? @_d "^define([/+*][a-z+/-]*)?$")) @def.function
(list . (symbol) @_d . (symbol) @name . (list . (symbol) @_l) (#match? @_d "^define([/+*][a-z+/-]*)?$") (#match? @_l "^(lambda|λ|case-lambda|match-lambda\\*?|opt-lambda)$")) @def.function
(list . (symbol) @_d . (list . (list . (symbol) @name)) (#match? @_d "^define([/+*][a-z+/-]*)?$")) @def.function
; (define x 값) — 맨 위만(함수 안 define 은 지역 이름이라 뺀다). 값이 목록(부름 결과 · let · 감싼 함수)이면 부를 수 있는 값(function),
; 나머지(수 · 글자 · 다른 이름의 별칭)는 값(const) — 같은 자리는 부를 수 있는 쪽만 남는다(클로저 질의와 같은 규칙). define+provide 도 같은 꼴이다
(program (list . (symbol) @_d . (symbol) @name . (_)) @def.const @listed (#match? @_d "^define(\\+provide)?$"))
(program (list . (symbol) @_d . (symbol) @name . (list . (symbol) @_v)) @def.function (#match? @_d "^define(\\+provide)?$") (#not-match? @_v "^(class|class\\*)$"))
; (define/contract x 약속 값) — 셋째 칸은 값이 아니라 약속이다. 값이 lambda 이거나 약속이 함수 약속((-> a b) · (a . -> . b))일 때만 함수다
(program (list . (symbol) @_d . (symbol) @name . (_) . (_)) @def.const @listed (#match? @_d "^define(/contract(\\+provide)?|\\+provide/contract|\\+provide\\+safe)$"))
(program (list . (symbol) @_d . (symbol) @name . (_) . (list . (symbol) @_l)) @def.function (#match? @_d "^define(/contract(\\+provide)?|\\+provide/contract|\\+provide\\+safe)$") (#match? @_l "^(lambda|λ|case-lambda|match-lambda\\*?|opt-lambda)$"))
(program (list . (symbol) @_d . (symbol) @name . (list (symbol) @_c) . (_)) @def.function (#match? @_d "^define(/contract(\\+provide)?|\\+provide/contract|\\+provide\\+safe)$") (#match? @_c "^->[*i]?$"))
; 맨 위 (define-values (a b) …) 의 이름마다(버리는 자리 `_` 는 빼고) · (match-define (list a b) …) — 머리가 이름이 아니라 만드는 함수인 무늬만
(program (list . (symbol) @_d . (list (symbol) @name @def.const @listed)) (#eq? @_d "define-values") (#not-eq? @name "_"))
(program (list . (symbol) @_d . (list . (symbol) @_p (symbol) @name @def.const @listed)) (#eq? @_d "match-define") (#match? @_p "^(list\\*?|list-rest|cons|vector|values)$") (#not-match? @name "^(_+|\\.\\..*)$"))
; 부를 수 없는 이름을 정하는 꼴 — (define-runtime-path x "…") · 이름공간 닻 · 문법 매개변수 · 문법 갈래 · 매크로가 쓰는 값
(program (list . (symbol) @_d . [(symbol) @name (list . (symbol) @name)]) @def.const @listed (#match? @_d "^define-(runtime-path|namespace-anchor|syntax-parameter|(splicing-)?syntax-class|for-syntax)$"))
; 하위 모듈(module · module* · module+) · begin · begin-for-syntax 바로 안의 값 — 파일을 가져온 쪽에는 보이지 않으니 나열만 한다(@def.value: 부름 풀이가 못 본다).
; 함수 안 define 과 틀 #'(module …) 안의 것은 걸리지 않게 뿌리부터 적는다
(program (list . (symbol) @_m (list . (symbol) @_d . (symbol) @name . (_)) @def.value @listed)
  (#match? @_m "^(module[+*]?|begin|begin-for-syntax)$") (#match? @_d "^define(\\+provide|-runtime-path)?$"))
(program (list . (symbol) @_m (list . (symbol) @_n (list . (symbol) @_d . (symbol) @name . (_)) @def.value @listed))
  (#match? @_m "^(module[+*]?|begin|begin-for-syntax)$") (#match? @_n "^(module[+*]?|begin|begin-for-syntax)$") (#match? @_d "^define(\\+provide|-runtime-path)?$"))
(program (list . (symbol) @_m (list . (symbol) @_d . (list (symbol) @name @def.value @listed)))
  (#match? @_m "^(module[+*]?|begin|begin-for-syntax)$") (#eq? @_d "define-values") (#not-eq? @name "_"))
(program (list . (symbol) @_m (list . (symbol) @_d . [(symbol) @name (list . (symbol) @name)]) @def.value @listed)
  (#match? @_m "^(module[+*]?|begin|begin-for-syntax)$") (#match? @_d "^define-(namespace-anchor|syntax-parameter|(splicing-)?syntax-class|for-syntax)$"))
; 매크로
(list . (symbol) @_d . [(symbol) @name (list . (symbol) @name)] (#match? @_d "^(define-syntax|define-syntax-rule|define-simple-macro|define-syntax-parser|define-syntax-parse-rule)$")) @def.macro
; 구조체(이름이 만드는 함수) · 클래스
(list . (symbol) @_s . (symbol) @name (#match? @_s "^(struct|define-struct)$")) @def.class
(list . (symbol) @_s . (list . (symbol) @name) (#eq? @_s "define-struct")) @def.class
(list . (symbol) @_d . (symbol) @name . (list . (symbol) @_c . (symbol) @base) (#eq? @_d "define") (#match? @_c "^(class|class\\*)$")) @def.class

; 부름 — 맨 위 · 머리가 낱말인 목록의 둘째(정의 머리 · 매개변수 목록은 뺀다) · 셋째 뒤(필드 · 글자 그대로는 뺀다)
; set! · = · <= 같은 문법 · 내장과 define · define/… · define+… 정의 머리(위 정의 질의가 정의로 읽는 것)는 부름으로 잡지 않는다 — define-tag-function 같은 - 붙은 정의 매크로는 잡는다
(program (list . (symbol) @name) @call (#match? @call "^\\(") (#not-match? @name "^(set!|[<>=]+|define([/+*][a-z+/-]*)?)$"))
(list . (symbol) @_h . (list . (symbol) @name) @call
  (#match? @call "^\\(")
  (#not-match? @_h "^(define|define[-/*:+].*|lambda|λ|case-lambda|opt-lambda|require|provide|quote|quasiquote|syntax|quasisyntax|quote-syntax|syntax-rules|syntax-id-rules|syntax-case\\*?|syntax-parse|syntax-parser|struct|module[+*]?|:|cond|case|match\\*?|else)$")
  (#not-match? @name "^(set!|[<>=]+|define([/+*][a-z+/-]*)?)$"))
(list . (symbol) @_h . (_) (list . (symbol) @name) @call
  (#match? @call "^\\(")
  (#not-match? @_h "^(struct|define-struct|require|provide|quote|quasiquote|syntax|quasisyntax|quote-syntax|syntax-rules|syntax-id-rules|syntax-case\\*?|syntax-parse|syntax-parser|:|cond|case|match\\*?)$")
  (#not-match? @name "^(set!|[<>=]+|define([/+*][a-z+/-]*)?)$"))
; cond 갈래의 시험과 몸 · case · match 갈래의 몸(첫 칸은 값 · 무늬)
(list . (symbol) @_c (list (list . (symbol) @name) @call) (#eq? @_c "cond") (#match? @call "^\\(") (#not-match? @name "^(set!|[<>=]+|define([/+*][a-z+/-]*)?)$"))
(list . (symbol) @_c (list . (_) (list . (symbol) @name) @call) (#match? @_c "^(case|match\\*?|match-define)$") (#match? @call "^\\(") (#not-match? @name "^(set!|[<>=]+|define([/+*][a-z+/-]*)?)$"))
; 객체 — (send obj m …) · (super m …) · (new foo% …)
(list . (symbol) @_s . (_) @recv . (symbol) @name (#match? @_s "^(send|send/apply|send/keyword-apply)$")) @call
(list . (symbol) @recv . (symbol) @name (#eq? @recv "super")) @call
(list . (symbol) @_n . (symbol) @name (#match? @_n "^(new|make-object|instantiate)$")) @new

; 가져오기 — (require "a.rkt") · (require (only-in "a.rkt" f g)) · (require (prefix-in p: "a.rkt")) · (require pkg/sub)
(list . (symbol) @_r (string) @path @import @open (#eq? @_r "require"))
(list . (symbol) @_r (list . (symbol) @_w (string) @path @import @open) (#eq? @_r "require") (#match? @_w "^(file|for-syntax|for-template|for-label|except-in|prefix-in|rename-in)$"))
(list . (symbol) @_r (list . (symbol) @_w . (string) @path @import (symbol)* @item) (#eq? @_r "require") (#eq? @_w "only-in"))
(list . (symbol) @_r (symbol) @module @import @open (#eq? @_r "require") (#match? @module "^[^/]+/"))
(list . (symbol) @_r (list . (symbol) @_w (symbol) @module @import @open) (#eq? @_r "require") (#match? @_w "^(for-syntax|for-template|for-label|except-in|prefix-in|rename-in)$") (#match? @module "^[^/]+/"))
(list . (symbol) @_r (list . (symbol) @_w . (symbol) @module @import (symbol)* @item) (#eq? @_r "require") (#eq? @_w "only-in") (#match? @module "^[^/]+/"))
