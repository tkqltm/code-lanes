//! 짓기 · 읽개가 같은 기계의 다른 서비스를 방해하지 않게 — CPU 우선순위(nice)와 디스크 우선순위(ionice)를 낮춘다.
//! "다른 서비스가 CPU 를 원하면 양보하고, 놀고 있으면 지금 속도 그대로"가 목표다. 물음에 답하는 줄기는 건드리지 않는다.
//!
//! 두 곳에서 부른다.
//! - `this_thread` — 짓기만 하는 줄기(서버의 프로젝트 감시 줄기 · 명령줄 build/watch)가 시작할 때 한 번. 그 줄기가 띄우는 줄기 · 자식은 물려받는다
//!   (리눅스는 줄기마다 nice 가 따로이고 clone · fork 가 물려준다). 올릴 수는 있어도 되돌릴 수는 없으니(root 가 아니면) 짓기 전용 줄기에서만 부른다.
//! - `plain` · `grouped` — 읽개 자식을 띄울 때(readers.rs 의 output · Resident::spawn 두 곳). 부르는 줄기가 낮아져 있지 않아도 자식은 낮게 뜬다.
//!
//! nice 만으로는 모자란 기계가 있다. 리눅스 autogroup(기본 켜짐 · RHEL · Ubuntu)은 CPU 를 세션끼리 먼저 나누고 nice 는 같은 세션 안에서만 겨룬다 —
//! 다른 세션의 서비스에게는 nice 10 도 양보가 되지 않는다. 그래서 `grouped`(시한 · 멈춤을 거는 읽개 = 서버 길)는 읽개를 새 세션으로 띄워 제 묶음으로
//! 만들고 그 묶음의 nice 를 /proc/self/autogroup 으로 낮춘다. 묶음 하나가 가진 몫은 서버 전체의 몫이 아니라 읽개 하나의 몫이다.
//! (서버 안 줄기들은 서버와 같은 묶음이라 그 안에서만 물음 줄기에게 양보한다 — 읽개에 비해 서버 안 CPU 는 작다.)
//!
//! 환경 변수: `CODE_LANES_NICE` — 없으면 10, `0` · `off` 면 이 모듈이 아무것도 안 한다(옛 동작 그대로 — process_group(0) 포함), 1~19 는 그 값.
//! `CODE_LANES_NICE_GROUP=0` — 새 세션으로 가르는 것만 끈다(nice · ionice 는 그대로).
//! 너무 낮추면 곤란하다: 다른 일이 코어를 다 쓰는 동안 읽개가 거의 못 돌아, 문법 읽개가 파일 하나에 거는 시계 기준 시간 윗선(CODE_LANES_TSREAD_FILE_MS, 30초)에
//! 걸려 그 파일이 지도에서 빠진다(코어 8개를 경쟁 프로그램 8개가 쓰는 동안 19 로 한 번 짓기에서 1개 빠짐 — 기본 10 은 같은 시험에서 빠진 파일이 없었다).

use std::os::unix::process::CommandExt;
use std::process::Command;

/// 낮출 nice 의 기본값
const DEFAULT_NICE: i32 = 10;
/// 디스크 우선순위: best-effort 클래스(2)의 가장 낮은 단계(7). idle 클래스(3)는 디스크가 바쁜 동안 읽개가 굶을 수 있어 쓰지 않는다.
const IOPRIO_CLASS_BE: i32 = 2;
const IOPRIO_CLASS_IDLE: i32 = 3;
const IOPRIO_CLASS_SHIFT: i32 = 13;
const IOPRIO_WHO_PROCESS: i32 = 1;
const IO_LEVEL: i32 = 7;
const AUTOGROUP: &[u8] = b"/proc/self/autogroup\0";

