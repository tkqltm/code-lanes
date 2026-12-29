//! 지도에 긋는 HTTP 선 — 화면 코드의 부름과 서버의 길 선언이 코드에서 둘 다 끝까지 확인될 때만 잇는다(틀린 선보다 없는 선).
//! - 부름: fetch · axios · requests · http.Get, `axios.create` 로 만든 객체(다른 파일에서 들여와 써도)의 부름, 그리고 저장소 함수에 넘기는
//!   요청 객체(`{ url: '/a/b', method: 'get' }`). 화면 안 길(navigate · 길 표)처럼 부름이 아닌 글자는 읽지 않는다.
//! - 바탕 주소: 글자면(다른 파일의 상수 · `a ? B : C` 도 따라가서) 그대로 붙인다. 환경 변수면 저장소의 `.env*` 값과 적힌 기본값을 보고, 남의
//!   서버를 가리키는 값이 하나라도 있으면 버린다. 그 밖의 식이면 버린다.
//! - 길 선언이 없어도: 서버가 적은 앞 길(서블릿 context-root, 맨 http 서버의 `startsWith`) 밑으로 가는 부름은 그 서버로 잇는다.
//! - 선언: `routes::detect` 가 읽는 것 + Express 의 `.route(길).get()…`. 다른 파일에서 얹는 앞 길(`app.use` · `include_router` ·
//!   `register_blueprint` · Spring context-path)을 끝까지 따라 붙이고, 앞 길을 모르는 선언은 버린다.
//! - 맞춤: 온 길이 같고 방식이 맞는 선언이 꼭 하나일 때만. 바탕 주소를 다 모르는 부름은 마디가 둘 넘고 방식이 적혀 있어야 한다.

use super::*;
use crate::build::SEARCH_BYTES;
use crate::gate::{safe_rel, text_inside};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

mod consts;
mod roots;
mod wrap;
use consts::{expand, Ctx};
use roots::{context_roots, raw_routes, Root};

/// 확인된 HTTP 부름 하나 — 부른 곳과 받는 길 선언.
#[derive(Debug, Clone, PartialEq)]
pub struct Wire {
    pub file: String,
    pub line: i32,
    /// `GET /users/{}` 꼴
    pub text: String,
    pub to: String,
    pub to_line: i32,
}

const VERBS: [&str; 6] = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD"];

re!(js_import_from, r#"import\s+(?:type\s+)?([\w$\s{},*]+?)\s+from\s+["']([^"'\n]+)["']"#);
re!(js_require, r#"(?:const|let|var)\s+([\w$]+|\{[\w$\s,:]+\})\s*=\s*require\(\s*["']([^"'\n]+)["']\s*\)"#);
re!(js_default_out, r"(?m)^[ \t]*(?:export\s+default\s+|module\.exports\s*=\s*)([A-Za-z_$][\w$]*)\s*;?[ \t]*$");
re!(js_named_default, r"export\s*\{[^}]*?\b([A-Za-z_$][\w$]*)\s+as\s+default\b");
re!(js_use, r"\b([A-Za-z_$][\w$]*)\s*\.\s*use\s*\(");
re!(js_route_chain, r"\b([A-Za-z_$][\w$]*)\s*\.\s*route\s*\(");
re!(js_chain_verb, r"^\s*\.\s*(get|post|put|delete|patch|all|options|head)\s*\(");
re!(js_instance, r"(?m)^[ \t]*(export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=\n]*)?=\s*axios\s*\.\s*create\s*\(");
re!(js_global_base, r"\baxios\s*\.\s*defaults\s*\.\s*baseURL\s*=\s*([^;\n]+)");
re!(js_rebase, r"\b(?:config|defaults)\s*\.\s*(?:baseURL|url)\s*=[^=]");
re!(js_far, r#"["'`]https?://([^/"'`\s:$]*)"#);
re!(js_helper_word, r"(?i)request|fetch");
re!(js_request, r"(?:^|[^\w$.])([A-Za-z_$][\w$]*)\s*(?:\.\s*request\s*)?(?:<[^()=;]*>)?\s*\(");
re!(py_from, r"(?m)^[ \t]*from[ \t]+([.\w]+)[ \t]+import[ \t]+(\([^)]*\)|[^\n(]+)");
re!(py_plain_import, r"(?m)^[ \t]*import[ \t]+([\w.]+)(?:[ \t]+as[ \t]+(\w+))?");
re!(py_mount, r"\b([A-Za-z_]\w*)\s*\.\s*(include_router|register_blueprint)\s*\(");
re!(decl_receiver, r"([A-Za-z_$][\w$]*)\s*\.\s*(?:get|post|put|delete|patch|all|options|head|route|api_route)\s*\(");
re!(spring_context_prop, r"(?m)^[ \t]*server\.(?:servlet\.)?context-path[ \t]*=[ \t]*(\S+)");
re!(spring_context_yml, r"(?m)^server:[ \t]*\n(?:(?:[ \t]+[^\n]*|[ \t]*(?:#[^\n]*)?)\n)*?[ \t]+context-path:[ \t]*([^\s#]+)");

/// 한 파일의 글과 가린 사본
struct Src<'a> {
    rel: &'a str,
    text: String,
    lang: Lang,
    scripts_only: bool,
}

/// 부름 한 건 — `end.path` 앞에 `heads` 가운데 하나가 붙는다. `loose` = 바탕 주소를 다 알지는 못한다.
/// `outbound` = 주소만 이어 붙인 것이라 서버의 앞 길에만 맞춘다
struct Call {
    end: End,
    heads: Vec<Vec<String>>,
    loose: bool,
    outbound: bool,
}

fn call(method: String, path: Vec<String>, file: &str, line: i32) -> Call {
    let end = End { method, path, file: file.to_string(), line, open: false, slash: false, handler: Handler::Unknown };
    Call { end, heads: vec![Vec::new()], loose: false, outbound: false }
}

/// 객체의 바탕 주소
enum Base {
    /// 글자(갈림이 있으면 여럿) — 참이면 설정에 적혀 있었다(아니면 axios 전역 값을 물려받는다)
    Known(Vec<String>, bool),
    /// 환경 변수에 기대는 것 — 앞에 붙을 수 있는 길들
    Env(Vec<Vec<String>>),
    /// 남의 서버
    Far,
    Unreadable,
}

fn here(host: &str) -> bool {
    matches!(host.split(':').next(), Some("localhost" | "127.0.0.1" | "0.0.0.0"))
}

/// 가장 가까운 `.env*` 가 그 변수들에 준 (이름, 값). 남의 서버나 알 수 없는 꼴의 값이 있으면 None.
fn env_values(root: &Path, from: &str, names: &[String]) -> Option<BTreeSet<(String, String)>> {
    let mut values = BTreeSet::new();
    let mut dir = from;
    loop {
        dir = dir.rsplit_once('/').map_or("", |x| x.0);
        let mut found = false;
        for entry in std::fs::read_dir(root.join(dir)).into_iter().flatten().flatten() {
            if !entry.file_name().to_str().is_some_and(|n| n.starts_with(".env")) || !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            found = true;
            let text = entry.file_name().to_str().and_then(|n| text_inside(root, format!("{dir}/{n}").trim_start_matches('/'), SEARCH_BYTES)).unwrap_or_default();
            for line in text.lines() {
                let Some((key, value)) = line.split_once('=') else { continue };
                let key = key.trim().trim_start_matches("export ").trim();
                if !names.iter().any(|n| n == key) {
                    continue;
                }
                let value = value.trim();
                let value = match value.chars().next() {
                    Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or(""),
                    _ => value.split_whitespace().next().filter(|v| !v.starts_with('#')).unwrap_or(""),
                };
                if value.is_empty() {
                    continue;
                }
                base_path(value).filter(|p| p.is_empty() || p.starts_with('/'))?;
                values.insert((key.to_string(), value.to_string()));
            }
        }
        // 가장 가까운 `.env*` 자리까지만
        if found || dir.is_empty() {
            return Some(values);
        }
    }
}

/// 얹는 선 — 부모 (파일, 변수) 밑에 앞 길 prefix 를 붙인다. prefix 를 모르면 None.
struct Mount {
    parent: (usize, String),
    prefix: Option<String>,
    /// register_blueprint 의 url_prefix 는 블루프린트가 가진 앞 길을 갈아치운다
    replaces: bool,
}

/// (파일, 변수) → 서버가 온 길에 붙이는 앞 길
#[derive(Default)]
struct Mounts {
    under: HashMap<(usize, String), Vec<Mount>>,
    /// 뿌리 앱(앞 길 없음)
    apps: HashSet<(usize, String)>,
    /// 라우터가 만들 때 가진 앞 길(FastAPI prefix · Flask url_prefix)
    own: HashMap<(usize, String), String>,
}

impl Mounts {
    /// (파일, 변수)에 달린 길 앞에 붙는 것들 — 모르는 것이 하나라도 있으면 None. 뒤의 참 = 그 변수의 자기 앞 길은 버린다.
    fn prefixes(&self, node: &(usize, String), depth: usize) -> Option<Vec<(String, bool)>> {
        if depth > 8 {
            return None;
        }
        let Some(mounts) = self.under.get(node).filter(|m| !m.is_empty()) else {
            return self.apps.contains(node).then(|| vec![(String::new(), false)]);
        };
        let mut out = Vec::new();
        for m in mounts {
            let above = self.prefixes(&m.parent, depth + 1)?;
            let prefix = m.prefix.as_ref()?;
            let parent_own = self.own.get(&m.parent).map_or("", String::as_str);
            for (a, drop) in above {
                let parent_own = if drop { "" } else { parent_own };
                out.push((format!("{a}/{parent_own}/{prefix}"), m.replaces));
            }
        }
        // 너무 많으면 모르는 것으로 — 잘라 내면 하나뿐인 척이 된다
        (out.len() <= 4).then_some(out)
    }
}

const JS_EXT: [&str; 6] = ["ts", "tsx", "js", "jsx", "mjs", "cjs"];

/// 파일 이름 모음 — 들여온 글을 저장소 파일 하나로 좁힌다
struct Files<'a> {
    at: HashMap<&'a str, usize>,
    names: Vec<&'a str>,
    /// 파일 이름(마지막 마디) → 그 이름의 파일들. 파일이 많은 저장소에서 들여오기마다 전부 훑지 않게
    named: HashMap<&'a str, Vec<usize>>,
}

impl<'a> Files<'a> {
    fn new(names: Vec<&'a str>) -> Self {
        let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, n) in names.iter().enumerate() {
            named.entry(n.rsplit('/').next().unwrap_or(n)).or_default().push(i);
        }
        Files { at: names.iter().enumerate().map(|(i, n)| (*n, i)).collect(), names, named }
    }

    /// 끝이 `suffix`(경로 마디 단위)인 파일이 꼭 하나면 그것
    fn only(&self, suffixes: &[String]) -> Option<usize> {
        let mut found: Option<usize> = None;
        for suffix in suffixes {
            let slashed = format!("/{suffix}");
            let last = suffix.rsplit('/').next().unwrap_or(suffix);
            for &i in self.named.get(last).map(Vec::as_slice).unwrap_or_default() {
                let name = self.names[i];
                if (name == suffix || name.ends_with(&slashed)) && found.replace(i).is_some_and(|other| other != i) {
                    return None;
                }
            }
        }
        found
    }

    /// JS 의 들여오기 글 → 파일. 꾸러미(상대 길도 `@/` · `~/` 도 아닌 것)는 None.
    fn js(&self, from: &str, spec: &str) -> Option<usize> {
        let tries = |base: &str| -> Vec<String> {
            let stem = ["js", "jsx", "mjs", "cjs"].iter().find_map(|e| base.strip_suffix(&format!(".{e}"))).unwrap_or(base);
            std::iter::once(base.to_string()).chain(JS_EXT.iter().map(|e| format!("{stem}.{e}"))).chain(JS_EXT.iter().map(|e| format!("{base}/index.{e}"))).collect()
        };
        if spec.starts_with('.') {
            let mut parts: Vec<&str> = from.split('/').collect();
            parts.pop();
            for seg in spec.split('/') {
                match seg {
                    "." | "" => {}
                    ".." => {
                        parts.pop()?;
                    }
                    s => parts.push(s),
                }
            }
            return tries(&parts.join("/")).iter().find_map(|t| self.at.get(t.as_str()).copied());
        }
        let rest = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/"))?;
        // `@/x` = 들여오는 파일에서 가장 가까운 `src/x` — 없으면 끝이 맞는 하나
        let mut dir = from;
        while let Some((up, _)) = dir.rsplit_once('/') {
            if let Some(i) = tries(&format!("{up}/{rest}")).iter().find_map(|t| up.ends_with("src").then(|| self.at.get(t.as_str()).copied()).flatten()) {
                return Some(i);
            }
            dir = up;
        }
        self.only(&tries(rest))
    }

    /// 파이썬 모듈 글(`a.b` · `.b` · `..a.b`) → 파일
    fn py(&self, from: &str, dotted: &str) -> Option<usize> {
        let dots = dotted.len() - dotted.trim_start_matches('.').len();
        let path = dotted[dots..].replace('.', "/");
        if dots == 0 {
            return self.only(&[format!("{path}.py"), format!("{path}/__init__.py")]);
        }
        let mut parts: Vec<&str> = from.split('/').collect();
        parts.pop();
        for _ in 1..dots {
            parts.pop()?;
        }
        if !path.is_empty() {
            parts.push(&path);
        }
        let base = parts.join("/");
        [format!("{base}.py"), format!("{base}/__init__.py")].iter().find_map(|t| self.at.get(t.as_str()).copied())
    }
}

