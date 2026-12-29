//! HTTP 길 — 소스 글에 글자로 적힌 길 선언과 부르는 곳을 읽어, 처리 함수 · 부르는 함수를 잇는다.
//! 틀린 길을 말하느니 놓친다: 주석 · 여러 줄 글 안은 안 읽고, 계산해서 만든 길 · 두 군데에 맞는 부름은 잇지 않는다.

use crate::index::Index;
use crate::xref::is_test_file;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

/// 길의 한쪽 — 선언이거나 부르는 곳
pub struct End {
    /// 모르면 "" , 여럿이면 "GET,POST"
    pub method: String,
    pub path: Vec<String>,
    pub file: String,
    pub line: i32,
    /// 다른 곳에서 앞 길을 붙일 수 있다(라우터 · 전체 앞 길 · 다른 앱에 얹음) — 답에 `...` 로 적는다
    pub open: bool,
    /// 선언에 끝 `/` 가 적혔다 — 맞춰 볼 때는 안 보고 답에만 적는다
    pub slash: bool,
    pub handler: Handler,
}

impl End {
    /// 답에 적는 꼴 — 앞 길을 모르면 `...`
    pub fn written(&self) -> String {
        let slash = if self.slash && !self.path.is_empty() { "/" } else { "" };
        format!("{}/{}{slash}", if self.open { "..." } else { "" }, self.path.join("/"))
    }
}

/// 선언에서 읽은 처리 함수의 단서
#[derive(Debug, PartialEq)]
pub enum Handler {
    Unknown,
    /// 꾸밈 꼴 — 바로 아래 정의 (이름, 줄)
    Below(String, i32),
    /// 부름 꼴 — 마지막 이름 인자
    Named(String),
}

pub struct Routes {
    pub declared: Vec<(End, Option<usize>)>,
    /// (부르는 함수, 처리 함수, 부른 줄) — View::path 의 extra
    pub links: Vec<(usize, usize, i32)>,
    /// links 와 같은 차례 — 그 이음이 닿은 선언의 자리
    pub via: Vec<usize>,
}

/// 꾸밈 꼴의 처리 함수를 찾는 줄 거리
const BELOW: i32 = 10;
/// 한 파일에서 읽는 인자 묶음의 윗선(바이트) — 닫히지 않은 괄호가 파일 끝까지 훑지 않게
const ARGS_MAX: usize = 4000;

#[derive(Clone, Copy, PartialEq)]
enum Lang {
    Py,
    Js,
    Java,
    Go,
}

