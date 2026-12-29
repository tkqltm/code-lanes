//! 찾기 표 — 읽은 파일 전부에서 만들고(build), 그 뒤로는 바뀐 파일만 빼고 넣어 고친다(remove · add · settle).
//! 풀 때(resolve.rs)는 View 의 접근자로만 읽는다(표의 칸은 이 파일 밖에서 안 보인다).
//! 표는 글을 스스로 갖는다(파일 목록에서 빌리지 않는다). 번호 목록은 번호 차례를 지키고, 빈 항목은 남기지 않는다 —
//! 고쳐 온 표가 새로 지은 표와 같아야 한다(빈 `holders` 가 남으면 `Some(빈 것)` 이 되어 답이 달라진다).
//! 접근자는 열쇠 하나를 받아 그 몫만 낸다 — 표 전체를 도는 것은 만들 때뿐이라, 풀면서 "어느 열쇠 · 어느 파일을 읽었나"를 View 에 적어 둘 수 있다.
//! 이름 하나의 정의 묶음(Bucket)에는 담는 곳별 · 꼬리 이름별 · 파일별 요약을 둔다 — 흔한 이름(`get`)을 부름마다 통째로 다시 훑지 않게.
//! 파일 번호(u32)는 목록 자리다. 경로가 빈 자리는 지운 파일이라 표에 들지 않는다.

use crate::dirty::Dirty;
use crate::extract::{Arm, Def, Facts, Import, Lazy, Part, GLOBAL};
use crate::alias::Aliases;
use crate::pkgjson::Packages;
use crate::gwt::Gwt;
use crate::laps::Laps;
use crate::resolve::{dir_of, mod_segs, msep_of, FileFacts, Res};
use crate::spec::{Kind, Spec};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DefRef {
    pub file: u32,
    pub part: u16,
    pub def: u32,
}

/// 꼬리 이름 요약이 정의마다 들고 있는 것
pub(crate) struct DefInfo {
    /// 꾸러미 조각 뒤에 담는 곳 조각을 이은 열쇠들(빈 조각은 뺀다)
    pub full: Vec<String>,
    /// full 뒤쪽에서 담는 곳 조각이 몇 개인가
    pub cont: usize,
}

/// 꼬리 이름 하나의 정의들과, 같은 자리의 그 조각들
type Tail = (Vec<DefRef>, Vec<DefInfo>);

/// 이름 열쇠 하나의 정의들과 그 요약. 요약은 처음 물을 때 한 번만 만들고(여러 일꾼이 함께 물어도), 묶음이 바뀌면 비운다.
/// 열쇠는 정의한 언어의 key 로 만든다 — 한 언어 무리는 큰 · 작은 글자를 똑같이 가린다(resolve.rs 시험 family_members_agree_on_case)
#[derive(Default)]
struct Bucket {
    /// 파일 번호 · 몫 · 정의 차례
    all: Vec<DefRef>,
    /// 담는 곳 끝 이름 열쇠(없으면 "") → 정의들(all 차례)
    by_owner: OnceLock<HashMap<String, Vec<DefRef>>>,
    /// (꾸러미 + 담는 곳)의 마지막 조각(없으면 "") → 정의들(all 차례)과 그 조각들
    by_tail: OnceLock<HashMap<String, Tail>>,
    /// 파일마다 하나 고른 메서드 — [class_methods 거짓, 참]. c · cpp 처럼 한 무리가 두 뜻을 함께 쓰니 칸이 따로다
    methods: [OnceLock<Vec<DefRef>>; 2],
}

/// 묶음 안의 차례
fn at(d: &DefRef) -> (u32, u16, u32) {
    (d.file, d.part, d.def)
}

impl Bucket {
    /// 차례를 지켜 넣는다(build 는 늘 맨 뒤다)
    fn insert(&mut self, d: DefRef) {
        match self.all.last() {
            Some(last) if at(last) > at(&d) => {
                let i = self.all.partition_point(|x| at(x) < at(&d));
                self.all.insert(i, d);
            }
            _ => self.all.push(d),
        }
        self.forget();
    }

    fn remove_file(&mut self, file: u32) {
        let from = self.all.partition_point(|d| d.file < file);
        let to = from + self.all[from..].partition_point(|d| d.file == file);
        self.all.drain(from..to);
        self.forget();
    }

    /// 요약을 비운다 — 정의가 그대로여도 자리 번호가 밀렸을 수 있다
    fn forget(&mut self) {
        self.by_owner.take();
        self.by_tail.take();
        self.methods.iter_mut().for_each(|m| {
            m.take();
        });
    }

    fn owners(&self, specs: &[Spec], files: &[FileFacts]) -> &HashMap<String, Vec<DefRef>> {
        self.by_owner.get_or_init(|| {
            let mut out: HashMap<String, Vec<DefRef>> = HashMap::new();
            for &d in &self.all {
                let part = &files[d.file as usize].facts.parts[d.part as usize];
                let owner = part.defs[d.def as usize].container.rsplit('.').next().unwrap_or("");
                out.entry(specs[part.lang].key(owner)).or_default().push(d);
            }
            out
        })
    }

    fn tails(&self, specs: &[Spec], files: &[FileFacts]) -> &HashMap<String, Tail> {
        self.by_tail.get_or_init(|| {
            let mut out: HashMap<String, Tail> = HashMap::new();
            for &d in &self.all {
                let part = &files[d.file as usize].facts.parts[d.part as usize];
                let spec = &specs[part.lang];
                let keys = |s: &str| s.split('.').filter(|x| !x.is_empty()).map(|x| spec.key(x)).collect::<Vec<String>>();
                let mut full = part.package.as_deref().map(keys).unwrap_or_default();
                let cont = keys(&part.defs[d.def as usize].container);
                let n = cont.len();
                full.extend(cont);
                let e = out.entry(full.last().cloned().unwrap_or_default()).or_default();
                e.0.push(d);
                e.1.push(DefInfo { full, cont: n });
            }
            out
        })
    }

    fn picked(&self, files: &[FileFacts], class_methods: bool) -> &[DefRef] {
        self.methods[class_methods as usize].get_or_init(|| {
            let def = |d: &DefRef| &files[d.file as usize].facts.parts[d.part as usize].defs[d.def as usize];
            let pick = |group: &[DefRef]| -> Option<DefRef> {
                if class_methods {
                    group.iter().copied().find(|d| def(d).kind == Kind::Method && !def(d).top)
                } else {
                    group.iter().copied().filter(|d| def(d).kind.callable() && def(d).kind != Kind::Element).min_by_key(|d| !def(d).top).filter(|d| def(d).kind == Kind::Method)
                }
            };
            self.all.chunk_by(|a, b| a.file == b.file).filter_map(pick).collect()
        })
    }
}

