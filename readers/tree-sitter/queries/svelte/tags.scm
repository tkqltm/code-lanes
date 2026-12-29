; 끼워 넣은 스크립트 — lang 이 없으면 javascript(context="module" 포함), lang="ts" · "typescript" 면 typescript
((script_element (start_tag (tag_name) (attribute (attribute_name) @_n)*) (raw_text) @embed.javascript)
  (#not-eq? @_n "lang")
  (#match? @embed.javascript "\\S"))
((script_element (start_tag (attribute (attribute_name) @_n [(attribute_value) (quoted_attribute_value (attribute_value))] @_v)) (raw_text) @embed.javascript)
  (#eq? @_n "lang")
  (#match? @_v "^[\"']?(js|javascript)[\"']?$")
  (#match? @embed.javascript "\\S"))
((script_element (start_tag (attribute (attribute_name) @_n [(attribute_value) (quoted_attribute_value (attribute_value))] @_v)) (raw_text) @embed.typescript)
  (#eq? @_n "lang")
  (#match? @_v "^[\"']?(ts|typescript)[\"']?$")
  (#match? @embed.typescript "\\S"))

; 마크업에서 부품 쓰기(<Button />) — 스크립트가 가져온 이름일 때만 남는다(markup.rs). <Nav.Item> 은 Nav 가 가져온 이름일 때
((start_tag (tag_name) @name) @call (#match? @name "^[A-Z]|[.]"))
((self_closing_tag (tag_name) @name) @call (#match? @name "^[A-Z]|[.]"))

; 화면 글의 식 — { } · {#if} · {:else if} · {#each 식 as …} · {#key} · {#await} · {@html} · {@const} · {@render}
(expression (svelte_raw_text) @page.expr)
(attribute_name (svelte_raw_text) @page.expr)
(if_start condition: (svelte_raw_text) @page.expr)
(else_if_start condition: (svelte_raw_text) @page.expr)
(each_start identifier: (svelte_raw_text) @page.expr)
(key_start (svelte_raw_text) @page.expr)
(await_start (svelte_raw_text) @page.expr)
(html_tag (svelte_raw_text) @page.expr)
(const_tag (svelte_raw_text) @page.expr)
(render_tag (svelte_raw_text) @page.expr)

; 화면 글이 묶는 이름 — {#each … as x, i} · {#snippet row(x)} · {:then x} · {:catch e} · {#await p then x} · {@const x = …} · let:x
(each_start parameter: (svelte_raw_text) @page.bound)
(snippet_start (snippet_name) @page.bound)
(snippet_start (svelte_raw_text) @page.bound)
(then_start (svelte_raw_text) @page.bound)
(catch_start (svelte_raw_text) @page.bound)
((await_start (svelte_raw_text) @page.bound) (#match? @page.bound "\\s(then|catch)\\s"))
(const_tag (svelte_raw_text) @page.bound)
((attribute_name) @page.bound (#match? @page.bound "^let:"))
((attribute (attribute_name) @_n (expression (svelte_raw_text) @page.bound)) (#match? @_n "^let:"))
