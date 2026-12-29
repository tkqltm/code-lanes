//! 새 방식(여러 프로젝트를 한 서버가 그리기)의 문 — 뿌리 밖 경로 거절, 저장소 설정이 명령을 못 돌리는 git,
//! 손 규칙 거르기, 나만 읽는 파일 쓰기.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 손 규칙(.code-lanes/flow.json)의 크기 윗선
pub const HAND_MAX: usize = 2 << 20;

/// diff · show 에 붙이는 것 — 저장소 설정의 바깥 비교기 · 글 바꾸기를 안 부르고, 서브모듈 안에서 git 을 돌리지 않는다.
pub const DIFF_SAFE: [&str; 4] = ["--no-ext-diff", "--no-textconv", "--ignore-submodules=dirty", "--submodule=short"];

/// 뿌리 안 상대 경로가 아닌 까닭
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Outside {
    Empty,
    Nul,
    Absolute,
    DotDot,
    LinkLeavesRoot,
}

/// 저장소 뿌리에서 본 상대 경로로 고친다(`.` · 겹친 `/` 를 지움). 절대 경로 · `..` 는 받지 않고,
/// 링크를 따라간 곳이 뿌리 밖이면(끊긴 링크 포함) 거절한다. 없는 파일은 받는다(지운 파일을 묻는 일).
pub fn safe_rel(root: &Path, input: &str) -> Result<String, Outside> {
    if input.is_empty() {
        return Err(Outside::Empty);
    }
    if input.contains('\0') {
        return Err(Outside::Nul);
    }
    if input.starts_with('/') {
        return Err(Outside::Absolute);
    }
    let mut parts = Vec::new();
    for seg in input.split('/') {
        match seg {
            "" | "." => {}
            ".." => return Err(Outside::DotDot),
            seg => parts.push(seg),
        }
    }
    if parts.is_empty() {
        return Err(Outside::Empty);
    }
    let rel = parts.join("/");
    let base = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    match real_missing(&base, Path::new(&rel)) {
        Some(end) if end.starts_with(&base) => Ok(rel),
        _ => Err(Outside::LinkLeavesRoot),
    }
}

/// 링크를 다 따라간 자리(`realpath -m`) — 없는 조각은 글 그대로 붙인다. base 는 이미 정리한 경로.
/// 링크를 40번 넘게 따라가면(고리) None.
pub fn real_missing(base: &Path, rest: &Path) -> Option<PathBuf> {
    use std::collections::VecDeque;
    use std::ffi::OsString;
    use std::path::Component;
    let parts = |p: &Path| p.components().filter(|c| !matches!(c, Component::RootDir | Component::Prefix(_))).map(|c| c.as_os_str().to_os_string()).collect::<Vec<OsString>>();
    let mut at = base.to_path_buf();
    let mut todo: VecDeque<OsString> = parts(rest).into();
    let mut hops = 0;
    while let Some(part) = todo.pop_front() {
        if part == "." {
            continue;
        }
        if part == ".." {
            at.pop(); // at 에는 링크가 없으니 글자로 올라가도 커널과 같다
            continue;
        }
        let next = at.join(&part);
        if !std::fs::symlink_metadata(&next).is_ok_and(|m| m.file_type().is_symlink()) {
            at = next;
            continue;
        }
        hops += 1;
        if hops > 40 {
            return None;
        }
        let to = std::fs::read_link(&next).ok()?;
        if to.is_absolute() {
            at = PathBuf::from("/");
        }
        for p in parts(&to).into_iter().rev() {
            todo.push_front(p);
        }
    }
    Some(at)
}

/// 목록을 거치지 않고 이름으로 찾아 읽는 저장소 파일(설정 · 매니페스트)의 글 — 링크를 따라간 자리가 뿌리 안인 보통 파일이고
/// max 바이트를 넘지 않을 때만. 저장소가 둔 링크가 뿌리 밖의 파일이나 끝없는 장치(/dev/zero)를 가리킬 수 있다.
pub fn text_inside(root: &Path, rel: &str, max: u64) -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let at = root.join(safe_rel(root, rel).ok()?);
    // O_NONBLOCK: FIFO 를 여는 데서 멈추지 않게
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(at).ok()?;
    file.metadata().ok().filter(|m| m.is_file() && m.len() <= max)?;
    let mut text = String::new();
    file.take(max + 1).read_to_string(&mut text).ok()?; // 읽는 사이 자란 파일도 max 까지만
    (text.len() as u64 <= max).then_some(text)
}

