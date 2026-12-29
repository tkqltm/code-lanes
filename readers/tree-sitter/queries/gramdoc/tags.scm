; 정의 — 주석 첫 줄에 홀로 선 이름(문서가 설명하는 gram 요소)은 class, @label 이름은 type, @property 이름은 const.
; 이름 있는 주석 안의 @label · @property 는 그 이름 아래에 든다(Person.name).
; @alias 는 빈칸 든 글이라(human being) 정의로 잡지 않는다. @reference 과녁은 저장소 밖 주소(URL · IRI)라 잇지 않는다.
(document (name) @name) @def.class
(label_tag name: (identifier) @name) @def.type
(property_tag name: (identifier) @name) @def.const
