//! 프로젝트 등록부 — `~/.config/code-lanes/projects.json`. 쓰는 것은 서버뿐이다(훅 · 명령은 읽기만).

use crate::gate;
use crate::i18n::trf;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// 누구로 도는가 — 집 폴더(그 위는 프로젝트가 못 된다)와 쓰는 사람(남의 저장소는 안 받는다).
pub struct Env {
    pub home: PathBuf,
    pub euid: u32,
}

pub fn euid() -> u32 {
    // SAFETY: geteuid 는 인자가 없고 실패하지 않는다
    unsafe { libc::geteuid() }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Git,
    Dir,
}

/// 프로젝트로 못 받는 까닭 — code() 가 MCP · 명령이 내는 오류 코드다.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    NotAbsolute,
    NotFound,
    NotDirectory,
    HomeDir,
    FilesystemRoot,
    NotOwned,
    NotGitRoot,
    Io(String),
}

impl Refusal {
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::NotAbsolute => "not_absolute",
            Refusal::NotFound => "not_found",
            Refusal::NotDirectory => "not_a_directory",
            Refusal::HomeDir => "home_dir",
            Refusal::FilesystemRoot => "filesystem_root",
            Refusal::NotOwned => "not_owned",
            Refusal::NotGitRoot => "not_a_git_repo",
            Refusal::Io(_) => "io_error",
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum State {
    Queued,
    Building,
    Ready,
    Parked,
    Failed { why: String, at: u64 },
}

pub struct Project {
    pub id: String,
    pub root: PathBuf,
    pub kind: Kind,
    pub strict: bool,
    added: u64,
    pub state: Mutex<State>,
    /// 지금 감시 줄기를 멈추는 깃발
    pub stop: Mutex<Arc<AtomicBool>>,
    /// 마지막으로 물은 때(초)
    pub last_used: AtomicU64,
    /// 물음이 "곧 이 파일들을 고칠 것 같다" 고 알리는 곳 — 감시 줄기가 쉬는 읽개를 미리 띄우는 데 쓴다
    pub poke: Arc<crate::build::Poke>,
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 지금(초)
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// last_used 만 바뀌었을 때 다시 쓰는 사이(초)
const SAVE_EVERY: u64 = 60;

struct Held {
    projects: Vec<Arc<Project>>,
    saved: u64,
}

/// 자물쇠는 하나뿐이고, 쥔 채 지도 · 짓기를 부르지 않는다.
pub struct Registry {
    file: PathBuf,
    env: Env,
    /// 파일을 못 읽었거나 모르는 판 — 그대로 두고 메모리로만 돈다
    readonly: bool,
    held: Mutex<Held>,
}

fn project(id: String, root: PathBuf, kind: Kind, strict: bool, added: u64, state: State, used: u64) -> Arc<Project> {
    Arc::new(Project { id, root, kind, strict, added, state: Mutex::new(state), stop: Mutex::default(), last_used: AtomicU64::new(used), poke: Arc::default() })
}

/// 적힌 항목 하나. 모양이 다르면 None.
fn entry(v: &Value) -> Option<Arc<Project>> {
    let id = v["id"].as_str().filter(|id| gate::valid_id(id))?;
    let root = PathBuf::from(v["root"].as_str()?);
    let kind = match v["kind"].as_str()? {
        "git" => Kind::Git,
        "dir" => Kind::Dir,
        _ => return None,
    };
    let number = |key: &str| v[key].as_u64().unwrap_or(0);
    root.is_absolute().then(|| project(id.to_string(), root, kind, v["strict"].as_bool().unwrap_or(false), number("added"), State::Parked, number("last_used")))
}

impl Registry {
    pub fn load(file: &Path, env: Env) -> Registry {
        let env = Env { home: std::fs::canonicalize(&env.home).unwrap_or(env.home), ..env };
        let (projects, readonly) = match std::fs::read(file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Vec::new(), false),
            Err(_) => (Vec::new(), true),
            Ok(raw) => {
                let all: Value = serde_json::from_slice(&raw).unwrap_or(Value::Null);
                match all["projects"].as_array().filter(|_| all["version"] == 1) {
                    Some(list) => {
                        let got: Vec<Arc<Project>> = list.iter().filter_map(entry).collect();
                        let lost = got.len() != list.len();
                        (got, lost)
                    }
                    None => (Vec::new(), true),
                }
            }
        };
        if readonly {
            eprintln!("{}", trf("code-lanesd: {} 를 읽지 못해 그대로 두고 메모리로만 돈다", &[&file.display()]));
        }
        Registry { file: file.to_path_buf(), env, readonly, held: Mutex::new(Held { projects, saved: 0 }) }
    }

