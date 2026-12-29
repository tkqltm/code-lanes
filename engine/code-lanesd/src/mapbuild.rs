//! 지도 만들기 — 읽은 그래프(graph.json) → 층 · 모듈 지도 JSON. 캐시 이름은 code-map.rs.json.

use crate::i18n::kof;
use crate::links::{self, arr, s, strs, CodePair};
use crate::rules::{self, FLOW_ID};
use crate::xref::is_test_file;
use indexmap::IndexMap;
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

mod parts;
pub use parts::{crowded, functions, Function, Split};

/// 지도 판 — 지도 만드는 규칙이 바뀌면 올린다(그래프가 그대로여도 다시 만들게).
pub const MAP_VERSION: &str = "rs1";
const EDGE_RELATIONS: [&str; 3] = ["calls", "imports", "imports_from"];
const KEEP: usize = 3;
const TOP_FILES: usize = 5;
const CODE_EVIDENCE: usize = 5;
const ETC_LABEL: &str = "그 밖 파일"; // i18n:data — 지도 자료(이름)

/// 그래프 칸 하나 — 글이면 원문에서 빌려 쓰고(원 20만 · 선 27만을 풀 때 글마다 새로 잡지 않게), 글이 아니면 값 그대로.
/// null 은 Option 이 None 으로 받는다(전에 Option<Value> 로 받던 것과 같다).
enum Field<'a> {
    Str(Cow<'a, str>),
    Other(Value),
}

impl<'de: 'a, 'a> Deserialize<'de> for Field<'a> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visit<'a>(std::marker::PhantomData<&'a ()>);
        impl<'de: 'a, 'a> serde::de::Visitor<'de> for Visit<'a> {
            type Value = Field<'a>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON 값") // i18n:data — serde 의 개발자용 글
            }
            fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Field<'a>, E> {
                Ok(Field::Str(Cow::Borrowed(v)))
            }
            fn visit_str<E>(self, v: &str) -> Result<Field<'a>, E> {
                Ok(Field::Str(Cow::Owned(v.to_owned())))
            }
            fn visit_string<E>(self, v: String) -> Result<Field<'a>, E> {
                Ok(Field::Str(Cow::Owned(v)))
            }
            fn visit_bool<E>(self, v: bool) -> Result<Field<'a>, E> {
                Ok(Field::Other(Value::Bool(v)))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Field<'a>, E> {
                Ok(Field::Other(Value::from(v)))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Field<'a>, E> {
                Ok(Field::Other(Value::from(v)))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Field<'a>, E> {
                Ok(Field::Other(Value::from(v)))
            }
            fn visit_unit<E>(self) -> Result<Field<'a>, E> {
                Ok(Field::Other(Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, seq: A) -> Result<Field<'a>, A::Error> {
                Value::deserialize(serde::de::value::SeqAccessDeserializer::new(seq)).map(Field::Other)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Field<'a>, A::Error> {
                Value::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(Field::Other)
            }
        }
        d.deserialize_any(Visit(std::marker::PhantomData))
    }
}

impl Field<'_> {
    fn as_str(&self) -> Option<&str> {
        match self {
            Field::Str(x) => Some(x),
            Field::Other(_) => None,
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Field::Str(x) => !x.is_empty(),
            Field::Other(v) => crate::index::truthy(v),
        }
    }
}

#[derive(Deserialize)]
struct GNode<'a> {
    #[serde(borrow)]
    id: Option<Field<'a>>,
    #[serde(borrow)]
    label: Option<Field<'a>>,
    #[serde(borrow)]
    source_file: Option<Field<'a>>,
    #[serde(rename = "type", borrow)]
    kind: Option<Field<'a>>,
    #[serde(borrow)]
    file_type: Option<Field<'a>>,
    #[serde(rename = "_origin", borrow)]
    origin: Option<Field<'a>>,
}

#[derive(Deserialize)]
struct GLink<'a> {
    #[serde(borrow)]
    source: Option<Field<'a>>,
    #[serde(borrow)]
    target: Option<Field<'a>>,
    #[serde(borrow)]
    relation: Option<Field<'a>>,
    #[serde(borrow)]
    confidence: Option<Field<'a>>,
    #[serde(borrow)]
    source_location: Option<Field<'a>>,
    #[serde(borrow)]
    source_file: Option<Field<'a>>,
    #[serde(rename = "_origin", borrow)]
    origin: Option<Field<'a>>,
    /// 실행 때 정해지는 경로의 후보 하나(include-any) — 한 줄이 여러 파일로 가므로 무게는 (쓴 줄, 받는 원)마다 한 번
    #[serde(borrow)]
    any: Option<Field<'a>>,
}

#[derive(Deserialize)]
struct Graph<'a> {
    #[serde(default, borrow)]
    nodes: Vec<GNode<'a>>,
    #[serde(default, borrow)]
    links: Vec<GLink<'a>>,
    built_at_commit: Option<Value>,
    /// 지도가 모자란 까닭(build 가 남긴다) — 규칙에 show_index_notes 가 있을 때만 지도 본문으로
    index_notes: Option<Value>,
    /// 읽개의 구멍(새 띄우기의 graph.json 에만) — 위와 같은 때만 본문으로
    read_gaps: Option<Value>,
}

fn opt_str<'b>(v: &'b Option<Field>) -> &'b str {
    v.as_ref().and_then(Field::as_str).unwrap_or("")
}

fn id_key<'b>(v: &'b Option<Field>) -> Cow<'b, str> {
    match v {
        Some(Field::Str(x)) => Cow::Borrowed(x),
        Some(Field::Other(other)) => Cow::Owned(format!("\u{0}{other}")),
        None => Cow::Borrowed("\u{0}null"),
    }
}

fn origin_links(v: &Option<Field>) -> bool {
    opt_str(v) == "code-map-links"
}

/// 저장소 파일 노드인가(바깥 꾸러미 · merge_links 보조 노드는 아님).
fn is_file_node(n: &GNode) -> bool {
    if origin_links(&n.origin) {
        return false;
    }
    let path = opt_str(&n.source_file);
    !path.is_empty() && !(opt_str(&n.kind) == "module" && n.label.as_ref().and_then(Field::as_str) == Some(path))
}

pub fn graph_root(graphs: &Path, repo: &str) -> String {
    std::fs::read_to_string(graphs.join(repo).join("graph-out").join(".graph_root")).map(|t| t.trim().to_string()).unwrap_or_default()
}

fn git(root: &str, args: &[&str]) -> Option<String> {
    let mut cmd = crate::gate::git(Path::new(root));
    crate::gate::lock_down(&mut cmd); // 읽기(rev-parse)뿐이라 옛 방식의 답도 같다
    let out = cmd.args(args).stderr(std::process::Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// 그래프 뿌리에서 지도의 기준 표기(main · 작업 사본(가지)).
fn graph_basis(root: &str) -> String {
    if root.is_empty() {
        return String::new();
    }
    if !Path::new(root).is_dir() {
        return String::new();
    }
    match git(root, &["rev-parse", "--abbrev-ref", "HEAD"]) {
        Some(b) if b == "main" => "main".into(),
        Some(b) if !b.is_empty() && b != "HEAD" => format!("작업 사본({b})"), // i18n:data
        _ => "작업 사본".into(), // i18n:data
    }
}

fn git_short_commit(root: &str) -> Value {
    if root.is_empty() || !Path::new(root).is_dir() {
        return Value::Null;
    }
    git(root, &["rev-parse", "--short=10", "HEAD"]).filter(|c| !c.is_empty()).map_or(Value::Null, Value::String)
}

/// 파일 도장 [수정 시각(ns), 크기].
fn file_stamp(path: &Path) -> Option<Value> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok()?;
    Some(json!([m.mtime() * 1_000_000_000 + m.mtime_nsec(), m.size()]))
}

/// 지금 도는 실행 파일의 도장 — 지도 · 색인 캐시의 열쇠에 넣어, 판이 바뀌면 옛 캐시를 다시 짓는다.
/// /proc/self/exe 는 도는 중에 파일이 갈려도 지금 도는 것을 가리킨다.
pub(crate) fn program_stamp() -> &'static Value {
    static STAMP: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    STAMP.get_or_init(|| file_stamp(Path::new("/proc/self/exe")).unwrap_or(Value::Null))
}

/// 규칙 글의 해시(16진).
pub fn rules_hash(conf: &Value) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    conf.to_string().hash(&mut h);
    format!("{:016x}", h.finish())
}

