//! 파일 목록을 만들고, 파일을 읽어 Facts 로(여러 스레드). 읽을지 정하는 크기 한도는 limits.rs.
//! 크기 · 시간 윗선으로 건너뛴 파일은 Facts.skipped 에 남고 알림이 된다.

use crate::cache::{FactCache, Key};
use crate::extract::{self, Facts, Skip, Worker};
use crate::journal::Journal;
use crate::limits::{self, HEAD, MAX_BYTES, SHEBANG_HEAD};
use crate::par;
use crate::report;
use crate::resolve::{FileFacts, Row};
use crate::spec::{self, Spec};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

const SKIP_DIRS: &[&str] = &["node_modules", "vendor", "dist", "build", "target", "__pycache__", "bower_components", "Pods", "Carthage", "_build", "deps", "zig-cache", ".zig-cache"];

/// 읽는 법
#[derive(Clone, Copy, Default)]
pub struct ReadOpts<'a> {
    /// 이 언어 id 만(None = 모두)
    pub only: Option<&'a [String]>,
    /// 이 언어 id 는 뺀다
    pub skip: &'a [String],
    /// 정의 목록용 — html_text 언어(PHP) 파일의 HTML 조각을 HTML 로 다시 읽어 그 몫(<script> 의 JS)을 더한다
    pub html: bool,
    /// 읽는 스레드 수(0 = 저절로, par.rs)
    pub threads: usize,
    /// 파일 하나를 읽는 시간 윗선(None = 없음) — 파싱과 질의 맞추기를 모두 지켜본다. 일한 시간(CPU)으로 재서 기계가 바쁜 것만으로는 걸리지 않는다(extract::Due) — 명령의 기본은 30초(여기의 기본값은 없음)
    pub file_deadline: Option<Duration>,
    /// 파싱 한 번에 둔 시간 윗선(None = 없음). 파서가 입력 길이의 제곱으로 느려지는 파일만 거르려는 것이라 명령의 기본은 10초다(여기의 기본값은 없음) —
    /// 정상 파일은 1초 안에 끝나 걸리지 않는다. 질의 맞추기는 지켜보지 않는다(file_deadline 몫)
    pub parse_deadline: Option<Duration>,
    /// 읽는 중인 파일을 적어 두는 일지(None = 끔). 읽개가 죽으면 서버가 이것으로 범인을 가린다(journal.rs)
    pub journal: Option<&'a Journal>,
    /// 파일별 사실 캐시(None = 끔) — 내용이 같은 파일은 문법 읽기를 건너뛰고 앞서 뽑은 사실을 쓴다(cache.rs). 쓰거나 안 써도 낸 표는 바이트까지 같다
    pub cache: Option<&'a FactCache>,
}

/// 읽을 파일 목록 — `-` 이면 표준 입력, 파일이면 그 줄들, 없으면 뿌리를 훑는다.
pub fn file_list(root: &Path, arg: Option<&str>) -> Result<Vec<String>, String> {
    Ok(match arg {
        Some("-") => {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut s).map_err(|e| e.to_string())?;
            s.lines().map(String::from).filter(|l| !l.is_empty()).collect()
        }
        Some(p) => read_list(p)?,
        None => walk_sorted(root),
    })
}

pub fn head(src: &str) -> &str {
    let mut end = src.len().min(HEAD);
    while !src.is_char_boundary(end) {
        end -= 1;
    }
    &src[..end]
}

/// 글로 읽는다(UTF-8 이 아닌 바이트는 바꿔 넣는다 — 줄 번호는 그대로).
pub fn read_text(p: &Path) -> Option<String> {
    let b = std::fs::read(p).ok()?;
    Some(match String::from_utf8(b) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    })
}

fn walk(root: &Path, rel: &str, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(root.join(rel)) else { return };
    for e in rd.flatten() {
        let Ok(name) = e.file_name().into_string() else { continue };
        let Ok(ft) = e.file_type() else { continue };
        let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        if ft.is_dir() {
            if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                walk(root, &path, out);
            }
        } else if ft.is_file() {
            out.push(path);
        }
    }
}

