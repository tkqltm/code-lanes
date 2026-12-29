//! 타입으로 증명하기(Conf.prove)의 읽기 몫 — 이름이 어디서 어떤 타입으로 정해졌는지 모아, 부름마다 받는 쪽의 뿌리를 짧은 글로 적는다(Call.made).
//! 푸는 몫은 resolve/prove.rs. Zig 는 이 글 대신 chain.rs 의 칸 글을 적고 resolve/prove_decl.rs 가 푼다.
//!
//! 받는 쪽 글(H): `뿌리(/칸)*`, 부름을 둘러싼 클래스가 caller 의 담는 곳과 다르면 뒤에 `^담는.곳` 을 붙인다.
//! 뿌리: `=T` 적어 둔 타입의 값 · `:T` 이름을 정한 자리가 모두 같은 만든 값(new_assign 이 쓰던 것) · `@i` 이 몫의 i 번째 부름의 값 · `!T` 이름만 부른 만들기의 값 ·
//! `$x` 이 파일에서 정한 자리가 안 보이는 이름 · `#T` 타입 이름 자리(PHP `A::m()`) · `&` 자기 자신 · `&&` 부모 · `?` 모름.
//! 받는 쪽 없는 부름은 비워 두고, 그 이름이 값 이름이면(클로저 변수) `?`, 받는 쪽이 바뀌었을 수 있는 곳(@blur)이면 `~`.
//! 칸은 그 값의 필드 · 속성이다.

use super::{chain, text};
use crate::matcher::{children, Flat};
use crate::spec::Conf;
use std::collections::{HashMap, HashSet};
use tree_sitter::Node;

/// 이름을 정한 자리에서 읽은 것
#[derive(Clone, Debug)]
pub(super) enum Seen {
    Unknown,
    /// 적어 둔 타입(다듬은 글)
    Type(String),
    /// 처음 값 식의 범위
    Value(usize, usize),
    /// 하나씩 도는 값 식의 범위(Zig `for (list) |x|` 의 list)
    Each(usize, usize),
}

impl Seen {
    /// 같은 자리를 두 패턴이 잡았을 때 앞세우는 차례 — 적은 타입 · 값 · 모름
    pub(super) fn rank(&self) -> u8 {
        match self {
            Seen::Type(_) => 0,
            Seen::Value(..) | Seen::Each(..) => 1,
            Seen::Unknown => 2,
        }
    }
}

/// 파일 하나에서 모은 것
#[derive(Default)]
pub(super) struct Bag {
    /// (이름, 이름 자리, 이 자리 뒤에서 보인다, 본 것) — 지역 변수 · 매개변수
    pub locals: Vec<(String, usize, usize, Seen)>,
    /// (자리, 이름, 본 것) — 클래스의 필드 · 속성
    pub members: Vec<(usize, String, Seen)>,
    /// 타입 매개변수 이름
    pub params: HashSet<String>,
    /// 받는 쪽 없는 이름의 뜻이 바뀌었을 수 있는 범위(받는 쪽 있는 람다 · 익명 클래스 몸)와 그 가운데 그렇지 않은 것
    pub blur: Vec<(usize, usize)>,
    pub clear: HashSet<(usize, usize)>,
}

