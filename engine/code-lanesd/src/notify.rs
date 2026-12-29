//! 고친 것을 곧바로 알아채는 깨우개 — Linux inotify(libc 만).
//!
//! 판정은 늘 도장 비교(build::stamps · diff)가 한다. 이것은 "지금 훑어 보라"고 깨우는 일만 한다 — 달지 못했거나 놓쳐도
//! 도장을 훑는 길이 그대로 있어, 이것이 없거나 틀려도 지도 결과는 같고 늦어질 뿐이다(고친 뒤 = 처음부터 지은 결과).
//! 훑는 사이는 TICK 이고, 목록의 모든 고침을 들을 수 있는 동안만(`covers`) build::CALM_LOOK 으로 늘어난다.
//!
//! 쓰는 차례(놓치지 않는 약속): 깨어난 뒤 읽어 둔 사건은 비워지므로, 도장을 보기 전에 반드시 한 번 비운다. 도장을 본 뒤에
//! 일어난 쓰기는 다음 사건으로 남아 곧 다시 깨운다.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const NAP: Duration = Duration::from_millis(20); // 멈추라는 말을 보는 사이
const COALESCE: Duration = Duration::from_millis(10); // 첫 사건 뒤 한 묶음으로 모으는 사이(편집기는 쓰기 · 닫기 · 이름 바꾸기를 잇달아 낸다)
const QUEUE: usize = 64 * 1024;
/// 한 저장소에서 달아 두는 폴더 수의 윗선 — 넘는 폴더에는 달지 않는다(그 폴더의 고침은 TICK 마다 훑는 길이 알아챈다). 커널의 윗선은 이 사용자의 모든 프로그램이
/// 나눠 쓰므로 한 저장소가 다 가져가지 않게 한다
const MAX_FOLDERS: usize = 50_000;

/// 달아 둔 폴더 — 파일 사건(쓰기 · 만들기 · 지우기 · 옮기기 · 바뀐 속성)만 본다
const MASK: u32 = libc::IN_MODIFY | libc::IN_CLOSE_WRITE | libc::IN_ATTRIB | libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_ONLYDIR;

/// 한 번 깨어서 들은 것
#[derive(Debug, Default, PartialEq, Clone)]
pub struct Heard {
    /// 만들어지거나 옮겨 들어온 것의 부모 폴더(뿌리 기준, 뿌리는 "") — 목록에 없는 폴더면 목록을 다시 뽑아야 한다
    pub born_in: Vec<String>,
    /// 사건을 흘렸다(큐 넘침) — 무엇이 바뀌었는지 모른다
    pub lost: bool,
    /// 파일(뿌리 기준 경로)마다 들은 마지막 사건이 쓰기를 마친 것인가 — true = 닫음(IN_CLOSE_WRITE) · 옮겨 들어옴 · 옮겨 나감 · 지움,
    /// false = 만들었거나 쓰는 중(IN_CREATE · IN_MODIFY). 속성만 바뀐 파일(IN_ATTRIB)은 앞 상태를 그대로 두고, 처음이면 마친 것으로 센다.
    pub last: HashMap<String, bool>,
    /// 폴더가 생기거나 없어지거나 옮겨졌다 · 이름 없는 사건을 들었다 — 목록을 다시 뽑는 일이라 가라앉기를 일찍 끝내지 않는다
    pub folders: bool,
}

impl Heard {
    /// 들은 파일이 모두 쓰기를 마쳤다(마지막 사건이 닫음 · 옮김 · 지움). 사건을 흘렸거나 폴더가 달라졌거나 들은 것이 없으면 false —
    /// 그때는 모르므로 QUIET 만큼 조용해질 때까지 기다린다.
    pub fn ended(&self) -> bool {
        !self.lost && !self.folders && !self.last.is_empty() && self.last.values().all(|e| *e)
    }

    /// 뒤에 들은 것을 합친다 — 같은 파일은 뒤 사건이 앞 사건을 덮는다
    fn merge(&mut self, later: Heard) {
        self.lost |= later.lost;
        self.folders |= later.folders;
        self.born_in.extend(later.born_in);
        self.born_in.sort();
        self.born_in.dedup();
        self.last.extend(later.last);
    }
}

pub enum Rang {
    /// 멈추라는 말이 섰다
    Stop,
    /// 기다린 만큼 조용했다
    Quiet,
    Heard(Heard),
}

pub struct Wake {
    fd: i32,
    root: PathBuf,
    /// 달린 감시 번호 → 폴더(뿌리 기준)
    at: HashMap<i32, String>,
    /// 달린 폴더 → 감시 번호 — 이름 차례라 한 폴더와 그 안의 것이 이어져 있다(forget 이 달린 것을 모두 훑지 않게)
    has: BTreeMap<String, i32>,
    /// 달 수 있는 폴더 수(MAX_FOLDERS — 시험만 줄인다)
    most: usize,
    /// 마지막 목록의 폴더(윗폴더까지) — 모두 달려 있어야 covers
    want: HashSet<String>,
    /// want 에 모두 달려 있다 — sync 가 세고, 하나라도 잊으면 다음 sync 까지 아니다(폴더가 달라졌으니 목록을 곧 다시 뽑는다)
    whole: bool,
    /// 마지막 sync 가 단 뿌리 폴더의 정체(root_id)
    top: Option<(u64, u64, PathBuf)>,
    /// 마지막 목록에 사건이 오지 않을 수 있는 것이 있다(링크 · 다른 이름이 있는 파일 · 다른 기계가 고칠 수 있는 파일계)
    deaf: bool,
    /// 사건을 흘렸다 — 달아 둔 것과 이름이 맞는지 모른다. 다음 sync 가 모두 새로 단다
    doubt: bool,
}

/// 이 파일계의 고침은 모두 이 기계에서 일어나 사건으로 들린다 — 아는 것만(ext2~4 · xfs · btrfs · f2fs · tmpfs). NFS · SMB · FUSE · 겹친 파일계(overlay) 등은
/// 다른 기계나 아래층에서 고쳐도 사건이 없다
fn hears_all(path: &Path) -> bool {
    let Ok(c) = CString::new(path.as_os_str().as_bytes()) else { return false };
    // SAFETY: statfs 는 모두 0 이어도 되는 값이고, c 는 끝이 0 인 경로다
    let kind = unsafe {
        let mut st: libc::statfs = std::mem::zeroed();
        if libc::statfs(c.as_ptr(), &mut st) != 0 {
            return false;
        }
        st.f_type as i64 & 0xffff_ffff
    };
    [0xef53, 0x5846_5342, 0x9123_683e, 0xf2f5_2010, 0x0102_1994].contains(&kind)
}

