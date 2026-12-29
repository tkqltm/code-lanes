//! `code-lanes doctor` — 깔린 것이 서로 맞물려 있는지 본다.
//! 아무것도 쓰지 않고(잠금 파일 포함) 서버도 안 띄운다. AI 도구의 명령도 부르지 않는다 — 설정 파일만 읽는다.
//! `fail` 은 고쳐야 도는 것, `warn` 은 덜 되는 것, `unknown` 은 여기서 알 수 없는 것. 전체 `ok` 는 fail 이 없다는 뜻이다.

use crate::agents::{self, Agent, Env, McpState, Scope};
use crate::daemon::{self, Daemon};
use crate::{files, jsonedit, setup, uninstall};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// 훅 한 번의 시간 — 훅은 이만큼 지나면 스스로 끝나 덧붙일 글을 놓친다
const HOOK_BUDGET: Duration = Duration::from_millis(150);
const HOOK_RUNS: usize = 5;
const HOOK_LIMIT: Duration = Duration::from_secs(2);
/// 언어 엔진 하나에 판을 묻는 시간의 끝 — rustup 껍데기는 도구 모음을 고르느라 0.1초 넘게 걸리기도 한다
const ENGINE_LIMIT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Ok,
    Unknown,
    Warn,
    Fail,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Unknown => "unknown",
            Status::Warn => "warn",
            Status::Fail => "fail",
        }
    }
}

pub struct Check {
    pub id: String,
    pub status: Status,
    pub text: String,
    pub fix: Option<String>,
}

impl Check {
    fn new(id: impl Into<String>) -> Check {
        Check { id: id.into(), status: Status::Ok, text: String::new(), fix: None }
    }

    /// 본 것 하나를 더한다. 상태는 가장 나쁜 것, 고치는 법은 그 상태의 첫 것(빈 글은 없음)
    fn add(&mut self, status: Status, text: impl AsRef<str>, fix: &str) {
        if status > self.status {
            (self.status, self.fix) = (status, None);
        }
        if status == self.status && self.fix.is_none() && !fix.is_empty() {
            self.fix = Some(fix.to_string());
        }
        if !self.text.is_empty() {
            self.text.push_str("; ");
        }
        self.text.push_str(text.as_ref());
    }
}

/// 세 실행 파일과 언어별 읽개. 읽개를 찾는 차례는 code-lanesd 와 같다(환경 값 → 옆 → PATH)
fn binaries(env: &Env) -> Check {
    let mut c = Check::new("bin");
    c.add(Status::Ok, format!("code-lanes {} in {}", env!("CARGO_PKG_VERSION"), env.bin.display()), "");
    for name in ["code-lanes-hook", "code-lanesd"] {
        if !agents::executable(&env.bin.join(name)) {
            c.add(Status::Fail, format!("{name} is not next to code-lanes"), "install code-lanes, code-lanes-hook and code-lanesd into one folder");
        }
    }
    let reader = |name: &str, var: &str| {
        let given = env.var(var).map(PathBuf::from).or_else(|| Some(env.bin.join(name)).filter(|p| p.is_file()));
        given.or_else(|| agents::on_path(env, name)).filter(|p| agents::executable(p)).is_some()
    };
    if !reader("code-lanes-tsread", "CODE_LANES_TSREAD") {
        c.add(Status::Warn, "code-lanes-tsread is missing, so most languages are not read", "put code-lanes-tsread next to code-lanesd");
    }
    let found = |yes: bool| if yes { "found" } else { "not found" };
    let code_lanesd = std::fs::canonicalize(env.bin.join("code-lanesd")).unwrap_or_else(|_| env.bin.join("code-lanesd"));
    let has_readers = |d: &Path| ["ts/syntax.js", "py/pysites.py", "rust/rasites.py", "php/phpsites.php"].iter().any(|f| d.join(f).is_file());
    let folder = env.var("CODE_LANES_READERS").map(PathBuf::from).or_else(|| code_lanesd.ancestors().skip(1).map(|a| a.join("readers")).find(|d| has_readers(d)));
    let golite = found(reader("code-lanes-golite", "CODE_LANES_GOLITE"));
    let rsyn = found(reader("code-lanes-rsyn", "CODE_LANES_RSYN"));
    let folder = folder.map_or_else(|| "not found".to_string(), |p| p.display().to_string());
    c.add(Status::Ok, format!("optional exact readers: code-lanes-golite {golite}, code-lanes-rsyn {rsyn}, readers folder {folder}"), "");
    c
}

