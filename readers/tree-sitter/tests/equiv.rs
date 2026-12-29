//! 바뀐 파일만 받아 고치는 길(incr.rs)의 표가 처음부터 푼 것과 바이트까지 같은가.
//!
//! 글이 아니라 뽑은 것(Facts)을 씨앗대로 고친다 — 문법과 상관없이 돈다. 갈래마다 내장 fixture 와 읽지 않는 파일을 가리키는 손 파일이 말뭉치다.
//! 평소에는 갈래 · 스레드 수마다 200걸음. `CODE_LANES_EQUIV_STEPS=10000` 으로 늘리고 `CODE_LANES_EQUIV_FAMILY=python` 처럼 하나만 돌 수 있다.

mod common;

use code_lanes_tsread::extract::{Arm, Call, Facts, Import, Lazy, Part};
use code_lanes_tsread::incr::{Change, Delta, Incr, IncrOpts, KEY_KINDS};
use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::read;
use code_lanes_tsread::resolve::{self, FileFacts, ResolveOpts};
use code_lanes_tsread::spec::{self, Kind, Spec};
use code_lanes_tsread::{fixture, report};
use std::collections::{BTreeMap, BTreeSet};

/// 갈래 — (이름, 말뭉치로 쓰는 언어 id)
const FAMILIES: [(&str, &[&str]); 24] = [
    ("python", &["python"]),
    ("js", &["typescript", "javascript", "tsx", "html", "svelte"]),
    ("jvm", &["java", "kotlin", "scala", "groovy"]),
    ("go", &["go", "gomod"]),
    ("c", &["c", "cpp", "objc"]),
    ("rust", &["rust"]),
    ("dotnet", &["csharp", "fsharp"]),
    ("php", &["php"]),
    ("ruby", &["ruby", "embedded_template"]),
    ("dart", &["dart"]),
    ("agda", &["agda"]),
    ("perl", &["perl"]),
    ("swift", &["swift"]),
    ("lua", &["lua"]),
    ("gdscript", &["gdscript"]),
    ("zig", &["zig"]),
    ("dockerfile", &["dockerfile"]),
    // 선언만 보고 고른 부름을 남의 파일(짝 몸 파일 · 바꿔 부른 이름)을 읽어 가린다(Conf.decl_unsure)
    ("ada", &["ada"]),
    // 읽지 않는 파일에 닿는 규칙이 저마다 다른 것 — unread_when · @tail · module.unread
    ("cmake", &["cmake"]),
    ("bash", &["bash"]),
    ("kconfig", &["kconfig"]),
    // CSS url() · @import
    ("css", &["css"]),
    // 남의 파일의 모듈 표(module_scopes) · 꾸러미 표(package_forms)를 따라가 푼다
    ("ocaml", &["ocaml", "ocaml_interface", "dune"]),
    ("commonlisp", &["commonlisp"]),
];

/// 갈래 말뭉치에 더하는 손 파일 — (갈래, 읽는 파일 (경로, 글), 읽지 않는 파일). 읽지 않는 파일에 닿는 규칙을 모두 지난다:
/// 뿌리 "/" · 상대 경로 · cmake 앞머리(unread_when 의 root_file · root_index · index_file) · 확장자 없는 이름 · 머리 이름
type Extra = (&'static str, &'static [(&'static str, &'static str)], &'static [&'static str]);

const EXTRAS: [Extra; 7] = [
    (
        "cmake",
        &[
            ("CMakeLists.txt", "project(x)\ninclude(${PROJECT_SOURCE_DIR}/conf.txt)\nadd_subdirectory(sub)\n"),
            ("sub/CMakeLists.txt", "include(${CMAKE_SOURCE_DIR}/top.txt)\ninclude(${CMAKE_CURRENT_SOURCE_DIR}/in.txt)\ninclude(../up.txt)\n"),
            ("extra.cmake", "include(${CMAKE_SOURCE_DIR}/top.txt)\ninclude(${CMAKE_CURRENT_LIST_DIR}/conf.txt)\n"),
        ],
        &["top.txt", "conf.txt", "sub/in.txt", "up.txt"],
    ),
    ("dockerfile", &[("x/Dockerfile", "FROM a\nCOPY /assets/logo.svg /x\nCOPY run.cfg ./\nCOPY ../shared.env /e\n")], &["assets/logo.svg", "x/run.cfg", "shared.env"]),
    ("bash", &[("s/run.sh", "source ./env\n. ../conf/defaults\nsource settings\n")], &["s/env", "conf/defaults", "s/settings"]),
    ("kconfig", &[("extra/Kconfig", "source \"net/Kconfig.none\"\nrsource \"opts\"\n")], &["net/Kconfig.none", "extra/opts"]),
    ("css", &[("w.css", "@import url(\"/img/logo.png\");\n.a { background: url(\"img/logo.png\") }\n.b { background: url(fonts/a.woff) }\n")], &["img/logo.png", "fonts/a.woff"]),
    ("c", &[("m.c", "#include \"gen/t.def\"\n#include <version>\nint main(void) { return 0; }\n")], &["gen/t.def", "version"]),
    ("js", &[("p.html", "<script src=\"assets/blob.bin\"></script>\n<script src=\"/vendor\"></script>\n")], &["assets/blob.bin", "vendor"]),
];

const KINDS: [Kind; 9] = [Kind::Function, Kind::Method, Kind::Class, Kind::Interface, Kind::Module, Kind::Type, Kind::Macro, Kind::Const, Kind::Proto];

/// xorshift — 같은 씨앗은 같은 고침
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }

    fn pick<'a, T>(&mut self, v: &'a [T]) -> Option<&'a T> {
        if v.is_empty() {
            None
        } else {
            v.get(self.below(v.len()))
        }
    }
}

struct Corpus {
    /// 갈래 말뭉치 언어들의 index 파일 이름(CMakeLists.txt · index.js …) — 뿌리에 두었다 뺀다
    index: Vec<String>,
    /// 처음의 읽는 파일 — 되돌리기 · 베껴 만들기에 쓴다
    originals: BTreeMap<String, Facts>,
    /// 처음에는 경로만 아는 파일
    known: BTreeSet<String>,
    /// known 가운데 처음에 읽지 않는 파일(--paths 의 `/` 줄)
    bare: BTreeSet<String>,
    /// 정의 · 부름 · 가져온 이름 모음
    names: Vec<String>,
}

fn corpus(specs: &[Spec], family: &str, ids: &[&str]) -> Corpus {
    // 손 파일이 먼저 — 뿌리의 같은 이름(CMakeLists.txt)은 fixture 것 대신 이것이다
    let extra = EXTRAS.iter().find(|e| e.0 == family);
    let mut texts: Vec<(String, String)> = extra.iter().flat_map(|e| e.1).map(|(p, t)| (p.to_string(), t.to_string())).collect();
    for id in ids {
        let s = specs.iter().find(|s| s.id == *id).unwrap_or_else(|| panic!("언어 {id} 가 없다"));
        for (i, (p, src)) in fixture::parse(&s.fixture).0.into_iter().enumerate() {
            texts.push((format!("{id}/{p}"), src.clone()));
            // 뿌리에 있는 파일 · 이름이 같은 파일
            if i % 3 == 0 && !texts.iter().any(|(q, _)| *q == p) {
                texts.push((p, src));
            }
        }
    }
    let mut originals: BTreeMap<String, Facts> = common::facts(&texts).into_iter().map(|f| (f.path, f.facts)).collect();
    // 일곱에 하나는 처음에 경로만 안다
    let mut known: BTreeSet<String> = originals.keys().skip(3).step_by(7).cloned().collect();
    // 맡는 언어가 없는 파일과 손 파일이 가리키는 것은 처음부터 읽지 않는 파일(서버가 넘기는 `/` 줄)
    let mut unread: BTreeSet<String> = originals.iter().filter(|(_, f)| f.parts.is_empty() && f.manifest.is_none()).map(|(p, _)| p.clone()).collect();
    unread.extend(extra.iter().flat_map(|e| e.2).map(|p| p.to_string()));
    for p in &unread {
        originals.entry(p.clone()).or_default();
    }
    let mut names = BTreeSet::new();
    for f in originals.values() {
        for p in &f.parts {
            names.extend(p.defs.iter().map(|d| d.name.clone()));
            names.extend(p.calls.iter().map(|c| c.name.clone()));
            names.extend(p.imports.iter().flat_map(|i| i.items.iter().chain(i.alias.iter()).cloned()));
        }
    }
    names.remove("");
    names.remove("*");
    originals.entry("app.py".into()).or_default();
    let mut bare: BTreeSet<String> = known.iter().step_by(2).cloned().collect();
    bare.extend(unread.iter().cloned());
    known.extend(unread);
    let mut index: BTreeSet<String> = ids.iter().filter_map(|id| specs.iter().find(|s| s.id == *id)).flat_map(|s| s.conf.path.index.iter().cloned()).collect();
    index.remove("*");
    Corpus { index: index.into_iter().collect(), originals, known, bare, names: names.into_iter().collect() }
}

/// 지금 있어야 하는 것 — 처음부터 푸는 쪽의 입력
struct Model {
    /// 읽는 파일(목록 차례)
    read: Vec<(String, Facts)>,
    /// 경로만 아는 파일(읽는 파일과 겹치지 않는다)
    known: BTreeSet<String>,
    /// known 에 있을 때 읽지 않는 파일(`/` 줄)인 것
    bare: BTreeSet<String>,
    emit: Option<BTreeSet<String>>,
    /// 처음과 달라졌을 수 있는 경로 — 되돌리기가 고르는 것
    dirty: BTreeSet<String>,
}

fn path_only(unread: bool) -> Facts {
    Facts { path_only: true, unread, ..Default::default() }
}

impl Model {
    fn start(c: &Corpus) -> Model {
        Model { read: c.originals.iter().filter(|(p, _)| !c.known.contains(*p)).map(|(p, f)| (p.clone(), f.clone())).collect(), known: c.known.clone(), bare: c.bare.clone(), emit: None, dirty: BTreeSet::new() }
    }

    fn at(&self, path: &str) -> Option<usize> {
        self.read.iter().position(|(p, _)| p == path)
    }

    fn facts_of(&self, path: &str) -> Option<Facts> {
        match self.at(path) {
            Some(i) => Some(self.read[i].1.clone()),
            None => self.known.contains(path).then(|| path_only(self.bare.contains(path))),
        }
    }

