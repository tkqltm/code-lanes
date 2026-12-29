//! JS · TS 의 주소 식을 글자로 — 같은 파일 · 들여온 파일의 상수, 이어 붙이기, 틀 글, `a ? B : C`, `env || '기본'`.
//! 모르는 조각은 "{}" 로 남는다.

use super::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

/// 갈림이 많아지면 모르는 것으로
const MOST: usize = 4;
/// 상수를 따라가는 깊이 — 서로를 가리키는 상수에서 멈춘다. 삼항 → 들여온 상수 → 틀 글 → 환경 변수의 기본값이 여섯 겹이다
const DEPTH: usize = 8;

pub(super) struct Ctx<'c, 't> {
    pub(super) codes: &'c [Option<Code<'t>>],
    pub(super) imports: &'c HashMap<usize, Imports>,
    /// 환경 변수를 읽은 횟수
    pub(super) reads: Cell<usize>,
    /// 읽다가 만난 환경 변수 이름
    pub(super) env: RefCell<BTreeSet<String>>,
    /// 환경 변수에 넣어 읽을 값(`.env*` 의 것)
    pub(super) given: RefCell<HashMap<String, String>>,
}

re!(env_read, r"^(?:process\s*\.\s*env|import\s*\.\s*meta\s*\.\s*env)\s*\.\s*([A-Za-z_]\w*)$");

fn unknown() -> Vec<String> {
    vec!["{}".to_string()]
}

fn trim(code: &Code, (mut from, mut to): (usize, usize)) -> (usize, usize) {
    let bytes = code.text.as_bytes();
    while from < to && bytes[from].is_ascii_whitespace() {
        from += 1;
    }
    while to > from && bytes[to - 1].is_ascii_whitespace() {
        to -= 1;
    }
    (from, to)
}

/// 맨 바깥(괄호 밖)의 자리들 — (자리, 글자)
fn outer(code: &Code, part: (usize, usize)) -> Vec<(usize, u8)> {
    let mut depth = 0i32;
    let mut out = Vec::new();
    for (at, b) in code.mask.as_bytes()[part.0..part.1].iter().enumerate() {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            _ if depth == 0 => out.push((part.0 + at, *b)),
            _ => {}
        }
    }
    out
}