/// 풀면서 읽은 것 하나 — 접근자가 **들어오는 순간**, 답이 있든 없든 적는다(없는 이름을 물은 파일이 새 정의를 보게).
/// 그것이 바뀌면 적은 파일을 다시 푼다. 들고 있는 것은 글이 아니라 (갈래, 인자)의 u32 해시(id)다 — 겹치면 쓸데없이 더 풀 뿐 놓치지 않는다
#[derive(Clone, Copy, Debug)]
pub(crate) enum Key<'a> {
    /// 폴더에 파일이 들거나 남(file · unread_file · dir_files)
    Dir(&'a str),
    /// 그 파일 이름(작은 글자)의 파일이 들거나 남(base_files)
    Base(&'a str),
    /// 꾸러미 파일의 이름 · 자리(pkg_dirs)
    Pkg(&'a str),
    /// (무리) 배운 앞머리(prefixes)
    Prefixes(&'a str),
    /// (무리, 이름) 꾸러미 이름의 뒤 조각인가(is_pkg_tail)
    PkgTail(&'a str, &'a str),
    /// 저장소에 다시 내보내기가 있는가(any_export)
    Exports,
    /// (무리) 그 언어 무리가 있는가(fam)
    Fam(&'a str),
    /// (무리, 꾸러미) 그 꾸러미의 파일들(package)
    Package(&'a str, &'a str),
    /// (무리, 이름) 그 이름의 담는 정의가 있는 파일들(holders)
    Holder(&'a str, &'a str),
    /// (무리, 한정 이름) 그 모듈의 파일들 · 이름공간인가(module)
    Module(&'a str, &'a str),
    /// (무리, 이름) 그 이름 정의들의 줄 아닌 것(defs* · methods)
    Def(&'a str, &'a str),
    /// 남의 파일의 꼴(other)
    Shape(u32),
    /// 남의 파일의 vars(vars_of)
    Vars(u32),
    /// 남의 파일의 푼 가져오기(res_of)
    Res(u32),
    /// (파일, 줄) 그 줄의 정의(def_line)
    Line(u32, u32),
    /// 읽는 파일인가 있다는 것만 아는 파일(--paths)인가(path_only). 꼴(Shape)에 넣지 않는다 — 가져오기 줄마다 과녁의 이것을 읽어,
    /// 꼴에 넣으면 과녁에 정의 하나만 늘어도 가져오는 파일이 모두 다시 풀린다
    PathOnly(u32),
}

impl Key<'_> {
    /// 갈래 번호
    pub(crate) fn kind(self) -> u8 {
        match self {
            Key::Dir(_) => 0,
            Key::Base(_) => 1,
            Key::Pkg(_) => 2,
            Key::Prefixes(_) => 3,
            Key::PkgTail(..) => 4,
            Key::Exports => 5,
            Key::Fam(_) => 6,
            Key::Package(..) => 7,
            Key::Holder(..) => 8,
            Key::Module(..) => 9,
            Key::Def(..) => 10,
            Key::Shape(_) => 11,
            Key::Vars(_) => 12,
            Key::Res(_) => 13,
            Key::Line(..) => 14,
            Key::PathOnly(_) => 15,
        }
    }

    /// (갈래, 인자)의 해시(FNV-1a) — 프로세스가 달라도 같다
    pub(crate) fn id(self) -> u32 {
        fn mix(h: u64, bytes: &[u8]) -> u64 {
            bytes.iter().fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
        }
        let h = mix(0xcbf2_9ce4_8422_2325, &[self.kind()]);
        let h = match self {
            Key::Exports => h,
            Key::Dir(a) | Key::Base(a) | Key::Pkg(a) | Key::Prefixes(a) | Key::Fam(a) => mix(h, a.as_bytes()),
            // 0xff 는 UTF-8 글에 없다 — 두 인자의 경계
            Key::PkgTail(a, b) | Key::Package(a, b) | Key::Holder(a, b) | Key::Module(a, b) | Key::Def(a, b) => mix(mix(mix(h, a.as_bytes()), &[0xff]), b.as_bytes()),
            Key::Shape(t) | Key::Vars(t) | Key::Res(t) | Key::PathOnly(t) => mix(h, &t.to_le_bytes()),
            Key::Line(t, l) => mix(mix(h, &t.to_le_bytes()), &l.to_le_bytes()),
        };
        (h >> 32) as u32 ^ h as u32
    }
}

/// 한 파일이 읽은 열쇠들 — 정렬, 겹침 없음
pub(crate) type Keys = Box<[u32]>;

/// 언어 무리 하나의 찾기 표
#[derive(Default)]
pub(crate) struct Fam {
    /// 무리 이름(열쇠에 쓴다)
    name: String,
    /// 이름 열쇠 → 정의 묶음
    defs: HashMap<String, Bucket>,
    /// 담는 정의(클래스 · 모듈 …)의 끝 이름 열쇠 → 파일들
    holders: HashMap<String, BTreeSet<u32>>,
    /// 한정 이름(꾸러미.담는곳.이름, 꾸러미) 열쇠 → 파일들
    modules: HashMap<String, Module>,
    /// 꾸러미 · 이름공간 이름의 뒤 조각들(`envoy.config.core.v3` → `config.core.v3` · `core.v3` · `v3`) — 꾸러미 안에서 줄여 쓴 한정 이름.
    /// 저장소 전체의 `modules` 에서 배운 값이다
    pkg_tails: HashSet<String>,
    /// 꾸러미(없으면 "dir:폴더") → 파일들
    packages: HashMap<String, BTreeSet<u32>>,
}

#[derive(Default)]
struct Module {
    files: BTreeSet<u32>,
    /// 이름공간으로 켠 몫의 수(꾸러미 절 · Module 정의) — 0 보다 크면 이름공간
    ns: u32,
}

/// 꾸러미 이름 하나 — 그 꾸러미 파일들과 폴더들(같은 자리끼리 짝, 번호 차례)
#[derive(Default)]
struct Pkg {
    ids: Vec<u32>,
    dirs: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Tables {
    by_path: HashMap<String, u32>,
    /// 읽지 않는 파일(Facts.unread) 경로 → 번호. 다른 표에는 없다
    unread: HashMap<String, u32>,
    /// 폴더 → 그 바로 안 파일들
    dirs: HashMap<String, Vec<u32>>,
    /// 파일 이름(작은 글자) → 파일들 — 경로 꼬리 찾기
    by_base: HashMap<String, Vec<u32>>,
    fams: HashMap<String, Fam>,
    /// 언어 무리 → 배운 앞머리들(긴 것부터) — ModuleRule.learn_prefix. 저장소 전체의 가져오기에서 배운 값이다(settle)
    prefixes: HashMap<String, Vec<String>>,
    /// 꾸러미 이름 → 그 꾸러미 파일(PathRule.pkg_manifest)
    pkgs: HashMap<String, Pkg>,
    /// @export 로 적은 다시 내보내기가 있는 파일 수(0 이면 따라가 보지 않는다)
    exports: usize,
    /// GWT super-source 의 보이는 범위(None = super-source 파일 없음). settle 이 파일 전부에서 다시 셈한다
    gwt: Option<Gwt>,
    /// 가져오기 별칭(None = 적은 설정이 없음). gwt 처럼 settle 이 다시 셈하고, 읽은 열쇠를 적지 않는다 — 설정이 바뀌면 incr 가 가져오기를 모두 다시 푼다
    aliases: Option<Aliases>,
    /// package.json 이 이름을 댄 저장소 안 꾸러미들 — aliases 와 같은 때 셈하고 같은 까닭으로 열쇠를 적지 않는다
    packages: Option<Packages>,
}

pub(crate) fn base_key(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_lowercase()
}

fn reexports(f: &Facts) -> bool {
    f.parts.iter().any(|p| p.imports.iter().any(|i| i.export))
}

/// 꾸러미 열쇠(꾸러미 절이 없으면 "dir:폴더")
pub(crate) fn package_key(spec: &Spec, package: Option<&str>, path: &str) -> String {
    package.map(|p| spec.key(p)).unwrap_or_else(|| format!("dir:{}", dir_of(path)))
}

/// 담는 정의의 한정 이름 열쇠(꾸러미.담는곳.이름)
pub(crate) fn qualified_key(spec: &Spec, package: Option<&str>, d: &Def) -> String {
    let mut q: Vec<&str> = Vec::new();
    if let Some(p) = package {
        q.push(p);
    }
    if !d.container.is_empty() {
        q.push(&d.container);
    }
    q.push(&d.name);
    spec.key(&q.join("."))
}

/// 넣고 빼기 앞의 저장소 전체 값 — 파일별 몫으로는 안 보이는 것(Tables::dirty_since)
pub(crate) struct Learned {
    exports: bool,
    fams: BTreeSet<String>,
    prefixes: HashMap<String, Vec<String>>,
    tails: HashMap<String, HashSet<String>>,
}

/// 번호 차례를 지켜 넣는다(build 는 늘 맨 뒤다)
fn insert_id(v: &mut Vec<u32>, id: u32) {
    match v.last() {
        Some(&last) if last >= id => {
            let i = v.partition_point(|&x| x < id);
            v.insert(i, id);
        }
        _ => v.push(id),
    }
}

/// 목록에서 id 를 뺀다. 비면 항목째 지운다
fn take_id(map: &mut HashMap<String, Vec<u32>>, key: &str, id: u32) {
    let Some(v) = map.get_mut(key) else { return };
    if let Ok(i) = v.binary_search(&id) {
        v.remove(i);
    }
    if v.is_empty() {
        map.remove(key);
    }
}

/// 모음에서 id 를 뺀다. 비면 항목째 지운다
fn take_member(map: &mut HashMap<String, BTreeSet<u32>>, key: &str, id: u32) {
    let Some(set) = map.get_mut(key) else { return };
    set.remove(&id);
    if set.is_empty() {
        map.remove(key);
    }
}

/// 이 몫이 전역에 내놓은 이름들(extract 의 GLOBAL)
pub(crate) fn globals(part: &Part) -> impl Iterator<Item = &str> {
    part.fields.iter().filter(|f| f.0 == GLOBAL).map(|f| f.1.as_str())
}

/// 전역 이름의 모듈 열쇠 — 빈칸이 들어 진짜 모듈 이름과 겹치지 않는다
pub(crate) fn global_key(spec: &Spec, name: &str) -> String {
    format!("{GLOBAL}{}", spec.key(name))
}

/// 한정 이름에서 파일의 몫 하나를 뺀다. ns = 그 몫이 이름공간으로 켠 것
fn take_module(map: &mut HashMap<String, Module>, key: &str, id: u32, ns: bool) {
    let Some(m) = map.get_mut(key) else { return };
    m.files.remove(&id);
    // 파일이 하나도 안 남으면 남은 셈도 모두 이 파일 것이다
    if m.files.is_empty() {
        map.remove(key);
    } else {
        m.ns -= u32::from(ns);
    }
}

impl Tables {
    pub(crate) fn build(specs: &[Spec], files: &[FileFacts], laps: &mut Laps) -> Tables {
        let clock = Instant::now();
        let mut t = Tables::default();
        for (i, f) in files.iter().enumerate() {
            t.add(specs, i as u32, f);
        }
        laps.add("tables", clock);
        t.settle(specs, files, laps);
        t
    }

    /// 번호 id 의 파일 하나를 넣는다(경로가 빈 것은 지운 자리라 아무것도 안 한다). 넣고 빼기를 마치면 settle
    pub(crate) fn add(&mut self, specs: &[Spec], id: u32, f: &FileFacts) {
        if f.path.is_empty() {
            return;
        }
        if f.facts.unread {
            self.unread.insert(f.path.clone(), id); // by_path 에도 넣지 않는다 — 모듈 · 확장자 · index 찾기가 보지 않게
            return;
        }
        self.by_path.insert(f.path.clone(), id);
        if f.facts.path_only {
            return; // 경로를 그대로 적은 가져오기의 대상만 — 꼬리 · 폴더 찾기는 읽는 파일만 있을 때와 같게
        }
        insert_id(self.dirs.entry(dir_of(&f.path).to_string()).or_default(), id);
        insert_id(self.by_base.entry(base_key(&f.path)).or_default(), id);
        if let Some(name) = &f.facts.manifest {
            let pkg = self.pkgs.entry(name.clone()).or_default();
            let i = pkg.ids.partition_point(|&x| x < id);
            pkg.ids.insert(i, id);
            pkg.dirs.insert(i, dir_of(&f.path).to_string());
        }
        self.exports += usize::from(reexports(&f.facts));
        for (pi, part) in f.facts.parts.iter().enumerate() {
            let spec = &specs[part.lang];
            let fam = self.fams.entry(spec.family().to_string()).or_insert_with(|| Fam { name: spec.family().to_string(), ..Default::default() });
            let pkg = part.package.as_deref();
            fam.packages.entry(package_key(spec, pkg, &f.path)).or_default().insert(id);
            if let Some(p) = pkg {
                let m = fam.modules.entry(spec.key(p)).or_default();
                m.files.insert(id);
                m.ns += 1;
            }
            for name in globals(part) {
                fam.modules.entry(global_key(spec, name)).or_default().files.insert(id);
            }
            for (di, d) in part.defs.iter().enumerate() {
                fam.defs.entry(spec.key(&d.name)).or_default().insert(DefRef { file: id, part: pi as u16, def: di as u32 });
                if d.kind.holds() {
                    fam.holders.entry(spec.key(&d.name)).or_default().insert(id);
                    let m = fam.modules.entry(qualified_key(spec, pkg, d)).or_default();
                    m.files.insert(id);
                    m.ns += u32::from(d.kind == Kind::Module);
                }
            }
        }
    }

    /// add 로 넣은 파일 하나를 뺀다 — old 는 넣을 때의 것 그대로여야 한다
    pub(crate) fn remove(&mut self, specs: &[Spec], id: u32, old: &FileFacts) {
        if old.path.is_empty() {
            return;
        }
        if old.facts.unread {
            if self.unread.get(&old.path) == Some(&id) {
                self.unread.remove(&old.path);
            }
            return;
        }
        if self.by_path.get(&old.path) == Some(&id) {
            self.by_path.remove(&old.path);
        }
        if old.facts.path_only {
            return;
        }
        take_id(&mut self.dirs, dir_of(&old.path), id);
        take_id(&mut self.by_base, &base_key(&old.path), id);
        if let Some(name) = &old.facts.manifest {
            if let Some(pkg) = self.pkgs.get_mut(name) {
                if let Ok(i) = pkg.ids.binary_search(&id) {
                    pkg.ids.remove(i);
                    pkg.dirs.remove(i);
                }
                if pkg.ids.is_empty() {
                    self.pkgs.remove(name);
                }
            }
        }
        self.exports -= usize::from(reexports(&old.facts));
        for part in &old.facts.parts {
            let spec = &specs[part.lang];
            let Some(fam) = self.fams.get_mut(spec.family()) else { continue };
            let pkg = part.package.as_deref();
            take_member(&mut fam.packages, &package_key(spec, pkg, &old.path), id);
            if let Some(p) = pkg {
                take_module(&mut fam.modules, &spec.key(p), id, true);
            }
            for name in globals(part) {
                take_module(&mut fam.modules, &global_key(spec, name), id, false);
            }
            for d in &part.defs {
                let key = spec.key(&d.name);
                if let Some(bucket) = fam.defs.get_mut(&key) {
                    bucket.remove_file(id);
                    if bucket.all.is_empty() {
                        fam.defs.remove(&key);
                    }
                }
                if d.kind.holds() {
                    take_member(&mut fam.holders, &key, id);
                    take_module(&mut fam.modules, &qualified_key(spec, pkg, d), id, d.kind == Kind::Module);
                }
            }
            // 몫마다 packages 에 늘 한 번 넣으므로, 비었으면 이 무리의 파일이 없다
            if fam.packages.is_empty() {
                self.fams.remove(spec.family());
            }
        }
    }

    /// 저장소 전체 값의 지금 모습 — 고치기 앞에 떠 둔다
    pub(crate) fn learned(&self) -> Learned {
        Learned {
            exports: self.exports > 0,
            fams: self.fams.keys().cloned().collect(),
            prefixes: self.prefixes.clone(),
            tails: self.fams.iter().map(|(n, f)| (n.clone(), f.pkg_tails.clone())).collect(),
        }
    }

    /// before 뒤로 뒤집힌 · 달라진 저장소 전체 값의 열쇠를 더럽힌다(settle 뒤에 부른다). 파일마다의 몫 차이로 더럽히면
    /// 파일 하나 더할 때 거의 모든 파일이 읽는 Fam · Exports 가 걸려 전부 다시 푼다
    pub(crate) fn dirty_since(&self, before: &Learned, into: &mut Dirty) {
        if before.exports != (self.exports > 0) {
            into.add(Key::Exports);
        }
        for f in before.fams.iter().filter(|f| !self.fams.contains_key(*f)).chain(self.fams.keys().filter(|f| !before.fams.contains(*f))) {
            into.add(Key::Fam(f));
        }
        for f in before.prefixes.keys().chain(self.prefixes.keys()) {
            if before.prefixes.get(f) != self.prefixes.get(f) {
                into.add(Key::Prefixes(f));
            }
        }
        let none = HashSet::new();
        for name in before.tails.keys().chain(self.fams.keys()) {
            let (old, new) = (before.tails.get(name).unwrap_or(&none), self.fams.get(name).map_or(&none, |f| &f.pkg_tails));
            for tail in old.symmetric_difference(new) {
                into.add(Key::PkgTail(name, tail));
            }
        }
    }

    /// 넣고 빼기가 끝난 뒤 — 저장소 전체에서 배우는 값(꾸러미 꼬리 · 앞머리)을 다시 센다. files 는 지금의 전부
    pub(crate) fn settle(&mut self, specs: &[Spec], files: &[FileFacts], laps: &mut Laps) {
        let clock = Instant::now();
        // gwt 는 따로 재지 않는다(단계 이름은 그대로) — super-source 가 없는 저장소에서는 거의 값이 없다
        self.gwt = Gwt::build(files);
        self.aliases = Aliases::build(files);
        self.packages = Packages::build(files);
        self.settle_tails();
        laps.add("tails", clock);
        let clock = Instant::now();
        self.settle_prefixes(specs, files);
        laps.add("prefixes", clock);
    }

    fn settle_tails(&mut self) {
        for fam in self.fams.values_mut() {
            let tails: HashSet<String> = fam.modules.iter().filter(|(_, m)| m.ns > 0).flat_map(|(k, _)| k.match_indices('.').map(|(i, _)| k[i + 1..].to_string()).collect::<Vec<_>>()).collect();
            fam.pkg_tails = tails;
        }
    }

    /// 앞머리 배우기: "앞머리/저장소 폴더" 꼴 가져오기를 센다
    fn settle_prefixes(&mut self, specs: &[Spec], files: &[FileFacts]) {
        let mut counts: HashMap<String, HashMap<String, usize>> = HashMap::new();
        for f in files {
            for part in &f.facts.parts {
                let spec = &specs[part.lang];
                if !spec.conf.module.learn_prefix {
                    continue;
                }
                let msep = msep_of(&spec.conf.module);
                for imp in &part.imports {
                    let Some(m) = &imp.module else { continue };
                    let segs = mod_segs(m, &msep);
                    for i in 1..segs.len() {
                        if self.dirs.contains_key(&segs[i..].join("/")) {
                            *counts.entry(spec.family().to_string()).or_default().entry(segs[..i].join("/")).or_default() += 1;
                        }
                    }
                }
            }
        }
        self.prefixes.clear();
        for (fam, c) in counts {
            let top = c.values().copied().max().unwrap_or(0);
            let mut ps: Vec<String> = c.into_iter().filter(|(_, n)| *n >= 2 && *n * 10 >= top).map(|(p, _)| p).collect();
            // 긴 것부터, 길이가 같으면 글 차례 — counts(HashMap)를 도는 차례가 남지 않게
            ps.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
            self.prefixes.insert(fam, ps);
        }
    }
}

#[cfg(test)]
impl Tables {
    /// 모든 이름 묶음의 요약을 만든다 — 시험이 묵은 요약(안 비운 것)을 보게
    fn warm(&self, specs: &[Spec], files: &[FileFacts]) {
        for bucket in self.fams.values().flat_map(|f| f.defs.values()) {
            bucket.owners(specs, files);
            bucket.tails(specs, files);
            bucket.picked(files, false);
            bucket.picked(files, true);
        }
    }

    /// 번호 대신 경로로 찍은 글. 열쇠는 정렬하고, 열쇠 안의 목록은 든 차례 그대로 찍는다(번호 차례가 깨지면 달라진다)
    fn snapshot(&self) -> String {
        use std::fmt::Write;
        let path: HashMap<u32, &str> = self.by_path.iter().chain(&self.unread).map(|(p, &i)| (i, p.as_str())).collect();
        let p = |i: u32| path.get(&i).map_or_else(|| format!("?{i}"), |s| s.to_string());
        let list = |v: &[u32]| v.iter().map(|&i| p(i)).collect::<Vec<_>>().join(" ");
        let set = |v: &BTreeSet<u32>| v.iter().map(|&i| p(i)).collect::<Vec<_>>().join(" ");
        let defs = |v: &[DefRef]| v.iter().map(|d| format!("{}#{}#{}", p(d.file), d.part, d.def)).collect::<Vec<_>>().join(" ");
        fn sorted<V>(m: &HashMap<String, V>) -> std::collections::BTreeMap<&String, &V> {
            m.iter().collect()
        }
        let mut out = String::new();
        for k in sorted(&self.by_path).keys() {
            let _ = writeln!(out, "path {k}");
        }
        for k in sorted(&self.unread).keys() {
            let _ = writeln!(out, "unread {k}");
        }
        for (k, v) in sorted(&self.dirs) {
            let _ = writeln!(out, "dir {k:?} {}", list(v));
        }
        for (k, v) in sorted(&self.by_base) {
            let _ = writeln!(out, "base {k} {}", list(v));
        }
        for (k, v) in sorted(&self.pkgs) {
            let _ = writeln!(out, "pkg {k} {:?} {}", v.dirs, list(&v.ids));
        }
        for (k, v) in sorted(&self.prefixes) {
            let _ = writeln!(out, "prefixes {k} {v:?}");
        }
        let _ = writeln!(out, "exports {}", self.exports);
        for (name, fam) in sorted(&self.fams) {
            let _ = writeln!(out, "fam {name}");
            for (k, b) in sorted(&fam.defs) {
                let _ = writeln!(out, "def {k} {}", defs(&b.all));
                if let Some(m) = b.by_owner.get() {
                    for (o, v) in sorted(m) {
                        let _ = writeln!(out, "  owner {o} {}", defs(v));
                    }
                }
                if let Some(m) = b.by_tail.get() {
                    for (t, (v, info)) in sorted(m) {
                        let info: Vec<(&[String], usize)> = info.iter().map(|i| (i.full.as_slice(), i.cont)).collect();
                        let _ = writeln!(out, "  tail {t} {} {info:?}", defs(v));
                    }
                }
                for (i, m) in b.methods.iter().enumerate() {
                    if let Some(v) = m.get() {
                        let _ = writeln!(out, "  methods{i} {}", defs(v));
                    }
                }
            }
            for (k, v) in sorted(&fam.holders) {
                let _ = writeln!(out, "holder {k} {}", set(v));
            }
            for (k, v) in sorted(&fam.modules) {
                let _ = writeln!(out, "module {k} ns={} {}", v.ns, set(&v.files));
            }
            let mut tails: Vec<&String> = fam.pkg_tails.iter().collect();
            tails.sort();
            let _ = writeln!(out, "pkgtails {tails:?}");
            for (k, v) in sorted(&fam.packages) {
                let _ = writeln!(out, "package {k} {}", set(v));
            }
        }
        out
    }

    /// 남아 있는 빈 항목 수
    fn empties(&self) -> usize {
        let mut n = self.dirs.values().chain(self.by_base.values()).filter(|v| v.is_empty()).count();
        n += self.pkgs.values().filter(|p| p.ids.is_empty()).count();
        for fam in self.fams.values() {
            n += usize::from(fam.packages.is_empty());
            n += fam.defs.values().filter(|b| b.all.is_empty()).count();
            n += fam.holders.values().chain(fam.packages.values()).filter(|s| s.is_empty()).count();
            n += fam.modules.values().filter(|m| m.files.is_empty()).count();
        }
        n
    }
}

/// 접근자가 내는 정의들 — (파일, 몫, 정의) 차례. 꺼낸 것만 센다(일찍 멈추면 셈에 보이고, len 은 세지 않는다)
#[derive(Clone)]
pub(crate) struct Defs<'a> {
    list: &'a [DefRef],
    /// 담는 곳을 여럿 물었을 때의 나머지 목록 — list 와 합쳐 앞선 것부터 꺼낸다
    more: Vec<&'a [DefRef]>,
    visited: &'a Cell<u64>,
    /// 지금 파일에게 없는 파일을 거른다(View::unseen)
    unseen: Unseen<'a>,
}

/// 지금 풀고 있는 파일이 못 보는 파일(GWT super-source) — None 이면 모두 보인다
#[derive(Clone, Copy)]
struct Unseen<'a>(Option<(&'a Gwt, &'a [bool])>);

impl Unseen<'_> {
    fn hides(self, file: u32) -> bool {
        self.0.is_some_and(|(gwt, seen)| gwt.hides(seen, file))
    }
}

impl<'a> Defs<'a> {
    pub(crate) fn len(&self) -> usize {
        self.list.len() + self.more.iter().map(|l| l.len()).sum::<usize>()
    }

    /// 파일 file 의 것만(목록이 파일 번호 차례라 이진 찾기)
    pub(crate) fn in_file(mut self, file: u32) -> Defs<'a> {
        let cut = |l: &'a [DefRef]| -> &'a [DefRef] {
            let from = l.partition_point(|d| d.file < file);
            let to = from + l[from..].partition_point(|d| d.file == file);
            &l[from..to]
        };
        self.list = cut(self.list);
        self.more.iter_mut().for_each(|l| *l = cut(l));
        self
    }
}

impl Iterator for Defs<'_> {
    type Item = DefRef;
    fn next(&mut self) -> Option<DefRef> {
        let at = |l: &[DefRef]| l.first().map(|d| (d.file, d.part, d.def));
        loop {
            let mut best = &mut self.list;
            for l in &mut self.more {
                if at(l).is_some_and(|k| at(best).is_none_or(|b| k < b)) {
                    best = l;
                }
            }
            let (&first, rest) = best.split_first()?;
            *best = rest;
            self.visited.set(self.visited.get() + 1);
            if !self.unseen.hides(first.file) {
                return Some(first);
            }
        }
    }
}

