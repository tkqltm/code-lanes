; Scheme(R7RS · R6RS · Guile · Chicken) — 모든 목록이 같은 꼴(list)이라 머리 낱말과 자리로 가른다.
; 부름은 ( 로 여는 목록만 — [ ] 는 묶기 · 갈래(let · cond)에 쓰는 관례라 부름이 아니다.

; 정의 — (define (f x) …) · (define f (lambda …))
(list . (symbol) @_d . (list . (symbol) @name) (#match? @_d "^(define|define\\*|define-public|define\\*-public|define-inline|define-integrable)$")) @def.function
(list . (symbol) @_d . (symbol) @name . (list . (symbol) @_l) (#match? @_d "^(define|define-public|define-inline)$") (#match? @_l "^(lambda|lambda\\*|λ|case-lambda|named-lambda)$")) @def.function
; (define x 값) — 맨 위 · define-library · begin · cond-expand 갈래 안만(@outer: 함수 안 define 은 지역 이름이라 뺀다). 값이 목록(부름 결과 · let · 감싼 함수)이면 부를 수 있는 값(function),
; 나머지(수 · 글자 · 다른 이름의 별칭)는 값(const) — 같은 자리는 부를 수 있는 쪽만 남는다(클로저 질의와 같은 규칙)
(list . (symbol) @_d . (symbol) @name . (_) (#any-of? @_d "define" "define-public")) @def.const @listed @outer
(list . (symbol) @_d . (symbol) @name . (list) (#any-of? @_d "define" "define-public")) @def.function @outer
; 매크로
(list . (symbol) @_d . [(symbol) @name (list . (symbol) @name)] (#match? @_d "^(define-syntax|define-syntax-rule|define-macro|define-public-macro|defmacro)$")) @def.macro
; 레코드 — 타입 이름은 찾기에만 나온다(부르는 것은 만드는 함수다. 이름 자리가 목록인데 뒤에 아무것도 없으면 이름을 늘어놓은 자료 목록이다) · 만드는 함수 · 판별 함수 · 읽고 쓰는 함수
(list . (symbol) @_r . (symbol) @name (#eq? @_r "define-record-type")) @def.type @listed
(list . (symbol) @_r . (list . (symbol) @name) . (_) (#eq? @_r "define-record-type")) @def.type @listed
(list . (symbol) @_r . (_) . (list . (symbol) @name) (#eq? @_r "define-record-type")) @def.function
(list . (symbol) @_r . (_) . (_) . (symbol) @name (#eq? @_r "define-record-type")) @def.function
(list . (symbol) @_r . (_) . (_) . (_) (list . (symbol) . (symbol) @name) (#eq? @_r "define-record-type")) @def.function
(list . (symbol) @_r . (_) . (_) . (_) (list . (symbol) . (symbol) . (symbol) @name) (#eq? @_r "define-record-type")) @def.function

; 부름 — 맨 위 · 머리가 낱말인 목록의 둘째(정의 머리 · 매개변수 목록은 뺀다) · 셋째 뒤(필드 · 모듈 이름 목록 · 글자 그대로는 뺀다)
(program (list . (symbol) @name) @call (#match? @call "^\\(") (#not-match? @name "^(set!|[<>=]+)$"))
(list . (symbol) @_h . (list . (symbol) @name) @call
  (#match? @call "^\\(")
  (#not-match? @_h "^(define|define[-/*:+].*|lambda\\*?|λ|case-lambda|named-lambda|quote|quasiquote|syntax|quasisyntax|syntax-rules|er-macro-transformer|ir-macro-transformer|rsc-macro-transformer|sc-macro-transformer|import|export|library|module|use-modules|only|except|prefix|rename|cond|case|guard|receive|cond-expand|else|include|include-ci|load)$")
  (#not-match? @name "^(set!|[<>=]+)$"))
(list . (symbol) @_h . (_) (list . (symbol) @name) @call
  (#match? @call "^\\(")
  (#not-match? @_h "^(define-record-type|define-library|define-module|library|module|use-modules|import|export|only|except|prefix|rename|quote|quasiquote|syntax|quasisyntax|syntax-rules|syntax-case|cond|case|cond-expand)$")
  (#not-match? @name "^(set!|[<>=]+)$"))
; cond 갈래의 시험과 몸 · case 갈래의 몸(첫 칸은 값 목록)
(list . (symbol) @_c (list (list . (symbol) @name) @call) (#eq? @_c "cond") (#match? @call "^\\(") (#not-match? @name "^(set!|[<>=]+)$"))
(list . (symbol) @_c (list . (_) (list . (symbol) @name) @call) (#match? @_c "^(case|cond-expand)$") (#match? @call "^\\(") (#not-match? @name "^(set!|[<>=]+)$"))

; 가져오기 — (load "a.scm") · (include "a.scm")
(list . (symbol) @_l . (string) @path @import @open (#match? @_l "^(load|load-relative|include|include-ci|include-relative|include-lib)$"))
; 라이브러리 이름 목록 (a b) — R7RS · R6RS (import (a b) (only (c d) f)), Guile (use-modules (a b)) · #:use-module (a b)
(list . (symbol) @_i (list . (symbol) . (_)) @module @import @open (#match? @_i "^(import|use-modules)$") (#not-match? @module "^\\((only|except|prefix|rename|for)[ \\t\\n]"))
(list . (symbol) @_i (list . (symbol) @_o . (list . (symbol) . (_)) @module @import @open) (#match? @_i "^(import|use-modules)$") (#match? @_o "^(except|prefix|rename|for)$"))
(list . (symbol) @_i (list . (symbol) @_o . (list . (symbol) . (_)) @module @import (symbol)* @item) (#eq? @_i "import") (#eq? @_o "only"))
(list . (symbol) @_i (list . (list . (symbol) . (_)) @module @import @open) (#eq? @_i "use-modules"))
(list . (symbol) @_d (keyword) @_k . (list . (symbol) . (_)) @module @import @open (#eq? @_d "define-module") (#eq? @_k "#:use-module"))
(list . (symbol) @_d (keyword) @_k . (list . (list . (symbol) . (_)) @module @import @open) (#eq? @_d "define-module") (#eq? @_k "#:use-module"))