/// --files 를 주지 않았을 때 — 뿌리 아래 파일 전부(차례대로)
pub fn walk_sorted(root: &Path) -> Vec<String> {
    let mut all = Vec::new();
    walk(root, "", &mut all);
    all.sort();
    all
}

/// 한 줄에 경로 하나인 목록 파일(빈 줄은 뺀다)
pub fn read_list(p: &str) -> Result<Vec<String>, String> {
    Ok(list_lines(&std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?))
}

/// 목록 파일의 글 → 경로들
pub(crate) fn list_lines(text: &str) -> Vec<String> {
    text.lines().filter(|l| !l.is_empty()).map(String::from).collect()
}

/// 파일 도장 — (바뀐 시각, 크기)
pub(crate) type Stamp = (SystemTime, u64);

/// 목록 차례대로의 도장(못 찍으면 None). stat 은 거의 커널을 기다리는 일이라 일꾼들이 묶음씩 나눠 찍는다
pub(crate) fn stamps(root: &Path, list: &[String], threads: usize) -> Vec<Option<Stamp>> {
    const BATCH: usize = 256;
    let one = |f: &String| {
        let m = std::fs::metadata(root.join(f)).ok()?;
        Some((m.modified().ok()?, m.len()))
    };
    par::run(list.len().div_ceil(BATCH), threads, || (), |_, i| list[i * BATCH..].iter().take(BATCH).map(one).collect::<Vec<_>>()).concat()
}

/// 목록의 파일을 여러 스레드로 읽어 Facts 로(목록 차례대로)와 알림. 맡는 언어가 없는 파일도 목록에 남긴다(경로 찾기에 쓴다).
pub fn read_files(specs: &[Spec], root: &Path, list: &[String], o: &ReadOpts) -> (Vec<FileFacts>, Vec<String>) {
    let mut notes: Vec<String> = Vec::new();
    let mut files = Vec::with_capacity(list.len());
    for (f, n) in read_each(specs, root, list, o) {
        notes.extend(n);
        files.push(f);
    }
    // 같은 알림(질의 틀림)은 한 번만
    notes.sort();
    notes.dedup();
    notes.extend(report::skip_notes(&skipped(&files)));
    (files, notes)
}

/// `defs` 의 읽은 결과 — 정의 표 글 · 정의 수 · 정의가 있는 파일 수 · 같은 파일 안 부름 줄(--local 일 때만) · 알림
pub struct DefsRead {
    pub text: String,
    pub n: usize,
    pub files: usize,
    pub local: Vec<Row>,
    pub notes: Vec<String>,
}

/// 파일 하나의 정의 목록 몫 — 정의 줄 글 · 정의 수 · 같은 파일 안 부름 줄 · 건너뜀 · 알림. Facts 를 쥐지 않고 줄로 바꾼 것이라 작다.
#[derive(Clone, Default)]
pub struct DefsPart {
    pub text: String,
    pub n: usize,
    pub has_defs: bool,
    pub local: Vec<Row>,
    pub skipped: Option<Skip>,
    pub note: Option<String>,
}

/// PHP 처럼 HTML 조각을 따로 읽는 언어(html_text)의 파일인가 — 정의 목록은 이 파일을 html 읽기로 읽어 쓰임 표용 읽기와 Facts 가 다르다
pub fn reads_html(specs: &[Spec], facts: &Facts) -> bool {
    facts.parts.iter().any(|p| !specs[p.lang].conf.html_text.is_empty())
}

/// 읽은 파일 하나 → 정의 목록 몫(report::defs_tsv · local::local_rows 와 같은 글). 정의 목록 읽기(html 읽기)로 읽은 Facts 여야 한다
/// — html_text 언어가 아니면 쓰임 표용 읽기의 Facts 도 같아 띄워 둔 읽개가 이미 읽은 것을 쓸 수 있다(reads_html).
pub fn defs_part(specs: &[Spec], root: &Path, file: &FileFacts, note: Option<String>, o: &ReadOpts, ends: bool, want_local: bool) -> DefsPart {
    let (text, n) = report::defs_tsv(specs, std::slice::from_ref(file), ends);
    let mut local = Vec::new();
    if want_local {
        local = crate::local::local_rows(specs, file);
        if file.facts.parts.iter().any(|p| specs[p.lang].id == "ruby") {
            if let Ok(src) = std::fs::read(root.join(&file.path)) {
                let _reading = o.journal.map(|j| j.enter(&file.path));
                local.extend(crate::local::ruby_bare_rows(&file.path, &String::from_utf8_lossy(&src), o.parse_deadline));
            }
        }
    }
    DefsPart { text, n, has_defs: file.facts.parts.iter().any(|p| !p.defs.is_empty() || !p.listed_defs.is_empty()), local, skipped: file.facts.skipped, note }
}

