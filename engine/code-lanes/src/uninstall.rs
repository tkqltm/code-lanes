//! `code-lanes uninstall` — 설치가 넣은 것만 걷는다.
//!
//! 차례: ① 우리 아닌 손이 안 댄 파일은 백업을 바이트 · 권한까지 되돌린다 ② 고쳐진 파일에서는 우리 것만 뺀다
//! (훅 → MCP → 불러오기 줄) ③ 장부에 없는 것도 정해진 자리를 훑어 표시가 있으면 뺀다 ④ 서버를 끈다.
//! 끝낸 파일의 기록과 사본은 지운다(설정 사본에는 비밀 값이 있을 수 있다). 실패한 것만 남긴다.
use crate::agents::*;
use crate::daemon::Daemon;
use crate::files::{self, FileRec, Item, ItemKind, Manifest};
use crate::jsonedit;
use crate::setup::{blocked, lock, unhook};
use serde_json::{json, Value};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

const STOP_LIMIT: Duration = Duration::from_secs(10);

/// 우리가 넣은 훅 명령인가 — 첫 낱말의 파일 이름이 `code-lanes-hook`, 다음이 `assist` · `trace`, `--managed` 가 있음.
/// 표시 없는 `code-lanes-hook` 줄(사용자가 직접 적은 것)은 남긴다.
pub(crate) fn is_ours(command: &str) -> bool {
    let words = sh_words(command);
    let [program, verb, rest @ ..] = words.as_slice() else { return false };
    Path::new(program).file_name().is_some_and(|n| n == "code-lanes-hook") && matches!(verb.as_str(), "assist" | "trace") && rest.iter().any(|w| w == "--managed")
}

/// 우리가 적는 글 그대로인가 — 실행 파일 자리만 다를 수 있다. 덧붙였거나 바꾼 것은 아니다.
pub(crate) fn as_written(command: &str) -> bool {
    if !is_ours(command) {
        return false;
    }
    let words = sh_words(command);
    match words.iter().skip(1).map(String::as_str).collect::<Vec<_>>()[..] {
        ["trace", "--managed"] | ["assist", "--agent", "gemini", "--managed", "2>/dev/null", "||", "true"] => true,
        ["assist", "--agent", agent, "--managed"] => agent != "gemini" && Agent::named(agent).is_some(),
        _ => false,
    }
}

/// 우리 훅 명령에 누가 손댄 것이 남았는가 — 지우지 않고 알린다
pub(crate) fn hand_edited_left(text: &str) -> bool {
    let Ok(v) = jsonedit::read_lenient(text) else { return false };
    let groups = v["hooks"].as_object().into_iter().flatten().filter_map(|(_, e)| e.as_array()).flatten();
    let mut commands = groups.filter_map(|g| g["hooks"].as_array()).flatten().filter_map(|h| h["command"].as_str());
    commands.any(|c| c.contains("code-lanes-hook") && c.contains("--managed") && !as_written(c))
}

/// plugin 파일은 우리가 남긴 그대로일 때만 지운다
pub fn remove_plugin(m: &Manifest, file: &Path, root: Option<&Path>) -> Result<(), String> {
    let Some(now) = files::current(file)? else { return Ok(()) };
    if let Some(why) = files::escapes(root, file) {
        return Err(why);
    }
    let after = m.files.iter().find(|f| f.path == file).and_then(|f| f.after.as_deref());
    if after.map(files::current).transpose()?.flatten() != Some(now) {
        return Err(format!("{} was changed after setup; delete it yourself", file.display()));
    }
    files::remove_ours(file)
}

/// 설치 전 그대로인가(고치다 만 기록)
fn as_before(rec: &FileRec, now: Option<&[u8]>) -> Result<bool, String> {
    Ok(match (rec.existed, &rec.backup) {
        (false, _) => now.is_none(),
        (true, Some(backup)) => now.is_some() && files::current(backup)?.as_deref() == now,
        (true, None) => false,
    })
}

/// 지금 바이트가 우리가 남긴 그대로이고 아무도 안 끼어들었는가. 있던 파일은 백업이 정말 남아 있을 때만 —
/// 적힌 자리에 사본이 없는데 되돌리면 사용자의 파일이 지워진다
fn restorable(rec: &FileRec, now: Option<&[u8]>) -> Result<bool, String> {
    let has_backup = rec.backup.as_deref().map(files::current).transpose()?.flatten().is_some();
    let Some(after) = rec.after.as_deref().filter(|_| !rec.dirty && (has_backup || !rec.existed)) else { return Ok(false) };
    Ok(now.is_some() && files::current(after)?.as_deref() == now)
}

/// 비었거나 빈 칸만 남은 설정인가 — 우리가 만든 파일이면 지운다
fn nothing_left(text: &str) -> bool {
    fn hollow(v: &Value) -> bool {
        v.as_object().is_some_and(|m| m.values().all(hollow))
    }
    text.trim().is_empty() || jsonedit::read(text).is_ok_and(|v| hollow(&v))
}

/// 우리 그룹 · 항목 뒤에 사용자의 훅이 있는가(Codex 의 승인은 자리에 묶인다)
fn users_after_ours(text: &str) -> bool {
    let Ok(v) = jsonedit::read_lenient(text) else { return false };
    v["hooks"].as_object().into_iter().flatten().any(|(_, groups)| {
        let mut seen = false;
        groups.as_array().into_iter().flatten().filter_map(|g| g["hooks"].as_array()).flatten().any(|h| {
            let ours = h["command"].as_str().is_some_and(is_ours);
            seen |= ours;
            seen && !ours
        })
    })
}

