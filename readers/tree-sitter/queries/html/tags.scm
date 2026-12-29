; 가져오기 — <script src="x.js">(경로 글 그대로 · 쓴 파일 폴더 → 저장소 뿌리 → 경로 꼬리)
((script_element (start_tag (attribute (attribute_name) @_n [(attribute_value) (quoted_attribute_value (attribute_value))] @path))) @import
  (#match? @_n "^(?i)src$"))

; 끼워 넣은 JS — type 이 없는 <script> 몸
((script_element (start_tag (tag_name) (attribute (attribute_name) @_n)*) (raw_text) @embed.javascript)
  (#not-match? @_n "^(?i)type$")
  (#match? @embed.javascript "\\S"))
; type 이 JS 인 <script> 몸(module · text/javascript …). text/template · application/json 같은 것은 읽지 않는다
((script_element (start_tag (attribute (attribute_name) @_n [(attribute_value) (quoted_attribute_value (attribute_value))] @_t)) (raw_text) @embed.javascript)
  (#match? @_n "^(?i)type$")
  (#match? @_t "^(?i)[\"']?(module|text/javascript|application/javascript|application/x-javascript|text/ecmascript|text/babel|text/jsx)[\"']?$")
  (#match? @embed.javascript "\\S"))
