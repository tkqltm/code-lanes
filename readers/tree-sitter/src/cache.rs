//! 파일별 사실 캐시 — 같은 내용의 파일이면 문법 읽기(파싱 + 질의 맞추기)를 건너뛰고 앞서 뽑아 둔 사실(정의 · 가져오기 · 부름)을 쓴다.
//!
//! 읽개 프로세스가 죽었다 다시 떠도(서버 다시 띄우기) · 지도 캐시를 지우고 다시 지어도 · 가지를 바꿔 옛 내용이 돌아와도 · 같은 내용을 가진 다른 작업 트리여도
//! 그 파일은 다시 읽지 않는다. 띄워 둔 읽개의 도장(serve.rs `Held`)은 한 프로세스 안에서만 산다 — 이것은 프로세스 밖에 남는다.
//!
//! 자리: 부르는 쪽(서버)이 준 폴더의 `facts.pack` 하나. 새 crate 없이 직접 짠 꼴이다.
//!
//! ```text
//! 머리 64바이트: "CMFACTS\0" · 꼴 번호(u32) · 질의 지문(u64) · 실행 파일 크기(u64) · 실행 파일 바뀐 시각 ns(u64) · 빈칸
//! 이어서 기록들(덧붙이기만): 기록 표시(u32) · 내용 해시(16) · 언어 번호(u16) · 갈래(u8) · 빈칸(u8) · 길이(u32) · 검사합(u32) · 본문(길이)
//! ```
//!
//! 열쇠 = 내용 해시 + 언어 번호 + HTML 갈래(정의 목록 읽기인가). 값 = 그 파일의 사실(`Facts.parts` · `errors`).
//! 머리의 꼴 번호 · 질의 지문(모든 언어의 lang.json · tags.scm · 문법 모양 · 차례) · 실행 파일 도장(크기 · 바뀐 시각)이 하나라도 다르면
//! 파일 전체를 조용히 버리고 새로 시작한다 — 읽는 코드(extract.rs 등)가 바뀐 판이 옛 사실을 쓰지 않게 하는 선이다(실행 파일 도장은 서버의 지도 캐시 열쇠와 같은 생각).
//! 기록이 깨졌거나(검사합 · 해독 실패) 읽을 수 없으면 그 파일은 적중이 아닌 것으로 보고 다시 읽는다. 어떤 실패도 읽기 결과를 바꾸지 않는다.
//!
//! 쓰기: 지은 사실은 모아 두었다가 `flush` 에서 한 번에 덧붙인다(O_APPEND — 읽개가 여럿 떠 있어도 기록이 섞이지 않는다). 머리를 새로 쓸 때와 비울 때는
//! 임시 파일에 쓰고 이름을 바꾼다. 윗선(`max_bytes`)을 넘으면 이번 프로세스가 쓴(적중 · 새로 지은) 기록과 최근 기록 순으로 윗선의 절반까지만 남긴다.

use crate::extract::{Arm, Call, Def, Facts, Import, Lazy, Part};
use crate::spec::{Kind, Spec};
use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

/// 꼴 번호 — 본문 해독이나 기록 짜임을 바꾸면 올린다
pub const FORMAT: u32 = 5;
/// 파일 이름
pub const FILE: &str = "facts.pack";
/// 기본 크기 윗선(바이트). CODE_LANES_TSREAD_CACHE_MB 로 바꾼다
pub const DEFAULT_MAX_BYTES: u64 = 512 << 20;

const MAGIC: &[u8; 8] = b"CMFACTS\0";
const HEADER: usize = 64;
const REC_MAGIC: u32 = u32::from_le_bytes(*b"FACT");
const REC_HEAD: usize = 32;
/// 모아 둔 기록이 이만큼 되면 읽는 도중에도 덧붙인다
const FLUSH_AT: usize = 8 << 20;
/// 한 기록 본문 윗선 — 이보다 큰 것은 쓰지도 읽지도 않는다(깨진 길이 방어)
const MAX_PAYLOAD: usize = 64 << 20;

/// 열쇠 — 내용 해시 · 언어 번호 · HTML 갈래
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    hash: u128,
    lang: u16,
    html: bool,
}

impl Key {
    /// 읽는 글 · 언어(specs 안 차례) · 정의 목록용 HTML 읽기인가
    pub fn new(src: &str, lang: usize, html: bool) -> Key {
        Key { hash: hash128(src.as_bytes()), lang: u16::try_from(lang).unwrap_or(u16::MAX), html }
    }
}

/// fxhash 꼴 두 줄(회전 · 곱하기)을 8바이트씩 한 번에 돌리고, 끝에 섞기(murmur3 fmix64)를 한다. 길이도 섞는다.
/// 암호용이 아니다 — 같은 내용을 같은 열쇠로 묶는 데만 쓴다. 두 줄이 서로 다른 곱하기 · 회전을 써서 한쪽이 겹쳐도 다른 쪽이 가른다.
pub fn hash128(bytes: &[u8]) -> u128 {
    const K1: u64 = 0x517c_c1b7_2722_0a95;
    const K2: u64 = 0x9e37_79b9_7f4a_7c15;
    let n = bytes.len() as u64;
    let (mut a, mut b) = (n ^ 0x243f_6a88_85a3_08d3, n.rotate_left(32) ^ 0x1319_8a2e_0370_7344);
    let mut chunks = bytes.chunks_exact(8);
    for c in &mut chunks {
        let w = u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        a = (a.rotate_left(5) ^ w).wrapping_mul(K1);
        b = (b.rotate_left(9) ^ w).wrapping_mul(K2);
    }
    let rest = chunks.remainder();
    if !rest.is_empty() {
        let mut tail = [0u8; 8];
        tail[..rest.len()].copy_from_slice(rest);
        let w = u64::from_le_bytes(tail);
        a = (a.rotate_left(5) ^ w).wrapping_mul(K1);
        b = (b.rotate_left(9) ^ w).wrapping_mul(K2);
    }
    let fmix = |mut h: u64| {
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 33)
    };
    (u128::from(fmix(a ^ b.rotate_left(17))) << 64) | u128::from(fmix(b ^ a.rotate_left(31)))
}

/// 본문 검사합(깨짐을 알아채는 데만 — 해시 한 줄)
fn sum32(bytes: &[u8]) -> u32 {
    let h = hash128(bytes);
    (h as u32) ^ ((h >> 32) as u32) ^ ((h >> 64) as u32) ^ ((h >> 96) as u32)
}

