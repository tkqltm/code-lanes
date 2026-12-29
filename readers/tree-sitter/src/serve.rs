//! 띄워 둔 문법 읽개(`code-lanes-tsread serve`) — code-lanesd watch 가 띄운다.
//! 파일 도장(바뀐 시각 · 크기)을 들고 있다가, 도장이 바뀐 파일 · 새 파일 · 알린 파일만 다시 뽑아 바뀜으로 넘긴다.
//! 뽑은 것 · 찾기 표 · 파일별 표 조각은 incr.rs 의 Incr 가 들고 있다. 이름 잇기는 목록 전체를 본다 — 한 파일이 바뀌면 다른 파일의 줄도 바뀌기 때문.
//! 낸 표는 같은 목록으로 한 번 도는 `sites` 와 바이트까지 같다(같은 --emit · --paths 로).
//!
//! 쓰는 법: code-lanes-tsread serve <뿌리> --files <목록> [--emit <목록>] [--paths <목록>] --out <tsv> [--only id,…] [--skip id,…] [--delta <파일>]
//!                                [--defs <목록> --defs-out <tsv> --defs-local <tsv>]
//!   처음: 다 읽어 --out 을 쓰고 stdout 에 "ready <초>". --delta 를 받았으면 "ready <초> delta".
//!   --defs: 같은 처음에 정의 목록(`defs --ends --local` 과 같은 두 표)도 낸다 — 목록의 파일 가운데 이 읽개가 읽는 파일은 이미 읽은 사실에서 바로 뽑고,
//!     나머지는 처음 읽기와 나란히 읽는다. 두 표를 쓰고 나면 ready 줄 끝에 " defs" 를 붙인다(못 썼으면 안 붙인다 — 받는 쪽이 `defs` 를 따로 돌린다).
//!   stdin 한 줄 = "changed\tM:<경로>\tA:<경로>\tD:<경로>…"(M 고침 · A 새 파일 · D 지운 파일, 뿌리 기준) →
//!     목록 파일들을 다시 읽고(부르는 쪽이 먼저 고쳐 둔다) 고친 것을 내고 "done <초> <다시 뽑은 파일 수> <바뀐 조각 수>".
//!     내는 곳은 --delta 가 없으면 --out(표 통째), 있으면 --delta(달라진 파일의 조각만, --out 은 더 쓰지 않는다).
//!     둘 다 임시 파일에 써서 이름을 바꾼다. 조각 = 쓴 파일 하나의 줄들이고, 표는 조각을 경로 글 차례로 이은 것이다.
//!     알린 파일은 도장이 그대로여도 다시 뽑는다. 목록에서 빠진 파일은 버린다. --paths 목록도 바퀴마다 다시 읽는다.
//!   stdin 한 줄 = "defs\t<경로>\t<경로>…"(--defs 를 받은 읽개만) → 그 파일들의 정의 목록만 지금 읽어 --defs-out · --defs-local 을 다시 쓰고
//!     "done <초> defs <정의 수> <정의가 있는 파일 수>". 낸 두 표는 `defs --ends --local --files <그 경로들>` 한 번 도는 것과 같은 글이다 —
//!     띄워 둔 읽개는 질의를 이미 컴파일해 두었으므로 파일 하나를 읽는 값이 한 번 도는 프로세스(TS 약 0.18초)의 몇십 분의 일이다.
//!   틀린 줄 · 실패는 "error <까닭>"(띄운 쪽이 내리고 한 번 도는 sites 로 바꾼다). stdin 이 닫히면 끝난다.
//!
//! --delta 파일의 꼴: "#delta\t<차례>\t<조각 수>", 이어서 조각마다 "#file\t<경로>\t<줄 수>" 와 그 줄들.
//!   줄 수 0 = 그 파일의 줄이 없어졌다. 바뀐 것이 없는 바퀴도 조각 수 0 으로 쓴다. 차례는 ready 뒤 1 부터 하나씩 —
//!   쓰기에 실패한 바퀴의 번호는 비므로, 받는 쪽은 차례가 건너뛰면 처음부터 다시 띄운다.
//! stdout 에는 위 줄만 낸다. 알림 · 요약은 표준 오류에 "문법 읽개: " 를 앞에 붙여 낸다(code-lanesd 가 한 번 돌릴 때 붙이는 것과 같게).
//!
//! 확인(CODE_LANES_VERIFY=1): 바뀜 바퀴마다 done 앞에서 들고 있는 사실로 처음부터 풀어 조각을 견준다(incr.rs). 다르면 상태를 새로 짓고 고친 조각을
//!   그 바퀴의 낼 것에 싣는다. 표준 오류에 "확인: 다름 N" 을 내고 <임시>/code-lanes-tsread-verify-<pid>/<바퀴>/ 에 받은 줄 · 두 조각을 남긴다.

use crate::extract::{Facts, Worker};
use crate::incr::{Change, Delta, Incr, IncrOpts, Piece, Wrong};
use crate::laps::Laps;
use crate::read::{self, DefsPart, ReadOpts, Stamp};
use crate::report;
use crate::resolve::{FileFacts, ResolveOpts};
use crate::spec::Spec;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufWriter, ErrorKind, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

pub const USAGE: &str = "쓰는 법: code-lanes-tsread serve <뿌리> --files <목록> [--emit <목록>] [--paths <목록>] --out <tsv> [--delta <파일>] [--defs <목록> --defs-out <tsv> --defs-local <tsv>] — stdin 의 \"changed\\tM:<경로>…\" 한 줄마다 바뀐 파일만 다시 뽑아 --out(--delta 가 있으면 달라진 조각만 그 파일에)을 다시 쓴다";

/// 읽는 파일에 대해 들고 있는 것
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    /// 이 도장 때의 내용
    At(Stamp),
    /// 도장도 못 찍었고 읽힌 것도 없다(목록에만 있고 디스크에 없는 파일) — 도장이 생길 때까지 다시 읽지 않는다
    Absent,
    /// 도장 없이 읽힌 것이 있다(도장을 찍은 뒤에 생긴 파일) — 다음 차례에 다시 본다
    Unsure,
}

impl Held {
    fn of(stamp: Option<Stamp>, read: &Facts) -> Held {
        let nothing = read.parts.is_empty() && read.manifest.is_none() && read.gwt.is_none() && read.alias.is_none() && read.skipped.is_none();
        stamp.map_or(if nothing { Held::Absent } else { Held::Unsure }, Held::At)
    }

    /// 지금 도장이 stamp 인 파일을 다시 읽지 않아도 되는가
    fn still(self, stamp: Option<Stamp>) -> bool {
        match stamp {
            Some(s) => self == Held::At(s),
            None => self == Held::Absent,
        }
    }
}

