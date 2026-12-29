; 고친 파일의 새 쪽 이름(+++ b/dir/x). /dev/null(지운 파일)은 뺀다. 경로는 저장소 뿌리에서만 찾는다(a/ · b/ 는 뗀다).
; 폴더 없이 이름만인 경로(README.md · LICENSE.txt · CMakeLists.txt)는 뺀다 — 밖 프로젝트를 고치는 패치가 저장소 뿌리의 같은 이름에 붙는다
((new_file (filename) @path) @import
  (#not-match? @path "^/")
  (#not-match? @path "^([ab]/)?[^/]+$"))
; 이름을 바꾼 · 베낀 파일의 새 이름(rename to dir/x · copy to dir/x)
((file_change (filename) @path) @import
  (#match? @import "^(rename|copy) to ")
  (#match? @path "/"))