/// CODE_LANES_NICE 값을 읽어 낮출 nice. None = 끔. 알아볼 수 없는 값은 기본값(켬)이고, 음수는 우선순위를 올리는 일이라 끔으로 본다.
pub fn level_from(var: Option<&str>) -> Option<i32> {
    let Some(v) = var.map(str::trim) else { return Some(DEFAULT_NICE) };
    if v.is_empty() {
        return Some(DEFAULT_NICE);
    }
    match v.to_ascii_lowercase().as_str() {
        "off" | "false" | "no" => return None,
        _ => {}
    }
    match v.parse::<i32>() {
        Ok(n) if n <= 0 => None,
        Ok(n) => Some(n.min(19)),
        Err(_) => Some(DEFAULT_NICE),
    }
}

/// CODE_LANES_NICE_GROUP 값 — 새 세션으로 가를까. `0` · `off` · `false` · `no` 만 끈다.
pub fn group_from(var: Option<&str>) -> bool {
    !matches!(var.map(|v| v.trim().to_ascii_lowercase()).as_deref(), Some("0" | "off" | "false" | "no"))
}

fn level() -> Option<i32> {
    level_from(std::env::var("CODE_LANES_NICE").ok().as_deref())
}

fn split() -> bool {
    group_from(std::env::var("CODE_LANES_NICE_GROUP").ok().as_deref())
}

/// 이 줄기(리눅스는 줄기마다 nice 가 따로)의 nice · 디스크 우선순위를 낮춘다. 이미 그만큼 낮으면 그대로. 짓기 전용 줄기가 시작할 때 부른다.
pub fn this_thread() {
    if let Some(n) = level() {
        lower(0, n);
    }
}

/// 읽개를 묶음 없이 띄울 때(시한 · 멈춤이 없는 옛 build · watch) — 자식만 낮춘다. 묶음을 만들지 않아 Ctrl-C 는 그대로 읽개까지 간다.
pub fn plain(cmd: &mut Command) -> &mut Command {
    if let Some(n) = level() {
        // SAFETY: 갈라진 자식에서 exec 전에 도는 닫힘이다 — 아래 lower 는 시스템 호출만 부르고 할당 · 자물쇠가 없다
        unsafe {
            cmd.pre_exec(move || {
                lower(0, n);
                Ok(())
            })
        };
    }
    cmd
}

/// 읽개를 제 프로세스 묶음으로 띄운다(시한 · 멈춤으로 묶음째 죽이려고 — pgid = pid). `process_group(0)` 을 대신한다.
/// 낮춤이 켜져 있으면 새 세션으로 띄워(setsid 는 묶음도 새로 만든다) 그 묶음의 autogroup nice 를 낮춘다. 꺼져 있으면 옛 방식 그대로다.
pub fn grouped(cmd: &mut Command) -> &mut Command {
    let Some(n) = level() else { return cmd.process_group(0) };
    if !split() {
        cmd.process_group(0);
        return plain(cmd);
    }
    // SAFETY: 위와 같다. setsid · setpgid · open · write · close · nanosleep 은 모두 비동기 신호에 안전하다
    unsafe {
        cmd.pre_exec(move || {
            if libc::setsid() >= 0 {
                autogroup(n);
            } else {
                // 이미 묶음의 우두머리면 새 세션은 못 연다 — 그래도 묶음째 죽일 수 있게 묶음 번호는 자기 번호로 둔다
                libc::setpgid(0, 0);
            }
            lower(0, n);
            Ok(())
        })
    }
}

