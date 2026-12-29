//! `code-lanes setup` — 깔린 AI 도구에 MCP 서버와 훅을 넣는다. 프롬프트 파일은 `--prompt-include` 일 때만.
//!
//! 쓰기는 공식 명령(MCP)과 우리 조각 끼우기(훅 · plugin)만 하고, 고치기 앞뒤를 장부(files.rs)에 남긴다.
//! 손대면 안 되는 파일은 그대로 두고 "넣을 글" 을 보여 준다(종료값 1). 화면 글은 영어다.
use crate::agents::*;
use crate::files::{self, Item, ItemKind, Manifest};
use crate::jsonedit::{self, Splice};
use crate::uninstall::{as_written, hand_edited_left, is_ours};
use serde_json::{json, Value};
use std::fs::TryLockError;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// `--prompt-include` 로 불러오게 하는 글 — MCP 안내글과 같은 것
const PROMPT: &str = include_str!("../../proto/instructions.txt");

pub struct Opts {
    pub agents: Vec<Agent>,
    pub scope: Scope,
    pub hooks: bool,
    pub strict: Option<bool>,
    pub prompt_include: bool,
    pub dry_run: bool,
}

/// 쥐고 있는 동안 다른 setup · uninstall 은 못 들어온다. 함께 잠금 폴더를 만들며 새로 생긴 폴더(윗폴더 먼저).
pub fn lock(env: &Env) -> Result<(std::fs::File, Vec<PathBuf>), String> {
    let store = env.store();
    let made = missing(&store);
    if let Some(parent) = store.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&store).map_err(|e| format!("{}: {e}", store.display()))?;
    let path = store.join("setup.lock");
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let still_there = || std::fs::metadata(&path).is_ok_and(|p| file.metadata().is_ok_and(|f| f.ino() == p.ino()));
    match file.try_lock() {
        // uninstall 이 잠금 파일을 지우고 나간 사이면 그 잠금은 아무도 안 본다
        Ok(()) if still_there() => Ok((file, made)),
        Ok(()) => Err("another code-lanes setup or uninstall just finished; run again".into()),
        Err(TryLockError::WouldBlock) => Err("another code-lanes setup or uninstall is running".into()),
        Err(TryLockError::Error(e)) => Err(format!("{}: {e}", path.display())),
    }
}

/// `dir` 까지 가는 길에서 아직 없는 폴더(윗폴더 먼저)
pub fn missing(dir: &Path) -> Vec<PathBuf> {
    let mut made: Vec<PathBuf> = dir.ancestors().take_while(|d| !d.as_os_str().is_empty() && std::fs::symlink_metadata(d).is_err()).map(Path::to_path_buf).collect();
    made.reverse();
    made
}

/// 손대면 안 되는 파일이면 그 까닭. 링크는 대상을 본다. 없는 파일은 괜찮다. `root` = project 범위의 저장소 뿌리.
pub fn blocked(env: &Env, file: &Path, root: Option<&Path>) -> Option<String> {
    if let Some(why) = files::escapes(root, file) {
        return Some(why);
    }
    let meta = match std::fs::metadata(file) {
        Ok(meta) => meta,
        // 대상 없는 링크를 따라 만들면 지울 때 어느 쪽이 우리 것인지 알 수 없다
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return files::is_link(file).then(|| format!("{} is a symlink to a file that does not exist", file.display())),
        Err(e) => return Some(format!("{}: {e}", file.display())),
    };
    let why = if !meta.is_file() {
        "is not a regular file"
    } else if meta.uid() != env.euid {
        "is owned by another user"
    } else if meta.mode() & 0o200 == 0 {
        "is read-only"
    } else if meta.nlink() >= 2 {
        "has other hard links"
    } else {
        return None;
    };
    Some(format!("{} {why}", file.display()))
}

/// 파일 글. 없으면 빈 글
fn text_of(file: &Path) -> Result<String, String> {
    let bytes = files::current(file)?.unwrap_or_default();
    String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8", file.display()))
}

fn blank(text: &str) -> bool {
    text.trim_start_matches('\u{feff}').trim().is_empty()
}

fn mode_of(file: &Path) -> Option<u32> {
    std::fs::metadata(file).ok().map(|m| m.mode() & 0o7777)
}

fn strict_file(env: &Env) -> PathBuf {
    env.store().join("strict.json")
}

