//! rsyn — 문법만 읽는 Rust 부름 지점 읽개(syn). 컴파일 · 타입 분석 없음.
//! 모듈 나무 · use 나무 · 경로(a::b::f) · impl 블록 · 매크로 인자(표준 매크로 · json!)를 읽어
//! "쓴 파일 \t 줄 \t 정의 파일 \t 이름 \t 종류 [\t 정의 줄]" 을 낸다. 모르는 것은 내지 않는다(틀린 선 0 이 먼저).
//! 정의 줄은 부름(call)에만 적는다 — 한 파일에 `new` 가 여럿이면 이름만으로는 어느 것인지 모른다.
//! 종류는 문법 나무의 자리로 정한다: call = 부름 식의 함수 자리(함수 · 연관 함수),
//! use = 그 밖(튜플 구조체 · 변형 만들기 · match 패턴 · 필드 이름 · 타입 · 값으로 쓴 함수 · use 줄). 줄 글자에 `이름(` 이 있는지는 보지 않는다.
//! 메서드 부름(x.m())은 --sites 로 "물어볼 지점" 목록에 낸다. 받는 값의 타입이 소스에 적혀 있으면(typed 모듈) 짐작 줄
//! (8칸: … call, 빈 정의 줄, INFERRED, typed-var)을 함께 낸다 — 지도는 확정 줄만 그린다.
//! 쓰는 법: code-lanes-rsyn <소스 뿌리> <출력 tsv> [--sites <지점 tsv>] [--e8 <트레잇 tsv>]

mod typed;

use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use typed::Ty;
use syn::parse::{ParseStream, Parser};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Expr, Item, Pat, Token, UseTree};

// ───────────────────────── Cargo 읽기(아주 작은 TOML) ─────────────────────────

/// (구역 이름, 배열 표인가, 키 → 값 원문)
type Section = (String, bool, Vec<(String, String)>);

#[derive(Default, Debug)]
struct Toml {
    sections: Vec<Section>,
}

fn parse_toml(text: &str) -> Toml {
    let mut t = Toml::default();
    t.sections.push((String::new(), false, vec![]));
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i].trim();
        i += 1;
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if l.starts_with("[[") {
            t.sections.push((l.trim_start_matches("[[").split("]]").next().unwrap_or("").trim().to_string(), true, vec![]));
            continue;
        }
        if l.starts_with('[') {
            t.sections.push((l.trim_start_matches('[').split(']').next().unwrap_or("").trim().to_string(), false, vec![]));
            continue;
        }
        if let Some(eq) = l.find('=') {
            let key = l[..eq].trim().trim_matches('"').to_string();
            let mut val = l[eq + 1..].trim().to_string();
            // 여러 줄 배열 · 표
            let open = |s: &str| s.matches('[').count() as i32 - s.matches(']').count() as i32 + s.matches('{').count() as i32 - s.matches('}').count() as i32;
            let mut depth = open(&val);
            while depth > 0 && i < lines.len() {
                let more = lines[i].trim();
                i += 1;
                if more.starts_with('#') {
                    continue;
                }
                val.push(' ');
                val.push_str(more);
                depth = open(&val);
            }
            t.sections.last_mut().unwrap().2.push((key, val));
        }
    }
    t
}

fn toml_str(v: &str) -> Option<String> {
    let v = v.trim();
    let v = v.strip_prefix('"')?;
    Some(v[..v.find('"')?].to_string())
}

fn toml_list(v: &str) -> Vec<String> {
    let mut out = vec![];
    let mut rest = v;
    while let Some(a) = rest.find('"') {
        let after = &rest[a + 1..];
        let Some(b) = after.find('"') else { break };
        out.push(after[..b].to_string());
        rest = &after[b + 1..];
    }
    out
}

fn inline_key(v: &str, key: &str) -> Option<String> {
    // { path = "../x", version = "1" } 에서 key 의 문자열 값
    let mut s = v;
    while let Some(p) = s.find(key) {
        let before_ok = p == 0 || !s.as_bytes()[p - 1].is_ascii_alphanumeric() && s.as_bytes()[p - 1] != b'_' && s.as_bytes()[p - 1] != b'-';
        let after = s[p + key.len()..].trim_start();
        if before_ok && after.starts_with('=') {
            return toml_str(after[1..].trim_start());
        }
        s = &s[p + key.len()..];
    }
    None
}

/// 뿌리 [workspace.dependencies] 의 path 의존: 의존 열쇠 → 패키지 폴더(뿌리 기준). 구성원의 `x = { workspace = true }` 가 이것을 물려받는다
fn workspace_paths(t: &Toml) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    for (sec, arr, kvs) in &t.sections {
        if *arr {
            continue;
        }
        if sec == "workspace.dependencies" {
            for (k, v) in kvs {
                let (name, rest) = dep_key(k);
                let path = match rest {
                    "" => inline_key(v, "path"),
                    "path" => toml_str(v),
                    _ => None,
                };
                if let Some(path) = path {
                    out.insert(name.to_string(), norm(Path::new(&path)));
                }
            }
        } else if let Some(dep) = sec.strip_prefix("workspace.dependencies.") {
            if let Some(path) = kvs.iter().find(|kv| kv.0 == "path").and_then(|kv| toml_str(&kv.1)) {
                out.insert(dep.trim_matches('"').to_string(), norm(Path::new(&path)));
            }
        }
    }
    out
}

/// 의존 표의 열쇠 `x` · `x.workspace` · `"x".path` → (의존 이름, 뒤에 붙은 칸 이름 또는 "")
fn dep_key(k: &str) -> (&str, &str) {
    let (name, rest) = k.split_once('.').unwrap_or((k, ""));
    (name.trim_matches('"'), rest.trim())
}

/// 인라인 표 `{ workspace = true, … }` 에 `workspace = true` 가 있나
fn inline_true(v: &str, key: &str) -> bool {
    let mut s = v;
    while let Some(p) = s.find(key) {
        let before_ok = p == 0 || !s.as_bytes()[p - 1].is_ascii_alphanumeric() && s.as_bytes()[p - 1] != b'_' && s.as_bytes()[p - 1] != b'-';
        let after = s[p + key.len()..].trim_start();
        if before_ok && after.starts_with('=') {
            return after[1..].trim_start().starts_with("true");
        }
        s = &s[p + key.len()..];
    }
    false
}

struct Pkg {
    dir: PathBuf,
    lib_name: String,
    targets: Vec<(PathBuf, bool)>, // (뿌리 파일 상대 경로, 라이브러리인가)
    path_deps: Vec<(String, PathBuf)>, // (extern 이름, 패키지 폴더)
    ext_deps: HashSet<String>,
    features: HashSet<String>,
}

fn norm(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            // 뿌리 위로 나가는 ".." 는 남긴다 — 지우면 "../b"(옆 크레이트)가 뿌리 안의 "b" 가 되어 딴 것에 이어진다
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else {
                    out.push("..");
                }
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// path 의존이 가리키는 폴더(뿌리 기준). "../<뿌리 이름>/x" 처럼 뿌리로 되돌아오면 뿌리 안의 적기로 맞춘다
fn dep_dir(root: &Path, p: &Path) -> PathBuf {
    let dir = norm(p);
    if !dir.starts_with("..") {
        return dir;
    }
    match (std::fs::canonicalize(root.join(&dir)), std::fs::canonicalize(root)) {
        (Ok(real), Ok(top)) => real.strip_prefix(&top).map(Path::to_path_buf).unwrap_or(dir),
        _ => dir,
    }
}

/// `p` 의 실제 자리가 `top`(실제 경로) 안인가
fn inside(top: &Path, p: &Path) -> bool {
    std::fs::canonicalize(p).is_ok_and(|real| real.starts_with(top))
}

/// 저장소의 글 하나 — 64MiB 까지의 보통 파일이고 `top`(실제 경로)을 주면 그 안의 것일 때만.
/// members 와 링크는 저장소가 마음대로 적는다: 밖의 Cargo.toml · /dev/zero · 몇 KB 로 담긴 몇 GB 짜리 파일을 가리킬 수 있다
fn text_of(p: &Path, top: Option<&Path>) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    if !m.is_file() || m.len() > 64 << 20 || top.is_some_and(|t| !inside(t, p)) {
        return None;
    }
    std::fs::read_to_string(p).ok()
}

/// 새 방식이 알려 준 프로젝트 뿌리(CODE_LANES_WITHIN)의 실제 경로
fn project_top() -> Option<&'static Path> {
    static TOP: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    TOP.get_or_init(|| std::env::var_os("CODE_LANES_WITHIN").and_then(|w| std::fs::canonicalize(w).ok())).as_deref()
}

fn read_pkg(root: &Path, dir: &Path, ws: &HashMap<String, PathBuf>) -> Option<Pkg> {
    let text = text_of(&root.join(dir).join("Cargo.toml"), project_top())?;
    let t = parse_toml(&text);
    let get = |sec: &str, key: &str| -> Option<String> {
        t.sections.iter().find(|s| s.0 == sec && !s.1).and_then(|s| s.2.iter().find(|kv| kv.0 == key)).and_then(|kv| toml_str(&kv.1))
    };
    let name = get("package", "name")?;
    let lib_name = get("lib", "name").unwrap_or_else(|| name.replace('-', "_"));
    let mut targets = vec![];
    let exists = |p: &Path| root.join(dir).join(p).is_file();
    let lib_path = get("lib", "path").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("src/lib.rs"));
    if exists(&lib_path) {
        targets.push((norm(&dir.join(&lib_path)), true));
    }
    let mut seen: HashSet<PathBuf> = targets.iter().map(|x| x.0.clone()).collect();
    let mut add = |p: PathBuf, targets: &mut Vec<(PathBuf, bool)>| {
        let full = norm(&dir.join(&p));
        if root.join(&full).is_file() && seen.insert(full.clone()) {
            targets.push((full, false));
        }
    };
    for (sec, arr, kvs) in &t.sections {
        if *arr && matches!(sec.as_str(), "bin" | "bench" | "test" | "example") {
            if let Some(p) = kvs.iter().find(|kv| kv.0 == "path").and_then(|kv| toml_str(&kv.1)) {
                add(PathBuf::from(p), &mut targets);
            } else if let Some(n) = kvs.iter().find(|kv| kv.0 == "name").and_then(|kv| toml_str(&kv.1)) {
                let d = match sec.as_str() { "bin" => "src/bin", "bench" => "benches", "test" => "tests", _ => "examples" };
                add(PathBuf::from(format!("{d}/{n}.rs")), &mut targets);
                add(PathBuf::from(format!("{d}/{n}/main.rs")), &mut targets);
            }
        }
    }
    add(PathBuf::from("src/main.rs"), &mut targets);
    for d in ["src/bin", "benches", "tests", "examples"] {
        if let Ok(rd) = std::fs::read_dir(root.join(dir).join(d)) {
            let mut es: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            es.sort();
            for e in es {
                let fname = e.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                if e.is_file() && fname.ends_with(".rs") {
                    add(PathBuf::from(format!("{d}/{fname}")), &mut targets);
                } else if e.is_dir() {
                    add(PathBuf::from(format!("{d}/{fname}/main.rs")), &mut targets);
                }
            }
        }
    }
    let mut path_deps = vec![];
    let mut ext_deps = HashSet::new();
    // path 가 없고 `workspace = true` 면 뿌리의 같은 이름 path 를 물려받는다(없으면 레지스트리 의존)
    let mut dep = |name: &str, path: Option<String>, inherits: bool| {
        let ext = name.replace('-', "_");
        match path.map(|p| dir.join(p)).or_else(|| inherits.then(|| ws.get(name).cloned()).flatten()) {
            Some(to) => path_deps.push((ext, dep_dir(root, &to))),
            None => {
                ext_deps.insert(ext);
            }
        }
    };
    for (sec, arr, kvs) in &t.sections {
        if *arr || sec.starts_with("workspace.") {
            continue;
        }
        if sec.ends_with("dependencies") {
            // 한 의존이 점 열쇠 여러 줄(`x.workspace = true` · `x.features = […]`)로 나뉘어 있을 수 있어 이름별로 모은다
            let mut named: Vec<(&str, Option<String>, bool)> = vec![];
            for (k, v) in kvs {
                let (name, rest) = dep_key(k);
                let (path, inherits) = match rest {
                    "" => (inline_key(v, "path"), inline_true(v, "workspace")),
                    "path" => (toml_str(v), false),
                    "workspace" => (None, v.trim().starts_with("true")),
                    _ => (None, false),
                };
                match named.iter_mut().find(|x| x.0 == name) {
                    Some(x) => {
                        x.1 = x.1.take().or(path);
                        x.2 |= inherits;
                    }
                    None => named.push((name, path, inherits)),
                }
            }
            for (name, path, inherits) in named {
                dep(name, path, inherits);
            }
        } else if let Some(name) = sec.rsplit_once("dependencies.").map(|x| x.1) {
            let path = kvs.iter().find(|kv| kv.0 == "path").and_then(|kv| toml_str(&kv.1));
            let inherits = kvs.iter().any(|kv| kv.0 == "workspace" && kv.1.trim().starts_with("true"));
            dep(name.trim_matches('"'), path, inherits);
        }
    }
    // 기본 기능(default) 펼치기
    let feat_tab: HashMap<String, Vec<String>> = t.sections.iter().filter(|s| s.0 == "features" && !s.1).flat_map(|s| s.2.iter().map(|kv| (kv.0.clone(), toml_list(&kv.1)))).collect();
    let mut features = HashSet::new();
    let mut stack = vec!["default".to_string()];
    while let Some(f) = stack.pop() {
        if f.contains('/') || f.starts_with("dep:") || !features.insert(f.clone()) {
            continue;
        }
        if let Some(sub) = feat_tab.get(&f) {
            stack.extend(sub.iter().cloned());
        }
    }
    Some(Pkg { dir: dir.to_path_buf(), lib_name, targets, path_deps, ext_deps, features })
}

/// 뿌리의 패키지들. `within`(프로젝트 뿌리)을 주면 뿌리 밖 · 프로젝트 안의 path 의존도 따라 읽는다 — 정의를 찾는 데만 쓰고 걷지 않는다.
/// 둘째 값은 뿌리 밖을 가리키는데 읽지 못한 path 의존 폴더 수
fn find_pkgs(root: &Path, within: Option<&Path>) -> (Vec<Pkg>, usize) {
    let mut out = vec![];
    let text = text_of(&root.join("Cargo.toml"), project_top()).unwrap_or_default();
    let t = parse_toml(&text);
    let ws = workspace_paths(&t);
    // 같은 폴더의 패키지는 한 번만 — members 에 "." 이 있고 뿌리에 [package] 도 있으면 두 번 읽어 같은 파일이 두 맥락이 됐다.
    // 폴더는 다듬어 둔다("." · "./x" 로 적은 구성원도 path 의존 · 모듈 파일 자리와 맞게)
    let mut seen = HashSet::new();
    let mut add = |dir: &Path, out: &mut Vec<Pkg>| {
        let dir = norm(dir);
        if seen.insert(dir.clone()) {
            out.extend(read_pkg(root, &dir, &ws));
        }
    };
    if let Some(m) = t.sections.iter().find(|s| s.0 == "workspace").and_then(|s| s.2.iter().find(|kv| kv.0 == "members")) {
        for mem in toml_list(&m.1) {
            if let Some(base) = mem.strip_suffix("/*") {
                if let Ok(rd) = std::fs::read_dir(root.join(base)) {
                    let mut es: Vec<_> = rd.flatten().map(|e| e.path()).collect();
                    es.sort();
                    for e in es {
                        if e.join("Cargo.toml").is_file() {
                            add(&PathBuf::from(base).join(e.file_name().unwrap()), &mut out);
                        }
                    }
                }
            } else {
                add(Path::new(&mem), &mut out);
            }
        }
    }
    if t.sections.iter().any(|s| s.0 == "package") {
        add(Path::new(""), &mut out);
    }
    // 뿌리 밖 path 의존(맨 위 workspace 없이 나란히 놓인 크레이트). 그쪽의 `workspace = true` 는 그쪽 뿌리 것이라 물려주지 않는다
    let none = HashMap::new();
    let mut unread = HashSet::new();
    let mut i = 0;
    while i < out.len() {
        for (_, dir) in out[i].path_deps.clone() {
            if !dir.starts_with("..") || seen.contains(&dir) || unread.contains(&dir) {
                continue;
            }
            let readable = within.is_some_and(|top| inside(top, &root.join(&dir).join("Cargo.toml")));
            match readable.then(|| read_pkg(root, &dir, &none)).flatten() {
                Some(mut p) => {
                    seen.insert(dir);
                    p.targets.retain(|t| t.1);
                    out.push(p);
                }
                None => {
                    unread.insert(dir);
                }
            }
        }
        i += 1;
    }
    (out, unread.len())
}

