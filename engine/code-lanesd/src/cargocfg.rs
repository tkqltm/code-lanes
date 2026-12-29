//! cargo 설정 파일(`.cargo/config` · `.cargo/config.toml`)이 프로그램을 실행시키지 않는다고 글로 확인한다.
//!
//! rust-analyzer 는 `cargo metadata` · `rustc --print …` 를 부르고, cargo 는 그때 설정 파일을 읽는다. 설정에는 rustc 를 바꾸는 열쇠
//! (`build.rustc` · `rustc-wrapper` · `rustc-workspace-wrapper`), 링커 · 실행기(`target.*.linker` · `runner`), `[env]`(LD_PRELOAD),
//! 자격 증명 도구, `include` 처럼 프로그램을 실행시키거나 실행에 끼어드는 것이 많다. 그래서 '위험한 열쇠 목록'이 아니라
//! **허용 목록**으로 가린다: 알려진 열쇠 · 값만 있고 나머지가 하나도 없을 때만 참, 모르는 것이 하나라도 있으면 거짓(기본 거부).
//!
//! 허용하는 것(모두 `cargo metadata` · `rustc --print` 에서 아무 프로그램도 안 부름 — cargo 1.97.1 로 확인):
//! - `[term]` 표시 설정, `build.jobs` · `build.incremental`
//! - `[alias]` — cargo 는 내장 명령(metadata · check · build · rustc · version …)을 가리는 별칭을 무시한다(경고만). rust-analyzer 는
//!   내장 명령만 부른다
//! - `build.rustflags` · `target.<이름>.rustflags` — 값은 아래 `flags_ok` 가 허용한 깃발만(경로 · 실행 파일 · 플러그인을 이름 붙일 수 없는 것)
//!
//! 글 읽기는 TOML 전체가 아니라 필요한 만큼의 작은 읽개다. 이스케이프(`\`) · 여러 줄 글 · 인라인 표(`{}`) · 표 배열(`[[…]]`) ·
//! 글자열 밖 비ASCII · 제어 문자는 거절한다(열쇠 이름을 꼬아 쓰는 길을 막는다).

use std::path::Path;

/// 쓰기에 앞서 이 크기를 넘는 설정은 읽지 않고 거절한다
const MAX_BYTES: u64 = 64 << 10;

/// 설정 파일이 보통 파일(링크 아님)이고 읽을 수 있고 허용 목록 안에 든 것만 있는가. 못 읽으면 거짓.
pub fn file_is_inert(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES) && std::fs::read_to_string(path).is_ok_and(|t| is_inert(&t))
}

/// 설정 글이 허용 목록 안에 든 것만 가졌는가(빈 글도 참)
pub fn is_inert(text: &str) -> bool {
    pairs(text).is_some_and(|all| all.iter().all(|(path, value)| allowed(path, value)))
}

/// 설정 글의 모든 (열쇠의 전체 경로, 값) — 이 작은 읽개가 모르는 꼴이 하나라도 있으면 None(부르는 쪽은 거절한다). 다른 도구의 설정을 허용 목록으로 가릴 때도 쓴다
pub fn pairs(text: &str) -> Option<Vec<(Vec<String>, Value)>> {
    let mut table: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for s in &statements(text)? {
        if let Some(rest) = s.strip_prefix('[') {
            // 표 머리 — `[[` 는 표 배열이라 거절. 표 이름 자체는 열쇠 하나하나가 가린다
            let inner = rest.strip_suffix(']').filter(|i| !i.starts_with('['))?;
            match path(inner) {
                Some((segs, "")) if !segs.is_empty() => table = segs,
                _ => return None,
            }
        } else {
            let (mut segs, rest) = path(s)?;
            let value = Value::parse(rest.strip_prefix('=')?)?;
            let mut full = table.clone();
            full.append(&mut segs);
            out.push((full, value));
        }
    }
    Some(out)
}

pub enum Value {
    Str(String),
    Bool,
    Int,
    List(Vec<String>),
}

