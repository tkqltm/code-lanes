//! 새 띄우기의 받기 — 유닉스 소켓(명령 · MCP)과 127.0.0.1(화면)을 함께 받는다. 한 사용자에 하나만 뜬다.
//!
//! 뜨는 차례: 캐시의 daemon.lock 을 잠근다(못 잡으면 이미 떠 있는 것) → 소켓 · 화면 포트를 연다 → 발견 파일(daemon.json)
//! → 등록부(모두 Parked — 뜰 때 미리 짓지 않는다). 잠금을 쥔 쪽만 남은 소켓 파일을 지우므로 산 것 · 죽은 것을 따로 보지 않는다.
//! 줄기: 받기 하나(소켓 · 포트 · 깨움을 poll 로 함께 본다), 연결마다 하나, 생애 하나(끄라는 말 · 신호 · 놀기를 보고 내린다).
//! 프로젝트는 그 프로젝트를 물을 때 올린다(activate). 판정은 전역 목록(maps::repos)이 아니라 등록부로 한다.
//!
//! 두 문: 소켓은 폴더 권한(0700)이 지키고 모든 길을 받는다(MCP 물음 `/api/ask` · 훅 `/api/hook` 은 여기만). 화면(TCP)은 Host → Origin → 열쇠를 먼저 보고(stream 도),
//! 읽는 길과 web/ 파일만 받는다. 열쇠는 `/api/daemon/open` 이 준 주소로 한 번 들어오면 쿠키가 된다.

use super::{activate, hold, remove, reread, wait_answerable, wait_ready, Config, Core};
use crate::http::{self, Request, Response};
use crate::i18n::{self, tr, trf, Lang};
use crate::registry::{self, Kind, Project, Refusal, State};
use crate::answer::{Ctx, Status};
use crate::index::View;
use crate::{answer, gate, maps, trace};
use serde_json::{json, Value};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// 소켓 규약 판 — 명령 쪽이 맞춰 본다
pub const PROTO: u32 = 2;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 유닉스 소켓 길의 윗선(sockaddr_un)
const SOCKET_MAX: usize = 107;
const LEASES_MAX: usize = 16;
/// 두 문이 함께 받는 자료 길(그 밖에 /api/trace/*). `/api/cli` · `/api/daemon/*` 은 소켓만, 그 밖의 /api/ 는 새 방식에 없다.
const READ: [&str; 11] = ["/api/map", "/api/node", "/api/repos", "/api/servers", "/api/nav", "/api/symbols", "/api/files", "/api/locate", "/api/xref", "/api/impact", "/api/branches"];
/// 요청을 읽고 답을 쓰는 시간 윗선(한 번마다. 요청 머리는 Config::head_timeout 이 전체에 건다)
const IO_LIMIT: Duration = Duration::from_secs(30);
/// 윗선을 넘은 연결에 503 을 돌려줄 때 머리를 기다리는 전체 윗선
const TURN_AWAY_LIMIT: Duration = Duration::from_millis(500);
/// 503 을 기다리는 줄의 길이 — 넘치면 답 없이 닫는다
const TURN_AWAY_QUEUE: usize = 16;
/// 찾기 명령이 짓기를 기다리는 윗선(명령의 읽기 윗선 70초보다 짧게)
const CLI_WAIT: Duration = Duration::from_secs(60);
/// 내릴 때 감시가 멈추기를 기다리는 윗선
const STOP_LIMIT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum StartError {
    AlreadyRunning,
    Other(String),
}

/// 어느 문으로 왔나 — 소켓은 폴더 권한이 지키고, TCP 는 화면(읽기)만이다
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Plane {
    Socket,
    Tcp,
}

/// SIGTERM · SIGINT 를 받았다(main 의 daemon 갈래가 건다)
static CAUGHT: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    CAUGHT.store(true, Ordering::SeqCst);
}

/// 끄라는 신호를 받으면 생애 줄기가 정리하고 끝낸다 — 따로 묶어 띄운 읽개가 남지 않게. 두 번째 신호는 곧바로 죽인다.
/// 잡는 신호는 자식 프로세스(읽개 · git)에서 저절로 기본값으로 돌아간다.
pub fn catch_signals() {
    for signal in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: 처리기는 원자 값 하나만 쓴다. sigaction 은 0 으로 채운 것이 올바른 시작값이다.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(signal, &action, std::ptr::null_mut());
        }
    }
}

struct Server {
    core: Arc<Core>,
    /// hello 와 daemon.json 에 내는 것
    info: Value,
    port: u16,
    /// 화면 열쇠
    key: String,
    quit: Mutex<bool>,
    bell: Condvar,
    /// 문마다(Plane 차례) 지금 연결 수(빌림은 빼고)
    conns: [AtomicUsize; 2],
    leases: AtomicUsize,
    streams: AtomicUsize,
    /// hello 아닌 마지막 요청
    asked: Mutex<Instant>,
    /// 놀기 시간이 지난 뒤 끝낼지 판정한 수
    verdicts: AtomicUsize,
    /// `code-lanes map` 의 답을 만들려고 짓기 자리를 쥔 프로젝트
    refining: Mutex<Option<String>>,
}

/// 센 것 하나 — 버리면 줄인다(panic 이나 일찍 돌아가는 길에서도)
struct Count<'a>(&'a AtomicUsize);

impl<'a> Count<'a> {
    /// (늘린 뒤의 수, 손잡이)
    fn one(n: &'a AtomicUsize) -> (usize, Count<'a>) {
        (n.fetch_add(1, Ordering::SeqCst) + 1, Count(n))
    }
}

impl Drop for Count<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// 연결 한 자리 — 버리면 비운다
struct Slot(Arc<Server>, Plane);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.conns[self.1 as usize].fetch_sub(1, Ordering::SeqCst);
    }
}

trait Conn: Read + Write + Send + 'static {
    /// 막히는 읽기 · 쓰기로 두고 시간 윗선을 건다
    fn limits(&self, read: Option<Duration>, write: Option<Duration>) -> std::io::Result<()>;
}

macro_rules! conn {
    ($($t:ty),*) => {$(
        impl Conn for $t {
            fn limits(&self, read: Option<Duration>, write: Option<Duration>) -> std::io::Result<()> {
                self.set_nonblocking(false)?;
                self.set_read_timeout(read)?;
                self.set_write_timeout(write)
            }
        }
    )*};
}
conn!(UnixStream, TcpStream);

/// 읽을 때마다 남은 시간만 기다린다 — 한 바이트씩 흘려 보내도 전체가 end 를 넘지 못한다
struct Until<'a, S: Conn + ?Sized> {
    sock: &'a mut S,
    end: Instant,
}

impl<S: Conn + ?Sized> Read for Until<'_, S> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        self.sock.limits(Some(left), Some(IO_LIMIT))?;
        self.sock.read(buf)
    }
}

/// 요청 머리를 limit 안에 다 받는다. 아니면 None.
fn read_head_within<S: Conn + ?Sized>(sock: &mut S, limit: Duration) -> Option<String> {
    http::read_head(&mut Until { sock, end: Instant::now() + limit })
}

/// 받은 요청으로 할 일 — 답을 보내거나, 연결을 열어 두거나
enum Action {
    Send(Response),
    /// 답을 보낸 뒤 끈다
    Quit(Response),
    Lease,
    Stream(Option<Arc<Project>>),
}

fn send(status: u16, value: Value) -> Action {
    Action::Send(Response::json(status, &value))
}

fn refuse(status: u16, code: &str) -> Action {
    Action::Send(Response::error(status, code))
}

fn refused(why: &Refusal) -> Action {
    let status = match why {
        Refusal::HomeDir | Refusal::FilesystemRoot | Refusal::NotOwned => 403,
        Refusal::Io(_) => 500,
        _ => 400,
    };
    refuse(status, why.code())
}

fn state_name(state: &State) -> &'static str {
    match state {
        State::Queued => "queued",
        State::Building => "building",
        State::Ready => "ready",
        State::Parked => "parked",
        State::Failed { .. } => "failed",
    }
}

impl Server {
    fn quit(&self) {
        *hold(&self.quit) = true;
        self.bell.notify_all();
    }

    /// 빌림 · 열린 stream · 짓기가 없고 hello 아닌 요청이 idle_exit 동안 없었다
    fn idle(&self) -> bool {
        if hold(&self.asked).elapsed() < self.core.cfg.idle_exit {
            return false;
        }
        self.verdicts.fetch_add(1, Ordering::SeqCst);
        self.leases.load(Ordering::SeqCst) == 0 && self.streams.load(Ordering::SeqCst) == 0 && !self.core.building()
    }

    /// 화면 문 검사 — Host → Origin → 열쇠. 막거나(403 · 401) 열쇠 주소를 쿠키로 바꾸면(302) 그 답, 지나가면 None.
    fn door(&self, head: &str, req: &Request) -> Option<Response> {
        let mut hosts = http::headers(head, "host");
        let host = hosts.next();
        if !gate::host_ok(host) || hosts.next().is_some() {
            return Some(Response::error(403, "foreign_host"));
        }
        let mut origins = http::headers(head, "origin");
        let origin = origins.next();
        if !gate::origin_ok(origin, host.unwrap_or_default()) || origins.next().is_some() {
            return Some(Response::error(403, "cross_origin"));
        }
        if gate::key_eq(req.arg("key"), &self.key) {
            return Some(self.welcome(head));
        }
        let name = format!("code_lanes_key_{}", self.port);
        let mut cookies = http::headers(head, "cookie").flat_map(|line| line.split(';')).filter_map(|one| one.trim().split_once('='));
        let known = cookies.any(|(k, v)| k == name && gate::key_eq(v, &self.key));
        (!known).then(|| Response { status: 401, ctype: "text/plain; charset=utf-8", extra: Vec::new(), body: b"open this screen with: code-lanes open".to_vec() })
    }

    /// 열쇠가 든 주소 → 열쇠를 쿠키에 담고 열쇠 뺀 같은 주소로
    fn welcome(&self, head: &str) -> Response {
        let target = head.lines().next().and_then(|l| l.split(' ').nth(1)).unwrap_or("/");
        // 제어 문자는 빗금을 걷기 **앞에** 뺀다 — 뒤에 빼면 `/<탭>/곳` 이 빗금 둘로 붙어 다른 곳으로 보내는 주소가 된다
        let target: String = target.split('#').next().unwrap_or("").chars().filter(|c| !c.is_control()).collect();
        let (path, query) = target.split_once('?').unwrap_or((&target, ""));
        // 앞의 겹친 빗금(역빗금)은 브라우저가 다른 곳으로 읽는다
        let mut to = format!("/{}", path.trim_start_matches(['/', '\\']));
        let rest: Vec<&str> = query.split('&').filter(|pair| !pair.is_empty() && http::unquote(pair.split_once('=').map_or(*pair, |(k, _)| k), true) != "key").collect();
        if !rest.is_empty() {
            to = format!("{to}?{}", rest.join("&"));
        }
        let cookie = format!("code_lanes_key_{}={}; Path=/; HttpOnly; SameSite=Strict", self.port, self.key);
        Response { status: 302, ctype: "text/plain; charset=utf-8", extra: vec![("Location", to), ("Set-Cookie", cookie)], body: Vec::new() }
    }

    fn route(&self, plane: Plane, req: &Request) -> Action {
        if req.method != "GET" {
            return refuse(501, "unsupported_method");
        }
        let path = req.path.as_str();
        if path != "/api/daemon/hello" {
            *hold(&self.asked) = Instant::now();
        }
        if let Some(command) = path.strip_prefix("/api/daemon/") {
            return match plane {
                Plane::Socket => self.command(command, req),
                Plane::Tcp => refuse(404, "not_found"),
            };
        }
        match path {
            "/api/repos" => self.repos(),
            "/api/cli" if plane == Plane::Socket => Action::Send(self.cli(req)),
            "/api/ask" if plane == Plane::Socket => Action::Send(self.ask(req)),
            "/api/hook" if plane == Plane::Socket => Action::Send(self.hook(req)),
            _ if READ.contains(&path) || path.starts_with("/api/trace/") => self.api(req),
            _ if path.starts_with("/api/") => refuse(404, "not_found"),
            _ => Action::Send(self.screen(path)),
        }
    }

    /// 지도 · 색인 · 실시간 길 — repo 가 있으면 등록된 것만, 물으면 올린다
    fn api(&self, req: &Request) -> Action {
        let app = &self.core.app;
        let (path, repo) = (req.path.as_str(), req.arg("repo"));
        let (stream, traced) = (path == "/api/trace/stream", path.starts_with("/api/trace/"));
        let project = match repo {
            "" => None,
            id => {
                let Some(p) = self.core.registry.get(id) else { return refuse(400, "unknown_repo") };
                let asked = req.args("path").into_iter().map(|a| a.trim().strip_prefix("./").unwrap_or(a.trim()));
                if asked.filter(|a| !a.is_empty()).any(|a| gate::safe_rel(&p.root, a).is_err()) {
                    return refuse(400, "path_outside_project");
                }
                activate(&self.core, &p);
                Some(p)
            }
        };
        if stream {
            return Action::Stream(project);
        }
        if traced {
            return Action::Send(app.trace_view(req));
        }
        match project.filter(|_| path != "/api/servers") {
            // 아직 지도가 없다 — 짓는 중이거나 실패
            Some(p) if !maps::repos().contains(&repo) => self.building(&p),
            _ => Action::Send(answer(app, req)),
        }
    }

