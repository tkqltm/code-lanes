//! 실시간 — 작업 사건 파일(events.jsonl)을 따라 읽어 사건을 만들고 저장소 화면마다 보낸다.
//! /api/trace/recent · stream(SSE) · agents · tests 가 이것을 본다.

use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::maps::repos;
pub const KEEP: usize = 2000; // 기억하는 최근 사건 수(전체 · 저장소마다)
const AGENTS: usize = 1000; // 기억하는 하위 에이전트 이름표 수
const RUNS: usize = 5; // 저장소마다 기억하는 시험 실행 요약 수
const HOLD: usize = 200; // 세션의 지금 차례에서 저장소가 정해질 때까지 붙잡아 두는 저장소 없는 사건 수
const SESSIONS: usize = 1000; // 차례를 기억하는 세션 수
pub const POLL: Duration = Duration::from_millis(200);
const KINDS: [&str; 8] = ["prompt", "read", "search", "edit", "run", "agent", "done", "test"];
const ID_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_.:-";
const WHAT_MAX: usize = 80;
const SEEN: usize = 256; // 같은 파일인지 볼 때 견주는 읽은 끝자리 앞 글
const HEAD: &[u8] = b"{\"t\":"; // 훅 줄의 머리(첫 칸이 t)

/// 사람이 붙인 한 줄 설명 — 글이 아니면 None, 제어 글자는 띄어쓰기로, limit 글자까지.
pub fn one_line(value: &Value, limit: usize) -> Option<String> {
    let text = value.as_str()?;
    let clean: String = text.chars().take(limit * 4).map(|c| if c >= ' ' && c != '\u{7f}' { c } else { ' ' }).collect();
    let joined: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(limit).collect();
    (!joined.is_empty()).then_some(joined)
}

pub fn safe_id(value: &Value, limit: usize) -> Option<String> {
    let text: String = value.as_str()?.chars().filter(|c| ID_CHARS.contains(*c)).take(limit).collect();
    (!text.is_empty()).then_some(text)
}

fn opt(v: Option<String>) -> Value {
    v.map_or(Value::Null, Value::String)
}

/// posixpath.normpath(절대 경로만 씀).
fn normpath(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if !path.starts_with('/') && matches!(parts.last(), None | Some(&"..")) {
                    parts.push("..");
                } else {
                    parts.pop();
                }
            }
            other => parts.push(other),
        }
    }
    let lead = if path.starts_with("//") && !path.starts_with("///") { "//" } else if path.starts_with('/') { "/" } else { "" };
    let body = parts.join("/");
    if lead.is_empty() && body.is_empty() { ".".into() } else { format!("{lead}{body}") }
}

/// 폴더에 .git 이 없으면 Err(()). 있으면 그 저장소 이름(.git 폴더 = 폴더 이름, .git 파일 = gitdir 의 저장소, 모르면 None).
fn git_repo(folder: &str, cache: &mut HashMap<String, Option<String>>) -> Result<Option<String>, ()> {
    if let Some(found) = cache.get(folder) {
        return Ok(found.clone());
    }
    static GITDIR: OnceLock<Option<Regex>> = OnceLock::new();
    let dot = format!("{folder}/.git");
    let meta = std::fs::metadata(&dot).map_err(|_| ())?;
    let repo = if meta.is_dir() {
        Some(folder.rsplit('/').next().unwrap_or("").to_string())
    } else if meta.is_file() {
        let text: String = std::fs::read(&dot).map(|raw| String::from_utf8_lossy(&raw).chars().take(4096).collect()).unwrap_or_default();
        GITDIR.get_or_init(|| Regex::new(r"/([^/\s]+)/\.git/worktrees/").ok()).as_ref().and_then(|re| re.captures(&text)).map(|m| m[1].to_string())
    } else {
        return Err(());
    };
    cache.insert(folder.to_string(), repo.clone());
    Ok(repo)
}

/// 절대 경로 → (저장소, 저장소 기준 경로). 모르는 곳이면 (None, None), 저장소 뿌리 자체면 (저장소, None).
pub fn resolve(path: &str, base: &str, cache: &mut HashMap<String, Option<String>>) -> (Option<String>, Option<String>) {
    let root = base.trim_end_matches('/');
    let path = normpath(path);
    let Some(rest) = path.strip_prefix(&format!("{root}/")) else { return (None, None) };
    let parts: Vec<&str> = rest.split('/').collect();
    let tail = |depth: usize| Some(parts[depth..].join("/")).filter(|r| !r.is_empty());
    for depth in (1..=parts.len()).rev() {
        if let Ok(repo) = git_repo(&format!("{root}/{}", parts[..depth].join("/")), cache) {
            return match repo.filter(|r| repos().contains(&r.as_str())) {
                Some(repo) => (Some(repo), tail(depth)),
                None => (None, None),
            };
        }
    }
    if repos().contains(&parts[0]) {
        return (Some(parts[0].to_string()), tail(1));
    }
    (None, None)
}

fn hash(line: &[u8]) -> u64 {
    let mut h = DefaultHasher::new();
    line.hash(&mut h);
    h.finish()
}

/// 사건 파일 하나를 따라 읽는다. 훅이 앞 절반을 잘라 파일을 바꾸면 마지막으로 읽은 줄 뒤부터 잇는다.
pub struct Tail {
    path: String,
    ino: Option<u64>,
    offset: u64,
    partial: Vec<u8>,
    last: Option<Vec<u8>>,
    mtime: Option<i128>,
    seen: Vec<u8>,
    recent: VecDeque<u64>,
    recent_set: HashSet<u64>,
}

impl Tail {
    pub fn new(path: &str) -> Tail {
        Tail { path: path.into(), ino: None, offset: 0, partial: Vec::new(), last: None, mtime: None, seen: Vec::new(), recent: VecDeque::new(), recent_set: HashSet::new() }
    }

    fn remember(&mut self, lines: &[Vec<u8>]) {
        for x in lines {
            let h = hash(x);
            if self.recent_set.insert(h) {
                self.recent.push_back(h);
                if self.recent.len() > 4 * KEEP {
                    if let Some(old) = self.recent.pop_front() {
                        self.recent_set.remove(&old);
                    }
                }
            }
        }
    }

    /// 새 줄들(처음 열 때는 마지막 KEEP 줄까지).
    pub fn poll(&mut self) -> Vec<Vec<u8>> {
        let Ok(st) = std::fs::metadata(&self.path) else { return Vec::new() };
        let mtime = st.mtime() as i128 * 1_000_000_000 + st.mtime_nsec() as i128;
        let mut same = self.ino == Some(st.ino()) && st.size() >= self.offset;
        let (mut chunk, mut fresh, mut first) = (Vec::new(), false, false);
        if same && (st.size() > self.offset || Some(mtime) != self.mtime) {
            // 읽은 끝자리 앞 글이 그대로면 같은 파일 — 그 뒤만
            let mut data = Vec::new();
            let at = self.offset - self.seen.len() as u64;
            let read = std::fs::File::open(&self.path).and_then(|mut f| f.seek(SeekFrom::Start(at)).and_then(|_| f.read_to_end(&mut data)));
            if read.is_err() {
                return Vec::new();
            }
            if data.starts_with(&self.seen) {
                chunk = data[self.seen.len()..].to_vec();
                self.offset += chunk.len() as u64;
                let mut joined = std::mem::take(&mut self.seen);
                joined.extend_from_slice(&chunk);
                self.seen = joined[joined.len().saturating_sub(SEEN)..].to_vec();
            } else {
                same = false;
            }
        } else if same {
            return Vec::new();
        }
        if !same {
            let Ok(data) = std::fs::read(&self.path) else { return Vec::new() };
            let mut start = 0;
            if let Some(last) = &self.last {
                let mut mark = last.clone();
                mark.push(b'\n');
                if data.starts_with(&mark) {
                    start = mark.len();
                } else {
                    let mut needle = vec![b'\n'];
                    needle.extend_from_slice(&mark);
                    start = data.windows(needle.len()).position(|w| w == needle.as_slice()).map_or(0, |at| at + 1 + mark.len());
                }
            }
            first = self.ino.is_none();
            fresh = start == 0 && !first; // 이어 읽을 자리를 못 찾음 — 앞에서부터, 이미 낸 줄은 빼고
            self.ino = Some(st.ino());
            self.offset = data.len() as u64;
            self.partial.clear();
            self.seen = data[data.len().saturating_sub(SEEN)..].to_vec();
            chunk = data[start..].to_vec();
        }
        self.mtime = Some(mtime);
        let mut all = std::mem::take(&mut self.partial);
        all.extend_from_slice(&chunk);
        let mut lines: Vec<Vec<u8>> = all.split(|b| *b == b'\n').map(<[u8]>::to_vec).collect();
        self.partial = lines.pop().unwrap_or_default();
        lines.retain(|x| !x.trim_ascii().is_empty());
        for x in lines.iter_mut() {
            // 줄 가운데서 잘린 조각이 다음 줄과 붙으면 마지막 줄 머리부터
            if let Some(at) = x.windows(HEAD.len()).rposition(|w| w == HEAD).filter(|at| *at > 0) {
                *x = x[at..].to_vec();
            }
        }
        if fresh {
            lines.retain(|x| !self.recent_set.contains(&hash(x)));
        }
        if let Some(last) = lines.last() {
            self.last = Some(last.clone());
            let copy = lines.clone();
            self.remember(&copy);
        }
        if first && lines.len() > KEEP {
            lines.drain(..lines.len() - KEEP);
        }
        lines
    }
}

