//! 코드 지도 찾기 명령. 인자(find · file · node · stage · sym · field · impact …)를
//! 지도 서버의 `/api/cli` 에 요청 한 번으로 보내고, 서버가 돌린 답을 그대로 찍는다. 파이썬을 띄우는 시간(약 40ms)이 없다.
//! 서버가 남긴 `<캐시>/code-lanes/daemon.json` 의 소켓에만 붙는다. 없으면 어디에도 붙지 않고 안내만 한다
//! (고정 주소로 가면 같은 기계의 다른 사용자가 그 포트를 먼저 잡고 거짓 답을 줄 수 있다).
//! 찾기 명령(find · file …)은 서버를 띄우지 않는다. `open` · `add <폴더>` · `remove <폴더>` · `mcp` 는 서버가 없으면 띄운다(daemon.rs).
//! `code-lanes`(인자 없음) · `--help` · `--version` 은 서버 없이 앞문이 직접 답한다.
//! `setup` · `uninstall` 은 서버에 묻지 않는다 — 깔린 AI 도구의 설정을 고치고 되돌린다(setup.rs · uninstall.rs).
//! `doctor` 는 읽기만 한다. 서버가 떠 있으면 묻고, 띄우지 않는다(doctor.rs).
//! 종료값은 서버가 준 값(`X-Exit-Code`), 닿지 못하거나 거절이면 1.

mod agents;
mod daemon;
mod doctor;
mod files;
// 사람 글의 두 언어 — code-lanesd 와 같은 파일(표는 거기 한 곳에 둔다). 이 실행 파일이 안 쓰는 것이 많아 dead_code 를 허용한다.
#[allow(dead_code)]
#[path = "../../code-lanesd/src/i18n.rs"]
mod i18n;
mod jsonedit;
mod mcp;
// 밖에서 온 글을 거르는 글자 규칙 — code-lanesd 와 같은 파일
#[allow(dead_code)]
#[path = "../../code-lanesd/src/plain.rs"]
mod plain;
mod setup;
mod uninstall;

use daemon::Daemon;
use i18n::{tr, trf, Lang};
use std::env;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(20);
/// 새 서버는 처음 보는 프로젝트의 지도를 60초까지 기다려 답한다
const SOCKET_TIMEOUT: Duration = Duration::from_secs(70);

fn euid() -> u32 {
    // SAFETY: geteuid 는 늘 성공하고 메모리를 건드리지 않는다
    unsafe { libc::geteuid() }
}

/// 나만 쓰는 자리인가 — 주인이 나고 남에게는 아무 권한도 없다. 서버는 늘 이렇게 만든다(code-lanesd 의 private_dir)
fn private(path: &Path, euid: u32) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.uid() == euid && m.mode() & 0o077 == 0)
}

/// `daemon.json` 이 가리키는 소켓과, 나만의 것이 아닌 자리(캐시 폴더 · 소켓 폴더 · 소켓 가운데)
fn named(cache: &Path) -> Option<(PathBuf, Vec<PathBuf>)> {
    // 설정 파일과 같이 읽는다 — 보통 파일만, 크기 상한까지
    let bytes = files::current(&cache.join("daemon.json")).ok().flatten()?;
    let info: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let socket = PathBuf::from(info["socket"].as_str()?);
    let places = [cache, socket.parent()?, &socket];
    let open = places.into_iter().filter(|p| !private(p, euid())).map(Path::to_path_buf).collect();
    Some((socket, open))
}

/// 새 서버가 남긴 `daemon.json` 의 소켓에 붙는다. 파일이 없거나 그 서버가 죽었으면 None.
/// 남이 손댈 수 있는 자리면 붙지 않는다 — 다른 사용자가 거짓 답을 주거나 묻는 말을 볼 수 있다.
fn discover(cache: &Path) -> Option<UnixStream> {
    let (socket, open) = named(cache)?;
    open.is_empty().then(|| UnixStream::connect(socket).ok())?
}

/// 서버가 있는데 자리가 남에게 열려 있어 안 쓰는 것이면 그 자리들
fn exposed(cache: &Path) -> Vec<PathBuf> {
    named(cache).filter(|(socket, open)| !open.is_empty() && UnixStream::connect(socket).is_ok()).map(|(_, open)| open).unwrap_or_default()
}

/// 서버와 같은 캐시 자리 — `$XDG_CACHE_HOME`(절대 경로만), 없으면 `~/.cache`
fn cache_dir(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let absolute = |v: Option<OsString>| v.map(PathBuf::from).filter(|p| p.is_absolute());
    absolute(xdg).or_else(|| absolute(home).map(|h| h.join(".cache"))).map(|d| d.join("code-lanes"))
}

/// 쿼리 값 하나를 퍼센트 인코딩해 `out` 에 붙인다(RFC 3986 의 예약 안 된 글자만 그대로).
fn encode(value: &str, out: &mut String) {
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            // String 에 쓰기는 실패하지 않는다.
            let _ = write!(out, "%{b:02X}");
        }
    }
}