    /// 찾기 명령 — 부른 폴더의 프로젝트를(처음이면 등록하고) 올려, 지도가 나오면 그 프로젝트에 묻는다
    fn cli(&self, req: &Request) -> Response {
        let core = &self.core;
        // 부른 쪽이 언어를 보냈으면(`code-lanes` 의 CODE_LANES_LANG) 그것, 아니면 이 서버의 기본
        let lang = Lang::parse(req.arg("lang")).unwrap_or(core.cfg.lang);
        let refuse = |why: &str| crate::cli_reply(1, format!("code-lanes: {why}\n"));
        let p = match core.registry.ensure(Path::new(req.arg("cwd"))) {
            Ok(p) => p,
            Err(why) => return refuse(why.code()),
        };
        activate(core, &p);
        let state = wait_ready(core, &p.id, CLI_WAIT);
        if let State::Failed { why, .. } = &state {
            // 짓기 오류는 한국어로 지은 자료 — 사람에게 보일 때 이 물음의 언어로
            return refuse(&i18n::with(lang, || i18n::show(why)));
        }
        match maps::repos().iter().copied().find(|id| *id == p.id) {
            Some(id) if state == State::Ready => core.app.cli(req, Some((id, p.root.clone())), lang),
            _ => refuse(&i18n::with(lang, || trf("지도를 짓는 중({}초) — 잠시 뒤 다시", &[&core.elapsed(&p.id)]))),
        }
    }

    /// MCP 도구 하나의 물음 — 답은 {"text","data","is_error"}
    fn ask(&self, req: &Request) -> Response {
        let clock = Instant::now();
        let tool = req.arg("tool");
        answer::laps::begin();
        let got = self.answered(req.arg("cwd"), tool, req.arg("args"));
        // 재는 틀이 읽는다(계획 T13)
        if std::env::var_os("CODE_LANES_TIMING").is_some() {
            let tool = answer::TOOLS.iter().find(|t| **t == tool).map_or("?", |t| *t);
            eprintln!("ask {tool} {}", clock.elapsed().as_micros());
            if let Some(stages) = answer::laps::end() {
                eprintln!("askphase {tool} {stages}");
            }
        }
        // 글 · 구조 자료를 옮겨 담는다(json! 은 복사한다) — 키 차례는 같다
        let mut body = serde_json::Map::new();
        body.insert("text".into(), Value::String(got.text));
        body.insert("data".into(), got.data);
        body.insert("is_error".into(), Value::Bool(got.is_error));
        Response::json(200, &Value::Object(body))
    }

    /// 프로젝트(args.project 가 `/` 로 시작하면 그 폴더, 다른 글이면 등록 id, 없으면 부른 폴더)를 올리고, 첫 지도를
    /// ask_wait 까지 기다려(글자 찾기는 안 기다림) 그때의 상태로 답한다.
    fn answered(&self, cwd: &str, tool: &str, args: &str) -> answer::Answer {
        let args = match serde_json::from_str::<Value>(if args.is_empty() { "{}" } else { args }) {
            Ok(Value::Object(args)) => args,
            _ => return answer::error("invalid_argument", "args must be a JSON object"),
        };
        answer::laps::mark("parsed");
        let core = &self.core;
        let at = |dir: &str| core.registry.ensure(Path::new(dir)).map_err(|why| answer::refused(&why, dir));
        let found = match args.get("project").and_then(Value::as_str).map(str::trim).filter(|p| !p.is_empty()) {
            Some(dir) if dir.starts_with('/') => at(dir),
            Some(id) => core.registry.get(id).ok_or_else(|| answer::unknown_project(id)),
            None => at(cwd),
        };
        let p = match found {
            Ok(p) => p,
            Err(refusal) => return refusal,
        };
        answer::laps::mark("ensured");
        activate(core, &p);
        let got = self.looked(&p, tool, &args);
        // 새로 뜬 서버는 남겨 둔 지도로 먼저 답한다 — 그 뒤에 생긴 것은 거기 없으니, 못 찾았으면 다 읽기를 기다려 한 번 더 본다
        let missed = got.data["error"] == "unknown_symbol" || got.data["total"] == 0;
        if tool != "search" && missed && got.data["status"] == "stale" && reread(core, &p, core.cfg.ask_wait) {
            return self.looked(&p, tool, &args);
        }
        got
    }

    /// 지금 있는 지도로(첫 지도는 기다려) 한 번 답한다
    fn looked(&self, p: &Arc<Project>, tool: &str, args: &serde_json::Map<String, Value>) -> answer::Answer {
        let core = &self.core;
        let search = tool == "search";
        if !search {
            // 첫 지도를 기다리되, 타입 엔진을 기다리는 동안의 임시 답이 나오면 거기서 답한다(두 빠르기)
            wait_answerable(core, &p.id, core.cfg.ask_wait);
        }
        answer::laps::mark("ready");
        let state = hold(&p.state).clone();
        let app = &core.app;
        // 임시 지도 · 색인은 진짜 지도가 아직 없을 때만(Ready · Failed 는 진짜 것으로)
        let prov = if matches!(state, State::Ready | State::Failed { .. }) { None } else { core.provisional(&p.id) };
        let (conf, map, idx) = match &prov {
            Some(pv) => {
                let map = pv.maps.get(&pv.sid);
                let idx = map.as_ref().and_then(|_| pv.indexes.get(&pv.sid));
                (Some(pv.conf.clone()), map, idx)
            }
            None => {
                let conf = app.conf(&p.id).filter(|_| maps::repos().contains(&p.id.as_str()));
                let map = conf.as_ref().and_then(|_| app.maps.get(&p.id));
                let idx = map.as_ref().and_then(|_| app.indexes.get(&p.id));
                (conf, map, idx)
            }
        };
        let view = match (&map, &conf, &idx) {
            (Some(map), Some(conf), Some(idx)) => Some(View { map, conf, idx, branches: None }),
            _ => None,
        };
        let log = core.cfg.cache_dir.join("daemon.log");
        let status = match (view.is_some(), &state) {
            (false, State::Failed { why, .. }) if !search => return answer::build_failed(why, &log),
            (_, State::Failed { why, .. }) => Status::Stale(why.clone()),
            // 다 됐다는데 지도 · 색인을 못 읽는 것 — 기다려도 안 나온다
            (false, State::Ready) => Status::Stale("the map could not be read".into()),
            (false, _) => Status::Building { state: state_name(&state), elapsed_s: core.elapsed(&p.id) },
            (true, _) if prov.is_some() => Status::Provisional,
            (true, _) if core.unverified(&p.id) => Status::Stale("re-reading".into()),
            (true, _) => Status::Fresh,
        };
        answer::laps::mark("viewed");
        let commit = map.as_ref().and_then(|m| m.payload["graph_commit"].as_str()).unwrap_or("");
        let warnings: Vec<String> = core.warning(&p.id).into_iter().collect();
        // 파일을 다 읽어야 해서 길을 쓰는 물음에만
        let routes = idx.as_ref().filter(|_| view.is_some() && matches!(tool, "routes" | "trace")).and_then(|idx| core.routes(p, idx));
        let cx = Ctx { id: &p.id, root: &p.root, commit, status: &status, view: view.as_ref(), routes: routes.as_deref(), log: &log, warnings: &warnings };
        let got = answer::call(&cx, tool, args);
        if tool == "impact" && !got.is_error {
            poke_edit(p, args);
        }
        got
    }

    /// 훅의 물음 — 기다리지 않는다. ready 는 색인이 메모리에 있어 답했다는 것(엄격 훅은 이때만 막는다)
    fn hook(&self, req: &Request) -> Response {
        let got = self.hint(req.arg("cwd"), req.arg("kind"), req.arg("q"));
        let ready = got.is_some();
        Response::json(200, &json!({ "text": got.unwrap_or_default(), "ready": ready }))
    }

    /// cwd 의 프로젝트가 올라와 색인이 메모리에 있을 때만 답한다. 내려 둔 것은 뒤에서 올린다(등록은 하지 않는다)
    fn hint(&self, cwd: &str, kind: &str, q: &str) -> Option<String> {
        let core = &self.core;
        let (id, _) = core.registry.resolve(Path::new(cwd))?;
        let p = core.registry.get(&id)?;
        if let Some(idx) = core.app.indexes.peek(&id).filter(|_| maps::repos().contains(&id.as_str())) {
            core.registry.touch(&p, registry::now());
            return Some(answer::hook(&idx, &p.root, kind, q));
        }
        let core = core.clone();
        std::thread::spawn(move || activate(&core, &p));
        None
    }

    fn building(&self, p: &Project) -> Action {
        let state = hold(&p.state).clone();
        let mut body = json!({"error": "building", "state": state_name(&state)});
        if let State::Failed { why, .. } = state {
            body["why"] = json!(why);
        }
        body["elapsed_s"] = json!(self.core.elapsed(&p.id));
        send(503, body)
    }

    fn repos(&self) -> Action {
        let ids: Vec<String> = self.core.registry.list().iter().map(|p| p.id.clone()).collect();
        let loaded: Vec<&String> = ids.iter().filter(|id| maps::repos().contains(&id.as_str())).collect();
        send(200, json!({"repos": ids, "loaded": loaded}))
    }

    /// 화면 파일 — `/<등록 id>/…` 는 그 프로젝트를 올리고 같은 web/ 파일을 준다
    fn screen(&self, path: &str) -> Response {
        let raw = path.trim_start_matches('/');
        let (first, rest) = raw.split_once('/').unwrap_or((raw, ""));
        match self.core.registry.get(first) {
            Some(p) => {
                activate(&self.core, &p);
                self.core.app.file(&format!("/{rest}"))
            }
            None => self.core.app.file(path),
        }
    }

    /// 등록(add · open)의 뒷일 — 올리고 답을 만든다
    fn registered(&self, got: Result<Arc<Project>, Refusal>, reply: impl FnOnce(&Project) -> Value) -> Action {
        match got {
            Ok(p) => {
                activate(&self.core, &p);
                send(200, reply(&p))
            }
            Err(why) => refused(&why),
        }
    }

