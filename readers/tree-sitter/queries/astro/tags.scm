; Astro — 앞머리(--- … ---)와 <script> 몸은 TypeScript
(frontmatter (frontmatter_js_block) @embed.typescript)
((script_element (raw_text) @embed.typescript) (#match? @embed.typescript "\\S"))

; 마크업에서 부품 쓰기(<Card />) — 앞머리가 가져온 이름일 때만 남는다(markup.rs). <Nav.Item> 은 Nav 가 가져온 이름일 때
((start_tag (tag_name) @name) @call (#match? @name "^[A-Z]|[.]") (#not-eq? @name "Fragment"))
((self_closing_tag (tag_name) @name) @call (#match? @name "^[A-Z]|[.]") (#not-eq? @name "Fragment"))

; 화면 글의 식 — { } 안에 다시 요소가 들 수 있다
(html_interpolation) @page.wrap
(html_interpolation (permissible_text) @page.text)
(html_interpolation (element) @page.hole)
(attribute_interpolation (attribute_js_expr) @page.expr)
