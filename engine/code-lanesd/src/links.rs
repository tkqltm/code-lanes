//! 코드 선(calls · imports) 밖의 연결. 근거(파일:줄)가 있는 것만.
//! HTTP 주소 → 받는 곳(api-model 서비스 나무 · web.xml · BFF 길), 규칙(grep) 선, 실행 흐름(flow) · 실행 자리(places) · 강물 그림(river).
//! 차례(사전 넣은 차례 · 안정 정렬)가 결과에 그대로 나오므로 IndexMap 과 파이썬과 같은 정렬 열쇠를 쓴다.

use crate::i18n::{kof, trf};
use crate::index::truthy;
use crate::rules::FLOW_ID;
use indexmap::{IndexMap, IndexSet};
use regex::{Captures, Regex};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

const FLOW_EVIDENCE: usize = 50;

macro_rules! re {
    ($name:ident, $pat:expr) => {
        fn $name() -> Option<&'static Regex> {
            static R: OnceLock<Option<Regex>> = OnceLock::new();
            R.get_or_init(|| Regex::new($pat).ok()).as_ref()
        }
    };
}
re!(sub_dollar, r"\$\{?\w+\}?");
re!(type_only, r"^\s*(?:import|export)\s+type\b");
re!(java_import, r"^\s*import\s+(static\s+)?([\w.]+)\s*;");

fn is(re: Option<&Regex>, text: &str) -> bool {
    re.is_some_and(|r| r.is_match(text))
}

fn caps<'t>(re: Option<&Regex>, text: &'t str) -> Option<Captures<'t>> {
    re.and_then(|r| r.captures(text))
}

pub fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

pub fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

pub fn strs(v: &Value) -> Vec<String> {
    arr(v).iter().filter_map(Value::as_str).map(String::from).collect()
}

/// 파이썬 str.isspace.
pub fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

pub fn strip(text: &str) -> &str {
    text.trim_matches(py_space)
}

/// 글자 n 개까지(파이썬 [:n]).
pub fn clip(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// 바이트 자리 pos 의 줄 번호.
pub fn line_of(text: &str, pos: usize) -> usize {
    text.as_bytes()[..pos.min(text.len())].iter().filter(|b| **b == b'\n').count() + 1
}

/// 파이썬 open(…, encoding="utf-8", errors="replace").read() — 줄 끝은 \n 으로(보편 줄바꿈).
pub fn read(root: &str, rel: &str) -> Option<String> {
    let raw = crate::gate::read_listed(&Path::new(root).join(rel))?;
    let text = String::from_utf8_lossy(&raw);
    Some(if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text.into_owned() })
}

/// 줄 글(text.split("\n")[no-1].strip()[:n]).
fn line_text(text: &str, no: usize, n: usize) -> String {
    text.split('\n').nth(no.saturating_sub(1)).map_or(String::new(), |l| clip(strip(l), n))
}

/// 파이썬 repr(str) — 이 지도 글에 나오는 꼴만(작은따옴표, 섞이면 큰따옴표).
fn repr(text: &str) -> String {
    let q = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(q);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

fn repr_list(items: &[String]) -> String {
    format!("[{}]", items.iter().map(|x| repr(x)).collect::<Vec<_>>().join(", "))
}

/// 파이썬 정규식(설정 글) — 앞머리 '^(?!…)(?=…)' 앞 보기는 regex 크레이트에 없어 찾은 자리에서 따로 본다.
pub struct PyRe {
    main: Regex,
    looks: Vec<(bool, Regex)>,
}

/// '(' 자리부터 짝 ')' 자리(\ 이스케이프 · [] 글자 묶음 안은 건너뜀).
fn group_end(p: &[char], open: usize) -> Option<usize> {
    let (mut depth, mut i, mut class) = (0, open, false);
    while i < p.len() {
        let c = p[i];
        if c == '\\' {
            i += 2;
            continue;
        }
        if class {
            if c == ']' {
                class = false;
            }
        } else if c == '[' {
            class = true;
        } else if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// 저장소에 든 규칙 파일의 정규식 — 풀린 크기의 윗선(남이 만든 저장소가 짓기를 멈춰 세우지 못하게)
const PROJECT_RE_SIZE: usize = 256 << 10;

impl PyRe {
    pub fn new(pattern: &str, multiline: bool) -> Option<PyRe> {
        PyRe::built(pattern, multiline, None)
    }

    fn built(pattern: &str, multiline: bool, limit: Option<usize>) -> Option<PyRe> {
        let make = |text: &str| match limit {
            Some(n) => regex::RegexBuilder::new(text).size_limit(n).dfa_size_limit(1 << 20).build(),
            None => Regex::new(text),
        };
        let flag = if multiline { "(?m)" } else { "" };
        let p: Vec<char> = pattern.chars().collect();
        let (mut looks, mut i) = (Vec::new(), 0);
        if p.first() == Some(&'^') {
            i = 1;
            while p.get(i) == Some(&'(') && p.get(i + 1) == Some(&'?') && matches!(p.get(i + 2), Some('!') | Some('=')) {
                let end = group_end(&p, i)?;
                let inner: String = p[i + 3..end].iter().collect();
                looks.push((p[i + 2] == '=', make(&format!(r"{flag}\A(?:{inner})")).ok()?));
                i = end + 1;
            }
        }
        let main = if looks.is_empty() { format!("{flag}{pattern}") } else { format!("{flag}^{}", p[i..].iter().collect::<String>()) };
        match make(&main) {
            Ok(main) => Some(PyRe { main, looks }),
            Err(e) => {
                eprintln!("{}", trf("code-lanesd: 정규식 {}: {}", &[&format!("{pattern:?}"), &e]));
                None
            }
        }
    }

    /// pos 부터 처음 맞는 것(앞 보기가 틀리면 한 글자 뒤에서 다시).
    pub fn captures_at<'t>(&self, text: &'t str, mut pos: usize) -> Option<Captures<'t>> {
        while pos <= text.len() {
            let m = self.main.captures_at(text, pos)?;
            let start = m.get(0)?.start();
            if self.looks.iter().all(|(want, r)| r.is_match(&text[start..]) == *want) {
                return Some(m);
            }
            pos = start + text[start..].chars().next().map_or(1, char::len_utf8);
        }
        None
    }

    pub fn search<'t>(&self, text: &'t str) -> Option<Captures<'t>> {
        self.captures_at(text, 0)
    }

}

/// items 마다 f 를 여러 스레드에서 돌리고 결과는 items 차례대로(한 줄로 돌린 것과 같다).
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16).min(items.len().max(1));
    let mut got: Vec<(usize, R)> = std::thread::scope(|sc| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                sc.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(item) = items.get(i) else { break };
                        mine.push((i, f(item)));
                    }
                    mine
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    got.sort_by_key(|(i, _)| *i);
    got.into_iter().map(|(_, r)| r).collect()
}

// ───────────────────────── 다시 만들 때 다시 쓰기 ─────────────────────────

/// 파일 도장 — (바뀐 시각 ns, 상태가 바뀐 시각 ns, 크기, inode). 넷이 같으면 글이 같다고 본다(watch 의 도장보다 둘을 더 본다).
pub type Stamp = (i64, i64, u64, u64);

pub fn stamp_of(path: &Path) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok()?;
    Some((m.mtime() * 1_000_000_000 + m.mtime_nsec(), m.ctime() * 1_000_000_000 + m.ctime_nsec(), m.size(), m.ino()))
}

/// 읽을 때 본 파일 상태.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Seen {
    /// 없는 파일(읽기 앞뒤 모두 도장이 없다)
    Missing,
    /// 읽기 앞뒤 도장이 같다 — 읽은 글은 이 도장의 글이다
    At(Stamp),
    /// 읽는 동안 바뀌었거나 있는데 못 읽었다 — 기억하지 않는다
    Shaky,
}

/// 막 고친 파일로 보는 나이 — 파일 시각은 커널 시계 눈금(수 ms)으로 찍혀서, 읽은 직후 같은 눈금 안에 같은 크기로 또 고치면 도장이 같다.
/// 그래서 고친 지 이만큼 안 된 파일은 기억하지 않는다(git 의 racy clean 과 같은 까닭). 시험은 기다림을 줄이려 짧게.
const FRESH_NS: i64 = if cfg!(test) { 30_000_000 } else { 1_000_000_000 };

/// read 에 그때 본 상태를 붙인다.
fn read_seen(root: &str, rel: &str) -> (Option<String>, Seen) {
    let path = Path::new(root).join(rel);
    let before = stamp_of(&path);
    let text = read(root, rel);
    let after = stamp_of(&path);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64);
    let seen = match (&text, before, after) {
        (None, None, None) => Seen::Missing,
        (Some(_), Some(b), Some(a)) if a == b && now - b.0.max(b.1) >= FRESH_NS => Seen::At(b),
        _ => Seen::Shaky,
    };
    (text, seen)
}

/// 지도를 다시 만들 때 다시 쓰는 것 — 지도 서버가 저장소마다 들고 있다. 파일 글에서 얻은 것만, 그 파일 도장이 그대로일 때만 다시 쓴다.
/// 비어 있는 Memo 로 만든 지도와 들고 있던 Memo 로 만든 지도는 같다(시험 memo_build_matches_fresh_build).
#[derive(Default)]
pub struct Memo {
    /// 흐름 끌어내기: 파일 → (도장, 가져오기 · 내보내기 줄)
    heads: HashMap<String, (Stamp, Arc<Heads>)>,
    /// 초안이 미리 읽어 둔 HTTP 잇기 — 있으면 다시 읽지 않는다. 지도 서버는 채우지 않는다(파일이 바뀌면 낡는다).
    pub(crate) wired: Option<Vec<crate::routes::Wire>>,
    /// 지난번에 HTTP 잇기에 넣은 것 — 다음 만들기가 그래프를 푸는 동안 먼저 돌리는 데 쓴다. 결과는 들고 있지 않는다.
    pub(crate) asked: Option<Arc<Asked>>,
}

/// HTTP 잇기에 넣는 것: (저장소 뿌리, 읽는 파일, 전체 파일)
pub(crate) type Asked = (String, Vec<String>, Vec<String>);

impl Memo {
    /// 미리 읽은 HTTP 잇기를 든 Memo — 초안이 지도를 두 번 만들 때 같은 글을 두 번 읽지 않는다
    pub(crate) fn with_wired(wired: Vec<crate::routes::Wire>) -> Self {
        Self { wired: Some(wired), ..Self::default() }
    }

}

