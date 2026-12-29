; 정의 — function(이름 …) · macro(이름 …). 이름은 첫 인자
(function_def (function_command (argument_list . (argument (unquoted_argument) @name)))) @def.function
(macro_def (macro_command (argument_list . (argument (unquoted_argument) @name)))) @def.macro

; 부름 — 명령 이름. 내장 명령(set · message …)은 같은 이름 function · macro 가 저장소에 없으면 잇지 않는다
(normal_command (identifier) @name) @call

; 가져오기 — include(파일 · 모듈) 첫 인자. 줄은 인자의 줄
((normal_command (identifier) @_c
   (argument_list . (argument [(unquoted_argument) (quoted_argument)] @path) @import))
  (#match? @_c "^(?i:include)$"))
; add_subdirectory(폴더) → 그 폴더의 CMakeLists.txt
((normal_command (identifier) @_c
   (argument_list . (argument [(unquoted_argument) (quoted_argument)] @path) @import))
  (#match? @_c "^(?i:add_subdirectory)$"))
; 가리킴 — 소스 · 틀 파일을 적는 명령의 인자 가운데 소스 확장자로 끝나는 것
((normal_command (identifier) @_c
   (argument_list (argument [(unquoted_argument) (quoted_argument)] @path) @import))
  (#match? @_c "^(?i:add_executable|add_library|target_sources|set|list|configure_file|set_source_files_properties|install)$")
  (#match? @path "[.](c|cc|cpp|cxx|h|hh|hpp|hxx|cu|m|mm|f|f90|F90|asm|s|S|proto|ui|qrc|in|py|sh)\"?$"))