fn lang_of(rel: &str) -> Option<(Lang, bool)> {
    match rel.rsplit_once('.')?.1 {
        "py" => Some((Lang::Py, false)),
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" => Some((Lang::Js, false)),
        // 화면 글 파일은 <script> 안만 읽는다
        "svelte" | "vue" => Some((Lang::Js, true)),
        "java" => Some((Lang::Java, false)),
        "go" => Some((Lang::Go, false)),
        _ => None,
    }
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        fn $name() -> &'static Regex {
            static R: OnceLock<Regex> = OnceLock::new();
            R.get_or_init(|| Regex::new($pat).expect("fixed regex"))
        }
    };
}
re!(script_block, r"(?is)<script\b[^>]*>(.*?)</script>");
re!(py_gate, r"(?m)^[ \t]*(?:from|import)[ \t]+(?:flask|fastapi|starlette|sanic|quart|bottle|litestar)");
re!(py_dec, r"(?m)^[ \t]*@([A-Za-z_][\w.]*)\.(get|post|put|delete|patch|options|head|route|api_route)[ \t]*\(");
re!(py_router, r"(?m)^[ \t]*([A-Za-z_]\w*)[ \t]*(?::[^=\n]*)?=[ \t]*(?:[\w.]+\.)?(APIRouter|Blueprint)[ \t]*\(");
re!(py_app, r"(?m)^[ \t]*([A-Za-z_]\w*)[ \t]*(?::[^=\n]*)?=[ \t]*(?:[\w.]+\.)?(?:FastAPI|Flask|Starlette|Quart|Sanic)[ \t]*\(");
re!(py_def, r"^(?:async[ \t]+)?def[ \t]+([A-Za-z_]\w*)");
re!(py_mounted, r"\.mount\s*\(\s*[^,()\n]*,\s*(?:WSGIMiddleware\s*\(\s*)?([A-Za-z_]\w*)");
re!(py_requests, r"\brequests\.(get|post|put|delete|patch|head)\s*\(");
re!(js_mounted, r#"\.use\s*\(\s*["'`]\s*["'`]\s*,([^\n]*)"#);
re!(js_word, r"[A-Za-z_$][\w$]*");
re!(js_gate, r#"(?:require\(\s*|from\s+)["'](?:express|koa|@koa/router|koa-router|fastify|restify)["']"#);
re!(js_call, r"\b([A-Za-z_$][\w$]*)\s*\.\s*(get|post|put|delete|patch|all|options|head)\s*\(");
re!(js_server, r"^(?:app|router|server|fastify|routes)$|(?:Router|router|App)$");
re!(js_router, r"(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=\n]*)?=\s*(?:new\s+)?(?:[A-Za-z_$][\w$]*\s*\.\s*|require\([^)]*\)\s*\.\s*)?[\w$]*Router\s*\(");
re!(js_app, r"(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=\n]*)?=\s*(?:express|fastify|Fastify|new\s+Koa)\s*\(");
re!(js_inline, r"^(?:async\s+)?(?:function\b[^(]*)?\(?\s*(?:req|ctx|request)\b");
re!(js_ident, r"^[A-Za-z_$][\w$]*$");
re!(js_fetch, r"\bfetch\s*\(");
re!(js_axios, r"\baxios(?:\s*\.\s*(get|post|put|delete|patch|head))?\s*\(");
re!(js_method, r#"\bmethod\s*:\s*["'`]"#);
re!(nest_event, r"@Controller\b|\bclass\s+[A-Za-z_$][\w$]*|@(Get|Post|Put|Delete|Patch|All|Options|Head)\s*\(");
re!(nest_method, r"^(?:(?:public|private|protected|async|static|override)\s+)*(?:\*\s*)?([A-Za-z_$][\w$]*)\s*(?:<[^>()]*>)?\s*\(");
re!(nest_global, r"\.\s*(?:setGlobalPrefix|enableVersioning)\s*\(");
re!(java_event, r"@(Controller|RestController|RequestMapping|GetMapping|PostMapping|PutMapping|DeleteMapping|PatchMapping)\b|\b(?:class|interface|enum|record)\s+[A-Za-z_]\w*");
re!(java_annotation, r"^@[A-Za-z_][\w.]*");
re!(java_modifier, r"^(?:public|protected|private|static|final|abstract|synchronized|default|sealed)\s");
re!(java_type, r"^(?:class|interface|enum|record)\b");
re!(java_name, r"([A-Za-z_]\w*)\s*\(");
re!(java_verb, r"RequestMethod\s*\.\s*([A-Z]+)|\b(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\b");
re!(go_gate, r#""(?:net/http|github\.com/gin-gonic/gin|github\.com/labstack/echo(?:/v\d+)?|github\.com/gorilla/mux)""#);
re!(go_call, r"\b([A-Za-z_]\w*)(?:\(\))?\s*\.\s*(HandleFunc|Handle|GET|POST|PUT|DELETE|PATCH|Any)\s*\(");
re!(go_group, r"\b([A-Za-z_]\w*)\s*:?=\s*([A-Za-z_]\w*)\s*\.\s*Group\s*\(");
re!(go_app, r"\b([A-Za-z_]\w*)\s*:?=\s*(?:gin\.(?:Default|New)|echo\.New|mux\.NewRouter|http\.NewServeMux)\s*\(");
re!(go_methods, r"^\s*\.\s*Methods\s*\(");
re!(go_client, r"\bhttp\.(Get|Post|Head)\s*\(");
re!(py_hole, r"\{[^{}]*\}");
re!(js_hole, r"\$\{(?:[^{}]|\{[^{}]*\})*\}");
re!(js_import, r#"(?:import|const|let|var)\s+([\w$\s{},*]+?)\s*(?:from\s+|=\s*require\(\s*)["']([^"']+)["']"#);
re!(go_verb_path, r"^(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS)\s+(/.*)$");

mod wire;
pub use wire::{wires, Wire};

/// 주석과 글자 알맹이를 빈칸으로 가린 사본 — 그 안의 것은 정규식에 안 걸린다. 자리(바이트)와 줄은 원문과 같다
struct Code<'a> {
    text: &'a str,
    mask: String,
    /// 따옴표 자리 → (알맹이 시작, 알맹이 끝, 닫는 따옴표 뒤)
    strings: HashMap<usize, (usize, usize, usize)>,
    /// 줄이 시작하는 자리
    lines: Vec<usize>,
}

impl<'a> Code<'a> {
    fn new(text: &'a str, lang: Lang, scripts_only: bool) -> Code<'a> {
        let src = text.as_bytes();
        let mut mask = src.to_vec();
        let mut strings = HashMap::new();
        let blank = |mask: &mut Vec<u8>, from: usize, to: usize| mask[from..to].iter_mut().filter(|b| **b != b'\n').for_each(|b| *b = b' ');
        let spans: Vec<(usize, usize)> = if scripts_only {
            script_block().captures_iter(text).filter_map(|c| c.get(1)).map(|m| (m.start(), m.end())).collect()
        } else {
            vec![(0, src.len())]
        };
        let mut done = 0;
        for &(from, to) in &spans {
            blank(&mut mask, done, from);
            done = to;
            let mut i = from;
            // 정규식 글자(/…/)를 가리려고 앞의 뜻 있는 바이트를 기억한다
            let mut last = b'(';
            while i < to {
                let (c, next) = (src[i], src.get(i + 1).copied().unwrap_or(0));
                let line_end = |at: usize| src[at..to].iter().position(|b| *b == b'\n').map_or(to, |n| at + n);
                if (lang == Lang::Py && c == b'#') || (lang != Lang::Py && c == b'/' && next == b'/') {
                    let end = line_end(i);
                    blank(&mut mask, i, end);
                    i = end;
                } else if lang != Lang::Py && c == b'/' && next == b'*' {
                    let end = text[i + 2..to].find("*/").map_or(to, |n| i + 4 + n);
                    blank(&mut mask, i, end);
                    i = end;
                } else if lang == Lang::Js && c == b'/' && b"(=,:[!&|?{};+->}\n".contains(&last) {
                    let (mut at, mut class) = (i + 1, false);
                    while at < to && src[at] != b'\n' && (class || src[at] != b'/') {
                        match src[at] {
                            b'\\' => at += 1,
                            b'[' => class = true,
                            b']' => class = false,
                            _ => {}
                        }
                        at += 1;
                    }
                    if at < to && src[at] == b'/' {
                        blank(&mut mask, i + 1, at);
                        i = at + 1;
                    } else {
                        i += 1;
                    }
                    last = b'/';
                } else if c == b'"' || c == b'\'' || (c == b'`' && matches!(lang, Lang::Js | Lang::Go)) {
                    let triple = matches!(lang, Lang::Py | Lang::Java) && src[i..to].starts_with(&[c, c, c]);
                    let width = if triple { 3 } else { 1 };
                    let many_lines = triple || c == b'`';
                    let mut at = i + width;
                    let mut closed = false;
                    while at < to {
                        if src[at] == b'\\' && !(lang == Lang::Go && c == b'`') {
                            at += 2;
                            continue;
                        }
                        if src[at] == c && (!triple || src[at..to].starts_with(&[c, c, c])) {
                            closed = true;
                            break;
                        }
                        if src[at] == b'\n' && !many_lines {
                            break;
                        }
                        at += 1;
                    }
                    // 한 줄 안에 안 닫히면 글자가 아니다(화면 글의 홑따옴표)
                    if closed || many_lines {
                        let at = at.min(to);
                        let end = (at + width).min(to);
                        blank(&mut mask, i + width, at);
                        if !triple {
                            strings.insert(i, (i + 1, at, end));
                        }
                        i = end;
                    } else {
                        i += 1;
                    }
                    last = b'"';
                } else {
                    if !c.is_ascii_whitespace() || c == b'\n' && last == b';' {
                        last = c;
                    }
                    i += 1;
                }
            }
        }
        blank(&mut mask, done, src.len());
        let mask = String::from_utf8_lossy(&mask).into_owned();
        let lines = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
        Code { text, mask, strings, lines }
    }

    fn line(&self, at: usize) -> i32 {
        self.lines.partition_point(|s| *s <= at) as i32
    }

    /// 원문에서 찾았으나 주석 · 글자 안이면 뺀다
    fn live(&self, at: usize) -> bool {
        self.mask.as_bytes().get(at) == self.text.as_bytes().get(at)
    }

    /// open 자리의 `(` `{` `[` 뒤 인자들(맨 바깥 쉼표로 나눔, 앞뒤 빈칸 뗌)과 닫는 괄호 뒤 자리
    fn args(&self, open: usize) -> Option<(Vec<(usize, usize)>, usize)> {
        let bytes = self.mask.as_bytes();
        let (mut depth, mut from, mut out) = (0usize, open + 1, Vec::new());
        let trimmed = |from: usize, to: usize| {
            let part = &self.mask[from..to];
            let start = from + (part.len() - part.trim_start().len());
            (start, start + part.trim().len())
        };
        for (at, byte) in bytes.iter().enumerate().skip(open).take(ARGS_MAX) {
            match byte {
                b'(' | b'{' | b'[' => depth += 1,
                b')' | b'}' | b']' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        let last = trimmed(from, at);
                        if last.1 > last.0 {
                            out.push(last);
                        }
                        return Some((out, at + 1));
                    }
                }
                b',' if depth == 1 => {
                    out.push(trimmed(from, at));
                    from = at + 1;
                }
                _ => {}
            }
        }
        None
    }

    fn slice(&self, part: (usize, usize)) -> &'a str {
        &self.text[part.0..part.1]
    }

    fn masked(&self, part: (usize, usize)) -> &str {
        &self.mask[part.0..part.1]
    }

    /// 인자가 글자 하나 그대로면 그 알맹이. 파이썬은 앞 글자(r · b · u)를 받고 f 는 안 받는다
    fn literal(&self, part: (usize, usize)) -> Option<&'a str> {
        let mut at = part.0;
        while at < part.1 && b"rRbBuU".contains(&self.text.as_bytes()[at]) {
            at += 1;
        }
        let &(from, to, end) = self.strings.get(&at)?;
        let body = &self.text[from..to];
        (end == part.1 && !(self.text.as_bytes()[at] == b'`' && body.contains("${"))).then_some(body)
    }

    /// `이름=값` · `이름: 값` 인자의 값 자리
    fn keyword(&self, part: (usize, usize), name: &str, sep: char) -> Option<(usize, usize)> {
        let rest = self.masked(part).strip_prefix(name)?.trim_start().strip_prefix(sep)?;
        (!rest.starts_with(sep)).then(|| (part.1 - rest.trim_start().len(), part.1))
    }

    /// 객체 글 `{ 이름: 값 }` 의 값 자리
    fn field(&self, object: (usize, usize), name: &str) -> Option<(usize, usize)> {
        if !self.masked(object).starts_with('{') {
            return None;
        }
        self.args(object.0)?.0.into_iter().find_map(|part| self.keyword(part, name, ':'))
    }

    /// at 부터 빈칸을 건너뛴 자리
    fn skip_space(&self, at: usize) -> usize {
        self.mask.len() - self.mask[at..].trim_start().len()
    }
}

fn segments(path: &str) -> Vec<String> {
    crate::links::sub_path(path).into_iter().map(|s| if s.contains("{}") { "{}".to_string() } else { s }).collect()
}

fn joined(prefix: &str, path: &str) -> Vec<String> {
    segments(&format!("{prefix}/{path}"))
}

/// 꾸밈(`@이름(...)`)들과 빈 줄을 건너뛴 다음 자리
fn past_annotations(code: &Code, mut at: usize) -> usize {
    loop {
        at = code.skip_space(at);
        let Some(found) = java_annotation().find(&code.mask[at..]) else { return at };
        at += found.end();
        let open = code.skip_space(at);
        if code.mask[open..].starts_with('(') {
            match code.args(open) {
                Some((_, end)) => at = end,
                None => return code.mask.len(),
            }
        }
    }
}

fn python(code: &Code, file: &str, out: &mut Vec<End>) {
    let web = py_gate().is_match(&code.mask);
    // 라우터 → 만들 때 준 앞 길(계산한 것이면 모름)
    let mut routers: HashMap<&str, String> = HashMap::new();
    for found in py_router().captures_iter(&code.mask) {
        let (whole, name, kind) = (found.get(0).unwrap(), &code.text[found.get(1).unwrap().range()], &found[2]);
        let key = if kind == "APIRouter" { "prefix" } else { "url_prefix" };
        let prefix = code.args(whole.end() - 1).and_then(|(args, _)| args.iter().find_map(|a| code.keyword(*a, key, '=')).and_then(|v| code.literal(v))).unwrap_or("");
        routers.insert(name, prefix.to_string());
    }
    let apps: HashSet<&str> = py_app().captures_iter(&code.mask).map(|c| &code.text[c.get(1).unwrap().range()]).collect();
    // 다른 앱에 얹은 앱 — 얹는 쪽의 앞 길이 붙는다
    let mounted: HashSet<&str> = py_mounted().captures_iter(&code.mask).map(|c| &code.text[c.get(1).unwrap().range()]).collect();
    for found in py_dec().captures_iter(&code.mask) {
        let whole = found.get(0).unwrap();
        let receiver = found[1].rsplit('.').next().unwrap_or("").to_string();
        let known = matches!(receiver.as_str(), "app" | "router" | "bp" | "blueprint" | "api") || receiver.ends_with("_router") || receiver.ends_with("_bp");
        if !web && !known {
            continue;
        }
        let Some((args, end)) = code.args(whole.end() - 1) else { continue };
        let first = args.first().and_then(|a| code.keyword(*a, "path", '=').or_else(|| code.keyword(*a, "rule", '=')).or(Some(*a)));
        let Some(path) = first.and_then(|a| code.literal(a)) else { continue };
        let prefix = routers.get(receiver.as_str()).map_or("", String::as_str);
        if !(path.starts_with('/') || path.is_empty() && !prefix.is_empty()) {
            continue;
        }
        let verb = &found[2];
        let method = if verb == "route" || verb == "api_route" {
            let listed: Vec<String> = args.iter().find_map(|a| code.keyword(*a, "methods", '=')).map_or_else(Vec::new, |v| {
                let items = code.args(v.0).map_or_else(Vec::new, |a| a.0);
                items.into_iter().filter_map(|i| code.literal(i)).map(str::to_ascii_uppercase).collect()
            });
            if listed.is_empty() { "GET".to_string() } else { listed.join(",") }
        } else {
            verb.to_ascii_uppercase()
        };
        // 꾸밈 아래의 다른 꾸밈 · 빈 줄 · 주석을 지나 def
        let at = past_annotations(code, end);
        let handler = py_def().captures(&code.mask[at..]).map_or(Handler::Unknown, |d| Handler::Below(d[1].to_string(), code.line(at)));
        let open = !(apps.contains(receiver.as_str()) || receiver == "app" && !routers.contains_key("app"));
        out.push(End { method, path: joined(prefix, path), file: file.to_string(), line: code.line(whole.start() + found[0].find('@').unwrap_or(0)), open: open || mounted.contains(receiver.as_str()), slash: path.ends_with('/'), handler });
    }
}

fn express(code: &Code, file: &str, out: &mut Vec<End>) {
    let gated = js_gate().find_iter(code.text).any(|m| code.live(m.start()));
    let names = |re: &Regex| -> HashMap<String, usize> { re.captures_iter(&code.mask).map(|c| (c[1].to_string(), c.get(0).unwrap().end() - 1)).collect() };
    let (routers, apps) = (names(js_router()), names(js_app()));
    let mounted: HashSet<&str> = js_mounted().captures_iter(&code.mask).flat_map(|c| js_word().find_iter(&code.text[c.get(1).unwrap().range()])).map(|m| m.as_str()).filter(|n| apps.contains_key(*n)).collect();
    for found in js_call().captures_iter(&code.mask) {
        let whole = found.get(0).unwrap();
        let receiver = &found[1];
        if !js_server().is_match(receiver) && !routers.contains_key(receiver) && !apps.contains_key(receiver) {
            continue;
        }
        let Some((args, _)) = code.args(whole.end() - 1) else { continue };
        if args.len() < 2 {
            continue;
        }
        let Some(path) = code.literal(args[0]).filter(|p| p.starts_with('/')) else { continue };
        let last = code.masked(args[args.len() - 1]);
        // 마지막 인자가 객체 · 글자 · 수면 처리 함수가 아니라 부름의 설정이다
        if last.is_empty() || last.starts_with(['{', '"', '\'', '`']) || last.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        if !gated && !args.iter().skip(1).any(|a| js_inline().is_match(code.masked(*a))) {
            continue;
        }
        let method = if &found[2] == "all" { String::new() } else { found[2].to_ascii_uppercase() };
        let handler = if js_ident().is_match(last) && !matches!(last, "true" | "false" | "null" | "undefined") { Handler::Named(last.to_string()) } else { Handler::Unknown };
        let prefix = routers.get(receiver).and_then(|open| code.args(*open)).and_then(|(a, _)| a.first().and_then(|o| code.field(*o, "prefix"))).and_then(|v| code.literal(v)).unwrap_or("");
        let open = !(apps.contains_key(receiver) || receiver == "app" && !routers.contains_key("app"));
        out.push(End { method, path: joined(prefix, path), file: file.to_string(), line: code.line(whole.start()), open: open || mounted.contains(receiver), slash: path.ends_with('/'), handler });
    }
}

/// (컨트롤러의 앞 길, 열림)
type Prefix = Option<(String, bool)>;

fn nest(code: &Code, file: &str, out: &mut Vec<End>) {
    if !code.text.contains("@nestjs/common") {
        return;
    }
    // 다음 클래스에 붙을 앞 길 · 지금 클래스의 앞 길(모르면 None)
    let (mut pending, mut current): (Option<Prefix>, Prefix) = (None, None);
    for found in nest_event().captures_iter(&code.mask) {
        let whole = found.get(0).unwrap();
        if let Some(verb) = found.get(1) {
            let Some((prefix, open)) = current.clone() else { continue };
            let Some((args, end)) = code.args(whole.end() - 1) else { continue };
            let path = match args.first() {
                None => "",
                Some(a) => match code.literal(*a) {
                    Some(path) => path,
                    None => continue,
                },
            };
            let at = past_annotations(code, end);
            let handler = nest_method().captures(&code.mask[at..]).map_or(Handler::Unknown, |m| Handler::Below(m[1].to_string(), code.line(at)));
            let method = if verb.as_str() == "All" { String::new() } else { verb.as_str().to_ascii_uppercase() };
            out.push(End { method, path: joined(&prefix, path), file: file.to_string(), line: code.line(whole.start()), open, slash: false, handler });
        } else if whole.as_str() == "@Controller" {
            let open = code.skip_space(whole.end());
            let args = if code.mask[open..].starts_with('(') { code.args(open).map(|a| a.0) } else { None };
            pending = Some(match args.as_deref() {
                None | Some([]) => Some((String::new(), false)),
                Some([one, ..]) if code.masked(*one).starts_with('{') => {
                    let extra = code.field(*one, "host").is_some() || code.field(*one, "version").is_some();
                    match code.field(*one, "path") {
                        None => Some((String::new(), extra)),
                        Some(v) => code.literal(v).map(|p| (p.to_string(), extra)),
                    }
                }
                Some([one, ..]) => code.literal(*one).map(|p| (p.to_string(), false)),
            });
        } else {
            current = pending.take().flatten();
        }
    }
}

/// 꾸밈 인자에서 길 — 길을 안 주면 [""], 계산한 길이면 None
fn java_paths<'a>(code: &Code<'a>, args: &[(usize, usize)]) -> Option<Vec<&'a str>> {
    let given = args.iter().find_map(|a| code.keyword(*a, "value", '=').or_else(|| code.keyword(*a, "path", '='))).or_else(|| {
        args.first().copied().filter(|a| code.masked(*a).starts_with(['"', '{']) || !code.masked(*a).contains('='))
    });
    let Some(given) = given else { return Some(vec![""]) };
    if code.masked(given).starts_with('{') {
        let items = code.args(given.0)?.0;
        return items.into_iter().map(|i| code.literal(i)).collect();
    }
    code.literal(given).map(|p| vec![p])
}

