; CQL(Cassandra Query Language) — 스키마 정의(CREATE …)와 그 이름을 쓰는 문장.
; 이름은 keyspace.table 꼴이 많다 — 정의 · 쓰기 모두 끝 조각(표 이름)만 잡는다. keyspace 는 버린다(USE 로 정해지는 keyspace 를 따라갈 수 없고,
; 받는 쪽으로 두면 다른 파일의 같은 keyspace 정의로 한 곳을 골라 버린다 — lang.json note).
; 따옴표 이름("Label" · ks."Label")은 잡지 않는다.

; ---- 정의
(create_table (tablekweyspace_name [(identifier) @name (key_space_name (identifier) . (identifier) @name)])) @def.class
(create_materialized_view . (kw_create) . (kw_materialized) . (kw_view) . (if_not_exists)? . (tablekweyspace_name [(identifier) @name (key_space_name (identifier) . (identifier) @name)])) @def.class
(create_type (tablekweyspace_name [(identifier) @name (key_space_name (identifier) . (identifier) @name)])) @def.type
(create_function (key_space_name (identifier) . (identifier) @name)) @def.function
(create_aggregate (tablekweyspace_name [(identifier) @name (key_space_name (identifier) . (identifier) @name)])) @def.function
(createkweyspace (identifier) @name) @def.module @listed

; ---- 가져오기: USE ks; — 그 keyspace 를 만든 파일로
(use name: (literal (identifier) @module)) @import
; cqlsh 의 SOURCE 'x.cql'; — 문법에 없는 명령이라 못 읽은 자리(ERROR) 안에서 낱말 차례로 잡는다
((ERROR (identifier) @_k . (string_literal) @path) @import (#any-of? @_k "SOURCE" "source"))

; ---- 표 · 뷰 · 타입 이름 쓰기(@new: 클래스 · 타입만 과녁). 정의 문장의 제 이름은 빼려고 문장마다 적는다(ks.t 는 ks 가 받는 쪽)
(insert (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(insert (tablekweyspace_name (identifier) @name @new))
(update (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(update (tablekweyspace_name (identifier) @name @new))
(delete (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(delete (tablekweyspace_name (identifier) @name @new))
(select (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(select (tablekweyspace_name (identifier) @name @new))
(truncate (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(truncate (tablekweyspace_name (identifier) @name @new))
(alter_table (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(alter_table (tablekweyspace_name (identifier) @name @new))
(drop_table (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(drop_table (tablekweyspace_name (identifier) @name @new))
(create_index (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(create_index (tablekweyspace_name (identifier) @name @new))
(create_search_index (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(create_search_index (tablekweyspace_name (identifier) @name @new))
(commit_search_index (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(commit_search_index (tablekweyspace_name (identifier) @name @new))
(drop_search_index (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(drop_search_index (tablekweyspace_name (identifier) @name @new))
(drop_materialized_view (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(drop_materialized_view (tablekweyspace_name (identifier) @name @new))
(drop_type (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(drop_type (tablekweyspace_name (identifier) @name @new))
(alter_type (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(alter_type (tablekweyspace_name (identifier) @name @new))
; GRANT … ON t · ON TABLE t (ON KEYSPACE ks · ON ROLE r · LIST … OF r 는 표가 아니다)
(resources . (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(resources . (tablekweyspace_name (identifier) @name @new))
(resources (kw_table) . (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(resources (kw_table) . (tablekweyspace_name (identifier) @name @new))
(list_permissions (kw_on) . (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(list_permissions (kw_on) . (tablekweyspace_name (identifier) @name @new))
; ALTER MATERIALIZED VIEW 은 이름 칸에 key_space_name 을 바로 둔다
(alter_materialized_view name: (key_space_name (identifier) . (identifier) @name) @new)
; 뷰의 FROM(두째 이름)
(create_materialized_view (kw_from) . (tablekweyspace_name (key_space_name (identifier) . (identifier) @name) @new))
(create_materialized_view (kw_from) . (tablekweyspace_name (identifier) @name @new))

; ---- 사용자 정의 타입 쓰기 frozen<address>
(cql_types_constructor_frozen (identifier) @name @new)

; ---- 함수 부르기: SELECT f(x) …, 집계의 SFUNC · FINALFUNC
(func_definition function_name: (identifier) @name @call)
(create_aggregate (kw_sfunc) . (identifier) @name @call)
(create_aggregate (kw_final_func) . (identifier) @name @call)
