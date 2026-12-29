//! 새 띄우기(daemon)의 프로젝트 — 짓는 줄기 · 규칙 · 내리고 되살리기. 소켓 · TCP 받기는 뒤에 붙인다.
//!
//! 프로젝트마다 감시 줄기 하나가 build::watch_until 만 부른다. graph.json 을 쓸 때마다(Said::Wrote) 규칙을 올리고(put_project)
//! 지도를 만들어 화면에 알린다. 규칙 차례: 손 파일(.code-lanes/flow.json) → 직전 좋은 것(rules.json) → 자동 초안.
//! 생애(activate · park · remove · 규칙 바꿈)는 프로젝트마다 자물쇠 하나로 차례를 세운다 — 감시 줄기는 그 자물쇠를 잡지 않는다.
//! 그래서 감시를 멈출 때는 늘 stop → join → 뒷일(drop_project · 캐시 지우기 · 새 감시) 차례다.

mod serve;
pub use serve::{catch_signals, start, StartError};

use crate::build::{self, Said};
use crate::i18n::{tr, trf, Lang};
use crate::index::Index;
use crate::registry::{self, Project, Registry, State};
use crate::routes::Routes;
use crate::rules::Conf;
use crate::{draft, gate, trace, App};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// 손 규칙 파일(프로젝트 뿌리 기준)
pub const HAND_FILE: &str = ".code-lanes/flow.json";
impl Core {
    /// idx 로 만든 HTTP 길 — 처음 물을 때 파일을 읽어 만들고 기억한다. 파일 목록을 못 얻으면 None
    fn routes(&self, p: &Project, idx: &Arc<Index>) -> Option<Arc<Routes>> {
        let kept = hold(&self.routes).get(&p.id).filter(|(of, _)| std::ptr::eq(of.as_ptr(), Arc::as_ptr(idx))).map(|(_, routes)| routes.clone());
        if kept.is_some() {
            return kept;
        }
        let files = build::searchable(&p.root).map_err(|why| eprintln!("code-lanesd: {}: {why}", p.id)).ok()?;
        let made = Arc::new(crate::routes::build(&p.root, &files, idx));
        hold(&self.routes).insert(p.id.clone(), (Arc::downgrade(idx), made.clone()));
        Some(made)
    }
}

/// 프로젝트 캐시에 남기는 지금 규칙 — {"source":"auto"|"hand","dirs":<코드 폴더 목록 해시>,"rules":{…}}
const RULES: &str = "rules.json";
/// 화면 폴더가 없을 때의 자리 — 여기서는 어떤 파일도 안 나간다. 빈 경로는 작업 폴더가 되므로 쓰지 않는다
pub const NO_WEB: &str = "/nonexistent/code-lanes-web";
/// 실패한 것을 다시 해 보기까지(초)
const RETRY: u64 = 30;

#[cfg(test)]
pub type Hook = Arc<dyn Fn(&str) + Send + Sync>;

/// 글자 찾기 목록 기억(searchlist)을 이만큼 안 쓰면 버린다 — 감시 자리 · 메모리를 쉬는 프로젝트가 쥐지 않게
const SEARCH_LIST_IDLE: Duration = Duration::from_secs(300);
/// 글자 찾기가 쥔 파일 내용(search::Cache)을 이만큼 안 쓰면 내용만 버린다 — 놀 때 메모리를 쥐지 않게
const SEARCH_CACHE_IDLE: Duration = Duration::from_secs(30);

/// 서버로 뜰 때 읽개를 내리는 기본 쉼(초) — `Config::rest_after` 설명 참고
const DEFAULT_REST_SECS: u64 = 600;

pub struct Config {
    /// 사람 글(찾기 명령 답 · 로그)의 기본 언어 — 새 방식은 CODE_LANES_LANG(기본 영어), 시험이 만드는 설정은 한국어
    pub lang: Lang,
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub runtime_dir: Option<PathBuf>,
    pub home: PathBuf,
    pub euid: u32,
    pub port: u16,
    pub web: PathBuf,
    /// 이만큼 묻지 않으면 내린다
    pub park_after: Duration,
    /// 이만큼 고친 파일이 없으면 띄워 둔 읽개만 내린다(지도 · 색인은 그대로) — 놀 때 메모리. `Config::new` 의 0 은 안 내림(시험이 읽개를 붙들고 본다).
    /// 서버로 뜰 때(`from_env`)는 600초가 기본이다: 읽개가 놀 때 메모리의 83~92% 를 쥐어(큰 저장소 2.7GB → 0.4GB) 가볍게 두려는 쪽이 낫다고 보았다.
    /// 값은 쉰 뒤 첫 고침이 그 언어 읽개의 처음 읽기만큼 늦는 것(hcl +0.4초 · graphql-js +5.8초; 아주 큰 저장소는 재지 않아 확인 못 함) — 지도 · 색인은 그대로 답한다.
    /// `CODE_LANES_REST_SECS=0` 이면 안 내린다
    pub rest_after: Duration,
    /// 켜면 `rest_after` 는 윗선이고 읽개마다 다시 띄우는 값에 맞춰 더 일찍 내린다(`build::rest_wait`) — `from_env` 가 `CODE_LANES_REST_SECS` 가 없을 때 켠다
    pub rest_adaptive: bool,
    pub idle_exit: Duration,
    pub build_timeout: Duration,
    /// 올려 두는 프로젝트 수 — 넘으면 오래 안 쓴 것부터 내린다(등록은 막지 않는다)
    pub max_loaded: usize,
    /// 문(소켓 · 화면 포트)마다 받는 연결 윗선(빌림은 따로 16) — 화면 포트가 소켓 몫을 못 먹게 따로 센다
    pub max_conns: usize,
    /// 요청 머리를 다 받기까지의 윗선(읽기 한 번이 아니라 전체)
    pub head_timeout: Duration,
    pub max_files: usize,
    pub max_file_bytes: u64,
    /// 읽개 도구 자리(명령줄 인자 이름, 경로) — 없는 것은 스스로 찾는다
    pub tools: Vec<(String, PathBuf)>,
    /// 살림 줄기가 도는 사이
    pub tick: Duration,
    /// MCP 물음이 첫 지도를 기다리는 윗선
    pub ask_wait: Duration,
    /// 시험 통로 — graph.json 을 쓴 것을 처리하기 바로 앞에 프로젝트 id 로 부른다
    #[cfg(test)]
    pub on_wrote: Option<Hook>,
}

/// 화면 파일이 다 있는 폴더인가 — 무관한 `web/`(다른 앱)을 화면으로 잡지 않게 셋을 모두 본다
fn is_web(dir: &Path) -> bool {
    ["index.html", "app.js", "style.css"].iter().all(|f| dir.join(f).is_file())
}

/// 실행 파일 폴더의 `web/` → 그 부모의 `web/`(`bin/../web`). 더 위로는 오르지 않는다 — 파일시스템 맨 위의 `/web` 같은 무관한 폴더를 잡던 길을 닫는다.
fn find_web(exe: &Path) -> Option<PathBuf> {
    let beside = exe.parent()?;
    [Some(beside), beside.parent()].into_iter().flatten().map(|d| d.join("web")).find(|d| is_web(d))
}

impl Config {
    /// 이 사용자의 자리 — XDG 값은 절대 경로일 때만. web 폴더는 실행 파일 옆과 그 부모에서만 찾는다(못 찾으면 NO_WEB — --web 으로 준다).
    pub fn from_env() -> Result<Config, String> {
        let abs = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = abs("HOME").ok_or("HOME must be an absolute path")?;
        let config = abs("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join("code-lanes");
        let cache = abs("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")).join("code-lanes");
        let web = std::env::current_exe().ok().and_then(|exe| find_web(&exe));
        let mut cfg = Config::new(config, cache, home, registry::euid(), web.unwrap_or_else(|| NO_WEB.into()));
        cfg.runtime_dir = abs("XDG_RUNTIME_DIR");
        cfg.lang = Lang::from_env();
        // CODE_LANES_REST_SECS — 고침이 없는 지 이만큼(초) 되면 띄워 둔 읽개를 모두 내린다(0 = 안 내림). 없으면 적응형: 읽개마다 다시 띄우는 값에 맞춰
        // 일찍(값이 작으면 20초까지) 또는 오래(윗선 600초까지) 내린다
        cfg.rest_after = Duration::from_secs(DEFAULT_REST_SECS);
        cfg.rest_adaptive = true;
        if let Some(secs) = std::env::var("CODE_LANES_REST_SECS").ok().and_then(|v| v.trim().parse::<u64>().ok()) {
            cfg.rest_after = Duration::from_secs(secs);
            cfg.rest_adaptive = false;
        }
        Ok(cfg)
    }

    pub fn new(config_dir: PathBuf, cache_dir: PathBuf, home: PathBuf, euid: u32, web: PathBuf) -> Config {
        Config {
            lang: Lang::Ko,
            config_dir,
            cache_dir,
            runtime_dir: None,
            home,
            euid,
            port: 7391,
            web,
            park_after: Duration::from_secs(15 * 60),
            rest_after: Duration::ZERO,
            rest_adaptive: false,
            idle_exit: Duration::from_secs(30 * 60),
            build_timeout: Duration::from_secs(10 * 60),
            max_loaded: 8,
            max_conns: 64,
            head_timeout: Duration::from_secs(5),
            max_files: 100_000,
            max_file_bytes: 2 << 20,
            tools: Vec::new(),
            tick: Duration::from_secs(1),
            ask_wait: Duration::from_secs(8),
            #[cfg(test)]
            on_wrote: None,
        }
    }
}

