//! AI 도구 표 — 도구마다의 설정 파일 자리, 등록된 MCP 항목, 훅 조각, 공식 명령.
//! 환경은 `Env` 로만 받는다(여기와 setup · uninstall · doctor 는 `std::env` 를 읽지 않는다).
//! 여기서는 설정 파일을 읽기만 한다. 고치는 것은 setup.rs · uninstall.rs.
use crate::{files, jsonedit};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// 공식 명령 하나를 기다리는 윗선
const TOOL_LIMIT: Duration = Duration::from_secs(120);

/// setup · uninstall · doctor 가 보는 바깥 세상 전부
#[derive(Debug, Clone)]
pub struct Env {
    pub home: PathBuf,
    /// `$XDG_CONFIG_HOME`(절대 경로만), 없으면 `~/.config`
    pub config: PathBuf,
    /// `$XDG_CACHE_HOME`(절대 경로만), 없으면 `~/.cache`
    pub cache: PathBuf,
    pub vars: HashMap<String, String>,
    /// PATH 의 절대 경로 칸(`tool_dirs`)
    pub path: Vec<PathBuf>,
    /// 지금 도는 code-lanes 가 든 폴더
    pub bin: PathBuf,
    pub cwd: PathBuf,
    pub euid: u32,
}

impl Env {
    /// 빈 값은 없는 것으로 본다
    pub fn var(&self, name: &str) -> Option<&str> {
        self.vars.get(name).map(String::as_str).filter(|v| !v.is_empty())
    }

    /// 우리 설정 폴더 `<설정>/code-lanes`
    pub fn store(&self) -> PathBuf {
        self.config.join("code-lanes")
    }

    fn folder(&self, var: &str, or: &str) -> PathBuf {
        self.var(var).map_or_else(|| self.home.join(or), |d| self.cwd.join(d))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    Claude,
    Codex,
    Gemini,
    Opencode,
}

impl Agent {
    pub const ALL: [Agent; 4] = [Agent::Claude, Agent::Codex, Agent::Gemini, Agent::Opencode];

    /// 명령 이름이자 `--agent` 값
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Gemini => "gemini",
            Agent::Opencode => "opencode",
        }
    }

    pub fn named(name: &str) -> Option<Agent> {
        Agent::ALL.into_iter().find(|a| a.name() == name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    User,
    Project,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Scope::User => "user",
            Scope::Project => "project",
        }
    }

    pub fn named(name: &str) -> Option<Scope> {
        [Scope::User, Scope::Project].into_iter().find(|s| s.name() == name)
    }
}

/// `.git` 이 있는 가장 가까운 윗폴더
pub fn git_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find(|d| d.join(".git").exists()).map(Path::to_path_buf)
}

/// PATH 가운데 도구를 찾을 폴더 — 절대 경로만, 지금 폴더가 든 저장소의 안쪽은 뺀다(저장소가 넣어 둔 프로그램을 돌리지 않게).
/// 집 폴더째 git 으로 두는 사람의 저장소는 제 것이라 빼지 않는다.
pub fn tool_dirs(path: &std::ffi::OsStr, cwd: &Path, home: &Path) -> Vec<PathBuf> {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (at, home) = (real(cwd), real(home));
    let repo = at.ancestors().filter(|d| d.join(".git").exists() && !home.starts_with(d)).last();
    let inside = |d: &Path| repo.is_some_and(|r| d.starts_with(r) || real(d).starts_with(r));
    std::env::split_paths(path).filter(|d| d.is_absolute() && !inside(d)).collect()
}

/// project 범위의 뿌리 — git 저장소 밖이면 지금 폴더(setup 은 그 전에 거절한다)
pub fn project_root(env: &Env) -> PathBuf {
    git_root(&env.cwd).unwrap_or_else(|| env.cwd.clone())
}

/// Claude Code 의 세 파일
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeFiles {
    pub settings: PathBuf,
    /// 사용자 CLAUDE.md
    pub memory: PathBuf,
    /// 전역 파일(MCP 등록 · 비밀 값이 있을 수 있다)
    pub global: PathBuf,
}

/// setup · uninstall · doctor 가 모두 이것만 쓴다
pub fn claude_files(env: &Env) -> ClaudeFiles {
    let moved = env.var("CLAUDE_CONFIG_DIR").map(|d| env.cwd.join(d));
    let dir = moved.clone().unwrap_or_else(|| env.home.join(".claude"));
    let name = if env.var("CLAUDE_CODE_CUSTOM_OAUTH_URL").is_some() { ".claude-custom-oauth.json" } else { ".claude.json" };
    let config = dir.join(".config.json");
    let global = if config.is_file() { config } else { moved.unwrap_or_else(|| env.home.clone()).join(name) };
    ClaudeFiles { settings: dir.join("settings.json"), memory: dir.join("CLAUDE.md"), global }
}

pub fn codex_home(env: &Env) -> PathBuf {
    env.folder("CODEX_HOME", ".codex")
}

pub fn gemini_dir(env: &Env) -> PathBuf {
    env.var("GEMINI_CLI_HOME").map_or_else(|| env.home.clone(), |d| env.cwd.join(d)).join(".gemini")
}

pub fn opencode_dir(env: &Env) -> PathBuf {
    env.config.join("opencode")
}

pub fn executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

pub fn on_path(env: &Env, name: &str) -> Option<PathBuf> {
    env.path.iter().filter(|d| d.is_absolute()).map(|d| d.join(name)).find(|f| executable(f))
}

/// 설정에 적을 실행 파일 자리 — PATH 의 링크가 지금 것을 가리키면 그 링크(판이 올라도 안 바뀌게), 아니면 옆 자리
pub fn exe(env: &Env, name: &str) -> PathBuf {
    let beside = env.bin.join(name);
    let real = std::fs::canonicalize(&beside).ok();
    let linked = env.path.iter().filter(|d| d.is_absolute()).map(|d| d.join(name)).find(|f| real.is_some() && std::fs::canonicalize(f).ok() == real);
    linked.unwrap_or(beside)
}

/// 작은따옴표로 감싼 셸 낱말
pub fn sh_quote(path: &str) -> String {
    format!("'{}'", path.replace('\'', r"'\''"))
}

/// 셸 명령 줄 → 따옴표를 푼 낱말(우리가 쓴 명령 글을 알아보는 데 쓰는 만큼만)
pub fn sh_words(command: &str) -> Vec<String> {
    let (mut words, mut word, mut open) = (Vec::new(), String::new(), false);
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                open = true;
                word.extend(chars.by_ref().take_while(|&c| c != '\''));
            }
            '"' => {
                open = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => word.extend(chars.next()),
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                open = true;
                word.extend(chars.next());
            }
            c if c.is_whitespace() => {
                if open {
                    words.push(std::mem::take(&mut word));
                    open = false;
                }
            }
            c => {
                open = true;
                word.push(c);
            }
        }
    }
    if open {
        words.push(word);
    }
    words
}