/// `cwd` 와 인자들 → `/api/cli` 쿼리 글.
fn query(cwd: &str, args: &[String]) -> String {
    let mut q = String::from("cwd=");
    encode(cwd, &mut q);
    for a in args {
        q.push_str("&a=");
        encode(a, &mut q);
    }
    q
}

/// 서버 답(머리 + 본문) → (HTTP 상태, 종료값, 본문). 머리가 깨졌으면 None.
fn parse_response(raw: &[u8]) -> Option<(u16, i32, &[u8])> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..split]).ok()?;
    let body = &raw[split + 4..];
    let mut lines = head.split("\r\n");
    let status = lines.next()?.split_whitespace().nth(1)?.parse::<u16>().ok()?;
    let exit = lines
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("x-exit-code"))
        .and_then(|(_, v)| v.trim().parse::<i32>().ok())
        .unwrap_or(1);
    Some((status, exit, body))
}

/// 요청 한 번 — 답 전체(머리 + 본문)
fn exchange(mut stream: impl Read + Write, head: &str, at: &str, limit: Duration) -> Result<Vec<u8>, String> {
    stream.write_all(head.as_bytes()).map_err(|e| trf("지도 서버에 보내지 못함: {} ({})", &[&at, &e]))?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| match e.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => {
            trf("지도 서버가 {}초 안에 답하지 않음 — 그래프가 바뀌어 지도를 다시 만드는 중일 수 있다. 잠시 뒤 다시 ({})", &[&limit.as_secs(), &at])
        }
        _ => trf("지도 서버 답을 읽지 못함: {} ({})", &[&at, &e]),
    })?;
    Ok(raw)
}

/// `GET target` → (붙은 곳, 답)
fn ask(stream: UnixStream, target: &str) -> Result<(String, Vec<u8>), String> {
    let at = tr("새 서버 소켓");
    stream.set_read_timeout(Some(SOCKET_TIMEOUT)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(TIMEOUT)).map_err(|e| e.to_string())?;
    let raw = exchange(stream, &format!("GET {target} HTTP/1.0\r\nConnection: close\r\n\r\n"), &at, SOCKET_TIMEOUT)?;
    Ok((at, raw))
}

/// `open` · `add <폴더>` · `remove <폴더>` → 새 서버의 길. 그 명령이 아니면 None, 인자가 틀리면 Err.
fn daemon_target(cwd: &str, args: &[String]) -> Option<Result<String, String>> {
    let command = args.first().map(String::as_str).filter(|c| matches!(*c, "open" | "add" | "remove"))?;
    let (key, value) = match (command, &args[1..]) {
        ("open", []) => ("cwd", cwd.to_string()),
        ("add" | "remove", [folder]) => {
            let full = Path::new(cwd).join(folder);
            // 지운 폴더는 적힌 그대로 보낸다(remove)
            ("path", std::fs::canonicalize(&full).unwrap_or(full).to_string_lossy().into_owned())
        }
        _ => return Some(Err(tr("usage: code-lanes open | add <폴더> | remove <폴더>"))),
    };
    let mut target = format!("/api/daemon/{command}?{key}=");
    encode(&value, &mut target);
    Some(Ok(target))
}

/// 새 서버 명령의 답 → 찍을 글. 거절이면 Err(오류 코드).
fn daemon_said(command: &str, status: u16, body: &[u8]) -> Result<String, String> {
    let got: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let text = |key: &str| got[key].as_str().unwrap_or("").to_string();
    if status != 200 {
        return Err(Some(text("error")).filter(|e| !e.is_empty()).unwrap_or_else(|| trf("지도 서버 응답 {}", &[&status])));
    }
    Ok(match command {
        "open" => text("url"),
        "add" => trf("등록: {} ({})", &[&text("project"), &text("root")]),
        _ => trf("뺌: {}", &[&text("project")]),
    })
}

/// `open` · `add` · `remove` 한 번 — 서버가 안 떠 있으면 띄우고(mcp · 훅과 같은 길) 묻는다 → 찍을 글
fn daemon_command(daemon: &Daemon, command: &str, target: &str) -> Result<String, String> {
    let (status, body) = daemon.get(target).map_err(|why| start_failed(&why))?;
    daemon_said(command, status, &body)
}

/// `code-lanes map` 의 쓰는 법 — 설치한 사람의 AI 가 읽는 글이라 영어다
const MAP_USAGE: &str = "usage: code-lanes map brief | check
  brief   print what is in this repository and how to write .code-lanes/flow.json, the file that names the map's stages, circles and lanes
  check   check .code-lanes/flow.json against the code (exit code 0 and a last line that begins with `pass` when nothing is left to fix)";
/// 지도가 다 지어지기를 기다리는 윗선 — 서버의 짓기 윗선(10분)과 같다
const MAP_WAIT: Duration = Duration::from_secs(600);