/// 부르는 줄기(who = 0 은 리눅스에서 부르는 줄기)의 nice 를 n 으로, 디스크 우선순위를 가장 낮은 best-effort 로. 지금 값이 이미 같거나 더 낮으면 건드리지 않는다.
/// 갈라진 자식 안에서도 부르므로 할당 · 자물쇠를 쓰지 않는다. 실패는 모두 무시한다 — 낮추지 못해도 짓기는 돌아야 한다.
fn lower(who: libc::id_t, n: i32) {
    // SAFETY: getpriority · setpriority · ioprio_get · ioprio_set 은 메모리를 만지지 않는다. errno 는 이 줄기의 것이다
    unsafe {
        *libc::__errno_location() = 0;
        let now = libc::getpriority(libc::PRIO_PROCESS, who);
        if !(now == -1 && *libc::__errno_location() != 0) && now < n {
            libc::setpriority(libc::PRIO_PROCESS, who, n);
        }
        let cur = libc::syscall(libc::SYS_ioprio_get, IOPRIO_WHO_PROCESS as libc::c_long, who as libc::c_long);
        if cur >= 0 {
            let (class, data) = ((cur as i32) >> IOPRIO_CLASS_SHIFT, (cur as i32) & 0x1fff);
            let lowest = class == IOPRIO_CLASS_IDLE || (class == IOPRIO_CLASS_BE && data >= IO_LEVEL);
            if !lowest {
                libc::syscall(libc::SYS_ioprio_set, IOPRIO_WHO_PROCESS as libc::c_long, who as libc::c_long, ((IOPRIO_CLASS_BE << IOPRIO_CLASS_SHIFT) | IO_LEVEL) as libc::c_long);
            }
        }
    }
}