    /// 읽는 파일로 둔다(없으면 끼운다)
    fn put(&mut self, path: &str, facts: Facts, r: &mut Rng) {
        self.known.remove(path);
        self.bare.remove(path);
        match self.at(path) {
            Some(i) => self.read[i].1 = facts,
            None => {
                let i = r.below(self.read.len() + 1);
                self.read.insert(i, (path.to_string(), facts));
            }
        }
    }

    fn files(&self) -> Vec<FileFacts> {
        let mut files: Vec<FileFacts> = self.read.iter().map(|(p, f)| FileFacts { path: p.clone(), facts: f.clone() }).collect();
        let lines: Vec<String> = self.known.iter().map(|p| if self.bare.contains(p) { format!("/{p}") } else { p.clone() }).collect();
        read::add_paths(&mut files, &lines);
        files
    }

    fn emit_set(&self) -> Option<std::collections::HashSet<String>> {
        self.emit.as_ref().map(|e| e.iter().cloned().collect())
    }

    fn has(&self, path: &str) -> bool {
        self.known.contains(path) || self.at(path).is_some()
    }

    /// 지금 있는 읽지 않는 파일
    fn unread(&self) -> BTreeSet<String> {
        self.known.intersection(&self.bare).cloned().collect()
    }

    /// 있다는 것만 아는 파일로 둔다(unread 면 `/` 줄)
    fn know(&mut self, path: &str, unread: bool) {
        if let Some(i) = self.at(path) {
            self.read.remove(i);
        }
        self.known.insert(path.to_string());
        if unread {
            self.bare.insert(path.to_string());
        } else {
            self.bare.remove(path);
        }
    }

    fn drop_file(&mut self, path: &str) {
        if let Some(i) = self.at(path) {
            self.read.remove(i);
        }
        self.known.remove(path);
        self.bare.remove(path);
    }
}

fn sites(specs: &[Spec], files: &[FileFacts], m: &Model, threads: usize) -> String {
    let emit = m.emit_set();
    report::tsv(&resolve::resolve(specs, files, &ResolveOpts { emit: emit.as_ref(), threads }, &mut Laps::default()))
}

/// pred 인 읽는 파일 하나
fn file_where(m: &Model, r: &mut Rng, pred: impl Fn(&Facts) -> bool) -> Option<usize> {
    let at: Vec<usize> = (0..m.read.len()).filter(|&i| pred(&m.read[i].1)).collect();
    r.pick(&at).copied()
}

/// pred 인 몫이 있는 파일과 그 몫
fn part_where(m: &Model, r: &mut Rng, pred: impl Fn(&Part) -> bool) -> Option<(usize, usize)> {
    let i = file_where(m, r, |f| f.parts.iter().any(&pred))?;
    let at: Vec<usize> = (0..m.read[i].1.parts.len()).filter(|&p| pred(&m.read[i].1.parts[p])).collect();
    Some((i, *r.pick(&at)?))
}

fn name(c: &Corpus, r: &mut Rng) -> String {
    match r.pick(&c.names) {
        Some(n) if !r.chance(10) => n.clone(),
        _ => format!("zz{}", r.below(8)),
    }
}

/// 정의 자리가 바뀌면 부름의 caller(정의 자리)도 따라 옮긴다
fn move_callers(part: &mut Part, to: impl Fn(u32) -> Option<u32>) {
    part.calls.iter_mut().for_each(|c| c.caller = c.caller.and_then(&to));
}

fn dir_of(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}

/// from 폴더에서 본 to 의 상대 경로
fn relative(from_dir: &str, to: &str) -> String {
    let a: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    let b: Vec<&str> = to.split('/').collect();
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let up = a.len() - same;
    let head = if up == 0 { "./".to_string() } else { "../".repeat(up) };
    head + &b[same..].join("/")
}

/// "." · ".." 를 푼 저장소 경로 — 뿌리 밖이거나 비면 None
fn normal(path: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            s => out.push(s),
        }
    }
    (!out.is_empty()).then(|| out.join("/"))
}

/// 가져오기에 적힌 파일 경로 — @path, 또는 글이 곧 경로인 언어(Kconfig source)의 @module
fn written<'i>(specs: &[Spec], lang: usize, i: &'i Import) -> Option<&'i str> {
    i.path.as_deref().or(i.module.as_deref().filter(|_| specs[lang].conf.module.unread))
}

/// 지금의 가져오기(COPY · include · url() · source)가 가리키려는 경로들 — 있고 없고를 가리지 않는다
fn pointed(specs: &[Spec], m: &Model) -> Vec<String> {
    let mut out = BTreeSet::new();
    for (from, f) in &m.read {
        for p in &f.parts {
            for w in p.imports.iter().filter_map(|i| written(specs, p.lang, i)) {
                // cmake 앞머리(${CMAKE_SOURCE_DIR}/)는 뒤 조각만
                let w = w.strip_prefix("${").and_then(|r| r.split_once("}/")).map_or(w, |(_, rest)| rest);
                if w.contains(['$', '*', ':', '{']) {
                    continue;
                }
                out.extend(normal(w));
                if !w.starts_with('/') {
                    out.extend(normal(&format!("{}/{w}", dir_of(from))));
                }
            }
        }
    }
    out.into_iter().collect()
}

/// from 에서 target 을 적는 꼴 하나 — 상대 · 그대로 · 뿌리 "/" · 폴더 · 별표 · 변수, cmake 면 앞머리들
fn form(from: &str, target: &str, cmake: bool, r: &mut Rng) -> String {
    let rel = relative(dir_of(from), target);
    let plain = rel.strip_prefix("./").unwrap_or(&rel).to_string();
    match r.below(if cmake { 11 } else { 7 }) {
        0 => rel,
        1 => plain,
        2 => target.to_string(),
        3 => format!("/{target}"),
        4 => format!("{}/", dir_of(target)),
        5 => format!("{}/*", dir_of(target)),
        6 => format!("$DIR/{target}"),
        7 => format!("${{CMAKE_SOURCE_DIR}}/{target}"),
        8 => format!("${{PROJECT_SOURCE_DIR}}/{target}"),
        9 => format!("${{CMAKE_CURRENT_SOURCE_DIR}}/{plain}"),
        _ => format!("${{CMAKE_CURRENT_LIST_DIR}}/{plain}"),
    }
}

/// 읽는 파일 하나의 글 — 처음에 그 경로에 있던 것, 없으면 확장자가 같은 것, 그것도 없으면 아무 읽는 파일
fn readable(c: &Corpus, path: &str, r: &mut Rng) -> Facts {
    if let Some(f) = c.originals.get(path).filter(|f| !f.parts.is_empty()) {
        return f.clone();
    }
    let ext = path.rsplit_once('.').map(|(_, e)| e);
    let read: Vec<(&String, &Facts)> = c.originals.iter().filter(|(_, f)| !f.parts.is_empty()).collect();
    let like: Vec<&Facts> = read.iter().filter(|(p, _)| p.rsplit_once('.').map(|(_, e)| e) == ext).map(|(_, f)| *f).collect();
    r.pick(&like).map_or_else(|| r.pick(&read).unwrap().1.clone(), |f| (*f).clone())
}

/// t0(어떤 파일이든 지도에)가 더한 고침 — 무작위 걸음에서 하나하나 표를 바꿔 봐야 한다
const UNREAD_KINDS: [&str; 6] = ["읽지 않는 파일 더함", "가리키던 파일 지움", "가리키던 파일 이름 바꿈", "가리키던 파일 읽음 ↔ 경로만", "뿌리 index 파일", "가져오기 경로 고침"];

/// UNREAD_KINDS 의 kind 번째 고침
fn edit_unread(specs: &[Spec], c: &Corpus, m: &mut Model, r: &mut Rng, touched: &mut BTreeSet<String>, kind: usize) {
    let targets = pointed(specs, m);
    let mut there: Vec<&String> = targets.iter().filter(|p| m.has(p)).collect();
    // 지우기 · 이름 바꾸기 · 오감은 읽지 않는 것을 더 자주 — 읽는 파일의 들고 남은 37 · 38 도 한다
    let unread = m.unread();
    if r.chance(70) && there.iter().any(|p| unread.contains(*p)) {
        there.retain(|p| unread.contains(*p));
    }
    match kind {
        // 0 — 아래 나머지와 같은 길
        1 => {
            if let Some(p) = r.pick(&there) {
                m.drop_file(p);
                touched.insert(p.to_string());
            }
        }
        2 => {
            let Some(old) = r.pick(&there).map(|p| p.to_string()) else { return };
            let base = old.rsplit('/').next().unwrap();
            let renamed = base.strip_prefix("moved_").map_or_else(|| format!("moved_{base}"), String::from);
            let new = format!("{}{renamed}", &old[..old.len() - base.len()]);
            if m.has(&new) {
                return;
            }
            match m.at(&old) {
                Some(i) => m.read[i].0 = new.clone(),
                None => m.know(&new, m.bare.contains(&old)),
            }
            m.drop_file(&old);
            // 반은 가리키던 글도 새 이름으로(이음이 따라간다), 반은 그대로(이음이 끊긴다)
            if r.chance(50) {
                for (from, f) in &mut m.read {
                    for part in &mut f.parts {
                        let lang = part.lang;
                        for imp in &mut part.imports {
                            let Some(w) = written(specs, lang, imp).filter(|w| w.rsplit('/').next() == Some(base)) else { continue };
                            let to = format!("{}{renamed}", &w[..w.len() - base.len()]);
                            if imp.path.is_some() {
                                imp.path = Some(to);
                            } else {
                                imp.module = Some(to);
                            }
                            touched.insert(from.clone());
                        }
                    }
                }
            }
            touched.extend([old, new]);
        }
        3 => {
            let Some(p) = r.pick(&there).map(|p| p.to_string()) else { return };
            if m.at(&p).is_some() {
                m.know(&p, r.chance(70));
            } else {
                let facts = readable(c, &p, r);
                m.put(&p, facts, r);
            }
            touched.insert(p);
        }
        4 if !c.index.is_empty() => {
            let name = r.pick(&c.index).unwrap().clone();
            // 읽는 파일 · 읽지 않는 파일 · 경로만 아는 파일 · 없음 가운데 지금과 다른 것으로
            let now = if m.at(&name).is_some() {
                0
            } else if m.known.contains(&name) {
                if m.bare.contains(&name) { 1 } else { 2 }
            } else {
                3
            };
            match (now + 1 + r.below(3)) % 4 {
                0 => {
                    let facts = readable(c, &name, r);
                    m.put(&name, facts, r);
                }
                1 => m.know(&name, true),
                2 => m.know(&name, false),
                _ => m.drop_file(&name),
            }
            touched.insert(name);
        }
        5 => {
            // 가져오기 경로를 고친다(Dockerfile 의 COPY 줄 · include · url()) — 다른 꼴 · 다른 과녁 · 한 줄 더
            let has_path = |p: &Part| p.imports.iter().any(|i| written(specs, p.lang, i).is_some());
            let Some((i, p)) = part_where(m, r, has_path) else { return };
            let from = m.read[i].0.clone();
            let present: Vec<String> = m.read.iter().map(|(p, _)| p.clone()).chain(m.known.iter().cloned()).collect();
            let target = match r.pick(&present) {
                Some(t) if r.chance(50) => t.clone(),
                _ => r.pick(&targets).cloned().unwrap_or_else(|| "app.py".to_string()),
            };
            let part = &mut m.read[i].1.parts[p];
            let lang = part.lang;
            let text = form(&from, &target, specs[lang].id == "cmake", r);
            let at: Vec<usize> = (0..part.imports.len()).filter(|&n| written(specs, lang, &part.imports[n]).is_some()).collect();
            let n = *r.pick(&at).unwrap();
            let mut imp = part.imports[n].clone();
            if imp.path.is_some() {
                imp.path = Some(text);
            } else {
                imp.module = Some(text);
            }
            if r.chance(30) {
                imp.line += 1 + r.below(3) as u32;
                part.imports.push(imp);
            } else {
                part.imports[n] = imp;
            }
            touched.insert(from);
        }
        _ => {
            // 가리키는데 없는 자리에 읽지 않는 파일을 둔다(없으면 새 자산 파일)
            let gone: Vec<&String> = targets.iter().filter(|p| !m.has(p)).collect();
            let p = r.pick(&gone).map_or_else(|| format!("assets{}/x{}.bin", r.below(2), r.below(3)), |p| p.to_string());
            if !m.has(&p) {
                m.know(&p, true);
                touched.insert(p);
            }
        }
    }
}