/// 가져오기 줄인가 — 부름이 아니라 "이 파일이 저 파일을 안다" 뿐이다
pub(crate) fn is_import(line: &str) -> bool {
    let line = line.trim_start();
    ["import ", "import(", "from ", "require", "use ", "pub use ", "using ", "#include", "@import", "include ", "load "].iter().any(|w| line.starts_with(w)) || (line.starts_with("export ") && line.contains(" from "))
}

/// 줄 차례(0부터) → 줄 글 — import · export 로 시작하는 줄(passes_data 가 보는 줄)과 다른 언어의 가져오기 줄만.
type Heads = HashMap<usize, String>;

fn heads_of(text: &str) -> Heads {
    text.split('\n')
        .enumerate()
        .filter(|(_, l)| {
            let head = l.trim_start();
            head.starts_with("import") || head.starts_with("export") || is_import(head)
        })
        .map(|(k, l)| (k, l.to_string()))
        .collect()
}

/// rels 마다 Heads(못 읽으면 None) — 도장이 그대로인 파일은 기억한 것, 바뀐 파일만 다시 읽는다. 이번에 안 쓴 파일은 기억에서 뺀다.
fn file_heads(root: &str, rels: &[&str], memo: &mut HashMap<String, (Stamp, Arc<Heads>)>) -> Vec<Option<Arc<Heads>>> {
    let stamps = par_map(rels, |rel| stamp_of(&Path::new(root).join(rel)));
    let mut out: Vec<Option<Arc<Heads>>> = vec![None; rels.len()];
    let mut todo = Vec::new();
    for (i, (rel, st)) in rels.iter().zip(&stamps).enumerate() {
        match (st, memo.get(*rel)) {
            (Some(st), Some((was, heads))) if st == was => out[i] = Some(heads.clone()),
            _ => todo.push(i),
        }
    }
    let got = par_map(&todo, |i| {
        let (text, seen) = read_seen(root, rels[*i]);
        (text.map(|t| Arc::new(heads_of(&t))), seen)
    });
    for (i, (heads, seen)) in todo.iter().zip(got) {
        match (&heads, seen) {
            (Some(h), Seen::At(st)) => memo.insert(rels[*i].to_string(), (st, h.clone())),
            _ => memo.remove(rels[*i]),
        };
        out[*i] = heads;
    }
    let keep: HashSet<&str> = rels.iter().copied().collect();
    memo.retain(|k, _| keep.contains(k.as_str()));
    out
}

/// (주소 줄 파일, 줄, 표시 글, 받는 파일, 받는 줄)
pub type Site = (String, usize, String, String, usize);

// ───────────────────────── 규칙(grep) 선 ─────────────────────────

/// 호출 쪽 길 글 → 조각({} = 값을 모르는 조각).
pub(crate) fn sub_path(raw: &str) -> Vec<String> {
    let mut text = strip(raw).to_string();
    if text.starts_with('(') && text.ends_with(')') && !text.is_empty() {
        text = text[1..text.len() - 1].to_string();
    }
    if text.contains('\'') || text.contains('"') {
        text = text
            .split('+')
            .map(|p| {
                let p = strip(p);
                if p.is_empty() || p.starts_with('\'') || p.starts_with('"') { p.trim_matches(|c| c == '\'' || c == '"').to_string() } else { "{}".to_string() }
            })
            .collect();
    }
    let text = match sub_dollar() {
        Some(r) => r.replace_all(&text, "{}").into_owned(),
        None => text,
    };
    text.split('/').filter(|x| !x.is_empty()).map(String::from).collect()
}

// ───────────────────────── 실행 흐름(flow) ─────────────────────────

/// 근거 찾기: {file, re, after?} → {file, line, text}. 같은 파일은 한 번만 읽는다.
pub struct Anchors {
    root: String,
    texts: HashMap<String, Option<Rc<String>>>,
    pub missing: Vec<String>,
    /// 저장소 안의 규칙 파일(.code-lanes/flow.json)이 적은 근거인가 — 그 파일은 남이 썼을 수 있다
    project: Option<Project>,
}

/// 남이 쓴 규칙이 근거를 찾는 데 쓸 수 있는 것
struct Project {
    /// 지도가 아는 파일만(읽을 때마다 본다 — 규칙을 올린 뒤에 링크로 바뀔 수 있다)
    files: HashSet<String>,
    spent: std::time::Duration,
    kept: u64,
}

const ANCHOR_FILE: u64 = 2 << 20;
const ANCHOR_KEPT: u64 = 64 << 20;
/// 제대로 쓴 규칙은 근거 수천 개도 1초 안이다 — 바쁜 컴퓨터에서 멀쩡한 선이 사라지지 않게 넉넉히 둔다
const ANCHOR_TIME: std::time::Duration = std::time::Duration::from_secs(10);
/// 한 줄에서 보는 글자 수 — 줄여 적은 자바스크립트의 수 MB 짜리 줄
const ANCHOR_LINE: usize = 10_000;

impl Project {
    /// 뿌리 밖으로 나가는 링크 · .git 안 · 지도에 없는 파일(무시된 비밀 파일) · 너무 큰 것은 읽지 않는다
    fn read(&mut self, root: &str, rel: &str) -> Option<String> {
        if !self.files.contains(rel) || self.kept > ANCHOR_KEPT {
            return None;
        }
        let base = std::fs::canonicalize(root).ok()?;
        let at = crate::gate::real_missing(&base, Path::new(rel))?;
        if !at.starts_with(&base) || at.starts_with(base.join(".git")) || std::fs::metadata(&at).ok()?.len() > ANCHOR_FILE {
            return None;
        }
        let text = read(base.to_str()?, at.strip_prefix(&base).ok()?.to_str()?)?;
        self.kept += text.len() as u64;
        Some(text)
    }

    /// 한 줄씩 본다(근거는 한 줄이다) — 앞 보기가 파일 끝까지 되풀이 훑는 일이 없고, 줄마다 시간을 잰다. → 맞은 자리(처음, 끝)
    fn find(&mut self, text: &str, pattern: &str, from: usize) -> Option<(usize, usize)> {
        let begun = std::time::Instant::now();
        let left = ANCHOR_TIME.checked_sub(self.spent).filter(|d| !d.is_zero())?;
        let found = (|| {
            let re = PyRe::built(pattern, false, Some(PROJECT_RE_SIZE))?;
            let mut at = from;
            for line in text.get(from..)?.split_inclusive('\n') {
                let body = line.trim_end_matches(['\n', '\r']);
                let seen = &body[..body.char_indices().nth(ANCHOR_LINE).map_or(body.len(), |x| x.0)];
                if let Some(m) = re.search(seen).and_then(|c| c.get(0).map(|m| (at + m.start(), at + m.end()))) {
                    return Some(m);
                }
                if begun.elapsed() > left {
                    return None;
                }
                at += line.len();
            }
            None
        })();
        self.spent += begun.elapsed();
        found
    }
}

impl Anchors {
    pub fn new(root: &str) -> Anchors {
        Anchors { root: root.to_string(), texts: HashMap::new(), missing: Vec::new(), project: None }
    }

    /// 저장소 안의 규칙 파일이 적은 근거 — files(지도가 아는 파일) 안에서, 정한 시간 · 크기만
    fn of_project(root: &str, files: &[String]) -> Anchors {
        let project = Project { files: files.iter().cloned().collect(), spent: std::time::Duration::ZERO, kept: 0 };
        Anchors { project: Some(project), ..Anchors::new(root) }
    }

    fn text(&mut self, rel: &str) -> Option<Rc<String>> {
        let root = &self.root;
        if let Some(p) = &mut self.project {
            if !self.texts.contains_key(rel) {
                let text = p.read(root, rel).map(Rc::new);
                self.texts.insert(rel.to_string(), text);
            }
            return self.texts[rel].clone();
        }
        self.texts.entry(rel.to_string()).or_insert_with(|| read(root, rel).map(Rc::new)).clone()
    }

    pub fn find(&mut self, spec: &Value, why: &str) -> Option<Value> {
        let file = s(&spec["file"]);
        let text = self.text(file);
        if let Some(p) = &mut self.project {
            let at = text.as_ref().and_then(|t| {
                let from = match spec.get("after").filter(|a| truthy(a)) {
                    Some(after) => p.find(t, s(after), 0)?.1,
                    None => 0,
                };
                p.find(t, s(&spec["re"]), from).map(|m| line_of(t, m.0))
            });
            let Some((t, no)) = text.zip(at) else {
                self.missing.push(kof("{} {} /{}/", &[&why, &file, &clip(s(&spec["re"]), 200)]));
                return None;
            };
            return Some(json!({"file": file, "line": no, "text": line_text(&t, no, 160)}));
        }
        let mut start = Some(0);
        if let (Some(t), Some(after)) = (&text, spec.get("after").filter(|a| truthy(a))) {
            start = PyRe::new(s(after), true).and_then(|r| r.search(t).and_then(|m| m.get(0).map(|x| x.end())));
        }
        let m = match (&text, start) {
            (Some(t), Some(at)) => PyRe::new(s(&spec["re"]), true).and_then(|r| r.captures_at(t, at).and_then(|m| m.get(0).map(|x| x.start()))),
            _ => None,
        };
        let (Some(t), Some(at)) = (text, m) else {
            self.missing.push(kof("{} {} /{}/", &[&why, &file, &s(&spec["re"])]));
            return None;
        };
        let no = line_of(&t, at);
        Some(json!({"file": file, "line": no, "text": line_text(&t, no, 160)}))
    }

    fn find_all(&mut self, specs: &Value, why: &str) -> Vec<Value> {
        arr(specs).iter().filter_map(|x| self.find(x, why)).collect()
    }
}

#[cfg(test)]
pub(crate) fn project_anchors(root: &str, files: &[String], specs: &[Value]) -> Vec<bool> {
    let mut anchors = Anchors::of_project(root, files);
    specs.iter().map(|at| anchors.find(at, "t").is_some()).collect()
}

type EvKey = (String, i64);

fn ev_key(ev: &Value) -> EvKey {
    (s(&ev["file"]).to_string(), ev["line"].as_i64().unwrap_or(-1))
}

struct FNode {
    stage: String,
    label: String,
    prefixes: BTreeSet<String>,
    files: Vec<String>,
}