/// 들여온 이름 → (파일, 그 파일에서의 이름). `default` = 기본 내보내기, `*` = 모듈 통째.
type Imports = HashMap<String, (usize, String)>;

fn js_imports(src: &Src, code: &Code, files: &Files) -> Imports {
    let mut out = Imports::new();
    let statements = js_import_from().captures_iter(code.text).chain(js_require().captures_iter(code.text));
    for c in statements.filter(|c| code.live(c.get(0).map_or(0, |m| m.start()))) {
        let Some(target) = files.js(src.rel, &c[2]) else { continue };
        let names = &c[1];
        let (outer, inner) = names.split_once('{').map_or((names, ""), |(a, b)| (a, b.split('}').next().unwrap_or("")));
        for part in outer.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            match part.strip_prefix("* as ") {
                Some(n) => out.insert(n.trim().to_string(), (target, "*".to_string())),
                None => out.insert(part.to_string(), (target, "default".to_string())),
            };
        }
        for part in inner.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let (name, local) = part.split_once(" as ").or_else(|| part.split_once(':')).unwrap_or((part, part));
            out.insert(local.trim().to_string(), (target, name.trim().to_string()));
        }
    }
    out
}

/// 파일의 기본 내보내기 변수
fn js_default(code: &Code) -> Option<String> {
    js_named_default().captures(&code.mask).or_else(|| js_default_out().captures(&code.mask)).map(|c| c[1].to_string())
}

/// 다른 모듈의 `name` 이 가리키는 변수
fn js_exported(name: &str, code: &Code) -> Option<String> {
    if name == "default" || name == "*" {
        js_default(code)
    } else {
        Some(name.to_string())
    }
}

/// 글자 조각(따옴표 글)이나 같은 파일의 `const X = '…'` 이면 그 값
fn text_value<'a>(code: &Code<'a>, part: (usize, usize)) -> Option<&'a str> {
    if let Some(v) = code.literal(part) {
        return Some(v);
    }
    let name = code.slice(part);
    if !js_ident().is_match(name) {
        return None;
    }
    let define = regex::Regex::new(&format!(r"(?m)^[ \t]*(?:export\s+)?const\s+{}\s*(?::[^=\n]*)?=\s*", regex::escape(name))).ok()?;
    let mut found = define.find_iter(&code.mask);
    let (first, None) = (found.next()?, found.next()) else { return None };
    let &(from, to, end) = code.strings.get(&first.end())?;
    // 값 뒤에 다른 것이 붙으면(이어 붙이기 · 삼항) 모른다
    let after = code.mask[end..].trim_start_matches([' ', '\t']);
    let done = after.is_empty() || after.starts_with([';', '\n', '\r']) || after.starts_with("as const");
    (done && !code.text[from..to].contains("${")).then(|| &code.text[from..to])
}

/// 바탕 주소 글 → 앞 길. 남의 서버면 None.
fn base_path(url: &str) -> Option<String> {
    let url = url.split(['?', '#']).next().unwrap_or("");
    match url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")) {
        Some(rest) => {
            let (host, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
            here(host).then(|| path.to_string())
        }
        None => (!url.starts_with("//")).then(|| url.to_string()),
    }
}

/// baseURL 에 적힌 식 하나
fn base_of(root: &Path, rel: &str, ctx: &Ctx, file: usize, part: (usize, usize)) -> Base {
    ctx.env.borrow_mut().clear();
    let values = expand(ctx, file, part, 0);
    let names: Vec<String> = ctx.env.borrow().iter().cloned().collect();
    // `.env*` 값을 그 자리에 넣어 다시 읽는다 — 뒤에 붙이는 글(`${환경 변수}/api`)이 그대로 이어진다
    let mut filled = Vec::new();
    if !names.is_empty() {
        let Some(set) = env_values(root, rel, &names) else { return Base::Far };
        for (name, value) in set {
            ctx.given.borrow_mut().insert(name, value);
            filled.extend(expand(ctx, file, part, 0));
            ctx.given.borrow_mut().clear();
        }
        filled.retain(|v| !v.contains("{}"));
    }
    let written: Vec<&String> = values.iter().filter(|v| !v.contains("{}")).collect();
    if written.is_empty() {
        if names.is_empty() {
            return Base::Unreadable;
        }
        // 기본값 없는 환경 변수 — 개발 중계가 떼어 낼 수도 있어 값을 뺀 것과 넣은 것을 다 본다
        let tails = values.iter().filter_map(|v| v.strip_prefix("{}")).filter(|t| !t.contains("{}") && (t.is_empty() || t.starts_with('/')));
        let mut heads: BTreeSet<Vec<String>> = tails.map(segments).collect();
        if heads.is_empty() {
            return Base::Unreadable;
        }
        for v in &filled {
            let Some(path) = base_path(v) else { return Base::Far };
            heads.insert(segments(&path));
        }
        return Base::Env(heads.into_iter().collect());
    }
    if names.is_empty() && written.len() < values.len() {
        return Base::Unreadable;
    }
    // 적힌 기본값과 `.env*` 값 — 갈림마다 따로 본다
    let mut paths = Vec::new();
    for v in written.into_iter().chain(&filled) {
        match base_path(v) {
            Some(p) => paths.push(p),
            None => return Base::Far,
        }
    }
    paths.sort();
    paths.dedup();
    Base::Known(paths, true)
}

