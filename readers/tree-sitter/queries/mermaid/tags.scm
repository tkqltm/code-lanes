; 정의 — 같은 그림의 다른 줄이 id 로 가리키는 이름. 문법이 함께 주는 queries/portable/tags.scm 을 바탕으로,
; 글귀(라벨)일 뿐인 이름(gantt · journey · timeline 의 절 이름, journey 일, treemap · treeView 칸)은 뺐다 — 빈칸이 지워져 이름이 망가지고 가리키는 줄도 없다
(architecture_group_statement id: (architecture_identifier) @name) @def.module
(architecture_service_statement id: (architecture_identifier) @name) @def.class
(architecture_junction_statement id: (architecture_identifier) @name) @def.class
(block_node id: (block_identifier) @name shape: (_)) @def.const
(c4_boundary_statement id: (c4_reference value: (c4_identifier) @name)) @def.module
(c4_entity_declaration id: (c4_reference value: (c4_identifier) @name)) @def.class
(class_namespace_declaration name: (class_namespace_name (identifier) @name)) @def.module
(class_declaration name: (class_name (identifier) @name)) @def.class
(er_entity_declaration name: (er_entity_name) @name) @def.class
(event_entity_statement name: (event_qualified_name) @name) @def.class
; flowchart — subgraph id[제목] · 빈칸 없는 한 낱말 subgraph 이름(Mermaid 가 그대로 id 로 쓴다), 모양 · @{…} 이 붙은 노드
(flow_subgraph id: (flow_node_id) @name) @def.module
((flow_subgraph name: (flow_subgraph_name . (flow_identifier) @name .) @_n) @def.module (#not-match? @_n "\\s"))
(flow_vertex id: (flow_node_id) @name shape: (_)) @def.const
(flow_vertex id: (flow_node_id) @name !shape data: (_)) @def.const
(gantt_task_statement metadata: (gantt_task_metadata (gantt_task_item value: (gantt_task_atom) @name))) @def.function
(git_graph_branch_statement name: (git_graph_reference) @name) @def.module
(kanban_item id: (kanban_item_id) @name) @def.const
(mindmap_node id: (mindmap_node_id) @name) @def.const
(radar_axis name: (radar_identifier) @name) @def.const
(radar_curve name: (radar_identifier) @name) @def.const
(railroad_rule name: (railroad_identifier) @name) @def.function
(railroad_abnf_rule name: (railroad_abnf_rule_name) @name) @def.function
(railroad_ebnf_rule name: (railroad_ebnf_identifier) @name) @def.function
(railroad_peg_rule name: (railroad_peg_identifier) @name) @def.function
(requirement_declaration name: (requirement_name) @name) @def.class
(requirement_element_declaration name: (requirement_name) @name) @def.class
(sequence_participant_declaration name: (sequence_participant_name) @name) @def.class
(state_alias_clause name: (state_name) @name) @def.class
(state_named_declaration name: (state_name) @name) @def.class
(state_pseudostate_declaration name: (state_name) @name) @def.class
(state_composite_declaration name: (state_name) @name) @def.module
(swimlane_subgraph id: (swimlane_node_id) @name) @def.module
(swimlane_vertex id: (swimlane_node_id) @name shape: (_)) @def.const
(venn_set_statement expression: (venn_set_expression set: (venn_identifier) @name)) @def.const
(zenuml_starter_declaration participant: (zenuml_name) @name) @def.class
(zenuml_participant_declaration name: (zenuml_name) @name) @def.class
(agentflow_flow_statement id: (agentflow_node_id) @name) @def.module
(agentflow_connector_statement id: (agentflow_node_id) @name) @def.const
(agentflow_node_statement node: (agentflow_node vertex: (agentflow_vertex id: (agentflow_node_id) @name))) @def.const
(usecase_boundary_statement id: (usecase_identifier) @name) @def.module
(usecase_actor id: (usecase_identifier) @name) @def.const
(usecase_node_statement node: (usecase_node id: (usecase_identifier) @name)) @def.const

; 가리킴 — click 노드 "주소" · click 노드 href "주소" · link 클래스 "주소": 그림을 누르면 여는 파일.
; 바깥 주소(https: · mailto: · javascript: · //) · / 로 시작하는 주소(웹 사이트 뿌리 — 저장소 뿌리가 아니다) · #조각은 뺀다. 저장소에 그 파일이 없으면 줄이 없다
((flow_click_statement action: (flow_quoted_label) @path) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
((flow_click_statement action: (flow_href_action url: (flow_quoted_label) @path)) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
((class_interaction_statement action: (class_href_action url: (class_string) @path)) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
((class_interaction_statement url: (class_string) @path) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
((state_click_statement url: (state_quoted_text) @path) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
((gantt_click_statement action: (gantt_href_action url: (gantt_url) @path)) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
((swimlane_click_statement action: (swimlane_quoted_label) @path) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
((swimlane_click_statement action: (swimlane_href_action url: (swimlane_quoted_label) @path)) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
((agentflow_click_statement action: (agentflow_quoted_label) @path) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
((agentflow_click_statement action: (agentflow_href_action url: (agentflow_quoted_label) @path)) @import
  (#not-match? @path "^[\"']?([a-zA-Z][a-zA-Z0-9+.-]*:|/|#)"))