// ───────────────────────── cfg 판단 ─────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tri {
    T,
    F,
    U,
}

fn cfg_pred(m: &syn::Meta, feats: &HashSet<String>) -> Tri {
    match m {
        syn::Meta::Path(p) => {
            let n = p.get_ident().map(|i| i.to_string()).unwrap_or_default();
            match n.as_str() {
                "test" | "debug_assertions" | "miri" | "unix" => Tri::T,
                "windows" | "doc" | "doctest" => Tri::F,
                "overflow_checks" | "proc_macro" => Tri::U,
                _ => Tri::F, // 켜지 않은 cfg 이름은 거짓(rustc · rust-analyzer 와 같다)
            }
        }
        syn::Meta::NameValue(nv) => {
            let key = nv.path.get_ident().map(|i| i.to_string()).unwrap_or_default();
            let val = match &nv.value {
                Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => s.value(),
                _ => return Tri::U,
            };
            let yes = |b: bool| if b { Tri::T } else { Tri::F };
            match key.as_str() {
                "feature" => yes(feats.contains(&val)),
                "target_os" => yes(val == "linux"),
                "target_family" => yes(val == "unix"),
                "target_arch" => yes(val == "x86_64"),
                "target_pointer_width" => yes(val == "64"),
                "target_endian" => yes(val == "little"),
                "target_env" => yes(val == "gnu"),
                "target_vendor" => yes(val == "unknown"),
                "target_has_atomic" => yes(matches!(val.as_str(), "8" | "16" | "32" | "64" | "ptr")),
                "panic" => yes(val == "unwind"),
                _ => Tri::U,
            }
        }
        syn::Meta::List(l) => {
            let name = l.path.get_ident().map(|i| i.to_string()).unwrap_or_default();
            let Ok(inner) = l.parse_args_with(Punctuated::<syn::Meta, Token![,]>::parse_terminated) else { return Tri::U };
            let vals: Vec<Tri> = inner.iter().map(|x| cfg_pred(x, feats)).collect();
            match name.as_str() {
                "not" => match vals.first() {
                    Some(Tri::T) => Tri::F,
                    Some(Tri::F) => Tri::T,
                    _ => Tri::U,
                },
                "all" => {
                    if vals.contains(&Tri::F) {
                        Tri::F
                    } else if vals.contains(&Tri::U) {
                        Tri::U
                    } else {
                        Tri::T
                    }
                }
                "any" => {
                    if vals.contains(&Tri::T) {
                        Tri::T
                    } else if vals.contains(&Tri::U) {
                        Tri::U
                    } else {
                        Tri::F
                    }
                }
                _ => Tri::U,
            }
        }
    }
}

fn cfg_of(attrs: &[syn::Attribute], feats: &HashSet<String>) -> Tri {
    let mut r = Tri::T;
    for a in attrs {
        if a.path().is_ident("cfg") {
            let v = match a.parse_args::<syn::Meta>() {
                Ok(m) => cfg_pred(&m, feats),
                Err(_) => Tri::U,
            };
            if v == Tri::F {
                return Tri::F;
            }
            if v == Tri::U {
                r = Tri::U;
            }
        }
    }
    r
}

fn item_attrs(it: &Item) -> &[syn::Attribute] {
    match it {
        Item::Const(x) => &x.attrs,
        Item::Enum(x) => &x.attrs,
        Item::ExternCrate(x) => &x.attrs,
        Item::Fn(x) => &x.attrs,
        Item::ForeignMod(x) => &x.attrs,
        Item::Impl(x) => &x.attrs,
        Item::Macro(x) => &x.attrs,
        Item::Mod(x) => &x.attrs,
        Item::Static(x) => &x.attrs,
        Item::Struct(x) => &x.attrs,
        Item::Trait(x) => &x.attrs,
        Item::TraitAlias(x) => &x.attrs,
        Item::Type(x) => &x.attrs,
        Item::Union(x) => &x.attrs,
        Item::Use(x) => &x.attrs,
        _ => &[],
    }
}

fn expr_attrs(e: &Expr) -> &[syn::Attribute] {
    macro_rules! a { ($($v:ident),*) => { match e { $(Expr::$v(x) => &x.attrs,)* _ => &[] } } }
    a!(Array, Assign, Async, Await, Binary, Block, Break, Call, Cast, Closure, Const, Continue, Field, ForLoop, Group, If, Index, Infer, Let, Lit, Loop, Macro, Match, MethodCall, Paren, Path, Range, RawAddr, Reference, Repeat, Return, Struct, Try, TryBlock, Tuple, Unary, Unsafe, While, Yield)
}

// ───────────────────────── 이름 표 ─────────────────────────

type ScopeId = usize;
type DefId = usize;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Ns {
    Ty,
    Val,
}

#[derive(Clone, Debug)]
enum Vis {
    Pub,
    Crate,
    In(ScopeId), // 이 모듈과 그 아래에서만 보임(사적 · pub(super) · pub(self))
}

#[derive(Clone, Debug)]
enum DK {
    Mod(ScopeId),
    Struct,
    Enum(Vec<(String, usize)>),
    Union,
    Trait(Vec<(String, usize)>),
    Alias(Vec<String>, ScopeId),
    Fn,
    Const,
    Static,
}

#[derive(Clone, Debug)]
struct Def {
    kind: DK,
    file: usize,
    line: usize,
    name: String,
    vis: Vis,
    unsure: bool,
}

#[derive(Clone, Debug)]
struct Imp {
    segs: Vec<String>,
    lead: bool,
    bind: String,
    vis: Vis,
}

#[derive(Clone, Debug)]
struct Glob {
    segs: Vec<String>,
    lead: bool,
    vis: Vis,
}

struct Scope {
    module: ScopeId,
    parent: Option<ScopeId>,
    is_block: bool,
    krate: usize,
    names: HashMap<(String, Ns), Vec<DefId>>,
    imports: Vec<Imp>,
    globs: Vec<Glob>,
    maybe: HashSet<String>, // 매크로가 만들 수 있는 이름(모르면 풀지 않는다)
    opaque: bool,           // 내용을 모르는 모듈(패키지 밖 파일 등)
}

struct Krate {
    root: ScopeId,
    deps: HashMap<String, usize>, // 작업 공간 안 크레이트(extern 이름 → 크레이트)
    ext: HashSet<String>,
    feats: HashSet<String>,
    lib_name: String,
    is_lib: bool,
    pkg_dir: PathBuf,
}

/// 제네릭 이름 → 묶인 트레이트 경로(묶음이 없는 이름도 든다 — 제네릭인 줄 알아야 한다)
type Bounds = HashMap<String, Vec<(Vec<String>, bool)>>;

/// 소스에 적힌 타입 하나 — 이름 표가 다 찬 뒤에 적힌 곳의 범위 · 제네릭 묶음으로 푼다
#[derive(Clone)]
struct Written {
    ty: std::rc::Rc<syn::Type>,
    scope: ScopeId,
    bounds: std::rc::Rc<Bounds>,
}

/// 받는 쪽(self) 꼴
#[derive(Clone, Copy, PartialEq)]
enum Recv {
    None,
    Value,
    Ref,
}

/// 함수 · 메서드 서명에서 타입을 따라갈 때 쓰는 것
#[derive(Clone)]
struct Sig {
    recv: Recv,
    ret: Option<Written>,
    is_async: bool,
    vis: Vis,
}

fn bounds_of(g: &syn::Generics, into: &mut Bounds) {
    let traits = |bs: &Punctuated<syn::TypeParamBound, Token![+]>| -> Vec<(Vec<String>, bool)> {
        bs.iter()
            .filter_map(|b| match b {
                syn::TypeParamBound::Trait(t) if matches!(t.modifier, syn::TraitBoundModifier::None) => Some((path_segs(&t.path), t.path.leading_colon.is_some())),
                _ => None,
            })
            .collect()
    };
    for p in &g.params {
        if let syn::GenericParam::Type(t) = p {
            into.insert(t.ident.to_string(), traits(&t.bounds));
        }
    }
    for w in g.where_clause.iter().flat_map(|w| &w.predicates) {
        if let syn::WherePredicate::Type(t) = w {
            if let Some((p, false)) = type_path(&t.bounded_ty) {
                if let Some(v) = (p.len() == 1).then(|| into.get_mut(&p[0])).flatten() {
                    v.extend(traits(&t.bounds));
                }
            }
        }
    }
}

fn sig_of(sig: &syn::Signature, vis: Vis, scope: ScopeId, outer: &Bounds) -> Sig {
    let recv = match sig.receiver() {
        None => Recv::None,
        Some(r) if r.reference.is_some() || matches!(&*r.ty, syn::Type::Reference(_)) => Recv::Ref,
        Some(_) => Recv::Value,
    };
    let ret = match &sig.output {
        syn::ReturnType::Default => None,
        syn::ReturnType::Type(_, t) => {
            let mut bounds = outer.clone();
            bounds_of(&sig.generics, &mut bounds);
            Some(Written { ty: std::rc::Rc::new((**t).clone()), scope, bounds: std::rc::Rc::new(bounds) })
        }
    };
    Sig { recv, ret, is_async: sig.asyncness.is_some(), vis }
}

struct ImplInfo {
    scope: ScopeId,
    self_path: Option<(Vec<String>, bool)>,
    generics: HashSet<String>,
    trait_path: Option<(Vec<String>, bool)>,
    items: Vec<(String, usize, bool)>, // (이름, 줄, 함수인가)
    file: usize,
}

struct SrcFile {
    rel: String,
    ast: Option<std::rc::Rc<syn::File>>,
}

#[derive(Clone, Debug, PartialEq)]
enum Res {
    Def(DefId),
    Variant(DefId, usize),
    Assoc(usize, usize), // (impl, item)
    TraitItem(DefId, usize),
    Ext,
    Absent,
    Unknown,
}

/// 글롭을 거쳐 남의 범위를 볼 때: (그 글롭이 있는 모듈, 처음 묻는 쪽의 크레이트)
type Viewer = (ScopeId, usize);

/// 풀기 기억: (범위, 이름, 이름공간, 보는 쪽)
type MemoKey = (ScopeId, String, Ns, Option<Viewer>);

struct World {
    files: Vec<SrcFile>,
    file_ix: HashMap<String, usize>,
    scopes: Vec<Scope>,
    defs: Vec<Def>,
    krates: Vec<Krate>,
    impls: Vec<ImplInfo>,
    // 모듈 → (파일, 그 모듈이 가진 항목들) — 걷기용
    module_items: Vec<(ScopeId, usize, std::rc::Rc<Vec<Item>>)>,
    block_scopes: HashMap<(usize, usize, usize), ScopeId>,
    impl_self: Vec<Option<DefId>>,
    assoc: HashMap<(DefId, String), Vec<(usize, usize)>>, // (타입, 이름) → [(impl, item)]
    memo: RefCell<HashMap<MemoKey, Option<Res>>>,
    ws_fn_names: HashSet<String>,
    macro_rules: HashMap<String, Vec<Vec<String>>>, // 이름 → 규칙마다 조각 종류 목록(expr 판단용)
    macro_defines: HashMap<String, bool>,           // 이름 → 펼치면 항목(이름)을 만들 수 있나
    root: PathBuf,
    within: Option<PathBuf>, // 프로젝트 뿌리(실제 경로) — 있으면 뿌리 밖 path 의존을 그 안에서 읽는다
    mod_defs: HashMap<ScopeId, DefId>,
    fields: HashMap<(DefId, usize), HashSet<String>>, // (구조체 · 열거형, 변형 번호 또는 usize::MAX) → 이름 있는 필드
    field_types: HashMap<(DefId, String), Written>,   // 구조체의 이름 있는 필드 → 적힌 타입
    fn_sigs: HashMap<DefId, Sig>,
    impl_sigs: HashMap<(usize, usize), Sig>,  // (impl, item)
    trait_sigs: HashMap<(DefId, usize), Sig>, // (트레이트, 항목 번호)
}

fn vis_of(v: &syn::Visibility, module: ScopeId, parent: Option<ScopeId>) -> Vis {
    match v {
        syn::Visibility::Public(_) => Vis::Pub,
        syn::Visibility::Restricted(r) => {
            let p = r.path.get_ident().map(|i| i.to_string()).unwrap_or_default();
            match p.as_str() {
                "crate" => Vis::Crate,
                "self" => Vis::In(module),
                "super" => Vis::In(parent.unwrap_or(module)),
                _ => Vis::Crate,
            }
        }
        syn::Visibility::Inherited => Vis::In(module),
    }
}

fn flatten_use(tree: &UseTree, prefix: &mut Vec<String>, out: &mut Vec<(Vec<String>, Option<String>, bool, usize)>) {
    // (경로, 묶는 이름(없으면 글롭), 글롭인가, 마지막 조각 줄)
    match tree {
        UseTree::Path(p) => {
            prefix.push(p.ident.to_string());
            flatten_use(&p.tree, prefix, out);
            prefix.pop();
        }
        UseTree::Name(n) => {
            let s = n.ident.to_string();
            if s == "self" {
                if let Some(last) = prefix.last().cloned() {
                    out.push((prefix.clone(), Some(last), false, n.ident.span().start().line));
                }
            } else {
                let mut p = prefix.clone();
                p.push(s.clone());
                out.push((p, Some(s), false, n.ident.span().start().line));
            }
        }
        UseTree::Rename(r) => {
            let s = r.ident.to_string();
            let mut p = prefix.clone();
            if s != "self" {
                p.push(s);
            }
            out.push((p, Some(r.rename.to_string()), false, r.ident.span().start().line));
        }
        UseTree::Glob(_) => out.push((prefix.clone(), None, true, 0)),
        UseTree::Group(g) => {
            for t in &g.items {
                flatten_use(t, prefix, out);
            }
        }
    }
}

fn path_segs(p: &syn::Path) -> Vec<String> {
    p.segments.iter().map(|s| s.ident.to_string()).collect()
}

fn type_path(t: &syn::Type) -> Option<(Vec<String>, bool)> {
    match t {
        syn::Type::Path(tp) if tp.qself.is_none() => Some((path_segs(&tp.path), tp.path.leading_colon.is_some())),
        syn::Type::Group(g) => type_path(&g.elem),
        syn::Type::Paren(p) => type_path(&p.elem),
        _ => None,
    }
}

