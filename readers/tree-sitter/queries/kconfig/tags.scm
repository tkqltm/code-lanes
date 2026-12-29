; 정의 — 타입(bool · tristate · int · def_bool …)을 적은 config · menuconfig, 타입이나 prompt 를 적은 choice 이름.
; 빌드하면 CONFIG_X 매크로가 되는 이름이라 def.macro(부를 수 있는 갈래여야 가리킴 줄이 난다)
(config name: (name . (symbol) @name) [(type_definition) (type_definition_default)]) @def.macro
(menuconfig name: (name . (symbol) @name) [(type_definition) (type_definition_default)]) @def.macro
(choice name: (name . (symbol) @name) [(type_definition) (type_definition_default) (input_prompt)]) @def.macro
; 타입 없는 config X(다른 곳의 기호에 default · select 를 더하는 덮어쓰기 — Zephyr Kconfig.defconfig)는 그 기호를 가리킨다.
; 타입을 적은 파일 자신은 같은 파일 정의가 있어 줄이 없다
(config name: (name . (symbol) @name @call))
(menuconfig name: (name . (symbol) @name @call))
(choice name: (name . (symbol) @name @call))

; 가리킴 — depends on · select · imply · default · if · visible if · range 식 안의 기호, configdefault 의 이름.
; y · n · m 과 수는 뺀다. 매크로 변수 대입의 왼쪽(FOO := x)은 기호가 아니다
([
   (dependencies (symbol) @name @call)
   (dependencies (name (symbol) @name @call))
   (reverse_dependencies (name (symbol) @name @call))
   (weak_reverse_dependencies (symbol) @name @call)
   (default_value (symbol) @name @call)
   (default_value (name (symbol) @name @call))
   (type_definition_default (symbol) @name @call)
   (type_definition_default (name (symbol) @name @call))
   (conditional_clause (symbol) @name @call)
   (conditional_clause (name (symbol) @name @call))
   (binary_expression (symbol) @name @call)
   (binary_expression (name (symbol) @name @call))
   (unary_expression (symbol) @name @call)
   (unary_expression (name (symbol) @name @call))
   (parenthesized_expression (symbol) @name @call)
   (parenthesized_expression (name (symbol) @name @call))
   (if (symbol) @name @call)
   (if (name (symbol) @name @call))
   (limiting_menu_display (symbol) @name @call)
   (limiting_menu_display (name (symbol) @name @call))
   (numerical_ranges (symbol) @name @call)
   (configdefault name: (name (symbol) @name @call))
 ]
  (#not-any-of? @name "y" "n" "m")
  (#not-match? @name "^-?([0-9]+|0[xX][0-9a-fA-F]+)$"))

; 가져오기 — 경로 글이 통째로 글일 때만("arch/$(ARCH)/Kconfig" 처럼 변수가 섞이면 잡지 않는다).
; source · osource 는 소스 나무 뿌리 기준(@module — lang.json module), rsource · orsource 는 쓴 파일 폴더 기준(@path)
((source "source" (string . (string_content) @module .)) @import (#not-match? @module "[$]"))
((source "osource" (string . (string_content) @module .)) @import (#not-match? @module "[$]"))
((source "rsource" (string . (string_content) @path .)) @import (#not-match? @path "[$]"))
((source "orsource" (string . (string_content) @path .)) @import (#not-match? @path "[$]"))
