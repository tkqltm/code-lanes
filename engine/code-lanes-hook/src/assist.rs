//! 끼워 주는 훅 — 찾거나 읽으려는 자리에 지도가 아는 것을 덧붙인다(code-lanes-hook assist --agent X).
//! 늘 종료 0. 어떤 오류든 아무것도 안 내고, 150ms 가 지나면 스스로 끝난다 — AI 도구를 세우지 않는다.

use crate::shell::{asks_from_shell, folder, parent, place};
use crate::trace::normpath;
use serde_json::{json, Value};
use std::io::{Read, Seek, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Grep,
    Glob,
    Read,
}

/// 지도에 물을 것 하나
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Ask {
    pub kind: Kind,
    pub q: String,
    /// 찾는 자리, 절대 폴더
    pub at: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Agent {
    Claude,
    Codex,
    Gemini,
    Opencode,
}

/// 훅 입력 하나를 풀어 놓은 것
#[derive(Debug)]
pub(crate) struct Call {
    /// 대화(하위 에이전트는 따로)
    pub who: String,
    /// 도구를 부르기 전 — 막을 수 있다
    pub before: bool,
    /// 지금 글을 덧붙일 수 있다(Claude · Codex 는 도구 앞, Gemini · OpenCode 는 뒤)
    pub hint: bool,
    pub asks: Vec<Ask>,
    /// 폴더를 훑는 찾기의 자리 모두(여러 자리면 파일도 섞인다) — 엄격 모드가 막을지 본다
    pub swept: Vec<Ask>,
    /// code-lanes 도구를 부른 것
    pub map_tool: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Out {
    Nothing,
    Hint(String),
    Deny,
}

const DENY: &str = "code-lanes: ask the map first - call the code-lanes find, refs or search tool, then retry. This block lifts after one code-lanes call.";
/// 대화 이름(상태 파일 이름이 된다)의 윗선
const WHO_MAX: usize = 100;

/// 도구가 준 경로를 `base` 에 붙인다. 별표 · `[` 도 이름의 글자다
fn full(base: &str, path: &str) -> String {
    normpath(&if path.starts_with('/') { path.to_string() } else { format!("{base}/{path}") })
}

/// 첫 번째로 비어 있지 않은 글 칸
fn field<'a>(input: &'a Value, names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|name| input[*name].as_str().filter(|v| !v.is_empty()))
}

/// 도구 하나의 입력 → 찾거나 읽는 것과, 폴더를 훑는 자리들
fn asked(tool: &str, input: &Value, cwd: &str) -> (Vec<Ask>, Vec<Ask>) {
    let nothing = || (Vec::new(), Vec::new());
    let one = |ask: Ask, wide: bool| (vec![ask.clone()], if wide { vec![ask] } else { Vec::new() });
    let dir = field(input, &["path", "dir_path"]).map_or_else(|| cwd.to_string(), |p| full(cwd, p));
    match tool {
        "Grep" | "grep_search" | "grep" => {
            let Some(q) = field(input, &["pattern"]) else { return nothing() };
            let wide = !Path::new(&dir).is_file();
            one(Ask { kind: Kind::Grep, q: q.into(), at: folder(dir) }, wide)
        }
        "Glob" | "glob" => {
            let Some(q) = field(input, &["pattern"]) else { return nothing() };
            let Some(at) = place(Some(&dir), q).map(folder) else { return nothing() };
            one(Ask { kind: Kind::Glob, q: q.into(), at }, q.contains("**"))
        }
        "Read" | "read_file" | "read" => {
            let Some(path) = field(input, &["file_path", "filePath", "path"]) else { return nothing() };
            let file = full(cwd, path);
            let at = parent(&file);
            one(Ask { kind: Kind::Read, q: file, at }, false)
        }
        "Bash" | "run_shell_command" | "bash" | "shell" => {
            let base = field(input, &["dir_path", "workdir"]).map_or_else(|| cwd.to_string(), |d| full(cwd, d));
            field(input, &["command"]).map_or_else(nothing, |c| asks_from_shell(c, &base))
        }
        _ => nothing(),
    }
}

/// 훅 입력(JSON) → Call. 대화나 작업 폴더를 모르면 None
pub(crate) fn parse(agent: Agent, input: &Value) -> Option<Call> {
    let who = field(input, &["agent_id", "session_id"])?;
    let who: String = who.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).take(WHO_MAX).collect();
    let cwd = field(input, &["cwd"]).filter(|c| c.starts_with('/'))?;
    if who.is_empty() {
        return None;
    }
    let event = input["hook_event_name"].as_str().unwrap_or("");
    let (before, hint) = match agent {
        Agent::Claude | Agent::Codex => (event != "PostToolUse", event != "PostToolUse"),
        Agent::Gemini => (event == "BeforeTool", event == "AfterTool"),
        Agent::Opencode => (event == "PreToolUse", event == "PostToolUse"),
    };
    let tool = input["tool_name"].as_str().unwrap_or("");
    let prefix = match agent {
        Agent::Claude | Agent::Codex => "mcp__code_lanes__",
        Agent::Gemini => "mcp_code_lanes_",
        Agent::Opencode => "code_lanes_",
    };
    let map_tool = tool.replace('-', "_").starts_with(prefix); // Codex writes our name with '_', the others with '-'
    let (asks, swept) = if map_tool { (Vec::new(), Vec::new()) } else { asked(tool, &input["tool_input"], cwd) };
    Some(Call { who, before, hint, asks, swept, map_tool })
}

/// 도구마다의 출력 한 줄. 낼 것이 없으면 None
pub(crate) fn render(agent: Agent, before: bool, out: &Out) -> Option<String> {
    let said = match (out, agent) {
        (Out::Hint(text), Agent::Claude | Agent::Codex) if before => json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "additionalContext": text}}),
        (Out::Hint(text), Agent::Gemini) if !before => json!({"hookSpecificOutput": {"additionalContext": text}}),
        (Out::Hint(text), Agent::Opencode) if !before => json!({ "hint": text }),
        (Out::Deny, Agent::Claude | Agent::Codex) if before => json!({"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny", "permissionDecisionReason": DENY}}),
        (Out::Deny, Agent::Gemini) if before => json!({"decision": "deny", "reason": DENY}),
        (Out::Deny, Agent::Opencode) if before => json!({ "deny": DENY }),
        _ => return None,
    };
    Some(said.to_string())
}

/// 서버 답
pub(crate) struct Got {
    pub text: String,
    pub ready: bool,
}

