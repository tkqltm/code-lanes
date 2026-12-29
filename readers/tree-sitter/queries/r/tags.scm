; 정의 — f <- function(…) · f = function(…). 점은 이름 글자(print.foo · is.null — lang.json ident)
; 맨 위 정의만 부를 수 있는 함수. 함수 안 함수(닫힘)는 그 파일 안 이름 가리기에만 쓴다(@def.const — 과녁이 되지 않음)
(program (binary_operator lhs: [(identifier) (string)] @name rhs: (function_definition)) @def.function)
(binary_operator lhs: [(identifier) (string)] @name rhs: (function_definition)) @def.const @listed
; R6 · RC 클래스 — 안의 list(m = function …) 가 메서드, inherit = 부모
(binary_operator lhs: (identifier) @name
  rhs: (call function: [(identifier) (namespace_operator)] @_f) (#match? @_f "(R6Class|setRefClass)$")) @def.class
(binary_operator lhs: (identifier) @name
  rhs: (call function: [(identifier) (namespace_operator)] @_f arguments: (arguments (argument name: (identifier) @_i value: (identifier) @base)))
  (#match? @_f "(R6Class|setRefClass)$") (#any-of? @_i "inherit" "contains")) @def.class
(call function: [(identifier) (namespace_operator)] @_f
  arguments: (arguments (argument value: (call arguments: (arguments (argument name: (identifier) @name value: (function_definition)) @def.function))))
  (#match? @_f "(R6Class|setRefClass)$"))
; 이름 붙인 객체의 함수 — GeomBar <- ggproto("GeomBar", Geom, draw = function…) · handler <- list(add = function…) · S7 new_class(…). 대입한 이름이 담는 곳
(binary_operator lhs: (identifier) @owner
  rhs: (call function: [(identifier) (namespace_operator)] @_f arguments: (arguments (argument name: (identifier) @name value: (function_definition)) @def.method))
  (#match? @_f "(^|::)(ggproto|proto|new_class|list)$"))

; 부름 — pkg::f() 는 밖 꾸러미로 본다(읽지 않음)
(call function: (identifier) @name
  (#not-any-of? @name "source" "library" "require" "requireNamespace" "suppressPackageStartupMessages" "function" "c" "list" "print" "paste" "paste0" "length" "stop" "warning" "message" "invisible" "return")) @call
(call function: (extract_operator lhs: (_) @recv rhs: (identifier) @name) (#not-eq? @name "new")) @call
(call function: (extract_operator lhs: (identifier) @name rhs: (identifier) @_n) (#eq? @_n "new")) @new
; R 에 딸린 꾸러미(base · stats · utils)나 dplyr · purrr 에도 있는 이름 — 저장소의 다른 스크립트가 같은 이름을 하나 두었어도 부른 것이 그것인지 모른다. 짐작까지만
((call function: (identifier) @unsure)
  (#any-of? @unsure "filter" "lag" "lead" "select" "mutate" "summarise" "summarize" "arrange" "rename" "pull" "count" "n" "first" "last" "between" "coalesce" "desc" "plot" "hist" "boxplot" "barplot" "lines" "points" "legend" "summary" "mean" "median" "var" "sd" "sum" "min" "max" "range" "table" "merge" "order" "sort" "unique" "rev" "apply" "sapply" "lapply" "vapply" "mapply" "head" "tail" "subset" "transform" "with" "within" "update" "predict" "fitted" "residuals" "scale" "dist" "cor" "cov" "density" "quantile" "step" "reshape" "aggregate" "str" "format" "cat" "write" "read.csv" "read.table" "read_csv" "write.csv" "load" "save" "file" "exists" "get" "assign" "rm" "eval" "parse" "match" "which" "names" "dim" "nrow" "ncol" "t" "matrix" "data.frame" "factor" "levels" "strsplit" "gsub" "sub" "grepl" "regexpr" "sprintf" "nchar" "substr" "toupper" "tolower" "trimws" "identity" "trim" "log" "exp" "round" "seq" "rep" "cut" "split" "unsplit" "stack" "by" "nlevels" "reorder" "relevel" "mode" "show" "View" "install.packages" "set.seed" "sample" "runif" "rnorm" "rbind" "cbind" "append" "setdiff" "union" "intersect" "is.na" "is.null" "ifelse" "switch" "any" "all" "Sys.time" "proc.time" "system.time" "map" "walk" "reduce" "keep" "discard" "compact"))

; 변수 타입 — x <- Foo$new()
(binary_operator lhs: (identifier) @name
  rhs: (call function: (extract_operator lhs: (identifier) @type rhs: (identifier) @_n)) (#eq? @_n "new")) @var

; 값 이름(@value) — 매개변수 · 함수를 돌려줄 수 있는 식을 넣은 이름. 여기서 보이는 이 이름을 부른 것은 저장소의 같은 이름 함수가 아닐 수 있다(lang.json hide_scopes)
(parameter name: (identifier) @name) @value
(binary_operator lhs: (identifier) @name operator: ["<-" "=" "<<-"] rhs: [(call) (identifier) (extract_operator) (namespace_operator) (subset) (subset2) (if_statement) (braced_expression)]) @value
(binary_operator operator: "->" rhs: (identifier) @name) @value
(for_statement variable: (identifier) @name @value)

; 가져오기 — source("R/x.R"): 쓴 파일 폴더 → 저장소 뿌리(작업 폴더). 이름을 다 연다. library() 는 밖 꾸러미
(call function: (identifier) @_s arguments: (arguments . (argument value: (string content: (string_content) @path)))
  (#any-of? @_s "source" "sys.source")) @import

; 값의 이름(찾기에만 나열 — @def.value): 파일 맨 위의 대입. 함수 · 부름의 인자(`test_that(…, { x <- 1 })`) 안의 것은 읽개가 버린다(lang.json value_block). 함수는 위의 @def.function 이 잡는다
(binary_operator lhs: [(identifier) (string)] @name operator: ["<-" "<<-" "="]) @def.value
(binary_operator operator: ["->" "->>"] rhs: (identifier) @name) @def.value
; 값의 이름 끝