/// 들고 있는 것 — 읽는 파일의 도장, 경로만 아는 파일, 푸는 상태
#[derive(Default)]
pub struct Cache<'s> {
    /// 읽는 파일 → 도장
    held: HashMap<String, Held>,
    /// 경로만 아는 파일(읽는 목록에 든 것은 뺀다) → 읽지 않는 파일(`/` 줄)인가
    known: HashMap<String, bool>,
    incr: Option<Incr<'s>>,
    /// 앞 목록에 같은 경로가 두 번 있었다 — 바뀐 것만 넘길 수 없어 통째로 다시 짓는다
    twice: bool,
    /// 다시 풀 파일이 이 % 를 넘으면 전부(None = IncrOpts 의 기본)
    full_pct: Option<u8>,
    /// 바뀜 바퀴마다 통째로 푼 것과 견준다(IncrOpts::verify)
    verify: bool,
    /// 줄을 낼 파일(None = 모두). 앞 바퀴와 같으면 같은 Arc 를 넘긴다
    emit: Option<Arc<HashSet<String>>>,
    /// 처음 읽은 사실에서 정의 목록 몫을 뽑아 두는 곳(--defs). 처음 한 번만 채운다
    defs_tap: Option<DefsTap>,
}

/// 정의 목록(--defs)에 든 파일 가운데 처음 읽기가 읽은 것의 몫 — 파일마다 읽자마자 줄로 바꿔 둔다(Facts 는 푸는 데 넘어간다)
#[derive(Default)]
struct DefsTap {
    want: HashSet<String>,
    got: HashMap<String, DefsPart>,
}

/// serve 의 --defs 세 인자
#[derive(Clone, Copy)]
pub struct DefsArgs<'a> {
    pub list: &'a str,
    pub out: &'a str,
    pub local: &'a str,
}

/// 한 차례의 결과
pub struct Round {
    /// 달라진 조각
    pub delta: Delta,
    /// 다시 뽑은 파일 수
    pub reread: usize,
    /// 다시 뽑은 파일의 알림(차례대로 · 겹친 것 뺌)과 건너뜀 알림
    pub notes: Vec<String>,
    /// 언어마다 수 · 이은 방식마다 줄 수(sites 가 표준 오류에 내는 것) — 처음 한 번만, 그 뒤로는 비어 있다(요약은 처음만 만든다)
    pub summary: Vec<String>,
}

impl<'s> Cache<'s> {
    /// 지금의 쓰임 표(sites --out 과 같은 글)
    pub fn table(&self) -> String {
        self.incr.as_ref().map_or_else(String::new, Incr::table)
    }

    /// table() 을 이루는 조각 글들, 차례대로
    fn texts(&self) -> impl Iterator<Item = &str> {
        self.incr.iter().flat_map(Incr::texts)
    }

    /// list = 읽을 파일 전부(이름 찾기에 쓰는 곁 파일 포함), paths = 읽지 않고 있다는 것만 아는 파일, force = 도장과 관계없이 다시 뽑을 파일.
    /// read · resolve 는 read_files · resolve 와 같은 뜻(줄을 낼 파일은 resolve.emit).
    #[allow(clippy::too_many_arguments)] // read_files · resolve 의 인자에 force 를 더한 것
    pub fn round(&mut self, specs: &'s [Spec], root: &Path, list: &[String], paths: &[String], force: &HashSet<String>, read: &ReadOpts, resolve: &ResolveOpts, laps: &mut Laps) -> Round {
        let clock = Instant::now();
        // 도장은 읽기 전에 찍는다(읽는 사이에 쓰이면 다음 차례에 도장이 달라 다시 뽑는다)
        let stamps: Vec<Option<Stamp>> = read::stamps(root, list, read.threads);
        // 다시 뽑을 자리: 도장이 달라짐 · 알린 파일 · 목록에 두 번 나온 것(들고 있는 것은 한 벌뿐)
        let mut seen: HashSet<&str> = HashSet::with_capacity(list.len());
        let need: Vec<usize> = (0..list.len())
            .filter(|&i| {
                let f = list[i].as_str();
                !seen.insert(f) || force.contains(f) || !self.held.get(f).is_some_and(|h| h.still(stamps[i]))
            })
            .collect();
        let stat_took = clock.elapsed();
        let parse_clock = Instant::now();
        let wanted: Vec<String> = need.iter().map(|&i| list[i].clone()).collect();
        // 처음 읽기에서 정의 목록(--defs)에 든 파일은 읽은 일꾼이 곧바로 정의 목록 몫으로도 바꾼다(DefsTap) — Facts 는 그대로 풀기에 넘어간다
        let fresh = match self.defs_tap.as_mut().filter(|_| self.incr.is_none()) {
            Some(tap) => {
                let want = &tap.want;
                let both = read::read_each_with(specs, root, &wanted, read, |file, note| (want.contains(&file.path) && !read::reads_html(specs, &file.facts)).then(|| read::defs_part(specs, root, file, note.cloned(), read, true, true)));
                let mut fresh = Vec::with_capacity(both.len());
                for (one, part) in both {
                    if let Some(part) = part {
                        tap.got.entry(one.0.path.clone()).or_insert(part);
                    }
                    fresh.push(one);
                }
                fresh
            }
            None => read::read_each(specs, root, &wanted, read),
        };
        let now_held: Vec<Held> = need.iter().zip(&fresh).map(|(&i, (f, _))| Held::of(stamps[i], &f.facts)).collect();
        let parse_took = parse_clock.elapsed();
        let held_clock = Instant::now();
        // 알림 · 건너뜀은 다시 뽑은 파일 것만
        let mut notes: Vec<String> = fresh.iter().filter_map(|(_, n)| n.clone()).collect();
        let skips = report::skip_notes(&fresh.iter().filter_map(|(f, _)| f.facts.skipped.map(|s| (f.path.as_str(), s))).collect::<Vec<_>>());
        // 경로만 아는 파일(차례대로, 겹친 것 · 읽는 목록에 있는 것은 뺀다 — add_paths 와 같게)
        let ordered: Vec<(&str, bool)> = read::path_marks(paths).into_iter().filter(|(p, _)| !seen.contains(p)).collect();
        let known: HashMap<String, bool> = ordered.iter().map(|&(p, unread)| (p.to_string(), unread)).collect();
        let twice = seen.len() != list.len();
        if self.emit.as_deref() != resolve.emit {
            self.emit = resolve.emit.cloned().map(Arc::new);
        }
        let emit = self.emit.clone();
        let reread = need.len();
        let first = self.incr.is_none();
        let summary;
        let delta;
        if first || twice || self.twice {
            // 처음 · 같은 경로가 두 번 든 목록: 목록 전체의 사실로 통째로 짓는다. 안 뽑은 파일 것은 앞 상태에서 옮긴다
            let (mut old, old_pieces) = self.incr.take().map(Incr::into_parts).unwrap_or_default();
            let mut fresh = fresh.into_iter();
            let mut next_need = need.iter().peekable();
            let mut files: Vec<FileFacts> = Vec::with_capacity(list.len() + known.len());
            for (i, f) in list.iter().enumerate() {
                let fresh_one = if next_need.peek() == Some(&&i) {
                    next_need.next();
                    fresh.next()
                } else {
                    None
                };
                let facts: Facts = match fresh_one {
                    Some((ff, _)) => ff.facts,
                    None => old.remove(f).unwrap_or_else(|| read::read_one(&mut Worker::default(), specs, root, f, read).0), // 뒤는 오지 않는 길 — 그래도 맞게
                };
                files.push(FileFacts { path: f.clone(), facts });
            }
            read::add_paths(&mut files, paths);
            let held_took = held_clock.elapsed();
            let read_s = clock.elapsed().as_secs_f64();
            laps.add("read", clock);
            laps.took("stat", stat_took);
            laps.took("parse", parse_took);
            laps.took("held", held_took);
            let opts = IncrOpts { threads: resolve.threads, full_pct: self.full_pct.unwrap_or(IncrOpts::default().full_pct), verify: self.verify, ..Default::default() };
            let (incr, tally) = Incr::new(specs, files, emit, opts, laps);
            let summary_clock = Instant::now();
            summary = if first { report::summary_of(specs, incr.files(), &tally, read_s, clock.elapsed().as_secs_f64()) } else { Vec::new() };
            laps.add("summary", summary_clock);
            delta = incr.whole_delta(&old_pieces);
            self.incr = Some(incr);
            let rehold_clock = Instant::now();
            // 안 뽑은 파일은 앞의 것이 그대로다(처음 · 겹친 목록은 거의 다 뽑는다)
            let before = std::mem::take(&mut self.held);
            let mut read_now = need.iter().copied().zip(now_held).peekable();
            self.held = list
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let kept = || before.get(f).copied().unwrap_or(Held::Unsure);
                    (f.clone(), read_now.next_if(|(j, _)| *j == i).map_or_else(kept, |(_, h)| h))
                })
                .collect();
            laps.add("rehold", rehold_clock);
        } else {
            // 바뀐 것만: 다시 뽑은 파일 · 목록에서 빠진 파일 · 경로만 아는 파일의 들고 남
            let mut changes: Vec<Change> = fresh.into_iter().map(|(f, _)| Change { path: f.path, facts: Some(f.facts) }).collect();
            let gone: Vec<String> = self.held.keys().filter(|f| !seen.contains(f.as_str())).cloned().collect();
            // 목록에서 빠졌지만 경로 목록에 있으면 경로만 아는 파일이 된다(아래)
            changes.extend(gone.iter().filter(|f| !known.contains_key(*f)).map(|f| Change { path: f.clone(), facts: None }));
            // 새로 알게 됐거나 `/` 표시가 바뀐 것
            let marked = ordered.iter().filter(|(p, unread)| self.known.get(*p) != Some(unread));
            changes.extend(marked.map(|&(p, unread)| Change { path: p.to_string(), facts: Some(Facts { path_only: true, unread, ..Default::default() }) }));
            // 경로 목록에서 빠졌고 읽는 파일이 된 것도 아니면 없어진 것
            changes.extend(self.known.keys().filter(|p| !known.contains_key(*p) && !seen.contains(p.as_str())).map(|p| Change { path: p.clone(), facts: None }));
            let held_took = held_clock.elapsed();
            laps.add("read", clock);
            laps.took("stat", stat_took);
            laps.took("parse", parse_took);
            laps.took("held", held_took);
            delta = self.incr.as_mut().expect("first 가 아니면 있다").apply(changes, emit, laps);
            summary = Vec::new();
            laps.none("summary");
            let rehold_clock = Instant::now();
            for f in &gone {
                self.held.remove(f);
            }
            for (&i, h) in need.iter().zip(now_held) {
                self.held.insert(list[i].clone(), h);
            }
            laps.add("rehold", rehold_clock);
        }
        self.known = known;
        self.twice = twice;
        notes.sort();
        notes.dedup();
        notes.extend(skips);
        Round { delta, reread, notes, summary }
    }
}