/// 목록을 거친 파일을 통째로 읽는다 — 보통 파일이고 64MiB 를 넘지 않을 때만. 목록은 읽지 않기로 한 큰 파일도 이름으로는 싣고,
/// 빈 자리가 많은 몇 GB 짜리 파일은 git 에 몇 KB 로 들어간다. 링크가 뿌리 밖을 가리키는 파일은 목록(build::cut)이 이미 뺐다.
pub fn read_listed(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    // O_NONBLOCK: 규칙이 적은 이름이 FIFO 이면 여는 데서 멈춘다
    let mut file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    file.metadata().ok().filter(|m| m.is_file() && m.len() <= 64 << 20)?;
    let mut raw = Vec::new();
    file.read_to_end(&mut raw).ok()?;
    Some(raw)
}

/// 프로젝트 id 의 꼴 — `<폴더 이름>-<16진 8자>`. 캐시 폴더를 지우기 전에도 본다.
pub fn valid_id(id: &str) -> bool {
    let Some((name, hash)) = id.rsplit_once('-') else { return false };
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    hash.len() == 8
        && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && (1..=40).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(plain)
}

/// 나만 읽는(0600) 파일로 바꿔 단다 — 대상 옆 임시 파일에 쓴 뒤 이름을 바꾼다.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let tmp = crate::maps::tmp_beside(path);
    let put = || -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?; // umask 가 더 좁혔으면 되돌린다
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&tmp, path)
    };
    put().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// PATH 에 쓸 자리가 하나도 안 남았을 때 — 빈 PATH 를 물려받은 자식은 선 폴더(저장소)에서 프로그램을 찾는다.
const SYSTEM_PATH: &str = "/usr/bin:/bin";

/// 절대 경로인 자리만 — 빈 자리 · 상대 자리는 자식이 선 폴더(저장소)를 뜻해 저장소가 넣어 둔 프로그램을 돌리게 된다.
fn fixed_dirs(path: &std::ffi::OsStr) -> Vec<PathBuf> {
    std::env::split_paths(path).filter(|d| d.is_absolute()).collect()
}

/// 언어 엔진이 사용자 자리에 깔리는 폴더(`uv tool install` · `pipx` · rustup) — PATH 에 없으면 맨 뒤에 더한다.
/// 서버는 처음 띄운 프로그램의 PATH 를 끝까지 쓰므로, 답에 적힌 대로 도구를 깐 사람이 셸을 새로 열어 PATH 를 고쳐도 여기에는 닿지 않는다.
pub fn with_tool_dirs(path: &std::ffi::OsStr, home: Option<&Path>) -> std::ffi::OsString {
    let mut dirs = fixed_dirs(path);
    if dirs.is_empty() {
        dirs = fixed_dirs(SYSTEM_PATH.as_ref());
    }
    for d in [".local/bin", ".cargo/bin"].iter().filter_map(|d| Some(home?.join(d))) {
        if d.is_absolute() && !dirs.contains(&d) && std::env::join_paths([&d]).is_ok() {
            dirs.push(d);
        }
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| SYSTEM_PATH.into())
}

/// 새 띄우기(daemon)가 줄기를 만들기 전에 지운다 — 읽개 · git · 엔진 자식이 물려받아 딴 코드를 읽거나 딴 저장소를 보지 않게.
/// 옛 방식은 그대로 둔다.
pub fn scrub_process_env() {
    for var in ["NODE_OPTIONS", "NODE_PATH", "PHPRC", "PHP_INI_SCAN_DIR", "VIRTUAL_ENV", "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_EXTERNAL_DIFF", "GIT_CONFIG_PARAMETERS"] {
        std::env::remove_var(var);
    }
}

/// 프로젝트 하나를 위해 띄우는 자식에게 줄 것
struct Around {
    /// PATH 에서 그 프로젝트 안의 폴더(켜 둔 .venv/bin · node_modules/.bin …)를 뺀 것
    path: std::ffi::OsString,
    /// 그 PATH 에서 찾은 git 의 절대 경로
    git: PathBuf,
}

