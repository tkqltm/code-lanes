//! 글자 찾기 — 목록에 든 파일의 줄을 훑는다. 지도가 없어도 답한다(첫 짓기 동안 AI 가 쓰는 길).
//! 파일 목록은 build::searchable 하나(지도가 있든 없든 같다). 담은 함수 · 지도 자리는 answer.rs 가 색인에서 단다.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime};

/// 걸린 줄 하나. text 는 200자까지
#[derive(Debug)]
pub struct Hit {
    pub file: String,
    pub line: i32,
    pub text: String,
}

#[derive(Debug)]
pub struct Found {
    /// offset 부터 limit 개
    pub hits: Vec<Hit>,
    /// 걸린 줄 전부
    pub total: usize,
    /// glob 을 지난 파일 수
    pub scanned: usize,
    pub timed_out: bool,
}

/// 한 파일에서 읽는 윗선 — 목록(searchable)이 이미 거르지만, 그 사이에 커진 것에 대비한다
const MAX_FILE: u64 = 2 << 20;
/// 글인지 보려고 먼저 읽는 앞머리 — 여기에 NUL 이 있으면 글이 아니라 보고 나머지는 읽지 않는다
const HEAD: usize = 8192;
const TEXT: usize = 200;
/// 시간을 다시 보는 줄 수
const CHECK_EVERY: usize = 512;
/// 훑는 줄기 수의 윗선과, 줄기 하나가 맡을 만한 파일 수(이보다 적으면 줄기를 늘리지 않는다)
const MAX_WORKERS: usize = 8;
const FILES_PER_WORKER: usize = 24;
/// 정규식을 푼 크기 윗선
const REGEX_LIMIT: usize = 1 << 20;

/// 줄에서 걸린 첫 자리(바이트)
enum Want {
    Text(String),
    Re(regex::Regex),
}

impl Want {
    fn at(&self, line: &str) -> Option<usize> {
        match self {
            Want::Text(t) => line.find(t),
            Want::Re(r) => r.find(line).map(|m| m.start()),
        }
    }
}

/// 파일 통째로 한 번에 찾는 길 — 줄마다 찾는 것보다 훨씬 빠르다(앞머리 글자를 한꺼번에 찾는다).
/// exact: 걸린 자리가 곧 걸린 줄이다(글자 찾기). 아니면 걸릴 만한 줄만 추리는 체이고, 추린 줄을 Want 로 다시 본다.
struct Whole {
    find: regex::bytes::Regex,
    exact: bool,
}

impl Whole {
    fn new(pattern: &str, literal: bool) -> Option<Whole> {
        if literal {
            // 줄 끝 \r 을 떼는 규칙이 걸린 글자 찾기는 줄마다 본다
            return (!pattern.contains('\r')).then(|| Whole::build(&regex::escape(pattern), true)).flatten();
        }
        // 줄 단위 뜻과 통째 뜻이 같고 맨 앞이 가려 주는 정규식만 — (?m) 로 ^ $ 를 줄 머리 · 끝에 맞춘다
        (whole_text_safe(pattern) && !starts_anywhere(pattern)).then(|| Whole::build(&format!("(?m:{pattern})"), false)).flatten()
    }

    fn build(source: &str, exact: bool) -> Option<Whole> {
        regex::bytes::RegexBuilder::new(source).size_limit(REGEX_LIMIT).build().ok().map(|find| Whole { find, exact })
    }
}

/// 통째 찾기의 뜻이 줄 단위 뜻과 어긋날 수 있는 쓰임을 거른다 — `\A` · `\z`(글 처음 · 끝), `(?m)` 같은 깃발 바꿈.
/// 걸러도 틀리지 않는다(줄마다 보는 길로 간다). 알아보기 어려운 것은 모두 거른다.
fn whole_text_safe(pattern: &str) -> bool {
    if pattern.contains("\\A") || pattern.contains("\\z") {
        return false;
    }
    let mut rest = pattern;
    while let Some(at) = rest.find("(?") {
        rest = &rest[at + 2..];
        if !(rest.starts_with(':') || rest.starts_with("P<") || rest.starts_with('<') || rest.starts_with("i)") || rest.starts_with("i:")) {
            return false;
        }
    }
    true
}

/// 정규식의 맨 앞이 거의 아무 자리에서나 맞는가(`\w+` · `.` · `[^x]` …) — 그러면 파일 통째로 찾을 때 글자 틀 건너뛰기가 안 돼
/// 줄마다 찾는 것보다 느려진다(`\w+Handler\b` 를 재 보니 그랬다). `^` 로 시작하면 줄 머리에서만 맞으니 가려 준다.
fn starts_anywhere(pattern: &str) -> bool {
    let mut head = pattern;
    while let Some(rest) = ["(?i)", "(?i:", "(?:", "(", "\\b"].iter().find_map(|open| head.strip_prefix(open)) {
        head = rest;
    }
    ["\\w", "\\W", "\\s", "\\S", "\\d", "\\D", "\\p", "\\P", ".", "["].iter().any(|any| head.starts_with(any))
}

/// 정규식에서 맞는 줄마다 반드시 들어 있는 글자(가장 긴 것) — 맨 바깥에 줄지어 놓인 글자 마디만 본다.
/// 반복(`*` `?` `{..}` 가 붙은 글자는 뺀다) · 묶음 · 부류(`[ab]`)는 그 자리에서 글자 마디를 끊고, 갈래(`a|b`) · 글자 뜻을 바꾸는 깃발은 못 쓴다.
/// 돌려주는 bool 은 대소문자를 가리지 않는 깃발(`(?i)`)이 있었는가 — 있으면 그 글자도 대소문자를 가리지 않고 찾아야 한다(같은 접기 규칙으로).
/// 알아보기 어려운 것은 모두 None 이다 — 맞는 줄은 모두 이 글자를 품어야 하므로 틀리게 고르느니 안 고른다.
fn required_literal(pattern: &str) -> Option<(String, bool)> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut fold = false;
    let (mut run, mut best) = (String::new(), String::new());
    let mut flush = |run: &mut String| {
        if run.len() > best.len() {
            best = std::mem::take(run);
        }
        run.clear();
    };
    let mut at = 0;
    while at < chars.len() {
        let c = chars[at];
        at += 1;
        match c {
            '\\' => {
                let next = *chars.get(at)?;
                at += 1;
                match next {
                    // 글자 그대로를 뜻하는 쓰임(정규식의 뜻 있는 글자를 벗긴 것)
                    '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$' | '#' | '&' | '-' | '~' => run.push(next),
                    // 글자가 아니라 부류 · 자리를 뜻하는 쓰임
                    'w' | 'W' | 's' | 'S' | 'd' | 'D' | 'b' | 'B' | 'n' | 't' | 'r' => flush(&mut run),
                    _ => return None,
                }
            }
            '.' | '^' | '$' | '\n' | '\r' => flush(&mut run),
            '*' | '?' | '+' => {
                run.pop(); // 앞 글자에 붙는 반복 — `+` 는 한 번은 나오지만 줄여 잡는다
                flush(&mut run);
            }
            '{' => {
                run.pop();
                flush(&mut run);
                while *chars.get(at)? != '}' {
                    at += 1;
                }
                at += 1;
            }
            '|' | ')' => return None,
            '[' => {
                flush(&mut run);
                at = skip_class(&chars, at)?;
            }
            '(' => {
                flush(&mut run);
                if chars.get(at) == Some(&'?') {
                    // 깃발만 있는 묶음 `(?i)` — 뒤 글자의 뜻을 바꿀 수 있으니 글자 뜻을 안 바꾸는 깃발만 지나간다
                    let flags: String = chars[at + 1..].iter().take_while(|c| c.is_ascii_alphabetic() || **c == '-').collect();
                    if chars.get(at + 1 + flags.chars().count()) == Some(&')') {
                        if flags.chars().any(|f| !"msUui".contains(f)) {
                            return None;
                        }
                        fold |= flags.contains('i'); // 깃발 앞의 글자까지 접어 찾는다 — 더 넓게 걸리니 줄을 빠뜨리지는 않는다
                        at += flags.chars().count() + 2;
                        continue;
                    }
                }
                let mut depth = 1;
                while depth > 0 {
                    match *chars.get(at)? {
                        '\\' => at += 1,
                        '[' => at = skip_class(&chars, at + 1)? - 1,
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    at += 1;
                }
            }
            _ => run.push(c),
        }
    }
    flush(&mut run);
    // 줄바꿈이 든 글자는 줄 끝에서 떼는 `\r` 때문에 줄 밖으로 걸칠 수 있어 쓰지 않는다
    (!best.is_empty() && !best.contains(['\n', '\r'])).then_some((best, fold))
}

/// `[` 바로 뒤(at)에서 부류 끝 `]` 다음 자리를 돌려준다. 안에 든 `[..]`(겹 부류 · `[:alpha:]`)와 `\` 로 벗긴 글자를 건너뛴다
fn skip_class(chars: &[char], mut at: usize) -> Option<usize> {
    if chars.get(at) == Some(&'^') {
        at += 1;
    }
    if chars.get(at) == Some(&']') {
        at += 1; // 맨 앞 `]` 는 글자
    }
    let mut depth = 1;
    while depth > 0 {
        match *chars.get(at)? {
            '\\' => at += 1,
            // 겹 부류도 바깥과 같은 규칙이다: `^` 뒤나 맨 앞의 `]` 는 글자(`[a[^]]]`, `[]b]`)
            '[' => {
                at = skip_class(chars, at + 1)?;
                continue;
            }
            ']' => depth -= 1,
            _ => {}
        }
        at += 1;
    }
    Some(at)
}

/// 물음 하나를 훑는 방법 — 짓는 값이 크다(정규식은 `\w` · `\s` 같은 유니코드 부류 하나에 1ms 안팎, 두 번 지으면 두 배).
/// 같은 물음을 되풀이하는 일(`next:` 로 쪽을 넘김 · 다듬어 다시 묻기)이 많아 최근 것은 `Cache` 가 쥔다.
struct Plan {
    want: Want,
    /// 파일 통째로 찾는 길(글자 찾기, 또는 걸릴 만한 줄을 추리는 체)
    whole: Option<Whole>,
    /// 맞는 줄에 반드시 든 글자를 먼저 찾고, 그 글자가 든 줄만 정규식으로 보는 길(정규식만). 줄 단위 뜻 그대로다
    need: Option<regex::bytes::Regex>,
}

impl Plan {
    /// Err 는 AI 에게 그대로 나가는 영어 글
    fn new(pattern: &str, literal: bool) -> Result<Plan, String> {
        if literal {
            return Ok(Plan { want: Want::Text(pattern.to_string()), whole: Whole::new(pattern, true), need: None });
        }
        // regex 의 오류 글은 여러 줄 — 마지막 줄(까닭)만
        let re = regex::RegexBuilder::new(pattern).size_limit(REGEX_LIMIT).build().map_err(|e| {
            let text = e.to_string();
            let why = text.lines().last().unwrap_or("").trim_start_matches("error: ");
            format!("pattern must be a valid regular expression ({}); got {pattern:?}", ascii(why))
        })?;
        // 통째 체를 못 쓰는 정규식(맨 앞이 어디서나 맞음 · 깃발 바꿈)은 줄마다 보는 길뿐이라 필요한 글자를 먼저 찾는 쪽이 낫다.
        // 체를 쓸 수 있어도 글자가 셋 이상이면 그쪽이 체를 짓는 값(두 번째 짓기)을 아낀다
        let sieve = whole_text_safe(pattern) && !starts_anywhere(pattern);
        let need = required_literal(pattern)
            .filter(|(lit, _)| !sieve || lit.len() >= 3)
            .and_then(|(lit, fold)| regex::bytes::RegexBuilder::new(&regex::escape(&lit)).case_insensitive(fold).build().ok());
        let whole = if need.is_some() { None } else { Whole::new(pattern, false) };
        Ok(Plan { want: Want::Re(re), whole, need })
    }
}