/// `code-lanes map brief | check` — 지도가 지어지는 중이면 끝날 때까지 기다린다. check 는 고칠 것이 남으면 종료값 1
fn refine(cwd: &str, args: &[String]) -> ExitCode {
    let what = match args {
        [what] if matches!(what.as_str(), "brief" | "check") => what.as_str(),
        _ => {
            eprintln!("{MAP_USAGE}");
            return ExitCode::from(2);
        }
    };
    let daemon = match Daemon::from_env() {
        Ok(daemon) => daemon,
        Err(why) => return fail(&start_failed(&why)),
    };
    match answered(daemon.into(), what, cwd, (TELL_AFTER, TELL_EVERY), |line| eprintln!("{line}")) {
        Ok((text, pass)) => {
            println!("{}", plain::for_terminal(text.trim_end()));
            ExitCode::from(u8::from(!pass))
        }
        Err(why) => fail(&plain::for_terminal(&why)),
    }
}

/// 이만큼 답이 없으면 무엇을 하는지 한 줄, 그 뒤로 이따금 다시 — 바쁜 컴퓨터에서는 몇 분이 걸려 멈춘 것처럼 보인다
const TELL_AFTER: Duration = Duration::from_secs(5);
const TELL_EVERY: Duration = Duration::from_secs(30);

/// 답을 받아 온다. 기다리는 동안의 알림은 다른 줄기가 하고, 답이 오면 그 줄기를 기다리지 않는다
fn answered(daemon: std::sync::Arc<Daemon>, what: &str, cwd: &str, (first, every): (Duration, Duration), say: impl FnMut(String) + Send + 'static) -> Result<(String, bool), String> {
    let target = |ask: &str| {
        let mut target = format!("/api/daemon/map?do={ask}&cwd=");
        encode(cwd, &mut target);
        target
    };
    let (over, wait) = std::sync::mpsc::channel::<()>();
    let (asked, state, brief) = (daemon.clone(), target("state"), what == "brief");
    std::thread::spawn(move || progress(wait, first, every, || doing(&asked, &state, brief), say));
    let got = refined(&daemon, &target(what), MAP_WAIT);
    drop(over);
    got
}

/// 답을 기다리는 동안의 알림(표준 오류) — over 가 닫히면 끝난다. 표준 출력은 답뿐이다.
/// 오래 걸릴 수 있다는 말은 서버가 일하는 것을 본 뒤에 한 번만 한다 — 못 뜨는 서버는 몇 초 뒤 잘못으로 끝난다
fn progress(over: std::sync::mpsc::Receiver<()>, first: Duration, every: Duration, doing: impl Fn() -> Option<&'static str>, mut say: impl FnMut(String)) {
    use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
    let begun = std::time::Instant::now();
    let (mut nap, mut told) = (first, false);
    while over.recv_timeout(nap) == Err(RecvTimeoutError::Timeout) {
        let (now, secs) = (doing(), begun.elapsed().as_secs());
        if over.try_recv() == Err(TryRecvError::Disconnected) {
            return; // 묻는 사이에 답이 왔다
        }
        let tail = if now.is_some() && !told { ". This can take minutes on a busy machine: let it run" } else { "" };
        told |= now.is_some();
        say(format!("code-lanes: {} ({secs} s so far){tail}", now.unwrap_or("waiting for the map server")));
        nap = every;
    }
}

/// 서버가 지금 하는 일 — 떠 있는 서버에만 묻는다(여기서 띄우면 못 뜨는 서버를 두 번 띄우고 두 배로 기다린다). 답하는 서버가 없으면 None
fn doing(daemon: &Daemon, target: &str, brief: bool) -> Option<&'static str> {
    let (_, body) = daemon.peek(target)?;
    let got: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
    Some(match got["doing"].as_str() {
        Some("reading") => "reading the repository to make its map",
        Some("waiting") => "waiting for another map on this machine to be finished",
        Some("working") if brief => "collecting what is in the repository",
        Some("working") => "comparing the code with the map",
        _ => "waiting for the map server",
    })
}