#[derive(Default)]
struct Turn {
    held: Vec<Value>,
    repos: Vec<String>,
    unknown: i64,
}

/// 작업자(서버 · 세션 · 에이전트) — 화면(web/app.js wkeyOf)이 끝남을 가리는 단위
type Worker = (String, String, String);

fn worker(event: &Value) -> Worker {
    let text = |k: &str| event[k].as_str().unwrap_or("").to_string();
    (text("server"), text("session"), event["agent"].as_str().unwrap_or("main").to_string())
}

/// 다른 곳에서 끝난 작업자를 알리는 사건 — 때 · 누구만 남기고 저장소 · 경로 · 원 · 설명은 비운다. 화면은 상태만 끝내고 목록에 안 낸다.
fn away(event: &Value) -> Value {
    let mut out = event.clone();
    for k in ["tool", "repo", "path", "node", "layer", "place", "unknown_n", "what", "spawn"] {
        out[k] = Value::Null;
    }
    out["kind"] = json!("done");
    out["test"] = json!(false);
    out["flow"] = json!([]);
    out["boxes"] = json!([]);
    out["away"] = json!(true);
    out
}

/// 끝 사건 없이 이만큼 조용한 작업자는 화면이 끝난 것으로 본다(web/app.js STALE_MS 와 같은 값)
const QUIET_MS: i64 = 900_000;

fn millis(event: &Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(event["t"].as_str()?).ok().map(|t| t.timestamp_millis())
}

/// 어떤 화면들이 '하는 중'으로 보고 있는 작업자 하나
struct Open {
    who: Worker,
    screens: Vec<String>,
    /// 이 작업자의 마지막 사건 때(ms, 때가 없는 줄뿐이면 0)
    heard: i64,
}

/// 시험 실행 하나의 요약 — 열쇠 (서버, 실행 id).
type Run = ((String, Value), Map<String, Value>);

#[derive(Default)]
pub struct State {
    pub events: VecDeque<Value>,
    pub seq: u64,
    pub by_repo: HashMap<String, VecDeque<(u64, Value)>>,
    pub tests: HashMap<String, VecDeque<(u64, Value)>>,
    runs: HashMap<String, Vec<Run>>,
    test_seq: HashMap<String, u64>,
    pub rid: HashMap<String, u64>,
    turns: Vec<((String, String), Turn)>,
    /// 그 작업자의 사건을 받았고 끝은 아직 못 들은 화면(저장소)이 있는 작업자들. 오래 안 온 작업자부터 버린다
    open: Vec<Open>,
    agents: Vec<(String, Value)>,
    /// 저장소마다 지도 판 — 바뀌면 SSE 에 event: map
    pub ver: HashMap<String, u64>,
    /// 새 방식 — repo 는 등록부가 확인한 것만 달린다(올라온 목록 repos() 로 거르지 않는다)
    scoped: bool,
}

fn push_keep(q: &mut VecDeque<(u64, Value)>, item: (u64, Value)) {
    q.push_back(item);
    if q.len() > KEEP {
        q.pop_front();
    }
}

impl State {
    fn note_agent(&mut self, rec: &Value) {
        let Some(what) = one_line(&rec["what"], WHAT_MAX) else { return };
        let truthy = !matches!(&rec["spawn"], Value::Null | Value::Bool(false)) && rec["spawn"] != "" && rec["spawn"] != 0;
        let (aid, by) = if truthy {
            (safe_id(&rec["spawn"], 90), "spawn")
        } else if rec["tool"] == "SubagentStart" {
            (safe_id(&rec["agent"], 90), "type")
        } else {
            return;
        };
        let Some(aid) = aid else { return };
        if by == "type" && self.agents.iter().any(|(k, v)| *k == aid && v["by"] == "spawn") {
            return;
        }
        self.agents.retain(|(k, _)| *k != aid);
        self.agents.push((aid, json!({"name": what, "by": by})));
        if self.agents.len() > AGENTS {
            self.agents.remove(0);
        }
    }

    pub fn agent_names(&self) -> Value {
        let map: Map<String, Value> = self.agents.iter().cloned().collect();
        json!({"agents": map})
    }

    fn release(&mut self, repo: &str, event: &Value) {
        let rid = self.rid.entry(repo.into()).or_default();
        *rid += 1;
        let at = *rid;
        push_keep(self.by_repo.entry(repo.into()).or_default(), (at, event.clone()));
        self.note_open(repo, event);
    }

    /// 화면 repo 가 이 작업자를 '하는 중'으로 보게 됐는가 — 끝 사건 · 끝 알림이면 그 화면은 끝을 들은 것.
    /// 언급만 받은 화면도 '지금 작업'에 그 작업자를 세므로 끝을 알려야 한다.
    fn note_open(&mut self, repo: &str, event: &Value) {
        let who = worker(event);
        let mut open = match self.open.iter().position(|o| o.who == who) {
            Some(at) => self.open.remove(at),
            None => Open { who, screens: Vec::new(), heard: 0 },
        };
        open.screens.retain(|r| r != repo);
        if event["kind"] != "done" && event["away"] != true {
            open.screens.push(repo.into());
            open.heard = open.heard.max(millis(event).unwrap_or(0));
        }
        if !open.screens.is_empty() {
            self.open.push(open);
            if self.open.len() > SESSIONS {
                self.open.remove(0);
            }
        }
    }

    fn open_screens(&self, who: &Worker) -> Vec<String> {
        self.open.iter().find(|o| o.who == *who).map(|o| o.screens.clone()).unwrap_or_default()
    }

    /// 화면은 '그 화면이 받은 가장 새 사건'보다 QUIET_MS 넘게 조용한 작업자를 끝난 것으로 본다. 화면마다 제 사건만 가면 그 시계가
    /// 멈추므로, 다른 화면의 일로 그만큼 지난 것은 알려 준다(끝 사건 없이 끊긴 작업자). kind "quiet" — 다시 일하면 지난 길이 이어진다.
    fn tell_quiet(&mut self, event: &Value, got: &[String]) {
        let Some(now) = millis(event) else { return };
        let server = event["server"].as_str().unwrap_or("");
        let gone: Vec<(Worker, Vec<String>)> = self
            .open
            .iter()
            .filter(|o| o.who.0 == server && o.heard > 0 && now - o.heard > QUIET_MS)
            .map(|o| (o.who.clone(), o.screens.iter().filter(|r| !got.contains(r)).cloned().collect::<Vec<_>>()))
            .filter(|(_, screens)| !screens.is_empty())
            .collect();
        for ((_, session, agent), screens) in gone {
            let mut note = away(event);
            note["kind"] = json!("quiet");
            note["session"] = json!(session);
            note["agent"] = json!(agent);
            for repo in &screens {
                self.release(repo, &note);
            }
        }
    }

    /// 차례의 저장소로 정해진 사건 — 이번 차례에 만진 프로젝트의 화면에만(옛 방식 · 새 방식 같다).
    /// 서로 다른 프로젝트의 일이 서로의 화면에 섞이지 않는다.
    fn release_turn(&mut self, turn: &[String], event: &Value) {
        for repo in turn {
            self.release(repo, event);
        }
    }