/// 타입 글 다듬기 — 앞뒤 꾸밈을 떼고 `a.b.Foo` 꼴만. 타입 인자가 붙었으면 끝에 `<`. 함수 · 배열 · 튜플 · 합타입은 None. 맨 앞 이름공간 글(PHP `\A\B`)은 앞에 `.`
pub(super) fn type_text(raw: &str, conf: &Conf) -> Option<String> {
    let rule = conf.prove.as_ref()?;
    if rule.types == "zig" {
        // 지역 이름을 아직 모르니 글 그대로 둔다 — 칸으로 줄이는 것은 Names 와 ret_chain 이 한다
        return chain::written(raw).map(|_| raw.trim().to_string());
    }
    let mut t = raw.trim();
    loop {
        let before = t;
        for w in &rule.type_words {
            if let Some(rest) = t.strip_prefix(w.as_str()) {
                t = rest.trim_start();
            }
        }
        t = t.trim_end_matches(['?', '!']).trim_end();
        if t == before {
            break;
        }
    }
    // 합타입은 `Foo|null` 만 — 없음을 빼면 하나다
    if t.contains('|') {
        let mut kept = t.split('|').map(str::trim).filter(|x| !x.eq_ignore_ascii_case("null"));
        t = kept.next()?;
        if kept.next().is_some() {
            return None;
        }
    }
    let (open, close) = if rule.square { ('[', ']') } else { ('<', '>') };
    let mut generic = false;
    if t.ends_with(close) {
        let at = t.find(open)?;
        // `Foo<A>.Bar<B>` 처럼 타입 인자 뒤에 또 이름이 오는 것은 두지 않는다
        let mut depth = 0i32;
        for (i, c) in t.char_indices().skip_while(|(i, _)| *i < at) {
            depth += i32::from(c == open) - i32::from(c == close);
            if depth == 0 && i + close.len_utf8() != t.len() {
                return None;
            }
        }
        t = t[..at].trim_end();
        generic = true;
    }
    let mut out = t.to_string();
    for s in &conf.seps {
        if s != "." {
            out = out.replace(s.as_str(), ".");
        }
    }
    let body = out.strip_prefix('.').unwrap_or(&out);
    let ok = !body.is_empty() && body.split('.').all(|g| g.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && g.chars().all(|c| c.is_alphanumeric() || c == '_'));
    if !ok || rule.not_types.iter().any(|x| x == body) {
        return None;
    }
    Some(if generic { format!("{out}<") } else { out })
}

/// bases_full 에 얹는 "이 메서드는 이 타입의 확장이다" 표시의 앞글. 타입 매개변수 · 못 읽은 타입은 `?`
pub(crate) const EXTENDS: &str = "this:";

/// C# 확장 메서드(`static F(this Foo x, …)`)면 받는 타입의 표시. 내장 타입 · 배열을 늘린 것은 저장소의 클래스 값으로 부를 수 없으니 적지 않는다
pub(super) fn this_param(args: &[Node], src: &str, conf: &Conf) -> Option<String> {
    let first = args.first()?.named_child(0).filter(|p| p.kind() == "parameter")?;
    let mut c = first.walk();
    first.children(&mut c).find(|x| text(*x, src) == "this")?;
    let ty = first.child_by_field_name("type").filter(|t| !matches!(t.kind(), "array_type" | "tuple_type" | "pointer_type") && (t.kind() != "predefined_type" || text(*t, src) == "object"))?;
    Some(format!("{EXTENDS}{}", type_text(text(ty, src), conf).unwrap_or_else(|| "?".into())))
}

/// Swift 정의의 반환형 — `->` 바로 뒤 노드. 이 문법은 반환형도 name 필드라 질의로 적으면 질의 짓는 시간만 0.5초가 는다
pub(super) fn arrow_ret(def: Node) -> Option<Node> {
    let mut c = def.walk();
    let mut after = def.children(&mut c).skip_while(|n| n.kind() != "->").skip(1);
    after.find(|n| !n.kind().contains("comment")).filter(|n| n.is_named())
}

/// Swift `f(a) { … }` · `try await f(a) { … }` 는 부름 `f(a)` 를 다시 부르는 꼴로 읽힌다 — 바깥 클로저까지 안쪽 부름의 인자로 세게 그 클로저가 든 call_suffix 를 준다
pub(super) fn trailing<'t>(call: Node<'t>) -> Option<Node<'t>> {
    let suffix = |n: Node<'t>| n.child(n.child_count().checked_sub(1)? as u32).filter(|s| s.kind() == "call_suffix");
    suffix(call)?.named_child(0).filter(|a| a.kind() == "value_arguments")?;
    let mut up = call.parent()?;
    while matches!(up.kind(), "try_expression" | "await_expression") {
        up = up.parent()?;
    }
    let closure = suffix(up).filter(|s| up.kind() == "call_expression" && s.start_byte() >= call.end_byte())?;
    (closure.named_child(0)?.kind() == "lambda_literal").then_some(closure)
}

