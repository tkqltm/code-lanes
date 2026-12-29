//! 바뀐 파일만 받아 쓰임 표를 고치는 상태(`serve`). 사실(Facts) · 찾기 표 · 푼 가져오기 · 파일마다 읽은 열쇠 · 파일별 표 조각을 들고 있는다.
//!
//! 한 바퀴(Incr::apply):
//! 1. 바뀐 파일의 옛 · 새 사실을 견줘 더러워진 열쇠를 낸다(dirty.rs). 꼴이 같으면 찾기 표는 손대지 않고, 다르면 그 파일만 빼고 넣는다.
//! 2. 가져오기: 파일이 들고 났거나 꾸러미 설정이 바뀌었으면 전부, 아니면 바뀐 파일 + 가져오기 때 읽은 열쇠가 더러운 파일. 답이 달라진 파일은 Res 를 더럽힌다.
//! 3. 줄: 바뀐 파일 + 가져오기 답이 달라진 파일 + 줄을 만들 때 읽은 열쇠가 더러운 파일 + 새로 emit 에 든 파일. 이것이 emit 파일의
//!    full_pct % 를 넘으면 전부 다시 푼다(표는 고쳐 온 것을 쓴다).
//! 4. 글이 달라진 조각만 낸다.
//!
//! 확인(IncrOpts::verify)을 켜면 그 뒤에 들고 있는 사실로 처음부터 풀어 조각을 견준다. 다르면 조각만 갈지 않고 상태를 새로 짓고,
//! 받는 쪽이 갖고 있던 표에서 고친 표로 가는 조각을 낸다(Delta::healed · wrong).
//!
//! 남의 파일의 부름은 풀이가 읽지 않고 가져오기 풀이는 남의 풀이를 읽지 않으므로, 되돌아 도는 곳 없이 위 차례 한 번이면 된다.
//! 파일 번호는 바뀌지 않는다 — 새 파일은 뒤에 붙이고, 지운 자리는 경로가 빈 것으로 둔다.
//! 낸 표는 파일 번호 차례 · 빈 자리와 상관없이, 같은 파일들을 처음부터 푼 것과 바이트까지 같다(tests/equiv.rs).

use crate::dirty::{self, Contrib, Dirty};
use crate::extract::Facts;
use crate::laps::Laps;
use crate::par;
use crate::report::{self, Tally};
use crate::resolve::{FileFacts, ItemMemo, Res, ResolveOpts, Row};
use crate::spec::Spec;
use crate::tables::{Key, Keys, Tables, View};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

/// 열쇠 갈래의 이름 — 자리가 IncrOpts::mute 의 비트 번호다(tables.rs 의 Key::kind 차례)
#[doc(hidden)]
pub const KEY_KINDS: [&str; 16] = ["dir", "base", "pkg", "prefixes", "pkgtail", "exports", "fam", "package", "holder", "module", "def", "shape", "vars", "res", "line", "pathonly"];

/// 파일 하나의 바뀜
pub struct Change {
    pub path: String,
    /// None = 목록에서 빠짐. 읽지 않고 있다는 것만 아는 파일(--paths)은 `Facts::path_only`, 그 가운데 읽지 않는 파일(`/` 줄)은 `Facts::unread` 도
    pub facts: Option<Facts>,
}

/// 파일 하나의 쓰임 표 조각 — 그 파일에서 쓴 줄들의 글
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub path: String,
    /// 빈 글 = 줄 없음(지운 파일 · emit 에서 빠진 파일 · 줄이 없어진 파일).
    /// 들고 있는 조각과 같은 글을 나눠 쥔다 — 처음 · 전부 다시 푼 바퀴에 표 전체를 한 벌 더 만들지 않게
    pub text: Arc<str>,
}

/// 한 번 고친 결과
#[derive(Debug)]
pub struct Delta {
    /// 글이 달라진 조각만, 경로 차례
    pub pieces: Vec<Piece>,
    /// 가져오기 · 줄을 전부 다시 풀었다
    pub full: bool,
    /// 가져오기를 다시 푼 읽는 파일 수
    pub reimported: usize,
    /// 줄을 다시 푼 파일 수
    pub rerowed: usize,
    /// 확인(IncrOpts::verify)에서 달라 고친 조각 수
    pub healed: usize,
    /// 그 조각들 — 무엇이 어떻게 어긋났는지, 경로 차례
    pub wrong: Vec<Wrong>,
}

/// 확인(IncrOpts::verify)에서 어긋난 조각 하나. 빈 글 = 줄 없음
#[derive(Debug)]
pub struct Wrong {
    pub path: String,
    /// 고쳐 온 글
    pub held: Arc<str>,
    /// 처음부터 푼 글
    pub fresh: Arc<str>,
}