/// 훅이 쓰는 자리. 시험은 이것만 바꿔 끼운다
struct Env<'a> {
    /// `<캐시>/code-lanes`
    cache: PathBuf,
    /// `<설정>/code-lanes`
    config: PathBuf,
    /// doctor 의 시간 재기 — 상태를 안 쓰고 안 띄운다
    selftest: bool,
    /// 서버를 기다리는 윗선 — (붙기, 답). 시험은 바쁜 기계에서도 답을 받게 넉넉히 준다
    wait: (Duration, Duration),
    spawn: &'a mut dyn FnMut(),
}

const CONNECT: Duration = Duration::from_millis(20);
const READ: Duration = Duration::from_millis(120);
/// 이 시간이 지나면 하던 일을 두고 끝낸다
const SELF: Duration = Duration::from_millis(150);
const HOUR: u64 = 3600;
/// 같은 물음은 이 사이에 한 번
const DEDUPE: u64 = 600;
/// 대화마다 한 시간에 덧붙이는 글의 윗선
const HOURLY: usize = 30;
/// 한 번 불린 동안 서버에 묻는 윗선
const TRIES: usize = 3;
/// 이만큼 안 고친 상태 파일은 치운다
const STALE: u64 = 7 * 24 * HOUR;
/// 서버를 다시 띄워 보는 사이
const SPAWN_GAP: u64 = 60;
/// 한 대화를 막는 윗선 — 지도 도구가 안 보이는 대화가 영영 막히지 않게
const DENIES: u32 = 3;
const INPUT_MAX: u64 = 4 << 20;
const REPLY_MAX: usize = 64 << 10;

/// 대화 하나의 상태
#[derive(Default, PartialEq, Clone)]
pub(crate) struct State {
    /// code-lanes 도구를 썼다
    armed: bool,
    denies: u32,
    /// 덧붙인 글 (때, 물음)
    hints: Vec<(u64, String)>,
}

impl State {
    fn read(text: &str) -> State {
        let v: Value = serde_json::from_str(text).unwrap_or_default();
        let hints = v["hints"].as_array().into_iter().flatten().filter_map(|h| Some((h[0].as_u64()?, h[1].as_str()?.to_string()))).collect();
        State { armed: v["armed"] == true, denies: v["denies"].as_u64().unwrap_or(0) as u32, hints }
    }

    fn write(&self) -> String {
        json!({"armed": self.armed, "denies": self.denies, "hints": self.hints}).to_string()
    }
}

/// 덧붙일 글을 고른다. `ask` 가 None 이면 서버가 답하지 않는 것이라 더 묻지 않는다.
/// 실제로 덧붙이는 글만 센다 — 빈 답은 10분 자리를 먹지 않는다
pub(crate) fn decide(call: &Call, state: &mut State, strict_roots: &[String], now: u64, ask: &mut dyn FnMut(&Ask) -> Option<Got>) -> Out {
    state.hints.retain(|(at, _)| now.saturating_sub(*at) < HOUR);
    if call.map_tool {
        state.armed = true;
        return Out::Nothing;
    }
    // 막기는 중복 · 30번 윗선보다 먼저 본다 — 막힌 명령을 그대로 다시 쳐도 막힌다. 훑는 자리 가운데 하나라도 안이면 본다
    if call.before && !state.armed && state.denies < DENIES {
        if let Some(a) = swept_inside(&call.swept, strict_roots) {
            // 답이 없으면 덧붙일 글을 또 묻지 않는다
            let Some(got) = ask(a) else { return Out::Nothing };
            if got.ready {
                state.denies += 1;
                return Out::Deny;
            }
        }
    }
    if !call.hint || state.hints.len() >= HOURLY {
        return Out::Nothing;
    }
    let mut tries = 0;
    for a in call.asks.iter().filter(|a| !a.q.is_empty()) {
        let key = format!("{:?}\t{}\t{}", a.kind, a.at, a.q);
        if state.hints.iter().any(|(at, k)| *k == key && now.saturating_sub(*at) < DEDUPE) {
            continue;
        }
        tries += 1;
        let Some(got) = ask(a) else { break };
        if !got.text.is_empty() {
            state.hints.push((now, key));
            return Out::Hint(got.text);
        }
        if tries == TRIES {
            break;
        }
    }
    Out::Nothing
}

/// `<설정>/strict.json` = {"<저장소 뿌리>": ["claude", …]} 에서 이 도구가 엄격인 뿌리
fn strict_roots(config: &Path, agent: Agent) -> Vec<String> {
    let listed = std::fs::read(config.join("strict.json")).ok().and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
    let name = match agent {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
        Agent::Gemini => "gemini",
        Agent::Opencode => "opencode",
    };
    let has = |agents: &Value| agents.as_array().is_some_and(|a| a.iter().any(|v| v == name));
    let roots = listed.as_ref().and_then(Value::as_object).into_iter().flatten();
    roots.filter(|(root, agents)| root.starts_with('/') && has(agents)).map(|(root, _)| root.clone()).collect()
}

#[cfg(test)]
thread_local! {
    /// 시험이 링크를 풀어 본 횟수를 센다
    static RESOLVED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// 링크를 따라간 자리. 아직 없는 것은 적힌 대로
fn real(path: &str) -> PathBuf {
    #[cfg(test)]
    RESOLVED.set(RESOLVED.get() + 1);
    std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path))
}

/// 훑는 자리 가운데 뿌리 안인 것 — 링크를 따라간 자리로 보고, 파일 하나를 집은 것은 뺀다.
/// 이름부터 안인 것을 먼저 본다: 밖의 자리 수천 개를 앞세운 명령에서 하나씩 풀다 훅의 시간이 다 가지 않게
fn swept_inside<'a>(swept: &'a [Ask], roots: &[String]) -> Option<&'a Ask> {
    if swept.is_empty() || roots.is_empty() {
        return None;
    }
    let homes: Vec<PathBuf> = roots.iter().map(|r| real(r)).collect();
    let named = |a: &&Ask| roots.iter().map(Path::new).chain(homes.iter().map(PathBuf::as_path)).any(|r| Path::new(&a.at).starts_with(r));
    let inside = |a: &&Ask| {
        let at = real(&a.at);
        homes.iter().any(|r| at.starts_with(r)) && !at.is_file()
    };
    swept.iter().filter(named).find(inside).or_else(|| swept.iter().filter(|a| !named(a)).find(inside))
}

