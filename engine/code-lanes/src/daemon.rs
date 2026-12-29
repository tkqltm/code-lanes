//! 지도 서버 찾기 · 띄우기 — `code-lanes mcp` 가 쓴다. 찾기 명령(`code-lanes find …`)은 서버를 띄우지 않는다.
//!
//! 붙는 차례: 캐시의 daemon.json 소켓 → hello → 없으면 옆의 `code-lanesd daemon` 을 따로 떨어진 프로세스로 띄우고 기다린다.
//! 규약 번호가 다르거나 서버가 옆 `code-lanesd` 와 다른 판이면 끄고 한 번만 다시 띄운다.
//! 붙어 있는 동안은 빌림(lease)을 하나 쥔다 — 서버가 놀기로 꺼지지 않게.
//! 여기 오류 글은 로그(표준 오류)로만 간다. AI 가 읽는 글은 mcp.rs 가 정해진 말로 낸다.

use crate::{cache_dir, discover, exchange, exposed, parse_response, SOCKET_TIMEOUT};
use serde_json::Value;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// 이 앞문이 아는 소켓 규약 판 — 서버의 `daemon/serve.rs` `PROTO` 와 같아야 한다
pub const PROTO: u64 = 2;

/// hello · lease · shutdown 은 바로 답이 오는 길이라 짧게 기다린다
const HELLO_LIMIT: Duration = Duration::from_secs(2);
/// 띄운 서버가 답하기를 기다리는 윗선 — 못 뜨는 서버는 프로세스가 끝나는 것으로 곧바로 알고, 이 값은 바쁜 컴퓨터에서 늦게 뜨는 서버를 기다린다
pub(crate) const START_LIMIT: Duration = Duration::from_secs(20);
/// 옛 서버가 자물쇠를 놓기를 기다려야 할 때의 윗선(서버가 감시를 멈추는 윗선이 5초)
const SWAP_LIMIT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);
/// "이미 떠 있음" 으로 끝난 뒤 다시 띄우기까지
const AGAIN: Duration = Duration::from_millis(100);
/// daemon.log 가 이보다 크면 비운다
const LOG_MAX: u64 = 1 << 20;

pub struct Daemon {
    cache: PathBuf,
    exe: PathBuf,
    /// (빌린 서버의 pid, 빌림 연결)
    lease: Mutex<Option<(u64, UnixStream)>>,
    /// 한 번에 한 줄기만 찾고 띄운다
    starting: Mutex<()>,
    /// 판이 달라 이미 한 번 바꿔 띄운 `code-lanesd` 의 판 — 판이 다른 두 설치가 서로 끄기를 되풀이하지 않게
    replaced: Mutex<Option<String>>,
}

pub(crate) struct Hello {
    pub(crate) pid: u64,
    pub(crate) proto: u64,
    pub(crate) build: String,
}

/// 요청 한 번이 실패한 꼴 — 끊긴 것만 다시 보낸다(늦는 것은 서버가 살아 있다)
enum Failed {
    Dropped(String),
    Slow(String),
}

impl Failed {
    fn why(self) -> String {
        match self {
            Failed::Dropped(why) | Failed::Slow(why) => why,
        }
    }
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 실행 파일 판 `<바뀐 때 ns>:<크기>` — 서버의 `build_id` 와 같은 꼴
pub(crate) fn build_of(exe: &Path) -> Option<String> {
    let m = std::fs::metadata(exe).ok()?;
    Some(format!("{}:{}", i128::from(m.mtime()) * 1_000_000_000 + i128::from(m.mtime_nsec()), m.len()))
}

/// 그 pid 가 아직 도는가 — 거두지 않은 것(Z)은 끝난 것이다
fn running(pid: u64) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    stat.rsplit_once(')').is_some_and(|(_, rest)| !rest.trim_start().starts_with('Z'))
}

/// 내 옆의 `code-lanesd`, 없으면 PATH 에서(물어보는 저장소의 파일이 돌지 않게 상대 경로와 그 저장소 안의 폴더는 보지 않는다)
fn server_exe() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|me| me.parent().map(|d| d.join("code-lanesd")));
    let on_path = || {
        let path = std::env::var_os("PATH")?;
        let cwd = std::env::current_dir().unwrap_or_else(|_| "/".into());
        let home = std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from);
        crate::agents::tool_dirs(&path, &cwd, &home).into_iter().map(|d| d.join("code-lanesd")).find(|f| f.is_file())
    };
    beside.clone().filter(|f| f.is_file()).or_else(on_path).or(beside).unwrap_or_else(|| PathBuf::from("/nonexistent/code-lanesd"))
}