    /// `code-lanes map brief` · `check` — 설치한 사람의 AI 가 자동 초안을 다듬는 길. 지도가 아직이거나 다시 읽는 중이면 503 building(부른 쪽이 다시 묻는다)
    fn refine(&self, p: &Arc<Project>, what: &str) -> Action {
        let core = &self.core;
        let done = |text: String, pass: bool| send(200, json!({"ok": true, "project": p.id, "text": text, "pass": pass}));
        let failed = |why: &str| send(500, json!({"error": i18n::with(Lang::En, || i18n::show(why))}));
        if !matches!(what, "brief" | "check") {
            return refuse(400, "bad_request");
        }
        activate(core, p);
        // 규칙 파일이 없거나 틀렸으면 지도를 기다릴 것 없이 바로 말한다
        let conf = match (what, super::hand_now(p)) {
            ("check", None) => return done(format!("{} does not exist yet: run `code-lanes map brief` to see how to write it", super::HAND_FILE), false),
            ("check", Some(Err(why))) => return done(why, false),
            ("check", Some(Ok(conf))) => Some(conf),
            _ => None,
        };
        let cache = &core.cfg.cache_dir;
        let end = Instant::now() + CLI_WAIT;
        loop {
            match wait_ready(core, &p.id, end.saturating_duration_since(Instant::now())) {
                // 서버를 새로 띄운 뒤 남겨 둔 지도를 올렸지만 아직 파일을 다시 읽는 중이면 옛 파일 목록으로 답하게 된다
                State::Ready if !core.unverified(&p.id) => break,
                // 앞서 실패했어도(고치기 전 규칙 따위) 그래프가 있으면 지금 파일로 다시 본다
                State::Failed { why, .. } if !cache.join(&p.id).join("graph-out/graph.json").is_file() => return failed(&why),
                State::Failed { .. } => break,
                _ if Instant::now() >= end => return refuse(503, "building"),
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
        // 큰 저장소에서 그래프를 통째로 읽는 일이라 짓기 자리에서 하나씩 한다 — 겹쳐 물으면 메모리가 그만큼 곱해진다
        let turn = loop {
            match crate::build::BUILD_SLOT.try_lock() {
                Ok(turn) => break turn,
                Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) if Instant::now() >= end => return refuse(503, "building"),
                Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        *hold(&self.refining) = Some(p.id.clone());
        let got = match conf {
            Some(conf) => crate::handmap::hand_check(cache, &p.id, &conf),
            None => crate::handmap::hand_brief(cache, &p.id).map(|text| (text, true)),
        };
        *hold(&self.refining) = None;
        drop(turn);
        match got {
            Ok((text, pass)) => done(text, pass),
            Err(why) => failed(&why),
        }
    }

    /// `code-lanes map` 이 기다리는 동안 무엇을 하고 있나 — 기다리지 않고 답한다. 짓기 자리는 한 번에 하나라 남의 지도를 기다릴 때가 있다
    fn doing(&self, p: &Project) -> &'static str {
        let state = hold(&p.state).clone();
        let mine = hold(&self.refining).as_ref() == Some(&p.id);
        let others = !mine && matches!(crate::build::BUILD_SLOT.try_lock(), Err(std::sync::TryLockError::WouldBlock));
        match state {
            State::Building => "reading",
            State::Ready if self.core.unverified(&p.id) => "reading",
            _ if others => "waiting",
            State::Queued => "reading",
            _ => "working",
        }
    }

    /// 소켓에만 있는 길
    fn command(&self, command: &str, req: &Request) -> Action {
        let core = &self.core;
        let pid = std::process::id();
        match command {
            "hello" => {
                let mut got = self.info.clone();
                got["ok"] = json!(true);
                got["registry"] = json!(if core.registry.readonly() { "readonly" } else { "ok" });
                send(200, got)
            }
            "lease" => Action::Lease,
            "shutdown" => Action::Quit(Response::json(200, &json!({"ok": true, "pid": pid}))),
            "add" => self.registered(core.registry.add(Path::new(req.arg("path"))), |p| json!({"ok": true, "project": p.id, "root": p.root})),
            "open" => self.registered(core.registry.ensure(Path::new(req.arg("cwd"))), |p| json!({"ok": true, "project": p.id, "url": format!("http://127.0.0.1:{}/{}?key={}", self.port, p.id, self.key)})),
            "map" => match core.registry.ensure(Path::new(req.arg("cwd"))) {
                Ok(p) if req.arg("do") == "state" => send(200, json!({"ok": true, "doing": self.doing(&p)})),
                Ok(p) => self.refine(&p, req.arg("do")),
                Err(why) => refused(&why),
            },
            "remove" => {
                let id = match req.arg("project") {
                    "" => core.registry.resolve(Path::new(req.arg("path"))).map(|(id, _)| id),
                    id => Some(id.to_string()),
                };
                match id.filter(|id| remove(core, id)) {
                    Some(id) => send(200, json!({"ok": true, "project": id})),
                    None => refuse(404, "unknown_project"),
                }
            }
            "projects" => {
                let all: Vec<Value> = core
                    .registry
                    .list()
                    .iter()
                    .map(|p| {
                        let mut one = json!({"id": p.id, "root": p.root, "kind": if p.kind == Kind::Git { "git" } else { "dir" }, "state": state_name(&hold(&p.state))});
                        if let Some(w) = core.warning(&p.id) {
                            one["warning"] = json!(w);
                        }
                        one
                    })
                    .collect();
                send(200, json!({"ok": true, "projects": all}))
            }
            _ => refuse(404, "not_found"),
        }
    }

    /// 빌림 — 답 한 줄 뒤 연결을 열어 두고, 끊기면 놓는다. 쥐고 있는 동안은 놀기 종료를 안 한다.
    fn lease(&self, mut sock: impl Conn) {
        let (n, _held) = Count::one(&self.leases);
        if n > LEASES_MAX {
            let _ = http::write(&mut sock, &Response::error(503, "too_many_leases"));
            return;
        }
        let reply = format!("HTTP/1.0 200 OK\r\nServer: code-lanes\r\nContent-Type: {}\r\nCache-Control: no-store\r\n\r\n{}\n", http::JSON, json!({"ok": true, "leases": n}));
        if sock.write_all(reply.as_bytes()).is_err() || sock.limits(None, Some(IO_LIMIT)).is_err() {
            return;
        }
        let mut buf = [0u8; 256];
        loop {
            match sock.read(&mut buf) {
                Ok(0) => return,
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    }

    /// 실시간 길 — 열려 있는 동안 그 프로젝트는 쓰는 중으로 친다(안 그러면 화면을 보는데 15분 뒤 내려간다)
    fn stream(&self, req: &Request, head: &str, sock: &mut impl Write, project: Option<Arc<Project>>) {
        let (_, _held) = Count::one(&self.streams);
        self.core.app.follow(req, head, sock, &mut || {
            if let Some(p) = &project {
                self.core.registry.touch(p, registry::now());
            }
        });
    }
}

fn serve(slot: Slot, mut sock: impl Conn) {
    let (server, plane) = (slot.0.clone(), slot.1);
    let Some(head) = read_head_within(&mut sock, server.core.cfg.head_timeout) else { return };
    if sock.limits(Some(IO_LIMIT), Some(IO_LIMIT)).is_err() {
        return;
    }
    let Some(req) = Request::parse(&head) else { return };
    // 어느 길에서 panic 해도 그 연결만 500
    let act = || match (plane == Plane::Tcp).then(|| server.door(&head, &req)).flatten() {
        Some(reply) => Action::Send(reply),
        None => server.route(plane, &req),
    };
    let action = std::panic::catch_unwind(std::panic::AssertUnwindSafe(act)).unwrap_or_else(|_| refuse(500, "internal_error"));
    match action {
        Action::Send(reply) => {
            let _ = http::write(&mut sock, &reply);
        }
        Action::Quit(reply) => {
            let _ = http::write(&mut sock, &reply);
            drop(sock);
            server.quit();
        }
        Action::Lease => {
            drop(slot); // 빌림은 따로 센다
            server.lease(sock);
        }
        Action::Stream(project) => server.stream(&req, &head, &mut sock, project),
    }
}

/// 윗선을 넘은 연결 — 연결마다 줄기를 안 만들고 거절 줄기 하나가 503 을 보낸다. 요청을 안 읽고 닫으면 답 대신
/// 끊김(RST)이 가므로 머리를 잠깐 읽는다. 받기 줄기는 여기서 아무것도 읽지 않는다.
fn turn_away(mut sock: Box<dyn Conn>) {
    let _ = read_head_within(&mut *sock, TURN_AWAY_LIMIT);
    if sock.limits(Some(TURN_AWAY_LIMIT), Some(Duration::from_secs(1))).is_ok() {
        let _ = http::write(&mut sock, &Response::error(503, "too_many_connections"));
    }
}

fn take(server: &Arc<Server>, plane: Plane, extra: &SyncSender<Box<dyn Conn>>, got: std::io::Result<impl Conn>) {
    match got {
        Ok(sock) => {
            let n = server.conns[plane as usize].fetch_add(1, Ordering::SeqCst) + 1;
            let slot = Slot(server.clone(), plane);
            if n > server.core.cfg.max_conns {
                let _ = extra.try_send(Box::new(sock)); // 줄이 차 있으면 답 없이 닫는다
                return;
            }
            if let Err(e) = std::thread::Builder::new().spawn(move || serve(slot, sock)) {
                eprintln!("{}", trf("code-lanesd: 연결 줄기를 못 만듦: {}", &[&e]));
            }
        }
        Err(e) if e.kind() == ErrorKind::WouldBlock => {}
        Err(e) => {
            eprintln!("{}", trf("code-lanesd: 연결을 못 받음: {}", &[&e]));
            std::thread::sleep(Duration::from_millis(100)); // 파일 손잡이가 바닥난 때 바쁘게 돌지 않게
        }
    }
}

/// wake 에 무엇이 오면 돌아온다(소켓 · 포트가 닫힌다)
fn accept(server: Arc<Server>, unix: UnixListener, tcp: TcpListener, wake: UnixStream) {
    let (extra, waiting) = std::sync::mpsc::sync_channel::<Box<dyn Conn>>(TURN_AWAY_QUEUE);
    std::thread::spawn(move || waiting.into_iter().for_each(turn_away)); // 받기가 끝나면 줄이 닫혀 함께 끝난다
    loop {
        let mut fds = [unix.as_raw_fd(), tcp.as_raw_fd(), wake.as_raw_fd()].map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
        // SAFETY: fds 는 길이를 함께 넘기는 배열이고 poll 은 그 안만 쓴다
        if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) } < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == ErrorKind::Interrupted {
                continue;
            }
            eprintln!("{}", trf("code-lanesd: 받기를 못 기다림: {}", &[&e]));
            return server.quit();
        }
        if fds[2].revents != 0 {
            return;
        }
        if fds[0].revents != 0 {
            take(&server, Plane::Socket, &extra, unix.accept().map(|(s, _)| s));
        }
        if fds[1].revents != 0 {
            take(&server, Plane::Tcp, &extra, tcp.accept().map(|(s, _)| s));
        }
    }
}

/// 훅(`code-lanes-hook trace --managed`)이 적는 사건 파일을 따라 읽는다 — 파일은 나중에 생겨도 된다. 내리라는 말이 오면 끝난다.
fn follow_events(server: &Arc<Server>) {
    let (app, watching) = (server.core.app.clone(), Arc::downgrade(server));
    let events = server.core.cfg.cache_dir.join("trace").join("events.jsonl");
    std::thread::spawn(move || {
        let tail = Mutex::new(trace::Tail::new(&events.to_string_lossy()));
        while watching.upgrade().is_some_and(|server| !*hold(&server.quit)) {
            crate::survive(&tr("사건 읽기"), || app.trace.poll(app.as_ref(), &tail));
            std::thread::sleep(trace::POLL);
        }
    });
}

/// 끄라는 말 · 신호 · 놀기를 기다렸다가 내린다: 받기를 닫고 → 감시를 멈추고 → 소켓 · 발견 파일을 지우고 → 잠금을 놓는다.
fn live(server: Arc<Server>, accepting: JoinHandle<()>, mut wake: UnixStream, files: [PathBuf; 2], lock: std::fs::File) {
    loop {
        let quit = server.bell.wait_timeout_while(hold(&server.quit), server.core.cfg.tick, |q| !*q).map(|(q, _)| *q).unwrap_or(true);
        if quit || CAUGHT.load(Ordering::SeqCst) || server.idle() {
            break;
        }
    }
    let _ = wake.write_all(b"x");
    let _ = accepting.join();
    let (done, stopped) = std::sync::mpsc::channel();
    let core = server.core.clone();
    std::thread::spawn(move || {
        core.shutdown();
        let _ = done.send(());
    });
    if stopped.recv_timeout(STOP_LIMIT).is_err() {
        eprintln!("{}", trf("code-lanesd: 감시가 {}초 안에 안 멈춤", &[&STOP_LIMIT.as_secs()]));
    }
    for file in &files {
        let _ = std::fs::remove_file(file);
    }
    drop(lock);
}

pub struct Handle {
    server: Arc<Server>,
    socket: PathBuf,
    live: Option<JoinHandle<()>>,
}

impl Handle {
    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// 화면 포트(127.0.0.1)
    pub fn port(&self) -> u16 {
        self.server.port
    }

    pub fn stop(&self) {
        self.server.quit();
    }

    /// 다 내려갈 때까지 기다린다
    pub fn wait(mut self) {
        if let Some(t) = self.live.take() {
            let _ = t.join();
        }
    }

    #[cfg(test)]
    fn key(&self) -> String {
        self.server.key.clone()
    }

    #[cfg(test)]
    fn verdicts(&self) -> usize {
        self.server.verdicts.load(Ordering::SeqCst)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.stop();
        if let Some(t) = self.live.take() {
            let _ = t.join();
        }
    }
}

fn failed(what: &Path) -> impl FnOnce(std::io::Error) -> StartError + '_ {
    move |e| StartError::Other(format!("{}: {e}", what.display()))
}

/// 나만 보는 폴더(0700, 주인이 나)
fn private_dir(dir: &Path, euid: u32) -> Result<(), StartError> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(failed(dir))?;
    let found = std::fs::metadata(dir).map_err(failed(dir))?;
    if found.uid() != euid {
        return Err(StartError::Other(format!("{}: owned by another user", dir.display())));
    }
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(failed(dir))
}

/// 실행 파일 판 — `<바뀐 때 ns>:<크기>`. 새로 빌드한 것을 명령 쪽이 가려 낸다.
fn build_id() -> String {
    use std::os::unix::fs::MetadataExt;
    let found = std::env::current_exe().and_then(std::fs::metadata);
    found.map_or_else(|_| "0:0".into(), |m| format!("{}:{}", i128::from(m.mtime()) * 1_000_000_000 + i128::from(m.mtime_nsec()), m.len()))
}