enum Reply {
    Got(Got),
    /// 서버가 없다 — 띄워 본다
    Down,
    /// 있는데 제때 답하지 않는다
    Quiet,
}

fn encode(value: &str) -> String {
    value.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// 이 프로세스의 유효 사용자 — `/proc/self` 의 주인은 읽기 권한이 없는 실행 파일이면 root 라 상태 글에서 읽는다
fn euid() -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|l| l.strip_prefix("Uid:"))?.split_whitespace().nth(1)?.parse().ok()
}

/// 나만 쓰는 자리인가 — 주인이 나고 남에게는 아무 권한도 없다. 서버는 늘 이렇게 만든다(`code-lanes` 의 private 과 같다)
fn private(path: &Path, euid: u32) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.uid() == euid && m.mode() & 0o077 == 0)
}

/// `/api/hook` 한 번. 소켓 자리는 `<캐시>/daemon.json`. 남이 손댈 수 있는 자리면 서버가 없는 것으로 친다
/// — 거짓 답이 AI 에게 가거나 찾는 말이 남에게 보인다
fn fetch(cache: &Path, a: &Ask, (connect, read): (Duration, Duration)) -> Reply {
    let info = std::fs::read(cache.join("daemon.json")).ok().and_then(|raw| serde_json::from_slice::<Value>(&raw).ok());
    let Some(socket) = info.as_ref().and_then(|v| v["socket"].as_str()).map(PathBuf::from) else { return Reply::Down };
    let ours = euid().is_some_and(|me| [Some(cache), socket.parent(), Some(&socket)].into_iter().all(|p| p.is_some_and(|p| private(p, me))));
    if !ours {
        return Reply::Down;
    }
    // 받는 줄이 꽉 찬 소켓은 붙기부터 막힌다
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(UnixStream::connect(socket)));
    let mut conn = match rx.recv_timeout(connect) {
        Ok(Ok(conn)) => conn,
        Ok(Err(_)) => return Reply::Down,
        Err(_) => return Reply::Quiet,
    };
    let kind = match a.kind {
        Kind::Grep => "grep",
        Kind::Glob => "glob",
        Kind::Read => "read",
    };
    let head = format!("GET /api/hook?cwd={}&kind={kind}&q={} HTTP/1.0\r\nConnection: close\r\n\r\n", encode(&a.at), encode(&a.q));
    let end = Instant::now() + read;
    if conn.set_write_timeout(Some(read)).and_then(|()| conn.write_all(head.as_bytes())).is_err() {
        return Reply::Quiet;
    }
    let (mut raw, mut buf) = (Vec::new(), [0; 4096]);
    loop {
        let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { return Reply::Quiet };
        match conn.set_read_timeout(Some(left)).and_then(|()| conn.read(&mut buf)) {
            Ok(0) => break,
            Ok(n) if raw.len() + n <= REPLY_MAX => raw.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            _ => return Reply::Quiet,
        }
    }
    let got = std::str::from_utf8(&raw).ok().and_then(|r| r.split_once("\r\n\r\n")).filter(|(head, _)| head.split(' ').nth(1) == Some("200")).and_then(|(_, body)| serde_json::from_str::<Value>(body).ok());
    got.map_or(Reply::Quiet, |v| Reply::Got(Got { text: v["text"].as_str().unwrap_or("").to_string(), ready: v["ready"] == true }))
}

/// 상태 폴더(나만) — `<캐시>/hook`
fn state_dir(cache: &Path) -> Option<PathBuf> {
    let dir = cache.join("hook");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).ok()?;
    Some(dir)
}

/// 대화의 상태 파일을 잠가 연다(같은 대화의 훅이 함께 돈다). 새 대화면 오래된 것을 치운다
fn open_state(cache: &Path, who: &str, now: u64) -> Option<(std::fs::File, State)> {
    let dir = state_dir(cache)?;
    let path = dir.join(who);
    // 열기 전에 치운다 — 지금 쓰는 파일은 지우지 않게
    if !path.exists() {
        let age = |e: &std::fs::DirEntry| Some(now.saturating_sub(e.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs()));
        std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| age(e).is_some_and(|a| a > STALE)).for_each(|e| {
            let _ = std::fs::remove_file(e.path());
        });
    }
    let mut file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(&path).ok()?;
    file.lock().ok()?;
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some((file, State::read(&text)))
}

fn save(file: &mut std::fs::File, state: &State) -> std::io::Result<()> {
    file.set_len(0)?;
    file.rewind()?;
    file.write_all(state.write().as_bytes())
}

/// 지금 서버를 띄워 볼 차례인가 — 60초에 한 번. 적어 둘 수 없으면 띄우지 않는다
fn may_spawn(cache: &Path, now: u64) -> bool {
    let Some(stamp) = state_dir(cache).map(|d| d.join(".spawned")) else { return false };
    let last = std::fs::read_to_string(&stamp).ok().and_then(|t| t.trim().parse::<u64>().ok());
    !last.is_some_and(|t| now.abs_diff(t) < SPAWN_GAP) && std::fs::write(&stamp, now.to_string()).is_ok()
}

fn run(agent: Agent, input: &[u8], env: &mut Env, now: u64) -> Option<String> {
    let call = parse(agent, &serde_json::from_slice(input).ok()?)?;
    if call.asks.is_empty() && call.swept.is_empty() && !call.map_tool {
        return None;
    }
    let mut kept = if env.selftest { None } else { open_state(&env.cache, &call.who, now) };
    let mut state = kept.as_ref().map(|k| k.1.clone()).unwrap_or_default();
    // 상태를 못 남기면 막은 횟수를 못 세므로 막지 않는다
    let roots = if kept.is_some() { strict_roots(&env.config, agent) } else { Vec::new() };
    let mut down = false;
    let mut out = decide(&call, &mut state, &roots, now, &mut |a| match fetch(&env.cache, a, env.wait) {
        Reply::Got(got) => Some(got),
        Reply::Down => {
            down = true;
            None
        }
        Reply::Quiet => None,
    });
    if let Some((file, before)) = &mut kept {
        if state != *before && save(file, &state).is_err() && out == Out::Deny {
            out = Out::Nothing;
        }
    }
    if down && !env.selftest && may_spawn(&env.cache, now) {
        (env.spawn)();
    }
    render(agent, call.before, &out)
}