/// 지금 그 이름에 있는 뿌리 폴더의 정체(장치 · 번호 · 링크를 푼 자리) — 없으면 None.
/// 폴더를 옮기고 그 자리에 링크를 두면 번호는 그대로이고 푼 자리만 달라진다
fn root_id(root: &Path) -> Option<(u64, u64, PathBuf)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(root).ok()?;
    Some((m.dev(), m.ino(), std::fs::canonicalize(root).ok()?))
}

impl Drop for Wake {
    fn drop(&mut self) {
        // SAFETY: 우리가 연 fd 하나를 한 번 닫는다
        unsafe { libc::close(self.fd) };
    }
}

/// 폴더 이름의 윗폴더들까지(뿌리 "" 포함) 한 묶음으로
fn folders<'a>(files: impl Iterator<Item = &'a String>) -> HashSet<String> {
    let mut out: HashSet<String> = HashSet::from([String::new()]);
    for f in files {
        let mut end = 0;
        while let Some(i) = f[end..].find('/') {
            end += i;
            out.insert(f[..end].to_string());
            end += 1;
        }
    }
    out
}

impl Wake {
    /// 뿌리와 목록에 든 파일의 폴더(윗폴더 포함)에 단다. 못 열면 None — 그때는 훑기만 한다.
    pub fn new(root: &Path, listed: &[String], aside: &[String]) -> Option<Wake> {
        // SAFETY: 인자 없는 시스템 호출 하나
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        let mut w = Wake { fd, root: root.to_path_buf(), at: HashMap::new(), has: Default::default(), most: MAX_FOLDERS, want: HashSet::new(), whole: false, top: None, deaf: true, doubt: false };
        w.sync(listed, aside);
        Some(w)
    }

    /// 목록이 새로 뽑힌 뒤 — 새 폴더에 단다(달린 것은 그대로 둔다). 새로 단 것이 있으면 true — 달기 앞의 고침은 못 들었으니 한 번 더 훑어야 한다
    pub fn sync(&mut self, listed: &[String], aside: &[String]) -> bool {
        use std::os::unix::fs::MetadataExt;
        let top = root_id(&self.root); // 달기 전에 본다 — 다는 사이에 바뀌면 다음 moved 가 알아챈다
        if std::mem::take(&mut self.doubt) || top != self.top {
            self.forget("");
        }
        self.top = top;
        self.want = folders(listed.iter().chain(aside));
        let mut new = false;
        for d in std::mem::take(&mut self.want) {
            new |= !self.has.contains_key(&d) && self.add(&d);
            self.want.insert(d);
        }
        self.whole = self.want.iter().all(|d| self.has.contains_key(d));
        // 링크가 가리키는 파일 · 다른 이름으로도 고칠 수 있는 파일은 이 폴더에 사건이 없다
        let plain = |f: &String| std::fs::symlink_metadata(self.root.join(f)).map_or(true, |m| m.is_file() && m.nlink() == 1);
        self.deaf = !self.want.iter().all(|d| hears_all(&self.root.join(d))) || !listed.iter().all(plain);
        new
    }

    /// 마지막 목록에 든 파일의 고침이 모두 사건으로 들리는가 — 그 폴더(윗폴더까지)에 모두 달려 있고, 흘린 사건이 없고, 사건이 오지 않을 수 있는 파일이 없고,
    /// 뿌리가 단 뒤로 그 폴더 그대로다
    pub fn covers(&self) -> bool {
        self.whole && !self.deaf && !self.doubt && !self.moved()
    }

    /// 뿌리 이름에 있는 폴더가 단 것과 다르다(옮기고 새로 놓음 · 뿌리 링크를 돌려 놓음 · 윗폴더째 바뀜). 감시는 이름이 아니라 폴더에 붙어 있고 뿌리의 윗폴더에는
    /// 달지 않아 사건이 없다 — 참이면 목록을 다시 뽑아 sync 해야 새 폴더가 들린다
    pub fn moved(&self) -> bool {
        root_id(&self.root) != self.top
    }

    fn add(&mut self, rel: &str) -> bool {
        if self.has.contains_key(rel) {
            return true;
        }
        if self.has.len() >= self.most {
            return false;
        }
        let path = if rel.is_empty() { self.root.clone() } else { self.root.join(rel) };
        let Ok(c) = CString::new(path.as_os_str().as_bytes()) else { return false };
        // 뿌리는 링크여도 따라간다(사람이 그 이름으로 준 폴더다). 안쪽 폴더가 그 사이 링크로 바뀌었으면 따라가지 않는다 — 나무 밖을 듣게 된다
        let mask = if rel.is_empty() { MASK } else { MASK | libc::IN_DONT_FOLLOW };
        // SAFETY: c 는 끝이 0 인 경로, fd 는 이 줄기가 쥔 것
        let wd = unsafe { libc::inotify_add_watch(self.fd, c.as_ptr(), mask) };
        if wd < 0 {
            return false;
        }
        // 같은 폴더에 두 번 달면 커널은 같은 번호를 준다 — 옮겨진 폴더의 앞 이름은 이제 달린 것이 아니다
        if let Some(old) = self.at.insert(wd, rel.to_string()) {
            self.unname(&old, wd);
        }
        self.has.insert(rel.to_string(), wd);
        true
    }