    fn note_test(&mut self, repo: &str, event: &Value) {
        let runs = self.runs.entry(repo.into()).or_default();
        let key = (event["server"].as_str().unwrap_or("").to_string(), event["run"].clone());
        let at = match runs.iter().position(|(k, _)| *k == key) {
            Some(at) => at,
            None => {
                let mut run = Map::new();
                for (k, v) in [("server", &event["server"]), ("run", &event["run"]), ("host", &event["server"]), ("t0", &event["t"]), ("t1", &event["t"])] {
                    run.insert(k.into(), v.clone());
                }
                for k in ["pass", "fail", "skip"] {
                    run.insert(k.into(), json!(0));
                }
                run.insert("files".into(), json!({}));
                run.insert("now".into(), Value::Null);
                runs.push((key, run));
                if runs.len() > RUNS {
                    runs.remove(0);
                }
                runs.len() - 1
            }
        };
        let entry = runs.remove(at);
        runs.push(entry);
        let Some((_, run)) = runs.last_mut() else { return };
        run.insert("t1".into(), event["t"].clone());
        self.test_seq.insert(repo.into(), event["seq"].as_u64().unwrap_or(0));
        if event["phase"] == "start" {
            run.insert("now".into(), json!({"path": event["path"], "nodeid": event["nodeid"], "t": event["t"]}));
            return;
        }
        let k = match event["outcome"].as_str() {
            Some("passed") => Some(0),
            Some("failed") | Some("error") => Some(1),
            Some("skipped") => Some(2),
            _ => None,
        };
        if let Some(k) = k {
            let name = ["pass", "fail", "skip"][k];
            let count = run[name].as_i64().unwrap_or(0) + 1;
            run.insert(name.into(), json!(count));
            if let Value::Object(files) = &mut run["files"] {
                let slot = files.entry(event["path"].as_str().unwrap_or("").to_string()).or_insert_with(|| json!([0, 0, 0]));
                slot[k] = json!(slot[k].as_i64().unwrap_or(0) + 1);
            }
        }
        if run["now"].is_object() && run["now"]["nodeid"] == event["nodeid"] {
            run.insert("now".into(), Value::Null);
        }
    }

    pub fn test_summary(&self, repo: &str) -> Value {
        let runs: Vec<Value> = self.runs.get(repo).into_iter().flatten().rev().map(|(_, r)| Value::Object(r.clone())).collect();
        json!({"seq": self.test_seq.get(repo).copied().unwrap_or(0), "runs": runs})
    }

    /// 사건을 저장소 화면에 보낸다 — 저장소 없는 사건은 그 세션의 지금 차례가 건드린 저장소마다, 아직이면 붙잡아 둔다.
    /// 돌려주는 것 = 차례에서 단 값(unknown_n)까지 붙은 사건 — 최근 목록에도 그것을 싣는다(파이썬은 같은 dict 를 함께 쥔다).
    fn route(&mut self, mut event: Value) -> Value {
        if event["kind"] == "test" {
            // 시험 줄은 제 저장소 화면에만, 차례와 따로
            let repo = event["repo"].as_str().unwrap_or("").to_string();
            let rid = self.rid.entry(repo.clone()).or_default();
            *rid += 1;
            let at = *rid;
            push_keep(self.tests.entry(repo.clone()).or_default(), (at, event.clone()));
            self.note_test(&repo, &event);
            return event;
        }
        let key = (event["server"].as_str().unwrap_or("").to_string(), event["session"].as_str().unwrap_or("").to_string());
        let found = self.turns.iter().position(|(k, _)| *k == key);
        let mut turn = match found {
            Some(at) if event["kind"] != "prompt" => self.turns.remove(at).1,
            Some(at) => {
                self.turns.remove(at);
                Turn::default()
            }
            None => Turn::default(),
        };
        if event["place"] == "unknown" {
            turn.unknown += 1;
            event["unknown_n"] = json!(turn.unknown);
        }
        // 새 입력 = 주 대화의 앞 차례가 끝났다 — 이번 입력을 보내기 전에, 앞 차례를 보던 화면을 적어 둔다
        let who = worker(&event);
        let before = if event["kind"] == "prompt" { self.open_screens(&who) } else { Vec::new() };
        if let (Some(now), Some(open)) = (millis(&event), self.open.iter_mut().find(|o| o.who == who)) {
            open.heard = open.heard.max(now);
        }
        let done = event.clone();
        let repo = event["repo"].as_str().filter(|r| self.scoped || repos().contains(r)).map(String::from);
        if let Some(repo) = repo {
            if event["kind"] == "mention" {
                self.release(&repo, &event); // 언급은 제 저장소 화면에만, 차례의 저장소로 세지 않는다
            } else {
                if turn.repos.is_empty() {
                    turn.repos.push(repo);
                    for held in std::mem::take(&mut turn.held) {
                        self.release_turn(&turn.repos, &held);
                    }
                } else if !turn.repos.contains(&repo) {
                    turn.repos.push(repo);
                }
                self.release_turn(&turn.repos, &event);
            }
        } else if !turn.repos.is_empty() {
            self.release_turn(&turn.repos, &event);
        } else {
            turn.held.push(event);
            if turn.held.len() > HOLD {
                let cut = turn.held.len() - HOLD + 1;
                turn.held.drain(1..cut);
            }
        }
        // 그 작업자의 사건을 받았는데 이번 끝(Stop · SubagentStop · 새 입력)은 못 받는 화면 — 상태만 끝내라고 알린다.
        // 안 알리면 다른 프로젝트로 옮겨 갔거나 끝난 작업자가 그 화면에 '하는 중'으로 남는다
        let tell: Vec<String> = match done["kind"].as_str() {
            Some("done") => self.open_screens(&who), // 끝을 받은 화면은 release 가 이미 뺐다
            Some("prompt") => before.into_iter().filter(|r| !turn.repos.contains(r)).collect(),
            _ => Vec::new(),
        };
        if !tell.is_empty() {
            let note = away(&done);
            for repo in &tell {
                self.release(repo, &note);
            }
        }
        // 이번 사건을 안 받는 화면은 시계가 안 간다 — 그사이 조용해진 작업자는 대신 알린다
        if !turn.repos.is_empty() && done["kind"] != "mention" {
            self.tell_quiet(&done, &turn.repos);
        }
        self.turns.push((key, turn));
        if self.turns.len() > SESSIONS {
            self.turns.remove(0);
        }
        done
    }

    pub fn top(&self, repo: Option<&str>) -> u64 {
        repo.map_or(self.seq, |r| self.rid.get(r).copied().unwrap_or(0))
    }

    pub fn recent(&self, n: usize, repo: Option<&str>) -> Vec<Value> {
        if n == 0 {
            return Vec::new();
        }
        let take = |q: Vec<&Value>| q[q.len().saturating_sub(n)..].iter().map(|v| (*v).clone()).collect();
        match repo {
            Some(r) => take(self.by_repo.get(r).into_iter().flatten().map(|(_, e)| e).collect()),
            None => take(self.events.iter().collect()),
        }
    }

    /// after 번호 뒤의 (번호, 사건)들.
    pub fn after(&self, after: u64, repo: Option<&str>) -> Vec<(u64, Value)> {
        match repo {
            Some(r) => {
                let mut got: Vec<(u64, Value)> = self.by_repo.get(r).into_iter().flatten().filter(|(rid, _)| *rid > after).cloned().collect();
                let more: Vec<(u64, Value)> = self.tests.get(r).into_iter().flatten().filter(|(rid, _)| *rid > after).cloned().collect();
                if !more.is_empty() {
                    got.extend(more);
                    got.sort_by_key(|(rid, _)| *rid);
                }
                got
            }
            None => self.events.iter().filter(|e| e["seq"].as_u64().unwrap_or(0) > after).map(|e| (e["seq"].as_u64().unwrap_or(0), e.clone())).collect(),
        }
    }
}

/// 사건에 자리를 다는 쪽(지도 · 규칙) — main 의 App 이 한다.
pub trait Locate {
    /// (모듈 id, 층 id, 흐름 원 id 목록, 상자 id 목록)
    fn locate(&self, repo: &str, rel: &str, is_dir: bool) -> (Value, Value, Value, Value);
}

