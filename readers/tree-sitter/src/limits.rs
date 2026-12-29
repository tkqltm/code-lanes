//! 문법 읽개가 파일을 읽을지 정하는 한도. code-lanesd(readers::tree_text)도 `#[path]` 로 이 파일을 그대로 써서,
//! '문법 읽개로 읽었다' 알림의 파일 수가 문법 읽개가 실제로 읽는 파일과 같게 한다(값을 두 곳에 두지 않는다).

/// 이보다 큰 파일은 읽지 않는다(묶어 줄인 js · 만든 파일).
pub const MAX_BYTES: usize = 1_500_000;
/// 확장자 판단 · 글 판정에 보는 파일 앞부분
pub const HEAD: usize = 8192;
/// 확장자 · 이름으로 맡는 언어가 없는 파일의 첫 줄(`#!`)을 보는 앞부분
pub const SHEBANG_HEAD: usize = 256;
/// 첫 줄 `#!` 로 알아보는 셸 해석기 — lang.json `shebangs` 의 합과 같아야 한다(시험이 지킨다). 서버는 이것으로 확장자 없는 셸을 코드 파일로 센다
pub const SHELLS: [&str; 7] = ["ash", "bash", "dash", "ksh", "mksh", "sh", "zsh"];

/// 이름에 확장자가 없다(`bin/run` · `.githooks/pre-commit` · `.envrc` — 맨 앞의 점 하나는 확장자가 아니다)
pub fn extensionless(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    !name.is_empty() && name.rfind('.').is_none_or(|at| at == 0)
}

/// 첫 줄 `#!` 이 돌리는 해석기의 이름(`#!/usr/bin/env -S bash -e` → `bash`). 첫 줄이 `#!` 이 아니거나 이름이 없으면 None
pub fn interpreter(head: &[u8]) -> Option<&str> {
    let line = head.strip_prefix(b"#!")?.split(|&b| b == b'\n').next()?;
    // 앞부분만 잘라 읽어 첫 줄 끝이 글자 가운데일 수 있다 — 맞는 데까지만
    let line = std::str::from_utf8(line).unwrap_or_else(|e| std::str::from_utf8(&line[..e.valid_up_to()]).unwrap_or(""));
    let mut words = line.split_ascii_whitespace();
    let mut name = words.next()?.rsplit('/').next()?;
    if name == "env" {
        // env 의 선택지(-S · -i)와 `이름=값` 은 해석기가 아니다
        name = words.find(|w| !w.starts_with('-') && !w.contains('='))?.rsplit('/').next()?;
    }
    Some(name)
}