/// 캐시 열쇠(build_map.stamp) — 그래프 파일 도장 · 규칙 · 지도 판 · 실행 파일 도장. 그래프가 없으면 None.
pub fn stamp(graphs: &Path, repo: &str, conf: &Value, rules: &str) -> Option<Value> {
    stamp_of(&graphs.join(repo).join("graph-out").join("graph.json"), graphs, repo, conf, rules)
}

/// stamp 를 그래프 파일 graph_file 로 — 바꿔 달기 전 임시 파일도 된다(이름 바꾸기는 수정 시각 · 크기를 그대로 둔다).
fn stamp_of(graph_file: &Path, _graphs: &Path, _repo: &str, _conf: &Value, rules: &str) -> Option<Value> {
    let graph = file_stamp(graph_file)?;
    Some(json!({"graph": graph, "rules": rules, "version": MAP_VERSION, "program": program_stamp()}))
}

/// 흐름 원 사이의 코드 의존(원을 눌렀을 때 '코드 의존' 목록).
fn flow_dependencies(code_pairs: &[CodePair], split: Option<&Split>, primary: &HashMap<String, String>) -> Value {
    let mut weights: IndexMap<(String, String), i64> = IndexMap::new();
    let mut place: HashMap<(String, String), BTreeSet<(String, i64)>> = HashMap::new();
    for (k, (fa, fb, line)) in code_pairs.iter().enumerate() {
        let seat = |side: usize, file: &String| split.and_then(|x| x.end(k, side)).or_else(|| primary.get(file).map(String::as_str));
        let (Some(a), Some(b)) = (seat(0, fa), seat(1, fb)) else { continue };
        if a == b {
            continue;
        }
        let key = (a.to_string(), b.to_string());
        *weights.entry(key.clone()).or_default() += 1;
        let set = place.entry(key).or_default();
        if let Some(n) = line.filter(|n| *n != 0) {
            if set.len() < 50 {
                set.insert((fa.clone(), n));
            }
        }
    }
    let mut rows: Vec<_> = weights.into_iter().collect();
    rows.sort_by(|x, y| y.1.cmp(&x.1).then_with(|| x.0.cmp(&y.0)));
    rows.into_iter()
        .map(|((a, b), w)| {
            let ev: Vec<Value> = place.get(&(a.clone(), b.clone())).into_iter().flatten().take(CODE_EVIDENCE).map(|(f, n)| json!({"file": f, "line": n})).collect();
            json!({"source": a, "target": b, "weight": w, "kind": "code", "label": "부름", "evidence": ev}) // i18n:data
        })
        .collect()
}

/// 시험 파일 → 그 시험이 부르는 제품 코드 파일의 흐름 원.
fn flow_tests(files: &[String], code_pairs: &[CodePair], split: Option<&Split>, primary: &HashMap<String, String>) -> (Value, Value, Value) {
    let tests: Vec<&String> = files.iter().filter(|f| is_test_file(f)).collect();
    let test_set: HashSet<&String> = tests.iter().copied().collect();
    let mut got: HashMap<String, BTreeSet<String>> = HashMap::new();
    for (k, (fa, fb, _)) in code_pairs.iter().enumerate() {
        if test_set.contains(fa) && !test_set.contains(fb) {
            if let Some(nid) = split.and_then(|x| x.end(k, 1)).or_else(|| primary.get(fb).map(String::as_str)) {
                got.entry(nid.to_string()).or_default().insert(fa.clone());
            }
        }
    }
    let mut out = Map::new();
    for (nid, fs) in got.iter().collect::<BTreeMap<_, _>>() {
        out.insert(nid.clone(), json!({"files": fs, "count": fs.len()}));
    }
    let placed: HashSet<&String> = got.values().flatten().collect();
    let mut alone: Vec<&String> = test_set.iter().filter(|f| !placed.contains(**f)).copied().collect();
    alone.sort();
    let stats = json!({"files": tests.len(), "placed": placed.len(), "alone": alone.len()});
    (Value::Object(out), json!(alone), stats)
}

fn node_id(layer: &str, key: &str) -> String {
    format!("{layer}:{}", if key.is_empty() { "etc" } else { key })
}

struct Module {
    label: String,
    prefixes: BTreeSet<String>,
    files: Vec<String>,
    symbols: i64,
}

fn node_view(nid: &str, layer: &str, label: &str, m: &Module, symbols: &HashMap<String, i64>) -> Value {
    let sym = |f: &str| symbols.get(f).copied().unwrap_or(0);
    let mut top: Vec<&String> = m.files.iter().collect();
    top.sort_by(|a, b| (-sym(a), *a).cmp(&(-sym(b), *b)));
    top.truncate(TOP_FILES);
    json!({"id": nid, "layer": layer, "label": label, "prefixes": m.prefixes, "files": m.files.len(), "symbols": m.symbols, "top_files": top})
}

/// place = (선을 적은 파일의 names 번호, 줄).
fn code_edge(a: &str, b: &str, weight: i64, place: &[(u32, i64)], names: &[String]) -> Value {
    let ev: BTreeSet<(&str, i64)> = place.iter().map(|(f, n)| (names[*f as usize].as_str(), *n)).collect();
    let ev: Vec<Value> = ev.into_iter().take(CODE_EVIDENCE).map(|(f, n)| json!({"file": f, "line": n})).collect();
    json!({"source": a, "target": b, "weight": weight, "kind": "code", "label": "부름", "evidence": ev}) // i18n:data
}

fn weight(e: &Value) -> i64 {
    e["weight"].as_i64().unwrap_or(0)
}

/// 코드 선 가운데 보내는 모듈의 무거운 KEEP 개이거나 받는 모듈의 무거운 KEEP 개인 것만.
fn prune(code: &[Value]) -> Vec<Value> {
    let by_key: IndexMap<(String, String), &Value> = code.iter().map(|e| ((s(&e["source"]).to_string(), s(&e["target"]).to_string()), e)).collect();
    let mut outs: IndexMap<&str, Vec<(i64, &str)>> = IndexMap::new();
    let mut ins: IndexMap<&str, Vec<(i64, &str)>> = IndexMap::new();
    for ((a, b), e) in &by_key {
        outs.entry(a.as_str()).or_default().push((weight(e), b.as_str()));
        ins.entry(b.as_str()).or_default().push((weight(e), a.as_str()));
    }
    let heavy = |lst: &Vec<(i64, &str)>| -> Vec<(i64, String)> {
        let mut v: Vec<(i64, String)> = lst.iter().map(|(w, x)| (-w, x.to_string())).collect();
        v.sort();
        v.truncate(KEEP);
        v
    };
    let mut keep: HashSet<(String, String)> = HashSet::new();
    for (a, lst) in &outs {
        keep.extend(heavy(lst).into_iter().map(|(_, b)| (a.to_string(), b)));
    }
    for (b, lst) in &ins {
        keep.extend(heavy(lst).into_iter().map(|(_, a)| (a, b.to_string())));
    }
    let mut kept: Vec<(String, String)> = keep.into_iter().collect();
    kept.sort_by(|x, y| (-weight(by_key[x]), x).cmp(&(-weight(by_key[y]), y)));
    kept.iter().map(|k| by_key[k].clone()).collect()
}

/// [[파일, 기호 수], …] — 기호 많은 차례.
fn files_table(files_of: &IndexMap<String, Vec<String>>, symbols: &HashMap<String, i64>) -> Value {
    let sym = |f: &str| symbols.get(f).copied().unwrap_or(0);
    let mut out = Map::new();
    for (nid, fs) in files_of {
        let mut rows: Vec<(i64, &String)> = fs.iter().map(|f| (sym(f), f)).collect();
        rows.sort_by(|a, b| (-a.0, a.1).cmp(&(-b.0, b.1)));
        out.insert(nid.clone(), json!(rows.iter().map(|(n, f)| json!([f, n])).collect::<Vec<_>>()));
    }
    Value::Object(out)
}

fn now_text() -> String {
    // 파이썬 time.strftime("%Y-%m-%dT%H:%M:%S%z") — 지역 시간(TZ · /etc/localtime)으로 같은 꼴. 예전에는 date 를 새 프로세스로 띄웠다(PATH 를 하나씩 뒤져 지도를 올릴 때마다 몇 ms)
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%z").to_string()
}

/// <캐시 폴더>/<저장소>/graph-out/graph.json → 지도(build_map.build). key = 캐시 열쇠(stamp).
/// 흐름 선에 쓰는 선인가 — 코드에서 뽑아 확인된 부름 · 가져오기만.
fn link_ok(link: &GLink) -> bool {
    !origin_links(&link.origin) && EDGE_RELATIONS.contains(&opt_str(&link.relation)) && !link.confidence.as_ref().is_some_and(|c| c.as_str() != Some("EXTRACTED"))
}