/// 정의 목록 두 표(--defs-out · --defs-local)를 쓴다 — 처음 읽기에서 뽑아 둔 몫(tap) · 나란히 읽은 몫(beside_parts)을 목록 차례로 놓고,
/// 어느 쪽에도 없는 파일(PHP 처럼 HTML 조각을 따로 읽는 것 · 처음 읽기 뒤에 목록이 달라진 것)은 지금 읽는다. 낸 글은 `defs --ends --local` 과 같다.
/// 돌려주는 것 = 표준 오류에 낼 요약 한 줄.
#[allow(clippy::too_many_arguments)] // 읽는 법 · 인자 · 목록 · 세 가지 몫
fn finish_defs(specs: &[Spec], root: &Path, read: &ReadOpts, to: DefsArgs, list: &[String], beside: &[String], beside_parts: Vec<DefsPart>, tap: DefsTap) -> Result<String, String> {
    let mut have: HashMap<String, DefsPart> = tap.got;
    if beside_parts.len() == beside.len() {
        for (f, part) in beside.iter().zip(beside_parts) {
            have.entry(f.clone()).or_insert(part);
        }
    }
    let mut missing: Vec<String> = Vec::new();
    for f in list {
        if !have.contains_key(f) && !missing.contains(f) {
            missing.push(f.clone());
        }
    }
    for (f, part) in missing.iter().cloned().zip(read::read_defs_parts(specs, root, &missing, read, true, true)) {
        have.insert(f, part);
    }
    let parts: Vec<DefsPart> = list.iter().map(|f| have.get(f).cloned().unwrap_or_default()).collect();
    let got = read::join_defs(list, parts);
    let mut rows = got.local;
    rows.sort();
    rows.dedup();
    write_atomic(to.out, |w| w.write_all(got.text.as_bytes()))?;
    write_atomic(to.local, |w| w.write_all(report::tsv(&rows).as_bytes()))?;
    for n in &got.notes {
        eprintln!("문법 읽개: 알림: {n}");
    }
    Ok(format!("정의 {}(파일 {})", got.n, got.files))
}

/// stdin 의 "defs\t<경로>…" 한 줄 → 경로들(없으면 오류). 경로에 줄 바꿈 · 탭이 든 파일은 이 길로 보내지 못한다(보내는 쪽이 거른다).
pub fn parse_defs(line: &str) -> Result<Vec<String>, String> {
    let mut parts = line.trim_end_matches(['\n', '\r']).split('\t');
    if parts.next() != Some("defs") {
        return Err(format!("모르는 명령 {}", line.trim()));
    }
    Ok(parts.filter(|p| !p.is_empty()).map(String::from).collect())
}

