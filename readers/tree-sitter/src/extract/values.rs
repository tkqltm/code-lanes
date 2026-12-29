//! 변수 · 열쇠에 담긴 것이 함수인가 — `var h = wrap(func(w, r) { … })` · `const get = asyncHandler(async (req, res) => …)` · `load: () => …`.
//!
//! 규칙은 하나다: 값이 함수 글이거나, 함수 글을 인자로 받은 부름이면 함수를 담은 이름이다. 부른 것이 받는 쪽 있는 이름이면(`a.b(…)`)
//! 받는 쪽이 이 파일이 가져온 이름(모듈 · 꾸러미)일 때만이다 — `items.map(x => …)` · `[1, 2].filter(…)` 는 값에게 시킨 일이라 결과도 값이다.
//! 가져온 것이 상수 목록일 수도 있어(`METHODS.map(…)`), 언어의 모음이 가진 메서드 이름(func_values.gives)이면 가져온 이름이어도 값이다.
//! `new X(…)` · `await f(…)` · 바로 부르는 함수 글 `(() => …)()` 도 결과가 값이다.

use super::{text, Import};
use crate::spec::{FuncValues, Kind};
use std::collections::HashSet;
use tree_sitter::Node;

/// 값 식을 본 답
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Holds {
    Value,
    Function,
    /// 이 이름이 가져온 모듈이면 함수, 아니면 값
    IfModule(String),
}

fn is(kinds: &[String], n: Node) -> bool {
    kinds.iter().any(|k| k == n.kind())
}

/// 이름표를 단 노드에서 이름 노드 — C 계열 선언자(`*names[]` · `(*handler)(int)`)는 맨 안쪽(함수 선언 `int f(int)` 이면 없다), `exports.f` 는 끝 이름,
/// Julia `x::Int` 는 앞. 자식까지 패턴에 적으면 질의를 짓는 데 몇 배가 든다
pub(super) fn declared(mut n: Node) -> Option<Node> {
    match n.kind() {
        "member_expression" => return n.child_by_field_name("property"),
        "typed_expression" => return n.named_child(0).filter(|c| c.kind() == "identifier"),
        _ => {}
    }
    while n.kind().ends_with("_declarator") {
        let inner = n.child_by_field_name("declarator").or_else(|| (0..n.named_child_count()).rev().find_map(|i| n.named_child(i as u32)))?;
        let wrapped = inner.kind() == "parenthesized_declarator";
        // 괄호 안이 이름뿐이면 선언이 아니라 매크로 부름이고(`REGISTER(x);`), 함수 꼴은 `(*이름)(…)` 이어야 변수다
        if (n.kind() == "parenthesized_declarator" && !inner.kind().ends_with("_declarator")) || (n.kind() == "function_declarator" && !wrapped) {
            return None;
        }
        n = inner;
    }
    Some(n)
}

fn bare<'t>(mut n: Node<'t>, rule: &FuncValues) -> Node<'t> {
    while is(&rule.peel, n) {
        let Some(inner) = n.named_child(0) else { break };
        n = inner;
    }
    n
}

/// 겹쳐 감싼 부름(`a(b(func…))`)은 이 깊이까지 본다
const DEPTH: usize = 4;

pub(super) fn holds(name: Node, node: Node, src: &str, rule: &FuncValues) -> Holds {
    let got = look(node, src, rule, DEPTH);
    if got == Holds::Value {
        return got;
    }
    // 문법이 값을 못 읽어 뒤에 오는 메서드의 몸을 값으로 삼은 자리(Groovy `String A = B.C` 다음 줄의 `static void save(…) { … }`)
    let torn = node.prev_sibling().is_some_and(|p| p.is_error());
    // 부름 하나의 답을 여러 이름이 나눠 받았다(Lua `local ok, err = pcall(function() … end)`) — 받은 것은 함수를 부른 결과다
    let comma = |n: Node| n.next_sibling().is_some_and(|s| s.kind() == ",");
    let shared = comma(name) && !comma(node) && !is(&rule.literal, bare(node, rule));
    if torn || shared { Holds::Value } else { got }
}