/// 소켓에 GET 한 번 → (상태, 본문)
fn send(stream: UnixStream, target: &str, limit: Duration) -> Result<(u16, Vec<u8>), Failed> {
    let dropped = |why: &str| Failed::Dropped(format!("map server {why}"));
    stream.set_read_timeout(Some(limit)).and_then(|()| stream.set_write_timeout(Some(limit))).map_err(|e| dropped(&e.to_string()))?;
    let asked = Instant::now();
    let raw = exchange(stream, &format!("GET {target} HTTP/1.0\r\nConnection: close\r\n\r\n"), "daemon socket", limit).map_err(|_| {
        if asked.elapsed() >= limit {
            Failed::Slow(format!("map server did not answer in {}s", limit.as_secs()))
        } else {
            dropped("closed the connection")
        }
    })?;
    let (status, _, body) = parse_response(&raw).ok_or_else(|| dropped("closed the connection"))?;
    // 쓰다가 죽은 서버의 답은 본문이 모자란다
    let head = String::from_utf8_lossy(&raw[..raw.len() - body.len()]);
    let promised = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<usize>().ok());
    if promised.is_some_and(|n| body.len() < n) {
        return Err(dropped("sent a partial reply"));
    }
    Ok((status, body.to_vec()))
}

impl Daemon {
    pub fn new(cache: PathBuf, exe: PathBuf) -> Daemon {
        Daemon { cache, exe, lease: Mutex::new(None), starting: Mutex::new(()), replaced: Mutex::new(None) }
    }

    /// exe = 내 옆의 code-lanesd, 없으면 PATH
    pub fn from_env() -> Result<Daemon, String> {
        let cache = cache_dir(std::env::var_os("XDG_CACHE_HOME"), std::env::var_os("HOME")).ok_or("HOME or XDG_CACHE_HOME must be an absolute path")?;
        Ok(Daemon::new(cache, server_exe()))
    }

    /// 띄운 서버의 표준 오류가 가는 곳
    pub fn log(&self) -> PathBuf {
        self.cache.join("daemon.log")
    }

    /// 떠 있는 서버에 붙는다(없으면 띄운다) → 요청 하나를 보낼 새 연결
    pub fn connect(&self) -> Result<UnixStream, String> {
        let _one = hold(&self.starting);
        let mine = build_of(&self.exe);
        let mut old = None;
        if let Some(found) = self.probe() {
            let other_build = mine.as_ref().is_some_and(|m| *m != found.build) && *hold(&self.replaced) != mine;
            if found.proto == PROTO && !other_build {
                return self.attach(found.pid);
            }
            if other_build {
                *hold(&self.replaced) = mine;
            }
            self.shutdown();
            old = Some(found.pid);
        }
        let new = self.start(old)?;
        if new.proto != PROTO {
            return Err(format!("map server speaks protocol {}, this code-lanes speaks {PROTO}: {}", new.proto, self.exe.display()));
        }
        self.attach(new.pid)
    }

    /// GET 한 번. 보내는 사이에 서버가 끊기면 한 번 다시 띄워 다시 보낸다.
    pub fn get(&self, target: &str) -> Result<(u16, Vec<u8>), String> {
        self.get_within(target, SOCKET_TIMEOUT)
    }

    /// `get` 인데 답을 limit 까지 기다린다(큰 저장소의 지도를 통째로 다시 만들어 보는 물음)
    pub fn get_within(&self, target: &str, limit: Duration) -> Result<(u16, Vec<u8>), String> {
        match send(self.connect()?, target, limit) {
            Err(Failed::Dropped(_)) => send(self.connect()?, target, limit).map_err(Failed::why),
            got => got.map_err(Failed::why),
        }
    }