/// 선이 적힌 줄 번호('L12' → 12).
fn link_line(link: &GLink) -> Option<i64> {
    let at: Cow<str> = match &link.source_location {
        Some(Field::Str(x)) => Cow::Borrowed(x),
        Some(Field::Other(v)) if crate::index::truthy(v) => Cow::Owned(v.to_string()),
        _ => Cow::Borrowed(""),
    };
    let digits = at.char_indices().nth(1).map_or("", |(i, _)| &at[i..]);
    let has_file = link.source_file.as_ref().is_some_and(Field::truthy);
    (has_file && !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())).then(|| digits.parse::<i64>().ok()).flatten()
}

/// 그래프에서 지도가 쓰는 것만 — 그래프(원문 글을 빌린 것)를 내려놓고 이어 쓴다.
struct Facts {
    commit: Option<Value>,
    notes: Option<Value>,
    gaps: Option<Value>,
    /// 저장소 파일(차례 = 글자 차례, 겹침 없음) 뒤에 선의 source_file 가운데 파일 아닌 글이 붙는다
    names: Vec<String>,
    /// names 가운데 앞 files 개가 저장소 파일
    files: usize,
    /// 파일 번호 → 기호 수(file_type 이 없거나 code 인 노드 수)
    symbols: Vec<i64>,
    /// 파일 번호 → 읽개가 읽지 않는 파일인가(그 파일의 노드가 모두 refgraph::UNREAD)
    unread: Vec<bool>,
    /// 두 끝이 모두 저장소 파일인 확인된 선(그래프 차례)
    links: Vec<Fact>,
    /// 확인하지 못한 부름 — 저장소의 규칙 파일을 볼 때만 모은다
    guesses: BTreeSet<(u32, u32)>,
}

/// 확인된 선 하나 — 보내는 파일 · 받는 파일 · 줄 · 선을 적은 파일(names 번호) · 후보 선(include-any)인가.
struct Fact {
    fa: u32,
    fb: u32,
    line: Option<i64>,
    src: u32,
    any: bool,
    /// 제품 코드의 구현이 따로 있는 자리에서 시험용 구현으로 간 선(stand_ins)
    stand_in: bool,
}

/// 인터페이스 부름은 구현마다 선이 하나씩 나온다 — 같은 자리 · 같은 이름의 부름이 제품 코드로도 가는데 시험 · 개발용 코드로 간 선의 차례.
/// 프로그램이 돌 때 불리는 것은 제품 코드의 구현이다. of = 노드 → 파일
fn stand_ins<'g>(links: &'g [GLink], of: impl Fn(&Option<Field>) -> Option<&'g str>) -> HashSet<usize> {
    // (파일, 줄, 이름) → (시험용 구현으로 간 선들, 제품 코드로도 가는가)
    type Seats<'a> = HashMap<(&'a str, &'a str, &'a str), (Vec<usize>, bool), Fx>;
    let mut seats = Seats::default();
    let mut known: HashMap<&str, bool, Fx> = HashMap::default();
    let mut tests = |f: &'g str| *known.entry(f).or_insert_with(|| crate::draft::test_code(f));
    for (k, l) in links.iter().enumerate().filter(|(_, l)| opt_str(&l.relation) == "calls" && link_ok(l)) {
        let (Some(name), Some(to)) = (opt_str(&l.target).split('#').nth(1), of(&l.target)) else { continue };
        let test = tests(to);
        if test && of(&l.source).is_none_or(&mut tests) {
            continue;
        }
        let seat = seats.entry((opt_str(&l.source_file), opt_str(&l.source_location), name)).or_default();
        if test { seat.0.push(k) } else { seat.1 = true }
    }
    seats.into_values().filter(|x| x.1).flat_map(|x| x.0).collect()
}

/// 저장소의 규칙 파일(.code-lanes/flow.json)로 짓는가 — 시험용 구현으로 간 선은 그 지도에서만 뺀다
fn by_hand(conf: &Value) -> bool {
    conf["flow"]["from_project"] == true
}

/// 그래프 → Facts. 파일 노드의 id → 파일, 선의 두 끝을 파일로(전에 build_from 이 선마다 하던 것과 같다). hand = by_hand
fn facts(graph: Graph, hand: bool) -> Facts {
    // 파일 이름마다 잠정 번호(처음 본 차례). id → 잠정 번호는 뒤에 온 노드가 앞을 덮는다(전의 HashMap 과 같다)
    let mut seen: HashMap<&str, u32, Fx> = HashMap::default();
    let mut first: Vec<&str> = Vec::new();
    let mut sym: Vec<i64> = Vec::new();
    let mut read: Vec<bool> = Vec::new();
    let mut file_of: HashMap<Cow<str>, u32, Fx> = HashMap::default();
    for n in &graph.nodes {
        if is_file_node(n) {
            let sf = opt_str(&n.source_file);
            let k = *seen.entry(sf).or_insert_with(|| {
                first.push(sf);
                sym.push(0);
                read.push(false);
                (first.len() - 1) as u32
            });
            file_of.insert(id_key(&n.id), k);
            read[k as usize] |= n.file_type.as_ref().and_then(Field::as_str) != Some(crate::refgraph::UNREAD);
            // 정의 목록에서만 온 원(build 가 더한 찾기 이름)은 세지 않는다 — build 그래프의 기호 수는 파일 + 선이 닿는 정의(그 전과 같게)
            if n.file_type.as_ref().is_none_or(|t| t.as_str() == Some("code")) && opt_str(&n.origin) != crate::refgraph::DEF_ORIGIN {
                sym[k as usize] += 1;
            }
        }
    }
    // 저장소 파일 = 덮이고 남은 id 가 가리키는 이름(글자 차례). 잠정 번호 → 차례 번호
    let mut live = vec![false; first.len()];
    for k in file_of.values() {
        live[*k as usize] = true;
    }
    let mut order: Vec<u32> = (0..first.len() as u32).filter(|k| live[*k as usize]).collect();
    order.sort_unstable_by_key(|k| first[*k as usize]);
    let mut rank = vec![u32::MAX; first.len()];
    for (i, k) in order.iter().enumerate() {
        rank[*k as usize] = i as u32;
    }
    let mut names: Vec<&str> = order.iter().map(|k| first[*k as usize]).collect();
    let files = names.len();
    // 선을 적은 파일(source_file) 가운데 저장소 파일이 아닌 글은 뒤에 붙인다
    let mut extra: HashMap<&str, u32, Fx> = HashMap::default();
    let mut links = Vec::new();
    let doubles = if hand { stand_ins(&graph.links, |id| file_of.get(&*id_key(id)).map(|k| first[*k as usize])) } else { HashSet::new() };
    for (k, link) in graph.links.iter().enumerate().filter(|(_, l)| link_ok(l)) {
        let (Some(&pa), Some(&pb)) = (file_of.get(&*id_key(&link.source)), file_of.get(&*id_key(&link.target))) else { continue };
        let sf = opt_str(&link.source_file);
        let src = match seen.get(sf).map(|k| rank[*k as usize]).filter(|r| *r != u32::MAX) {
            Some(r) => r,
            None => *extra.entry(sf).or_insert_with(|| {
                names.push(sf);
                (names.len() - 1) as u32
            }),
        };
        links.push(Fact { fa: rank[pa as usize], fb: rank[pb as usize], line: link_line(link), src, any: link.any.as_ref().is_some_and(Field::truthy), stand_in: doubles.contains(&k) });
    }
    let mut guesses = BTreeSet::new();
    for l in graph.links.iter().filter(|l| hand && opt_str(&l.relation) == "calls" && !link_ok(l)) {
        if let (Some(&a), Some(&b)) = (file_of.get(&*id_key(&l.source)), file_of.get(&*id_key(&l.target))) {
            guesses.insert((rank[a as usize], rank[b as usize]));
        }
    }
    let symbols = order.iter().map(|k| sym[*k as usize]).collect();
    let unread = order.iter().map(|k| !read[*k as usize]).collect();
    Facts { commit: graph.built_at_commit.clone(), notes: graph.index_notes.clone(), gaps: graph.read_gaps.clone(), names: names.iter().map(|x| x.to_string()).collect(), files, symbols, unread, links, guesses }
}

/// 빠른 해시(FxHash 꼴) — 그래프의 id · 경로 글을 수십만 번 찾는 데만 쓴다(바깥 입력이 아니어서 해시 공격을 걱정하지 않는다).
#[derive(Default, Clone, Copy)]
struct FxHasher(u64);