#[derive(Clone, Copy, Debug)]
pub struct IncrOpts {
    /// 가져오기 풀기 · 줄 만들기에 쓸 스레드 수(0 = 저절로)
    pub threads: usize,
    /// 다시 풀 파일이 줄을 내는 파일의 이 % 를 넘으면 전부 다시 푼다(100 = 그 길을 끔)
    pub full_pct: u8,
    /// 바퀴마다 통째로 푼 것과 견준다
    pub verify: bool,
    /// 시험 전용 — 끌 열쇠 갈래(KEY_KINDS 의 자리가 비트). 끈 갈래는 더러워져도 모르는 척한다
    #[doc(hidden)]
    pub mute: u32,
}

impl Default for IncrOpts {
    fn default() -> Self {
        IncrOpts { threads: 0, full_pct: 30, verify: false, mute: 0 }
    }
}

pub struct Incr<'s> {
    specs: &'s [Spec],
    /// 번호 = 자리
    files: Vec<FileFacts>,
    /// 경로 → 번호(지운 자리는 없다)
    ids: HashMap<String, u32>,
    emit: Option<Arc<HashSet<String>>>,
    tables: Tables,
    /// [파일][몫][가져오기] 푼 것
    res: Vec<Vec<Vec<Res>>>,
    /// [파일] 가져오기를 풀며 읽은 열쇠
    ikeys: Vec<Keys>,
    /// [파일] 줄을 만들며 읽은 열쇠(줄을 낸 파일만)
    rkeys: Vec<Keys>,
    /// 쓴 파일 → 그 조각(줄이 있는 파일만). 경로 차례로 이으면 표다
    pieces: BTreeMap<String, Arc<str>>,
    opts: IncrOpts,
}

/// 읽은 파일 · 찾기 표 · 푼 가져오기 — 한 번 도는 풀이(resolve::resolve)가 쓴다. 파일 목록을 쥐는 것은 여기까지고,
/// 푸는 함수(resolve.rs 의 `impl View`)는 View 의 접근자로만 읽는다
pub struct Repo<'a> {
    specs: &'a [Spec],
    files: &'a [FileFacts],
    tables: Tables,
    /// [파일][몫][가져오기] 푼 것
    res: Vec<Vec<Vec<Res>>>,
}

impl<'a> Repo<'a> {
    /// 찾기 표를 만들고 모든 파일의 가져오기를 푼다(파일 하나 = 일 하나, threads 0 = 저절로)
    pub fn new(specs: &'a [Spec], files: &'a [FileFacts], threads: usize, laps: &mut Laps) -> Repo<'a> {
        let tables = Tables::build(specs, files, laps);
        let clock = Instant::now();
        let all: Vec<u32> = (0..files.len() as u32).collect();
        let (res, _) = imports(specs, files, &tables, &all, threads, false);
        laps.add("imports", clock);
        laps.none("local_first");
        Repo { specs, files, tables, res }
    }

    #[cfg(test)]
    fn view(&self) -> View<'_> {
        View::new(self.specs, self.files, &self.tables, &self.res)
    }

    /// 쓴 파일 · 줄의 모든 쓰임 표 줄(rows_of)
    pub fn rows(&self, o: &ResolveOpts, laps: &mut Laps) -> Vec<Row> {
        let ids = (0..self.files.len() as u32).filter(|&i| emitted(o.emit, &self.files[i as usize].path)).collect();
        let (made, _) = rows_of(self.specs, self.files, &self.tables, &self.res, ids, o.threads, false, |rows| rows, laps);
        let mut out = Vec::with_capacity(made.iter().map(|(_, rows)| rows.len()).sum());
        made.into_iter().for_each(|(_, rows)| out.extend(rows));
        out
    }
}

/// 이 경로의 줄을 내는가 — 경로가 빈 자리는 지운 파일이다
fn emitted(emit: Option<&HashSet<String>>, path: &str) -> bool {
    !path.is_empty() && emit.is_none_or(|e| e.contains(path))
}

/// 파일 which 들의 [몫][가져오기] 와, record 면 파일마다 그것을 풀며 읽은 열쇠(파일 하나 = 일 하나, threads 0 = 저절로)
fn imports(specs: &[Spec], files: &[FileFacts], tables: &Tables, which: &[u32], threads: usize, record: bool) -> (Vec<Vec<Vec<Res>>>, Vec<Keys>) {
    let view = || {
        let v = View::new(specs, files, tables, &[]);
        if record {
            v.recording()
        } else {
            v
        }
    };
    par::run(which.len(), threads, view, |v, i| {
        v.begin(which[i]);
        (v.imports_of(), v.take())
    })
    .into_iter()
    .unzip()
}

/// 경로마다 (첫 번호, of 가 만든 것) — 경로 글 차례
type Made<T> = Vec<(u32, T)>;

