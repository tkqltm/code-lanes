; 정의 — 이 go.mod 가 여는 모듈
(module_directive (module_path) @name) @def.module

; 가져오기 — replace a => ./b · ../b: 그 폴더의 go.mod. 판이 붙은 다른 모듈(module_path + version)은 잡지 않는다.
((replace_spec to_path: (file_path) @path) @import
  (#match? @path "^[\"`]?[.][.]?(/|[\"`]?$)"))