/// 추적 사건의 경로는 등록부 뿌리로 가린다
impl trace::Roots for Registry {
    fn resolve(&self, path: &Path) -> Option<(String, String)> {
        Registry::resolve(self, path)
    }

    fn known(&self, id: &str) -> bool {
        self.get(id).is_some()
    }
}

/// 지금 도는 감시 줄기
struct Watcher {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// 한 프로젝트의 생애 자물쇠 안
#[derive(Default)]
struct Life {
    watcher: Option<Watcher>,
    /// 지금 감시가 본 손 파일 도장
    hand: Option<Stamp>,
}

/// (바뀐 때 ns, 크기)
type Stamp = (i64, u64);

pub struct Core {
    pub app: Arc<App>,
    pub registry: Arc<Registry>,
    pub cfg: Config,
    lives: Mutex<HashMap<String, Arc<Mutex<Life>>>>,
    /// 프로젝트 → 알릴 것(hand_rules_invalid …)
    warnings: Mutex<HashMap<String, String>>,
    /// 살림 줄기와 그 멈춤 깃발
    keeper: Mutex<Option<Watcher>>,
    /// 프로젝트 → 감시를 띄운 때(짓는 중 답의 elapsed_s)
    since: Mutex<HashMap<String, Instant>>,
    /// 남겨 둔 지도로 올렸고 아직 다시 읽기 전인 프로젝트 — MCP 답이 낡았다고 적는다
    unverified: Mutex<HashSet<String>>,
    /// 프로젝트 → 그 색인으로 만든 HTTP 길(원 번호는 그 색인에서만 맞는다). graph.json 을 새로 쓰면 버린다
    routes: Mutex<HashMap<String, Kept>>,
    /// 프로젝트 → 타입 엔진 답이 오기 전의 임시 지도 · 색인(두 빠르기). 물음 답에만 쓰고 화면 지도 · 규칙 파일 · 캐시에는 올리지 않는다
    provisional: Mutex<HashMap<String, Arc<Provisional>>>,
}

/// 문법 읽개의 임시 그래프로 만든 지도 · 색인 — 진짜 프로젝트의 것과 따로 쥔다(폴더도 `build::shadow_id`). 엔진 답이 오면 버린다.
struct Provisional {
    sid: String,
    maps: crate::maps::Maps,
    indexes: crate::index::Indexes,
    conf: Arc<Conf>,
}

/// (길을 만든 색인, 길)
type Kept = (std::sync::Weak<Index>, Arc<Routes>);

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Core {
    /// 등록부를 읽고 살림 줄기를 띄운다. 프로젝트는 activate 가 올린다.
    pub fn new(cfg: Config) -> Arc<Core> {
        let registry = Arc::new(Registry::load(&cfg.config_dir.join("projects.json"), registry::Env { home: cfg.home.clone(), euid: cfg.euid }));
        let app = Arc::new(App::for_daemon(cfg.cache_dir.clone(), cfg.web.clone(), registry.clone()));
        let core = Arc::new(Core { app, registry, cfg, lives: Default::default(), warnings: Default::default(), keeper: Default::default(), since: Default::default(), unverified: Default::default(), routes: Default::default(), provisional: Default::default() });
        let (weak, tick, stop) = (Arc::downgrade(&core), core.cfg.tick, Arc::new(AtomicBool::new(false)));
        let flag = stop.clone();
        let thread = std::thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                // 쉬는 동안에도 멈춤(stop)이 깨운다 — 끄는 쪽이 한 틱(1초)을 통째 기다리지 않게. 헛깨움은 살림을 일찍 한 번 돌 뿐이다
                std::thread::park_timeout(tick);
                if flag.load(Ordering::SeqCst) {
                    return;
                }
                let Some(core) = weak.upgrade() else { return };
                if !flag.load(Ordering::SeqCst) {
                    crate::survive(&tr("살림"), || core.tidy());
                }
            }
        });
        *hold(&core.keeper) = Some(Watcher { stop, thread });
        core
    }

    /// 살림 줄기와 감시 줄기를 모두 멈추고 기다린다(올라온 것은 내린다).
    pub fn shutdown(&self) {
        let keeper = hold(&self.keeper).take();
        stop(keeper);
        for p in self.registry.list() {
            park(self, &p);
        }
    }

    pub fn warning(&self, id: &str) -> Option<String> {
        hold(&self.warnings).get(id).cloned()
    }

    /// 감시를 띄운 뒤 지난 초
    fn elapsed(&self, id: &str) -> u64 {
        hold(&self.since).get(id).map_or(0, |t| t.elapsed().as_secs())
    }

    fn unverified(&self, id: &str) -> bool {
        hold(&self.unverified).contains(id)
    }

    /// 이 프로젝트의 임시 지도 · 색인(있을 때만)
    fn provisional(&self, id: &str) -> Option<Arc<Provisional>> {
        hold(&self.provisional).get(id).cloned()
    }

    /// 임시 지도 · 색인을 버리고 그 폴더를 지운다 — 엔진 답으로 갈아 끼웠거나, 멈췄거나 실패했을 때
    fn clear_provisional(&self, id: &str) {
        hold(&self.provisional).remove(id);
        let dir = self.cfg.cache_dir.join(build::shadow_id(id));
        if gate::valid_id(id) && dir.exists() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// 지금 짓는 프로젝트가 있는가 — 짓는 중이거나, 감시가 도는데 첫 지도가 아직인 것
    fn building(&self) -> bool {
        self.registry.list().iter().any(|p| {
            let state = hold(&p.state).clone();
            state == State::Building || (state == State::Queued && hold(&self.life(&p.id)).watcher.as_ref().is_some_and(|w| !w.thread.is_finished()))
        })
    }

    fn life(&self, id: &str) -> Arc<Mutex<Life>> {
        hold(&self.lives).entry(id.to_string()).or_default().clone()
    }

    /// 살림 한 번 — 안 쓰는 것 · 넘치는 것을 내리고, 손 규칙 파일이 바뀐 프로젝트의 감시를 새로 띄운다.
    fn tidy(self: &Arc<Self>) {
        crate::searchlist::sweep(SEARCH_LIST_IDLE, SEARCH_CACHE_IDLE);
        for p in self.registry.park_idle(registry::now(), self.cfg.park_after, self.cfg.max_loaded) {
            park(self, &p);
        }
        for p in self.registry.list() {
            let life = self.life(&p.id);
            let mut life = hold(&life);
            if current(self, &p) && life.watcher.is_some() && life.hand != hand_stamp(&p.root) {
                restart(self, &p, &mut life);
            }
        }
    }
}

/// 감시 줄기를 멈추고 끝나기를 기다린다. 멈추라면 도는 읽개가 죽으므로 곧 끝난다.
fn stop(watcher: Option<Watcher>) {
    if let Some(w) = watcher {
        w.stop.store(true, Ordering::SeqCst);
        w.thread.thread().unpark();
        let _ = w.thread.join(); // 감시 줄기의 panic 은 그 안에서 잡는다
    }
}

/// 등록부의 그 손잡이가 아직 그것인가 — 뺐거나 다시 더한 뒤의 낡은 손잡이로는 아무것도 하지 않는다
fn current(core: &Core, p: &Arc<Project>) -> bool {
    core.registry.get(&p.id).is_some_and(|now| Arc::ptr_eq(&now, p))
}

/// 올린다 — 캐시가 있으면 곧 Ready 이고 뒤에서 다시 읽는다. 감시가 이미 돌면 그대로 둔다.
/// 실패해 감시가 끝난 것은 RETRY 초가 지난 뒤의 물음에서 다시 한다.
pub fn activate(core: &Arc<Core>, p: &Arc<Project>) {
    let life = core.life(&p.id);
    let mut life = hold(&life);
    if !current(core, p) {
        return;
    }
    core.registry.touch(p, registry::now());
    if life.watcher.as_ref().is_some_and(|w| !w.thread.is_finished()) {
        return;
    }
    if matches!(*hold(&p.state), State::Failed { at, .. } if registry::now() < at + RETRY) {
        return;
    }
    restart(core, p, &mut life);
}

/// 내린다 — 감시를 멈추고 기다린 뒤 지도 · 색인 · 규칙 기억을 버린다. 캐시 파일은 남는다.
pub fn park(core: &Core, p: &Arc<Project>) {
    let life = core.life(&p.id);
    let mut life = hold(&life);
    if !current(core, p) {
        return;
    }
    stop(life.watcher.take());
    core.app.drop_project(&p.id);
    hold(&core.routes).remove(&p.id);
    crate::searchlist::forget(&p.root);
    *hold(&p.state) = State::Parked;
    // 내린 프로젝트의 힙을 운영체제에 돌려준다 — 안 돌려주면 올라 있던 때의 쪽이 놀기만 하는 서버에 남는다
    build::trim_heap();
}

/// 뺀다 — 내리고, 등록부에서 지우고, 캐시 폴더를 지운다. 없는 id 면 false.
pub fn remove(core: &Core, id: &str) -> bool {
    let life = core.life(id);
    let mut life = hold(&life);
    let Some(p) = core.registry.get(id) else { return false };
    stop(life.watcher.take());
    core.app.drop_project(id);
    core.registry.remove(id);
    *hold(&p.state) = State::Parked;
    hold(&core.warnings).remove(id);
    hold(&core.unverified).remove(id);
    hold(&core.routes).remove(id);
    crate::searchlist::forget(&p.root);
    // 캐시 뿌리 바로 아래의 올바른 id 폴더만 지운다
    if gate::valid_id(id) {
        match std::fs::remove_dir_all(core.cfg.cache_dir.join(id)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => eprintln!("{}", trf("code-lanesd: {} 캐시를 못 지움: {}", &[&id, &e])),
            _ => {}
        }
    }
    true
}