pub fn start(cfg: Config) -> Result<Handle, StartError> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    private_dir(&cfg.cache_dir, cfg.euid)?;
    let lock_path = cfg.cache_dir.join("daemon.lock");
    let lock = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(&lock_path).map_err(failed(&lock_path))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(StartError::AlreadyRunning),
        Err(std::fs::TryLockError::Error(e)) => return Err(failed(&lock_path)(e)),
    }
    let dir = cfg.runtime_dir.as_ref().map_or_else(|| cfg.cache_dir.join("run"), |d| d.join("code-lanes"));
    let socket = dir.join("daemon.sock");
    if socket.as_os_str().len() > SOCKET_MAX {
        return Err(StartError::Other(format!("socket path is longer than {SOCKET_MAX} bytes: {}", socket.display())));
    }
    private_dir(&dir, cfg.euid)?;
    match std::fs::remove_file(&socket) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(failed(&socket)(e)),
        _ => {}
    }
    let unix = UnixListener::bind(&socket).map_err(failed(&socket))?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).map_err(failed(&socket))?;
    let tcp = match TcpListener::bind(("127.0.0.1", cfg.port)) {
        Err(e) if e.kind() == ErrorKind::AddrInUse => {
            eprintln!("{}", trf("code-lanesd: 127.0.0.1:{} 가 차 있어 빈 포트를 쓴다", &[&cfg.port]));
            TcpListener::bind(("127.0.0.1", 0))
        }
        got => got,
    };
    let at = Path::new("127.0.0.1");
    let tcp = tcp.map_err(failed(at))?;
    let port = tcp.local_addr().map_err(failed(at))?.port();
    unix.set_nonblocking(true).map_err(failed(&socket))?;
    tcp.set_nonblocking(true).map_err(failed(at))?;
    let (wake, woken) = UnixStream::pair().map_err(failed(&socket))?;
    let info = json!({"pid": std::process::id(), "port": port, "version": VERSION, "proto": PROTO, "build": build_id(), "socket": socket.to_str()});
    let discovery = cfg.cache_dir.join("daemon.json");
    gate::write_private(&discovery, info.to_string().as_bytes()).map_err(failed(&discovery))?;
    let key = gate::new_key().map_err(failed(Path::new("/dev/urandom")))?;
    let server = Arc::new(Server {
        core: Core::new(cfg),
        info,
        port,
        key,
        quit: Mutex::new(false),
        bell: Condvar::new(),
        conns: Default::default(),
        leases: AtomicUsize::new(0),
        streams: AtomicUsize::new(0),
        asked: Mutex::new(Instant::now()),
        verdicts: AtomicUsize::new(0),
        refining: Mutex::new(None),
    });
    let accepting = {
        let server = server.clone();
        std::thread::spawn(move || accept(server, unix, tcp, woken))
    };
    follow_events(&server);
    let living = {
        let (server, files) = (server.clone(), [socket.clone(), discovery]);
        std::thread::spawn(move || live(server, accepting, wake, files, lock))
    };
    Ok(Handle { server, socket, live: Some(living) })
}

/// `impact` 에 든 파일은 곧 고칠 파일이다 — 감시 줄기가 그 언어의 쉬는 읽개를 미리 띄우게 알린다(`build::Poke`).
/// 저장소 안의 상대 경로만 받고(밖을 가리키는 것은 버린다), 한 번에 16개까지만 본다
fn poke_edit(p: &Project, args: &serde_json::Map<String, Value>) {
    let listed = args.get("files").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).take(16);
    let rel: Vec<String> = listed.filter_map(|f| gate::safe_rel(&p.root, f).ok()).collect();
    if !rel.is_empty() {
        p.poke.files(rel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::tests::{until, Bench, LIMIT, READER, SLEEPER};
    use serde_json::{json, Value};
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::{Duration, Instant};

    /// 한 번 읽는다 — 신호로 끊긴 읽기(시한이 걸린 소켓은 멈췄다 이어 가기만 해도 그렇다)는 다시
    fn read_some(sock: &mut impl Read, buf: &mut [u8]) -> usize {
        loop {
            match sock.read(buf) {
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                got => return got.expect("읽기"),
            }
        }
    }

    /// 요청 하나를 보내고 끝까지 읽어 (상태, 머리, 본문)
    fn talk(mut sock: impl Read + Write, target: &str, headers: &[(&str, &str)]) -> (u16, String, Vec<u8>) {
        let extra: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
        sock.write_all(format!("GET {target} HTTP/1.0\r\n{extra}\r\n").as_bytes()).expect("보내기");
        let (mut raw, mut buf, t0) = (Vec::new(), [0u8; 4096], Instant::now());
        loop {
            let n = read_some(&mut sock, &mut buf);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            // 열어 두는 답(stream · lease)이 잘못 오면 여기서 깨진다 — 끝까지 기다리면 시험이 안 끝난다
            assert!(t0.elapsed() < Duration::from_secs(20), "답이 안 끝남: {target}: {}", String::from_utf8_lossy(&raw));
        }
        let at = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("머리 끝");
        let head = String::from_utf8_lossy(&raw[..at]).into_owned();
        let status = head.split(' ').nth(1).and_then(|s| s.parse().ok()).expect("상태");
        (status, head, raw[at + 4..].to_vec())
    }

    fn unix(socket: &Path) -> UnixStream {
        let sock = UnixStream::connect(socket).expect("소켓 연결");
        sock.set_read_timeout(Some(LIMIT)).unwrap();
        sock
    }

    fn get(socket: &Path, target: &str) -> (u16, Value) {
        let (status, _, body) = talk(unix(socket), target, &[]);
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    /// 끝나지 않는 답(stream · lease) — 글에 until 이 보일 때까지만 읽고 연결을 돌려준다
    fn open(socket: &Path, target: &str, until_seen: &str) -> (UnixStream, String) {
        let mut sock = unix(socket);
        sock.write_all(format!("GET {target} HTTP/1.0\r\n\r\n").as_bytes()).expect("보내기");
        let (mut raw, mut buf, t0) = (Vec::new(), [0u8; 4096], Instant::now());
        while !String::from_utf8_lossy(&raw).contains(until_seen) {
            let n = read_some(&mut sock, &mut buf);
            assert!(n > 0 && t0.elapsed() < LIMIT, "{}", String::from_utf8_lossy(&raw));
            raw.extend_from_slice(&buf[..n]);
        }
        (sock, String::from_utf8_lossy(&raw).into_owned())
    }

    fn up(cfg: Config) -> Handle {
        start(cfg).expect("띄우기")
    }

    fn tcp(h: &Handle) -> TcpStream {
        let sock = TcpStream::connect(("127.0.0.1", h.port())).expect("TCP 연결");
        sock.set_read_timeout(Some(LIMIT)).unwrap();
        sock
    }

    fn host(h: &Handle) -> String {
        format!("localhost:{}", h.port())
    }

    fn cookie(h: &Handle) -> String {
        format!("code_lanes_key_{}={}", h.port(), h.key())
    }

    /// 화면이 보내는 것처럼 — Host 와 열쇠 쿠키를 달고
    fn web(h: &Handle, target: &str) -> (u16, String, Vec<u8>) {
        talk(tcp(h), target, &[("Host", &host(h)), ("Cookie", &cookie(h))])
    }

    /// 지도가 나올 때까지 묻는다
    fn mapped(socket: &Path, id: &str) -> Value {
        let target = format!("/api/map?repo={id}");
        until("지도", || get(socket, &target).0 == 200);
        get(socket, &target).1
    }

    fn add(socket: &Path, root: &Path) -> String {
        let (status, got) = get(socket, &format!("/api/daemon/add?path={}", root.display()));
        assert_eq!((status, &got["ok"]), (200, &json!(true)), "{got}");
        got["project"].as_str().expect("id").to_string()
    }

    fn mode(p: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())).permissions().mode() & 0o777
    }

    /// 손잡이의 wait 가 길어야 limit 안에 돌아오는가
    fn ends(handle: Handle, limit: Duration) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            handle.wait();
            let _ = tx.send(());
        });
        rx.recv_timeout(limit).is_ok()
    }

    /// 주소에 실을 글 — 영문 · 숫자 · -_.~/ 밖은 %XX
    fn enc(text: &str) -> String {
        text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
    }

    /// /api/ask 하나 → (상태, {"text","data","is_error"})
    fn ask(socket: &Path, cwd: &Path, tool: &str, args: Value) -> (u16, Value) {
        get(socket, &format!("/api/ask?cwd={}&tool={tool}&args={}", enc(&cwd.to_string_lossy()), enc(&args.to_string())))
    }

    fn said(got: &(u16, Value)) -> &str {
        got.1["text"].as_str().unwrap_or("")
    }

    /// impact 에 든 파일은 저장소 안 상대 경로로만 알린다 — 밖을 가리키는 것 · 절대 경로는 버린다.
    #[test]
    fn impact_files_are_poked_as_repo_relative_paths_only() {
        let bench = Bench::new("poke");
        let root = bench.repo("r");
        let core = Core::new(bench.config(READER));
        let p = core.registry.ensure(&root).expect("등록");
        poke_edit(&p, json!({"files": ["a/x.rb", "./b//y.rb", "../out.rb", "/etc/passwd", ""]}).as_object().unwrap());
        assert_eq!(p.poke.take(), ["a/x.rb", "b/y.rb"]);
        poke_edit(&p, json!({"since": "HEAD"}).as_object().unwrap());
        assert!(p.poke.take().is_empty(), "files 가 없으면 알리지 않는다");
    }

    #[test]
    fn ask_registers_builds_and_answers() {
        let bench = Bench::new("ask");
        let root = bench.repo("r");
        let h = up(bench.config(READER));
        // 처음 묻는 저장소의 하위 폴더 — 등록하고 짓고 답한다
        let got = ask(h.socket(), &root.join("a"), "file", json!({"path": "a/x.rb"}));
        assert_eq!((got.0, &got.1["is_error"], &got.1["data"]["status"]), (200, &json!(false), &json!("fresh")), "{got:?}");
        let id = got.1["data"]["project"].as_str().expect("id").to_string();
        let first = said(&got).lines().next().unwrap();
        assert!(first.starts_with(&format!("file {id}@")) && !first.contains("@- ") && first.contains(" fresh | a/x.rb "), "{got:?}");
        assert!(first.ends_with("functions 0, used by 0, uses 1, tests 0") && said(&got).contains("\nuses: b/y.rb"), "{got:?}");
        // project 인자 — 등록 id 나 저장소 경로. 다른 폴더에서 불러도 된다
        let elsewhere = bench.dir.join("home");
        for project in [id.clone(), root.to_string_lossy().into_owned()] {
            let got = ask(h.socket(), &elsewhere, "search", json!({"pattern": "def f", "project": project}));
            assert!(said(&got).starts_with(&format!("search {id}@")) && said(&got).contains("'def f': 2 hits"), "{project}: {got:?}");
        }
        // 고를 수 없는 폴더 · 모르는 id · 틀린 args 는 다음에 할 일을 적은 오류
        let got = ask(h.socket(), &elsewhere, "overview", json!({}));
        assert!(got.1["is_error"] == true && said(&got).starts_with("error not_a_git_repo: "), "{got:?}");
        let got = ask(h.socket(), &root, "overview", json!({"project": "nope"}));
        assert!(said(&got).starts_with("error unknown_project: no project 'nope'."), "{got:?}");
        let got = get(h.socket(), &format!("/api/ask?cwd={}&tool=overview&args=%5B1%5D", enc(&root.to_string_lossy())));
        assert_eq!(said(&got), "error invalid_argument: args must be a JSON object", "{got:?}");
    }

    /// 두 빠르기 — 타입 엔진(rust-analyzer 흉내)이 아직 읽는 동안 MCP 물음은 문법만 읽은 임시 답을 `provisional` 로 받고,
    /// 화면 길(지도 · 저장소 목록)은 그대로 짓는 중이다. 엔진이 끝나면 `fresh` 로 바뀌고 엔진이 더한 줄이 나타난다.
    #[test]
    fn ask_answers_provisionally_while_the_engine_reads_but_the_map_stays_building() {
        use crate::gate::testkit::{fake_tool, git_ok};
        let bench = Bench::new("provisional");
        let root = bench.dir.join("r");
        for (f, t) in [("Cargo.toml", "[package]\nname = \"p\"\n"), ("src/lib.rs", "pub fn a() {}\n"), ("src/b.rs", "pub fn c() {}\n")] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), t).unwrap();
        }
        git_ok(&root, &["init", "-q"]);
        git_ok(&root, &["add", "Cargo.toml", "src/lib.rs", "src/b.rs"]);
        git_ok(&root, &["commit", "-qm", "c"]);
        let (rsyn, python, ra, readers, signal) = (bench.dir.join("rsyn"), bench.dir.join("python"), bench.dir.join("ra"), bench.dir.join("readers"), bench.dir.join("signal"));
        // 문법 읽개: lib.rs → b.rs 한 줄과 못 푼 지점 하나. 엔진 흉내: 신호 파일이 생길 때까지(30초 상한) 기다린 뒤 b.rs → lib.rs 줄을 더한다
        fake_tool(&rsyn, "#!/bin/sh\nprintf 'src/lib.rs\\t1\\tsrc/b.rs\\tc\\tcall\\n' > \"$2\"\necho x > \"$4\"\n");
        fake_tool(&python, &format!("#!/bin/sh\ni=0\nwhile [ ! -e '{}' ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done\ncp \"$5\" \"$7\"\nprintf 'src/b.rs\\t1\\tsrc/lib.rs\\ta\\tcall\\n' >> \"$7\"\n", signal.display()));
        fake_tool(&ra, "#!/bin/sh\nexit 0\n");
        std::fs::create_dir_all(readers.join("rust")).unwrap();
        std::fs::write(readers.join("rust/rasites.py"), "").unwrap();
        let mut cfg = bench.config("#!/bin/sh\ncmd=$1\nwhile [ $# -gt 0 ]; do [ \"$1\" = --out ] && out=$2; shift; done\ncase $cmd in\ndefs | sites) : > \"$out\" ;;\nserve) : > \"$out\"; echo 'ready 0'; while read -r line; do echo 'done 0'; done ;;\nesac\n");
        cfg.tools.extend([("--rsyn".into(), rsyn), ("--python".into(), python), ("--rust-analyzer".into(), ra), ("--readers".into(), readers)]);
        let h = up(cfg);
        let file = |path: &str| ask(h.socket(), &root, "file", json!({"path": path}));
        // 엔진이 신호를 기다리는 사이의 첫 답 — 임시
        let got = file("src/b.rs");
        assert_eq!((got.0, &got.1["is_error"], &got.1["data"]["status"]), (200, &json!(false), &json!("provisional")), "{got:?}");
        let id = got.1["data"]["project"].as_str().expect("id").to_string();
        let first = said(&got).lines().next().unwrap();
        assert!(first.starts_with(&format!("file {id}@")) && first.contains(" provisional | src/b.rs ") && first.ends_with("uses 0, tests 0"), "{got:?}");
        assert!(said(&got).contains("provisional: the type engine is still reading") && !said(&got).contains("\nuses: "), "{got:?}");
        // 문법만 읽은 줄(lib.rs → b.rs)은 임시 답에도 있다
        assert!(said(&file("src/lib.rs")).contains("\nuses: src/b.rs"), "{got:?}");
        // 화면 길은 그대로 짓는 중 — 임시 지도는 어디에도 안 나온다
        for target in [format!("/api/map?repo={id}"), format!("/api/node?repo={id}&id=x")] {
            let (status, body) = get(h.socket(), &target);
            assert_eq!((status, &body["error"]), (503, &json!("building")), "{target}: {body}");
        }
        assert!(!crate::maps::repos().contains(&id.as_str()), "임시 지도가 지도 목록에 들었다");
        let (_, repos) = get(h.socket(), "/api/repos");
        assert_eq!(repos, json!({"repos": [id], "loaded": []}), "임시 지도는 올라간 지도가 아니다");
        let core = h.server.core.clone();
        assert!(!matches!(*hold(&core.registry.list()[0].state), State::Ready), "엔진이 끝나기 전에 Ready");
        assert!(!bench.dir.join("cache").join(&id).join("graph-out/graph.json").exists(), "진짜 graph.json 이 임시로 먼저 나왔다");
        // 엔진이 답한다 — 진짜 지도 · fresh, 엔진이 더한 줄, 임시 폴더는 치워진다
        std::fs::write(&signal, "").unwrap();
        until("엔진이 끝나 fresh", || file("src/b.rs").1["data"]["status"] == "fresh");
        let got = file("src/b.rs");
        assert!(said(&got).contains("\nuses: src/lib.rs") && !said(&got).contains("provisional"), "{got:?}");
        assert_eq!(get(h.socket(), &format!("/api/map?repo={id}")).0, 200);
        until("임시 폴더 정리", || !bench.dir.join("cache").join(crate::build::shadow_id(&id)).exists());
        assert!(core.provisional(&id).is_none());
    }

    #[test]
    fn ask_past_wait_says_building() {
        let bench = Bench::new("ask-wait");
        let root = bench.repo("r");
        let mut cfg = bench.config(SLEEPER);
        cfg.ask_wait = Duration::from_millis(100);
        let h = up(cfg);
        let t0 = Instant::now();
        let got = ask(h.socket(), &root, "find", json!({"query": "f"}));
        assert!(t0.elapsed() < Duration::from_secs(20));
        assert_eq!((&got.1["is_error"], &got.1["data"]["status"], &got.1["data"]["retry_after_s"]), (&json!(false), &json!("building"), &json!(10)), "{got:?}");
        assert!(said(&got).contains("@- building | reading files, "), "{got:?}");
        // 짓는 동안에도 글자 찾기는 답한다
        let got = ask(h.socket(), &root, "search", json!({"pattern": "def f"}));
        assert!(said(&got).contains(" building | 'def f': 2 hits"), "{got:?}");
    }

    #[test]
    fn ask_reports_a_failed_build_with_the_log() {
        let bench = Bench::new("ask-failed");
        let root = bench.repo("r");
        let mut cfg = bench.config(SLEEPER);
        cfg.build_timeout = Duration::from_millis(300);
        let log = cfg.cache_dir.join("daemon.log");
        let h = up(cfg);
        let got = ask(h.socket(), &root, "find", json!({"query": "f"}));
        assert_eq!((said(&got), &got.1["is_error"]), (format!("error build_failed: build_timeout. Log: {}", log.display()).as_str(), &json!(true)), "{got:?}");
        // 지도를 못 만들어도 글자 찾기는 답한다
        let got = ask(h.socket(), &root, "search", json!({"pattern": "def f"}));
        assert!(got.1["is_error"] == false && said(&got).contains(" stale | 'def f': 2 hits") && said(&got).contains("\nnote: stale: build_timeout"), "{got:?}");
    }

    #[test]
    fn resumed_project_is_stale_until_reread() {
        let bench = Bench::new("ask-stale");
        let root = bench.repo("r");
        let h = up(bench.config(READER));
        let file = || ask(h.socket(), &root, "file", json!({"path": "a/x.rb"}));
        assert_eq!(file().1["data"]["status"], "fresh");
        let core = h.server.core.clone();
        let p = core.registry.list()[0].clone();
        crate::daemon::park(&core, &p);
        // 짓기 자리를 쥐고 있으면 뒤의 다시 읽기가 못 돈다 — 첫 답은 캐시에서 오고 낡았다고 적는다
        let slot = crate::build::BUILD_SLOT.lock().unwrap_or_else(|e| e.into_inner());
        let got = file();
        assert_eq!(got.1["data"]["status"], "stale", "{got:?}");
        assert!(said(&got).contains(" stale | a/x.rb ") && said(&got).contains("\nnote: stale: re-reading"), "{got:?}");
        drop(slot);
        until("다시 읽음", || file().1["data"]["status"] == "fresh");
    }

    /// 서버가 쉬는 동안 생긴 파일을 첫 물음에 물으면, 옛 지도로 "없다" 고 하지 않고 다 읽은 뒤 답한다
    #[test]
    fn a_miss_on_a_resumed_map_waits_for_the_reread() {
        let bench = Bench::new("ask-miss");
        let root = bench.repo("r");
        let h = up(bench.config(READER));
        let file = |path: &str| ask(h.socket(), &root, "refs", json!({ "symbol": path }));
        until("첫 지도", || ask(h.socket(), &root, "file", json!({"path": "a/x.rb"})).1["data"]["status"] == "fresh");
        let core = h.server.core.clone();
        let p = core.registry.list()[0].clone();
        crate::daemon::park(&core, &p);
        std::fs::write(root.join("a/new.rb"), "def born\nend\n").unwrap();
        let slot = crate::build::BUILD_SLOT.lock().unwrap_or_else(|e| e.into_inner());
        std::thread::scope(|s| {
            let asked = s.spawn(|| file("a/new.rb:1"));
            std::thread::sleep(Duration::from_millis(300));
            assert!(!asked.is_finished(), "다시 읽기 전에 답했다");
            drop(slot);
            let got = asked.join().unwrap();
            assert!(!said(&got).contains("is not in the map"), "{got:?}");
        });
    }

    #[test]
    fn routes_follow_a_changed_file() {
        let bench = Bench::new("ask-routes");
        let root = bench.repo("r");
        let put = |path: &str| std::fs::write(root.join("a/api.py"), format!("from flask import Flask\napp = Flask(__name__)\n@app.get('{path}')\ndef f():\n    pass\n")).unwrap();
        put("/one");
        let h = up(bench.config(READER));
        let routes = || ask(h.socket(), &root, "routes", json!({}));
        let got = routes();
        assert!(said(&got).contains("\nGET /one -> declared at a/api.py:3 !"), "{got:?}");
        // 글을 고치면 지도를 다시 쓰고, 기억해 둔 길도 버린다
        put("/two/longer");
        until("고친 길", || said(&routes()).contains("\nGET /two/longer -> declared at a/api.py:3 !"));
    }

    #[test]
    fn tcp_plane_has_no_ask_route() {
        let bench = Bench::new("ask-tcp");
        let h = up(bench.config(READER));
        // 열쇠를 가진 화면도 못 쓴다(열쇠가 없으면 401 이라 빈 시험이 된다)
        for target in ["/api/ask?cwd=/&tool=overview", "/api/hook?cwd=/&kind=grep&q=f"] {
            assert_eq!(web(&h, target).0, 404, "{target}");
        }
    }

    /// 정의를 내는 흉내 읽개 — a/x.rb 의 go 가 b/y.rb 의 f 를 부른다
    const DEFINED: &str = r#"#!/bin/sh