impl Value {
    /// 글자열 · true/false · 정수 · 글자열 배열만. 나머지(실수 · 날짜 · 인라인 표 · 섞인 배열)는 없음.
    fn parse(s: &str) -> Option<Value> {
        let s = s.trim();
        if let Some(inner) = s.strip_prefix('[') {
            let inner = inner.strip_suffix(']')?.trim();
            let mut items = Vec::new();
            let mut rest = inner;
            while !rest.is_empty() {
                let (text, after) = quoted(rest)?;
                items.push(text);
                rest = after.trim_start();
                match rest.strip_prefix(',') {
                    Some(r) => rest = r.trim_start(),
                    None if rest.is_empty() => {}
                    None => return None,
                }
            }
            return Some(Value::List(items));
        }
        if let Some((text, after)) = quoted(s) {
            return after.trim().is_empty().then_some(Value::Str(text));
        }
        match s {
            "true" | "false" => Some(Value::Bool),
            _ if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'_') && s.bytes().any(|b| b.is_ascii_digit()) => Some(Value::Int),
            _ => None,
        }
    }
}

/// 맨 앞의 따옴표 글자열(`'…'` 또는 `"…"`, 이스케이프 없음)과 그 뒤 나머지. statements 가 `\` 를 이미 거절했다.
fn quoted(s: &str) -> Option<(String, &str)> {
    let q = s.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let body = &s[1..];
    let end = body.find(q)?;
    Some((body[..end].to_string(), &body[end + 1..]))
}

/// 맨 앞의 열쇠 경로(`a.b."c d"`)와 그 뒤 나머지(앞 공백은 걷어 있음). 조각은 맨 이름(`[A-Za-z0-9_-]+`) 또는 따옴표 글자열.
fn path(s: &str) -> Option<(Vec<String>, &str)> {
    let mut segs = Vec::new();
    let mut rest = s.trim_start();
    loop {
        let (seg, after) = if rest.starts_with(['"', '\'']) {
            quoted(rest)?
        } else {
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(rest.len());
            if end == 0 {
                return None;
            }
            (rest[..end].to_string(), &rest[end..])
        };
        segs.push(seg);
        rest = after.trim_start();
        match rest.strip_prefix('.') {
            Some(r) => rest = r.trim_start(),
            None => return Some((segs, rest)),
        }
    }
}

/// 글을 문장으로 자른다: 문자열 밖의 `#` 주석을 걷고, 열린 `[` 가 닫힐 때까지(여러 줄 배열) 한 문장으로 잇는다.
/// 거절(None): 여러 줄 글(`"""` · `'''`) · 줄이 끝나도 안 닫힌 글자열 · `\` · 글자열 밖 `{` `}` · 안 맞는 `]` · 제어 문자 · 글자열 밖 비ASCII.
fn statements(text: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = text.chars().collect();
    let (mut out, mut cur) = (Vec::new(), String::new());
    let (mut depth, mut quote, mut i) = (0i32, None::<char>, 0usize);
    let mut flush = |cur: &mut String| {
        let t = cur.trim();
        if !t.is_empty() {
            out.push(t.to_string());
        }
        cur.clear();
    };
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' || (c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
            return None;
        }
        if let Some(open) = quote {
            if c == '\n' {
                return None;
            }
            if c == open {
                quote = None;
            }
            cur.push(c);
        } else {
            match c {
                '"' | '\'' => {
                    if chars.get(i + 1) == Some(&c) && chars.get(i + 2) == Some(&c) {
                        return None;
                    }
                    quote = Some(c);
                    cur.push(c);
                }
                '#' => {
                    while i + 1 < chars.len() && chars[i + 1] != '\n' {
                        i += 1;
                    }
                }
                '\n' if depth == 0 => flush(&mut cur),
                '\n' | '\r' | '\t' => cur.push(' '),
                '{' | '}' => return None,
                '[' => {
                    depth += 1;
                    cur.push(c);
                }
                ']' => {
                    depth -= 1;
                    if depth < 0 {
                        return None;
                    }
                    cur.push(c);
                }
                _ if !c.is_ascii() => return None,
                _ => cur.push(c),
            }
        }
        i += 1;
    }
    if quote.is_some() || depth != 0 {
        return None;
    }
    flush(&mut cur);
    Some(out)
}