/// 목록의 파일을 여러 스레드로 읽어 파일마다 읽자마자 정의 목록 몫으로 바꾼다(목록 차례대로). o.html 은 호출하는 쪽이 정한다.
pub fn read_defs_parts(specs: &[Spec], root: &Path, list: &[String], o: &ReadOpts, ends: bool, want_local: bool) -> Vec<DefsPart> {
    par::run_in(big_first(root, list, o.threads).as_deref(), list.len(), o.threads, Worker::default, |w, i| {
        let (facts, note) = read_one(w, specs, root, &list[i], o);
        defs_part(specs, root, &FileFacts { path: list[i].clone(), facts }, note, o, ends, want_local)
    })
}

/// 목록 차례대로 놓인 몫들 → 정의 목록(read_files + defs_tsv 와 같은 글 · 알림). 건너뜀 알림은 몫마다 모은다.
pub fn join_defs(list: &[String], parts: Vec<DefsPart>) -> DefsRead {
    let mut out = DefsRead { text: String::new(), n: 0, files: 0, local: Vec::new(), notes: Vec::new() };
    let mut skipped: Vec<(&str, Skip)> = Vec::new();
    for (part, f) in parts.into_iter().zip(list) {
        out.text.push_str(&part.text);
        out.n += part.n;
        out.files += usize::from(part.has_defs);
        out.local.extend(part.local);
        out.notes.extend(part.note);
        skipped.extend(part.skipped.map(|s| (f.as_str(), s)));
    }
    // 같은 알림(질의 틀림)은 한 번만
    out.notes.sort();
    out.notes.dedup();
    out.notes.extend(report::skip_notes(&skipped));
    out
}

/// 정의 목록용 읽기 — read_files 와 같은 파일을 같은 차례로 읽되 Facts 를 파일마다 바로 줄로 바꿔 놓는다(read_defs_parts + join_defs).
pub fn read_defs(specs: &[Spec], root: &Path, list: &[String], o: &ReadOpts, ends: bool, want_local: bool) -> DefsRead {
    join_defs(list, read_defs_parts(specs, root, list, o, ends, want_local))
}

/// --paths 줄들 → (경로, 읽지 않는 파일인가). `/` 로 시작하는 줄(상대 경로에는 없는 글자)은 다른 읽개 몫 코드 파일이 아니라
/// 읽지 않는 파일이다 — 앞의 `/` 는 뗀다. 같은 경로는 처음 온 자리에 한 번만, `/` 없는 줄이 하나라도 있으면 코드 파일이다
/// (코드 파일 항목이 있으면 글 그대로의 경로도 그것이 먼저 맞아, 둘 다 넣은 것과 같은 표다).
pub(crate) fn path_marks(lines: &[String]) -> Vec<(&str, bool)> {
    let mut at: HashMap<&str, usize> = HashMap::with_capacity(lines.len());
    let mut out: Vec<(&str, bool)> = Vec::with_capacity(lines.len());
    for line in lines {
        let (path, unread) = line.strip_prefix('/').map_or((line.as_str(), false), |p| (p, true));
        let i = *at.entry(path).or_insert(out.len());
        match out.get_mut(i) {
            Some(seen) => seen.1 &= unread,
            None => out.push((path, unread)),
        }
    }
    out
}