/// 저장소의 어느 파일을 가리키는(또는 가리키려는) 가져오기 하나
fn import_to(c: &Corpus, m: &Model, from: &str, line: u32, r: &mut Rng) -> Import {
    let all: Vec<&String> = m.read.iter().map(|(p, _)| p).chain(m.known.iter()).collect();
    let target = r.pick(&all).map_or_else(|| "app.py".to_string(), |p| p.to_string());
    let stem = target.rsplit_once('.').map_or(target.as_str(), |(s, _)| s);
    let segs: Vec<&str> = stem.split('/').collect();
    let sep = *r.pick(&[".", "/", "::", "\\"]).unwrap_or(&".");
    let (path, module) = match r.below(6) {
        0 => (Some(relative(dir_of(from), &target)), None),
        1 => (Some(target.clone()), None),
        2 => (Some(format!("package:{}/{}", r.pick(&["rootpkg", "app", "shop"]).unwrap_or(&"app"), segs[segs.len() - 1])), None),
        3 => (None, Some(segs.join(sep))),
        4 => (None, Some(segs[segs.len().saturating_sub(1 + r.below(2))..].join(sep))),
        _ => (None, Some(format!("{}{sep}{}", segs[segs.len() - 1], name(c, r)))),
    };
    let items = match r.below(5) {
        0 => vec!["*".to_string()],
        1 => vec![name(c, r)],
        2 => vec![name(c, r), name(c, r)],
        _ => Vec::new(),
    };
    let alias = r.chance(20).then(|| name(c, r));
    Import { line, path, module, alias, items, renamed: Vec::new(), export: false, tail: false, lazy: Lazy::No, arm: Arm::Always, types: false }
}

/// 이 번호 아래는 되돌리기
const RESTORES: usize = 9;
/// 이 번호부터 UNREAD_KINDS 만큼은 edit_unread, 그 뒤 하나는 차례 섞기
const FIRST_UNREAD: usize = 50;

/// 고침 하나. 바뀐 경로를 touched 에 넣고 고친 갈래의 이름을 낸다(어긋났을 때 보는 것)
fn mutate(specs: &[Spec], c: &Corpus, m: &mut Model, r: &mut Rng, touched: &mut BTreeSet<String>) -> &'static str {
    let kind = r.below(FIRST_UNREAD + UNREAD_KINDS.len() + 1);
    let mut now = BTreeSet::new();
    let what = match kind.checked_sub(FIRST_UNREAD).filter(|&k| k < UNREAD_KINDS.len()) {
        Some(k) => {
            edit_unread(specs, c, m, r, &mut now, k);
            UNREAD_KINDS[k]
        }
        None => edit(c, m, r, &mut now, kind),
    };
    if kind < RESTORES {
        now.iter().for_each(|p| {
            m.dirty.remove(p);
        });
    } else {
        m.dirty.extend(now.iter().cloned());
    }
    touched.extend(now);
    what
}

