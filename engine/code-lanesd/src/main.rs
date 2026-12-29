//! code-lanesd — the code-lanes map server and map builder.
//!   code-lanesd daemon [--port <PORT>] [--web <web folder>]
//!   code-lanesd graph | build | watch <repo name> <source root> <cache folder> [...]   (build the map data)
//!   code-lanesd draft | check <repo name> <cache folder> ...                             (rules draft / check)

mod answer;
mod asmcache;
mod build;
mod cargocfg;
mod tomlkeys;
mod readers;
mod cli;
mod contracts;
mod daemon;
mod draft;
mod entries;
mod gate;
mod handmap;
mod http;
mod i18n;
mod index;
mod java;
mod links;
mod lowprio;
mod mapbuild;
mod maps;
mod nav;
mod notify;
mod plain;
mod pysrc;
mod refgraph;
mod registry;
mod rescue;
mod routes;
mod rss;
mod rules;
mod runtime;
mod search;
mod searchlist;
mod shlinks;
mod textasm;
mod textgraph;
mod trace;
mod xref;

use http::{Request, Response};
use i18n::{tr, trf};
use index::{Branches, Indexes, View, XREF_MAX};
use maps::{repos, Maps};
use rules::Conf;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, RwLock};
use std::time::Duration;


/// 찾기 명령의 답 — 종료값은 머리에
fn cli_reply(code: i32, text: String) -> Response {
    Response { status: 200, ctype: "text/plain; charset=utf-8", extra: vec![("X-Exit-Code", code.to_string())], body: text.into_bytes() }
}

struct App {
    maps: Maps,
    indexes: Indexes,
    graphs: PathBuf,
    /// 저장소 → 규칙(자리 찾기 · 답 꾸미기). 서버가 도는 중에 put_project · drop_project 로 바뀐다.
    confs: RwLock<HashMap<String, Arc<Conf>>>,
    web: PathBuf,
    home: String,
    trace: trace::Trace,
}

impl trace::Locate for App {
    /// 사건에 다는 자리 — 모듈 · 층 · 흐름 원 · 실행 자리 상자.
    fn locate(&self, repo: &str, rel: &str, is_dir: bool) -> (Value, Value, Value, Value) {
        let Some(conf) = self.conf(repo) else { return (Value::Null, Value::Null, json!([]), json!([])) };
        let map = self.maps.get(repo);
        let empty_ids = std::collections::HashSet::new();
        let node_ids = map.as_ref().map_or(&empty_ids, |m| &m.node_ids);
        let flow_ids = map.as_ref().and_then(|m| m.flow_ids.as_ref());
        let (node, layer) = conf.place(node_ids, rel, is_dir);
        let flow = if is_dir { conf.locate_flow_dir(flow_ids, rel) } else { conf.locate_flow(flow_ids, rel) };
        let opt = |v: Option<String>| v.map_or(Value::Null, Value::String);
        (opt(node), opt(layer), json!(flow), json!(conf.boxes_of(rel, is_dir)))
    }
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

impl App {
    /// 새 띄우기(daemon)의 자리 — 저장소 없이 시작해 put_project 로 하나씩 올린다. 자료는 cache 아래.
    /// 사건 파일은 daemon 이 따로 따라 읽고, 경로는 roots 로 가린다.
    fn for_daemon(cache: PathBuf, web: PathBuf, roots: Arc<dyn trace::Roots>) -> App {
        App {
            maps: Maps::new(cache.clone(), json!({})),
            indexes: Indexes::new(cache.clone(), json!({})),
            graphs: cache.clone(),
            confs: Default::default(),
            web,
            home: "local".into(),
            trace: trace::Trace::with_roots("local", roots),
        }
    }

    fn conf(&self, id: &str) -> Option<Arc<Conf>> {
        self.confs.read().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
    }

    /// 도는 중에 프로젝트를 더하거나 규칙을 바꾼다. 규칙이 잘못이면 아무것도 바꾸지 않는다.
    /// 목록(add_repo)은 마지막 — 목록에서 보이는 순간에는 지도 · 색인 · 규칙이 다 있다.
    fn put_project(&self, id: &str, conf: Value) -> Result<(), String> {
        let loaded = Conf::load(&json!({ id: conf.clone() }), id)?;
        self.maps.put_rules(id, conf.clone());
        self.indexes.put_rules(id, conf);
        self.confs.write().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), Arc::new(loaded));
        maps::add_repo(id);
        Ok(())
    }

    /// 도는 중에 프로젝트를 뺀다 — 목록에서 먼저 빼 새 요청이 들어오지 않게 한 뒤 기억한 것을 버린다.
    fn drop_project(&self, id: &str) {
        maps::remove_repo(id);
        self.confs.write().unwrap_or_else(|e| e.into_inner()).remove(id);
        self.maps.forget(id);
        self.indexes.forget(id);
    }

    fn handle(&self, req: &Request) -> Response {
        let path = req.path.as_str();
        match path {
            "/api/map" | "/api/node" => {
                let repo = req.arg("repo");
                if !repos().contains(&repo) {
                    return Response::error(400, "unknown_repo");
                }
                let Some(map) = self.maps.get(repo) else { return Response::error(404, "no_graph") };
                if path == "/api/map" {
                    return Response { status: 200, ctype: http::JSON, extra: Vec::new(), body: map.body().to_vec() };
                }
                match maps::node_view(&map.payload, req.arg("id")) {
                    Some(view) => Response::json(200, &view),
                    None => Response::error(404, "unknown_node"),
                }
            }
            "/api/servers" => Response::json(200, &json!({ "home": self.home })),
            "/api/repos" => Response::json(200, &json!({ "repos": repos() })),
            _ if path.starts_with("/api/trace/") => self.traced(req),
            "/api/nav" | "/api/symbols" | "/api/files" | "/api/locate" | "/api/xref" | "/api/impact" | "/api/branches" => self.indexed(req),
            _ if path.starts_with("/api/") => Response::error(404, "not_found"),
            _ => self.file(path),
        }
    }

    /// 찾기 명령 하나를 서버 안에서 돌린다. project = 새 방식에서 부른 폴더가 든 프로젝트.
    fn cli(&self, req: &Request, project: Option<(&'static str, PathBuf)>, lang: i18n::Lang) -> Response {
        let api = |endpoint: &str, query: &[(&str, String)]| {
            let reply = self.handle(&Request::inner(endpoint, query));
            (reply.status, reply.body)
        };
        let cwd = match req.arg("cwd") {
            "" => std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|_| "/".into()),
            given => given.to_string(),
        };
        let argv: Vec<String> = req.args("a").into_iter().map(String::from).collect();
        let (code, text) = cli::Cli { api: &api, maps: &self.maps, cwd, project, lang }.run(&argv);
        cli_reply(code, text)
    }

    /// 실시간 길(stream 은 serve 가 따로) — 저장소를 주면 그 저장소 화면 차례.
    fn traced(&self, req: &Request) -> Response {
        let repo = Some(req.arg("repo")).filter(|r| !r.is_empty());
        if repo.is_some_and(|r| !repos().contains(&r)) {
            return Response::error(400, "unknown_repo");
        }
        self.trace_view(req)
    }

    /// traced 의 본문 — 저장소 검사는 부르는 쪽(새 방식은 등록부로 본다).
    fn trace_view(&self, req: &Request) -> Response {
        let repo = Some(req.arg("repo")).filter(|r| !r.is_empty());
        let st = self.trace.lock();
        match req.path.as_str() {
            "/api/trace/recent" => {
                let n = match req.arg("n") {
                    "" => 200,
                    text => text.trim().parse::<i64>().unwrap_or(200),
                };
                Response::json(200, &json!(st.recent(n.clamp(0, trace::KEEP as i64) as usize, repo)))
            }
            "/api/trace/agents" => Response::json(200, &st.agent_names()),
            "/api/trace/tests" => match repo {
                Some(r) => Response::json(200, &st.test_summary(r)),
                None => Response::error(400, "unknown_repo"),
            },
            _ => Response::error(404, "not_found"),
        }
    }

    /// stream 의 본문 — 저장소 검사는 부르는 쪽. beat 는 한 번 깨어날 때마다(길어야 15초) 부른다.
    fn follow(&self, req: &Request, head: &str, sock: &mut impl std::io::Write, beat: &mut dyn FnMut()) {
        let repo = Some(req.arg("repo")).filter(|r| !r.is_empty());
        let asked = http::header(head, "last-event-id");
        let (mut last, mut last_ver) = {
            let st = self.trace.lock();
            let top = st.top(repo);
            (asked.and_then(|v| v.parse::<u64>().ok()).map_or(top, |v| v.min(top)), repo.and_then(|r| st.ver.get(r).copied()).unwrap_or(0))
        };
        let head = "HTTP/1.0 200 OK\r\nServer: code-lanes\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-store\r\nX-Accel-Buffering: no\r\n\r\nretry: 2000\n\n";
        if sock.write_all(head.as_bytes()).is_err() {
            return;
        }
        loop {
            beat();
            let (events, ver) = self.trace.wait(last, Duration::from_secs(15), repo, last_ver);
            let mut out = String::new();
            if let Some(r) = repo.filter(|_| ver > last_ver) {
                last_ver = ver;
                let meta = self.maps.get(r).map_or(json!({"repo": r, "built_at": null, "graph_commit": null, "graph_basis": null}), |m| {
                    json!({"repo": r, "built_at": m.payload["built_at"], "graph_commit": m.payload["graph_commit"], "graph_basis": m.payload["graph_basis"]})
                });
                out.push_str(&format!("event: map\ndata: {meta}\n\n"));
            }
            if let Some((n, _)) = events.last() {
                last = *n;
            }
            for (n, e) in &events {
                out.push_str(&format!("id: {n}\ndata: {e}\n\n"));
            }
            if out.is_empty() {
                out.push_str(": ping\n\n");
            }
            if sock.write_all(out.as_bytes()).is_err() {
                return; // 화면이 연결을 끊었다
            }
        }
    }

    /// 색인을 보는 길.
    fn indexed(&self, req: &Request) -> Response {
        let (path, repo) = (req.path.as_str(), req.arg("repo"));
        let Some(conf) = self.conf(repo) else { return Response::error(400, "unknown_repo") };
        let conf = conf.as_ref();
        let map = self.maps.get(repo);
        let branches = Branches::load(&self.graphs, repo);
        if path == "/api/branches" {
            return Response::json(200, &index::branches_view(branches.as_ref(), map.as_deref(), conf));
        }
        let clean = |p: &str| p.trim().strip_prefix("./").unwrap_or(p.trim()).to_string();
        let paths: Vec<String> = req.args("path").into_iter().map(clean).filter(|p| !p.is_empty()).collect();
        if path == "/api/impact" && paths.is_empty() {
            return Response::error(400, "empty_path");
        }
        let (Some(map), Some(idx)) = (map, self.indexes.get(repo)) else { return Response::error(404, "no_graph") };
        let view = View { map: &map, conf, idx: &idx, branches: branches.as_ref() };
        let rel = clean(req.arg("path"));
        if path == "/api/locate" {
            return if rel.is_empty() { Response::error(400, "empty_path") } else { Response::json(200, &view.locate(&rel)) };
        }
        let (default, max) = if path == "/api/files" || path == "/api/symbols" { (30, 200) } else { (10, XREF_MAX) };
        let n = req.arg("n").trim().parse::<i64>().map_or(default, |n| n.clamp(1, max)) as usize;
        let body = match path {
            "/api/nav" => {
                let q = req.arg("q").trim();
                if q.is_empty() {
                    return Response::error(400, "empty_query");
                }
                let depth = req.arg("depth").trim().parse::<usize>().map_or(3, |d| d.clamp(1, 8));
                let dir = req.arg("dir");
                let trace = nav::Trace { view: &view, each: n };
                trace.view(q, depth, dir != "down", dir != "up")
            }
            "/api/impact" => view.impact_view(&paths, n),
            "/api/xref" => match (req.arg("sym").trim(), req.arg("field").trim(), req.arg("node").trim()) {
                ("", "", "") if rel.is_empty() => return Response::error(400, "empty_query"),
                ("", "", "") => view.file_view(&rel, n),
                ("", "", node) => view.node_contracts(node, n),
                ("", field, _) => view.field_view(field, n),
                (sym, _, _) => view.sym_view(sym, n),
            },
            _ => match req.arg("q").trim() {
                "" => return Response::error(400, "empty_query"),
                q => view.search(path == "/api/files", q, n, req.arg("listed") == "1", req.arg("exact") == "1"),
            },
        };
        Response::json(200, &body)
    }

    fn file(&self, path: &str) -> Response {
        let not_found = || Response::error(404, "not_found");
        let decoded = http::unquote(path, false);
        let mut rel = decoded.trim_start_matches('/');
        if let Some((first, rest)) = rel.split_once('/').or(Some((rel, ""))) {
            if repos().contains(&first) {
                rel = rest;
            }
        }
        let rel = if rel.is_empty() { "index.html" } else { rel };
        if rel.contains('\0') || rel.split('/').any(|seg| seg == "..") {
            return not_found();
        }
        let Ok(full) = self.web.join(rel).canonicalize() else { return not_found() };
        if !full.starts_with(&self.web) || full == self.web || !full.is_file() {
            return not_found();
        }
        match std::fs::read(&full) {
            Ok(body) => Response { status: 200, ctype: content_type(&full), extra: Vec::new(), body },
            Err(_) => not_found(),
        }
    }
}