/// 정확한 읽개가 쓰는 언어 엔진 하나: (이름, 환경 값, 가장 낮은 판, 못 쓸 때 고치는 법)
const ENGINES: [(&str, &str, (u32, u32), &str); 5] = [
    ("node", "CODE_LANES_NODE", (18, 0), "install Node.js 18 or newer (TypeScript and JavaScript)"),
    ("python3", "CODE_LANES_PYTHON", (3, 8), "install Python 3.8 or newer (Python and Rust)"),
    ("ty", "CODE_LANES_TY", (0, 0), "install ty again: `uv tool install ty` or `pipx install ty` (Python)"),
    ("rust-analyzer", "CODE_LANES_RUST_ANALYZER", (0, 0), "`rustup component add rust-analyzer rust-src` (Rust)"),
    ("php", "CODE_LANES_PHP", (8, 1), "install PHP 8.1 or newer (PHP)"),
];

/// 글에 처음 나오는 `숫자.숫자`
fn version_in(text: &str) -> Option<(u32, u32, &str)> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.')).find_map(|w| {
        let mut parts = w.split('.').map(|n| n.parse().ok());
        Some((parts.next()??, parts.next()??, w))
    })
}

/// 언어 엔진 — 없어도 되지만(그 언어의 선이 줄 뿐), 있는데 안 도는 것과 낡은 것은 알린다.
/// 이름만 보고 "있음" 이라 하지 않는다: rustup 은 부품을 안 깔아도 rust-analyzer 라는 껍데기를 늘 둔다.
fn engines(env: &Env) -> Check {
    let mut c = Check::new("engines");
    // 서버(code-lanesd 의 gate::with_tool_dirs)가 PATH 뒤에 더해 보는 자리까지
    let mut env = env.clone();
    env.path.extend([".local/bin", ".cargo/bin"].map(|d| env.home.join(d)));
    let env = &env;
    let (mut absent, mut fixes) = (Vec::new(), Vec::new());
    for (name, var, least, fix) in ENGINES {
        let given = env.var(var).map(PathBuf::from).or_else(|| Some(env.bin.join(name)));
        let Some(program) = given.filter(|p| agents::executable(p)).or_else(|| agents::on_path(env, name)) else {
            absent.push(name);
            continue;
        };
        match said(env, &program, name) {
            Ok(text) => match version_in(&text) {
                Some((a, b, _)) if (a, b) < least => {
                    fixes.push(fix);
                    c.add(Status::Warn, format!("{name} {a}.{b} is too old (needs {}.{})", least.0, least.1), "");
                }
                Some((.., v)) => c.add(Status::Ok, format!("{name} {v}"), ""),
                None => c.add(Status::Ok, format!("{name} found"), ""),
            },
            Err(why) => {
                fixes.push(fix);
                c.add(Status::Warn, format!("{name} does not run ({why})"), "");
            }
        }
    }
    if !absent.is_empty() {
        c.add(Status::Ok, format!("not found (optional): {}", absent.join(", ")), "");
    }
    if !fixes.is_empty() {
        c.fix = Some(fixes.join("; "));
    }
    c
}

/// `<프로그램> --version` 이 말한 것. 저장소의 도구 모음 설정이 걸리지 않게 `/` 에서 묻고, rustup 이 내려받지 못하게 한다
fn said(env: &Env, program: &Path, name: &str) -> Result<String, String> {
    let mut command = Command::new(program);
    command.arg("--version").current_dir("/").env_clear().envs(&env.vars);
    command.env("HOME", &env.home).env("PATH", std::env::join_paths(&env.path).unwrap_or_default());
    command.env("RUSTUP_AUTO_INSTALL", "0").env("RUSTUP_DIST_SERVER", "http://127.0.0.1:9");
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let status = wait(&mut child, ENGINE_LIMIT)?.ok_or_else(|| format!("no answer within {}s", ENGINE_LIMIT.as_secs()))?;
    // 판 글은 관의 크기(64KiB)보다 훨씬 짧아 끝난 뒤에 읽어도 막히지 않는다. 손자가 관을 쥐고 있을 수 있어 줄 하나까지만 읽는다
    let first = |from: Option<&mut dyn Read>| {
        let mut line = String::new();
        from.map(|r| BufReader::new(r.take(4096)).read_line(&mut line));
        line.trim().to_string()
    };
    if status.success() {
        return Ok(first(child.stdout.as_mut().map(|r| r as &mut dyn Read)));
    }
    let why = first(child.stderr.as_mut().map(|r| r as &mut dyn Read));
    Err(if name == "rust-analyzer" && why.contains("rust-analyzer") && program.with_file_name("rustup").is_file() { "rustup has no such component installed".to_string() } else { why.chars().take(160).collect() })
}