/// Ready 나 Failed 가 될 때까지(길어야 limit) 기다려 그때의 상태. 없는 id 는 Failed unknown_project.
pub fn wait_ready(core: &Core, id: &str, limit: Duration) -> State {
    let end = Instant::now() + limit;
    loop {
        let Some(p) = core.registry.get(id) else { return State::Failed { why: "unknown_project".into(), at: registry::now() } };
        let state = hold(&p.state).clone();
        if matches!(state, State::Ready | State::Failed { .. }) || Instant::now() >= end {
            return state;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 물음이 기다리는 쪽 — wait_ready 처럼 Ready · Failed 까지 기다리되, 타입 엔진을 기다리는 동안의 임시 지도 · 색인이 올라오면 거기서 돌려준다(두 빠르기)
pub fn wait_answerable(core: &Core, id: &str, limit: Duration) -> State {
    let end = Instant::now() + limit;
    loop {
        let Some(p) = core.registry.get(id) else { return State::Failed { why: "unknown_project".into(), at: registry::now() } };
        let state = hold(&p.state).clone();
        if matches!(state, State::Ready | State::Failed { .. }) || core.provisional(id).is_some() || Instant::now() >= end {
            return state;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 남겨 둔 지도를 올린 뒤의 다시 읽기가 끝나기를 기다린다. false = limit 안에 못 끝났거나 짓기가 실패했다
pub fn reread(core: &Core, p: &Project, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    while core.unverified(&p.id) {
        if Instant::now() >= end || matches!(*hold(&p.state), State::Failed { .. }) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// 규칙을 고르고(캐시가 있으면 바로 올림) 새 감시 줄기를 띄운다. 앞 감시가 있으면 먼저 멈추고 기다린다.
fn restart(core: &Arc<Core>, p: &Arc<Project>, life: &mut Life) {
    stop(life.watcher.take());
    hold(&core.since).insert(p.id.clone(), Instant::now());
    life.hand = hand_stamp(&p.root); // 읽기 전에 — 읽는 사이에 바뀌면 다음 살림이 다시 본다
    let choice = choose(&p.root, &core.cfg.cache_dir.join(&p.id), &p.id);
    match choice.warning {
        Some(w) => {
            eprintln!("code-lanesd: {}: {w}", p.id);
            hold(&core.warnings).insert(p.id.clone(), w);
        }
        None => {
            hold(&core.warnings).remove(&p.id);
        }
    }
    let published = choice.publish.is_some_and(|conf| core.app.put_project(&p.id, conf).map_err(|e| eprintln!("{}", trf("code-lanesd: {}: 남겨 둔 규칙을 못 올림: {}", &[&p.id, &e]))).is_ok());
    if published {
        hold(&core.unverified).insert(p.id.clone());
    } else {
        hold(&core.unverified).remove(&p.id);
    }
    {
        let mut state = hold(&p.state);
        if published {
            *state = State::Ready;
        } else if *state != State::Ready {
            *state = State::Queued;
        }
    }
    let flag = Arc::new(AtomicBool::new(false));
    *hold(&p.stop) = flag.clone();
    // 못 올렸으면 자동 초안은 다시 그려야 한다
    let watch = Watch { hand: choice.hand, drafted: choice.drafted.filter(|_| published) };
    let (core, p, halt) = (core.clone(), p.clone(), flag.clone());
    life.watcher = Some(Watcher { stop: flag, thread: std::thread::spawn(move || watch.run(&core, &p, &halt)) });
}

/// 지금 쓸 규칙
#[derive(Default)]
struct Choice {
    /// 손 규칙(감시에 넘긴다)
    hand: Option<Value>,
    /// 캐시가 있어 바로 올릴 규칙
    publish: Option<Value>,
    /// publish 가 자동 초안이면 그때의 폴더 목록 해시(같으면 다시 안 그린다)
    drafted: Option<String>,
    warning: Option<String>,
}

/// 자동 초안 규칙의 판 — draft.rs 가 원 · 단계를 정하는 법이나 그때 보는 선이 달라지면 올린다. 옛 판이 남긴 초안은 쓰면서 다시 그린다
/// (3 = 늦게 불러오는 화면으로 가는 선이 생겼다 — 그 선 없이 정한 단계를 그대로 두면 화면이 라우터 앞에 남는다.
/// 4 = 어느 tsconfig 에도 안 든 .js · .ts 의 선이 생겼다 — 그 파일들은 앞 초안에 선 없는 원으로 놓여 있다)
const DRAFT: u64 = 4;

/// 남긴 규칙이 이 판의 자동 초안이면 그때의 폴더 목록 해시
fn drafted_at(kept: &Value) -> Option<String> {
    (kept["source"] == "auto" && kept["draft"] == DRAFT).then(|| kept["dirs"].as_str().map(String::from)).flatten()
}

/// 차례: 손 파일 → 직전 좋은 것(rules.json) → 자동 초안. 손 파일이 없어졌으면 남은 손 규칙은 쓰지 않는다.
fn choose(root: &Path, cache: &Path, id: &str) -> Choice {
    let graph = cache.join("graph-out").join("graph.json").is_file();
    let kept: Option<Value> = std::fs::read(cache.join(RULES)).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).filter(|k: &Value| loads(id, &k["rules"]));
    match read_hand(root, id) {
        Some(Ok(hand)) => Choice { publish: graph.then(|| hand.clone()), hand: Some(hand), ..Choice::default() },
        Some(Err(why)) => {
            let warning = Some(format!("hand_rules_invalid: {why}"));
            let Some(mut k) = kept else { return Choice { warning, ..Choice::default() } };
            let rules = k["rules"].take();
            Choice {
                hand: (k["source"] == "hand").then(|| rules.clone()),
                drafted: drafted_at(&k),
                publish: graph.then_some(rules),
                warning,
            }
        }
        None => match kept.filter(|k| graph && k["source"] == "auto") {
            Some(mut k) => Choice { drafted: drafted_at(&k), publish: Some(k["rules"].take()), ..Choice::default() },
            None => Choice::default(),
        },
    }
}

/// 빈 규칙은 올리지 않는다 — flow.stages · flow.rules 가 비지 않은 배열이고 Conf 가 읽어야 한다
fn loads(id: &str, conf: &Value) -> bool {
    let has = |k: &str| conf["flow"][k].as_array().is_some_and(|a| !a.is_empty());
    // 시험 · 받은 것만 있는 저장소는 원 규칙 없이 aside 만 있다
    has("stages") && (has("rules") || has("aside")) && Conf::load(&json!({ id: conf }), id).is_ok()
}

fn hand_stamp(root: &Path) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let path = root.join(HAND_FILE);
    let m = std::fs::metadata(&path).or_else(|_| std::fs::symlink_metadata(&path)).ok()?;
    Some((m.mtime() * 1_000_000_000 + m.mtime_nsec(), m.size()))
}

/// 손 규칙 — 파일이 없으면 None. 뿌리 밖 링크 · 보통 파일이 아님 · 2MiB 넘음 · 모양이 틀림 · 빈 규칙은 Err.
fn read_hand(root: &Path, id: &str) -> Option<Result<Value, String>> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    if std::fs::symlink_metadata(root.join(HAND_FILE)).is_err_and(|e| matches!(e.kind(), NotFound | NotADirectory)) {
        return None;
    }
    Some(load_hand(root, id))
}

/// 손 규칙을 지금 파일에서 — `code-lanes map check` 가 감시의 반영을 기다리지 않고 바로 본다. 파일이 없으면 None
pub(crate) fn hand_now(p: &Project) -> Option<Result<Value, String>> {
    read_hand(&p.root, &p.id)
}

fn arr_empty(v: &Value) -> bool {
    v.as_array().is_none_or(Vec::is_empty)
}

fn load_hand(root: &Path, id: &str) -> Result<Value, String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    let io = |e: std::io::Error| format!("{HAND_FILE}: {e}");
    let rel = gate::safe_rel(root, HAND_FILE).map_err(|why| format!("{HAND_FILE} is not inside the project ({why:?})"))?;
    let path = root.join(rel);
    if !std::fs::metadata(&path).map_err(io)?.is_file() {
        return Err(format!("{HAND_FILE} is not a regular file"));
    }
    // O_NONBLOCK: 그 사이 FIFO 로 바뀌어도 멈추지 않게
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&path).map_err(io)?;
    let mut raw = Vec::new();
    file.take(gate::HAND_MAX as u64 + 1).read_to_end(&mut raw).map_err(io)?;
    let mut conf = gate::hand_rules(root, &raw)?;
    let mut lost = crate::handmap::misshapen(&conf["flow"]);
    lost.extend(crate::runtime::misshapen(&conf["runtime"]));
    if !lost.is_empty() {
        return Err(format!("{HAND_FILE}: {}", lost.join("; ")));
    }
    // 빈 규칙은 안 적은 칸을 채우기 앞에 거른다 — 채운 뒤에는 흐름 밖 원만 있는 지도로 통해, 멀쩡한 앞 지도를 덮는다
    if arr_empty(&conf["flow"]["rules"]) {
        return Err(format!("{HAND_FILE}: flow.stages and flow.rules must be non-empty and valid"));
    }
    crate::handmap::fill(&mut conf["flow"]);
    crate::runtime::fill(&mut conf);
    conf["show_index_notes"] = json!(true);
    if !loads(id, &conf) {
        return Err(format!("{HAND_FILE}: flow.stages and flow.rules must be non-empty and valid"));
    }
    Ok(conf)
}

/// 감시 줄기의 몫
struct Watch {
    /// 손 규칙(있으면) — watch_until 이 지도를 미리 만들고, graph.json 을 쓸 때 올린다
    hand: Option<Value>,
    /// 올린 자동 초안의 폴더 목록 해시 — 다르면 다시 그린다
    drafted: Option<String>,
}

/// 다시 짓는 차례의 graph.json 을 쓰는 동안 지도 · 색인을 메모리의 그래프로 함께 만든다(build::Ahead).
/// 규칙은 지금 올라간 것(Maps · Indexes 가 쥔 것)을 쓰므로, 아직 없으면(처음 짓는 저장소의 자동 초안) 아무것도 안 하고 쓰고 난 뒤 서버가 만든다.
struct Early {
    app: Arc<App>,
    id: String,
    dir: PathBuf,
}

/// 미리 만든 것 — 도장이 정해지면 기억에 올리고(stamped), 이름을 바꾼 뒤 캐시 파일에 쓴다(renamed)
struct Aheaded {
    app: Arc<App>,
    id: String,
    dir: PathBuf,
    map: Option<(Arc<(Value, String)>, crate::maps::Loaded)>,
    index: Option<(Arc<Value>, Index, Value)>,
    /// 기억에 올린 것(캐시 파일에 쓸 것)
    kept_map: Option<Arc<crate::maps::Loaded>>,
    kept_index: Option<Value>,
    /// 밀려난 앞 지도 · 색인 — 이름을 바꾼 뒤에 버린다(큰 나무를 버리는 수 ms 가 보이는 시간에 얹히지 않게)
    retired: (Option<Arc<crate::maps::Loaded>>, Option<Arc<Index>>),
}

impl build::Ahead for Early {
    fn prepare(&self, graph: build::Doc<'_>, with_map: bool, memo: Option<&mut crate::links::Memo>) -> Option<Box<dyn build::Prepared>> {
        let conf = self.app.indexes.rule_now(&self.id)?;
        let rule = if with_map { self.app.maps.rule_now(&self.id) } else { None };
        // 지도와 색인은 서로 기다리지 않게 나란히 — 둘 다 graph.json 을 쓰는 동안 돈다
        let (map, index) = std::thread::scope(|s| {
            let map = rule.map(|rule| {
                s.spawn(move || {
                    let payload = match graph {
                        build::Doc::Value(g) => crate::mapbuild::build_ahead(&self.dir, &self.id, &rule.0, g, memo),
                        build::Doc::Text(t) => crate::mapbuild::build_ahead_text(&self.dir, &self.id, &rule.0, t, memo),
                    }
                    .ok()?;
                    build::lap("map:built");
                    let loaded = crate::maps::loaded_ahead(payload);
                    build::lap("map:loaded");
                    Some((rule, loaded))
                })
            });
            let index = s.spawn(|| {
                let data = match graph {
                    build::Doc::Value(g) => crate::xref::build_index_from(&self.dir, &self.id, &conf, g, ""),
                    build::Doc::Text(t) => crate::xref::build_index_text(&self.dir, &self.id, &conf, t, ""),
                }
                .ok()?;
                build::lap("index:json");
                let ahead = Index::ahead(&data);
                build::lap("index:decoded");
                Some((conf.clone(), ahead, data))
            });
            (map.and_then(|h| h.join().ok().flatten()), index.join().ok().flatten())
        });
        if map.is_none() && index.is_none() {
            return None;
        }
        build::lap("ahead");
        Some(Box::new(Aheaded { app: self.app.clone(), id: self.id.clone(), dir: self.dir.clone(), map, index, kept_map: None, kept_index: None, retired: (None, None) }))
    }
}

impl build::Prepared for Aheaded {
    fn stamped(&mut self, tmp: &Path) {
        let Ok(meta) = std::fs::metadata(tmp) else { return };
        if let Some((rule, loaded)) = self.map.take() {
            if let Some(stamp) = crate::mapbuild::ahead_stamp(tmp, &self.dir, &self.id, &rule.0) {
                let (kept, old) = self.app.maps.put_ahead(&self.id, loaded, stamp);
                (self.kept_map, self.retired.0) = (Some(kept), old);
            }
        }
        if let Some((conf, mut index, mut data)) = self.index.take() {
            let key = crate::index::key_of(&conf, &meta);
            data["key"] = json!(key);
            index.set_key(key);
            self.retired.1 = self.app.indexes.put_ahead(&self.id, index);
            self.kept_index = Some(data);
        }
    }

    fn renamed(self: Box<Self>) {
        build::lap("renamed");
        // 지도 캐시와 색인 캐시는 서로 닿지 않아 나란히 쓴다(글로 바꾸는 시간이 겹친다)
        let put = |cache: PathBuf, data: &Value| {
            if let Err(why) = crate::maps::write_atomic(&cache, data) {
                eprintln!("{}", trf("code-lanesd: {} 쓰기 실패: {}", &[&cache.display(), &why]));
            }
        };
        std::thread::scope(|s| {
            let index = self.kept_index.as_ref().map(|data| s.spawn(|| put(self.app.indexes.cache_file(&self.id), data)));
            if let Some(loaded) = &self.kept_map {
                put(self.app.maps.cache_file(&self.id), &loaded.payload);
            }
            if let Some(index) = index {
                let _ = index.join();
            }
        });
        drop(self.retired);
    }
}

/// 쓰고 난 뒤의 일(규칙 올리기 · 자동 초안 · 지도 · 색인 · 알림)을 하는 쪽 — 감시 줄기와 따로 도는 일꾼 하나가 쥔다.
/// 그래서 그 일이 길어도(처음 짓고 난 뒤의 자동 초안 · 색인) 그 사이에 한 다음 고침을 감시 줄기가 바로 알아챈다.
/// 쓴 뒤 상주 메모리가 이만큼(MB) 이상일 때만 놓인 힙을 운영체제에 돌려준다
const TRIM_FROM_MB: u64 = 1024;

struct Afterward {
    hand: Option<Value>,
    drafted: Option<String>,
    /// 처음 쓴 graph.json 의 뒷일을 아직 안 했다 — 그때만 일(규칙 올리기 · 지도 · 색인)마다 놓인 힙을 운영체제에 돌려준다(build::trim_heap)
    first: bool,
}

impl Watch {
    fn run(self, core: &Arc<Core>, p: &Project, halt: &AtomicBool) {
        // 이 줄기와 그 아래(짓기 줄기 · 뒷일 일꾼 · 읽개 자식)는 물음을 받는 줄기보다 낮게 돈다 — 다른 서비스가 CPU · 디스크를 원하면 양보한다
        crate::lowprio::this_thread();
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let cfg = &core.cfg;
            let mut o = build::Opts::for_project(&p.id, &p.root, &cfg.cache_dir, self.hand.clone()).limits(cfg.max_files, cfg.max_file_bytes).timeout(cfg.build_timeout).rest(cfg.rest_after).rest_adaptive(cfg.rest_adaptive).poke(p.poke.clone());
            for (flag, path) in &cfg.tools {
                o = o.tool(flag, path.clone());
            }
            o.lock = Some(core.app.maps.build_lock(&p.id));
            let o = o.ahead(Arc::new(Early { app: core.app.clone(), id: p.id.clone(), dir: cfg.cache_dir.clone() }));
            let prov_hand = self.hand.clone();
            // 첫 graph.json 이 써졌다 — 그 뒤에 도착하는 임시 지도는 버린다
            let finished = AtomicBool::new(false);
            let Watch { hand, drafted } = self;
            let mut later = Afterward { hand, drafted, first: true };
            std::thread::scope(|scope| {
                // 쓰기가 끝났다는 알림은 일꾼에게 넘긴다 — 밀리면 마지막 것만(앞 것으로 한 일은 마지막 것이 다시 덮는다).
                // tell 은 이 닫힘 안에서 죽는다 — 감시 줄기가 panic 으로 나가도 일꾼이 끝난다.
                let (tell, wait) = std::sync::mpsc::channel::<String>();
                let worker = scope.spawn(move || {
                    while let Ok(mut dirs) = wait.recv() {
                        while let Ok(newer) = wait.try_recv() {
                            dirs = newer;
                        }
                        let one = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| later.wrote(core, p, halt, &dirs)));
                        let why = match one {
                            Ok(Ok(())) => continue,
                            Ok(Err(e)) => e,
                            Err(panic) => format!("panic: {}", panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default()),
                        };
                        fail(p, why);
                    }
                });
                let mut dirs = String::new();
                let (finished, prov_hand) = (&finished, &prov_hand);
                let end = build::watch_until(&o, halt, &mut |said| match said {
                    Said::Folders(d) => dirs = d,
                    Said::Wrote => {
                        finished.store(true, Ordering::SeqCst);
                        let _ = tell.send(dirs.clone());
                    }
                    // 두 빠르기 — 임시 지도 · 색인은 따로 줄기에서 만든다(진짜 뒷일 일꾼을 막지 않는다)
                    Said::Provisional => {
                        scope.spawn(move || {
                            let one = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Self::provisional(core, p, halt, finished, prov_hand.clone())));
                            if one.is_err() {
                                core.clear_provisional(&p.id);
                            }
                        });
                    }
                    other => Self::hear(p, other),
                });
                drop(tell); // 일꾼은 밀린 일을 마치고 끝난다
                let _ = worker.join();
                end
            })
        }));
        core.clear_provisional(&p.id);
        let why = match done {
            Ok(Ok(())) => return,
            Ok(Err(e)) => e,
            Err(panic) => format!("panic: {}", panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default()),
        };
        if !halt.load(Ordering::SeqCst) {
            fail(p, why);
        }
    }

    /// 감시 줄기가 바로 듣는 알림 — 상태와 로그만(규칙 · 지도 · 색인은 Afterward)
    fn hear(p: &Project, said: Said) {
        match said {
            Said::Building => {
                let mut state = hold(&p.state);
                if matches!(*state, State::Queued | State::Failed { .. }) {
                    *state = State::Building;
                }
            }
            Said::Out(line) | Said::Log(line) => eprintln!("code-lanesd: {}: {line}", p.id),
            Said::Folders(_) | Said::Wrote | Said::Waiting | Said::Provisional => {}
        }
    }

    /// 두 빠르기 — 문법 읽개의 임시 그래프(shadow_id 폴더)로 임시 규칙 · 지도 · 색인을 만들어 물음 답에만 올린다.
    /// 진짜 프로젝트의 규칙(put_project) · rules.json · 지도 · 색인 캐시 · 화면 알림은 건드리지 않는다 — 그래서 지도 화면은 엔진 답이 올 때까지 "짓는 중" 그대로다.
    /// 짓기 자리(BUILD_SLOT)는 안 잡는다: 엔진이 그 자리를 쥐고 읽는 동안이 바로 이 줄기가 돌 때다(초안 · 지도 한 번이라 가볍다).
    fn provisional(core: &Core, p: &Project, halt: &AtomicBool, finished: &AtomicBool, hand: Option<Value>) {
        crate::lowprio::this_thread();
        let alive = || !halt.load(Ordering::SeqCst) && !finished.load(Ordering::SeqCst);
        // 남겨 둔 지도로 이미 답하는 프로젝트(Ready)는 임시 답이 필요 없다
        if !alive() || !matches!(*hold(&p.state), State::Queued | State::Building) {
            return;
        }
        let sid = build::shadow_id(&p.id);
        let conf = match hand {
            Some(conf) => conf,
            None => match draft::auto_rules(&core.cfg.cache_dir, &sid) {
                Ok(mut all) => {
                    let mut conf = all[&sid].take();
                    conf["show_index_notes"] = json!(true);
                    conf
                }
                Err(_) => return core.clear_provisional(&p.id),
            },
        };
        let Ok(loaded) = Conf::load(&json!({ &sid: conf.clone() }), &sid) else { return core.clear_provisional(&p.id) };
        let (maps, indexes) = (crate::maps::Maps::new(core.cfg.cache_dir.clone(), json!({})), crate::index::Indexes::new(core.cfg.cache_dir.clone(), json!({})));
        maps.put_rules(&sid, conf.clone());
        indexes.put_rules(&sid, conf);
        // 첫 물음이 기다리지 않게 미리 만든다
        if !alive() || maps.get(&sid).is_none() || indexes.get(&sid).is_none() {
            return core.clear_provisional(&p.id);
        }
        let view = Arc::new(Provisional { sid, maps, indexes, conf: Arc::new(loaded) });
        let mut kept = hold(&core.provisional);
        if alive() {
            kept.insert(p.id.clone(), view);
        }
        drop(kept);
        if !alive() {
            core.clear_provisional(&p.id);
        }
        build::phase("provisional-served");
    }
}