/// 이 프로세스의 autogroup(방금 setsid 로 새로 생긴 것)의 nice 를 n 으로 쓴다. root 가 아니면 커널이 쓰기를 0.1초에 한 번으로 막아
/// EAGAIN 을 주므로 그때만 짧게 쉬며 몇 번 더 해 본다. autogroup 이 없는 기계(파일이 없음)면 조용히 넘어간다.
fn autogroup(n: i32) {
    let mut text = [0u8; 4];
    let digits = if n >= 10 { 2 } else { 1 };
    if n >= 10 {
        text[0] = b'0' + (n / 10) as u8;
    }
    text[digits - 1] = b'0' + (n % 10) as u8;
    text[digits] = b'\n';
    // SAFETY: 닫힌 열쇠 글(널 끝)과 스택 버퍼만 쓰는 open · write · close · nanosleep 이다
    unsafe {
        let fd = libc::open(AUTOGROUP.as_ptr().cast(), libc::O_WRONLY | libc::O_CLOEXEC);
        if fd < 0 {
            return;
        }
        for _ in 0..10 {
            if libc::write(fd, text.as_ptr().cast(), digits + 1) >= 0 || *libc::__errno_location() != libc::EAGAIN {
                break;
            }
            let wait = libc::timespec { tv_sec: 0, tv_nsec: 30_000_000 };
            libc::nanosleep(&wait, std::ptr::null_mut());
        }
        libc::close(fd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// /proc/<경로>/stat 의 nice 칸(19번째) — 이름 괄호 뒤로 17번째
    fn nice_at(path: &str) -> i32 {
        let st = std::fs::read_to_string(path).expect("stat");
        st.rsplit_once(')').expect("괄호").1.split_whitespace().nth(16).expect("nice 칸").parse().expect("숫자")
    }

    fn nice_of_pid(pid: u32) -> i32 {
        nice_at(&format!("/proc/{pid}/stat"))
    }

    fn nice_here() -> i32 {
        nice_at("/proc/thread-self/stat")
    }

    /// 자식의 세션 번호(stat 의 6번째 칸) · 묶음 번호(5번째)
    fn session_group_of(pid: u32) -> (i32, i32) {
        let st = std::fs::read_to_string(format!("/proc/{pid}/stat")).expect("stat");
        let f: Vec<i32> = st.rsplit_once(')').expect("괄호").1.split_whitespace().skip(2).take(2).map(|x| x.parse().expect("숫자")).collect();
        (f[1], f[0])
    }

    fn ioprio_of(pid: i32) -> i32 {
        // SAFETY: 읽기만 한다
        unsafe { libc::syscall(libc::SYS_ioprio_get, IOPRIO_WHO_PROCESS as libc::c_long, pid as libc::c_long) as i32 }
    }

    fn sleeper() -> Command {
        let mut c = Command::new("sleep");
        c.arg("30");
        c
    }

    fn reap(mut child: std::process::Child) {
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn env_values_read_as_documented() {
        assert_eq!(level_from(None), Some(10));
        assert_eq!(level_from(Some("")), Some(10));
        assert_eq!(level_from(Some("15")), Some(15));
        assert_eq!(level_from(Some("99")), Some(19));
        assert_eq!(level_from(Some("0")), None);
        assert_eq!(level_from(Some(" off ")), None);
        assert_eq!(level_from(Some("FALSE")), None);
        assert_eq!(level_from(Some("-5")), None, "음수는 우선순위를 올리는 일이다");
        assert_eq!(level_from(Some("abc")), Some(10), "알아볼 수 없으면 기본값");
        assert!(group_from(None) && group_from(Some("1")) && group_from(Some("yes")));
        assert!(!group_from(Some("0")) && !group_from(Some("Off")));
    }

    /// 줄기의 nice 가 오르고(0 → 10), 그 줄기가 띄우는 줄기 · 자식도 물려받고, 다시 부르거나 더 낮은 값이 이미 있으면 그대로이며, 부르지 않은 다른 줄기는 그대로다
    #[test]
    fn this_thread_lowers_only_its_own_thread_and_children_inherit() {
        let outside = nice_here();
        let (before, after, again, inner, child_nice) = std::thread::spawn(|| {
            let before = nice_here();
            lower(0, 10);
            let after = nice_here();
            lower(0, 5);
            let again = nice_here();
            let inner = std::thread::spawn(nice_here).join().expect("줄기");
            let child = sleeper().spawn().expect("sleep");
            let child_nice = nice_of_pid(child.id());
            let io_inherited = ioprio_of(child.id() as i32);
            reap(child);
            assert_eq!(io_inherited >> IOPRIO_CLASS_SHIFT, IOPRIO_CLASS_BE, "디스크 우선순위도 물려받는다");
            assert_eq!(io_inherited & 0x1fff, IO_LEVEL);
            (before, after, again, inner, child_nice)
        })
        .join()
        .expect("줄기");
        assert!(after >= 10 && (before >= 10 || after == 10), "before {before} after {after}");
        assert_eq!(again, after, "더 낮게 되돌리지 않는다");
        assert_eq!((inner, child_nice), (after, after), "새 줄기 · 자식은 물려받는다");
        assert_eq!(nice_here(), outside, "부르지 않은 줄기는 그대로다");
    }

    /// 낮아져 있지 않은 줄기에서 띄워도 `plain` 이 자식을 낮춘다(묶음은 만들지 않는다)
    #[test]
    fn plain_lowers_the_child_even_from_a_normal_thread() {
        let base = nice_here();
        let child = plain(&mut sleeper()).spawn().expect("sleep");
        let pid = child.id();
        let (nice, io) = (nice_of_pid(pid), ioprio_of(pid as i32));
        let (session, group) = session_group_of(pid);
        reap(child);
        assert!(nice >= 10 && (base >= 10 || nice == 10), "child nice {nice}");
        assert_eq!((io >> IOPRIO_CLASS_SHIFT, io & 0x1fff), (IOPRIO_CLASS_BE, IO_LEVEL));
        assert_ne!(group, pid as i32, "plain 은 묶음을 만들지 않는다");
        assert_ne!(session, pid as i32);
    }

    /// `grouped` 는 자식을 제 세션 · 묶음(번호 = 자식 번호)으로 띄우고 그 autogroup 의 nice 도 낮춘다 — 묶음째 죽일 수 있어야 한다
    #[test]
    fn grouped_makes_its_own_session_and_lowers_its_autogroup() {
        let child = grouped(&mut sleeper()).spawn().expect("sleep");
        let pid = child.id();
        let (session, group) = session_group_of(pid);
        let nice = nice_of_pid(pid);
        let own = std::fs::read_to_string(format!("/proc/{pid}/autogroup")).ok();
        let parent = std::fs::read_to_string("/proc/self/autogroup").ok();
        // 묶음째 죽이기(readers.rs 의 시한 · 멈춤이 쓰는 길)
        // SAFETY: 방금 띄운 우리 자식의 묶음이다
        unsafe { libc::kill(-(pid as libc::pid_t), libc::SIGKILL) };
        let mut child = child;
        let status = child.wait().expect("wait");
        assert_eq!((session, group), (pid as i32, pid as i32), "자식은 제 세션 · 묶음의 우두머리다");
        assert!(nice >= 10);
        assert!(!status.success(), "묶음 번호로 죽일 수 있다");
        let enabled = std::fs::read_to_string("/proc/sys/kernel/sched_autogroup_enabled").is_ok_and(|v| v.trim() == "1");
        if let (true, Some(own), Some(parent)) = (enabled, own, parent) {
            assert!(own.trim_end().ends_with("nice 10"), "자식의 autogroup: {own:?}");
            assert_ne!(own.split_whitespace().next(), parent.split_whitespace().next(), "서버와 다른 묶음이어야 한다");
        }
    }

    /// 환경 변수로 끄면(CODE_LANES_NICE=0) 아무것도 바뀌지 않고 process_group(0) 도 옛 방식 그대로 — 환경 변수는 프로세스 전체의 것이라
    /// 이 시험 프로세스에서 바꾸지 않고 시험 실행 파일을 환경 변수를 달리해 다시 띄워 확인한다
    #[test]
    fn env_off_leaves_threads_and_children_as_before() {
        for (var, group_var, expect_low, expect_split) in [("0", "", false, false), ("off", "", false, false), ("", "", true, true), ("10", "0", true, false)] {
            let mut cmd = Command::new(std::env::current_exe().expect("실행 파일"));
            cmd.args(["--exact", "lowprio::tests::probe_for_env_test", "--nocapture", "--test-threads=1"]).env("CODE_LANES_LOWPRIO_PROBE", "1");
            match var {
                "" => cmd.env_remove("CODE_LANES_NICE"),
                v => cmd.env("CODE_LANES_NICE", v),
            };
            match group_var {
                "" => cmd.env_remove("CODE_LANES_NICE_GROUP"),
                v => cmd.env("CODE_LANES_NICE_GROUP", v),
            };
            let out = cmd.output().expect("시험 실행 파일");
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success(), "{text}{}", String::from_utf8_lossy(&out.stderr));
            let line = text.lines().find(|l| l.starts_with("probe ")).unwrap_or_else(|| panic!("probe 줄이 없다: {text}"));
            let f: Vec<&str> = line.split_whitespace().collect();
            let (thread_nice, child_nice, own_session): (i32, i32, bool) = (f[1].parse().unwrap(), f[2].parse().unwrap(), f[3] == "own");
            let base: i32 = f[4].parse().unwrap();
            if expect_low {
                assert!(thread_nice >= 10 && child_nice >= 10, "CODE_LANES_NICE={var:?}: {line}");
            } else {
                assert_eq!((thread_nice, child_nice), (base, base), "CODE_LANES_NICE={var:?} 이면 그대로: {line}");
            }
            assert_eq!(own_session, expect_split, "CODE_LANES_NICE={var:?} CODE_LANES_NICE_GROUP={group_var:?}: {line}");
        }
    }

    /// 위 시험이 환경 변수를 달리해 다시 띄우는 시험 줄기 — 환경 변수가 없으면 아무것도 안 한다
    #[test]
    fn probe_for_env_test() {
        if std::env::var_os("CODE_LANES_LOWPRIO_PROBE").is_none() {
            return;
        }
        let base = nice_here();
        let (thread_nice, child_nice, own) = std::thread::spawn(|| {
            this_thread();
            let thread_nice = nice_here();
            let child = grouped(&mut sleeper()).spawn().expect("sleep");
            let pid = child.id();
            let child_nice = nice_of_pid(pid);
            let (session, _) = session_group_of(pid);
            // 묶음 번호는 어느 쪽이든 자기 번호여야 한다(묶음째 죽이는 길이 그대로)
            let (_, group) = session_group_of(pid);
            reap(child);
            assert_eq!(group, pid as i32);
            (thread_nice, child_nice, session == pid as i32)
        })
        .join()
        .expect("줄기");
        println!("\nprobe {thread_nice} {child_nice} {} {base}", if own { "own" } else { "shared" });
    }
}
