//! 글자 찾기가 훑는 파일 목록을 서버 안에 기억한다.
//!
//! 검색 한 번의 서버 안 시간 가운데 목록 만들기(`git ls-files` 자식 프로세스 + 파일마다 상태 검사)가 67~91% 였다.
//! 목록은 검색마다 달라질 까닭이 거의 없으므로 한 번 만들어 두고, 달라질 수 있는 일을 inotify 로 듣는다.
//!
//! 낡은 목록이 답을 틀리게 하면 안 되므로 쓰는 쪽은 이 약속을 지킨다 — `get` 은 늘 "지금 새로 만든 목록과 같은 것" 을 돌려주거나,
//! 그럴 수 없으면 None 이다(그때는 부르는 쪽이 옛 길 `build::searchable` 로 새로 만든다).
//! - 물음이 들어오면 먼저 쌓인 사건을 모두 비우고(사건은 파일을 고친 시스템 호출이 끝나기 전에 큐에 들어가므로, 끝난 일은 반드시 보인다),
//!   바뀐 것을 반영한 뒤에만 기억한 목록을 쓴다.
//! - 반영할 수 없는 일(폴더가 생기거나 없어지거나 옮겨짐 · 사건 큐 넘침 · `.gitignore` · git 색인 · 설정 · 무시 목록이 바뀜 · 모르는 새 이름을
//!   git 이 어떻게 보는지 못 알아냄)은 기억을 버리고 처음부터 다시 만든다 — 옛 길과 같은 git 호출로.
//! - 감시를 달 수 없거나(파일계 · 한도) git 이 이 폴더의 파일을 아는 폴더가 아니면 기억하지 않는다(None).
//!
//! 이름 하나를 훑을지 정하는 일은 옛 길과 같은 함수(`build::judge`)다. 링크를 거치는 이름은 가리키는 자리가 바뀌어도 이 폴더에는
//! 사건이 없으므로 물음마다 다시 본다.
//!
//! 감시는 git 이 무시하지 않는 폴더 전부(빈 폴더 · 무시된 파일만 든 폴더 포함)와, git 이 아는 이름이 든 폴더에 단다.
//! 무시되는 폴더(`target/` · `node_modules/`)는 달지 않는다 — 거기서 나는 일은 목록을 바꾸지 못한다.

use crate::build::{self, git_cmd, judge, SEARCH_BYTES, SEARCH_FILES};
use crate::search::Cache;
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// 폴더가 git 이 아니거나 감시를 못 켠 때 다시 해 보기까지 — 이 판정은 싸다
const RETRY: Duration = Duration::from_secs(30);
/// 목록을 다 만든 뒤에 윗선에 걸려 못 기억하는 때 다시 해 보기까지 — 이 판정은 만드는 값이 들므로 드물게 한다
const RETRY_LATE: Duration = Duration::from_secs(300);
/// 다는 폴더 수 윗선 — 넘으면 기억하지 않는다(커널 감시 자리도 아끼려고)
const MAX_DIRS: usize = 20_000;
/// 링크를 거치는 이름 수 윗선 — 이만큼 넘으면 물음마다 다시 보는 값이 커서 기억하지 않는다
const MAX_LINKED: usize = 256;
/// 한 번에 git 에게 물어 알아내는 새 이름 수 윗선 — 넘으면 처음부터 다시 만든다
const MAX_PROBE: usize = 64;
/// 무시된다고 확인한 이름 기억 윗선
const MAX_IGNORED: usize = 4096;
/// 깨우는 사건 큐를 한 번에 읽는 크기
const QUEUE: usize = 16 * 1024;

/// 폴더 안 이름이 바뀌는 일 · 파일을 고치는 일 · 그 폴더가 사라지거나 옮겨지는 일
const MASK_DIR: u32 = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_MODIFY | libc::IN_CLOSE_WRITE | libc::IN_ATTRIB | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW;
/// git 폴더 — 색인 · 설정 · 무시 목록이 바뀌는 일
const MASK_GIT: u32 = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_MODIFY | libc::IN_CLOSE_WRITE | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW;

enum Place {
    /// 뿌리 기준 폴더 이름(뿌리는 "")
    Dir(String),
    /// git 폴더(색인 · 설정) 또는 그 안의 info 폴더
    Git,
}

/// 달린 감시 — inotify 하나에 폴더마다 하나
struct Sea {
    fd: i32,
    at: HashMap<i32, Place>,
    dirs: HashSet<String>,
}

impl Drop for Sea {
    fn drop(&mut self) {
        // SAFETY: 우리가 연 fd 하나를 한 번 닫는다
        unsafe { libc::close(self.fd) };
    }
}

enum Added {
    Yes,
    /// 그 폴더가 없다 · 폴더가 아니다(링크 포함) — 달 수 없지만 탈은 아니다
    Gone,
    /// 한도 · 권한 · 같은 폴더가 두 이름 — 기억을 포기한다
    Fatal,
}

/// 쌓인 사건을 비워서 모은 것
#[derive(Default)]
struct Heard {
    /// 목록을 처음부터 다시 만들어야 한다
    all: bool,
    /// 이름에 일이 있었던 파일(뿌리 기준)
    names: HashSet<String>,
}

impl Sea {
    fn new() -> Option<Sea> {
        // SAFETY: 인자 없는 시스템 호출 하나
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        (fd >= 0).then(|| Sea { fd, at: HashMap::new(), dirs: HashSet::new() })
    }

    fn add(&mut self, abs: &Path, place: Place) -> Added {
        let key = match &place {
            Place::Dir(rel) => rel.clone(),
            Place::Git => format!("\0git:{}", abs.display()),
        };
        if self.dirs.contains(&key) {
            return Added::Yes;
        }
        let Ok(c) = CString::new(abs.as_os_str().as_bytes()) else { return Added::Fatal };
        let mask = if matches!(place, Place::Git) { MASK_GIT } else { MASK_DIR };
        // SAFETY: c 는 끝이 0 인 경로, fd 는 이 값이 쥔 것
        let wd = unsafe { libc::inotify_add_watch(self.fd, c.as_ptr(), mask) };
        if wd < 0 {
            return match std::io::Error::last_os_error().raw_os_error() {
                Some(libc::ENOENT | libc::ENOTDIR) => Added::Gone,
                _ => Added::Fatal,
            };
        }
        if self.at.insert(wd, place).is_some() || self.dirs.len() >= MAX_DIRS {
            return Added::Fatal; // 같은 폴더를 두 이름으로 달았다 · 너무 많다
        }
        self.dirs.insert(key);
        Added::Yes
    }