/// 한 파일 안에서만 견주는 줄(가져오기 · 다시 대입). 값은 꺼낼 수 없다 — 남의 파일의 꼴(Shape)에는 줄이 아니라 그 차례만 든다
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct At(u32);

/// 정의 하나 — 줄 · 끝 줄은 없다(줄은 View::def_line)
#[derive(Clone, Copy)]
pub(crate) struct DefView<'r> {
    def: &'r Def,
    file_class: Option<&'r str>,
}

impl<'r> DefView<'r> {
    pub(crate) fn name(self) -> &'r str {
        &self.def.name
    }
    pub(crate) fn kind(self) -> Kind {
        self.def.kind
    }
    pub(crate) fn container(self) -> &'r str {
        &self.def.container
    }
    pub(crate) fn bases(self) -> &'r [String] {
        &self.def.bases
    }
    /// 부모 · 섞은 모듈을 적은 그대로
    pub(crate) fn bases_full(self) -> &'r [String] {
        &self.def.bases_full
    }
    pub(crate) fn top(self) -> bool {
        self.def.top
    }
    /// 클래스 · 모듈 자신의 메서드(`@single`)
    pub(crate) fn single(self) -> bool {
        self.def.single
    }
    /// 같은 이름이어도 `new Foo` 가 닿는 평범한 클래스와 다른 짝(`@twin` — C# `class Foo<T>`, Scala `object Foo`)
    pub(crate) fn twin(self) -> bool {
        self.def.twin
    }
    /// Ruby: `def self.new(base = Base, &block)` 가 블록을 새 하위 클래스에 `class_eval` 한다 — `둘러싼 이름공간|기본 부모 글`.
    /// 메서드는 부모 · 섞은 모듈을 갖지 않으니 `bases_full` 에 `blk:` 를 앞에 붙여 얹어 칸을 늘리지 않는다(모든 정의가 그만큼 메모리를 쓴다)
    pub(crate) fn blk(self) -> Option<&'r str> {
        self.def.bases_full.iter().find_map(|b| b.strip_prefix("blk:"))
    }
    /// Ruby: 훅 정의(`inherited` · `included` · `extended` · `prepended`)의 몸이 끼우는 모듈들 — `둘러싼 이름공간|모듈,모듈,*`(`*` = 풀 수 없는 것이 있다).
    /// `blk` 처럼 `bases_full` 에 `hook:` 를 앞에 붙여 얹는다
    pub(crate) fn hook(self) -> Option<&'r str> {
        self.def.bases_full.iter().find_map(|b| b.strip_prefix("hook:"))
    }
    pub(crate) fn arity(self) -> Option<(u16, u16)> {
        self.def.arity
    }
    pub(crate) fn layout(self) -> &'r [(String, bool)] {
        &self.def.layout
    }
    pub(crate) fn data(self) -> bool {
        self.def.data
    }
    pub(crate) fn renaming(self) -> Option<&'r str> {
        self.def.renaming.as_deref()
    }
    /// 반환형으로 적은 첫 타입 이름
    pub(crate) fn ret(self) -> Option<&'r str> {
        self.def.ret.as_deref()
    }
    /// 파일의 "맨 위" 것인가 — 담는 곳이 없거나 파일 전체를 덮는 클래스(file_class) 안(Conf.file_class)
    pub(crate) fn file_level(self) -> bool {
        self.def.container.is_empty() || self.file_class == Some(self.def.container.as_str())
    }
}