fn edit(c: &Corpus, m: &mut Model, r: &mut Rng, touched: &mut BTreeSet<String>, kind: usize) -> &'static str {
    let mut part_edit = |m: &mut Model, r: &mut Rng, pred: fn(&Part) -> bool, edit: &mut dyn FnMut(&mut Part, &mut Rng)| {
        if let Some((i, p)) = part_where(m, r, pred) {
            touched.insert(m.read[i].0.clone());
            edit(&mut m.read[i].1.parts[p], r);
        }
    };
    let any: fn(&Part) -> bool = |_| true;
    let defs: fn(&Part) -> bool = |p| !p.defs.is_empty();
    let calls: fn(&Part) -> bool = |p| !p.calls.is_empty();
    let imports: fn(&Part) -> bool = |p| !p.imports.is_empty();
    match kind {
        0..=8 => {
            // 고친 것 하나를 처음 모습으로(없으면 아무 파일) — 구조가 남아야 풀 거리가 있다
            let dirty: Vec<String> = m.dirty.iter().cloned().collect();
            let paths: Vec<&String> = c.originals.keys().collect();
            let p = r.pick(&dirty).cloned().unwrap_or_else(|| (*r.pick(&paths).unwrap()).clone());
            match c.originals.get(&p) {
                Some(f) if !c.known.contains(&p) => m.put(&p, f.clone(), r),
                first => {
                    // 처음에 경로만 알았거나 없던 파일
                    if let Some(i) = m.at(&p) {
                        m.read.remove(i);
                    }
                    if first.is_some() {
                        m.known.insert(p.clone());
                        if c.bare.contains(&p) {
                            m.bare.insert(p.clone());
                        } else {
                            m.bare.remove(&p);
                        }
                    } else {
                        m.known.remove(&p);
                    }
                }
            }
            touched.insert(p);
            "되돌림"
        }
        9 => {
            let new = name(c, r);
            part_edit(m, r, defs, &mut |p, r| {
                let i = r.below(p.defs.len());
                p.defs[i].name = new.clone();
            });
            "정의 이름"
        }
        10 => {
            part_edit(m, r, defs, &mut |p, r| {
                let i = r.below(p.defs.len()) as u32;
                p.defs.remove(i as usize);
                move_callers(p, |x| (x != i).then(|| if x > i { x - 1 } else { x }));
            });
            "정의 지움"
        }
        11 => {
            part_edit(m, r, defs, &mut |p, r| {
                let mut d = p.defs[r.below(p.defs.len())].clone();
                let at = r.below(p.defs.len() + 1) as u32;
                if r.chance(50) {
                    d.line += r.below(3) as u32;
                    d.end = d.end.max(d.line);
                }
                p.defs.insert(at as usize, d);
                move_callers(p, |x| Some(if x >= at { x + 1 } else { x }));
            });
            "정의 베낌"
        }
        12 => {
            part_edit(m, r, defs, &mut |p, r| {
                let i = r.below(p.defs.len());
                p.defs[i].kind = *r.pick(&KINDS).unwrap();
            });
            "종류"
        }
        13 => {
            part_edit(m, r, defs, &mut |p, r| {
                let i = r.below(p.defs.len());
                p.defs[i].arity = *r.pick(&[None, Some((0, 0)), Some((1, 1)), Some((2, u16::MAX))]).unwrap();
            });
            "인자 수"
        }
        14 => {
            let base = name(c, r);
            part_edit(m, r, defs, &mut |p, r| {
                let i = r.below(p.defs.len());
                if r.chance(60) {
                    p.defs[i].bases.push(base.clone());
                } else {
                    p.defs[i].bases.clear();
                }
            });
            "부모"
        }
        15 => {
            let holder = name(c, r);
            part_edit(m, r, defs, &mut |p, r| {
                let i = r.below(p.defs.len());
                match r.below(3) {
                    0 => p.defs[i].container = holder.clone(),
                    1 => p.defs[i].container.clear(),
                    _ => p.defs[i].top = !p.defs[i].top,
                }
            });
            "담는 곳 · top"
        }
        16 => {
            // 파일 위쪽에 끼운다 — 뒤 정의의 자리 번호가 모두 밀린다
            let new = name(c, r);
            part_edit(m, r, defs, &mut |p, r| {
                let mut d = p.defs[r.below(p.defs.len())].clone();
                d.name = new.clone();
                d.line = 1;
                p.defs.insert(0, d);
                move_callers(p, |x| Some(x + 1));
            });
            "위에 끼움"
        }
        17 => {
            if let Some(i) = file_where(m, r, |f| !f.parts.is_empty()) {
                touched.insert(m.read[i].0.clone());
                let (cut, by) = (r.below(30) as u32, 1 + r.below(4) as u32);
                let push = |l: &mut u32| {
                    if *l >= cut {
                        *l += by;
                    }
                };
                for p in &mut m.read[i].1.parts {
                    for d in &mut p.defs {
                        push(&mut d.line);
                        push(&mut d.end);
                        d.end = d.end.max(d.line);
                    }
                    p.calls.iter_mut().for_each(|x| push(&mut x.line));
                    p.imports.iter_mut().for_each(|x| push(&mut x.line));
                    p.rebinds.iter_mut().for_each(|x| push(&mut x.1));
                }
            }
            "줄 밀기"
        }
        18 => {
            part_edit(m, r, defs, &mut |p, r| {
                let (i, j) = (r.below(p.defs.len()), r.below(p.defs.len()));
                p.defs.swap(i, j);
                let (i, j) = (i as u32, j as u32);
                move_callers(p, |x| {
                    Some(if x == i {
                        j
                    } else if x == j {
                        i
                    } else {
                        x
                    })
                });
            });
            "자리 바꿈"
        }
        19 => {
            part_edit(m, r, defs, &mut |p, r| {
                // 같은 이름 정의를 하나 더 두고 한 줄 · 두 줄
                let mut d = p.defs[r.below(p.defs.len())].clone();
                if r.chance(50) {
                    d.line += 1;
                }
                d.end = d.end.max(d.line);
                d.arity = *r.pick(&[None, Some((0, 0)), Some((1, 1))]).unwrap();
                p.defs.push(d);
            });
            "겹이름 한 줄 · 두 줄"
        }
        20 => {
            part_edit(m, r, imports, &mut |p, r| {
                let imp = p.imports[r.below(p.imports.len())].clone();
                if let Some(n) = imp.items.iter().find(|i| *i != "*").or(imp.alias.as_ref()) {
                    p.rebinds.push((n.clone(), imp.line + r.below(2) as u32, r.chance(30)));
                }
            });
            "가져오기 · 다시 대입"
        }
        21 => {
            part_edit(m, r, any, &mut |p, r| {
                if p.rebinds.is_empty() {
                    return;
                }
                let i = r.below(p.rebinds.len());
                if r.chance(50) {
                    p.rebinds.remove(i);
                } else {
                    p.rebinds[i].1 = p.rebinds[i].1.saturating_sub(1).max(1);
                }
            });
            "다시 대입"
        }
        22 => {
            let holder = name(c, r);
            part_edit(m, r, defs, &mut |p, r| {
                let i = r.below(p.defs.len());
                match r.below(3) {
                    0 => p.defs[i].data = !p.defs[i].data,
                    1 => p.defs[i].layout.push((holder.clone(), r.chance(30))),
                    _ => {
                        p.defs[i].layout.pop();
                    }
                }
            });
            "layout · data"
        }
        23 | 24 => {
            let (new, recv) = (name(c, r), name(c, r));
            part_edit(m, r, any, &mut |p, r| {
                let mut call = match r.pick(&p.calls) {
                    Some(x) => x.clone(),
                    None => Call { name: String::new(), recv: None, line: 1, new: false, owner: None, value: false, member: false, typed: false, called: false, local: false, arity: None, broken: false, caller: None, not_a_call: false, eager: false, unsure: false, twin: false, recv_call: None, made: None, body: false, inst: false, typed_only: false },
                };
                call.name = new.clone();
                if r.chance(40) {
                    call.recv = r.chance(70).then(|| recv.clone());
                }
                call.new = r.chance(15);
                call.line += r.below(3) as u32;
                call.arity = *r.pick(&[None, Some(0), Some(1), Some(3)]).unwrap();
                call.caller = None;
                p.calls.push(call);
            });
            "부름 더함"
        }
        25 => {
            part_edit(m, r, calls, &mut |p, r| {
                let i = r.below(p.calls.len());
                p.calls.remove(i);
            });
            "부름 뺌"
        }
        26 => {
            let (var, ty) = (name(c, r), name(c, r));
            part_edit(m, r, any, &mut |p, r| {
                let var = p.calls.iter().filter_map(|x| x.recv.clone()).nth(r.below(3)).unwrap_or_else(|| var.clone());
                match r.below(3) {
                    0 | 1 => p.vars.push((var, ty.clone())),
                    _ => {
                        p.vars.pop();
                    }
                }
            });
            "vars"
        }
        27 => {
            part_edit(m, r, imports, &mut |p, r| {
                let i = r.below(p.imports.len());
                p.imports.remove(i);
            });
            "가져오기 뺌"
        }
        28 => {
            // 남의 가져오기를 베껴 온다
            let from: Vec<Import> = part_where(m, r, imports).map(|(i, p)| m.read[i].1.parts[p].imports.clone()).unwrap_or_default();
            part_edit(m, r, any, &mut |p, r| {
                if let Some(imp) = r.pick(&from) {
                    p.imports.push(imp.clone());
                }
            });
            "가져오기 베낌"
        }
        29 | 30 => {
            if let Some((i, p)) = part_where(m, r, |_| true) {
                touched.insert(m.read[i].0.clone());
                let from = m.read[i].0.clone();
                let line = 1 + r.below(10) as u32;
                let imp = import_to(c, m, &from, line, r);
                m.read[i].1.parts[p].imports.push(imp);
            }
            "가져오기 지음"
        }
        31 => {
            let pkg = name(c, r);
            let dir_pkg = r.pick(&["com.shop.store", "shop", "app.core"]).unwrap().to_string();
            part_edit(m, r, any, &mut |p, r| {
                p.package = match r.below(3) {
                    0 => None,
                    1 => Some(pkg.clone()),
                    _ => Some(dir_pkg.clone()),
                };
            });
            "꾸러미"
        }
        32 => {
            let b = name(c, r);
            part_edit(m, r, any, &mut |p, r| p.bind = r.chance(60).then(|| b.clone()));
            "bind"
        }
        33 => {
            part_edit(m, r, imports, &mut |p, r| {
                let i = r.below(p.imports.len());
                p.imports[i].items = vec!["*".to_string()];
            });
            "* 로 열기"
        }
        34 => {
            part_edit(m, r, imports, &mut |p, r| {
                let i = r.below(p.imports.len());
                p.imports[i].lazy = *r.pick(&[Lazy::No, Lazy::Cond, Lazy::Body]).unwrap();
                p.imports[i].arm = *r.pick(&[Arm::Always, Arm::Branch, Arm::Except]).unwrap();
            });
            "늦은 가져오기"
        }
        35 => {
            part_edit(m, r, imports, &mut |p, r| {
                let i = r.below(p.imports.len());
                p.imports[i].export = !p.imports[i].export;
            });
            "export"
        }
        36 => {
            let cls = name(c, r);
            part_edit(m, r, any, &mut |p, r| p.file_class = r.chance(50).then(|| cls.clone()));
            "file_class"
        }
        37 => {
            // 같은 이름 파일 더하기 · 새 폴더 · 뿌리
            let paths: Vec<&String> = c.originals.keys().collect();
            let like = (*r.pick(&paths).unwrap()).clone();
            let base = like.rsplit('/').next().unwrap();
            let dirs: BTreeSet<&str> = m.read.iter().map(|(p, _)| dir_of(p)).collect();
            let dirs: Vec<&str> = dirs.into_iter().collect();
            let dir = match r.below(4) {
                0 => format!("new{}", r.below(3)),
                1 => String::new(),
                _ => r.pick(&dirs).map_or_else(String::new, |d| d.to_string()),
            };
            let p = if dir.is_empty() { base.to_string() } else { format!("{dir}/{base}") };
            m.put(&p, c.originals[&like].clone(), r);
            touched.insert(p);
            "파일 더함"
        }
        38 => {
            if !m.read.is_empty() {
                let i = r.below(m.read.len());
                touched.insert(m.read.remove(i).0);
            }
            "파일 지움"
        }
        39 => {
            if let Some(i) = file_where(m, r, |_| true) {
                touched.insert(m.read[i].0.clone());
                m.read[i].1.manifest = r.chance(60).then(|| r.pick(&["rootpkg", "app", "shop"]).unwrap().to_string());
            }
            "꾸러미 설정"
        }
        40 => {
            // "앞머리/저장소 폴더" 꼴 가져오기를 둘 — 배운 앞머리 문턱을 넘나든다(Go)
            let dirs: BTreeSet<&str> = m.read.iter().map(|(p, _)| dir_of(p)).filter(|d| !d.is_empty()).collect();
            let dirs: Vec<String> = dirs.into_iter().map(String::from).collect();
            let pref = *r.pick(&["example.com/app", "github.com/x/shop"]).unwrap();
            part_edit(m, r, any, &mut |p, r| {
                for _ in 0..1 + r.below(2) {
                    if let Some(d) = r.pick(&dirs) {
                        let segs: Vec<&str> = d.split('/').collect();
                        let tail = segs[r.below(segs.len())..].join("/");
                        p.imports.push(Import { line: 1 + r.below(5) as u32, path: None, module: Some(format!("{pref}/{tail}")), alias: None, items: Vec::new(), renamed: Vec::new(), export: false, tail: false, lazy: Lazy::No, arm: Arm::Always, types: false });
                    }
                }
            });
            "배운 앞머리"
        }
        41 => {
            let paths: Vec<String> = m.read.iter().map(|(p, _)| p.clone()).collect();
            match r.below(4) {
                0 => m.emit = None,
                1 => m.emit = Some(paths.iter().filter(|_| r.chance(60)).cloned().collect()),
                _ => {
                    if let (Some(e), Some(p)) = (&mut m.emit, r.pick(&paths)) {
                        if !e.remove(p) {
                            e.insert(p.clone());
                        }
                    }
                }
            }
            "emit"
        }
        42 => {
            // 경로만 아는 파일 더하기
            let gone: Vec<String> = c.originals.keys().filter(|p| m.at(p).is_none()).cloned().collect();
            let p = match r.below(3) {
                0 => format!("assets{}/logo{}.svg", r.below(2), r.below(3)),
                1 => "app.py".to_string(),
                _ => r.pick(&gone).cloned().unwrap_or_else(|| "app.py".to_string()),
            };
            if m.at(&p).is_none() {
                if r.chance(50) {
                    m.bare.insert(p.clone());
                } else {
                    m.bare.remove(&p);
                }
                m.known.insert(p.clone());
                touched.insert(p);
            }
            "경로만 더함"
        }
        43 => {
            let known: Vec<String> = m.known.iter().cloned().collect();
            if let Some(p) = r.pick(&known) {
                m.known.remove(p);
                touched.insert(p.clone());
            }
            "경로만 지움"
        }
        44 => {
            // 읽는 파일 ↔ 경로만 아는 파일
            let known: Vec<String> = m.known.iter().cloned().collect();
            if r.chance(50) {
                if let Some(p) = r.pick(&known) {
                    let facts = c.originals.get(p).cloned().unwrap_or_else(|| {
                        let like: Vec<&Facts> = c.originals.values().collect();
                        (*r.pick(&like).unwrap()).clone()
                    });
                    m.put(p, facts, r);
                    touched.insert(p.clone());
                }
            } else if !m.read.is_empty() {
                let i = r.below(m.read.len());
                let p = m.read[i].0.clone();
                m.know(&p, r.chance(50));
                touched.insert(p);
            }
            "읽음 ↔ 경로만"
        }
        45 => {
            // 코드 파일 ↔ 읽지 않는 파일(`/` 표시만 뒤집힘)
            let known: Vec<String> = m.known.iter().cloned().collect();
            for _ in 0..1 + r.below(3) {
                if let Some(p) = r.pick(&known) {
                    if !m.bare.remove(p) {
                        m.bare.insert(p.clone());
                    }
                    touched.insert(p.clone());
                }
            }
            "읽지 않음 표시"
        }
        46 => {
            part_edit(m, r, imports, &mut |p, r| {
                let i = r.below(p.imports.len());
                p.imports[i].tail = !p.imports[i].tail;
            });
            "tail"
        }
        47 => {
            let to = name(c, r);
            part_edit(m, r, defs, &mut |p, r| {
                let i = r.below(p.defs.len());
                p.defs[i].renaming = match r.below(3) {
                    0 => None,
                    1 => Some(String::new()),
                    _ => Some(to.clone()),
                };
            });
            "바꿔 부르기"
        }
        48 => {
            // 반환형 바꾸기 · 지우기, 부름의 받는 쪽 부름 가리키기(return-type 이 읽는 칸)
            let (to, pick_ty) = (name(c, r), r.chance(50));
            if r.chance(50) {
                part_edit(m, r, defs, &mut |p, r| {
                    let i = r.below(p.defs.len());
                    p.defs[i].ret = pick_ty.then(|| to.clone());
                });
                "반환형"
            } else {
                part_edit(m, r, calls, &mut |p, r| {
                    let (i, j) = (r.below(p.calls.len()), r.below(p.calls.len()));
                    p.calls[i].recv_call = (i != j && r.chance(70)).then_some(j as u32);
                });
                "받는 쪽 부름"
            }
        }
        49 => {
            // 부름의 받는 쪽 변수가 만든 타입(new_assign 이 읽는 칸) — 다른 이름 · 한정 이름으로 바꾸거나 지움. 또는 전역에 내놓은 이름 · 이름 없는 require(qual_proof 가 읽는 칸)
            let to = name(c, r);
            if r.chance(50) {
                let paths: Vec<&String> = c.originals.keys().collect();
                let (from, target) = ((*r.pick(&paths).unwrap()).clone(), (*r.pick(&paths).unwrap()).clone());
                part_edit(m, r, any, &mut |p, r| {
                    let mark = if r.chance(50) { ("=global ".to_string(), to.clone(), String::new()) } else { ("=require".to_string(), relative(dir_of(&from), &target), String::new()) };
                    match p.fields.iter().position(|f| f.0 == mark.0) {
                        Some(i) if r.chance(50) => drop(p.fields.remove(i)),
                        _ => p.fields.push(mark),
                    }
                });
                return "전역 이름 · 이름 없는 require";
            }
            part_edit(m, r, calls, &mut |p, r| {
                let i = r.below(p.calls.len());
                p.calls[i].made = r.chance(70).then(|| if r.chance(30) { format!("{to}.{to}") } else { to.clone() });
            });
            "만든 타입"
        }
        _ => {
            // 목록 차례 — 처음부터 푸는 쪽의 번호만 달라진다
            for i in (1..m.read.len()).rev() {
                m.read.swap(i, r.below(i + 1));
            }
            "차례 섞음"
        }
    }
}