impl Around {
    fn of(root: &Path, path: &std::ffi::OsStr) -> Around {
        use std::os::unix::fs::PermissionsExt;
        let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        // 링크를 따라간 자리로 본다 — 밖에 있는 링크가 프로젝트 안을 가리켜도 안의 것이다
        let out = |p: &Path| real_missing(Path::new("/"), p).is_some_and(|real| !real.starts_with(&root));
        let mut dirs = fixed_dirs(path);
        dirs.retain(|d| out(d));
        if dirs.is_empty() {
            dirs = fixed_dirs(SYSTEM_PATH.as_ref());
        }
        let runs = |p: &PathBuf| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
        // 없으면 없는 자리를 그대로 부르게 둔다 — 띄우기가 "없음" 으로 실패한다
        let git = dirs.iter().map(|d| d.join("git")).find(|p| runs(p) && out(p)).unwrap_or_else(|| "/usr/bin/git".into());
        Around { path: std::env::join_paths(dirs).unwrap_or_else(|_| SYSTEM_PATH.into()), git }
    }
}

/// git 은 고침 하나에도 여러 번 돌므로 PATH 의 폴더를 매번 따라가 보지 않고 몇 초 기억한다. PATH 글이 달라지면 다시 본다.
fn around(root: &Path) -> std::sync::Arc<Around> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::{Duration, Instant};
    type Seen = HashMap<PathBuf, (Instant, std::ffi::OsString, Arc<Around>)>;
    static SEEN: OnceLock<Mutex<Seen>> = OnceLock::new();
    const KEEP: Duration = Duration::from_secs(5);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let seen = SEEN.get_or_init(Default::default);
    if let Some((at, of, got)) = seen.lock().unwrap_or_else(|e| e.into_inner()).get(root) {
        if at.elapsed() < KEEP && *of == path {
            return got.clone();
        }
    }
    let got = Arc::new(Around::of(root, &path));
    let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
    seen.retain(|_, (at, ..)| at.elapsed() < KEEP);
    seen.insert(root.to_path_buf(), (Instant::now(), path, got.clone()));
    got
}

/// 프로젝트 root 를 위해 프로그램을 띄우는 명령 — 그 자식이 이름으로 부르는 것(rust-analyzer 의 cargo · rustc …)이
/// 프로젝트 안의 프로그램이 되지 않게 PATH 를 거른다.
pub fn tool(program: &Path, root: &Path) -> Command {
    let mut c = Command::new(program);
    c.env("PATH", &around(root).path);
    c
}

/// `git -C root …` — 저장소 설정이 조회 중에 명령을 돌리는 자리 셋(fsmonitor · 훅 · 서명 확인)을 끈다. 옛 · 새 방식이 함께 쓴다.
/// git 은 프로젝트 밖의 것을 절대 경로로 부른다(이름으로 부르면 PATH 를 바꾼 자식을 띄우는 길이 느리다).
pub fn git(root: &Path) -> Command {
    let mut c = tool(&around(root).git, root);
    c.arg("-C").arg(root).args(["-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null", "-c", "log.showSignature=false"]);
    c
}

/// 새 방식의 git — 부분 복제의 뒤늦은 받기(원격 명령)와 색인 다시 쓰기를 막는다. 옛 git 은 GIT_NO_LAZY_FETCH 를 모르므로
/// 모든 전송도 막는다(빈 허용 목록 — 저장소 설정의 protocol.*.allow 보다 앞선다). 새 방식의 git 은 받을 일이 없다.
pub fn lock_down(cmd: &mut Command) {
    cmd.env("GIT_NO_LAZY_FETCH", "1").env("GIT_ALLOW_PROTOCOL", "").env("GIT_OPTIONAL_LOCKS", "0");
}

/// 새 방식의 git — 저장소(local · worktree) 설정에 있는 거름(filter)의 clean · process 를 cmd 에서만 끈다. 사용자 · 시스템 설정의
/// 거름은 그대로다. `-c` 는 `=` 이 든 이름을 못 가리키므로 환경(GIT_CONFIG_KEY_n)으로 준다. 설정을 못 읽으면 Err — 그때는 git 을 돌리지 않는다.
pub fn filter_off(root: &Path, cmd: &mut Command) -> Result<(), String> {
    let mut ask = git(root);
    lock_down(&mut ask);
    let out = ask.args(["config", "--show-scope", "--name-only", "-z", "--get-regexp", r"^filter\."]).output().map_err(|e| format!("git config: {e}"))?;
    match out.status.code() {
        Some(0) => {}
        Some(1) => return Ok(()), // 거름이 하나도 없음
        _ => return Err(format!("git config: {}", String::from_utf8_lossy(&out.stderr).trim())),
    }
    let text = String::from_utf8(out.stdout).map_err(|_| "git config: filter name is not UTF-8".to_string())?;
    let mut fields = text.split_terminator('\0');
    let mut names = std::collections::BTreeSet::new();
    while let (Some(scope), Some(key)) = (fields.next(), fields.next()) {
        if matches!(scope, "local" | "worktree") {
            if let Some((name, _)) = key.strip_prefix("filter.").and_then(|k| k.rsplit_once('.')) {
                names.insert(name);
            }
        }
    }
    let pairs: Vec<(String, &str)> = names.iter().flat_map(|n| [(format!("filter.{n}.clean"), ""), (format!("filter.{n}.process"), ""), (format!("filter.{n}.required"), "false")]).collect();
    cmd.env("GIT_CONFIG_COUNT", pairs.len().to_string());
    for (i, (key, value)) in pairs.iter().enumerate() {
        cmd.env(format!("GIT_CONFIG_KEY_{i}"), key).env(format!("GIT_CONFIG_VALUE_{i}"), value);
    }
    Ok(())
}

