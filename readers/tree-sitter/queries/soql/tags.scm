; SOQL — .soql 파일은 이름 없는 질의 하나다. 정의 · 가져오기 · 부름이 없다.
; 가리킴 — FROM 에 적은 객체(sObject) 이름을 그 객체의 메타데이터 파일로 잇는다
; (SFDX objects/X/X.object-meta.xml · 옛 꼴 objects/X.object — lang.json path 가 꼬리로 찾는다).
; 점 이름(Account.Contacts)은 관계 이름이라 뺀다. __r 로 끝나는 것도 관계 이름이다.

; 맨 위 질의의 FROM(별칭이 붙어도)
(source_file (soql_query_body
  from_clause: (from_clause [
    (storage_identifier (identifier) @path)
    (storage_alias (storage_identifier (identifier) @path))
  ] @import)
  (#not-match? @path "__r$")))

; WHERE · HAVING 의 반쪽 잇기(Id IN (SELECT … FROM Opportunity)) — 여기 FROM 도 객체 이름이다.
; SELECT 목록의 하위 질의((SELECT … FROM Contacts))는 자식 관계 이름이라 잡지 않는다
(comparison_expression (subquery (soql_query_body
  from_clause: (from_clause [
    (storage_identifier (identifier) @path)
    (storage_alias (storage_identifier (identifier) @path))
  ] @import)
  (#not-match? @path "__r$"))))

; TYPEOF … WHEN Account THEN … — WHEN 뒤는 다형 관계가 가리킬 수 있는 객체 이름
((when_expression (identifier) @path) @import)