/// 끝나기를 기다린다 — 시간이 지나면 죽이고 None
fn wait(child: &mut Child, limit: Duration) -> Result<Option<ExitStatus>, String> {
    let begun = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(Some(status));
        }
        if begun.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 떠 있는 지도 서버. 안 떠 있는 것은 탈이 아니다 → (점검, 떠 있으면 그 손잡이)
fn server(env: &Env) -> (Check, Option<Daemon>) {
    let mut c = Check::new("daemon");
    let cache = env.cache.join("code-lanes");
    let daemon = Daemon::new(cache.clone(), env.bin.join("code-lanesd"));
    // 설정 파일과 같이 읽는다 — 보통 파일만, 크기 상한까지
    if let Err(why) = &files::current(&cache.join("daemon.json")) {
        c.add(Status::Warn, why, "remove that file");
    }
    // 남에게 열린 자리의 서버에는 붙지 않으므로 hello 보다 먼저 본다
    let open = crate::exposed(&cache);
    if let Some(owner) = open.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.uid()).find(|uid| *uid != env.euid) {
        // 권한을 닫아도 풀리지 않는다(sudo 로 HOME 을 그대로 둔 채 부른 것)
        c.add(Status::Fail, format!("{} belongs to user {owner}, so the map server there is not used", cache.display()), "run code-lanes as the user who owns that folder, not with sudo");
    } else if !open.is_empty() {
        let all: Vec<String> = open.iter().map(|p| format!("'{}'", p.display())).collect();
        c.add(Status::Fail, format!("open to other users, so the map server there is not used: {}", all.join(", ")), &format!("run `chmod go= {}`, or stop the map server and start it again", all.join(" ")));
    }
    if !open.is_empty() {
        return (c, None);
    }
    let Some(hello) = daemon.hello() else {
        c.add(Status::Ok, "the map server is not running; it starts when an AI tool asks for the map", "");
        return (c, None);
    };
    c.add(Status::Ok, format!("running (pid {})", hello.pid), "");
    let again = "close your AI tools; the next one starts the server again";
    if hello.proto != daemon::PROTO {
        c.add(Status::Warn, format!("it speaks protocol {}, this code-lanes speaks {}", hello.proto, daemon::PROTO), again);
    } else if daemon::build_of(&env.bin.join("code-lanesd")).is_some_and(|mine| mine != hello.build) {
        c.add(Status::Warn, "it is another build than the code-lanesd next to code-lanes (replaced on next use)", again);
    }
    (c, Some(daemon))
}

/// 지금 저장소 — 규칙 파일이 읽히는지, 서버에 어떻게 올라 있는지
fn project(env: &Env, server: Option<&Daemon>) -> Check {
    let mut c = Check::new("project");
    let Some(root) = agents::git_root(&env.cwd) else {
        c.add(Status::Ok, "the current folder is not in a git repository", "");
        return c;
    };
    c.add(Status::Ok, root.display().to_string(), "");
    match files::current(&root.join(".code-lanes/flow.json")).map(|found| found.map(|b| serde_json::from_slice::<Value>(&b))) {
        Ok(None) => {}
        Ok(Some(Ok(_))) => c.add(Status::Ok, ".code-lanes/flow.json read", ""),
        Ok(Some(Err(e))) => c.add(Status::Warn, format!(".code-lanes/flow.json is not valid JSON: {e}"), "fix .code-lanes/flow.json"),
        Err(why) => c.add(Status::Warn, why, ""),
    }
    let Some(server) = server else {
        c.add(Status::Unknown, "build state is unknown while the map server is not running", "");
        return c;
    };
    let Some(list) = server.peek("/api/daemon/projects").filter(|(status, _)| *status == 200).and_then(|(_, body)| serde_json::from_slice::<Value>(&body).ok()) else {
        c.add(Status::Unknown, "the map server did not list its projects", "");
        return c;
    };
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let here = real(&root);
    let mine = list["projects"].as_array().into_iter().flatten().find(|p| p["root"].as_str().is_some_and(|r| real(Path::new(r)) == here));
    let Some(mine) = mine else {
        c.add(Status::Ok, "not registered yet; it is added on first use", "");
        return c;
    };
    let log = env.cache.join("code-lanes/daemon.log");
    match mine["state"].as_str().unwrap_or("unknown") {
        "failed" => c.add(Status::Fail, "the map build failed", &format!("see {}", log.display())),
        state => c.add(Status::Ok, format!("registered, {state}"), ""),
    }
    if let Some(warning) = mine["warning"].as_str() {
        c.add(Status::Warn, warning, "");
    }
    c
}