#[derive(Default)]
struct FEdge {
    lanes: Vec<String>,
    label: String,
    said: Said,
    pass: Vec<Value>,
    evidence: Vec<Value>,
    weight: i64,
    given: Map<String, Value>,
    seen: HashSet<EvKey>,
    lane_ev: HashMap<String, Vec<Value>>,
    lane_seen: HashMap<String, HashSet<EvKey>>,
    lane_w: HashMap<String, i64>,
}

/// 같은 단계의 두 원을 잇는 선 — 그 단계 안에서 앞 원 다음에 뒤 원이 돈다. 끌어낸 것은 앞 원의 코드가 뒤 원을 부른다는 뜻이다.
#[derive(Default)]
struct Inner {
    /// 손으로 적은 갈래. 끌어낸 선의 갈래는 두 원이 함께 있는 갈래에서 정한다
    hand: Vec<String>,
    derived: bool,
    label: String,
    said: Said,
    evidence: Vec<Value>,
    weight: i64,
}

/// 손으로 적은 선의 글 — 갈래('*' = 물려받는 갈래 모두) → 글. 같은 선이 코드에서 다른 갈래에도 나오면 거기서는 이 글이 틀린 말이 된다
type Said = HashMap<String, String>;

/// 선의 글이 그려지는 갈래마다 다르면(적지 않은 갈래가 있어도) `labels` 로 갈래별 글을 단다. 어디서나 같으면 달지 않는다
fn label_by_lane(row: &mut Value, said: &Said) {
    let lanes = strs(&row["lanes"]);
    let own: Map<String, Value> = lanes.iter().filter_map(|l| Some((l.clone(), json!(said.get(l).or_else(|| said.get("*"))?)))).collect();
    if !said.is_empty() && (own.len() < lanes.len() || own.values().any(|x| *x != row["label"])) {
        row["labels"] = Value::Object(own);
    }
}

/// 선 (보내는 원, 받는 원) → 갈래 → (근거, 무게) — 강물 그림이 갈래마다 근거를 나눈다.
pub type LaneMeta = HashMap<(String, String), HashMap<String, (Vec<Value>, i64)>>;
type Hitter<'a> = &'a dyn Fn(&str) -> Option<(String, String, String)>;
type Also<'a> = &'a dyn Fn(&str) -> Vec<(String, String)>;

/// 읽지 않는 파일만 든 원에 다는 까닭(화면에 그대로 나간다).
const QUIET_ALONE: &str = "읽개가 읽지 않는 파일만 있어 부름을 모른다"; // i18n:data — 지도 자료(화면이 옮김)

/// 끌어낸 선이 갈래에 들어가지 않는 곳인가(갈래, 보내는 원, 받는 원) — 뺀 곳(without)이거나, 지나는 원을 적은 갈래(only)의 적지 않은 원.
/// without 은 단계 id · "단계:원" · 선("A -> B" — 두 끝은 저마다 단계이거나 "단계:원"), only 는 단계 id · "단계:원".
/// 시작 원과 그 갈래를 적은 손 선의 두 끝은 only 에 안 적어도 든다 — 이미 그 갈래의 원이라고 말한 것이다
pub(crate) fn barred(fconf: &Value) -> impl Fn(&str, &str, &str) -> bool {
    let of = |key: &str| arr(&fconf["lanes"]).iter().filter(|l| l[key].is_array()).map(|l| (s(&l["id"]).to_string(), strs(&l[key]).into_iter().collect())).collect::<HashMap<String, HashSet<String>>>();
    let (without, mut only) = (of("without"), of("only"));
    for lane in arr(&fconf["lanes"]) {
        let Some(own) = only.get_mut(s(&lane["id"])) else { continue };
        own.extend(strs(&lane["start"]));
        let named = |e: &&Value| if e["lanes"].is_array() { arr(&e["lanes"]).contains(&lane["id"]) } else { e["lane"] == lane["id"] };
        own.extend(arr(&fconf["edges"]).iter().filter(named).flat_map(|e| [s(&e["from"]).to_string(), s(&e["to"]).to_string()]));
    }
    move |lane: &str, from: &str, to: &str| {
        let (a, b) = (&from[FLOW_ID.len()..], &to[FLOW_ID.len()..]);
        let either = |x: &str| [x.to_string(), x.split(':').next().unwrap_or("").to_string()];
        if only.get(lane).is_some_and(|own| [a, b].iter().any(|end| !either(end).iter().any(|x| own.contains(x)))) {
            return true;
        }
        let Some(w) = without.get(lane).filter(|w| !w.is_empty()) else { return false };
        let ends = |x: &str| [either(x).to_vec(), vec!["*".to_string()]].concat();
        either(b).iter().any(|b| w.contains(b)) || ends(a).iter().any(|a| ends(b).iter().any(|b| w.contains(&format!("{a} -> {b}"))))
    }
}

struct Flow<'a> {
    conf: &'a Value,
    stages: Vec<String>,
    nodes: IndexMap<String, FNode>,
    edges: IndexMap<(String, String), FEdge>,
    inner: IndexMap<(String, String), Inner>,
    errors: Vec<String>,
    classify: Hitter<'a>,
    also: Also<'a>,
    lane_order: Vec<String>,
    starts: IndexMap<String, Vec<String>>,
    anchors: Anchors,
    primary: HashMap<String, Option<String>>,
    /// 읽지 않는 파일로만 이어진 원 사이 선 — 부름이 아니라 갈래 · 통과 까닭이 없어도 되고, 갈래를 물려주지 않는다
    quiet_lines: HashSet<(String, String)>,
    /// 갈래마다 뺀 곳(lanes[].without · only)이라 어느 갈래에도 안 실린 선. 저장소의 규칙 파일에서는 어느 갈래도 안 닿은 원에서 나가는 선도 —
    /// 갈래를 두지 않기로 한 일의 원은 선 없이 흐름 밖에 앉는다
    left_out: HashSet<(String, String)>,
    /// 흐름에서 뺀 파일이 앉은 원(flow.aside) → 흐름 밖에 두는 까닭
    aside_why: HashMap<String, String>,
}

impl<'a> Flow<'a> {
    fn add_file(&mut self, rel: &str) -> Vec<String> {
        let hit = (self.classify)(rel);
        self.place(rel, hit)
    }

    /// 파일을 그 원(classify 의 답)과 also 규칙의 원들에 앉힌다.
    fn place(&mut self, rel: &str, hit: Option<(String, String, String)>) -> Vec<String> {
        let mut out = Vec::new();
        let stage_of = |nid: &str| nid[FLOW_ID.len()..].split(':').next().unwrap_or("").to_string();
        if let Some((nid, label, prefix)) = hit {
            let node = self.nodes.entry(nid.clone()).or_insert_with(|| FNode { stage: stage_of(&nid), label, prefixes: BTreeSet::new(), files: Vec::new() });
            if !prefix.is_empty() {
                node.prefixes.insert(prefix);
            }
            node.files.push(rel.to_string());
            out.push(nid);
        }
        for (nid, label) in (self.also)(rel) {
            if out.contains(&nid) {
                continue;
            }
            let node = self.nodes.entry(nid.clone()).or_insert_with(|| FNode { stage: stage_of(&nid), label, prefixes: BTreeSet::new(), files: Vec::new() });
            node.files.push(rel.to_string());
            out.push(nid);
        }
        out
    }

    /// 읽지 않는 파일을 원에 앉힌다. split 규칙의 하위 원을 그런 파일만으로 새로 만들지 않고 규칙의 윗원에 앉힌다
    /// — 설정 · 그림만 든 폴더마다 원이 생기면 코드 지도가 묻힌다(Dreamweaver 의 _notes 폴더로 PHP 사이트 하나의 원이 20 → 29).
    /// read = 읽는 파일로 선 원. 그 원의 자리(prefixes)는 읽는 파일만 정한다 — 읽지 않는 폴더가 더해지면 그 이름으로 찾을 때 원이 걸려 함수 답이 사라진다.
    fn add_quiet(&mut self, rel: &str, read: &HashSet<String>) -> Vec<String> {
        let mut hit = (self.classify)(rel);
        if let Some((nid, label, prefix)) = hit.as_mut() {
            let rules = arr(&self.conf["rules"]);
            // 규칙이 이름을 적은 원 — classify 가 읽는 것과 같은 칸(layer · module 이 있으면 그것)
            let id = |r: &Value| format!("{FLOW_ID}{}:{}", s(r.get("layer").unwrap_or(&r["stage"])), s(r.get("module").unwrap_or(&r["node"])));
            let named = |nid: &str| rules.iter().find(|r| id(r) == nid);
            if !self.nodes.contains_key(nid.as_str()) && named(nid).is_none() {
                if let Some((up, rule)) = nid.rsplit_once('/').and_then(|(up, _)| Some((up.to_string(), named(up)?))) {
                    *label = s(&rule["label"]).to_string();
                    *nid = up;
                }
            }
            if read.contains(nid.as_str()) {
                prefix.clear();
            }
        }
        self.place(rel, hit)
    }

    fn stage_of(&self, nid: &str) -> usize {
        let stage = self.nodes.get(nid).map_or("", |n| n.stage.as_str());
        self.stages.iter().position(|s| s == stage).unwrap_or(usize::MAX)
    }

    fn primary_of(&mut self, rel: &str) -> Option<String> {
        if !self.primary.contains_key(rel) {
            let hit = (self.classify)(rel).map(|h| h.0).filter(|n| self.nodes.contains_key(n));
            self.primary.insert(rel.to_string(), hit);
        }
        self.primary[rel].clone()
    }

    /// '<단계>:<원>' → 흐름 원 id. 없는 원이면 오류로 적고 None.
    fn known(&mut self, nid: &str) -> Option<String> {
        let full = format!("{FLOW_ID}{nid}");
        if !self.nodes.contains_key(&full) {
            self.errors.push(kof("없는 흐름 원: {}", &[&nid]));
            return None;
        }
        Some(full)
    }

    fn pass_why(&self, lanes: &[String], stage: &str, given: &Map<String, Value>) -> String {
        let table = &self.conf["pass"];
        for lane in lanes.iter().map(String::as_str).chain(std::iter::once("*")) {
            let why = given.get(stage).filter(|w| truthy(w)).or(table[lane].get(stage).filter(|w| truthy(w)));
            if let Some(w) = why {
                return s(w).to_string();
            }
        }
        String::new()
    }