/// 읽지 않고 있다는 것만 아는 파일을 목록 끝에 붙인다(Facts.path_only, `/` 줄은 Facts.unread 도 — path_marks). 이미 읽는 목록에 있는 것은 뺀다.
pub fn add_paths(files: &mut Vec<FileFacts>, paths: &[String]) {
    let have: std::collections::HashSet<String> = files.iter().map(|f| f.path.clone()).collect();
    let marked = path_marks(paths).into_iter();
    files.extend(marked.filter(|(p, _)| !have.contains(*p)).map(|(p, unread)| FileFacts { path: p.to_string(), facts: Facts { path_only: true, unread, ..Default::default() } }));
}

/// 맡을 파일인데 건너뛴 것들(목록 차례) — 어디까지 읽었는지 말할 때 쓴다
pub fn skipped(files: &[FileFacts]) -> Vec<(&str, Skip)> {
    files.iter().filter_map(|f| f.facts.skipped.map(|s| (f.path.as_str(), s))).collect()
}

/// 이 파일을 읽을 언어 — 파일 앞부분으로 고르고 only · skip 을 따른다
fn taken(specs: &[Spec], rel: &str, head: &str, o: &ReadOpts) -> Option<usize> {
    let l = spec::pick(specs, rel, head)?;
    let id = &specs[l].id;
    (o.only.is_none_or(|x| x.iter().any(|x| x == id)) && !o.skip.iter().any(|x| x == id)).then_some(l)
}