fn spring(code: &Code, file: &str, out: &mut Vec<End>) {
    if !code.text.contains("org.springframework.web") || code.mask.contains("@FeignClient") {
        return;
    }
    // 다음 클래스의 꾸밈(컨트롤러인가, 앞 길) · 지금 클래스(컨트롤러의 앞 길들)
    let (mut controller, mut prefixes): (bool, Option<Vec<&str>>) = (false, Some(vec![""]));
    let mut current: Vec<&str> = Vec::new();
    for found in java_event().captures_iter(&code.mask) {
        let whole = found.get(0).unwrap();
        let Some(kind) = found.get(1).map(|m| m.as_str()) else {
            current = if controller { prefixes.take().unwrap_or_default() } else { Vec::new() };
            (controller, prefixes) = (false, Some(vec![""]));
            continue;
        };
        if kind == "Controller" || kind == "RestController" {
            controller = true;
            continue;
        }
        let open = code.skip_space(whole.end());
        let (args, end) = if code.mask[open..].starts_with('(') {
            match code.args(open) {
                Some(got) => got,
                None => continue,
            }
        } else {
            (Vec::new(), whole.end())
        };
        // 뒤에 오는 것이 class 면 클래스의 앞 길
        let mut at = past_annotations(code, end);
        while let Some(word) = java_modifier().find(&code.mask[at..]) {
            at = past_annotations(code, at + word.end());
        }
        if java_type().is_match(&code.mask[at..]) {
            prefixes = java_paths(code, &args);
            continue;
        }
        let Some(paths) = java_paths(code, &args) else { continue };
        let method = match kind {
            "RequestMapping" => {
                let given = args.iter().find_map(|a| code.keyword(*a, "method", '=')).map_or("", |v| code.masked(v));
                java_verb().captures_iter(given).filter_map(|c| c.get(1).or_else(|| c.get(2)).map(|m| m.as_str().to_string())).collect::<Vec<_>>().join(",")
            }
            other => other.trim_end_matches("Mapping").to_ascii_uppercase(),
        };
        let handler = java_name().captures(&code.mask[at..]).map_or(Handler::Unknown, |m| Handler::Below(m[1].to_string(), code.line(at + m.get(1).unwrap().start())));
        for prefix in &current {
            for path in &paths {
                let below = match &handler {
                    Handler::Below(name, line) => Handler::Below(name.clone(), *line),
                    _ => Handler::Unknown,
                };
                out.push(End { method: method.clone(), path: joined(prefix, path), file: file.to_string(), line: code.line(whole.start()), open: false, slash: path.ends_with('/'), handler: below });
            }
        }
    }
}

