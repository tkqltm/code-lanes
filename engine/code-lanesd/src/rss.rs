//! 읽개가 쓰는 메모리 재기 — 읽개 자식(프로세스 묶음)의 상주 메모리(RSS) 합을 /proc 에서 읽는다.
//! readers.rs 의 감시 줄기(guarded)가 주기적으로 불러 상한을 넘으면 묶음을 죽인다.
//!
//! 비용: 처음과 RESCAN 마다 /proc 의 모든 프로세스의 stat 을 읽어 묶음에 든 것을 찾고(1~수 ms), 그 사이에는 찾아 둔 프로세스의 stat 만 읽는다
//! (읽개 하나에 자식이 없으면 파일 하나). 새로 생긴 자식이 상한을 넘기는 것은 다음 훑기 때 보인다.
//! 상한의 기본값 · 환경 변수는 `default_cap_mb`.

use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// 묶음에 든 프로세스를 다시 찾는 사이
const RESCAN: Duration = Duration::from_secs(2);
/// 기본 상한(MB)의 위쪽 — MemTotal 의 절반이 이보다 크면 이것
const CAP_CEILING_MB: u64 = 8192;

/// 한 프로세스(묶음)의 메모리를 재는 것. target 은 libc::kill 처럼 음수면 그 번호의 묶음, 양수면 그 프로세스 하나.
pub struct Meter {
    target: libc::pid_t,
    known: Vec<libc::pid_t>,
    scanned: Option<Instant>,
    page_kb: u64,
}

impl Meter {
    pub fn new(target: libc::pid_t) -> Meter {
        // SAFETY: sysconf 는 메모리를 만지지 않는다
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        Meter { target, known: Vec::new(), scanned: None, page_kb: if page > 0 { page as u64 / 1024 } else { 4 }.max(1) }
    }

    /// 묶음을 이룬 프로세스를 찾지 않고 묶음을 연 맨 앞 프로세스(묶음 번호 = 그 프로세스 번호)만 잰다 — /proc 의 모든 프로세스를 훑지 않아 값싸다(읽개가 손자를 거느리면 손자는 못 센다).
    pub fn leader_kb(&self) -> u64 {
        stat_of(self.target.abs()).map_or(0, |(_, pages)| pages * self.page_kb)
    }

    /// 지금 묶음의 상주 메모리 합(KB). 사라진 프로세스는 빼고, 묶음이 없으면 0
    pub fn kb(&mut self) -> u64 {
        if self.target > 0 {
            return stat_of(self.target).map_or(0, |(_, pages)| pages * self.page_kb);
        }
        let group = -self.target;
        if self.scanned.is_none_or(|t| t.elapsed() >= RESCAN) {
            self.known = members(group);
            self.scanned = Some(Instant::now());
        }
        let mut total = 0;
        self.known.retain(|&pid| match stat_of(pid) {
            Some((pgrp, pages)) if pgrp == group => {
                total += pages * self.page_kb;
                true
            }
            _ => false,
        });
        total
    }
}

/// /proc 의 모든 프로세스 가운데 묶음 번호가 group 인 것
fn members(group: libc::pid_t) -> Vec<libc::pid_t> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    dir.flatten().filter_map(|e| e.file_name().to_str()?.parse::<libc::pid_t>().ok()).filter(|&pid| stat_of(pid).is_some_and(|(pgrp, _)| pgrp == group)).collect()
}

