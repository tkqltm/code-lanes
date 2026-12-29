//! 설치가 고치는 파일의 장부 — `<설정>/code-lanes/installed.json`, 백업 · `after` 사본, 원자적 쓰기.
//!
//! 고치기 앞에 `touch`(백업 또는 dirty 판정), 직접 쓸 것은 `plan_after` 로 먼저 적고, 고친 뒤 `settle`.
//! 지울 때 지금 바이트가 `after` 와 같고 dirty 가 아니면 백업을 그대로 되돌린다(uninstall.rs).
//! Claude 전역 파일에는 비밀 값이 있을 수 있어 사본을 만들지 않는다.
use crate::agents::{claude_files, Agent, Env, Scope};
use crate::jsonedit::Splice;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
const LIST: &str = "installed.json";
/// 설정 · 장부 파일의 윗선 — 이보다 크면 설정 파일이 아니다
const LIMIT: u64 = 32 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Mcp,
    Hooks,
    Plugin,
    Prompt,
}

impl ItemKind {
    const ALL: [ItemKind; 4] = [ItemKind::Mcp, ItemKind::Hooks, ItemKind::Plugin, ItemKind::Prompt];

    fn name(self) -> &'static str {
        match self {
            ItemKind::Mcp => "mcp",
            ItemKind::Hooks => "hooks",
            ItemKind::Plugin => "plugin",
            ItemKind::Prompt => "prompt",
        }
    }
}

/// 우리가 손댄 파일 하나
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRec {
    pub path: PathBuf,
    /// 설치 전에 있었는가
    pub existed: bool,
    /// 설치 전 권한(없었으면 0)
    pub mode: u32,
    /// 설치 전 바이트의 사본
    pub backup: Option<PathBuf>,
    /// 우리가 마지막으로 남긴 바이트의 사본
    pub after: Option<PathBuf>,
    /// 우리 아닌 손이 고쳤다 — 백업으로 되돌리지 않는다
    pub dirty: bool,
}

/// 우리가 넣은 것 하나
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub agent: Agent,
    pub kind: ItemKind,
    pub scope: Scope,
    /// project 범위의 git 뿌리
    pub root: Option<PathBuf>,
    pub file: PathBuf,
    /// 넣은 `<M>` · `<H>`
    pub command: String,
    /// add 뒤에 읽은 우리 MCP 항목
    pub entry: Option<String>,
    pub splices: Vec<Splice>,
}

/// `setup --no-hooks` 로 훅을 일부러 안 붙인 자리 — `doctor` 가 "훅 없음" 을 탈로 세지 않게. 이것만으로는 장부를 남기지 않는다(우리가 넣은 것이 없으면 장부도 없다).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declined {
    pub agent: Agent,
    pub scope: Scope,
    /// project 범위의 git 뿌리
    pub root: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Manifest {
    pub version: u32,
    pub files: Vec<FileRec>,
    pub items: Vec<Item>,
    /// 우리가 만든 폴더(윗폴더 먼저)
    pub created_dirs: Vec<PathBuf>,
    /// 훅을 일부러 안 붙인 자리
    pub declined: Vec<Declined>,
    /// 이번 실행의 사본 폴더
    session: PathBuf,
    /// Claude 전역 파일 — 어떤 사본도 만들지 않는다
    secret: PathBuf,
    copies: u32,
    /// settle 하기 전의 기록 — rollback 이 되돌린다
    stash: Vec<(PathBuf, Option<FileRec>)>,
}

#[derive(Debug)]
pub enum WriteError {
    /// 읽어 둔 것과 지금 바이트가 다르다 — 쓰지 않았다
    Changed,
    Io(String),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::Changed => f.write_str("the file changed while code-lanes was editing it"),
            WriteError::Io(why) => f.write_str(why),
        }
    }
}

fn io_at(path: &Path, e: &std::io::Error) -> String {
    format!("{}: {e}", path.display())
}

/// 설정 · 장부 파일은 모두 이것으로 읽는다. 없으면 None. 보통 파일이 아니거나 너무 크면 Err —
/// 저장소에 커밋된 링크 하나가 끝없는 장치를 가리킬 수 있다.
pub fn current(path: &Path) -> Result<Option<Vec<u8>>, String> {
    // 열기 전에 본다 — FIFO 는 여는 것부터 멈춘다
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(format!("{} is not a regular file", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io_at(path, &e)),
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes)).map_err(|e| io_at(path, &e))?;
    if bytes.len() as u64 > LIMIT {
        return Err(format!("{} is too big for a settings file (over {} MB)", path.display(), LIMIT >> 20));
    }
    Ok(Some(bytes))
}