/// `strict.json` — `{"<저장소 뿌리>": ["claude", …]}`
pub fn strict_roots(env: &Env) -> serde_json::Map<String, Value> {
    files::current(&strict_file(env)).ok().flatten().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn hook_verb(command: &str) -> Option<String> {
    sh_words(command).get(1).cloned()
}

/// 그 사건 · matcher 에 이미 있는 우리 훅의 명령(같은 일을 하는 것). 적으려는 글 그대로가 있으면 그것.
/// 손댄 것도 찾는다(`--managed;` 처럼 낱말이 붙어도 우리 글로 시작하면) — 같은 훅을 하나 더 넣지 않게
fn find_hook(text: &str, event: &str, matcher: &Value, command: &str, written: Option<&str>) -> Option<String> {
    let v = jsonedit::read_lenient(text).ok()?;
    let groups = v["hooks"][event].as_array()?;
    let handlers = groups.iter().filter(|g| g["matcher"] == *matcher).filter_map(|g| g["hooks"].as_array()).flatten();
    let commands: Vec<&str> = handlers.filter_map(|h| h["command"].as_str()).collect();
    let same_job = |c: &str| (is_ours(c) && hook_verb(c) == hook_verb(command)) || c.starts_with(command) || written.is_some_and(|w| c.starts_with(w));
    commands.iter().find(|c| **c == command).or_else(|| commands.iter().find(|c| same_job(c))).map(|c| (*c).to_string())
}

/// `inserted` 의 n 번째 글 값(열쇠 이름 찾기)
fn nth_string(inserted: &str, n: usize) -> Option<String> {
    let mut rest = inserted;
    let mut seen = 0;
    loop {
        rest = &rest[rest.find('"')?..];
        let mut strings = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        let value = strings.next()?.ok()?;
        if seen == n {
            return Some(value);
        }
        seen += 1;
        rest = &rest[strings.byte_offset()..];
    }
}

/// 우리가 만든 사건 열쇠
fn made_events(splices: &[Splice]) -> Vec<String> {
    splices.iter().filter(|s| s.at.len() < 2).filter_map(|s| nth_string(&s.inserted, 1 - s.at.len())).collect()
}

fn our_hooks_left(text: &str) -> bool {
    let Ok(v) = jsonedit::read_lenient(text) else { return false };
    let events = v["hooks"].as_object().into_iter().flatten();
    let groups = events.filter_map(|(_, e)| e.as_array()).flatten();
    groups.filter_map(|g| g["hooks"].as_array()).flatten().filter_map(|h| h["command"].as_str()).any(as_written)
}

/// 우리 훅을 뺀 글. 끼운 조각을 거꾸로 되짚고, 모양이 바뀌었으면 표시로 도려낸다(우리가 만든 빈 배열 · 열쇠만 치운다).
pub fn without_hooks(text: &str, splices: &[Splice]) -> Result<String, String> {
    let undone = splices.iter().rev().try_fold(text.to_string(), |t, s| jsonedit::undo(&t, s));
    if let Some(done) = undone.filter(|t| !our_hooks_left(t)) {
        return Ok(done);
    }
    if blank(text) {
        return Ok(text.to_string());
    }
    let before = jsonedit::read_lenient(text)?;
    let events: Vec<String> = before["hooks"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    let mut out = text.to_string();
    let empty_list = |v: &Value| v.as_array().is_some_and(Vec::is_empty);
    let made = made_events(splices);
    for event in &events {
        let cut = jsonedit::cut_hooks(&out, event, &as_written)?;
        if cut == out {
            continue;
        }
        out = cut;
        // 장부가 없으면 우리 것을 빼서 빈 것은 우리가 만든 것으로 본다
        if splices.is_empty() || made.contains(event) {
            out = jsonedit::cut(&out, &["hooks", event], &empty_list)?;
        }
    }
    if out != text && (splices.is_empty() || splices.iter().any(|s| s.at.is_empty())) {
        out = jsonedit::cut(&out, &["hooks"], &|v| v.as_object().is_some_and(serde_json::Map::is_empty))?;
    }
    Ok(out)
}

/// 장부의 파일 하나에서 우리 훅을 뺀다(`--no-hooks` · uninstall). 우리가 만든 파일이 비면 지운다.
/// 누가 손댄 명령은 남긴다
pub fn unhook(env: &Env, m: &mut Manifest, file: &Path, root: Option<&Path>, splices: &[Splice]) -> Result<(), String> {
    let Some(now) = files::current(file)? else { return Ok(()) };
    let text = String::from_utf8(now.clone()).map_err(|_| format!("{} is not UTF-8", file.display()))?;
    let new = without_hooks(&text, splices).map_err(|why| format!("{}: {why}", file.display()))?;
    if new == text {
        return Ok(());
    }
    if let Some(why) = blocked(env, file, root) {
        return Err(why);
    }
    let was_missing = m.files.iter().any(|f| f.path == file && !f.existed);
    let hollow = blank(&new) || jsonedit::read(&new).is_ok_and(|v| v == json!({}));
    if was_missing && hollow && !files::is_link(file) {
        return files::remove_ours(file);
    }
    // 우리가 만든 파일을 사용자가 옮기고 링크를 둔 것 — 링크는 두고 대상에 빈 설정을 남긴다
    let new = if was_missing && blank(&new) { "{}\n".to_string() } else { new };
    files::write_atomic(file, new.as_bytes(), mode_of(file).unwrap_or(0o600), Some(&now)).map_err(|e| format!("{}: {e}", file.display()))
}

/// 공식 명령이 우리 항목 밖에서는 아무것도 안 바꿨는가
fn same_apart_from_ours(a: Agent, before: Option<&[u8]>, after: Option<&[u8]>) -> bool {
    let text = |b: Option<&[u8]>| b.map_or_else(String::new, |b| String::from_utf8_lossy(b).into_owned());
    let (before, after) = (text(before), text(after));
    if a == Agent::Codex {
        let others = |t: &str| {
            let ours = codex_table(t).ok().flatten().map(|c| c.raw).unwrap_or_default();
            // 우리 표는 이어진 덩이다
            let rest = if ours.is_empty() { t.to_string() } else { t.replacen(&ours, "", 1) };
            rest.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect::<Vec<_>>()
        };
        return others(&before) == others(&after);
    }
    let without = |t: &str| {
        let mut v = if blank(t) { json!({}) } else { jsonedit::read_lenient(t).ok()? };
        for path in [&["mcpServers"][..], &["mcp", "servers"], &["mcp"]] {
            let holder = path.iter().try_fold(&mut v, |v, k| v.get_mut(*k));
            if let Some(map) = holder.and_then(Value::as_object_mut) {
                map.remove("code-lanes");
                // 우리 때문에 생긴 빈 칸은 빼고 견준다
                if map.is_empty() {
                    let (last, way) = path.split_last()?;
                    way.iter().try_fold(&mut v, |v, k| v.get_mut(*k))?.as_object_mut()?.remove(*last);
                }
            }
        }
        Some(v)
    };
    match (without(&before), without(&after)) {
        (Some(x), Some(mut y)) => {
            // OpenCode 1.x 의 add 는 없던 `$schema` 를 함께 넣는다. 이것만 다른 파일을 '고쳐졌다' 로 적으면
            // 아무도 안 고친 설정이 지운 뒤에도 그 줄(새 파일이면 파일째)이 남는다
            if a == Agent::Opencode && x.get("$schema").is_none() && y["$schema"] == "https://opencode.ai/config.json" {
                if let Some(map) = y.as_object_mut() {
                    map.remove("$schema");
                }
            }
            x == y
        }
        _ => false,
    }
}

struct Setup<'a> {
    env: &'a Env,
    o: &'a Opts,
    out: &'a mut dyn Write,
    m: Manifest,
    /// 손으로 할 것이 남았다
    todo: bool,
    /// 장부를 못 적었다 — 더 고치면 기록 없이 고치게 되므로 멈춘다
    unsaved: bool,
    /// PATH 의 OpenCode 큰 판 번호
    opencode: Option<u32>,
    /// 공식 명령을 부르는 빈 폴더
    neutral: PathBuf,
}

impl Setup<'_> {
    fn say(&mut self, line: impl std::fmt::Display) {
        // 화면에 못 써도 설치는 마친다
        let _ = writeln!(self.out, "{line}");
    }

    fn manual(&mut self, a: Agent, why: &str, text: &str) {
        self.todo = true;
        self.say(format!("{}: not done - {why}", a.name()));
        if !text.is_empty() {
            self.say(text);
        }
    }

    fn save(&mut self) -> Result<(), String> {
        files::save(&self.m, self.env).inspect_err(|_| self.unsaved = true)
    }

    /// 도구 하나의 한 단계가 실패하면(못 읽는 파일 · 안 뜨는 도구) 그것만 손으로 할 것으로 남기고 다음으로 간다
    fn carry_on(&mut self, a: Agent, done: Result<(), String>, by_hand: &str) -> Result<(), String> {
        match done {
            Err(why) if !self.unsaved => {
                self.manual(a, &why, by_hand);
                Ok(())
            }
            done => done,
        }
    }

    fn root(&self) -> Option<PathBuf> {
        (self.o.scope == Scope::Project).then(|| project_root(self.env))
    }

    /// project 범위에서 `file` 이 링크를 따라 닿는 실제 자리
    fn linked(&self, file: &Path) -> Option<PathBuf> {
        files::through_link(&self.root()?, file)
    }

    /// 이 기계의 경로를 적는 쓰기 앞에 — 저장소의 링크 끝이 git 추적 파일이면(모르면) 그 까닭
    fn tracked_link(&self, file: &Path) -> Option<String> {
        let real = self.linked(file)?;
        let why = match git_tracks(self.env, &real) {
            Ok(false) => return None,
            Ok(true) => ", which git tracks".to_string(),
            Err(why) => format!(" and {why}"),
        };
        Some(format!("{} is a symlink to {}{why}; code-lanes does not write this machine's paths there", file.display(), real.display()))
    }

    /// 화면에 낼 자리 — 링크를 지났으면 실제로 쓰는 곳을 말한다
    fn place(&self, file: &Path) -> String {
        match self.linked(file) {
            Some(real) => format!("{} (through the symlink {})", real.display(), file.display()),
            None => file.display().to_string(),
        }
    }

    fn made(&mut self, dirs: &[PathBuf]) {
        for dir in dirs {
            if !self.m.created_dirs.contains(dir) {
                self.m.created_dirs.push(dir.clone());
            }
        }
    }

    /// 지금 도구 · 범위에서 `files` 가운데 하나를 고친 장부 항목. 설정 폴더(CLAUDE_CONFIG_DIR · CODEX_HOME …)가
    /// 다르면 파일이 다르다 — 그 항목은 그 폴더의 것이라 건드리지 않는다
    fn found(&self, a: Agent, kind: ItemKind, files: &[PathBuf]) -> Option<usize> {
        let (scope, root) = (self.o.scope, self.root());
        let mine = |i: &Item| i.agent == a && i.kind == kind && i.scope == scope && i.root == root;
        self.m.items.iter().position(|i| mine(i) && files.iter().any(|f| files::same_file(f, &i.file)))
    }

    fn take(&mut self, a: Agent, kind: ItemKind, files: &[PathBuf]) -> Option<Item> {
        let at = self.found(a, kind, files)?;
        Some(self.m.items.remove(at))
    }

    fn item(&self, a: Agent, kind: ItemKind, file: PathBuf, command: String) -> Item {
        Item { agent: a, kind, scope: self.o.scope, root: self.root(), file, command, entry: None, splices: Vec::new() }
    }

    // ---- MCP ----

    fn mcp(&mut self, a: Agent) -> Result<(), String> {
        let (env, scope) = (self.env, self.o.scope);
        let text = manual_mcp(env, a, scope, self.opencode);
        match mcp_state(env, a, scope) {
            McpState::Unknown(why) => self.manual(a, &why, &text),
            McpState::Theirs(who) => self.manual(a, &format!("another server is already registered as `code-lanes` ({who}); code-lanes left it alone"), &text),
            McpState::Absent => return self.add(a, None),
            McpState::Ours => {
                let Some(entry) = mcp_entry(env, a, scope)? else { return Ok(()) };
                let want = match scope {
                    Scope::User => exe(env, "code-lanes").to_string_lossy().into_owned(),
                    Scope::Project => "code-lanes".into(),
                };
                if entry.command == [want.as_str(), "mcp"] {
                    self.say(format!("{}: MCP server already registered", a.name()));
                    return Ok(());
                }
                // 실행 파일 자리가 바뀌었다 — 우리가 넣은 꼴 그대로일 때만 갈아 끼운다
                let item = self.found(a, ItemKind::Mcp, &mcp_files(env, a, scope)).map(|n| &self.m.items[n]);
                if item.is_some_and(|i| entry_unchanged(env, i)) {
                    return self.add(a, Some(entry));
                }
                self.manual(a, "the code-lanes entry was changed after setup, so the new path was not written", &text);
            }
        }
        Ok(())
    }

    /// 공식 명령을 부르기 전에 걸러야 하는 것
    fn refuse(&self, a: Agent, files: &[PathBuf]) -> Option<String> {
        let root = self.root();
        for file in files {
            if let Some(why) = blocked(self.env, file, root.as_deref()) {
                return Some(why);
            }
            let text = match text_of(file) {
                Ok(text) => text,
                Err(why) => return Some(why),
            };
            let link = std::fs::symlink_metadata(file).is_ok_and(|m| m.file_type().is_symlink());
            if a == Agent::Gemini && link {
                return Some(format!("{} is a symlink and `gemini mcp add` would replace it with a plain file", file.display()));
            }
            if blank(&text) {
                continue;
            }
            if a == Agent::Codex {
                if text.contains('\r') || text.starts_with('\u{feff}') || !text.ends_with('\n') {
                    return Some(format!("{} has CRLF, a BOM or no final newline and `codex mcp add` would rewrite the whole file", file.display()));
                }
                continue;
            }
            match jsonedit::read(&text) {
                Err(why) => return Some(format!("{}: {why} (comments, trailing commas and duplicate keys are left to you)", file.display())),
                Ok(v) if a == Agent::Gemini && v["mcpServers"].to_string().contains('$') => {
                    return Some(format!("{} uses $ variables under mcpServers and `gemini mcp add` would write their values into the file", file.display()));
                }
                Ok(_) => {}
            }
        }
        None
    }

    /// 공식 명령으로 등록한다. `old` = 갈아 끼울 옛 항목
    fn add(&mut self, a: Agent, old: Option<Entry>) -> Result<(), String> {
        let (env, scope) = (self.env, self.o.scope);
        // 꾸러미로 안 깔린 실행 파일은 판을 물어본다(dry-run 은 아무것도 안 띄운다)
        if a == Agent::Opencode && self.opencode.is_none() && !self.o.dry_run {
            let ask: Vec<String> = ["opencode", "--version"].map(String::from).to_vec();
            self.opencode = run_tool(env, &ask, &self.neutral, true).ok().and_then(|(_, text)| major_of(&text));
        }
        let text = manual_mcp(env, a, scope, self.opencode);
        let paths = mcp_files(env, a, scope);
        let argv = match add_argv_for(env, a, scope, self.opencode) {
            Ok(argv) => argv,
            Err(why) => {
                self.manual(a, &why, &text);
                return Ok(());
            }
        };
        let why = self.refuse(a, &paths).or_else(|| on_path(env, &argv[0]).is_none().then(|| format!("`{}` is not on PATH", argv[0])));
        if let Some(why) = why {
            self.manual(a, &why, &text);
            return Ok(());
        }
        if self.o.dry_run {
            self.say(format!("{}: would run: {}", a.name(), shown(&argv)));
            return Ok(());
        }
        let cwd = self.root().unwrap_or_else(|| self.neutral.clone());
        // 파일을 못 알아본 꼴이 있을 수 있어 Codex 는 제 명령으로도 물어본다(add 는 묻지 않고 갈아 끼운다)
        if a == Agent::Codex && old.is_none() {
            let get: Vec<String> = ["codex", "mcp", "get", "code-lanes", "--json"].map(String::from).to_vec();
            if run_tool(env, &get, &self.neutral, false)?.0 == Some(0) {
                self.manual(a, "`codex mcp get` already shows a `code-lanes` server", &text);
                return Ok(());
            }
        }
        let dirs: Vec<PathBuf> = paths.iter().filter_map(|f| f.parent()).flat_map(missing).collect();
        let before = paths.iter().map(|f| Ok((f.clone(), files::current(f)?, mode_of(f)))).collect::<Result<Vec<_>, String>>()?;
        for file in &paths {
            files::touch(&mut self.m, file)?;
        }
        self.made(&dirs);
        self.save()?;
        let want = argv[argv.len() - 2].clone();
        let registered = |env: &Env, want: &str| mcp_entry(env, a, scope).ok().flatten().filter(|e| e.command == [want, "mcp"]);
        let replace = old.as_ref().filter(|_| a == Agent::Claude);
        if replace.is_some() {
            // 같은 이름을 또 add 하면 실패한다. 결과는 아래에서 파일을 다시 읽어 안다
            if let Some(remove) = remove_argv(a, scope) {
                let _ = run_tool(env, &remove, &cwd, false);
            }
        }
        let code = run_tool(env, &argv, &cwd, false).map(|(code, _)| code);
        let entry = registered(env, &want);
        if entry.is_none() {
            // 새 add 가 실패하면 옛 항목을 다시 넣는다
            if let Some(old) = replace.and_then(|e| e.command.first()) {
                let mut again = argv.clone();
                let at = again.len() - 2;
                again[at].clone_from(old);
                if registered(env, old).is_none() {
                    let _ = run_tool(env, &again, &cwd, false);
                }
            }
        }
        for (file, was, mode) in &before {
            let now = files::current(file)?;
            if now == *was {
                files::rollback(&mut self.m, file);
                continue;
            }
            if let (Some(mode), Some(_)) = (mode, &now) {
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(*mode)).map_err(|e| format!("{}: {e}", file.display()))?;
            }
            if !same_apart_from_ours(a, was.as_deref(), now.as_deref()) {
                if let Some(rec) = self.m.files.iter_mut().find(|f| files::same_file(&f.path, file)) {
                    rec.dirty = true;
                }
            }
            files::settle(&mut self.m, file)?;
        }
        self.m.created_dirs.retain(|d| !dirs.contains(d) || d.exists());
        match entry {
            Some(entry) => {
                self.take(a, ItemKind::Mcp, &paths);
                let mut item = self.item(a, ItemKind::Mcp, self.m.recorded(&entry.file), want);
                item.entry = Some(entry.raw);
                self.say(format!("{}: registered the MCP server in {}", a.name(), entry.file.display()));
                self.m.items.push(item);
            }
            None => {
                let how = match code {
                    Ok(code) => format!("exit {}", code.map_or_else(|| "signal".into(), |c| c.to_string())),
                    Err(why) => why,
                };
                self.manual(a, &format!("`{} mcp add` did not register the server ({how})", a.name()), &text);
            }
        }
        self.save()
    }

    // ---- 훅 · plugin ----

    /// Gemini 는 도구 뒤에만 글을 끼우므로 막으려면 BeforeTool 이 있어야 한다
    fn wants_strict(&self, a: Agent) -> bool {
        if a != Agent::Gemini || self.o.strict == Some(false) {
            return false;
        }
        let listed = strict_roots(self.env).values().any(|v| v.as_array().is_some_and(|l| l.contains(&json!(a.name()))));
        listed || (self.o.strict == Some(true) && effective_state(self.env, a) == McpState::Ours)
    }

    /// 우리가 직접 쓰는 파일 — 장부에 먼저 적고, 쓰고, 다시 읽어 확인한다
    fn write(&mut self, file: &Path, was: Option<&[u8]>, new: &str, mut item: Item) -> Result<(), String> {
        // 링크로 나눠 쓰는 파일은 처음 적은 이름 하나로만 다룬다
        let file = &self.m.recorded(file);
        item.file = self.m.recorded(&item.file);
        if let Some(parent) = file.parent() {
            files::make_dirs(&mut self.m, parent)?;
        }
        files::touch(&mut self.m, file)?;
        let old = self.take(item.agent, item.kind, std::slice::from_ref(&item.file));
        self.m.items.push(item);
        files::plan_after(&mut self.m, file, new.as_bytes())?;
        self.save()?;
        let mode = mode_of(file).unwrap_or(0o600);
        let written = files::write_atomic(file, new.as_bytes(), mode, was);
        // 돌려받은 값보다 파일이 먼저다 — 우리 글이 들어 있으면 쓴 것이다
        if files::current(file).is_ok_and(|now| now.as_deref() == Some(new.as_bytes())) {
            files::settle(&mut self.m, file)?;
            return self.save();
        }
        let why = match written {
            Err(e) => {
                // 못 썼다 — 장부를 앞 상태로
                self.m.items.pop();
                self.m.items.extend(old);
                files::rollback(&mut self.m, file);
                format!("{}: {e}", file.display())
            }
            Ok(()) => {
                // 쓰자마자 누가 바꿨다 — 기록과 백업은 남기되 백업으로 덮지는 않게 한다
                if let Some(rec) = self.m.files.iter_mut().find(|f| f.path == *file) {
                    rec.dirty = true;
                }
                files::settle(&mut self.m, file)?;
                format!("{} did not keep what was written", file.display())
            }
        };
        self.save()?;
        Err(why)
    }

    fn hooks(&mut self, a: Agent) -> Result<(), String> {
        if a == Agent::Opencode {
            return self.plugin(a);
        }
        let (env, scope) = (self.env, self.o.scope);
        let strict = self.wants_strict(a);
        let (file, groups) = hook_plan(env, a, scope, strict);
        let text = manual_hooks(env, a, scope, strict);
        let mut refused = blocked(env, &file, self.root().as_deref());
        if refused.is_none() && a == Agent::Codex {
            let toml = mcp_files(env, a, scope).swap_remove(0);
            if codex_toml_hooks(&text_of(&toml)?) {
                refused = Some(format!("{} already declares hooks in TOML; a second form in hooks.json makes Codex warn", toml.display()));
            }
        }
        if let Some(why) = refused {
            self.manual(a, &why, &text);
            return Ok(());
        }
        let was = files::current(&file)?;
        let old = match text_of(&file) {
            Ok(old) => old,
            Err(why) => {
                self.manual(a, &why, &text);
                return Ok(());
            }
        };
        let (mut new, mut splices, mut renames) = (old.clone(), Vec::new(), Vec::new());
        let kept = self.found(a, ItemKind::Hooks, std::slice::from_ref(&file)).map(|n| self.m.items[n].clone());
        if !blank(&old) {
            if let Err(why) = jsonedit::read(&old) {
                self.manual(a, &format!("{}: {why} (comments, trailing commas and duplicate keys are left to you)", file.display()), &text);
                return Ok(());
            }
        }
        for (event, group) in &groups {
            let shaped = jsonedit::read(group)?;
            let command = shaped["hooks"][0]["command"].as_str().unwrap_or_default().to_string();
            let written = kept.as_ref().map(|i| hook_text(&i.command, a, hook_verb(&command).as_deref().unwrap_or_default()));
            match find_hook(&new, event, &shaped["matcher"], &command, written.as_deref()) {
                Some(now) if now == command => {}
                // 실행 파일 자리가 바뀌었다 — 우리가 적은 글 그대로일 때만 간다(장부가 없으면 덧붙인 것 없는 꼴일 때만)
                Some(now) if written.as_ref().map_or_else(|| as_written(&now), |w| *w == now) => {
                    new = jsonedit::set_command(&new, event, &now, &command)?;
                    renames.push((now, command));
                }
                // 우리 명령 뒤에 무엇을 덧붙였다 — 우리 훅은 그대로 도니 둔다
                Some(now) if now.starts_with(&command) => {}
                Some(_) => {
                    self.manual(a, &format!("a code-lanes hook command in {} was changed after setup, so it was not rewritten", file.display()), &text);
                    return Ok(());
                }
                None => match jsonedit::append(&new, &["hooks", event], group) {
                    Ok((next, splice)) => {
                        new = next;
                        splices.push(splice);
                    }
                    Err(why) => {
                        self.manual(a, &format!("{}: {why}", file.display()), &text);
                        return Ok(());
                    }
                },
            }
        }
        if new == old {
            self.say(format!("{}: hooks already in place", a.name()));
            return Ok(());
        }
        if let Some(why) = self.tracked_link(&file) {
            self.manual(a, &why, &text);
            return Ok(());
        }
        if self.o.dry_run {
            self.say(format!("{}: would add hooks to {}", a.name(), self.place(&file)));
            return Ok(());
        }
        let h = exe(env, "code-lanes-hook").to_string_lossy().into_owned();
        let mut item = kept.unwrap_or_else(|| self.item(a, ItemKind::Hooks, file.clone(), h.clone()));
        for (from, to) in &renames {
            let (from, to) = (json!(from).to_string(), json!(to).to_string());
            for s in &mut item.splices {
                s.inserted = s.inserted.replace(&from, &to);
                s.replaced = s.replaced.replace(&from, &to);
            }
        }
        item.splices.extend(splices);
        item.command = h;
        item.file.clone_from(&file);
        match self.write(&file, was.as_deref(), &new, item) {
            Ok(()) => {
                self.say(format!("{}: added hooks to {}", a.name(), self.place(&file)));
                if a == Agent::Codex {
                    self.say("codex: run /hooks in Codex and approve the code-lanes hooks - they do not run until approved");
                }
            }
            Err(why) => self.manual(a, &why, &text),
        }
        Ok(())
    }

    fn plugin(&mut self, a: Agent) -> Result<(), String> {
        let (env, scope) = (self.env, self.o.scope);
        let file = hook_plan(env, a, scope, false).0;
        let new = plugin_text(env);
        let was = files::current(&file)?;
        if was.as_deref() == Some(new.as_bytes()) {
            self.say("opencode: plugin already in place");
            return Ok(());
        }
        // 있는 파일은 우리가 남긴 그대로일 때만 갈아 쓴다
        let kept = self.m.files.iter().find(|f| files::same_file(&f.path, &file)).and_then(|f| f.after.clone());
        let ours = match (&was, kept) {
            (None, _) => true,
            (Some(now), Some(after)) => files::current(&after)?.as_ref() == Some(now),
            (Some(_), None) => false,
        };
        let refused = blocked(env, &file, self.root().as_deref())
            .or_else(|| self.tracked_link(&file))
            .or_else(|| (!ours).then(|| format!("a different file is already at {}", file.display())));
        if let Some(why) = refused {
            self.manual(a, &why, "");
            return Ok(());
        }
        if self.o.dry_run {
            self.say(format!("opencode: would write the plugin {}", self.place(&file)));
            return Ok(());
        }
        let h = exe(env, "code-lanes-hook").to_string_lossy().into_owned();
        let item = self.item(a, ItemKind::Plugin, file.clone(), h);
        match self.write(&file, was.as_deref(), &new, item) {
            Ok(()) => self.say(format!("opencode: wrote the plugin {}", self.place(&file))),
            Err(why) => self.manual(a, &why, ""),
        }
        Ok(())
    }

    /// `--no-hooks` — 전에 넣은 `assist` 와 `trace` 를 뺀다
    fn no_hooks(&mut self, a: Agent) -> Result<(), String> {
        let env = self.env;
        let kind = if a == Agent::Opencode { ItemKind::Plugin } else { ItemKind::Hooks };
        let file = hook_plan(env, a, self.o.scope, false).0;
        let Some(item) = self.found(a, kind, &[file]).map(|n| self.m.items[n].clone()) else { return Ok(()) };
        if self.o.dry_run {
            self.say(format!("{}: would remove the hooks from {}", a.name(), item.file.display()));
            return Ok(());
        }
        let done = if item.kind == ItemKind::Plugin {
            crate::uninstall::remove_plugin(&self.m, &item.file, item.root.as_deref())
        } else {
            files::touch(&mut self.m, &item.file)?;
            unhook(env, &mut self.m, &item.file, item.root.as_deref(), &item.splices)
        };
        match done {
            Ok(()) => {
                self.take(a, item.kind, std::slice::from_ref(&item.file));
                if files::current(&item.file)?.is_none() || !self.m.items.iter().any(|i| i.file == item.file) {
                    // 이 파일에 우리 것이 더 없다
                    files::forget(&mut self.m, &item.file);
                } else {
                    files::settle(&mut self.m, &item.file)?;
                }
                self.say(format!("{}: removed the hooks", a.name()));
                if files::current(&item.file)?.is_some_and(|b| hand_edited_left(&String::from_utf8_lossy(&b))) {
                    self.todo = true;
                    self.say(format!("{}: left in place - {} has a code-lanes hook command that was changed by hand; remove it yourself", a.name(), item.file.display()));
                }
            }
            Err(why) => {
                if item.kind == ItemKind::Hooks {
                    files::rollback(&mut self.m, &item.file);
                }
                self.manual(a, &why, "");
            }
        }
        self.save()
    }

    // ---- 프롬프트 · 엄격 ----

    /// `--prompt-include` — Claude 에는 불러오기 한 줄, 다른 도구에는 넣을 글만
    fn include(&mut self, a: Agent) -> Result<(), String> {
        let prompt = self.env.store().join("prompt.md");
        if a != Agent::Claude {
            self.manual(a, "code-lanes adds the instruction line for Claude Code only", &format!("  copy the text of {} into your instruction file", prompt.display()));
            if !self.o.dry_run {
                self.prompt_file(a, &prompt)?;
            }
            return Ok(());
        }
        let target = match self.o.scope {
            Scope::User => claude_files(self.env).memory,
            Scope::Project => project_root(self.env).join("CLAUDE.local.md"),
        };
        let line = format!("@{}", prompt.display());
        let by_hand = format!("  add this line to {}:\n  {line}", target.display());
        if let Some(why) = blocked(self.env, &target, self.root().as_deref()) {
            self.manual(a, &why, &by_hand);
            return Ok(());
        }
        let was = files::current(&target)?;
        let old = text_of(&target)?;
        let present = old.lines().any(|l| l.trim_end() == line);
        let refused = (!present).then(|| self.tracked_link(&target)).flatten();
        if self.o.dry_run {
            match refused {
                Some(why) => self.manual(a, &why, &by_hand),
                None => self.say(format!("claude: would add `{line}` to {}", self.place(&target))),
            }
            return Ok(());
        }
        // 손으로 넣을 때도 가리킬 파일은 있어야 한다
        self.prompt_file(a, &prompt)?;
        if present {
            self.say("claude: instruction line already in place");
            return Ok(());
        }
        if let Some(why) = refused {
            self.manual(a, &why, &by_hand);
            return Ok(());
        }
        let added = if old.is_empty() || old.ends_with('\n') { format!("{line}\n") } else { format!("\n{line}") };
        let mut item = self.item(a, ItemKind::Prompt, target.clone(), line.clone());
        item.splices.push(Splice { at: Vec::new(), inserted: added.clone(), replaced: String::new() });
        let new = format!("{old}{added}");
        match self.write(&target, was.as_deref(), &new, item) {
            Ok(()) => {
                self.say(format!("claude: added one line to {}", self.place(&target)));
                if self.o.scope == Scope::Project {
                    self.say("claude: the imported file is outside this repository - it is read only after you allow it when Claude Code asks");
                }
            }
            Err(why) => self.manual(a, &why, &by_hand),
        }
        Ok(())
    }

    /// `<설정>/code-lanes/prompt.md` — 장부에 적어 지울 때 함께 지운다
    fn prompt_file(&mut self, a: Agent, prompt: &Path) -> Result<(), String> {
        let was = files::current(prompt)?;
        if was.as_deref() == Some(PROMPT.as_bytes()) {
            return Ok(());
        }
        files::touch(&mut self.m, prompt)?;
        if !self.m.items.iter().any(|i| i.file == prompt) {
            let item = self.item(a, ItemKind::Prompt, prompt.to_path_buf(), String::new());
            self.m.items.push(item);
        }
        files::plan_after(&mut self.m, prompt, PROMPT.as_bytes())?;
        self.save()?;
        files::write_atomic(prompt, PROMPT.as_bytes(), 0o600, was.as_deref()).map_err(|e| format!("{}: {e}", prompt.display()))?;
        files::settle(&mut self.m, prompt)?;
        self.save()
    }

    /// `--strict` · `--no-strict` — 지금 git 뿌리의 도구 목록. 훅 명령 글은 안 바뀐다.
    fn strict(&mut self, on: bool, agents: &[Agent]) -> Result<(), String> {
        let Some(root) = git_root(&self.env.cwd) else {
            self.todo = true;
            self.say("strict: not done - run this inside a git repository");
            return Ok(());
        };
        let Some(key) = root.to_str().map(String::from) else { return Err("the repository path is not UTF-8".into()) };
        if self.o.dry_run {
            self.say(format!("strict: would {} {key}", if on { "turn on for tools with the code-lanes server, in" } else { "turn off in" }));
            return Ok(());
        }
        let mut all = strict_roots(self.env);
        if on {
            let kept = all.get(&key).and_then(Value::as_array).cloned().unwrap_or_default();
            let mut list: Vec<Value> = kept.into_iter().filter(|v| !agents.iter().any(|a| *v == json!(a.name()))).collect();
            for &a in agents {
                // 없는 도구를 부르라며 막지 않게
                match effective_state(self.env, a) {
                    McpState::Ours => list.push(json!(a.name())),
                    other => {
                        let why = match other {
                            McpState::Absent => "the code-lanes server is not registered".to_string(),
                            McpState::Theirs(who) => format!("`code-lanes` is another server ({who})"),
                            McpState::Unknown(why) => why,
                            McpState::Ours => continue,
                        };
                        self.todo = true;
                        self.say(format!("{}: strict mode stays off - {why}", a.name()));
                    }
                }
            }
            if list.is_empty() {
                all.remove(&key);
            } else {
                self.say(format!("strict: on in {key} for {}", list.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")));
                all.insert(key, Value::Array(list));
            }
        } else if all.remove(&key).is_some() {
            self.say(format!("strict: off in {key}"));
        }
        let file = strict_file(self.env);
        let was = files::current(&file)?;
        if all.is_empty() {
            return match was {
                Some(_) => std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display())),
                None => Ok(()),
            };
        }
        let text = format!("{}\n", Value::Object(all));
        if was.as_deref() == Some(text.as_bytes()) {
            return Ok(());
        }
        files::write_atomic(&file, text.as_bytes(), 0o600, was.as_deref()).map_err(|e| format!("{}: {e}", file.display()))
    }

    /// 훅을 일부러 안 붙였다는 것을 장부에 적는다(붙였으면 지운다) — `doctor` 가 "훅 없음" 을 탈로 세지 않게. 안 바꾸는 시험 실행은 아무것도 안 쓴다.
    fn declined(&mut self, a: Agent, on: bool) -> Result<(), String> {
        if self.o.dry_run {
            return Ok(());
        }
        let here = files::Declined { agent: a, scope: self.o.scope, root: self.root() };
        let was = self.m.declined.len();
        self.m.declined.retain(|d| *d != here);
        let had = self.m.declined.len() != was;
        if on {
            self.m.declined.push(here);
        }
        if on != had {
            self.save()?;
        }
        Ok(())
    }

    fn all(&mut self, agents: &[Agent]) -> Result<(), String> {
        for &a in agents {
            let done = self.mcp(a);
            self.carry_on(a, done, &manual_mcp(self.env, a, self.o.scope, self.opencode))?;
            if self.o.hooks {
                let done = self.hooks(a);
                let by_hand = manual_hooks(self.env, a, self.o.scope, self.wants_strict(a));
                self.carry_on(a, done, &by_hand)?;
            } else {
                let done = self.no_hooks(a);
                self.carry_on(a, done, "")?;
            }
            self.declined(a, !self.o.hooks)?;
        }
        if self.o.prompt_include {
            for &a in agents {
                let done = self.include(a);
                self.carry_on(a, done, "")?;
            }
        }
        if let Some(on) = self.o.strict {
            if let Err(why) = self.strict(on, agents) {
                self.todo = true;
                self.say(format!("strict: not done - {why}"));
            }
        }
        if self.o.dry_run {
            return Ok(());
        }
        for &a in agents {
            self.say(format!("{0}: restart {0} to load code-lanes", a.name()));
            match a {
                Agent::Gemini => self.say("gemini: MCP servers and hooks run only in trusted folders"),
                Agent::Opencode if self.opencode == Some(1) && self.o.hooks => {
                    self.say("opencode: 1.x with a plugin can start about 70s later when offline (it tries to install @opencode-ai/plugin)");
                }
                _ => {}
            }
        }
        if self.o.scope == Scope::Project && self.o.hooks {
            self.say("note: the hook files contain paths on this machine - do not commit them");
        }
        Ok(())
    }
}