fn generic_names(g: &syn::Generics) -> HashSet<String> {
    g.params
        .iter()
        .filter_map(|p| match p {
            syn::GenericParam::Type(t) => Some(t.ident.to_string()),
            syn::GenericParam::Const(c) => Some(c.ident.to_string()),
            _ => None,
        })
        .collect()
}

fn macro_idents(ts: &TokenStream, out: &mut HashSet<String>) {
    for t in ts.clone() {
        match t {
            TokenTree::Ident(i) => {
                out.insert(i.to_string());
            }
            TokenTree::Group(g) => macro_idents(&g.stream(), out),
            _ => {}
        }
    }
}

impl World {
    fn load(&mut self, rel: &Path) -> Option<usize> {
        let key = norm(rel).to_string_lossy().to_string();
        if let Some(&i) = self.file_ix.get(&key) {
            return Some(i);
        }
        let full = self.root.join(&key);
        if key.starts_with("../") && !self.within.as_deref().is_some_and(|top| inside(top, &full)) {
            return None;
        }
        let text = text_of(&full, project_top())?;
        let ast = match syn::parse_file(&text) {
            Ok(f) => Some(std::rc::Rc::new(f)),
            Err(e) => {
                eprintln!("rsyn: 못 읽음 {key}: {e}");
                None
            }
        };
        let i = self.files.len();
        self.files.push(SrcFile { rel: key.clone(), ast });
        self.file_ix.insert(key, i);
        Some(i)
    }

    fn new_scope(&mut self, module: Option<ScopeId>, parent: Option<ScopeId>, is_block: bool, krate: usize) -> ScopeId {
        let id = self.scopes.len();
        self.scopes.push(Scope { module: module.unwrap_or(id), parent, is_block, krate, names: HashMap::new(), imports: vec![], globs: vec![], maybe: HashSet::new(), opaque: false });
        id
    }

    fn add_def(&mut self, scope: ScopeId, ns: &[Ns], d: Def) -> DefId {
        let id = self.defs.len();
        let name = d.name.clone();
        self.defs.push(d);
        for n in ns {
            self.scopes[scope].names.entry((name.clone(), *n)).or_default().push(id);
        }
        id
    }

    /// 한 모듈(또는 블록)의 항목들을 이름 표에 넣는다. 모듈 파일 아래 자식 모듈도 연다.
    fn collect(&mut self, scope: ScopeId, file: usize, items: &[Item], child_dir: &Path, file_dir: &Path, unsure_all: bool) {
        let krate = self.scopes[scope].krate;
        let module = self.scopes[scope].module;
        let parent_mod = self.scopes[module].parent.map(|p| self.scopes[p].module);
        let feats = self.krates[krate].feats.clone();
        for it in items {
            let c = cfg_of(item_attrs(it), &feats);
            if c == Tri::F {
                continue;
            }
            let unsure = unsure_all || c == Tri::U;
            let mk = |kind: DK, ident: &syn::Ident, vis: &syn::Visibility| Def { kind, file, line: ident.span().start().line, name: ident.to_string(), vis: vis_of(vis, module, parent_mod), unsure };
            match it {
                Item::Fn(f) => {
                    self.ws_fn_names.insert(f.sig.ident.to_string());
                    let id = self.add_def(scope, &[Ns::Val], mk(DK::Fn, &f.sig.ident, &f.vis));
                    self.fn_sigs.insert(id, sig_of(&f.sig, vis_of(&f.vis, module, parent_mod), scope, &Bounds::new()));
                }
                Item::Struct(s) => {
                    let ns: &[Ns] = if matches!(s.fields, syn::Fields::Named(_)) { &[Ns::Ty] } else { &[Ns::Ty, Ns::Val] };
                    let id = self.add_def(scope, ns, mk(DK::Struct, &s.ident, &s.vis));
                    let fs = s.fields.iter().filter_map(|f| f.ident.as_ref().map(|i| i.to_string())).collect();
                    self.fields.insert((id, usize::MAX), fs);
                    let mut bounds = Bounds::new();
                    bounds_of(&s.generics, &mut bounds);
                    let bounds = std::rc::Rc::new(bounds);
                    for f in &s.fields {
                        if let Some(i) = &f.ident {
                            self.field_types.insert((id, i.to_string()), Written { ty: std::rc::Rc::new(f.ty.clone()), scope, bounds: bounds.clone() });
                        }
                    }
                }
                Item::Enum(e) => {
                    let vs = e.variants.iter().map(|v| (v.ident.to_string(), v.ident.span().start().line)).collect();
                    let id = self.add_def(scope, &[Ns::Ty], mk(DK::Enum(vs), &e.ident, &e.vis));
                    for (i, v) in e.variants.iter().enumerate() {
                        let fs = v.fields.iter().filter_map(|f| f.ident.as_ref().map(|i| i.to_string())).collect();
                        self.fields.insert((id, i), fs);
                    }
                }
                Item::Union(u) => {
                    self.add_def(scope, &[Ns::Ty], mk(DK::Union, &u.ident, &u.vis));
                }
                Item::Trait(t) => {
                    let its = t
                        .items
                        .iter()
                        .filter_map(|ti| match ti {
                            syn::TraitItem::Fn(f) => {
                                self.ws_fn_names.insert(f.sig.ident.to_string());
                                Some((f.sig.ident.to_string(), f.sig.ident.span().start().line))
                            }
                            syn::TraitItem::Const(c) => Some((c.ident.to_string(), c.ident.span().start().line)),
                            _ => None,
                        })
                        .collect();
                    let id = self.add_def(scope, &[Ns::Ty], mk(DK::Trait(its), &t.ident, &t.vis));
                    let mut outer = Bounds::new();
                    bounds_of(&t.generics, &mut outer);
                    let listed = t.items.iter().filter(|ti| matches!(ti, syn::TraitItem::Fn(_) | syn::TraitItem::Const(_)));
                    for (i, ti) in listed.enumerate() {
                        if let syn::TraitItem::Fn(f) = ti {
                            self.trait_sigs.insert((id, i), sig_of(&f.sig, Vis::Pub, scope, &outer));
                        }
                    }
                }
                Item::TraitAlias(t) => {
                    self.add_def(scope, &[Ns::Ty], mk(DK::Trait(vec![]), &t.ident, &t.vis));
                }
                Item::Type(t) => {
                    let k = match type_path(&t.ty) {
                        Some((p, false)) if t.generics.params.is_empty() => DK::Alias(p, scope),
                        _ => DK::Alias(vec![], scope),
                    };
                    self.add_def(scope, &[Ns::Ty], mk(k, &t.ident, &t.vis));
                }
                Item::Const(c) => {
                    if c.ident != "_" {
                        self.add_def(scope, &[Ns::Val], mk(DK::Const, &c.ident, &c.vis));
                    }
                }
                Item::Static(s) => {
                    self.add_def(scope, &[Ns::Val], mk(DK::Static, &s.ident, &s.vis));
                }
                Item::ForeignMod(fm) => {
                    for fi in &fm.items {
                        if let syn::ForeignItem::Fn(f) = fi {
                            self.add_def(scope, &[Ns::Val], mk(DK::Fn, &f.sig.ident, &f.vis));
                        }
                    }
                }
                Item::Mod(m) => {
                    let name = m.ident.to_string();
                    let child = self.new_scope(None, Some(module), false, krate);
                    self.add_def(scope, &[Ns::Ty], mk(DK::Mod(child), &m.ident, &m.vis));
                    let path_attr = m.attrs.iter().find(|a| a.path().is_ident("path")).and_then(|a| match &a.meta {
                        syn::Meta::NameValue(nv) => match &nv.value {
                            Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) => Some(s.value()),
                            _ => None,
                        },
                        _ => None,
                    });
                    if let Some((_, content)) = &m.content {
                        let items = std::rc::Rc::new(content.clone());
                        let cd = child_dir.join(&name);
                        self.module_items.push((child, file, items.clone()));
                        self.collect(child, file, &items, &cd, file_dir, unsure);
                    } else {
                        let (cand, is_modrs): (Vec<PathBuf>, bool) = match &path_attr {
                            Some(p) => (vec![file_dir.join(p)], true),
                            None => (vec![child_dir.join(format!("{name}.rs")), child_dir.join(&name).join("mod.rs")], false),
                        };
                        let pkg_dir = self.krates[krate].pkg_dir.clone();
                        let mut loaded = false;
                        for (k, cp) in cand.iter().enumerate() {
                            if !self.root.join(norm(cp)).is_file() {
                                continue;
                            }
                            if !norm(cp).starts_with(&pkg_dir) || (pkg_dir.as_os_str().is_empty() && norm(cp).starts_with("..")) {
                                break; // 패키지 밖 파일: rust-analyzer 도 풀지 못한다 — 모른다고 둔다
                            }
                            loaded = true;
                            if let Some(fi) = self.load(cp) {
                                if let Some(ast) = self.files[fi].ast.clone() {
                                    let fdir = norm(cp).parent().map(Path::to_path_buf).unwrap_or_default();
                                    let cdir = if is_modrs || k == 1 { fdir.clone() } else { fdir.join(&name) };
                                    let items = std::rc::Rc::new(ast.items.clone());
                                    self.module_items.push((child, fi, items.clone()));
                                    self.collect(child, fi, &items, &cdir, &fdir, unsure);
                                }
                            }
                            break;
                        }
                        if !loaded {
                            self.scopes[child].opaque = true;
                        }
                    }
                }
                Item::Use(u) => {
                    let mut flat = vec![];
                    flatten_use(&u.tree, &mut vec![], &mut flat);
                    let vis = vis_of(&u.vis, module, parent_mod);
                    let lead = u.leading_colon.is_some();
                    for (segs, bind, glob, _) in flat {
                        if glob {
                            self.scopes[scope].globs.push(Glob { segs, lead, vis: vis.clone() });
                        } else if let Some(b) = bind {
                            if b == "_" {
                                continue;
                            }
                            if unsure {
                                self.scopes[scope].maybe.insert(b.clone());
                            }
                            self.scopes[scope].imports.push(Imp { segs, lead, bind: b, vis: vis.clone() });
                        }
                    }
                }
                Item::ExternCrate(_) => {}
                Item::Impl(im) => {
                    let mut items = vec![];
                    let mut outer = Bounds::new();
                    bounds_of(&im.generics, &mut outer);
                    for ii in &im.items {
                        match ii {
                            syn::ImplItem::Fn(f) if cfg_of(&f.attrs, &feats) != Tri::F => {
                                self.ws_fn_names.insert(f.sig.ident.to_string());
                                if !unsure {
                                    let vis = vis_of(&f.vis, module, parent_mod);
                                    self.impl_sigs.insert((self.impls.len(), items.len()), sig_of(&f.sig, vis, scope, &outer));
                                }
                                items.push((f.sig.ident.to_string(), f.sig.ident.span().start().line, true));
                            }
                            syn::ImplItem::Const(c) if cfg_of(&c.attrs, &feats) != Tri::F => items.push((c.ident.to_string(), c.ident.span().start().line, false)),
                            _ => {}
                        }
                    }
                    if !unsure {
                        self.impls.push(ImplInfo {
                            scope,
                            self_path: type_path(&im.self_ty),
                            generics: generic_names(&im.generics),
                            trait_path: im.trait_.as_ref().map(|t| (path_segs(&t.1), t.1.leading_colon.is_some())),
                            items,
                            file,
                        });
                    }
                }
                Item::Macro(m) => {
                    if m.mac.path.is_ident("macro_rules") {
                        if let Some(id) = &m.ident {
                            let frags = macro_frag_rules(&m.mac.tokens);
                            let mut all = HashSet::new();
                            macro_idents(&m.mac.tokens, &mut all);
                            let defines = ["fn", "struct", "enum", "const", "static", "mod", "trait", "type", "use", "macro_rules", "impl", "union", "ident", "tt"].iter().any(|k| all.contains(*k));
                            *self.macro_defines.entry(id.to_string()).or_insert(false) |= defines;
                            self.macro_rules.entry(id.to_string()).or_default().extend(frags);
                        }
                    } else if self.macro_may_define(&m.mac) {
                        // 매크로가 만들 수 있는 이름은 모른다고 둔다
                        let mut names = HashSet::new();
                        macro_idents(&m.mac.tokens, &mut names);
                        self.scopes[scope].maybe.extend(names);
                    }
                }
                _ => {}
            }
        }
    }

    /// 이 매크로 부름이 이름(항목)을 만들 수 있나. 표준 식 매크로 · json! · 항목을 안 만드는 작업 공간 매크로는 아니다.
    fn macro_may_define(&self, m: &syn::Macro) -> bool {
        let n = m.path.segments.last().map(|x| x.ident.to_string()).unwrap_or_default();
        match self.macro_defines.get(&n) {
            Some(d) => *d,
            None => !(STD_MACROS.contains(&n.as_str()) || n == "json"),
        }
    }

    // ── 풀이 ──

    /// home = 이름이 있는 범위의 크레이트. 처음 묻는 쪽이 다른 크레이트면 `pub` 만 보인다 — 글롭을 여러 번 거쳐도 그렇다.
    /// 같은 크레이트 안에서는 그 글롭이 있는 모듈에 보이는가로 가린다(남의 사적 use 를 처음 묻는 쪽 눈으로 보면 고리가 생긴다).
    fn visible(&self, vis: &Vis, home: usize, from: Viewer) -> bool {
        let (from, origin) = from;
        match vis {
            Vis::Pub => true,
            _ if origin != home => false,
            Vis::Crate => self.scopes[from].krate == home,
            Vis::In(m) => {
                let mut cur = Some(self.scopes[from].module);
                while let Some(c) = cur {
                    if c == *m {
                        return true;
                    }
                    cur = self.scopes[c].parent.map(|p| self.scopes[p].module);
                }
                false
            }
        }
    }

    fn lookup_local(&self, scope: ScopeId, name: &str, ns: Ns, from: Option<Viewer>, depth: usize) -> Res {
        if depth > 40 {
            return Res::Unknown;
        }
        let key = (scope, name.to_string(), ns, from);
        if let Some(v) = self.memo.borrow().get(&key) {
            return v.clone().unwrap_or(Res::Unknown); // None = 도는 중(고리)
        }
        self.memo.borrow_mut().insert(key.clone(), None);
        let r = self.lookup_local_inner(scope, name, ns, from, depth);
        self.memo.borrow_mut().insert(key, Some(r.clone()));
        r
    }

    fn lookup_local_inner(&self, scope: ScopeId, name: &str, ns: Ns, from: Option<Viewer>, depth: usize) -> Res {
        let sc = &self.scopes[scope];
        if sc.opaque || sc.maybe.contains(name) {
            return Res::Unknown;
        }
        // 1. 이 범위의 항목
        if let Some(ids) = sc.names.get(&(name.to_string(), ns)) {
            let ids: Vec<DefId> = ids.iter().copied().filter(|d| from.is_none_or(|f| self.visible(&self.defs[*d].vis, sc.krate, f))).collect();
            if ids.len() == 1 && !self.defs[ids[0]].unsure {
                return Res::Def(ids[0]);
            }
            if !ids.is_empty() {
                return Res::Unknown;
            }
        }
        // 2. 이름을 찍은 use
        let mut found: Vec<Res> = vec![];
        for imp in sc.imports.iter().filter(|i| i.bind == name) {
            if let Some(f) = from {
                if !self.visible(&imp.vis, sc.krate, f) {
                    continue;
                }
            }
            let r = self.resolve(scope, &imp.segs, imp.lead, ns, None, depth + 1);
            match r {
                Res::Absent => {}
                other => found.push(other),
            }
        }
        if !found.is_empty() {
            found.dedup();
            return if found.len() == 1 { found.pop().unwrap() } else { Res::Unknown };
        }
        // 3. 글롭
        let mut defs: Vec<Res> = vec![];
        let mut unsure = false;
        // 크레이트 이름을 찾는 중이면 다른 크레이트에서 시작하는 글롭은 보지 않는다 — `use other::m::*` 의 첫 조각 `other` 를 풀려고
        // 같은 글롭을 다시 보면 고리가 되어 '모름'이 되고, 그 범위의 `other::…` 경로가 모두 안 풀렸다
        let seeking_crate = ns == Ns::Ty && self.is_crate_name(sc.krate, name);
        for g in &sc.globs {
            if let Some(f) = from {
                if !self.visible(&g.vis, sc.krate, f) {
                    continue;
                }
            }
            if seeking_crate && (g.lead || g.segs.first().is_some_and(|s| self.crate_rooted(scope, s))) {
                continue;
            }
            let target = self.resolve(scope, &g.segs, g.lead, Ns::Ty, None, depth + 1);
            match target {
                Res::Def(d) => match &self.defs[d].kind {
                    DK::Mod(s) => match self.lookup_local(*s, name, ns, Some((self.scopes[scope].module, from.map_or(sc.krate, |f| f.1))), depth + 1) {
                        Res::Absent => {}
                        Res::Ext | Res::Unknown => unsure = true,
                        r => defs.push(r),
                    },
                    DK::Enum(vs) => {
                        if let Some(i) = vs.iter().position(|v| v.0 == name) {
                            defs.push(Res::Variant(d, i));
                        }
                    }
                    _ => unsure = true,
                },
                _ => unsure = true,
            }
        }
        defs.dedup();
        if unsure {
            return Res::Unknown;
        }
        match defs.len() {
            0 => Res::Absent,
            1 => defs.pop().unwrap(),
            _ => Res::Unknown,
        }
    }

    fn is_crate_name(&self, krate: usize, name: &str) -> bool {
        let k = &self.krates[krate];
        k.deps.contains_key(name) || k.ext.contains(name) || matches!(name, "std" | "core" | "alloc")
    }

    /// 글롭 경로의 첫 조각이 크레이트를 가리키나(이 범위에 같은 이름의 항목 · use 가 없는 크레이트 이름)
    fn crate_rooted(&self, scope: ScopeId, first: &str) -> bool {
        let sc = &self.scopes[scope];
        self.is_crate_name(sc.krate, first) && !sc.names.contains_key(&(first.to_string(), Ns::Ty)) && !sc.imports.iter().any(|i| i.bind == first)
    }

    fn lookup_scoped(&self, scope: ScopeId, name: &str, ns: Ns, depth: usize) -> Res {
        let r = self.lookup_local(scope, name, ns, None, depth);
        if r != Res::Absent {
            return r;
        }
        let sc = &self.scopes[scope];
        if sc.is_block {
            return self.lookup_scoped(sc.parent.unwrap(), name, ns, depth + 1);
        }
        if ns == Ns::Ty {
            let k = &self.krates[sc.krate];
            if let Some(&c) = k.deps.get(name) {
                return Res::Def(self.crate_def(c));
            }
            if k.ext.contains(name) || matches!(name, "std" | "core" | "alloc") {
                return Res::Ext;
            }
        }
        Res::Unknown // 표준 프렐류드 · 모르는 이름
    }

    fn crate_def(&self, c: usize) -> DefId {
        // 크레이트 뿌리 모듈을 가리키는 Def 는 krate 만들 때 넣어 둔다(defs 의 끝쪽)
        self.krate_defs()[c]
    }

    fn krate_defs(&self) -> Vec<DefId> {
        self.defs.iter().enumerate().filter(|(_, d)| d.name.starts_with("<crate:")).map(|(i, _)| i).collect()
    }

    /// 경로 풀기. use 경로와 식 안 경로는 첫 조각 규칙이 같다(2018 이후 균일 경로).
    fn resolve(&self, scope: ScopeId, segs: &[String], lead: bool, ns: Ns, ctx: Option<&Ctx>, depth: usize) -> Res {
        if segs.is_empty() || depth > 40 {
            return Res::Unknown;
        }
        let module = self.scopes[scope].module;
        let krate = self.scopes[scope].krate;
        let first = segs[0].as_str();
        let (mut cur, start) = if lead {
            match self.krates[krate].deps.get(first) {
                Some(&c) => (Res::Def(self.crate_def(c)), 1),
                None => return Res::Ext,
            }
        } else {
            match first {
                "crate" => (Res::Def(self.mod_def(self.krates[krate].root)), 1),
                "self" => (Res::Def(self.mod_def(module)), 1),
                "super" => {
                    let mut m = module;
                    let mut k = 0;
                    while k < segs.len() && segs[k] == "super" {
                        match self.scopes[m].parent {
                            Some(p) => m = self.scopes[p].module,
                            None => return Res::Unknown,
                        }
                        k += 1;
                    }
                    (Res::Def(self.mod_def(m)), k)
                }
                "Self" => match ctx.and_then(|c| c.self_ty) {
                    Some(d) => (Res::Def(d), 1),
                    None => return Res::Unknown,
                },
                _ => {
                    if ctx.is_some_and(|c| c.generics.contains(first)) {
                        return Res::Unknown;
                    }
                    if segs.len() == 1 {
                        return self.lookup_scoped(scope, first, ns, depth + 1);
                    }
                    (self.lookup_scoped(scope, first, Ns::Ty, depth + 1), 1)
                }
            }
        };
        if start >= segs.len() {
            // 경로가 모듈 자체(crate · self · super)
            return if ns == Ns::Ty { cur } else { Res::Absent };
        }
        for (i, seg) in segs.iter().enumerate().skip(start) {
            let last = i + 1 == segs.len();
            let want = if last { ns } else { Ns::Ty };
            cur = self.step(cur, seg, want, last, depth + 1);
            match cur {
                Res::Def(_) | Res::Variant(..) | Res::Assoc(..) | Res::TraitItem(..) => {}
                _ => return cur,
            }
            if !last && !matches!(cur, Res::Def(_)) {
                return Res::Unknown;
            }
        }
        cur
    }

    fn mod_def(&self, scope: ScopeId) -> DefId {
        *self.mod_defs.get(&scope).expect("모듈 정의")
    }

    fn step(&self, cur: Res, seg: &str, ns: Ns, last: bool, depth: usize) -> Res {
        let Res::Def(d) = cur else {
            return if cur == Res::Ext { Res::Ext } else { Res::Unknown };
        };
        match &self.defs[d].kind {
            DK::Mod(s) => self.lookup_local(*s, seg, ns, None, depth + 1),
            DK::Enum(vs) => {
                if let Some(i) = vs.iter().position(|v| v.0 == seg) {
                    return Res::Variant(d, i);
                }
                if last && ns == Ns::Val {
                    self.assoc_of(d, seg)
                } else {
                    Res::Unknown
                }
            }
            DK::Struct | DK::Union => {
                if last && ns == Ns::Val {
                    self.assoc_of(d, seg)
                } else {
                    Res::Unknown
                }
            }
            DK::Alias(p, sc) => {
                if p.is_empty() {
                    return Res::Unknown;
                }
                let t = self.resolve(*sc, p, false, Ns::Ty, None, depth + 1);
                match t {
                    Res::Def(td) if !matches!(self.defs[td].kind, DK::Alias(..) | DK::Mod(_)) => self.step(Res::Def(td), seg, ns, last, depth + 1),
                    Res::Ext => Res::Ext,
                    _ => Res::Unknown,
                }
            }
            DK::Trait(its) => match its.iter().position(|x| x.0 == seg) {
                Some(i) => Res::TraitItem(d, i),
                None => Res::Unknown,
            },
            _ => Res::Unknown,
        }
    }

    fn assoc_of(&self, ty: DefId, name: &str) -> Res {
        let Some(v) = self.assoc.get(&(ty, name.to_string())) else { return Res::Unknown };
        let inherent: Vec<&(usize, usize)> = v.iter().filter(|(im, _)| self.impls[*im].trait_path.is_none()).collect();
        if inherent.len() == 1 {
            return Res::Assoc(inherent[0].0, inherent[0].1);
        }
        if inherent.len() > 1 {
            return Res::Unknown;
        }
        // 트레잇 impl 하나뿐인 이름으로 `Type::f()` 를 단정하는 짐작은 꺼 둔다(core 의 포괄 impl 이 불리는 자리에서 틀림 —
        // indexmap 에서 1곳). 그 자리는 물어볼 지점으로 남아 rust-analyzer 가 답한다. RSYN_TRAIT_ASSOC=1 이면 켠다.
        if v.len() == 1 && std::env::var_os("RSYN_TRAIT_ASSOC").is_some() {
            return Res::Assoc(v[0].0, v[0].1);
        }
        Res::Unknown
    }

    /// 결과 → (정의 파일, 정의 줄, 이름). 모듈은 내지 않는다(채점표도 모듈은 뺀다).
    fn target(&self, r: &Res) -> Option<(usize, usize, String)> {
        match r {
            Res::Def(d) => {
                let def = &self.defs[*d];
                if matches!(def.kind, DK::Mod(_)) || def.name.starts_with("<crate:") {
                    return None;
                }
                Some((def.file, def.line, def.name.clone()))
            }
            Res::Variant(d, i) => {
                let DK::Enum(vs) = &self.defs[*d].kind else { return None };
                Some((self.defs[*d].file, vs[*i].1, vs[*i].0.clone()))
            }
            Res::Assoc(im, it) => {
                let x = &self.impls[*im];
                Some((x.file, x.items[*it].1, x.items[*it].0.clone()))
            }
            _ => None,
        }
    }
}