pub fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// 링크와 `..` 를 모두 푼 자리. 아직 없는 마디는 적힌 대로 잇는다. 링크가 서로 돌면 None.
fn resolve(path: &Path) -> Option<PathBuf> {
    let parts = |p: &Path| p.components().rev().map(|c| c.as_os_str().to_os_string()).collect::<Vec<_>>();
    let (mut todo, mut done, mut hops) = (parts(path), PathBuf::new(), 0);
    while let Some(part) = todo.pop() {
        if part == "/" {
            done = PathBuf::from("/");
        } else if part == ".." {
            done.pop();
        } else if part != "." {
            let next = done.join(&part);
            match std::fs::read_link(&next) {
                Ok(to) if hops < 40 => {
                    hops += 1;
                    todo.extend(parts(&to));
                }
                Ok(_) => return None,
                Err(_) => done = next,
            }
        }
    }
    Some(done)
}

/// 저장소 `root` 안의 자리로 적힌 `file` 이 링크를 따라 저장소 밖(또는 `.git` 안)에 닿으면 그 까닭.
/// project 범위의 쓰기 · 지우기는 모두 이 판정을 지난다 — 링크는 저장소에 커밋돼 올 수 있다.
pub fn escapes(root: Option<&Path>, file: &Path) -> Option<String> {
    let root = root.filter(|r| file.starts_with(r))?;
    let inside = match (resolve(file), resolve(root)) {
        (Some(real), Some(home)) => real.starts_with(&home) && !real.starts_with(home.join(".git")),
        _ => false,
    };
    (!inside).then(|| format!("{} leads outside the repository through a symlink", file.display()))
}

/// `file`(저장소 `root` 안의 자리로 적힌 것)까지 가는 길에 링크가 있으면 실제로 닿는 자리
pub fn through_link(root: &Path, file: &Path) -> Option<PathBuf> {
    let rel = file.strip_prefix(root).ok()?;
    let real = resolve(file)?;
    (real != resolve(root)?.join(rel)).then_some(real)
}

/// 우리가 만든 파일을 지운다. 링크는 우리가 만들지 않으므로 지우지 않는다. 이미 없으면 된 것이다.
pub fn remove_ours(path: &Path) -> Result<(), String> {
    if is_link(path) {
        return Err(format!("{} is a symlink code-lanes did not make; it is not deleted", path.display()));
    }
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_at(path, &e)),
        _ => Ok(()),
    }
}

/// 링크를 따라간 실제 자리(대상이 아직 없어도)
fn real_target(path: &Path) -> PathBuf {
    let mut at = path.to_path_buf();
    for _ in 0..40 {
        let Ok(next) = std::fs::read_link(&at) else { break };
        at = at.parent().map_or_else(|| next.clone(), |dir| dir.join(&next));
    }
    at
}

#[cfg(test)]
thread_local! {
    /// 시험이 폴더 fsync 를 실패시키는 자리(디스크가 찬 것 흉내)
    pub static SYNC_FAILS_IN: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if SYNC_FAILS_IN.with_borrow(|d| d.as_deref() == Some(dir)) {
        return Err(std::io::Error::from_raw_os_error(libc::ENOSPC));
    }
    std::fs::File::open(dir)?.sync_all()
}

/// 원자적 쓰기 — 링크면 대상 파일에, 옆 임시 파일 · fsync · 이름 바꾸기.
/// 이름을 바꾸기 직전에 `expect`(None = 없어야 함)와 지금 바이트가 다르면 쓰지 않고 `Changed`.
pub fn write_atomic(path: &Path, bytes: &[u8], mode: u32, expect: Option<&[u8]>) -> Result<(), WriteError> {
    let target = real_target(path);
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else { return Err(WriteError::Io(format!("{}: not a file path", path.display()))) };
    let io = |e: std::io::Error| WriteError::Io(io_at(path, &e));
    let tmp = dir.join(format!(".{}.code-lanes-tmp-{}", name.to_string_lossy(), std::process::id()));
    let written = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(mode).open(&tmp).map_err(io)?;
        // umask 와 상관없이 원래 권한
        file.set_permissions(std::fs::Permissions::from_mode(mode)).map_err(io)?;
        file.write_all(bytes).and_then(|()| file.sync_all()).map_err(io)?;
        if current(&target).map_err(WriteError::Io)?.as_deref() != expect {
            return Err(WriteError::Changed);
        }
        std::fs::rename(&tmp, &target).map_err(io)
    })();
    if written.is_err() {
        // 이름을 못 바꿨으면 임시 파일만 남는다 — 지우기에 실패해도 알릴 것은 처음 오류다
        let _ = std::fs::remove_file(&tmp);
        return written;
    }
    // 이름은 이미 바뀌었다. 폴더 fsync 가 실패했다고 '못 썼다' 고 하면 부른 쪽이 장부와 백업을 버린다
    let _ = sync_dir(dir);
    Ok(())
}

