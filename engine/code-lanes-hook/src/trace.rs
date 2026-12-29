//! 작업 기록 훅(`trace --managed`) — 훅 입력 → 코드 지도 사건 한 줄(events.jsonl).
//! 파일 내용 · 명령 전문 · 검색 글 · 사용자 입력 · 원격 주소는 적지 않는다. code-lanes 에 등록된 프로젝트 안의 일만 적는다.
//! 무슨 일이 있어도 종료값 0 · 출력 없음. 쓰기는 자식 프로세스가 — 느린 파일 시스템에서도 훅은 WAIT 만 기다린다.

use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const LIMIT: u64 = 10 * 1024 * 1024; // 넘으면 앞 절반을 잘라 낸다
const WAIT: Duration = Duration::from_millis(8); // 쓰는 자식을 기다리는 시간(시작부터)
const LOCK_WAIT: Duration = Duration::from_secs(2); // 다른 훅이 적거나 자르기를 기다리는 시간(자식 안에서 — 훅은 WAIT 만 기다린다). 넘기면 잠금 없이 쓴다
const ALARM: Duration = Duration::from_secs(3); // 쓰는 자식이 이 안에 못 끝내면(멈춘 NFS) 스스로 끝낸다
const WHAT_MAX: usize = 80;
const MAX_PATHS: usize = 20;
const MAX_PATH_LEN: usize = 512;
const GLOB_CHARS: [char; 4] = ['*', '?', '[', '{'];
const BEFORE_PATH: &str = " \t\n\r'\"=:(<>|;&`,";
/// `--managed` 의 시험 명령 — 어느 저장소에서나 쓰는 것만.
const MANAGED_TEST_WORDS: [&str; 19] = ["pytest", "unittest", "vitest", "jest", "rspec", "phpunit", "cargo test", "go test", "npm test", "npm run test", "pnpm test", "yarn test", "mvn test", "gradle test", "gradlew test", "dotnet test", "swift test", "mix test", "make test"];
const PATH_KEYS: [&str; 3] = ["file_path", "notebook_path", "path"];
const REL_MAX_TOKENS: usize = 400;
const REL_MAX_HEADS: usize = 40;
const EXPANDED_MAX: usize = 4 << 20; // 변수를 푼 명령 글의 윗선
const INPUT_MAX: u64 = 64 << 20; // 훅 입력의 윗선 — 도구의 결과 글까지 들어 있어 넉넉히. 넘으면 적지 않는다
const LINE_MAX: u64 = 4 << 20; // 사건 한 줄의 윗선

fn tool_kind(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "Read" | "NotebookRead" => "read",
        "Grep" | "Glob" => "search",
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => "edit",
        "Bash" => "run",
        "Agent" | "Task" => "agent",
        _ => return None,
    })
}

fn event_kind(event: &str) -> Option<&'static str> {
    Some(match event {
        "UserPromptSubmit" => "prompt",
        "Stop" | "SubagentStop" => "done",
        "SubagentStart" => "agent",
        _ => return None,
    })
}

/// 어디를 적는가 — `--managed`(등록된 프로젝트의 (id, 정리한 뿌리)).
pub enum Scope {
    Roots(Vec<(String, String)>),
}

impl Scope {
    /// 명령 글에서 절대 경로가 시작하는 모양
    fn start(&self) -> &str {
        match self {
            Scope::Roots(_) => "/",
        }
    }

    /// 상대 경로를 이 폴더에서부터 읽어도 되나
    fn base_ok(&self, base: &str) -> bool {
        match self {
            Scope::Roots(_) => base.starts_with('/'),
        }
    }

    /// 절대 경로 → 적을 절대 경로. 자리 밖이면 None. 링크를 따라간 정리한 경로를 돌려준다.
    fn inside(&self, full: &str) -> Option<String> {
        match self {
            Scope::Roots(_) => {
                let real = real_path(full)?;
                self.owner(&real)?;
                real.into_os_string().into_string().ok()
            }
        }
    }

    /// 정리한 경로가 든 프로젝트와 뿌리 기준 경로 — code-lanesd 등록부의 find 와 같다(가장 긴 뿌리, 사이에 다른 .git 이 있으면 없음).
    fn owner(&self, real: &Path) -> Option<(&str, String)> {
        let Scope::Roots(projects) = self;
        let (id, root) = projects.iter().filter(|(_, root)| real.starts_with(root)).max_by_key(|(_, root)| root.len())?;
        if real.ancestors().take_while(|a| *a != Path::new(root)).any(|a| std::fs::symlink_metadata(a.join(".git")).is_ok()) {
            return None;
        }
        Some((id, real.strip_prefix(root).ok()?.to_str()?.to_string()))
    }

    /// 절대 경로 → files · mentions 항목 {repo, path, dir}
    fn place(&self, path: &str) -> serde_json::Map<String, Value> {
        let mut out = serde_json::Map::new();
        if let Some((id, rel)) = self.owner(Path::new(path)) {
            out.insert("repo".into(), Value::String(id.to_string()));
            if !rel.is_empty() {
                out.insert("path".into(), Value::String(rel));
            }
            if Path::new(path).is_dir() {
                out.insert("dir".into(), Value::Bool(true));
            }
        }
        out
    }
}