fn go(code: &Code, file: &str, out: &mut Vec<End>) {
    if !go_gate().find_iter(code.text).any(|m| code.live(m.start())) {
        return;
    }
    let apps: HashSet<&str> = go_app().captures_iter(&code.mask).map(|c| &code.text[c.get(1).unwrap().range()]).collect();
    // 묶음 변수 → (앞 길, 뿌리가 앱인가)
    let mut groups: HashMap<&str, (String, bool)> = HashMap::new();
    for found in go_group().captures_iter(&code.mask) {
        let whole = found.get(0).unwrap();
        let (name, parent) = (&code.text[found.get(1).unwrap().range()], &code.text[found.get(2).unwrap().range()]);
        let (above, rooted) = groups.get(parent).cloned().unwrap_or_else(|| (String::new(), apps.contains(parent)));
        let part = code.args(whole.end() - 1).and_then(|(a, _)| a.first().and_then(|a| code.literal(*a)));
        groups.insert(name, (format!("{above}/{}", part.unwrap_or("{}")), rooted));
    }
    for found in go_call().captures_iter(&code.mask) {
        let whole = found.get(0).unwrap();
        let (receiver, verb) = (&found[1], &found[2]);
        let Some((args, end)) = code.args(whole.end() - 1) else { continue };
        if args.len() < 2 {
            continue;
        }
        let Some(mut path) = code.literal(args[0]) else { continue };
        let mut method = if matches!(verb, "HandleFunc" | "Handle" | "Any") { String::new() } else { verb.to_string() };
        if let Some(both) = go_verb_path().captures(path) {
            method = both[1].to_string();
            path = both.get(2).unwrap().as_str();
        }
        if !path.starts_with('/') {
            continue;
        }
        if let Some(m) = go_methods().find(&code.mask[end..]) {
            let listed = code.args(end + m.end() - 1).map_or_else(Vec::new, |a| a.0);
            method = listed.into_iter().filter_map(|i| code.literal(i)).collect::<Vec<_>>().join(",");
        }
        let (prefix, rooted) = groups.get(receiver).cloned().unwrap_or_else(|| (String::new(), receiver == "http" || apps.contains(receiver)));
        let last = code.masked(args[args.len() - 1]);
        let name = last.rsplit('.').next().unwrap_or("");
        let handler = if js_ident().is_match(name) && last.split('.').all(|p| js_ident().is_match(p)) && !last.contains('.') { Handler::Named(last.to_string()) } else { Handler::Unknown };
        out.push(End { method, path: joined(&prefix, path), file: file.to_string(), line: code.line(whole.start()), open: !rooted, slash: path.ends_with('/'), handler });
    }
}

