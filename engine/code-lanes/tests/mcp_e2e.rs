//! 처음부터 끝까지 — 진짜 `code-lanes mcp` · `code-lanesd` · `code-lanes-tsread` 를 함께 돌린다.
//!
//! `code-lanesd` 와 `code-lanes-tsread` 는 이 꾸러미의 것이 아니라 cargo 가 대신 지어 주지 않는다. 먼저 짓고 돌린다(낡은 실행 파일을 재지 않게):
//!   cargo gc build --release -p code-lanesd -p code-lanes-tsread
//!   cargo gc test --release -p code-lanes --test mcp_e2e
//! 서버의 자리는 시험마다 새 임시 폴더(HOME · XDG 셋)이고 포트는 0 이라 쓰던 서버에 닿지 않는다.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant, UNIX_EPOCH};

/// 답 하나 · 서버 하나가 끝나기를 기다리는 윗선(부하가 큰 기계에서도)
const WAIT: Duration = Duration::from_secs(60);
const MODERN: &str = "2026-07-28";

/// run 은 다른 파일의 save 를 4번째 줄에서 부른다
const SOURCES: [(&str, &str); 2] = [
    ("app/main.py", "from app.store import save\n\ndef run():\n    save(1)\n"),
    ("app/store.py", "def save(x):\n    pass\n"),
];

/// 시험 하나의 자리 — 서버의 HOME · XDG 넷과 저장소. 버릴 때 이 자리의 서버를 끄고 지운다.
struct Bench {
    dir: PathBuf,
}

impl Bench {
    fn new(name: &str) -> Bench {
        // 소켓 길 윗선(107바이트) — TMPDIR 이 길면 /tmp
        let base = std::env::temp_dir();
        let base = if base.as_os_str().len() > 40 { PathBuf::from("/tmp") } else { base };
        let dir = base.join(format!("cm-e2e-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["h", "c", "k", "r", "plain", "repo"] {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir.join(sub)).expect("임시 폴더");
        }
        let bench = Bench { dir };
        for (file, text) in SOURCES {
            let path = bench.repo().join(file);
            std::fs::create_dir_all(path.parent().expect("부모")).expect("폴더");
            std::fs::write(path, text).expect("원문");
        }
        bench.git(&["init", "-q"]);
        bench.git(&["add", "app/main.py", "app/store.py"]);
        bench.git(&["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", "x"]);
        bench
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }

    fn cache(&self) -> PathBuf {
        self.dir.join("k")
    }

    /// 물려받은 환경을 다 지운다 — 읽개를 가리키는 CODE_LANES_* 나 쓰던 서버의 자리가 새지 않게
    fn command(&self, exe: &Path) -> Command {
        let mut command = Command::new(exe);
        self.environ(&mut command);
        command
    }

    fn environ(&self, command: &mut Command) {
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.dir.join("h"))
            .env("XDG_CONFIG_HOME", self.dir.join("c"))
            .env("XDG_CACHE_HOME", self.cache())
            .env("XDG_RUNTIME_DIR", self.dir.join("r"))
            .env("CODE_LANES_PORT", "0");
    }

    /// `code-lanes <args>` 를 저장소에서 돌린다 → (종료값, 표준 출력, 표준 오류). `offline` 이면 빈 네트워크 이름공간에서(되면) —
    /// 어디에도 붙을 수 없어, 앞문이 고정 주소로 가려 해도 쓰던 서버에 닿지 못한다. `extra` 는 환경 변수 더하기.
    fn run(&self, args: &[&str], extra: &[(&str, &str)], offline: bool) -> (Option<i32>, Vec<u8>, Vec<u8>) {
        let code_lanes = beside("code-lanes");
        let mut command = if offline && can_unshare() {
            let mut wrapped = Command::new("/usr/bin/unshare");
            wrapped.arg("-n").arg(&code_lanes);
            wrapped
        } else {
            Command::new(&code_lanes)
        };
        self.environ(&mut command);
        command.envs(extra.iter().copied()).args(args).current_dir(self.repo()).stdin(Stdio::null());
        let done = command.output().expect("code-lanes");
        (done.status.code(), done.stdout, done.stderr)
    }