fn scopes(env: &Env) -> &'static [Scope] {
    if agents::git_root(&env.cwd).is_some() {
        &[Scope::User, Scope::Project]
    } else {
        &[Scope::User]
    }
}

/// 이 도구가 지금 폴더에서 쓸 `code-lanes` 서버
fn mcp(env: &Env, a: Agent) -> Check {
    let mut c = Check::new(format!("mcp.{}", a.name()));
    let again = format!("code-lanes setup --agent {}", a.name());
    match agents::effective_state(env, a) {
        McpState::Ours => {
            let mut in_project = false;
            for &s in scopes(env) {
                let Ok(Some(entry)) = agents::mcp_entry(env, a, s) else { continue };
                if !agents::is_our_server(env, a, s, &entry.command) {
                    continue;
                }
                in_project |= s == Scope::Project;
                if let Some(program) = entry.command.first().map(Path::new).filter(|p| p.is_absolute() && !agents::executable(p)) {
                    c.add(Status::Fail, format!("{} runs {}, which is not there", entry.file.display(), program.display()), &again);
                }
            }
            if a == Agent::Claude && in_project {
                c.add(Status::Unknown, "registered in this project's .mcp.json; Claude Code runs it only after you approve it, which code-lanes cannot see", "");
            } else {
                c.add(Status::Ok, "registered", "");
            }
        }
        McpState::Absent => c.add(Status::Warn, "no code-lanes MCP server is registered", &again),
        McpState::Theirs(who) => c.add(Status::Warn, format!("a server named code-lanes runs `{who}`, not this code-lanes"), &format!("rename or remove that entry, then run {again}")),
        McpState::Unknown(why) => c.add(Status::Unknown, why, ""),
    }
    c
}

/// plugin 파일에 적힌 훅 자리. 우리가 쓴 파일이 아니면 None
fn plugin_hook(text: &str) -> Option<String> {
    let line = text.lines().find_map(|l| l.strip_prefix("const HOOK = "))?;
    serde_json::from_str(line).ok().filter(|_| text.contains("Written by `code-lanes setup`"))
}

/// 설정 JSON 의 우리 훅마다 그 실행 파일
fn our_programs(v: &Value) -> Vec<String> {
    let events = v["hooks"].as_object().into_iter().flatten();
    let groups = events.filter_map(|(_, list)| list.as_array()).flatten();
    let commands = groups.filter_map(|g| g["hooks"].as_array()).flatten().filter_map(|h| h["command"].as_str());
    commands.filter(|c| uninstall::is_ours(c)).filter_map(|c| agents::sh_words(c).into_iter().next()).collect()
}

/// Codex 가 그 파일의 훅을 승인한 적이 있는가 — `[hooks.state."<파일>:…"]` 줄
fn codex_approved(env: &Env, file: &Path) -> bool {
    let Ok(Some(config)) = files::current(&agents::codex_home(env).join("config.toml")) else { return false };
    let config = String::from_utf8_lossy(&config);
    let names = [Some(file.to_path_buf()), std::fs::canonicalize(file).ok()];
    names.iter().flatten().any(|f| {
        let head = format!("[hooks.state.\"{}:", f.display());
        config.lines().any(|l| l.trim_start().starts_with(&head))
    })
}