/// 부르는 곳의 인자 → 주소 글. 글자로 모르는 조각은 "{}", 글자 조각이 하나도 없으면 None
fn url_of(code: &Code, arg: (usize, usize)) -> Option<String> {
    // 맨 바깥의 + 로 나눈다
    let (mut parts, mut from, mut depth) = (Vec::new(), arg.0, 0i32);
    for (at, b) in code.masked(arg).bytes().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'+' if depth == 0 => {
                parts.push((from, arg.0 + at));
                from = arg.0 + at + 1;
            }
            _ => {}
        }
    }
    parts.push((from, arg.1));
    let (mut url, mut written) = (String::new(), false);
    for (from, to) in parts {
        let raw = &code.text[from..to];
        let from = from + (raw.len() - raw.trim_start().len());
        let part = (from, from + raw.trim().len());
        let text = code.slice(part);
        let formatted = text.starts_with("f\"") || text.starts_with("f'");
        let quote = part.0 + usize::from(formatted || text.starts_with(['r', 'b']));
        match code.strings.get(&quote) {
            Some(&(start, stop, end)) if end == part.1 => {
                written = true;
                let body = &code.text[start..stop];
                if formatted {
                    url.push_str(&py_hole().replace_all(body, "{}"));
                } else if code.text.as_bytes()[quote] == b'`' {
                    url.push_str(&js_hole().replace_all(body, "{}"));
                } else {
                    url.push_str(body);
                }
            }
            _ => url.push_str("{}"),
        }
    }
    written.then_some(url)
}

/// 부르는 곳의 첫 인자 → 길 조각. 내 서버의 길로 읽을 수 없거나 글자 조각이 하나도 없으면 None
fn used_path(code: &Code, arg: (usize, usize)) -> Option<Vec<String>> {
    let url = url_of(code, arg)?;
    let url = url.split(['?', '#']).next().unwrap_or("");
    let path = match url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")) {
        Some(rest) => {
            let (host, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
            matches!(host.split(':').next(), Some("localhost" | "127.0.0.1" | "0.0.0.0")).then_some(path)?
        }
        // 앞이 빈칸(`${BASE}/users`)이면 남의 서버인지 앞 길이 무엇인지 모른다 — 잇지 않는다
        None if url.starts_with('/') && !url.starts_with("//") => url,
        None => return None,
    };
    let segments = segments(path);
    segments.iter().any(|s| s != "{}").then_some(segments)
}

/// 방식이 이름에 없는 부름 — axios(…) 는 모르고, fetch 는 설정이 없으면 GET, 설정 글에 method 가 있으면 그것
fn method_of(code: &Code, start: usize, config: Option<(usize, usize)>) -> String {
    if code.text[start..].starts_with("axios") {
        return String::new();
    }
    match config {
        None => "GET".to_string(),
        Some(o) if code.masked(o).starts_with('{') => match code.field(o, "method") {
            Some(v) => code.literal(v).map_or_else(String::new, str::to_ascii_uppercase),
            None if code.masked(o).contains("...") || js_method().is_match(code.slice(o)) => String::new(),
            None => "GET".to_string(),
        },
        Some(_) => String::new(),
    }
}

/// (부름이 시작하는 자리, `(` 자리, 글에 적힌 방식)
type Seen = (usize, usize, Option<String>);

fn calls(code: &Code, lang: Lang, file: &str, out: &mut Vec<End>) {
    let mut seen: Vec<Seen> = Vec::new();
    match lang {
        Lang::Py => seen.extend(py_requests().captures_iter(&code.mask).map(|c| (c.get(0).unwrap().start(), c.get(0).unwrap().end() - 1, Some(c[1].to_ascii_uppercase())))),
        Lang::Go => seen.extend(go_client().captures_iter(&code.mask).map(|c| (c.get(0).unwrap().start(), c.get(0).unwrap().end() - 1, Some(c[1].to_ascii_uppercase())))),
        Lang::Js => {
            seen.extend(js_axios().captures_iter(&code.mask).map(|c| (c.get(0).unwrap().start(), c.get(0).unwrap().end() - 1, c.get(1).map(|m| m.as_str().to_ascii_uppercase()))));
            seen.extend(js_fetch().find_iter(&code.mask).filter(|m| {
                // 다른 것의 메서드(this.fetch)는 아니다
                let before = code.mask[..m.start()].trim_end();
                !before.ends_with('.') || before.ends_with("window.") || before.ends_with("globalThis.")
            }).map(|m| (m.start(), m.end() - 1, None)));
        }
        Lang::Java => {}
    }
    for (start, open, verb) in seen {
        let Some((args, _)) = code.args(open) else { continue };
        let Some(path) = args.first().and_then(|a| used_path(code, *a)) else { continue };
        let method = verb.unwrap_or_else(|| method_of(code, start, args.get(1).copied()));
        out.push(End { method, path, file: file.to_string(), line: code.line(start), open: false, slash: false, handler: Handler::Unknown });
    }
}