// macro_rules 규칙마다 조각 종류($x:expr 의 expr) 목록. 규칙의 짝 맞춤 모양이 "$a:k , $b:k" 꼴일 때만.
fn macro_frag_rules(ts: &TokenStream) -> Vec<Vec<String>> {
    let toks: Vec<TokenTree> = ts.clone().into_iter().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < toks.len() {
        if let TokenTree::Group(g) = &toks[i] {
            // 짝 맞춤 → '=>' → 본문
            let mut frags = vec![];
            let inner: Vec<TokenTree> = g.stream().into_iter().collect();
            let mut ok = true;
            let mut j = 0;
            while j < inner.len() {
                match (&inner.get(j), &inner.get(j + 1), &inner.get(j + 2)) {
                    (Some(TokenTree::Punct(d)), Some(TokenTree::Ident(_)), Some(TokenTree::Punct(c))) if d.as_char() == '$' && c.as_char() == ':' => {
                        if let Some(TokenTree::Ident(k)) = inner.get(j + 3) {
                            frags.push(k.to_string());
                            j += 4;
                            if let Some(TokenTree::Punct(p)) = inner.get(j) {
                                if p.as_char() == ',' {
                                    j += 1;
                                    continue;
                                }
                            }
                            if j < inner.len() {
                                ok = false;
                                break;
                            }
                            continue;
                        }
                        ok = false;
                        break;
                    }
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            out.push(if ok { frags } else { vec!["?".into()] });
            // '=>' 와 본문 건너뛰기
            i += 1;
            while i < toks.len() && !matches!(&toks[i], TokenTree::Group(_)) {
                i += 1;
            }
            i += 1; // 본문
            while i < toks.len() && matches!(&toks[i], TokenTree::Punct(p) if p.as_char() == ';') {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out
}

// ───────────────────────── 걷기(부름 지점 내기) ─────────────────────────

#[derive(Clone, Default)]
struct Ctx {
    self_ty: Option<DefId>,
    generics: HashSet<String>,
}

#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Row {
    from: usize,
    line: usize,
    def_file: usize,
    name: String,
}

/// 줄의 종류는 문법 나무의 자리로 정한다(줄 글자에 `이름(` 이 있는지로 정하면 match 패턴 `Ast::Flags(ref x) =>` ·
/// 필드 초기화 `span: span(..)` 의 필드까지 부름이 된다).
#[derive(Clone, Copy, PartialEq)]
enum Pos {
    /// 부름 식의 함수 자리에서 함수 · 연관 함수로 풀림
    Call,
    /// 부름 식의 함수 자리에서 튜플 구조체 · 변형으로 풀림(`Ast::Literal(x)`). 값을 만들 뿐 코드가 돌지 않아
    /// 부름 선으로 그리지 않는다(use) — Go 구조체 글자를 안 그리는 것과 같은 기준. 알림 숫자로는 따로 센다.
    Ctor,
    /// 그 밖: 패턴 · 필드 · 경로 앞 마디(타입) · 값으로 쓴 함수 · use
    Other,
}

#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Site {
    from: usize,
    line: usize,
    col: usize,
    name: String,
    tag: &'static str,
}

struct Walker<'w> {
    w: &'w World,
    file: usize,
    scope: ScopeId,
    ctx: Ctx,
    locals: Vec<HashSet<String>>,
    in_trait: bool,
    rows: BTreeSet<Row>,
    /// rows 가운데 부름 자리 · 만들기 자리에서 낸 줄(같은 줄이 둘 다면 부름)
    /// 부름 줄마다 닿은 정의 줄(한 줄에서 같은 이름의 정의 둘을 부르면 둘)
    def_lines: HashMap<Row, BTreeSet<usize>>,
    calls: BTreeSet<Row>,
    ctors: BTreeSet<Row>,
    sites: BTreeSet<Site>,
    e8: BTreeSet<(usize, usize, DefId, String, &'static str)>,
    feats: HashSet<String>,
    std_macros: HashSet<&'static str>,
    /// 짐작 줄(받는 값의 적힌 타입으로 푼 메서드 부름)
    guesses: BTreeSet<Row>,
    /// 지역 값의 타입(모르면 None — 가리기), 안에서 밖으로
    vars: Vec<HashMap<String, Option<Ty>>>,
    /// 함수 몸의 시작(vars 의 자리) — 안쪽 함수는 바깥 지역을 못 본다
    barriers: Vec<usize>,
    bounds: Bounds,
    cur_trait: Option<DefId>,
}

#[derive(Default)]
struct Locals(HashSet<String>);
impl<'a> Visit<'a> for Locals {
    fn visit_pat_ident(&mut self, p: &'a syn::PatIdent) {
        self.0.insert(p.ident.to_string());
        visit::visit_pat_ident(self, p);
    }
    fn visit_macro(&mut self, m: &'a syn::Macro) {
        // 매크로 인자 안의 let · 클로저 묶음도 모은다(보수적으로)
        if let Ok(es) = Punctuated::<Expr, Token![,]>::parse_terminated.parse2(m.tokens.clone()) {
            for e in &es {
                self.visit_expr(e);
            }
        }
    }
}

fn split_commas(ts: TokenStream) -> Vec<TokenStream> {
    let mut out = vec![];
    let mut cur = vec![];
    for t in ts {
        if let TokenTree::Punct(p) = &t {
            if p.as_char() == ',' {
                out.push(cur.drain(..).collect());
                continue;
            }
        }
        cur.push(t);
    }
    if !cur.is_empty() {
        out.push(cur.into_iter().collect());
    }
    out
}

impl<'w> Walker<'w> {
    fn local(&self, n: &str) -> bool {
        self.locals.iter().any(|s| s.contains(n))
    }

    fn emit(&mut self, line: usize, r: &Res, pos: Pos) {
        if let Some((f, def_line, name)) = self.w.target(r) {
            let row = Row { from: self.file, line, def_file: f, name };
            match pos {
                Pos::Call => {
                    self.def_lines.entry(row.clone()).or_default().insert(def_line);
                    self.calls.insert(row.clone());
                }
                Pos::Ctor => {
                    self.ctors.insert(row.clone());
                }
                Pos::Other => {}
            }
            self.rows.insert(row);
        }
    }

    /// 경로 하나(식 · 패턴 · 타입 · 구조체 글자)를 풀어 줄을 낸다.
    fn path(&mut self, p: &syn::Path, ns: Ns, is_call: bool) {
        let segs = path_segs(p);
        if segs.is_empty() {
            return;
        }
        let lead = p.leading_colon.is_some();
        if segs.len() == 1 && !lead && (self.local(&segs[0]) || self.ctx.generics.contains(&segs[0])) {
            // 지역 이름은 함수 전체에서 범위 없이 모은 것이라, `if let Some(pad) = pad(x)` 처럼 몸 안에서만 묶이는 이름과 같은 함수 부름도
            // 여기 걸린다. 부름 자리이고 같은 이름의 작업 공간 함수가 있으면 문법으로 긋지 말고 엔진에 묻는다
            // (지역이 맞으면 답이 같은 파일이라 선이 안 생기고, 엔진이 없으면 지금처럼 긋지 않는다).
            if is_call && self.local(&segs[0]) && self.w.ws_fn_names.contains(&segs[0]) {
                let id = &p.segments[0].ident;
                self.sites.insert(Site { from: self.file, line: id.span().start().line, col: id.span().start().column, name: segs[0].clone(), tag: "path-unresolved" });
            }
            return;
        }
        if self.in_trait && segs[0] == "Self" {
            if is_call {
                let last = p.segments.last().unwrap();
                self.sites.insert(Site { from: self.file, line: last.ident.span().start().line, col: last.ident.span().start().column, name: segs.last().unwrap().clone(), tag: "self-in-trait" });
            }
            return;
        }
        let r = self.w.resolve(self.scope, &segs, lead, ns, Some(&self.ctx), 0);
        let last = p.segments.last().unwrap();
        let line = last.ident.span().start().line;
        match &r {
            Res::TraitItem(d, _) => {
                self.e8.insert((self.file, line, *d, segs.last().unwrap().clone(), if is_call { "call" } else { "use" }));
                if is_call {
                    self.sites.insert(Site { from: self.file, line, col: last.ident.span().start().column, name: segs.last().unwrap().clone(), tag: "trait-path" });
                }
            }
            Res::Def(_) | Res::Variant(..) | Res::Assoc(..) => {
                let pos = match &r {
                    _ if !is_call => Pos::Other,
                    Res::Variant(..) => Pos::Ctor,
                    Res::Def(d) if matches!(self.w.defs[*d].kind, DK::Struct | DK::Union | DK::Enum(_) | DK::Alias(..)) => Pos::Ctor,
                    _ => Pos::Call,
                };
                self.emit(line, &r, pos)
            }
            _ => {
                if is_call && self.w.ws_fn_names.contains(segs.last().unwrap()) {
                    self.sites.insert(Site { from: self.file, line, col: last.ident.span().start().column, name: segs.last().unwrap().clone(), tag: "path-unresolved" });
                }
            }
        }
        // 앞 조각 가운데 타입(구조체 · 열거형 · 트레잇)도 쓰임이다
        for k in 1..segs.len() {
            if segs[k - 1] == "Self" || segs[k - 1] == "crate" || segs[k - 1] == "self" || segs[k - 1] == "super" {
                continue;
            }
            let pr = self.w.resolve(self.scope, &segs[..k], lead, Ns::Ty, Some(&self.ctx), 0);
            if let Res::Def(d) = pr {
                if matches!(self.w.defs[d].kind, DK::Struct | DK::Enum(_) | DK::Union | DK::Trait(_)) {
                    self.emit(p.segments[k - 1].ident.span().start().line, &pr, Pos::Other);
                }
            }
        }
    }

    /// 구조체 글자 · 패턴의 필드 → 필드 정의(구조체 · 열거형 파일). 구조체가 확실하고 필드가 있을 때만.
    fn field_rows(&mut self, p: &syn::Path, names: &[(String, usize)]) {
        let segs = path_segs(p);
        let r = if segs.len() == 1 && segs[0] == "Self" {
            match self.ctx.self_ty {
                Some(d) => Res::Def(d),
                None => return,
            }
        } else {
            if segs.len() == 1 && self.ctx.generics.contains(&segs[0]) {
                return;
            }
            self.w.resolve(self.scope, &segs, p.leading_colon.is_some(), Ns::Ty, Some(&self.ctx), 0)
        };
        let (key, file) = match r {
            Res::Def(d) => match &self.w.defs[d].kind {
                DK::Struct => ((d, usize::MAX), self.w.defs[d].file),
                DK::Alias(..) => match self.w.alias_target(d) {
                    Some(t) if matches!(self.w.defs[t].kind, DK::Struct) => ((t, usize::MAX), self.w.defs[t].file),
                    _ => return,
                },
                _ => return,
            },
            Res::Variant(d, i) => ((d, i), self.w.defs[d].file),
            _ => return,
        };
        let Some(fs) = self.w.fields.get(&key) else { return };
        for (n, line) in names {
            if fs.contains(n) {
                self.rows.insert(Row { from: self.file, line: *line, def_file: file, name: n.clone() });
            }
        }
    }

    fn with_fn<F: FnOnce(&mut Self)>(&mut self, sig: &syn::Signature, sig_and_body: &dyn Fn(&mut Locals), f: F) {
        let mut l = Locals::default();
        sig_and_body(&mut l);
        self.locals.push(l.0);
        let saved = (self.ctx.generics.clone(), self.bounds.clone());
        self.ctx.generics.extend(generic_names(&sig.generics));
        bounds_of(&sig.generics, &mut self.bounds);
        self.barriers.push(self.vars.len());
        self.vars.push(HashMap::new());
        for a in &sig.inputs {
            if let syn::FnArg::Typed(t) = a {
                let ty = self.written(&t.ty);
                self.bind(&t.pat, ty);
            }
        }
        f(self);
        self.vars.pop();
        self.barriers.pop();
        (self.ctx.generics, self.bounds) = saved;
        self.locals.pop();
    }

    fn json_value(&mut self, ts: TokenStream) {
        let toks: Vec<TokenTree> = ts.into_iter().collect();
        if toks.is_empty() {
            return;
        }
        if toks.len() == 1 {
            if let TokenTree::Group(g) = &toks[0] {
                match g.delimiter() {
                    Delimiter::Brace => return self.json_object(g.stream()),
                    Delimiter::Bracket => return self.json_array(g.stream()),
                    _ => {}
                }
            }
            if let TokenTree::Ident(i) = &toks[0] {
                if i == "null" || i == "true" || i == "false" {
                    return;
                }
            }
        }
        if let Ok(e) = syn::parse2::<Expr>(toks.into_iter().collect()) {
            self.visit_expr(&e);
        }
    }

    fn json_array(&mut self, ts: TokenStream) {
        for part in split_commas(ts) {
            self.json_value(part);
        }
    }

    fn json_object(&mut self, ts: TokenStream) {
        for part in split_commas(ts) {
            let toks: Vec<TokenTree> = part.into_iter().collect();
            // 첫 ':'(앞이 ':' 이음이 아닌 홀로 ':')
            let mut at = None;
            for (i, t) in toks.iter().enumerate() {
                if let TokenTree::Punct(p) = t {
                    if p.as_char() == ':' && p.spacing() == Spacing::Alone {
                        let prev_joint = i > 0 && matches!(&toks[i - 1], TokenTree::Punct(q) if q.as_char() == ':' && q.spacing() == Spacing::Joint);
                        if !prev_joint {
                            at = Some(i);
                            break;
                        }
                    }
                }
            }
            let Some(at) = at else { continue };
            let key: TokenStream = toks[..at].iter().cloned().collect();
            if let [TokenTree::Group(g)] = &toks[..at] {
                if g.delimiter() == Delimiter::Parenthesis {
                    if let Ok(e) = syn::parse2::<Expr>(key) {
                        self.visit_expr(&e);
                    }
                }
            }
            self.json_value(toks[at + 1..].iter().cloned().collect());
        }
    }
}

impl<'a, 'w> Visit<'a> for Walker<'w> {
    fn visit_item(&mut self, i: &'a Item) {
        if cfg_of(item_attrs(i), &self.feats) != Tri::T {
            return;
        }
        visit::visit_item(self, i);
    }
    fn visit_item_mod(&mut self, _m: &'a syn::ItemMod) {} // 모듈은 따로 걷는다
    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        self.with_fn(&f.sig, &|l| l.visit_item_fn(f), |s| visit::visit_item_fn(s, f));
    }
    fn visit_impl_item(&mut self, i: &'a syn::ImplItem) {
        let attrs = match i {
            syn::ImplItem::Fn(f) => &f.attrs,
            syn::ImplItem::Const(c) => &c.attrs,
            syn::ImplItem::Type(t) => &t.attrs,
            syn::ImplItem::Macro(m) => &m.attrs,
            _ => return,
        };
        if cfg_of(attrs, &self.feats) != Tri::T {
            return;
        }
        visit::visit_impl_item(self, i);
    }
    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        self.with_fn(&f.sig, &|l| l.visit_impl_item_fn(f), |s| visit::visit_impl_item_fn(s, f));
    }
    fn visit_trait_item_fn(&mut self, f: &'a syn::TraitItemFn) {
        self.with_fn(&f.sig, &|l| l.visit_trait_item_fn(f), |s| visit::visit_trait_item_fn(s, f));
    }
    fn visit_item_impl(&mut self, im: &'a syn::ItemImpl) {
        let saved = self.ctx.clone();
        let outer = self.bounds.clone();
        bounds_of(&im.generics, &mut self.bounds);
        self.ctx.generics.extend(generic_names(&im.generics));
        self.ctx.self_ty = match type_path(&im.self_ty) {
            Some((p, lead)) if !(p.len() == 1 && self.ctx.generics.contains(&p[0])) => match self.w.resolve(self.scope, &p, lead, Ns::Ty, Some(&self.ctx), 0) {
                Res::Def(d) => match &self.w.defs[d].kind {
                    DK::Struct | DK::Enum(_) | DK::Union => Some(d),
                    DK::Alias(..) => self.w.alias_target(d),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        visit::visit_item_impl(self, im);
        self.ctx = saved;
        self.bounds = outer;
    }
    fn visit_item_trait(&mut self, t: &'a syn::ItemTrait) {
        let saved = (self.ctx.clone(), self.in_trait, self.cur_trait, self.bounds.clone());
        self.ctx.generics.extend(generic_names(&t.generics));
        bounds_of(&t.generics, &mut self.bounds);
        self.ctx.self_ty = None;
        self.in_trait = true;
        self.cur_trait = self.w.scopes[self.scope].names.get(&(t.ident.to_string(), Ns::Ty)).and_then(|v| v.iter().copied().find(|d| matches!(self.w.defs[*d].kind, DK::Trait(_))));
        visit::visit_item_trait(self, t);
        (self.ctx, self.in_trait, self.cur_trait, self.bounds) = saved;
    }
    fn visit_item_struct(&mut self, s: &'a syn::ItemStruct) {
        let saved = self.ctx.clone();
        self.ctx.generics.extend(generic_names(&s.generics));
        visit::visit_item_struct(self, s);
        self.ctx = saved;
    }
    fn visit_item_enum(&mut self, s: &'a syn::ItemEnum) {
        let saved = self.ctx.clone();
        self.ctx.generics.extend(generic_names(&s.generics));
        visit::visit_item_enum(self, s);
        self.ctx = saved;
    }
    fn visit_item_type(&mut self, s: &'a syn::ItemType) {
        let saved = self.ctx.clone();
        self.ctx.generics.extend(generic_names(&s.generics));
        visit::visit_item_type(self, s);
        self.ctx = saved;
    }
    fn visit_block(&mut self, b: &'a syn::Block) {
        let s = b.brace_token.span.open().start();
        let key = (self.file, s.line, s.column);
        let saved = self.scope;
        if let Some(&bs) = self.w.block_scopes.get(&key) {
            self.scope = bs;
        }
        self.vars.push(HashMap::new());
        visit::visit_block(self, b);
        self.vars.pop();
        self.scope = saved;
    }
    fn visit_stmt(&mut self, s: &'a syn::Stmt) {
        let attrs: &[syn::Attribute] = match s {
            syn::Stmt::Local(l) => &l.attrs,
            syn::Stmt::Item(i) => item_attrs(i),
            syn::Stmt::Expr(e, _) => expr_attrs(e),
            syn::Stmt::Macro(m) => &m.attrs,
        };
        if cfg_of(attrs, &self.feats) != Tri::T {
            // 켜졌는지 모르는 let 은 같은 이름을 가릴 수 있다
            if let syn::Stmt::Local(l) = s {
                self.shadow(&l.pat);
            }
            return;
        }
        // 사용자 매크로 문장은 건넨 이름을 다시 묶을 수 있다
        if let syn::Stmt::Macro(m) = s {
            let name = m.mac.path.segments.last().map(|x| x.ident.to_string()).unwrap_or_default();
            if self.w.macro_rules.contains_key(&name) || !(self.std_macros.contains(name.as_str()) || name == "json") {
                let mut named = HashSet::new();
                macro_idents(&m.mac.tokens, &mut named);
                for n in named {
                    if self.var(&n).is_some() {
                        self.set(n, None);
                    }
                }
            }
        }
        visit::visit_stmt(self, s);
    }
    fn visit_local(&mut self, l: &'a syn::Local) {
        // 첫 값 식은 새 이름이 묶이기 전의 범위로 읽는다(`let a = a.text();`)
        let ty = l.init.as_ref().and_then(|i| self.ty_of(&i.expr, 0));
        if let Some(i) = &l.init {
            self.visit_expr(&i.expr);
            if let Some((_, e)) = &i.diverge {
                self.visit_expr(e);
            }
        }
        self.visit_pat(&l.pat);
        self.bind(&l.pat, ty);
    }
    fn visit_expr_let(&mut self, l: &'a syn::ExprLet) {
        let ty = self.ty_of(&l.expr, 0);
        self.visit_expr(&l.expr);
        self.visit_pat(&l.pat);
        self.bind(&l.pat, ty);
    }
    fn visit_expr_if(&mut self, i: &'a syn::ExprIf) {
        self.vars.push(HashMap::new()); // `if let` 의 이름은 then 안에서만
        self.visit_expr(&i.cond);
        self.visit_block(&i.then_branch);
        self.vars.pop();
        if let Some((_, e)) = &i.else_branch {
            self.visit_expr(e);
        }
    }
    fn visit_expr_while(&mut self, x: &'a syn::ExprWhile) {
        self.vars.push(HashMap::new());
        visit::visit_expr_while(self, x);
        self.vars.pop();
    }
    fn visit_expr_for_loop(&mut self, x: &'a syn::ExprForLoop) {
        self.visit_expr(&x.expr);
        self.vars.push(HashMap::new());
        self.visit_pat(&x.pat);
        self.bind(&x.pat, None);
        self.visit_block(&x.body);
        self.vars.pop();
    }
    fn visit_expr_closure(&mut self, c: &'a syn::ExprClosure) {
        self.vars.push(HashMap::new());
        for p in &c.inputs {
            self.visit_pat(p);
            self.bind(p, None);
        }
        self.visit_return_type(&c.output);
        self.visit_expr(&c.body);
        self.vars.pop();
    }
    fn visit_expr_match(&mut self, m: &'a syn::ExprMatch) {
        let ty = self.ty_of(&m.expr, 0);
        self.visit_expr(&m.expr);
        for a in &m.arms {
            if cfg_of(&a.attrs, &self.feats) != Tri::T {
                continue;
            }
            self.vars.push(HashMap::new());
            self.visit_pat(&a.pat);
            self.bind(&a.pat, ty.clone());
            if let Some((_, g)) = &a.guard {
                self.visit_expr(g);
            }
            self.visit_expr(&a.body);
            self.vars.pop();
        }
    }
    fn visit_expr(&mut self, e: &'a Expr) {
        if cfg_of(expr_attrs(e), &self.feats) != Tri::T {
            return;
        }
        visit::visit_expr(self, e);
    }
    fn visit_expr_call(&mut self, c: &'a syn::ExprCall) {
        if let Expr::Path(p) = &*c.func {
            if p.qself.is_none() {
                self.path(&p.path, Ns::Val, true);
                for seg in &p.path.segments {
                    self.visit_path_arguments(&seg.arguments);
                }
            } else {
                visit::visit_expr_path(self, p);
            }
        } else {
            self.visit_expr(&c.func);
        }
        for a in &c.args {
            self.visit_expr(a);
        }
    }
    fn visit_expr_path(&mut self, p: &'a syn::ExprPath) {
        if p.qself.is_none() {
            self.path(&p.path, Ns::Val, false);
        }
        for seg in &p.path.segments {
            self.visit_path_arguments(&seg.arguments);
        }
        if let Some(q) = &p.qself {
            self.visit_type(&q.ty);
        }
    }
    fn visit_expr_method_call(&mut self, m: &'a syn::ExprMethodCall) {
        let name = m.method.to_string();
        if self.w.ws_fn_names.contains(&name) {
            let s = m.method.span().start();
            if let Some((def_file, _, _)) = self.ty_of(&m.receiver, 0).and_then(|t| self.w.method(&t, &name, self.scope)) {
                self.guesses.insert(Row { from: self.file, line: s.line, def_file, name: name.clone() });
            }
            self.sites.insert(Site { from: self.file, line: s.line, col: s.column, name, tag: "method" });
        }
        visit::visit_expr_method_call(self, m);
    }
    fn visit_expr_struct(&mut self, s: &'a syn::ExprStruct) {
        if s.qself.is_none() {
            self.path(&s.path, Ns::Ty, false);
            let names: Vec<(String, usize)> = s.fields.iter().filter_map(|f| match &f.member { syn::Member::Named(i) => Some((i.to_string(), i.span().start().line)), _ => None }).collect();
            self.field_rows(&s.path, &names);
        }
        for f in &s.fields {
            self.visit_expr(&f.expr);
        }
        if let Some(r) = &s.rest {
            self.visit_expr(r);
        }
    }
    fn visit_pat_tuple_struct(&mut self, p: &'a syn::PatTupleStruct) {
        if p.qself.is_none() {
            self.path(&p.path, Ns::Val, false);
        }
        for e in &p.elems {
            self.visit_pat(e);
        }
    }
    fn visit_pat_struct(&mut self, p: &'a syn::PatStruct) {
        if p.qself.is_none() {
            self.path(&p.path, Ns::Ty, false);
            let names: Vec<(String, usize)> = p.fields.iter().filter_map(|f| match &f.member { syn::Member::Named(i) => Some((i.to_string(), i.span().start().line)), _ => None }).collect();
            self.field_rows(&p.path, &names);
        }
        for f in &p.fields {
            self.visit_pat(&f.pat);
        }
    }
    fn visit_pat(&mut self, p: &'a Pat) {
        if let Pat::Path(pp) = p {
            if pp.qself.is_none() && pp.path.segments.len() > 1 {
                self.path(&pp.path, Ns::Val, false);
            }
            return;
        }
        visit::visit_pat(self, p);
    }
    fn visit_type_path(&mut self, t: &'a syn::TypePath) {
        if t.qself.is_none() {
            let segs = path_segs(&t.path);
            if !(segs[0] == "Self" || segs.len() == 1 && self.ctx.generics.contains(&segs[0])) {
                self.path(&t.path, Ns::Ty, false);
            }
        }
        for seg in &t.path.segments {
            self.visit_path_arguments(&seg.arguments);
        }
        if let Some(q) = &t.qself {
            self.visit_type(&q.ty);
        }
    }
    fn visit_item_use(&mut self, u: &'a syn::ItemUse) {
        let mut flat = vec![];
        flatten_use(&u.tree, &mut vec![], &mut flat);
        for (segs, _bind, glob, line) in flat {
            if glob || segs.is_empty() {
                continue;
            }
            let mut seen = HashSet::new();
            for ns in [Ns::Ty, Ns::Val] {
                let r = self.w.resolve(self.scope, &segs, u.leading_colon.is_some(), ns, None, 0);
                if let Some(t) = self.w.target(&r) {
                    if seen.insert(t.clone()) {
                        self.rows.insert(Row { from: self.file, line, def_file: t.0, name: t.2 });
                    }
                }
            }
        }
    }
    fn visit_macro(&mut self, m: &'a syn::Macro) {
        let name = m.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
        let user = self.w.macro_rules.get(&name);
        if user.is_none() && self.std_macros.contains(name.as_str()) {
            let parsed = Punctuated::<Expr, Token![,]>::parse_terminated.parse2(m.tokens.clone());
            match parsed {
                Ok(es) => {
                    for e in &es {
                        self.visit_expr(e);
                    }
                }
                Err(_) => {
                    // vec![x; n] · matches!(e, 패턴)
                    let p = |input: ParseStream| -> syn::Result<Expr> {
                        let e: Expr = input.parse()?;
                        let _: TokenStream = input.parse()?;
                        Ok(e)
                    };
                    if let Ok(e) = p.parse2(m.tokens.clone()) {
                        self.visit_expr(&e);
                    }
                }
            }
            return;
        }
        if user.is_none() && name == "json" {
            self.json_value(m.tokens.clone());
            return;
        }
        if let Some(rules) = user {
            // 규칙이 하나이고 "$a:k, $b:k" 꼴이면 expr 조각만 식으로 읽는다
            if rules.len() == 1 && !rules[0].iter().any(|k| k == "?") {
                let parts = split_commas(m.tokens.clone());
                if parts.len() == rules[0].len() {
                    for (k, part) in rules[0].iter().zip(parts) {
                        if k == "expr" {
                            if let Ok(e) = syn::parse2::<Expr>(part) {
                                self.visit_expr(&e);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// 블록 범위 미리 만들기: 블록 안 항목(use · fn · 구조체 …)이 있으면 범위를 하나 만든다.
struct BlockPre<'w> {
    w: &'w mut World,
    file: usize,
    stack: Vec<ScopeId>,
}

impl<'a, 'w> Visit<'a> for BlockPre<'w> {
    fn visit_item_mod(&mut self, _m: &'a syn::ItemMod) {}
    fn visit_block(&mut self, b: &'a syn::Block) {
        let items: Vec<Item> = b.stmts.iter().filter_map(|s| if let syn::Stmt::Item(i) = s { Some(i.clone()) } else { None }).collect();
        let mut pushed = false;
        let has_named = items.iter().any(|i| !matches!(i, Item::Macro(m) if m.mac.path.is_ident("macro_rules")));
        let has_macro_stmt = b.stmts.iter().any(|s| matches!(s, syn::Stmt::Macro(m) if self.w.macro_may_define(&m.mac)));
        if has_named || has_macro_stmt {
            let parent = *self.stack.last().unwrap();
            let module = self.w.scopes[parent].module;
            let krate = self.w.scopes[parent].krate;
            let bs = self.w.new_scope(Some(module), Some(parent), true, krate);
            let s = b.brace_token.span.open().start();
            self.w.block_scopes.insert((self.file, s.line, s.column), bs);
            let fdir = PathBuf::new();
            self.w.collect(bs, self.file, &items, &fdir, &fdir, false);
            // 문장 자리 매크로(예: re!(이름, …))가 만들 수 있는 이름
            for st in &b.stmts {
                if let syn::Stmt::Macro(m) = st {
                    if !self.w.macro_may_define(&m.mac) {
                        continue;
                    }
                    let mut names = HashSet::new();
                    macro_idents(&m.mac.tokens, &mut names);
                    self.w.scopes[bs].maybe.extend(names);
                }
            }
            self.stack.push(bs);
            pushed = true;
        }
        visit::visit_block(self, b);
        if pushed {
            self.stack.pop();
        }
    }
}

impl World {
    fn alias_target(&self, d: DefId) -> Option<DefId> {
        let DK::Alias(p, sc) = &self.defs[d].kind else { return None };
        if p.is_empty() {
            return None;
        }
        match self.resolve(*sc, p, false, Ns::Ty, None, 0) {
            Res::Def(t) if matches!(self.defs[t].kind, DK::Struct | DK::Enum(_) | DK::Union) => Some(t),
            _ => None,
        }
    }
}

// World 에 모듈 정의 표를 더한다(위 mod_def 가 쓴다)
impl World {
    fn build_mod_defs(&mut self) {
        let mut m = HashMap::new();
        for (i, d) in self.defs.iter().enumerate() {
            if let DK::Mod(s) = d.kind {
                m.entry(s).or_insert(i);
            }
        }
        self.mod_defs = m;
    }
}

const STD_MACROS: &[&str] = &[
    "format", "print", "println", "eprint", "eprintln", "write", "writeln", "panic", "assert", "assert_eq", "assert_ne", "debug_assert", "debug_assert_eq", "debug_assert_ne", "vec", "format_args", "unreachable", "todo", "unimplemented", "dbg", "matches",
];

fn main() {
    let t0 = std::time::Instant::now();
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("쓰는 법: code-lanes-rsyn <소스 뿌리> <출력 tsv> [--sites <지점 tsv>] [--e8 <트레잇 tsv>]");
        std::process::exit(2);
    }
    let opt = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let within = std::env::var_os("CODE_LANES_WITHIN").map(PathBuf::from);
    let o = read(Path::new(&args[1]), within.as_deref());
    std::fs::write(&args[2], &o.rows).expect("출력");
    if let Some(sp) = opt("--sites") {
        std::fs::write(sp, &o.sites).expect("지점 출력");
    }
    if let Some(ep) = opt("--e8") {
        std::fs::write(ep, &o.e8).expect("e8 출력");
    }
    eprintln!("{} · {:.3}초", o.stats, t0.elapsed().as_secs_f64());
}

/// 파일마다 낸 줄 모음을 합친다 — 한 파일이 여러 크레이트에 들어가면 모든 맥락이 같은 줄만
fn agreed(per_file: HashMap<usize, Vec<BTreeSet<Row>>>, file_krates: &HashMap<usize, HashSet<usize>>, dropped: &mut usize) -> BTreeSet<Row> {
    let mut rows: BTreeSet<Row> = BTreeSet::new();
    for (file, sets) in per_file {
        let multi = file_krates.get(&file).map_or(0, |s| s.len()) > 1;
        let mut all: BTreeSet<Row> = BTreeSet::new();
        for s in &sets {
            all.extend(s.iter().cloned());
        }
        if multi {
            // 맥락마다 낸 줄 모음이 다르면, 모든 맥락에 다 있는 줄만
            for r in all {
                let n = sets.iter().filter(|s| s.contains(&r)).count();
                if n == sets.len() || sets.iter().filter(|s| !s.is_empty()).count() == n {
                    rows.insert(r);
                } else {
                    *dropped += 1;
                }
            }
        } else {
            rows.extend(all);
        }
    }
    rows
}

/// 읽은 결과: 줄 TSV(쓴 파일 · 줄 · 정의 파일 · 이름 · 종류 call|use) · 물어볼 지점 TSV · 트레잇 TSV · 알림 한 줄
struct Out {
    rows: String,
    sites: String,
    e8: String,
    stats: String,
}

fn read(root: &Path, within: Option<&Path>) -> Out {
    let root = root.to_path_buf();
    let within = within.and_then(|p| std::fs::canonicalize(p).ok());
    let mut w = World {
        files: vec![],
        file_ix: HashMap::new(),
        scopes: vec![],
        defs: vec![],
        krates: vec![],
        impls: vec![],
        module_items: vec![],
        block_scopes: HashMap::new(),
        impl_self: vec![],
        assoc: HashMap::new(),
        memo: RefCell::new(HashMap::new()),
        ws_fn_names: HashSet::new(),
        macro_rules: HashMap::new(),
        macro_defines: HashMap::new(),
        root: root.clone(),
        within,
        mod_defs: HashMap::new(),
        fields: HashMap::new(),
        field_types: HashMap::new(),
        fn_sigs: HashMap::new(),
        impl_sigs: HashMap::new(),
        trait_sigs: HashMap::new(),
    };
    let (pkgs, unread) = find_pkgs(&root, w.within.as_deref());
    // 크레이트(대상)마다 뿌리 모듈
    let mut lib_of_pkg: HashMap<PathBuf, usize> = HashMap::new();
    let mut plan = vec![];
    for (pi, p) in pkgs.iter().enumerate() {
        for (t, is_lib) in &p.targets {
            let k = w.krates.len();
            let root_scope = w.new_scope(None, None, false, k);
            w.krates.push(Krate { root: root_scope, deps: HashMap::new(), ext: p.ext_deps.clone(), feats: p.features.clone(), lib_name: p.lib_name.clone(), is_lib: *is_lib, pkg_dir: p.dir.clone() });
            if *is_lib {
                lib_of_pkg.insert(p.dir.clone(), k);
            }
            plan.push((k, pi, t.clone()));
        }
    }
    // 크레이트 뿌리 Def(이름 "<crate:…>")
    for k in 0..w.krates.len() {
        let rs = w.krates[k].root;
        let name = format!("<crate:{}>", w.krates[k].lib_name);
        w.defs.push(Def { kind: DK::Mod(rs), file: 0, line: 0, name, vis: Vis::Pub, unsure: false });
    }
    for (k, pi, _) in &plan {
        let p = &pkgs[*pi];
        let mut deps = HashMap::new();
        for (ext, dir) in &p.path_deps {
            if let Some(&lk) = lib_of_pkg.get(dir) {
                deps.insert(ext.clone(), lk);
            }
        }
        if !w.krates[*k].is_lib {
            if let Some(&lk) = lib_of_pkg.get(&p.dir) {
                deps.insert(p.lib_name.clone(), lk);
            }
        }
        w.krates[*k].deps = deps;
    }
    for (k, _pi, t) in &plan {
        let Some(fi) = w.load(t) else { continue };
        let Some(ast) = w.files[fi].ast.clone() else { continue };
        let rs = w.krates[*k].root;
        let dir = t.parent().map(Path::to_path_buf).unwrap_or_default();
        let items = std::rc::Rc::new(ast.items.clone());
        w.module_items.push((rs, fi, items.clone()));
        w.collect(rs, fi, &items, &dir, &dir, false);
    }
    w.build_mod_defs();
    // 블록 범위
    let mods = w.module_items.clone();
    for (scope, file, items) in &mods {
        let mut pre = BlockPre { w: &mut w, file: *file, stack: vec![*scope] };
        for it in items.iter() {
            pre.visit_item(it);
        }
    }
    w.build_mod_defs();
    // impl 의 자기 타입 풀기 → (타입, 이름) 표
    for i in 0..w.impls.len() {
        let im = &w.impls[i];
        let sd = match &im.self_path {
            Some((p, lead)) if !(p.len() == 1 && im.generics.contains(&p[0])) => match w.resolve(im.scope, p, *lead, Ns::Ty, None, 0) {
                Res::Def(d) => match &w.defs[d].kind {
                    DK::Struct | DK::Enum(_) | DK::Union => Some(d),
                    DK::Alias(..) => w.alias_target(d),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        w.impl_self.push(sd);
    }
    w.memo.borrow_mut().clear();
    for i in 0..w.impls.len() {
        if let Some(d) = w.impl_self[i] {
            for (j, it) in w.impls[i].items.iter().enumerate() {
                w.assoc.entry((d, it.0.clone())).or_default().push((i, j));
            }
        }
    }
    // 걷기: 파일마다 모듈 맥락이 여럿이면(같은 파일을 두 크레이트가 씀) 모든 맥락이 같은 줄만 남긴다
    let mut per_file: HashMap<usize, Vec<BTreeSet<Row>>> = HashMap::new();
    let mut guessed: HashMap<usize, Vec<BTreeSet<Row>>> = HashMap::new();
    let mut sites: BTreeSet<Site> = BTreeSet::new();
    let (mut calls, mut ctors): (BTreeSet<Row>, BTreeSet<Row>) = (BTreeSet::new(), BTreeSet::new());
    let mut def_lines: HashMap<Row, BTreeSet<usize>> = HashMap::new();
    let mut e8 = BTreeSet::new();
    let std_macros: HashSet<&'static str> = STD_MACROS.iter().copied().collect();
    for (scope, file, items) in &mods {
        // 뿌리 밖 크레이트의 파일은 정의만 쓴다 — 그쪽 줄은 그쪽 Cargo 뿌리를 읽을 때 나온다
        if w.files[*file].rel.starts_with("../") {
            continue;
        }
        let k = w.scopes[*scope].krate;
        let mut wk = Walker { w: &w, file: *file, scope: *scope, ctx: Ctx::default(), locals: vec![], in_trait: false, rows: BTreeSet::new(), def_lines: HashMap::new(), calls: BTreeSet::new(), ctors: BTreeSet::new(), sites: BTreeSet::new(), e8: BTreeSet::new(), feats: w.krates[k].feats.clone(), std_macros: std_macros.clone(), guesses: BTreeSet::new(), vars: vec![HashMap::new()], barriers: vec![], bounds: Bounds::new(), cur_trait: None };
        for it in items.iter() {
            wk.visit_item(it);
        }
        per_file.entry(*file).or_default().push(wk.rows);
        guessed.entry(*file).or_default().push(wk.guesses);
        calls.extend(wk.calls);
        for (row, at) in wk.def_lines {
            def_lines.entry(row).or_default().extend(at);
        }
        ctors.extend(wk.ctors);
        sites.extend(wk.sites);
        e8.extend(wk.e8);
    }
    let mut dropped = 0usize;
    // 같은 파일이 서로 다른 크레이트에 들어갔는지: 파일의 맥락 크레이트 집합
    let mut file_krates: HashMap<usize, HashSet<usize>> = HashMap::new();
    for (scope, file, _) in &mods {
        file_krates.entry(*file).or_default().insert(w.scopes[*scope].krate);
    }
    let rows = agreed(per_file, &file_krates, &mut dropped);
    let guesses = agreed(guessed, &file_krates, &mut 0);
    let mut o = String::new();
    let (mut n_call, mut n_ctor) = (0, 0);
    for r in &rows {
        if r.from == r.def_file {
            continue;
        }
        let kind = if calls.contains(r) {
            n_call += 1;
            "call"
        } else if ctors.contains(r) {
            n_ctor += 1;
            "use" // 만들기는 부름 선이 아니다(Pos::Ctor)
        } else {
            "use"
        };
        let row = format!("{}\t{}\t{}\t{}\t{}", w.files[r.from].rel, r.line, w.files[r.def_file].rel, r.name, kind);
        // 한 줄이 같은 이름의 두 정의를 부르면(`A::new(B::new())`) 정의마다 한 줄씩
        match def_lines.get(r).filter(|_| kind == "call") {
            Some(at) => at.iter().for_each(|l| o.push_str(&format!("{row}\t{l}\n"))),
            None => o.push_str(&format!("{row}\n")),
        }
    }
    let mut n_guess = 0;
    for r in &guesses {
        // 문법이 이미 확정으로 그은 부름과 겹치면 내지 않는다(같은 원으로 가는 짐작 선이 확정 선을 가리지 않게)
        if r.from == r.def_file || calls.contains(r) {
            continue;
        }
        n_guess += 1;
        o.push_str(&format!("{}\t{}\t{}\t{}\tcall\t\tINFERRED\ttyped-var\n", w.files[r.from].rel, r.line, w.files[r.def_file].rel, r.name));
    }
    let mut s = String::new();
    for x in &sites {
        s.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", w.files[x.from].rel, x.line, x.col, x.name, x.tag));
    }
    let mut e = String::new();
    for (f, l, d, n, k) in &e8 {
        e.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\n", w.files[*f].rel, l, w.files[w.defs[*d].file].rel, w.defs[*d].name, n, k));
    }
    let stats = format!(
        "rsyn: 크레이트 {} · 파일 {} · 범위 {} · 정의 {} · impl {} · 줄 {} (부름 {} · 만들기 {}) · 물어볼 지점 {} · 맥락 달라 버림 {} · 짐작 {}",
        w.krates.len(),
        w.files.len(),
        w.scopes.len(),
        w.defs.len(),
        w.impls.len(),
        rows.len(),
        n_call,
        n_ctor,
        sites.len(),
        dropped,
        n_guess
    ) + &if unread > 0 { format!(" · 못 읽은 밖 path 의존 {unread}") } else { String::new() };
    Out { rows: o, sites: s, e8: e, stats }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 줄의 종류는 문법 자리로: 부름 · 만들기(부름 아님) · 패턴 · 필드 · 값으로 쓴 함수 · 매크로 인자 안 부름
    #[test]
    fn kinds_follow_syntax_position() {
        let dir = std::env::temp_dir().join(format!("rsyn-kinds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let put = |p: &str, s: &str| std::fs::write(dir.join(p), s).unwrap();
        put("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
        put(
            "src/lib.rs",
            "mod b;\nmod c;\nuse crate::b::{helper, Ast, Span, P};\nuse crate::c::span;\n\
             pub fn f(a: Ast) -> u8 {\n\
             \x20   let _s = Span(1);\n\
             \x20   let _n = Span::new();\n\
             \x20   let _p = P { span: span(2) };\n\
             \x20   let _g = helper;\n\
             \x20   let _t = format!(\"{}\", helper(3));\n\
             \x20   match a {\n\
             \x20       Ast::Flags(x) => helper(x),\n\
             \x20       Ast::Lit { v } => v,\n\
             \x20   }\n\
             }\n",
        );
        put("src/b.rs", "pub fn helper(x: u8) -> u8 { x }\npub struct Span(pub u8);\nimpl Span {\n    pub fn new() -> Span { Span(0) }\n}\npub enum Ast { Flags(u8), Lit { v: u8 } }\npub struct P { pub span: u8 }\n");
        put("src/c.rs", "pub fn span(a: u8) -> u8 { a }\n");
        let o = read(&dir, None);
        let _ = std::fs::remove_dir_all(&dir);
        let kind = |line: usize, def: &str, name: &str| -> String {
            let hits: Vec<&str> = o.rows.lines().filter(|l| l.starts_with(&format!("src/lib.rs\t{line}\t{def}\t{name}\t"))).collect();
            assert_eq!(hits.len(), 1, "{line} {def} {name}: {}", o.rows);
            hits[0].split('\t').nth(4).unwrap().to_string() // 그 뒤 칸은 정의의 줄
        };
        assert_eq!(kind(6, "src/b.rs", "Span"), "use"); // 튜플 구조체 만들기 — 코드가 돌지 않아 부름 아님
        assert_eq!(kind(7, "src/b.rs", "new"), "call"); // 연관 함수 부름
        assert_eq!(kind(7, "src/b.rs", "Span"), "use"); // 경로 앞 마디(타입)
        assert_eq!(kind(8, "src/c.rs", "span"), "call"); // 필드 초기화 값 안의 부름
        assert_eq!(kind(8, "src/b.rs", "span"), "use"); // 필드 이름 — 줄에 span( 이 있어도 부름 아님
        assert_eq!(kind(9, "src/b.rs", "helper"), "use"); // 값으로 쓴 함수
        assert_eq!(kind(10, "src/b.rs", "helper"), "call"); // 표준 매크로 인자 안의 부름
        assert_eq!(kind(12, "src/b.rs", "Flags"), "use"); // match 패턴 — 줄에 Flags( 가 있어도 부름 아님
        assert_eq!(kind(12, "src/b.rs", "helper"), "call");
        assert_eq!(kind(13, "src/b.rs", "Lit"), "use");
    }

    /// 구성원과 모듈이 아주 큰 파일 · 끝없는 장치 · 밖을 가리켜도 읽지 않고, 나머지 답은 그대로 나온다
    #[test]
    fn huge_endless_and_outside_files_are_left_out() {
        let d = std::env::temp_dir().join(format!("rsyn-huge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let dir = d.join("proj");
        let put = |p: &str, s: &str| {
            std::fs::create_dir_all(dir.join(p).parent().unwrap()).unwrap();
            std::fs::write(dir.join(p), s).unwrap();
        };
        let pkg = |n: &str| format!("[package]\nname = \"{n}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
        put("Cargo.toml", &format!("{}[workspace]\nmembers = [\"big\", \"zero\"]\n", pkg("fx")));
        put("src/lib.rs", "mod huge;\nmod near;\npub fn help() {}\npub fn go() { near::n() }\n");
        put("src/near.rs", "pub fn n() { crate::help() }\n");
        put("src/huge.rs", "pub fn far() { crate::help() }\n");
        put("big/Cargo.toml", &pkg("big"));
        put("big/src/lib.rs", "mod x;\npub fn b() { x::a() }\n");
        put("big/src/x.rs", "pub fn a() {}\n");
        put("zero/src/lib.rs", "pub fn c() {}\n");
        let grow = |p: &str| std::fs::File::options().write(true).open(dir.join(p)).unwrap().set_len((64 << 20) + 1).unwrap();
        let calls = |o: Out| {
            let mut v: Vec<String> = o.rows.lines().map(|l| l.split('\t').next().unwrap().to_string()).collect();
            v.sort();
            v.dedup();
            v
        };
        assert_eq!(calls(read(&dir, None)), ["big/src/lib.rs", "src/huge.rs", "src/lib.rs", "src/near.rs"]);
        std::os::unix::fs::symlink("/dev/zero", dir.join("zero/Cargo.toml")).unwrap();
        grow("src/huge.rs");
        grow("big/Cargo.toml");
        assert_eq!(calls(read(&dir, None)), ["src/lib.rs", "src/near.rs"]);
        // 밖을 가리키는 글
        std::fs::write(d.join("out.toml"), pkg("out")).unwrap();
        std::os::unix::fs::symlink(d.join("out.toml"), dir.join("out.toml")).unwrap();
        let top = std::fs::canonicalize(&dir).unwrap();
        assert!(text_of(&dir.join("out.toml"), None).is_some());
        assert_eq!(text_of(&dir.join("out.toml"), Some(&top)), None);
        assert_eq!(text_of(&dir.join("../out.toml"), Some(&top)), None);
        assert!(text_of(&dir.join("Cargo.toml"), Some(&top)).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 시험용 작업 공간을 임시 폴더에 쓰고 읽는다
    fn fixture(tag: &str, files: &[(&str, &str)]) -> Out {
        let dir = std::env::temp_dir().join(format!("rsyn-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (p, s) in files {
            let full = dir.join(p);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, s).unwrap();
        }
        let o = read(&dir, None);
        let _ = std::fs::remove_dir_all(&dir);
        o
    }

    fn has(o: &Out, from: &str, line: usize, def: &str, name: &str) -> bool {
        o.rows.lines().any(|l| l.starts_with(&format!("{from}\t{line}\t{def}\t{name}\t")))
    }

    /// `x = { workspace = true }` · `x.workspace = true` · `[dependencies.x] workspace = true` 는 뿌리 [workspace.dependencies] 의 path 를 읽는다
    #[test]
    fn workspace_inherited_path_deps_are_followed() {
        let pkg = |n: &str, deps: &str| format!("[package]\nname = \"{n}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{deps}");
        let o = fixture(
            "wsdeps",
            &[
                ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n[workspace.dependencies]\ncore-a = { path = \"crates/a\" }\ncore_b.path = \"crates/b\"\n[workspace.dependencies.core-c]\npath = \"crates/c\"\n"),
                ("crates/a/Cargo.toml", &pkg("core-a", "")),
                ("crates/a/src/lib.rs", "pub fn fa() {}\n"),
                ("crates/b/Cargo.toml", &pkg("core_b", "")),
                ("crates/b/src/lib.rs", "pub fn fb() {}\n"),
                ("crates/c/Cargo.toml", &pkg("core-c", "")),
                ("crates/c/src/lib.rs", "pub fn fc() {}\n"),
                ("crates/app/Cargo.toml", &pkg("app", "[dependencies]\ncore-a = { workspace = true }\ncore_b.workspace = true\n[dependencies.core-c]\nworkspace = true\n")),
                ("crates/app/src/lib.rs", "pub fn f() {\n    core_a::fa();\n    core_b::fb();\n    core_c::fc();\n}\n"),
            ],
        );
        assert!(has(&o, "crates/app/src/lib.rs", 2, "crates/a/src/lib.rs", "fa"), "{}", o.rows);
        assert!(has(&o, "crates/app/src/lib.rs", 3, "crates/b/src/lib.rs", "fb"), "{}", o.rows);
        assert!(has(&o, "crates/app/src/lib.rs", 4, "crates/c/src/lib.rs", "fc"), "{}", o.rows);
    }

    /// members 에 "." 이 있어도 뿌리 꾸러미는 한 번만 — 두 번 읽으면 같은 파일이 두 맥락이 되어 줄이 버려진다
    #[test]
    fn root_member_dot_is_read_once() {
        let o = fixture(
            "dot",
            &[
                ("Cargo.toml", "[package]\nname = \"root\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\nmembers = [\".\", \"./sub\"]\n"),
                ("src/lib.rs", "pub mod a;\npub mod b;\n"),
                ("src/a.rs", "pub fn go() {\n    crate::b::run();\n}\n"),
                ("src/b.rs", "pub fn run() {}\n"),
                ("sub/Cargo.toml", "[package]\nname = \"sub\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
                ("sub/src/lib.rs", "pub fn s() {}\n"),
            ],
        );
        assert!(has(&o, "src/a.rs", 2, "src/b.rs", "run"), "{}\n{}", o.rows, o.stats);
        assert!(o.stats.contains("크레이트 2 "), "{}", o.stats);
    }

    /// 다른 crate 를 향한 `use x::m::*` · `pub use x::m::*` 를 따라간다. 남의 crate 의 `pub(crate)` 는 보이지 않는다.
    #[test]
    fn glob_imports_of_another_crate_are_followed() {
        let pkg = |n: &str, deps: &str| format!("[package]\nname = \"{n}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{deps}");
        let o = fixture(
            "glob",
            &[
                ("Cargo.toml", "[workspace]\nmembers = [\"base\", \"mid\", \"app\"]\n"),
                ("base/Cargo.toml", &pkg("base", "")),
                ("base/src/lib.rs", "pub mod jsp;\npub mod other;\n"),
                ("base/src/jsp.rs", "pub fn join() {}\npub(crate) fn hidden() {}\n"),
                ("base/src/other.rs", "pub fn twin() {}\n"),
                ("mid/Cargo.toml", &pkg("mid", "[dependencies]\nbase = { path = \"../base\" }\n")),
                ("mid/src/lib.rs", "pub mod j {\n    pub use base::jsp::*;\n}\npub use base::other::*;\n"),
                ("app/Cargo.toml", &pkg("app", "[dependencies]\nbase = { path = \"../base\" }\nmid = { path = \"../mid\" }\n")),
                ("app/src/lib.rs", "mod direct;\nmod via;\nmod local;\n"),
                ("app/src/direct.rs", "use base::jsp::*;\nuse base::other::*;\npub fn f() {\n    join();\n    twin();\n    hidden();\n    base::jsp::join();\n}\n"),
                ("app/src/via.rs", "pub fn f() {\n    mid::j::join();\n    mid::twin();\n    mid::j::hidden();\n}\n"),
                // 이 모듈의 같은 이름 함수가 글롭보다 앞선다
                ("app/src/local.rs", "use base::jsp::*;\nfn join() {}\npub fn f() {\n    join();\n}\n"),
            ],
        );
        assert!(has(&o, "app/src/direct.rs", 4, "base/src/jsp.rs", "join"), "{}", o.rows);
        assert!(has(&o, "app/src/direct.rs", 5, "base/src/other.rs", "twin"), "{}", o.rows);
        assert!(!o.rows.contains("app/src/direct.rs\t6\tbase/"), "pub(crate) 는 다른 crate 에서 안 보인다: {}", o.rows);
        assert!(has(&o, "app/src/direct.rs", 7, "base/src/jsp.rs", "join"), "{}", o.rows);
        assert!(has(&o, "app/src/via.rs", 2, "base/src/jsp.rs", "join"), "{}", o.rows);
        assert!(has(&o, "app/src/via.rs", 3, "base/src/other.rs", "twin"), "{}", o.rows);
        assert!(!o.rows.contains("app/src/via.rs\t4\tbase/"), "{}", o.rows);
        assert!(!o.rows.contains("app/src/local.rs\t4\tbase/"), "{}", o.rows);
    }

    /// 짐작 줄(7칸: 등급 INFERRED) — (쓴 줄, 정의 파일, 정의 줄 근처 없이 이름)
    fn guesses(o: &Out, from: &str) -> Vec<(usize, String, String)> {
        let mut v: Vec<(usize, String, String)> = o
            .rows
            .lines()
            .map(|l| l.split('\t').collect::<Vec<_>>())
            .filter(|c| c[0] == from && c.len() == 8 && c[4] == "call" && c[5].is_empty() && c[6] == "INFERRED" && c[7] == "typed-var")
            .map(|c| (c[1].parse().unwrap(), c[2].to_string(), c[3].to_string()))
            .collect();
        v.sort();
        v
    }

    /// 받는 값의 타입이 소스에 적혀 있으면 그 타입의 고유 메서드로, dyn · impl · 트레이트 묶음 제네릭이면 트레이트 선언으로 — 짐작 등급.
    #[test]
    fn written_receiver_types_make_guesses() {
        let o = fixture(
            "typed",
            &[
                ("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
                ("src/lib.rs", "mod ty;\nmod bar;\nmod other;\nmod user;\n"),
                ("src/bar.rs", "pub struct Bar;\nimpl Bar {\npub fn n(&self) {}\npub fn m(&self) {}\n}\n"),
                (
                    "src/ty.rs",
                    "use crate::bar::Bar;\n\
                     pub struct Foo { pub bar: Bar, pub list: Vec<Bar> }\n\
                     impl Foo {\n\
                     pub fn new() -> Self { todo!() }\n\
                     pub fn open() -> Result<Foo, ()> { todo!() }\n\
                     pub fn bar_of() -> Bar { Bar }\n\
                     pub fn m(&self) {}\n\
                     pub fn text(&self) -> String { todo!() }\n\
                     fn private(&self) {}\n\
                     pub fn clone(&self) -> Bar { Bar }\n\
                     pub fn assoc_only() {}\n\
                     }\n\
                     pub trait Dom {\n\
                     fn scroll(&self);\n\
                     fn shared(&self);\n\
                     }\n\
                     pub trait Extra {\n\
                     fn shared(&self);\n\
                     }\n",
                ),
                ("src/other.rs", "use crate::ty::Foo;\npub fn make() -> Result<Foo, ()> { Foo::open() }\n"),
                (
                    "src/user.rs",
                    "use crate::{bar::Bar, ty::{Dom, Extra, Foo}};\n\
                     use crate::other::make;\n\
                     use std::sync::Arc;\n\
                     pub fn params(a: &Foo, b: Box<Bar>, c: Arc<Foo>) {\n\
                     a.m();\n\
                     b.n();\n\
                     c.m();\n\
                     c.clone();\n\
                     a.bar.n();\n\
                     a.private();\n\
                     a.assoc_only();\n\
                     }\n\
                     pub fn traits(d: &dyn Dom, i: impl Dom, g: &(impl Dom + Extra)) {\n\
                     d.scroll();\n\
                     i.scroll();\n\
                     g.shared();\n\
                     }\n\
                     pub fn generic<D: Dom + ?Sized, E>(d: &D, e: E) where E: Extra {\n\
                     d.scroll();\n\
                     e.shared();\n\
                     }\n\
                     pub fn lets() -> Result<(), ()> {\n\
                     let a: Foo = todo!();\n\
                     a.m();\n\
                     let b = Foo::new();\n\
                     b.m();\n\
                     let c = Foo { bar: Bar, list: vec![] };\n\
                     c.m();\n\
                     let d = make()?;\n\
                     d.m();\n\
                     let e = Foo::bar_of();\n\
                     e.m();\n\
                     if let Ok(f) = make() {\n\
                     f.m();\n\
                     }\n\
                     Ok(())\n\
                     }\n\
                     pub fn shadowed(a: &Foo, list: &[u8]) {\n\
                     let a = a.text();\n\
                     a.m();\n\
                     let b = Foo::new();\n\
                     list.iter().for_each(|b| b.m());\n\
                     for b in list {\n\
                     b.m();\n\
                     }\n\
                     match list.first() {\n\
                     Some(b) => b.m(),\n\
                     None => {}\n\
                     }\n\
                     b.m();\n\
                     let b = unknown();\n\
                     b.m();\n\
                     }\n\
                     impl Dom for Bar {\n\
                     fn scroll(&self) {\n\
                     self.shared();\n\
                     self.n();\n\
                     }\n\
                     fn shared(&self) {}\n\
                     }\n",
                ),
            ],
        );
        let got = guesses(&o, "src/user.rs");
        let (t, b) = ("src/ty.rs", "src/bar.rs");
        let want: Vec<(usize, &str, &str)> = vec![
            (5, t, "m"), (6, b, "n"), (7, t, "m"), (9, b, "n"),
            (14, t, "scroll"), (15, t, "scroll"),
            (19, t, "scroll"), (20, t, "shared"),
            // 32 = `let e = Foo::bar_of(); e.m()` — 돌려주는 타입은 Bar
            (24, t, "m"), (26, t, "m"), (28, t, "m"), (30, t, "m"), (32, b, "m"), (34, t, "m"),
            (39, t, "text"), (50, t, "m"),
            (57, b, "n"),
        ];
        let want: Vec<(usize, String, String)> = want.into_iter().map(|(l, f, n)| (l, f.to_string(), n.to_string())).collect();
        assert_eq!(got, want, "{}", o.rows);
        // 짐작 줄은 확정 줄과 겹치지 않는다
        assert!(!o.rows.lines().any(|l| l.starts_with("src/user.rs\t5\t") && l.split('\t').count() == 5 && l.contains("\tm\t")), "{}", o.rows);
    }

    /// 서로를 다시 내보내는 같은 크레이트의 모듈 — 남의 모듈의 사적 글롭까지 따라가면 고리가 되어 안 풀린다
    #[test]
    fn private_globs_of_a_child_do_not_make_a_cycle() {
        let o = fixture(
            "cycle",
            &[
                ("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
                ("src/lib.rs", "mod builtins;\nmod io;\n"),
                ("src/io.rs", "pub struct Streams;\n"),
                ("src/builtins/mod.rs", "mod shared;\nmod prelude {\n    pub use super::shared::*;\n    pub(crate) use crate::io::Streams;\n}\npub use shared::*;\n"),
                ("src/builtins/shared/mod.rs", "mod misc;\npub use misc::*;\n"),
                ("src/builtins/shared/misc.rs", "use crate::builtins::{prelude::*, *};\npub fn f(s: &Streams) {}\n"),
            ],
        );
        assert!(has(&o, "src/builtins/shared/misc.rs", 2, "src/io.rs", "Streams"), "{}", o.rows);
    }

    #[test]
    fn sibling_path_crates_without_a_top_workspace_are_followed_inside_the_project() {
        // 맨 위 workspace 없이 나란히 놓인 크레이트: proj/a → proj/b. proj 밖(outside)은 읽지 않는다.
        let top = std::env::temp_dir().join(format!("rsyn-sibling-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let put = |p: &str, s: &str| {
            std::fs::create_dir_all(top.join(p).parent().unwrap()).unwrap();
            std::fs::write(top.join(p), s).unwrap();
        };
        let pkg = |name: &str, deps: &str| format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{deps}");
        // a 안에도 이름이 b 인 폴더가 있다 — "../b" 를 그쪽으로 잇지 않는다
        put("proj/a/Cargo.toml", &pkg("a", "[workspace]\nmembers = [\"b\"]\n[dependencies]\nbee = { path = \"../b\" }\ngone = { path = \"../../outside\" }\n"));
        put("proj/a/b/Cargo.toml", &pkg("inner", ""));
        put("proj/a/b/src/lib.rs", "pub fn helper() {}\n");
        put("proj/a/src/lib.rs", "use bee::helper;\npub fn f(s: bee::S) {\n    helper();\n    bee::S::make();\n    gone::away();\n    s.go();\n}\n");
        // b 의 dev 의존이 a 를 되가리켜도 a 를 두 번 읽지 않는다
        put("proj/b/Cargo.toml", &pkg("bee", "[dev-dependencies]\na = { path = \"../a\" }\n"));
        put("proj/b/src/lib.rs", "mod m;\npub use m::helper;\npub struct S;\nimpl S {\n    pub fn make() -> S {\n        S\n    }\n    pub fn go(&self) {}\n}\npub fn own() {\n    helper();\n}\n");
        put("proj/b/src/m.rs", "pub fn helper() {}\n");
        put("outside/Cargo.toml", &pkg("gone", ""));
        put("outside/src/lib.rs", "pub fn away() {}\n");

        let o = read(&top.join("proj/a"), Some(&top.join("proj")));
        assert!(has(&o, "src/lib.rs", 3, "../b/src/m.rs", "helper"), "{}", o.rows);
        assert!(has(&o, "src/lib.rs", 4, "../b/src/lib.rs", "make"), "{}", o.rows);
        assert!(!o.rows.lines().any(|l| l.starts_with("../")), "밖 크레이트의 줄은 내지 않는다: {}", o.rows);
        assert!(!o.sites.lines().any(|l| l.starts_with("../")), "밖 크레이트의 지점은 묻지 않는다: {}", o.sites);
        assert!(!o.rows.contains("outside") && !o.rows.contains("\tb/src/lib.rs\t"), "{}", o.rows);
        assert!(o.stats.contains("못 읽은 밖 path 의존 1"), "{}", o.stats);

        let alone = read(&top.join("proj/a"), None);
        assert!(!alone.rows.contains("../"), "프로젝트 뿌리를 모르면 뿌리 밖은 안 읽는다: {}", alone.rows);
        assert!(alone.stats.contains("못 읽은 밖 path 의존 2"), "{}", alone.stats);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn local_with_fn_name_in_call_position_is_asked() {
        // `if let Some(pad) = pad(x)`: 묶이는 pad 는 몸 안에서만 지역 — 부름 pad(x) 는 함수. 문법으로는 범위를 안 따지므로
        // 버리지 말고 엔진에 묻는다(지역이 맞으면 답이 같은 파일이라 선이 안 생긴다).
        let dir = std::env::temp_dir().join(format!("rsyn-shadow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let put = |p: &str, s: &str| std::fs::write(dir.join(p), s).unwrap();
        put("Cargo.toml", "[package]\nname = \"fx\"\nversion = \"0.1.0\"\nedition = \"2021\"\n");
        put(
            "src/lib.rs",
            "mod u;\nuse crate::u::pad;\npub fn f(x: usize) -> usize {\n\
             \x20   if let Some(pad) = pad(x) {\n\
             \x20       return pad;\n\
             \x20   }\n\
             \x20   let g = |y: usize| y;\n\
             \x20   g(1)\n\
             }\n",
        );
        put("src/u.rs", "pub fn pad(x: usize) -> Option<usize> { Some(x) }\n");
        let o = read(&dir, None);
        let _ = std::fs::remove_dir_all(&dir);
        let at = |line: usize, name: &str| o.sites.lines().filter(|l| l.starts_with(&format!("src/lib.rs\t{line}\t")) && l.split('\t').nth(3) == Some(name)).map(|l| l.rsplit('\t').next().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(at(4, "pad"), vec!["path-unresolved".to_string()], "{}", o.sites);
        assert!(at(5, "pad").is_empty(), "값으로 쓴 지역 pad 는 묻지 않음: {}", o.sites);
        assert!(at(8, "g").is_empty(), "작업 공간에 g 함수가 없으면 지역 클로저 부름은 묻지 않음: {}", o.sites);
        assert!(!o.rows.contains("src/lib.rs\t4\tsrc/u.rs\tpad\t"), "문법만으로는 긋지 않음: {}", o.rows);
    }

    /// 둘째 단계(rasites.py)의 내려받기 허락은 CARGO_NET_OFFLINE=false 하나뿐이다 — cargo 가 못 읽는 값(1 · yes · 빈 글)도 막힌 것으로 맞춘다
    #[test]
    fn rasites_stays_offline_unless_told_false() {
        use std::process::Command;
        if !Command::new("python3").arg("--version").output().is_ok_and(|o| o.status.success()) {
            eprintln!("건너뜀: python3 가 없다");
            return;
        }
        let dir = std::env::temp_dir().join(format!("rsyn-offline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // 받은 값만 적고 끝나는 가짜 rust-analyzer. 셸이 쓴다 — 여기서 쓰면 딴 시험이 띄운 자식이 쓰기 손잡이를 물려받아 못 띄울 수 있다(ETXTBSY)
        let fake = dir.join("ra");
        let body = format!("#!/bin/sh\necho \"$CARGO_NET_OFFLINE ${{RUSTUP_AUTO_INSTALL-none}} ${{RUSTUP_DIST_SERVER-none}}\" >> '{}'\nexit 1\n", dir.join("said").display());
        assert!(Command::new("sh").args(["-c", "printf '%s' \"$2\" > \"$1\" && chmod 755 \"$1\"", "sh"]).arg(&fake).arg(&body).status().unwrap().success());
        std::fs::write(dir.join("syn"), "").unwrap();
        std::fs::write(dir.join("sites"), "a.rs\t1\t0\tx\tmethod\n").unwrap();
        for value in [None, Some("true"), Some("1"), Some(""), Some("yes"), Some("TRUE"), Some("false")] {
            let _ = std::fs::remove_file(dir.join("said"));
            let mut cmd = Command::new("python3");
            cmd.arg("-I").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("rasites.py")).arg(&dir).args(["syn", "sites", "out"].map(|f| dir.join(f))).arg("--ra").arg(&fake);
            cmd.env_remove("RUSTUP_AUTO_INSTALL").env_remove("RUSTUP_DIST_SERVER").env_remove("CARGO_NET_OFFLINE").envs(value.map(|v| ("CARGO_NET_OFFLINE", v)));
            let o = cmd.output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            let said = std::fs::read_to_string(dir.join("said")).unwrap();
            let want = if value == Some("false") { "false none none" } else { "true 0 http://127.0.0.1:9" };
            assert_eq!(said.lines().next(), Some(want), "{value:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