/// 객체 만들기 설정의 baseURL — 안 주면 Known([""], false).
fn instance_base(root: &Path, rel: &str, ctx: &Ctx, file: usize, open: usize) -> Base {
    let Some(code) = ctx.codes.get(file).and_then(Option::as_ref) else { return Base::Unreadable };
    let none = || Base::Known(vec![String::new()], false);
    let Some((args, _)) = code.args(open) else { return Base::Unreadable };
    let Some(&config) = args.first() else { return none() };
    if !code.masked(config).starts_with('{') {
        return Base::Unreadable;
    }
    let Some((fields, _)) = code.args(config.0) else { return Base::Unreadable };
    let mut base = none();
    for f in fields {
        let masked = code.masked(f);
        if masked.starts_with("...") {
            return Base::Unreadable; // 펼친 설정에 바탕 주소가 있을 수 있다
        }
        if masked == "baseURL" {
            base = base_of(root, rel, ctx, file, f);
        } else if let Some(v) = code.keyword(f, "baseURL", ':') {
            base = base_of(root, rel, ctx, file, v);
        }
    }
    base
}

fn instance_pattern(name: &str) -> Option<Regex> {
    Regex::new(&format!(r"(?:^|[^\w$.])({})\s*(?:\.\s*(get|post|put|delete|patch|head|request))?\s*(?:<[^()=;]*>)?\s*\(", regex::escape(name))).ok()
}

/// 객체 부름 하나 — `이름.get(길)` · `이름.request({url, method})` · `이름({url, method})` · `이름(길, {method})`
/// `object_only` = 감싼 함수라 설정 객체로 부른 것만 읽는다
#[allow(clippy::too_many_arguments)]
fn instance_calls(ctx: &Ctx, at_file: usize, file: &str, pattern: &Regex, base: &str, heads: &[Vec<String>], loose: bool, object_only: bool, out: &mut Vec<Call>) {
    let Some(code) = ctx.codes.get(at_file).and_then(Option::as_ref) else { return };
    for c in pattern.captures_iter(&code.mask) {
        let (Some(whole), Some(at)) = (c.get(0), c.get(1)) else { continue };
        // `function 이름(` · `new 이름(` 은 부름이 아니다
        let before = code.mask[..at.start()].trim_end();
        if before.ends_with("function") || before.ends_with("new") {
            continue;
        }
        let Some((args, _)) = code.args(whole.end() - 1) else { continue };
        let Some(&first) = args.first() else { continue };
        let verb = c.get(2).map(|m| m.as_str()).filter(|v| *v != "request");
        let object = code.masked(first).starts_with('{');
        if object_only && !(object && verb.is_none()) {
            continue;
        }
        let (url_part, config) = if object && verb.is_none() {
            let (Some(url), config) = (code.field(first, "url"), Some(first)) else { continue };
            (url, config)
        } else {
            (first, args.get(1).copied().filter(|a| verb.is_none() && code.masked(*a).starts_with('{')))
        };
        let method = match (verb, config) {
            (Some(v), _) => v.to_ascii_uppercase(),
            (None, Some(o)) => match code.field(o, "method") {
                Some(v) => code.literal(v).map_or_else(String::new, str::to_ascii_uppercase),
                None if code.masked(o).contains("...") || js_method().is_match(code.slice(o)) => String::new(),
                None => "GET".to_string(),
            },
            (None, None) => "GET".to_string(),
        };
        // 설정이 바탕 주소를 바꾸면 모른다
        if config.is_some_and(|o| code.field(o, "baseURL").is_some()) || args.iter().skip(1).any(|a| code.field(*a, "baseURL").is_some()) {
            continue;
        }
        for url in expand(ctx, at_file, url_part, 0) {
            let Some(path) = joined_url(base, &url) else { continue };
            // 온전한 주소를 적은 부름은 바탕 주소와 상관없다
            let whole = url.starts_with("http");
            let mut one = call(method.clone(), path, file, code.line(at.start()));
            one.loose = loose && !whole;
            if !whole {
                one.heads = heads.to_vec();
            }
            out.push(one);
        }
    }
}

/// 맨 `fetch(…)` · `axios.get(…)` — 주소 식을 상수까지 따라 읽는다
fn bare_calls(ctx: &Ctx, at_file: usize, file: &str, out: &mut Vec<Call>) {
    let Some(code) = ctx.codes.get(at_file).and_then(Option::as_ref) else { return };
    let axios = js_axios().captures_iter(&code.mask).filter_map(|c| c.get(0).map(|m| (m.start(), m.end() - 1, c.get(1).map(|v| v.as_str().to_ascii_uppercase()))));
    // 다른 것의 메서드(this.fetch)는 아니다
    let fetch = js_fetch().find_iter(&code.mask).filter(|m| {
        let before = code.mask[..m.start()].trim_end();
        !before.ends_with('.') || before.ends_with("window.") || before.ends_with("globalThis.")
    });
    for (start, open, verb) in axios.chain(fetch.map(|m| (m.start(), m.end() - 1, None))) {
        let Some((args, _)) = code.args(open) else { continue };
        let Some(&first) = args.first() else { continue };
        let method = verb.unwrap_or_else(|| method_of(code, start, args.get(1).copied()));
        for url in expand(ctx, at_file, first, 0) {
            if let Some(path) = joined_url("", &url) {
                out.push(call(method.clone(), path, file, code.line(start)));
            }
        }
    }
}

/// 방식과 길을 함께 넘기는 요청 도우미 — `apiRequest(host, 'GET', '/a/b')`
fn verb_path_calls(ctx: &Ctx, at_file: usize, file: &str, skip: &HashSet<String>, out: &mut Vec<Call>) {
    let Some(code) = ctx.codes.get(at_file).and_then(Option::as_ref) else { return };
    if !js_helper_word().is_match(code.text) {
        return;
    }
    for c in js_request().captures_iter(&code.mask) {
        let (Some(whole), Some(name)) = (c.get(0), c.get(1)) else { continue };
        let lower = name.as_str().to_ascii_lowercase();
        if skip.contains(name.as_str()) || !(lower.contains("request") || lower.contains("fetch")) || lower == "fetch" || code.mask[..name.start()].trim_end().ends_with("function") {
            continue;
        }
        let Some((args, _)) = code.args(whole.end() - 1) else { continue };
        let Some(method) = args.iter().find_map(|a| code.literal(*a).map(str::to_ascii_uppercase).filter(|m| VERBS.contains(&m.as_str()))) else { continue };
        for &a in &args {
            for url in expand(ctx, at_file, a, 0).into_iter().filter(|u| u.starts_with('/')) {
                if let Some(path) = joined_url("", &url) {
                    let mut one = call(method.clone(), path, file, code.line(name.start()));
                    one.loose = true;
                    out.push(one);
                }
            }
        }
    }
}

/// 다른 서버 주소에 이어 붙인 길 — `host + "/a/b/" + x` · `` `${host}/a/b` ``. 서버가 적은 앞 길에만 맞춘다
fn outbound_urls(code: &Code, file: &str, firsts: &HashSet<String>, out: &mut Vec<Call>) {
    let mut at: Vec<(&usize, &(usize, usize, usize))> = code.strings.iter().collect();
    at.sort();
    for (&quote, &(from, to, _)) in at {
        let body = &code.text[from..to];
        let path = if body.starts_with('/') && code.mask[..quote].trim_end().ends_with('+') {
            body
        } else if code.text.as_bytes()[quote] == b'`' && body.starts_with("${") {
            match body.split_once('}') {
                Some((_, rest)) if rest.starts_with('/') => rest,
                _ => continue,
            }
        } else {
            continue;
        };
        // 서버 앞 길의 첫 마디로 시작하는 것만
        if !path[1..].split(['/', '?', '$']).next().is_some_and(|s| firsts.contains(s)) {
            continue;
        }
        let path = segments(path.split(['?', '#']).next().unwrap_or(""));
        let mut one = call(String::new(), path, file, code.line(quote));
        one.outbound = true;
        out.push(one);
    }
}

