; .mailmap 은 사람 이름 · 전자우편 주소를 바로잡는 표다 — 가져오기 · 부름 · 파일 경로가 없다. 정의만 읽는다.
; 정의 — 줄마다 바로잡을 커밋 주소(commit_email) 하나. 'Name <e>' 꼴의 주소 하나도 이 문법은 commit_email 로 읽는다.
; 바른 주소(canonical_email)는 여러 줄에 되풀이되므로 정의로 내지 않는다. 이름(name)은 빈칸을 읽개가 떼어 이름이 망가지므로 쓰지 않는다.
; 문법이 문제(issue)를 단 줄 · 주소(닫는 > 없음 따위)는 뺀다
(mapping !issue commit_email: (email !issue (email_text) @name)) @def.const