/// `setup --no-hooks` 로 일부러 안 붙였다고 장부에 적혀 있는가(지금 폴더에서 보이는 범위만)
fn hooks_declined(env: &Env, a: Agent) -> bool {
    let root = agents::git_root(&env.cwd);
    let Ok(m) = files::load(env) else { return false };
    m.declined.iter().any(|d| d.agent == a && scopes(env).contains(&d.scope) && (d.scope == Scope::User || d.root == root))
}

/// 훅(OpenCode 는 plugin) → (점검, 본 우리 것의 수)
fn hooks(env: &Env, a: Agent) -> (Check, usize) {
    let mut c = Check::new(format!("hooks.{}", a.name()));
    let again = format!("code-lanes setup --agent {}", a.name());
    let mut seen = 0;
    for &s in scopes(env) {
        let file = agents::hook_plan(env, a, s, false).0;
        let text = match files::current(&file) {
            Ok(Some(bytes)) => String::from_utf8_lossy(&bytes).into_owned(),
            Ok(None) => continue,
            Err(why) => {
                c.add(Status::Unknown, why, "");
                continue;
            }
        };
        let mut programs = if a == Agent::Opencode {
            let Some(program) = plugin_hook(&text) else {
                c.add(Status::Warn, format!("{} was not written by code-lanes", file.display()), "");
                continue;
            };
            vec![program]
        } else {
            match jsonedit::read_lenient(&text) {
                Ok(v) => our_programs(&v),
                Err(why) => {
                    c.add(Status::Unknown, format!("cannot read {}: {why}", file.display()), "");
                    continue;
                }
            }
        };
        if programs.is_empty() {
            continue;
        }
        seen += programs.len();
        c.add(Status::Ok, format!("{} of ours in {}", programs.len(), file.display()), "");
        programs.sort();
        programs.dedup();
        for program in programs.iter().filter(|p| !agents::executable(Path::new(p))) {
            c.add(Status::Fail, format!("{} points to {program}, which is not there", file.display()), &again);
        }
        if a == Agent::Codex {
            if codex_approved(env, &file) {
                c.add(Status::Ok, "approval records exist (whether they match today's command cannot be checked)", "");
            } else {
                c.add(Status::Warn, "Codex has not approved these hooks yet", "open /hooks in Codex and approve them");
            }
        }
    }
    if seen == 0 && c.text.is_empty() {
        if hooks_declined(env, a) {
            c.add(Status::Ok, "hooks not requested (setup --no-hooks)", "");
        } else {
            c.add(Status::Warn, "no code-lanes hooks", &again);
        }
    }
    if a == Agent::Opencode && seen > 0 && agents::opencode_major(env) == Some(1) {
        c.add(Status::Warn, "OpenCode 1.x with a plugin can start about 70s later when there is no network", "");
    }
    // 엄격 모드는 지도 도구가 보이는 곳에서만 — 없는 도구를 부르라며 막게 된다
    for (root, listed) in setup::strict_roots(env) {
        if !listed.as_array().is_some_and(|l| l.iter().any(|v| v == a.name())) {
            continue;
        }
        let there = Env { cwd: PathBuf::from(&root), ..env.clone() };
        if agents::effective_state(&there, a) != McpState::Ours {
            let why = format!("strict mode is on for {root} but the code-lanes MCP server is not in use there, so searches get blocked up to 3 times a session");
            c.add(Status::Warn, why, &format!("in {root}: code-lanes setup --agent {} --no-strict", a.name()));
        }
    }
    (c, seen)
}

/// 도구 하나. 깔리지도 않았고 넣은 것도 없으면 아무것도 안 낸다
fn agent(env: &Env, a: Agent) -> Vec<Check> {
    let (hooks, seen) = hooks(env, a);
    let configured = scopes(env).iter().any(|&s| !matches!(agents::mcp_entry(env, a, s), Ok(None)));
    if agents::on_path(env, a.name()).is_none() && seen == 0 && !configured {
        return Vec::new();
    }
    vec![mcp(env, a), hooks]
}