/// 저장소 함수에 넘기는 요청 객체 — `이름({url, method})` · `이름(설정, {method, url})`. 주소와 방식이 둘 다 글자일 때만.
/// `skip` = 따로 읽는 이름(axios 객체), `from` = 그 이름이 저장소 코드인지
fn request_objects(ctx: &Ctx, at_file: usize, file: &str, from: impl Fn(&str) -> bool, skip: &HashSet<String>, out: &mut Vec<Call>) {
    let Some(code) = ctx.codes.get(at_file).and_then(Option::as_ref) else { return };
    if !code.text.contains("url") || !code.text.contains("method") {
        return;
    }
    for c in js_request().captures_iter(&code.mask) {
        let (Some(whole), Some(name)) = (c.get(0), c.get(1)) else { continue };
        if skip.contains(name.as_str()) || !from(name.as_str()) {
            continue;
        }
        // `function 이름(` 은 부름이 아니다
        if code.mask[..name.start()].trim_end().ends_with("function") {
            continue;
        }
        let Some((args, _)) = code.args(whole.end() - 1) else { continue };
        for &object in args.iter().filter(|a| code.masked(**a).starts_with('{')) {
            let (Some(url), Some(verb)) = (code.field(object, "url"), code.field(object, "method")) else { continue };
            // 서버의 길 등록 · 가짜 응답 · 바탕 주소를 따로 주는 것은 아니다
            if ["handler", "response", "baseURL", "baseUrl"].iter().any(|k| code.field(object, k).is_some()) {
                continue;
            }
            let Some(method) = code.literal(verb).map(str::to_ascii_uppercase).filter(|m| VERBS.contains(&m.as_str())) else { continue };
            for url in expand(ctx, at_file, url, 0).into_iter().filter(|u| u.starts_with('/')) {
                if let Some(path) = joined_url("", &url) {
                    let mut one = call(method.clone(), path, file, code.line(name.start()));
                    one.loose = true;
                    out.push(one);
                }
            }
        }
    }
}

/// axios 가 바탕 주소와 주소를 잇는 법 — 온전한 주소면 바탕을 버리고, 아니면 이어 붙인다. 앞이 빈칸이거나 글자 조각이 없으면 None.
fn joined_url(base: &str, url: &str) -> Option<Vec<String>> {
    let url = url.split(['?', '#']).next().unwrap_or("");
    let path = if url.starts_with("http://") || url.starts_with("https://") {
        base_path(url)?
    } else if url.starts_with("{}") || url.starts_with("//") || (base.is_empty() && !url.starts_with('/')) {
        return None;
    } else {
        format!("{base}/{url}")
    };
    let segments = segments(&path);
    segments.iter().any(|s| s != "{}").then_some(segments)
}

/// 화면 · 서버 파일 하나에서 그 파일만 보고 읽은 것
#[derive(Default)]
struct Scanned {
    apps: Vec<String>,
    under: Vec<((usize, String), Mount)>,
    declared: Vec<End>,
    global: Vec<Option<String>>,
    /// (파일, 객체 이름, 바탕 주소, 내보냈는지)
    instances: Vec<(usize, String, Base, bool)>,
    far: bool,
}

/// 객체 부름을 찾을 일 하나
struct Job {
    file: usize,
    name: String,
    prefix: String,
    heads: Vec<Vec<String>>,
    loose: bool,
    object_only: bool,
}

