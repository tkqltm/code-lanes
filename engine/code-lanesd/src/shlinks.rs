//! 스크립트 연결 — 그래프가 못 잇는 셸 연결을 소스 글에서 뽑는다. 결과는 파이썬과 같아야 한다(색인 대조).

use crate::rules::fnmatch;
use crate::xref::{word_char, Script};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

const SCRIPT_EXT: [&str; 4] = [".sh", ".py", ".ps1", ".bash"];

macro_rules! re {
    ($name:ident, $pat:expr) => {
        fn $name() -> Option<&'static Regex> {
            static R: OnceLock<Option<Regex>> = OnceLock::new();
            R.get_or_init(|| Regex::new($pat).ok()).as_ref()
        }
    };
}
re!(var_prefix, r#"["']?(?:\$\{?(\w+)\}?|\$\(dirname[^)]*\)|%\{\w+\}|\$\w+)/$"#);
re!(run_before, r#"(?:^|[;&|(`{]\s*|\b(?:then|do|else|exec|env(?:\s+-i)?|sudo|timeout\s+\d+)\s+|\b(?:bash|sh|ksh|python3?|pwsh|powershell)(?:\s+-[\w-]+)*\s+|"\$@"\s+)["']?\S*$"#);
re!(source_before, r#"(?:^|[;&|{]\s*|\bthen\s+|\bdo\s+)(?:\.|source)\s+["']?\S*$"#);
re!(py_str, r#"[rbuRBU]{0,2}(?:"((?:[^"\\\n]|\\.)*)"|'((?:[^'\\\n]|\\.)*)')"#);
re!(seg, r"^[\w.@+-]+(?:/[\w.@+-]+)*/?$");
re!(sh_func_def, r"^\s*(?:function\s+)?([A-Za-z_][\w-]*)\s*\(\s*\)\s*\{?");
re!(run_words, r#"\b(?:subprocess|Popen|check_call|check_output|run|call|system|execv\w*)\b|[\[(,]\s*["'](?:bash|sh|/bin/sh|/bin/bash)["']"#);
re!(var_ref, r#"["']?\$\{?(\w+)\}?["']?"#);
re!(spec_name, r"(?m)^Name:\s*(\S+)");
re!(join_base, r"(?:join\(|Path\()\s*(\w+)\s*,\s*$|\b(\w+)\s*/\s*$");
re!(assign_re, r"^\s*(\w+)\s*=");
re!(between, r"^[\s,/+]*$");

fn is(r: Option<&Regex>, text: &str) -> bool {
    r.is_some_and(|r| r.is_match(text))
}

/// 파이썬 글 모드로 읽은 글(\r\n · \r → \n).
fn read(root: &str, rel: &str) -> Option<String> {
    let raw = std::fs::read(Path::new(root).join(rel)).ok()?;
    Some(String::from_utf8_lossy(&raw).replace("\r\n", "\n").replace('\r', "\n"))
}

/// posixpath.normpath(상대 경로).
fn normpath(path: &str) -> String {
    let abs = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." if !abs && matches!(parts.last(), None | Some(&"..")) => parts.push(".."),
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let body = parts.join("/");
    match (abs, body.is_empty()) {
        (true, _) => format!("/{body}"),
        (false, true) => ".".into(),
        _ => body,
    }
}

fn dirname(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}

fn splitext_ext(p: &str) -> &str {
    let name = p.rsplit('/').next().unwrap_or(p);
    match name.rfind('.') {
        Some(at) if name[..at].chars().any(|c| c != '.') => &name[at..],
        _ => "",
    }
}

struct Ctx<'a> {
    root: &'a str,
    known: &'a HashSet<String>,
}

impl Ctx<'_> {
    fn isdir(&self, rel: &str) -> bool {
        !rel.is_empty() && Path::new(self.root).join(rel).is_dir()
    }

    /// 경로 끝(tail)을 start 파일의 폴더부터 뿌리까지 올라가며 처음 있는 저장소 경로로(shlinks.resolve).
    fn resolve(&self, tail: &str, start: &str, known: Option<&HashSet<String>>, isdir: bool) -> Option<String> {
        let tail = if tail.starts_with("./") { tail.trim_start_matches(['.', '/']) } else { tail };
        if tail.is_empty() || tail.starts_with('/') {
            return None;
        }
        let mut folder = dirname(start).to_string();
        loop {
            let cand = if folder.is_empty() { normpath(tail) } else { normpath(&format!("{folder}/{tail}")) };
            if known.is_some_and(|k| k.contains(&cand)) || (isdir && self.isdir(&cand)) {
                return Some(cand);
            }
            if folder.is_empty() {
                return None;
            }
            folder = dirname(&folder).to_string();
        }
    }
}

fn comment_free(line: &str, lang: &str) -> String {
    if !matches!(lang, "sh" | "yml" | "make" | "spec" | "ps") {
        return line.to_string();
    }
    let (mut out, mut quote, mut prev) = (String::new(), None::<char>, None::<char>);
    for (k, ch) in line.chars().enumerate() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '#' && (k == 0 || matches!(prev, Some(' ') | Some('\t') | Some(';'))) {
            return out;
        }
        out.push(ch);
        prev = Some(ch);
    }
    out
}

pub fn lang_of(rel: &str) -> Option<&'static str> {
    let base = rel.rsplit('/').next().unwrap_or(rel);
    if rel.ends_with(".sh") || rel.ends_with(".bash") {
        Some("sh")
    } else if rel.ends_with(".py") {
        Some("py")
    } else if rel.ends_with(".ps1") || rel.ends_with(".psm1") {
        Some("ps")
    } else if rel.ends_with(".yml") || rel.ends_with(".yaml") {
        Some("yml")
    } else if base == "Makefile" || rel.ends_with(".mk") {
        Some("make")
    } else if rel.ends_with(".spec") || rel.ends_with(".spec.in") {
        Some("spec")
    } else {
        None
    }
}

/// PATH_TOKEN = (?<![\w.$}-])((?:[\w.@+-]+/)*[\w.@+-]+(?:\.sh|\.py|\.ps1|\.bash))(?![\w.]) 의 finditer — (바이트 시작, 끝).
/// 한 자리에서 되돌아가기 순서의 첫 성공 = 맞는 끝 가운데 가장 긴 것.
fn path_tokens(line: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let n = chars.len();
    let byte = |i: usize| if i < n { chars[i].0 } else { line.len() };
    let t = |c: char| word_char(c) || matches!(c, '.' | '@' | '+' | '-');
    let (mut out, mut i) = (Vec::new(), 0);
    while i < n {
        let lb_ok = i == 0 || !(word_char(chars[i - 1].1) || matches!(chars[i - 1].1, '.' | '$' | '}' | '-'));
        let mut found = None;
        if lb_ok && t(chars[i].1) {
            let mut j = i;
            loop {
                while j < n && t(chars[j].1) {
                    j += 1;
                }
                if j + 1 < n && chars[j].1 == '/' && t(chars[j + 1].1) {
                    j += 1;
                } else {
                    break;
                }
            }
            for e in (i + 1..=j).rev() {
                if chars[e - 1].1 == '/' || (e < n && (word_char(chars[e].1) || chars[e].1 == '.')) {
                    continue;
                }
                let text = &line[byte(i)..byte(e)];
                let last = text.rsplit('/').next().unwrap_or(text);
                if SCRIPT_EXT.iter().any(|x| last.len() > x.len() && last.ends_with(x)) {
                    found = Some(e);
                    break;
                }
            }
        }
        match found {
            Some(e) => {
                out.push((byte(i), byte(e)));
                i = e;
            }
            None => i += 1,
        }
    }
    out
}

/// 셸 · spec · yml · Makefile 글 → [(줄, 대상, 꼴)]. 꼴 = run · source · name(shlinks.text_paths).
fn text_paths(cx: &Ctx, rel: &str, text: &str, lang: &str, variables: &HashMap<String, String>) -> Vec<(i32, String, String)> {
    let mut text = text.to_string();
    if lang == "spec" {
        if let Some(name) = spec_name().and_then(|r| r.captures(&text)).map(|m| m[1].to_string()) {
            text = text.replace("%%{name}", &name).replace("%{name}", &name);
        }
    }
    let mut out = Vec::new();
    for (no, raw) in text.split('\n').enumerate() {
        let no = no as i32 + 1;
        let line = comment_free(raw, lang);
        if line.trim().is_empty() {
            continue;
        }
        for m in var_ref().into_iter().flat_map(|r| r.captures_iter(&line)) {
            let (Some(whole), Some(var)) = (m.get(0), m.get(1)) else { continue };
            let Some(target) = variables.get(var.as_str()) else { continue };
            let before = &line[..whole.start()];
            let (src, run) = (is(source_before(), before), is(run_before(), before));
            if !target.is_empty() && cx.known.contains(target) && target != rel && (src || run) {
                out.push((no, target.clone(), if src { "source" } else { "run" }.to_string()));
            }
        }
        for (s, e) in path_tokens(&line) {
            let (token, before) = (&line[s..e], &line[..s]);
            let pre = var_prefix().and_then(|r| r.captures(before));
            let var = pre.as_ref().and_then(|p| p.get(1)).map(|v| v.as_str());
            let target = match var.and_then(|v| variables.get(v)).filter(|t| !t.is_empty()) {
                Some(dir) => cx.resolve(token, &format!("{}/x", dir.trim_end_matches('/')), Some(cx.known), false),
                None => cx.resolve(token, rel, Some(cx.known), false),
            };
            let Some(target) = target.filter(|t| t != rel) else { continue };
            let head = match pre.as_ref().and_then(|p| p.get(0)) {
                Some(p) => &before[..p.start()],
                None => before,
            };
            let kind = if is(source_before(), head) { "source" } else if is(run_before(), head) { "run" } else { "name" };
            out.push((no, target, kind.to_string()));
        }
    }
    out
}

/// 파이썬 글 → [(줄, 대상, 꼴)] — 한 줄의 글 조각을 이어 저장소 파일이 되는 것.
fn py_paths(cx: &Ctx, rel: &str, text: &str) -> Vec<(i32, String, String)> {
    let (mut out, mut dirs, mut in_doc) = (Vec::new(), HashMap::<String, String>::new(), false);
    let empty = HashSet::new();
    for (no, line) in text.split('\n').enumerate() {
        let no = no as i32 + 1;
        if line.matches("\"\"\"").count() % 2 == 1 || line.matches("'''").count() % 2 == 1 {
            in_doc = !in_doc;
            continue;
        }
        if in_doc || line.trim_start().starts_with('#') {
            continue;
        }
        let lits: Vec<(usize, usize, String)> = py_str()
            .into_iter()
            .flat_map(|r| r.captures_iter(line))
            .filter_map(|m| {
                let whole = m.get(0)?;
                let body = m.get(1).or(m.get(2)).map_or("", |x| x.as_str()).to_string();
                is(seg(), &body).then_some((whole.start(), whole.end(), body))
            })
            .collect();
        let mut seen: HashSet<String> = HashSet::new();
        let assign = assign_re().and_then(|r| r.captures(line)).and_then(|m| m.get(1)).map(|m| m.as_str().to_string());
        for i in 0..lits.len() {
            let prefix = join_base().and_then(|r| r.captures(&line[..lits[i].0])).and_then(|b| b.get(1).or(b.get(2)).map(|x| x.as_str().to_string())).and_then(|name| dirs.get(&name).cloned());
            let mut parts: Vec<&str> = Vec::new();
            for j in i..(i + 6).min(lits.len()) {
                if j > i && !is(between(), &line[lits[j - 1].1..lits[j].0]) {
                    break;
                }
                parts.push(lits[j].2.trim_matches('/'));
                let cand = parts.join("/");
                let target = if let Some(prefix) = &prefix {
                    let full = normpath(&format!("{prefix}/{cand}"));
                    if let Some(a) = assign.as_ref().filter(|_| i == 0 && cx.isdir(&full)) {
                        dirs.insert(a.clone(), full.clone());
                    }
                    cx.known.contains(&full).then_some(full)
                } else {
                    if let Some(a) = assign.as_ref().filter(|_| i == 0 && (cand.trim_matches('/').contains('/') || j > i)) {
                        if let Some(folder) = cx.resolve(&cand, rel, Some(&empty), true) {
                            dirs.insert(a.clone(), folder);
                        }
                    }
                    if !SCRIPT_EXT.iter().any(|x| cand.ends_with(x)) && !(cand.contains('/') && !splitext_ext(&cand).is_empty()) {
                        continue;
                    }
                    cx.resolve(&cand, rel, Some(cx.known), false)
                };
                if let Some(target) = target.filter(|t| t != rel && !seen.contains(t)) {
                    seen.insert(target.clone());
                    out.push((no, target, if is(run_words(), line) { "run" } else { "name" }.to_string()));
                }
            }
        }
    }
    out
}

/// 셸 글 → {함수 이름: 정의 줄}(차례 그대로).
fn sh_funcs(text: &str) -> Vec<(String, i32)> {
    let mut out: Vec<(String, i32)> = Vec::new();
    for (no, line) in text.split('\n').enumerate() {
        if let Some(m) = sh_func_def().and_then(|r| r.captures(line)) {
            if !line.trim_start().starts_with('#') && !out.iter().any(|(n, _)| *n == m[1]) {
                out.push((m[1].to_string(), no as i32 + 1));
            }
        }
    }
    out
}

/// 셸 글에서 명령 자리에 나온 names 의 함수 이름 → [(줄, 이름)] — (?![\w-])(?!\s*\(\s*\)) 는 찾은 뒤 본다.
fn func_calls(text: &str, names: &[String]) -> Vec<(i32, String)> {
    if names.is_empty() {
        return Vec::new();
    }
    let mut sorted: Vec<&String> = names.iter().collect();
    sorted.sort_by_key(|n| std::cmp::Reverse(n.len()));
    let alts: Vec<String> = sorted.iter().map(|n| regex::escape(n)).collect();
    let Ok(rx) = Regex::new(&format!(r"(?:^|[;&|({{`]|\$\(|\b(?:then|do|else|if|elif|while|until|!)\s)\s*({})", alts.join("|"))) else { return Vec::new() };
    let Ok(defn) = Regex::new(r"^\s*\(\s*\)") else { return Vec::new() };
    let mut out = Vec::new();
    for (no, raw) in text.split('\n').enumerate() {
        let line = comment_free(raw, "sh");
        if is(sh_func_def(), &line) {
            continue;
        }
        let mut pos = 0;
        while pos <= line.len() {
            let Some(m) = rx.captures_at(&line, pos) else { break };
            let (Some(whole), Some(name)) = (m.get(0), m.get(1)) else { break };
            let rest = &line[name.end()..];
            if !rest.chars().next().is_some_and(|c| word_char(c) || c == '-') && !defn.is_match(rest) {
                out.push((no as i32 + 1, name.as_str().to_string()));
                pos = whole.end().max(whole.start() + 1);
            } else {
                pos = whole.start() + line[whole.start()..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    out
}

/// → 부름 · 시험 · 함수 · 그래프 밖 파일(shlinks.scan). 규칙 scripts 가 없거나 뿌리가 없으면 None.
pub fn scan(root: Option<&str>, files: &[String], rules: &Value, is_test: &dyn Fn(&str) -> bool) -> Option<Script> {
    let root = root.filter(|r| Path::new(r).is_dir())?;
    if !rules.as_object().is_some_and(|o| !o.is_empty()) {
        return None;
    }
    let known: HashSet<String> = files.iter().cloned().collect();
    let cx = Ctx { root, known: &known };
    let pats = |key: &str| rules[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>();
    let (skip, scope) = (pats("exclude"), pats("scope"));
    let mut extra: Vec<String> = Vec::new();
    for pattern in pats("extra") {
        let opts = glob::MatchOptions { require_literal_leading_dot: true, ..glob::MatchOptions::new() };
        let full_pattern = format!("{}/{pattern}", root.trim_end_matches('/'));
        let mut found: Vec<String> = glob::glob_with(&full_pattern, opts).into_iter().flatten().flatten().map(|p| p.to_string_lossy().into_owned()).collect();
        found.sort();
        for full in found {
            let rel = full.strip_prefix(&format!("{}/", root.trim_end_matches('/'))).unwrap_or(&full).to_string();
            if !known.contains(&rel) && Path::new(&full).is_file() && !skip.iter().any(|p| fnmatch(&rel, p)) && !extra.contains(&rel) {
                extra.push(rel);
            }
        }
    }
    let variables: HashMap<String, String> = rules["vars"].as_object().into_iter().flatten().filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string()))).collect();
    let (mut calls, mut tests, mut funcs) = (Vec::new(), Vec::new(), Vec::new());
    let mut texts: Vec<(String, String)> = Vec::new();
    for rel in files.iter().chain(extra.iter()) {
        if !scope.is_empty() && !scope.iter().any(|p| rel.starts_with(p.as_str()) || fnmatch(rel, p)) && !extra.contains(rel) {
            continue;
        }
        if skip.iter().any(|p| fnmatch(rel, p)) {
            continue;
        }
        let Some(lang) = lang_of(rel) else { continue };
        let Some(text) = read(root, rel) else { continue };
        let got = if lang == "py" { py_paths(&cx, rel, &text) } else { text_paths(&cx, rel, &text, lang, &variables) };
        if lang == "sh" {
            texts.push((rel.clone(), text));
        }
        for (no, target, kind) in got {
            let row = (rel.clone(), no, target, kind);
            if is_test(rel) { tests.push(row) } else { calls.push(row) }
        }
    }
    let defs: HashMap<&str, Vec<(String, i32)>> = texts.iter().map(|(rel, text)| (rel.as_str(), sh_funcs(text))).collect();
    let text_of: HashMap<&str, &str> = texts.iter().map(|(r, t)| (r.as_str(), t.as_str())).collect();
    let mut sourced: Vec<(String, BTreeSet<String>)> = Vec::new();
    for (rel, _, target, kind) in calls.iter().chain(tests.iter()) {
        if kind == "source" && text_of.contains_key(rel.as_str()) && text_of.contains_key(target.as_str()) {
            match sourced.iter_mut().find(|(r, _)| r == rel) {
                Some((_, libs)) => {
                    libs.insert(target.clone());
                }
                None => sourced.push((rel.clone(), BTreeSet::from([target.clone()]))),
            }
        }
    }
    for (rel, libs) in &sourced {
        let mine: HashSet<&str> = defs.get(rel.as_str()).into_iter().flatten().map(|(n, _)| n.as_str()).collect();
        let mut names: Vec<(String, String)> = Vec::new();
        for lib in libs {
            for (name, _) in defs.get(lib.as_str()).into_iter().flatten() {
                if !mine.contains(name.as_str()) && !names.iter().any(|(n, _)| n == name) {
                    names.push((name.clone(), lib.clone()));
                }
            }
        }
        let only: Vec<String> = names.iter().map(|(n, _)| n.clone()).collect();
        for (no, name) in func_calls(text_of[rel.as_str()], &only) {
            let lib = names.iter().find(|(n, _)| *n == name).map(|(_, l)| l.clone()).unwrap_or_default();
            funcs.push((rel.clone(), no, lib, name));
        }
    }
    Some(Script { calls, tests, funcs, extra })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_tokens_follow_lookarounds_and_backtracking() {
        let words = |line: &str| path_tokens(line).into_iter().map(|(s, e)| line[s..e].to_string()).collect::<Vec<_>>();
        assert_eq!(words("bash scripts/a.sh x.py"), ["scripts/a.sh", "x.py"]);
        assert_eq!(words("$DIR/x.sh ${A}/b.py"), ["x.sh", "b.py"]); // 앞이 '/' 면 그 뒤부터(파이썬 실측)
        assert_eq!(words("run a.sh.bak a.sh-b.shz c.sh/"), ["a.sh", "c.sh"]); // 뒤가 '.' · 글자면 짧은 끝으로
        assert_eq!(words("x//y.sh"), ["y.sh"]);
        assert_eq!(words("가a.sh $x.sh"), ["가a.sh"]); // 한글도 \w · 앞이 '$' 면 아님
    }

    #[test]
    fn small_helpers() {
        assert_eq!(comment_free("echo 'a#b' # c", "sh"), "echo 'a#b' ");
        assert_eq!(comment_free("x#y", "sh"), "x#y");
        assert_eq!((normpath("a/../b/./c"), normpath("../x"), splitext_ext("a/b.c"), splitext_ext("a/.rc")), ("b/c".into(), "../x".into(), ".c", ""));
        assert_eq!(func_calls("f() {\n  helper x\n  helper-2\n  echo; helper\n", &["helper".into()]), vec![(2, "helper".to_string()), (4, "helper".to_string())]);
        assert_eq!(sh_funcs("a() {\nfunction b {\nfunction c() {\n"), vec![("a".to_string(), 1), ("c".to_string(), 3)]);
    }
}