/// 이 질의 모음(차례 · lang.json · tags.scm · 문법 모양)의 지문 — --queries 로 질의를 바꾸면 달라진다
pub fn specs_print(specs: &[Spec]) -> u64 {
    let mut h: u128 = u128::from(FORMAT);
    for s in specs {
        h = hash128(&[h.to_le_bytes().as_slice(), &s.print.to_le_bytes()].concat());
    }
    (h as u64) ^ ((h >> 64) as u64)
}

/// 실행 파일 도장(크기 · 바뀐 시각 ns) — 읽는 코드가 바뀐 판을 가린다. 못 읽으면 (0, 0)
fn exe_stamp() -> (u64, u64) {
    std::fs::metadata("/proc/self/exe").map_or((0, 0), |m| (m.len(), u64::try_from(m.mtime()).unwrap_or(0).wrapping_mul(1_000_000_000).wrapping_add(m.mtime_nsec() as u64)))
}

fn header_bytes(print: u64, exe: (u64, u64)) -> [u8; HEADER] {
    let mut h = [0u8; HEADER];
    h[..8].copy_from_slice(MAGIC);
    h[8..12].copy_from_slice(&FORMAT.to_le_bytes());
    h[16..24].copy_from_slice(&print.to_le_bytes());
    h[24..32].copy_from_slice(&exe.0.to_le_bytes());
    h[32..40].copy_from_slice(&exe.1.to_le_bytes());
    h
}

/// 쓰기를 기다리는 기록들
#[derive(Default)]
struct Pending {
    buf: Vec<u8>,
    keys: HashSet<Key>,
}

/// 기록 하나의 자리
#[derive(Clone, Copy)]
struct Slot {
    off: u64,
    len: u32,
    sum: u32,
}

/// 읽는 동안 센 것
#[derive(Default)]
pub struct Counts {
    pub hits: AtomicU64,
    pub misses: AtomicU64,
    pub bad: AtomicU64,
    pub stored: AtomicU64,
}

pub struct FactCache {
    dir: PathBuf,
    /// 열 때 훑은 파일 — 자리(slots)가 이 파일의 것이라 읽기는 늘 여기서 한다
    file: File,
    /// 덧붙일 파일 — 지금 이름의 파일(out). None = 지워졌거나 다른 판의 것이라 쓰지 않는다
    out: Mutex<Option<File>>,
    print: u64,
    exe: (u64, u64),
    max_bytes: u64,
    index: HashMap<Key, u32>,
    slots: Vec<Slot>,
    keys: Vec<Key>,
    touched: Vec<AtomicBool>,
    pending: Mutex<Pending>,
    pub counts: Counts,
    /// 여는 길에서 있었던 일(버린 까닭 · 깨진 꼬리) — 알릴 때 쓴다
    pub note: Option<String>,
}

impl FactCache {
    /// dir 의 `facts.pack` 을 연다. 폴더를 못 만들거나 파일을 못 열면 None(캐시 없이 읽는다). 머리가 맞지 않으면 새로 시작한다.
    /// 파일이 윗선을 넘었거나 꼬리가 깨졌으면 여기서 다시 쓴다(쓰지 않은 파일은 최근 기록 순으로 윗선의 절반까지).
    pub fn open(dir: &Path, specs: &[Spec], max_bytes: u64) -> Option<FactCache> {
        std::fs::create_dir_all(dir).ok()?;
        let (print, exe) = (specs_print(specs), exe_stamp());
        let path = dir.join(FILE);
        let want = header_bytes(print, exe);
        let mut note = None;
        let mut file = open_rw(&path);
        let mut head_ok = false;
        if let Some(f) = &file {
            let mut got = [0u8; HEADER];
            head_ok = f.read_exact_at(&mut got, 0).is_ok() && got == want;
            if !head_ok && f.metadata().is_ok_and(|m| m.len() > 0) {
                note = Some("머리가 다르다(꼴 · 질의 · 읽개 판이 바뀜) — 버리고 새로 시작".to_string());
            }
        }
        if !head_ok {
            file = fresh(dir, &path, &want).then(|| open_rw(&path)).flatten();
        }
        let mut file = file?;
        let mut len = file.metadata().ok()?.len();
        let mut valid_end = scan(&file, len, |_, _| {});
        if valid_end < len || len > max_bytes {
            if valid_end < len {
                note = Some(format!("꼬리가 깨졌다({valid_end}바이트째부터) — 읽을 수 있는 앞부분만 남기고 다시 쓴다"));
            }
            if rewrite(dir, print, exe, if len > max_bytes { max_bytes / 2 } else { u64::MAX }, &HashSet::new()) {
                file = open_rw(&path)?;
                len = file.metadata().ok()?.len();
                valid_end = scan(&file, len, |_, _| {});
            }
        }
        let (mut index, mut slots, mut keys) = (HashMap::new(), Vec::new(), Vec::new());
        scan(&file, valid_end, |key, slot| {
            let id = u32::try_from(slots.len()).unwrap_or(u32::MAX);
            slots.push(slot);
            keys.push(key);
            index.insert(key, id);
        });
        let touched = (0..slots.len()).map(|_| AtomicBool::new(false)).collect();
        let out = Mutex::new(file.try_clone().ok());
        Some(FactCache { dir: dir.to_path_buf(), file, out, print, exe, max_bytes, index, slots, keys, touched, pending: Mutex::default(), counts: Counts::default(), note })
    }

    /// 적중이면 그 파일의 사실. 없거나 깨졌으면 None(다시 읽는다)
    pub fn get(&self, key: &Key) -> Option<Facts> {
        let Some(&id) = self.index.get(key) else {
            self.counts.misses.fetch_add(1, Ordering::Relaxed);
            return None;
        };
        let slot = self.slots[id as usize];
        let got = thread_local_buf(|buf| {
            buf.resize(slot.len as usize, 0);
            self.file.read_exact_at(buf, slot.off + REC_HEAD as u64).ok()?;
            (sum32(buf) == slot.sum).then(|| decode(buf)).flatten()
        });
        match got {
            Some(f) => {
                self.touched[id as usize].store(true, Ordering::Relaxed);
                self.counts.hits.fetch_add(1, Ordering::Relaxed);
                Some(f)
            }
            None => {
                self.counts.bad.fetch_add(1, Ordering::Relaxed);
                self.counts.misses.fetch_add(1, Ordering::Relaxed);
                None
            }
        }
    }