    #[allow(clippy::too_many_arguments)]
    fn add_edge(&mut self, s_: &str, t: &str, lanes: &[String], label: &str, evidence: &[Value], given: Option<&Value>, derived: bool, weight: Option<i64>) {
        if s_ == t || !self.nodes.contains_key(s_) || !self.nodes.contains_key(t) {
            return;
        }
        if self.stage_of(t) == usize::MAX {
            return; // 없는 단계의 원 — 그을 칸이 없다
        }
        if self.stage_of(t) <= self.stage_of(s_) {
            if !derived && self.stage_of(t) == self.stage_of(s_) {
                let line = self.inner.entry((s_.to_string(), t.to_string())).or_insert_with(|| Inner { label: label.to_string(), ..Inner::default() });
                line.derived |= lanes.iter().any(|l| l == "*"); // 갈래를 물려받는 선 — 두 원이 함께 지나는 갈래에 그린다
                for lane in lanes {
                    line.said.entry(lane.clone()).or_insert_with(|| label.to_string());
                }
                for lane in lanes.iter().filter(|l| *l != "*" && !line.hand.contains(l)).cloned().collect::<Vec<_>>() {
                    line.hand.push(lane);
                }
                line.evidence.extend(evidence.iter().filter(|e| truthy(e) && !line.evidence.contains(e)).cloned().collect::<Vec<_>>());
                line.evidence.truncate(FLOW_EVIDENCE);
                line.weight = line.weight.max(line.evidence.len() as i64);
            } else if !derived {
                self.errors.push(kof("앞 단계로 가는 손 선: {} → {}", &[&s_, &t]));
            }
            return;
        }
        let edge = self.edges.entry((s_.to_string(), t.to_string())).or_insert_with(|| FEdge {
            label: label.to_string(),
            given: given.and_then(Value::as_object).cloned().unwrap_or_default(),
            ..FEdge::default()
        });
        let w = weight.unwrap_or(evidence.len() as i64);
        for lane in lanes {
            if !derived {
                edge.said.entry(lane.clone()).or_insert_with(|| label.to_string());
            }
            if !edge.lanes.contains(lane) {
                edge.lanes.push(lane.clone());
            }
            *edge.lane_w.entry(lane.clone()).or_default() += w;
            let lseen = edge.lane_seen.entry(lane.clone()).or_default();
            let lev = edge.lane_ev.entry(lane.clone()).or_default();
            for ev in evidence.iter().filter(|e| truthy(e)) {
                if lseen.insert(ev_key(ev)) && lev.len() < FLOW_EVIDENCE {
                    lev.push(ev.clone());
                }
            }
        }
        for ev in evidence.iter().filter(|e| truthy(e)) {
            if edge.seen.insert(ev_key(ev)) && edge.evidence.len() < FLOW_EVIDENCE {
                edge.evidence.push(ev.clone());
            }
        }
        edge.weight += w;
        if let Some(g) = given.and_then(Value::as_object) {
            edge.given.extend(g.clone());
        }
    }

    fn rank(&self) -> HashMap<String, usize> {
        self.lane_order.iter().enumerate().map(|(i, l)| (l.clone(), i)).collect()
    }

    fn sort_lanes(rank: &HashMap<String, usize>, lanes: impl IntoIterator<Item = String>) -> Vec<String> {
        let mut v: Vec<String> = lanes.into_iter().collect::<IndexSet<_>>().into_iter().collect();
        v.sort_by(|a, b| (rank.get(a).copied().unwrap_or(99), a).cmp(&(rank.get(b).copied().unwrap_or(99), b)));
        v
    }

    /// 선 차례 — 보내는 원의 단계, 그다음 (보내는 원, 받는 원).
    fn edge_order(&self) -> Vec<(String, String)> {
        let mut keys: Vec<(String, String)> = self.edges.keys().cloned().collect();
        keys.sort_by(|a, b| (self.stage_of(&a.0), a).cmp(&(self.stage_of(&b.0), b)));
        keys
    }

    /// 단계 안의 차례 — 그린 갈래 안에서만, 어느 쪽이 먼저인지 분명한 것만. 서로 부르거나 돌아서 제자리로 오는 부름은 차례를 말해 주지 않아 뺀다.
    /// 손으로 적은 것은 적은 대로 둔다. touched = 원 → 그 원이 그려지는 갈래(손으로 적은 선의 두 끝을 보탠다)
    fn in_stage(&self, touched: &mut IndexMap<String, Vec<String>>) -> Vec<Value> {
        for ((a, b), line) in &self.inner {
            for (end, lane) in [a, b].into_iter().flat_map(|end| line.hand.iter().map(move |l| (end, l))) {
                let got = touched.entry(end.clone()).or_default();
                if !got.contains(lane) {
                    got.push(lane.clone());
                }
            }
        }
        let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
        for (a, b) in self.inner.keys() {
            next.entry(a).or_default().push(b);
        }
        let leads_back = |a: &str, b: &str| {
            let (mut seen, mut todo) = (HashSet::from([b]), vec![b]);
            while let Some(at) = todo.pop() {
                if at == a {
                    return true;
                }
                todo.extend(next.get(at).into_iter().flatten().filter(|n| seen.insert(**n)));
            }
            false
        };
        let (rank, barred) = (self.rank(), barred(self.conf));
        let none = Vec::new();
        let mut keys: Vec<&(String, String)> = self.inner.keys().collect();
        keys.sort_by(|a, b| (self.stage_of(&a.0), *a).cmp(&(self.stage_of(&b.0), *b)));
        let mut out = Vec::new();
        for key in keys {
            let ((a, b), line) = (key, &self.inner[key]);
            let mut lanes = line.hand.clone();
            if line.derived && !leads_back(a, b) {
                let to = touched.get(b).unwrap_or(&none);
                lanes.extend(touched.get(a).unwrap_or(&none).iter().filter(|l| to.contains(l) && !barred(l, a, b)).cloned());
            }
            if !lanes.is_empty() {
                let mut row = json!({"source": a, "target": b, "lanes": Self::sort_lanes(&rank, lanes), "label": line.label, "kind": "inner", "evidence": line.evidence, "weight": line.weight});
                label_by_lane(&mut row, &line.said);
                out.push(row);
            }
        }
        out
    }

    /// 갈래 '*' = 들어오는 선들의 갈래(+ 그 원에서 시작하는 갈래)를 물려받는다.
    fn inherit(&mut self) {
        let mut lanes_in: HashMap<String, BTreeSet<String>> = HashMap::new();
        for (lane, nodes) in &self.starts {
            for nid in nodes {
                if !self.nodes.contains_key(nid) {
                    self.errors.push(kof("없는 갈래 시작 원: {} {}", &[&lane, &nid]));
                }
                lanes_in.entry(nid.clone()).or_default().insert(lane.clone());
            }
        }
        // 단계 안에서 손으로 이은 다음 원도 그 갈래가 닿은 원이다
        for ((_, b), line) in &self.inner {
            lanes_in.entry(b.clone()).or_default().extend(line.hand.iter().cloned());
        }
        let rank = self.rank();
        let barred = barred(self.conf);
        let mut cut: HashSet<String> = HashSet::new();
        for key in self.edge_order() {
            let edge = &mut self.edges[&key];
            if edge.lanes.iter().any(|l| l == "*") {
                // 손 선이 이름을 댄 갈래는 그대로 두고, 물려받는 갈래만 뺀 곳을 거른다
                let mut got: BTreeSet<String> = edge.lanes.iter().filter(|l| *l != "*").cloned().collect();
                let coming = lanes_in.get(&key.0).cloned().unwrap_or_default();
                let reached = got.len() + coming.len();
                got.extend(coming.into_iter().filter(|l| !barred(l, &key.0, &key.1)));
                // 갈래가 뺀 원에서 나가는 선도 함께 빠진다(그 원에는 다른 갈래가 닿지 않는다)
                if got.is_empty() && (reached > 0 || cut.contains(&key.0)) {
                    self.left_out.insert(key.clone());
                    cut.insert(key.1.clone());
                }
                edge.lanes = Self::sort_lanes(&rank, got.iter().cloned());
                if got.is_empty() && !self.quiet_lines.contains(&key) && !self.left_out.contains(&key) {
                    self.errors.push(kof("갈래 없는 선: {} → {}", &[&key.0, &key.1]));
                    if self.conf["from_project"] == true {
                        self.left_out.insert(key.clone());
                    }
                }
            }
            if !self.quiet_lines.contains(&key) {
                let lanes = self.edges[&key].lanes.clone();
                lanes_in.entry(key.1.clone()).or_default().extend(lanes);
            }
        }
    }