    /// 쌓인 사건을 모두 읽어 비운다
    fn drain(&mut self) -> Heard {
        let mut heard = Heard::default();
        let mut buf = [0u8; QUEUE];
        loop {
            // SAFETY: buf 는 QUEUE 바이트, fd 는 이 값이 쥔 것
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), QUEUE) };
            if n <= 0 {
                break;
            }
            let (mut at, n) = (0usize, n as usize);
            let head = std::mem::size_of::<libc::inotify_event>();
            while at + head <= n {
                // SAFETY: 위에서 머리 하나가 버퍼 안에 있음을 보았다. 정렬이 맞지 않을 수 있어 읽어 복사한다
                let ev: libc::inotify_event = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(at).cast()) };
                let name_at = at + head;
                let end = (name_at + ev.len as usize).min(n);
                at = end;
                let raw = &buf[name_at..end];
                let name = &raw[..raw.iter().position(|b| *b == 0).unwrap_or(raw.len())];
                if ev.mask & (libc::IN_Q_OVERFLOW | libc::IN_IGNORED | libc::IN_UNMOUNT | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF) != 0 {
                    heard.all = true; // 사건을 흘렸다 · 감시가 풀렸다 · 달아 둔 폴더가 사라지거나 옮겨졌다
                    continue;
                }
                let Some(place) = self.at.get(&ev.wd) else { continue };
                match place {
                    Place::Git => {
                        // 색인 · 설정 · info/exclude — 같은 폴더의 다른 파일(잠금 · 로그 · 가져오기 자국)은 목록과 상관이 없다
                        if matches!(name, b"index" | b"config" | b"config.worktree" | b"info" | b"exclude") {
                            heard.all = true;
                        }
                    }
                    Place::Dir(dir) => {
                        if ev.mask & libc::IN_ISDIR != 0 || name.is_empty() || name == b".gitignore" || name == b".git" {
                            heard.all = true; // 폴더가 생기거나 없어지거나 옮겨졌다 · 무시 목록이 바뀐다 · 다른 저장소가 된다
                        } else {
                            let name = String::from_utf8_lossy(name);
                            heard.names.insert(if dir.is_empty() { name.into_owned() } else { format!("{dir}/{name}") });
                        }
                    }
                }
            }
        }
        heard
    }
}

type Stamp = Option<(u64, u64, i64, i64, i64, i64)>;

