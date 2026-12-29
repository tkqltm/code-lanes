; Vue 단일 파일 부품(.vue) — <script> 몸을 lang 에 따라 javascript · typescript · tsx 로, <style> 몸을 css · scss 로 읽는다

; <script> — lang 이 없으면 javascript(<script setup> 포함)
((script_element (start_tag (tag_name) (attribute (attribute_name) @_n)*) (raw_text) @embed.javascript)
  (#not-eq? @_n "lang")
  (#match? @embed.javascript "\\S"))
((script_element (start_tag (attribute (attribute_name) @_n [(attribute_value) (quoted_attribute_value (attribute_value))] @_v)) (raw_text) @embed.javascript)
  (#eq? @_n "lang")
  (#match? @_v "^[\"']?(js|javascript|jsx)[\"']?$")
  (#match? @embed.javascript "\\S"))
((script_element (start_tag (attribute (attribute_name) @_n [(attribute_value) (quoted_attribute_value (attribute_value))] @_v)) (raw_text) @embed.typescript)
  (#eq? @_n "lang")
  (#match? @_v "^[\"']?(ts|typescript)[\"']?$")
  (#match? @embed.typescript "\\S"))
((script_element (start_tag (attribute (attribute_name) @_n [(attribute_value) (quoted_attribute_value (attribute_value))] @_v)) (raw_text) @embed.tsx)
  (#eq? @_n "lang")
  (#match? @_v "^[\"']?tsx[\"']?$")
  (#match? @embed.tsx "\\S"))

; 마크업에서 부품 쓰기(<MyButton /> · <my-button />) — 스크립트가 가져온 이름일 때만 남는다(markup.rs)
((start_tag (tag_name) @name) @call (#match? @name "^[A-Z]|[-.]"))
((self_closing_tag (tag_name) @name) @call (#match? @name "^[A-Z]|[-.]"))

; 화면 글의 식 — {{ }} · :prop · v-if · v-for 와, 문장을 적는 @click · v-on. v-slot 은 이름을 묶는 자리라 읽지 않는다
(interpolation (raw_text) @page.expr)
((directive_attribute (quoted_attribute_value (attribute_value) @page.expr)) @_a (#not-match? @_a "^(@|v-on|#|v-slot)"))
((directive_attribute (quoted_attribute_value (attribute_value) @page.stmt)) @_a (#match? @_a "^(@|v-on)"))

; 화면 글이 묶는 이름 — v-for="(item, i) in list" · v-slot="{ row }" · #cell="{ row }" · slot-scope="props"
((directive_attribute (quoted_attribute_value (attribute_value) @page.bound)) @_a (#match? @_a "^(v-for|v-slot|#)"))
((attribute (attribute_name) @_n (quoted_attribute_value (attribute_value) @page.bound)) (#eq? @_n "slot-scope"))

; <style> — lang 이 없으면 css, lang="scss" 면 scss(@import · url() 같은 가리킴). less · stylus · postcss · sass(들여쓰기 꼴)는 읽지 않는다
((style_element (start_tag (tag_name) (attribute (attribute_name) @_n)*) (raw_text) @embed.css)
  (#not-eq? @_n "lang")
  (#match? @embed.css "\\S"))
((style_element (start_tag (attribute (attribute_name) @_n [(attribute_value) (quoted_attribute_value (attribute_value))] @_v)) (raw_text) @embed.css)
  (#eq? @_n "lang")
  (#match? @_v "^[\"']?css[\"']?$")
  (#match? @embed.css "\\S"))
((style_element (start_tag (attribute (attribute_name) @_n [(attribute_value) (quoted_attribute_value (attribute_value))] @_v)) (raw_text) @embed.scss)
  (#eq? @_n "lang")
  (#match? @_v "^[\"']?scss[\"']?$")
  (#match? @embed.scss "\\S"))