/// 종료값 0 = 다 됨 · 1 = 손으로 할 것이 남음 · 2 = 인자 · 안쪽 오류 · 잠김
pub fn run(env: &Env, o: &Opts, out: &mut dyn Write) -> u8 {
    match install(env, o, out) {
        Ok(todo) => u8::from(todo),
        Err(why) => {
            let _ = writeln!(out, "code-lanes setup: {why}");
            2
        }
    }
}

fn install(env: &Env, o: &Opts, out: &mut dyn Write) -> Result<bool, String> {
    if let Some(missing) = ["code-lanes", "code-lanes-hook", "code-lanesd"].into_iter().find(|n| !env.bin.join(n).is_file()) {
        return Err(format!("{missing} is not next to code-lanes in {}; nothing was changed", env.bin.display()));
    }
    let agents: Vec<Agent> = if o.agents.is_empty() { Agent::ALL.into_iter().filter(|a| on_path(env, a.name()).is_some()).collect() } else { o.agents.clone() };
    if agents.is_empty() {
        return Err("none of claude, codex, gemini or opencode is on PATH; name one with --agent".into());
    }
    if o.scope == Scope::Project && git_root(&env.cwd).is_none() {
        return Err("--scope project needs to run inside a git repository".into());
    }
    let opencode = opencode_major(env);
    // 잠금을 쥔 뒤에 읽는다
    let (_lock, made) = if o.dry_run { (None, Vec::new()) } else { lock(env).map(|(f, made)| (Some(f), made))? };
    let neutral = env.store().join(format!("run-{}", std::process::id()));
    let mut setup = Setup { env, o, out, m: files::load(env)?, todo: false, unsaved: false, opencode, neutral: neutral.clone() };
    if !o.dry_run {
        for gone in files::clear_leftovers(env, &setup.m, &known_files(env)) {
            setup.say(format!("removed a copy an interrupted run left behind: {}", gone.display()));
        }
        setup.made(&made);
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&neutral).map_err(|e| format!("{}: {e}", neutral.display()))?;
    }
    let done = setup.all(&agents);
    if o.dry_run {
        return done.map(|()| setup.todo);
    }
    // 도구가 빈 폴더에 무엇을 남겼으면 그대로 둔다
    let _ = std::fs::remove_dir(&neutral);
    let saved = setup.save();
    done.and(saved).map(|()| setup.todo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::testing::Sandbox;

    #[test]
    fn a_folder_sync_failure_after_the_write_keeps_the_record() {
        let sb = Sandbox::new("setup-nosync");
        for name in ["code-lanes", "code-lanes-hook", "code-lanesd"] {
            std::fs::write(sb.env.bin.join(name), "x").expect("실행 파일 자리");
        }
        let claude = sb.env.home.join(".claude");
        std::fs::create_dir_all(&claude).expect("폴더");
        std::fs::write(claude.join("settings.json"), "{\n  \"theme\": \"x\"\n}\n").expect("설정");
        let o = Opts { agents: vec![Agent::Claude], scope: Scope::User, hooks: true, strict: None, prompt_include: false, dry_run: false };
        let mut said = Vec::new();
        files::SYNC_FAILS_IN.set(Some(claude.clone()));
        run(&sb.env, &o, &mut said);
        files::SYNC_FAILS_IN.set(None);
        let said = String::from_utf8_lossy(&said);
        let settings = std::fs::read_to_string(claude.join("settings.json")).expect("설정");
        assert!(settings.contains("--managed"), "{said}");
        let m = files::load(&sb.env).expect("장부");
        assert!(m.items.iter().any(|i| i.kind == ItemKind::Hooks), "썼는데 장부를 버렸다: {said}");
        assert!(m.files.iter().any(|f| f.backup.is_some()), "썼는데 백업을 버렸다: {said}");
    }
}