    fn git(&self, args: &[&str]) {
        let status = self.command(Path::new("git")).arg("-C").arg(self.repo()).args(args).status().expect("git");
        assert!(status.success(), "git {args:?}");
    }

    /// `code-lanes mcp` 를 cwd 에서 띄운다
    fn mcp(&self, cwd: &Path) -> Mcp {
        self.mcp_of(&beside("code-lanes"), cwd)
    }

    fn mcp_of(&self, code_lanes: &Path, cwd: &Path) -> Mcp {
        for name in ["code-lanesd", "code-lanes-tsread"] {
            let file = code_lanes.with_file_name(name);
            assert!(file.is_file(), "{} 가 없다 — 먼저 `cargo gc build --release -p code-lanesd -p code-lanes-tsread`", file.display());
        }
        self.spawn_mcp(code_lanes, cwd)
    }

    /// 옆의 실행 파일을 따지지 않고 띄운다(문법 읽개 없이 돌리는 시험)
    fn spawn_mcp(&self, code_lanes: &Path, cwd: &Path) -> Mcp {
        let log = std::fs::File::create(self.dir.join(format!("mcp-{}.err", std::fs::read_dir(&self.dir).map_or(0, Iterator::count)))).expect("일지");
        let mut child = self.command(code_lanes).arg("mcp").current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(log).spawn().expect("code-lanes mcp");
        let out = BufReader::new(child.stdout.take().expect("stdout"));
        let (tx, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in out.lines() {
                if tx.send(line.expect("UTF-8")).is_err() {
                    break;
                }
            }
        });
        let stdin = child.stdin.take();
        Mcp { child, stdin, lines, next: 0 }
    }

    /// 이 자리의 서버에 GET 한 번 → 본문. 서버가 없으면 None.
    fn ask_server(&self, target: &str) -> Option<Value> {
        let info: Value = serde_json::from_slice(&std::fs::read(self.cache().join("code-lanes/daemon.json")).ok()?).ok()?;
        let mut sock = UnixStream::connect(info["socket"].as_str()?).ok()?;
        sock.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        sock.write_all(format!("GET {target} HTTP/1.0\r\n\r\n").as_bytes()).ok()?;
        let mut raw = Vec::new();
        sock.read_to_end(&mut raw).ok()?;
        let body = raw.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
        serde_json::from_slice(&raw[body..]).ok()
    }

    fn hello(&self) -> Value {
        self.ask_server("/api/daemon/hello").expect("떠 있는 서버")
    }

    fn pid(&self) -> u64 {
        self.hello()["pid"].as_u64().expect("pid")
    }

    /// 이 자리를 캐시로 쓰는 code-lanesd 프로세스(끝났는데 안 거둔 것은 빼고). 서버가 git 을 부르려고 막 갈라진 자식은
    /// 실행 파일이 바뀌기 전까지 서버와 같은 이름 · 환경으로 보인다 — 부모가 서버인 것은 서버로 세지 않는다
    fn servers(&self) -> Vec<u64> {
        let mine = format!("XDG_CACHE_HOME={}", self.cache().display()).into_bytes();
        let entries = std::fs::read_dir("/proc").expect("/proc");
        let found: Vec<(u64, u64)> = entries
            .filter_map(|e| e.ok()?.file_name().to_str()?.parse::<u64>().ok())
            .filter(|pid| running(*pid))
            .filter(|pid| {
                let said = |file: &str| std::fs::read(format!("/proc/{pid}/{file}")).unwrap_or_default();
                let daemon = said("cmdline").split(|b| *b == 0).nth(1) == Some(b"daemon");
                daemon && said("environ").split(|b| *b == 0).any(|var| var == mine)
            })
            .filter_map(|pid| {
                let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
                Some((pid, stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?))
            })
            .collect();
        found.iter().filter(|(_, parent)| !found.iter().any(|(pid, _)| pid == parent)).map(|(pid, _)| *pid).collect()
    }
}