/// 남의 파일에서 읽어도 되는 것 — 꼴. 부름 · vars · 정의 줄은 여기 없다
#[derive(Clone, Copy)]
pub(crate) struct Shape<'r>(&'r FileFacts);

impl<'r> Shape<'r> {
    pub(crate) fn path(self) -> &'r str {
        &self.0.path
    }
    /// 몫들 — View::res_of 와 같은 차례
    pub(crate) fn parts(self) -> impl Iterator<Item = PartShape<'r>> {
        self.0.facts.parts.iter().map(PartShape)
    }
}

/// 남의 파일 몫 하나의 꼴
#[derive(Clone, Copy)]
pub(crate) struct PartShape<'r>(&'r Part);

impl<'r> PartShape<'r> {
    pub(crate) fn lang(self) -> usize {
        self.0.lang
    }
    pub(crate) fn bind(self) -> Option<&'r str> {
        self.0.bind.as_deref()
    }
    /// 꾸러미 이름(@package)
    pub(crate) fn package(self) -> Option<&'r str> {
        self.0.package.as_deref()
    }
    pub(crate) fn package_text(self) -> bool {
        self.0.package_text
    }
    pub(crate) fn file_class(self) -> Option<&'r str> {
        self.0.file_class.as_deref()
    }
    pub(crate) fn defs(self) -> impl Iterator<Item = DefView<'r>> {
        let file_class = self.0.file_class.as_deref();
        self.0.defs.iter().map(move |def| DefView { def, file_class })
    }
    pub(crate) fn imports(self) -> impl Iterator<Item = ImportShape<'r>> {
        self.0.imports.iter().map(ImportShape)
    }
    /// 다시 대입 — (이름, 줄, 갈래 안인가)
    pub(crate) fn rebinds(self) -> impl Iterator<Item = (&'r str, At, bool)> {
        self.0.rebinds.iter().map(|(n, l, b)| (n.as_str(), At(*l), *b))
    }
}