impl Afterward {
    /// graph.json 을 새로 썼다 — 필요하면 규칙을 올리고, 지도를 만들어 화면에 알린다. dirs = 그때의 코드 폴더 목록 해시.
    fn wrote(&mut self, core: &Core, p: &Project, halt: &AtomicBool, dirs: &str) -> Result<(), String> {
        #[cfg(test)]
        if let Some(hook) = &core.cfg.on_wrote {
            hook(&p.id);
        }
        match &self.hand {
            Some(conf) => self.publish(core, p, halt, "hand", conf.clone(), dirs)?,
            // 폴더 목록이 달라졌거나, 원으로 꺼내 둔 파일이 없어졌으면(이름 바꾸기 · 지우기) 다시 그린다
            None if self.drafted.as_deref() != Some(dirs) || core.app.maps.rule_now(&p.id).is_some_and(|rule| draft::file_circles(&rule.0).any(|f| !p.root.join(f).is_file())) => {
                // 초안은 지도를 두 번 만들어 보므로 짓기 자리에서 한다
                let Some(turn) = build::wait_slot(halt, &mut || {}) else { return Ok(()) };
                let mut all = draft::auto_rules(&core.cfg.cache_dir, &p.id)?;
                drop(turn);
                let mut conf = all[&p.id].take();
                conf["show_index_notes"] = json!(true);
                if !loads(&p.id, &conf) {
                    return Err("no_code".into());
                }
                self.publish(core, p, halt, "auto", conf, dirs)?;
                self.drafted = Some(dirs.to_string());
            }
            None => {}
        }
        build::phase("drafted");
        let first = std::mem::replace(&mut self.first, false);
        if first {
            build::trim_heap();
        }
        if halt.load(Ordering::SeqCst) {
            return Ok(());
        }
        core.app.maps.get(&p.id).ok_or("map_failed")?;
        if first {
            build::trim_heap();
        }
        build::phase("mapped");
        build::lap("mapped");
        hold(&core.routes).remove(&p.id);
        // 색인도 미리 만든다 — 첫 물음이 그 시간을 기다리지 않게. 못 만들면 get 이 알리고 지도는 그대로 답한다
        let _ = core.app.indexes.get(&p.id);
        if first {
            build::trim_heap();
        }
        build::lap("indexed");
        build::phase("indexed");
        *core.app.trace.lock().ver.entry(p.id.clone()).or_default() += 1;
        core.app.trace.cond.notify_all();
        hold(&core.unverified).remove(&p.id);
        *hold(&p.state) = State::Ready;
        // 엔진 답으로 지은 진짜 지도 · 색인이 올라갔다 — 임시 지도 · 색인을 버린다(두 빠르기). 물음은 이 줄 앞뒤로 끊김 없이 이어진다
        core.clear_provisional(&p.id);
        // 쓰는 동안 미리 만든 지도 · 색인은 get 이 만들지 않아(built 가 아니다) 놓인 힙을 돌려주는 곳이 없다 — 고침이 이어지면 쓰는 실들의 구역에 놓인 값이
        // 쌓여 상주 메모리가 고침마다 는다. 보이게 한 알림 뒤라 보이는 시간에 얹히지 않는다.
        // 힙이 작으면(작은 · 중간 저장소) 돌려줘 봐야 얻는 것이 없고, 돌려준 쪽을 다음 고침이 다시 받느라 그 고침의 모음 · 지도 · 색인이 느려진다.
        if !first && build::resident_mb() >= TRIM_FROM_MB {
            build::trim_heap();
            build::lap("trimmed");
        }
        Ok(())
    }

