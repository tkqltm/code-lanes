//! 저장소마다 지도 — 자기 캐시(<캐시 폴더>/<저장소>/code-map.rs.json)를 쓰고, 그래프 · 규칙이 바뀌면 다시 만든다.

use crate::i18n::{self, trf};
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

/// 그리는 저장소 — set_repos 를 부르지 않았으면(시험) 일반 이름 둘. 바뀔 때마다 새 조각을 남겨 두고 바꿔 단다
/// (받아 간 쪽의 조각은 프로세스가 끝날 때까지 그대로다). 이 자물쇠는 잎이다 — 쥔 채 다른 것을 잡지 않는다.
static REPO_LIST: RwLock<&'static [&'static str]> = RwLock::new(&DEFAULT_REPOS);
/// 처음 그리는 저장소 둘 — 시험은 이 이름으로 옛 방식의 화면 둘을 만든다(목록을 바꾸는 시험도 늘 이 둘은 남긴다).
pub const DEFAULT_REPOS: [&str; 2] = ["sample-a", "sample-b"];

/// 이름 하나를 한 번만 남긴다 — 같은 이름을 뺐다가 다시 더해도 새로 새지 않게.
fn intern(name: &str) -> &'static str {
    static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = names.get(name) {
        return known;
    }
    let kept: &'static str = Box::leak(name.into());
    names.insert(kept);
    kept
}

/// 목록을 통째로 바꾼다 — 그리는 저장소 = 규칙 파일의 열쇠('_' 로 시작하는 것은 빼고) 차례.
pub fn set_repos(rules: &Value) {
    let names: Vec<&'static str> = rules.as_object().into_iter().flat_map(|m| m.keys()).filter(|k| !k.starts_with('_')).map(|k| intern(k)).collect();
    *REPO_LIST.write().unwrap_or_else(|e| e.into_inner()) = Box::leak(names.into_boxed_slice());
}

/// 목록 끝에 더한다(이미 있으면 그대로). 돌려주는 것 = 목록에 든 이름.
pub fn add_repo(name: &str) -> &'static str {
    let name = intern(name);
    let mut list = REPO_LIST.write().unwrap_or_else(|e| e.into_inner());
    if !list.contains(&name) {
        let next: Vec<&'static str> = list.iter().copied().chain([name]).collect();
        *list = Box::leak(next.into_boxed_slice());
    }
    name
}

/// 목록에서 뺀다. 없었으면 false.
pub fn remove_repo(name: &str) -> bool {
    let mut list = REPO_LIST.write().unwrap_or_else(|e| e.into_inner());
    if !list.contains(&name) {
        return false;
    }
    let next: Vec<&'static str> = list.iter().copied().filter(|r| *r != name).collect();
    *list = Box::leak(next.into_boxed_slice());
    true
}

pub fn repos() -> &'static [&'static str] {
    *REPO_LIST.read().unwrap_or_else(|e| e.into_inner())
}
const FLOW_ID: &str = "flow:";

pub struct Loaded {
    /// 캐시 열쇠(mapbuild::stamp)
    pub stamp: Value,
    pub payload: Value,
    /// /api/map 본문 — '_' 로 시작하지 않는 칸만(build_map.public). 처음 달라고 할 때 만든다(`body()`):
    /// 고친 뒤 반영에서는 지도를 올리는 시각에 이 본문(지도 전체 복사 + 글로 쓰기)을 얹지 않는다 — 화면이 안 물으면 만들 일이 없다.
    body: std::sync::OnceLock<Vec<u8>>,
    // 자리 찾기 표
    pub node_ids: HashSet<String>,
    /// 흐름 원 id — 지도에 flow 가 없으면 None(규칙으로만 정한다).
    pub flow_ids: Option<HashSet<String>>,
    pub fnodes: HashMap<String, Value>,
    /// 단계 id → (번호, 이름)
    pub stages: HashMap<String, (usize, String)>,
    pub tools: HashMap<String, String>,
    pub mods: HashMap<String, String>,
    /// 읽개가 읽지 않고 올린 파일(payload `_unread`)의 집합 — 처음 물을 때 한 번 만든다(answer::unread_of)
    pub unread: std::sync::OnceLock<HashSet<String>>,
    /// 파일 → 지도 자리(answer::place) — 같은 지도 · 같은 규칙이면 파일마다 한 번만 정한다
    pub places: PlaceMemo,
}