/// 불러오기 줄을 뺀 글 — 끼운 조각 그대로면 조각을, 아니면 그 줄만
fn without_line(text: &str, line: &str, item: Option<&Item>) -> String {
    let added = item.and_then(|i| i.splices.first()).map(|s| s.inserted.as_str()).filter(|a| text.matches(a).count() == 1);
    match added {
        Some(added) => text.replacen(added, "", 1),
        None => text.split_inclusive('\n').filter(|l| l.trim_end() != line).collect(),
    }
}

struct Removal<'a> {
    env: &'a Env,
    out: &'a mut dyn Write,
    m: Manifest,
    dry: bool,
    /// 남은 것이 있다
    left: bool,
    /// 손대지 않기로 한 파일 — 훑기가 다시 건드리지 않는다
    kept: Vec<PathBuf>,
    /// 손댄 훅이 남았다고 이미 알린 파일
    noted: Vec<PathBuf>,
    /// 손댄 (도구, 파일) 의 MCP — 훑기가 다시 보지 않는다. 설정 폴더가 다르면 파일이 다르다
    seen_mcp: Vec<(Agent, PathBuf)>,
    neutral: PathBuf,
}

impl Removal<'_> {
    fn say(&mut self, line: impl std::fmt::Display) {
        // 화면에 못 써도 지우기는 마친다
        let _ = writeln!(self.out, "{line}");
    }

    fn keep(&mut self, file: &Path, why: &str) {
        self.left = true;
        self.kept.push(file.to_path_buf());
        self.say(format!("left in place - {why}"));
    }

    fn is_kept(&self, file: &Path) -> bool {
        self.kept.iter().any(|k| files::same_file(k, file))
    }

    /// project 범위는 적어 둔 뿌리에서 본다(어느 폴더에서 지우든)
    fn at(&self, root: Option<&Path>) -> Env {
        let mut env = self.env.clone();
        if let Some(root) = root {
            env.cwd = root.to_path_buf();
        }
        env
    }

    // ---- ① 되돌리기 ----

    /// 파일 하나를 못 읽거나 못 써도 나머지는 걷는다
    fn restore(&mut self) {
        for rec in self.m.files.clone() {
            if let Err(why) = self.restore_one(&rec) {
                self.keep(&rec.path, &why);
            }
        }
    }

    fn restore_one(&mut self, rec: &FileRec) -> Result<(), String> {
        let now = files::current(&rec.path)?;
        let same_as_before = as_before(rec, now.as_deref())?;
        if !same_as_before {
            let project = self.m.items.iter().find(|i| i.file == rec.path && i.scope == Scope::Project);
            let root = project.and_then(|i| i.root.as_deref());
            // 되돌리기가 '지우기' 인데 그 자리가 링크면 ② 에서 우리 것만 뺀다
            if !restorable(rec, now.as_deref())? || blocked(self.env, &rec.path, root).is_some() || (!rec.existed && files::is_link(&rec.path)) {
                return Ok(());
            }
            self.say(format!("{} {}", if rec.existed { "restored" } else { "removed" }, rec.path.display()));
        }
        if self.dry {
            self.m.items.retain(|i| i.file != rec.path);
            self.m.files.retain(|f| f.path != rec.path);
            return Ok(());
        }
        if !same_as_before {
            match rec.backup.as_deref().map(files::current).transpose()?.flatten() {
                Some(before) => files::write_atomic(&rec.path, &before, rec.mode, now.as_deref()).map_err(|e| format!("{}: {e}", rec.path.display()))?,
                // 읽는 사이에 사본이 사라졌다
                None if rec.existed => return Err(format!("the backup of {} is gone", rec.path.display())),
                None => files::remove_ours(&rec.path)?,
            }
        }
        for item in self.m.items.iter().filter(|i| i.file == rec.path && i.kind == ItemKind::Mcp) {
            self.seen_mcp.push((item.agent, item.file.clone()));
        }
        files::forget(&mut self.m, &rec.path);
        Ok(())
    }

    // ---- ② 우리 것만 빼기 ----

    fn items(&mut self) {
        // ① 에서 못 걷는다고 이미 알린 파일. ② 에서 실패한 파일의 다른 항목은 그대로 해 본다
        let stuck = self.kept.clone();
        // 훅 → MCP → 불러오기 줄
        for kinds in [&[ItemKind::Hooks, ItemKind::Plugin][..], &[ItemKind::Mcp], &[ItemKind::Prompt]] {
            for item in self.m.items.clone().into_iter().filter(|i| kinds.contains(&i.kind)) {
                if item.kind == ItemKind::Mcp {
                    self.seen_mcp.push((item.agent, item.file.clone()));
                }
                if stuck.iter().any(|k| files::same_file(k, &item.file)) {
                    continue;
                }
                // 통째로 우리 글인 파일이지만 설치 전부터 있던 것이고 ① 에서 되돌리지 못했다 — 지우면 사용자의 파일이 사라진다
                let whole = item.kind == ItemKind::Prompt && item.command.is_empty();
                if whole && item.file.exists() && self.m.files.iter().any(|f| f.path == item.file && f.existed) {
                    // 치우거나 사본을 도로 놓아야 풀린다. 고친 파일도 `--purge` 가 지우지 않게 계속 남긴다
                    let copy = self.m.files.iter().find(|f| f.path == item.file).and_then(|f| f.backup.as_deref()).filter(|b| b.is_file());
                    let copy = copy.map_or_else(String::new, |b| format!(" (your earlier text is in {}; save it first, that run deletes it)", b.display()));
                    self.keep(&item.file, &format!("{} was there before setup and cannot be put back; move or delete that file, then run `code-lanes uninstall` again{copy}", item.file.display()));
                    continue;
                }
                if whole && self.added_to(&item.file) {
                    self.keep(&item.file, &format!("{} was changed after setup; move or delete that file, then run `code-lanes uninstall` again", item.file.display()));
                    continue;
                }
                if self.dry {
                    self.say(format!("would remove the code-lanes part of {}", item.file.display()));
                    continue;
                }
                let done = match item.kind {
                    ItemKind::Hooks => self.hooks(item.agent, &item.file, item.root.as_deref(), &item.splices),
                    ItemKind::Plugin => self.plugin(&item.file, item.root.as_deref()),
                    ItemKind::Mcp => self.mcp(item.agent, item.scope, item.root.as_deref(), Some(&item)),
                    ItemKind::Prompt if whole => files::remove_ours(&item.file),
                    ItemKind::Prompt => self.line(&item.file, &item.command, Some(&item), item.root.as_deref()),
                };
                match done {
                    Ok(()) => {
                        if let Some(n) = self.m.items.iter().position(|i| *i == item) {
                            self.m.items.remove(n);
                        }
                    }
                    Err(why) => self.keep(&item.file, &why),
                }
            }
        }
    }

    /// 우리가 만든 파일에 사용자가 글을 보탰나 — 우리가 남긴 사본과 다르다(사본이 없으면 모른다)
    fn added_to(&self, file: &Path) -> bool {
        let after = self.m.files.iter().find(|f| f.path == file).and_then(|f| f.after.as_deref()).and_then(|a| files::current(a).ok().flatten());
        after.is_some_and(|a| files::current(file).ok().flatten().is_some_and(|now| now != a))
    }

    /// 남은 항목이 없는 파일은 사본까지 걷는다. 훑기가 끝난 뒤에 — 장부에 '없던 파일' 로 적힌 것을 훑기가 알아야
    /// 빈 껍데기를 지운다(명령을 부르고 적기 전에 죽은 경우).
    fn forget_done(&mut self) {
        let done: Vec<PathBuf> = self.m.files.iter().map(|f| f.path.clone()).filter(|p| !self.m.items.iter().any(|i| i.file == *p) && !self.is_kept(p)).collect();
        done.iter().for_each(|p| files::forget(&mut self.m, p));
    }

    /// 우리가 만든 파일이 빈 껍데기만 남았으면 지운다(Claude 전역 파일은 두고)
    fn drop_if_hollow(&mut self, env: &Env, file: &Path) -> Result<(), String> {
        let ours = self.m.files.iter().any(|f| f.path == file && !f.existed);
        if !ours || file == claude_files(env).global || files::is_link(file) {
            return Ok(());
        }
        let Some(now) = files::current(file)? else { return Ok(()) };
        if nothing_left(&String::from_utf8_lossy(&now)) {
            files::remove_ours(file)?;
        }
        Ok(())
    }

    fn hooks(&mut self, a: Agent, file: &Path, root: Option<&Path>, splices: &[jsonedit::Splice]) -> Result<(), String> {
        let before = files::current(file)?.unwrap_or_default();
        let again = a == Agent::Codex && users_after_ours(&String::from_utf8_lossy(&before));
        unhook(self.env, &mut self.m, file, root, splices)?;
        let now = files::current(file)?.unwrap_or_default();
        if now != before {
            self.say(format!("removed the hooks from {}", file.display()));
            if again {
                self.say("codex: your own hooks moved up - approve them again in /hooks, they do not run until then");
            }
        }
        if hand_edited_left(&String::from_utf8_lossy(&now)) && !self.noted.iter().any(|f| f == file) {
            self.noted.push(file.to_path_buf());
            self.left = true;
            self.say(format!("left in place - {} has a code-lanes hook command that was changed by hand; remove it yourself", file.display()));
        }
        Ok(())
    }

    fn plugin(&mut self, file: &Path, root: Option<&Path>) -> Result<(), String> {
        let had = file.exists();
        remove_plugin(&self.m, file, root)?;
        if had {
            self.say(format!("removed {}", file.display()));
        }
        Ok(())
    }

    /// 항목만 도려낸다(제거 명령이 없거나 부르면 안 될 때)
    fn cut_entry(&mut self, env: &Env, a: Agent, entry: &Entry, root: Option<&Path>) -> Result<(), String> {
        let file = &entry.file;
        if let Some(why) = blocked(env, file, root) {
            return Err(why);
        }
        let now = files::current(file)?.unwrap_or_default();
        let text = String::from_utf8(now.clone()).map_err(|_| format!("{} is not UTF-8", file.display()))?;
        let ours = jsonedit::read(&entry.raw)?;
        let same = |v: &Value| *v == ours;
        // 설치 전에 없던 `mcp` · `servers` 칸은 함께 치운다
        let before = self.m.files.iter().find(|f| f.path == *file).and_then(|f| f.backup.as_deref());
        let before = before.map(files::current).transpose()?.flatten().and_then(|b| jsonedit::read_lenient(&String::from_utf8_lossy(&b)).ok()).unwrap_or_else(|| json!({}));
        let mut new = text.clone();
        for path in mcp_keys(a) {
            let cut = jsonedit::cut(&new, path, &same)?;
            if cut == new {
                continue;
            }
            new = cut;
            for depth in (1..path.len()).rev() {
                let was_there = path[..depth].iter().try_fold(&before, |v, k| v.get(*k)).is_some();
                if !was_there {
                    new = jsonedit::cut(&new, &path[..depth], &|v| v.as_object().is_some_and(serde_json::Map::is_empty))?;
                }
            }
        }
        files::write_atomic(file, new.as_bytes(), std::fs::metadata(file).map_or(0o600, |m| m.mode() & 0o7777), Some(&now)).map_err(|e| format!("{}: {e}", file.display()))
    }

    /// `item` 이 있으면 장부의 것, 없으면 훑다가 찾은 것
    fn mcp(&mut self, a: Agent, s: Scope, root: Option<&Path>, item: Option<&Item>) -> Result<(), String> {
        let mut env = self.at(root);
        if root.is_some_and(|r| !r.is_dir()) {
            return Ok(());
        }
        // 장부에 적힌 파일의 설정 폴더로 지운다. 못 닿는데 항목이 남아 있으면 알리고 장부를 둔다
        if let Some(item) = item {
            match env_for(&env, a, s, &item.file) {
                Some(there) => env = there,
                None if entry_in(a, &item.file)?.is_none() => return Ok(()),
                None => return Err(format!("cannot reach the code-lanes entry in {} with these settings; remove it yourself", item.file.display())),
            }
        }
        let Some(entry) = mcp_entry(&env, a, s)? else { return Ok(()) };
        let ours = match item {
            Some(item) => entry.command.first() == Some(&item.command) || is_our_server(&env, a, s, &entry.command),
            None => is_our_server(&env, a, s, &entry.command),
        };
        if !ours {
            self.say(format!("{}: the code-lanes entry in {} now starts something else; left alone", a.name(), entry.file.display()));
            return Ok(());
        }
        if item.is_some_and(|i| i.entry.as_ref() != Some(&entry.raw)) {
            return Err(format!("the code-lanes entry in {} was changed after setup; remove it yourself", entry.file.display()));
        }
        // 제거 명령도 링크를 따라 쓴다
        if let Some(why) = files::escapes(root, &entry.file) {
            return Err(why);
        }
        let expands = a == Agent::Gemini
            && files::current(&entry.file)?.is_some_and(|b| jsonedit::read_lenient(&String::from_utf8_lossy(&b)).is_ok_and(|v| v["mcpServers"].to_string().contains('$')));
        let link = a == Agent::Gemini && std::fs::symlink_metadata(&entry.file).is_ok_and(|m| m.file_type().is_symlink());
        match remove_argv(a, s).filter(|_| !expands && !link) {
            None => self.cut_entry(&env, a, &entry, root)?,
            Some(argv) => {
                let mode = std::fs::metadata(&entry.file).ok().map(|m| m.permissions().mode());
                let cwd = root.map_or_else(|| self.neutral.clone(), Path::to_path_buf);
                let ran = run_tool(&env, &argv, &cwd, false);
                // 종료값은 믿지 않는다(Codex · Gemini 는 없는 이름도 0) — 다시 읽는다
                if mcp_entry(&env, a, s)?.is_some() {
                    let why = ran.err().unwrap_or_else(|| "the entry is still there".into());
                    return Err(format!("`{}` did not remove it ({why}); delete the code-lanes entry from {}", shown(&argv), entry.file.display()));
                }
                if let (Some(mode), true) = (mode, entry.file.exists()) {
                    std::fs::set_permissions(&entry.file, std::fs::Permissions::from_mode(mode)).map_err(|e| format!("{}: {e}", entry.file.display()))?;
                }
            }
        }
        self.say(format!("{}: removed the MCP server from {}", a.name(), entry.file.display()));
        self.drop_if_hollow(&env, &entry.file)
    }

    fn line(&mut self, file: &Path, line: &str, item: Option<&Item>, root: Option<&Path>) -> Result<(), String> {
        let Some(now) = files::current(file)? else { return Ok(()) };
        let text = String::from_utf8(now.clone()).map_err(|_| format!("{} is not UTF-8", file.display()))?;
        if !text.lines().any(|l| l.trim_end() == line) {
            return Ok(());
        }
        if let Some(why) = blocked(self.env, file, root) {
            return Err(why);
        }
        let new = without_line(&text, line, item);
        files::write_atomic(file, new.as_bytes(), std::fs::metadata(file).map_or(0o600, |m| m.mode() & 0o7777), Some(&now)).map_err(|e| format!("{}: {e}", file.display()))?;
        self.say(format!("removed the code-lanes line from {}", file.display()));
        if new.trim().is_empty() {
            self.drop_if_hollow(self.env, file)?;
        }
        Ok(())
    }

    // ---- ③ 장부에 없는 것 ----

    fn scan(&mut self) {
        let here = git_root(&self.env.cwd);
        let mut places = vec![(Scope::User, None)];
        places.extend(here.clone().map(|r| (Scope::Project, Some(r))));
        for a in Agent::ALL {
            for (scope, root) in &places {
                let env = self.at(root.as_deref());
                let (file, _) = hook_plan(&env, a, *scope, false);
                if !self.is_kept(&file) {
                    let done = if a == Agent::Opencode {
                        // 우리 글 그대로인 것만
                        match files::current(&file) {
                            Ok(Some(now)) if now == plugin_text(&env).into_bytes() => {
                                let done = match files::escapes(root.as_deref(), &file) {
                                    Some(why) => Err(why),
                                    None if self.dry => Ok(()),
                                    None => files::remove_ours(&file),
                                };
                                if done.is_ok() {
                                    self.say(format!("{} {}", if self.dry { "would remove" } else { "removed" }, file.display()));
                                }
                                done
                            }
                            found => found.map(|_| ()),
                        }
                    } else {
                        match files::current(&file) {
                            Ok(Some(b)) if String::from_utf8_lossy(&b).contains("code-lanes-hook") => {
                                if self.dry {
                                    self.say(format!("would look for code-lanes hooks in {}", file.display()));
                                    Ok(())
                                } else {
                                    self.hooks(a, &file, root.as_deref(), &[])
                                }
                            }
                            found => found.map(|_| ()),
                        }
                    };
                    if let Err(why) = done {
                        self.keep(&file, &why);
                    }
                }
                let entry = match mcp_entry(&env, a, *scope) {
                    Ok(Some(entry)) if !self.seen_mcp.iter().any(|(x, f)| *x == a && files::same_file(f, &entry.file)) => entry,
                    _ => continue,
                };
                // 저장소에 커밋됐을 수 있는 `code-lanes mcp` 는 지우지 않는다
                if *scope == Scope::Project && entry.command.first().is_some_and(|c| c == "code-lanes") {
                    self.say(format!("{}: {} still lists `code-lanes mcp` (it may be committed for your team)", a.name(), entry.file.display()));
                } else if is_our_server(&env, a, *scope, &entry.command) {
                    if self.dry {
                        self.say(format!("would remove the code-lanes server from {}", entry.file.display()));
                    } else if let Err(why) = self.mcp(a, *scope, root.as_deref(), None) {
                        self.keep(&entry.file, &why);
                    }
                }
            }
        }
        let line = format!("@{}", self.env.store().join("prompt.md").display());
        let mut memories = vec![(claude_files(self.env).memory, None)];
        memories.extend(here.map(|r| (r.join("CLAUDE.local.md"), Some(r))));
        for (file, root) in memories {
            if !self.dry && !self.is_kept(&file) {
                if let Err(why) = self.line(&file, &line, None, root.as_deref()) {
                    self.keep(&file, &why);
                }
            }
        }
    }

    // ---- 끝 ----

    /// 우리 폴더의 것과 우리가 만든 빈 폴더. 남은 기록이 있으면 장부와 사본은 둔다.
    fn sweep(&mut self, purge: bool, made_by_lock: &[PathBuf]) -> Result<(), String> {
        let store = self.env.store();
        let gone = |r: std::io::Result<()>, what: &Path| match r {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", what.display())),
            _ => Ok(()),
        };
        gone(std::fs::remove_file(store.join("strict.json")), &store)?;
        // 비었을 때만 지워진다
        let _ = std::fs::remove_dir(&self.neutral);
        if purge {
            // 캐시에는 되돌릴 것이 없다
            let cache = self.env.cache.join("code-lanes");
            gone(std::fs::remove_dir_all(&cache), &cache)?;
        }
        if !self.m.files.is_empty() || !self.m.items.is_empty() {
            self.say(format!("the record of what is left stays in {}", store.join("installed.json").display()));
            return files::save(&self.m, self.env);
        }
        let mut made = std::mem::take(&mut self.m.created_dirs);
        made.extend(made_by_lock.iter().cloned());
        files::save(&self.m, self.env)?;
        if let Ok(sessions) = std::fs::read_dir(store.join("backup")) {
            for session in sessions.flatten() {
                let _ = std::fs::remove_dir(session.path());
            }
        }
        let _ = std::fs::remove_dir(store.join("backup"));
        // 잠금 파일은 맨 뒤에 지운다 — 없어지는 순간 다른 설치가 들어와 새 장부를 적는다. 그 앞에 나머지를 다 치운다
        if purge {
            // 이름을 아는 우리 것만 — 폴더가 다른 곳(dotfiles 저장소)을 가리키는 링크일 수도 있고, 사용자가 제 파일을 넣어 두었을 수도 있다
            let backup = store.join("backup");
            gone(std::fs::remove_dir_all(&backup), &backup)?;
            let mut others = Vec::new();
            for entry in std::fs::read_dir(&store).into_iter().flatten().flatten().filter(|e| e.file_name() != "setup.lock") {
                if ours_in_store(&entry.file_name().to_string_lossy()) {
                    gone(std::fs::remove_file(entry.path()), &entry.path())?;
                } else {
                    others.push(entry.file_name().to_string_lossy().into_owned());
                }
            }
            if !others.is_empty() {
                others.sort();
                self.say(format!("left in {} because code-lanes did not write it: {}", store.display(), others.join(", ").escape_default()));
            }
        }
        // 깊은 것부터. 무엇이 든 폴더는 남는다
        made.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        let (around, apart): (Vec<PathBuf>, Vec<PathBuf>) = made.into_iter().partition(|d| store.starts_with(d));
        for dir in apart {
            let _ = std::fs::remove_dir(dir);
        }
        #[cfg(test)]
        lock_goes(false);
        gone(std::fs::remove_file(store.join("setup.lock")), &store)?;
        #[cfg(test)]
        lock_goes(true);
        // 여기부터는 잠금이 없다 — 빈 폴더만 지워지므로 막 들어온 설치의 것은 남는다
        if purge {
            let _ = std::fs::remove_dir(&store);
        }
        for dir in around {
            let _ = std::fs::remove_dir(dir);
        }
        Ok(())
    }
}