/// 옆의 지도 서버를 떼어 띄운다. 입출력은 모두 null — 훅의 표준 출력을 쥐면 AI 도구가 끝을 못 본다.
/// 화면 포트는 `code-lanes mcp` 처럼 CODE_LANES_PORT 를 넘긴다
fn spawn_daemon() {
    let exe = std::env::current_exe().ok().map(|me| me.with_file_name("code-lanesd")).filter(|p| p.is_file());
    let Some(exe) = exe else { return };
    let mut command = Command::new(exe);
    command.arg("daemon");
    if let Some(port) = std::env::var_os("CODE_LANES_PORT") {
        command.arg("--port").arg(port);
    }
    let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn();
}

fn hooked(args: &[String]) {
    let agent = match args.iter().position(|a| a == "--agent").and_then(|at| args.get(at + 1)).map(String::as_str) {
        Some("claude") => Agent::Claude,
        Some("codex") => Agent::Codex,
        Some("gemini") => Agent::Gemini,
        Some("opencode") => Agent::Opencode,
        _ => return,
    };
    let mut input = Vec::new();
    if std::io::stdin().take(INPUT_MAX).read_to_end(&mut input).is_err() {
        return;
    }
    let absolute = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let home = absolute("HOME");
    let ours = |xdg: &str, under: &str| absolute(xdg).or_else(|| home.as_ref().map(|h| h.join(under))).map(|d| d.join("code-lanes"));
    let (Some(cache), Some(config)) = (ours("XDG_CACHE_HOME", ".cache"), ours("XDG_CONFIG_HOME", ".config")) else { return };
    let selftest = std::env::var("CODE_LANES_HOOK_SELFTEST").as_deref() == Ok("1");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut spawn = spawn_daemon;
    if let Some(line) = run(agent, &input, &mut Env { cache, config, selftest, wait: (CONNECT, READ), spawn: &mut spawn }, now) {
        let _ = writeln!(std::io::stdout(), "{line}");
    }
}