fn js_side(root: &Path, srcs: &[Src], codes: &[Option<Code>], files: &Files, declared: &mut Vec<End>, used: &mut Vec<Call>, mounts: &mut Mounts) {
    let js: Vec<usize> = (0..srcs.len()).filter(|&i| srcs[i].lang == Lang::Js && codes[i].is_some()).collect();
    let imports: HashMap<usize, Imports> = crate::links::par_map(&js, |&i| Some((i, js_imports(&srcs[i], codes[i].as_ref()?, files)))).into_iter().flatten().collect();
    // 파일마다 따로인 일은 여러 스레드에서(결과는 파일 차례). 상수 풀기의 기억(Ctx)은 일마다 새로 — 한 식을 푸는 동안만 쓴다
    let fresh = || Ctx { codes, imports: &imports, reads: Default::default(), env: RefCell::default(), given: RefCell::default() };
    let mut plain: Vec<Call> = crate::links::par_map(&js, |&i| {
        let mut found = Vec::new();
        bare_calls(&fresh(), i, srcs[i].rel, &mut found);
        found
    })
    .into_iter()
    .flatten()
    .collect();
    let scanned = crate::links::par_map(&js, |&i| {
        let mut out = Scanned::default();
        let Some(code) = codes[i].as_ref() else { return out };
        let rel = srcs[i].rel;
        // 서버 — 뿌리 앱 · 얹는 선 · .route() 선언
        // 아래 틀마다 꼭 있어야 하는 글자가 없으면 틀을 돌리지 않는다(화면 파일이 수천 개라 틀 값이 크다)
        let has = |words: &[&str]| words.iter().any(|w| code.text.contains(w));
        let names = |needed: bool, re: &Regex| -> HashSet<String> { if needed { re.captures_iter(&code.mask).map(|c| c[1].to_string()).collect() } else { HashSet::new() } };
        let (routers, apps) = (names(has(&["Router"]), js_router()), names(has(&["express", "fastify", "Fastify", "Koa"]), js_app()));
        out.apps = apps.iter().cloned().chain((!routers.contains("app")).then(|| "app".to_string())).collect();
        for c in has(&["use"]).then(|| js_use().captures_iter(&code.mask)).into_iter().flatten() {
            let (Some(whole), parent) = (c.get(0), c[1].to_string()) else { continue };
            if !(routers.contains(&parent) || out.apps.contains(&parent)) {
                continue;
            }
            let Some((args, _)) = code.args(whole.end() - 1) else { continue };
            let Some(&first) = args.first() else { continue };
            // 첫 인자가 글자면 앞 길, 라우터면 앞 길 없음, 그 밖의 식이면 모르는 앞 길
            let child = |part: (usize, usize)| -> Option<(usize, String)> {
                let name = code.slice(part);
                if routers.contains(name) {
                    return Some((i, name.to_string()));
                }
                let (target, export) = match imports.get(&i).and_then(|m| m.get(name)) {
                    Some((t, e)) => (*t, e.clone()),
                    None => {
                        let spec = name.strip_prefix("require(").and_then(|r| r.trim_end_matches(')').trim().strip_prefix(['\'', '"'])).map(|r| r.trim_end_matches(['\'', '"']))?;
                        (files.js(rel, spec)?, "default".to_string())
                    }
                };
                Some((target, js_exported(&export, codes[target].as_ref()?)?))
            };
            let (prefix, rest) = match code.literal(first) {
                Some(p) => (Some(p.to_string()), &args[1..]),
                None if child(first).is_some() => (Some(String::new()), &args[..]),
                None => (None, &args[1..]),
            };
            for node in rest.iter().filter_map(|a| child(*a)) {
                out.under.push((node, Mount { parent: (i, parent.clone()), prefix: prefix.clone(), replaces: false }));
            }
        }
        let chains = has(&["route"]);
        let gated = chains && js_gate().find_iter(code.text).any(|m| code.live(m.start()));
        for c in chains.then(|| js_route_chain().captures_iter(&code.mask)).into_iter().flatten() {
            let (Some(whole), receiver) = (c.get(0), &c[1]) else { continue };
            if !(routers.contains(receiver) || apps.contains(receiver) || gated && js_server().is_match(receiver)) {
                continue;
            }
            let Some((args, mut end)) = code.args(whole.end() - 1) else { continue };
            let Some(path) = args.first().and_then(|a| code.literal(*a)).filter(|p| p.starts_with('/')) else { continue };
            while let Some(v) = js_chain_verb().captures(&code.mask[end..]) {
                let Some((_, after)) = v.get(0).and_then(|m| code.args(end + m.end() - 1)) else { break };
                let method = if &v[1] == "all" { String::new() } else { v[1].to_ascii_uppercase() };
                out.declared.push(End { method, path: segments(path), file: rel.to_string(), line: code.line(whole.start()), open: true, slash: path.ends_with('/'), handler: Handler::Unknown });
                end = after;
            }
        }
        // 화면 — axios 객체와 바탕 주소
        for c in has(&["defaults"]).then(|| js_global_base().captures_iter(&code.mask)).into_iter().flatten() {
            let value = c.get(1).map(|m| (m.start(), m.start() + m.as_str().trim_end().len()));
            out.global.push(value.and_then(|v| text_value(code, v)).and_then(base_path));
        }
        let creates = has(&["create"]);
        let moved = creates && has(&["defaults", "config"]) && js_rebase().is_match(&code.mask);
        for c in creates.then(|| js_instance().captures_iter(&code.mask)).into_iter().flatten() {
            let Some(whole) = c.get(0) else { continue };
            let base = if moved { Base::Unreadable } else { instance_base(root, srcs[i].rel, &fresh(), i, whole.end() - 1) };
            out.instances.push((i, c[2].to_string(), base, c.get(1).is_some()));
        }
        out.far = code.text.contains("baseURL") && js_far().captures_iter(code.text).any(|c| !here(&c[1])) && code.text.contains("axios");
        out
    });
    let mut instances: Vec<(usize, String, Base, bool)> = Vec::new();
    let mut global: Vec<Option<String>> = Vec::new();
    // 남의 서버를 부르는 파일 — 그것을 들여온 쪽의 요청 객체는 버린다
    let mut far: HashSet<usize> = HashSet::new();
    for (&i, one) in js.iter().zip(scanned) {
        mounts.apps.extend(one.apps.into_iter().map(|a| (i, a)));
        for (node, mount) in one.under {
            mounts.under.entry(node).or_default().push(mount);
        }
        declared.extend(one.declared);
        global.extend(one.global);
        instances.extend(one.instances);
        if one.far {
            far.insert(i);
        }
    }
    // 객체를 쓰는 곳 — 만든 파일과, 그것을 들여온 파일
    let mut taken: HashMap<usize, HashSet<String>> = HashMap::new();
    // 객체 부름을 찾을 일은 모아서 여러 스레드에서 찾는다
    let mut jobs: Vec<Job> = Vec::new();
    // 객체마다 쓰는 곳을 찾는 일은 따로라 여러 스레드에서, 모으기는 객체 차례대로
    let reached = crate::links::par_map(&instances, |(at, name, _, exported)| {
        let code = codes[*at].as_ref()?;
        let default = js_default(code).is_some_and(|d| &d == name);
        let listed = regex::Regex::new(&format!(r"export\s*\{{[^}}]*\b{}\b", regex::escape(name))).is_ok_and(|r| r.is_match(&code.mask));
        let mut users = vec![(*at, name.clone())];
        for (&i, names) in &imports {
            for (local, (target, export)) in names {
                let same = target == at && (default && (export == "default") || (*exported || listed) && export == name);
                if same && i != *at {
                    users.push((i, local.clone()));
                }
            }
        }
        users.sort();
        // 객체가 하나뿐인 파일이 그것을 감싸 내보낸 함수 — 부르는 쪽의 설정 객체가 그 바탕 주소로 간다
        let mut wrapped: Vec<(usize, String)> = Vec::new();
        if instances.iter().filter(|x| x.0 == *at).count() == 1 {
            for function in wrap::wrappers(code, name) {
                let default = js_default(code).is_some_and(|d| d == function);
                for (&i, names) in &imports {
                    for (local, (target, export)) in names {
                        if target == at && i != *at && (export == &function || default && export == "default") {
                            wrapped.push((i, local.clone()));
                        }
                    }
                }
                wrapped.push((*at, function));
            }
            wrapped.sort();
            wrapped.dedup();
        }
        Some((users, wrapped))
    });
    for ((at, _, base, _), reached) in instances.iter().zip(reached) {
        let Some((users, wrapped)) = reached else { continue };
        for (i, local) in users.iter().chain(&wrapped) {
            taken.entry(*i).or_default().insert(local.clone());
        }
        let (prefixes, heads, loose): (Vec<String>, Vec<Vec<String>>, bool) = match base {
            // 바탕 주소를 안 준 객체는 전역 값을 물려받는다
            Base::Known(_, false) if !global.is_empty() => continue,
            Base::Known(p, _) => (p.clone(), vec![Vec::new()], false),
            Base::Env(heads) => (vec![String::new()], heads.clone(), true),
            Base::Far => {
                far.insert(*at);
                continue;
            }
            Base::Unreadable => continue,
        };
        for ((i, local), object_only) in users.iter().map(|u| (u, false)).chain(wrapped.iter().map(|w| (w, true))) {
            if !codes[*i].as_ref().is_some_and(|c| c.text.contains(local.as_str())) {
                continue;
            }
            for prefix in &prefixes {
                jobs.push(Job { file: *i, name: local.clone(), prefix: prefix.clone(), heads: heads.clone(), loose, object_only });
            }
        }
    }
    // 같은 이름을 쓰는 파일이 수백이라 틀은 이름마다 한 번만 짓는다
    let names: Vec<&str> = jobs.iter().map(|j| j.name.as_str()).collect::<BTreeSet<_>>().into_iter().collect();
    let patterns: HashMap<&str, Option<Regex>> = names.iter().copied().zip(crate::links::par_map(&names, |&n| instance_pattern(n))).collect();
    let called = crate::links::par_map(&jobs, |job| {
        let mut found = Vec::new();
        if let Some(Some(pattern)) = patterns.get(job.name.as_str()) {
            instance_calls(&fresh(), job.file, srcs[job.file].rel, pattern, &job.prefix, &job.heads, job.loose, job.object_only, &mut found);
        }
        found
    });
    used.extend(called.into_iter().flatten());
    // 저장소 함수에 넘기는 요청 객체
    let none = HashSet::new();
    let passed = crate::links::par_map(&js, |&i| {
        let mut found = Vec::new();
        let names = &imports[&i];
        let own = |name: &str| -> bool {
            if name == "axios" {
                return global.is_empty();
            }
            match names.get(name) {
                Some((target, _)) => !far.contains(target) && !far.contains(&i),
                None => false,
            }
        };
        let (ctx, skip) = (fresh(), taken.get(&i).unwrap_or(&none));
        request_objects(&ctx, i, srcs[i].rel, own, skip, &mut found);
        verb_path_calls(&ctx, i, srcs[i].rel, skip, &mut found);
        found
    });
    used.extend(passed.into_iter().flatten());
    // 전역 바탕 주소(axios.defaults.baseURL) — 하나로 글자면 맨 axios 부름 앞에 붙고, 모르면 그 부름은 버린다
    if !global.is_empty() {
        let one = global.iter().all(|g| g.is_some() && g == &global[0]).then(|| global[0].clone()).flatten();
        let line_of: HashMap<&str, usize> = js.iter().map(|&i| (srcs[i].rel, i)).collect();
        let is_axios = |e: &End| line_of.get(e.file.as_str()).is_some_and(|&i| srcs[i].text.lines().nth(e.line.max(1) as usize - 1).is_some_and(|l| l.contains("axios")));
        match one {
            Some(base) => plain.iter_mut().filter(|c| is_axios(&c.end)).for_each(|c| c.end.path = segments(&base).into_iter().chain(c.end.path.clone()).collect()),
            None => plain.retain(|c| !is_axios(&c.end)),
        }
    }
    used.extend(plain);
}

/// `settings.API_V1_STR` 같은 상수 — 저장소의 파이썬 파일에서 그 이름에 준 글자가 하나뿐이면 그 값.
fn py_constant(name: &str, codes: &[(&Code, &str)]) -> Option<String> {
    let define = regex::Regex::new(&format!(r"(?m)^[ \t]*{}\s*(?::\s*str\s*)?=[ \t]*", regex::escape(name))).ok()?;
    let mut values = BTreeSet::new();
    for (code, _) in codes {
        for m in define.find_iter(&code.mask) {
            let &(from, to, end) = code.strings.get(&m.end())?;
            let after = code.mask[end..].trim_start_matches([' ', '\t']);
            if !(after.is_empty() || after.starts_with(['\n', '\r'])) {
                return None;
            }
            values.insert(code.text[from..to].to_string());
        }
    }
    (values.len() == 1).then(|| values.into_iter().next()).flatten()
}

fn py_side(srcs: &[Src], codes: &[Option<Code>], files: &Files, mounts: &mut Mounts) {
    let py: Vec<(usize, &Code)> = (0..srcs.len()).filter(|&i| srcs[i].lang == Lang::Py).filter_map(|i| Some((i, codes[i].as_ref()?))).collect();
    let all: Vec<(&Code, &str)> = py.iter().map(|&(i, c)| (c, srcs[i].rel)).collect();
    // 변수 → 만든 꼴: 앱 · 라우터(자기 앞 길)
    for &(i, code) in &py {
        for c in py_app().captures_iter(&code.mask) {
            mounts.apps.insert((i, c[1].to_string()));
        }
        for c in py_router().captures_iter(&code.mask) {
            let Some(whole) = c.get(0) else { continue };
            let key = if &c[2] == "APIRouter" { "prefix" } else { "url_prefix" };
            let own = code.args(whole.end() - 1).and_then(|(args, _)| args.iter().find_map(|a| code.keyword(*a, key, '=')).and_then(|v| code.literal(v))).unwrap_or("");
            mounts.own.insert((i, c[1].to_string()), own.to_string());
        }
    }
    for &(i, code) in &py {
        // 들여온 이름 → (파일, 이름). 모듈이면 이름은 "*"
        let mut imports = Imports::new();
        let rel = srcs[i].rel;
        for c in py_from().captures_iter(&code.mask) {
            let module = &c[1];
            let names = c[2].trim_matches(['(', ')']);
            for part in names.split(',').map(str::trim).filter(|p| !p.is_empty() && *p != "*") {
                let (name, local) = part.split_once(" as ").map_or((part, part), |(a, b)| (a.trim(), b.trim()));
                let sub = if module.ends_with('.') { format!("{module}{name}") } else { format!("{module}.{name}") };
                if let Some(m) = files.py(rel, &sub) {
                    imports.insert(local.to_string(), (m, "*".to_string()));
                } else if let Some(m) = files.py(rel, module) {
                    imports.insert(local.to_string(), (m, name.to_string()));
                }
            }
        }
        for c in py_plain_import().captures_iter(&code.mask) {
            if let Some(m) = files.py(rel, &c[1]) {
                imports.insert(c.get(2).map_or_else(|| c[1].to_string(), |a| a.as_str().to_string()), (m, "*".to_string()));
            }
        }
        for c in py_mount().captures_iter(&code.mask) {
            let (Some(whole), parent) = (c.get(0), c[1].to_string()) else { continue };
            let Some((args, _)) = code.args(whole.end() - 1) else { continue };
            let Some(&first) = args.first() else { continue };
            let spelled = code.slice(first);
            let node = match spelled.rsplit_once('.') {
                Some((module, var)) => imports.get(module).filter(|x| x.1 == "*").map(|x| (x.0, var.to_string())),
                None => match imports.get(spelled) {
                    Some((m, name)) if name != "*" => Some((*m, name.clone())),
                    _ => Some((i, spelled.to_string())),
                },
            };
            let Some(node) = node else { continue };
            let blueprint = &c[2] == "register_blueprint";
            let key = if blueprint { "url_prefix" } else { "prefix" };
            let given = args.iter().skip(1).find_map(|a| code.keyword(*a, key, '='));
            let prefix = match given {
                None => Some(String::new()),
                Some(v) => code.literal(v).map(str::to_string).or_else(|| py_constant(code.slice(v).rsplit('.').next().unwrap_or(""), &all)),
            };
            mounts.under.entry(node).or_default().push(Mount { parent: (i, parent), prefix, replaces: blueprint && given.is_some() });
        }
    }
}

