; 정의 — 이름 붙은 잡기 묶음 (?<이름>…) · (?P<이름>…). 되짚기가 닿게 부를 수 있는 갈래(macro)로 둔다(css 의 --x 와 같은 까닭)
; 뒤쪽 보기 (?<=…) · (?<!…) 와 이름 없는 묶음 (…) · (?:…) 은 정의가 아니다(문법이 다른 노드로 읽는다)
(named_capturing_group (group_name) @name) @def.macro

; 되짚기 — \k<이름> · (?P=이름). 한 정규식(한 파일) 안의 묶음을 가리키므로 같은 파일 줄(defs --local)로만 나오고 지도 선은 없다.
; 번호 되짚기 \1 은 이름이 없어 잇지 않는다
(backreference_escape (group_name) @name) @call
(named_group_backreference (group_name) @name) @call