impl Drop for Bench {
    /// 서버는 제 프로세스 묶음으로 떨어져 있어 앞문이 끝나도 남는다 — 여기서 끈다(앞문은 먼저 버려진다)
    fn drop(&mut self) {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let left = self.servers();
            if left.is_empty() {
                break;
            }
            let _ = self.ask_server("/api/daemon/shutdown");
            if Instant::now() >= end {
                left.iter().for_each(|pid| kill(*pid));
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        // 실패한 시험의 자리(일지)는 남긴다
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// 빈 네트워크 이름공간을 만들 수 있는가(되면 서버 없는 시험이 어디에도 못 붙는다)
fn can_unshare() -> bool {
    Command::new("/usr/bin/unshare").args(["-n", "true"]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// 시험이 지은 `code-lanes` 옆의 실행 파일
fn beside(name: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_code-lanes")).with_file_name(name)
}

fn running(pid: u64) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    stat.rsplit_once(')').is_some_and(|(_, rest)| !rest.trim_start().starts_with('Z'))
}

fn kill(pid: u64) {
    let status = Command::new("kill").args(["-9", &pid.to_string()]).status().expect("kill");
    assert!(status.success(), "kill {pid}");
}

fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + WAIT;
    while !done() {
        assert!(Instant::now() < end, "{what} — {}초를 기다려도 아니다", WAIT.as_secs());
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 띄운 앞문 하나
struct Mcp {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next: u64,
}

impl Mcp {
    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("열린 입력");
        writeln!(stdin, "{message}").and_then(|()| stdin.flush()).expect("보내기");
    }

    /// 표준 출력의 다음 줄 — 모두 JSON-RPC 메시지여야 한다
    fn recv(&mut self) -> Value {
        let line = self.lines.recv_timeout(WAIT).expect("답 한 줄");
        let got: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("JSON 아님: {line} ({e})"));
        assert_eq!(got["jsonrpc"], "2.0", "{line}");
        got
    }

    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    /// 요청 하나의 result
    fn result(&mut self, method: &str, params: Value) -> Value {
        let id = self.request(method, params);
        let got = self.recv();
        assert_eq!(got["id"], id, "{got}");
        assert!(got["result"].is_object(), "{method}: {got}");
        got["result"].clone()
    }

    /// 옛 꼴의 첫인사
    fn hello(&mut self) -> Value {
        let got = self.result("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "0"}}));
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        got
    }

    /// 도구 부름 → result. "building" 이면 답이 될 때까지 다시 묻는다.
    fn call_with(&mut self, tool: &str, args: Value, meta: Option<&Value>) -> Value {
        let mut params = json!({"name": tool, "arguments": args});
        if let Some(meta) = meta {
            params["_meta"] = meta.clone();
        }
        let end = Instant::now() + WAIT;
        loop {
            let got = self.result("tools/call", params.clone());
            if got["structuredContent"]["status"] != "building" {
                return got;
            }
            assert!(Instant::now() < end, "지도가 안 나온다: {got}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn call(&mut self, tool: &str, args: Value) -> Value {
        self.call_with(tool, args, None)
    }

    /// 입력을 닫고 끝나기를 기다린다. 남은 줄도 메시지여야 한다.
    fn close(mut self) -> ExitStatus {
        self.stdin = None;
        let end = Instant::now() + WAIT;
        loop {
            match self.lines.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => panic!("묻지 않은 줄: {line}"),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => assert!(Instant::now() < end, "입력을 닫아도 안 끝난다"),
            }
        }
        self.child.wait().expect("끝")
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap_or("")
}

/// `refs save` 의 답 — 부르는 곳은 app/main.py 4번째 줄의 run 하나
fn assert_one_caller(result: &Value) {
    assert_eq!(result["isError"], false, "{result}");
    assert!(text(result).starts_with("refs repo-") && text(result).contains("\napp/main.py:4 run "), "{result}");
    let items = result["structuredContent"]["items"].as_array().expect("items");
    assert_eq!(items.len(), 1, "{result}");
    assert_eq!((&items[0]["evidence"], &items[0]["name"]), (&json!("app/main.py:4"), &json!("run")), "{result}");
}

fn names(list: &Value) -> Vec<String> {
    list["tools"].as_array().expect("tools").iter().map(|t| t["name"].as_str().expect("name").to_string()).collect()
}

#[test]
fn legacy_dialogue_answers() {
    let bench = Bench::new("old");
    assert!(bench.ask_server("/api/daemon/hello").is_none(), "처음에는 서버가 없다");
    let mut mcp = bench.mcp(&bench.repo());
    let init = mcp.hello();
    assert_eq!(init["protocolVersion"], "2025-06-18");
    assert!(init["instructions"].as_str().is_some_and(|s| s.starts_with("code-lanes: ")), "{init}");
    let listed = names(&mcp.result("tools/list", json!({})));
    assert_one_caller(&mcp.call("refs", json!({"symbol": "save"})));
    assert_eq!((&bench.hello()["proto"], bench.servers().len()), (&json!(2), 1));
    // 목록에 내건 도구는 서버가 다 답한다(앞문의 도구 목록과 서버의 답이 맞는지)
    for name in &listed {
        let args = match name.as_str() {
            "find" => json!({"query": "save"}),
            "refs" => json!({"symbol": "save"}),
            "trace" => json!({"from": "run", "to": "save"}),
            "search" => json!({"pattern": "save"}),
            "file" => json!({"path": "app/store.py"}),
            "impact" | "overview" | "routes" => json!({}),
            other => panic!("인자를 정해 두지 않은 도구: {other}"),
        };
        let got = mcp.call(name, args);
        assert!(got["isError"] == false && text(&got).starts_with(&format!("{name} repo-")), "{name}: {got}");
    }
    assert!(mcp.close().success());
}

#[test]
fn modern_dialogue_answers() {
    let bench = Bench::new("new");
    let mut mcp = bench.mcp(&bench.repo());
    let meta = json!({"io.modelcontextprotocol/protocolVersion": MODERN, "io.modelcontextprotocol/clientCapabilities": {}});
    let found = mcp.result("server/discover", json!({"_meta": meta}));
    assert_eq!((&found["resultType"], &found["supportedVersions"]), (&json!("complete"), &json!([MODERN])), "{found}");
    let listed = mcp.result("tools/list", json!({"_meta": meta}));
    assert!(listed["resultType"] == "complete" && names(&listed).iter().any(|n| n == "refs"), "{listed}");
    let got = mcp.call_with("refs", json!({"symbol": "save"}), Some(&meta));
    assert_eq!(got["resultType"], "complete", "{got}");
    assert_one_caller(&got);
    assert!(mcp.close().success());
}

#[test]
fn daemon_killed_midway_is_respawned() {
    let bench = Bench::new("kill");
    let mut mcp = bench.mcp(&bench.repo());
    mcp.hello();
    assert_one_caller(&mcp.call("refs", json!({"symbol": "save"})));
    let first = bench.pid();
    kill(first);
    until("죽인 서버가 사라짐", || !running(first));
    assert_one_caller(&mcp.call("refs", json!({"symbol": "save"})));
    assert_ne!(bench.pid(), first);
    assert!(mcp.close().success());
}

#[test]
fn two_mcp_processes_share_one_daemon() {
    let bench = Bench::new("two");
    let (mut a, mut b) = (bench.mcp(&bench.repo()), bench.mcp(&bench.repo()));
    // 첫인사가 저마다 뒤에서 서버를 띄운다 — 답을 읽기 전에 둘 다 묻는다
    a.hello();
    b.hello();
    let params = json!({"name": "refs", "arguments": {"symbol": "save"}});
    let (ia, ib) = (a.request("tools/call", params.clone()), b.request("tools/call", params));
    for (mcp, id) in [(&mut a, ia), (&mut b, ib)] {
        let got = mcp.recv();
        assert_eq!(got["id"], id, "{got}");
        if got["result"]["structuredContent"]["status"] == "building" {
            assert_one_caller(&mcp.call("refs", json!({"symbol": "save"})));
        } else {
            assert_one_caller(&got["result"]);
        }
    }
    until("서버가 하나만 남음", || bench.servers().len() == 1);
    assert_eq!(bench.servers(), [bench.pid()]);
    assert!(a.close().success() && b.close().success());
}

#[test]
fn non_git_cwd_says_what_to_do() {
    let bench = Bench::new("plain");
    let mut mcp = bench.mcp(&bench.dir.join("plain"));
    mcp.hello();
    let got = mcp.call("find", json!({"query": "save"}));
    assert_eq!(got["isError"], true, "{got}");
    assert!(text(&got).starts_with("error not_a_git_repo: ") && text(&got).contains("Pass project=<repo dir>"), "{got}");
    // 적어 준 대로 하면 답한다
    let got = mcp.call("find", json!({"query": "save", "project": bench.repo()}));
    assert!(got["isError"] == false && text(&got).contains("\napp/store.py:1 save "), "{got}");
    assert!(mcp.close().success());
}

#[test]
fn rebuilt_daemon_is_replaced() {
    let bench = Bench::new("swap");
    // 실행 파일 셋을 베껴 띄운다. 그 자리에는 web/ 이 없어 화면 없이 뜨는 것도 함께 본다.
    // cp 로 베끼는 까닭: 이 프로세스가 쓰기로 연 사이에 다른 시험 줄기가 fork 하면 "Text file busy" 가 날 수 있다.
    let bin = bench.dir.join("bin");
    std::fs::create_dir(&bin).expect("폴더");
    for name in ["code-lanes", "code-lanesd", "code-lanes-tsread"] {
        assert!(Command::new("cp").arg(beside(name)).arg(bin.join(name)).status().expect("cp").success(), "{name}");
    }
    let mut mcp = bench.mcp_of(&bin.join("code-lanes"), &bench.repo());
    mcp.hello();
    assert_one_caller(&mcp.call("refs", json!({"symbol": "save"})));
    let (first, build) = (bench.pid(), bench.hello()["build"].clone());
    // 새로 지은 것처럼 바뀐 때만 바꾼다(돌고 있는 파일이라 읽기로 연다)
    std::fs::File::open(bin.join("code-lanesd")).and_then(|f| f.set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000))).expect("바뀐 때");
    assert_one_caller(&mcp.call("refs", json!({"symbol": "save"})));
    assert_ne!(bench.pid(), first);
    assert_ne!(bench.hello()["build"], build);
    until("옛 서버가 끝남", || bench.servers().len() == 1);
    assert!(mcp.close().success());
}

fn said(out: &[u8], err: &[u8]) -> String {
    format!("{}{}", String::from_utf8_lossy(out), String::from_utf8_lossy(err))
}

/// 도움말은 서버 없이 앞문이 직접 — 0 으로 끝나고 새 명령 일곱 · 물음 명령 · 환경 변수가 다 있다
#[test]
fn help_needs_no_server() {
    let bench = Bench::new("help");
    for args in [&["--help"][..], &["-h"], &[]] {
        let (code, out, err) = bench.run(args, &[], true);
        let text = said(&out, &err);
        assert_eq!(code, Some(0), "{args:?}\n{text}");
        for name in ["setup", "uninstall", "doctor", "mcp", "open", "add <dir>", "remove <dir>", "find", "file", "node", "stage", "sym", "field", "impact", "trace", "CODE_LANES_LANG"] {
            assert!(text.contains(name), "{args:?}: {name}\n{text}");
        }
        assert!(!text.contains("7391"), "{text}");
    }
    assert!(bench.ask_server("/api/daemon/hello").is_none() && bench.servers().is_empty(), "도움말이 서버를 띄웠다");
}

/// 서버가 없으면 어디에도 붙지 않고 안내하고 끝낸다
#[test]
fn no_server_means_no_connection() {
    let bench = Bench::new("door");
    let (code, out, err) = bench.run(&["find", "x"], &[], true);
    let text = said(&out, &err);
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("no code-lanes server found; start it with `code-lanes open`"), "{text}");
    assert!(bench.servers().is_empty());
}

/// 판 번호는 하나 — doctor · `--version` · MCP initialize · 서버 hello · daemon.json 이 같은 글
#[test]
fn every_report_of_the_version_agrees() {
    let bench = Bench::new("version");
    let mut mcp = bench.mcp(&bench.repo());
    let version = mcp.hello()["serverInfo"]["version"].as_str().expect("MCP 판").to_string();
    // 서버는 첫 도구 부름에서 뜬다
    assert_one_caller(&mcp.call("refs", json!({"symbol": "save"})));
    assert_eq!(bench.hello()["version"], json!(version));
    let info: Value = serde_json::from_slice(&std::fs::read(bench.cache().join("code-lanes/daemon.json")).expect("daemon.json")).expect("JSON");
    assert_eq!(info["version"], json!(version));
    let (code, out, err) = bench.run(&["--version"], &[], true);
    assert_eq!((code, said(&out, &err)), (Some(0), format!("code-lanes {version}\n")));
    let (_, out, _) = bench.run(&["doctor", "--json"], &[], false);
    let report: Value = serde_json::from_slice(&out).expect("doctor JSON");
    let bin = report["checks"].as_array().expect("점검").iter().find(|c| c["id"] == "bin").expect("bin 점검");
    assert!(bin["text"].as_str().is_some_and(|t| t.starts_with(&format!("code-lanes {version} in "))), "{bin}");
    assert!(mcp.close().success());
}

/// `code-lanes open` 은 서버가 없으면 띄우고 화면 주소만 찍는다(브라우저는 안 연다). add · remove 는 영어 기본, CODE_LANES_LANG=ko 면 한국어.
#[test]
fn open_starts_the_server_and_add_remove_speak_english() {
    let bench = Bench::new("open");
    assert!(bench.ask_server("/api/daemon/hello").is_none(), "처음에는 서버가 없다");
    let (code, out, err) = bench.run(&["open"], &[], true);
    let url = String::from_utf8_lossy(&out).trim().to_string();
    assert_eq!((code, String::from_utf8_lossy(&err).as_ref()), (Some(0), ""), "{url}");
    assert!(url.starts_with("http://127.0.0.1:") && url.contains("?key=") && !url.contains('\n'), "{url}");
    assert_eq!(bench.servers().len(), 1, "open 이 서버를 띄웠다");
    let repo = bench.repo();
    let repo = repo.to_str().expect("UTF-8");
    let (code, out, _) = bench.run(&["remove", repo], &[], true);
    assert!(code == Some(0) && String::from_utf8_lossy(&out).starts_with("removed: "), "{}", String::from_utf8_lossy(&out));
    let (code, out, _) = bench.run(&["add", repo], &[], true);
    assert!(code == Some(0) && String::from_utf8_lossy(&out).starts_with("registered: repo-"), "{}", String::from_utf8_lossy(&out));
    let (_, out, _) = bench.run(&["remove", repo], &[("CODE_LANES_LANG", "ko")], true);
    assert!(String::from_utf8_lossy(&out).starts_with("뺌: "), "{}", String::from_utf8_lossy(&out));
    let (_, out, _) = bench.run(&["add", repo], &[("CODE_LANES_LANG", "ko")], true);
    assert!(String::from_utf8_lossy(&out).starts_with("등록: repo-"), "{}", String::from_utf8_lossy(&out));
    let (code, out, err) = bench.run(&["add"], &[], true);
    assert_eq!((code, out.len(), String::from_utf8_lossy(&err).trim()), (Some(2), 0, "usage: code-lanes open | add <folder> | remove <folder>"), "사용법은 표준 오류로");
}

/// 서버를 못 띄우는 자리(code-lanesd 가 없다)에서 open 은 영어로 까닭과 다음 할 일을 말한다
#[test]
fn open_that_cannot_start_the_server_says_what_to_do() {
    let bench = Bench::new("open-fail");
    let alone = bench.dir.join("alone");
    std::fs::create_dir_all(&alone).expect("폴더");
    // 실행 파일을 이 프로세스가 직접 쓰면, 같은 시험 프로세스의 다른 줄기가 자식을 낳는 사이에 쓰기 칸이 새어 `Text file busy` 로 실행이 막힌다 —
    // 쓰는 일을 짧게 사는 자식(cp)에게 맡겨 이 프로세스는 쓰기 칸을 쥐지 않는다
    let copied = Command::new("cp").arg(beside("code-lanes")).arg(alone.join("code-lanes")).status().expect("cp");
    assert!(copied.success(), "복사");
    let mut command = bench.command(&alone.join("code-lanes"));
    let done = command.arg("open").current_dir(bench.repo()).stdin(Stdio::null()).output().expect("code-lanes");
    let err = String::from_utf8_lossy(&done.stderr).into_owned();
    assert_eq!((done.status.code(), done.stdout.len()), (Some(1), 0), "{err}");
    assert!(err.starts_with("code-lanes: could not start or reach the map server: ") && err.contains("code-lanesd") && err.contains("`code-lanes doctor`"), "{err}");
}

/// 파일 이름의 ESC · OSC · 글자 방향 글자는 터미널 출력에도 MCP 답에도 날것으로 안 나간다. `--json` 은 JSON 이스케이프 그대로.
#[test]
fn hostile_file_names_never_reach_the_terminal_or_the_ai_raw() {
    let bench = Bench::new("hostile");
    let name = "app/ev\u{1b}]8;;x\u{7}il\u{202e}.py";
    std::fs::write(bench.repo().join(name), "def evil():\n    pass\n").expect("원문");
    bench.git(&["add", name]);
    bench.git(&["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", "y"]);
    let raw = |bytes: &[u8]| bytes.iter().any(|b| *b == 0x1b || *b == 0x07) || bytes.windows(3).any(|w| w == "\u{202e}".as_bytes());
    let (code, _, err) = bench.run(&["open"], &[], true);
    assert_eq!((code, String::from_utf8_lossy(&err).as_ref()), (Some(0), ""));
    for args in [&["find", "evil"][..], &["file", name], &["find", "ev\u{1b}[2J"]] {
        let (_, out, err) = bench.run(args, &[], true);
        assert!(!raw(&out) && !raw(&err), "{args:?}: {:?} {:?}", String::from_utf8_lossy(&out), String::from_utf8_lossy(&err));
    }
    let (_, out, _) = bench.run(&["find", "evil"], &[], true);
    let shown = String::from_utf8_lossy(&out).into_owned();
    assert!(shown.contains("\\u{1b}]8;;x\\u{7}il\\u{202e}.py"), "{shown}");
    let mut mcp = bench.mcp(&bench.repo());
    mcp.hello();
    let got = mcp.call("find", json!({"query": "evil"}));
    let seen = got.to_string();
    assert!(text(&got).contains("il?.py") && !raw(text(&got).as_bytes()) && !seen.contains("\\u001b") && !seen.contains('\u{202e}'), "{got}");
    assert!(mcp.close().success());
}

/// 화면 폴더는 실행 파일 폴더와 그 부모에서만 찾는다 — 더 위(여기서는 /web 같은 무관한 폴더)에서 잡지 않고 경고한다
#[test]
fn a_daemon_without_its_web_folder_warns_instead_of_picking_a_far_one() {
    let bench = Bench::new("web");
    let mut mcp = bench.mcp(&bench.repo());
    mcp.hello();
    assert_one_caller(&mcp.call("refs", json!({"symbol": "save"})));
    let log = std::fs::read_to_string(bench.cache().join("code-lanes/daemon.log")).unwrap_or_default();
    assert!(log.contains("web folder not found"), "{log}");
    assert!(mcp.close().success());
}

/// 문법 읽개(code-lanes-tsread)가 없으면 AI 가 읽는 답의 notes 가 그 말을 한다(status 는 그대로 fresh)
#[test]
fn a_missing_grammar_reader_is_named_in_the_answer_notes() {
    let bench = Bench::new("no-tsread");
    let bin = bench.dir.join("bin");
    std::fs::create_dir(&bin).expect("폴더");
    for name in ["code-lanes", "code-lanesd"] {
        assert!(Command::new("cp").arg(beside(name)).arg(bin.join(name)).status().expect("cp").success(), "{name}");
    }
    let mut mcp = bench.spawn_mcp(&bin.join("code-lanes"), &bench.repo());
    mcp.hello();
    let got = mcp.call("overview", json!({}));
    let note = "grammar reader (code-lanes-tsread) is missing; results are incomplete - run `code-lanes doctor`";
    assert_eq!(got["structuredContent"]["status"], "fresh", "{got}");
    assert!(got["structuredContent"]["notes"].as_array().expect("notes").iter().any(|n| n == note), "{got}");
    assert!(text(&got).contains(&format!("\nnote: {note}")), "{got}");
    assert!(mcp.close().success());
}