/// 설정 폴더에서 설치와 서버가 쓰는 파일 — 장부 · 엄격 목록 · 등록부와, 쓰다 죽어 남은 임시 파일(files.rs · code-lanesd maps.rs 의 이름 꼴)
fn ours_in_store(name: &str) -> bool {
    let own = ["installed.json", "strict.json", "projects.json"];
    own.contains(&name) || name.starts_with("projects.json.tmp") || (name.starts_with('.') && name.contains(".code-lanes-tmp-"))
}

#[cfg(test)]
type LockWatch = Box<dyn FnMut(bool)>;

#[cfg(test)]
thread_local! {
    /// 시험이 잠금 파일을 지우기 바로 앞(false)과 뒤(true)에 끼어드는 자리
    static BEFORE_LOCK_GOES: std::cell::RefCell<Option<LockWatch>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn lock_goes(gone: bool) {
    if let Some(mut watch) = BEFORE_LOCK_GOES.take() {
        watch(gone);
        if !gone {
            BEFORE_LOCK_GOES.set(Some(watch));
        }
    }
}

/// 서버의 자물쇠(daemon.lock)를 쥔다 → 쥔 것(파일이 없으면 None). 다른 프로세스가 쥐고 있으면 서버가 아직 도는 것이라 Err
fn server_lock(cache: &Path) -> Result<Option<std::fs::File>, String> {
    let path = cache.join("daemon.lock");
    let file = match std::fs::OpenOptions::new().read(true).write(true).open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(_) => Err("a map server is still running".to_string()),
    }
}