fn stamp(path: &Path) -> Stamp {
    std::fs::symlink_metadata(path).ok().map(|m| (m.ino(), m.size(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()))
}

/// 기억한 목록 하나 — 한 프로젝트 뿌리마다
struct Live {
    root: PathBuf,
    base: PathBuf,
    max: (usize, u64),
    sea: Sea,
    /// 훑을 이름(차례대로) — 검색이 Arc 를 쥐고 훑는 사이에도 바뀔 수 있게 고칠 때 복사한다
    kept: Arc<Vec<String>>,
    /// git 이 아는데(파일이 있으면 목록에 든다) 지금은 훑지 않는 이름 — 없어졌거나 · 크거나 · 뿌리 밖 링크이거나 · 파일이 아니다
    excluded: HashSet<String>,
    /// 링크를 거치는 이름 — 물음마다 다시 본다
    linked: HashSet<String>,
    /// git 이 목록에 안 낸다고 확인한 이름(무시됨) — 무시 규칙이 바뀌면 사건이 와서 기억 전체가 버려진다
    ignored: HashSet<String>,
    /// 목록 · 무시 규칙에 들어가는 git 쪽 파일의 도장
    stamps: Vec<(PathBuf, Stamp)>,
    used: Instant,
    /// 지은 때
    built: Instant,
    /// 훑은 파일의 내용 기억(상한 · 쉬면 비움) — 목록이 같은 동안 이어진다. 꺼져 있으면 None
    cache: Option<Arc<Cache>>,
}

#[derive(Default)]
enum Slot {
    #[default]
    Cold,
    Live(Box<Live>),
    /// 뒷줄기가 처음부터 짓는 중 — 그동안의 물음은 옛 길로 답한다
    Building,
    /// 이 폴더는 기억하지 않는다 — 이때까지
    No(Instant),
}

/// 기억을 지은 뒤 이만큼 안에 다시 깨지면(자주 깨지는 폴더) 곧바로 다시 짓지 않고 이때까지 옛 길로 답한다 — 다시 짓는 일이 물음마다 일어나지 않게
const CHURN: Duration = Duration::from_secs(3);
/// 뒷줄기가 짓기를 시작하기 전에 쉬는 사이 — 방금 물은 물음의 옛 길 답이 먼저 끝나도록
const BUILD_DELAY: Duration = Duration::from_millis(100);
/// 기억이 처음 없을 때(데몬을 막 띄웠거나 쉬어서 버린 뒤)는 이 사이만 쉰다 — 옛 길로 답하는 물음이 이 사이 동안 줄지어 오는데
/// (한 물음 10ms 안팎, 기억이 설 때까지 100ms 면 열 개 남짓) 기억이 설 때까지가 길수록 그 물음들이 모두 옛 길 값을 낸다.
/// 깨진 기억을 다시 지을 때는 옛 길 답과 다투지 않게 위의 긴 사이를 그대로 쓴다.
const BUILD_DELAY_FIRST: Duration = Duration::from_millis(15);

type Slots = Mutex<HashMap<PathBuf, Arc<Mutex<Slot>>>>;

fn slots() -> &'static Slots {
    static SLOTS: OnceLock<Slots> = OnceLock::new();
    SLOTS.get_or_init(Default::default)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 글자 찾기가 훑을 목록 — `build::searchable` 와 같은 목록과 어느 길로 얻었나(`hit` 그대로 · `refresh` 사건 반영 · `probe` git 에 새 이름을 물음 ·
/// `rebuild` 처음부터). 기억해 둘 수 없으면 None(부르는 쪽이 `build::searchable` 로 만든다).
/// 기억이 없거나 깨졌으면 **기다리지 않고** None 을 돌려주고 — 부르는 쪽이 옛 길(`build::searchable`)로 답한다 — 다시 짓기는 뒷줄기가 한다(다음 물음부터 기억을 쓴다).
/// 그래서 가장 느린 물음도 옛 길 값에 머문다.
pub(crate) fn get(root: &Path) -> Option<Got> {
    get_mode(root, (SEARCH_FILES, SEARCH_BYTES), false)
}

/// 목록 · 어느 길로 얻었나 · 파일 내용 기억
pub(crate) type Got = (Arc<Vec<String>>, &'static str, Option<Arc<Cache>>);

/// 기다리며 짓는 꼴(시험이 쓴다) — 깨졌으면 그 자리에서 다시 지어 돌려준다
#[cfg(test)]
pub(crate) fn get_with(root: &Path, max: (usize, u64)) -> Option<Got> {
    get_mode(root, max, true)
}

fn get_mode(root: &Path, max: (usize, u64), wait: bool) -> Option<Got> {
    let cell = lock(slots()).entry(root.to_path_buf()).or_default().clone();
    let mut slot = lock(&cell);
    match &*slot {
        Slot::No(until) if Instant::now() < *until => return None,
        Slot::Building if !wait => return None,
        _ => {}
    }
    let mut again_at = None;
    if let Slot::Live(live) = &mut *slot {
        if live.max == max {
            if let Some(how) = live.refresh() {
                live.used = Instant::now();
                return Some((live.kept.clone(), how, live.cache.clone()));
            }
        }
        again_at = Some(live.built + CHURN);
    }
    // 앞 감시 · 기억은 버린다(감시 자리를 돌려준다). 감시가 많으면 닫는 데 수 ms~수십 ms 가 들어 물음 줄기에서는 하지 않는다
    let old = std::mem::take(&mut *slot);
    if wait {
        drop(old);
        return match Live::build(root, max) {
            Ok(live) => {
                let (kept, cache) = (live.kept.clone(), live.cache.clone());
                *slot = Slot::Live(Box::new(live));
                Some((kept, "rebuild", cache))
            }
            Err(wait) => {
                *slot = Slot::No(Instant::now() + wait);
                None
            }
        };
    }
    if let Some(at) = again_at.filter(|at| *at > Instant::now()) {
        *slot = Slot::No(at); // 방금 지은 기억이 곧 또 깨졌다 — 잠시 옛 길로만 답한다
        let _ = std::thread::Builder::new().name("searchlist-drop".into()).spawn(move || drop(old));
        return None;
    }
    *slot = Slot::Building;
    let delay = if again_at.is_some() { BUILD_DELAY } else { BUILD_DELAY_FIRST };
    let (path, cell) = (root.to_path_buf(), cell.clone());
    let spawned = std::thread::Builder::new().name("searchlist-build".into()).spawn(move || {
        drop(old);
        // 이 물음이 옛 길(git ls-files)로 답하는 동안 같은 일을 다투지 않게 잠시 늦춘다
        std::thread::sleep(delay);
        let built = Live::build(&path, max);
        let mut slot = lock(&cell);
        if matches!(&*slot, Slot::Building) {
            // 그사이 프로젝트가 내려갔으면(forget) 이 칸은 버려졌고 지은 것도 같이 버려진다
            *slot = match built {
                Ok(live) => Slot::Live(Box::new(live)),
                Err(wait) => Slot::No(Instant::now() + wait),
            };
        }
    });
    if spawned.is_err() {
        *slot = Slot::No(Instant::now() + RETRY);
    }
    None
}

/// 이 뿌리의 기억을 버린다(프로젝트를 내리거나 뺄 때)
pub(crate) fn forget(root: &Path) {
    lock(slots()).remove(root);
}

/// 오래 안 쓴 기억을 버린다 — 쉬는 동안 감시 자리 · 메모리를 쥐고 있지 않게. 살림 줄기가 부른다.
/// idle 동안 안 쓴 목록은 통째로, cache_idle 동안 안 쓴 파일 내용은 내용만 버린다(목록은 그대로).
pub(crate) fn sweep(idle: Duration, cache_idle: Duration) {
    sweep_matching(idle, cache_idle, &|_| true);
}

/// `sweep` 인데 `pick` 이 고른 뿌리만 본다 — 시험이 자기 뿌리만 버리게(전체를 비우면 같은 때 도는 다른 시험의 기억까지 사라진다)
fn sweep_matching(idle: Duration, cache_idle: Duration, pick: &dyn Fn(&Path) -> bool) {
    let mut stale: Vec<Arc<Cache>> = Vec::new();
    lock(slots()).retain(|root, slot| {
        if !pick(root) {
            return true;
        }
        let Ok(mut slot) = slot.try_lock() else { return true }; // 쓰는 중
        match &*slot {
            Slot::Live(live) if live.used.elapsed() >= idle => {
                stale.extend(live.cache.clone());
                *slot = Slot::Cold;
                false
            }
            Slot::Live(live) => {
                stale.extend(live.cache.iter().filter(|c| c.idle() >= cache_idle && (c.bytes() > 0 || c.has_plans())).cloned());
                true
            }
            Slot::No(until) => Instant::now() < *until,
            Slot::Building => true,
            Slot::Cold => false,
        }
    });
    // 힙을 돌려주는 일은 목록 자물쇠 밖에서 한다
    for cache in stale {
        cache.clear();
    }
}

#[cfg(test)]
pub(crate) fn is_live(root: &Path) -> bool {
    lock(slots()).get(root).is_some_and(|s| matches!(&*lock(s), Slot::Live(_)))
}

/// 감시가 믿을 만한 파일계인가 — 다른 기계가 고친 일을 알려 주지 않는 파일계(NFS · FUSE · CIFS …)는 뺀다
fn local_fs(path: &Path) -> bool {
    let Ok(c) = CString::new(path.as_os_str().as_bytes()) else { return false };
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: c 는 끝이 0 인 경로, st 는 쓸 자리
    if unsafe { libc::statfs(c.as_ptr(), &mut st) } != 0 {
        return false;
    }
    const EXT4: i64 = 0xEF53;
    const XFS: i64 = 0x5846_5342;
    const BTRFS: i64 = 0x9123_683E;
    const TMPFS: i64 = 0x0102_1994;
    const OVERLAY: i64 = 0x794c_7630;
    const F2FS: i64 = 0xF2F5_2010;
    #[allow(clippy::unnecessary_cast)] // f_type 의 자리 크기는 기계마다 다르다
    let kind = st.f_type as i64;
    matches!(kind, EXT4 | XFS | BTRFS | TMPFS | OVERLAY | F2FS)
}

fn git_lines(root: &Path, args: &[&str]) -> Option<Vec<String>> {
    let out = git_cmd(root, true).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).lines().map(String::from).collect())
}

/// git 이 낸 이름들(NUL 로 끊김)
fn git_names(root: &Path, args: &[&str]) -> Option<Vec<String>> {
    let out = git_cmd(root, true).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).split('\0').filter(|f| !f.is_empty()).map(String::from).collect())
}