/// 훑은 파일의 내용을 상한 안에서 쥐는 기억 — 같은 저장소를 되풀이해 찾을 때 파일마다 열고 읽고 닫는 값(한 파일 약 10µs)이 훑기의 대부분이다.
/// 쥐는 것은 글 파일의 내용(과 "글이 아님" 판정)뿐이고, 쓸 때마다 파일의 도장(번호 · 크기 · 고친 때 · 바뀐 때)을 보고 같을 때만 쓴다 — 사건에 기대지 않는다.
/// 막 고친 파일(도장이 100ms 안쪽)은 쥐지 않는다: 시계 낱눈금 안에 한 번 더 고쳐지면 도장이 같아 보일 수 있어서다.
/// 링크를 거치거나 하드링크로 이어진 파일은 쥐지 않는다. 상한(`cap` 바이트)을 넘는 만큼은 그냥 읽는다. `clear` 로 비우면 메모리를 돌려준다.
pub struct Cache {
    dir: std::fs::File,
    held: RwLock<Kept>,
    cap: usize,
    /// 링크를 거치는 이름 — 쥐지 않는다(searchlist 가 갱신)
    linked: RwLock<HashSet<String>>,
    /// 마지막으로 쓴 때(기억을 시작한 뒤 ms)
    last: AtomicU64,
    born: Instant,
    /// 최근에 쓴 물음의 훑는 방법(앞이 가장 최근)
    plans: Mutex<Vec<(String, Arc<Plan>)>>,
}

/// 쥔 파일들과 그 글의 바이트 수 — 같은 자물쇠 안에서만 함께 고친다. 따로 세면 비우기와 쥐기가 겹칠 때 수가 0 아래로 감겨(아주 큰 수)
/// 그 뒤로 아무것도 못 쥐고, 상한을 보는 일과 더하는 일 사이에 다른 줄기가 끼어 상한도 넘는다.
#[derive(Default)]
struct Kept {
    files: HashMap<String, Held>,
    bytes: usize,
}

impl Kept {
    fn size(held: Option<&Held>) -> usize {
        held.and_then(|h| h.data.as_ref()).map_or(0, |d| d.len())
    }

    fn remove(&mut self, file: &str) {
        let gone = self.files.remove(file);
        self.bytes -= Kept::size(gone.as_ref());
    }

    /// 이 이름에 len 바이트를 넣은(같은 이름은 갈아 끼운) 뒤의 바이트 수
    fn after(&self, file: &str, len: usize) -> usize {
        self.bytes - Kept::size(self.files.get(file)) + len
    }

    /// 상한 안이면 넣는다(같은 이름은 갈아 끼운다)
    fn insert(&mut self, file: &str, new: Held, cap: usize) {
        let bytes = self.after(file, Kept::size(Some(&new)));
        if bytes <= cap {
            self.files.insert(file.to_string(), new);
            self.bytes = bytes;
        }
    }
}

/// 쥐어 두는 물음 수
const PLANS: usize = 16;

/// (i-node 번호, 크기, 고친 때, 바뀐 때)
type Stamp = (u64, u64, (i64, i64), (i64, i64));

struct Held {
    stamp: Stamp,
    /// 글 파일의 내용 · None 이면 글이 아님(앞머리에 NUL)
    data: Option<Body>,
}

/// 쥔 글 하나 — 언제나 올바른 UTF-8 이다. 올바르지 않은 바이트가 든 파일은 `String::from_utf8_lossy` 로 바꾼 글을 쥔다:
/// 큰 그림 · 문서 파일 같은 것(앞머리에 NUL 이 없어 글로 친다)을 물음마다 바꾸면 한 파일에 수~수십 ms 가 든다.
/// 옛 길도 바꾼 글의 줄을 훑었으므로 바꾼 글을 쥐고 쓰면 답이 같다.
type Body = Arc<str>;

/// 막 고친 파일을 쥐지 않는 사이
const FRESH: Duration = Duration::from_millis(100);

impl Cache {
    /// base: 정리한 뿌리 경로. 폴더를 못 열면 None
    pub fn new(base: &Path, cap: usize) -> Option<Cache> {
        let dir = std::fs::File::open(base).ok()?;
        Some(Cache { dir, held: RwLock::default(), cap, linked: RwLock::default(), last: AtomicU64::new(0), born: Instant::now(), plans: Mutex::default() })
    }

    fn stamp_of(m: &std::fs::Metadata) -> Stamp {
        (m.ino(), m.size(), (m.mtime(), m.mtime_nsec()), (m.ctime(), m.ctime_nsec()))
    }

    /// 뿌리 폴더 기준 상대 경로의 도장 — 링크가 아닌 보통 파일이고 하드링크가 없을 때만
    fn stat(&self, file: &str) -> Option<Stamp> {
        let name = std::ffi::CString::new(file).ok()?;
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: name 은 끝이 0 인 경로, st 는 쓸 자리, fd 는 이 값이 쥔 폴더
        let rc = unsafe { libc::fstatat(self.dir.as_raw_fd(), name.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) };
        if rc != 0 || st.st_mode & libc::S_IFMT != libc::S_IFREG || st.st_nlink != 1 {
            return None;
        }
        Some((st.st_ino, st.st_size as u64, (st.st_mtime, st.st_mtime_nsec), (st.st_ctime, st.st_ctime_nsec)))
    }

    /// 쥐고 있고 도장이 같으면 그 내용(바깥 Some) — 안쪽 None 은 "글이 아님"
    fn probe(&self, file: &str) -> Option<Option<Body>> {
        if self.held.read().ok()?.files.is_empty() || self.linked.read().ok()?.contains(file) {
            return None;
        }
        let now = self.stat(file)?;
        let held = self.held.read().ok()?;
        let one = held.files.get(file)?;
        (one.stamp == now).then(|| one.data.clone())
    }

    /// 읽은 파일을 쥔다(쥘 만하면). text 가 None 이면 글이 아니라는 판정만
    fn keep(&self, file: &str, stamp: Stamp, text: Option<&str>, fresh_before: SystemTime) {
        let old = |(s, ns): (i64, i64)| SystemTime::UNIX_EPOCH.checked_add(Duration::new(s.max(0) as u64, ns.clamp(0, 999_999_999) as u32)).is_some_and(|t| t < fresh_before);
        if !old(stamp.2) || !old(stamp.3) || self.linked.read().is_ok_and(|l| l.contains(file)) {
            return;
        }
        // 넘칠 글은 옮겨 담지도 않는다 — 진짜 판정은 쓰기 자물쇠를 쥔 insert 가 한 번 더 한다
        if !self.held.read().is_ok_and(|h| h.after(file, text.map_or(0, str::len)) <= self.cap) {
            return;
        }
        let new = Held { stamp, data: text.map(Arc::from) };
        if let Ok(mut held) = self.held.write() {
            held.insert(file, new, self.cap);
        }
    }

    /// 이 이름은 링크를 거친다/안 거친다 — 거치면 쥔 것을 버린다
    pub fn mark_linked(&self, file: &str, linked: bool) {
        if let Ok(mut set) = self.linked.write() {
            if linked {
                set.insert(file.to_string());
            } else {
                set.remove(file);
            }
        }
        if linked {
            if let Ok(mut held) = self.held.write() {
                held.remove(file);
            }
        }
    }

    /// 쥔 것을 모두 버린다 — 힙도 돌려준다
    pub fn clear(&self) {
        let had_plans = !std::mem::take(&mut *lock(&self.plans)).is_empty();
        if let Ok(mut held) = self.held.write() {
            if held.files.is_empty() && !had_plans {
                return;
            }
            *held = Kept::default();
        }
        crate::build::trim_heap();
    }

    pub fn bytes(&self) -> usize {
        self.held.read().map_or(0, |h| h.bytes)
    }

    /// 쥔 글의 길이를 실제로 더한 것 — 시험이 센 수(bytes)와 견준다
    #[cfg(test)]
    fn held_bytes(&self) -> usize {
        self.held.read().unwrap().files.values().map(|h| h.data.as_ref().map_or(0, |d| d.len())).sum()
    }

    /// 짜 둔 훑는 방법을 쥐고 있나(놀면 내용과 함께 버린다)
    pub fn has_plans(&self) -> bool {
        !lock(&self.plans).is_empty()
    }

    /// 이 물음을 훑는 방법 — 쥐고 있으면 그것, 아니면 지어 쥔다
    fn plan(&self, pattern: &str, literal: bool) -> Result<Arc<Plan>, String> {
        let key = format!("{}{pattern}", if literal { 'L' } else { 'R' });
        let mut plans = lock(&self.plans);
        if let Some(at) = plans.iter().position(|(k, _)| *k == key) {
            let hit = plans.remove(at);
            let plan = hit.1.clone();
            plans.insert(0, hit);
            return Ok(plan);
        }
        drop(plans); // 짓는 동안 다른 물음을 막지 않는다
        let plan = Arc::new(Plan::new(pattern, literal)?);
        let mut plans = lock(&self.plans);
        plans.insert(0, (key, plan.clone()));
        plans.truncate(PLANS);
        Ok(plan)
    }

    fn touch(&self) {
        self.last.store(self.born.elapsed().as_millis() as u64, Ordering::Relaxed);
    }

    /// 마지막으로 쓴 지 얼마나 됐나
    pub fn idle(&self) -> Duration {
        self.born.elapsed().saturating_sub(Duration::from_millis(self.last.load(Ordering::Relaxed)))
    }
}

/// 기억 상한(바이트) — `CODE_LANES_SEARCH_CACHE_MB`(기본 32, 0 이면 쥐지 않는다)
pub fn cache_cap() -> usize {
    std::env::var("CODE_LANES_SEARCH_CACHE_MB").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(32) << 20
}

/// files(뿌리 기준)에서 pattern 이 든 줄을 찾는다. literal 이 아니면 정규식. glob 에 '/' 가 없으면 파일 이름에만 맞춘다.
/// Err 는 AI 에게 그대로 나가는 영어 글.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn search(root: &Path, files: &[String], pattern: &str, literal: bool, glob: Option<&str>, offset: usize, limit: usize, budget: Duration) -> Result<Found, String> {
    search_with(root, &Arc::new(files.to_vec()), pattern, literal, glob, offset, limit, budget, None)
}