/// 종료값 0 = 다 걷음 · 1 = 남은 것이 있음 · 2 = 안쪽 오류 · 잠김
pub fn run(env: &Env, purge: bool, dry_run: bool, out: &mut dyn Write) -> u8 {
    match remove_all(env, purge, dry_run, out) {
        Ok(left) => u8::from(left),
        Err(why) => {
            let _ = writeln!(out, "code-lanes uninstall: {why}");
            2
        }
    }
}

fn remove_all(env: &Env, purge: bool, dry_run: bool, out: &mut dyn Write) -> Result<bool, String> {
    let (_lock, made) = if dry_run { (None, Vec::new()) } else { lock(env).map(|(f, made)| (Some(f), made))? };
    let (m, unread) = match files::load(env) {
        Ok(m) => (m, None),
        // 장부를 못 읽어도 표시가 있는 것은 걷는다. 장부와 사본은 둔다
        Err(why) => (Manifest::default(), Some(why)),
    };
    let neutral = env.store().join(format!("run-{}", std::process::id()));
    let mut r = Removal { env, out, m, dry: dry_run, left: false, kept: Vec::new(), noted: Vec::new(), seen_mcp: Vec::new(), neutral };
    if !dry_run {
        // 되돌리기 전에 — 우리가 만든 폴더가 비어야 지워진다
        for gone in files::clear_leftovers(env, &r.m, &known_files(env)) {
            r.say(format!("removed a copy an interrupted run left behind: {}", gone.display()));
        }
        std::fs::create_dir_all(&r.neutral).map_err(|e| format!("{}: {e}", r.neutral.display()))?;
    }
    if let Some(why) = &unread {
        r.left = true;
        r.say(format!("{why}; removing only what carries the code-lanes mark"));
    }
    r.restore();
    r.items();
    r.scan();
    if !dry_run {
        r.forget_done();
    }
    let codex = codex_home(env).join("config.toml");
    if files::current(&codex).ok().flatten().map(String::from_utf8).and_then(Result::ok).is_some_and(|t| t.contains("[hooks.state.") && t.contains("hooks.json")) {
        r.say(format!("codex: hook approval records stay in {} (Codex wrote them, not code-lanes)", codex.display()));
    }
    if dry_run {
        return Ok(r.left);
    }
    let cache = env.cache.join("code-lanes");
    let stopped = Daemon::new(cache.clone(), env.bin.join("code-lanesd")).stop(STOP_LIMIT);
    if let Err(why) = &stopped {
        r.left = true;
        r.say(why);
    }
    // 도는 서버의 캐시 · 등록부를 지우면 자물쇠가 사라져 서버가 둘이 된다. 다 지울 때까지 새 서버도 못 뜨게 쥐고 있는다
    let server = if purge && unread.is_none() { stopped.and_then(|()| server_lock(&cache).inspect_err(|why| r.say(why))) } else { Ok(None) };
    if server.is_err() {
        r.left = true;
        r.say(format!("{} and {} were not deleted; close your AI tools and run `code-lanes uninstall --purge` again", cache.display(), env.store().display()));
    }
    match unread {
        None => r.sweep(purge && server.is_ok(), &made)?,
        Some(_) => {
            let _ = std::fs::remove_dir(&r.neutral);
        }
    }
    r.say("restart any running AI tool - a code-lanes server it still has open can start the map server again");
    Ok(r.left)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::testing::Sandbox;
    use std::os::unix::fs::DirBuilderExt;

    const MINE: &str = "{\n  \"theme\": \"mine\"\n}\n";

    /// 사용자의 설정이 있던 자리에 훅과 불러오기 글까지 넣은 설치 → 설정 파일
    fn installed(sb: &Sandbox) -> PathBuf {
        for name in ["code-lanes", "code-lanes-hook", "code-lanesd"] {
            std::fs::write(sb.env.bin.join(name), "x").expect("실행 파일 자리");
        }
        let settings = sb.env.home.join(".claude/settings.json");
        std::fs::create_dir_all(settings.parent().expect("폴더")).expect("폴더");
        std::fs::write(&settings, MINE).expect("설정");
        let o = crate::setup::Opts { agents: vec![Agent::Claude], scope: Scope::User, hooks: true, strict: None, prompt_include: true, dry_run: false };
        crate::setup::run(&sb.env, &o, &mut Vec::new());
        assert!(std::fs::read_to_string(&settings).expect("설정").contains("--managed"));
        settings
    }

    fn uninstalled(sb: &Sandbox, purge: bool, dry: bool) -> (u8, String) {
        let mut said = Vec::new();
        let code = run(&sb.env, purge, dry, &mut said);
        (code, String::from_utf8_lossy(&said).into_owned())
    }

    fn drop_backups(sb: &Sandbox) {
        for rec in files::load(&sb.env).expect("장부").files {
            rec.backup.iter().for_each(|b| std::fs::remove_file(b).expect("백업 지우기"));
        }
    }

    /// 백업이 사라진 채로 '되돌리기' 를 하면 사용자의 파일이 지워진다 — 우리 것만 빼야 한다
    #[test]
    fn a_file_that_was_there_is_not_deleted_when_its_backup_is_gone() {
        let sb = Sandbox::new("no-backup");
        let settings = installed(&sb);
        drop_backups(&sb);
        let (_, said) = uninstalled(&sb, false, true);
        assert!(!said.contains(&format!("restored {}", settings.display())), "미리 보기도 되돌린다고 하지 않는다: {said}");
        assert!(said.contains(&format!("would remove the code-lanes part of {}", settings.display())), "{said}");
        let (code, said) = uninstalled(&sb, false, false);
        assert_eq!(std::fs::read_to_string(&settings).ok().as_deref(), Some(MINE), "{said}");
        assert_eq!(code, 0, "{said}");
        assert!(!said.contains(&format!("restored {}", settings.display())), "{said}");
        // 백업이 있으면 그대로 되돌리고, 없던 파일은 지운다
        let sb = Sandbox::new("with-backup");
        let settings = installed(&sb);
        let memory = sb.env.home.join(".claude/CLAUDE.md");
        assert!(memory.is_file());
        let (code, said) = uninstalled(&sb, false, false);
        assert_eq!((code, std::fs::read_to_string(&settings).ok().as_deref()), (0, Some(MINE)), "{said}");
        assert!(said.contains(&format!("restored {}", settings.display())) && !memory.exists(), "{said}");
    }

    /// 설치 전부터 있던 `prompt.md` 도 사용자의 것이다
    #[test]
    fn a_prompt_file_that_was_there_is_kept_when_it_cannot_be_restored() {
        let sb = Sandbox::new("own-prompt");
        let prompt = sb.env.store().join("prompt.md");
        std::fs::create_dir_all(sb.env.store()).expect("폴더");
        std::fs::write(&prompt, "my notes").expect("쓰기");
        installed(&sb);
        std::fs::write(&prompt, "my notes, again").expect("설치 뒤에 고침");
        let (_, said) = uninstalled(&sb, false, true);
        assert!(said.contains(&format!("left in place - {}", prompt.display())), "{said}");
        let (code, said) = uninstalled(&sb, false, false);
        assert_eq!((code, std::fs::read_to_string(&prompt).ok().as_deref()), (1, Some("my notes, again")), "{said}");
        // 고쳐서는 풀리지 않는다 — 풀리는 길(치우기 · 설치 전 사본을 도로 놓기)을 알린다
        let backup = files::load(&sb.env).expect("장부").files.into_iter().find(|f| f.path == prompt).and_then(|f| f.backup).expect("백업");
        assert!(said.contains("move or delete that file, then run `code-lanes uninstall` again") && said.contains(&format!("earlier text is in {}; save it first", backup.display())), "{said}");
        std::fs::rename(&prompt, sb.env.home.join("moved")).expect("옮기기");
        assert_eq!((uninstalled(&sb, false, false).0, sb.env.store().join("installed.json").exists(), backup.exists()), (0, false, false));
        // 사본까지 사라졌으면 사본 이야기를 하지 않는다
        let sb = Sandbox::new("own-prompt-gone");
        let prompt = sb.env.store().join("prompt.md");
        std::fs::create_dir_all(sb.env.store()).expect("폴더");
        std::fs::write(&prompt, "my notes").expect("쓰기");
        installed(&sb);
        drop_backups(&sb);
        let (code, said) = uninstalled(&sb, false, false);
        assert!(code == 1 && prompt.exists() && said.contains("move or delete that file") && !said.contains("earlier text"), "{said}");
        // 우리가 만든 것은 지운다
        let sb = Sandbox::new("our-prompt");
        installed(&sb);
        assert!(sb.env.store().join("prompt.md").is_file());
        assert_eq!(uninstalled(&sb, false, false).0, 0);
        assert!(!sb.env.store().join("prompt.md").exists());
    }

    /// 폴더를 통째로 지우는 사이에 들어온 설치의 장부가 함께 지워지면 안 된다
    #[test]
    fn purge_does_not_take_a_setup_that_just_started() {
        let sb = Sandbox::new("purge-race");
        installed(&sb);
        std::fs::write(sb.env.store().join("projects.json"), "{}").expect("서버의 등록부");
        let record = sb.env.store().join("installed.json");
        // 잠금 파일이 없어지는 바로 그때 다른 설치가 들어온다
        let (env, theirs) = (sb.env.clone(), record.clone());
        BEFORE_LOCK_GOES.set(Some(Box::new(move |gone| {
            if gone {
                let (_held, _) = lock(&env).expect("잠금은 비었다");
                std::fs::write(&theirs, "theirs").expect("새 장부");
            } else {
                assert!(lock(&env).is_err(), "아직 지우는 중이면 못 들어온다");
                assert!(!env.store().join("projects.json").exists(), "잠금보다 먼저 비운다");
            }
        })));
        let (_, said) = uninstalled(&sb, true, false);
        assert!(BEFORE_LOCK_GOES.take().is_none(), "불렸다");
        assert_eq!(std::fs::read_to_string(&record).ok().as_deref(), Some("theirs"), "{said}");
        // 아무도 안 오면 남는 것이 없다
        let sb = Sandbox::new("purge-alone");
        installed(&sb);
        std::fs::create_dir_all(sb.env.cache.join("code-lanes/maps")).expect("캐시");
        let (code, said) = uninstalled(&sb, true, false);
        assert_eq!((code, sb.env.store().exists(), sb.env.cache.join("code-lanes").exists()), (0, false, false), "{said}");
    }

    /// 설정 폴더가 다른 곳을 가리키는 링크여도, 사용자가 제 파일을 넣어 두었어도 우리 것만 지운다
    #[test]
    fn purge_deletes_only_what_code_lanes_wrote() {
        for linked in [true, false] {
            let sb = Sandbox::new(if linked { "purge-linked" } else { "purge-shared" });
            let store = sb.env.store();
            let real = if linked { sb.env.home.join("dot/code-lanes") } else { store.clone() };
            std::fs::create_dir_all(real.join("notes")).expect("폴더");
            std::fs::write(real.join("notes/n.md"), "n").expect("쓰기");
            std::fs::write(real.join("prompt.md"), "my notes").expect("쓰기");
            if linked {
                std::fs::create_dir_all(store.parent().expect("윗폴더")).expect("폴더");
                std::os::unix::fs::symlink(&real, &store).expect("링크");
            }
            installed(&sb);
            for ours in ["projects.json", "projects.json.tmp1-2", ".installed.json.code-lanes-tmp-1"] {
                std::fs::write(store.join(ours), "{}").expect("등록부");
            }
            let (code, said) = uninstalled(&sb, true, false);
            let mut left: Vec<String> = std::fs::read_dir(&real).expect("폴더").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            left.sort();
            assert_eq!((code, left), (0, vec!["notes".to_string(), "prompt.md".to_string()]), "linked={linked} {said}");
            assert_eq!(std::fs::read_to_string(real.join("prompt.md")).ok().as_deref(), Some("my notes"));
            assert!(real.join("notes/n.md").is_file() && said.contains("code-lanes did not write it: notes, prompt.md"), "{said}");
        }
    }

    /// 우리가 만든 `prompt.md` 라도 사용자가 글을 보탰으면 말없이 지우지 않는다
    #[test]
    fn a_prompt_file_the_user_added_to_is_kept() {
        let sb = Sandbox::new("prompt-added");
        installed(&sb);
        let prompt = sb.env.store().join("prompt.md");
        let more = format!("{}\nmine\n", std::fs::read_to_string(&prompt).expect("글"));
        std::fs::write(&prompt, &more).expect("보탬");
        let (code, said) = uninstalled(&sb, true, false);
        assert_eq!((code, std::fs::read_to_string(&prompt).ok()), (1, Some(more)), "{said}");
        assert!(said.contains("was changed after setup"), "{said}");
    }

    /// 서버가 안 꺼졌으면 그 서버가 쓰는 캐시와 등록부를 지우지 않는다
    #[test]
    fn purge_keeps_the_cache_of_a_server_that_still_runs() {
        let sb = Sandbox::new("purge-live");
        installed(&sb);
        let cache = sb.env.cache.join("code-lanes");
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&cache).expect("캐시");
        std::fs::write(cache.join("map.json"), "{}").expect("지도");
        let registry = sb.env.store().join("projects.json");
        std::fs::write(&registry, "{}").expect("등록부");
        // 답은 없지만 서버의 자물쇠를 쥐고 있다
        let held = std::fs::File::create(cache.join("daemon.lock")).expect("자물쇠");
        held.try_lock().expect("잠금");
        let (code, said) = uninstalled(&sb, true, false);
        assert_eq!((code, cache.join("map.json").exists(), registry.exists()), (1, true, true), "{said}");
        assert!(said.contains("run `code-lanes uninstall --purge` again"), "{said}");
        assert!(!sb.env.store().join("installed.json").exists(), "설정은 다 걷었다");
        drop(held);
        let (code, said) = uninstalled(&sb, true, false);
        assert_eq!((code, cache.exists(), sb.env.store().exists()), (0, false, false), "{said}");
    }

    #[test]
    fn marker_needs_name_verb_and_flag() {
        for yes in [
            "'/x/code-lanes-hook' assist --agent claude --managed",
            "'/a b/code-lanes-hook' trace --managed",
            r"'/a'\''b/code-lanes-hook' assist --agent codex --managed",
            "'/x/code-lanes-hook' assist --agent gemini --managed 2>/dev/null || true",
            "code-lanes-hook trace --managed",
        ] {
            assert!(is_ours(yes), "{yes}");
        }
        for no in [
            "code-lanes-hook trace",
            "other --managed",
            "'/x/code-lanes-hook' guard --managed",
            "'/x/not-code-lanes-hook' trace --managed",
            "echo code-lanes-hook trace --managed",
            "'/x/code-lanes-hook' trace --managed-by-me",
            "",
        ] {
            assert!(!is_ours(no), "{no}");
        }
    }
}