/// 손 규칙 — `flow` 칸만 남기고(다른 칸은 서버가 파일을 읽는 길이 따로 있다), 그 안의 모든 "file" 값이 뿌리 안이어야 한다.
/// 오류 글은 영어(MCP 로 그대로 나간다).
pub fn hand_rules(root: &Path, raw: &[u8]) -> Result<Value, String> {
    if raw.len() > HAND_MAX {
        return Err(format!("flow.json is larger than {HAND_MAX} bytes"));
    }
    let raw = raw.strip_prefix("\u{FEFF}".as_bytes()).unwrap_or(raw);
    let mut all: Value = serde_json::from_slice(raw).map_err(|e| format!("flow.json: {e}"))?;
    let flow = all.get_mut("flow").map(Value::take).filter(Value::is_object).ok_or("flow.json has no \"flow\" object")?;
    inside(root, &flow)?;
    let mut conf = serde_json::json!({ "flow": flow });
    if let Some(run) = all.get_mut("runtime").map(Value::take).filter(|r| !r.is_null()) {
        inside(root, &run)?;
        conf["runtime"] = run;
    }
    Ok(conf)
}

fn inside(root: &Path, v: &Value) -> Result<(), String> {
    match v {
        Value::Array(items) => items.iter().try_for_each(|x| inside(root, x)),
        Value::Object(map) => map.iter().try_for_each(|(key, x)| {
            if key != "file" {
                return inside(root, x);
            }
            let path = x.as_str().ok_or("flow.json: \"file\" must be a string")?;
            safe_rel(root, path).map(drop).map_err(|why| format!("flow.json: \"file\": {path:?} is not inside the project ({why:?})"))
        }),
        _ => Ok(()),
    }
}