/// 늘 0 — 훅의 잘못이 도구를 막지 않는다(Claude · Codex 는 종료 2 를 막기로 본다)
pub(crate) fn main(args: &[String]) -> i32 {
    // 시험에서 부르면 시험 프로세스가 끝난다 — 이 함수는 실행 파일만 부른다
    std::thread::spawn(|| {
        std::thread::sleep(SELF);
        std::process::exit(0);
    });
    std::panic::set_hook(Box::new(|_| {}));
    let _ = std::panic::catch_unwind(|| hooked(args));
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::sync::{Arc, Mutex};

    fn ask(kind: Kind, q: &str, at: &str) -> Ask {
        Ask { kind, q: q.into(), at: at.into() }
    }

    fn call(agent: Agent, event: &str, tool: &str, input: Value) -> Call {
        let data = json!({"session_id": "s-1", "cwd": "/r", "hook_event_name": event, "tool_name": tool, "tool_input": input});
        parse(agent, &data).unwrap_or_else(|| panic!("못 풀었다: {data}"))
    }

    #[test]
    fn each_agent_input_shape_is_parsed() {
        use Agent::*;
        let search = [ask(Kind::Grep, "save", "/r/app")];
        for c in [
            call(Claude, "PreToolUse", "Grep", json!({"pattern": "save", "path": "app/"})),
            call(Codex, "PreToolUse", "Bash", json!({"command": "rg save app/"})),
            call(Gemini, "AfterTool", "grep_search", json!({"pattern": "save", "dir_path": "app"})),
            call(Opencode, "PostToolUse", "grep", json!({"pattern": "save", "path": "/r/app"})),
            call(Gemini, "AfterTool", "run_shell_command", json!({"command": "rg save", "dir_path": "app"})),
            call(Opencode, "PostToolUse", "bash", json!({"command": "rg save", "workdir": "/r/app"})),
            call(Opencode, "PostToolUse", "shell", json!({"command": "rg save app/"})),
            // 설치되는 plugin 은 Claude 이름으로 바꿔 넘긴다(code-lanes/src/opencode_plugin.js)
            call(Opencode, "PostToolUse", "Grep", json!({"pattern": "save", "path": "/r/app"})),
            call(Opencode, "PostToolUse", "Bash", json!({"command": "rg save app/"})),
        ] {
            assert_eq!((&c.asks[..], !c.swept.is_empty(), c.hint), (&search[..], true, true), "{c:?}");
        }
        let file = [ask(Kind::Read, "/r/app/store.py", "/r/app")];
        for c in [
            call(Claude, "PreToolUse", "Read", json!({"file_path": "/r/app/store.py"})),
            call(Codex, "PreToolUse", "Bash", json!({"command": "cat app/store.py"})),
            call(Gemini, "AfterTool", "read_file", json!({"file_path": "app/store.py"})),
            call(Opencode, "PostToolUse", "read", json!({"filePath": "/r/app/store.py"})),
            call(Opencode, "PostToolUse", "read", json!({"path": "app/store.py"})),
            call(Opencode, "PostToolUse", "Read", json!({"file_path": "/r/app/store.py"})),
        ] {
            assert_eq!((&c.asks[..], !c.swept.is_empty()), (&file[..], false), "{c:?}");
        }
        // Glob 은 ** 가 들었을 때만 넓다. 절대 무늬는 그 앞 폴더가 찾는 자리다
        let deep = call(Claude, "PreToolUse", "Glob", json!({"pattern": "**/*.py"}));
        assert_eq!((deep.asks, !deep.swept.is_empty()), (vec![ask(Kind::Glob, "**/*.py", "/r")], true));
        let one = call(Gemini, "AfterTool", "glob", json!({"pattern": "*.py", "dir_path": "app"}));
        assert_eq!((one.asks, !one.swept.is_empty()), (vec![ask(Kind::Glob, "*.py", "/r/app")], false));
        assert_eq!(call(Claude, "PreToolUse", "Glob", json!({"pattern": "/etc/**/*.conf"})).asks[0].at, "/etc");
        // code-lanes 도구
        for (agent, tool) in [(Claude, "mcp__code-lanes__find"), (Codex, "mcp__code_lanes__find"), (Codex, "mcp__code-lanes__find"), (Gemini, "mcp_code-lanes_find"), (Opencode, "code-lanes_find")] {
            assert!(call(agent, "PreToolUse", tool, json!({"name": "save"})).map_tool, "{tool}");
        }
        // 막기와 끼우기의 때
        let phase = |agent, event| {
            let c = call(agent, event, "Grep", json!({"pattern": "x"}));
            (c.before, c.hint)
        };
        assert_eq!(phase(Claude, "PreToolUse"), (true, true));
        assert_eq!(phase(Codex, "PreToolUse"), (true, true));
        assert_eq!(phase(Claude, "PostToolUse"), (false, false));
        assert_eq!(phase(Gemini, "BeforeTool"), (true, false));
        assert_eq!(phase(Gemini, "AfterTool"), (false, true));
        assert_eq!(phase(Opencode, "PreToolUse"), (true, false));
        assert_eq!(phase(Opencode, "PostToolUse"), (false, true));
        // 대화는 하위 에이전트가 있으면 그것. 대화 · 폴더를 모르면 아무것도 아니다
        let sub = parse(Claude, &json!({"session_id": "s", "agent_id": "a/../7", "cwd": "/r", "tool_name": "Grep", "tool_input": {"pattern": "x"}}));
        assert_eq!(sub.map(|c| c.who).as_deref(), Some("a7"));
        assert!(parse(Claude, &json!({"cwd": "/r", "tool_name": "Grep"})).is_none());
        assert!(parse(Claude, &json!({"session_id": "s", "cwd": "rel", "tool_name": "Grep"})).is_none());
        assert!(call(Claude, "PreToolUse", "Write", json!({"file_path": "/r/a"})).asks.is_empty());
    }

    #[test]
    fn each_agent_output_shape_matches() {
        use Agent::*;
        let hint = Out::Hint("code-lanes: \"f\" defined b.py:1".into());
        let said = |agent, before, out: &Out| render(agent, before, out);
        let claude = r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":"code-lanes: \"f\" defined b.py:1"}}"#;
        assert_eq!(said(Claude, true, &hint).as_deref(), Some(claude));
        // Codex 는 permissionDecision 이 있으면 글을 버린다
        assert_eq!(said(Codex, true, &hint).as_deref(), Some(claude));
        assert_eq!(said(Gemini, false, &hint).as_deref(), Some(r#"{"hookSpecificOutput":{"additionalContext":"code-lanes: \"f\" defined b.py:1"}}"#));
        assert_eq!(said(Opencode, false, &hint).as_deref(), Some(r#"{"hint":"code-lanes: \"f\" defined b.py:1"}"#));
        let why = "code-lanes: ask the map first - call the code-lanes find, refs or search tool, then retry. This block lifts after one code-lanes call.";
        let claude = format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"{why}"}}}}"#);
        assert_eq!(said(Claude, true, &Out::Deny), Some(claude.clone()));
        assert_eq!(said(Codex, true, &Out::Deny), Some(claude));
        assert_eq!(said(Gemini, true, &Out::Deny), Some(format!(r#"{{"decision":"deny","reason":"{why}"}}"#)));
        assert_eq!(said(Opencode, true, &Out::Deny), Some(format!(r#"{{"deny":"{why}"}}"#)));
        for agent in [Claude, Codex, Gemini, Opencode] {
            assert_eq!(said(agent, true, &Out::Nothing), None);
        }
    }

    /// 가짜 지도 서버 하나와 빈 캐시 · 설정 자리
    struct Fake {
        dir: PathBuf,
        seen: Arc<Mutex<Vec<String>>>,
        reply: Arc<Mutex<(String, bool)>>,
        spawned: usize,
        wait: (Duration, Duration),
    }

    /// 답하는 가짜 서버를 기다리는 윗선 — 시험이 기계의 바쁨에 흔들리지 않게
    const AMPLE: (Duration, Duration) = (Duration::from_secs(20), Duration::from_secs(20));

    impl Fake {
        fn new(name: &str) -> Fake {
            let dir = std::env::temp_dir().join(format!("cma-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("cache")).expect("캐시");
            std::fs::create_dir_all(dir.join("config")).expect("설정");
            mode(&dir, 0o700);
            mode(&dir.join("cache"), 0o700);
            Fake { dir, seen: Arc::default(), reply: Arc::new(Mutex::new(("code-lanes: hi".into(), true))), spawned: 0, wait: AMPLE }
        }

        /// 소켓을 열고 daemon.json 에 적는다. `answer` 가 거짓이면 받고 답하지 않는다
        fn serve(self, answer: bool) -> Fake {
            let socket = self.dir.join("s");
            let listener = UnixListener::bind(&socket).expect("소켓");
            mode(&socket, 0o600);
            std::fs::write(self.dir.join("cache/daemon.json"), json!({"socket": socket}).to_string()).expect("daemon.json");
            let (seen, reply) = (self.seen.clone(), self.reply.clone());
            std::thread::spawn(move || {
                let mut held = Vec::new();
                for conn in listener.incoming() {
                    let Ok(mut conn) = conn else { return };
                    let (mut head, mut byte) = (Vec::new(), [0]);
                    while !head.ends_with(b"\r\n\r\n") && conn.read(&mut byte).is_ok_and(|n| n == 1) {
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&head).into_owned();
                    seen.lock().expect("자물쇠").push(head.split(' ').nth(1).unwrap_or("").to_string());
                    if !answer {
                        held.push(conn);
                        continue;
                    }
                    let (text, ready) = reply.lock().expect("자물쇠").clone();
                    let body = json!({"text": text, "ready": ready}).to_string();
                    let _ = write!(conn, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                }
            });
            self
        }

        fn say(&self, text: &str, ready: bool) {
            *self.reply.lock().expect("자물쇠") = (text.into(), ready);
        }

        fn targets(&self) -> Vec<String> {
            self.seen.lock().expect("자물쇠").clone()
        }

        /// 답하지 않는 서버가 받은 물음 수 — 서버 줄기가 첫 물음을 읽을 때까지 기다려 센다
        fn reached(&self) -> usize {
            let end = Instant::now() + AMPLE.1;
            while self.targets().is_empty() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.targets().len()
        }

        fn hook(&mut self, agent: Agent, session: &str, tool: &str, input: Value, now: u64) -> Option<String> {
            let data = json!({"session_id": session, "cwd": "/r", "hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": input}).to_string();
            let (cache, config) = (self.dir.join("cache"), self.dir.join("config"));
            let (spawned, wait) = (&mut self.spawned, self.wait);
            run(agent, data.as_bytes(), &mut Env { cache, config, selftest: false, wait, spawn: &mut || *spawned += 1 }, now)
        }

        fn grep(&mut self, q: &str, now: u64) -> Option<String> {
            self.hook(Agent::Claude, "s", "Grep", json!({ "pattern": q }), now)
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn mode(path: &Path, bits: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).expect("권한");
    }

    fn now() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("시각").as_secs()
    }

    #[test]
    fn grep_identifier_becomes_symbol_query() {
        let t = now();
        let mut fake = Fake::new("grep").serve(true);
        fake.say("code-lanes: save defined app/store.py:3", true);
        let said = fake.grep("save", t);
        assert_eq!(fake.targets(), ["/api/hook?cwd=%2Fr&kind=grep&q=save"]);
        assert_eq!(said.as_deref(), Some(r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","additionalContext":"code-lanes: save defined app/store.py:3"}}"#));
        // 찾는 것이 아닌 부름은 묻지도, 상태를 만들지도 않는다
        assert_eq!(fake.hook(Agent::Claude, "other", "Bash", json!({"command": "ls -l"}), t), None);
        assert_eq!(fake.targets().len(), 1);
        assert!(!fake.dir.join("cache/hook/other").exists());
    }

    #[test]
    fn other_dir_search_asks_with_that_dir() {
        let t = now();
        let mut fake = Fake::new("other").serve(true);
        fake.hook(Agent::Claude, "a", "Bash", json!({"command": "cd /other && rg save"}), t);
        fake.hook(Agent::Claude, "b", "Grep", json!({"pattern": "save", "path": "/other"}), t);
        assert_eq!(fake.targets(), ["/api/hook?cwd=%2Fother&kind=grep&q=save"; 2]);
    }

    #[test]
    fn duplicate_query_is_silent() {
        let t = now();
        let mut fake = Fake::new("dup").serve(true);
        assert!(fake.grep("save", t).is_some());
        assert_eq!(fake.grep("save", t + 599), None);
        // 다른 대화는 따로 센다
        assert!(fake.hook(Agent::Claude, "t", "Grep", json!({"pattern": "save"}), t + 1).is_some());
        assert!(fake.grep("save", t + 601).is_some());
    }

    #[test]
    fn empty_answer_does_not_take_the_dedupe_slot() {
        let t = now();
        let mut fake = Fake::new("empty").serve(true);
        fake.say("", true);
        assert_eq!(fake.grep("save", t), None);
        fake.say("code-lanes: now", true);
        assert!(fake.grep("save", t + 1).is_some_and(|s| s.contains("code-lanes: now")));
    }

    #[test]
    fn hourly_cap_is_30() {
        let t = now();
        let mut fake = Fake::new("cap").serve(true);
        for n in 0..30 {
            assert!(fake.grep(&format!("name{n}"), t).is_some(), "{n}");
        }
        assert_eq!(fake.grep("one_more", t), None);
        assert!(fake.grep("one_more", t + 3601).is_some());
    }

    #[test]
    fn unreachable_daemon_is_silent_exit_0() {
        let t = now();
        let mut fake = Fake::new("down");
        assert_eq!(fake.grep("save", t), None);
        assert_eq!(fake.grep("load", t + 30), None);
        assert_eq!(fake.spawned, 1);
        assert_eq!(fake.grep("save", t + 61), None);
        assert_eq!(fake.spawned, 2);
        // 남은 소켓 파일(받는 쪽 없음)도 서버가 없는 것
        std::fs::write(fake.dir.join("cache/daemon.json"), json!({"socket": fake.dir.join("gone")}).to_string()).expect("daemon.json");
        assert_eq!(fake.grep("save", t + 122), None);
        assert_eq!(fake.spawned, 3);
    }

    /// 남이 손댈 수 있는 자리의 서버에는 묻지 않는다 — 서버가 없는 것으로 치고 조용히 지나간다
    #[test]
    fn a_socket_others_can_reach_is_no_daemon() {
        let mut fake = Fake::new("open").serve(true);
        let mut t = now();
        for (at, closed) in [("s", 0o600), ("cache", 0o700), ("", 0o700)] {
            mode(&fake.dir.join(at), closed | 0o011);
            assert_eq!(fake.grep("save", t), None, "{at}");
            assert!(fake.targets().is_empty(), "{at}: 찾는 말도 보내지 않는다");
            mode(&fake.dir.join(at), closed);
            t += 61;
        }
        assert_eq!(fake.spawned, 3, "없는 서버처럼 띄워 본다");
        assert!(fake.grep("save", t).is_some());
        // 주인이 다르면 권한이 맞아도 아니다
        let me = euid().expect("euid");
        assert_eq!(me, std::fs::metadata(fake.dir.join("s")).expect("정보").uid());
        assert!(private(&fake.dir.join("s"), me) && !private(&fake.dir.join("s"), me + 1));
    }

    #[test]
    fn budget_holds_against_stalled_socket() {
        let t = now();
        let mut fake = Fake::new("stall").serve(false);
        fake.wait.1 = READ;
        let started = std::time::Instant::now();
        assert_eq!(fake.hook(Agent::Claude, "s", "Bash", json!({"command": "rg save; rg load; cat a.py b.py"}), t), None);
        // 윗선이 없으면 AMPLE 만큼 붙들린다
        assert!(started.elapsed() < AMPLE.1 / 2, "{:?}", started.elapsed());
        // 답이 없으면 뒤 물음은 보내지 않고, 떠 있는 서버를 또 띄우지도 않는다
        assert_eq!((fake.reached(), fake.spawned), (1, 0));
    }

    #[test]
    fn state_is_private_old_ones_are_swept_and_selftest_writes_nothing() {
        let mut fake = Fake::new("state").serve(true);
        let hook = fake.dir.join("cache/hook");
        std::fs::create_dir_all(&hook).expect("폴더");
        let old = std::fs::File::create(hook.join("stale")).expect("옛 상태");
        old.set_modified(std::time::SystemTime::now() - Duration::from_secs(8 * 24 * 3600)).expect("시각");
        std::fs::File::create(hook.join("recent")).expect("새 상태");
        let now = now();
        assert!(fake.grep("save", now).is_some());
        assert!(!hook.join("stale").exists() && hook.join("recent").exists());
        let mode = |p: &Path| std::fs::metadata(p).expect("자리").permissions().mode() & 0o777;
        assert_eq!(mode(&hook.join("s")), 0o600);
        // 처음부터 만든 폴더는 나만
        let mut fresh = Fake::new("fresh").serve(true);
        fresh.grep("save", now);
        assert_eq!(mode(&fresh.dir.join("cache/hook")), 0o700);

        let mut quiet = Fake::new("self");
        let data = json!({"session_id": "s", "cwd": "/r", "tool_name": "Grep", "tool_input": {"pattern": "x"}}).to_string();
        let (cache, config, spawned) = (quiet.dir.join("cache"), quiet.dir.join("config"), &mut quiet.spawned);
        assert_eq!(run(Agent::Claude, data.as_bytes(), &mut Env { cache, config, selftest: true, wait: AMPLE, spawn: &mut || *spawned += 1 }, now), None);
        assert_eq!(quiet.spawned, 0);
        assert!(!quiet.dir.join("cache/hook").exists());
    }

    impl Fake {
        /// `/r` 에서 적힌 도구만 엄격
        fn strict(self, agents: &[&str]) -> Fake {
            std::fs::write(self.dir.join("config/strict.json"), json!({ "/r": agents }).to_string()).expect("strict.json");
            self
        }

        fn wide(&mut self, session: &str, now: u64) -> Option<String> {
            self.hook(Agent::Claude, session, "Bash", json!({"command": "rg save"}), now)
        }
    }

    fn denied(said: &Option<String>) -> bool {
        said.as_deref().is_some_and(|s| s.contains(r#""permissionDecision":"deny""#))
    }

    #[test]
    fn strict_denies_unarmed_wide_search() {
        let mut fake = Fake::new("deny").serve(true).strict(&["claude"]);
        fake.say("", true); // 지도에 없는 말이어도 막는다
        assert!(denied(&fake.wide("s", now())));
        assert!(denied(&fake.hook(Agent::Claude, "g", "Grep", json!({"pattern": "save"}), now())));
        assert!(denied(&fake.hook(Agent::Claude, "f", "Bash", json!({"command": "find . -type f"}), now())));
        // 파일 하나를 읽거나 거기서만 찾는 것은 안 막는다
        assert!(!denied(&fake.hook(Agent::Claude, "r", "Read", json!({"file_path": "/r/a.py"}), now())));
        assert!(!denied(&fake.hook(Agent::Claude, "c", "Bash", json!({"command": "cat a.py"}), now())));
    }

    #[test]
    fn strict_ignores_search_outside_root() {
        let mut fake = Fake::new("outside").serve(true).strict(&["claude"]);
        let t = now();
        assert!(!denied(&fake.hook(Agent::Claude, "a", "Bash", json!({"command": "find /usr/include -name x"}), t)));
        assert!(!denied(&fake.hook(Agent::Claude, "b", "Grep", json!({"pattern": "x", "path": "/etc"}), t)));
        assert!(!denied(&fake.hook(Agent::Claude, "c", "Bash", json!({"command": "cat a.py; rg x /etc"}), t)));
        assert!(!denied(&fake.hook(Agent::Claude, "d", "Bash", json!({"command": "rg x .."}), t)));
        assert!(denied(&fake.hook(Agent::Claude, "e", "Bash", json!({"command": "rg x sub"}), t)));
    }

    /// 저장소 밖의 자리를 앞에 두어도 안을 훑으면 막는다
    #[test]
    fn strict_sees_every_place_a_command_searches() {
        let mut fake = Fake::new("places").serve(true).strict(&["claude"]);
        let t = now();
        let nine = format!("{}rg bar .", (0..9).map(|n| format!("rg x{n} /etc; ")).collect::<String>());
        for (n, cmd) in [
            "rg foo /tmp .",
            "rg foo /tmp && rg bar .",
            "rg foo /tmp; grep -rn bar /etc sub",
            "find /tmp . -name x",
            "find /tmp -name x; find . -name y",
            "git -C /tmp grep foo; rg foo",
            "rg foo \"$DIR\" .",
            "find \"$DIR\" . -name x",
            &nine,
        ]
        .into_iter()
        .enumerate()
        {
            assert!(denied(&fake.hook(Agent::Claude, &format!("in{n}"), "Bash", json!({ "command": cmd }), t)), "{cmd}");
        }
        // 괄호 안의 cd 는 밖으로 새지 않는다. 중괄호는 같은 셸이라 샌다
        for (n, cmd) in ["(cd /tmp; rg foo); rg foo", "x=$(cd /tmp && rg foo); rg foo", "x=`cd /tmp; rg foo`; rg foo", "(cd /tmp; (cd /etc; rg a); rg b); rg foo", "x=$(case y in a) cd /tmp;; b) cd /etc;; esac); rg foo"].into_iter().enumerate() {
            assert!(denied(&fake.hook(Agent::Claude, &format!("sub{n}"), "Bash", json!({ "command": cmd }), t)), "{cmd}");
        }
        // 셸에 글로 넘긴 명령도 읽는다
        for (n, cmd) in ["bash -c \"rg foo .\"", "sh -c 'rg foo /tmp .'", "timeout 9 bash -euo pipefail -lc 'cd /tmp; rg foo'; rg foo", "bash -c \"sh -c 'rg foo'\""].into_iter().enumerate() {
            assert!(denied(&fake.hook(Agent::Claude, &format!("text{n}"), "Bash", json!({ "command": cmd }), t)), "{cmd}");
        }
        for (n, cmd) in ["{ cd /tmp; rg foo; }; rg foo", "(cd /tmp; rg foo)", "(cd /tmp; case $1 in a) rg foo;; b) rg bar;; esac)", "bash -c 'cd /tmp; rg foo'", "bash run.sh -c 'rg foo .'", "cat a | bash -c 'rg foo'", "bash -c 'rg foo \"$1\"' x ."].into_iter().enumerate() {
            assert!(!denied(&fake.hook(Agent::Claude, &format!("free{n}"), "Bash", json!({ "command": cmd }), t)), "{cmd}");
        }
        // 다 밖이거나, 안에서는 파일 하나만 보는 것은 막지 않는다
        std::fs::write(fake.dir.join("one.py"), "x").expect("파일");
        let root = fake.dir.to_string_lossy().into_owned();
        std::fs::write(fake.dir.join("config/strict.json"), json!({ &root: ["claude"] }).to_string()).expect("strict.json");
        for (n, cmd) in ["rg foo /usr /etc", "rg foo /usr && rg bar /etc", "find /usr /etc -name x", &format!("rg foo {root}/one.py /etc"), &format!("rg foo /etc; cat {root}/one.py")].into_iter().enumerate() {
            assert!(!denied(&fake.hook(Agent::Claude, &format!("out{n}"), "Bash", json!({ "command": cmd }), t)), "{cmd}");
        }
        assert!(denied(&fake.hook(Agent::Claude, "again", "Bash", json!({"command": format!("rg foo /etc {root}")}), t)));
    }

    /// 밖의 자리를 잔뜩 앞세워도 안의 자리를 먼저 본다 — 다 풀어 보다 시간이 다 가면 그대로 지나간다
    #[test]
    fn strict_looks_at_places_named_inside_first() {
        let mut fake = Fake::new("many").serve(true).strict(&["claude"]);
        let many: String = (0..5000).map(|n| format!("/tmp/q{n} ")).collect();
        RESOLVED.set(0);
        assert!(denied(&fake.hook(Agent::Claude, "a", "Bash", json!({"command": format!("rg foo {many}.")}), now())));
        assert!(RESOLVED.get() < 10, "{}", RESOLVED.get());
        // 같은 자리는 한 번만 본다
        RESOLVED.set(0);
        assert!(!denied(&fake.hook(Agent::Claude, "b", "Bash", json!({"command": format!("rg foo {}", "/tmp/q ".repeat(5000))}), now())));
        assert!(RESOLVED.get() < 10, "{}", RESOLVED.get());
        // 이름은 밖이어도 링크를 따라가 안이면 막고, 이름은 안이어도 밖으로 나가는 링크면 막지 않는다
        let (repo, far) = (fake.dir.join("repo"), fake.dir.join("far"));
        std::fs::create_dir_all(&repo).and_then(|()| std::fs::create_dir_all(&far)).expect("폴더");
        std::os::unix::fs::symlink(&repo, fake.dir.join("to-repo")).and_then(|()| std::os::unix::fs::symlink(&far, repo.join("to-far"))).expect("링크");
        std::fs::write(fake.dir.join("config/strict.json"), json!({ repo.to_string_lossy(): ["claude"] }).to_string()).expect("strict.json");
        let at = |rest: &str| json!({"command": format!("rg foo /etc {}/{rest}", fake.dir.display())});
        let (link_in, link_out) = (at("to-repo"), at("repo/to-far"));
        assert!(denied(&fake.hook(Agent::Claude, "c", "Bash", link_in, now())));
        assert!(!denied(&fake.hook(Agent::Claude, "d", "Bash", link_out, now())));
    }

    #[test]
    fn strict_skips_agent_not_listed() {
        let mut fake = Fake::new("listed").serve(true).strict(&["claude"]);
        assert!(!denied(&fake.hook(Agent::Codex, "s", "Bash", json!({"command": "rg save"}), now())));
        assert!(denied(&fake.wide("t", now())));
    }

    #[test]
    fn code_lanes_tool_arms_the_session() {
        let mut fake = Fake::new("armed").serve(true).strict(&["claude"]);
        assert_eq!(fake.hook(Agent::Claude, "s", "mcp__code-lanes__find", json!({"name": "save"}), now()), None);
        assert!(!denied(&fake.wide("s", now())));
        // 다른 대화는 따로
        assert!(denied(&fake.wide("t", now())));
    }

    #[test]
    fn arming_and_deny_count_survive_an_hour() {
        let mut fake = Fake::new("hour").serve(true).strict(&["claude"]);
        let t = now();
        fake.hook(Agent::Claude, "used", "mcp__code-lanes__refs", json!({}), t);
        assert!(!denied(&fake.wide("used", t + 3601)));
        for n in 0..3 {
            assert!(denied(&fake.wide("stubborn", t)), "{n}");
        }
        assert!(!denied(&fake.wide("stubborn", t + 3601)));
    }

    #[test]
    fn same_command_retry_is_still_denied() {
        let mut fake = Fake::new("retry").serve(true).strict(&["claude"]);
        let t = now();
        assert!(denied(&fake.wide("s", t)));
        assert!(denied(&fake.wide("s", t + 1)));
        // 30번 윗선을 채운 대화도 막는다
        for n in 0..30 {
            assert!(fake.hook(Agent::Claude, "busy", "Read", json!({ "file_path": format!("/r/{n}.py") }), t).is_some());
        }
        assert!(denied(&fake.wide("busy", t)));
    }

    #[test]
    fn strict_never_denies_when_unreachable_or_not_ready() {
        let mut down = Fake::new("unready-down").strict(&["claude"]);
        assert!(!denied(&down.wide("s", now())));
        // 답이 없는 서버에 막기 판정을 물었으면 덧붙일 글을 또 묻지 않는다
        let mut stalled = Fake::new("unready-stalled").serve(false).strict(&["claude"]);
        stalled.wait.1 = READ;
        assert_eq!((stalled.wide("s", now()), stalled.reached()), (None, 1));
        let mut building = Fake::new("unready").serve(true).strict(&["claude"]);
        building.say("", false);
        assert!(!denied(&building.wide("s", now())));
        // 안 막은 것은 세지 않는다
        building.say("", true);
        for n in 0..3 {
            assert!(denied(&building.wide("s", now())), "{n}");
        }
    }

    #[test]
    fn strict_gives_up_after_three_denials() {
        let mut fake = Fake::new("three").serve(true).strict(&["claude"]);
        let t = now();
        let said: Vec<bool> = (0..4).map(|_| denied(&fake.wide("s", t))).collect();
        assert_eq!(said, [true, true, true, false]);
    }

    #[test]
    fn gemini_and_opencode_are_denied_only_before_the_tool() {
        let fake = Fake::new("before").serve(true).strict(&["gemini", "opencode"]);
        let go = |agent, session: &str, event: &str, tool: &str| {
            let data = json!({"session_id": session, "cwd": "/r", "hook_event_name": event, "tool_name": tool, "tool_input": {"pattern": "save"}}).to_string();
            let (cache, config) = (fake.dir.join("cache"), fake.dir.join("config"));
            run(agent, data.as_bytes(), &mut Env { cache, config, selftest: false, wait: AMPLE, spawn: &mut || {} }, now())
        };
        assert!(go(Agent::Gemini, "g", "BeforeTool", "grep_search").is_some_and(|s| s.starts_with(r#"{"decision":"deny""#)));
        assert!(go(Agent::Gemini, "g", "AfterTool", "grep_search").is_some_and(|s| s.contains("additionalContext")));
        assert!(go(Agent::Opencode, "o", "PreToolUse", "grep").is_some_and(|s| s.starts_with(r#"{"deny":"#)));
        assert!(go(Agent::Opencode, "o", "PostToolUse", "grep").is_some_and(|s| s.starts_with(r#"{"hint":"#)));
    }
}
