; 정의
; 셰이더 — 이름이 하나면 몸 전체가 정의(안 변수의 담는 곳). 이름이 여럿이면(shader a, b { … }) 이름 노드만 정의로 —
; 한 몸을 여러 이름이 함께 쓰므로 안 변수를 한 이름 아래에 두지 않는다(a 안에 b 가 든 것처럼 보이지 않게)
((shader_declaration name: (identifier) @name) @def.class
  (#match? @def.class "^shader[ \t\r\n]+[A-Za-z_0-9]+([ \t\r\n]|//[^\n]*|/[*]([^*]|[*][^/])*[*]/)*[{]"))
((shader_declaration name: (identifier) @name @def.class) @_s
  (#not-match? @_s "^shader[ \t\r\n]+[A-Za-z_0-9]+([ \t\r\n]|//[^\n]*|/[*]([^*]|[*][^/])*[*]/)*[{]"))
(block_declaration name: (identifier) @name) @def.class
(macro_definition name: (identifier) @name parameters: (macro_parameters) @args) @def.macro
(variable_declaration !modifier name: (identifier) @name) @def.const @listed
(variable_declaration modifier: ["literal" "static" "dynamic"] name: (identifier) @name) @def.const @listed
(sampler_declaration name: (identifier) @name) @def.const @listed
(bool_declaration name: (identifier) @name) @def.const @listed
[
  (render_pass_declaration name: (identifier) @name)
  (render_pass_group_declaration name: (identifier) @name)
  (framebuffer_layout_declaration name: (identifier) @name)
] @def.class

; 부름 — 매크로
(macro_call macro: (identifier) @name arguments: (macro_arguments) @args) @call

; 넣기
(include_directive path: (string) @path) @import

; 블록 쓰기 — supports global_frame;
(supports_statement block: (identifier) @name) @call