/// 화면에 보일 명령 한 줄
pub fn shown(argv: &[String]) -> String {
    let plain = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:".contains(c));
    argv.iter().map(|w| if plain(w) { w.clone() } else { sh_quote(w) }).collect::<Vec<_>>().join(" ")
}

// ---- OpenCode 판 ----

/// PATH 의 opencode 가 든 npm 꾸러미의 큰 판 번호 — 실행하지 않고 안다
pub fn opencode_major(env: &Env) -> Option<u32> {
    let real = std::fs::canonicalize(on_path(env, "opencode")?).ok()?;
    real.ancestors().skip(1).take(4).find_map(|dir| {
        let pkg: Value = serde_json::from_slice(&std::fs::read(dir.join("package.json")).ok()?).ok()?;
        matches!(pkg["name"].as_str(), Some("opencode-ai" | "@opencode/cli")).then(|| major_of(pkg["version"].as_str()?))?
    })
}

/// `2.5.1` · `opencode v2.5.1` → 2
pub fn major_of(version: &str) -> Option<u32> {
    let last = version.split_whitespace().last()?.trim_start_matches('v');
    last.split('.').next()?.parse().ok().filter(|n| (1..100).contains(n))
}

// ---- MCP 항목 읽기 ----

/// 설정 파일에 적힌 `code-lanes` MCP 항목
#[derive(Debug, Clone)]
pub struct Entry {
    pub file: PathBuf,
    /// 명령과 인자
    pub command: Vec<String>,
    /// 항목 전체(JSON 또는 TOML 줄) — 누가 고쳤는지 견준다
    pub raw: String,
    pub enabled: bool,
}

/// 그 도구의 등록 명령이 쓸 수 있는 파일
pub fn mcp_files(env: &Env, a: Agent, s: Scope) -> Vec<PathBuf> {
    let root = project_root(env);
    match (a, s) {
        (Agent::Claude, Scope::User) => vec![claude_files(env).global],
        (Agent::Claude, Scope::Project) => vec![root.join(".mcp.json")],
        (Agent::Codex, Scope::User) => vec![codex_home(env).join("config.toml")],
        (Agent::Codex, Scope::Project) => vec![root.join(".codex/config.toml")],
        (Agent::Gemini, Scope::User) => vec![gemini_dir(env).join("settings.json")],
        (Agent::Gemini, Scope::Project) => vec![root.join(".gemini/settings.json")],
        (Agent::Opencode, Scope::User) => ["opencode.json", "opencode.jsonc"].map(|f| opencode_dir(env).join(f)).to_vec(),
        (Agent::Opencode, Scope::Project) => ["opencode.json", "opencode.jsonc", ".opencode/opencode.json", ".opencode/opencode.jsonc"].map(|f| root.join(f)).to_vec(),
    }
}

/// 빈 파일 · 없는 파일은 None
fn text_of(file: &Path) -> Result<Option<String>, String> {
    let Some(bytes) = files::current(file)? else { return Ok(None) };
    let text = String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8", file.display()))?;
    Ok((!text.trim_start_matches('\u{feff}').trim().is_empty()).then_some(text))
}

fn strings(v: &Value) -> Option<Vec<String>> {
    v.as_array()?.iter().map(|s| s.as_str().map(String::from)).collect()
}

fn json_entry(file: &Path, v: &Value) -> Entry {
    let command = match &v["command"] {
        Value::String(c) => std::iter::once(c.clone()).chain(strings(&v["args"]).unwrap_or_default()).collect(),
        list => strings(list).unwrap_or_default(),
    };
    let enabled = v["enabled"] != json!(false) && v["disabled"] != json!(true);
    Entry { file: file.to_path_buf(), command, raw: v.to_string(), enabled }
}

/// 도구의 설정 파일마다 `code-lanes` 가 있을 수 있는 열쇠 길
pub fn mcp_keys(a: Agent) -> &'static [&'static [&'static str]] {
    match a {
        Agent::Claude | Agent::Gemini => &[&["mcpServers", "code-lanes"]],
        Agent::Opencode => &[&["mcp", "code-lanes"], &["mcp", "servers", "code-lanes"]],
        Agent::Codex => &[],
    }
}

fn dig<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
    path.iter().fold(v, |v, key| &v[*key])
}

/// 그 파일 하나에 적힌 `code-lanes` 항목
pub fn entry_in(a: Agent, file: &Path) -> Result<Option<Entry>, String> {
    let Some(text) = text_of(file)? else { return Ok(None) };
    let unread = |why: String| format!("{}: {why}", file.display());
    if a == Agent::Codex {
        let table = codex_table(&text).map_err(unread)?;
        return Ok(table.map(|t| Entry { file: file.to_path_buf(), command: t.command, raw: t.raw, enabled: t.enabled }));
    }
    let v = jsonedit::read_lenient(&text).map_err(unread)?;
    Ok(mcp_keys(a).iter().map(|k| dig(&v, k)).find(|v| !v.is_null()).map(|found| json_entry(file, found)))
}

/// 그 도구 · 범위에 등록된 항목. 없으면 None, 읽을 수 없으면 Err.
pub fn mcp_entry(env: &Env, a: Agent, s: Scope) -> Result<Option<Entry>, String> {
    for file in mcp_files(env, a, s) {
        if let Some(entry) = entry_in(a, &file)? {
            return Ok(Some(entry));
        }
    }
    Ok(None)
}

/// `file` 을 그 도구의 MCP 설정으로 보는 환경. 설치 때와 다른 설정 폴더 변수로 불려도 적어 둔 파일을 고치려는 것이다.
/// 지금 환경 → 변수 없이 → 파일 자리에서 거꾸로 구한 변수. 어느 것으로도 안 닿으면 None
pub fn env_for(env: &Env, a: Agent, s: Scope, file: &Path) -> Option<Env> {
    let reaches = |e: &Env| mcp_files(e, a, s).iter().any(|f| f == file);
    let (var, folder) = match a {
        Agent::Claude => ("CLAUDE_CONFIG_DIR", file.parent()),
        Agent::Codex => ("CODEX_HOME", file.parent()),
        Agent::Gemini => ("GEMINI_CLI_HOME", file.parent().and_then(Path::parent)),
        // OpenCode 의 자리는 XDG_CONFIG_HOME 에서 나오고 장부도 거기 산다 — 다르면 장부부터 안 보인다
        Agent::Opencode => return reaches(env).then(|| env.clone()),
    };
    let mut unset = env.clone();
    unset.vars.remove(var);
    let derived = folder.and_then(Path::to_str).map(|folder| {
        let mut set = env.clone();
        set.vars.insert(var.to_string(), folder.to_string());
        set
    });
    [Some(env.clone()), Some(unset), derived].into_iter().flatten().find(reaches)
}

// ---- Codex 의 config.toml(TOML 읽개 없이 줄로) ----

pub struct CodexTable {
    pub command: Vec<String>,
    pub raw: String,
    pub enabled: bool,
}