impl Loaded {
    /// /api/map 본문(글자 그대로 — `payload` 에서 '_' 로 시작하는 칸을 뺀 것). 처음 부를 때 한 번 만든다.
    pub fn body(&self) -> &[u8] {
        self.body.get_or_init(|| public(&self.payload).to_string().into_bytes())
    }
}

/// 기억해 둘 파일 수의 윗선 — 넘으면 비우고 다시 쌓는다(큰 저장소에서 메모리가 끝없이 늘지 않게)
const PLACES_MAX: usize = 20_000;

/// 파일 → 지도 자리를 규칙(Conf::uid)이 같은 동안만 기억한다. 규칙이 바뀌면 비운다.
#[derive(Default)]
pub struct PlaceMemo(Mutex<(u64, HashMap<String, Option<String>>)>);

impl PlaceMemo {
    /// rel 의 자리 — 이 규칙(uid)으로 이미 정했으면 그것, 아니면 make() 로 정해 기억한다
    pub fn get_or(&self, uid: u64, rel: &str, make: impl FnOnce() -> Option<String>) -> Option<String> {
        {
            let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if held.0 != uid {
                *held = (uid, HashMap::new());
            }
            if let Some(known) = held.1.get(rel) {
                return known.clone();
            }
        }
        // 정하는 동안은 자물쇠를 놓는다 — 다른 물음이 기다리지 않게(같은 값이 두 번 정해져도 같다)
        let made = make();
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if held.0 == uid {
            if held.1.len() >= PLACES_MAX {
                held.1.clear();
            }
            held.1.insert(rel.to_string(), made.clone());
        }
        made
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// 미리 만든 지도(열쇠 없음)를 기억할 꼴로 — 열쇠는 put_ahead 가 채운다.
pub fn loaded_ahead(payload: Value) -> Loaded {
    load(payload, Value::Null)
}

fn load(payload: Value, stamp: Value) -> Loaded {
    let labels = |path: &[&str]| list(&payload, path).iter().map(|n| (text(&n["id"]), text(&n["label"]))).collect::<HashMap<_, _>>();
    let fnodes: HashMap<String, Value> = list(&payload, &["flow", "nodes"]).iter().map(|n| (text(&n["id"]), n.clone())).collect();
    Loaded {
        stamp,
        body: std::sync::OnceLock::new(),
        node_ids: list(&payload, &["nodes"]).iter().map(|n| text(&n["id"])).collect(),
        flow_ids: payload["flow"].is_object().then(|| fnodes.keys().cloned().collect()),
        stages: list(&payload, &["flow", "stages"]).iter().enumerate().map(|(i, st)| (text(&st["id"]), (i + 1, text(&st["label"])))).collect(),
        tools: labels(&["tools"]),
        mods: labels(&["nodes"]),
        unread: std::sync::OnceLock::new(),
        places: PlaceMemo::default(),
        fnodes,
        payload,
    }
}

/// 한 저장소의 (규칙, 규칙 해시)
type Rule = Arc<(Value, String)>;

/// 자물쇠 차례: rules · building 표(Arc 를 꺼내고 바로 놓는다) → 저장소 짓기 자물쇠 → memo · failed(짧게).
pub struct Maps {
    graphs: PathBuf,
    rules: RwLock<HashMap<String, Rule>>,
    memo: Mutex<HashMap<String, Arc<Loaded>>>,
    /// 저장소 → 만들기가 실패한 열쇠(같은 그래프로는 다시 만들지 않는다)
    failed: Mutex<HashMap<String, Value>>,
    /// 저장소마다 자물쇠 — 그 안에 지난번 만들 때 남긴 것(파일 도장이 그대로인 파일은 다시 읽지 않는다)
    building: Mutex<HashMap<String, Arc<Mutex<crate::links::Memo>>>>,
    /// 지도를 새로 짓고 나면 놓인 힙을 운영체제에 돌려준다
    trim: bool,
}

fn public(payload: &Value) -> Value {
    let kept: Map<String, Value> =
        payload.as_object().into_iter().flatten().filter(|(k, _)| !k.starts_with('_')).map(|(k, v)| (k.clone(), v.clone())).collect();
    Value::Object(kept)
}

impl Maps {
    /// 지금 목록(repos)에 있고 layers 에 규칙이 있는 저장소를 그린다. 그 뒤의 더하기 · 바꾸기는 put_rules · forget.
    pub fn new(graphs: PathBuf, layers: Value) -> Maps {
        let maps = Maps { graphs, rules: RwLock::default(), memo: Mutex::default(), failed: Mutex::default(), building: Mutex::default(), trim: false };
        for (repo, conf) in repos().iter().filter_map(|r| layers.get(r).map(|conf| (r, conf))) {
            maps.put_rules(repo, conf.clone());
        }
        maps
    }

    fn rule(&self, repo: &str) -> Option<Rule> {
        self.rules.read().unwrap_or_else(|e| e.into_inner()).get(repo).cloned()
    }

    /// 저장소 규칙을 넣거나 바꾼다. 규칙 글이 달라졌으면 기억해 둔 지도를 버리고 true.
    pub fn put_rules(&self, repo: &str, conf: Value) -> bool {
        let hash = crate::mapbuild::rules_hash(&conf);
        {
            let mut rules = self.rules.write().unwrap_or_else(|e| e.into_inner());
            if rules.get(repo).is_some_and(|r| r.1 == hash) {
                return false;
            }
            rules.insert(repo.to_string(), Arc::new((conf, hash)));
        }
        self.memo.lock().unwrap_or_else(|e| e.into_inner()).remove(repo);
        self.failed.lock().unwrap_or_else(|e| e.into_inner()).remove(repo);
        true
    }

    /// 지금 올라간 규칙과 그 해시 — 없으면 None.
    pub fn rule_now(&self, repo: &str) -> Option<Arc<(Value, String)>> {
        self.rule(repo)
    }

    /// 미리 만든 지도(graph.json 을 쓰는 동안 메모리의 그래프로 만든 것)를 기억에 올린다 — stamp = 그 graph.json 의 열쇠.
    /// get 이 도장을 견주므로 그 사이 규칙이나 그래프가 바뀌었으면 쓰이지 않고 새로 만든다.
    /// 돌려주는 것 = (올린 지도, 밀려난 앞 지도). 앞 지도는 큰 나무라 버리는 데 수 ms 가 드는데 여기서 버리면 graph.json 의 이름을 바꾸기 전이라 보이는 시간에 얹힌다 —
    /// 부른 쪽이 이름을 바꾼 뒤에 버린다.
    pub fn put_ahead(&self, repo: &str, mut loaded: Loaded, stamp: Value) -> (Arc<Loaded>, Option<Arc<Loaded>>) {
        loaded.payload["_stamp"] = stamp.clone();
        loaded.stamp = stamp;
        let loaded = Arc::new(loaded);
        let old = self.memo.lock().unwrap_or_else(|e| e.into_inner()).insert(repo.to_string(), loaded.clone());
        (loaded, old)
    }

    /// 지도 캐시 파일(code-map.rs.json)의 자리
    pub fn cache_file(&self, repo: &str) -> PathBuf {
        self.graphs.join(repo).join(CACHE)
    }

    /// 저장소를 잊는다 — 규칙 · 기억한 지도 · 짓기 자물쇠. 옛 자물쇠를 쥔 쪽(감시 실)은 새로 띄워야 한다.
    pub fn forget(&self, repo: &str) {
        self.rules.write().unwrap_or_else(|e| e.into_inner()).remove(repo);
        self.memo.lock().unwrap_or_else(|e| e.into_inner()).remove(repo);
        self.failed.lock().unwrap_or_else(|e| e.into_inner()).remove(repo);
        self.building.lock().unwrap_or_else(|e| e.into_inner()).remove(repo);
    }

    /// 그 저장소의 짓기 자물쇠(없으면 만든다 — 규칙이 아직 없어도). 같은 저장소는 늘 같은 것.
    pub fn build_lock(&self, repo: &str) -> Arc<Mutex<crate::links::Memo>> {
        self.building.lock().unwrap_or_else(|e| e.into_inner()).entry(repo.to_string()).or_default().clone()
    }

    /// 짓기 자물쇠를 쥐고 f 를 돌린다. 재진입은 안 된다 — 안에서 같은 저장소의 get 을 부르면 멈춘다.
    pub fn with_build_lock<T>(&self, repo: &str, f: impl FnOnce(&mut crate::links::Memo) -> T) -> T {
        let lock = self.build_lock(repo);
        let mut memo = lock.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut memo)
    }

    /// 지금 그래프 · 규칙의 캐시 열쇠. 그래프가 없으면 None.
    #[cfg(test)]
    pub fn stamp(&self, repo: &str) -> Option<Value> {
        let rule = self.rule(repo)?;
        crate::mapbuild::stamp(&self.graphs, repo, &rule.0, &rule.1)
    }

    /// 지도 — 열쇠가 그대로면 기억한 것, 캐시 파일(code-map.rs.json)이 맞으면 그것, 아니면 다시 만들어 캐시에 쓴다.
    pub fn get(&self, repo: &str) -> Option<Arc<Loaded>> {
        // 도장과 짓기가 같은 규칙을 본다(도중에 규칙이 바뀌면 도장이 어긋나 다음 get 이 다시 만든다)
        let rule = self.rule(repo)?;
        let stamp = crate::mapbuild::stamp(&self.graphs, repo, &rule.0, &rule.1)?;
        let remembered = |stamp: &Value| self.memo.lock().unwrap_or_else(|e| e.into_inner()).get(repo).filter(|m| &m.stamp == stamp).cloned();
        if let Some(found) = remembered(&stamp) {
            return Some(found);
        }
        // 한 저장소를 만드는 동안 다른 저장소는 기다리지 않게 — 저장소마다 자물쇠
        let built = std::cell::Cell::new(false);
        let found = self.with_build_lock(repo, |memo| {
            // 자물쇠를 기다리는 사이 graph.json 이 바뀌어 미리 만든 지도가 올라왔을 수 있다 — 기다리기 전에 읽은 도장으로 견주면 새 지도를 못 알아보고
            // (옛 도장을 붙여) 이미 있는 지도를 100ms 넘게 다시 만든다. 자물쇠 안에서 도장을 새로 읽는다.
            let stamp = crate::mapbuild::stamp(&self.graphs, repo, &rule.0, &rule.1)?;
            if let Some(found) = remembered(&stamp) {
                crate::build::lap("get:late");
                return Some(found);
            }
            let cache = self.graphs.join(repo).join(CACHE);
            let cached: Option<Value> = std::fs::read(&cache).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).filter(|p: &Value| p["_stamp"] == stamp);
            let payload = match cached {
                Some(p) => p,
                None => {
                    if self.failed.lock().unwrap_or_else(|e| e.into_inner()).get(repo) == Some(&stamp) {
                        return None;
                    }
                    let clock = std::time::Instant::now();
                    built.set(true);
                    match crate::mapbuild::build(&self.graphs, repo, &rule.0, stamp.clone(), memo) {
                        Ok(p) => {
                            if let Err(why) = write_atomic(&cache, &p) {
                                eprintln!("{}", trf("code-lanesd: {} 쓰기 실패: {}", &[&cache.display(), &why]));
                            }
                            eprintln!("{}", trf("code-lanesd: {} 지도 다시 만듦 {}초", &[&repo, &format_args!("{:.1}", clock.elapsed().as_secs_f64())]));
                            p
                        }
                        Err(why) => {
                            eprintln!("{}", trf("code-lanesd: {} 지도 만들기 실패: {}", &[&repo, &i18n::show(&why)]));
                            self.failed.lock().unwrap_or_else(|e| e.into_inner()).insert(repo.to_string(), stamp.clone());
                            return None;
                        }
                    }
                }
            };
            let loaded = Arc::new(load(payload, stamp.clone()));
            self.memo.lock().unwrap_or_else(|e| e.into_inner()).insert(repo.to_string(), loaded.clone());
            Some(loaded)
        });
        // 짓기 자물쇠를 놓은 뒤에 돌려준다 — 돌려주는 동안 같은 저장소의 다른 물음이 기다리지 않게
        if self.trim && built.get() {
            crate::build::trim_heap();
        }
        found
    }
}

