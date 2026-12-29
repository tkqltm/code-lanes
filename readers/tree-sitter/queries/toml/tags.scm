; 정의 — [표] · [[표 배열]] 머리(module)와 맨 위 · 표 바로 아래의 키(const). 인라인 표 { … } 안 키는 값의 일부라 뺀다.
; 이름은 따옴표를 뗀 키 글(점 키 a.b 도 한 이름)이지만 읽개가 빈칸 · 탭을 뗀다("Gray 120" → Gray120).
; ( ' " ` [ { 가 남는 이름(따옴표 조각이 든 점 키 · 표 머리 a."b" 포함)과 빈 키 "" 는 빠진다
(table . [(bare_key) (quoted_key) (dotted_key)] @name) @def.module
(table_array_element . [(bare_key) (quoted_key) (dotted_key)] @name) @def.module
(document (pair . [(bare_key) (quoted_key) (dotted_key)] @name) @def.const)
(table (pair . [(bare_key) (quoted_key) (dotted_key)] @name) @def.const)
(table_array_element (pair . [(bare_key) (quoted_key) (dotted_key)] @name) @def.const)

; 가리킴 — 값 글은 따옴표가 붙은 채 견준다. 무늬(* ? [ {) · 빈칸 · 주소(://) · 앞이 / ~ 인 절대 경로 · 역빗금은 뺀다.
; 저장소에 그 파일이 없으면 줄이 없다(꼬리로 짐작하지 않는다)

; Cargo path = "…" — 의존 크레이트 폴더(→ 그 Cargo.toml) · [lib] · [[bin]] 의 소스 파일. 어느 표 · 인라인 표 안이든
((pair (bare_key) @_k (string) @path) @import
  (#eq? @_k "path")
  (#not-match? @path "[*?{}\\[\\]\\s\\\\]|://|^.[/~]|^.{0,2}$"))

; Cargo [workspace] members · default-members 의 폴더(→ 그 Cargo.toml). exclude 는 빠지는 것이라 잇지 않는다
((table . (bare_key) @_t (pair (bare_key) @_k (array (string) @path @import)))
  (#eq? @_t "workspace")
  (#any-of? @_k "members" "default-members")
  (#not-match? @path "[*?{}\\[\\]\\s\\\\]|://|^.[/~]|^.{0,2}$"))

; [package](Cargo) · [project](pyproject) 의 build · readme · license-file · workspace 파일 · 폴더
((table . (bare_key) @_t (pair (bare_key) @_k (string) @path) @import)
  (#any-of? @_t "package" "project")
  (#any-of? @_k "build" "readme" "license-file" "workspace")
  (#not-match? @path "[*?{}\\[\\]\\s\\\\]|://|^.[/~]|^.{0,2}$"))

; helix 테마: 맨 위 inherits = "부모" → 같은 폴더의 부모.toml. 표 안 inherits(Cargo [profile.x])는 프로필 이름이라 잡지 않는다
((document (pair (bare_key) @_k (string) @path) @import)
  (#eq? @_k "inherits")
  (#match? @path "^.[A-Za-z0-9_.-]+.$"))