/// `[a."b".c]` → ["a", "b", "c"]
fn header(line: &str) -> Option<Vec<String>> {
    let line = line.trim();
    let inner = line.strip_prefix("[[").or_else(|| line.strip_prefix('['))?;
    let (mut parts, mut part, mut quote) = (Vec::new(), String::new(), None);
    for c in inner.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => part.push(c),
            (None, '"' | '\'') => quote = Some(c),
            (None, '.') => parts.push(std::mem::take(&mut part).trim().to_string()),
            (None, ']') => {
                parts.push(part.trim().to_string());
                return Some(parts);
            }
            (None, c) => part.push(c),
        }
    }
    None
}

/// TOML 글 하나(`"…"` · `'…'`) → (값, 남은 글)
fn toml_string(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    if let Some(rest) = s.strip_prefix('\'') {
        let end = rest.find('\'')?;
        return Some((rest[..end].to_string(), &rest[end + 1..]));
    }
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        match c {
            '\\' if !escaped => escaped = true,
            '"' if !escaped => return Some((serde_json::from_str(&s[..=i]).ok()?, &s[i + 1..])),
            _ => escaped = false,
        }
    }
    None
}

/// 한 줄짜리 문자열 배열
fn toml_array(s: &str) -> Option<Vec<String>> {
    let mut rest = s.trim().strip_prefix('[')?;
    let mut out = Vec::new();
    loop {
        rest = rest.trim_start();
        if let Some(tail) = rest.strip_prefix(']') {
            return (tail.trim().is_empty() || tail.trim().starts_with('#')).then_some(out);
        }
        let (value, after) = toml_string(rest)?;
        out.push(value);
        rest = after.trim_start();
        rest = rest.strip_prefix(',').unwrap_or(rest);
    }
}

/// 우리 표(`[mcp_servers.code-lanes…]`)의 줄. 다른 꼴(inline · 점 열쇠)로 적혀 있으면 Err — 있는데 못 알아보면 안 된다.
pub fn codex_table(text: &str) -> Result<Option<CodexTable>, String> {
    let odd = || "code-lanes is written in a TOML form code-lanes does not read".to_string();
    let mut table: Vec<String> = Vec::new();
    let (mut raw, mut command, mut args, mut enabled, mut found) = (Vec::new(), None, Vec::new(), true, false);
    for line in text.trim_start_matches('\u{feff}').lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if let Some(name) = header(t) {
                table = name;
            }
        }
        let ours = table.len() >= 2 && table[0] == "mcp_servers" && table[1] == "code-lanes";
        if ours {
            raw.push(line);
            found = true;
        }
        if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
            continue;
        }
        let Some((key, value)) = t.split_once('=') else { continue };
        let key = key.trim().replace(['"', '\''], "");
        let inside = table.first().map(String::as_str) == Some("mcp_servers") && table.len() == 1;
        if (table.is_empty() && key.starts_with("mcp_servers") && t.contains("code-lanes")) || (inside && (key == "code-lanes" || key.starts_with("code-lanes."))) {
            return Err(odd());
        }
        if ours && table.len() == 2 {
            match key.as_str() {
                "command" => command = Some(toml_string(value).ok_or_else(odd)?.0),
                "args" => args = toml_array(value).ok_or_else(odd)?,
                "enabled" => enabled = !value.trim().starts_with("false"),
                _ => {}
            }
        }
    }
    if !found {
        return Ok(None);
    }
    while raw.last().is_some_and(|l| l.trim().is_empty()) {
        raw.pop();
    }
    let command = command.into_iter().chain(args).collect();
    Ok(Some(CodexTable { command, raw: raw.join("\n"), enabled }))
}

/// `[hooks.…]` · `[[hooks.…]]` 로 적은 훅이 있는가(`[hooks.state` 는 승인 기록이라 뺀다)
pub fn codex_toml_hooks(text: &str) -> bool {
    let mut table: Vec<String> = Vec::new();
    text.lines().any(|line| {
        let t = line.trim();
        if t.starts_with('[') {
            let Some(name) = header(t) else { return false };
            table = name;
            return table.len() >= 2 && table[0] == "hooks" && table[1] != "state";
        }
        let key = t.split('=').next().unwrap_or("").trim();
        (table.is_empty() && (key == "hooks" || key.starts_with("hooks.")) && !key.starts_with("hooks.state")) || (table == ["hooks"] && !t.is_empty() && !t.starts_with('#') && !key.starts_with("state"))
    })
}

/// 설치가 쓸 수 있는 정해진 자리 모두(user 와, git 저장소 안이면 project). project 자리에는 그 뿌리를 붙인다
pub fn known_files(env: &Env) -> Vec<(PathBuf, Option<PathBuf>)> {
    let root = git_root(&env.cwd);
    let mut out = vec![(claude_files(env).memory, None)];
    if let Some(root) = &root {
        out.push((root.join("CLAUDE.local.md"), Some(root.clone())));
    }
    let mut scopes = vec![(Scope::User, None)];
    if root.is_some() {
        scopes.push((Scope::Project, root));
    }
    for a in Agent::ALL {
        for (s, root) in &scopes {
            let files = std::iter::once(hook_plan(env, a, *s, false).0).chain(mcp_files(env, a, *s));
            out.extend(files.map(|f| (f, root.clone())));
        }
    }
    out
}

// ---- 상태 ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpState {
    Absent,
    Ours,
    /// 남의 항목 — 실행 파일 이름만(인자에는 비밀 값이 있을 수 있다)
    Theirs(String),
    Unknown(String),
}

/// 우리가 넣었을 명령인가 — 지금 자리, 장부에 적힌 옛 자리, project 범위의 `code-lanes mcp`
pub fn is_our_server(env: &Env, a: Agent, s: Scope, command: &[String]) -> bool {
    let [program, verb] = command else { return false };
    if verb != "mcp" {
        return false;
    }
    let program = Path::new(program);
    let recorded = || {
        files::load(env).is_ok_and(|m| m.items.iter().any(|i| i.agent == a && i.kind == files::ItemKind::Mcp && Path::new(&i.command) == program))
    };
    program == exe(env, "code-lanes") || program == env.bin.join("code-lanes") || (s == Scope::Project && program == Path::new("code-lanes")) || recorded()
}

fn judge(env: &Env, a: Agent, s: Scope, entry: Result<Option<Entry>, String>) -> McpState {
    match entry {
        Err(why) => McpState::Unknown(why),
        Ok(None) => McpState::Absent,
        Ok(Some(e)) if is_our_server(env, a, s, &e.command) => McpState::Ours,
        Ok(Some(e)) => {
            let name = e.command.first().and_then(|c| Path::new(c).file_name()).map(|n| n.to_string_lossy().into_owned());
            McpState::Theirs(name.unwrap_or_else(|| "an unknown server".into()))
        }
    }
}

pub fn mcp_state(env: &Env, a: Agent, s: Scope) -> McpState {
    judge(env, a, s, mcp_entry(env, a, s))
}