/// 허용 목록 — 전체 경로와 값이 여기 있어야 한다
fn allowed(path: &[String], value: &Value) -> bool {
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    let when = |v: &Value| matches!(v, Value::Str(s) if matches!(s.as_str(), "auto" | "always" | "never"));
    match path.as_slice() {
        ["term", "color"] | ["term", "progress", "when"] => when(value),
        ["term", "verbose" | "quiet" | "hyperlinks" | "unicode"] | ["term", "progress", "term-integration"] | ["build", "incremental"] => matches!(value, Value::Bool),
        ["term", "progress", "width"] => matches!(value, Value::Int),
        ["build", "jobs"] => matches!(value, Value::Int) || matches!(value, Value::Str(s) if s == "default"),
        ["build", "rustflags"] | ["target", _, "rustflags"] => flags_ok(value),
        ["alias", _] => matches!(value, Value::Str(_) | Value::List(_)),
        _ => false,
    }
}

/// rustflags 값(글자 하나 = 공백으로 나눔, 또는 글자 배열)이 허용한 깃발만 담았는가.
/// 허용: `-C <이름>[=값]`(아래 codegen_ok) · `--cfg <이름>` · `-D|-W|-A|-F <린트>`. 그 밖(-Z · -L · --extern · --sysroot · --target · -C linker …)은 거절.
fn flags_ok(value: &Value) -> bool {
    let tokens: Vec<&str> = match value {
        Value::Str(s) => s.split_whitespace().collect(),
        Value::List(l) => l.iter().map(String::as_str).collect(),
        _ => return false,
    };
    let mut it = tokens.into_iter();
    while let Some(t) = it.next() {
        let ok = match t {
            "-C" => it.next().is_some_and(codegen_ok),
            "--cfg" => it.next().is_some_and(cfg_ok),
            "-D" | "-W" | "-A" | "-F" => it.next().is_some_and(lint_ok),
            _ if t.starts_with("-C") => codegen_ok(&t[2..]),
            _ if t.starts_with("--cfg=") => cfg_ok(&t[6..]),
            _ if ["-D", "-W", "-A", "-F"].iter().any(|p| t.starts_with(p)) => lint_ok(&t[2..]),
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

/// `-C` 옵션 하나(`이름` 또는 `이름=값`). 값은 경로를 못 쓰게 한정한 글자만. 링커 · 도구를 가리키는 옵션(linker · ar · extra-filename …)은 목록에 없다.
fn codegen_ok(opt: &str) -> bool {
    let (name, value) = opt.split_once('=').map_or((opt, ""), |(n, v)| (n, v));
    let plain = |v: &str| v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b',' | b'.' | b'-'));
    match name {
        "target-feature" | "target-cpu" | "opt-level" | "debuginfo" | "panic" | "relocation-model" | "code-model" | "force-frame-pointers" | "prefer-dynamic" | "lto"
        | "codegen-units" | "strip" | "link-self-contained" | "symbol-mangling-version" | "overflow-checks" | "debug-assertions" | "embed-bitcode" | "no-redzone" => plain(value),
        // 링커에 넘기는 깃발: 링커는 이 읽기에서 돌지 않지만, 경로 · 변수 · 응답 파일(@)을 이름 붙이지 못하게 맨 앞 `/` 나 `-` 하나와 안전한 글자만
        "link-arg" => {
            let body = value.strip_prefix(['/', '-']).unwrap_or(value);
            let body = body.strip_prefix('-').unwrap_or(body);
            !body.is_empty() && body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b',' | b'=' | b'+' | b'-'))
        }
        _ => false,
    }
}