    /// 갈래를 물려받고, 통과 단계 · 까닭을 달고, 선 없는 원에 까닭을 단다. → (원 목록, 선 목록, 단계 안 차례, 갈래 근거).
    /// unread = 읽개가 읽지 않는 파일 — 그런 파일만 든 원은 선이 없는 것이 당연해 오류가 아니다.
    fn finish(&mut self, alone: &Value, unread: &HashSet<&str>) -> (Vec<Value>, Vec<Value>, Vec<Value>, LaneMeta) {
        self.inherit();
        let rank = self.rank();
        let mut edges = Vec::new();
        let mut meta = LaneMeta::new();
        for key in self.edge_order() {
            let (si, ti) = (self.stage_of(&key.0), self.stage_of(&key.1));
            let mut edge = std::mem::take(&mut self.edges[&key]);
            edge.lanes = Self::sort_lanes(&rank, edge.lanes.clone());
            // 읽지 않는 파일로만 이어졌는데 실을 갈래가 없으면 화면에 그릴 자리가 없다. 실으면 두 끝이 '선 있는 원'이 되어
            // 갈래 줄에도 흐름 밖에도 놓이지 않는다. 그 연결은 코드 의존(_flow_code)에 남는다
            if edge.lanes.is_empty() && (self.quiet_lines.contains(&key) || self.left_out.contains(&key)) {
                continue;
            }
            let lm: HashMap<String, (Vec<Value>, i64)> =
                edge.lanes.iter().filter(|l| edge.lane_w.contains_key(*l)).map(|l| (l.clone(), (edge.lane_ev.get(l).cloned().unwrap_or_default(), edge.lane_w[l]))).collect();
            meta.insert(key.clone(), lm);
            for i in si + 1..ti {
                let stage = self.stages[i].clone();
                let why = self.pass_why(&edge.lanes, &stage, &edge.given);
                if why.is_empty() && !self.quiet_lines.contains(&key) {
                    self.errors.push(kof("통과 까닭 없음: {} → {} ({})", &[&key.0, &key.1, &stage]));
                }
                edge.pass.push(json!({"stage": stage, "why": why}));
            }
            edge.evidence.truncate(FLOW_EVIDENCE);
            let mut row = json!({"source": key.0, "target": key.1, "lanes": edge.lanes, "label": edge.label, "kind": "flow",
                "pass": edge.pass, "evidence": edge.evidence, "weight": edge.weight});
            label_by_lane(&mut row, &edge.said);
            edges.push(row);
        }
        let mut touched: IndexMap<String, Vec<String>> = IndexMap::new();
        for e in &edges {
            for end in [s(&e["source"]), s(&e["target"])] {
                let got = touched.entry(end.to_string()).or_default();
                for lane in strs(&e["lanes"]) {
                    if !got.contains(&lane) {
                        got.push(lane);
                    }
                }
            }
        }
        let inner = self.in_stage(&mut touched);
        let mut order: HashMap<String, usize> = HashMap::new();
        for (i, rule) in arr(&self.conf["rules"]).iter().enumerate() {
            if truthy(&rule["stage"]) {
                order.entry(format!("{FLOW_ID}{}:{}", s(&rule["stage"]), s(&rule["node"]))).or_insert(i);
            }
        }
        for (i, part) in arr(&self.conf["parts"]).iter().enumerate() {
            order.entry(format!("{FLOW_ID}{}:{}", s(&part["stage"]), s(&part["node"]))).or_insert(arr(&self.conf["rules"]).len() + i);
        }
        let mut ids: Vec<&String> = self.nodes.keys().collect();
        let key = |nid: &str| (self.stage_of(nid), order.get(nid.split('/').next().unwrap_or("")).or(order.get(nid)).copied().unwrap_or(999));
        ids.sort_by(|a, b| (key(a), *a).cmp(&(key(b), *b)));
        let mut nodes = Vec::new();
        let mut errors = Vec::new();
        for nid in ids {
            let node = &self.nodes[nid];
            let mut view = json!({"id": nid, "stage": node.stage, "label": node.label,
                "lanes": Self::sort_lanes(&rank, touched.get(nid).cloned().unwrap_or_default()),
                "prefixes": node.prefixes, "files": node.files.len(), "alone": null});
            if !touched.contains_key(nid) {
                let tail = &nid[FLOW_ID.len()..];
                let why = alone.get(tail).filter(|w| truthy(w)).or(alone.get(tail.split('/').next().unwrap_or(""))).filter(|w| truthy(w));
                let why = why.map(s).or_else(|| self.aside_why.get(nid.as_str()).map(String::as_str));
                let only_quiet = why.is_none() && node.files.iter().all(|f| unread.contains(f.as_str()));
                if why.is_none() && !only_quiet {
                    errors.push(kof("외딴 원(까닭 없음): {}", &[&nid]));
                }
                view["alone"] = json!(why.unwrap_or(if only_quiet { QUIET_ALONE } else { "" }));
                // 바탕 = 여러 단계가 쓰는 코드라 부름을 흐름에서 뺀 원(derive.skip) — 따로 도는 원과 갈라 보인다
                if strs(&self.conf["derive"]["skip"]).iter().any(|n| n == tail) {
                    view["base"] = json!(true);
                }
            }
            nodes.push(view);
        }
        self.errors.extend(errors);
        (nodes, edges, inner, meta)
    }
}

/// 끌어낸 부름의 근거 줄이 다음 단계로 데이터를 넘기는 줄인가.
fn passes_data(text: Option<&str>, target: &str) -> bool {
    let Some(text) = text else { return true };
    // 두 정규식 모두 글 머리의 import · export 에 묶여 있다 — 아니면 볼 것 없이 통과
    let head = text.trim_start();
    if !head.starts_with("import") && !head.starts_with("export") {
        return true;
    }
    if is(type_only(), text) {
        return false;
    }
    let Some(m) = caps(java_import(), text) else { return true };
    let mut parts: Vec<&str> = m.get(2).map_or("", |g| g.as_str()).split('.').collect();
    if m.get(1).is_some() {
        parts.pop(); // import static a.b.C.member — 마지막은 멤버
    }
    let stem = target.strip_suffix(".java").unwrap_or(target);
    (2..=parts.len()).rev().any(|k| {
        let p = parts[..k].join("/");
        stem == p || stem.ends_with(&format!("/{p}"))
    })
}

/// (보내는 파일, 받는 파일, 줄) — 그래프에서 확인된 부름 · 가져오기.
pub type CodePair = (String, String, Option<i64>);

/// (무게, 근거, 갈래)
type Derived<'f> = (i64, Vec<Ev<'f>>, BTreeSet<String>);

/// 끌어낸 선의 근거 — 부름 줄(파일, 줄)이거나 HTTP 부름. 남길 것만 JSON 으로 만든다.
enum Ev<'f> {
    Code(&'f str, i64),
    /// 코드에서 확인된 HTTP 부름 — 가운데 원 없이 부른 원에서 받는 원으로 바로 긋는다
    Wire(&'f Site),
}

impl Ev<'_> {
    /// (파일, 줄)
    fn key(&self) -> (&str, i64) {
        match self {
            Ev::Code(f, n) => (f, *n),
            Ev::Wire(w) => (&w.0, w.1 as i64),
        }
    }

    fn json(&self) -> Value {
        match self {
            Ev::Code(f, n) => json!({"file": f, "line": n}),
            Ev::Wire((f, no, text, path, line)) => json!({"file": f, "line": no, "text": text, "to": format!("{path}:{line}")}),
        }
    }
}

fn put_derived<'f>(found: &mut IndexMap<(&'f str, &'f str), Derived<'f>>, skip: &HashSet<String>, a: Option<&'f str>, b: Option<&'f str>, ev: Option<Ev<'f>>, lane: Option<String>) {
    let (Some(a), Some(b)) = (a, b) else { return };
    if a == b || skip.contains(a) || skip.contains(b) {
        return;
    }
    let item = found.entry((a, b)).or_default();
    item.0 += 1;
    item.1.extend(ev);
    item.2.extend(lane);
}

/// 시험용 구현으로 간 인터페이스 부름(보내는 파일, 받는 파일, 줄) — 같은 부름이 제품 코드의 구현으로도 가서 선으로 긋지 않는다(mapbuild::stand_ins)
pub type Doubles<'f> = HashSet<(&'f str, &'f str, i64)>;