/// Claude 의 local(기본) 범위 — 전역 파일의 `projects.<뿌리>.mcpServers.code-lanes`
fn claude_local(env: &Env) -> Result<Option<Entry>, String> {
    let file = claude_files(env).global;
    let Some(text) = text_of(&file)? else { return Ok(None) };
    let v = jsonedit::read_lenient(&text).map_err(|why| format!("{}: {why}", file.display()))?;
    let found = &v["projects"][project_root(env).to_string_lossy().as_ref()]["mcpServers"]["code-lanes"];
    Ok((!found.is_null()).then(|| json_entry(&file, found)))
}

/// 지금 저장소에서 도구가 실제로 쓸 항목(가까운 범위가 이긴다). 꺼 둔 것은 Unknown — 엄격 모드가 막지 않게.
pub fn effective_state(env: &Env, a: Agent) -> McpState {
    let local = if a == Agent::Claude { claude_local(env) } else { Ok(None) };
    let project = || if git_root(&env.cwd).is_some() && a != Agent::Codex { mcp_entry(env, a, Scope::Project) } else { Ok(None) };
    let (scope, entry) = match local {
        Ok(None) => match project() {
            Ok(None) => (Scope::User, mcp_entry(env, a, Scope::User)),
            found => (Scope::Project, found),
        },
        found => (Scope::User, found),
    };
    if matches!(&entry, Ok(Some(e)) if !e.enabled) {
        return McpState::Unknown("the code-lanes server is turned off".into());
    }
    judge(env, a, scope, entry)
}

/// 우리가 넣은 뒤의 꼴 그대로인가
pub fn entry_unchanged(env: &Env, item: &files::Item) -> bool {
    item.entry.is_some() && mcp_entry(env, item.agent, item.scope).ok().flatten().map(|e| e.raw) == item.entry
}

// ---- 공식 명령 ----

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|w| (*w).to_string()).collect()
}

/// 등록 명령. Err = 손으로 해야 하는 까닭. `opencode` = OpenCode 의 큰 판 번호
pub fn add_argv_for(env: &Env, a: Agent, s: Scope, opencode: Option<u32>) -> Result<Vec<String>, String> {
    let m = match s {
        Scope::User => exe(env, "code-lanes").to_str().ok_or("the code-lanes path is not UTF-8")?.to_string(),
        // 저장소에 남는 파일에는 이 기계의 경로를 적지 않는다
        Scope::Project => "code-lanes".to_string(),
    };
    let mut argv = match (a, s) {
        (Agent::Claude, _) => words(&["claude", "mcp", "add", "--transport", "stdio", "--scope", s.name(), "code-lanes", "--"]),
        (Agent::Codex, Scope::Project) => return Err("`codex mcp add` has no project scope".into()),
        (Agent::Codex, Scope::User) => {
            let mut argv = words(&["codex", "mcp", "add"]);
            // Codex 는 MCP 서버에 XDG_* 를 안 넘긴다 — 바꿔 쓸 때만 붙인다(안 붙이면 서버가 둘 뜬다)
            for (name, now, usual) in [("XDG_CONFIG_HOME", &env.config, ".config"), ("XDG_CACHE_HOME", &env.cache, ".cache")] {
                if env.var(name).is_some() && *now != env.home.join(usual) {
                    argv.push("--env".into());
                    argv.push(format!("{name}={}", now.display()));
                }
            }
            argv.extend(words(&["code-lanes", "--"]));
            argv
        }
        (Agent::Gemini, _) => words(&["gemini", "mcp", "add", "--scope", s.name(), "--transport", "stdio", "code-lanes"]),
        (Agent::Opencode, _) => match (opencode, s) {
            (Some(1), Scope::User) => words(&["opencode", "mcp", "add", "code-lanes", "--"]),
            (Some(1), Scope::Project) => return Err("OpenCode 1.x `mcp add` only writes the user config".into()),
            // 2.x 는 --global 이 없으면 지금 폴더에 쓴다
            (Some(2), Scope::User) => words(&["opencode", "mcp", "add", "--global", "code-lanes", "--"]),
            (Some(2), Scope::Project) => words(&["opencode", "mcp", "add", "code-lanes", "--"]),
            // 판을 묻지 못한 까닭이 PATH 에 없어서면 다른 도구(codex · gemini)처럼 그렇게 말한다
            _ if on_path(env, "opencode").is_none() => return Err("`opencode` is not on PATH".into()),
            _ => return Err("cannot tell which OpenCode version this is".into()),
        },
    };
    argv.push(m);
    argv.push("mcp".into());
    Ok(argv)
}

#[cfg(test)]
fn add_argv(env: &Env, a: Agent, s: Scope) -> Result<Vec<String>, String> {
    let major = if a == Agent::Opencode { opencode_major(env) } else { None };
    add_argv_for(env, a, s, major)
}

pub fn remove_argv(a: Agent, s: Scope) -> Option<Vec<String>> {
    match a {
        Agent::Claude => Some(words(&["claude", "mcp", "remove", "code-lanes", "--scope", s.name()])),
        Agent::Codex => Some(words(&["codex", "mcp", "remove", "code-lanes"])),
        Agent::Gemini => Some(words(&["gemini", "mcp", "remove", "code-lanes", "--scope", s.name()])),
        Agent::Opencode => None,
    }
}

/// 도구를 `env` 의 환경만으로 띄운다(진짜 환경은 물려주지 않는다). → (종료값, `keep` 이면 표준 출력)
/// 표준 오류 · 출력에는 비밀 값이 섞일 수 있어 화면에 옮기지 않는다. 결과는 늘 파일을 다시 읽어 확인한다.
pub fn run_tool(env: &Env, argv: &[String], cwd: &Path, keep: bool) -> Result<(Option<i32>, String), String> {
    let (name, rest) = argv.split_first().ok_or("empty command")?;
    let program = on_path(env, name).ok_or_else(|| format!("`{name}` is not on PATH"))?;
    let path = std::env::join_paths(&env.path).map_err(|e| e.to_string())?;
    let mut command = Command::new(program);
    command.args(rest).current_dir(cwd).env_clear().envs(&env.vars).env("HOME", &env.home).env("PATH", path);
    command.stdin(Stdio::null()).stderr(Stdio::null()).stdout(if keep { Stdio::piped() } else { Stdio::null() });
    let mut child = command.spawn().map_err(|e| format!("`{name}` did not start: {e}"))?;
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(mut out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut text = [0u8; 4096];
            let n = out.read(&mut text).unwrap_or(0);
            let _ = tx.send(String::from_utf8_lossy(&text[..n]).into_owned());
        });
    }
    let begun = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if begun.elapsed() >= TOOL_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("`{name}` did not finish in {}s", TOOL_LIMIT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    // 도구가 남긴 뒷일이 출력을 쥐고 있어도 기다리지 않는다
    let out = if keep { rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default() } else { String::new() };
    Ok((status.code(), out))
}