/// /proc/<pid>/stat → (묶음 번호, 상주 쪽 수)
fn stat_of(pid: libc::pid_t) -> Option<(libc::pid_t, u64)> {
    parse_stat(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// stat 한 줄에서 묶음 번호(5째 칸)와 상주 쪽 수(24째 칸). 이름(2째 칸)은 괄호 안에 빈칸 · 괄호가 들 수 있어 마지막 `)` 뒤부터 센다.
fn parse_stat(line: &str) -> Option<(libc::pid_t, u64)> {
    let after = &line[line.rfind(')')? + 1..];
    let mut f = after.split_ascii_whitespace();
    // 3째 칸(상태)이 f 의 0번 — 5째 칸 = 2번, 24째 칸 = 21번
    let pgrp = f.clone().nth(2)?.parse().ok()?;
    let rss = f.nth(21)?.parse().ok()?;
    Some((pgrp, rss))
}

/// 읽개 하나(묶음)의 메모리 상한(MB). None = 상한 없음.
/// 환경 변수 CODE_LANES_READER_MEM_MB 가 수면 그 값(0 이면 끔). 아니면 MemTotal 의 절반과 8192MB 가운데 작은 값 —
/// 컨테이너 cgroup 한도가 있으면 MemTotal 대신 그 한도를 쓴다(그 이하가 된다). 프로세스에서 한 번만 정한다.
pub fn default_cap_mb() -> Option<u64> {
    static CAP: OnceLock<Option<u64>> = OnceLock::new();
    *CAP.get_or_init(|| {
        let env = std::env::var("CODE_LANES_READER_MEM_MB").ok();
        cap_from(env.as_deref(), mem_total_kb(), cgroup_limit_bytes())
    })
}

/// default_cap_mb 의 셈 — 환경 변수 글 · MemTotal(KB) · cgroup 한도(바이트)에서 상한(MB)을 낸다
fn cap_from(env: Option<&str>, mem_total_kb: Option<u64>, cgroup_bytes: Option<u64>) -> Option<u64> {
    if let Some(mb) = env.and_then(|v| v.trim().parse::<u64>().ok()) {
        return (mb > 0).then_some(mb);
    }
    let total_mb = [mem_total_kb.map(|kb| kb / 1024), cgroup_bytes.map(|b| b / (1024 * 1024))].into_iter().flatten().min()?;
    Some((total_mb / 2).clamp(1, CAP_CEILING_MB))
}

fn mem_total_kb() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    text.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.split_ascii_whitespace().next()?.parse().ok()
}

/// 이 프로세스가 든 cgroup 의 메모리 한도(바이트) — v2(memory.max) · v1(memory.limit_in_bytes). 한도가 없거나("max" · 아주 큰 수) 못 읽으면 None
fn cgroup_limit_bytes() -> Option<u64> {
    let own = std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    let v2 = own.lines().find_map(|l| l.strip_prefix("0::")).map(str::trim);
    let mut tries: Vec<std::path::PathBuf> = Vec::new();
    if let Some(sub) = v2.filter(|s| !s.is_empty() && *s != "/") {
        tries.push(Path::new("/sys/fs/cgroup").join(sub.trim_start_matches('/')).join("memory.max"));
    }
    tries.push("/sys/fs/cgroup/memory.max".into());
    tries.push("/sys/fs/cgroup/memory/memory.limit_in_bytes".into());
    tries.iter().find_map(|p| limit_of(&std::fs::read_to_string(p).ok()?))
}

/// cgroup 한도 파일의 글 → 한도(바이트). "max" · 모든 메모리보다 큰 수는 한도가 없는 것
fn limit_of(text: &str) -> Option<u64> {
    let n: u64 = text.trim().parse().ok()?;
    (n < (1u64 << 60)).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    #[test]
    fn stat_line_gives_the_group_and_resident_pages() {
        // 이름에 빈칸 · 괄호가 들어도 마지막 `)` 뒤부터 센다
        let line = "4242 (my (odd) name) S 1 777 777 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 1 0 5000 123456 321 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 3 0 0 0 0 0";
        assert_eq!(parse_stat(line), Some((777, 321)));
        assert_eq!(parse_stat("garbage"), None);
        assert_eq!(parse_stat("1 (x) S 1 2"), None);
    }

    #[test]
    fn cap_is_half_of_memory_up_to_eight_gigabytes_and_follows_the_container() {
        let gb = 1024 * 1024; // KB
        assert_eq!(cap_from(None, Some(31 * gb), None), Some(8192), "32GB 쪽은 절반이 16GB 라 윗선");
        assert_eq!(cap_from(None, Some(8 * gb), None), Some(4096), "8GB 는 절반");
        assert_eq!(cap_from(None, Some(31 * gb), Some(2 * 1024 * 1024 * 1024)), Some(1024), "컨테이너 한도 2GB 의 절반");
        assert_eq!(cap_from(None, Some(4 * gb), Some(64 * 1024 * 1024 * 1024)), Some(2048), "한도가 더 크면 MemTotal 을 쓴다");
        assert_eq!(cap_from(Some("300"), Some(31 * gb), None), Some(300));
        assert_eq!(cap_from(Some("0"), Some(31 * gb), None), None, "0 은 끔");
        assert_eq!(cap_from(Some("abc"), Some(8 * gb), None), Some(4096), "수가 아닌 글은 기본");
        assert_eq!(cap_from(None, None, None), None, "메모리를 모르면 상한 없음");
        assert_eq!(limit_of("max\n"), None);
        assert_eq!(limit_of("9223372036854771712\n"), None);
        assert_eq!(limit_of("536870912\n"), Some(536_870_912));
    }

    /// 자식이 메모리를 잡으면 묶음 합에 보이고, 자식이 낳은 손자도 센다 — 읽개가 node · python 을 거느리는 꼴
    #[test]
    fn group_total_counts_children_and_grandchildren() {
        // 쉘이 awk(약 120MB 를 잡고 sleep 을 낳는다)를 띄운다 — awk 는 쉘의 자식, sleep 은 손자. 글을 두 배씩 늘린다(Debian 의 mawk 는 sprintf 로 이만큼 못 만든다)
        let mut child = Command::new("sh")
            .arg("-c")
            .arg("awk 'BEGIN { s = \"x\"; while (length(s) < 1048576) s = s s; for (i = 0; i < 120; i++) a[i] = s \"\" i; system(\"sleep 30\") }'")
            .stdin(Stdio::null())
            .process_group(0)
            .spawn()
            .expect("sh");
        let group = -(child.id() as libc::pid_t);
        let mut meter = Meter::new(group);
        let start = Instant::now();
        let mut seen = 0;
        while start.elapsed() < Duration::from_secs(20) {
            seen = meter.kb();
            if seen >= 100_000 {
                break;
            }
            // 처음 훑을 때 아직 자식이 안 떴으면 다시 훑게 한다
            meter.scanned = None;
            std::thread::sleep(Duration::from_millis(50));
        }
        // SAFETY: 우리가 띄운 묶음을 죽인다
        unsafe { libc::kill(group, libc::SIGKILL) };
        let _ = child.wait();
        assert!(seen >= 100_000, "묶음 합이 {seen}KB — 120MB 를 못 셌다");
        // 죽은 뒤에는 0 에 가깝다
        meter.scanned = None;
        assert!(meter.kb() < 10_000, "죽은 묶음이 남았다");
    }

    /// 맨 앞 프로세스만 재는 값싼 길은 /proc 훑기(known 채우기)를 하지 않고, 묶음을 연 프로세스의 메모리를 낸다
    #[test]
    fn leader_only_reading_does_not_scan_the_process_table() {
        let mut child = Command::new("sh").arg("-c").arg("sleep 30").stdin(Stdio::null()).process_group(0).spawn().expect("sh");
        let group = -(child.id() as libc::pid_t);
        let meter = Meter::new(group);
        // 막 띄운 프로세스는 /proc 에 상주 쪽이 0 으로 보일 수 있다 — 잡힐 때까지 조금 기다린다
        let (mut kb, start) = (0, Instant::now());
        while kb <= 100 && start.elapsed() < Duration::from_secs(5) {
            kb = meter.leader_kb();
            std::thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: 우리가 띄운 묶음을 죽인다
        unsafe { libc::kill(group, libc::SIGKILL) };
        let _ = child.wait();
        assert!(kb > 100, "묶음을 연 프로세스의 상주 메모리가 {kb}KB");
        assert!(meter.known.is_empty() && meter.scanned.is_none(), "값싼 길이 프로세스 표를 훑었다");
        assert!(Meter::new(std::process::id() as libc::pid_t).leader_kb() > 500, "프로세스 하나를 잴 때는 kb 와 같다");
    }

    #[test]
    fn a_single_process_is_measured_alone() {
        let own = std::process::id() as libc::pid_t;
        let kb = Meter::new(own).kb();
        assert!(kb > 500, "이 시험 프로세스의 상주 메모리가 {kb}KB");
    }
}