/// Rust 지도 캐시 이름 — 파이썬 캐시(code-map.json)와 달라야 두 서버가 서로 다시 만들지 않는다.
pub const CACHE: &str = "code-map.rs.json";

/// 임시 파일에 쓰고 바꿔 단다(읽는 쪽이 반쯤 쓴 파일을 보지 않게).
pub fn write_atomic(path: &Path, data: &Value) -> std::io::Result<()> {
    let tmp = tmp_beside(path);
    std::fs::write(&tmp, data.to_string()).and_then(|_| std::fs::rename(&tmp, path)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp); // 이름이 매번 달라 남기면 쌓인다
    })
}

/// 임시 파일 이름의 `<pid>-<차례>` — 한 프로세스(데몬)가 여러 프로젝트를 함께 읽어도 겹치지 않게.
fn unique() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    format!("{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
}

static SCRATCH_DIR: OnceLock<PathBuf> = OnceLock::new();

/// 읽개와 주고받는 임시 파일의 바탕 이름 `<폴더>/code-lanes-<tag>-<pid>-<차례>`. 곁 파일은 with_extension 으로 만들므로 점이 없다.
/// 폴더는 set_scratch_dir 로 정한 곳, 안 정했으면 임시 폴더(TMPDIR).
pub fn scratch(tag: &str) -> PathBuf {
    SCRATCH_DIR.get().cloned().unwrap_or_else(std::env::temp_dir).join(format!("code-lanes-{tag}-{}", unique()))
}

