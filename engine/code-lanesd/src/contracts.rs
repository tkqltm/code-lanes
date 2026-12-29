//! 자료 계약 색인 — 한쪽이 칸을 쓰고 다른 프로그램이 읽는 관계를 소스 글에서 뽑는다.
//! 같은 자리는 먼저 넣은 것이 남으므로 넣는 차례까지 파이썬과 같게 둔다. 글자 자리는 파이썬처럼 글자(char) 단위.

use crate::i18n::{tr, trf};
use crate::rules::fnmatch;
use crate::xref::word_char;
use indexmap::IndexMap;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

pub const W: i32 = 1;
pub const R: i32 = 2;
const CTX_LINES: usize = 8;
const MIN_SHARED: usize = 2;
const COMMON_FILES: usize = 8;
const STOP: [&str; 34] = [
    "id", "name", "type", "path", "value", "kind", "key", "data", "text", "error", "errors", "status", "code", "title", "version", "user", "host", "port", "line",
    "size", "source", "total", "count", "label", "items", "item", "args", "main", "no", "address", "reason", "description", "message", "list",
];
const STOP_MORE: [&str; 3] = ["info", "meta", "options"];
const STOP_LAST: [&str; 1] = ["config"];
const LANGS: [&str; 5] = ["json", "ps", "py", "rs", "sh"];
const HOWS: [&str; 14] = ["assign", "data", "dict", "get", "hash", "in", "index", "insert", "json", "literal", "marker", "print", "struct", "view"];