/// 끌어내기: 확인된 부름과 HTTP 부름 → 앞 단계에서 뒤 단계로 가는 흐름 선.
#[allow(clippy::too_many_arguments)]
fn flow_derive(flow: &mut Flow, dconf: &Value, code_pairs: &[CodePair], doubles: &Doubles, split: Option<&crate::mapbuild::Split>, wired: &[Site], memo: &mut Memo) {
    if !truthy(dconf) {
        return;
    }
    let skip: HashSet<String> = strs(&dconf["skip"]).iter().map(|n| format!("{FLOW_ID}{n}")).collect();
    let http_node = dconf.get("http").filter(|h| truthy(h)).map(|h| format!("{FLOW_ID}{}", s(h)));
    let lconf = &dconf["lanes"];
    let by_origin: HashMap<String, Value> = lconf["by_origin"].as_object().into_iter().flatten().map(|(k, v)| (format!("{FLOW_ID}{k}"), v.clone())).collect();
    let by_stage = &lconf["by_stage"];
    let back = flow.stages.iter().position(|st| Some(st.as_str()) == lconf["inherit_from"].as_str()).unwrap_or(flow.stages.len());
    let origin_lane = |flow: &Flow, a: &str| -> Option<String> {
        let node = flow.nodes.get(a)?;
        by_origin.get(a).filter(|v| truthy(v)).or(by_stage.get(&node.stage).filter(|v| truthy(v))).and_then(Value::as_str).map(String::from)
    };
    // 쌍의 줄 글 검사(passes_data)는 미리 여러 스레드에서 — import · export 로 시작하는 줄만 보면 된다(나머지 줄 · 없는 줄 · 못 읽은 파일은 통과)
    let mut need: Vec<&str> = code_pairs.iter().filter(|(_, _, line)| line.is_some_and(|n| n >= 1)).map(|(fa, _, _)| fa.as_str()).collect();
    need.sort_unstable();
    need.dedup();
    let root = flow.anchors.root.clone();
    let heads: HashMap<&str, Option<Arc<Heads>>> = need.iter().copied().zip(file_heads(&root, &need, &mut memo.heads)).collect();
    crate::build::lap("flow:heads");
    let passes = par_map(code_pairs, |(fa, fb, line)| {
        let text = line.filter(|n| *n >= 1).and_then(|no| heads.get(fa.as_str())?.as_ref()?.get(&((no - 1) as usize)).map(String::as_str));
        passes_data(text, fb)
    });
    // HTTP 주소 줄의 두 끝 파일도 첫 원을 미리 정해 둔다(code_pairs 의 파일은 build_flow 가 모두 정해 두었다) — 아래는 flow 를 읽기만 한다
    for (f, _, _, path, _) in wired {
        flow.primary_of(f);
        flow.primary_of(path);
    }
    let view: &Flow = flow;
    let primary = |rel: &str| view.primary.get(rel).and_then(Option::as_deref);
    // 함수로 나눈 파일은 그 줄을 담은 함수의 원
    let seat = |rel: &str, line: usize| split.and_then(|x| x.at(rel, line as i64)).or_else(|| primary(rel));
    let mut found: IndexMap<(&str, &str), Derived> = IndexMap::new();
    let http = http_node.as_deref();
    // 부름이 제품 코드로 가는 자리(보내는 원, 받는 원, 파일, 줄) — 시험용 구현으로 간 선이 있을 때만 적는다
    let mut sound: HashSet<(&str, &str, &str, i64)> = HashSet::new();
    for (k, ((fa, fb, line), pass)) in code_pairs.iter().zip(passes).enumerate() {
        let end = |side: usize, rel: &str| split.and_then(|x| x.end(k, side)).or_else(|| primary(rel));
        let (a, b) = (end(0, fa), end(1, fb));
        if b == http || !pass {
            continue;
        }
        if let (false, Some((a, b))) = (doubles.is_empty(), a.zip(b)) {
            let at = line.unwrap_or(0);
            if !doubles.contains(&(fa.as_str(), fb.as_str(), at)) {
                sound.insert((a, b, fa, at));
            } else if view.stage_of(b) > view.stage_of(a) {
                continue;
            }
        }
        put_derived(&mut found, &skip, a, b, line.filter(|n| *n != 0).map(|n| Ev::Code(fa, n)), None);
    }
    let mut over_http: HashSet<(&str, &str)> = HashSet::new();
    for w in wired {
        let (a, b) = (seat(&w.0, w.1), seat(&w.3, w.4));
        over_http.extend(a.zip(b));
        put_derived(&mut found, &skip, a, b, Some(Ev::Wire(w)), None);
    }
    let pairs: Vec<(&str, &str)> = found.keys().filter(|(a, b)| view.nodes.contains_key(*a) && view.nodes.contains_key(*b) && view.stage_of(b) > view.stage_of(a)).copied().collect();
    // 같은 단계 안의 부름 — 가져오기 줄뿐인 것은 무엇이 먼저 도는지 말해 주지 않는다
    let mut within = Vec::new();
    for ((a, b), (_, evs, _)) in &found {
        if !view.nodes.contains_key(*a) || !view.nodes.contains_key(*b) || view.stage_of(a) != view.stage_of(b) || view.stage_of(a) == usize::MAX || Some(*a) == http || Some(*b) == http {
            continue;
        }
        let calls: BTreeMap<(&str, i64), &Ev> = evs
            .iter()
            .filter(|e| !matches!(e, Ev::Code(f, n) if heads.get(f).and_then(Option::as_ref).and_then(|h| h.get(&((*n - 1) as usize))).is_some_and(|l| is_import(l))))
            .map(|e| (e.key(), e))
            .collect();
        if !calls.is_empty() {
            // 시험용 구현으로만 간 것은 긋지 않되, 두 원이 서로 부르는지 볼 때는 센다
            let real = doubles.is_empty() || calls.iter().any(|((f, n), e)| !matches!(e, Ev::Code(..)) || sound.contains(&(*a, *b, *f, *n)));
            within.push((real, a.to_string(), b.to_string(), calls.values().take(FLOW_EVIDENCE).map(|e| e.json()).collect::<Vec<Value>>(), calls.len() as i64));
        }
    }
    let hstage = http_node.as_ref().filter(|h| view.nodes.contains_key(*h)).map(|h| view.stage_of(h));
    let mut lanes: HashMap<(&str, &str), Vec<String>> = HashMap::new();
    let mut out_of: HashMap<&str, BTreeSet<String>> = HashMap::new();
    let mut order = pairs.clone();
    order.sort_by_key(|p| std::cmp::Reverse(view.stage_of(p.0)));
    for (a, b) in order {
        let (sa, sb) = (view.stage_of(a), view.stage_of(b));
        let got: Vec<String> = if sa >= back {
            vec!["*".into()]
        } else if hstage.is_some_and(|h| sb >= h) {
            let mut got = found[&(a, b)].2.clone();
            if got.is_empty() && Some(b) == http {
                got.extend(origin_lane(view, a));
            }
            if got.is_empty() { vec!["*".into()] } else { got.into_iter().collect() }
        } else {
            let mut got: Vec<String> = out_of.get(b).map(|x| x.iter().cloned().collect()).unwrap_or_default();
            // HTTP 를 받는 원은 뒤로 이어지지 않아도 선을 둔다
            if got.is_empty() && over_http.contains(&(a, b)) {
                got.push(origin_lane(view, a).unwrap_or_else(|| "*".into()));
            }
            got
        };
        out_of.entry(a).or_default().extend(got.iter().filter(|l| *l != "*").cloned());
        lanes.insert((a, b), got);
    }
    let labels = &dconf["labels"];
    let mut add = Vec::new();
    for key in pairs {
        let ls = &lanes[&key];
        if ls.is_empty() {
            continue; // 받는 원이 HTTP 로 이어지지 않는다
        }
        let (weight, evs, _) = &found[&key];
        // 같은 (파일, 줄) 은 뒤에 넣은 근거가 남고(IndexMap 에 다시 넣을 때와 같다), (파일, 줄) 차례로
        let mut uniq: BTreeMap<(&str, i64), &Ev> = BTreeMap::new();
        for e in evs {
            uniq.insert(e.key(), e);
        }
        if uniq.is_empty() {
            continue; // 근거 줄 없는 선은 없다
        }
        let ev: Vec<Value> = uniq.values().take(FLOW_EVIDENCE).map(|e| e.json()).collect();
        let stage = view.nodes[key.1].stage.clone();
        // 근거가 HTTP 부름뿐인 선
        let label = if uniq.values().all(|e| matches!(e, Ev::Wire(_))) { "HTTP" } else { labels.get(&stage).map_or("부름", s) }.to_string(); // i18n:data
        add.push((key.0.to_string(), key.1.to_string(), ls.clone(), label, ev, *weight));
    }
    for (a, b, ls, label, ev, weight) in add {
        flow.add_edge(&a, &b, &ls, &label, &ev, None, true, Some(weight));
    }
    for (real, a, b, evidence, weight) in within {
        let line = flow.inner.entry((a, b)).or_insert_with(|| Inner { label: "부름".into(), evidence, weight, ..Inner::default() }); // i18n:data
        line.derived |= real;
    }
}

/// 흐름 계약 · 원마다 파일 · 파일의 첫 원 · 통계 · 갈래 근거.
pub struct Built {
    pub contract: Value,
    pub files_of: IndexMap<String, Vec<String>>,
    pub primary: HashMap<String, String>,
    pub stats: Map<String, Value>,
    /// 흐름에서 뺀 파일이 앉은 원 id(차례대로)
    pub aside: Vec<String>,
}

/// unread = files 가운데 읽개가 읽지 않는 것. 그 가운데 선도 닿지 않는 파일은 원에 앉히기만 한다 — 선을 다 찾은 뒤에 넣어 손 선 · 유도에 끼지 않는다.
/// 선이 닿은 것(경로를 그대로 적은 가져오기)은 다른 파일과 똑같이 다룬다.
/// aside = 흐름에서 뺀 파일이 앉는 '흐름 밖' 원 (원 id, 이름표, 까닭).
#[allow(clippy::too_many_arguments)]
pub fn build_flow(root: &str, fconf: &Value, files: &[String], unread: &HashSet<&str>, classify: Hitter, aside: Hitter, also: Also, code_pairs: &[CodePair], doubles: &Doubles, split: Option<&crate::mapbuild::Split>, wired: impl FnOnce() -> Vec<Site>, memo: &mut Memo) -> Built {
    let lane_list = arr(&fconf["lanes"]);
    let mut flow = Flow {
        conf: fconf,
        stages: arr(&fconf["stages"]).iter().map(|st| s(&st["id"]).to_string()).collect(),
        nodes: IndexMap::new(),
        edges: IndexMap::new(),
        inner: IndexMap::new(),
        errors: Vec::new(),
        classify,
        also,
        lane_order: lane_list.iter().map(|l| s(&l["id"]).to_string()).collect(),
        starts: lane_list.iter().map(|l| (s(&l["id"]).to_string(), strs(&l["start"]).iter().map(|n| format!("{FLOW_ID}{n}")).collect())).collect(),
        anchors: if fconf["from_project"] == true { Anchors::of_project(root, files) } else { Anchors::new(root) },
        primary: HashMap::new(),
        quiet_lines: HashSet::new(),
        left_out: HashSet::new(),
        aside_why: HashMap::new(),
    };
    let every = files;
    // 읽지 않는 파일은 선이 닿아도 add_quiet 로 앉힌다(하위 원을 새로 만들지 않게) — 닿는 것은 선을 긋기 앞에, 나머지는 뒤에
    let linked: HashSet<&str> = code_pairs.iter().flat_map(|(a, b, _)| [a.as_str(), b.as_str()]).collect();
    let (quiet, files): (Vec<&String>, Vec<&String>) = files.iter().partition(|f| unread.contains(f.as_str()));
    let (tied, quiet): (Vec<&String>, Vec<&String>) = quiet.into_iter().partition(|f| linked.contains(f.as_str()));
    let files: Vec<String> = files.into_iter().cloned().collect();
    for rel in &files {
        let got = flow.add_file(rel);
        flow.primary.insert(rel.clone(), got.into_iter().next());
    }
    for (nid, names) in split.into_iter().flat_map(crate::mapbuild::Split::names) {
        if let Some(node) = flow.nodes.get_mut(nid) {
            node.prefixes.extend(names.iter().cloned());
        }
    }
    crate::build::lap("flow:files");
    let read: HashSet<String> = flow.nodes.keys().cloned().collect();
    if !tied.is_empty() {
        for rel in tied {
            let got = flow.add_quiet(rel, &read);
            flow.primary.insert(rel.clone(), got.into_iter().next());
        }
        let ends = |want: bool| -> HashSet<(String, String)> {
            let at = |f: &str| flow.primary.get(f).cloned().flatten();
            code_pairs.iter().filter(|(_, b, _)| unread.contains(b.as_str()) == want).filter_map(|(a, b, _)| Some((at(a)?, at(b)?))).collect()
        };
        flow.quiet_lines = ends(true).difference(&ends(false)).cloned().collect();
    }
    // 손 선마다 근거가 찾은 자리와 그 줄의 글(적힌 차례) — 지도의 선에는 같은 두 원을 잇는 갈래들의 근거가 한데 모인다
    let mut proofs: Vec<Value> = Vec::new();
    for edge in arr(&fconf["edges"]) {
        let lanes = if edge["lanes"].is_array() { strs(&edge["lanes"]) } else { vec![s(&edge["lane"]).to_string()] };
        let (from, to) = (s(&edge["from"]), s(&edge["to"]));
        let ev = flow.anchors.find_all(&edge["at"], &format!("{from}→{to}"));
        if fconf["from_project"] == true {
            proofs.push(ev.iter().map(|v| json!({"file": v["file"], "line": v["line"], "text": v["text"]})).collect());
        }
        if ev.is_empty() {
            flow.errors.push(kof("근거 없는 손 선: {} → {}", &[&from, &to]));
            continue;
        }
        for lane in &lanes {
            if let (Some(a), Some(b)) = (flow.known(from), flow.known(to)) {
                flow.add_edge(&a, &b, std::slice::from_ref(lane), s(&edge["label"]), &ev, edge.get("pass"), false, None);
            }
        }
    }
    crate::build::lap("flow:edges");
    let wired = wired();
    flow_derive(&mut flow, &fconf["derive"], code_pairs, doubles, split, &wired, memo);
    crate::build::lap("flow:derive");
    for rel in quiet {
        flow.add_quiet(rel, &read);
    }
    // 흐름에서 뺀 파일은 선을 다 지은 뒤에 앉힌다. primary 에 넣지 않아 부름 · 갈래 · 시험 붙임에 끼지 않는다
    for rel in every {
        let Some((nid, label, why)) = aside(rel) else { continue };
        let stage = nid[FLOW_ID.len()..].split(':').next().unwrap_or("").to_string();
        flow.nodes.entry(nid.clone()).or_insert_with(|| FNode { stage, label, prefixes: BTreeSet::new(), files: Vec::new() }).files.push(rel.clone());
        flow.aside_why.insert(nid, why);
    }
    crate::build::lap("flow:aside");
    let (nodes, edges, inner, _) = flow.finish(&fconf["alone"], unread);
    crate::build::lap("flow:finish");
    let files_of: IndexMap<String, Vec<String>> = flow.nodes.iter().map(|(k, n)| (k.clone(), n.files.clone())).collect();
    let primary: HashMap<String, String> = flow.primary.iter().filter_map(|(k, v)| v.clone().map(|v| (k.clone(), v))).collect();
    let mut lanes = Vec::new();
    for l in lane_list {
        let id = s(&l["id"]).to_string();
        let start_ev = flow.anchors.find_all(&l["start_at"], &kof("갈래 시작 {}", &[&id]));
        lanes.push(json!({"id": id, "label": l["label"], "desc": l.get("desc").cloned().unwrap_or(json!("")), "start": flow.starts[&id],
            "start_evidence": start_ev, "end": l.get("end").cloned().unwrap_or(json!([])), "end_nodes": l.get("end_nodes").cloned().unwrap_or(json!({}))}));
    }
    let stages: Vec<Value> = arr(&fconf["stages"]).iter().map(|st| json!({"id": st["id"], "label": st["label"], "desc": st.get("desc").cloned().unwrap_or(json!(""))})).collect();
    let mut contract = json!({"stages": stages, "lanes": lanes, "nodes": nodes, "edges": edges});
    if !inner.is_empty() {
        contract["inner"] = json!(inner);
    }
    let mut stats = Map::new();
    stats.insert("nodes".into(), json!(nodes.len()));
    stats.insert("edges".into(), json!(edges.len()));
    stats.insert("missing".into(), json!(flow.anchors.missing));
    stats.insert("errors".into(), json!(flow.errors));
    if !proofs.is_empty() {
        stats.insert("proofs".into(), json!(proofs));
    }
    stats.insert("lanes".into(), lane_report(&contract));
    stats.insert("skips".into(), json!(edges.iter().filter(|e| !arr(&e["pass"]).is_empty()).count()));
    stats.insert("alone".into(), json!(nodes.iter().filter(|n| !n["alone"].is_null()).map(|n| n["id"].clone()).collect::<Vec<_>>()));
    let mut aside: Vec<String> = flow.aside_why.keys().cloned().collect();
    aside.sort();
    Built { contract, files_of, primary, stats, aside }
}