    /// 새로 읽은 사실을 맡긴다(쓰기는 flush). 사실에 읽을 수 없는 칸이 있으면(건너뜀 표시 · 매니페스트 …) 맡지 않는다
    pub fn put(&self, key: Key, facts: &Facts) {
        let full = thread_local_buf(|buf| {
            if !encode(facts, buf) || buf.len() > MAX_PAYLOAD {
                return None;
            }
            let Ok(mut p) = self.pending.lock() else { return None };
            if !p.keys.insert(key) {
                return None;
            }
            p.buf.reserve(REC_HEAD + buf.len());
            p.buf.extend_from_slice(&REC_MAGIC.to_le_bytes());
            p.buf.extend_from_slice(&key.hash.to_le_bytes());
            p.buf.extend_from_slice(&key.lang.to_le_bytes());
            p.buf.extend_from_slice(&[u8::from(key.html), 0]);
            p.buf.extend_from_slice(&(buf.len() as u32).to_le_bytes());
            p.buf.extend_from_slice(&sum32(buf).to_le_bytes());
            p.buf.extend_from_slice(buf);
            self.counts.stored.fetch_add(1, Ordering::Relaxed);
            Some((p.buf.len() >= FLUSH_AT).then(|| std::mem::take(&mut p.buf))).flatten()
        });
        if let Some(buf) = full {
            self.append(&buf);
        }
    }

    /// 모아 둔 기록을 파일에 덧붙인다. 실패는 조용히(캐시일 뿐)
    pub fn flush(&self) {
        let buf = self.pending.lock().map(|mut p| std::mem::take(&mut p.buf)).unwrap_or_default();
        if !buf.is_empty() {
            self.append(&buf);
        }
    }

    fn append(&self, buf: &[u8]) {
        self.with_out(|mut f| f.write_all(buf).ok());
    }

    /// 지금 이름의 파일로 do_it 을 한다. 다른 프로세스가 비우거나 새로 시작하며 파일을 바꾸면(이름 바꾸기) 쥔 손잡이는 이름 없는 옛 파일이라 거기 쓴 것은 사라진다 —
    /// 쓸 때마다 같은 파일인지 보고, 아니면 다시 연다. 머리가 다른 판의 것이면 쓰지 않는다(그 판이 우리 기록을 제 것으로 읽는다).
    fn with_out<T>(&self, do_it: impl FnOnce(&File) -> Option<T>) -> Option<T> {
        let path = self.dir.join(FILE);
        let mut out = self.out.lock().ok()?;
        let now = std::fs::metadata(&path).ok().map(|m| (m.dev(), m.ino()));
        if now.is_none() || out.as_ref().and_then(|f| f.metadata().ok()).map(|m| (m.dev(), m.ino())) != now {
            let mut head = [0u8; HEADER];
            *out = open_rw(&path).filter(|f| f.read_exact_at(&mut head, 0).is_ok() && head == header_bytes(self.print, self.exe));
        }
        do_it(out.as_ref()?)
    }

    /// 파일 크기(바이트). 못 알거나 우리 파일이 아니면 0
    pub fn size(&self) -> u64 {
        self.with_out(|f| f.metadata().ok()).map_or(0, |m| m.len())
    }

    /// 처음 열 때 읽어 들인 기록 수
    pub fn entries(&self) -> usize {
        self.slots.len()
    }

    /// 지금까지 센 것을 한 줄로(덧붙이기를 마친 뒤의 파일 크기까지)
    pub fn stats_line(&self) -> String {
        self.flush();
        let c = &self.counts;
        format!("cache\thit {}\tmiss {}\tstored {}\tbad {}\tentries {}\tbytes {}", c.hits.load(Ordering::Relaxed), c.misses.load(Ordering::Relaxed), c.stored.load(Ordering::Relaxed), c.bad.load(Ordering::Relaxed), self.entries(), self.size())
    }
}