/// git 이 `file` 을 추적하는가. 가장 가까운 있는 폴더에서 물어 안쪽 저장소(submodule)의 것도 본다
pub fn git_tracks(env: &Env, file: &Path) -> Result<bool, String> {
    let dir = file.ancestors().skip(1).find(|d| d.is_dir()).ok_or("its folder cannot be found")?;
    let rest = file.strip_prefix(dir).ok().and_then(Path::to_str).ok_or("its path is not UTF-8")?;
    // 부른 쪽의 GIT_DIR 따위가 다른 저장소를 보게 하지 않는다
    let mut env = env.clone();
    env.vars.retain(|name, _| !name.starts_with("GIT_"));
    let mut argv = words(&["git", "--literal-pathspecs", "-c", "core.fsmonitor=false", "ls-files", "--error-unmatch", "--"]);
    argv.push(rest.to_string());
    match run_tool(&env, &argv, dir, false)?.0 {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err("git could not say whether it is tracked".into()),
    }
}

// ---- 훅 ----

/// 훅 명령 글 — 판이 올라도 바꾸지 않는다(Codex 는 바뀌면 다시 승인받아야 한다)
pub fn hook_command(env: &Env, a: Agent, verb: &str) -> String {
    hook_text(&exe(env, "code-lanes-hook").to_string_lossy(), a, verb)
}

/// `h` 자리의 `code-lanes-hook` 으로 적는 글
pub fn hook_text(h: &str, a: Agent, verb: &str) -> String {
    let h = sh_quote(h);
    match (verb, a) {
        ("trace", _) => format!("{h} trace --managed"),
        // 실행 파일이 없어져도 도구를 막지 않게 — 그래서 Gemini 의 막기는 JSON 으로만 된다
        (_, Agent::Gemini) => format!("{h} assist --agent gemini --managed 2>/dev/null || true"),
        _ => format!("{h} assist --agent {} --managed", a.name()),
    }
}

fn group(matcher: Option<&str>, command: &str, timeout: u32) -> String {
    let matcher = matcher.map(|m| format!("\"matcher\":{},", json!(m))).unwrap_or_default();
    format!("{{{matcher}\"hooks\":[{{\"type\":\"command\",\"command\":{},\"timeout\":{timeout}}}]}}", json!(command))
}