/// (선언한 길, 부르는 곳) — 시험 파일은 뺀다
pub fn detect(root: &Path, files: &[String]) -> (Vec<End>, Vec<End>) {
    // 파일마다 따로 읽고 가를 수 있다 — 여러 스레드에서 하고 파일 차례대로 모은다(큰 저장소에서 한 줄로 읽으면 0.7초가 넘는다)
    let per = crate::links::par_map(files, |file| detect_file(root, file));
    let (mut declared, mut used, mut global) = (Vec::new(), Vec::new(), false);
    let mut nest_files = HashSet::new();
    for (file, found) in files.iter().zip(per) {
        let Some(found) = found else { continue };
        global |= found.global;
        if found.nest {
            nest_files.insert(file.clone());
        }
        declared.extend(found.declared);
        used.extend(found.used);
    }
    // nest 의 전체 앞 길 · 판 가르기는 다른 파일에 있다
    if global {
        declared.iter_mut().filter(|e| nest_files.contains(&e.file)).for_each(|e| e.open = true);
    }
    (declared, used)
}

/// 파일 하나에서 본 선언 · 부름
struct Found {
    declared: Vec<End>,
    used: Vec<End>,
    /// nest 의 전체 앞 길 · 판 가르기를 거는 파일
    global: bool,
    /// nest 선언이 있는 파일
    nest: bool,
}

fn detect_file(root: &Path, file: &str) -> Option<Found> {
    let (lang, scripts_only) = lang_of(file)?;
    if is_test_file(file) {
        return None;
    }
    let raw = std::fs::read(root.join(file)).ok()?;
    let text = String::from_utf8_lossy(&raw);
    // 길도 부름도 없는 파일은 가리지 않는다
    if !["get", "Get", "GET", "post", "Post", "POST", "put", "delete", "patch", "route", "Mapping", "fetch", "axios", "Handle", "Controller", "setGlobalPrefix", "enableVersioning", "Delete", "Put", "Patch", "All", "Options", "Head"].iter().any(|w| text.contains(w)) {
        return None;
    }
    let code = Code::new(&text, lang, scripts_only);
    let mut found = Found { declared: Vec::new(), used: Vec::new(), global: false, nest: false };
    let declared = &mut found.declared;
    match lang {
        Lang::Py => python(&code, file, declared),
        Lang::Js => {
            found.global = nest_global().is_match(&code.mask);
            express(&code, file, declared);
            let before = declared.len();
            nest(&code, file, declared);
            found.nest = declared.len() > before;
        }
        Lang::Java => spring(&code, file, declared),
        Lang::Go => go(&code, file, declared),
    }
    calls(&code, lang, file, &mut found.used);
    Some(found)
}

fn wildcard(segment: &str) -> bool {
    segment.starts_with(':') || segment.starts_with('{') && segment.ends_with('}') || segment.starts_with('<') && segment.ends_with('>') || segment.starts_with('*')
}

/// 선언한 길에 부른 길이 맞는가 — 조각 수가 같고, 선언의 빈칸은 아무 값이나 받고, 모르는 값("{}")은 빈칸에만 맞는다.
/// 글자 조각이 하나도 안 맞으면 아니다
pub fn matches(route: &[String], used: &[String]) -> bool {
    let mut literal = false;
    route.len() == used.len()
        && route.iter().zip(used).all(|(r, u)| {
            if wildcard(r) {
                return true;
            }
            literal = true;
            r == u
        })
        && literal
}

/// 부르는 곳마다 맞는 선언이 꼭 하나일 때만 잇는다. caller = 부른 자리를 담은 함수
fn link(declared: &[(End, Option<usize>)], used: &[End], caller: impl Fn(&End) -> Option<usize>) -> (Vec<(usize, usize, i32)>, Vec<usize>) {
    let allows = |route: &str, call: &str| route.is_empty() || call.is_empty() || route.split(',').any(|m| m == call);
    // 마지막 조각(글자)으로 후보를 좁힌다 — 길 · 부름이 많아도 곱으로 훑지 않게
    let mut by_length: HashMap<usize, Vec<usize>> = HashMap::new();
    for (at, (end, _)) in declared.iter().enumerate() {
        by_length.entry(end.path.len()).or_default().push(at);
    }
    let (mut links, mut via) = (Vec::new(), Vec::new());
    for call in used {
        let mut fits = by_length.get(&call.path.len()).into_iter().flatten().filter(|&&at| allows(&declared[at].0.method, &call.method) && matches(&declared[at].0.path, &call.path));
        let (Some(&at), None) = (fits.next(), fits.next()) else { continue };
        let (Some(handler), Some(from)) = (declared[at].1, caller(call)) else { continue };
        if from != handler {
            links.push((from, handler, call.line));
            via.push(at);
        }
    }
    (links, via)
}

/// name 이 이 파일에 밖 꾸러미에서 들여온 이름인가 — 그러면 저장소의 같은 이름과 잇지 않는다
fn from_package(text: &str, name: &str) -> bool {
    js_import().captures_iter(text).any(|c| {
        let source = &c[2];
        !(source.starts_with('.') || source.starts_with('/') || source.starts_with("@/") || source.starts_with('~') || source.starts_with('$'))
            && c[1].split(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '$')).any(|word| word == name)
    })
}

