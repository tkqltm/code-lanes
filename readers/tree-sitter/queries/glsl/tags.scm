; 정의 — 몸 있는 함수 · 원형 · 매크로 · 구조체 · 인터페이스 블록
(function_definition (function_declarator name: (identifier) @name parameters: (parameter_list)? @args)) @def.function
(declaration (function_declarator name: (identifier) @name parameters: (parameter_list)? @args)) @def.proto
(preproc_function_def name: (identifier) @name) @def.macro
(preproc_def name: (identifier) @name) @def.const
(struct_specifier name: (identifier) @name (field_declaration_list)) @def.class
(declaration name: (identifier) @name (field_declaration_list)) @def.type

; 부름 — 이름만 쓴 부름. vec3(…) 같은 내장 타입 만들기와 x.length() 는 잡지 않는다
; 내장 함수 이름은 빼서, 내장을 다시 정의(겹쳐 쓰기)한 저장소 함수에 내장 부름이 붙지 않게 한다
((function_call function: (identifier) @name arguments: (argument_list) @args) @call
  (#not-match? @name "^(radians|degrees|sin|cos|tan|asin|acos|atan|sinh|cosh|tanh|asinh|acosh|atanh|pow|exp|log|exp2|log2|sqrt|inversesqrt|abs|sign|floor|trunc|round|roundEven|ceil|fract|mod|modf|min|max|clamp|mix|step|smoothstep|isnan|isinf|floatBitsToInt|floatBitsToUint|intBitsToFloat|uintBitsToFloat|fma|frexp|ldexp|length|distance|dot|cross|normalize|faceforward|reflect|refract|matrixCompMult|outerProduct|transpose|determinant|inverse|lessThan|lessThanEqual|greaterThan|greaterThanEqual|equal|notEqual|any|all|not|bitfieldExtract|bitfieldInsert|bitfieldReverse|bitCount|findLSB|findMSB|textureSize|textureLod|textureOffset|texture|textureProj|texelFetch|textureGrad|textureGather|texture1D|texture2D|texture3D|textureCube|texture2DProj|texture2DLod|textureCubeLod|shadow2D|imageSize|imageLoad|imageStore|dFdx|dFdy|fwidth|barrier|memoryBarrier|EmitVertex|EndPrimitive|subpassLoad)$"))

; 넣기 — #include · #moj_import "x" · <x>
((preproc_call directive: (preproc_directive) @_d argument: (preproc_arg) @path) @import
  (#match? @_d "^#[ \t]*(include|moj_import)$")
  (#match? @path "^[\"<]"))
; #pragma include "x"
((preproc_pragma argument: (preproc_arg) @path) @import
  (#match? @path "^include[ \t]+\""))