/// 훅 파일과 거기 끼울 (사건, 그룹). OpenCode 는 파일 하나가 통째로 우리 것이라 그룹이 없다.
pub fn hook_plan(env: &Env, a: Agent, s: Scope, strict: bool) -> (PathBuf, Vec<(&'static str, String)>) {
    let root = project_root(env);
    let user = s == Scope::User;
    let file = match a {
        Agent::Claude if user => claude_files(env).settings,
        Agent::Claude => root.join(".claude/settings.local.json"),
        Agent::Codex if user => codex_home(env).join("hooks.json"),
        Agent::Codex => root.join(".codex/hooks.json"),
        Agent::Gemini if user => gemini_dir(env).join("settings.json"),
        Agent::Gemini => root.join(".gemini/settings.json"),
        Agent::Opencode if user => opencode_dir(env).join("plugins/code-lanes.js"),
        Agent::Opencode => root.join(".opencode/plugins/code-lanes.js"),
    };
    let assist = hook_command(env, a, "assist");
    let groups = match a {
        Agent::Claude => {
            let trace = group(None, &hook_command(env, a, "trace"), 5);
            let mut groups = vec![("PreToolUse", group(Some("Grep|Glob|Read|Bash"), &assist, 2)), ("PreToolUse", group(Some("mcp__code-lanes__.*"), &assist, 2))];
            groups.extend(["PostToolUse", "UserPromptSubmit", "Stop", "SubagentStart", "SubagentStop"].map(|e| (e, trace.clone())));
            groups
        }
        Agent::Codex => vec![("PreToolUse", group(Some("Bash"), &assist, 5)), ("PreToolUse", group(Some("mcp__code[-_]lanes__.*"), &assist, 5))],
        Agent::Gemini => {
            // timeout 은 ms
            let mut groups = vec![("AfterTool", group(Some("grep_search|glob|read_file|run_shell_command|mcp_code-lanes_"), &assist, 2000))];
            if strict {
                groups.push(("BeforeTool", group(Some("grep_search|glob|run_shell_command"), &assist, 2000)));
            }
            groups
        }
        Agent::Opencode => Vec::new(),
    };
    (file, groups)
}

/// OpenCode plugin 파일 글 — `<H>` 만 넣는다
pub fn plugin_text(env: &Env) -> String {
    let h = json!(exe(env, "code-lanes-hook").to_string_lossy()).to_string();
    include_str!("opencode_plugin.js").replace("\"__CODE_LANES_HOOK__\"", &h)
}

/// 손으로 넣을 때 보여 줄 MCP 등록 글 — 기존 파일 내용은 옮기지 않는다
pub fn manual_mcp(env: &Env, a: Agent, s: Scope, opencode: Option<u32>) -> String {
    let m = if s == Scope::User { exe(env, "code-lanes").to_string_lossy().into_owned() } else { "code-lanes".to_string() };
    let file = mcp_files(env, a, s).swap_remove(0);
    let body = match a {
        Agent::Claude => json!({"mcpServers": {"code-lanes": {"type": "stdio", "command": m, "args": ["mcp"]}}}).to_string(),
        Agent::Gemini => json!({"mcpServers": {"code-lanes": {"command": m, "args": ["mcp"]}}}).to_string(),
        Agent::Codex => format!("[mcp_servers.code-lanes]\n  command = {}\n  args = [\"mcp\"]", json!(m)),
        Agent::Opencode if opencode == Some(2) => json!({"mcp": {"servers": {"code-lanes": {"type": "local", "command": [m, "mcp"]}}}}).to_string(),
        Agent::Opencode => json!({"mcp": {"code-lanes": {"type": "local", "command": [m, "mcp"]}}}).to_string(),
    };
    format!("  add to {}:\n  {body}", file.display())
}

/// 손으로 넣을 때 보여 줄 훅 글
pub fn manual_hooks(env: &Env, a: Agent, s: Scope, strict: bool) -> String {
    let (file, groups) = hook_plan(env, a, s, strict);
    if a == Agent::Opencode {
        return format!("  code-lanes did not write the plugin file {}", file.display());
    }
    let mut events: Vec<(&str, Vec<String>)> = Vec::new();
    for (event, group) in groups {
        match events.iter_mut().find(|(e, _)| *e == event) {
            Some((_, list)) => list.push(group),
            None => events.push((event, vec![group])),
        }
    }
    let body: Vec<String> = events.iter().map(|(event, list)| format!("\"{event}\": [{}]", list.join(", "))).collect();
    format!("  add to {}:\n  {{\"hooks\": {{{}}}}}", file.display(), body.join(", "))
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    /// 시험용 임시 홈 — 끝나면 지운다. 진짜 HOME 은 물려받지 않는다.
    pub struct Sandbox {
        pub dir: PathBuf,
        pub env: Env,
    }

    impl Sandbox {
        pub fn new(name: &str) -> Sandbox {
            let dir = std::env::temp_dir().join(format!("code-lanes-setup-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for sub in ["home", "bin", "tools", "work"] {
                std::fs::create_dir_all(dir.join(sub)).expect("임시 폴더");
            }
            let home = dir.join("home");
            assert!(home != Path::new("/root") && std::env::var_os("HOME").is_none_or(|real| home != Path::new(&real)), "진짜 홈에서 시험하지 않는다");
            let env = Env {
                config: home.join(".config"),
                cache: home.join(".cache"),
                vars: HashMap::from([("HOME".to_string(), home.to_string_lossy().into_owned())]),
                path: vec![dir.join("tools")],
                bin: dir.join("bin"),
                cwd: dir.join("work"),
                euid: std::fs::metadata(&dir).expect("정보").uid(),
                home,
            };
            Sandbox { dir, env }
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

}

#[cfg(test)]
mod tests {
    use super::testing::Sandbox;
    use super::*;

    fn words(argv: Result<Vec<String>, String>) -> String {
        argv.expect("argv").join(" | ")
    }

    /// 저장소가 PATH 에 든 제 폴더로 우리에게 프로그램을 돌리게 하지 못한다
    #[test]
    fn tools_never_come_from_the_repository_we_stand_in() {
        let sb = Sandbox::new("tool-dirs");
        let repo = sb.env.home.join("code/repo");
        for d in ["node_modules/.bin", "sub/inner/bin", "sub/inner/.git", ".git"] {
            std::fs::create_dir_all(repo.join(d)).expect("폴더");
        }
        std::os::unix::fs::symlink(repo.join("node_modules/.bin"), sb.dir.join("linked")).expect("링크");
        let user = sb.env.home.join(".local/bin");
        std::fs::create_dir_all(&user).expect("폴더");
        let path = std::env::join_paths([repo.join("node_modules/.bin"), "bin".into(), PathBuf::new(), sb.dir.join("linked"), repo.join("sub/inner/bin"), user.clone(), "/usr/bin".into()]).expect("PATH");
        let own = [user, PathBuf::from("/usr/bin")];
        assert_eq!(tool_dirs(&path, &repo.join("sub/inner"), &sb.env.home), own, "안긴 저장소에 서 있으면 바깥 저장소도 뺀다");
        assert_eq!(tool_dirs(&path, &repo, &sb.env.home), own);
        // 저장소 밖이거나, 집 폴더째 git 이면 거르지 않는다
        assert_eq!(tool_dirs(&path, &sb.dir, &sb.env.home).len(), 5);
        std::fs::remove_dir_all(repo.join(".git")).expect("지우기");
        std::fs::remove_dir_all(repo.join("sub/inner/.git")).expect("지우기");
        std::fs::create_dir_all(sb.env.home.join(".git")).expect("폴더");
        assert_eq!(tool_dirs(&path, &repo, &sb.env.home).len(), 5);
    }

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("폴더")).expect("폴더");
        std::fs::write(path, text).expect("쓰기");
    }

    /// PATH 의 opencode 가 그 판의 npm 꾸러미를 가리키게
    fn opencode(sb: &Sandbox, name: &str, version: &str) {
        let pkg = sb.dir.join(format!("pkg-{version}"));
        put(&pkg.join("package.json"), &format!("{{\"name\":\"{name}\",\"version\":\"{version}\"}}"));
        put(&pkg.join("bin/opencode.exe"), "#!/bin/sh\n");
        std::fs::set_permissions(pkg.join("bin/opencode.exe"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("권한");
        let link = sb.dir.join("tools/opencode");
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(pkg.join("bin/opencode.exe"), link).expect("링크");
    }

    #[test]
    fn add_argv_matches_table() {
        let mut sb = Sandbox::new("argv");
        let m = sb.env.bin.join("code-lanes").to_string_lossy().into_owned();
        let argv = |env: &Env, a, s| words(add_argv(env, a, s));
        assert_eq!(argv(&sb.env, Agent::Claude, Scope::User), format!("claude | mcp | add | --transport | stdio | --scope | user | code-lanes | -- | {m} | mcp"));
        assert_eq!(argv(&sb.env, Agent::Claude, Scope::Project), "claude | mcp | add | --transport | stdio | --scope | project | code-lanes | -- | code-lanes | mcp");
        assert_eq!(argv(&sb.env, Agent::Codex, Scope::User), format!("codex | mcp | add | code-lanes | -- | {m} | mcp"));
        assert!(add_argv(&sb.env, Agent::Codex, Scope::Project).is_err());
        assert_eq!(argv(&sb.env, Agent::Gemini, Scope::User), format!("gemini | mcp | add | --scope | user | --transport | stdio | code-lanes | {m} | mcp"));
        assert_eq!(argv(&sb.env, Agent::Gemini, Scope::Project), "gemini | mcp | add | --scope | project | --transport | stdio | code-lanes | code-lanes | mcp");
        assert_eq!(add_argv(&sb.env, Agent::Opencode, Scope::User), Err("`opencode` is not on PATH".into()), "PATH 에 없으면 codex · gemini 처럼 그렇게 말한다");
        // PATH 에는 있는데 판을 모르면(꾸러미를 못 알아봄) 판을 모른다고 말한다
        opencode(&sb, "not-opencode", "9.9.9");
        assert_eq!(add_argv(&sb.env, Agent::Opencode, Scope::User), Err("cannot tell which OpenCode version this is".into()), "판을 모르면 손으로");
        opencode(&sb, "opencode-ai", "1.19.6");
        assert_eq!(argv(&sb.env, Agent::Opencode, Scope::User), format!("opencode | mcp | add | code-lanes | -- | {m} | mcp"));
        assert!(add_argv(&sb.env, Agent::Opencode, Scope::Project).is_err(), "V1 은 늘 전역");
        opencode(&sb, "@opencode/cli", "2.5.1");
        assert_eq!(argv(&sb.env, Agent::Opencode, Scope::User), format!("opencode | mcp | add | --global | code-lanes | -- | {m} | mcp"));
        assert_eq!(argv(&sb.env, Agent::Opencode, Scope::Project), "opencode | mcp | add | code-lanes | -- | code-lanes | mcp");
        // Codex 는 XDG_* 를 안 넘긴다 — 바꿔 쓸 때만 붙인다
        sb.env.vars.insert("XDG_CONFIG_HOME".into(), "/x/cfg".into());
        sb.env.vars.insert("XDG_CACHE_HOME".into(), sb.env.home.join(".cache").to_string_lossy().into_owned());
        sb.env.config = "/x/cfg".into();
        assert_eq!(argv(&sb.env, Agent::Codex, Scope::User), format!("codex | mcp | add | --env | XDG_CONFIG_HOME=/x/cfg | code-lanes | -- | {m} | mcp"));

        assert_eq!(remove_argv(Agent::Claude, Scope::Project).expect("argv").join(" "), "claude mcp remove code-lanes --scope project");
        assert_eq!(remove_argv(Agent::Codex, Scope::User).expect("argv").join(" "), "codex mcp remove code-lanes");
        assert_eq!(remove_argv(Agent::Gemini, Scope::User).expect("argv").join(" "), "gemini mcp remove code-lanes --scope user");
        assert_eq!(remove_argv(Agent::Opencode, Scope::User), None);
    }

    #[test]
    fn exe_prefers_the_path_link_to_the_same_file() {
        let sb = Sandbox::new("link");
        put(&sb.env.bin.join("code-lanes-hook"), "x");
        assert_eq!(exe(&sb.env, "code-lanes-hook"), sb.env.bin.join("code-lanes-hook"));
        std::os::unix::fs::symlink(sb.env.bin.join("code-lanes-hook"), sb.dir.join("tools/code-lanes-hook")).expect("링크");
        assert_eq!(exe(&sb.env, "code-lanes-hook"), sb.dir.join("tools/code-lanes-hook"));
    }

    #[test]
    fn ours_is_exact_path_or_recorded() {
        let sb = Sandbox::new("ours");
        let m = sb.env.bin.join("code-lanes").to_string_lossy().into_owned();
        let global = claude_files(&sb.env).global;
        let entry = |cmd: &str| format!("{{\"mcpServers\":{{\"code-lanes\":{{\"type\":\"stdio\",\"command\":\"{cmd}\",\"args\":[\"mcp\"],\"env\":{{}}}}}}}}");
        let state = || mcp_state(&sb.env, Agent::Claude, Scope::User);
        assert!(matches!(state(), McpState::Absent));
        put(&global, "{\"mcpServers\":{}}");
        assert!(matches!(state(), McpState::Absent));
        put(&global, &entry(&m));
        assert!(matches!(state(), McpState::Ours));
        put(&global, &entry("/old/code-lanes"));
        assert!(matches!(state(), McpState::Theirs(_)), "적힌 적 없는 옛 경로");
        let mut record = files::load(&sb.env).expect("장부");
        record.items.push(files::Item { agent: Agent::Claude, kind: files::ItemKind::Mcp, scope: Scope::User, root: None, file: global.clone(), command: "/old/code-lanes".into(), entry: None, splices: Vec::new() });
        files::save(&record, &sb.env).expect("저장");
        assert!(matches!(state(), McpState::Ours));
        put(&global, &entry("/other/code-lanes"));
        let McpState::Theirs(who) = state() else { panic!("남의 것") };
        assert_eq!(who, "code-lanes", "남의 항목은 실행 파일 이름만 말한다(인자에 비밀이 있을 수 있다)");
        put(&global, "{ broken");
        assert!(matches!(state(), McpState::Unknown(_)));
    }

    #[test]
    fn every_tool_entry_is_read_from_its_file() {
        let sb = Sandbox::new("entries");
        let m = sb.env.bin.join("code-lanes").to_string_lossy().into_owned();
        put(&sb.env.cwd.join(".git/HEAD"), "ref\n");
        let codex = sb.env.home.join(".codex/config.toml");
        let state = |a, s| mcp_state(&sb.env, a, s);
        put(&codex, &format!("model = \"x\"\n\n[mcp_servers.code-lanes]\ncommand = \"{m}\"\nargs = [\"mcp\"]\n\n[mcp_servers.code-lanes.env]\nXDG_CACHE_HOME = \"/y\"\n\n[other]\n"));
        assert!(matches!(state(Agent::Codex, Scope::User), McpState::Ours));
        put(&codex, &format!("[mcp_servers.\"code-lanes\"]\ncommand = '{m}'\nargs = [ 'mcp' ]\n"));
        assert!(matches!(state(Agent::Codex, Scope::User), McpState::Ours), "글자 그대로 따옴표");
        for shape in ["mcp_servers = { code-lanes = { command = \"x\" } }\n", "mcp_servers.code-lanes.command = \"x\"\n", "[mcp_servers]\ncode-lanes = { command = \"x\" }\n", "[mcp_servers.code-lanes]\ncommand = \"x\"\nargs = [\n  \"mcp\"\n]\n"] {
            put(&codex, shape);
            assert!(matches!(state(Agent::Codex, Scope::User), McpState::Unknown(_)), "{shape}");
        }
        put(&codex, "[mcp_servers.other]\ncommand = \"x\"\n# mcp_servers.code-lanes\n");
        assert!(matches!(state(Agent::Codex, Scope::User), McpState::Absent));

        put(&sb.env.home.join(".gemini/settings.json"), &format!("// c\n{{\"mcpServers\":{{\"code-lanes\":{{\"command\":\"{m}\",\"args\":[\"mcp\"]}}}}}}"));
        assert!(matches!(state(Agent::Gemini, Scope::User), McpState::Ours));
        put(&sb.env.cwd.join(".gemini/settings.json"), "{\"mcpServers\":{\"code-lanes\":{\"command\":\"code-lanes\",\"args\":[\"mcp\"]}}}");
        assert!(matches!(state(Agent::Gemini, Scope::Project), McpState::Ours), "project 는 PATH 의 code-lanes");

        for shape in [format!("{{\"mcp\":{{\"code-lanes\":{{\"type\":\"local\",\"command\":[\"{m}\",\"mcp\"]}}}},}}"), format!("{{\"mcp\":{{\"servers\":{{\"code-lanes\":{{\"type\":\"local\",\"command\":[\"{m}\",\"mcp\"]}}}}}}}}")] {
            put(&sb.env.config.join("opencode/opencode.jsonc"), &shape);
            assert!(matches!(state(Agent::Opencode, Scope::User), McpState::Ours), "{shape}");
        }
        // Claude local(기본) 범위의 남의 항목은 user 항목을 가린다
        put(&claude_files(&sb.env).global, &format!("{{\"mcpServers\":{{\"code-lanes\":{{\"command\":\"{m}\",\"args\":[\"mcp\"]}}}},\"projects\":{{\"{}\":{{\"mcpServers\":{{\"code-lanes\":{{\"command\":\"/z\"}}}}}}}}}}", sb.env.cwd.display()));
        assert!(matches!(state(Agent::Claude, Scope::User), McpState::Ours));
        assert!(matches!(effective_state(&sb.env, Agent::Claude), McpState::Theirs(_)));
        put(&claude_files(&sb.env).global, "{}");
        put(&codex, &format!("[mcp_servers.code-lanes]\ncommand = \"{m}\"\nargs = [\"mcp\"]\nenabled = false\n"));
        assert!(matches!(effective_state(&sb.env, Agent::Codex), McpState::Unknown(_)), "꺼 둔 것은 쓸 수 없다");
    }

    #[test]
    fn claude_files_follow_config_dir() {
        let mut sb = Sandbox::new("claude-files");
        let home = sb.env.home.clone();
        let got = claude_files(&sb.env);
        assert_eq!((got.settings, got.memory, got.global), (home.join(".claude/settings.json"), home.join(".claude/CLAUDE.md"), home.join(".claude.json")));
        put(&home.join(".claude/.config.json"), "{}");
        assert_eq!(claude_files(&sb.env).global, home.join(".claude/.config.json"));
        let moved = sb.dir.join("cfg");
        sb.env.vars.insert("CLAUDE_CONFIG_DIR".into(), moved.to_string_lossy().into_owned());
        let got = claude_files(&sb.env);
        assert_eq!((got.settings, got.global), (moved.join("settings.json"), moved.join(".claude.json")));
        sb.env.vars.insert("CLAUDE_CODE_CUSTOM_OAUTH_URL".into(), "http://x".into());
        assert_eq!(claude_files(&sb.env).global, moved.join(".claude-custom-oauth.json"));
        put(&moved.join(".config.json"), "{}");
        assert_eq!(claude_files(&sb.env).global, moved.join(".config.json"));
    }

    #[test]
    fn sh_quote_handles_space_and_quote() {
        assert_eq!(sh_quote("/a/b"), "'/a/b'");
        assert_eq!(sh_quote("/a b/c'd"), r"'/a b/c'\''d'");
        for path in ["/a b/c'd", "/x/$HOME/`id`/\"q\"/;&|", "/한글 폴더/code-lanes-hook", "''"] {
            let out = std::process::Command::new("sh").args(["-c", &format!("printf %s {}", sh_quote(path))]).output().expect("sh");
            assert_eq!(String::from_utf8_lossy(&out.stdout), path);
            assert_eq!(sh_words(&sh_quote(path)).first().map(String::as_str), Some(path));
        }
    }

    /// plugin 을 node 로 불러 본다(없거나 18 보다 낡은 기계에서는 건너뛴다). 가짜 훅은 늘 글을 돌려준다
    #[test]
    fn plugin_skips_inherited_names_and_leaves_no_timer() {
        let node = std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join("node")).find(|f| executable(f)));
        let version = |f: &PathBuf| Command::new(f).arg("--version").output().ok().and_then(|o| major_of(&String::from_utf8_lossy(&o.stdout)));
        let Some(node) = node.filter(|f| version(f).is_some_and(|v| v >= 18)) else { return eprintln!("node 가 없어 건너뜀") };
        let sb = Sandbox::new("plugin");
        // 이 프로세스가 쓰기 손잡이를 쥔 파일은 못 돌린다(Text file busy) — 베낀 것을 돌린다
        put(&sb.dir.join("hook.sh"), "#!/bin/sh\ncat >/dev/null\necho '{\"hint\":\"H\"}'\n");
        std::fs::set_permissions(sb.dir.join("hook.sh"), PermissionsExt::from_mode(0o755)).expect("권한");
        assert!(Command::new("cp").arg("-p").arg(sb.dir.join("hook.sh")).arg(sb.env.bin.join("code-lanes-hook")).status().expect("cp").success());
        // 바쁜 기계에서 훅이 늦어 글이 빠지지 않게 윗선만 늘린다
        let text = plugin_text(&sb.env).replace("const LIMIT_MS = 250", "const LIMIT_MS = 20000");
        assert!(text.contains("= 20000"));
        put(&sb.dir.join("plugin.mjs"), &text);
        put(&sb.dir.join("check.mjs"), r#"
import plugin from "./plugin.mjs"
const said = {}
const one = await plugin.server({ directory: "/r" })
for (const tool of ["grep", "constructor", "toString", "__proto__", "write"]) {
  const out = { output: "" }
  await one["tool.execute.after"]({ tool, args: { pattern: "x" }, sessionID: "s" }, out)
  said[tool === "__proto__" ? "proto" : tool] = out.output.trim()
}
const timers = new Set()
const [set, clear] = [globalThis.setTimeout, globalThis.clearTimeout]
globalThis.setTimeout = (...a) => { const t = set(...a); timers.add(t); return t }
globalThis.clearTimeout = (t) => { timers.delete(t); clear(t) }
const hooks = {}
const get = async () => ({ location: { directory: "/r" } })
await plugin.setup({ tool: { hook: async (name, f) => { hooks[name] = f } }, session: { get } })
const event = { tool: "grep", input: { pattern: "x" }, sessionID: "s", result: { content: [] } }
await hooks["execute.after"](event)
said.two = event.result.content.map((c) => c.text).join()
said.timers = timers.size
console.log(JSON.stringify(said))
process.exit(0)
"#);
        let out = Command::new(node).arg(sb.dir.join("check.mjs")).output().expect("node");
        let said: Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stderr)));
        assert_eq!(said, json!({"grep": "H", "constructor": "", "toString": "", "proto": "", "write": "", "two": "H", "timers": 0}));
    }

    #[test]
    fn hook_plan_matches_table() {
        let sb = Sandbox::new("plan");
        put(&sb.env.cwd.join(".git/HEAD"), "ref\n");
        let h = sh_quote(&sb.env.bin.join("code-lanes-hook").to_string_lossy());
        let brief = |a, s, strict| {
            let (file, groups) = hook_plan(&sb.env, a, s, strict);
            let lines: Vec<String> = groups
                .iter()
                .map(|(event, g)| {
                    let v = jsonedit::read(g).expect("JSON");
                    let cmd = v["hooks"][0]["command"].as_str().expect("명령").replace(&h, "H");
                    format!("{event} [{}] {cmd} {}", v["matcher"].as_str().unwrap_or("-"), v["hooks"][0]["timeout"])
                })
                .collect();
            (file, lines)
        };
        let (file, lines) = brief(Agent::Claude, Scope::User, false);
        assert_eq!(file, sb.env.home.join(".claude/settings.json"));
        let trace = ["PostToolUse", "UserPromptSubmit", "Stop", "SubagentStart", "SubagentStop"].map(|e| format!("{e} [-] H trace --managed 5"));
        let mut want = vec!["PreToolUse [Grep|Glob|Read|Bash] H assist --agent claude --managed 2".to_string(), "PreToolUse [mcp__code-lanes__.*] H assist --agent claude --managed 2".to_string()];
        want.extend(trace);
        assert_eq!(lines, want);
        assert_eq!(brief(Agent::Claude, Scope::Project, false).0, sb.env.cwd.join(".claude/settings.local.json"));
        let (file, lines) = brief(Agent::Codex, Scope::User, false);
        assert_eq!(file, sb.env.home.join(".codex/hooks.json"));
        assert_eq!(lines, ["PreToolUse [Bash] H assist --agent codex --managed 5", "PreToolUse [mcp__code[-_]lanes__.*] H assist --agent codex --managed 5"]);
        let after = "AfterTool [grep_search|glob|read_file|run_shell_command|mcp_code-lanes_] H assist --agent gemini --managed 2>/dev/null || true 2000";
        let (file, lines) = brief(Agent::Gemini, Scope::User, false);
        assert_eq!((file, lines), (sb.env.home.join(".gemini/settings.json"), vec![after.to_string()]));
        assert_eq!(brief(Agent::Gemini, Scope::User, true).1, vec![after.to_string(), "BeforeTool [grep_search|glob|run_shell_command] H assist --agent gemini --managed 2>/dev/null || true 2000".to_string()]);
        assert_eq!(brief(Agent::Opencode, Scope::User, false), (sb.env.config.join("opencode/plugins/code-lanes.js"), Vec::new()));
        assert_eq!(brief(Agent::Opencode, Scope::Project, false).0, sb.env.cwd.join(".opencode/plugins/code-lanes.js"));
    }
}
