; 가져오기 — module "x" { source = "./modules/x" } · Terragrunt terraform { source = "../modules//x" }: 저장소 안 폴더(./ · ../ 로 시작하는 것만)
; 레지스트리 주소 · git:: · ${…} 가 든 글은 잡지 않는다. 리소스 · 변수 참조(aws_x.y.id · var.x · module.x.out)는 부름이 아니라 읽지 않는다.
((block (identifier) @_b
   (body (attribute (identifier) @_s
     (expression (literal_value (string_lit . (quoted_template_start) . (template_literal) @path . (quoted_template_end) .)))) @import))
  (#any-of? @_b "module" "terraform")
  (#eq? @_s "source")
  (#match? @path "^[.][.]?/"))

; 정의 — 맨 위에 이름을 붙여 둔 블록. resource · data 는 두 번째 이름(aws_s3_bucket.logs 의 logs), variable · output · module · provider 는 첫 이름.
; 이 언어에는 함수가 없다 — 찾기(find)가 나열하는 갈래 가운데 클래스로 적는다(이름 하나가 찾아지게). 가리킴(var.x · module.x.out)은 읽지 않아 선은 늘지 않는다.
; 블록 안에 든 같은 이름 블록(resource 안의 data { } 같은 설정 블록)은 선언이 아니라 맨 위 것만 잡는다.
(config_file (body (block . (identifier) @_k . (string_lit) . (string_lit (template_literal) @name)) @def.class
  (#any-of? @_k "resource" "data")))
(config_file (body (block . (identifier) @_k . (string_lit (template_literal) @name)) @def.class
  (#any-of? @_k "variable" "output" "module" "provider")))