    /// 옮겨지거나 없어진 폴더와 그 안을 잊는다 — 감시는 이름이 아니라 폴더에 붙어 있어 옮긴 뒤에도 옛 이름으로 들리고, 잊지 않으면 그 이름으로 다시 생긴 폴더에 달지 않는다
    fn forget(&mut self, rel: &str) {
        let gone: Vec<(String, i32)> = if rel.is_empty() {
            std::mem::take(&mut self.has).into_iter().collect()
        } else {
            // "rel/" 부터 "rel0" 앞까지(`0` 은 `/` 다음 글자) = 그 안의 것 모두
            let inside = self.has.range(format!("{rel}/")..format!("{rel}0")).map(|(f, wd)| (f.clone(), *wd));
            inside.chain(self.has.get(rel).map(|wd| (rel.to_string(), *wd))).collect()
        };
        for (f, wd) in gone {
            // SAFETY: 우리 fd 에 단 번호 하나를 뗀다. 이미 풀린 번호면 오류만 난다(번호는 다시 쓰이지 않는다)
            unsafe { libc::inotify_rm_watch(self.fd, wd) };
            self.at.remove(&wd);
            self.unname(&f, wd);
        }
    }

    /// 그 이름이 이 번호로 달려 있었으면 지운다(그 사이 다른 폴더에 다시 단 이름은 그대로)
    fn unname(&mut self, rel: &str, wd: i32) {
        if self.has.get(rel).is_none_or(|now| *now == wd) {
            self.has.remove(rel);
            self.whole &= !self.want.contains(rel);
        }
    }

    /// 새로 생긴 폴더(와 그 안의 폴더)에 단다 — 숨김 · 안 읽는 폴더는 목록도 건너뛴다
    fn add_tree(&mut self, rel: &str) {
        let mut left = vec![rel.to_string()];
        while let Some(rel) = left.pop() {
            if !self.add(&rel) {
                continue;
            }
            let Ok(rd) = std::fs::read_dir(self.root.join(&rel)) else { continue };
            for e in rd.flatten() {
                let (Ok(name), Ok(ft)) = (e.file_name().into_string(), e.file_type()) else { continue };
                if ft.is_dir() && !name.starts_with('.') && !crate::build::SKIP_DIRS.contains(&name.as_str()) {
                    left.push(format!("{rel}/{name}").trim_start_matches('/').to_string());
                }
            }
        }
    }

    /// 쌓인 사건을 모두 읽어 비운다. 없으면 None.
    fn drain(&mut self) -> Option<Heard> {
        let mut heard: Option<Heard> = None;
        let mut buf = vec![0u8; QUEUE];
        loop {
            // SAFETY: buf 는 QUEUE 바이트, fd 는 이 줄기가 쥔 것
            let n = unsafe { libc::read(self.fd, buf.as_mut_ptr().cast(), QUEUE) };
            if n <= 0 {
                break;
            }
            let h = heard.get_or_insert_with(Heard::default);
            let (mut at, n) = (0usize, n as usize);
            let head = std::mem::size_of::<libc::inotify_event>();
            while at + head <= n {
                // SAFETY: 위에서 머리 하나가 버퍼 안에 있음을 보았다. 정렬이 맞지 않을 수 있어 읽어 복사한다
                let ev: libc::inotify_event = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(at).cast()) };
                let name_at = at + head;
                let end = (name_at + ev.len as usize).min(n);
                at = end;
                if ev.mask & libc::IN_Q_OVERFLOW != 0 {
                    h.lost = true;
                    self.doubt = true;
                    continue;
                }
                if ev.mask & libc::IN_IGNORED != 0 {
                    // 폴더가 지워져 감시가 풀렸다 — 같은 이름으로 다시 생기면 새로 달 수 있게 잊는다
                    if let Some(rel) = self.at.remove(&ev.wd) {
                        self.unname(&rel, ev.wd);
                    }
                    continue;
                }
                let Some(dir) = self.at.get(&ev.wd).cloned() else { continue };
                // 어느 파일의 사건인가 — 쓰기를 마쳤는지(닫음 · 옮김 · 지움) 가라앉기가 본다. 이름이 없거나 폴더의 사건이면 목록 일이다
                let raw = &buf[name_at..end];
                let name = &raw[..raw.iter().position(|b| *b == 0).unwrap_or(raw.len())];
                // 옮겨 나감 · 지워짐 · 옮겨 들어와 덮음 — 그 이름에 달려 있던 것은 이제 다른 폴더다
                if ev.mask & libc::IN_ISDIR != 0 && ev.mask & (libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_DELETE) != 0 {
                    let name = String::from_utf8_lossy(name);
                    self.forget(&if dir.is_empty() { name.into_owned() } else { format!("{dir}/{name}") });
                }
                if name.is_empty() || ev.mask & libc::IN_ISDIR != 0 {
                    h.folders = true;
                } else {
                    let path = if dir.is_empty() { String::from_utf8_lossy(name).into_owned() } else { format!("{dir}/{}", String::from_utf8_lossy(name)) };
                    if ev.mask & (libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_MOVED_FROM | libc::IN_DELETE) != 0 {
                        h.last.insert(path, true);
                    } else if ev.mask & (libc::IN_CREATE | libc::IN_MODIFY) != 0 {
                        h.last.insert(path, false);
                    } else {
                        h.last.entry(path).or_insert(true); // 속성만 — 쓰는 중이던 파일을 마쳤다고 하지 않는다
                    }
                }
                if ev.mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0 {
                    h.born_in.push(dir.clone());
                    if ev.mask & libc::IN_ISDIR != 0 {
                        let name = String::from_utf8_lossy(name).into_owned();
                        if !name.starts_with('.') && !crate::build::SKIP_DIRS.contains(&name.as_str()) {
                            self.add_tree(&if dir.is_empty() { name } else { format!("{dir}/{name}") });
                        }
                    }
                }
            }
        }
        heard.map(|mut h| {
            h.born_in.sort();
            h.born_in.dedup();
            h
        })
    }

    /// 최대 max 까지 기다려 사건이 오면 한 묶음으로 모아 돌려준다. 멈추라는 말이 서면 Stop.
    /// 묶음은 들은 파일이 모두 쓰기를 마칠 때까지(Heard::ended) 최대 COALESCE 만큼 모은다 — 편집기는 쓰기 · 닫기 · 이름 바꾸기를 잇달아 내는데,
    /// 첫 사건에 이미 닫기까지 들어 있으면(한 번에 쓰고 닫는 편집기) 더 모으지 않고 곧 돌려준다.
    pub fn wait(&mut self, max: Duration, stop: &AtomicBool) -> Rang {
        let until = Instant::now() + max;
        loop {
            if stop.load(Ordering::SeqCst) {
                return Rang::Stop;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Rang::Quiet;
            }
            let ms = left.min(NAP).as_millis().max(1) as i32;
            let mut p = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
            // SAFETY: p 하나를 가리키고 개수도 하나
            let r = unsafe { libc::poll(&mut p, 1, ms) };
            if r > 0 && p.revents & libc::POLLIN != 0 {
                if let Some(mut heard) = self.drain() {
                    // 쓰기 · 닫기 · 이름 바꾸기가 한 묶음이 되게 — 아직 쓰는 파일이 있으면 COALESCE 안에서 닫기를 더 기다린다
                    let began = Instant::now();
                    while !heard.ended() && !heard.lost && began.elapsed() < COALESCE {
                        let left = COALESCE.saturating_sub(began.elapsed()).as_millis().max(1) as i32;
                        let mut p = libc::pollfd { fd: self.fd, events: libc::POLLIN, revents: 0 };
                        // SAFETY: 위와 같다
                        if unsafe { libc::poll(&mut p, 1, left) } > 0 {
                            if let Some(more) = self.drain() {
                                heard.merge(more);
                            }
                        }
                    }
                    return Rang::Heard(heard);
                }
            } else if r < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                std::thread::sleep(left.min(NAP)); // 읽을 수 없는 fd — 깨우개 없이 흐른 시간으로 센다
            }
        }
    }

    /// quiet 동안 사건이 없을 때까지 기다린다(cap 이 넘으면 그만). 기다리는 사이에 들은 사건(새 폴더의 부모 · 큐 넘침)은
    /// 모아서 돌려준다 — 버리면 목록 다시 뽑기가 옛 길(RELIST, 최대 10초)로 늦어진다. 멈추라는 말이 서면 stop.
    #[cfg(test)] // 서버는 깨울 때 들은 것을 넘기는 settle_after 만 부른다 — 시험이 깨운 것 없는 옛 길을 본다
    pub fn settle(&mut self, quiet: Duration, cap: Duration, stop: &AtomicBool) -> Settled {
        self.settle_after(None, quiet, cap, stop)
    }

    /// settle 에 깨울 때 들은 것(first)을 더한 것 — 깨운 뒤 지금까지 들은 파일이 **모두 쓰기를 마쳤으면**(마지막 사건이 닫음 · 옮김 · 지움) 기다리지 않고 곧
    /// 돌려준다(early). 한 파일이라도 쓰는 중이면(마지막 사건이 쓰기) quiet 만큼 조용해질 때까지 기다리는 앞 길 그대로이고, 닫기를 들으면 그때 곧 끝낸다.
    /// 사건을 흘렸거나 폴더가 달라졌으면 모르므로 앞 길 그대로. 이 길이 틀려도(닫은 뒤 곧 다시 여는 쓰기) 읽은 뒤 도장이 달라져 다음 차례에 다시 읽으므로 결과는 같다.
    pub fn settle_after(&mut self, first: Option<&Heard>, quiet: Duration, cap: Duration, stop: &AtomicBool) -> Settled {
        let until = Instant::now() + cap;
        let mut heard = Heard::default();
        // 깨운 뒤 지금까지 들은 파일들의 마지막 상태 — 알아채고 목록을 훑는 사이 쌓인 사건도 먼저 비워 합친다
        let mut state = first.cloned().unwrap_or_default();
        if first.is_some() {
            if let Some(more) = self.drain() {
                state.merge(more.clone());
                heard.merge(more);
            }
            if state.ended() {
                return Settled { stop: stop.load(Ordering::SeqCst), heard, early: true };
            }
        }
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Settled { stop: stop.load(Ordering::SeqCst), heard, early: false };
            }
            match self.wait(quiet.min(left), stop) {
                Rang::Stop => return Settled { stop: true, heard, early: false },
                Rang::Quiet => return Settled { stop: false, heard, early: false },
                Rang::Heard(h) => {
                    state.merge(h.clone());
                    heard.merge(h);
                    if first.is_some() && state.ended() {
                        return Settled { stop: stop.load(Ordering::SeqCst), heard, early: true };
                    }
                }
            }
        }
    }
}