fn look(node: Node, src: &str, rule: &FuncValues, depth: usize) -> Holds {
    let node = bare(node, rule);
    if is(&rule.literal, node) {
        return Holds::Function;
    }
    if depth == 0 || !is(&rule.call, node) {
        return Holds::Value;
    }
    let field = |names: [&str; 2]| names.into_iter().find_map(|f| node.child_by_field_name(f));
    let (Some(callee), Some(args)) = (field(["function", "name"]), field(["arguments", "argument"])) else { return Holds::Value };
    let mut walk = args.walk();
    if !args.named_children(&mut walk).any(|a| look(a, src, rule, depth - 1) != Holds::Value) {
        return Holds::Value;
    }
    let mut callee = bare(callee, rule);
    if is(&rule.literal, callee) || is(&rule.call, callee) {
        return Holds::Value;
    }
    if !is(&rule.member, callee) {
        return Holds::Function;
    }
    // 모음의 메서드(`METHODS.map(m => …)`)는 가져온 이름에 불러도 값을 낸다
    let method = callee.named_child(callee.named_child_count().saturating_sub(1) as u32);
    if method.is_some_and(|m| rule.gives.iter().any(|g| g == text(m, src))) {
        return Holds::Value;
    }
    // 받는 쪽의 맨 앞이 이름 하나여야 모듈일 수 있다(`this.x.map(…)` · `f().then(…)` 는 값)
    while is(&rule.member, callee) {
        let Some(inner) = callee.named_child(0) else { return Holds::Value };
        callee = inner;
    }
    if callee.kind() == "identifier" { Holds::IfModule(text(callee, src).to_string()) } else { Holds::Value }
}

/// 이 파일이 가져오며 묶은 이름인가 — 별칭 없는 꾸러미는 경로의 마지막 조각(Go `…/hcl/v2` 는 판 번호 앞 조각)
pub(super) fn imports_name(imports: &[Import], name: &str) -> bool {
    let last = |m: &str| {
        let mut segs = m.trim_matches(['"', '`', '\'']).rsplit(['/', '.']);
        let end = segs.next().unwrap_or("");
        let version = end.strip_prefix('v').is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()));
        if version { segs.next() == Some(name) } else { end == name }
    };
    imports.iter().any(|i| match &i.alias {
        Some(a) => a == name,
        None => i.items.iter().any(|x| x == name) || (i.items.is_empty() && i.module.as_deref().is_some_and(last)),
    })
}

/// 문장 몸들의 범위(가장 바깥 것만, 앞에서 뒤 차례). class_ends 에서 끝나는 몸은 클래스의 것이라 들어가 본다. 문장 몸 안으로는 들어가지 않으므로 큰 파일도 맨 위 짜임만 훑는다
pub(super) fn blocks(root: Node, kinds: &[String], class_ends: &HashSet<usize>) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut c = root.walk();
    loop {
        let n = c.node();
        let body = is(kinds, n) && !class_ends.contains(&n.end_byte());
        if body {
            out.push((n.start_byte(), n.end_byte()));
        }
        if !body && n.named_child_count() > 0 && c.goto_first_child() {
            continue;
        }
        while !c.goto_next_sibling() {
            if !c.goto_parent() {
                return out;
            }
        }
    }
}

/// at 이 그 범위들 가운데 하나 안인가
pub(super) fn inside(ranges: &[(usize, usize)], at: usize) -> bool {
    let n = ranges.partition_point(|r| r.0 <= at);
    n > 0 && at < ranges[n - 1].1
}

/// 글로 읽은 이름 하나 — (종류, 이름의 범위, 정의의 범위)
pub(super) type Written = (Kind, (usize, usize), (usize, usize));

/// at 의 낱말의 끝(낱말이 아니면 at)
fn word_end(src: &str, at: usize) -> usize {
    at + src[at..].find(|c: char| !c.is_alphanumeric() && c != '_' && c != '$').unwrap_or(src.len() - at)
}

/// 빈칸과 주석 뒤
fn skip_blank(src: &str, mut at: usize) -> usize {
    loop {
        at += src[at..].len() - src[at..].trim_start().len();
        let rest = &src[at..];
        at += match rest.as_bytes() {
            [b'/', b'/', ..] | [b'#', ..] => rest.find('\n').unwrap_or(rest.len()),
            [b'/', b'*', ..] => rest.find("*/").map_or(rest.len(), |n| n + 2),
            _ => return at,
        };
    }
}