/// `assist` 를 가짜 Grep 입력으로 한 번. `CODE_LANES_HOOK_SELFTEST=1` 이면 훅은 상태를 안 쓰고 서버도 안 띄운다.
/// 작업 폴더를 `/` 로 줘서 서버가 어느 프로젝트도 올리지 않게 한다.
fn one_hook(env: &Env, hook: &Path) -> Result<Duration, String> {
    let input = json!({"session_id": "code-lanes-doctor", "cwd": "/", "hook_event_name": "PreToolUse", "tool_name": "Grep", "tool_input": {"pattern": "main"}});
    let mut command = Command::new(hook);
    command.args(["assist", "--agent", "claude", "--managed"]).current_dir("/").env_clear().envs(&env.vars);
    command.env("HOME", &env.home).env("PATH", std::env::join_paths(&env.path).unwrap_or_default());
    command.env("XDG_CACHE_HOME", &env.cache).env("XDG_CONFIG_HOME", &env.config).env("CODE_LANES_HOOK_SELFTEST", "1");
    command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let begun = Instant::now();
    let mut child = command.spawn().map_err(|e| format!("code-lanes-hook did not start: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.to_string().as_bytes());
    }
    let status = wait(&mut child, HOOK_LIMIT)?.ok_or_else(|| format!("code-lanes-hook did not end within {}s", HOOK_LIMIT.as_secs()))?;
    let took = begun.elapsed();
    // `assist` 는 표준 오류에 아무것도 안 쓴다 — 쓰는 법이 나오면 assist 를 모르는 판이다
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(mut said) = child.stderr.take() {
        std::thread::spawn(move || {
            let mut first = [0u8; 1];
            let _ = tx.send(said.read(&mut first).unwrap_or(0));
        });
    }
    if !status.success() || rx.recv_timeout(Duration::from_millis(200)).is_ok_and(|n| n > 0) {
        return Err("this code-lanes-hook did not run `assist`".to_string());
    }
    Ok(took)
}

fn hook_time(env: &Env) -> Check {
    let mut c = Check::new("hook_time");
    let hook = env.bin.join("code-lanes-hook");
    let mut took = Vec::new();
    for _ in 0..HOOK_RUNS {
        match one_hook(env, &hook) {
            Ok(one) => took.push(one),
            Err(why) => {
                c.add(Status::Unknown, why, "");
                return c;
            }
        }
    }
    took.sort();
    let median = took[took.len() / 2];
    let text = format!("`code-lanes-hook assist` takes {} ms (median of {HOOK_RUNS})", median.as_millis());
    if median <= HOOK_BUDGET {
        c.add(Status::Ok, text, "");
    } else {
        c.add(Status::Warn, format!("{text}; over {} ms hints get lost", HOOK_BUDGET.as_millis()), "");
    }
    c
}

pub fn checks(env: &Env) -> Vec<Check> {
    let (daemon, running) = server(env);
    let mut all = vec![binaries(env), engines(env), daemon, project(env, running.as_ref())];
    all.extend(Agent::ALL.into_iter().flat_map(|a| agent(env, a)));
    all.push(hook_time(env));
    all
}

/// 종료값 0 = fail 없음 · 1 = fail 있음
pub fn run(env: &Env, as_json: bool, out: &mut dyn Write) -> u8 {
    let checks = checks(env);
    let ok = checks.iter().all(|c| c.status != Status::Fail);
    if as_json {
        let list: Vec<Value> = checks.iter().map(|c| json!({"id": c.id, "status": c.status.name(), "text": c.text, "fix": c.fix})).collect();
        let _ = writeln!(out, "{}", json!({"ok": ok, "checks": list}));
    } else {
        for c in &checks {
            let _ = writeln!(out, "{:<8}{:<16}{}", c.status.name(), c.id, c.text);
            if let Some(fix) = &c.fix {
                let _ = writeln!(out, "        fix: {fix}");
            }
        }
    }
    u8::from(!ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::testing::Sandbox;
    use crate::daemon::tests::{serve, Fake};
    use std::collections::BTreeMap;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::path::PathBuf;

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("폴더")).expect("폴더");
        std::fs::write(path, text).expect("쓰기");
    }

    fn mode(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("권한");
    }

    /// 경로 → (권한, 내용이나 링크 자리). 소켓은 내용이 없다.
    fn photo(dir: &Path, out: &mut BTreeMap<PathBuf, (u32, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).expect("폴더").flatten() {
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path).expect("정보");
            let body = if meta.is_symlink() {
                std::fs::read_link(&path).expect("링크").into_os_string().into_encoded_bytes()
            } else if meta.is_file() {
                std::fs::read(&path).expect("읽기")
            } else {
                Vec::new()
            };
            out.insert(path.clone(), (meta.permissions().mode(), body));
            if meta.is_dir() {
                photo(&path, out);
            }
        }
    }

    /// 우리가 넣은 꼴의 Claude 설정 · bin 의 code-lanes · code-lanesd (훅은 부른 쪽이 정한다)
    fn installed(sb: &Sandbox) {
        for name in ["code-lanes", "code-lanesd"] {
            symlink("/bin/true", sb.env.bin.join(name)).expect("링크");
        }
        let (file, groups) = agents::hook_plan(&sb.env, Agent::Claude, Scope::User, false);
        let hooks: Vec<String> = groups.iter().filter(|(event, _)| *event == "PreToolUse").map(|(_, group)| group.clone()).collect();
        put(&file, &format!("{{\"hooks\":{{\"PreToolUse\":[{}]}}}}", hooks.join(",")));
        let m = sb.env.bin.join("code-lanes").to_string_lossy().into_owned();
        put(&agents::claude_files(&sb.env).global, &format!("{{\"mcpServers\":{{\"code-lanes\":{{\"command\":\"{m}\",\"args\":[\"mcp\"]}}}}}}"));
    }

    fn of<'a>(checks: &'a [Check], id: &str) -> &'a Check {
        checks.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{id} 가 없다: {:?}", checks.iter().map(|c| &c.id).collect::<Vec<_>>()))
    }

    fn json_of(env: &Env) -> (u8, serde_json::Value) {
        let mut out = Vec::new();
        let code = run(env, true, &mut out);
        (code, serde_json::from_slice(&out).expect("JSON"))
    }

    #[test]
    fn doctor_writes_nothing() {
        let sb = Sandbox::new("doctor");
        installed(&sb);
        symlink("/bin/true", sb.env.bin.join("code-lanes-hook")).expect("링크");
        let log = sb.dir.join("tools.log");
        for name in ["claude", "codex", "gemini", "opencode"] {
            put(&sb.dir.join("tools").join(name), &format!("#!/bin/sh\necho {name} \"$@\" >> '{}'\n", log.display()));
            mode(&sb.dir.join("tools").join(name), 0o755);
        }
        put(&sb.env.cwd.join(".git/HEAD"), "ref\n");
        put(&sb.env.cwd.join(".code-lanes/flow.json"), "{}");
        put(&sb.env.store().join("strict.json"), &format!("{{\"{}\":[\"codex\"]}}", sb.env.cwd.display()));
        let cache = sb.env.cache.join("code-lanes");
        std::fs::create_dir_all(&cache).expect("캐시");
        let build = daemon::build_of(&sb.env.bin.join("code-lanesd")).expect("판");
        let mut fake = Fake::default();
        (fake.pid, fake.proto, fake.build) = (1, daemon::PROTO, build);
        let server = serve(&cache, fake);
        mode(&cache, 0o700);
        mode(&cache.join("s"), 0o600);

        let mut before = BTreeMap::new();
        photo(&sb.dir, &mut before);
        let (code, got) = json_of(&sb.env);
        let mut after = BTreeMap::new();
        photo(&sb.dir, &mut after);
        assert_eq!(before, after);
        assert!(!log.exists(), "AI 도구를 부르지 않는다");
        let said = server.lock().expect("잠금");
        assert_eq!((said.asked.as_slice(), said.shutdowns, said.leases), (&["/api/daemon/projects".to_string()][..], 0, 0), "읽는 물음만 — 끄지도 빌리지도 않는다");
        drop(said);

        assert_eq!((code, &got["ok"]), (0, &serde_json::json!(true)), "{got:#}");
        let all = checks(&sb.env);
        for id in ["bin", "engines", "daemon", "project", "mcp.claude", "hooks.claude", "mcp.codex", "hooks.codex", "mcp.gemini", "hooks.gemini", "mcp.opencode", "hooks.opencode", "hook_time"] {
            of(&all, id);
        }
        assert_eq!(of(&all, "mcp.claude").status, Status::Ok);
        assert_eq!(of(&all, "hooks.claude").status, Status::Ok);
        assert_eq!(of(&all, "hook_time").status, Status::Ok);
        let codex = of(&all, "hooks.codex");
        assert!(codex.status == Status::Warn && codex.text.contains("strict mode"), "{}", codex.text);

        // 남에게 열린 캐시 폴더 · 소켓은 실패
        mode(&cache, 0o755);
        assert_eq!(of(&checks(&sb.env), "daemon").status, Status::Fail);
        mode(&cache, 0o700);
        assert_eq!(of(&checks(&sb.env), "daemon").status, Status::Ok);
        mode(&cache.join("s"), 0o666);
        assert_eq!(of(&checks(&sb.env), "daemon").status, Status::Fail);
        assert_eq!(json_of(&sb.env).0, 1);
    }

    /// 이름만 있고 안 도는 엔진(rustup 껍데기)과 낡은 엔진은 고치는 법과 함께 알리고, 없는 것은 탈이 아니다
    #[test]
    fn doctor_runs_the_engines_it_finds() {
        let sb = Sandbox::new("doctor-engines");
        installed(&sb);
        symlink("/bin/true", sb.env.bin.join("code-lanes-hook")).expect("링크");
        let tools = sb.dir.join("tools");
        let mut env = sb.env.clone();
        env.path = vec![tools.clone(), PathBuf::from("/nowhere")];
        let tool = |name: &str, body: &str| {
            put(&tools.join(name), &format!("#!/bin/sh\n{body}\n"));
            mode(&tools.join(name), 0o755);
        };
        let got = |env: &Env| engines(env);
        let c = got(&env);
        assert_eq!((c.status, c.text.as_str(), c.fix.as_deref()), (Status::Ok, "not found (optional): node, python3, ty, rust-analyzer, php", None));

        tool("node", "echo v20.11.1");
        tool("python3", "echo Python 3.10.12");
        tool("php", "echo 'PHP 8.1.2-1ubuntu2 (cli) (built: x)'; echo more");
        let c = got(&env);
        assert_eq!((c.status, c.text.as_str()), (Status::Ok, "node 20.11.1; python3 3.10.12; php 8.1.2; not found (optional): ty, rust-analyzer"));

        // PATH 에 없어도 `uv tool install` · `pipx` 가 두는 자리는 본다
        let user = env.home.join(".local/bin");
        put(&user.join("ty"), "#!/bin/sh\necho ty 1.3.0\n");
        mode(&user.join("ty"), 0o755);
        assert_eq!(got(&env).text, "node 20.11.1; python3 3.10.12; ty 1.3.0; php 8.1.2; not found (optional): rust-analyzer");

        tool("node", "echo v12.22.9");
        tool("rustup", "exit 0");
        tool("rust-analyzer", "echo \"error: 'rust-analyzer' is not installed for the toolchain 'stable'\" >&2; exit 1");
        let c = got(&env);
        assert_eq!(c.status, Status::Warn);
        assert!(c.text.contains("node 12.22 is too old (needs 18.0)") && c.text.contains("rust-analyzer does not run (rustup has no such component installed)"), "{}", c.text);
        let fix = c.fix.expect("고치는 법");
        assert!(fix.contains("Node.js 18") && fix.contains("rustup component add rust-analyzer rust-src"), "{fix}");
    }

    #[test]
    fn doctor_reports_missing_hook_binary() {
        let sb = Sandbox::new("doctor-hook");
        installed(&sb);
        let (code, got) = json_of(&sb.env);
        assert_eq!((code, &got["ok"]), (1, &serde_json::json!(false)));
        let all = checks(&sb.env);
        assert_eq!(of(&all, "bin").status, Status::Fail);
        assert_eq!(of(&all, "hooks.claude").status, Status::Fail);
        assert!(of(&all, "hooks.claude").fix.is_some());
        assert_eq!(of(&all, "daemon").status, Status::Ok, "안 떠 있는 것은 탈이 아니다");
        assert!(all.iter().all(|c| !c.id.ends_with(".gemini")), "없는 도구는 건너뛴다");

        // 훅은 있는데 assist 를 모르면 시간은 '모름'
        symlink("/bin/false", sb.env.bin.join("code-lanes-hook")).expect("링크");
        let all = checks(&sb.env);
        assert_eq!(of(&all, "hooks.claude").status, Status::Ok);
        assert_eq!(of(&all, "hook_time").status, Status::Unknown);
        assert_eq!(json_of(&sb.env).0, 0);
    }
}