    /// 떠 있는 서버를 끄고 그 프로세스가 끝날 때까지 기다린다. 안 떠 있으면 아무것도 안 한다(띄우지 않는다).
    pub fn stop(&self, limit: Duration) -> Result<(), String> {
        let _one = hold(&self.starting);
        *hold(&self.lease) = None;
        let Some(found) = self.probe() else { return self.unused().map_or(Ok(()), Err) };
        self.shutdown();
        let end = Instant::now() + limit;
        while running(found.pid) {
            if Instant::now() >= end {
                return Err(format!("map server {} did not end within {}s", found.pid, limit.as_secs()));
            }
            std::thread::sleep(POLL);
        }
        Ok(())
    }

    /// 서버가 떠 있는데 그 자리가 남에게 열려 있어 붙지 않는 것이면 그 까닭
    fn unused(&self) -> Option<String> {
        let open = exposed(&self.cache).into_iter().next()?;
        Some(format!("{} is open to other users or belongs to another user, so the map server there is not used; `code-lanes doctor` says what to do", open.display()))
    }

    /// 떠 있는 서버의 hello — 띄우지도 바꾸지도 빌리지도 않는다(doctor)
    pub(crate) fn hello(&self) -> Option<Hello> {
        self.probe()
    }

    /// 떠 있는 서버에만 GET 한 번. 없으면 None
    pub(crate) fn peek(&self, target: &str) -> Option<(u16, Vec<u8>)> {
        send(discover(&self.cache)?, target, HELLO_LIMIT).ok()
    }

    /// daemon.json 의 서버가 살아 있으면 그 hello
    fn probe(&self) -> Option<Hello> {
        let (status, body) = send(discover(&self.cache)?, "/api/daemon/hello", HELLO_LIMIT).ok()?;
        let got: Value = serde_json::from_slice(&body).ok().filter(|_| status == 200)?;
        Some(Hello { pid: got["pid"].as_u64()?, proto: got["proto"].as_u64().unwrap_or(0), build: got["build"].as_str().unwrap_or("").to_string() })
    }

    /// 끄라고 한다. 이미 갔거나 답을 못 받아도 된다 — 부른 쪽이 pid 가 바뀌는지 · 끝나는지를 본다.
    fn shutdown(&self) {
        if let Some(stream) = discover(&self.cache) {
            let _ = send(stream, "/api/daemon/shutdown", HELLO_LIMIT);
        }
    }

    /// 띄우고 `old` 아닌 pid 의 서버가 답할 때까지 기다린다.
    fn start(&self, old: Option<u64>) -> Result<Hello, String> {
        let begun = Instant::now();
        let mut limit = if old.is_some() { SWAP_LIMIT } else { START_LIMIT };
        let mut child = Some(self.spawn()?);
        let mut again = None;
        loop {
            if let Some(found) = self.probe().filter(|h| Some(h.pid) != old) {
                return Ok(found);
            }
            match child.as_ref().map(Receiver::try_recv) {
                // 0 으로 끝남 = 자물쇠를 쥔 서버가 있다(뜨는 중이거나 내려가는 중)
                Some(Ok(Ok(status))) if status.success() => {
                    child = None;
                    again = Some(Instant::now() + AGAIN);
                    limit = SWAP_LIMIT;
                }
                Some(Ok(Ok(status))) => return Err(format!("{} stopped at start ({status}), see {}", self.exe.display(), self.log().display())),
                Some(Ok(Err(e))) => return Err(format!("{}: {e}", self.exe.display())),
                Some(Err(TryRecvError::Disconnected)) => return Err(format!("lost track of {}", self.exe.display())),
                Some(Err(TryRecvError::Empty)) | None => {}
            }
            if begun.elapsed() >= limit {
                return Err(format!("no answer from {} within {}s, see {}", self.exe.display(), limit.as_secs(), self.log().display()));
            }
            if again.is_some_and(|at| Instant::now() >= at) {
                // 열린 캐시 폴더는 방금 띄워 본 code-lanesd 가 닫는다. 그래도 열려 있으면 기다려도 소용없다
                if let Some(why) = self.unused() {
                    return Err(why);
                }
                child = Some(self.spawn()?);
                again = None;
            }
            std::thread::sleep(POLL);
        }
    }