impl std::hash::Hasher for FxHasher {
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let mut h = self.0;
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            let mut word = [0u8; 8];
            word.copy_from_slice(c);
            h = (h.rotate_left(5) ^ u64::from_le_bytes(word)).wrapping_mul(K);
        }
        for b in chunks.remainder() {
            h = (h.rotate_left(5) ^ u64::from(*b)).wrapping_mul(K);
        }
        self.0 = h;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

type Fx = std::hash::BuildHasherDefault<FxHasher>;

/// graph.json 을 읽어 Facts 로.
fn read_facts(gpath: &Path, hand: bool) -> Result<Facts, String> {
    // 한꺼번에 읽어 푼다 — from_reader 는 큰 그래프(180MB)에서 바이트마다 읽기를 거쳐 느리다
    let raw = std::fs::read(gpath).map_err(|e| format!("{}: {e}", gpath.display()))?;
    let graph: Graph = serde_json::from_slice(&raw).map_err(|e| format!("{}: {e}", gpath.display()))?;
    Ok(facts(graph, hand))
}

/// draft 가 쓰는 것 — 읽개가 읽는 파일 · 읽지 않는 파일 · 파일 사이 확인된 부름 · 가져오기(build 가 흐름 선에 쓰는 것과 같다).
pub struct FilePairs {
    pub code: Vec<String>,
    pub unread: Vec<String>,
    pub pairs: Vec<CodePair>,
    /// 확인하지 못한 부름(보내는 파일, 받는 파일) — 긋지 않는다. 손 지도의 검사가 물을 것과 묻지 않을 것을 가릴 때만 본다
    pub guesses: BTreeSet<(String, String)>,
}

pub fn file_pairs(graphs: &Path, repo: &str) -> Result<FilePairs, String> {
    pairs_of(graphs, repo, false)
}

/// file_pairs 에 짐작으로 이은 부름까지 — `code-lanes map check`
pub fn all_pairs(graphs: &Path, repo: &str) -> Result<FilePairs, String> {
    pairs_of(graphs, repo, true)
}

fn pairs_of(graphs: &Path, repo: &str, hand: bool) -> Result<FilePairs, String> {
    let f = read_facts(&graphs.join(repo).join("graph-out").join("graph.json"), hand)?;
    let pairs = code_pairs(&f);
    let guesses = f.guesses.iter().map(|(a, b)| (f.names[*a as usize].clone(), f.names[*b as usize].clone())).collect();
    let (mut code, mut unread) = (Vec::new(), Vec::new());
    for (name, quiet) in f.names.into_iter().zip(f.unread) {
        if quiet { unread.push(name) } else { code.push(name) }
    }
    Ok(FilePairs { code, unread, pairs, guesses })
}

/// 파일 사이(같은 파일 안은 빼고) 확인된 선 — 줄은 선을 적은 파일이 보내는 파일일 때만.
fn code_pairs(f: &Facts) -> Vec<CodePair> {
    f.links
        .iter()
        .filter(|l| l.fa != l.fb)
        .map(|l| (f.names[l.fa as usize].clone(), f.names[l.fb as usize].clone(), l.line.filter(|_| l.src == l.fa)))
        .collect()
}

/// 코드에서 두 끝이 확인된 HTTP 부름. kept = 흐름에 남는 읽는 파일, unread = 읽지 않는 파일(서버의 설정 글이 여기 있다).
pub fn wires_of(graphs: &Path, repo: &str, kept: &[String], code: &[String], unread: &[String]) -> Vec<crate::routes::Wire> {
    let root = graph_root(graphs, repo);
    if root.is_empty() {
        return Vec::new();
    }
    let all: Vec<String> = code.iter().chain(unread).cloned().collect();
    crate::routes::wires(Path::new(&root), kept, &all)
}

/// memo = 지난번에 만들 때 남긴 것(서버가 저장소마다 들고 있다) — 비어 있어도 결과는 같다.
pub fn build(graphs: &Path, repo: &str, conf: &Value, key: Value, memo: &mut links::Memo) -> Result<Value, String> {
    let started = std::time::Instant::now();
    let early = wire_early(conf, Some(memo));
    let gpath = graphs.join(repo).join("graph-out").join("graph.json");
    let facts = read_facts(&gpath, by_hand(conf))?;
    build_from(facts, parts::of_file(conf, &gpath)?, graphs, repo, conf, key, started, memo, early)
}

/// 돌고 있는 HTTP 잇기 — 넣은 것과 결과를 받는 손잡이
type Wiring = (Arc<links::Asked>, std::thread::JoinHandle<Vec<crate::routes::Wire>>);

/// HTTP 부름 잇기는 파일 글을 따로 다시 읽는 일이라 다른 스레드에서 돌린다
fn wire(asked: Arc<links::Asked>) -> Wiring {
    let of = asked.clone();
    (asked, std::thread::spawn(move || crate::routes::wires(Path::new(&of.0), &of.1, &of.2)))
}

/// 지난번에 넣은 것으로 그래프를 푸는 동안 잇기를 먼저 돌려 둔다. 파일 글은 늘 새로 읽으니 낡은 결과가 남지 않고,
/// 그래프를 푼 뒤 넣을 것이 달라졌으면 버리고 다시 돌린다.
fn wire_early(conf: &Value, memo: Option<&links::Memo>) -> Option<Wiring> {
    let memo = memo.filter(|m| m.wired.is_none() && crate::index::truthy(&conf["flow"]["derive"]["routes"]))?;
    memo.asked.clone().map(wire)
}

/// 지도를 미리 만든다 — watch 가 손에 든 그래프로, graph.json 을 쓰는 동안 함께. 열쇠(_stamp)는 비워 두고 ahead_done 이 채운다.
/// memo = 서버가 저장소마다 들고 있는 것(없으면 빈 것) — 있으면 도장이 그대로인 파일 글은 다시 읽지 않는다(결과는 같다).
pub fn build_ahead(graphs: &Path, repo: &str, conf: &Value, graph: &Value, memo: Option<&mut links::Memo>) -> Result<Value, String> {
    let started = std::time::Instant::now();
    crate::build::lap("map:start");
    let early = wire_early(conf, memo.as_deref());
    let split = parts::of_value(conf, graph)?;
    let graph = Graph::deserialize(graph).map_err(|e| kof("그래프 풀기: {}", &[&e]))?;
    crate::build::lap("map:deser");
    let facts = facts(graph, by_hand(conf));
    crate::build::lap("map:facts");
    match memo {
        Some(memo) => build_from(facts, split, graphs, repo, conf, Value::Null, started, memo, early),
        None => build_from(facts, split, graphs, repo, conf, Value::Null, started, &mut links::Memo::default(), early),
    }
}

/// build_ahead 와 같다 — 그래프를 글 덩어리로 쥔 것(`textgraph::TextGraph`)에서. 덩어리를 여러 실이 나눠 읽고(글을 빌려 쓴다) 이어서는 같은 길이다.
pub fn build_ahead_text(graphs: &Path, repo: &str, conf: &Value, text: &crate::textgraph::TextGraph, memo: Option<&mut links::Memo>) -> Result<Value, String> {
    let started = std::time::Instant::now();
    crate::build::lap("map:start");
    let early = wire_early(conf, memo.as_deref());
    let kept = |key: &str| text.value(key).filter(|v| !v.is_null()).cloned();
    let graph = Graph {
        nodes: text.par_map("nodes", |b| serde_json::from_slice::<Vec<GNode>>(b).map_err(|e| e.to_string())).map_err(|e| kof("그래프 풀기: {}", &[&e]))?,
        links: text.par_map("links", |b| serde_json::from_slice::<Vec<GLink>>(b).map_err(|e| e.to_string())).map_err(|e| kof("그래프 풀기: {}", &[&e]))?,
        built_at_commit: kept("built_at_commit"),
        index_notes: kept("index_notes"),
        read_gaps: kept("read_gaps"),
    };
    crate::build::lap("map:deser");
    let facts = facts(graph, by_hand(conf));
    crate::build::lap("map:facts");
    let split = parts::of_text(conf, text)?;
    match memo {
        Some(memo) => build_from(facts, split, graphs, repo, conf, Value::Null, started, memo, early),
        None => build_from(facts, split, graphs, repo, conf, Value::Null, started, &mut links::Memo::default(), early),
    }
}

/// 미리 만든 지도의 열쇠 — graph_file(아직 임시 이름이어도 된다)의 도장과 규칙으로. 서버의 Maps::get 이 쓰는 열쇠와 같다.
pub fn ahead_stamp(graph_file: &Path, graphs: &Path, repo: &str, conf: &Value) -> Option<Value> {
    stamp_of(graph_file, graphs, repo, conf, &rules_hash(conf))
}