/// `search` 에 파일 내용 기억(cache)을 더한 꼴 — 답은 같다
#[allow(clippy::too_many_arguments)]
pub fn search_with(root: &Path, files: &Arc<Vec<String>>, pattern: &str, literal: bool, glob: Option<&str>, offset: usize, limit: usize, budget: Duration, cache: Option<&Arc<Cache>>) -> Result<Found, String> {
    let start = Instant::now();
    let fresh_before = SystemTime::now() - FRESH;
    if let Some(cache) = cache {
        cache.touch();
    }
    if pattern.is_empty() || pattern.contains('\n') {
        return Err(format!("pattern must be one non-empty line; got {pattern:?}"));
    }
    let plan = match cache {
        Some(cache) => cache.plan(pattern, literal)?,
        None => Arc::new(Plan::new(pattern, literal)?),
    };
    let glob = match glob {
        Some(g) => {
            let g = g.strip_prefix("./").unwrap_or(g);
            let p = glob::Pattern::new(g).map_err(|e| format!("path_glob must be a valid glob ({}); got {g:?}", e.msg))?;
            Some((p, g.contains('/')))
        }
        None => None,
    };
    let opts = glob::MatchOptions { require_literal_separator: true, ..Default::default() };
    let wanted = |file: &str| match &glob {
        None => true,
        Some((p, true)) => p.matches_with(file, opts),
        Some((p, false)) => p.matches_with(file.rsplit('/').next().unwrap_or(file), opts),
    };
    // glob 이 없으면 목록 전부(번호를 따로 쥐지 않는다), 있으면 맞는 것의 번호
    let picked: Option<Vec<usize>> = glob.as_ref().map(|_| (0..files.len()).filter(|at| wanted(&files[*at])).collect());
    let count = picked.as_ref().map_or(files.len(), Vec::len);
    let run = Arc::new(Run {
        root: root.to_path_buf(),
        files: files.clone(),
        picked,
        plan,
        // 한 파일에서 쪽에 들 수 있는 줄은 앞의 offset + limit 개뿐이다 — 나머지는 세기만 한다
        keep: offset.saturating_add(limit),
        cache: cache.cloned(),
        fresh_before,
        start,
        budget,
        expired: AtomicBool::new(false),
        next: AtomicUsize::new(0),
        count,
        state: Mutex::new(Joined::default()),
        done: Condvar::new(),
    });
    // 파일을 차례로 집어 가는 줄기 몇 개 — 이 줄기와 쥐어 둔 줄기들. 결과는 파일 차례대로 다시 모은다
    let workers = cores().min(MAX_WORKERS).min(count / FILES_PER_WORKER).max(1);
    for _ in 1..workers {
        let run = run.clone();
        pool().submit(Box::new(move || run.help()));
    }
    let mut done = run.work();
    {
        let mut joined = lock(&run.state);
        joined.closed = true; // 아직 안 시작한 줄기는 일을 안 맡는다
        while joined.running > 0 {
            joined = run.done.wait(joined).unwrap_or_else(|e| e.into_inner());
        }
        done.append(&mut joined.parts);
    }
    let mut parts: Vec<Option<Part>> = (0..count).map(|_| None).collect();
    for (at, part) in done {
        parts[at] = Some(part);
    }
    let mut found = Found { hits: Vec::new(), total: 0, scanned: 0, timed_out: false };
    for (at, part) in parts.into_iter().enumerate() {
        // 시간이 다 돼 못 읽은 파일에서 멈춘다 — 그 앞 파일들의 결과만 싣는다
        let Some(part) = part else {
            found.timed_out = true;
            break;
        };
        found.scanned += usize::from(part.scanned);
        let file = &files[run.picked.as_ref().map_or(at, |picked| picked[at])];
        for (nth, (line, text)) in part.hits.into_iter().enumerate() {
            if found.total + nth >= offset && found.hits.len() < limit {
                found.hits.push(Hit { file: file.clone(), line, text });
            }
        }
        found.total += part.total;
    }
    Ok(found)
}

/// 쓸 수 있는 코어 수 — `available_parallelism` 은 부를 때마다 cgroup 파일을 열어 읽으므로(물음 하나에 시스템 호출 십여 개) 한 번만 부른다
fn cores() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 물음 하나의 훑기 — 줄기들이 함께 쥐는 것. 줄기마다 파일을 차례로 집어 간다
struct Run {
    root: PathBuf,
    files: Arc<Vec<String>>,
    /// 훑을 파일의 번호(files 안) — None 이면 목록 전부
    picked: Option<Vec<usize>>,
    plan: Arc<Plan>,
    keep: usize,
    cache: Option<Arc<Cache>>,
    fresh_before: SystemTime,
    start: Instant,
    budget: Duration,
    expired: AtomicBool,
    next: AtomicUsize,
    count: usize,
    state: Mutex<Joined>,
    done: Condvar,
}

/// 도우미 줄기가 맡은 일의 결과 · 지금 일하는 줄기 수
#[derive(Default)]
struct Joined {
    parts: Vec<(usize, Part)>,
    running: usize,
    /// 이 물음이 도우미 줄기를 더 받지 않는다
    closed: bool,
}

impl Run {
    fn over(&self) -> bool {
        if self.expired.load(Ordering::Relaxed) {
            return true;
        }
        let late = self.start.elapsed() >= self.budget;
        if late {
            self.expired.store(true, Ordering::Relaxed);
        }
        late
    }

    /// 파일을 집어 가며 훑는다 — 줄기마다 읽기 덩이를 되쓴다
    fn work(&self) -> Vec<(usize, Part)> {
        let (mut raw, mut done) = (Vec::new(), Vec::new());
        let over = || self.over();
        loop {
            let at = self.next.fetch_add(1, Ordering::Relaxed);
            if at >= self.count || over() {
                break;
            }
            let file = &self.files[self.picked.as_ref().map_or(at, |picked| picked[at])];
            match scan_file(&self.root, file, &self.plan, self.keep, &mut raw, &over, self.cache.as_deref().map(|c| (c, self.fresh_before))) {
                Some(part) => done.push((at, part)),
                None => break,
            }
        }
        done
    }

    /// 쥐어 둔 줄기가 부르는 길 — 이미 닫힌 물음이면 아무것도 안 한다. 중간에 panic 해도 이 물음만 그 줄기의 몫을 잃는다
    fn help(&self) {
        {
            let mut joined = lock(&self.state);
            if joined.closed {
                return;
            }
            joined.running += 1;
        }
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.work()));
        let mut joined = lock(&self.state);
        if let Ok(mut parts) = got {
            joined.parts.append(&mut parts);
        }
        joined.running -= 1;
        self.done.notify_all();
    }
}

/// 훑는 줄기를 물음마다 새로 띄우지 않고 쥐어 두는 곳 — 줄기 8개를 띄우고 합치는 값(0.5ms 안팎)이 작은 저장소 물음의 절반이다.
/// 줄기는 일이 들어올 때 늘고(`MAX_WORKERS - 1` 까지, 물음을 받은 줄기가 하나 몫을 한다), 놀면 스스로 끝난다.
struct Pool {
    queue: Mutex<PoolQueue>,
    wake: Condvar,
}

#[derive(Default)]
struct PoolQueue {
    jobs: std::collections::VecDeque<Box<dyn FnOnce() + Send>>,
    /// 살아 있는 줄기 · 그 가운데 일을 기다리는 줄기
    alive: usize,
    idle: usize,
}

/// 일이 없는 줄기가 끝나기까지 기다리는 사이
const POOL_IDLE: Duration = Duration::from_secs(20);

fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| Pool { queue: Mutex::default(), wake: Condvar::new() })
}

impl Pool {
    fn submit(&'static self, job: Box<dyn FnOnce() + Send>) {
        let mut queue = lock(&self.queue);
        queue.jobs.push_back(job);
        if queue.idle >= queue.jobs.len() {
            self.wake.notify_one();
        } else if queue.alive < MAX_WORKERS - 1 {
            queue.alive += 1;
            let spawned = std::thread::Builder::new().name("search-pool".into()).spawn(move || self.serve());
            if spawned.is_err() {
                queue.alive -= 1; // 줄기를 못 만들면 이 물음을 받은 줄기가 혼자 한다
            }
        }
    }

    fn serve(&'static self) {
        let mut queue = lock(&self.queue);
        loop {
            if let Some(job) = queue.jobs.pop_front() {
                drop(queue);
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                queue = lock(&self.queue);
                continue;
            }
            queue.idle += 1;
            let (back, timeout) = self.wake.wait_timeout(queue, POOL_IDLE).unwrap_or_else(|e| e.into_inner());
            queue = back;
            queue.idle -= 1;
            if timeout.timed_out() && queue.jobs.is_empty() {
                queue.alive -= 1;
                return;
            }
        }
    }
}

/// 한 파일의 결과 — 읽어 훑었는가 · 걸린 줄 수 · 앞쪽 걸린 줄(줄 번호, 낼 글)
#[derive(Default)]
struct Part {
    scanned: bool,
    total: usize,
    hits: Vec<(i32, String)>,
}

/// 한 파일을 훑는다. keep 줄까지 걸린 줄을 적고 나머지는 센다. 시간이 다 돼 멈추면 None
#[allow(clippy::too_many_arguments)]
fn scan_file(root: &Path, file: &str, plan: &Plan, keep: usize, buf: &mut Vec<u8>, over: &dyn Fn() -> bool, cache: Option<(&Cache, SystemTime)>) -> Option<Part> {
    let mut part = Part::default();
    let held: Body;
    let converted: String;
    // 훑을 글 — 올바르지 않은 바이트가 든 파일은 바꾼 글
    let text: &str = match cache.and_then(|(c, _)| c.probe(file)) {
        Some(Some(body)) => {
            held = body;
            &held
        }
        Some(None) => return Some(part), // 앞서 글이 아니라고 안 파일 — 도장이 같다
        None => match read_stamped(&root.join(file), buf) {
            Loaded::Text(raw, stamp) => {
                let text = match std::str::from_utf8(raw) {
                    Ok(text) => text,
                    Err(_) => {
                        converted = String::from_utf8_lossy(raw).into_owned();
                        converted.as_str()
                    }
                };
                if let (Some((c, before)), Some(stamp)) = (cache, stamp) {
                    c.keep(file, stamp, Some(text), before);
                }
                text
            }
            Loaded::Binary(stamp) => {
                if let (Some((c, before)), Some(stamp)) = (cache, stamp) {
                    c.keep(file, stamp, None, before);
                }
                return Some(part);
            }
            Loaded::No => return Some(part), // 못 읽거나 글이 아니다
        },
    };
    part.scanned = true;
    let want = &plan.want;
    if let (Some(need), Want::Re(exact)) = (&plan.need, want) {
        return (!scan_needed(text, need, exact, keep, &mut part, over)).then_some(part);
    }
    // 줄을 가르지 않고 통째로 찾는다 — 걸린 줄만 줄로 본다.
    // 정규식은 \r 이 없는 글만(^ $ . 의 뜻이 줄 끝 \r 을 뗀 줄과 달라진다)
    if let Some(whole) = &plan.whole {
        if whole.exact {
            return (!scan_text(text, &whole.find, keep, &mut part, over)).then_some(part);
        }
        if let Want::Re(exact) = want {
            if !text.as_bytes().contains(&b'\r') {
                return (!scan_regex(text, &whole.find, exact, keep, &mut part, over)).then_some(part);
            }
        }
    }
    for (at, line) in text.lines().enumerate() {
        if at % CHECK_EVERY == CHECK_EVERY - 1 && over() {
            return None;
        }
        let Some(hit) = want.at(line) else { continue };
        if part.hits.len() < keep {
            part.hits.push((at as i32 + 1, shown(line, hit)));
        }
        part.total += 1;
    }
    Some(part)
}

/// 줄 번호를 앞에서부터 이어 센다 — 줄 머리가 늘 앞으로만 가므로 줄바꿈을 한 번씩만 센다
struct Numbered<'t> {
    bytes: &'t [u8],
    counted: usize,
    before: usize,
}

impl Numbered<'_> {
    fn of(&mut self, line_start: usize) -> i32 {
        self.before += self.bytes[self.counted..line_start].iter().filter(|b| **b == b'\n').count();
        self.counted = line_start;
        self.before as i32 + 1
    }
}

/// 줄마다 가르는 것(`str::lines`)과 같은 답 — 걸린 줄(줄마다 첫 자리)만 줄로 잘라 센다. 시간이 다 됐으면 true.
fn scan_text(text: &str, find: &regex::bytes::Regex, keep: usize, part: &mut Part, over: &dyn Fn() -> bool) -> bool {
    let bytes = text.as_bytes();
    let mut numbered = Numbered { bytes, counted: 0, before: 0 };
    // at: 찾기 시작할 자리(줄 머리)
    let mut at = 0usize;
    while let Some(found) = find.find_at(bytes, at) {
        let hit = found.start();
        let line_end = bytes[hit..].iter().position(|b| *b == b'\n').map_or(text.len(), |p| hit + p);
        if part.hits.len() < keep {
            let line_start = bytes[..hit].iter().rposition(|b| *b == b'\n').map_or(0, |p| p + 1);
            let line_no = numbered.of(line_start);
            let mut line = &text[line_start..line_end];
            if line_end < text.len() {
                line = line.strip_suffix('\r').unwrap_or(line); // `\r\n` 로 끝난 줄만 `\r` 를 뗀다
            }
            part.hits.push((line_no, shown(line, hit - line_start)));
        }
        part.total += 1;
        if part.total % CHECK_EVERY == CHECK_EVERY - 1 && over() {
            return true;
        }
        if line_end >= text.len() {
            break;
        }
        at = line_end + 1;
    }
    false
}