    /// `code-lanesd daemon` 을 제 프로세스 묶음으로 띄운다. 거두는 줄기가 끝난 값을 보낸다.
    fn spawn(&self) -> Result<Receiver<std::io::Result<ExitStatus>>, String> {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.cache).map_err(|e| format!("{}: {e}", self.cache.display()))?;
        let log = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(self.log()).ok();
        if let Some(log) = log.as_ref().filter(|f| f.metadata().is_ok_and(|m| m.len() > LOG_MAX)) {
            let _ = log.set_len(0);
        }
        let mut command = Command::new(&self.exe);
        command.arg("daemon");
        if let Some(port) = std::env::var_os("CODE_LANES_PORT") {
            command.arg("--port").arg(port);
        }
        // 표준 출력은 MCP 메시지만 — 자식에게 물려주지 않는다
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log.map_or_else(Stdio::null, Stdio::from)).process_group(0);
        let mut child = command.spawn().map_err(|e| format!("{}: {e}", self.exe.display()))?;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(child.wait());
        });
        Ok(rx)
    }

    /// 빌림을 갖추고 요청 하나를 보낼 연결
    fn attach(&self, pid: u64) -> Result<UnixStream, String> {
        let mut lease = hold(&self.lease);
        if lease.as_ref().is_none_or(|(of, _)| *of != pid) {
            *lease = self.borrow().map(|sock| (pid, sock));
        }
        discover(&self.cache).ok_or_else(|| "map server went away".to_string())
    }

    /// 빌림 — 답 한 줄까지만 읽고 연결을 쥔다. 윗선(503)이면 빌림 없이 간다.
    fn borrow(&self) -> Option<UnixStream> {
        let mut sock = discover(&self.cache)?;
        sock.set_read_timeout(Some(HELLO_LIMIT)).ok()?;
        sock.set_write_timeout(Some(HELLO_LIMIT)).ok()?;
        sock.write_all(b"GET /api/daemon/lease HTTP/1.0\r\n\r\n").ok()?;
        let (mut raw, mut buf) = (Vec::new(), [0u8; 256]);
        while !raw.windows(4).position(|w| w == b"\r\n\r\n").is_some_and(|at| raw[at + 4..].contains(&b'\n')) {
            let n = match sock.read(&mut buf) {
                // 시한이 걸린 소켓의 읽기는 신호(멈췄다 이어 감)에도 끊긴다 — 서버가 없는 것이 아니다
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                got => got.ok()?,
            };
            if n == 0 || raw.len() > 4096 {
                return None;
            }
            raw.extend_from_slice(&buf[..n]);
        }
        raw.starts_with(b"HTTP/1.0 200 ").then_some(sock)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::io::{Read, Write};
    use std::os::unix::net::UnixListener;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn mode(path: &Path, bits: u32) {
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(bits)).expect("권한");
    }

    /// 시험마다 비운 캐시 폴더
    pub(crate) fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("code-lanes-d-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("임시 폴더");
        mode(&dir, 0o700);
        dir
    }

    /// 가짜 code-lanesd — 불릴 때마다 인자 한 줄을 `spawns` 에 적고 0 으로 끝난다.
    fn script(dir: &Path) -> PathBuf {
        executable(dir, &format!("echo \"$@\" >> '{}'\nexit 0\n", dir.join("spawns").display()))
    }

    /// 뜨기는 하는데 답하지 않는 code-lanesd — 불릴 때마다 제 pid 를 `spawns` 에 적는다
    pub(crate) fn hung(dir: &Path) -> PathBuf {
        executable(dir, &format!("echo $$ >> '{}'\nexec sleep 30\n", dir.join("spawns").display()))
    }

    /// 시험 줄기가 직접 쓰면 다른 줄기의 fork 가 쓰기 손잡이를 물어 "Text file busy" 가 날 수 있어 sh 에게 쓰게 한다
    fn executable(dir: &Path, script: &str) -> PathBuf {
        let (exe, body) = (dir.join("code-lanesd"), format!("#!/bin/sh\n{script}"));
        let mut sh = Command::new("sh").args(["-c", "cat > \"$1\" && chmod 700 \"$1\"", "sh"]).arg(&exe).stdin(Stdio::piped()).spawn().expect("sh");
        sh.stdin.take().expect("stdin").write_all(body.as_bytes()).expect("쓰기");
        assert!(sh.wait().expect("sh").success());
        exe
    }

    pub(crate) fn spawns(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("spawns")).unwrap_or_default().lines().map(String::from).collect()
    }

    #[derive(Default)]
    pub(crate) struct Fake {
        pub(crate) pid: u64,
        pub(crate) proto: u64,
        pub(crate) build: String,
        pub(crate) shutdowns: usize,
        pub(crate) leases: usize,
        /// 이 수만큼은 hello 아닌 물음을 답 없이 끊는다
        drops: usize,
        pub(crate) asked: Vec<String>,
        /// shutdown 을 받으면 이것으로 바뀐다(새 서버가 자리를 잇는 꼴)
        next: Option<(u64, u64, String)>,
        /// 띄운 수가 이만큼이 되면 next 로 바뀐다(옛 서버가 자물쇠를 늦게 놓는 꼴)
        after_spawns: Option<usize>,
        /// hello 에 답하고 바로 사라진다 — 잠시 뒤 next 인 서버가 자리를 잇는다
        leaves: bool,
        /// 있으면 daemon 길이 아닌 물음에 이 상태 · 본문으로 답한다
        pub(crate) says: Option<(u16, String)>,
        /// 있으면 hello · lease · shutdown 아닌 daemon 길(open · add · remove …)에 이 상태 · 본문으로 답한다
        pub(crate) says_daemon: Option<(u16, String)>,
    }

    /// 가짜 지도 서버 — daemon.json 과 소켓을 캐시 폴더에 둔다
    pub(crate) fn serve(dir: &Path, fake: Fake) -> Arc<Mutex<Fake>> {
        let socket = dir.join("s");
        let listener = UnixListener::bind(&socket).expect("소켓");
        mode(&socket, 0o600);
        std::fs::write(dir.join("daemon.json"), json!({"socket": socket}).to_string()).expect("daemon.json");
        let fake = Arc::new(Mutex::new(fake));
        let (shared, dir) = (fake.clone(), dir.to_path_buf());
        std::thread::spawn(move || {
            let mut leases = Vec::new();
            for sock in listener.incoming() {
                let mut sock = sock.expect("받기");
                let (mut raw, mut buf) = (Vec::new(), [0u8; 4096]);
                while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    match sock.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => raw.extend_from_slice(&buf[..n]),
                    }
                }
                let Some(target) = String::from_utf8_lossy(&raw).split(' ').nth(1).map(String::from) else { continue };
                let mut f = shared.lock().expect("잠금");
                if f.after_spawns.is_some_and(|n| spawns(&dir).len() >= n) {
                    if let Some((pid, proto, build)) = f.next.take() {
                        (f.pid, f.proto, f.build) = (pid, proto, build);
                    }
                }
                if target == "/api/daemon/hello" && std::mem::take(&mut f.leaves) {
                    let file = dir.join("daemon.json");
                    let text = std::fs::read(&file).expect("daemon.json");
                    std::fs::remove_file(&file).expect("지우기");
                    let (later, next) = (shared.clone(), f.next.take());
                    let (pid, proto, build) = (f.pid, f.proto, f.build.clone());
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(200));
                        if let Some(next) = next {
                            let mut f = later.lock().expect("잠금");
                            (f.pid, f.proto, f.build) = next;
                        }
                        std::fs::write(&file, text).expect("새 daemon.json");
                    });
                    let body = json!({"ok": true, "pid": pid, "proto": proto, "build": build}).to_string();
                    let _ = sock.write_all(format!("HTTP/1.0 200 OK\r\n\r\n{body}").as_bytes());
                    continue;
                }
                let body = match target.as_str() {
                    "/api/daemon/hello" => json!({"ok": true, "pid": f.pid, "proto": f.proto, "build": f.build}),
                    "/api/daemon/lease" => {
                        f.leases += 1;
                        let _ = sock.write_all(b"HTTP/1.0 200 OK\r\n\r\n{\"ok\":true}\n");
                        leases.push(sock);
                        continue;
                    }
                    "/api/daemon/shutdown" => {
                        f.shutdowns += 1;
                        if f.after_spawns.is_none() {
                            if let Some((pid, proto, build)) = f.next.take() {
                                (f.pid, f.proto, f.build) = (pid, proto, build);
                            }
                        }
                        json!({"ok": true})
                    }
                    other => {
                        f.asked.push(other.to_string());
                        if f.drops > 0 {
                            f.drops -= 1;
                            continue;
                        }
                        json!({"asked": other})
                    }
                };
                let said = f.says.clone().filter(|_| !target.starts_with("/api/daemon/")).or_else(|| f.says_daemon.clone().filter(|_| target.starts_with("/api/daemon/") && !matches!(target.as_str(), "/api/daemon/hello" | "/api/daemon/lease" | "/api/daemon/shutdown")));
                let (status, body) = said.unwrap_or_else(|| (200, body.to_string()));
                let _ = sock.write_all(format!("HTTP/1.0 {status} X\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
            }
        });
        fake
    }

    pub(crate) fn with(pid: u64, proto: u64, build: &str) -> Fake {
        Fake { pid, proto, build: build.to_string(), ..Fake::default() }
    }

    #[test]
    fn build_of_matches_the_server_form() {
        use std::os::unix::fs::MetadataExt;
        let exe = std::env::current_exe().expect("실행 파일");
        let m = std::fs::metadata(&exe).expect("정보");
        let want = format!("{}:{}", i128::from(m.mtime()) * 1_000_000_000 + i128::from(m.mtime_nsec()), m.len());
        assert_eq!(build_of(&exe), Some(want));
        assert_eq!(build_of(Path::new("/no/such/code-lanesd")), None);
    }

    #[test]
    fn discovers_live_daemon() {
        let dir = dir("live");
        let exe = script(&dir);
        let fake = serve(&dir, with(7, PROTO, &build_of(&exe).expect("판")));
        let daemon = Daemon::new(dir.clone(), exe);
        daemon.connect().expect("붙기");
        let (status, body) = daemon.get("/api/x?a=1").expect("묻기");
        assert_eq!((status, serde_json::from_slice::<Value>(&body).expect("JSON")), (200, json!({"asked": "/api/x?a=1"})));
        let f = fake.lock().expect("잠금");
        assert_eq!((spawns(&dir).len(), f.shutdowns, f.leases), (0, 0, 1), "띄우지도 끄지도 않고 빌림은 하나");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_proto_is_shut_down_once() {
        for (name, then, ok) in [("old-new", PROTO, true), ("old-old", 1, false)] {
            let dir = dir(name);
            let exe = script(&dir);
            let build = build_of(&exe).expect("판");
            let fake = serve(&dir, Fake { next: Some((8, then, build.clone())), ..with(7, 1, &build) });
            let got = Daemon::new(dir.clone(), exe).connect();
            assert_eq!(got.is_ok(), ok, "{name}: {got:?}");
            assert_eq!(fake.lock().expect("잠금").shutdowns, 1, "{name}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn other_build_is_replaced_once_then_used() {
        let dir = dir("build");
        let exe = script(&dir);
        let fake = serve(&dir, Fake { next: Some((8, PROTO, "1:1".into())), ..with(7, PROTO, "0:0") });
        let daemon = Daemon::new(dir.clone(), exe);
        daemon.connect().expect("판만 다르면 그대로 쓴다");
        daemon.connect().expect("또 붙기");
        assert_eq!(fake.lock().expect("잠금").shutdowns, 1, "같은 실행 파일로는 한 번만 바꾼다");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_server_that_leaves_by_itself_is_replaced() {
        let dir = dir("leaves");
        let exe = script(&dir);
        let build = build_of(&exe).expect("판");
        let fake = serve(&dir, Fake { leaves: true, next: Some((8, PROTO, build.clone())), ..with(7, 1, &build) });
        Daemon::new(dir.clone(), exe).connect().expect("사라진 옛 서버는 끌 것이 없다");
        assert_eq!(fake.lock().expect("잠금").shutdowns, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn already_running_exit_is_retried_until_new_pid() {
        let dir = dir("race");
        let exe = script(&dir);
        let build = build_of(&exe).expect("판");
        let fake = serve(&dir, Fake { next: Some((8, PROTO, build.clone())), after_spawns: Some(3), ..with(7, 1, &build) });
        Daemon::new(dir.clone(), exe).connect().expect("새 pid 를 기다린다");
        let ran = spawns(&dir);
        assert!(ran.len() >= 3, "{ran:?}");
        assert!(ran.iter().all(|line| line.split(' ').next() == Some("daemon")), "{ran:?}");
        assert_eq!(fake.lock().expect("잠금").shutdowns, 1);
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(dir.join("daemon.log")).expect("일지").permissions()) & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn spawn_failure_is_an_error_within_3s() {
        let dir = dir("fail");
        let daemon = Daemon::new(dir.clone(), "/bin/false".into());
        let asked = Instant::now();
        let why = daemon.connect().expect_err("못 띄운다");
        assert!(asked.elapsed() < Duration::from_secs(3), "{:?}", asked.elapsed());
        assert!(why.is_ascii() && why.contains("/bin/false") && why.contains("daemon.log"), "{why}");
        assert!(Daemon::new(dir.clone(), dir.join("none")).get("/api/x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stop_waits_until_the_server_process_ends() {
        let dir = dir("stop");
        let exe = script(&dir);
        // 서버 자리의 진짜 프로세스 — 1초 뒤에 끝난다
        let mut server = Command::new("sleep").arg("1").spawn().expect("sleep");
        let pid = u64::from(server.id());
        let fake = serve(&dir, with(pid, PROTO, "0:0"));
        let daemon = Daemon::new(dir.clone(), exe);
        let asked = Instant::now();
        // 거두지 않은(Z) 프로세스도 끝난 것이다 — wait 는 나중에 한다
        daemon.stop(Duration::from_secs(10)).expect("끝날 때까지");
        assert!(asked.elapsed() >= Duration::from_millis(700), "{:?}", asked.elapsed());
        assert_eq!((fake.lock().expect("잠금").shutdowns, spawns(&dir).len()), (1, 0));
        server.wait().expect("거두기");
        // 안 끝나는 서버
        let mut server = Command::new("sleep").arg("30").spawn().expect("sleep");
        fake.lock().expect("잠금").pid = u64::from(server.id());
        assert!(daemon.stop(Duration::from_millis(100)).is_err());
        server.kill().expect("끄기");
        server.wait().expect("거두기");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 서버의 자리가 남에게 열려 있으면 그 까닭을 바로 말한다 — 10초를 기다리거나 "꺼졌다" 고 하지 않는다
    #[test]
    fn an_exposed_server_is_named_at_once() {
        let dir = dir("exposed");
        let exe = script(&dir);
        let fake = serve(&dir, with(7, PROTO, &build_of(&exe).expect("판")));
        mode(&dir.join("s"), 0o666);
        let daemon = Daemon::new(dir.clone(), exe);
        let asked = Instant::now();
        let why = daemon.connect().expect_err("붙지 않는다");
        assert!(why.contains(&format!("{} is open to other users", dir.join("s").display())) && why.is_ascii(), "{why}");
        assert!(asked.elapsed() < SWAP_LIMIT / 2, "{:?}", asked.elapsed());
        assert!(daemon.stop(Duration::from_secs(1)).is_err_and(|why| why.contains("is open to other users")));
        let f = fake.lock().expect("잠금");
        assert_eq!((f.leases, f.shutdowns, f.asked.len()), (0, 0, 0), "아무것도 묻지 않는다");
        drop(f);
        // 닫으면 다시 쓴다
        mode(&dir.join("s"), 0o600);
        daemon.connect().expect("붙기");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stop_without_a_server_starts_nothing() {
        let dir = dir("stop-none");
        let exe = script(&dir);
        assert_eq!(Daemon::new(dir.clone(), exe).stop(Duration::from_secs(1)), Ok(()));
        assert!(spawns(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dropped_reply_is_sent_once_more() {
        let dir = dir("drop");
        let exe = script(&dir);
        let fake = serve(&dir, Fake { drops: 1, ..with(7, PROTO, &build_of(&exe).expect("판")) });
        let daemon = Daemon::new(dir.clone(), exe.clone());
        assert_eq!(daemon.get("/api/x").expect("다시 보냄").0, 200);
        assert_eq!(fake.lock().expect("잠금").asked.len(), 2);
        fake.lock().expect("잠금").drops = 2;
        assert!(daemon.get("/api/y").is_err(), "다시 보내는 것은 한 번");
        assert_eq!(fake.lock().expect("잠금").asked.len(), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