/// `--cfg` 이름: 식별자만(`feature="x"` 꼴은 따옴표가 있어 거절)
fn cfg_ok(name: &str) -> bool {
    !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// 린트 이름: 소문자 · 숫자 · `_` · `::`(clippy::all)
fn lint_ok(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b':'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ripgrep 16.0.0 의 .cargo/config.toml — 글 그대로(주석 포함). 허용 목록에 든 것만 있다.
    const RIPGREP: &str = r#"[target.'cfg(all(target_os = "windows", target_env = "msvc"))']
rustflags = [
  # On Windows MSVC, statically link the C runtime so that the resulting EXE
  # does not depend on the vcruntime DLL.
  #
  # See: https://github.com/BurntSushi/ripgrep/pull/1613
  "-C", "target-feature=+crt-static",
  # On Windows MSVC, delay-load userenv.dll so that it, and the rpcrt4.dll and
  # ucrtbase.dll it pulls in, aren't loaded at startup. std only calls into it
  # from `std::env::home_dir` when USERPROFILE isn't set.
  "-C", "link-arg=/DELAYLOAD:userenv.dll",
  "-C", "link-arg=delayimp.lib",
]

# Do the same static linking for MUSL targets. At the time of writing
# (2023-10-23), this is the default. But the plan is for the default to change
# to dynamic linking. The whole point of MUSL with respect to ripgrep is to
# create a fully statically linked executable.
#
# See: https://github.com/rust-lang/compiler-team/issues/422
# See: https://github.com/rust-lang/compiler-team/issues/422#issuecomment-812135847
[target.x86_64-unknown-linux-musl]
rustflags = [
  "-C", "target-feature=+crt-static",
  "-C", "link-self-contained=yes",
]
"#;

    #[test]
    fn harmless_settings_pass() {
        let ok = [
            "",
            "# 주석만\n\n",
            RIPGREP,
            "[term]\ncolor = \"always\"\nverbose = true\n[term.progress]\nwhen = 'never'\nwidth = 80\n",
            "term.color = \"never\"\nbuild.jobs = 4\n",
            "[build]\njobs = 2\nincremental = false\n",
            "[build]\njobs = \"default\"\nrustflags = [\"--cfg\", \"tokio_unstable\", \"-D\", \"warnings\"]\n",
            "[build]\nrustflags = \"-C target-cpu=native --cfg=docsrs -Aclippy::all\"\n",
            "[alias]\nxtask = \"run --package xtask --\"\nt = [\"test\", \"--workspace\"]\nmetadata = \"run\"\n",
            "[target.'cfg(unix)']\nrustflags = [\"-C\", \"link-arg=-fuse-ld=lld\", \"-Clink-arg=-Wl,--gc-sections\"]\n",
            "[target.\"x86_64-pc-windows-msvc\"]   # 윈도\nrustflags = [\"-Ctarget-feature=+crt-static\"]\n",
        ];
        for (i, t) in ok.iter().enumerate() {
            assert!(is_inert(t), "허용해야 함 #{i}: {t}");
        }
    }

    #[test]
    fn anything_that_can_run_a_program_or_is_unknown_is_refused() {
        let bad = [
            ("rustc-wrapper", "[build]\nrustc-wrapper = \"./x\"\n"),
            ("rustc-wrapper-dotted", "build.rustc-wrapper = \"sccache\"\n"),
            ("workspace-wrapper", "[build]\nrustc-workspace-wrapper = \"./x\"\n"),
            ("rustc", "[build]\nrustc = \"./x\"\n"),
            ("rustdoc", "[build]\nrustdoc = \"./x\"\n"),
            ("runner", "[target.x86_64-unknown-linux-gnu]\nrunner = \"./x\"\n"),
            ("cfg-runner", "[target.'cfg(unix)']\nrunner = [\"./x\", \"--\"]\n"),
            ("linker", "[target.x86_64-unknown-linux-gnu]\nlinker = \"./x\"\n"),
            ("linker-with-flags", "[target.x86_64-unknown-linux-gnu]\nrustflags = [\"-C\", \"target-feature=+crt-static\"]\nlinker = \"./x\"\n"),
            ("env-table", "[env]\nLD_PRELOAD = { value = \"x.so\", relative = true }\n"),
            ("env-plain", "[env]\nFOO = \"1\"\n"),
            ("include", "include = [\"extra.toml\"]\n"),
            ("credential", "[registry]\ncredential-provider = [\"./x\"]\n"),
            ("credential-alias", "[credential-alias]\nx = \"./y\"\n"),
            ("registries", "[registries.x]\nindex = \"https://x\"\n"),
            ("net-git-cli", "[net]\ngit-fetch-with-cli = true\n"),
            ("source", "[source.crates-io]\nreplace-with = \"vendored\"\n"),
            ("unknown-key", "[term]\nsurprise = true\n"),
            ("unknown-table", "[future]\nx = 1\n"),
            ("build-target-dir", "[build]\ntarget-dir = \"/etc\"\n"),
            ("linker-flag", "[build]\nrustflags = [\"-C\", \"linker=./x\"]\n"),
            ("linker-flag-joined", "[build]\nrustflags = [\"-Clinker=./x\"]\n"),
            ("linker-flag-string", "[build]\nrustflags = \"-C linker=./x\"\n"),
            ("codegen-backend", "[build]\nrustflags = [\"-Z\", \"codegen-backend=./x.so\"]\n"),
            ("unstable-joined", "[build]\nrustflags = [\"-Zcodegen-backend=./x.so\"]\n"),
            ("path-flag", "[build]\nrustflags = [\"-L\", \"/tmp/x\"]\n"),
            ("extern", "[build]\nrustflags = [\"--extern\", \"a=/x\"]\n"),
            ("sysroot", "[build]\nrustflags = [\"--sysroot\", \"/x\"]\n"),
            ("target-flag", "[build]\nrustflags = [\"--target\", \"./x.json\"]\n"),
            ("link-arg-path", "[build]\nrustflags = [\"-C\", \"link-arg=-Wl,-plugin,/tmp/x.so\"]\n"),
            ("link-arg-response", "[build]\nrustflags = [\"-C\", \"link-arg=@/tmp/x\"]\n"),
            ("link-arg-var", "[build]\nrustflags = [\"-C\", \"link-arg=$X\"]\n"),
            ("link-arg-empty", "[build]\nrustflags = [\"-C\", \"link-arg=\"]\n"),
            ("extra-filename", "[build]\nrustflags = [\"-C\", \"extra-filename=/x\"]\n"),
            ("cfg-quote", "[build]\nrustflags = [\"--cfg\", \"feature=\\\"x\\\"\"]\n"),
            ("flag-without-value", "[build]\nrustflags = [\"-C\"]\n"),
            ("rustflags-not-a-list", "[build]\nrustflags = 3\n"),
            ("escaped-key", "[build]\n\"\\u0072ustc-wrapper\" = \"./x\"\n"),
            ("escaped-value", "[build]\nrustflags = [\"-C\", \"link-arg=\\u002fx\"]\n"),
            ("multi-line-string", "[build]\nrustflags = \"\"\"\n-C linker=./x\n\"\"\"\n"),
            ("inline-table", "build = { rustc-wrapper = \"./x\" }\n"),
            ("array-of-tables", "[[build]]\njobs = 2\n"),
            ("unclosed-array", "[build]\nrustflags = [\"-C\", \"target-feature=+x\"\n"),
            ("unclosed-string", "[build]\njobs = \"x\n"),
            ("unclosed-header", "[build\njobs = 2\n"),
            ("float", "[build]\njobs = 2.5\n"),
            ("no-value", "[build]\njobs\n"),
            ("table-after-comment-hash-in-string", "[build]\nrustc-wrapper = \"#\"\n"),
            ("non-ascii-key", "[bui\u{ff4c}d]\njobs = 2\n"),
            ("nul", "[build]\njobs = 2\0\n"),
            ("alias-int", "[alias]\nx = 3\n"),
            ("alias-nested", "[alias.x]\ny = \"z\"\n"),
        ];
        for (name, t) in bad {
            assert!(!is_inert(t), "거절해야 함: {name}");
        }
    }

    /// 주석 속 위험한 열쇠는 무시하고, 글자열 속 `#` 은 주석이 아니다
    #[test]
    fn comments_are_skipped_but_not_inside_strings() {
        assert!(is_inert("# rustc-wrapper = \"x\"\n[term]\ncolor = \"auto\" # [env]\n"));
        assert!(!is_inert("[term]\ncolor = \"auto\"\n[build]\nrustc-wrapper = \"a#b\"\n"));
        assert!(is_inert("[alias]\nx = \"run # not a comment\"\n"));
    }

    #[test]
    fn unreadable_or_odd_files_are_refused() {
        let d = std::env::temp_dir().join(format!("code-lanes-cargocfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ok = d.join("ok.toml");
        std::fs::write(&ok, "[build]\njobs = 2\n").unwrap();
        assert!(file_is_inert(&ok));
        assert!(!file_is_inert(&d.join("missing.toml")), "없는 파일");
        assert!(!file_is_inert(&d), "폴더");
        std::fs::write(d.join("bin.toml"), [0xff, 0xfe, b'\n']).unwrap();
        assert!(!file_is_inert(&d.join("bin.toml")), "UTF-8 이 아닌 파일");
        std::fs::write(d.join("big.toml"), "#".repeat(MAX_BYTES as usize + 1)).unwrap();
        assert!(!file_is_inert(&d.join("big.toml")), "너무 큰 파일");
        std::os::unix::fs::symlink(&ok, d.join("link.toml")).unwrap();
        assert!(!file_is_inert(&d.join("link.toml")), "링크는 가리키는 곳이 바뀔 수 있어 거절");
        let _ = std::fs::remove_dir_all(&d);
    }
}