/// `.<이름>.code-lanes-tmp-<pid>` → 이름
fn tmp_of(name: &std::ffi::OsStr) -> Option<&str> {
    let (of, pid) = name.to_str()?.strip_prefix('.')?.rsplit_once(".code-lanes-tmp-")?;
    (!pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit())).then_some(of)
}

fn entries(dir: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(dir).into_iter().flatten().filter_map(Result::ok)
}

/// 쓰는 중에 끊긴 설치 · 지우기가 남긴 임시 파일(설정 전체의 사본이다)과 빈 `run-<pid>` 를 치운다 → 치운 파일.
/// 잠금을 쥔 뒤에만 부른다 — 이 이름으로 쓰는 것은 setup · uninstall 뿐이라 남아 있는 것은 모두 죽은 실행의 것이다.
pub fn clear_leftovers(env: &Env, m: &Manifest, also: &[(PathBuf, Option<PathBuf>)]) -> Vec<PathBuf> {
    let mut dead = Vec::new();
    // 설정 파일: 임시 파일은 링크를 따라간 대상 옆에 생긴다. project 자리는 저장소 밖에 닿으면 지우지도 않는다
    let recorded = m.files.iter().map(|f| (&f.path, m.items.iter().find(|i| i.file == f.path).and_then(|i| i.root.as_deref())));
    for (file, root) in recorded.chain(also.iter().map(|(f, root)| (f, root.as_deref()))) {
        if escapes(root, file).is_some() {
            continue;
        }
        let target = real_target(file);
        let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else { continue };
        dead.extend(entries(dir).filter(|e| tmp_of(&e.file_name()).is_some_and(|of| name == of)).map(|e| e.path()));
    }
    // 우리 폴더: 장부 · 엄격 목록 · 사본의 것
    let store = env.store();
    let mut folders = vec![store.clone(), store.join("backup")];
    folders.extend(entries(&store.join("backup")).map(|e| e.path()));
    for dir in folders {
        dead.extend(entries(&dir).filter(|e| tmp_of(&e.file_name()).is_some()).map(|e| e.path()));
    }
    dead.sort();
    dead.dedup();
    dead.retain(|file| std::fs::remove_file(file).is_ok());
    // 도구를 부르던 폴더 — 비었을 때만 지워진다
    for run in entries(&store).filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("run-"))) {
        let _ = std::fs::remove_dir(run.path());
    }
    dead
}

