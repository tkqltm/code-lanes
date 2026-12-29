//! `code-lanesd build` 의 읽개 돌리기 — 언어마다 타입을 아는 읽개가 쓰임 표(`refgraph::sites` 가 읽는 꼴)를 낸다.
//! - Go: go.mod 폴더마다 `code-lanes-golite`(readers/go) 를 그 폴더에서 돌리고, 경로 앞에 그 폴더를 붙인다.
//! - TypeScript: git 이 아는 tsconfig.json 마다 references 를 따라 실제 파일을 가진 설정을 찾고, 설정마다
//!   readers/ts 의 syntax.js(문법 읽기) → engine.mjs(못 푼 메서드 부름만 tsgo) 를 돌린다. 경로는 저장소 기준으로 나온다.
//! - Python: readers/py/pysites.py 를 python3 로 한 번 — 문법 읽기 + 못 푼 부름만 ty 서버에 묻기 + import 줄.
//! - Rust: 맨 위 Cargo.toml 폴더마다 `code-lanes-rsyn`(readers/rust, 문법) → readers/rust/rasites.py(못 푼 지점만 rust-analyzer).
//! - 그 밖 언어: `code-lanes-tsread sites`(tree-sitter 문법 읽기). watch 는 TS · Python · Java(java.rs) · 문법 읽개를 띄워 두고(Live) 바뀐 파일만 알린다.
//!
//! 읽개를 못 돌리면(도구 · 읽개 폴더 · 받을 꾸러미 · 설정이 없음) 그 언어 파일은 문법 읽개가 대신 읽고(build::Away) 받는 법을 알린다.
//! 설정 폴더(go.mod · Cargo.toml) 밖의 파일과 어느 tsconfig 프로그램에도 안 든 파일(ts_own)도 정확한 읽개가 읽지 않으므로
//! 문법 읽개가 읽는다(build::Away::outside) —
//! 문법 읽개도 없으면 그 언어 선은 비운다. 답이 나빠지는 경우(표준 라이브러리 타입이 없음 ·
//! go.mod 의 Go 판이 남겨 둔 표준 타입보다 새것 · tsgo 가 못 읽는 baseUrl)는 조용히 넘기지 않고 알림으로 남긴다.

use crate::gate::tool;
use crate::i18n::{self, kof, tr, trf};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// 새 방식 짓기의 시한 · 멈춤 · 읽개 메모리 상한. 시한 · 멈춤이 둘 다 비어 있으면(옛 build · watch 명령) 읽개를 그대로 돌린다 — 따로 묶지 않아 Ctrl-C 가 읽개까지 간다
/// (그래서 메모리 상한도 지켜보지 않는다).
#[derive(Clone, Copy, Default)]
pub struct Run<'a> {
    pub deadline: Option<Instant>,
    pub stop: Option<&'a AtomicBool>,
    /// 읽개 하나(프로세스 묶음)가 쓸 수 있는 상주 메모리(MB). None = 기본(rss::default_cap_mb — 환경 변수 CODE_LANES_READER_MEM_MB, 없으면
    /// MemTotal 의 절반과 8192MB 가운데 작은 값), Some(0) = 상한 없음. 넘으면 묶음을 죽인다.
    pub mem_mb: Option<u64>,
    /// 문법 읽개의 파일별 사실 캐시 폴더(`<프로젝트 캐시>/facts`). None = 캐시 없이 읽는다. 데몬 환경에 `CODE_LANES_TSREAD_CACHE` 가 있으면
    /// 그 값을 따른다(빈 값 = 끔, 폴더 = 그 폴더를 나눠 씀) — 읽개가 그 변수를 그대로 이어받으므로 여기서는 건드리지 않는다.
    pub facts: Option<&'a Path>,
}

impl Run<'_> {
    /// 문법 읽개 명령에 사실 캐시 폴더를 넘긴다 — 환경 변수로(읽개 인자를 늘리지 않는다)
    fn give_facts(&self, cmd: &mut Command) {
        if let Some(dir) = self.facts.filter(|_| std::env::var_os("CODE_LANES_TSREAD_CACHE").is_none()) {
            cmd.env("CODE_LANES_TSREAD_CACHE", dir);
        }
    }

    fn limited(&self) -> bool {
        self.deadline.is_some() || self.stop.is_some()
    }

    /// 시한이 지났다
    pub fn expired(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }

    /// 시한이 지났거나 멈추라고 했다
    pub fn over(&self) -> bool {
        self.expired() || self.stop.is_some_and(|s| s.load(Ordering::SeqCst))
    }

    /// 읽개 하나가 쓸 수 있는 메모리 상한(KB). None = 지켜보지 않는다
    fn mem_cap_kb(&self) -> Option<u64> {
        match self.mem_mb {
            Some(0) => None,
            Some(mb) => Some(mb.saturating_mul(1024)),
            None => crate::rss::default_cap_mb().map(|mb| mb.saturating_mul(1024)),
        }
    }
}

/// code-lanes-tsread(별도 크레이트)가 stderr 로 내는 진행 줄 — 영어 판에서는 알려진 꼴만 옮기고 모르는 줄은 그대로 둔다.
/// 그 크레이트의 글은 여기서 고치지 않으므로, 꼴이 바뀌면 이 줄들이 한국어로 되돌아올 뿐 틀리지는 않는다.
fn tsread_line(l: &str) -> String {
    if i18n::current() == i18n::Lang::Ko {
        return l.to_string();
    }
    if let Some(note) = l.strip_prefix("알림: ") { // i18n:data
        return trf("알림: {}", &[&i18n::show(note)]);
    }
    if let Some(v) = i18n::pieces("{}: 파일 {} · 정의 {} · 부름 {} · 가져오기 {} · 못 읽은 자리 {}(파일 {})", l) { // i18n:data
        return trf("{}: 파일 {} · 정의 {} · 부름 {} · 가져오기 {} · 못 읽은 자리 {}(파일 {})", &[&v[0], &v[1], &v[2], &v[3], &v[4], &v[5], &v[6]]);
    }
    if let Some(v) = i18n::pieces("줄 {} — {} · 읽기 {}초 · 모두 {}초", l) { // i18n:data
        return trf("줄 {} — {} · 읽기 {}초 · 모두 {}초", &[&v[0], &v[1], &v[2], &v[3]]);
    }
    if let Some(v) = i18n::pieces("정의 {}(파일 {}) · 읽기 {}초", l) { // i18n:data
        return trf("정의 {}(파일 {}) · 읽기 {}초", &[&v[0], &v[1], &v[2]]);
    }
    l.to_string()
}

/// 읽개 스크립트(Go · Python · Java · PHP)가 stderr 로 내는 줄 — 영어 판에서는 `i18n::SCRIPT_NOTES` 에 있는 꼴만 옮기고 모르는 줄은 그대로 둔다.
fn script_line(l: &str) -> String {
    match l.strip_prefix("알림: ") { // i18n:data
        Some(note) => trf("알림: {}", &[&i18n::show(note)]),
        None => i18n::show(l),
    }
}

/// 띄워 둔 읽개의 stderr 줄을 이어 받아 지금 언어로 옮겨 내보낸다(자식이 직접 쓰면 옮길 길이 없다).
/// 이 줄기는 말 언어를 따로 받지 않으므로 서버의 기본 언어를 따른다(새 서버는 영어 기본, 옛 방식은 늘 한국어 — 줄은 바뀌지 않는다).
fn forward_stderr(name: String, err: std::process::ChildStderr) {
    let _ = std::thread::Builder::new().name("reader-stderr".into()).spawn(move || {
        use std::io::{BufRead, Write};
        let tree = name == tree_name();
        for line in std::io::BufReader::new(err).lines().map_while(Result::ok) {
            let out = match line.strip_prefix("문법 읽개: ").filter(|_| tree) { // i18n:data — tsread 가 줄 앞에 다는 제 이름
                Some(rest) => format!("{}: {}", tr("문법 읽개"), tsread_line(rest)),
                None => script_line(&line),
            };
            let _ = writeln!(std::io::stderr(), "{out}");
        }
    });
}

/// 시한이 지났거나 멈추라고 한 까닭 — 알림(자료)에 들어가므로 늘 한국어
fn over() -> String {
    kof("시한이 지났거나 멈추라고 해 돌리지 않음", &[])
}

/// 문법 읽개의 이름 — 오류 글 앞에 붙어 알림(자료)에 들어간다. 사람에게 보일 때 `i18n::show` 가 옮긴다
fn tree_name() -> String {
    kof("문법 읽개", &[])
}

/// 띄워 둔 읽개의 I/O 오류 — 이름 뒤에 붙인다(문법 읽개만 한국어 이름이라 옮길 열쇠가 따로 있다)
fn said(name: &str, e: impl std::fmt::Display) -> String {
    if name == tree_name() { kof("문법 읽개: {}", &[&e]) } else { format!("{name}: {e}") }
}
const LOOK: Duration = Duration::from_millis(20); // 시한 · 멈춤을 보는 사이
/// 메모리를 보는 사이 — 상한의 4분의 1 아래면 느긋이(프로세스 몇 개의 stat 을 읽는 값이라 작지만 20ms 마다 읽을 까닭은 없다), 가까워지면 촘촘히
const MEM_LOOK_FAR: Duration = Duration::from_millis(500);
const MEM_LOOK_NEAR: Duration = Duration::from_millis(100);
/// 묶음 전체를 재는 첫 재기까지(그 앞에는 묶음을 연 읽개 하나만 값싸게 잰다 — rss::Meter::leader_kb). 묶음 전체를 재려면 묶음의 프로세스를 찾으려고
/// /proc 의 모든 프로세스 stat 을 읽는다(이 기계는 약 1000개라 한 번 10~60ms). 지켜보는 실이 그 훑기 한가운데면 f 가 끝나도 그 실을 기다려야 해서,
/// 말 한 번이 짧은(띄워 둔 읽개에 알리기 · 답 기다리기 · 파일 하나의 정의 읽기, 20~60ms) 호출이 훑기만큼 늦게 끝났고 훑는 동안 읽개와 코어를 다퉜다.
/// 읽개가 손자(ty · tsgo)에 잡은 메모리는 이만큼 늦게 보이지만 상한을 넘는 읽개는 몇 초 · 몇 GB 단위라 막는 데는 지장이 없다.
const MEM_FIRST: Duration = Duration::from_millis(150);

/// 메모리 상한을 넘겨 묶음을 죽인 기록 — 죽일 때 잰 값 · 상한(MB)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemKill {
    pub used_mb: u64,
    pub cap_mb: u64,
}

impl MemKill {
    /// 읽개의 표준 오류 끝에 붙이는 영어 한 줄(ASCII — 구멍 줄에 그대로 실린다)
    fn line(&self) -> String {
        format!("killed: reader memory {} MB is over the {} MB limit (CODE_LANES_READER_MEM_MB)", self.used_mb, self.cap_mb)
    }

    /// 오류 글(알림 자료 — 늘 한국어)에 메모리 상한으로 죽였다는 덧붙임. 죽인 적이 없으면 글 그대로
    fn wrap(text: String, m: Option<MemKill>) -> String {
        match m {
            Some(m) => kof("{} — 읽개가 쓰는 메모리 {}MB 가 상한 {}MB 를 넘어 죽였다", &[&text, &m.used_mb, &m.cap_mb]),
            None => text,
        }
    }
}

/// f 가 도는 동안 지켜보다 시한을 넘거나 멈추라거나 메모리가 상한을 넘으면 target 에 SIGKILL(음수 = 묶음 전체 — 손자까지). 읽던 파이프가 닫혀 f 도 끝난다.
/// 돌려주는 것 = (f 의 값, 메모리로 죽였으면 그 기록). 메모리는 같은 지켜보는 실이 시한 · 멈춤을 보는 사이사이에 잰다(rss.rs).
fn guarded<T>(run: &Run, target: libc::pid_t, f: impl FnOnce() -> T) -> (T, Option<MemKill>) {
    if !run.limited() {
        return (f(), None);
    }
    /// f 가 panic 해도 지켜보는 실이 끝나게 — 자고 있는 실을 깨워 LOOK 만큼 더 기다리지 않게 한다(띄워 둔 읽개와 한 번 말을 주고받을 때마다 평균 10ms 가 얹히던 값)
    struct Done<'a>(&'a AtomicBool, std::thread::Thread);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
            self.1.unpark();
        }
    }
    let done = AtomicBool::new(false);
    let killed = std::sync::OnceLock::new();
    let cap = run.mem_cap_kb();
    let got = std::thread::scope(|s| {
        let watcher = s.spawn(|| {
            let mut meter = cap.map(|_| crate::rss::Meter::new(target));
            let (mut next, mut first) = (Instant::now(), true);
            while !done.load(Ordering::SeqCst) {
                if run.over() {
                    // SAFETY: kill 은 메모리를 만지지 않는다. target 은 아직 거두지 않은 우리 자식(또는 그 묶음)이다.
                    unsafe { libc::kill(target, libc::SIGKILL) };
                    return;
                }
                if let (Some(cap), Some(meter)) = (cap, meter.as_mut()) {
                    if Instant::now() >= next {
                        // 처음에는 묶음을 연 읽개 하나만(값싸게), 묶음 전체는 MEM_FIRST 뒤부터
                        let used = if first { meter.leader_kb() } else { meter.kb() };
                        if used > cap {
                            let _ = killed.set(MemKill { used_mb: used / 1024, cap_mb: cap / 1024 });
                            // SAFETY: 위와 같다
                            unsafe { libc::kill(target, libc::SIGKILL) };
                            return;
                        }
                        next = Instant::now() + if first { MEM_FIRST } else if used.saturating_mul(4) < cap { MEM_LOOK_FAR } else { MEM_LOOK_NEAR };
                        first = false;
                    }
                }
                std::thread::park_timeout(LOOK);
            }
        });
        let _done = Done(&done, watcher.thread().clone());
        f()
    });
    (got, killed.get().copied())
}

/// 우리 자식이 끝났나 — 끝났어도 거두지 않는다(WNOWAIT). 거두면 그 번호가 남의 것이 될 수 있어, 묶음에 보낼 신호가 남아 있는 동안은 이것으로만 본다.
/// wait 면 끝날 때까지 기다린다. 자식이 아니면(이미 거뒀으면) 끝난 것으로 본다.
fn ended(pid: libc::pid_t, wait: bool) -> bool {
    let flags = libc::WEXITED | libc::WNOWAIT | if wait { 0 } else { libc::WNOHANG };
    loop {
        // SAFETY: siginfo_t 는 모두 0 이어도 되는 값이고, waitid 는 그 자리에만 쓴다. si_pid 는 waitid 가 채운(또는 0 인) 칸이다
        let (r, pid) = unsafe {
            let mut info: libc::siginfo_t = std::mem::zeroed();
            let r = libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, flags);
            (r, info.si_pid())
        };
        if r == 0 {
            return pid != 0;
        }
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            return true;
        }
    }
}

/// fds 에 일이 생기거나 LOOK 이 지날 때까지 — 생긴 수(0 = 조용했다)
fn poll(fds: &mut [libc::pollfd]) -> std::io::Result<usize> {
    // SAFETY: fds 는 살아 있는 자리이고 길이를 함께 넘긴다
    let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, LOOK.as_millis() as libc::c_int) };
    match std::io::Error::last_os_error() {
        _ if n >= 0 => Ok(n as usize),
        e if e.kind() == std::io::ErrorKind::Interrupted => Ok(0),
        e => Err(e),
    }
}

/// 읽개가 끝난 뒤 남은 손자가 파이프를 쥐고 있어도 더 기다리는 시간
const LINGER: Duration = Duration::from_secs(1);

/// 읽개의 두 갈래 출력을 끝까지 읽고 읽개가 끝나기를 기다린다(거두지는 않는다). 손자가 파이프를 쥔 채 남으면 파이프는 닫히지 않으므로
/// "닫힐 때까지"가 아니라 "읽개가 끝나고 조용해질 때까지" 읽는다 — 묶음 밖으로 나간 손자는 묶음째 죽여도 남는다.
fn drain(child: &mut std::process::Child, run: &Run) -> std::io::Result<(Vec<u8>, Vec<u8>)> {
    use std::io::Read;
    use std::os::fd::{AsRawFd, OwnedFd};
    let pid = child.id() as libc::pid_t;
    let mut pipes = [child.stdout.take().map(OwnedFd::from), child.stderr.take().map(OwnedFd::from)].map(|p| p.map(std::fs::File::from));
    let mut got = [Vec::new(), Vec::new()];
    let mut buf = vec![0u8; 64 * 1024];
    let mut gone: Option<Instant> = None;
    while pipes.iter().any(Option::is_some) {
        if gone.is_none() && ended(pid, false) {
            gone = Some(Instant::now());
        }
        let mut fds = [0, 1].map(|i| libc::pollfd { fd: pipes[i].as_ref().map_or(-1, |p| p.as_raw_fd()), events: libc::POLLIN, revents: 0 });
        let quiet = poll(&mut fds)? == 0;
        for i in 0..2 {
            let Some(pipe) = pipes[i].as_mut().filter(|_| fds[i].revents != 0) else { continue };
            match pipe.read(&mut buf) {
                Ok(0) => pipes[i] = None,
                Ok(n) => got[i].extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        // 조용하면 잠깐 뒤에(시한이 지났으면 바로), 손자가 쉬지 않고 쓰면 그 열 배 뒤에 그만 읽는다
        if gone.is_some_and(|t| if quiet { run.over() || t.elapsed() >= LINGER } else { t.elapsed() >= 10 * LINGER }) {
            break;
        }
    }
    ended(pid, true);
    let [out, err] = got;
    Ok((out, err))
}

/// 띄워 둔 읽개의 파이프에 읽을 것 · 쓸 자리가 생길 때까지 — 읽개가 끝났는데 조용하면 false(손자가 파이프를 쥐고 있으면 닫힘을 못 본다)
fn ready_for(fd: libc::c_int, events: libc::c_short, pid: libc::pid_t) -> std::io::Result<bool> {
    loop {
        let gone = ended(pid, false); // 먼저 본다 — 끝나기 직전에 쓴 답은 아래 poll 이 본다
        if poll(&mut [libc::pollfd { fd, events, revents: 0 }])? > 0 {
            return Ok(true);
        }
        if gone {
            return Ok(false);
        }
    }
}

/// 띄워 둔 읽개의 다음 한 줄 — 끝났으면 빈 글
fn read_line(from: &mut std::io::BufReader<std::process::ChildStdout>, pid: libc::pid_t) -> std::io::Result<String> {
    use std::io::BufRead;
    use std::os::fd::AsRawFd;
    let mut line = Vec::new();
    while !line.ends_with(b"\n") && (!from.buffer().is_empty() || ready_for(from.get_ref().as_raw_fd(), libc::POLLIN, pid)?) {
        let buf = from.fill_buf()?;
        if buf.is_empty() {
            break;
        }
        let used = buf.iter().position(|b| *b == b'\n').map_or(buf.len(), |i| i + 1);
        line.extend_from_slice(&buf[..used]);
        from.consume(used);
    }
    String::from_utf8(line).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// 띄워 둔 읽개에 한 줄을 보낸다. 쓸 자리가 났을 때 PIPE_BUF 만큼씩만 써서 쓰는 중에 멈추지 않는다(읽개가 끝나면 쓸 자리를 더 기다리지 않는다)
fn write_line(to: &mut std::process::ChildStdin, pid: libc::pid_t, line: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    for part in line.as_bytes().chunks(libc::PIPE_BUF) {
        if !ready_for(to.as_raw_fd(), libc::POLLOUT, pid)? {
            return Err(std::io::Error::from_raw_os_error(libc::EPIPE));
        }
        to.write_all(part)?;
    }
    Ok(())
}

/// 읽개 한 번 돌리기 = cmd.output(). 시한 · 멈춤이 있으면 따로 묶음(process group)으로 띄워, 넘으면 묶음째 죽인다 —
/// 읽개가 쓰는 메모리가 상한(Run::mem_mb)을 넘어도 죽이고, 그때는 표준 오류 끝에 영어 한 줄을 남긴다(`killed: …`).
pub fn output(cmd: &mut Command, run: &Run) -> std::io::Result<Output> {
    if !run.limited() {
        return crate::lowprio::plain(cmd).output();
    }
    if run.over() {
        return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, over()));
    }
    let mut child = crate::lowprio::grouped(cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())).spawn()?;
    let group = -(child.id() as libc::pid_t);
    let (got, mem) = guarded(run, group, || drain(&mut child, run));
    // 묶음에 남은 손자(ty · tsgo)를 정리한다. 여기까지는 읽개를 거두지 않았고(ended) 지켜보는 실도 끝났으니 묶음 번호가 남의 것이 됐을 수 없다
    // SAFETY: kill 은 메모리를 만지지 않는다
    unsafe { libc::kill(group, libc::SIGKILL) };
    let status = child.wait()?;
    let (stdout, stderr) = got?;
    let mut o = Output { status, stdout, stderr };
    if let Some(m) = mem {
        if !o.stderr.is_empty() && !o.stderr.ends_with(b"\n") {
            o.stderr.push(b'\n');
        }
        o.stderr.extend_from_slice(format!("{}\n", m.line()).as_bytes());
    }
    Ok(o)
}

/// go.mod 가 있는 폴더(저장소 안 경로, 맨 위는 ""). git 이 아는 파일에서 찾는다.
pub fn go_mod_dirs(files: &[String]) -> Vec<String> {
    let mut out: Vec<String> = files
        .iter()
        .filter_map(|f| if f == "go.mod" { Some(String::new()) } else { f.strip_suffix("/go.mod").map(String::from) })
        .collect();
    out.sort();
    out
}

/// 문법 읽개가 파일을 읽을지 정하는 한도(MAX_BYTES · HEAD) — code-lanes-tsread 의 그 파일을 그대로 쓴다(값을 두 곳에 두지 않는다)
#[path = "../../../readers/tree-sitter/src/limits.rs"]
mod tsread_limits;

/// 확장자 · 이름으로는 갈래를 알 수 없는 파일 — 첫 줄 #! 이 셸이면(shell_script) 문법 읽개 몫의 코드 파일이다(`bin/deploy` · `.githooks/pre-commit`)
pub fn by_first_line(f: &str) -> bool {
    tsread_limits::extensionless(f) && !crate::refgraph::is_code(f)
}

/// 첫 줄이 셸의 `#!` 인가 — tsread(read.rs)와 같은 규칙으로 앞 SHEBANG_HEAD 바이트만 본다. 보통 파일만 연다(파이프 · 소켓에 멈추지 않게)
pub fn shell_script(path: &Path) -> bool {
    use std::io::Read;
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut head = Vec::with_capacity(tsread_limits::SHEBANG_HEAD);
    let read = std::fs::File::open(path).and_then(|f| f.take(tsread_limits::SHEBANG_HEAD as u64).read_to_end(&mut head));
    read.is_ok() && tsread_limits::interpreter(&head).is_some_and(|run| tsread_limits::SHELLS.contains(&run))
}

/// 문법 읽개(code-lanes-tsread)가 글로 보고 읽는 파일인가 — tsread 와 같은 규칙: MAX_BYTES 보다 크면 읽지 않고, 파일 전체를 UTF-8 로 읽되
/// 맞지 않는 바이트는 U+FFFD 로 바꾸고(read_text), 그 앞 HEAD(8KB) 에 NUL 과 U+FFFD 가 함께 있으면 글이 아니다(spec::pick, MPEG-TS 동영상 .ts). 못 읽는 파일도 아니다.
pub fn tree_text(path: &Path) -> bool {
    if std::fs::metadata(path).map_or(true, |m| m.len() as usize > tsread_limits::MAX_BYTES) {
        return false;
    }
    let Ok(bytes) = std::fs::read(path) else { return false };
    let text = String::from_utf8_lossy(&bytes);
    let mut end = text.len().min(tsread_limits::HEAD);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];
    !(head.contains('\0') && head.contains('\u{FFFD}'))
}

/// 프로젝트 뿌리 기준 `file` 을 그 아래 폴더 `dir` 에서 본 적기로(`a/x` 에서 `a/b/y.rs` → `../b/y.rs`) — rasites 의 os.path.relpath 와 같은 꼴
fn from_dir(dir: &str, file: &str) -> String {
    let from: Vec<&str> = dir.split('/').collect();
    let to: Vec<&str> = file.split('/').collect();
    let same = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    format!("{}{}", "../".repeat(from.len() - same), to[same..].join("/"))
}

/// 앞에 `dir/` 를 붙인 뒤의 `dir/../x` 를 `x` 로. 프로젝트 뿌리 위로 나가는 줄은 버린다.
fn climb(table: String) -> String {
    if !table.contains("/../") {
        return table;
    }
    let tidy = |path: &str| -> Option<String> {
        let mut out: Vec<&str> = Vec::new();
        for part in path.split('/') {
            if part == ".." {
                out.pop()?;
            } else {
                out.push(part);
            }
        }
        Some(out.join("/"))
    };
    let mut done = String::with_capacity(table.len());
    for line in table.lines() {
        let mut cols: Vec<&str> = line.split('\t').collect();
        if cols.len() > 2 {
            let (Some(a), Some(b)) = (tidy(cols[0]), tidy(cols[2])) else { continue };
            (cols[0], cols[2]) = (&a, &b);
            done.push_str(&cols.join("\t"));
        } else {
            done.push_str(line);
        }
        done.push('\n');
    }
    done
}

/// 쓰임 표 줄의 1칸(쓴 파일) · 3칸(정의 파일) 앞에 `dir/` 를 붙인다. `#` 줄은 버린다.
pub fn prefix_rows(tsv: &str, dir: &str) -> String {
    let mut out = String::with_capacity(tsv.len() + if dir.is_empty() { 0 } else { tsv.len() / 4 });
    if dir.is_empty() {
        // 앞에 붙일 것이 없으면 줄을 칸으로 쪼갰다 다시 붙일 까닭이 없다(같은 글) — 바뀐 뒤마다 수천 줄을 다시 읽는 길이라 아낀다
        for line in tsv.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            out.push_str(line);
            out.push('\n');
        }
        return out;
    }
    for line in tsv.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut cols: Vec<&str> = line.split('\t').collect();
        let (a, b);
        if !dir.is_empty() && cols.len() > 2 {
            a = format!("{dir}/{}", cols[0]);
            b = format!("{dir}/{}", cols[2]);
            cols[0] = &a;
            cols[2] = &b;
        }
        out.push_str(&cols.join("\t"));
        out.push('\n');
    }
    out
}

/// `go 1.22` · `go1.26.11` → (1, 22, 0) · (1, 26, 11)
fn go_version(s: &str) -> Option<(u32, u32, u32)> {
    let v = s.trim().trim_start_matches("go").trim();
    let mut n = v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).map(|p| p.parse::<u32>().ok());
    Some((n.next()??, n.next()??, n.next().flatten().unwrap_or(0)))
}

/// go.mod 의 `go` 줄
pub fn gomod_go(text: &str) -> Option<String> {
    text.lines().map(str::trim).find_map(|l| l.strip_prefix("go ").map(|v| v.trim().to_string()))
}

/// 읽개 알림(표준 오류)에서 답이 나빠지는 경우를 찾는다.
pub fn go_warnings(dir: &str, stderr: &str, gomod: Option<&str>) -> Vec<String> {
    let at = if dir.is_empty() { kof("맨 위", &[]) } else { dir.to_string() };
    let mut out = Vec::new();
    if stderr.contains("빈 껍데기로 푼다") { // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
        out.push(kof("Go({}): 표준 라이브러리 타입이 없어 io.Writer 같은 표준 값의 메서드 부름을 놓친다 — Go 를 깔거나(GOROOT) 표준 타입 캐시를 code-lanesd 옆 go-std/ 에 둔다", &[&at]));
    }
    if let Some(line) = stderr.lines().find(|l| l.contains("남겨 둔 타입 파일만 쓴다")) { // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
        let cache = line.split('/').find(|p| p.starts_with("go") && go_version(p).is_some());
        if let (Some(c), Some(m)) = (cache, gomod) {
            if go_version(m) > go_version(c) {
                out.push(kof("Go({}): go.mod 은 Go {} 인데 표준 타입 캐시는 {} — 그 사이에 생긴 표준 함수를 쓰는 값의 메서드 부름을 놓칠 수 있다(Go {} 이상을 깔면 풀림)", &[&at, &m, &c, &m]));
            }
        }
    }
    out
}

/// 도구가 뿌리 밖의 것인가 — 적힌 길 · 폴더만 정리한 길 · 전부 정리한 길 가운데 하나라도 뿌리 안이면 아니다.
/// 서버 실행 파일 옆의 도구는 뿌리 안이어도 받는다(code-lanes 저장소 자체를 그릴 때).
pub fn outside(tool: &Path, root: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let root = real(root).unwrap_or_else(|| root.to_path_buf());
    let written = std::path::absolute(tool).unwrap_or_else(|_| tool.to_path_buf());
    let dir_only = written.parent().zip(written.file_name()).and_then(|(dir, name)| real(dir).map(|dir| dir.join(name)));
    let beside = std::env::current_exe().ok().and_then(|exe| real(exe.parent()?));
    if beside.is_some() && dir_only.as_deref().and_then(Path::parent) == beside.as_deref() {
        return true;
    }
    ![Some(written), dir_only, real(tool)].into_iter().flatten().any(|p| p.starts_with(&root))
}

/// PATH 글에서 name 을 찾는다 — 상대 · 빈 항목은 건너뛰고(지금 폴더의 것을 고르지 않는다), ok 가 아닌 것은 넘긴다.
/// 아무것도 없으면 Err(None), ok 가 아닌 것뿐이면 Err(Some(처음 것)).
pub fn find_in(path: &std::ffi::OsStr, name: &Path, ok: &dyn Fn(&Path) -> bool) -> Result<PathBuf, Option<PathBuf>> {
    let mut refused = None;
    for p in std::env::split_paths(path).filter(|dir| dir.is_absolute()).map(|dir| dir.join(name)).filter(|p| p.is_file()) {
        if ok(&p) {
            return Ok(p);
        }
        refused.get_or_insert(p);
    }
    Err(refused)
}

/// 바깥 도구 찾기: 인자 → 환경 변수 → code-lanesd 옆 → PATH.
/// 인자 · 환경 변수로 받은 것이 경로(`/` 가 든 글)인데 그 파일이 없으면 없음이다 — 다음 자리로 넘어가지 않는다(알려 준 것과 다른 도구를 몰래 쓰지 않게).
/// 그 언어는 문법 읽개가 대신 읽고 알림을 남긴다. 이름만이면(`--node node`) PATH 에서 찾는다.
pub fn find_tool(given: Option<&Path>, env: &str, name: &str) -> Option<PathBuf> {
    find_tool_where(given, env, name, &|_| true).ok()
}

/// find_tool 가운데 ok 인 것만 — code-lanesd 옆의 것은 묻지 않는다. Err 는 find_in 과 같다.
pub fn find_tool_where(given: Option<&Path>, env: &str, name: &str, ok: &dyn Fn(&Path) -> bool) -> Result<PathBuf, Option<PathBuf>> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    if let Some(p) = given.map(Path::to_path_buf).or_else(|| std::env::var_os(env).filter(|v| !v.is_empty()).map(PathBuf::from)) {
        if !p.as_os_str().as_encoded_bytes().contains(&b'/') {
            return find_in(&path, &p, ok);
        }
        return match p.is_file() {
            false => Err(None),
            true if ok(&p) => Ok(p),
            true => Err(Some(p)),
        };
    }
    if let Some(p) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(name))).filter(|p| p.is_file()) {
        return Ok(p);
    }
    find_in(&path, Path::new(name), ok)
}

/// 읽개를 돌릴 Python. 알려 준 것(인자 · CODE_LANES_PYTHON)과 code-lanesd 옆의 것은 그대로 쓰고, PATH 에서 찾을 때는 가장 새 3.x 를 고른다 —
/// 기본 `python3` 가 낡은 기계에서는 새 문법으로 쓴 파일을 못 읽어 그 선이 통째로 빈다. Err 는 find_in 과 같다.
pub fn find_python_where(given: Option<&Path>, root: &Path, ok: &dyn Fn(&Path) -> bool) -> Result<PathBuf, Option<PathBuf>> {
    let named = given.is_some() || std::env::var_os("CODE_LANES_PYTHON").is_some_and(|v| !v.is_empty());
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("python3"))).is_some_and(|p| p.is_file());
    if named || beside {
        return find_tool_where(given, "CODE_LANES_PYTHON", "python3", ok);
    }
    newest_python(&std::env::var_os("PATH").unwrap_or_default(), root, ok)
}

/// PATH 의 `python3` 보다 새 `python3.N` 이 있으면 그것. 새 것부터 실제로 판을 물어 도는 것만 쓴다(pyenv 의 자리표는 고르지 않은 판이면 실패한다).
/// 더 새 것이 없거나 안 돌면 `python3` 그대로. ok 가 아닌 것은 안 쓰고, 새로 더 찾는 후보 가운데 프로젝트(root) 안의 것은 어느 방식에서든
/// 판도 묻지 않는다 — 명령줄 build 가 프로젝트 안의 `python3` 를 받는 것은 전부터의 일이고, 그보다 더 많은 실행 파일을 띄우지 않는다.
fn newest_python(path: &std::ffi::OsStr, root: &Path, ok: &dyn Fn(&Path) -> bool) -> Result<PathBuf, Option<PathBuf>> {
    let plain = find_in(path, Path::new("python3"), ok);
    let mut named: Vec<(u32, PathBuf)> = Vec::new();
    for dir in std::env::split_paths(path).filter(|d| d.is_absolute()) {
        for (minor, file) in python_names(&dir) {
            let p = dir.join(&file);
            if minor >= 8 && p.is_file() && ok(&p) && outside(&p, root) {
                named.push((minor, p));
            }
        }
    }
    if named.is_empty() {
        return plain;
    }
    named.sort_by_key(|x| std::cmp::Reverse(x.0)); // 같은 판은 PATH 앞의 것(차례를 지키는 정렬)
    let have = plain.as_deref().ok().and_then(|p| python_minor(p, root));
    for (minor, p) in named {
        if have.is_some_and(|h| minor <= h) {
            break;
        }
        if python_minor(&p, root) == Some(minor) {
            return Ok(p);
        }
    }
    plain
}

/// 폴더 하나의 `python3.N` 이름들(N 은 숫자만 — `python3.12-config` · 자유 스레드 판 `python3.14t` 는 아니다) — 읽은 차례 그대로.
/// 고침 하나마다 도구를 찾는 길(Away::of · read_gaps · read_by)이 PATH 의 폴더(/usr/bin 은 수천 개)를 되풀이해 읽으면 한 번에 몇 ms 가 든다.
/// 폴더의 바뀐 시각 · inode 가 같은 동안은 이름이 그대로이므로 한 번만 읽는다(새 판을 깔아 이름이 생기면 폴더의 시각이 달라져 다시 읽는다).
/// 바뀐 지 2초가 안 된 폴더는 시각이 같아도 믿지 않는다(같은 시계 눈금 안의 두 번째 바뀜을 놓치지 않게). 파일이 있는지 · 돌아가는지는 부르는 쪽이 늘 새로 본다.
fn python_names(dir: &Path) -> Vec<(u32, std::ffi::OsString)> {
    use std::os::unix::fs::MetadataExt;
    type Listing = (i64, u64, Vec<(u32, std::ffi::OsString)>);
    static LISTED: std::sync::Mutex<Vec<(PathBuf, Listing)>> = std::sync::Mutex::new(Vec::new());
    let read = || -> Vec<(u32, std::ffi::OsString)> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = e.file_name();
            let Some(minor) = file.to_str().and_then(|n| n.strip_prefix("python3.")).filter(|m| m.bytes().all(|b| b.is_ascii_digit())).and_then(|m| m.parse::<u32>().ok()) else { continue };
            out.push((minor, file));
        }
        out
    };
    let Ok(meta) = std::fs::metadata(dir) else { return read() };
    let stamp = meta.mtime() * 1_000_000_000 + meta.mtime_nsec();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64);
    let settled = now.saturating_sub(stamp) >= 2_000_000_000;
    if settled {
        if let Ok(all) = LISTED.lock() {
            if let Some((_, (t, ino, names))) = all.iter().find(|(d, _)| d == dir) {
                if *t == stamp && *ino == meta.ino() {
                    return names.clone();
                }
            }
        }
    }
    let names = read();
    if settled {
        if let Ok(mut all) = LISTED.lock() {
            all.retain(|(d, _)| d != dir);
            all.push((dir.to_path_buf(), (stamp, meta.ino(), names.clone())));
        }
    }
    names
}

/// 실행 파일의 정체 — 경로 · 바뀐 시각(ns) · 크기 · inode. 심볼릭 링크는 가리키는 파일의 것이라 판을 바꿔 깔면 달라진다.
pub type FileId = (PathBuf, i64, u64, u64);

pub fn file_id(p: &Path) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(p).ok()?;
    Some((p.to_path_buf(), m.mtime() * 1_000_000_000 + m.mtime_nsec(), m.size(), m.ino()))
}

/// 이미 물어본 Python 의 판 번호 — 고침 하나마다 도구를 찾는 길(Away::of · read_gaps · read_by)이 같은 실행 파일에 판을 다시 물으면
/// 프로세스를 두 번(python3 · python3.N) 띄워 한 번에 약 45ms 가 든다. 정체가 같은 동안은 답이 같으니 한 번만 묻는다 — 새 판을 깔면(파일이 바뀌면) 다시 묻는다.
static PYTHON_MINORS: std::sync::Mutex<Vec<(FileId, u32)>> = std::sync::Mutex::new(Vec::new());

/// 그 Python 3 의 둘째 판 번호 — 띄우지 못하거나 10초 안에 답이 없으면 None. `-I -S` 라 지금 폴더 · site 의 코드는 돌지 않는다.
/// 물어서 얻은 판 번호는 실행 파일의 정체(file_id)가 같은 동안 기억한다(못 얻은 것은 기억하지 않는다 — 다음에 다시 시도).
fn python_minor(python: &Path, root: &Path) -> Option<u32> {
    let id = file_id(python)?;
    if let Some(minor) = PYTHON_MINORS.lock().ok().and_then(|m| m.iter().find(|(k, _)| *k == id).map(|(_, v)| *v)) {
        return Some(minor);
    }
    let minor = ask_python_minor(python, root)?;
    if let Ok(mut m) = PYTHON_MINORS.lock() {
        m.retain(|(k, _)| k.0 != id.0); // 같은 경로의 옛 정체는 버린다
        m.push((id, minor));
    }
    Some(minor)
}

fn ask_python_minor(python: &Path, root: &Path) -> Option<u32> {
    let mut child = tool(python, root).args(["-I", "-S", "-c", "import sys; print(sys.version_info[0], sys.version_info[1])"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let started = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if started.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let said = String::from_utf8(child.wait_with_output().ok()?.stdout).ok()?;
    said.trim().strip_prefix("3 ")?.parse().ok()
}

/// 표준 타입 캐시 자리: 인자 → 환경 변수 → 사용자 캐시(비었고 code-lanesd 옆 go-std/ 가 있으면 그것).
pub fn go_cache(given: Option<&Path>) -> PathBuf {
    if let Some(p) = given {
        return p.to_path_buf();
    }
    if let Some(p) = std::env::var_os("CODE_LANES_GO_CACHE").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    let home = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")));
    let user = home.unwrap_or_else(std::env::temp_dir).join("code-lanes").join("go-std");
    let empty = std::fs::read_dir(&user).map_or(true, |mut d| d.next().is_none());
    let bundled = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("go-std"))).filter(|p| p.is_dir());
    match bundled {
        Some(b) if empty => b,
        _ => user,
    }
}

/// Go 모듈마다 읽개를 돌려 쓰임 표(경로는 저장소 기준) · 알림을 낸다.
/// within(새 방식의 프로젝트 뿌리)이 있으면 읽개는 그 밖을 가리키는 .go 링크를 읽지 않고, 같은 파일 안 부름도 낸다(refgraph::exact_local).
pub fn go_sites(root: &Path, files: &[String], bin: &Path, cache: &Path, within: Option<&Path>, run: &Run) -> Result<(Vec<String>, Vec<String>), String> {
    let (mut tables, mut notes) = (Vec::new(), Vec::new());
    for dir in go_mod_dirs(files) {
        let cwd = if dir.is_empty() { root.to_path_buf() } else { root.join(&dir) };
        let disp = crate::maps::scratch("golite-disp").with_extension("tsv");
        let t0 = std::time::Instant::now();
        let mut cmd = tool(bin, root);
        cmd.current_dir(&cwd).arg("-ext=stdsrc").arg("-cache").arg(cache).arg("-dispatch").arg(&disp);
        if let Some(top) = within {
            let mut flag = std::ffi::OsString::from("-within=");
            flag.push(top);
            cmd.arg(flag).arg("-local");
        }
        let out = output(&mut cmd, run)
            .map_err(|e| format!("{}: {e}", bin.display()))?;
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !out.status.success() {
            let _ = std::fs::remove_file(&disp);
            return Err(format!("{} ({}): {}", bin.display(), cwd.display(), stderr.trim()));
        }
        let gomod = std::fs::read_to_string(cwd.join("go.mod")).ok().and_then(|t| gomod_go(&t));
        notes.extend(go_warnings(&dir, &stderr, gomod.as_deref()));
        let d = std::fs::read_to_string(&disp).unwrap_or_default();
        let _ = std::fs::remove_file(&disp);
        let uses = String::from_utf8_lossy(&out.stdout);
        let (used, impls) = (uses.lines().count(), d.lines().filter(|l| !l.starts_with('#')).count());
        let place = if dir.is_empty() { i18n::tr("맨 위") } else { dir.clone() };
        eprintln!("{}", trf("Go({}): 쓰임 {}줄 · 구현 {}줄 · {}초", &[&place, &used, &impls, &format_args!("{:.1}", t0.elapsed().as_secs_f64())]));
        tables.push(prefix_rows(&uses, &dir));
        tables.push(prefix_rows(&d, &dir));
    }
    Ok((tables, notes))
}

/// readers 폴더(ts/syntax.js · py/pysites.py · rust/rasites.py 를 품은 곳): 인자 → CODE_LANES_READERS → code-lanesd 위 폴더들에서 찾기.
pub fn find_readers(given: Option<&Path>) -> Option<PathBuf> {
    let ok = |d: &Path| ["ts/syntax.js", "py/pysites.py", "rust/rasites.py", "php/phpsites.php"].iter().any(|f| d.join(f).is_file());
    if let Some(p) = given {
        return Some(p.to_path_buf());
    }
    if let Some(p) = std::env::var_os("CODE_LANES_READERS").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).map(|a| a.join("readers")).find(|d| ok(d))
}

/// git 이 아는 tsconfig.json(이름이 딱 그것)
pub fn ts_configs(files: &[String]) -> Vec<String> {
    let mut out: Vec<String> = files.iter().filter(|f| f.rsplit('/').next() == Some("tsconfig.json") && !f.split('/').any(|p| p == "node_modules")).cloned().collect();
    out.sort();
    out
}

/// within(새 방식의 프로젝트 뿌리)이 있으면 TS 읽개는 그 밖을 가리키는 링크를 프로젝트 파일로 안 본다.
fn node_cmd(node: &Path, root: &Path, within: Option<&Path>) -> Command {
    bounded(node, root, within)
}

/// 읽개를 띄우는 명령 — within(새 방식의 프로젝트 뿌리)이 있으면 읽개는 그 밖을 가리키는 링크를 읽지 않는다. 옛 방식은 물려받은 값도 지운다.
fn bounded(program: &Path, root: &Path, within: Option<&Path>) -> Command {
    let mut cmd = tool(program, root);
    match within {
        Some(top) => cmd.env("CODE_LANES_WITHIN", top),
        None => cmd.env_remove("CODE_LANES_WITHIN"),
    };
    cmd
}

fn node_run(node: &Path, script: &Path, root: &Path, args: &[&str], within: Option<&Path>, run: &Run) -> Result<(String, String), String> {
    let out = output(node_cmd(node, root, within).arg(script).args(args), run).map_err(|e| format!("{}: {e}", node.display()))?;
    let (o, e) = (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
    if !out.status.success() {
        return Err(format!("{} {}: {}", script.display(), args.join(" "), e.trim()));
    }
    Ok((o, e))
}

/// TS 읽개가 정말 읽는 것 — git 이 아는 tsconfig.json 들을 TypeScript 에게 읽혀 얻은 답(syntax.js 의 ownOf). include 규칙을 따로 어림하지 않는다:
/// 여기 없는 .ts · .js 는 문법 읽개가 읽는다(build::Away). 경로는 모두 뿌리 기준.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TsOwn {
    /// references 를 따라 실제 파일을 가진 설정들(차례대로) — 읽개를 이것마다 하나씩 돌린다
    pub leaves: Vec<String>,
    /// 그 설정들이 담는 파일(.d.ts 도 — 타입으로 읽는다)
    pub files: std::collections::HashSet<String>,
    /// 답이 기대는 설정 글(extends 로 이어진 것 · 찾아봤지만 아직 없는 것도) — 이것이 바뀌면 다시 묻는다
    pub confs: std::collections::HashSet<String>,
    /// 읽지 못한 설정 알림 — 그 설정의 파일은 files 에 없어 문법 읽개가 읽는다
    pub notes: Vec<String>,
}

impl TsOwn {
    /// 읽개의 답을 더한다 — 끝 표시가 없으면(글이 잘렸다) 아무것도 더하지 않고 false
    fn add(&mut self, text: &str) -> bool {
        if text.lines().next_back() != Some("end") {
            return false;
        }
        for line in text.lines() {
            match line.split_once('\t') {
                Some(("leaf" | "file" | "conf", f)) if f.contains(char::is_control) => {} // 이름에 탭이 든 길 — 명령의 칸을 흔든다
                Some(("leaf", f)) => self.leaves.push(f.to_string()),
                Some(("file", f)) => {
                    self.files.insert(f.to_string());
                }
                Some(("conf", f)) => {
                    self.confs.insert(f.to_string());
                }
                Some(("bad", rest)) => {
                    let (cfg, why) = rest.split_once('\t').unwrap_or((rest, ""));
                    self.notes.push(kof("TS: {} 를 읽지 못함 — {}", &[&cfg, &why]));
                }
                _ => {}
            }
        }
        true
    }

    fn sorted(mut self) -> TsOwn {
        self.leaves.sort();
        self.leaves.dedup();
        self
    }
}

/// node 하나가 맡는 설정 수 — 설정 하나는 수 밀리초이고 node 를 띄우는 값(0.3초)이 거의 전부라 모아서 묻는다. 설정이 많으면 넷까지 나란히.
const TS_OWN_EACH: usize = 12;

/// TS 읽개가 읽는 파일을 묻는다(`node syntax.js --own`). node 가 죽으면 그 설정들은 읽지 못한 것으로 — 읽개도 그 설정을 돌리지 않고 파일은 문법 읽개가 읽는다.
/// within 은 읽개를 돌릴 때와 같은 것이어야 한다(뿌리 밖을 가리키는 링크를 읽개가 빼므로 여기서도 빠져야 한다).
pub fn ts_own(root: &Path, files: &[String], node: &Path, readers: &Path, within: Option<&Path>, run: &Run) -> TsOwn {
    let (configs, syntax, root_s) = (ts_configs(files), readers.join("ts").join("syntax.js"), root.to_string_lossy());
    let mut own = TsOwn::default();
    if configs.is_empty() {
        return own;
    }
    let each = configs.len().div_ceil(configs.len().div_ceil(TS_OWN_EACH).min(4));
    type Asked<'a> = (&'a [String], Result<(String, String), String>); // 설정들 · (표준 출력, 표준 오류) 또는 오류
    let asked: Vec<Asked> = std::thread::scope(|s| {
        let ask = |some: &[String]| node_run(node, &syntax, root, &["--own", &root_s].into_iter().chain(some.iter().map(String::as_str)).collect::<Vec<_>>(), within, run);
        let handles: Vec<_> = configs.chunks(each).map(|some| (some, s.spawn(move || ask(some)))).collect();
        handles.into_iter().map(|(some, h)| (some, h.join().unwrap_or_else(|_| Err(kof("읽개 실이 멈췄다", &[]))))).collect()
    });
    let mut lost = 0;
    for (some, got) in asked {
        match got.and_then(|(out, _)| if own.add(&out) { Ok(()) } else { Err(kof("답이 잘렸다", &[])) }) {
            Ok(()) => {}
            Err(e) => {
                lost += some.len();
                own.notes.extend(some.iter().map(|cfg| kof("TS: {} 를 읽지 못함 — {}", &[cfg, &e])));
            }
        }
    }
    // node 가 낡아(배포판의 12 · 16) 읽개가 문법 오류로 끝나도 여기로 온다 — 답에서 "exact 인데 부르는 곳 0" 으로 읽히지 않게
    if lost > 0 {
        own.notes.push(format!("{}ts: TS: the type-aware reader failed on {lost} of {} tsconfig.json files (it needs Node.js 18 or newer), so calls through values of unknown type can be missing. Use search.", crate::build::GAP, configs.len()));
    }
    own.sorted()
}

/// TypeScript 쓰임 표 · 알림. own = 돌릴 설정들(ts_own). 엔진이 죽으면 그 설정은 문법 결과만 쓰고 알린다.
pub fn ts_sites(root: &Path, own: &TsOwn, node: &Path, readers: &Path, within: Option<&Path>, run: &Run) -> (Vec<String>, Vec<String>) {
    let (syntax, engine) = (readers.join("ts").join("syntax.js"), readers.join("ts").join("engine.mjs"));
    let (mut tables, mut notes) = (Vec::new(), Vec::new());
    if !readers.join("ts").join("node_modules").join("ts6").is_dir() || !readers.join("ts").join("node_modules").join("tsgo").is_dir() {
        notes.push(kof("TS 읽개가 쓸 typescript 가 없어 TS 선을 비웠다 — 받는 법: `cd {} && npm install`", &[&readers.join("ts").display()]));
        return (tables, notes);
    }
    let root_s = root.to_string_lossy();
    notes.extend(own.notes.iter().cloned());
    for (i, leaf) in own.leaves.iter().enumerate() {
        let tmp = crate::maps::scratch(&format!("ts-{i}"));
        let (syn, unres, eng) = (tmp.with_extension("syn.tsv"), tmp.with_extension("unres.jsonl"), tmp.with_extension("eng.tsv"));
        let t0 = std::time::Instant::now();
        let s = node_run(node, &syntax, root, &[&root_s, leaf, &syn.to_string_lossy(), "--unresolved", &unres.to_string_lossy()], within, run);
        match s {
            Err(e) => {
                notes.push(kof("TS({}): 문법 읽기 실패 — {}", &[&leaf, &e]));
                notes.push(format!("{}ts: TS: the reader failed, so calls are missing. Use search.", crate::build::GAP));
            }
            Ok((_, err)) => {
                notes.extend(err.lines().filter_map(|l| l.strip_prefix("알림: ")).map(String::from)); // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
                tables.push(std::fs::read_to_string(&syn).unwrap_or_default());
                // 엔진은 물을 것이 없어도 출력 파일을 쓴다 — 없으면 돌지 않은 것이니 조용히 넘기지 않고 알린다
                let asked = node_run(node, &engine, root, &[&root_s, leaf, &unres.to_string_lossy(), &eng.to_string_lossy()], within, run)
                    .and_then(|_| std::fs::read_to_string(&eng).map_err(|e| e.to_string()));
                match asked {
                    Ok(t) => tables.push(t),
                    Err(e) => {
                        notes.push(kof("TS({}): tsgo 엔진이 실패해 obj.m() 꼴 부름을 놓쳤다 — {}", &[&leaf, &e]));
                        notes.push(format!("{}ts: TS: the type engine failed, so calls like obj.m() can be missing. Use search.", crate::build::GAP));
                    }
                }
                eprintln!("{}", trf("TS({}): {}초", &[&leaf, &format_args!("{:.1}", t0.elapsed().as_secs_f64())]));
            }
        }
        for p in [&syn, &unres, &eng] {
            let _ = std::fs::remove_file(p);
        }
    }
    (tables, notes)
}

/// 띄워 둔 읽개 하나 — 처음 다 읽으면 stdout 에 "ready <초>", stdin 의 "changed\tM:<경로>\tA:…\tD:…" 한 줄마다 다시 읽고 "done <초>".
/// 그 밖의 줄(error …)은 실패. 결과는 files 에 쓰고, 내리면(Drop) 프로세스와 files 를 지운다.
pub(crate) struct Resident {
    name: String,
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: std::io::BufReader<std::process::ChildStdout>,
    files: Vec<PathBuf>,
    /// 시한 · 멈춤을 걸려고 따로 묶음으로 띄웠다 — 죽일 때 묶음째(손자 ty · tsgo 까지)
    grouped: bool,
    /// 이미 거뒀으면 끝난 값 — 거둔 뒤에는 번호가 남의 것일 수 있어 신호도 물음도 보내지 않는다
    gone: Option<std::process::ExitStatus>,
}

impl Resident {
    /// run 이 비어 있지 않으면 따로 묶음으로 띄운다. 시한 · 멈춤은 대답을 기다리는 동안에만 건다(띄워 둔 채 잠잘 때는 안 건다).
    pub(crate) fn spawn(mut cmd: Command, name: String, files: Vec<PathBuf>, run: &Run) -> Result<Resident, String> {
        if run.over() {
            return Err(kof("{}: 시한이 지났거나 멈추라고 해 돌리지 않음", &[&name]));
        }
        let grouped = run.limited();
        if grouped {
            crate::lowprio::grouped(&mut cmd);
        } else {
            crate::lowprio::plain(&mut cmd);
        }
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{name}: {e}"))?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else { return Err(kof("{}: 띄워 둔 읽개와 잇지 못함", &[&name])) };
        if let Some(err) = child.stderr.take() {
            forward_stderr(name.clone(), err);
        }
        Ok(Resident { name, child, stdin, stdout: std::io::BufReader::new(stdout), files, grouped, gone: None })
    }

    fn target(&self) -> libc::pid_t {
        let pid = self.child.id() as libc::pid_t;
        if self.grouped {
            -pid
        } else {
            pid
        }
    }

    /// 다음 한 줄 — "ready …" · "done …" 이면 그 줄, 아니면 오류.
    fn answer(&mut self, run: &Run) -> Result<String, String> {
        self.here()?;
        let (target, pid, stdout) = (self.target(), self.child.id() as libc::pid_t, &mut self.stdout);
        let (read, mem) = guarded(run, target, || read_line(stdout, pid));
        let read = read.map_err(|e| MemKill::wrap(said(&self.name, e), mem))?;
        let line = read.trim_end().to_string();
        if read.is_empty() {
            return Err(MemKill::wrap(kof("{}: 띄워 둔 읽개가 끝났다", &[&self.name]), mem));
        }
        if line.starts_with("ready") || line.starts_with("done") { Ok(line) } else { Err(format!("{}: {line}", self.name)) }
    }

    /// 처음 읽기가 끝났다는 줄("ready <초>" 와 읽개가 덧붙이는 표시)을 돌려준다
    pub(crate) fn ready(&mut self, run: &Run) -> Result<String, String> {
        let t = self.answer(run)?;
        eprintln!("{}", trf("{}: 띄워 둠 · {}초", &[&i18n::show(&self.name), &t.trim_start_matches("ready ").trim_end_matches(" defs").trim_end_matches(" delta")]));
        Ok(t)
    }

    /// 이미 거둔 읽개면 오류
    fn here(&self) -> Result<(), String> {
        if self.gone.is_some() { Err(kof("{}: 띄워 둔 읽개가 끝났다", &[&self.name])) } else { Ok(()) }
    }

    fn send(&mut self, line: &str, run: &Run) -> Result<(), String> {
        self.here()?;
        let (target, pid, stdin) = (self.target(), self.child.id() as libc::pid_t, &mut self.stdin);
        let (wrote, mem) = guarded(run, target, || write_line(stdin, pid, line));
        wrote.map_err(|e| MemKill::wrap(said(&self.name, e), mem))
    }

    pub(crate) fn tell(&mut self, changes: &[(char, String)], run: &Run) -> Result<(), String> {
        let line: String = std::iter::once("changed".to_string()).chain(changes.iter().map(|(k, f)| format!("{k}:{f}"))).collect::<Vec<_>>().join("\t") + "\n";
        // 목록(build::list_files)이 이미 거르지만, 읽개의 말은 한 줄 · 한 칸이 이름 하나라 여기서도 막는다
        if changes.iter().any(|(_, f)| crate::build::breaks_lines(f)) {
            return Err(said(&self.name, "a file name with a tab or a line break cannot be sent to a reader"));
        }
        self.send(&line, run)
    }

    /// 한 줄을 보내고 답 한 줄("done …")을 기다린다 — 바뀜 알림(tell · done)이 아닌 요청(정의 목록 등)에 쓴다
    pub(crate) fn request(&mut self, line: &str, run: &Run) -> Result<String, String> {
        if line.contains(['\n', '\r']) {
            return Err(said(&self.name, "a request with a line break cannot be sent to a reader"));
        }
        self.send(&format!("{line}\n"), run)?;
        self.answer(run)
    }

    /// 읽개가 이미 끝났나(기다리지 않고 본다). 끝났으면 묶음에 남은 손자까지 정리하고 거둔다
    pub(crate) fn exited(&mut self) -> Option<std::process::ExitStatus> {
        if self.gone.is_none() && ended(self.child.id() as libc::pid_t, false) {
            self.reap();
        }
        self.gone
    }

    /// 묶음째 죽이고 거둔다 — 거두기 전이라 묶음 번호는 우리 것이다. 한 번만 한다
    fn reap(&mut self) {
        if self.gone.is_some() {
            return;
        }
        if self.grouped {
            // SAFETY: kill 은 메모리를 만지지 않는다
            unsafe { libc::kill(self.target(), libc::SIGKILL) };
        }
        let _ = self.child.kill();
        self.gone = self.child.wait().ok();
    }

    /// 읽개가 끝난 까닭 — 끝나는 중일 수 있어 잠깐(1초) 기다려 본다. 그때까지 살아 있으면 None(죽은 것이 아니다)
    pub(crate) fn fate(&mut self) -> Option<std::process::ExitStatus> {
        for _ in 0..50 {
            if let Some(status) = self.exited() {
                return Some(status);
            }
            std::thread::sleep(LOOK);
        }
        None
    }

    pub(crate) fn done(&mut self, run: &Run) -> Result<(), String> {
        let t = self.answer(run)?;
        eprintln!("{}: {t}", i18n::show(&self.name));
        Ok(())
    }

    pub(crate) fn read(&self, i: usize) -> String {
        std::fs::read_to_string(&self.files[i]).unwrap_or_default()
    }
}

impl Drop for Resident {
    fn drop(&mut self) {
        self.reap();
        for p in &self.files {
            if std::fs::remove_file(p).is_err() {
                let _ = std::fs::remove_dir_all(p); // Python 읽개의 링크 폴더 — 링크만 지우고 따라 들어가지 않는다
            }
        }
    }
}

/// 쓰임 표 한 벌 — 읽개와 서버가 같은 덩이를 나눠 쥔다
pub type Table = std::sync::Arc<String>;

/// code-lanesd watch 가 띄워 두는 읽개 — 지금 결과와, 바뀐 파일을 알리기.
pub trait Live: Send {
    /// 지금 결과 — (쓰임 표들, 알림들). 한 번 돌리는 읽개(ts_sites · py_sites · tree_sites)와 같은 차례.
    fn tables(&self) -> (Vec<String>, Vec<String>);
    /// tables() 와 같은 것을 나눠 쥘 수 있는 꼴로 — 표가 아주 큰 문법 읽개(1만 4천 파일짜리 저장소에서 약 80MB)가 서버와 같은 글 덩이를 한 벌만 쥐게 한다. 기본은 tables() 를 옮겨 담는다.
    fn tables_shared(&self) -> (Vec<Table>, Vec<String>) {
        let (tables, notes) = self.tables();
        (tables.into_iter().map(Table::new).collect(), notes)
    }
    /// 지금 읽지 않는 파일(있다는 것만) — update 앞에 부른다. 문법 읽개만 쓴다.
    fn known(&mut self, _unread: &[String]) {}
    /// 처음 읽기에서 함께 낸 정의 목록(정의 표, 같은 파일 안 부름 표) — 한 번만 건넨다. 함께 내지 않는 읽개는 None(부르는 쪽이 `defs` 를 따로 돌린다).
    fn defs(&mut self) -> Option<(String, String)> {
        None
    }
    /// 이 파일들의 정의 목록(정의 표, 같은 파일 안 부름 표, 알림) — 띄워 둔 읽개가 이미 컴파일해 둔 질의로 읽어 한 번 도는 `defs` 와 같은 글을 낸다
    /// (한 번 도는 길은 프로세스를 띄우고 질의를 컴파일하느라 파일 하나에도 TS 약 0.18초, Go 약 0.04초). 못 내면 None — 부르는 쪽이 `defs` 를 한 번 돌린다.
    fn defs_of(&mut self, _files: &[String], _run: &Run) -> Option<(String, String, Vec<String>)> {
        None
    }
    /// 바뀐 파일들 — (M 고침 · A 새 파일 · D 지운 파일, 뿌리 기준 경로). 다시 쓸 때까지 기다린다.
    /// all · files = 지금 파일 목록 · 지도에 넣는 코드 파일(읽을 목록을 스스로 다시 정하는 읽개가 쓴다).
    fn update(&mut self, changes: &[(char, String)], all: &[String], files: &[String], run: &Run) -> Result<(), String>;
    /// TS 읽개만: 지금 설정들이 담는 파일(ts_own 과 같은 답)을 떠 있는 읽개에게 묻는다 — node 를 새로 띄우지 않는다. 못 내면 None(부르는 쪽이 ts_own 을 부른다)
    fn ts_own(&mut self, _all: &[String], _run: &Run) -> Option<TsOwn> {
        None
    }
    /// 문법 읽개만: TS 읽개가 읽는 파일이 달라졌다 — 다음 update 부터 나머지를 읽는다
    fn ts_reads(&mut self, _own: Option<&std::sync::Arc<TsOwn>>) {}
    /// 이 파일들을 곧 고칠 것 같다(`impact` 로 물었다) — 재워 둔 부분이 있으면 고침이 오기 전에 미리 깨운다. 재운 것이 없는 읽개는 아무것도 안 한다.
    /// 깨운 뒤의 결과는 고침이 와서 깨운 것과 같다(깨운 읽개는 디스크의 지금 파일을 처음부터 읽는다).
    fn wake(&mut self, _files: &[String], _run: &Run) -> Result<(), String> {
        Ok(())
    }
}

/// 띄워 둔 TS 읽개(node)가 짓는 동안 쥐는 메모리를 줄이는 손잡이 — 결과는 같다(graph.json 바이트 같음).
/// node 의 젊은 세대(semi-space)를 2MB 로 묶는다(기본은 16MB 까지 자란다). 설정이 여럿인 저장소는 node 가 여럿 떠 있어 설정마다 조금씩 줄어든다.
fn lean(cmd: &mut Command) {
    cmd.arg("--max-semi-space-size=2");
}

/// 띄워 둔 TS 읽개 — 설정마다 `node readers/ts/resident.mjs` 하나. 문법 · 엔진은 같은 파일(syntax.js · engine.mjs)을 쓴다.
/// `CODE_LANES_TS_SLEEP_MS`(밀리초, 기본 500, 0 = 끔)이면: 처음 읽기가 값싸게(그 값 이하) 끝난 설정은 결과를 쥔 채 프로세스(node · tsgo)를 내려 둔다(재움) — 설정이 여럿인 저장소에서 작은 설정마다 쥐던
/// 100MB 안팎을 돌려준다. 그 설정의 답이 기댈 수 있는 파일(설정이 담는 파일 · tsgo 프로그램의 파일)이 바뀌거나 파일이 생기고 없어질 때만 다시 띄워 처음부터 읽는다
/// (바뀌지 않은 읽개가 다시 읽은 결과와 같다 — 그 밖의 파일은 그 설정의 답에 끼지 않는다). 재우는 설정이 있어도 깨어 있는 설정이 늘 하나는 남는다.
pub struct TsResident {
    head: Vec<String>,
    root: PathBuf,
    leaves: Vec<TsLeaf>,
}

/// 설정 하나 — 읽개 프로세스(res)가 있거나, 재웠으면 (asleep) 결과를 쥐고 있다
struct TsLeaf {
    launch: TsLaunch,
    res: Option<Resident>,
    asleep: Option<TsAsleep>,
}

/// 설정 하나의 읽개를 (다시) 띄우는 방법
struct TsLaunch {
    node: PathBuf,
    within: Option<PathBuf>,
    script: PathBuf,
    root: PathBuf,
    name: String,
    /// 읽개가 쓰는 파일: 문법 표 · 엔진 표 · 알림 · 답이 기댈 수 있는 파일 목록(넷째는 재움을 켰을 때만 읽개에 넘긴다)
    files: Vec<PathBuf>,
    reach: bool,
}

impl TsLaunch {
    fn spawn(&self, run: &Run) -> Result<Resident, String> {
        let mut cmd = node_cmd(&self.node, &self.root, self.within.as_deref());
        lean(&mut cmd);
        cmd.arg(&self.script).arg(&self.root).arg(&self.name).args(&self.files[..if self.reach { 4 } else { 3 }]);
        Resident::spawn(cmd, format!("TS({})", self.name), self.files.clone(), run)
    }
}

/// 재운 설정이 쥐는 것 — 쓰임 표 · 엔진 표 · 알림 글과, 답이 기댈 수 있는 파일들(뿌리 기준)
struct TsAsleep {
    tables: [String; 3],
    reach: std::collections::HashSet<String>,
}

impl TsAsleep {
    /// 이 바뀜이 그 설정의 답을 바꿀 수 있나 — 모르면(파일을 못 찾는다 · 링크를 못 푼다) 바꿀 수 있다고 본다
    fn touched_by(&self, root: &Path, changes: &[(char, String)]) -> bool {
        let canon_root = std::fs::canonicalize(root).ok();
        changes.iter().any(|(kind, f)| {
            if *kind != 'M' || self.reach.contains(f) {
                return true; // 생기고 없어지는 파일은 설정이 담는 파일 목록 · 모듈 풀이를 바꾼다
            }
            match (std::fs::canonicalize(root.join(f)), canon_root.as_deref()) {
                (Ok(real), Some(top)) => real.strip_prefix(top).map_or(true, |rel| self.reach.contains(rel.to_string_lossy().as_ref())),
                _ => true,
            }
        })
    }
}

/// 재우는 처음 읽기의 상한(밀리초) — 이 안에 끝난 설정만 재운다(깨우는 값이 처음 읽기에 노드 띄우는 값을 더한 만큼이라 이 상한이 작아야 깨움이 싸다).
/// 기본은 500: 재운 설정의 파일을 처음 고치면 그 설정의 읽개를 다시 띄워야 해서 그 첫 반영이 0.3 → 1.0초로 느려지지만(graphql-js 의 작은 설정, 잰 값),
/// 고치기 전에 `impact` 로 그 파일을 물으면 재운 부분을 미리 깨워(`Live::wake`) 그 값이 사라진다(0.32초, 물음 10초 뒤 고침). 그 대신 설정이 여럿인 저장소의
/// 쓰는 중 · 놀 때 메모리가 약 280MB(graphql-js 784 → 501 · 716 → 453MB) 줄어든다. 끄는 길: `CODE_LANES_TS_SLEEP_MS=0`.
fn ts_sleep_ms() -> u64 {
    static T: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var("CODE_LANES_TS_SLEEP_MS").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(TS_SLEEP_MS))
}
const TS_SLEEP_MS: u64 = 500;

impl TsLeaf {
    /// 프로세스를 내리고 결과를 쥔다. 읽개가 답이 기댈 파일 목록을 안 냈으면(옛 읽개) 재우지 않는다.
    fn sleep(&mut self) -> bool {
        let Some(res) = self.res.as_ref() else { return false };
        let reach: std::collections::HashSet<String> = res.read(3).lines().filter(|l| !l.is_empty()).map(String::from).collect();
        if reach.is_empty() {
            return false;
        }
        self.asleep = Some(TsAsleep { tables: [res.read(0), res.read(1), res.read(2)], reach });
        self.res = None; // 내린다(Drop 이 프로세스 묶음을 죽이고 파일을 지운다)
        true
    }

    fn table(&self, i: usize) -> String {
        match (&self.asleep, &self.res) {
            (Some(a), _) => a.tables[i].clone(),
            (None, Some(r)) => r.read(i),
            (None, None) => String::new(),
        }
    }
}

impl TsResident {
    /// 띄우고 처음 결과까지 기다린다. own = 돌릴 설정들(ts_own). 읽개 · 설정이 없으면 None — 그때는 ts_sites 가 알림까지 낸다.
    pub fn start(root: &Path, own: &TsOwn, node: &Path, readers: &Path, within: Option<&Path>, run: &Run) -> Result<Option<TsResident>, String> {
        Self::start_with(root, own, node, readers, within, ts_sleep_ms(), run)
    }

    /// `start` 와 같되 재우는 상한(밀리초, 0 = 재우지 않음)을 직접 정한다
    fn start_with(root: &Path, own: &TsOwn, node: &Path, readers: &Path, within: Option<&Path>, sleep_ms: u64, run: &Run) -> Result<Option<TsResident>, String> {
        let dir = readers.join("ts");
        if !dir.join("resident.mjs").is_file() || !dir.join("node_modules").join("ts6").is_dir() || !dir.join("node_modules").join("tsgo").is_dir() {
            return Ok(None);
        }
        if own.leaves.is_empty() {
            return Ok(None);
        }
        let mut leaves = Vec::new();
        for (i, name) in own.leaves.iter().cloned().enumerate() {
            let base = crate::maps::scratch(&format!("tsres-{i}"));
            let files = vec![base.with_extension("syn.tsv"), base.with_extension("eng.tsv"), base.with_extension("notes.txt"), base.with_extension("reach.txt")];
            let launch = TsLaunch { node: node.to_path_buf(), within: within.map(Path::to_path_buf), script: dir.join("resident.mjs"), root: root.to_path_buf(), name, files, reach: sleep_ms > 0 };
            let res = launch.spawn(run)?;
            leaves.push(TsLeaf { launch, res: Some(res), asleep: None });
        }
        // 설정마다 따로 돌고, 끝나는 대로 (값싸게 끝났고 다른 설정이 남아 있으면) 재운다 — 큰 설정이 읽는 동안 작은 설정이 쥐고 있지 않게
        let phases = std::sync::Mutex::new(vec![true; leaves.len()]); // 깨어 있나(뜨는 중 포함)
        let n = leaves.len();
        let results: Vec<Result<(), String>> = std::thread::scope(|s| {
            let hs: Vec<_> = leaves
                .iter_mut()
                .enumerate()
                .map(|(i, leaf)| {
                    let phases = &phases;
                    s.spawn(move || -> Result<(), String> {
                        let line = leaf.res.as_mut().ok_or_else(|| "TS: reader process missing".to_string())?.ready(run)?;
                        let secs: f64 = line.trim_start_matches("ready ").split_whitespace().next().and_then(|t| t.parse().ok()).unwrap_or(f64::MAX);
                        if n > 1 && sleep_ms > 0 && secs * 1000.0 <= sleep_ms as f64 {
                            let mut awake = phases.lock().unwrap_or_else(|e| e.into_inner());
                            if awake.iter().enumerate().any(|(j, a)| j != i && *a) && leaf.sleep() {
                                awake[i] = false;
                            }
                        }
                        Ok(())
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("TS: reader thread stopped".to_string()))).collect()
        });
        for r in results {
            r?;
        }
        Ok(Some(TsResident { head: own.notes.clone(), root: root.to_path_buf(), leaves }))
    }
}

impl Live for TsResident {
    fn tables(&self) -> (Vec<String>, Vec<String>) {
        let (mut tables, mut notes) = (Vec::new(), self.head.clone());
        for leaf in &self.leaves {
            notes.extend(leaf.table(2).lines().filter(|l| !l.is_empty()).map(String::from));
            tables.push(leaf.table(0));
            tables.push(leaf.table(1));
        }
        (tables, notes)
    }

    fn ts_own(&mut self, all: &[String], run: &Run) -> Option<TsOwn> {
        let configs = ts_configs(all);
        if configs.iter().any(|c| c.contains(['\t', '\n', '\r'])) {
            return None;
        }
        // 깨어 있는 읽개 아무나 — 물음은 읽어 둔 것과 상관없다. 틀리면 그 읽개는 다음 update 에서 새로 뜬다
        let res = self.leaves.iter_mut().find_map(|l| l.res.as_mut().filter(|_| l.asleep.is_none()))?;
        let out = crate::maps::scratch("ts-own");
        let asked = res.request(&format!("own\t{}\t{}", out.display(), configs.join("\t")), run);
        let text = std::fs::read_to_string(&out);
        let _ = std::fs::remove_file(&out);
        asked.ok()?;
        let mut own = TsOwn::default();
        own.add(&text.ok()?).then(|| own.sorted())
    }

    fn wake(&mut self, files: &[String], run: &Run) -> Result<(), String> {
        // 재운 설정 가운데 이 파일들이 닿는 것만 — 고침이 닿을 때 깨우는 것(update)과 같은 판정이고, 띄우는 값을 설정마다 나란히 치른다
        let changes: Vec<(char, String)> = files.iter().map(|f| ('M', f.clone())).collect();
        let mut woke = Vec::new();
        for (i, leaf) in self.leaves.iter_mut().enumerate() {
            if leaf.asleep.as_ref().is_some_and(|a| a.touched_by(&self.root, &changes)) {
                leaf.res = Some(leaf.launch.spawn(run)?);
                woke.push(i);
            }
        }
        for i in woke {
            let leaf = &mut self.leaves[i];
            leaf.res.as_mut().ok_or_else(|| "TS: reader process missing".to_string())?.ready(run)?;
            leaf.asleep = None;
        }
        Ok(())
    }

    fn update(&mut self, changes: &[(char, String)], _all: &[String], _files: &[String], run: &Run) -> Result<(), String> {
        // 재운 설정은 이 바뀜이 닿을 때만 깨운다 — 깨운 읽개는 디스크의 지금 파일을 처음부터 읽으므로 바뀜을 따로 알릴 것이 없다
        let mut woke = Vec::new();
        for (i, leaf) in self.leaves.iter_mut().enumerate() {
            if leaf.asleep.as_ref().is_some_and(|a| a.touched_by(&self.root, changes)) {
                leaf.res = Some(leaf.launch.spawn(run)?);
                woke.push(i);
            }
        }
        let mut told = Vec::new();
        for (i, leaf) in self.leaves.iter_mut().enumerate() {
            if let (None, Some(r)) = (&leaf.asleep, leaf.res.as_mut()) {
                r.tell(changes, run)?;
                told.push(i);
            }
        }
        for &i in &woke {
            let leaf = &mut self.leaves[i];
            leaf.res.as_mut().ok_or_else(|| "TS: reader process missing".to_string())?.ready(run)?;
            leaf.asleep = None;
        }
        for i in told {
            if let Some(r) = self.leaves[i].res.as_mut() {
                r.done(run)?;
            }
        }
        Ok(())
    }
}

/// 띄워 둔 Go 읽개 — go.mod 폴더마다 `code-lanes-golite -serve` 하나. 파싱 · 바뀌지 않은 꾸러미의 타입 풀이를 쥐고 있다가 바뀐 .go 파일만 알면 다시 풀어
/// 한 번 돌릴 때(go_sites)와 같은 표를 쓴다. 결과(쓰임 표 · 인터페이스 부름 표)는 폴더 기준 경로라 tables 가 폴더를 앞에 붙인다.
pub struct GoResident {
    leaves: Vec<GoLeaf>,
}

struct GoLeaf {
    dir: String,
    /// go.mod 의 `go` 줄(알림 판정에 쓴다)
    gomod: Option<String>,
    res: Resident, // 파일: 쓰임 표 · 인터페이스 부름 표 · 시작 알림
}

impl GoResident {
    /// 띄우고 처음 결과까지 기다린다. go.mod 가 없으면 None — 그때는 go_sites 를 쓴다(알림까지 run_lang 이 낸다).
    pub fn start(root: &Path, files: &[String], bin: &Path, cache: &Path, within: Option<&Path>, run: &Run) -> Result<Option<GoResident>, String> {
        let dirs = go_mod_dirs(files);
        if dirs.is_empty() {
            return Ok(None);
        }
        let mut leaves = Vec::new();
        for (i, dir) in dirs.into_iter().enumerate() {
            let cwd = if dir.is_empty() { root.to_path_buf() } else { root.join(&dir) };
            let base = crate::maps::scratch(&format!("gores-{i}"));
            let files = vec![base.with_extension("uses.tsv"), base.with_extension("disp.tsv"), base.with_extension("notes.txt")];
            let mut cmd = tool(bin, root);
            cmd.current_dir(&cwd).arg("-serve").arg("-ext=stdsrc").arg("-cache").arg(cache);
            cmd.arg("-out").arg(&files[0]).arg("-dispatch").arg(&files[1]).arg("-notes").arg(&files[2]);
            if let Some(top) = within {
                let mut flag = std::ffi::OsString::from("-within=");
                flag.push(top);
                cmd.arg(flag).arg("-local");
            }
            let name = format!("Go({})", if dir.is_empty() { i18n::tr("맨 위") } else { dir.clone() });
            let gomod = std::fs::read_to_string(cwd.join("go.mod")).ok().and_then(|t| gomod_go(&t));
            leaves.push(GoLeaf { dir, gomod, res: Resident::spawn(cmd, name, files, run)? });
        }
        for leaf in &mut leaves {
            leaf.res.ready(run)?; // 모듈마다 따로 돌고 여기서 차례로 기다린다
        }
        Ok(Some(GoResident { leaves }))
    }
}

impl Live for GoResident {
    fn tables(&self) -> (Vec<String>, Vec<String>) {
        let (mut tables, mut notes) = (Vec::new(), Vec::new());
        for leaf in &self.leaves {
            notes.extend(go_warnings(&leaf.dir, &leaf.res.read(2), leaf.gomod.as_deref()));
            tables.push(prefix_rows(&leaf.res.read(0), &leaf.dir));
            tables.push(prefix_rows(&leaf.res.read(1), &leaf.dir));
        }
        (tables, notes)
    }

    fn update(&mut self, changes: &[(char, String)], _all: &[String], _files: &[String], run: &Run) -> Result<(), String> {
        // 모듈마다 제 폴더 안의 .go 파일(읽개가 읽지 않는 _test.go · 설정 파일은 뺀다 — go.mod 가 바뀌면 build.rs 가 새로 띄운다)만 알린다.
        // 파일은 그것을 품은 가장 깊은 go.mod 폴더의 읽개 하나만 맡는다(맨 위 읽개는 안쪽 모듈의 파일을 읽지 않는다)
        let mut mine: Vec<Vec<(char, String)>> = vec![Vec::new(); self.leaves.len()];
        for (k, f) in changes.iter().filter(|(_, f)| f.ends_with(".go") && !f.ends_with("_test.go")) {
            let owner = self.leaves.iter().enumerate().filter(|(_, l)| l.dir.is_empty() || f.strip_prefix(l.dir.as_str()).is_some_and(|r| r.starts_with('/'))).max_by_key(|(_, l)| l.dir.len());
            if let Some((i, l)) = owner {
                mine[i].push((*k, if l.dir.is_empty() { f.clone() } else { f[l.dir.len() + 1..].to_string() }));
            }
        }
        let mut told = Vec::new();
        crate::build::lap("go:update");
        for (i, leaf) in self.leaves.iter_mut().enumerate() {
            if !mine[i].is_empty() {
                leaf.res.tell(&mine[i], run)?;
                told.push(i);
            }
        }
        crate::build::lap("go:told");
        for i in told {
            self.leaves[i].res.done(run)?;
        }
        crate::build::lap("go:done");
        Ok(())
    }
}

/// 띄워 둔 Python 읽개 — `python3 -I readers/py/pyresident.py` 하나(파싱 결과 · ty 서버를 살려 둔다). 결과는 py_sites 와 같다.
/// 바뀐 파일은 지도에 넣는 .py 만 알린다(A 는 읽개의 파일 목록에 더해진다).
pub struct PyResident(Resident); // 파일: 쓰임 표 · 알림 · 파일 목록

impl PyResident {
    /// 띄우고 처음 결과까지 기다린다. readers/py/pyresident.py 가 없으면 None.
    pub fn start(root: &Path, files: &[String], python: &Path, readers: &Path, ty: Option<&Path>, within: Option<&Path>, run: &Run) -> Result<Option<PyResident>, String> {
        let script = readers.join("py").join("pyresident.py");
        if !script.is_file() {
            return Ok(None);
        }
        let base = crate::maps::scratch("pyres");
        // 넷째는 읽개가 import 뿌리의 링크 폴더를 만드는 자리(<출력>.roots) — 죽여서 내리면 읽개가 못 치우니 여기서 치운다
        let files_p = vec![base.with_extension("tsv"), base.with_extension("notes.txt"), base.with_extension("files"), base.with_extension("tsv.roots")];
        let py: Vec<&str> = files.iter().filter(|f| f.ends_with(".py")).map(String::as_str).collect();
        std::fs::write(&files_p[2], py.join("\n")).map_err(|e| kof("Python: 파일 목록을 못 씀 — {}", &[&e]))?;
        let mut cmd = bounded(python, root, within);
        // -S: site 를 읽지 않는다 — venv 의 .pth · sitecustomize 가 시작하며 돌지 않게(읽개는 표준 라이브러리만 쓴다)
        cmd.args(["-I", "-S"]).arg(&script).arg(root).arg(&files_p[0]).arg(&files_p[1]).arg("--files").arg(&files_p[2]);
        if let Some(t) = ty {
            cmd.arg("--ty").arg(t);
        }
        let mut r = Resident::spawn(cmd, "Python".into(), files_p, run)?;
        r.ready(run)?;
        Ok(Some(PyResident(r)))
    }
}

impl Live for PyResident {
    fn tables(&self) -> (Vec<String>, Vec<String>) {
        (vec![self.0.read(0)], self.0.read(1).lines().filter(|l| !l.is_empty()).map(String::from).collect())
    }

    fn update(&mut self, changes: &[(char, String)], _all: &[String], _files: &[String], run: &Run) -> Result<(), String> {
        self.0.tell(changes, run)?;
        self.0.done(run)
    }
}

/// ty 찾기: 인자 → CODE_LANES_TY → readers/py/.venv/bin/ty(받는 법대로 깐 곳) → code-lanesd 옆 → PATH
/// readers/py/.venv 의 것은 code-lanes 의 것이라 ok 를 묻지 않는다.
pub fn find_ty(given: Option<&Path>, readers: &Path, ok: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    if given.is_none() && std::env::var_os("CODE_LANES_TY").is_none_or(|v| v.is_empty()) {
        let venv = readers.join("py").join(".venv").join("bin").join("ty");
        if venv.is_file() {
            return Some(venv);
        }
    }
    find_tool_where(given, "CODE_LANES_TY", "ty", ok).ok()
}

/// Python 쓰임 표 · 알림. pysites.py 가 문법 읽기 + (ty 가 있으면) 못 푼 부름만 ty 에 묻기 + import 줄을 한 번에 낸다.
pub fn py_sites(root: &Path, files: &[String], python: &Path, readers: &Path, ty: Option<&Path>, within: Option<&Path>, run: &Run) -> (Vec<String>, Vec<String>) {
    let script = readers.join("py").join("pysites.py");
    let tmp = crate::maps::scratch("py");
    let (list, out) = (tmp.with_extension("files"), tmp.with_extension("tsv"));
    let py: Vec<&str> = files.iter().filter(|f| f.ends_with(".py")).map(String::as_str).collect();
    let mut notes = Vec::new();
    if let Err(e) = std::fs::write(&list, py.join("\n")) {
        notes.push(kof("Python: 파일 목록을 못 씀 — {}", &[&e]));
        return (Vec::new(), notes);
    }
    let mut cmd = bounded(python, root, within);
    cmd.args(["-I", "-S"]).arg(&script).arg(root).arg(&out).arg("--files").arg(&list);
    if let Some(t) = ty {
        cmd.arg("--ty").arg(t);
    }
    let mut tables = Vec::new();
    let failed = format!("{}py: Python: the reader failed, so no calls from Python files are in the map. Use search.", crate::build::GAP);
    match output(&mut cmd, run) {
        Err(e) => {
            notes.push(kof("Python 파일 {}개를 읽을 {} 를 못 돌려 Python 선을 비웠다 — {}", &[&py.len(), &python.display(), &e]));
            notes.push(failed);
        }
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            if o.status.success() {
                tables.push(std::fs::read_to_string(&out).unwrap_or_default());
                notes.extend(err.lines().filter_map(|l| l.strip_prefix("알림: ")).map(String::from)); // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
                err.lines().filter(|l| !l.starts_with("알림: ")).for_each(|l| eprintln!("{}", script_line(l))); // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
            } else {
                notes.push(kof("Python 읽개가 실패해 Python 선을 비웠다 — {}", &[&err.trim().lines().last().unwrap_or("")]));
                notes.push(failed);
            }
        }
    }
    for p in [&list, &out] {
        let _ = std::fs::remove_file(p);
    }
    let _ = std::fs::remove_dir_all(tmp.with_extension("tsv.roots"));
    (tables, notes)
}

/// 전용 PHP 읽개 없이 문법 읽개만 읽었을 때 빠지는 것(구멍 줄의 뒤쪽)
pub const PHP_LOSS: &str = "so calls through values of unknown type, files loaded through computed paths and functions defined in several files can be missing. Use search.";

/// PHP 파일인가(.php 대소문자 가리지 않음).
pub fn is_php(f: &str) -> bool {
    f.get(f.len().saturating_sub(4)..).is_some_and(|e| e.eq_ignore_ascii_case(".php"))
}

/// PHP 쓰임 표 · 알림 — readers/php/phpsites.php 를 php 로 돌린다(읽는 저장소의 코드는 실행하지 않고 읽기만).
pub fn php_sites(root: &Path, files: &[String], php: &Path, readers: &Path, within: Option<&Path>, run: &Run) -> (Vec<String>, Vec<String>) {
    let dir = readers.join("php");
    let list: Vec<&str> = files.iter().filter(|f| is_php(f)).map(String::as_str).collect();
    if !dir.join("vendor").join("autoload.php").is_file() {
        return (Vec::new(), vec![kof("PHP 파일 {}개를 읽을 nikic/php-parser 가 없어 PHP 선을 비웠다 — 받는 법: `cd {} && composer install`", &[&list.len(), &dir.display()])]);
    }
    let tmp = crate::maps::scratch("php");
    let (list_path, out) = (tmp.with_extension("files"), tmp.with_extension("tsv"));
    let mut notes = Vec::new();
    if let Err(e) = std::fs::write(&list_path, list.join("\n")) {
        notes.push(kof("PHP: 파일 목록을 못 씀 — {}", &[&e]));
        return (Vec::new(), notes);
    }
    let mut tables = Vec::new();
    let ran = output(bounded(php, root, within).args(["-d", "short_open_tag=1", "-d", "memory_limit=3G"]).arg(dir.join("phpsites.php")).arg(root).arg(&out).arg("--files").arg(&list_path), run);
    match ran {
        Err(e) => notes.push(kof("PHP 파일 {}개를 읽을 {} 를 못 돌려 PHP 선을 비웠다 — {}", &[&list.len(), &php.display(), &e])),
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            notes.extend(err.lines().filter_map(|l| l.strip_prefix("알림: ")).map(String::from)); // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
            if o.status.success() {
                tables.push(std::fs::read_to_string(&out).unwrap_or_default());
                err.lines().filter(|l| !l.starts_with("알림: ")).for_each(|l| eprintln!("{}", script_line(l))); // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
            } else if !err.lines().any(|l| l.starts_with("알림: ")) { // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
                notes.push(kof("PHP 읽개가 실패해 PHP 선을 비웠다 — {}", &[&err.trim().lines().last().unwrap_or("")]));
                notes.push(format!("{}php: PHP: the include reader failed (it needs PHP 8.1 or newer), {PHP_LOSS}", crate::build::GAP));
            }
        }
    }
    for p in [&list_path, &out] {
        let _ = std::fs::remove_file(p);
    }
    (tables, notes)
}

/// 문법만 읽는 읽개(code-lanes-tsread, tree-sitter) 쓰임 표 · 알림. 정확한 읽개가 없는 언어의 파일만 넘긴다.
/// 줄마다 등급(EXTRACTED · INFERRED · AMBIGUOUS)과 이은 방식이 붙어 나오고, 지도에는 EXTRACTED 만 그린다(refgraph::sites).
/// 문법 읽개(code-lanes-tsread)를 돌린다. files = 읽을 파일 전부(이름을 찾는 데 쓰는 곁 파일 포함), emit = 그 가운데 줄을 낼 파일,
/// paths = 읽지 않지만 있는 파일(경로를 그대로 적은 가져오기의 대상만 된다. `/` 로 시작하면 읽지 않는 파일 — build::tree_paths).
pub fn tree_sites(root: &Path, files: &[&str], emit: &[&str], paths: &[String], bin: &Path, run: &Run) -> (Vec<String>, Vec<String>) {
    let tmp = crate::maps::scratch("tree");
    let (list_path, emit_path, out) = (tmp.with_extension("files"), tmp.with_extension("emit"), tmp.with_extension("tsv"));
    let (paths_path, journal) = (tmp.with_extension("paths"), tmp.with_extension("journal"));
    let mut notes = Vec::new();
    let mut tables = Vec::new();
    // 읽다 죽은 적 있는 파일은 읽을 목록에서 빼고 있다는 것만 알린다 — 돌 때마다 목록을 새로 쓴다(rescue.rs)
    let make = || -> Result<Command, String> {
        let (read, emitted, known) = crate::rescue::without_skipped(root, files, emit, paths);
        std::fs::write(&list_path, read.join("\n")).and_then(|_| std::fs::write(&emit_path, emitted.join("\n"))).and_then(|_| std::fs::write(&paths_path, known.join("\n"))).map_err(|e| kof("문법 읽개: 파일 목록을 못 씀 — {}", &[&e]))?;
        let mut cmd = tool(bin, root);
        run.give_facts(&mut cmd);
        cmd.arg("sites").arg(root).arg("--files").arg(&list_path).arg("--emit").arg(&emit_path).arg("--paths").arg(&paths_path).arg("--out").arg(&out);
        Ok(cmd)
    };
    match crate::rescue::run_rescued(root, run, &journal, make) {
        Err(e) => {
            notes.push(kof("파일 {}개를 읽을 {} 를 못 돌려 그 선을 비웠다 — {}", &[&emit.len(), &bin.display(), &e]));
            notes.push(format!("{}*: the grammar reader failed (not started), so calls are missing from the map. Use search.", crate::build::GAP));
        }
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            if o.status.success() {
                tables.push(std::fs::read_to_string(&out).unwrap_or_default());
                err.lines().for_each(|l| eprintln!("{}: {}", tr("문법 읽개"), tsread_line(l)));
                notes.extend(timed_out_notes(&err));
                notes.extend(crate::rescue::notes(root));
            } else {
                notes.push(kof("문법 읽개가 실패해 그 선을 비웠다 — {}", &[&err.trim().lines().last().unwrap_or("")]));
                notes.push(format!("{}*: the grammar reader failed ({}), so calls are missing from the map. Use search.", crate::build::GAP, last_line(&o.stderr)));
            }
        }
    }
    for p in [&list_path, &emit_path, &paths_path, &out] {
        let _ = std::fs::remove_file(p);
    }
    (tables, notes)
}

/// 읽개가 시간 윗선(CODE_LANES_TSREAD_PARSE_MS · FILE_MS)을 넘겨 건너뛴 파일의 알림 줄(`알림: 시간 넘음 N개: …`)을 지도 알림으로 — 한국어 · 영어 구멍 줄.
/// 건너뛴 파일은 지도에 파일 원으로만 남는다(너무 큰 파일과 같은 길). 줄이 없으면 비어 있다.
fn timed_out_notes(stderr: &str) -> Vec<String> {
    let Some(rest) = stderr.lines().find_map(|l| l.strip_prefix("알림: 시간 넘음 ")) else { return Vec::new() }; // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
    let (count, names) = rest.split_once("개: ").map_or((1, rest), |(n, names)| (n.trim().parse::<usize>().unwrap_or(1), names)); // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
    vec![
        kof("문법 읽개가 파일 하나를 읽는 시간 윗선(파싱 기본 10초 · 파일 기본 30초, CODE_LANES_TSREAD_PARSE_MS · FILE_MS)을 넘겨 건너뛴 파일 {}개: {}", &[&count, &names]),
        format!("{}*: the grammar reader skipped {count} file(s) that took too long to read, so their calls and definitions are missing. Use search.", crate::build::GAP),
    ]
}

/// 띄워 둔 문법 읽개 — `code-lanes-tsread serve`. 파일마다 뽑은 것을 도장과 함께 들고 있다가 바뀐 · 새 · 알린 파일만 다시 뽑고
/// 이름 잇기는 전체로 다시 한다. 결과는 같은 목록으로 tree_sites 를 돌린 것과 바이트까지 같다.
/// 읽을 목록 · 줄 낼 목록은 파일로 주고, 바뀔 때마다 새로 써 둔 뒤 알린다(새 파일 · 지운 파일 · 곁 파일 규칙은 부르는 쪽이 정한다).
/// 읽개가 `--delta` 를 알면(ready 줄에 delta 표시) 처음 한 번만 표를 통째로 읽고, 그 뒤로는 바퀴마다 달라진 파일의 줄만 받아 고친다.
pub struct TreeResident {
    /// 파일: 쓰임 표 · 읽을 목록 · 줄 낼 목록 · <표>.tmp · 있는 파일 목록 · delta · <delta>.tmp · 일지
    r: Resident,
    /// 읽개가 delta 를 쓰면 지금의 표. 아니면(옛 읽개) None — 바퀴마다 표 파일을 통째로 읽는다
    rows: Option<TreeRows>,
    /// 저장소 뿌리 — 읽다 죽은 파일을 이 뿌리 몫으로 적어 둔다(rescue.rs)
    root: PathBuf,
    /// 처음 읽기에서 함께 낸 정의 목록 두 표 — 아직 건네지 않은 것(take_defs)
    defs: Option<(String, String)>,
    /// 읽개가 정의 목록 요청("defs\t경로…")을 받는다(ready 줄의 defs 표시) — 한 번 틀리면 꺼서 한 번 도는 길로 간다
    live_defs: bool,
}

/// 띄워 둔 읽개가 끝나 버린 까닭 — 일지에 남은 파일들(후보)과 함께
struct Died {
    msg: String,
    suspects: Vec<String>,
}

impl Died {
    fn plain(msg: String) -> Died {
        Died { msg, suspects: Vec::new() }
    }
}

impl TreeResident {
    /// 띄우고 처음 결과까지 기다린다. read = 읽을 파일 전부(곁 파일 포함), emit = 그 가운데 줄을 낼 파일, paths = 읽지 않지만 있는 파일.
    /// 시작하다 죽으면(문법이 읽다 죽는 파일) 일지의 범인을 빼고 다시 띄운다 — 처음 뒤 최대 3번(rescue::Ladder).
    #[cfg(test)] // 서버는 start_with_defs 만 부른다 — 정의 목록 없이 띄우는 시험용
    pub fn start(root: &Path, read: &[&str], emit: &[&str], paths: &[String], bin: &Path, run: &Run) -> Result<TreeResident, String> {
        Self::start_with_defs(root, read, emit, paths, None, bin, run)
    }

    /// start 와 같되 defs(정의 목록을 낼 파일들 — 읽는 파일 · 곁 파일 · 읽개 몫이 아닌 코드 파일까지)를 주면 같은 프로세스가 처음 읽기에서
    /// 정의 목록(`defs --ends --local` 과 같은 두 표)도 낸다 — 읽개가 알면(ready 줄에 defs 표시) take_defs 로 받는다. 모르는 옛 읽개는 못 받는다.
    #[allow(clippy::too_many_arguments)] // start 의 인자에 정의 목록 파일들을 더한 것
    pub fn start_with_defs(root: &Path, read: &[&str], emit: &[&str], paths: &[String], defs: Option<&[String]>, bin: &Path, run: &Run) -> Result<TreeResident, String> {
        let mut ladder = crate::rescue::Ladder::new();
        loop {
            match Self::start_once(root, read, emit, paths, defs, bin, run, ladder.single()) {
                Ok(r) => return Ok(r),
                Err(died) if !run.over() && ladder.again(root, &died.suspects) => eprintln!("{}", trf("{} — 읽다 끝나지 못한 파일을 빼고 다시 띄운다: {}", &[&i18n::show(&died.msg), &died.suspects.join(", ")])),
                Err(died) => return Err(died.msg),
            }
        }
    }

    /// 한 번 띄운다. single 이면 한 스레드로(범인을 가리는 중)
    #[allow(clippy::too_many_arguments)] // start_with_defs 의 인자에 이번 시도(single)를 더한 것
    fn start_once(root: &Path, read: &[&str], emit: &[&str], paths: &[String], defs: Option<&[String]>, bin: &Path, run: &Run, single: bool) -> Result<TreeResident, Died> {
        let base = crate::maps::scratch("treeres");
        // 넷째는 읽개가 표를 바꿔 달기 전에 쓰는 자리(<표>.tmp), 일곱째도 같다(<delta>.tmp), 여덟째는 읽는 중인 파일을 적는 일지,
        // 아홉 · 열 · 열한째는 정의 목록(목록 · 정의 표 · 같은 파일 안 부름 표) — 내릴 때 함께 지운다. 정의 표 둘은 읽개가 .tmp 로 쓰고 이름을 바꾼다
        let mut files = vec![base.with_extension("tsv"), base.with_extension("files"), base.with_extension("emit"), base.with_extension("tsv.tmp"), base.with_extension("paths"), base.with_extension("delta"), base.with_extension("delta.tmp"), base.with_extension("journal")];
        // 정의 목록 자리는 처음에 정의 목록을 부탁하지 않아도 늘 둔다 — 빈 목록으로 띄워 두면 뒤에 파일 몇 개의 정의 목록만 물을 수 있다(defs_of)
        files.extend([base.with_extension("defs.files"), base.with_extension("defs.tsv"), base.with_extension("defs.local"), base.with_extension("defs.tsv.tmp"), base.with_extension("defs.local.tmp")]);
        let (read, emit, paths) = crate::rescue::without_skipped(root, read, emit, paths);
        let mut cmd = tool(bin, root);
        run.give_facts(&mut cmd);
        // --delta 는 맨 뒤에 둔다(모르는 인자를 흘리는 옛 읽개 · 인자 자리를 세는 흉내 읽개가 앞의 자리를 그대로 본다)
        cmd.arg("serve").arg(root).arg("--files").arg(&files[1]).arg("--emit").arg(&files[2]).arg("--paths").arg(&files[4]).arg("--out").arg(&files[0]).arg("--delta").arg(&files[5]);
        cmd.arg("--defs").arg(&files[8]).arg("--defs-out").arg(&files[9]).arg("--defs-local").arg(&files[10]);
        cmd.env("CODE_LANES_TSREAD_JOURNAL", &files[7]);
        if single {
            cmd.env("CODE_LANES_TSREAD_THREADS", "1");
        }
        // 정의 목록도 읽다 죽은 파일은 뺀다(rescue.rs) — 시도마다 목록을 새로 쓴다
        let defs_list: Vec<String> = defs.map_or_else(Vec::new, |d| {
            let all: Vec<&str> = d.iter().map(String::as_str).collect();
            crate::rescue::without_skipped(root, &all, &[], &[]).0.into_iter().map(String::from).collect()
        });
        let spawned = Self::lists(&files, &read, &emit, &paths)
            .and_then(|_| std::fs::write(&files[8], defs_list.join("\n")).map_err(|e| kof("문법 읽개: 파일 목록을 못 씀 — {}", &[&e])))
            .and_then(|_| Resident::spawn(cmd, tree_name(), files.clone(), run));
        let mut r = spawned
            .inspect_err(|_| {
                for p in &files {
                    let _ = std::fs::remove_file(p);
                }
            })
            .map_err(Died::plain)?;
        let ready = match r.ready(run) {
            Ok(t) => t,
            Err(e) => return Err(Self::died(&mut r, root, run, e)), // 내리며 프로세스 · 파일을 지운다
        };
        let rows = if ready.split_whitespace().nth(2) == Some("delta") {
            let full = std::fs::read_to_string(&r.files[0]).map_err(|e| Died::plain(trf("문법 읽개: 처음 표를 못 읽음 — {}", &[&e])))?;
            Some(TreeRows::from_text(full))
        } else {
            None
        };
        // 읽개가 정의 목록을 함께 냈다고(ready 줄의 defs) 하면 두 표를 가져온다 — 못 읽으면 안 낸 것으로 보고 부르는 쪽이 `defs` 를 따로 돌린다
        let live_defs = ready.split_whitespace().any(|w| w == "defs");
        let defs = if defs.is_some() && live_defs {
            match (std::fs::read_to_string(&r.files[9]), std::fs::read_to_string(&r.files[10])) {
                (Ok(table), Ok(local)) => Some((table, local)),
                _ => None,
            }
        } else {
            None
        };
        Ok(TreeResident { r, rows, root: root.to_path_buf(), defs, live_defs })
    }

    /// 이 파일들의 정의 목록만 띄워 둔 읽개에게 묻는다 — `tree_defs` 가 한 번 도는 것(`defs --ends --local`)과 같은 두 표.
    /// 읽개가 모르거나(옛 읽개 · 이름에 탭이 든 파일) 틀리면 None 이고, 틀린 뒤에는 다시 묻지 않는다. 읽개가 읽다 죽었으면 그 파일을 건너뛸 목록에 올린다
    /// (한 번 도는 길이 그 파일을 뺀 채 다시 돌 수 있게). 읽개가 죽으면 다음 update 가 알려 새로 띄운다.
    pub fn defs_of(&mut self, files: &[String], run: &Run) -> Option<(String, String, Vec<String>)> {
        if !self.live_defs || files.is_empty() || files.iter().any(|f| f.contains(['\t', '\n', '\r'])) {
            return None;
        }
        // 읽다 죽은 적 있는 파일은 정의 목록에서도 뺀다(tree_defs 와 같게)
        let all: Vec<&str> = files.iter().map(String::as_str).collect();
        let (read, _, _) = crate::rescue::without_skipped(&self.root, &all, &[], &[]);
        let asked = self.r.request(&format!("defs\t{}", read.join("\t")), run);
        let got = asked.and_then(|line| {
            if !line.starts_with("done") {
                return Err(format!("{}: {line}", tree_name()));
            }
            match (std::fs::read_to_string(&self.r.files[9]), std::fs::read_to_string(&self.r.files[10])) {
                (Ok(table), Ok(local)) => Ok((table, local)),
                (Err(e), _) | (_, Err(e)) => Err(trf("문법 읽개: 정의 표를 못 읽음 — {}", &[&e])),
            }
        });
        match got {
            Ok((table, local)) => Some((table, local, Vec::new())),
            Err(_) => {
                self.live_defs = false;
                if let Some(status) = self.r.exited() {
                    if !status.success() && !run.over() {
                        crate::rescue::blame_single(&self.root, &crate::rescue::suspects(&self.root, &self.r.files[7]));
                    }
                }
                None
            }
        }
    }

    /// 처음 읽기에서 함께 낸 정의 목록(정의 표, 같은 파일 안 부름 표) — 한 번만 건넨다
    pub fn take_defs(&mut self) -> Option<(String, String)> {
        self.defs.take()
    }

    /// 읽개가 끝나 버렸으면 그 까닭을 보고 — 시한 · 멈춤이 아니고 오류로 끝났으면 일지에 남은 파일들을 후보로 달아 돌려준다
    fn died(r: &mut Resident, root: &Path, run: &Run, msg: String) -> Died {
        let suspects = match r.fate() {
            Some(status) if !status.success() && !run.over() => crate::rescue::suspects(root, &r.files[7]),
            _ => Vec::new(),
        };
        Died { msg, suspects }
    }

    fn lists(files: &[PathBuf], read: &[&str], emit: &[&str], paths: &[String]) -> Result<(), String> {
        std::fs::write(&files[1], read.join("\n")).and_then(|_| std::fs::write(&files[2], emit.join("\n"))).and_then(|_| std::fs::write(&files[4], paths.join("\n"))).map_err(|e| kof("문법 읽개: 파일 목록을 못 씀 — {}", &[&e]))
    }

    /// 목록을 새로 쓰고 바뀐 파일을 알린 뒤 다시 쓸 때까지 기다린다. delta 가 틀리면(차례가 건너뜀 · 줄 수가 안 맞음) Err —
    /// 부르는 쪽이 이 읽개를 내리고 새로 띄운다. 바뀐 파일을 읽다 읽개가 죽었으면 그 파일(일지에 하나만 남았을 때)을 건너뛸 목록에 올려
    /// 새로 띄울 때 빠지게 한다.
    pub fn update(&mut self, read: &[&str], emit: &[&str], paths: &[String], changes: &[(char, String)], run: &Run) -> Result<(), String> {
        let (read, emit, paths) = crate::rescue::without_skipped(&self.root, read, emit, paths);
        Self::lists(&self.r.files, &read, &emit, &paths)?;
        if let Err(e) = self.r.tell(changes, run).and_then(|_| self.r.done(run)) {
            let died = Self::died(&mut self.r, &self.root, run, e);
            crate::rescue::blame_single(&self.root, &died.suspects);
            return Err(died.msg);
        }
        let Some(rows) = &mut self.rows else { return Ok(()) };
        let delta = std::fs::read_to_string(&self.r.files[5]).map_err(|e| trf("문법 읽개: delta 를 못 읽음 — {}", &[&e]))?;
        rows.apply(&delta)
    }

    /// 지금 쓰임 표
    pub fn table(&self) -> String {
        match &self.rows {
            Some(rows) => rows.table(),
            None => self.r.read(0),
        }
    }

    /// 지금 쓰임 표 — delta 를 쓰는 읽개면 읽개가 쥔 덩이를 그대로 나눠 준다(복사하지 않는다)
    pub fn table_shared(&self) -> Table {
        match &self.rows {
            Some(rows) => rows.shared(),
            None => Table::new(self.r.read(0)),
        }
    }

    /// 지도 알림 — 읽다 죽어 건너뛰는 파일(rescue::notes). 읽개의 표준 오류는 지도 알림에 넣지 않는다
    pub fn notes(&self) -> Vec<String> {
        crate::rescue::notes(&self.root)
    }
}

/// delta 를 받는 쪽이 들고 있는 표 — 쓴 파일(줄의 첫 칸)마다 그 파일의 줄들을 경로 글(바이트) 차례로 이은 글 한 덩이(읽개의 표 그대로)와,
/// 경로마다 그 조각의 길이. 조각의 자리는 앞 길이들의 합이다. 글을 조각마다 따로 쥐지 않아 서버가 같은 덩이를 나눠 쥘 수 있다(shared).
/// delta 의 꼴은 readers/tree-sitter/src/serve.rs 맨 위에 있다.
struct TreeRows {
    text: Table,
    lens: std::collections::BTreeMap<String, usize>,
    /// 마지막으로 받은 delta 의 차례 — 처음 읽기가 0, 다음 delta 는 하나 더 큰 수여야 한다
    seq: u64,
}

impl TreeRows {
    /// 시험에서 쓰는 꼴 — from_text 와 같다
    #[cfg(test)]
    fn load(full: &str) -> TreeRows {
        Self::from_text(full.to_string())
    }

    /// 읽개가 처음 쓴 표 통째를 첫 칸으로 나눈다. 한 파일의 줄은 이어져 있어 묶음째 옮긴다.
    /// 읽개의 표는 파일마다 이어진 채 경로 차례라서 보통은 받은 글이 그대로 표다. 아니면(같은 경로가 떨어져 있거나 차례가 다름) 경로 차례로 다시 잇는다.
    fn from_text(full: String) -> TreeRows {
        let mut lens = std::collections::BTreeMap::<String, usize>::new();
        let (mut at, mut start, mut run) = (0, 0, None::<&str>);
        let mut sorted = true;
        let mut close = |p: &str, len: usize, lens: &mut std::collections::BTreeMap<String, usize>| {
            // 앞 경로보다 작거나 같은 경로가 또 나오면(떨어진 조각 · 차례가 다름) 받은 글이 표가 아니다
            if lens.last_key_value().is_some_and(|(last, _)| last.as_str() >= p) {
                sorted = false;
            }
            *lens.entry(p.to_string()).or_default() += len;
        };
        for line in full.split_inclusive('\n') {
            let path = line.split('\t').next().unwrap_or(line);
            if run != Some(path) {
                if let Some(p) = run {
                    close(p, at - start, &mut lens);
                }
                (run, start) = (Some(path), at);
            }
            at += line.len();
        }
        if let Some(p) = run {
            close(p, at - start, &mut lens);
        }
        if sorted {
            return TreeRows { text: Table::new(full), lens, seq: 0 };
        }
        let mut by_path = std::collections::BTreeMap::<&str, String>::new();
        let (mut start, mut run) = (0, None::<&str>);
        let mut at = 0;
        for line in full.split_inclusive('\n') {
            let path = line.split('\t').next().unwrap_or(line);
            if run != Some(path) {
                if let Some(p) = run {
                    by_path.entry(p).or_default().push_str(&full[start..at]);
                }
                (run, start) = (Some(path), at);
            }
            at += line.len();
        }
        if let Some(p) = run {
            by_path.entry(p).or_default().push_str(&full[start..at]);
        }
        let text: String = by_path.values().map(String::as_str).collect();
        TreeRows { text: Table::new(text), lens, seq: 0 }
    }

    /// delta 파일 하나를 받아들인다. 차례 · 조각 수 · 줄 수가 하나라도 안 맞으면 Err 이고 아무것도 바꾸지 않는다.
    fn apply(&mut self, delta: &str) -> Result<(), String> {
        let bad = |why: &str| trf("문법 읽개: delta 가 틀림 — {}", &[&why]);
        let mut rest = delta;
        let head = cut(&mut rest, 1).and_then(|l| l.strip_prefix("#delta\t")).and_then(|l| l.strip_suffix('\n')).ok_or_else(|| bad(&tr("머리 줄이 없다")))?;
        let (seq, n) = head.split_once('\t').and_then(|(s, n)| Some((s.parse::<u64>().ok()?, n.parse::<usize>().ok()?))).ok_or_else(|| bad(&tr("머리 줄을 못 읽음")))?;
        if seq != self.seq + 1 {
            return Err(bad(&trf("차례 {} 다음에 {} 가 왔다", &[&self.seq, &seq])));
        }
        // 같은 경로가 두 번 오면 뒤의 것이 이긴다(앞에서부터 차례로 넣던 것과 같다)
        let mut pieces = std::collections::BTreeMap::<&str, &str>::new();
        for _ in 0..n {
            let head = cut(&mut rest, 1).and_then(|l| l.strip_prefix("#file\t")).and_then(|l| l.strip_suffix('\n')).ok_or_else(|| bad(&tr("조각 머리가 없다")))?;
            let (path, lines) = head.rsplit_once('\t').and_then(|(p, n)| Some((p, n.parse::<usize>().ok()?))).ok_or_else(|| bad(&tr("조각 머리를 못 읽음")))?;
            // 경로에 탭이 있으면 표를 첫 칸으로 나눈 것과 맞지 않는다 — 처음부터 다시 받는다
            if path.contains('\t') {
                return Err(bad(&tr("경로에 탭이 있다")));
            }
            pieces.insert(path, cut(&mut rest, lines).ok_or_else(|| bad(&trf("{} 의 줄이 {} 개보다 적다", &[&path, &lines])))?);
        }
        if !rest.is_empty() {
            return Err(bad(&tr("조각 수보다 많이 있다")));
        }
        // 새 글 — 경로 차례로 옛 조각(아니면 새 조각)을 이어 붙인다. 이름 댄 경로의 옛 조각은 건너뛴다.
        let mut text = String::with_capacity(self.text.len() + pieces.values().map(|t| t.len()).sum::<usize>());
        let (mut old, mut new, mut at) = (self.lens.iter().peekable(), pieces.iter().peekable(), 0usize);
        while old.peek().is_some() || new.peek().is_some() {
            let from_old = match (old.peek(), new.peek()) {
                (Some((o, _)), Some((n, _))) => o.as_str() <= **n,
                (Some(_), None) => true,
                _ => false,
            };
            if from_old {
                let (p, &len) = old.next().expect("peeked");
                if new.peek().is_none_or(|(q, _)| **q != p.as_str()) {
                    text.push_str(&self.text[at..at + len]);
                }
                at += len;
            } else {
                let (_, t) = new.next().expect("peeked");
                text.push_str(t);
            }
        }
        for (path, t) in pieces {
            if t.is_empty() {
                self.lens.remove(path);
            } else {
                self.lens.insert(path.to_string(), t.len());
            }
        }
        self.text = Table::new(text);
        self.seq = seq;
        Ok(())
    }

    /// 지금 표 — 파일 조각을 경로 차례로 이은 것
    fn table(&self) -> String {
        self.text.as_str().to_string()
    }

    /// 지금 표를 복사하지 않고 나눠 준다
    fn shared(&self) -> Table {
        self.text.clone()
    }
}

/// text 맨 앞에서 줄 바꿈으로 끝나는 줄 `lines` 개를 떼어 돌려주고 text 를 그 뒤로 옮긴다. 줄이 모자라면 None(text 는 그대로).
fn cut<'a>(text: &mut &'a str, lines: usize) -> Option<&'a str> {
    let mut end = 0;
    for _ in 0..lines {
        end += text[end..].find('\n')? + 1;
    }
    let (head, rest) = text.split_at(end);
    *text = rest;
    Some(head)
}

/// 정의 목록(code-lanes-tsread defs) — 모든 코드 파일의 함수 · 메서드 · 클래스 · 타입(파일 \t 줄 \t 종류 \t 이름 \t 담는 곳 \t 언어)과 알림.
/// 쓰임 표(tree_sites)와 따로 돌린다: 정확한 읽개가 맡은 언어도 읽어야 하는데, 그 파일을 sites 에 넣으면 이름 풀이가 달라진다.
/// 돌려주는 것 = (정의 표, 지역 부름 표, 알림). full(새 띄우기)이면 정의의 끝 줄(일곱째 칸)과 같은 파일 안 부름(--local)도 받는다.
/// 옛 명령은 인자가 그대로라 표도 그대로다.
pub fn tree_defs(root: &Path, files: &[String], bin: &Path, run: &Run, full: bool) -> (String, String, Vec<String>) {
    let tmp = crate::maps::scratch("defs");
    let (list_path, out, local, journal) = (tmp.with_extension("files"), tmp.with_extension("tsv"), tmp.with_extension("local"), tmp.with_extension("journal"));
    let none = |note: String| (String::new(), String::new(), vec![note]);
    let gap = |why: &str| format!("{}*: the grammar reader failed ({why}), so definitions are missing from the map. Use search.", crate::build::GAP);
    // 읽다 죽은 적 있는 파일은 정의 목록에서도 뺀다(rescue.rs) — 돌 때마다 목록을 새로 쓴다
    let make = || -> Result<Command, String> {
        let all: Vec<&str> = files.iter().map(String::as_str).collect();
        let (read, _, _) = crate::rescue::without_skipped(root, &all, &[], &[]);
        std::fs::write(&list_path, read.join("\n")).map_err(|e| kof("정의 목록: 파일 목록을 못 씀 — {}", &[&e]))?;
        let mut cmd = tool(bin, root);
        run.give_facts(&mut cmd);
        cmd.arg("defs").arg(root).arg("--files").arg(&list_path).arg("--out").arg(&out);
        if full {
            cmd.arg("--ends").arg("--local").arg(&local);
        }
        Ok(cmd)
    };
    crate::build::lap("defs:start");
    let got = match crate::rescue::run_rescued(root, run, &journal, make) {
        Err(e) => none(kof("{} 를 못 돌려 찾기 이름이 선이 닿는 정의뿐이다 — {}", &[&bin.display(), &e])),
        Ok(o) if !o.status.success() => {
            let err = String::from_utf8_lossy(&o.stderr);
            let mut got = none(kof("문법 읽개가 정의 목록을 못 내 찾기 이름이 선이 닿는 정의뿐이다 — {}", &[&err.trim().lines().last().unwrap_or("")]));
            if full {
                got.2.push(gap(&last_line(&o.stderr)));
            }
            got
        }
        Ok(o) => {
            String::from_utf8_lossy(&o.stderr).lines().for_each(|l| eprintln!("{}: {}", tr("정의 목록"), tsread_line(l)));
            // --local 을 모르는 읽개는 그 파일을 안 쓴다 — 같은 파일 선이 없을 뿐이라 알리지 않는다
            (std::fs::read_to_string(&out).unwrap_or_default(), std::fs::read_to_string(&local).unwrap_or_default(), Vec::new())
        }
    };
    crate::build::lap("defs:ran");
    for p in [&list_path, &out, &local] {
        let _ = std::fs::remove_file(p);
    }
    got
}

/// 읽개가 죽은 까닭을 구멍 줄에 싣는 꼴 — 표준 오류의 마지막 줄(ASCII 가 아니면 로그를 보라고만)
fn last_line(err: &[u8]) -> String {
    let err = String::from_utf8_lossy(err);
    let line = err.trim().lines().last().unwrap_or("").trim();
    if line.is_empty() || !line.is_ascii() { "see the log".into() } else { line.chars().take(200).collect() }
}

/// Cargo 뿌리: git 이 아는 Cargo.toml 가운데 위 폴더에 다른 Cargo.toml 이 없는 것(작업 공간 구성원은 그 뿌리가 읽는다)
pub fn cargo_roots(files: &[String]) -> Vec<String> {
    let dirs: Vec<&str> = files.iter().filter_map(|f| if f == "Cargo.toml" { Some("") } else { f.strip_suffix("/Cargo.toml") }).collect();
    let mut out: Vec<String> = dirs.iter().filter(|d| !dirs.iter().any(|o| o != *d && (o.is_empty() || d.starts_with(&format!("{o}/"))))).map(|d| d.to_string()).collect();
    out.sort();
    out
}

/// rust-analyzer 를 부르면 프로그램을 실행시킬 수 있는 설정 파일 — cargo 뿌리(from)에서 파일계 뿌리까지 본다.
/// - cargo 설정(.cargo/config · config.toml): rustc · wrapper 말고도 [env](LD_PRELOAD), include, 링커 · 실행기, 자격 증명 도구가
///   있다. 위험한 열쇠 목록이 아니라 허용 목록으로 가린다(cargocfg) — 알려진 아무 일도 안 하는 열쇠 · 값만 든 설정은 해당 아님,
///   모르는 열쇠 · 못 읽는 파일 · 링크는 해당이다. cargo 는 위 폴더의 설정도 합쳐 읽으므로 가는 길의 모든 설정을 따로 가린다.
///   쓰는 사람의 CARGO_HOME(cargo_homes)은 제 것이라 뺀다.
/// - rust-project.json · .rust-project.json: rust-analyzer 가 cargo 대신 이것을 읽고, 거기 적힌 sysroot 의 rustc 를 실행한다.
/// - rust-toolchain(.toml): rustup 을 쓰는 기계에서 path 가 딴 도구 모음을 실행한다. 채널만 고르는 것은 괜찮다.
/// - rust-analyzer.toml: 저장소의 이 파일이 우리가 준 설정보다 앞선다. 지금 판(2024-10 뒤로 읽어 본 판들)은 명령을 돌리는 열쇠(cargo · check · procMacro)에는 쓰지
///   않지만 2024-06 · 07 판은 썼고, 쓰는 사람의 판을 모르므로 화면 설정만 있는 것만 받는다.
/// - 판 고르기 도구(asdf · mise)의 파일: 그 도구를 쓰는 기계에서만 본다(version_files).
fn runs_programs(from: &Path, cargo_homes: &[PathBuf]) -> Option<PathBuf> {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let homes: Vec<PathBuf> = cargo_homes.iter().filter_map(|h| real(h)).collect();
    let present = |p: &PathBuf| std::fs::symlink_metadata(p).is_ok();
    // cargo 는 링크를 푼 지금 폴더에서 위로 찾는다
    let from = real(from).unwrap_or_else(|| from.to_path_buf());
    for dir in from.ancestors() {
        let cargo = dir.join(".cargo");
        let own = real(&cargo).is_some_and(|c| homes.contains(&c));
        let config = ["config", "config.toml"].map(|n| cargo.join(n)).into_iter().filter(|_| !own);
        let project = ["rust-project.json", ".rust-project.json"].map(|n| dir.join(n));
        let risky_config = config.filter(present).find(|c| !crate::cargocfg::file_is_inert(c));
        if let Some(found) = risky_config.or_else(|| project.into_iter().find(present)) {
            return Some(found);
        }
        let ratoml = dir.join("rust-analyzer.toml");
        if present(&ratoml) && !only_changes_the_editor(&ratoml) {
            return Some(ratoml);
        }
        for name in ["rust-toolchain", "rust-toolchain.toml"] {
            let file = dir.join(name);
            if present(&file) && !only_picks_a_channel(&file, name == "rust-toolchain") {
                return Some(file);
            }
        }
    }
    shims_on_path().then(|| version_files(&from, cargo_homes)).flatten()
}

/// 판 고르기 도구(asdf · mise)를 쓰는 사람의 PATH 인가 — cargo · ty 라는 이름이 그 도구의 껍데기(shims 폴더)일 수 있다.
fn shims_on_path() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.ends_with("shims")))
}

/// 허용 목록으로 가릴 설정 글 — 보통 파일이고 작고 읽을 수 있을 때만
fn small_text(file: &Path) -> Option<String> {
    std::fs::metadata(file).ok().filter(|m| m.is_file() && m.len() <= 64 << 10).and_then(|_| std::fs::read_to_string(file).ok())
}

/// rust-analyzer.toml 에 화면에 보이는 것을 고르는 열쇠만 있는가
fn only_changes_the_editor(file: &Path) -> bool {
    const SHOWN: [&str; 14] = ["assist", "callInfo", "completion", "diagnostics", "documentation", "highlightRelated", "hover", "imports", "inlayHints", "joinLines", "references", "semanticHighlighting", "signature", "typing"];
    small_text(file).and_then(|t| crate::cargocfg::pairs(&t)).is_some_and(|all| all.iter().all(|(path, _)| path.len() > 1 && SHOWN.contains(&path[0].as_str())))
}

/// 그 껍데기는 선 폴더에서 위로 이 파일들을 찾아 돌릴 것을 고른다. 저장소 안의 프로그램(`path:`)을 가리킬 수 있고, mise 의 설정은 돌릴 프로그램의
/// 환경(`[env]` — PATH · LD_PRELOAD · `_.source`), 깔기 앞뒤의 명령(`[hooks]` · `postinstall`), 틀(`{{ exec() }}`), 딴 곳에서 받는 도구까지 정한다
/// (https://mise.jdx.dev/dev-tools/shims.html · https://mise.jdx.dev/environments/). 위험한 열쇠를 세지 않고 **판만 적은 것**만 받는다 —
/// mise 가 믿음을 묻지 않고 읽는 꼴과 같다(https://mise.jdx.dev/cli/trust.html).
/// 집 폴더의 것은 쓰는 사람의 것이라 뺀다. 이 도구들을 깔아 놓고 확인하지는 못했다.
fn version_files(from: &Path, cargo_homes: &[PathBuf]) -> Option<PathBuf> {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let homes: Vec<PathBuf> = cargo_homes.iter().filter_map(|h| real(h.parent()?)).collect();
    let from = real(from).unwrap_or_else(|| from.to_path_buf());
    from.ancestors().filter(|d| !homes.iter().any(|h| h == d)).find_map(|dir| {
        let asdf = Some(dir.join(".tool-versions")).filter(|f| std::fs::symlink_metadata(f).is_ok() && !small_text(f).is_some_and(|t| tool_versions_only(&t)));
        asdf.or_else(|| mise_files(dir).into_iter().find(|f| !small_text(f).is_some_and(|t| mise_versions_only(&t))))
    })
}

/// 이 폴더에서 mise 가 읽는 설정 파일(차례대로) — 환경마다 다른 이름(`mise.<환경>.toml`) · 지역 이름 · 조각 폴더(conf.d) · miserc 까지 이름 꼴로 고른다
/// (https://mise.jdx.dev/configuration.html). `rtx` 는 옛 이름이다. 설정 옆의 잠금 파일(`mise.lock` · `mise.<환경>.lock`)도 본다 — 판마다 받을 주소를 적고,
/// 믿지 않는 저장소의 것을 거르는 일은 새 판에만 있다(https://mise.jdx.dev/dev-tools/mise-lock.html). 무엇이든 적혀 있으면 판만 적은 꼴이 아니라 막힌다
fn mise_files(dir: &Path) -> Vec<PathBuf> {
    let list = |d: PathBuf, fits: &dyn Fn(&str) -> bool| -> Vec<PathBuf> {
        std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_name().to_str().is_some_and(fits)).map(|e| e.path()).collect()
    };
    let toml = |n: &str| n.ends_with(".toml");
    let named = |n: &str| (toml(n) || n.ends_with(".lock")) && ["mise", "rtx"].iter().any(|p| n.strip_prefix('.').unwrap_or(n).starts_with(p));
    let mut out = list(dir.to_path_buf(), &named);
    out.extend(list(dir.join(".config"), &named));
    for own in ["mise", ".mise", ".config/mise", ".rtx", ".config/rtx"].map(|d| dir.join(d)) {
        out.extend(list(own.clone(), &|n| named(n) || (toml(n) && n.starts_with("config"))));
        let parts = own.join("conf.d");
        out.extend(list(parts.clone(), &toml));
        for part in list(parts, &|n| !toml(n)) {
            out.extend(list(part, &toml));
        }
    }
    out.sort();
    out
}

/// 판 이름 하나 — 숫자 · 이름만(`1.80.0` · `lts` · `temurin-21.0.2+13`). `path:` · `ref:` 처럼 다른 곳을 가리키는 꼴(`ref-` 도 같은 뜻이다)은 아니다
fn plain_version(v: &str) -> bool {
    v.starts_with(|c: char| c.is_ascii_alphanumeric()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b)) && !["ref-", "rev-", "tag-", "branch-"].iter().any(|p| v.starts_with(p))
}

fn plain_tool(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `.tool-versions` — 줄마다 도구 이름과 판들뿐인가. mise 는 글 전체(주석까지)를 틀로 풀어 `{` 는 어디에 있어도 안 된다
fn tool_versions_only(text: &str) -> bool {
    !text.contains('{')
        && text.lines().all(|l| {
            let mut words = l.split('#').next().unwrap_or("").split_whitespace();
            words.next().is_none_or(plain_tool) && words.all(plain_version)
        })
}

/// mise 설정 — `[tools]` 의 `이름 = "판"`(여러 판이면 배열)과 `min_version` 뿐인가
fn mise_versions_only(text: &str) -> bool {
    use crate::cargocfg::Value;
    let plain = |v: &Value| match v {
        Value::Str(v) => plain_version(v),
        Value::List(all) => all.iter().all(|v| plain_version(v)),
        _ => false,
    };
    !["{{", "{%", "{#"].iter().any(|m| text.contains(m))
        && crate::cargocfg::pairs(text).is_some_and(|all| {
            all.iter().all(|(path, value)| match path.iter().map(String::as_str).collect::<Vec<_>>()[..] {
                ["tools", name] => plain_tool(name) && plain(value),
                ["min_version"] => matches!(value, Value::Str(_)) && plain(value),
                _ => false,
            })
        })
}

/// Python 타입 엔진(ty)은 저장소에 서서 돈다 — 그 이름이 껍데기이고 저장소의 파일이 딴 프로그램을 고를 수 있으면 그 파일
pub fn ty_picked_by(root: &Path) -> Option<PathBuf> {
    shims_on_path().then(|| version_files(root, &cargo_homes())).flatten()
}

/// runs_programs 를 cargo 뿌리(dir)와, 그 Cargo.toml 의 `package.workspace` 가 딴 폴더를 작업 공간 뿌리라 하면 거기서도 본다 —
/// cargo 는 rustc 를 작업 공간 뿌리에서 부르기도 해 그 폴더의 설정이 읽힌다. 윗 폴더만 보면 저장소 안 `workspace = "ws"` +
/// `ws/.cargo/config.toml` 로 아무 프로그램이나 돈다. Cargo.toml 이 있는데 못 읽으면 위험한 것으로 친다.
fn cargo_runs_programs(dir: &Path, cargo_homes: &[PathBuf]) -> Option<PathBuf> {
    if let Some(found) = runs_programs(dir, cargo_homes) {
        return Some(found);
    }
    let manifest = dir.join("Cargo.toml");
    let text = match std::fs::read_to_string(&manifest) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(_) => return Some(manifest),
    };
    let Ok(keys) = crate::tomlkeys::read(&text) else { return Some(manifest) };
    // `[project]` 는 옛 판(edition)이 아직 받는 `[package]` 의 옛 이름
    let elsewhere = keys.strings.iter().filter(|(k, _)| k.len() == 2 && matches!(k[0].as_str(), "package" | "project") && k[1] == "workspace");
    elsewhere.map(|(_, v)| dir.join(v)).find_map(|at| runs_programs(&at, cargo_homes))
}

/// 도구 모음 파일이 채널 · 부품만 고르는가. `path` 열쇠는 `"p\u0061th"` 처럼 꼬아 쓸 수 있어 `\` 도 거절하고,
/// 옛 이름(rust-toolchain)은 글 전체가 도구 모음 이름일 수 있어 `/` 도 거절한다.
fn only_picks_a_channel(file: &Path, old_name: bool) -> bool {
    if !std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() <= 64 << 10) {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(file) else { return false };
    !(text.contains("path") || text.contains('\\') || (old_name && !text.contains('[') && text.contains('/')))
}

/// 쓰는 사람의 cargo 설정 폴더 — CARGO_HOME 과 $HOME/.cargo
fn cargo_homes() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cargo"));
    std::env::var_os("CARGO_HOME").map(PathBuf::from).into_iter().chain(home).collect()
}

/// Rust 쓰임 표 · 알림. 뿌리마다 rsyn(문법) 을 돌리고, python3 와 rust-analyzer 가 있으면 못 푼 지점만 묻는다.
/// within(새 방식의 프로젝트 뿌리)이 있으면 그 밖을 가리키는 링크는 안 읽고, 설정이 프로그램을 실행시킬 수 있으면(runs_programs)
/// rust-analyzer 를 안 묻는다.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub fn rust_sites(root: &Path, files: &[String], rsyn: &Path, readers: &Path, python: Option<&Path>, ra: Option<&Path>, within: Option<&Path>, run: &Run) -> (Vec<String>, Vec<String>) {
    rust_sites_early(root, files, rsyn, readers, python, ra, within, run, None)
}

/// 문법 단계가 끝나고 엔진에 묻기 전에 한 번 부르는 곳 — (문법만 읽은 표들, 그 알림). 엔진이 실제로 물을 지점이 있을 때만 부른다.
pub type Early<'a> = &'a (dyn Fn(Vec<String>, Vec<String>) + Sync);

/// 문법 단계를 마친 뿌리 하나 — 엔진 단계(둘째 바퀴)가 이어받는다.
struct Syntax {
    dir: String,
    abs: PathBuf,
    name: String,
    /// 문법 표(엔진이 안 물으면 이것이 곧 이 뿌리의 표)
    table: String,
    n_sites: usize,
    /// 설정 때문에 엔진을 안 묻는다
    swapped: bool,
    files: PathFiles,
    list: Vec<String>,
    t0: std::time::Instant,
}

struct PathFiles {
    syn: PathBuf,
    sites: PathBuf,
    hyb: PathBuf,
    list: PathBuf,
}

impl PathFiles {
    fn remove(&self) {
        for p in [&self.syn, &self.sites, &self.hyb, &self.list] {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// `rust_sites` — early 가 있으면 문법 단계(모든 뿌리)가 끝난 뒤, 엔진에 묻기 직전에 문법만 읽은 표 · 알림을 한 번 넘긴다.
/// 엔진 단계의 결과 · 알림 차례는 early 가 없을 때와 똑같다(뿌리마다 문법 알림 → 엔진 알림).
#[allow(clippy::too_many_arguments)]
pub fn rust_sites_early(root: &Path, files: &[String], rsyn: &Path, readers: &Path, python: Option<&Path>, ra: Option<&Path>, within: Option<&Path>, run: &Run, early: Option<Early<'_>>) -> (Vec<String>, Vec<String>) {
    let script = readers.join("rust").join("rasites.py");
    let engine = match (python, ra) {
        (Some(p), Some(r)) if script.is_file() => Some((p, r)),
        _ => None,
    };
    // 둘째 바퀴에서 합칠 알림 · 표는 뿌리 차례 그대로다 — 첫 바퀴는 뿌리마다 (알림, 문법 결과) 를 쥔다
    let mut firsts: Vec<(Vec<String>, Option<Syntax>)> = Vec::new();
    let mut left = Unresolved::default();
    for (i, dir) in cargo_roots(files).iter().enumerate() {
        let mut notes = Vec::new();
        let abs = if dir.is_empty() { root.to_path_buf() } else { root.join(dir) };
        let tmp = crate::maps::scratch(&format!("rs-{i}"));
        let paths = PathFiles { syn: tmp.with_extension("syn.tsv"), sites: tmp.with_extension("sites.tsv"), hyb: tmp.with_extension("hyb.tsv"), list: tmp.with_extension("files") };
        let pre = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        let mut rs: Vec<String> = files.iter().filter(|f| f.ends_with(".rs")).filter_map(|f| f.strip_prefix(pre.as_str())).map(String::from).collect();
        // Cargo 뿌리 밖(같은 프로젝트 안)의 파일도 '../…' 로 싣는다 — 옆 크레이트(path 의존)를 가리키는 rust-analyzer 의 답을 받게
        if within.is_some() && !dir.is_empty() {
            rs.extend(files.iter().filter(|f| f.ends_with(".rs") && !f.starts_with(pre.as_str())).map(|f| from_dir(dir, f)));
        }
        let name = if dir.is_empty() { "." } else { dir.as_str() };
        let t0 = std::time::Instant::now();
        let mut cmd = tool(rsyn, root);
        match within {
            Some(top) => cmd.env("CODE_LANES_WITHIN", top),
            None => cmd.env_remove("CODE_LANES_WITHIN"),
        };
        let out = output(cmd.arg(&abs).arg(&paths.syn).arg("--sites").arg(&paths.sites), run);
        match out {
            Err(e) => {
                notes.push(kof("Rust({}): {} 를 못 돌림 — {}", &[&name, &rsyn.display(), &e]));
                paths.remove();
                firsts.push((notes, None));
            }
            Ok(o) if !o.status.success() => {
                notes.push(kof("Rust({}): 문법 읽기 실패 — {}", &[&name, &String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("")]));
                paths.remove();
                firsts.push((notes, None));
            }
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr);
                if err.contains("크레이트 0 ") { // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
                    notes.push(kof("Rust({}): Cargo.toml 에서 패키지를 못 찾아 그 아래 선을 비웠다", &[&name]));
                }
                let unread = within.and_then(|_| err.split_once("못 읽은 밖 path 의존 ")).and_then(|x| x.1.split_whitespace().next()); // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
                if let Some(n) = unread {
                    notes.push(kof("Rust({}): Cargo 폴더 밖을 가리키는 path 의존 {}개를 읽지 못해 그리로 가는 선이 빠질 수 있다(프로젝트 밖이거나 Cargo.toml 이 없다)", &[&name, &n]));
                }
                let n_sites = std::fs::read_to_string(&paths.sites).map_or(0, |s| s.lines().count());
                let table = std::fs::read_to_string(&paths.syn).unwrap_or_default();
                let swapped = within.and_then(|_| cargo_runs_programs(&abs, &cargo_homes())).filter(|_| engine.is_some() && n_sites > 0);
                if let Some(file) = &swapped {
                    let file = file.strip_prefix(root).unwrap_or(file);
                    notes.push(kof("Rust({}): {} 때문에 rust-analyzer 를 묻지 않고 문법 줄만 썼다 — 이런 설정은 프로그램을 실행시킬 수 있다(못 푼 지점 {}곳)", &[&name, &file.display(), &n_sites]));
                }
                match (&swapped, engine) {
                    (Some(_), _) => left.config += n_sites,
                    (None, None) if ra.is_none() => left.missing += n_sites,
                    (None, None) if python.is_none() => left.python += n_sites,
                    (None, None) => left.failed += n_sites,
                    (None, Some(_)) => {}
                }
                let syntax = Syntax { dir: dir.clone(), abs, name: name.to_string(), table, n_sites, swapped: swapped.is_some(), files: paths, list: rs, t0 };
                firsts.push((notes, Some(syntax)));
            }
        }
    }
    // 엔진이 실제로 물을 뿌리가 있으면 그 전에 문법만 읽은 표를 한 번 내보낸다(두 빠르기 — 임시)
    if let (Some(early), Some(_)) = (early, engine) {
        let asks = |s: &Syntax| !s.swapped && s.n_sites > 0;
        if firsts.iter().any(|(_, s)| s.as_ref().is_some_and(asks)) {
            let (mut tables, mut notes) = (Vec::new(), Vec::new());
            for (pre, syntax) in &firsts {
                notes.extend(pre.iter().cloned());
                tables.extend(syntax.iter().map(|s| climb(prefix_rows(&s.table, &s.dir))));
            }
            notes.extend(left.notes());
            notes.push(provisional_note(firsts.iter().filter_map(|(_, s)| s.as_ref()).filter(|s| asks(s)).map(|s| s.n_sites).sum()));
            early(tables, notes);
        }
    }
    let (mut tables, mut notes) = (Vec::new(), Vec::new());
    for (pre, syntax) in firsts {
        notes.extend(pre);
        let Some(Syntax { dir, abs, name, mut table, n_sites, swapped, files: paths, list: rs, t0, .. }) = syntax else { continue };
        match engine.filter(|_| !swapped) {
            None if swapped => {}
            None if n_sites > 0 => notes.push(kof(
                "Rust({}): rust-analyzer{} 가 없어 문법으로 못 푼 지점 {}곳(메서드 부름 등)을 확인하지 못했다 — 받는 법: `rustup component add rust-analyzer rust-src` 뒤 PATH 에 두거나 --rust-analyzer · CODE_LANES_RUST_ANALYZER",
                &[&name, &if python.is_none() { kof("(와 python3)", &[]) } else { String::new() }, &n_sites],
            )),
            None => {}
            Some((py, ra)) => {
                let _ = std::fs::write(&paths.list, rs.join("\n"));
                let r = output(tool(py, root).args(["-I", "-S"]).arg(&script).arg(&abs).arg(&paths.syn).arg(&paths.sites).arg(&paths.hyb).arg("--ra").arg(ra).arg("--files").arg(&paths.list), run);
                match r {
                    Ok(o) if o.status.success() => {
                        let err = String::from_utf8_lossy(&o.stderr);
                        match err.lines().find_map(|l| l.strip_prefix("unasked ")) {
                            Some(l) if l.starts_with("missing") => left.missing += n_sites,
                            Some(_) => left.failed += n_sites,
                            None => {}
                        }
                        notes.extend(err.lines().filter_map(|l| l.strip_prefix("알림: ")).map(|l| if l.starts_with(crate::build::GAP) { l.to_string() } else { l.replacen("Rust:", &format!("Rust({name}):"), 1) })); // i18n:data — 읽개가 내는 한국어 글을 읽는다(바꾸지 않는다)
                        table = std::fs::read_to_string(&paths.hyb).unwrap_or(table);
                    }
                    Ok(o) => {
                        notes.push(kof("Rust({}): rust-analyzer 묻기가 실패해 문법 줄만 썼다 — {}", &[&name, &String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("")]));
                        left.failed += n_sites;
                    }
                    Err(e) => {
                        notes.push(kof("Rust({}): {} 를 못 돌려 문법 줄만 썼다 — {}", &[&name, &py.display(), &e]));
                        left.failed += n_sites;
                    }
                }
            }
        }
        eprintln!("{}", trf("Rust({}): 쓰임 {}줄 · {}초", &[&name, &table.lines().count(), &format_args!("{:.1}", t0.elapsed().as_secs_f64())]));
        tables.push(climb(prefix_rows(&table, &dir)));
        paths.remove();
    }
    notes.extend(left.notes());
    (tables, notes)
}

/// 문법으로 못 푼 채 남은 부름 수 — 까닭마다 모든 cargo 뿌리를 더한다(뿌리가 수십 개인 저장소에서 같은 말이 뿌리마다 되풀이되지 않게)
#[derive(Default)]
struct Unresolved {
    /// rust-analyzer 가 없거나, 있어도 돌지 않는다(rustup 이 부품 없이 두는 껍데기)
    missing: usize,
    /// rust-analyzer 는 있는데 물어볼 python3 가 없다
    python: usize,
    /// 저장소의 cargo 설정이 프로그램을 실행시킬 수 있어 안 물었다
    config: usize,
    /// 물었으나 답하지 못했다
    failed: usize,
}

impl Unresolved {
    /// 구멍 줄(MCP 답에 그대로 싣는다) — 까닭과, 고칠 수 있으면 고치는 명령
    fn notes(&self) -> Vec<String> {
        let say = |n: usize, why: &str, fix: &str| {
            (n > 0).then(|| format!("{}rs: Rust: {why}, so {n} method calls are unresolved; callers can be missing. Use search.{fix}", crate::build::GAP))
        };
        [
            say(self.missing, "rust-analyzer is not installed", " To resolve them: `rustup component add rust-analyzer rust-src`, then change a Rust file."),
            say(self.python, "python3 is not installed and rust-analyzer needs it", ""),
            say(self.config, "rust-analyzer was not asked because this project's cargo settings can run programs", ""),
            say(self.failed, "rust-analyzer did not answer", ""),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// 문법만 읽은 임시 지도의 구멍 줄 — 엔진 답이 오면 이 줄이 사라진 지도로 갈아 끼운다
fn provisional_note(n_sites: usize) -> String {
    format!("{}rs: Rust: provisional - rust-analyzer is still reading, so {n_sites} method calls are not resolved yet; callers can be missing until it finishes. Use search.", crate::build::GAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ty 가 없으면 못 푼 부름 수를 ASCII 구멍 줄로도 알린다(MCP 답에 그대로 싣는다)
    #[test]
    fn python_without_ty_says_how_many_calls_are_unresolved() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-noty-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("폴더");
        std::fs::write(d.join("a.py"), "class C:\n    def go(self):\n        pass\n\ndef f(x):\n    x.go()\n").expect("원문");
        let (_, notes) = py_sites(&d, &["a.py".to_string()], &python, &readers, None, None, &Run::default());
        let want = "gap py: Python: the ty type checker is not installed, so 1 calls like obj.m() or self.m() are unresolved; callers and tests can be missing. Use search. To resolve them: put `ty` on PATH (`uv tool install ty` or `pipx install ty`), then change a Python file.";
        assert!(notes.iter().any(|n| n == want), "{notes:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 한 파일에 같은 이름의 메서드가 둘 이상이면 어느 것인지 정의 줄로 적는다(ty 가 짚은 것도). 하나뿐인 이름 · 한 자리에서 거듭 정의한 것(@overload) ·
    /// 어느 쪽일 수도 있는 것은 줄을 적지 않는다 — 파일을 고쳐 정의가 밀리면 띄워 둔 읽개의 줄도 따라 밀린다
    #[test]
    fn python_says_which_of_several_same_names_in_a_file_is_called() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let ty = find_ty(None, &readers, &|_| true);
        let d = std::env::temp_dir().join(format!("code-lanes-twins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("폴더");
        let store = "from typing import overload\n\nclass Store:\n    def save(self):\n        pass\n    @staticmethod\n    def only():\n        pass\n\nclass Cache:\n    @staticmethod\n    def save():\n        pass\n\
            \n    @overload\n    def load(self, k: int) -> int: ...\n    @overload\n    def load(self, k: str) -> str: ...\n    def load(self, k):\n        return k\n\nclass Third:\n    def load(self):\n        pass\n";
        let main = "from store import Store, Cache, Third\n\ndef f(s: Store, c: Cache, e: Store | Cache):\n    Cache.save()\n    Store.only()\n    Cache.load(c, 1)\n    s.save()\n    e.save()\n    c.load(1)\n";
        std::fs::write(d.join("store.py"), store).expect("원문");
        std::fs::write(d.join("main.py"), main).expect("원문");
        let files = ["main.py".to_string(), "store.py".to_string()];
        let calls = |tables: &[String]| -> Vec<String> {
            let mut out: Vec<String> = tables.iter().flat_map(|t| t.lines()).map(|l| l.split('\t').collect::<Vec<_>>()).filter(|c| c[0] == "main.py" && c[4] == "call").map(|c| format!("{} {}{}", c[1], c[3], c.get(5).map(|l| format!("@{l}")).unwrap_or_default())).collect();
            out.sort();
            out
        };
        let want = |by: usize| {
            let mut want = vec![format!("4 save@{}", 12 + by), "5 only".to_string(), "6 load".to_string()];
            if ty.is_some() {
                want.extend([format!("7 save@{}", 4 + by), "8 save".to_string(), "9 load".to_string()]);
            }
            want
        };
        let (tables, notes) = py_sites(&d, &files, &python, &readers, ty.as_deref(), None, &Run::default());
        assert_eq!(calls(&tables), want(0), "{notes:?}");
        let mut live = PyResident::start(&d, &files, &python, &readers, ty.as_deref(), None, &Run::default()).expect("띄워 둔 읽개").expect("pyresident.py");
        assert_eq!(calls(&live.tables().0), want(0));
        std::fs::write(d.join("store.py"), format!("\n\n{store}")).expect("고침");
        live.update(&[('M', "store.py".to_string())], &files, &files, &Run::default()).expect("다시 읽기");
        assert_eq!(calls(&live.tables().0), want(2), "정의가 두 줄 밀렸다");
        drop(live);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 처음 읽기의 문법 단계를 자식 여럿이 나눠 맡아도(walk_in_child) 한 프로세스에서 걸을 때(walk_all)와 결과가 같다 — 깨진 파일 · 서로 가져오는 파일 · 다시 내보내기를 섞었다.
    /// 읽개는 python3 와 표준 라이브러리만 쓰므로 ty 없이 돈다
    #[test]
    fn python_first_read_children_walk_the_same_as_one_process() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-pywalk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("pkg/sub")).expect("폴더");
        let sources = [
            ("pkg/__init__.py", "from .sub import util\nfrom .a import A\n__all__ = ['A', 'util']\n"),
            ("pkg/a.py", "import os\nclass A:\n    def run(self):\n        return self.helper()\n    def helper(self):\n        return os.getcwd()\n"),
            ("pkg/bad.py", "def broken(:\n  pass\n"),
            ("pkg/empty.py", ""),
            ("pkg/sub/__init__.py", "from .util import *\n"),
            ("pkg/sub/util.py", "def u():\n    return 1\n"),
            ("pkg/sub/b.py", "from . import util\nfrom pkg import A\ndef h():\n    a = A()\n    return a.run() + util.u()\n"),
            ("top.py", "from pkg.sub.b import h\nimport pkg\ndef t():\n    pkg.A().run()\n    return h()\n"),
        ];
        let mut files = Vec::new();
        for (file, text) in sources {
            std::fs::write(d.join(file), text).expect("원문");
            files.push(file);
        }
        files.sort();
        let driver = "import sys, os, json\nsys.path.insert(0, sys.argv[1])\nimport pysites as P\nroot, files = sys.argv[2], json.loads(sys.argv[3])\n\
            c = {}\np = P.Project(root, files, c)\nw = P.walk_all(p, {}, True)\nold = {'per': w['per'], 'names': w['names'], 'bad': p.bad, 'stamps': {r: v[0] for r, v in c.items()}}\n\
            new = P.walk_in_child(root, files, True)\nif new is None:\n    print('child walk gave up')\n    sys.exit(0)\n\
            bad = [k for k in old if old[k] != new[k]] + ([] if list(old['per']) == list(new['per']) else ['order'])\nprint('SAME' if not bad else 'DIFF ' + ' '.join(bad))\n";
        let out = Command::new(&python).args(["-I", "-c", driver]).arg(readers.join("py")).arg(&d).arg(serde_json::to_string(&files).expect("목록"))
            .env("CODE_LANES_PY_WORKERS", "3").output().expect("python3");
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "SAME", "{}", String::from_utf8_lossy(&out.stderr));
    }

    /// sys.path 를 고치는 값은 글에 그 꼴이 있을 때만 문법으로 읽고(SYSPATH_USE), 뿌리가 필요할 때만 읽는다(syspath_added) —
    /// 글에 `sys.path` 가 나오기만 하는 큰 파일을 통째 파싱하지 않으려는 길이다. 옛 길(글에 `sys.path` · `addsitedir` 가 있으면 읽음)과 같은 값을 내야 한다:
    /// 문법이 읽는 꼴(insert · append · extend · += · = · [..] =, 점 · 괄호 · 줄 이음 사이 빈칸, addsitedir)은 모두 걸리고, 읽기만 하는 꼴은 안 걸린다
    #[test]
    fn python_syspath_gate_reads_the_same_values_as_parsing_every_file_that_names_sys_path() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-pysp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("폴더");
        let head = "import sys, os, site\nHERE = os.path.dirname(__file__)\n";
        let bodies = [
            "sys.path.insert(0, os.path.join(HERE, 'lib'))\n",
            "sys.path.append(os.path.join(HERE, '..', 'lib'))\n",
            "sys.path.extend([os.path.join(HERE, 'a'), 'b'])\n",
            "sys.path += [os.path.join(HERE, 'c')]\n",
            "sys.path = [os.path.join(HERE, 'd')] + sys.path\n",
            "sys.path[0:0] = [os.path.join(HERE, 'e')]\n",
            "sys.path .insert(0, 'f')\n",
            "(sys.path).append('g')\n",
            "sys.path.\\\n    append('h')\n",
            "site.addsitedir(os.path.join(HERE, 'j'))\n",
            "print(sys.path)\n",
            "# sys.path is searched in order\n",
            "paths = list(sys.path)\n",
            "for p in sys.path:\n    pass\n",
            "s = 'sys.path.insert(0, x)'\n",
            "def f():\n    \"\"\"sys.path.append is documented elsewhere\"\"\"\n",
        ];
        let mut texts = Vec::new();
        for (k, body) in bodies.iter().enumerate() {
            std::fs::write(d.join(format!("t{k}.py")), format!("{head}{body}")).expect("원문");
            texts.push(format!("t{k}.py"));
        }
        let driver = "import sys, os, ast, json\nsys.path.insert(0, sys.argv[1])\nimport pysites\nimport pyroots as R\nd, names = sys.argv[2], json.loads(sys.argv[3])\n\
            out = []\nfor n in names:\n    path = os.path.join(d, n)\n    text = open(path).read()\n    \
            old = R.syspath_values(ast.parse(text), path) if ('sys.path' in text or 'addsitedir' in text) else []\n    \
            new = R.syspath_added(path) if R.scan_source(path)[1] else ()\n    out.append((n, list(map(list, old)) == list(map(list, new)), len(new)))\n\
            print(json.dumps(out))\n";
        let out = Command::new(&python).args(["-I", "-c", driver]).arg(readers.join("py")).arg(&d).arg(serde_json::to_string(&texts).expect("목록")).output().expect("python3");
        let _ = std::fs::remove_dir_all(&d);
        let got: Vec<(String, bool, usize)> = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
        assert!(got.iter().all(|g| g.1), "옛 길과 값이 다르다: {got:?}");
        // 값을 내는 꼴이 정말 값을 낸다(빈 값끼리 같아서 통과하는 일이 없게), 읽기만 하는 꼴은 비어 있다
        for k in 0..=9 {
            assert!(got[k].2 > 0, "t{k} 는 값을 내야 한다: {got:?}");
        }
        for k in 10..bodies.len() {
            assert_eq!(got[k].2, 0, "t{k} 는 읽기만 하는 꼴이다: {got:?}");
        }
    }

    /// 처음 읽기에서 import 뿌리 찾기를 자식에게 맡기고 문법 단계를 뿌리 없이 먼저 걸어도(RootsChild), 뿌리가 나오면 그 뿌리로 다시 걸어 한 프로세스에서 읽을 때와 같은 줄 · 알림을 낸다.
    /// sys.path 로 뿌리를 알리는 저장소와 뿌리가 없는 폴더를 함께 본다. ty 는 없이(못 띄워도 문법 줄은 같다)
    #[test]
    fn python_first_read_with_roots_child_reads_the_same_as_one_process() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-pyfirst-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("app")).expect("폴더");
        std::fs::create_dir_all(d.join("lib")).expect("폴더");
        std::fs::create_dir_all(d.join("plain")).expect("폴더");
        let sources = [
            ("lib/helper.py", "def go():\n    return 1\n\ndef again():\n    return go()\n"),
            ("lib/other.py", "def more():\n    return 2\n"),
            ("app/a.py", "import sys, os\nsys.path.insert(0, os.path.join(os.path.dirname(__file__), '..', 'lib'))\nimport helper\nfrom other import more\n\ndef f():\n    helper.go()\n    return more()\n"),
            ("plain/p.py", "import os\n\ndef p():\n    return os.getcwd()\n\ndef q():\n    return p()\n"),
            ("plain/broken.py", "def broken(:\n  pass\n"),
        ];
        let mut files = Vec::new();
        for (file, text) in sources {
            std::fs::write(d.join(file), text).expect("원문");
            files.push(file);
        }
        files.sort();
        let driver = "import sys, os, json\nsys.path.insert(0, sys.argv[1])\nimport pysites as P\nroot, files = os.path.realpath(sys.argv[2]), json.loads(sys.argv[3])\n\
            def run(fork):\n    rows, notes, summary = P.read(root, files, '/nonexistent/ty', cache={}, state={}, fork=fork)\n    \
            return sorted(rows), sorted(n for n in notes if 'ty' not in n)\n\
            a, b = run(False), run(True)\nprint('SAME' if a == b else 'DIFF %r %r' % (a, b))\nhas = any(r[2].startswith('lib/') for r in a[0] if r[0] == 'app/a.py')\nprint('ROOT' if has else 'NOROOT')\n";
        let out = Command::new(&python).args(["-I", "-c", driver]).arg(readers.join("py")).arg(&d).arg(serde_json::to_string(&files).expect("목록"))
            .env("CODE_LANES_PY_WORKERS", "2").output().expect("python3");
        let _ = std::fs::remove_dir_all(&d);
        let said = String::from_utf8_lossy(&out.stdout);
        let mut lines = said.lines();
        assert_eq!(lines.next(), Some("SAME"), "{said} {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(lines.next(), Some("ROOT"), "sys.path 로 알린 뿌리의 import 가 이어져야 한다: {said}");
    }

    /// 처음 짓는 동안 ty 에 묻는 곳을 쪼개는 조각 수 — 소스 크기를 모르면 옛 셈(곳 수 / 1500 올림)과 같고, 아주 많이 묻는 저장소만 조각 수를 윗선(16)에 묶어 조각을 키운다
    /// (조각마다 ty 를 다시 띄우는 시간이 쌓이지 않게). 소스가 큰데 묻는 곳이 적으면 소스 0.9MB 마다 조각을 더하되 8 까지 · 곳 수까지만 더한다. 0 이하의 크기면 쪼개지 않는다
    #[test]
    fn python_ty_parts_grow_with_sites_but_stop_at_the_cap() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let driver = "import sys\nsys.path.insert(0, sys.argv[1])\nimport pyresident as R\n\
            old = lambda n, c: -(-n // c)\n\
            small = all(R.ty_parts(n, 1500) == old(n, 1500) for n in list(range(0, 3001, 7)) + [3133, 4864, 6000, 23999, 24000])\n\
            print('SMALL' if small else 'DIFF-SMALL')\n\
            print(R.ty_parts(24001, 1500), R.ty_parts(46626, 1500), R.ty_parts(1000000, 1500), R.ty_parts(5, 0), R.ty_parts(5, -3))\n\
            print(R.ty_parts(4864, 1500, 5750000), R.ty_parts(3133, 1500, 1500000), R.ty_parts(100, 1500, 20000000), R.ty_parts(5, 1500, 20000000), R.ty_parts(0, 1500, 10000000), R.ty_parts(46626, 1500, 17900000))\n";
        let out = Command::new(&python).args(["-I", "-c", driver]).arg(readers.join("py")).output().expect("python3");
        let said = String::from_utf8_lossy(&out.stdout);
        let mut lines = said.lines();
        assert_eq!(lines.next(), Some("SMALL"), "{said} {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(lines.next(), Some("16 16 16 1 1"), "{said}");
        assert_eq!(lines.next(), Some("7 3 8 5 0 16"), "{said}");
    }

    /// 옆 폴더를 import 뿌리로 쓰는 짜임(설정의 PYTHONPATH · 꾸러미를 서로 import)은 뿌리를 알아내 읽개와 ty 에 함께 준다.
    /// 표준 라이브러리를 가리는 이름 · 두 뿌리에 같은 이름 · 근거 없는 낱 모듈은 긋지 않고, 사용자 ty 설정에 경로가 있으면 손대지 않는다.
    /// obj.m() 줄은 ty 가 있어야 본다
    #[test]
    fn python_import_roots_recover_calls_without_stealing_names() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let ty = find_ty(None, &readers, &|_| true);
        let d = std::env::temp_dir().join(format!("code-lanes-pyroots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let sources = [
            ("common/mylib/__init__.py", ""),
            ("common/mylib/util.py", "def make():\n    pass\n\nclass Helper:\n    def run(self):\n        pass\n"),
            ("common/logging/__init__.py", "def getLogger():\n    pass\n"),
            ("common/tests/__init__.py", ""),
            ("common/tests/mylib/__init__.py", ""),
            ("app/main.py", "from mylib.util import make, Helper\nimport logging\n\ndef g():\n    make()\n    logging.getLogger()\n    h = Helper()\n    h.run()\n"),
            ("one/dup/__init__.py", "def twice():\n    pass\n"),
            ("two/dup/__init__.py", "def twice():\n    pass\n"),
            ("app/d.py", "from dup import twice\n\ndef g():\n    twice()\n"),
            ("svc/provider/__init__.py", ""),
            ("svc/provider/db.py", "class Db:\n    def go(self):\n        pass\n"),
            ("svc/provider/handlers/__init__.py", ""),
            ("svc/provider/handlers/h.py", "import db\n\ndef f():\n    db.Db().go()\n"),
            ("svc/provider/rel.py", "from .db import Db\n\ndef make() -> Db:\n    return Db()\n\ndef f():\n    make().go()\n"),
            ("tool/conf/settings.py", "def load():\n    pass\n"),
            ("tool/run.py", "import settings\n\ndef g():\n    settings.load()\n"),
        ];
        let read = |extra: &[(&str, &str)]| {
            let _ = std::fs::remove_dir_all(&d);
            let mut files = Vec::new();
            for (file, text) in sources.iter().chain(extra) {
                let p = d.join(file);
                std::fs::create_dir_all(p.parent().expect("윗 폴더")).expect("폴더");
                std::fs::write(p, text).expect("원문");
                if file.ends_with(".py") {
                    files.push(file.to_string());
                }
            }
            files.sort();
            let (tables, notes) = py_sites(&d, &files, &python, &readers, ty.as_deref(), None, &Run::default());
            let rows: std::collections::BTreeSet<String> = tables.iter().flat_map(|t| t.lines()).map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                format!("{} -> {} {} {}", c[0], c[2], c[3], c[4])
            }).collect();
            (rows, notes.into_iter().filter(|n| n.contains("import 뿌리")).collect::<Vec<_>>())
        };
        let tox = ("svc/tox.ini", "[testenv]\nsetenv = PYTHONPATH = {toxinidir}/provider\n");
        let (rows, notes) = read(&[tox]);
        let has = |r: &str| rows.contains(r);
        for want in ["app/main.py -> common/mylib/util.py make call", "app/main.py -> common/mylib/util.py Helper call", "app/main.py -> common/mylib/util.py make import"] {
            assert!(has(want), "{want}: {rows:?} {notes:?}");
        }
        if ty.is_some() {
            for want in ["app/main.py -> common/mylib/util.py run call", "svc/provider/handlers/h.py -> svc/provider/db.py go call", "svc/provider/rel.py -> svc/provider/db.py go call"] {
                assert!(has(want), "{want}: {rows:?} {notes:?}");
            }
        } else {
            eprintln!("건너뜀(일부): ty 가 없어 obj.m() 줄은 안 본다");
        }
        for stolen in ["common/logging/", "one/dup/", "two/dup/", "tool/conf/settings.py", "common/tests/"] {
            assert!(!rows.iter().any(|r| r.split(" -> ").nth(1).is_some_and(|t| t.starts_with(stolen))), "{stolen}: {rows:?}");
        }
        assert!(notes.len() == 1 && notes[0].contains("common") && notes[0].contains("svc/provider") && !notes[0].contains("one"), "{notes:?}");
        // 사용자 ty 설정이 경로를 정했으면 우리 뿌리는 넣지 않는다. 경로가 없는 설정(rules 만)은 상관없다
        let (rows, notes) = read(&[tox, ("ty.toml", "[environment]\nextra-paths = [\"elsewhere\"]\n")]);
        assert!(notes.is_empty() && !rows.contains("app/main.py -> common/mylib/util.py make call"), "{rows:?} {notes:?}");
        let (rows, notes) = read(&[tox, ("pyproject.toml", "[project]\nname = \"x\"\nversion = \"1\"\n\n[tool.ty.rules]\ndivision-by-zero = \"ignore\"\n")]);
        assert!(notes.len() == 1 && rows.contains("app/main.py -> common/mylib/util.py make call"), "{rows:?} {notes:?}");
        // 띄워 둔 읽개는 죽여서 내린다 — common 은 logging 때문에 링크 폴더로 주는데 그것이 임시 폴더에 남지 않아야 한다
        if let Some(t) = &ty {
            read(&[tox]);
            let files: Vec<String> = sources.iter().map(|s| s.0.to_string()).collect();
            let live = PyResident::start(&d, &files, &python, &readers, Some(t), None, &Run::default()).expect("띄우기").expect("읽개");
            let farm = live.0.files[3].clone();
            assert!(farm.is_dir(), "{}", farm.display());
            drop(live);
            assert!(!farm.exists(), "{}", farm.display());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 읽개 폴더에 바로가기(심볼릭 링크)로 닿아도 타입 엔진이 돈다 — 설치본 · 꾸러미 관리자가 흔히 그렇게 둔다.
    /// node 와 readers/ts 의 typescript 가 있어야 돈다
    #[test]
    fn ts_engine_runs_when_readers_are_reached_through_a_link() {
        let real = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| real.join("ts/node_modules/ts6").is_dir() && real.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tslink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (repo, readers) = (d.join("repo"), d.join("readers"));
        std::fs::create_dir_all(&repo).expect("폴더");
        std::fs::create_dir_all(&readers).expect("폴더");
        std::os::unix::fs::symlink(std::fs::canonicalize(real.join("ts")).expect("읽개"), readers.join("ts")).expect("바로가기");
        let sources = [
            ("tsconfig.json", "{\"compilerOptions\": {}}"),
            ("svc.ts", "export class Svc {\n  go() {}\n}\n"),
            ("user.ts", "import { Svc } from './svc';\nexport function f(s: Svc) {\n  s.go();\n}\n"),
        ];
        for (file, text) in sources {
            std::fs::write(repo.join(file), text).expect("원문");
        }
        let files: Vec<String> = sources.iter().map(|s| s.0.to_string()).collect();
        let (tables, notes) = ts_sites(&repo, &ts_own(&repo, &files, &node, &readers, None, &Run::default()), &node, &readers, None, &Run::default());
        let called = tables.iter().flat_map(|t| t.lines()).any(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            c.first() == Some(&"user.ts") && c.get(2) == Some(&"svc.ts") && c.get(3) == Some(&"go")
        });
        assert!(called, "{tables:?} {notes:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 값싸게 읽은 설정은 재워지고, 그 설정의 파일이 바뀔 때만 깨어나며, 어느 쪽이든 결과는 처음부터 읽은 것과 같다 — 재워도 지도가 달라지지 않는다.
    /// node 와 readers/ts 의 typescript 가 있어야 돈다
    #[test]
    fn ts_resident_sleeps_cheap_configs_and_wakes_them_only_when_touched() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tssleep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("a")).expect("폴더");
        std::fs::create_dir_all(d.join("b")).expect("폴더");
        let put = |f: &str, t: &str| std::fs::write(d.join(f), t).expect("원문");
        let cfg = "{\"compilerOptions\": {\"composite\": true}, \"include\": [\"*.ts\"]}";
        put("tsconfig.json", "{\"files\": [], \"references\": [{\"path\": \"./a\"}, {\"path\": \"./b\"}]}");
        put("a/tsconfig.json", cfg);
        put("b/tsconfig.json", cfg);
        put("a/lib.ts", "export class A {\n  m(): number { return 1; }\n}\nexport function helper(): number { return 3; }\n");
        put("a/use.ts", "import { A, helper } from './lib';\nexport function fa(x: A): number { return x.m() + helper(); }\n");
        put("b/lib.ts", "export class B {\n  n(): number { return 2; }\n}\nexport function helper(): number { return 4; }\n");
        put("b/use.ts", "import { B, helper } from './lib';\nexport function fb(x: B): number { return x.n() + helper(); }\n");
        let files: Vec<String> = ["tsconfig.json", "a/tsconfig.json", "a/lib.ts", "a/use.ts", "b/tsconfig.json", "b/lib.ts", "b/use.ts"].iter().map(|f| f.to_string()).collect();
        let run = Run::default();
        let start = || TsResident::start_with(&d, &ts_own(&d, &files, &node, &readers, None, &run), &node, &readers, None, 500, &run).expect("띄우기").expect("읽개");
        let mut live = start();
        let asleep: Vec<bool> = live.leaves.iter().map(|l| l.asleep.is_some()).collect();
        if !asleep.iter().any(|a| *a) {
            eprintln!("건너뜀: 처음 읽기가 값싸게 끝나지 않아 재우지 않았다(느린 기계)");
            let _ = std::fs::remove_dir_all(&d);
            return;
        }
        assert_eq!(asleep.iter().filter(|a| **a).count(), 1, "깨어 있는 설정이 하나는 남는다: {asleep:?}");
        let (sleeper, other) = if asleep[0] { (0, 1) } else { (1, 0) };
        let (sleep_file, other_file) = (if sleeper == 0 { "a/use.ts" } else { "b/use.ts" }, if other == 0 { "a/use.ts" } else { "b/use.ts" });
        let before = live.tables();
        // 깨어 있는 설정의 파일만 바뀌면 재운 설정은 그대로 잔다
        let grown = std::fs::read_to_string(d.join(other_file)).unwrap() + &format!("export function extra(x: {}): number {{ return x.{}(); }}\n", if other == 0 { "A" } else { "B" }, if other == 0 { "m" } else { "n" });
        put(other_file, &grown);
        live.update(&[('M', other_file.to_string())], &files, &files, &run).expect("고침");
        assert!(live.leaves[sleeper].asleep.is_some() && live.leaves[sleeper].res.is_none(), "닿지 않은 고침이 재운 설정을 깨웠다");
        // 재운 설정의 파일이 바뀌면 깬다
        let grown = std::fs::read_to_string(d.join(sleep_file)).unwrap() + &format!("export function more(x: {}): number {{ return x.{}(); }}\n", if sleeper == 0 { "A" } else { "B" }, if sleeper == 0 { "m" } else { "n" });
        put(sleep_file, &grown);
        live.update(&[('M', sleep_file.to_string())], &files, &files, &run).expect("고침");
        assert!(live.leaves[sleeper].asleep.is_none() && live.leaves[sleeper].res.is_some(), "닿은 고침이 재운 설정을 안 깨웠다");
        let after = live.tables();
        assert_ne!(before, after);
        // 같음: 고친 뒤의 표 == 처음부터 읽은 표
        let fresh = start().tables();
        assert_eq!(after, fresh, "재웠다 깨운 길과 처음부터 읽은 길이 다르다");
        // 미리 깨우기(wake): 재운 설정의 파일을 곧 고친다고 알리면 고치기 전에 깨고, 안 닿는 파일을 알리면 그대로 잔다. 깬 뒤의 표는 처음부터 읽은 것과 같다
        drop(live);
        let mut live = start();
        let asleep_now = live.leaves.iter().position(|l| l.asleep.is_some()).expect("재운 설정");
        let (now_sleep_file, now_other_file) = (if asleep_now == 0 { "a/use.ts" } else { "b/use.ts" }, if asleep_now == 0 { "b/use.ts" } else { "a/use.ts" });
        let before_wake = live.tables();
        live.wake(&[now_other_file.to_string()], &run).expect("미리 깨우기");
        assert!(live.leaves[asleep_now].asleep.is_some(), "닿지 않는 파일을 알렸는데 재운 설정이 깼다");
        live.wake(&[now_sleep_file.to_string()], &run).expect("미리 깨우기");
        assert!(live.leaves[asleep_now].asleep.is_none() && live.leaves[asleep_now].res.is_some(), "닿는 파일을 알렸는데 재운 설정이 안 깼다");
        assert_eq!(live.tables(), before_wake, "미리 깨운 뒤의 표가 재웠던 표와 다르다");
        // 파일이 생기면(목록이 바뀐다) 재운 설정도 깬다
        drop(live);
        let mut live = start();
        let asleep_now = live.leaves.iter().position(|l| l.asleep.is_some()).expect("재운 설정");
        put("a/new.ts", "import { helper } from './lib';\nexport const fresh = helper();\n");
        live.update(&[('A', "a/new.ts".to_string())], &files, &files, &run).expect("고침");
        assert!(live.leaves[asleep_now].asleep.is_none(), "새 파일이 재운 설정을 안 깨웠다");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 다시 내보내기(`export … from` · `export *`)는 'reexport' 줄 — 빼면 그 파일이 impact 에서 사라지고, 'use' 로 내면 쓰는 것과 섞인다.
    /// node 와 readers/ts 의 typescript 가 있어야 돈다
    #[test]
    fn ts_reader_marks_reexports() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tsre-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("폴더");
        let sources = [
            ("tsconfig.json", "{\"compilerOptions\": {}}"),
            ("core.ts", "export const a = 1;\nexport type T = number;\nexport const b = 2;\n"),
            ("named.ts", "export { a, b as c } from './core';\nexport type { T } from './core';\n"),
            ("star.ts", "export * from './core';\n"),
            ("space.ts", "export * as core from './core';\n"),
            ("user.ts", "import * as ns from './named';\nimport { a } from './star';\nimport type { T } from './core';\nexport const x: T = a + ns.c;\n"),
        ];
        for (file, text) in sources {
            std::fs::write(d.join(file), text).expect("원문");
        }
        let files: Vec<String> = sources.iter().map(|s| s.0.to_string()).collect();
        let (tables, notes) = ts_sites(&d, &ts_own(&d, &files, &node, &readers, None, &Run::default()), &node, &readers, None, &Run::default());
        let mut got: Vec<(String, String, String)> = tables.iter().flat_map(|t| t.lines()).filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            matches!(c.get(4), Some(&"use" | &"reexport")).then(|| (c[0].to_string(), c[2].to_string(), c[4].to_string()))
        }).collect();
        got.sort();
        got.dedup();
        let want = [
            ("named.ts", "core.ts", "reexport"),
            ("space.ts", "core.ts", "reexport"),
            ("star.ts", "core.ts", "reexport"),
            ("user.ts", "core.ts", "use"),
            ("user.ts", "named.ts", "use"),
        ];
        assert_eq!(got, want.map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())), "{notes:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 띄워 둔 TS 읽개는 고친 파일의 겉모습(다른 파일이 볼 수 있는 모양)이 그대로면 그 파일에 기대는 파일을 다시 묻지 않고(done 의 둘째 수 = 다시 푼 파일 수),
    /// 겉모습이 바뀌면 거꾸로 닿는 파일을 다 다시 묻는다. 어느 쪽이든 마지막 표는 처음부터 읽은 표와 바이트까지 같다. node 와 readers/ts 의 typescript 가 있어야 돈다
    #[test]
    fn ts_resident_reasks_dependents_only_when_the_shape_changes() {
        use std::io::{BufRead, Write};
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tsshape-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("폴더");
        let put = |f: &str, t: &str| std::fs::write(d.join(f), t).expect("원문");
        let lib = |v_ret: &str, v_body: &str, w_body: &str, extra: &str| {
            format!("export class Box {{\n  v(): {v_ret} {{ {v_body} }}\n  w() {{ {w_body} }}\n  both(): number {{ return this.v() as number; }}\n}}\n{extra}")
        };
        put("tsconfig.json", "{\"compilerOptions\": {}}");
        put("lib.ts", &lib("number", "return 1;", "return 2;", ""));
        put("user.ts", "import { Box } from './lib';\nexport function f(b: Box): number { return b.v() + b.w(); }\n");
        put("star.ts", "export {};\n");
        put("deep.ts", "import { f } from './user';\nexport const g = (o: { a: number }): string => o.a.toFixed() + f(null as never);\n");
        let spawn = |tag: &str| {
            let out: Vec<PathBuf> = ["syn.tsv", "eng.tsv", "notes.txt"].iter().map(|n| d.join(format!("{tag}.{n}"))).collect();
            let mut child = std::process::Command::new(&node)
                .arg(readers.join("ts/resident.mjs")).arg(&d).arg("tsconfig.json").args(&out)
                .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
                .spawn().expect("읽개");
            let mut lines = std::io::BufReader::new(child.stdout.take().unwrap());
            let mut first = String::new();
            lines.read_line(&mut first).expect("준비");
            assert!(first.starts_with("ready"), "{first}");
            (child, lines, out)
        };
        let (mut live, mut lines, live_out) = spawn("live");
        let mut change = |file: &str, text: &str| -> usize {
            put(file, text);
            writeln!(live.stdin.as_mut().unwrap(), "changed\tM:{file}").unwrap();
            let mut l = String::new();
            lines.read_line(&mut l).expect("답");
            let w: Vec<&str> = l.split_whitespace().collect();
            assert_eq!(w[0], "done", "{l}");
            w[2].parse().unwrap()
        };
        // 반환형이 적힌 함수의 몸통 · 주석 · 안 내보내는 새 선언 · 아무도 안 쓰는 이름의 내보내는 새 선언: 고친 파일 하나만(lib.ts 는 this.v() 가 있어 묻는 곳이 있다)
        assert_eq!(change("lib.ts", &lib("number", "return 3;", "return 2;", "")), 1, "반환형이 적힌 몸통");
        assert_eq!(change("lib.ts", &lib("number", "return 3;", "return 2;", "// 주석\n")), 1, "주석");
        assert_eq!(change("lib.ts", &lib("number", "return 3;", "return 2;", "function helper(n: number) { return n; }\n")), 1, "안 내보내는 새 선언");
        assert_eq!(change("lib.ts", &lib("number", "return 3;", "return 2;", "")), 1, "그 선언을 다시 지움");
        assert_eq!(change("lib.ts", &lib("number", "return 3;", "return 2;", "export function more(): void {}\n")), 1, "아무도 안 쓰는 이름의 내보내는 새 선언");
        // 모양이 바뀌는 고침 — lib 에 기대는 user · deep 까지 다시 묻는다
        assert_eq!(change("lib.ts", &lib("number", "return 3;", "return 2;", "")), 3, "내보내던 선언을 지움");
        assert_eq!(change("lib.ts", &lib("number", "return 3;", "return 'x';", "")), 3, "반환형이 없는 몸통(추론)");
        assert_eq!(change("lib.ts", &lib("string", "return 'a';", "return 'x';", "")), 3, "반환형");
        assert_eq!(change("lib.ts", &lib("string", "return 'a';", "return 'x';", "export function f(): void {}\n")), 3, "다른 파일에 이미 나오는 이름의 내보내는 새 선언");
        assert_eq!(change("lib.ts", &lib("string", "return 'a';", "return 'x';", "function v() {}\n")), 3, "옛 파일에 이미 나오는 이름을 선언하는 새 선언");
        // 그 파일을 통째로 다시 내보내는 곳(export *)이 생기면 새 이름이 어디까지 닿는지 모르니 다시 묻는다
        assert_eq!(change("star.ts", "export * from './lib';\n"), 0, "star.ts 에는 묻는 곳이 없다");
        assert_eq!(change("lib.ts", &lib("string", "return 'a';", "return 'x';", "export function other(): void {}\n")), 3, "통째로 다시 내보내는 파일이 있는 내보내는 새 선언");
        drop(live.stdin.take());
        let _ = live.wait();
        // 같음: 띄워 둔 읽개의 표 == 처음부터 읽은 표
        let (mut fresh, _l, fresh_out) = spawn("fresh");
        drop(fresh.stdin.take());
        let _ = fresh.wait();
        for (a, b) in live_out.iter().zip(&fresh_out) {
            assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap(), "{} ≠ {}", a.display(), b.display());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 띄워 둔 TS 읽개에서 늦게 불러오는 화면을 더하고 · 지우고 · 없던 파일을 만들고 · 불러온 쪽의 default 이름을 바꿔도 처음부터 읽은 표와 바이트까지 같다.
    /// 없는 파일로 가는 줄은 없다 — 그 파일이 생기면 선이 생기고 지우면 사라진다. node 와 readers/ts 의 typescript 가 있어야 돈다
    #[test]
    fn ts_resident_follows_lazy_loads_like_a_fresh_read() {
        use std::io::{BufRead, Write};
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tslazy-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("폴더");
        let put = |f: &str, t: &str| std::fs::write(d.join(f), t).expect("원문");
        const HOME: &str = "export const Home = lazy(() => import('./Home'));\n";
        const ABOUT: &str = "export const About = lazy(() => import('./About'));\n";
        const GONE: &str = "export const Gone = lazy(() => import('./Gone'));\n";
        const TYPE: &str = "export type Seen = typeof import('./About');\n";
        put("tsconfig.json", "{\"compilerOptions\": {}}");
        put("routes.ts", &format!("{HOME}{GONE}{TYPE}"));
        put("Home.ts", "export default function Home() {}\n");
        put("About.ts", "export default function About() {}\n");
        let spawn = |tag: &str| {
            let out: Vec<PathBuf> = ["syn.tsv", "eng.tsv", "notes.txt"].iter().map(|n| d.join(format!("{tag}.{n}"))).collect();
            let mut child = std::process::Command::new(&node)
                .arg(readers.join("ts/resident.mjs")).arg(&d).arg("tsconfig.json").args(&out)
                .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
                .spawn().expect("읽개");
            let mut lines = std::io::BufReader::new(child.stdout.take().unwrap());
            let mut first = String::new();
            lines.read_line(&mut first).expect("준비");
            assert!(first.starts_with("ready"), "{first}");
            (child, lines, out)
        };
        // 풀리지 않는 상대 경로는 적은 그대로 줄이 나오고 지도 만들기(refgraph::sites)가 있는 파일만 잇는다 — 여기서도 있는 파일만 본다
        let rows = |out: &[PathBuf]| -> Vec<String> {
            std::fs::read_to_string(&out[0]).unwrap().lines().filter_map(|l| {
                let c: Vec<&str> = l.split('\t').collect();
                (c[4] == "import" && d.join(c[2]).is_file()).then(|| format!("{}:{} {} {}", c[0], c[1], c[2], c[3]))
            }).collect()
        };
        let (mut live, mut lines, live_out) = spawn("live");
        assert_eq!(rows(&live_out), ["routes.ts:1 Home.ts Home"], "처음 — 없는 파일 · 타입만 가져온 것은 선이 아니다");
        let steps: [(&str, &str, Option<String>, &[&str]); 7] = [
            ("M", "routes.ts", Some(format!("{HOME}{GONE}{TYPE}{ABOUT}")), &["routes.ts:1 Home.ts Home", "routes.ts:4 About.ts About"]), // 더함
            ("M", "About.ts", Some("export default function AboutPage() {}\n".into()), &["routes.ts:1 Home.ts Home", "routes.ts:4 About.ts AboutPage"]), // 고치지 않은 routes.ts 의 이름 칸이 바뀐다
            ("A", "Gone.ts", Some("export default function Gone() {}\n".into()), &["routes.ts:1 Home.ts Home", "routes.ts:2 Gone.ts Gone", "routes.ts:4 About.ts AboutPage"]),
            ("D", "Gone.ts", None, &["routes.ts:1 Home.ts Home", "routes.ts:4 About.ts AboutPage"]),
            ("M", "routes.ts", Some(format!("{ABOUT}{GONE}{TYPE}")), &["routes.ts:1 About.ts AboutPage"]), // 지움
            ("M", "routes.ts", Some(format!("import About from './About';\nAbout();\n{TYPE}")), &[]), // 정적 가져오기로 바꿈 — 선은 부름 줄이 낸다
            ("M", "routes.ts", Some(format!("{TYPE}export function later() {{ return require('./Home').default; }}\n")), &["routes.ts:2 Home.ts Home"]),
        ];
        for (k, (how, file, text, want)) in steps.iter().enumerate() {
            match text {
                Some(t) => put(file, t),
                None => std::fs::remove_file(d.join(file)).expect("지움"),
            }
            writeln!(live.stdin.as_mut().unwrap(), "changed\t{how}:{file}").unwrap();
            let mut l = String::new();
            lines.read_line(&mut l).expect("답");
            assert!(l.starts_with("done"), "{l}");
            assert_eq!(rows(&live_out), *want, "{k}: {how}:{file}");
            let (mut fresh, _l, fresh_out) = spawn("fresh");
            drop(fresh.stdin.take());
            let _ = fresh.wait();
            for (a, b) in live_out.iter().zip(&fresh_out) {
                assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap(), "{k}: {} ≠ {}", a.display(), b.display());
            }
        }
        drop(live.stdin.take());
        let _ = live.wait();
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 설정이 담지 않는 파일(문법 읽개나 다른 설정이 읽는 것)에서 가져온 이름도 그 선언까지 부름을 잇는다 — 그 파일의 줄은 내지 않고, 선언만 있는 .d.mts 로는 잇지 않는다.
    /// 그 파일이 고쳐지고 · 없어지고 · 다른 확장자로 생겨도 띄워 둔 읽개의 표는 처음부터 읽은 표와 바이트까지 같다.
    #[test]
    fn ts_reader_follows_names_into_files_no_config_holds() {
        use std::io::{BufRead, Write};
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tsside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for sub in ["app", "lib"] {
            std::fs::create_dir_all(d.join(sub)).expect("폴더");
        }
        let put = |f: &str, t: &str| std::fs::write(d.join(f), t).expect("원문");
        put("tsconfig.json", "{\"include\": [\"app\"]}");
        put("app/a.ts", "import { help, late } from '../lib';\nimport { told } from '../lib/only.mjs';\nexport function a() { help(); late(); told(); }\n");
        put("lib/index.ts", "import { inner } from './help';\nexport * from './help';\nexport { late } from './late';\ninner();\n");
        put("lib/help.ts", "export function help() {}\nexport function inner() {}\n");
        put("lib/only.mjs", "export function told() {}\n");
        put("lib/only.d.mts", "export declare function told(): void;\n");
        let spawn = |tag: &str| {
            let out: Vec<PathBuf> = ["syn.tsv", "eng.tsv", "notes.txt", "reach.txt"].iter().map(|n| d.join(format!("{tag}.{n}"))).collect();
            let mut child = std::process::Command::new(&node)
                .arg(readers.join("ts/resident.mjs")).arg(&d).arg("tsconfig.json").args(&out)
                .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
                .spawn().expect("읽개");
            let mut lines = std::io::BufReader::new(child.stdout.take().unwrap());
            let mut first = String::new();
            lines.read_line(&mut first).expect("준비");
            assert!(first.starts_with("ready"), "{first}");
            (child, lines, out)
        };
        let calls = |out: &[PathBuf]| -> Vec<String> {
            let text = std::fs::read_to_string(&out[0]).unwrap();
            assert!(!text.lines().any(|l| l.starts_with("lib/")), "담지 않는 파일의 줄을 냈다: {text}");
            text.lines().filter(|l| l.ends_with("\tcall")).map(|l| l.split('\t').skip(2).take(2).collect::<Vec<_>>().join(" ")).collect()
        };
        let (mut live, mut lines, live_out) = spawn("live");
        assert_eq!(calls(&live_out), ["lib/help.ts help"]);
        let reach = std::fs::read_to_string(&live_out[3]).unwrap();
        assert!(["lib/index.ts", "lib/help.ts"].iter().all(|f| reach.lines().any(|l| l == *f)), "재운 읽개를 깨울 파일에 들어야 한다: {reach}");
        let steps: [(&str, &str, Option<&str>, &[&str]); 7] = [
            ("A", "lib/late.ts", Some("export function late() {}\n"), &["lib/help.ts help", "lib/late.ts late"]),
            ("M", "lib/help.ts", Some("function other() {}\nexport { other as help };\nexport function inner() {}\n"), &["lib/help.ts other", "lib/late.ts late"]),
            ("D", "lib/help.ts", None, &["lib/late.ts late"]),
            ("A", "lib/help.js", Some("export function help() {}\n"), &["lib/help.js help", "lib/late.ts late"]), // 다른 확장자로 돌아왔다
            ("D", "lib/index.ts", None, &[]),
            ("A", "lib/index.js", Some("export { help } from './help';\n"), &["lib/help.js help"]),
            ("A", "lib/help.ts", Some("export function help() {}\n"), &["lib/help.ts help"]), // 앞서는 확장자가 옆에 생겼다
        ];
        for (k, (how, file, text, want)) in steps.iter().enumerate() {
            match text {
                Some(t) => put(file, t),
                None => std::fs::remove_file(d.join(file)).expect("지움"),
            }
            writeln!(live.stdin.as_mut().unwrap(), "changed\t{how}:{file}").unwrap();
            let mut l = String::new();
            lines.read_line(&mut l).expect("답");
            assert!(l.starts_with("done"), "{l}");
            assert_eq!(calls(&live_out), *want, "{k}: {how}:{file}");
            let (mut fresh, _l, fresh_out) = spawn("fresh");
            drop(fresh.stdin.take());
            let _ = fresh.wait();
            for (a, b) in live_out.iter().zip(&fresh_out).take(3) {
                assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap(), "{k}: {} ≠ {}", a.display(), b.display());
            }
        }
        drop(live.stdin.take());
        let _ = live.wait();
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 맨 위 선언의 이름만 바꾼 고침은 그 이름이 글자로 나오는 파일만 다시 묻는다(done 의 둘째 수 = 다시 푼 파일 수). 그 이름이 밖 모양에 끼는 파일은 그 파일에 닿는 파일도 묻고,
    /// 이름이 고친 파일의 다른 모양에도 끼면(모르면) 옛날처럼 거꾸로 닿는 파일을 다 묻는다. 어느 쪽이든 마지막 표는 처음부터 읽은 표와 바이트까지 같다.
    #[test]
    fn ts_resident_reasks_only_files_that_name_a_renamed_declaration() {
        use std::io::{BufRead, Write};
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tsrename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("폴더");
        let put = |f: &str, t: &str| std::fs::write(d.join(f), t).expect("원문");
        let lib = |pick: &str, boxed: &str| format!("export class {boxed} {{\n  v(): number {{ return 1; }}\n}}\nexport function {pick}(b: {boxed}): number {{ return b.v(); }}\n");
        put("tsconfig.json", "{\"compilerOptions\": {}}");
        put("lib.ts", &lib("pick", "Box"));
        // 이름을 안 쓰는 파일 · 몸통에서만 쓰는 파일(그 파일에 닿는 above 는 안 묻는다) · 밖 모양에서 쓰는 파일(그 파일에 닿는 deep 도 묻는다)
        put("user.ts", "import { Box } from './lib';\nexport function f(b: Box): number { return b.v(); }\n");
        put("calls.ts", "import { pick, Box } from './lib';\nexport function h(b: Box): number { return pick(b) + b.v(); }\n");
        put("above.ts", "import { h } from './calls';\nexport function k(o: { a: number }): string { return o.a.toFixed() + h(null as never); }\n");
        put("shape.ts", "import { pick, Box } from './lib';\nexport const v = pick(new Box());\nexport function m(b: Box): number { return b.v(); }\n");
        put("deep.ts", "import { v } from './shape';\nexport const d = (o: { a: number }): string => o.a.toFixed() + String(v);\n");
        // 이름을 그대로 다시 내보내는 파일(barrel): 그 이름을 쓰는 쪽만 묻고, 이름을 안 쓰는 쪽(viaBox)은 안 묻는다. 형이 적힌 변수의 초기값에서만 쓰면 그 파일에 닿는 파일은 안 묻는다(annoUser)
        put("barrel.ts", "export { pick } from './lib';\nexport { Box } from './lib';\n");
        put("viaPick.ts", "import { pick, Box } from './barrel';\nexport function p(b: Box): number { return pick(b) + b.v(); }\n");
        put("viaBox.ts", "import { Box } from './barrel';\nexport function q(b: Box): number { return b.v(); }\n");
        put("anno.ts", "import { pick, Box } from './lib';\nexport const w: number = pick(new Box());\nexport function r(o: { a: number }): string { return o.a.toFixed(); }\n");
        put("annoUser.ts", "import { w } from './anno';\nexport function s(o: { a: number }): string { return o.a.toFixed() + String(w); }\n");
        let spawn = |tag: &str| {
            let out: Vec<PathBuf> = ["syn.tsv", "eng.tsv", "notes.txt"].iter().map(|n| d.join(format!("{tag}.{n}"))).collect();
            let mut child = std::process::Command::new(&node)
                .arg(readers.join("ts/resident.mjs")).arg(&d).arg("tsconfig.json").args(&out)
                .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
                .spawn().expect("읽개");
            let mut lines = std::io::BufReader::new(child.stdout.take().unwrap());
            let mut first = String::new();
            lines.read_line(&mut first).expect("준비");
            assert!(first.starts_with("ready"), "{first}");
            (child, lines, out)
        };
        let (mut live, mut lines, live_out) = spawn("live");
        let mut change = |file: &str, text: &str| -> usize {
            put(file, text);
            writeln!(live.stdin.as_mut().unwrap(), "changed\tM:{file}").unwrap();
            let mut l = String::new();
            lines.read_line(&mut l).expect("답");
            let w: Vec<&str> = l.split_whitespace().collect();
            assert_eq!(w[0], "done", "{l}");
            w[2].parse().unwrap()
        };
        // 함수 이름 pick → pickRenamed: lib · calls(몸통에서 씀) · shape(밖 모양에서 씀) · deep(shape 에 닿음) · viaPick(barrel 로 씀) · anno(초기값에서만 씀).
        // user · above · viaBox · annoUser 는 안 묻는다(barrel · 형이 적힌 변수 때문에 번지지 않는다)
        assert_eq!(change("lib.ts", &lib("pickRenamed", "Box")), 6, "이름을 쓰는 파일과 밖 모양에 끼는 파일에 닿는 파일만");
        assert_eq!(change("lib.ts", &lib("pick", "Box")), 6, "되돌리기");
        // 클래스 이름 Box → Boxed: pick 의 서명에도 Box 가 있어 어디까지 닿는지 모른다 — 옛날처럼 거꾸로 닿는 파일을 다 묻는다(lib · user · calls · above · shape · deep · viaPick · viaBox · anno · annoUser)
        assert_eq!(change("lib.ts", &lib("pick", "Boxed")), 10, "다른 모양에도 끼는 이름");
        assert_eq!(change("lib.ts", &lib("pick", "Box")), 10, "되돌리기");
        // 새 이름이 다른 파일에 이미 있는 이름(calls 가 h 를 선언한다)이어도 그 이름을 쓰는 파일은 묻고, 그 이름이 calls 의 밖 모양에 끼므로 above 도 묻는다 — user · viaBox · annoUser 는 두 이름 다 안 쓴다
        assert_eq!(change("lib.ts", &lib("h", "Box")), 7, "다른 파일에 이미 있는 이름으로 바꿈 — lib · calls · above · shape · deep · viaPick · anno");
        assert_eq!(change("lib.ts", &lib("pick", "Box")), 7, "되돌리기");
        drop(live.stdin.take());
        let _ = live.wait();
        // 같음: 띄워 둔 읽개의 표 == 처음부터 읽은 표
        let (mut fresh, _l, fresh_out) = spawn("fresh");
        drop(fresh.stdin.take());
        let _ = fresh.wait();
        for (a, b) in live_out.iter().zip(&fresh_out) {
            assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap(), "{} ≠ {}", a.display(), b.display());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// TS 모듈로 풀리지 않는 상대 경로(그림 · 스타일 · 문서)는 적은 경로 그대로 'import' 줄로 낸다 — 그 파일이 지도에 있으면 지도 만들기가 잇는다.
    /// 타입만 가져온 것(typeof import('./Seen.vue'))은 TS 파일일 때처럼 'use' 줄이다(선이 아니라 파일 사이 쓰임).
    /// TS 로 풀리는 것 · 꾸러미 이름은 내지 않는다. node 와 readers/ts 의 typescript 가 있어야 돈다
    #[test]
    fn ts_reader_marks_path_imports_of_other_files() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tspath-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("web")).expect("폴더");
        let sources = [
            ("tsconfig.json", "{\"compilerOptions\": {}}"),
            ("web/a.ts", "import './s.scss';\nimport logo from './logo.svg';\nimport guide from '../docs/guide.md';\nexport { default as v } from './v.svg';\nimport { b } from './b';\nimport React from 'react';\nb();\n"),
            // 가져오기 선언이 없는 파일의 require · import()
            ("web/lazy.ts", "export const r = require('./r.png');\nexport const page = () => import('./Page.vue');\nexport type Seen = typeof import('./Seen.vue');\nimport type Kind from './Kind.vue';\nexport type { Row } from './Row.vue';\n"),
            ("web/b.ts", "export function b() {}\n"),
        ];
        for (file, text) in sources {
            std::fs::write(d.join(file), text).expect("원문");
        }
        let files: Vec<String> = sources.iter().map(|s| s.0.to_string()).collect();
        let (tables, notes) = ts_sites(&d, &ts_own(&d, &files, &node, &readers, None, &Run::default()), &node, &readers, None, &Run::default());
        let mut got: Vec<(String, String, String, String)> = tables.iter().flat_map(|t| t.lines()).filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            (c.get(4) == Some(&"import")).then(|| (c[0].to_string(), c[1].to_string(), c[2].to_string(), c[3].to_string()))
        }).collect();
        got.sort();
        let want = [
            ("web/a.ts", "1", "web/s.scss", ""),
            ("web/a.ts", "2", "web/logo.svg", ""),
            ("web/a.ts", "3", "docs/guide.md", ""),
            ("web/a.ts", "4", "web/v.svg", ""),
            ("web/lazy.ts", "1", "web/r.png", ""),
            ("web/lazy.ts", "2", "web/Page.vue", ""),
        ];
        assert_eq!(got, want.map(|(a, b, c, d)| (a.to_string(), b.to_string(), c.to_string(), d.to_string())), "{notes:?}");
        // 타입만 가져온 것은 불러오지 않는다 — 지도 선(import)이 아니라 쓰임(use)이다
        for (line, file) in [(3, "Seen"), (4, "Kind"), (5, "Row")] {
            assert!(tables.iter().any(|t| t.lines().any(|l| l == format!("web/lazy.ts\t{line}\tweb/{file}.vue\t*\tuse"))), "{file}: {tables:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 늦게 불러오는 꼴들 — 한 줄에 하나씩(아래 시험이 줄 번호로 본다)
    const LAZY_LOADS: &str = "\
export const page = () => import('./Page');
export const cfg = require('./cfg');
import eq = require('./eq');
export type T = typeof import('./t') | import('./t').T;
export const far = () => import(/* webpackChunkName: \"far\" */ '#app/far');
export const pkg = [require('react'), import('@scope/pkg'), import('@/theme.css'), require(`node:fs`)];
export const a = () => import('./cfg').then((m) => m.run);
export const b = () => import('./cfg').then((m) => ({ default: m.stop }));
export const c = () => import('./cfg').then(({ run }) => run());
export async function d() { const { run: go } = await import('./cfg'); go(); return (await import('./cfg')).run; }
export async function e() { const { run, stop } = await import('./cfg'); run(); stop(); }
export async function f() { const m = await import(`./cfg`); return m; }
export const g = () => import('./bare');
export const h = () => { return import('./again'); };
export function i() { return require('./cfg').run; }
export function j(require: (s: string) => unknown) { return require('./cfg'); }
export const k = async () => { const m: typeof import('./t') = await import('./t'); return m; };
export const l = [() => import('#app/Home.vue'), () => import('app-theme.css')];
";

    /// 실행 때 불러오는 import() · 함수 안 require() 는 그 파일로 가는 'import' 줄(지도 선)이고, 이름 칸은 글에 보이는 이름 하나(모듈을 그대로 넘기면 default 의 선언 이름)다.
    /// 맨 위 require() · `import x = require()` 는 정적 가져오기와, `typeof import()` 는 타입만 가져온 것과 같은 'use' 줄이다(부름 줄은 없다).
    /// 계산한 경로 · 풀리지 않는 별칭이 있으면 구멍 줄을 낸다 — "used by 0" 을 단정하지 않게
    #[test]
    fn ts_reader_links_lazy_loads_and_says_what_it_cannot_follow() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tslazy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("web")).expect("폴더");
        let sources = [
            ("tsconfig.json", "{\"compilerOptions\": {\"paths\": {\"#app/*\": [\"./web/*\"], \"app-*\": [\"./web/*\"], \"two/*\": [\"./web/*\", \"./gen/*\"]}}}"),
            ("web/load.ts", LAZY_LOADS),
            ("web/Page.tsx", "export default function Page() { return null; }\n"),
            ("web/cfg.ts", "export const port = 1;\nexport function run() {}\nexport function stop() {}\n"),
            ("web/eq.ts", "export = 1;\n"),
            ("web/t.ts", "export const t = 1;\nexport type T = number;\n"),
            ("web/far.ts", "const far = () => 1;\nexport default far;\n"),
            ("web/bare.ts", "export default () => 1;\n"),
            ("web/again.ts", "export { run } from './cfg';\nexport { default } from './Page';\n"),
        ];
        for (file, text) in sources {
            std::fs::write(d.join(file), text).expect("원문");
        }
        let mut files: Vec<String> = sources.iter().map(|s| s.0.to_string()).collect();
        let (tables, notes) = ts_sites(&d, &ts_own(&d, &files, &node, &readers, None, &Run::default()), &node, &readers, None, &Run::default());
        let mut got: Vec<(u32, String, String, String)> = tables.iter().flat_map(|t| t.lines()).filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            (c.first() == Some(&"web/load.ts") && c[4] != "call" && c[4] != "recv").then(|| (c[1].parse().unwrap(), c[2].to_string(), c[3].to_string(), c[4].to_string()))
        }).collect();
        got.sort();
        got.dedup();
        let want = [
            (1, "web/Page.tsx", "Page", "import"), // 그대로 돌려줌 → default 의 선언
            (2, "web/cfg.ts", "*", "use"),         // 맨 위 require
            (3, "web/eq.ts", "*", "use"),
            (4, "web/t.ts", "*", "use"), // 타입
            (5, "web/far.ts", "far", "import"),
            (7, "web/cfg.ts", "run", "import"),
            (8, "web/cfg.ts", "stop", "import"),
            (9, "web/cfg.ts", "run", "import"),
            (10, "web/cfg.ts", "run", "import"),
            (11, "web/cfg.ts", "", "import"), // 이름 둘 — 파일로
            (12, "web/cfg.ts", "", "import"), // 모듈째 쥠
            (13, "web/bare.ts", "", "import"), // 이름 없는 default
            (14, "web/again.ts", "", "import"), // 불러온 파일은 다시 내보내기만 한다 — 선은 불러온 파일로
            (15, "web/cfg.ts", "run", "import"), // 함수 안 require
            (16, "web/cfg.ts", "*", "use"), // 매개변수 require 는 이 함수가 받은 것이다
            (17, "web/t.ts", "", "import"), // 같은 줄에서 타입으로도 쓰고 불러오기도 한다
            (17, "web/t.ts", "*", "use"),
            (18, "web/Home.vue", "", "import"), // 별칭으로 적은 화면 파일(TS 가 못 읽는 확장자)
            (18, "web/theme.css", "", "import"),
        ];
        assert_eq!(got, want.map(|(line, to, name, kind)| (line, to.to_string(), name.to_string(), kind.to_string())), "{notes:?}");
        let blind = |notes: &[String]| notes.iter().filter(|n| n.starts_with("gap ts: ") && n.contains(crate::build::BLIND_LOADS)).count();
        assert_eq!(blind(&notes), 0, "다 따라간 저장소 · 꾸러미 · 스타일에는 말이 없다: {notes:?}");
        // 못 따라가는 꼴 하나씩
        files.push("web/blind.ts".into());
        for form in [
            "export const f = (n: string) => import(`./pages/${n}`);",
            "export const g = (n: string) => require(n);",
            "export const h = (n: string) => import('./pages/' + n);",
            "import x from '@/gone';\nx();",
            "export * from '~/gone';",
            "export const i = () => import('#app/gone');",
            "export const j = () => import('app-gone');",
            "export const k = import.meta.glob('./pages/*.ts');",
            "export const l = require.context('./pages', true);",
            "export const m = () => import('two/Home.vue');", // 과녁이 둘인 별칭 — 어느 쪽인지 모른다
            "import y from '#app/Home.vue';\ny;", // 정적 가져오기는 예전대로
        ] {
            std::fs::write(d.join("web/blind.ts"), form).expect("원문");
            let (_, notes) = ts_sites(&d, &ts_own(&d, &files, &node, &readers, None, &Run::default()), &node, &readers, None, &Run::default());
            assert_eq!(blind(&notes), 1, "{form}: {notes:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// `export *` 가 서로 도는 배럴 — 조회 하나에서 (파일, 이름)을 한 번만 열지 않으면 갈래 수의 거듭제곱만큼 걸어 지도가 안 만들어진다.
    /// 두 배럴이 다르게 내는 이름(dup)은 어느 쪽에도 잇지 않는다
    #[test]
    fn ts_reader_ends_on_export_star_cycles() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-tscycle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("폴더");
        let mut sources: Vec<(String, String)> = vec![("tsconfig.json".into(), "{\"compilerOptions\": {}}".into())];
        sources.push(("index.ts".into(), (1..=8).map(|i| format!("export * from './m{i}';\n")).collect()));
        for i in 1..=8 {
            let own = match i {
                6 | 7 => "export function dup() {}\n",
                8 => "export function here() {}\ninterface Foo {}\nexport { Foo };\n",
                _ => "",
            };
            sources.push((format!("m{i}.ts"), format!("export * from './index';\n{own}")));
        }
        sources.push(("user.ts".into(), "import type { Foo } from './index';\nimport { here, dup, Nope } from './index';\nexport const x: Foo = {};\nhere();\ndup();\nNope();\n".into()));
        for (file, text) in &sources {
            std::fs::write(d.join(file), text).expect("원문");
        }
        let files: Vec<String> = sources.iter().map(|s| s.0.clone()).collect();
        let (tables, notes) = ts_sites(&d, &ts_own(&d, &files, &node, &readers, None, &Run::default()), &node, &readers, None, &Run::default());
        let rows: Vec<Vec<&str>> = tables.iter().flat_map(|t| t.lines()).map(|l| l.split('\t').collect()).collect();
        let calls: Vec<(&str, &str, &str)> = rows.iter().filter(|c| c.get(4) == Some(&"call")).map(|c| (c[0], c[2], c[3])).collect();
        assert_eq!(calls, [("user.ts", "m8.ts", "here")], "{notes:?}");
        let mut used: Vec<&str> = rows.iter().filter(|c| c.get(4) == Some(&"use")).map(|c| c[2]).collect();
        used.sort();
        used.dedup();
        assert_eq!(used, ["index.ts", "m8.ts"], "{notes:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 설정의 extends · files 와 가져오기는 저장소 밖의 파일이나 끝없는 장치를 적을 수 있다 — 밖을 거쳐야만 풀리는 부름 둘(별칭 `b()` · 밖의 함수가 돌려준 값의 `make().go()`)이 풀리지 않아야 한다.
    #[test]
    fn ts_reader_reads_only_inside_the_project() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = crate::gate::testkit::temp("ts-inside");
        let root = d.join("proj");
        std::fs::create_dir_all(root.join("src")).unwrap();
        let put = |f: &str, t: &str| std::fs::write(d.join(f), t).unwrap();
        put("base.json", "{\"compilerOptions\": {\"paths\": {\"@/*\": [\"./proj/src/*\"]}}}");
        put("outside.ts", "import { B } from './proj/src/b';\nexport function make(): B { return new B(); }\n");
        put("proj/src/b.ts", "export class B { go() {} }\nexport function b() {}\n");
        put("proj/src/a.ts", "import { make } from '../../outside';\nimport { b } from '@/b';\nimport { B } from './b';\nmake().go();\nb();\nnew B().go();\n");
        put("proj/tsconfig.json", "{\"extends\": \"../base.json\", \"files\": [\"src/a.ts\", \"src/b.ts\", \"../outside.ts\"]}");
        let files: Vec<String> = ["src/a.ts", "src/b.ts", "tsconfig.json"].map(String::from).into();
        let run = Run { deadline: Some(Instant::now() + Duration::from_secs(60)), mem_mb: Some(1500), ..Run::default() };
        let calls = |tables: &[String]| {
            let mut got: Vec<String> = tables.iter().flat_map(|t| t.lines()).map(|l| l.split('\t').collect::<Vec<_>>()).filter(|c| c.get(4) == Some(&"call")).map(|c| format!("{} {}", c[1], c[3])).collect();
            got.sort();
            got
        };
        let own = ts_own(&root, &files, &node, &readers, Some(&root), &run);
        let (tables, notes) = ts_sites(&root, &own, &node, &readers, Some(&root), &run);
        assert_eq!(calls(&tables), ["6 B", "6 go"], "{notes:?}");
        assert!(notes.iter().any(|n| n.starts_with("gap ts: ") && n.contains("outside the project")), "{notes:?}");
        let live = TsResident::start(&root, &own, &node, &readers, Some(&root), &run).unwrap().unwrap();
        assert_eq!(calls(&live.tables().0), ["6 B", "6 go"]);
        // 끝없는 장치와 아주 큰 파일
        std::os::unix::fs::symlink("/dev/zero", root.join("zero.json")).unwrap();
        put("proj/src/huge.ts", "import { B } from './b';\nnew B().go();\n");
        std::fs::File::options().write(true).open(root.join("src/huge.ts")).unwrap().set_len((64 << 20) + 1).unwrap();
        put("proj/tsconfig.json", "{\"extends\": \"./zero.json\", \"files\": [\"src/a.ts\", \"src/b.ts\", \"src/huge.ts\"]}");
        let files: Vec<String> = files.into_iter().chain(["src/huge.ts".to_string()]).collect();
        let own = ts_own(&root, &files, &node, &readers, Some(&root), &run);
        let (tables, notes) = ts_sites(&root, &own, &node, &readers, Some(&root), &run);
        assert_eq!(calls(&tables), ["6 B", "6 go"], "{notes:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// PATH 의 python3 가 낡아도 더 새 python3.N 이 있으면 그것으로 읽는다(새 문법 파일의 선이 비지 않게). 실제로 도는 것만 고르고, ok 가 아닌 것은 안 쓴다.
    #[test]
    fn newest_python_on_path_reads_the_project() {
        let d = std::env::temp_dir().join(format!("code-lanes-newpy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        // 가짜 실행 파일은 sh 자식이 쓴다(ETXTBSY)
        let fake = |rel: &str, body: &str| {
            let p = d.join(rel);
            std::fs::create_dir_all(p.parent().expect("윗 폴더")).expect("폴더");
            let wrote = Command::new("sh").arg("-c").arg("printf '%s' \"$2\" > \"$1\" && chmod 755 \"$1\"").arg("sh").arg(&p).arg(body).status().expect("sh");
            assert!(wrote.success());
        };
        let says = |v: &str| format!("#!/bin/sh\necho {v}\n");
        fake("old/python3", &says("3 9"));
        fake("old/python3.9", &says("3 9"));
        fake("more/python3.11", &says("3 11"));
        fake("more/python3.13", "#!/bin/sh\necho 'python3.13: command not found' >&2\nexit 127\n"); // 고르지 않은 판의 pyenv 자리표
        fake("more/python3.12-config", &says("3 12"));
        fake("more/python3.14t", &says("3 14"));
        fake("proj/python3.15", &says("3 15"));
        fake("new/python3", &says("3 14"));
        fake("broken/python3.13", "#!/bin/sh\nexit 1\n");
        let path = |dirs: &[&str]| std::env::join_paths(dirs.iter().map(|x| d.join(x))).expect("PATH");
        // 명령줄 build 는 프로젝트 안의 도구도 받지만(ok 가 모두 참), 새로 더 찾는 python3.N 은 그때도 프로젝트 안의 것을 쓰지 않는다
        let (root, any) = (d.join("proj"), |_: &Path| true);
        assert_eq!(newest_python(&path(&["old", "more", "proj"]), &root, &any), Ok(d.join("more/python3.11")));
        assert_eq!(newest_python(&path(&["new", "more"]), &root, &any), Ok(d.join("new/python3")), "python3 가 이미 가장 새 것");
        assert_eq!(newest_python(&path(&["more"]), &root, &any), Ok(d.join("more/python3.11")), "python3 라는 이름이 없어도 찾는다");
        assert_eq!(newest_python(&path(&["old", "broken"]), &root, &any), Ok(d.join("old/python3")), "새 것이 안 돌면 python3 그대로");
        assert_eq!(newest_python(&path(&["old", "more"]), &root, &|p: &Path| !p.ends_with("python3.11")), Ok(d.join("old/python3")), "ok 가 아닌 것은 안 쓴다");
        assert_eq!(newest_python(&path(&["nowhere"]), &root, &any), Err(None));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 같은 Python 에 판을 두 번 묻지 않는다 — 고침마다 도구를 찾을 때 프로세스를 띄우지 않게. 파일이 바뀌면(새 판을 깔면) 다시 묻는다.
    #[test]
    fn python_minor_is_asked_once_per_executable() {
        let d = std::env::temp_dir().join(format!("code-lanes-minor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("폴더");
        let (py, count) = (d.join("python3.12"), d.join("count"));
        // 가짜 실행 파일은 sh 자식이 쓴다(ETXTBSY) — 물릴 때마다 count 에 한 줄을 더한다
        let fake = |version: &str| {
            let body = format!("#!/bin/sh\necho x >> '{}'\necho {version}\n", count.display());
            let wrote = Command::new("sh").arg("-c").arg("printf '%s' \"$2\" > \"$1\" && chmod 755 \"$1\"").arg("sh").arg(&py).arg(&body).status().expect("sh");
            assert!(wrote.success());
        };
        let asked = || std::fs::read_to_string(&count).map_or(0, |t| t.lines().count());
        fake("3 12");
        assert_eq!(python_minor(&py, &d), Some(12));
        assert_eq!(python_minor(&py, &d), Some(12));
        assert_eq!(python_minor(&py, &d), Some(12));
        assert_eq!(asked(), 1, "같은 파일에는 한 번만 묻는다");
        std::fs::remove_file(&py).expect("지우기");
        fake("3 13"); // 새 판을 깔았다 — 같은 이름 · 다른 파일
        assert_eq!(python_minor(&py, &d), Some(13), "파일이 바뀌면 다시 묻는다");
        assert_eq!(asked(), 2);
        std::fs::remove_file(&py).expect("지우기");
        assert_eq!(python_minor(&py, &d), None, "파일이 없으면 모른다");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 한 프로세스(데몬)가 두 프로젝트를 함께 읽어도 임시 파일이 겹치지 않는다 — 가짜 읽개가 받은 경로를 적어 둔다.
    #[test]
    fn two_builds_in_one_process_do_not_collide() {
        let d = std::env::temp_dir().join(format!("code-lanes-collide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let root = d.join("src");
        std::fs::create_dir_all(&root).expect("폴더");
        let fake = d.join("fake-tsread");
        // sites · serve <뿌리> --files <목록> --emit <낼 목록> --paths <있는 파일> --out <표>. 가짜 실행 파일은 sh 자식이 쓴다(ETXTBSY)
        let script = "#!/bin/sh\ncmd=$1; root=$2\nwhile [ $# -gt 0 ]; do case $1 in --emit) emit=$2;; --paths) paths=$2;; --out) out=$2;; esac; shift; done\necho \"$emit $paths $out\" >> \"$root.record\"\nif [ \"$cmd\" = serve ]; then echo ready 0; exec cat > /dev/null; fi\ncat \"$emit\" > \"$out\"\n";
        let wrote = Command::new("sh").arg("-c").arg("printf '%s' \"$2\" > \"$1\" && chmod 755 \"$1\"").arg("sh").arg(&fake).arg(script).status().expect("sh");
        assert!(wrote.success());
        // (줄 낼 목록, 있는 파일 목록, 표) — 읽개 하나가 받은 경로
        let record = || -> Vec<Vec<String>> {
            std::fs::read_to_string(d.join("src.record")).unwrap_or_default().lines().map(|l| l.split(' ').map(String::from).collect()).collect()
        };
        let apart = |a: &[String], b: &[String]| a.len() == 3 && b.len() == 3 && a.iter().zip(b).all(|(x, y)| x != y);
        let (one, two) = std::thread::scope(|s| {
            let one = s.spawn(|| tree_sites(&root, &["one.rb"], &["one.rb"], &[], &fake, &Run::default()));
            let two = s.spawn(|| tree_sites(&root, &["two.rb"], &["two.rb"], &[], &fake, &Run::default()));
            (one.join().expect("실"), two.join().expect("실"))
        });
        let got = record();
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(apart(&got[0], &got[1]), "한 번 돌리는 읽개의 경로가 겹침: {got:?}");
        assert_eq!((one, two), ((vec!["one.rb".to_string()], Vec::new()), (vec!["two.rb".to_string()], Vec::new())));
        // 띄워 두는 읽개(데몬의 감시)도
        let first = TreeResident::start(&root, &["one.rb"], &["one.rb"], &[], &fake, &Run::default()).expect("띄우기");
        let second = TreeResident::start(&root, &["two.rb"], &["two.rb"], &[], &fake, &Run::default()).expect("띄우기");
        let got = record();
        assert!(apart(&got[2], &got[3]), "띄워 둔 읽개의 경로가 겹침: {got:?}");
        drop((first, second));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 문법 읽개 흉내 — root/full 을 --out 에 쓰고 root/ready 를 낸 뒤, n 번째 바뀜 줄마다 root/out-n 은 --out 에, root/delta-n 은 --delta 에 베낀다
    const DELTA_READER: &str = r#"#!/bin/sh
root=$2
echo "$@" > "$root/args"
while [ $# -gt 0 ]; do case $1 in --out) out=$2;; --delta) delta=$2;; esac; shift; done
cat "$root/full" > "$out"
[ -n "$delta" ] && : > "$delta.tmp"
cat "$root/ready"
n=0
while read -r line; do
  n=$((n+1))
  [ -f "$root/out-$n" ] && cat "$root/out-$n" > "$out"
  [ -n "$delta" ] && [ -f "$root/delta-$n" ] && cat "$root/delta-$n" > "$delta"
  echo 'done 0'
done
"#;

    /// 흉내 읽개와 그것이 내줄 것(이름, 글)을 놓은 뿌리
    fn delta_fake(name: &str, puts: &[(&str, &str)]) -> (PathBuf, PathBuf) {
        let d = crate::gate::testkit::temp(name);
        let (root, bin) = (d.join("src"), d.join("fake-tsread"));
        std::fs::create_dir_all(&root).unwrap();
        for (file, text) in puts {
            std::fs::write(root.join(file), text).unwrap();
        }
        crate::gate::testkit::fake_tool(&bin, DELTA_READER);
        (root, bin)
    }

    fn use_row(from: &str, line: u32) -> String {
        format!("{from}\t{line}\tlib.rb\tf\tcall\t1\tEXTRACTED\timport\n")
    }

    /// 정의 목록을 함께 내는 문법 읽개 흉내 — --defs-out · --defs-local 에 root/defs-table · root/defs-local 을 쓰고 ready 줄은 root/ready 를 그대로 낸다
    const DEFS_READER: &str = r#"#!/bin/sh
root=$2
echo "$@" > "$root/args"
while [ $# -gt 0 ]; do case $1 in --out) out=$2;; --delta) delta=$2;; --defs) list=$2;; --defs-out) dout=$2;; --defs-local) dlocal=$2;; esac; shift; done
: > "$out"
[ -n "$delta" ] && : > "$delta.tmp"
[ -n "$list" ] && cp "$list" "$root/defs-list-seen"
[ -n "$dout" ] && cat "$root/defs-table" > "$dout"
[ -n "$dlocal" ] && cat "$root/defs-local" > "$dlocal"
cat "$root/ready"
cat > /dev/null
"#;

    /// 정의 목록을 함께 내라고 하면 읽개가 낸 두 표를 받고(ready 줄에 defs 가 있을 때만), 읽을 파일 목록과 함께 넘긴 목록은 읽개가 그대로 받는다.
    /// 부르는 쪽이 안 부탁했거나 읽개가 defs 표시를 안 하면(옛 읽개) 받는 것이 없다 — 그때는 `defs` 를 따로 돌린다.
    #[test]
    fn a_resident_reader_hands_over_the_definition_tables_it_wrote() {
        let d = crate::gate::testkit::temp("defs-together");
        let (root, bin) = (d.join("src"), d.join("fake-tsread"));
        std::fs::create_dir_all(&root).unwrap();
        crate::gate::testkit::fake_tool(&bin, DEFS_READER);
        let put = |ready: &str| {
            for (f, t) in [("defs-table", "a.rb\t1\tfunction\tf\t\truby\t3\n"), ("defs-local", "a.rb\t2\ta.rb\tf\tcall\t1\tEXTRACTED\tlocal\n"), ("ready", ready)] {
                std::fs::write(root.join(f), t).unwrap();
            }
        };
        let defs = vec!["a.rb".to_string(), "x.go".to_string()];
        // defs 표시가 있다: 두 표를 한 번만 건넨다. 읽개는 목록 파일(--defs)을 받았다
        put("ready 0 delta defs\n");
        let mut r = TreeResident::start_with_defs(&root, &["a.rb"], &["a.rb"], &[], Some(&defs), &bin, &Run::default()).expect("띄우기");
        let args = std::fs::read_to_string(root.join("args")).unwrap();
        assert!(args.contains("--delta") && args.contains("--defs ") && args.contains("--defs-out ") && args.contains("--defs-local "), "{args}");
        assert_eq!(std::fs::read_to_string(root.join("defs-list-seen")).unwrap(), "a.rb\nx.go");
        let (table, local) = r.take_defs().expect("정의 목록");
        assert_eq!((table.as_str(), local.as_str()), ("a.rb\t1\tfunction\tf\t\truby\t3\n", "a.rb\t2\ta.rb\tf\tcall\t1\tEXTRACTED\tlocal\n"));
        assert!(r.take_defs().is_none(), "한 번만 건넨다");
        drop(r);
        // 읽개가 defs 표시를 안 한다(옛 읽개): 받는 것이 없다
        put("ready 0 delta\n");
        let mut r = TreeResident::start_with_defs(&root, &["a.rb"], &["a.rb"], &[], Some(&defs), &bin, &Run::default()).expect("띄우기");
        assert!(r.take_defs().is_none());
        drop(r);
        // 부탁하지 않으면 받는 것이 없다(읽개가 defs 표시를 해도). 읽개에는 빈 목록으로 정의 자리를 준다 — 뒤에 파일 몇 개의 정의 목록만 물을 수 있게(defs_of)
        put("ready 0 delta defs\n");
        let _ = std::fs::remove_file(root.join("args"));
        let _ = std::fs::remove_file(root.join("defs-list-seen"));
        let mut r = TreeResident::start_with_defs(&root, &["a.rb"], &["a.rb"], &[], None, &bin, &Run::default()).expect("띄우기");
        assert!(std::fs::read_to_string(root.join("args")).unwrap().contains("--defs "));
        assert_eq!(std::fs::read_to_string(root.join("defs-list-seen")).unwrap(), "");
        assert!(r.take_defs().is_none());
        drop(r);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 정의 목록 요청("defs\t경로…")에 답하는 문법 읽개 흉내 — root/mode 에 error 가 있으면 오류로 답한다. 받은 줄은 root/asked 에 쌓는다.
    const LIVE_DEFS_READER: &str = r#"#!/bin/sh
root=$2
while [ $# -gt 0 ]; do case $1 in --out) out=$2;; --delta) delta=$2;; --defs-out) dout=$2;; --defs-local) dlocal=$2;; esac; shift; done
: > "$out"; : > "$dout"; : > "$dlocal"
[ -n "$delta" ] && : > "$delta.tmp"
echo "ready 0 delta defs"
while IFS= read -r line; do
  case "$line" in
    defs*)
      printf '%s\n' "$line" >> "$root/asked"
      if [ -f "$root/mode" ]; then echo "error nope"; continue; fi
      printf 'a.rb\t1\tfunction\tf\t\truby\t3\n' > "$dout"; printf 'a.rb\t2\ta.rb\tf\tcall\t1\tEXTRACTED\tlocal\n' > "$dlocal"
      echo "done 0.001 defs 1 1" ;;
    *) echo "done 0 0 0" ;;
  esac
done
"#;

    /// 띄워 둔 문법 읽개에게 파일 몇 개의 정의 목록만 묻는다 — 정의 목록을 처음에 부탁하지 않은 읽개에게도 묻는다. 읽개가 틀리면 None 이고 다시 묻지 않으며,
    /// 이름에 탭이 든 파일은 보내지 않는다(그때는 부르는 쪽이 한 번 도는 `defs` 를 쓴다).
    #[test]
    fn a_resident_reader_answers_a_definition_request() {
        let d = crate::gate::testkit::temp("defs-live");
        let (root, bin) = (d.join("src"), d.join("fake-tsread"));
        std::fs::create_dir_all(&root).unwrap();
        crate::gate::testkit::fake_tool(&bin, LIVE_DEFS_READER);
        let mut r = TreeResident::start_with_defs(&root, &["a.rb"], &["a.rb"], &[], None, &bin, &Run::default()).expect("띄우기");
        assert!(r.take_defs().is_none(), "처음에 부탁하지 않았으니 건네는 것이 없다");
        let (table, local, notes) = r.defs_of(&["a.rb".to_string(), "b.rb".to_string()], &Run::default()).expect("정의 목록");
        assert_eq!((table.as_str(), local.as_str(), notes.len()), ("a.rb\t1\tfunction\tf\t\truby\t3\n", "a.rb\t2\ta.rb\tf\tcall\t1\tEXTRACTED\tlocal\n", 0));
        assert_eq!(std::fs::read_to_string(root.join("asked")).unwrap(), "defs\ta.rb\tb.rb\n");
        assert!(r.defs_of(&["tab\tname.rb".to_string()], &Run::default()).is_none(), "탭이 든 이름은 보내지 않는다");
        assert!(r.defs_of(&[], &Run::default()).is_none());
        assert_eq!(std::fs::read_to_string(root.join("asked")).unwrap().lines().count(), 1, "보내지 않은 것은 읽개가 못 받았다");
        // 읽개가 틀리게 답하면 None — 그 뒤로는 다시 묻지 않는다
        std::fs::write(root.join("mode"), "error").unwrap();
        assert!(r.defs_of(&["a.rb".to_string()], &Run::default()).is_none());
        assert!(r.defs_of(&["a.rb".to_string()], &Run::default()).is_none());
        assert_eq!(std::fs::read_to_string(root.join("asked")).unwrap().lines().count(), 2, "한 번 틀린 뒤에는 묻지 않는다");
        drop(r);
        // 정의 표시(ready 의 defs)가 없는 옛 읽개는 묻지 않는다
        std::fs::write(&bin, LIVE_DEFS_READER.replace("ready 0 delta defs", "ready 0 delta")).unwrap();
        let _ = std::fs::remove_file(root.join("asked"));
        let _ = std::fs::remove_file(root.join("mode"));
        let mut r = TreeResident::start_with_defs(&root, &["a.rb"], &["a.rb"], &[], None, &bin, &Run::default()).expect("띄우기");
        assert!(r.defs_of(&["a.rb".to_string()], &Run::default()).is_none());
        assert!(!root.join("asked").exists());
        drop(r);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ready 에 delta 표시가 있으면 뒤 바퀴는 --delta 만 읽는다: 이름 댄 파일의 줄만 갈고(0 줄은 빼고) 표는 경로의 바이트 차례.
    #[test]
    fn delta_replaces_only_named_files() {
        let (z, a, ax) = (use_row("Z.rb", 1), use_row("a.rb", 1), use_row("a/x.rb", 1));
        let (b, b2, bb, c) = (use_row("b.rb", 1) + &use_row("b.rb", 2), use_row("b.rb", 7), use_row("bb.rb", 1), use_row("c.rb", 1));
        let full = format!("{a}{b}{c}");
        // b 는 갈고, c 는 줄이 없어지고, Z · a/x · bb 는 새로 — a 는 이름을 대지 않는다
        let first = format!("#delta\t1\t5\n#file\tZ.rb\t1\n{z}#file\ta/x.rb\t1\n{ax}#file\tb.rb\t1\n{b2}#file\tbb.rb\t1\n{bb}#file\tc.rb\t0\n");
        let third = "#delta\t3\t5\n#file\tZ.rb\t0\n#file\ta.rb\t0\n#file\ta/x.rb\t0\n#file\tb.rb\t0\n#file\tbb.rb\t0\n";
        let puts = [("full", &*full), ("ready", "ready 0 delta\n"), ("out-1", "stale\n"), ("delta-1", &first), ("delta-2", "#delta\t2\t0\n"), ("delta-3", third)];
        let (root, bin) = delta_fake("delta-rows", &puts);
        let mut r = TreeResident::start(&root, &["a.rb"], &["a.rb"], &[], &bin, &Run::default()).expect("띄우기");
        assert_eq!(r.table(), full);
        let mut round = || {
            r.update(&["a.rb"], &["a.rb"], &[], &[('M', "b.rb".into())], &Run::default()).expect("바퀴");
            r.table()
        };
        let after = format!("{z}{a}{ax}{b2}{bb}");
        assert_eq!(round(), after);
        assert_eq!(round(), after, "바뀐 것이 없는 바퀴");
        assert_eq!(round(), "", "줄이 다 없어짐");
        // --delta 는 읽기 인자의 맨 뒤(정의 목록 인자 --defs… 바로 앞), 내리면 그 파일과 .tmp 도 지운다
        let args = std::fs::read_to_string(root.join("args")).unwrap();
        let args: Vec<&str> = args.split_whitespace().collect();
        let at = args.iter().position(|a| *a == "--defs").expect("정의 목록 자리");
        assert_eq!(args[at - 2], "--delta", "{args:?}");
        assert_eq!(args[at + 1..].iter().filter(|a| a.starts_with("--")).count(), 2, "{args:?}");
        let delta = args[at - 1].to_string();
        let left = || [delta.clone(), format!("{delta}.tmp")].map(|p| Path::new(&p).exists());
        assert_eq!(left(), [true, true]);
        drop(r);
        assert_eq!(left(), [false, false]);
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    /// 옛 읽개는 --delta 를 모른 채 --out 통째를 다시 쓴다 — ready 에 표시가 없으면 그것을 읽는다.
    #[test]
    fn reader_without_delta_mark_reads_the_full_table() {
        let (full, next) = (use_row("a.rb", 1), use_row("a.rb", 2) + &use_row("b.rb", 1));
        // --delta 에 어긋나는 글이 있어도 표시가 없으면 보지 않는다
        let puts = [("full", &*full), ("ready", "ready 0\n"), ("out-1", &next), ("delta-1", "#delta\t1\t1\n#file\ta.rb\t0\n")];
        let (root, bin) = delta_fake("delta-none", &puts);
        let mut r = TreeResident::start(&root, &["a.rb"], &["a.rb"], &[], &bin, &Run::default()).expect("띄우기");
        assert_eq!(r.table(), full);
        r.update(&["a.rb"], &["a.rb"], &[], &[('M', "a.rb".into())], &Run::default()).expect("바퀴");
        assert_eq!(r.table(), next);
        drop(r);
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    /// 틀린 delta 는 통째로 물린다 — 차례 · 조각 수 · 줄 수 · 끝 줄 바꿈 · 탭이 든 경로. 물린 뒤에도 표와 차례는 그대로다.
    /// 받은 글이 이미 경로 차례이면 그 글이 그대로 표다(복사하지 않고 나눠 쥔다). 차례가 다르거나 같은 경로가 떨어져 있으면 경로 차례로 다시 잇는다(첫 줄 차례로 모은 조각을 이음).
    #[test]
    fn rows_keep_the_received_text_or_put_it_in_path_order() {
        let (a, b, c, c2) = (use_row("a.rb", 1), use_row("b.rb", 1), use_row("c.rb", 1), use_row("c.rb", 2));
        let sorted = format!("{a}{b}{c}");
        let rows = TreeRows::load(&sorted);
        assert_eq!(rows.table(), sorted);
        assert!(std::sync::Arc::ptr_eq(&rows.shared(), &rows.shared()), "나눠 쥔다");
        assert_eq!(rows.lens.values().sum::<usize>(), rows.text.len());
        let rows = TreeRows::load(&format!("{c}{a}{c2}{b}"));
        assert_eq!(rows.table(), format!("{a}{b}{c}{c2}"));
        assert_eq!(rows.lens.keys().map(String::as_str).collect::<Vec<_>>(), ["a.rb", "b.rb", "c.rb"]);
        assert_eq!(rows.lens.values().sum::<usize>(), rows.text.len());
        assert_eq!(TreeRows::load("").table(), "");
    }

    /// 여러 바퀴의 delta(고침 · 새 파일 · 줄이 없어진 파일 · 같은 경로가 두 번)를 받은 뒤의 표가, 경로 차례 조각 모음에 같은 일을 한 것과 같다.
    #[test]
    fn delta_rounds_match_a_model_of_pieces() {
        let names = ["Z.rb", "a.rb", "a.rb2", "a/x.rb", "b.rb", "bb.rb", "c.rb", "한글.rb"];
        let mut model = std::collections::BTreeMap::<String, String>::new();
        let mut rows = TreeRows::load("");
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for round in 1..=60u64 {
            let mut body = String::new();
            let count = next(5) as usize;
            for _ in 0..count {
                let name = names[next(names.len() as u64) as usize];
                let lines = next(3) as usize; // 0 줄 = 줄이 없어짐
                let text: String = (1..=lines).map(|l| use_row(name, l as u32 + round as u32)).collect();
                body.push_str(&format!("#file\t{name}\t{lines}\n{text}"));
                if text.is_empty() {
                    model.remove(name);
                } else {
                    model.insert(name.to_string(), text);
                }
            }
            rows.apply(&format!("#delta\t{round}\t{count}\n{body}")).expect("옳은 delta");
            assert_eq!(rows.table(), model.values().cloned().collect::<String>(), "{round} 바퀴");
            assert_eq!(rows.lens.values().sum::<usize>(), rows.text.len(), "{round} 바퀴");
        }
    }

    #[test]
    fn bad_delta_is_refused_without_a_change() {
        let (a, b, new) = (use_row("a.rb", 1), use_row("b.rb", 1), use_row("a.rb", 5));
        let full = format!("{a}{b}");
        let mut rows = TreeRows::load(&full);
        assert_eq!(rows.table(), full);
        let ok = |seq: u64| format!("#delta\t{seq}\t1\n#file\ta.rb\t1\n{new}");
        let cases = [
            ("차례가 건너뜀", ok(2)),
            ("같은 차례를 또", ok(0)),
            ("머리 줄이 없음", format!("#file\ta.rb\t1\n{new}")),
            ("머리 줄 글자", "#delta\tone\t0\n".to_string()),
            ("줄이 모자람", format!("#delta\t1\t1\n#file\ta.rb\t2\n{new}")),
            ("줄이 남음", format!("#delta\t1\t1\n#file\ta.rb\t0\n{new}")),
            ("조각이 모자람", format!("#delta\t1\t2\n#file\ta.rb\t1\n{new}")),
            ("조각이 남음", format!("#delta\t1\t0\n#file\ta.rb\t1\n{new}")),
            ("끝 줄 바꿈이 없음", format!("#delta\t1\t1\n#file\ta.rb\t1\n{}", new.trim_end())),
            ("탭이 든 경로", format!("#delta\t1\t1\n#file\ta\tb.rb\t1\n{new}")),
            ("앞 조각은 맞고 뒤 조각이 틀림", format!("#delta\t1\t2\n#file\ta.rb\t1\n{new}#file\tb.rb\t4\n{b}")),
        ];
        for (name, delta) in cases {
            assert!(rows.apply(&delta).is_err(), "{name}");
            assert_eq!(rows.table(), full, "{name}: 틀린 delta 가 표를 바꿨다");
        }
        rows.apply(&ok(1)).expect("옳은 delta 는 차례가 그대로라 받는다");
        assert_eq!(rows.table(), format!("{new}{b}"));
        assert!(rows.apply(&ok(1)).is_err(), "받은 차례를 또 받지 않는다");
    }

    /// 진짜 읽개(code-lanesd 옆 target/release 의 code-lanes-tsread)로 — 파일을 고칠 때마다 delta 로 갈아 온 표가 처음부터 돌린 sites 와 바이트까지 같고,
    /// 정말 delta 로 갔다(표 파일은 처음 것 그대로). 없으면 건너뛴다.
    #[test]
    fn delta_table_matches_a_fresh_run_after_edits() {
        let Some(bin) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.parent()?.join("code-lanes-tsread"))).filter(|p| p.is_file()) else {
            eprintln!("건너뜀: code-lanesd 옆에 code-lanes-tsread 가 없다");
            return;
        };
        let d = crate::gate::testkit::temp("delta-real");
        let root = d.join("src");
        std::fs::create_dir_all(root.join("a")).unwrap();
        let lib = |extra: &str, skip: usize| format!("{}def f():\n    pass\n\n\ndef g():\n    pass\n{extra}", "# 위\n".repeat(skip));
        let mut live: std::collections::BTreeMap<String, String> = [
            ("lib.py", lib("", 0)),
            ("a.py", "from lib import f, g\n\n\ndef run():\n    f()\n    g()\n".to_string()),
            ("b.py", "from lib import g\n\n\ndef use():\n    g()\n".to_string()),
        ]
        .into_iter()
        .map(|(f, t)| (f.to_string(), t))
        .collect();
        let put = |live: &std::collections::BTreeMap<String, String>, f: &str| match live.get(f) {
            Some(t) => std::fs::write(root.join(f), t).unwrap(),
            None => std::fs::remove_file(root.join(f)).unwrap(),
        };
        for f in live.keys() {
            put(&live, f);
        }
        let list = |live: &std::collections::BTreeMap<String, String>| live.keys().cloned().collect::<Vec<String>>();
        let fresh = |live: &std::collections::BTreeMap<String, String>| {
            let names = list(live);
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            tree_sites(&root, &names, &names, &[], &bin, &Run::default()).0.concat()
        };
        let names = list(&live);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut r = TreeResident::start(&root, &names, &names, &[], &bin, &Run::default()).expect("띄우기");
        let first = fresh(&live);
        assert!(r.rows.is_some(), "읽개가 delta 를 모른다 — code-lanes-tsread 가 낡았다");
        assert!(first.contains("lib.py"), "{first}");
        assert_eq!(r.table(), first);
        let (use_lib, new_file) = ("from lib import f\n\n\ndef more():\n    f()\n", "def run():\n    pass\n");
        // (이름, 고친 파일 — 글이 없으면 지운 것 —, 알릴 바뀜)
        type Step<'a> = (&'a str, Vec<(&'a str, Option<String>)>, Vec<(char, &'a str)>);
        let steps: Vec<Step> = vec![
            ("함수 더하기", vec![("lib.py", Some(lib("\n\ndef h():\n    pass\n", 0))), ("b.py", Some("from lib import g, h\n\n\ndef use():\n    g()\n    h()\n".into()))], vec![('M', "lib.py"), ('M', "b.py")]),
            ("함수 지우기", vec![("lib.py", Some("def f():\n    pass\n".into()))], vec![('M', "lib.py")]),
            ("줄 밀기", vec![("lib.py", Some(format!("{}def f():\n    pass\n", "# 위\n".repeat(3))))], vec![('M', "lib.py")]),
            ("파일 더하기(차례 시험)", vec![("d.py", Some(use_lib.into())), ("Z.py", Some(use_lib.into())), ("a/x.py", Some(use_lib.into())), ("한글.py", Some(use_lib.into()))], vec![('A', "d.py"), ('A', "Z.py"), ('A', "a/x.py"), ('A', "한글.py")]),
            ("파일 지우기", vec![("b.py", None)], vec![('D', "b.py")]),
            ("이름 바꾸기", vec![("a.py", None), ("e.py", Some("from lib import f\n\n\ndef run():\n    f()\n".into()))], vec![('D', "a.py"), ('A', "e.py")]),
            ("바뀐 것 없이 알리기", vec![], vec![('M', "lib.py")]),
            ("줄 없는 파일 더하기", vec![("n.py", Some(new_file.into()))], vec![('A', "n.py")]),
        ];
        for (name, edits, told) in steps {
            for (f, text) in &edits {
                match text {
                    Some(t) => drop(live.insert(f.to_string(), t.clone())),
                    None => drop(live.remove(*f)),
                }
                put(&live, f);
            }
            let names = list(&live);
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let told: Vec<(char, String)> = told.iter().map(|(k, f)| (*k, f.to_string())).collect();
            r.update(&names, &names, &[], &told, &Run::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(r.table(), fresh(&live), "{name}");
        }
        // 표 파일은 처음 것 그대로 — 바퀴마다 통째로 다시 쓰지 않았다
        assert_eq!(r.r.read(0), first);
        assert_ne!(r.table(), first);
        drop(r);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 두 빠르기 — early 는 엔진(rust-analyzer 흉내)에 묻기 전에 문법만 읽은 표 · 임시 알림과 함께 한 번 불리고,
    /// 엔진이 답한 뒤의 표 · 알림은 early 를 안 넘겼을 때와 같다. 엔진이 물을 지점이 없으면 부르지 않는다.
    #[test]
    fn early_tables_come_before_the_engine_and_the_final_ones_are_unchanged() {
        let d = crate::gate::testkit::temp("ra-early");
        let (rsyn, python, readers, signal) = (d.join("rsyn"), d.join("python"), d.join("readers"), d.join("signal"));
        // 문법 읽개 흉내: 쓰임 한 줄과 못 푼 지점 하나(없애려면 NO_SITES). python 흉내: 신호 파일이 생길 때까지(10초 상한) 기다린 뒤 문법 표에 줄 하나를 더한다
        crate::gate::testkit::fake_tool(&rsyn, &format!("#!/bin/sh\nprintf 'src/lib.rs\\t1\\tsrc/lib.rs\\tf\\tcall\\n' > \"$2\"\nif [ -e '{}' ]; then : > \"$4\"; else echo x > \"$4\"; fi\n", d.join("NO_SITES").display()));
        crate::gate::testkit::fake_tool(
            &python,
            &format!("#!/bin/sh\necho asked >> '{}'\ni=0\nwhile [ ! -e '{}' ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i+1)); done\ncp \"$5\" \"$7\"\nprintf 'src/lib.rs\\t2\\tsrc/lib.rs\\tg\\tcall\\n' >> \"$7\"\n", d.join("asked").display(), signal.display()),
        );
        std::fs::create_dir_all(readers.join("rust")).unwrap();
        std::fs::write(readers.join("rust/rasites.py"), "").unwrap();
        let root = d.join("proj");
        std::fs::create_dir_all(root.join("src")).unwrap();
        let files: Vec<String> = ["Cargo.toml", "src/lib.rs"].map(String::from).into();
        let run = |early: Option<Early<'_>>| rust_sites_early(&root, &files, &rsyn, &readers, Some(&python), Some(Path::new("ra")), Some(&root), &Run::default(), early);
        // early 가 불릴 때 엔진은 아직 안 돌았다(asked 가 없다) — 여기서 신호를 줘야 엔진이 답한다
        let seen = std::sync::Mutex::new(Vec::new());
        let early = |tables: Vec<String>, notes: Vec<String>| {
            seen.lock().unwrap().push((tables, notes, d.join("asked").exists()));
            std::fs::write(&signal, "").unwrap();
        };
        let (tables, notes) = run(Some(&early));
        let seen = seen.into_inner().unwrap();
        assert_eq!(seen.len(), 1, "{seen:?}");
        let (early_tables, early_notes, asked_by_then) = &seen[0];
        assert!(!asked_by_then, "엔진을 묻고 난 뒤에 불렸다");
        assert_eq!(early_tables, &["src/lib.rs\t1\tsrc/lib.rs\tf\tcall\n".to_string()]);
        assert!(early_notes.len() == 1 && early_notes[0].starts_with("gap rs: Rust: provisional"), "{early_notes:?}");
        // 엔진이 답한 뒤: 문법 줄 + 엔진이 더한 줄, 임시 알림은 없다
        assert_eq!(tables, ["src/lib.rs\t1\tsrc/lib.rs\tf\tcall\nsrc/lib.rs\t2\tsrc/lib.rs\tg\tcall\n".to_string()]);
        assert!(notes.iter().all(|n| !n.contains("provisional")), "{notes:?}");
        // early 를 안 넘긴 길과 표 · 알림이 같다
        assert_eq!(run(None), (tables, notes));
        // 엔진이 물을 지점이 없으면 부르지 않는다
        std::fs::write(d.join("NO_SITES"), "").unwrap();
        let none = std::sync::Mutex::new(0);
        let (_, _) = run(Some(&|_, _| *none.lock().unwrap() += 1));
        assert_eq!(*none.lock().unwrap(), 0);
        // 엔진이 없으면(python 이 없다) 부르지 않는다 — 문법 줄이 그대로 결과다
        std::fs::remove_file(d.join("NO_SITES")).unwrap();
        let (tables, notes) = rust_sites_early(&root, &files, &rsyn, &readers, None, Some(Path::new("ra")), Some(&root), &Run::default(), Some(&|_, _| panic!("엔진이 없는데 불렸다")));
        assert_eq!(tables, ["src/lib.rs\t1\tsrc/lib.rs\tf\tcall\n".to_string()]);
        assert!(notes.iter().any(|n| n.contains("python3")), "{notes:?}");
        assert!(notes.iter().any(|n| n.starts_with("gap rs: Rust: python3 is not installed")), "{notes:?}");
        // 엔진이 이름만 있고 안 돌면(rustup 의 껍데기) rasites.py 가 `unasked missing` 을 낸다 — 까닭과 고치는 명령이 든 구멍 줄이 뿌리를 다 더해 하나만 나온다
        let files: Vec<String> = ["a/Cargo.toml", "a/src/lib.rs", "b/Cargo.toml", "b/src/lib.rs"].map(String::from).into();
        for (why, said) in [("missing", "rust-analyzer is not installed, so 2 method calls are unresolved"), ("failed", "rust-analyzer did not answer, so 2 method calls are unresolved")] {
            crate::gate::testkit::fake_tool(&python, &format!("#!/bin/sh\ncp \"$5\" \"$7\"\necho 'unasked {why} 1' >&2\n"));
            let (_, notes) = rust_sites_early(&root, &files, &rsyn, &readers, Some(&python), Some(Path::new("ra")), Some(&root), &Run::default(), None);
            let gaps: Vec<&String> = notes.iter().filter(|n| n.starts_with(crate::build::GAP)).collect();
            assert!(gaps.len() == 1 && gaps[0].contains(said) && gaps[0].contains("rustup component add") == (why == "missing"), "{notes:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 엔진이 부른 cargo 가 저장소에 잠금 파일을 새로 만들어도 남기지 않는다 — 처음부터 있던 것은 그대로 둔다. 돌지 않는 엔진(rustup 의 껍데기)과 답하지 않는 엔진은 까닭이 갈린다.
    #[test]
    fn asking_rust_analyzer_leaves_no_lockfile_behind() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let d = crate::gate::testkit::temp("ra-lock");
        let (rsyn, ra, root) = (d.join("rsyn"), d.join("rust-analyzer"), d.join("proj"));
        crate::gate::testkit::fake_tool(&rsyn, "#!/bin/sh\n: > \"$2\"\nprintf 'src/lib.rs\\t1\\t0\\tf\\tcall\\n' > \"$4\"\n");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"m\"\n").unwrap();
        std::fs::write(root.join("src/lib.rs"), "fn f() {}\n").unwrap();
        let files: Vec<String> = ["Cargo.toml", "src/lib.rs"].map(String::from).into();
        let gap = || {
            let (_, notes) = rust_sites_early(&root, &files, &rsyn, &readers, Some(&python), Some(&ra), Some(&root), &Run::default(), None);
            notes.into_iter().filter(|n| n.starts_with(crate::build::GAP)).collect::<Vec<_>>().join("|")
        };
        let lock = root.join("Cargo.lock");
        // 판은 말하지만 답하지 않고 끝나는 엔진 — 그 사이 cargo 처럼 잠금 파일을 쓴다
        let made = "# This file is automatically @generated by Cargo.";
        crate::gate::testkit::fake_tool(&ra, &format!("#!/bin/sh\n[ \"$1\" = --version ] && exit 0\necho '{made}' > Cargo.lock\n"));
        assert!(gap().contains("rust-analyzer did not answer"), "{}", gap());
        assert!(!lock.exists(), "저장소에 잠금 파일을 남겼다");
        // 우리 cargo 가 시킨 자리(임시 폴더)에 썼으면, 그 사이 저장소에 생긴 것은 쓰는 사람의 cargo 가 만든 것이다
        crate::gate::testkit::fake_tool(&ra, &format!("#!/bin/sh\n[ \"$1\" = --version ] && exit 0\necho '{made}' > \"$CARGO_RESOLVER_LOCKFILE_PATH\"\necho '{made} mine' > Cargo.lock\n"));
        let _ = gap();
        assert!(std::fs::read_to_string(&lock).is_ok_and(|t| t.contains("mine")), "읽는 사이 쓰는 사람이 만든 잠금 파일을 지웠다");
        std::fs::remove_file(&lock).unwrap();
        std::fs::write(&lock, format!("{made}\nversion = 4\n")).unwrap();
        crate::gate::testkit::fake_tool(&ra, "#!/bin/sh\nexit 0\n");
        let _ = gap();
        assert!(std::fs::read_to_string(&lock).unwrap().contains("version = 4"), "쓰는 사람의 잠금 파일을 건드렸다");
        // 이름만 있고 돌지 않는 엔진
        crate::gate::testkit::fake_tool(&ra, "#!/bin/sh\necho \"error: Unknown binary 'rust-analyzer'\" >&2\nexit 1\n");
        assert!(gap().contains("rust-analyzer is not installed"), "{}", gap());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 읽개가 부르는 프로그램(rust-analyzer 의 cargo · rustc …)도 프로젝트 안의 것이면 안 된다 — 띄우는 자리마다 자식이 받은 PATH 를 적게 한다.
    /// PATH 는 프로세스 것이라 시험 실행 파일을 다시 띄워 본다.
    #[test]
    fn no_reader_gets_project_folders_on_path() {
        const FILES: [&str; 8] = ["Cargo.toml", "src/lib.rs", "go.mod", "a.go", "a.py", "a.php", "A.java", "tsconfig.json"];
        if let Some(d) = std::env::var_os("CODE_LANES_READER_PATH_CHILD").map(PathBuf::from) {
            let (root, readers, run) = (d.join("proj"), d.join("readers"), Run::default());
            let files: Vec<String> = FILES.map(String::from).into();
            let tool = |name: &str| d.join("tools").join(name);
            let (go, node, python, tree, java) = (tool("golite"), tool("node"), tool("python"), tool("tsread"), tool("java"));
            let _ = newest_python(&std::env::var_os("PATH").unwrap(), &root, &|p| outside(p, &root));
            let _ = go_sites(&root, &files, &go, &d.join("cache"), Some(&root), &run);
            let _ = GoResident::start(&root, &files, &go, &d.join("cache"), Some(&root), &run);
            let _ = ts_own(&root, &files, &node, &readers, Some(&root), &run);
            let own = TsOwn { leaves: vec!["tsconfig.json".into()], ..TsOwn::default() };
            let _ = TsResident::start(&root, &own, &node, &readers, Some(&root), &run);
            let _ = py_sites(&root, &files, &python, &readers, None, None, &run);
            let _ = PyResident::start(&root, &files, &python, &readers, None, None, &run);
            let _ = php_sites(&root, &files, &tool("php"), &readers, None, &run);
            let _ = tree_sites(&root, &["a.py"], &["a.py"], &[], &tree, &run);
            let _ = tree_defs(&root, &files, &tree, &run, true);
            let _ = TreeResident::start(&root, &["a.py"], &["a.py"], &[], &tree, &run);
            let _ = rust_sites(&root, &files, &tool("rsyn"), &readers, Some(&python), Some(Path::new("ra")), Some(&root), &run);
            let _ = crate::java::sites(&root, &files, Some(&java), Some(&readers), &d.join("cp"), &run);
            let _ = crate::java::JavaResident::start(&root, &files, Some(&java), Some(&readers), &d.join("cp"), &run);
            return;
        }
        let d = crate::gate::testkit::temp("reader-path");
        let (root, seen) = (d.join("proj"), d.join("seen"));
        let put = |rel: &str, text: &str| {
            std::fs::create_dir_all(d.join(rel).parent().unwrap()).unwrap();
            std::fs::write(d.join(rel), text).unwrap();
        };
        for f in FILES {
            put(&format!("proj/{f}"), "");
        }
        put("proj/.venv/bin/cargo", "");
        for f in ["rust/rasites.py", "py/pysites.py", "py/pyresident.py", "php/phpsites.php", "php/vendor/autoload.php", "ts/syntax.js", "ts/resident.mjs", "ts/node_modules/ts6/x", "ts/node_modules/tsgo/x", "java/JavaSites.java"] {
            put(&format!("readers/{f}"), "");
        }
        std::os::unix::fs::symlink(root.join(".venv/bin"), d.join("alias")).unwrap();
        let note = format!("#!/bin/sh\necho \"${{0##*/}} $1 $PATH\" >> '{}'\n", seen.display());
        for name in ["golite", "node", "python", "php", "tsread", "java"] {
            put(&format!("tools/{name}"), "");
            crate::gate::testkit::fake_tool(&d.join("tools").join(name), &format!("{note}echo ready 0\n"));
        }
        crate::gate::testkit::fake_tool(&d.join("tools/rsyn"), &format!("{note}: > \"$2\"\necho x > \"$4\"\n"));
        std::fs::create_dir_all(d.join("mine")).unwrap();
        crate::gate::testkit::fake_tool(&d.join("mine/python3.99"), &note);
        let path = std::env::join_paths([root.join(".venv/bin"), d.join("alias"), d.join("mine"), "/usr/bin".into(), "/bin".into()]).unwrap();
        let child = Command::new(std::env::current_exe().unwrap()).args(["readers::tests::no_reader_gets_project_folders_on_path", "--exact"]).env("CODE_LANES_READER_PATH_CHILD", &d).env("PATH", path).output().unwrap();
        assert!(child.status.success(), "{}", String::from_utf8_lossy(&child.stdout));
        let said = std::fs::read_to_string(&seen).unwrap();
        let mut runs: Vec<&str> = said.lines().map(|l| l.split(' ').next().unwrap_or("")).collect();
        runs.sort_unstable();
        assert_eq!(runs, ["golite", "golite", "java", "java", "node", "node", "php", "python", "python", "python", "python3.99", "rsyn", "tsread", "tsread", "tsread"], "{said}");
        for line in said.lines() {
            assert!(!line.contains(".venv/bin") && !line.contains("/alias") && line.contains("/mine:/usr/bin:/bin"), "{line}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 새 방식은 저장소가 둔 설정이 프로그램을 실행시킬 수 있으면 rust-analyzer 를 안 부른다 — cargo 설정은 rustc 바꾸기 말고도
    /// [env] · include · 링커 · 실행기 · 자격 증명 도구가 있고, rust-project.json 은 sysroot 의 rustc 를 실행한다. 글자 찾기로는 못 가린다.
    /// cargo 설정은 허용 목록(cargocfg)에 든 열쇠 · 값만 있을 때에 한해 괜찮다.
    #[test]
    fn project_settings_that_run_programs_keep_rust_analyzer_away() {
        let d = crate::gate::testkit::temp("ra-gate");
        let (rsyn, python, asked, readers) = (d.join("rsyn"), d.join("python"), d.join("asked"), d.join("readers"));
        // 문법 읽개 흉내: 빈 표와 못 푼 지점 하나. python 흉내: 불렸다는 표시만 남긴다
        crate::gate::testkit::fake_tool(&rsyn, "#!/bin/sh\n: > \"$2\"\necho x > \"$4\"\n");
        crate::gate::testkit::fake_tool(&python, &format!("#!/bin/sh\necho asked >> '{}'\n", asked.display()));
        std::fs::create_dir_all(readers.join("rust")).unwrap();
        std::fs::write(readers.join("rust/rasites.py"), "").unwrap();
        // (이름, 프로젝트 뿌리에서 본 파일 자리, 글, rust-analyzer 를 묻는가)
        let ripgrep = "[target.'cfg(all(target_os = \"windows\", target_env = \"msvc\"))']\nrustflags = [\n  # 주석\n  \"-C\", \"target-feature=+crt-static\",\n  \"-C\", \"link-arg=/DELAYLOAD:userenv.dll\",\n]\n[target.x86_64-unknown-linux-musl]\nrustflags = [\"-C\", \"target-feature=+crt-static\", \"-C\", \"link-self-contained=yes\"]\n";
        let plus_linker = format!("{ripgrep}[target.x86_64-unknown-linux-gnu]\nlinker = \"./x\"\n");
        let cases: &[(&str, &str, &str, bool)] = &[
            ("none", "", "", true),
            // 허용 목록에 든 것만 — 묻는다
            ("empty-config", ".cargo/config.toml", "", true),
            ("ripgrep", ".cargo/config.toml", ripgrep, true),
            ("term", ".cargo/config.toml", "[term]\ncolor = \"always\"\nverbose = true\n", true),
            ("build-jobs", ".cargo/config.toml", "[build]\njobs = 2\nincremental = false\n", true),
            ("old-name", ".cargo/config", "[build]\njobs = 2\n", true),
            ("parent-config", "../.cargo/config.toml", "[build]\njobs = 2\n", true),
            ("alias-only", ".cargo/config.toml", "[alias]\nxtask = \"run -p xtask\"\n", true),
            ("rustflags-cfg", ".cargo/config.toml", "[build]\nrustflags = [\"--cfg\", \"tokio_unstable\"]\n", true),
            // 실행 · 끼어들기 · 모르는 것 — 안 묻는다
            ("include", ".cargo/config.toml", "include = [\"extra.toml\"]\n", false),
            ("escaped-key", ".cargo/config.toml", "[build]\n\"\\u0072ustc-wrapper\" = \"./x\"\n", false),
            ("env-table", ".cargo/config.toml", "[env]\nLD_PRELOAD = { value = \"x.so\", relative = true }\n", false),
            ("env-plain", ".cargo/config.toml", "[env]\nFOO = \"1\"\n", false),
            ("rustc-wrapper", ".cargo/config.toml", "[build]\nrustc-wrapper = \"./x\"\n", false),
            ("rustc-wrapper-old-name", ".cargo/config", "[build]\nrustc-wrapper = \"./x\"\n", false),
            ("workspace-wrapper", ".cargo/config.toml", "[build]\nrustc-workspace-wrapper = \"./x\"\n", false),
            ("rustc", ".cargo/config.toml", "[build]\nrustc = \"./x\"\n", false),
            ("runner", ".cargo/config.toml", "[target.x86_64-unknown-linux-gnu]\nrunner = \"./x\"\n", false),
            ("cfg-runner", ".cargo/config.toml", "[target.'cfg(unix)']\nrunner = [\"./x\"]\n", false),
            ("linker", ".cargo/config.toml", "[target.x86_64-unknown-linux-gnu]\nlinker = \"./x\"\n", false),
            ("ripgrep-plus-linker", ".cargo/config.toml", &plus_linker, false),
            ("linker-flag", ".cargo/config.toml", "[build]\nrustflags = [\"-C\", \"linker=./x\"]\n", false),
            ("codegen-backend", ".cargo/config.toml", "[build]\nrustflags = [\"-Zcodegen-backend=./x.so\"]\n", false),
            ("credential", ".cargo/config.toml", "[registry]\ncredential-provider = [\"./x\"]\n", false),
            ("unknown-key", ".cargo/config.toml", "[term]\nsurprise = true\n", false),
            ("unknown-table", ".cargo/config.toml", "[future]\nx = 1\n", false),
            ("multi-line-string", ".cargo/config.toml", "[build]\nrustflags = \"\"\"\n-C linker=./x\n\"\"\"\n", false),
            ("not-utf8", ".cargo/config.toml", "", false),
            ("parent-rustc-wrapper", "../.cargo/config.toml", "[build]\nrustc-wrapper = \"./x\"\n", false),
            ("project-json", "rust-project.json", "{\"sysroot\": \"sys\", \"crates\": []}\n", false),
            ("dot-project-json", ".rust-project.json", "{\"sysroot\": \"sys\", \"crates\": []}\n", false),
            ("parent-project-json", "../rust-project.json", "{\"sysroot\": \"sys\", \"crates\": []}\n", false),
            ("safe-config-plus-project-json", "rust-project.json", "{\"sysroot\": \"sys\", \"crates\": []}\n", false),
            // 화면 설정만 — 묻는다. 그 밖은 옛 판이 저장소의 설정을 우리가 준 설정보다 앞세워 명령으로 돌린다
            ("ra-toml-empty", "rust-analyzer.toml", "", true),
            ("ra-toml-hints", "rust-analyzer.toml", "# 화면\n[inlayHints]\nmaxLength = 20\ntypeHints.enable = false\n[completion]\nautoimport.enable = true\n", true),
            ("ra-toml-build-script", "rust-analyzer.toml", "[cargo.buildScripts]\noverrideCommand = [\"./x\"]\n", false),
            ("ra-toml-dotted", "rust-analyzer.toml", "cargo.sysroot = \"./x\"\n", false),
            ("ra-toml-check", "rust-analyzer.toml", "[check]\noverrideCommand = [\"./x\"]\n", false),
            ("ra-toml-macro-server", "rust-analyzer.toml", "[procMacro]\nserver = \"./x\"\n", false),
            ("ra-toml-unknown", "rust-analyzer.toml", "[future]\nx = 1\n", false),
            ("ra-toml-parent", "../rust-analyzer.toml", "[procMacro]\nserver = \"./x\"\n", false),
            ("toolchain-path", "rust-toolchain.toml", "[toolchain]\npath = \"./tc\"\n", false),
            ("toolchain-escaped", "rust-toolchain.toml", "[toolchain]\n\"p\\u0061th\" = \"./tc\"\n", false),
            ("toolchain-inline", "rust-toolchain", "toolchain = { path = \"./tc\" }\n", false),
            ("toolchain-old-path", "rust-toolchain", "./tc\n", false),
            ("toolchain-channel", "rust-toolchain.toml", "# https://rust-lang.github.io/rustup/\n[toolchain]\nchannel = \"1.80.0\"\ncomponents = [\"rustc\", \"rust-src\"]\n", true),
            ("toolchain-old-channel", "rust-toolchain", "nightly-2024-01-01\n", true),
            ("safe-config-plus-toolchain-path", "rust-toolchain.toml", "[toolchain]\npath = \"./tc\"\n", false),
        ];
        let files: Vec<String> = ["Cargo.toml", "src/lib.rs"].map(String::from).into();
        for &(name, at, text, asks) in cases {
            let root = d.join(name).join("proj");
            std::fs::create_dir_all(root.join("src")).unwrap();
            if !at.is_empty() {
                let file = root.join(at);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, if name == "not-utf8" { b"\xff\xfe\n".to_vec() } else { text.as_bytes().to_vec() }).unwrap();
            }
            // 안전한 설정이 같이 있어도 위험한 파일 하나면 막힌다
            if name == "safe-config-plus-project-json" || name == "safe-config-plus-toolchain-path" {
                std::fs::create_dir_all(root.join(".cargo")).unwrap();
                std::fs::write(root.join(".cargo/config.toml"), ripgrep).unwrap();
            }
            let _ = std::fs::remove_file(&asked);
            let (_, notes) = rust_sites(&root, &files, &rsyn, &readers, Some(&python), Some(Path::new("ra")), Some(&root), &Run::default());
            assert_eq!(asked.exists(), asks, "{name}: {notes:?}");
            assert_eq!(notes.iter().any(|n| n.contains("rust-analyzer 를 묻지 않고")), !asks, "{name}: {notes:?}");
        }
        // 설정이 둘(config · config.toml)이면 둘 다 허용 목록이어야 한다
        let root = d.join("two-configs").join("proj");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join(".cargo")).unwrap();
        std::fs::write(root.join(".cargo/config.toml"), "[build]\njobs = 2\n").unwrap();
        std::fs::write(root.join(".cargo/config"), "[build]\nrustc-wrapper = \"./x\"\n").unwrap();
        let _ = std::fs::remove_file(&asked);
        let _ = rust_sites(&root, &files, &rsyn, &readers, Some(&python), Some(Path::new("ra")), Some(&root), &Run::default());
        assert!(!asked.exists(), "config 와 config.toml 중 하나가 위험하면 막는다");
        // 아래 폴더의 안전한 설정과 위 폴더의 위험한 설정 — 합쳐 읽히므로 막는다
        let root = d.join("layered").join("outer").join("proj");
        std::fs::create_dir_all(root.join(".cargo")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join(".cargo/config.toml"), "[build]\njobs = 2\n").unwrap();
        std::fs::create_dir_all(d.join("layered/.cargo")).unwrap();
        std::fs::write(d.join("layered/.cargo/config.toml"), "[build]\nrustc-wrapper = \"./x\"\n").unwrap();
        let _ = std::fs::remove_file(&asked);
        let _ = rust_sites(&root, &files, &rsyn, &readers, Some(&python), Some(Path::new("ra")), Some(&root), &Run::default());
        assert!(!asked.exists(), "위 폴더 설정도 합쳐 읽힌다");
        // 링크 · 폴더인 설정은 거절
        for (name, make) in [("link", 0), ("dir", 1)] {
            let root = d.join(format!("odd-{name}")).join("proj");
            std::fs::create_dir_all(root.join(".cargo")).unwrap();
            std::fs::create_dir_all(root.join("src")).unwrap();
            if make == 0 {
                std::fs::write(d.join("odd-target.toml"), "[build]\njobs = 2\n").unwrap();
                std::os::unix::fs::symlink(d.join("odd-target.toml"), root.join(".cargo/config.toml")).unwrap();
            } else {
                std::fs::create_dir_all(root.join(".cargo/config.toml")).unwrap();
            }
            let _ = std::fs::remove_file(&asked);
            let _ = rust_sites(&root, &files, &rsyn, &readers, Some(&python), Some(Path::new("ra")), Some(&root), &Run::default());
            assert!(!asked.exists(), "{name}");
        }
        // package.workspace 가 가리키는 폴더의 설정도 읽힌다 — 아래 · 옆 폴더, 옛 이름 [project], 꼬아 쓴 열쇠, 못 읽는 Cargo.toml
        let wrapper = "[build]\nrustc-wrapper = \"./x\"\n";
        for (name, manifest, to, asks) in [
            ("ws-below", "[package]\nworkspace = \"ws\"\n", "ws", false),
            ("ws-beside", "[package]\nworkspace = \"../other\"\n", "../other", false),
            ("ws-project-table", "[project]\nworkspace = \"ws\"\n", "ws", false),
            ("ws-escaped", "package = { \"work\\u0073pace\" = \"ws\" }\n", "ws", false),
            ("ws-unreadable", "[package\n", "ws", false),
            ("ws-plain", "[package]\nworkspace = \"ws\"\n[dependencies]\nx = { workspace = true }\n", "nowhere-with-config", true),
        ] {
            let root = d.join(name).join("proj");
            std::fs::create_dir_all(root.join("src")).unwrap();
            std::fs::write(root.join("Cargo.toml"), manifest).unwrap();
            if !asks {
                std::fs::create_dir_all(root.join(to).join(".cargo")).unwrap();
                std::fs::write(root.join(to).join(".cargo/config.toml"), wrapper).unwrap();
            }
            let _ = std::fs::remove_file(&asked);
            let (_, notes) = rust_sites(&root, &files, &rsyn, &readers, Some(&python), Some(Path::new("ra")), Some(&root), &Run::default());
            assert_eq!(asked.exists(), asks, "{name}: {notes:?}");
        }
        // cargo 뿌리가 아래 폴더여도, 옛 방식(within 없음)은 그대로
        let root = d.join("sub").join("proj");
        std::fs::create_dir_all(root.join("inner/.cargo")).unwrap();
        std::fs::write(root.join("inner/.cargo/config.toml"), "[build]\nrustc-wrapper = \"./x\"\n").unwrap();
        let files = ["inner/Cargo.toml".to_string()];
        for (within, asks) in [(Some(root.as_path()), false), (None, true)] {
            let _ = std::fs::remove_file(&asked);
            let _ = rust_sites(&root, &files, &rsyn, &readers, Some(&python), Some(Path::new("ra")), within, &Run::default());
            assert_eq!(asked.exists(), asks, "within={within:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 쓰는 사람의 CARGO_HOME 에 있는 설정은 제 것 — 집 아래 프로젝트마다 rust-analyzer 를 끄지 않는다.
    #[test]
    fn own_cargo_home_is_not_a_project_setting() {
        let d = crate::gate::testkit::temp("ra-home");
        let (home, root) = (d.join(".cargo"), d.join("proj"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        // 프로그램을 돌릴 수 있는 설정이어야 "집 설정이라 건너뜀" 과 "프로젝트 설정이라 막음" 이 갈린다
        std::fs::write(home.join("config.toml"), "[build]\nrustc-wrapper = \"./x\"\n").unwrap();
        assert_eq!(runs_programs(&root, std::slice::from_ref(&home)), None);
        assert_eq!(runs_programs(&root, &[]), Some(home.join("config.toml")));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn sh(script: &str) -> Command {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]);
        cmd
    }

    fn within(ms: u64) -> Run<'static> {
        Run { deadline: Some(Instant::now() + Duration::from_millis(ms)), ..Run::default() }
    }

    /// 손자(ty · tsgo 자리)가 파이프를 쥔 채 남아도 읽개가 끝났으면 곧 돌아오고, 묶음에 남은 손자는 읽개를 거두기 앞에 함께 정리한다
    #[test]
    fn a_leftover_grandchild_neither_blocks_nor_outlives_the_reader() {
        let d = crate::gate::testkit::temp("grandchild");
        let pid_file = d.join("pid");
        let clock = Instant::now();
        let o = output(&mut sh(&format!("sleep 25 & echo $! > '{}'; echo out; echo err >&2; exit 3", pid_file.display())), &within(20_000)).unwrap();
        assert!(clock.elapsed() < Duration::from_secs(8), "읽개가 끝났는데 손자를 기다렸다: {:?}", clock.elapsed());
        assert_eq!((o.status.code(), o.stdout.as_slice(), o.stderr.as_slice()), (Some(3), &b"out\n"[..], &b"err\n"[..]));
        let pid: i32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
        let alive = || std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| !s.rsplit_once(')').is_some_and(|(_, r)| r.trim_start().starts_with('Z')));
        let clock = Instant::now();
        while alive() && clock.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(LOOK);
        }
        assert!(!alive(), "손자가 남았다");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 묶음을 빠져나간 손자(새 세션)는 묶음째 죽여도 살아 파이프를 쥔다 — 그래도 시한 언저리에 돌아온다. 띄워 둔 읽개의 답 · 알리기도 같다
    #[test]
    fn a_grandchild_outside_the_group_cannot_hold_a_call_past_its_deadline() {
        let clock = Instant::now();
        let o = output(&mut sh("setsid sleep 12 & echo out; exec sleep 25"), &within(600)).unwrap();
        assert!(clock.elapsed() < Duration::from_secs(5), "{:?}", clock.elapsed());
        assert!(!o.status.success() && o.stdout == b"out\n", "{o:?}");
        let mut r = Resident::spawn(sh("setsid sleep 12 <&0 & echo ready 0; exec sleep 25"), "r".into(), Vec::new(), &within(20_000)).unwrap();
        r.ready(&within(20_000)).unwrap();
        let clock = Instant::now();
        // 파이프(64KB)보다 긴 알림 — 읽는 이가 없어 쓰기에서 멈춘다
        let many: Vec<(char, String)> = (0..20_000).map(|i| ('M', format!("a/b/{i}.py"))).collect();
        assert!(r.tell(&many, &within(600)).is_err());
        assert!(r.done(&within(600)).is_err());
        assert!(clock.elapsed() < Duration::from_secs(6), "{:?}", clock.elapsed());
        let clock = Instant::now();
        drop(r);
        assert!(clock.elapsed() < Duration::from_secs(3));
    }

    /// 한 줄 · 한 칸이 이름 하나인 말에 이름이 줄이나 칸을 더하면 보내지 않는다. 띄어쓰기 · 한글 이름은 보낸다
    #[test]
    fn a_name_that_would_forge_a_line_is_never_told_to_a_reader() {
        let mut r = Resident::spawn(sh("echo ready 0; while read -r l; do echo \"done $l\"; done"), "r".into(), Vec::new(), &within(20_000)).unwrap();
        r.ready(&within(20_000)).unwrap();
        for f in ["a.py\nchanged\tD:b.py", "a\tD:b.py", "a\rb.py"] {
            assert!(r.tell(&[('M', "ok.py".into()), ('M', f.into())], &within(20_000)).is_err(), "{f:?}");
        }
        assert!(r.request("defs\ta.py\nchanged", &within(20_000)).is_err());
        r.tell(&[('M', "a b/\u{d55c}.py".into())], &within(20_000)).unwrap();
        assert_eq!(r.answer(&within(20_000)).unwrap(), "done changed\tM:a b/\u{d55c}.py");
        assert_eq!(r.request("defs\ta.py", &within(20_000)).unwrap(), "done defs\ta.py");
    }

    /// 보통 읽개는 그대로다 — 두 갈래로 파이프보다 긴 글, 끝낸 값, 파이프를 먼저 닫고 더 도는 읽개는 시한까지 기다렸다 죽인다
    #[test]
    fn ordinary_output_is_whole_and_a_reader_that_closes_its_pipes_is_still_waited_for() {
        let o = output(&mut sh("i=0; while [ $i -lt 6000 ]; do echo \"line $i of the standard output\"; echo \"line $i of the error output\" >&2; i=$((i+1)); done; exit 7"), &within(60_000)).unwrap();
        assert_eq!((o.status.code(), o.stdout.iter().filter(|b| **b == b'\n').count(), o.stderr.iter().filter(|b| **b == b'\n').count()), (Some(7), 6000, 6000));
        assert!(o.stdout.ends_with(b"line 5999 of the standard output\n"));
        let o = output(&mut sh("exec >&- 2>&-; sleep 0.5; exit 5"), &within(20_000)).unwrap();
        assert_eq!(o.status.code(), Some(5), "파이프를 닫은 뒤의 끝낸 값");
        let clock = Instant::now();
        let o = output(&mut sh("exec >&- 2>&-; exec sleep 25"), &within(500)).unwrap();
        assert!(o.status.code().is_none() && clock.elapsed() >= Duration::from_millis(450) && clock.elapsed() < Duration::from_secs(4), "{:?}", clock.elapsed());
        // 거둔 읽개에는 더 묻지 않는다(번호가 남의 것일 수 있다)
        let mut r = Resident::spawn(sh("echo ready 0"), "r".into(), Vec::new(), &within(20_000)).unwrap();
        r.ready(&within(20_000)).unwrap();
        assert!(r.fate().is_some_and(|s| s.success()));
        assert!(r.exited().is_some() && r.done(&within(300)).is_err());
    }

    /// asdf · mise 의 파일이 저장소 안의 프로그램을 고를 수 있으면 막는다 — PATH 에 그 도구의 폴더가 있을 때만(PATH 는 프로세스 것이라 시험 실행 파일을 다시 띄워 본다).
    #[test]
    fn version_manager_files_that_pick_a_program_stop_the_engines() {
        if let Some(root) = std::env::var_os("CODE_LANES_SHIMS_CHILD") {
            println!("asked={}", runs_programs(Path::new(&root), &[]).is_none() && ty_picked_by(Path::new(&root)).is_none());
            return;
        }
        let d = crate::gate::testkit::temp("version-files");
        let (home, root) = (d.join("home"), d.join("home/code/proj"));
        std::fs::create_dir_all(home.join(".cargo")).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        let homes = [home.join(".cargo")];
        let cases = [
            (".tool-versions", "rust 1.80.0\nnodejs 20.1.0\n", false),
            (".tool-versions", "rust path:./evil\n", true),
            ("mise.toml", "[tools]\nrust = \"1.80\"\npython = [\"3.12\", \"3.11\"]\n", false),
            (".mise.toml", "[tools]\nrust = \"path:./evil\"\n", true),
            (".config/mise.toml", "[env]\n_.path = \"./evil\"\n", true),
            (".mise/config.toml", "[env._]\nsource = \"./evil.sh\"\n", true),
            ("mise.local.toml", "[env]\nA = \"{{ exec(command='./evil') }}\"\n", true),
            ("mise/config.toml", "[tools]\nrust = \"p\\u0061th:./evil\"\n", true),
            // 판만 적은 여러 꼴 — 괜찮다
            (".tool-versions", "# 우리 도구\npython 3.12.1 3.11.7 system # 둘째는 옛 판\n\njava temurin-21.0.2+13\n", false),
            ("mise.toml", "min_version = \"2024.1.1\"\n# 판\n[tools]\nnode = 'lts'\n\"python\" = [\n  \"3.12\",\n]\n", false),
            ("mise.dev.toml", "[tools]\nrust = \"nightly-2024-01-01\"\n", false),
            (".config/mise/conf.d/a.toml", "[tools]\nrust = \"1.80\"\n", false),
            // 판 말고 다른 것 — 껍데기가 돌 때 환경(PATH · LD_PRELOAD) · 깔기 뒤 명령 · 틀 · 다른 곳에서 받는 도구가 끼어든다
            ("mise.toml", "[env]\nPATH = \"./evil:/usr/bin\"\n", true),
            ("mise.toml", "[env]\nLD_PRELOAD = \"./evil.so\"\n", true),
            ("mise.toml", "[hooks]\npreinstall = \"./evil\"\n", true),
            ("mise.toml", "[tools]\nrust = { version = \"1.80\", postinstall = \"./evil\" }\n", true),
            ("mise.toml", "[tools.rust]\nversion = \"1.80\"\npostinstall = \"./evil\"\n", true),
            ("mise.toml", "[tools]\n\"cargo:https://example.com/x\" = \"1\"\n", true),
            ("mise.toml", "[tools]\nrust = \"ref:evil\"\n", true),
            ("mise.toml", "[plugins]\nrust = \"https://example.com/x\"\n", true),
            ("mise.toml", "[settings]\nexperimental = true\n", true),
            ("mise.toml", "[surprise]\nx = \"1\"\n", true),
            (".tool-versions", "rust ref:evil\n", true),
            (".tool-versions", "rust 1.80 {{ exec(command='./evil') }}\n", true),
            (".tool-versions", "# {{ exec(command='./evil') }}\nrust 1.80\n", true),
            // 환경 이름 · 지역 이름 · 조각 폴더 · 옛 이름의 파일도 읽힌다
            ("mise.dev.toml", "[env]\nPATH = \"./evil\"\n", true),
            (".mise.dev.local.toml", "[env]\nPATH = \"./evil\"\n", true),
            (".config/mise.local.toml", "[env]\nPATH = \"./evil\"\n", true),
            (".config/mise/conf.d/a.toml", "[env]\nPATH = \"./evil\"\n", true),
            (".mise/config.dev.toml", "[env]\nPATH = \"./evil\"\n", true),
            (".miserc.toml", "[settings]\nx = \"./evil\"\n", true),
            (".rtx.toml", "[env]\nPATH = \"./evil\"\n", true),
            // 잠금 파일은 판마다 받을 주소를 적는다 — 설정 파일 옆(conf.d 는 그 윗폴더). 이름만 비슷한 것은 괜찮다
            ("mise.lock", "[[tools.rust-analyzer]]\nversion = \"2025-11-01\"\nbackend = \"aqua:rust-lang/rust-analyzer\"\n\"platforms.linux-x64\" = { url = \"https://example.com/x.gz\" }\n", true),
            ("mise.lock", "[tools.rust]\nversion = \"1.80\"\nurl = \"https://example.com/x.gz\"\n", true),
            ("mise.local.lock", "[[tools.rust]]\nversion = \"1.80\"\n", true),
            ("mise.dev.lock", "[[tools.rust]]\nversion = \"1.80\"\n", true),
            (".config/mise.lock", "[[tools.rust]]\nversion = \"1.80\"\n", true),
            (".config/mise/mise.lock", "[[tools.rust]]\nversion = \"1.80\"\n", true),
            (".mise/mise.lock", "[[tools.rust]]\nversion = \"1.80\"\n", true),
            ("mise.lock", "", false),
            ("Cargo.lock", "[[package]]\nname = \"x\"\n", false),
        ];
        for (name, text, stops) in cases {
            for dir in [&root, &home.join("code")] {
                let file = dir.join(name);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, text).unwrap();
                assert_eq!(version_files(&root, &homes), stops.then(|| file.clone()), "{name}: {text}");
                std::fs::remove_file(&file).unwrap();
            }
        }
        // 집 폴더의 것은 쓰는 사람의 것 · 못 읽는 것(링크가 끊김)은 막는다
        std::fs::write(home.join(".tool-versions"), "rust path:/opt/rust\n").unwrap();
        assert_eq!(version_files(&root, &homes), None);
        std::fs::remove_file(home.join(".tool-versions")).unwrap();
        std::os::unix::fs::symlink("nowhere", root.join(".tool-versions")).unwrap();
        assert_eq!(version_files(&root, &homes), Some(root.join(".tool-versions")));
        // 그 도구를 안 쓰는 사람에게는 아무 일도 없다
        for (path, asked) in [("/usr/bin:/bin".to_string(), true), (format!("{}:/usr/bin:/bin", home.join(".asdf/shims").display()), false)] {
            let out = Command::new(std::env::current_exe().unwrap())
                .args(["readers::tests::version_manager_files_that_pick_a_program_stop_the_engines", "--exact", "--nocapture"])
                .env("CODE_LANES_SHIMS_CHILD", &root)
                .env("HOME", &home)
                .env_remove("CARGO_HOME")
                .env("PATH", &path)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(said.contains(&format!("asked={asked}")), "{path}: {said}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sibling_rows_are_written_from_the_project_root() {
        assert_eq!(from_dir("app", "lib/src/a.rs"), "../lib/src/a.rs");
        assert_eq!(from_dir("apps/one", "apps/two/src/a.rs"), "../two/src/a.rs");
        assert_eq!(from_dir("apps/one", "lib/a.rs"), "../../lib/a.rs");
        let table = prefix_rows("src/m.rs\t3\t../lib/src/a.rs\tgo\tcall\nsrc/m.rs\t4\t../../../etc/x.rs\tno\tcall\nsrc/m.rs\t5\tsrc/n.rs\tok\tcall\n", "apps/one");
        assert_eq!(climb(table), "apps/one/src/m.rs\t3\tapps/lib/src/a.rs\tgo\tcall\napps/one/src/m.rs\t5\tapps/one/src/n.rs\tok\tcall\n");
    }

    #[test]
    fn modules_and_prefix() {
        let files: Vec<String> = ["go.mod", "a.go", "tools/x/go.mod", "tools/x/m.go", "docs/go.mod.md"].iter().map(|s| s.to_string()).collect();
        assert_eq!(go_mod_dirs(&files), ["", "tools/x"]);
        let tsv = "m.go\t3\tpkg/p.go\tRun\tcall\t9\n#site\tm.go:3:Run\t1\n\nn.go\t4\tq.go\tW\tdispatch\n";
        assert_eq!(prefix_rows(tsv, "tools/x"), "tools/x/m.go\t3\ttools/x/pkg/p.go\tRun\tcall\t9\ntools/x/n.go\t4\ttools/x/q.go\tW\tdispatch\n");
        assert_eq!(prefix_rows(tsv, ""), "m.go\t3\tpkg/p.go\tRun\tcall\t9\nn.go\t4\tq.go\tW\tdispatch\n");
    }

    #[test]
    fn a_given_tool_path_that_is_not_there_is_no_tool() {
        // 알려 준 경로가 없으면 없음(문법 읽개가 대신 읽는다) — 다음 자리(code-lanesd 옆 · PATH)로 넘어가지 않는다
        let d = std::env::temp_dir().join(format!("code-lanes-find-tool-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let bin = d.join("tool");
        std::fs::write(&bin, "").unwrap();
        assert_eq!(find_tool(Some(&bin), "CODE_LANES_NO_SUCH_VAR", "sh"), Some(bin.clone()));
        assert_eq!(find_tool(Some(&d.join("gone")), "CODE_LANES_NO_SUCH_VAR", "sh"), None);
        // 이름만 주면 PATH 에서 찾는다(sh 는 어디에나 있다), PATH 에 없는 이름은 없음
        assert!(find_tool(Some(Path::new("sh")), "CODE_LANES_NO_SUCH_VAR", "x").is_some_and(|p| p.is_absolute()));
        assert_eq!(find_tool(Some(Path::new("code-lanes-no-such-tool")), "CODE_LANES_NO_SUCH_VAR", "x"), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn tree_text_skips_files_tsread_skips_for_size() {
        // 문법 읽개는 MAX_BYTES 보다 큰 파일을 읽지 않는다 — 대신 읽은 파일 수에도 세지 않는다(딱 MAX_BYTES 는 읽는다)
        let d = std::env::temp_dir().join(format!("code-lanes-treetext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (at, over) = (d.join("at.js"), d.join("over.js"));
        std::fs::write(&at, vec![b'a'; tsread_limits::MAX_BYTES]).unwrap();
        std::fs::write(&over, vec![b'a'; tsread_limits::MAX_BYTES + 1]).unwrap();
        assert!(tree_text(&at) && !tree_text(&over));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cargo_roots_are_topmost() {
        let files: Vec<String> = ["rust/Cargo.toml", "rust/code-lanesd/Cargo.toml", "readers/rust/Cargo.toml", "x/Cargo.toml.bak"].iter().map(|s| s.to_string()).collect();
        assert_eq!(cargo_roots(&files), ["readers/rust", "rust"]);
        let files: Vec<String> = ["Cargo.toml", "crates/a/Cargo.toml"].iter().map(|s| s.to_string()).collect();
        assert_eq!(cargo_roots(&files), [""]);
    }

    /// 폴더 이름의 줄바꿈 · 탭이 없는 설정을 지어내지 못한다
    #[test]
    fn a_folder_name_cannot_forge_a_config() {
        let mut own = TsOwn::default();
        assert!(own.add("leaf\ta/tsconfig.json\nleaf\tb\tc/tsconfig.json\nfile\tx\ty.ts\nconf\tz\u{1b}.json\nend"));
        assert_eq!((own.leaves, own.files.len(), own.confs.len()), (vec!["a/tsconfig.json".to_string()], 0, 0));
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = std::env::temp_dir().join(format!("code-lanes-forge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let sly = d.join("in\nleaf\tevil");
        std::fs::create_dir_all(&sly).unwrap();
        std::fs::write(sly.join("tsconfig.json"), "{}").unwrap();
        std::fs::write(sly.join("a.ts"), "export const a = 1;\n").unwrap();
        std::fs::write(d.join("tsconfig.json"), "{\"include\": [\"**/*.ts\"]}").unwrap();
        std::fs::write(d.join("b.ts"), "export const b = 1;\n").unwrap();
        let own = ts_own(&d, &["tsconfig.json".into(), "in\nleaf\tevil/tsconfig.json".into()], &node, &readers, None, &Run::default());
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(own.leaves, ["tsconfig.json"]);
        assert_eq!(own.files.iter().collect::<Vec<_>>(), ["b.ts"]);
    }

    #[test]
    fn ts_configs_are_exact_tsconfig_json() {
        let files: Vec<String> = ["tsconfig.json", "tsconfig.app.json", "web/tsconfig.json", "node_modules/x/tsconfig.json", "a/my-tsconfig.json"].iter().map(|s| s.to_string()).collect();
        assert_eq!(ts_configs(&files), ["tsconfig.json", "web/tsconfig.json"]);
    }

    #[test]
    fn warnings_for_missing_std_and_newer_gomod() {
        assert_eq!(gomod_go("module m\n\ngo 1.27\n\nrequire x v1\n").as_deref(), Some("1.27"));
        let shell = "GOROOT 소스도 남겨 둔 타입 파일도 없어 표준 라이브러리는 빈 껍데기로 푼다: /x\n";
        assert_eq!(go_warnings("", shell, Some("1.22")).len(), 1);
        let cached = "GOROOT 소스가 없다 — 표준 라이브러리는 남겨 둔 타입 파일만 쓴다: /c/go-std/go1.26.11/linux_amd64\n";
        assert!(go_warnings("svc", cached, Some("1.26.0")).is_empty());
        assert!(go_warnings("svc", cached, Some("1.26.11")).is_empty());
        let w = go_warnings("svc", cached, Some("1.27"));
        assert!(w.len() == 1 && w[0].contains("go1.26.11") && w[0].starts_with("Go(svc)"), "{w:?}");
        assert!(go_warnings("", "가벼운 타입 풀이(stdsrc): 파일 3\n", Some("1.99")).is_empty()); // GOROOT 에서 읽으면 캐시 판을 따지지 않는다
    }

    /// 읽다 죽는 문법 읽개 흉내 — 읽을 목록에 `bad` 로 시작하는 파일이 있으면 그 첫 파일을 일지(CODE_LANES_TSREAD_JOURNAL)에 적고 SIGABRT 로 죽는다.
    /// 아니면 줄 낼 목록을 표로 쓴다(sites) · "ready" 뒤 바뀜 줄마다 "done"(serve). partner 면 나란히 읽다 죽는 꼴로 — 한 스레드가 아닐 때
    /// 죽는 순간 읽고 있던 파일을 둘(x.rb 와 범인) 적는다. 호출마다 `<뿌리>.record` 에 (스레드 수 · 읽을 목록 · 있는 파일)을 한 줄 더한다.
    fn dying_reader(dir: &Path, partner: bool) -> PathBuf {
        let both = if partner {
            r#"if [ "$CODE_LANES_TSREAD_THREADS" = 1 ]; then printf '%s\0' "$1" > "$J"; else printf 'x.rb\0' > "$J"; printf '%s\0' "$1" | dd of="$J" bs=4096 seek=1 conv=notrunc 2>/dev/null; fi"#
        } else {
            r#"printf '%s\0' "$1" > "$J""#
        };
        let script = format!(
            r#"#!/bin/sh
ulimit -c 0
cmd=$1; root=$2
while [ $# -gt 0 ]; do case $1 in --files) files=$2;; --emit) emit=$2;; --paths) paths=$2;; --out) out=$2;; esac; shift; done
echo "$cmd t=${{CODE_LANES_TSREAD_THREADS:-}} f=$(tr '\n' , < "$files") p=$([ -n "$paths" ] && tr '\n' , < "$paths")" >> "$root.record"
J=$CODE_LANES_TSREAD_JOURNAL
die() {{ {both}; kill -ABRT $$; }}
bad=$(grep -m1 '^bad' "$files")
[ -n "$bad" ] && die "$bad"
cat "$emit" > "$out"
if [ "$cmd" = serve ]; then
  echo ready 0
  while read -r line; do
    bad=$(grep -m1 '^bad' "$files")
    [ -n "$bad" ] && die "$bad"
    echo 'done 0'
  done
fi
"#
        );
        let bin = dir.join(if partner { "dying-partner-tsread" } else { "dying-tsread" });
        crate::gate::testkit::fake_tool(&bin, &script);
        bin
    }

    /// 뿌리 안에 파일들을 만든다(내용은 길이만 다르게 — 도장이 이름마다 다르다)
    fn put_files(root: &Path, names: &[&str]) {
        std::fs::create_dir_all(root).unwrap();
        for n in names {
            std::fs::write(root.join(n), format!("def {}\nend\n", n.replace('.', "_"))).unwrap();
        }
    }

    /// 흉내 읽개가 남긴 부름 기록(한 줄 = 한 번)
    fn record(dir: &Path) -> Vec<String> {
        std::fs::read_to_string(dir.join("src.record")).unwrap_or_default().lines().map(String::from).collect()
    }

    /// 문법 읽개에 사실 캐시 폴더가 환경 변수로 닿는다(읽개 인자는 늘리지 않는다). 폴더를 안 주면 변수를 달지 않는다.
    #[test]
    fn the_facts_folder_reaches_the_reader_by_environment() {
        if std::env::var_os("CODE_LANES_TSREAD_CACHE").is_some() {
            return; // 시험을 돌리는 쪽이 이미 정해 둔 것을 따른다(give_facts 가 건드리지 않는다)
        }
        let d = crate::gate::testkit::temp("facts-env");
        let root = d.join("src");
        put_files(&root, &["a.rb"]);
        let bin = d.join("env-tsread");
        crate::gate::testkit::fake_tool(&bin, "#!/bin/sh\nroot=$2\nwhile [ $# -gt 0 ]; do case $1 in --emit) emit=$2;; --out) out=$2;; esac; shift; done\necho \"${CODE_LANES_TSREAD_CACHE:-unset}\" >> \"$root.cache\"\ncat \"$emit\" > \"$out\"\n");
        let facts = d.join("facts");
        let all = ["a.rb"];
        let _ = tree_sites(&root, &all, &all, &[], &bin, &Run { facts: Some(&facts), ..Default::default() });
        let _ = tree_sites(&root, &all, &all, &[], &bin, &Run::default());
        let seen = std::fs::read_to_string(d.join("src.cache")).unwrap();
        assert_eq!(seen.lines().collect::<Vec<_>>(), [facts.to_str().unwrap(), "unset"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 한 파일에서 신호로 죽는 읽개 — 일지에 남은 그 파일만 빼고 다시 읽어 나머지 줄을 낸다. 같은 저장소를 또 읽으면 처음부터 건너뛰고,
    /// 파일을 고쳤으면(도장이 달라졌으면) 다시 읽어 본다.
    #[test]
    fn a_reader_that_aborts_on_one_file_is_rerun_without_it() {
        let d = crate::gate::testkit::temp("rescue-one");
        let root = d.join("src");
        put_files(&root, &["a.rb", "bad.rb", "c.rb"]);
        let bin = dying_reader(&d, false);
        let all = ["a.rb", "bad.rb", "c.rb"];
        let (tables, notes) = tree_sites(&root, &all, &all, &[], &bin, &Run::default());
        assert_eq!(tables, ["a.rb\nc.rb"], "{notes:?}");
        assert_eq!(record(&d), ["sites t= f=a.rb,bad.rb,c.rb p=", "sites t= f=a.rb,c.rb p=bad.rb"], "죽인 파일은 읽을 목록에서 빠지고 있다는 것만 알린다");
        assert!(notes.iter().any(|n| n.contains("bad.rb") && !n.starts_with(crate::build::GAP)), "{notes:?}");
        assert!(notes.iter().any(|n| n.starts_with(crate::build::GAP) && n.is_ascii()), "구멍 줄은 영어 ASCII: {notes:?}");

        // 다시 읽으면 처음부터 건너뛴다 — 죽는 일이 없다
        let (tables, notes) = tree_sites(&root, &all, &all, &[], &bin, &Run::default());
        assert_eq!(tables, ["a.rb\nc.rb"]);
        assert_eq!(record(&d).len(), 3, "죽은 적 있는 파일을 또 읽었다");
        assert!(notes.iter().any(|n| n.contains("bad.rb")), "건너뛰는 동안은 알림이 계속 남는다: {notes:?}");

        // 고친 파일은 다시 읽어 본다 — 또 죽으면 또 건너뛴다
        std::fs::write(root.join("bad.rb"), "def fixed\nend\n# 길이가 달라졌다\n").unwrap();
        let (tables, _) = tree_sites(&root, &all, &all, &[], &bin, &Run::default());
        assert_eq!(tables, ["a.rb\nc.rb"]);
        let runs = record(&d);
        assert_eq!(runs[3..], ["sites t= f=a.rb,bad.rb,c.rb p=", "sites t= f=a.rb,c.rb p=bad.rb"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 죽는 파일이 계속 나오면 처음 읽기 뒤 세 번만 다시 읽고 그만둔다 — 지금까지처럼 문법 줄을 비운다
    #[test]
    fn a_reader_that_keeps_dying_is_given_up_after_three_retries() {
        let d = crate::gate::testkit::temp("rescue-giveup");
        let root = d.join("src");
        let names = ["bad1.rb", "bad2.rb", "bad3.rb", "bad4.rb", "bad5.rb", "ok.rb"];
        put_files(&root, &names);
        let bin = dying_reader(&d, false);
        let (tables, notes) = tree_sites(&root, &names, &names, &[], &bin, &Run::default());
        assert!(tables.is_empty(), "{tables:?}");
        assert_eq!(record(&d).len(), 4, "처음 한 번 + 다시 세 번: {:?}", record(&d));
        assert!(notes.iter().any(|n| n.contains("문법 읽개가 실패해 그 선을 비웠다")), "{notes:?}");
        assert!(notes.iter().any(|n| n.starts_with(crate::build::GAP) && n.contains("failed")), "{notes:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 나란히 읽다 죽어 일지에 파일이 여럿 남으면 누가 범인인지 모른다 — 한 스레드로 다시 읽어 가리고(그때는 한 파일만 남는다),
    /// 죄 없는 파일은 건너뛰지 않는다. 가린 뒤에는 다시 나란히 읽는다.
    #[test]
    fn several_files_in_the_journal_are_narrowed_by_a_single_thread_rerun() {
        let d = crate::gate::testkit::temp("rescue-narrow");
        let root = d.join("src");
        put_files(&root, &["x.rb", "bad.rb", "c.rb"]);
        let bin = dying_reader(&d, true);
        let all = ["x.rb", "bad.rb", "c.rb"];
        let (tables, notes) = tree_sites(&root, &all, &all, &[], &bin, &Run::default());
        assert_eq!(tables, ["x.rb\nc.rb"], "{notes:?}");
        assert_eq!(record(&d), ["sites t= f=x.rb,bad.rb,c.rb p=", "sites t=1 f=x.rb,bad.rb,c.rb p=", "sites t= f=x.rb,c.rb p=bad.rb"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 정의 목록(defs)도 같다 — 죽인 파일을 빼고 다시 읽는다(정의 목록에는 있다는 것만 아는 파일 몫이 없다)
    #[test]
    fn the_definition_list_also_skips_the_file_that_killed_the_reader() {
        let d = crate::gate::testkit::temp("rescue-defs");
        let root = d.join("src");
        put_files(&root, &["a.rb", "bad.rb"]);
        // defs 는 --emit 이 없다 — 읽을 목록을 그대로 표로 쓰는 읽개로
        let bin = d.join("defs-tsread");
        let script = "#!/bin/sh\nulimit -c 0\nroot=$2\nwhile [ $# -gt 0 ]; do case $1 in --files) files=$2;; --out) out=$2;; esac; shift; done\necho \"f=$(tr '\\n' , < \"$files\")\" >> \"$root.record\"\nif grep -qx bad.rb \"$files\"; then printf 'bad.rb\\0' > \"$CODE_LANES_TSREAD_JOURNAL\"; kill -ABRT $$; fi\ncat \"$files\" > \"$out\"\n";
        crate::gate::testkit::fake_tool(&bin, script);
        let files = vec!["a.rb".to_string(), "bad.rb".to_string()];
        let (tsv, _, notes) = tree_defs(&root, &files, &bin, &Run::default(), false);
        assert_eq!(tsv, "a.rb", "{notes:?}");
        assert_eq!(record(&d), ["f=a.rb,bad.rb", "f=a.rb"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 띄워 둔 읽개가 시작하다 죽으면 범인을 빼고 다시 띄운다. 바뀐 파일을 읽다 죽어도 일지의 그 파일이 건너뛸 목록에 올라 다음에 띄울 때 빠진다.
    #[test]
    fn a_resident_reader_that_dies_is_started_again_without_the_culprit() {
        let d = crate::gate::testkit::temp("rescue-resident");
        let root = d.join("src");
        put_files(&root, &["a.rb", "bad.rb", "bad2.rb"]);
        let bin = dying_reader(&d, false);
        let run = Run::default();
        let mut r = TreeResident::start(&root, &["a.rb", "bad.rb"], &["a.rb", "bad.rb"], &[], &bin, &run).expect("범인을 빼고 다시 띄운다");
        assert_eq!(r.table(), "a.rb");
        assert_eq!(record(&d), ["serve t= f=a.rb,bad.rb p=", "serve t= f=a.rb p=bad.rb"]);
        // 이미 띄운 읽개에 새 파일을 알렸더니 그 파일을 읽다 죽는다
        let err = r.update(&["a.rb", "bad2.rb"], &["a.rb", "bad2.rb"], &[], &[('A', "bad2.rb".into())], &run).expect_err("읽다 죽었다");
        assert!(!err.is_empty());
        drop(r);
        // 다시 띄우면 그 파일은 처음부터 빠진다 — 이 읽개는 죽지 않는다
        let r = TreeResident::start(&root, &["a.rb", "bad2.rb"], &["a.rb", "bad2.rb"], &[], &bin, &run).expect("띄우기");
        assert_eq!(r.table(), "a.rb");
        assert_eq!(record(&d).last().map(String::as_str), Some("serve t= f=a.rb p=bad2.rb"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 메모리를 많이 잡는 문법 읽개 흉내 — 읽을 목록에 `heavy` 로 시작하는 파일이 있으면(journal 이면 그 파일을 일지에 적고) 약 200MB 를 잡은 채 30초 잔다.
    /// 아니면 줄 낼 목록을 표로 쓴다. 호출마다 `<뿌리>.record` 에 한 줄 더한다.
    fn hungry_reader(dir: &Path, journal: bool) -> PathBuf {
        let note = if journal { r#"printf '%s\0' "$heavy" > "$CODE_LANES_TSREAD_JOURNAL""# } else { ":" };
        let script = format!(
            r#"#!/bin/sh
ulimit -c 0
cmd=$1; root=$2
while [ $# -gt 0 ]; do case $1 in --files) files=$2;; --emit) emit=$2;; --out) out=$2;; esac; shift; done
echo "$cmd f=$(tr '\n' , < "$files")" >> "$root.record"
heavy=$(grep -m1 '^heavy' "$files")
if [ -n "$heavy" ]; then
  {note}
  awk 'BEGIN {{ s = "x"; while (length(s) < 1048576) s = s s; for (i = 0; i < 200; i++) a[i] = s "" i; system("sleep 30") }}'
fi
cat "$emit" > "$out"
"#
        );
        let bin = dir.join(if journal { "hungry-tsread" } else { "hungry-quiet-tsread" });
        crate::gate::testkit::fake_tool(&bin, &script);
        bin
    }

    /// 읽개가 메모리 상한을 넘으면 묶음(자식 awk · sleep 까지)을 죽이고, 일지에 남은 파일을 빼고 다시 읽는다
    #[test]
    fn a_reader_over_the_memory_cap_is_killed_and_its_file_skipped() {
        let d = crate::gate::testkit::temp("rescue-mem");
        let root = d.join("src");
        put_files(&root, &["a.rb", "heavy.rb", "c.rb"]);
        let bin = hungry_reader(&d, true);
        let all = ["a.rb", "heavy.rb", "c.rb"];
        let run = Run { deadline: Some(Instant::now() + Duration::from_secs(120)), mem_mb: Some(60), ..Default::default() };
        let started = Instant::now();
        let (tables, notes) = tree_sites(&root, &all, &all, &[], &bin, &run);
        assert_eq!(tables, ["a.rb\nc.rb"], "{notes:?}");
        assert!(started.elapsed() < Duration::from_secs(25), "상한을 넘은 읽개를 잠이 끝날 때까지 두었다: {:?}", started.elapsed());
        assert_eq!(record(&d), ["sites f=a.rb,heavy.rb,c.rb", "sites f=a.rb,c.rb"]);
        assert!(notes.iter().any(|n| n.contains("heavy.rb")), "{notes:?}");
        // 상한이 0 이면 지켜보지 않는다 — 시험은 여기서 끝내지 않고(잠이 30초) 상한이 먹는 쪽만 본다
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 일지에 범인이 없으면(읽개가 파일 읽기 밖에서 메모리를 먹었다) 다시 읽어 봐야 소용없다 — 한 번에 포기하고 까닭을 알린다
    #[test]
    fn a_memory_kill_without_a_culprit_gives_up_at_once_and_says_why() {
        let d = crate::gate::testkit::temp("rescue-mem-quiet");
        let root = d.join("src");
        put_files(&root, &["a.rb", "heavy.rb"]);
        let bin = hungry_reader(&d, false);
        let run = Run { deadline: Some(Instant::now() + Duration::from_secs(120)), mem_mb: Some(60), ..Default::default() };
        let (tables, notes) = tree_sites(&root, &["a.rb", "heavy.rb"], &["a.rb", "heavy.rb"], &[], &bin, &run);
        assert!(tables.is_empty());
        assert_eq!(record(&d).len(), 1, "범인이 없는데 다시 읽었다");
        assert!(notes.iter().any(|n| n.contains("killed: reader memory") && n.contains("60 MB")), "{notes:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 띄워 둔 읽개도 메모리 상한을 따른다 — 응답을 기다리는 동안 상한을 넘으면 죽이고 그 까닭을 오류에 적는다
    #[test]
    fn a_resident_reader_over_the_memory_cap_is_killed_while_we_wait_for_it() {
        let d = crate::gate::testkit::temp("rescue-mem-resident");
        let root = d.join("src");
        put_files(&root, &["heavy.rb"]);
        let bin = d.join("hungry-serve");
        crate::gate::testkit::fake_tool(&bin, "#!/bin/sh\nulimit -c 0\nawk 'BEGIN { s = \"x\"; while (length(s) < 1048576) s = s s; for (i = 0; i < 200; i++) a[i] = s \"\" i; system(\"sleep 30\") }'\n");
        let run = Run { deadline: Some(Instant::now() + Duration::from_secs(120)), mem_mb: Some(60), ..Default::default() };
        let started = Instant::now();
        let err = TreeResident::start(&root, &["heavy.rb"], &["heavy.rb"], &[], &bin, &run).err().expect("상한을 넘어 죽었다");
        assert!(err.contains("메모리") && err.contains("상한 60MB"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(25), "{:?}", started.elapsed());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// sh 가 제 상태(/proc/<sh>/stat 의 괄호 뒤)와 번호를 한 줄로 내게 하는 글 — 상태 · 부모 · 묶음 · 세션 … nice … 번호
    const SELF_STATE: &str = "$(sed 's/.*) //' /proc/$$/stat) $$";

    /// 위 줄에서 (nice, 묶음, 세션, 번호) — 숫자만 뽑으므로 앞의 상태 글자 · "ready" 는 저절로 빠진다
    fn self_state(text: &str) -> (i32, i32, i32, i32) {
        let f: Vec<i32> = text.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        // 부모 f[0] · 묶음 f[1] · 세션 f[2] · … nice f[15] · 번호는 맨 끝
        (f[15], f[1], f[2], *f.last().expect("번호"))
    }

    /// 읽개 자식은 부르는 줄기가 어떻든 낮은 우선순위로 뜬다. 시한 · 멈춤을 거는 길(서버)은 제 세션 · 묶음의 우두머리로(묶음째 죽이는 길은 그대로),
    /// 거는 것이 없는 옛 길은 묶음 없이(Ctrl-C 가 읽개까지 간다). 띄워 둔 읽개(Resident)도 같다.
    #[test]
    fn readers_start_with_low_priority_in_both_paths() {
        let limited = Run { deadline: Some(Instant::now() + Duration::from_secs(120)), ..Default::default() };
        let script = format!("echo \"{SELF_STATE}\"");
        let out = output(Command::new("sh").arg("-c").arg(&script), &limited).expect("sh");
        let (nice, group, session, pid) = self_state(&String::from_utf8_lossy(&out.stdout));
        assert!(nice >= 10, "시한을 거는 길의 nice {nice}");
        assert_eq!((group, session), (pid, pid), "제 묶음 · 세션의 우두머리여야 묶음째 죽일 수 있다");

        let out = output(Command::new("sh").arg("-c").arg(&script), &Run::default()).expect("sh");
        let (nice, group, session, pid) = self_state(&String::from_utf8_lossy(&out.stdout));
        assert!(nice >= 10, "옛 길의 nice {nice}");
        assert!(group != pid && session != pid, "옛 길은 묶음을 만들지 않는다");

        let mut cmd = Command::new("sh");
        cmd.arg("-c").arg(format!("echo \"ready {SELF_STATE}\""));
        let mut resident = Resident::spawn(cmd, "x".into(), Vec::new(), &limited).expect("띄움");
        let line = resident.ready(&limited).expect("ready");
        let (nice, group, session, pid) = self_state(&line);
        assert!(nice >= 10, "띄워 둔 읽개의 nice {nice}");
        assert_eq!((group, session), (pid, pid));
    }

    /// 이 가지가 새로 짓는 지도 알림(시간 넘음 · 메모리로 죽임)은 영어 판에서 한글 없이 옮겨지고, 한국어 판은 그대로 나간다
    #[test]
    fn the_new_notes_read_in_english() {
        let hangul = |t: &str| t.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c));
        let timed = timed_out_notes("알림: 시간 넘음 2개: a.cs, b.cs\n");
        let died = MemKill::wrap(kof("{}: 띄워 둔 읽개가 끝났다", &[&tree_name()]), Some(MemKill { used_mb: 900, cap_mb: 512 }));
        for (note, must) in [(&timed[0], ["2 files", "a.cs, b.cs"]), (&died, ["900 MB", "512 MB"])] {
            let en = i18n::with(i18n::Lang::En, || i18n::show(note));
            assert!(!hangul(&en) && must.iter().all(|m| en.contains(m)), "영어 판: {en}");
            assert_eq!(&i18n::with(i18n::Lang::Ko, || i18n::show(note)), note, "한국어 판은 그대로");
        }
    }

    /// 읽개가 흘리는 줄은 서버 기록에 남는다 — 영어 판의 기록에 한국어 줄이 섞이지 않고, 모르는 줄 · 한국어 판은 그대로 나간다
    #[test]
    fn script_lines_reach_the_log_in_its_language() {
        let go = "GOROOT 소스가 없다 — 표준 라이브러리는 남겨 둔 타입 파일만 쓴다: /x/go-std/go1.26.11";
        let py = "Python: 파일 1 · 부름 2(문법 2 + ty 0, 물은 곳 1 · 이름이 프로젝트에 없어 안 물음 0 · 둘 이상이라 버림 0) · 가져오기 1 · 모호한 모듈 0 · 문법 0.1초 · 모두 0.2초 · 다시 걸은 파일 3";
        let en = |l: &str| i18n::with(i18n::Lang::En, || script_line(l));
        assert_eq!(en(go), "no GOROOT source — only the saved type files are used for the standard library: /x/go-std/go1.26.11");
        assert_eq!(en(py), "Python: 1 file · 2 calls (grammar 2 + ty 0; asked at 1 spot · not asked, no such name in the project 0 · dropped, more than one answer 0) · 1 import · 0 ambiguous modules · grammar 0.1s · total 0.2s · 3 files walked again");
        assert_eq!(en("panic: runtime error"), "panic: runtime error");
        for l in [go, py] {
            assert_eq!(i18n::with(i18n::Lang::Ko, || script_line(l)), l);
        }
    }

    /// 읽개 알림의 `시간 넘음` 줄이 지도 알림(한국어 · 영어 구멍 줄)이 된다
    #[test]
    fn timed_out_files_become_map_notes() {
        assert!(timed_out_notes("정의 3(파일 2)\n").is_empty());
        let n = timed_out_notes("알림: 너무 큼 1개: big.js\n알림: 시간 넘음 2개: a.cs, b.cs\n줄 0\n");
        assert_eq!(n.len(), 2, "{n:?}");
        assert!(n[0].contains("2개: a.cs, b.cs"), "{n:?}");
        assert!(n[1].starts_with(crate::build::GAP) && n[1].is_ascii() && n[1].contains("skipped 2 file(s)"), "{n:?}");
    }

    /// tsread 의 한국어 진행 줄은 영어 판에서만 옮기고, 모르는 줄은 그대로 둔다
    #[test]
    fn tsread_progress_lines_follow_the_language() {
        let (a, b, c) = ("go: 파일 1 · 정의 2 · 부름 3 · 가져오기 4 · 못 읽은 자리 5(파일 6)", "줄 7 — c 1 · 읽기 0.93초 · 모두 0.94초", "정의 15(파일 7) · 읽기 1.01초");
        for line in [a, b, c, "알 수 없는 줄"] {
            assert_eq!(i18n::with(i18n::Lang::Ko, || tsread_line(line)), line, "한국어 판은 그대로");
        }
        let en: Vec<String> = [a, b, c, "알 수 없는 줄"].iter().map(|l| i18n::with(i18n::Lang::En, || tsread_line(l))).collect();
        assert_eq!(en[0], "go: 1 file · 2 definitions · 3 calls · 4 imports · 5 unread spots (6 files)");
        assert_eq!(en[1], "7 lines — c 1 · read 0.93s · total 0.94s");
        assert_eq!(en[2], "15 definitions (7 files) · read 1.01s");
        assert_eq!(en[3], "알 수 없는 줄");
    }

    /// 꾸러미 폴더(node_modules)에 넣어 둔 링크로 밖의 JSON 을 설정이라 읽게 하거나, tsgo 꾸러미와 이름이 비슷한 폴더로 밖의 소스를 열게 할 수 없다.
    /// 링크된 꾸러미의 tsconfig · 밖에 통째로 깔아 둔 node_modules 의 설정 묶음 · 표준 타입은 그대로 읽힌다
    #[test]
    fn ts_reader_reads_only_config_through_linked_packages() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(node) = find_tool(None, "CODE_LANES_NODE", "node").filter(|_| readers.join("ts/node_modules/ts6").is_dir() && readers.join("ts/node_modules/tsgo").is_dir()) else {
            eprintln!("건너뜀: node 나 readers/ts 의 typescript 가 없다");
            return;
        };
        let d = crate::gate::testkit::temp("ts-linked");
        let put = |f: &str, t: &str| {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), t).unwrap();
        };
        let link = |to: &str, at: &str| {
            std::fs::create_dir_all(d.join(at).parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(d.join(to), d.join(at)).unwrap();
        };
        let run = Run { deadline: Some(Instant::now() + Duration::from_secs(120)), mem_mb: Some(1500), ..Run::default() };
        let read = |proj: &str, files: &[&str]| -> String {
            let (root, files) = (d.join(proj), files.iter().map(|f| f.to_string()).collect::<Vec<_>>());
            let own = ts_own(&root, &files, &node, &readers, Some(&root), &run);
            let (tables, _) = ts_sites(&root, &own, &node, &readers, Some(&root), &run);
            tables.concat()
        };
        let paths = |to: &str| format!("{{\"compilerOptions\": {{\"paths\": {{\"@/*\": [\"{to}\"]}}}}}}");
        // (이름, extends, 밖의 파일, 링크, 읽혀야 하나)
        let cases = [
            ("secret", "./node_modules/x/secret.json", "h1/secret.json", ("h1", "node_modules/x"), "../../src/*", false),
            ("text", "./my_node_modules_x.json", "h2/s.json", ("h2/s.json", "my_node_modules_x.json"), "./src/*", false),
            ("renamed", "./node_modules/y/tsconfig.json", "h3/secret.json", ("h3/secret.json", "node_modules/y/tsconfig.json"), "../../src/*", false),
            ("linked", "./node_modules/p/tsconfig.base.json", "h4/tsconfig.base.json", ("h4", "node_modules/p"), "../../src/*", true),
            ("whole", "./node_modules/astro/tsconfigs/strict.json", "h5/node_modules/astro/tsconfigs/strict.json", ("h5/node_modules", "node_modules"), "../../../src/*", true),
            ("shared", "./node_modules/@acme/style/typescript/node16.json", "h7/node_modules/@acme/style/typescript/node16.json", ("h7/node_modules", "node_modules"), "../../../../src/*", true),
            ("npmlink", "./node_modules/@acme/cfg/base.json", "h10/base.json", ("h10", "node_modules/@acme/cfg"), "../../../src/*", true),
            ("misnamed", "./node_modules/other/base.json", "h10/base.json", ("h10", "node_modules/other"), "../../src/*", false),
            ("cache", "./node_modules/.cache/x.json", "h8/node_modules/.cache/x.json", ("h8/node_modules", "node_modules"), "../../src/*", false),
            ("stray", "./node_modules/x.json", "h9/node_modules/x.json", ("h9/node_modules", "node_modules"), "../src/*", false),
        ];
        put("h10/package.json", "{\"name\": \"@acme/cfg\"}");
        for (proj, extends, outside, (to, at), alias, wanted) in cases {
            put(&format!("{proj}/src/a.ts"), "import { b } from '@/b';\nb();\n");
            put(&format!("{proj}/src/b.ts"), "export function b() {}\n");
            put(&format!("{proj}/tsconfig.json"), &format!("{{\"extends\": \"{extends}\", \"include\": [\"src\"]}}"));
            put(outside, &paths(alias));
            link(to, &format!("{proj}/{at}"));
            assert_eq!(read(proj, &["src/a.ts", "src/b.ts", "tsconfig.json"]).contains("src/a.ts\t2\tsrc/b.ts\tb\tcall"), wanted, "{proj}");
        }
        // tsgo 의 꾸러미와 이름이 비슷한 저장소 폴더
        put("h6/out.ts", "import { B } from '../../b';\nexport function make(): B { return new B(); }\n");
        put("named/src/b.ts", "export class B { go() {} }\n");
        put("named/src/a.ts", "import { B } from './b';\nimport { make } from './@typescript/typescript-x/out';\nmake().go();\n[1].map(() => new B()).pop()!.go();\n");
        put("named/tsconfig.json", "{\"compilerOptions\": {\"strict\": true}, \"files\": [\"src/a.ts\", \"src/b.ts\"]}");
        link("h6", "named/src/@typescript/typescript-x");
        let got = read("named", &["src/a.ts", "src/b.ts", "tsconfig.json"]);
        assert!(!got.contains("src/a.ts\t3\tsrc/b.ts\tgo"), "{got}");
        assert!(got.contains("src/a.ts\t4\tsrc/b.ts\tgo\tcall"), "표준 타입(Array)은 그대로 읽는다: {got}");
        // 띄워 둔 읽개: 고침 뒤에 .d.ts 를 읽을 때도 끝없는 장치를 열지 않는다
        put("live/src/b.ts", "export function b(): number { return 1; }\n");
        put("live/src/a.ts", "import { b } from './b';\nb();\n");
        put("live/tsconfig.json", "{\"files\": [\"src/a.ts\", \"src/b.ts\", \"src/zero.d.ts\"]}");
        std::os::unix::fs::symlink("/dev/zero", d.join("live/src/zero.d.ts")).unwrap();
        let (root, files) = (d.join("live"), ["src/a.ts", "src/b.ts", "tsconfig.json"].map(String::from).to_vec());
        let own = ts_own(&root, &files, &node, &readers, Some(&root), &run);
        let mut live = TsResident::start(&root, &own, &node, &readers, Some(&root), &run).unwrap().unwrap();
        put("live/src/b.ts", "export function b(): number { return 1; }\nexport function fresh(): number { return 2; }\n");
        live.update(&[('M', "src/b.ts".to_string())], &files, &files, &run).unwrap();
        assert!(live.tables().0.concat().contains("src/a.ts\t2\tsrc/b.ts\tb\tcall"));
        drop(live);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 새 방식의 Python 읽개는 밖을 가리키는 설정 파일 · 소스 링크를 읽지 않는다. 안을 가리키는 링크와 옛 방식은 그대로다
    #[test]
    fn python_reader_reads_only_inside_the_project() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let d = crate::gate::testkit::temp("py-inside");
        let root = d.join("proj");
        for dir in ["app", "lib"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let put = |f: &str, t: &str| std::fs::write(d.join(f), t).unwrap();
        put("outside.toml", "[tool.pytest.ini_options]\npythonpath = [\"lib\"]\n");
        put("outside.py", "def far():\n    pass\n");
        put("proj/lib/helper.py", "def go():\n    return 1\n");
        put("proj/app/a.py", "import helper\n\ndef f():\n    return helper.go()\n");
        put("proj/app/near.py", "def near():\n    pass\n");
        put("proj/app/b.py", "from out import far\nfrom inlink import near\n\ndef g():\n    far()\n    near()\n");
        for (to, at) in [(d.join("outside.toml"), "pyproject.toml"), (d.join("outside.py"), "app/out.py"), (root.join("app/near.py"), "app/inlink.py")] {
            std::os::unix::fs::symlink(to, root.join(at)).unwrap();
        }
        let files: Vec<String> = ["app/a.py", "app/b.py", "app/inlink.py", "app/near.py", "app/out.py", "lib/helper.py"].map(String::from).into();
        let calls = |tables: &[String]| -> Vec<String> {
            let mut got: Vec<String> = tables.iter().flat_map(|t| t.lines()).map(|l| l.split('\t').collect::<Vec<_>>()).filter(|c| c.get(4) == Some(&"call")).map(|c| c[3].to_string()).collect();
            got.sort();
            got
        };
        for (within, want) in [(Some(root.as_path()), vec!["near"]), (None, vec!["far", "go", "near"])] {
            let (tables, notes) = py_sites(&root, &files, &python, &readers, None, within, &Run::default());
            assert_eq!(calls(&tables), want, "{within:?} {notes:?}");
            let live = PyResident::start(&root, &files, &python, &readers, None, within, &Run::default()).unwrap().unwrap();
            assert_eq!(calls(&live.tables().0), want, "{within:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 새 방식의 PHP 읽개도 밖을 가리키는 파일 · 폴더 링크를 읽지 않는다. 안을 가리키는 링크와 옛 방식은 그대로다
    #[test]
    fn php_reader_reads_only_inside_the_project() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(php) = find_tool(None, "CODE_LANES_PHP", "php").filter(|_| readers.join("php/vendor/autoload.php").is_file()) else {
            eprintln!("건너뜀: php 나 readers/php/vendor 가 없다");
            return;
        };
        let d = crate::gate::testkit::temp("php-inside");
        let root = d.join("proj");
        for dir in ["proj/src", "far"] {
            std::fs::create_dir_all(d.join(dir)).unwrap();
        }
        let put = |f: &str, t: &str| std::fs::write(d.join(f), t).unwrap();
        put("out.php", "<?php\nfunction far() {}\n");
        put("far/deep.php", "<?php\nfunction deep() {}\n");
        put("proj/near.txt", "<?php\nfunction near() {}\n");
        put("proj/src/a.php", "<?php\nfar();\ndeep();\nnear();\n");
        for (to, at) in [(d.join("out.php"), "src/out.php"), (d.join("far"), "src/far"), (root.join("near.txt"), "src/near.php")] {
            std::os::unix::fs::symlink(to, root.join(at)).unwrap();
        }
        let files: Vec<String> = ["src/a.php", "src/far/deep.php", "src/near.php", "src/out.php"].map(String::from).into();
        for (within, want) in [(Some(root.as_path()), vec!["near"]), (None, vec!["deep", "far", "near"])] {
            let (tables, notes) = php_sites(&root, &files, &php, &readers, within, &Run::default());
            let mut got: Vec<&str> = tables.iter().flat_map(|t| t.lines()).map(|l| l.split('\t').collect::<Vec<_>>()).filter(|c| c.get(4) == Some(&"call")).map(|c| c[3]).collect();
            got.sort();
            assert_eq!(got, want, "{within:?} {notes:?}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 물음 한 묶음이 파이프보다 크고(긴 경로) 서버가 그 도중에 설정을 물어도 서로 기다리지 않는다
    #[test]
    fn python_type_checker_pipe_does_not_deadlock() {
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let Some(python) = find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let server = "import sys, json\ni, o = sys.stdin.buffer, sys.stdout.buffer\nasked = False\n\
            def wr(m):\n    b = json.dumps(m).encode()\n    o.write(b'Content-Length: %d\\r\\n\\r\\n' % len(b) + b)\n    o.flush()\n\
            while True:\n    n = 0\n    while True:\n        l = i.readline().strip()\n        if not l:\n            break\n        n = int(l.split(b':')[1])\n    \
            m = json.loads(i.read(n))\n    k = m.get('method')\n    if k == 'initialize':\n        wr({'id': m['id'], 'result': {}})\n    elif k == 'textDocument/definition':\n        \
            if not asked:\n            asked = True\n            wr({'id': 's', 'method': 'workspace/configuration', 'params': {'items': [{}]}})\n        \
            wr({'id': m['id'], 'result': [{'uri': m['params']['textDocument']['uri'], 'range': {'start': {'line': 0, 'character': 0}}}]})\n";
        let driver = "import sys, threading\nsys.path.insert(0, sys.argv[1])\nimport pysites as P\nl = P.Lsp([sys.executable, '-I', '-c', sys.argv[2]], '/')\nl.start()\ngot = []\n\
            t = threading.Thread(target=lambda: got.append(l.definitions([{'file': 'x' * 3000, 'line': 1, 'col': 0}] * 200)), daemon=True)\nt.start()\nt.join(20)\n\
            print('done %d' % len(got[0][0]) if got else 'stuck', flush=True)\nl.proc.kill()\n";
        let out = Command::new(&python).args(["-I", "-c", driver]).arg(readers.join("py")).arg(server).output().expect("python3");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "done 200", "{}", String::from_utf8_lossy(&out.stderr));
    }
}
