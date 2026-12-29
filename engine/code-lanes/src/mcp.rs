//! 앞문 — `code-lanes mcp`(stdio 의 MCP 서버). 한 줄이 JSON-RPC 메시지 하나이고 표준 출력에는 메시지만 낸다.
//! 안내글 · 도구 목록은 실행 파일에 담아 지도 서버를 기다리지 않는다. 도구 부름만 서버에 묻는다.
//! AI 가 읽는 글은 영어 · ASCII 다(저장소 경로 · 코드 줄은 그대로). 까닭 자세한 것은 표준 오류로.

use crate::daemon::Daemon;
use crate::encode;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{self, BufRead, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const INSTRUCTIONS: &str = include_str!("../../proto/instructions.txt");
const TOOLS: &str = include_str!("../../proto/tools.json");

/// 첫인사(initialize)가 있는 판
const OLD: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
/// 첫인사 없이 요청마다 판을 싣는 새 꼴의 판
const MODERN: &str = "2026-07-28";
/// 새 꼴 답을 들고 있어도 되는 시간 — 안내글 · 도구 목록은 실행 파일에 박힌 글이다
const TTL_MS: u64 = 3_600_000;
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CLIENT: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";
/// 모르는 판을 달라고 하면 이것으로 답한다. 첫인사 없이 온 부름도 이 판으로 친다.
const OLD_DEFAULT: &str = "2025-11-25";
/// `structuredContent` 가 생긴 판
const STRUCTURED_SINCE: &str = "2025-06-18";
/// 앞문의 판 번호
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// 한 줄(메시지 하나) 윗선
const LINE_MAX: usize = 1 << 20;
/// 퍼센트 인코딩한 인자의 윗선 — 서버의 요청 머리 윗선(64KiB) 안
const ARGS_MAX: usize = 32 * 1024;

/// 도구 부름을 한꺼번에 도는 줄기의 윗선 — 서버는 연결 64개까지 받고, 다른 도구 · 화면과 나눠 쓴다
const RUNNING_MAX: usize = 16;
/// 자리를 기다리는 줄(메시지)의 윗선 — 넘으면 기다리지 않고 거절한다
const WAITING_MAX: usize = 256;

/// 입력이 닫힌 뒤 도는 부름의 답을 기다리는 윗선
const EOF_GRACE: Duration = Duration::from_secs(2);

/// `--warm` 이 지도를 기다리는 윗선 · 다시 묻는 사이 · 서버가 끝나기를 기다리는 윗선
const WARM_LIMIT: Duration = Duration::from_secs(600);
const WARM_PAUSE: Duration = Duration::from_millis(500);
const STOP_LIMIT: Duration = Duration::from_secs(15);
/// 임시 답(provisional)이 오는 동안 다시 묻는 사이
const PROVISIONAL_PAUSE: Duration = Duration::from_millis(25);

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const NO_METHOD: i64 = -32601;
const BAD_PARAMS: i64 = -32602;
const INTERNAL: i64 = -32603;
const BAD_VERSION: i64 = -32022;

/// 도구 부름이 닿는 곳. `ask` 의 답 = `{"text", "data", "is_error"}`(서버의 `/api/ask` 꼴).
pub trait Backend: Send + Sync {
    fn ask(&self, cwd: &str, tool: &str, args: &Value) -> Value;
    /// 그 폴더의 등록 · 짓기를 미리 건다
    fn warm(&self, cwd: &str);
}

/// 진짜 지도 서버
struct Live(Result<Daemon, String>);

impl Backend for Live {
    fn ask(&self, cwd: &str, tool: &str, args: &Value) -> Value {
        let daemon = match &self.0 {
            Ok(daemon) => daemon,
            Err(why) => {
                eprintln!("code-lanes mcp: {why}");
                return refusal("daemon_unavailable", "could not start the map server");
            }
        };
        let mut target = String::from("/api/ask?cwd=");
        encode(cwd, &mut target);
        target.push_str("&tool=");
        encode(tool, &mut target);
        target.push_str("&args=");
        encode(&args.to_string(), &mut target);
        let why = match daemon.get(&target) {
            Ok((status, body)) => match serde_json::from_slice::<Value>(&body) {
                // 거절에 4xx 를 달아도 다음에 할 일을 적은 글은 AI 에게 보낸다
                Ok(mut got) if got["text"].is_string() => {
                    if status != 200 {
                        got["is_error"] = json!(true);
                    }
                    return got;
                }
                _ if status == 200 => "the map server sent an unreadable answer".to_string(),
                _ => format!("the map server refused the request (HTTP {status})"),
            },
            Err(why) => {
                eprintln!("code-lanes mcp: {why}");
                "could not start the map server".to_string()
            }
        };
        refusal("daemon_unavailable", &format!("{why}. Log: {}", daemon.log().display()))
    }

    fn warm(&self, cwd: &str) {
        let Ok(daemon) = &self.0 else { return };
        let mut target = String::from("/api/daemon/open?cwd=");
        encode(cwd, &mut target);
        // 거절(git 이 아닌 폴더 등)은 첫 도구 부름이 알려 준다
        if let Err(why) = daemon.get(&target) {
            eprintln!("code-lanes mcp: {why}");
        }
    }
}

/// 도구 오류 — 서버의 답과 같은 꼴
fn refusal(code: &str, why: &str) -> Value {
    json!({"text": format!("error {code}: {why}"), "is_error": true})
}

fn reply(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn failure(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn server_info() -> Value {
    json!({"name": "code-lanes", "version": VERSION})
}

/// 서버의 답 → `tools/call` 의 result
fn tool_result(got: &Value, structured: bool, modern: bool) -> Value {
    let mut result = json!({
        "content": [{"type": "text", "text": got["text"].as_str().unwrap_or("")}],
        "isError": got["is_error"].as_bool().unwrap_or(false),
    });
    if structured && got["data"].is_object() {
        result["structuredContent"] = got["data"].clone();
    }
    if modern {
        result["resultType"] = json!("complete");
    }
    result
}

/// 받은 메시지 하나로 할 일
enum Turn {
    Silent,
    Reply(Value),
    Run(Call),
}

impl Turn {
    /// 받을 자리가 없을 때 — 도구 부름만 거절로 바꾼다
    fn refused(self) -> Turn {
        match self {
            Turn::Run(call) => {
                let got = refusal("too_many_calls", "too many code-lanes calls at once; wait for the earlier ones to finish, then retry");
                Turn::Reply(reply(call.id, tool_result(&got, call.structured, call.modern)))
            }
            other => other,
        }
    }
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 도는 부름의 (id, 취소됐나) — 취소 알림과 입력이 닫힐 때의 기다림이 본다
#[derive(Default)]
struct Flights {
    open: Mutex<Vec<(Value, Arc<AtomicBool>)>>,
    landed: Condvar,
}

impl Flights {
    fn open(&self, id: &Value) -> Arc<AtomicBool> {
        let cancelled = Arc::new(AtomicBool::new(false));
        hold(&self.open).push((id.clone(), cancelled.clone()));
        cancelled
    }

    fn cancel(&self, id: &Value) {
        for (_, cancelled) in hold(&self.open).iter().filter(|(of, _)| of == id) {
            cancelled.store(true, Ordering::SeqCst);
        }
    }

    fn land(&self, done: &[Arc<AtomicBool>]) {
        hold(&self.open).retain(|(_, c)| !done.iter().any(|d| Arc::ptr_eq(c, d)));
        self.landed.notify_all();
    }

    /// 도는 부름이 다 끝나거나 limit 이 지날 때까지
    fn wait(&self, limit: Duration) {
        let _ = self.landed.wait_timeout_while(hold(&self.open), limit, |open| !open.is_empty());
    }
}

/// 표준 출력 — 자물쇠 하나로 한 줄씩
#[derive(Clone)]
struct Out(Arc<Mutex<Box<dyn Write + Send>>>);

impl Out {
    /// 메시지들을 한 줄로 낸다. batch 면 배열 하나로. 낼 것이 없으면 아무것도 안 쓴다.
    fn send(&self, mut messages: Vec<Value>, batch: bool) {
        if messages.is_empty() {
            return;
        }
        // serde_json 은 글 속 줄바꿈을 글자로 바꿔 쓴다
        let line = if batch { format!("{}\n", Value::Array(messages)) } else { format!("{}\n", messages.remove(0)) };
        let mut out = hold(&self.0);
        // 받는 쪽이 닫았으면 곧 입력도 닫힌다
        let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
    }
}

/// 서버에 물어야 하는 도구 부름
struct Call {
    id: Value,
    tool: String,
    args: Value,
    structured: bool,
    modern: bool,
    cancelled: Arc<AtomicBool>,
}

impl Call {
    /// 취소된 부름이면 None. 서버에 묻는 중에 취소되면 답만 버린다(묻기는 못 끊는다).
    fn run(&self, back: &dyn Backend, cwd: &str) -> Option<Value> {
        let cancelled = || self.cancelled.load(Ordering::SeqCst);
        if cancelled() {
            return None;
        }
        let got = catch_unwind(AssertUnwindSafe(|| back.ask(cwd, &self.tool, &self.args)));
        (!cancelled()).then(|| match got {
            Ok(got) => reply(self.id.clone(), tool_result(&got, self.structured, self.modern)),
            Err(_) => failure(self.id.clone(), INTERNAL, "Internal error"),
        })
    }
}

type Job = Box<dyn FnOnce() + Send>;

/// 서버에 묻는 줄기들. 윗선까지만 띄우고, 넘는 일은 줄을 세워 먼저 끝난 줄기가 잇는다
#[derive(Default)]
struct Pool(Mutex<Queue>);

#[derive(Default)]
struct Queue {
    running: usize,
    waiting: VecDeque<Job>,
}

impl Pool {
    /// 일을 더 못 받는가. 일을 넣는 것은 읽는 줄기 하나뿐이라 묻고 넣는 사이에 차지 않는다
    fn full(&self) -> bool {
        let queue = hold(&self.0);
        queue.running >= RUNNING_MAX && queue.waiting.len() >= WAITING_MAX
    }

    fn add(self: &Arc<Self>, job: Job) {
        let mut queue = hold(&self.0);
        queue.waiting.push_back(job);
        if queue.running >= RUNNING_MAX {
            return;
        }
        queue.running += 1;
        drop(queue);
        let pool = self.clone();
        if std::thread::Builder::new().spawn(move || pool.work()).is_err() {
            // 줄기를 못 만들면 읽는 줄기가 한다 — 답을 못 받는 부름이 없게
            self.work();
        }
    }

    /// 줄이 빌 때까지
    fn work(&self) {
        loop {
            let mut queue = hold(&self.0);
            let Some(job) = queue.waiting.pop_front() else {
                queue.running -= 1;
                return;
            };
            drop(queue);
            job();
        }
    }
}

struct Front {
    back: Arc<dyn Backend>,
    cwd: String,
    tools: Value,
    /// initialize 에서 맞춘 판
    version: Option<&'static str>,
    warmed: bool,
    flights: Arc<Flights>,
    pool: Arc<Pool>,
    out: Out,
}

impl Front {
    fn turn(&mut self, message: &Value) -> Turn {
        let invalid = |id: Value| Turn::Reply(failure(id, INVALID_REQUEST, "Invalid Request"));
        let Some(message) = message.as_object() else { return invalid(Value::Null) };
        let id = message.get("id");
        let named = id.is_some_and(|v| v.is_string() || v.is_number());
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // 우리는 묻는 것이 없으므로 응답은 버린다
            if !message.contains_key("method") && (message.contains_key("result") || message.contains_key("error")) {
                return Turn::Silent;
            }
            return invalid(id.filter(|_| named).cloned().unwrap_or_default());
        };
        let Some(id) = id else {
            // 알림에는 답하지 않는다
            if method == "notifications/cancelled" {
                self.flights.cancel(&message.get("params").unwrap_or(&Value::Null)["requestId"]);
            }
            return Turn::Silent;
        };
        if !named {
            return invalid(Value::Null);
        }
        let params = message.get("params").unwrap_or(&Value::Null);
        // 새 꼴은 첫인사 없이 요청마다 판과 능력을 싣는다
        let asked = params["_meta"].get(META_VERSION);
        let modern = method == "server/discover" || asked.is_some();
        if modern {
            let (Some(asked), true) = (asked.and_then(Value::as_str), params["_meta"][META_CLIENT].is_object()) else {
                return Turn::Reply(failure(id.clone(), BAD_PARAMS, "_meta needs protocolVersion and clientCapabilities"));
            };
            if asked != MODERN {
                let mut got = failure(id.clone(), BAD_VERSION, "Unsupported protocol version");
                got["error"]["data"] = json!({"supported": [MODERN], "requested": asked});
                return Turn::Reply(got);
            }
        }
        let result = match method {
            "initialize" if !modern => self.initialize(params),
            "ping" if !modern => json!({}),
            "server/discover" => self.discover(),
            "tools/list" if modern => json!({"resultType": "complete", "tools": self.tools, "ttlMs": TTL_MS, "cacheScope": "public"}),
            "tools/list" => json!({"tools": self.tools}),
            "tools/call" => return self.call(id, params, modern),
            _ => return Turn::Reply(failure(id.clone(), NO_METHOD, "Method not found")),
        };
        Turn::Reply(reply(id.clone(), result))
    }

    fn initialize(&mut self, params: &Value) -> Value {
        let wanted = params["protocolVersion"].as_str();
        let version = OLD.into_iter().find(|v| Some(*v) == wanted).unwrap_or(OLD_DEFAULT);
        self.version = Some(version);
        self.warm();
        json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": server_info(), "instructions": INSTRUCTIONS.trim_end()})
    }

    fn discover(&mut self) -> Value {
        self.warm();
        json!({
            "resultType": "complete",
            "supportedVersions": [MODERN],
            "capabilities": {"tools": {}},
            "instructions": INSTRUCTIONS.trim_end(),
            "ttlMs": TTL_MS,
            "cacheScope": "public",
            "_meta": {META_SERVER: server_info()},
        })
    }

    /// 첫인사 때 한 번, 뒤에서
    fn warm(&mut self) {
        if std::mem::replace(&mut self.warmed, true) {
            return;
        }
        let (back, cwd) = (self.back.clone(), self.cwd.clone());
        std::thread::spawn(move || back.warm(&cwd));
    }

    fn call(&self, id: &Value, params: &Value, modern: bool) -> Turn {
        let bad = |why: &str| Turn::Reply(failure(id.clone(), BAD_PARAMS, why));
        let name = params["name"].as_str().unwrap_or("");
        if !self.tools.as_array().is_some_and(|all| all.iter().any(|t| t["name"] == name)) {
            return bad("Unknown tool");
        }
        let args = match params.get("arguments") {
            None => json!({}),
            Some(args @ Value::Object(_)) => args.clone(),
            Some(_) => return bad("arguments must be an object"),
        };
        let structured = modern || self.version.unwrap_or(OLD_DEFAULT) >= STRUCTURED_SINCE;
        let mut sent = String::new();
        encode(&args.to_string(), &mut sent);
        if sent.len() > ARGS_MAX {
            let got = refusal("invalid_argument", "arguments too large; pass fewer files or use since=<rev>");
            return Turn::Reply(reply(id.clone(), tool_result(&got, structured, modern)));
        }
        Turn::Run(Call { id: id.clone(), tool: name.to_string(), args, structured, modern, cancelled: self.flights.open(id) })
    }

    /// 할 일들의 답을 낸다. 서버에 물을 것이 있으면 따로 줄기에서(자리가 없으면 기다렸다가) — 읽는 줄기는 다음 줄을 받는다.
    fn deliver(&self, turns: Vec<Turn>, batch: bool) {
        let calls: Vec<Arc<AtomicBool>> = turns.iter().filter_map(|t| if let Turn::Run(call) = t { Some(call.cancelled.clone()) } else { None }).collect();
        let full = !calls.is_empty() && self.pool.full();
        let turns = if full { turns.into_iter().map(Turn::refused).collect() } else { turns };
        let asks = !calls.is_empty() && !full;
        let (back, cwd, out, flights) = (self.back.clone(), self.cwd.clone(), self.out.clone(), self.flights.clone());
        let answer = move || {
            let got = turns.into_iter().filter_map(|turn| match turn {
                Turn::Silent => None,
                Turn::Reply(got) => Some(got),
                Turn::Run(call) => call.run(back.as_ref(), &cwd),
            });
            out.send(got.collect(), batch);
            // 다 쓴 뒤에 지운다 — 입력이 닫혀 기다리는 쪽이 답을 놓치지 않게
            flights.land(&calls);
        };
        if asks {
            self.pool.add(Box::new(answer));
        } else {
            answer();
        }
    }
}

enum Line {
    Text(Vec<u8>),
    TooLong,
    End,
}

/// 다음 줄. 윗선을 넘는 줄은 줄 끝까지 버리고 TooLong.
fn next_line(input: &mut impl BufRead) -> Line {
    let mut line = Vec::new();
    let mut part = |line: &mut Vec<u8>| input.by_ref().take(LINE_MAX as u64 + 1).read_until(b'\n', line);
    match part(&mut line) {
        Ok(0) | Err(_) => Line::End,
        Ok(_) if line.ends_with(b"\n") => {
            line.pop();
            if line.len() > LINE_MAX {
                Line::TooLong
            } else {
                Line::Text(line)
            }
        }
        Ok(_) if line.len() <= LINE_MAX => Line::Text(line),
        Ok(_) => {
            loop {
                line.clear();
                if !matches!(part(&mut line), Ok(n) if n > 0) || line.ends_with(b"\n") {
                    break;
                }
            }
            Line::TooLong
        }
    }
}

/// 입력이 닫힐 때까지 메시지를 받는다.
pub fn serve(mut input: impl BufRead, out: impl Write + Send + 'static, back: Arc<dyn Backend>, cwd: String) {
    let tools = serde_json::from_str(TOOLS).expect("proto/tools.json is valid JSON (a test guards it)");
    let out = Out(Arc::new(Mutex::new(Box::new(out))));
    let mut front = Front { back, cwd, tools, version: None, warmed: false, flights: Arc::default(), pool: Arc::default(), out };
    loop {
        let message = match next_line(&mut input) {
            Line::End => break,
            Line::TooLong => None,
            Line::Text(line) if line.iter().all(u8::is_ascii_whitespace) => continue,
            Line::Text(line) => serde_json::from_slice::<Value>(&line).ok(),
        };
        let (turns, batch) = match message {
            None => (vec![Turn::Reply(failure(Value::Null, PARSE_ERROR, "Parse error"))], false),
            // 2025-03-26 의 묶음
            Some(Value::Array(all)) if !all.is_empty() => (all.iter().map(|one| front.turn(one)).collect(), true),
            Some(one) => (vec![front.turn(&one)], false),
        };
        front.deliver(turns, batch);
    }
    front.flights.wait(EOF_GRACE);
}

/// 지도가 다 지어질 때까지 overview 를 묻는다. 끝 답이 fresh 가 아니면 Err(그 답의 글).
fn warm_up(back: &dyn Backend, cwd: &str, limit: Duration, pause: Duration) -> Result<(), String> {
    let end = Instant::now() + limit;
    loop {
        let got = back.ask(cwd, "overview", &json!({}));
        let data = &got["data"];
        let not_yet = match data["status"].as_str() {
            _ if got["is_error"] == json!(true) => false,
            Some("fresh") => return Ok(()),
            // 문법 읽개의 임시 답(두 빠르기) — 타입 엔진이 끝나 fresh 가 될 때까지 기다린다
            Some("building" | "provisional") => true,
            // 캐시를 올린 서버가 다시 읽는 중 — 곧 fresh 가 된다
            Some("stale") => data["notes"].as_array().is_some_and(|all| all.iter().filter_map(Value::as_str).any(|note| note.contains("re-reading"))),
            _ => false,
        };
        if !not_yet || Instant::now() >= end {
            return Err(got["text"].as_str().unwrap_or("no answer").to_string());
        }
        // 임시 답은 서버가 기다려 주지 않고 바로 돌려주므로 촘촘히 묻는다 — 최종 답이 늦게 알려지지 않게(building 은 서버가 fresh 까지 기다려 준다)
        std::thread::sleep(if data["status"] == "provisional" { pause.min(PROVISIONAL_PAUSE) } else { pause });
    }
}

/// `code-lanes mcp --warm`(재는 틀) — 지도를 지어 두고 서버를 끈다. 표준 출력에는 아무것도 안 쓴다.
fn warm_and_stop(live: &Live, cwd: &str) -> Result<(), String> {
    let done = warm_up(live, cwd, WARM_LIMIT, WARM_PAUSE);
    let stopped = live.0.as_ref().map_or(Ok(()), |daemon| daemon.stop(STOP_LIMIT));
    done.and(stopped)
}

/// `code-lanes mcp`
pub fn run(args: &[String]) -> ExitCode {
    let cwd = std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    match args.get(1..) {
        Some([]) => {
            serve(io::stdin().lock(), io::stdout(), Arc::new(Live(Daemon::from_env())), cwd);
            ExitCode::SUCCESS
        }
        Some([flag]) if flag == "--warm" => match warm_and_stop(&Live(Daemon::from_env()), &cwd) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                eprintln!("code-lanes mcp --warm: {why}");
                ExitCode::from(1)
            }
        },
        _ => {
            eprintln!("usage: code-lanes mcp [--warm]");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::tests::{dir, serve as server, with};
    use crate::daemon::PROTO;
    use serde_json::Map;
    use std::io::Cursor;
    use std::sync::mpsc::{self, Receiver};
    use std::sync::Mutex;
    use std::time::Duration;

    /// 앞문이 표준 출력에 쓴 것
    #[derive(Clone, Default)]
    struct Sink(Arc<Mutex<Vec<u8>>>);

    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("잠금").extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Sink {
        /// 줄마다 JSON 하나여야 한다
        fn lines(&self) -> Vec<Value> {
            let text = String::from_utf8(self.0.lock().expect("잠금").clone()).expect("UTF-8");
            text.lines().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("JSON 아님: {l} ({e})"))).collect()
        }
    }

    /// 부른 것을 적고 정해 둔 답을 내는 가짜 뒤
    struct Fake {
        answer: Value,
        asked: Mutex<Vec<(String, String, Value)>>,
        warmed: mpsc::Sender<String>,
        /// 있으면 `search` 부름은 여기에 무엇이 올 때까지 안 끝난다
        stuck: Option<Mutex<Receiver<()>>>,
    }

    impl Backend for Fake {
        fn ask(&self, cwd: &str, tool: &str, args: &Value) -> Value {
            self.asked.lock().expect("잠금").push((cwd.to_string(), tool.to_string(), args.clone()));
            assert!(tool != "overview" || self.answer["panic"] != json!(true), "가짜 뒤의 panic");
            if let Some(stuck) = self.stuck.as_ref().filter(|_| tool == "search") {
                let _ = stuck.lock().expect("잠금").recv_timeout(Duration::from_secs(20));
            }
            self.answer.clone()
        }
        fn warm(&self, cwd: &str) {
            let _ = self.warmed.send(cwd.to_string());
        }
    }

    fn fake(answer: Value) -> (Arc<Fake>, Receiver<String>) {
        let (warmed, seen) = mpsc::channel();
        (Arc::new(Fake { answer, asked: Mutex::default(), warmed, stuck: None }), seen)
    }

    /// `search` 가 붙잡히는 가짜 뒤와 놓아 주는 손잡이
    fn stuck() -> (Arc<Fake>, mpsc::Sender<()>) {
        let (release, held) = mpsc::channel();
        (Arc::new(Fake { answer: found(), asked: Mutex::default(), warmed: mpsc::channel().0, stuck: Some(Mutex::new(held)) }), release)
    }

    /// 줄을 하나씩 흘려 넣는 입력 — 보내는 쪽을 버리면 끝
    struct Feed(Receiver<String>, Vec<u8>);

    impl std::io::Read for Feed {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let data = self.fill_buf()?;
            let n = data.len().min(buf.len());
            buf[..n].copy_from_slice(&data[..n]);
            self.consume(n);
            Ok(n)
        }
    }

    impl BufRead for Feed {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            if self.1.is_empty() {
                if let Ok(line) = self.0.recv() {
                    self.1 = format!("{line}\n").into_bytes();
                }
            }
            Ok(&self.1)
        }
        fn consume(&mut self, n: usize) {
            self.1.drain(..n);
        }
    }

    /// 돌고 있는 앞문 → (줄 넣기, 나온 것, 끝남)
    fn running(back: Arc<Fake>) -> (mpsc::Sender<String>, Sink, std::thread::JoinHandle<()>) {
        let (lines, input) = mpsc::channel();
        let out = Sink::default();
        let shared = out.clone();
        let front = std::thread::spawn(move || serve(Feed(input, Vec::new()), shared, back, "/r".to_string()));
        (lines, out, front)
    }

    fn wait_lines(out: &Sink, n: usize) -> Vec<Value> {
        for _ in 0..500 {
            let got = out.lines();
            if got.len() >= n {
                return got;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("답 {n}줄이 안 옴: {:?}", out.lines());
    }

    fn cancel(id: Value) -> String {
        json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": id}}).to_string()
    }

    fn found() -> Value {
        json!({"text": "find x@0 fresh | 1\na.py:1 f", "data": {"status": "fresh", "items": []}, "is_error": false})
    }

    /// 줄들을 넣고 입력을 닫은 뒤 나온 메시지들
    /// 도구 부름은 줄기마다 돌아 답 차례가 바뀔 수 있어, 낱 답들은 id 차례로 세운다(id 없는 오류와 묶음은 그대로).
    fn talk_to(back: Arc<Fake>, lines: &[String]) -> Vec<Value> {
        let out = Sink::default();
        let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
        serve(Cursor::new(input.into_bytes()), out.clone(), back, "/r".to_string());
        let mut got = out.lines();
        if got.iter().all(|r| r["id"].is_u64()) {
            got.sort_by_key(|r| r["id"].as_u64());
        }
        got
    }

    fn talk(lines: &[String]) -> Vec<Value> {
        talk_to(fake(found()).0, lines)
    }

    fn request(id: u64, method: &str, params: Value) -> String {
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
    }

    fn initialize(version: &str) -> String {
        request(1, "initialize", json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}))
    }

    fn call(id: u64, tool: &str, args: Value) -> String {
        request(id, "tools/call", json!({"name": tool, "arguments": args}))
    }

    fn code(reply: &Value) -> i64 {
        reply["error"]["code"].as_i64().unwrap_or_else(|| panic!("오류가 아님: {reply}"))
    }

    fn keys(v: &Value) -> Vec<&str> {
        v.as_object().map(Map::keys).map(|k| k.map(String::as_str).collect()).unwrap_or_default()
    }

    #[test]
    fn initialize_negotiates_version() {
        for (asked, got) in [("2024-11-05", "2024-11-05"), ("2025-03-26", "2025-03-26"), ("2025-06-18", "2025-06-18"), ("2025-11-25", "2025-11-25"), ("1999-01-01", "2025-11-25")] {
            let reply = talk(&[initialize(asked)]).remove(0);
            assert_eq!((&reply["jsonrpc"], &reply["id"], &reply["result"]["protocolVersion"]), (&json!("2.0"), &json!(1), &json!(got)), "{reply}");
            assert_eq!(reply["result"]["capabilities"], json!({"tools": {}}));
            assert_eq!(reply["result"]["serverInfo"], json!({"name": "code-lanes", "version": "1.0.0"}));
            assert_eq!(reply["result"]["instructions"], json!(INSTRUCTIONS.trim_end()));
        }
        assert_eq!(talk(&[request(1, "initialize", json!({}))])[0]["result"]["protocolVersion"], json!("2025-11-25"));
        // 짓기는 첫 인사 때 한 번만 미리 건다
        let (back, warmed) = fake(found());
        talk_to(back, &[initialize("2025-11-25"), initialize("2025-11-25")]);
        assert_eq!(warmed.recv_timeout(Duration::from_secs(5)), Ok("/r".to_string()));
        assert!(warmed.recv_timeout(Duration::from_millis(100)).is_err(), "한 번");
    }

    #[test]
    fn initialize_never_answers_a_modern_version() {
        assert_eq!(talk(&[initialize("2026-07-28")])[0]["result"]["protocolVersion"], json!("2025-11-25"));
    }

    #[test]
    fn legacy_result_has_no_modern_fields() {
        let (back, _warmed) = fake(found());
        // Codex 의 옛 꼴 요청에는 판 열쇠 없는 _meta 가 붙는다 — 그것은 새 꼴이 아니다
        let list = request(2, "tools/list", json!({"_meta": {"progressToken": 0}}));
        let asks = request(3, "tools/call", json!({"name": "find", "arguments": {"query": "f"}, "_meta": {"callId": "c", "threadId": "t"}}));
        let got = talk_to(back.clone(), &[initialize("2025-11-25"), list, asks, request(4, "ping", json!({}))]);
        assert_eq!(got.len(), 4);
        for reply in &got {
            for key in ["resultType", "ttlMs", "cacheScope", "_meta"] {
                assert!(!keys(&reply["result"]).contains(&key), "{key}: {reply}");
            }
        }
        assert_eq!(got[1]["result"], json!({"tools": serde_json::from_str::<Value>(TOOLS).expect("tools.json")}));
        assert_eq!(got[2]["result"], json!({"content": [{"type": "text", "text": found()["text"]}], "isError": false, "structuredContent": found()["data"]}));
        assert_eq!(got[3]["result"], json!({}));
        assert_eq!(*back.asked.lock().expect("잠금"), vec![("/r".to_string(), "find".to_string(), json!({"query": "f"}))]);
    }

    #[test]
    fn old_versions_get_no_structured_content() {
        for (version, structured) in [("2024-11-05", false), ("2025-03-26", false), ("2025-06-18", true), ("2025-11-25", true)] {
            let got = talk(&[initialize(version), call(2, "find", json!({"query": "f"}))]);
            assert_eq!(keys(&got[1]["result"]).contains(&"structuredContent"), structured, "{version}");
        }
        // 첫인사 없이 온 부름은 기본 판(2025-11-25)으로 친다
        assert!(keys(&talk(&[call(2, "find", json!({}))])[0]["result"]).contains(&"structuredContent"));
        // 서버가 자료 없이 낸 답
        let (back, _warmed) = fake(json!({"text": "error x: y", "data": null, "is_error": true}));
        let got = talk_to(back, &[call(2, "find", json!({}))]);
        assert_eq!(got[0]["result"], json!({"content": [{"type": "text", "text": "error x: y"}], "isError": true}));
    }

    #[test]
    fn notification_gets_no_reply() {
        let got = talk(&[
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
            json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 9}}).to_string(),
            json!({"jsonrpc": "2.0", "method": "something/unknown"}).to_string(),
            json!({"jsonrpc": "2.0", "method": "tools/call", "params": {"name": "find"}}).to_string(),
            json!({"jsonrpc": "2.0", "id": 5, "result": {}}).to_string(),
            json!({"jsonrpc": "2.0", "id": 6, "error": {"code": -1, "message": "x"}}).to_string(),
            String::new(),
        ]);
        assert_eq!(got, Vec::<Value>::new());
    }

    #[test]
    fn batch_line_gets_batch_reply() {
        let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
        let got = talk(&[format!("[{},{note},{}]", request(1, "ping", json!({})), call(2, "find", json!({}))), format!("[{note}]"), "[]".to_string()]);
        assert_eq!(got.len(), 2, "알림만 든 묶음에는 답이 없다: {got:?}");
        // 부름이 든 묶음은 줄기에서 답해 `[]` 의 오류보다 늦을 수 있다
        let batch = got.iter().find_map(Value::as_array).expect("배열");
        assert_eq!(batch.iter().map(|r| r["id"].clone()).collect::<Vec<_>>(), vec![json!(1), json!(2)]);
        assert_eq!(code(got.iter().find(|r| r.is_object()).expect("오류")), -32600);
    }

    /// 새 꼴 요청 — 요청마다 판과 능력을 싣는다
    fn modern(id: u64, method: &str, version: &str, mut params: Value) -> String {
        params["_meta"] = json!({"io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientCapabilities": {}, "io.modelcontextprotocol/clientInfo": {"name": "t", "version": "0"}});
        request(id, method, params)
    }

    #[test]
    fn discover_answers_modern_shape() {
        let (back, warmed) = fake(found());
        let got = talk_to(back, &[modern(1, "server/discover", "2026-07-28", json!({})), modern(2, "server/discover", "2026-07-28", json!({}))]);
        let want = json!({
            "resultType": "complete",
            "supportedVersions": ["2026-07-28"],
            "capabilities": {"tools": {}},
            "instructions": INSTRUCTIONS.trim_end(),
            "ttlMs": 3600000,
            "cacheScope": "public",
            "_meta": {"io.modelcontextprotocol/serverInfo": {"name": "code-lanes", "version": "1.0.0"}}
        });
        assert_eq!((&got[0]["result"], &got[1]["result"]), (&want, &want));
        assert_eq!(warmed.recv_timeout(Duration::from_secs(5)), Ok("/r".to_string()));
        assert!(warmed.recv_timeout(Duration::from_millis(100)).is_err(), "한 번");
    }

    #[test]
    fn modern_list_and_call_carry_result_type() {
        let list = modern(1, "tools/list", "2026-07-28", json!({}));
        let asks = modern(2, "tools/call", "2026-07-28", json!({"name": "find", "arguments": {"query": "f"}}));
        let got = talk(&[list, asks.clone()]);
        assert_eq!(got[0]["result"], json!({"resultType": "complete", "tools": serde_json::from_str::<Value>(TOOLS).expect("tools.json"), "ttlMs": 3600000, "cacheScope": "public"}));
        let want = json!({"resultType": "complete", "content": [{"type": "text", "text": found()["text"]}], "isError": false, "structuredContent": found()["data"]});
        assert_eq!(got[1]["result"], want);
        // 새 꼴인지는 요청마다 본다 — 앞서 옛 판을 맞췄어도 구조화한 답을 싣는다
        assert_eq!(talk(&[initialize("2024-11-05"), asks])[1]["result"], want);
        // 새 꼴의 윗선 넘은 인자도 새 꼴 답
        let big = modern(3, "tools/call", "2026-07-28", json!({"name": "impact", "arguments": {"since": "x".repeat(40_000)}}));
        assert_eq!(talk(&[big])[0]["result"]["resultType"], json!("complete"));
    }

    #[test]
    fn modern_request_without_meta_is_32602() {
        let version = "io.modelcontextprotocol/protocolVersion";
        let (back, _warmed) = fake(found());
        let got = talk_to(back.clone(), &[
            request(1, "server/discover", json!({})),
            request(2, "server/discover", Value::Null),
            request(3, "server/discover", json!({"_meta": {version: "2026-07-28"}})),
            request(4, "tools/call", json!({"name": "find", "_meta": {version: "2026-07-28"}})),
            request(5, "tools/list", json!({"_meta": {version: 5, "io.modelcontextprotocol/clientCapabilities": {}}})),
        ]);
        assert_eq!(got.iter().map(code).collect::<Vec<_>>(), [-32602; 5]);
        assert!(back.asked.lock().expect("잠금").is_empty());
    }

    #[test]
    fn unsupported_modern_version_is_32022() {
        let (back, _warmed) = fake(found());
        let got = talk_to(back.clone(), &[modern(1, "server/discover", "2025-11-25", json!({})), modern(2, "tools/call", "2099-01-01", json!({"name": "find"}))]);
        for (reply, requested) in got.iter().zip(["2025-11-25", "2099-01-01"]) {
            assert_eq!(code(reply), -32022, "{reply}");
            assert_eq!(reply["error"]["data"], json!({"supported": ["2026-07-28"], "requested": requested}));
        }
        assert!(back.asked.lock().expect("잠금").is_empty());
    }

    #[test]
    fn modern_ping_is_32601() {
        // 새 꼴에는 첫인사도 ping 도 없다
        let got = talk(&[modern(1, "ping", "2026-07-28", json!({})), modern(2, "initialize", "2026-07-28", json!({})), modern(3, "resources/list", "2026-07-28", json!({}))]);
        assert_eq!(got.iter().map(code).collect::<Vec<_>>(), [-32601; 3]);
    }

    #[test]
    fn supported_versions_match_in_discover_and_error() {
        let got = talk(&[modern(1, "server/discover", "2026-07-28", json!({})), modern(2, "server/discover", "1999-01-01", json!({}))]);
        assert_eq!(got[0]["result"]["supportedVersions"], got[1]["error"]["data"]["supported"]);
        assert_eq!(got[0]["result"]["supportedVersions"], json!([MODERN]));
    }

    #[test]
    fn ping_answers_while_a_call_runs() {
        let (back, release) = stuck();
        let (lines, out, front) = running(back);
        lines.send(call(2, "search", json!({"pattern": "x"}))).expect("넣기");
        lines.send(request(3, "ping", json!({}))).expect("넣기");
        assert_eq!(wait_lines(&out, 1)[0]["id"], json!(3), "부름이 도는 중에도 답한다");
        release.send(()).expect("놓기");
        assert_eq!(wait_lines(&out, 2)[1]["id"], json!(2));
        drop(lines);
        front.join().expect("끝");
    }

    #[test]
    fn cancelled_call_gets_no_reply() {
        let (back, release) = stuck();
        let (lines, out, front) = running(back);
        lines.send(call(2, "search", json!({"pattern": "x"}))).expect("넣기");
        // 글 "2" 는 수 2 가 아니다
        lines.send(cancel(json!("2"))).expect("넣기");
        lines.send(call(3, "search", json!({"pattern": "y"}))).expect("넣기");
        lines.send(cancel(json!(3))).expect("넣기");
        lines.send(request(4, "ping", json!({}))).expect("넣기");
        assert_eq!(wait_lines(&out, 1)[0]["id"], json!(4), "취소 알림까지 읽었다");
        release.send(()).expect("놓기");
        release.send(()).expect("놓기");
        drop(lines);
        front.join().expect("끝");
        assert_eq!(out.lines().iter().map(|r| r["id"].clone()).collect::<Vec<_>>(), [json!(4), json!(2)]);
    }

    /// 부름이 쏟아져도 줄기는 윗선까지만 — 넘는 것은 기다리고, 그동안에도 ping 과 취소는 바로 듣는다
    #[test]
    fn calls_over_the_bound_wait_while_ping_and_cancel_answer() {
        let (back, release) = stuck();
        let (lines, out, front) = running(back.clone());
        let asked = || back.asked.lock().expect("잠금").len();
        for id in 0..RUNNING_MAX as u64 {
            lines.send(call(id, "search", json!({"pattern": "x"}))).expect("넣기");
        }
        for _ in 0..500 {
            if asked() == RUNNING_MAX {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        lines.send(call(100, "find", json!({}))).expect("넣기");
        lines.send(call(101, "find", json!({}))).expect("넣기");
        lines.send(cancel(json!(101))).expect("넣기");
        lines.send(request(102, "ping", json!({}))).expect("넣기");
        assert_eq!(wait_lines(&out, 1)[0]["id"], json!(102));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!((asked(), out.lines().len()), (RUNNING_MAX, 1), "자리가 날 때까지 서버에 묻지 않는다");
        // 기다리는 줄까지 차면 바로 알린다
        for id in 200..200 + WAITING_MAX as u64 - 1 {
            lines.send(call(id, "find", json!({}))).expect("넣기");
        }
        let told = wait_lines(&out, 2)[1].clone();
        assert_eq!((&told["id"], &told["result"]["isError"]), (&json!(198 + WAITING_MAX), &json!(true)), "{told}");
        assert!(told["result"]["content"][0]["text"].as_str().is_some_and(|t| t.starts_with("error too_many_calls: ") && t.is_ascii()), "{told}");
        (0..RUNNING_MAX).for_each(|_| release.send(()).expect("놓기"));
        // 101 은 취소, 198+WAITING_MAX 는 거절 — 나머지는 모두 답을 받는다
        let all = wait_lines(&out, 2 + RUNNING_MAX + WAITING_MAX - 1);
        assert!(all.iter().any(|r| r["id"] == json!(100)) && all.iter().all(|r| r["id"] != json!(101)));
        drop(lines);
        front.join().expect("끝");
        assert_eq!((asked(), out.lines().len()), (RUNNING_MAX + WAITING_MAX - 1, 2 + RUNNING_MAX + WAITING_MAX - 1));
    }

    #[test]
    fn batch_with_a_call_does_not_hold_other_lines() {
        let (back, release) = stuck();
        let (lines, out, front) = running(back);
        lines.send(format!("[{},{}]", request(1, "ping", json!({})), call(2, "search", json!({"pattern": "x"})))).expect("넣기");
        lines.send(request(9, "ping", json!({}))).expect("넣기");
        assert_eq!(wait_lines(&out, 1)[0]["id"], json!(9));
        release.send(()).expect("놓기");
        let batch = wait_lines(&out, 2)[1].clone();
        assert_eq!(batch.as_array().map(|a| a.iter().map(|r| r["id"].clone()).collect::<Vec<_>>()), Some(vec![json!(1), json!(2)]));
        drop(lines);
        front.join().expect("끝");
    }

    #[test]
    fn closing_input_ends_soon_with_a_stuck_call() {
        let (back, release) = stuck();
        let (lines, out, front) = running(back);
        lines.send(call(2, "search", json!({"pattern": "x"}))).expect("넣기");
        let closed = std::time::Instant::now();
        drop(lines);
        front.join().expect("끝");
        assert!(closed.elapsed() < Duration::from_secs(8), "{:?}", closed.elapsed());
        assert!(out.lines().is_empty());
        drop(release);
    }

    #[test]
    fn a_panicking_backend_is_an_internal_error() {
        let (back, _warmed) = fake(json!({"panic": true}));
        let got = talk_to(back, &[call(2, "overview", json!({})), request(3, "ping", json!({}))]);
        let failed = got.iter().find(|r| r["id"] == json!(2)).expect("답");
        assert_eq!(code(failed), -32603);
        assert_eq!(got.len(), 2);
    }

    /// 부를 때마다 다음 답을 내는 가짜 뒤(마지막 답은 되풀이)
    struct Steps(Mutex<Vec<Value>>, Mutex<usize>);

    impl Backend for Steps {
        fn ask(&self, _cwd: &str, tool: &str, args: &Value) -> Value {
            assert_eq!((tool, args), ("overview", &json!({})));
            *self.1.lock().expect("잠금") += 1;
            let mut left = self.0.lock().expect("잠금");
            if left.len() > 1 {
                left.remove(0)
            } else {
                left[0].clone()
            }
        }
        fn warm(&self, _cwd: &str) {}
    }

    fn state(status: &str, notes: Value) -> Value {
        json!({"text": format!("overview x@0 {status}"), "data": {"status": status, "notes": notes}, "is_error": false})
    }

    fn warmed(answers: Vec<Value>, limit: Duration) -> (Result<(), String>, usize) {
        let back = Steps(Mutex::new(answers), Mutex::new(0));
        let got = warm_up(&back, "/r", limit, Duration::from_millis(1));
        let asked = *back.1.lock().expect("잠금");
        (got, asked)
    }

    #[test]
    fn warm_fails_on_error_answer() {
        let long = Duration::from_secs(20);
        let error = json!({"text": "error build_failed: x", "data": null, "is_error": true});
        assert_eq!(warmed(vec![error], long), (Err("error build_failed: x".into()), 1));
        let building = || state("building", json!([]));
        assert_eq!(warmed(vec![building(), building(), state("fresh", json!([]))], long), (Ok(()), 3));
        // 문법 읽개의 임시 답(타입 엔진이 아직 읽는다)은 끝이 아니다 — fresh 까지 묻고, 그 사이에 끝나지 않으면 실패
        let provisional = || state("provisional", json!([]));
        assert_eq!(warmed(vec![provisional(), provisional(), state("fresh", json!([]))], long), (Ok(()), 3));
        let (got, asked) = warmed(vec![provisional()], Duration::from_millis(30));
        assert!(got.is_err() && asked > 1, "{got:?} {asked}");
        // 짓기가 실패해 낡은 지도만 있으면 실패
        assert_eq!(warmed(vec![state("stale", json!(["see the log"]))], long), (Err("overview x@0 stale".into()), 1));
        // 캐시를 올린 서버가 다시 읽는 중이면 기다린다
        assert_eq!(warmed(vec![state("stale", json!(["re-reading"])), state("fresh", json!([]))], long), (Ok(()), 2));
        let (got, asked) = warmed(vec![building()], Duration::from_millis(30));
        assert!(got.is_err() && asked > 1, "{got:?} {asked}");
        assert!(warmed(vec![json!({"text": "?", "is_error": false})], long).0.is_err(), "상태가 없는 답");
    }

    #[test]
    fn unknown_method_is_32601() {
        for method in ["resources/list", "prompts/list", "resources/templates/list", "logging/setLevel", "whatever"] {
            let reply = talk(&[request(7, method, json!({}))]).remove(0);
            assert_eq!((code(&reply), &reply["id"]), (-32601, &json!(7)), "{method}");
        }
    }

    #[test]
    fn unknown_tool_is_32602() {
        let (back, _warmed) = fake(found());
        let bad = [
            call(1, "nope", json!({})),
            call(2, "find", json!("x")),
            call(3, "find", json!([1])),
            call(4, "find", Value::Null),
            request(5, "tools/call", json!({})),
        ];
        for reply in talk_to(back.clone(), &bad) {
            assert_eq!(code(&reply), -32602, "{reply}");
        }
        assert!(back.asked.lock().expect("잠금").is_empty());
        talk_to(back.clone(), &[request(6, "tools/call", json!({"name": "impact"}))]);
        assert_eq!(back.asked.lock().expect("잠금")[0].2, json!({}), "arguments 가 없으면 빈 객체");
    }

    #[test]
    fn oversized_arguments_are_a_tool_error() {
        let (back, _warmed) = fake(found());
        // 인코딩 전에는 32KiB 아래지만 인코딩하면 넘는다
        let files = vec!["a/b c.py"; 2000];
        assert!(json!({"files": &files}).to_string().len() < 32 * 1024);
        let reply = talk_to(back.clone(), &[call(1, "impact", json!({"files": files}))]).remove(0);
        assert_eq!(reply["result"]["isError"], json!(true));
        assert_eq!(reply["result"]["content"][0]["text"], json!("error invalid_argument: arguments too large; pass fewer files or use since=<rev>"));
        assert!(back.asked.lock().expect("잠금").is_empty(), "서버에 안 보낸다");
    }

    #[test]
    fn instructions_first_line_stands_alone_in_247_chars() {
        let first = INSTRUCTIONS.lines().next().expect("첫 줄");
        assert!(first.chars().count() <= 247, "{}", first.len());
        for word in ["find", "refs", "impact", "trace"] {
            assert!(first.contains(word), "{word}");
        }
    }

    #[test]
    fn tools_json_is_ascii_and_marked_read_only() {
        assert!(TOOLS.is_ascii() && INSTRUCTIONS.is_ascii());
        let tools: Vec<Value> = serde_json::from_str(TOOLS).expect("tools.json");
        assert!(tools.len() >= 7);
        for tool in &tools {
            assert_eq!(tool["annotations"], json!({"readOnlyHint": true, "destructiveHint": false, "openWorldHint": false}), "{tool}");
            assert_eq!((&tool["inputSchema"]["type"], &tool["inputSchema"]["additionalProperties"]), (&json!("object"), &json!(false)), "{tool}");
        }
    }

    #[test]
    fn stdout_carries_only_json() {
        let huge = format!("\"{}\"", "x".repeat(LINE_MAX + 10));
        let fits = request(3, "ping", json!({"pad": "x".repeat(LINE_MAX - 100)}));
        assert!(fits.len() <= LINE_MAX);
        let got = talk(&["{oops".to_string(), "123".to_string(), huge, fits, r#"{"id":4}"#.to_string(), r#"{"id":{},"method":"ping"}"#.to_string(), call(5, "find", json!({}))]);
        let mut seen: Vec<(i64, Value)> = got.iter().map(|r| (r["error"]["code"].as_i64().unwrap_or(0), r["id"].clone())).collect();
        // 부름(5)의 답은 끝에 온다는 보장이 없다
        seen.sort_by_key(|(_, id)| id == &json!(5));
        assert_eq!(seen, vec![(-32700, Value::Null), (-32600, Value::Null), (-32700, Value::Null), (0, json!(3)), (-32600, json!(4)), (-32600, Value::Null), (0, json!(5))]);
    }

    #[test]
    fn unreachable_server_is_a_tool_error() {
        let cache = dir("mcp-none");
        let live = Live(Ok(Daemon::new(cache.clone(), "/bin/false".into())));
        let want = format!("error daemon_unavailable: could not start the map server. Log: {}", cache.join("daemon.log").display());
        assert_eq!(live.ask("/r", "find", &json!({})), json!({"text": want, "is_error": true}));
        assert_eq!(Live(Err("no home".into())).ask("/r", "find", &json!({}))["is_error"], json!(true));
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn a_refusal_from_the_server_reaches_the_ai() {
        let cache = dir("mcp-refused");
        let exe = std::env::current_exe().expect("실행 파일");
        let fake = server(&cache, with(7, PROTO, &crate::daemon::build_of(&exe).expect("판")));
        let live = Live(Ok(Daemon::new(cache.clone(), exe)));
        let text = "error not_a_git_repo: /x is not inside a git repository.";
        // 서버가 거절에 4xx 를 달아도 다음에 할 일을 적은 글은 AI 에게 간다
        fake.lock().expect("잠금").says = Some((400, json!({"text": text, "data": null, "is_error": true}).to_string()));
        assert_eq!(live.ask("/x", "find", &json!({})), json!({"text": text, "data": null, "is_error": true}));
        fake.lock().expect("잠금").says = Some((403, json!({"text": text}).to_string()));
        assert_eq!(live.ask("/x", "find", &json!({})), json!({"text": text, "is_error": true}), "200 이 아니면 오류");
        // 글이 없는 거절은 정해진 말로
        fake.lock().expect("잠금").says = Some((404, json!({"error": "not_found"}).to_string()));
        let want = format!("error daemon_unavailable: the map server refused the request (HTTP 404). Log: {}", cache.join("daemon.log").display());
        assert_eq!(live.ask("/x", "find", &json!({})), json!({"text": want, "is_error": true}));
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn live_backend_asks_over_the_socket() {
        let cache = dir("mcp-live");
        // 판이 같게 — 가짜 code-lanesd 자리에 이 시험 실행 파일을 댄다(띄울 일은 없다)
        let exe = std::env::current_exe().expect("실행 파일");
        let fake = server(&cache, with(7, PROTO, &crate::daemon::build_of(&exe).expect("판")));
        let live = Live(Ok(Daemon::new(cache.clone(), exe)));
        let got = live.ask("/r x", "find", &json!({"query": "a b"}));
        // 가짜 서버의 답에는 text 가 없다
        assert_eq!(got["is_error"], json!(true));
        assert!(got["text"].as_str().is_some_and(|t| t.starts_with("error daemon_unavailable: the map server sent an unreadable answer. Log: ")), "{got}");
        live.warm("/r x");
        assert_eq!(fake.lock().expect("잠금").asked, ["/api/ask?cwd=%2Fr%20x&tool=find&args=%7B%22query%22%3A%22a%20b%22%7D", "/api/daemon/open?cwd=%2Fr%20x"]);
        let _ = std::fs::remove_dir_all(&cache);
    }
}