/// part 의 식이 될 수 있는 글자들
pub(super) fn expand(ctx: &Ctx, file: usize, part: (usize, usize), depth: usize) -> Vec<String> {
    let Some(code) = ctx.codes.get(file).and_then(Option::as_ref) else { return unknown() };
    let part = trim(code, part);
    if depth > DEPTH || part.0 >= part.1 {
        return unknown();
    }
    let marks = outer(code, part);
    let next = |at: usize| code.mask.as_bytes().get(at + 1).copied().unwrap_or(b' ');
    let prev = |at: usize| if at == 0 { b' ' } else { code.mask.as_bytes()[at - 1] };
    // a ? b : c — 두 갈래 모두
    if let Some(&(q, _)) = marks.iter().find(|(at, b)| *b == b'?' && !matches!(next(*at), b'.' | b'?') && prev(*at) != b'?') {
        let mut open = 0;
        for &(at, b) in marks.iter().filter(|(at, _)| *at > q) {
            match b {
                b'?' if !matches!(next(at), b'.' | b'?') && prev(at) != b'?' => open += 1,
                b':' if open == 0 => {
                    let mut out = expand(ctx, file, (q + 1, at), depth + 1);
                    out.extend(expand(ctx, file, (at + 1, part.1), depth + 1));
                    out.sort();
                    out.dedup();
                    return if out.len() > MOST { unknown() } else { out };
                }
                b':' => open -= 1,
                _ => {}
            }
        }
        return unknown();
    }
    // a || b · a ?? b — a 를 알면 a. 모르면 b 는 설정이 없을 때의 값일 때만 쓴다: a 가 환경 변수이거나 b 가 주소.
    // `vm.id ?? ''` 같은 실행 중 값의 빈 자리표를 쓰면 길의 마디가 사라진다.
    if let Some(&(at, _)) = marks.iter().find(|(at, b)| (*b == b'|' && next(*at) == b'|') || (*b == b'?' && next(*at) == b'?')) {
        let before = ctx.reads.get();
        let left = expand(ctx, file, (part.0, at), depth + 1);
        if left.iter().all(|x| !x.contains("{}")) {
            return left;
        }
        let configured = ctx.reads.get() > before;
        let right = expand(ctx, file, (at + 2, part.1), depth + 1);
        return if configured || right.iter().all(|x| x.starts_with('/') || x.starts_with("http")) { right } else { unknown() };
    }
    let cuts: Vec<usize> = marks.iter().filter(|(_, b)| *b == b'+').map(|m| m.0).collect();
    if !cuts.is_empty() {
        let mut out = vec![String::new()];
        let mut from = part.0;
        for to in cuts.into_iter().chain([part.1]) {
            let more = expand(ctx, file, (from, to), depth + 1);
            out = out.iter().flat_map(|a| more.iter().map(move |b| format!("{a}{b}"))).collect();
            if out.len() > MOST {
                return unknown();
            }
            from = to + 1;
        }
        return out;
    }
    if let Some(&(start, stop, end)) = code.strings.get(&part.0) {
        if end == part.1 {
            let body = &code.text[start..stop];
            return if code.text.as_bytes()[part.0] == b'`' { template(ctx, file, body, part.0, depth) } else { vec![body.to_string()] };
        }
    }
    let written = &code.text[part.0..part.1];
    if js_ident().is_match(written) {
        return lookup(ctx, file, written, Some(part.0), depth + 1);
    }
    if let Some(c) = env_read().captures(written) {
        ctx.reads.set(ctx.reads.get() + 1);
        if let Some(value) = ctx.given.borrow().get(&c[1]) {
            return vec![value.clone()];
        }
        ctx.env.borrow_mut().insert(c[1].to_string());
    }
    unknown()
}

/// 틀 글의 `${이름}` 을 알면 채운다
fn template(ctx: &Ctx, file: usize, body: &str, at: usize, depth: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut from = 0;
    for hole in js_hole().find_iter(body) {
        let name = body[hole.start() + 2..hole.end() - 1].trim();
        let more = if js_ident().is_match(name) { lookup(ctx, file, name, Some(at), depth + 1) } else { unknown() };
        let text = &body[from..hole.start()];
        out = out.iter().flat_map(|a| more.iter().map(move |b| format!("{a}{text}{b}"))).collect();
        if out.len() > MOST {
            return unknown();
        }
        from = hole.end();
    }
    out.iter().map(|a| format!("{a}{}", &body[from..])).collect()
}

/// `at` 자리를 감싼 여는 중괄호들(바깥 → 안)
fn blocks(code: &Code, at: usize) -> Vec<usize> {
    let mut open = Vec::new();
    for (i, b) in code.mask.as_bytes()[..at].iter().enumerate() {
        match b {
            b'{' => open.push(i),
            b'}' => {
                open.pop();
            }
            _ => {}
        }
    }
    open
}

re!(binds_block, r"(?:([A-Za-z_$][\w$]*)\s*)?\(([^()]*)\)\s*(?::[^=;{}()]*)?(?:=>\s*)?\{|([A-Za-z_$][\w$]*)\s*=>\s*\{");
re!(binds_inline, r"\(([^()]*)\)\s*(?::[^=;{}()]*)?=>|([A-Za-z_$][\w$]*)\s*=>");

fn says(params: &str, name: &str) -> bool {
    params.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).any(|w| w == name)
}

