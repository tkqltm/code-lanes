; 정의 — Ant <target> · <macrodef> · <presetdef> · <scriptdef> 의 name
((element [(STag . (Name) @_t (Attribute (Name) @_a (AttValue) @name)) (EmptyElemTag . (Name) @_t (Attribute (Name) @_a (AttValue) @name))]) @def.function
  (#eq? @_t "target") (#eq? @_a "name"))
((element [(STag . (Name) @_t (Attribute (Name) @_a (AttValue) @name)) (EmptyElemTag . (Name) @_t (Attribute (Name) @_a (AttValue) @name))]) @def.macro
  (#match? @_t "^(macrodef|presetdef|scriptdef)$") (#eq? @_a "name"))
; XSLT 이름 있는 template · function
((element (STag . (Name) @_t (Attribute (Name) @_a (AttValue) @name))) @def.function
  (#match? @_t "^xsl:(template|function)$") (#eq? @_a "name"))
; XSD 맨 위(xs:schema 바로 아래) 이름 있는 형 · 요소
((element (STag . (Name) @_s) (content (element [(STag . (Name) @_t (Attribute (Name) @_a (AttValue) @name)) (EmptyElemTag . (Name) @_t (Attribute (Name) @_a (AttValue) @name))]) @def.type))
  (#match? @_s "^(xs|xsd):schema$") (#match? @_t "^(xs|xsd):(complexType|simpleType|element|attribute|group|attributeGroup)$") (#eq? @_a "name"))

; 가리킴 — 문서 폴더 기준 상대 경로만(http: 같은 주소 · / 로 시작하는 절대 경로는 뺀다. file:./ · file:../ 은 lang.json prefix_map 이 뗀다)
; Ant <import file> · <include file>
(([(STag . (Name) @_t (Attribute (Name) @_a (AttValue) @path)) (EmptyElemTag . (Name) @_t (Attribute (Name) @_a (AttValue) @path))]) @import
  (#match? @_t "^(import|include)$") (#eq? @_a "file")
  (#not-match? @path "^[\"']?(/|[A-Za-z][A-Za-z0-9+.-]*:[^.])"))
; XSLT <xsl:import href> · <xsl:include href>, XInclude <xi:include href>
(([(STag . (Name) @_t (Attribute (Name) @_a (AttValue) @path)) (EmptyElemTag . (Name) @_t (Attribute (Name) @_a (AttValue) @path))]) @import
  (#match? @_t "^(xsl:import|xsl:include|xi:include)$") (#eq? @_a "href")
  (#not-match? @path "^[\"']?(/|[A-Za-z][A-Za-z0-9+.-]*:[^.])"))
; XSD <xs:include · import · redefine · override schemaLocation>
(([(STag . (Name) @_t (Attribute (Name) @_a (AttValue) @path)) (EmptyElemTag . (Name) @_t (Attribute (Name) @_a (AttValue) @path))]) @import
  (#match? @_t "^(xs|xsd):(include|import|redefine|override)$") (#eq? @_a "schemaLocation")
  (#not-match? @path "^[\"']?(/|[A-Za-z][A-Za-z0-9+.-]*:[^.])"))
; xsi:noNamespaceSchemaLocation="x.xsd"(xsi:schemaLocation 은 "이름공간 주소" 짝 목록이라 못 나눈다)
((Attribute (Name) @_a (AttValue) @path) @import
  (#eq? @_a "xsi:noNamespaceSchemaLocation")
  (#not-match? @path "^[\"']?(/|[A-Za-z][A-Za-z0-9+.-]*:[^.])"))
; <?xml-stylesheet href="x.xsl"?>
((StyleSheetPI (PseudoAtt (Name) @_a (PseudoAttValue) @path)) @import
  (#eq? @_a "href")
  (#not-match? @path "^[\"']?(/|[A-Za-z][A-Za-z0-9+.-]*:[^.])"))
; <!DOCTYPE x SYSTEM "x.dtd"> · <!ENTITY e SYSTEM "e.xml">
([(doctypedecl (ExternalID (SystemLiteral (URI) @path))) (GEDecl (ExternalID (SystemLiteral (URI) @path))) (PEDecl (ExternalID (SystemLiteral (URI) @path)))] @import
  (#not-match? @path "^[\"']?(/|[A-Za-z][A-Za-z0-9+.-]*:[^.])"))
; Maven <module>폴더</module> · <parent><relativePath>../pom.xml</relativePath>
((element (STag . (Name) @_t .) . (content . (CharData) @path .) . (ETag)) @import
  (#match? @_t "^(module|relativePath)$")
  (#not-match? @path "^[ \t\r\n]*(/|[A-Za-z][A-Za-z0-9+.-]*:[^.])"))