/// 찾기 표 · 푼 가져오기 → 파일 ids 에서 쓴 줄을 of 에 넘겨 만든 것과, record 면 파일마다 읽은 열쇠. res 는 모든 파일의 것이다.
///
/// 일 하나 = 서로 다른 경로 하나(같은 경로가 목록에 두 번이면 그 번호들을 한 일로). 일마다 정렬 · 겹침 제거한 줄을 일꾼 안에서
/// of 에 넘긴다(글로 만들고 줄을 바로 놓을 수 있게). 낸 것은 경로 글 차례다 — Row 의 첫 칸이 쓴 파일이라 그 차례로 이으면
/// 전체를 한 번에 정렬 · 겹침 제거한 것과 같고, 일이 끝나는 차례 · 목록 차례가 남지 않는다
#[allow(clippy::too_many_arguments)] // 풀이에 드는 것 넷 + 고를 것 넷 + laps
fn rows_of<T: Send>(specs: &[Spec], files: &[FileFacts], tables: &Tables, res: &[Vec<Vec<Res>>], mut ids: Vec<u32>, threads: usize, record: bool, of: impl Fn(Vec<Row>) -> T + Sync, laps: &mut Laps) -> (Made<T>, Vec<(u32, Keys)>) {
    let clock = Instant::now();
    let path = |i: u32| files[i as usize].path.as_str();
    ids.sort_by(|&a, &b| path(a).cmp(path(b)));
    let units: Vec<&[u32]> = ids.chunk_by(|&a, &b| path(a) == path(b)).collect();
    // 부름이 많은 것부터 나눠 준다 — 큰 파일이 맨 뒤에 남지 않게(답에는 영향이 없다)
    let mut todo: Vec<usize> = (0..units.len()).collect();
    todo.sort_by_cached_key(|&u| Reverse(units[u].iter().flat_map(|&i| &files[i as usize].facts.parts).map(|p| p.calls.len()).sum::<usize>()));
    // ItemMemo · 꺼내 본 수는 일꾼마다(ItemMemo 는 (언어, 파일, 이름)의 답 기억이라 어느 일꾼 것이든 답이 같다)
    let view = || {
        let v = View::new(specs, files, tables, res);
        (if record { v.recording() } else { v }, ItemMemo::new())
    };
    let mut done = par::run(todo.len(), threads, view, |(v, memo), j| {
        let u = todo[j];
        let before = v.visited();
        let mut rows: Vec<Row> = units[u]
            .iter()
            .flat_map(|&fi| {
                v.begin(fi);
                v.file_rows(memo)
            })
            .collect();
        rows.sort();
        rows.dedup_by(|a, b| a.from == b.from && a.line == b.line && a.to == b.to && a.name == b.name);
        // 열쇠는 경로 하나 단위 — 같은 경로가 두 번이면 첫 번호에 담는다(그 상태에는 좁혀 풀기를 쓰지 않는다)
        (u, of(rows), v.visited() - before, v.take())
    });
    done.sort_unstable_by_key(|d| d.0);
    let mut out = Vec::with_capacity(done.len());
    let mut keys = Vec::new();
    for (u, made, visited, read) in done {
        out.push((units[u][0], made));
        laps.defs_visited += visited;
        if record {
            keys.push((units[u][0], read));
        }
    }
    laps.files_resolved += units.len();
    laps.add("rows", clock);
    // 정렬 · 겹침 제거 · emit 거르기는 위에서 함께 했다
    for name in ["sort", "dedup", "emit"] {
        laps.none(name);
    }
    (out, keys)
}

/// 줄들(경로 하나의 것) → 조각 글
fn text_of(rows: &[Row]) -> Arc<str> {
    report::tsv(rows).into()
}