/// 링크를 다 따라간 자리 — 없는 조각은 글 그대로(code-lanesd gate::real_missing 과 같다). 링크를 40번 넘게 따라가면 None.
fn real_path(full: &str) -> Option<PathBuf> {
    use std::collections::VecDeque;
    use std::ffi::OsString;
    use std::path::Component;
    let parts = |p: &Path| p.components().filter(|c| !matches!(c, Component::RootDir | Component::Prefix(_))).map(|c| c.as_os_str().to_os_string()).collect::<Vec<OsString>>();
    let mut at = PathBuf::from("/");
    let mut todo: VecDeque<OsString> = parts(Path::new(full)).into();
    let mut hops = 0;
    while let Some(part) = todo.pop_front() {
        if part == "." {
            continue;
        }
        if part == ".." {
            at.pop();
            continue;
        }
        let next = at.join(&part);
        if !std::fs::symlink_metadata(&next).is_ok_and(|m| m.file_type().is_symlink()) {
            at = next;
            continue;
        }
        hops += 1;
        if hops > 40 {
            return None;
        }
        let to = std::fs::read_link(&next).ok()?;
        if to.is_absolute() {
            at = PathBuf::from("/");
        }
        for p in parts(&to).into_iter().rev() {
            todo.push_front(p);
        }
    }
    Some(at)
}

/// 등록부(projects.json)를 읽기만 — 못 읽거나 모르는 판이면 None. 모양이 다른 항목은 건너뛴다.
fn roots(file: &str) -> Option<Vec<(String, String)>> {
    let all: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let list = all["projects"].as_array().filter(|_| all["version"] == 1)?;
    let entry = |p: &Value| Some((p["id"].as_str()?.to_string(), p["root"].as_str().filter(|r| r.starts_with('/') && r.len() > 1)?.to_string()));
    Some(list.iter().filter_map(entry).collect())
}

/// 새 방식의 (등록부, 기본 사건 파일) — XDG 값은 절대 경로일 때만(code-lanesd daemon 과 같은 규칙).
fn managed_places(env: &dyn Fn(&str) -> Option<String>) -> Option<(String, String)> {
    let abs = |name: &str| env(name).filter(|v| v.starts_with('/'));
    let home = abs("HOME")?;
    let config = abs("XDG_CONFIG_HOME").unwrap_or_else(|| format!("{home}/.config"));
    let cache = abs("XDG_CACHE_HOME").unwrap_or_else(|| format!("{home}/.cache"));
    Some((format!("{config}/code-lanes/projects.json"), format!("{cache}/code-lanes/trace/events.jsonl")))
}

fn path_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "/._-~*?[{".contains(c) || (c as u32) > 127
}

fn name_char(c: char) -> bool {
    c == '_' || c.is_ascii_alphanumeric()
}

fn id_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_.:-".contains(c)
}

fn safe_id(v: &Value) -> String {
    v.as_str().map_or(String::new(), |s| s.chars().filter(|c| id_char(*c)).take(80).collect())
}