    /// 규칙을 올리고 rules.json 에 남긴다. 멈추라고 했으면 아무것도 하지 않는다.
    fn publish(&self, core: &Core, p: &Project, halt: &AtomicBool, source: &str, conf: Value, dirs: &str) -> Result<(), String> {
        if halt.load(Ordering::SeqCst) {
            return Ok(());
        }
        core.app.put_project(&p.id, conf.clone())?;
        let file = core.cfg.cache_dir.join(&p.id).join(RULES);
        let kept = json!({"source": source, "draft": DRAFT, "dirs": dirs, "rules": conf}).to_string();
        gate::write_private(&file, kept.as_bytes()).map_err(|e| format!("{}: {e}", file.display()))
    }
}

/// 이 프로젝트만 실패로 — 앞에 올린 지도가 있으면 그대로 답한다
fn fail(p: &Project, why: String) {
    eprintln!("code-lanesd: {}: {why}", p.id);
    *hold(&p.state) = State::Failed { why, at: registry::now() };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::testkit::{fake_tool, git_ok, temp};
    use crate::http::{Request, Response};
    use serde_json::{json, Value};
    use std::path::Path;
    use std::sync::atomic::Ordering;
    use std::sync::{Mutex, MutexGuard};
    use std::time::Instant;

    /// 문법 읽개 흉내 — a/x.rb 가 b/y.rb 를 부른다는 선 하나를 낸다(띄워 두기 serve 와 한 번 돌리기 sites 둘 다).
    pub(super) const READER: &str = r#"#!/bin/sh
cmd=$1
while [ $# -gt 0 ]; do [ "$1" = --out ] && out=$2; shift; done
put() { printf 'a/x.rb\t1\tb/y.rb\tf\tcall\n' > "$out"; }
case $cmd in
defs) : > "$out" ;;
sites) put ;;
serve) put; echo 'ready 0'; while read -r line; do put; echo 'done 0'; done ;;
esac
"#;
    /// 끝나지 않는 읽개
    pub(super) const SLEEPER: &str = "#!/bin/sh\n[ \"$1\" = defs ] && exit 0\nsleep 30\n";

    pub(super) const LIMIT: Duration = Duration::from_secs(60);

    /// 시험 하나의 자리. 전역 저장소 목록을 바꾸므로 REPO_TEST 를 쥐고, 끝나면(단언이 깨져도) 만든 Core 를 모두 멈춘다.
    pub(super) struct Bench {
        pub(super) dir: PathBuf,
        cores: Vec<Arc<Core>>,
        _turn: MutexGuard<'static, ()>,
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            for c in &self.cores {
                c.shutdown();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// 화면 폴더(web/)는 실행 파일 옆과 그 부모에서만, 세 파일이 다 있을 때만 쓴다
    #[test]
    fn web_folder_is_searched_beside_and_one_up_only() {
        let d = temp("find-web");
        let put = |dir: &Path, names: &[&str]| {
            std::fs::create_dir_all(dir).unwrap();
            for n in names {
                std::fs::write(dir.join(n), "x").unwrap();
            }
        };
        const ALL: [&str; 3] = ["index.html", "app.js", "style.css"];
        let exe = d.join("pack/bin/code-lanesd");
        put(&d.join("pack/bin"), &[]);
        // 더 위의 web/ 은 완전해도 무시한다(맨 위의 /web 같은 무관한 앱)
        put(&d.join("web"), &ALL);
        put(&d.join("pack/web-not"), &ALL);
        assert_eq!(find_web(&exe), None);
        // index.html 만 있는 폴더는 화면이 아니다
        put(&d.join("pack/web"), &["index.html"]);
        assert_eq!(find_web(&exe), None);
        put(&d.join("pack/web"), &ALL);
        assert_eq!(find_web(&exe), Some(d.join("pack/web")));
        // 실행 파일 바로 옆이 먼저
        put(&d.join("pack/bin/web"), &ALL);
        assert_eq!(find_web(&exe), Some(d.join("pack/bin/web")));
        // 납작한 배치(실행 파일과 web/ 이 한 폴더)
        assert_eq!(find_web(&d.join("pack/code-lanesd")), Some(d.join("pack/web")));
        assert_eq!(find_web(Path::new("/")), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    impl Bench {
        pub(super) fn new(name: &str) -> Bench {
            let turn = crate::tests::REPO_TEST.lock().unwrap_or_else(|e| e.into_inner());
            let dir = temp(&format!("daemon-{name}"));
            std::fs::create_dir_all(dir.join("web")).unwrap();
            std::fs::create_dir_all(dir.join("home")).unwrap();
            Bench { dir, cores: Vec::new(), _turn: turn }
        }

        /// a/x.rb → b/y.rb 를 가진 git 저장소
        pub(super) fn repo(&self, name: &str) -> PathBuf {
            let root = self.dir.join(name);
            for f in ["a/x.rb", "b/y.rb"] {
                std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
                std::fs::write(root.join(f), "def f\nend\n").unwrap();
            }
            git_ok(&root, &["init", "-q"]);
            git_ok(&root, &["add", "a/x.rb", "b/y.rb"]);
            git_ok(&root, &["commit", "-qm", "c"]);
            root
        }

        pub(super) fn config(&self, reader: &str) -> Config {
            let tool = self.dir.join(format!("tsread-{}", reader.len()));
            fake_tool(&tool, reader);
            let d = &self.dir;
            let mut cfg = Config::new(d.join("config"), d.join("cache"), d.join("home"), registry::euid(), d.join("web"));
            cfg.tools = vec![("--tsread".into(), tool)];
            cfg.tick = Duration::from_millis(50);
            cfg.port = 0; // 시험은 늘 빈 포트 — 기본 7391 을 잡지 않게
            cfg
        }

        fn core(&mut self, cfg: Config) -> Arc<Core> {
            let core = Core::new(cfg);
            self.cores.push(core.clone());
            core
        }
    }

    fn up(core: &Arc<Core>, root: &Path) -> Arc<Project> {
        let p = core.registry.ensure(root).expect("등록");
        activate(core, &p);
        p
    }

    fn ready(core: &Arc<Core>, root: &Path) -> Arc<Project> {
        let p = up(core, root);
        assert_eq!(wait_ready(core, &p.id, LIMIT), State::Ready);
        p
    }

    fn ask(core: &Core, path: &str, id: &str) -> Response {
        core.app.handle(&Request::inner(path, &[("repo", id.to_string())]))
    }

    fn map(core: &Core, id: &str) -> Value {
        let got = ask(core, "/api/map", id);
        assert_eq!(got.status, 200, "{}", String::from_utf8_lossy(&got.body));
        serde_json::from_slice(&got.body).unwrap()
    }

    fn circles(map: &Value) -> Vec<String> {
        let mut ids: Vec<String> = map["flow"]["nodes"].as_array().into_iter().flatten().filter_map(|n| n["id"].as_str().map(String::from)).collect();
        ids.sort();
        ids
    }

    pub(super) fn until(what: &str, ok: impl Fn() -> bool) {
        let t0 = Instant::now();
        while !ok() {
            assert!(t0.elapsed() < LIMIT, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn state(p: &Project) -> State {
        p.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn hand(root: &Path, text: &str) {
        std::fs::create_dir_all(root.join(".code-lanes")).unwrap();
        std::fs::write(root.join(HAND_FILE), text).unwrap();
    }

    /// 자동 초안의 원(flow:<단계>:<폴더>) — a 가 b 를 부르므로 a 가 앞 단계
    const AUTO: [&str; 2] = ["flow:s1:a", "flow:s2:b"];
    /// 손 규칙 ONE 의 원 하나
    const HAND: [&str; 1] = ["flow:s:all"];
    const ONE: &str = r#"{"flow":{"stages":[{"id":"s","label":"S"}],"rules":[{"match":"*/","stage":"s","node":"all","label":"all"}]}}"#;

    #[test]
    fn first_build_publishes_auto_flow() {
        let mut bench = Bench::new("first");
        let root = bench.repo("r");
        let core = bench.core(bench.config(READER));
        let p = ready(&core, &root);
        let m = map(&core, &p.id);
        assert_eq!(circles(&m), AUTO);
        let edges = m["flow"]["edges"].as_array().unwrap();
        assert!(edges.iter().any(|e| e["source"] == AUTO[0] && e["target"] == AUTO[1]), "{edges:?}");
        let kept: Value = serde_json::from_slice(&std::fs::read(bench.dir.join("cache").join(&p.id).join("rules.json")).unwrap()).unwrap();
        assert_eq!(kept["source"], "auto");
        assert!(bench.dir.join("cache").join(&p.id).join("code-map-index.rs.json").is_file(), "색인을 미리 만든다");
        assert!(core.app.trace.lock().ver[&p.id] >= 1, "처음에도 화면에 알린다");
    }

    /// 끌 때 살림 줄기가 한 틱을 통째 쉬고 나서야 멈추면 `mcp --warm` 같은 한 번 쓰고 끄는 길마다 틱(기본 1초)만큼 꼬리가 붙는다.
    /// 틱이 길어도 shutdown 은 줄기를 깨워 곧 돌아와야 한다
    #[test]
    fn shutdown_does_not_wait_out_a_keeper_tick() {
        let mut bench = Bench::new("tick");
        let mut cfg = bench.config(READER);
        cfg.tick = Duration::from_secs(30);
        let core = bench.core(cfg);
        std::thread::sleep(Duration::from_millis(200)); // 살림 줄기가 쉬러 들어가게
        let at = Instant::now();
        core.shutdown();
        assert!(at.elapsed() < Duration::from_secs(5), "틱을 통째 기다렸다: {:?}", at.elapsed());
    }

    /// git 이 아는 모든 파일(git 이 아닌 폴더는 그 안의 모든 파일)이 새 띄우기의 파일 찾기와 원의 파일 목록에 나온다.
    #[test]
    fn every_file_is_on_the_map() {
        const FILES: [&str; 24] = [
            ".github/workflows/x.yml", "App.vue", "LICENSE", "Makefile", "README.md", "a.cob", "a.xyzlang", "boot.asm", "c.toml", "conf.xml",
            "docs/guide.md", "docs/logo.png", "empty.txt", "noext", "q.sql", "s.scss", "x.py", "\u{c77d}\u{c5b4}", "app/notes.md",
            // 흐름에서 빼는 폴더 · 이름 — 그래도 지도에는 있어야 한다
            "tests/data.txt", "tests/test_x.py", "build/out.dat", "dist/app.min.js", "target/x.txt",
        ];
        // git 이 아닌 폴더를 훑을 때 들어가지 않는 폴더(build::SKIP_DIRS) — git 이 아는 파일일 때만 나온다
        const FETCHED: [&str; 2] = ["vendor/lib/readme.txt", "node_modules/pkg/index.json"];
        let mut bench = Bench::new("every");
        let core = bench.core(bench.config(READER));
        for git in [true, false] {
            let root = bench.dir.join(format!("files-{git}"));
            let mut want: Vec<&str> = FILES.iter().copied().chain(["app/main.py"]).chain(FETCHED.iter().copied().filter(|_| git)).collect();
            for f in &want {
                std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
                std::fs::write(root.join(f), if *f == "empty.txt" { "" } else { "a\n" }).unwrap();
            }
            let p = if git {
                git_ok(&root, &["init", "-q"]);
                git_ok(&root, &["add", "-A"]);
                git_ok(&root, &["commit", "-qm", "c"]);
                ready(&core, &root)
            } else {
                let p = core.registry.add(&root).expect("git 아닌 폴더");
                activate(&core, &p);
                assert_eq!(wait_ready(&core, &p.id, LIMIT), State::Ready);
                p
            };
            want.sort_unstable();
            let get = |path: &str, key: &str, val: &str| -> Value {
                let got = core.app.handle(&Request::inner(path, &[("repo", p.id.clone()), (key, val.to_string()), ("n", "200".into())]));
                assert_eq!(got.status, 200, "{path} {val}: {}", String::from_utf8_lossy(&got.body));
                serde_json::from_slice(&got.body).unwrap()
            };
            for f in &want {
                let got = get("/api/files", "q", f);
                assert!(got["items"].as_array().unwrap().iter().any(|x| x["path"] == *f), "git={git} {f}: {got}");
            }
            let m = map(&core, &p.id);
            let mut shown: Vec<String> = Vec::new();
            for n in m["flow"]["nodes"].as_array().unwrap() {
                let view = get("/api/node", "id", n["id"].as_str().unwrap());
                shown.extend(view["all_files"].as_array().unwrap().iter().map(|x| x["path"].as_str().unwrap().to_string()));
            }
            shown.sort_unstable();
            assert_eq!(shown, want, "git={git}: {}", m["flow"]["nodes"]);
            assert_eq!(crate::links::off_screen(&m["flow"]), Vec::<String>::new(), "git={git}: {}", m["flow"]);
        }
    }

    #[test]
    fn hand_rules_override_auto() {
        let mut bench = Bench::new("hand");
        let root = bench.repo("r");
        hand(&root, ONE);
        let core = bench.core(bench.config(READER));
        let p = ready(&core, &root);
        assert_eq!(circles(&map(&core, &p.id)), HAND);
        assert_eq!(core.warning(&p.id), None);
        // 손 파일을 지우면 자동 초안으로
        std::fs::remove_file(root.join(HAND_FILE)).unwrap();
        until("자동 초안으로", || circles(&map(&core, &p.id)) == AUTO);
        // 다시 두면 손 규칙으로
        hand(&root, ONE);
        until("손 규칙으로", || circles(&map(&core, &p.id)) == HAND);
    }

    #[test]
    fn invalid_hand_rules_keep_previous() {
        let mut bench = Bench::new("invalid");
        let root = bench.repo("r");
        hand(&root, ONE);
        let core = bench.core(bench.config(READER));
        let p = ready(&core, &root);
        for bad in ["{broken", r#"{"flow":{"stages":[],"rules":[]}}"#] {
            hand(&root, bad);
            until("알림", || core.warning(&p.id).is_some_and(|w| w.starts_with("hand_rules_invalid")));
            assert_eq!(wait_ready(&core, &p.id, LIMIT), State::Ready);
            assert_eq!(circles(&map(&core, &p.id)), HAND, "{bad}");
        }
        hand(&root, ONE);
        until("알림이 걷힘", || core.warning(&p.id).is_none());
    }

    #[test]
    fn restart_with_broken_hand_rules_keeps_the_last_good_ones() {
        let mut bench = Bench::new("broken-restart");
        let root = bench.repo("r");
        hand(&root, ONE);
        let core = bench.core(bench.config(READER));
        let id = ready(&core, &root).id.clone();
        core.shutdown();
        // 서버가 꺼진 사이에 손 파일이 깨졌다 — 다시 뜬 서버는 남겨 둔 좋은 규칙으로 답하고 알린다
        hand(&root, "{broken");
        let core = bench.core(bench.config(READER));
        let p = ready(&core, &root);
        assert_eq!(p.id, id);
        assert!(core.warning(&id).is_some_and(|w| w.starts_with("hand_rules_invalid")));
        assert_eq!(circles(&map(&core, &id)), HAND);
    }

    #[test]
    fn parked_project_resumes_from_cache() {
        let mut bench = Bench::new("resume");
        let root = bench.repo("r");
        let core = bench.core(bench.config(READER));
        let p = ready(&core, &root);
        let before = ask(&core, "/api/map", &p.id);
        park(&core, &p);
        assert_eq!(state(&p), State::Parked);
        assert_eq!(ask(&core, "/api/map", &p.id).status, 400);
        // 짓기 자리를 쥐고 있으면 뒤의 다시 읽기가 못 돈다 — 첫 답은 캐시에서 온다
        let slot = crate::build::BUILD_SLOT.lock().unwrap_or_else(|e| e.into_inner());
        activate(&core, &p);
        assert_eq!(state(&p), State::Ready);
        let after = ask(&core, "/api/map", &p.id);
        assert_eq!((after.status, after.body), (before.status, before.body));
        drop(slot);
    }

    #[test]
    fn add_remove_keeps_other_answers() {
        let mut bench = Bench::new("remove");
        let (one, two) = (bench.repo("one"), bench.dir.join("plain"));
        for f in ["a/x.rb", "b/y.rb"] {
            std::fs::create_dir_all(two.join(f).parent().unwrap()).unwrap();
            std::fs::write(two.join(f), "def f\nend\n").unwrap();
        }
        let core = bench.core(bench.config(READER));
        let first = ready(&core, &one);
        let before = ask(&core, "/api/map", &first.id).body;
        let second = core.registry.add(&two).expect("git 아닌 폴더");
        activate(&core, &second);
        assert_eq!(wait_ready(&core, &second.id, LIMIT), State::Ready);
        assert_eq!(circles(&map(&core, &second.id)), AUTO);
        assert_eq!(ask(&core, "/api/map", &first.id).body, before);
        assert!(remove(&core, &second.id));
        assert!(!remove(&core, &second.id));
        assert_eq!(ask(&core, "/api/map", &second.id).status, 400);
        assert!(!bench.dir.join("cache").join(&second.id).exists(), "캐시도 지운다");
        assert!(two.join("a/x.rb").is_file(), "프로젝트 파일은 그대로");
        assert!(core.registry.get(&second.id).is_none());
        assert_eq!(ask(&core, "/api/map", &first.id).body, before);
        // 뺀 것의 낡은 손잡이로 올려도 되살아나지 않는다
        activate(&core, &second);
        assert_eq!(ask(&core, "/api/map", &second.id).status, 400);
    }

    #[test]
    fn two_projects_built_together_match_separate_builds() {
        let mut bench = Bench::new("together");
        let (one, two) = (bench.repo("one"), bench.repo("two"));
        let core = bench.core(bench.config(READER));
        let read = |core: &Core, id: &str| {
            let graph = std::fs::read(bench.dir.join("cache").join(id).join("graph-out/graph.json")).unwrap();
            let mut m = map(core, id);
            m.as_object_mut().unwrap().remove("built_at");
            (graph, m)
        };
        // 따로 — 하나씩 짓고 빼서 캐시까지 없앤다
        let mut alone = Vec::new();
        for root in [&one, &two] {
            let p = ready(&core, root);
            alone.push((p.id.clone(), read(&core, &p.id)));
            assert!(remove(&core, &p.id));
        }
        // 함께
        let both: Vec<Arc<Project>> = [&one, &two].iter().map(|root| up(&core, root)).collect();
        for (p, (id, want)) in both.iter().zip(&alone) {
            assert_eq!(&p.id, id);
            assert_eq!(wait_ready(&core, id, LIMIT), State::Ready);
            assert_eq!(&read(&core, id), want);
        }
    }

    #[test]
    fn map_body_carries_index_notes() {
        let mut bench = Bench::new("notes");
        let root = bench.repo("r");
        let mut cfg = bench.config(READER);
        cfg.max_files = 1;
        let core = bench.core(cfg);
        let p = ready(&core, &root);
        let notes = map(&core, &p.id)["index_notes"].to_string();
        assert!(notes.contains("limit max_files=1 total=2 last=a/x.rb"), "{notes}");
        // 표시 칸이 없는 규칙(옛 방식)은 graph.json 에 있어도 싣지 않는다
        let cache = bench.dir.join("cache");
        let plain = crate::mapbuild::build(&cache, &p.id, &serde_json::from_str(ONE).unwrap(), json!("k"), &mut Default::default()).unwrap();
        assert!(plain.get("index_notes").is_none());
    }

    #[test]
    fn build_timeout_marks_project_failed() {
        let mut bench = Bench::new("timeout");
        let root = bench.repo("r");
        let mut cfg = bench.config(SLEEPER);
        cfg.build_timeout = Duration::from_millis(500);
        let core = bench.core(cfg);
        let t0 = Instant::now();
        let p = up(&core, &root);
        let got = wait_ready(&core, &p.id, LIMIT);
        assert!(matches!(&got, State::Failed { why, .. } if why == "build_timeout"), "{got:?}");
        assert!(t0.elapsed() < Duration::from_secs(20));
        assert_eq!(core.app.handle(&Request::inner("/api/repos", &[])).status, 200, "서버는 계속 답한다");
        // 실패한 것은 곧바로 다시 하지 않는다
        activate(&core, &p);
        assert_eq!(state(&p), got);
    }

    #[test]
    fn idle_and_over_limit_projects_are_parked() {
        let mut bench = Bench::new("park");
        let (one, two) = (bench.repo("one"), bench.repo("two"));
        let mut cfg = bench.config(READER);
        cfg.max_loaded = 1;
        let core = bench.core(cfg);
        let first = ready(&core, &one);
        let second = up(&core, &two);
        until("올라온 수를 넘으면 오래된 것부터", || state(&first) == State::Parked);
        assert_eq!(wait_ready(&core, &second.id, LIMIT), State::Ready);
        assert_eq!(ask(&core, "/api/map", &first.id).status, 400);
        assert_eq!(ask(&core, "/api/map", &second.id).status, 200);
        core.shutdown();

        let mut cfg = bench.config(READER);
        cfg.park_after = Duration::from_secs(1);
        let core = bench.core(cfg);
        let p = up(&core, &one);
        until("안 쓰면 내린다", || state(&p) == State::Parked);
        assert_eq!(ask(&core, "/api/map", &p.id).status, 400);
    }

    #[test]
    fn remove_during_first_wrote_does_not_resurrect() {
        let mut bench = Bench::new("resurrect");
        let root = bench.repo("r");
        // 손 규칙이어야 되살아남이 보인다 — 자동 초안은 지워진 캐시를 못 읽어 어차피 아무것도 안 올린다
        hand(&root, ONE);
        let (reached_tx, reached) = std::sync::mpsc::channel::<()>();
        let (go, go_rx) = std::sync::mpsc::channel::<()>();
        let go_rx = Mutex::new(go_rx);
        let mut cfg = bench.config(READER);
        cfg.on_wrote = Some(Arc::new(move |_: &str| {
            let _ = reached_tx.send(());
            let _ = go_rx.lock().unwrap_or_else(|e| e.into_inner()).recv_timeout(LIMIT);
        }));
        let core = bench.core(cfg);
        let p = up(&core, &root);
        reached.recv_timeout(LIMIT).expect("첫 Wrote");
        std::thread::scope(|s| {
            let gone = s.spawn(|| remove(&core, &p.id));
            until("remove 가 멈추라고 한다", || p.stop.lock().unwrap_or_else(|e| e.into_inner()).load(Ordering::SeqCst));
            go.send(()).unwrap();
            assert!(gone.join().unwrap());
        });
        // 감시 줄기가 다 끝난 뒤에 본다(남은 Core 손잡이 = 여기와 bench) — 안 기다리고 지웠다면 여기서 되살아난 것이 드러난다
        until("감시 줄기가 끝남", || Arc::strong_count(&core) == 2);
        assert_eq!(ask(&core, "/api/map", &p.id).status, 400);
        assert!(!bench.dir.join("cache").join(&p.id).exists());
        assert!(!crate::maps::repos().contains(&p.id.as_str()));
    }

    #[test]
    fn panicking_project_fails_alone() {
        let mut bench = Bench::new("panic");
        let (one, two) = (bench.repo("one"), bench.repo("two"));
        let mut cfg = bench.config(READER);
        cfg.on_wrote = Some(Arc::new(|id: &str| assert!(!id.starts_with("two-"), "시험: 감시 줄기 panic")));
        let core = bench.core(cfg);
        let first = ready(&core, &one);
        let second = up(&core, &two);
        let got = wait_ready(&core, &second.id, LIMIT);
        assert!(matches!(&got, State::Failed { why, .. } if why.starts_with("panic")), "{got:?}");
        assert_eq!(map(&core, &first.id)["repo"], first.id.as_str());
    }

    /// 쓰고 난 뒤의 일(여기서는 막아 둔다)이 길어도 감시 줄기는 다음 고침을 바로 반영하고,
    /// 지도 · 색인은 graph.json 을 쓰는 동안 메모리의 그래프로 미리 만들어 이미 올라 있다(쓰고 난 뒤 다시 읽어 만들지 않는다).
    #[test]
    fn a_slow_wrote_holds_neither_the_watch_nor_the_answer() {
        use std::os::unix::fs::MetadataExt;
        let mut bench = Bench::new("slow-wrote");
        let root = bench.repo("r");
        let (reached_tx, reached) = std::sync::mpsc::channel::<()>();
        let (go, go_rx) = std::sync::mpsc::channel::<()>();
        let go_rx = Mutex::new(go_rx);
        let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut cfg = bench.config(READER);
        cfg.on_wrote = Some(Arc::new(move |_: &str| {
            // 첫 Wrote(자동 초안)는 지나가고 둘째에서 멈춘다
            if seen.fetch_add(1, Ordering::SeqCst) == 1 {
                let _ = reached_tx.send(());
                let _ = go_rx.lock().unwrap_or_else(|e| e.into_inner()).recv_timeout(LIMIT);
            }
        }));
        let core = bench.core(cfg);
        let p = ready(&core, &root);
        let graph = bench.dir.join("cache").join(&p.id).join("graph-out/graph.json");
        let before = std::fs::metadata(&graph).unwrap();
        std::fs::write(root.join("a/x.rb"), "def f\nend\ndef g\nend\n").unwrap();
        reached.recv_timeout(LIMIT).expect("둘째 Wrote");
        // 일꾼이 막혀 있는데도 새 graph.json 에 맞는 색인 · 지도가 올라 있다
        let now = std::fs::metadata(&graph).unwrap();
        assert_ne!((before.mtime(), before.mtime_nsec()), (now.mtime(), now.mtime_nsec()), "graph.json 을 다시 썼다");
        let conf = core.app.indexes.rule_now(&p.id).unwrap();
        let ix = core.app.indexes.peek(&p.id).expect("색인");
        assert_eq!(ix.key(), crate::index::key_of(&conf, &now), "미리 만든 색인이 새 graph.json 의 열쇠로 올라 있다");
        let cache: Value = serde_json::from_slice(&std::fs::read(bench.dir.join("cache").join(&p.id).join("code-map.rs.json")).unwrap()).unwrap();
        assert_eq!(cache["_stamp"], core.app.maps.stamp(&p.id).unwrap(), "미리 만든 지도의 캐시가 새 graph.json 의 열쇠를 달고 있다");
        // 일꾼이 막혀 있어도 감시 줄기는 또 고친 것을 알아채 graph.json 을 다시 쓴다
        std::fs::write(root.join("a/x.rb"), "def f\nend\ndef h\nend\n").unwrap();
        until("감시 줄기가 막히지 않고 다시 쓴다", || std::fs::metadata(&graph).is_ok_and(|m| (m.mtime(), m.mtime_nsec()) != (now.mtime(), now.mtime_nsec())));
        go.send(()).unwrap();
        until("막힌 일이 끝나면 다시 준비", || state(&p) == State::Ready);
    }

    /// 띄울 때마다 제 프로세스 번호를 `<뿌리>.pids` 에 적는 문법 읽개 흉내
    const COUNTING_READER: &str = r#"#!/bin/sh
cmd=$1
root=$2
while [ $# -gt 0 ]; do [ "$1" = --out ] && out=$2; shift; done
put() { printf 'a/x.rb\t1\tb/y.rb\tf\tcall\n' > "$out"; }
case $cmd in
defs) : > "$out" ;;
sites) put ;;
serve) echo $$ >> "$root.pids"; put; echo 'ready 0'; while read -r line; do put; echo 'done 0'; done ;;
esac
"#;

    /// 고침이 rest_after 동안 없으면 띄워 둔 읽개만 내려가고(지도 · 상태는 그대로), 다음 고침이 오면 다시 떠서 그 고침이 지도에 든다.
    #[test]
    fn quiet_watch_lets_the_resident_readers_go_and_the_next_edit_brings_them_back() {
        let mut bench = Bench::new("rest");
        let root = bench.repo("r");
        let mut cfg = bench.config(COUNTING_READER);
        cfg.rest_after = Duration::from_millis(800);
        let core = bench.core(cfg);
        let p = ready(&core, &root);
        let log = bench.dir.join("r.pids");
        let started = || -> Vec<u32> { std::fs::read_to_string(&log).unwrap_or_default().lines().filter_map(|l| l.trim().parse().ok()).collect() };
        let alive = |pid: u32| Path::new(&format!("/proc/{pid}")).exists();
        let first = started();
        assert_eq!(first.len(), 1, "띄워 둔 읽개 하나: {first:?}");
        until("쉬면 띄워 둔 읽개가 내려간다", || !alive(first[0]));
        assert_eq!(state(&p), State::Ready, "읽개만 내려가고 지도는 그대로");
        assert_eq!(circles(&map(&core, &p.id)), AUTO);
        let before = core.app.trace.lock().ver[&p.id];
        std::fs::write(root.join("a/x.rb"), "def f\nend\ndef g\nend\n").unwrap();
        until("다음 고침이 오면 읽개가 다시 뜬다", || started().len() == 2);
        until("그 고침이 지도에 든다", || core.app.trace.lock().ver[&p.id] > before && state(&p) == State::Ready);
        assert!(alive(started()[1]), "다시 뜬 읽개는 살아 있다");
        let edges = map(&core, &p.id)["flow"]["edges"].clone();
        assert!(edges.as_array().unwrap().iter().any(|e| e["source"] == AUTO[0] && e["target"] == AUTO[1]), "{edges:?}");
    }

    /// 적응형 쉼(기본)도 윗선 안에서 같다 — 읽개가 내려가고, 다음 고침이 오면 다시 떠서 그 고침이 지도에 든다. (윗선이 20초 바닥보다 짧으면 윗선이 이긴다)
    #[test]
    fn adaptive_rest_also_lets_go_and_wakes_on_the_next_edit() {
        let mut bench = Bench::new("rest-adaptive");
        let root = bench.repo("r");
        let mut cfg = bench.config(COUNTING_READER);
        cfg.rest_after = Duration::from_millis(800);
        cfg.rest_adaptive = true;
        let core = bench.core(cfg);
        let p = ready(&core, &root);
        let log = bench.dir.join("r.pids");
        let started = || -> Vec<u32> { std::fs::read_to_string(&log).unwrap_or_default().lines().filter_map(|l| l.trim().parse().ok()).collect() };
        let alive = |pid: u32| Path::new(&format!("/proc/{pid}")).exists();
        let first = started();
        assert_eq!(first.len(), 1, "띄워 둔 읽개 하나: {first:?}");
        until("쉬면 띄워 둔 읽개가 내려간다", || !alive(first[0]));
        assert_eq!(state(&p), State::Ready, "읽개만 내려가고 지도는 그대로");
        let before = core.app.trace.lock().ver[&p.id];
        std::fs::write(root.join("a/x.rb"), "def f\nend\ndef g\nend\n").unwrap();
        until("다음 고침이 오면 읽개가 다시 뜬다", || started().len() == 2);
        until("그 고침이 지도에 든다", || core.app.trace.lock().ver[&p.id] > before && state(&p) == State::Ready);
        assert!(alive(started()[1]), "다시 뜬 읽개는 살아 있다");
    }

    #[test]
    fn release_profile_does_not_abort() {
        let top = include_str!("../../../Cargo.toml");
        assert!(!top.lines().any(|l| l.trim_start().starts_with("panic") && l.contains("abort")), "한 프로젝트의 panic 이 서버를 죽이면 안 된다");
    }
}