/// 한 물음의 답. 만들다 panic 해도 서버는 살고 그 물음만 500.
fn answer(app: &App, req: &Request) -> Response {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.handle(req))).unwrap_or_else(|_| Response::error(500, "internal_error"))
}

/// 오래 도는 줄기의 한 차례 — panic 해도 그 줄기는 계속 돈다(release 가 unwind 라, 줄기가 죽으면 조용히 낡은 답을 준다).
fn survive(what: &str, f: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err() {
        eprintln!("{}", trf("code-lanesd: {} 가운데 panic — 다음 차례에 다시 한다", &[&what]));
    }
}

// i18n:old-begin — 지도 짓기 · 컴파일러 색인 변환 명령. 환경 변수 CODE_LANES_LANG 을 보지 않고 늘 한국어다.
fn usage() -> String {
    "usage: code-lanesd daemon [--port <port>] [--web <web folder>]\n       code-lanesd graph|build|watch <repo name> <source root> <cache folder> [...]\n       code-lanesd draft <repo name> <cache folder> [--out <rules file>]
       code-lanesd check <repo name> <cache folder> <rules file>".into()
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().map(String::as_str) == Some("daemon") {
        args.next();
        return run_daemon(args);
    }
    if let Some(cmd @ ("draft" | "check")) = args.peek().map(String::as_str) {
        // 규칙 초안: code-lanesd draft <저장소 이름> <캐시 폴더> [--out <규칙 파일>] · 규칙 검사: code-lanesd check <저장소 이름> <캐시 폴더> <규칙 파일>
        // 공개판의 사람 글 기본은 영어(CODE_LANES_LANG=ko 로 한국어) — 옛 방식의 늘 한국어는 아니다
        i18n::set_default(i18n::Lang::from_env());
        let cmd = cmd.to_string();
        args.next();
        let rest: Vec<String> = args.collect();
        let usage = "usage: code-lanesd draft <repo name> <cache folder> [--out <rules file>]\n       code-lanesd check <repo name> <cache folder> <rules file>";
        return match (cmd.as_str(), rest.as_slice()) {
            ("draft", [repo, cache]) => draft::draft(Path::new(cache), repo, None),
            ("draft", [repo, cache, flag, out]) if flag == "--out" => draft::draft(Path::new(cache), repo, Some(Path::new(out))),
            ("check", [repo, cache, rules]) => {
                if !draft::check(Path::new(cache), repo, Path::new(rules))? {
                    std::process::exit(1);
                }
                Ok(())
            }
            _ => Err(usage.into()),
        };
    }
    if let Some(cmd @ ("graph" | "build" | "watch")) = args.peek().map(String::as_str) {
        // 지도 자료(graph.json)를 만든다 — build.rs. watch 는 build 뒤 바뀐 파일의 언어만 다시 읽는다
        let cmd = cmd.to_string();
        args.next();
        let opts = build::Opts::parse(&cmd, args)?;
        // 이 프로세스는 짓기만 한다 — 같은 기계의 다른 서비스가 CPU · 디스크를 원하면 양보한다(CODE_LANES_NICE=0 이면 끔)
        lowprio::this_thread();
        return if cmd == "watch" { build::watch(&opts) } else { build::once(&opts) };
    }
    Err(usage())
}

// i18n:old-end
/// 화면 폴더 고르기 — --web 으로 준 것이 틀리면 실패. 안 줬는데 못 찾으면 없는 자리(화면 없이 뜬다)
fn resolve_web(given: Option<PathBuf>, found: Option<PathBuf>) -> Result<PathBuf, String> {
    let usable = |web: &Path| {
        let full = web.canonicalize().map_err(|e| trf("web 폴더 {}: {} — --web 으로 알려 준다", &[&web.display(), &e]))?;
        if !full.join("index.html").is_file() {
            return Err(trf("web 폴더 {} 에 index.html 이 없음", &[&full.display()]));
        }
        Ok(full)
    };
    match given {
        Some(web) => usable(&web),
        None => Ok(found.and_then(|web| usable(&web).ok()).unwrap_or_else(|| daemon::NO_WEB.into())),
    }
}