/// 가라앉기를 기다린 결과
pub struct Settled {
    /// 멈추라는 말이 섰다
    pub stop: bool,
    /// quiet 만큼 조용해지길 기다리지 않고 들은 파일이 모두 쓰기를 마쳐서(닫음 · 옮김) 끝냈다
    pub early: bool,
    /// 기다리는 사이에 들은 것(없으면 비어 있다)
    pub heard: Heard,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::testkit::temp;

    /// 곧 조용해진다. 나란히 도는 시험이 프로세스를 가르면 그 자식이 방금 쓴 파일을 물려받았다가 늦게 닫아, 달고 난 뒤에 사건이 하나 들릴 수 있다
    fn hushes(w: &mut Wake, stop: &AtomicBool) -> bool {
        (0..20).any(|_| matches!(w.wait(Duration::from_millis(80), stop), Rang::Quiet))
    }

    #[test]
    fn folders_include_every_parent_and_the_root() {
        let got = folders(["a/b/c.rs".to_string(), "d.rs".to_string()].iter());
        assert_eq!(got, HashSet::from([String::new(), "a".to_string(), "a/b".to_string()]));
    }

    /// 파일을 고치면 곧 깨고, 조용하면 기다린 만큼만 기다린다. 새 폴더와 그 안의 새 파일도 듣는다.
    #[test]
    fn wakes_on_write_and_hears_new_folders() {
        let d = temp("notify-wake");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.rs"), "1").unwrap();
        let stop = AtomicBool::new(false);
        let mut w = Wake::new(&d, &["src/a.rs".to_string()], &[]).unwrap();
        assert!(hushes(&mut w, &stop));
        std::fs::write(d.join("src/a.rs"), "22").unwrap();
        let t = Instant::now();
        assert!(matches!(w.wait(Duration::from_secs(5), &stop), Rang::Heard(h) if !h.lost && h.born_in.is_empty()));
        assert!(t.elapsed() < Duration::from_millis(500), "{:?}", t.elapsed());
        // 비운 뒤라 조용하다
        assert!(hushes(&mut w, &stop));
        // 새 폴더 → 그 폴더에 단다 → 그 안의 새 파일도 들린다(부모 폴더가 알려진다)
        std::fs::create_dir_all(d.join("src/new")).unwrap();
        assert!(matches!(w.wait(Duration::from_secs(5), &stop), Rang::Heard(h) if h.born_in == ["src"]));
        std::fs::write(d.join("src/new/b.rs"), "x").unwrap();
        assert!(matches!(w.wait(Duration::from_secs(5), &stop), Rang::Heard(h) if h.born_in == ["src/new"]));
        // 숨김 · 안 읽는 폴더에는 달지 않는다
        std::fs::create_dir_all(d.join(".cache/x")).unwrap();
        std::fs::create_dir_all(d.join("node_modules/x")).unwrap();
        let _ = w.wait(Duration::from_millis(100), &stop);
        assert!(!w.has.contains_key(".cache") && !w.has.contains_key("node_modules") && w.has.contains_key("src/new"));
        // 멈추라는 말
        stop.store(true, Ordering::SeqCst);
        assert!(matches!(w.wait(Duration::from_secs(5), &stop), Rang::Stop));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 목록의 고침이 모두 들리는 동안만 covers — 안 달린 폴더 · 링크 · 다른 이름이 있는 파일 · 흘린 사건이 있으면 아니다
    #[test]
    fn covers_only_while_every_listed_edit_would_be_heard() {
        let d = temp("notify-covers");
        let stop = AtomicBool::new(false);
        std::fs::create_dir_all(d.join("a/b")).unwrap();
        for f in ["a/b/x.rs", "a/y.rs", "out.rs"] {
            std::fs::write(d.join(f), "1").unwrap();
        }
        let list = ["a/b/x.rs".to_string(), "a/y.rs".to_string()];
        let mut w = Wake::new(&d, &list, &[]).unwrap();
        assert!(hears_all(&d), "시험 폴더의 파일계를 모른다");
        assert!(w.covers() && !w.sync(&list, &[]) && w.covers());
        assert!(!hears_all(Path::new("/proc")));
        // 링크 · 하드링크
        for link in [true, false] {
            let to = d.join("a/z.rs");
            if link { std::os::unix::fs::symlink(d.join("out.rs"), &to).unwrap() } else { std::fs::hard_link(d.join("out.rs"), &to).unwrap() }
            w.sync(&[&list[..], &["a/z.rs".to_string()]].concat(), &[]);
            assert!(!w.covers(), "link={link}");
            std::fs::remove_file(&to).unwrap();
            w.sync(&list, &[]);
            assert!(w.covers());
        }
        // 폴더가 옮겨지면 목록을 새로 뽑을 때까지 · 윗선 때문에 못 단 폴더가 있으면 내내
        std::fs::rename(d.join("a/b"), d.join("a/c")).unwrap();
        assert!(hushes(&mut w, &stop) && !w.covers());
        w.most = w.has.len();
        std::fs::create_dir_all(d.join("a/n")).unwrap();
        w.sync(&["a/c/x.rs".to_string(), "a/n/x.rs".to_string()], &[]);
        assert!(!w.covers());
        // 흘린 사건 — 다시 달 때까지. 다시 단 뒤에도 듣는다
        w.most = MAX_FOLDERS;
        let list = ["a/c/x.rs".to_string()];
        w.sync(&list, &[]);
        assert!(hushes(&mut w, &stop) && w.covers());
        w.doubt = true;
        assert!(!w.covers() && w.sync(&list, &[]) && w.covers());
        assert!(hushes(&mut w, &stop));
        std::fs::write(d.join("a/c/x.rs"), "22").unwrap();
        assert!(matches!(w.wait(Duration::from_secs(5), &stop), Rang::Heard(h) if h.last.contains_key("a/c/x.rs")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 달 수 있는 수를 넘으면 더 달지 않고 달린 것은 그대로 듣는다. 링크인 뿌리는 따라가고, 링크로 바뀐 안쪽 폴더는 따라가지 않는다
    #[test]
    fn folders_past_the_cap_and_links_are_left_to_the_polling_pass() {
        let d = temp("notify-cap");
        let stop = AtomicBool::new(false);
        std::fs::create_dir_all(d.join("real/src")).unwrap();
        std::fs::create_dir_all(d.join("else")).unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join("link")).unwrap();
        std::os::unix::fs::symlink(d.join("else"), d.join("real/away")).unwrap();
        let mut w = Wake::new(&d.join("link"), &["src/a.rs".to_string(), "away/b.rs".to_string()], &[]).unwrap();
        assert_eq!(w.has.keys().collect::<Vec<_>>(), ["", "src"]);
        w.most = 4;
        std::fs::create_dir_all(d.join("real/src/1/2/3/4/5")).unwrap();
        assert!(hushes(&mut w, &stop));
        assert_eq!((w.has.len(), w.at.len()), (4, 4));
        w.sync(&["src/1/2/3/4/5/z.rs".to_string()], &[]);
        assert_eq!((w.has.len(), w.at.len()), (4, 4));
        std::fs::write(d.join("real/src/a.rs"), "1").unwrap();
        assert!(matches!(w.wait(Duration::from_secs(5), &stop), Rang::Heard(h) if h.last.contains_key("src/a.rs")));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 폴더 이름을 바꾸면 옛 이름(그 안의 폴더까지)을 잊고 새 이름으로 듣는다 — 옛 이름으로 다시 생긴 폴더에도 단다.
    /// 감시는 이름이 아니라 폴더에 붙어 있어, 잊지 않으면 새 폴더에는 "이미 달았다"며 달지 않고 옮긴 폴더의 사건은 옛 이름으로 들린다
    #[test]
    fn a_renamed_folder_is_heard_under_its_new_name_and_its_old_name_can_come_back() {
        let d = temp("notify-moved-folder");
        let stop = AtomicBool::new(false);
        std::fs::create_dir_all(d.join("src/a/in")).unwrap();
        std::fs::create_dir_all(d.join("src/keep")).unwrap();
        std::fs::write(d.join("src/a/in/x.rs"), "1").unwrap();
        let mut w = Wake::new(&d, &["src/a/in/x.rs".to_string(), "src/keep/k.rs".to_string()], &[]).unwrap();
        // 쓴 파일이 이 이름으로 들릴 때까지 — 앞 일의 사건이 섞여 와도 된다
        let heard = |w: &mut Wake, f: &str| {
            std::fs::write(d.join(f), "22").unwrap();
            let until = Instant::now() + Duration::from_secs(3);
            while Instant::now() < until {
                if matches!(w.wait(Duration::from_millis(100), &stop), Rang::Heard(h) if h.last.contains_key(f)) {
                    return true;
                }
            }
            false
        };
        std::fs::rename(d.join("src/a"), d.join("src/b")).unwrap();
        assert!(hushes(&mut w, &stop));
        assert!(heard(&mut w, "src/b/in/x.rs"), "옮긴 폴더");
        std::fs::create_dir_all(d.join("src/a/in")).unwrap();
        assert!(hushes(&mut w, &stop));
        assert!(heard(&mut w, "src/a/in/y.rs"), "옛 이름으로 다시 생긴 폴더: {:?}", w.has);
        assert!(heard(&mut w, "src/a/z.rs") && heard(&mut w, "src/b/in/x.rs") && heard(&mut w, "src/keep/k.rs"));
        // 빈 폴더 위로 옮겨 덮는다 · 나무 밖으로 내보낸다
        std::fs::create_dir_all(d.join("src/c")).unwrap();
        assert!(hushes(&mut w, &stop));
        std::fs::rename(d.join("src/b"), d.join("src/c")).unwrap();
        assert!(hushes(&mut w, &stop));
        assert!(heard(&mut w, "src/c/in/x.rs") && heard(&mut w, "src/c/new.rs"), "덮어쓴 이름");
        let out = temp("notify-moved-folder-out");
        std::fs::rename(d.join("src/c"), out.join("c")).unwrap();
        assert!(hushes(&mut w, &stop));
        assert!(!w.has.keys().any(|f| f.starts_with("src/b") || f.starts_with("src/c")), "{:?}", w.has);
        std::fs::write(out.join("c/in/x.rs"), "333").unwrap();
        assert!(hushes(&mut w, &stop), "나무 밖의 폴더를 아직 듣는다");
        assert_eq!(w.at.len(), w.has.len());
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&out);
    }

    /// 뿌리 폴더가 통째로 다른 폴더로 바뀌면(옮기고 새로 놓음 · 뿌리 링크를 돌려 놓음) 사건이 없다 — covers 가 그것을 알아채고, 다음 sync 가 새 폴더에 단다
    #[test]
    fn a_replaced_root_is_noticed_and_watched_again() {
        for link in [false, true] {
            let d = temp(&format!("notify-root-{link}"));
            let stop = AtomicBool::new(false);
            for r in ["one", "two"] {
                std::fs::create_dir_all(d.join(r).join("src")).unwrap();
                std::fs::write(d.join(r).join("src/a.rs"), "1").unwrap();
            }
            let root = d.join("root");
            if link { std::os::unix::fs::symlink("one", &root).unwrap() } else { std::fs::rename(d.join("one"), &root).unwrap() }
            let list = ["src/a.rs".to_string()];
            let mut w = Wake::new(&root, &list, &[]).unwrap();
            assert!(w.covers() && !w.moved() && !w.sync(&list, &[]), "그대로인 뿌리");
            if link {
                std::os::unix::fs::symlink("two", d.join("next")).unwrap();
                std::fs::rename(d.join("next"), &root).unwrap();
            } else {
                std::fs::rename(&root, d.join("old")).unwrap();
                assert!(w.moved() && !w.covers(), "뿌리가 없는 사이");
                std::fs::rename(d.join("two"), &root).unwrap();
            }
            assert!(w.moved() && !w.covers(), "link={link}");
            assert!(w.sync(&list, &[]) && w.covers() && !w.moved(), "link={link}");
            assert!(hushes(&mut w, &stop));
            std::fs::write(root.join("src/a.rs"), "22").unwrap();
            assert!(matches!(w.wait(Duration::from_secs(5), &stop), Rang::Heard(h) if h.last.contains_key("src/a.rs")), "link={link}");
            assert!(hushes(&mut w, &stop));
            std::fs::write(d.join(if link { "one" } else { "old" }).join("src/a.rs"), "333").unwrap();
            assert!(hushes(&mut w, &stop), "앞 뿌리를 아직 듣는다");
            // 같은 폴더를 옮기고 그 자리에 링크를 두었다
            std::fs::rename(std::fs::canonicalize(&root).unwrap(), d.join("moved")).unwrap();
            let _ = std::fs::remove_file(&root);
            std::os::unix::fs::symlink("moved", &root).unwrap();
            assert!(w.moved() && !w.covers() && w.sync(&list, &[]) && !w.moved(), "link={link}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// 폴더를 많이 지워도 지운 수만큼만 일한다(달린 폴더 모두를 지운 폴더마다 훑지 않는다) · 이름 앞이 같은 옆 폴더는 그대로 듣는다
    #[test]
    fn forgetting_many_folders_is_quick_and_spares_their_siblings() {
        // 폴더 수천 개를 디스크에 만들고 지우면 그 기록이 밀려, 같은 때 도는 시험의 파일 쓰기(sync_all)가 몇 초 늦는다 — 메모리 파일계를 쓴다
        let shm = PathBuf::from(format!("/dev/shm/code-lanes-notify-many-{}", std::process::id()));
        let d = if std::fs::create_dir(&shm).is_ok() { shm } else { temp("notify-many") };
        let stop = AtomicBool::new(false);
        let near = ["gone-b", "gone.b", "gone0", "gone b", "gon", "keep/gone"].map(String::from);
        let list: Vec<String> = (0..2000).map(|i| format!("gone/g{}/{i}/x.rs", i % 40)).chain((0..6000).map(|i| format!("keep/k{}/{i}/x.rs", i % 40))).chain(near.iter().map(|n| format!("{n}/x.rs"))).collect();
        for f in &list {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
        }
        let mut w = Wake::new(&d, &list, &[]).unwrap();
        let before = w.at.len();
        std::fs::remove_dir_all(d.join("gone")).unwrap();
        // 이 줄기가 쓴 CPU — 벽시계로 재면 기계가 바쁜 만큼 늘어난다
        let spent = || {
            let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
            // SAFETY: t 는 쓸 자리 하나다
            unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
            Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
        };
        let clock = spent();
        assert!(hushes(&mut w, &stop));
        let took = spent() - clock;
        assert_eq!((before - w.at.len(), w.at.len()), (2041, w.has.len()));
        assert!(near.iter().all(|n| w.has.contains_key(n)));
        assert!(took < Duration::from_millis(400), "{took:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 계속 쓰는 동안은 가라앉지 않고, 멈추면 quiet 만큼 뒤에 가라앉는다
    /// 가라앉기를 기다리는 사이에 들은 새 폴더 · 그 안의 새 파일은 버리지 않고 돌려준다(목록을 다시 뽑게)
    #[test]
    fn settle_hands_back_what_it_heard_while_waiting() {
        let d = temp("notify-settle-heard");
        std::fs::write(d.join("a.rs"), "1").unwrap();
        let stop = AtomicBool::new(false);
        let mut w = Wake::new(&d, &["a.rs".to_string()], &[]).unwrap();
        // 조용하면 비어 있다
        assert!(hushes(&mut w, &stop));
        let quiet = w.settle(Duration::from_millis(30), Duration::from_millis(300), &stop);
        assert!(!quiet.stop && quiet.heard == Heard::default(), "{:?}", quiet.heard);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(20));
                std::fs::create_dir_all(d.join("fresh")).unwrap();
                std::thread::sleep(Duration::from_millis(40));
                std::fs::write(d.join("fresh/x.rs"), "x").unwrap();
            });
            let got = w.settle(Duration::from_millis(150), Duration::from_millis(1500), &stop);
            assert!(!got.stop && !got.heard.lost, "{:?}", got.heard);
            // 뿌리에 새 폴더가 생겼고, 그 안에 새 파일이 생겼다
            assert!(got.heard.born_in.iter().any(|b| b.is_empty()) && got.heard.born_in.iter().any(|b| b == "fresh"), "{:?}", got.heard);
        });
        // 멈추라는 말이 서면 stop
        stop.store(true, Ordering::SeqCst);
        assert!(w.settle(Duration::from_millis(30), Duration::from_millis(300), &stop).stop);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 한 번에 쓰고 닫는 편집기 — 깨운 묶음에 닫기까지 들어 있어 가라앉기가 quiet 를 기다리지 않고 곧 끝난다.
    /// 깨운 것을 안 넘기는 옛 길(settle)은 그대로 quiet 만큼 기다린다.
    #[test]
    fn a_write_that_closes_settles_without_waiting_for_quiet() {
        let d = temp("notify-early");
        std::fs::write(d.join("a.rs"), "1").unwrap();
        let stop = AtomicBool::new(false);
        let mut w = Wake::new(&d, &["a.rs".to_string()], &[]).unwrap();
        assert!(hushes(&mut w, &stop));
        std::fs::write(d.join("a.rs"), "22").unwrap();
        let Rang::Heard(h) = w.wait(Duration::from_secs(5), &stop) else { panic!("깨지 않았다") };
        assert!(h.ended(), "닫기까지 들었어야 한다: {h:?}");
        let t = Instant::now();
        let s = w.settle_after(Some(&h), Duration::from_millis(400), Duration::from_secs(2), &stop);
        assert!(s.early && !s.stop && t.elapsed() < Duration::from_millis(100), "early={} {:?}", s.early, t.elapsed());
        // 옛 길은 quiet 만큼 기다린다
        std::fs::write(d.join("a.rs"), "333").unwrap();
        let _ = w.wait(Duration::from_secs(5), &stop);
        let t = Instant::now();
        let s = w.settle(Duration::from_millis(60), Duration::from_secs(2), &stop);
        assert!(!s.early && t.elapsed() >= Duration::from_millis(55), "{:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 조금씩 나눠 쓰는 편집기(쓰기 사이가 COALESCE 안팎) — 닫기 전에는 가라앉지 않고, 닫기를 들으면 quiet 를 기다리지 않고 곧 끝난다
    #[test]
    fn a_writer_that_pauses_between_chunks_is_not_settled_before_it_closes() {
        use std::io::Write;
        for gap_ms in [3u64, 15, 40] {
            let d = temp(&format!("notify-chunks-{gap_ms}"));
            std::fs::write(d.join("a.rs"), "0").unwrap();
            let stop = AtomicBool::new(false);
            let mut w = Wake::new(&d, &["a.rs".to_string()], &[]).unwrap();
            assert!(hushes(&mut w, &stop));
            let closed: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
            std::thread::scope(|s| {
                s.spawn(|| {
                    let mut f = std::fs::OpenOptions::new().write(true).truncate(true).open(d.join("a.rs")).unwrap();
                    for _ in 0..5 {
                        f.write_all(b"chunk").unwrap();
                        f.flush().unwrap();
                        std::thread::sleep(Duration::from_millis(gap_ms));
                    }
                    *closed.lock().unwrap() = Some(Instant::now());
                    drop(f);
                });
                let Rang::Heard(h) = w.wait(Duration::from_secs(5), &stop) else { panic!("깨지 않았다") };
                let got = w.settle_after(Some(&h), Duration::from_millis(250), Duration::from_secs(3), &stop);
                let back = Instant::now();
                let closed_at = closed.lock().unwrap().expect("settle 이 닫기 전에 돌아왔다");
                assert!(back >= closed_at, "gap {gap_ms}ms: 쓰는 중에 가라앉았다");
                assert!(got.early && !got.stop, "gap {gap_ms}ms: 닫기를 듣고도 quiet 를 기다렸다");
                assert!(back - closed_at < Duration::from_millis(150), "gap {gap_ms}ms: {:?}", back - closed_at);
            });
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// 임시 파일에 쓰고 이름을 바꿔 들이는 편집기 — 지도에 든 파일(a.rs)은 이름이 바뀔 때에야 달라지므로(임시 이름의 사건만으로는 도장이 안 달라
    /// 가라앉기까지 가지 않는다) 그 사건을 들은 묶음에서 곧 끝난다
    #[test]
    fn a_write_to_a_temp_name_settles_after_the_rename() {
        use std::io::Write;
        let d = temp("notify-rename");
        std::fs::write(d.join("a.rs"), "1").unwrap();
        let stop = AtomicBool::new(false);
        let mut w = Wake::new(&d, &["a.rs".to_string()], &[]).unwrap();
        assert!(hushes(&mut w, &stop));
        let renamed: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut f = std::fs::File::create(d.join(".a.rs.tmp")).unwrap();
                f.write_all(b"new").unwrap();
                std::thread::sleep(Duration::from_millis(30));
                f.write_all(b" body").unwrap();
                drop(f);
                *renamed.lock().unwrap() = Some(Instant::now());
                std::fs::rename(d.join(".a.rs.tmp"), d.join("a.rs")).unwrap();
            });
            // a.rs 의 사건을 들을 때까지(임시 이름의 사건만 든 묶음은 훑을 일이 없다) — 쓰는 동안은 임시 이름이 쓰는 중으로 남는다
            let mut heard = Heard::default();
            let first = loop {
                let Rang::Heard(h) = w.wait(Duration::from_secs(5), &stop) else { panic!("깨지 않았다") };
                heard.merge(h);
                if heard.last.contains_key("a.rs") {
                    break heard.clone();
                }
            };
            let got = w.settle_after(Some(&first), Duration::from_millis(250), Duration::from_secs(3), &stop);
            let back = Instant::now();
            assert!(got.early && !got.stop, "이름을 바꾼 것을 들었는데 quiet 를 기다렸다");
            assert!(back >= renamed.lock().unwrap().expect("이름을 바꾸기 전에 돌아왔다"));
        });
        assert_eq!(std::fs::read_to_string(d.join("a.rs")).unwrap(), "new body");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 한 파일을 닫았어도 다른 파일이 아직 쓰는 중이면 그 파일이 닫힐 때까지 기다린다(여러 파일을 잇달아 쓰는 도구)
    #[test]
    fn one_file_still_open_holds_the_settle_back() {
        use std::io::Write;
        let d = temp("notify-two");
        std::fs::write(d.join("a.rs"), "1").unwrap();
        std::fs::write(d.join("b.rs"), "1").unwrap();
        let stop = AtomicBool::new(false);
        let mut w = Wake::new(&d, &["a.rs".to_string(), "b.rs".to_string()], &[]).unwrap();
        assert!(hushes(&mut w, &stop));
        let closed: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut b = std::fs::OpenOptions::new().write(true).truncate(true).open(d.join("b.rs")).unwrap();
                b.write_all(b"half").unwrap();
                std::fs::write(d.join("a.rs"), "done").unwrap(); // a 는 마쳤다
                std::thread::sleep(Duration::from_millis(80)); // b 는 여전히 열려 있다
                b.write_all(b" and the rest").unwrap();
                *closed.lock().unwrap() = Some(Instant::now());
                drop(b);
            });
            let Rang::Heard(h) = w.wait(Duration::from_secs(5), &stop) else { panic!("깨지 않았다") };
            let got = w.settle_after(Some(&h), Duration::from_millis(400), Duration::from_secs(3), &stop);
            let back = Instant::now();
            let at = closed.lock().unwrap().expect("b 가 열려 있는데 돌아왔다");
            assert!(back >= at && got.early, "early={}", got.early);
        });
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 폴더가 생기거나(목록을 다시 뽑는 일) 사건을 흘렸으면 모르므로 닫기를 들어도 일찍 끝내지 않고 quiet 를 기다린다
    #[test]
    fn a_new_folder_does_not_end_the_wait_early() {
        let d = temp("notify-folder");
        std::fs::write(d.join("a.rs"), "1").unwrap();
        let stop = AtomicBool::new(false);
        let mut w = Wake::new(&d, &["a.rs".to_string()], &[]).unwrap();
        assert!(hushes(&mut w, &stop));
        std::fs::create_dir_all(d.join("fresh")).unwrap();
        std::fs::write(d.join("a.rs"), "2").unwrap();
        let Rang::Heard(h) = w.wait(Duration::from_secs(5), &stop) else { panic!("깨지 않았다") };
        assert!(!h.ended(), "폴더가 생겼는데 끝난 것으로 봤다: {h:?}");
        let t = Instant::now();
        let got = w.settle_after(Some(&h), Duration::from_millis(80), Duration::from_secs(2), &stop);
        assert!(!got.early && t.elapsed() >= Duration::from_millis(75), "{:?}", t.elapsed());
        // 사건을 흘린 묶음도 같다
        let lost = Heard { lost: true, last: HashMap::from([("a.rs".to_string(), true)]), ..Default::default() };
        assert!(!lost.ended());
        // 속성만 바뀐 파일(touch)은 마친 것이고, 쓰는 중이던 파일의 속성 사건은 마친 것으로 바꾸지 않는다
        let mut cur = Heard { last: HashMap::from([("b.rs".to_string(), false)]), ..Default::default() };
        cur.merge(Heard { last: HashMap::from([("a.rs".to_string(), true)]), ..Default::default() });
        assert!(!cur.ended());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn settle_waits_for_a_quiet_gap_but_not_past_the_cap() {
        let d = temp("notify-settle");
        std::fs::write(d.join("a.rs"), "1").unwrap();
        let stop = AtomicBool::new(false);
        let mut w = Wake::new(&d, &["a.rs".to_string()], &[]).unwrap();
        assert!(hushes(&mut w, &stop));
        let t = Instant::now();
        assert!(!w.settle(Duration::from_millis(30), Duration::from_millis(500), &stop).stop);
        assert!(t.elapsed() < Duration::from_millis(200), "{:?}", t.elapsed());
        let t = Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                for i in 0..40 {
                    std::fs::write(d.join("a.rs"), format!("{i}")).unwrap();
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
            assert!(!w.settle(Duration::from_millis(30), Duration::from_millis(200), &stop).stop);
        });
        // 쓰는 중에는 가라앉지 않아 상한까지 간다
        assert!(t.elapsed() >= Duration::from_millis(190), "{:?}", t.elapsed());
        let _ = std::fs::remove_dir_all(&d);
    }
}