fn is_stop(k: &str) -> bool {
    STOP.contains(&k) || STOP_MORE.contains(&k) || STOP_LAST.contains(&k)
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        fn $name() -> Option<&'static Regex> {
            static R: OnceLock<Option<Regex>> = OnceLock::new();
            R.get_or_init(|| Regex::new($pat).ok()).as_ref()
        }
    };
}
re!(key_re, r"^[A-Za-z_][A-Za-z0-9_]{1,48}$");
re!(mark_re, r"(?:^|\\n)([#@][a-z][a-z0-9-]*[a-z0-9])(?:[ \t]+(\d+)\b)?");
re!(format_core, r"([a-z][a-z0-9]*(?:-[a-z0-9]+)+)/(\d+)");
re!(str_py, r#""""|'''|[rbuRBUfF]{0,2}(?:"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*')|#.*"#);
re!(str_rs, r#"/\*|//.*|"(?:[^"\\\n]|\\.)*""#);
re!(str_sh, r#"'[^'\n]*'|"(?:[^"\\\n]|\\.)*"|#.*"#);
re!(str_ps, r#"<#|'(?:[^'\n]|'')*'|"(?:[^"`\n]|`.)*"|#.*"#);
re!(rmb_py, r"(?:startswith\(|endswith\(|==|!=|\bin\s*[(\[{]?|\bmatch\(|\bsplit\(|\bpartition\(|\bcase)\s*$");
re!(rmb_rs, r"(?:==|!=|starts_with\(|strip_prefix\(|ends_with\(|contains\(|\bmatch)\s*$");
re!(rmb_sh, r"(?:\bcase\b.*|\[\[?.*(?:=|==|!=))\s*$");
re!(rmb_ps, r"(?i)(?:-eq|-ne|-like|-match|-ceq|StartsWith\(|-contains)\s*$");
re!(rma_py, r"^(?:==|!=)");
re!(rma_rs, r"^(?:=>|==|!=|\|)");
re!(rma_sh, r"^\)");
re!(rma_ps, r"(?i)^(?:-eq|-ne)");
re!(wmb_py, r#"(?:[:(,]|print\(|\.write\(|\.append\(|=\s*\[|\+)\s*$"#);
re!(py_in_tail, r#"\b(?:in|startswith|endswith)\s*\(?\s*[\w\s,'"]*$"#);
re!(py_read_before, r"\.(?:get|pop|setdefault)\(\s*$");
re!(py_dict_kw, r"\bdict\(");
re!(py_kw_core, r"[(,]\s*([A-Za-z_]\w*)\s*=");
re!(py_in_after, r"^(?:not\s+)?in\b");
re!(py_class, r"^(\s*)class\s+(\w+)\b");
re!(py_def, r"^(\s*)def\s+(\w+)\s*\(([^)]*)");
re!(py_self_core, r"^\s*self\.(\w+)\s*=");
re!(py_return_new, r"^\s*return\s+(\w+)\(");
re!(py_bind, r#"^(\s*)(\w+)\s*=\s*[\w.\[\]"']*\.(\w+)\("#);
re!(rs_derive, r"#\[derive\(([^\]]*)\)\]");
re!(rs_struct, r"^\s*(?:pub(?:\([\w ]+\))?\s+)?struct\s+(\w+)\s*(?:<[^>]*>)?\s*\{");
re!(rs_field, r"^\s*(?:pub(?:\([\w ]+\))?\s+)?(\w+)\s*:");
re!(rs_serde, r"#\[serde\(([^\]]*)\)\]");
re!(rs_impl, r"^\s*impl\b(?:<[^>]*>)?\s+(?:[\w:<>, ]+\s+for\s+)?(\w+)");
re!(rs_read_before, r#"(?:\.(?:get|contains_key|remove|get_mut)\(|\.pointer\("/?)\s*$"#);
re!(rs_rename_all, r#"rename_all\s*=\s*"([^"]+)""#);
re!(rs_rename, r#"rename\s*=\s*"([^"]+)""#);
re!(rs_rename_any, r"\brename\s*=");
re!(rs_skip, r"\b(?:skip|flatten)\b");
re!(rs_upper, r"\b([A-Z]\w+)\b");
re!(rs_nonspace, r"^\S");
re!(rs_json, r"\bjson!\s*\(");
re!(rs_lit, r"\b(Self|[A-Z]\w+)\s*\{");
re!(rs_lit_skip, r"(?:->|\bimpl\b.*|\bfor|\bstruct|\benum|:|&|<|\bmut)$");
re!(rs_lit_field, r"^\s*(\w+)\s*");
re!(rs_assign_core, r"\b(\w+)\.(\w+)\s*=");
re!(ps_hash_core, r"(?:^|[;{])\s*'?([A-Za-z_]\w*)'?\s*=");
re!(ps_contains, r"\.ContainsKey\(\s*$");
re!(sh_json_key, r#"\\?"([A-Za-z_]\w*)\\?"\s*:"#);
re!(sh_bare_core, r"(@[a-z][a-z0-9-]*[a-z0-9])\b");
re!(sh_test, r"(?:^\s*|[;&|]\s*|\bif\s+|\bwhile\s+)\[\[?\s");
re!(json_tok, r#""(?:[^"\\\n]|\\.)*"|[{}\[\]:]"#);

fn is(r: Option<&Regex>, text: &str) -> bool {
    r.is_some_and(|r| r.is_match(text))
}

/// 글자 자리 [a, b) 의 조각.
fn cs(s: &str, a: usize, b: usize) -> String {
    s.chars().skip(a).take(b.saturating_sub(a)).collect()
}

/// 바이트 자리 → 글자 자리.
fn ci(s: &str, byte: usize) -> usize {
    s[..byte].chars().count()
}

fn key_ok(s: &str) -> bool {
    is(key_re(), s)
}

/// 같은 자리에서 뒤를 본 뒤 아니면 한 글자 뒤에서 다시 — (?!…) · (?<!…) 흉내. ok(바이트 시작, 바이트 끝) 로 거른다.
fn find_look<'t>(re: Option<&Regex>, text: &'t str, ok: &dyn Fn(usize, usize) -> bool) -> Vec<regex::Captures<'t>> {
    let mut out = Vec::new();
    let Some(re) = re else { return out };
    let mut pos = 0;
    while pos <= text.len() {
        let Some(m) = re.captures_at(text, pos) else { break };
        let Some(whole) = m.get(0) else { break };
        let (s, e) = (whole.start(), whole.end());
        if ok(s, e) {
            pos = if e > s { e } else { s + text[s..].chars().next().map_or(1, char::len_utf8) };
            out.push(m);
        } else {
            pos = s + text[s..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// "=(?!=)" — 글이 '=' 로 시작하고 그다음이 '=' 가 아님.
/// 같은 틀의 정규식은 한 번만 짓는다(줄마다 짓던 것 — 보기 클래스 인자 · 보기 변수 이름).
fn cached(cache: &mut HashMap<String, Option<Regex>>, pat: String) -> Option<&Regex> {
    cache.entry(pat).or_insert_with_key(|p| Regex::new(p).ok()).as_ref()
}

fn eq_not_eq(rest: &str) -> bool {
    rest.starts_with('=') && !rest[1..].starts_with('=')
}

pub fn is_common(key: &str, nfiles: usize) -> bool {
    nfiles >= COMMON_FILES || !(key.contains('_') || key.contains('-') || key.contains('/') || key.chars().count() >= 8)
}

type Lit = (usize, usize, String);
type Tok = (String, Vec<Lit>);

/// 글 → 줄마다 (주석을 지운 코드, [(글자 시작, 글자 끝, 따옴표 안 글)])(contracts.tokens).
fn tokens(text: &str, lang: &str) -> Vec<Tok> {
    let rx = match lang {
        "py" => str_py(),
        "rs" => str_rs(),
        "sh" => str_sh(),
        _ => str_ps(),
    };
    let end_of = |t: &str| -> Option<&'static str> { match t {
        "\"\"\"" => Some("\"\"\""),
        "'''" => Some("'''"),
        "/*" => Some("*/"),
        "<#" => Some("#>"),
        _ => None,
    } };
    // block = 열린 여러 줄 글 · 주석의 닫는 표(그 줄에서 못 닫음)
    let (mut out, mut block): (Vec<Tok>, Option<&'static str>) = (Vec::new(), None);
    for raw in text.split('\n') {
        let mut line = raw.to_string();
        if let Some(end) = block {
            let Some(k) = line.find(end) else {
                out.push((String::new(), Vec::new()));
                continue;
            };
            let upto = ci(&line, k) + end.chars().count();
            line = format!("{}{}", " ".repeat(upto), &line[k + end.len()..]);
            block = None;
        }
        let (mut code, mut lits, mut pos, mut at) = (String::new(), Vec::new(), 0usize, 0usize);
        let Some(rx) = rx else { break };
        while let Some(m) = rx.find_at(&line, at) {
            let tok = m.as_str();
            // 셸의 '#' 주석은 줄 머리이거나 앞이 공백일 때만((?<=\s)|^)
            if lang == "sh" && tok.starts_with('#') && m.start() > 0 && !line[..m.start()].chars().last().is_some_and(char::is_whitespace) {
                at = m.start() + 1;
                continue;
            }
            at = m.end().max(m.start() + 1);
            if let Some(end) = end_of(tok) {
                let Some(k) = line[m.end()..].find(end).map(|k| k + m.end()) else {
                    block = Some(end);
                    code.push_str(&line[pos..m.start()]);
                    pos = line.len();
                    break;
                };
                let pad = ci(&line, k) + end.chars().count() - ci(&line, m.start());
                code.push_str(&line[pos..m.start()]);
                code.push_str(&" ".repeat(pad));
                pos = k + end.len();
                at = pos;
                continue;
            }
            let prev_ok = m.start() > 0 && !matches!(line[..m.start()].chars().last(), Some(' ') | Some('\t'));
            if (tok.starts_with('#') || tok.starts_with("//")) && !(lang == "sh" && tok.starts_with('#') && prev_ok) {
                code.push_str(&line[pos..m.start()]);
                pos = line.len();
                break;
            }
            let q = if lang == "py" { tok.len() - tok.trim_start_matches(['r', 'b', 'u', 'R', 'B', 'U', 'f', 'F']).len() } else { 0 };
            let n = tok.chars().count();
            let body = if n >= q + 2 { cs(tok, q + 1, n - 1) } else { String::new() };
            lits.push((ci(&line, m.start()), ci(&line, m.end()), body));
        }
        code.push_str(&line[pos.min(line.len())..]);
        out.push((code, lits));
    }
    out
}

#[derive(Clone)]
struct Site {
    path: String,
    line: usize,
    key: String,
    role: i32,
    lang: &'static str,
    how: &'static str,
    value: Option<String>,
    ctx: Option<BTreeSet<String>>,
    owner: Option<String>,
}

#[derive(Default)]
struct Sites {
    rows: Vec<Site>,
}

impl Sites {
    #[allow(clippy::too_many_arguments)] // 파이썬 Sites.add 와 같은 칸
    fn add(&mut self, path: &str, line: usize, key: &str, role: i32, lang: &'static str, how: &'static str, value: Option<String>, ctx: Option<BTreeSet<String>>, owner: Option<String>) {
        self.rows.push(Site { path: path.into(), line, key: key.into(), role, lang, how, value, ctx, owner });
    }
}

fn window_ctx(keys_by_line: &HashMap<usize, BTreeSet<String>>, line: usize) -> BTreeSet<String> {
    let mut got = BTreeSet::new();
    for k in line.saturating_sub(CTX_LINES)..=line + CTX_LINES {
        if k + CTX_LINES < line {
            continue;
        }
        if let Some(keys) = keys_by_line.get(&k) {
            got.extend(keys.iter().cloned());
        }
    }
    got
}

fn mark_role(lang: &str, before: &str, after: &str) -> i32 {
    let (rb, ra) = match lang {
        "py" => (rmb_py(), rma_py()),
        "rs" => (rmb_rs(), rma_rs()),
        "sh" => (rmb_sh(), rma_sh()),
        _ => (rmb_ps(), rma_ps()),
    };
    if is(rb, before) || is(ra, after) {
        return R;
    }
    if lang == "py" {
        // 파이썬은 판정(읽는) 쪽이 많다 — 사전 값 · 찍기 · 목록에 넣을 때만 쓰는 곳
        return if is(wmb_py(), before) && !is(py_in_tail(), before) { W } else { R };
    }
    W
}

/// FORMAT_ID = (?<![\w/.-])(이름)/(\d+)(?![\w/.])
fn format_ids(s: &str) -> Vec<(String, String)> {
    let ok = |a: usize, b: usize| {
        !s[..a].chars().last().is_some_and(|c| word_char(c) || matches!(c, '/' | '.' | '-')) && !s[b..].chars().next().is_some_and(|c| word_char(c) || matches!(c, '/' | '.'))
    };
    find_look(format_core(), s, &ok).into_iter().map(|m| (m[1].to_string(), m[2].to_string())).collect()
}

fn marker_sites(sites: &mut Sites, path: &str, lang: &'static str, no: usize, code: &str, lits: &[Lit]) {
    for (a, b, s) in lits {
        let (before, after) = (cs(code, 0, *a).trim_end().to_string(), cs(code, *b, usize::MAX).trim_start().to_string());
        for m in mark_re().into_iter().flat_map(|r| r.captures_iter(s)) {
            let mark = &m[1];
            if mark.starts_with('@') || mark.contains('-') {
                let value = if mark.starts_with('#') { m.get(2).map(|v| v.as_str().to_string()) } else { None };
                sites.add(path, no, mark, mark_role(lang, &before, &after), lang, "marker", value, None, None);
            }
        }
        for (name, ver) in format_ids(s) {
            sites.add(path, no, &format!("{name}/"), mark_role(lang, &before, &after), lang, "marker", Some(ver), None, None);
        }
    }
}

fn add_ctx(keys_by_line: &mut HashMap<usize, BTreeSet<String>>, no: usize, key: &str) {
    keys_by_line.entry(no).or_default().insert(key.to_string());
}

fn py_sites(sites: &mut Sites, path: &str, toks: &[Tok]) {
    let (mut keys_by_line, mut raw) = (HashMap::new(), Vec::new());
    for (i, (code, lits)) in toks.iter().enumerate() {
        let no = i + 1;
        for (a, b, s) in lits {
            if !key_ok(s) {
                continue;
            }
            let (before, after) = (cs(code, 0, *a).trim_end().to_string(), cs(code, *b, usize::MAX).trim_start().to_string());
            let found = if after.starts_with(':') && !after.starts_with(":=") && (before.ends_with('{') || before.ends_with(',') || before.is_empty()) {
                Some((W, "dict"))
            } else if is(py_read_before(), &before) {
                Some((R, "get"))
            } else if before.ends_with('[') && after.starts_with(']') {
                let rest = after[1..].trim_start();
                let mut it = rest.chars();
                let write = eq_not_eq(rest) || (it.next().is_some_and(|c| "-+*/|&".contains(c)) && it.next() == Some('='));
                Some((if write { W } else { R }, "index"))
            } else if is(py_in_after(), &after) && !(before.ends_with('(') || before.ends_with('[') || before.ends_with(',')) {
                Some((R, "in"))
            } else {
                None
            };
            if let Some((role, how)) = found {
                raw.push((no, s.clone(), role, how));
                add_ctx(&mut keys_by_line, no, s);
            }
        }
        if let Some(m) = py_dict_kw().and_then(|r| r.find(code)) {
            let tail = &code[m.end() - 1..];
            for k in find_look(py_kw_core(), tail, &|_, e| !tail[e..].starts_with('=')) {
                raw.push((no, k[1].to_string(), W, "dict"));
                add_ctx(&mut keys_by_line, no, &k[1]);
            }
        }
        marker_sites(sites, path, "py", no, code, lits);
    }
    for (no, key, role, how) in raw {
        sites.add(path, no, &key, role, "py", how, None, Some(window_ctx(&keys_by_line, no)), None);
    }
}

fn indent_of(code: &str) -> usize {
    code.chars().count() - code.trim_start().chars().count()
}

/// self.칸 = … 의 (칸, 값 글) — ^\s*self\.(\w+)\s*=(?!=)\s*(.+)$
fn self_set(code: &str) -> Option<(String, String)> {
    let m = py_self_core()?.captures(code)?;
    let rest = &code[m.get(0)?.end()..];
    if rest.starts_with('=') || rest.is_empty() {
        return None;
    }
    let t = rest.trim_start();
    let value = if t.is_empty() { rest.chars().last()?.to_string() } else { t.to_string() };
    Some((m[1].to_string(), value))
}

type Makers = IndexMap<String, (String, BTreeSet<String>)>;

/// 보기 클래스와 그 클래스를 돌려주는 함수 이름 → (클래스, 칸 집합).
fn py_views(files_toks: &[(&str, &Vec<Tok>)]) -> Makers {
    let mut views: IndexMap<(String, String), BTreeSet<String>> = IndexMap::new();
    let mut rx: HashMap<String, Option<Regex>> = HashMap::new();
    for (path, toks) in files_toks {
        let (mut cls, mut cls_indent, mut init, mut params, mut init_indent): (Option<String>, i64, bool, Vec<String>, i64) = (None, -1, false, Vec::new(), -1);
        for (code, _) in toks.iter() {
            if code.trim().is_empty() {
                continue;
            }
            let indent = indent_of(code) as i64;
            if let Some(m) = py_class().and_then(|r| r.captures(code)) {
                (cls, cls_indent, init) = (Some(m[2].to_string()), indent, false);
                continue;
            }
            if cls.is_some() && indent <= cls_indent {
                (cls, init) = (None, false);
            }
            if let Some(d) = py_def().and_then(|r| r.captures(code)) {
                init = cls.is_some() && &d[2] == "__init__";
                init_indent = indent;
                params = if init { d[3].split(',').skip(1).map(|p| p.split('=').next().unwrap_or("").split(':').next().unwrap_or("").trim().to_string()).collect() } else { Vec::new() };
                continue;
            }
            if init && indent <= init_indent {
                init = false;
            }
            if init {
                if let (Some((attr, value)), Some(c)) = (self_set(code), &cls) {
                    let uses = params.iter().filter(|p| !p.is_empty()).any(|p| cached(&mut rx, format!(r"\b{}\s*(?:\.get\(|\[|[),])", regex::escape(p))).is_some_and(|r| r.is_match(&value)));
                    if uses {
                        views.entry((path.to_string(), c.clone())).or_default().insert(attr);
                    }
                }
            }
        }
    }
    let mut names: HashMap<String, BTreeSet<String>> = HashMap::new();
    for ((_, c), attrs) in &views {
        if attrs.len() >= 2 {
            names.insert(c.clone(), attrs.clone());
        }
    }
    let mut makers: IndexMap<String, BTreeSet<String>> = IndexMap::new();
    for (_, toks) in files_toks {
        let mut func: Option<String> = None;
        for (code, _) in toks.iter() {
            if let Some(d) = py_def().and_then(|r| r.captures(code)) {
                func = Some(d[2].to_string());
                continue;
            }
            if let (Some(f), Some(r)) = (&func, py_return_new().and_then(|r| r.captures(code))) {
                if names.contains_key(&r[1]) {
                    makers.entry(f.clone()).or_default().insert(r[1].to_string());
                }
            }
        }
    }
    makers
        .into_iter()
        .filter(|(_, cs)| cs.len() == 1)
        .filter_map(|(f, cs)| {
            let c = cs.into_iter().next()?;
            let attrs = names.get(&c)?.clone();
            Some((f, (c, attrs)))
        })
        .collect()
}

fn py_view_reads(sites: &mut Sites, path: &str, toks: &[Tok], makers: &Makers) {
    if makers.is_empty() {
        return;
    }
    let alts: Vec<String> = makers.keys().map(|k| regex::escape(k)).collect();
    let Ok(chain) = Regex::new(&format!(r"\.({})\([^()]*\)\.(\w+)\b", alts.join("|"))) else { return };
    let mut live: IndexMap<String, (String, BTreeSet<String>, usize)> = IndexMap::new();
    let mut rxs: HashMap<String, Option<Regex>> = HashMap::new();
    for (i, (code, _)) in toks.iter().enumerate() {
        let no = i + 1;
        if code.trim().is_empty() {
            continue;
        }
        let indent = indent_of(code);
        if is(py_def(), code) {
            live.retain(|_, x| x.2 > indent);
        }
        live.retain(|_, x| indent >= x.2);
        if let Some(b) = py_bind().and_then(|r| r.captures(code)) {
            if let Some((c, attrs)) = makers.get(&b[3]) {
                live.insert(b[2].to_string(), (c.clone(), attrs.clone(), indent));
            }
        }
        for m in find_look(Some(&chain), code, &|_, e| !code[e..].trim_start().starts_with('(')) {
            let (c, attrs) = &makers[&m[1]];
            if attrs.contains(&m[2]) {
                sites.add(path, no, &m[2], R, "py", "view", None, Some(attrs.clone()), Some(c.clone()));
            }
        }
        for (v, (c, attrs, _)) in &live {
            let Some(rx) = cached(&mut rxs, format!(r"\b{}\.(\w+)\b", regex::escape(v))).cloned() else { continue };
            let ok = |_: usize, e: usize| {
                let r = code[e..].trim_start();
                !(r.starts_with('(') || eq_not_eq(r))
            };
            for m in find_look(Some(&rx), code, &ok) {
                if attrs.contains(&m[1]) {
                    sites.add(path, no, &m[1], R, "py", "view", None, Some(attrs.clone()), Some(c.clone()));
                }
            }
        }
    }
}

fn rename(name: &str, rule: Option<&str>) -> String {
    match rule {
        Some("camelCase") => {
            let mut parts = name.split('_');
            let head = parts.next().unwrap_or("").to_string();
            head + &parts.map(|w| w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>()).collect::<String>()
        }
        Some("kebab-case") => name.replace('_', "-"),
        Some("UPPERCASE") | Some("SCREAMING_SNAKE_CASE") => name.to_uppercase(),
        _ => name.to_string(),
    }
}

/// serde 구조체 → (이름, 쓰기 · 읽기 비트, [(칸 열쇠, 줄, 원래 이름)])(contracts.rs_structs).
type Field = (String, usize, String);

type Struct = (String, i32, Vec<Field>);

fn rs_structs(toks: &[Tok]) -> Vec<Struct> {
    let (mut out, mut derive, mut attrs): (Vec<Struct>, Option<i32>, Vec<String>) = (Vec::new(), None, Vec::new());
    let mut i = 0;
    while i < toks.len() {
        let code = &toks[i].0;
        if let Some(d) = rs_derive().and_then(|r| r.captures(code)) {
            derive = Some(if d[1].contains("Serialize") { W } else { 0 } | if d[1].contains("Deserialize") { R } else { 0 });
            attrs.clear();
            i += 1;
            continue;
        }
        if let Some(bits) = derive {
            if let Some(s) = rs_serde().and_then(|r| r.captures(code)) {
                attrs.push(s[1].to_string());
                i += 1;
                continue;
            }
            if let Some(m) = rs_struct().and_then(|r| r.captures(code)).filter(|_| bits != 0) {
                let rule = attrs.iter().find(|a| a.contains("rename_all")).and_then(|a| rs_rename_all().and_then(|r| r.captures(a)).map(|c| c[1].to_string()));
                let (mut fields, mut fattr) = (Vec::new(), Vec::<String>::new());
                let mut depth = code.matches('{').count() as i64 - code.matches('}').count() as i64;
                let mut j = i + 1;
                while j < toks.len() && depth > 0 {
                    let c = &toks[j].0;
                    if depth == 1 {
                        if let Some(sa) = rs_serde().and_then(|r| r.captures(c)) {
                            fattr.push(sa[1].to_string());
                        } else if let Some(f) = rs_field().and_then(|r| r.captures(c)).filter(|_| !c.trim().starts_with('#')) {
                            let ren = fattr.iter().find(|a| is(rs_rename_any(), a)).and_then(|a| rs_rename().and_then(|r| r.captures(a)).map(|x| x[1].to_string()));
                            let skip = fattr.iter().any(|a| is(rs_skip(), a));
                            if !skip {
                                fields.push((ren.unwrap_or_else(|| rename(&f[1], rule.as_deref())), j + 1, f[1].to_string()));
                            }
                            fattr.clear();
                        }
                    }
                    depth += c.matches('{').count() as i64 - c.matches('}').count() as i64;
                    j += 1;
                }
                out.push((m[1].to_string(), bits, fields));
                derive = None;
                i = j;
                continue;
            }
            let t = code.trim();
            if !t.is_empty() && !(t.starts_with('#') || t.starts_with("///") || t.starts_with("//")) {
                derive = None;
            }
        }
        i += 1;
    }
    out
}

/// json!( 뒤의 열쇠 → [(줄, 열쇠, 객체 번호)](contracts.json_objects). start_col = 글자 자리.
fn json_objects(toks: &[Tok], start_line: usize, start_col: usize) -> Vec<(usize, String, usize)> {
    let (mut out, mut stack, mut next_id, mut depth_paren) = (Vec::new(), Vec::<usize>::new(), 0usize, 0i64);
    for (i, (code, lits)) in toks.iter().enumerate().skip(start_line) {
        let chars: Vec<char> = code.chars().collect();
        let lit_at: HashMap<usize, (usize, &String)> = lits.iter().map(|(a, b, s)| (*a, (*b, s))).collect();
        let mut k = if i == start_line { start_col } else { 0 };
        while k < chars.len() {
            if let Some((b, s)) = lit_at.get(&k) {
                if let Some(top) = stack.last() {
                    if chars[*b.min(&chars.len())..].iter().collect::<String>().trim_start().starts_with(':') && key_ok(s) {
                        out.push((i + 1, (*s).clone(), *top));
                    }
                }
                k = *b;
                continue;
            }
            match chars[k] {
                '(' => depth_paren += 1,
                ')' => {
                    depth_paren -= 1;
                    if depth_paren <= 0 && stack.is_empty() {
                        return out;
                    }
                }
                '{' => {
                    stack.push(next_id);
                    next_id += 1;
                }
                '}' => {
                    stack.pop();
                }
                _ => {}
            }
            k += 1;
        }
        if i - start_line > 200 {
            break;
        }
    }
    out
}

type Structs = IndexMap<String, (i32, IndexMap<String, String>)>;

fn rs_sites(sites: &mut Sites, path: &str, toks: &[Tok], ser: &Structs) {
    let (mut keys_by_line, mut raw) = (HashMap::new(), Vec::new());
    let (mut impl_of, mut mentions): (Option<String>, HashMap<String, Vec<usize>>) = (None, HashMap::new());
    for (i, (code, _)) in toks.iter().enumerate() {
        for m in rs_upper().into_iter().flat_map(|r| r.captures_iter(code)) {
            if ser.contains_key(&m[1]) {
                mentions.entry(m[1].to_string()).or_default().push(i + 1);
            }
        }
    }
    for (i, (code, lits)) in toks.iter().enumerate() {
        let no = i + 1;
        let im = rs_impl().and_then(|r| r.captures(code));
        if let Some(im) = &im {
            impl_of = Some(im[1].to_string());
        }
        if is(rs_nonspace(), code) && im.is_none() && code.trim() != "}" && !(code.starts_with("impl") || code.starts_with("    ")) {
            let ends = ["fn ", "pub fn", "mod ", "pub mod", "struct", "pub struct", "enum", "pub enum"];
            if ends.iter().any(|e| code.starts_with(e)) {
                impl_of = None;
            }
        }
        for (a, b, s) in lits {
            if !key_ok(s) {
                continue;
            }
            let (before, after) = (cs(code, 0, *a).trim_end().to_string(), cs(code, *b, usize::MAX).trim_start().to_string());
            if before.ends_with(".insert(") || before.ends_with(".insert(String::from(") {
                raw.push((no, s.clone(), W, "insert"));
            } else if is(rs_read_before(), &before) {
                raw.push((no, s.clone(), R, "get"));
            } else if before.ends_with('[') && after.starts_with(']') {
                let rest = after[1..].trim_start();
                raw.push((no, s.clone(), if eq_not_eq(rest) { W } else { R }, "index"));
            } else {
                continue;
            }
            add_ctx(&mut keys_by_line, no, s);
        }
        for m in rs_json().into_iter().flat_map(|r| r.find_iter(code)) {
            let objs = json_objects(toks, i, ci(code, m.end()) - 1);
            let mut members: HashMap<usize, BTreeSet<String>> = HashMap::new();
            for (_, key, oid) in &objs {
                members.entry(*oid).or_default().insert(key.clone());
            }
            for (ln, key, oid) in &objs {
                sites.add(path, *ln, key, W, "rs", "json", None, members.get(oid).cloned(), None);
            }
        }
        // 직렬화 구조체 값 · 칸에 넣기
        for m in rs_lit().into_iter().flat_map(|r| r.captures_iter(code)) {
            let Some(whole) = m.get(0) else { continue };
            let name = if &m[1] == "Self" { impl_of.clone().unwrap_or_default() } else { m[1].to_string() };
            let Some((bits, fields)) = ser.get(&name) else { continue };
            if bits & W == 0 {
                continue;
            }
            let before = code[..whole.start()].trim_end();
            if is(rs_lit_skip(), before) || (before.chars().last().is_some_and(char::is_alphanumeric) && !before.ends_with("return")) {
                continue;
            }
            let ctx: BTreeSet<String> = fields.values().cloned().collect();
            let (mut depth, mut j) = (0i64, i);
            let seg = &code[whole.end() - 1..];
            while j < toks.len() {
                let text = if j == i { seg } else { toks[j].0.as_str() };
                if j != i && depth == 1 {
                    if let Some(f) = rs_lit_field().and_then(|r| r.captures(text)) {
                        let rest = &text[f.get(0).map_or(0, |x| x.end())..];
                        let tail_ok = rest.is_empty() || rest.starts_with(',') || (rest.starts_with(':') && !rest.starts_with("::"));
                        if let Some(key) = fields.get(&f[1]).filter(|_| tail_ok) {
                            sites.add(path, j + 1, key, W, "rs", "literal", None, Some(ctx.clone()), Some(name.clone()));
                        }
                    }
                }
                depth += text.matches('{').count() as i64 - text.matches('}').count() as i64;
                if depth <= 0 || j - i > 60 {
                    break;
                }
                j += 1;
            }
        }
        for m in find_look(rs_assign_core(), code, &|_, e| !code[e..].starts_with(['=', '>'])) {
            let field = m[2].to_string();
            let owners: Vec<&String> = ser.iter().filter(|(_, (bits, fields))| bits & W != 0 && fields.contains_key(&field)).map(|(n, _)| n).collect();
            if owners.is_empty() {
                continue;
            }
            let name = if &m[1] == "self" && impl_of.as_ref().is_some_and(|o| owners.contains(&o)) {
                impl_of.clone().unwrap_or_default()
            } else {
                let seen: Vec<(usize, &String)> = owners.iter().map(|n| (mentions.get(*n).into_iter().flatten().filter(|ln| **ln <= no).max().copied().unwrap_or(0), *n)).filter(|x| x.0 > 0).collect();
                let Some(best) = seen.into_iter().max() else { continue };
                best.1.clone()
            };
            let fields = &ser[&name].1;
            let ctx: BTreeSet<String> = fields.values().cloned().collect();
            sites.add(path, no, &fields[&field], W, "rs", "assign", None, Some(ctx), Some(name.clone()));
        }
        marker_sites(sites, path, "rs", no, code, lits);
    }
    for (no, key, role, how) in raw {
        sites.add(path, no, &key, role, "rs", how, None, Some(window_ctx(&keys_by_line, no)), None);
    }
}

fn masked_of(code: &str, lits: &[Lit]) -> Vec<char> {
    let mut masked: Vec<char> = code.chars().collect();
    for (a, b, _) in lits {
        for c in masked.iter_mut().take(*b).skip(*a) {
            *c = ' ';
        }
    }
    masked
}

fn ps_sites(sites: &mut Sites, path: &str, toks: &[Tok]) {
    let (mut stack, mut found, mut next_id): (Vec<i64>, Vec<(usize, String, i64)>, i64) = (Vec::new(), Vec::new(), 0);
    let mut members: HashMap<i64, BTreeSet<String>> = HashMap::new();
    for (i, (code, lits)) in toks.iter().enumerate() {
        let no = i + 1;
        let masked = masked_of(code, lits);
        let mut k = 0;
        while k < masked.len() {
            if masked[k] == '@' && masked.get(k + 1) == Some(&'{') {
                stack.push(next_id);
                next_id += 1;
                k += 2;
                continue;
            }
            if masked[k] == '{' {
                stack.push(-1);
            } else if masked[k] == '}' {
                stack.pop();
            }
            k += 1;
        }
        let hid = stack.iter().rev().find(|x| **x >= 0).copied();
        let masked_s: String = masked.iter().collect();
        let replaced = masked_s.replace("@{", "{");
        for m in find_look(ps_hash_core(), &replaced, &|_, e| !replaced[e..].starts_with('=')) {
            let start = ci(&replaced, m.get(0).map_or(0, |x| x.start()));
            let owner = hid.or_else(|| {
                // masked.rfind("@{", 0, start + 1)
                let upto = (start + 1).min(masked.len());
                masked[..upto].windows(2).any(|w| w == ['@', '{']).then_some(-2 - i as i64)
            });
            if let Some(owner) = owner {
                found.push((no, m[1].to_string(), owner));
                members.entry(owner).or_default().insert(m[1].to_string());
            }
        }
        for (a, b, s) in lits {
            let (before, after) = (cs(code, 0, *a).trim_end().to_string(), cs(code, *b, usize::MAX).trim_start().to_string());
            if key_ok(s) && before.ends_with('[') && after.starts_with(']') {
                let rest = after[1..].trim_start();
                sites.add(path, no, s, if eq_not_eq(rest) { W } else { R }, "ps", "index", None, None, None);
            } else if key_ok(s) && is(ps_contains(), &before) {
                sites.add(path, no, s, R, "ps", "get", None, None, None);
            }
        }
        marker_sites(sites, path, "ps", no, code, lits);
    }
    for (no, key, owner) in found {
        sites.add(path, no, &key, W, "ps", "hash", None, members.get(&owner).cloned(), None);
    }
}

fn sh_sites(sites: &mut Sites, path: &str, toks: &[Tok]) {
    let (mut keys_by_line, mut raw) = (HashMap::new(), Vec::new());
    for (i, (code, lits)) in toks.iter().enumerate() {
        let no = i + 1;
        for (a, _, s) in lits {
            let role = if is(sh_test(), &cs(code, 0, *a)) { R } else { W };
            for m in sh_json_key().into_iter().flat_map(|r| r.captures_iter(s)) {
                raw.push((no, m[1].to_string(), role));
                add_ctx(&mut keys_by_line, no, &m[1]);
            }
        }
        let masked: String = masked_of(code, lits).into_iter().collect();
        let ok = |s: usize, _: usize| !masked[..s].chars().last().is_some_and(|c| word_char(c) || matches!(c, '$' | '@' | '{'));
        for m in find_look(sh_bare_core(), &masked, &ok) {
            sites.add(path, no, &m[1], W, "sh", "marker", None, None, None);
        }
        marker_sites(sites, path, "sh", no, code, lits);
    }
    for (no, key, role) in raw {
        sites.add(path, no, &key, role, "sh", if role == W { "print" } else { "in" }, None, Some(window_ctx(&keys_by_line, no)), None);
    }
}

fn json_sites(sites: &mut Sites, path: &str, text: &str) {
    let (mut stack, mut members, mut found, mut next_id) = (Vec::<usize>::new(), HashMap::<usize, BTreeSet<String>>::new(), Vec::new(), 0usize);
    for (i, line) in text.split('\n').enumerate() {
        let toks: Vec<&str> = json_tok().into_iter().flat_map(|r| r.find_iter(line)).map(|m| m.as_str()).collect();
        for (k, t) in toks.iter().enumerate() {
            match *t {
                "{" => {
                    stack.push(next_id);
                    next_id += 1;
                }
                "}" => {
                    stack.pop();
                }
                _ if t.starts_with('"') && toks.get(k + 1) == Some(&":") && t.len() >= 2 && key_ok(&t[1..t.len() - 1]) => {
                    if let Some(top) = stack.last() {
                        found.push((i + 1, t[1..t.len() - 1].to_string(), *top));
                        members.entry(*top).or_default().insert(t[1..t.len() - 1].to_string());
                    }
                }
                _ => {}
            }
        }
    }
    for (no, key, oid) in found {
        sites.add(path, no, &key, W, "json", "data", None, members.get(&oid).cloned(), None);
    }
}

fn program_of(path: &str, lang: &str, programs: &[(String, String)]) -> String {
    for (prefix, name) in programs {
        if fnmatch(path, prefix) || path.starts_with(prefix.as_str()) {
            return format!("{lang}:{name}");
        }
    }
    format!("{lang}:{}", path.split('/').next().unwrap_or(path))
}

fn lang_of(f: &str) -> Option<&'static str> {
    let name = f.rsplit('/').next().unwrap_or(f);
    let ext = match name.rfind('.') {
        Some(at) if name[..at].chars().any(|c| c != '.') => name[at..].to_lowercase(),
        _ => return None,
    };
    Some(match ext.as_str() {
        ".py" => "py",
        ".rs" => "rs",
        ".sh" => "sh",
        ".ps1" | ".psm1" => "ps",
        ".json" => "json",
        _ => return None,
    })
}

fn read(root: &str, rel: &str) -> Option<String> {
    let raw = std::fs::read(Path::new(root).join(rel)).ok()?;
    Some(String::from_utf8_lossy(&raw).replace("\r\n", "\n").replace('\r', "\n"))
}

fn collect(root: &str, files: &[String], conf: &Value, is_test: &dyn Fn(&str) -> bool, rust_from: &HashMap<String, usize>) -> Sites {
    let mut sites = Sites::default();
    let clock = std::time::Instant::now();
    let lap = |what: &str| if std::env::var_os("CODE_LANES_TIMING").is_some() { eprintln!("{}", trf("    계약 {} {}초", &[&what, &format!("{:.1}", clock.elapsed().as_secs_f64())])) };
    let pats = |key: &str| conf[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>();
    let (scope, exclude) = (pats("scope"), pats("exclude"));
    let in_scope = |p: &str| (scope.is_empty() || scope.iter().any(|s| p.starts_with(s.as_str()) || fnmatch(p, s))) && !exclude.iter().any(|e| fnmatch(p, e));
    let mut texts: Vec<(String, &'static str, Vec<Tok>)> = Vec::new();
    for f in files {
        let Some(lang) = lang_of(f).filter(|l| *l != "json") else { continue };
        if !in_scope(f) || is_test(f) {
            continue;
        }
        let Some(text) = read(root, f) else { continue };
        let mut toks = tokens(&text, lang);
        if let Some(cut) = rust_from.get(f) {
            toks.truncate(cut.saturating_sub(1));
        }
        texts.push((f.clone(), lang, toks));
    }
    lap(&tr("글 자르기"));
    let mut ser: Structs = IndexMap::new();
    for (f, lang, toks) in &texts {
        if *lang != "rs" {
            continue;
        }
        for (name, bits, fields) in rs_structs(toks) {
            ser.insert(name.clone(), (bits, fields.iter().map(|(key, _, orig)| (orig.clone(), key.clone())).collect()));
            let ctx: BTreeSet<String> = fields.iter().map(|(k, _, _)| k.clone()).collect();
            for (key, fline, _) in &fields {
                for bit in [W, R] {
                    if bits & bit != 0 {
                        sites.add(f, *fline, key, bit, "rs", "struct", None, Some(ctx.clone()), Some(name.clone()));
                    }
                }
            }
        }
    }
    let py: Vec<(&str, &Vec<Tok>)> = texts.iter().filter(|(_, l, _)| *l == "py").map(|(f, _, t)| (f.as_str(), t)).collect();
    lap(&tr("구조체"));
    let makers = py_views(&py);
    lap(&tr("보기 클래스"));
    for (f, lang, toks) in &texts {
        match *lang {
            "py" => {
                py_sites(&mut sites, f, toks);
                py_view_reads(&mut sites, f, toks, &makers);
            }
            "rs" => rs_sites(&mut sites, f, toks, &ser),
            "ps" => ps_sites(&mut sites, f, toks),
            _ => sh_sites(&mut sites, f, toks),
        }
    }
    lap(&tr("파일마다 자리"));
    for pattern in pats("data") {
        let opts = glob::MatchOptions { require_literal_leading_dot: true, ..glob::MatchOptions::new() };
        let root_slash = format!("{}/", root.trim_end_matches('/'));
        let mut found: Vec<String> = glob::glob_with(&format!("{root_slash}{pattern}"), opts).into_iter().flatten().flatten().map(|p| p.to_string_lossy().into_owned()).collect();
        found.sort();
        for full in found {
            let rel = full.strip_prefix(&root_slash).unwrap_or(&full).to_string();
            if is_test(&rel) {
                continue;
            }
            if let Some(text) = read(root, &rel) {
                json_sites(&mut sites, &rel, &text);
            }
        }
    }
    sites
}

/// 자리 → 선 (쓰는 자리, 읽는 자리, 같은 둘레 칸 수) — (열쇠, 쓰는 파일, 읽는 파일) 마다 하나(contracts.link).
fn link(rows: &[Site], programs: &[(String, String)]) -> Vec<(usize, usize, usize)> {
    let mut by_key: IndexMap<&str, Vec<usize>> = IndexMap::new();
    for (k, row) in rows.iter().enumerate() {
        by_key.entry(row.key.as_str()).or_default().push(k);
    }
    type Cand = (i64, bool, usize, usize, usize, usize);
    let mut best: HashMap<(&str, &str, &str), Cand> = HashMap::new();
    let empty = BTreeSet::new();
    for (key, ks) in &by_key {
        let writes: Vec<usize> = ks.iter().copied().filter(|k| rows[*k].role == W).collect();
        let reads: Vec<usize> = ks.iter().copied().filter(|k| rows[*k].role == R).collect();
        if writes.is_empty() || reads.is_empty() {
            continue;
        }
        let nfiles = ks.iter().map(|k| rows[*k].path.as_str()).collect::<HashSet<_>>().len();
        let common = rows[ks[0]].how != "marker" && is_common(key, nfiles);
        for &w in &writes {
            let wr = &rows[w];
            let wprog = program_of(&wr.path, wr.lang, programs);
            for &r in &reads {
                let rr = &rows[r];
                if wr.path == rr.path || program_of(&rr.path, rr.lang, programs) == wprog {
                    continue;
                }
                let same: BTreeSet<&String> = wr.ctx.as_ref().unwrap_or(&empty).intersection(rr.ctx.as_ref().unwrap_or(&empty)).filter(|k| k.as_str() != *key).collect();
                let (shared, firm) = (same.len(), same.iter().filter(|k| !is_stop(k)).count());
                if common && !(firm >= MIN_SHARED || (firm >= 1 && shared > MIN_SHARED)) {
                    continue;
                }
                let differ = wr.value.is_some() && rr.value.is_some() && wr.value != rr.value;
                let cand = (-(shared as i64), differ, wr.line, rr.line, w, r); // 표지는 판이 같은 짝 먼저
                let pk = (*key, wr.path.as_str(), rr.path.as_str());
                if best.get(&pk).is_none_or(|old| cand < *old) {
                    best.insert(pk, cand);
                }
            }
        }
    }
    best.into_values().map(|(neg, _, _, _, w, r)| (w, r, (-neg) as usize)).collect()
}

/// 자료 계약 색인(contracts.build) — 규칙이 없거나 뿌리가 없으면 null. 숫자 칸은 목록(색인 쓰기가 묶는다).
pub fn build(root: Option<&str>, files: &[String], conf: &Value, is_test: &dyn Fn(&str) -> bool, rust_from: &HashMap<String, usize>) -> Value {
    let (Some(root), Some(_)) = (root.filter(|r| Path::new(r).is_dir()), conf.as_object().filter(|o| !o.is_empty())) else { return Value::Null };
    let sites = collect(root, files, conf, is_test, rust_from);
    let mut seen = HashSet::new();
    let rows: Vec<Site> = sites.rows.into_iter().filter(|r| seen.insert((r.path.clone(), r.line, r.key.clone(), r.role))).collect();
    let programs: Vec<(String, String)> = conf["programs"].as_array().into_iter().flatten().map(|p| (p[0].as_str().unwrap_or("").to_string(), p[1].as_str().unwrap_or("").to_string())).collect();
    let links = link(&rows, &programs);
    let keys: Vec<String> = rows.iter().map(|r| r.key.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    let kix: HashMap<&str, usize> = keys.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();
    let fl: Vec<String> = rows.iter().map(|r| r.path.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    let fix: HashMap<&str, usize> = fl.iter().enumerate().map(|(i, f)| (f.as_str(), i)).collect();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|a, b| (&rows[*a].key, &rows[*a].path, rows[*a].line, rows[*a].role).cmp(&(&rows[*b].key, &rows[*b].path, rows[*b].line, rows[*b].role)));
    let mut new = vec![0usize; rows.len()];
    for (n, old) in order.iter().enumerate() {
        new[*old] = n;
    }
    let sorted: Vec<&Site> = order.iter().map(|k| &rows[*k]).collect();
    let mut links: Vec<(usize, usize, usize, usize, usize)> = links.into_iter().map(|(w, r, n)| (new[w], new[r], n, w, r)).collect();
    links.sort();
    let col = |f: &dyn Fn(&Site) -> i64| sorted.iter().map(|r| f(r)).collect::<Vec<_>>();
    let mut value = Map::new();
    let mut owner = Map::new();
    for (n, r) in sorted.iter().enumerate() {
        if let Some(v) = &r.value {
            value.insert(n.to_string(), json!(v));
        }
        if let Some(o) = r.owner.as_ref().filter(|o| !o.is_empty()) {
            owner.insert(n.to_string(), json!(o));
        }
    }
    let empty = BTreeSet::new();
    let mut same = Map::new();
    for (k, x) in links.iter().enumerate().filter(|(_, x)| x.2 > 0) {
        let (wr, rr) = (&rows[x.3], &rows[x.4]);
        let got: Vec<&String> = wr.ctx.as_ref().unwrap_or(&empty).intersection(rr.ctx.as_ref().unwrap_or(&empty)).filter(|c| **c != wr.key).take(6).collect();
        same.insert(k.to_string(), json!(got));
    }
    json!({
        "keys": keys, "files": fl, "langs": LANGS, "hows": HOWS,
        "site_file": col(&|r| fix[r.path.as_str()] as i64), "site_line": col(&|r| r.line as i64), "site_key": col(&|r| kix[r.key.as_str()] as i64),
        "site_role": col(&|r| r.role as i64), "site_lang": col(&|r| LANGS.iter().position(|l| *l == r.lang).unwrap_or(0) as i64),
        "site_how": col(&|r| HOWS.iter().position(|h| *h == r.how).unwrap_or(0) as i64),
        "value": value, "owner": owner,
        "link_w": links.iter().map(|x| x.0).collect::<Vec<_>>(), "link_r": links.iter().map(|x| x.1).collect::<Vec<_>>(),
        "link_shared": links.iter().map(|x| x.2).collect::<Vec<_>>(), "link_same": same,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_blank_comments_and_keep_literal_positions_in_chars() {
        let t = tokens("x = {\"한글\": 1}  # c\ny = '''doc\n여기\n''' + \"k\"", "py");
        assert_eq!(t[0].0, "x = {\"한글\": 1}  ");
        assert_eq!(t[0].1, vec![(5, 9, "한글".to_string())]);
        assert_eq!((t[2].0.as_str(), t[3].0.chars().count()), ("", "''' + \"k\"".chars().count()));
        let sh = tokens("echo a#b # c", "sh");
        assert_eq!(sh[0].0, "echo a#b ");
        assert_eq!(format_ids("web-feed/2 x-y/3a a/web-feed/2"), vec![("web-feed".to_string(), "2".to_string())]);
        assert_eq!(self_set("  self.a = rec[\"a\"]"), Some(("a".into(), "rec[\"a\"]".into())));
        assert_eq!(self_set("self.a == b"), None);
        assert_eq!(rename("a_bc_d", Some("camelCase")), "aBcD");
        assert!(is_common("id", 1) && !is_common("order_no", 1) && is_common("order_no", 8));
    }
}