/// 달라진 조각(없어진 것은 빈 글), 경로 차례
fn diff(old: &BTreeMap<String, Arc<str>>, new: &BTreeMap<String, Arc<str>>) -> Vec<Piece> {
    let gone = old.keys().filter(|k| !new.contains_key(*k)).map(|k| Piece { path: k.clone(), text: "".into() });
    let changed = new.iter().filter(|(k, v)| old.get(*k) != Some(*v)).map(|(k, v)| Piece { path: k.clone(), text: v.clone() });
    let mut out: Vec<Piece> = gone.chain(changed).collect();
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// 바뀐 번호 → 바뀌기 앞의 것(None = 새 파일)
type Before = BTreeMap<u32, Option<FileFacts>>;

impl<'s> Incr<'s> {
    /// 처음 — 전부 푼다. 함께 내는 것은 요약에 쓰는 줄 수뿐이다(줄은 일꾼 안에서 조각 글로 만들고 놓는다).
    /// files 에 같은 경로가 두 번 있으면 sites 처럼 풀지만, 그 상태에는 apply 를 쓰지 않는다(바뀜이 경로로 오기 때문).
    /// emit 은 `HashSet` 이나 그것의 `Arc`
    pub fn new<E: Into<Arc<HashSet<String>>>>(specs: &'s [Spec], files: Vec<FileFacts>, emit: Option<E>, o: IncrOpts, laps: &mut Laps) -> (Incr<'s>, Tally) {
        let emit = emit.map(Into::into);
        let tables = Tables::build(specs, &files, laps);
        let ids = files.iter().enumerate().filter(|(_, f)| !f.path.is_empty()).map(|(i, f)| (f.path.clone(), i as u32)).collect();
        let n = files.len();
        let mut me = Incr { specs, files, ids, emit, tables, res: vec![Vec::new(); n], ikeys: vec![Keys::default(); n], rkeys: vec![Keys::default(); n], pieces: BTreeMap::new(), opts: o };
        let clock = Instant::now();
        let all: Vec<u32> = (0..n as u32).collect();
        me.reimport(&all, &mut Dirty::new(0));
        laps.add("imports", clock);
        laps.none("local_first");
        let todo = (0..n as u32).filter(|&i| emitted(me.emit.as_deref(), &me.files[i as usize].path)).collect();
        let made = me.rerow(todo, |rows| (text_of(&rows), report::tally(&rows)), laps);
        laps.none("free-repo"); // 처음에는 놓을 앞 것이 없다
        let clock = Instant::now();
        let mut tally = Tally::new();
        for (i, (text, counted)) in made {
            counted.into_iter().for_each(|(k, v)| *tally.entry(k).or_default() += v);
            if !text.is_empty() {
                me.pieces.insert(me.files[i as usize].path.clone(), text);
            }
        }
        laps.add("tsv", clock);
        (me, tally)
    }

    /// 바뀐 파일들을 받아 표를 고친다. emit 은 지금의 것(None = 모두) — 앞 바퀴와 같은 `Arc` 면 견주는 값이 들지 않는다
    pub fn apply<E: Into<Arc<HashSet<String>>>>(&mut self, changes: Vec<Change>, emit: Option<E>, laps: &mut Laps) -> Delta {
        // 확인을 켰으면 받는 쪽이 지금 갖고 있는 조각을 둔다(글은 나눠 쥐어 값이 적다)
        let sent = self.opts.verify.then(|| self.pieces.clone());
        let mut delta = self.narrow(changes, emit.map(Into::into), laps);
        if let Some(sent) = sent {
            self.verify(&sent, &mut delta, laps);
        }
        delta
    }

    /// apply 의 좁혀 풀기
    fn narrow(&mut self, changes: Vec<Change>, emit: Option<Arc<HashSet<String>>>, laps: &mut Laps) -> Delta {
        let same_emit = emit == self.emit;
        // 1. 사실을 갈아 끼우고, 옛 · 새를 견줘 더러운 열쇠를 모으고, 꼴이 달라진 파일만 표에서 갈아 넣는다
        let clock = Instant::now();
        let mut old = Before::new();
        for c in changes {
            self.put(c, &mut old);
        }
        let mut dirty = Dirty::new(self.opts.mute);
        let (retable, all_imports, regwt) = self.compare(&old, &mut dirty);
        if retable.is_empty() {
            laps.add("tables", clock);
            laps.none("tails");
            laps.none("prefixes");
        } else {
            let learned = self.tables.learned();
            for &id in &retable {
                if let Some(Some(was)) = old.get(&id) {
                    self.tables.remove(self.specs, id, was);
                }
                self.tables.add(self.specs, id, &self.files[id as usize]); // 지운 자리면 아무 일도 안 한다
            }
            laps.add("tables", clock);
            self.tables.settle(self.specs, &self.files, laps);
            self.tables.dirty_since(&learned, &mut dirty);
        }

        // 2. 가져오기
        let clock = Instant::now();
        let n = self.files.len();
        let redo: Vec<u32> = if all_imports {
            (0..n as u32).collect()
        } else {
            let d = dirty.keys();
            (0..n as u32).filter(|i| old.contains_key(i) || dirty::hits(&self.ikeys[*i as usize], d)).collect()
        };
        let res_changed = self.reimport(&redo, &mut dirty);
        let mut reimported = redo.iter().filter(|&&i| self.is_read(i)).count();

        // 3. 줄을 다시 풀 파일
        let d = dirty.keys();
        let mut todo = Vec::new();
        let mut total = 0;
        for (i, f) in self.files.iter().enumerate() {
            let i = i as u32;
            if !self.is_read(i) || !emitted(emit.as_deref(), &f.path) {
                continue;
            }
            total += 1;
            if old.contains_key(&i) || (!same_emit && !emitted(self.emit.as_deref(), &f.path)) || res_changed.binary_search(&i).is_ok() || dirty::hits(&self.rkeys[i as usize], d) {
                todo.push(i);
            }
        }
        // gwt.xml 선언이 바뀌면 누가 무엇을 보는지가 통째로 달라진다 — 열쇠로 좁히지 않는다
        let full = regwt || todo.len() * 100 > total * usize::from(self.opts.full_pct);
        if full {
            let all: Vec<u32> = (0..n as u32).collect();
            if !all_imports {
                self.reimport(&all, &mut dirty);
            }
            reimported = all.iter().filter(|&&i| self.is_read(i)).count();
            todo = all.into_iter().filter(|&i| self.is_read(i) && emitted(emit.as_deref(), &self.files[i as usize].path)).collect();
        }
        laps.add("imports", clock);
        laps.none("local_first");
        let rerowed = todo.len();
        let made = self.rerow(todo, |rows| text_of(&rows), laps);
        let clock = Instant::now();
        drop(old);
        laps.add("free-repo", clock);

        // 4. 달라진 조각
        let clock = Instant::now();
        let mut pieces = Vec::new();
        for (i, text) in made {
            let path = &self.files[i as usize].path;
            let changed = if text.is_empty() { self.pieces.remove(path).is_some() } else { self.pieces.get(path) != Some(&text) };
            if changed {
                if !text.is_empty() {
                    self.pieces.insert(path.clone(), text.clone());
                }
                pieces.push(Piece { path: path.clone(), text });
            }
        }
        // 지웠거나 · 경로만 알게 됐거나 · emit 에서 빠진 파일의 조각은 비운다
        let gone: Vec<String> = self.pieces.keys().filter(|p| !self.ids.get(*p).is_some_and(|&i| self.is_read(i) && emitted(emit.as_deref(), p))).cloned().collect();
        for path in gone {
            self.pieces.remove(&path);
            pieces.push(Piece { path, text: "".into() });
        }
        pieces.sort_by(|a, b| a.path.cmp(&b.path));
        if !same_emit {
            for (f, keys) in self.files.iter().zip(&mut self.rkeys) {
                if !emitted(emit.as_deref(), &f.path) {
                    *keys = Keys::default();
                }
            }
            self.emit = emit;
        }
        laps.add("tsv", clock);
        Delta { pieces, full, reimported, rerowed, healed: 0, wrong: Vec::new() }
    }

    /// 들고 있는 사실로 처음부터 풀어 조각을 견준다. 다르면 조각만 갈지 않고 상태째 새로 짓는다 — 표 · 열쇠 · 푼 것이 틀린 채 남지 않게.
    /// sent = 바퀴 앞의 조각(받는 쪽이 갖고 있는 것) — delta 는 거기서 고친 표로 간다
    fn verify(&mut self, sent: &BTreeMap<String, Arc<str>>, delta: &mut Delta, laps: &mut Laps) {
        let clock = Instant::now();
        let none = || Arc::<str>::from("");
        let wrong: Vec<Wrong> = diff(&self.pieces, &self.fresh_pieces()).into_iter().map(|p| Wrong { held: self.pieces.get(&p.path).cloned().unwrap_or_else(none), fresh: p.text, path: p.path }).collect();
        if !wrong.is_empty() {
            // 빈 자리(지운 파일)는 빼고 — 번호가 새로 매겨진다
            let files = std::mem::take(&mut self.files).into_iter().filter(|f| !f.path.is_empty()).collect();
            *self = Incr::new(self.specs, files, self.emit.take(), self.opts, &mut Laps::default()).0;
            delta.pieces = diff(sent, &self.pieces);
            delta.full = true;
            delta.healed = wrong.len();
            delta.wrong = wrong;
        }
        laps.add("verify", clock);
    }

    /// 들고 있는 사실 · 지금의 emit 으로 처음부터 푼 조각 — 표 · 푼 가져오기를 새로 만든다(sites 와 같은 길)
    fn fresh_pieces(&self) -> BTreeMap<String, Arc<str>> {
        let threads = self.opts.threads;
        let repo = Repo::new(self.specs, &self.files, threads, &mut Laps::default());
        let ids = (0..self.files.len() as u32).filter(|&i| emitted(self.emit.as_deref(), &self.files[i as usize].path)).collect();
        let (made, _) = rows_of(self.specs, &self.files, &repo.tables, &repo.res, ids, threads, false, |rows| text_of(&rows), &mut Laps::default());
        made.into_iter().filter(|(_, text)| !text.is_empty()).map(|(i, text)| (self.files[i as usize].path.clone(), text)).collect()
    }

    /// 읽는 파일인가 — 지운 자리도, 있다는 것만 아는 파일도 아니다
    fn is_read(&self, i: u32) -> bool {
        let f = &self.files[i as usize];
        !f.path.is_empty() && !f.facts.path_only
    }

    /// 사실만 갈아 끼우고 앞의 것을 적어 둔다(한 번에 같은 경로가 두 번 오면 맨 처음 것)
    fn put(&mut self, c: Change, before: &mut Before) {
        if c.path.is_empty() {
            return;
        }
        match (self.ids.get(&c.path).copied(), c.facts) {
            (Some(id), Some(facts)) => {
                let was = std::mem::replace(&mut self.files[id as usize], FileFacts { path: c.path, facts });
                before.entry(id).or_insert(Some(was));
            }
            (None, Some(facts)) => {
                let id = self.files.len() as u32;
                self.ids.insert(c.path.clone(), id);
                self.files.push(FileFacts { path: c.path, facts });
                self.res.push(Vec::new());
                self.ikeys.push(Keys::default());
                self.rkeys.push(Keys::default());
                before.insert(id, None);
            }
            (Some(id), None) => {
                self.ids.remove(&c.path);
                let was = std::mem::replace(&mut self.files[id as usize], FileFacts { path: String::new(), facts: Facts::default() });
                self.rkeys[id as usize] = Keys::default();
                before.entry(id).or_insert(Some(was));
            }
            (None, None) => {}
        }
    }

    /// 바뀐 파일마다 옛 · 새를 견줘 더러운 열쇠를 모은다(저장소 전체에서 배우는 값은 표를 고친 뒤에).
    /// (표에서 갈아 넣을 번호, 가져오기를 전부 다시 풀어야 하는가, GWT 모듈 선언이 달라졌는가)
    fn compare(&self, before: &Before, dirty: &mut Dirty) -> (Vec<u32>, bool, bool) {
        let mut retable = Vec::new();
        let mut all_imports = false;
        let mut regwt = false;
        let empty = Facts::default();
        for (&id, was) in before {
            let was = was.as_ref();
            let now = Some(&self.files[id as usize]).filter(|f| !f.path.is_empty());
            // 파일이 들고 남 · 읽는 파일 · 경로만 아는 파일 · 읽지 않는 파일이 서로 바뀜 · 꾸러미 설정 · 가져오기 별칭 — 어느 파일의 가져오기든 답이 달라질 수 있다
            let member = |f: Option<&FileFacts>| f.map(|f| (f.facts.path_only, f.facts.unread, f.facts.manifest.clone(), f.facts.alias.clone()));
            let declared = was.and_then(|f| f.facts.gwt.as_ref()) != now.and_then(|f| f.facts.gwt.as_ref());
            regwt |= declared;
            let moved = declared || member(was) != member(now);
            all_imports |= moved;
            if moved || was.map(dirty::shape_sig) != now.map(dirty::shape_sig) {
                retable.push(id);
                if was.is_some() {
                    dirty.add(Key::Shape(id));
                }
            }
            let contrib = |f: Option<&FileFacts>| f.map_or_else(Contrib::default, |f| dirty::contrib(self.specs, f));
            dirty::changed_keys(&contrib(was), &contrib(now), dirty);
            let Some(was) = was else { continue };
            if now.map(dirty::vars_sig) != Some(dirty::vars_sig(was)) {
                dirty.add(Key::Vars(id));
            }
            match now {
                None => dirty.add(Key::Res(id)),
                // 들고 남(None)은 그 파일을 가리키게 한 다른 열쇠가 안다 — 여기는 읽는 파일 ↔ 경로만 아는 파일
                Some(now) if now.facts.path_only != was.facts.path_only => dirty.add(Key::PathOnly(id)),
                Some(_) => {}
            }
            for line in dirty::moved_lines(self.specs, &was.facts, now.map_or(&empty, |f| &f.facts)) {
                dirty.add(Key::Line(id, line));
            }
        }
        (retable, all_imports, regwt)
    }

    /// which 의 가져오기를 다시 푼다. 답이 달라진 번호(which 차례)를 내고 그 Res 를 더럽힌다
    fn reimport(&mut self, which: &[u32], dirty: &mut Dirty) -> Vec<u32> {
        let (res, keys) = imports(self.specs, &self.files, &self.tables, which, self.opts.threads, true);
        let mut changed = Vec::new();
        for ((&i, res), keys) in which.iter().zip(res).zip(keys) {
            if self.res[i as usize] != res {
                dirty.add(Key::Res(i));
                changed.push(i);
                self.res[i as usize] = res;
            }
            self.ikeys[i as usize] = keys;
        }
        changed
    }

    /// todo 의 줄을 다시 만들어 of 에 넘기고 읽은 열쇠를 갈아 끼운다
    fn rerow<T: Send>(&mut self, todo: Vec<u32>, of: impl Fn(Vec<Row>) -> T + Sync, laps: &mut Laps) -> Made<T> {
        let (made, keys) = rows_of(self.specs, &self.files, &self.tables, &self.res, todo, self.opts.threads, true, of, laps);
        for (i, read) in keys {
            self.rkeys[i as usize] = read;
        }
        made
    }

    /// 시험 전용 — 끌 열쇠 갈래를 바꾼다(IncrOpts::mute)
    #[doc(hidden)]
    pub fn set_mute(&mut self, mute: u32) {
        self.opts.mute = mute;
    }

    /// 들고 있는 열쇠 수 (가져오기, 줄)
    pub fn keys_held(&self) -> (usize, usize) {
        let count = |k: &[Keys]| k.iter().map(|k| k.len()).sum();
        (count(&self.ikeys), count(&self.rkeys))
    }

    /// 지금의 표 전체
    pub fn table(&self) -> String {
        let mut out = String::with_capacity(self.texts().map(str::len).sum());
        self.texts().for_each(|p| out.push_str(p));
        out
    }

    /// 조각 글들, 경로 차례 — 이으면 table() 이다(표를 한 벌 더 만들지 않고 파일에 쓸 때)
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        self.pieces.values().map(|p| &**p)
    }

    /// 들고 있는 파일들(번호 차례, 지운 자리는 경로가 빔)
    pub fn files(&self) -> &[FileFacts] {
        &self.files
    }

    /// 통째로 지은 상태의 바뀜 — old 의 조각에서 이 표로(처음 바퀴, 목록에 같은 경로가 두 번 든 바퀴)
    pub(crate) fn whole_delta(&self, old: &BTreeMap<String, Arc<str>>) -> Delta {
        let read = || (0..self.files.len() as u32).filter(|&i| self.is_read(i));
        let rerowed = read().filter(|&i| emitted(self.emit.as_deref(), &self.files[i as usize].path)).count();
        Delta { pieces: diff(old, &self.pieces), full: true, reimported: read().count(), rerowed, healed: 0, wrong: Vec::new() }
    }

    /// 상태를 버리며 (경로 → 사실, 조각) 을 낸다 — 통째로 다시 지을 때 안 바뀐 파일의 사실을 옮겨 쓴다
    pub(crate) fn into_parts(self) -> (HashMap<String, Facts>, BTreeMap<String, Arc<str>>) {
        (self.files.into_iter().filter(|f| !f.path.is_empty()).map(|f| (f.path, f.facts)).collect(), self.pieces)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::{self, Worker};
    use crate::tables::Key;
    use crate::spec;
    use std::fmt::Write;

    /// 모듈 안 이름 찾기의 답 기억(ItemMemo)에 맞아도 그 찾기가 읽은 열쇠가 그 파일의 것으로 적힌다 —
    /// 안 그러면 둘째로 푼 파일은 모듈이 바뀌어도 다시 풀리지 않는다
    #[test]
    fn memo_hit_records_the_same_keys() {
        let specs = spec::load(None).unwrap();
        let texts = [("pkg/__init__.py", "from .impl import thing\n"), ("pkg/impl.py", "def thing():\n    pass\n"), ("a.py", "from pkg import thing\n"), ("b.py", "from pkg import thing\n")];
        let files = read(&specs, &texts.map(|(p, t)| (p.to_string(), t.to_string())));
        let repo = Repo::new(&specs, &files, 1, &mut Laps::default());
        let keys_in = |order: [u32; 2]| -> BTreeMap<u32, Keys> {
            let v = repo.view().recording();
            let mut memo = ItemMemo::new();
            order
                .into_iter()
                .map(|fi| {
                    v.begin(fi);
                    let rows = v.file_rows(&mut memo);
                    assert_eq!(rows.len(), 1, "가져오기 줄 하나 — 답 기억을 지나는 길");
                    assert_eq!(rows[0].to, "pkg/impl.py");
                    (fi, v.take())
                })
                .collect()
        };
        let (ab, ba) = (keys_in([2, 3]), keys_in([3, 2]));
        assert_eq!(ab, ba, "푸는 차례에 따라 열쇠가 다르다");
        for fi in [2, 3] {
            for key in [Key::Shape(0), Key::Shape(1), Key::Res(0)] {
                assert!(ab[&fi].binary_search(&key.id()).is_ok(), "{fi}: {key:?} 가 안 적혔다");
            }
            assert!(ab[&fi].windows(2).all(|w| w[0] < w[1]), "열쇠는 정렬 · 겹침 없음");
        }
    }

    fn read(specs: &[Spec], files: &[(String, String)]) -> Vec<FileFacts> {
        let mut w = Worker::default();
        files.iter().map(|(path, src)| FileFacts { path: path.clone(), facts: extract::extract(&mut w, specs, spec::pick(specs, path, src).unwrap(), src, 0, 0).unwrap() }).collect()
    }

    /// head 와 tail 사이에 같은 줄 500개
    fn calls(head: &str, call: &str, tail: &str) -> String {
        let mut s = head.to_string();
        for _ in 0..500 {
            writeln!(s, "{call}").unwrap();
        }
        s + tail
    }

    /// `get` 을 정의한 파일이 언어마다 1,000개일 때, 부름 하나를 풀며 꺼내 보는 정의는 몇 개뿐이어야 한다
    #[test]
    fn common_names_do_not_rescan_the_bucket() {
        let specs = spec::load(None).unwrap();
        let mut files: Vec<(String, String)> = Vec::new();
        for i in 1..=1000 {
            files.push((format!("p{i}/C{i}.java"), format!("package p{i};\npublic class C{i} {{\n    public Object get() {{ return null; }}\n}}\n")));
            files.push((format!("m{i}.py"), "def get():\n    return 1\n".into()));
            files.push((format!("rb/r{i}.rb"), "def get\n  1\nend\n".into()));
            files.push((format!("pl/C{i}.pm"), format!("package C{i};\nsub get {{\n    return 1;\n}}\n1;\n")));
        }
        let java = |name: &str, imports: &str, decl: &str, params: &str, call: &str| (format!("q/{name}.java"), calls(&format!("package q;\n{imports}class {name} {decl}{{\n  void r({params}) {{\n"), call, "  }\n}\n"));
        // (부르는 파일, 500 줄이 모두 이 방식으로 나와야 한다 · None = 줄이 없어야 한다)
        let shapes: Vec<((String, String), Option<&str>)> = vec![
            (java("Q1", "", "", "", "    C1.get();"), Some("qualified")),
            (java("Q2", "import p1.C1;\n", "", "C1 c", "    c.get();"), Some("typed-var-strict")),
            (java("Q3", "", "extends C1 ", "", "    get();"), Some("inherited")),
            (("run.py".into(), calls("from m1 import get\n\ndef run():\n", "    get()", "")), Some("item")),
            (("pl/Q4.pm".into(), calls("package Q4;\nuse parent 'C1';\nsub r {\n    my $self = shift;\n", "    $self->SUPER::get();", "}\n1;\n")), Some("inherited")),
            (java("Q5", "", "", "", "    x.get();"), None),
            (java("Q6", "", "", "", "    get();"), None),
            (java("Q7", "", "", "", "    get(1);"), None),
            (("rb/caller.rb".into(), calls("def run_all\n", "  get()", "end\n")), None),
        ];
        visits_stay_small(&specs, files, shapes);
    }

    /// files 에 부르는 파일들(shapes)을 더해 읽고, 부르는 파일마다 그 결과(방식 · 줄 없음)와 꺼내 본 정의 수(부름의 10배 이하)를 본다
    fn visits_stay_small(specs: &[Spec], mut files: Vec<(String, String)>, shapes: Vec<((String, String), Option<&str>)>) {
        let first = files.len();
        files.extend(shapes.iter().map(|(f, _)| f.clone()));
        let facts = read(specs, &files);
        let repo = Repo::new(specs, &facts, 0, &mut Laps::default());
        let mut visited = 0;
        let mut over = Vec::new();
        for (i, ((path, _), want)) in shapes.iter().enumerate() {
            let fi = (first + i) as u32;
            let parsed: usize = facts[fi as usize].facts.parts.iter().map(|p| p.calls.len()).sum();
            assert!(parsed >= 500, "{path}: 부름 {parsed}개만 읽혔다");
            let v = repo.view();
            v.begin(fi);
            // Builder 를 만드는 줄(Q4 의 익명 클래스)은 묻는 부름이 아니다
            let rows: Vec<Row> = v.file_rows(&mut ItemMemo::new()).into_iter().filter(|r| r.kind == "call" && r.name != "Builder").collect();
            match want {
                Some(s) => assert!(rows.len() == 500 && rows.iter().all(|r| r.strategy == *s), "{path}: {s} 500줄이어야 한다 — {}줄, 첫 줄 {:?}", rows.len(), rows.first()),
                None => assert!(rows.is_empty(), "{path}: 줄이 없어야 한다 — {:?}", rows.first()),
            }
            if v.visited() > 10 * parsed as u64 {
                over.push(format!("{path}: 부름 {parsed}개에 {}개", v.visited()));
            }
            visited += v.visited();
        }
        assert!(over.is_empty(), "흔한 이름의 묶음을 부름마다 다시 훑는다 — {over:#?}");
        // Laps.defs_visited 는 그 셈을 모두 더한 것
        let mut laps = Laps::default();
        repo.rows(&ResolveOpts::default(), &mut laps);
        assert!(laps.defs_visited >= visited && visited > 0, "{} < {visited}", laps.defs_visited);
    }

    /// 클래스 이름이 흔해도(파일 1,000개가 `Builder`) 적어 둔 타입 · 주인의 부모를 부름마다 다시 찾지 않는다
    #[test]
    fn common_class_names_are_looked_up_once_per_file() {
        let specs = spec::load(None).unwrap();
        let mut files: Vec<(String, String)> = Vec::new();
        for i in 1..=1000 {
            files.push((format!("p{i}/Builder.java"), format!("package p{i};\npublic class Builder {{\n    public void build() {{ }}\n}}\n")));
            files.push((format!("pl/B{i}.pm"), "package Thing;\nsub id {\n    return 1;\n}\n1;\n".into()));
        }
        files.push(("q/Mid.java".into(), "package q;\nimport p1.Builder;\npublic class Mid extends Builder {\n    public void deep() { }\n}\n".into()));
        files.push(("pl/C1.pm".into(), "package C1;\nsub get {\n    return 1;\n}\n1;\n".into()));
        let shapes: Vec<((String, String), Option<&str>)> = vec![
            // 적어 둔 타입(Builder) 풀기
            (("q/Q1.java".into(), calls("package q;\nimport p1.Builder;\nclass Q1 {\n  void r(Builder b) {\n", "    b.build();", "  }\n}\n")), Some("typed-var")),
            // 인자 수가 안 맞아 6 대까지 더 오르는 부모 찾기
            (("q/Q2.java".into(), calls("package q;\nclass Q2 extends Mid {\n  void r() {\n", "    deep(1);", "  }\n}\n")), None),
            // 주인(Thing)의 바로 위 부모 찾기
            (("pl/Q3.pm".into(), calls("package Thing;\nuse parent 'C1';\nsub r {\n    my $self = shift;\n", "    $self->SUPER::get();", "}\n1;\n")), Some("inherited")),
            // 익명 클래스 몸의 부름 — 머리에 적은 흔한 타입 이름을 부름마다 다시 풀지 않는다
            (("q/Q4.java".into(), calls("package q;\nimport p1.Builder;\nclass Q4 {\n  Object o = new Builder() {\n    void r() {\n", "      build();", "    }\n  };\n}\n")), Some("inherited")),
        ];
        visits_stay_small(&specs, files, shapes);
    }
}