/// Spring 의 context-path — 설정 파일들에 한 값이면 그것, 없으면 "", 값이 여럿이면 None.
/// 설정 파일은 색인에 없으므로 자바 파일이 있는 묶음의 `src/main/resources` 를 직접 본다.
fn spring_context(root: &Path, files: &[String]) -> Option<String> {
    let modules: BTreeSet<&str> = files.iter().filter(|f| f.ends_with(".java")).filter_map(|f| f.find("src/main/java/").map(|at| &f[..at])).collect();
    let mut configs: Vec<String> = Vec::new();
    for module in modules {
        for dir in ["src/main/resources", "src/main/resources/config", "config"] {
            // 링크 폴더가 뿌리 밖을 가리키면 이름도 보지 않는다
            let Ok(dir) = safe_rel(root, &format!("{module}{dir}")) else { continue };
            let entries = std::fs::read_dir(root.join(&dir)).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file()));
            configs.extend(entries.filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.starts_with("application") || n.starts_with("bootstrap")).map(|n| format!("{dir}/{n}")));
        }
    }
    let mut values = BTreeSet::new();
    for path in configs {
        let re = match path.rsplit_once('.').map(|x| x.1) {
            Some("properties") => spring_context_prop(),
            Some("yml" | "yaml") => spring_context_yml(),
            _ => continue,
        };
        let Some(text) = text_inside(root, &path, SEARCH_BYTES) else { continue };
        values.extend(re.captures_iter(&text).map(|c| c[1].trim_matches(['"', '\'']).trim_end_matches('/').to_string()));
    }
    match values.len() {
        0 => Some(String::new()),
        1 => values.into_iter().next().filter(|v| !v.contains("${")),
        _ => None,
    }
}

/// 저장소에서 확인되는 HTTP 부름 — files = 읽는 파일, all = 읽지 않는 것까지(설정 xml 을 찾는다).
/// 그 줄에서 시작하는 선언의 받는 이름. 이어 쓴 선언은 이름만 그 줄에 있고 `.route(` 는 다음 줄에 온다
fn receiver_at(text: &str, line: i32) -> Option<String> {
    let from: usize = text.split_inclusive('\n').take(line.max(1) as usize - 1).map(str::len).sum();
    let rest = text.get(from..)?;
    let first = rest.find('\n').unwrap_or(rest.len());
    let found = decl_receiver().captures(rest)?;
    (found.get(0)?.start() < first).then(|| found[1].to_string())
}

