; 정의 — @typedef · @callback 의 이름은 타입(가리킴이 이어지게 class 로), @namespace 는 모듈, @function · @name · @event · @external 은 그 이름,
; @class · @constructor · @interface 뒤에 대문자 이름 하나만 있으면 클래스. 한 줄 주석(/** … */)은 ERROR 로 읽혀 같은 모양을 하나 더 둔다
((tag (tag_name) @_t [(identifier) (member_expression)] @name) @def.class
  (#match? @_t "^@(typedef|callback)$"))
(ERROR (tag_name) @_t . (type)? . [(identifier) (member_expression)] @name (#match? @_t "^@(typedef|callback)$")) @def.class
((tag (tag_name) @_t [(identifier) (member_expression)] @name) @def.module
  (#eq? @_t "@namespace"))
(ERROR (tag_name) @_t . (type)? . [(identifier) (member_expression)] @name (#eq? @_t "@namespace")) @def.module
((tag (tag_name) @_t [(identifier) (member_expression)] @name) @def.function
  (#match? @_t "^@(function|func|name|event|external)$"))
(ERROR (tag_name) @_t . (type)? . [(identifier) (member_expression)] @name (#match? @_t "^@(function|func|name|event|external)$")) @def.function
((tag (tag_name) @_t (description) @name) @def.class
  (#match? @_t "^@(class|constructor|interface)$")
  (#match? @name "^[A-Z][A-Za-z0-9_$]*$"))

; 가리킴 — {타입} 이 대문자 이름 하나인 것(내장 타입은 뺀다), @extends · @augments · @mixes 의 이름
((type) @name @call
  (#match? @name "^[A-Z][A-Za-z0-9_$]*$")
  (#not-match? @name "^(Object|Array|String|Number|Boolean|Function|Symbol|Promise|Date|RegExp|Error|TypeError|RangeError|Map|Set|WeakMap|WeakSet|Iterable|Iterator|Generator|AsyncIterable|Buffer|ArrayBuffer|Uint8Array|Element|HTMLElement|Node|NodeList|Event|EventTarget|Document|Window|Readonly|Partial|Record|Pick|Omit|Any)$"))
((tag (tag_name) @_t (identifier) @name @call)
  (#match? @_t "^@(extends|augments|mixes)$"))
