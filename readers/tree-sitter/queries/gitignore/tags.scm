; 정의는 없다. 가리킴 — 와일드카드 없는 ! 줄(버리지 말고 두라는 파일)은 그 .gitignore 폴더 기준의 파일 하나.
; 앞의 ! 와 / 는 lang.json 의 prefix_map 이 ./ 로 바꾼다. 점으로 시작하는 파일 · 폴더(/ 로 끝남)는 뺀다
((pattern negation: (negation)) @import @path
  (#not-match? @path "[*?\\[\\\\]")
  (#not-match? @path "/\\s*$")
  (#not-match? @path "(^!|/)[.][^/]*\\s*$"))