/// 이름을 정하는 노드 안의 이름 잎을 모두 — 구조 풀기 · 패턴
pub(super) fn leaves(node: Node, src: &str, sigil: &str, out: &mut Vec<(String, usize)>) {
    let mut stack = vec![node];
    let mut seen = 0usize;
    while let Some(n) = stack.pop() {
        seen += 1;
        if seen > 4096 {
            return;
        }
        if matches!(n.kind(), "identifier" | "simple_identifier" | "variable_name") {
            out.push((super::bare_var(text(n, src), sigil).to_string(), n.start_byte()));
            continue;
        }
        for i in 0..n.child_count() {
            stack.extend(n.child(i as u32));
        }
    }
}

/// 한정 이름의 끝 조각만 잡았으면(PHP `\A\B` 의 B) 그 한정 이름
pub(super) fn whole(n: Node) -> Node {
    n.parent().filter(|p| n.kind() == "name" && p.kind() == "qualified_name").unwrap_or(n)
}

/// 감싼 꺼풀(`try` · `await` · 괄호 · `!!`)을 벗긴 속 식
pub(super) fn inner<'t>(node: Node<'t>, through: &[String]) -> Node<'t> {
    let mut n = node;
    for _ in 0..6 {
        if !through.iter().any(|k| k == n.kind()) {
            break;
        }
        // Dart `Foo()..a()..b()` 의 값은 맨 앞 식이다
        if n.kind() == "cascade" {
            let Some(c) = n.named_child(0) else { break };
            n = c;
            continue;
        }
        let Some(c) = (0..n.named_child_count()).rev().find_map(|i| n.named_child(i as u32).filter(|c| !c.is_extra() && !c.kind().ends_with("operator"))) else { break };
        n = c;
    }
    n
}

/// 이름이 보이는 범위 — 앞에서부터(바깥이 먼저). `else` 를 가진 범위는 그 앞까지만(Swift `if let x … else` 의 else 쪽에서는 x 가 안 보인다)
fn scopes(tree: &[Flat], src: &str, wide: &[bool]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (i, f) in tree.iter().enumerate().filter(|(_, f)| wide.get(usize::from(f.kind)).is_some_and(|w| *w)) {
        let cut = if f.node.kind().starts_with("if") { children(tree, i).map(|c| tree[c].node).find(|x| text(*x, src) == "else") } else { None };
        out.push((f.node.start_byte(), cut.map_or(f.node.end_byte(), |x| x.start_byte())));
    }
    out
}

/// 어느 범위에도 안 든 이름 — 파일 전체
const WHOLE: (usize, usize) = (0, usize::MAX);

/// 이름 하나를 정한 자리
struct Spot {
    /// 이 자리 뒤에서 보인다 — 정하는 식(`let x = x.f()`) 안의 같은 이름은 바깥 것이다
    from: usize,
    range: (usize, usize),
    seen: Seen,
    /// 이름을 적은 자리
    at: usize,
}

/// 부름을 적을 때 묻는 것
/// 부름 식의 범위 → 그 부름의 자리(같은 범위가 둘이면 없음)와 이름만 부른 만들기의 타입 이름
type CallSpans = HashMap<(usize, usize), Option<(u32, Option<String>)>>;

pub(super) struct Names<'a> {
    src: &'a str,
    conf: &'a Conf,
    at: HashMap<String, Vec<Spot>>,
    blur: Vec<(usize, usize)>,
    /// 바깥 변수가 안 보이는 범위(ProveRule.closed — PHP 함수)
    shut: Vec<(usize, usize)>,
    calls: CallSpans,
    /// 부름 식의 첫 자리 → 끝 자리들
    starts: HashMap<usize, Vec<usize>>,
}

