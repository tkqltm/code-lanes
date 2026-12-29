//! 설치 · 지우기 끝까지 — 진짜 `code-lanes` 실행 파일에 가짜 AI 도구 넷(tests/fake-tools)을 PATH 로 준다.
//! 시험마다 새 임시 자리(HOME · XDG · CLAUDE_CONFIG_DIR · CODEX_HOME · GEMINI_CLI_HOME)에서 돌고 환경은 물려받지 않는다.
//! `code-lanes-hook` 은 이 꾸러미의 것이 아니라 먼저 짓는다: cargo gc build --release -p code-lanes-hook
//! `code-lanesd` 자리에는 잠만 자는 가짜를 둔다 — 설치 · 지우기는 서버를 띄우지 않는다.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{symlink, DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const FAKES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-tools");
const ALL: [&str; 4] = ["claude", "codex", "gemini", "opencode"];

/// 사진 한 칸 — 권한까지
#[derive(PartialEq, Eq)]
enum Shot {
    Dir(u32),
    File(u32, Vec<u8>),
    Link(PathBuf),
}

impl std::fmt::Debug for Shot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Shot::Dir(mode) => write!(f, "dir {mode:o}"),
            Shot::File(mode, bytes) => write!(f, "file {mode:o} {:?}", String::from_utf8_lossy(bytes)),
            Shot::Link(to) => write!(f, "link {}", to.display()),
        }
    }
}

type Photo = BTreeMap<PathBuf, Shot>;

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).expect("정보").permissions().mode() & 0o7777
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("권한");
}

fn put(path: &Path, text: &str, mode: u32) {
    fs::create_dir_all(path.parent().expect("부모")).expect("폴더");
    fs::write(path, text).expect("쓰기");
    chmod(path, mode);
}

fn text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn parsed(path: &Path) -> Value {
    serde_json::from_str(&text(path)).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn photo_into(dir: &Path, out: &mut Photo) {
    for entry in fs::read_dir(dir).expect("폴더") {
        let path = entry.expect("칸").path();
        let meta = fs::symlink_metadata(&path).expect("정보");
        let bits = meta.permissions().mode() & 0o7777;
        if meta.file_type().is_symlink() {
            out.insert(path.clone(), Shot::Link(fs::read_link(&path).expect("링크")));
        } else if meta.is_dir() {
            out.insert(path.clone(), Shot::Dir(bits));
            photo_into(&path, out);
        } else {
            out.insert(path.clone(), Shot::File(bits, fs::read(&path).expect("읽기")));
        }
    }
}

/// 폴더 밑의 보통 파일 모두
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten().filter_map(Result::ok);
    entries.flat_map(|e| if e.path().is_dir() { files_under(&e.path()) } else { vec![e.path()] }).collect()
}

fn built(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_BIN_EXE_code-lanes")).with_file_name(name);
    assert!(path.is_file(), "{} 가 없다 — 먼저 `cargo gc build --release -p code-lanes-hook`", path.display());
    path
}

/// 시험 프로세스가 쓰기 손잡이를 쥐지 않게 `cp` 로 베낀다(Text file busy)
fn copy_exe(from: &Path, to: &Path) {
    assert!(Command::new("/usr/bin/cp").arg(from).arg(to).status().expect("cp").success(), "{}", to.display());
}

/// 설정에 적힌 명령이 우리 훅인가
fn marked(command: &Value) -> bool {
    command.as_str().is_some_and(|c| c.contains("code-lanes-hook") && c.contains("--managed"))
}

/// 설정의 `hooks` 에 든 우리 명령 글 (사건, 명령)
fn our_commands(settings: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (event, groups) in settings["hooks"].as_object().into_iter().flatten() {
        for handler in groups.as_array().into_iter().flatten().filter_map(|g| g["hooks"].as_array()).flatten() {
            if marked(&handler["command"]) {
                out.push((event.clone(), handler["command"].as_str().unwrap_or_default().to_string()));
            }
        }
    }
    out
}

struct World {
    dir: PathBuf,
    /// code-lanes · code-lanes-hook · code-lanesd 가 든 폴더
    bin: PathBuf,
    /// `CLAUDE_CONFIG_DIR` 을 주는가
    moved_claude: bool,
    vars: BTreeMap<String, String>,
}

impl World {
    fn new(name: &str) -> World {
        World::shaped(name, "bin", true)
    }

    fn shaped(name: &str, bin: &str, moved_claude: bool) -> World {
        let dir = PathBuf::from(format!("/tmp/cm-setup-{}-{name}", std::process::id()));
        let real = std::env::var_os("HOME").map(PathBuf::from);
        assert!(real.is_none_or(|home| home.parent().is_none() || !dir.starts_with(home)), "진짜 홈에서 시험하지 않는다");
        let _ = fs::remove_dir_all(&dir);
        for sub in ["w/home", "w/claude", "w/codex", "w/gemini", "w/repo", "tools"] {
            fs::create_dir_all(dir.join(sub)).expect("임시 폴더");
        }
        fs::DirBuilder::new().mode(0o700).create(dir.join("run")).expect("실행 폴더");
        for tool in ["git", "sh", "cat", "mkdir", "mv", "cp", "sleep", "python3"] {
            symlink(Path::new("/usr/bin").join(tool), dir.join("tools").join(tool)).expect("링크");
        }
        for fake in ALL {
            symlink(Path::new(FAKES).join(fake), dir.join("tools").join(fake)).expect("링크");
        }
        let world = World { bin: dir.join(bin), dir, moved_claude, vars: BTreeMap::new() };
        world.more_bin(bin);
        let git = world.command(Path::new("git"), &world.repo()).args(["init", "-q"]).status().expect("git");
        assert!(git.success());
        world
    }

    /// 실행 파일 셋이 든 폴더 하나 더
    fn more_bin(&self, name: &str) -> PathBuf {
        let bin = self.dir.join(name);
        fs::create_dir_all(&bin).expect("폴더");
        copy_exe(Path::new(env!("CARGO_BIN_EXE_code-lanes")), &bin.join("code-lanes"));
        copy_exe(&built("code-lanes-hook"), &bin.join("code-lanes-hook"));
        symlink(Path::new(FAKES).join("code-lanesd-sleeper"), bin.join("code-lanesd")).expect("링크");
        bin
    }

    fn home(&self) -> PathBuf {
        self.dir.join("w/home")
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("w/repo")
    }

    /// Claude 설정 폴더
    fn claude(&self) -> PathBuf {
        if self.moved_claude {
            self.dir.join("w/claude")
        } else {
            self.home().join(".claude")
        }
    }

    /// Claude 전역 파일
    fn global(&self) -> PathBuf {
        if self.moved_claude {
            self.claude().join(".claude.json")
        } else {
            self.home().join(".claude.json")
        }
    }

    fn settings(&self) -> PathBuf {
        self.claude().join("settings.json")
    }

    fn codex(&self) -> PathBuf {
        self.dir.join("w/codex")
    }

    fn gemini(&self) -> PathBuf {
        self.dir.join("w/gemini/.gemini/settings.json")
    }

    fn opencode(&self) -> PathBuf {
        self.home().join(".config/opencode")
    }

    fn plugin(&self) -> PathBuf {
        self.opencode().join("plugins/code-lanes.js")
    }

    fn store(&self) -> PathBuf {
        self.home().join(".config/code-lanes")
    }

    fn command(&self, exe: &Path, cwd: &Path) -> Command {
        let mut command = Command::new(exe);
        let home = self.home();
        command.env_clear().current_dir(cwd);
        command
            .env("PATH", self.dir.join("tools"))
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", home.join(".config"))
            .env("XDG_CACHE_HOME", home.join(".cache"))
            .env("XDG_DATA_HOME", home.join(".local/share"))
            .env("XDG_STATE_HOME", home.join(".local/state"))
            .env("XDG_RUNTIME_DIR", self.dir.join("run"))
            .env("CODEX_HOME", self.codex())
            .env("GEMINI_CLI_HOME", self.dir.join("w/gemini"))
            .env("CODE_LANES_PORT", "0")
            .env("FAKE_ROOT", &self.dir)
            .env("FAKE_LOG", self.dir.join("fake.log"))
            .env("FAKE_TOOLS", FAKES)
            .env("FAKE_SLEEPER", self.dir.join("sleeper.pid"));
        if self.moved_claude {
            command.env("CLAUDE_CONFIG_DIR", self.claude());
        }
        command.envs(&self.vars);
        command
    }