pub fn wires(root: &Path, files: &[String], all: &[String]) -> Vec<Wire> {
    // 선언 찾기는 아래 읽기 · 가리기와 서로 안 기대므로 함께 돌린다
    let found = {
        let (root, files) = (root.to_path_buf(), files.to_vec());
        std::thread::spawn(move || detect(&root, &files).0)
    };
    // 읽기 · 가리기는 파일마다 따로라 여러 스레드에서 한다(결과는 파일 차례)
    let names: Vec<&str> = files.iter().map(String::as_str).collect();
    let srcs: Vec<Src> = crate::links::par_map(&names, |&rel| {
        if is_test_file(rel) {
            return None;
        }
        let (lang, scripts_only) = lang_of(rel)?;
        let text = String::from_utf8_lossy(&std::fs::read(root.join(rel)).ok()?).into_owned();
        Some(Src { rel, text, lang, scripts_only })
    })
    .into_iter()
    .flatten()
    .collect();
    let mut roots = context_roots(root, all);
    // 서버 앞 길의 첫 마디 — 다른 언어의 글은 이것이 든 파일만 가린다
    let firsts: HashSet<String> = roots.iter().filter_map(|r| r.path.first().cloned()).collect();
    // 가리기는 부름 · 선언 · 들여오기가 있을 만한 글만
    let each: Vec<&Src> = srcs.iter().collect();
    let codes: Vec<Option<Code>> = crate::links::par_map(&each, |&s| {
        let wanted: &[&str] = match s.lang {
            Lang::Js => &["axios", "fetch", "import", "require(", ".use(", ".route(", "req.url", "equest"],
            Lang::Py => &["router", "blueprint", "Blueprint", "FastAPI", "Flask", "requests.", "import", "API", "PREFIX"],
            Lang::Go => &["http."],
            Lang::Java => &[],
        };
        let outward = || firsts.iter().any(|f| s.text.contains(&format!("\"/{f}")));
        (wanted.iter().any(|w| s.text.contains(w)) || outward()).then(|| Code::new(&s.text, s.lang, s.scripts_only))
    });
    let index = Files::new(srcs.iter().map(|s| s.rel).collect());
    let mut used: Vec<Call> = Vec::new();
    let read_codes: Vec<(&Src, &Code)> = srcs.iter().zip(&codes).filter_map(|(s, code)| Some((s, code.as_ref()?))).collect();
    let plain = crate::links::par_map(&read_codes, |&(s, code)| {
        let (mut used, mut raw): (Vec<Call>, Vec<Root>) = (Vec::new(), Vec::new());
        if s.lang != Lang::Js {
            let mut plain = Vec::new();
            calls(code, s.lang, s.rel, &mut plain);
            used.extend(plain.into_iter().map(|end| Call { end, heads: vec![Vec::new()], loose: false, outbound: false }));
        } else {
            raw_routes(code, s.rel, &mut raw);
        }
        if matches!(s.lang, Lang::Js | Lang::Java) && !firsts.is_empty() {
            outbound_urls(code, s.rel, &firsts, &mut used);
        }
        (used, raw)
    });
    for (calls, raw) in plain {
        used.extend(calls);
        roots.extend(raw);
    }
    let mut declared = found.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
    let mut mounts = Mounts::default();
    js_side(root, &srcs, &codes, &index, &mut declared, &mut used, &mut mounts);
    py_side(&srcs, &codes, &index, &mut mounts);
    let spring = spring_context(root, files);

    // 선언에 앞 길을 붙인다 — 앞 길을 모르는 선언은 뺀다
    let mut routes: Vec<End> = Vec::new();
    for end in declared {
        let Some(&i) = index.at.get(end.file.as_str()) else { continue };
        let lang = srcs[i].lang;
        match lang {
            Lang::Java => {
                if let Some(context) = &spring {
                    let path = segments(context).into_iter().chain(end.path.clone()).collect();
                    routes.push(End { path, open: false, ..end });
                }
            }
            Lang::Js | Lang::Py => {
                // 그 줄의 받는 이름(`router.get(` · `@router.get(`) — nest 는 꾸밈이라 받는 이름이 없다
                let receiver = receiver_at(&srcs[i].text, end.line);
                let node = receiver.map(|r| (i, r));
                let mounted = node.as_ref().filter(|n| mounts.under.contains_key(*n));
                match mounted {
                    Some(node) => {
                        for (prefix, replaces) in mounts.prefixes(node, 0).into_iter().flatten() {
                            let own = mounts.own.get(node).map_or(0, |o| segments(o).len());
                            let below = if replaces { end.path.get(own..).unwrap_or_default().to_vec() } else { end.path.clone() };
                            let path = segments(&prefix).into_iter().chain(below).collect();
                            routes.push(End { method: end.method.clone(), path, file: end.file.clone(), line: end.line, open: false, slash: end.slash, handler: Handler::Unknown });
                        }
                    }
                    None if !end.open => routes.push(end),
                    None => {}
                }
            }
            Lang::Go => {
                if !end.open {
                    routes.push(end);
                }
            }
        }
    }
    // 맨 http 서버의 꼭 맞는 갈림은 선언과 같다
    routes.extend(roots.iter().filter(|r| !r.under).map(|r| End { method: r.method.clone(), path: r.path.clone(), file: r.file.clone(), line: r.line, open: false, slash: false, handler: Handler::Unknown }));

    // 맞춤 — 꼭 하나일 때만
    let mut by_length: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (at, r) in routes.iter().enumerate() {
        by_length.entry(r.path.len()).or_default().push(at);
    }
    let allows = |route: &str, call: &str| route.is_empty() || call.is_empty() || route.split(',').any(|m| m == call);
    let mut out = Vec::new();
    for Call { end: call, heads, loose, outbound } in &used {
        let mut found: Vec<(String, i32, Vec<String>)> = Vec::new();
        let add = |found: &mut Vec<(String, i32, Vec<String>)>, file: &str, line: i32, path: &[String]| {
            // 같은 선언이 두 앞 길로 들어온 것은 하나로 친다
            if !found.iter().any(|f| f.0 == file && f.1 == line) {
                found.push((file.to_string(), line, path.to_vec()));
            }
        };
        let exact = !*outbound && !(*loose && (call.path.len() < 2 || call.method.is_empty()));
        for head in heads.iter().filter(|_| exact) {
            let path: Vec<String> = head.iter().chain(&call.path).cloned().collect();
            let fits = by_length.get(&path.len()).into_iter().flatten().map(|&at| &routes[at]).filter(|r| allows(&r.method, &call.method) && matches(&r.path, &path));
            for r in fits {
                add(&mut found, &r.file, r.line, &path);
            }
        }
        // 꼭 맞는 선언이 없으면 그 길을 품는 서버 앞 길(가장 긴 것)
        if found.is_empty() {
            for head in heads {
                let path: Vec<String> = head.iter().chain(&call.path).cloned().collect();
                let under = || roots.iter().filter(|r| r.under && path.starts_with(&r.path) && (r.home.is_empty() || !call.file.starts_with(&r.home)));
                let Some(long) = under().map(|r| r.path.len()).max() else { continue };
                for r in under().filter(|r| r.path.len() == long) {
                    add(&mut found, &r.file, r.line, &path);
                }
            }
        }
        // 앞 길 가운데 하나의 파일이 여러 줄이면 첫 줄
        found.dedup_by(|a, b| a.0 == b.0);
        let [(to, to_line, path)] = found.as_slice() else { continue };
        if *to == call.file {
            continue;
        }
        let method = if call.method.is_empty() { String::new() } else { format!("{} ", call.method) };
        out.push(Wire { file: call.file.clone(), line: call.line, text: format!("{method}/{}", path.join("/")), to: to.clone(), to_line: *to_line });
    }
    out.sort_by(|a, b| (&a.file, a.line, &a.text, &a.to, a.to_line).cmp(&(&b.file, b.line, &b.text, &b.to, b.to_line)));
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::testkit::temp;

    /// (경로, 글)들 → `부른 곳 글 -> 받는 곳`. `.env` 와 설정 파일은 색인에 없으므로 files 에서 뺀다
    fn wired(name: &str, sources: &[(&str, &str)]) -> Vec<String> {
        let dir = temp(&format!("wire-{name}"));
        for (rel, text) in sources {
            std::fs::create_dir_all(dir.join(rel).parent().unwrap()).unwrap();
            std::fs::write(dir.join(rel), text).unwrap();
        }
        let files: Vec<String> = sources.iter().map(|s| s.0).filter(|f| lang_of(f).is_some()).map(String::from).collect();
        let all: Vec<String> = sources.iter().map(|s| s.0.to_string()).collect();
        let got = wires(&dir, &files, &all);
        let _ = std::fs::remove_dir_all(&dir);
        got.iter().map(|w| format!("{}:{} {} -> {}:{}", w.file, w.line, w.text, w.to, w.to_line)).collect()
    }

    /// 설정 파일은 목록을 거치지 않고 이름으로 찾는다 — 저장소가 둔 링크가 뿌리 밖이나 끝없는 장치를 가리켜도, 아주 커도 읽지 않는다
    #[test]
    fn web_xml_is_read_only_inside_the_project_and_up_to_a_size() {
        let d = temp("wire-web-xml");
        let (root, inf) = (d.join("proj"), d.join("proj/m/src/main/webapp/WEB-INF"));
        for dir in [&inf, &root.join("m/src/main/java")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(inf.join("jboss-web.xml"), "<jboss-web><context-root>/shop</context-root></jboss-web>\n").unwrap();
        std::fs::write(root.join("m/src/main/java/B.java"), "class B {}\n").unwrap();
        let class = "<servlet><servlet-class>B</servlet-class></servlet>\n";
        std::fs::write(d.join("web.xml"), class).unwrap();
        let files = ["m/src/main/java/B.java", "m/src/main/webapp/WEB-INF/jboss-web.xml"].map(String::from);
        let owner = || context_roots(&root, &files).into_iter().map(|r| r.file).collect::<Vec<_>>();
        let web = inf.join("web.xml");
        std::fs::write(&web, class).unwrap();
        assert_eq!(owner(), [files[0].as_str()], "안의 것은 읽는다");
        std::fs::File::options().write(true).open(&web).unwrap().set_len(crate::build::SEARCH_BYTES + 1).unwrap();
        assert_eq!(owner(), [files[1].as_str()], "너무 큰 web.xml 을 읽었다");
        for to in [d.join("web.xml"), "/dev/zero".into()] {
            std::fs::remove_file(&web).unwrap();
            std::os::unix::fs::symlink(&to, &web).unwrap();
            assert_eq!(owner(), [files[1].as_str()], "{} 를 읽었다", to.display());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn spring_settings_are_read_only_inside_the_project_and_up_to_a_size() {
        let d = temp("wire-spring");
        let (root, out) = (d.join("proj"), d.join("out"));
        let (res, conf) = (root.join("m/src/main/resources"), root.join("m/src/main/conf"));
        for dir in [&out, &conf] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(out.join("application.properties"), "server.context-path=/leak\n").unwrap();
        std::fs::write(conf.join("application.properties"), "server.context-path=/mine\n").unwrap();
        let found = || spring_context(&root, &["m/src/main/java/B.java".to_string()]);
        std::os::unix::fs::symlink(&conf, &res).unwrap();
        assert_eq!(found().as_deref(), Some("/mine"), "안을 가리키는 링크는 읽는다");
        std::fs::File::options().write(true).open(conf.join("application.properties")).unwrap().set_len(crate::build::SEARCH_BYTES + 1).unwrap();
        assert_eq!(found().as_deref(), Some(""), "너무 큰 설정을 읽었다");
        std::fs::remove_file(&res).unwrap();
        std::os::unix::fs::symlink(&out, &res).unwrap();
        assert_eq!(found().as_deref(), Some(""), "뿌리 밖 설정을 읽었다");
        let _ = std::fs::remove_dir_all(&d);
    }

    const APP: &str = "const express = require('express');\nconst app = express();\nconst users = require('./routes/users');\napp.use('/api/users', users);\n";
    const USERS: &str = "const express = require('express');\nconst router = express.Router();\nrouter.route('/').get(list).post(create);\nrouter.get('/:id', one);\nmodule.exports = router;\n";

    #[test]
    fn mounted_express_routes_meet_axios_instances_and_fetch() {
        let http = "import axios from 'axios';\nconst http = axios.create({ baseURL: '/api' });\nexport default http;\n";
        let page = "import http from './http';\nexport function load(id) {\n  http.get('/users');\n  http.post(`/users`, {});\n  fetch(`/api/users/${id}`);\n  navigate('/api/users');\n  const menu = [{ path: '/api/users', url: '/api/users' }];\n}\n";
        assert_eq!(
            wired("express", &[("server/app.js", APP), ("server/routes/users.js", USERS), ("web/src/http.js", http), ("web/src/page.js", page)]),
            ["web/src/page.js:3 GET /api/users -> server/routes/users.js:3", "web/src/page.js:4 POST /api/users -> server/routes/users.js:3", "web/src/page.js:5 GET /api/users/{} -> server/routes/users.js:4"]
        );
    }

    #[test]
    fn an_unknown_or_remote_base_address_draws_nothing() {
        let remote = "import axios from 'axios';\nconst gh = axios.create({ baseURL: 'https://api.example.com' });\ngh.get('/api/users');\n";
        let computed = "import axios from 'axios';\nconst c = axios.create({ baseURL: baseFor(tenant) });\nc.get('/api/users');\n";
        let spread = "import axios from 'axios';\nconst s = axios.create({ ...defaults });\ns.get('/api/users');\n";
        let server = [("server/app.js", APP), ("server/routes/users.js", USERS)];
        for (name, client) in [("remote", remote), ("computed", computed), ("spread", spread)] {
            assert_eq!(wired(name, &[server[0], server[1], ("web/a.js", client)]), Vec::<String>::new(), "{name}");
        }
        // 전역 바탕 주소를 물려받는 객체는 그 값을 모른다
        let inherits = "import axios from 'axios';\naxios.defaults.baseURL = window.API;\nconst i = axios.create({ timeout: 1 });\ni.get('/api/users');\n";
        assert_eq!(wired("inherits", &[server[0], server[1], ("web/a.js", inherits)]), Vec::<String>::new());
    }

    #[test]
    fn request_objects_need_a_written_url_and_method_and_one_route() {
        let main = "from fastapi import APIRouter, FastAPI\nfrom app import items\napp = FastAPI()\napi = APIRouter()\napi.include_router(items.router)\napp.include_router(api, prefix=settings.API_V1_STR)\n";
        let items = "from fastapi import APIRouter\nrouter = APIRouter(prefix=\"/items\")\n\n@router.get(\"/{item_id}\")\ndef read(item_id: int):\n    pass\n\n@router.post(\"/\")\ndef make():\n    pass\n";
        let config = "class Settings:\n    API_V1_STR: str = \"/api/v1\"\n";
        let core = "export function request(config, options) {}\n";
        let sdk = "import { request } from './core';\nexport const read = () => request(OpenAPI, { method: 'GET', url: '/api/v1/items/{item_id}' });\nexport const make = () => request(OpenAPI, {\n  method: 'POST',\n  url: '/api/v1/items/',\n});\nexport const mock = () => request({ method: 'GET', url: '/api/v1/items/{item_id}', response: {} });\nexport const open = () => request({ url: '/api/v1/items/{item_id}' });\n";
        let server = [("app/main.py", main), ("app/items.py", items), ("app/config.py", config)];
        assert_eq!(
            wired("sdk", &[server[0], server[1], server[2], ("web/core.ts", core), ("web/sdk.ts", sdk)]),
            ["web/sdk.ts:2 GET /api/v1/items/{item_id} -> app/items.py:4", "web/sdk.ts:3 POST /api/v1/items -> app/items.py:8"]
        );
    }

    #[test]
    fn a_wrapper_that_passes_the_config_on_uses_its_instance_base() {
        let base = "const GATE = import.meta.env.VITE_GATE || '/g';\nexport const BASE = `${GATE}/api`;\n";
        let page = "import { request } from './http';\nexport const load = () => request<User[]>({ url: '/users', method: 'GET' });\nexport const odd = () => request('/users');\n";
        let server = "const express = require('express');\nconst app = express();\nconst users = require('./routes/users');\napp.use('/gate/api/users', users);\n";
        let run = |name: &str, http: &str| wired(name, &[("srv/app.js", server), ("srv/routes/users.js", USERS), ("web/base.ts", base), ("web/http.ts", http), ("web/page.ts", page), ("web/.env", "VITE_GATE=/gate\n")]);
        let head = "import axios from 'axios';\nimport { BASE } from './base';\nconst http = axios.create({ baseURL: RELAY ? BASE : '/direct/api' });\n";
        let passes = format!("{head}export async function request<T>(config: Config, opts?: Opts): Promise<T> {{\n  const got = await http.request<T>({{ ...config, params: {{ ...config.params }} }});\n  return got.data;\n}}\n");
        assert_eq!(run("wrap", &passes), ["web/page.ts:2 GET /gate/api/users -> srv/routes/users.js:3"]);
        let arrow = format!("{head}export const request = (config: Config) => http(config);\n");
        assert_eq!(run("wrap-arrow", &arrow), ["web/page.ts:2 GET /gate/api/users -> srv/routes/users.js:3"]);
        // 주소를 바꾸거나, 받은 것을 안 넘기거나, 객체가 둘이면 어디로 가는지 모른다
        for (name, body) in [
            ("wrap-url", "export const request = (config) => http.request({ ...config, url: prefix + config.url });\n"),
            ("wrap-set", "export function request(config) {\n  config.url = prefix + config.url;\n  return http.request(config);\n}\n"),
            ("wrap-drop", "export const request = (config) => http.request({ url: '/health' });\n"),
            ("wrap-two", "const other = axios.create({ baseURL: '/x' });\nexport const request = (config) => http.request(config);\n"),
        ] {
            assert_eq!(run(name, &format!("{head}{body}")), Vec::<String>::new(), "{name}");
        }
    }

    #[test]
    fn a_base_from_env_files_may_be_stripped_or_kept() {
        let controller = "package a;\nimport org.springframework.web.bind.annotation.*;\n@RestController\n@RequestMapping(\"/system/user\")\npublic class UserController {\n  @GetMapping(\"/list\")\n  public Object list() { return null; }\n}\n";
        let yml = "server:\n  port: 8080\n  servlet:\n    context-path: /\n";
        let http = "import axios from 'axios';\nconst service = axios.create({ baseURL: process.env.VUE_APP_BASE_API });\nexport default service;\n";
        let api = "import request from '@/utils/request';\nexport function listUser() {\n  return request({ url: '/system/user/list', method: 'get' });\n}\n";
        let at = |name: &str, env: &str| {
            wired(
                name,
                &[("admin/src/main/java/a/UserController.java", controller), ("admin/src/main/resources/application.yml", yml), ("ui/.env.development", env), ("ui/src/utils/request.js", http), ("ui/src/api/user.js", api)],
            )
        };
        assert_eq!(at("env", "VUE_APP_BASE_API = '/dev-api'\n"), ["ui/src/api/user.js:3 GET /system/user/list -> admin/src/main/java/a/UserController.java:6"]);
        assert_eq!(at("env-remote", "VUE_APP_BASE_API=https://api.example.com\n"), Vec::<String>::new());
    }

    #[test]
    fn an_empty_fallback_of_a_runtime_value_keeps_the_path_segment() {
        let app = "const express = require('express');\nconst app = express();\napp.delete('/api/centers/:id/quotas/:q', a);\napp.delete('/api/centers/quotas/:q', b);\n";
        let page = "const base = window.config || '/api';\nfunction drop(ctx, q) {\n  const id = ctx.id ?? '';\n  fetch(`${base}/centers/${id}/quotas/${q}`, { method: 'DELETE' });\n}\n";
        assert_eq!(wired("fallback", &[("server/app.js", app), ("web/x.js", page)]), ["web/x.js:4 DELETE /api/centers/{}/quotas/{} -> server/app.js:3"]);
    }

    #[test]
    fn a_constant_is_the_one_visible_from_the_call() {
        let app = "const express = require('express');\nconst app = express();\napp.get('/api/books', a);\napp.get('/api/pens', b);\napp.get('/api/top', c);\n";
        let page = "const top = '/api/top';\nfunction books() {\n  const path = '/api/books';\n  fetch(path);\n}\nfunction pens() {\n  const path = '/api/pens';\n  if (ready) {\n    fetch(path);\n  }\n  fetch(top);\n}\nfunction other(path) {\n  fetch(path);\n}\nfunction named(top) {\n  fetch(top);\n}\nconst each = (list) => list.map((top) => fetch(top));\nfunction inner() {\n  let top = pick();\n  fetch(top);\n}\n";
        assert_eq!(
            wired("scoped", &[("server/app.js", app), ("web/x.js", page)]),
            ["web/x.js:4 GET /api/books -> server/app.js:3", "web/x.js:9 GET /api/pens -> server/app.js:4", "web/x.js:11 GET /api/top -> server/app.js:5"]
        );
    }

    #[test]
    fn a_route_chain_split_over_lines_is_still_mounted() {
        let routes = "const express = require('express');\nconst router = express.Router();\nrouter\n  .route('/:id')\n  .get(one)\n  .delete(drop);\nmodule.exports = router;\n";
        let page = "fetch(`/api/users/${id}`);\n";
        assert_eq!(wired("split-chain", &[("server/app.js", APP), ("server/routes/users.js", routes), ("web/x.js", page)]), ["web/x.js:1 GET /api/users/{} -> server/routes/users.js:3"]);
    }

    #[test]
    fn two_routes_for_one_call_draw_nothing() {
        let one = "const express = require('express');\nconst app = express();\napp.get('/things/all', a);\n";
        let two = "const express = require('express');\nconst app = express();\napp.get('/things/all', b);\n";
        let call = "fetch('/things/all');\n";
        assert_eq!(wired("two", &[("a/app.js", one), ("b/app.js", two), ("web/x.js", call)]), Vec::<String>::new());
        assert_eq!(wired("one", &[("a/app.js", one), ("web/x.js", call)]), ["web/x.js:1 GET /things/all -> a/app.js:3"]);
    }

    #[test]
    fn a_blueprint_prefix_given_at_registration_replaces_its_own() {
        let app = "from flask import Flask\nfrom views import bp\napp = Flask(__name__)\napp.register_blueprint(bp, url_prefix='/v2')\n";
        let views = "from flask import Blueprint\nbp = Blueprint('v', __name__, url_prefix='/v1')\n\n@bp.get('/users')\ndef users():\n    pass\n";
        let call = "fetch('/v2/users');\nfetch('/v1/users');\n";
        assert_eq!(wired("flask", &[("srv/app.py", app), ("srv/views.py", views), ("web/x.js", call)]), ["web/x.js:1 GET /v2/users -> srv/views.py:4"]);
    }
}