/// 쓰임 표를 쓴 파일마다 나눈다
fn pieces(table: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for line in table.split_inclusive('\n') {
        out.entry(line.split('\t').next().unwrap().to_string()).or_default().push_str(line);
    }
    out
}

fn start<'s>(specs: &'s [Spec], m: &Model, o: IncrOpts) -> Incr<'s> {
    Incr::new(specs, m.files(), m.emit_set(), o, &mut Laps::default()).0
}

/// touched 의 지금 상태를 알리고, 표 · 조각이 처음부터 푼 것과 같은지 본다. 표를 낸다
fn step(specs: &[Spec], m: &Model, incr: &mut Incr, shadow: &mut BTreeMap<String, String>, touched: &[String], threads: usize, what: &str) -> (String, usize) {
    let changes = touched.iter().map(|p| Change { path: p.clone(), facts: m.facts_of(p) }).collect();
    let delta = incr.apply(changes, m.emit_set(), &mut Laps::default());
    let want = sites(specs, &m.files(), m, threads);
    let got = incr.table();
    if want != got {
        // 지금 상태의 번호 차례로 처음부터 풀어, 차례 의존인지 고쳐 온 상태가 틀렸는지 가른다
        let ordered: Vec<FileFacts> = incr.files().iter().filter(|f| !f.path.is_empty()).map(|f| FileFacts { path: f.path.clone(), facts: f.facts.clone() }).collect();
        let why = if sites(specs, &ordered, m, threads) == got { "같은 파일을 차례만 바꿔 풀어도 답이 다르다(풀이의 차례 의존)" } else { "고쳐 온 상태가 틀렸다" };
        common::same_text(&want, &got, &format!("{what} — {why}"));
    }
    // 알린 조각만 갈아 끼워도 같은 표
    let rerowed = delta.rerowed;
    apply_pieces(shadow, delta, what);
    common::same_text(&got, &shadow.values().map(String::as_str).collect::<String>(), &format!("{what} — 조각"));
    (got, rerowed)
}

/// 표의 두 판에서 한쪽에만 있는 줄 가운데, 읽지 않는 파일로 가는 것이 있는가
fn unread_line_moved(before: &str, after: &str, unread: &BTreeSet<String>) -> bool {
    let (a, b): (BTreeSet<&str>, BTreeSet<&str>) = (before.lines().collect(), after.lines().collect());
    a.symmetric_difference(&b).any(|l| l.split('\t').nth(2).is_some_and(|to| unread.contains(to)))
}

/// 읽지 않는 파일에 닿는 규칙이 저마다 있는 갈래 — 걸음에서 그 선이 정말 바뀌어야 한다
const LINKS_UNREAD: [&str; 5] = ["cmake", "dockerfile", "bash", "kconfig", "css"];

/// t0 고침 갈래마다, 그 고침 하나뿐인 걸음 가운데 (표가 바뀐 수, 그 가운데 읽지 않는 파일로 가는 줄이 바뀐 수)
type Alone = BTreeMap<&'static str, (usize, usize)>;

fn run(specs: &[Spec], family: &str, ids: &[&str], steps: usize, o: IncrOpts, seed: u64) -> Alone {
    let c = corpus(specs, family, ids);
    let mut m = Model::start(&c);
    let mut r = Rng::new(seed);
    let mut incr = start(specs, &m, o);
    let mut last = incr.table();
    assert!(!last.is_empty(), "{family}: 말뭉치가 낸 줄이 없다");
    common::same_text(&sites(specs, &m.files(), &m, o.threads), &last, family);
    let mut shadow = pieces(&last);
    let (mut moved, mut narrow, mut to_unread) = (0, 0, 0);
    let mut alone = Alone::new();
    for n in 0..steps {
        let mut touched = BTreeSet::new();
        let mut what: Vec<&'static str> = Vec::new();
        let mut unread = m.unread();
        // 가끔 처음으로 되돌린다 — 고침이 쌓여 풀 거리가 없어지지 않게
        if r.chance(3) {
            touched.extend(m.read.iter().map(|(p, _)| p.clone()));
            touched.extend(m.known.iter().cloned());
            m = Model::start(&c);
            touched.extend(c.originals.keys().cloned());
            what.push("처음으로");
        }
        let batch = match r.below(100) {
            0..=79 => 1,
            80..=95 => 2 + r.below(19),
            _ => 200 + r.below(200),
        };
        for _ in 0..batch {
            what.push(mutate(specs, &c, &mut m, &mut r, &mut touched));
        }
        unread.extend(m.unread());
        let single = (what.len() == 1).then(|| what[0]).filter(|w| UNREAD_KINDS.contains(w));
        let mut touched: Vec<String> = touched.into_iter().collect();
        // 안 바뀐 파일을 알리기도 한다
        if r.chance(10) {
            if let Some((p, _)) = r.pick(&m.read) {
                if !touched.contains(p) {
                    touched.push(p.clone());
                }
            }
        }
        for i in (1..touched.len()).rev() {
            touched.swap(i, r.below(i + 1));
        }
        what.truncate(8);
        let (got, rerowed) = step(specs, &m, &mut incr, &mut shadow, &touched, o.threads, &format!("{family} 씨앗 {seed} 스레드 {} {n}걸음 {what:?}", o.threads));
        moved += usize::from(got != last);
        let linked = unread_line_moved(&last, &got, &unread);
        to_unread += usize::from(linked);
        if let Some(w) = single {
            let count = alone.entry(w).or_default();
            count.0 += usize::from(got != last);
            count.1 += usize::from(linked);
        }
        let emitted = m.read.iter().filter(|(p, _)| m.emit.as_ref().is_none_or(|e| e.contains(p))).count();
        narrow += usize::from(rerowed < emitted);
        last = got;
    }
    eprintln!("{family} 스레드 {}: {steps}걸음 가운데 표가 바뀐 것 {moved} · 줄을 일부만 다시 푼 것 {narrow} · 읽지 않는 파일로 가는 줄이 바뀐 것 {to_unread}", o.threads);
    // 읽지 않는 파일에 닿는 길을 한 번도 안 지나면 그 고침들이 빈 것이다
    assert!(!LINKS_UNREAD.contains(&family) || to_unread > 0, "{family}: 읽지 않는 파일로 가는 줄이 한 번도 안 바뀌었다");
    // 늘 전부 다시 풀면 같음 시험이 빠진 열쇠를 못 본다
    assert!(narrow * 2 >= steps, "{family}: {steps}걸음 가운데 일부만 다시 푼 것이 {narrow}뿐");
    // 고침이 표를 거의 안 바꾸면 시험이 아무것도 안 보는 것. 파일이 적은 갈래(dockerfile · zig)는 다섯에 하나 남짓이다
    assert!(moved * 10 >= steps, "{family}: {steps}걸음 가운데 표가 바뀐 것이 {moved}뿐");
    alone
}