    pub fn readonly(&self) -> bool {
        self.readonly
    }

    /// 그 자리가 든 프로젝트 — 등록돼 있으면 그것, 아니면 git 저장소 뿌리를 등록한다.
    pub fn ensure(&self, path: &Path) -> Result<Arc<Project>, Refusal> {
        self.register(path, false)
    }

    /// ensure 와 같되 git 이 아닌 폴더도 받는다(사람이 `code-lanes add` 로 시킨 것).
    pub fn add(&self, path: &Path) -> Result<Arc<Project>, Refusal> {
        self.register(path, true)
    }

    fn register(&self, path: &Path, plain: bool) -> Result<Arc<Project>, Refusal> {
        if !path.is_absolute() {
            return Err(Refusal::NotAbsolute);
        }
        let canon = std::fs::canonicalize(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => Refusal::NotFound,
            _ => Refusal::Io(e.to_string()),
        })?;
        if !canon.is_dir() {
            return Err(Refusal::NotDirectory);
        }
        let mut held = hold(&self.held);
        if let Some((p, _)) = find(&held.projects, &canon) {
            return Ok(p);
        }
        let (root, kind) = match git_root(&canon) {
            Some(root) => (root, Kind::Git),
            None if plain => (canon, Kind::Dir),
            None => return Err(Refusal::NotGitRoot),
        };
        self.allowed(&root, kind)?;
        let id = project_id(&root);
        if let Some(p) = held.projects.iter().find(|p| p.id == id) {
            // 같은 뿌리면 그것(뿌리 위에 새 .git 이 생겨 find 가 놓친 때), 다른 뿌리면 해시가 겹친 것
            return if p.root == root { Ok(p.clone()) } else { Err(Refusal::Io("project id collision".into())) };
        }
        if root.to_str().is_none() {
            return Err(Refusal::Io("path is not UTF-8".into()));
        }
        let at = now();
        let p = project(id, root, kind, false, at, State::Queued, at);
        held.projects.push(p.clone());
        self.save(&mut held, at);
        Ok(p)
    }

    /// 뿌리로 받을 수 있는 곳인가 — 파일계 뿌리 · 집과 그 위는 아니고, 뿌리와 .git 의 주인이 나여야 한다.
    fn allowed(&self, root: &Path, kind: Kind) -> Result<(), Refusal> {
        use std::os::unix::fs::MetadataExt;
        if root.parent().is_none() {
            return Err(Refusal::FilesystemRoot);
        }
        if self.env.home.starts_with(root) {
            return Err(Refusal::HomeDir);
        }
        let dot = root.join(".git");
        for path in [Some(root), (kind == Kind::Git).then_some(dot.as_path())].into_iter().flatten() {
            let owner = std::fs::metadata(path).map_err(|e| Refusal::Io(e.to_string()))?.uid();
            if owner != self.env.euid {
                return Err(Refusal::NotOwned);
            }
        }
        Ok(())
    }

    /// 목록에서 지우고 파일에 적는다. 그 프로젝트의 자료 · 감시를 치우는 것은 부르는 쪽.
    pub fn remove(&self, id: &str) -> Option<Arc<Project>> {
        let mut held = hold(&self.held);
        let at = held.projects.iter().position(|p| p.id == id)?;
        let gone = held.projects.remove(at);
        self.save(&mut held, now());
        Some(gone)
    }

    pub fn get(&self, id: &str) -> Option<Arc<Project>> {
        hold(&self.held).projects.iter().find(|p| p.id == id).cloned()
    }