/// 미리 만든 지도에 열쇠를 채워 캐시(code-map.rs.json)에 쓴다 — graph.json 을 바꿔 달기 전에(graph_file = 아직 임시 이름, 이름 바꾸기는 도장을 그대로 둔다).
/// 지도 서버는 바뀐 도장을 보면 이 캐시를 읽기만 한다(같은 규칙 파일이면 열쇠가 같다).
pub fn ahead_done(mut data: Value, graphs: &Path, repo: &str, conf: &Value, graph_file: &Path) -> Result<(), String> {
    data["_stamp"] = stamp_of(graph_file, graphs, repo, conf, &rules_hash(conf)).ok_or_else(|| kof("{}: 도장을 못 읽음", &[&graph_file.display()]))?;
    let cache = graphs.join(repo).join(crate::maps::CACHE);
    crate::maps::write_atomic(&cache, &data).map_err(|e| format!("{}: {e}", cache.display()))
}

#[allow(clippy::too_many_arguments)]
fn build_from(facts: Facts, table: Option<parts::Table>, graphs: &Path, repo: &str, conf: &Value, key: Value, started: std::time::Instant, memo: &mut links::Memo, early: Option<Wiring>) -> Result<Value, String> {
    let root = graph_root(graphs, repo);
    let commit = match &facts.commit {
        Some(v) if crate::index::truthy(v) => v.clone(),
        _ => git_short_commit(&root),
    };
    // 기준 표기는 git 을 새 프로세스로 부르는 일이라 몇 ms 가 든다 — 지도를 짓는 동안 따로 돌려 두었다가 맨 끝에 받는다(부르는 것도 결과도 같다)
    let basis_job = {
        let at = root.clone();
        std::thread::Builder::new().name("map-basis".into()).spawn(move || graph_basis(&at)).ok()
    };

    let files: Vec<String> = facts.names[..facts.files].to_vec();
    // 읽지 않는 파일은 지도의 자리(원 · 파일 수 · 찾기)에는 있고, 글을 훑어 선을 찾는 것 · 시험 판별에는 넣지 않는다.
    let read: Vec<String> = files.iter().zip(&facts.unread).filter(|(_, quiet)| !**quiet).map(|(f, _)| f.clone()).collect();
    let unread: HashSet<&str> = files.iter().zip(&facts.unread).filter(|(_, quiet)| **quiet).map(|(f, _)| f.as_str()).collect();
    let symbols: HashMap<String, i64> = files.iter().cloned().zip(facts.symbols.iter().copied()).filter(|(_, n)| *n != 0).collect();
    crate::build::lap("map:files");

    // HTTP 잇기는 여기서(또는 그래프를 풀기 전에) 시작해 나머지 지도를 짓는 동안 끝낸다(결과는 같다)
    let wiring = (!root.is_empty() && crate::index::truthy(&conf["flow"]["derive"]["routes"]) && memo.wired.is_none()).then(|| {
        // 흐름에서 뺀 파일(시험 · 도구 스크립트 …)은 부르는 쪽도 받는 쪽도 아니다
        let skip = rules::Skip::of(&conf["flow"]);
        let kept: Vec<String> = read.iter().filter(|f| !skip.hit(f)).cloned().collect();
        let asked = Arc::new((root.clone(), kept, files.clone()));
        memo.asked = Some(asked.clone());
        match early {
            Some(running) if running.0 == asked => running,
            _ => wire(asked),
        }
    });

    crate::build::lap("map:wired");
    let default_layer = conf["default_layer"].as_str();
    let classify = |rel: &str| rules::classify(&conf["rules"], default_layer, rel);
    let n_rules = arr(&conf["rules"]).len();

    let layer_ids: Vec<&str> = arr(&conf["layers"]).iter().map(|l| s(&l["id"])).collect();
    let mut modules: IndexMap<(String, String), Module> = IndexMap::new();
    let mut tool_files: HashMap<String, i64> = HashMap::new();
    let mut mod_of_file: IndexMap<String, (String, String)> = IndexMap::new();
    let mut fallback = Vec::new();
    // 파일 번호 → 모듈 번호(modules 차례), 도구 파일은 None
    let mut mod_ix: Vec<Option<usize>> = vec![None; files.len()];
    for (i, path) in files.iter().enumerate() {
        let c = classify(path);
        if let Some(tool) = c.tool {
            *tool_files.entry(tool).or_default() += 1;
            continue;
        }
        if c.index == n_rules {
            fallback.push(path.clone());
        }
        let layer = c.layer.unwrap_or_default();
        let entry = modules.entry((layer.clone(), c.key.clone()));
        mod_ix[i] = Some(entry.index());
        let m = entry.or_insert_with(|| Module { label: c.label.clone(), prefixes: BTreeSet::new(), files: Vec::new(), symbols: 0 });
        if !c.prefix.is_empty() {
            m.prefixes.insert(c.prefix);
        }
        m.files.push(path.clone());
        m.symbols += facts.symbols[i];
        mod_of_file.insert(path.clone(), (layer, c.key));
    }

    crate::build::lap("map:classified");
    type ModKey = (String, String);
    let mut code_pairs = code_pairs(&facts);
    let split = table.map(|t| parts::Split::new(&conf["flow"], &t, &mut code_pairs));
    // 모듈 번호 쌍으로 센 뒤 이름으로 — (선을 적은 파일 번호, 줄)
    let mut raw_ix: IndexMap<(usize, usize), i64> = IndexMap::new();
    let mut place: HashMap<(usize, usize), Vec<(u32, i64)>> = HashMap::new();
    let mut any_seen: HashSet<(u32, Option<i64>, usize, usize)> = HashSet::new();
    let layer_of = |m: usize| modules.get_index(m).map(|((l, _), _)| l);
    for l in &facts.links {
        let (Some(a), Some(b)) = (mod_ix[l.fa as usize], mod_ix[l.fb as usize]) else { continue };
        if l.any && !any_seen.insert((l.src, l.line, a, b)) {
            continue; // 같은 줄의 다른 후보가 이미 이 원 쌍을 셌다
        }
        if layer_of(a) != layer_of(b) {
            *raw_ix.entry((a, b)).or_default() += 1;
            if let Some(n) = l.line.filter(|n| *n != 0) {
                place.entry((a, b)).or_default().push((l.src, n));
            }
        }
    }
    let mod_key = |m: usize| modules.get_index(m).map(|(k, _)| k.clone()).unwrap_or_default();
    let raw: IndexMap<(ModKey, ModKey), i64> = raw_ix.iter().map(|((a, b), w)| ((mod_key(*a), mod_key(*b)), *w)).collect();
    let mut degree: HashMap<ModKey, i64> = HashMap::new();
    for ((a, b), w) in &raw {
        *degree.entry(a.clone()).or_default() += w;
        *degree.entry(b.clone()).or_default() += w;
    }

    crate::build::lap("map:pairs");
    let mut nodes: Vec<Value> = Vec::new();
    for layer in &layer_ids {
        let mine: Vec<(&String, &Module)> = modules.iter().filter(|((l, _), _)| l == layer).map(|((_, k), m)| (k, m)).collect();
        let deg = |k: &str| degree.get(&(layer.to_string(), k.to_string())).copied().unwrap_or(0);
        let sym_total = mine.iter().map(|(_, m)| m.symbols).sum::<i64>();
        let sym_total = if sym_total == 0 { 1.0 } else { sym_total as f64 };
        let deg_total = mine.iter().map(|(k, _)| deg(k)).sum::<i64>();
        let deg_total = if deg_total == 0 { 1.0 } else { deg_total as f64 };
        // 순위 = 층 안 기호 수 몫 + 다른 층과 잇는 선 무게 몫
        let score = |k: &str, m: &Module| -(m.symbols as f64 / sym_total + deg(k) as f64 / deg_total);
        let mut ranked: Vec<(&String, &Module)> = mine.iter().filter(|(k, _)| !k.is_empty()).copied().collect();
        ranked.sort_by(|(ka, ma), (kb, mb)| {
            score(ka, ma).partial_cmp(&score(kb, mb)).unwrap_or(std::cmp::Ordering::Equal).then_with(|| mb.files.len().cmp(&ma.files.len())).then_with(|| ka.cmp(kb))
        });
        for (k, m) in ranked {
            nodes.push(node_view(&node_id(layer, k), layer, &m.label, m, &symbols));
        }
        if let Some(m) = modules.get(&(layer.to_string(), String::new())) {
            nodes.push(node_view(&node_id(layer, ""), layer, ETC_LABEL, m, &symbols));
        }
    }

    crate::build::lap("map:nodes");
    let mut weights: IndexMap<(String, String), i64> = IndexMap::new();
    let mut evidence: HashMap<(String, String), Vec<(u32, i64)>> = HashMap::new();
    for ((a, b), w) in &raw_ix {
        let (ka, kb) = (mod_key(*a), mod_key(*b));
        let key = (node_id(&ka.0, &ka.1), node_id(&kb.0, &kb.1));
        *weights.entry(key.clone()).or_default() += w;
        evidence.entry(key).or_default().extend(place.get(&(*a, *b)).into_iter().flatten().copied());
    }
    let code: Vec<Value> = weights.iter().map(|((a, b), w)| code_edge(a, b, *w, evidence.get(&(a.clone(), b.clone())).map_or(&[], Vec::as_slice), &facts.names)).collect();
    let mut files_of: IndexMap<String, Vec<String>> = IndexMap::new();
    for (path, (layer, key)) in &mod_of_file {
        files_of.entry(node_id(layer, key)).or_default().push(path.clone());
    }

    let has_root = !root.is_empty();

    let fconf = &conf["flow"];
    let has_flow = has_root && crate::index::truthy(fconf);
    let skip = rules::Skip::of(fconf);
    let flow_hit = |rel: &str| -> Option<(String, String, String)> {
        if skip.hit(rel) {
            return None;
        }
        let c = rules::classify(&fconf["rules"], None, rel);
        let layer = c.layer.filter(|l| !l.is_empty())?;
        if c.skip || c.tool.is_some() {
            return None;
        }
        Some((format!("{FLOW_ID}{layer}:{}", c.key), c.label, c.prefix))
    };
    // 흐름에서 뺀 파일(skip_re)이 앉는 '흐름 밖' 원 — 규칙에 aside 칸이 있을 때만(자동 초안이 쓴다). 틀이 없으면 나머지 전부
    let asides: Vec<(&Value, Option<Regex>)> = arr(&fconf["aside"]).iter().filter_map(|a| match a["re"].as_str().filter(|x| !x.is_empty()) {
        Some(text) => rules::pattern(text).ok().map(|r| (a, Some(r))),
        None => Some((a, None)),
    }).collect();
    let last_stage = arr(&fconf["stages"]).last().map(|st| s(&st["id"]));
    let flow_aside = |rel: &str| -> Option<(String, String, String)> {
        if !skip.hit(rel) {
            return None;
        }
        let (a, _) = asides.iter().find(|(_, re)| re.as_ref().is_none_or(|r| r.is_match(rel)))?;
        let c = rules::classify(&fconf["rules"], None, rel);
        if c.skip || c.tool.is_some() {
            return None; // 규칙이 따로 감춘 것은 그대로
        }
        Some((format!("{FLOW_ID}{}:{}", last_stage?, s(&a["node"])), s(&a["label"]).to_string(), s(&a["why"]).to_string()))
    };
    let flow_also = |rel: &str| -> Vec<(String, String)> {
        let segs: Vec<&str> = rel.split('/').filter(|x| !x.is_empty()).collect();
        let also = arr(&fconf["also"]).iter().filter(|e| rules::matches_any(e, &segs)).map(|e| (format!("{FLOW_ID}{}", s(&e["node"])), s(&e["label"]).to_string()));
        also.chain(split.iter().flat_map(|x| x.circles(rel))).collect()
    };
    let mut flow = Value::Null;
    let mut flow_stats: Option<Map<String, Value>> = None;
    let (mut flow_files, mut flow_primary) = (IndexMap::new(), HashMap::new());
    let mut aside = Vec::new();
    if has_flow {
        // 코드에서 두 끝이 다 확인된 HTTP 부름(규칙에 derive.routes 를 켠 경우) — 흐름이 그 선을 그리기 직전에 받는다
        let held = memo.wired.clone();
        let wired = move || -> Vec<links::Site> {
            if !crate::index::truthy(&fconf["derive"]["routes"]) {
                return Vec::new();
            }
            let found = match wiring {
                Some((_, running)) => running.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
                None => held.unwrap_or_default(),
            };
            found.into_iter().map(|w| (w.file, w.line.max(0) as usize, w.text, w.to, w.to_line.max(0) as usize)).collect()
        };
        let doubles: HashSet<(&str, &str, i64)> = facts.links.iter().filter(|l| l.stand_in).map(|l| (facts.names[l.fa as usize].as_str(), facts.names[l.fb as usize].as_str(), l.line.unwrap_or(0))).collect();
        let built = links::build_flow(&root, fconf, &files, &unread, &flow_hit, &flow_aside, &flow_also, &code_pairs, &doubles, split.as_ref(), wired, memo);
        flow = built.contract;
        flow_files = built.files_of;
        flow_primary = built.primary;
        flow_stats = Some(built.stats);
        aside = built.aside;
    }
    crate::build::lap("map:flow");
    let (mut places, mut place_stats) = (Value::Null, Value::Null);
    if has_root && crate::index::truthy(&conf["places"]) {
        let matcher = |pattern: &str, rel: &str| rules::match_(pattern, &rel.split('/').filter(|x| !x.is_empty()).collect::<Vec<_>>()).is_some();
        (places, place_stats) = links::build_places(&root, &files, &conf["places"], &matcher, &flow_files, &files_of);
    }
    let flow_code = if flow.is_null() { json!([]) } else { flow_dependencies(&code_pairs, split.as_ref(), &flow_primary) };
    if let Some(fs) = flow_stats.as_mut() {
        let (tests, alone, stats) = flow_tests(&read, &code_pairs, split.as_ref(), &flow_primary);
        flow["tests"] = tests;
        flow["tests_alone"] = alone;
        fs.insert("tests".into(), stats);
        // 자동 초안의 단계 이름 · 설명은 지금 지도에서 센다(아래 river_view 가 이 이름을 쓴다)
        crate::draft::describe(fconf, &mut flow, &flow_files);
        let places_ref = (!places.is_null()).then_some(&places);
        // 저장소의 규칙 파일은 띠를 적지 않는다 — 원이 도는 상자에서 센다
        let mut told = Value::Null;
        if conf["places"]["from_project"] == true {
            told = json!({"stages": fconf["stages"], "lanes": fconf["lanes"]});
            let mut found = crate::runtime::bands(&flow, &places);
            for lane in told["lanes"].as_array_mut().into_iter().flatten() {
                lane["bands"] = found.remove(s(&lane["id"])).unwrap_or(json!([]));
                lane["exit"] = json!([]);
            }
        }
        let (bands, band_errors) = links::lane_bands(if told.is_null() { fconf } else { &told }, places_ref);
        if let Some(lanes) = flow["lanes"].as_array_mut() {
            for lane in lanes.iter_mut() {
                let got = bands.get(s(&lane["id"])).cloned().unwrap_or(json!({"bands": [], "exit": []}));
                for (k, v) in got.as_object().into_iter().flatten() {
                    lane[k] = v.clone();
                }
            }
        }
        if !told.is_null() {
            let mut away = crate::runtime::strays(&flow, &places);
            for lane in flow["lanes"].as_array_mut().into_iter().flatten() {
                if let Some(own) = away.remove(s(&lane["id"])) {
                    lane["away"] = json!(own);
                }
            }
        }
        fs.insert("band_errors".into(), json!(band_errors));
        fs.insert("band_mismatch".into(), json!(links::band_mismatch(&flow, places_ref)));
    }

    crate::build::lap("map:flowtests");
    let layers: Vec<Value> = arr(&conf["layers"]).iter().map(|l| json!({"id": l["id"], "label": l["label"], "desc": l.get("desc").cloned().unwrap_or(json!(""))})).collect();
    let outputs: Vec<Value> = arr(&conf["outputs"])
        .iter()
        .map(|o| {
            let mut v = json!({"id": o["id"], "label": o["label"], "desc": o.get("desc").cloned().unwrap_or(json!("")), "after": o.get("after").cloned().unwrap_or(Value::Null)});
            if crate::index::truthy(&o["stage"]) {
                v["stage"] = o["stage"].clone(); // 흐름 안 자리(단계 id | end)
            }
            v
        })
        .collect();
    let outputs = match places.get_mut("results").map(Value::take) {
        Some(Value::Array(results)) => results,
        _ => outputs,
    };
    if let Some(p) = places.as_object_mut() {
        p.remove("results");
    }
    let tools: Vec<Value> = arr(&conf["tools"]).iter().map(|t| json!({"id": t["id"], "label": t["label"], "files": tool_files.get(s(&t["id"])).copied().unwrap_or(0)})).collect();
    let mut all_code = code.clone();
    all_code.sort_by(|x, y| (-weight(x), s(&x["source"]), s(&x["target"])).cmp(&(-weight(y), s(&y["source"]), s(&y["target"]))));
    let edges = prune(&code);
    let mut out = Map::new();
    out.insert("repo".into(), json!(repo));
    out.insert("built_at".into(), json!(now_text()));
    out.insert("graph_commit".into(), commit);
    let basis = basis_job.and_then(|job| job.join().ok()).unwrap_or_else(|| graph_basis(&root));
    out.insert("graph_basis".into(), json!(basis));
    // 새 띄우기(daemon)가 올린 규칙에만 있는 표시 — 옛 graph.json 에도 이 칸이 있어 무조건 싣지 않는다
    if let Some(notes) = facts.notes.filter(|_| conf["show_index_notes"] == true) {
        out.insert("index_notes".into(), notes);
    }
    if let Some(gaps) = facts.gaps.filter(|_| conf["show_index_notes"] == true) {
        out.insert("read_gaps".into(), gaps);
    }
    out.insert("layers".into(), json!(layers));
    out.insert("groups".into(), conf.get("groups").cloned().unwrap_or(json!([])));
    out.insert("outputs".into(), json!(outputs));
    out.insert("loop".into(), conf.get("loop").cloned().unwrap_or(Value::Null));
    out.insert("tools".into(), json!(tools));
    out.insert("nodes".into(), json!(nodes));
    out.insert("edges".into(), json!(edges));
    out.insert("flow".into(), flow);
    out.insert("places".into(), places);
    out.insert("_stamp".into(), key);
    out.insert("_files".into(), files_table(&files_of, &symbols));
    out.insert("_edges_all".into(), json!(all_code));
    out.insert("_flow_files".into(), files_table(&flow_files, &symbols));
    out.insert("_flow_code".into(), flow_code);
    // `code-lanes map check` 가 긋지 않은 까닭을 말한다 — (부른 파일, 줄, 시험용 구현의 파일)
    let doubles: Vec<Value> = facts.links.iter().filter(|l| l.stand_in).map(|l| json!([facts.names[l.src as usize], l.line, facts.names[l.fb as usize]])).collect();
    if !doubles.is_empty() {
        out.insert("_stand_ins".into(), json!(doubles));
    }
    // 찾기(code-lanes find · /api/files)가 보는 표지. 그런 것이 있을 때만 — '_' 칸은 /api/map 답에 나가지 않는다
    let mut quiet: Vec<&str> = unread.into_iter().collect();
    quiet.sort_unstable();
    if !quiet.is_empty() {
        out.insert("_unread".into(), json!(quiet));
    }
    if !aside.is_empty() {
        out.insert("_aside".into(), json!(aside));
    }
    if let Some(split) = &split {
        out.insert("_parts".into(), split.json());
        out.insert("_parts_missing".into(), json!(split.missing));
        out.insert("_parts_idle".into(), json!(split.idle));
        out.insert("_parts_unsure".into(), split.unsure());
    }
    crate::build::lap("map:assembled");
    let seconds = (started.elapsed().as_secs_f64() * 100.0).round() / 100.0;
    out.insert(
        "_stats".into(),
        json!({"files": files.len(), "fallback": fallback, "edges_all": weights.len(),
            "flow": flow_stats.map_or(Value::Null, Value::Object), "places": place_stats, "seconds": seconds}),
    );
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_keeps_heavy_ends_and_sorts() {
        let e = |a: &str, b: &str, w: i64| json!({"source": a, "target": b, "weight": w});
        let code = vec![e("a", "b", 1), e("a", "c", 5), e("a", "d", 2), e("a", "e", 3), e("f", "e", 9)];
        let kept: Vec<(String, String)> = prune(&code).iter().map(|x| (s(&x["source"]).to_string(), s(&x["target"]).to_string())).collect();
        let want = [("f", "e"), ("a", "c"), ("a", "e"), ("a", "d"), ("a", "b")];
        assert_eq!(kept, want.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>());
        assert_eq!(node_id("x", ""), "x:etc");
        let names = ["f".to_string(), "e".to_string()];
        assert_eq!(code_edge("a", "b", 2, &[(0, 3), (1, 9), (0, 3)], &names)["evidence"], json!([{"file": "e", "line": 9}, {"file": "f", "line": 3}]));
    }

    /// 읽지 않는 파일의 원(refgraph::UNREAD)은 지도와 찾기에 자리만 잡는다 — 시험 판별 · 기호 수 · 흐름 오류에 들지 않는다.
    #[test]
    fn unread_files_are_placed_but_never_count_as_tests_or_symbols() {
        let dir = std::env::temp_dir().join(format!("code-lanes-unread-map-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let out = dir.join("r/graph-out");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join(".graph_root"), dir.to_str().unwrap()).unwrap();
        let code = ["a/x.py", "tests/test_x.py"].map(String::from);
        let quiet = ["Makefile", "docs/guide.md", "docs/img/logo.png", "tests/test_data.csv"].map(String::from);
        let mut nodes = crate::refgraph::file_nodes(&code);
        nodes.extend(crate::refgraph::unread_nodes(&quiet));
        let graph = json!({"nodes": nodes, "built_at_commit": "c",
            "links": [{"source": "tests/test_x.py", "target": "a/x.py", "relation": "calls", "confidence": "EXTRACTED", "source_file": "tests/test_x.py", "source_location": "L1"}]});
        std::fs::write(out.join("graph.json"), graph.to_string()).unwrap();
        let got = file_pairs(&dir, "r").unwrap();
        assert_eq!((got.code.as_slice(), got.unread.as_slice()), (&code[..], &quiet[..]));

        let conf = json!({"default_layer": "app", "layers": [{"id": "app", "label": "앱"}], "rules": [],
            "flow": {"stages": [{"id": "s1", "label": "s"}], "lanes": [], "edges": [], "rules": [
                {"match": ["a/", "tests/"], "stage": "s1", "node": "a", "label": "a"}, {"match": "docs/", "layer": "s1", "module": "docs", "label": "docs", "split": "dir"}]}});
        let map = build(&dir, "r", &conf, Value::Null, &mut Default::default()).unwrap();
        assert_eq!(map["_stats"]["flow"]["tests"]["files"], 1, "test_x.py 만 시험 파일");
        assert_eq!(map["flow"]["tests_alone"], json!([]));
        let docs = arr(&map["flow"]["nodes"]).iter().find(|n| n["id"] == "flow:s1:docs").unwrap();
        assert_eq!((docs["files"].as_i64(), docs["alone"].as_str().is_some_and(|w| !w.is_empty())), (Some(2), true), "{docs}");
        // split 규칙의 하위 원은 읽지 않는 파일만으로는 생기지 않는다 — 윗원(docs)에 앉는다
        assert!(!arr(&map["flow"]["nodes"]).iter().any(|n| n["id"] == "flow:s1:docs/img"), "{}", map["flow"]["nodes"]);
        assert!(!map["_stats"]["flow"]["errors"].to_string().contains("flow:s1:docs"), "{}", map["_stats"]["flow"]["errors"]);
        assert!(arr(&map["_flow_files"]["flow:s1:a"]).iter().any(|r| r[0] == "tests/test_data.csv" && r[1] == 0), "{}", map["_flow_files"]);

        let body = crate::xref::load_graph(&out.join("graph.json")).unwrap();
        let index = body.graph().unwrap();
        let x = crate::xref::build(&index, &conf, dir.to_str(), &|_, _| None);
        assert!(x.files.iter().any(|f| f == "Makefile"), "뿌리의 점 없는 파일도 찾기 목록에: {:?}", x.files);
        for (f, test) in x.files.iter().zip(&x.test_file) {
            assert_eq!(*test != 0, f == "tests/test_x.py", "{f}");
        }
        assert_eq!(x.quiet.len(), quiet.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 서버가 저장소마다 들고 있는 Memo 로 미리 만든 지도는 빈 Memo 로 만든 지도와 같다 — 파일 글(import · export 줄)이 달라진 뒤에도.
    #[test]
    fn ahead_map_with_held_memo_equals_a_fresh_build() {
        let dir = std::env::temp_dir().join(format!("code-lanes-held-memo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let out = dir.join("g/r/graph-out");
        std::fs::create_dir_all(&out).unwrap();
        let root = dir.join("src");
        for (rel, text) in [("a/x.ts", "import { y } from '../b/y';
export const x = y;
"), ("b/y.ts", "export const y = 1;
")] {
            std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
            std::fs::write(root.join(rel), text).unwrap();
        }
        std::fs::write(out.join(".graph_root"), root.to_str().unwrap()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(80)); // 막 쓴 파일은 기억하지 않는다(links::FRESH_NS) — 지나야 기억이 실제로 쓰인다
        let files = ["a/x.ts", "b/y.ts"].map(String::from);
        let graph = json!({"nodes": crate::refgraph::file_nodes(&files), "built_at_commit": "c",
            "links": [{"source": "a/x.ts", "target": "b/y.ts", "relation": "imports", "confidence": "EXTRACTED", "source_file": "a/x.ts", "source_location": "L1"}]});
        let conf = json!({"default_layer": "app", "layers": [{"id": "app", "label": "앱"}], "rules": [],
            "flow": {"stages": [{"id": "s1", "label": "s"}, {"id": "s2", "label": "t"}], "lanes": [], "edges": [],
                "rules": [{"match": "a/", "stage": "s1", "node": "a", "label": "a"}, {"match": "b/", "stage": "s2", "node": "b", "label": "b"}],
                "derive": {"lanes": {"inherit_from": "s1"}}}});
        let graphs = dir.join("g");
        let build = |memo: Option<&mut links::Memo>| {
            let mut m = build_ahead(&graphs, "r", &conf, &graph, memo).unwrap();
            m["_stats"]["seconds"] = json!(0);
            m["built_at"] = json!("");
            m
        };
        let mut memo = links::Memo::default();
        let first = build(Some(&mut memo));
        assert_eq!(first, build(None));
        let derived = |m: &Value| arr(&m["flow"]["edges"]).iter().any(|e| e["source"] == "flow:s1:a" && e["target"] == "flow:s2:b");
        assert!(derived(&first), "{}", first["flow"]["edges"]);
        // 같은 도장이면 기억한 것을 쓴다 — 결과는 같다
        assert_eq!(build(Some(&mut memo)), first);
        // import 줄이 타입만 가져오는 줄로 바뀌면 그 부름은 다음 단계로 데이터를 넘기지 않아 선이 사라진다 — 기억이 낡은 글을 쓰면 선이 남는다
        std::fs::write(root.join("a/x.ts"), "import type { Y } from '../b/y';
export const x = 1;
").unwrap();
        let second = build(Some(&mut memo));
        assert_eq!(second, build(None));
        assert!(!derived(&second), "{}", second["flow"]["edges"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 지난번 파일 목록으로 먼저 돌린 HTTP 잇기는 낡은 선을 남기지 않는다 — 글이 바뀌어도, 파일이 늘어도 빈 Memo 로 만든 지도와 같다.
    #[test]
    fn early_wiring_never_keeps_a_stale_line() {
        let dir = std::env::temp_dir().join(format!("code-lanes-early-wire-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let out = dir.join("g/r/graph-out");
        std::fs::create_dir_all(&out).unwrap();
        let root = dir.join("src");
        let write = |rel: &str, text: &str| {
            std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
            std::fs::write(root.join(rel), text).unwrap();
        };
        write("web/a.js", "import axios from 'axios';\nexport const f = () => axios.get('/api/things');\n");
        write("server/app.js", "const express = require('express');\nconst app = express();\napp.get('/api/things', (req, res) => res.send(1));\n");
        std::fs::write(out.join(".graph_root"), root.to_str().unwrap()).unwrap();
        let graph = |files: &[&str]| json!({"nodes": crate::refgraph::file_nodes(&files.iter().map(|f| f.to_string()).collect::<Vec<_>>()), "built_at_commit": "c", "links": []});
        let conf = json!({"default_layer": "app", "layers": [{"id": "app", "label": "앱"}], "rules": [],
            "flow": {"stages": [{"id": "s1", "label": "s"}, {"id": "s2", "label": "t"}], "lanes": [], "edges": [],
                "rules": [{"match": "web/", "stage": "s1", "node": "web", "label": "web"}, {"match": "server/", "stage": "s2", "node": "server", "label": "server"}],
                "derive": {"routes": true}}});
        let graphs = dir.join("g");
        let build = |graph: &Value, memo: Option<&mut links::Memo>| {
            let mut m = build_ahead(&graphs, "r", &conf, graph, memo).unwrap();
            m["_stats"]["seconds"] = json!(0);
            m["built_at"] = json!("");
            m
        };
        let drawn = |m: &Value| arr(&m["flow"]["edges"]).iter().any(|e| e["source"] == "flow:s1:web" && e["target"] == "flow:s2:server");
        let mut memo = links::Memo::default();
        let two = graph(&["server/app.js", "web/a.js"]);
        let first = build(&two, Some(&mut memo));
        assert!(drawn(&first), "{}", first["flow"]["edges"]);
        assert_eq!(build(&two, Some(&mut memo)), first);
        write("web/a.js", "import axios from 'axios';\nexport const f = () => axios.get('/api/other');\n");
        let changed = build(&two, Some(&mut memo));
        assert_eq!(changed, build(&two, None));
        assert!(!drawn(&changed), "{}", changed["flow"]["edges"]);
        write("web/b.js", "import axios from 'axios';\nexport const g = () => axios.get('/api/things');\n");
        let three = graph(&["server/app.js", "web/a.js", "web/b.js"]);
        let added = build(&three, Some(&mut memo));
        assert_eq!(added, build(&three, None));
        assert!(drawn(&added), "{}", added["flow"]["edges"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn definition_list_nodes_do_not_change_the_map() {
        // build 가 정의 목록으로 더한 원(_origin defs)은 찾기 이름일 뿐 — 지도(기호 수 · 원 차례 · 대표 파일)는 그대로
        let conf = json!({"default_layer": "app", "layers": [{"id": "app", "label": "앱"}],
            "rules": [{"match": "a/", "layer": "app", "module": "a", "split": "file"}, {"match": "b/", "layer": "app", "module": "b"}]});
        let files: Vec<String> = ["a/x.py", "a/y.py", "b/z.py"].map(String::from).to_vec();
        let mut g = json!({"nodes": crate::refgraph::file_nodes(&files), "links": [], "built_at_commit": "c"});
        g["nodes"].as_array_mut().unwrap().push(json!({"id": "b/z.py#run", "label": "run()", "source_file": "b/z.py", "file_type": "code"}));
        g["links"] = json!([{"source": "a/x.py", "target": "b/z.py#run", "relation": "calls", "confidence": "EXTRACTED", "source_file": "a/x.py", "source_location": "L3"}]);
        let dir = std::env::temp_dir().join(format!("code-lanes-defs-map-{}", std::process::id()));
        let map = |g: &Value| {
            let mut m = build_ahead(&dir, "r", &conf, g, None).unwrap();
            m["_stats"]["seconds"] = json!(0);
            m["built_at"] = json!(""); // 만든 때(초까지)는 견주지 않는다 — 두 번 만드는 사이에 초가 바뀌면 같은 지도가 다르다고 깨졌다
            m
        };
        let before = map(&g);
        // 글 덩어리로 쥔 그래프에서 만든 지도도 같다
        let mut from_text = build_ahead_text(&dir, "r", &conf, &crate::textgraph::TextGraph::from_value(&g).unwrap(), None).unwrap();
        from_text["_stats"]["seconds"] = json!(0);
        from_text["built_at"] = json!("");
        assert_eq!(from_text, before);
        let have: std::collections::HashSet<&str> = files.iter().map(String::as_str).collect();
        // 나열 전용 정의(몸 없는 선언 · 표시한 const)도 찾기 이름일 뿐 — 지도는 그대로
        let tsv = "a/y.py\t1\tfunction\tf\t\tpython\na/y.py\t4\tfunction\tg\t\tpython\nb/z.py\t2\tfunction\trun\t\tpython\na/y.py\t6\tproto\tdecl\t\tpython\t6\na/y.py\t8\tconst\tlocal_fn\t\tpython\t9\tlisted\n";
        let got = crate::refgraph::add_defs(&mut g, &have, tsv, true);
        assert_eq!((got.matched, got.added), (1, 2));
        assert_eq!(g["nodes"].as_array().unwrap().iter().filter(|n| n["_listed"].is_string()).count(), 2);
        assert_eq!(map(&g), before);
        // 표시가 없으면 a/y.py 가 기호 많은 파일이 되어 지도가 달라진다(이 시험이 그 차이를 본다는 확인)
        for n in g["nodes"].as_array_mut().unwrap() {
            n.as_object_mut().unwrap().remove("_origin");
        }
        assert_ne!(map(&g), before);
    }
}