cmd=$1
while [ $# -gt 0 ]; do [ "$1" = --out ] && out=$2; shift; done
put() { printf 'a/x.rb\t1\tb/y.rb\tf\tcall\n' > "$out"; }
case $cmd in
defs) printf 'a/x.rb\t1\tfunction\tgo\t\truby\t2\nb/y.rb\t1\tfunction\tf\t\truby\t2\n' > "$out" ;;
sites) put ;;
serve) put; echo 'ready 0'; while read -r line; do put; echo 'done 0'; done ;;
esac
"#;

    /// /api/hook 하나 → (상태, 글)
    fn hint(socket: &Path, cwd: &Path, kind: &str, q: &str) -> (u16, String) {
        let (status, got) = get(socket, &format!("/api/hook?cwd={}&kind={kind}&q={}", enc(&cwd.to_string_lossy()), enc(q)));
        (status, got["text"].as_str().unwrap_or("-").to_string())
    }

    #[test]
    fn hook_answers_only_from_memory() {
        let bench = Bench::new("hook");
        let root = bench.repo("r");
        let h = up(bench.config(DEFINED));
        let core = h.server.core.clone();
        // 등록 안 한 폴더 — 빈 답, 등록하지도 않는다
        assert_eq!(hint(h.socket(), &root, "grep", "f"), (200, String::new()));
        assert!(core.registry.list().is_empty());
        // 등록됐지만 안 올린 것 — 빈 답을 주고 뒤에서 올린다
        core.registry.ensure(&root).expect("등록");
        assert_eq!(hint(h.socket(), &root, "grep", "f"), (200, String::new()));
        until("뒤에서 올린 뒤에는 답한다", || !hint(h.socket(), &root, "grep", "f").1.is_empty());
        assert_eq!(hint(h.socket(), &root.join("a"), "grep", "f"), (200, "code-lanes: f defined b/y.rb:1 | callers: a/x.rb:1 go".to_string()));
    }

    #[test]
    fn hook_reply_says_ready_only_when_loaded() {
        let bench = Bench::new("hook-ready");
        let root = bench.repo("r");
        let h = up(bench.config(DEFINED));
        let reply = || get(h.socket(), &format!("/api/hook?cwd={}&kind=grep&q=no_such_name", enc(&root.to_string_lossy()))).1;
        let not_ready = json!({"text": "", "ready": false});
        // 등록 안 한 것 · 등록만 한 것
        assert_eq!(reply(), not_ready);
        h.server.core.registry.ensure(&root).expect("등록");
        assert_eq!(reply(), not_ready);
        // 위 물음이 뒤에서 올린다. 올라온 뒤에는 모르는 이름이라도 ready
        until("올라온다", || reply()["ready"] == true);
        assert_eq!(reply(), json!({"text": "", "ready": true}));
    }

    #[test]
    fn daemon_without_web_serves_no_files() {
        let bench = Bench::new("noweb");
        let mut cfg = bench.config(READER);
        cfg.web = crate::resolve_web(None, None).expect("web 없이도 뜬다");
        let h = up(cfg);
        // 시험의 작업 폴더에 실제로 있는 파일 — web 이 빈 경로면 이것이 나간다
        assert!(Path::new("Cargo.toml").is_file());
        for target in ["/Cargo.toml", "/", "/index.html"] {
            assert_eq!(web(&h, target).0, 404, "{target}");
        }
    }

    #[test]
    fn hello_reports_version_and_proto() {
        let bench = Bench::new("hello");
        let cfg = bench.config(READER);
        let (cache, socket) = (cfg.cache_dir.clone(), cfg.cache_dir.join("run/daemon.sock"));
        let h = up(cfg);
        assert_eq!(h.socket(), socket, "XDG_RUNTIME_DIR 가 없으면 캐시의 run/");
        assert_ne!(h.port(), 0);
        let (status, got) = get(&socket, "/api/daemon/hello");
        assert_eq!(status, 200);
        assert_eq!((&got["ok"], &got["proto"], &got["version"], &got["registry"]), (&json!(true), &json!(2), &json!("1.0.0"), &json!("ok")), "{got}");
        assert_eq!((got["pid"].as_u64(), got["port"].as_u64(), got["socket"].as_str()), (Some(u64::from(std::process::id())), Some(u64::from(h.port())), socket.to_str()));
        let exe = std::fs::metadata(std::env::current_exe().unwrap()).unwrap();
        assert!(got["build"].as_str().is_some_and(|b| b.ends_with(&format!(":{}", exe.len()))), "{got}");
        let found: Value = serde_json::from_slice(&std::fs::read(cache.join("daemon.json")).unwrap()).unwrap();
        for key in ["pid", "port", "version", "proto", "build", "socket"] {
            assert_eq!(found[key], got[key], "{key}");
        }
        assert_eq!((mode(&cache), mode(&cache.join("run")), mode(&cache.join("daemon.json")), mode(&cache.join("daemon.lock"))), (0o700, 0o700, 0o600, 0o600));
        // 화면 포트도 같은 서버
        assert_eq!(web(&h, "/api/daemon/hello").0, 404, "daemon 길은 소켓에만");
    }

    #[test]
    fn runtime_dir_holds_the_socket() {
        let bench = Bench::new("runtime");
        let mut cfg = bench.config(READER);
        cfg.runtime_dir = Some(bench.dir.join("xdg"));
        std::fs::create_dir_all(bench.dir.join("xdg")).unwrap();
        let h = up(cfg);
        assert_eq!(h.socket(), bench.dir.join("xdg/code-lanes/daemon.sock"));
        assert_eq!(mode(&bench.dir.join("xdg/code-lanes")), 0o700);
        assert_eq!(get(h.socket(), "/api/daemon/hello").0, 200);
        drop(h);
        // 소켓 길이 107바이트를 넘으면 띄우지 않는다
        let mut cfg = bench.config(READER);
        cfg.runtime_dir = Some(bench.dir.join("x".repeat(120)));
        assert!(matches!(start(cfg), Err(StartError::Other(e)) if e.contains("107")));
    }

    #[test]
    fn second_daemon_exits_when_first_alive() {
        let bench = Bench::new("second");
        let h = up(bench.config(READER));
        assert!(matches!(start(bench.config(READER)), Err(StartError::AlreadyRunning)));
        assert_eq!(get(h.socket(), "/api/daemon/hello").0, 200, "첫째는 계속 답한다");
    }

    #[test]
    fn concurrent_starts_leave_one_daemon() {
        let bench = Bench::new("race");
        let configs: Vec<Config> = (0..8).map(|_| bench.config(READER)).collect();
        let started: Vec<Result<Handle, StartError>> = std::thread::scope(|s| {
            let all: Vec<_> = configs.into_iter().map(|cfg| s.spawn(|| start(cfg))).collect();
            all.into_iter().map(|h| h.join().expect("panic 없이")).collect()
        });
        assert_eq!(started.iter().filter(|r| r.is_ok()).count(), 1);
        assert_eq!(started.iter().filter(|r| matches!(r, Err(StartError::AlreadyRunning))).count(), 7);
        let winner = started.into_iter().find_map(Result::ok).expect("하나");
        assert_eq!(get(winner.socket(), "/api/daemon/hello").0, 200);
    }

    #[test]
    fn stale_socket_is_replaced() {
        let bench = Bench::new("stale");
        let cfg = bench.config(READER);
        let socket = cfg.cache_dir.join("run/daemon.sock");
        std::fs::create_dir_all(socket.parent().unwrap()).unwrap();
        drop(UnixListener::bind(&socket).expect("죽은 소켓"));
        assert!(socket.exists() && UnixStream::connect(&socket).is_err(), "파일만 남았다");
        let h = up(cfg);
        assert_eq!(get(h.socket(), "/api/daemon/hello").0, 200);
    }

    #[test]
    fn idle_exit_waits_for_leases() {
        let bench = Bench::new("idle");
        let mut cfg = bench.config(READER);
        cfg.idle_exit = Duration::from_secs(1);
        let h = up(cfg);
        let socket = h.socket().to_path_buf();
        let (lease, got) = open(&socket, "/api/daemon/lease", "}\n");
        assert!(got.contains(r#"{"ok":true,"leases":1}"#), "{got}");
        until("놀기 시간이 지난 뒤의 판정 두 번", || h.verdicts() >= 2);
        assert_eq!(get(&socket, "/api/daemon/hello").0, 200, "빌림이 있으면 산다");
        drop(lease);
        assert!(ends(h, Duration::from_secs(10)), "놓으면 끝난다");
        assert!(!socket.exists());
    }

    #[test]
    fn idle_exit_counts_open_streams() {
        let bench = Bench::new("streams");
        let root = bench.repo("r");
        let mut cfg = bench.config(READER);
        cfg.idle_exit = Duration::from_secs(1);
        let h = up(cfg);
        let socket = h.socket().to_path_buf();
        let id = add(&socket, &root);
        mapped(&socket, &id);
        let (stream, _) = open(&socket, &format!("/api/trace/stream?repo={id}"), "retry: 2000");
        let before = h.verdicts();
        until("판정 두 번", || h.verdicts() >= before + 2);
        assert_eq!(get(&socket, "/api/daemon/hello").0, 200);
        drop(stream);
    }

    #[test]
    fn shutdown_removes_socket_and_discovery() {
        let bench = Bench::new("shutdown");
        let root = bench.repo("r");
        let cfg = bench.config(READER);
        let found = cfg.cache_dir.join("daemon.json");
        let h = up(cfg);
        let socket = h.socket().to_path_buf();
        let id = add(&socket, &root);
        mapped(&socket, &id);
        let (status, got) = get(&socket, "/api/daemon/shutdown");
        assert_eq!((status, &got["ok"], got["pid"].as_u64()), (200, &json!(true), Some(u64::from(std::process::id()))));
        assert!(ends(h, LIMIT));
        assert!(!socket.exists() && !found.exists(), "{} {}", socket.exists(), found.exists());
        assert!(!crate::maps::repos().contains(&id.as_str()), "감시 · 지도를 내렸다");
        let again = up(bench.config(READER));
        assert_eq!(get(again.socket(), "/api/daemon/hello").0, 200, "잠금을 놓았다");
    }

    #[test]
    fn parked_project_answers_map_and_screen() {
        let bench = Bench::new("screen");
        let root = bench.repo("r");
        std::fs::write(bench.dir.join("web/index.html"), "<title>map</title>").unwrap();
        std::fs::write(bench.dir.join("web/app.js"), "// app").unwrap();
        let id = {
            let h = up(bench.config(READER));
            let id = add(h.socket(), &root);
            mapped(h.socket(), &id);
            h.stop();
            assert!(ends(h, LIMIT));
            id
        };
        let h = up(bench.config(READER));
        let socket = h.socket();
        assert_eq!(get(socket, "/api/repos").1, json!({"repos": [id], "loaded": []}), "뜰 때 미리 올리지 않는다");
        assert_eq!(get(socket, &format!("/api/map?repo={id}")).0, 200, "캐시에서 곧바로");
        assert_eq!(get(socket, "/api/repos").1, json!({"repos": [id], "loaded": [id]}));
        let (status, _, body) = talk(unix(socket), &format!("/{id}"), &[]);
        assert_eq!((status, body.as_slice()), (200, &b"<title>map</title>"[..]));
        assert_eq!(talk(unix(socket), &format!("/{id}/app.js"), &[]).2, b"// app");
        assert_eq!(talk(unix(socket), "/app.js", &[]).2, b"// app");
        let (_, head) = open(socket, &format!("/api/trace/stream?repo={id}"), "retry: 2000");
        assert!(head.starts_with("HTTP/1.0 200") && head.contains("text/event-stream"), "{head}");
        for target in ["/api/map?repo=nope-00000000", "/api/trace/stream?repo=nope-00000000", "/api/xref?repo=nope-00000000&sym=f", "/api/map"] {
            assert_eq!(get(socket, target), (400, json!({"error": "unknown_repo"})), "{target}");
        }
        assert_eq!(get(socket, "/api/trace/recent").0, 200);
        assert_eq!(get(socket, &format!("/api/xref?repo={id}&path=a/x.rb")).0, 200);
        // 빼면 목록 · 지도에서 사라진다
        assert_eq!(get(socket, &format!("/api/daemon/remove?project={id}")), (200, json!({"ok": true, "project": id})));
        assert_eq!(get(socket, "/api/repos").1, json!({"repos": [], "loaded": []}));
        assert_eq!(get(socket, &format!("/api/map?repo={id}")).0, 400);
        assert_eq!(get(socket, &format!("/api/daemon/remove?project={id}")), (404, json!({"error": "unknown_project"})));
    }

    #[test]
    fn map_while_building_is_503() {
        let bench = Bench::new("building");
        let root = bench.repo("r");
        let gate = bench.dir.join("go");
        // 신호 파일이 생길 때까지 붙들리는 읽개
        let held = READER.replacen("case $cmd in", &format!("[ $cmd = defs ] || while [ ! -e '{}' ]; do sleep 0.05; done\ncase $cmd in", gate.display()), 1);
        let h = up(bench.config(&held));
        let socket = h.socket();
        let id = add(socket, &root);
        let target = format!("/api/map?repo={id}");
        let (status, got) = get(socket, &target);
        assert_eq!((status, &got["error"]), (503, &json!("building")), "{got}");
        assert!(matches!(got["state"].as_str(), Some("queued" | "building")) && got["elapsed_s"].is_u64(), "{got}");
        let (stream, head) = open(socket, &format!("/api/trace/stream?repo={id}"), "retry: 2000");
        assert!(head.starts_with("HTTP/1.0 200"), "{head}");
        std::fs::write(&gate, "").unwrap();
        mapped(socket, &id);
        drop(stream);
    }

    #[test]
    fn open_and_projects_register_only_git_roots() {
        let bench = Bench::new("open");
        let root = bench.repo("r");
        std::fs::create_dir_all(bench.dir.join("plain")).unwrap();
        let h = up(bench.config(READER));
        let socket = h.socket();
        let (status, got) = get(socket, &format!("/api/daemon/open?cwd={}", root.join("a").display()));
        assert_eq!((status, &got["ok"]), (200, &json!(true)), "{got}");
        let id = got["project"].as_str().expect("id").to_string();
        assert!(got["url"].as_str().is_some_and(|u| u.starts_with(&format!("http://127.0.0.1:{}/{id}", h.port()))), "{got}");
        let (status, got) = get(socket, "/api/daemon/projects");
        assert_eq!((status, &got["projects"][0]["id"], got["projects"][0]["root"].as_str()), (200, &json!(id), root.to_str()), "{got}");
        for (target, status, code) in [
            (format!("/api/daemon/open?cwd={}", bench.dir.join("plain").display()), 400, "not_a_git_repo"),
            (format!("/api/daemon/add?path={}", bench.dir.join("home").display()), 403, "home_dir"),
            ("/api/daemon/add?path=rel".to_string(), 400, "not_absolute"),
            ("/api/daemon/add".to_string(), 400, "not_absolute"),
            ("/api/daemon/nope".to_string(), 404, "not_found"),
        ] {
            assert_eq!(get(socket, &target), (status, json!({ "error": code })), "{target}");
        }
        assert_eq!(get(socket, "/api/daemon/remove?path=/nowhere"), (404, json!({"error": "unknown_project"})));
        assert_eq!(get(socket, &format!("/api/daemon/remove?path={}", root.join("a").display())).0, 200);
    }

    /// 다듬는 길: 요약은 `.code-lanes/flow.json` 쓰는 법까지 영어로 주고, 검사는 파일 없음 → 틀린 파일 → 고칠 것 → 통과를 가른다
    #[test]
    fn map_brief_and_check_walk_an_assistant_to_a_hand_map() {
        let bench = Bench::new("refine");
        let root = bench.repo("r");
        let h = up(bench.config(READER));
        let ask = |what: &str| {
            let until = Instant::now() + Duration::from_secs(60);
            loop {
                let got = get(h.socket(), &format!("/api/daemon/map?do={what}&cwd={}", root.display()));
                if got.1["error"] != "building" || Instant::now() >= until {
                    return got;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let (status, got) = ask("brief");
        let text = got["text"].as_str().unwrap_or("").to_string();
        assert_eq!((status, &got["pass"]), (200, &json!(true)), "{got}");
        assert!(text.contains("## Entry candidates") && text.contains(".code-lanes/flow.json") && text.contains("code-lanes map check"), "{text}");
        assert!(!text.chars().any(|c| ('가'..='힣').contains(&c)), "AI 가 읽는 글은 영어: {text}");
        let name = got["project"].as_str().unwrap();
        assert!(text.starts_with(&format!("The brief for {name}. ")) && text.ends_with(&format!("\n(end of the brief for {name})\n")), "나누어 읽다 남의 것으로 바뀌면 끝 줄이 말한다: {text}");
        let (_, none) = ask("check");
        assert!(none["pass"] == false && none["text"].as_str().is_some_and(|t| t.contains("does not exist yet")), "{none}");
        std::fs::create_dir_all(root.join(".code-lanes")).unwrap();
        let write = |text: &str| std::fs::write(root.join(super::super::HAND_FILE), text).unwrap();
        write("{");
        let (_, broken) = ask("check");
        assert!(broken["pass"] == false && broken["text"].as_str().is_some_and(|t| t.contains("flow.json")), "{broken}");
        write(r#"{"flow": {"stages": [{"id": "s", "label": "S"}], "rules": [{"match": "nowhere/", "stage": "s", "node": "n", "label": "N"}], "lanes": []}}"#);
        let (_, todo) = ask("check");
        assert!(todo["pass"] == false && todo["text"].as_str().is_some_and(|t| t.contains("to fix") && t.contains("- ")), "{todo}");
        write(r#"{"flow": {"stages": [{"id": "s", "label": "S"}], "rules": [{"match": ["*", "a/", "b/"], "stage": "tt", "node": "n", "label": "N"}], "lanes": []}}"#);
        let (_, stage) = ask("check");
        assert!(stage["pass"] == false && stage["text"].as_str().is_some_and(|t| t.contains("stage \"tt\"")), "없는 단계는 지도를 짓다 죽지 않고 이름으로 말한다: {stage}");
        write(r#"{"flow": {"stages": [{"id": "s", "label": "S"}], "rules": [{"match": ["*", "a/", "b/"], "stage": "s", "node": "n", "label": "N"}], "lanes": []}}"#);
        let (_, fine) = ask("check");
        assert!(fine["pass"] == true && fine["text"].as_str().is_some_and(|t| t.lines().last().is_some_and(|l| l.starts_with("pass, but the map is not done: 1 open question,"))), "{fine}");
        assert_eq!(ask("nope"), (400, json!({"error": "bad_request"})));
        // 오래 걸릴 때 앞문이 묻는 것 — 남이 짓기 자리를 쥐고 있으면 기다리는 중이라고 바로 답한다
        // (방금 쓴 규칙 파일을 감시 줄기가 짓는 중일 수 있어, 그 짓기가 끝날 때까지 자리를 놓았다 다시 쥔다)
        let until = Instant::now() + Duration::from_secs(20);
        let state = loop {
            let slot = crate::build::BUILD_SLOT.lock().unwrap_or_else(|e| e.into_inner());
            let state = ask("state");
            drop(slot);
            if state.1["doing"] == "waiting" || Instant::now() >= until {
                break state;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        assert_eq!(state, (200, json!({"ok": true, "doing": "waiting"})));
        assert_eq!(get(h.socket(), "/api/daemon/map?do=brief&cwd=rel").0, 400);
    }

    /// `code-lanes` 명령처럼 소켓의 /api/cli 에 묻는다 — (종료값, 글)
    fn cli(socket: &Path, cwd: &Path, args: &[&str]) -> (i32, String) {
        cli_with(socket, cwd, args, "")
    }

    /// `cli` 에 요청 인자를 더 싣는다(예 `&lang=en`)
    fn cli_with(socket: &Path, cwd: &Path, args: &[&str], extra: &str) -> (i32, String) {
        let q: String = args.iter().map(|a| format!("&a={a}")).collect();
        let (status, head, body) = talk(unix(socket), &format!("/api/cli?cwd={}{q}{extra}", cwd.display()), &[]);
        assert_eq!(status, 200, "{head}");
        let exit = head.lines().find_map(|l| l.strip_prefix("X-Exit-Code: ")).and_then(|v| v.trim().parse().ok()).expect("종료값");
        (exit, String::from_utf8_lossy(&body).into_owned())
    }

    #[test]
    fn first_question_registers_and_answers() {
        let bench = Bench::new("first");
        let root = bench.repo("r");
        let plain = bench.dir.join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        let h = up(bench.config(READER));
        assert_eq!(get(h.socket(), "/api/daemon/projects").1["projects"], json!([]));
        let (exit, text) = cli(h.socket(), &root.join("a"), &["find", "f"]);
        assert_eq!(exit, 0, "{text}");
        assert!(text.contains("y.rb"), "{text}");
        assert_eq!(get(h.socket(), "/api/daemon/projects").1["projects"][0]["root"], json!(root));
        // git 이 아닌 폴더는 등록하지 않고 까닭만
        assert_eq!(cli(h.socket(), &plain, &["find", "f"]), (1, "code-lanes: not_a_git_repo\n".to_string()));
        // 지도 알림은 답 끝에 붙고, --json 이면 칸으로 들어간다
        let failed = cli(h.socket(), &root, &["find", "no-such-word"]);
        assert_eq!(failed.0, 1, "{}", failed.1);
        let big = bench.repo("big");
        std::fs::write(big.join("huge.rb"), vec![b'#'; 3 << 20]).unwrap();
        let (exit, text) = cli(h.socket(), &big, &["find", "f"]);
        assert_eq!(exit, 0, "{text}");
        assert!(text.lines().any(|l| l.starts_with("알림: limit ")), "{text}");
        let (_, raw) = cli(h.socket(), &big, &["find", "f", "--json"]);
        let got: Value = serde_json::from_str(&raw).unwrap_or_else(|e| panic!("{e}: {raw}"));
        assert!(got["index_notes"][0].as_str().is_some_and(|n| n.starts_with("limit ")), "{got}");
    }

    #[test]
    fn answers_follow_the_server_language_and_the_request() {
        let hangul = |t: &str| t.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c) || ('\u{3131}'..='\u{318E}').contains(&c));
        let bench = Bench::new("lang");
        let root = bench.repo("r");
        let mut cfg = bench.config(READER);
        cfg.lang = Lang::En;
        let h = up(cfg);
        // 서버가 영어로 떴으면 사람이 읽는 답에 한글이 없다(저장소 안 글 · 이름 제외 — 이 시험 저장소에는 한글 이름이 없다)
        for args in [&["find", "f"][..], &["file", "a/x.rb"], &["stage", "1"], &["find", "no-such-word"], &["sym", "f"], &["node", "no-such"], &["field", "no-such"], &["impact", "a/x.rb"], &["file", "no/such.rb"]] {
            let (_, text) = cli(h.socket(), &root, args);
            assert!(!hangul(&text), "{args:?}: {text}");
        }
        // 요청이 서버의 기본보다 앞선다 — 같은 물음이 한국어로도 영어로도 나온다
        let (_, en) = cli_with(h.socket(), &root, &["find", "no-such-word"], "&lang=en");
        let (_, ko) = cli_with(h.socket(), &root, &["find", "no-such-word"], "&lang=ko");
        assert!(!hangul(&en) && hangul(&ko), "{en} / {ko}");
        // 모르는 언어 이름은 서버의 기본을 따른다
        assert_eq!(cli_with(h.socket(), &root, &["find", "no-such-word"], "&lang=fr").1, en);
        // 지도 자료에 든 자동 초안 이름(들머리)은 글 답에서만 영어로 — --json 은 서버 답 그대로다
        let (_, text) = cli(h.socket(), &root, &["file", "a/x.rb"]);
        assert!(text.contains("Entry") && !text.contains("들머리"), "{text}");
        let (_, raw) = cli(h.socket(), &root, &["file", "a/x.rb", "--json"]);
        assert!(serde_json::from_str::<Value>(&raw).is_ok() && raw.contains("들머리") && !raw.contains("Entry"), "{raw}");
    }

    #[test]
    fn cli_in_project_asks_only_that_project() {
        let bench = Bench::new("own");
        let (one, two) = (bench.repo("one"), bench.repo("two"));
        let h = up(bench.config(READER));
        let (first, second) = (add(h.socket(), &one), add(h.socket(), &two));
        mapped(h.socket(), &first);
        mapped(h.socket(), &second);
        for args in [&["find", "f"][..], &["file", "a/x.rb"], &["stage", "1"]] {
            let (exit, text) = cli(h.socket(), &one, args);
            assert_eq!(exit, 0, "{args:?}: {text}");
            assert!(!text.contains(&second), "{args:?}: {text}");
        }
    }

    #[test]
    fn project_impact_does_not_run_repo_filter() {
        let bench = Bench::new("filter");
        let root = bench.repo("r");
        let (tool, mark) = (bench.dir.join("clean"), bench.dir.join("mark"));
        crate::gate::testkit::fake_tool(&tool, &format!("#!/bin/sh\n: > '{}'\ncat\n", mark.display()));
        std::fs::write(root.join(".gitattributes"), "*.rb filter=x\n").unwrap();
        crate::gate::testkit::git_ok(&root, &["config", "filter.x.clean", tool.to_str().unwrap()]);
        // 크기는 그대로 내용만 — git 이 내용을 읽어 봐야 해서 거름이 돈다
        let change = |name: &str| std::fs::write(root.join("b/y.rb"), format!("def {name}\nend\n")).unwrap();
        change("g");
        let plain = crate::gate::testkit::hermetic(std::process::Command::new("git").arg("-C").arg(&root).args(["diff", "--name-only", "HEAD"])).output().unwrap();
        assert!(plain.status.success() && mark.exists(), "대조: 단속 없는 git 은 거름을 돌려야 이 시험이 뜻이 있다");
        let h = up(bench.config(READER));
        let id = add(h.socket(), &root);
        mapped(h.socket(), &id);
        change("h");
        let _ = std::fs::remove_file(&mark);
        let (exit, text) = cli(h.socket(), &root, &["impact", "--since", "HEAD"]);
        assert_eq!(exit, 0, "{text}");
        assert!(text.contains("b/y.rb"), "{text}");
        assert!(!mark.exists(), "저장소의 거름이 돌았다: {text}");
    }

    /// 훅이 적은 줄이 그 프로젝트 화면의 사건이 된다(파일은 서버가 뜬 뒤에 생긴다)
    #[test]
    fn hook_lines_reach_their_project_screen() {
        let bench = Bench::new("trace");
        let (one, two) = (bench.repo("one"), bench.repo("two"));
        let h = up(bench.config(READER));
        let (first, second) = (add(h.socket(), &one), add(h.socket(), &two));
        mapped(h.socket(), &first);
        mapped(h.socket(), &second);
        let line = |kind: &str, path: &Path| format!("{}\n", json!({"t": "x", "session": "s", "kind": kind, "tool": "Read", "paths": [path], "files": [{}]}));
        let file = bench.dir.join("cache/trace/events.jsonl");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, line("read", &one.join("a/x.rb")) + &line("read", Path::new("/etc/hostname"))).unwrap();
        let recent = |id: &str| get(h.socket(), &format!("/api/trace/recent?repo={id}")).1;
        until("사건", || recent(&first).as_array().is_some_and(|a| !a.is_empty()));
        let got = recent(&first);
        assert_eq!(got.as_array().map(Vec::len), Some(1), "{got}");
        assert_eq!((&got[0]["repo"], &got[0]["path"]), (&json!(first), &json!("a/x.rb")));
        assert!(got[0]["flow"].as_array().is_some_and(|f| !f.is_empty()), "올라온 프로젝트는 원도 단다: {got}");
        assert_eq!(recent(&second), json!([]));
    }

    #[test]
    fn foreign_host_header_is_403() {
        let bench = Bench::new("host");
        let h = up(bench.config(READER));
        let (port, cookie) = (h.port(), cookie(&h));
        let ask = |headers: &[(&str, &str)]| {
            let mut all = vec![("Cookie", cookie.as_str())];
            all.extend_from_slice(headers);
            talk(tcp(&h), "/api/repos", &all).0
        };
        for bad in [format!("evil.example:{port}"), "127.0.0.1.evil.example".into(), format!("localhost:{port}x"), format!("[::1]:{port}"), String::new()] {
            assert_eq!(ask(&[("Host", &bad)]), 403, "{bad}");
        }
        assert_eq!(ask(&[]), 403, "Host 없음");
        assert_eq!(ask(&[("Host", &format!("localhost:{port}")), ("Host", "evil.example")]), 403, "Host 두 줄");
        for ok in [format!("localhost:{port}"), format!("127.0.0.1:{port}"), "LOCALHOST:9999".into(), "localhost".into()] {
            assert_eq!(ask(&[("Host", &ok)]), 200, "{ok}");
        }
    }

    #[test]
    fn cross_origin_is_403() {
        let bench = Bench::new("origin");
        let h = up(bench.config(READER));
        let (host, cookie, port) = (host(&h), cookie(&h), h.port());
        let ask = |origin: &str| talk(tcp(&h), "/api/repos", &[("Host", &host), ("Cookie", &cookie), ("Origin", origin)]).0;
        for bad in ["http://evil.example", "null", &format!("https://localhost:{port}"), &format!("http://127.0.0.1:{port}"), ""] {
            assert_eq!(ask(bad), 403, "{bad}");
        }
        assert_eq!(ask(&format!("http://localhost:{port}")), 200);
    }

    #[test]
    fn screen_needs_key_from_open() {
        let bench = Bench::new("key");
        let root = bench.repo("r");
        std::fs::write(bench.dir.join("web/index.html"), "<title>map</title>").unwrap();
        std::fs::write(bench.dir.join("web/app.js"), "// app").unwrap();
        let h = up(bench.config(READER));
        let (status, got) = get(h.socket(), &format!("/api/daemon/open?cwd={}", root.display()));
        assert_eq!(status, 200, "{got}");
        let (id, url) = (got["project"].as_str().unwrap().to_string(), got["url"].as_str().unwrap().to_string());
        let key = url.strip_prefix(&format!("http://127.0.0.1:{}/{id}?key=", h.port())).unwrap_or_else(|| panic!("{url}")).to_string();
        assert!(key.len() == 64 && key == h.key(), "{key}");
        let host = host(&h);
        let ask = |target: &str, cookie: Option<String>| {
            let mut headers = vec![("Host", host.clone())];
            headers.extend(cookie.map(|c| ("Cookie", c)));
            let headers: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
            talk(tcp(&h), target, &headers)
        };
        let named = |value: &str| Some(format!("other=1; code_lanes_key_{}={value}", h.port()));
        let (status, _, body) = ask(&format!("/{id}"), None);
        assert_eq!((status, body.as_slice()), (401, &b"open this screen with: code-lanes open"[..]));
        for (target, cookie) in [(format!("/{id}?key={}", "0".repeat(64)), None), (format!("/{id}"), named("x")), (format!("/{id}"), Some(format!("code_lanes_key_1={key}"))), ("/app.js".into(), None), (format!("/api/map?repo={id}"), named(""))] {
            assert_eq!(ask(&target, cookie.clone()).0, 401, "{target} {cookie:?}");
        }
        let (status, head, _) = ask(&format!("/{id}?key={key}"), None);
        assert_eq!(status, 302, "{head}");
        assert!(head.contains(&format!("\r\nLocation: /{id}\r\n")), "{head}");
        assert!(head.contains(&format!("\r\nSet-Cookie: code_lanes_key_{}={key}; Path=/; HttpOnly; SameSite=Strict", h.port())), "{head}");
        // 다른 질의는 그대로, 앞의 겹친 빗금은 하나로(다른 곳으로 안 보낸다)
        assert!(ask(&format!("//evil.example/x?a=1&key={key}&b=2"), None).1.contains("\r\nLocation: /evil.example/x?a=1&b=2\r\n"));
        // 빗금 사이에 낀 제어 문자(브라우저가 지우고 읽는다)를 걷은 뒤에도 앞 빗금은 하나다
        for lead in ["/\t/", "/\t\\", "\t//", "/\u{b}/\t/"] {
            let (status, head, _) = ask(&format!("{lead}evil.example/x?a=1&key={key}"), None);
            assert_eq!(status, 302, "{lead:?} {head}");
            assert!(head.contains("\r\nLocation: /evil.example/x?a=1\r\n"), "{lead:?} {head}");
        }
        let (status, _, body) = ask(&format!("/{id}"), named(&key));
        assert_eq!((status, body.as_slice()), (200, &b"<title>map</title>"[..]));
        assert_eq!(ask("/app.js", named(&key)).0, 200);
        // 열쇠는 파일에 남지 않는다
        for dir in ["cache", "config"] {
            for file in walk(&bench.dir.join(dir)) {
                assert!(!String::from_utf8_lossy(&std::fs::read(&file).unwrap_or_default()).contains(&key), "{}", file.display());
            }
        }
    }

    fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                out.extend(walk(&path));
            } else if e.file_type().is_ok_and(|t| t.is_file()) {
                out.push(path);
            }
        }
        out
    }

    #[test]
    fn tcp_plane_has_no_cli_route() {
        let bench = Bench::new("plane");
        let h = up(bench.config(READER));
        assert_eq!(talk(unix(h.socket()), "/api/cli?cwd=/&a=find&a=x", &[]).0, 200);
        assert_eq!(get(h.socket(), "/api/daemon/hello").0, 200);
        for target in ["/api/cli?cwd=/&a=find&a=x", "/api/daemon/shutdown", "/api/daemon/hello", "/api/daemon/add?path=/tmp", "/api/nope"] {
            assert_eq!(web(&h, target).0, 404, "{target}");
        }
        for target in ["/api/nope", "/api/nope/deeper"] {
            assert_eq!(get(h.socket(), target), (404, json!({"error": "not_found"})), "{target}");
        }
        for target in ["/api/repos", "/api/servers", "/api/trace/recent", "/api/trace/agents"] {
            assert_eq!(web(&h, target).0, 200, "{target}");
        }
        assert_eq!(get(h.socket(), "/api/daemon/hello").0, 200, "화면 문으로는 끌 수 없다");
    }

    #[test]
    fn api_path_outside_root_is_400() {
        let bench = Bench::new("outside");
        let root = bench.repo("r");
        std::fs::create_dir_all(bench.dir.join("else")).unwrap();
        std::fs::write(bench.dir.join("else/secret"), "s").unwrap();
        std::os::unix::fs::symlink(bench.dir.join("else"), root.join("out")).unwrap();
        let h = up(bench.config(READER));
        let id = add(h.socket(), &root);
        mapped(h.socket(), &id);
        let refused = |target: String| {
            let want = (400, json!({"error": "path_outside_project"}));
            assert_eq!(get(h.socket(), &target), want, "{target}");
            let (status, _, body) = web(&h, &target);
            assert_eq!((status, serde_json::from_slice(&body).unwrap_or(Value::Null)), want, "{target}");
        };
        for path in ["../x", "a/../../x", "/etc/passwd", "out/secret", "%2e%2e%2fx"] {
            refused(format!("/api/impact?repo={id}&path={path}"));
            refused(format!("/api/impact?repo={id}&path=a/x.rb&path={path}"));
            refused(format!("/api/locate?repo={id}&path={path}"));
            refused(format!("/api/xref?repo={id}&path={path}"));
        }
        for target in [format!("/api/impact?repo={id}&path=a/x.rb"), format!("/api/impact?repo={id}&path=./a/x.rb"), format!("/api/locate?repo={id}&path=a/gone.rb")] {
            assert_eq!(get(h.socket(), &target).0, 200, "{target}");
        }
    }

    #[test]
    fn connection_over_limit_gets_503() {
        let bench = Bench::new("limit");
        let mut cfg = bench.config(READER);
        cfg.max_conns = 2;
        let h = up(cfg);
        // 빌림은 윗선에 안 센다
        let (_lease, _) = open(h.socket(), "/api/daemon/lease", "}\n");
        let mut held: Vec<UnixStream> = (0..2)
            .map(|_| {
                let mut sock = unix(h.socket());
                sock.write_all(b"GET /api/repos HTTP/1.0\r\n").expect("머리 앞만");
                sock
            })
            .collect();
        assert_eq!(get(h.socket(), "/api/daemon/hello"), (503, json!({"error": "too_many_connections"})));
        assert_eq!(web(&h, "/api/repos").0, 200, "화면 포트는 따로 센다");
        drop(held.pop());
        until("자리가 남", || get(h.socket(), "/api/daemon/hello").0 == 200);
        // 화면 포트가 차도 소켓은 받는다
        let _screen: Vec<TcpStream> = (0..2)
            .map(|_| {
                let mut sock = tcp(&h);
                sock.write_all(b"GET /api/repos HTTP/1.0\r\n").expect("머리 앞만");
                sock
            })
            .collect();
        assert_eq!(web(&h, "/api/repos").0, 503);
        // 앞 물음은 답을 받은 뒤에도 자리를 비우기까지 잠깐 걸린다
        until("소켓은 받는다", || get(h.socket(), "/api/daemon/hello").0 == 200);
    }

    /// 열쇠 없이 화면 포트에 머리를 한 바이트씩 흘리는 손님(윗선보다 많이) — 소켓 답 · 끄기를 막지 못하고, 머리를 다 못 보내면 끊긴다
    #[test]
    fn trickling_screen_clients_cannot_stall_the_server() {
        let bench = Bench::new("trickle");
        let mut cfg = bench.config(READER);
        cfg.max_conns = 4;
        cfg.head_timeout = Duration::from_secs(2);
        let h = up(cfg);
        let slow: Vec<TcpStream> = (0..6)
            .map(|_| {
                let mut sock = tcp(&h);
                sock.write_all(b"GET / HTTP/1.0\r\nX: ").expect("머리 앞");
                sock
            })
            .collect();
        let mut drip: Vec<TcpStream> = slow.iter().map(|s| s.try_clone().expect("손잡이")).collect();
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            // 읽기 한 번의 시한보다 자주 흘린다(끊긴 것은 버린다)
            s.spawn(|| {
                while !done.load(Ordering::SeqCst) {
                    drip.retain_mut(|sock| sock.write_all(b"a").is_ok());
                    std::thread::sleep(Duration::from_millis(30));
                }
            });
            // 단언이 깨져도 흘리는 실이 끝나게
            struct Stop<'a>(&'a AtomicBool);
            impl Drop for Stop<'_> {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::SeqCst);
                }
            }
            let _stop = Stop(&done);
            let mut owner = unix(h.socket());
            owner.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            owner.write_all(b"GET /api/daemon/hello HTTP/1.0\r\n\r\n").expect("보내기");
            let mut got = [0u8; 12];
            owner.read_exact(&mut got).expect("흘리는 손님이 소켓 답을 막았다");
            assert_eq!(&got, b"HTTP/1.0 200");
            // 흘리는 머리는 오래 붙들지 못한다 — 서버가 끊는다
            let mut first = slow[0].try_clone().expect("손잡이");
            first.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let t0 = Instant::now();
            let ended = !matches!(first.read(&mut [0u8; 64]), Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut));
            assert!(ended && t0.elapsed() < Duration::from_secs(15), "머리를 흘리는 연결이 안 끊긴다: {:?}", t0.elapsed());
            until("화면 자리가 남", || web(&h, "/api/repos").0 == 200);
            // 흘리는 손님이 다시 붙어 있어도 끈다
            let mut again = tcp(&h);
            again.write_all(b"GET / HTTP/1.0\r\n").expect("머리 앞");
            h.stop();
            assert!(ends(h, Duration::from_secs(10)), "끄기가 막혔다");
        });
    }

    #[test]
    fn stream_needs_host_and_key() {
        let bench = Bench::new("stream");
        let root = bench.repo("r");
        let h = up(bench.config(READER));
        let id = add(h.socket(), &root);
        mapped(h.socket(), &id);
        let target = format!("/api/trace/stream?repo={id}");
        let (host, cookie) = (host(&h), cookie(&h));
        assert_eq!(talk(tcp(&h), &target, &[("Host", "evil.example"), ("Cookie", &cookie)]).0, 403);
        assert_eq!(talk(tcp(&h), &target, &[("Host", &host), ("Cookie", &cookie), ("Origin", "http://evil.example")]).0, 403);
        assert_eq!(talk(tcp(&h), &target, &[("Host", &host)]).0, 401);
        let mut sock = tcp(&h);
        sock.write_all(format!("GET {target} HTTP/1.0\r\nHost: {host}\r\nCookie: {cookie}\r\n\r\n").as_bytes()).unwrap();
        let (mut raw, mut buf) = (Vec::new(), [0u8; 1024]);
        while !String::from_utf8_lossy(&raw).contains("retry: 2000") {
            let n = read_some(&mut sock, &mut buf);
            assert!(n > 0, "{}", String::from_utf8_lossy(&raw));
            raw.extend_from_slice(&buf[..n]);
        }
        assert!(String::from_utf8_lossy(&raw).starts_with("HTTP/1.0 200"));
    }
}