/// 정의 목록 요청 하나 — list 의 파일들을 지금 읽어 두 표(--defs-out · --defs-local)를 새로 쓴다. 글은 `defs --ends --local` 한 번 돌린 것과 같다.
/// 돌려주는 것 = (걸린 초, 정의 수, 정의가 있는 파일 수).
fn defs_request(specs: &[Spec], root: &Path, read: &ReadOpts, to: DefsArgs, list: &[String]) -> Result<(f64, usize, usize), String> {
    let clock = Instant::now();
    let got = read::read_defs(specs, root, list, read, true, true);
    let mut rows = got.local;
    rows.sort();
    rows.dedup();
    write_atomic(to.out, |w| w.write_all(got.text.as_bytes()))?;
    write_atomic(to.local, |w| w.write_all(report::tsv(&rows).as_bytes()))?;
    for n in &got.notes {
        eprintln!("문법 읽개: 알림: {n}");
    }
    Ok((clock.elapsed().as_secs_f64(), got.n, got.files))
}

/// stdin 한 줄 → 알린 파일들. "changed" 뒤 칸마다 M: · A: · D: 와 경로.
pub fn parse_changed(line: &str) -> Result<HashSet<String>, String> {
    let mut parts = line.trim_end_matches(['\n', '\r']).split('\t');
    if parts.next() != Some("changed") {
        return Err(format!("모르는 명령 {}", line.trim()));
    }
    parts
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once(':') {
            Some(("M" | "A" | "D", f)) if !f.is_empty() => Ok(f.to_string()),
            _ => Err(format!("모르는 바뀜 {p}")),
        })
        .collect()
}

/// 임시 파일에 write 로 쓰고 이름을 바꾼다
fn write_atomic(out: &str, write: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>) -> Result<(), String> {
    let tmp = format!("{out}.tmp");
    let go = || {
        // mallopt 가 못 박은 mmap 기준(128KB) 아래 — 바퀴마다 덩이를 새로 받지 않는다
        let mut w = BufWriter::with_capacity(64 * 1024, File::create(&tmp)?);
        write(&mut w)?;
        w.flush()?;
        std::fs::rename(&tmp, out)
    };
    go().map_err(|e| format!("{out}: {e}"))
}

/// --delta 파일 — 머리, 이어서 조각마다 머리와 그 줄들(꼴은 이 파일 맨 위)
fn write_delta(path: &str, seq: u64, pieces: &[Piece]) -> Result<(), String> {
    write_atomic(path, |w| {
        writeln!(w, "#delta\t{seq}\t{}", pieces.len())?;
        for p in pieces {
            writeln!(w, "#file\t{}\t{}", p.path, p.text.bytes().filter(|&b| b == b'\n').count())?;
            w.write_all(p.text.as_bytes())?;
        }
        Ok(())
    })
}

