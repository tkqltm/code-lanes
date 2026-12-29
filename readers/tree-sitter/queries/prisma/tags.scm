; Prisma 스키마 — 가져오기가 없다. 여러 파일 스키마(prismaSchemaFolder)는 한 폴더의 .prisma 파일이 한 이름공간이라 scope=package(같은 폴더).
; 필드 타입으로 쓴 model · enum · type 이름을 @new 로 잇는다(타입만 과녁).

; 정의
(model_declaration (identifier) @name) @def.class
(view_declaration (identifier) @name) @def.class
(enum_declaration (identifier) @name) @def.type
; composite type(type Address { … }) · 별칭 꼴(type Id String)
(type_declaration . (identifier) @name) @def.type
(type_declaration (assignment_expression (variable) @name)) @def.type
; datasource · generator 는 얼개에만(가리키는 곳이 없다)
(datasource_declaration (identifier) @name) @def.const @listed
(generator_declaration (identifier) @name) @def.const @listed

; 필드 타입 쓰기(기본 스칼라는 뺀다. Unsupported("…") 는 call_expression 이라 잡히지 않는다)
((column_type (identifier) @name) @new
  (#not-any-of? @name "String" "Boolean" "Int" "BigInt" "Float" "Decimal" "DateTime" "Json" "Bytes" "Unsupported"))