/// posixpath.normpath(절대 경로).
pub fn normpath(path: &str) -> String {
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

fn dirname(p: &str) -> &str {
    match p.rfind('/') {
        Some(0) => "/",
        Some(at) => p[..at].trim_end_matches('/').get(..).filter(|s| !s.is_empty()).unwrap_or("/"),
        None => "",
    }
}

/// os.path.join(a, b) — b 가 절대 경로면 b.
fn join(a: &str, b: &str) -> String {
    if b.starts_with('/') {
        b.to_string()
    } else if a.is_empty() || a.ends_with('/') {
        format!("{a}{b}")
    } else {
        format!("{a}/{b}")
    }
}

/// 틀(glob)의 폴더 부분: 틀 글자 앞까지 자른 뒤 그 폴더.
fn folder_part(pattern: &str) -> String {
    let cut = pattern.find(GLOB_CHARS).unwrap_or(pattern.len());
    dirname(&pattern[..cut]).to_string()
}

/// 같은 명령 안에서 'C=/…'(아무 절대 경로)로 정한 변수를 $C · ${C} 자리에 풀어 넣는다.
fn expand_vars(command: &str, start: &str) -> String {
    if !command.contains(&format!("={start}")) && !command.contains(&format!("='{start}")) && !command.contains(&format!("=\"{start}")) {
        return command.to_string();
    }
    let mut values: HashMap<&str, &str> = HashMap::new();
    for (at, _) in command.match_indices('=') {
        let before = &command[..at];
        let name = &before[before.trim_end_matches(name_char).len()..];
        let lead = before[..at - name.len()].chars().next_back();
        if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) || lead.is_some_and(|c| !" \t\n;&|(".contains(c)) {
            continue;
        }
        let rest = &command[at + 1..];
        let rest = rest.strip_prefix(['\'', '"']).unwrap_or(rest);
        if rest.starts_with(start) {
            // 나중에 정한 것이 이긴다
            values.insert(name, &rest[..rest.find(|c| !path_char(c)).unwrap_or(rest.len())]);
        }
    }
    // 값에는 `$` 가 없어 한 번 훑으면 다 풀린다. 글이 끝없이 불어나면 나머지는 그대로 둔다
    let (mut out, mut rest) = (String::with_capacity(command.len()), command);
    while let Some(at) = rest.find('$').filter(|_| out.len() < EXPANDED_MAX) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let open = if rest.starts_with("${") { 2 } else { 1 };
        let end = rest[open..].find(|c| !name_char(c)).map_or(rest.len(), |n| open + n);
        let taken = if open == 1 { end } else { end + 1 };
        match values.get(&rest[open..end]).filter(|_| open == 1 || rest[end..].starts_with('}')) {
            Some(value) => {
                out.push_str(value);
                rest = &rest[taken..];
            }
            None => {
                out.push('$');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// 명령 글에서 start(/)로 시작하는 절대 경로 토큰만(같은 명령에서 정한 변수는 풀어서).
fn bash_paths(command: &str, start: &str) -> Vec<String> {
    let command = expand_vars(command, start);
    let mut found = Vec::new();
    let mut at = command.find(start);
    while let Some(a) = at {
        let mut end = a + start.len();
        for c in command[end..].chars() {
            if !path_char(c) {
                break;
            }
            end += c.len_utf8();
        }
        if a == 0 || command[..a].chars().last().is_some_and(|c| BEFORE_PATH.contains(c)) {
            let token = command[a..end].trim_end_matches('.');
            found.push(if token.contains(GLOB_CHARS) { folder_part(token) } else { token.to_string() });
        }
        at = command[end..].find(start).map(|x| x + end);
    }
    found
}

/// 자리 안의 절대 경로(정규화)로 — 아니면 None.
fn keep(path: &Value, cwd: Option<&str>, scope: &Scope) -> Option<String> {
    let path = path.as_str()?;
    if path.is_empty() || path.chars().count() > 4 * MAX_PATH_LEN || path.chars().any(|c| (c as u32) < 32) {
        return None;
    }
    let full = if path.starts_with('/') { path.to_string() } else { format!("{}/{path}", cwd.filter(|c| c.starts_with('/'))?) };
    let full = scope.inside(&full)?;
    (full.chars().count() <= MAX_PATH_LEN).then_some(full)
}

fn collect_paths(raw: &[Value], cwd: Option<&str>, scope: &Scope) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in raw {
        if out.len() == MAX_PATHS {
            break;
        }
        if let Some(p) = keep(p, cwd, scope) {
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// 명령 앞머리 문장의 cd 대상 — 없으면 None, cd 가 자리 밖이면 Some("").
fn cd_target(command: &str, cwd: Option<&str>, scope: &Scope) -> Option<String> {
    let mut text = command.to_string();
    for sep in ["&&", "||", ";", "|", "\n"] {
        text = text.replace(sep, "\n");
    }
    for line in text.split('\n') {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.is_empty() || ["set", "export", "umask"].contains(&toks[0]) {
            continue;
        }
        if toks[0] != "cd" || toks.len() < 2 {
            return None;
        }
        let target = if toks[1] == "--" && toks.len() > 2 { toks[2] } else { toks[1] };
        let target = target.trim_matches(['\'', '"']);
        return Some(keep(&Value::String(target.to_string()), cwd, scope).unwrap_or_default());
    }
    None
}

/// 돈 자리(base) 기준 상대 경로 토큰 → 절대 경로(첫 마디가 base 아래 실제 폴더인 것만).
fn rel_paths(command: &str, base: Option<&str>, scope: &Scope) -> Vec<String> {
    let Some(base) = base.filter(|b| scope.base_ok(b)) else { return Vec::new() };
    let text: String = command.chars().map(|c| if BEFORE_PATH.contains(c) { ' ' } else { c }).collect();
    let (mut found, mut heads): (Vec<String>, HashMap<String, bool>) = (Vec::new(), HashMap::new());
    for tok in text.split_whitespace().take(REL_MAX_TOKENS) {
        let tok = tok.strip_prefix("./").unwrap_or(tok);
        if !tok.contains('/') || tok.starts_with(['/', '-', '$', '~', '.']) || tok.chars().any(|c| !path_char(c) && (c as u32) <= 127) {
            continue;
        }
        let head = tok.split('/').next().unwrap_or("").to_string();
        if !heads.contains_key(&head) {
            if heads.len() >= REL_MAX_HEADS {
                continue;
            }
            let is_dir = Path::new(&join(base, &head)).is_dir();
            heads.insert(head.clone(), is_dir);
        }
        if heads[&head] {
            let tok = tok.trim_end_matches('.');
            found.push(format!("{base}/{}", if tok.contains(GLOB_CHARS) { folder_part(tok) } else { tok.to_string() }));
        }
    }
    found
}

fn command_paths(command: &Value, cwd: Option<&str>, scope: &Scope) -> Vec<String> {
    let Some(command) = command.as_str() else { return Vec::new() };
    let at = cd_target(command, cwd, scope);
    // 새 방식은 토큰마다 링크를 따라가므로 살피는 수를 막는다
    let most = REL_MAX_TOKENS;
    let absolute = bash_paths(command, scope.start()).into_iter().take(most).filter(|p| at.as_deref().is_none_or(|a| a.is_empty() || keep(&Value::String(p.clone()), None, scope).as_deref() != Some(a)));
    let rel = rel_paths(command, if at.is_some() { at.as_deref() } else { cwd }, scope);
    let all: Vec<Value> = absolute.chain(rel).map(Value::String).collect();
    collect_paths(&all, cwd, scope)
}

fn paths_of(tool: &str, inp: &Value, cwd: Option<&str>, scope: &Scope) -> Vec<String> {
    if !inp.is_object() {
        return Vec::new();
    }
    if tool == "Bash" {
        return command_paths(&inp["command"], cwd, scope);
    }
    if tool == "Glob" || tool == "Grep" {
        let base = inp["path"].as_str().filter(|p| !p.is_empty()).or(cwd);
        let pattern = &inp[if tool == "Glob" { "pattern" } else { "glob" }]; // Grep 의 pattern 은 검색 글이라 보지 않는다
        let mut found: Vec<Value> = Vec::new();
        if tool == "Grep" || !pattern.is_string() {
            found.push(base.map_or(Value::Null, |b| Value::String(b.to_string())));
        }
        if let (Some(p), Some(b)) = (pattern.as_str(), base) {
            found.push(Value::String(join(b, &folder_part(p))));
        }
        return collect_paths(&found, cwd, scope);
    }
    collect_paths(&PATH_KEYS.iter().map(|k| inp[*k].clone()).collect::<Vec<_>>(), cwd, scope)
}

fn one_line(v: &Value) -> String {
    let Some(text) = v.as_str() else { return String::new() };
    let clean: String = text.chars().take(WHAT_MAX * 4).map(|c| if c >= ' ' && c != '\u{7f}' { c } else { ' ' }).collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(WHAT_MAX).collect()
}

fn host() -> String {
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    safe_id(&Value::String(name.trim().split('.').next().unwrap_or("").to_string()))
}

/// 현지 시각 2026-12-01T20:03:06.084953+09:00
fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.6f%:z").to_string()
}

type Record = Vec<(&'static str, Value)>;

fn append_cmd_meta(record: &mut Record, command: &Value, cwd: Option<&str>, paths: &[String], scope: &Scope) {
    let (mut at, mut by) = match command.as_str() {
        Some(c) => (cd_target(c, cwd, scope), "cd"),
        None => (None, ""),
    };
    if at.is_none() && paths.is_empty() {
        if let Some(c) = cwd {
            // 앞머리 cd 가 없고 명령에 자리 안 경로가 없을 때만 훅이 받은 cwd
            (at, by) = (keep(&Value::String(c.to_string()), None, scope), "cwd");
        }
    }
    if let Some(a) = at.filter(|a| !a.is_empty()) {
        // 새 방식은 절대 경로로만 — 서버가 등록부로 다시 가린다
        record.push(("at", serde_json::json!({"abs": a, "by": by})));
    }
    let words: &[&str] = &MANAGED_TEST_WORDS;
    if command.as_str().is_some_and(|c| words.iter().any(|w| c.contains(w))) {
        record.push(("test", Value::Bool(true)));
    }
}

/// 새 방식: 남은 경로가 없으면 at.abs → cwd 가 든 프로젝트를 project 칸에 적는다. 둘 다 밖이면 None(줄을 안 쓴다).
fn owned(mut record: Record, paths: &[String], cwd: Option<&str>, scope: &Scope) -> Option<Record> {
    if !paths.is_empty() {
        return Some(record);
    }
    let at = record.iter().find(|(k, _)| *k == "at").and_then(|(_, v)| v["abs"].as_str().map(String::from));
    let id = at.into_iter().chain(cwd.and_then(|c| keep(&Value::String(c.to_string()), None, scope))).find_map(|p| scope.owner(Path::new(&p)).map(|(id, _)| id.to_string()))?;
    record.push(("project", Value::String(id)));
    Some(record)
}

/// 훅 입력 → 사건 줄(칸 차례). 적을 것이 없으면 None.
fn make(raw: &[u8], scope: &Scope) -> Option<Record> {
    let raw = raw.trim_ascii();
    if !(raw.starts_with(b"{") && raw.ends_with(b"}")) {
        return None;
    }
    let data: Value = serde_json::from_slice(raw).ok()?;
    if !data.is_object() {
        return None;
    }
    let cwd = data["cwd"].as_str();
    let event = data["hook_event_name"].as_str();
    let (tool, kind, paths) = if event == Some("PostToolUse") {
        let tool = data["tool_name"].as_str();
        let kind = tool.and_then(tool_kind);
        let paths = if kind.is_some() { paths_of(tool.unwrap_or(""), &data["tool_input"], cwd, scope) } else { Vec::new() };
        (tool.map(String::from), kind, paths)
    } else {
        (event.map(String::from), event.and_then(event_kind), Vec::new())
    };
    let (kind, tool) = (kind?, tool.unwrap_or_default());
    let agent = safe_id(&data["agent_id"]);
    let places: Vec<Value> = paths.iter().map(|p| Value::Object(scope.place(p))).collect();
    let mut record: Record = vec![
        ("t", Value::String(stamp())),
        ("host", Value::String(host())),
        ("session", Value::String(safe_id(&data["session_id"]))),
        ("agent", Value::String(if agent.is_empty() { "main".into() } else { format!("sub:{agent}") })),
        ("kind", Value::String(kind.into())),
        ("tool", Value::String(tool.clone())),
        ("paths", Value::Array(paths.iter().cloned().map(Value::String).collect())),
        (if tool == "Bash" { "mentions" } else { "files" }, Value::Array(places)),
    ];
    let inp = if data["tool_input"].is_object() { data["tool_input"].clone() } else { Value::Object(Default::default()) };
    if tool == "Bash" {
        append_cmd_meta(&mut record, &inp["command"], cwd, &paths, scope);
    }
    // what = Bash · Agent · Task 의 description(한 줄 설명), SubagentStart 는 agent_type. spawn = 띄운 하위 에이전트 id
    let what = match tool.as_str() {
        "Bash" | "Agent" | "Task" => Some(one_line(&inp["description"])),
        "SubagentStart" => Some(safe_id(&data["agent_type"])),
        _ => None,
    };
    if let Some(what) = what {
        if !what.is_empty() {
            record.push(("what", Value::String(what)));
        }
        let spawned = if tool == "Agent" || tool == "Task" { safe_id(&data["tool_response"]["agentId"]) } else { String::new() };
        if !spawned.is_empty() {
            record.push(("spawn", Value::String(format!("sub:{spawned}"))));
        }
    }
    owned(record, &paths, cwd, scope)
}

/// json.encoder.encode_basestring_ascii 와 같은 꼴(비ASCII 는 \uXXXX).
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{:04x}", unit));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn encode_value(v: &Value) -> String {
    match v {
        Value::Bool(true) => "true".into(),
        Value::Array(items) => format!("[{}]", items.iter().map(encode_value).collect::<Vec<_>>().join(",")),
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            format!("{{{}}}", keys.iter().map(|k| format!("\"{k}\":{}", encode_value(&map[*k]))).collect::<Vec<_>>().join(","))
        }
        Value::String(s) => quote(s),
        other => other.to_string(),
    }
}

fn encode(record: &Record) -> String {
    format!("{{{}}}\n", record.iter().map(|(k, v)| format!("\"{k}\":{}", encode_value(v))).collect::<Vec<_>>().join(","))
}

/// 사건 파일의 잠금(<파일>.lock). LOCK_WAIT 안에 못 얻거나 잠글 수 없는 자리면 None
fn lock(trace: &str, private: bool) -> Option<std::fs::File> {
    let file = private_mode(std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false), private).open(format!("{trace}.lock")).ok()?;
    let end = Instant::now() + LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(std::fs::TryLockError::WouldBlock) if Instant::now() < end => std::thread::sleep(Duration::from_millis(2)),
            Err(_) => return None,
        }
    }
}