/// scratch 의 폴더를 나만 보는 곳(0700)으로 정한다 — 프로세스에서 한 번, 새 띄우기(daemon)만 부른다.
pub fn set_scratch_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    SCRATCH_DIR.set(dir.to_path_buf()).map_err(|_| std::io::Error::new(std::io::ErrorKind::AlreadyExists, i18n::tr("임시 폴더는 한 번만 정한다")))
}

/// 대상과 같은 폴더의 `<파일 이름>.tmp<pid>-<차례>` — 같은 파일계라야 이름 바꾸기로 바꿔 달 수 있다.
pub fn tmp_beside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".tmp{}", unique()));
    path.with_file_name(name)
}

fn list<'a>(v: &'a Value, path: &[&str]) -> &'a [Value] {
    path.iter().try_fold(v, |at, key| at.get(key)).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn touches(edge: &Value, nid: &str) -> bool {
    edge["source"] == nid || edge["target"] == nid
}

/// [[파일, 기호 수], …] → [{path, symbols}, …]
fn files_of(table: &Value, nid: &str) -> Value {
    list(table, &[nid]).iter().map(|row| json!({"path": row[0], "symbols": row[1]})).collect()
}

/// 원 하나 자세히. 모르는 원이면 None.
pub fn node_view(payload: &Value, nid: &str) -> Option<Value> {
    let boxes: Vec<&Value> = list(payload, &["places", "attach"]).iter().filter(|a| a["source"] == nid).collect();
    let flow = nid.starts_with(FLOW_ID);
    let nodes = if flow { list(payload, &["flow", "nodes"]) } else { list(payload, &["nodes"]) };
    let mut view = nodes.iter().find(|n| n["id"] == nid)?.as_object()?.clone();
    if flow {
        view.insert("all_files".into(), files_of(&payload["_flow_files"], nid));
        view.insert("edges".into(), list(payload, &["flow", "edges"]).iter().filter(|e| touches(e, nid)).cloned().collect());
        view.insert("code".into(), list(payload, &["_flow_code"]).iter().filter(|e| touches(e, nid)).cloned().collect());
        view.insert("items".into(), Value::Null);
    } else {
        let all = list(payload, &["_edges_all"]);
        let edges = if all.is_empty() { list(payload, &["edges"]) } else { all };
        view.insert("all_files".into(), files_of(&payload["_files"], nid));
        view.insert("edges".into(), edges.iter().filter(|e| touches(e, nid)).cloned().collect());
        view.insert("items".into(), Value::Null);
    }
    view.insert("boxes".into(), json!(boxes));
    Some(Value::Object(view))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 파일의 자리는 같은 규칙인 동안 한 번만 정하고, 규칙이 바뀌면(번호가 달라지면) 다시 정한다 — 못 찾은 파일(None)도 기억한다
    #[test]
    fn places_are_decided_once_per_rule_and_again_when_the_rule_changes() {
        let memo = PlaceMemo::default();
        let made = std::cell::Cell::new(0);
        let ask = |uid: u64, rel: &str, place: Option<&str>| {
            memo.get_or(uid, rel, || {
                made.set(made.get() + 1);
                place.map(String::from)
            })
        };
        assert_eq!(ask(1, "a.py", Some("s/a")), Some("s/a".into()));
        assert_eq!(ask(1, "a.py", Some("다른 값이 나오면 기억을 안 쓴 것")), Some("s/a".into()));
        assert_eq!(ask(1, "none.py", None), None);
        assert_eq!(ask(1, "none.py", Some("x")), None, "자리가 없다는 것도 기억한다");
        assert_eq!(made.get(), 2);
        assert_eq!(ask(2, "a.py", Some("s/b")), Some("s/b".into()), "규칙 번호가 달라지면 다시 정한다");
        assert_eq!(ask(2, "a.py", Some("x")), Some("s/b".into()));
        assert_eq!(made.get(), 3);
        // 윗선을 넘으면 비우고 다시 쌓는다 — 답은 그대로
        for i in 0..PLACES_MAX + 5 {
            assert_eq!(ask(2, &format!("f{i}.py"), Some("p")), Some("p".into()));
        }
        assert!(memo.0.lock().unwrap().1.len() <= PLACES_MAX);
        assert_eq!(ask(2, "a.py", Some("s/c")), Some("s/c".into()));
    }

    #[test]
    fn scratch_unique_across_threads() {
        let made: Vec<PathBuf> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8).map(|_| s.spawn(|| (0..200).map(|_| scratch("t3")).collect::<Vec<_>>())).collect();
            hs.into_iter().flat_map(|h| h.join().expect("실")).collect()
        });
        assert_eq!(made.iter().collect::<HashSet<_>>().len(), 1600);
        // 곁 파일은 with_extension 으로 만들므로 바탕 이름에 점이 있으면 겹친다
        let tmp = std::env::temp_dir();
        assert!(made.iter().all(|p| p.parent() == Some(tmp.as_path()) && p.file_name().is_some_and(|n| !n.to_string_lossy().contains('.'))));
    }

    #[test]
    fn put_rules_changed_hash_drops_memo() {
        let dir = std::env::temp_dir().join(format!("code-lanes-t2-memo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let out = dir.join("t2-memo").join("graph-out");
        std::fs::create_dir_all(&out).expect("폴더");
        let nodes = crate::refgraph::file_nodes(&["a/x.py", "b/y.py"].map(String::from));
        std::fs::write(out.join("graph.json"), json!({"nodes": nodes, "links": [], "built_at_commit": "c"}).to_string()).expect("그래프");
        let conf = |label: &str| json!({"default_layer": "app", "layers": [{"id": "app", "label": label}], "rules": [{"match": "a/", "layer": "app", "module": "a"}]});
        let maps = Maps::new(dir.clone(), json!({}));
        assert!(maps.get("t2-memo").is_none(), "규칙이 없는 이름");
        // 규칙이 아직 없어도 짓기 자물쇠는 받을 수 있고, 뒤에 규칙을 바꿔도 같은 자물쇠다
        let lock = maps.build_lock("t2-memo");
        assert!(maps.put_rules("t2-memo", conf("앱")));
        let first = maps.get("t2-memo").expect("지도");
        assert!(!maps.put_rules("t2-memo", conf("앱")), "같은 규칙");
        assert!(Arc::ptr_eq(&maps.get("t2-memo").expect("지도"), &first));
        assert!(maps.put_rules("t2-memo", conf("새 이름표")));
        let second = maps.get("t2-memo").expect("다시 만든 지도");
        assert!(!Arc::ptr_eq(&second, &first));
        assert!(String::from_utf8_lossy(second.body()).contains("새 이름표"));
        assert!(Arc::ptr_eq(&maps.build_lock("t2-memo"), &lock));
        assert_eq!(maps.with_build_lock("t2-memo", |_| 7), 7);
        maps.forget("t2-memo");
        assert!(maps.get("t2-memo").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cache_from_another_program_is_rebuilt() {
        let dir = std::env::temp_dir().join(format!("code-lanes-cache-program-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let out = dir.join("p").join("graph-out");
        std::fs::create_dir_all(&out).expect("폴더");
        let nodes = crate::refgraph::file_nodes(&["a/x.py"].map(String::from));
        std::fs::write(out.join("graph.json"), json!({"nodes": nodes, "links": [], "built_at_commit": "c"}).to_string()).expect("그래프");
        let conf = json!({"default_layer": "app", "layers": [{"id": "app", "label": "지금 이름"}], "rules": [{"match": "a/", "layer": "app", "module": "a"}]});
        let get = || {
            let maps = Maps::new(dir.clone(), json!({}));
            maps.put_rules("p", conf.clone());
            String::from_utf8_lossy(maps.get("p").expect("지도").body()).into_owned()
        };
        get();
        // 캐시 파일의 이름표를 바꿔 둔다 — 같은 판이 남긴 캐시는 그대로 낸다
        let cache = dir.join("p").join(CACHE);
        let tampered = std::fs::read_to_string(&cache).expect("캐시").replace("지금 이름", "옛 이름");
        std::fs::write(&cache, &tampered).expect("캐시");
        assert!(get().contains("옛 이름"));
        // 판 표지가 없는(옛 판이 남긴) 캐시는 다시 짓는다
        let mut old: Value = serde_json::from_str(&tampered).expect("json");
        old["_stamp"].as_object_mut().expect("열쇠").remove("program");
        std::fs::write(&cache, old.to_string()).expect("캐시");
        let body = get();
        assert!(body.contains("지금 이름") && !body.contains("옛 이름"), "{body}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn node_view_joins_files_edges_and_boxes() {
        let payload = json!({
            "nodes": [{"id": "a", "label": "A"}],
            "edges": [{"source": "a", "target": "b"}],
            "_edges_all": [{"source": "a", "target": "b"}, {"source": "c", "target": "a"}, {"source": "c", "target": "d"}],
            "_files": {"a": [["x.py", 3]]},
            "places": {"attach": [{"source": "a", "box": 1}, {"source": "z"}]},
            "flow": {"nodes": [{"id": "flow:f"}], "edges": [{"source": "flow:f", "target": "flow:g"}]},
            "_flow_files": {"flow:f": [["y.py", 1]]}, "_flow_code": [{"source": "flow:g", "target": "flow:f"}]
        });
        let a = node_view(&payload, "a").expect("a");
        assert_eq!(a["all_files"], json!([{"path": "x.py", "symbols": 3}]));
        assert_eq!((a["edges"].as_array().map(Vec::len), &a["boxes"], &a["items"]), (Some(2), &json!([{"source": "a", "box": 1}]), &Value::Null));
        let f = node_view(&payload, "flow:f").expect("flow");
        assert_eq!((&f["all_files"][0]["path"], f["code"].as_array().map(Vec::len), &f["items"]), (&json!("y.py"), Some(1), &Value::Null));
        assert!(node_view(&payload, "nope").is_none() && node_view(&payload, "flow:nope").is_none());
        assert_eq!(public(&payload).as_object().map(|m| m.len()), Some(4));
    }
}