/// 이음 조각 수(union-find).
fn pieces(nodes: &[String], edges: &[(String, String)]) -> usize {
    let mut parent: HashMap<String, String> = nodes.iter().map(|n| (n.clone(), n.clone())).collect();
    fn root(parent: &mut HashMap<String, String>, x: &str) -> String {
        let mut x = x.to_string();
        while parent.get(&x).is_some_and(|p| *p != x) {
            let up = parent[&x].clone();
            let grand = parent[&up].clone();
            parent.insert(x.clone(), grand.clone());
            x = grand;
        }
        x
    }
    for (a, b) in edges {
        let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
        parent.insert(ra, rb);
    }
    nodes.iter().map(|n| root(&mut parent, n)).collect::<HashSet<_>>().len()
}

/// 갈래마다 '처음 → 끝이 이어짐'.
fn lane_report(flow: &Value) -> Value {
    let stages: Vec<&str> = arr(&flow["stages"]).iter().map(|st| s(&st["id"])).collect();
    let pos = |st: &str| stages.iter().position(|x| *x == st).unwrap_or(usize::MAX);
    let stage: HashMap<&str, usize> = arr(&flow["nodes"]).iter().map(|n| (s(&n["id"]), pos(s(&n["stage"])))).collect();
    let mut out = Map::new();
    for lane in arr(&flow["lanes"]) {
        let id = s(&lane["id"]);
        let es: Vec<(String, String)> = arr(&flow["edges"]).iter().filter(|e| arr(&e["lanes"]).iter().any(|l| s(l) == id)).map(|e| (s(&e["source"]).to_string(), s(&e["target"]).to_string())).collect();
        if es.is_empty() {
            out.insert(id.into(), json!({"nodes": 0, "edges": 0, "starts": [], "ends": [], "errors": [kof("선 없음", &[])]}));
            continue;
        }
        // 단계 안 차례로만 이어진 원도 이어진 원이다
        let all: Vec<(String, String)> = arr(&flow["inner"]).iter().filter(|e| arr(&e["lanes"]).iter().any(|l| s(l) == id)).map(|e| (s(&e["source"]).to_string(), s(&e["target"]).to_string())).chain(es.iter().cloned()).collect();
        let mut nodes: Vec<String> = all.iter().flat_map(|(a, b)| [a.clone(), b.clone()]).collect::<HashSet<_>>().into_iter().collect();
        let st = |n: &str| stage.get(n).copied().unwrap_or(usize::MAX);
        nodes.sort_by(|a, b| (st(a), a).cmp(&(st(b), b)));
        let has_in: HashSet<&String> = all.iter().map(|e| &e.1).collect();
        let has_out: HashSet<&String> = all.iter().map(|e| &e.0).collect();
        let first = nodes.iter().map(|n| st(n)).min().unwrap_or(0);
        let last = nodes.iter().map(|n| st(n)).max().unwrap_or(0);
        let mut ends: Vec<usize> = arr(&lane["end"]).iter().map(|x| pos(s(x))).collect();
        if ends.is_empty() {
            ends.push(last);
        }
        let starts: Vec<String> = nodes.iter().filter(|n| !has_in.contains(n)).cloned().collect();
        let sinks: Vec<String> = nodes.iter().filter(|n| !has_out.contains(n)).cloned().collect();
        let mut errors = Vec::new();
        let given: Vec<&str> = arr(&lane["start"]).iter().map(s).collect();
        for n in &starts {
            if st(n) != first && !given.contains(&n.as_str()) {
                errors.push(kof("중간에서 시작: {}", &[&n]));
            }
        }
        let ok_end: HashSet<String> = lane["end_nodes"].as_object().into_iter().flatten().map(|(k, _)| format!("{FLOW_ID}{k}")).collect();
        for n in &sinks {
            if !ends.contains(&st(n)) && !ok_end.contains(n) {
                errors.push(kof("중간에서 끝남: {}", &[&n]));
            }
        }
        let p = pieces(&nodes, &all);
        if p != 1 {
            errors.push(kof("끊어진 조각 {}", &[&p]));
        }
        out.insert(id.into(), json!({"nodes": nodes.len(), "edges": es.len(), "starts": starts, "ends": sinks, "errors": errors}));
    }
    Value::Object(out)
}

/// 갈래마다 '어디서 도는가' 띠 → ({갈래: {bands, exit}}, 잘못).
pub fn lane_bands(fconf: &Value, places: Option<&Value>) -> (HashMap<String, Value>, Vec<String>) {
    let Some(places) = places.filter(|p| truthy(p)) else { return (HashMap::new(), Vec::new()) };
    let boxes: HashMap<&str, &Value> = arr(&places["boxes"]).iter().map(|b| (s(&b["id"]), b)).collect();
    let mut adj: HashMap<&str, Vec<(&str, &Value)>> = HashMap::new();
    for l in arr(&places["links"]) {
        adj.entry(s(&l["source"])).or_default().push((s(&l["target"]), l));
        adj.entry(s(&l["target"])).or_default().push((s(&l["source"]), l));
    }
    let path = |a: &str, b: &str| -> Option<Vec<&Value>> {
        let mut seen: HashMap<&str, Option<(&str, &Value)>> = HashMap::new();
        seen.insert(a, None);
        let mut todo: VecDeque<&str> = VecDeque::from([a]);
        while let Some(x) = todo.pop_front() {
            if x == b {
                break;
            }
            for (y, l) in adj.get(x).into_iter().flatten() {
                if !seen.contains_key(y) {
                    seen.insert(y, Some((x, l)));
                    todo.push_back(y);
                }
            }
        }
        let mut hops = Vec::new();
        let mut x = b;
        while let Some((up, l)) = seen.get(x)? {
            hops.insert(0, *l);
            x = up;
        }
        Some(hops)
    };
    let short = |l: &Value| -> String { l.get("short").filter(|x| truthy(x)).map_or_else(|| s(&l["label"]).to_string(), |x| s(x).to_string()) };
    let stages: Vec<&str> = arr(&fconf["stages"]).iter().map(|st| s(&st["id"])).collect();
    let (mut out, mut errors) = (HashMap::new(), Vec::new());
    for lane in arr(&fconf["lanes"]) {
        let id = s(&lane["id"]);
        let (mut bands, mut prev) = (Vec::new(), None::<&str>);
        for b in arr(&lane["bands"]) {
            let (bx, st) = (s(&b["box"]), s(&b["stage"]));
            let Some(found) = boxes.get(bx).filter(|_| stages.contains(&st)) else {
                errors.push(kof("{}: 없는 띠 {} {}", &[&id, &st, &bx]));
                continue;
            };
            let mut link = b.get("via").filter(|v| truthy(v)).cloned().unwrap_or(Value::Null);
            if let Some(p) = prev.filter(|_| link.is_null() && b["apart"] != true) {
                let hops = path(p, bx);
                if hops.is_none() {
                    errors.push(kof("{}: {} → {} 통신 없음", &[&id, &p, &bx]));
                }
                link = json!(hops.unwrap_or_default().iter().map(|l| short(l)).collect::<Vec<_>>().join(" · "));
            }
            let label = found.get("band").filter(|x| truthy(x)).unwrap_or(&found["label"]).clone();
            bands.push(json!({"stage": st, "box": bx, "label": label, "link": link}));
            prev = Some(bx);
        }
        let mut exits = Vec::new();
        for x in arr(&lane["exit"]) {
            let x = s(x);
            let hops = prev.filter(|_| boxes.contains_key(x)).and_then(|p| path(p, x)).filter(|h| !h.is_empty());
            let Some(hops) = hops else {
                errors.push(kof("{}: 끝 {} 통신 없음", &[&id, &x]));
                continue;
            };
            exits.push(json!({"box": x, "label": boxes[x]["label"], "link": hops.last().map(|l| short(l))}));
        }
        out.insert(id.to_string(), json!({"bands": bands, "exit": exits}));
    }
    (out, errors)
}