/// 남의 파일 가져오기 하나의 꼴
#[derive(Clone, Copy)]
pub(crate) struct ImportShape<'r>(&'r Import);

impl<'r> ImportShape<'r> {
    pub(crate) fn module(self) -> Option<&'r str> {
        self.0.module.as_deref()
    }
    pub(crate) fn path(self) -> Option<&'r str> {
        self.0.path.as_deref()
    }
    pub(crate) fn alias(self) -> Option<&'r str> {
        self.0.alias.as_deref()
    }
    pub(crate) fn items(self) -> &'r [String] {
        &self.0.items
    }
    pub(crate) fn export(self) -> bool {
        self.0.export
    }
    /// 타입만 나르는 문장(`import type` · `export type`)
    pub(crate) fn types(self) -> bool {
        self.0.types
    }
    pub(crate) fn lazy(self) -> Lazy {
        self.0.lazy
    }
    pub(crate) fn arm(self) -> Arm {
        self.0.arm
    }
    /// 고른 이름(이 파일에서 쓰는 이름)의 진짜 이름
    pub(crate) fn real_name<'s>(self, item: &'s str) -> &'s str
    where
        'r: 's,
    {
        self.0.real_name(item)
    }
    /// 그 이름으로 받은 것이 저쪽 모듈에서 무엇인가(es_exports)
    pub(crate) fn asked<'s>(self, name: &'s str) -> &'s str
    where
        'r: 's,
    {
        self.0.asked(name)
    }
    pub(crate) fn at(self) -> At {
        At(self.0.line)
    }
}

