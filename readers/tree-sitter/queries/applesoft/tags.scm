; Applesoft BASIC(tree-sitter-applesoft 5.0 — 애플 II 의 줄 번호 BASIC).
; 프로그램은 파일 하나가 한 덩이다: 다른 파일을 가져오는 글이 없다(DOS 명령 RUN · CHAIN · BRUN 은 PRINT CHR$(4);"RUN X" 꼴 글 안에 있다).
; 이름 있는 정의는 DEF FN 함수 하나뿐이다. 서브루틴(GOSUB 100)은 이름이 아니라 줄 번호라 잡지 않는다.

; 정의 — DEF FN 이름(X) = 식
(statement (tok_def) . (tok_fn) . (name_fn) @name) @def.function

; 부름 — FN 이름(식). 같은 파일 DEF FN 으로만 잇는다(lang.json scope file).
(fcall (tok_fn) . (name_fn) @name) @call