/// 서버의 답 — (글, 통과). 짓는 중(503 building)이면 limit 까지 다시 묻는다
fn refined(daemon: &Daemon, target: &str, limit: Duration) -> Result<(String, bool), String> {
    let end = std::time::Instant::now() + limit;
    loop {
        let (status, body) = daemon.get_within(target, limit).map_err(|why| start_failed(&why))?;
        let got: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
        let why = got["error"].as_str().unwrap_or("");
        if status == 200 {
            return Ok((got["text"].as_str().unwrap_or("").to_string(), got["pass"].as_bool().unwrap_or(false)));
        }
        if why != "building" || std::time::Instant::now() >= end {
            return Err(if why.is_empty() { trf("지도 서버 응답 {}", &[&status]) } else { why.to_string() });
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// 서버를 띄우지 못했거나 붙지 못했을 때 — 까닭과 다음에 할 일
fn start_failed(why: &str) -> String {
    trf("지도 서버를 띄우거나 붙지 못함: {}. 다음: `code-lanesd daemon` 을 직접 돌려 오류를 보거나 `code-lanes doctor` 를 돌린다", &[&why])
}

/// 서버 없이 앞문이 직접 찍는 도움말(영어)
const HELP: &str = "code-lanes - a code map your AI coding tool can ask

usage: code-lanes <command> [args]

Set up (these edit your AI tools' config files; `code-lanes setup --dry-run` shows the plan first):
  setup            register code-lanes with Claude Code, Codex, Gemini CLI and OpenCode
  uninstall        undo setup and put the config files back byte for byte
  doctor           check that the install is whole (--json for a report a program can read)
  mcp              run the MCP server on stdin and stdout (AI tools start this themselves)

Map server (started on demand, one per user):
  open             start the map server if needed and print the address of the map screen
  add <dir>        register a repository with the map server
  remove <dir>     unregister a repository

Make the map readable (your AI tool does this once per repository):
  map brief        show what is in the repository and how to name its stages and circles
  map check        check the file you wrote, .code-lanes/flow.json

Ask the map (find, file, node, stage, sym, field, impact, trace):
  <command> ...    ask the running map server; run `code-lanes open` first if none is running

Options:
  -h, --help       this help; `code-lanes <command> --help` shows one command's usage
  -V, --version    print the version

Environment:
  CODE_LANES_LANG  ko for Korean text; English is the default
";

/// `code-lanes <명령> --help` — 그 명령의 쓰는 법. 명령이 아니거나 도움말을 달라지 않았으면 None
fn usage_of(args: &[String]) -> Option<String> {
    if !matches!(args.get(1).map(String::as_str), Some("-h" | "--help")) {
        return None;
    }
    Some(match args.first()?.as_str() {
        "setup" => SETUP_USAGE.to_string(),
        "uninstall" => UNINSTALL_USAGE.to_string(),
        "doctor" => DOCTOR_USAGE.to_string(),
        "open" | "add" | "remove" => tr("usage: code-lanes open | add <폴더> | remove <폴더>"),
        "map" => MAP_USAGE.to_string(),
        _ => return None,
    })
}

/// 설치 명령이 보는 바깥 세상 — 환경은 여기서 한 번만 읽는다
fn process_env() -> Result<agents::Env, String> {
    let home = env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute()).ok_or("HOME must be an absolute path")?;
    let base = |name: &str, usual: &str| env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(usual));
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    Ok(agents::Env {
        config: base("XDG_CONFIG_HOME", ".config"),
        cache: base("XDG_CACHE_HOME", ".cache"),
        vars: env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect(),
        path: env::var_os("PATH").map(|p| agents::tool_dirs(&p, &cwd, &home)).unwrap_or_default(),
        bin: exe.parent().map(Path::to_path_buf).ok_or("cannot find the code-lanes directory")?,
        cwd,
        euid: euid(),
        home,
    })
}

const SETUP_USAGE: &str = "usage: code-lanes setup [--agent claude|codex|gemini|opencode]... [--scope user|project] [--no-hooks] [--strict|--no-strict] [--prompt-include] [--dry-run]";

fn setup_opts(args: &[String]) -> Option<setup::Opts> {
    let mut o = setup::Opts { agents: Vec::new(), scope: agents::Scope::User, hooks: true, strict: None, prompt_include: false, dry_run: false };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--agent" => {
                let agent = agents::Agent::named(args.next()?)?;
                if !o.agents.contains(&agent) {
                    o.agents.push(agent);
                }
            }
            "--scope" => o.scope = agents::Scope::named(args.next()?)?,
            "--no-hooks" => o.hooks = false,
            "--strict" => o.strict = Some(true),
            "--no-strict" => o.strict = Some(false),
            "--prompt-include" => o.prompt_include = true,
            "--dry-run" => o.dry_run = true,
            _ => return None,
        }
    }
    Some(o)
}

const UNINSTALL_USAGE: &str = "usage: code-lanes uninstall [--purge] [--dry-run]";

const DOCTOR_USAGE: &str = "usage: code-lanes doctor [--json]";

/// `setup` · `uninstall` · `doctor`
fn admin(command: &str, args: &[String]) -> ExitCode {
    let usage = |text: &str| {
        eprintln!("{text}");
        ExitCode::from(2)
    };
    let found = match process_env() {
        Ok(found) => found,
        Err(why) => return usage(&format!("code-lanes {command}: {why}")),
    };
    let out = &mut io::stdout();
    match command {
        "setup" => setup_opts(args).map_or_else(|| usage(SETUP_USAGE), |o| ExitCode::from(setup::run(&found, &o, out))),
        "doctor" => {
            if args.iter().any(|a| a != "--json") {
                return usage(DOCTOR_USAGE);
            }
            ExitCode::from(doctor::run(&found, !args.is_empty(), out))
        }
        _ => {
            if args.iter().any(|a| a != "--purge" && a != "--dry-run") {
                return usage(UNINSTALL_USAGE);
            }
            let has = |flag: &str| args.iter().any(|a| a == flag);
            ExitCode::from(uninstall::run(&found, has("--purge"), has("--dry-run"), out))
        }
    }
}

