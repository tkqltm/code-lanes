; Razor(.razor 부품 · .cshtml 화면) — 문법 tree-sitter-blazor 는 지시문(@using · @inherits …)을 "@이름" 과 그 뒤 글로,
; 태그를 이름 · 속성으로만 읽는다. @code { } · @{ } · @if · @foreach 안 C# 은 첫 } 에서 끊기는 한 덩이라 읽지 않고, 그 뒤 C# 은 마크업으로 읽는다
; (따옴표 글 속 "<Card />" 가 부품 쓰기로 잡히고, 첫 } 뒤 List<Item> 은 못 읽은 자리가 된다).
; 깨지는 곳(12-15 작은 시험 파일로 잼): 따옴표 속성 값에 빈칸(class="a b" · 따옴표 없는 Text=@($"Item {i}")) · 글 사이 @식(<p>@i</p> · @a.B · 메일 주소 a@b.dog)
;   · @ 로 시작하는 속성 이름(@onclick · @bind-Value)
;   · 따옴표 바로 뒤 />(<A X="y"/>) · 줄 앞 @( … ) · 스스로 닫는 태그의 따옴표 값 속 >(=> 람다) · @code · @{ } 안 중괄호 겹침 뒤 < · 닫지 않는 빈 태그(<br>)
;   · 그 밖(- 든 HTML 주석 · <!DOCTYPE> · 글 속 < · @@ · @: · 이름에 . 이나 _ 든 태그). BOM · @if · @foreach · 겹침 없는 @code { } 만으로는 깨지지 않았다.
; 이름에 . 이나 _ 든 태그는 앞 토막만 부품 이름으로 잡힌다(<A.B.C /> → A, <Foo_Bar> → Foo). 표본 62 곳, 그로 난 줄 0.
; 표본 2,204 파일 가운데 1,858(84.3%)을 못 읽는다(UTF-16 이라 건너뛰는 19 파일 포함). 위 까닭을 모두 없애도 깨지는 28(1.3%)은 까닭을 가르지 못했다
; (훑개 어림, 검사 담당 훑개로는 24~35 · 1.1~1.6%).
; 못 읽은 자리는 문법 나무의 ERROR · MISSING 수라 질의로는 줄일 수 없다.

; 지시문 뒤 글은 문법이 지시문 밖 형제 text 로 읽는다(directive_body 로 읽는 것은 점 이름 뒤가 이어질 때 정도라 믿지 않는다).
; 그 text 는 다음 < 나 @ 까지라, 한 줄짜리(앞뒤 빈칸 · 줄 바꿈만 더)만 받는다

; @namespace A.B 는 꾸러미로 잡지 않는다 — 같은 폴더의 다른 .razor 는 @namespace 없이 폴더 이름공간에 들어서(RootNamespace + 폴더),
; 이 파일만 그 이름공간에 넣으면 C# using 이 이 파일 하나로 확정 줄을 낸다(12-15 MudBlazor 2 줄, 실제로는 같은 폴더 7 · 52 파일 — NumericField · Select)

; 가져오기 — @using A.B 는 그 이름공간을 연다(C# using 과 같다). using static · 별칭(=) · ; 붙은 꼴은 잡지 않는다.
; System · Microsoft 로 시작하는 것은 C# 질의처럼 밖으로 본다
(_ (directive name: (identifier) @_n) @import . (text) @module @open
  (#eq? @_n "using")
  (#match? @module "^\\s*[A-Za-z_][A-Za-z0-9_]*(\\.[A-Za-z_][A-Za-z0-9_]*)*\\s*$")
  (#not-match? @module "^\\s*(System|Microsoft)(\\.|\\s|$)"))

; 타입 가리킴 — @inherits X · @layout X · @model X · @implements X (이름 하나만. 제네릭 X<T> · 점 이름 · 여럿은 잡지 않는다)
(_ (directive name: (identifier) @_n) @new . (text) @name
  (#match? @_n "^(inherits|layout|model|implements)$")
  (#match? @name "^\\s*[A-Za-z_][A-Za-z0-9_]*\\s*$"))

; 부품 쓰기 — 큰 글자로 시작하는 태그(<MudButton> · <MudIcon />)는 그 이름의 C# 클래스(부품)를 만든다
((element tag_name: (tag_name) @name) @new (#match? @name "^[A-Z][A-Za-z0-9_]*$"))
((self_closing_element tag_name: (tag_name) @name) @new (#match? @name "^[A-Z][A-Za-z0-9_]*$"))
