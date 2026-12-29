; 정의 — 서명은 모두 몸통 없는 선언(proto). module · namespace · 타입을 담는 곳으로 두지 않는다(.fs 의 것과 겹치지 않게)
(value_definition (value_declaration_left . (identifier_pattern) @name)) @def.proto
(member_defn (member_signature . (identifier) @name)) @def.proto
(type_definition [(anon_type_defn (type_name type_name: (_) @name)) (record_type_defn (type_name type_name: (_) @name)) (union_type_defn (type_name type_name: (_) @name)) (interface_type_defn (type_name type_name: (_) @name)) (enum_type_defn (type_name type_name: (_) @name)) (delegate_type_defn (type_name type_name: (_) @name)) (type_abbrev_defn (type_name type_name: (_) @name))]) @def.proto

; 가져오기 — open A.B
((import_decl (long_identifier) @module) @import
  (#not-match? @module "^(System|Microsoft)(\\.|$)"))