/// 새 방식의 자리 찾기 — 등록부의 뿌리로 경로를 가린다(옛 방식의 base 폴더 대신).
pub trait Roots: Send + Sync {
    /// 절대 경로 → (프로젝트 id, 뿌리 기준 경로 — 뿌리 자체면 빈 글). 어느 뿌리에도 안 들면 None.
    fn resolve(&self, path: &Path) -> Option<(String, String)>;
    /// 등록된 id 인가(내려 둔 것도)
    fn known(&self, id: &str) -> bool;
}

pub struct Trace {
    pub state: Mutex<State>,
    pub cond: Condvar,
    home: String,
    hosts: HashMap<String, String>,
    base: String,
    /// 새 방식의 자리 찾기 — 있으면 base · repos() 를 안 쓴다
    roots: Option<std::sync::Arc<dyn Roots>>,
    worktrees: Mutex<HashMap<String, Option<String>>>,
}

impl Trace {
    pub fn new(servers: &Value, base: &str) -> Trace {
        let home = servers["home"].as_str().filter(|h| !h.is_empty()).unwrap_or("local").to_string();
        let hosts = servers["hosts"].as_object().into_iter().flatten().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect();
        Trace { state: Mutex::default(), cond: Condvar::new(), home, hosts, base: base.into(), roots: None, worktrees: Mutex::default() }
    }

