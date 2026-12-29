; ASP.NET Web Forms(.aspx · .ascx · .master · .asax · .asmx · .ashx) — 문법 tree-sitter-aspx.
; 지시문 <%@ 이름 속성="값" %> 의 파일 경로와 이름공간을 가져오기로 읽고, 서버 코드(<script runat="server"> · 처리기 파일 몸)는 C# · VB.NET 으로 넘긴다.
; 값 속에 <%= %> 같은 코드가 끼면(따옴표 안 조각이 둘 이상) 글이 정해지지 않으니 잡지 않는다 — 그래서 값 조각 하나만(. … .) 받는다.

; 가져오기 — 지시문의 파일 경로(뒤 코드 CodeBehind · CodeFile, 틀 MasterPageFile, 부품 Register Src, VirtualPath, Assembly Src)
((directive name: (directive_name) @_d
   (attribute name: (attribute_name) @_n value: (quoted_attribute_value . (attribute_value) @path .)) @import)
  (#match? @_d "^(?i)(page|control|master|application|register|mastertype|previouspagetype|reference|assembly)$")
  (#match? @_n "^(?i)(codebehind|codefile|masterpagefile|src|virtualpath)$"))
((directive name: (directive_name) @_d
   (attribute name: (attribute_name) @_n value: (quoted_attribute_value . (attribute_value) @path .)) @import)
  (#match? @_d "^(?i)reference$")
  (#match? @_n "^(?i)(control|page)$"))
((handler_directive
   (attribute name: (attribute_name) @_n value: (quoted_attribute_value . (attribute_value) @path .)) @import)
  (#match? @_n "^(?i)(codebehind|codefile)$"))

; 가져오기 — 이름공간(<%@ Import Namespace="A.B" %> · Register 의 Namespace) — C# using 처럼 연다. System · Microsoft 는 밖
((directive name: (directive_name) @_d
   (attribute name: (attribute_name) @_n value: (quoted_attribute_value . (attribute_value) @module @open .)) @import)
  (#match? @_d "^(?i)(import|register)$")
  (#match? @_n "^(?i)namespace$")
  (#match? @module "^\\s*[A-Za-z_][A-Za-z0-9_]*(\\.[A-Za-z_][A-Za-z0-9_]*)*\\s*$")
  (#not-match? @module "^\\s*(System|Microsoft)(\\.|\\s|$)"))

; <script src="x.js"> — HTML 처럼. runat 없는 브라우저 <script> 몸은 읽지 않는다(문법이 c_sharp_code 로 이름 붙이고 <%= %> 가 몸을 나눠 JavaScript 로 읽으면 못 읽은 자리만 생긴다)
((script_element (start_tag (attribute name: (attribute_name) @_n value: [(attribute_value) @path (quoted_attribute_value . (attribute_value) @path .)])) @import)
  (#match? @_n "^(?i)src$"))

; 서버 코드 — <script runat="server"> 몸과 .ashx · .asmx 의 VB.NET 지시문 뒤 코드. 문법이 페이지 Language 로 c_sharp_code · vb_code 를 가른다
; .ashx · .asmx 의 C# 몸은 읽지 않는다: 끼워 넣은 줄은 C# 등급을 따라 aspx 쪽에서 낮출 수 없는데, 표본 Updater.asmx 에서
; File.Delete(System.IO)가 using 하지 않은 같은 이름 클래스로 그림(EXTRACTED) 6 줄이 틀렸다. VB.NET 은 qualified 가 이미 짐작이라 둔다
((script_element (start_tag) @_st (c_sharp_code) @embed.csharp)
  (#match? @_st "(?i)\\srunat\\s*=\\s*[\"']?server\\b"))
((script_element (start_tag) @_st (vb_code) @embed.vb_net)
  (#match? @_st "(?i)\\srunat\\s*=\\s*[\"']?server\\b"))
(handler_code (vb_code) @embed.vb_net)