/// at 뒤에서 깊이 0 에 처음 나오는 stop 가운데 하나의 자리 — 괄호와 따옴표 안은 건너뛴다. 없으면 글의 끝
fn past_until(src: &str, mut at: usize, stop: &[u8]) -> usize {
    let (b, mut depth) = (src.as_bytes(), 0usize);
    while at < b.len() {
        match b[at] {
            c if depth == 0 && stop.contains(&c) => return at,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            q @ (b'"' | b'\'') => {
                at += 1;
                while at < b.len() && b[at] != q && b[at] != b'\n' {
                    at += 1 + usize::from(b[at] == b'\\');
                }
            }
            b'/' if matches!(b.get(at + 1), Some(b'/' | b'*')) => {
                at = skip_blank(src, at);
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    b.len()
}

/// `typedef NS_ENUM(NSInteger, Color) { ColorRed, … };` 의 형 이름과 원소 — 문법이 모르는 매크로라 나무에는 흩어진 조각뿐이다(lang.json enum_macros)
pub(super) fn macro_enums(src: &str, macros: &[String], out: &mut Vec<Written>) {
    for (at, m) in macros.iter().flat_map(|m| src.match_indices(m.as_str())) {
        let open = at + m.len();
        if !src[open..].starts_with('(') || src[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let close = past_until(src, open + 1, b")\n");
        let mut body = skip_blank(src, (close + 1).min(src.len()));
        if !src[body..].starts_with('{') || !src[close..].starts_with(')') {
            continue;
        }
        let args = &src[open + 1..close];
        let name = args.rfind(',').map_or(open + 1, |i| open + 2 + i);
        let name = name + (src[name..close].len() - src[name..close].trim_start().len());
        out.push((Kind::Alias, (name, word_end(src, name).min(close)), (at, body)));
        body += 1;
        loop {
            body = skip_blank(src, body);
            let end = word_end(src, body);
            if end == body {
                break;
            }
            out.push((Kind::Value, (body, end), (body, end)));
            body = past_until(src, end, b",}");
            if !src[body..].starts_with(',') {
                break;
            }
            body += 1;
        }
    }
}

/// at 의 값이 Groovy 함수 글(`{ … }` · `(a, b) -> { … }`)이면 그 끝
fn literal_end(src: &str, at: usize) -> Option<usize> {
    let body = if src[at..].starts_with('(') {
        let after = skip_blank(src, (past_until(src, at + 1, b")") + 1).min(src.len()));
        src[after..].starts_with("->").then(|| skip_blank(src, after + 2))?
    } else {
        at
    };
    if src[body..].starts_with('{') {
        Some((past_until(src, body + 1, b"}") + 1).min(src.len()))
    } else {
        (body > at).then(|| body + src[body..].find('\n').unwrap_or(src.len() - body))
    }
}

/// 줄머리의 꾸밈말에 `static` 이 있는 필드 — `static` 은 클래스 바로 안에만 적을 수 있어, 나무가 찢어진 파일에서도 이 줄이면 클래스의 것이다(lang.json static_lines).
/// 값이 클로저 글이면 함수다(`{ … }()` 는 값)
pub(super) fn static_fields(src: &str) -> Vec<Written> {
    const WORDS: [&str; 9] = ["static", "final", "public", "private", "protected", "transient", "volatile", "def", "synchronized"];
    let mut out = Vec::new();
    let mut line = 0;
    while line < src.len() {
        let end = src[line..].find('\n').map_or(src.len(), |n| line + n);
        let next = end + 1;
        let (mut at, mut fixed) = (line + (src[line..end].len() - src[line..end].trim_start().len()), false);
        loop {
            let e = word_end(src, at).min(end);
            if e == at || !WORDS.contains(&&src[at..e]) {
                break;
            }
            fixed |= &src[at..e] == "static";
            at = e + (src[e..end].len() - src[e..end].trim_start().len());
        }
        if fixed {
            // 남은 것은 `[형] 이름 [= 값]` — `=` 앞의 마지막 낱말이 이름이다. 괄호가 먼저 오면 메서드다
            let eq = at + src[at..end].find(['=', '(', '{', ';']).unwrap_or(end - at);
            let head = src[at..eq].trim_end();
            let from = head.rfind(|c: char| !c.is_alphanumeric() && c != '_' && c != '$').map_or(0, |i| i + head[i..].chars().next().map_or(1, char::len_utf8));
            let name = (at + from, at + head.len());
            let ends = src[eq..end].starts_with(['=', ';']) || src[eq..end].trim().is_empty();
            let named = src[name.0..name.1].starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '$');
            if ends && named && !matches!(&src[name.0..name.1], "class" | "interface" | "enum") {
                let close = if src[eq..end].starts_with('=') { literal_end(src, skip_blank(src, eq + 1)) } else { None };
                let held = close.is_some_and(|c| !src[c..].trim_start_matches([' ', '\t']).starts_with('('));
                out.push((if held { Kind::Held } else { Kind::Value }, name, (line, close.unwrap_or(end).max(name.1))));
            }
        }
        line = next;
    }
    out
}