/// `name` 이 `at` 을 감싼, `level` 보다 안쪽 자리에서 다른 것(함수 인자 · `let`)으로 다시 묶였나
fn shadowed(code: &Code, name: &str, here: &[usize], level: usize, at: usize) -> bool {
    let inside = |block: usize| block >= level && here.contains(&block);
    let parameter = binds_block().captures_iter(&code.mask[..at]).any(|c| {
        let params = c.get(2).or_else(|| c.get(3)).map_or("", |m| m.as_str());
        !matches!(c.get(1).map_or("", |m| m.as_str()), "if" | "while" | "switch" | "for") && says(params, name) && c.get(0).is_some_and(|m| inside(m.end() - 1))
    });
    // 중괄호 없는 화살표 — 같은 줄에서 본다
    let line = code.mask[..at].rfind('\n').map_or(0, |i| i + 1);
    let inline = binds_inline().captures_iter(&code.mask[line..at]).any(|c| c.get(1).or_else(|| c.get(2)).is_some_and(|m| says(m.as_str(), name)));
    let local = regex::Regex::new(&format!(r"\b(?:let|var)\s+{}\b", regex::escape(name)))
        .is_ok_and(|r| r.find_iter(&code.mask[..at]).any(|m| blocks(code, m.start()).last().is_some_and(|&b| inside(b))));
    parameter || inline || local
}

/// 이름이 가리키는 상수 — 그 파일의 `const` 가운데 쓰는 자리(`at`, 다른 파일에서 들여올 때는 없음)에서 보이는 가장 안쪽 것,
/// 그 파일에 없으면 들여온 파일의 것. 다른 함수 안의 `const` 는 보이지 않는다.
pub(super) fn lookup(ctx: &Ctx, file: usize, name: &str, at: Option<usize>, depth: usize) -> Vec<String> {
    if depth > DEPTH {
        return unknown();
    }
    let Some(code) = ctx.codes.get(file).and_then(Option::as_ref) else { return unknown() };
    let Ok(define) = regex::Regex::new(&format!(r"(?m)^[ \t]*(?:export[ \t]+)?const[ \t]+{}\b[ \t]*(?::[^=\n]*)?=[ \t]*", regex::escape(name))) else { return unknown() };
    let found: Vec<(usize, usize)> = define.find_iter(&code.mask).map(|m| (m.start(), m.end())).collect();
    if found.is_empty() {
        return match ctx.imports.get(&file).and_then(|m| m.get(name)) {
            Some((target, export)) if export != "default" && export != "*" && *target != file => lookup(ctx, *target, export, None, depth + 1),
            _ => unknown(),
        };
    }
    let here = at.map_or_else(Vec::new, |at| blocks(code, at));
    // 보이는 선언의 (블록, 식) — 블록이 안쪽일수록 여는 자리가 뒤다. 맨 바깥은 0
    let visible: Vec<(usize, usize)> = found
        .iter()
        .filter_map(|&(start, end)| match blocks(code, start).last() {
            None => Some((0, end)),
            Some(block) => here.contains(block).then_some((block + 1, end)),
        })
        .collect();
    let Some(inner) = visible.iter().map(|v| v.0).max() else { return unknown() };
    if at.is_some_and(|at| shadowed(code, name, &here, inner, at)) {
        return unknown();
    }
    let mut nearest = visible.iter().filter(|v| v.0 == inner);
    match (nearest.next(), nearest.next()) {
        (Some(&(_, end)), None) => expand(ctx, file, (end, statement_end(code, end)), depth),
        _ => unknown(),
    }
}

/// `=` 뒤 식의 끝 — 괄호 밖의 `;`, 또는 다음 줄로 이어지지 않는 줄 끝
pub(super) fn statement_end(code: &Code, from: usize) -> usize {
    let bytes = code.mask.as_bytes();
    let mut depth = 0i32;
    for (at, &byte) in bytes.iter().enumerate().skip(from) {
        match byte {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' if depth == 0 => return at,
            b')' | b']' | b'}' => depth -= 1,
            b';' if depth == 0 => return at,
            b'\n' if depth == 0 => {
                let before = code.mask[from..at].trim_end();
                let after = code.mask[at..].trim_start();
                let goes_on = before.is_empty() || before.ends_with(['?', ':', '+', '|', '=', '&']) || after.starts_with(['?', ':', '+', '|', '&', '.']);
                if !goes_on {
                    return at;
                }
            }
            _ => {}
        }
    }
    bytes.len()
}