fn steps() -> usize {
    std::env::var("CODE_LANES_EQUIV_STEPS").ok().and_then(|v| v.parse().ok()).unwrap_or(200)
}

/// 갈래마다 · 스레드 1과 4로 함께 돈다
fn every(families: &[(&str, &[&str])], full_pct: u8) {
    let specs = spec::load(None).unwrap();
    let only = std::env::var("CODE_LANES_EQUIV_FAMILY").ok();
    let steps = steps();
    let mut alone = Alone::new();
    std::thread::scope(|sc| {
        let mut runs = Vec::new();
        for (n, &(family, ids)) in families.iter().enumerate() {
            if only.as_deref().is_some_and(|o| o != family) {
                continue;
            }
            for threads in [1, 4] {
                let specs = &specs;
                let o = IncrOpts { threads, full_pct, ..Default::default() };
                runs.push(sc.spawn(move || run(specs, family, ids, steps, o, (n * 10 + threads) as u64)));
            }
        }
        for t in runs {
            for (kind, n) in t.join().unwrap_or_else(|e| std::panic::resume_unwind(e)) {
                let count = alone.entry(kind).or_default();
                count.0 += n.0;
                count.1 += n.1;
            }
        }
    });
    eprintln!("t0 고침 하나뿐인 걸음 가운데 (표가 바뀐 것, 읽지 않는 파일로 가는 줄이 바뀐 것): {alone:?}");
    // 갈래를 모두 돌 때만 — 하나만 돌면 그 갈래에 없는 고침이 있다(뿌리 index 파일)
    if only.is_none() && families.len() == FAMILIES.len() {
        let count = |k: &str| alone.get(k).copied().unwrap_or_default();
        let idle: Vec<&str> = UNREAD_KINDS.into_iter().filter(|k| count(k).0 == 0).collect();
        assert!(idle.is_empty(), "표를 한 번도 안 바꾼 고침: {idle:?}");
        // 더하기 · 지우기 · 이름 바꾸기는 읽지 않는 파일로 가는 줄까지 바꿔 봐야 한다
        let idle: Vec<&str> = UNREAD_KINDS[..3].iter().copied().filter(|k| count(k).1 == 0).collect();
        assert!(idle.is_empty(), "읽지 않는 파일로 가는 줄을 한 번도 안 바꾼 고침: {idle:?}");
    }
}

#[test]
fn random_edits_match_a_fresh_resolve() {
    // full_pct 100 — 통째로 가는 길이 빠진 열쇠를 가리지 않게
    every(&FAMILIES, 100);
}

/// 다시 풀 파일이 많으면 통째로 가는 길(기본 30%)도 같은 표
#[test]
fn default_full_pct_matches_too() {
    every(&FAMILIES[..3], IncrOpts::default().full_pct);
}

/// 경로만 아는 파일(--paths)이 들고 나고, 읽는 파일이 되었다가 돌아온다 — Dockerfile 이 COPY 하는 app.py
#[test]
fn path_only_files_come_go_and_become_read_files() {
    let specs = spec::load(None).unwrap();
    let texts = [("Dockerfile", "FROM python:3\nCOPY app.py /app/\n"), ("app.py", "def main():\n    pass\n")].map(|(p, t)| (p.to_string(), t.to_string()));
    let mut facts: BTreeMap<String, Facts> = common::facts(&texts).into_iter().map(|f| (f.path, f.facts)).collect();
    let mut m = Model { read: vec![("Dockerfile".to_string(), facts.remove("Dockerfile").unwrap())], known: BTreeSet::new(), bare: BTreeSet::new(), emit: None, dirty: BTreeSet::new() };
    let app = facts.remove("app.py").unwrap();
    let mut incr = start(&specs, &m, IncrOpts::default());
    assert_eq!(incr.table(), "");
    let mut shadow = BTreeMap::new();
    let mut r = Rng::new(1);
    let named = "Dockerfile\t2\tapp.py\tapp\timport\t";
    let bare = "Dockerfile\t2\tapp.py\t\timport\t";
    // (무엇, app.py 를 어떻게, 있어야 하는 줄 앞머리 — None 이면 빈 표)
    let states: [(&str, Option<bool>, Option<&str>); 9] = [
        ("경로만 더함", Some(false), Some(bare)),
        ("읽는 파일이 됨", Some(true), Some(named)),
        ("다시 경로만", Some(false), Some(bare)),
        ("경로만 지움", None, None),
        ("읽는 파일로 더함", Some(true), Some(named)),
        ("읽는 파일 지움", None, None),
        ("경로만 다시", Some(false), Some(bare)),
        ("지움", None, None),
        ("경로만 또", Some(false), Some(bare)),
    ];
    for (what, state, want) in states {
        m.known.remove("app.py");
        if let Some(i) = m.at("app.py") {
            m.read.remove(i);
        }
        match state {
            Some(true) => m.put("app.py", app.clone(), &mut r),
            Some(false) => {
                m.known.insert("app.py".to_string());
            }
            None => {}
        }
        let (got, _) = step(&specs, &m, &mut incr, &mut shadow, &["app.py".to_string()], 1, what);
        match want {
            Some(w) => assert!(got.starts_with(w) && got.lines().count() == 1, "{what}: {got:?}"),
            None => assert_eq!(got, "", "{what}"),
        }
    }
}

/// 읽지 않는 파일(`/` 줄)이 들고 나고 코드 파일과 오가며, 뿌리 CMakeLists.txt 가 있는가에 달린 선(unread_when 의 root_index)이 따라온다
#[test]
fn unread_files_and_root_index_follow_the_lists() {
    let specs = spec::load(None).unwrap();
    const ROOT: &str = "project(x)\n";
    let mut m = model(&[("app/main.cpp", Src("#include <version>\n")), ("app/version", Known), ("sub/CMakeLists.txt", Src("include(${CMAKE_SOURCE_DIR}/top.txt)\n")), ("top.txt", Unread)]);
    let mut incr = start(&specs, &m, IncrOpts { threads: 1, full_pct: 100, ..Default::default() });
    let header = "app/main.cpp\t1\tapp/version\t";
    let top = "sub/CMakeLists.txt\t1\ttop.txt\t";
    let has = |t: &str, head: &str| t.lines().any(|l| l.starts_with(head));
    let first = incr.table();
    assert_eq!((has(&first, header), has(&first, top)), (true, false), "{first}");
    // (무엇, 바꿀 파일, 새 상태, 머리 이름 줄, 뿌리 선)
    let turns: [(&str, &str, To, bool, bool); 11] = [
        ("코드 파일 → 읽지 않는 파일", "app/version", Unread, false, false),
        ("다시 코드 파일", "app/version", Known, true, false),
        ("뿌리 CMakeLists.txt 생김", "CMakeLists.txt", Src(ROOT), true, true),
        ("뿌리 CMakeLists.txt 가 읽지 않는 파일이 됨", "CMakeLists.txt", Unread, true, false),
        ("경로만 아는 파일이 됨", "CMakeLists.txt", Known, true, true),
        ("뿌리 CMakeLists.txt 지움", "CMakeLists.txt", Gone, true, false),
        ("다시 생김", "CMakeLists.txt", Src(ROOT), true, true),
        ("가리키는 파일 지움", "top.txt", Gone, true, false),
        ("읽지 않는 파일로 다시", "top.txt", Unread, true, true),
        ("읽지 않는 머리 이름", "app/version", Unread, false, true),
        ("지움", "app/version", Gone, false, true),
    ];
    for (what, path, to, want_header, want_top) in turns {
        let (_, got, want) = turn(&specs, &mut m, &mut incr, path, to);
        common::same_text(&want, &got, what);
        assert_eq!((has(&got, header), has(&got, top)), (want_header, want_top), "{what}: {got}");
    }
}

/// 다 지웠다가 다시 넣는다 — 번호는 모두 새것이고 앞 자리는 빈칸으로 남는다
#[test]
fn everything_removed_and_added_again() {
    let specs = spec::load(None).unwrap();
    let c = corpus(&specs, FAMILIES[0].0, FAMILIES[0].1);
    let mut m = Model::start(&c);
    let mut incr = start(&specs, &m, IncrOpts::default());
    let first = incr.table();
    let mut shadow = pieces(&first);
    let paths: Vec<String> = c.originals.keys().cloned().collect();
    let slots = incr.files().len();
    m.read.clear();
    m.known.clear();
    assert_eq!(step(&specs, &m, &mut incr, &mut shadow, &paths, 1, "다 지움").0, "");
    m = Model::start(&c);
    assert_eq!(step(&specs, &m, &mut incr, &mut shadow, &paths, 1, "다시 넣음").0, first);
    assert_eq!(incr.files().len(), slots * 2, "지운 자리는 빈칸으로 두고 새 파일은 뒤에 붙인다");
}

/// 손으로 적는 작은 저장소의 파일 상태
#[derive(Clone, Copy)]
enum To<'a> {
    /// 읽는 파일 — 그 글
    Src(&'a str),
    /// 있다는 것만 아는 파일(--paths)
    Known,
    /// 읽지 않는 파일(--paths 의 `/` 줄)
    Unread,
    Gone,
}

fn facts_from(path: &str, src: &str) -> Facts {
    common::facts(&[(path.to_string(), src.to_string())]).remove(0).facts
}

fn set(m: &mut Model, path: &str, to: To) {
    m.known.remove(path);
    m.bare.remove(path);
    let at = m.at(path);
    let read = match to {
        To::Src(src) => Some(facts_from(path, src)),
        To::Known | To::Unread | To::Gone => None,
    };
    match (read, at) {
        (Some(facts), Some(i)) => m.read[i].1 = facts,
        (Some(facts), None) => m.read.push((path.to_string(), facts)),
        (None, at) => {
            if let Some(i) = at {
                m.read.remove(i);
            }
            if matches!(to, To::Known | To::Unread) {
                m.known.insert(path.to_string());
            }
            if matches!(to, To::Unread) {
                m.bare.insert(path.to_string());
            }
        }
    }
}