    /// 등록한 차례대로
    pub fn list(&self) -> Vec<Arc<Project>> {
        hold(&self.held).projects.clone()
    }

    /// 절대 경로 → (프로젝트 id, 뿌리 기준 경로). 가장 긴 뿌리, 사이에 다른 .git 이 있으면 None. 없는 파일도 된다.
    pub fn resolve(&self, abs: &Path) -> Option<(String, String)> {
        if !abs.is_absolute() {
            return None;
        }
        let real = gate::real_missing(Path::new("/"), abs)?;
        let (p, rel) = find(&hold(&self.held).projects, &real)?;
        Some((p.id.clone(), rel.to_str()?.to_string()))
    }

    /// 물음이 왔다 — 때를 적는다(파일에는 분에 한 번).
    pub fn touch(&self, p: &Project, at: u64) {
        p.last_used.store(at, Ordering::SeqCst);
        let mut held = hold(&self.held);
        if at >= held.saved + SAVE_EVERY {
            self.save(&mut held, at);
        }
    }

    /// 내릴 것 — after 넘게 안 쓴 것과, 올라온 수가 max_loaded 를 넘으면 오래 안 쓴 것부터. 다 만든 것(Ready)과 실패한 것만 내린다.
    pub fn park_idle(&self, at: u64, after: Duration, max_loaded: usize) -> Vec<Arc<Project>> {
        let after = after.as_millis().div_ceil(1000) as u64;
        let held = hold(&self.held);
        let mut loaded = 0;
        let mut may: Vec<&Arc<Project>> = Vec::new();
        for p in &held.projects {
            match *hold(&p.state) {
                State::Parked => continue,
                State::Ready | State::Failed { .. } => may.push(p),
                State::Queued | State::Building => {}
            }
            loaded += 1;
        }
        may.sort_by_key(|p| p.last_used.load(Ordering::SeqCst));
        let mut out = Vec::new();
        for p in may {
            if at.saturating_sub(p.last_used.load(Ordering::SeqCst)) >= after || loaded > max_loaded {
                out.push(p.clone());
                loaded -= 1;
            }
        }
        out
    }

    /// 파일에 적는다(폴더 0700 · 파일 0600). state 는 안 적는다.
    fn save(&self, held: &mut Held, at: u64) {
        if self.readonly {
            return;
        }
        let list: Vec<Value> = held
            .projects
            .iter()
            .map(|p| json!({"id": p.id, "root": p.root.to_str(), "kind": if p.kind == Kind::Git { "git" } else { "dir" }, "strict": p.strict, "added": p.added, "last_used": p.last_used.load(Ordering::SeqCst)}))
            .collect();
        let put = || -> std::io::Result<()> {
            use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
            if let Some(dir) = self.file.parent() {
                std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
            }
            gate::write_private(&self.file, json!({"version": 1, "projects": list}).to_string().as_bytes())
        };
        match put() {
            Ok(()) => held.saved = at,
            Err(e) => eprintln!("{}", trf("code-lanesd: {} 쓰기 실패: {}", &[&self.file.display(), &e])),
        }
    }
}

/// 정리한 경로 real 이 든 프로젝트와 뿌리 기준 경로.
fn find<'a>(projects: &[Arc<Project>], real: &'a Path) -> Option<(Arc<Project>, &'a Path)> {
    let p = projects.iter().filter(|p| real.starts_with(&p.root)).max_by_key(|p| p.root.as_os_str().len())?;
    let nested = real.ancestors().take_while(|a| *a != p.root).any(|a| std::fs::symlink_metadata(a.join(".git")).is_ok());
    (!nested).then(|| real.strip_prefix(&p.root).ok().map(|rel| (p.clone(), rel))).flatten()
}

/// canon 에서 위로 올라가며 찾은 git 작업 사본의 뿌리 — `.git/HEAD` 가 있는 폴더이거나 `gitdir:` 로 시작하는 `.git` 파일이 든 폴더.
pub fn git_root(canon: &Path) -> Option<PathBuf> {
    use std::io::Read;
    let linked = |dot: &Path| {
        let mut head = [0u8; 7];
        dot.is_file() && std::fs::File::open(dot).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"gitdir:"
    };
    canon.ancestors().find(|a| a.join(".git/HEAD").is_file() || linked(&a.join(".git"))).map(Path::to_path_buf)
}

