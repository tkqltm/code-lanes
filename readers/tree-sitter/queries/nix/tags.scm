; 정의 — 이름 붙은 함수: `name = arg: …` · `name = { a, b }: …` (let · 속성 집합 안의 함수 값 묶음). 값이 함수 꼴일 때만 잡는다(`name = "x"` · `name = { … }` 는 값이라 정의가 아니다)
(binding attrpath: (attrpath . (identifier) @name .) expression: (function_expression)) @def.function

; 가져오기 — 저장소 안 상대 경로(./ · ../)만. <nixpkgs> · /절대 경로 · ./. + "/x" 같은 식은 잡지 않는다
; import ./x.nix · import ./dir(→ dir/default.nix)
((apply_expression function: (variable_expression name: (identifier) @_f) argument: (path_expression) @path) @import
  (#eq? @_f "import") (#match? @path "^[.][.]?/"))
; callPackage ./x.nix { } · pkgs.callPackage ./dir { }
((apply_expression function: (variable_expression name: (identifier) @_f) argument: (path_expression) @path) @import
  (#any-of? @_f "callPackage" "callPackages") (#match? @path "^[.][.]?/"))
((apply_expression function: (select_expression attrpath: (attrpath (identifier) @_f .)) argument: (path_expression) @path) @import
  (#any-of? @_f "callPackage" "callPackages") (#match? @path "^[.][.]?/"))
; NixOS 모듈 목록 — imports = [ ./a.nix ] · modules = [ ./host.nix ](nixosSystem)
((binding attrpath: (attrpath . (identifier) @_i .) expression: (list_expression element: (path_expression) @path @import))
  (#any-of? @_i "imports" "modules") (#match? @path "^[.][.]?/"))
