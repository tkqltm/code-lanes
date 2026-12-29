; 정의 — recordtype · 그 안 field, menu · 그 안 choice, breaktable, record(인스턴스) · 별칭.
; 이름에 매크로 $(P) · ${P} 가 든 것은 읽개가 이름으로 받지 않는다(괄호가 든 글은 이름이 아니다) — 매크로를 풀기 전에는 이름을 모른다.
; '.' 가 든 이름은 레코드 이름일 수 없다(레코드.필드 꼴) — 뺀다
(record_type_definition name: (record_type) @name) @def.class
(record_type_definition (field_definition name: (field_name) @name) @def.const)
(menu_definition name: (string) @name) @def.type
(menu_definition (menu_choice name: (string) @name) @def.const)
(breakpoint_table name: (string) @name) @def.const
; record("#", "이름") 은 그 레코드를 지우는 문이고 몸통도 버려진다(dbLexRoutines.c) — 정의가 아니다
((record_instance type: (record_type) @_t name: (record_name) @name) @def.const
  (#not-match? @name "[.]") (#not-match? @_t "^\"?#\"?$"))
((record_instance type: (record_type) @_t (alias alias_name: (record_name) @name) @def.const)
  (#not-match? @name "[.]") (#not-match? @_t "^\"?#\"?$"))
((alias_statement alias_name: (record_name) @name) @def.const
  (#not-match? @name "[.]"))

; 가져오기 — include "x.dbd" · include "x.db"
(include_statement (string) @path) @import