fn model(files: &[(&str, To)]) -> Model {
    let mut m = Model { read: Vec::new(), known: BTreeSet::new(), bare: BTreeSet::new(), emit: None, dirty: BTreeSet::new() };
    files.iter().for_each(|&(p, to)| set(&mut m, p, to));
    m
}

/// 파일 하나를 바꿔 알린 결과 — (바뀜, 고쳐 온 표, 처음부터 푼 표)
fn turn(specs: &[Spec], m: &mut Model, incr: &mut Incr, path: &str, to: To) -> (Delta, String, String) {
    set(m, path, to);
    let delta = incr.apply(vec![Change { path: path.to_string(), facts: m.facts_of(path) }], m.emit_set(), &mut Laps::default());
    (delta, incr.table(), sites(specs, &m.files(), m, 1))
}

/// lib.py 와 그것을 쓰는 파일 여덟
fn users_of_lib(lib: &str) -> Vec<(String, String)> {
    let mut out = vec![("lib.py".to_string(), lib.to_string())];
    out.extend((0..8).map(|i| (format!("use{i}.py"), "from lib import get, put\n\ndef run():\n    get()\n".to_string())));
    out
}

fn model_of(texts: &[(String, String)]) -> Model {
    model(&texts.iter().map(|(p, t)| (p.as_str(), To::Src(t))).collect::<Vec<_>>())
}

const LIB: &str = "def get():\n    pass\n\ndef put():\n    pass\n";

#[test]
fn body_edit_resolves_only_that_file() {
    let specs = spec::load(None).unwrap();
    let mut m = model_of(&users_of_lib(LIB));
    let mut incr = start(&specs, &m, IncrOpts::default());
    let first = incr.table();
    let (delta, got, want) = turn(&specs, &mut m, &mut incr, "use3.py", To::Src("from lib import get, put\n\ndef run():\n    get(); put()\n"));
    assert_eq!(got, want);
    assert_ne!(got, first);
    assert_eq!((delta.full, delta.reimported, delta.rerowed), (false, 1, 1), "{:?}", delta.pieces);
    assert_eq!(delta.pieces.len(), 1);
    // 알린 것만 있고 안 바뀌었으면 그 파일을 다시 풀 뿐 낼 조각이 없다
    let (delta, ..) = turn(&specs, &mut m, &mut incr, "use3.py", To::Src("from lib import get, put\n\ndef run():\n    get(); put()\n"));
    assert_eq!((delta.rerowed, delta.pieces.len()), (1, 0));
}

#[test]
fn line_shift_resolves_only_line_readers() {
    let specs = spec::load(None).unwrap();
    let mut texts = users_of_lib(LIB);
    // use0 은 get, use1 은 put 만 쓴다. 나머지는 lib 의 정의를 안 가리킨다
    texts.truncate(3);
    texts[2].1 = "from lib import put\n\ndef run():\n    put()\n".into();
    texts.extend((0..8).map(|i| (format!("other{i}.py"), "def alone():\n    alone()\n".to_string())));
    let mut m = model_of(&texts);
    let mut incr = start(&specs, &m, IncrOpts::default());
    // (lib.py 의 새 글, 다시 푸는 파일 수) — 사이에 빈 줄: put 만 밀림 · 맨 위 빈 줄: 둘 다 · 맨 아래 빈 줄: 아무도 안 밀림
    let steps = [("def get():\n    pass\n\n\ndef put():\n    pass\n", 2), ("\ndef get():\n    pass\n\n\ndef put():\n    pass\n", 3), ("\ndef get():\n    pass\n\n\ndef put():\n    pass\n\n", 1)];
    for (lib, rerowed) in steps {
        let (delta, got, want) = turn(&specs, &mut m, &mut incr, "lib.py", To::Src(lib));
        assert_eq!(got, want, "{lib:?}");
        assert_eq!((delta.full, delta.reimported, delta.rerowed), (false, 1, rerowed), "{lib:?} {:?}", delta.pieces);
    }
}

#[test]
fn new_unrelated_file_does_not_dirty_everything() {
    let specs = spec::load(None).unwrap();
    let mut m = model_of(&users_of_lib(LIB));
    let mut incr = start(&specs, &m, IncrOpts::default());
    // 새 폴더에, 이름이 안 겹치게 — 있는 폴더에 넣으면 그 폴더 꾸러미를 읽는 형제 파일이 모두 걸린다
    let (delta, got, want) = turn(&specs, &mut m, &mut incr, "fresh/only.py", To::Src("def zz_nobody():\n    pass\n"));
    assert_eq!(got, want);
    assert!(!delta.full && delta.rerowed <= 3, "{delta:?}");
    // 파일이 더해지면 가져오기는 모두 다시 푼다
    assert_eq!(delta.reimported, 10);
}

#[test]
fn renaming_a_common_name_takes_the_full_path() {
    let specs = spec::load(None).unwrap();
    let mut m = model_of(&users_of_lib(LIB));
    let mut incr = start(&specs, &m, IncrOpts::default());
    let first = incr.table();
    let (delta, got, want) = turn(&specs, &mut m, &mut incr, "lib.py", To::Src("def fetch():\n    pass\n\ndef put():\n    pass\n"));
    assert_eq!(got, want);
    assert_ne!(got, first);
    assert!(delta.full, "{delta:?}");
    assert_eq!((delta.reimported, delta.rerowed), (9, 9));
}

/// 끄기 각본 하나 — 파일 하나를 바꾸면 다른 파일의 줄이 달라지고, 그 파일이 다시 풀릴 까닭이 갈래 `kind` 하나뿐이다
struct Scenario {
    name: &'static str,
    /// 끄면 어긋나야 하는 열쇠 갈래(KEY_KINDS)
    kind: &'static str,
    files: &'static [(&'static str, To<'static>)],
    /// 바꿀 파일과 새 상태
    change: (&'static str, To<'static>),
    /// 바꾼 뒤의 표에만 있거나(true) 앞의 표에만 있는(false) 줄의 앞머리 — 각본이 뜻한 길을 정말 지나는지
    line: (bool, &'static str),
}

use To::{Gone, Known, Src, Unread};

const PY_ALONE: &str = "def alone():\n    pass\n";

/// Fam · Pkg 를 뺀 14갈래 + 경로만 아는 파일의 네 가지 오감(더하기 · 지우기 · 읽는 파일이 됨 · 그 반대)
const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "하위 모듈 파일이 생김(rows 의 sub() → file)",
        kind: "dir",
        files: &[("pkg/__init__.py", Src("")), ("a.py", Src("from pkg import mod\n"))],
        change: ("pkg/mod.py", Src("")),
        line: (true, "a.py\t1\tpkg/mod.py\t"),
    },
    Scenario {
        name: "다른 자리의 같은 이름 파일이 생김(rows 의 by_suffix)",
        kind: "base",
        files: &[("x/pkg/__init__.py", Src("")), ("a.py", Src("from pkg import mod\nmod.f()\n"))],
        change: ("y/pkg/mod.py", Src("")),
        line: (true, "a.py\t2\ty/pkg/mod.py\t"),
    },
    Scenario {
        name: "Go 앞머리가 문턱(2번)을 넘음",
        kind: "prefixes",
        files: &[
            ("store/open.go", Src("package store\n\nfunc Open() {}\n")),
            ("util/u.go", Src("package util\n\nfunc U() {}\n")),
            ("x.go", Src("package main\n\nimport \"example.com/app/store\"\n\nfunc x() {\n\tstore.Open()\n}\n")),
            ("y.go", Src("package main\n\nfunc y() {}\n")),
        ],
        change: ("y.go", Src("package main\n\nimport \"example.com/app/util\"\n\nfunc y() {\n\tutil.U()\n}\n")),
        line: (true, "x.go\t6\tstore/open.go\tOpen\tcall"),
    },
    Scenario {
        name: "꾸러미 선언이 생겨 받는 쪽이 꾸러미 이름이 됨",
        kind: "pkgtail",
        files: &[("A.java", Src("package p;\nclass A { void r() { v3.frob(); } }\n")), ("C.java", Src("package p2;\nclass C { void frob() {} }\n")), ("B.java", Src("class B {}\n"))],
        change: ("B.java", Src("package x.v3;\nclass B {}\n")),
        line: (false, "A.java\t2\tC.java\tfrob\tcall"),
    },
    Scenario {
        // Dart 는 prove 가 연 파일의 꼴(shape)까지 읽어 Exports 가 홀로 드러나지 않는다 — prove 가 없는 Agda 로 본다
        name: "저장소의 첫 export",
        kind: "exports",
        files: &[("a.agda", Src("module a where\nopen import b\n\nx : Set\nx = foo\n")), ("b.agda", Src("module b where\nopen import c\n")), ("c.agda", Src("module c where\n\nfoo : Set\nfoo = Set\n"))],
        change: ("b.agda", Src("module b where\nopen import c public\n")),
        line: (true, "a.agda\t5\tc.agda\tfoo\tcall"),
    },
    Scenario {
        // 지금 든 언어 설정으로는 Def 서명이 꾸러미를 담아 Package 가 홀로 드러나지 않는다. 꾸러미 절이 있는 언어가 qual_visible 을
        // 쓰면(run 에서 java 에 켠다) 담는 정의의 파일이 내 꾸러미로 옮겨 온 것은 Package 로만 안다
        name: "받는 쪽 클래스의 파일이 내 꾸러미로 옮겨 옴(qual_visible)",
        kind: "package",
        files: &[("A.java", Src("package p;\nclass A { void r() { util.frob(); } }\n")), ("C.java", Src("package p2;\nclass C { void frob() {} }\n")), ("U.java", Src("package q;\nclass util {}\n"))],
        change: ("U.java", Src("package p;\nclass util {}\n")),
        line: (false, "A.java\t2\tC.java\tfrob\tcall"),
    },
    Scenario {
        name: "받는 쪽과 같은 이름의 담는 정의가 생김(안쪽 클래스)",
        kind: "holder",
        files: &[("a.py", Src("def run(obj):\n    obj.frob()\n")), ("c.py", Src("class C:\n    def frob(self):\n        pass\n")), ("b.py", Src("class Outer:\n    pass\n"))],
        change: ("b.py", Src("class Outer:\n    class obj:\n        pass\n")),
        line: (false, "a.py\t2\tc.py\tfrob\tcall"),
    },
    Scenario {
        name: "가져오던 한정 이름이 저장소에 생김(by_def 가져오기)",
        kind: "module",
        files: &[("A.java", Src("package p;\nimport q.Util;\nclass A { void r() { Util.frob(); } }\n")), ("Impl.java", Src("package r;\nclass Util { static void frob() {} }\n"))],
        change: ("Impl.java", Src("package q;\nclass Util { static void frob() {} }\n")),
        line: (true, "A.java\t2\tImpl.java\t"),
    },
    Scenario {
        name: "부르던 이름의 정의가 생김",
        kind: "def",
        files: &[("a.rb", Src("def run\n  frob()\nend\n")), ("b.rb", Src("def other\nend\n"))],
        change: ("b.rb", Src("def other\nend\ndef frob\nend\n")),
        line: (true, "a.rb\t2\tb.rb\tfrob\tcall"),
    },
    Scenario {
        name: "거쳐 가는 파일이 그 이름에 다시 대입",
        kind: "shape",
        files: &[("a.py", Src("from m import f\n")), ("m.py", Src("from impl import f\n")), ("impl.py", Src("def f():\n    pass\n"))],
        change: ("m.py", Src("from impl import f\nf = wrap(f)\n")),
        line: (false, "a.py\t1\timpl.py\t"),
    },
    Scenario {
        name: "경로만 알던 파일이 읽는 파일이 됨",
        kind: "pathonly",
        files: &[("Dockerfile", Src("FROM python:3\nCOPY app.py /app/\n")), ("app.py", Known)],
        change: ("app.py", Src(PY_ALONE)),
        line: (true, "Dockerfile\t2\tapp.py\tapp\timport"),
    },
    Scenario {
        name: "읽던 파일이 경로만 아는 파일이 됨",
        kind: "pathonly",
        files: &[("Dockerfile", Src("FROM python:3\nCOPY app.py /app/\n")), ("app.py", Src(PY_ALONE))],
        change: ("app.py", Known),
        line: (true, "Dockerfile\t2\tapp.py\t\timport"),
    },
    Scenario {
        name: "경로만 아는 파일이 더해짐",
        kind: "dir",
        files: &[("pkg/__init__.py", Src("")), ("a.py", Src("from pkg import mod\n"))],
        change: ("pkg/mod.py", Known),
        line: (true, "a.py\t1\tpkg/mod.py\t\timport"),
    },
    Scenario {
        name: "경로만 아는 파일이 지워짐",
        kind: "dir",
        files: &[("pkg/__init__.py", Src("")), ("a.py", Src("from pkg import mod\n")), ("pkg/mod.py", Known)],
        change: ("pkg/mod.py", Gone),
        line: (false, "a.py\t1\tpkg/mod.py\t\timport"),
    },
    Scenario {
        name: "머리 파일의 필드 타입이 바뀜(header_vars)",
        kind: "vars",
        files: &[
            ("db.cc", Src("#include \"db.h\"\nvoid DB::Put() {\n  p_->run();\n}\n")),
            ("db.h", Src("class DB {\n  Foo* p_;\n  void Put();\n};\n")),
            ("foo.h", Src("class Foo {\n public:\n  void run() {}\n};\n")),
            ("bar.h", Src("class Bar {\n public:\n  void run() {}\n};\n")),
        ],
        change: ("db.h", Src("class DB {\n  Bar* p_;\n  void Put();\n};\n")),
        line: (true, "db.cc\t3\tbar.h\trun\tcall"),
    },
    Scenario {
        name: "거쳐 가는 파일의 가져오기 답이 달라짐(같은 꼬리 파일이 하나 더)",
        kind: "res",
        files: &[("app/a.py", Src("from b import f\n")), ("lib/b.py", Src("from util import f\n")), ("x/util.py", Src("def f():\n    pass\n"))],
        change: ("y/util.py", Src("")),
        line: (true, "app/a.py\t1\tlib/b.py\t"),
    },
    Scenario {
        name: "가리키던 정의의 줄이 밀림",
        kind: "line",
        files: &[("a.py", Src("from c import f\nf()\n")), ("c.py", Src("def f():\n    pass\n"))],
        change: ("c.py", Src("\ndef f():\n    pass\n")),
        line: (true, "a.py\t2\tc.py\tf\tcall\t2"),
    },
];