    /// 새 방식 — 경로를 등록부 뿌리로 가리고, 내려 둔 프로젝트의 사건도 그 화면에 단다
    pub fn with_roots(home: &str, roots: std::sync::Arc<dyn Roots>) -> Trace {
        let state = Mutex::new(State { scoped: true, ..State::default() });
        Trace { state, roots: Some(roots), ..Trace::new(&json!({ "home": home }), "") }
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn head(&self, rec: &Value) -> Map<String, Value> {
        let mut out = Map::new();
        for k in ["t", "session", "agent", "tool"] {
            out.insert(k.into(), rec[k].as_str().map_or(Value::Null, |s| json!(s)));
        }
        out.insert("kind".into(), rec["kind"].clone());
        let raw = rec["host"].as_str().unwrap_or_default();
        let server = if raw.is_empty() { self.home.clone() } else { self.hosts.get(raw).cloned().unwrap_or_else(|| raw.into()) };
        out.insert("server".into(), json!(server));
        out.insert("test".into(), json!(rec["test"] == true && rec["kind"] == "run"));
        for k in ["repo", "path", "node", "layer"] {
            out.insert(k.into(), Value::Null);
        }
        out.insert("flow".into(), json!([]));
        out.insert("boxes".into(), json!([]));
        for k in ["place", "unknown_n"] {
            out.insert(k.into(), Value::Null);
        }
        out.insert("what".into(), opt(one_line(&rec["what"], WHAT_MAX)));
        out.insert("spawn".into(), opt(safe_id(&rec["spawn"], 90)));
        out
    }

    fn located(&self, loc: &dyn Locate, head: &Map<String, Value>, repo: Option<&str>, rel: Option<&str>, is_dir: bool, kind: Option<&str>) -> Map<String, Value> {
        let mut event = head.clone();
        if let Some(kind) = kind {
            event.insert("kind".into(), json!(kind));
        }
        let Some(repo) = repo.filter(|r| self.knows(r)) else { return event };
        event.insert("repo".into(), json!(repo));
        event.insert("path".into(), rel.map_or(Value::Null, |r| json!(r)));
        if let Some(rel) = rel {
            let (node, layer, flow, boxes) = loc.locate(repo, rel, is_dir);
            for (k, v) in [("node", node), ("layer", layer), ("flow", flow), ("boxes", boxes)] {
                event.insert(k.into(), v);
            }
        }
        event
    }

    /// 화면이 있는 저장소인가 — 옛 방식은 그리는 목록, 새 방식은 등록부(내려 둔 것도)
    fn knows(&self, repo: &str) -> bool {
        self.roots.as_ref().map_or_else(|| repos().contains(&repo), |roots| roots.known(repo))
    }

    fn resolve(&self, path: &str) -> (Option<String>, Option<String>) {
        if let Some(roots) = &self.roots {
            return match roots.resolve(Path::new(path)) {
                Some((id, rel)) => (Some(id), Some(rel).filter(|r| !r.is_empty())),
                None => (None, None),
            };
        }
        let mut cache = self.worktrees.lock().unwrap_or_else(|e| e.into_inner());
        resolve(path, &self.base, &mut cache)
    }

    pub fn expand(&self, loc: &dyn Locate, line: &[u8]) -> Vec<Value> {
        let Ok(rec) = serde_json::from_slice::<Value>(line) else { return Vec::new() };
        if !rec.is_object() || !rec["kind"].as_str().is_some_and(|k| KINDS.contains(&k)) {
            return Vec::new();
        }
        let head = self.head(&rec);
        if rec["kind"] == "test" {
            return self.expand_test(loc, &rec, &head);
        }
        if self.roots.is_some() {
            return self.expand_scoped(loc, &rec, &head);
        }
        if rec["files"].is_array() || rec["mentions"].is_array() {
            return self.expand_v2(loc, &rec, &head);
        }
        let paths: Vec<&str> = rec["paths"].as_array().into_iter().flatten().filter_map(Value::as_str).take(20).collect();
        if paths.is_empty() {
            return vec![Value::Object(head)];
        }
        paths
            .into_iter()
            .map(|path| {
                let (repo, rel) = self.resolve(path);
                Value::Object(match repo {
                    Some(repo) => self.located(loc, &head, Some(&repo), rel.as_deref(), Path::new(path).is_dir(), None),
                    None => head.clone(),
                })
            })
            .collect()
    }

    fn expand_test(&self, loc: &dyn Locate, rec: &Value, head: &Map<String, Value>) -> Vec<Value> {
        let phase = rec["phase"].as_str();
        let Some(first) = rec["paths"].as_array().and_then(|p| p.first()).and_then(Value::as_str) else { return Vec::new() };
        if !matches!(phase, Some("start") | Some("end")) {
            return Vec::new();
        }
        let (repo, rel) = self.resolve(first);
        let (Some(repo), Some(rel)) = (repo, rel) else { return Vec::new() };
        let mut event = self.located(loc, head, Some(&repo), Some(&rel), false, None);
        let outcome = rec["outcome"].as_str().filter(|o| phase == Some("end") && ["passed", "failed", "error", "skipped"].contains(o));
        let duration = rec["duration"].as_f64().filter(|_| rec["duration"].is_number());
        event.insert("phase".into(), json!(phase));
        event.insert("nodeid".into(), rec["nodeid"].as_str().map_or(Value::Null, |s| json!(s.chars().take(300).collect::<String>())));
        event.insert("run".into(), opt(safe_id(&rec["run"], 40)));
        event.insert("outcome".into(), outcome.map_or(Value::Null, |o| json!(o)));
        event.insert("duration".into(), duration.map_or(Value::Null, |d| json!(d)));
        vec![Value::Object(event)]
    }

    fn expand_v2(&self, loc: &dyn Locate, rec: &Value, head: &Map<String, Value>) -> Vec<Value> {
        let entries = |key: &str| -> Vec<Value> { rec[key].as_array().into_iter().flatten().filter(|e| e.is_object()).take(20).cloned().collect() };
        let place = |e: &Value| (e["repo"].as_str().map(String::from), e["path"].as_str().filter(|p| !p.is_empty()).map(String::from), e["dir"] == true);
        let mut out = Vec::new();
        if rec["tool"] == "Bash" && rec["kind"] == "run" {
            for e in entries("mentions") {
                let (repo, rel, is_dir) = place(&e);
                if repo.as_deref().is_some_and(|r| repos().contains(&r)) {
                    let mut mention = self.located(loc, head, repo.as_deref(), rel.as_deref(), is_dir, Some("mention"));
                    mention.insert("test".into(), json!(false)); // 시험 표시는 실행 사건에만
                    out.push(Value::Object(mention));
                }
            }
            let at = if rec["at"].is_object() { rec["at"].clone() } else { json!({}) };
            let (repo, rel, _) = place(&at);
            let run = if repo.as_deref().is_some_and(|r| repos().contains(&r)) {
                let mut run = self.located(loc, head, repo.as_deref(), rel.as_deref(), true, None);
                let by = at["by"].as_str().filter(|b| *b == "cd" || *b == "cwd").unwrap_or("cwd");
                run.insert("place".into(), json!(by));
                run
            } else {
                let mut run = head.clone();
                run.insert("place".into(), json!("unknown"));
                run
            };
            out.push(Value::Object(run));
            return out;
        }
        let files = entries("files");
        if files.is_empty() {
            return vec![Value::Object(head.clone())];
        }
        let raw: Vec<&Value> = rec["paths"].as_array().map(|p| p.iter().collect()).unwrap_or_default();
        let root = format!("{}/", self.base.trim_end_matches('/'));
        for (i, e) in files.iter().enumerate() {
            let (repo, rel, is_dir) = place(e);
            if repo.as_deref().is_some_and(|r| repos().contains(&r)) {
                out.push(Value::Object(self.located(loc, head, repo.as_deref(), rel.as_deref(), is_dir, None)));
                continue;
            }
            // 두 저장소 밖: 화면 목록에 보일 경로만 — 다른 저장소면 그 이름 · 저장소 기준 경로, 저장소 밖이면 base 기준 경로
            let mut event = head.clone();
            let full = raw.get(i).and_then(|v| v.as_str()).unwrap_or("");
            match (&repo, &rel) {
                (Some(repo), Some(rel)) if !repo.is_empty() && repo.chars().all(|c| ID_CHARS.contains(c)) => {
                    event.insert("repo".into(), json!(repo));
                    event.insert("path".into(), json!(rel));
                }
                _ => {
                    if let Some(rest) = full.strip_prefix(&root) {
                        event.insert("path".into(), if rest.is_empty() { Value::Null } else { json!(rest) });
                    }
                }
            }
            out.push(Value::Object(event));
        }
        out
    }

    /// 새 방식의 줄 — 줄의 repo 칸(files · mentions · at)은 믿지 않고 paths 와 at.abs 를 뿌리로 가린다.
    /// 뿌리 밖 경로는 버린다. 경로 없는 줄은 project 칸이 등록된 id 일 때만 그 프로젝트의 것이 된다.
    fn expand_scoped(&self, loc: &dyn Locate, rec: &Value, head: &Map<String, Value>) -> Vec<Value> {
        let project = rec["project"].as_str().filter(|p| self.knows(p));
        let paths: Vec<&str> = rec["paths"].as_array().into_iter().flatten().filter_map(Value::as_str).take(20).collect();
        let bash = rec["tool"] == "Bash" && rec["kind"] == "run" && rec["mentions"].is_array();
        let mut out = Vec::new();
        for path in &paths {
            let (Some(repo), rel) = self.resolve(path) else { continue };
            let mut event = self.located(loc, head, Some(&repo), rel.as_deref(), Path::new(path).is_dir(), bash.then_some("mention"));
            if bash {
                event.insert("test".into(), json!(false)); // 시험 표시는 실행 사건에만
            }
            out.push(Value::Object(event));
        }
        if bash {
            // 돈 자리: at.abs → project(자리 모름). 둘 다 없어도 만진 파일이 있으면 그 차례의 화면에 남긴다.
            let at = rec["at"]["abs"].as_str().map(|abs| self.resolve(abs)).and_then(|(repo, rel)| Some((repo?, rel)));
            let by = rec["at"]["by"].as_str().filter(|b| *b == "cd" || *b == "cwd").unwrap_or("cwd");
            let run = match (at, project) {
                (Some((repo, rel)), _) => Some((self.located(loc, head, Some(&repo), rel.as_deref(), true, None), by)),
                (None, Some(project)) => Some((self.located(loc, head, Some(project), None, true, None), "unknown")),
                (None, None) => (!out.is_empty()).then(|| (head.clone(), "unknown")),
            };
            if let Some((mut run, place)) = run {
                run.insert("place".into(), json!(place));
                out.push(Value::Object(run));
            }
        } else if paths.is_empty() {
            if let Some(project) = project {
                out.push(Value::Object(self.located(loc, head, Some(project), None, false, None)));
            }
        }
        out
    }

    /// 파일 하나의 새 줄을 사건으로.
    pub fn poll(&self, loc: &dyn Locate, tail: &Mutex<Tail>) {
        let lines = tail.lock().unwrap_or_else(|e| e.into_inner()).poll();
        let new: Vec<Value> = lines.iter().flat_map(|line| self.expand(loc, line)).collect();
        if new.is_empty() {
            return;
        }
        let mut st = self.lock();
        for mut event in new {
            st.seq += 1;
            event["seq"] = json!(st.seq);
            st.note_agent(&event);
            let done = st.route(event);
            st.events.push_back(done);
            if st.events.len() > KEEP {
                st.events.pop_front();
            }
        }
        drop(st);
        self.cond.notify_all();
    }

    /// after 번호 뒤 사건이 생기거나 지도 판이 바뀌거나 timeout 까지 기다린다 → (사건들, 지금 지도 판).
    pub fn wait(&self, after: u64, timeout: Duration, repo: Option<&str>, after_ver: u64) -> (Vec<(u64, Value)>, u64) {
        let deadline = Instant::now() + timeout;
        let mut st = self.lock();
        let ver = |st: &State| repo.and_then(|r| st.ver.get(r).copied()).unwrap_or(0);
        while st.top(repo) <= after && ver(&st) <= after_ver {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            st = self.cond.wait_timeout(st, left).map(|(g, _)| g).unwrap_or_else(|e| e.into_inner().0);
        }
        (st.after(after, repo), ver(&st))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoPlace;
    impl Locate for NoPlace {
        fn locate(&self, _: &str, rel: &str, _: bool) -> (Value, Value, Value, Value) {
            (json!(format!("node:{rel}")), json!("layer"), json!([]), json!([]))
        }
    }

    #[test]
    fn text_helpers() {
        assert_eq!(one_line(&json!("  a\tb\u{7f}\n c  "), 80).as_deref(), Some("a b c"));
        assert_eq!(one_line(&json!("가나다라"), 2).as_deref(), Some("가나"));
        assert_eq!((one_line(&json!(3), 80), one_line(&json!("  "), 80)), (None, None));
        assert_eq!(safe_id(&json!("sub:a1/../x"), 90).as_deref(), Some("sub:a1..x"));
        assert_eq!(safe_id(&json!(null), 90), None);
        assert_eq!((normpath("/a/./b/../c//d"), normpath("/../a"), normpath("//x/y")), ("/a/c/d".into(), "/a".into(), "//x/y".into()));
    }

    #[test]
    fn tail_follows_appends_partial_lines_and_rewrites() {
        let dir = std::env::temp_dir().join(format!("code-lanesd-tail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("폴더");
        let path = dir.join("events.jsonl");
        let p = path.to_string_lossy().into_owned();
        std::fs::write(&path, b"{\"t\":1}\n{\"t\":2}\n{\"t\":3").expect("쓰기");
        let mut tail = Tail::new(&p);
        assert_eq!(tail.poll(), vec![b"{\"t\":1}".to_vec(), b"{\"t\":2}".to_vec()]);
        assert!(tail.poll().is_empty());
        std::fs::write(&path, b"{\"t\":1}\n{\"t\":2}\n{\"t\":3}\n{\"t\":4}\n").expect("덧붙이기");
        assert_eq!(tail.poll(), vec![b"{\"t\":3}".to_vec(), b"{\"t\":4}".to_vec()]);
        // 훅이 앞을 잘라 다시 씀 — 마지막으로 읽은 줄 뒤부터
        std::fs::write(&path, b"{\"t\":4}\n{\"t\":5}\n").expect("다시 쓰기");
        assert_eq!(tail.poll(), vec![b"{\"t\":5}".to_vec()]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn route_holds_repoless_events_until_the_turn_touches_a_repo() {
        let [a, b] = crate::maps::DEFAULT_REPOS;
        let tr = Trace::new(&json!({"home": "21", "hosts": {"sky": "21"}}), "/nowhere");
        let mut st = State::default();
        let ev = |kind: &str, repo: Option<&str>| {
            let mut e = tr.head(&json!({"kind": kind, "session": "s", "host": "sky"}));
            e.insert("repo".into(), repo.map_or(Value::Null, |r| json!(r)));
            Value::Object(e)
        };
        st.route(ev("prompt", None));
        assert_eq!(st.top(Some(a)), 0); // 붙잡아 둠
        st.route(ev("edit", Some(b)));
        // 붙잡은 것 + 그 사건 — 차례가 만진 b 의 화면에만(옛 방식도 모든 화면에 뿌리지 않는다)
        assert_eq!((st.top(Some(a)), st.top(Some(b))), (0, 2));
        st.route(ev("done", None));
        assert_eq!((st.top(Some(a)), st.top(Some(b))), (0, 3));
        let mut m = ev("mention", Some(a));
        m["kind"] = json!("mention");
        st.route(m);
        assert_eq!((st.top(Some(a)), st.top(Some(b))), (1, 3)); // 언급은 제 저장소 화면에만, 차례의 저장소로 세지 않는다
        let got = tr.expand(&NoPlace, format!(r#"{{"kind":"run","tool":"Bash","at":{{}},"mentions":[{{"repo":"{a}","path":"a.py"}}]}}"#).as_bytes());
        assert_eq!((got.len(), &got[0]["kind"], &got[0]["node"], &got[1]["place"]), (2, &json!("mention"), &json!("node:a.py"), &json!("unknown")));
        assert!(tr.expand(&NoPlace, b"{\"kind\":\"nope\"}").is_empty());
    }

    /// 옛 방식(`scoped` 가 거짓)으로 사건 줄을 펼쳐 차례에 태운다 — 훅이 적은 줄 · 서버가 펼치고 달고 보내는 길 그대로.
    struct Feed {
        tr: Trace,
        a: &'static str,
        b: &'static str,
    }

    impl Feed {
        fn old() -> Feed {
            let [a, b] = crate::maps::DEFAULT_REPOS;
            Feed { tr: Trace::new(&json!({"home": "21"}), "/nowhere"), a, b }
        }
        fn line(&self, st: &mut State, line: &str) {
            for mut event in self.tr.expand(&NoPlace, line.as_bytes()) {
                st.seq += 1;
                event["seq"] = json!(st.seq);
                let done = st.route(event);
                st.events.push_back(done);
            }
        }
        fn prompt(&self, st: &mut State, session: &str) {
            self.line(st, &format!(r#"{{"kind":"prompt","tool":"UserPromptSubmit","session":"{session}","paths":[],"files":[]}}"#));
        }
        fn done(&self, st: &mut State, session: &str) {
            self.line(st, &format!(r#"{{"kind":"done","tool":"Stop","session":"{session}","paths":[],"files":[]}}"#));
        }
        fn read(&self, st: &mut State, session: &str, repo: &str) {
            self.line(st, &format!(r#"{{"kind":"read","tool":"Read","session":"{session}","paths":["/w/{repo}/f.rs"],"files":[{{"repo":"{repo}","path":"f.rs"}}]}}"#));
        }
        /// 돈 자리를 모르는 셸 실행(저장소 없는 사건)
        fn run_unknown(&self, st: &mut State, session: &str) {
            self.line(st, &format!(r#"{{"kind":"run","tool":"Bash","session":"{session}","paths":[],"mentions":[],"at":{{}}}}"#));
        }
        fn run_at(&self, st: &mut State, session: &str, repo: &str) {
            self.line(st, &format!(r#"{{"kind":"run","tool":"Bash","session":"{session}","paths":[],"mentions":[],"at":{{"repo":"{repo}","by":"cwd"}}}}"#));
        }
        /// 하위 에이전트 sub:x 의 읽음 · 끝(SubagentStop)
        fn sub_read(&self, st: &mut State, session: &str, repo: &str) {
            self.line(st, &format!(r#"{{"kind":"read","tool":"Read","session":"{session}","agent":"sub:x","paths":["/w/{repo}/f.rs"],"files":[{{"repo":"{repo}","path":"f.rs"}}]}}"#));
        }
        fn sub_done(&self, st: &mut State, session: &str) {
            self.line(st, &format!(r#"{{"kind":"done","tool":"SubagentStop","session":"{session}","agent":"sub:x","paths":[],"files":[]}}"#));
        }
    }

    /// 그 화면이 '하는 중'으로 치는 작업자 — web/app.js derive() 의 끝 판정: 언급이 아닌 마지막 사건이 차례 끝이 아니면 하는 중
    fn working(st: &State, repo: &str) -> Vec<String> {
        let mut last: Vec<(String, bool)> = Vec::new();
        for e in st.recent(999, Some(repo)).iter().filter(|e| e["kind"] != "mention") {
            let who = format!("{}/{}", e["session"].as_str().unwrap_or(""), e["agent"].as_str().unwrap_or("main"));
            last.retain(|(w, _)| *w != who);
            last.push((who, e["kind"] != "done" && e["away"] != true));
        }
        last.into_iter().filter(|(_, on)| *on).map(|(w, _)| w).collect()
    }

    const NOBODY: [&str; 0] = [];

    #[test]
    fn old_turn_left_for_another_repo_is_not_working_on_the_first_screen() {
        let f = Feed::old();
        let mut st = State::default();
        // a 를 만진 차례가 끝(Stop) 없이 끊기고, 다음 차례는 b 만 만지고 끝난다
        f.prompt(&mut st, "s");
        f.read(&mut st, "s", f.a);
        assert_eq!(working(&st, f.a), ["s/main"]);
        f.prompt(&mut st, "s");
        assert_eq!(working(&st, f.a), NOBODY, "새 입력 — 앞 차례는 끝났다");
        f.read(&mut st, "s", f.b);
        f.done(&mut st, "s");
        assert_eq!((working(&st, f.a), working(&st, f.b)), (vec![], vec![]));
        // a 에 간 알림은 상태만 — 저장소 · 원 · 상자 없이, 다른 저장소의 일은 싣지 않는다. 전체 목록에는 없다
        let note = &st.recent(1, Some(f.a))[0];
        assert_eq!((&note["kind"], &note["away"], &note["repo"], &note["path"], &note["flow"]), (&json!("done"), &json!(true), &Value::Null, &Value::Null, &json!([])));
        assert_eq!((st.events.len(), st.events.iter().any(|e| e["away"] == true)), (5, false));
        // 같은 작업자를 두 번 알리지 않는다
        assert_eq!(st.top(Some(f.a)), 3);
        rids_are_dense(&st, f.a);
    }

    #[test]
    fn old_sub_agent_that_moved_ends_on_the_first_screen() {
        let f = Feed::old();
        let mut st = State::default();
        f.prompt(&mut st, "s");
        f.sub_read(&mut st, "s", f.a);
        f.done(&mut st, "s"); // 주 대화의 끝은 하위 에이전트를 끝내지 않는다
        assert_eq!(working(&st, f.a), ["s/sub:x"]);
        f.prompt(&mut st, "s");
        f.sub_read(&mut st, "s", f.b);
        f.sub_done(&mut st, "s");
        // 주 대화의 이번 차례는 아직 안 끝났고 b 를 만졌다
        assert_eq!((working(&st, f.a), working(&st, f.b)), (vec![], vec!["s/main".to_string()]));
        f.done(&mut st, "s");
        assert_eq!((working(&st, f.a), working(&st, f.b)), (vec![], vec![]));
    }

    #[test]
    fn old_end_held_by_a_turn_without_a_repo_still_ends_the_screen() {
        let f = Feed::old();
        let mut st = State::default();
        f.prompt(&mut st, "s");
        f.sub_read(&mut st, "s", f.a);
        // 다음 차례는 아직 아무 저장소도 안 만졌다 — 입력 · 끝은 붙잡히지만 앞 화면은 끝난 줄 알아야 한다
        f.prompt(&mut st, "s");
        f.run_unknown(&mut st, "s");
        f.sub_done(&mut st, "s");
        f.done(&mut st, "s");
        assert_eq!((working(&st, f.a), working(&st, f.b)), (vec![], vec![]));
        assert_eq!(st.top(Some(f.b)), 0);
    }

    #[test]
    fn old_worker_that_comes_back_is_working_again() {
        let f = Feed::old();
        let mut st = State::default();
        f.prompt(&mut st, "s");
        f.read(&mut st, "s", f.a);
        f.prompt(&mut st, "s");
        f.read(&mut st, "s", f.a); // 새 차례도 a — 알림 뒤에 붙잡았던 입력 · 읽음이 그대로 온다
        assert_eq!(kinds(&st, f.a), ["prompt", "read", "done", "prompt", "read"]);
        assert_eq!(working(&st, f.a), ["s/main"]);
        f.done(&mut st, "s");
        assert_eq!(working(&st, f.a), NOBODY);
        assert_eq!(st.top(Some(f.a)), 6, "제 화면에서 끝을 받았으면 알림은 없다");
    }

    fn kinds(st: &State, repo: &str) -> Vec<String> {
        st.recent(99, Some(repo)).iter().map(|e| e["kind"].as_str().unwrap_or("?").to_string()).collect()
    }

    /// 목록에 번호(rid)가 틈 없이 1..=top 으로 달려 Last-Event-ID 이어받기가 그대로 되는가
    fn rids_are_dense(st: &State, repo: &str) {
        let got: Vec<u64> = st.after(0, Some(repo)).iter().map(|(rid, _)| *rid).collect();
        assert_eq!(got, (1..=st.top(Some(repo))).collect::<Vec<u64>>(), "{repo}");
        let tail = st.after(2, Some(repo));
        assert_eq!(tail.len() as u64, st.top(Some(repo)).saturating_sub(2), "{repo}");
    }

    #[test]
    fn old_turn_in_one_repo_reaches_only_that_repo() {
        let f = Feed::old();
        let mut st = State::default();
        // 저장소 a 만 만진 차례 — 저장소 없는 입력 · 실행 · 끝도 a 의 화면에만
        f.prompt(&mut st, "s1");
        f.run_unknown(&mut st, "s1");
        assert_eq!((st.top(Some(f.a)), st.top(Some(f.b))), (0, 0)); // 아직 어느 저장소인지 모르니 붙잡아 둔다
        f.read(&mut st, "s1", f.a);
        f.run_unknown(&mut st, "s1");
        f.run_at(&mut st, "s1", f.a);
        f.done(&mut st, "s1");
        assert_eq!(kinds(&st, f.a), ["prompt", "run", "read", "run", "run", "done"]);
        assert_eq!(kinds(&st, f.b), Vec::<String>::new());
        // 같은 때 다른 세션이 b 에서 일해도 서로 섞이지 않는다
        f.prompt(&mut st, "s2");
        f.run_at(&mut st, "s2", f.b);
        f.run_unknown(&mut st, "s2");
        f.done(&mut st, "s2");
        assert_eq!(kinds(&st, f.b), ["prompt", "run", "run", "done"]);
        assert_eq!(kinds(&st, f.a).len(), 6);
        assert!(st.recent(99, Some(f.a)).iter().all(|e| e["repo"].is_null() || e["repo"] == f.a));
        assert!(st.recent(99, Some(f.b)).iter().all(|e| e["repo"].is_null() || e["repo"] == f.b));
        rids_are_dense(&st, f.a);
        rids_are_dense(&st, f.b);
    }

    #[test]
    fn old_turn_touching_two_repos_reaches_both() {
        let f = Feed::old();
        let mut st = State::default();
        f.prompt(&mut st, "s");
        f.read(&mut st, "s", f.a);
        f.run_unknown(&mut st, "s");
        f.read(&mut st, "s", f.b); // 이제 차례가 둘을 만졌다 — 이 뒤의 사건은 두 화면 모두
        f.run_unknown(&mut st, "s");
        f.done(&mut st, "s");
        // 붙잡았다 풀린 입력은 처음 만진 a 에만(b 는 그때 이 차례에 없었다)
        assert_eq!(kinds(&st, f.a), ["prompt", "read", "run", "read", "run", "done"]);
        assert_eq!(kinds(&st, f.b), ["read", "run", "done"]);
        // 다음 차례는 새로 센다 — 이번에는 b 만
        f.prompt(&mut st, "s");
        f.read(&mut st, "s", f.b);
        f.done(&mut st, "s");
        assert_eq!((st.top(Some(f.a)), st.top(Some(f.b))), (6, 6));
        rids_are_dense(&st, f.a);
        rids_are_dense(&st, f.b);
    }

    #[test]
    fn old_turn_without_any_repo_reaches_no_screen() {
        let f = Feed::old();
        let mut st = State::default();
        f.prompt(&mut st, "s");
        f.run_unknown(&mut st, "s");
        f.done(&mut st, "s");
        assert_eq!((st.top(Some(f.a)), st.top(Some(f.b))), (0, 0));
        // 새 입력이 오면 앞 차례에 붙잡힌 것은 버려진다 — 다음 차례가 저장소를 만져도 따라 나오지 않는다
        f.prompt(&mut st, "s");
        f.run_unknown(&mut st, "s");
        f.read(&mut st, "s", f.a);
        assert_eq!(kinds(&st, f.a), ["prompt", "run", "read"]);
        assert_eq!(kinds(&st, f.b), Vec::<String>::new());
        // 목록 밖 이름의 저장소(화면이 없다)를 달아도 어느 화면에도 안 간다
        f.line(&mut st, r#"{"kind":"read","tool":"Read","session":"x","paths":["/w/z/f.rs"],"files":[{"repo":"not-drawn","path":"f.rs"}]}"#);
        assert_eq!((st.top(Some(f.a)), st.top(Some(f.b))), (3, 0));
        assert_eq!(st.events.len(), 7, "전체 목록에는 모두 남는다");
    }

    #[test]
    fn old_end_reaches_a_screen_that_only_got_a_mention() {
        let f = Feed::old();
        let mut st = State::default();
        f.prompt(&mut st, "s");
        // b 에서 돈 명령 글에 a 의 파일 이름 — a 화면은 언급만 받고 '지금 작업'에 잠깐 센다
        f.line(&mut st, &format!(r#"{{"kind":"run","tool":"Bash","session":"s","paths":["/w/{a}/f.rs"],"mentions":[{{"repo":"{a}","path":"f.rs"}}],"at":{{"repo":"{b}","by":"cd"}}}}"#, a = f.a, b = f.b));
        f.done(&mut st, "s");
        assert_eq!(kinds(&st, f.a), ["mention", "done"]);
        assert_eq!(st.recent(1, Some(f.a))[0]["away"], true);
    }

    #[test]
    fn old_worker_cut_off_without_an_end_goes_quiet_on_the_first_screen() {
        let f = Feed::old();
        let mut st = State::default();
        let read = |t: &str, session: &str, repo: &str| format!(r#"{{"t":"2026-01-01T{t}+09:00","kind":"read","tool":"Read","session":"{session}","paths":["/w/{repo}/f.rs"],"files":[{{"repo":"{repo}","path":"f.rs"}}]}}"#);
        f.line(&mut st, &read("10:00:00", "cut", f.a)); // 끝(Stop) 없이 끊긴다
        f.line(&mut st, &read("10:14:00", "other", f.b));
        assert_eq!(working(&st, f.a), ["cut/main"]); // 15분 전 — 화면도 하는 중으로 본다
        f.line(&mut st, &read("10:16:00", "other", f.b));
        assert_eq!(working(&st, f.a), NOBODY, "다른 화면의 일로 15분이 지났다");
        let note = &st.recent(1, Some(f.a))[0];
        assert_eq!((&note["kind"], &note["away"], &note["session"], &note["repo"]), (&json!("quiet"), &json!(true), &json!("cut"), &Value::Null));
        f.line(&mut st, &read("10:40:00", "other", f.b));
        assert_eq!(st.top(Some(f.a)), 2, "한 번만 알린다");
        f.line(&mut st, &read("10:41:00", "cut", f.a)); // 다시 소식이 오면 하는 중
        assert_eq!((working(&st, f.a), working(&st, f.b)), (vec!["cut/main".to_string()], vec!["other/main".to_string()]));
        f.line(&mut st, &read("11:00:00", "cut", f.a)); // other 는 19분 조용 — b 화면의 시계 대신 a 의 일이 알려 준다
        assert_eq!(working(&st, f.b), NOBODY);
    }

    #[test]
    fn old_and_scoped_route_the_same_turns_alike() {
        // 두 방식이 같은 일을 같게 가르는지 — 옛 방식 줄 · 새 방식 줄은 모양이 다르니 사건을 직접 만들어 견준다
        let [a, b] = crate::maps::DEFAULT_REPOS;
        let tr = Trace::new(&json!({"home": "21"}), "/nowhere");
        let ev = |session: &str, kind: &str, repo: Option<&str>| {
            let mut e = tr.head(&json!({"kind": kind, "session": session}));
            e.insert("repo".into(), repo.map_or(Value::Null, |r| json!(r)));
            Value::Object(e)
        };
        let script = [("s", "prompt", None), ("s", "run", None), ("s", "edit", Some(a)), ("t", "prompt", None), ("s", "done", None), ("t", "read", Some(b)), ("s", "read", Some(b)), ("s", "run", None), ("t", "done", None)];
        let tops = |scoped: bool| {
            let mut st = State { scoped, ..State::default() };
            for (session, kind, repo) in script {
                st.route(ev(session, kind, repo));
            }
            (st.top(Some(a)), st.top(Some(b)))
        };
        assert_eq!(tops(false), tops(true));
        assert_eq!(tops(true), (6, 5));
    }

    /// 등록 둘 — /p/proj → proj-1, /p/other → other-2. 둘 다 올라온 목록(repos)에는 없다(내려 둔 것처럼).
    struct Two;
    impl Roots for Two {
        fn resolve(&self, path: &Path) -> Option<(String, String)> {
            [("/p/proj", "proj-1"), ("/p/other", "other-2")].iter().find_map(|(root, id)| Some((id.to_string(), path.strip_prefix(root).ok()?.to_str()?.to_string())))
        }
        fn known(&self, id: &str) -> bool {
            id == "proj-1" || id == "other-2"
        }
    }

    fn scoped() -> Trace {
        Trace::with_roots("local", std::sync::Arc::new(Two))
    }

    fn lines(tr: &Trace, line: &str) -> Vec<Value> {
        tr.expand(&NoPlace, line.as_bytes())
    }

    #[test]
    fn path_in_registered_root_gets_project_id() {
        let tr = scoped();
        // 줄의 repo 칸은 믿지 않고 paths 로 다시 정한다
        for line in [
            r#"{"kind":"read","tool":"Read","paths":["/p/proj/src/a.rs"]}"#,
            r#"{"kind":"read","tool":"Read","paths":["/p/proj/src/a.rs"],"files":[{"repo":"other-2","path":"zz"}]}"#,
        ] {
            let got = lines(&tr, line);
            assert_eq!((got.len(), &got[0]["repo"], &got[0]["path"], &got[0]["node"], &got[0]["server"]), (1, &json!("proj-1"), &json!("src/a.rs"), &json!("node:src/a.rs"), &json!("local")), "{line}");
        }
        let got = lines(&tr, r#"{"kind":"run","tool":"Bash","paths":["/p/proj/a","/etc/passwd","/p/other/b"],"mentions":[{},{},{}],"at":{"abs":"/p/other","by":"cd"}}"#);
        let seen: Vec<(&str, &str, &str)> = got.iter().map(|e| (e["kind"].as_str().unwrap(), e["repo"].as_str().unwrap(), e["path"].as_str().unwrap_or("-"))).collect();
        assert_eq!(seen, [("mention", "proj-1", "a"), ("mention", "other-2", "b"), ("run", "other-2", "-")]);
        assert_eq!(got[2]["place"], "cd");
        let test = lines(&tr, r#"{"kind":"test","phase":"start","paths":["/p/proj/t.py"],"nodeid":"t::x","run":"r1"}"#);
        assert_eq!((test.len(), &test[0]["repo"]), (1, &json!("proj-1")));
    }

    #[test]
    fn path_outside_roots_is_dropped() {
        let tr = scoped();
        for line in [
            r#"{"kind":"read","tool":"Read","paths":["/etc/passwd"]}"#,
            r#"{"kind":"read","tool":"Read","paths":["/etc/passwd"],"files":[{"repo":"proj-1","path":"passwd"}],"project":"proj-1"}"#,
            r#"{"kind":"run","tool":"Bash","paths":["/etc/passwd"],"mentions":[{"repo":"proj-1","path":"passwd"}],"at":{"repo":"proj-1","path":"x","by":"cd"}}"#,
            r#"{"kind":"run","tool":"Bash","paths":[],"mentions":[],"at":{"abs":"/tmp","by":"cwd"}}"#,
            r#"{"kind":"read","tool":"Read","paths":[],"files":[],"project":"nope-3"}"#,
            r#"{"kind":"done","tool":"Stop","paths":[],"files":[]}"#,
            r#"{"kind":"test","phase":"start","paths":["/etc/passwd"]}"#,
        ] {
            assert_eq!(lines(&tr, line), Vec::<Value>::new(), "{line}");
        }
    }

    #[test]
    fn pathless_bash_run_keeps_project_and_place() {
        let tr = scoped();
        let run = |at: &str| lines(&tr, &format!(r#"{{"kind":"run","tool":"Bash","paths":[],"mentions":[],"test":true,"project":"proj-1"{at}}}"#));
        let got = run(r#","at":{"abs":"/p/proj/sub","by":"cwd"}"#);
        assert_eq!((got.len(), &got[0]["repo"], &got[0]["path"], &got[0]["place"], &got[0]["test"]), (1, &json!("proj-1"), &json!("sub"), &json!("cwd"), &json!(true)));
        let got = run(r#","at":{"abs":"/p/proj","by":"cd"}"#);
        assert_eq!((&got[0]["repo"], &got[0]["path"], &got[0]["place"]), (&json!("proj-1"), &Value::Null, &json!("cd")));
        let got = run("");
        assert_eq!((&got[0]["repo"], &got[0]["path"], &got[0]["place"]), (&json!("proj-1"), &Value::Null, &json!("unknown")));
        let done = lines(&tr, r#"{"kind":"done","tool":"Stop","paths":[],"files":[],"project":"proj-1"}"#);
        assert_eq!((done.len(), &done[0]["repo"], &done[0]["kind"]), (1, &json!("proj-1"), &json!("done")));
    }

    #[test]
    fn parked_project_event_stays_on_its_screen() {
        let tr = scoped();
        let feed = |line: &str| {
            for e in lines(&tr, line) {
                tr.lock().route(e);
            }
        };
        let tops = || {
            let st = tr.lock();
            (st.top(Some("proj-1")), st.top(Some("other-2")))
        };
        let read = |session: &str, path: &str| format!(r#"{{"kind":"read","tool":"Read","session":"{session}","paths":["{path}"],"files":[{{}}]}}"#);
        let prompt = |session: &str, project: &str| format!(r#"{{"kind":"prompt","session":"{session}","paths":[],"files":[],"project":"{project}"}}"#);
        feed(&prompt("s", "proj-1"));
        feed(&read("s", "/p/proj/src/a.rs"));
        assert_eq!(tops(), (2, 0));
        let got = tr.lock().recent(9, Some("proj-1"));
        assert_eq!((&got[1]["repo"], &got[1]["path"]), (&json!("proj-1"), &json!("src/a.rs")));
        // 다른 세션의 다른 프로젝트 일은 서로 안 보인다
        feed(&read("t", "/p/other/b.rs"));
        assert_eq!(tops(), (2, 1));
        // 한 차례에 두 프로젝트를 만지면 그 뒤 사건은 두 화면에
        feed(&read("s", "/p/other/c.rs"));
        assert_eq!(tops(), (3, 2));
        // 다음 입력은 other-2 의 것 — proj-1 화면은 앞 차례가 끝났다는 알림만 받는다(새 방식도 같은 규칙)
        assert_eq!(working(&tr.lock(), "proj-1"), ["s/main"]);
        feed(&prompt("s", "other-2"));
        let note = tr.lock().recent(1, Some("proj-1"))[0].clone();
        assert_eq!((&note["kind"], &note["away"], &note["repo"]), (&json!("done"), &json!(true), &Value::Null));
        assert_eq!(working(&tr.lock(), "proj-1"), NOBODY);
        feed(&read("s", "/p/other/d.rs"));
        assert_eq!(tops(), (4, 4));
        // 돈 자리를 모르는 실행은 그 차례의 화면에만
        feed(r#"{"kind":"run","tool":"Bash","session":"s","paths":["/p/proj/x"],"mentions":[{}]}"#);
        assert_eq!(tops(), (5, 5));
    }
}