/// 확인에서 어긋난 바퀴를 <under>/code-lanes-tsread-verify-<pid>/<바퀴>/ 에 남긴다 — changed(받은 줄) · held.tsv(고쳐 온 조각) · fresh.tsv(처음부터 푼 조각).
/// 저장소 내용이 들므로 이 사용자만 읽는 새 폴더에 남긴다. base = 이 읽개가 만든 폴더(아직 없으면 여기서 만든다)
fn keep_wrong(under: &Path, base: &mut Option<PathBuf>, round: u64, line: &str, wrong: &[Wrong]) -> std::io::Result<PathBuf> {
    if base.is_none() {
        let mut private = std::fs::DirBuilder::new();
        private.mode(0o700);
        let name = format!("code-lanes-tsread-verify-{}", std::process::id());
        // 남이 미리 놓아 둔 것(심볼릭 링크 따위)에는 쓰지 않는다 — 새로 만들어지는 이름을 고른다
        for n in 0..100 {
            let at = under.join(if n == 0 { name.clone() } else { format!("{name}-{n}") });
            match private.create(&at) {
                Ok(()) => {
                    *base = Some(at);
                    break;
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }
    let dir = base.as_ref().ok_or_else(|| std::io::Error::from(ErrorKind::AlreadyExists))?.join(round.to_string());
    std::fs::create_dir(&dir)?;
    std::fs::write(dir.join("changed"), format!("{line}\n"))?;
    std::fs::write(dir.join("held.tsv"), wrong.iter().map(|w| &*w.held).collect::<String>())?;
    std::fs::write(dir.join("fresh.tsv"), wrong.iter().map(|w| &*w.fresh).collect::<String>())?;
    Ok(dir)
}

/// 목록 파일에서 만든 것 — 파일 바이트가 앞 바퀴와 같으면 다시 풀지 않고 앞의 것을 낸다
struct Listed<T>(Option<(Vec<u8>, T)>);

impl<T> Listed<T> {
    fn load(&mut self, path: &str, make: impl FnOnce(Vec<String>) -> T) -> Result<&T, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let held = match self.0.take() {
            Some(held) if held.0 == bytes => held,
            _ => {
                let text = std::str::from_utf8(&bytes).map_err(|e| format!("{path}: {e}"))?;
                let made = make(read::list_lines(text));
                (bytes, made)
            }
        };
        Ok(&self.0.insert(held).1)
    }
}

/// 띄워 두기 — 처음 다 읽고 "ready", 그 뒤 stdin 한 줄마다 "done" · "error". show_laps 면 차례마다 lap 줄 한 벌을 표준 오류에.
/// emit 목록 파일은 차례마다 다시 읽어 resolve.emit 자리에 넣는다(받은 resolve.emit 은 쓰지 않는다).
/// delta 를 주면 처음 뒤의 바퀴는 out 대신 거기에 달라진 조각만 쓴다. full_pct · verify 는 IncrOpts 의 것(full_pct None = 기본)
#[allow(clippy::too_many_arguments)] // round 의 인자에 목록 파일 · 내는 곳 · full_pct · verify · show_laps
pub fn serve(specs: &[Spec], root: &Path, files: Option<&str>, emit: Option<&str>, paths: Option<&str>, out: &str, delta: Option<&str>, defs: Option<DefsArgs>, read: &ReadOpts, resolve: &ResolveOpts, full_pct: Option<u8>, verify: bool, show_laps: bool) -> Result<(), String> {
    if files == Some("-") {
        return Err("serve 는 stdin 으로 바뀐 파일을 받아 --files - 를 쓸 수 없다".into());
    }
    // 정의 목록(--defs) — 처음 읽기가 읽지 않는 파일은 처음 읽기와 나란히 따로 읽고, 읽는 파일은 읽은 사실에서 뽑는다(DefsTap)
    let defs_list: Vec<String> = defs.map(|d| read::read_list(d.list)).transpose()?.unwrap_or_default();
    let beside: Vec<String> = match defs {
        None => Vec::new(),
        Some(_) => {
            let serving: HashSet<String> = match files {
                Some(p) => read::read_list(p)?.into_iter().collect(),
                None => read::walk_sorted(root).into_iter().collect(),
            };
            defs_list.iter().filter(|f| !serving.contains(*f)).cloned().collect()
        }
    };
    let defs_tap = defs.map(|_| DefsTap { want: defs_list.iter().cloned().collect(), got: HashMap::new() });
    let mut cache = Cache { full_pct, verify, defs_tap, ..Default::default() };
    let (mut files_list, mut emit_list, mut paths_list) = (Listed(None), Listed(None), Listed(None));
    // --delta 파일의 차례 — 바퀴를 돌 때마다(상태가 나아갈 때마다) 하나씩, 처음 읽기는 0
    let mut seq = 0u64;
    // 받은 바뀜 줄의 차례(1 부터)와 확인에서 어긋난 것을 남긴 폴더
    let (mut round, mut kept) = (0u64, None);
    // 처음 읽기가 끝나며 Cache 에서 꺼내 두는 정의 목록 몫(once 가 Cache 를 계속 빌려 쓰므로 밖에 둔다)
    let tap_slot: std::cell::RefCell<Option<DefsTap>> = std::cell::RefCell::new(None);
    // line = 받은 바뀜 줄(처음 읽기는 None)
    let mut once = |force: &HashSet<String>, line: Option<&str>| -> Result<(f64, usize, usize), String> {
        let clock = Instant::now();
        let first = line.is_none();
        round += u64::from(!first);
        let walked;
        let list: &Vec<String> = match files {
            Some(p) => files_list.load(p, |l| l)?,
            None => {
                walked = read::walk_sorted(root);
                &walked
            }
        };
        let keep: Option<&HashSet<String>> = emit.map(|p| emit_list.load(p, |l| l.into_iter().collect::<HashSet<String>>())).transpose()?;
        let known: &[String] = paths.map(|p| paths_list.load(p, |l| l)).transpose()?.map_or(&[], Vec::as_slice);
        let list_took = clock.elapsed();
        let mut this_round = *resolve;
        this_round.emit = keep;
        let mut laps = Laps::default();
        let Round { delta: changed, reread, notes, summary } = cache.round(specs, root, list, known, force, read, &this_round, &mut laps);
        if first {
            *tap_slot.borrow_mut() = cache.defs_tap.take();
        }
        laps.took("list", list_took);
        let write_clock = Instant::now();
        match delta {
            Some(to) if !first => {
                seq += 1;
                write_delta(to, seq, &changed.pieces)?;
            }
            _ => write_atomic(out, |w| cache.texts().try_for_each(|t| w.write_all(t.as_bytes())))?,
        }
        laps.add("write", write_clock);
        if let Some(line) = line.filter(|_| !changed.wrong.is_empty()) {
            eprintln!("문법 읽개: 확인: 다름 {}", changed.healed);
            match keep_wrong(&std::env::temp_dir(), &mut kept, round, line, &changed.wrong) {
                Ok(dir) => eprintln!("문법 읽개: 확인: 남긴 곳 {}", dir.display()),
                Err(e) => eprintln!("문법 읽개: 확인: 남기지 못함 — {e}"),
            }
        }
        // 큰 것은 시간을 재기 전에 놓는다 — 놓는 시간도 바퀴의 몫이다(total · done 초가 벽시계와 맞게)
        let free_clock = Instant::now();
        let pieces = changed.pieces.len();
        drop(changed);
        laps.add("free-round", free_clock);
        laps.add("total", clock);
        let took = clock.elapsed().as_secs_f64();
        for n in &notes {
            eprintln!("문법 읽개: 알림: {n}");
        }
        if first {
            summary.iter().for_each(|l| eprintln!("문법 읽개: {l}"));
        }
        if show_laps {
            laps.lines().iter().for_each(|l| eprintln!("문법 읽개: {l}"));
        }
        Ok((took, reread, pieces))
    };
    let mut stdout = std::io::stdout();
    let mut say = |line: String| -> Result<(), String> { writeln!(stdout, "{line}").and_then(|_| stdout.flush()).map_err(|e| e.to_string()) };
    let defs_clock = Instant::now();
    let defs_read = ReadOpts { html: true, ..*read };
    // 처음 읽기와 나란히 — 처음 읽기가 읽지 않는 정의 목록 파일
    let (first, beside_parts) = std::thread::scope(|sc| {
        let side = (!beside.is_empty()).then(|| sc.spawn(|| read::read_defs_parts(specs, root, &beside, &defs_read, true, true)));
        let first = once(&HashSet::new(), None);
        (first, side.map(|h| h.join()))
    });
    let mut defs_done = false;
    if let (Some(d), Ok(_)) = (defs, &first) {
        let beside_parts = match beside_parts {
            None => Vec::new(),
            Some(Ok(parts)) => parts,
            Some(Err(_)) => Vec::new(), // 읽던 스레드가 죽었다 — 아래에서 없는 몫으로 다시 읽는다
        };
        match finish_defs(specs, root, &defs_read, d, &defs_list, &beside, beside_parts, tap_slot.take().unwrap_or_default()) {
            Ok(line) => {
                eprintln!("문법 읽개: {line} · 읽기 {:.2}초", defs_clock.elapsed().as_secs_f64());
                defs_done = true;
            }
            Err(e) => eprintln!("문법 읽개: 정의 목록을 못 냄 — {e}"),
        }
    }
    match first {
        // 'delta' 표시가 없으면(옛 읽개) 받는 쪽은 --out 통째를 읽는다
        Ok((s, ..)) => {
            say(format!("ready {s:.3}{}{}", if delta.is_some() { " delta" } else { "" }, if defs_done { " defs" } else { "" }))?;
            // 놀기 전에 읽는 스레드 구역에 남은 것을 돌려준다 — 답을 낸 뒤에 해서 받는 쪽이 기다리지 않는다(다음 말이 오기 전에 끝난다)
            read::trim_heap();
            // 처음 읽기에서 새로 읽은 사실을 캐시에 덧붙인다 — 답을 낸 뒤에 해서 받는 쪽이 기다리지 않는다
            read.cache.inspect(|c| c.flush());
            if show_laps {
                read.cache.inspect(|c| eprintln!("문법 읽개: {}", c.stats_line()));
            }
        }
        Err(e) => {
            say(format!("error 처음 읽기 — {e}"))?;
            return Err(e);
        }
    }
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.trim().is_empty() {
            continue;
        }
        let answer = if line.starts_with("defs") {
            // 정의 목록만 — 읽는 상태(쓰임 표 · 도장)는 건드리지 않는다
            match (defs, parse_defs(&line)) {
                (None, _) => "error --defs 없이 띄워 정의 목록을 못 낸다".to_string(),
                (Some(to), Ok(list)) => match defs_request(specs, root, &defs_read, to, &list) {
                    Ok((s, n, files)) => format!("done {s:.3} defs {n} {files}"),
                    Err(e) => format!("error {}", e.replace('\n', " | ")),
                },
                (Some(_), Err(e)) => format!("error {}", e.replace('\n', " | ")),
            }
        } else {
            match parse_changed(&line).and_then(|force| once(&force, Some(&line))) {
                Ok((s, n, pieces)) => format!("done {s:.3} {n} {pieces}"),
                Err(e) => format!("error {}", e.replace('\n', " | ")),
            }
        };
        say(answer)?;
        read::trim_heap(); // 바퀴가 큰 나무를 놓았을 수 있다 — 답 뒤에 돌려준다
        read.cache.inspect(|c| c.flush()); // 이 바퀴에서 새로 읽은 파일의 사실(가지를 되돌리면 쓴다)
    }
    Ok(()) // stdin 이 닫혔다 — 띄운 쪽이 끝났다
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve;

    /// 한 번 도는 sites 와 같은 글
    fn oneshot(specs: &[Spec], root: &Path, list: &[String], emit: Option<&HashSet<String>>) -> String {
        let (facts, _) = read::read_files(specs, root, list, &ReadOpts::default());
        report::tsv(&resolve::resolve(specs, &facts, &of(emit), &mut Laps::default()))
    }

    #[allow(clippy::needless_update)] // ResolveOpts 에 칸이 늘어도 시험은 그대로
    fn of(emit: Option<&HashSet<String>>) -> ResolveOpts<'_> {
        ResolveOpts { emit, ..Default::default() }
    }

    /// 기본 읽기 · emit 으로 한 차례
    fn round<'s>(cache: &mut Cache<'s>, specs: &'s [Spec], root: &Path, list: &[String], emit: &HashSet<String>, force: &HashSet<String>) -> Round {
        cache.round(specs, root, list, &[], force, &ReadOpts::default(), &of(Some(emit)), &mut Laps::default())
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    /// 띄워 둔 읽개의 정의 목록 요청은 `defs --ends --local` 한 번 돌린 것과 같은 두 표를 쓰고, 요청마다 새로 쓴다(앞 요청의 것이 남지 않는다).
    #[test]
    fn a_live_defs_request_writes_what_a_single_defs_run_writes() {
        let specs = crate::spec::load(None).unwrap();
        let root = std::env::temp_dir().join(format!("code-lanes-tsread-defs-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        put(&root, "lib/api.ts", "export function load(x: number) { return x }\nexport function save() { load(1) }\n");
        put(&root, "lib/b.ts", "export function other() {}\n");
        let (out, local) = (root.join("defs.tsv"), root.join("defs.local"));
        let (out_s, local_s) = (out.to_str().unwrap(), local.to_str().unwrap());
        let to = DefsArgs { list: "", out: out_s, local: local_s };
        let read = ReadOpts { html: true, ..ReadOpts::default() };
        for list in [vec!["lib/api.ts".to_string()], vec!["lib/b.ts".to_string(), "lib/api.ts".to_string()]] {
            let (_, n, files) = defs_request(&specs, &root, &read, to, &list).unwrap();
            let want = read::read_defs(&specs, &root, &list, &read, true, true);
            let mut rows = want.local;
            rows.sort();
            rows.dedup();
            assert_eq!(std::fs::read_to_string(&out).unwrap(), want.text);
            assert_eq!(std::fs::read_to_string(&local).unwrap(), report::tsv(&rows));
            assert_eq!((n, files), (want.n, want.files));
            assert!(want.n > 0, "시험 파일에 정의가 있다");
        }
        // 한 요청이 뒤 요청에 남지 않는다 — 정의가 없는 파일만 물으면 표가 비어 있다
        put(&root, "lib/empty.ts", "// nothing\n");
        defs_request(&specs, &root, &read, to, &["lib/empty.ts".to_string()]).unwrap();
        assert_eq!(std::fs::read_to_string(&out).unwrap(), "");
        assert_eq!(parse_defs("defs\tlib/a.ts\tlib/b.ts\n").unwrap(), ["lib/a.ts", "lib/b.ts"]);
        assert!(parse_defs("changed\tM:a.ts").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn cached_rounds_match_a_fresh_sites_run() {
        let specs = crate::spec::load(None).unwrap();
        let root = std::env::temp_dir().join(format!("code-lanes-tsread-serve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        put(&root, "lib/api.ts", "export function load(x: number) { return x }\nexport function save() {}\n");
        put(&root, "scripts/a.mjs", "import { load, save } from '../lib/api.ts';\nload(1);\nsave();\n");
        put(&root, "scripts/z.mjs", "import { load } from '../lib/api.ts';\nexport function z() { load(2) }\n");
        let strs = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        let mut list = strs(&["lib/api.ts", "scripts/a.mjs", "scripts/z.mjs"]);
        let emit: HashSet<String> = ["scripts/a.mjs", "scripts/z.mjs"].map(String::from).into();
        let mut cache = Cache::default();
        let none = HashSet::new();
        let first = round(&mut cache, &specs, &root, &list, &emit, &none);
        assert_eq!(first.reread, 3);
        let first_text = cache.table();
        assert!(first_text.contains("scripts/a.mjs\t2\tlib/api.ts\tload"), "{first_text}");
        assert_eq!(first_text, oneshot(&specs, &root, &list, Some(&emit)));

        // 아무것도 안 바뀌면 다시 뽑지 않고 같은 표
        let again = round(&mut cache, &specs, &root, &list, &emit, &none);
        assert_eq!((again.reread, again.delta.pieces.len()), (0, 0));
        assert_eq!(cache.table(), first_text);

        // 곁 파일(.ts)의 내보낸 이름을 바꾸면 줄을 내는 .mjs 의 줄이 바뀐다 — 도장만으로 찾는다
        put(&root, "lib/api.ts", "export function loadAll(x: number) { return x }\nexport function save() {}\n");
        let renamed = round(&mut cache, &specs, &root, &list, &emit, &none);
        assert_eq!(renamed.reread, 1);
        assert_ne!(cache.table(), first_text);
        assert_eq!(cache.table(), oneshot(&specs, &root, &list, Some(&emit)));

        // 목록 가운데에 새 파일 — 목록 차례대로 들어가야 sites 와 같다
        put(&root, "scripts/m.mjs", "import { save } from '../lib/api.ts';\nsave();\n");
        list = strs(&["lib/api.ts", "scripts/a.mjs", "scripts/m.mjs", "scripts/z.mjs"]);
        let emit2: HashSet<String> = ["scripts/a.mjs", "scripts/m.mjs", "scripts/z.mjs"].map(String::from).into();
        let added = round(&mut cache, &specs, &root, &list, &emit2, &["scripts/m.mjs".to_string()].into());
        assert_eq!(added.reread, 1);
        let added_text = cache.table();
        assert!(added_text.contains("scripts/m.mjs\t2\tlib/api.ts\tsave"), "{added_text}");
        assert_eq!(added_text, oneshot(&specs, &root, &list, Some(&emit2)));

        // 도장이 같아도 알린 파일은 다시 뽑는다
        let told = round(&mut cache, &specs, &root, &list, &emit2, &["scripts/z.mjs".to_string()].into());
        assert_eq!((told.reread, told.delta.pieces.len()), (1, 0));
        assert_eq!(cache.table(), added_text);

        // 지운 파일은 목록에서 빠지고 들고 있던 것도 버린다
        std::fs::remove_file(root.join("scripts/a.mjs")).unwrap();
        list = strs(&["lib/api.ts", "scripts/m.mjs", "scripts/z.mjs"]);
        let emit3: HashSet<String> = ["scripts/m.mjs", "scripts/z.mjs"].map(String::from).into();
        let removed = round(&mut cache, &specs, &root, &list, &emit3, &["scripts/a.mjs".to_string()].into());
        assert_eq!(removed.reread, 0);
        assert!(!cache.table().contains("scripts/a.mjs"));
        assert_eq!(cache.table(), oneshot(&specs, &root, &list, Some(&emit3)));
        assert!(removed.delta.pieces.iter().any(|p| p.path == "scripts/a.mjs" && p.text.is_empty()), "{:?}", removed.delta.pieces);
        assert_eq!(cache.held.len(), 3);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn path_only_files_are_exact_targets_and_are_never_read() {
        let specs = crate::spec::load(None).unwrap();
        let root = std::env::temp_dir().join(format!("code-lanes-tsread-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // app.py 는 있다고만 알린다. 안에 정의가 있어도 읽지 않는다. deep/x/tables/t.def 는 꼬리로만 맞는 자리.
        put(&root, "Dockerfile", "FROM python:3\nCOPY app.py /app/\n");
        put(&root, "app.py", "def main():\n    pass\n");
        put(&root, "main.c", "#include \"tables/t.def\"\nint main(void) { return 0; }\n");
        put(&root, "deep/x/tables/t.def", "X(1)\n");
        let strs = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        let list = strs(&["Dockerfile", "main.c"]);
        let paths = strs(&["app.py", "deep/x/tables/t.def", "main.c"]);
        let none = HashSet::new();
        let mut cache = Cache::default();
        let got = cache.round(&specs, &root, &list, &paths, &none, &ReadOpts::default(), &of(None), &mut Laps::default());
        assert_eq!(got.reread, 2, "경로만 아는 파일은 읽지 않는다");
        assert_eq!((got.delta.reimported, got.delta.rerowed), (2, 2), "경로만 아는 파일은 다시 푼 수에 안 든다");
        // 바퀴 사이에 경로만 아는 파일이 늘어도(가져오기를 전부 다시 푼다) 마찬가지
        let more = strs(&["app.py", "deep/x/tables/t.def", "main.c", "new.bin"]);
        let grown = cache.round(&specs, &root, &list, &more, &none, &ReadOpts::default(), &of(None), &mut Laps::default());
        assert!(grown.delta.reimported == 2 && grown.delta.rerowed <= 2, "{:?}", grown.delta);
        let text = cache.table();
        // 읽지 않은 파일은 안의 이름을 모른다 — 이름 칸을 비워 파일 자체를 가리키게(main.go 를 `main` 으로 적으면 main() 을 가리킨다)
        assert!(text.contains("Dockerfile\t2\tapp.py\t\timport\t"), "{text}");
        // 꼬리 찾기 · 폴더 찾기에는 넣지 않는다 — 읽는 파일만 있을 때와 같은 줄
        assert!(!text.contains("t.def"), "{text}");
        // 경로 목록이 없으면 그 줄도 없다
        let mut bare = Cache::default();
        bare.round(&specs, &root, &list, &[], &none, &ReadOpts::default(), &of(None), &mut Laps::default());
        assert!(!bare.table().contains("app.py"), "{}", bare.table());
        // 지운 파일은 목록에서 빠지면 줄도 사라진다(들고 있던 것과 섞이지 않는다)
        let gone = cache.round(&specs, &root, &list, &[], &none, &ReadOpts::default(), &of(None), &mut Laps::default());
        assert_eq!((gone.reread, cache.table()), (0, bare.table()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 목록 · 경로 목록이 바퀴 사이에 바뀐다 — 경로만 아는 파일이 읽는 파일이 되고 돌아오고, 같은 경로가 두 번 든 목록도 온다
    #[test]
    fn rounds_follow_path_only_files_and_repeated_lists() {
        let specs = crate::spec::load(None).unwrap();
        let root = std::env::temp_dir().join(format!("code-lanes-tsread-turns-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        put(&root, "Dockerfile", "FROM python:3\nCOPY app.py /app/\n");
        put(&root, "app.py", "def main():\n    pass\n");
        put(&root, "use.py", "from app import main\nmain()\n");
        let strs = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        let none = HashSet::new();
        let mut cache = Cache::default();
        // (무엇, 읽는 목록, 경로 목록, 다시 뽑는 수, app.py 를 가리키는 Dockerfile 줄의 이름 칸 — None 이면 줄 없음)
        type Turn<'a> = (&'a str, &'a [&'a str], &'a [&'a str], usize, Option<&'a str>);
        let turns: [Turn; 10] = [
            ("경로만", &["Dockerfile", "use.py"], &["app.py", "use.py"], 2, Some("")),
            ("읽는 파일이 됨", &["Dockerfile", "app.py", "use.py"], &["app.py"], 1, Some("app")),
            ("다시 경로만", &["Dockerfile", "use.py"], &["app.py"], 0, Some("")),
            ("경로 목록에서도 빠짐", &["Dockerfile", "use.py"], &[], 0, None),
            ("경로만 다시(두 번 적혀도)", &["Dockerfile", "use.py"], &["app.py", "app.py"], 0, Some("")),
            ("목록에 두 번", &["Dockerfile", "use.py", "use.py"], &["app.py"], 1, Some("")),
            ("두 번인 채 읽는 파일이 됨", &["app.py", "Dockerfile", "use.py", "use.py"], &[], 2, Some("app")),
            ("한 번으로", &["app.py", "Dockerfile", "use.py"], &[], 0, Some("app")),
            ("읽는 파일 지움", &["Dockerfile", "use.py"], &[], 0, None),
            ("다 빠짐", &[], &[], 0, None),
        ];
        let mut shadow: std::collections::BTreeMap<String, String> = Default::default();
        for (what, list, paths, reread, name) in turns {
            let (list, paths) = (strs(list), strs(paths));
            let got = cache.round(&specs, &root, &list, &paths, &none, &ReadOpts::default(), &of(None), &mut Laps::default());
            let text = cache.table();
            let (mut facts, _) = read::read_files(&specs, &root, &list, &ReadOpts::default());
            read::add_paths(&mut facts, &paths);
            assert_eq!(text, report::tsv(&resolve::resolve(&specs, &facts, &of(None), &mut Laps::default())), "{what}");
            assert_eq!(got.reread, reread, "{what}");
            let line = text.lines().find(|l| l.starts_with("Dockerfile\t2\tapp.py\t"));
            assert_eq!(line.map(|l| l.split('\t').nth(3).unwrap()), name, "{what}: {text}");
            // 알린 조각만 갈아 끼워도 같은 표
            for p in got.delta.pieces {
                if p.text.is_empty() {
                    shadow.remove(&p.path);
                } else {
                    shadow.insert(p.path, p.text.to_string());
                }
            }
            assert_eq!(shadow.values().map(String::as_str).collect::<String>(), text, "{what}: 조각");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// --paths 의 `/` 줄(읽지 않는 파일)이 바퀴 사이에 들고 나고 코드 파일 줄과 오간다 — 표는 그때마다 sites 와 같다.
    /// 머리 이름 `<version>` 은 코드 파일에는 닿고 읽지 않는 파일에는 안 닿아, 표시가 뒤집힌 것이 표에 보인다
    #[test]
    fn rounds_follow_unread_marks() {
        let specs = crate::spec::load(None).unwrap();
        let root = std::env::temp_dir().join(format!("code-lanes-tsread-marks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        put(&root, "main.cpp", "#include <version>\n");
        put(&root, "Dockerfile", "FROM x\nCOPY conf /etc/conf\n");
        let strs = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        let list = strs(&["Dockerfile", "main.cpp"]);
        let none = HashSet::new();
        let mut cache = Cache::default();
        let mut shadow: std::collections::BTreeMap<String, String> = Default::default();
        // (무엇, 경로 목록, <version> 이 닿는가, COPY conf 가 닿는가)
        let turns: [(&str, &[&str], bool, bool); 10] = [
            ("처음", &["/version", "/conf"], false, true),
            ("그대로", &["/version", "/conf"], false, true),
            ("코드 파일이 됨", &["version", "/conf"], true, true),
            ("다시 읽지 않는 파일", &["/version", "/conf"], false, true),
            ("COPY 대상 지움", &["/version"], false, false),
            ("다시 생김", &["/version", "/conf"], false, true),
            ("같은 경로가 두 표시로", &["/version", "version", "/conf"], true, true),
            ("차례를 바꿔도", &["version", "/version", "/conf"], true, true),
            ("한 표시만", &["/version", "/conf"], false, true),
            ("다 빠짐", &[], false, false),
        ];
        for (what, paths, header, copy) in turns {
            let paths = strs(paths);
            let got = cache.round(&specs, &root, &list, &paths, &none, &ReadOpts::default(), &of(None), &mut Laps::default());
            let text = cache.table();
            let (mut facts, _) = read::read_files(&specs, &root, &list, &ReadOpts::default());
            read::add_paths(&mut facts, &paths);
            assert_eq!(text, report::tsv(&resolve::resolve(&specs, &facts, &of(None), &mut Laps::default())), "{what}");
            assert_eq!((text.contains("main.cpp\t1\tversion\t"), text.contains("Dockerfile\t2\tconf\t")), (header, copy), "{what}: {text}");
            for p in got.delta.pieces {
                if p.text.is_empty() {
                    shadow.remove(&p.path);
                } else {
                    shadow.insert(p.path, p.text.to_string());
                }
            }
            assert_eq!(shadow.values().map(String::as_str).collect::<String>(), text, "{what}: 조각");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 목록에는 있는데 디스크에 없는 파일은 바퀴마다 다시 읽지 않는다(다시 읽으면 늘 '바뀐 파일' 이 되어 30% 셈에도 든다).
    /// 생기면 도장이 생기므로 읽고, 다시 지워지면 한 번 읽어 비운 뒤 그친다
    #[test]
    fn listed_but_missing_files_are_read_once() {
        let specs = crate::spec::load(None).unwrap();
        let root = std::env::temp_dir().join(format!("code-lanes-tsread-absent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        put(&root, "a.py", "from gone import load\nload()\n");
        let list: Vec<String> = ["a.py", "gone.py", "note.txt"].map(String::from).into();
        let none = HashSet::new();
        let mut cache = Cache::default();
        let mut turn = |what: &str, reread: usize| {
            let got = cache.round(&specs, &root, &list, &[], &none, &ReadOpts::default(), &of(None), &mut Laps::default());
            assert_eq!(got.reread, reread, "{what}");
            let (facts, _) = read::read_files(&specs, &root, &list, &ReadOpts::default());
            assert_eq!(cache.table(), report::tsv(&resolve::resolve(&specs, &facts, &of(None), &mut Laps::default())), "{what}");
        };
        turn("처음", 3);
        turn("없는 채", 0);
        put(&root, "gone.py", "def load():\n    pass\n");
        turn("생김", 1);
        std::fs::remove_file(root.join("gone.py")).unwrap();
        turn("다시 없어짐", 1);
        turn("없는 채", 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 어긋난 조각은 이 사용자만 읽는 새 폴더에 남는다. 같은 이름이 미리 있으면(남이 놓아 둔 것) 다른 이름을 만든다
    #[test]
    fn mismatches_are_kept_in_a_new_private_folder() {
        use std::os::unix::fs::PermissionsExt;
        let under = std::env::temp_dir().join(format!("code-lanes-tsread-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&under);
        let taken = under.join(format!("code-lanes-tsread-verify-{}", std::process::id()));
        std::fs::create_dir_all(&taken).unwrap();
        let wrong = [("a.py", "a.py\t1\told\n", ""), ("b.py", "", "b.py\t2\tnew\n")].map(|(p, h, f)| Wrong { path: p.into(), held: h.into(), fresh: f.into() });
        let mut base = None;
        let dir = keep_wrong(&under, &mut base, 3, "changed\tM:a.py", &wrong).unwrap();
        assert_eq!(dir, under.join(format!("code-lanes-tsread-verify-{}-1/3", std::process::id())));
        assert_eq!(std::fs::metadata(dir.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap();
        assert_eq!([read("changed"), read("held.tsv"), read("fresh.tsv")], ["changed\tM:a.py\n", "a.py\t1\told\n", "b.py\t2\tnew\n"]);
        // 다음 바퀴는 같은 폴더 아래
        assert_eq!(keep_wrong(&under, &mut base, 4, "changed", &wrong).unwrap(), dir.with_file_name("4"));
        assert_eq!(std::fs::read_dir(&taken).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&under);
    }

    #[test]
    fn changed_lines_follow_the_resident_protocol() {
        let got = parse_changed("changed\tM:src/a.ts\tA:b c.mjs\tD:x/y.sh\n").unwrap();
        assert_eq!(got, ["src/a.ts", "b c.mjs", "x/y.sh"].map(String::from).into());
        assert!(parse_changed("changed").unwrap().is_empty());
        assert!(parse_changed("change\tM:a").is_err());
        assert!(parse_changed("changed\tX:a").is_err());
        assert!(parse_changed("changed\tM:").is_err());
    }
}