/// 서버가 돌려준 본문을 사람의 터미널에 내기 앞에 거른다 — 저장소의 파일 이름에 든 제어 글자 · 글자 방향 글자가 날것으로 나가지 않게.
/// `--json` 처럼 기계가 읽는 출력은 JSON 문자열 이스케이프를 믿고 그대로 둔다.
fn for_screen(args: &[String], body: &[u8]) -> Vec<u8> {
    if args.iter().any(|a| a == "--json") {
        return body.to_vec();
    }
    plain::for_terminal(&String::from_utf8_lossy(body)).into_bytes()
}

fn fail(why: &str) -> ExitCode {
    eprintln!("code-lanes: {why}");
    ExitCode::from(1)
}

/// 이 명령의 글 언어 — `CODE_LANES_LANG`(없으면 영어)
fn client_lang(explicit: Option<&str>) -> Lang {
    explicit.and_then(Lang::parse).unwrap_or(Lang::En)
}

fn main() -> ExitCode {
    let asked = env::var("CODE_LANES_LANG").ok();
    i18n::set_default(client_lang(asked.as_deref()));
    let args: Vec<String> = env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    match args.first().map(String::as_str) {
        None | Some("-h" | "--help" | "help") => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Some("-V" | "--version") => {
            println!("code-lanes {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    if let Some(usage) = usage_of(&args) {
        println!("{usage}");
        return ExitCode::SUCCESS;
    }
    let cwd = env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let cache = cache_dir(env::var_os("XDG_CACHE_HOME"), env::var_os("HOME"));
    if args.first().is_some_and(|a| a == "mcp") {
        return mcp::run(&args);
    }
    if let Some(command) = args.first().filter(|a| matches!(a.as_str(), "setup" | "uninstall" | "doctor")) {
        return admin(command, &args[1..]);
    }
    if args.first().is_some_and(|a| a == "map") {
        return refine(&cwd, &args[1..]);
    }
    if let Some(target) = daemon_target(&cwd, &args) {
        let target = match target {
            Ok(target) => target,
            Err(usage) => {
                eprintln!("{usage}");
                return ExitCode::from(2);
            }
        };
        let said = Daemon::from_env().map_err(|why| start_failed(&why)).and_then(|daemon| daemon_command(&daemon, &args[0], &target));
        return match said {
            Ok(said) => {
                println!("{}", plain::for_terminal(&said));
                ExitCode::SUCCESS
            }
            Err(why) => fail(&plain::for_terminal(&why)),
        };
    }
    let Some(stream) = cache.as_deref().and_then(discover) else {
        return fail(&tr("지도 서버를 못 찾음 — `code-lanes open` 으로 띄운다"));
    };
    // 새 서버에는 내가 고른 언어를 함께 보낸다(서버의 기본이 아니라 이 명령의 CODE_LANES_LANG).
    let lang = Lang::parse(asked.as_deref().unwrap_or(""));
    let (at, raw) = match ask(stream, &format!("/api/cli?{}{}", query(&cwd, &args), lang.map_or(String::new(), |l| format!("&lang={}", l.name())))) {
        Ok(got) => got,
        Err(msg) => return fail(&msg),
    };
    let Some((status, exit, body)) = parse_response(&raw) else { return fail(&trf("지도 서버 답의 머리가 깨짐 ({})", &[&at])) };
    if status == 404 {
        return fail(&trf("지도 서버에 /api/cli 가 없다(옛 판 — 서버를 새 판으로 바꿔 끼워야 한다) ({})", &[&at]));
    }
    if status != 200 {
        return fail(&trf("지도 서버 응답 {} ({})", &[&status, &at]));
    }
    let body = for_screen(&args, body);
    let written = if exit == 0 { io::stdout().write_all(&body) } else { io::stderr().write_all(&body) };
    if written.is_err() {
        return ExitCode::from(1);
    }
    ExitCode::from(u8::try_from(exit.clamp(0, 255)).unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(path: &Path, bits: u32) {
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(bits)).expect("권한");
    }

    /// daemon.json 이 socket 을 가리키는 캐시 폴더
    fn cache_naming(name: &str, socket: &Path) -> PathBuf {
        let dir = env::temp_dir().join(format!("code-lanes-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("임시 폴더");
        mode(&dir, 0o700);
        std::fs::write(dir.join("daemon.json"), serde_json::json!({"socket": socket, "proto": 1}).to_string()).expect("daemon.json");
        dir
    }

    fn live(name: &str) -> (PathBuf, PathBuf, std::os::unix::net::UnixListener) {
        let run = env::temp_dir().join(format!("code-lanes-cli-{name}-{}-run", std::process::id()));
        let _ = std::fs::remove_dir_all(&run);
        std::fs::create_dir_all(&run).expect("임시 폴더");
        mode(&run, 0o700);
        let socket = run.join("s");
        let listener = std::os::unix::net::UnixListener::bind(&socket).expect("소켓");
        mode(&socket, 0o600);
        (cache_naming(name, &socket), socket, listener)
    }

    fn clean(cache: &Path, socket: &Path) {
        let _ = std::fs::remove_dir_all(cache);
        let _ = std::fs::remove_dir_all(socket.parent().expect("폴더"));
    }

    #[test]
    fn cli_uses_discovery_socket() {
        let (cache, socket, listener) = live("socket");
        let Some(mut stream) = discover(&cache) else { panic!("소켓이 아님") };
        stream.write_all(b"x").expect("보내기");
        let (mut peer, mut got) = (listener.accept().expect("받기").0, [0u8; 1]);
        peer.read_exact(&mut got).expect("읽기");
        clean(&cache, &socket);
        assert_eq!(&got, b"x");
    }

    /// 소켓이 없거나 죽었으면 붙을 곳이 없다 — 고정 주소로 빠지지 않는다. 여기서는 고르기만 본다
    #[test]
    fn dead_socket_has_no_door() {
        let (cache, socket, listener) = live("dead");
        drop(listener); // 소켓 파일만 남았다
        // 다른 시험이 띄우는 프로세스가 exec 하기 전까지 그 손잡이를 잠깐 물 수 있다 — 안 붙게 될 때까지 기다린다
        for _ in 0..500 {
            if UnixStream::connect(&socket).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(discover(&cache).is_none());
        std::fs::write(cache.join("daemon.json"), "{").expect("깨진 파일");
        assert!(discover(&cache).is_none());
        std::fs::remove_file(cache.join("daemon.json")).expect("지우기");
        assert!(discover(&cache).is_none());
        clean(&cache, &socket);
    }

    /// 남이 손댈 수 있는 자리의 소켓에는 붙지 않는다 — 거짓 서버의 답을 AI 가 읽게 된다
    #[test]
    fn a_socket_others_can_reach_is_not_used() {
        let (cache, socket, _listener) = live("open");
        assert!(discover(&cache).is_some());
        let run = socket.parent().expect("폴더").to_path_buf();
        for (path, closed) in [(&cache, 0o700), (&run, 0o700), (&socket, 0o600)] {
            // 주인의 x 는 남긴다 — 없으면 root 가 아닌 사용자는 폴더 안의 소켓을 찾지도 못한다
            for bits in [0o711, 0o770, 0o766] {
                mode(path, bits);
                assert!(discover(&cache).is_none(), "{} {bits:o}", path.display());
                assert_eq!(exposed(&cache), std::slice::from_ref(path));
            }
            mode(path, closed);
            assert!(discover(&cache).is_some() && exposed(&cache).is_empty(), "{}", path.display());
        }
        // 주인이 다르면 권한이 맞아도 아니다
        let me = std::fs::metadata(&socket).expect("정보").uid();
        assert!(private(&socket, me) && !private(&socket, me + 1));
        assert!(!private(&run.join("none"), me));
        clean(&cache, &socket);
        assert!(exposed(&cache).is_empty(), "서버가 없으면 열린 것도 없다");
    }

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    /// 서버 없이 앞문이 찍는 도움말에 새 명령 일곱 · 물음 명령 · 환경 변수가 다 있다
    #[test]
    fn help_names_every_command_without_a_server() {
        assert!(HELP.is_ascii());
        for name in ["setup", "uninstall", "doctor", "mcp", "open", "add <dir>", "remove <dir>", "map brief", "map check"] {
            assert!(HELP.lines().any(|l| l.starts_with(&format!("  {name} "))), "{name}");
        }
        for name in ["find", "file", "node", "stage", "sym", "field", "impact", "trace", "CODE_LANES_LANG", "--help", "--version"] {
            assert!(HELP.contains(name), "{name}");
        }
    }

    #[test]
    fn command_help_uses_the_usage_lines() {
        assert_eq!(usage_of(&words("setup --help")).as_deref(), Some(SETUP_USAGE));
        assert_eq!(usage_of(&words("uninstall -h")).as_deref(), Some(UNINSTALL_USAGE));
        assert_eq!(usage_of(&words("doctor --help")).as_deref(), Some(DOCTOR_USAGE));
        assert_eq!(i18n::with(Lang::En, || usage_of(&words("add --help"))).as_deref(), Some("usage: code-lanes open | add <folder> | remove <folder>"));
        // 물음 명령의 도움말은 서버가 답한다 · 도움말을 달라지 않았으면 그대로 일한다
        assert_eq!((usage_of(&words("find --help")), usage_of(&words("setup --dry-run")), usage_of(&words("--help"))), (None, None, None));
    }

    /// 가짜 서버가 떠 있는 자리에서 open · add · remove 가 영어 기본(CODE_LANES_LANG=ko 면 한국어)으로 답한다
    #[test]
    fn open_add_remove_speak_english_by_default() {
        use crate::daemon::tests::{dir, serve, with};
        use crate::daemon::{Daemon, PROTO};
        let at = dir("front-door");
        let mut fake = with(7, PROTO, "0:0");
        fake.says_daemon = Some((200, r#"{"ok":true,"project":"repo-1","root":"/r","url":"http://127.0.0.1:1/repo-1?key=k"}"#.into()));
        let _server = serve(&at, fake);
        let daemon = Daemon::new(at.clone(), at.join("code-lanesd"));
        let said = |lang: Lang, command: &str, target: &str| i18n::with(lang, || daemon_command(&daemon, command, target));
        assert_eq!(said(Lang::En, "open", "/api/daemon/open?cwd=%2Fr"), Ok("http://127.0.0.1:1/repo-1?key=k".into()));
        assert_eq!(said(Lang::En, "add", "/api/daemon/add?path=%2Fr"), Ok("registered: repo-1 (/r)".into()));
        assert_eq!(said(Lang::En, "remove", "/api/daemon/remove?path=%2Fr"), Ok("removed: repo-1".into()));
        assert_eq!(said(Lang::Ko, "add", "/api/daemon/add?path=%2Fr"), Ok("등록: repo-1 (/r)".into()));
        assert_eq!(said(Lang::Ko, "remove", "/api/daemon/remove?path=%2Fr"), Ok("뺌: repo-1".into()));
        let _ = std::fs::remove_dir_all(&at);
    }

    /// 답이 늦으면 표준 오류에 무엇을 하는지 — 처음 한 줄 뒤로도 이따금, 답이 오면 그친다
    #[test]
    fn a_slow_answer_says_what_it_waits_for() {
        use crate::daemon::tests::{dir, serve, with};
        use crate::daemon::{Daemon, PROTO};
        let at = dir("front-door-slow");
        let fake = serve(&at, with(7, PROTO, "0:0"));
        let daemon = Daemon::new(at.clone(), at.join("code-lanesd"));
        let told = |now: &str, brief: bool, lines: usize| {
            fake.lock().expect("잠금").says_daemon = Some((200, format!(r#"{{"ok":true,"doing":"{now}"}}"#)));
            let (over, wait) = std::sync::mpsc::channel::<()>();
            let (mut over, mut said) = (Some(over), Vec::new());
            progress(wait, Duration::from_millis(20), Duration::from_millis(10), || doing(&daemon, "/api/daemon/map?do=state&cwd=%2Fr", brief), |line| {
                said.push(line);
                if said.len() == lines {
                    over = None;
                }
            });
            said
        };
        assert_eq!(told("waiting", false, 2), ["code-lanes: waiting for another map on this machine to be finished (0 s so far). This can take minutes on a busy machine: let it run", "code-lanes: waiting for another map on this machine to be finished (0 s so far)"]);
        // 같은 일이라도 brief 는 견줄 지도가 아직 없다
        assert!(told("working", false, 1)[0].starts_with("code-lanes: comparing the code with the map ("));
        assert!(told("working", true, 1)[0].starts_with("code-lanes: collecting what is in the repository ("));
        assert!(fake.lock().expect("잠금").asked.iter().all(|t| t == "/api/daemon/map?do=state&cwd=%2Fr"));
        // 답이 바로 오거나 묻는 사이에 오면 아무 말도 없다
        let (over, wait) = std::sync::mpsc::channel::<()>();
        drop(over);
        progress(wait, Duration::from_secs(60), Duration::from_secs(60), || Some("x"), |line| panic!("{line}"));
        let (over, wait) = std::sync::mpsc::channel::<()>();
        let over = std::cell::RefCell::new(Some(over));
        progress(wait, Duration::from_millis(5), Duration::from_secs(60), || over.take().and(Some("x")), |line| panic!("{line}"));
        let _ = std::fs::remove_dir_all(&at);
    }

    /// 답하지 않는 서버: 알림 줄기는 서버를 띄우지 않는다 — 한 번만 띄우고, 띄우기 윗선에서 끝난다
    #[test]
    fn a_server_that_never_answers_is_started_once() {
        use crate::daemon::tests::{dir, hung, spawns};
        use crate::daemon::{Daemon, START_LIMIT};
        let at = dir("front-door-hung");
        let daemon = Daemon::new(at.clone(), hung(&at));
        let (tx, said) = std::sync::mpsc::channel();
        let begun = std::time::Instant::now();
        let got = answered(daemon.into(), "check", "/r", (Duration::from_millis(50), Duration::from_secs(60)), move |line| drop(tx.send(line)));
        let took = begun.elapsed();
        let pids = spawns(&at);
        for pid in &pids {
            let _ = std::process::Command::new("kill").arg(pid).status();
        }
        assert!(got.as_ref().is_err_and(|why| why.contains("no answer from")), "{got:?}");
        assert_eq!(pids.len(), 1, "{pids:?}");
        assert!(took < START_LIMIT + Duration::from_secs(5), "{took:?}");
        // 서버를 보기 전에는 오래 걸린다고 말하지 않는다
        assert_eq!(said.try_iter().collect::<Vec<_>>(), ["code-lanes: waiting for the map server (0 s so far)"]);
        let _ = std::fs::remove_dir_all(&at);
    }

    /// 서버를 못 띄우면 영어로 까닭과 다음에 할 일을 말한다(CODE_LANES_LANG=ko 면 한국어)
    #[test]
    fn a_server_that_cannot_start_says_why_and_what_next() {
        use crate::daemon::tests::dir;
        let at = dir("front-door-fail");
        let daemon = Daemon::new(at.clone(), "/bin/false".into());
        let en = i18n::with(Lang::En, || daemon_command(&daemon, "open", "/api/daemon/open?cwd=%2Fr")).expect_err("못 띄운다");
        assert!(en.is_ascii() && en.starts_with("could not start or reach the map server: ") && en.contains("/bin/false") && en.contains("daemon.log"), "{en}");
        assert!(en.contains("`code-lanesd daemon`") && en.contains("`code-lanes doctor`"), "{en}");
        let ko = i18n::with(Lang::Ko, || daemon_command(&daemon, "open", "/api/daemon/open?cwd=%2Fr")).expect_err("못 띄운다");
        assert!(ko.starts_with("지도 서버를 띄우거나 붙지 못함: ") && ko.contains("`code-lanes doctor`"), "{ko}");
        let _ = std::fs::remove_dir_all(&at);
    }

    #[test]
    fn cache_dir_takes_absolute_xdg_only() {
        let os = |v: &str| Some(OsString::from(v));
        assert_eq!(cache_dir(os("/x"), os("/h")), Some("/x/code-lanes".into()));
        assert_eq!(cache_dir(os("rel"), os("/h")), Some("/h/.cache/code-lanes".into()));
        assert_eq!(cache_dir(None, os("rel")), None);
    }

    #[test]
    fn daemon_commands_name_their_route_and_answer() {
        let words = |text: &str| text.split_whitespace().map(String::from).collect::<Vec<_>>();
        assert_eq!(daemon_target("/no/where", &words("find open")), None);
        assert_eq!(daemon_target("/no/where", &words("open")), Some(Ok("/api/daemon/open?cwd=%2Fno%2Fwhere".into())));
        assert_eq!(daemon_target("/no/where", &words("add sub")), Some(Ok("/api/daemon/add?path=%2Fno%2Fwhere%2Fsub".into())));
        assert_eq!(daemon_target("/no/where", &words("remove /gone")), Some(Ok("/api/daemon/remove?path=%2Fgone".into())));
        for bad in ["open x", "add", "remove a b"] {
            assert!(matches!(daemon_target("/no/where", &words(bad)), Some(Err(_))), "{bad}");
        }
        assert_eq!(daemon_said("open", 200, br#"{"url":"http://127.0.0.1:1/p?key=k"}"#), Ok("http://127.0.0.1:1/p?key=k".into()));
        assert_eq!(daemon_said("add", 200, br#"{"project":"p","root":"/r"}"#), Ok("등록: p (/r)".into()));
        assert_eq!(daemon_said("remove", 404, br#"{"error":"unknown_project"}"#), Err("unknown_project".into()));
    }

    #[test]
    fn client_language_is_english_unless_asked() {
        assert_eq!((client_lang(None), client_lang(Some("ko")), client_lang(Some("fr")), client_lang(Some(""))), (Lang::En, Lang::Ko, Lang::En, Lang::En));
    }

    #[test]
    fn query_encodes_paths_korean_and_flags() {
        let q = query("/proj/a b", &["find".into(), "판정 실행".into(), "--repo".into(), "a&b=c".into()]);
        assert_eq!(
            q,
            "cwd=%2Fproj%2Fa%20b&a=find&a=%ED%8C%90%EC%A0%95%20%EC%8B%A4%ED%96%89&a=--repo&a=a%26b%3Dc"
        );
    }

    #[test]
    fn screen_text_is_plain_unless_json() {
        let hostile = "app/\u{1b}]0;title\u{7}x\u{202e}.py\nnext line\there";
        let words = |text: &str| text.split_whitespace().map(String::from).collect::<Vec<_>>();
        let got = String::from_utf8(for_screen(&words("find x"), hostile.as_bytes())).expect("UTF-8");
        assert_eq!(got, "app/\\u{1b}]0;title\\u{7}x\\u{202e}.py\nnext line\there");
        // 기계용 출력은 그대로
        assert_eq!(for_screen(&words("find x --json"), hostile.as_bytes()), hostile.as_bytes());
        // UTF-8 이 아닌 바이트도 터미널 제어로 새지 않는다
        assert_eq!(for_screen(&words("find x"), b"a\x1b[0m\xff"), "a\\u{1b}[0m\u{fffd}".as_bytes());
    }

    #[test]
    fn parse_response_reads_status_exit_and_body() {
        let raw = b"HTTP/1.0 200 OK\r\nContent-Type: text/plain\r\nx-exit-code: 2\r\n\r\nhello\n";
        assert_eq!(parse_response(raw), Some((200, 2, &b"hello\n"[..])));
        let no_exit = b"HTTP/1.0 404 Not Found\r\n\r\n{}";
        assert_eq!(parse_response(no_exit), Some((404, 1, &b"{}"[..])));
        assert_eq!(parse_response(b"garbage"), None);
    }
}