/// 화면 문 — Host 이름이 이 컴퓨터(127.0.0.1 · localhost)인가. 포트는 가리지 않는다(SSH 터널).
pub fn host_ok(host: Option<&str>) -> bool {
    let Some(host) = host else { return false };
    let (name, port) = host.split_once(':').map_or((host, None), |(name, port)| (name, Some(port)));
    (name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")) && port.is_none_or(|p| p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok())
}

/// Origin 은 없거나 그 Host 의 http 여야 한다
pub fn origin_ok(origin: Option<&str>, host: &str) -> bool {
    origin.is_none_or(|o| o.strip_prefix("http://").is_some_and(|at| at.eq_ignore_ascii_case(host)))
}

/// 화면 열쇠 — /dev/urandom 32바이트를 16진 글로. 서버가 사는 동안만, 파일에 안 적는다.
pub fn new_key() -> std::io::Result<String> {
    use std::io::Read;
    let mut raw = [0u8; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut raw)?;
    Ok(raw.iter().map(|b| format!("{b:02x}")).collect())
}

/// 열쇠 견줌 — 걸리는 시간이 어디서 다른지에 달리지 않게. 빈 열쇠는 무엇과도 같지 않다.
pub fn key_eq(a: &str, b: &str) -> bool {
    !a.is_empty() && a.len() == b.len() && std::hint::black_box(a.bytes().zip(b.bytes()).fold(0, |all, (x, y)| all | (x ^ y))) == 0
}

/// 시험 여러 곳이 함께 쓰는 것
#[cfg(test)]
pub(crate) mod testkit {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// 빈 임시 폴더(정리한 경로)
    pub fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("code-lanes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("임시 폴더");
        std::fs::canonicalize(&dir).expect("정리한 경로")
    }

    /// 시험이 곧바로 돌릴 가짜 실행 파일을 `sh` 자식이 쓰게 한다(직접 쓰면 ETXTBSY — build.rs 시험의 fake_tool 과 같은 까닭).
    pub fn fake_tool(path: &Path, script: &str) {
        let wrote = Command::new("sh").arg("-c").arg("printf '%s' \"$2\" > \"$1\" && chmod 755 \"$1\"").arg("sh").arg(path).arg(script).status().expect("sh");
        assert!(wrote.success(), "{}", path.display());
    }

    /// MCP 답 시험의 원문(계획 §19 T6) — run 이 load(같은 파일)와 save(다른 파일)를 부르고, 시험이 save 를 부른다.
    pub const MCP_SOURCES: [(&str, &str); 3] = [
        ("app/main.py", "def run():\n    load()\n    save(1)\n\ndef load():\n    pass\n"),
        ("app/store.py", "def save(x):\n    pass\n"),
        ("tests/test_store.py", "def test_save():\n    save(2)\n"),
    ];

    pub fn mcp_sources(root: &Path) {
        for (rel, text) in MCP_SOURCES {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().expect("부모")).expect("폴더");
            std::fs::write(path, text).expect("원문");
        }
    }

    /// 쓰는 사람의 설정에 안 기대는 git 명령 꾸미기
    pub fn hermetic(cmd: &mut Command) -> &mut Command {
        cmd.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_AUTHOR_NAME", "t").env("GIT_AUTHOR_EMAIL", "t@t").env("GIT_COMMITTER_NAME", "t").env("GIT_COMMITTER_EMAIL", "t@t")
    }

    /// 시험 저장소를 만들거나 고치는 git — 실패하면 시험이 깨진다. 돌려주는 것 = 표준 출력.
    pub fn git_ok(dir: &Path, args: &[&str]) -> String {
        let out = hermetic(Command::new("git").arg("-C").arg(dir).args(args)).output().expect("git");
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::testkit::{fake_tool, git_ok, hermetic, temp};
    use super::*;
    use serde_json::json;

    #[test]
    fn user_tool_folders_come_last_and_once() {
        let of = |path: &str, home: &str| with_tool_dirs(path.as_ref(), Some(Path::new(home))).into_string().unwrap();
        assert_eq!(of("/usr/bin:/bin", "/h"), "/usr/bin:/bin:/h/.local/bin:/h/.cargo/bin");
        assert_eq!(of("/h/.local/bin:/bin", "/h"), "/h/.local/bin:/bin:/h/.cargo/bin");
        assert_eq!(of("/bin", "h"), "/bin", "집을 모르면 그대로");
        // 빈 자리 · 상대 자리는 자식이 선 폴더(저장소)를 뜻한다 — 버린다
        for path in [":/usr/bin::/bin:", ".:/usr/bin:./bin:/bin", "node_modules/.bin:/usr/bin:/bin:../x"] {
            assert_eq!(of(path, "h"), "/usr/bin:/bin", "{path:?}");
        }
        assert_eq!(of("", "h"), SYSTEM_PATH, "빈 PATH 를 물려주면 자식이 선 폴더를 찾는다");
        assert_eq!(of("/bin", "/a:b"), "/bin", "PATH 에 못 적는 집");
        assert_eq!(with_tool_dirs(".:/bin".as_ref(), None), "/bin", "집을 몰라도 거른다");
    }

    /// 켜 둔 .venv/bin 처럼 프로젝트 안의 폴더가 절대 경로로 PATH 에 있을 때. PATH 는 프로세스 것이라 시험 실행 파일을 다시 띄워 본다.
    #[test]
    fn git_inside_the_project_is_not_run() {
        if let Some(root) = std::env::var_os("CODE_LANES_PATH_CHILD") {
            let out = git(Path::new(&root)).arg("--version").output();
            println!("git={:?}", out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()));
            return;
        }
        let d = temp("gate-git");
        let (root, mark) = (d.join("proj"), d.join("mark"));
        std::fs::create_dir_all(root.join(".venv/bin")).unwrap();
        fake_tool(&root.join(".venv/bin/git"), &format!("#!/bin/sh\n: > '{}'\necho fake\n", mark.display()));
        std::os::unix::fs::symlink(root.join(".venv/bin"), d.join("alias")).unwrap();
        std::fs::create_dir_all(d.join("mine")).unwrap();
        std::os::unix::fs::symlink(root.join(".venv/bin/git"), d.join("mine/git")).unwrap();
        for first in [root.join(".venv/bin"), d.join("alias"), d.join("alias/../bin"), d.join("mine")] {
            let path = std::env::join_paths([first.clone(), "/usr/bin".into(), "/bin".into()]).unwrap();
            let out = Command::new(std::env::current_exe().unwrap()).args(["gate::tests::git_inside_the_project_is_not_run", "--exact", "--nocapture"]).env("CODE_LANES_PATH_CHILD", &root).env("PATH", path).output().unwrap();
            let said = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(said.contains("git=Ok(\"git version") && !mark.exists(), "{}: {said}", first.display());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn dotdot_and_symlink_escape_refused() {
        let d = temp("gate-rel");
        let root = d.join("proj");
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::create_dir_all(d.join("outside")).unwrap();
        std::fs::write(root.join("a/b.rs"), "").unwrap();
        std::fs::write(d.join("outside/x"), "").unwrap();
        let link = |to: &str, at: &str| std::os::unix::fs::symlink(to, root.join(at)).unwrap();
        link(d.join("outside").to_str().unwrap(), "out");
        link("../outside", "rel");
        link(d.join("nowhere/zz").to_str().unwrap(), "dead");
        link("a", "in");
        link("a/missing", "deadin");
        link("loop", "loop");
        let got = |p: &str| safe_rel(&root, p);
        for (input, why) in [("", Outside::Empty), (".", Outside::Empty), ("a\0b", Outside::Nul), ("/etc/passwd", Outside::Absolute), ("../x", Outside::DotDot), ("a/../../x", Outside::DotDot), ("out/x", Outside::LinkLeavesRoot), ("out", Outside::LinkLeavesRoot), ("rel/x", Outside::LinkLeavesRoot), ("dead", Outside::LinkLeavesRoot), ("loop", Outside::LinkLeavesRoot)] {
            assert_eq!(got(input), Err(why), "{input:?}");
        }
        for (input, want) in [("./a/b.rs", "a/b.rs"), ("a//b.rs", "a/b.rs"), ("a/gone.rs", "a/gone.rs"), ("in/b.rs", "in/b.rs"), ("deadin", "deadin")] {
            assert_eq!(got(input), Ok(want.to_string()), "{input:?}");
        }
        // 뿌리가 링크여도 안의 파일은 안이다
        std::os::unix::fs::symlink(&root, d.join("alias")).unwrap();
        assert_eq!(safe_rel(&d.join("alias"), "a/b.rs"), Ok("a/b.rs".to_string()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn listed_files_are_read_whole_only_up_to_a_size() {
        let d = temp("gate-listed");
        let root = d.to_str().unwrap();
        std::fs::write(d.join("package.json"), "{}\r\n").unwrap();
        assert_eq!((crate::links::read(root, "package.json").as_deref(), crate::xref::read_text(root, "package.json").as_deref()), (Some("{}\n"), Some("{}\r\n")));
        // 빈 자리가 많은 파일은 git 에 몇 KB 로 들어간다 — 크기만 크다
        std::fs::File::options().write(true).open(d.join("package.json")).unwrap().set_len((64 << 20) + 1).unwrap();
        assert!(crate::links::read(root, "package.json").is_none(), "links::read");
        assert!(crate::xref::read_text(root, "package.json").is_none(), "xref::read_text");
        assert!(crate::xref::read_text(root, ".").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn repo_config_cannot_run_commands() {
        let d = temp("gate-config");
        let repo = d.join("r");
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        std::fs::create_dir_all(d.join("hooks")).unwrap();
        git_ok(&repo, &["init", "-q"]);
        const MARKS: [&str; 6] = ["fsmonitor", "hook", "clean", "process", "odd", "gpg"];
        let mark = |name: &str| d.join(format!("mark-{name}"));
        let tool = |at: PathBuf, name: &str, then: &str| fake_tool(&at, &format!("#!/bin/sh\n: > '{}'\n{then}\n", mark(name).display()));
        tool(d.join("fsmonitor"), "fsmonitor", "exit 1");
        tool(d.join("hooks/post-index-change"), "hook", "exit 0");
        tool(d.join("clean"), "clean", "cat");
        tool(d.join("process"), "process", "exit 1");
        tool(d.join("odd"), "odd", "cat");
        tool(d.join("gpg"), "gpg", "exit 1");
        // `=` 이 든 거름 이름은 -c 로는 못 끈다. 거름 process 는 git 을 죽게 해 차례가 마지막인 z.dat 에 건다
        std::fs::write(repo.join(".gitattributes"), "*.txt filter=x\n*.dat filter=y\n*.odd filter=o=dd\n").unwrap();
        let files = ["a.odd", "a.txt", "z.dat", "t.raw"];
        for f in files {
            std::fs::write(repo.join(f), "one\n").unwrap();
            // 색인과 같은 초에 쓴 파일은 git 이 내용을 다시 봐(racy git) 거름이 돈다 — 옛 시각으로 둔다
            let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(946_684_800);
            std::fs::File::options().write(true).open(repo.join(f)).unwrap().set_modified(old).unwrap();
        }
        git_ok(&repo, &["add", ".gitattributes", "a.odd", "a.txt", "t.raw", "z.dat"]);
        git_ok(&repo, &["commit", "-qm", "c"]);
        // 서명 머리가 든 커밋 — showSignature 가 켜져 있으면 gpg.program 이 돈다
        let (tree, parent) = (git_ok(&repo, &["write-tree"]), git_ok(&repo, &["rev-parse", "HEAD"]));
        let text = format!("tree {tree}\nparent {parent}\nauthor t <t@t> 1700000000 +0000\ncommitter t <t@t> 1700000000 +0000\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n abc\n -----END PGP SIGNATURE-----\n\nsigned\n");
        std::fs::write(d.join("commit.txt"), text).unwrap();
        let signed = git_ok(&repo, &["hash-object", "-t", "commit", "-w", d.join("commit.txt").to_str().unwrap()]);
        git_ok(&repo, &["update-ref", "HEAD", &signed]);
        let at = |name: &str| d.join(name).to_str().unwrap().to_string();
        for (key, value) in [
            ("core.fsmonitor", at("fsmonitor")),
            ("core.hooksPath", at("hooks")),
            ("filter.x.clean", at("clean")),
            ("filter.x.required", "true".into()),
            ("filter.y.process", at("process")),
            ("filter.o=dd.clean", at("odd")),
            ("log.showSignature", "true".into()),
            ("gpg.program", at("gpg")),
        ] {
            git_ok(&repo, &["config", key, &value]);
        }
        // 색인을 다시 쓰게(그때 훅) t.raw 는 도장만 바꾸고, 거름이 돌게 나머지는 내용을 바꾼다
        let touch = || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            std::fs::write(repo.join("t.raw"), "one\n").unwrap();
        };
        let dirty = |round: usize| {
            touch();
            for f in &files[..3] {
                std::fs::write(repo.join(f), format!("changed {round}\n")).unwrap();
            }
        };
        let marked = || MARKS.iter().copied().filter(|m| mark(m).exists()).collect::<Vec<_>>();
        let clear = || MARKS.iter().for_each(|m| drop(std::fs::remove_file(mark(m))));
        let plain = |args: &[&str]| {
            let _ = hermetic(Command::new("git").arg("-C").arg(&repo).args(args)).output().unwrap();
        };
        let asks: [&[&str]; 4] = [&["ls-files", "-co", "--exclude-standard"], &["diff", "--name-only", "HEAD"], &["diff", "--stat"], &["show", "--name-only", "--format=", "HEAD"]];
        // 대조: 단속 없는 git 은 여섯 가지를 다 돌린다. 훅은 색인을 다시 쓰는 diff 에서 — 내용을 바꾸기 전에 본다
        let mut ran = std::collections::BTreeSet::new();
        touch();
        clear();
        plain(&["diff", "--stat"]);
        ran.extend(marked());
        for (round, args) in asks.iter().enumerate() {
            dirty(round);
            clear();
            plain(args);
            ran.extend(marked());
        }
        assert_eq!(ran, MARKS.iter().copied().collect(), "대조에서 안 돈 항목이 있으면 이 시험은 그것을 못 지킨다");
        // 새 방식의 단속: 아무것도 안 돌고 답은 나온다
        for (round, args) in asks.iter().enumerate() {
            dirty(10 + round);
            clear();
            let mut cmd = git(&repo);
            hermetic(&mut cmd);
            lock_down(&mut cmd);
            filter_off(&repo, &mut cmd).unwrap();
            cmd.arg(args[0]);
            if matches!(args[0], "diff" | "show") {
                cmd.args(DIFF_SAFE);
            }
            let out = cmd.args(&args[1..]).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
            assert_eq!(marked(), Vec::<&str>::new(), "{args:?}");
            if args[0] != "show" {
                assert!(String::from_utf8_lossy(&out.stdout).contains("a.txt"), "{args:?}");
            }
        }
        // 옛 방식도 쓰는 git() 만으로 fsmonitor · 훅 · 서명 확인은 안 돈다
        dirty(20);
        clear();
        let out = hermetic(git(&repo).args(["show", "--name-only", "--format=", "HEAD"])).output().unwrap();
        assert!(out.status.success());
        let _ = hermetic(git(&repo).args(["ls-files", "-co", "--exclude-standard"])).output().unwrap();
        assert_eq!(marked(), Vec::<&str>::new());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn hand_rules_cannot_read_outside_root() {
        let d = temp("gate-hand");
        let root = d.join("proj");
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(d.join("x"), "").unwrap();
        std::os::unix::fs::symlink(&d, root.join("up")).unwrap();
        let ask = |v: &Value| hand_rules(&root, v.to_string().as_bytes());
        for bad in ["/etc/hostname", "../x", "up/x", ""] {
            let edges = json!({"flow": {"edges": [{"from": "s1:a", "to": "s2:b", "at": [{"file": "a/b.rs", "re": "x"}, {"file": bad, "re": "x"}]}]}});
            assert!(ask(&edges).is_err(), "edges {bad:?}");
            let deep = json!({"flow": {"a": {"b": {"c": {"d": [{"file": bad, "re": "x"}]}}}}});
            assert!(ask(&deep).is_err(), "deep {bad:?}");
        }
        assert!(ask(&json!({"flow": {"edges": [{"at": [{"file": 3, "re": "x"}]}]}})).is_err(), "글이 아닌 file");
        let run = |file: &str| json!({"flow": {}, "runtime": {"boxes": [{"id": "a", "at": [{"file": file, "re": "x"}]}]}});
        assert!(ask(&run("../x")).is_err() && ask(&run("a/b.rs")) == Ok(run("a/b.rs")), "runtime");
        // flow · runtime 밖의 칸은 버리고 안쪽 경로는 그대로
        let flow = json!({"stages": [{"id": "s1"}], "edges": [{"at": [{"file": "a/b.rs", "re": "x"}]}]});
        let all = json!({"flow": flow, "places": {"boxes": [{"at": [{"file": "/etc/hostname"}]}]}, "other": {"graph": "../x"}, "show_index_notes": false});
        assert_eq!(ask(&all), Ok(json!({"flow": flow})));
        assert_eq!(hand_rules(&root, format!("\u{FEFF}{all}").as_bytes()), Ok(json!({"flow": flow})), "BOM");
        assert!(ask(&json!({"r": {"flow": flow}})).is_err(), "flow 칸이 없음");
        assert!(hand_rules(&root, b"{").is_err());
        let big = json!({"flow": {"pad": "x".repeat(HAND_MAX)}});
        assert!(ask(&big).is_err(), "2MiB 윗선");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn screen_door_takes_local_names_and_random_keys() {
        for ok in ["127.0.0.1", "127.0.0.1:7391", "localhost", "LocalHost:1", "localhost:65535"] {
            assert!(host_ok(Some(ok)), "{ok}");
        }
        for bad in ["", "evil.example", "localhost.evil.example", "127.0.0.1.evil", "127.0.0.2", "[::1]:80", "localhost:", "localhost:80x", "localhost:70000", "a@localhost", "localhost:80:80"] {
            assert!(!host_ok(Some(bad)), "{bad}");
        }
        assert!(!host_ok(None));
        assert!(origin_ok(None, "localhost:5") && origin_ok(Some("http://localhost:5"), "localhost:5"));
        for bad in ["null", "", "https://localhost:5", "http://127.0.0.1:5", "http://localhost:6", "http://localhost:5/", "http://evil.example"] {
            assert!(!origin_ok(Some(bad), "localhost:5"), "{bad}");
        }
        let (a, b) = (new_key().unwrap(), new_key().unwrap());
        assert!(a.len() == 64 && a.bytes().all(|c| c.is_ascii_hexdigit()) && a != b, "{a} {b}");
        assert!(key_eq(&a, &a) && !key_eq(&a, &b) && !key_eq(&a, &a[..63]) && !key_eq("", &a) && !key_eq("", ""), "빈 열쇠는 무엇과도 안 같다");
    }

    #[test]
    fn private_files_are_0600_and_ids_have_a_hash() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp("gate-private");
        let path = d.join("projects.json");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "임시 파일이 남지 않는다");
        for good in ["a-0123abcd", "My.proj_1-ffffffff", &format!("{}-00000000", "a".repeat(40))] {
            assert!(valid_id(good), "{good}");
        }
        for bad in ["", "-0123abcd", "a", "a-0123abc", "a-0123ABCD", "_a-0123abcd", ".a-0123abcd", "a/b-0123abcd", "..-0123abcd", "한-0123abcd", &format!("{}-00000000", "a".repeat(41))] {
            assert!(!valid_id(bad), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