/// 새 띄우기: code-lanesd daemon [--port <P>] [--web <web 폴더>] — 프로세스 전체를 바꾸는 것(umask · chdir · 환경)은 여기서만 하고,
/// 줄기를 만들기 전에 한다(daemon::start 는 시험도 부른다).
fn run_daemon(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut cfg = daemon::Config::from_env()?;
    // 새 방식만 환경 변수 CODE_LANES_LANG(기본 영어)을 읽는다 — 이 프로세스의 서버 로그 · 짓기 알림 · 답의 기본 언어
    i18n::set_default(cfg.lang);
    let usage = tr("쓰는 법: code-lanesd daemon [--port <포트, 0 = 빈 포트>] [--web <web 폴더>]");
    let mut web = None;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(|| usage.clone())?;
        match flag.as_str() {
            "--port" => cfg.port = value.parse().map_err(|_| usage.clone())?,
            "--web" => web = Some(PathBuf::from(value)),
            _ => return Err(trf("모르는 인자 {} — {}", &[&flag, &usage])),
        }
    }
    // 아래에서 / 로 옮기기 전에 절대 경로로
    cfg.web = resolve_web(web, Some(cfg.web))?;
    if cfg.web == Path::new(daemon::NO_WEB) {
        eprintln!("{}", tr("code-lanesd: web 폴더를 못 찾아 화면 없이 뜸 — --web 으로 알려 줄 수 있다"));
    }
    // SAFETY: umask 는 메모리를 만지지 않는다
    unsafe { libc::umask(0o077) };
    gate::scrub_process_env();
    // 실을 띄우기 전에
    std::env::set_var("PATH", gate::with_tool_dirs(&std::env::var_os("PATH").unwrap_or_default(), std::env::var_os("HOME").as_deref().map(Path::new)));
    build::limit_arenas();
    build::limit_thp();
    std::env::set_current_dir("/").map_err(|e| trf("/ 로 못 옮김: {}", &[&e]))?;
    maps::set_repos(&json!({}));
    let tmp = cfg.cache_dir.join("tmp");
    maps::set_scratch_dir(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    daemon::catch_signals();
    match daemon::start(cfg) {
        Ok(handle) => {
            eprintln!("{}", trf("code-lanesd: 소켓 {} · http://127.0.0.1:{}/", &[&handle.socket().display(), &handle.port()]));
            handle.wait();
            Ok(())
        }
        Err(daemon::StartError::AlreadyRunning) => {
            eprintln!("code-lanesd: already running");
            Ok(())
        }
        Err(daemon::StartError::Other(why)) => Err(why),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("code-lanesd: {why}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 전역 저장소 목록(maps::repos)을 읽거나 바꾸는 시험은 모두 이 자물쇠를 잡는다(한 시험이 바꾸는 동안 다른 시험이 읽지 않게).
    pub(crate) static REPO_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn repo_test() -> std::sync::MutexGuard<'static, ()> {
        REPO_TEST.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("code-lanes-legacy-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("임시 폴더");
        dir
    }

    /// 기본 저장소 둘 — 이름을 시험에 적지 않고 목록에서 받는다(REPO_TEST 를 잡고 부른다).
    fn defaults() -> [&'static str; 2] {
        [repos()[0], repos()[1]]
    }

    fn put_file(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().expect("부모")).expect("폴더");
        std::fs::write(&path, text).expect("쓰기");
    }

    /// 옛 방식 답을 굳히는 자료 — <캐시 폴더>/src 에 원본, <캐시 폴더>/<기본 저장소 첫째>/graph-out 에 그래프.
    /// 돌려주는 것 = 규칙(layers.json 꼴, 열쇠는 기본 저장소 둘).
    fn legacy_fixture(graphs: &Path) -> Value {
        let [first, second] = defaults();
        let src = graphs.join("src");
        put_file(src.join("a/x.py"), "def main(job):\n    run({\"job_id\": job})\n\n\ndef boot():\n    run({\"job_id\": 0})\n");
        put_file(src.join("b/z.py"), "def run(d):\n    save(d[\"job_id\"])\n    fmt(d)\n\n\ndef save(v):\n    return v\n\n\ndef fmt(d):\n    return d\n");
        let out = graphs.join(first).join("graph-out");
        put_file(out.join(".graph_root"), &format!("{}\n", src.display()));
        let mut nodes = refgraph::file_nodes(&["a/x.py", "b/z.py"].map(String::from));
        for (file, name, line) in [("a/x.py", "main", 1), ("a/x.py", "boot", 5), ("b/z.py", "run", 1), ("b/z.py", "save", 6), ("b/z.py", "fmt", 10)] {
            nodes.push(json!({"id": format!("{file}#{name}"), "label": format!("{name}()"), "source_file": file, "file_type": "code", "source_location": format!("L{line}")}));
        }
        let call = |from: &str, to: &str, line: u32| json!({"source": from, "target": to, "relation": "calls", "confidence": "EXTRACTED", "source_file": from.split('#').next(), "source_location": format!("L{line}")});
        let links = json!([call("a/x.py#main", "b/z.py#run", 2), call("a/x.py#boot", "b/z.py#run", 6), call("b/z.py#run", "b/z.py#save", 2), call("b/z.py#run", "b/z.py#fmt", 3)]);
        put_file(out.join("graph.json"), &json!({"nodes": nodes, "links": links, "built_at_commit": "c"}).to_string());
        let conf = json!({
            "default_layer": "app",
            "layers": [{"id": "app", "label": "app"}, {"id": "lib", "label": "lib"}],
            "rules": [{"match": "a/", "layer": "app", "module": "a", "split": "file"}, {"match": "b/", "layer": "lib", "module": "b"}],
            "flow": {"stages": [{"id": "s1", "label": "들머리"}, {"id": "s2", "label": "바탕"}],
                "rules": [{"match": "a/", "stage": "s1", "node": "a", "label": "A"}, {"match": "b/", "stage": "s2", "node": "b", "label": "B"}],
                "lanes": [], "edges": [], "pass": {}, "alone": {}},
            "contracts": {"scope": ["a/", "b/"]},
        });
        json!({first: conf.clone(), second: conf})
    }

    /// 소켓 · 감시 실 없이 만든 서버 — 사건 파일은 없는 자리.
    fn legacy_app(graphs: &Path, rules: &Value) -> App {
        App {
            maps: Maps::new(graphs.to_path_buf(), rules.clone()),
            indexes: Indexes::new(graphs.to_path_buf(), rules.clone()),
            graphs: graphs.to_path_buf(),
            confs: RwLock::new(repos().iter().map(|r| (r.to_string(), Arc::new(Conf::load(rules, r).expect("규칙")))).collect()),
            web: graphs.to_path_buf(),
            home: "21".into(),
            trace: trace::Trace::new(&Value::Null, "/nonexistent"),
        }
    }

    fn ask(app: &App, path: &str, query: &[(&str, &str)]) -> Response {
        let query: Vec<(&str, String)> = query.iter().map(|(k, v)| (*k, v.to_string())).collect();
        // 찾기 명령은 새 방식에서는 서버(daemon)가 프로젝트를 붙여 부른다 — 여기서는 프로젝트 없이 한국어로
        if path == "/api/cli" {
            return app.cli(&Request::inner(path, &query), None, i18n::Lang::Ko);
        }
        app.handle(&Request::inner(path, &query))
    }

    /// 굳혀 둔 물음과 그 답. 지도 본문의 만든 때(답에서 하나뿐인 시각)는 꼴만 보고 "T" 로 바꾼다.
    fn legacy_replies(app: &App) -> Vec<(&'static str, Response)> {
        let [first, second] = defaults();
        let mut map = ask(app, "/api/map", &[("repo", first)]);
        assert_eq!(map.status, 200);
        let body = String::from_utf8(map.body).expect("utf-8");
        let built = serde_json::from_str::<Value>(&body).expect("json")["built_at"].as_str().expect("built_at").to_string();
        assert!(regex::Regex::new(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}[+-]\d{4}$").expect("정규식").is_match(&built), "{built}");
        let stamp = format!("\"built_at\":\"{built}\"");
        assert_eq!(body.matches(&stamp).count(), 1);
        map.body = body.replace(&stamp, "\"built_at\":\"T\"").into_bytes();
        let flow = serde_json::from_slice::<Value>(&map.body).expect("json")["flow"]["nodes"][0]["id"].as_str().expect("흐름 원").to_string();
        vec![
            ("repos", ask(app, "/api/repos", &[])),
            ("map", map),
            ("map-no-graph", ask(app, "/api/map", &[("repo", second)])),
            ("map-unknown", ask(app, "/api/map", &[("repo", "nope")])),
            ("node", ask(app, "/api/node", &[("repo", first), ("id", &flow)])),
            ("xref-sym", ask(app, "/api/xref", &[("repo", first), ("sym", "run")])),
            ("xref-field", ask(app, "/api/xref", &[("repo", first), ("field", "job_id")])),
            ("xref-node", ask(app, "/api/xref", &[("repo", first), ("node", &flow)])),
            ("xref-path", ask(app, "/api/xref", &[("repo", first), ("path", "a/x.py")])),
            ("xref-empty", ask(app, "/api/xref", &[("repo", first)])),
            ("cli-sym", ask(app, "/api/cli", &[("cwd", "/"), ("a", "sym"), ("a", "run"), ("a", "--repo"), ("a", first)])),
        ]
    }

    /// impact 답을 굳히는 자료 — 고친 파일(app/a.py)을 보는 시험 · 부르는 파일의 시험 · 그 자료 칸을 읽는 파일(다른 맨 위 폴더 svc/)의 시험 · 고친 시험 파일.
    /// 기본 저장소 둘째는 규칙만 달라(wide_files 1) 넓음으로 걸린다. 돌려주는 것 = 규칙.
    fn impact_fixture(graphs: &Path) -> Value {
        let [first, second] = defaults();
        let src = graphs.join("src");
        let code = [
            ("app/a.py", "def save(job):\n    pack({\"job_id\": job})\n\n\ndef pack(d):\n    return d\n", &[("save", 1), ("pack", 5)][..]),
            ("app/b.py", "def run():\n    save(1)\n", &[("run", 1)][..]),
            ("app/c.py", "def boot():\n    run()\n", &[("boot", 1)][..]),
            ("app/d.py", "def again():\n    save(2)\n", &[("again", 1)][..]),
            ("svc/r.py", "def read_job(d):\n    return d[\"job_id\"]\n", &[("read_job", 1)][..]),
            ("tests/test_a.py", "def test_save():\n    save(3)\n", &[("test_save", 1)][..]),
            ("tests/test_b.py", "def test_run():\n    run()\n", &[("test_run", 1)][..]),
            ("tests/test_r.py", "def test_read():\n    read_job({})\n", &[("test_read", 1)][..]),
            ("tests/test_edit.py", "def test_edit():\n    pass\n", &[("test_edit", 1)][..]),
        ];
        let files: Vec<String> = code.iter().map(|c| c.0.to_string()).collect();
        let mut nodes = refgraph::file_nodes(&files);
        for (file, text, defs) in code {
            put_file(src.join(file), text);
            for (name, line) in defs {
                nodes.push(json!({"id": format!("{file}#{name}"), "label": format!("{name}()"), "source_file": file, "file_type": "code", "source_location": format!("L{line}")}));
            }
        }
        let call = |from: &str, to: &str| json!({"source": from, "target": to, "relation": "calls", "confidence": "EXTRACTED", "source_file": from.split('#').next(), "source_location": "L2"});
        let links = json!([
            call("app/b.py#run", "app/a.py#save"), call("app/c.py#boot", "app/b.py#run"), call("app/d.py#again", "app/a.py#save"),
            call("tests/test_a.py#test_save", "app/a.py#save"), call("tests/test_b.py#test_run", "app/b.py#run"), call("tests/test_r.py#test_read", "svc/r.py#read_job"),
        ]);
        let graph = json!({"nodes": nodes, "links": links, "built_at_commit": "c"}).to_string();
        for repo in [first, second] {
            let out = graphs.join(repo).join("graph-out");
            put_file(out.join(".graph_root"), &format!("{}\n", src.display()));
            put_file(out.join("graph.json"), &graph);
        }
        let conf = json!({
            "default_layer": "app",
            "layers": [{"id": "app", "label": "app"}],
            "rules": [{"match": "app/", "layer": "app", "module": "app"}, {"match": "tests/", "layer": "app", "module": "tests"}, {"match": "svc/", "layer": "app", "module": "svc"}],
            "flow": {"stages": [{"id": "s1", "label": "들머리"}], "rules": [{"match": "app/", "stage": "s1", "node": "app", "label": "A"}], "lanes": [], "edges": [], "pass": {}, "alone": {}},
            "contracts": {"scope": ["app/", "svc/"]},
        });
        let mut narrow = conf.clone();
        narrow["impact"] = json!({"wide_files": 1});
        json!({first: conf, second: narrow})
    }

    /// 고친 파일 · 고친 시험 · 지도에 없는 파일을 한 번에 묻는다
    const IMPACT_PATHS: [&str; 3] = ["app/a.py", "tests/test_edit.py", "nope.py"];

    #[test]
    fn resolve_web_never_returns_empty() {
        let dir = temp("web");
        std::fs::write(dir.join("index.html"), "<p>").unwrap();
        let (none, full) = (PathBuf::from(daemon::NO_WEB), dir.canonicalize().unwrap());
        // 못 찾았으면 없는 자리
        for found in [None, Some(PathBuf::new()), Some(dir.join("nope"))] {
            assert_eq!(resolve_web(None, found).unwrap(), none);
        }
        assert_eq!(resolve_web(None, Some(dir.clone())).unwrap(), full);
        assert_eq!(resolve_web(Some(dir.clone()), None).unwrap(), full);
        // --web 으로 준 것이 틀리면 찾은 것이 있어도 실패
        for bad in [PathBuf::new(), dir.join("nope")] {
            assert!(resolve_web(Some(bad), Some(dir.clone())).is_err());
        }
        std::fs::remove_file(dir.join("index.html")).unwrap();
        assert!(resolve_web(Some(dir.clone()), None).unwrap_err().contains("index.html"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// /api/impact 의 답 바이트 — 속(까닭 · 시험 고르기)을 옮기는 동안 바뀌면 안 된다. 기대값은 옮기기 전 코드가 낸 것.
    #[test]
    fn impact_view_bytes_unchanged() {
        let _repos = repo_test();
        let [first, second] = defaults();
        let dir = temp("impact");
        let rules = impact_fixture(&dir);
        let app = legacy_app(&dir, &rules);
        let get = |repo: &str| {
            let mut query = vec![("repo", repo)];
            query.extend(IMPACT_PATHS.map(|p| ("path", p)));
            ask(&app, "/api/impact", &query)
        };
        let (wide, narrow) = (get(first), get(second));
        let text = |r: &Response| String::from_utf8(r.body.clone()).expect("utf-8");
        // 자료가 까닭 갈래를 다 지나는지 — 빈 답을 굳히면 아무것도 지키지 못한다
        for why in ["고친 시험 파일", "봄 → app/a.py", "부르는 파일 app/b.py 의 시험", "자료 칸 job_id 을 읽는 svc/r.py 의 시험", "\"wide\":false"] {
            assert!(text(&wide).contains(why), "{why}: {}", text(&wide));
        }
        for why in ["\"wide\":true", "부르거나 읽는 파일 3"] {
            assert!(text(&narrow).contains(why), "{why}: {}", text(&narrow));
        }
        assert!(!text(&narrow).contains("의 시험"), "{}", text(&narrow));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn impact_rows_without_contracts_ignores_readers() {
        let _repos = repo_test();
        let [first, _] = defaults();
        let dir = temp("impact-reads");
        let rules = impact_fixture(&dir);
        let app = legacy_app(&dir, &rules);
        let idx = app.indexes.get(first).expect("색인");
        let rows = |with| idx.impact_rows(&["app/a.py".to_string()], 10, with);
        let (with, without) = (rows(true), rows(false));
        assert!(with.tests.contains_key("tests/test_r.py") && with.reach == 3 && with.contracts.len() == 1, "{:?}", with.tests);
        assert!(!without.tests.contains_key("tests/test_r.py") && without.reach == 2 && without.contracts.is_empty(), "{:?}", without.tests);
        assert!(without.tests.contains_key("tests/test_a.py") && without.tests.contains_key("tests/test_b.py"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_repos_keeps_file_order() {
        // 목록을 통째로 바꾸는 유일한 시험 — 늘 기본 둘을 함께 넣는다(trace.rs 시험이 기본 둘에 기대고 이 자물쇠를 안 잡는다)
        let _repos = repo_test();
        let [a, b] = defaults();
        maps::set_repos(&json!({b: {}, "_doc": "x", "zz": {}, a: {}}));
        let first = repos();
        maps::set_repos(&json!({"zz": {}, a: {}, b: {}}));
        let second = repos();
        maps::set_repos(&json!({a: {}, b: {}}));
        assert_eq!(first, [b, "zz", a]);
        assert_eq!(second, ["zz", a, b]);
    }

    #[test]
    fn repo_added_after_start_is_served() {
        let _repos = repo_test();
        let [first, second] = defaults();
        let dir = temp("added");
        let rules = legacy_fixture(&dir);
        let app = legacy_app(&dir, &rules);
        // 같은 그래프를 새 이름의 프로젝트로 하나 더
        let from = dir.join(first).join("graph-out");
        for name in ["graph.json", ".graph_root"] {
            put_file(dir.join("t2-added").join("graph-out").join(name), &std::fs::read_to_string(from.join(name)).expect("읽기"));
        }
        let status = |path: &str, query: &[(&str, &str)]| ask(&app, path, query).status;
        let react = || legacy_replies(&app).into_iter().find(|(n, _)| *n == "map").map(|(_, r)| r.body).expect("지도");
        let listed = || -> Value { serde_json::from_slice(&ask(&app, "/api/repos", &[]).body).expect("json") };
        assert_eq!(status("/api/map", &[("repo", "t2-added")]), 400);
        let before = react();
        // 규칙이 잘못이면 아무것도 안 바뀐다
        assert!(app.put_project("t2-bad", json!({"flow": {"skip_re": "("}})).is_err());
        assert!(!repos().contains(&"t2-bad") && app.conf("t2-bad").is_none());
        app.put_project("t2-added", rules[first].clone()).expect("올리기");
        assert_eq!(status("/api/map", &[("repo", "t2-added")]), 200);
        assert_eq!(status("/api/xref", &[("repo", "t2-added"), ("sym", "run")]), 200);
        assert_eq!(listed(), json!({"repos": [first, second, "t2-added"]}));
        assert_eq!(react(), before, "다른 프로젝트의 답은 그대로");
        app.drop_project("t2-added");
        assert_eq!(status("/api/map", &[("repo", "t2-added")]), 400);
        assert_eq!(status("/api/xref", &[("repo", "t2-added"), ("sym", "run")]), 400);
        assert_eq!(listed(), json!({"repos": [first, second]}));
        let (one, two) = (maps::add_repo("t2-added"), maps::add_repo("t2-added"));
        assert!(std::ptr::eq(one, two));
        assert!(maps::remove_repo("t2-added") && !maps::remove_repo("t2-added"));
        assert_eq!(repos(), [first, second]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 읽지 않는 파일의 원 · 흐름에서 뺀 파일의 원은 찾기의 원 답을 고르지 않는다 — 원이 걸리면 이름을 찾지 않아 함수 답이 사라졌다.
    /// 그 파일은 파일 줄에 나온다. 파일 줄은 읽는 파일이 먼저이고 읽지 않는 파일은 남는 자리에 든다.
    #[test]
    fn files_listed_without_reading_hide_no_find_answer() {
        let _repos = repo_test();
        let [first, second] = defaults();
        let dir = temp("find");
        let out = dir.join(first).join("graph-out");
        put_file(out.join(".graph_root"), &format!("{}\n", dir.display()));
        let code = ["app/main.py", "lib/util.py", "lib/__init__.py", "tests/test_logo.py"];
        let mut unread: Vec<String> = (0..12).map(|i| format!("assets/logo_{i:02}.png")).collect();
        unread.extend(["lib/notes.md", "lib/util_guide.md", "tests/config_loader_fixture.txt"].map(String::from));
        let mut nodes = refgraph::file_nodes(&code.map(String::from));
        nodes.extend(refgraph::unread_nodes(&unread));
        for (file, name, line) in [("app/main.py", "load_logo", 2), ("app/main.py", "fastest_path", 5), ("lib/util.py", "config_loader", 1), ("lib/util.py", "notes_reader", 4)] {
            nodes.push(json!({"id": format!("{file}#{name}"), "label": format!("{name}()"), "source_file": file, "file_type": "code", "source_location": format!("L{line}")}));
        }
        let links = json!([{"source": "app/main.py#load_logo", "target": "lib/util.py#config_loader", "relation": "calls", "confidence": "EXTRACTED", "source_file": "app/main.py", "source_location": "L3"}]);
        put_file(out.join("graph.json"), &json!({"nodes": nodes, "links": links, "built_at_commit": "c"}).to_string());
        // 새 띄우기가 올리는 것과 같은 자동 초안 규칙
        let conf = draft::auto_rules(&dir, first).expect("초안")[first].clone();
        let app = legacy_app(&dir, &json!({first: conf.clone(), second: conf}));
        let find = |word: &str| -> Vec<String> {
            let r = ask(&app, "/api/cli", &[("cwd", "/"), ("a", "find"), ("a", word), ("a", "--repo"), ("a", first)]);
            String::from_utf8(r.body).expect("utf-8").lines().map(String::from).collect()
        };
        // 옛 방식은 요청이 영어를 말해도 한국어 그대로다(언어는 새 방식에서만 정한다)
        let asked_en = ask(&app, "/api/cli", &[("cwd", "/"), ("lang", "en"), ("a", "find"), ("a", "logo"), ("a", "--repo"), ("a", first)]);
        assert_eq!(String::from_utf8(asked_en.body).expect("utf-8").lines().map(String::from).collect::<Vec<_>>(), find("logo"));
        let at = |lines: &[String], head: &str| lines.iter().position(|l| l.starts_with(head)).unwrap_or_else(|| panic!("{head} 없음: {lines:#?}"));
        let circles = |lines: &[String]| lines.iter().filter(|l| l.contains("flow:")).cloned().collect::<Vec<_>>();
        // 읽지 않는 파일 · 시험 파일만 낱말에 걸리면 원 답 없이 이름 답이 나온다
        for (word, name) in [("logo", "이름 app/main.py:2 · load_logo()"), ("config_loader", "이름 lib/util.py:1 · config_loader()"),
            ("notes", "이름 lib/util.py:4 · notes_reader()"), ("test", "이름 app/main.py:5 · fastest_path()")]
        {
            let got = find(word);
            at(&got, name);
            assert_eq!(circles(&got), Vec::<String>::new(), "find {word}: {got:#?}");
        }
        // 파일 줄: 읽는 파일이 그림 12개에 밀려 빠지지 않고, 읽지 않는 파일도 남는 자리에 나온다
        let logo = find("logo");
        assert!(at(&logo, "파일 tests/test_logo.py ") < at(&logo, "파일 assets/logo_00.png "), "{logo:#?}");
        at(&find("config_loader"), "파일 tests/config_loader_fixture.txt ");
        at(&find("notes"), "파일 lib/notes.md ");
        // 코드 원이 걸리면 '걸린 파일' 칸은 코드만, 읽지 않는 파일은 원 아래 파일 줄에
        for (word, hits) in [("lib", " · lib/util.py, lib/__init__.py"), ("util", " · lib/util.py")] {
            let got = find(word);
            let found = circles(&got);
            assert!(found.len() == 1 && found[0].ends_with(hits), "find {word}: {got:#?}");
            at(&got, "lib/util_guide.md ");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 손 규칙: 읽지 않는 파일만 든 폴더가 코드 원의 '자리(prefixes)'에 더해지면, 그 폴더 이름으로 찾을 때 원이 걸려 함수 답이 사라진다.
    #[test]
    fn unread_folders_add_no_place_to_a_code_circle() {
        let _repos = repo_test();
        let [first, second] = defaults();
        let dir = temp("places");
        let out = dir.join(first).join("graph-out");
        put_file(out.join(".graph_root"), &format!("{}\n", dir.display()));
        let mut nodes = refgraph::file_nodes(&["skin/a/x.py", "skin/top.py", "lib/util.py"].map(String::from));
        nodes.extend(refgraph::unread_nodes(&["skin/_notes/dwsync.xml", "media/a.png"].map(String::from)));
        for (file, name, line) in [("lib/util.py", "notes_reader", 1), ("lib/util.py", "media_path", 4)] {
            nodes.push(json!({"id": format!("{file}#{name}"), "label": format!("{name}()"), "source_file": file, "file_type": "code", "source_location": format!("L{line}")}));
        }
        put_file(out.join("graph.json"), &json!({"nodes": nodes, "links": [], "built_at_commit": "c"}).to_string());
        // 폴더마다 나누는 규칙(하위 폴더는 윗원에 앉는다)과, 폴더 둘을 한 원에 모은 규칙
        let conf = json!({"flow": {"stages": [{"id": "s1", "label": "들머리"}, {"id": "s2", "label": "바탕"}],
            "rules": [{"match": "skin/", "stage": "s1", "node": "skin", "label": "스킨", "split": "dir"}, {"match": ["lib/", "media/"], "stage": "s2", "node": "lib", "label": "바탕"}],
            "lanes": [], "edges": [], "pass": {}, "alone": {}}});
        let app = legacy_app(&dir, &json!({first: conf.clone(), second: conf}));
        for (word, name, file) in [("notes", "이름 lib/util.py:1 · notes_reader()", "파일 skin/_notes/dwsync.xml "), ("media", "이름 lib/util.py:4 · media_path()", "파일 media/a.png ")] {
            let r = ask(&app, "/api/cli", &[("cwd", "/"), ("a", "find"), ("a", word), ("a", "--repo"), ("a", first)]);
            let got = String::from_utf8(r.body).expect("utf-8");
            assert!(got.lines().any(|l| l.starts_with(name)) && got.lines().any(|l| l.starts_with(file)) && !got.contains("flow:"), "find {word}: {got}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn api_bodies_carry_the_map_and_repeat_on_a_second_server() {
        let _repos = repo_test();
        let dir = temp("bodies");
        let rules = legacy_fixture(&dir);
        let replies = legacy_replies(&legacy_app(&dir, &rules));
        // 빈 답을 굳히지 않게 — 자료가 정말 실렸는지 먼저 본다
        let json_of = |name: &str| -> Value {
            let (_, r) = replies.iter().find(|(n, _)| *n == name).expect("물음");
            serde_json::from_slice(&r.body).unwrap_or(Value::Null)
        };
        let status = |name: &str| replies.iter().find(|(n, _)| *n == name).map(|(_, r)| r.status);
        let map = json_of("map");
        assert!(map["edges"].as_array().is_some_and(|e| !e.is_empty()), "{map}");
        assert_eq!(map["flow"]["nodes"].as_array().map(Vec::len), Some(2), "{map}");
        assert_eq!(map["graph_basis"], "작업 사본", "{map}");
        assert_eq!(status("node"), Some(200));
        let sym = json_of("xref-sym");
        assert!(sym["items"][0]["callers_total"].as_u64() >= Some(2) && sym["items"][0]["callees_total"].as_u64() >= Some(2), "{sym}");
        let field = json_of("xref-field");
        assert!(field["indexed"] == true && field["total"].as_u64() >= Some(1), "{field}");
        let node = json_of("xref-node");
        assert!(node["indexed"] == true && node["partners"].as_array().is_some_and(|p| !p.is_empty()), "{node}");
        let cli = &replies.iter().find(|(n, _)| *n == "cli-sym").expect("cli").1;
        assert_eq!(cli.extra, [("X-Exit-Code", "0".to_string())], "{}", String::from_utf8_lossy(&cli.body));
        let here = dir.to_string_lossy();
        for (name, r) in &replies {
            assert!(!String::from_utf8_lossy(&r.body).contains(here.as_ref()), "{name} 에 임시 경로가 샘");
        }
        // 같은 폴더의 두 번째 서버는 캐시 파일에서 읽어도 같은 답(상태 · 내용 꼴 · 덧붙인 머리 · 본문)
        let again = legacy_replies(&legacy_app(&dir, &rules));
        let bytes = |all: &[(&'static str, Response)]| all.iter().map(|(n, r)| (*n, r.status, r.ctype, r.extra.clone(), r.body.clone())).collect::<Vec<_>>();
        assert_eq!(bytes(&again), bytes(&replies));
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── 화면의 사람 글: 영어 표에서 빠진 것 · t() 밖에 남은 한글을 잡는다(web/app.js · web/index.html) ──
    // app.js 는 표 셋(EN · SERVER · DRAFT)을 `// i18n:table` ~ `// i18n:table-end` 로 감싼다. 열쇠는 한국어 글이다.
    // 표 밖의 한글 글줄은 t('…') 의 첫 값이어야 한다. 서버가 보낸 자료와 견주는 줄만 끝에 `i18n:data` 를 달아 면제한다.

    #[derive(Clone, Copy, PartialEq)]
    enum Tk {
        Str,
        Tpl,
        Re,
        Id,
        Num,
        P,
    }

    fn is_hangul(c: char) -> bool {
        matches!(c, '\u{ac00}'..='\u{d7a3}' | '\u{3131}'..='\u{3163}')
    }

    /// JS 글 → (종류, 글, 줄). 주석 · 공백은 뺀다. 문법을 다 읽지는 않고 글줄 · 정규식 · 이름 · 부호만 가른다.
    fn js_tokens(src: &str) -> Vec<(Tk, String, usize)> {
        let c: Vec<char> = src.chars().collect();
        let starts = |i: usize, s: &str| s.chars().enumerate().all(|(k, ch)| c.get(i + k) == Some(&ch));
        let newlines = |a: usize, b: usize| c[a..b.min(c.len())].iter().filter(|&&x| x == '\n').count();
        let (mut i, mut line, mut last) = (0usize, 1usize, String::new());
        let mut out = Vec::new();
        while i < c.len() {
            let ch = c[i];
            if ch == '\n' {
                line += 1;
                i += 1;
            } else if matches!(ch, ' ' | '\t' | '\r') {
                i += 1;
            } else if starts(i, "//") {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            } else if starts(i, "/*") {
                let mut j = i + 2;
                while j < c.len() && !starts(j, "*/") {
                    j += 1;
                }
                line += newlines(i, j + 2);
                i = j + 2;
            } else if matches!(ch, '\'' | '"' | '`') {
                let (mut j, mut depth) = (i + 1, 0);
                loop {
                    assert!(j < c.len(), "닫히지 않은 글줄 (줄 {line})");
                    if c[j] == '\\' {
                        j += 2;
                        continue;
                    }
                    if ch == '`' {
                        if starts(j, "${") {
                            depth += 1;
                            j += 2;
                            continue;
                        }
                        if depth > 0 {
                            depth -= usize::from(c[j] == '}');
                            j += 1;
                            continue;
                        }
                    }
                    if c[j] == ch {
                        break;
                    }
                    j += 1;
                }
                out.push((if ch == '`' { Tk::Tpl } else { Tk::Str }, c[i + 1..j].iter().collect(), line));
                line += newlines(i, j + 1);
                i = j + 1;
                last = "x".into();
            } else if ch == '/'
                && (last.is_empty()
                    || ["return", "typeof", "case", "of", "in", "new", "delete", "void", "else", "do"].contains(&last.as_str())
                    || (last.chars().count() == 1 && "(,=:[!&|?{};+-*%<>~^}".contains(last.as_str())))
            {
                let (mut j, mut class) = (i + 1, false);
                loop {
                    assert!(j < c.len(), "닫히지 않은 정규식 (줄 {line})");
                    if c[j] == '\\' {
                        j += 2;
                        continue;
                    }
                    match c[j] {
                        '[' => class = true,
                        ']' => class = false,
                        '/' if !class => break,
                        _ => {}
                    }
                    j += 1;
                }
                j += 1;
                while j < c.len() && c[j].is_alphabetic() {
                    j += 1;
                }
                out.push((Tk::Re, c[i..j].iter().collect(), line));
                i = j;
                last = "x".into();
            } else if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' || ch as u32 >= 0x80 {
                let mut j = i;
                while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_' || c[j] == '$' || c[j] as u32 >= 0x80) {
                    j += 1;
                }
                last = c[i..j].iter().collect();
                out.push((Tk::Id, last.clone(), line));
                i = j;
            } else if ch.is_ascii_digit() {
                let mut j = i;
                while j < c.len() && (c[j].is_alphanumeric() || c[j] == '_' || c[j] == '.') {
                    j += 1;
                }
                last = c[i..j].iter().collect();
                out.push((Tk::Num, last.clone(), line));
                i = j;
            } else {
                last = ch.to_string();
                out.push((Tk::P, last.clone(), line));
                i += 1;
            }
        }
        out
    }

    /// 글줄 속 `\x` → `x`
    fn unquote(s: &str) -> String {
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            match (c, c == '\\') {
                (_, true) => out.extend(it.next()),
                _ => out.push(c),
            }
        }
        out
    }

    /// 글 속 `{n}` · `{n:하나:여럿}` → (번호, 낱말꼴인가)
    fn holes(s: &str) -> Vec<(usize, bool)> {
        let c: Vec<char> = s.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < c.len() {
            if c[i] == '{' {
                let digits: String = c[i + 1..].iter().take_while(|d| d.is_ascii_digit()).collect();
                let at = i + 1 + digits.len();
                if let (false, Some(&next)) = (digits.is_empty(), c.get(at)) {
                    let n: usize = digits.parse().expect("숫자");
                    if next == '}' {
                        out.push((n, false));
                        i = at;
                    } else if next == ':' {
                        let body: String = c[at + 1..].iter().take_while(|&&x| x != '}').collect();
                        if body.matches(':').count() == 1 && !body.contains('{') && c.get(at + 1 + body.chars().count()) == Some(&'}') {
                            out.push((n, true));
                            i = at + 1 + body.chars().count();
                        }
                    }
                }
            }
            i += 1;
        }
        out
    }

    /// 여는 태그 `<이름 가 나="값" 다>` → [(속성, 값)]
    fn html_attrs(tag: &str) -> Vec<(String, String)> {
        let c: Vec<char> = tag.trim_start_matches('<').trim_end_matches('>').chars().collect();
        let mut i = c.iter().position(|x| x.is_whitespace()).unwrap_or(c.len());
        let mut out = Vec::new();
        while i < c.len() {
            if c[i].is_whitespace() || c[i] == '/' {
                i += 1;
                continue;
            }
            let name: String = c[i..].iter().take_while(|x| !x.is_whitespace() && **x != '=' && **x != '/').collect();
            i += name.chars().count();
            let mut value = String::new();
            if c.get(i) == Some(&'=') {
                i += 1;
                let quote = c.get(i).copied().filter(|q| *q == '"' || *q == '\'');
                i += usize::from(quote.is_some());
                let end = |x: &char| quote.map_or(x.is_whitespace(), |q| *x == q);
                value = c[i.min(c.len())..].iter().take_while(|x| !end(x)).collect();
                i += value.chars().count() + usize::from(quote.is_some());
            }
            out.push((name, value));
        }
        out
    }

    #[test]
    fn web_text_has_english() {
        let app = include_str!("../../../web/app.js");
        let html = include_str!("../../../web/index.html");
        let lines: Vec<&str> = app.lines().collect();
        let mut problems: Vec<String> = Vec::new();

        // 표 범위
        let mut ranges: Vec<(String, usize, usize)> = Vec::new();
        for (k, l) in lines.iter().enumerate() {
            if let (Some(rest), true) = (l.trim_start().strip_prefix("const "), l.contains("// i18n:table") && !l.contains("i18n:table-end")) {
                ranges.push((rest.split_whitespace().next().unwrap_or("").to_string(), k + 1, 0));
            }
            if l.contains("// i18n:table-end") {
                ranges.last_mut().expect("i18n:table-end 앞에 표 시작이 없다").2 = k + 1;
            }
        }
        for want in ["EN", "SERVER", "DRAFT"] {
            assert!(ranges.iter().any(|r| r.0 == want && r.2 > r.1), "{want} 표를 `// i18n:table` ~ `// i18n:table-end` 로 감싸야 한다");
        }
        let table = |ln: usize| ranges.iter().find(|r| r.1 <= ln && ln <= r.2).map(|r| r.0.as_str());

        let toks = js_tokens(app);
        let is_p = |k: usize, p: &str| toks.get(k).is_some_and(|t| t.0 == Tk::P && t.1 == p);
        let mut pairs: Vec<(String, String, String)> = Vec::new(); // (표, 한국어 열쇠, 영어)
        let mut used: Vec<(String, usize, usize)> = Vec::new(); // (t() 의 열쇠, 줄, 넘긴 값 수)
        for (k, (kind, w, ln)) in toks.iter().enumerate() {
            let ln = *ln;
            if let Some(name) = table(ln) {
                if *kind == Tk::Str && is_p(k + 1, ":") {
                    match toks.get(k + 2) {
                        Some((Tk::Str, v, _)) => pairs.push((name.to_string(), unquote(w), unquote(v))),
                        _ => problems.push(format!("줄 {ln}: {name} 표의 값이 글줄 하나가 아니다 — {w}")),
                    }
                }
                continue;
            }
            if *kind == Tk::Id && w == "t" {
                let dotted = k > 0 && is_p(k - 1, ".");
                let spread = dotted && k >= 3 && is_p(k - 2, ".") && is_p(k - 3, ".");
                if (dotted && !spread) || is_p(k + 1, ":") || (k > 0 && toks[k - 1].1 == "function") {
                    continue; // 점 뒤 이름 · 객체 열쇠 · 정의
                }
                if !is_p(k + 1, "(") {
                    problems.push(format!("줄 {ln}: 이름 t 가 t() 부름이 아닌 자리에 있다(t() 를 가린다) — {}", lines[ln - 1].trim()));
                    continue;
                }
                // 첫 값은 글줄 하나, 그 뒤 쉼표로 넘긴 값 수를 센다
                let first = toks.get(k + 2).filter(|t| t.0 == Tk::Str);
                let after = toks.get(k + 3).filter(|t| t.0 == Tk::P && (t.1 == "," || t.1 == ")"));
                let (Some(first), Some(_)) = (first, after) else {
                    problems.push(format!("줄 {ln}: t() 의 첫 값이 글줄 하나가 아니다 — {}", lines[ln - 1].trim()));
                    continue;
                };
                let (mut depth, mut vals, mut j) = (0i32, 0usize, k + 3);
                while let Some(t) = toks.get(j) {
                    if t.0 == Tk::P {
                        match t.1.as_str() {
                            "(" | "[" | "{" => depth += 1,
                            ")" | "]" | "}" if depth == 0 => break,
                            ")" | "]" | "}" => depth -= 1,
                            "," if depth == 0 && !(toks.get(j + 1).is_some_and(|n| n.0 == Tk::P && n.1 == ")")) => vals += 1,
                            _ => {}
                        }
                    }
                    j += 1;
                }
                used.push((unquote(&first.1), ln, vals));
                continue;
            }
            if matches!(kind, Tk::Str | Tk::Tpl) && w.chars().any(is_hangul) {
                let in_t = k >= 2 && is_p(k - 1, "(") && toks[k - 2].0 == Tk::Id && toks[k - 2].1 == "t";
                if !in_t && !lines[ln - 1].contains("i18n:data") {
                    problems.push(format!("줄 {ln}: t() 밖의 한글 글줄 — {}", lines[ln - 1].trim()));
                }
            }
        }
        // Re 와 Num 은 읽기만 한다(한글 정규식은 서버 글 꼴을 푸는 자리라 면제)
        assert!(toks.iter().any(|t| t.0 == Tk::Re) && toks.iter().any(|t| t.0 == Tk::Num && t.1.chars().all(|c| c.is_ascii_digit() || c == '.')), "읽개가 정규식 · 숫자를 가르지 못했다");

        let en: Vec<&(String, String, String)> = pairs.iter().filter(|p| p.0 == "EN").collect();
        assert!(en.len() > 100, "영어 표가 비었다({})", en.len());
        for (i, p) in pairs.iter().enumerate() {
            if pairs[..i].iter().any(|q| q.0 == p.0 && q.1 == p.1) {
                problems.push(format!("{} 표에 같은 열쇠가 두 번: {}", p.0, p.1));
            }
            if p.2.chars().any(is_hangul) {
                problems.push(format!("{} 표의 영어에 한글이 있다: {} → {}", p.0, p.1, p.2));
            }
            if p.2.trim().is_empty() {
                problems.push(format!("{} 표의 영어가 비었다: {}", p.0, p.1));
            }
        }
        let known = |key: &str| en.iter().find(|p| p.1 == key).map(|p| p.2.as_str());

        // t() 가 쓰는 열쇠는 표에 있어야 하고, 값 자리({n})는 넘긴 값 수 안이어야 한다
        for (key, ln, vals) in &used {
            let ko = key.split("##").next().unwrap_or(key);
            let Some(eng) = known(key) else {
                problems.push(format!("줄 {ln}: 영어 표에 없는 글 — {key}"));
                continue;
            };
            let (hk, he) = (holes(ko), holes(eng));
            let most = hk.iter().chain(he.iter()).map(|h| h.0).max();
            if most.is_some_and(|n| n >= *vals) {
                problems.push(format!("줄 {ln}: {{{}}} 를 채울 값이 모자라다({vals}개 넘김) — {key}", most.unwrap_or(0)));
            }
            for (n, _) in &hk {
                if !he.iter().any(|(m, _)| m == n) {
                    problems.push(format!("영어에 {{{n}}} 가 없다 — {key}"));
                }
            }
            for (n, plural) in &he {
                if !plural && !hk.iter().any(|(m, _)| m == n) {
                    problems.push(format!("영어에만 있는 {{{n}}} 는 낱말꼴({{{n}:하나:여럿}})이어야 한다 — {key}"));
                }
            }
        }

        // index.html: 글은 data-i18n 인 태그 바로 안에, 속성의 한글은 data-i18n-attr 에 적힌 것만. 열쇠는 적힌 그대로
        let mut html_keys: Vec<String> = Vec::new();
        let mut rest = html;
        let mut marked = false; // 바로 앞 태그가 data-i18n 인가
        while !rest.is_empty() {
            let at = html.len() - rest.len();
            let line = html[..at].matches('\n').count() + 1;
            if let Some(r) = rest.strip_prefix("<!--") {
                rest = &r[r.find("-->").map_or(r.len(), |e| e + 3)..];
                marked = false;
            } else if rest.starts_with('<') {
                let end = rest.find('>').expect("닫히지 않은 태그") + 1;
                let tag = &rest[..end];
                let attrs = html_attrs(tag);
                let listed: Vec<&str> = attrs.iter().filter(|a| a.0 == "data-i18n-attr").flat_map(|a| a.1.split_whitespace()).collect();
                for (name, value) in attrs.iter().filter(|a| a.1.chars().any(is_hangul)) {
                    if !listed.contains(&name.as_str()) {
                        problems.push(format!("index.html 줄 {line}: 속성 {name} 의 한글이 data-i18n-attr 에 없다 — {value}"));
                    } else if known(value).is_none() {
                        problems.push(format!("index.html 줄 {line}: 영어 표에 없는 속성 글 — {value}"));
                    } else {
                        html_keys.push(value.clone());
                    }
                }
                marked = !tag.starts_with("</") && attrs.iter().any(|a| a.0 == "data-i18n");
                rest = &rest[end..];
            } else {
                let end = rest.find('<').unwrap_or(rest.len());
                let text = &rest[..end];
                if text.chars().any(is_hangul) {
                    if !marked {
                        problems.push(format!("index.html 줄 {line}: data-i18n 이 없는 태그 안의 한글 — {}", text.trim()));
                    } else if known(text).is_none() {
                        problems.push(format!("index.html 줄 {line}: 영어 표에 없는 글(앞뒤 빈칸까지 같아야 한다) — {text:?}"));
                    } else {
                        html_keys.push(text.to_string());
                    }
                }
                marked = marked && text.trim().is_empty();
                rest = &rest[end..];
            }
        }

        // 쓰이지 않는 열쇠(글을 고치고 표를 안 고친 것)
        for p in &en {
            if !used.iter().any(|u| u.0 == p.1) && !html_keys.contains(&p.1) {
                problems.push(format!("영어 표에 있으나 쓰이지 않는 글 — {}", p.1));
            }
        }
        assert!(problems.is_empty(), "화면 글의 두 언어 표에 {}곳 걸렸다:\n{}", problems.len(), problems.join("\n"));
    }

    // ── 서버의 사람 글: 영어 표(i18n.rs 의 EN · NOTES)와 소스의 tr() · trf() · kof() 열쇠가 맞는지 ──
    // 옮긴 파일에서 한글이 든 글줄은 tr · trf · kof 의 첫 값이어야 한다. 그 밖의 한글은 줄 끝에 `i18n:data`(지도 자료 · 서버가 읽어 맞추는 글 · 입력 낱말),
    // 또는 `i18n:old-begin` ~ `i18n:old-end` 사이(옛 방식 전용 명령 — 환경을 보지 않고 늘 한국어)여야 한다.

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Rk {
        Str,
        Id,
        P,
    }

    /// 글줄 속 이스케이프를 푼다(\n \t \\ \" \u{..} \x.. 와 줄 끝 \)
    fn rs_unescape(raw: &str) -> String {
        let c: Vec<char> = raw.chars().collect();
        let (mut out, mut i) = (String::new(), 0);
        while i < c.len() {
            if c[i] != '\\' {
                out.push(c[i]);
                i += 1;
                continue;
            }
            i += 1;
            match c.get(i).copied() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('0') => out.push('\0'),
                Some('u') => {
                    let body: String = c[i + 2..].iter().take_while(|x| **x != '}').collect();
                    out.extend(u32::from_str_radix(&body, 16).ok().and_then(char::from_u32));
                    i += 2 + body.chars().count();
                }
                Some('x') => {
                    out.extend(u32::from_str_radix(&c[i + 1..i + 3].iter().collect::<String>(), 16).ok().and_then(char::from_u32));
                    i += 2;
                }
                Some('\n') => {
                    while c.get(i + 1).is_some_and(|x| x.is_whitespace()) {
                        i += 1;
                    }
                }
                Some(other) => out.push(other),
                None => {}
            }
            i += 1;
        }
        out
    }

    /// Rust 글 → (종류, 글, 줄). 주석 · 공백 · 글자 · 숫자는 뺀다. 글줄(보통 · raw · 바이트)은 이스케이프를 푼 글로 낸다.
    fn rs_tokens(src: &str) -> Vec<(Rk, String, usize)> {
        let c: Vec<char> = src.chars().collect();
        let (mut out, mut i, mut line) = (Vec::new(), 0usize, 1usize);
        while i < c.len() {
            let ch = c[i];
            if ch == '\n' {
                line += 1;
                i += 1;
            } else if ch.is_whitespace() {
                i += 1;
            } else if ch == '/' && c.get(i + 1) == Some(&'/') {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            } else if ch == '/' && c.get(i + 1) == Some(&'*') {
                let mut depth = 0;
                while i < c.len() {
                    if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                        depth += 1;
                        i += 2;
                    } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                        depth -= 1;
                        i += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        line += usize::from(c[i] == '\n');
                        i += 1;
                    }
                }
            } else if ch == '"' || ((ch == 'r' || ch == 'b') && matches!(c.get(i + 1), Some('"' | '#' | 'r')) && is_rs_string_start(&c, i)) {
                // 글줄: 앞의 b · r · # 을 읽고 닫는 따옴표를 찾는다
                let start_line = line;
                let mut j = i;
                while matches!(c[j], 'b' | 'r') {
                    j += 1;
                }
                let raw = c[i..j].contains(&'r');
                let hashes = c[j..].iter().take_while(|x| **x == '#').count();
                j += hashes + 1;
                let begin = j;
                loop {
                    match c.get(j) {
                        None => break,
                        Some('\\') if !raw => {
                            line += usize::from(c.get(j + 1) == Some(&'\n'));
                            j += 2;
                        }
                        Some('"') if c[j + 1..].iter().take(hashes).filter(|x| **x == '#').count() == hashes => break,
                        Some(x) => {
                            line += usize::from(*x == '\n');
                            j += 1;
                        }
                    }
                }
                let body: String = c[begin..j.min(c.len())].iter().collect();
                out.push((Rk::Str, if raw { body } else { rs_unescape(&body) }, start_line));
                i = j + 1 + hashes;
            } else if ch == '\'' {
                // 글자 'x' · '\n' 이거나 수명 'a
                let escaped = c.get(i + 1) == Some(&'\\');
                let closes = if escaped { c[i + 2..].iter().position(|x| *x == '\'').map(|p| i + 2 + p) } else { Some(i + 2).filter(|k| c.get(*k) == Some(&'\'')) };
                i = closes.map_or(i + 1, |k| k + 1);
            } else if ch.is_alphabetic() || ch == '_' {
                let word: String = c[i..].iter().take_while(|x| x.is_alphanumeric() || **x == '_').collect();
                i += word.chars().count();
                out.push((Rk::Id, word, line));
            } else if ch.is_ascii_digit() {
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit)) {
                    i += 1;
                }
            } else {
                out.push((Rk::P, ch.to_string(), line));
                i += 1;
            }
        }
        out
    }

    /// r"..." · r#"..."# · b"..." · br"..." 의 시작인가(r#ident 같은 것은 아니다)
    fn is_rs_string_start(c: &[char], i: usize) -> bool {
        let mut j = i;
        while matches!(c.get(j), Some('b' | 'r')) && j < i + 2 {
            j += 1;
        }
        let hashes = c[j..].iter().take_while(|x| **x == '#').count();
        c.get(j + hashes) == Some(&'"')
    }

    #[test]
    fn every_server_text_has_english() {
        // (이름, 소스) — 새 방식에서 사람에게 보이는 글이 있는 파일. 여기 든 파일이 전부다.
        let files: [(&str, &str); 21] = [
            ("cli.rs", include_str!("cli.rs")),
            ("build.rs", include_str!("build.rs")),
            ("readers.rs", include_str!("readers.rs")),
            ("rescue.rs", include_str!("rescue.rs")),
            ("java.rs", include_str!("java.rs")),
            ("index.rs", include_str!("index.rs")),
            ("maps.rs", include_str!("maps.rs")),
            ("mapbuild.rs", include_str!("mapbuild.rs")),
            ("nav.rs", include_str!("nav.rs")),
            ("registry.rs", include_str!("registry.rs")),
            ("daemon.rs", include_str!("daemon.rs")),
            ("main.rs", include_str!("main.rs")),
            ("draft.rs", include_str!("draft.rs")),
            ("handmap.rs", include_str!("handmap.rs")),
            ("links.rs", include_str!("links.rs")),
            ("refgraph.rs", include_str!("refgraph.rs")),
            ("xref.rs", include_str!("xref.rs")),
            ("contracts.rs", include_str!("contracts.rs")),
            ("rules.rs", include_str!("rules.rs")),
            ("daemon/serve.rs", include_str!("daemon/serve.rs")),
            ("code-lanes/main.rs", include_str!("../../code-lanes/src/main.rs")),
        ];
        let mut problems: Vec<String> = Vec::new();
        let mut used: Vec<(String, &str, String, usize, usize)> = Vec::new(); // (열쇠, 호출, 파일, 줄, 넘긴 값 수)
        for (name, src) in files {
            let lines: Vec<&str> = src.lines().collect();
            // 옛 방식 전용 영역
            let mut old = vec![false; lines.len() + 2];
            let mut inside = false;
            for (k, l) in lines.iter().enumerate() {
                inside |= l.contains("i18n:old-begin");
                old[k + 1] = inside;
                inside &= !l.contains("i18n:old-end");
            }
            let toks = rs_tokens(src);
            let is_p = |k: usize, p: &str| toks.get(k).is_some_and(|t| t.0 == Rk::P && t.1 == p);
            for (k, (kind, w, ln)) in toks.iter().enumerate() {
                let ln = *ln;
                // 시험 모듈부터는 읽지 않는다
                if *kind == Rk::P && w == "#" && is_p(k + 1, "[") && toks.get(k + 2).is_some_and(|t| t.1 == "cfg") && toks.get(k + 4).is_some_and(|t| t.1 == "test") && (k + 7..=k + 11).any(|j| toks.get(j).is_some_and(|t| t.1 == "mod")) {
                    break;
                }
                if *kind == Rk::Id && matches!(w.as_str(), "tr" | "trf" | "kof") && is_p(k + 1, "(") && !is_p(k.wrapping_sub(1), ".") && toks.get(k.wrapping_sub(1)).is_none_or(|t| t.1 != "fn") {
                    let first = toks.get(k + 2).filter(|t| t.0 == Rk::Str);
                    let Some(first) = first else {
                        problems.push(format!("{name}:{ln}: {w}() 의 첫 값이 글줄 하나가 아니다 — {}", lines[ln - 1].trim()));
                        continue;
                    };
                    // 넘긴 값 수: tr 은 0 개, trf · kof 는 `, &[값, …])`
                    let nargs = if w == "tr" {
                        if !is_p(k + 3, ")") {
                            problems.push(format!("{name}:{ln}: tr() 는 값을 받지 않는다(trf 를 쓴다) — {}", lines[ln - 1].trim()));
                        }
                        0
                    } else if is_p(k + 3, ",") && is_p(k + 4, "&") && is_p(k + 5, "[") {
                        let (mut depth, mut commas, mut j, mut any) = (0i32, 0usize, k + 6, false);
                        while let Some(t) = toks.get(j) {
                            if t.0 == Rk::P {
                                match t.1.as_str() {
                                    "(" | "[" | "{" => depth += 1,
                                    ")" | "}" => depth -= 1,
                                    "]" if depth == 0 => break,
                                    "]" => depth -= 1,
                                    "," if depth == 0 && !is_p(j + 1, "]") => commas += 1,
                                    _ => {}
                                }
                            }
                            any |= !(t.0 == Rk::P && t.1 == "," && depth == 0);
                            j += 1;
                        }
                        usize::from(any) + commas
                    } else {
                        problems.push(format!("{name}:{ln}: {w}() 의 값은 `, &[…]` 로 넘긴다 — {}", lines[ln - 1].trim()));
                        continue;
                    };
                    used.push((first.1.clone(), if w == "kof" { "kof" } else { "tr" }, name.to_string(), ln, nargs));
                    continue;
                }
                if *kind == Rk::Str && w.chars().any(is_hangul) {
                    let in_call = k >= 2 && is_p(k - 1, "(") && toks[k - 2].0 == Rk::Id && matches!(toks[k - 2].1.as_str(), "tr" | "trf" | "kof");
                    if !in_call && !old[ln] && !lines[ln - 1].contains("i18n:data") && !lines[ln - 1].contains("i18n:old") {
                        problems.push(format!("{name}:{ln}: tr() 밖의 한글 글줄 — {}", lines[ln - 1].trim()));
                    }
                }
            }
        }
        // 열쇠 ↔ 표
        let table = |t: &'static [(&'static str, &'static str)]| -> HashMap<&'static str, &'static str> { t.iter().copied().collect() };
        let (en, notes) = (table(i18n::EN), table(i18n::NOTES));
        assert_eq!((en.len(), notes.len()), (i18n::EN.len(), i18n::NOTES.len()), "영어 표에 같은 열쇠가 두 번 있다");
        let want = |key: &str, nargs: usize, to: &str, at: &str, problems: &mut Vec<String>, notes_table: bool| {
            // 값을 안 받는 tr() 의 글은 채우지 않으므로 중괄호(JSON 보기 따위)가 든 채로 둘 수 있다
            if (nargs > 0 || notes_table) && key.replace("{}", "").contains(['{', '}']) || (notes_table && key.contains("{}{}")) {
                problems.push(format!("{at}: 열쇠에 `{{}}` 가 아닌 중괄호가 있다 · 알림 열쇠의 `{{}}` 는 이웃할 수 없다 — {key}"));
            }
            if key.matches("{}").count() != nargs {
                problems.push(format!("{at}: 열쇠의 `{{}}` {}개인데 값을 {nargs}개 넘겼다 — {key}", key.matches("{}").count()));
            }
            let holes = holes(to);
            let (plain, explicit) = (to.matches("{}").count(), holes.iter().map(|h| h.0).collect::<std::collections::BTreeSet<_>>());
            let ok = if explicit.is_empty() { plain == nargs } else { plain == 0 && explicit == (0..nargs).collect() };
            if !ok {
                problems.push(format!("{at}: 영어 글의 자리({plain}개 · 번호 {explicit:?})가 값 {nargs}개와 안 맞는다 — {key} → {to}"));
            }
            if to.chars().any(is_hangul) {
                problems.push(format!("{at}: 영어 글에 한글이 있다 — {key}"));
            }
        };
        let mut seen: std::collections::HashSet<(&str, &str)> = std::collections::HashSet::new();
        for (key, call, file, ln, nargs) in &used {
            let at = format!("{file}:{ln}");
            let (side, label) = if *call == "kof" { (&notes, "NOTES") } else { (&en, "EN") };
            match side.get(key.as_str()) {
                None => problems.push(format!("{at}: {label} 표에 없는 열쇠 — {key}")),
                Some(to) => {
                    want(key, *nargs, to, &at, &mut problems, *call == "kof");
                    seen.insert((label, side.get_key_value(key.as_str()).map_or("", |(k, _)| *k)));
                }
            }
        }
        for (label, table) in [("EN", i18n::EN), ("NOTES", i18n::NOTES)] {
            for (key, _) in table {
                if !seen.contains(&(label, *key)) {
                    problems.push(format!("{label} 표의 안 쓰는 열쇠 — {key}"));
                }
            }
        }
        assert!(problems.is_empty(), "서버 글의 두 언어 표에 {}곳 걸렸다:\n{}", problems.len(), problems.join("\n"));
    }
}
