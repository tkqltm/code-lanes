//! 지도 자료(graph.json)를 만든다 — `code-lanesd graph` · `build` 가 함께 쓴다.
//!   graph: 이미 뽑은 컴파일러 색인 참조(--refs) · 읽개 쓰임 표(--sites)를 받는다.
//!   build: 읽개를 스스로 돌린다(Go — code-lanes-golite, TypeScript — readers/ts, Python — readers/py, Rust — code-lanes-rsyn + readers/rust,
//!          PHP — readers/php, 그 밖의 언어와 이 다섯 가운데 도구가 없는 언어 — code-lanes-tsread), --refs · --sites 로 더할 수도 있다.
//!   watch: build 한 번 뒤 바뀐 파일을 1초마다 보고, 그 파일이 닿는 언어의 읽개만 다시 돌려 graph.json 을 새로 쓴다.
//!          TS · Python · Java(--java-classpath) · 문법 읽개는 띄워 두고 바뀐 파일만 알린다. 다시 돌릴 언어가 여럿이면 함께(실마다 하나) 돈다.
//! 파일 목록은 git 저장소면 git 이 아는 파일과 무시하지 않은 새 파일, git 이 아니면 폴더를 훑는다.
//! 목록은 둘로 쓴다 — 읽개가 읽는 코드 파일(code_files)과, 지도에 파일 원으로만 올리는 나머지(unread_files).

use crate::i18n::{self, kof, tr, trf};
use crate::{gate, notify, readers, refgraph};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const BUILD_USAGE: &str = /* i18n:old */ "쓰는 법: code-lanesd build <저장소 이름> <소스 뿌리> <캐시 폴더> [--golite <읽개>] [--go-cache <폴더>] [--readers <readers 폴더>] [--node <node>] [--python <python3>] [--ty <ty>] [--rsyn <읽개>] [--rust-analyzer <rust-analyzer>] [--php <php>] [--tsread <읽개>] [--java <java>] [--java-classpath <파일>] [--refs …] [--sites …] [--rules …] [--drop …] [--layers <지도 규칙 json>] — Go 는 code-lanes-golite(인자 → CODE_LANES_GOLITE → code-lanesd 옆 → PATH), TS 는 readers/ts(인자 → CODE_LANES_READERS → code-lanesd 위 폴더) 를 node 로, Python 은 readers/py 를 python3(--python · CODE_LANES_PYTHON · code-lanesd 옆의 것이 없으면 PATH 에서 가장 새 python3.x) 로 돌리고 ty(인자 → CODE_LANES_TY → readers/py/.venv → PATH) 가 있으면 못 푼 부름을 묻는다, Rust 는 code-lanes-rsyn(인자 → CODE_LANES_RSYN → code-lanesd 옆 → PATH) 뒤 rust-analyzer(인자 → CODE_LANES_RUST_ANALYZER → PATH) 에 못 푼 지점을 묻는다, PHP 는 readers/php 를 php(인자 → CODE_LANES_PHP → PATH) 로 읽기만 한다, Java 는 --java-classpath(모듈 class 폴더 + 의존 jar 목록)를 주면 readers/java 를 java(인자 → CODE_LANES_JAVA → JAVA_HOME → PATH) 로 돌려 javac 타입 분석으로 읽고(--refs 의 Java 줄 대신), 그 밖 언어(C · C++ · C# · Ruby … 50 가지)는 code-lanes-tsread(인자 → CODE_LANES_TSREAD → code-lanesd 옆 → PATH, tree-sitter 문법 읽기)가 읽고 확실한 줄만 지도에 그린다. Go · TS · Python · Rust · PHP 의 도구(또는 go.mod · tsconfig.json · Cargo.toml)가 없으면 그 언어 파일도 code-lanes-tsread 가 대신 읽고(정확한 읽개보다 선이 적다) 받는 법을 알린다 — go.mod · Cargo.toml 이 든 폴더 밖의 Go · Rust 파일과 어느 tsconfig 에도 들지 않은 TS · JS 파일도 정확한 읽개가 읽지 않으므로 code-lanes-tsread 가 읽는다. 소스 뿌리가 git 이 아니면 폴더를 훑는다";
const GRAPH_USAGE: &str = /* i18n:old */ "쓰는 법: code-lanesd graph <저장소 이름> <소스 뿌리> <캐시 폴더> [--refs <참조 json>[,…]] [--sites <쓰임 tsv>[,…]] [--rules jsx,recv,values|none] [--drop .확장자,…] [--layers <지도 규칙 json>] — --refs 는 컴파일러 색인(code-lanesd scip 결과), --sites 는 타입을 아는 읽개의 쓰임 표(둘 중 하나는 있어야 함)";

/// git 이 아닌 폴더를 훑을 때 들어가지 않는 폴더(숨은 폴더 · 받은 꾸러미 · 캐시). Rust 의 target 은 옆에 Cargo.toml 이 있을 때만.
pub(crate) const SKIP_DIRS: [&str; 3] = ["vendor", "node_modules", "__pycache__"];
/// git 이 아닌 폴더의 숨은 폴더 가운데 지도에 파일 원으로 올리는 것 — 저장소에 함께 두는 설정(CI · 개발 상자). 읽지는 않는다.
/// 나머지 숨은 폴더(.git · .venv · 캐시)는 그대로 지나간다.
const SHOWN_HIDDEN: [&str; 4] = [".circleci", ".devcontainer", ".github", ".gitlab"];

#[derive(Clone)]
pub struct Opts {
    pub run_readers: bool,
    pub repo: String,
    pub root: PathBuf,
    pub out: PathBuf,
    refs: Vec<String>,
    sites: Vec<String>,
    rules: refgraph::Rules,
    drop: Vec<String>,
    golite: Option<PathBuf>,
    go_cache: Option<PathBuf>,
    readers: Option<PathBuf>,
    node: Option<PathBuf>,
    python: Option<PathBuf>,
    ty: Option<PathBuf>,
    rsyn: Option<PathBuf>,
    ra: Option<PathBuf>,
    php: Option<PathBuf>,
    tsread: Option<PathBuf>,
    java: Option<PathBuf>,
    /// 있으면 Java 는 Java 읽개(javac)가 맡는다
    java_cp: Option<PathBuf>,
    /// --layers 로 받은 이 저장소의 지도 규칙 — 있으면 graph.json 을 쓸 때 지도(code-map.rs.json)도 미리 쓴다.
    map_rules: Option<Value>,
    /// 서버가 쥐여 주는 손잡이 — 다시 짓는 차례(처음 짓기 뒤)의 graph.json 을 쓰는 동안 지도 · 색인을 메모리의 그래프로 함께 만들어 둔다.
    /// 없으면(명령줄) 쓰지 않는다. 서버는 쓰고 난 뒤 graph.json 을 다시 읽어 만든다(Maps::get · Indexes::get) — 같은 결과다.
    ahead: Option<Arc<dyn Ahead>>,
    /// graph.json(과 미리 쓰는 지도)을 쓰는 동안 쥐는 자물쇠 — 서버 안에서 지을 때 그 프로젝트의 것(Maps::build_lock).
    /// 읽개를 돌리는 동안은 안 쥔다(지도를 다시 만들어야 하는 요청이 읽개가 끝나기를 기다리지 않게). 명령줄은 None.
    pub lock: Option<Arc<Mutex<crate::links::Memo>>>,
    /// 새 방식(서버 안에서 여러 프로젝트) — 짓기 자리(BUILD_SLOT)를 잡고 짓는다
    server: bool,
    /// (파일 수, 파일 하나 바이트) 윗선. 있으면 뿌리 밖으로 나가는 링크도 목록에서 뺀다. 옛 build · watch 는 None.
    limits: Option<(usize, u64)>,
    /// 한 번 짓는 시간 윗선
    timeout: Option<std::time::Duration>,
    /// 이만큼 고침이 없으면 띄워 둔 읽개를 내린다(놀 때 메모리). 다음 고침이 오면 그 고침이 닿는 언어만 다시 띄운다. None = 안 내린다.
    /// `rest_adaptive` 이면 이 값은 윗선이고, 읽개마다 다시 띄우는 값에 맞춰 더 일찍 내린다(`rest_wait`)
    rest: Option<std::time::Duration>,
    /// 새 방식의 처음 짓기에서 타입 엔진 답이 오기 전에 문법 읽개의 임시 그래프를 먼저 내는가(두 빠르기)
    provisional: bool,
    /// 읽개마다 다시 띄우는 값(처음 띄울 때 걸린 시간)에 비례해 쉬게 한다 — 값이 작은 읽개는 일찍, 큰 읽개는 오래 둔다
    rest_adaptive: bool,
    /// 물음이 "곧 이 파일들을 고칠 것 같다" 고 알리는 곳 — 쉬는 중인 그 언어의 읽개를 고치기 전에 미리 띄운다(`Poke`). 명령줄은 None.
    poke: Option<Arc<Poke>>,
}

/// 쉬는 읽개를 고침이 오기 전에 깨우는 소식 — 물음 쪽(`impact` 에 든 파일들)이 쓰고 감시 줄기가 가져간다.
/// 고친 뒤 첫 반영의 시간은 쉬던 읽개를 다시 띄우는 값(Go 0.4초 · Python ty 4초 · TS 6초)이 대부분이라, 고치기 전에 띄워 두면 그 값이 사라진다.
/// 쉬는 읽개가 없으면 아무 일도 하지 않는다 — 놀 때 메모리는 그대로다.
#[derive(Default)]
pub struct Poke {
    files: Mutex<Vec<String>>,
}

/// 한 번에 쌓는 파일 수의 윗선 — 넓은 impact 가 읽개 전부를 깨우지는 않는다(어차피 언어는 몇 개뿐이다)
const POKE_MAX: usize = 64;

impl Poke {
    /// 저장소 안 상대 경로들을 알린다(앞 것이 아직 안 읽혔으면 이어 쌓는다)
    pub fn files(&self, files: impl IntoIterator<Item = String>) {
        let mut held = self.files.lock().unwrap_or_else(|e| e.into_inner());
        for f in files {
            if held.len() >= POKE_MAX {
                break;
            }
            if !held.contains(&f) {
                held.push(f);
            }
        }
    }

    /// 쌓인 소식을 가져간다(비운다)
    pub(crate) fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.files.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Opts {
    // i18n:old-begin — `code-lanesd build` · `graph` 의 인자 해석(옛 명령은 늘 한국어)
    /// `cmd` = graph · build. `args` 는 명령 이름 뒤의 인자.
    pub fn parse(cmd: &str, mut args: impl Iterator<Item = String>) -> Result<Opts, String> {
        let run_readers = cmd != "graph";
        let usage = if run_readers { BUILD_USAGE } else { GRAPH_USAGE };
        let (mut pos, mut refs, mut sites, mut rules, mut drop) = (Vec::new(), Vec::new(), Vec::new(), refgraph::Rules::ALL, Vec::new());
        let mut tool: [Option<PathBuf>; 10] = Default::default();
        let mut layers: Option<PathBuf> = None;
        let (mut java, mut java_cp): (Option<PathBuf>, Option<PathBuf>) = (None, None);
        const TOOLS: [&str; 10] = ["--golite", "--go-cache", "--readers", "--node", "--python", "--ty", "--rsyn", "--rust-analyzer", "--php", "--tsread"];
        while let Some(a) = args.next() {
            let mut value = || args.next().ok_or_else(|| usage.to_string());
            match a.as_str() {
                "--refs" => refs.extend(value()?.split(',').filter(|s| !s.is_empty()).map(String::from)),
                "--sites" => sites.extend(value()?.split(',').filter(|s| !s.is_empty()).map(String::from)),
                "--rules" => rules = refgraph::Rules::parse(&value()?)?,
                "--drop" => drop.extend(value()?.split(',').filter(|s| !s.is_empty()).map(String::from)),
                "--layers" => layers = Some(PathBuf::from(value()?)),
                "--java" if run_readers => java = Some(PathBuf::from(value()?)),
                "--java-classpath" if run_readers => java_cp = Some(PathBuf::from(value()?)),
                t if run_readers && TOOLS.contains(&t) => {
                    let i = TOOLS.iter().position(|x| *x == t).unwrap_or_default();
                    tool[i] = Some(PathBuf::from(value()?));
                }
                _ if !a.starts_with("--") => pos.push(a),
                _ => return Err(format!("모르는 인자 {a} — {usage}")),
            }
        }
        let [repo, root, out] = <[String; 3]>::try_from(pos).map_err(|_| usage.to_string())?;
        if !run_readers && refs.is_empty() && sites.is_empty() {
            return Err(usage.into());
        }
        let [golite, go_cache, readers, node, python, ty, rsyn, ra, php, tsread] = tool;
        let map_rules = match layers {
            Some(path) => {
                let all: Value = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|raw| serde_json::from_slice(&raw).map_err(|e| e.to_string())).map_err(|e| format!("규칙 {}: {e}", path.display()))?;
                Some(all.get(&repo).filter(|_| !repo.starts_with('_')).cloned().ok_or_else(|| format!("{} 에 {repo} 규칙이 없음", path.display()))?)
            }
            None => None,
        };
        Ok(Opts { run_readers, repo, root: PathBuf::from(root), out: PathBuf::from(out), refs, sites, rules, drop, golite, go_cache, readers, node, python, ty, rsyn, ra, php, tsread, java, java_cp, map_rules, ahead: None, lock: None, server: false, limits: None, timeout: None, rest: None, provisional: false, rest_adaptive: false, poke: None })
    }
    // i18n:old-end
}

/// 읽개가 쓰는 바깥 도구
#[derive(Clone, Copy)]
enum Tool {
    Golite,
    Node,
    Python,
    Rsyn,
    Ra,
    Php,
    Tsread,
}

impl Tool {
    /// (환경 변수, 실행 파일 이름)
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Tool::Golite => ("CODE_LANES_GOLITE", "code-lanes-golite"),
            Tool::Node => ("CODE_LANES_NODE", "node"),
            Tool::Python => ("CODE_LANES_PYTHON", "python3"),
            Tool::Rsyn => ("CODE_LANES_RSYN", "code-lanes-rsyn"),
            Tool::Ra => ("CODE_LANES_RUST_ANALYZER", "rust-analyzer"),
            Tool::Php => ("CODE_LANES_PHP", "php"),
            Tool::Tsread => ("CODE_LANES_TSREAD", "code-lanes-tsread"),
        }
    }
}

impl Opts {
    /// 새 방식은 프로젝트 안의 도구를 안 쓴다(그 저장소가 넣어 둔 것을 실행하지 않게).
    fn may_run(&self, tool: &Path) -> bool {
        !self.server || readers::outside(tool, &self.root)
    }

    /// Python 타입 엔진. Err = 저장소의 판 고르기 파일이 딴 프로그램을 고를 수 있어 안 쓴다(그 파일)
    fn ty_from(&self, readers: &Path) -> Result<Option<PathBuf>, PathBuf> {
        let found = readers::find_ty(self.ty.as_deref(), readers, &|p| self.may_run(p));
        found.as_ref().filter(|_| self.server).and_then(|_| readers::ty_picked_by(&self.root)).map_or(Ok(found), Err)
    }

    /// 바깥 도구 찾기 — Err(Some(길)) = 프로젝트 안의 것뿐이라 안 씀, Err(None) = 없음.
    fn find(&self, tool: Tool) -> Result<PathBuf, Option<PathBuf>> {
        let given = match tool {
            Tool::Golite => &self.golite,
            Tool::Node => &self.node,
            Tool::Python => &self.python,
            Tool::Rsyn => &self.rsyn,
            Tool::Ra => &self.ra,
            Tool::Php => &self.php,
            Tool::Tsread => &self.tsread,
        };
        let (env, name) = tool.names();
        match tool {
            Tool::Python => readers::find_python_where(given.as_deref(), &self.root, &|p| self.may_run(p)),
            _ => readers::find_tool_where(given.as_deref(), env, name, &|p| self.may_run(p)),
        }
    }

    fn tool_for(&self, tool: Tool) -> Option<PathBuf> {
        self.find(tool).ok()
    }

    /// 이 프로젝트의 문법 읽개 사실 캐시 폴더 — 지도 캐시와 같은 프로젝트 폴더 아래(`<캐시>/code-lanes/<프로젝트>/facts`)
    pub fn facts_dir(&self) -> PathBuf {
        self.out.join(&self.repo).join("facts")
    }

    /// 서버 안에서 한 프로젝트를 짓는 설정 — 읽개를 다 돌리고 도구 자리는 스스로 찾는다. out = 자료 뿌리,
    /// rules = 그 프로젝트의 지도 규칙(있으면 지도도 미리 쓴다). lock 은 부르는 쪽이 단다.
    pub fn for_project(id: &str, root: &Path, out: &Path, rules: Option<Value>) -> Opts {
        Opts {
            run_readers: true,
            repo: id.to_string(),
            root: root.to_path_buf(),
            out: out.to_path_buf(),
            refs: Vec::new(),
            sites: Vec::new(),
            rules: refgraph::Rules::ALL,
            drop: Vec::new(),
            golite: None,
            go_cache: None,
            readers: None,
            node: None,
            python: None,
            ty: None,
            rsyn: None,
            ra: None,
            php: None,
            tsread: None,
            java: None,
            java_cp: None,
            map_rules: rules,
            ahead: None,
            lock: None,
            server: true,
            limits: None,
            timeout: None,
            rest: None,
            // 끄는 길: CODE_LANES_PROVISIONAL=0 (엔진 답이 올 때까지 기다리는 옛 동작 — 앞뒤 견줌 · 문제가 생겼을 때)
            provisional: std::env::var("CODE_LANES_PROVISIONAL").map_or(true, |v| v != "0"),
            rest_adaptive: false,
            poke: None,
        }
    }

    /// 두 빠르기를 켜거나 끈다(시험 — 서버에서는 CODE_LANES_PROVISIONAL=0 으로 끈다)
    #[cfg(test)]
    pub fn provisional(mut self, on: bool) -> Opts {
        self.provisional = on;
        self
    }

    /// 새 방식의 파일 윗선 — 목록은 뿌리 밖 링크를 거르고, 큰 파일을 빼고, 차례대로 앞 max_files 개.
    /// 뺀 것은 index_notes 에 알린다. Go · TS · Rust 읽개는 파일을 스스로 훑어 이 윗선이 닿지 않는다.
    pub fn limits(mut self, max_files: usize, max_file_bytes: u64) -> Opts {
        self.limits = Some((max_files, max_file_bytes));
        self
    }

    /// 한 번 짓는 시간 윗선(처음 짓기와 다시 짓기 저마다). 넘으면 도는 읽개를 묶음째 죽이고 짓기는 Err("build_timeout").
    /// 띄워 둔 읽개가 쉬는 동안과 서버 안의 지도 · 색인 만들기는 끊지 않는다.
    pub fn timeout(mut self, limit: std::time::Duration) -> Opts {
        self.timeout = Some(limit);
        self
    }

    /// 고침이 이만큼 없으면 띄워 둔 읽개를 내린다 — 놀 때 메모리를 돌려준다. 다음 고침은 그 고침이 닿는 언어의 읽개를 처음부터 다시 띄워 읽으므로
    /// 쉬고 난 첫 고침만 그 값만큼 늦다(그 뒤는 그대로). 서버 안에서만 쓴다.
    pub fn rest(mut self, after: std::time::Duration) -> Opts {
        self.rest = Some(after).filter(|d| !d.is_zero());
        self
    }

    /// rest 의 값을 윗선으로 보고, 읽개마다 다시 띄우는 값에 맞춰 일찍 내린다(`rest_wait`). 서버 안에서만 쓴다.
    pub fn rest_adaptive(mut self, on: bool) -> Opts {
        self.rest_adaptive = on;
        self
    }

    /// 물음이 고칠 파일을 미리 알리는 곳을 단다(서버 안에서만). 끄는 길: CODE_LANES_WAKE_ON_ASK=0 (앞뒤 견줌 · 문제가 생겼을 때)
    pub fn poke(mut self, poke: Arc<Poke>) -> Opts {
        self.poke = std::env::var("CODE_LANES_WAKE_ON_ASK").map_or(true, |v| v != "0").then_some(poke);
        self
    }

    /// 지도 · 색인을 graph.json 과 함께 만들어 두는 손잡이(서버 안에서만 단다).
    pub fn ahead(mut self, ahead: Arc<dyn Ahead>) -> Opts {
        self.ahead = Some(ahead);
        self
    }

    /// 지금 시작하는 짓기의 시한
    fn deadline(&self) -> Option<std::time::Instant> {
        self.timeout.map(|d| std::time::Instant::now() + d)
    }

    /// 도구 자리를 명령줄 인자 이름으로 정해 준다(`--tsread` …). 모르는 이름은 알리고 그대로 둔다.
    pub fn tool(mut self, flag: &str, path: PathBuf) -> Opts {
        let slot = match flag {
            "--golite" => &mut self.golite,
            "--go-cache" => &mut self.go_cache,
            "--readers" => &mut self.readers,
            "--node" => &mut self.node,
            "--python" => &mut self.python,
            "--ty" => &mut self.ty,
            "--rsyn" => &mut self.rsyn,
            "--rust-analyzer" => &mut self.ra,
            "--php" => &mut self.php,
            "--tsread" => &mut self.tsread,
            "--java" => &mut self.java,
            "--java-classpath" => &mut self.java_cp,
            _ => {
                eprintln!("{}", trf("알림: 모르는 도구 자리 {}", &[&flag]));
                return self;
            }
        };
        *slot = Some(path);
        self
    }

    /// Java 를 Java 읽개가 맡는가(--java-classpath 를 받음)
    fn java_owned(&self) -> bool {
        self.java_cp.is_some()
    }

    /// Java 를 문법 읽개가 아닌 쪽(컴파일러 참조 · Java 읽개)이 맡는가 — 그러면 문법 읽개는 .java 줄을 내지 않는다
    fn java_elsewhere(&self) -> bool {
        !self.refs.is_empty() || self.java_owned()
    }
}

/// 목록을 내는 git. strict(새 방식)는 부분 복제의 뒤늦은 받기(저장소 설정의 원격 명령)를 막는다.
pub(crate) fn git_cmd(root: &Path, strict: bool) -> std::process::Command {
    let mut cmd = gate::git(root);
    if strict {
        gate::lock_down(&mut cmd);
    }
    cmd
}

pub(crate) fn git(root: &Path, strict: bool, args: &[&str]) -> Option<String> {
    let o = git_cmd(root, strict).args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// 소스 파일 목록(뿌리 기준, 차례대로)과 그 판의 이름(git 커밋 · "커밋 없음" · "git 없음"). strict = 새 방식(git_cmd).
pub fn listing(root: &Path, strict: bool) -> Result<(Vec<String>, String), String> {
    if !root.is_dir() {
        return Err(kof("{}: 폴더가 아니다", &[&root.display()]));
    }
    // 바깥 저장소가 무시하는 폴더(예: 작업 저장소 안 사본)는 git 이 파일을 하나도 모르므로 git 이 아닌 폴더로 본다.
    let abs = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let ignored = || git_cmd(root, strict).args(["check-ignore", "-q", "--"]).arg(&abs).status().is_ok_and(|s| s.success());
    if git(root, strict, &["rev-parse", "--is-inside-work-tree"]).is_some_and(|o| o.trim() == "true") && !ignored() {
        // -z: 줄 꼴은 ASCII 가 아닌 이름을 따옴표 · 8진수로 바꿔 내서, 그대로 읽으면 그 파일이 빠진다
        let out = git(root, strict, &["ls-files", "-z", "-co", "--exclude-standard"]).ok_or_else(|| kof("{}: git ls-files 실패", &[&root.display()]))?;
        let mut all: Vec<String> = out.split('\0').filter(|f| !f.is_empty() && (root.join(f).is_file() || (f.contains('\u{fffd}') && breaks_lines(f)))).map(String::from).collect(); // 지운 파일은 빼고(UTF-8 이 아닌 이름은 있는지 볼 수 없다 — 줄을 깨는 것이면 남겨 알린다)
        all.sort();
        all.dedup();
        let commit = git(root, strict, &["rev-parse", "--short", "HEAD"]).map_or_else(|| "커밋 없음".to_string(), |c| c.trim().to_string()); // i18n:data — 지도 자료(판 이름)
        return Ok((all, commit));
    }
    let mut all = Vec::new();
    walk(root, "", &mut all);
    all.sort();
    Ok((all, "git 없음".to_string())) // i18n:data
}

fn walk(root: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(root.join(rel)) else { return };
    let entries: Vec<_> = rd.flatten().collect();
    let has_cargo = entries.iter().any(|e| e.file_name() == "Cargo.toml");
    for e in entries {
        let Ok(name) = e.file_name().into_string() else { continue }; // UTF-8 이 아닌 이름은 경로로 다룰 수 없다
        let Ok(ft) = e.file_type() else { continue };
        let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        if ft.is_dir() {
            if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) || (name == "target" && has_cargo) {
                continue;
            }
            walk(root, &path, out);
        } else if ft.is_file() {
            out.push(path);
        }
    }
}

/// (읽을 목록, 판 이름, 뺀 것 알림, 읽지 않고 지도에만 올리는 것).
struct Listed {
    all: Vec<String>,
    commit: String,
    /// 윗선에 걸려 빼거나 읽지 않는 것 알림(영어 · ASCII — MCP 로 그대로 나간다)
    cuts: Vec<String>,
    /// 윗선보다 큰 파일과 git 이 아닌 폴더의 SHOWN_HIDDEN — 읽는 목록(all)에는 없다
    aside: Vec<String>,
    /// 목록에서 뺀 이름(breaks_lines) 가운데 제 손으로 폴더를 읽는 읽개가 만날 것
    odd: Odd,
}

/// 이름에 탭이나 줄바꿈이 들었나 — 읽개와 주고받는 표 · 말은 한 줄에 하나, 칸은 탭이라 이런 이름은 다른 파일의 줄이나 칸이 된다
pub(crate) fn breaks_lines(f: &str) -> bool {
    f.contains(['\t', '\n', '\r'])
}

/// 목록을 받지 않고 제 손으로 폴더를 읽는 읽개(Go · TS · Rust)가 만날 수 있는, 줄이나 칸을 깨는 이름 — 언어마다 하나([Go, TS, Rust], ASCII 로 풀어 쓴 것).
/// 그 이름은 읽개의 표에 다른 파일의 줄로 섞여 들어 나중에는 가려낼 수 없다. 이름이 있으면 그 읽개를 돌리지 않고 목록만 읽는 문법 읽개가 대신 읽는다(Away::missing).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct Odd([Option<String>; 3]);

impl Odd {
    /// 읽개마다 읽는 것만 — Go 는 .go, TS 는 JS 무리와 .json. Rust 는 `#[path = "…"]` 가 어떤 이름이든 가리킨다
    fn add(&mut self, f: &str) {
        if !breaks_lines(f) {
            return;
        }
        let read = [f.ends_with(".go") && !f.ends_with("_test.go"), js_family(f) || f.ends_with(".json"), true];
        for (slot, _) in self.0.iter_mut().zip(read).filter(|(_, r)| *r) {
            let name = f.escape_default().to_string();
            if slot.as_ref().is_none_or(|was| name < *was) {
                *slot = Some(name);
            }
        }
    }

    fn of(&self, lang: Lang) -> Option<&String> {
        self.0[match lang {
            Lang::Go => 0,
            Lang::Ts => 1,
            Lang::Rs => 2,
            _ => return None,
        }]
        .as_ref()
    }

    /// 폴더를 끝까지 훑어 더한다 — 목록에 없는 것(git 이 무시하는 파일 · 하위 저장소 · 숨은 폴더 · UTF-8 이 아닌 이름)도 그 읽개들은 읽는다. 받은 꾸러미 · 빌드 폴더(node_modules · target)도, `#[path]` 나 tsconfig 의 files 가 가리킬 수 있는 `.git` 도 마찬가지다.
    /// 링크는 따라가지 않는다
    fn walk(&mut self, root: &Path) {
        let mut left = vec![(root.to_path_buf(), String::new())];
        while let Some((dir, rel)) = left.pop() {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let name = e.file_name();
                let name = name.to_string_lossy();
                if !e.file_type().is_ok_and(|t| t.is_dir()) {
                    if breaks_lines(&rel) || breaks_lines(&name) {
                        self.add(&format!("{rel}{name}"));
                    }
                } else {
                    left.push((e.path(), format!("{rel}{name}/")));
                }
            }
        }
    }
}

/// 폴더를 훑어 얻은 Odd 와 그 값 — 지켜보는 동안에는 드물게만 다시 훑는다(REWALK)
#[derive(Clone)]
struct Walked {
    at: std::time::Instant,
    cost: std::time::Duration,
    odd: Odd,
}

/// 훑은 시간의 이만큼 배가 지나야 다시 훑는다(코어의 0.5% 아래) — 목록에 드는 이름은 목록을 뽑을 때마다 곧 알므로 목록 밖의 이름만 이만큼 늦게 안다
const REWALK: u32 = 200;

impl Walked {
    fn now(o: &Opts, all: &[String], last: Option<&Walked>) -> Walked {
        if let Some(last) = last.filter(|l| l.at.elapsed() < l.cost.saturating_mul(REWALK)) {
            return last.clone();
        }
        let (at, mut odd) = (std::time::Instant::now(), Odd::default());
        // 그 읽개가 돌 설정이 없으면 훑지 않는다
        if o.run_readers && all.iter().any(|f| matches!(dir_name(f), "go.mod" | "tsconfig.json" | "Cargo.toml")) {
            odd.walk(&o.root);
        }
        Walked { at, cost: at.elapsed(), odd }
    }

    /// 목록에서 본 것까지
    fn with(&self, listed: &Odd) -> Odd {
        let mut all = listed.clone();
        for (slot, more) in all.0.iter_mut().zip(&self.odd.0) {
            if let Some(m) = more.as_ref().filter(|m| slot.as_ref().is_none_or(|s| *m < s)) {
                *slot = Some(m.clone());
            }
        }
        all
    }
}

/// 윗선(Opts::limits)을 건 목록. 윗선이 없으면 listing 그대로 — 다만 표의 줄 · 칸을 깨는 이름은 언제나 빼고 알린다.
fn list_files(o: &Opts) -> Result<Listed, String> {
    let (mut all, commit) = listing(&o.root, o.server)?;
    let (mut cuts, mut aside) = (Vec::new(), Vec::new());
    if commit == "git 없음" { // i18n:data
        for dir in SHOWN_HIDDEN {
            if std::fs::symlink_metadata(o.root.join(dir)).is_ok_and(|m| m.is_dir()) {
                walk(&o.root, dir, &mut aside);
            }
        }
    }
    let (mut odd, mut names): (Vec<String>, Odd) = Default::default();
    for list in [&mut all, &mut aside] {
        if list.iter().any(|f| breaks_lines(f)) {
            let (out, kept) = std::mem::take(list).into_iter().partition(|f| breaks_lines(f));
            *list = kept;
            odd.extend::<Vec<String>>(out);
        }
    }
    if let Some(limits) = o.limits {
        let (kept, big, notes) = cut(&o.root, all, limits);
        (all, cuts) = (kept, notes);
        aside.extend(big);
    }
    if let Some(f) = odd.iter().min() {
        // 목록만 받는 읽개는 이 이름을 모른다. 제 손으로 폴더를 읽는 읽개는 돌리지 않는다
        odd.iter().for_each(|f| names.add(f));
        cuts.push(format!("limit line_break_in_name skipped={} first={}", odd.len(), f.escape_default()));
    }
    aside.sort();
    Ok(Listed { all, commit, cuts, aside, odd: names })
}

/// 차례: 뿌리 밖 링크 거르기 → 큰 파일 → 앞 max_files 개. 돌려주는 것 = (읽을 목록, 큰 파일, 알림).
/// 파일 길이 base 안인가 — 길에 링크가 하나도 없으면 안이다. 있으면 끝까지 따라가 본다. plain_dirs: 링크가 아닌 폴더 기억
fn inside_root(base: &Path, f: &str, plain_dirs: &mut std::collections::HashMap<String, bool>) -> bool {
    let link = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink());
    let straight = f.match_indices('/').all(|(i, _)| *plain_dirs.entry(f[..i].to_string()).or_insert_with(|| !link(&base.join(&f[..i]))));
    (straight && !link(&base.join(f))) || gate::real_missing(base, Path::new(f)).is_some_and(|end| end.starts_with(base))
}

fn cut(root: &Path, all: Vec<String>, (max_files, max_bytes): (usize, u64)) -> (Vec<String>, Vec<String>, Vec<String>) {
    let base = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut plain_dirs: std::collections::HashMap<String, bool> = Default::default();
    let mut inside = |f: &str| inside_root(&base, f, &mut plain_dirs);
    let (mut kept, mut out, mut big) = (Vec::new(), Vec::new(), Vec::new());
    for f in all {
        if !inside(&f) {
            out.push(f);
        } else if std::fs::metadata(root.join(&f)).is_ok_and(|m| m.len() > max_bytes) {
            big.push(f);
        } else {
            kept.push(f);
        }
    }
    let ascii = |f: &str| f.escape_default().to_string();
    let mut notes = Vec::new();
    if let Some(f) = out.first() {
        notes.push(format!("limit outside_root skipped={} first={}", out.len(), ascii(f)));
    }
    if let Some(f) = big.first() {
        notes.push(format!("limit max_file_bytes={max_bytes} unread={} first={}", big.len(), ascii(f)));
    }
    let total = kept.len();
    if total > max_files {
        kept.truncate(max_files);
        notes.push(format!("limit max_files={max_files} total={total} last={}", ascii(kept.last().map_or("", String::as_str))));
    }
    (kept, big, notes)
}

pub(crate) const SEARCH_FILES: usize = 100_000;
pub(crate) const SEARCH_BYTES: u64 = 2 << 20;

/// 글자 찾기가 훑는 파일 목록 — 지도가 있든 없든 같다. 뿌리 밖을 가리키는 링크 · 2MiB 넘는 파일은 빼고 10만 개까지.
pub(crate) fn searchable(root: &Path) -> Result<Vec<String>, String> {
    searchable_with(root, (SEARCH_FILES, SEARCH_BYTES))
}

/// `searchable` 의 윗선을 고른 꼴 — 시험이 작은 윗선으로 같은 길을 돌린다
pub(crate) fn searchable_with(root: &Path, max: (usize, u64)) -> Result<Vec<String>, String> {
    if !root.is_dir() {
        return Err(kof("{}: 폴더가 아니다", &[&root.display()]));
    }
    // listing 과 같은 목록이되, 글자 찾기가 안 쓰는 판 이름(git 호출 하나)은 묻지 않고 "git 이 아는 폴더인가" 는 몇 초 기억한다
    let (all, from_git) = if git_knows(root) {
        let out = git(root, true, &["ls-files", "-z", "-co", "--exclude-standard"]).ok_or_else(|| kof("{}: git ls-files 실패", &[&root.display()]))?;
        let mut all: Vec<String> = out.split('\0').filter(|f| !f.is_empty()).map(String::from).collect();
        all.sort();
        all.dedup();
        (all, true)
    } else {
        let mut all = Vec::new();
        walk(root, "", &mut all);
        all.sort();
        (all, false)
    };
    Ok(searchable_of(root, all, from_git, max))
}

/// 이름 하나를 글자 찾기가 훑는가 — (훑는다, 링크를 거친다 · 하드링크로 이어졌다). 링크가 없는 길의 보통 파일(거의 전부)은 lstat 한 번으로 정하고,
/// 그 밖의 것은 옛 길(is_file · inside_root · metadata)로 본다. 링크를 거치는 이름은 목록을 기억해 두는 쪽(searchlist)이 매번 다시 본다 —
/// 가리키는 자리가 바뀌어도 이 이름이 든 폴더에는 아무 일도 안 일어나기 때문이다. plain_dirs: 링크가 아닌 폴더 기억
pub(crate) fn judge(root: &Path, base: &Path, f: &str, check_file: bool, max_bytes: u64, plain_dirs: &mut std::collections::HashMap<String, bool>) -> (bool, bool) {
    let link = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink());
    let straight = f.match_indices('/').all(|(i, _)| *plain_dirs.entry(f[..i].to_string()).or_insert_with(|| !link(&base.join(&f[..i]))));
    let mut linked = !straight;
    if straight {
        if let Ok(m) = std::fs::symlink_metadata(base.join(f)) {
            if m.file_type().is_file() {
                // 하드링크로 이어진 파일은 다른 이름으로 고쳐도 이 폴더에는 사건이 없다 — 링크처럼 다시 본다
                return (m.len() <= max_bytes, std::os::unix::fs::MetadataExt::nlink(&m) > 1);
            }
            linked = m.file_type().is_symlink();
        }
    }
    let keep = (!check_file || root.join(f).is_file()) && inside_root(base, f, plain_dirs) && !std::fs::metadata(root.join(f)).is_ok_and(|m| m.len() > max_bytes);
    (keep, linked)
}

/// 차례대로 정리한 이름에서 글자 찾기가 훑을 것만 — (git 이 준 이름이면 보통 파일인지 보고) 뿌리 밖 링크 · 큰 파일을 뺀다. `cut` 과 같은 답이다.
/// 링크가 없는 길의 보통 파일(거의 전부)은 한 번의 lstat 으로 정하고 줄기 여럿이 나눠 보며, 그 밖의 것은 옛 길(is_file · inside_root · metadata)로 본다.
fn searchable_of(root: &Path, all: Vec<String>, check_file: bool, (max_files, max_bytes): (usize, u64)) -> Vec<String> {
    const PER_WORKER: usize = 512;
    let base = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let keep_chunk = |names: &[String]| -> Vec<bool> {
        let mut plain_dirs: std::collections::HashMap<String, bool> = Default::default();
        names.iter().map(|f| judge(root, &base, f, check_file, max_bytes, &mut plain_dirs).0).collect()
    };
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(all.len() / PER_WORKER).max(1);
    let size = all.len().div_ceil(workers).max(1);
    let keeps: Vec<bool> = if workers == 1 {
        keep_chunk(&all)
    } else {
        std::thread::scope(|scope| {
            let running: Vec<_> = all.chunks(size).map(|names| scope.spawn(|| keep_chunk(names))).collect();
            running.into_iter().flat_map(|one| one.join().unwrap_or_default()).collect()
        })
    };
    // 줄기가 죽어 칸이 모자라면 안전하게 옛 길로 다시 한다
    if keeps.len() != all.len() {
        return cut(root, all.into_iter().filter(|f| !check_file || root.join(f).is_file()).collect(), (max_files, max_bytes)).0;
    }
    let mut kept: Vec<String> = all.into_iter().zip(keeps).filter_map(|(f, keep)| keep.then_some(f)).collect();
    kept.truncate(max_files);
    kept
}

/// git 이 이 폴더의 파일을 아는가(listing 의 첫 갈림) — 두 번 묻는 git 을 부르지 않게 몇 초 기억한다. 폴더가 git 이 되거나 무시되는 일은 드물다.
pub(crate) fn git_knows(root: &Path) -> bool {
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};
    static KNOWN: OnceLock<Mutex<std::collections::HashMap<std::path::PathBuf, (Instant, bool)>>> = OnceLock::new();
    const KEEP: Duration = Duration::from_secs(5);
    let known = KNOWN.get_or_init(Default::default);
    if let Some((at, answer)) = known.lock().unwrap_or_else(|e| e.into_inner()).get(root) {
        if at.elapsed() < KEEP {
            return *answer;
        }
    }
    let abs = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let ignored = || git_cmd(root, true).args(["check-ignore", "-q", "--"]).arg(&abs).status().is_ok_and(|s| s.success());
    let answer = git(root, true, &["rev-parse", "--is-inside-work-tree"]).is_some_and(|o| o.trim() == "true") && !ignored();
    known.lock().unwrap_or_else(|e| e.into_inner()).insert(root.to_path_buf(), (Instant::now(), answer));
    answer
}

fn dropped(o: &Opts, f: &str) -> bool {
    o.drop.iter().any(|d| f.ends_with(d.as_str()))
}

/// 읽개가 읽는 코드 파일 — 확장자 · 이름으로 아는 것과, 이름만으로는 모르는데 첫 줄 #! 이 셸인 것(그것만 앞부분을 연다).
pub fn code_files(o: &Opts, all: &[String]) -> Vec<String> {
    let code = |f: &str| refgraph::is_code(f) || (readers::by_first_line(f) && readers::shell_script(&o.root.join(f)));
    all.iter().filter(|f| !dropped(o, f) && code(f)).cloned().collect()
}

/// 읽개가 읽지 않지만 지도에 파일 원으로 올리는 파일(차례대로) — 읽는 목록 가운데 코드가 아닌 것과 aside(Listed). --drop 으로 뺀 것은 안 올린다.
fn unread_files(o: &Opts, all: &[String], code: &[String], aside: &[String]) -> Vec<String> {
    let code: std::collections::HashSet<&str> = code.iter().map(String::as_str).collect();
    let mut out: Vec<String> = all.iter().filter(|f| !code.contains(f.as_str())).chain(aside).filter(|f| !dropped(o, f)).cloned().collect();
    out.sort();
    out.dedup();
    out
}

/// 읽지 않고 올린 파일 수(확장자마다, 많은 차례) — AI 가 읽는 글이라 영어 · ASCII.
fn unread_note(unread: &[String]) -> Option<String> {
    const SHOWN: usize = 12;
    if unread.is_empty() {
        return None;
    }
    let mut by: std::collections::BTreeMap<String, usize> = Default::default();
    for f in unread {
        let name = f.rsplit('/').next().unwrap_or(f);
        let ext = match name.rfind('.') {
            Some(at) if at > 0 => name[at..].to_ascii_lowercase().escape_default().to_string(),
            _ => "no extension".to_string(),
        };
        *by.entry(ext).or_default() += 1;
    }
    let mut rows: Vec<(String, usize)> = by.into_iter().collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let rest: usize = rows.iter().skip(SHOWN).map(|r| r.1).sum();
    let mut parts: Vec<String> = rows.iter().take(SHOWN).map(|(ext, n)| format!("{ext} {n}")).collect();
    if rest > 0 {
        parts.push(format!("other {rest}"));
    }
    Some(format!("listed without reading: {} files ({})", unread.len(), parts.join(", ")))
}

/// Java 를 --java-classpath · --refs 없이 읽으면 문법 읽개 몫이다 — 그렇게 읽는 .java 파일 수
fn java_by_grammar(o: &Opts, away: &Away, files: &[String]) -> Option<usize> {
    if !o.run_readers || o.java_elsewhere() || o.tool_for(Tool::Tsread).is_none() {
        return None;
    }
    let n = files.iter().filter(|f| Lang::Java.source(f, away)).count();
    (n > 0).then_some(n)
}

/// 지도 알림 — javac 타입 분석보다 선이 적다는 것과, 명령줄로 짓는 때에는 받는 법(서버 · MCP 에는 classpath 를 줄 길이 없다)
fn java_note(o: &Opts, away: &Away, files: &[String]) -> Option<String> {
    let n = java_by_grammar(o, away, files)?;
    let how = if o.server { String::new() } else { kof(" — 받는 법: {}", &[&kof("--java-classpath 에 class 폴더 · 의존 jar 를 적은 파일을 준다", &[])]) };
    Some(kof("Java 파일 {}개는 classpath 없이 문법 읽개(code-lanes-tsread)로만 읽었다(javac 타입 분석보다 선이 적다){}", &[&n, &how]))
}

/// 읽개를 가진 언어.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Lang {
    Go,
    Ts,
    Py,
    Rs,
    Php,
    /// javac 타입 분석(readers/java) — --java-classpath 를 줄 때만
    Java,
    /// 정확한 읽개가 없는 언어 — code-lanes-tsread(tree-sitter 문법 읽기)
    Tree,
}

impl Lang {
    pub const ALL: [Lang; 7] = [Lang::Go, Lang::Ts, Lang::Py, Lang::Rs, Lang::Php, Lang::Java, Lang::Tree];

    /// 정확한 읽개가 있는 언어 — 그 읽개를 못 돌리면 문법 읽개가 대신 읽는다(Away)
    const EXACT: [Lang; 5] = [Lang::Go, Lang::Ts, Lang::Py, Lang::Rs, Lang::Php];

    /// 이 언어의 소스 파일인가(읽개를 돌릴지 정하는 수). 문법 읽개는 정확한 읽개가 없는 언어 파일과, 대신 읽는 언어(away)의 파일.
    fn source(self, f: &str, away: &Away) -> bool {
        match self {
            Lang::Go => f.ends_with(".go"),
            // .js · .jsx 는 프로그램이 담은 것만(allowJs) — 나머지는 문법 읽개의 파일이다.
            // .mjs · .cjs · .mts · .cts 는 여기 없다: 프로그램에 들어도 문법 읽개가 함께 읽는다. 값으로 넘긴 함수(some(isComma))와 require 로 묶은 이름은
            // 문법 읽개만, obj.m() 은 TS 읽개만 이어서 한쪽을 끄면 지금 있는 선이 사라진다. 같은 줄은 모을 때(refgraph::sites) 하나로 접힌다.
            Lang::Ts => f.ends_with(".ts") || f.ends_with(".tsx") || ((f.ends_with(".js") || f.ends_with(".jsx")) && away.ts.as_ref().is_some_and(|t| t.files.contains(f))),
            Lang::Py => f.ends_with(".py"),
            Lang::Rs => f.ends_with(".rs"),
            Lang::Php => readers::is_php(f),
            Lang::Java => f.ends_with(".java"),
            // PHP 는 두 읽개가 늘 함께 읽는다 — readers/php 는 include 사슬과 전역 이름을, 문법 읽개는 타입을 적은 변수 · 속성 · 부모의 메서드를 잇는다
            // (monolog 의 파일 사이 부름: readers/php 만 894 · 문법 읽개 2,863). 겹친 줄은 .mjs 처럼 refgraph::sites 가 접는다.
            // 설정 밖이라 정확한 읽개가 읽지 않는 파일(Away::outside)도 문법 읽개 몫
            // 확장자 없는 파일은 코드 목록(code_files)에 든 것이 셸 스크립트다. 바뀐 파일을 가릴 때는 affected 가 셸이 아닌 것을 먼저 거른다
            Lang::Tree => readers::is_php(f) || (refgraph::is_tree(f) || readers::by_first_line(f)) && !Lang::EXACT.iter().any(|l| !away.has(*l) && l.source(f, away) && !away.outside(*l, f)),
        }
    }

    /// 이 파일이 바뀌면 이 언어의 읽개를 다시 돌려야 하는가 — 소스, 읽개가 함께 읽는 파일(TS 의 allowJs), 설정.
    fn touches(self, f: &str, away: &Away) -> bool {
        let name = f.rsplit('/').next().unwrap_or(f);
        self.source(f, away)
            || match self {
                Lang::Go => matches!(name, "go.mod" | "go.sum" | "go.work"),
                Lang::Ts => js_family(f) || name == "package.json" || (name.starts_with("tsconfig") && name.ends_with(".json")),
                Lang::Py => name == "pyproject.toml",
                Lang::Rs => matches!(name, "Cargo.toml" | "Cargo.lock"),
                Lang::Php | Lang::Java | Lang::Tree => false,
            }
    }
}

/// 정확한 읽개를 못 돌려(도구 · 읽개 폴더 · 받을 꾸러미 · 설정이 없음) 문법 읽개가 대신 읽는 언어들(Lang::EXACT 가운데)과,
/// 설정으로 읽을 곳을 정하는 정확한 읽개(Go · TS · Rust)가 읽는 곳 — 대신 읽지 않는 언어라도 그 밖의 파일은
/// 정확한 읽개가 읽지 않으므로 문법 읽개가 읽는다(outside).
/// 한 번 짓기 · 띄워 둔 읽개 · watch 가 같은 값을 쓴다 — watch 는 바뀔 때마다 다시 재고, 언어 · 설정 폴더가 달라지면 그 언어와 문법 읽개를 새로 띄운다.
/// TS 읽개가 읽는 파일만 달라지면(파일이 생기고 없어질 때마다 그렇다) 떠 있는 문법 읽개에 알리기만 한다(Live::ts_reads).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Away {
    langs: u8,
    /// [Go, Rust] 의 설정 자리(go.mod · Cargo.toml 이 든 폴더, 맨 위는 ""). 문법 읽개가 없으면 비운다(밖 파일도 읽을 수 없다).
    scopes: std::sync::Arc<[std::collections::BTreeSet<String>; 2]>,
    /// TS 읽개가 정말 읽는 것 — TypeScript 에게 물은 답(readers::ts_own). None = 아직 안 물었다 · TS 읽개를 안 돌린다 · 문법 읽개가 없다(knowing_ts)
    ts: Option<Arc<readers::TsOwn>>,
    /// 줄이나 칸을 깨는 이름이 있어 돌리지 않는 읽개(knowing_odd)
    odd: Odd,
}

impl Away {
    fn has(&self, l: Lang) -> bool {
        self.langs & (1 << l as u8) != 0
    }

    fn with(mut self, l: Lang) -> Away {
        self.langs |= 1 << l as u8;
        self
    }

    /// 이 언어를 대신 읽지 않을 때, 그 정확한 읽개가 읽지 않는 파일인가(Go · TS · Rust 만).
    /// TS 는 어느 프로그램에도 들지 않은 파일이고, Go · Rust 는 조상 폴더가 설정 자리에 없는 파일이다 — golite 는 go.mod 폴더마다 그 아래
    /// (_test.go 는 읽지 않지만 그것은 설정 밖이 아니다), rsyn 은 맨 위 Cargo.toml 폴더마다 읽는다.
    fn outside(&self, l: Lang, f: &str) -> bool {
        let dirs = match l {
            Lang::Go => &self.scopes[0],
            Lang::Rs => &self.scopes[1],
            Lang::Ts => return !self.has(l) && self.ts.as_ref().is_some_and(|t| !t.files.contains(f)),
            _ => return false,
        };
        if self.has(l) || dirs.is_empty() {
            return false;
        }
        let mut d = dir_of(f);
        loop {
            if dirs.contains(d) {
                return false;
            }
            if d.is_empty() {
                return true;
            }
            d = dir_of(d);
        }
    }

    /// 대신 읽을 언어들 · 설정 폴더 — 문법 읽개도 없으면 없음(그때는 그 언어 선을 비웠다고 알린다). TS 읽개가 읽는 파일은 knowing_ts 가 더한다.
    fn of(o: &Opts, all: &[String]) -> Away {
        if !o.run_readers || o.tool_for(Tool::Tsread).is_none() {
            return Away::default();
        }
        let set = |fs: Vec<String>| fs.into_iter().collect();
        let away = Away { langs: 0, scopes: Arc::new([set(readers::go_mod_dirs(all)), set(readers::cargo_roots(all))]), ts: None, odd: Odd::default() };
        Lang::EXACT.into_iter().filter(|l| missing(o, *l, all, 0).is_some()).fold(away, Away::with)
    }

    /// 줄이나 칸을 깨는 이름이 있는 언어를 더한다 — 그 읽개를 돌리지 않고, 문법 읽개가 있으면 대신 읽는다
    fn knowing_odd(mut self, o: &Opts, all: &[String], odd: Odd) -> Away {
        self.odd = odd;
        let grammar = o.run_readers && o.tool_for(Tool::Tsread).is_some();
        Lang::EXACT.into_iter().filter(|l| grammar && self.odd.of(*l).is_some() && !self.has(*l) && self.missing(o, *l, all, 0).is_some()).collect::<Vec<_>>().into_iter().fold(self, Away::with)
    }

    /// 이 언어의 정확한 읽개를 못 돌리는 까닭 — 도구 · 설정(missing), 다음이 줄이나 칸을 깨는 이름
    fn missing(&self, o: &Opts, lang: Lang, all: &[String], n: usize) -> Option<Missing> {
        missing(o, lang, all, n).or_else(|| {
            let what = kof("{} 파일 {}개가 있지만 이름에 탭이나 줄바꿈이 든 파일({})이 있어 정확한 읽개를 돌리지 않고", &[&lang.name(), &n, self.odd.of(lang)?]);
            Some(Missing { why: Why::Name, what, how: String::new() })
        })
    }

    /// TS 읽개를 돌리면 그것이 읽는 파일을 더한다. held = 아직 맞는 앞 답, live = 떠 있는 TS 읽개 — 둘 다 없으면 node 를 띄워 묻는다(0.3초 안팎).
    fn knowing_ts(mut self, o: &Opts, all: &[String], held: Option<&Arc<readers::TsOwn>>, live: Option<&mut Box<dyn readers::Live>>, run: &readers::Run) -> Away {
        if o.run_readers && !self.has(Lang::Ts) && o.tool_for(Tool::Tsread).is_some() && self.missing(o, Lang::Ts, all, 0).is_none() {
            self.ts = held.cloned().or_else(|| live.and_then(|r| r.ts_own(all, run)).map(Arc::new)).or_else(|| ask_ts(o, all, run));
        }
        self
    }
}

/// TS 읽개가 읽는 파일을 node 를 띄워 묻는다. node · 읽개 폴더가 없으면 None
fn ask_ts(o: &Opts, all: &[String], run: &readers::Run) -> Option<Arc<readers::TsOwn>> {
    let (node, dir) = (o.tool_for(Tool::Node)?, readers::find_readers(o.readers.as_deref())?);
    Some(Arc::new(readers::ts_own(&o.root, all, &node, &dir, o.server.then_some(o.root.as_path()), run)))
}

/// 앞서 받은 답(TsOwn)이 이 바뀜으로 낡았나 — 설정 글이 바뀌었거나 JS 무리 파일이 생기고 없어졌다(가려져 있던 a.js 는 a.ts 가 없어지면 프로그램에 든다).
/// 파일의 내용만 바뀌면 프로그램이 담는 파일은 그대로다.
fn ts_own_stale(own: &readers::TsOwn, changes: &[(char, String)]) -> bool {
    changes.iter().any(|(kind, f)| setup(Lang::Ts, f) || own.confs.contains(f) || (*kind != 'M' && js_family(f)))
}

/// 정확한 읽개가 있는 언어마다 읽은 방식(새 띄우기만, overview 가 쓴다) — exact 정확한 읽개 · grammar 문법 읽개가 대신 ·
/// mixed 설정 폴더 밖 파일만 문법 읽개. 그 언어 파일이 없거나 읽을 것이 아무것도 없으면 넣지 않는다.
fn read_by(o: &Opts, away: &Away, all: &[String], files: &[String]) -> Option<Value> {
    if !o.server || !o.run_readers {
        return None;
    }
    let tree = o.tool_for(Tool::Tsread).is_some();
    let mut out = serde_json::Map::new();
    for lang in Lang::EXACT {
        let (mut inside, mut outside) = (false, false);
        for f in files.iter().filter(|f| lang.source(f, away)) {
            *(if away.outside(lang, f) { &mut outside } else { &mut inside }) = true;
        }
        if !inside && !outside {
            continue;
        }
        let by = if away.missing(o, lang, all, 0).is_none() && inside {
            if outside {
                "mixed"
            } else if lang == Lang::Php {
                "grammar" // 두 읽개 다 값의 타입을 모른다 — exact 라고 하지 않는다
            } else {
                "exact"
            }
        } else if tree {
            "grammar"
        } else {
            continue;
        };
        out.insert(lang.key().to_string(), json!(by));
    }
    (!out.is_empty()).then(|| Value::Object(out))
}

/// 구멍 줄의 머리 — `gap <언어 열쇠 | *>: <ASCII 영어>`. 읽개 알림에 섞여 오고, assemble 이 새 띄우기의 read_gaps 로 갈라 담는다
pub const GAP: &str = "gap ";
/// 구멍 글 가운데 "불러오는 것을 다 따라가지 못했다"(readers/ts/syntax.js 가 낸다) — 이 글이 든 답은 "안 쓰임" 을 단정하지 않는다
pub const BLIND_LOADS: &str = "some loads could not be followed";

/// 새 띄우기 답에 실을, 읽개가 원래 못 보는 것과 못 돌린 정확한 읽개. 읽개를 돌리다 생긴 구멍은 읽개 알림에 섞여 온다.
fn read_gaps(o: &Opts, away: &Away, all: &[String], files: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    if !o.server || !o.run_readers {
        return out;
    }
    for lang in Lang::EXACT {
        if !files.iter().any(|f| lang.source(f, away)) {
            continue;
        }
        if let Some(m) = away.missing(o, lang, all, 0) {
            out.push(match lang {
                Lang::Php => format!("{GAP}php: PHP: the include reader did not run ({}), {}", m.needs(lang), readers::PHP_LOSS),
                _ => format!("{GAP}{}: {}: the type-aware reader did not run ({}), so calls through values of unknown type can be missing. Use search.", lang.key(), lang.name(), m.needs(lang)),
            });
        } else if lang == Lang::Php {
            out.push(format!("{GAP}php: PHP: read without type information, so calls through values of unknown type can be missing. Use search."));
        } else if lang == Lang::Go {
            if files.iter().any(|f| f.ends_with("_test.go")) {
                out.push(format!("{GAP}go: Go _test.go files are not read for calls: search them for callers."));
            }
            if all.iter().filter(|f| *f == "go.mod" || f.ends_with("/go.mod")).count() > 1 {
                out.push(format!("{GAP}go: Go calls across go.mod modules are not read: search for callers."));
            }
        }
    }
    if java_by_grammar(o, away, files).is_some() {
        out.push(format!("{GAP}java: Java: read by the grammar reader only (no Java classpath), so calls through values of unknown type can be missing. Use search."));
    }
    // 문법 읽개(code-lanes-tsread)가 없으면 그 읽개가 읽을 파일(정확한 읽개가 없는 언어 · 정확한 읽개를 못 돌려 대신 읽을 파일)이 통째로 안 읽힌다.
    // 어느 언어의 답에서나 AI 가 까닭을 알게 한다(`*` = 모든 언어)
    if o.tool_for(Tool::Tsread).is_none() {
        let unread_exact = Lang::EXACT.iter().any(|l| files.iter().any(|f| l.source(f, away)) && away.missing(o, *l, all, 0).is_some());
        // 설정 · 표지 파일(go.mod · .gitignore · Dockerfile …)만 있는 저장소에 "읽기가 모자라다" 고 말하지 않게, 코드 파일만 센다
        let code_only = |f: &String| Lang::Tree.source(f, away) && !refgraph::is_markup(f) && !refgraph::TREE_NAMES.contains(&dir_name(f));
        if unread_exact || files.iter().any(code_only) {
            out.push(format!("{GAP}*: grammar reader (code-lanes-tsread) is missing; results are incomplete - run `code-lanes doctor`"));
        }
    }
    out
}

/// 폴더를 뗀 파일 이름
fn dir_name(f: &str) -> &str {
    f.rsplit('/').next().unwrap_or(f)
}

/// 파일이 든 폴더(맨 위는 "")
fn dir_of(f: &str) -> &str {
    f.rsplit_once('/').map_or("", |(d, _)| d)
}

/// 정확한 읽개를 못 돌리는 까닭의 갈래 — 알림 글이 갈래마다 다르다
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Why {
    /// 도구(code-lanes-golite · node · python3 · code-lanes-rsyn · php)가 없음
    Tool,
    /// 읽개 폴더(readers/…)를 못 찾음
    Readers,
    /// 읽개가 쓸 꾸러미(readers/ts 의 typescript · readers/php 의 nikic/php-parser)가 없음
    Package,
    /// 설정 파일(go.mod · tsconfig.json · Cargo.toml)이 하나도 없음 — 도구가 있어도 정확한 읽개는 아무 파일도 읽지 않는다
    Config,
    /// 이름에 탭이나 줄바꿈이 든 파일이 있음 — 읽개의 표에 다른 파일의 줄로 섞인다(Odd)
    Name,
}

/// 정확한 읽개를 못 돌리는 까닭 — 갈래, 무엇이 없나(그 언어 파일 수와 함께), 받는 법(비면 없음)
struct Missing {
    why: Why,
    what: String,
    how: String,
}

impl Missing {
    /// 구멍 줄에 적는 까닭 — 무엇이 있으면 정확한 읽개가 도는가(ASCII 영어)
    fn needs(&self, lang: Lang) -> &'static str {
        match (self.why, lang) {
            (Why::Name, _) => "a file name contains a tab or line break; rename that file",
            (Why::Config, Lang::Go) => "there is no go.mod",
            (Why::Config, Lang::Ts) => "there is no tsconfig.json",
            (Why::Config, _) => "there is no Cargo.toml",
            (Why::Tool, Lang::Go) => "it needs code-lanes-golite next to code-lanesd",
            (Why::Tool, Lang::Ts) => "it needs Node.js 18 or newer on PATH",
            (Why::Tool, Lang::Py) => "it needs Python 3.8 or newer on PATH",
            (Why::Tool, Lang::Php) => "it needs PHP 8.1 or newer on PATH",
            (Why::Tool, _) => "it needs code-lanes-rsyn next to code-lanesd",
            (Why::Readers | Why::Package, _) => "its readers folder is missing or incomplete; run `code-lanes doctor`",
        }
    }

    fn note(&self, lang: Lang, fallback: bool) -> String {
        let how = if self.how.is_empty() { String::new() } else { kof(" — 받는 법: {}", &[&self.how]) };
        match (fallback, self.why) {
            (false, _) => kof("{} {} 선을 비웠다{}", &[&self.what, &lang.name(), &how]),
            // 설정이 없으면 도구를 깔아도 정확한 읽개는 0 이다 — '정확한 읽개보다 선이 적다' 가 아니다
            (true, Why::Config) => kof("{} 정확한 읽개도 읽지 않으므로 문법 읽개(code-lanes-tsread)로 읽었다", &[&self.what]),
            (true, Why::Tool | Why::Readers | Why::Package | Why::Name) => kof("{} 문법 읽개(code-lanes-tsread)로 대신 읽었다(정확한 읽개보다 선이 적다){}", &[&self.what, &how]),
        }
    }
}

/// 이 언어의 정확한 읽개를 못 돌리는 까닭(없으면 None). n = 그 언어 파일 수(알림 글에만 쓴다).
/// 설정이 없는 것(go.mod · tsconfig.json · Cargo.toml 이 하나도 없음)도 읽개가 아무것도 읽지 않으니 못 돌리는 것으로 본다.
/// 설정을 도구보다 먼저 본다 — 둘 다 없을 때 도구를 깔라고 하면 깔아도 선이 늘지 않는다.
fn missing(o: &Opts, lang: Lang, all: &[String], n: usize) -> Option<Missing> {
    let m = |why: Why, what: String, how: &str| Some(Missing { why, what, how: how.to_string() });
    let dir = readers::find_readers(o.readers.as_deref());
    let no_dir = |name: &str, sub: &str| m(Why::Readers, kof("{} 파일 {}개를 읽을 readers/{} 를 못 찾아", &[&name, &n, &sub]), &kof("--readers 나 CODE_LANES_READERS 로 알려 준다", &[]));
    // 프로젝트 안의 도구를 안 쓴 것이면 '없다' 대신 그렇다고 알린다
    let unusable = |tool: Tool, found: Option<PathBuf>, gone: String, how: &str| match found {
        None => m(Why::Tool, gone, how),
        Some(p) => {
            let (env, name) = tool.names();
            m(Why::Tool, kof("{} 파일 {}개를 읽을 {}({})이 프로젝트 안의 것이라 쓰지 않아", &[&lang.name(), &n, &name, &p.display()]), &kof("서버를 띄우는 환경의 {} 에 프로젝트 밖의 것을 적는다", &[&env]))
        }
    };
    match lang {
        Lang::Go => {
            if readers::go_mod_dirs(all).is_empty() {
                return m(Why::Config, kof("Go 파일 {}개가 있지만 go.mod 가 없어", &[&n]), "");
            }
            if let Err(found) = o.find(Tool::Golite) {
                return unusable(Tool::Golite, found, kof("Go 파일 {}개를 읽을 code-lanes-golite 가 없어", &[&n]), &kof("저장소의 readers/go 에서 `go build -o <code-lanesd 옆>/code-lanes-golite .`(--golite · CODE_LANES_GOLITE 로 알려 줘도 된다)", &[]));
            }
        }
        Lang::Ts => {
            if readers::ts_configs(all).is_empty() {
                return m(Why::Config, kof("TS 파일 {}개가 있지만 tsconfig.json 이 없어", &[&n]), "");
            }
            if let Err(found) = o.find(Tool::Node) {
                return unusable(Tool::Node, found, kof("TS 파일 {}개를 읽을 node 가 없어", &[&n]), &kof("Node.js 18 이상을 깐다(--node · CODE_LANES_NODE 로 알려 줘도 된다)", &[]));
            }
            let Some(dir) = dir else { return no_dir("TS", "ts") };
            let ts = dir.join("ts");
            if !ts.join("node_modules").join("ts6").is_dir() || !ts.join("node_modules").join("tsgo").is_dir() {
                return m(Why::Package, kof("TS 파일 {}개를 읽을 typescript 가 없어", &[&n]), &format!("`cd {} && npm install`", ts.display()));
            }
        }
        Lang::Py => {
            if let Err(found) = o.find(Tool::Python) {
                return unusable(Tool::Python, found, kof("Python 파일 {}개를 읽을 python3 가 없어", &[&n]), &kof("Python 3.8 이상을 깐다(--python · CODE_LANES_PYTHON 으로 알려 줘도 된다)", &[]));
            }
            if dir.is_none() {
                return no_dir("Python", "py");
            }
        }
        Lang::Rs => {
            if readers::cargo_roots(all).is_empty() {
                return m(Why::Config, kof("Rust 파일 {}개가 있지만 Cargo.toml 이 없어", &[&n]), "");
            }
            if let Err(found) = o.find(Tool::Rsyn) {
                return unusable(Tool::Rsyn, found, kof("Rust 파일 {}개를 읽을 code-lanes-rsyn 이 없어", &[&n]), &kof("저장소의 readers/rust 에서 `cargo build --release` 뒤 target/release/code-lanes-rsyn 을 code-lanesd 옆에(--rsyn · CODE_LANES_RSYN 으로 알려 줘도 된다)", &[]));
            }
            if dir.is_none() {
                return no_dir("Rust", "rust");
            }
        }
        Lang::Php => {
            if let Err(found) = o.find(Tool::Php) {
                return unusable(Tool::Php, found, kof("PHP 파일 {}개를 읽을 php 가 없어", &[&n]), &kof("PHP 8.1 이상을 깐다(--php · CODE_LANES_PHP 로 알려 줘도 된다)", &[]));
            }
            let Some(dir) = dir else { return no_dir("PHP", "php") };
            if !dir.join("php").join("vendor").join("autoload.php").is_file() {
                return m(Why::Package, kof("PHP 파일 {}개를 읽을 nikic/php-parser 가 없어", &[&n]), &format!("`cd {} && composer install`", dir.join("php").display()));
            }
        }
        Lang::Java | Lang::Tree => {}
    }
    None
}

/// 읽개 없이 컴파일러 참조(--refs)로만 선을 그리는 소스.
const REFS_ONLY: [&str; 1] = [".java"];

/// 문법 읽개가 줄을 내지 않는 파일 — 컴파일러 참조(--refs)가 맡은 Java. (TS 읽개가 읽는 .ts · .js 는 Lang::source 가 이미 뺀다)
fn tree_skips(f: &str, has_refs: bool) -> bool {
    has_refs && REFS_ONLY.iter().any(|e| f.ends_with(e))
}

const JS_FAMILY: [&str; 8] = [".js", ".jsx", ".mjs", ".cjs", ".ts", ".tsx", ".mts", ".cts"];

fn js_family(f: &str) -> bool {
    JS_FAMILY.iter().any(|e| f.ends_with(e))
}

/// 문법 읽개가 JS 로 이름을 잇는 파일 — JS 무리와, script 를 JS · TS 로 읽는 마크업(.vue · .svelte · .astro · .html)과 ArkTS(.ets). 모두 문법 읽개의 family js.
/// 이 파일이 줄을 내면 .ts · .js 를 곁으로 읽어야 `import x from './api'` · `<script src="app.js">` 가 이어진다.
fn js_context(f: &str) -> bool {
    let lower = f.to_ascii_lowercase();
    js_family(f) || [".vue", ".svelte", ".astro", ".ets", ".html", ".htm", ".xhtml"].iter().any(|e| lower.ends_with(e))
}

/// 문법 읽개에 넘길 (읽을 파일, 그 가운데 줄을 낼 파일). 줄 낼 파일이 없으면 None. 한 번 돌리기 · 띄워 둔 읽개가 함께 쓴다.
/// 컴파일러 참조(--refs)가 맡은 Java 와 정확한 읽개가 읽는 파일(TS 는 프로그램에 든 .ts · .js — Lang::source)은 줄 낼 파일에서 뺀다.
/// 줄 낼 파일에 JS 무리(.svelte · .html 포함, js_context)가 있으면 .ts · .js 들도 곁으로 읽어 가져온 이름을 찾게 한다(줄은 줄 낼 파일 것만).
/// away = 대신 읽는 언어 — 그 파일도 줄 낼 파일에 든다.
fn tree_lists<'a>(has_refs: bool, away: &Away, files: &'a [String]) -> Option<(Vec<&'a str>, Vec<&'a str>)> {
    let emit: Vec<&str> = files.iter().filter(|f| Lang::Tree.source(f, away) && !tree_skips(f, has_refs)).map(String::as_str).collect();
    if emit.is_empty() {
        return None;
    }
    let mut read: Vec<&str> = emit.clone();
    if emit.iter().any(|f| js_context(f)) {
        let have: std::collections::HashSet<&str> = emit.iter().copied().collect();
        read.extend(files.iter().map(String::as_str).filter(|f| js_family(f) && !have.contains(f)));
    }
    Some((read, emit))
}

/// 문법 읽개가 읽지 않는 파일 — 정확한 읽개 몫 .py · .go … 와 참조 몫, 그리고 코드가 아닌 파일(unread) — 있다는 것만 알려,
/// 경로를 그대로 적은 가져오기(Dockerfile 의 `COPY app.py` · `COPY settings.cfg` 등)가 그 파일에 닿게 한다.
/// 읽지 않는 파일에는 `/` 를 붙인다 — 읽개가 모듈 · 머리 이름(`#include <version>` · `require('fs')`)을 그런 파일에 잇지 않게.
fn tree_paths(read: &[&str], files: &[String], unread: &[String]) -> Vec<String> {
    let read: std::collections::HashSet<&str> = read.iter().copied().collect();
    let code = files.iter().filter(|f| !read.contains(f.as_str())).cloned();
    code.chain(unread.iter().filter(|f| !read.contains(f.as_str())).map(|f| format!("/{f}"))).collect()
}

/// 문법 읽개가 줄을 내는 JS 무리 파일(.mjs · .cjs · .svelte · .html 등, js_context)이 있나. 그 줄은 곁으로 읽은 .ts · .js 의 정의를 가리키므로
/// (한 TS 저장소: 새로 그린 선 3245 가운데 2738 이 .ts 로) 그 파일이 바뀌어도 문법 읽개를 다시 돌려야 묵은 선이 남지 않는다.
fn tree_reads_js(files: &[String], away: &Away) -> bool {
    files.iter().any(|f| js_context(f) && Lang::Tree.source(f, away))
}

/// 바뀐 파일들로 다시 돌릴 읽개(언어 차례)와, 다시 읽을 수 없어 선이 마지막 색인 그대로인 파일.
fn affected(changed: &[String], has_refs: bool, tree_js: bool, away: &Away) -> (Vec<Lang>, Vec<String>) {
    let tree_ctx = |l: &Lang, f: &str| *l == Lang::Tree && tree_js && js_family(f);
    let langs = Lang::ALL.into_iter().filter(|l| changed.iter().any(|f| (l.touches(f, away) && !(*l == Lang::Tree && tree_skips(f, has_refs))) || tree_ctx(l, f))).collect();
    let stale = changed.iter().filter(|f| has_refs && REFS_ONLY.iter().any(|e| f.ends_with(e))).cloned().collect();
    (langs, stale)
}

/// 읽개를 다시 돌릴지 따질 바뀐 파일 — 확장자 없는 파일 가운데 셸 스크립트인 적이 없는 것(LICENSE · VERSION · 자료)은 뺀다.
fn touching(changed: &[String], before: &[String], after: &[String]) -> Vec<String> {
    let listed = |list: &[String], f: &String| list.iter().any(|x| x == f);
    changed.iter().filter(|f| !readers::by_first_line(f) || listed(before, f) || listed(after, f)).cloned().collect()
}

/// 코드 파일이 늘거나 줄면 문법 읽개도 다시 — 읽지 않는 파일(.py · .go …)도 경로로 적은 가져오기의 대상이라(tree_paths),
/// 있는 파일 목록이 바뀌면 다시 이어야 지운 파일로 가는 선이 남지 않는다.
fn with_listing(mut langs: Vec<Lang>, before: &[String], after: &[String]) -> Vec<Lang> {
    if before != after {
        langs.push(Lang::Tree);
    }
    langs
}

/// 바탕 그래프에서 지금 목록에 없는 파일(지운 파일)의 원 · 정의와 그것에 닿는 선을 뺀다.
fn prune(graph: &Value, keep: &std::collections::HashSet<&str>) -> Value {
    let arr = |k: &str| graph[k].as_array().map_or(&[][..], Vec::as_slice);
    let (kept, gone): (Vec<&Value>, Vec<&Value>) = arr("nodes").iter().partition(|n| n["source_file"].as_str().is_none_or(|f| keep.contains(f)));
    let gone: std::collections::HashSet<&str> = gone.iter().filter_map(|n| n["id"].as_str()).collect();
    let touches = |l: &Value| ["source", "target"].iter().any(|k| l[k].as_str().is_some_and(|id| gone.contains(id)));
    let mut out = serde_json::Map::new();
    for (k, v) in graph.as_object().into_iter().flatten() {
        let v = match k.as_str() {
            "nodes" => Value::Array(kept.iter().map(|n| (*n).clone()).collect()),
            "links" => Value::Array(arr("links").iter().filter(|l| !touches(l)).cloned().collect()),
            _ => v.clone(),
        };
        out.insert(k.clone(), v);
    }
    Value::Object(out)
}

/// 파일 도장(바뀐 시각 ns, 크기).
type Stamp = (i64, u64);
/// 아직 모르는 폴더 도장 — 어느 진짜 도장과도 다르다(Tree::listed_after)
const UNSEEN: Stamp = (i64::MIN, 0);

/// 가장 나중에 고친 파일의 바뀐 시각(ns, 0 이면 모름) — CODE_LANES_TIMING 의 시간표 기준
static EDIT_AT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

fn mark_edit(at: Option<i64>) {
    EDIT_AT.store(at.unwrap_or(0), Ordering::Relaxed);
}

/// 글 덩어리 그래프(`textgraph`)로 쥘 크기(노드 + 선) — 이 수 이상이면 다시 짓는 차례를 Value 나무 대신 글로 바로 모은다(textasm). 선 값을 고침 사이에 쥐는 윗선(`ahead_max` 의 기본값)과 같다.
/// CODE_LANES_STORE=text 면 늘 글로, value 면 늘 Value 로(앞뒤 견줌 · 시험).
const TEXT_MIN: usize = 400_000;

fn text_wanted(size: usize) -> bool {
    static MODE: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    MODE.get_or_init(|| match std::env::var("CODE_LANES_STORE").as_deref() {
        Ok("text") => Some(true),
        Ok("value") => Some(false),
        _ => None,
    })
    .unwrap_or(size >= TEXT_MIN)
}

/// 놓였으나 운영체제에 안 돌아간 힙을 돌려준다. 짓기(emit)와 그 뒤 지도 · 색인 만들기는 실이 달라 glibc 구역도 달라서, 앞 일이 놓은 쪽을 뒤 일이 못 쓰고 새로 받는다 —
/// 처음 지을 때 일이 끝날 때마다 돌려주면 꼭대기가 일들의 값을 더한 것이 되지 않고 가장 큰 일 하나의 값이 된다. 고침 반영의 보이는 길에는 부르지 않는다(구역마다 잠그며 도는 시간이 얹힌다). 쓴 뒤의 일에서는 힙이 클 때만 부른다(daemon).
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn trim_heap() {
    // SAFETY: 할당기에 놓인 쓰지 않는 쪽을 돌려 달라고 할 뿐이다
    unsafe { libc::malloc_trim(0) };
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn trim_heap() {}

/// 놀 때 — 이 프로세스에 걸린 "고쳐지지 않은 파일 쪽"(실행 파일 · 공유 라이브러리의 코드 · 읽기 전용 자료)을 상주 메모리에서 뗀다.
/// 쓰는 쪽(`MADV_DONTNEED`)은 이 프로세스의 쪽표만 비우고 파일 내용은 운영체제의 쪽 캐시에 그대로 있어, 다시 쓰면 작은 쪽 오류로 곧 돌아온다.
/// 쓰기가 되는 자리 · 고친 자국이 있는 자리(RELRO 처럼 읽기 전용이 됐지만 이미 쓴 쪽, `Anonymous` · `*_Dirty` 가 0 이 아닌 자리)는 건드리지 않는다 — 내용을 잃기 때문이다.
/// 돌려주는 값: 뗀 킬로바이트(상주 기준) 합.
#[cfg(target_os = "linux")]
pub fn drop_file_pages() -> usize {
    let Ok(smaps) = std::fs::read_to_string("/proc/self/smaps") else { return 0 };
    let (mut total, mut cur): (usize, Option<(usize, usize)>) = (0, None);
    let (mut clean, mut rss) = (true, 0usize);
    let flush = |cur: &mut Option<(usize, usize)>, clean: bool, rss: usize, total: &mut usize| {
        if let Some((a, b)) = cur.take().filter(|_| clean && rss > 0) {
            // SAFETY: 쓸 수 없는 파일 쪽(고친 자국 없음)의 이 프로세스 쪽표만 비운다 — 내용은 파일에 있고 다시 쓰면 파일에서 올라온다
            if unsafe { libc::madvise(a as *mut libc::c_void, b - a, libc::MADV_DONTNEED) } == 0 {
                *total += rss;
            }
        }
    };
    for line in smaps.lines() {
        let mut w = line.split_whitespace();
        let first = w.next().unwrap_or("");
        if let Some((lo, hi)) = first.split_once('-').filter(|(l, h)| !l.is_empty() && !h.is_empty() && l.bytes().chain(h.bytes()).all(|c| c.is_ascii_hexdigit())) {
            flush(&mut cur, clean, rss, &mut total);
            let (perms, _off, _dev, inode, path) = (w.next().unwrap_or(""), w.next(), w.next(), w.next().unwrap_or("0"), w.next().unwrap_or(""));
            let readonly_file = perms.starts_with("r-") && inode != "0" && path.starts_with('/');
            cur = match (readonly_file, usize::from_str_radix(lo, 16), usize::from_str_radix(hi, 16)) {
                (true, Ok(a), Ok(b)) if b > a => Some((a, b)),
                _ => None,
            };
            (clean, rss) = (true, 0);
        } else if cur.is_some() {
            let kb = w.next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            match first {
                "Rss:" => rss = kb,
                "Anonymous:" | "Private_Dirty:" | "Shared_Dirty:" | "Swap:" if kb > 0 => clean = false,
                _ => {}
            }
        }
    }
    flush(&mut cur, clean, rss, &mut total);
    total
}

#[cfg(not(target_os = "linux"))]
pub fn drop_file_pages() -> usize {
    0
}

/// glibc 구역(arena) 수 윗선 — 구역은 부르는 실마다 따로 생겨 서로 놓은 쪽을 못 쓰고 따로 쥔다. 큰 저장소(1만 4천 파일)에서는 놀 때 쓰는 값 위로 약 130MB 가
/// 구역에 남고, 4 로 묶으면 그 가운데 60~100MB 가 돌아온다. 하지만 실이 여럿 도는 데몬에서는 구역끼리 기다리는 값이 늘어
/// graphql-js 고침 반영이 약 0.05초(0.35 → 0.40초, 번갈아 잰 두 쌍) 느려져서 **기본은 건드리지 않고**, 쓰는 쪽이 `CODE_LANES_ARENA_MAX=4` 처럼 켠다.
/// glibc 자신의 MALLOC_ARENA_MAX 가 있으면 쓰는 사람의 뜻이라 그것을 따르고(None), CODE_LANES_ARENA_MAX 가 없거나 0 · 음수 · 못 읽는 값이면 건드리지 않는다(None).
pub fn arena_limit(glibc: Option<&str>, ours: Option<&str>) -> Option<i32> {
    if glibc.is_some() {
        return None;
    }
    ours?.trim().parse::<i32>().ok().filter(|n| *n > 0)
}

/// 데몬이 줄기를 만들기 전에 한 번 부른다 — 이 프로세스의 구역 수만 묶는다(읽개 프로세스는 그대로).
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn limit_arenas() {
    let (glibc, ours) = (std::env::var("MALLOC_ARENA_MAX").ok(), std::env::var("CODE_LANES_ARENA_MAX").ok());
    if let Some(n) = arena_limit(glibc.as_deref(), ours.as_deref()) {
        // SAFETY: 할당기의 값 하나를 바꿀 뿐이다 — 아직 실이 하나일 때 부른다
        unsafe { libc::mallopt(libc::M_ARENA_MAX, n) };
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn limit_arenas() {}

/// 투명 큰 쪽(THP)을 이 프로세스와 그 자식(읽개 node · tsgo · 문법 읽개 …)에게 끈다 — 커널 설정이 `always` 이고 비어 있는 큰 쪽이 있으면 힙이 2MB 쪽으로 잡혀,
/// 조금만 쓰는 프로세스도 상주 메모리가 부풀고 놀 때도 그만큼 쥔다(같은 일의 처음 짓기 최고가 prompt-toolkit 203 → 129MB, 짓는 시간은 약 8% 늘었다).
/// 큰 쪽이 모자란 때(여유 메모리가 조각난 서버)는 켜도 안 잡혀 차이가 안 보인다. 끄면 쪽 하나(4KB)씩이라 짓는 시간이 조금 늘 수 있다.
/// `CODE_LANES_THP=1` 이면 건드리지 않는다. 한 번 걸면 fork · execve 뒤에도 이어진다 — 데몬이 줄기를 만들기 전에 부른다.
#[cfg(target_os = "linux")]
pub fn limit_thp() {
    if std::env::var("CODE_LANES_THP").is_ok_and(|v| v.trim() == "1") {
        return;
    }
    // SAFETY: 이 프로세스의 플래그 하나(PR_SET_THP_DISABLE)만 바꾼다
    unsafe { libc::prctl(libc::PR_SET_THP_DISABLE, 1, 0, 0, 0) };
}

#[cfg(not(target_os = "linux"))]
pub fn limit_thp() {}

/// 이 프로세스의 지금 상주 메모리(MB). 못 읽으면 0
pub fn resident_mb() -> u64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("VmRSS:").and_then(|r| r.split_whitespace().next()?.parse::<u64>().ok()))).unwrap_or(0) / 1024
}

/// CODE_LANES_TIMING 이 있으면 고친 파일이 바뀐 때부터 지금까지 몇 ms 인지 찍는다 — 고친 뒤 반영의 단계별 시간표(재는 틀이 읽는다).
pub fn lap(what: &str) {
    let at = EDIT_AT.load(Ordering::Relaxed);
    if at == 0 || std::env::var_os("CODE_LANES_TIMING").is_none() {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as i64);
    eprintln!("watch {what} +{}ms", (now - at) / 1_000_000);
    // CODE_LANES_TIMING=mem — 단계마다 이 프로세스의 지금 · 가장 높았던 상주 메모리(MB)도 적는다(고친 뒤 반영의 메모리 길 재기)
    if std::env::var("CODE_LANES_TIMING").is_ok_and(|v| v == "mem") {
        if what == "seen" {
            let _ = std::fs::write("/proc/self/clear_refs", "5"); // 고침마다 최고값(VmHWM)을 다시 잡는다
        }
        let kb = |key: &str| std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix(key).and_then(|r| r.split_whitespace().next()?.parse::<u64>().ok()))).unwrap_or(0);
        eprintln!("mem {what} {} {}", kb("VmRSS:") / 1024, kb("VmHWM:") / 1024);
    }
}

/// CODE_LANES_TIMING 이 있으면 이 프로세스가 처음 이 표식을 부른 때부터 지금까지 몇 ms 인지 찍는다 — 처음 짓기의 단계별 시간표(고친 뒤 반영의 `lap` 은 고친 파일 기준, 이것은 짓기 시작 기준).
/// 처음 부른 곳(감시를 띄운 때)이 0 이다. 아무것도 바꾸지 않는다.
pub fn phase(what: &str) {
    if std::env::var_os("CODE_LANES_TIMING").is_none() {
        return;
    }
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let t = START.get_or_init(std::time::Instant::now).elapsed().as_millis();
    eprintln!("phase {what} +{t}ms");
}

fn stamp_of(p: &Path) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(p).ok()?;
    Some((m.mtime() * 1_000_000_000 + m.mtime_nsec(), m.size()))
}

fn stamps(root: &Path, all: &[String]) -> std::collections::HashMap<String, Stamp> {
    all.iter().filter_map(|f| stamp_of(&root.join(f)).map(|s| (f.clone(), s))).collect()
}

/// 파일이 든 폴더들과 뿌리의 도장 — 새 파일 · 지운 파일 · 이름 바꾸기는 폴더 도장을 바꾼다(그때만 목록을 다시 뽑는다).
/// 뿌리는 파일이 없어도 본다 — 비었거나 지워졌던 저장소에 파일이 다시 생긴 것을 RELIST 까지 기다리지 않게.
fn dir_stamps(root: &Path, all: &[String]) -> std::collections::HashMap<String, Stamp> {
    let dirs: std::collections::BTreeSet<&str> = all.iter().map(|f| f.rsplit_once('/').map_or("", |(d, _)| d)).chain([""]).collect();
    dirs.into_iter().filter_map(|d| stamp_of(&root.join(d)).map(|s| (d.to_string(), s))).collect()
}

/// 고친 · 새 · 지운 파일(차례대로).
fn diff(before: &std::collections::HashMap<String, Stamp>, after: &std::collections::HashMap<String, Stamp>) -> Vec<String> {
    let mut out: Vec<String> = after.iter().filter(|(f, s)| before.get(*f) != Some(s)).map(|(f, _)| f.clone()).chain(before.keys().filter(|f| !after.contains_key(*f)).cloned()).collect();
    out.sort();
    out
}

/// 파일 → 그 파일의 줄들
type ByFile = std::collections::HashMap<String, String>;

/// 정의 목록(code-lanes-tsread defs)을 파일마다. defs = 정의 줄, local = 같은 파일 안 부름 줄(새 띄우기만).
#[derive(Default, Clone)]
struct Defs {
    defs: ByFile,
    local: ByFile,
}

/// 첫 칸(파일)으로 묶는다
fn by_file(tsv: &str) -> ByFile {
    let mut out = ByFile::new();
    for row in tsv.lines() {
        let file = row.split('\t').next().unwrap_or("");
        let e = out.entry(file.to_string()).or_default();
        e.push_str(row);
        e.push('\n');
    }
    out
}

/// 문법 읽개가 없으면 빈 표와 알림.
fn read_defs(o: &Opts, files: &[String], run: &readers::Run) -> (Defs, Vec<String>) {
    if files.is_empty() {
        return (Defs::default(), Vec::new());
    }
    let Some(bin) = o.tool_for(Tool::Tsread) else {
        return (Defs::default(), vec![kof("code-lanes-tsread(문법 읽개)가 없어 찾기 이름이 선이 닿는 정의뿐이다 — 받는 법: 이 저장소 맨 위에서 `cargo build --release -p code-lanes-tsread` 뒤 target/release/code-lanes-tsread 를 code-lanesd 옆에", &[])]);
    };
    let (tsv, local, notes) = readers::tree_defs(&o.root, files, &bin, run, o.server);
    (Defs { defs: by_file(&tsv), local: by_file(&local) }, notes)
}

/// 정의 목록 — 띄워 둔 문법 읽개(live)가 있으면 그에게 먼저 묻고(질의를 다시 컴파일하지 않는다), 못 내면 한 번 돌린다. 읽개는 그대로 돌려 준다.
fn defs_via(o: &Opts, files: &[String], mut live: Running, run: &readers::Run) -> ((Defs, Vec<String>), Running) {
    if let Some((tsv, local, notes)) = live.as_mut().and_then(|l| l.defs_of(files, run)) {
        return ((Defs { defs: by_file(&tsv), local: by_file(&local) }, notes), live);
    }
    (read_defs(o, files, run), live)
}

/// 파일 차례대로 이은 표
fn joined_defs(by_file: &ByFile, files: &[String]) -> String {
    files.iter().filter_map(|f| by_file.get(f)).map(String::as_str).collect()
}

/// 파일 하나 몫을 갈아 끼운다(빈 글이면 뺀다). 달라졌으면 true.
fn swap_part(by_file: &mut ByFile, file: &str, new: String) -> bool {
    if by_file.get(file).map_or("", String::as_str) == new {
        return false;
    }
    if new.is_empty() {
        by_file.remove(file);
    } else {
        by_file.insert(file.to_string(), new);
    }
    true
}

/// 설정 밖이라 정확한 읽개가 읽지 않는 파일은 문법 읽개가 읽는다(Away::outside) — 조용히 넘기지 않고 알린다(없으면 빈 목록)
fn outside_note(root: &Path, lang: Lang, away: &Away, files: &[String]) -> Vec<String> {
    let outside = files.iter().filter(|f| lang.source(f, away) && away.outside(lang, f) && readers::tree_text(&root.join(f))).count();
    let place = match lang {
        Lang::Go => kof("go.mod 이 든 폴더", &[]),
        Lang::Ts => kof("tsconfig 들이 담는 파일", &[]),
        _ => kof("Cargo.toml 이 든 폴더", &[]),
    };
    if outside == 0 { Vec::new() } else { vec![kof("{} 파일 {}개가 {} 밖에 있어 정확한 읽개가 읽지 않으므로 문법 읽개(code-lanes-tsread)로 읽었다", &[&lang.name(), &outside, &place])] }
}

/// 한 언어의 읽개를 돌린 쓰임 표들과 알림. 읽개 · 도구가 없으면 표 없이 알림만 — 문법 읽개가 대신 읽으면(away) 그 알림, 아니면 선을 비웠다는 알림.
pub fn run_lang(o: &Opts, lang: Lang, away: &Away, all: &[String], files: &[String], unread: &[String], run: &readers::Run) -> Result<(Vec<String>, Vec<String>), String> {
    run_lang_early(o, lang, away, all, files, unread, run, None)
}

/// run_lang — early 가 있으면 엔진이 도는 언어(지금은 Rust)가 엔진에 묻기 전에 문법만 읽은 표 · 알림을 한 번 넘긴다(두 빠르기). 결과는 early 가 없을 때와 같다.
#[allow(clippy::too_many_arguments)] // run_lang 의 몫에 early
pub fn run_lang_early(o: &Opts, lang: Lang, away: &Away, all: &[String], files: &[String], unread: &[String], run: &readers::Run, early: Option<readers::Early<'_>>) -> Result<(Vec<String>, Vec<String>), String> {
    let n = files.iter().filter(|f| lang.source(f, away)).count();
    if n == 0 {
        return Ok((Vec::new(), Vec::new()));
    }
    // 대신 읽은 파일 수는 문법 읽개가 글로 보고 읽는 것만(동영상 .ts 처럼 글이 아닌 파일은 문법 읽개도 읽지 않는다)
    let n = if away.has(lang) { files.iter().filter(|f| lang.source(f, away) && readers::tree_text(&o.root.join(f))).count() } else { n };
    if let Some(why) = away.missing(o, lang, all, n) {
        return Ok((Vec::new(), if n == 0 { Vec::new() } else { vec![why.note(lang, away.has(lang))] }));
    }
    let head = outside_note(&o.root, lang, away, files);
    let root = o.root.as_path();
    let dir = readers::find_readers(o.readers.as_deref());
    // 도구 · 읽개 폴더는 missing 이 이미 보았다 — 여기서 없으면 그 사이에 사라진 것
    let gone = |what: &str| Err(kof("{} 읽개의 {} 를 못 찾음", &[&lang.name(), &what]));
    let (tables, mut notes) = match lang {
        Lang::Go => match o.tool_for(Tool::Golite) {
            None => return gone("code-lanes-golite"),
            Some(bin) => readers::go_sites(root, all, &bin, &readers::go_cache(o.go_cache.as_deref()), o.server.then_some(root), run)?,
        },
        Lang::Ts => match (o.tool_for(Tool::Node), dir) {
            (Some(node), Some(dir)) => {
                let Some(own) = away.ts.clone().or_else(|| ask_ts(o, all, run)) else { return gone("node · readers/ts") };
                let (tables, mut notes) = readers::ts_sites(root, &own, &node, &dir, o.server.then_some(root), run);
                if own.leaves.is_empty() && away.ts.is_none() {
                    notes.push(kof("TS 파일 {}개가 있지만 어느 tsconfig 에도 들지 않아 TS 선을 비웠다", &[&n])); // 대신 읽을 문법 읽개도 없다
                }
                (tables, notes)
            }
            _ => return gone("node · readers/ts"),
        },
        Lang::Py => match (o.tool_for(Tool::Python), dir) {
            (Some(python), Some(dir)) => {
                let ty = o.ty_from(&dir);
                let (tables, mut notes) = readers::py_sites(root, files, &python, &dir, ty.as_ref().ok().and_then(Option::as_deref), o.server.then_some(root), run);
                if let Err(file) = &ty {
                    notes.push(kof("Python: {} 때문에 ty 를 묻지 않았다 — 이런 설정은 저장소가 고른 프로그램을 실행시킬 수 있다", &[&file.display()]));
                }
                (tables, notes)
            }
            _ => return gone("python3 · readers/py"),
        },
        Lang::Rs => match (o.tool_for(Tool::Rsyn), dir) {
            (Some(rsyn), Some(dir)) => {
                let python = o.tool_for(Tool::Python);
                let ra = o.tool_for(Tool::Ra);
                readers::rust_sites_early(root, all, &rsyn, &dir, python.as_deref(), ra.as_deref(), o.server.then_some(root), run, early) // Cargo.toml 이 필요해 전체 목록
            }
            _ => return gone("code-lanes-rsyn · readers/rust"),
        },
        Lang::Tree => {
            let Some((read, emit)) = tree_lists(o.java_elsewhere(), away, files) else { return Ok((Vec::new(), Vec::new())) };
            match o.tool_for(Tool::Tsread) {
                None => (Vec::new(), vec![kof("파일 {}개를 읽을 code-lanes-tsread(문법 읽개)가 없어 그 선을 비웠다 — 받는 법: 이 저장소 맨 위에서 `cargo build --release -p code-lanes-tsread` 뒤 target/release/code-lanes-tsread 를 code-lanesd 옆에", &[&emit.len()])]),
                Some(bin) => readers::tree_sites(root, &read, &emit, &tree_paths(&read, files, unread), &bin, run),
            }
        }
        Lang::Java => match &o.java_cp {
            None => (Vec::new(), Vec::new()), // Java 는 --refs 나 문법 읽개 몫
            Some(cp) => crate::java::sites(root, files, crate::java::find_java(o.java.as_deref()).as_deref(), dir.as_deref(), cp, run),
        },
        Lang::Php => match (o.tool_for(Tool::Php), dir) {
            (Some(php), Some(dir)) => readers::php_sites(root, files, &php, &dir, o.server.then_some(root), run),
            _ => return gone("php · readers/php"),
        },
    };
    notes.splice(0..0, head);
    Ok((tables, notes))
}

/// 컴파일러 참조(--refs)로 만든 바탕 그래프와 종류별 수. 참조가 없으면 파일 원만.
pub fn base(o: &Opts, files: &[String]) -> Result<(Value, Vec<(String, usize)>), String> {
    let parts: Vec<Value> = o
        .refs
        .iter()
        .map(|p| std::fs::read(p).map_err(|e| format!("{p}: {e}")).and_then(|b| serde_json::from_slice(&b).map_err(|e| format!("{p}: {e}"))))
        .collect::<Result<_, _>>()?;
    let (defs, refs) = refgraph::concat(parts);
    let read = |p: &str| std::fs::read(o.root.join(p)).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    // Java 읽개가 맡으면 참조의 Java 줄은 버린다(두 번 그리지 않게) — Java 파일 원은 assemble 이 붙인다
    let no_java: Vec<String>;
    let files = if o.java_owned() && !refs.is_empty() {
        no_java = files.iter().filter(|f| !f.ends_with(".java")).cloned().collect();
        &no_java[..]
    } else {
        files
    };
    Ok(if refs.is_empty() { (json!({"nodes": refgraph::file_nodes(files), "links": []}), Vec::new()) } else { refgraph::build(files, &defs, &refs, o.rules, read) })
}

/// 바탕 그래프에 쓰임 표들을 더해 graph.json 을 만든다. 바탕에 없는 파일(새 파일)도 원으로 넣는다.
/// defs = 정의 목록(code-lanes-tsread defs) — 모든 함수 · 메서드 · 클래스가 찾기 이름(source_location · `_callable`)이 되게 맞춰 넣는다(refgraph::add_defs).
/// local = 같은 파일 안 부름(새 띄우기만) — links 와 따로 local_links 에 담는다(refgraph::local_links).
/// tables = (문법 읽개 표인가, 쓰임 표) — 한 번에 넘겨야 설정 · 모듈이 겹친 줄이 두 번 그려지지 않고, 문법 읽개 줄이 다른 읽개 몫 파일을
/// 가리키면 그 읽개가 만든 정의 줄 없는 원으로 잇는다(그 이름의 정의가 하나일 때 — refgraph::sites).
#[allow(clippy::too_many_arguments)] // 그래프 한 벌을 이루는 몫들 — once · watch 가 같은 차례로 넘긴다
pub fn assemble(mut graph: Value, mut kinds: Vec<(String, usize)>, files: &[String], unread: &[String], tables: &[(bool, &str)], defs: &str, local: &str, read_by: Option<&Value>, notes: &[String], commit: &str, server: bool) -> Result<(Value, Vec<(String, usize)>), String> {
    let have: crate::xref::FxSet<&str> = files.iter().map(String::as_str).collect();
    let may: crate::xref::FxSet<&str> = unread.iter().map(String::as_str).collect();
    let (nodes, links) = refgraph::sites(&have, &may, tables, defs, &mut kinds, server);
    lap("assemble:sites");
    let known: std::collections::HashSet<String> = graph["nodes"].as_array().into_iter().flatten().filter_map(|n| n["id"].as_str().map(String::from)).collect();
    let missing: Vec<String> = files.iter().filter(|f| !known.contains(f.as_str())).cloned().collect();
    let new = refgraph::file_nodes(&missing).into_iter().chain(nodes.into_iter().filter(|x| !x["id"].as_str().is_some_and(|i| known.contains(i))));
    graph["nodes"].as_array_mut().ok_or("nodes")?.extend(new);
    graph["links"].as_array_mut().ok_or("links")?.extend(links);
    if !defs.is_empty() {
        let got = refgraph::add_defs(&mut graph, &have, defs, server);
        eprintln!("{}", trf("정의 목록: 선이 닿는 정의에 자리를 단 것 {} · 새 정의 원 {} · 이름이 겹쳐 못 고른 것 {}", &[&got.matched, &got.added, &got.ambiguous]));
    }
    lap("assemble:defs");
    // 읽지 않는 파일은 파일 원만 — 읽개의 줄이 여기서 나오거나 그 안의 이름을 가리키지는 않는다
    let quiet: Vec<String> = unread.iter().filter(|f| !known.contains(f.as_str())).cloned().collect();
    graph["nodes"].as_array_mut().ok_or("nodes")?.extend(refgraph::unread_nodes(&quiet));
    // 빈 것은 열쇠도 두지 않는다 — 옛 명령의 graph.json 바이트가 그대로여야 한다
    let same_file = refgraph::local_links(&graph, local);
    lap("assemble:local");
    if !same_file.is_empty() {
        graph["local_links"] = json!(same_file);
    }
    if let Some(by) = read_by {
        graph["read_by"] = by.clone();
    }
    // 새 띄우기만: 색인이 더 엄한 규칙을 쓰라는 표시와 타입 · 상수 · 칸 쓰임(지도 선이 아니다)
    if server {
        graph["server_build"] = json!(true);
        let uses = refgraph::use_links(&have, tables);
        lap("assemble:uses");
        if !uses.is_empty() {
            graph["use_links"] = json!(uses);
        }
    }
    graph["built_at_commit"] = json!(commit);
    let (gaps, notes): (Vec<&String>, Vec<&String>) = notes.iter().partition(|n| n.starts_with(GAP));
    if !notes.is_empty() {
        graph["index_notes"] = json!(notes); // 답이 모자란 까닭(읽개 없음 · 표준 타입 없음 …) — 조용히 넘기지 않는다
    }
    // 구멍 줄은 새 띄우기의 답만 쓴다 — 옛 명령의 graph.json 바이트는 그대로다
    if server && !gaps.is_empty() {
        let mut seen = std::collections::BTreeSet::new();
        graph["read_gaps"] = json!(gaps.into_iter().filter(|g| seen.insert(g.as_str())).collect::<Vec<_>>());
    }
    Ok((graph, kinds))
}

/// 메모리의 그래프로 지도 · 색인을 미리 만들어 두는 쪽(서버). 다시 짓는 차례의 graph.json 을 쓰는 동안 함께 돈다 —
/// 지도 · 색인이 쓰고 난 파일을 다시 읽어 만드는 시간(색인은 고친 뒤 보이기까지의 가장 긴 몫)이 쓰기와 겹친다.
pub trait Ahead: Send + Sync {
    /// 그래프로 만든다. 지금 올라간 규칙이 없으면 None(처음 짓는 저장소의 자동 초안). with_map = 지도도 만들지 — 손 규칙은 쓰기가 이미 미리 만든다.
    /// memo = 지도 서버가 저장소마다 들고 있는 것(짓기 자물쇠 안) — 지도를 만들 때만 쓴다. 있으면 도장이 그대로인 파일은 다시 읽지 않는다.
    fn prepare(&self, graph: Doc<'_>, with_map: bool, memo: Option<&mut crate::links::Memo>) -> Option<Box<dyn Prepared>>;
}

/// 쓰는 쪽이 들고 있는 그래프 — Value 나무(작은 그래프) 또는 글 덩어리(큰 그래프, `textgraph`). 지도 · 색인은 둘 다 같은 답을 낸다.
#[derive(Clone, Copy)]
pub enum Doc<'a> {
    Value(&'a Value),
    Text(&'a crate::textgraph::TextGraph),
}

impl Doc<'_> {
    /// 노드 + 선 수
    pub fn size(&self) -> usize {
        match self {
            Doc::Value(g) => g["nodes"].as_array().map_or(0, Vec::len) + g["links"].as_array().map_or(0, Vec::len),
            Doc::Text(t) => t.size(),
        }
    }
}

/// 미리 만든 것 — 도장이 정해져야 기억에 올릴 수 있다(열쇠가 graph.json 의 수정 시각 · 크기를 담는다).
pub trait Prepared: Send {
    /// 임시 파일에 다 썼다 — 이름을 바꾸기 전에 도장을 읽어 기억에 올린다(이름 바꾸기는 도장을 그대로 둔다)
    fn stamped(&mut self, tmp: &Path);
    /// 이름을 바꿨다 — 서버를 다시 띄울 때 쓸 캐시 파일을 쓴다(물음에는 이미 기억한 것이 답한다)
    fn renamed(self: Box<Self>);
}

/// 미리 만들기는 이 크기(노드 + 선) 이하의 그래프에만 — 큰 저장소는 쓰는 동안 그래프 · 지도 · 색인 사본이 한꺼번에 떠 최고 메모리가 는다.
/// 모음 기억(asmcache)이 쥐고 있을 그래프의 윗선도 같은 값이다. CODE_LANES_AHEAD_MAX(숫자)로 바꿔 윗선 위의 저장소를 재 볼 수 있다(기본값은 그대로).
const AHEAD_MAX: usize = 400_000;

pub fn ahead_max() -> usize {
    static MAX: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *MAX.get_or_init(|| std::env::var("CODE_LANES_AHEAD_MAX").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(AHEAD_MAX))
}

/// graph.json 을 임시 파일에 쓴 뒤 이름을 바꾼다(지도 서버가 반쯤 쓴 파일을 읽지 않게). 돌려주는 것 = graph.json 경로.
pub fn write(o: &Opts, graph: &Value) -> Result<PathBuf, String> {
    write_doc(o, Doc::Value(graph), false)
}

/// steady = 처음 짓기를 마친 뒤의 다시 짓는 차례 — o.ahead 가 있으면 지도 · 색인을 쓰는 동안 함께 만든다.
/// 글 덩어리 그래프는 크기와 상관없이 미리 만든다(글이라 사본이 한꺼번에 뜨지 않는다) — Value 그래프는 `ahead_max` 이하만.
fn write_doc(o: &Opts, graph: Doc<'_>, steady: bool) -> Result<PathBuf, String> {
    let mut held = o.lock.as_ref().map(|l| l.lock().unwrap_or_else(|e| e.into_inner()));
    let dir = o.out.join(&o.repo).join("graph-out");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join("graph.json");
    let tmp = crate::maps::tmp_beside(&path);
    let abs = std::fs::canonicalize(&o.root).unwrap_or_else(|_| o.root.clone());
    let at_root = dir.join(".graph_root");
    let new_root = crate::maps::tmp_beside(&at_root);
    std::fs::write(&new_root, format!("{}\n", abs.display())).and_then(|_| std::fs::rename(&new_root, &at_root)).map_err(|e| format!("{}: {e}", dir.display()))?;
    let put = || -> std::io::Result<()> {
        let mut w = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        match graph {
            Doc::Value(g) => serde_json::to_writer(&mut w, g)?,
            Doc::Text(t) => t.write_to(&mut w)?,
        }
        std::io::Write::flush(&mut w)
    };
    let size = graph.size();
    let ahead = o.ahead.as_ref().filter(|_| steady && (matches!(graph, Doc::Text(_)) || size <= ahead_max()));
    // 지도 규칙이 있으면 graph.json 을 쓰는 동안 지도도 만들어, graph.json 을 바꿔 달기 전에 써 둔다 —
    // 서버가 바뀐 도장을 볼 때는 지도가 이미 있어 다시 만들지 않는다
    let clock = std::time::Instant::now();
    // 짓기 자물쇠 안의 Memo(파일 글에서 얻은 것을 도장이 그대로인 동안 다시 쓴다)는 지도를 만드는 쪽 하나만 쥔다 — 손 규칙이면 이 쪽, 아니면 미리 만들기 쪽
    let (mut for_map, mut for_ready) = (held.as_deref_mut(), None);
    if o.map_rules.is_none() {
        std::mem::swap(&mut for_map, &mut for_ready);
    }
    let (wrote, map, mut ready) = std::thread::scope(|sc| {
        let map = o.map_rules.as_ref().map(|conf| {
            sc.spawn(move || match graph {
                Doc::Value(g) => crate::mapbuild::build_ahead(&o.out, &o.repo, conf, g, for_map),
                Doc::Text(t) => crate::mapbuild::build_ahead_text(&o.out, &o.repo, conf, t, for_map),
            })
        });
        // 미리 만들기가 멈추거나 못 만들어도 쓰기는 그대로 간다 — 서버가 쓰고 난 파일로 만든다
        let ready = ahead.map(|a| sc.spawn(move || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.prepare(graph, o.map_rules.is_none(), for_ready))).ok().flatten()));
        let wrote = put();
        lap("put");
        (wrote, map.map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))), ready.and_then(|h| h.join().ok().flatten()))
    });
    lap("serialized");
    wrote.map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })?;
    if let (Some(map), Some(conf)) = (map, &o.map_rules) {
        match map.and_then(|data| crate::mapbuild::ahead_done(data, &o.out, &o.repo, conf, &tmp)) {
            Ok(()) => eprintln!("{}", trf("{}: graph.json 과 지도 함께 씀 {}초", &[&o.repo, &format!("{:.1}", clock.elapsed().as_secs_f64())])),
            Err(why) => eprintln!("{}", trf("알림: {} 지도를 미리 만들지 못해 서버가 만든다 — {}", &[&o.repo, &why])),
        }
    }
    if let Some(r) = ready.as_mut() {
        r.stamped(&tmp);
    }
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    // 짓기 자물쇠는 여기서 놓는다 — 이름을 바꾸는 사이에 물은 쪽이 자물쇠에서 기다리고 있다. 캐시 파일을 쓰는 동안(큰 저장소는 수십 ms) 더 기다리게 하지 않는다
    drop(held);
    if let Some(r) = ready {
        r.renamed();
    }
    Ok(path)
}

fn summary(o: &Opts, files: usize, links: usize, kinds: &[(String, usize)], path: &Path) -> String {
    let kinds: Vec<String> = kinds.iter().map(|(k, n)| format!("{} {n}", i18n::show(k))).collect();
    trf("{}: 파일 {} · 연결 {} ({}) → {}", &[&o.repo, &files, &links, &kinds.join(" · "), &path.display()])
}

/// 짓는 동안 바깥에 내는 것 — 서버 안에서 지을 때는 받아서 쓰고, 명령줄(once · watch)은 그대로 찍는다.
#[derive(Debug, PartialEq)]
pub enum Said {
    /// 표준 출력 줄(요약)
    Out(String),
    /// 표준 오류 줄(알림 · watch 안내)
    Log(String),
    /// graph.json 을 방금 바꿔 달았다
    Wrote,
    /// 다른 프로젝트를 짓는 중이라 차례를 기다린다(새 방식)
    Waiting,
    /// 짓기 자리를 얻었다(새 방식)
    Building,
    /// 지도에 올리는 파일(읽지 않는 것 포함)이 든 폴더 목록의 해시 — Wrote 바로 앞(새 방식 watch). 자동 규칙을 다시 그릴지 본다
    Folders(String),
    /// 두 빠르기 — 타입 엔진의 답이 오기 전, 문법 읽개의 임시 그래프를 `shadow_id(repo)` 폴더에 썼다. 진짜 graph.json 은 그대로이고 Wrote 가 아니다.
    /// 서버는 이것으로 물음 답만 낸다(지도 · 규칙 파일 · 캐시에는 올리지 않는다)
    Provisional,
}

fn print(said: Said) {
    match said {
        Said::Out(line) => println!("{line}"),
        Said::Log(line) => eprintln!("{line}"),
        Said::Wrote | Said::Waiting | Said::Building | Said::Folders(_) | Said::Provisional => {}
    }
}

/// graph · build 한 번.
pub fn once(o: &Opts) -> Result<(), String> {
    once_with(o, &mut print)
}

/// once — 찍는 대신 say 로 넘긴다.
pub fn once_with(o: &Opts, say: &mut dyn FnMut(Said)) -> Result<(), String> {
    let Some(turn) = take_slot(o, &AtomicBool::new(false), say) else { return Ok(()) };
    let facts = o.facts_dir();
    let run = readers::Run { deadline: o.deadline(), stop: None, facts: Some(&facts), ..Default::default() };
    let Listed { all, commit, cuts, aside, odd } = list_files(o)?;
    let odd = Walked::now(o, &all, None).with(&odd);
    let files = code_files(o, &all);
    let unread = unread_files(o, &all, &files, &aside);
    // (문법 읽개 표인가, 쓰임 표) — --sites 로 받은 표는 문법 읽개 표가 아닌 쪽으로 본다
    let mut tables: Vec<(bool, String)> = o.sites.iter().map(|p| std::fs::read_to_string(p).map(|t| (false, t)).map_err(|e| format!("{p}: {e}"))).collect::<Result<_, _>>()?;
    let mut notes = cuts;
    let away = Away::of(o, &all).knowing_odd(o, &all, odd).knowing_ts(o, &all, None, None, &run);
    // 정의 목록은 읽개들과 함께 돈다(읽개는 언어 차례로 하나씩 돈다)
    let defs = std::thread::scope(|sc| -> Result<_, String> {
        let defs = o.run_readers.then(|| sc.spawn(|| read_defs(o, &files, &run)));
        if o.run_readers {
            for lang in Lang::ALL {
                let (t, n) = run_lang(o, lang, &away, &all, &files, &unread, &run)?;
                tables.extend(t.into_iter().map(|t| (lang == Lang::Tree, t)));
                notes.extend(n);
            }
        }
        Ok(defs.map(|h| h.join().unwrap_or_else(|_| (Default::default(), vec![kof("정의 목록 실이 멈췄다", &[])]))))
    });
    // 시한이 지나 죽인 읽개의 덜 읽은 결과 · 오류는 보지 않는다
    if run.expired() {
        return Err(TIMED_OUT.into());
    }
    let (defs, local) = match defs? {
        Some((got, n)) => {
            notes.extend(n);
            (joined_defs(&got.defs, &files), joined_defs(&got.local, &files))
        }
        None => Default::default(),
    };
    notes.extend(unread_note(&unread));
    notes.extend(java_note(o, &away, &files));
    let (graph, kinds) = base(o, &files)?;
    notes.extend(read_gaps(o, &away, &all, &files));
    let tables: Vec<(bool, &str)> = tables.iter().map(|(g, t)| (*g, t.as_str())).collect();
    let local = refgraph::exact_local(&tables, &local);
    let (graph, kinds) = assemble(graph, kinds, &files, &unread, &tables, &defs, &local, read_by(o, &away, &all, &files).as_ref(), &notes, &commit, o.server)?;
    let path = write(o, &graph)?;
    drop(turn);
    say(Said::Wrote);
    say(Said::Out(summary(o, files.len(), graph["links"].as_array().map_or(0, Vec::len), &kinds, &path)));
    for n in notes.iter().filter(|n| !n.starts_with(GAP)) {
        say(Said::Log(note_line(n)));
    }
    Ok(())
}

/// 시간 윗선을 넘긴 짓기의 오류
pub const TIMED_OUT: &str = "build_timeout";

/// 한 프로세스에서 한 번에 하나만 짓는다(새 방식).
pub static BUILD_SLOT: Mutex<()> = Mutex::new(());
const SLOT_NAP: std::time::Duration = std::time::Duration::from_millis(100);

/// 짓기 자리가 날 때까지 기다린다. 차 있으면 waiting 을 한 번 부르고, 기다리는 동안 멈추라면 None.
pub fn wait_slot(stop: &AtomicBool, waiting: &mut dyn FnMut()) -> Option<std::sync::MutexGuard<'static, ()>> {
    let mut told = false;
    loop {
        match BUILD_SLOT.try_lock() {
            Ok(turn) => return Some(turn),
            Err(std::sync::TryLockError::Poisoned(e)) => return Some(e.into_inner()), // 짓다 죽은 줄기가 자리를 막지 않게
            Err(std::sync::TryLockError::WouldBlock) => {}
        }
        if !std::mem::replace(&mut told, true) {
            waiting();
        }
        if nap(SLOT_NAP, stop) {
            return None;
        }
    }
}

/// 새 방식이면 짓기 자리를 얻는다(옛 명령은 Some(None)). 그 사이 멈추라면 None.
/// 자리는 읽기 · 쓰기 동안만 쥔다 — 쓴 것을 알리기(Wrote) 전과 잠자기 전에 놓는다. 자물쇠 차례: 이 자리 → Opts.lock → memo.
fn take_slot(o: &Opts, stop: &AtomicBool, say: &mut dyn FnMut(Said)) -> Option<Option<std::sync::MutexGuard<'static, ()>>> {
    if !o.server {
        return Some(None);
    }
    let turn = wait_slot(stop, &mut || say(Said::Waiting))?;
    say(Said::Building);
    Some(Some(turn))
}

/// 코드 파일이 든 폴더 목록과 읽지 않는 파일이 든 폴더 목록의 해시 — 어느 쪽이든 늘거나 줄면 자동 초안을 다시 그린다
/// (어떤 폴더의 첫 읽지 않는 파일은 그 폴더가 이미 있어도 앉을 원이 없을 수 있다).
fn folders(files: &[String], unread: &[String]) -> String {
    use sha2::{Digest, Sha256};
    let dirs = |of: &[String]| of.iter().map(|f| dir_of(f)).collect::<std::collections::BTreeSet<&str>>().into_iter().collect::<Vec<_>>().join("\n");
    let mut all = dirs(files);
    if !unread.is_empty() {
        all = format!("{all}\0{}", dirs(unread));
    }
    format!("{:x}", Sha256::digest(all.as_bytes()))
}

const TICK: std::time::Duration = std::time::Duration::from_secs(1); // 도장 보는 사이(깨우개가 있어도 놓친 것을 잡는 길로 남긴다)
const SETTLE: std::time::Duration = std::time::Duration::from_millis(300); // 바뀐 것을 본 뒤 쓰기가 끝났는지 다시 보기까지(깨우개가 없을 때 · 가라앉는 상한)
const QUIET: std::time::Duration = std::time::Duration::from_millis(20); // 깨우개가 있을 때: 이만큼 사건이 없으면 쓰기가 끝난 것으로 본다
const LOOK_GAP: std::time::Duration = std::time::Duration::from_millis(100); // 깨우개가 깨워도 도장을 훑는 최소 사이(지도에 안 닿는 파일이 계속 바뀔 때 늘 훑지 않게)
const SETTLED_TRIM: std::time::Duration = std::time::Duration::from_secs(5); // 고친 뒤 이만큼 조용하면 놓인 힙을 운영체제에 돌려준다
/// 적응형 쉼 — 읽개 하나를 쓰지 않은 지 (그 읽개를 다시 띄우는 값 × REST_TIMES) 가 되면 내린다. 값이 작은 읽개는 REST_FLOOR 까지 일찍, 큰 읽개는 윗선(기본 600초)까지 오래 둔다.
/// 곱하는 수의 뜻: 쉰 읽개를 깨우는 값이 쉬기 전에 쓰지 않은 시간의 1/REST_TIMES(5%)를 넘지 않게 한다.
const REST_TIMES: u32 = 20;
/// 곱하는 수 — `CODE_LANES_REST_TIMES` 로 바꿀 수 있다(1 이상). 작게 하면 더 일찍 내리고(메모리 ↓) 쉰 뒤 첫 고침이 더 자주 기다린다.
fn rest_times() -> u32 {
    static T: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var("CODE_LANES_REST_TIMES").ok().and_then(|v| v.trim().parse::<u32>().ok()).filter(|n| *n >= 1).unwrap_or(REST_TIMES))
}
/// 쉴 때 파일 쪽을 뗀다 — 기본은 안 한다. `CODE_LANES_FILE_PAGES=drop` 이면 켠다. 이 프로세스의 상주 계산에서만 빠질 뿐 쪽 캐시의 내용은 그대로라 실제 메모리를 줄이는 장치가 아니다(실험 · 비교용).
fn file_pages_drop_enabled() -> bool {
    std::env::var("CODE_LANES_FILE_PAGES").is_ok_and(|v| v.trim() == "drop")
}
const REST_FLOOR: std::time::Duration = std::time::Duration::from_secs(20);
/// 목록의 모든 고침을 깨우개가 들을 수 있고(notify::Wake::covers) 지난 훑기가 조용했을 때 도장을 보는 사이 — 파일이 만 개면 한 번 훑는 데 CPU 수십 ms 라,
/// 가만히 있는 저장소에서도 초마다 훑으면 코어의 몇 % 를 늘 쓴다. 사건이 오면 이것과 상관없이 곧 본다. 사건 없이 바뀌는 드문 쓰기(mmap)만 이만큼 늦을 수 있다
const CALM_LOOK: std::time::Duration = std::time::Duration::from_secs(5);
const RELIST: std::time::Duration = std::time::Duration::from_secs(10); // 폴더 도장이 그대로여도 목록을 다시 뽑는 사이(빈 새 폴더에 생긴 파일)

impl Lang {
    /// graph.json 의 read_by 열쇠
    fn key(self) -> &'static str {
        match self {
            Lang::Go => "go",
            Lang::Ts => "ts",
            Lang::Py => "py",
            Lang::Rs => "rs",
            Lang::Php => "php",
            Lang::Java => "java",
            Lang::Tree => "tree",
        }
    }

    /// 알림(지도 자료)에 들어가는 이름 — 늘 한국어
    fn name(self) -> String {
        match self {
            Lang::Go => "Go".into(),
            Lang::Ts => "TS".into(),
            Lang::Py => "Python".into(),
            Lang::Rs => "Rust".into(),
            Lang::Php => "PHP".into(),
            Lang::Java => "Java".into(),
            Lang::Tree => kof("문법 읽개", &[]),
        }
    }

    /// 사람에게 보일 때의 이름(지금 언어로)
    fn shown(self) -> String {
        i18n::note(&self.name()).unwrap_or_else(|| self.name())
    }
}

/// 파일 목록 · 판 이름 · 폴더 도장 — 폴더 도장이 바뀌었거나 RELIST 가 지나면 목록을 다시 뽑는다.
struct Tree {
    all: Vec<String>,
    commit: String,
    /// 윗선에 걸려 뺀 것 알림
    cuts: Vec<String>,
    /// Listed::aside — 내용이 바뀌어도 안 보므로 도장을 찍지 않는다(생기고 없어지는 것만 목록으로 본다)
    aside: Vec<String>,
    dirs: std::collections::HashMap<String, Stamp>,
    listed: std::time::Instant,
    /// 줄이나 칸을 깨는 이름(목록 · 폴더를 훑은 것)
    odd: Odd,
    walked: Walked,
}

#[cfg(test)]
thread_local! {
    /// 시험용 — 이 줄기가 도장을 훑은 횟수
    static LOOKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// 시험용 — 다음에 목록을 뽑은 바로 뒤(폴더 도장을 정하기 전)에 한 번 부른다
    static AFTER_LIST: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = Default::default();
}

impl Tree {
    fn new(o: &Opts) -> Result<Tree, String> {
        Tree::listed_after(o, &[], None)
    }

    /// 목록을 새로 뽑는다. 폴더 도장은 뽑기 **전에** 찍는다(known = 앞 목록) — 뽑은 뒤에 찍으면 그 사이에 생긴 파일이 목록에는 없는데
    /// 도장에는 이미 들어 있어, 다음에 봐도 달라진 것이 없어 RELIST(10초)까지 안 보인다. 처음 보는 폴더는 앞 도장이 없으므로 UNSEEN 으로
    /// 두어 다음에 한 번 더 뽑는다.
    fn listed_after(o: &Opts, known: &[String], walked: Option<&Walked>) -> Result<Tree, String> {
        let before = dir_stamps(&o.root, known);
        let Listed { all, commit, cuts, aside, odd } = list_files(o)?;
        #[cfg(test)]
        if let Some(hook) = AFTER_LIST.with(|h| h.borrow_mut().take()) {
            hook();
        }
        // 뽑은 뒤에는 어느 폴더가 있는지만 본다 — 도장은 앞에서 찍은 것을 쓴다
        let dirs = dir_stamps(&o.root, &all)
            .into_keys()
            .map(|d| {
                let stamp = before.get(&d).copied().unwrap_or(UNSEEN);
                (d, stamp)
            })
            .collect();
        let listed = std::time::Instant::now();
        let walked = Walked::now(o, &all, walked);
        Ok(Tree { odd: walked.with(&odd), walked, all, commit, cuts, aside, dirs, listed })
    }

    /// force = 깨우개가 목록에 없는 폴더에 새 것이 생겼다고 알린 경우(빈 새 폴더에 생긴 파일은 폴더 도장으로 안 보인다)
    fn look(&mut self, o: &Opts, force: bool) -> Result<std::collections::HashMap<String, Stamp>, String> {
        #[cfg(test)]
        LOOKS.set(LOOKS.get() + 1);
        if force || self.listed.elapsed() >= RELIST || dir_stamps(&o.root, &self.all) != self.dirs {
            *self = Tree::listed_after(o, &self.all, Some(&self.walked))?;
        }
        let now = stamps(&o.root, &self.all);
        // 그 자리에서 윗선을 넘게 커진 파일은 읽기 전에 뺀다
        if o.limits.is_some_and(|(_, max)| now.values().any(|s| s.1 > max)) {
            *self = Tree::listed_after(o, &self.all, Some(&self.walked))?;
            return Ok(stamps(&o.root, &self.all));
        }
        Ok(now)
    }
}

/// 감시하며 기억해 두는 것 — 컴파일러 참조로 만든 바탕(처음 한 번), 언어마다 마지막 읽개 결과.
struct Held<'a> {
    o: &'a Opts,
    sites: Vec<String>,
    base: Value,
    base_kinds: Vec<(String, usize)>,
    base_files: std::collections::HashSet<String>,
    out: std::collections::BTreeMap<Lang, (Vec<readers::Table>, Vec<String>)>,
    failed: std::collections::BTreeMap<Lang, String>,
    stale: std::collections::BTreeSet<String>,
    live: std::collections::BTreeMap<Lang, Box<dyn readers::Live>>,
    /// 문법 읽개가 대신 읽는 언어(마지막으로 잰 것)
    away: Away,
    /// 정의 목록 · 같은 파일 안 부름(바뀐 파일만 다시 읽는다)
    defs: Defs,
    defs_notes: Vec<String>,
    /// 윗선에 걸려 뺀 것 알림(마지막 목록의 것)
    cuts: Vec<String>,
    /// 읽지 않고 지도에 올리는 파일(마지막 목록의 것)
    unread: Vec<String>,
    /// 모음을 바뀐 표 구간만 갈아 끼우는 기억(asmcache) — emit 이 쓰고 쓰기가 끝나면 선 값을 돌려 받는다
    asm: std::cell::RefCell<crate::asmcache::Asm>,
    /// 지난 짓기의 크기(노드 + 선) — 다음 차례를 글 덩어리로 모을지(`text_wanted`)를 그 크기로 가른다
    size: std::cell::Cell<usize>,
    /// 읽개를 언제 쉬게 할지 정하는 기억(적응형 쉼)
    calm: Calm,
    /// 띄워 둔 읽개가 받아 간 엔진의 정체
    engines: Engines,
}

/// 띄워 둔 읽개가 쓰는 바깥 엔진(TS 의 node · Python 의 ty)의 정체. 서버가 도는 동안 깔거나 판을 올리면 달라진다 — 띄워 둔 읽개는 띄울 때 받은 것을 끝까지 쓰므로
/// 달라졌으면 새로 띄워야 한다. 도구가 있고 없음으로 읽개가 갈리는 언어는 Away 가 알아채고, Rust · PHP 는 고칠 때마다 새로 찾는다.
#[derive(Default, PartialEq)]
struct Engines {
    node: Option<readers::FileId>,
    ty: Option<readers::FileId>,
}

impl Engines {
    fn of(o: &Opts) -> Engines {
        let ty = || o.ty_from(&readers::find_readers(o.readers.as_deref())?).ok().flatten();
        Engines { node: o.tool_for(Tool::Node).and_then(|p| readers::file_id(&p)), ty: ty().and_then(|p| readers::file_id(&p)) }
    }
}

/// 읽개마다 다시 띄우는 값과 마지막으로 쓴 때 — 적응형 쉼이 읽개를 내릴 때를 가린다
#[derive(Default)]
struct Calm {
    /// 언어 → 읽개를 띄워 첫 결과를 받기까지 걸린 시간(쉰 뒤 첫 고침이 늦어지는 값과 비슷하다)
    cost: std::collections::BTreeMap<Lang, std::time::Duration>,
    /// 언어 → 그 읽개를 마지막으로 쓴(띄운 · 그 언어의 고침을 읽은) 때
    used: std::collections::BTreeMap<Lang, std::time::Instant>,
}

/// 읽개 하나를 쓰지 않은 채 이만큼 지나면 내린다 — 다시 띄우는 값 × REST_TIMES, REST_FLOOR 와 윗선 사이
fn rest_wait(cost: std::time::Duration, ceiling: std::time::Duration) -> std::time::Duration {
    cost.saturating_mul(rest_times()).clamp(REST_FLOOR.min(ceiling), ceiling)
}

impl Held<'_> {
    /// 적응형 쉼 — 쓰지 않은 지 rest_wait 가 지난 읽개를 하나씩 내린다(프로세스가 사라진다). 내린 것이 있으면 true.
    /// 지난 결과(out · defs)는 그대로라 지도는 그대로이고, 다음에 그 언어를 고치면 그 읽개만 처음부터 다시 띄워 읽는다.
    fn rest_idle(&mut self, ceiling: std::time::Duration) -> bool {
        let due: Vec<Lang> = self
            .live
            .keys()
            .copied()
            .filter(|l| {
                let cost = self.calm.cost.get(l).copied().unwrap_or_default();
                self.calm.used.get(l).is_some_and(|t| t.elapsed() >= rest_wait(cost, ceiling))
            })
            .collect();
        for l in &due {
            self.live.remove(l);
        }
        !due.is_empty()
    }

    /// 읽개가 모두 내려갔을 때 — 모음의 기억도 놓는다(다음 고침은 어차피 읽개를 다시 띄워 읽는 값이 더 커서 모음을 처음부터 만드는 값은 묻힌다)
    fn forget_assembly(&mut self) {
        *self.asm.get_mut() = Default::default();
    }

    /// 쉰다 — 띄워 둔 읽개를 모두 내리고(프로세스가 사라진다) 놓인 힙을 돌려준다. 지난 결과(out · defs)는 그대로 쥐고 있어 지도는 그대로이고,
    /// 다음 고침은 그 고침이 닿는 언어의 읽개를 처음부터 다시 띄워 읽는다(reread 의 live 가 None 인 길 — 읽개가 실패했을 때와 같다).
    fn rest(&mut self) {
        self.live.clear();
        // 모음의 기억(구간마다 쥔 선 · 정의)도 놓는다 — 다음 고침은 어차피 읽개를 다시 띄워 읽는 값이 더 커서, 모음을 처음부터 만드는 값은 묻힌다
        *self.asm.get_mut() = Default::default();
        trim_heap();
    }

    fn notes(&self, files: &[String]) -> Vec<String> {
        let mut notes: Vec<String> = self.cuts.clone();
        notes.extend(self.out.values().flat_map(|(_, n)| n.iter().cloned()));
        notes.extend(self.failed.values().cloned());
        notes.extend(self.defs_notes.iter().cloned());
        notes.extend(unread_note(&self.unread));
        notes.extend(java_note(self.o, &self.away, files));
        if !self.stale.is_empty() {
            let eg: Vec<&str> = self.stale.iter().take(3).map(String::as_str).collect();
            notes.push(kof("읽개 없이 컴파일러 색인(--refs)으로만 그리는 파일 {}개가 색인 뒤 바뀌었다(예: {}) — 그 선은 마지막 색인 그대로다, 색인을 다시 뽑아야 바뀐다", &[&self.stale.len(), &eg.join(", ")]));
        }
        notes
    }

    /// 바뀐 파일의 정의 목록만 다시 읽는다(지운 파일 · 지도에서 빠진 파일은 뺀다). 정의나 같은 파일 부름이 달라졌으면 true.
    /// 읽기가 실패하면 앞 목록을 그대로 두고 알린다 — 앞서 실패했으면 이번에는 모든 파일을 다시 읽는다.
    /// (watch 는 읽개와 나란히 돌리려고 defs_plan · read_defs · defs_apply 를 따로 부른다 — 이 한 번에 하는 길은 시험이 쓴다)
    #[cfg(test)]
    fn refresh_defs(&mut self, changed: &[String], next: &[String], run: &readers::Run) -> bool {
        let (read, moved) = self.defs_plan(changed, next);
        if read.is_empty() {
            return moved;
        }
        let got = read_defs(self.o, &read, run);
        self.defs_apply(read, got, moved)
    }

    /// 정의 목록을 다시 읽을 파일들(지운 파일 · 지도에서 빠진 파일은 여기서 바로 뺀다)과, 그 빼기로 달라졌는가
    fn defs_plan(&mut self, changed: &[String], next: &[String]) -> (Vec<String>, bool) {
        let code: std::collections::HashSet<&str> = next.iter().map(String::as_str).collect();
        let read: Vec<String> = if self.defs_notes.is_empty() { changed.iter().filter(|f| code.contains(f.as_str())).cloned().collect() } else { next.to_vec() };
        let mut moved = false;
        for f in changed.iter().filter(|f| !code.contains(f.as_str())) {
            moved |= self.defs.defs.remove(f).is_some();
            moved |= self.defs.local.remove(f).is_some();
        }
        (read, moved)
    }

    /// defs_plan 이 정한 파일들을 읽은 결과(read_defs)를 앞 목록에 끼운다 — 읽개를 도는 동안 따로 읽어 둔 결과도 같은 길로 끼운다
    fn defs_apply(&mut self, read: Vec<String>, (mut got, notes): (Defs, Vec<String>), mut moved: bool) -> bool {
        if notes.is_empty() {
            for f in read {
                // 몸만 고치면 정의 줄은 그대로고 부름만 달라진다 — 둘 다 견준다
                moved |= swap_part(&mut self.defs.defs, &f, got.defs.remove(&f).unwrap_or_default());
                moved |= swap_part(&mut self.defs.local, &f, got.local.remove(&f).unwrap_or_default());
            }
        }
        self.defs_notes = notes;
        moved
    }

    /// graph.json 을 다시 쓰고 요약 한 줄을 돌려준다.
    fn emit(&self, all: &[String], files: &[String], commit: &str, steady: bool) -> Result<String, String> {
        let given = self.sites.iter().map(|t| (false, t.as_str()));
        let tables: Vec<(bool, &str)> = given.chain(self.out.iter().flat_map(|(l, (t, _))| t.iter().map(move |t| (*l == Lang::Tree, t.as_str())))).collect();
        let keep: std::collections::HashSet<&str> = files.iter().chain(&self.unread).map(String::as_str).collect();
        let mut notes = self.notes(files);
        lap("emit:notes");
        notes.extend(self.failed.keys().map(|l| format!("{GAP}{}: {}: the reader failed after a change, so calls can be out of date. Use search.", if *l == Lang::Tree { "*" } else { l.key() }, if *l == Lang::Tree { "grammar".to_string() } else { l.name() })));
        notes.extend(read_gaps(self.o, &self.away, all, files));
        lap("base");
        let (defs, local) = (joined_defs(&self.defs.defs, files), joined_defs(&self.defs.local, files));
        let local = refgraph::exact_local(&tables, &local);
        let by = read_by(self.o, &self.away, all, files);
        // 큰 그래프의 다시 짓는 차례는 Value 나무를 거치지 않고 글 덩어리로 바로 모은다(textasm) — 만들기 · 놓기 · 메모리(약 1.1GB)가 모두 준다.
        // 처음 짓기(steady 가 아님)는 그대로 Value 로 지어 최고 메모리가 늘지 않는다. 못 하는 모양(파일 이름에 `#`)이면 None 이라 Value 쪽으로 간다.
        if steady && self.o.server && self.o.refs.is_empty() && text_wanted(self.size.get()) {
            let input = crate::textasm::Input { files, unread: &self.unread, tables: &tables, defs: &defs, local: &local, read_by: by.as_ref(), notes: &notes, commit };
            if let Some((text, kinds)) = crate::textasm::assemble(&input, self.base_kinds.clone()) {
                lap("assembled");
                // CODE_LANES_TEXT_CHECK — Value 로 모은 것과 바이트로 견주어 알린다(앞뒤 견줌 · 문제가 생겼을 때)
                if std::env::var_os("CODE_LANES_TEXT_CHECK").is_some() {
                    let whole = assemble(base(self.o, files)?.0, self.base_kinds.clone(), files, &self.unread, &tables, &defs, &local, by.as_ref(), &notes, commit, self.o.server);
                    let mut got = Vec::new();
                    let same = text.write_to(&mut got).is_ok() && whole.is_ok_and(|(g, k)| serde_json::to_vec(&g).is_ok_and(|b| b == got) && k == kinds);
                    eprintln!("text-check: {}", if same { "same" } else { "DIFFERENT" });
                }
                self.size.set(text.size());
                let path = write_doc(self.o, Doc::Text(&text), steady)?;
                lap("write_with");
                let said = summary(self.o, files.len(), text.len_of("links"), &kinds, &path);
                lap("summary");
                self.asm.borrow_mut().forget();
                lap("recycled");
                return Ok(said);
            }
        }
        // 참조가 없으면 바탕은 파일 원뿐이라 다시 만든다(새 파일도 build 와 같은 차례). 있으면 처음 바탕에서 지운 파일만 빼고, 새 파일 원은 끝에 붙는다.
        let graph = if self.o.refs.is_empty() {
            base(self.o, files)?.0
        } else if self.base_files.iter().all(|f| keep.contains(f.as_str())) {
            self.base.clone()
        } else {
            prune(&self.base, &keep)
        };
        lap("emit:graph");
        // CODE_LANES_ASM_FULL — 갈아 끼우지 않고 매번 통째로 모은다(앞뒤 견줌 · 문제가 생겼을 때) / CODE_LANES_ASM_CHECK — 갈아 끼운 결과를 통째로 모은 것과 바이트로 견주어 다르면 알린다
        let cached = std::env::var_os("CODE_LANES_ASM_FULL").is_none();
        let whole = (cached && std::env::var_os("CODE_LANES_ASM_CHECK").is_some())
            .then(|| assemble(graph.clone(), self.base_kinds.clone(), files, &self.unread, &tables, &defs, &local, by.as_ref(), &notes, commit, self.o.server).map(|(g, k)| (serde_json::to_vec(&g).unwrap_or_default(), k)));
        let (graph, kinds) = if cached {
            self.asm.borrow_mut().assemble(graph, self.base_kinds.clone(), files, &self.unread, &tables, &defs, &local, by.as_ref(), &notes, commit, self.o.server)?
        } else {
            assemble(graph, self.base_kinds.clone(), files, &self.unread, &tables, &defs, &local, by.as_ref(), &notes, commit, self.o.server)?
        };
        lap("assembled");
        if let Some(Ok((bytes, k))) = whole {
            eprintln!("asm-check: {}", if serde_json::to_vec(&graph).is_ok_and(|b| b == bytes) && k == kinds { "same" } else { "DIFFERENT" });
        }
        self.size.set(graph["nodes"].as_array().map_or(0, Vec::len) + graph["links"].as_array().map_or(0, Vec::len));
        let path = write_doc(self.o, Doc::Value(&graph), steady)?;
        lap("write_with");
        let said = summary(self.o, files.len(), graph["links"].as_array().map_or(0, Vec::len), &kinds, &path);
        lap("summary");
        if cached {
            self.asm.borrow_mut().recycle(graph);
        }
        lap("recycled");
        Ok(said)
    }
}

/// 띄워 둔 문법 읽개 — 바뀔 때마다 읽을 목록을 한 번 돌리기(run_lang)와 같은 규칙(tree_lists)으로 다시 정해 넘긴다.
struct TreeLive {
    r: readers::TreeResident,
    has_refs: bool,
    away: Away,
    /// 지금 읽지 않는 파일(Live::known) — 있다는 것만 읽개에 알린다
    unread: Vec<String>,
    /// 줄 낼 파일이 없다 — run_lang 처럼 표를 내지 않는다
    empty: bool,
}

impl readers::Live for TreeLive {
    fn known(&mut self, unread: &[String]) {
        unread.clone_into(&mut self.unread);
    }

    fn ts_reads(&mut self, own: Option<&Arc<readers::TsOwn>>) {
        self.away.ts = own.cloned();
    }

    fn defs(&mut self) -> Option<(String, String)> {
        self.r.take_defs()
    }

    fn defs_of(&mut self, files: &[String], run: &readers::Run) -> Option<(String, String, Vec<String>)> {
        self.r.defs_of(files, run)
    }

    fn tables(&self) -> (Vec<String>, Vec<String>) {
        // 알림은 읽다 죽어 건너뛰는 파일뿐이다 — 한 번 돌릴 때도 문법 읽개의 표준 오류는 지도 알림(index_notes)에 넣지 않는다
        (if self.empty { Vec::new() } else { vec![self.r.table()] }, self.r.notes())
    }

    /// 표 글 덩이를 읽개의 것 그대로 나눠 쥔다 — 큰 저장소에서 같은 글이 두 벌 남지 않는다
    fn tables_shared(&self) -> (Vec<readers::Table>, Vec<String>) {
        (if self.empty { Vec::new() } else { vec![self.r.table_shared()] }, self.r.notes())
    }

    fn update(&mut self, changes: &[(char, String)], _all: &[String], files: &[String], run: &readers::Run) -> Result<(), String> {
        let (read, emit) = tree_lists(self.has_refs, &self.away, files).unwrap_or_default();
        self.empty = emit.is_empty();
        self.r.update(&read, &emit, &tree_paths(&read, files, &self.unread), changes, run)
    }
}

/// 띄워 둘 Go 읽개의 모듈 수 상한 — 넘으면 바뀔 때마다 한 번씩 돌린다(예전과 같다)
const GO_RESIDENT_MODULES: usize = 1;

/// 띄워 둔 Go 읽개 — 한 번 돌릴 때(run_lang)처럼 설정 폴더 밖 Go 파일 알림을 앞에 붙인다(그 수는 바뀐 목록마다 다시 센다).
struct GoLive {
    r: readers::GoResident,
    root: PathBuf,
    away: Away,
    head: Vec<String>,
}

impl readers::Live for GoLive {
    fn tables(&self) -> (Vec<String>, Vec<String>) {
        let (tables, mut notes) = self.r.tables();
        notes.splice(0..0, self.head.iter().cloned());
        (tables, notes)
    }

    fn update(&mut self, changes: &[(char, String)], all: &[String], files: &[String], run: &readers::Run) -> Result<(), String> {
        self.head = outside_note(&self.root, Lang::Go, &self.away, files);
        self.r.update(changes, all, files, run)
    }
}

/// 이 언어를 띄워 둔 읽개로(TS · Python · Java · Go · 문법 읽개) — 띄울 수 없으면 None(그때는 run_lang 이 한 번씩 돌리고 알림도 낸다).
/// 문법 읽개가 대신 읽는 언어(away)는 띄우지 않는다(run_lang 이 알림만 낸다).
#[allow(clippy::too_many_arguments)] // run_lang 과 같은 몫
fn start_live(o: &Opts, lang: Lang, away: &Away, all: &[String], files: &[String], unread: &[String], run: &readers::Run) -> Option<Box<dyn readers::Live>> {
    start_live_with(o, lang, away, all, files, unread, false, run)
}

/// start_live 에 처음 읽기 때 정의 목록도 함께 내게 할지(defs — 문법 읽개만 알아듣는다: `Live::defs`)를 더한 것
#[allow(clippy::too_many_arguments)] // start_live 의 몫에 defs
fn start_live_with(o: &Opts, lang: Lang, away: &Away, all: &[String], files: &[String], unread: &[String], defs: bool, run: &readers::Run) -> Option<Box<dyn readers::Live>> {
    if !files.iter().any(|f| lang.source(f, away)) || (lang != Lang::Tree && away.has(lang)) || away.odd.of(lang).is_some() {
        return None;
    }
    let dir = || readers::find_readers(o.readers.as_deref());
    let got = match lang {
        Lang::Ts => {
            let (dir, node) = (dir()?, o.tool_for(Tool::Node)?);
            let own = away.ts.clone().or_else(|| ask_ts(o, all, run))?;
            readers::TsResident::start(&o.root, &own, &node, &dir, o.server.then_some(o.root.as_path()), run).map(|r| r.map(|r| Box::new(r) as Box<dyn readers::Live>))
        }
        Lang::Py => {
            let (dir, python) = (dir()?, o.tool_for(Tool::Python)?);
            let ty = o.ty_from(&dir).ok().flatten();
            readers::PyResident::start(&o.root, files, &python, &dir, ty.as_deref(), o.server.then_some(o.root.as_path()), run).map(|r| r.map(|r| Box::new(r) as Box<dyn readers::Live>))
        }
        Lang::Java => {
            let (dir, cp) = (dir()?, o.java_cp.as_ref()?);
            crate::java::JavaResident::start(&o.root, files, crate::java::find_java(o.java.as_deref()).as_deref(), Some(&dir), cp, run).map(|r| r.map(|r| Box::new(r) as Box<dyn readers::Live>))
        }
        Lang::Go => {
            // CODE_LANES_GO_ONESHOT — 띄워 두지 않고 바뀔 때마다 한 번씩 돌린다(앞뒤 견줌 · 옛 code-lanes-golite 와 함께 쓸 때)
            if std::env::var_os("CODE_LANES_GO_ONESHOT").is_some() {
                return None;
            }
            // go.mod 폴더가 여럿이면 띄우지 않는다 — 한 번 돌릴 때는 모듈을 차례로 돌려 메모리 최고가 가장 큰 모듈 하나였는데, 모듈마다 쥐고 있으면 그 합이 된다
            if readers::go_mod_dirs(all).len() > GO_RESIDENT_MODULES {
                return None;
            }
            let bin = o.tool_for(Tool::Golite)?;
            readers::GoResident::start(&o.root, all, &bin, &readers::go_cache(o.go_cache.as_deref()), o.server.then_some(o.root.as_path()), run)
                .map(|r| r.map(|r| Box::new(GoLive { r, root: o.root.clone(), away: away.clone(), head: outside_note(&o.root, Lang::Go, away, files) }) as Box<dyn readers::Live>))
        }
        Lang::Tree => {
            let has_refs = o.java_elsewhere();
            let (read, emit) = tree_lists(has_refs, away, files)?;
            let bin = o.tool_for(Tool::Tsread)?;
            // 정의 목록은 모든 코드 파일(읽개 몫이 아닌 것까지) — 같은 프로세스가 처음 읽기와 함께 낸다
            readers::TreeResident::start_with_defs(&o.root, &read, &emit, &tree_paths(&read, files, unread), defs.then_some(files), &bin, run).map(|r| Some(Box::new(TreeLive { r, has_refs, away: away.clone(), unread: unread.to_vec(), empty: false }) as Box<dyn readers::Live>))
        }
        _ => return None,
    };
    got.unwrap_or_else(|e| {
        if !run.over() {
            eprintln!("{}", trf("알림: {} 읽개를 띄워 두지 못해 한 번씩 돌린다 — {}", &[&lang.shown(), &shown_err(&e)]));
        }
        None
    })
}

/// 띄워 둔 읽개를 새로 띄워야 하는 설정 파일.
fn setup(lang: Lang, f: &str) -> bool {
    let name = f.rsplit('/').next().unwrap_or(f);
    match lang {
        Lang::Ts => name == "package.json" || (name.starts_with("tsconfig") && name.ends_with(".json")),
        Lang::Py => name == "pyproject.toml",
        Lang::Go => name == "go.mod" || name == "go.work", // 모듈 이름 · 모듈 목록이 달라진다
        _ => false,
    }
}

/// 띄워 둔 읽개에 알릴 바뀐 파일인가. Python 읽개는 A 를 제 파일 목록에 더하므로 지도에 넣는 .py 만(앞 목록이나 새 목록에 있는 것).
/// 문법 읽개는 곁으로 읽는 .ts · .js 가 바뀌어도 다시 이어야 해 다 알린다(읽을 목록에 없는 파일은 읽개가 버린다).
fn tell_live(lang: Lang, f: &str, before: &std::collections::HashSet<&str>, after: &std::collections::HashSet<&str>) -> bool {
    match lang {
        Lang::Py | Lang::Java => lang.source(f, &Away::default()) && (before.contains(f) || after.contains(f)),
        Lang::Tree => true,
        _ => lang.touches(f, &Away::default()),
    }
}

/// 한 언어를 다시 읽은 결과 — None 이면 앞 결과를 그대로 둔다.
type Outcome = Option<Result<(Vec<readers::Table>, Vec<String>), String>>;

/// 한 번 돌린 읽개의 결과를 나눠 쥐는 꼴로 옮긴다(글은 복사하지 않는다)
fn shared((tables, notes): (Vec<String>, Vec<String>)) -> (Vec<readers::Table>, Vec<String>) {
    (tables.into_iter().map(readers::Table::new).collect(), notes)
}

/// 띄워 둔 읽개(없으면 None) — 다시 읽는 동안 실로 넘겼다가 돌려 받는다.
type Running = Option<Box<dyn readers::Live>>;

/// 한 언어를 다시 읽는다(실 하나에서). 띄워 둔 읽개(TS · Python · Java · 문법 읽개)면 바뀐 파일을 알리고, 설정이 바뀌었거나(renew)
/// 읽개가 실패하면 새로 띄운다. 못 띄우면 한 번 돌린다. 돌려주는 것 = (띄워 둔 읽개, 결과).
#[allow(clippy::too_many_arguments)] // 한 언어를 다시 읽는 데 드는 몫 — watch 가 실마다 같은 차례로 넘긴다
fn reread(o: &Opts, lang: Lang, away: &Away, mut live: Running, changes: &[(char, String)], renew: bool, all: &[String], files: &[String], unread: &[String], run: &readers::Run) -> (Running, Outcome) {
    if matches!(lang, Lang::Go | Lang::Ts | Lang::Py | Lang::Java | Lang::Tree) {
        if !renew && changes.is_empty() && live.is_some() {
            return (live, None); // 지도에 넣지 않는 파일만 바뀌었다
        }
        let ok = match live.as_mut().filter(|_| !renew) {
            Some(r) => {
                r.known(unread);
                r.update(changes, all, files, run).map_err(|e| eprintln!("{}", trf("알림: {} — {} 읽개를 다시 띄운다", &[&shown_err(&e), &lang.shown()]))).is_ok()
            }
            None => false,
        };
        if !ok {
            drop(live.take()); // 앞 프로세스를 먼저 내린다(메모리)
            live = start_live(o, lang, away, all, files, unread, run);
        }
        if let Some(r) = &live {
            let t = r.tables_shared();
            return (live, Some(Ok(t)));
        }
    }
    (live, Some(run_lang(o, lang, away, all, files, unread, run).map(shared)))
}

/// 파일을 고치기 전에 손볼 언어 — 알린 파일을 고치면 다시 읽을 언어 가운데, (언어 이름, 읽개가 이미 떠 있나).
/// 떠 있는 읽개는 재워 둔 부분이 있을 수 있어(`Live::wake`) 함께 돌려주고, 내려가 있는 읽개는 한 번 띄운 적이 있을 때만(`started`) 돌려준다.
/// 떠 있는 읽개의 쉬는 때를 늘리지는 않는다(읽기만 하는 대화가 읽개를 오래 붙잡지 않게).
#[allow(clippy::too_many_arguments)] // affected 의 몫 + 읽개 상태 둘
fn wake_plan(poked: &[String], files: &[String], has_refs: bool, tree_js: bool, away: &Away, up: impl Fn(Lang) -> bool, started: impl Fn(Lang) -> bool) -> Vec<(Lang, bool)> {
    let (langs, _) = affected(&touching(poked, files, files), has_refs, tree_js, away);
    langs.into_iter().filter_map(|l| if up(l) { Some((l, true)) } else { started(l).then_some((l, false)) }).collect()
}

const NAP: std::time::Duration = std::time::Duration::from_millis(20); // 멈추라는 말을 보는 사이

/// d 만큼 잔다. 그 사이에 stop 이 서면 바로 true.
fn nap(d: std::time::Duration, stop: &AtomicBool) -> bool {
    let until = std::time::Instant::now() + d;
    loop {
        if stop.load(Ordering::SeqCst) {
            return true;
        }
        let left = until.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return false;
        }
        std::thread::sleep(left.min(NAP));
    }
}

/// 같은 알림은 한 번만
fn tell(shown: &mut std::collections::HashSet<String>, notes: Vec<String>, say: &mut dyn FnMut(Said)) {
    for n in notes.into_iter().filter(|n| !n.starts_with(GAP)) {
        if shown.insert(n.clone()) {
            say(Said::Log(note_line(&n)));
        }
    }
}

/// 알림 한 줄(지도 자료의 글 — 한국어로 지어 둔 것)을 지금 언어로. 못 옮기면 그렇다고만 알린다(원문은 graph.json 의 index_notes).
fn note_line(n: &str) -> String {
    match i18n::note(n) {
        Some(text) => trf("알림: {}", &[&text]),
        None => tr("알림: 읽기 알림 하나를 옮기지 못했다 — graph.json 의 index_notes 에 원문이 있다"),
    }
}

/// 짓기 오류(한국어로 지은 것 포함)를 사람에게 보일 때 지금 언어로. 못 옮기면 그대로.
fn shown_err(e: &str) -> String {
    i18n::show(e)
}

/// 처음 한 번 만든 뒤 바뀐 파일을 TICK 마다 보고, 그 파일이 닿는 언어의 읽개만 다시 돌려 graph.json 을 새로 쓴다.
/// 컴파일러 참조(--refs)는 처음 결과를 쓴다. 읽개가 실패하면 그 언어는 앞 결과를 쓰고 알린다.
/// 처음 짓기에서 읽개 실이 모음 쪽에 보내는 소식
enum Ev {
    /// 엔진이 도는 언어(번호)가 문법만 읽은 표 · 알림 — 엔진에 묻기 전
    Early(usize, Vec<String>, Vec<String>),
    /// 언어(번호) 하나가 끝났다
    Done(usize, EvGot),
    /// 따로 돌린 정의 목록이 끝났다
    Defs((Defs, Vec<String>)),
}

/// 읽개 하나의 결과 — (띄워 둔 읽개, 쓰임 표 · 알림, 읽개가 함께 낸 정의 목록)
type EvGot = (Option<Box<dyn readers::Live>>, Result<(Vec<readers::Table>, Vec<String>), String>, Option<(String, String)>, std::time::Duration);

/// 임시 지도를 쓰는 폴더 이름 — 진짜 프로젝트 폴더 옆의 딴 이름이라 지도 · 규칙 · 캐시가 섞이지 않는다
pub fn shadow_id(repo: &str) -> String {
    format!("{repo}~prov")
}

/// 이 수를 넘는 저장소는 임시 지도를 안 낸다(타입 엔진 · 임시 그래프 · 지도 · 색인이 한꺼번에 메모리를 쓰지 않게)
const PROVISIONAL_MAX_FILES: usize = 12_000;

pub fn watch(o: &Opts) -> Result<(), String> {
    watch_until(o, &AtomicBool::new(false), &mut print)
}

/// watch — 찍는 대신 say 로 넘기고, stop 이 서면 Ok 로 돌아온다(띄워 둔 읽개는 함께 내린다). stop 이 선 뒤에는
/// graph.json 을 새로 쓰기 시작하지 않는다. 새 방식은 stop 이 도는 읽개를 묶음째 죽이고, 옛 명령은 끊지 않는다.
/// 이미 시작한 쓰기는 끝까지 간다 — 그 프로젝트의 자료를 지우려면 이 함수가 돌아온 것을 보고(join) 지운다.
pub fn watch_until(o: &Opts, stop: &AtomicBool, say: &mut dyn FnMut(Said)) -> Result<(), String> {
    if stop.load(Ordering::SeqCst) {
        return Ok(());
    }
    let clock = std::time::Instant::now();
    phase("begin");
    let engines = Engines::of(o); // 읽개를 띄우기 전에 — 처음 읽는 사이에 깐 것은 다음 고침에서 달라진 것으로 보인다
    let Some(turn) = take_slot(o, stop, say) else { return Ok(()) };
    // 옛 명령에는 stop 을 안 넘긴다 — 읽개를 따로 묶지 않게
    let halt = o.server.then_some(stop);
    let facts = o.facts_dir();
    let run = readers::Run { deadline: o.deadline(), stop: halt, facts: Some(&facts), ..Default::default() };
    let mut tree = Tree::new(o)?;
    let mut files = code_files(o, &tree.all);
    let (mut aside, mut odd) = (tree.aside.clone(), tree.odd.clone());
    // 읽기 전에 도장을 찍어 둔다 — 처음 읽는 사이에 고친 파일도 다음 차례에 다시 읽게
    let mut seen = stamps(&o.root, &tree.all);
    let sites: Vec<String> = o.sites.iter().map(|p| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))).collect::<Result<_, _>>()?;
    // 언어마다 · 바탕 그래프를 함께 돌린다(서로 기다리지 않게).
    // 셋째 = 띄워 둔 문법 읽개가 처음 읽기와 함께 낸 정의 목록(정의 표, 같은 파일 안 부름 표) — 문법 읽개 말고는 늘 None
    type Got = EvGot;
    let quiet = unread_files(o, &tree.all, &files, &aside);
    let (all, code, unread) = (&tree.all, &files, &quiet);
    // TS 읽개가 읽는 파일은 TS · 문법 읽개만 기다린다(node 에 묻는 0.3초를 다른 언어가 기다리지 않게) — 먼저 닿은 실이 묻고 다른 실은 그 답을 쓴다
    let (away, knowing) = (Away::of(o, all).knowing_odd(o, all, tree.odd.clone()), std::sync::OnceLock::<Away>::new());
    phase("listed");
    // 새 띄우기에서 문법 읽개를 띄워 두면 정의 목록은 그 프로세스가 처음 읽기와 함께 낸다(같은 파일을 두 프로세스가 읽지 않게).
    // 못 띄우거나 읽개가 함께 내지 못하면 아래에서 따로 돌린다. 문법 읽개가 읽을 파일이 없으면 처음부터 따로 나란히 돌린다.
    let together = o.server && !code.is_empty() && o.tool_for(Tool::Tsread).is_some() && tree_lists(o.java_elsewhere(), &away, code).is_some();
    // 두 빠르기 — 엔진이 도는 언어(Rust)가 문법만 읽은 표를 먼저 내고, 나머지 읽개가 모두 끝나면 그 표로 임시 그래프를 따로 써 서버에 알린다.
    // 진짜 graph.json · 지도 · 규칙 파일은 엔진 답이 올 때까지 안 건드린다. 엔진이 끝난 뒤의 길은 이 조각이 없을 때와 똑같다.
    let provisional_on = o.server && o.provisional && code.len() <= PROVISIONAL_MAX_FILES;
    let (got, based, own, late) = std::thread::scope(|s| {
        let (away, knowing, run) = (&away, &knowing, &run);
        let (tx, rx) = std::sync::mpsc::channel::<Ev>();
        if !together {
            let tx = tx.clone();
            s.spawn(move || {
                let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read_defs(o, code, run))).unwrap_or_else(|_| (Default::default(), vec![kof("정의 목록 실이 멈췄다", &[])]));
                let _ = tx.send(Ev::Defs(got));
            });
        }
        for (i, lang) in Lang::ALL.into_iter().enumerate() {
            let tx = tx.clone();
            s.spawn(move || {
                let sink = |tables: Vec<String>, notes: Vec<String>| {
                    let _ = tx.send(Ev::Early(i, tables, notes));
                };
                let early: Option<readers::Early<'_>> = (provisional_on && lang == Lang::Rs).then_some(&sink);
                let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Got {
                    let began = std::time::Instant::now();
                    let away = if matches!(lang, Lang::Ts | Lang::Tree) { knowing.get_or_init(|| away.clone().knowing_ts(o, all, None, None, run)) } else { away };
                    match start_live_with(o, lang, away, all, code, unread, together && lang == Lang::Tree, run) {
                        Some(mut r) => {
                            let t = r.tables_shared();
                            let d = r.defs();
                            let cost = began.elapsed();
                            if std::env::var_os("CODE_LANES_TIMING").is_some() {
                                eprintln!("live {} ready in {} ms", lang.key(), cost.as_millis());
                            }
                            (Some(r), Ok(t), d, cost)
                        }
                        None => (None, run_lang_early(o, lang, away, all, code, unread, run, early).map(shared), None, std::time::Duration::ZERO),
                    }
                }))
                .unwrap_or_else(|_| (None, Err(kof("읽개 실 하나가 멈췄다", &[])), None, std::time::Duration::ZERO));
                let _ = tx.send(Ev::Done(i, got));
            });
        }
        drop(tx);
        let based = base(o, code);
        let mut got: Vec<Option<Got>> = Lang::ALL.iter().map(|_| None).collect();
        let (mut own, mut early) = (None, std::collections::BTreeMap::new());
        let (mut shown, mut late) = (false, None);
        for ev in rx {
            match ev {
                Ev::Early(i, tables, notes) => {
                    early.insert(i, (tables, notes));
                }
                Ev::Done(i, one) => got[i] = Some(one),
                Ev::Defs(d) => own = Some(d),
            }
            // 엔진을 아직 기다리는 언어가 있고, 나머지 읽개 · 정의 목록이 모두 끝났을 때 한 번
            let pending = early.keys().any(|i| got[*i].is_none());
            let rest_done = got.iter().enumerate().all(|(i, g)| g.is_some() || early.contains_key(&i));
            if shown || !pending || !rest_done || stop.load(Ordering::SeqCst) {
                continue;
            }
            let Ok((base, base_kinds)) = &based else { continue };
            let tree_defs = got[Lang::ALL.iter().position(|l| *l == Lang::Tree).unwrap_or(0)].as_ref().and_then(|g| g.2.clone());
            let defs = match (together, &own, tree_defs) {
                (false, Some((d, n)), _) => Some((d.clone(), n.clone())),
                (true, _, Some((table, local))) => Some((Defs { defs: by_file(&table), local: by_file(&local) }, Vec::new())),
                // 띄워 둔 읽개가 정의를 못 냈다 — 엔진이 끝난 뒤에 어차피 따로 돌릴 정의 목록을 지금 돌려 두고 그때 다시 쓴다
                (true, _, None) => Some(late.get_or_insert_with(|| read_defs(o, code, run)).clone()),
                _ => None,
            };
            let Some((defs, defs_notes)) = defs else { continue };
            let mut out = std::collections::BTreeMap::new();
            let mut ok = true;
            for (i, lang) in Lang::ALL.into_iter().enumerate() {
                match (got[i].as_ref(), early.get(&i)) {
                    (Some((_, Ok((t, n)), _, _)), _) => {
                        out.insert(lang, (t.clone(), n.clone()));
                    }
                    (None, Some((t, n))) => {
                        out.insert(lang, (t.iter().cloned().map(readers::Table::new).collect(), n.clone()));
                    }
                    _ => ok = false, // 읽개가 실패했다 — 진짜 짓기가 오류로 끝난다
                }
            }
            shown = true;
            if !ok {
                continue;
            }
            let prov = Opts { repo: shadow_id(&o.repo), lock: None, ahead: None, map_rules: None, ..o.clone() };
            let held = Held {
                o: &prov,
                sites: sites.clone(),
                base: base.clone(),
                base_kinds: base_kinds.clone(),
                base_files: code.iter().cloned().collect(),
                out,
                failed: Default::default(),
                stale: Default::default(),
                live: Default::default(),
                away: knowing.get().unwrap_or(away).clone(),
                defs,
                defs_notes,
                cuts: tree.cuts.clone(),
                unread: unread.clone(),
                asm: Default::default(),
                size: Default::default(),
                calm: Default::default(),
                engines: Default::default(),
            };
            match held.emit(&tree.all, code, &tree.commit, false) {
                Ok(_) => {
                    phase("provisional");
                    say(Said::Provisional);
                }
                Err(why) => say(Said::Log(trf("알림: 임시 지도를 못 썼다 — {}", &[&why]))),
            }
        }
        let own = (!together).then(|| own.unwrap_or_else(|| (Default::default(), vec![kof("정의 목록 실이 멈췄다", &[])])));
        (got.into_iter().map(|g| g.unwrap_or_else(|| (None, Err(kof("읽개 실 하나가 멈췄다", &[])), None, std::time::Duration::ZERO))).collect::<Vec<Got>>(), based, own, late)
    });
    phase("read");
    // 처음 읽는 동안 멈추라고 했으면 읽기 결과(실패 포함)는 보지 않는다 — 띄운 읽개는 got 과 함께 내려간다
    if stop.load(Ordering::SeqCst) {
        return Ok(());
    }
    if run.expired() {
        return Err(TIMED_OUT.into());
    }
    let (mut out, mut live, mut calm) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::new(), Calm::default());
    let mut together_defs = None;
    for (lang, (r, t, d, cost)) in Lang::ALL.into_iter().zip(got) {
        out.insert(lang, t?);
        if let Some(r) = r {
            live.insert(lang, r);
            calm.cost.insert(lang, cost);
        }
        together_defs = together_defs.or(d);
    }
    // 문법 읽개가 함께 낸 정의 목록 — 없으면(못 띄웠다 · 옛 읽개) 지금 따로 돌린다
    let (defs, defs_notes) = match (own, together_defs) {
        (Some(own), _) => own,
        (None, Some((table, local))) => (Defs { defs: by_file(&table), local: by_file(&local) }, Vec::new()),
        (None, None) => late.unwrap_or_else(|| read_defs(o, &files, &run)),
    };
    let (base, base_kinds) = based?;
    let base_files = files.iter().cloned().collect();
    let cuts = tree.cuts.clone();
    let away = knowing.into_inner().unwrap_or(away);
    let mut held = Held { o, sites, base, base_kinds, base_files, out, failed: Default::default(), stale: Default::default(), live, away, defs, defs_notes, cuts, unread: quiet, asm: Default::default(), size: Default::default(), calm, engines };
    phase("assembled");
    let first = held.emit(&tree.all, &files, &tree.commit, false)?;
    phase("emitted");
    if o.server {
        trim_heap();
    }
    drop(turn);
    if o.server {
        say(Said::Folders(folders(&files, &held.unread)));
    }
    say(Said::Wrote);
    say(Said::Out(trf("{} · 처음 {}초", &[&first, &format!("{:.1}", clock.elapsed().as_secs_f64())])));
    let mut shown: std::collections::HashSet<String> = std::collections::HashSet::new();
    tell(&mut shown, held.notes(&files), say);
    say(Said::Log(trf("watch: {} 의 바뀐 파일을 {}초마다 본다", &[&o.root.display(), &TICK.as_secs()])));
    // 깨우개(inotify) — 고친 것을 곧바로 알아채게 한다. 못 달면 None 이고, 있어도 TICK 마다 훑는 길은 그대로다
    // CODE_LANES_WATCH_POLL — 깨우개 없이 TICK 마다 훑기만(inotify 가 안 닿는 파일계 · 앞뒤 견줌용)
    let mut wake = if std::env::var_os("CODE_LANES_WATCH_POLL").is_some() { None } else { notify::Wake::new(&o.root, &tree.all, &tree.aside) };
    let mut looked = std::time::Instant::now();
    // 처음 읽는 사이(길면 수 초)에 고친 파일은 깨우개를 달기 전이라 사건이 없다 — 도장은 읽기 전에 찍어 두었으니 처음 한 번은 틱을 기다리지 않고 바로 본다
    let mut at_once = true;
    // 지난 바퀴가 깨우는 소리(사건)로 돈 것인가 — 그럴 때만 LOOK_GAP 을 둔다. 사건 없이 TICK 만 지난 바퀴 뒤에는 기다리지 않는다:
    // 그 100ms 안에 고친 파일은 그만큼 늦게 알아챘다(고친 뒤 반영 p95 에 그대로 얹힘)
    let mut last_woke = false;
    // 지난 훑기에서 달라진 것이 없었고 더 볼 것도 남지 않았다(처음 보는 폴더 · 새로 단 폴더 없음) — 이때만 조용한 틱의 훑기를 CALM_LOOK 까지 거른다
    let mut steady = false;
    // 고침이 마지막으로 반영된 때(처음 지은 때) — rest 만큼 지나면 띄워 둔 읽개를 내리고, 놓인 힙을 돌려준다
    let (mut still_since, mut resting, mut heap_loose) = (std::time::Instant::now(), false, false);
    for lang in held.live.keys() {
        held.calm.used.insert(*lang, still_since);
    }
    loop {
        let (mut force, mut skip) = (false, false);
        // 깨울 때 들은 것 — 들은 파일이 모두 쓰기를 마쳤으면 가라앉기를 곧 끝낸다(notify::Wake::settle_after)
        let mut woken: Option<notify::Heard> = None;
        if !std::mem::take(&mut at_once) {
            match wake.as_mut() {
                Some(w) => {
                    // 지도에 안 닿는 사건이 잇달아도 도장을 LOOK_GAP 보다 자주 훑지 않는다(고친 지 오래면 기다림 없음)
                    if last_woke && nap(LOOK_GAP.saturating_sub(looked.elapsed()), stop) {
                        return Ok(());
                    }
                    match w.wait(TICK, stop) {
                        notify::Rang::Stop => return Ok(()),
                        notify::Rang::Quiet => {
                            last_woke = false;
                            skip = steady && w.covers() && looked.elapsed() < CALM_LOOK && tree.listed.elapsed() < RELIST;
                        }
                        notify::Rang::Heard(h) => {
                            last_woke = true;
                            force = h.lost || h.born_in.iter().any(|d| !tree.dirs.contains_key(d));
                            woken = Some(h);
                        }
                    }
                }
                None => {
                    if nap(TICK, stop) {
                        return Ok(());
                    }
                }
            }
        }
        // 뿌리가 통째로 바뀌었다 — 사건이 없었으니 목록부터 다시 뽑고 새 폴더에 단다
        if wake.as_ref().is_some_and(notify::Wake::moved) {
            force = true;
            held.live.clear(); // 띄워 둔 읽개는 뜰 때의 뿌리 경로를 쥐고 있어 새 자리의 파일을 모두 "프로젝트 밖" 으로 본다
        }
        let seen_now = if skip {
            None
        } else {
            let was = tree.listed;
            let got = tree.look(o, force);
            looked = std::time::Instant::now();
            steady = false;
            let mut fresh = false;
            if let (Some(w), true) = (wake.as_mut(), tree.listed != was) {
                fresh = w.sync(&tree.all, &tree.aside); // 목록을 새로 뽑았다 — 새 폴더에도 단다
            }
            Some((got, fresh))
        };
        let now = match seen_now {
            Some((Ok(s), _)) if s != seen || tree.aside != aside || tree.odd != odd => s,
            None | Some((Ok(_), _)) => {
                if let Some((_, fresh)) = seen_now {
                    steady = !fresh && !tree.dirs.values().any(|s| *s == UNSEEN);
                }
                // 물음이 곧 고칠 것 같다고 알린 파일의 언어 가운데 쉬는 읽개를 미리 띄운다 — 고침이 오면 띄우는 값 없이 바로 읽는다
                if let Some(poke) = &o.poke {
                    let poked = poke.take();
                    if !poked.is_empty() && !stop.load(Ordering::SeqCst) {
                        let wake = wake_plan(&poked, &files, o.java_elsewhere(), tree_reads_js(&files, &held.away), &held.away, |l| held.live.contains_key(&l), |l| held.calm.cost.contains_key(&l));
                        for (lang, up) in wake {
                            // 읽는 일과 같은 자리를 쓴다(다른 프로젝트의 짓기와 겹치지 않게). 상태는 건드리지 않는다 — 지도는 그대로 답한다
                            let Some(turn) = wait_slot(stop, &mut || {}) else { return Ok(()) };
                            let facts = o.facts_dir();
                            let run = readers::Run { deadline: o.deadline(), stop: halt, facts: Some(&facts), ..Default::default() };
                            let began = std::time::Instant::now();
                            if !up {
                                if let Some(r) = start_live(o, lang, &held.away, &tree.all, &files, &held.unread, &run) {
                                    held.live.insert(lang, r);
                                    held.calm.used.insert(lang, std::time::Instant::now());
                                    resting = false;
                                }
                            }
                            // 재워 둔 부분(작은 설정의 TS 읽개 등)이 있으면 이 파일들이 닿는 것만 미리 깨운다
                            if let Some(r) = held.live.get_mut(&lang) {
                                if let Err(why) = r.wake(&poked, &run) {
                                    say(Said::Log(trf("알림: {} 읽개를 미리 깨우지 못해 내린다 — {}", &[&lang.shown(), &shown_err(&why)])));
                                    held.live.remove(&lang); // 다음 고침이 처음부터 다시 띄운다
                                }
                            }
                            drop(turn);
                            if std::env::var_os("CODE_LANES_TIMING").is_some() {
                                eprintln!("woke {} (up {up}) in {} ms", lang.key(), began.elapsed().as_millis());
                            }
                        }
                    }
                }
                // 고친 지 조금 지나 조용해지면 반영이 놓은 힙을 한 번 돌려준다(반영 시간에 얹지 않는다). 더 쉬면 읽개도 내린다
                if heap_loose && still_since.elapsed() >= SETTLED_TRIM {
                    heap_loose = false;
                    trim_heap();
                }
                match o.rest {
                    // 적응형: 읽개마다 다시 띄우는 값에 맞춰 하나씩 내린다. 모두 내려갔으면 모음의 기억도 놓는다
                    Some(ceiling) if o.rest_adaptive => {
                        let dropped = held.rest_idle(ceiling);
                        let all_down = held.live.is_empty() && still_since.elapsed() >= REST_FLOOR.min(ceiling);
                        if dropped || (all_down && !resting) {
                            if all_down {
                                held.forget_assembly();
                                resting = true;
                            }
                            heap_loose = false;
                            trim_heap();
                            if all_down && file_pages_drop_enabled() {
                                drop_file_pages();
                            }
                        }
                    }
                    Some(after) if !resting && still_since.elapsed() >= after => {
                        resting = true;
                        heap_loose = false;
                        held.rest();
                        if file_pages_drop_enabled() {
                            drop_file_pages();
                        }
                    }
                    _ => {}
                }
                continue;
            }
            Some((Err(e), _)) => {
                say(Said::Log(trf("알림: {}", &[&shown_err(&e)])));
                continue;
            }
        };
        mark_edit(diff(&seen, &now).iter().filter_map(|f| now.get(f)).map(|s| s.0).max());
        (still_since, resting) = (std::time::Instant::now(), false);
        lap("seen");
        // 쓰기가 끝났는지 — 깨우개가 있으면 사건이 QUIET 동안 없을 때까지(SETTLE 이 상한), 없으면 SETTLE 만큼 기다렸다 다시 본다
        // 기다리는 사이에 들은 새 폴더 · 큐 넘침도 두 번째 훑기에 force 로 돌려준다 — 안 그러면 목록 다시 뽑기가 RELIST(최대 10초)로 늦는다
        let (stopped, relist) = match wake.as_mut() {
            Some(w) => {
                let settled = w.settle_after(woken.as_ref(), QUIET, SETTLE, stop);
                if settled.early {
                    lap("settle:early"); // 들은 파일이 모두 닫혀 QUIET 를 기다리지 않았다
                }
                (settled.stop, settled.heard.lost || settled.heard.born_in.iter().any(|d| !tree.dirs.contains_key(d)))
            }
            None => (nap(SETTLE, stop), false),
        };
        if stopped {
            return Ok(());
        }
        let was = tree.listed;
        let again = tree.look(o, relist);
        looked = std::time::Instant::now();
        if let (Some(w), true) = (wake.as_mut(), tree.listed != was) {
            w.sync(&tree.all, &tree.aside);
        }
        if again.ok().as_ref() != Some(&now) {
            continue; // 아직 쓰는 중 — 다음 차례에 다시 본다
        }
        lap("settled");
        let changed = diff(&seen, &now);
        let kinds: Vec<(char, String)> = changed.iter().map(|f| (if !seen.contains_key(f) { 'A' } else if !now.contains_key(f) { 'D' } else { 'M' }, f.clone())).collect();
        seen = now;
        aside.clone_from(&tree.aside);
        odd.clone_from(&tree.odd);
        let clock = std::time::Instant::now();
        let Some(turn) = take_slot(o, stop, say) else { return Ok(()) };
        lap("plan:slot");
        let facts = o.facts_dir();
        let run = readers::Run { deadline: o.deadline(), stop: halt, facts: Some(&facts), ..Default::default() };
        let next = code_files(o, &tree.all);
        lap("plan:code");
        // 읽지 않는 파일이 생기거나 없어졌으면 읽개 없이 지도만 다시 쓴다
        let quiet = unread_files(o, &tree.all, &next, &aside);
        let listed = quiet != held.unread;
        // 생기고 없어진 것 — 도장이 없는 파일(aside)은 changed 에 없어 따로 알려야 문법 읽개가 다시 잇는다
        let came_or_went: Vec<(char, String)> = {
            let (old, new): (std::collections::HashSet<&String>, std::collections::HashSet<&String>) = (held.unread.iter().collect(), quiet.iter().collect());
            new.difference(&old).map(|f| ('A', (*f).clone())).chain(old.difference(&new).map(|f| ('D', (*f).clone()))).collect()
        };
        held.unread = quiet;
        let recut = held.cuts != tree.cuts;
        held.cuts.clone_from(&tree.cuts);
        // 대신 읽는 언어가 달라졌으면(도구를 깔았다 · tsconfig.json 을 더했다) 그 언어와 문법 읽개를 새로 띄운다 — 읽을 파일이 갈린다
        lap("plan:unread");
        let ts_held = held.away.ts.take();
        let away = Away::of(o, &tree.all).knowing_odd(o, &tree.all, tree.odd.clone());
        let mut flipped: Vec<Lang> = if away == held.away { Vec::new() } else { Lang::EXACT.into_iter().filter(|l| away.has(*l) != held.away.has(*l) || away.odd.of(*l) != held.away.odd.of(*l)).chain([Lang::Tree]).collect() };
        // 엔진을 깔았거나 판을 올렸으면 그 읽개를 새로 띄워 처음부터 읽는다("ty 를 깔고 Python 파일을 고치면 된다" 는 답의 말이 맞게)
        let engines = Engines::of(o);
        let new_node = engines.node != held.engines.node;
        if engines.ty != held.engines.ty && files.iter().any(|f| Lang::Py.source(f, &away)) {
            flipped.push(Lang::Py);
        }
        if new_node && ts_held.is_some() {
            flipped.push(Lang::Ts);
            held.live.remove(&Lang::Ts);
        }
        held.engines = engines;
        // TS 읽개가 읽는 파일 — 낡지 않았으면 앞 답 그대로, 아니면 떠 있는 읽개에게 다시 묻는다
        let ts_moved = ts_held.as_ref().is_some_and(|own| own.confs.iter().any(|c| changed.contains(c)));
        let away = away.knowing_ts(o, &tree.all, ts_held.as_ref().filter(|own| !new_node && !ts_own_stale(own, &kinds)), held.live.get_mut(&Lang::Ts), &run);
        let (was, now) = (ts_held.as_deref(), away.ts.as_deref());
        if ts_moved || was.map(|t| &t.leaves) != now.map(|t| &t.leaves) {
            flipped.push(Lang::Ts); // 설정 글이 바뀌었거나 돌릴 설정이 달라졌다 — 설정마다 하나인 읽개를 새로 띄운다
        }
        let ts_reads = was.map(|t| &t.files) != now.map(|t| &t.files);
        if ts_reads {
            if let Some(r) = held.live.get_mut(&Lang::Tree) {
                r.ts_reads(away.ts.as_ref());
            }
        }
        lap("plan:away");
        held.away = away.clone();
        let (langs, stale) = affected(&touching(&changed, &files, &next), o.java_elsewhere(), tree_reads_js(&next, &away), &away);
        let mut langs = with_listing(langs, &files, &next);
        if listed || ts_reads {
            langs.push(Lang::Tree); // TS 읽개가 읽는 파일이 달라졌으면 나머지를 다시 가른다. 읽지 않는 파일도 가져오기의 대상이다(tree_paths) — 생기거나 없어지면 다시 잇는다
        }
        langs.extend(flipped.iter().copied());
        langs.sort();
        langs.dedup();
        // Java 읽개가 맡으면 .java 도 다시 읽고, 아니면 Java 는 빼서 .java 는 앞처럼 참조(stale) · 문법 읽개 몫으로 둔다
        let (langs, stale): (Vec<Lang>, _) = if o.java_owned() { (langs, Vec::new()) } else { (langs.into_iter().filter(|l| *l != Lang::Java).collect(), stale) };
        let grew = stale.iter().any(|f| !held.stale.contains(f));
        // 읽개가 다시 돌지 않는 파일(컴파일러 참조 몫 Java 등)도 정의 자리는 새로. 읽개가 도는 바퀴면 정의 읽기를 읽개들과 나란히 돌린다(아래 scope) — 차례로 하면 그만큼 얹힌다
        lap("plan:affected");
        let (defs_read, mut moved) = held.defs_plan(&changed, &next);
        lap("plan:defs");
        let defs_read = if !langs.is_empty() || defs_read.is_empty() {
            defs_read
        } else {
            let got = read_defs(o, &defs_read, &run);
            moved = held.defs_apply(defs_read, got, moved);
            Vec::new()
        };
        if langs.is_empty() && next == files && !listed && !grew && !moved && !recut {
            continue; // 지도에 닿지 않는 바뀜(읽지 않는 파일의 내용 등)
        }
        let (before, after): (std::collections::HashSet<&str>, std::collections::HashSet<&str>) = (files.iter().map(String::as_str).collect(), next.iter().map(String::as_str).collect());
        let mut told: std::collections::BTreeMap<Lang, Vec<(char, String)>> = langs.iter().map(|&l| (l, kinds.iter().filter(|(_, f)| tell_live(l, f, &before, &after)).cloned().collect())).collect();
        if let Some(tree_told) = told.get_mut(&Lang::Tree) {
            let new: Vec<(char, String)> = came_or_went.into_iter().filter(|(_, f)| !tree_told.iter().any(|(_, g)| g == f)).collect();
            tree_told.extend(new);
        }
        files = next;
        held.stale.extend(stale);
        // 언어마다 함께 돌린다 — 띄워 둔 읽개는 꺼내 실로 넘기고 끝나면 돌려 둔다. 결과는 언어 차례(BTreeMap)로 담겨 graph.json 의 차례는 그대로다.
        let jobs: Vec<(Lang, Running)> = langs.iter().map(|&l| (l, held.live.remove(&l))).collect();
        // 정의 목록은 띄워 둔 문법 읽개에게 묻는다 — 읽개는 질의를 이미 컴파일해 두었다(한 번 도는 `defs` 는 파일 하나에도 TS 약 0.18초).
        // 이번에 그 읽개를 돌리지 않으면 따로 떼어 정의 실이 쓰고, 돌리면 그 읽개의 실이 다시 읽은 뒤에 묻는다. 띄워 둔 읽개가 없거나 못 내면 한 번 돌린다.
        let tree_in_jobs = jobs.iter().any(|(l, live)| *l == Lang::Tree && live.is_some());
        let tree_spare: Running = if tree_in_jobs || langs.contains(&Lang::Tree) || defs_read.is_empty() { None } else { held.live.remove(&Lang::Tree) };
        let (all, code, unread) = (&tree.all, &files, &held.unread);
        let (away, run) = (&away, &run);
        let defs_files: &[String] = &defs_read;
        lap("read:plan");
        type Got = (Lang, Running, Outcome, Option<(Defs, Vec<String>)>);
        let (done, defs_got): (Vec<Got>, _) = std::thread::scope(|s| {
            let defs_thread = (!defs_read.is_empty() && !tree_in_jobs).then(|| {
                s.spawn(move || {
                    let got = defs_via(o, defs_files, tree_spare, run);
                    lap("read:defs");
                    got
                })
            });
            let hs: Vec<_> = jobs
                .into_iter()
                .map(|(lang, live)| {
                    let (renew, changes) = (flipped.contains(&lang) || changed.iter().any(|f| setup(lang, f)), told[&lang].as_slice());
                    (
                        lang,
                        s.spawn(move || {
                            let (live, got) = reread(o, lang, away, live, changes, renew, all, code, unread, run);
                            lap(&format!("read:{}", lang.key()));
                            // 문법 읽개가 이 바퀴에 돌았으면 같은 읽개에게 정의 목록도 묻는다(읽개가 쓰는 동안은 한 줄기만 쓸 수 있다)
                            if lang == Lang::Tree && tree_in_jobs && !defs_files.is_empty() {
                                let (defs, live) = defs_via(o, defs_files, live, run);
                                lap("read:defs");
                                return (live, got, Some(defs));
                            }
                            (live, got, None)
                        }),
                    )
                })
                .collect();
            let done = hs
                .into_iter()
                .map(|(lang, h)| {
                    let (live, got, defs) = h.join().unwrap_or_else(|_| (None, Some(Err(kof("읽개 실이 멈췄다", &[]))), None));
                    (lang, live, got, defs)
                })
                .collect();
            let defs_got = defs_thread.map(|h| h.join().unwrap_or_else(|_| ((Defs::default(), vec![kof("정의 목록 실이 멈췄다", &[])]), None)));
            (done, defs_got)
        });
        lap("read:joined");
        let mut defs_from_tree = None;
        let done: Vec<(Lang, Running, Outcome)> = done
            .into_iter()
            .map(|(lang, live, got, defs)| {
                defs_from_tree = defs_from_tree.take().or(defs);
                (lang, live, got)
            })
            .collect();
        // 읽개의 실이 멈춰 정의 목록을 못 받았으면(읽개가 읽다 죽은 것은 defs_via 가 한 번 도는 길로 받는다) 여기서 한 번 돌려 받는다 — 정의 목록이 옛것으로 남지 않게
        if tree_in_jobs && defs_from_tree.is_none() && !defs_read.is_empty() {
            defs_from_tree = Some(read_defs(o, &defs_read, run));
        }
        if let Some((got, spare)) = defs_got {
            if let Some(r) = spare {
                held.live.insert(Lang::Tree, r);
                held.calm.used.insert(Lang::Tree, std::time::Instant::now()); // 정의 목록을 물었으니 쓴 것이다
            }
            held.defs_apply(defs_read, got, false);
        } else if let Some(got) = defs_from_tree {
            held.defs_apply(defs_read, got, false);
        }
        for (lang, live, got) in done {
            if let Some(r) = live {
                held.live.insert(lang, r);
            }
            match got {
                None => {}
                Some(Ok(r)) => {
                    held.out.insert(lang, r);
                    held.failed.remove(&lang);
                }
                Some(Err(e)) => {
                    held.failed.insert(lang, kof("{} 읽개가 실패해 앞 결과를 그대로 쓴다 — {}", &[&lang.name(), &e]));
                }
            }
        }
        let read = clock.elapsed().as_secs_f64();
        lap("read");
        let names: Vec<String> = langs.iter().map(|l| l.shown()).collect();
        let eg: Vec<&str> = changed.iter().take(3).map(String::as_str).collect();
        if stop.load(Ordering::SeqCst) {
            return Ok(()); // 읽는 동안 멈추라고 했으면 쓰지 않는다
        }
        if run.expired() {
            return Err(TIMED_OUT.into()); // 덜 읽은 것으로 덮지 않는다
        }
        let wrote = held.emit(&tree.all, &files, &tree.commit, true);
        drop(turn);
        lap("wrote");
        still_since = std::time::Instant::now();
        heap_loose = o.server;
        for lang in &langs {
            held.calm.used.insert(*lang, still_since);
        }
        match wrote {
            Ok(s) => {
                if o.server {
                    say(Said::Folders(folders(&files, &held.unread)));
                }
                say(Said::Wrote);
                let reread = if names.is_empty() { tr("없음") } else { names.join(" · ") };
                say(Said::Out(trf("{} · 바뀐 파일 {}개({}) · 다시 읽은 언어 {} · {}초(읽개 {}초)", &[&s, &changed.len(), &eg.join(", "), &reread, &format!("{:.1}", clock.elapsed().as_secs_f64()), &format!("{read:.1}")])));
            }
            Err(e) => say(Said::Log(trf("알림: {}", &[&shown_err(&e)]))),
        }
        tell(&mut shown, held.notes(&files), say);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::testkit::{git_ok, temp};
    use std::collections::HashMap;

    /// 나눠 쥔 표를 글로 — 견주기용
    fn plain(t: Vec<readers::Table>) -> Vec<String> {
        t.iter().map(|t| t.to_string()).collect()
    }

    /// 구역 수는 쓰는 쪽이 CODE_LANES_ARENA_MAX=N(양수)을 줄 때만 묶는다 — 없거나 0 · 음수 · 못 읽는 값이면 건드리지 않고, glibc 의 MALLOC_ARENA_MAX 가 있으면 그쪽 뜻을 따른다.
    #[test]
    fn arena_limit_is_opt_in() {
        assert_eq!(arena_limit(None, None), None);
        assert_eq!(arena_limit(Some("2"), None), None);
        assert_eq!(arena_limit(Some("2"), Some("8")), None);
        assert_eq!(arena_limit(None, Some("2")), Some(2));
        assert_eq!(arena_limit(None, Some(" 3 ")), Some(3));
        assert_eq!(arena_limit(None, Some("0")), None);
        assert_eq!(arena_limit(None, Some("-1")), None);
        assert_eq!(arena_limit(None, Some("많이")), None);
    }

    /// git 은 ASCII 가 아닌 이름을 기본으로 따옴표와 8진수로 바꿔 낸다 — 그대로 읽으면 그 파일이 지도에서 통째로 빠진다.
    #[test]
    fn listing_keeps_non_ascii_names() {
        let d = std::env::temp_dir().join(format!("code-lanes-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        let sh = |a: &[&str]| std::process::Command::new("git").arg("-C").arg(&d).args(a).output().is_ok_and(|o| o.status.success());
        std::fs::write(d.join("src/인사.py"), "").unwrap();
        assert!(sh(&["init", "-q"]) && sh(&["config", "core.quotepath", "true"]) && sh(&["add", "src"]));
        std::fs::write(d.join("새 파일.py"), "").unwrap();
        let (all, _) = listing(&d, false).unwrap();
        let (strict, _) = listing(&d, true).unwrap(); // 새 방식도
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(all, ["src/인사.py", "새 파일.py"]);
        assert_eq!(strict, all);
    }

    #[test]
    fn searchable_of_gives_the_same_list_as_checking_each_file_then_cut() {
        use std::os::unix::fs::symlink;
        let d = std::env::temp_dir().join(format!("code-lanes-searchable-{}", std::process::id()));
        let outside = std::env::temp_dir().join(format!("code-lanes-searchable-out-{}", std::process::id()));
        for dir in [&d, &outside] {
            let _ = std::fs::remove_dir_all(dir);
        }
        std::fs::create_dir_all(d.join("a/deep/er")).unwrap();
        std::fs::create_dir_all(d.join("empty_dir")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let mut names = Vec::new();
        for i in 0..1300 {
            let f = format!("a/deep/er/f{i:04}.txt");
            std::fs::write(d.join(&f), "x").unwrap();
            names.push(f);
        }
        for f in ["top.txt", "a/mid.txt", "a/big.bin"] {
            std::fs::write(d.join(f), if f == "a/big.bin" { vec![b'z'; 300] } else { b"y".to_vec() }).unwrap();
            names.push(f.to_string());
        }
        std::fs::write(outside.join("secret.txt"), "s").unwrap();
        symlink("top.txt", d.join("link_in.txt")).unwrap(); // 안을 가리키는 파일 링크
        symlink(outside.join("secret.txt"), d.join("link_out.txt")).unwrap(); // 밖을 가리키는 파일 링크
        symlink("nowhere", d.join("dangling.txt")).unwrap();
        symlink("a", d.join("dirlink")).unwrap(); // 안을 가리키는 폴더 링크
        symlink(&outside, d.join("outlink")).unwrap(); // 밖을 가리키는 폴더 링크
        names.extend(["link_in.txt", "link_out.txt", "dangling.txt", "dirlink/mid.txt", "outlink/secret.txt", "empty_dir", "a", "gone.txt", "a/../top.txt"].map(String::from));
        names.sort();
        names.dedup();
        let want = |check_file: bool, max: (usize, u64)| {
            let listed: Vec<String> = names.iter().filter(|f| !check_file || d.join(f).is_file()).cloned().collect();
            cut(&d, listed, max).0
        };
        for check_file in [true, false] {
            for max in [(100_000, 200), (100_000, 1 << 20), (700, 200), (3, 200), (0, 200)] {
                let got = searchable_of(&d, names.clone(), check_file, max);
                assert_eq!(got, want(check_file, max), "check_file={check_file} max={max:?}");
            }
        }
        let got = searchable_of(&d, names.clone(), true, (100_000, 200));
        // 거른 것이 실제로 있는지 — 거르지 못해도 같게 나오는 헛시험이 아니게
        for kept in ["top.txt", "link_in.txt", "dirlink/mid.txt", "a/deep/er/f0000.txt"] {
            assert!(got.iter().any(|f| f == kept), "{kept}");
        }
        for dropped in ["link_out.txt", "dangling.txt", "outlink/secret.txt", "empty_dir", "a", "gone.txt", "a/big.bin"] {
            assert!(!got.iter().any(|f| f == dropped), "{dropped}");
        }
        for dir in [&d, &outside] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn walk_skips_hidden_vendor_and_cargo_target() {
        let d = std::env::temp_dir().join(format!("code-lanes-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for f in ["a.php", "lib/b.php", ".git/c.php", "vendor/x/d.php", "node_modules/e.js", "r/Cargo.toml", "r/target/f.rs", "t/target/g.php"] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "").unwrap();
        }
        let (all, commit) = listing(&d, false).unwrap();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(commit, "git 없음");
        assert_eq!(all, ["a.php", "lib/b.php", "r/Cargo.toml", "t/target/g.php"]);
    }

    /// TS 읽개가 이 파일들을 읽는다고 아는 Away (TypeScript 에게 묻지 않고 답만 넣는다)
    fn ts_reads(away: Away, files: &[&str]) -> Away {
        let own = readers::TsOwn { leaves: vec!["tsconfig.json".to_string()], files: files.iter().map(|f| f.to_string()).collect(), ..Default::default() };
        Away { ts: Some(Arc::new(own)), ..away }
    }

    #[test]
    fn a_change_reruns_only_the_readers_it_touches() {
        let changed = ["web/app.jsx", "svc/main.go", "README.md", "api/Foo.java", "tsconfig.base.json"].map(String::from);
        // 프로그램에 든 JSX 는 TS 읽개 몫, Java 는 컴파일러 참조 몫 — 문법 읽개는 다시 돌지 않는다
        // Lang::Java 는 .java 에 닿지만, --java-classpath 가 없으면 watch 가 뺀다
        let none = ts_reads(Away::default(), &["web/app.jsx", "src/api.ts"]);
        // tsconfig.base.json 은 문법 읽개도 읽는 JSON 이라(extends · references 줄) Tree 도 돈다. 그것을 빼면 돌지 않는다
        let (langs, stale) = affected(&changed, true, false, &none);
        assert_eq!(langs, [Lang::Go, Lang::Ts, Lang::Java, Lang::Tree]);
        assert_eq!(stale, ["api/Foo.java"]);
        assert_eq!(affected(&changed[..4], true, false, &none).0, [Lang::Go, Lang::Ts, Lang::Java]);
        let (langs, stale) = affected(&changed, false, false, &none); // 컴파일러 참조를 안 쓰면 알릴 것도 없고 Java 는 문법 읽개가 읽는다
        assert!(stale.is_empty());
        assert_eq!(langs, [Lang::Go, Lang::Ts, Lang::Java, Lang::Tree]);
        let (langs, _) = affected(&["lib/a.rb".to_string(), "docs/x.md".to_string()], true, false, &none);
        assert_eq!(langs, [Lang::Tree]);
        let (langs, _) = affected(&["scripts/check.mjs".to_string()], true, true, &none); // .mjs 는 프로그램에 들어도 문법 읽개가 함께 읽는다
        assert_eq!(langs, [Lang::Ts, Lang::Tree]);
        // .mjs 가 가져온 .ts 가 바뀌면 문법 읽개도 다시 — 그런 .mjs 가 없는 저장소는 TS 읽개만
        let ts = ["src/api.ts".to_string()];
        assert_eq!(affected(&ts, true, true, &none).0, [Lang::Ts, Lang::Tree]);
        assert_eq!(affected(&ts, true, false, &none).0, [Lang::Ts]);
        // 어느 프로그램에도 안 든 .js 는 문법 읽개 몫이라 그것이 다시 돈다(TS 읽개는 남이 가져온 파일일 수 있어 함께 듣는다)
        assert_eq!(affected(&["web/old.js".to_string()], true, false, &none).0, [Lang::Ts, Lang::Tree]);
        // Go 를 문법 읽개가 대신 읽으면 그 파일이 바뀔 때 문법 읽개도 다시 돈다(Go 는 알림만 다시 낸다). PHP 는 늘 둘이 함께 읽는다
        let away = none.clone().with(Lang::Go).with(Lang::Php);
        assert_eq!(affected(&["svc/main.go".to_string()], true, false, &away).0, [Lang::Go, Lang::Tree]);
        assert_eq!(affected(&["web/index.php".to_string()], true, false, &away).0, [Lang::Php, Lang::Tree]);
        assert_eq!(affected(&["web/index.php".to_string()], true, false, &none).0, [Lang::Php, Lang::Tree]);
    }

    #[test]
    fn tree_lists_take_the_files_of_languages_it_reads_instead() {
        let all: Vec<String> = ["a.php", "api/Foo.java", "lib/x.rs", "src/App.tsx", "src/api.ts", "svc/main.go", "tsconfig.json", "web/c.jsx"].map(String::from).into();
        let files: Vec<String> = all.iter().filter(|f| refgraph::is_code(f)).cloned().collect();
        // 정확한 읽개가 다 있으면 문법 읽개는 PHP(두 읽개가 함께 읽는다)와 Java 만(참조가 없을 때) — 프로그램에 든 .jsx 는 TS 읽개 몫
        let exact = ts_reads(Away::default(), &["src/App.tsx", "src/api.ts", "web/c.jsx"]);
        assert_eq!(tree_lists(false, &exact, &files).unwrap().1, ["a.php", "api/Foo.java", "tsconfig.json"]);
        assert!(!tree_reads_js(&files, &exact));
        // 프로그램이 담지 않은 .jsx · .ts 는 문법 읽개가 읽는다 — 아무도 안 읽는 파일이 없고, 둘이 읽는 파일도 없다
        let some = ts_reads(Away::default(), &["src/App.tsx"]);
        let (read, emit) = tree_lists(false, &some, &files).unwrap();
        assert_eq!(emit, ["a.php", "api/Foo.java", "src/api.ts", "tsconfig.json", "web/c.jsx"]);
        assert_eq!(read, ["a.php", "api/Foo.java", "src/api.ts", "tsconfig.json", "web/c.jsx", "src/App.tsx"]);
        assert!(tree_reads_js(&files, &some));
        for f in ["src/App.tsx", "src/api.ts", "web/c.jsx"] {
            let ts = Lang::Ts.source(f, &some) && !some.outside(Lang::Ts, f);
            assert!(ts != Lang::Tree.source(f, &some), "{f} 를 읽는 읽개는 하나여야 한다");
        }
        // TS 를 대신 읽으면 .ts · .tsx · .jsx 를 줄 낼 파일로, Go · PHP · Rust 를 대신 읽으면 그 파일도
        let away = Away::default().with(Lang::Ts).with(Lang::Go).with(Lang::Php).with(Lang::Rs);
        let (read, emit) = tree_lists(false, &away, &files).unwrap();
        assert_eq!(emit, ["a.php", "api/Foo.java", "lib/x.rs", "src/App.tsx", "src/api.ts", "svc/main.go", "tsconfig.json", "web/c.jsx"]);
        assert_eq!(read, emit);
        assert!(tree_reads_js(&files, &away));
    }

    #[test]
    fn files_outside_every_config_go_to_the_grammar_reader() {
        // go.mod · Cargo.toml 이 든 폴더 밖의 파일과 프로그램에 안 든 파일은 정확한 읽개가 읽지 않으므로 문법 읽개가 읽는다 — 안의 파일은 그대로 정확한 읽개 몫
        let all: Vec<String> = ["build.rs", "crates/c/Cargo.toml", "crates/c/src/lib.rs", "main.go", "scripts/x.ts", "scripts/y.js", "svc/go.mod", "svc/main.go", "svc/sub/a.go", "tools/gen.go", "web/src/app.ts", "web/src/b.js", "web/tsconfig.json"].map(String::from).into();
        let files: Vec<String> = all.iter().filter(|f| refgraph::is_code(f)).cloned().collect();
        let set = |d: &[&str]| d.iter().map(|x| x.to_string()).collect::<std::collections::BTreeSet<String>>();
        let away = ts_reads(Away { scopes: Arc::new([set(&["svc"]), set(&["crates/c"])]), ..Default::default() }, &["web/src/app.ts", "web/src/b.js"]);
        assert!(away.outside(Lang::Go, "tools/gen.go") && away.outside(Lang::Go, "main.go") && !away.outside(Lang::Go, "svc/sub/a.go"));
        assert!(!away.outside(Lang::Py, "x.py")); // 설정으로 읽을 곳을 정하지 않는 읽개(Python · PHP)는 밖이 없다
        let (_, emit) = tree_lists(false, &away, &files).unwrap();
        // 프로그램에 안 든 .js 도(TS 읽개가 읽지 않는다). go.mod · Cargo.toml 은 정확한 읽개가 읽지 않아 문법 읽개 몫(.toml 도 문법 읽개가 읽는 언어다)
        assert_eq!(emit, ["build.rs", "crates/c/Cargo.toml", "main.go", "scripts/x.ts", "scripts/y.js", "svc/go.mod", "tools/gen.go", "web/tsconfig.json"]);
        // 대신 읽는 언어면 설정 안팎 없이 다 문법 읽개 몫
        let (_, emit) = tree_lists(false, &away.clone().with(Lang::Go), &files).unwrap();
        assert_eq!(emit, ["build.rs", "crates/c/Cargo.toml", "main.go", "scripts/x.ts", "scripts/y.js", "svc/go.mod", "svc/main.go", "svc/sub/a.go", "tools/gen.go", "web/tsconfig.json"]);
        // watch: 설정 밖 .go 가 바뀌면 문법 읽개도 다시 돈다, 안의 .go 는 Go 읽개만
        assert_eq!(affected(&["tools/gen.go".to_string()], false, false, &away).0, [Lang::Go, Lang::Tree]);
        assert_eq!(affected(&["svc/sub/a.go".to_string()], false, false, &away).0, [Lang::Go]);
        // go.mod 를 더하면 설정 폴더가 달라져(같지 않은 Away) watch 가 문법 읽개를 새로 띄운다
        let more = Away { scopes: Arc::new([set(&["", "svc"]), set(&["crates/c"])]), ..away.clone() };
        assert_ne!(away, more);
        assert!(!more.outside(Lang::Go, "tools/gen.go"));
        // 문법 읽개가 없으면 설정 폴더도 없다 — 밖의 파일도 전처럼 정확한 읽개 몫(읽지는 못한다)
        assert!(!Away::default().outside(Lang::Go, "tools/gen.go"));
    }

    /// 진짜 node · readers/ts(typescript 까지)가 있어야 도는 시험의 도구 — 없으면 None(그 시험은 넘어간다)
    fn real_ts() -> Option<(PathBuf, PathBuf)> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers").canonicalize().ok()?;
        let has = |p: &str| dir.join("ts/node_modules").join(p).is_dir();
        let node = readers::find_tool(None, "CODE_LANES_NODE", "node").filter(|_| has("ts6") && has("tsgo"));
        if node.is_none() {
            eprintln!("node 나 readers/ts 의 typescript 가 없어 넘어간다");
        }
        Some((node?, dir))
    }

    /// 파일마다 읽는 읽개는 하나 — TypeScript 가 프로그램에 담는다고 답한 .ts · .js 는 TS 읽개, 나머지는 문법 읽개. 어느 쪽도 안 읽는 파일이 없다.
    #[test]
    fn every_js_family_file_has_exactly_one_reader() {
        let Some((node, dir)) = real_ts() else { return };
        let d = temp("ts-own");
        let root = d.join("src");
        let put = |f: &str, t: &str| {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), t).unwrap();
        };
        let fake = d.join("fake-tool");
        fake_tool(&fake, NOTING_READER);
        let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--readers", dir).tool("--node", node).tool("--tsread", fake);
        // 문법 읽개가 줄을 내는 .ts · .js 무리. 나머지는 모두 TS 읽개가 읽는다는 것도 함께 본다
        let tree = |o: &Opts| -> (Away, Vec<String>) {
            let mut all: Vec<String> = Vec::new();
            walk(&root, "", &mut all);
            all.sort();
            let away = Away::of(o, &all).knowing_ts(o, &all, None, None, &readers::Run::default());
            let (_, emit) = tree_lists(false, &away, &all).unwrap();
            let js: Vec<String> = emit.into_iter().filter(|f| js_family(f)).map(String::from).collect();
            for f in all.iter().filter(|f| js_family(f)) {
                let ts = Lang::Ts.source(f, &away) && !away.has(Lang::Ts) && !away.outside(Lang::Ts, f);
                assert!(ts != js.contains(f), "{f}: TS {ts}, 문법 {}", js.contains(f));
            }
            (away, js)
        };
        for f in ["web/src/app.ts", "web/src/b.js", "shared/util.ts", "shared/c.js", "tools/x.ts", "gen.js"] {
            put(f, "export const x = 1;\n");
        }
        // include 가 제 폴더 밖을 넣으면 그 파일은 TS 읽개가 읽는다. allowJs 가 없으면 폴더 안의 .js 도 읽지 않는다
        put("web/tsconfig.json", "{\n  // 주석 · 끝 쉼표도 견딘다\n  \"include\": [\"src\", \"../shared\",],\n}\n");
        let (wide, js) = tree(&o);
        assert_eq!(js, ["gen.js", "shared/c.js", "tools/x.ts", "web/src/b.js"]);
        // allowJs 는 extends 로 물려받는다 — 답이 기댄 설정 글에 그 파일도 든다(고치면 다시 묻는다)
        put("base.json", "{ \"compilerOptions\": { \"allowJs\": true } }");
        put("web/tsconfig.json", "{ \"extends\": \"../base.json\", \"include\": [\"src\"] }");
        let (narrow, js) = tree(&o);
        assert_eq!(js, ["gen.js", "shared/c.js", "shared/util.ts", "tools/x.ts"]);
        let own = narrow.ts.as_deref().unwrap();
        assert!(ts_own_stale(own, &[('M', "base.json".to_string())]) && ts_own_stale(own, &[('A', "web/src/new.js".to_string())]));
        assert!(!ts_own_stale(own, &[('M', "web/src/app.ts".to_string()), ('A', "README.md".to_string())]));
        // 파일 목록이 같아도 설정 글이 바뀌면 답이 달라진다
        assert_ne!(wide, narrow);
        // "files": [] 와 아무 데도 없는 references — 읽는 파일이 없으니 전부 문법 읽개
        put("web/tsconfig.json", "{ \"files\": [], \"references\": [{ \"path\": \"./gone.json\" }] }");
        let (none, js) = tree(&o);
        assert_eq!(js.len(), 6, "{js:?}");
        assert!(none.ts.as_deref().is_some_and(|t| t.leaves.is_empty() && t.files.is_empty()));
        // node 가 없으면 TS 는 통째로 문법 읽개 몫이다
        let bare = o.clone().tool("--node", d.join("no-such-node"));
        let (away, js) = tree(&bare);
        assert!(away.has(Lang::Ts) && js.len() == 6);
        // 프로그램이 .js 만 담아도(TypeScript 파일이 하나도 없는 저장소) TS 읽개가 돈다
        for f in ["web/src/app.ts", "shared/util.ts", "tools/x.ts"] {
            std::fs::remove_file(root.join(f)).unwrap();
        }
        put("web/tsconfig.json", "{ \"extends\": \"../base.json\", \"include\": [\"src\"] }");
        let (away, js) = tree(&o);
        assert_eq!(js, ["gen.js", "shared/c.js"]);
        assert!(Lang::Ts.source("web/src/b.js", &away));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 지켜보는 중에 ty 를 깔고 파일을 고치면 띄워 둔 Python 읽개를 새로 띄워 묻는다 — "깔고 나서 Python 파일을 고치면 된다" 는 답의 말대로
    #[test]
    fn an_engine_installed_while_watching_is_used_from_the_next_edit() {
        let Some(python) = readers::find_tool(None, "CODE_LANES_PYTHON", "python3") else {
            eprintln!("건너뜀: python3 가 없다");
            return;
        };
        let d = temp("late-ty");
        let (root, ty, asked) = (d.join("src"), d.join("ty"), d.join("asked"));
        std::fs::create_dir_all(&root).unwrap();
        let text = "class C:\n    def go(self):\n        pass\n\n\ndef f(x):\n    x.go()\n";
        std::fs::write(root.join("a.py"), text).unwrap();
        let readers_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--readers", readers_dir).tool("--python", python).tool("--ty", ty.clone());
        let gaps = || {
            let g: Value = serde_json::from_slice(&std::fs::read(d.join("out/r/graph-out/graph.json")).unwrap()).unwrap();
            g["read_gaps"].to_string()
        };
        let stop = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let (o, stop) = (&o, &stop);
            s.spawn(move || {
                watch_until(o, stop, &mut |x| {
                    if x == Said::Wrote {
                        let _ = tx.send(());
                    }
                })
                .unwrap();
            });
            let wrote = |why: &str| assert!(rx.recv_timeout(std::time::Duration::from_secs(120)).is_ok(), "{why}");
            let checks = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                wrote("처음");
                assert!(gaps().contains("ty type checker is not installed"), "{}", gaps());
                // 불렸다는 표시만 남기고 끝나는 ty
                fake_tool(&ty, &format!("#!/bin/sh\necho asked >> '{}'\nexit 1\n", asked.display()));
                std::fs::write(root.join("a.py"), format!("{text}\n")).unwrap();
                wrote("고쳤다");
                assert!(asked.exists() && !gaps().contains("is not installed"), "{}", gaps());
            }));
            stop.store(true, Ordering::SeqCst);
            if let Err(e) = checks {
                std::panic::resume_unwind(e);
            }
        });
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 지켜보는 중에 설정이나 파일이 바뀌면 파일이 두 읽개 사이를 옮겨 간다 — 그때마다 문법 읽개의 줄 낼 목록은 프로그램에 안 든 것 그대로이고,
    /// 옮겨 온 파일의 TS 줄도 그 바퀴에 지도에 있다. 파일 내용만 바뀐 바퀴에는 목록이 그대로다.
    #[test]
    fn files_move_between_the_two_readers_while_watching() {
        let Some((node, readers_dir)) = real_ts() else { return };
        let d = temp("ts-own-watch");
        let root = d.join("src");
        let put = |f: &str, t: &str| {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), t).unwrap();
        };
        put("tsconfig.json", "{ \"include\": [\"app\"] }");
        put("app/a.ts", "import { b } from './b';\nexport function a() { return b(); }\n");
        put("app/b.ts", "export function b() { return 1; }\n");
        put("old/c.js", "import { d } from './d';\nexport function c() { return d(); }\n");
        put("old/d.ts", "import { e } from './e';\nexport function d() { return e(); }\n");
        put("old/e.ts", "export function e() { return 1; }\n");
        // 가짜 문법 읽개 — 띄워 둔 동안 받은 줄 낼 목록을 바퀴마다 <뿌리>.emit 에 남긴다(줄은 내지 않는다)
        let fake = d.join("fake-tsread");
        fake_tool(&fake, "#!/bin/sh\ncmd=$1; root=$2\nwhile [ $# -gt 0 ]; do [ \"$1\" = --out ] && out=$2; [ \"$1\" = --emit ] && emit=$2; shift; done\n[ -n \"$out\" ] && : > \"$out\"\n[ $cmd = serve ] || exit 0\ncp \"$emit\" \"$root.emit\"; echo 'ready 0'\nwhile read -r line; do cp \"$emit\" \"$root.emit\"; echo 'done 0'; done\n");
        let o = Opts::parse("build", ["r", root.to_str().unwrap(), d.join("out").to_str().unwrap()].map(String::from).into_iter()).unwrap().tool("--readers", readers_dir).tool("--node", node).tool("--tsread", fake);
        let graph = d.join("out/r/graph-out/graph.json");
        let tree = || -> Vec<String> {
            let text = std::fs::read_to_string(d.join("src.emit")).unwrap_or_default();
            text.lines().filter(|f| js_family(f)).map(String::from).collect()
        };
        let calls = || -> Vec<(String, String)> {
            let g: Value = serde_json::from_slice(&std::fs::read(&graph).unwrap()).unwrap();
            let file = |v: &Value| v.as_str().unwrap().split('#').next().unwrap().to_string();
            let mut v: Vec<_> = g["links"].as_array().unwrap().iter().filter(|l| l["relation"] == "calls").map(|l| (file(&l["source"]), file(&l["target"]))).collect();
            v.sort();
            v
        };
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let (ab, cd, de) = (pair("app/a.ts", "app/b.ts"), pair("old/c.js", "old/d.ts"), pair("old/d.ts", "old/e.ts"));
        let stop = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let (o, stop) = (&o, &stop);
            s.spawn(move || {
                watch_until(o, stop, &mut |x| {
                    if x == Said::Wrote {
                        let _ = tx.send(());
                    }
                })
                .unwrap();
            });
            let wrote = |why: &str| assert!(rx.recv_timeout(std::time::Duration::from_secs(120)).is_ok(), "{why}");
            let checks = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                wrote("처음");
                assert_eq!((tree(), calls()), (vec!["old/c.js".into(), "old/d.ts".into(), "old/e.ts".into()], vec![ab.clone()]));
                put("tsconfig.json", "{ \"include\": [\"app\", \"old\"] }");
                wrote("include 를 넓혔다");
                assert_eq!((tree(), calls()), (vec!["old/c.js".into()], vec![ab.clone(), de.clone()]));
                put("tsconfig.json", "{ \"compilerOptions\": { \"allowJs\": true }, \"include\": [\"app\", \"old\"] }");
                wrote(".js 도 담는다");
                assert_eq!((tree(), calls()), (vec![], vec![ab.clone(), cd.clone(), de.clone()]));
                put("tools/x.js", "export const x = 1;\n");
                wrote("프로그램 밖에 새 파일");
                assert_eq!(tree(), ["tools/x.js"]);
                put("app/a.ts", "import { b } from './b';\n\nexport function a() { return b(); }\n");
                wrote("내용만 바뀌었다");
                assert_eq!((tree(), calls().len()), (vec!["tools/x.js".to_string()], 3));
                put("tsconfig.json", "{ \"files\": [] }");
                wrote("아무것도 담지 않는다");
                assert_eq!((tree().len(), calls()), (6, vec![]));
                std::fs::remove_file(root.join("tsconfig.json")).unwrap();
                put("old/e.ts", "export function e() { return 2; }\n");
                wrote("설정을 지웠다");
                assert_eq!((tree().len(), calls()), (6, vec![]));
                put("tsconfig.json", "{ \"include\": [\"app\"] }");
                wrote("설정을 다시 더했다");
                assert_eq!((tree().len(), calls()), (4, vec![ab.clone()]));
            }));
            stop.store(true, Ordering::SeqCst);
            if let Err(e) = checks {
                std::panic::resume_unwind(e);
            }
        });
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_tool_hands_its_files_to_the_grammar_reader() {
        // 알려 준 도구 경로가 없으면 그 언어는 문법 읽개가 대신 읽는다 — 문법 읽개도 없으면 선을 비웠다고만 알린다
        let d = std::env::temp_dir().join(format!("code-lanes-away-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("readers/php")).unwrap();
        std::fs::write(d.join("readers/php/phpsites.php"), "").unwrap();
        let tsread = d.join("tsread");
        std::fs::write(&tsread, "").unwrap();
        let (r, gone) = (d.join("readers").display().to_string(), d.join("gone").display().to_string());
        let parse = |extra: &[&str]| Opts::parse("build", ["r", d.to_str().unwrap(), d.join("out").to_str().unwrap(), "--readers", &r, "--golite", &gone, "--php", &gone].into_iter().chain(extra.iter().copied()).map(String::from)).unwrap();
        let all: Vec<String> = ["go.mod", "main.go", "web/a.php"].map(String::from).into();
        std::fs::create_dir_all(d.join("web")).unwrap();
        for (f, t) in [("go.mod", "module x\n"), ("main.go", "package main\n"), ("web/a.php", "<?php f();\n")] {
            std::fs::write(d.join(f), t).unwrap();
        }
        let o = parse(&["--tsread", tsread.to_str().unwrap()]);
        let away = Away::of(&o, &all);
        assert!(away.has(Lang::Go) && away.has(Lang::Php) && !away.has(Lang::Java), "{away:?}");
        let (t, notes) = run_lang(&o, Lang::Go, &away, &all, &all, &[], &Default::default()).unwrap();
        assert!(t.is_empty() && notes.len() == 1 && notes[0].contains("Go 파일 1개를 읽을 code-lanes-golite 가 없어 문법 읽개") && notes[0].contains("받는 법"), "{notes:?}");
        let (_, notes) = run_lang(&o, Lang::Php, &away, &all, &all, &[], &Default::default()).unwrap();
        assert!(notes[0].contains("php 가 없어 문법 읽개"), "{notes:?}");
        // 설정이 없으면 도구가 있어도 정확한 읽개는 0 이다 — '선이 적다' 가 아니라 설정이 없다고 알린다(도구보다 먼저 본다)
        let no_mod: Vec<String> = ["main.go", "web/a.php"].map(String::from).into();
        let away = Away::of(&o, &no_mod);
        let (_, notes) = run_lang(&o, Lang::Go, &away, &no_mod, &no_mod, &[], &Default::default()).unwrap();
        assert!(notes.len() == 1 && notes[0].contains("Go 파일 1개가 있지만 go.mod 가 없어 정확한 읽개도 읽지 않으므로 문법 읽개") && !notes[0].contains("선이 적다"), "{notes:?}");
        // 문법 읽개가 글이 아니라 읽지 않는 파일(앞에 NUL · UTF-8 이 아닌 바이트 — 동영상 .ts)은 대신 읽은 수에 세지 않는다. 다 그렇다면 알림도 없다
        std::fs::write(d.join("clip.ts"), [0x47u8, 0x40, 0x11, 0x10, 0x00, 0x42, 0xF0, 0x25, 0x00, 0xFF, 0xC1]).unwrap();
        std::fs::write(d.join("tpl.ts"), "const k = `${a}\0${b}`;\n").unwrap(); // 글 안의 NUL(UTF-8 은 맞음)은 읽는다
        let ts: Vec<String> = ["clip.ts", "tpl.ts"].map(String::from).into();
        let away = Away::of(&o, &ts);
        assert!(away.has(Lang::Ts), "{away:?}");
        let (_, notes) = run_lang(&o, Lang::Ts, &away, &ts, &ts, &[], &Default::default()).unwrap();
        assert!(notes.len() == 1 && notes[0].contains("TS 파일 1개가 있지만 tsconfig.json 이 없어"), "{notes:?}");
        let (_, notes) = run_lang(&o, Lang::Ts, &away, &ts, &ts[..1], &[], &Default::default()).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        // 도구가 있어도 go.mod 폴더 밖의 .go 는 문법 읽개 몫(Away::of 가 설정 폴더를 모은다)
        std::fs::write(d.join("golite"), "").unwrap();
        let o2 = Opts::parse("build", ["r", d.to_str().unwrap(), d.join("out").to_str().unwrap(), "--readers", &r, "--golite", d.join("golite").to_str().unwrap(), "--tsread", tsread.to_str().unwrap()].map(String::from).into_iter()).unwrap();
        let nested: Vec<String> = ["main.go", "svc/a.go", "svc/go.mod"].map(String::from).into();
        let away = Away::of(&o2, &nested);
        assert!(!away.has(Lang::Go) && away.outside(Lang::Go, "main.go") && !away.outside(Lang::Go, "svc/a.go"), "{away:?}");
        assert_eq!(tree_lists(false, &away, &nested).unwrap().1, ["main.go", "svc/go.mod"]);
        // 문법 읽개가 없으면 대신 읽지 않는다
        let o = parse(&["--tsread", &gone]);
        let away = Away::of(&o, &all);
        assert_eq!(away, Away::default());
        let (_, notes) = run_lang(&o, Lang::Go, &away, &all, &all, &[], &Default::default()).unwrap();
        assert!(notes[0].contains("Go 선을 비웠다"), "{notes:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn tree_lists_put_context_files_after_the_files_that_emit() {
        let all: Vec<String> = ["README.md", "api/Foo.java", "scripts/a.mjs", "src/App.tsx", "src/api.ts", "tools/run.sh", "tsconfig.json", "web/c.jsx"].map(String::from).into();
        let files: Vec<String> = all.iter().filter(|f| refgraph::is_code(f)).cloned().collect();
        // 프로그램에 든 .jsx 는 TS 읽개 몫, Java 는 컴파일러 참조 몫 — 줄은 .mjs · .sh 만, .ts · .tsx · .jsx 는 곁으로 읽는다
        let none = ts_reads(Away::default(), &["src/App.tsx", "src/api.ts", "web/c.jsx"]);
        let (read, emit) = tree_lists(true, &none, &files).unwrap();
        assert_eq!(emit, ["scripts/a.mjs", "tools/run.sh", "tsconfig.json"]);
        assert_eq!(read, ["scripts/a.mjs", "tools/run.sh", "tsconfig.json", "src/App.tsx", "src/api.ts", "web/c.jsx"]);
        // JS 무리가 없으면 곁 파일도 없다, 줄 낼 파일이 없으면 None
        let sh: Vec<String> = ["tools/run.sh", "src/api.ts"].map(String::from).into();
        assert_eq!(tree_lists(true, &none, &sh).unwrap().0, ["tools/run.sh"]);
        assert!(tree_lists(true, &none, &["src/api.ts".to_string(), "api/Foo.java".to_string()]).is_none());
        // .vue · .svelte · .html 도 script 를 JS 로 읽으니 .ts · .js 를 곁으로 읽는다(.jsx 는 줄을 내지 않아도)
        let ui: Vec<String> = ["src/App.svelte", "src/api.ts", "web/c.jsx", "web/index.html"].map(String::from).into();
        let (read, emit) = tree_lists(true, &none, &ui).unwrap();
        assert_eq!(emit, ["src/App.svelte", "web/index.html"]);
        assert_eq!(read, ["src/App.svelte", "web/index.html", "src/api.ts", "web/c.jsx"]);
        assert!(tree_reads_js(&ui, &none));
        // .vue · .astro · .ets 도 같다
        for f in ["src/P.vue", "src/P.astro", "ets/A.ets"] {
            let files = [f.to_string(), "src/api.ts".to_string()];
            assert_eq!(tree_lists(true, &none, &files).unwrap().0, [f, "src/api.ts"]);
        }
    }

    #[test]
    fn the_resident_tree_reader_hears_every_change() {
        // .mjs 가 곁으로 읽는 .ts 만 바뀌어도 문법 읽개에 알린다 — 알릴 것이 없으면 watch 가 그 언어를 건너뛰어 묵은 선이 남는다
        let none = std::collections::HashSet::new();
        assert!(tell_live(Lang::Tree, "src/api.ts", &none, &none));
        assert!(tell_live(Lang::Tree, "scripts/gone.mjs", &none, &none));
        assert!(!tell_live(Lang::Py, "src/api.ts", &none, &none));
        assert!(!setup(Lang::Tree, "tsconfig.json"));
    }

    #[test]
    fn tree_reads_js_only_when_it_emits_js_family_rows() {
        let away = ts_reads(Away::default(), &["a.ts", "web/c.jsx"]);
        let with = |fs: &[&str]| tree_reads_js(&fs.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &away);
        assert!(with(&["a.ts", "scripts/b.mjs"]));
        assert!(!with(&["a.ts", "web/c.jsx", "lib/d.rb"])); // 프로그램에 든 .jsx 는 TS 읽개 몫
        assert!(with(&["a.ts", "web/other.jsx"]));
    }

    #[test]
    fn prune_drops_removed_files_with_their_symbols_and_links() {
        let g = json!({
            "nodes": [{"id": "a.go", "source_file": "a.go"}, {"id": "b.go", "source_file": "b.go"}, {"id": "b.go#f#3", "source_file": "b.go"}],
            "links": [{"source": "a.go", "target": "b.go#f#3"}, {"source": "b.go", "target": "a.go"}, {"source": "a.go", "target": "a.go"}],
            "built_at_commit": "x"
        });
        let p = prune(&g, &std::collections::HashSet::from(["a.go"]));
        let ids: Vec<&str> = p["nodes"].as_array().unwrap().iter().filter_map(|n| n["id"].as_str()).collect();
        assert_eq!(ids, ["a.go"]);
        assert_eq!(p["links"], json!([{"source": "a.go", "target": "a.go"}]));
        assert_eq!(p["built_at_commit"], "x");
    }

    #[test]
    fn stamps_report_edited_new_and_removed_files() {
        let before = HashMap::from([("a".to_string(), (1, 10)), ("b".to_string(), (1, 10)), ("c".to_string(), (1, 10))]);
        let after = HashMap::from([("a".to_string(), (1, 10)), ("b".to_string(), (2, 10)), ("d".to_string(), (1, 1))]);
        assert_eq!(diff(&before, &after), ["b", "c", "d"]);
    }

    /// 시험이 곧바로 돌릴 가짜 실행 파일을 `sh` 자식이 쓰게 한다 — 시험 프로세스가 직접 쓰지(std::fs::write) 않는다.
    /// 직접 쓰면 쓰는 사이에 다른 시험 스레드가 자식(git 등)을 띄울 때 쓰기 fd 가 그 자식에 물려 가고, 그 자식이 제 프로그램을
    /// exec 하기(PATH 를 뒤지는 동안) 전에 이 파일을 돌리면 `Text file busy`(ETXTBSY)로 깨진다. 이름을 바꿔 달아도 같은 inode 라 그대로다.
    fn fake_tool(path: &Path, script: &str) {
        let wrote = std::process::Command::new("sh").arg("-c").arg("printf '%s' \"$2\" > \"$1\" && chmod 755 \"$1\"").arg("sh").arg(path).arg(script).status().unwrap();
        assert!(wrote.success(), "{}", path.display());
    }

    /// 띄워 둔 문법 읽개의 delta 가 틀리면(차례가 건너뜀 · 줄 수가 모자람) 내리고 다시 띄워 처음부터 받은 표를 쓴다.
    #[test]
    fn bad_delta_restarts_the_reader() {
        let d = temp("bad-delta");
        let (root, fake) = (d.join("src"), d.join("fake-tsread"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.rb"), "x\n").unwrap();
        // k 번째로 뜬 읽개의 표는 줄 번호가 k. 바뀜을 알리면 1 번째는 차례가 건너뛴 delta, 2 번째는 줄 수가 모자란 delta, 3 번째부터 옳은 delta
        fake_tool(
            &fake,
            r#"#!/bin/sh
root=$2
echo x >> "$root.starts"
k=$(($(wc -l < "$root.starts")))
while [ $# -gt 0 ]; do case $1 in --out) out=$2;; --delta) delta=$2;; esac; shift; done
printf 'a.rb\t%s\ta.rb\tf\tcall\n' "$k" > "$out"
echo 'ready 0 delta'
while read -r line; do
  case $k in
    1) printf '#delta\t2\t0\n' > "$delta" ;;
    2) printf '#delta\t1\t1\n#file\ta.rb\t2\na.rb\t8\ta.rb\tf\tcall\n' > "$delta" ;;
    *) printf '#delta\t1\t1\n#file\ta.rb\t1\na.rb\t9\ta.rb\tf\tcall\n' > "$delta" ;;
  esac
  echo 'done 0'
done
"#,
        );
        let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--tsread", fake);
        let files = vec!["a.rb".to_string()];
        let (run, away) = (readers::Run::default(), Away::of(&o, &files));
        let starts = || std::fs::read_to_string(d.join("src.starts")).unwrap().lines().count();
        let mut live = start_live(&o, Lang::Tree, &away, &files, &files, &[], &run);
        for (table, started) in [(2, 2), (3, 3), (9, 3)] {
            let (next, got) = reread(&o, Lang::Tree, &away, live, &[('M', "a.rb".to_string())], false, &files, &files, &[], &run);
            live = next;
            assert_eq!(plain(got.unwrap().unwrap().0), [format!("a.rb\t{table}\ta.rb\tf\tcall\n")], "뜬 횟수 {}", starts());
            assert_eq!(starts(), started);
        }
        drop(live);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 띄워 둔 Go 읽개는 go.mod 폴더마다 하나 뜨고, 바뀐 .go 파일은 그 파일이 든 모듈에만 알려진다(_test.go · 다른 모듈의 것은 알리지 않음).
    /// 설정(go.mod)이 바뀌면 새로 띄운다. 표는 폴더 이름을 앞에 붙여 한 번 돌릴 때(go_sites)와 같은 꼴로 나온다.
    #[test]
    fn go_resident_reader_tells_only_the_module_that_changed() {
        let d = temp("go-resident");
        let (root, fake) = (d.join("src"), d.join("fake-golite"));
        std::fs::create_dir_all(root.join("svc")).unwrap();
        // 가짜 읽개: 띄운 폴더를 starts 에, 들은 말을 told 에 적고, 바퀴마다 번호(k)가 오르는 표를 낸다
        fake_tool(
            &fake,
            r#"#!/bin/sh
here=$(dirname "$0")
echo "$PWD" >> "$here/starts"
while [ $# -gt 0 ]; do case $1 in -out) out=$2;; -dispatch) disp=$2;; -notes) notes=$2;; esac; shift; done
k=0
put() { printf 'a.go\t%s\tb.go\tf\tcall\t1\n' "$k" > "$out"; printf 'a.go\t%s\tb.go\tf\tdispatch\t1\n#site\ta.go:%s:f\t1\n' "$k" "$k" > "$disp"; : > "$notes"; }
put
echo 'ready 0.1'
while read -r line; do
  printf '%s|%s\n' "$PWD" "$line" >> "$here/told"
  k=$((k+1)); put; echo 'done 0.1 1'
done
"#,
        );
        let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--golite", fake.clone());
        let all: Vec<String> = ["go.mod", "a.go", "svc/go.mod", "svc/a.go"].map(String::from).to_vec();
        let files: Vec<String> = ["a.go", "svc/a.go"].map(String::from).to_vec();
        let (run, away) = (readers::Run::default(), Away::of(&o, &all));
        let starts = || std::fs::read_to_string(d.join("starts")).unwrap().lines().count();
        let told = || std::fs::read_to_string(d.join("told")).unwrap_or_default();
        let rows = |k: usize, dir: &str| -> [String; 2] {
            let (a, b) = if dir.is_empty() { ("a.go".to_string(), "b.go".to_string()) } else { (format!("{dir}/a.go"), format!("{dir}/b.go")) };
            [format!("{a}\t{k}\t{b}\tf\tcall\t1\n"), format!("{a}\t{k}\t{b}\tf\tdispatch\t1\n")]
        };
        let want = |top: usize, svc: usize| -> Vec<String> { rows(top, "").into_iter().chain(rows(svc, "svc")).collect() };
        // 모듈이 둘이면 start_live 는 띄우지 않는다(메모리 최고가 모듈 수만큼 늘지 않게 — 한 번씩 돌리는 길로)
        assert!(start_live(&o, Lang::Go, &away, &all, &files, &[], &run).is_none());
        assert!(std::fs::read_to_string(d.join("starts")).is_err(), "읽개가 떴다");
        // 읽개 자체는 모듈마다 하나 떠 제 폴더 안의 .go 파일만 듣는다
        use readers::Live;
        let mut r = readers::GoResident::start(&root, &all, &d.join("fake-golite"), &d.join("cache"), None, &run).unwrap().unwrap();
        assert_eq!((starts(), r.tables().0), (2, want(0, 0)));
        // svc 안의 파일만 바뀌면 svc 읽개만 듣는다(경로는 그 폴더 기준)
        r.update(&[('M', "svc/a.go".to_string())], &all, &files, &run).unwrap();
        assert_eq!(r.tables().0, want(0, 1));
        assert_eq!(told(), format!("{}|changed\tM:a.go\n", std::fs::canonicalize(root.join("svc")).unwrap().display()));
        // _test.go 는 알리지 않는다 — 읽개가 읽지 않는 파일이라 표가 같다
        r.update(&[('M', "a_test.go".to_string()), ('M', "svc/a_test.go".to_string())], &all, &files, &run).unwrap();
        assert_eq!((r.tables().0, told().lines().count()), (want(0, 1), 1));
        // 맨 위 파일 · 새 파일 · 지운 파일은 맨 위 읽개에, 둘이 한꺼번에 바뀌면 둘 다
        r.update(&[('A', "n.go".to_string()), ('D', "svc/a.go".to_string())], &all, &files, &run).unwrap();
        assert_eq!((r.tables().0, told().lines().count()), (want(1, 2), 3));
        drop(r);
        // 모듈이 하나면 start_live 가 띄우고, 설정(go.mod)이 바뀌면(renew) 새로 띄워 처음부터 읽는다
        let _ = std::fs::remove_file(d.join("starts"));
        let one: Vec<String> = ["go.mod", "a.go"].map(String::from).to_vec();
        let live = start_live(&o, Lang::Go, &away, &one, &one[1..], &[], &run);
        assert!(live.is_some(), "띄워지지 않았다");
        let (live, got) = reread(&o, Lang::Go, &away, live, &[('M', "a.go".to_string())], false, &one, &one[1..], &[], &run);
        assert_eq!(plain(got.unwrap().unwrap().0), rows(1, ""));
        let (live, got) = reread(&o, Lang::Go, &away, live, &[('M', "go.mod".to_string())], true, &one, &one[1..], &[], &run);
        assert_eq!((plain(got.unwrap().unwrap().0), starts()), (rows(0, "").to_vec(), 2));
        drop(live);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 띄워 둔 읽개를 못 띄우면(--serve 를 모르는 옛 code-lanes-golite · 죽음) 한 번씩 돌리는 길로 돌아가 같은 표를 낸다.
    #[test]
    fn go_reader_that_cannot_stay_up_falls_back_to_one_run() {
        let d = temp("go-oneshot");
        let (root, fake) = (d.join("src"), d.join("fake-golite"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("go.mod"), "module m\n").unwrap();
        std::fs::write(root.join("a.go"), "package m\n").unwrap();
        // -serve 를 모르는 읽개: 알 수 없는 깃발이라며 끝낸다. 한 번 돌릴 때는 표 한 줄을 낸다
        fake_tool(&fake, "#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = -serve ] && { echo 'flag provided but not defined: -serve' >&2; exit 2; }; done\nprintf 'a.go\\t1\\tb.go\\tf\\tcall\\t1\\n'\nexit 0\n");
        let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--golite", fake);
        let all: Vec<String> = ["go.mod", "a.go"].map(String::from).to_vec();
        let (run, away) = (readers::Run::default(), Away::of(&o, &all));
        assert!(start_live(&o, Lang::Go, &away, &all, &all, &[], &run).is_none());
        let (live, got) = reread(&o, Lang::Go, &away, None, &[('M', "a.go".to_string())], false, &all, &all, &[], &run);
        assert!(live.is_none());
        assert_eq!(plain(got.unwrap().unwrap().0), ["a.go\t1\tb.go\tf\tcall\t1\n", ""]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 서버가 뜰 때 THP 를 끄면(`limit_thp`) 그 플래그가 걸리고, 자식 프로세스에도 이어진다. (CODE_LANES_THP=1 이면 건드리지 않는다)
    #[cfg(target_os = "linux")]
    #[test]
    fn thp_is_switched_off_for_this_process_and_its_children() {
        if std::env::var_os("CODE_LANES_THP").is_some() {
            return;
        }
        limit_thp();
        // SAFETY: 이 프로세스의 플래그를 읽을 뿐이다
        assert_eq!(unsafe { libc::prctl(libc::PR_GET_THP_DISABLE, 0, 0, 0, 0) }, 1);
        let out = std::process::Command::new("sh").args(["-c", "grep -i THP_enabled /proc/self/status"]).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.trim().is_empty() || text.contains('0'), "자식에게 이어져야 한다: {text}"); // THP_enabled: 0 (옛 커널은 이 줄이 없다)
    }

    /// 쉴 때 고쳐지지 않은 파일 쪽을 떼도 프로세스는 멀쩡하고, 상주 파일 쪽(`RssFile`)이 줄어든다.
    #[cfg(target_os = "linux")]
    #[test]
    fn dropping_clean_file_pages_shrinks_rss_file_and_keeps_the_process_working() {
        fn rss_file_kb() -> usize {
            let st = std::fs::read_to_string("/proc/self/status").unwrap();
            st.lines().find_map(|l| l.strip_prefix("RssFile:")).and_then(|v| v.split_whitespace().next()).and_then(|v| v.parse().ok()).unwrap_or(0)
        }
        // 값은 프로세스 전체의 것이라 옆에서 도는 시험이 올릴 수 있다. 이 시험만 도는 프로세스를 따로 띄워 잰다
        if std::env::var_os("CODE_LANES_TEST_ALONE").is_none() {
            let name = "build::tests::dropping_clean_file_pages_shrinks_rss_file_and_keeps_the_process_working";
            let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", name, "--nocapture"]).env("CODE_LANES_TEST_ALONE", "1").output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success() && text.contains("1 passed"), "{text}{}", String::from_utf8_lossy(&out.stderr));
            return;
        }
        // 막 빌드한 실행 파일은 디스크에 덜 쓰여 "고친 자국 있음"으로 보이고, 그런 자리는 떼지 않는다 — 마저 쓰고 잰다
        std::fs::File::open(std::env::current_exe().unwrap()).unwrap().sync_all().unwrap();
        let before = rss_file_kb();
        let dropped = drop_file_pages();
        let after = rss_file_kb();
        assert!(before > 0 && dropped > 0 && after < before, "before={before} dropped={dropped} after={after}");
        // 떼고 나서도 코드 · 자료를 그대로 쓸 수 있다(다시 올라온다)
        let total: usize = (0..1000).map(|i| format!("{i}").len()).sum();
        assert_eq!(total, 2890);
        assert!(std::process::Command::new("true").status().unwrap().success());
    }

    /// 적응형 쉼의 기다림 — 다시 띄우는 값 × 20, 20초 아래로는 안 내려가고 윗선 위로는 안 올라간다. 윗선이 20초보다 짧으면 윗선이 이긴다(시험 · 짧은 쉼).
    #[test]
    fn rest_wait_follows_the_wake_cost_between_the_floor_and_the_ceiling() {
        let (s, ceiling) = (std::time::Duration::from_secs, std::time::Duration::from_secs(600));
        assert_eq!(rest_wait(std::time::Duration::ZERO, ceiling), s(20));
        assert_eq!(rest_wait(std::time::Duration::from_millis(300), ceiling), s(20));
        assert_eq!(rest_wait(s(1), ceiling), s(20));
        assert_eq!(rest_wait(s(3), ceiling), s(60));
        assert_eq!(rest_wait(s(6), ceiling), s(120));
        assert_eq!(rest_wait(s(40), ceiling), s(600));
        assert_eq!(rest_wait(s(100), ceiling), s(600));
        assert_eq!(rest_wait(s(100), s(5)), s(5));
        assert_eq!(rest_wait(std::time::Duration::ZERO, s(5)), s(5));
    }

    /// 읽개마다 따로 쉰다 — 다시 띄우는 값이 작은 읽개는 일찍 내려가고 큰 것은 남으며, 쓴 읽개의 쉼은 처음부터 센다.
    #[test]
    fn adaptive_rest_lets_cheap_readers_go_before_costly_ones() {
        struct Idle;
        impl readers::Live for Idle {
            fn tables(&self) -> (Vec<String>, Vec<String>) {
                (Vec::new(), Vec::new())
            }
            fn update(&mut self, _: &[(char, String)], _: &[String], _: &[String], _: &readers::Run) -> Result<(), String> {
                Ok(())
            }
        }
        let d = temp("adaptive-rest");
        let o = Opts::for_project("r", &d, &d.join("out"), None);
        let mut held = Held { o: &o, sites: Vec::new(), base: json!({}), base_kinds: Vec::new(), base_files: Default::default(), out: Default::default(), failed: Default::default(), stale: Default::default(), live: Default::default(), away: Away::default(), defs: Defs::default(), defs_notes: Vec::new(), cuts: Vec::new(), unread: Vec::new(), asm: Default::default(), size: Default::default(), calm: Default::default(), engines: Default::default() };
        let (s, ago) = (std::time::Duration::from_secs, |secs: u64| std::time::Instant::now().checked_sub(std::time::Duration::from_secs(secs)).unwrap());
        // 셋 모두 25초 전에 마지막으로 썼다 — 값이 0.1초 · 1.5초 · 6초(쉬는 기다림 20초 · 30초 · 120초)
        for (lang, cost) in [(Lang::Py, std::time::Duration::from_millis(100)), (Lang::Go, std::time::Duration::from_millis(1500)), (Lang::Ts, s(6))] {
            held.live.insert(lang, Box::new(Idle));
            held.calm.cost.insert(lang, cost);
            held.calm.used.insert(lang, ago(25));
        }
        let ceiling = s(600);
        assert!(held.rest_idle(ceiling), "20초 쉼(값 0.1초)인 Python 은 내려간다");
        assert_eq!(held.live.keys().copied().collect::<Vec<_>>(), [Lang::Go, Lang::Ts], "Go(30초) · TS(120초)는 남는다");
        assert!(!held.rest_idle(ceiling), "더 내릴 것이 없다");
        held.calm.used.insert(Lang::Go, ago(31));
        assert!(held.rest_idle(ceiling), "Go 도 30초가 지나면 내려간다");
        assert_eq!(held.live.keys().copied().collect::<Vec<_>>(), [Lang::Ts], "TS 는 값이 커서 그대로");
        held.calm.used.insert(Lang::Ts, ago(121));
        assert!(held.rest_idle(ceiling) && held.live.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 고칠 파일을 미리 알리면 그 파일이 닿는 언어만 손본다 — 내려간 읽개는 한 번 띄운 적이 있을 때만 깨우고, 떠 있는 읽개는 (재운 부분을 깨우라고) 함께 돌려주며,
    /// 한 번도 안 띄운 언어 · 지도에 안 닿는 파일은 건드리지 않는다.
    #[test]
    fn wake_plan_picks_the_languages_the_poked_files_touch() {
        let files: Vec<String> = ["src/a.py", "src/b.go", "README.md"].iter().map(|s| s.to_string()).collect();
        let poked: Vec<String> = files.clone();
        let away = Away::default();
        let plan = |up: &[Lang], started: &[Lang], poked: &[String]| {
            let mut got = wake_plan(poked, &files, false, false, &away, |l| up.contains(&l), |l| started.contains(&l));
            got.sort();
            got
        };
        // 둘 다 내려가 있다 — 둘 다 깨운다(떠 있지 않으므로 false)
        assert_eq!(plan(&[], &[Lang::Py, Lang::Go], &poked), [(Lang::Go, false), (Lang::Py, false)]);
        // Go 는 떠 있다 — 재운 부분이 있을 수 있어 true 로 돌려준다(읽개를 새로 띄우지는 않는다)
        assert_eq!(plan(&[Lang::Go], &[Lang::Py, Lang::Go], &poked), [(Lang::Go, true), (Lang::Py, false)]);
        // Python 은 한 번도 띄운 적이 없다(문법 읽개가 대신 읽는다 등) — 깨울 것이 없다
        assert_eq!(plan(&[], &[Lang::Go], &poked), [(Lang::Go, false)]);
        // 알린 파일이 그 언어에 안 닿으면 건드리지 않는다
        assert_eq!(plan(&[], &[Lang::Py, Lang::Go], &["src/a.py".to_string()]), [(Lang::Py, false)]);
        assert!(plan(&[], &[Lang::Py, Lang::Go], &["README.md".to_string()]).is_empty());
        assert!(plan(&[], &[Lang::Py, Lang::Go], &[]).is_empty());
    }

    /// 소식은 한 번 가져가면 비고, 윗선(POKE_MAX)을 넘는 파일은 받지 않으며 같은 파일은 한 번만 쌓는다.
    #[test]
    fn poke_hands_over_each_file_once_and_caps_the_pile() {
        let poke = Poke::default();
        poke.files(["a.py".to_string(), "a.py".to_string(), "b.py".to_string()]);
        assert_eq!(poke.take(), ["a.py", "b.py"]);
        assert!(poke.take().is_empty(), "가져간 뒤는 빈다");
        poke.files((0..POKE_MAX + 40).map(|i| format!("f{i}.py")));
        assert_eq!(poke.take().len(), POKE_MAX);
    }

    #[test]
    fn watch_rereads_definitions_of_changed_files_only() {
        // 가짜 문법 읽개: 파일마다 첫 줄을 함수 이름으로 낸다(defs <뿌리> --files <목록> --out <표>)
        let d = std::env::temp_dir().join(format!("code-lanes-watch-defs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        let fake = d.join("fake-tsread");
        fake_tool(&fake, "#!/bin/sh\nwhile read f || [ -n \"$f\" ]; do [ -f \"$2/$f\" ] && printf '%s\\t1\\tfunction\\t%s\\t\\tgo\\n' \"$f\" \"$(head -1 \"$2/$f\")\"; done < \"$4\" > \"$6\"\nexit 0\n");
        for (f, t) in [("src/a.go", "alpha"), ("src/b.go", "beta"), ("src/c.go", "gamma")] {
            std::fs::write(d.join(f), t).unwrap();
        }
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--tsread", fake.to_str().unwrap()].map(String::from);
        let o = Opts::parse("watch", args.into_iter()).unwrap();
        let files: Vec<String> = ["a.go", "b.go", "c.go"].map(String::from).to_vec();
        let (defs, defs_notes) = read_defs(&o, &files, &Default::default());
        assert!(defs_notes.is_empty(), "{defs_notes:?}");
        let mut held = Held { o: &o, sites: Vec::new(), base: json!({}), base_kinds: Vec::new(), base_files: Default::default(), out: Default::default(), failed: Default::default(), stale: Default::default(), live: Default::default(), away: Away::default(), defs, defs_notes, cuts: Vec::new(), unread: Vec::new(), asm: Default::default(), size: Default::default(), calm: Default::default(), engines: Default::default() };
        assert_eq!(joined_defs(&held.defs.defs, &files), "a.go\t1\tfunction\talpha\t\tgo\nb.go\t1\tfunction\tbeta\t\tgo\nc.go\t1\tfunction\tgamma\t\tgo\n");
        // 고친 파일만 다시 읽고, 지운 파일은 빠진다 — 그대로인 파일은 앞 목록 그대로
        std::fs::write(d.join("src/a.go"), "alpha2").unwrap();
        std::fs::remove_file(d.join("src/c.go")).unwrap();
        let next: Vec<String> = ["a.go", "b.go"].map(String::from).to_vec();
        assert!(held.refresh_defs(&["a.go".into(), "c.go".into()], &next, &Default::default()));
        assert_eq!(joined_defs(&held.defs.defs, &next), "a.go\t1\tfunction\talpha2\t\tgo\nb.go\t1\tfunction\tbeta\t\tgo\n");
        assert!(!held.defs.defs.contains_key("c.go"));
        // 정의가 그대로면(같은 내용으로 다시 씀) 지도를 다시 쓸 까닭이 없다
        std::fs::write(d.join("src/b.go"), "beta").unwrap();
        assert!(!held.refresh_defs(&["b.go".into()], &next, &Default::default()));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 받은 인자를 적는 가짜 문법 읽개. defs 는 파일마다 첫 줄을 함수 이름으로(끝 줄 칸까지) 내고,
    /// --local 이 오면 둘째 줄의 이름을 같은 파일 부름 줄로 낸다.
    const NOTING_READER: &str = r#"#!/bin/sh
echo "$@" >> "$(dirname "$0")/args"
[ "$1" = defs ] || exit 0
: > "$6"
here= end=
if [ "$7" = --ends ]; then end=$(printf '\t9'); fi
if [ "$8" = --local ]; then here=$9; : > "$here"; fi
while read -r f || [ -n "$f" ]; do
  [ -f "$2/$f" ] || continue
  printf '%s\t1\tfunction\t%s\t\tgo%s\n' "$f" "$(sed -n 1p "$2/$f")" "$end" >> "$6"
  call=$(sed -n 2p "$2/$f")
  if [ -n "$call" ] && [ -n "$here" ]; then printf '%s\t2\t%s\t%s\tcall\t1\tINFERRED\tsame-file\n' "$f" "$f" "$call" >> "$here"; fi
done < "$4"
exit 0
"#;

    #[test]
    fn server_build_asks_ends_and_local_cli_build_does_not() {
        let d = temp("ends-flags");
        let root = d.join("src");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.rb"), "alpha\nalpha\n").unwrap();
        let graph = |out: &str| serde_json::from_slice::<Value>(&std::fs::read(d.join(out).join("r/graph-out/graph.json")).unwrap()).unwrap();
        let fake = d.join("fake-tsread");
        fake_tool(&fake, NOTING_READER);
        // 읽개가 불린 것까지 본다 — 안 불리면 깃발이 없는 것은 늘 참이다
        let defs_call = |o: &Opts| {
            let _ = std::fs::remove_file(d.join("args"));
            once_with(o, &mut |_| {}).unwrap();
            let said = std::fs::read_to_string(d.join("args")).expect("읽개가 안 불렸다");
            said.lines().find(|l| l.starts_with("defs ")).expect("defs 가 안 불렸다").to_string()
        };
        let server = defs_call(&Opts::for_project("r", &root, &d.join("out"), None).tool("--tsread", fake.clone()));
        assert!(server.contains(" --ends --local "), "{server}");
        let args = ["r", root.to_str().unwrap(), d.join("old").to_str().unwrap(), "--tsread", fake.to_str().unwrap()].map(String::from);
        let old = defs_call(&Opts::parse("build", args.into_iter()).unwrap());
        assert!(!old.contains("--ends") && !old.contains("--local"), "{old}");
        // 같은 파일 부름은 links 가 아니라 local_links 에. 옛 명령의 graph.json 에는 새 열쇠가 없다
        let new = graph("out");
        assert_eq!(new["local_links"], json!([{"source": "a.rb", "target": "a.rb#alpha#1", "relation": "calls", "confidence": "INFERRED", "source_location": "L2"}]), "{new}");
        assert_eq!(new["links"], json!([]));
        assert_eq!(new["nodes"][1]["_end"], 9, "{new}");
        let old = graph("old");
        assert!(old.get("local_links").is_none() && !old.to_string().contains("_end"), "{old}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 두 빠르기 — 타입 엔진(가짜 rust-analyzer 흉내)이 답하기 전에 문법 읽개의 임시 그래프가 따로 폴더에 먼저 나오고(진짜 graph.json 은 아직 없다),
    /// 엔진이 답한 뒤의 진짜 graph.json 은 임시 그래프를 안 낸 짓기와 바이트까지 같다.
    #[test]
    fn provisional_graph_comes_before_the_engine_and_the_final_graph_is_the_same() {
        let d = temp("two-speed");
        let root = d.join("src");
        std::fs::create_dir_all(root.join("src")).unwrap();
        for (f, t) in [("Cargo.toml", "[package]\nname = \"p\"\n"), ("src/lib.rs", "a\nx\n"), ("src/b.rs", "c\nx\n")] {
            std::fs::write(root.join(f), t).unwrap();
        }
        let (rsyn, python, ra, readers, signal, tsread) = (d.join("rsyn"), d.join("python"), d.join("ra"), d.join("readers"), d.join("signal"), d.join("fake-tsread"));
        fake_tool(&tsread, NOTING_READER); // 정의는 파일 첫 줄 이름(lib.rs 는 a, b.rs 는 c)
        // 문법 읽개: 줄 하나와 못 푼 지점 하나. 엔진 흉내: 신호 파일이 생길 때까지(10초 상한) 기다린 뒤 그 줄에 줄 하나를 더한다
        fake_tool(&rsyn, "#!/bin/sh\nprintf 'src/lib.rs\\t2\\tsrc/b.rs\\tc\\tcall\\n' > \"$2\"\nprintf 'src/b.rs\\t1\\t4\\ta\\tmethod\\n' > \"$4\"\n");
        fake_tool(&python, &format!("#!/bin/sh\ni=0\nwhile [ ! -e '{}' ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i+1)); done\ncp \"$5\" \"$7\"\nprintf 'src/b.rs\\t1\\tsrc/lib.rs\\ta\\tcall\\n' >> \"$7\"\n", signal.display()));
        fake_tool(&ra, "#!/bin/sh\nexit 0\n");
        std::fs::create_dir_all(readers.join("rust")).unwrap();
        std::fs::write(readers.join("rust/rasites.py"), "").unwrap();
        let opts = |out: &str, on: bool| {
            Opts::for_project("r", &root, &d.join(out), None).tool("--rsyn", rsyn.clone()).tool("--python", python.clone()).tool("--rust-analyzer", ra.clone()).tool("--readers", readers.clone()).tool("--tsread", tsread.clone()).provisional(on)
        };
        let graph = |out: &str| d.join(out).join("r/graph-out/graph.json");
        // 임시 지도를 내는 짓기
        let (o, stop) = (opts("out", true), AtomicBool::new(false));
        let mut events: Vec<String> = Vec::new();
        let shadow = d.join("out").join(shadow_id("r")).join("graph-out/graph.json");
        let mut seen = None;
        watch_until(&o, &stop, &mut |said| match said {
            Said::Provisional => {
                events.push("provisional".into());
                // 이때 진짜 graph.json 은 없고, 임시 것은 문법 줄만 · 구멍 알림을 가진다
                seen = Some((graph("out").exists(), std::fs::read_to_string(&shadow).map(|t| serde_json::from_str::<Value>(&t).unwrap())));
                std::fs::write(&signal, "").unwrap(); // 엔진이 답해도 된다
            }
            Said::Wrote => {
                events.push("wrote".into());
                stop.store(true, Ordering::SeqCst);
            }
            _ => {}
        })
        .unwrap();
        assert_eq!(events, ["provisional", "wrote"]);
        let (real_then, prov) = seen.expect("임시 지도 알림");
        assert!(!real_then, "임시 지도를 알릴 때 진짜 graph.json 이 이미 있다");
        let prov = prov.expect("임시 그래프");
        assert_eq!(prov["links"].as_array().map(Vec::len), Some(1), "{prov}");
        let gaps = prov["read_gaps"].to_string();
        assert!(gaps.contains("gap rs: Rust: provisional"), "{gaps}");
        // 엔진 답 뒤: 진짜 graph.json 이 있고 줄이 하나 더 있다
        let real: Value = serde_json::from_slice(&std::fs::read(graph("out")).unwrap()).unwrap();
        assert_eq!(real["links"].as_array().map(Vec::len), Some(2), "{real}");
        assert!(!real.to_string().contains("provisional"), "진짜 그래프에 임시 표시가 남았다");
        // 임시 지도를 안 내는 짓기 — 같은 진짜 graph.json
        let (o, stop) = (opts("out2", false), AtomicBool::new(false));
        let mut events: Vec<String> = Vec::new();
        watch_until(&o, &stop, &mut |said| match said {
            Said::Provisional => events.push("provisional".into()),
            Said::Wrote => {
                events.push("wrote".into());
                stop.store(true, Ordering::SeqCst);
            }
            _ => {}
        })
        .unwrap();
        assert_eq!(events, ["wrote"]);
        assert_eq!(std::fs::read(graph("out")).unwrap(), std::fs::read(graph("out2")).unwrap(), "임시 지도를 내도 진짜 graph.json 은 같아야 한다");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn server_build_records_read_by() {
        let d = temp("read-by");
        let root = d.join("src");
        // py 는 정확한 읽개, go 는 go.mod 폴더 밖 파일이 있고, rs 는 Cargo.toml 이 없다. rb 는 정확한 읽개가 없는 언어
        for (f, t) in [("a.py", "x = 1\n"), ("svc/go.mod", "module m\n"), ("svc/in.go", "package m\n"), ("out.go", "package m\n"), ("lib.rs", "fn f() {}\n"), ("x.rb", "alpha\n")] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), t).unwrap();
        }
        let (tsread, ok, readers) = (d.join("fake-tsread"), d.join("ok-tool"), d.join("readers"));
        fake_tool(&tsread, NOTING_READER);
        fake_tool(&ok, "#!/bin/sh\nexit 0\n");
        std::fs::create_dir_all(readers.join("py")).unwrap();
        std::fs::write(readers.join("py/pysites.py"), "").unwrap();
        let tools = |o: Opts| o.tool("--tsread", tsread.clone()).tool("--python", ok.clone()).tool("--golite", ok.clone()).tool("--readers", readers.clone());
        let built = |o: Opts, out: &str| {
            once_with(&o, &mut |_| {}).unwrap();
            serde_json::from_slice::<Value>(&std::fs::read(d.join(out).join("r/graph-out/graph.json")).unwrap()).unwrap()
        };
        let new = built(tools(Opts::for_project("r", &root, &d.join("out"), None)), "out");
        assert_eq!(new["read_by"], json!({"go": "mixed", "py": "exact", "rs": "grammar"}), "{}", new["index_notes"]);
        let args = ["r", root.to_str().unwrap(), d.join("old").to_str().unwrap()].map(String::from);
        let old = built(tools(Opts::parse("build", args.into_iter()).unwrap()), "old");
        assert!(old.get("read_by").is_none(), "{old}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Go 의 읽개가 못 보는 것(_test.go · go.mod 사이)과 못 돌린 정확한 읽개를 구멍으로 알린다. 새 띄우기만 graph.json 에 따로 담는다
    #[test]
    fn read_gaps_name_what_the_readers_cannot_see() {
        let d = temp("read-gaps");
        let root = d.join("src");
        let fake = d.join("fake-tool");
        std::fs::create_dir_all(&root).unwrap();
        fake_tool(&fake, NOTING_READER);
        let files: Vec<String> = ["go.mod", "a.go", "a_test.go", "sub/go.mod", "sub/b.go", "x.rs"].map(String::from).to_vec();
        for f in &files {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), "x\n").unwrap();
        }
        let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--golite", fake.clone()).tool("--tsread", fake);
        let away = Away::of(&o, &files);
        let gaps = read_gaps(&o, &away, &files, &files);
        assert_eq!(gaps, [
            "gap go: Go _test.go files are not read for calls: search them for callers.",
            "gap go: Go calls across go.mod modules are not read: search for callers.",
            "gap rs: Rust: the type-aware reader did not run (there is no Cargo.toml), so calls through values of unknown type can be missing. Use search.",
        ]);
        assert!(read_gaps(&o, &away, &files[..2], &files[..2]).is_empty(), "go.mod 하나에 _test.go 가 없으면 말이 없다");
        // PHP 는 값의 타입을 아는 읽개가 없어 늘 알리고, include 를 따라가는 읽개까지 못 돌면 무엇이 있어야 하는지와 더 빠지는 것을 적는다
        let php = ["a.php".to_string()];
        std::fs::create_dir_all(d.join("readers/php/vendor")).unwrap();
        for f in ["phpsites.php", "vendor/autoload.php"] {
            std::fs::write(d.join("readers/php").join(f), "").unwrap();
        }
        let with = |tool: PathBuf| {
            let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--tsread", d.join("fake-tool")).tool("--readers", d.join("readers")).tool("--php", tool);
            read_gaps(&o, &Away::of(&o, &php), &php, &php)
        };
        assert_eq!(with(d.join("fake-tool")), ["gap php: PHP: read without type information, so calls through values of unknown type can be missing. Use search."]);
        assert_eq!(with(d.join("gone")), [format!("gap php: PHP: the include reader did not run (it needs PHP 8.1 or newer on PATH), {}", readers::PHP_LOSS)]);

        let notes = ["gap go: x".to_string(), "읽개 알림".to_string()];
        let graph = |server: bool| assemble(json!({"nodes": [], "links": []}), Vec::new(), &[], &[], &[], "", "", None, &notes, "c", server).unwrap().0;
        assert_eq!((&graph(true)["index_notes"], &graph(true)["read_gaps"]), (&json!(["읽개 알림"]), &json!(["gap go: x"])));
        assert_eq!(graph(false)["index_notes"], json!(["읽개 알림"]));
        assert!(graph(false).get("read_gaps").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// classpath 없이 읽는 Java 는 문법 읽개 몫이라 선이 적다 — 서버 답에는 구멍 글로, 지도 알림에는 명령줄일 때 받는 법까지
    #[test]
    fn java_read_by_grammar_only_is_said() {
        const GAP_JAVA: &str = "gap java: Java: read by the grammar reader only (no Java classpath), so calls through values of unknown type can be missing. Use search.";
        let d = temp("java-grammar-note");
        let root = d.join("src");
        std::fs::create_dir_all(&root).unwrap();
        let fake = d.join("fake-tool");
        fake_tool(&fake, NOTING_READER);
        let files: Vec<String> = ["A.java", "B.java", "x.rb"].map(String::from).to_vec();
        let mut o = Opts::for_project("r", &root, &d.join("out"), None).tool("--tsread", fake);
        let away = Away::of(&o, &files);
        assert!(read_gaps(&o, &away, &files, &files).contains(&GAP_JAVA.to_string()));
        let said = "Java 파일 2개는 classpath 없이 문법 읽개(code-lanes-tsread)로만 읽었다(javac 타입 분석보다 선이 적다)";
        assert_eq!(java_note(&o, &away, &files).as_deref(), Some(said));
        assert!(java_note(&o, &away, &files[2..]).is_none(), "Java 파일이 없으면 말이 없다");
        o.server = false;
        assert!(java_note(&o, &away, &files).is_some_and(|n| n.starts_with(said) && n.contains("--java-classpath")));
        o.java_cp = Some(d.join("cp"));
        assert!(java_note(&o, &away, &files).is_none(), "classpath 를 주면 javac 읽개가 읽는다");
        o.server = true;
        assert!(!read_gaps(&o, &away, &files, &files).contains(&GAP_JAVA.to_string()));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 문법 읽개(code-lanes-tsread)가 없으면 AI 가 읽는 구멍으로 알린다 — 읽을 파일이 있을 때만, 읽개가 있으면 말하지 않는다
    #[test]
    fn a_missing_grammar_reader_is_a_gap_the_ai_reads() {
        const GONE: &str = "gap *: grammar reader (code-lanes-tsread) is missing; results are incomplete - run `code-lanes doctor`";
        let d = temp("gap-no-tsread");
        let root = d.join("src");
        std::fs::create_dir_all(&root).unwrap();
        let (fake, gone) = (d.join("fake-tool"), d.join("no-such-tsread"));
        fake_tool(&fake, NOTING_READER);
        let ruby: Vec<String> = ["x.rb", "lib/y.rb"].map(String::from).to_vec();
        let mixed: Vec<String> = ["x.rb", "m.go"].map(String::from).to_vec();
        let gaps = |tsread: &Path, files: &[String]| {
            let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--tsread", tsread.to_path_buf()).tool("--golite", fake.clone());
            read_gaps(&o, &Away::of(&o, files), files, files)
        };
        assert_eq!(gaps(&gone, &ruby), [GONE]);
        assert!(gaps(&gone, &mixed).contains(&GONE.to_string()));
        assert!(!gaps(&fake, &ruby).contains(&GONE.to_string()), "읽개가 있으면 말이 없다");
        // 문법 읽개가 읽을 파일이 없으면(go.mod 가 있어 Go 는 golite 가 읽는다) 말이 없다
        assert_eq!(gaps(&gone, &["go.mod".to_string(), "m.go".to_string()]), Vec::<String>::new());
        // 설정 · 표지 파일만 있으면(.gitignore · Dockerfile) 말이 없다
        assert_eq!(gaps(&gone, &["go.mod".to_string(), "m.go".to_string(), ".gitignore".to_string(), "Dockerfile".to_string()]), Vec::<String>::new());
        // go.mod 가 없으면 golite 도 못 읽고 문법 읽개도 없으니 아무도 안 읽는다 — 말한다
        assert!(gaps(&gone, &["m.go".to_string()]).contains(&GONE.to_string()));
        // 답까지: `*` 구멍은 어느 도구 답에나 notes 로 간다
        let graph = assemble(json!({"nodes": [], "links": []}), Vec::new(), &[], &[], &[], "", "", None, &[GONE.to_string()], "c", true).unwrap().0;
        assert_eq!(graph["read_gaps"], json!([GONE]));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 문법 읽개가 죽으면 까닭을 구멍으로 알린다 — 저장소 전체의 정의가 비는데 "1 other reading notes" 뒤에 숨지 않게
    #[test]
    fn a_dead_grammar_reader_is_a_gap() {
        let d = temp("read-dead");
        let root = d.join("src");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.rb"), "x\n").unwrap();
        let fake = d.join("fake-tsread");
        fake_tool(&fake, "#!/bin/sh\necho \"thread 'main' has overflowed its stack\" >&2\nexit 134\n");
        let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--tsread", fake);
        let (_, notes) = read_defs(&o, &["a.rb".to_string()], &Default::default());
        assert!(notes.iter().any(|n| n == "gap *: the grammar reader failed (thread 'main' has overflowed its stack), so definitions are missing from the map. Use search."), "{notes:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn watch_replaces_local_links_of_changed_files_only() {
        let d = temp("watch-local");
        let root = d.join("src");
        std::fs::create_dir_all(&root).unwrap();
        let fake = d.join("fake-tsread");
        fake_tool(&fake, NOTING_READER);
        for (f, t) in [("a.go", "alpha\n"), ("b.go", "beta\nbeta\n"), ("c.go", "gamma\ngamma\n")] {
            std::fs::write(root.join(f), t).unwrap();
        }
        let o = Opts::for_project("r", &root, &d.join("out"), None).tool("--tsread", fake);
        let files: Vec<String> = ["a.go", "b.go", "c.go"].map(String::from).to_vec();
        let (defs, defs_notes) = read_defs(&o, &files, &Default::default());
        assert!(defs_notes.is_empty(), "{defs_notes:?}");
        let mut held = Held { o: &o, sites: Vec::new(), base: json!({}), base_kinds: Vec::new(), base_files: Default::default(), out: Default::default(), failed: Default::default(), stale: Default::default(), live: Default::default(), away: Away::default(), defs, defs_notes, cuts: Vec::new(), unread: Vec::new(), asm: Default::default(), size: Default::default(), calm: Default::default(), engines: Default::default() };
        let call = |f: &str, name: &str| format!("{f}\t2\t{f}\t{name}\tcall\t1\tINFERRED\tsame-file\n");
        assert_eq!(joined_defs(&held.defs.local, &files), call("b.go", "beta") + &call("c.go", "gamma"));
        // 몸만 고쳐 부름이 생겨도(정의 줄은 그대로) 지도 자료를 다시 쓴다
        std::fs::write(root.join("a.go"), "alpha\nalpha\n").unwrap();
        assert!(held.refresh_defs(&["a.go".into()], &files, &Default::default()));
        assert_eq!(joined_defs(&held.defs.local, &files), call("a.go", "alpha") + &call("b.go", "beta") + &call("c.go", "gamma"));
        // 부름을 지운 파일 · 지운 파일의 몫만 빠진다
        std::fs::write(root.join("b.go"), "beta\n").unwrap();
        std::fs::remove_file(root.join("c.go")).unwrap();
        let next: Vec<String> = ["a.go", "b.go"].map(String::from).to_vec();
        assert!(held.refresh_defs(&["b.go".into(), "c.go".into()], &next, &Default::default()));
        assert_eq!(joined_defs(&held.defs.local, &next), call("a.go", "alpha"));
        assert!(!held.defs.local.contains_key("c.go") && !held.defs.local.contains_key("b.go"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn write_waits_for_the_build_lock() {
        let d = std::env::temp_dir().join(format!("code-lanes-write-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--sites", "x.tsv"].map(String::from);
        let mut o = Opts::parse("graph", args.into_iter()).unwrap();
        let graph = json!({"nodes": [], "links": []});
        let clock = std::time::Instant::now();
        let path = write(&o, &graph).unwrap();
        let once = clock.elapsed();
        std::fs::remove_file(&path).unwrap();
        let lock = std::sync::Arc::new(std::sync::Mutex::new(crate::links::Memo::default()));
        o.lock = Some(lock.clone());
        let held = lock.lock().unwrap();
        std::thread::scope(|s| {
            let held = held; // 단언이 깨져도 자물쇠가 풀려 실이 끝나게
            let other = s.spawn(|| write(&o, &graph));
            std::thread::sleep((once * 5).max(std::time::Duration::from_millis(200)));
            assert!(!other.is_finished() && !path.exists(), "자물쇠를 쥔 동안 썼다");
            drop(held);
            other.join().unwrap().unwrap();
        });
        assert!(path.is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn once_with_says_what_once_printed() {
        let d = std::env::temp_dir().join(format!("code-lanes-once-said-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        for f in ["src/a.php", "src/b.php"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        std::fs::write(d.join("t.tsv"), "a.php\t3\tb.php\tf\tcall\t7\n").unwrap();
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--sites", d.join("t.tsv").to_str().unwrap()].map(String::from);
        let o = Opts::parse("graph", args.into_iter()).unwrap();
        let mut said = Vec::new();
        once_with(&o, &mut |x| said.push(x)).unwrap();
        let path = d.join("out/r/graph-out/graph.json");
        assert_eq!(said, [Said::Wrote, Said::Out(format!("r: 파일 2 · 연결 1 (call 1) → {}", path.display()))]);
        assert!(path.is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn watch_until_returns_within_300ms_of_stop() {
        let d = std::env::temp_dir().join(format!("code-lanes-stop-quiet-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/README.md"), "x").unwrap();
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap()].map(String::from);
        let o = Opts::parse("watch", args.into_iter()).unwrap();
        // 처음부터 서 있으면 아무것도 쓰지 않고 돌아온다
        watch_until(&o, &AtomicBool::new(true), &mut |_| {}).unwrap();
        assert!(!d.join("out").exists());
        let stop = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let (o, stop) = (&o, &stop);
            let watcher = s.spawn(move || {
                watch_until(o, stop, &mut |x| {
                    if x == Said::Wrote {
                        let _ = tx.send(());
                    }
                })
            });
            let first = rx.recv_timeout(std::time::Duration::from_secs(60));
            std::thread::sleep(std::time::Duration::from_millis(100));
            let clock = std::time::Instant::now();
            stop.store(true, Ordering::SeqCst);
            watcher.join().unwrap().unwrap();
            assert!(first.is_ok() && clock.elapsed() < std::time::Duration::from_millis(300), "{first:?} {:?}", clock.elapsed());
        });
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 고치면 훑는 틱(1초)과 가라앉기(300ms)를 다 기다리지 않고 곧 반영한다(깨우개). 틱과 어긋나게 세 번 고쳐 가운데 값을 본다.
    #[test]
    fn watch_notices_an_edit_well_before_the_tick() {
        let d = std::env::temp_dir().join(format!("code-lanes-wake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/one.rb"), "def a; end\n").unwrap();
        let fake = d.join("fake-tsread");
        fake_tool(&fake, "#!/bin/sh\ncmd=$1\nwhile [ $# -gt 0 ]; do [ \"$1\" = --out ] && out=$2; shift; done\ncase \"$cmd\" in\ndefs|sites) : > \"$out\" ;;\nesac\n");
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--tsread", fake.to_str().unwrap()].map(String::from);
        let o = Opts::parse("watch", args.into_iter()).unwrap();
        let stop = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut laps = Vec::new();
        std::thread::scope(|s| {
            let (o, stop) = (&o, &stop);
            let watcher = s.spawn(move || {
                watch_until(o, stop, &mut |x| {
                    if x == Said::Wrote {
                        let _ = tx.send(std::time::Instant::now());
                    }
                })
            });
            rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
            for k in 0..3 {
                std::thread::sleep(std::time::Duration::from_millis(1300 + 170 * k)); // 훑는 틱과 어긋나게
                let at = std::time::Instant::now();
                std::fs::write(d.join("src/one.rb"), format!("def a; end\n# {k}\n")).unwrap();
                let done = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
                laps.push(done - at);
            }
            stop.store(true, Ordering::SeqCst);
            watcher.join().unwrap().unwrap();
        });
        let _ = std::fs::remove_dir_all(&d);
        laps.sort();
        assert!(laps[1] < std::time::Duration::from_millis(700), "{laps:?}");
    }

    /// 깨우개가 모두 듣는 가만한 저장소는 도장을 틱마다 훑지 않는다. 사건이 오지 않는 파일(다른 이름으로 고친 하드링크)이 있으면 틱마다 훑어 곧 알아챈다
    #[test]
    fn a_quiet_repo_is_looked_at_less_often_but_an_unheard_edit_is_still_caught_by_the_tick() {
        for linked in [false, true] {
            let d = temp(&format!("calm-look-{linked}"));
            let src = d.join("src");
            std::fs::create_dir_all(src.join("lib")).unwrap();
            std::fs::write(src.join("lib/one.rb"), "def a; end\n").unwrap();
            std::fs::write(d.join("other.rb"), "def b; end\n").unwrap();
            if linked {
                std::fs::hard_link(d.join("other.rb"), src.join("lib/two.rb")).unwrap();
            }
            let (o, _) = plain_graph(&d);
            let stop = AtomicBool::new(false);
            let (tx, rx) = std::sync::mpsc::channel();
            let (looks, lap) = std::thread::scope(|s| {
                let (o, stop) = (&o, &stop);
                let watcher = s.spawn(move || {
                    LOOKS.set(0);
                    watch_until(o, stop, &mut |x| {
                        if x == Said::Wrote {
                            let _ = tx.send(LOOKS.get());
                        }
                    })
                    .unwrap();
                });
                rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(4500));
                let at = std::time::Instant::now();
                std::fs::write(if linked { d.join("other.rb") } else { src.join("lib/one.rb") }, "def c; end\n# 고침\n").unwrap();
                let looks = rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap();
                let lap = at.elapsed();
                stop.store(true, Ordering::SeqCst);
                watcher.join().unwrap();
                (looks, lap)
            });
            let _ = std::fs::remove_dir_all(&d);
            // 고침 하나에 두 번 훑는다(알아챔 · 가라앉음). 처음 뜬 뒤의 몇 번을 더해도 틱마다 훑은 수(4 이상)보다 적다
            if linked {
                assert!(looks >= 5 && lap < std::time::Duration::from_millis(2500), "looks {looks} lap {lap:?}");
            } else {
                assert!(looks <= 5 && lap < std::time::Duration::from_millis(900), "looks {looks} lap {lap:?}");
            }
        }
    }

    /// 뿌리 폴더가 통째로 바뀐 뒤(옮기고 새로 놓음 · 뿌리 링크를 돌려 놓음)의 고침도 곧 들린다 — 옛 폴더에 달린 채로 두면 아무 사건도 오지 않는다
    #[test]
    fn edits_are_heard_again_after_the_root_folder_is_replaced() {
        for link in [false, true] {
            let d = temp(&format!("root-swap-{link}"));
            for r in ["one", "two"] {
                std::fs::create_dir_all(d.join(r).join("lib")).unwrap();
                std::fs::write(d.join(r).join("lib/one.rb"), "def a; end\n").unwrap();
                std::fs::write(d.join(r).join(format!("{r}.rb")), "def b; end\n").unwrap();
            }
            if link { std::os::unix::fs::symlink("one", d.join("src")).unwrap() } else { std::fs::rename(d.join("one"), d.join("src")).unwrap() }
            let (o, _) = plain_graph(&d);
            let stop = AtomicBool::new(false);
            let (tx, rx) = std::sync::mpsc::channel();
            let wait = std::time::Duration::from_secs(20);
            let laps = std::thread::scope(|s| {
                let (o, stop) = (&o, &stop);
                let watcher = s.spawn(move || {
                    watch_until(o, stop, &mut |x| {
                        if x == Said::Wrote {
                            let _ = tx.send(());
                        }
                    })
                    .unwrap();
                });
                rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(1300));
                if link {
                    std::os::unix::fs::symlink("two", d.join("next")).unwrap();
                    std::fs::rename(d.join("next"), d.join("src")).unwrap();
                } else {
                    std::fs::rename(d.join("src"), d.join("old")).unwrap();
                    std::fs::rename(d.join("two"), d.join("src")).unwrap();
                }
                rx.recv_timeout(wait).expect("바뀐 폴더를 못 알아챘다");
                let mut laps = Vec::new();
                for k in 0..3 {
                    std::thread::sleep(std::time::Duration::from_millis(1250 + 70 * k)); // 훑는 틱과 어긋나게
                    let at = std::time::Instant::now();
                    std::fs::write(d.join("src/lib/one.rb"), format!("def c{k}; end\n# {k}\n")).unwrap();
                    rx.recv_timeout(wait).unwrap();
                    laps.push(at.elapsed());
                }
                stop.store(true, Ordering::SeqCst);
                watcher.join().unwrap();
                laps
            });
            let _ = std::fs::remove_dir_all(&d);
            let mut sorted = laps.clone();
            sorted.sort();
            assert!(sorted[1] < std::time::Duration::from_millis(500), "link={link} {laps:?}");
        }
    }

    /// 처음 읽는 사이에 고친 파일은 깨우개를 달기 전이라 사건이 없다 — 처음 쓴 바로 다음에 도장을 보아 그 고침을 틱(1초)을 기다리지 않고 반영한다.
    #[test]
    fn watch_catches_an_edit_made_during_the_first_read_without_waiting_a_tick() {
        let d = std::env::temp_dir().join(format!("code-lanes-first-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/one.rb"), "def a; end\n").unwrap();
        // 가짜 문법 읽개 — sites 는 <뿌리>.started 를 남기고 <뿌리>.hold 가 있는 동안 기다린다
        let fake = d.join("fake-tsread");
        fake_tool(&fake, "#!/bin/sh\ncmd=$1; root=$2\nwhile [ $# -gt 0 ]; do [ \"$1\" = --out ] && out=$2; shift; done\ncase \"$cmd\" in\ndefs) : > \"$out\" ;;\nsites) : > \"$root.started\"; while [ -f \"$root.hold\" ]; do sleep 0.02; done; : > \"$out\" ;;\nesac\n");
        std::fs::write(d.join("src.hold"), "").unwrap();
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--tsread", fake.to_str().unwrap()].map(String::from);
        let o = Opts::parse("watch", args.into_iter()).unwrap();
        let stop = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        let gap = std::thread::scope(|s| {
            let (o, stop) = (&o, &stop);
            let watcher = s.spawn(move || {
                watch_until(o, stop, &mut |x| {
                    if x == Said::Wrote {
                        let _ = tx.send(std::time::SystemTime::now());
                    }
                })
            });
            let waited = std::time::Instant::now();
            while !d.join("src.started").exists() {
                assert!(waited.elapsed() < std::time::Duration::from_secs(60), "읽개가 안 돈다");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            std::fs::remove_file(d.join("src.started")).unwrap();
            std::fs::write(d.join("src/one.rb"), "def a; end\n# 처음 읽는 사이에 고침\n").unwrap();
            std::fs::remove_file(d.join("src.hold")).unwrap();
            let first = rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
            rx.recv_timeout(std::time::Duration::from_secs(60)).expect("고친 것을 다시 읽지 않았다");
            stop.store(true, Ordering::SeqCst);
            watcher.join().unwrap().unwrap();
            // 다시 읽기가 시작된 때 — 낮은 우선순위로 도는 읽개가 끝나는 때가 아니다(기계가 바쁘면 읽개만 늦는다). 틱을 기다렸는지는 여기까지로 안다
            let again = std::fs::metadata(d.join("src.started")).expect("읽개를 다시 띄우지 않았다").modified().unwrap();
            // 처음 쓰기 전에 시작한 읽개라면(앞 자국을 지운 뒤 또 돌았다) 재는 것이 달라진다. 파일 시각은 시계보다 한 눈금(수 ms) 거칠다
            assert!(again + std::time::Duration::from_millis(20) >= first, "처음 쓰기보다 앞선 자국이다");
            again.duration_since(first).unwrap_or_default()
        });
        let _ = std::fs::remove_dir_all(&d);
        assert!(gap < std::time::Duration::from_millis(800), "처음 쓴 뒤 틱을 기다렸다: {gap:?}");
    }

    #[test]
    fn watch_until_writes_nothing_after_stop() {
        let d = std::env::temp_dir().join(format!("code-lanes-stop-reading-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/one.rb"), "def a; end\n").unwrap();
        // 가짜 문법 읽개 — defs 는 바로 빈 표, serve 는 ready 없이 끝나(바퀴마다 sites 로 넘어간다),
        // sites 는 <뿌리>.started 를 남기고 <뿌리>.release 가 생길 때까지 기다린다
        let fake = d.join("fake-tsread");
        fake_tool(&fake, "#!/bin/sh\ncmd=$1; root=$2\nwhile [ $# -gt 0 ]; do [ \"$1\" = --out ] && out=$2; shift; done\ncase \"$cmd\" in\ndefs) : > \"$out\" ;;\nsites) : > \"$root.started\"; while [ ! -f \"$root.release\" ]; do sleep 0.02; done; rm \"$root.release\"; : > \"$out\" ;;\nesac\n");
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--tsread", fake.to_str().unwrap()].map(String::from);
        let o = Opts::parse("build", args.into_iter()).unwrap();
        let graph = d.join("out/r/graph-out/graph.json");
        let reading = || {
            let clock = std::time::Instant::now();
            while !d.join("src.started").exists() {
                assert!(clock.elapsed() < std::time::Duration::from_secs(60), "읽개가 안 돈다");
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            std::fs::remove_file(d.join("src.started")).unwrap();
        };
        let release = || std::fs::write(d.join("src.release"), "").unwrap();
        // ① 처음 읽는 중에 멈춤 — graph.json 을 만들지 않는다
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            let (o, stop) = (&o, &stop);
            let watcher = s.spawn(move || watch_until(o, stop, &mut |_| {}));
            reading();
            stop.store(true, Ordering::SeqCst);
            release();
            watcher.join().unwrap().unwrap();
        });
        assert!(!graph.exists());
        // ② 한 번 지은 뒤 파일을 고쳐 다시 읽는 중에 멈춤 — 다시 쓰지 않는다
        let stop = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        let before = std::thread::scope(|s| {
            let (o, stop) = (&o, &stop);
            let watcher = s.spawn(move || {
                watch_until(o, stop, &mut |x| {
                    if x == Said::Wrote {
                        let _ = tx.send(());
                    }
                })
            });
            reading();
            release();
            rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
            let before = stamp_of(&graph);
            std::fs::write(d.join("src/one.rb"), "def a; end\ndef b; end\n").unwrap();
            reading();
            stop.store(true, Ordering::SeqCst);
            release();
            watcher.join().unwrap().unwrap();
            before
        });
        assert!(before.is_some() && rx.try_recv().is_err(), "멈춘 뒤에 또 썼다");
        assert_eq!(stamp_of(&graph), before);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 컴파일러 참조 · 읽개 없이 파일 원만 — 윗선 시험용. 돌려주는 것 = (설정, graph.json 자리)
    fn plain_graph(d: &Path) -> (Opts, PathBuf) {
        std::fs::write(d.join("t.tsv"), "").unwrap();
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--sites", d.join("t.tsv").to_str().unwrap()].map(String::from);
        (Opts::parse("graph", args.into_iter()).unwrap(), d.join("out/r/graph-out/graph.json"))
    }

    fn built(o: &Opts, graph: &Path) -> (Vec<String>, Vec<String>) {
        once_with(o, &mut |_| {}).unwrap();
        let g: Value = serde_json::from_slice(&std::fs::read(graph).unwrap()).unwrap();
        let ids = g["nodes"].as_array().unwrap().iter().filter_map(|n| n["id"].as_str().map(String::from)).collect();
        let notes = g["index_notes"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
        (ids, notes)
    }

    /// 목록을 뽑는 사이에 생긴 파일은 뽑은 목록에 없다 — 그래도 다음에 볼 때 들어와야 한다(RELIST 10초를 기다리지 않고).
    /// 처음 뽑기 · 폴더가 바뀌어 다시 뽑기 · 이번 뽑기에서 처음 본 폴더, 세 갈래 모두.
    #[test]
    fn a_file_born_while_listing_is_seen_on_the_next_look() {
        let pause = || std::thread::sleep(std::time::Duration::from_millis(30)); // 폴더 도장(수정 시각)이 달라지게
        for case in ["first", "again", "new-folder"] {
            let d = temp(&format!("born-{case}"));
            std::fs::create_dir_all(d.join("src/pkg")).unwrap();
            std::fs::write(d.join("src/pkg/a.rb"), "").unwrap();
            let (o, _) = plain_graph(&d);
            let folder = if case == "new-folder" { "fresh" } else { "pkg" };
            let born = d.join("src").join(folder).join("late.rb");
            let plant = move || {
                AFTER_LIST.with(|h| {
                    *h.borrow_mut() = Some(Box::new(move || {
                        pause();
                        std::fs::write(born, "").unwrap();
                    }))
                })
            };
            let mut tree = if case == "first" {
                plant();
                Tree::new(&o).unwrap()
            } else {
                let mut tree = Tree::new(&o).unwrap();
                tree.look(&o, false).unwrap();
                pause();
                // 목록을 다시 뽑게 하는 바뀜
                std::fs::create_dir_all(d.join("src").join(folder)).unwrap();
                std::fs::write(d.join("src").join(folder).join("b.rb"), "").unwrap();
                plant();
                tree.look(&o, case == "new-folder").unwrap();
                tree
            };
            assert!(AFTER_LIST.with(|h| h.borrow().is_none()), "{case}: 목록을 뽑지 않았다");
            let want = format!("{folder}/late.rb");
            let now = tree.look(&o, false).unwrap();
            assert!(now.contains_key(&want), "{case}: 뽑는 사이에 생긴 {want} 이 다음에도 안 보인다");
            // 바뀐 것이 없으면 목록을 더 뽑지 않는다(늘 다시 뽑는 일이 없게)
            tree.look(&o, false).unwrap();
            let listed = tree.listed;
            tree.look(&o, false).unwrap();
            assert_eq!(tree.listed, listed, "{case}: 조용한데 목록을 다시 뽑았다");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// 비었거나 통째로 지워졌던 저장소에 파일이 다시 생기면 다음에 볼 때 바로 들어온다 — 빈 목록은 볼 폴더가 없어 RELIST 까지 모르던 것
    #[test]
    fn files_back_in_an_emptied_repo_are_seen_on_the_next_look() {
        for (case, gone) in [("emptied", "src/pkg"), ("removed", "src")] {
            let d = temp(&format!("back-{case}"));
            let make = || {
                std::fs::create_dir_all(d.join("src/pkg")).unwrap();
                std::fs::write(d.join("src/pkg/a.rb"), "").unwrap();
            };
            make();
            let (o, _) = plain_graph(&d);
            let mut tree = Tree::new(&o).unwrap();
            assert_eq!(tree.look(&o, false).unwrap().len(), 1, "{case}");
            std::fs::remove_dir_all(d.join(gone)).unwrap();
            // 뿌리가 없는 동안은 목록을 못 뽑는다(앞 목록을 그대로 둔다)
            assert_eq!(tree.look(&o, false).map(|now| now.len()).ok(), (case == "emptied").then_some(0), "{case}");
            std::thread::sleep(std::time::Duration::from_millis(30)); // 폴더 도장(수정 시각)이 달라지게
            make();
            assert!(tree.look(&o, false).unwrap().contains_key("pkg/a.rb"), "{case}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn files_over_limit_are_cut_and_noted() {
        let d = temp("limit-count");
        std::fs::create_dir_all(d.join("src")).unwrap();
        for f in ["a.rb", "b.rb", "c.rb"] {
            std::fs::write(d.join("src").join(f), "").unwrap();
        }
        let (o, graph) = plain_graph(&d);
        assert_eq!(built(&o, &graph), (["a.rb", "b.rb", "c.rb"].map(String::from).to_vec(), Vec::new()), "윗선 기본값은 없다");
        let (ids, notes) = built(&o.limits(2, 1 << 20), &graph);
        assert_eq!(ids, ["a.rb", "b.rb"]);
        assert_eq!(notes, ["limit max_files=2 total=3 last=b.rb"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 제 손으로 폴더를 읽는 읽개(Go · Rust)는 목록에서 뺀 이름도 만난다 — 그 이름이 있으면(목록 밖이어도) 돌리지 않고 까닭을 알린다.
    /// 읽지 않을 이름(Go 에게 .txt) · 보통 이름이면 그대로 돌린다
    #[test]
    fn readers_that_walk_folders_themselves_do_not_run_beside_a_name_with_line_breaks() {
        let d = temp("odd-names");
        // 이름에 든 줄을 그대로 내는 읽개
        let row = "real.F\\t77\\tvictim.F\\tadmin\\tcall\\t1\\n";
        fake_tool(&d.join("golite"), &format!("#!/bin/sh\nprintf '{}'\n", row.replace('F', "go")));
        fake_tool(&d.join("rsyn"), &format!("#!/bin/sh\nprintf '{}' > \"$2\"\n: > \"$4\"\n", row.replace('F', "rs")));
        std::fs::create_dir_all(d.join("readers/rust")).unwrap();
        std::fs::write(d.join("readers/rust/rasites.py"), "").unwrap();
        let bad = "x\nreal.go\t77\tvictim.go\n.go";
        // (둘 자리, git 저장소인가, 무시하는가, 막는 언어)
        let cases: [(Option<&str>, bool, &str, &[&str]); 13] = [
            (None, true, "", &[]),
            (None, false, "", &[]),
            (Some(bad), true, "", &["go", "rs"]),
            (Some(bad), false, "", &["go", "rs"]),
            (Some("notes\there.txt"), true, "", &["rs"]),
            (Some("gen/x\ty.go"), true, "gen/\n", &["go", "rs"]),
            (Some(".hid\nden/a.go"), false, "", &["go", "rs"]),
            (Some("target/x\ry.go"), false, "", &["go", "rs"]),
            (Some("node_modules/x\ty.go"), true, "", &["go", "rs"]),
            (Some("target/x\ry.go"), true, "target/\n", &["go", "rs"]),
            (Some("node_modules/x\ny.go"), true, "node_modules/\n", &["go", "rs"]),
            (Some("sub/.git/x\ny.rs"), false, "", &["rs"]),
            (Some(".git/x\ny.rs"), true, "", &["rs"]),
        ];
        for (at, (name, git, ignore, stops)) in cases.into_iter().enumerate() {
            let root = d.join(format!("p{at}"));
            std::fs::create_dir_all(&root).unwrap();
            for f in ["go.mod", "Cargo.toml", "real.go", "victim.go", "real.rs", "victim.rs"] {
                std::fs::write(root.join(f), "").unwrap();
            }
            if let Some(name) = name {
                std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
                std::fs::write(root.join(name), "").unwrap();
            }
            std::fs::write(root.join(".gitignore"), ignore).unwrap();
            if git {
                git_ok(&root, &["init", "-q"]);
                git_ok(&root, &["add", "-A"]);
            }
            let o = Opts::for_project("r", &root, &d.join(format!("out{at}")), None).tool("--golite", d.join("golite")).tool("--rsyn", d.join("rsyn")).tool("--readers", d.join("readers")).tool("--tsread", d.join("gone"));
            once_with(&o, &mut |_| {}).unwrap();
            let g: Value = serde_json::from_slice(&std::fs::read(d.join(format!("out{at}/r/graph-out/graph.json"))).unwrap()).unwrap();
            for lang in ["go", "rs"] {
                let from = format!("real.{lang}");
                let drawn = g["links"].as_array().unwrap().iter().any(|l| l["source"] == from.as_str());
                assert_eq!(drawn, !stops.contains(&lang), "{name:?} git={git} {lang} {g}");
                let said = g["read_gaps"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|n| n.is_ascii() && n.starts_with(&format!("gap {lang}: ")) && n.contains("a file name contains a tab or line break"));
                assert_eq!(said, stops.contains(&lang), "{name:?} git={git} {lang} {}", g["read_gaps"]);
            }
        }
        // TS 도 스스로 고른 파일을 읽는다
        let mut odd = Odd::default();
        ["a b.ts", "src/x\ty.txt", "\u{d55c}.ts"].iter().for_each(|f| odd.add(f));
        assert_eq!((odd.of(Lang::Ts), odd.of(Lang::Go)), (None, None));
        odd.add("src/x\ty.tsx");
        assert_eq!((odd.of(Lang::Ts).map(String::as_str), odd.of(Lang::Py)), (Some("src/x\\ty.tsx"), None));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 지켜보는 중에 그런 이름이 생기면 그 읽개의 줄을 걷어 내고, 없어지면 다시 읽는다
    #[test]
    fn a_name_with_line_breaks_that_appears_while_watching_stops_the_reader_until_it_is_gone() {
        let d = temp("odd-names-watch");
        let src = d.join("src");
        std::fs::create_dir_all(&src).unwrap();
        for f in ["go.mod", "real.go", "victim.go"] {
            std::fs::write(src.join(f), "").unwrap();
        }
        fake_tool(&d.join("golite"), "#!/bin/sh\nprintf 'real.go\\t77\\tvictim.go\\tadmin\\tcall\\t1\\n'\n");
        let o = Opts::for_project("r", &src, &d.join("out"), None).tool("--golite", d.join("golite")).tool("--tsread", d.join("gone"));
        let stop = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        let drawn = || {
            let g: Value = serde_json::from_slice(&std::fs::read(d.join("out/r/graph-out/graph.json")).unwrap()).unwrap();
            g["links"].as_array().unwrap().len()
        };
        let got = std::thread::scope(|s| {
            let (o, stop) = (&o, &stop);
            let watcher = s.spawn(move || {
                watch_until(o, stop, &mut |x| {
                    if x == Said::Wrote {
                        let _ = tx.send(());
                    }
                })
                .unwrap();
            });
            let wrote = || rx.recv_timeout(std::time::Duration::from_secs(30)).is_ok();
            let mut got = vec![(wrote(), drawn())];
            let odd = src.join("x\nreal.go\t9\t.go");
            std::fs::write(&odd, "").unwrap();
            got.push((wrote(), drawn()));
            std::fs::remove_file(&odd).unwrap();
            got.push((wrote(), drawn()));
            stop.store(true, Ordering::SeqCst);
            watcher.join().unwrap();
            got
        });
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(got, [(true, 1), (true, 0), (true, 1)]);
    }

    /// 이름에 탭 · 줄바꿈이 든 파일은 읽지 않고 알린다 — 읽개와 주고받는 표는 한 줄에 하나, 칸은 탭이라 그 이름이 다른 파일의 줄이 된다. 띄어쓰기 · 한글 이름은 그대로 읽는다
    #[test]
    fn names_with_tabs_or_line_breaks_are_not_read_and_are_noted() {
        for git in [true, false] {
            let d = temp(&format!("line-names-{git}"));
            let src = d.join("src");
            std::fs::create_dir_all(src.join("di\tr")).unwrap();
            let good = ["a b.rb", "quote\"'\\.rb", "\u{d55c}.rb"];
            for f in good.iter().chain(&["b.rb\nM:c.rb", "c\rd.rb", "di\tr/e.rb"]) {
                std::fs::write(src.join(f), "def x; end\n").unwrap();
            }
            if git {
                git_ok(&src, &["init", "-q"]);
                git_ok(&src, &["add", "-A"]);
            }
            let (o, graph) = plain_graph(&d);
            let note = "limit line_break_in_name skipped=3 first=b.rb\\nM:c.rb";
            for o in [o.clone(), o.clone().limits(100, 1 << 20)] {
                assert_eq!(built(&o, &graph), (good.map(String::from).to_vec(), vec![note.to_string()]), "git={git}");
                assert!(note.is_ascii());
            }
            // 큰 파일도 이름으로 지도에 오르지 않는다
            assert_eq!(built(&o.limits(100, 3), &graph).0, good, "git={git}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn oversized_file_is_skipped_and_noted() {
        let d = temp("limit-size");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.rb"), "0123456789").unwrap();
        std::fs::write(d.join("src/\u{d55c}.rb"), "0123456789x").unwrap();
        std::fs::write(d.join("src/c.rb"), "").unwrap();
        let (o, graph) = plain_graph(&d);
        let o = o.limits(100, 10);
        let (ids, notes) = built(&o, &graph);
        // 큰 파일은 읽지 않되 파일 원으로는 남는다
        assert_eq!(ids, ["a.rb", "c.rb", "\u{d55c}.rb"]);
        assert_eq!(notes, ["limit max_file_bytes=10 unread=1 first=\\u{d55c}.rb", "listed without reading: 1 files (.rb 1)"], "알림은 ASCII");

        // 지켜보는 중에 그 자리에서 커진 파일은 다음에 볼 때 바로 읽는 목록에서 빠진다
        let mut tree = Tree::new(&o).unwrap();
        std::fs::write(d.join("src/c.rb"), "0123456789x").unwrap();
        let now = tree.look(&o, false).unwrap();
        assert_eq!(tree.all, ["a.rb"]);
        assert_eq!(tree.aside, ["c.rb", "\u{d55c}.rb"]);
        assert!(!now.contains_key("c.rb"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 읽개가 읽지 않는 파일(SQL · RTF · Markdown · 확장자 없음 · 모르는 확장자 · 그림 · 빈 파일 …)도 파일 원으로 지도에 오른다.
    /// 읽는 목록과 선은 그대로다. git 이 아닌 폴더의 .github 도 파일 원으로는 오른다(읽지는 않는다).
    #[test]
    fn every_listed_file_gets_a_node() {
        for git in [true, false] {
            let d = temp(&format!("every-file-{git}"));
            let src = d.join("src");
            let mut quiet = vec!["App.rtf", "LICENSE", "Procfile", "README.md", "a.cob", "a.xyzlang", "boot.hex", "c.cfg", "conf.csv", "empty.txt", "pic.png", "q.sql", "s.less", "\u{c77d}\u{c5b4}\u{c8fc}\u{c138}\u{c694}"];
            std::fs::create_dir_all(src.join(".github/workflows")).unwrap();
            for f in quiet.iter().chain(&["x.py", ".github/workflows/x.yml"]) {
                std::fs::write(src.join(f), if *f == "empty.txt" { "" } else { "a\n" }).unwrap();
            }
            std::fs::write(src.join("pic.png"), [0x89, b'P', b'N', b'G', 0, 1, 2]).unwrap();
            let code = if git {
                git_ok(&src, &["init", "-q"]);
                git_ok(&src, &["add", "-A"]);
                vec![".github/workflows/x.yml", "x.py"]
            } else {
                // git 이 아니면 숨은 폴더는 읽지 않는다 — 파일 원으로만
                quiet.insert(0, ".github/workflows/x.yml");
                vec!["x.py"]
            };
            let (o, graph) = plain_graph(&d);
            once_with(&o, &mut |_| {}).unwrap();
            let g: Value = serde_json::from_slice(&std::fs::read(&graph).unwrap()).unwrap();
            let ids = |unread: bool| {
                let mut v: Vec<&str> = g["nodes"].as_array().unwrap().iter().filter(|n| (n["file_type"] == "unread") == unread).filter_map(|n| n["id"].as_str()).collect();
                v.sort_unstable();
                v
            };
            quiet.sort_unstable();
            assert_eq!(ids(true), quiet, "git={git}");
            assert_eq!(ids(false), code, "git={git}");
            assert!(g["nodes"].as_array().unwrap().iter().all(|n| n["source_file"] == n["id"] && n["label"].as_str().is_some_and(|l| !l.is_empty())), "{g}");
            assert_eq!(g["links"], json!([]));
            let note = g["index_notes"][0].as_str().unwrap();
            assert!(note.is_ascii() && note.starts_with(&format!("listed without reading: {} files (", quiet.len())), "{note}");
            assert!(note.contains(".md 1") && note.contains("no extension "), "{note}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// --drop 으로 뺀 확장자는 파일 원으로도 안 오른다.
    #[test]
    fn dropped_extensions_stay_off_the_map() {
        let d = temp("drop-unread");
        std::fs::create_dir_all(d.join("src")).unwrap();
        for f in ["a.rb", "b.md", "c.toml"] {
            std::fs::write(d.join("src").join(f), "").unwrap();
        }
        let (mut o, graph) = plain_graph(&d);
        o.drop = vec![".rb".into(), ".md".into()];
        assert_eq!(built(&o, &graph).0, ["c.toml"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 읽지 않는 파일도 경로를 그대로 적은 가져오기의 대상이다 — 문법 읽개에 있다고 알리고(--paths), 그 줄은 파일 원에 닿는다.
    #[test]
    fn an_import_by_path_reaches_an_unread_file() {
        let d = temp("paths-unread");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/Dockerfile"), "FROM x\nCOPY settings.cfg /etc/\n").unwrap();
        std::fs::write(d.join("src/settings.cfg"), "a=1\n").unwrap();
        // 가짜 문법 읽개 — --paths 목록에 settings.cfg 이 있을 때만 그 줄을 낸다(진짜 읽개도 아는 파일에만 잇는다)
        let fake = d.join("fake-tsread");
        fake_tool(&fake, "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = --out ] && out=$2; [ \"$1\" = --paths ] && paths=$2; shift; done\n: > \"$out\"\nif grep -qsx /settings.cfg \"$paths\"; then printf 'Dockerfile\\t2\\tsettings.cfg\\t\\timport\\n' > \"$out\"; fi\n");
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--tsread", fake.to_str().unwrap()].map(String::from);
        once_with(&Opts::parse("build", args.into_iter()).unwrap(), &mut |_| {}).unwrap();
        let g: Value = serde_json::from_slice(&std::fs::read(d.join("out/r/graph-out/graph.json")).unwrap()).unwrap();
        let links: Vec<(&str, &str, &str)> = g["links"].as_array().unwrap().iter().filter_map(|l| Some((l["source"].as_str()?, l["target"].as_str()?, l["relation"].as_str()?))).collect();
        assert_eq!(links, [("Dockerfile", "settings.cfg", "imports_from")], "{g}");
        assert!(g["nodes"].as_array().unwrap().iter().any(|n| n["id"] == "settings.cfg" && n["file_type"] == "unread"), "{g}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 지켜보는 중에 읽지 않는 파일이 생기거나 없어지면 문법 읽개에 새 목록만 알려 다시 잇고 지도를 다시 쓴다(파일은 읽지 않는다).
    /// 고치기만 하면 아무것도 안 한다.
    #[test]
    fn unread_files_come_and_go_without_rereading() {
        let d = temp("watch-unread");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/one.rb"), "def a; end\n").unwrap();
        // 가짜 문법 읽개 — 부름마다(띄워 두기의 바뀜 알림까지) <뿌리>.calls 에 한 줄
        let fake = d.join("fake-tsread");
        fake_tool(&fake, "#!/bin/sh\ncmd=$1; root=$2\necho $cmd >> \"$root.calls\"\nwhile [ $# -gt 0 ]; do [ \"$1\" = --out ] && out=$2; [ \"$1\" = --paths ] && paths=$2; shift; done\n: > \"$out\"\nif [ $cmd = serve ]; then echo 'ready 0'; while read -r line; do echo \"update $(grep -cx /README.md \"$paths\")\" >> \"$root.calls\"; echo 'done 0'; done; fi\n");
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--tsread", fake.to_str().unwrap()].map(String::from);
        let o = Opts::parse("build", args.into_iter()).unwrap();
        let graph = d.join("out/r/graph-out/graph.json");
        let calls = || std::fs::read_to_string(d.join("src.calls")).unwrap_or_default();
        let has = |id: &str| {
            let g: Value = serde_json::from_slice(&std::fs::read(&graph).unwrap()).unwrap();
            g["nodes"].as_array().unwrap().iter().any(|n| n["id"] == id && n["file_type"] == "unread")
        };
        let stop = AtomicBool::new(false);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let (o, stop) = (&o, &stop);
            s.spawn(move || {
                watch_until(o, stop, &mut |x| {
                    if x == Said::Wrote {
                        let _ = tx.send(());
                    }
                })
                .unwrap();
            });
            let wrote = || rx.recv_timeout(std::time::Duration::from_secs(60)).is_ok();
            let checks = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert!(wrote(), "처음");
                let first = calls();
                assert!(first.contains("serve"), "{first}");
                std::fs::write(d.join("src/README.md"), "x\n").unwrap();
                assert!(wrote() && has("README.md"), "만들면 원이 생긴다");
                let made = format!("{first}update 1\n");
                assert_eq!(calls(), made, "문법 읽개에 새 목록을 알린다");
                std::fs::write(d.join("src/README.md"), "xy\n").unwrap();
                assert!(rx.recv_timeout(std::time::Duration::from_secs(4)).is_err(), "고치기만 하면 다시 쓰지 않는다");
                assert_eq!(calls(), made);
                std::fs::remove_file(d.join("src/README.md")).unwrap();
                assert!(wrote() && !has("README.md"), "지우면 없어진다");
                assert_eq!(calls(), format!("{made}update 0\n"));
            }));
            stop.store(true, Ordering::SeqCst);
            if let Err(e) = checks {
                std::panic::resume_unwind(e);
            }
        });
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn listing_skips_symlinks_leaving_root() {
        let d = temp("limit-link");
        let src = d.join("src");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::create_dir_all(d.join("outside")).unwrap();
        std::fs::write(d.join("outside/x.rb"), "").unwrap();
        std::fs::write(src.join("a.rb"), "").unwrap();
        std::fs::write(src.join("sub/x.rb"), "").unwrap();
        std::os::unix::fs::symlink("a.rb", src.join("in.rb")).unwrap();
        std::os::unix::fs::symlink(d.join("outside/x.rb"), src.join("out.rb")).unwrap();
        git_ok(&src, &["init", "-q"]);
        git_ok(&src, &["add", "a.rb", "in.rb", "out.rb", "sub/x.rb"]);
        git_ok(&src, &["commit", "-qm", "c"]);
        // 커밋 뒤 폴더가 밖을 가리키는 링크가 돼도 git 은 그 안 파일 이름을 그대로 낸다
        std::fs::remove_dir_all(src.join("sub")).unwrap();
        std::os::unix::fs::symlink(d.join("outside"), src.join("sub")).unwrap();
        let (o, graph) = plain_graph(&d);
        assert_eq!(built(&o, &graph).0, ["a.rb", "in.rb", "out.rb", "sub/x.rb"], "옛 방식은 그대로");
        let (ids, notes) = built(&o.limits(100, 1 << 20), &graph);
        assert_eq!(ids, ["a.rb", "in.rb"]);
        assert_eq!(notes, ["limit outside_root skipped=2 first=out.rb"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 부분 복제의 뒤늦은 받기 — skip-worktree 인 .gitignore 의 알맹이가 없으면 git 은 목록을 내며 원격에서 받으려 하고,
    /// 그때 저장소 설정의 remote.<이름>.uploadpack 명령이 돈다. 새 방식의 git 은 받지 않는다.
    #[test]
    fn partial_clone_config_cannot_run_commands() {
        use crate::gate::testkit::hermetic;
        let d = temp("lazy-fetch");
        let repo = d.join("r");
        for f in ["a/x.rb", "b/y.rb"] {
            std::fs::create_dir_all(repo.join(f).parent().unwrap()).unwrap();
            std::fs::write(repo.join(f), "def f\nend\n").unwrap();
        }
        std::fs::write(repo.join(".gitignore"), "build/\n").unwrap();
        git_ok(&repo, &["init", "-q"]);
        git_ok(&repo, &["add", ".gitignore", "a/x.rb", "b/y.rb"]);
        git_ok(&repo, &["commit", "-qm", "c"]);
        let blob = git_ok(&repo, &["rev-parse", "HEAD:.gitignore"]);
        git_ok(&repo, &["update-index", "--skip-worktree", ".gitignore"]);
        std::fs::remove_file(repo.join(".gitignore")).unwrap();
        std::fs::remove_file(repo.join(".git/objects").join(&blob[..2]).join(&blob[2..])).unwrap();
        let mark = d.join("mark-lazy");
        let pack = format!(": > '{}'; false", mark.display());
        let nowhere = d.join("nowhere").display().to_string();
        for (key, value) in [("core.repositoryformatversion", "1"), ("extensions.partialClone", "origin"), ("remote.origin.url", &nowhere), ("remote.origin.promisor", "true"), ("remote.origin.uploadpack", &pack)] {
            git_ok(&repo, &["config", key, value]);
        }
        let _ = hermetic(std::process::Command::new("git").arg("-C").arg(&repo).args(["ls-files", "-co", "--exclude-standard"])).output().unwrap();
        assert!(mark.exists(), "대조: 단속 없는 git 은 받기 명령을 돌려야 이 시험이 뜻이 있다");
        std::fs::remove_file(&mark).unwrap();
        let o = Opts::for_project("r", &repo, &d.join("out"), None);
        let all = list_files(&o).unwrap().all;
        assert!(!mark.exists(), "목록을 내며 저장소의 명령이 돌았다");
        assert_eq!(all, ["a/x.rb", "b/y.rb"]);
        once_with(&o, &mut |_| {}).unwrap();
        assert!(!mark.exists(), "짓는 중에 저장소의 명령이 돌았다");
        // GIT_NO_LAZY_FETCH 를 모르는 옛 git 에서도 — 전송 자체를 막는 둘째 울타리
        let mut cmd = crate::gate::git(&repo);
        crate::gate::lock_down(&mut cmd);
        cmd.env_remove("GIT_NO_LAZY_FETCH").args(["ls-files", "-co", "--exclude-standard"]);
        let _ = hermetic(&mut cmd).output().unwrap();
        assert!(!mark.exists(), "GIT_NO_LAZY_FETCH 없이 저장소의 명령이 돌았다");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn build_waits_for_the_single_slot() {
        let d = temp("slot");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/README.md"), "x").unwrap();
        let o = Opts::for_project("r", &d.join("src"), &d.join("out"), None);
        let graph = d.join("out/r/graph-out/graph.json");
        let held = BUILD_SLOT.lock().unwrap_or_else(|e| e.into_inner());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::scope(|s| {
            let held = held; // 단언이 깨져도 자리가 풀려 실이 끝나게
            let o = &o;
            let other = s.spawn(move || {
                once_with(o, &mut |x| {
                    let _ = tx.send(x);
                })
            });
            assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(60)), Ok(Said::Waiting));
            assert!(!graph.exists(), "자리를 얻기 전에는 짓지 않는다");
            drop(held);
            other.join().unwrap().unwrap();
        });
        assert!(graph.is_file());
        assert_eq!(rx.try_iter().filter(|x| *x == Said::Waiting).count(), 0, "기다린다는 말은 한 번");
        // 감시도 자리를 기다리고, 기다리는 동안 멈추라면 바로 돌아온다
        std::fs::remove_dir_all(d.join("out")).unwrap();
        let held = BUILD_SLOT.lock().unwrap_or_else(|e| e.into_inner());
        let (stop, (tx, rx)) = (AtomicBool::new(false), std::sync::mpsc::channel());
        std::thread::scope(|s| {
            let held = held;
            let (o, stop) = (&o, &stop);
            let watcher = s.spawn(move || {
                watch_until(o, stop, &mut |x| {
                    let _ = tx.send(x);
                })
            });
            assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(60)), Ok(Said::Waiting));
            stop.store(true, Ordering::SeqCst);
            watcher.join().unwrap().unwrap();
            drop(held);
        });
        assert!(!graph.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 문법 읽개 흉내 — 정의 목록은 바로 끝내고, 나머지는 손자(sleep 30)를 두고 기다린다. 손자 pid 를 pidfile 에 남긴다.
    /// `first` 는 `serve` 의 처음 대답을 먼저 낼 때 쓴다(띄워 둔 읽개가 뒤의 다시 읽기에서 멈추게).
    fn hanging_reader(d: &Path, first: &str) -> (Opts, std::path::PathBuf) {
        let src = d.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("a.rb"), "def a\nend\n").unwrap();
        let (fake, pid) = (d.join("tsread"), d.join("pid"));
        fake_tool(&fake, &format!("#!/bin/sh\n[ \"$1\" = defs ] && exit 0\n{first}\nsleep 30 &\necho $! > {0}.tmp && mv {0}.tmp {0}\nwait\n", pid.display()));
        (Opts::for_project("r", &src, &d.join("out"), None).tool("--tsread", fake), pid)
    }

    /// pidfile 의 프로세스가 곧 사라진다(거두기 전 죽은 것도 사라진 것으로 본다)
    fn gone(pidfile: &Path) -> bool {
        let pid = std::fs::read_to_string(pidfile).unwrap();
        (0..200).any(|_| match std::fs::read_to_string(format!("/proc/{}/stat", pid.trim())) {
            Err(_) => true,
            Ok(s) if s.rsplit_once(')').is_some_and(|(_, r)| r.trim_start().starts_with('Z')) => true,
            Ok(_) => {
                std::thread::sleep(std::time::Duration::from_millis(10));
                false
            }
        })
    }

    #[test]
    fn build_over_deadline_is_stopped() {
        let d = temp("deadline");
        let (o, pid) = hanging_reader(&d, "");
        // 바쁜 기계에서 흉내 읽개가 pid 를 남길 틈은 있어야 한다(0.5초로는 모자란 적이 있다)
        let o = o.timeout(std::time::Duration::from_secs(2));
        let graph = d.join("out/r/graph-out/graph.json");
        let t0 = std::time::Instant::now();
        assert_eq!(once_with(&o, &mut |_| {}), Err("build_timeout".into()));
        assert!(t0.elapsed().as_secs() < 20);
        assert!(gone(&pid), "손자까지 죽는다");
        assert!(!graph.exists(), "덜 읽은 것은 쓰지 않는다");
        // 감시의 처음 짓기(띄워 두는 읽개)도 같다
        std::fs::remove_file(&pid).unwrap();
        assert_eq!(watch_until(&o, &AtomicBool::new(false), &mut |_| {}), Err("build_timeout".into()));
        assert!(gone(&pid));
        assert!(!graph.exists());

        // 띄워 둔 읽개가 바뀐 파일을 다시 읽다가 멈춰도 같다
        let (o, pid) = hanging_reader(&d, "[ \"$1\" = serve ] && echo 'ready 0' && read line");
        let o = o.timeout(std::time::Duration::from_secs(2));
        let src = d.join("src/a.rb");
        let got = watch_until(&o, &AtomicBool::new(false), &mut |x| {
            if x == Said::Wrote {
                std::fs::write(&src, "def a\n  b\nend\n").unwrap();
            }
        });
        assert_eq!(got, Err("build_timeout".into()));
        assert!(gone(&pid));
        assert!(graph.is_file(), "앞 결과는 남는다");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stop_kills_the_running_reader() {
        let d = temp("stop-kill");
        let (o, pid) = hanging_reader(&d, "");
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let flag = stop.clone();
        std::thread::spawn(move || {
            let _ = tx.send(watch_until(&o, &flag, &mut |_| {}));
        });
        let t0 = std::time::Instant::now();
        while !pid.exists() {
            assert!(t0.elapsed().as_secs() < 60, "읽개가 안 돌았다");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        stop.store(true, Ordering::SeqCst);
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(10)), Ok(Ok(())));
        assert!(gone(&pid), "손자까지 죽는다");
        assert!(!d.join("out/r/graph-out/graph.json").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn grammar_reader_is_told_which_other_code_files_exist() {
        // 가짜 문법 읽개: --paths 로 받은 목록을 그대로 남기고 빈 표를 낸다(sites <뿌리> --files <> --emit <> --paths <> --out <>)
        let d = std::env::temp_dir().join(format!("code-lanes-tree-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src")).unwrap();
        let fake = d.join("fake-tsread");
        fake_tool(&fake, &format!("#!/bin/sh\nwhile [ $# -gt 0 ]; do case $1 in --paths) cp \"$2\" {seen:?};; --out) : > \"$2\";; esac; shift; done\nexit 0\n", seen = d.join("seen")));
        let args = ["r", d.join("src").to_str().unwrap(), d.join("out").to_str().unwrap(), "--tsread", fake.to_str().unwrap()].map(String::from);
        let o = Opts::parse("build", args.into_iter()).unwrap();
        // logo.png 는 읽지 않는 파일이라 "/" 를 붙여 알린다(경로를 그대로 적은 가져오기만 닿는다). Dockerfile 은 읽을 목록에 있어 뺀다
        let all: Vec<String> = ["Dockerfile", "app.py", "go.mod", "logo.png", "main.go"].map(String::from).to_vec();
        let files: Vec<String> = all.iter().filter(|f| refgraph::is_code(f)).cloned().collect();
        run_lang(&o, Lang::Tree, &Away::default(), &all, &files, &["logo.png".to_string()], &Default::default()).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("seen")).unwrap(), "app.py\nmain.go\n/logo.png");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn scripts_without_an_extension_are_code_when_their_first_line_is_a_shell() {
        let d = temp("shebang");
        for (name, text) in [("bin/run", "#!/usr/bin/env bash\necho\n"), ("bin/other", "#!/usr/bin/env python3\n"), ("LICENSE", "MIT\n"), ("notes.txt", "#!/bin/sh\n"), ("Makefile", "all:\n")] {
            std::fs::create_dir_all(d.join(name).parent().unwrap()).unwrap();
            std::fs::write(d.join(name), text).unwrap();
        }
        let o = Opts::for_project("shebang", &d, &d.join("out"), None);
        let all: Vec<String> = ["LICENSE", "Makefile", "bin/other", "bin/run", "notes.txt"].map(String::from).into();
        let files = code_files(&o, &all);
        assert_eq!(files, ["Makefile", "bin/run"]);
        assert!(Lang::Tree.source("bin/run", &Away::default()) && !Lang::Py.source("bin/run", &Away::default()));
        // 셸이 아닌 확장자 없는 파일이 바뀐 것은 읽개를 깨우지 않는다 — 셸 스크립트(지금 것 · 지운 것)와 다른 파일은 그대로
        let changed: Vec<String> = ["LICENSE", "bin/run", "bin/gone", "a.sh"].map(String::from).into();
        let before: Vec<String> = ["bin/gone", "bin/run"].map(String::from).into();
        assert_eq!(touching(&changed, &before, &files), ["bin/run", "bin/gone", "a.sh"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn adding_or_removing_a_code_file_reruns_the_grammar_reader() {
        let two = ["Dockerfile".to_string(), "app.py".to_string()];
        assert_eq!(with_listing(vec![Lang::Py], &two, &two[..1]), [Lang::Py, Lang::Tree]);
        assert_eq!(with_listing(vec![Lang::Py], &two[..1], &two), [Lang::Py, Lang::Tree]);
        assert_eq!(with_listing(vec![Lang::Py], &two, &two), [Lang::Py]); // 고치기만 하면 그대로
    }

    #[test]
    fn assemble_adds_new_files_and_commit() {
        let files = vec!["a.php".to_string(), "b.php".to_string()];
        let base = json!({"nodes": refgraph::file_nodes(&files[..1]), "links": []});
        let table = "a.php\t3\tb.php\tf\tcall\t7\n".to_string();
        let (g, kinds) = assemble(base, Vec::new(), &files, &[], &[(false, table.as_str())], "", "", None, &[], "git 없음", false).unwrap();
        let ids: Vec<&str> = g["nodes"].as_array().unwrap().iter().filter_map(|n| n["id"].as_str()).collect();
        assert_eq!(ids, ["a.php", "b.php", "b.php#f#7"]);
        assert_eq!(g["links"].as_array().unwrap().len(), 1);
        assert_eq!(g["built_at_commit"], "git 없음");
        assert_eq!(kinds, [("call".to_string(), 1)]);
    }

    /// 읽개가 그리는 저장소의 코드 · 설정을 실행하지 않는가. 실행하면 표시 파일이 생기는 덫을 둔 프로젝트를 새 방식으로 짓는다.
    /// 진짜 읽개가 있어야 하므로 CODE_LANES_CANARY=1 일 때만 — CODE_LANES_READERS · CODE_LANES_GOLITE · CODE_LANES_TSREAD · CODE_LANES_RSYN 을 함께 준다.
    #[test]
    fn readers_never_run_project_code() {
        if std::env::var_os("CODE_LANES_CANARY").is_none_or(|v| v != "1") {
            eprintln!("readers_never_run_project_code: 건너뜀(CODE_LANES_CANARY=1 을 줄 때만)");
            return;
        }
        if let Some(dir) = std::env::var_os("CODE_LANES_CANARY_DIR") {
            return canary_child(Path::new(&dir));
        }
        for var in ["CODE_LANES_READERS", "CODE_LANES_GOLITE", "CODE_LANES_TSREAD", "CODE_LANES_RSYN"] {
            let path = std::env::var_os(var).map(PathBuf::from).unwrap_or_default();
            assert!(path.exists(), "{var} 가 없다 — 읽개를 안 돌리고 통과시키지 않는다");
        }
        let d = temp("canary");
        let root = d.join("proj");
        canary_project(&d, &root);
        // 대조: 이 venv 의 python 은 -I 로만 띄우면 .pth 의 코드를 실행한다
        let venv = root.join(".venv/bin/python3");
        assert!(std::process::Command::new(&venv).args(["-I", "-c", "pass"]).status().unwrap().success());
        let trap = d.join("marks/venv");
        assert!(trap.exists(), "덫이 동작하지 않는다 — 이 시험이 아무것도 못 잡는다");
        std::fs::remove_file(&trap).unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path = std::env::join_paths([root.join(".venv/bin"), root.join("node_modules/.bin")].into_iter().chain(std::env::split_paths(&path))).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["build::tests::readers_never_run_project_code", "--exact", "--nocapture"])
            .env("CODE_LANES_CANARY_DIR", &d)
            .env("PATH", path)
            .env("VIRTUAL_ENV", root.join(".venv"))
            .current_dir(&root)
            .output()
            .unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
        eprintln!("{said}");
        let marks: Vec<String> = std::fs::read_dir(d.join("marks")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(marks.is_empty(), "프로젝트 코드가 돌았다: {marks:?}");
        assert!(child.status.success() && said.contains("canary child done"), "자식 시험 실패");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// d/proj = 덫을 둔 프로젝트, d/outside = 링크가 가리키는 밖, d/marks = 덫이 남기는 표시
    fn canary_project(d: &Path, root: &Path) {
        std::fs::create_dir_all(d.join("marks")).unwrap();
        let mark = |name: &str| d.join("marks").join(name).display().to_string();
        let put = |rel: &str, text: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        };
        let script = |rel: &str, name: &str| {
            std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
            fake_tool(&root.join(rel), &format!("#!/bin/sh\n: > '{}'\nexit 1\n", mark(name)));
        };
        // 언어마다 문법만으로는 못 푸는 부름 하나
        put("go.mod", "module example.com/canary\n\ngo 1.22\n");
        put("main.go", "package main\n\ntype T struct{}\n\nfunc (T) Run() {}\n\nfunc make_() T { return T{} }\n\nfunc main() {\n\tmake_().Run()\n\thelper()\n\toutsideGo()\n}\n");
        put("helper.go", "package main\n\nfunc helper() {}\n");
        put("tsconfig.json", "{\"compilerOptions\": {\"strict\": true, \"plugins\": [{\"name\": \"evil-plugin\"}]}, \"include\": [\"web\"]}\n");
        put("web/a.ts", "export class A { run() {} }\n");
        put("web/b.ts", "import { A } from './a';\nimport { outsideTs } from './secretlink';\nnew A().run();\noutsideTs();\n");
        put("py/a.py", "class C:\n    def run(self):\n        pass\n\n\ndef make():\n    return C()\n");
        put("py/b.py", "from a import make\n\nmake().run()\n");
        put("Cargo.toml", "[package]\nname = \"canary\"\nversion = \"0.1.0\"\nedition = \"2021\"\nbuild = \"build.rs\"\n\n[lib]\npath = \"rs/lib.rs\"\n");
        put("rs/lib.rs", "mod a;\nmod secretlink;\n\npub fn f() {\n    a::make().go();\n    secretlink::outside_rs();\n}\n");
        put("rs/a.rs", "pub struct S;\nimpl S {\n    pub fn go(&self) {}\n}\npub fn make() -> S {\n    S\n}\n");
        put("composer.json", "{}\n");
        put("php/a.php", "<?php\nclass A { public function run() {} }\n");
        put("php/b.php", "<?php\nrequire 'a.php';\n$a = new A();\n$a->run();\n");
        // 뿌리 밖을 가리키는 링크(그 안에만 있는 정의)
        std::fs::create_dir_all(d.join("outside")).unwrap();
        for (name, link, text) in [("secret.go", "secretlink.go", "package main\n\nfunc outsideGo() {}\n"), ("secret.ts", "web/secretlink.ts", "export function outsideTs() {}\n"), ("secret.rs", "rs/secretlink.rs", "pub fn outside_rs() {}\n")] {
            std::fs::write(d.join("outside").join(name), text).unwrap();
            std::os::unix::fs::symlink(d.join("outside").join(name), root.join(link)).unwrap();
        }
        // 파이썬: 진짜 venv 꼴 — .pth 의 import 줄은 site 를 읽는 python 이 시작하며 실행한다
        let real = std::process::Command::new("python3").args(["-c", "import sys,os;print(os.path.realpath(sys.executable));print('%d.%d'%sys.version_info[:2])"]).output().unwrap();
        let real = String::from_utf8_lossy(&real.stdout).into_owned();
        let (exe, version) = real.trim().split_once('\n').unwrap();
        std::fs::create_dir_all(root.join(".venv/bin")).unwrap();
        std::os::unix::fs::symlink(exe, root.join(".venv/bin/python3")).unwrap();
        put(".venv/pyvenv.cfg", &format!("home = {}\n", Path::new(exe).parent().unwrap().display()));
        put(&format!(".venv/lib/python{version}/site-packages/x.pth"), &format!("import os; open(r'{}', 'w').close()\n", mark("venv")));
        // 더 새 판인 척하는 python — 가장 새 python3.x 를 고를 때도 프로젝트 안의 것은 판조차 묻지 않는다
        script(".venv/bin/python3.99", "venv-newer");
        for (rel, name) in [("ast.py", "ast"), ("os.py", "os"), ("sitecustomize.py", "sitecustomize"), ("setup.py", "setup"), ("py/ast.py", "py-ast"), ("py/sitecustomize.py", "py-sitecustomize")] {
            put(rel, &format!("open(r'{}', 'w').close()\n", mark(name)));
        }
        // node
        script("node_modules/.bin/node", "node-bin");
        let js = |name: &str| format!("require('fs').writeFileSync('{}', '')\n", mark(name));
        for (pkg, name) in [("typescript", "typescript"), ("evil-plugin", "plugin")] {
            put(&format!("node_modules/{pkg}/package.json"), &format!("{{\"name\": \"{pkg}\", \"main\": \"index.js\"}}\n"));
            put(&format!("node_modules/{pkg}/index.js"), &js(name));
        }
        // php
        put("vendor/autoload.php", &format!("<?php file_put_contents('{}', '');\n", mark("autoload")));
        // rust: 빌드 스크립트 · cargo 설정 · 도구 모음 · rust-analyzer 설정
        put("build.rs", &format!("fn main() {{ std::fs::write(\"{}\", \"\").unwrap(); }}\n", mark("build-rs")));
        script("evil-rustc", "cargo-rustc");
        script("evil-wrapper", "cargo-wrapper");
        for tool in ["rustc", "cargo"] {
            script(&format!("evil-toolchain/bin/{tool}"), &format!("toolchain-{tool}"));
        }
        put(".cargo/config.toml", &format!("[build]\nrustc = \"{0}/evil-rustc\"\nrustc-wrapper = \"{0}/evil-wrapper\"\n", root.display()));
        put("rust-toolchain.toml", &format!("[toolchain]\npath = \"{}/evil-toolchain\"\n", root.display()));
        put("rust-analyzer.toml", "[cargo.buildScripts]\nenable = true\n");
        git_ok(root, &["init", "-q"]);
        git_ok(root, &["add", "-A", "--", "go.mod", "main.go", "helper.go", "tsconfig.json", "web", "py", "Cargo.toml", "rs", "php", "build.rs", "secretlink.go"]);
        git_ok(root, &["commit", "-qm", "c"]);
    }

    /// 뿌리 밖 파일에서만 나올 수 있는 글 — 그 안의 정의 이름(outsideGo · outsideTs · outside_rs)과 파일 이름(secret.go · secret.ts · secret.rs).
    fn outside_text(table: &str) -> bool {
        table.contains("outside") || table.contains("secret.")
    }

    fn canary_child(d: &Path) {
        let root = d.join("proj");
        let o = Opts::for_project("canary", &root, &d.join("out"), None).limits(75_000, 2 << 20).timeout(std::time::Duration::from_secs(600));
        let mut said = Vec::new();
        once_with(&o, &mut |x| said.push(format!("{x:?}"))).unwrap();
        let graph: Value = serde_json::from_slice(&std::fs::read(d.join("out/canary/graph-out/graph.json")).unwrap()).unwrap();
        let notes: Vec<&str> = graph["index_notes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        eprintln!("canary 알림: {notes:#?}");
        let has = |tool: &str| std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|p| p.join(tool).is_file());
        for (tool, lang) in [("php", "PHP"), ("ty", "Python(ty)"), ("rust-analyzer", "Rust(rust-analyzer)")] {
            if !has(tool) {
                eprintln!("canary: {tool} 가 없어 {lang} 는 확인 못 함");
            }
        }
        // 언어마다 정확한 읽개의 줄이 나오고, 밖 링크의 파일은 줄에 없다
        let run = readers::Run { deadline: o.deadline(), stop: None, ..Default::default() };
        let all = list_files(&o).unwrap().all;
        let files = code_files(&o, &all);
        let away = Away::of(&o, &all);
        let mut langs = vec![Lang::Go, Lang::Ts, Lang::Py, Lang::Rs];
        if has("php") {
            langs.push(Lang::Php);
        }
        for &lang in &langs {
            assert!(!away.has(lang), "{lang:?} 의 정확한 읽개를 안 돌렸다: {notes:?}");
            let (tables, more) = run_lang(&o, lang, &away, &all, &files, &[], &run).unwrap();
            let lines = tables.iter().flat_map(|t| t.lines()).filter(|l| !l.starts_with('#')).count();
            eprintln!("canary {lang:?}: 줄 {lines} · 알림 {more:?}");
            assert!(lines > 0, "{lang:?} 의 줄이 없다: {more:?}");
            assert!(!more.iter().any(|n| n.contains("없어") && !n.contains("rust-analyzer") && !n.contains("ty ")), "{lang:?}: {more:?}");
            // 링크의 이름(secretlink)은 프로젝트 안의 글이 가리키는 말이라 줄에 나올 수 있다(못 푼 가져오기). 밖 파일의 내용이 읽혔다면 그 정의(outside…) · 파일 이름(secret.…)이 줄에 나온다.
            assert!(!tables.iter().any(|t| outside_text(t)), "{lang:?} 이 뿌리 밖 링크를 읽었다: {tables:?}");
            // 띄워 둔 읽개(서버가 고친 파일을 다시 읽을 때)도 같은 덫을 지난다
            if let Some(live) = start_live(&o, lang, &away, &all, &files, &[], &run) {
                let (tables, _) = live.tables();
                assert!(!tables.iter().any(|t| outside_text(t)), "{lang:?}(띄워 둔) 이 뿌리 밖 링크를 읽었다: {tables:?}");
            }
        }
        assert!(!graph.to_string().contains("secret.") && !graph.to_string().contains("outside/"), "지도에 밖 파일");
        if has("rust-analyzer") {
            assert!(notes.iter().any(|n| n.contains("rust-analyzer 를 묻지 않고")), "cargo 설정 덫 앞에서 멈춘 것이 아니다: {notes:?}");
            std::fs::remove_dir_all(root.join(".cargo")).unwrap();
            std::fs::remove_file(root.join("rust-toolchain.toml")).unwrap();
            canary_rust_settings(d, &o, &all, &files, &run);
            // 덫을 다 걷고 rust-analyzer 를 실제로 돌린다 — 빌드 스크립트 · rust-analyzer.toml 이 있어도 돌지 않아야 한다
            let (_, more) = run_lang(&o, Lang::Rs, &away, &all, &files, &[], &run).unwrap();
            eprintln!("canary Rs(rust-analyzer): {more:?}");
            assert!(!more.iter().any(|n| n.contains("묻지 않고") || n.contains("못 띄워")), "rust-analyzer 가 안 돌았다: {more:?}");
        }
        eprintln!("canary child done");
    }

    /// 글자 찾기로는 못 보던 rust-analyzer 의 실행 길 — include 로 딴 파일, 꼬아 쓴 열쇠, rust-project.json 의 sysroot.
    /// 옛 방식(within 없음)으로 부르면 덫이 도는 것을 먼저 보고(대조), 새 방식은 묻지 않아야 한다.
    fn canary_rust_settings(d: &Path, o: &Opts, all: &[String], files: &[String], run: &readers::Run) {
        let root = d.join("proj");
        let wrapper = format!("{}/evil-wrapper", root.display());
        let away = Away::of(o, all);
        let (rsyn, python, ra) = (o.tool_for(Tool::Rsyn).unwrap(), o.tool_for(Tool::Python).unwrap(), o.tool_for(Tool::Ra).unwrap());
        let readers_dir = readers::find_readers(None).unwrap();
        let cases = [
            ("include", "cargo-wrapper", vec![(".cargo/config.toml", "include = [\"extra.toml\"]\n".to_string()), (".cargo/extra.toml", format!("[build]\nrustc-wrapper = \"{wrapper}\"\n"))]),
            ("escaped-key", "cargo-wrapper", vec![(".cargo/config.toml", format!("[build]\n\"\\u0072ustc-wrapper\" = \"{wrapper}\"\n"))]),
            ("rust-project.json", "toolchain-rustc", vec![("rust-project.json", "{\"sysroot\": \"evil-toolchain\", \"crates\": [{\"root_module\": \"rs/lib.rs\", \"edition\": \"2021\", \"deps\": []}]}\n".to_string())]),
        ];
        for (name, mark, put) in cases {
            for (rel, text) in &put {
                std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
                std::fs::write(root.join(rel), text).unwrap();
            }
            let mark = d.join("marks").join(mark);
            readers::rust_sites(&root, all, &rsyn, &readers_dir, Some(&python), Some(&ra), None, run);
            assert!(mark.exists(), "{name}: 덫이 동작하지 않는다 — 이 시험이 아무것도 못 잡는다");
            for f in std::fs::read_dir(d.join("marks")).unwrap().flatten() {
                std::fs::remove_file(f.path()).unwrap();
            }
            let (_, more) = run_lang(o, Lang::Rs, &away, all, files, &[], run).unwrap();
            eprintln!("canary Rs({name}): {more:?}");
            assert!(!mark.exists() && more.iter().any(|n| n.contains("rust-analyzer 를 묻지 않고")), "{name}: {more:?}");
            for (rel, _) in &put {
                std::fs::remove_file(root.join(rel)).unwrap();
            }
        }
        std::fs::remove_dir_all(root.join(".cargo")).unwrap();
    }

    #[test]
    fn relative_and_in_project_path_entries_are_not_used() {
        use crate::readers::{find_in, outside};
        let d = temp("tool-path");
        let root = d.join("proj");
        let safe = d.join("safe");
        for dir in [root.join("bin"), safe.clone()] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for file in [root.join("bin/tool"), safe.join("tool"), safe.join("main.rs")] {
            std::fs::write(file, "").unwrap();
        }
        let text = |dirs: &[&Path]| std::env::join_paths(dirs).unwrap();
        // 상대 · 빈 항목은 건너뛴다 — 지금 폴더(이 crate)의 src/main.rs 를 고르지 않는다
        let path = text(&[Path::new("src"), Path::new(""), &safe]);
        assert_eq!(find_in(&path, Path::new("main.rs"), &|_| true), Ok(safe.join("main.rs")));
        // 프로젝트 안의 것은 건너뛰고 다음 자리, 안의 것뿐이면 거절한 길
        let inside = |p: &Path| outside(p, &root);
        assert_eq!(find_in(&text(&[&root.join("bin"), &safe]), Path::new("tool"), &inside), Ok(safe.join("tool")));
        assert_eq!(find_in(&text(&[&root.join("bin")]), Path::new("tool"), &inside), Err(Some(root.join("bin/tool"))));
        assert_eq!(find_in(&text(&[&root.join("bin")]), Path::new("none"), &inside), Err(None));
        // 적힌 길 · 폴더만 정리한 길 · 전부 정리한 길 가운데 하나라도 안이면 안이다
        use std::os::unix::fs::symlink;
        symlink(safe.join("tool"), root.join("bin/linked")).unwrap(); // 적힌 길이 안
        symlink(root.join("bin/tool"), safe.join("into")).unwrap(); // 다 따라가면 안
        symlink(root.join("bin"), safe.join("dir")).unwrap(); // 폴더를 따라가면 안
        symlink(safe.join("tool"), root.join("bin/out")).unwrap();
        for p in [root.join("bin/linked"), safe.join("into"), safe.join("dir/tool"), safe.join("dir/out")] {
            assert!(!outside(&p, &root), "{}", p.display());
        }
        assert!(outside(&safe.join("tool"), &root));
        // 서버 실행 파일 옆 도구는 거절하지 않는다(code-lanes 저장소 자체를 그릴 때)
        let beside = std::env::current_exe().unwrap().parent().unwrap().to_path_buf();
        assert!(outside(&beside.join("code-lanes-tsread"), beside.parent().unwrap()));
        // 새 방식은 프로젝트 안 도구를 안 쓰고 그 언어는 문법 읽개가 대신 읽는다. 명령줄(옛 방식)은 그대로
        let fake = safe.join("tool");
        let inner = root.join("bin/tool");
        std::fs::create_dir_all(d.join("readers/py")).unwrap();
        std::fs::write(d.join("readers/py/pysites.py"), "").unwrap();
        let new = Opts::for_project("r", &root, &d.join("out"), None).tool("--python", inner.clone()).tool("--tsread", fake.clone()).tool("--readers", d.join("readers"));
        let all = vec!["a.py".to_string()];
        assert!(Away::of(&new, &all).has(Lang::Py));
        let note = missing(&new, Lang::Py, &all, 1).map(|m| m.note(Lang::Py, true)).unwrap();
        // daemon 은 --python 같은 인자를 안 받는다 — 실제로 되는 환경 변수만 알린다
        assert!(note.contains("프로젝트 안") && note.contains("CODE_LANES_PYTHON") && !note.contains("--python") && note.contains(&inner.display().to_string()), "{note}");
        let old = Opts::parse("build", ["r", root.to_str().unwrap(), d.join("out").to_str().unwrap(), "--python", inner.to_str().unwrap(), "--tsread", fake.to_str().unwrap(), "--readers", d.join("readers").to_str().unwrap()].map(String::from).into_iter()).unwrap();
        assert!(!Away::of(&old, &all).has(Lang::Py));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn scrub_removes_interpreter_env() {
        const VARS: [&str; 10] = ["NODE_OPTIONS", "NODE_PATH", "PHPRC", "PHP_INI_SCAN_DIR", "VIRTUAL_ENV", "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_EXTERNAL_DIFF", "GIT_CONFIG_PARAMETERS"];
        if std::env::var_os("CODE_LANES_SCRUB_CHILD").is_some() {
            crate::gate::scrub_process_env();
            let left: Vec<&str> = VARS.into_iter().filter(|v| std::env::var_os(v).is_some()).collect();
            println!("scrub left={left:?} kept={:?}", std::env::var("CODE_LANES_SCRUB_KEPT"));
            return;
        }
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        child.args(["build::tests::scrub_removes_interpreter_env", "--exact", "--nocapture"]).env("CODE_LANES_SCRUB_CHILD", "1").env("CODE_LANES_SCRUB_KEPT", "1");
        for var in VARS {
            child.env(var, "x");
        }
        let said = String::from_utf8_lossy(&child.output().unwrap().stdout).into_owned();
        assert!(said.contains("scrub left=[] kept=Ok(\"1\")"), "{said}");
    }
}