/// `<폴더 이름>-<정리한 뿌리 sha256 앞 8자>` — 이름의 [A-Za-z0-9._-] 밖 글자는 _, 앞의 _ . - 는 떼고 40자, 비면 p.
pub fn project_id(root: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
    let name: String = name.trim_start_matches(['_', '.', '-']).chars().take(40).collect();
    let hash = format!("{:x}", Sha256::digest(root.as_os_str().as_bytes()));
    format!("{}-{}", if name.is_empty() { "p" } else { &name }, &hash[..8])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::testkit::{git_ok, temp};
    use crate::gate::valid_id;
    use std::sync::atomic::Ordering;

    fn repo(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        git_ok(dir, &["init", "-q"]);
    }

    fn open(base: &Path, home: &Path) -> Registry {
        Registry::load(&base.join("cfg/code-lanes/projects.json"), Env { home: home.to_path_buf(), euid: euid() })
    }

    fn mode(p: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    fn refused(got: Result<Arc<Project>, Refusal>) -> Option<Refusal> {
        got.err()
    }

    #[test]
    fn ensure_registers_git_root_from_subdir() {
        let d = temp("reg-subdir");
        repo(&d.join("proj"));
        std::fs::create_dir_all(d.join("proj/src/a")).unwrap();
        let reg = open(&d, &d.join("home"));
        let p = reg.ensure(&d.join("proj/src/a")).unwrap();
        assert_eq!((&p.root, p.kind, p.strict), (&d.join("proj"), Kind::Git, false));
        let hex = p.id.strip_prefix("proj-").unwrap();
        assert!(hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()) && valid_id(&p.id), "{}", p.id);
        assert_eq!(*p.state.lock().unwrap(), State::Queued);
        assert!(!p.stop.lock().unwrap().load(Ordering::SeqCst), "새 프로젝트의 멈춤 깃발은 내려가 있다");
        let file = d.join("cfg/code-lanes/projects.json");
        assert_eq!((mode(&file), mode(&d.join("cfg/code-lanes"))), (0o600, 0o700));
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!((saved["version"].as_u64(), saved["projects"][0]["id"].as_str(), saved["projects"][0]["kind"].as_str(), saved["projects"][0]["strict"].as_bool()), (Some(1), Some(p.id.as_str()), Some("git"), Some(false)));
        assert!(Arc::ptr_eq(&reg.ensure(&d.join("proj")).unwrap(), &p) && reg.list().len() == 1);
        assert_eq!(reg.resolve(&d.join("proj/src/a/new.rs")), Some((p.id.clone(), "src/a/new.rs".into())));
        assert_eq!(reg.resolve(&d.join("proj")), Some((p.id.clone(), String::new())));
        assert_eq!(reg.resolve(&d.join("other")), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ensure_refuses_home_root_and_foreign_owner() {
        let d = temp("reg-refuse");
        let home = d.join("up/home");
        repo(&home);
        std::fs::create_dir_all(home.join("x")).unwrap();
        repo(&d.join("proj"));
        std::fs::create_dir_all(d.join("plain")).unwrap();
        std::fs::write(d.join("file"), "").unwrap();
        let reg = open(&d, &home);
        for (got, why, code) in [
            (reg.ensure(&home.join("x")), Refusal::HomeDir, "home_dir"),
            (reg.ensure(&home), Refusal::HomeDir, "home_dir"),
            (reg.add(&home), Refusal::HomeDir, "home_dir"),
            (reg.add(&home.join("x")), Refusal::HomeDir, "home_dir"),
            (reg.add(&d.join("up")), Refusal::HomeDir, "home_dir"),
            (reg.add(Path::new("/")), Refusal::FilesystemRoot, "filesystem_root"),
            (reg.ensure(Path::new("proj")), Refusal::NotAbsolute, "not_absolute"),
            (reg.ensure(&d.join("none")), Refusal::NotFound, "not_found"),
            (reg.ensure(&d.join("file")), Refusal::NotDirectory, "not_a_directory"),
        ] {
            let got = refused(got);
            assert_eq!((got.as_ref(), got.as_ref().map(Refusal::code)), (Some(&why), Some(code)));
        }
        assert_eq!(Refusal::Io("x".into()).code(), "io_error");
        let other = Registry::load(&d.join("cfg/code-lanes/projects.json"), Env { home: home.clone(), euid: euid() + 1 });
        assert_eq!(refused(other.ensure(&d.join("proj"))), Some(Refusal::NotOwned));
        assert_eq!(refused(other.add(&d.join("plain"))), Some(Refusal::NotOwned));
        assert!(reg.list().is_empty() && !d.join("cfg/code-lanes/projects.json").exists(), "거절은 적지 않는다");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn same_basename_gets_distinct_ids() {
        let d = temp("reg-ids");
        repo(&d.join("a/proj"));
        repo(&d.join("b/proj"));
        let reg = open(&d, &d.join("home"));
        let (a, b) = (reg.ensure(&d.join("a/proj")).unwrap(), reg.ensure(&d.join("b/proj")).unwrap());
        assert!(a.id != b.id && a.id.starts_with("proj-") && b.id.starts_with("proj-"), "{} {}", a.id, b.id);
        for (name, head) in [("_x y", "x_y-"), ("..한글", "p-"), ("-.a.b", "a.b-"), (&"n".repeat(60) as &str, &format!("{}-", "n".repeat(40)) as &str)] {
            let id = project_id(&d.join(name));
            assert!(id.starts_with(head) && id.len() == head.len() + 8 && valid_id(&id), "{name}: {id}");
        }
        assert_eq!(project_id(&d.join("a/proj")), a.id, "같은 뿌리는 늘 같은 id");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn registry_roundtrip() {
        let d = temp("reg-round");
        repo(&d.join("proj"));
        std::fs::create_dir_all(d.join("plain")).unwrap();
        let file = d.join("cfg/code-lanes/projects.json");
        let (a, b) = {
            let reg = open(&d, &d.join("home"));
            (reg.ensure(&d.join("proj")).unwrap().id.clone(), reg.add(&d.join("plain")).unwrap().id.clone())
        };
        let reg = open(&d, &d.join("home"));
        let got: Vec<(String, PathBuf, Kind, State)> = reg.list().iter().map(|p| (p.id.clone(), p.root.clone(), p.kind, p.state.lock().unwrap().clone())).collect();
        assert_eq!(got, [(a.clone(), d.join("proj"), Kind::Git, State::Parked), (b.clone(), d.join("plain"), Kind::Dir, State::Parked)]);
        assert!(!reg.readonly() && reg.get(&a).is_some() && reg.get("nope").is_none());
        assert_eq!(reg.remove(&a).map(|p| p.id.clone()), Some(a.clone()));
        assert!(reg.remove(&a).is_none() && reg.get(&a).is_none());
        assert_eq!(open(&d, &d.join("home")).list().iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), [b.as_str()]);
        // last_used 만 바뀌면 분에 한 번만 쓴다
        let reg = open(&d, &d.join("home"));
        let p = reg.get(&b).unwrap();
        let used = || serde_json::from_slice::<serde_json::Value>(&std::fs::read(&file).unwrap()).unwrap()["projects"][0]["last_used"].as_u64().unwrap();
        let t = now() + 1000;
        reg.touch(&p, t);
        reg.touch(&p, t + 59);
        assert_eq!((used(), p.last_used.load(Ordering::SeqCst)), (t, t + 59));
        reg.touch(&p, t + 60);
        assert_eq!(used(), t + 60);
        // 못 읽거나 모르는 판이면 파일을 그대로 두고 메모리로만 돈다
        for bad in ["{", r#"{"version":2,"projects":[]}"#, r#"{"version":1,"projects":[{"id":"../x","root":"/x","kind":"git"}]}"#] {
            std::fs::write(&file, bad).unwrap();
            let reg = open(&d, &d.join("home"));
            assert!(reg.readonly(), "{bad}");
            let p = reg.ensure(&d.join("proj")).unwrap();
            assert!(reg.get(&p.id).is_some());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), bad);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn worktree_and_submodule_are_separate_projects() {
        let d = temp("reg-worktree");
        let proj = d.join("proj");
        repo(&proj);
        std::fs::create_dir_all(proj.join("wt/a")).unwrap();
        std::fs::write(proj.join("wt/.git"), "gitdir: ../.git/worktrees/wt\n").unwrap();
        assert_eq!(git_root(&proj.join("wt/a")), Some(proj.join("wt")));
        let reg = open(&d, &d.join("home"));
        let p = reg.ensure(&proj).unwrap();
        assert_eq!(reg.resolve(&proj.join("wt/a")), None, "사이에 다른 .git");
        assert_eq!(reg.resolve(&proj.join("wt")), None);
        let w = reg.ensure(&proj.join("wt/a")).unwrap();
        assert!(w.root == proj.join("wt") && w.id != p.id);
        assert_eq!(reg.resolve(&proj.join("wt/a/x.rs")), Some((w.id.clone(), "a/x.rs".into())), "가장 긴 뿌리");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn symlinked_cwd_registers_real_root() {
        let d = temp("reg-link");
        repo(&d.join("proj"));
        std::fs::create_dir_all(d.join("proj/src")).unwrap();
        std::os::unix::fs::symlink(d.join("proj"), d.join("link")).unwrap();
        let reg = open(&d, &d.join("home"));
        let p = reg.ensure(&d.join("link/src")).unwrap();
        assert_eq!(p.root, d.join("proj"));
        assert_eq!(reg.resolve(&d.join("link/src/gone.rs")), Some((p.id.clone(), "src/gone.rs".into())));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ensure_refuses_plain_folder_add_accepts() {
        let d = temp("reg-plain");
        std::fs::create_dir_all(d.join("plain/sub")).unwrap();
        let reg = open(&d, &d.join("home"));
        assert_eq!(refused(reg.ensure(&d.join("plain"))), Some(Refusal::NotGitRoot));
        assert_eq!(Refusal::NotGitRoot.code(), "not_a_git_repo");
        let p = reg.add(&d.join("plain")).unwrap();
        assert_eq!((p.kind, &p.root), (Kind::Dir, &d.join("plain")));
        assert!(Arc::ptr_eq(&reg.ensure(&d.join("plain/sub")).unwrap(), &p), "add 한 폴더 안도 잡힌다");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn park_idle_picks_idle_and_over_limit_oldest_first() {
        let d = temp("reg-park");
        let reg = open(&d, &d.join("home"));
        let all: Vec<Arc<Project>> = (0..4)
            .map(|i| {
                std::fs::create_dir_all(d.join(format!("p{i}"))).unwrap();
                reg.add(&d.join(format!("p{i}"))).unwrap()
            })
            .collect();
        let set = |i: usize, state: State, used: u64| {
            *all[i].state.lock().unwrap() = state;
            all[i].last_used.store(used, Ordering::SeqCst);
        };
        let failed = State::Failed { why: "x".into(), at: 0 };
        let ids = |v: Vec<Arc<Project>>| v.iter().map(|p| all.iter().position(|a| Arc::ptr_eq(a, p)).unwrap()).collect::<Vec<_>>();
        set(0, State::Ready, 900);
        set(1, failed, 800);
        set(2, State::Building, 100);
        set(3, State::Parked, 0);
        let hour = Duration::from_secs(3600);
        assert_eq!(ids(reg.park_idle(1000, hour, 8)), Vec::<usize>::new());
        assert_eq!(ids(reg.park_idle(1000, Duration::from_secs(150), 8)), [1], "짓는 중은 내리지 않는다");
        assert_eq!(ids(reg.park_idle(1000, hour, 2)), [1], "올라온 3개 가운데 오래 안 쓴 것부터");
        assert_eq!(ids(reg.park_idle(1000, hour, 0)), [1, 0]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