/// 첫 줄 #! 의 해석기를 맡는 언어가 있는가 — 확장자 없는 파일은 앞 SHEBANG_HEAD 바이트만 본다(대부분 글 · 열쇠 · 실행 파일이라 여기서 끝난다)
fn runs_as(specs: &[Spec], p: &Path) -> bool {
    use std::io::Read;
    // 보통 파일만 — 이름만 같은 소켓 · 파이프를 열지 않는다
    if !std::fs::metadata(p).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut b = [0u8; SHEBANG_HEAD];
    let Ok(mut f) = std::fs::File::open(p) else { return false };
    let mut n = 0;
    while n < b.len() {
        match f.read(&mut b[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    limits::interpreter(&b[..n]).is_some_and(|run| specs.iter().any(|s| s.conf.shebangs.iter().any(|x| x == run)))
}

/// 파일 앞 HEAD 바이트를 글로
fn peek(p: &Path) -> Option<String> {
    use std::io::Read;
    let mut b = Vec::with_capacity(HEAD);
    std::fs::File::open(p).ok()?.take(HEAD as u64).read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}

/// read_files 의 몸 — 파일마다 (뽑은 것, 알림), 목록 차례대로.
pub(crate) fn read_each(specs: &[Spec], root: &Path, list: &[String], o: &ReadOpts) -> Vec<(FileFacts, Option<String>)> {
    par::run_in(big_first(root, list, o.threads).as_deref(), list.len(), o.threads, Worker::default, |w, i| {
        let (facts, note) = read_one(w, specs, root, &list[i], o);
        (FileFacts { path: list[i].clone(), facts }, note)
    })
}

/// 목록이 이 길이 이상일 때만 큰 파일부터 읽는다 — 짧은 목록(고친 파일 몇 개)은 크기를 재는 일이 더 크다
const BIG_FIRST_FROM: usize = 64;

/// 파일을 큰 것부터 가져가는 차례(목록 번호의 순열) — 목록 차례대로 읽으면 끝에 만난 큰 파일 하나를 쥔 스레드 하나만 남아 다른 스레드가 논다(1만 4천 파일 · 3초대 읽기의 1할).
/// 읽는 차례만 바꾼다: 파일마다 독립이고 결과는 목록 차례로 돌아오므로 낸 표는 같다. 크기는 스레드들이 나눠 잰다(읽을 때 어차피 지나갈 길이라 이어서 읽기가 데워진다)
fn big_first(root: &Path, list: &[String], threads: usize) -> Option<Vec<usize>> {
    if list.len() < BIG_FIRST_FROM {
        return None;
    }
    let sizes = par::run(list.len(), threads, || (), |(), i| std::fs::metadata(root.join(&list[i])).map_or(0, |m| m.len()));
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_unstable_by_key(|&i| (std::cmp::Reverse(sizes[i]), i));
    Some(order)
}

/// read_each 와 같되 파일을 읽은 그 일꾼이 곧바로 `extra` 를 한 번 더 해 그 결과를 함께 낸다 — 읽은 사실에서 다른 것을 뽑을 때(정의 목록, serve.rs)
/// 따로 한 바퀴 돌지 않고 읽는 스레드 안에서 나란히 한다.
pub(crate) fn read_each_with<T: Send>(specs: &[Spec], root: &Path, list: &[String], o: &ReadOpts, extra: impl Fn(&FileFacts, Option<&String>) -> T + Sync) -> Vec<((FileFacts, Option<String>), T)> {
    par::run_in(big_first(root, list, o.threads).as_deref(), list.len(), o.threads, Worker::default, |w, i| {
        let (facts, note) = read_one(w, specs, root, &list[i], o);
        let file = FileFacts { path: list[i].clone(), facts };
        let more = extra(&file, note.as_ref());
        ((file, note), more)
    })
}

/// 놓인 힙을 운영체제에 돌려준다. 읽는 스레드마다 glibc 구역이 따로라 큰 파일의 나무(파일 크기의 수십 배)를 놓아도 구역이 쥔 채다 —
/// 스레드마다 만난 가장 큰 파일 값을 모두 더한 만큼이 상주 메모리로 남는다. 놓는 즉시 돌려주면 동시에 읽는 것만큼만 쥔다.
/// 구역마다 잠그며 도는 일이라 작은 파일에는 부르지 않는다(read_one) · 띄워 둔 읽개는 한 바퀴를 마치고 놀기 전에 한 번 부른다(serve).
#[cfg(all(target_os = "linux", target_env = "gnu"))]
pub fn trim_heap() {
    // SAFETY: 할당기에 놓인 쓰지 않는 쪽을 돌려 달라고 할 뿐이다
    unsafe { libc::malloc_trim(0) };
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub fn trim_heap() {}

/// 이 크기(바이트) 이상인 파일을 읽은 뒤에 힙을 돌려준다. CODE_LANES_TSREAD_TRIM_KB 로 바꿀 수 있다(시험용)
fn trim_from() -> usize {
    static FROM: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *FROM.get_or_init(|| std::env::var("CODE_LANES_TSREAD_TRIM_KB").ok().and_then(|v| v.parse::<usize>().ok()).map_or(64 * 1024, |k| k * 1024))
}

/// 확장자 · 이름으로 이 파일을 맡을 언어가 있나 — 목록의 모든 파일에 묻는다(코드가 아닌 파일이 대부분이다)
fn named(specs: &[Spec], rel: &str) -> bool {
    let lower = rel.to_lowercase();
    specs.iter().any(|s| s.conf.names.iter().any(|n| rel.ends_with(n.as_str())) || s.exts_low.iter().any(|e| lower.ends_with(e.as_str())))
}

/// 파일 하나 → 뽑은 것과 알림
pub(crate) fn read_one(w: &mut Worker, specs: &[Spec], root: &Path, rel: &str, o: &ReadOpts) -> (Facts, Option<String>) {
    let (mut facts, note) = read_text_facts(w, specs, root, rel, o);
    // 언어 고르기(only · skip)와 상관없이 — 다른 언어(Java) 파일이 어디서 보이는지를 정한다
    facts.gwt = crate::gwt::module_of(rel, || read_text(&root.join(rel)));
    facts.alias = crate::alias::config_of(rel, || {
        let p = root.join(rel);
        std::fs::metadata(&p).ok().filter(|m| m.len() as usize <= MAX_BYTES).and_then(|_| read_text(&p))
    });
    (facts, note)
}

fn read_text_facts(w: &mut Worker, specs: &[Spec], root: &Path, rel: &str, o: &ReadOpts) -> (Facts, Option<String>) {
    // 앞 파일의 윗선 · 넘음 표시를 지운다
    w.set_deadline(None);
    // 꾸러미 이름을 적은 파일(pubspec.yaml) — 이름만 읽는다
    let base = rel.rsplit('/').next().unwrap_or(rel);
    if specs.iter().any(|s| !s.conf.path.pkg_manifest.is_empty() && s.conf.path.pkg_manifest == base) {
        let manifest = read_text(&root.join(rel)).and_then(|src| extract::manifest_name(specs, rel, &src));
        return (Facts { manifest, ..Default::default() }, None);
    }
    // 확장자 · 이름으로 맡을 언어가 있거나, 확장자 없는 파일의 첫 줄 #! 을 맡는 언어가 있을 때만 글을 읽는다
    if !named(specs, rel) && !(limits::extensionless(rel) && runs_as(specs, &root.join(rel))) {
        return (Facts::default(), None);
    }
    let p = root.join(rel);
    let Ok(meta) = std::fs::metadata(&p) else { return (Facts::default(), None) };
    if meta.len() as usize > MAX_BYTES {
        // 읽었을 파일만 알린다(같은 확장자의 동영상 · 다른 말은 아니다)
        let skipped = peek(&p).and_then(|h| taken(specs, rel, &h, o)).map(|_| Skip::TooBig { bytes: meta.len() });
        return (Facts { skipped, ..Default::default() }, None);
    }
    let Some(src) = read_text(&p) else { return (Facts::default(), None) };
    let Some(l) = taken(specs, rel, head(&src), o) else { return (Facts::default(), None) };
    // 같은 내용 · 같은 언어를 앞서 읽어 두었으면 그 사실을 쓴다(정의 목록용 HTML 읽기인지도 열쇠 — 뽑는 것이 다르다)
    let key = o.cache.map(|_| Key::new(&src, l, o.html && !specs[l].conf.html_text.is_empty()));
    if let (Some(c), Some(k)) = (o.cache, key.as_ref()) {
        if let Some(f) = c.get(k) {
            return (f, None);
        }
    }
    // 읽는 동안 일지에 이 파일을 적어 둔다 — 읽개가 죽으면 서버가 이름을 보고 건너뛴다
    let _reading = o.journal.map(|j| j.enter(rel));
    w.set_deadline(o.file_deadline.map(extract::Due::after));
    w.set_parse_limit(o.parse_deadline);
    let got = match extract::extract(w, specs, l, &src, 0, 0) {
        Ok(mut f) => {
            // PHP 안 HTML 의 <script> — 정의 목록에만(쓰임 표의 풀이는 그대로)
            if o.html && !specs[l].conf.html_text.is_empty() {
                let page = specs.iter().position(|s| s.conf.grammar == "html" && s.language.is_some());
                if let (Some(h), Some(text)) = (page, extract::html_only(w, &specs[l], &src)) {
                    if let Ok(sub) = extract::extract(w, specs, h, &text, 0, 0) {
                        f.parts.extend(sub.parts);
                    }
                }
            }
            (f, None)
        }
        Err(e) => (Facts::default(), Some(e)),
    };
    if src.len() >= trim_from() {
        trim_heap();
    }
    // 바깥이든 안쪽(끼운 글 · HTML 조각)이든 한 번이라도 끊었으면 파일 전체를 건너뛴 것으로 — 반쪽을 남기지 않는다
    if w.timed_out() {
        let limit = if w.cut_by_parse() { o.parse_deadline } else { o.file_deadline };
        let ms = limit.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        return (Facts { skipped: Some(Skip::TimedOut { ms }), ..Default::default() }, None);
    }
    // 끝까지 읽힌 것만 맡긴다(알림이 붙은 실패 · 시간 윗선에 끊긴 것은 맡지 않는다)
    if let (Some(c), Some(k), None) = (o.cache, key, &got.1) {
        c.put(k, &got.0);
    }
    got
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_over_the_trim_size_reads_the_same() {
        // 힙을 돌려주는 길(trim_from 이상인 파일)을 지나도 뽑은 것이 그대로다 — 크기를 사이에 두고 같은 함수 몇 개를 읽어 견준다
        let specs = spec::load(None).unwrap();
        let d = std::env::temp_dir().join(format!("code-lanes-tsread-trim-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let body = |n: usize| -> String { (0..n).map(|i| format!("function f{i}(a) {{ return g(a, {i}); }}\n")).collect() };
        let (small, big) = (body(50), body(trim_from() / 40 + 1000));
        assert!(small.len() < trim_from() && big.len() > trim_from(), "{} {}", small.len(), big.len());
        std::fs::write(d.join("small.js"), &small).unwrap();
        std::fs::write(d.join("big.js"), &big).unwrap();
        let mut w = Worker::default();
        let count = |w: &mut Worker, f: &str| read_one(w, &specs, &d, f, &ReadOpts::default()).0.parts.iter().map(|p| (p.defs.len(), p.calls.len())).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let (s, b) = (count(&mut w, "small.js"), count(&mut w, "big.js"));
        let _ = std::fs::remove_dir_all(&d);
        // 함수 하나에 정의 하나 · 부름 몇 개(고정) — 크기가 커져도 줄마다 같은 몫이 읽힌다
        let lines = big.lines().count();
        assert_eq!(s.0, 50);
        assert_eq!(b.0, lines);
        assert_eq!(b.1 * 50, s.1 * lines, "부름은 줄 수에 비례해야 한다: 작은 쪽 {s:?} 큰 쪽 {b:?}");
    }

    /// 소문자로 바꿔 둔 확장자로 보아도 파일마다 바꾸던 때와 같은 파일을 고른다 — 대문자 확장자 · 이름으로 맡는 파일 · ASCII 가 아닌 글자까지
    #[test]
    fn named_picks_the_same_files_as_lowering_every_time() {
        let mut specs = spec::load(None).unwrap();
        specs[0].conf.exts.push(".ÄBC".to_string()); // 사용자가 준 질의 폴더에는 대문자 확장자도 올 수 있다
        specs[0].exts_low = spec::lowered(&specs[0].conf.exts);
        let slow = |rel: &str| {
            let lower = rel.to_lowercase();
            specs.iter().any(|s| s.conf.names.iter().any(|n| rel.ends_with(n.as_str())) || s.conf.exts.iter().any(|e| lower.ends_with(&e.to_lowercase())))
        };
        let mut paths: Vec<String> = ["a/README", "x.png", "Makefile", "sub/makefile", "a.İ", "a.\u{212A}T", "b.äbc", "b.ÄBC", "", ".ts", "ts", "a.ts/b"].map(String::from).into();
        for s in &specs {
            paths.extend(s.conf.exts.iter().chain(&s.conf.names).flat_map(|e| [format!("d/f{e}"), format!("d/F{}", e.to_uppercase()), format!("d/f{e}x")]));
        }
        assert!(paths.iter().filter(|p| slow(p)).count() > 200 && paths.iter().filter(|p| !slow(p)).count() > 200);
        for p in &paths {
            assert_eq!(named(&specs, p), slow(p), "{p}");
        }
    }

    #[test]
    fn embedded_timeout_marks_the_whole_file() {
        let specs = spec::load(None).unwrap();
        let d = std::env::temp_dir().join(format!("code-lanes-tsread-embed-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let script: String = (0..3000).map(|i| format!("function f{i}(a) {{ return g(a, {i}); }}\n")).collect();
        std::fs::write(d.join("p.html"), format!("<html><body>\n<script>\n{script}</script>\n</body></html>\n")).unwrap();
        // 끼운 글(<script>)을 읽을 때만 윗선을 넘긴다 — 바깥 HTML 은 넉넉한 윗선 안에서 다 읽힌다
        let o = ReadOpts { file_deadline: Some(Duration::from_secs(600)), ..Default::default() };
        let mut w = Worker::default();
        let (whole, _) = read_one(&mut w, &specs, &d, "p.html", &o);
        assert_eq!(whole.skipped, None);
        assert_eq!(whole.parts.iter().map(|p| p.defs.len()).sum::<usize>(), 3000);
        w.expire_embedded = true;
        let (cut, note) = read_one(&mut w, &specs, &d, "p.html", &o);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(cut.skipped, Some(Skip::TimedOut { ms: 600_000 }));
        assert!(cut.parts.is_empty(), "바깥 몫도 남기지 않는다: 정의 {}", cut.parts.iter().map(|p| p.defs.len()).sum::<usize>());
        assert_eq!(note, None);
    }
}