/// 지금 파일의 읽을 수 있는 기록을 훑어 새 파일로 다시 쓰고 이름을 바꾼다. 같은 열쇠는 나중 것이 이긴다. 합이 budget 을 넘지 않게 —
/// keep 의 기록을 먼저(모두), 그다음 최근 기록부터. 이미 다른 프로세스가 비우는 중이면(잠금) 건너뛴다. 바꿨으면 true
fn rewrite(dir: &Path, print: u64, exe: (u64, u64), budget: u64, keep: &HashSet<Key>) -> bool {
    let Some(_lock) = Lock::try_new(dir) else { return false };
    let path = dir.join(FILE);
    let Some(old) = open_rw(&path) else { return false };
    let Ok(len) = old.metadata().map(|m| m.len()) else { return false };
    let mut recs: Vec<(Key, Slot)> = Vec::new();
    scan(&old, len, |k, s| recs.push((k, s)));
    let mut last: HashMap<Key, usize> = HashMap::new();
    for (i, (k, _)) in recs.iter().enumerate() {
        last.insert(*k, i);
    }
    let live = |i: &usize| last[&recs[*i].0] == *i;
    let mut order: Vec<usize> = (0..recs.len()).filter(|i| live(i) && keep.contains(&recs[*i].0)).collect();
    order.extend((0..recs.len()).rev().filter(|i| live(i) && !keep.contains(&recs[*i].0)));
    let (mut total, mut chosen) = (HEADER as u64, Vec::new());
    for i in order {
        let size = REC_HEAD as u64 + u64::from(recs[i].1.len);
        if total.saturating_add(size) > budget && !keep.contains(&recs[i].0) {
            continue;
        }
        total += size;
        chosen.push(i);
    }
    chosen.sort_unstable();
    let tmp = dir.join(format!("{FILE}.tmp.{}", std::process::id()));
    let wrote = (|| -> std::io::Result<()> {
        let mut out = std::io::BufWriter::with_capacity(1 << 20, OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?);
        out.write_all(&header_bytes(print, exe))?;
        let mut buf = Vec::new();
        for i in chosen {
            let (_, s) = recs[i];
            buf.resize(REC_HEAD + s.len as usize, 0);
            old.read_exact_at(&mut buf, s.off)?;
            out.write_all(&buf)?;
        }
        out.flush()
    })();
    if wrote.is_ok() && std::fs::rename(&tmp, &path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

impl Drop for FactCache {
    /// 끝낼 때: 모아 둔 것을 덧붙이고, 윗선을 넘었으면 이번에 쓴 기록(적중 · 새로 지은 것)을 먼저 남기고 비운다
    fn drop(&mut self) {
        self.flush();
        if self.size() > self.max_bytes {
            let mut keep: HashSet<Key> = self.touched.iter().enumerate().filter(|(_, t)| t.load(Ordering::Relaxed)).map(|(i, _)| self.keys[i]).collect();
            if let Ok(p) = self.pending.lock() {
                keep.extend(p.keys.iter().copied());
            }
            rewrite(&self.dir, self.print, self.exe, self.max_bytes / 2, &keep);
        }
    }
}

/// 열기(읽기 · 덧붙이기). 없으면 None
fn open_rw(path: &Path) -> Option<File> {
    OpenOptions::new().read(true).append(true).open(path).ok()
}

/// 머리만 있는 새 파일을 임시로 써서 이름을 바꾼다
fn fresh(dir: &Path, path: &Path, head: &[u8; HEADER]) -> bool {
    let tmp = dir.join(format!("{FILE}.tmp.{}", std::process::id()));
    let ok = std::fs::write(&tmp, head).is_ok() && std::fs::rename(&tmp, path).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

/// 폴더 잠금 — 비우기를 둘이 한꺼번에 하지 않게(기다리지 않고 못 잡으면 건너뛴다)
struct Lock {
    _file: File,
}

impl Lock {
    fn try_new(dir: &Path) -> Option<Lock> {
        use std::os::unix::io::AsRawFd;
        let f = OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(dir.join("facts.lock")).ok()?;
        // SAFETY: 열린 손잡이에 권고 잠금을 건다
        (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(Lock { _file: f })
    }
}

/// 기록 머리들을 훑어 (열쇠, 자리)를 낸다. 처음 깨진 곳(표시 · 길이가 안 맞는 곳)에서 멈추고 읽은 끝 자리를 돌려준다
fn scan(f: &File, len: u64, mut each: impl FnMut(Key, Slot)) -> u64 {
    let mut off = HEADER as u64;
    let mut head = [0u8; REC_HEAD];
    while off + REC_HEAD as u64 <= len {
        if f.read_exact_at(&mut head, off).is_err() || u32::from_le_bytes([head[0], head[1], head[2], head[3]]) != REC_MAGIC {
            break;
        }
        let hash = u128::from_le_bytes(head[4..20].try_into().unwrap_or([0; 16]));
        let lang = u16::from_le_bytes([head[20], head[21]]);
        let html = head[22] != 0;
        let plen = u32::from_le_bytes([head[24], head[25], head[26], head[27]]);
        let sum = u32::from_le_bytes([head[28], head[29], head[30], head[31]]);
        if plen as usize > MAX_PAYLOAD || off + REC_HEAD as u64 + u64::from(plen) > len {
            break;
        }
        each(Key { hash, lang, html }, Slot { off, len: plen, sum });
        off += REC_HEAD as u64 + u64::from(plen);
    }
    off.min(len)
}

fn thread_local_buf<T>(f: impl FnOnce(&mut Vec<u8>) -> T) -> T {
    thread_local! {
        static BUF: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    BUF.with(|b| {
        let mut b = b.borrow_mut();
        b.clear();
        let out = f(&mut b);
        if b.capacity() > (4 << 20) {
            *b = Vec::new();
        }
        out
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// 본문 — 글 모음(문자열 표) + 짜임. 짜임의 모든 칸은 구조체를 `..` 없이 풀어 쓴다: 칸을 더하면 여기가 컴파일되지 않아 빠뜨릴 수 없다.

fn kind_code(k: Kind) -> u8 {
    match k {
        Kind::Function => 0,
        Kind::Method => 1,
        Kind::Class => 2,
        Kind::Interface => 3,
        Kind::Module => 4,
        Kind::Type => 5,
        Kind::Macro => 6,
        Kind::Const => 7,
        Kind::Proto => 8,
        Kind::Element => 9,
        Kind::Value => 10,
        Kind::Alias => 11,
        Kind::Held => 12,
    }
}

fn kind_of(c: u8) -> Option<Kind> {
    Some(match c {
        0 => Kind::Function,
        1 => Kind::Method,
        2 => Kind::Class,
        3 => Kind::Interface,
        4 => Kind::Module,
        5 => Kind::Type,
        6 => Kind::Macro,
        7 => Kind::Const,
        8 => Kind::Proto,
        9 => Kind::Element,
        10 => Kind::Value,
        11 => Kind::Alias,
        12 => Kind::Held,
        _ => return None,
    })
}

struct Enc<'f> {
    body: Vec<u8>,
    table: Vec<&'f str>,
    at: HashMap<&'f str, u32>,
}

impl<'f> Enc<'f> {
    fn u(&mut self, mut v: u64) {
        while v >= 0x80 {
            self.body.push((v as u8) | 0x80);
            v >>= 7;
        }
        self.body.push(v as u8);
    }

    fn s(&mut self, x: &'f str) {
        let n = u32::try_from(self.table.len()).unwrap_or(u32::MAX);
        let id = *self.at.entry(x).or_insert_with(|| {
            self.table.push(x);
            n
        });
        self.u(u64::from(id));
    }

    /// 있으면 글 번호 + 1, 없으면 0
    fn os(&mut self, x: &'f Option<String>) {
        match x {
            Some(x) => {
                let n = u32::try_from(self.table.len()).unwrap_or(u32::MAX);
                let id = *self.at.entry(x.as_str()).or_insert_with(|| {
                    self.table.push(x.as_str());
                    n
                });
                self.u(u64::from(id) + 1);
            }
            None => self.u(0),
        }
    }

    fn strs(&mut self, xs: &'f [String]) {
        self.u(xs.len() as u64);
        for x in xs {
            self.s(x);
        }
    }

    fn def(&mut self, d: &'f Def) {
        let Def { name, kind, line, end, container, bases, top, arity, broken, layout, data, renaming, ret, bases_full, single, twin, listed } = d;
        self.s(name);
        self.body.push(kind_code(*kind));
        self.u(u64::from(*line));
        self.u(u64::from(*end));
        self.s(container);
        self.strs(bases);
        let flags = u64::from(*top) | u64::from(*broken) << 1 | u64::from(*data) << 2 | u64::from(*single) << 3 | u64::from(*twin) << 4 | u64::from(*listed) << 5 | u64::from(arity.is_some()) << 6;
        self.u(flags);
        if let Some((lo, hi)) = arity {
            self.u(u64::from(*lo));
            self.u(u64::from(*hi));
        }
        self.u(layout.len() as u64);
        for (n, b) in layout {
            self.s(n);
            self.body.push(u8::from(*b));
        }
        self.os(renaming);
        self.os(ret);
        self.strs(bases_full);
    }

    fn call(&mut self, c: &'f Call) {
        let Call { name, recv, line, new, owner, value, member, typed, called, local, arity, broken, caller, not_a_call, eager, unsure, twin, recv_call, made, body, inst, typed_only } = c;
        self.s(name);
        self.u(u64::from(*line));
        let bits = [*new, *value, *member, *typed, *called, *local, *broken, *not_a_call, *eager, *unsure, *twin, *body, *inst, *typed_only, recv.is_some(), owner.is_some(), arity.is_some(), caller.is_some(), recv_call.is_some(), made.is_some()];
        self.u(bits.iter().enumerate().fold(0u64, |a, (i, b)| a | u64::from(*b) << i));
        if let Some(x) = recv {
            self.s(x);
        }
        if let Some(x) = owner {
            self.s(x);
        }
        if let Some(x) = arity {
            self.u(u64::from(*x));
        }
        if let Some(x) = caller {
            self.u(u64::from(*x));
        }
        if let Some(x) = recv_call {
            self.u(u64::from(*x));
        }
        if let Some(x) = made {
            self.s(x);
        }
    }

    fn import(&mut self, i: &'f Import) {
        let Import { line, path, module, alias, items, renamed, export, tail, lazy, arm, types } = i;
        self.u(u64::from(*line));
        self.os(path);
        self.os(module);
        self.os(alias);
        self.strs(items);
        self.u(renamed.len() as u64);
        for (a, b) in renamed {
            self.s(a);
            self.s(b);
        }
        let lazy = match lazy {
            Lazy::No => 0u64,
            Lazy::Cond => 1,
            Lazy::Body => 2,
        };
        let arm = match arm {
            Arm::Always => 0u64,
            Arm::Branch => 1,
            Arm::Except => 2,
        };
        self.u(u64::from(*export) | u64::from(*tail) << 1 | lazy << 2 | arm << 4 | u64::from(*types) << 6);
    }

    fn part(&mut self, p: &'f Part) {
        let Part { lang, defs, calls, imports, package, package_text, bind, vars, fields, file_class, rebinds, narrowed, listed_defs } = p;
        self.u(*lang as u64);
        self.u(defs.len() as u64);
        for d in defs {
            self.def(d);
        }
        self.u(calls.len() as u64);
        for c in calls {
            self.call(c);
        }
        self.u(imports.len() as u64);
        for i in imports {
            self.import(i);
        }
        self.os(package);
        self.body.push(u8::from(*package_text));
        self.os(bind);
        self.u(vars.len() as u64);
        for (a, b) in vars {
            self.s(a);
            self.s(b);
        }
        self.u(fields.len() as u64);
        for (a, b, c) in fields {
            self.s(a);
            self.s(b);
            self.s(c);
        }
        self.os(file_class);
        self.u(rebinds.len() as u64);
        for (n, line, b) in rebinds {
            self.s(n);
            self.u(u64::from(*line));
            self.body.push(u8::from(*b));
        }
        self.u(narrowed.len() as u64);
        for (at, to) in narrowed {
            self.u(u64::from(*at));
            self.u(to.len() as u64);
            for t in to {
                self.u(u64::from(*t));
            }
        }
        self.u(listed_defs.len() as u64);
        for d in listed_defs {
            self.def(d);
        }
    }
}

/// 사실 → 본문. 맡을 수 없는 사실(건너뜀 · 매니페스트 · GWT · 별칭 · 경로만)이면 false
fn encode(facts: &Facts, out: &mut Vec<u8>) -> bool {
    let Facts { parts, errors, manifest, gwt, alias, skipped, path_only, unread } = facts;
    if manifest.is_some() || gwt.is_some() || alias.is_some() || skipped.is_some() || *path_only || *unread {
        return false;
    }
    let mut e = Enc { body: Vec::with_capacity(4096), table: Vec::new(), at: HashMap::new() };
    e.u(*errors as u64);
    e.u(parts.len() as u64);
    for p in parts {
        e.part(p);
    }
    out.clear();
    let put = |out: &mut Vec<u8>, mut v: u64| {
        while v >= 0x80 {
            out.push((v as u8) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
    };
    put(out, e.table.len() as u64);
    for t in &e.table {
        put(out, t.len() as u64);
        out.extend_from_slice(t.as_bytes());
    }
    out.extend_from_slice(&e.body);
    true
}

struct Dec<'b> {
    b: &'b [u8],
    pos: usize,
    table: Vec<&'b str>,
}

impl<'b> Dec<'b> {
    fn u(&mut self) -> Option<u64> {
        let (mut v, mut shift) = (0u64, 0u32);
        loop {
            let byte = *self.b.get(self.pos)?;
            self.pos += 1;
            v |= u64::from(byte & 0x7f).checked_shl(shift)?;
            if byte & 0x80 == 0 {
                return Some(v);
            }
            shift += 7;
            if shift > 63 {
                return None;
            }
        }
    }

    fn u32(&mut self) -> Option<u32> {
        u32::try_from(self.u()?).ok()
    }

    fn byte(&mut self) -> Option<u8> {
        let v = *self.b.get(self.pos)?;
        self.pos += 1;
        Some(v)
    }

    /// 앞으로 n 개를 담을 자리를 잡되, 남은 바이트보다 많이는 잡지 않는다(깨진 수 방어 — 항목 하나는 적어도 한 바이트)
    fn count(&mut self) -> Option<usize> {
        let n = usize::try_from(self.u()?).ok()?;
        (n <= self.b.len() - self.pos).then_some(n)
    }

    fn s(&mut self) -> Option<String> {
        let id = usize::try_from(self.u()?).ok()?;
        self.table.get(id).map(|s| (*s).to_string())
    }

    fn os(&mut self) -> Option<Option<String>> {
        match self.u()? {
            0 => Some(None),
            n => self.table.get(usize::try_from(n - 1).ok()?).map(|s| Some((*s).to_string())),
        }
    }

    fn strs(&mut self) -> Option<Vec<String>> {
        let n = self.count()?;
        let mut v = Vec::with_capacity(n);
        for _ in 0..n {
            v.push(self.s()?);
        }
        Some(v)
    }

    fn def(&mut self) -> Option<Def> {
        let name = self.s()?;
        let kind = kind_of(self.byte()?)?;
        let (line, end) = (self.u32()?, self.u32()?);
        let container = self.s()?;
        let bases = self.strs()?;
        let flags = self.u()?;
        let arity = if flags & 1 << 6 != 0 { Some((u16::try_from(self.u()?).ok()?, u16::try_from(self.u()?).ok()?)) } else { None };
        let n = self.count()?;
        let mut layout = Vec::with_capacity(n);
        for _ in 0..n {
            layout.push((self.s()?, self.byte()? != 0));
        }
        let (renaming, ret) = (self.os()?, self.os()?);
        let bases_full = self.strs()?;
        Some(Def { name, kind, line, end, container, bases, top: flags & 1 != 0, arity, broken: flags & 2 != 0, layout, data: flags & 4 != 0, renaming, ret, bases_full, single: flags & 8 != 0, twin: flags & 16 != 0, listed: flags & 32 != 0 })
    }

    fn call(&mut self) -> Option<Call> {
        let name = self.s()?;
        let line = self.u32()?;
        let bits = self.u()?;
        let on = |i: usize| bits & 1 << i != 0;
        let recv = if on(14) { Some(self.s()?) } else { None };
        let owner = if on(15) { Some(self.s()?) } else { None };
        let arity = if on(16) { Some(u16::try_from(self.u()?).ok()?) } else { None };
        let caller = if on(17) { Some(self.u32()?) } else { None };
        let recv_call = if on(18) { Some(self.u32()?) } else { None };
        let made = if on(19) { Some(self.s()?) } else { None };
        Some(Call { name, recv, line, new: on(0), owner, value: on(1), member: on(2), typed: on(3), called: on(4), local: on(5), arity, broken: on(6), caller, not_a_call: on(7), eager: on(8), unsure: on(9), twin: on(10), recv_call, made, body: on(11), inst: on(12), typed_only: on(13) })
    }

    fn import(&mut self) -> Option<Import> {
        let line = self.u32()?;
        let (path, module, alias) = (self.os()?, self.os()?, self.os()?);
        let items = self.strs()?;
        let n = self.count()?;
        let mut renamed = Vec::with_capacity(n);
        for _ in 0..n {
            renamed.push((self.s()?, self.s()?));
        }
        let bits = self.u()?;
        let lazy = match bits >> 2 & 3 {
            0 => Lazy::No,
            1 => Lazy::Cond,
            2 => Lazy::Body,
            _ => return None,
        };
        let arm = match bits >> 4 & 3 {
            0 => Arm::Always,
            1 => Arm::Branch,
            2 => Arm::Except,
            _ => return None,
        };
        Some(Import { line, path, module, alias, items, renamed, export: bits & 1 != 0, tail: bits & 2 != 0, lazy, arm, types: bits & 64 != 0 })
    }

    fn part(&mut self) -> Option<Part> {
        let lang = usize::try_from(self.u()?).ok()?;
        let n = self.count()?;
        let mut defs = Vec::with_capacity(n);
        for _ in 0..n {
            defs.push(self.def()?);
        }
        let n = self.count()?;
        let mut calls = Vec::with_capacity(n);
        for _ in 0..n {
            calls.push(self.call()?);
        }
        let n = self.count()?;
        let mut imports = Vec::with_capacity(n);
        for _ in 0..n {
            imports.push(self.import()?);
        }
        let (package, package_text, bind) = (self.os()?, self.byte()? != 0, self.os()?);
        let n = self.count()?;
        let mut vars = Vec::with_capacity(n);
        for _ in 0..n {
            vars.push((self.s()?, self.s()?));
        }
        let n = self.count()?;
        let mut fields = Vec::with_capacity(n);
        for _ in 0..n {
            fields.push((self.s()?, self.s()?, self.s()?));
        }
        let file_class = self.os()?;
        let n = self.count()?;
        let mut rebinds = Vec::with_capacity(n);
        for _ in 0..n {
            rebinds.push((self.s()?, self.u32()?, self.byte()? != 0));
        }
        let n = self.count()?;
        let mut narrowed = Vec::with_capacity(n);
        for _ in 0..n {
            let at = self.u32()?;
            let m = self.count()?;
            let mut to = Vec::with_capacity(m);
            for _ in 0..m {
                to.push(self.u32()?);
            }
            narrowed.push((at, to));
        }
        let n = self.count()?;
        let mut listed_defs = Vec::with_capacity(n);
        for _ in 0..n {
            listed_defs.push(self.def()?);
        }
        Some(Part { lang, defs, calls, imports, package, package_text, bind, vars, fields, file_class, rebinds, narrowed, listed_defs })
    }
}

/// 본문 → 사실. 어디라도 맞지 않으면 None
fn decode(b: &[u8]) -> Option<Facts> {
    let mut d = Dec { b, pos: 0, table: Vec::new() };
    let n = d.count()?;
    let mut table = Vec::with_capacity(n);
    for _ in 0..n {
        let len = usize::try_from(d.u()?).ok()?;
        let s = b.get(d.pos..d.pos.checked_add(len)?)?;
        table.push(std::str::from_utf8(s).ok()?);
        d.pos += len;
    }
    d.table = table;
    let errors = usize::try_from(d.u()?).ok()?;
    let n = d.count()?;
    let mut parts = Vec::with_capacity(n);
    for _ in 0..n {
        parts.push(d.part()?);
    }
    (d.pos == b.len()).then_some(Facts { parts, errors, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::{self, Worker};
    use crate::{fixture, read, spec};

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("code-lanes-tsread-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 모든 언어의 시험 자료(fixture.txt)를 읽어 낸 사실이 본문으로 쓰고 읽어도 한 칸도 안 달라진다
    #[test]
    fn every_fixture_file_round_trips_through_the_body() {
        let specs = spec::load(None).unwrap();
        let mut w = Worker::default();
        let (mut files, mut calls) = (0, 0);
        for s in &specs {
            for (path, src) in fixture::parse(&s.fixture).0 {
                let Some(l) = spec::pick(&specs, &path, read::head(&src)) else { continue };
                let Ok(facts) = extract::extract(&mut w, &specs, l, &src, 0, 0) else { continue };
                let mut body = Vec::new();
                assert!(encode(&facts, &mut body), "{path}");
                let back = decode(&body).unwrap_or_else(|| panic!("{path}: 해독 실패"));
                assert_eq!(format!("{facts:?}"), format!("{back:?}"), "{} {path}", s.id);
                files += 1;
                calls += facts.parts.iter().map(|p| p.calls.len()).sum::<usize>();
            }
        }
        assert!(files > 300 && calls > 1000, "시험 자료가 너무 적다: 파일 {files} 부름 {calls}");
    }

    #[test]
    fn a_truncated_or_flipped_body_is_refused_not_misread() {
        let specs = spec::load(None).unwrap();
        let src = "package a\nimport \"x\"\nfunc f() { g(1) }\nfunc g(a int) {}\n";
        let l = spec::pick(&specs, "a.go", src).unwrap();
        let facts = extract::extract(&mut Worker::default(), &specs, l, src, 0, 0).unwrap();
        let mut body = Vec::new();
        assert!(encode(&facts, &mut body));
        assert!(decode(&body).is_some());
        for cut in 0..body.len() {
            // 어떤 앞부분도 통과하지 못한다(끝까지 읽고 정확히 끝나야 맞다)
            assert!(decode(&body[..cut]).is_none(), "{cut}/{}", body.len());
        }
        // 글 수 칸이 몹시 큰 수 — 자리를 잡으려 들지 않고 거절한다
        assert!(decode(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f, 1, 2, 3]).is_none());
        // 끝에 남는 바이트가 있으면 거절한다
        let mut long = body.clone();
        long.push(0);
        assert!(decode(&long).is_none());
    }

    #[test]
    fn hash_tells_near_inputs_apart() {
        let mut seen = HashSet::new();
        for n in 0..2000usize {
            assert!(seen.insert(hash128(format!("fn f{n}() {{}}\n").as_bytes())));
        }
        assert_ne!(hash128(b""), hash128(b"\0"));
        assert_ne!(hash128(b"abcdefgh"), hash128(b"abcdefgh\0"));
        assert_ne!(hash128(b"abcdefgh"), hash128(b"hgfedcba"));
    }

    fn opened(dir: &Path, specs: &[Spec]) -> FactCache {
        FactCache::open(dir, specs, DEFAULT_MAX_BYTES).unwrap()
    }

    #[test]
    fn a_stored_file_is_found_by_its_content_and_survives_a_reopen() {
        let specs = spec::load(None).unwrap();
        let d = scratch("reopen");
        let src = "def f(a):\n    return g(a)\n\ndef g(b):\n    return b\n";
        let l = spec::pick(&specs, "a.py", src).unwrap();
        let facts = extract::extract(&mut Worker::default(), &specs, l, src, 0, 0).unwrap();
        let key = Key::new(src, l, false);
        {
            let c = opened(&d, &specs);
            assert!(c.get(&key).is_none());
            c.put(key, &facts);
            c.flush();
        }
        let c = opened(&d, &specs);
        let got = c.get(&key).expect("다시 열어도 적중");
        assert_eq!(format!("{facts:?}"), format!("{got:?}"));
        // 내용 한 글자 · 언어 · HTML 갈래가 다르면 다른 기록이다
        assert!(c.get(&Key::new(&format!("{src} "), l, false)).is_none());
        assert!(c.get(&Key::new(src, l + 1, false)).is_none());
        assert!(c.get(&Key::new(src, l, true)).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_different_query_set_or_format_throws_the_old_file_away() {
        let mut specs = spec::load(None).unwrap();
        let d = scratch("print");
        let src = "def f(a):\n    return a\n";
        let l = spec::pick(&specs, "a.py", src).unwrap();
        let facts = extract::extract(&mut Worker::default(), &specs, l, src, 0, 0).unwrap();
        let key = Key::new(src, l, false);
        {
            let c = opened(&d, &specs);
            c.put(key, &facts);
            c.flush();
            assert_eq!(c.counts.stored.load(Ordering::Relaxed), 1);
        }
        assert!(opened(&d, &specs).get(&key).is_some());
        // 질의 하나가 달라진 것 — 지문이 달라 버린다
        specs[0].print ^= 1;
        let c = opened(&d, &specs);
        assert!(c.get(&key).is_none());
        assert_eq!(c.entries(), 0);
        assert!(c.note.is_some());
        // 꼴 번호가 다른 옛 파일(머리의 꼴 번호 칸을 바꿔 둔 것)도 버린다
        drop(c);
        let specs = spec::load(None).unwrap();
        let path = d.join(FILE);
        {
            let c = opened(&d, &specs);
            c.put(key, &facts);
            c.flush();
        }
        let mut raw = std::fs::read(&path).unwrap();
        raw[8] ^= 0xff;
        std::fs::write(&path, raw).unwrap();
        let c = opened(&d, &specs);
        assert_eq!(c.entries(), 0);
        assert!(c.get(&key).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn damaged_files_are_dropped_quietly_and_the_rest_still_answers() {
        let specs = spec::load(None).unwrap();
        let d = scratch("damage");
        let mk = |n: usize| format!("def f{n}(a):\n    return g{n}(a)\n");
        let mut keys = Vec::new();
        {
            let c = opened(&d, &specs);
            for n in 0..20 {
                let src = mk(n);
                let l = spec::pick(&specs, "a.py", &src).unwrap();
                let facts = extract::extract(&mut Worker::default(), &specs, l, &src, 0, 0).unwrap();
                keys.push((Key::new(&src, l, false), format!("{facts:?}")));
                c.put(keys[n].0, &facts);
            }
            c.flush();
        }
        let path = d.join(FILE);
        let clean = std::fs::read(&path).unwrap();
        // ① 꼬리가 잘렸다(쓰다 죽음) — 앞부분은 쓰고 파일은 다시 쓴다
        std::fs::write(&path, &clean[..clean.len() - 7]).unwrap();
        let c = opened(&d, &specs);
        assert!(c.note.is_some());
        assert_eq!(c.entries(), 19);
        for (k, want) in &keys[..19] {
            assert_eq!(&format!("{:?}", c.get(k).unwrap()), want);
        }
        assert!(c.get(&keys[19].0).is_none());
        drop(c);
        assert_eq!(opened(&d, &specs).entries(), 19, "다시 쓴 파일은 깨끗하다");
        // ② 본문 한 바이트가 뒤집혔다 — 그 기록만 못 쓴다(검사합), 나머지는 적중
        std::fs::write(&path, &clean).unwrap();
        let mut bad = clean.clone();
        bad[HEADER + REC_HEAD + 3] ^= 0x55;
        std::fs::write(&path, &bad).unwrap();
        let c = opened(&d, &specs);
        assert!(c.get(&keys[0].0).is_none(), "깨진 기록은 적중이 아니다");
        assert_eq!(c.counts.bad.load(Ordering::Relaxed), 1);
        assert!(c.get(&keys[1].0).is_some());
        drop(c);
        // ③ 머리 · 중간이 쓰레기다 — 아무것도 믿지 않고 새로 시작
        std::fs::write(&path, b"not a cache at all").unwrap();
        let c = opened(&d, &specs);
        assert_eq!(c.entries(), 0);
        assert!(c.get(&keys[1].0).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn over_the_limit_the_pack_keeps_what_this_run_used() {
        let specs = spec::load(None).unwrap();
        let d = scratch("evict");
        let mk = |n: usize| format!("def f{n:03}(a):\n    return g{n:03}(a) + h{n:03}(a)\n");
        let put = |c: &FactCache, n: usize| {
            let src = mk(n);
            let l = spec::pick(&specs, "a.py", &src).unwrap();
            let facts = extract::extract(&mut Worker::default(), &specs, l, &src, 0, 0).unwrap();
            c.put(Key::new(&src, l, false), &facts);
            Key::new(&src, l, false)
        };
        let key = |n: usize| Key::new(&mk(n), spec::pick(&specs, "a.py", &mk(n)).unwrap(), false);
        let one = {
            let c = FactCache::open(&d, &specs, u64::MAX).unwrap();
            put(&c, 0);
            c.flush();
            c.size() - HEADER as u64
        };
        let _ = std::fs::remove_file(d.join(FILE));
        let limit = one * 12;
        // ① 열 때 윗선을 넘은 파일: 쓴 기록을 모르니 최근 것부터 윗선의 절반까지 남긴다
        {
            let c = FactCache::open(&d, &specs, u64::MAX).unwrap();
            (0..30).for_each(|n| {
                put(&c, n);
            });
        }
        let c = FactCache::open(&d, &specs, limit).unwrap();
        assert!(c.entries() <= 7 && c.entries() >= 4, "윗선 절반 근처로 줄었다: {}", c.entries());
        assert!(c.get(&key(29)).is_some(), "가장 최근 것은 남는다");
        assert!(c.get(&key(0)).is_none(), "옛것은 나간다");
        drop(c);
        // ② 끝낼 때 윗선을 넘은 파일: 이번에 쓴(적중 · 새로 지은) 기록을 먼저 남긴다
        let _ = std::fs::remove_file(d.join(FILE));
        {
            let c = FactCache::open(&d, &specs, u64::MAX).unwrap();
            (0..10).for_each(|n| {
                put(&c, n);
            });
        }
        {
            let c = FactCache::open(&d, &specs, limit).unwrap();
            assert_eq!(c.entries(), 10);
            assert!(c.get(&key(0)).is_some(), "적중한 옛 기록");
            (100..110).for_each(|n| {
                put(&c, n);
            });
        }
        let c = FactCache::open(&d, &specs, u64::MAX).unwrap();
        assert!(c.get(&key(0)).is_some(), "이번에 쓴 옛 기록은 남는다");
        assert!((100..110).all(|n| c.get(&key(n)).is_some()), "이번에 새로 지은 것도 남는다");
        assert!(c.get(&key(5)).is_none(), "안 쓴 옛 기록은 윗선 때문에 나간다");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 띄워 둔 읽개가 쥔 파일을 다른 프로세스가 비우며 새 파일로 바꿔도(이름 바꾸기) 새로 읽은 사실은 지금 이름의 파일에 남는다.
    /// 바꾼 쪽이 다른 판(질의 · 실행 파일)이면 그 파일에는 한 바이트도 쓰지 않고, 끝낼 때 그 기록을 제 것으로 고쳐 쓰지도 않는다.
    #[test]
    fn a_pack_replaced_by_another_process_gets_the_later_records() {
        let mut specs = spec::load(None).unwrap();
        let d = scratch("replaced");
        let path = d.join(FILE);
        let mk = |n: usize| format!("def f{n}(a):\n    return g{n}(a)\n");
        let l = spec::pick(&specs, "a.py", &mk(0)).unwrap();
        let facts: Vec<Facts> = (0..4).map(|n| extract::extract(&mut Worker::default(), &specs, l, &mk(n), 0, 0).unwrap()).collect();
        let put = |c: &FactCache, n: usize| {
            c.put(Key::new(&mk(n), l, false), &facts[n]);
            c.flush();
        };
        let has = |c: &FactCache, n: usize| c.get(&Key::new(&mk(n), l, false)).is_some();
        put(&opened(&d, &specs), 0);
        let long = opened(&d, &specs); // 띄워 둔 쪽
        put(&long, 1); // 바뀌기 전 — 늘 되던 길
        assert!(rewrite(&d, long.print, long.exe, u64::MAX, &HashSet::new()));
        put(&long, 2);
        put(&long, 3);
        let c = opened(&d, &specs);
        assert_eq!([0, 1, 2, 3].map(|n| has(&c, n)), [true; 4], "바뀐 뒤에 읽은 것도 남는다");
        assert_eq!(c.entries(), 4);
        assert_eq!(long.size(), std::fs::metadata(&path).unwrap().len());
        drop((c, long));
        // 다른 판이 새로 시작한 파일
        let mut long = opened(&d, &specs);
        assert!(has(&long, 0));
        specs[0].print ^= 1;
        put(&opened(&d, &specs), 2);
        let theirs = std::fs::read(&path).unwrap();
        put(&long, 3);
        assert!(has(&long, 0), "쥐고 있던 기록은 그대로 읽힌다");
        long.max_bytes = 1;
        drop(long);
        assert!(std::fs::read(&path).unwrap() == theirs, "다른 판의 파일은 건드리지 않는다");
        // 지워진 뒤에는 쓰지 않을 뿐이다
        let long = opened(&d, &specs);
        std::fs::remove_file(&path).unwrap();
        put(&long, 1);
        assert!(!path.exists());
        drop(long);
        let _ = std::fs::remove_dir_all(&d);
    }
}
