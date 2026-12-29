; 정의
(function_statement (function_name) @name) @def.function
(class_statement . (simple_name) @name) @def.class
(class_statement . (simple_name) @name (simple_name) @base) @def.class
(class_method_definition (simple_name) @name) @def.function

; 부름 — 명령(cmdlet · 함수) 이름. Write-Host 같은 내장은 저장소에 정의가 없으니 잇지 않는다
(command command_name: (command_name) @name
  (#not-any-of? @name "using" "Import-Module" "Export-ModuleMember" "Set-StrictMode" "Write-Host" "Write-Output" "Write-Verbose" "Write-Error" "Write-Warning")) @call
(invokation_expression (variable) @recv (member_name (simple_name) @name) (argument_list)) @call
; [T]::M() — T 는 값이 아니라 타입 이름(@recv.type): 저장소 클래스면 그 안에서, 아니면([string] · [System.IO.Path]) 멈춘다
(invokation_expression (type_literal (type_spec (type_name) @recv.type)) (member_name (simple_name) @name) (argument_list) (#not-match? @name "^[Nn]ew$")) @call
(invokation_expression (type_literal (type_spec (type_name) @name)) (member_name (simple_name) @_n) (argument_list) (#match? @_n "^[Nn]ew$")) @new

; 변수 타입 — param([Cart]$c) · [Cart]$c = …
(script_parameter (attribute_list (attribute (type_literal (type_spec (type_name) @type)))) (variable) @name) @var

; 가져오기 — . 파일(같은 범위에 넣음) · using module · Import-Module. 경로 앞 $PSScriptRoot 는 쓴 파일 폴더
(command (command_invokation_operator) @_op @open command_name: (command_name_expr [(command_name) (path_command_name) (string_literal) (member_access)] @path) (#eq? @_op ".")) @import
(command command_name: (command_name) @_u @open command_elements: (command_elements (generic_token) @_m (command_argument_sep) (generic_token) @path)
  (#eq? @_u "using") (#eq? @_m "module")) @import
(command command_name: (command_name) @_im @open command_elements: (command_elements [(generic_token) (array_literal_expression (unary_expression (string_literal)))] @path)
  (#match? @_im "^[Ii]mport-[Mm]odule$")) @import