/// 맞는 줄마다 든 글자(need)가 있는 줄만 줄 단위 정규식으로 본다 — 줄을 하나씩 모두 보는 길(`str::lines`)과 같은 답.
/// 글자가 없는 줄은 어떤 줄 단위 정규식도 맞지 않으므로 건너뛰어도 같다. 시간이 다 됐으면 true.
fn scan_needed(text: &str, need: &regex::bytes::Regex, exact: &regex::Regex, keep: usize, part: &mut Part, over: &dyn Fn() -> bool) -> bool {
    let bytes = text.as_bytes();
    let mut numbered = Numbered { bytes, counted: 0, before: 0 };
    // at: 아직 보지 않은 첫 줄의 머리 · seen: 정규식으로 본 줄 수
    let (mut at, mut seen) = (0usize, 0usize);
    while at < bytes.len() {
        let Some(found) = need.find_at(bytes, at) else { break };
        let hit = found.start();
        let line_start = bytes[at..hit].iter().rposition(|b| *b == b'\n').map_or(at, |p| at + p + 1);
        let line_end = bytes[hit..].iter().position(|b| *b == b'\n').map_or(text.len(), |p| hit + p);
        let mut line = &text[line_start..line_end];
        if line_end < text.len() {
            line = line.strip_suffix('\r').unwrap_or(line); // `\r\n` 로 끝난 줄만 `\r` 를 뗀다
        }
        if let Some(found) = exact.find(line) {
            if part.hits.len() < keep {
                part.hits.push((numbered.of(line_start), shown(line, found.start())));
            }
            part.total += 1;
        }
        seen += 1;
        if seen % CHECK_EVERY == CHECK_EVERY - 1 && over() {
            return true;
        }
        if line_end >= text.len() {
            break;
        }
        at = line_end + 1;
    }
    false
}

/// 정규식 — 체(find)가 걸린 자리가 닿는 줄만 줄 단위 정규식(exact)으로 다시 본다. `str::lines` 와 같은 답. 시간이 다 됐으면 true.
/// 체는 줄 단위로 맞는 줄을 빠뜨리지 않는다: 줄 안에서 맞는 자리는 통째에서도 맞고, 맞는 자리가 줄을 넘으면 닿은 줄을 모두 본다.
fn scan_regex(text: &str, find: &regex::bytes::Regex, exact: &regex::Regex, keep: usize, part: &mut Part, over: &dyn Fn() -> bool) -> bool {
    let bytes = text.as_bytes();
    let mut numbered = Numbered { bytes, counted: 0, before: 0 };
    // at: 아직 보지 않은 첫 줄의 머리
    let mut at = 0usize;
    while at < text.len() {
        let Some(found) = find.find_at(bytes, at) else { break };
        let mut line_start = bytes[at..found.start()].iter().rposition(|b| *b == b'\n').map_or(at, |p| at + p + 1);
        // 걸린 자리에 닿은 줄들(걸린 자리가 줄바꿈을 넘으면 여럿). 마지막 줄바꿈 뒤 빈 자리는 줄이 아니다
        while line_start < text.len() {
            let line_end = bytes[line_start..].iter().position(|b| *b == b'\n').map_or(text.len(), |p| line_start + p);
            let line = &text[line_start..line_end];
            if let Some(hit) = exact.find(line) {
                if part.hits.len() < keep {
                    part.hits.push((numbered.of(line_start), shown(line, hit.start())));
                }
                part.total += 1;
                if part.total % CHECK_EVERY == CHECK_EVERY - 1 && over() {
                    return true;
                }
            }
            line_start = line_end + 1;
            if line_start > found.end() {
                break;
            }
        }
        at = line_start;
    }
    false
}

/// `read_stamped` 의 결과 — 글 · 글이 아님 · 못 읽음. 도장은 읽기 전에 연 파일에서 본 것(안 쥘 때는 None)
enum Loaded<'b> {
    Text(&'b [u8], Option<Stamp>),
    Binary(Option<Stamp>),
    No,
}

/// 보통 파일만, 윗선까지 — buf 에 읽어 그 앞쪽을 돌려준다. 못 읽거나 글이 아니면(앞머리에 NUL) None.
/// 앞머리부터 읽어 글이 아니면 나머지는 읽지 않는다. 읽을 크기는 파일 크기(fstat)로 알아 끝을 확인하는 읽기를 더 하지 않는다.
/// buf 는 본 가장 큰 파일 크기까지만 커진다(줄기마다 하나).
#[cfg(test)]
fn read<'b>(path: &Path, buf: &'b mut Vec<u8>) -> Option<&'b [u8]> {
    match read_stamped(path, buf) {
        Loaded::Text(raw, _) => Some(raw),
        _ => None,
    }
}

fn read_stamped<'b>(path: &Path, buf: &'b mut Vec<u8>) -> Loaded<'b> {
    use std::os::unix::fs::OpenOptionsExt;
    // O_NONBLOCK: 그 사이 FIFO 로 바뀌어도 멈추지 않게
    let Ok(mut file) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path) else { return Loaded::No };
    let Some(meta) = file.metadata().ok().filter(|m| m.is_file() && m.len() <= MAX_FILE) else { return Loaded::No };
    let len = meta.len() as usize;
    // 하드링크가 있는 파일은 쥐지 않는다 — 다른 이름으로 고쳐지면 이 이름에 사건이 없다
    let stamp = (meta.nlink() == 1).then(|| Cache::stamp_of(&meta));
    if buf.len() < len {
        buf.resize(len, 0);
    }
    let Some(head) = fill(&mut file, &mut buf[..len.min(HEAD)]) else { return Loaded::No };
    if buf[..head].contains(&0) {
        return Loaded::Binary(stamp);
    }
    if head < len.min(HEAD) {
        return Loaded::Text(&buf[..head], None); // 읽는 사이 줄어든 파일
    }
    let Some(rest) = fill(&mut file, &mut buf[head..len]) else { return Loaded::No };
    Loaded::Text(&buf[..head + rest], (head + rest == len).then_some(stamp).flatten())
}