/// 푸는 쪽이 보는 창 — 찾기 표 · 읽은 파일 · 가져오기 푼 것. 푸는 일(resolve.rs 의 `impl View`)은 이 접근자로만 읽는다.
/// 제 파일(begin 으로 정한 것)은 통째로, 남의 파일은 좁은 형(Shape · DefView · vars · 푼 가져오기 · 정의 줄)으로만 낸다
pub(crate) struct View<'r> {
    pub specs: &'r [Spec],
    files: &'r [FileFacts],
    tables: &'r Tables,
    /// [파일][몫][가져오기] 푼 것 — 가져오기를 푸는 동안에는 비어 있다(resolve_import 는 읽지 않는다)
    res: &'r [Vec<Vec<Res>>],
    /// 지금 풀고 있는 파일
    own: Cell<u32>,
    /// 읽은 열쇠를 읽은 차례대로(겹친 것 그대로, take 에서 정렬한다). None = 적지 않는다
    rec: Option<RefCell<Vec<u32>>>,
    /// 이 창으로 꺼낸 정의 수(Laps.defs_visited)
    visited: Cell<u64>,
    /// 참이면 못 보는 파일(super-source)도 보인다 — with_hidden 안에서만
    every: Cell<bool>,
}

impl<'r> View<'r> {
    pub(crate) fn new(specs: &'r [Spec], files: &'r [FileFacts], tables: &'r Tables, res: &'r [Vec<Vec<Res>>]) -> View<'r> {
        View { specs, files, tables, res, own: Cell::new(0), rec: None, visited: Cell::new(0), every: Cell::new(false) }
    }

    /// 읽은 열쇠를 적는 창으로
    pub(crate) fn recording(mut self) -> View<'r> {
        self.rec = Some(RefCell::default());
        self
    }

    fn note(&self, key: Key) {
        if let Some(rec) = &self.rec {
            rec.borrow_mut().push(key.id());
        }
    }

    /// 앞 take 뒤로 읽은 열쇠를 내고 비운다(적지 않는 창이면 빈 것)
    pub(crate) fn take(&self) -> Keys {
        let Some(rec) = &self.rec else { return Keys::default() };
        let mut rec = rec.borrow_mut();
        rec.sort_unstable();
        rec.dedup();
        let out: Keys = rec.as_slice().into();
        rec.clear();
        out
    }

    /// 지금까지 적은 자리 — since 와 짝
    pub(crate) fn mark(&self) -> usize {
        self.rec.as_ref().map_or(0, |r| r.borrow().len())
    }

    /// mark 뒤에 읽은 열쇠(정렬 · 겹침 없음) — 답 기억에 함께 담는다
    pub(crate) fn since(&self, mark: usize) -> Keys {
        let Some(rec) = &self.rec else { return Keys::default() };
        let mut keys = rec.borrow()[mark..].to_vec();
        keys.sort_unstable();
        keys.dedup();
        keys.into()
    }

    /// 기억해 둔 답을 쓸 때 — 그 답을 내며 읽은 열쇠도 이 파일 것이다
    pub(crate) fn replay(&self, keys: &[u32]) {
        if let Some(rec) = &self.rec {
            rec.borrow_mut().extend_from_slice(keys);
        }
    }

    /// 지금부터 파일 fi 를 푼다
    pub(crate) fn begin(&self, fi: u32) {
        self.own.set(fi);
    }

    /// 지금 풀고 있는 파일 번호
    pub(crate) fn me(&self) -> u32 {
        self.own.get()
    }

    /// 지금 풀고 있는 파일 — 통째
    pub(crate) fn own(&self) -> &'r FileFacts {
        &self.files[self.own.get() as usize]
    }

    /// 지금 풀고 있는 파일의 [몫][가져오기] 푼 것
    pub(crate) fn own_res(&self) -> &'r [Vec<Res>] {
        &self.res[self.own.get() as usize]
    }

    /// 경로 → 파일 번호
    pub(crate) fn file(&self, path: &str) -> Option<u32> {
        self.note(Key::Dir(dir_of(path)));
        self.tables.by_path.get(path).copied()
    }

    /// 경로 → 읽지 않는 파일 번호(글 그대로만)
    pub(crate) fn unread_file(&self, path: &str) -> Option<u32> {
        self.note(Key::Dir(dir_of(path)));
        self.tables.unread.get(path).copied()
    }

    /// 폴더 바로 안의 파일들
    pub(crate) fn dir_files(&self, dir: &str) -> Option<&'r [u32]> {
        self.note(Key::Dir(dir));
        self.tables.dirs.get(dir).map(Vec::as_slice)
    }

    /// 파일 이름(작은 글자)이 name 인 파일들
    pub(crate) fn base_files(&self, name: &str) -> &'r [u32] {
        self.note(Key::Base(name));
        self.tables.by_base.get(name).map_or(&[], Vec::as_slice)
    }

    /// 꾸러미 이름 → 그 꾸러미 파일이 있는 폴더들
    pub(crate) fn pkg_dirs(&self, name: &str) -> Option<&'r [String]> {
        self.note(Key::Pkg(name));
        self.tables.pkgs.get(name).map(|p| p.dirs.as_slice())
    }

    /// 언어 무리의 배운 앞머리(긴 것부터) — **저장소 전체의 가져오기에서 배운 값**
    pub(crate) fn prefixes(&self, family: &str) -> Option<&'r [String]> {
        self.note(Key::Prefixes(family));
        self.tables.prefixes.get(family).map(Vec::as_slice)
    }

    /// 다시 내보내기(@export)가 있는 저장소인가 — **저장소 전체에서 배운 값**
    pub(crate) fn any_export(&self) -> bool {
        self.note(Key::Exports);
        self.tables.exports > 0
    }

    /// 언어 무리의 표 손잡이 — 아래 접근자에 넘긴다(정의가 하나도 없는 무리는 None)
    pub(crate) fn fam(&self, family: &str) -> Option<&'r Fam> {
        self.note(Key::Fam(family));
        self.tables.fams.get(family)
    }

    fn counted<'v>(&'v self, list: &'v [DefRef]) -> Defs<'v> {
        Defs { list, more: Vec::new(), visited: &self.visited, unseen: self.unseen() }
    }

    /// super-source 표는 읽은 열쇠를 적지 않는다 — gwt.xml 이 생기거나 없어지거나 선언이 바뀌면 incr 가 모두 다시 풀고,
    /// 스텁 파일 자체의 변화는 그 정의 열쇠가 알린다
    fn gwt(&self) -> Option<&'r Gwt> {
        self.tables.gwt.as_ref()
    }

    /// 별칭 표도 읽은 열쇠를 적지 않는다 — 가져오기를 풀 때만 보고, 설정이 바뀌면 incr 가 가져오기를 모두 다시 풀어 달라진 답을 알린다(Key::Res)
    fn aliases(&self) -> Option<&'r Aliases> {
        self.tables.aliases.as_ref()
    }

    /// from 에서 적은 맨 이름이 tsconfig · jsconfig 의 별칭이면 저장소 기준 경로(alias.rs)
    pub(crate) fn alias_path(&self, from: &str, name: &str) -> Option<String> {
        self.aliases()?.path_of(from, name)
    }

    /// 꾸러미 표도 별칭 표와 같다 — package.json 이 바뀌거나 파일이 들고 나면(들머리가 생기고 없어짐) incr 가 가져오기를 모두 다시 푼다
    fn package_path(&self, from: &str, name: &str) -> Option<(String, bool)> {
        self.tables.packages.as_ref()?.path_of(from, name, &|p| self.tables.by_path.contains_key(p))
    }

    /// from 에서 적은 맨 이름이 저장소 안 꾸러미이면 그 들머리 파일과, 적은 그대로인가(pkgjson.rs)
    pub(crate) fn package_file(&self, from: &str, name: &str) -> Option<(u32, bool)> {
        let (path, sure) = self.package_path(from, name)?;
        Some((self.file(&path)?, sure))
    }

    fn unseen(&self) -> Unseen<'r> {
        Unseen(self.gwt().filter(|_| !self.every.get()).map(|g| (g, g.seen(self.own.get()))))
    }

    /// 못 보는 파일까지 넣고 f 를 돌린다. super-source 가 없는 저장소면 돌리지 않고 None.
    /// 이름만 보는 짐작이 「스텁을 가렸다」는 것만으로 새 줄을 내지 않는지 따질 때 쓴다
    pub(crate) fn with_hidden<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        self.gwt()?;
        let was = self.every.replace(true);
        let out = f();
        self.every.set(was);
        Some(out)
    }

    /// 지금 파일이 못 보는 파일인가(with_hidden 안에서도 같은 답)
    pub(crate) fn is_hidden(&self, file: u32) -> bool {
        self.gwt().is_some_and(|g| g.hides(g.seen(self.own.get()), file))
    }

    /// 파일 모음에서 지금 파일이 못 보는 것을 뺀다. 남는 것이 없으면 None(그 이름이 저장소에 없는 것과 같다)
    fn shown(&self, set: &'r BTreeSet<u32>) -> Option<Cow<'r, BTreeSet<u32>>> {
        let unseen = self.unseen();
        // super-source 가 없는 저장소에서는 훑지 않는다
        if unseen.0.is_none() || !set.iter().any(|&f| unseen.hides(f)) {
            return Some(Cow::Borrowed(set));
        }
        let left: BTreeSet<u32> = set.iter().copied().filter(|&f| !unseen.hides(f)).collect();
        (!left.is_empty()).then_some(Cow::Owned(left))
    }

    /// 이름 열쇠의 정의들(파일 번호 차례)
    pub(crate) fn defs<'v>(&'v self, fam: &'r Fam, key: &str) -> Defs<'v> {
        self.note(Key::Def(&fam.name, key));
        self.counted(fam.defs.get(key).map_or(&[], |b| b.all.as_slice()))
    }

    /// 파일 file 안의 그 이름 정의들
    pub(crate) fn defs_in_file<'v>(&'v self, fam: &'r Fam, key: &str, file: u32) -> Defs<'v> {
        self.defs(fam, key).in_file(file)
    }

    /// 담는 곳 끝 이름이 owner 인 그 이름 정의들(owner "" = 담는 곳이 없음)
    pub(crate) fn defs_by_owner<'v>(&'v self, fam: &'r Fam, key: &str, owner: &str) -> Defs<'v> {
        self.note(Key::Def(&fam.name, key));
        self.counted(fam.defs.get(key).and_then(|b| b.owners(self.specs, self.files).get(owner)).map_or(&[], Vec::as_slice))
    }

    /// 담는 곳 끝 이름이 owners 가운데 하나인 그 이름 정의들 — 같은 owner 가 두 번 있어도 한 번만
    pub(crate) fn defs_by_owners<'v, 's>(&'v self, fam: &'r Fam, key: &str, owners: impl IntoIterator<Item = &'s String>) -> Defs<'v> {
        self.note(Key::Def(&fam.name, key));
        let mut out = self.counted(&[]);
        let Some(bucket) = fam.defs.get(key) else { return out };
        let by = bucket.owners(self.specs, self.files);
        for list in owners.into_iter().filter_map(|o| by.get(o)) {
            if out.list.is_empty() {
                out.list = list;
            } else if !std::ptr::eq(out.list.as_ptr(), list.as_ptr()) && !out.more.iter().any(|l| std::ptr::eq(l.as_ptr(), list.as_ptr())) {
                out.more.push(list);
            }
        }
        out
    }

    /// (꾸러미 + 담는 곳)의 마지막 조각이 tail 인 그 이름 정의들과 그 조각들
    pub(crate) fn defs_by_tail<'v>(&'v self, fam: &'r Fam, key: &str, tail: &str) -> impl Iterator<Item = (DefRef, &'r DefInfo)> + 'v {
        self.note(Key::Def(&fam.name, key));
        let found = fam.defs.get(key).and_then(|bucket| bucket.tails(self.specs, self.files).get(tail));
        let (list, info): (&'r [DefRef], &'r [DefInfo]) = found.map_or((&[], &[]), |(l, i)| (l.as_slice(), i.as_slice()));
        // 짝(info)이 어긋나지 않게 짝지은 뒤에 거른다
        let unseen = self.unseen();
        let all = Defs { list, more: Vec::new(), visited: &self.visited, unseen: Unseen(None) };
        all.zip(info).filter(move |(d, _)| !unseen.hides(d.file))
    }

    /// 파일마다 하나 고른 메서드(파일 번호 차례). class_methods 면 클래스 · 타입 안의 첫 메서드(이름공간 자유 함수는 아니다),
    /// 아니면 파일의 부를 수 있는 것 가운데 클래스 밖 것 먼저 하나를 고른 뒤 그것이 메서드일 때만.
    /// overload 언어의 둘째 뜻은 파일마다 고르기가 부름(인자 수 · new)에 달려 여기 담지 않는다
    pub(crate) fn methods<'v>(&'v self, fam: &'r Fam, key: &str, class_methods: bool) -> Defs<'v> {
        self.note(Key::Def(&fam.name, key));
        self.counted(fam.defs.get(key).map_or(&[], |bucket| bucket.picked(self.files, class_methods)))
    }

    /// 이 창으로 꺼낸 정의 수
    pub(crate) fn visited(&self) -> u64 {
        self.visited.get()
    }

    /// 끝 이름이 key 인 담는 정의가 있는 파일들
    pub(crate) fn holders(&self, fam: &'r Fam, key: &str) -> Option<Cow<'r, BTreeSet<u32>>> {
        self.note(Key::Holder(&fam.name, key));
        fam.holders.get(key).and_then(|s| self.shown(s))
    }

    /// 한정 이름 열쇠 → (파일들, 이름공간인가)
    pub(crate) fn module(&self, fam: &'r Fam, key: &str) -> Option<(Cow<'r, BTreeSet<u32>>, bool)> {
        self.note(Key::Module(&fam.name, key));
        fam.modules.get(key).and_then(|m| Some((self.shown(&m.files)?, m.ns > 0)))
    }

    /// key 가 어떤 꾸러미 · 이름공간 이름의 뒤 조각인가 — **저장소 전체에서 배운 값**
    pub(crate) fn is_pkg_tail(&self, fam: &'r Fam, key: &str) -> bool {
        self.note(Key::PkgTail(&fam.name, key));
        fam.pkg_tails.contains(key)
    }

    /// 꾸러미 열쇠의 파일들
    pub(crate) fn package(&self, fam: &'r Fam, key: &str) -> Option<Cow<'r, BTreeSet<u32>>> {
        self.note(Key::Package(&fam.name, key));
        fam.packages.get(key).and_then(|s| self.shown(s))
    }

    /// 파일 t 의 경로 — 내용은 보지 않는다
    pub(crate) fn path(&self, t: u32) -> &'r str {
        &self.files[t as usize].path
    }

    /// 파일 t 가 있다는 것만 아는 파일(--paths)인가
    pub(crate) fn path_only(&self, t: u32) -> bool {
        self.note(Key::PathOnly(t));
        self.files[t as usize].facts.path_only
    }

    /// 파일 t 의 꼴
    pub(crate) fn other(&self, t: u32) -> Shape<'r> {
        self.note(Key::Shape(t));
        Shape(&self.files[t as usize])
    }

    /// 정의 d(접근자가 낸 것) — 줄 없이
    pub(crate) fn def(&self, d: DefRef) -> DefView<'r> {
        let part = &self.files[d.file as usize].facts.parts[d.part as usize];
        DefView { def: &part.defs[d.def as usize], file_class: part.file_class.as_deref() }
    }

    /// 정의 d 의 줄
    pub(crate) fn def_line(&self, d: DefRef) -> u32 {
        let line = self.files[d.file as usize].facts.parts[d.part as usize].defs[d.def as usize].line;
        self.note(Key::Line(d.file, line));
        line
    }

    /// 파일 t 의 (몫의 언어, 변수 이름 → 타입) — 몫 차례
    pub(crate) fn vars_of(&self, t: u32) -> impl Iterator<Item = (usize, &'r [(String, String)])> {
        self.note(Key::Vars(t));
        self.files[t as usize].facts.parts.iter().map(|p| (p.lang, p.vars.as_slice()))
    }

    /// 파일 t 의 [몫] 클래스 필드 · 속성의 타입 글(Conf.prove — 담는 곳 · 이름 차례로 정렬)
    pub(crate) fn fields_of(&self, t: u32, part: usize) -> &'r [(String, String, String)] {
        self.note(Key::Vars(t));
        self.files[t as usize].facts.parts.get(part).map_or(&[], |p| p.fields.as_slice())
    }

    /// 파일 t 의 [몫][가져오기] 푼 것
    pub(crate) fn res_of(&self, t: u32) -> &'r [Vec<Res>] {
        self.note(Key::Res(t));
        &self.res[t as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::Facts;
    use crate::read::{self, ReadOpts};
    use crate::resolve::{self, ResolveOpts};
    use crate::{fixture, report, spec};

    /// 뿌리에 있는 파일 — `dirs[""]` 가 있어야 빈 자리가 새는 것이 드러난다
    const AT_ROOT: [(&str, &str); 6] = [
        ("root_mod.py", "def root_fn():\n    pass\n"),
        ("root_use.py", "from root_mod import root_fn\nroot_fn()\n"),
        ("index.ts", "export function at_root() {}\n"),
        ("use.ts", "import { at_root } from '.';\nat_root();\n"),
        ("pubspec.yaml", "name: rootpkg\n"),
        ("Dockerfile", "FROM python:3\nCOPY root_mod.py /app/\n"),
    ];

    /// 내장 fixture 를 `<언어>/` 아래에 모으고 뿌리 파일과 경로만 아는 파일 둘을 더한 말뭉치
    fn corpus(specs: &[Spec]) -> Vec<FileFacts> {
        let mut texts: Vec<(String, String)> = Vec::new();
        for s in specs.iter().filter(|s| !s.fixture.trim().is_empty()) {
            texts.extend(fixture::parse(&s.fixture).0.into_iter().map(|(p, src)| (format!("{}/{p}", s.id), src)));
        }
        texts.extend(AT_ROOT.map(|(p, t)| (p.to_string(), t.to_string())));
        let d = std::env::temp_dir().join(format!("code-lanes-tsread-tables-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&d);
        for (p, t) in &texts {
            let at = d.join(p);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, t).unwrap();
        }
        let list: Vec<String> = texts.iter().map(|(p, _)| p.clone()).collect();
        let (mut files, _) = read::read_files(specs, &d, &list, &ReadOpts::default());
        let _ = std::fs::remove_dir_all(&d);
        read::add_paths(&mut files, &["app.py", "assets/logo.svg", "/notes.txt", "/assets/data.bin"].map(String::from));
        files
    }

    fn copy(f: &FileFacts) -> FileFacts {
        FileFacts { path: f.path.clone(), facts: f.facts.clone() }
    }

    fn blank() -> FileFacts {
        FileFacts { path: String::new(), facts: Facts::default() }
    }

    /// 두 글이 다르면 처음 어긋난 줄만 보인다
    fn same(want: &str, got: &str, what: &str) {
        if want != got {
            let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
            let i = (0..w.len().max(g.len())).find(|&i| w.get(i) != g.get(i)).unwrap_or(0);
            panic!("{what}: {}번째 줄부터 다름\n  새로 지음 {:?}\n  고쳐 옴   {:?}", i + 1, w.get(i), g.get(i));
        }
    }

    /// 파일 하나를 넣고 빼는 것이 그 모음으로 새로 지은 것과 같다 — 요약까지 만들어 견줘 묵은 요약이 남는 것도 본다
    #[test]
    fn add_then_remove_equals_fresh_build() {
        let specs = spec::load(None).unwrap();
        let mut files = corpus(&specs);
        let whole: Vec<FileFacts> = files.iter().map(copy).collect();
        let n = files.len();
        let mut t = Tables::build(&specs, &files, &mut Laps::default());
        t.warm(&specs, &files);
        let mut gone: Vec<usize> = Vec::new();
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = |m: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % m as u64) as usize
        };
        for step in 0..200 {
            match rnd(8) {
                // 뺐던 것을 다시 넣는다
                0..=2 if !gone.is_empty() => {
                    let i = gone.swap_remove(rnd(gone.len()));
                    files[i] = copy(&whole[i]);
                    t.add(&specs, i as u32, &files[i]);
                }
                // 같은 자리 · 같은 경로에 다른 내용(다른 파일의 것)
                3 | 4 => {
                    let (i, from) = (rnd(n), rnd(n));
                    if !files[i].path.is_empty() {
                        let next = FileFacts { path: files[i].path.clone(), facts: whole[from].facts.clone() };
                        let old = std::mem::replace(&mut files[i], next);
                        t.remove(&specs, i as u32, &old);
                        t.add(&specs, i as u32, &files[i]);
                    }
                }
                _ => {
                    let i = rnd(n);
                    if !files[i].path.is_empty() {
                        let old = std::mem::replace(&mut files[i], blank());
                        t.remove(&specs, i as u32, &old);
                        gone.push(i);
                    }
                }
            }
            t.settle(&specs, &files, &mut Laps::default());
            t.warm(&specs, &files);
            let fresh = Tables::build(&specs, &files, &mut Laps::default());
            fresh.warm(&specs, &files);
            same(&fresh.snapshot(), &t.snapshot(), &format!("{step} 걸음"));
            assert_eq!(t.empties(), 0, "{step} 걸음: 빈 항목이 남았다");
        }
        // 모두 빼면 표가 빈다
        for (i, f) in files.iter_mut().enumerate() {
            let old = std::mem::replace(f, blank());
            t.remove(&specs, i as u32, &old);
        }
        t.settle(&specs, &files, &mut Laps::default());
        same(&Tables::default().snapshot(), &t.snapshot(), "모두 뺀 뒤");
    }

    /// 좁혀 풀기의 몫(dirty::contrib)이 add 가 건드리는 표 항목의 열쇠를 빠짐없이 담는다 — 하나라도 빠지면 그 항목이
    /// 바뀌어도 읽은 파일이 다시 풀리지 않는다
    #[test]
    fn contrib_covers_every_entry_add_makes() {
        let specs = spec::load(None).unwrap();
        let mut seen = 0;
        for (i, f) in corpus(&specs).iter().enumerate() {
            let mut t = Tables::default();
            t.add(&specs, i as u32, f);
            let c = crate::dirty::contrib(&specs, f);
            let mut want: Vec<Key> = t.by_path.keys().map(|p| Key::Dir(dir_of(p))).collect();
            want.extend(t.unread.keys().map(|p| Key::Dir(dir_of(p))));
            want.extend(t.dirs.keys().map(|d| Key::Dir(d)));
            want.extend(t.by_base.keys().map(|b| Key::Base(b)));
            want.extend(t.pkgs.keys().map(|p| Key::Pkg(p)));
            for (name, fam) in &t.fams {
                want.extend(fam.defs.keys().map(|k| Key::Def(name, k)));
                want.extend(fam.holders.keys().map(|k| Key::Holder(name, k)));
                want.extend(fam.modules.keys().map(|k| Key::Module(name, k)));
                want.extend(fam.packages.keys().map(|k| Key::Package(name, k)));
            }
            for key in &want {
                assert!(c.has(*key), "{}: {key:?} 가 몫에 없다", f.path);
            }
            seen += want.len();
        }
        assert!(seen > 500, "견준 항목이 {seen}뿐");
    }

    /// 지운 자리(경로가 빈 파일)가 있어도 빈 자리 없는 것과 같은 표 · 같은 줄
    #[test]
    fn build_with_gaps_has_no_empty_path() {
        let specs = spec::load(None).unwrap();
        let files = corpus(&specs);
        let mut gapped: Vec<FileFacts> = Vec::new();
        for (i, f) in files.iter().enumerate() {
            if i % 3 == 0 {
                gapped.push(blank());
            }
            gapped.push(copy(f));
        }
        gapped.push(blank());
        let want = Tables::build(&specs, &files, &mut Laps::default());
        let got = Tables::build(&specs, &gapped, &mut Laps::default());
        same(&want.snapshot(), &got.snapshot(), "빈 자리");
        assert!(!got.by_path.contains_key(""), "빈 경로가 표에 들었다");
        let (mut a, mut b) = (Laps::default(), Laps::default());
        let plain = report::tsv(&resolve::resolve(&specs, &files, &ResolveOpts::default(), &mut a));
        let holed = report::tsv(&resolve::resolve(&specs, &gapped, &ResolveOpts::default(), &mut b));
        assert!(plain.contains("root_use.py\t2\troot_mod.py\troot_fn\tcall"), "뿌리 파일의 줄이 없다");
        same(&plain, &holed, "푼 표");
        assert_eq!(a.files_resolved, b.files_resolved, "빈 자리는 푼 파일이 아니다");
    }
}