/// 이 폴더 이름들 가운데 git 이 무시하는 것 — `check-ignore`(색인에 든 것은 무시로 안 센다)
fn ignored_dirs(root: &Path, dirs: &[String]) -> Option<HashSet<String>> {
    if dirs.is_empty() {
        return Some(HashSet::new());
    }
    let mut child = git_cmd(root, true).args(["check-ignore", "--stdin", "-z"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdin = child.stdin.take()?;
    // 끝 `/` 를 붙이지 않는다 — 붙이면 git 이 그 폴더 안의 빈 이름으로 보아 폴더 안 `.gitignore` 의 `*` 가 폴더 자신을 무시하는 것으로 나온다.
    // 없어도 git 이 파일계를 보고 폴더인 줄 알아(`build/` 꼴 규칙도 맞는다) 폴더를 훑을 때의 판정과 같다
    let input: Vec<u8> = dirs.iter().flat_map(|d| d.bytes().chain(*b"\0")).collect();
    let writer = std::thread::spawn(move || {
        use std::io::Write;
        let _ = stdin.write_all(&input);
    });
    let out = child.wait_with_output().ok()?;
    let _ = writer.join();
    // 0: 무시되는 것이 있다, 1: 없다 — 그 밖(128 …)은 실패
    matches!(out.status.code(), Some(0 | 1)).then(|| String::from_utf8_lossy(&out.stdout).split('\0').filter(|f| !f.is_empty()).map(|f| f.trim_end_matches('/').to_string()).collect())
}

/// 이름마다 (훑는가, 링크를 거치는가) — 줄기 여럿이 나눠 본다
fn judge_all(root: &Path, base: &Path, names: &[String], max_bytes: u64) -> Vec<(bool, bool)> {
    const PER_WORKER: usize = 512;
    let chunk = |names: &[String]| -> Vec<(bool, bool)> {
        let mut plain: HashMap<String, bool> = HashMap::new();
        names.iter().map(|f| judge(root, base, f, true, max_bytes, &mut plain)).collect()
    };
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(names.len() / PER_WORKER).max(1);
    if workers == 1 {
        return chunk(names);
    }
    let size = names.len().div_ceil(workers).max(1);
    std::thread::scope(|scope| {
        let running: Vec<_> = names.chunks(size).map(|part| scope.spawn(|| chunk(part))).collect();
        running.into_iter().flat_map(|one| one.join().unwrap_or_default()).collect()
    })
}

/// 폴더 이름 · 그 윗폴더들(뿌리 "" 는 뺀다)
fn parents(name: &str) -> impl Iterator<Item = &str> {
    name.match_indices('/').map(move |(i, _)| &name[..i])
}

impl Live {
    /// 새로 만든다. 못 만들면(git 폴더가 아니다 · 감시를 못 달았다 · 너무 크다 · git 이 실패) None.
    /// 차례: 감시를 먼저 달고 → 그 뒤에 목록을 뽑는다. 달기 전에 일어난 일은 목록에 들고, 단 뒤에 일어난 일은 사건으로 남아 다음 물음에서 반영된다.
    fn build(root: &Path, max: (usize, u64)) -> Result<Live, Duration> {
        if std::fs::symlink_metadata(root.join(".git")).is_err() || !local_fs(root) || !build::git_knows(root) {
            return Err(RETRY);
        }
        let base = std::fs::canonicalize(root).map_err(|_| RETRY)?;
        let dirs = git_lines(root, &["rev-parse", "--absolute-git-dir", "--git-common-dir"]).ok_or(RETRY)?;
        let (gitdir, common) = (PathBuf::from(dirs.first().ok_or(RETRY)?), root.join(dirs.get(1).ok_or(RETRY)?));
        let mut sea = Sea::new().ok_or(RETRY)?;
        let mut done: HashSet<PathBuf> = HashSet::new();
        for dir in [gitdir.clone(), common.clone(), common.join("info")] {
            // 같은 폴더를 두 이름으로 달면 감시 번호가 겹친다 — 정리한 경로로 한 번만
            let Ok(real) = std::fs::canonicalize(&dir) else { continue };
            if !real.is_dir() || !done.insert(real.clone()) {
                continue;
            }
            if matches!(sea.add(&real, Place::Git), Added::Fatal) {
                return Err(RETRY);
            }
        }
        // 목록 · 무시 규칙을 정하는 git 쪽 파일 — 폴더에 사건이 안 닿는 사용자 설정은 도장으로 본다
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".config"));
        let global_ignore = git_lines(root, &["config", "--path", "--get", "core.excludesfile"]).and_then(|l| l.into_iter().next()).map_or_else(|| xdg.join("git/ignore"), |p| root.join(p));
        let files = [gitdir.join("index"), common.join("config"), gitdir.join("config.worktree"), common.join("info/exclude"), global_ignore, home.join(".gitconfig"), xdg.join("git/config"), PathBuf::from("/etc/gitconfig")];
        let stamps: Vec<(PathBuf, Stamp)> = files.into_iter().map(|f| (f.clone(), stamp(&f))).collect();
        // git 이 아는(색인에 든) 이름 — 이 이름이 든 폴더는 무시돼도 감시한다
        let tracked = git_names(root, &["ls-files", "-z"]).ok_or(RETRY)?;
        let tracked_dirs: HashSet<&str> = tracked.iter().flat_map(|f| parents(f)).collect();
        // 폴더를 위에서부터 층층이 달며 훑는다. 색인에 든 이름이 없는 폴더는 git 에게 무시되는지 물어, 무시되면 달지도 내려가지도 않는다.
        // 각 폴더는 달고 난 뒤에 그 아래를 읽는다 — 읽은 뒤에 바뀐 무시 규칙은 사건으로 남는다
        let mut level = vec![String::new()];
        while !level.is_empty() {
            let mut found: Vec<String> = Vec::new();
            for dir in &level {
                let abs = if dir.is_empty() { base.clone() } else { base.join(dir) };
                match sea.add(&abs, Place::Dir(dir.clone())) {
                    Added::Yes => {}
                    Added::Gone if dir.is_empty() => return Err(RETRY), // 뿌리를 못 달면 맨 위의 일을 영영 모른다
                    Added::Gone => continue,
                    Added::Fatal => return Err(RETRY_LATE),
                }
                let Ok(rd) = std::fs::read_dir(&abs) else { continue };
                for entry in rd.flatten() {
                    let (Ok(name), Ok(kind)) = (entry.file_name().into_string(), entry.file_type()) else { continue };
                    if kind.is_dir() && name != ".git" {
                        found.push(if dir.is_empty() { name } else { format!("{dir}/{name}") });
                    }
                }
            }
            let (known, asked): (Vec<String>, Vec<String>) = found.into_iter().partition(|d| tracked_dirs.contains(d.as_str()));
            let ignored = ignored_dirs(root, &asked).ok_or(RETRY)?;
            level = known.into_iter().chain(asked.into_iter().filter(|d| !ignored.contains(d))).collect();
        }
        let mut names = tracked;
        names.extend(git_names(root, &["ls-files", "-z", "-o", "--exclude-standard"]).ok_or(RETRY)?);
        names.sort();
        names.dedup();
        // 색인에 든 이름이 든 폴더 가운데 아직 안 단 것(무시되는 폴더 안의 추적 파일) — 있는 가장 깊은 폴더까지 위에서부터 단다
        let mut extra: HashSet<String> = HashSet::new();
        for name in &names {
            let Some(dir) = name.rsplit_once('/').map(|(d, _)| d) else { continue };
            if sea.dirs.contains(dir) {
                continue;
            }
            for part in parents(name) {
                if sea.dirs.contains(part) {
                    continue;
                }
                match sea.add(&base.join(part), Place::Dir(part.to_string())) {
                    Added::Yes => {
                        extra.insert(part.to_string());
                    }
                    Added::Gone => break,
                    Added::Fatal => return Err(RETRY_LATE),
                }
            }
        }
        let mut verdicts = judge_all(root, &base, &names, max.1);
        // 단 폴더의 이름은 단 뒤에 다시 본다 — 달기 전에 일어난 일이 사건으로 안 남기 때문이다
        if !extra.is_empty() {
            let again: Vec<usize> = (0..names.len()).filter(|&i| names[i].rsplit_once('/').is_some_and(|(d, _)| extra.contains(d))).collect();
            let list: Vec<String> = again.iter().map(|&i| names[i].clone()).collect();
            for (i, v) in again.into_iter().zip(judge_all(root, &base, &list, max.1)) {
                verdicts[i] = v;
            }
        }
        let (mut kept, mut excluded, mut linked) = (Vec::new(), HashSet::new(), HashSet::new());
        for (name, (keep, link)) in names.into_iter().zip(verdicts) {
            if link {
                linked.insert(name.clone());
            }
            if keep {
                kept.push(name);
            } else {
                excluded.insert(name);
            }
        }
        // 윗선이 걸리는 목록은 자르는 자리가 이름 하나로 달라지므로 기억하지 않는다
        if kept.len() >= max.0 || linked.len() > MAX_LINKED {
            return Err(RETRY_LATE);
        }
        let cap = crate::search::cache_cap();
        let cache = (cap > 0).then(|| Cache::new(&base, cap)).flatten().map(Arc::new);
        for name in &linked {
            cache.iter().for_each(|c| c.mark_linked(name, true));
        }
        Ok(Live { root: root.to_path_buf(), base, max, sea, kept: Arc::new(kept), excluded, linked, ignored: HashSet::new(), stamps, used: Instant::now(), built: Instant::now(), cache })
    }

    /// 쌓인 일을 반영해 어느 길이었는지(`hit` · `refresh` · `probe`)를 돌려준다. 반영할 수 없으면 None(기억을 버리고 다시 만든다)
    fn refresh(&mut self) -> Option<&'static str> {
        let heard = self.sea.drain();
        if heard.all || self.stamps.iter().any(|(path, was)| stamp(path) != *was) {
            return None;
        }
        let mut how = "hit";
        let mut ask: Vec<String> = Vec::new();
        for name in heard.names {
            how = "refresh";
            if self.known(&name) {
                self.reeval(&name);
            } else if !self.ignored.contains(&name) && std::fs::symlink_metadata(self.root.join(&name)).is_ok() {
                ask.push(name); // 새로 생긴 이름 — git 이 목록에 내는지 물어야 한다(없어진 이름은 목록에 들 수 없다)
            }
        }
        if !ask.is_empty() {
            how = "probe";
        }
        if ask.len() > MAX_PROBE || !self.probe(&ask) {
            return None;
        }
        let linked: Vec<String> = self.linked.iter().cloned().collect();
        for name in linked {
            self.reeval(&name);
        }
        (self.kept.len() < self.max.0 && self.excluded.len() <= self.kept.len() + 4096).then_some(how)
    }

    fn known(&self, name: &str) -> bool {
        self.kept.binary_search_by(|k| k.as_str().cmp(name)).is_ok() || self.excluded.contains(name)
    }

    /// 이 이름을 처음부터 다시 판정해 기억에 반영한다
    fn reeval(&mut self, name: &str) {
        let (keep, link) = judge(&self.root, &self.base, name, true, self.max.1, &mut HashMap::new());
        let at = self.kept.binary_search_by(|k| k.as_str().cmp(name));
        match (keep, at) {
            (true, Err(i)) => {
                Arc::make_mut(&mut self.kept).insert(i, name.to_string());
                self.excluded.remove(name);
            }
            (false, Ok(i)) => {
                Arc::make_mut(&mut self.kept).remove(i);
                self.excluded.insert(name.to_string());
            }
            (false, Err(_)) => {
                self.excluded.insert(name.to_string());
            }
            (true, Ok(_)) => {}
        }
        let changed = if link { self.linked.insert(name.to_string()) } else { self.linked.remove(name) };
        if changed {
            if let Some(cache) = &self.cache {
                cache.mark_linked(name, link);
            }
        }
    }

    /// 모르는 새 이름이 git 의 목록에 드는지 한 번에 묻는다(글자 그대로 — 경로 패턴 해석 없이). 답을 믿을 수 없으면 false
    fn probe(&mut self, ask: &[String]) -> bool {
        if ask.is_empty() {
            return true;
        }
        let mut cmd = git_cmd(&self.root, true);
        cmd.env("GIT_LITERAL_PATHSPECS", "1").args(["ls-files", "-z", "-co", "--exclude-standard", "--"]).args(ask);
        let Some(out) = cmd.output().ok().filter(|o| o.status.success()) else { return false };
        let listed: HashSet<String> = String::from_utf8_lossy(&out.stdout).split('\0').filter(|f| !f.is_empty()).map(String::from).collect();
        // 물은 이름이 아닌 것이 나오면(그 사이 폴더가 됐다 …) 믿지 않는다
        if listed.iter().any(|f| !ask.contains(f)) {
            return false;
        }
        for name in ask {
            if listed.contains(name) {
                self.reeval(name);
            } else {
                if self.ignored.len() >= MAX_IGNORED {
                    self.ignored.clear();
                }
                self.ignored.insert(name.clone());
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::testkit::{git_ok, hermetic, temp};
    use std::os::unix::fs::symlink;
    use std::process::Command;

    const MAX: (usize, u64) = (100_000, 200);

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
        fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
            &xs[self.below(xs.len())]
        }
    }

    const DIRS: [&str; 9] = ["", "a", "a/b", "a/b/c", "d", ".hid", "ign", "build", "x y"];
    const NAMES: [&str; 11] = ["f.txt", "g.rs", "h.log", "keep.log", "build", "a", "Z", "data.bin", "-n", "ü.txt", "tmp"];
    const RULES: [&str; 17] = ["*.log", "!keep.log", "build/", "/g.rs", "ign", "a/b/", "*.bin", "!data.bin", "tmp", "d/*", "/x*", "*", "!*/", "!*.rs", "a/**", "**/b", "!/seed.txt"];

    fn join(dir: &str, name: &str) -> String {
        if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") }
    }

    /// .git 을 뺀 모든 항목(폴더 · 파일 · 링크) — 시험이 무엇을 고칠지 고르는 데 쓴다
    fn all_entries(root: &Path, rel: &str, out: &mut Vec<(String, bool)>) {
        let Ok(rd) = std::fs::read_dir(root.join(rel)) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if rel.is_empty() && name == ".git" {
                continue;
            }
            let path = join(rel, &name);
            let ft = e.file_type().unwrap();
            out.push((path.clone(), ft.is_dir()));
            if ft.is_dir() {
                all_entries(root, &path, out);
            }
        }
    }

    fn git_try(root: &Path, args: &[&str]) {
        let _ = hermetic(Command::new("git").arg("-C").arg(root).args(args)).output();
    }

    /// 무작위 한 걸음 — 실패해도(이미 있다 · 없다) 그냥 넘어간다. 돌려주는 것 = 무엇을 했나
    fn step(rng: &mut Rng, root: &Path, outside: &Path) -> String {
        let mut all = Vec::new();
        all_entries(root, "", &mut all);
        let files: Vec<&String> = all.iter().filter(|(_, d)| !d).map(|(p, _)| p).collect();
        let dirs: Vec<&String> = all.iter().filter(|(_, d)| *d).map(|(p, _)| p).collect();
        let some_file = |rng: &mut Rng| (!files.is_empty()).then(|| files[rng.below(files.len())].clone());
        let new_path = |rng: &mut Rng| join(rng.pick(&DIRS), rng.pick(&NAMES));
        let content = |rng: &mut Rng| vec![b'x'; *rng.pick(&[0usize, 10, 150, 250, 400])];
        let op = rng.below(18);
        match op {
            0..=3 => {
                let p = new_path(rng);
                let _ = std::fs::create_dir_all(root.join(&p).parent().unwrap());
                let _ = std::fs::write(root.join(&p), content(rng));
                format!("create {p}")
            }
            4 => {
                let Some(f) = some_file(rng) else { return "none".into() };
                let _ = std::fs::remove_file(root.join(&f));
                format!("delete {f}")
            }
            5 => {
                let (Some(f), to) = (some_file(rng), new_path(rng)) else { return "none".into() };
                let _ = std::fs::create_dir_all(root.join(&to).parent().unwrap());
                let _ = std::fs::rename(root.join(&f), root.join(&to));
                format!("rename {f} -> {to}")
            }
            6 if !dirs.is_empty() => {
                let (d, to) = (dirs[rng.below(dirs.len())].clone(), join(rng.pick(&DIRS), rng.pick(&["n1", "n2", "a"])));
                let _ = std::fs::rename(root.join(&d), root.join(&to));
                format!("rename dir {d} -> {to}")
            }
            7 => {
                let d = join(rng.pick(&DIRS), rng.pick(&["n1", "n2", "e"]));
                let _ = std::fs::create_dir_all(root.join(&d));
                format!("mkdir {d}")
            }
            8 if !dirs.is_empty() => {
                let d = dirs[rng.below(dirs.len())].clone();
                let _ = std::fs::remove_dir_all(root.join(&d));
                format!("rm -r {d}")
            }
            9 => {
                let d = rng.pick(&DIRS).to_string();
                let path = join(&d, ".gitignore");
                if rng.below(4) == 0 {
                    let _ = std::fs::remove_file(root.join(&path));
                } else {
                    let text: Vec<&str> = (0..rng.below(4)).map(|_| *rng.pick(&RULES)).collect();
                    let _ = std::fs::create_dir_all(root.join(&d));
                    let _ = std::fs::write(root.join(&path), text.join("\n"));
                }
                format!("gitignore {path}")
            }
            10 => {
                let (at, kind) = (new_path(rng), rng.below(6));
                let _ = std::fs::create_dir_all(root.join(&at).parent().unwrap());
                let _ = std::fs::remove_file(root.join(&at));
                let target = match kind {
                    0 => PathBuf::from("g.rs"),                   // 안을 가리키는 파일 링크(없을 수도)
                    1 => outside.join("secret.txt"),              // 밖을 가리키는 파일 링크
                    2 => PathBuf::from("nowhere"),                // 끊어진 링크
                    3 => PathBuf::from("a"),                      // 안을 가리키는 폴더 링크
                    4 => outside.to_path_buf(),                   // 밖을 가리키는 폴더 링크
                    _ => root.join(rng.pick(&NAMES)),             // 절대 경로로 안을 가리킴
                };
                let _ = symlink(&target, root.join(&at));
                format!("symlink {at} -> {}", target.display())
            }
            11 => {
                let Some(f) = some_file(rng) else { return "none".into() };
                if rng.below(2) == 0 {
                    let _ = std::fs::write(root.join(&f), content(rng));
                } else if let Ok(mut h) = std::fs::OpenOptions::new().append(true).open(root.join(&f)) {
                    use std::io::Write;
                    let _ = h.write_all(&content(rng));
                }
                format!("modify {f}")
            }
            12 => {
                let f = some_file(rng).unwrap_or_else(|| "f.txt".into());
                let how = rng.below(5);
                match how {
                    0 => git_try(root, &["add", "-A"]),
                    1 => git_try(root, &["add", "-f", "--", &f]),
                    2 => git_try(root, &["rm", "--cached", "-q", "--", &f]),
                    3 => git_try(root, &["commit", "-q", "--allow-empty", "-m", "t"]),
                    _ => git_try(root, &["reset", "-q"]),
                }
                format!("git {how} {f}")
            }
            13 => {
                let path = root.join(".git/info/exclude");
                if rng.below(3) == 0 {
                    let _ = std::fs::remove_file(&path);
                } else {
                    let text: Vec<&str> = (0..rng.below(3)).map(|_| *rng.pick(&RULES)).collect();
                    let _ = std::fs::create_dir_all(path.parent().unwrap());
                    let _ = std::fs::write(&path, text.join("\n"));
                }
                "info/exclude".into()
            }
            14 | 15 => {
                // 편집기처럼 — 곁 파일에 쓰고 이름을 바꿔 덮는다
                let Some(f) = some_file(rng) else { return "none".into() };
                let tmp = format!("{f}.swp");
                let _ = std::fs::write(root.join(&tmp), content(rng));
                let _ = std::fs::rename(root.join(&tmp), root.join(&f));
                format!("save-over {f}")
            }
            16 => {
                let Some(f) = some_file(rng) else { return "none".into() };
                let (a, b) = (root.join(&f), root.join(format!("{f}.hard")));
                let _ = std::fs::hard_link(a, b);
                format!("hardlink {f}")
            }
            _ => {
                // 링크 가리키는 자리 바꾸기 — 링크 이름은 그대로, 가리키는 파일만 지우고 다시 만든다
                let Some(f) = some_file(rng) else { return "none".into() };
                let _ = std::fs::remove_file(root.join(&f));
                let _ = std::fs::write(root.join(&f), content(rng));
                format!("recreate {f}")
            }
        }
    }

    fn setup(name: &str) -> (PathBuf, PathBuf) {
        let root = temp(name);
        let outside = temp(&format!("{name}-out"));
        std::fs::write(outside.join("secret.txt"), "s").unwrap();
        git_ok(&root, &["init", "-q"]);
        std::fs::write(root.join("seed.txt"), "seed").unwrap();
        (root, outside)
    }

    /// 기억한 목록이 새로 만든 목록(옛 길)과 같은가 — 어느 길로 얻었는지를 돌려준다
    fn same(root: &Path, why: &str) -> &'static str {
        let want = build::searchable_with(root, MAX).unwrap();
        let (got, how, _) = get_with(root, MAX).unwrap_or_else(|| panic!("기억하지 못했다: {why}"));
        if *got != want {
            let missing: Vec<&String> = want.iter().filter(|f| !got.contains(f)).take(8).collect();
            let extra: Vec<&String> = got.iter().filter(|f| !want.contains(f)).take(8).collect();
            let blame = |f: Option<&&String>| {
                f.map(|f| {
                    let out = hermetic(Command::new("git").arg("-C").arg(root).args(["check-ignore", "-v", "--no-index", "--", f])).output().unwrap();
                    String::from_utf8_lossy(&out.stdout).into_owned()
                })
            };
            panic!("{why} (길 {how})\n  빠진 것 {missing:?}\n  더한 것 {extra:?}\n  무시 규칙 {:?} / {:?}", blame(missing.first()), blame(extra.first()));
        }
        if std::env::var_os("SEARCHLIST_TRACE").is_some() {
            eprintln!("{why}: {how}");
        }
        how
    }

    /// 무작위 파일 연산(만들기 · 지우기 · 옮기기 · 폴더 옮기기 · .gitignore · 링크 · 큰 파일 · git 색인 · 편집기 저장)을 수백 걸음 하며
    /// 걸음마다 기억한 목록이 새로 만든 목록(옛 길)과 같음을 못 박는다. 씨앗 고정.
    #[test]
    fn remembered_list_equals_a_fresh_list_after_random_file_operations() {
        for seed in [0x9E37_79B9_7F4A_7C15u64, 0xD1B5_4A32_D192_ED03] {
            let (root, outside) = setup(&format!("searchlist-rand-{}", seed & 0xff));
            let (mut rng, mut ops) = (Rng(seed), Vec::new());
            same(&root, "처음");
            assert!(is_live(&root), "감시가 켜지지 않았다 — 이 시험이 아무것도 못 가린다");
            let mut by_how: HashMap<&'static str, usize> = HashMap::new();
            for n in 0..300 {
                // 한 걸음에 1~3 가지를 하고 한 번 견준다(견줌 사이에 사건이 여럿 쌓이는 때도 본다)
                for _ in 0..1 + rng.below(3) {
                    ops.push(step(&mut rng, &root, &outside));
                }
                let tail: Vec<&String> = ops.iter().rev().take(4).collect();
                *by_how.entry(same(&root, &format!("seed {seed:x} step {n} last ops {tail:?}"))).or_default() += 1;
            }
            // 사건 반영이 실제로 쓰였는가 — 폴더 · .gitignore · 색인 일이 아닌 걸음은 다시 만들지 않아야 한다
            eprintln!("seed {seed:x}: 길 {by_how:?}");
            assert!(by_how.get("rebuild").copied().unwrap_or(0) < 230 && by_how.get("refresh").copied().unwrap_or(0) + by_how.get("probe").copied().unwrap_or(0) + by_how.get("hit").copied().unwrap_or(0) > 60, "{by_how:?}");
            forget(&root);
            let _ = std::fs::remove_dir_all(&root);
            let _ = std::fs::remove_dir_all(&outside);
        }
    }

    /// 파일만 만들고 · 지우고 · 고치는 일(폴더 · 무시 규칙 · 색인이 안 바뀌는 일)은 다시 만들지 않고 반영한다
    #[test]
    fn plain_file_changes_are_applied_without_rebuilding() {
        let (root, outside) = setup("searchlist-plain");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "a").unwrap();
        std::fs::write(root.join(".gitignore"), "*.log\n").unwrap();
        same(&root, "처음");
        let mut hows = Vec::new();
        std::fs::write(root.join("src/new.rs"), "n").unwrap(); // 새 이름
        hows.push(same(&root, "새 파일"));
        std::fs::write(root.join("src/noise.log"), "n").unwrap(); // 무시되는 새 이름
        hows.push(same(&root, "무시되는 새 파일"));
        assert!(!get_with(&root, MAX).unwrap().0.iter().any(|f| f == "src/noise.log"));
        std::fs::write(root.join("src/a.rs"), vec![b'x'; 500]).unwrap(); // 윗선을 넘는다
        hows.push(same(&root, "큰 파일"));
        assert!(!get_with(&root, MAX).unwrap().0.iter().any(|f| f == "src/a.rs"));
        std::fs::write(root.join("src/a.rs"), "small").unwrap(); // 다시 윗선 아래로
        hows.push(same(&root, "다시 작아짐"));
        assert!(get_with(&root, MAX).unwrap().0.iter().any(|f| f == "src/a.rs"));
        std::fs::remove_file(root.join("src/new.rs")).unwrap();
        hows.push(same(&root, "지움"));
        symlink(outside.join("secret.txt"), root.join("src/out.rs")).unwrap(); // 밖을 가리키는 링크
        hows.push(same(&root, "밖 링크"));
        assert!(!get_with(&root, MAX).unwrap().0.iter().any(|f| f == "src/out.rs"));
        std::fs::rename(root.join("src/a.rs"), root.join("src/b.rs")).unwrap();
        hows.push(same(&root, "이름 바꿈"));
        assert!(!hows.contains(&"rebuild"), "파일 일만 있었는데 처음부터 다시 만들었다: {hows:?}");
        // 폴더가 생기면 다시 만들고, 그 안의 파일도 곧 보인다
        std::fs::create_dir_all(root.join("lib")).unwrap();
        std::fs::write(root.join("lib/x.rs"), "x").unwrap();
        same(&root, "새 폴더");
        assert!(get_with(&root, MAX).unwrap().0.iter().any(|f| f == "lib/x.rs"));
        // .gitignore 를 고치면 무시되던 것이 나타나고 · 안 되던 것이 사라진다
        std::fs::write(root.join(".gitignore"), "src/\n").unwrap();
        same(&root, "무시 규칙 바뀜");
        assert!(!get_with(&root, MAX).unwrap().0.iter().any(|f| f == "src/b.rs"));
        forget(&root);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    /// 감시를 못 켜는 폴더(git 이 아니다 · 큰 저장소의 하위 폴더)는 기억하지 않는다
    #[test]
    fn not_remembered_when_the_folder_is_not_its_own_git_repo() {
        let plain = temp("searchlist-plain-dir");
        std::fs::write(plain.join("a.txt"), "a").unwrap();
        assert!(get_with(&plain, MAX).is_none());
        let (root, outside) = setup("searchlist-sub");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/a.txt"), "a").unwrap();
        assert!(get_with(&root.join("sub"), MAX).is_none());
        forget(&root);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
        let _ = std::fs::remove_dir_all(&plain);
    }

    /// git 작업 트리(.git 이 파일)에서도 같다
    #[test]
    fn worktree_checkout_is_remembered_too() {
        let (root, outside) = setup("searchlist-wt");
        git_ok(&root, &["add", "seed.txt"]);
        git_ok(&root, &["commit", "-q", "-m", "seed"]);
        let wt = std::env::temp_dir().join(format!("code-lanes-searchlist-wt2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&wt);
        git_ok(&root, &["worktree", "add", "-q", "--detach", wt.to_str().unwrap()]);
        let wt = std::fs::canonicalize(&wt).unwrap();
        same(&wt, "처음");
        assert!(is_live(&wt));
        std::fs::write(wt.join("new.txt"), "n").unwrap();
        same(&wt, "새 파일");
        git_ok(&wt, &["add", "new.txt"]);
        same(&wt, "색인에 더함");
        std::fs::write(wt.join(".gitignore"), "new.txt\n").unwrap();
        same(&wt, "무시 규칙(이미 추적 중이라 그대로)");
        git_ok(&wt, &["rm", "--cached", "-q", "new.txt"]);
        same(&wt, "추적을 뗌(이제 무시됨)");
        assert!(!get_with(&wt, MAX).unwrap().0.iter().any(|f| f == "new.txt"));
        forget(&wt);
        forget(&root);
        let _ = std::fs::remove_dir_all(&wt);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    /// 쉬면 버리고, 버린 뒤 물으면 다시 만든다
    #[test]
    fn sweep_drops_an_idle_list_and_it_comes_back_on_the_next_ask() {
        let (root, outside) = setup("searchlist-sweep");
        same(&root, "처음");
        sweep_matching(Duration::from_secs(3600), Duration::from_secs(3600), &|r| r == root);
        assert!(is_live(&root));
        sweep_matching(Duration::ZERO, Duration::ZERO, &|r| r == root);
        assert!(!is_live(&root));
        same(&root, "버린 뒤");
        assert!(is_live(&root));
        forget(&root);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    /// 기다리지 않는 물음: 기억이 없거나 깨졌으면 None(부르는 쪽이 옛 길로 답한다)을 바로 돌려주고, 뒷줄기가 짓고 나면 기억을 쓴다.
    /// 기억을 돌려줄 때마다 그 목록은 새로 지은 목록과 같다
    #[test]
    fn a_missing_or_broken_memory_is_rebuilt_behind_the_asking_query() {
        let (root, outside) = setup("searchlist-behind");
        let wait_some = |why: &str| -> Got {
            let t = Instant::now();
            loop {
                if let Some(got) = get_mode(&root, MAX, false) {
                    return got;
                }
                assert!(t.elapsed() < Duration::from_secs(90), "뒷줄기가 끝나지 않았다: {why}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let fresh = || build::searchable_with(&root, MAX).unwrap();
        let t = Instant::now();
        assert!(get_mode(&root, MAX, false).is_none(), "처음 물음이 짓기를 기다렸다");
        assert!(t.elapsed() < Duration::from_millis(200), "None 을 돌려주는 데 {:?}", t.elapsed());
        let got = wait_some("처음");
        assert_eq!(*got.0, fresh());
        assert!(matches!(got.1, "hit" | "refresh" | "probe"), "뒷줄기가 지은 기억을 곧바로 썼다: {}", got.1);
        // 폴더를 만들면 기억이 깨진다 — 방금 지었으니 잠시 옛 길로만 답하다가(CHURN) 뒷줄기가 다시 짓는다
        std::fs::create_dir_all(root.join("fresh_dir/sub")).unwrap();
        std::fs::write(root.join("fresh_dir/sub/x.txt"), "x\n").unwrap();
        assert!(get_mode(&root, MAX, false).is_none());
        let got = wait_some("폴더를 만든 뒤");
        assert_eq!(*got.0, fresh());
        assert!(got.0.iter().any(|f| f == "fresh_dir/sub/x.txt"));
        // 기억이 있는 동안 파일 사건은 기다리지 않고 반영한다
        std::fs::write(root.join("fresh_dir/y.txt"), "y\n").unwrap();
        let got = get_mode(&root, MAX, false).expect("기억이 있는데 None");
        assert!(got.0.iter().any(|f| f == "fresh_dir/y.txt"));
        assert_eq!(*got.0, fresh());
        // 쉬면 버리고, 버린 뒤 첫 물음은 다시 기다리지 않는다
        sweep_matching(Duration::ZERO, Duration::ZERO, &|r| r == root);
        assert!(get_mode(&root, MAX, false).is_none());
        assert_eq!(*wait_some("버린 뒤").0, fresh());
        forget(&root);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }
}
