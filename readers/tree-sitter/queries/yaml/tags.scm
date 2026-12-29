; 정의 — 닻(&이름)은 그 값 전체를 이름 붙인 것. 같은 파일의 별칭(*이름)이 이것을 가리킨다
(block_node (anchor (anchor_name) @name)) @def.macro
(flow_node (anchor (anchor_name) @name)) @def.macro

; 정의 — Kubernetes 꼴 문서(맨 위에 kind 와 metadata.name)의 자원 이름. kind 가 앞이든 뒤든
((document (block_node (block_mapping
   (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_k)) value: (flow_node))
   (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_m))
     value: (block_node (block_mapping (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_n)) value: (flow_node [(plain_scalar (string_scalar)) (double_quote_scalar) (single_quote_scalar)] @name))))))
   @def.const))
  (#eq? @_k "kind") (#eq? @_m "metadata") (#eq? @_n "name"))
((document (block_node (block_mapping
   (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_m))
     value: (block_node (block_mapping (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_n)) value: (flow_node [(plain_scalar (string_scalar)) (double_quote_scalar) (single_quote_scalar)] @name)))))
   (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_k)) value: (flow_node)))
   @def.const))
  (#eq? @_k "kind") (#eq? @_m "metadata") (#eq? @_n "name"))

; 정의 — JSON Schema · OpenAPI 를 YAML 로 쓴 것: 맨 위 $defs · definitions 항목과 components.schemas 항목(json 질의와 같은 범위)
((document (block_node (block_mapping (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_k))
   value: (block_node (block_mapping (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @name)) value: (block_node (block_mapping))) @def.type))))))
  (#match? @_k "^(\\$defs|definitions)$"))
((document (block_node (block_mapping (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_c))
   value: (block_node (block_mapping (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_s))
     value: (block_node (block_mapping (block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @name)) value: (block_node (block_mapping))) @def.type)))))))))
  (#eq? @_c "components")
  (#eq? @_s "schemas"))

; 부름 — 별칭(*이름)은 같은 파일 앞쪽 닻을 가리킨다. 다른 파일로는 잇지 않는다(scope file, 가져오기를 열지 않음)
(alias (alias_name) @name) @call

; 가리킴 — 값 전체가 상대 파일 경로 꼴(끝에 .확장자)인 글: 맵 값 · 목록 원소 · { } 값 · [ ] 원소.
; 열쇠(ConfigMap 의 nginx.conf: 같은 것)는 보지 않는다. 절대 경로 · 주소(:) · 틀 {{ }} · 무늬 * · 빈칸 든 글은 뺀다. 쓴 파일 폴더에 그 파일이 있어야 줄이 된다.
; 받는 쪽 기계 · 컨테이너 안 자리를 적는 열쇠(Ansible dest · Kubernetes subPath · mountPath)의 값은 보지 않는다
((block_mapping_pair key: (_) @_k value: (flow_node [(plain_scalar) (double_quote_scalar) (single_quote_scalar)] @path @import))
  (#not-any-of? @_k "dest" "subPath" "mountPath")
  (#match? @path "^[\"']?([.][.]?/)*([A-Za-z0-9_@+-][A-Za-z0-9_.@+-]*/)*[A-Za-z0-9_@+-][A-Za-z0-9_.@+-]*[.][A-Za-z][A-Za-z0-9]*[\"']?$"))
((block_sequence_item (flow_node [(plain_scalar) (double_quote_scalar) (single_quote_scalar)] @path @import))
  (#match? @path "^[\"']?([.][.]?/)*([A-Za-z0-9_@+-][A-Za-z0-9_.@+-]*/)*[A-Za-z0-9_@+-][A-Za-z0-9_.@+-]*[.][A-Za-z][A-Za-z0-9]*[\"']?$"))
((flow_pair key: (_) @_k value: (flow_node [(plain_scalar) (double_quote_scalar) (single_quote_scalar)] @path @import))
  (#not-any-of? @_k "dest" "subPath" "mountPath")
  (#match? @path "^[\"']?([.][.]?/)*([A-Za-z0-9_@+-][A-Za-z0-9_.@+-]*/)*[A-Za-z0-9_@+-][A-Za-z0-9_.@+-]*[.][A-Za-z][A-Za-z0-9]*[\"']?$"))
((flow_sequence (flow_node [(plain_scalar) (double_quote_scalar) (single_quote_scalar)] @path @import))
  (#match? @path "^[\"']?([.][.]?/)*([A-Za-z0-9_@+-][A-Za-z0-9_.@+-]*/)*[A-Za-z0-9_@+-][A-Za-z0-9_.@+-]*[.][A-Za-z][A-Za-z0-9]*[\"']?$"))

; 가리킴 — GitHub Actions 의 uses: ./.github/… (저장소 뿌리 기준 · 폴더면 그 안 action.yml). lang.json prefix_map 이 뿌리 경로로 바꾼다.
; 위 경로 꼴은 점으로 시작하는 폴더(.github)를 받지 않으므로 이 줄과 겹치지 않는다
((block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @_k)) value: (flow_node [(plain_scalar) (double_quote_scalar) (single_quote_scalar)] @path @import))
  (#eq? @_k "uses")
  (#match? @path "^[\"']?[.]/[.]github/[^@:]*[\"']?$"))