/// buf 를 채울 만큼 읽는다(끝에 닿으면 읽은 만큼). 읽은 바이트 수
fn fill(file: &mut std::fs::File, buf: &mut [u8]) -> Option<usize> {
    let mut have = 0;
    while have < buf.len() {
        match file.read(&mut buf[have..]) {
            Ok(0) => break,
            Ok(n) => have += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    Some(have)
}

/// 낼 글 — 앞 빈칸을 떼고 200자. 걸린 곳(바이트 자리)이 뒤에 있으면 그 앞 50자부터. 제어 글자는 빈칸으로
fn shown(line: &str, hit: usize) -> String {
    let lead = line.len() - line.trim_start().len();
    let body = line[lead..].trim_end();
    let before = line.get(lead..hit).map_or(0, |s| s.chars().count());
    let skip = if before > TEXT - 50 { before - 50 } else { 0 };
    body.chars().skip(skip).take(TEXT).map(|c| if c == '\t' { c } else if crate::plain::is_break(c) { ' ' } else if crate::plain::is_trick(c) { '?' } else { c }).collect()
}

/// ASCII 가 아닌 글자는 \u{..} 로 — 우리 글에 섞여 나가는 바깥 글
fn ascii(text: &str) -> String {
    text.chars().map(|c| if c.is_ascii() { c.to_string() } else { c.escape_unicode().to_string() }).collect()
}

/// 바꾸기 앞의 옛 구현 그대로(줄마다 &str 로 찾는다) — 새 구현과 같은 답을 내는지 견주는 기준
#[cfg(test)]
mod old {
    use super::{ascii, shown, Found, Hit, Part, CHECK_EVERY, FILES_PER_WORKER, MAX_FILE, MAX_WORKERS, REGEX_LIMIT};
    use std::io::Read;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    /// 줄에서 걸린 첫 자리(바이트)
    enum Want<'a> {
        Text(&'a str),
        Re(regex::Regex),
    }

    impl Want<'_> {
        fn at(&self, line: &str) -> Option<usize> {
            match self {
                Want::Text(t) => line.find(t),
                Want::Re(r) => r.find(line).map(|m| m.start()),
            }
        }
    }

    /// files(뿌리 기준)에서 pattern 이 든 줄을 찾는다. literal 이 아니면 정규식. glob 에 '/' 가 없으면 파일 이름에만 맞춘다.
    /// Err 는 AI 에게 그대로 나가는 영어 글.
    #[allow(clippy::too_many_arguments)]
    pub fn search(root: &Path, files: &[String], pattern: &str, literal: bool, glob: Option<&str>, offset: usize, limit: usize, budget: Duration) -> Result<Found, String> {
        let start = Instant::now();
        if pattern.is_empty() || pattern.contains('\n') {
            return Err(format!("pattern must be one non-empty line; got {pattern:?}"));
        }
        let want = if literal {
            Want::Text(pattern)
        } else {
            // regex 의 오류 글은 여러 줄 — 마지막 줄(까닭)만
            let re = regex::RegexBuilder::new(pattern).size_limit(REGEX_LIMIT).build().map_err(|e| {
                let text = e.to_string();
                let why = text.lines().last().unwrap_or("").trim_start_matches("error: ");
                format!("pattern must be a valid regular expression ({}); got {pattern:?}", ascii(why))
            })?;
            Want::Re(re)
        };
        let glob = match glob {
            Some(g) => {
                let g = g.strip_prefix("./").unwrap_or(g);
                let p = glob::Pattern::new(g).map_err(|e| format!("path_glob must be a valid glob ({}); got {g:?}", e.msg))?;
                Some((p, g.contains('/')))
            }
            None => None,
        };
        let opts = glob::MatchOptions { require_literal_separator: true, ..Default::default() };
        let wanted = |file: &str| match &glob {
            None => true,
            Some((p, true)) => p.matches_with(file, opts),
            Some((p, false)) => p.matches_with(file.rsplit('/').next().unwrap_or(file), opts),
        };
        let list: Vec<&String> = files.iter().filter(|f| wanted(f)).collect();
        // 한 파일에서 쪽에 들 수 있는 줄은 앞의 offset + limit 개뿐이다 — 나머지는 세기만 한다
        let keep = offset.saturating_add(limit);
        let expired = AtomicBool::new(false);
        let over = || {
            if expired.load(Ordering::Relaxed) {
                return true;
            }
            let late = start.elapsed() >= budget;
            if late {
                expired.store(true, Ordering::Relaxed);
            }
            late
        };
        // 파일을 차례로 집어 가는 줄기 몇 개 — 줄기마다 읽기 덩이를 되쓴다. 결과는 파일 차례대로 다시 모은다
        let next = AtomicUsize::new(0);
        let run = || -> Vec<(usize, Part)> {
            let (mut raw, mut done) = (Vec::new(), Vec::new());
            loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                if at >= list.len() || over() {
                    break;
                }
                match scan_file(root, list[at], &want, keep, &mut raw, &over) {
                    Some(part) => done.push((at, part)),
                    None => break,
                }
            }
            done
        };
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(MAX_WORKERS).min(list.len() / FILES_PER_WORKER).max(1);
        let mut parts: Vec<Option<Part>> = (0..list.len()).map(|_| None).collect();
        if workers == 1 {
            for (at, part) in run() {
                parts[at] = Some(part);
            }
        } else {
            std::thread::scope(|scope| {
                let running: Vec<_> = (0..workers).map(|_| scope.spawn(run)).collect();
                for one in running {
                    for (at, part) in one.join().unwrap_or_default() {
                        parts[at] = Some(part);
                    }
                }
            });
        }
        let mut found = Found { hits: Vec::new(), total: 0, scanned: 0, timed_out: false };
        for (at, part) in parts.into_iter().enumerate() {
            // 시간이 다 돼 못 읽은 파일에서 멈춘다 — 그 앞 파일들의 결과만 싣는다
            let Some(part) = part else {
                found.timed_out = true;
                break;
            };
            found.scanned += usize::from(part.scanned);
            for (nth, (line, text)) in part.hits.into_iter().enumerate() {
                if found.total + nth >= offset && found.hits.len() < limit {
                    found.hits.push(Hit { file: list[at].clone(), line, text });
                }
            }
            found.total += part.total;
        }
        Ok(found)
    }

    /// 한 파일을 훑는다. keep 줄까지 걸린 줄을 적고 나머지는 센다. 시간이 다 돼 멈추면 None
    fn scan_file(root: &Path, file: &str, want: &Want, keep: usize, raw: &mut Vec<u8>, over: &dyn Fn() -> bool) -> Option<Part> {
        let mut part = Part::default();
        if !read(&root.join(file), raw) || raw[..raw.len().min(8192)].contains(&0) {
            return Some(part); // 못 읽거나 글이 아니다
        }
        part.scanned = true;
        // 글 그대로(\r 이 없는 글자 찾기 · 올바른 UTF-8)면 줄을 가르지 않고 통째로 찾는다 — 걸린 줄만 줄로 본다
        if let (Want::Text(pattern), Ok(text)) = (want, std::str::from_utf8(raw)) {
            if !pattern.contains('\r') {
                return (!scan_text(text, pattern, keep, &mut part, over)).then_some(part);
            }
        }
        for (at, line) in String::from_utf8_lossy(raw).lines().enumerate() {
            if at % CHECK_EVERY == CHECK_EVERY - 1 && over() {
                return None;
            }
            let Some(hit) = want.at(line) else { continue };
            if part.hits.len() < keep {
                part.hits.push((at as i32 + 1, shown(line, hit)));
            }
            part.total += 1;
        }
        Some(part)
    }

    /// 줄마다 가르는 것(`str::lines`)과 같은 답 — 걸린 줄(줄마다 첫 자리)만 줄로 잘라 센다. 시간이 다 됐으면 true.
    fn scan_text(text: &str, pattern: &str, keep: usize, part: &mut Part, over: &dyn Fn() -> bool) -> bool {
        let bytes = text.as_bytes();
        // at: 찾기 시작할 자리(줄 머리), counted: 줄 수를 센 곳까지, before: 거기까지의 줄바꿈 수
        let (mut at, mut counted, mut before) = (0usize, 0usize, 0usize);
        while let Some(found_at) = text[at..].find(pattern) {
            let hit = at + found_at;
            let line_start = text[..hit].rfind('\n').map_or(0, |p| p + 1);
            let line_end = text[hit..].find('\n').map_or(text.len(), |p| hit + p);
            before += bytes[counted..line_start].iter().filter(|b| **b == b'\n').count();
            counted = line_start;
            let mut line = &text[line_start..line_end];
            if line_end < text.len() {
                line = line.strip_suffix('\r').unwrap_or(line); // `\r\n` 로 끝난 줄만 `\r` 를 뗀다
            }
            if part.hits.len() < keep {
                part.hits.push((before as i32 + 1, shown(line, hit - line_start)));
            }
            part.total += 1;
            if part.total % CHECK_EVERY == CHECK_EVERY - 1 && over() {
                return true;
            }
            if line_end >= text.len() {
                break;
            }
            at = line_end + 1;
        }
        false
    }

    /// 보통 파일만, 윗선까지 — raw 를 비우고 채운다. 못 읽으면 false
    fn read(path: &Path, raw: &mut Vec<u8>) -> bool {
        use std::os::unix::fs::OpenOptionsExt;
        raw.clear();
        // O_NONBLOCK: 그 사이 FIFO 로 바뀌어도 멈추지 않게
        let Ok(file) = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path) else { return false };
        if !file.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE) {
            return false;
        }
        file.take(MAX_FILE).read_to_end(raw).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::searchable;
    use crate::gate::testkit::{git_ok, mcp_sources, temp};

    const LIMIT: Duration = Duration::from_secs(30);

    fn repo(name: &str) -> std::path::PathBuf {
        let root = temp(&format!("search-{name}"));
        mcp_sources(&root);
        git_ok(&root, &["init", "-q"]);
        git_ok(&root, &["add", "app", "tests"]);
        git_ok(&root, &["commit", "-qm", "c"]);
        root
    }

    fn all(root: &Path, pattern: &str, literal: bool, glob: Option<&str>) -> Found {
        search(root, &searchable(root).expect("목록"), pattern, literal, glob, 0, 100, LIMIT).expect("찾기")
    }

    fn at(found: &Found) -> Vec<String> {
        found.hits.iter().map(|h| format!("{}:{}", h.file, h.line)).collect()
    }

    /// 줄마다 가르는 옛 길 — 통째 찾기(scan_text)와 같은 줄 · 번호 · 글을 내야 한다
    fn by_lines(text: &str, pattern: &str, keep: usize) -> (usize, Vec<(i32, String)>) {
        let (mut total, mut hits) = (0, Vec::new());
        for (at, line) in text.lines().enumerate() {
            let Some(hit) = line.find(pattern) else { continue };
            if hits.len() < keep {
                hits.push((at as i32 + 1, shown(line, hit)));
            }
            total += 1;
        }
        (total, hits)
    }

    /// 쥐기 · 비우기 · 링크 표시가 여러 줄기에서 겹쳐도 센 바이트 수는 쥔 글의 합과 같고 상한을 넘지 않는다 —
    /// 세는 수가 0 아래로 감기면(아주 큰 수) 그 뒤로는 아무것도 쥐지 못한다
    #[test]
    fn cache_counts_exactly_what_it_holds_under_contention() {
        let d = std::env::temp_dir().join(format!("code-lanes-cache-count-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        const CAP: usize = 4096;
        let cache = Cache::new(&d, CAP).unwrap();
        let old = (1, 1, (1, 0), (1, 0));
        let now = SystemTime::now();
        let worst = AtomicUsize::new(0);
        let gate = std::sync::Barrier::new(6);
        std::thread::scope(|s| {
            for t in 0..5usize {
                let (cache, gate, worst) = (&cache, &gate, &worst);
                s.spawn(move || {
                    let text = "x".repeat(900 + t);
                    gate.wait();
                    for i in 0..4000usize {
                        cache.keep(&format!("f{}", (i * 7 + t) % 23), old, Some(&text), now);
                        if i % 97 == t {
                            cache.mark_linked(&format!("f{t}"), i % 2 == 0);
                        }
                        worst.fetch_max(cache.bytes(), Ordering::Relaxed);
                    }
                });
            }
            let (cache, gate) = (&cache, &gate);
            s.spawn(move || {
                gate.wait();
                for _ in 0..1500 {
                    cache.clear();
                    std::thread::yield_now();
                }
            });
        });
        let held: usize = cache.held_bytes();
        assert_eq!(cache.bytes(), held, "센 수와 쥔 글의 합이 다르다");
        assert!(worst.load(Ordering::Relaxed) <= CAP, "상한 {CAP} 을 넘었다: {}", worst.load(Ordering::Relaxed));
        // 비운 뒤에는 다시 쥔다
        cache.clear();
        assert_eq!(cache.bytes(), 0);
        cache.keep("again", old, Some("hello"), now);
        assert_eq!(cache.bytes(), 5);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn whole_text_scan_matches_line_scan() {
        let long = format!("{}needle{}\nneedle again needle\r\n{}", "가".repeat(120), "나".repeat(300), "x".repeat(500));
        let texts = ["", "a", "a\n", "\n\na\n\n", "xx\nxax\r\nax a\n\n\r\nlast a", "가나a다\na라\r", "a\r", "aaa\naa\na", "  lead a trail  \r\n", "\r\na\r\n", "a\n\n\n", long.as_str()];
        let mut seen = 0;
        for text in texts {
            for pattern in ["a", "xa", "ax", "a ", " a", "가", "가나", "zz", "t", "needle", "  "] {
                for keep in [usize::MAX, 1, 0, 3] {
                    let mut part = Part::default();
                    let whole = Whole::new(pattern, true).expect("글자 찾기 체");
                    let timed = scan_text(text, &whole.find, keep, &mut part, &|| false);
                    assert!(!timed);
                    assert_eq!((part.total, part.hits), by_lines(text, pattern, keep), "{text:?} {pattern:?} {keep}");
                    seen += by_lines(text, pattern, 0).0;
                }
            }
        }
        assert!(seen > 100, "시험 자료가 비었다: {seen}");
    }

    #[test]
    fn many_files_give_the_same_pages_as_one_by_one() {
        // 줄기 여럿이 파일을 나눠 훑어도 줄 차례 · 쪽 나누기 · 센 수가 한 줄기로 훑을 때와 같다
        let root = repo("many");
        for i in 0..200 {
            let body: String = (0..(i % 7)).map(|n| format!("line {n}\nneedle {i} {n}\n")).collect();
            std::fs::write(root.join(format!("f{i:03}.txt")), body).unwrap();
        }
        let files = searchable(&root).unwrap();
        assert!(files.len() >= 200 && files.len() / FILES_PER_WORKER > 1, "{}", files.len());
        let page = |offset: usize, limit: usize| {
            let got = search(&root, &files, "needle", true, None, offset, limit, LIMIT).unwrap();
            (got.total, got.scanned, got.timed_out, at(&got), got.hits.iter().map(|h| h.text.clone()).collect::<Vec<_>>())
        };
        // 기대: 파일 차례 · 파일 안 줄 차례로 나열한 전부
        let mut want = Vec::new();
        for i in 0..200 {
            for n in 0..(i % 7) {
                want.push((format!("f{i:03}.txt:{}", 2 * n + 2), format!("needle {i} {n}")));
            }
        }
        for (offset, limit) in [(0, 20), (0, 1000), (13, 7), (500, 50), (want.len() - 3, 20), (want.len() + 5, 5)] {
            let (total, scanned, timed, got_at, got_text) = page(offset, limit);
            let slice = &want[offset.min(want.len())..(offset + limit).min(want.len())];
            assert_eq!((total, timed), (want.len(), false), "{offset} {limit}");
            assert!(scanned >= 200);
            assert_eq!(got_at, slice.iter().map(|w| w.0.clone()).collect::<Vec<_>>(), "{offset} {limit}");
            assert_eq!(got_text, slice.iter().map(|w| w.1.clone()).collect::<Vec<_>>(), "{offset} {limit}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn search_reads_non_utf8_and_crlf_files_like_before() {
        let root = repo("bytes");
        std::fs::write(root.join("lossy.py"), b"ok = 1\nbad = \xff needle\n").unwrap();
        std::fs::write(root.join("crlf.py"), "first\r\nneedle one\r\nlast needle").unwrap();
        let got = all(&root, "needle", true, None);
        assert_eq!(at(&got), ["crlf.py:2", "crlf.py:3", "lossy.py:2"]);
        assert_eq!(got.hits[2].text, "bad = \u{fffd} needle");
        assert_eq!(got.hits[0].text, "needle one");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn search_reads_listed_files_only() {
        let root = repo("listed");
        let outside = temp("search-outside");
        std::fs::write(outside.join("secret.py"), "needle = 1\n").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.py"), root.join("out.py")).unwrap();
        std::fs::write(root.join(".gitignore"), "ignored.py\n").unwrap();
        std::fs::write(root.join("ignored.py"), "needle = 2\n").unwrap();
        std::fs::write(root.join("new.py"), "needle = 3\n").unwrap(); // 안 올린 새 파일
        std::fs::write(root.join("blob.bin"), b"needle\0\x01").unwrap(); // 글이 아닌 파일
        assert_eq!(at(&all(&root, "needle", true, None)), ["new.py:1"]);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn search_literal_and_regex() {
        let root = repo("forms");
        let got = all(&root, "save(", true, None);
        assert_eq!(at(&got), ["app/main.py:3", "app/store.py:1", "tests/test_store.py:1", "tests/test_store.py:2"]);
        assert_eq!((got.total, got.scanned, got.timed_out), (4, 3, false));
        assert_eq!(got.hits[0].text, "save(1)", "앞 빈칸은 뗀다");
        assert_eq!(at(&all(&root, r"^def \w+\(x\)", false, None)), ["app/store.py:1"]);
        assert_eq!(all(&root, "sav.(", true, None).total, 0, "literal 은 글 그대로");
        // glob: '/' 가 없으면 파일 이름, 있으면 길 전체('**' 는 폴더 0개도)
        for (glob, want) in [("*.py", 3), ("test_*.py", 1), ("app/*.py", 2), ("app/**/*.py", 2), ("**/*.py", 3), ("*.rs", 0), ("app/*", 2)] {
            assert_eq!(all(&root, "def ", true, Some(glob)).scanned, want, "{glob}");
        }
        // 쪽 나누기 — total 은 전부
        let page = search(&root, &searchable(&root).unwrap(), "save(", true, None, 1, 2, LIMIT).unwrap();
        assert_eq!((at(&page), page.total), (vec!["app/store.py:1".to_string(), "tests/test_store.py:1".to_string()], 4));
        // 긴 줄은 걸린 곳이 보이게 200자 — 한글도 글자 경계에서
        std::fs::write(root.join("long.py"), format!("x = '{}needle{}'\n", "가".repeat(400), "나".repeat(400))).unwrap();
        let long = all(&root, "needle", true, None);
        assert!(long.hits[0].text.contains("needle") && long.hits[0].text.chars().count() == 200, "{}", long.hits[0].text);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn search_stops_at_budget_and_says_so() {
        let root = repo("budget");
        let got = search(&root, &searchable(&root).unwrap(), "def", true, None, 0, 10, Duration::ZERO).unwrap();
        assert_eq!((got.timed_out, got.total, got.scanned), (true, 0, 0));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn search_refuses_bad_regex_and_glob() {
        let root = repo("bad");
        let files = searchable(&root).unwrap();
        let run = |pattern: &str, literal: bool, glob: Option<&str>| search(&root, &files, pattern, literal, glob, 0, 10, LIMIT).map(|f| f.total);
        for (pattern, literal, glob, want) in [("(", false, None, "pattern must be a valid regular expression"), ("", true, None, "pattern must be"), ("a\nb", true, None, "pattern must be"), ("x", true, Some("["), "path_glob must be a valid glob")] {
            let why = run(pattern, literal, glob).expect_err(pattern);
            assert!(why.starts_with(want) && why.is_ascii() && !why.contains('\n'), "{why}");
        }
        assert!(run("x{1000}{1000}{1000}", false, None).is_err(), "너무 큰 정규식");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 줄마다 가르는 옛 길의 정규식판 — scan_regex 와 같은 줄 · 번호 · 글을 내야 한다
    fn regex_by_lines(text: &str, exact: &regex::Regex, keep: usize) -> (usize, Vec<(i32, String)>) {
        let (mut total, mut hits) = (0, Vec::new());
        for (at, line) in text.lines().enumerate() {
            let Some(hit) = exact.find(line) else { continue };
            if hits.len() < keep {
                hits.push((at as i32 + 1, shown(line, hit.start())));
            }
            total += 1;
        }
        (total, hits)
    }

    #[test]
    fn whole_regex_scan_matches_line_scan() {
        // \r 이 든 글은 scan_file 이 줄마다 보는 길로 보낸다 — 여기는 \r 이 없는 글만
        let long = format!("{}needle{}\nneedle again needle\n{}", "가".repeat(120), "나".repeat(300), "x".repeat(500));
        let texts = ["", "a", "a\n", "\n", "\n\na\n\n", "xx\nxax\nax a\n\n\nlast a", "가나a다\na라", "aaa\naa\na", "  lead a trail  \n", "\na\n", "a\n\n\n", "ab\ncd\nab", "a b\n b a\n", long.as_str()];
        let patterns = [
            "a", "^a", "a$", "^$", "^", "$", "^a$", "a|b", "(a|b)$", "^(a|c)", "a+", "x*", r"\s", r"\s+a", r"a\s", r"a\nb", r"[^b]", r"[^b]+$", r"\w+", r"\W", r"\ba\b", r"\Ba", ".", r".$", r"^.", r"가.", r"(?i)A", r"(?i:a)b", r"(?:a|b)c", r"needle|again", r"\d", r"[\n]", r"b\n?c", r"(?m)^a", r"(?s)a.b", r"\Aa", r"a\z", "(?-m)^a",
        ];
        let mut seen = 0;
        for text in texts {
            for pattern in patterns {
                let exact = regex::Regex::new(pattern).unwrap();
                // 맨 앞이 가려 주는지(starts_anywhere)와 상관없이 체의 뜻만 견준다
                let Some(whole) = whole_text_safe(pattern).then(|| Whole::build(&format!("(?m:{pattern})"), false)).flatten() else {
                    assert!(!whole_text_safe(pattern), "{pattern:?}");
                    continue;
                };
                for keep in [usize::MAX, 1, 0, 2] {
                    let mut part = Part::default();
                    assert!(!scan_regex(text, &whole.find, &exact, keep, &mut part, &|| false));
                    assert_eq!((part.total, part.hits), regex_by_lines(text, &exact, keep), "{text:?} {pattern:?} {keep}");
                    seen += regex_by_lines(text, &exact, 0).0;
                }
            }
        }
        assert!(seen > 400, "시험 자료가 비었다: {seen}");
    }

    #[test]
    fn whole_text_is_used_only_where_it_means_the_same_as_lines() {
        for pattern in ["foo", r"^fn \w+\(", r"end$", r"(?i)foo", r"(?:a|b)", r"(?P<n>a)", r"a\(?b", r"fo+ bar\s"] {
            let kept = Whole::new(pattern, false).is_some();
            // 괄호 뒤 물음표를 이스케이프한 `\(?` 는 알아보지 못하는 쪽(줄마다 보는 길)으로 간다 — 틀리지 않고 느릴 뿐이다
            assert_eq!(kept, pattern != r"a\(?b", "{pattern}");
        }
        for pattern in [r"\Aa", r"a\z", "(?m)^a", "(?s)a.b", "(?-m)^a", "(?im)a", "(?U)a+", "(?x) a", "(?R)a$"] {
            assert!(Whole::new(pattern, false).is_none(), "{pattern}");
        }
        // 맨 앞이 아무 데서나 맞는 정규식은 줄마다 본다(통째 찾기가 느려진다) — ^ · 글자로 시작하면 통째
        for pattern in [r"\w+Handler\b", r"\s+a", ".x", "[^a]b", r"(?i)\d+x", r"(\w+)b", r"\b\w+", r"(?:\S+)z"] {
            assert!(whole_text_safe(pattern) && starts_anywhere(pattern) && Whole::new(pattern, false).is_none(), "{pattern}");
        }
        for pattern in [r"^\s*def", r"\bTODO\b|FIXME", r"zq\d+x", "foo.", r"(?i)Handler\w+", r"(a|b)c"] {
            assert!(!starts_anywhere(pattern) && Whole::new(pattern, false).is_some(), "{pattern}");
        }
        assert!(Whole::new("a\rb", true).is_none(), "줄 끝 \\r 규칙이 걸린 글자 찾기는 줄마다");
        assert!(Whole::new("a.b(", true).is_some_and(|w| w.exact));
    }

    #[test]
    fn read_gives_text_and_skips_the_rest_of_binary_files() {
        let root = temp("search-read");
        let mut big_text = vec![b'x'; HEAD * 2 + 5];
        big_text[HEAD + 10] = 0; // 앞머리 밖의 NUL 은 글로 본다(옛 길과 같다)
        let mut big_bin = vec![b'y'; HEAD * 2];
        big_bin[HEAD - 1] = 0;
        for (name, bytes) in [("empty", Vec::new()), ("small", b"abc\n".to_vec()), ("big_text", big_text.clone()), ("big_bin", big_bin), ("edge", vec![b'z'; HEAD])] {
            std::fs::write(root.join(name), bytes).unwrap();
        }
        let mut buf = Vec::new();
        assert_eq!(read(&root.join("empty"), &mut buf), Some(&b""[..]));
        assert_eq!(read(&root.join("small"), &mut buf), Some(&b"abc\n"[..]));
        assert_eq!(read(&root.join("big_text"), &mut buf), Some(&big_text[..]));
        assert_eq!(read(&root.join("big_bin"), &mut buf), None);
        assert_eq!(read(&root.join("edge"), &mut buf).map(|b| b.len()), Some(HEAD));
        assert_eq!(read(&root.join("none"), &mut buf), None);
        assert_eq!(read(&root, &mut buf), None, "폴더");
        assert!(buf.len() <= 2 * HEAD + 5, "{}", buf.len()); // 본 가장 큰 파일까지만 커진다
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 무작위(씨앗 고정) 글 — 줄 끝 모양 · 비 UTF-8 · 아주 긴 줄 · 글이 아닌 것 · 빈 파일을 섞는다
    fn random_files(root: &Path, seed: u64, count: usize) -> Vec<String> {
        let mut state = seed;
        let mut next = move |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let words = ["fn", "foo", "bar_baz", "needle", "Needle", "end", "a.b", "x", "12", "(", ")", "{", "}", ";", "=", "가나", "é", "a b", "  ", "\t", "\u{fffd}", "\u{7}", "zz", "foo bar", "a\\b"];
        let ends = ["\n", "\n", "\n", "\r\n", "\r", "\n\n"];
        let mut names = Vec::new();
        for i in 0..count {
            let mut bytes: Vec<u8> = Vec::new();
            let lines = [0, 1, 2, 5, 40, 200][next(6)];
            let crlf = next(6) == 0;
            for _ in 0..lines {
                let mut line = String::new();
                let n = if next(40) == 0 { 300 } else { next(8) };
                for _ in 0..n {
                    line.push_str(words[next(words.len())]);
                    if next(3) > 0 {
                        line.push(' ');
                    }
                }
                bytes.extend(line.as_bytes());
                match (crlf, next(12)) {
                    (true, _) => bytes.extend(b"\r\n"),
                    (_, 0) => bytes.extend(b"\xff\xc3"), // 올바르지 않은 UTF-8
                    _ => bytes.extend(ends[next(ends.len())].as_bytes()),
                }
            }
            match next(10) {
                0 if !bytes.is_empty() => {
                    bytes.pop(); // 마지막 줄바꿈 없음
                }
                1 => bytes.insert(next(bytes.len() + 1), 0), // 글이 아닌 것
                _ => {}
            }
            let name = format!("r{seed}_{i:03}.txt");
            std::fs::write(root.join(&name), bytes).unwrap();
            names.push(name);
        }
        names.sort();
        names
    }

    fn same(root: &Path, files: &[String], pattern: &str, literal: bool, glob: Option<&str>, offset: usize, limit: usize) -> usize {
        let got = search(root, files, pattern, literal, glob, offset, limit, LIMIT);
        let was = old::search(root, files, pattern, literal, glob, offset, limit, LIMIT);
        match (got, was) {
            (Ok(got), Ok(was)) => {
                let shape = |f: &Found| (f.total, f.scanned, f.timed_out, f.hits.iter().map(|h| (h.file.clone(), h.line, h.text.clone())).collect::<Vec<_>>());
                assert_eq!(shape(&got), shape(&was), "{pattern:?} literal={literal} {glob:?} {offset} {limit}");
                got.total
            }
            (got, was) => {
                assert_eq!(got.err(), was.err(), "{pattern:?} literal={literal}");
                0
            }
        }
    }

    #[test]
    fn new_search_gives_the_same_answers_as_the_old_one() {
        let root = temp("search-same");
        let mut files = Vec::new();
        for seed in [0x9e37_79b9_7f4a_7c15u64, 0x1234_5678_9abc_def1] {
            files.extend(random_files(&root, seed, 60));
        }
        // 손으로 고른 모양들
        let fixed: [(&str, &[u8]); 12] = [
            ("lone_cr.txt", b"a\rneedle\rb"),
            ("crlf_end.txt", b"needle\r\nend\r\n"),
            ("crlf_nolast.txt", b"first\r\nneedle end"),
            ("only_nl.txt", b"\n"),
            ("blank_lines.txt", b"\n\n\nneedle\n\n"),
            ("bom.txt", b"\xef\xbb\xbfneedle\n"),
            ("bad_utf8.txt", b"ok\nbad \xff needle\nx\xc3\n"),
            ("replacement.txt", "keep \u{fffd} here\n".as_bytes()),
            ("cr_in_line.txt", b"a\rb end\n"),
            ("nul_late.txt", b"needle\n"),
            ("tabs.txt", b"\t\tneedle\t\n"),
            ("empty.txt", b""),
        ];
        for (name, bytes) in fixed {
            std::fs::write(root.join(name), bytes).unwrap();
            files.push(name.to_string());
        }
        let mut long_late_nul = vec![b'q'; HEAD + 100];
        long_late_nul.extend(b"\0needle\n");
        std::fs::write(root.join("nul_late.txt"), long_late_nul).unwrap();
        files.push("missing.txt".to_string()); // 목록에는 있는데 없어진 파일
        files.sort();
        let literals = ["needle", "Needle", "fn ", "a.b", "가", "é", "x", "  ", "\t", "end", "(", "needle\r", "zz", "\u{fffd}", "foo bar", "a\\b", "\u{7}", "12 ", "bar_baz foo", "\u{feff}needle", "ok\nbad"];
        let regexes = [
            "needle", "^fn", "end$", "^$", "^", "$", r"^\s*$", r"\bfoo\b", "fo+", "[^a-z]+x", "(?i)NEEDLE", "(?m)^fn", r"\Aend", r"end\z", "(?s)a.b", "x*", r"foo\s+bar", r"a\nb", r"\w+\(", "가.", ".", r"\d+", "fn\\s", r"\n", r"[\n]x", r"\r", "(a|b)$", "needle|end", "^(foo|bar)", "é+$", "(?-m)^fn", r"\x{FFFD}", r"^\s+needle", r"needle\s*$", r"^.*end", r"a\.b", r"[a-c]{2,}", r"(?i)^NEEDLE$", r"zz\b", r"^\t", r"\t$", r"(foo|bar_baz) \(", r"\u{7}",
            // 맞는 줄에 반드시 든 글자를 먼저 찾는 길을 타는 것들
            r"foo\s+\w+", r"\w+needle", r"(\w+)end", r"needle{1,2}x", r"a{2}b", r"(?i)NEEDLE\s+x", r"\bfn\s+\w+\(", r"^\s*(?:fn|foo)\s+bar", r"bar_baz\s", r"[a-z]+needle\b", r"\w+\.\w+\(\)", r"\w+\(", r"\s+needle\s*$", r"x.*\r", r"가나\w", r"\w+가나", r"(?s)needle.*end", r"\Aend|needle", r"(?m)^needle\w*$", r"(?i)ERROR\w*", r"(?i)bar_BAZ\s", r"(?i)^\s*FN\s+\w+", r"(?i)é\s", r"nee+dle\s", r"\s{2,}needle", r"é\s+\w+", r"\w\u{fffd}", r"a\sb",
        ];
        let mut found = 0;
        for (offset, limit) in [(0, 100), (0, 3), (5, 7), (0, 0)] {
            for pattern in literals {
                found += same(&root, &files, pattern, true, None, offset, limit);
            }
            for pattern in regexes {
                found += same(&root, &files, pattern, false, None, offset, limit);
            }
        }
        // glob 으로 좁히기 · 안 되는 정규식 · 안 되는 glob 도 같은 답
        for glob in ["r*_01*.txt", "*.txt", "*.rs", "[", "crlf_*"] {
            found += same(&root, &files, "needle", true, Some(glob), 0, 100);
            found += same(&root, &files, "^.*end$", false, Some(glob), 0, 100);
        }
        for bad in ["(", "[a-", "x{1000}{1000}{1000}", ""] {
            same(&root, &files, bad, false, None, 0, 10);
        }
        assert!(found > 5000, "시험 자료가 비었다: {found}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 파일 내용 기억이 있어도 답은 기억 없이 읽은 것과 같고, 고친 파일은 곧 새 내용으로 보인다(같은 크기로 고친 것 · 크기가 바뀐 것 · 지운 것 ·
    /// 글이 아니게 된 것 · 링크가 된 것 · 하드링크 다른 이름으로 고친 것)
    #[test]
    fn cached_scan_matches_the_plain_scan_and_follows_edits() {
        use std::os::unix::fs::symlink;
        let root = temp("search-cache");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        let names: Vec<String> = ["a.txt", "bin.dat", "gone.txt", "hard.txt", "link.txt", "sub/b.txt", "sub/c.rs"].map(String::from).to_vec();
        let put = |f: &str, body: &[u8]| std::fs::write(root.join(f), body).unwrap();
        put("a.txt", b"alpha needle\nbeta\n");
        put("sub/b.txt", b"needle one\nneedle two\n");
        put("sub/c.rs", b"fn needle() {}\n");
        put("bin.dat", b"\0\0needle\0");
        put("gone.txt", b"needle\n");
        put("hard.txt", b"needle hard\n");
        std::fs::hard_link(root.join("hard.txt"), root.join("hard2.txt")).unwrap();
        put("target.txt", b"needle target\n");
        symlink("target.txt", root.join("link.txt")).unwrap();
        let cache = Arc::new(Cache::new(&root, 1 << 20).unwrap());
        let tiny = Arc::new(Cache::new(&root, 8).unwrap());
        let named = Arc::new(names.clone());
        let ask = |cache: Option<&Arc<Cache>>, pattern: &str| {
            let f = search_with(&root, &named, pattern, true, None, 0, 100, LIMIT, cache).unwrap();
            format!("{:?} total {} scanned {}", f.hits.iter().map(|h| format!("{}:{}:{}", h.file, h.line, h.text)).collect::<Vec<_>>(), f.total, f.scanned)
        };
        let check = |why: &str| {
            for pattern in ["needle", "NEEDLE", "beta"] {
                let plain = ask(None, pattern);
                for cache in [&cache, &tiny] {
                    assert_eq!(ask(Some(cache), pattern), plain, "{why}: {pattern}");
                }
            }
        };
        // 막 쓴 파일은 쥐지 않는다 — 100ms 가 지나야 쥔다
        check("처음");
        assert_eq!(cache.bytes(), 0, "막 쓴 파일을 쥐었다");
        std::thread::sleep(Duration::from_millis(250));
        check("쥐기");
        check("쥔 것으로");
        assert!(cache.bytes() > 40, "쥐지 않았다: {}", cache.bytes());
        assert!(tiny.bytes() <= 8);
        put("a.txt", b"alpha NEEDLE\nbeta\n"); // 같은 크기
        check("같은 크기로 고침");
        put("sub/b.txt", b"changed\nneedle here and needle there\nmore\n"); // 크기가 바뀜
        check("크기가 바뀜");
        std::fs::remove_file(root.join("gone.txt")).unwrap();
        check("지움");
        put("sub/c.rs", b"\0binary now needle"); // 글이 아니게 됨
        check("글이 아니게 됨");
        std::fs::remove_file(root.join("sub/b.txt")).unwrap();
        symlink("../a.txt", root.join("sub/b.txt")).unwrap(); // 링크가 됨
        check("링크가 됨");
        std::thread::sleep(Duration::from_millis(250));
        check("쥔 뒤");
        put("hard2.txt", b"needle hard two\n"); // 하드링크 다른 이름으로 고침(같은 크기가 아니어도 이 이름은 쥐지 않았다)
        check("하드링크 다른 이름으로 고침");
        cache.mark_linked("a.txt", true); // 링크를 거치는 이름으로 알리면 쥔 것을 버린다
        check("링크로 알림");
        cache.clear();
        assert_eq!(cache.bytes(), 0);
        check("비운 뒤");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 맞는 줄에 반드시 든 글자를 뽑는 규칙과, 그 길을 타는 정규식의 갈림 · 짜 둔 방법의 기억
    #[test]
    fn required_literal_and_plans() {
        for (pattern, want) in [
            (r"import\s+\w+", Some(("import", false))),
            (r"\w+\.\w+\(\)", Some(("()", false))),
            ("TODO|FIXME", None),
            (r"(?i)error\w*", Some(("error", true))),
            ("foo.*bar", Some(("foo", false))),
            (r"(a|b)c", Some(("c", false))),
            (r"(?:ab)+x?", None),
            (r"(?:ab)*x", Some(("x", false))),
            (r"\w+", None),
            ("a\\nb", Some(("a", false))),
            (r"x\r", Some(("x", false))),
            (r"(foo)+bar", Some(("bar", false))),
            ("가나다\\s+x", Some(("가나다", false))),
            (r"(?m)^needle\w*$", Some(("needle", false))),
            (r"ab*c", Some(("a", false))),
            (r"ab{2}c", Some(("a", false))),
            (r"ab+?c", Some(("a", false))),
            (r"[ab]xyz[^c]", Some(("xyz", false))),
            (r"[]a]k[[:alpha:]]long", Some(("long", false))),
            (r"[a[^]]]xyz", Some(("xyz", false))),
            (r"[a[]b]]xyz", Some(("xyz", false))),
            (r"[a-z&&[^]]]xyz", Some(("xyz", false))),
            (r"\[tag\]\s", Some(("[tag]", false))),
            (r"a\x41b", None),
            (r"a\pLb", None),
            (r"(?-i)abc", None),
            (r"(?i-s)abc", None),
            (r"(?i)^\s*import\s+\w+", Some(("import", true))),
            (r"(?im)^needle$", Some(("needle", true))),
            (r"(?x) abc ", None),
        ] {
            assert_eq!(required_literal(pattern).as_ref().map(|(lit, fold)| (lit.as_str(), *fold)), want, "{pattern}");
        }
        assert!(required_literal("(").is_none());
        // 글자가 셋 이상이면 체 대신 · 체를 못 쓰는 정규식은 글자가 하나라도 · 짧은 글자로 체를 쓸 수 있으면 체
        for (pattern, need, whole) in [(r"import\s+\w+", true, false), (r"\w+Handler\b", true, false), (r"\w+\(", true, false), (r"if\s*\(.*\)", false, true), ("TODO|FIXME", false, true), (r"(?i)error\w*", true, false), (r"(?i)a\w+", false, true), (r"\w+", false, false), (r"(?m)^needle\w*$", true, false)] {
            let plan = Plan::new(pattern, false).unwrap();
            assert_eq!((plan.need.is_some(), plan.whole.is_some()), (need, whole), "{pattern}");
        }
        assert!(Plan::new("(", false).is_err());
        let root = temp("search-plans");
        let cache = Cache::new(&root, 1 << 20).unwrap();
        let first = cache.plan(r"foo\s+\w+", false).unwrap();
        assert!(Arc::ptr_eq(&first, &cache.plan(r"foo\s+\w+", false).unwrap()), "같은 물음의 방법을 다시 지었다");
        assert!(!Arc::ptr_eq(&first, &cache.plan("foo", true).unwrap()) && !Arc::ptr_eq(&cache.plan("foo", true).unwrap(), &cache.plan("foo", false).unwrap()), "글자 · 정규식이 섞였다");
        for n in 0..PLANS + 4 {
            cache.plan(&format!("p{n}"), true).unwrap();
        }
        assert_eq!(lock(&cache.plans).len(), PLANS);
        assert!(!Arc::ptr_eq(&first, &cache.plan(r"foo\s+\w+", false).unwrap()), "밀려난 방법이 남아 있다");
        assert!(cache.plan("(", false).is_err() && lock(&cache.plans).iter().all(|(k, _)| k != "R("), "틀린 정규식을 쥐었다");
        cache.clear();
        assert!(lock(&cache.plans).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 겹 부류 맨 앞의 `]` 도 글자다 — 필수 글자를 틀리게 뽑으면 맞는 줄이 빠진다(`[a[^]]]xyz` 는 `xyz` 가 필수이지 `]xyz` 가 아니다)
    #[test]
    fn nested_class_leading_bracket_is_a_char() {
        let lines = ["bxyz here", "plain", "]xyz tail", "qxyz", "axyz", "]]xyz"];
        for pattern in [r"[a[^]]]xyz", r"[a[]b]]xyz", r"[a-z&&[^]]]xyz", r"[b[^]]]xyz"] {
            let (lit, _) = required_literal(pattern).expect(pattern);
            let re = regex::bytes::Regex::new(pattern).unwrap();
            for line in lines {
                if re.is_match(line.as_bytes()) {
                    assert!(line.contains(lit.as_str()), "{pattern} / {line} / {lit}");
                }
            }
        }
    }

    /// 맞는 줄에는 반드시 required_literal 이 든다 — 줄 하나씩 모든 정규식에 대어 본다(틀리면 줄을 빠뜨린다)
    #[test]
    fn required_literal_is_in_every_matching_line() {
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = move |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let words = ["fn", "foo", "bar", "needle", "NEEDLE", "end", "a.b", "x", "xx", "12", "(", ")", "{", "}", "[", "]", "tag", "[tag]", "a", "b", "ab", "abb", "abc", "ac", "가나다", "é", " ", "\t", "\r", "\\", "+", "*", "()", "if", "import", "ERROR", "Error", "error", "\u{212a}", "\u{17f}", "ks", "KS", "I", "i", "\u{130}", "\u{131}", "straSSe", "STRAßE"];
        let lines: Vec<String> = (0..4000).map(|_| (0..next(7)).map(|_| words[next(words.len())]).collect::<Vec<_>>().join(if next(2) == 0 { "" } else { " " })).collect();
        let patterns = [
            r"import\s+\w+", r"\w+\.\w+\(\)", "TODO|FIXME", r"(?i)error\w*", "foo.*bar", r"(a|b)c", r"(?:ab)+x?", r"(?:ab)*x", r"\w+", r"x\r", r"(foo)+bar", "가나다\\s+x", r"(?m)^needle\w*$",
            r"ab*c", r"ab{2}c", r"ab+?c", r"ab{0,2}c", r"a?bc", r"[ab]xyz[^c]", r"[]a]k[[:alpha:]]long", r"[a[^]]]xyz", r"[a[]b]]xyz", r"[a-z&&[^]]]xyz", r"[b[^]]]xyz", r"\[tag\]\s*", r"\(\)", r"x+y*", r"(ab)?c", r"a(bc)*d", r"\bfn\s+\w+\(", r"\{\w+\}", r"(?s)a.b", r"(?x) abc ",
            r"(?i)error\w*", r"(?i)ks", r"(?i)k", r"(?i)s\w", r"(?i)i", r"(?i)strasse", r"(?i)ab", r"(?im)^needle$", r"(?i)a(?-i)b", r"ab(?i)c", r"(?i)^\s*import\s+\w+", r"(?i)\bfn\s+\w+", r"(?i)É", r"(?i)ǆ",
            r"a{2}", r"a{2,}b", r"(?:a|b)+c", r"\Aab", r"end\z", r"\*+", r"a\+b", r"\\a", r"é+x", r"(?u)가나", r"(?U)a+?b", r"x{1}y", r"\w+needle", r"needle\w+",
        ];
        for pattern in patterns {
            let re = regex::Regex::new(pattern).unwrap();
            let Some((need, fold)) = required_literal(pattern) else { continue };
            let need_re = regex::bytes::RegexBuilder::new(&regex::escape(&need)).case_insensitive(fold).build().unwrap();
            for line in &lines {
                // 줄을 가르는 길과 같이 줄 끝 `\r` 은 뗀다
                let line = line.strip_suffix('\r').unwrap_or(line);
                if re.is_match(line) {
                    assert!(need_re.is_match(line.as_bytes()), "{pattern} 의 {need:?}(접기 {fold}) 이 맞는 줄 {line:?} 에 없다");
                }
            }
        }
    }

    /// 여러 물음이 한꺼번에 와도(줄기 모음을 나눠 쓴다) 물음마다 혼자 물었을 때와 같은 답이다
    #[test]
    fn concurrent_searches_share_the_pool_and_keep_their_own_answers() {
        let root = temp("search-pool");
        let mut names = Vec::new();
        for i in 0..300 {
            let name = format!("f{i:03}.txt");
            std::fs::write(root.join(&name), format!("line one {i}\nneedle {} here\nfn zed_{}() {{}}\n", i % 7, i % 11)).unwrap();
            names.push(name);
        }
        std::thread::sleep(Duration::from_millis(250));
        let names = Arc::new(names);
        let cache = Arc::new(Cache::new(&root, 1 << 20).unwrap());
        let asks: Vec<(&str, bool)> = vec![("needle 3", true), ("zed_5", true), (r"fn\s+zed_\d+", false), (r"needle\s+\d", false), ("line one 29", true)];
        let shape = |f: &Found| (f.total, f.scanned, f.timed_out, f.hits.iter().map(|h| (h.file.clone(), h.line, h.text.clone())).collect::<Vec<_>>());
        let alone: Vec<_> = asks.iter().map(|(p, l)| shape(&search_with(&root, &names, p, *l, None, 0, 20, LIMIT, Some(&cache)).unwrap())).collect();
        std::thread::scope(|scope| {
            for t in 0..16 {
                let (root, names, cache, asks, alone) = (&root, &names, &cache, &asks, &alone);
                scope.spawn(move || {
                    for round in 0..40 {
                        let at = (t + round) % asks.len();
                        let got = search_with(root, names, asks[at].0, asks[at].1, None, 0, 20, LIMIT, Some(cache)).unwrap();
                        assert_eq!(shape(&got), alone[at], "{} 줄기 {t} 바퀴 {round}", asks[at].0);
                    }
                });
            }
        });
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 올바르지 않은 UTF-8 이 든 글 파일은 바꾼 글을 쥔다 — 쥔 것으로 찾아도 옛 길(물음마다 바꾸며 줄마다 보기)과 같은 답이어야 한다
    #[test]
    fn cached_lossy_text_gives_the_old_answers() {
        let root = temp("search-lossy-cache");
        let put = |f: &str, body: &[u8]| std::fs::write(root.join(f), body).unwrap();
        put("lossy.ai", b"%PDF-1.6\r%\xe2\xe3\xcf\xd3\r\n1 0 obj\r<</Metadata needle\r\nbad \xff needle\nlone\rcr needle\n\xc3");
        put("lossy_tail.txt", b"first needle\nsecond \xe2\x82");
        put("clean.txt", "k \u{fffd} needle\nplain\r\nneedle end\r\n".as_bytes());
        put("deep.dat", &[b"x".repeat(9000), b"\0 needle".to_vec()].concat()); // 앞머리에 NUL 이 없어 글로 친다
        let names: Vec<String> = ["clean.txt", "deep.dat", "lossy.ai", "lossy_tail.txt"].map(String::from).to_vec();
        std::thread::sleep(Duration::from_millis(250));
        let cache = Arc::new(Cache::new(&root, 1 << 20).unwrap());
        let tiny = Arc::new(Cache::new(&root, 8).unwrap());
        let named = Arc::new(names.clone());
        let shape = |f: &Found| (f.total, f.scanned, f.timed_out, f.hits.iter().map(|h| (h.file.clone(), h.line, h.text.clone())).collect::<Vec<_>>());
        for round in 0..3 {
            for (pattern, literal) in [("needle", true), ("\u{fffd}", true), ("bad", true), ("cr needle", true), ("%PDF", true), ("need.e\\b", false), ("^bad", false), ("needle$", false), ("\\w+\\u{fffd}", false), (".", false)] {
                for limit in [1, 100] {
                    let was = shape(&old::search(&root, &names, pattern, literal, None, 0, limit, LIMIT).unwrap());
                    for store in [None, Some(&cache), Some(&tiny)] {
                        let got = search_with(&root, &named, pattern, literal, None, 0, limit, LIMIT, store).unwrap();
                        assert_eq!(shape(&got), was, "{pattern:?} literal={literal} limit={limit} round={round} cached={}", store.is_some());
                    }
                }
            }
        }
        assert!(cache.bytes() > 100, "바꾼 글을 쥐지 않았다: {}", cache.bytes());
        assert!(tiny.bytes() <= 8);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 재기 틀(눈금) — 환경 변수 CODE_LANES_BENCH_ROOT 가 가리키는 저장소에서 훑기가 어디에 드는지 가른다. 평소에는 건너뛴다.
    /// `cargo test --release -p code-lanesd --ignored scan_cost -- --nocapture`
    #[test]
    #[ignore]
    fn scan_cost_split() {
        let Some(root) = std::env::var_os("CODE_LANES_BENCH_ROOT").map(std::path::PathBuf::from) else { return };
        let pattern = std::env::var("CODE_LANES_BENCH_PATTERN").unwrap_or_else(|_| "needle_not_there".into());
        let files = searchable(&root).unwrap();
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let med = |mut v: Vec<f64>| {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v[v.len() / 2]
        };
        let (mut total, mut whole) = (Vec::new(), Vec::new());
        for _ in 0..21 {
            let t = Instant::now();
            let found = search(&root, &files, &pattern, true, None, 0, 100, LIMIT).unwrap();
            total.push(ms(t.elapsed()));
            whole.push(found.scanned as f64);
        }
        // 파일 내용 기억을 쓴 훑기(8 줄기) — 처음 한 번 채운 뒤 · 기억에서 도장만 보는 값(한 줄기)
        let cache = Arc::new(Cache::new(&root, 256 << 20).unwrap());
        let shared = Arc::new(files.clone());
        for _ in 0..2 {
            search_with(&root, &shared, &pattern, true, None, 0, 100, LIMIT, Some(&cache)).unwrap();
        }
        let mut cached = Vec::new();
        for _ in 0..21 {
            let t = Instant::now();
            search_with(&root, &shared, &pattern, true, None, 0, 100, LIMIT, Some(&cache)).unwrap();
            cached.push(ms(t.elapsed()));
        }
        let mut probe_only = Vec::new();
        for _ in 0..9 {
            let t = Instant::now();
            let mut got = 0usize;
            for f in &files {
                got += usize::from(cache.probe(f).is_some());
            }
            probe_only.push(ms(t.elapsed()) + got as f64 * 0.0);
        }
        // 한 줄기로 읽기만(열기 + 읽기 + 닫기) · 읽은 것을 메모리에 쥐고 찾기만
        let mut buf = Vec::new();
        let (mut read_only, mut bytes, mut kept) = (Vec::new(), 0usize, Vec::new());
        for round in 0..9 {
            let t = Instant::now();
            for f in &files {
                if let Some(raw) = read(&root.join(f), &mut buf) {
                    if round == 0 {
                        bytes += raw.len();
                        kept.push(raw.to_vec());
                    }
                }
            }
            read_only.push(ms(t.elapsed()));
        }
        let find = Whole::new(&pattern, true).unwrap().find;
        let mut find_only = Vec::new();
        for _ in 0..9 {
            let t = Instant::now();
            let mut hits = 0;
            for raw in &kept {
                hits += usize::from(find.find(raw).is_some());
            }
            find_only.push(ms(t.elapsed()) + hits as f64 * 0.0);
        }
        // 8 줄기가 파일 이름만 집어 가기 · 줄기 8개 띄우고 합치기만
        let t = Instant::now();
        for _ in 0..100 {
            std::thread::scope(|scope| {
                let running: Vec<_> = (0..8).map(|_| scope.spawn(|| 0usize)).collect();
                for one in running {
                    let _ = one.join();
                }
            });
        }
        let spawn_join = ms(t.elapsed()) / 100.0;
        eprintln!(
            "files {} text {} bytes {:.1}MB(기억 {:.1}MB) | search(8 줄기) 가운데 {:.2}ms 범위 {:.2}..{:.2} | 기억 쓴 search 가운데 {:.2}ms 범위 {:.2}..{:.2} | 한 줄기 도장 보기만 {:.2}ms | 한 줄기 읽기만 {:.2}ms | 한 줄기 찾기만(메모리) {:.2}ms | 줄기 8개 띄우기+합치기 {:.3}ms",
            files.len(),
            med(whole),
            bytes as f64 / 1e6,
            cache.bytes() as f64 / 1e6,
            med(total.clone()),
            total.iter().cloned().fold(f64::MAX, f64::min),
            total.iter().cloned().fold(0.0, f64::max),
            med(cached.clone()),
            cached.iter().cloned().fold(f64::MAX, f64::min),
            cached.iter().cloned().fold(0.0, f64::max),
            med(probe_only),
            med(read_only),
            med(find_only),
            spawn_join
        );
    }
}