/// 길 선언 · 부름을 읽고 색인의 함수와 잇는다
pub fn build(root: &Path, files: &[String], idx: &Index) -> Routes {
    let (ends, used) = detect(root, files);
    let bare = |k: usize| idx.name(k).trim_start_matches('.');
    // 부름 꼴의 이름을 저장소에서 찾을 때만 만든다
    let mut everywhere: Option<HashMap<&str, Vec<usize>>> = None;
    let mut handler = |end: &End| -> Option<usize> {
        let fk = *idx.fix.get(&end.file)?;
        match &end.handler {
            Handler::Unknown => None,
            Handler::Below(name, line) => idx.defs_in(fk).filter(|&k| idx.is_function(k) && bare(k) == name && (idx.line_of(k) - line).abs() <= BELOW && idx.line_of(k) >= end.line).min_by_key(|&k| (idx.line_of(k) - line).abs()),
            Handler::Named(name) => {
                let one = |mut found: Vec<usize>| (found.len() == 1).then(|| found.remove(0));
                let here: Vec<usize> = idx.defs_in(fk).filter(|&k| idx.is_function(k) && bare(k) == name).collect();
                if !here.is_empty() {
                    return one(here);
                }
                let text = std::fs::read_to_string(root.join(&end.file)).unwrap_or_default();
                if from_package(&text, name) {
                    return None;
                }
                let all = everywhere.get_or_insert_with(|| {
                    let mut all: HashMap<&str, Vec<usize>> = HashMap::new();
                    for k in (0..idx.files.len()).flat_map(|fk| idx.defs_in(fk)).filter(|&k| idx.is_function(k) && !idx.is_test(k)) {
                        all.entry(bare(k)).or_default().push(k);
                    }
                    all
                });
                one(all.get(name.as_str()).cloned().unwrap_or_default())
            }
        }
    };
    let declared: Vec<(End, Option<usize>)> = ends.into_iter().map(|end| {
        let found = handler(&end);
        (end, found)
    }).collect();
    let (links, via) = link(&declared, &used, |call| idx.holder(&call.file, call.line));
    Routes { declared, links, via }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::testkit::temp;

    fn found(name: &str, sources: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
        let dir = temp(&format!("routes-{name}"));
        for (rel, text) in sources {
            std::fs::create_dir_all(dir.join(rel).parent().unwrap()).unwrap();
            std::fs::write(dir.join(rel), text).unwrap();
        }
        let files: Vec<String> = sources.iter().map(|s| s.0.to_string()).collect();
        let (declared, used) = detect(&dir, &files);
        let _ = std::fs::remove_dir_all(&dir);
        let shown = |e: &End| {
            let handler = match &e.handler {
                Handler::Unknown => "-".to_string(),
                Handler::Below(name, line) => format!("{name}@{line}"),
                Handler::Named(name) => format!("{name}()"),
            };
            format!("{} {} {}:{} {handler}", if e.method.is_empty() { "ANY" } else { &e.method }, e.written(), e.file, e.line)
        };
        let mut a: Vec<String> = declared.iter().map(&shown).collect();
        let mut b: Vec<String> = used.iter().map(&shown).collect();
        a.sort();
        b.sort();
        (a, b)
    }

    #[test]
    fn detects_each_framework_form() {
        let flask = "from flask import Flask, Blueprint\napp = Flask(__name__)\nbp = Blueprint('b', __name__, url_prefix='/admin')\n\n@app.route('/users/<int:uid>', methods=['GET', 'POST'])\ndef user(uid):\n    pass\n\n@app.route('/')\ndef home():\n    pass\n\n@bp.get('/stats')\n@login_required\ndef stats():\n    pass\n";
        let (got, _) = found("flask", &[("web/app.py", flask)]);
        assert_eq!(got, ["GET .../admin/stats web/app.py:13 stats@15", "GET / web/app.py:9 home@10", "GET,POST /users/<int:uid> web/app.py:5 user@6"]);

        let fast = "from fastapi import APIRouter, FastAPI\napp = FastAPI()\nrouter = APIRouter(prefix=\"/items\", tags=[\"items\"])\n\n@router.get(\n    \"/{item_id}\",\n    response_model=Item,\n    responses={404: {\"description\": \"no )\"}},\n)\nasync def read_item(item_id: int):\n    pass\n\n@app.post(\"/login\")\ndef login():\n    pass\n\n@app.api_route(path=\"/any\", methods=[\"PUT\"])\ndef put_any():\n    pass\n";
        let (got, _) = found("fast", &[("api/main.py", fast)]);
        assert_eq!(got, ["GET .../items/{item_id} api/main.py:5 read_item@10", "POST /login api/main.py:13 login@14", "PUT /any api/main.py:17 put_any@18"]);

        let express = "const express = require('express')\nconst app = express()\nconst router = express.Router()\napp.get('/health', (req, res) => res.send('ok'))\napp.post('/users', auth, createUser)\nrouter.delete('/users/:id', users.remove)\napp.get('title')\napi.get('/client', params)\napp.get('/opts', { headers })\n";
        let (got, _) = found("express", &[("srv/app.js", express)]);
        assert_eq!(got, ["DELETE .../users/:id srv/app.js:6 -", "GET /health srv/app.js:4 -", "POST /users srv/app.js:5 createUser()"]);
        let koa = "import Router from '@koa/router';\nconst router = new Router({ prefix: '/v1' });\nrouter.get('/ping', ping);\n";
        let (got, _) = found("koa", &[("srv/r.ts", koa)]);
        assert_eq!(got, ["GET .../v1/ping srv/r.ts:3 ping()"]);

        let nest = "import { Controller, Get, Post } from '@nestjs/common';\n\n@Controller('cats')\nexport class CatsController {\n  @Get()\n  findAll() {}\n\n  @Get(':id')\n  @HttpCode(200)\n  async findOne(@Param('id') id: string) {}\n\n  @Post(PATHS.create)\n  create() {}\n}\n\n@Controller({ path: 'dogs' })\nclass Dogs {\n  @Post('bark')\n  bark() {}\n}\n\n@Controller(PREFIX)\nclass Unknown {\n  @Get('x')\n  x() {}\n}\n\nclass NotAController {\n  @Get('y')\n  y() {}\n}\n";
        let (got, _) = found("nest", &[("src/cats.controller.ts", nest)]);
        assert_eq!(got, ["GET /cats src/cats.controller.ts:5 findAll@6", "GET /cats/:id src/cats.controller.ts:8 findOne@10", "POST /dogs/bark src/cats.controller.ts:18 bark@19"]);
        let main = "const app = await NestFactory.create(AppModule);\napp.setGlobalPrefix('api');\n";
        let (got, _) = found("nest-global", &[("src/cats.controller.ts", nest), ("src/main.ts", main)]);
        assert!(got.iter().all(|r| r.contains(" .../")), "전체 앞 길이 있으면 모두 열림: {got:?}");

        let spring = "import org.springframework.web.bind.annotation.*;\n\n@RestController\n@RequestMapping(\"/owners/{ownerId}\")\nclass PetController {\n\n  @GetMapping(\"/pets/new\")\n  public String initForm(Owner owner) { return \"x\"; }\n\n  @PostMapping\n  @ResponseBody\n  public ResponseEntity<List<Pet>> save() { return null; }\n\n  @RequestMapping(value = { \"/a\", \"/b\" }, method = RequestMethod.PUT)\n  void both() {}\n\n  @GetMapping(Paths.X)\n  void constant() {}\n}\n\n@Service\nclass NotAController {\n  @GetMapping(\"/no\")\n  void no() {}\n}\n";
        let (got, _) = found("spring", &[("src/main/java/PetController.java", spring)]);
        let f = "src/main/java/PetController.java";
        assert_eq!(got, [format!("GET /owners/{{ownerId}}/pets/new {f}:7 initForm@8"), format!("POST /owners/{{ownerId}} {f}:10 save@12"), format!("PUT /owners/{{ownerId}}/a {f}:14 both@15"), format!("PUT /owners/{{ownerId}}/b {f}:14 both@15")]);
        let feign = "import org.springframework.web.bind.annotation.*;\n@FeignClient(\"x\")\n@RestController\ninterface Client {\n  @GetMapping(\"/remote\")\n  String get();\n}\n";
        assert_eq!(found("feign", &[("src/C.java", feign)]).0, Vec::<String>::new());

        let go = "package main\nimport (\n  \"net/http\"\n  \"github.com/gin-gonic/gin\"\n)\nfunc main() {\n  http.HandleFunc(\"/ping\", ping)\n  mux.HandleFunc(\"POST /things/{id}\", h.create)\n  r := gin.Default()\n  v1 := r.Group(\"/v1\")\n  v1.GET(\"/users\", listUsers)\n  r.DELETE(\"/users/:id\", func(c *gin.Context) {})\n}\n";
        let (got, _) = found("go", &[("cmd/main.go", go)]);
        assert_eq!(got, ["ANY /ping cmd/main.go:7 ping()", "DELETE /users/:id cmd/main.go:12 -", "GET /v1/users cmd/main.go:11 listUsers()", "POST .../things/{id} cmd/main.go:8 -"]);

        // 부르는 곳
        let client = "export async function load(id) {\n  await fetch('/users')\n  await fetch(`/users/${user.id}?x=1`, { method: 'DELETE' })\n  await fetch('/users/' + id + '/posts', opts)\n  await axios.post(\"/login\", body)\n  await fetch('http://localhost:8000/items/5')\n  await fetch(`${BASE}/users`)\n}\n";
        let (_, used) = found("client", &[("web/client.ts", client)]);
        assert_eq!(used, [
            "ANY /users/{}/posts web/client.ts:4 -", "DELETE /users/{} web/client.ts:3 -", "GET /items/5 web/client.ts:6 -",
            "GET /users web/client.ts:2 -", "POST /login web/client.ts:5 -",
        ]);
        let py = "import requests\ndef go(n):\n    requests.get(f\"/users/{n}\")\n    requests.post('http://127.0.0.1/login')\n";
        let (_, used) = found("py-client", &[("tools/c.py", py)]);
        assert_eq!(used, ["GET /users/{} tools/c.py:3 -", "POST /login tools/c.py:4 -"]);
        let svelte = "<p>Don't stop</p>\n<script>\n  fetch('/a')\n</script>\n<p>fetch('/b')</p>\n";
        assert_eq!(found("svelte", &[("web/A.svelte", svelte)]).1, ["GET /a web/A.svelte:3 -"]);
    }

    #[test]
    fn written_path_is_kept_and_mounted_app_is_open() {
        // 끝 '/' 는 적힌 대로, 다른 앱에 얹은 앱의 길은 앞 길이 붙는다
        let py = "from fastapi import FastAPI\nfrom fastapi.middleware.wsgi import WSGIMiddleware\nfrom flask import Flask\nflask_app = Flask(__name__)\napp = FastAPI()\n\n@flask_app.route(\"/\")\ndef a():\n    pass\n\n@app.get(\"/items/\")\ndef b():\n    pass\n\napp.mount(\"/v1\", WSGIMiddleware(flask_app))\n";
        assert_eq!(found("mounted", &[("app/main.py", py)]).0, ["GET .../ app/main.py:7 a@8", "GET /items/ app/main.py:11 b@12"]);
        let js = "const express = require('express')\nconst app = express()\nconst sub = express()\nsub.get('/x/', h)\napp.use('/admin', sub)\napp.get('/y', h)\n";
        assert_eq!(found("mounted-js", &[("srv/a.js", js)]).0, ["GET .../x/ srv/a.js:4 h()", "GET /y srv/a.js:6 h()"]);
        let nest = "import { Controller, Get } from '@nestjs/common';\n@Controller('s')\nclass S {\n  @Get('/')\n  async *stream() {}\n}\n";
        assert_eq!(found("generator", &[("src/s.ts", nest)]).0, ["GET /s src/s.ts:4 stream@5"]);
    }

    #[test]
    fn computed_path_is_not_linked() {
        // 주석 · 여러 줄 글 · 계산한 길 · 시험 파일 · 남의 서버는 읽지 않는다
        let doc = "from fastapi import FastAPI\napp = FastAPI()\n\ndef include():\n    \"\"\"\n    ```python\n    @app.get(\"/doc\")\n    def x(): ...\n    ```\n    \"\"\"\n    # @app.get(\"/comment\")\n\n@app.get(PREFIX + \"/x\")\ndef a():\n    pass\n\n@app.get(f\"/{v}/y\")\ndef b():\n    pass\n";
        let test = "from fastapi import FastAPI\napp = FastAPI()\n@app.get(\"/in-test\")\ndef t():\n    pass\n";
        let js = "// app.get('/c1', h)\n/* fetch('/c2') */\nconst s = \"fetch('/c3')\"\nconst express = require('express')\nfunction f(url, a) {\n  fetch(url)\n  fetch(a + '/' + b)\n  fetch(`${url}`)\n  fetch('https://api.github.com/users')\n  fetch('relative/path')\n  fetch(`${GITHUB}/users`)\n  fetch(base + '/users')\n  fetch('/')\n  this.fetch('/member')\n}\nconst re = /['\"]/; fetch('/after-regex')\n";
        let (declared, used) = found("computed", &[("app/doc.py", doc), ("tests/test_x.py", test), ("web/a.js", js)]);
        assert_eq!(declared, Vec::<String>::new());
        assert_eq!(used, ["GET /after-regex web/a.js:16 -"]);
    }

    fn end(method: &str, path: &str, line: i32) -> End {
        End { method: method.into(), path: path.split('/').filter(|s| !s.is_empty()).map(String::from).collect(), file: "f".into(), line, open: false, slash: false, handler: Handler::Unknown }
    }

    #[test]
    fn two_matching_routes_are_not_linked() {
        let seg = |p: &str| end("", p, 0).path;
        assert!(matches(&seg("/items/{id}"), &seg("/items/5")) && matches(&seg("/items/:id"), &seg("/items/{}")) && matches(&seg("/items/<int:id>"), &seg("/items/5")));
        assert!(!matches(&seg("/items/new"), &seg("/items/{}")), "모르는 값은 글자 조각에 안 맞춘다");
        assert!(!matches(&seg("/{id}"), &seg("/users")), "글자 조각이 하나도 안 맞으면 아니다");
        assert!(!matches(&seg("/items"), &seg("/items/5")));
        let declared = vec![(end("GET", "/items/{id}", 1), Some(10)), (end("GET", "/items/{name}", 2), Some(11)), (end("POST", "/items", 3), Some(12)), (end("GET", "/users", 4), None), (end("GET", "/one", 5), Some(13))];
        let used = vec![end("GET", "/items/5", 20), end("GET", "/items", 21), end("GET", "/users", 22), end("", "/items", 23), end("GET", "/one", 24), end("GET", "/one", 25)];
        // 20: 둘에 맞음, 21: 방식이 다름, 22: 처리 함수를 모름, 23: 방식을 모르면 맞춤, 25: 부른 함수 없음
        let (links, via) = link(&declared, &used, |call| (call.line != 25).then_some(100 + call.line as usize));
        assert_eq!(links, [(123, 12, 23), (124, 13, 24)]);
        assert_eq!(via, [2, 4]);
        // 앞 길을 모르는 선언도 적힌 길이 그대로 같으면 잇는다 — 바탕 주소가 그 앞 길을 붙이는 꼴이 흔하다
        let mut open = end("GET", "/users", 1);
        open.open = true;
        assert_eq!(link(&[(open, Some(10))], &[end("GET", "/users", 20), end("GET", "/api/users", 21)], |call| Some(call.line as usize)).0, [(20, 10, 20)]);
    }
}