/// 갈래마다 손으로 적은 각본 — 그 갈래를 끄면 반드시 어긋나고, 켜면 처음부터 푼 것과 같다. 무작위 걸음에 맡기지 않는다
#[test]
fn each_key_kind_is_caught_when_muted() {
    let mut specs = spec::load(None).unwrap();
    specs.iter_mut().find(|s| s.id == "java").unwrap().conf.qual_visible = true;
    let mut covered = BTreeSet::new();
    let mut wrong = Vec::new();
    for sc in SCENARIOS {
        let bit = KEY_KINDS.iter().position(|k| *k == sc.kind).unwrap_or_else(|| panic!("모르는 갈래 {}", sc.kind));
        covered.insert(sc.kind);
        for mute in [false, true] {
            let mut m = model(sc.files);
            // full_pct 100 — 통째 길이 빠진 열쇠를 가리지 않게
            let o = IncrOpts { threads: 1, full_pct: 100, mute: if mute { 1 << bit } else { 0 }, ..Default::default() };
            let mut incr = start(&specs, &m, o);
            let before = incr.table();
            assert_eq!(before, sites(&specs, &m.files(), &m, 1), "{}: 처음", sc.name);
            let (_, got, want) = turn(&specs, &mut m, &mut incr, sc.change.0, sc.change.1);
            let (in_after, head) = sc.line;
            let has = |t: &str| t.lines().any(|l| l.starts_with(head));
            assert_eq!((has(&before), has(&want)), (!in_after, in_after), "{}: 각본이 뜻한 줄이 아니다\n--- 앞\n{before}--- 뒤\n{want}", sc.name);
            if !mute {
                common::same_text(&want, &got, sc.name);
            } else if got == want {
                wrong.push(format!("{} — {} 를 꺼도 같다", sc.name, sc.kind));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let all: BTreeSet<&str> = KEY_KINDS.into_iter().filter(|k| !["fam", "pkg"].contains(k)).collect();
    assert_eq!(covered, all, "각본이 없는 갈래");
}

/// 확인(IncrOpts::verify)은 끈 열쇠 때문에 틀린 표를 그 바퀴에 고치고 상태를 새로 짓는다
#[test]
fn verify_heals_a_muted_key() {
    let mut specs = spec::load(None).unwrap();
    specs.iter_mut().find(|s| s.id == "java").unwrap().conf.qual_visible = true;
    for sc in SCENARIOS {
        let bit = KEY_KINDS.iter().position(|k| *k == sc.kind).unwrap();
        let mut m = model(sc.files);
        let mut incr = start(&specs, &m, IncrOpts { threads: 1, full_pct: 100, verify: true, mute: 1 << bit });
        let mut held = pieces(&incr.table());
        let (delta, got, want) = turn(&specs, &mut m, &mut incr, sc.change.0, sc.change.1);
        assert!(delta.healed > 0, "{}: {} 를 껐는데 고친 조각이 없다", sc.name, sc.kind);
        common::same_text(&want, &got, sc.name);
        // 받는 쪽은 알린 조각만 갈아 끼워도 고친 표가 된다
        apply_pieces(&mut held, delta, sc.name);
        common::same_text(&got, &held.values().map(String::as_str).collect::<String>(), &format!("{} — 조각", sc.name));
        // 끈 갈래를 되돌리고 같은 파일들을 그대로 알린다 — 고칠 것이 없어야 한다
        incr.set_mute(0);
        let reader = sc.line.1.split('\t').next().unwrap();
        let (delta, got, want) = turn_same(&specs, &m, &mut incr, reader);
        assert_eq!((delta.healed, delta.pieces.len()), (0, 0), "{}: 되돌린 다음 바퀴", sc.name);
        common::same_text(&want, &got, sc.name);
    }
}

/// 조각만 갈고 상태를 두면 여기서 드러난다: 꺼 둔 갈래 때문에 A.java 의 가져오기 답(res)이 낡고, Impl.java 의 줄만 밀면
/// A.java 는 가져오기를 다시 풀지 않는다 — 상태를 새로 지었을 때만 그 밀림이 A.java 까지 닿는다
#[test]
fn verify_rebuilds_the_state_not_only_the_pieces() {
    let specs = spec::load(None).unwrap();
    let sc = SCENARIOS.iter().find(|s| s.kind == "module").unwrap();
    let bit = KEY_KINDS.iter().position(|k| *k == sc.kind).unwrap();
    let mut m = model(sc.files);
    let mut incr = start(&specs, &m, IncrOpts { threads: 1, full_pct: 100, verify: true, mute: 1 << bit });
    let (delta, ..) = turn(&specs, &mut m, &mut incr, sc.change.0, sc.change.1);
    assert!(delta.healed > 0);
    incr.set_mute(0);
    let (delta, got, want) = turn(&specs, &mut m, &mut incr, "Impl.java", Src("package q;\n\nclass Util { static void frob() {} }\n"));
    assert_eq!(delta.healed, 0, "낡은 상태가 남았다");
    common::same_text(&want, &got, sc.name);
}

/// 받는 쪽이 조각 표에 delta 를 갈아 끼운다
fn apply_pieces(held: &mut BTreeMap<String, String>, delta: Delta, what: &str) {
    for p in delta.pieces {
        if p.text.is_empty() {
            assert!(held.remove(&p.path).is_some(), "{what}: 없던 조각을 비웠다 {}", p.path);
        } else {
            assert_ne!(held.get(&p.path).map(String::as_str), Some(&*p.text), "{what}: 안 바뀐 조각을 냈다 {}", p.path);
            held.insert(p.path, p.text.to_string());
        }
    }
}

/// 파일 하나를 바꾸지 않은 채 알린다
fn turn_same(specs: &[Spec], m: &Model, incr: &mut Incr, path: &str) -> (Delta, String, String) {
    let delta = incr.apply(vec![Change { path: path.to_string(), facts: m.facts_of(path) }], m.emit_set(), &mut Laps::default());
    (delta, incr.table(), sites(specs, &m.files(), m, 1))
}