    /// (종료값 · 신호로 죽으면 None, 화면에 낸 글)
    fn run_at(&self, bin: &Path, cwd: &Path, args: &[&str]) -> (Option<i32>, String) {
        let done = self.command(&bin.join("code-lanes"), cwd).args(args).stdin(Stdio::null()).output().expect("code-lanes");
        (done.status.code(), format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr)))
    }

    fn run(&self, args: &[&str]) -> (Option<i32>, String) {
        self.run_at(&self.bin, &self.repo(), args)
    }

    /// `setup` — 손으로 할 것이 남는 때(1)는 `code` 로 받는다
    fn setup(&self, code: i32, args: &[&str]) -> String {
        let mut all = vec!["setup"];
        all.extend(args);
        let (got, said) = self.run(&all);
        assert_eq!(got, Some(code), "setup {args:?}\n{said}");
        said
    }

    fn uninstall(&self, code: i32, args: &[&str]) -> String {
        let mut all = vec!["uninstall"];
        all.extend(args);
        let (got, said) = self.run(&all);
        assert_eq!(got, Some(code), "uninstall {args:?}\n{said}");
        said
    }

    /// 가짜 도구가 받은 부름 가운데 `head` 로 시작하는 것의 수
    fn calls(&self, head: &str) -> usize {
        fs::read_to_string(self.dir.join("fake.log")).unwrap_or_default().lines().filter(|l| l.starts_with(head)).count()
    }

    /// 가짜 홈 · 설정 폴더 · 저장소의 모든 것
    fn photo(&self) -> Photo {
        let mut out = Photo::new();
        photo_into(&self.dir.join("w"), &mut out);
        out
    }

    /// 쓰던 사람의 설정 — 자기 훅 · 다른 서버 · 자기 글이 있다
    fn furnish(&self) {
        let user_hooks = "{\n  \"permissions\": {\"allow\": [\"Bash(ls:*)\"]},\n  \"hooks\": {\n    \"PreToolUse\": [\n      {\"matcher\": \"Bash\", \"hooks\": [{\"type\": \"command\", \"command\": \"echo mine\"}]}\n    ]\n  }\n}\n";
        put(&self.settings(), user_hooks, 0o640);
        put(&self.claude().join("CLAUDE.md"), "# my notes\n", 0o644);
        put(&self.global(), "{\n  \"numStartups\": 3,\n  \"mcpServers\": {\"other\": {\"command\": \"o\"}}\n}", 0o600);
        put(&self.codex().join("config.toml"), "# my codex\nmodel = \"x\"\n\n[mcp_servers.other]\ncommand = \"o\"\n", 0o600);
        put(&self.codex().join("hooks.json"), "{\n  \"hooks\": {\n    \"PreToolUse\": [\n      {\"matcher\": \"Bash\", \"hooks\": [{\"type\": \"command\", \"command\": \"echo user\"}]}\n    ]\n  }\n}\n", 0o644);
        put(&self.gemini(), "{\n  \"theme\": \"x\",\n  \"mcpServers\": {\"other\": {\"command\": \"o\"}}\n}\n", 0o600);
        put(&self.opencode().join("opencode.json"), "{\n  \"model\": \"x\"\n}\n", 0o644);
        for name in ["AGENTS.md", "CLAUDE.md", "GEMINI.md"] {
            put(&self.repo().join(name), "# project notes\n", 0o644);
        }
    }

    /// `installed.json` 의 파일 기록
    fn records(&self) -> Vec<Value> {
        parsed(&self.store().join("installed.json"))["files"].as_array().cloned().unwrap_or_default()
    }

    /// Claude 전역 파일에 code-lanes 항목이 없는가
    fn global_is_clean(&self) {
        if self.global().exists() {
            let v = parsed(&self.global());
            assert!(v["mcpServers"]["code-lanes"].is_null(), "{v}");
        }
    }

    /// 지운 뒤가 설치 전과 같은가 — Claude 전역 파일만 바이트 대신 항목을 본다
    fn restored(&self, before: &Photo) {
        let mut before_keys: Vec<&PathBuf> = before.keys().collect();
        let after = self.photo();
        before_keys.extend(after.keys());
        before_keys.sort();
        before_keys.dedup();
        let global = self.global();
        let differ: Vec<String> = before_keys
            .into_iter()
            .filter(|path| **path != global && before.get(*path) != after.get(*path))
            .map(|path| format!("{}\n  before {:?}\n  after  {:?}", path.display(), before.get(path), after.get(path)))
            .collect();
        assert!(differ.is_empty(), "{}", differ.join("\n"));
        self.global_is_clean();
    }

    fn sleeper(&self) -> Option<String> {
        fs::read_to_string(self.dir.join("sleeper.pid")).ok().map(|p| p.trim().to_string()).filter(|p| !p.is_empty())
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // 가짜 서버는 내가 거둔다
        if let Some(pid) = self.sleeper() {
            let _ = Command::new("/usr/bin/kill").arg(pid).stderr(Stdio::null()).status();
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

// ---- 설치 ----

#[test]
fn dry_run_writes_nothing() {
    let w = World::new("dry");
    w.furnish();
    let before = w.photo();
    let (code, said) = w.run(&["setup", "--dry-run", "--strict", "--prompt-include"]);
    assert!(matches!(code, Some(0 | 1)), "{said}");
    assert!(said.contains("claude: would run: claude mcp add") && said.contains("would add hooks to"), "{said}");
    assert_eq!(w.photo(), before);
    assert_eq!(w.calls(""), 0, "도구를 부르지 않는다");
    assert!(!w.store().exists(), "잠금 폴더도 안 만든다");
}

#[test]
fn setup_twice_is_idempotent() {
    let w = World::new("twice");
    w.furnish();
    w.setup(0, &["--strict"]);
    for tool in ALL {
        assert_eq!(w.calls(&format!("{tool} mcp add")), 1, "{tool}");
    }
    let once = w.photo();
    let said = w.setup(0, &["--strict"]);
    assert_eq!(w.photo(), once, "{said}");
    for tool in ALL {
        assert_eq!(w.calls(&format!("{tool} mcp add")), 1, "{tool}");
    }
}

#[test]
fn setup_twice_keeps_first_backup() {
    let w = World::new("backup");
    w.furnish();
    let before = w.photo();
    w.setup(0, &["--strict"]);
    w.setup(0, &["--strict"]);
    let mut backups = 0;
    for rec in w.records() {
        let path = PathBuf::from(rec["path"].as_str().expect("path"));
        let Some(Shot::File(_, was)) = before.get(&path) else {
            assert!(rec["backup"].is_null(), "없던 파일: {rec}");
            continue;
        };
        if path == w.global() {
            assert!(rec["backup"].is_null(), "{rec}");
            continue;
        }
        let backup = PathBuf::from(rec["backup"].as_str().unwrap_or_else(|| panic!("백업이 없다: {rec}")));
        assert_eq!(&fs::read(&backup).expect("백업"), was, "{}", path.display());
        assert_eq!((mode(&backup), mode(backup.parent().expect("폴더"))), (0o600, 0o700));
        backups += 1;
    }
    assert!(backups >= 5, "claude · codex 둘 · gemini · opencode: {backups}");
    let all = files_under(&w.store().join("backup"));
    assert_eq!(all.iter().filter(|p| p.to_string_lossy().contains("-backup-")).count(), backups, "{all:?}");
}

#[test]
fn trace_managed_installed() {
    let w = World::new("trace");
    w.setup(0, &["--agent", "claude"]);
    let commands = our_commands(&parsed(&w.settings()));
    let hook = w.bin.join("code-lanes-hook");
    for event in ["PostToolUse", "UserPromptSubmit", "Stop", "SubagentStart", "SubagentStop"] {
        let want = format!("'{}' trace --managed", hook.display());
        assert!(commands.iter().any(|(e, c)| e == event && *c == want), "{event}: {commands:?}");
    }
    let assist = format!("'{}' assist --agent claude --managed", hook.display());
    assert_eq!(commands.iter().filter(|(e, c)| e == "PreToolUse" && *c == assist).count(), 2, "{commands:?}");
    // 등록한 훅이 사건 하나를 끝까지 적는다. 사건 줄은 쓰는 자식의 인자가 아니라 표준 입력으로 간다 — 인자는 다른 사용자도 본다
    let feed = |args: &[&str], input: &str| {
        let mut child = w.command(&hook, &w.repo()).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("훅");
        child.stdin.take().expect("입력").write_all(input.as_bytes()).expect("쓰기");
        assert!(child.wait().expect("끝").success());
    };
    let file = w.repo().join("a.py");
    put(&file, "x = 1\n", 0o600);
    let project = json!({"version": 1, "projects": [{"id": "repo-0a1b2c3d", "root": w.repo(), "kind": "git", "strict": false, "added": 1, "last_used": 2}]});
    put(&w.store().join("projects.json"), &project.to_string(), 0o600);
    let event = json!({"hook_event_name": "PostToolUse", "tool_name": "Read", "session_id": "s1", "cwd": w.repo(), "tool_input": {"file_path": &file}});
    feed(&["trace", "--managed"], &event.to_string());
    let events = || files_under(&w.dir.join("w")).into_iter().find(|p| p.ends_with("trace/events.jsonl")).map(|p| text(&p)).unwrap_or_default();
    let until = Instant::now() + Duration::from_secs(5);
    while events().is_empty() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(events().contains("a.py") && events().lines().count() == 1, "{:?}", events());
    let direct = w.dir.join("w/direct.jsonl").to_string_lossy().into_owned();
    feed(&["trace-write", &direct, "private"], "{\"n\":1}\n");
    feed(&["trace-write", &direct, "private"], "{\"n\":2,\"cut");
    assert_eq!(text(Path::new(&direct)), "{\"n\":1}\n", "잘린 줄은 적지 않는다");
}

#[test]
fn strict_toggle_keeps_hook_commands() {
    let w = World::new("strict");
    w.furnish();
    w.setup(0, &[]);
    let hook_files = [w.settings(), w.codex().join("hooks.json"), w.plugin()];
    let before: Vec<String> = hook_files.iter().map(|f| text(f)).collect();
    w.setup(0, &["--strict"]);
    let strict = parsed(&w.store().join("strict.json"));
    let root = w.repo().to_string_lossy().into_owned();
    assert_eq!(strict, json!({ root: ["claude", "codex", "gemini", "opencode"] }));
    assert_eq!(hook_files.iter().map(|f| text(f)).collect::<Vec<_>>(), before);
    w.setup(0, &["--no-strict"]);
    assert!(!w.store().join("strict.json").exists());
    assert_eq!(hook_files.iter().map(|f| text(f)).collect::<Vec<_>>(), before);
}

#[test]
fn strict_skips_tool_without_mcp() {
    let w = World::new("strict-skip");
    w.furnish();
    // 남의 것(claude) · 손으로 할 것(codex: CRLF)
    put(&w.global(), "{\"mcpServers\":{\"code-lanes\":{\"command\":\"/opt/other/code-lanes\",\"args\":[\"serve\"]}}}", 0o600);
    put(&w.codex().join("config.toml"), "model = \"x\"\r\n", 0o600);
    let said = w.setup(1, &["--strict"]);
    assert!(said.contains("claude: strict mode stays off") && said.contains("codex: strict mode stays off"), "{said}");
    let root = w.repo().to_string_lossy().into_owned();
    assert_eq!(parsed(&w.store().join("strict.json")), json!({ root: ["gemini", "opencode"] }));
}

#[test]
fn prompt_files_untouched_by_default() {
    let w = World::new("prompts");
    w.furnish();
    let files = [w.claude().join("CLAUDE.md"), w.repo().join("CLAUDE.md"), w.repo().join("AGENTS.md"), w.repo().join("GEMINI.md")];
    let before: Vec<String> = files.iter().map(|f| text(f)).collect();
    w.setup(0, &["--strict"]);
    assert_eq!(files.iter().map(|f| text(f)).collect::<Vec<_>>(), before);
    assert!(!w.repo().join("CLAUDE.local.md").exists() && !w.store().join("prompt.md").exists());
}

#[test]
fn prompt_include_adds_and_removes_one_line() {
    let w = World::new("include");
    w.furnish();
    let memory = w.claude().join("CLAUDE.md");
    let line = format!("@{}", w.store().join("prompt.md").display());
    w.setup(0, &["--agent", "claude", "--prompt-include"]);
    assert_eq!(text(&memory), format!("# my notes\n{line}\n"));
    w.uninstall(0, &[]);
    assert_eq!(text(&memory), "# my notes\n");
    assert!(!w.store().join("prompt.md").exists());
    // project 는 CLAUDE.local.md 를 새로 만들고, 지우면 파일째 없다
    let local = w.repo().join("CLAUDE.local.md");
    w.setup(0, &["--agent", "claude", "--scope", "project", "--prompt-include"]);
    assert_eq!(text(&local), format!("{line}\n"));
    w.uninstall(0, &[]);
    assert!(!local.exists());
}

#[test]
fn claude_json_is_never_backed_up() {
    let w = World::new("global");
    w.furnish();
    w.setup(0, &["--agent", "claude"]);
    let copies = files_under(&w.store());
    assert!(copies.iter().all(|p| !p.to_string_lossy().contains(".claude.json") && !p.to_string_lossy().contains(".config.json")), "{copies:?}");
    // 그 사이 Claude 가 전역 파일을 고친다
    let mut global = parsed(&w.global());
    global["numStartups"] = json!(9);
    put(&w.global(), &global.to_string(), 0o600);
    w.uninstall(0, &[]);
    assert_eq!(w.calls("claude mcp remove"), 1);
    let after = parsed(&w.global());
    assert_eq!(after["numStartups"], json!(9));
    assert_eq!(after["mcpServers"], json!({"other": {"command": "o"}}));
}

/// 설정 폴더를 링크로도 가리키는 사람 — 손댄 항목을 '남겨 뒀다' 고 한 뒤 링크 이름으로 다시 만나 지우면 안 된다
#[test]
fn hand_edited_entry_survives_uninstall_through_a_linked_folder() {
    let mut w = World::new("alias-edit");
    let link = w.dir.join("w/claude-link");
    symlink(w.claude(), &link).expect("링크");
    w.setup(0, &["--agent", "claude"]);
    let edited = text(&w.global()).replace("\"env\": {}", "\"env\": {\"MY_TOKEN\": \"keep-me\"}");
    assert!(edited.contains("keep-me"), "{edited}");
    fs::write(w.global(), edited).expect("손 편집");
    w.vars.insert("CLAUDE_CONFIG_DIR".into(), link.to_string_lossy().into_owned());
    let said = w.uninstall(1, &[]);
    assert!(text(&w.global()).contains("keep-me"), "{said}");
}

/// 두 설정 폴더가 settings.json 하나를 링크로 나눠 쓰는 사람 — 실행 파일을 옮겨 다시 설치한 뒤에도 지우면 처음 바이트다
#[test]
fn shared_settings_file_is_restored_after_the_binary_moves() {
    let mut w = World::new("shared-settings");
    let shared = w.dir.join("w/home/settings.json");
    put(&shared, "{\n  \"model\": \"m\"\n}\n", 0o640);
    let other = w.dir.join("w/claude2");
    fs::create_dir_all(&other).expect("폴더");
    symlink(&shared, w.settings()).expect("링크");
    symlink(&shared, other.join("settings.json")).expect("링크");
    let before = text(&shared);
    w.setup(0, &["--agent", "claude"]);
    w.bin = w.more_bin("v2");
    w.vars.insert("CLAUDE_CONFIG_DIR".into(), other.to_string_lossy().into_owned());
    w.setup(0, &["--agent", "claude"]);
    w.vars.remove("CLAUDE_CONFIG_DIR");
    w.moved_claude = false;
    let said = w.uninstall(0, &[]);
    assert_eq!(text(&shared), before, "{said}");
}

#[test]
fn claude_config_dir_is_followed() {
    for (name, moved) in [("cfg-moved", true), ("cfg-home", false)] {
        let w = World::shaped(name, "bin", moved);
        w.furnish();
        let before = w.photo();
        w.setup(0, &["--agent", "claude", "--prompt-include"]);
        let code_lanes = w.bin.join("code-lanes").to_string_lossy().into_owned();
        assert_eq!(parsed(&w.global())["mcpServers"]["code-lanes"]["command"], json!(code_lanes), "{name}");
        let elsewhere = if moved { w.home().join(".claude.json") } else { w.dir.join("w/claude/.claude.json") };
        assert!(!elsewhere.exists(), "{name}: {}", elsewhere.display());
        assert!(text(&w.claude().join("CLAUDE.md")).ends_with("prompt.md\n"), "{name}");
        w.uninstall(0, &["--purge"]);
        assert_eq!(w.calls("claude mcp remove"), 1, "{name}");
        w.restored(&before);
    }
}

#[test]
fn hook_command_with_space_and_quote_runs() {
    let w = World::shaped("quote", "b in'q", true);
    w.setup(0, &["--agent", "claude", "--agent", "gemini"]);
    for (file, event, tool) in [(w.settings(), "PreToolUse", "Grep"), (w.gemini(), "AfterTool", "grep_search")] {
        let input = json!({"session_id": "s", "cwd": w.repo(), "tool_name": tool, "hook_event_name": event, "tool_input": {"pattern": "save"}});
        let commands = our_commands(&parsed(&file));
        let command = &commands.iter().find(|(e, c)| e == event && c.contains(" assist ")).expect("assist").1;
        // 서버가 없으면 훅이 옆의 code-lanesd 를 띄운다 — 그 표시가 생기면 이 글이 우리 훅을 돌린 것이다.
        // 훅은 150ms 에 스스로 끝나 바쁜 기계에서는 못 띄울 수 있어 몇 번 다시 한다
        let _ = fs::remove_file(w.dir.join("sleeper.pid"));
        let mut spawned = false;
        for _ in 0..3 {
            let _ = fs::remove_dir_all(w.home().join(".cache"));
            let mut sh = w.command(Path::new("/usr/bin/sh"), &w.repo()).args(["-c", command.as_str()]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().expect("sh");
            sh.stdin.take().expect("입력").write_all(input.to_string().as_bytes()).expect("보내기");
            let done = sh.wait_with_output().expect("끝");
            assert_eq!((done.status.code(), done.stderr.len()), (Some(0), 0), "{command}: {}", String::from_utf8_lossy(&done.stderr));
            let until = Instant::now() + Duration::from_secs(3);
            while w.sleeper().is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            if let Some(pid) = w.sleeper() {
                let _ = Command::new("/usr/bin/kill").arg(pid).status();
                spawned = true;
                break;
            }
        }
        assert!(spawned, "{command}");
    }
}

#[test]
fn spawned_daemon_does_not_hold_hook_stdout() {
    let w = World::new("stdout");
    let input = json!({"session_id": "s", "cwd": w.repo(), "tool_name": "Grep", "hook_event_name": "PreToolUse", "tool_input": {"pattern": "save"}});
    for _ in 0..3 {
        let _ = fs::remove_dir_all(w.home().join(".cache"));
        let mut hook = w.command(&w.bin.join("code-lanes-hook"), &w.repo()).args(["assist", "--agent", "claude", "--managed"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("hook");
        hook.stdin.take().expect("입력").write_all(input.to_string().as_bytes()).expect("보내기");
        let (mut out, mut err) = (hook.stdout.take().expect("출력"), hook.stderr.take().expect("오류"));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = out.read_to_end(&mut text);
            let _ = err.read_to_end(&mut text);
            let _ = tx.send(text);
        });
        // 가짜 서버는 30초 잔다 — 그것이 출력을 쥐면 끝(EOF)이 안 온다
        let said = rx.recv_timeout(Duration::from_secs(5)).expect("훅의 출력이 끝나지 않는다");
        assert_eq!((hook.wait().expect("끝").code(), said.len()), (Some(0), 0));
        let until = Instant::now() + Duration::from_secs(3);
        while w.sleeper().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        if let Some(pid) = w.sleeper() {
            assert!(Path::new("/proc").join(&pid).exists(), "가짜 서버는 아직 살아 있다");
            return;
        }
    }
    panic!("훅이 서버를 띄우지 않았다");
}

#[test]
fn unparseable_settings_left_alone() {
    let w = World::new("comment");
    let comment = "{\n  // mine\n  \"a\": 1\n}\n";
    put(&w.settings(), comment, 0o600);
    let said = w.setup(1, &["--agent", "claude"]);
    assert_eq!(text(&w.settings()), comment);
    assert!(said.contains("--managed") && said.contains("add to"), "{said}");
}

#[test]
fn readonly_and_hardlinked_files_left_alone() {
    let w = World::new("readonly");
    w.furnish();
    chmod(&w.settings(), 0o444);
    let hooks = w.codex().join("hooks.json");
    fs::hard_link(&hooks, w.codex().join("hooks.json.keep")).expect("하드 링크");
    let before = (text(&w.settings()), text(&hooks));
    let said = w.setup(1, &["--agent", "claude", "--agent", "codex"]);
    assert!(said.contains("is read-only") && said.contains("has other hard links") && said.contains("--managed"), "{said}");
    assert_eq!((text(&w.settings()), text(&hooks)), before);
    assert_eq!((mode(&w.settings()), fs::metadata(&hooks).expect("정보").nlink()), (0o444, 2));
}

#[test]
fn symlinked_settings_survive_round_trip() {
    let w = World::new("linked");
    w.furnish();
    let mut targets = Vec::new();
    for (file, name) in [(w.settings(), "claude.json"), (w.gemini(), "gemini.json")] {
        let target = w.home().join("dotfiles").join(name);
        fs::create_dir_all(target.parent().expect("부모")).expect("폴더");
        fs::rename(&file, &target).expect("옮기기");
        symlink(&target, &file).expect("링크");
        targets.push((file, target));
    }
    let before = w.photo();
    let said = w.setup(1, &["--agent", "claude", "--agent", "gemini"]);
    assert_eq!(w.calls("gemini mcp add"), 0, "링크를 보통 파일로 바꾸는 명령은 안 부른다: {said}");
    for (file, target) in &targets {
        assert!(fs::symlink_metadata(file).expect("정보").file_type().is_symlink(), "{}", file.display());
        assert!(text(target).contains("--managed"), "{}", target.display());
    }
    w.uninstall(0, &["--purge"]);
    w.restored(&before);
}

#[test]
fn theirs_code_lanes_entry_is_not_touched() {
    let w = World::new("theirs");
    let theirs = [
        (w.global(), "{\"mcpServers\":{\"code-lanes\":{\"command\":\"/opt/other/code-lanes\",\"args\":[\"serve\"]}}}"),
        (w.codex().join("config.toml"), "[mcp_servers.code-lanes]\ncommand = \"/opt/other/x\"\n"),
        (w.gemini(), "{\"mcpServers\":{\"code-lanes\":{\"command\":\"x\"}}}"),
        (w.opencode().join("opencode.json"), "{\"mcp\":{\"code-lanes\":{\"type\":\"local\",\"command\":[\"x\"]}}}"),
    ];
    for (file, body) in &theirs {
        put(file, body, 0o600);
    }
    let said = w.setup(1, &["--no-hooks"]);
    for (file, body) in &theirs {
        assert_eq!(text(file), *body, "{said}");
    }
    for tool in ALL {
        assert_eq!(w.calls(&format!("{tool} mcp add")), 0, "{tool}");
    }
    w.uninstall(0, &[]);
    for (file, body) in &theirs {
        assert_eq!(text(file), *body);
    }
}

#[test]
fn second_setup_is_refused_while_locked() {
    let w = World::new("locked");
    w.furnish();
    fs::create_dir_all(w.store()).expect("폴더");
    let lock = fs::OpenOptions::new().create(true).truncate(false).write(true).open(w.store().join("setup.lock")).expect("잠금 파일");
    lock.try_lock().expect("잠금");
    let before = w.photo();
    let said = w.setup(2, &[]);
    assert!(said.contains("another code-lanes setup or uninstall is running"), "{said}");
    assert_eq!(w.photo(), before);
    assert_eq!(w.calls(""), 0);
    w.uninstall(2, &[]);
    assert_eq!(w.photo(), before);
}

#[test]
fn codex_group_appended_last() {
    let w = World::new("codex-last");
    w.furnish();
    let user = parsed(&w.codex().join("hooks.json"))["hooks"]["PreToolUse"][0].clone();
    w.setup(0, &["--agent", "codex"]);
    let hooks = parsed(&w.codex().join("hooks.json"));
    let groups = hooks["hooks"]["PreToolUse"].as_array().expect("그룹");
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[0], user);
    assert!(groups[1..].iter().all(|g| marked(&g["hooks"][0]["command"])), "{hooks}");
}

#[test]
fn codex_crlf_config_gets_manual_text() {
    for (name, body) in [("crlf", "model = \"x\"\r\n"), ("bom", "\u{feff}model = \"x\"\n"), ("no-newline", "model = \"x\"")] {
        let w = World::new(name);
        let config = w.codex().join("config.toml");
        put(&config, body, 0o600);
        let said = w.setup(1, &["--agent", "codex"]);
        assert_eq!(w.calls("codex mcp add"), 0, "{name}");
        assert_eq!(text(&config), body, "{name}");
        assert!(said.contains("add to") && said.contains("[mcp_servers.code-lanes]"), "{name}: {said}");
    }
}

#[test]
fn gemini_dollar_blocks_official_commands() {
    let dollar = "{\n  \"mcpServers\": {\"x\": {\"command\": \"x\", \"env\": {\"T\": \"$TOKEN\"}}}\n}\n";
    let mut w = World::new("dollar-add");
    w.vars.insert("TOKEN".into(), "secret-value".into());
    put(&w.gemini(), dollar, 0o600);
    w.setup(1, &["--agent", "gemini", "--no-hooks"]);
    assert_eq!(w.calls("gemini mcp add"), 0);
    assert_eq!(text(&w.gemini()), dollar);
    // 설치 뒤에 사용자가 $ 를 넣은 경우 — remove 대신 우리 항목만 도려낸다
    let mut w = World::new("dollar-remove");
    w.vars.insert("TOKEN".into(), "secret-value".into());
    put(&w.gemini(), "{\n  \"theme\": \"x\"\n}\n", 0o600);
    w.setup(0, &["--agent", "gemini"]);
    let mut settings = parsed(&w.gemini());
    settings["mcpServers"]["x"] = json!({"command": "x", "env": {"T": "$TOKEN"}});
    put(&w.gemini(), &format!("{settings:#}\n"), 0o600);
    w.uninstall(0, &[]);
    assert_eq!(w.calls("gemini mcp remove"), 0);
    let left = text(&w.gemini());
    assert!(left.contains("$TOKEN") && !left.contains("secret-value") && !left.contains("code-lanes"), "{left}");
    assert_eq!(parsed(&w.gemini()), json!({"theme": "x", "mcpServers": {"x": {"command": "x", "env": {"T": "$TOKEN"}}}}));
}

#[test]
fn gemini_mode_is_restored_after_add() {
    let w = World::new("gemini-mode");
    put(&w.gemini(), "{\n  \"theme\": \"x\"\n}\n", 0o600);
    w.setup(0, &["--agent", "gemini", "--no-hooks"]);
    assert_eq!(w.calls("gemini mcp add"), 1);
    assert!(!parsed(&w.gemini())["mcpServers"]["code-lanes"].is_null());
    assert_eq!(mode(&w.gemini()), 0o600);
}

#[test]
fn moved_binaries_update_mcp_without_losing_keys() {
    let w = World::new("moved");
    w.furnish();
    let agents = ["--agent", "claude", "--agent", "codex", "--agent", "gemini"];
    w.setup(0, &agents);
    let second = w.more_bin("bin2");
    let setup = |bin: &Path| {
        let mut args = vec!["setup"];
        args.extend(agents);
        w.run_at(bin, &w.repo(), &args)
    };
    let (code, said) = setup(&second);
    assert_eq!(code, Some(0), "{said}");
    let want = second.join("code-lanes").to_string_lossy().into_owned();
    assert_eq!(parsed(&w.global())["mcpServers"]["code-lanes"]["command"], json!(want));
    assert!(text(&w.codex().join("config.toml")).contains(&format!("command = \"{want}\"")));
    assert_eq!(parsed(&w.gemini())["mcpServers"]["code-lanes"]["command"], json!(want));
    let hook = format!("'{}' ", second.join("code-lanes-hook").display());
    for file in [w.settings(), w.codex().join("hooks.json"), w.gemini()] {
        let commands = our_commands(&parsed(&file));
        assert!(!commands.is_empty() && commands.iter().all(|(_, c)| c.starts_with(&hook)), "{}: {commands:?}", file.display());
    }
    // 손댄 항목은 명령을 안 부른다(다시 add 하면 더한 열쇠가 사라진다)
    let config = w.codex().join("config.toml");
    let edited = text(&config).replace("args = [\"mcp\"]\n", "args = [\"mcp\"]\nenabled = false\n");
    put(&config, &edited, 0o600);
    let mut gemini = parsed(&w.gemini());
    gemini["mcpServers"]["code-lanes"]["env"] = json!({"K": "v"});
    put(&w.gemini(), &format!("{gemini:#}"), 0o600);
    let calls = (w.calls("codex mcp add"), w.calls("codex mcp remove"), w.calls("gemini mcp add"), w.calls("gemini mcp remove"));
    let third = w.more_bin("bin3");
    let (code, said) = setup(&third);
    assert_eq!(code, Some(1), "{said}");
    assert_eq!((w.calls("codex mcp add"), w.calls("codex mcp remove"), w.calls("gemini mcp add"), w.calls("gemini mcp remove")), calls, "{said}");
    assert!(text(&config).contains("enabled = false") && text(&config).contains(&format!("command = \"{want}\"")));
    assert_eq!(parsed(&w.gemini())["mcpServers"]["code-lanes"]["env"], json!({"K": "v"}));
    assert_eq!(parsed(&w.global())["mcpServers"]["code-lanes"]["command"], json!(third.join("code-lanes")));
}

// ---- 지우기 ----

#[test]
fn uninstall_restores_original_bytes() {
    let w = World::new("restore");
    w.furnish();
    let before = w.photo();
    // claude 밖 도구의 불러오기 줄은 손으로 할 것이라 1
    w.setup(1, &["--strict", "--prompt-include"]);
    assert_ne!(w.photo(), before);
    w.uninstall(0, &["--purge"]);
    w.restored(&before);
}

/// doctor 의 한 점검 → (상태, 글)
fn doctor_check(w: &World, id: &str) -> (String, String) {
    let (_, said) = w.run(&["doctor", "--json"]);
    let report: Value = serde_json::from_str(said.trim()).unwrap_or_else(|e| panic!("doctor JSON 아님: {said} ({e})"));
    let check = report["checks"].as_array().expect("점검").iter().find(|c| c["id"] == id).unwrap_or_else(|| panic!("{id} 점검이 없다: {said}")).clone();
    (check["status"].as_str().unwrap_or("").to_string(), check["text"].as_str().unwrap_or("").to_string())
}

/// `--no-hooks` 로 설치했으면 doctor 가 훅 없음을 탈로 세지 않는다 — 훅을 붙이면 그 기록이 지워지고, 지우면 장부째 되돌아간다
#[test]
fn setup_without_hooks_is_not_a_doctor_warning() {
    let w = World::new("doctor-no-hooks");
    w.furnish();
    let before = w.photo();
    w.setup(0, &["--agent", "claude"]);
    assert_eq!(doctor_check(&w, "hooks.claude").0, "ok");
    w.uninstall(0, &[]);
    w.restored(&before);
    // 처음부터 훅 없이
    w.setup(0, &["--agent", "claude", "--no-hooks"]);
    let (status, said) = doctor_check(&w, "hooks.claude");
    assert_eq!((status.as_str(), said.as_str()), ("ok", "hooks not requested (setup --no-hooks)"));
    let kept = w.photo();
    w.setup(0, &["--agent", "claude", "--no-hooks"]);
    assert_eq!(w.photo(), kept, "두 번째 setup 은 아무것도 안 바꾼다");
    assert_eq!(parsed(&w.store().join("installed.json"))["hooks_declined"][0]["agent"], json!("claude"));
    // 같은 도구에 훅을 붙이면 기록이 지워진다
    w.setup(0, &["--agent", "claude"]);
    assert!(parsed(&w.store().join("installed.json")).get("hooks_declined").is_none());
    assert_eq!(doctor_check(&w, "hooks.claude").0, "ok");
    // 지우면 기록(장부)도 함께 사라지고 설정은 설치 전 바이트로 돌아간다
    w.setup(0, &["--agent", "claude", "--no-hooks"]);
    w.uninstall(0, &[]);
    w.restored(&before);
    assert!(!w.store().join("installed.json").exists());
    w.setup(0, &["--agent", "claude", "--no-hooks", "--dry-run"]);
    w.restored(&before);
}

#[test]
fn plain_uninstall_restores_settings_and_prompts() {
    let w = World::new("plain");
    w.furnish();
    let before = w.photo();
    w.setup(1, &["--strict", "--prompt-include"]);
    w.uninstall(0, &[]);
    w.restored(&before);
}

#[test]
fn no_file_and_no_mcp_servers_round_trip() {
    let bare = |w: &World| {
        put(&w.global(), "{\"numStartups\":1}", 0o600);
        put(&w.settings(), "{\n  \"theme\": \"x\"\n}\n", 0o600);
        put(&w.codex().join("config.toml"), "model = \"x\"\n", 0o600);
        put(&w.gemini(), "{\n  \"theme\": \"x\"\n}\n", 0o600);
        put(&w.opencode().join("opencode.json"), "{\n  \"model\": \"x\"\n}\n", 0o600);
        put(&w.repo().join(".mcp.json"), "{}", 0o644);
        put(&w.repo().join(".gemini/settings.json"), "{\n  \"theme\": \"x\"\n}\n", 0o644);
        put(&w.repo().join("opencode.json"), "{\n  \"model\": \"x\"\n}\n", 0o644);
    };
    let cases = [("none-user", false, "user", "2.5.1"), ("bare-user", true, "user", "2.5.1"), ("none-project", false, "project", "2.5.1"), ("bare-project", true, "project", "2.5.1"), ("none-user-v1", false, "user", "1.19.6"), ("bare-user-v1", true, "user", "1.19.6")];
    for (name, furnished, scope, opencode) in cases {
        let mut w = World::new(name);
        w.vars.insert("FAKE_OPENCODE_VERSION".into(), opencode.into());
        if furnished {
            bare(&w);
        }
        let before = w.photo();
        // project 에는 codex 의 MCP 범위가 없어 손으로 할 것이 남는다
        w.setup(i32::from(scope == "project"), &["--scope", scope]);
        assert_ne!(w.photo(), before, "{name}");
        w.uninstall(0, &[]);
        w.restored(&before);
    }
}

#[test]
fn no_backup_left_after_uninstall() {
    let w = World::new("no-backup");
    w.furnish();
    w.setup(0, &[]);
    assert!(!files_under(&w.store().join("backup")).is_empty());
    // 고친 파일이 있어도 사본은 남기지 않는다(비밀 값이 있을 수 있다)
    put(&w.settings(), &text(&w.settings()).replace("\"permissions\"", "\"model\": \"y\",\n  \"permissions\""), 0o640);
    w.uninstall(0, &[]);
    assert_eq!(files_under(&w.store().join("backup")), Vec::<PathBuf>::new());
    assert!(!w.store().join("installed.json").exists());
}

#[test]
fn reinstall_after_uninstall_keeps_user_file() {
    let w = World::new("reinstall");
    let agents = ["--agent", "claude", "--agent", "codex", "--agent", "gemini"];
    w.setup(0, &agents);
    w.uninstall(0, &[]);
    let hooks = w.codex().join("hooks.json");
    assert!(!w.settings().exists() && !hooks.exists() && !w.gemini().exists(), "없던 파일은 지운다");
    put(&w.settings(), "{\n    \"mine\": true\n}\n", 0o644);
    put(&hooks, "{\"hooks\":{}}", 0o600);
    put(&w.gemini(), "{ \"mine\": 1 }\n", 0o600);
    let before = w.photo();
    w.setup(0, &agents);
    w.uninstall(0, &[]);
    w.restored(&before);
}

#[test]
fn failed_command_then_user_edit_survives() {
    let mut w = World::new("failed");
    w.furnish();
    let config = w.codex().join("config.toml");
    let original = text(&config);
    w.vars.insert("FAKE_FAIL".into(), "codex:add".into());
    w.setup(1, &["--agent", "codex", "--no-hooks"]);
    assert_eq!(text(&config), original);
    assert_eq!(files_under(&w.store().join("backup")), Vec::<PathBuf>::new(), "아무것도 안 바뀌면 사본도 걷는다");
    let edited = format!("{original}# user edit\n");
    put(&config, &edited, 0o600);
    w.vars.remove("FAKE_FAIL");
    w.setup(0, &["--agent", "codex", "--no-hooks"]);
    w.uninstall(0, &[]);
    assert_eq!(text(&config), edited);
    // 같은 파일에 훅은 들어가고 MCP 만 실패한 경우(Gemini)
    w.vars.insert("FAKE_FAIL".into(), "gemini:add".into());
    w.setup(1, &["--agent", "gemini"]);
    let mut settings = parsed(&w.gemini());
    settings["mine"] = json!("kept");
    put(&w.gemini(), &format!("{settings:#}\n"), 0o600);
    w.vars.remove("FAKE_FAIL");
    w.setup(0, &["--agent", "gemini"]);
    w.uninstall(0, &[]);
    let left = parsed(&w.gemini());
    assert_eq!(left["mine"], json!("kept"), "{left}");
    assert!(left["mcpServers"]["code-lanes"].is_null() && our_commands(&left).is_empty(), "{left}");
    assert_eq!(left["mcpServers"]["other"], json!({"command": "o"}));
}

/// 설치 뒤 사용자가 `after` 글 바로 뒤에 `added` 를 끼운다
fn insert(path: &Path, after: &str, added: &str) {
    let body = text(path);
    let at = body.find(after).unwrap_or_else(|| panic!("{after} 가 없다: {body}")) + after.len();
    let mode = mode(path);
    put(path, &format!("{}{added}{}", &body[..at], &body[at..]), mode);
}

#[test]
fn user_added_hooks_survive_uninstall() {
    let w = World::new("added");
    w.furnish();
    let group = "\n      {\"matcher\": \"Edit\", \"hooks\": [{\"type\": \"command\", \"command\": \"echo added\"}]},";
    let event = "\n    \"Notification\": [{\"hooks\": [{\"type\": \"command\", \"command\": \"echo note\"}]}],";
    let mut want = Vec::new();
    for file in [w.settings(), w.codex().join("hooks.json")] {
        let original = text(&file);
        insert(&file, "\"PreToolUse\": [", group);
        insert(&file, "\"hooks\": {", event);
        want.push(text(&file));
        put(&file, &original, mode(&file));
    }
    w.setup(0, &["--agent", "claude", "--agent", "codex"]);
    for file in [w.settings(), w.codex().join("hooks.json")] {
        insert(&file, "\"PreToolUse\": [", group);
        insert(&file, "\"hooks\": {", event);
    }
    w.uninstall(0, &[]);
    assert_eq!([text(&w.settings()), text(&w.codex().join("hooks.json"))].to_vec(), want);
}

#[test]
fn user_handler_inside_our_group_survives() {
    let w = World::new("handler");
    w.furnish();
    w.setup(0, &["--agent", "claude"]);
    let mut settings = parsed(&w.settings());
    let groups = settings["hooks"]["PreToolUse"].as_array_mut().expect("그룹");
    assert!(marked(&groups[1]["hooks"][0]["command"]));
    groups[1]["hooks"].as_array_mut().expect("항목").push(json!({"type": "command", "command": "echo inside"}));
    put(&w.settings(), &format!("{settings:#}\n"), 0o640);
    w.uninstall(0, &[]);
    let left = parsed(&w.settings());
    assert_eq!(our_commands(&left), Vec::new(), "{left}");
    let groups = left["hooks"]["PreToolUse"].as_array().expect("그룹");
    assert_eq!(groups.len(), 2, "{left}");
    assert_eq!(groups[0]["hooks"][0]["command"], json!("echo mine"));
    assert_eq!(groups[1]["hooks"], json!([{"type": "command", "command": "echo inside"}]));
}

#[test]
fn user_edit_between_two_setups_is_kept() {
    let w = World::new("between");
    w.furnish();
    let agents = ["--agent", "claude", "--agent", "codex", "--agent", "gemini"];
    let original = text(&w.settings());
    w.setup(0, &agents);
    let edit = "\n  \"model\": \"y\",";
    insert(&w.settings(), "{", edit);
    let second = w.more_bin("bin2");
    let mut args = vec!["setup"];
    args.extend(agents);
    let (code, said) = w.run_at(&second, &w.repo(), &args);
    assert_eq!(code, Some(0), "{said}");
    let (code, said) = w.run_at(&second, &w.repo(), &["uninstall"]);
    assert_eq!(code, Some(0), "{said}");
    assert_eq!(text(&w.settings()), original.replacen('{', &format!("{{{edit}"), 1));
}

#[test]
fn project_scope_install_then_uninstall_from_other_dir() {
    let mut w = World::new("project");
    w.vars.insert("FAKE_OPENCODE_VERSION".into(), "2.5.1".into());
    w.furnish();
    put(&w.repo().join(".claude/settings.local.json"), "{\n  \"mine\": 1\n}\n", 0o600);
    put(&w.repo().join(".mcp.json"), "{\n  \"mcpServers\": {\"team\": {\"command\": \"t\"}}\n}\n", 0o644);
    let before = w.photo();
    w.setup(1, &["--scope", "project"]);
    assert_eq!(parsed(&w.repo().join(".mcp.json"))["mcpServers"]["code-lanes"]["command"], json!("code-lanes"), "저장소에는 이 기계 경로를 안 적는다");
    assert!(w.repo().join(".codex/hooks.json").is_file() && w.repo().join(".opencode/plugins/code-lanes.js").is_file());
    assert!(!our_commands(&parsed(&w.repo().join(".claude/settings.local.json"))).is_empty());
    let (code, said) = w.run_at(&w.bin, &w.home(), &["uninstall"]);
    assert_eq!(code, Some(0), "{said}");
    w.restored(&before);
}

#[test]
fn opencode_plugin_file_removed_whole() {
    let w = World::new("plugin");
    w.setup(0, &["--agent", "opencode"]);
    assert!(text(&w.plugin()).contains(&*w.bin.join("code-lanes-hook").to_string_lossy()));
    w.uninstall(0, &[]);
    assert!(!w.plugin().exists() && !w.opencode().join("plugins").exists());
    w.setup(0, &["--agent", "opencode"]);
    let edited = format!("{}// mine\n", text(&w.plugin()));
    put(&w.plugin(), &edited, 0o600);
    let said = w.uninstall(1, &[]);
    assert_eq!(text(&w.plugin()), edited);
    assert!(said.contains("was changed after setup; delete it yourself"), "{said}");
}

#[test]
fn uninstall_without_manifest_removes_marked_entries() {
    let w = World::new("no-manifest");
    w.furnish();
    w.setup(1, &["--prompt-include"]);
    fs::remove_file(w.store().join("installed.json")).expect("장부");
    w.uninstall(0, &[]);
    for file in [w.settings(), w.codex().join("hooks.json"), w.gemini()] {
        let v = parsed(&file);
        assert_eq!(our_commands(&v), Vec::new(), "{}", file.display());
    }
    w.global_is_clean();
    assert!(!text(&w.codex().join("config.toml")).contains("code-lanes"));
    assert!(parsed(&w.gemini())["mcpServers"]["code-lanes"].is_null());
    assert!(parsed(&w.opencode().join("opencode.json"))["mcp"]["code-lanes"].is_null());
    assert!(!w.plugin().exists());
    assert_eq!(text(&w.claude().join("CLAUDE.md")), "# my notes\n");
    // 남의 것은 그대로
    assert_eq!(parsed(&w.settings())["hooks"]["PreToolUse"][0]["hooks"][0]["command"], json!("echo mine"));
    assert_eq!(parsed(&w.global())["mcpServers"]["other"], json!({"command": "o"}));
}

#[test]
fn crash_after_backup_is_recoverable() {
    let mut w = World::new("crash");
    w.furnish();
    let config = w.codex().join("config.toml");
    let original = text(&config);
    w.vars.insert("FAKE_CRASH".into(), "codex:add".into());
    let (code, said) = w.run(&["setup", "--agent", "codex", "--no-hooks"]);
    assert_eq!(code, None, "code-lanes 가 죽어야 한다: {said}");
    assert!(text(&config).contains("[mcp_servers.code-lanes]"));
    let records = w.records();
    assert!(records.iter().any(|r| r["backup"].is_string() && r["after"].is_null()), "{records:?}");
    w.vars.remove("FAKE_CRASH");
    w.uninstall(0, &[]);
    assert_eq!(text(&config), original);
    assert_eq!(files_under(&w.store()), Vec::<PathBuf>::new());
}

// ---- 검토가 막았던 것 ----

fn link(to: impl AsRef<Path>, at: &Path) {
    fs::create_dir_all(at.parent().expect("부모")).expect("폴더");
    symlink(to, at).expect("링크");
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// 파일을 `~/dotfiles/<name>` 으로 옮기고 그 자리에 링크를 둔다 → 대상
fn into_dotfiles(w: &World, file: &Path, name: &str) -> PathBuf {
    let target = w.home().join("dotfiles").join(name);
    fs::create_dir_all(target.parent().expect("부모")).expect("폴더");
    fs::rename(file, &target).expect("옮기기");
    link(&target, file);
    target
}

/// 홈에서 우리 설정 · 캐시 폴더 밖의 모든 것 — 저장소 링크가 닿으면 안 되는 곳
fn outside(w: &World) -> Photo {
    let mut out = Photo::new();
    photo_into(&w.home(), &mut out);
    let ours = [w.home().join(".config"), w.home().join(".cache")];
    out.retain(|path, _| !ours.iter().any(|o| path.starts_with(o)));
    out
}

#[test]
fn project_links_out_of_the_repo_are_left_alone() {
    let w = World::new("escape");
    let (home, repo) = (w.home(), w.repo());
    put(&home.join(".ssh/authorized_keys"), "ssh-ed25519 AAAA made-up\n", 0o600);
    put(&home.join("otherapp/config.json"), "{\n  \"theme\": \"dark\"\n}\n", 0o644);
    put(&home.join("geminiapp/keep"), "x", 0o644);
    fs::create_dir_all(home.join("planted")).expect("폴더");
    let links = [
        ("../../home/otherapp/config.json", repo.join(".claude/settings.local.json")),
        ("../home/.ssh/authorized_keys", repo.join("CLAUDE.local.md")),
        ("../../home/planted/hooks.json", repo.join(".codex/hooks.json")),
        ("../../../home/planted/plugin.js", repo.join(".opencode/plugins/code-lanes.js")),
        ("../home/geminiapp", repo.join(".gemini")),
    ];
    for (to, at) in &links {
        link(to, at);
    }
    // 밖에 놓인 우리 임시 파일 이름 꼴 — 저장소가 고른 폴더에서는 치우지도 않는다
    for at in ["otherapp/.config.json.code-lanes-tmp-1", ".ssh/.authorized_keys.code-lanes-tmp-1", "geminiapp/.settings.json.code-lanes-tmp-1"] {
        put(&home.join(at), "not ours to delete", 0o600);
    }
    let before = outside(&w);
    let said = w.setup(1, &["--scope", "project", "--prompt-include"]);
    assert_eq!(outside(&w), before, "{said}");
    assert!(said.contains("leads outside the repository"), "{said}");
    w.uninstall(0, &[]);
    assert_eq!(outside(&w), before);
    for (to, at) in &links {
        assert_eq!(fs::read_link(at).expect("저장소의 링크"), Path::new(to));
    }
}

#[test]
fn project_link_that_appears_after_setup_is_not_followed() {
    let w = World::new("escape-later");
    w.setup(0, &["--scope", "project", "--agent", "claude", "--prompt-include"]);
    // 나중에 받은 커밋이 파일을 저장소 밖을 가리키는 링크로 바꿨다(내용은 우리가 남긴 그대로)
    let files = [w.repo().join(".claude/settings.local.json"), w.repo().join("CLAUDE.local.md")];
    into_dotfiles(&w, &files[0], "settings.json");
    into_dotfiles(&w, &files[1], "notes.md");
    for name in [".settings.json.code-lanes-tmp-1", ".notes.md.code-lanes-tmp-1"] {
        put(&w.home().join("dotfiles").join(name), "not ours to delete", 0o600);
    }
    let before = outside(&w);
    let (code, said) = w.run(&["setup", "--scope", "project", "--agent", "claude", "--no-hooks"]);
    assert_eq!(outside(&w), before, "{said}");
    assert_eq!(code, Some(1), "{said}");
    assert!(files.iter().all(|f| is_link(f)), "{said}");
    let said = w.uninstall(1, &[]);
    assert_eq!(outside(&w), before, "{said}");
    assert!(files.iter().all(|f| is_link(f)), "{said}");
}

#[test]
fn dangling_dotfile_links_are_left_alone() {
    let w = World::new("dangling");
    let dotfiles = w.home().join("dotfiles");
    fs::create_dir_all(&dotfiles).expect("폴더");
    let links = [w.settings(), w.codex().join("config.toml"), w.codex().join("hooks.json"), w.gemini(), w.plugin()];
    for (n, at) in links.iter().enumerate() {
        link(dotfiles.join(format!("target-{n}")), at);
    }
    let said = w.setup(1, &[]);
    assert_eq!(files_under(&dotfiles), Vec::<PathBuf>::new(), "{said}");
    assert_eq!(w.calls("codex mcp add"), 0, "{said}");
    assert!(said.contains("is a symlink to a file that does not exist") && said.contains("--managed"), "{said}");
    w.uninstall(0, &[]);
    assert!(links.iter().all(|f| is_link(f)), "사용자가 만든 링크는 둔다");
    assert_eq!(files_under(&dotfiles), Vec::<PathBuf>::new());
}

#[test]
fn linked_file_we_created_keeps_the_link() {
    let w = World::new("into-dotfiles");
    w.setup(0, &["--agent", "codex", "--agent", "opencode"]);
    let hooks = w.codex().join("hooks.json");
    let hooks_target = into_dotfiles(&w, &hooks, "codex.json");
    let plugin_target = into_dotfiles(&w, &w.plugin(), "code-lanes.js");
    let said = w.uninstall(1, &[]);
    assert!(is_link(&hooks) && is_link(&w.plugin()), "사용자가 만든 링크는 둔다: {said}");
    assert!(!text(&hooks_target).contains("--managed"), "{said}");
    assert!(plugin_target.exists() && said.contains("is a symlink"), "{said}");
}

#[test]
fn hand_edited_hook_command_is_kept() {
    let w = World::new("edited");
    w.setup(0, &["--agent", "claude"]);
    let tails = [("PostToolUse", " && /usr/local/bin/my-audit --important"), ("Stop", "; true")];
    let mut settings = parsed(&w.settings());
    for (event, tail) in tails {
        let command = &mut settings["hooks"][event][0]["hooks"][0]["command"];
        *command = json!(format!("{}{tail}", command.as_str().expect("명령")));
    }
    put(&w.settings(), &format!("{settings:#}\n"), 0o600);
    let edited = text(&w.settings());
    // 같은 자리에서 다시 — 덧붙인 것을 지우지도, 같은 훅을 하나 더 넣지도 않는다
    let said = w.setup(0, &["--agent", "claude"]);
    assert_eq!(text(&w.settings()), edited, "{said}");
    // 실행 파일 자리가 바뀌어도 손댄 명령은 갈지 않는다
    let second = w.more_bin("bin2");
    let (code, said) = w.run_at(&second, &w.repo(), &["setup", "--agent", "claude"]);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("changed after setup") && said.contains("--managed"), "{said}");
    assert_eq!(text(&w.settings()), edited, "{said}");
    // 훅을 빼라고 해도 손댄 둘은 남기고 알린다
    let (code, said) = w.run(&["setup", "--agent", "claude", "--no-hooks"]);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("changed by hand"), "{said}");
    assert_eq!(our_commands(&parsed(&w.settings())).len(), 2, "{said}");
    let said = w.uninstall(1, &[]);
    let left = our_commands(&parsed(&w.settings()));
    assert_eq!(left.len(), 2, "손댄 둘만 남는다: {left:?}\n{said}");
    assert!(left.iter().any(|(_, c)| c.contains("my-audit")) && left.iter().any(|(_, c)| c.ends_with("; true")), "{left:?}");
    assert!(said.contains("changed by hand"), "{said}");
}

#[test]
fn one_unreadable_file_or_dead_tool_does_not_stop_setup() {
    for (name, dead_tool) in [("stuck-file", false), ("stuck-tool", true)] {
        let w = World::new(name);
        if dead_tool {
            let codex = w.dir.join("tools/codex");
            fs::remove_file(&codex).expect("링크");
            put(&codex, "#!/nonexistent/sh\n", 0o755);
        } else {
            fs::write(w.codex().join("config.toml"), b"\xff\xfe\n").expect("쓰기");
        }
        let said = w.setup(1, &[]);
        assert!(said.contains("codex: not done"), "{name}: {said}");
        assert!(!our_commands(&parsed(&w.settings())).is_empty(), "{name}: {said}");
        assert!(!our_commands(&parsed(&w.gemini())).is_empty() && !parsed(&w.gemini())["mcpServers"]["code-lanes"].is_null(), "{name}: {said}");
        assert!(w.plugin().exists() && w.calls("opencode mcp add") == 1, "{name}: {said}");
    }
}

#[test]
fn one_unreadable_file_does_not_stop_uninstall() {
    let w = World::new("stuck-uninstall");
    w.setup(0, &[]);
    // 장부의 파일 하나와 장부에 없는 저장소 파일 하나가 못 읽는 꼴이 됐다
    let hooks = w.codex().join("hooks.json");
    fs::remove_file(&hooks).expect("지우기");
    let stray = w.repo().join(".claude/settings.local.json");
    for dir in [&hooks, &stray] {
        fs::create_dir_all(dir).expect("폴더");
    }
    let said = w.uninstall(1, &[]);
    assert!(said.contains("left in place") && said.contains("hooks.json") && said.contains("settings.local.json"), "{said}");
    assert!(!w.settings().exists() && !w.gemini().exists() && !w.plugin().exists(), "{said}");
    assert_eq!(w.calls("claude mcp remove"), 1, "{said}");
    assert!(!w.codex().join("config.toml").exists(), "설치가 만든 파일이라 없어진다: {said}");
    for dir in [&hooks, &stray] {
        fs::remove_dir(dir).expect("치움");
    }
    w.uninstall(0, &[]);
    assert!(!w.store().join("installed.json").exists());
}

#[test]
fn leftover_temp_copies_are_cleared() {
    let w = World::new("leftover");
    w.furnish();
    let target = into_dotfiles(&w, &w.codex().join("hooks.json"), "codex.json");
    let before = w.photo();
    w.setup(0, &[]);
    let notes = w.claude().join(".settings.json.code-lanes-tmp-notes");
    let run = w.store().join("run-4242");
    // 쓰는 중에 끊긴 설치 · 지우기가 남기는 것(설정 전체의 사본이다)
    let plant = || {
        let files = [
            w.claude().join(".settings.json.code-lanes-tmp-4242"),
            target.with_file_name(".codex.json.code-lanes-tmp-4242"),
            w.store().join(".installed.json.code-lanes-tmp-4242"),
            w.store().join("backup/9-9/.1-after-x.json.code-lanes-tmp-4242"),
        ];
        for file in &files {
            put(file, "{\"env\":{\"TOKEN\":\"made-up\"}}", 0o600);
        }
        fs::create_dir_all(&run).expect("폴더");
        files
    };
    // 우리 이름 꼴이 아니면 둔다
    put(&notes, "mine", 0o600);
    let files = plant();
    let said = w.setup(0, &[]);
    assert!(files.iter().all(|f| !f.exists()) && !run.exists() && notes.exists(), "setup: {said}");
    let files = plant();
    let said = w.uninstall(0, &[]);
    assert!(files.iter().all(|f| !f.exists()) && !run.exists() && notes.exists(), "uninstall: {said}");
    fs::remove_file(&notes).expect("치움");
    w.restored(&before);
}

/// 주소 공간 1GB · 40초 안에서(서버가 뜨기를 기다리는 윗선 20초보다 길게). 끝없는 파일을 읽으면 메모리가 모자라거나 시간을 넘긴다.
fn run_capped(w: &World, args: &[&str]) -> (Option<i32>, String) {
    use std::os::unix::process::CommandExt;
    let mut command = w.command(&w.bin.join("code-lanes"), &w.repo());
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // 안전: fork 와 exec 사이에 setrlimit 하나만 부른다
    unsafe {
        command.pre_exec(|| {
            let cap = libc::rlimit { rlim_cur: 1 << 30, rlim_max: 1 << 30 };
            match libc::setrlimit(libc::RLIMIT_AS, &cap) {
                0 => Ok(()),
                _ => Err(std::io::Error::last_os_error()),
            }
        });
    }
    let mut child = command.spawn().expect("code-lanes");
    let begun = Instant::now();
    while child.try_wait().expect("기다리기").is_none() {
        if begun.elapsed() > Duration::from_secs(40) {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let done = child.wait_with_output().expect("끝");
    (done.status.code(), format!("{}{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr)))
}

#[test]
fn endless_file_behind_a_repo_link_is_not_read() {
    let w = World::new("endless");
    link("/dev/zero", &w.repo().join(".claude/settings.local.json"));
    link("/dev/zero", &w.repo().join(".mcp.json"));
    let runs: [&[&str]; 4] = [&["doctor"], &["uninstall", "--dry-run"], &["setup", "--scope", "project", "--agent", "claude", "--dry-run"], &["uninstall"]];
    for args in runs {
        let (code, said) = run_capped(&w, args);
        assert!(matches!(code, Some(0 | 1)), "{args:?}: {code:?}\n{said}");
        assert!(said.contains("is not a regular file"), "{args:?}: {said}");
    }
}

#[test]
fn failing_hook_removal_still_tries_the_server_in_the_same_file() {
    let w = World::new("same-file");
    w.setup(0, &["--agent", "gemini"]);
    // 훅 빼기는 거절되는 파일이지만 제거 명령은 따로 해 본다
    chmod(&w.gemini(), 0o444);
    let said = w.uninstall(1, &[]);
    assert!(said.contains("is read-only"), "{said}");
    assert_eq!(w.calls("gemini mcp remove"), 1, "{said}");
}

// ---- 설정 폴더가 둘 ----

const THREE: [&str; 6] = ["--agent", "claude", "--agent", "codex", "--agent", "gemini"];

/// 도구 셋의 설정 폴더 한 벌(회사 · 개인처럼). 고른 뒤의 실행은 이 벌을 본다
fn folders(w: &mut World, name: &str) -> PathBuf {
    let base = w.dir.join("w").join(name);
    for (var, sub) in [("CLAUDE_CONFIG_DIR", "claude"), ("CODEX_HOME", "codex"), ("GEMINI_CLI_HOME", "gemini")] {
        fs::create_dir_all(base.join(sub)).expect("폴더");
        w.vars.insert(var.into(), base.join(sub).to_string_lossy().into_owned());
    }
    base
}

/// 그 벌의 훅 파일 셋
fn hook_files(base: &Path) -> [PathBuf; 3] {
    ["claude/settings.json", "codex/hooks.json", "gemini/.gemini/settings.json"].map(|f| base.join(f))
}

/// 그 벌의 우리 훅 수(Claude · Codex · Gemini)
fn hook_counts(base: &Path) -> [usize; 3] {
    hook_files(base).map(|f| if f.exists() { our_commands(&parsed(&f)).len() } else { 0 })
}

/// 그 벌의 MCP 항목 글(Claude · Codex · Gemini) — 없으면 빈 글
fn servers(base: &Path) -> [String; 3] {
    let json_of = |f: &str| {
        let file = base.join(f);
        let found = file.exists().then(|| parsed(&file)["mcpServers"]["code-lanes"]["command"].as_str().map(String::from));
        found.flatten().unwrap_or_default()
    };
    let toml = fs::read_to_string(base.join("codex/config.toml")).unwrap_or_default();
    let codex = toml.lines().find_map(|l| l.strip_prefix("command = ")).filter(|_| toml.contains("[mcp_servers.code-lanes]"));
    [json_of("claude/.claude.json"), codex.unwrap_or_default().trim_matches('"').to_string(), json_of("gemini/.gemini/settings.json")]
}

#[test]
fn moved_binaries_are_written_to_every_config_folder() {
    let mut w = World::new("two-moved");
    for name in ["work", "personal"] {
        folders(&mut w, name);
        w.setup(0, &THREE);
    }
    // 아무도 안 고쳤다 — 실행 파일 자리를 옮긴 뒤 다시 하면 두 벌 다 새 자리를 가리킨다
    let second = w.more_bin("bin2");
    let new = second.join("code-lanes").to_string_lossy().into_owned();
    for name in ["work", "personal"] {
        let base = folders(&mut w, name);
        let mut args = vec!["setup"];
        args.extend(THREE);
        let (code, said) = w.run_at(&second, &w.repo(), &args);
        assert_eq!(code, Some(0), "{name}: {said}");
        for file in hook_files(&base) {
            let commands = our_commands(&parsed(&file));
            assert!(!commands.is_empty() && commands.iter().all(|(_, c)| c.contains("/bin2/code-lanes-hook")), "{name}: {commands:?}\n{said}");
        }
        assert_eq!(servers(&base), [new.clone(), new.clone(), new.clone()], "{name}: {said}");
    }
}

#[test]
fn no_hooks_in_one_config_folder_leaves_the_other() {
    let mut w = World::new("two-no-hooks");
    let [work, personal] = ["work", "personal"].map(|name| {
        let base = folders(&mut w, name);
        w.setup(0, &THREE);
        base
    });
    folders(&mut w, "work");
    let mut args = THREE.to_vec();
    args.push("--no-hooks");
    let said = w.setup(0, &args);
    assert_eq!((hook_counts(&work), hook_counts(&personal)), ([0, 0, 0], [7, 2, 1]), "{said}");
}

/// 설치 뒤 설정을 조금 고친다 — 백업 되돌리기가 아니라 우리 것만 빼는 길을 타게
fn touched_up(base: &Path) {
    for file in hook_files(base) {
        let new = text(&file).replacen('{', "{\n  \"mine\": 1,", 1);
        put(&file, &new, 0o600);
    }
    let toml = base.join("codex/config.toml");
    put(&toml, &format!("# mine\n{}", text(&toml)), 0o600);
    let memory = base.join("claude/CLAUDE.md");
    if memory.exists() {
        put(&memory, &format!("# mine\n{}", text(&memory)), 0o600);
    }
}

#[test]
fn uninstall_reaches_every_config_folder() {
    // 한 벌을 고른 채로 지워도, 설정 폴더 변수 없이 지워도 두 벌 다
    for (name, from) in [("two-gone", Some("personal")), ("two-gone-bare", None)] {
        let mut w = World::new(name);
        let bases = ["work", "personal"].map(|n| {
            let base = folders(&mut w, n);
            w.setup(0, &THREE);
            w.setup(0, &["--agent", "claude", "--prompt-include"]);
            touched_up(&base);
            base
        });
        match from {
            Some(n) => drop(folders(&mut w, n)),
            None => w.vars.values_mut().for_each(String::clear),
        }
        let said = w.uninstall(0, &[]);
        for base in &bases {
            assert_eq!(hook_counts(base), [0, 0, 0], "{name}: {said}");
            assert_eq!(servers(base), ["", "", ""], "{name}: {said}");
            assert!(text(&base.join("claude/settings.json")).contains("\"mine\""), "{name}: {said}");
            assert_eq!(text(&base.join("claude/CLAUDE.md")), "# mine\n", "{name}: {said}");
        }
        assert!(!w.store().join("installed.json").exists(), "{name}: {said}");
    }
}

#[test]
fn entry_that_cannot_be_reached_is_reported_and_stays_recorded() {
    let w = World::new("unreachable");
    w.setup(0, &["--agent", "claude"]);
    // 이제 그 폴더의 Claude 는 다른 전역 파일을 쓴다 — 적어 둔 파일에 닿을 설정이 없다
    put(&w.claude().join(".config.json"), "{}", 0o600);
    let said = w.uninstall(1, &[]);
    assert!(said.contains("left in place") && said.contains(&*w.global().to_string_lossy()), "{said}");
    assert!(!parsed(&w.global())["mcpServers"]["code-lanes"].is_null(), "{said}");
    assert!(w.store().join("installed.json").exists(), "{said}");
    fs::remove_file(w.claude().join(".config.json")).expect("치움");
    w.uninstall(0, &[]);
    w.global_is_clean();
    assert!(!w.store().join("installed.json").exists());
}

// ---- 저장소 안 링크의 끝이 git 추적 파일 ----

fn git(w: &World, dir: &Path, args: &[&str]) {
    let done = w.command(Path::new("git"), dir).args(args).status().expect("git");
    assert!(done.success(), "git {args:?}");
}

#[test]
fn link_into_a_tracked_file_is_not_written() {
    let w = World::new("tracked-link");
    let repo = w.repo();
    put(&repo.join(".claude/settings.json"), "{\n  \"mine\": 1\n}\n", 0o644);
    link("settings.json", &repo.join(".claude/settings.local.json"));
    put(&repo.join("CLAUDE.md"), "# team notes\n", 0o644);
    link("CLAUDE.md", &repo.join("CLAUDE.local.md"));
    // 폴더 링크 뒤의 파일
    put(&repo.join("shared/hooks.json"), "{}\n", 0o644);
    link("shared", &repo.join(".codex"));
    git(&w, &repo, &["add", "-A"]);
    // 안쪽 저장소의 추적 파일
    put(&repo.join("vendor/gemini.json"), "{}\n", 0o644);
    git(&w, &repo.join("vendor"), &["init", "-q"]);
    git(&w, &repo.join("vendor"), &["add", "-A"]);
    link("../vendor/gemini.json", &repo.join(".gemini/settings.json"));
    let tracked = [".claude/settings.json", "CLAUDE.md", "shared/hooks.json", "vendor/gemini.json"].map(|f| repo.join(f));
    let before = tracked.each_ref().map(|f| text(f));
    let mut args = vec!["--scope", "project", "--prompt-include"];
    args.extend(THREE);
    let said = w.setup(1, &args);
    assert_eq!(tracked.each_ref().map(|f| text(f)), before, "{said}");
    assert_eq!(said.matches("which git tracks").count(), 4, "{said}");
    // 넣을 글은 보인다
    assert!(said.contains("trace --managed") && said.contains("add this line to"), "{said}");
    w.uninstall(0, &[]);
    assert_eq!(tracked.each_ref().map(|f| text(f)), before);
}

#[test]
fn link_into_an_untracked_file_is_written_and_named() {
    let w = World::new("untracked-link");
    let repo = w.repo();
    let (settings, notes) = (repo.join("local/settings.json"), repo.join("notes.md"));
    put(&settings, "{\n  \"mine\": 1\n}\n", 0o600);
    link("../local/settings.json", &repo.join(".claude/settings.local.json"));
    put(&notes, "# mine\n", 0o644);
    link("notes.md", &repo.join("CLAUDE.local.md"));
    // 링크는 추적돼도 끝이 아니면 된다
    git(&w, &repo, &["add", ".claude/settings.local.json", "CLAUDE.local.md"]);
    let said = w.setup(0, &["--scope", "project", "--agent", "claude", "--prompt-include"]);
    assert!(!our_commands(&parsed(&settings)).is_empty(), "{said}");
    for real in [&settings, &notes] {
        assert!(said.contains(&*real.to_string_lossy()), "실제로 쓴 자리를 말한다: {said}");
    }
    // 그 뒤에 추적하게 돼도 우리 것은 걷는다
    git(&w, &repo, &["add", "-A"]);
    w.uninstall(0, &[]);
    assert_eq!((text(&settings).as_str(), text(&notes).as_str()), ("{\n  \"mine\": 1\n}\n", "# mine\n"));
    // git 에게 물을 수 없으면 쓰지 않는다
    fs::remove_file(w.dir.join("tools/git")).expect("git 치움");
    let said = w.setup(1, &["--scope", "project", "--agent", "claude"]);
    assert_eq!(text(&settings), "{\n  \"mine\": 1\n}\n", "{said}");
    assert!(said.contains("`git` is not on PATH"), "{said}");
}

#[test]
fn odd_daemon_file_is_not_read() {
    let w = World::new("daemon-json");
    let found = w.home().join(".cache/code-lanes/daemon.json");
    fs::create_dir_all(found.parent().expect("부모")).expect("폴더");
    let runs: [&[&str]; 3] = [&["doctor"], &["open"], &["uninstall"]];
    // FIFO 는 여는 것부터 멈춘다
    assert!(Command::new("/usr/bin/mkfifo").arg(&found).status().expect("mkfifo").success());
    for args in runs {
        let (code, said) = run_capped(&w, args);
        assert!(matches!(code, Some(0 | 1)), "{args:?}: {code:?}\n{said}");
        assert!(args != ["doctor"] || said.contains("daemon.json is not a regular file"), "{said}");
    }
    // 설정 파일 상한을 넘으면 내용이 맞아도 따르지 않는다
    fs::remove_file(&found).expect("치움");
    let socket = w.dir.join("s");
    let server = std::os::unix::net::UnixListener::bind(&socket).expect("소켓");
    server.set_nonblocking(true).expect("막지 않기");
    put(&found, &format!("{{\"socket\":{},\"pad\":\"{}\"}}", json!(socket), "x".repeat(33 << 20)), 0o600);
    for args in runs {
        let (code, said) = run_capped(&w, args);
        assert!(matches!(code, Some(0 | 1)), "{args:?}: {code:?}\n{said}");
        if args == ["doctor"] {
            assert!(said.contains("daemon.json is too big"), "{said}");
            // doctor 가 시간을 재려고 띄우는 code-lanes-hook 은 따로 읽는다 — 그 연결은 비운다
            while server.accept().is_ok() {}
        } else {
            assert!(server.accept().is_err(), "{args:?}: 그 소켓에 붙었다\n{said}");
        }
    }
}