/// 그 단계를 덮는 띠(그 단계나 그 앞에서 시작한 마지막 띠).
fn band_of<'v>(bands: &'v [Value], stages: &[&str], stage: &str) -> Option<&'v Value> {
    let pos = |st: &str| stages.iter().position(|x| *x == st);
    let at = pos(stage)?;
    bands.iter().rfind(|b| pos(s(&b["stage"])).is_some_and(|p| p <= at))
}

/// 갈래 띠가 코드와 맞는가 → ['<갈래> <원>: 띠 <상자> · 원 <상자들>'].
pub fn band_mismatch(flow: &Value, places: Option<&Value>) -> Vec<String> {
    let stages: Vec<&str> = arr(&flow["stages"]).iter().map(|st| s(&st["id"])).collect();
    let mut attach: HashMap<&str, BTreeSet<String>> = HashMap::new();
    for a in places.map_or(&[][..], |p| arr(&p["attach"])) {
        attach.entry(s(&a["source"])).or_default().insert(s(&a["target"]).to_string());
    }
    let stage: HashMap<&str, &str> = arr(&flow["nodes"]).iter().map(|n| (s(&n["id"]), s(&n["stage"]))).collect();
    let mut out = Vec::new();
    let empty = BTreeSet::new();
    for lane in arr(&flow["lanes"]) {
        let bands = arr(&lane["bands"]);
        if bands.is_empty() {
            continue;
        }
        let id = s(&lane["id"]);
        let nodes: BTreeSet<&str> = arr(&flow["edges"]).iter().filter(|e| arr(&e["lanes"]).iter().any(|l| s(l) == id)).flat_map(|e| [s(&e["source"]), s(&e["target"])]).collect();
        for nid in nodes {
            let band = band_of(bands, &stages, stage.get(nid).copied().unwrap_or(""));
            let boxes = attach.get(nid).unwrap_or(&empty);
            if !band.is_some_and(|b| boxes.contains(s(&b["box"]))) {
                let shown = band.map_or("None".to_string(), |b| s(&b["box"]).to_string());
                out.push(kof("{} {}: 띠 {} · 원 {}", &[&id, &nid, &shown, &repr_list(&boxes.iter().cloned().collect::<Vec<_>>())]));
            }
        }
    }
    out
}

/// 실행 자리 상자 · 상자 사이 통신 선 · 코드 원 → 상자 선. matcher(틀, 경로).
/// 저장소 안의 규칙 파일이 적은 것(from_project)은 근거가 있는 것만 싣고, 뺀 것을 통계의 dropped 에 적는다. files = 지도가 아는 파일.
pub fn build_places(
    root: &str,
    files: &[String],
    pconf: &Value,
    matcher: &dyn Fn(&str, &str) -> bool,
    flow_files: &IndexMap<String, Vec<String>>,
    module_files: &IndexMap<String, Vec<String>>,
) -> (Value, Value) {
    let project = pconf["from_project"] == true;
    let mut anchors = if project { Anchors::of_project(root, files) } else { Anchors::new(root) };
    let mut boxes: Vec<Value> = arr(&pconf["boxes"])
        .iter()
        .map(|b| {
            let band = b.get("band").filter(|x| truthy(x)).unwrap_or(&b["label"]).clone();
            json!({"id": b["id"], "label": b["label"], "band": band, "desc": b.get("desc").cloned().unwrap_or(json!("")), "evidence": anchors.find_all(&b["at"], s(&b["id"]))})
        })
        .collect();
    let mut links: Vec<Value> = arr(&pconf["links"])
        .iter()
        .map(|l| {
            let short = l.get("short").filter(|x| truthy(x)).unwrap_or(&l["label"]).clone();
            let ev = anchors.find_all(&l["at"], &format!("{}→{}", s(&l["from"]), s(&l["to"])));
            let mut one = json!({"source": l["from"], "target": l["to"], "label": l["label"], "short": short, "evidence": ev});
            if !l["lane"].is_null() {
                one["lane"] = l["lane"].clone();
            }
            one
        })
        .collect();
    let every: BTreeSet<&String> = flow_files.values().chain(module_files.values()).flatten().collect();
    let mut attach = Vec::new();
    for rule in arr(&pconf["attach"]) {
        let pats = crate::rules::patterns(rule);
        let matched: HashSet<&String> = every.iter().filter(|f| pats.iter().any(|p| matcher(p, f))).copied().collect();
        for group in [flow_files, module_files] {
            let mut ids: Vec<&String> = group.keys().collect();
            ids.sort();
            for nid in ids {
                let hits: Vec<&String> = group[nid].iter().filter(|f| matched.contains(f)).collect();
                if let Some(first) = hits.first() {
                    attach.push(json!({"source": nid, "target": rule["box"], "label": rule.get("label").cloned().unwrap_or(json!("")),
                        "files": hits.len(), "evidence": [{"file": first, "line": 1}]}));
                }
            }
        }
    }
    let mut results: Vec<Value> = arr(&pconf["results"]).iter().map(|r| json!({"id": r["id"], "label": r["label"], "desc": r.get("desc").cloned().unwrap_or(json!("")), "after": r["after"], "evidence": anchors.find_all(&r["at"], s(&r["id"]))})).collect();
    let mut dropped: Vec<Value> = Vec::new();
    if project {
        let label: HashMap<String, String> = boxes.iter().map(|b| (s(&b["id"]).to_string(), s(&b["label"]).to_string())).collect();
        let name = |id: &Value| label.get(s(id)).cloned().unwrap_or_default();
        // 상자는 그 안에서 도는 원이 있거나 근거 줄이 있어야 한다
        let runs: HashSet<String> = attach.iter().map(|a: &Value| s(&a["target"]).to_string()).collect();
        boxes.retain(|b| {
            let keep = runs.contains(s(&b["id"])) || !arr(&b["evidence"]).is_empty();
            if !keep {
                dropped.push(json!(["box", b["label"]]));
            }
            keep
        });
        let kept: HashSet<String> = boxes.iter().map(|b| s(&b["id"]).to_string()).collect();
        links.retain(|l| {
            let keep = kept.contains(s(&l["source"])) && kept.contains(s(&l["target"])) && !arr(&l["evidence"]).is_empty();
            if !keep {
                dropped.push(json!(["link", format!("{:?} -> {:?}", name(&l["source"]), name(&l["target"]))]));
            }
            keep
        });
        results.retain(|r| {
            let keep = kept.contains(s(&r["after"])) && !arr(&r["evidence"]).is_empty();
            if !keep {
                dropped.push(json!(["result", r["label"]]));
            }
            keep
        });
    }
    let mut empty: Vec<String> = boxes.iter().filter(|b| arr(&b["evidence"]).is_empty()).map(|b| s(&b["id"]).to_string()).collect();
    empty.extend(links.iter().filter(|l| arr(&l["evidence"]).is_empty()).map(|l| format!("{}→{}", s(&l["source"]), s(&l["target"]))));
    let mut stats = json!({"missing": anchors.missing, "boxes": boxes.len(), "links": links.len(), "attach": attach.len(), "empty": empty});
    let mut places = json!({"boxes": boxes, "links": links, "attach": attach});
    if project {
        stats["dropped"] = json!(dropped);
        places["results"] = json!(results);
    }
    (places, stats)
}

/// 화면(web/app.js)이 그리지 않는 흐름 원. 화면은 '흐름 밖'(alone)이거나, flow.lanes 에 있는 갈래를 실은 선의 끝인 원만 놓는다.
#[cfg(test)]
pub(crate) fn off_screen(flow: &Value) -> Vec<String> {
    let lanes: HashSet<&str> = arr(&flow["lanes"]).iter().map(|l| s(&l["id"])).collect();
    let ends: HashSet<&str> = arr(&flow["edges"]).iter().filter(|e| arr(&e["lanes"]).iter().any(|l| lanes.contains(s(l)))).flat_map(|e| [s(&e["source"]), s(&e["target"])]).collect();
    arr(&flow["nodes"]).iter().filter(|n| n["alone"].is_null() && !ends.contains(s(&n["id"]))).map(|n| s(&n["id"]).to_string()).collect()
}

#[cfg(test)]
mod tests {

    use super::*;


    #[test]
    fn lookahead_patterns_and_paths() {
        let re = PyRe::new(r"^(?!\s*(?:from|import|#)\s)(?!\s*OUT\s*=[^=]).*\bOUT\b", true).expect("re");
        let text = "import OUT\nOUT = 1\nx = OUT\n";
        assert_eq!(re.search(text).and_then(|m| m.get(0)).map(|m| line_of(text, m.start())), Some(3));
        assert_eq!(sub_path("('jobs/' + $P.Uid + '/raw')"), ["jobs", "{}", "raw"]);
        assert_eq!(sub_path("/jobs/$UID/raw"), ["jobs", "{}", "raw"]);
        assert!(passes_data(Some("import a.b.Json;"), "x/a/b/Json.java") && !passes_data(Some("import jakarta.json.Json;"), "v2v/Json.java"));
        assert!(!passes_data(Some("import type { A } from 'b'"), "b.ts") && passes_data(None, "x"));
        assert_eq!(repr_list(&["a".into(), "b'c".into()]), "['a', \"b'c\"]");
        assert_eq!(pieces(&["a".into(), "b".into(), "c".into()], &[("a".into(), "b".into())]), 2);
    }

}