/// 10MB 를 넘으면 앞 절반(줄 경계)을 잘라 낸다. 잠금을 쥔 채로만 부른다 — 읽고 바꿔치기하는 사이에 온 줄은 사라진다.
fn rotate(trace: &str, private: bool) {
    let tmp = format!("{trace}.tmp{}", std::process::id());
    let Ok(mut out) = private_mode(std::fs::OpenOptions::new().write(true).create(true).truncate(true), private).open(&tmp) else { return };
    let done = std::fs::read(trace).ok().filter(|d| d.len() as u64 > LIMIT).map(|data| {
        let half = data.len() / 2;
        let cut = data[half..].iter().position(|b| *b == b'\n').map(|p| p + half);
        let keep = cut.map_or(&[][..], |c| &data[c + 1..]);
        out.write_all(keep).is_ok() && std::fs::rename(&tmp, trace).is_ok()
    });
    if done != Some(true) {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// private 면 새로 만드는 파일을 0600 으로
fn private_mode(options: &mut std::fs::OpenOptions, private: bool) -> &mut std::fs::OpenOptions {
    use std::os::unix::fs::OpenOptionsExt;
    if private {
        options.mode(0o600);
    }
    options
}

/// 사건 줄들을 덧붙인다. private(새 방식)면 새로 만드는 폴더 0700 · 파일 0600.
fn append(trace: &str, line: &str, private: bool) {
    use std::os::unix::fs::DirBuilderExt;
    if !Path::new(dirname(trace)).is_dir() {
        let mut dir = std::fs::DirBuilder::new();
        dir.recursive(true);
        if private {
            dir.mode(0o700);
        }
        let _ = dir.create(dirname(trace));
    }
    // 잠근 뒤에 연다 — 먼저 열면 그 사이에 바꿔치기된 옛 파일에 적는다
    let held = lock(trace, private);
    let Ok(mut file) = private_mode(std::fs::OpenOptions::new().append(true).create(true), private).open(trace) else { return };
    if file.write_all(line.as_bytes()).is_err() {
        return;
    }
    if held.is_some() && file.metadata().is_ok_and(|m| m.len() > LIMIT) {
        rotate(trace, private);
    }
}

/// 쓰는 자식 프로세스 몫(`code-lanes-hook trace-write <파일> [private]`). 사건 줄은 표준 입력으로 받는다 — 인자는 같은 기계의 다른 사용자가 프로세스 목록에서 본다.
pub fn write_child(trace: &str, private: bool) {
    std::thread::spawn(|| {
        std::thread::sleep(ALARM);
        std::process::exit(0); // 멈춘 NFS — 스스로 끝낸다
    });
    let mut line = String::new();
    // 줄바꿈까지 온 것만 쓴다 — 부모가 도중에 끝나 잘린 줄은 버린다
    if std::io::stdin().take(LINE_MAX).read_to_string(&mut line).is_ok() && line.ends_with('\n') {
        append(trace, &line, private);
    }
}

/// 기다릴 시간 — 수가 아니거나 음수 · 끝없는 값이면 기본값
fn wait_of(given: Option<String>) -> Duration {
    given.and_then(|w| Duration::try_from_secs_f64(w.parse().ok()?).ok()).unwrap_or(WAIT)
}

/// `limit` 까지만 쥐고 나머지는 버리며 끝까지 읽는다 — 쓰는 쪽의 관이 끊기지 않게
fn read_capped(mut input: impl Read, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut raw = Vec::new();
    input.by_ref().take(limit).read_to_end(&mut raw)?;
    std::io::copy(&mut input, &mut std::io::sink())?;
    Ok(raw)
}

/// 훅 본체 — 무엇이 실패해도 조용히 끝낸다. managed 면 등록된 프로젝트만 적는다(등록부를 못 읽으면 아무것도 안 적는다).
pub fn main() {
    let started = Instant::now();
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let to = managed_places(&env).and_then(|(registry, events)| Some((Scope::Roots(roots(&registry)?), events)));
    let Ok(raw) = read_capped(std::io::stdin().lock(), INPUT_MAX) else { return };
    if let Some((record, events)) = to.and_then(|(scope, events)| Some((make(&raw, &scope)?, events))) {
        let trace = env("CODE_LANES_TRACE").unwrap_or(events);
        let line = encode(&record);
        let wait = wait_of(env("CODE_LANES_WAIT"));
        if let Ok(exe) = std::env::current_exe() {
            let child = std::process::Command::new(exe)
                .args(["trace-write", &trace])
                .arg("private")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn();
            if let Ok(mut child) = child {
                if let Some(mut input) = child.stdin.take() {
                    let _ = input.write_all(line.as_bytes()); // 자식은 파일을 열기 앞에 다 읽는다 — 느린 파일 시스템이 여기를 잡지 않는다
                }
                while started.elapsed() < wait {
                    if !matches!(child.try_wait(), Ok(None)) {
                        break;
                    }
                    std::thread::sleep(Duration::from_micros(500));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_helpers() {
        assert_eq!(normpath("/work/a/../b/./c"), "/work/b/c");
        assert_eq!((dirname("/a/b"), dirname("/a"), dirname("a"), dirname("a/b/")), ("/a", "/", "", "a/b"));
        assert_eq!(folder_part("/work/x/*.py"), "/work/x");
        assert_eq!(join("/a", ""), "/a/");
        assert_eq!(expand_vars("C=/work/x; cat $C/a ${C}/b $CC", "/work/"), "C=/work/x; cat /work/x/a /work/x/b $CC");
        assert_eq!(bash_paths("cat /work/a/b.py,x=/work/c 'x/work/d'", "/work/"), ["/work/a/b.py", "/work/c"]);
        assert_eq!(quote("가\"\n"), "\"\\uac00\\\"\\n\"");
        assert_eq!(one_line(&Value::String(" a\tb\n".into())), "a b");
    }

    /// 이 줄기가 쓴 CPU 시간 — 바쁜 기계에서도 흔들리지 않게 시계 대신
    fn cpu() -> Duration {
        let stat = std::fs::read_to_string("/proc/thread-self/schedstat").expect("schedstat");
        Duration::from_nanos(stat.split(' ').next().and_then(|n| n.parse().ok()).expect("ns"))
    }

    #[test]
    fn a_command_full_of_equal_signs_is_read_in_one_pass() {
        let long = format!("C=/x/y; {} cat $C/a", "a=b ".repeat(30_000));
        let begun = cpu();
        assert_eq!(expand_vars(&long, "/"), long.replace("$C", "/x/y"));
        // 변수도 많은 명령
        let many: String = (0..8_000).map(|n| format!("v{n}=/d{n}; $v{n} ")).collect();
        assert_eq!(expand_vars(&many, "/"), (0..8_000).map(|n| format!("v{n}=/d{n}; /d{n} ")).collect::<String>());
        assert_eq!(expand_vars(&format!("C=/x;{}", "${".repeat(60_000)), "/").len(), 5 + 120_000);
        assert!(cpu() - begun < Duration::from_secs(3), "{:?}", cpu() - begun);
        // 긴 값을 여러 번 부르는 명령이 메모리를 다 먹지 않는다
        let bomb = format!("C=/{}; {}", "x".repeat(60_000), "$C ".repeat(20_000));
        assert!(expand_vars(&bomb, "/").len() < 2 * EXPANDED_MAX);
        // 나중에 정한 값이 이기고, 이름이 더 길면 다른 변수다
        assert_eq!(expand_vars("C=/a; C='/b/c'; $C ${C} $CC ${CC} $C한 $$C ${C $", "/"), "C=/a; C='/b/c'; /b/c /b/c $CC ${CC} /b/c한 $/b/c ${C $");
    }

    #[test]
    fn a_bad_wait_falls_back_to_the_default() {
        for bad in ["-1", "NaN", "inf", "-inf", "1e300", "x", ""] {
            assert_eq!(wait_of(Some(bad.into())), WAIT, "{bad}");
        }
        assert_eq!(wait_of(None), WAIT);
        assert_eq!((wait_of(Some("0".into())), wait_of(Some("0.25".into()))), (Duration::ZERO, Duration::from_millis(250)));
    }

    #[test]
    fn input_over_the_limit_is_drained_but_not_kept() {
        let mut long = std::io::Cursor::new(vec![b'x'; 5000]);
        assert_eq!(read_capped(&mut long, 100).expect("읽기").len(), 100);
        assert_eq!(long.position(), 5000, "쓰는 쪽의 관이 끊기지 않게 끝까지 받는다");
        assert_eq!(read_capped(&b"{\"a\":1}"[..], 100).expect("읽기"), b"{\"a\":1}");
    }

    fn line_in(input: serde_json::Value, scope: &Scope) -> String {
        let Some(mut record) = make(input.to_string().as_bytes(), scope) else { return "-".into() };
        record.retain(|(k, _)| *k != "t" && *k != "host");
        encode(&record).trim_end().to_string()
    }

    /// 임시 폴더(정리한 경로) 아래 프로젝트 proj(src/a.rs · 그 안의 다른 저장소 vendor/lib)와 그것만 적힌 등록부.
    fn project(name: &str) -> (std::path::PathBuf, String, Scope) {
        let dir = std::env::temp_dir().join(format!("code-lanes-hook-trace-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("proj/src")).unwrap();
        let dir = dir.canonicalize().unwrap();
        for folder in ["proj/.git", "proj/vendor/lib/.git"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        std::fs::write(dir.join("proj/src/a.rs"), "fn a() {}\n").unwrap();
        std::fs::write(dir.join("proj/vendor/lib/b.rs"), "fn b() {}\n").unwrap();
        let root = format!("{}/proj", dir.display());
        let file = dir.join("projects.json");
        std::fs::write(&file, serde_json::json!({"version": 1, "projects": [{"id": "proj-0a1b2c3d", "root": root, "kind": "git", "strict": false, "added": 1, "last_used": 2}]}).to_string()).unwrap();
        let scope = Scope::Roots(roots(file.to_str().unwrap()).expect("등록부"));
        (dir, root, scope)
    }

    fn hook(tool: &str, input: serde_json::Value, cwd: &str) -> serde_json::Value {
        serde_json::json!({"hook_event_name": "PostToolUse", "session_id": "s", "tool_name": tool, "tool_input": input, "cwd": cwd})
    }

    fn parsed(input: serde_json::Value, scope: &Scope) -> Value {
        let text = line_in(input, scope);
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    }

    #[test]
    fn path_in_registered_root_gets_project_id() {
        use serde_json::json;
        let (dir, root, scope) = project("in");
        let got = parsed(hook("Read", json!({"file_path": format!("{root}/src/a.rs")}), "/"), &scope);
        assert_eq!(got["paths"], json!([format!("{root}/src/a.rs")]));
        assert_eq!(got["files"], json!([{"repo": "proj-0a1b2c3d", "path": "src/a.rs"}]));
        assert!(got.get("project").is_none(), "경로가 있으면 project 는 안 적는다");
        // 링크로 들어온 길도 정리한 길로 적는다
        std::os::unix::fs::symlink(&root, dir.join("link")).unwrap();
        let got = parsed(hook("Read", json!({"file_path": format!("{}/link/src/a.rs", dir.display())}), "/"), &scope);
        assert_eq!(got["paths"], json!([format!("{root}/src/a.rs")]));
        // 상대 경로 · 앞머리 cd · 같은 명령에서 정한 변수
        let got = parsed(hook("Bash", json!({"command": format!("cd {root} && cat src/a.rs")}), "/"), &scope);
        assert_eq!(got["paths"], json!([format!("{root}/src/a.rs")]));
        assert_eq!(got["mentions"], json!([{"repo": "proj-0a1b2c3d", "path": "src/a.rs"}]));
        assert_eq!(got["at"], json!({"abs": root, "by": "cd"}));
        let got = parsed(hook("Bash", json!({"command": format!("D={root}; ls $D/src")}), "/"), &scope);
        // 기본 방식과 같이 변수를 정한 자리(뿌리)도 함께 적힌다
        assert_eq!(got["paths"], json!([root.clone(), format!("{root}/src")]));
        assert_eq!(got["mentions"][1], json!({"repo": "proj-0a1b2c3d", "path": "src", "dir": true}));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn path_outside_roots_is_dropped() {
        use serde_json::json;
        let (dir, root, scope) = project("out");
        let outside = dir.to_str().unwrap().to_string();
        // 안이 하나도 없으면 줄이 없다
        assert_eq!(line_in(hook("Read", json!({"file_path": "/etc/hostname"}), &outside), &scope), "-");
        assert_eq!(line_in(hook("Bash", json!({"command": "cat /etc/hostname && cargo test", "description": "d"}), &outside), &scope), "-");
        assert_eq!(line_in(json!({"hook_event_name": "Stop", "session_id": "s", "cwd": outside}), &scope), "-");
        // cwd 가 안이면 줄은 남고 밖 경로만 빠진다
        let got = line_in(hook("Read", json!({"file_path": "/etc/hostname"}), &root), &scope);
        assert!(!got.contains("hostname"), "{got}");
        assert!(got.contains("\"project\":\"proj-0a1b2c3d\""), "{got}");
        // 뿌리 안의 다른 저장소 · 뿌리 밖을 가리키는 링크는 이 프로젝트 것이 아니다
        std::fs::create_dir_all(dir.join("secret")).unwrap();
        std::os::unix::fs::symlink(dir.join("secret"), dir.join("proj/away")).unwrap();
        for path in ["vendor/lib/b.rs", "away/x.txt", "../secret/x.txt"] {
            assert_eq!(line_in(hook("Read", json!({"file_path": format!("{root}/{path}")}), &outside), &scope), "-", "{path}");
        }
        let got = line_in(hook("Bash", json!({"command": format!("cat {root}/src/a.rs {outside}/secret/y")}), &outside), &scope);
        assert!(got.contains("src/a.rs") && !got.contains("secret"), "{got}");
        // 못 읽는 등록부면 뿌리가 없다(→ 아무것도 안 적는다)
        assert!(roots(&format!("{outside}/none.json")).is_none());
        std::fs::write(dir.join("bad.json"), "{\"version\":2,\"projects\":[]}").unwrap();
        assert!(roots(&format!("{outside}/bad.json")).is_none());
        std::fs::write(dir.join("bad.json"), "{").unwrap();
        assert!(roots(&format!("{outside}/bad.json")).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn managed_bash_without_paths_keeps_project_and_place() {
        use serde_json::json;
        let (dir, root, scope) = project("bash");
        let got = parsed(hook("Bash", json!({"command": "cargo test"}), &root), &scope);
        assert_eq!(got["paths"], json!([]));
        assert_eq!(got["at"], json!({"abs": root, "by": "cwd"}));
        assert_eq!(got["project"], "proj-0a1b2c3d");
        assert_eq!(got["test"], true);
        // 밖에서 cd 로 들어가 돌린 것도 그 프로젝트
        let got = parsed(hook("Bash", json!({"command": format!("cd {root}/src && go test ./...")}), "/"), &scope);
        assert_eq!(got["at"], json!({"abs": format!("{root}/src"), "by": "cd"}));
        assert_eq!(got["project"], "proj-0a1b2c3d");
        assert_eq!(got["test"], true);
        let got = parsed(hook("Bash", json!({"command": "ls"}), &root), &scope);
        assert!(got.get("test").is_none());
        // 경로 없는 줄(prompt · done)도 project 를 단다
        let got = parsed(json!({"hook_event_name": "UserPromptSubmit", "session_id": "s", "cwd": root}), &scope);
        assert_eq!(got["project"], "proj-0a1b2c3d");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn managed_default_events_file_is_under_cache() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.to_string());
        let (registry, events) = managed_places(&env(&[("HOME", "/h")])).unwrap();
        assert_eq!(registry, "/h/.config/code-lanes/projects.json");
        assert_eq!(events, "/h/.cache/code-lanes/trace/events.jsonl");
        let (registry, events) = managed_places(&env(&[("HOME", "/h"), ("XDG_CONFIG_HOME", "/c"), ("XDG_CACHE_HOME", "/k")])).unwrap();
        assert_eq!((registry.as_str(), events.as_str()), ("/c/code-lanes/projects.json", "/k/code-lanes/trace/events.jsonl"));
        // XDG 값은 절대 경로일 때만(code-lanesd daemon 과 같은 규칙)
        let (_, events) = managed_places(&env(&[("HOME", "/h"), ("XDG_CACHE_HOME", "rel")])).unwrap();
        assert_eq!(events, "/h/.cache/code-lanes/trace/events.jsonl");
        assert!(managed_places(&env(&[("HOME", "rel")])).is_none());
        assert!(managed_places(&env(&[])).is_none());
    }

    /// 잘라 내기가 파일을 바꿔치기하는 사이에 온 줄은 새 파일에 남는다
    #[test]
    fn a_line_written_while_the_file_is_swapped_is_kept() {
        let (dir, _, _) = project("swap");
        let trace = format!("{}/events.jsonl", dir.display());
        append(&trace, "old\n", false);
        // 다른 훅이 자르는 중 — 이미 읽었고 아직 이름을 안 바꿨다
        let lock = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(format!("{trace}.lock")).unwrap();
        lock.try_lock().unwrap();
        std::fs::write(format!("{trace}.cut"), "kept\n").unwrap();
        let late = std::thread::spawn({
            let trace = trace.clone();
            move || append(&trace, "late\n", false)
        });
        std::thread::sleep(Duration::from_millis(50));
        std::fs::rename(format!("{trace}.cut"), &trace).unwrap();
        drop(lock);
        late.join().unwrap();
        assert_eq!(std::fs::read_to_string(&trace).unwrap(), "kept\nlate\n");
        // 잠금을 끝내 못 얻어도 줄은 쓴다
        let lock = std::fs::File::open(format!("{trace}.lock")).unwrap();
        lock.try_lock().unwrap();
        append(&trace, "stuck\n", false);
        assert_eq!(std::fs::read_to_string(&trace).unwrap(), "kept\nlate\nstuck\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 여럿이 함께 적으며 윗선을 넘겨도 잘라 낸 뒤의 줄은 하나도 안 빠진다
    #[test]
    fn many_writers_across_a_rotation_lose_nothing() {
        let (dir, _, _) = project("many");
        let trace = format!("{}/events.jsonl", dir.display());
        let filler = format!("{}\n", "x".repeat(1023));
        std::fs::write(&trace, filler.repeat(LIMIT as usize / 1024 - 20)).unwrap();
        let writers: Vec<_> = (0..8)
            .map(|w| {
                let trace = trace.clone();
                std::thread::spawn(move || (0..40).for_each(|n| append(&trace, &format!("w{w}-{n} {}\n", "y".repeat(1000)), false)))
            })
            .collect();
        writers.into_iter().for_each(|w| w.join().unwrap());
        let text = std::fs::read_to_string(&trace).unwrap();
        assert!(text.len() < LIMIT as usize, "잘라 냈다");
        let seen: std::collections::HashSet<&str> = text.lines().filter_map(|l| l.split(' ').next()).collect();
        let lost: Vec<String> = (0..8).flat_map(|w| (0..40).map(move |n| format!("w{w}-{n}"))).filter(|mark| !seen.contains(mark.as_str())).collect();
        assert!(lost.is_empty(), "{} 줄이 빠졌다: {lost:?}", lost.len());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn managed_events_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, _, _) = project("mode");
        let trace = format!("{}/cache/code-lanes/trace/events.jsonl", dir.display());
        append(&trace, "{}\n", true);
        append(&trace, "{}\n", true);
        let mode = |p: &str| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(std::fs::read_to_string(&trace).unwrap(), "{}\n{}\n");
        assert_eq!(mode(&trace), 0o600);
        assert_eq!(mode(dirname(&trace)), 0o700);
        let _ = std::fs::remove_dir_all(dir);
    }
}