impl<'a> Names<'a> {
    pub(super) fn new(tree: &[Flat], wide: &[bool], src: &'a str, conf: &'a Conf, bag: &mut Bag, calls: impl Iterator<Item = ((usize, usize), Option<String>)>) -> Names<'a> {
        let rule = conf.prove.as_ref();
        let ranges = scopes(tree, src, wide);
        // 가장 안쪽 범위를 붙인다 — 자리 차례로 훑으며 열린 범위를 쌓는다
        // 클래스의 필드 · 속성은 지역 변수가 아니다 — 같은 파일의 다른 클래스에서 보이면 안 된다
        let member: HashSet<usize> = bag.members.iter().map(|m| m.0).collect();
        bag.locals.retain(|l| !member.contains(&l.1));
        bag.locals.sort_by(|a, b| (a.1, &a.0, a.3.rank()).cmp(&(b.1, &b.0, b.3.rank())));
        bag.locals.dedup_by(|a, b| a.1 == b.1 && a.0 == b.0);
        let mut at: HashMap<String, Vec<Spot>> = HashMap::new();
        let (mut stack, mut next): (Vec<(usize, usize)>, usize) = (Vec::new(), 0);
        for (name, pos, from, seen) in bag.locals.drain(..) {
            while next < ranges.len() && ranges[next].0 <= pos {
                while stack.last().is_some_and(|s| s.1 <= ranges[next].0) {
                    stack.pop();
                }
                stack.push(ranges[next]);
                next += 1;
            }
            let range = stack.iter().rev().find(|s| s.0 <= pos && pos < s.1).copied().unwrap_or(WHOLE);
            at.entry(name).or_default().push(Spot { from, range, seen, at: pos });
        }
        let clear = std::mem::take(&mut bag.clear);
        let blur = std::mem::take(&mut bag.blur).into_iter().filter(|b| !clear.contains(b)).collect();
        let mut by_span = CallSpans::new();
        let mut starts: HashMap<usize, Vec<usize>> = HashMap::new();
        for (i, (span, made)) in calls.enumerate() {
            starts.entry(span.0).or_default().push(span.1);
            by_span.entry(span).and_modify(|e| *e = None).or_insert_with(|| Some((i as u32, made)));
        }
        let shut = if rule.is_some_and(|r| r.closed) { ranges } else { Vec::new() };
        Names { src, conf, at, blur, shut, calls: by_span, starts }
    }

    fn dynamic(&self) -> bool {
        self.conf.prove.as_ref().is_some_and(|r| r.dynamic)
    }

    /// 자리 pos 에서 보이는 이름 — 없으면 None. holder = 둘러싼 클래스가 시작하는 자리. 파일 맨 위의 것은 클래스 안에서 같은 이름의 필드(물려받은 것까지)에
    /// 가려질 수 있어 둘째 값을 참으로 낸다
    fn look(&self, name: &str, pos: usize, holder: Option<usize>) -> Option<(Seen, bool)> {
        let all = self.at.get(name)?;
        if self.dynamic() {
            // 변수에 다시 넣을 수 있는 언어: 가장 안쪽 범위에서 정한 자리가 모두 같은 타입일 때만
            let near = all.iter().filter(|s| s.range.0 <= pos && pos < s.range.1).map(|s| s.range).min_by_key(|r| r.1 - r.0)?;
            if near == WHOLE && self.shut.iter().any(|s| s.0 <= pos && pos < s.1) {
                return None;
            }
            if near == WHOLE && holder.is_some() {
                return Some((Seen::Unknown, true));
            }
            let mut here = all.iter().filter(|s| s.range == near);
            let first = here.next()?;
            let Seen::Type(t) = &first.seen else { return Some((if here.next().is_none() && first.from < pos { first.seen.clone() } else { Seen::Unknown }, false)) };
            return Some((if here.all(|s| matches!(&s.seen, Seen::Type(x) if x == t)) { first.seen.clone() } else { Seen::Unknown }, false));
        }
        // 정한 자리 뒤에서만 보인다. 같은 범위에 둘이면 뒤엣것(가려 정함)
        let s = all.iter().filter(|s| s.range.0 <= pos && pos < s.range.1 && s.from <= pos).min_by_key(|s| (s.range.1 - s.range.0, usize::MAX - s.from))?;
        Some((s.seen.clone(), s.range == WHOLE && holder.is_some()))
    }

    pub(super) fn blurred(&self, pos: usize, holder: Option<usize>) -> bool {
        self.blur.iter().any(|b| b.0 <= pos && pos < b.1 && b.0 >= holder.unwrap_or(0))
    }

    /// 이름 하나의 받는 쪽 글
    fn name(&self, name: &str, pos: usize, holder: Option<usize>, depth: u8) -> String {
        match self.look(name, pos, holder) {
            Some((_, true)) if !self.blurred(pos, holder) => format!("${name}"),
            Some((Seen::Type(t), false)) => format!("={t}"),
            // 값 식 안의 이름은 그 식의 자리에서 본다 — `let x = x.f()` 의 오른쪽 x 는 바깥 것
            Some((Seen::Value(a, b), false)) if depth < 6 => self.expr((a, b), a, holder, depth + 1),
            Some(_) => "?".into(),
            None if self.conf.prove.as_ref().is_some_and(|r| r.closed || r.unseen.iter().any(|u| u == name)) => "?".into(),
            None if self.blurred(pos, holder) => "?".into(),
            None => format!("${name}"),
        }
    }

    /// 식 하나의 받는 쪽 글. holder = 둘러싼 클래스가 시작하는 자리
    pub(super) fn expr(&self, span: (usize, usize), pos: usize, holder: Option<usize>, depth: u8) -> String {
        if self.decls() {
            return self.seen(&Seen::Value(span.0, span.1), pos, holder, depth);
        }
        if let Some(c) = self.calls.get(&span) {
            return c.as_ref().map_or("?".into(), |(i, _)| format!("@{i}"));
        }
        // 부름 결과의 필드(`a.b().c`) — 같은 자리에서 시작하는 가장 긴 부름과 그 뒤의 칸들
        if let Some(end) = self.starts.get(&span.0).and_then(|e| e.iter().copied().filter(|e| *e < span.1).max()) {
            let rest = self.src.get(end..span.1).unwrap_or("");
            return match (self.calls.get(&(span.0, end)).and_then(|c| c.as_ref()), path_of(rest)) {
                (Some((i, _)), Some(p)) => format!("@{i}{p}"),
                _ => "?".into(),
            };
        }
        let raw = self.src.get(span.0..span.1).unwrap_or("").trim();
        let sigil = &self.conf.var_sigil;
        if !sigil.is_empty() && !raw.starts_with(sigil.as_str()) {
            // 변수가 아니라 타입 이름 자리
            if self.conf.self_names.iter().any(|s| s == raw) {
                return self.own(raw, pos, holder);
            }
            return type_text(raw, self.conf).filter(|t| !t.ends_with('<')).map_or("?".into(), |t| format!("#{t}"));
        }
        let (first, rest) = match raw.find(|c: char| !(c.is_alphanumeric() || c == '_' || sigil.contains(c))) {
            Some(i) => raw.split_at(i),
            None => (raw, ""),
        };
        let first = super::bare_var(first, sigil);
        if first.is_empty() || first.starts_with(|c: char| c.is_ascii_digit()) {
            return "?".into();
        }
        let Some(p) = path_of(rest) else { return "?".into() };
        let base = if self.conf.self_names.iter().any(|s| s == first) { self.own(first, pos, holder) } else { self.name(first, pos, holder, depth) };
        if base == "?" { base } else { format!("{base}{p}") }
    }

    fn own(&self, word: &str, pos: usize, holder: Option<usize>) -> String {
        if self.blurred(pos, holder) {
            "?".into()
        } else if self.conf.prove.as_ref().is_some_and(|r| r.supers.iter().any(|s| s == word)) {
            "&&".into()
        } else {
            "&".into()
        }
    }

    /// 받는 쪽 없는 부름 — 이름이 값 이름이면 `?`, 받는 쪽이 바뀌었을 수 있으면 `~`
    pub(super) fn bare(&self, name: &str, pos: usize, holder: Option<usize>) -> Option<String> {
        if self.decls() {
            let local = self.at.get(name).is_some_and(|all| all.iter().any(|s| s.range.0 <= pos && pos < s.range.1 && s.from <= pos));
            return local.then(|| "?".into());
        }
        // `$` 를 붙이는 언어의 변수는 `$f()` 로 부르니 이름만 부른 것은 변수가 아니다
        if self.conf.var_sigil.is_empty() && self.look(name, pos, holder).is_some() {
            Some("?".into())
        } else {
            self.blurred(pos, holder).then(|| "~".into())
        }
    }

    /// 남의 파일에서 읽을 필드의 타입 글 — 적어 둔 타입이나 이름만 부른 만들기, 아니면 모름
    pub(super) fn member(&self, seen: &Seen, pos: usize, holder: Option<usize>) -> String {
        if self.decls() {
            return self.seen(seen, pos, holder, 0);
        }
        match seen {
            Seen::Type(t) => format!("={t}"),
            Seen::Value(a, b) => match self.calls.get(&(*a, *b)) {
                Some(Some((_, Some(t)))) => format!("!{t}"),
                _ => "?".into(),
            },
            Seen::Unknown | Seen::Each(..) => "?".into(),
        }
    }

    /// 이름의 뜻이 글자 자리로만 정해지는 언어(chain.rs)
    fn decls(&self) -> bool {
        self.conf.prove.as_ref().is_some_and(|r| r.types == "zig")
    }

    /// 정의의 반환형 글
    pub(super) fn ret(&self, ret: Option<&str>, range: (usize, usize)) -> Option<String> {
        if !self.decls() {
            return ret.map(String::from);
        }
        Some(self.seen(&Seen::Type(ret?.to_string()), range.1.saturating_sub(1), Some(range.0), 0)).filter(|t| t != "?")
    }

    /// 지역에서 본 것 하나를 칸 글로(chain.rs)
    fn seen(&self, seen: &Seen, pos: usize, holder: Option<usize>, depth: u8) -> String {
        let of = |a: usize, b: usize| self.src.get(a..b).and_then(chain::value).map_or("?".into(), |c| self.rooted(&c, a, holder, depth + 1));
        match seen {
            Seen::Type(t) => chain::written(t).map_or("?".into(), |c| self.rooted(&c, pos, holder, depth + 1)),
            Seen::Value(a, b) => of(*a, *b),
            Seen::Each(a, b) => match of(*a, *b) {
                t if t == "?" => t,
                t => format!("{t}/[]"),
            },
            Seen::Unknown => "?".into(),
        }
    }

    /// 뿌리가 지역 이름이면 그 이름을 정한 자리에서 본 것으로 바꿔 적는다. 모르면 `?`
    fn rooted(&self, c: &chain::Chain, pos: usize, holder: Option<usize>, depth: u8) -> String {
        if depth > 8 {
            return "?".into();
        }
        if !c.named() {
            // 이름 없는 묶음 안의 `@This()` 는 둘러싼 묶음이 아니다
            return if c.head == "@" && self.blurred(pos, holder) { "?".into() } else { c.text() };
        }
        let near = self.at.get(&c.head).and_then(|all| all.iter().filter(|s| s.range.0 <= pos && pos < s.range.1 && s.from <= pos).min_by_key(|s| (s.range.1 - s.range.0, usize::MAX - s.from)));
        // 함수 안에 적은 묶음(`const S = struct { … }`)은 정의다
        let near = near.filter(|s| !matches!(&s.seen, Seen::Value(a, b) if self.src.get(*a..*b).is_some_and(chain::container)));
        let Some(s) = near else { return c.text() };
        let root = self.seen(&s.seen, s.at, holder, depth);
        if root == "?" {
            return root;
        }
        chain::Chain { head: root, ops: c.ops.clone() }.text()
    }
}

/// `.a?.b!` → `/a/b`. 이름 칸만 있을 때
fn path_of(rest: &str) -> Option<String> {
    let mut out = String::new();
    let rest = rest.replace("?->", ".").replace("->", ".");
    let mut t = rest.trim().trim_start_matches(['?', '!']);
    while !t.is_empty() {
        t = t.strip_prefix('.')?.trim_start();
        let end = t.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(t.len());
        if end == 0 || t.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        out.push('/');
        out.push_str(&t[..end]);
        t = t[end..].trim_start().trim_start_matches(['?', '!']).trim_start();
    }
    Some(out)
}