/// 없는 폴더(윗폴더까지)를 만들며 `created_dirs` 에 적는다. `mode` 는 새로 만드는 것의 권한.
pub fn make_dirs(m: &mut Manifest, dir: &Path) -> Result<(), String> {
    let missing: Vec<&Path> = dir.ancestors().take_while(|d| !d.as_os_str().is_empty() && std::fs::symlink_metadata(d).is_err()).collect();
    for d in missing.into_iter().rev() {
        match std::fs::create_dir(d) {
            Ok(()) => {
                if !m.created_dirs.iter().any(|c| c == d) {
                    m.created_dirs.push(d.to_path_buf());
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(io_at(d, &e)),
        }
    }
    Ok(())
}

impl Manifest {
    /// 사본 하나를 0700 폴더에 0600 으로
    fn copy(&mut self, of: &Path, what: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.session).map_err(|e| io_at(&self.session, &e))?;
        loop {
            self.copies += 1;
            let name = of.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let path = self.session.join(format!("{}-{what}-{name}", self.copies));
            if !path.exists() {
                write_atomic(&path, bytes, 0o600, None).map_err(|e| e.to_string())?;
                return Ok(path);
            }
        }
    }

    fn at(&self, file: &Path) -> Option<usize> {
        self.files.iter().position(|f| f.path == file).or_else(|| self.files.iter().position(|f| same_file(&f.path, file)))
    }

    /// 비밀 값이 든 전역 파일인가 — 다른 설정 파일이 링크로 그것을 가리켜도
    fn is_secret(&self, file: &Path) -> bool {
        same_file(file, &self.secret)
    }

    /// 같은 파일(링크로 가리키는 다른 이름까지)의 기록이 있으면 그 이름, 없으면 `file`
    pub fn recorded(&self, file: &Path) -> PathBuf {
        self.at(file).map_or_else(|| file.to_path_buf(), |i| self.files[i].path.clone())
    }
}

/// 같은 파일인가 — 설정 폴더나 설정 파일을 링크로 가리켜도 같은 것으로 본다. 경로 글자만 견주면
/// 남겨 두기로 한 파일을 다른 이름으로 다시 고치거나, 우리 글이 든 것을 설치 전 사본으로 삼는다
pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// 사본을 지운다 — 이미 없으면 된 것이다
fn drop_copy(path: Option<&PathBuf>) {
    let Some(path) = path else { return };
    let _ = std::fs::remove_file(path);
    // 비었을 때만 지워진다
    if let Some(dir) = path.parent() {
        let _ = std::fs::remove_dir(dir);
    }
}

fn path_of(v: &Value) -> Option<PathBuf> {
    v.as_str().map(PathBuf::from)
}

fn utf8(path: &Path) -> Result<&str, String> {
    path.to_str().ok_or_else(|| format!("{}: path is not UTF-8", path.display()))
}

fn to_json(m: &Manifest) -> Result<Value, String> {
    let text = |p: &Option<PathBuf>| p.as_deref().map(utf8).transpose().map(|p| p.map_or(Value::Null, Value::from));
    let files = m
        .files
        .iter()
        .map(|f| Ok(json!({"path": utf8(&f.path)?, "existed": f.existed, "mode": f.mode, "backup": text(&f.backup)?, "after": text(&f.after)?, "dirty": f.dirty})))
        .collect::<Result<Vec<_>, String>>()?;
    let items = m
        .items
        .iter()
        .map(|i| {
            let splices: Vec<Value> = i.splices.iter().map(|s| json!({"at": s.at, "inserted": s.inserted, "replaced": s.replaced})).collect();
            Ok(json!({"agent": i.agent.name(), "kind": i.kind.name(), "scope": i.scope.name(), "root": text(&i.root)?,
                "file": utf8(&i.file)?, "command": i.command, "entry": i.entry, "splices": splices}))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let dirs = m.created_dirs.iter().map(|d| utf8(d)).collect::<Result<Vec<_>, _>>()?;
    let mut out = json!({"version": m.version, "files": files, "items": items, "created_dirs": dirs});
    // 없으면 열쇠를 안 쓴다 — 훅을 붙인 설치의 장부 바이트는 그대로
    if !m.declined.is_empty() {
        let declined = m.declined.iter().map(|d| Ok(json!({"agent": d.agent.name(), "scope": d.scope.name(), "root": text(&d.root)?}))).collect::<Result<Vec<_>, String>>()?;
        out["hooks_declined"] = Value::Array(declined);
    }
    Ok(out)
}

fn file_of(v: &Value) -> Option<FileRec> {
    Some(FileRec {
        path: path_of(&v["path"])?,
        existed: v["existed"].as_bool()?,
        mode: u32::try_from(v["mode"].as_u64()?).ok()?,
        backup: path_of(&v["backup"]),
        after: path_of(&v["after"]),
        dirty: v["dirty"].as_bool()?,
    })
}

fn item_of(v: &Value) -> Option<Item> {
    let splice = |s: &Value| {
        Some(Splice {
            at: s["at"].as_array()?.iter().map(|k| k.as_str().map(String::from)).collect::<Option<_>>()?,
            inserted: s["inserted"].as_str()?.to_string(),
            replaced: s["replaced"].as_str()?.to_string(),
        })
    };
    let kind = v["kind"].as_str()?;
    Some(Item {
        agent: Agent::named(v["agent"].as_str()?)?,
        kind: ItemKind::ALL.into_iter().find(|k| k.name() == kind)?,
        scope: Scope::named(v["scope"].as_str()?)?,
        root: path_of(&v["root"]),
        file: path_of(&v["file"])?,
        command: v["command"].as_str()?.to_string(),
        entry: v["entry"].as_str().map(String::from),
        splices: v["splices"].as_array()?.iter().map(splice).collect::<Option<_>>()?,
    })
}

fn declined_of(v: &Value) -> Option<Declined> {
    Some(Declined { agent: Agent::named(v["agent"].as_str()?)?, scope: Scope::named(v["scope"].as_str()?)?, root: path_of(&v["root"]) })
}

/// 장부 파일에서 읽은 것 — 파일 기록 · 넣은 것 · 만든 폴더 · 훅을 일부러 안 붙인 자리
type Parsed = (Vec<FileRec>, Vec<Item>, Vec<PathBuf>, Vec<Declined>);

fn parse(bytes: &[u8]) -> Option<Parsed> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    if v["version"].as_u64() != Some(u64::from(VERSION)) {
        return None;
    }
    Some((
        v["files"].as_array()?.iter().map(file_of).collect::<Option<_>>()?,
        v["items"].as_array()?.iter().map(item_of).collect::<Option<_>>()?,
        v["created_dirs"].as_array()?.iter().map(path_of).collect::<Option<_>>()?,
        match v.get("hooks_declined") {
            None => Vec::new(),
            Some(list) => list.as_array()?.iter().map(declined_of).collect::<Option<_>>()?,
        },
    ))
}

/// 장부를 읽는다. 없으면 빈 것, 못 읽으면 Err(setup 은 멈춘다).
pub fn load(env: &Env) -> Result<Manifest, String> {
    let list = env.store().join(LIST);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let session = env.store().join("backup").join(format!("{now}-{}", std::process::id()));
    let mut m = Manifest { version: VERSION, session, secret: claude_files(env).global, ..Manifest::default() };
    let Some(bytes) = current(&list)? else { return Ok(m) };
    let Some((files, items, dirs, declined)) = parse(&bytes) else { return Err(format!("{}: cannot read the install record", list.display())) };
    (m.files, m.items, m.created_dirs, m.declined) = (files, items, dirs, declined);
    Ok(m)
}

/// 장부를 적는다. 비었으면 지운다.
pub fn save(m: &Manifest, env: &Env) -> Result<(), String> {
    let list = env.store().join(LIST);
    let was = current(&list)?;
    if m.files.is_empty() && m.items.is_empty() && m.created_dirs.is_empty() {
        return match was {
            Some(_) => std::fs::remove_file(&list).map_err(|e| io_at(&list, &e)),
            None => Ok(()),
        };
    }
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(env.store()).map_err(|e| io_at(&env.store(), &e))?;
    let text = format!("{:#}\n", to_json(m)?);
    write_atomic(&list, text.as_bytes(), 0o600, was.as_deref()).map_err(|e| format!("{}: {e}", list.display()))
}

/// 지금 바이트가 우리가 남긴(또는 손대기 전) 그대로인가
fn untouched(rec: &FileRec, now: Option<&[u8]>) -> Result<bool, String> {
    let of = |p: &Option<PathBuf>| p.as_deref().map(current).transpose().map(Option::flatten);
    Ok(match (&rec.after, rec.existed) {
        (Some(_), _) => of(&rec.after)?.as_deref() == now && now.is_some(),
        // 고치다 만 기록은 설치 전과 견준다
        (None, true) => of(&rec.backup)?.as_deref() == now && now.is_some(),
        (None, false) => now.is_none(),
    })
}

/// 고치기 앞 — 기록이 없으면 백업, 있으면 우리가 남긴 것과 견줘 다르면 dirty
pub fn touch(m: &mut Manifest, file: &Path) -> Result<(), String> {
    let now = current(file)?;
    if let Some(i) = m.at(file) {
        m.stash.push((file.to_path_buf(), Some(m.files[i].clone())));
        if !m.files[i].dirty && !untouched(&m.files[i], now.as_deref())? {
            m.files[i].dirty = true;
        }
        return Ok(());
    }
    let meta = std::fs::metadata(file).ok();
    let secret = m.is_secret(file);
    let backup = match &now {
        Some(bytes) if !secret => Some(m.copy(file, "backup", bytes)?),
        _ => None,
    };
    m.stash.push((file.to_path_buf(), None));
    m.files.push(FileRec { path: file.to_path_buf(), existed: now.is_some(), mode: meta.map_or(0, |x| x.mode() & 0o7777), backup, after: None, dirty: secret });
    Ok(())
}

/// 우리가 직접 쓸 바이트를 쓰기 전에 적어 둔다
pub fn plan_after(m: &mut Manifest, file: &Path, bytes: &[u8]) -> Result<(), String> {
    let i = m.at(file).ok_or_else(|| format!("{}: not in the install record", file.display()))?;
    if !m.is_secret(file) {
        let copy = m.copy(file, "after", bytes)?;
        m.files[i].after = Some(copy);
    }
    Ok(())
}

/// 고친 뒤 — 지금 바이트를 `after` 로 남긴다
pub fn settle(m: &mut Manifest, file: &Path) -> Result<(), String> {
    let i = m.at(file).ok_or_else(|| format!("{}: not in the install record", file.display()))?;
    let now = current(file)?;
    if !m.is_secret(file) {
        let kept = m.files[i].after.as_deref().map(current).transpose()?.flatten();
        if now != kept {
            let fresh = now.as_deref().map(|bytes| m.copy(file, "after", bytes)).transpose()?;
            // 쓰겠다고 적어 둔 것과 다르게 남았다 — 적어 둔 사본은 버린다
            let planned = std::mem::replace(&mut m.files[i].after, fresh);
            if !m.stash.iter().any(|(_, b)| b.as_ref().is_some_and(|b| b.after == planned)) {
                drop_copy(planned.as_ref());
            }
        }
    }
    let after = m.files[i].after.clone();
    for (_, before) in m.stash.iter().filter(|(p, _)| p == file) {
        if let Some(old) = before.as_ref().and_then(|b| b.after.as_ref()).filter(|old| Some(*old) != after.as_ref()) {
            drop_copy(Some(old));
        }
    }
    m.stash.retain(|(p, _)| p != file);
    Ok(())
}

/// 실패했고 파일이 그대로일 때 — 기록을 `touch` 앞으로 되돌린다(새 기록이면 백업까지 걷는다)
pub fn rollback(m: &mut Manifest, file: &Path) {
    let Some(n) = m.stash.iter().rposition(|(p, _)| p == file) else { return };
    let (_, before) = m.stash.remove(n);
    let Some(i) = m.at(file) else { return };
    let new_after = m.files[i].after.clone().filter(|a| before.as_ref().and_then(|b| b.after.as_ref()) != Some(a));
    drop_copy(new_after.as_ref());
    match before {
        Some(before) => m.files[i] = before,
        None => {
            drop_copy(m.files[i].backup.clone().as_ref());
            m.files.remove(i);
        }
    }
}

/// 지우기에 성공한 파일 — 사본과 기록(파일 · 넣은 것)을 뺀다
pub fn forget(m: &mut Manifest, file: &Path) {
    if let Some(i) = m.at(file) {
        let rec = m.files.remove(i);
        drop_copy(rec.backup.as_ref());
        drop_copy(rec.after.as_ref());
    }
    m.items.retain(|item| item.file != file);
    m.stash.retain(|(p, _)| p != file);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::testing::Sandbox;
    use std::os::unix::fs::{symlink, PermissionsExt};

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).expect("정보").permissions().mode() & 0o7777
    }

    fn set_mode(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("권한");
    }

    fn text(path: &Path) -> String {
        std::fs::read_to_string(path).expect("읽기")
    }

    #[test]
    fn write_atomic_keeps_mode_and_link() {
        let sb = Sandbox::new("atomic");
        for (name, want) in [("a", 0o600), ("b", 0o644), ("c", 0o666)] {
            let file = sb.dir.join(name);
            std::fs::write(&file, "old").expect("쓰기");
            set_mode(&file, want);
            write_atomic(&file, b"new", want, Some(b"old")).expect("원자 쓰기");
            assert_eq!((text(&file).as_str(), mode(&file)), ("new", want), "{name}");
        }
        let target = sb.dir.join("real");
        std::fs::write(&target, "old").expect("쓰기");
        let link = sb.dir.join("link");
        symlink("real", &link).expect("링크");
        write_atomic(&link, b"new", 0o600, Some(b"old")).expect("링크로 쓰기");
        assert!(std::fs::symlink_metadata(&link).expect("링크").file_type().is_symlink());
        assert_eq!(text(&target), "new");
        let fresh = sb.dir.join("fresh");
        write_atomic(&fresh, b"x", 0o600, None).expect("새 파일");
        assert_eq!(mode(&fresh), 0o600);
        let left: Vec<_> = std::fs::read_dir(&sb.dir).expect("폴더").filter_map(|e| e.ok().map(|e| e.file_name())).filter(|n| n.to_string_lossy().contains("code-lanes-tmp")).collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn write_atomic_stops_when_changed() {
        let sb = Sandbox::new("changed");
        let file = sb.dir.join("f");
        std::fs::write(&file, "theirs").expect("쓰기");
        assert!(matches!(write_atomic(&file, b"new", 0o600, Some(b"old")), Err(WriteError::Changed)));
        assert!(matches!(write_atomic(&file, b"new", 0o600, None), Err(WriteError::Changed)), "없어야 하는데 있음");
        assert_eq!(text(&file), "theirs");
        assert!(matches!(write_atomic(&sb.dir.join("gone"), b"new", 0o600, Some(b"old")), Err(WriteError::Changed)));
        assert!(!sb.dir.join("gone").exists());
        assert_eq!(std::fs::read_dir(&sb.dir).expect("폴더").count(), 5, "임시 파일이 안 남음");
    }

    #[test]
    fn current_reads_only_small_regular_files() {
        let sb = Sandbox::new("bounded");
        let link = sb.dir.join("link");
        symlink("/dev/null", &link).expect("링크");
        for odd in [Path::new("/dev/null"), link.as_path(), sb.dir.as_path()] {
            let why = current(odd).expect_err("보통 파일이 아니다");
            assert!(why.contains("not a regular file"), "{why}");
        }
        let big = sb.dir.join("big");
        std::fs::File::create(&big).expect("파일").set_len(40 << 20).expect("크기");
        let why = current(&big).expect_err("설정 파일이 아니다");
        assert!(why.contains("too big"), "{why}");
        assert_eq!(current(&sb.dir.join("gone")), Ok(None));
    }

    #[test]
    fn write_atomic_succeeds_once_the_rename_happened() {
        let sb = Sandbox::new("nosync");
        let file = sb.dir.join("f");
        std::fs::write(&file, "old").expect("쓰기");
        SYNC_FAILS_IN.set(Some(sb.dir.clone()));
        let got = write_atomic(&file, b"new", 0o600, Some(b"old"));
        SYNC_FAILS_IN.set(None);
        assert_eq!(text(&file), "new");
        assert!(got.is_ok(), "바뀐 파일을 실패라고 하면 안 된다: {got:?}");
    }

    #[test]
    fn escapes_follows_every_link_on_the_way() {
        let sb = Sandbox::new("escapes");
        let repo = sb.dir.join("work");
        std::fs::create_dir_all(repo.join(".git")).expect("폴더");
        std::fs::create_dir_all(repo.join("conf")).expect("폴더");
        let link = |to: &str, at: &str| symlink(to, repo.join(at)).expect("링크");
        link("conf", "inside-dir");
        link("../home", "outside-dir");
        link("../home/nothing", "dangling-out");
        link("conf/later", "dangling-in");
        link("inside-dir/../../home/x", "through");
        link("loop-b", "loop-a");
        link("loop-a", "loop-b");
        link(".git/config", "git");
        let out = |at: &str| escapes(Some(&repo), &repo.join(at)).is_some();
        for at in ["a.json", "conf/a.json", "inside-dir/a.json", "dangling-in", "new/dir/a.json"] {
            assert!(!out(at), "{at}");
        }
        for at in ["outside-dir/a.json", "dangling-out", "through", "loop-a", "git"] {
            assert!(out(at), "{at}");
        }
        assert_eq!(escapes(None, &repo.join("dangling-out")), None, "user 범위의 링크는 따라간다");
        assert_eq!(escapes(Some(&repo), &sb.env.home.join("f")), None, "저장소 밖 자리로 적힌 것은 이 판정의 것이 아니다");
    }

    fn rec<'a>(m: &'a Manifest, file: &Path) -> &'a FileRec {
        m.files.iter().find(|f| f.path == file).expect("기록")
    }

    #[test]
    fn touch_without_after_marks_changed_file_dirty() {
        let sb = Sandbox::new("touch");
        let file = sb.env.home.join("settings.json");
        std::fs::write(&file, "{}").expect("쓰기");
        set_mode(&file, 0o640);
        let mut m = load(&sb.env).expect("빈 목록");
        touch(&mut m, &file).expect("첫 손대기");
        let first = rec(&m, &file).clone();
        assert_eq!((first.existed, first.mode, first.dirty), (true, 0o640, false));
        let backup = first.backup.clone().expect("백업");
        assert_eq!((text(&backup).as_str(), mode(&backup), mode(backup.parent().expect("폴더"))), ("{}", 0o600, 0o700));
        // 고치다 말았다(after 없음) — 그대로면 깨끗하다
        save(&m, &sb.env).expect("저장");
        assert_eq!(mode(&sb.env.store().join("installed.json")), 0o600);
        let mut m = load(&sb.env).expect("다시 읽기");
        touch(&mut m, &file).expect("또");
        assert!(!rec(&m, &file).dirty);
        assert_eq!(rec(&m, &file).backup.as_ref(), Some(&backup), "첫 백업을 그대로 쓴다");
        std::fs::write(&file, "{\"user\":1}").expect("사용자가 고침");
        touch(&mut m, &file).expect("또");
        assert!(rec(&m, &file).dirty);
        // after 가 있으면 after 와 견준다
        let other = sb.env.home.join("other.json");
        touch(&mut m, &other).expect("없던 파일");
        assert_eq!((rec(&m, &other).existed, rec(&m, &other).backup.clone()), (false, None));
        plan_after(&mut m, &other, b"ours").expect("넣을 것");
        std::fs::write(&other, "ours").expect("쓰기");
        settle(&mut m, &other).expect("마침");
        touch(&mut m, &other).expect("또");
        assert!(!rec(&m, &other).dirty);
        std::fs::write(&other, "ours and theirs").expect("사용자가 고침");
        touch(&mut m, &other).expect("또");
        assert!(rec(&m, &other).dirty);
    }

    #[test]
    fn claude_global_file_gets_no_copy() {
        let sb = Sandbox::new("secret");
        let global = claude_files(&sb.env).global;
        std::fs::write(&global, "{\"oauth\":\"secret-value\"}").expect("쓰기");
        let mut m = load(&sb.env).expect("빈 목록");
        touch(&mut m, &global).expect("손대기");
        std::fs::write(&global, "{}").expect("명령이 씀");
        settle(&mut m, &global).expect("마침");
        let got = rec(&m, &global);
        assert_eq!((got.backup.clone(), got.after.clone(), got.dirty), (None, None, true));
        save(&m, &sb.env).expect("저장");
        let all = walk(&sb.env.store());
        assert!(all.iter().all(|f| !std::fs::read(f).expect("읽기").windows(12).any(|w| w == b"secret-value")), "{all:?}");
    }

    /// 다른 설정 파일이 링크로 비밀 파일을 가리켜도 사본을 만들지 않는다
    #[test]
    fn a_link_to_the_claude_global_file_gets_no_copy() {
        let sb = Sandbox::new("secret-link");
        let global = claude_files(&sb.env).global;
        std::fs::write(&global, "{\"oauth\":\"secret-value\"}").expect("쓰기");
        let link = claude_files(&sb.env).settings;
        std::fs::create_dir_all(link.parent().expect("폴더")).expect("폴더");
        symlink(&global, &link).expect("링크");
        let mut m = load(&sb.env).expect("빈 목록");
        touch(&mut m, &link).expect("손대기");
        plan_after(&mut m, &link, b"{\"oauth\":\"secret-value\",\"hooks\":{}}").expect("넣을 것");
        std::fs::write(&global, "{\"oauth\":\"secret-value\",\"hooks\":{}}").expect("쓰기");
        settle(&mut m, &link).expect("마침");
        let got = rec(&m, &link);
        assert_eq!((got.backup.clone(), got.after.clone(), got.dirty), (None, None, true));
        // 링크가 아닌 설정은 그대로 백업한다
        let other = sb.env.home.join("other.json");
        std::fs::write(&other, "{}").expect("쓰기");
        touch(&mut m, &other).expect("손대기");
        assert!(rec(&m, &other).backup.is_some() && !rec(&m, &other).dirty);
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir).into_iter().flatten().filter_map(Result::ok).flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
    }

    #[test]
    fn rollback_puts_the_record_back() {
        let sb = Sandbox::new("rollback");
        let file = sb.env.home.join("f.json");
        std::fs::write(&file, "one").expect("쓰기");
        let mut m = load(&sb.env).expect("빈 목록");
        touch(&mut m, &file).expect("손대기");
        rollback(&mut m, &file);
        assert!(m.files.is_empty() && walk(&sb.env.store()).is_empty(), "새 기록은 백업까지 걷는다");
        touch(&mut m, &file).expect("손대기");
        plan_after(&mut m, &file, b"two").expect("넣을 것");
        std::fs::write(&file, "two").expect("쓰기");
        settle(&mut m, &file).expect("마침");
        let good = rec(&m, &file).clone();
        touch(&mut m, &file).expect("또");
        plan_after(&mut m, &file, b"three").expect("넣을 것");
        rollback(&mut m, &file);
        assert_eq!(rec(&m, &file), &good);
        assert_eq!(text(good.after.as_ref().expect("after")), "two");
        assert_eq!(walk(&sb.env.store().join("backup")).len(), 2, "백업 하나 · after 하나");
    }

    #[test]
    fn forget_drops_records_and_empty_manifest() {
        let sb = Sandbox::new("forget");
        let file = sb.env.home.join("f.json");
        std::fs::write(&file, "one").expect("쓰기");
        let mut m = load(&sb.env).expect("빈 목록");
        make_dirs(&mut m, &sb.env.home.join("a/b")).expect("폴더");
        assert_eq!(m.created_dirs, [sb.env.home.join("a"), sb.env.home.join("a/b")]);
        touch(&mut m, &file).expect("손대기");
        plan_after(&mut m, &file, b"two").expect("넣을 것");
        settle(&mut m, &file).expect("마침");
        m.items.push(Item {
            agent: Agent::Claude,
            kind: ItemKind::Hooks,
            scope: Scope::Project,
            root: Some(sb.env.cwd.clone()),
            file: file.clone(),
            command: "'/x/code-lanes-hook'".into(),
            entry: Some("{}".into()),
            splices: vec![Splice { at: vec!["hooks".into()], inserted: "a\r\nb".into(), replaced: String::new() }],
        });
        save(&m, &sb.env).expect("저장");
        let back = load(&sb.env).expect("다시 읽기");
        assert_eq!((&back.files, &back.items, &back.created_dirs), (&m.files, &m.items, &m.created_dirs));
        let mut m = back;
        forget(&mut m, &file);
        assert!(m.files.is_empty() && m.items.is_empty());
        assert!(walk(&sb.env.store().join("backup")).is_empty(), "사본을 지운다");
        m.created_dirs.clear();
        save(&m, &sb.env).expect("저장");
        assert!(!sb.env.store().join("installed.json").exists());
        std::fs::write(sb.env.store().join("installed.json"), "{ broken").expect("깨뜨림");
        assert!(load(&sb.env).is_err());
    }
}
