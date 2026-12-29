//! tags.scm 을 스스로 푸는 곳(lang.json `walk`) — 글은 tree-sitter 질의 그대로이고, 짓기와 맞추기만 우리가 한다.
//!
//! tree-sitter 는 질의를 지을 때 패턴마다 문법 표 전체를 살펴 큰 문법(Swift · PHP · C#)에서는 파일을 읽기도 전에 몇 초의 절반을 쓰고, 맞출 때는 노드마다
//! 열려 있는 상태를 모두 다시 본다. 우리 패턴은 얕고(자식 두세 겹) 뿌리의 종류가 정해져 있어, 나무를 한 번 납작하게 편 뒤 노드 종류로 패턴을 골라
//! 그 자리에서만 자식을 견주면 된다. 편 나무는 이름이 보이는 범위(extract/typed.rs)도 함께 쓴다.
//!
//! 아는 글: 노드 · `_` · `(_)` · 글자 노드 · 필드 · `!필드` · `[ … ]` · 자리 못 박기 `.` · 이름표 · 앞머리 `?` 하나 · 조건 `#eq?` `#match?` `#any-of?` 와 그 `not-`.
//! 모르는 글(되풀이 `*` `+` · 형제 묶음 · 상위 종류)은 오류다 — 그 언어는 `walk` 를 켜지 않는다. 맞추는 규칙은 query.c 를 따랐고,
//! 켠 언어의 매치가 tree-sitter 의 것과 같은지는 아래 시험이 fixture 로 견준다. 다른 곳은 하나 — 부모 노드가 같은 필드의 자식을 여럿 가지면(Scala 의
//! `extends A with B`) tree-sitter 는 첫째만 내기도 하는데 우리는 모두 낸다.

use regex::bytes::Regex;
use std::sync::OnceLock;
use tree_sitter::{Language, Node};

/// 납작하게 편 노드 하나. 부모가 먼저, 보이는 노드만
pub struct Flat<'t> {
    pub node: Node<'t>,
    pub kind: u16,
    field: u16,
    named: bool,
    /// 이 노드와 그 아래를 건너뛴 다음 자리
    pub end: u32,
}

/// 나무를 편다. late 가 참을 내면 그만두고 None
pub fn flatten<'t>(root: Node<'t>, mut late: impl FnMut() -> bool) -> Option<Vec<Flat<'t>>> {
    let mut out: Vec<Flat> = Vec::with_capacity(root.descendant_count());
    let mut open: Vec<usize> = Vec::new();
    let mut cur = root.walk();
    loop {
        let (node, at) = (cur.node(), out.len());
        out.push(Flat { node, kind: node.kind_id(), field: cur.field_id().map_or(0, |f| f.get()), named: node.is_named(), end: at as u32 + 1 });
        if at % 4096 == 4095 && late() {
            return None;
        }
        if cur.goto_first_child() {
            open.push(at);
            continue;
        }
        while !cur.goto_next_sibling() {
            let Some(up) = open.pop() else { return Some(out) };
            cur.goto_parent();
            out[up].end = out.len() as u32;
        }
    }
}

/// i 의 자식들의 자리
pub fn children<'a>(tree: &'a [Flat], i: usize) -> impl Iterator<Item = usize> + 'a {
    let end = tree[i].end as usize;
    // 맨 끝 노드의 끝은 나무의 길이다 — 그 자리는 들여다보지 않는다
    let within = move |c: usize| (c < end).then_some(c);
    std::iter::successors(within(i + 1), move |c| within(tree[*c].end as usize))
}

/// `(_)` · `_`
const NAMED: u16 = u16::MAX - 1;
const ANY: u16 = u16::MAX - 2;
/// 못 읽은 자리(ERROR)의 종류 번호 — `_` 도 이것은 잡지 않는다
const ERROR: u16 = u16::MAX;

/// 노드 하나와 견줄 것
#[derive(Clone, Debug)]
struct Step {
    kind: u16,
    /// 0 = 아무 필드나
    field: u16,
    /// 있으면 안 되는 필드
    without: Vec<u16>,
    caps: Vec<u8>,
    kids: Vec<Elem>,
}

/// 자식 자리 하나 — `[ … ]` 는 갈래 여럿
#[derive(Clone, Debug)]
struct Elem {
    alts: Vec<Step>,
    /// 앞에 `.` — 앞엣것 바로 뒤의 이름 있는 노드
    next: bool,
    /// 뒤에 `.` — 뒤에 이름 있는 형제가 없다
    last: bool,
    /// `?`
    skip: bool,
}

enum Test {
    Eq(u8, String),
    Same(u8, u8),
    AnyOf(u8, Vec<String>),
    Match(u8, usize),
}

struct Pattern {
    /// (조건, 참이어야 하는가)
    tests: Vec<(Test, bool)>,
    /// 같은 뿌리의 매치끼리 견주어 줄여야 한다 — `?` 가 있거나(이름표를 덜 단 것), 이름표 없는 자리가 있는 자리보다 앞이다(같은 것이 띄엄띄엄 또 나온다)
    prune: bool,
}

/// 지은 질의
pub struct Matcher {
    patterns: Vec<Pattern>,
    /// 뿌리 종류 → (패턴, 뿌리). 끝 칸은 아무 종류나
    roots: Vec<Vec<(u16, Step)>>,
    /// 조건의 정규식 — 같은 글은 하나로, 처음 쓸 때 짓는다(PHP 는 마흔 곳이 넘는데 저장소 하나가 쓰는 것은 몇 안 된다)
    regexes: Vec<(String, OnceLock<Option<Regex>>)>,
    pub names: Vec<String>,
}

/// 매치 하나 — 이름표는 Matches.caps 의 한 토막
struct Found {
    /// 마지막으로 맞춘 노드 · 뿌리 · 패턴 — tree-sitter 가 매치를 내는 차례와 거의 같다(품은 것과 안의 것이 뒤바뀌기도 한다)
    key: (u32, u32, u16),
    caps: (u32, u32),
}

/// 파일 하나의 매치들
#[derive(Default)]
pub struct Matches {
    found: Vec<Found>,
    /// (이름표, 편 나무의 자리)
    caps: Vec<(u8, u32)>,
}

impl Matches {
    /// 매치마다 (패턴, 이름표들)
    pub fn iter(&self) -> impl Iterator<Item = (usize, &[(u8, u32)])> {
        self.found.iter().map(|f| (usize::from(f.key.2), self.of(f)))
    }

    fn of(&self, f: &Found) -> &[(u8, u32)] {
        &self.caps[f.caps.0 as usize..f.caps.1 as usize]
    }
}

/// 자식들을 어디까지 견주었나
#[derive(Clone, Copy)]
struct Place<'p> {
    elems: &'p [Elem],
    /// 다음에 볼 자식의 자리와 자식들의 끝
    from: u32,
    end: u32,
    /// 건너뛴 `?` 바로 뒤 — 그 뒤의 `.` 은 뜻이 없다
    free: bool,
    up: Option<&'p Place<'p>>,
}

struct Run<'a, 't> {
    m: &'a Matcher,
    tree: &'a [Flat<'t>],
    src: &'a [u8],
    out: Matches,
    /// 지금까지 단 이름표
    caps: Vec<(u8, u32)>,
    pattern: u16,
    root: u32,
    last: u32,
    /// 이 뿌리 · 패턴의 첫 매치
    first: usize,
}

impl Matcher {
    pub fn new(lang: &Language, text: &str) -> Result<Matcher, String> {
        let mut p = Parse { lang, text, at: 0, m: Matcher { patterns: Vec::new(), roots: vec![Vec::new(); lang.node_kind_count() + 1], regexes: Vec::new(), names: Vec::new() }, tests: Vec::new() };
        p.space();
        while p.at < text.len() {
            let e = p.elem(false).map_err(|e| format!("{}줄: {e}", text[..p.at.min(text.len())].matches('\n').count() + 1))?;
            if e.skip {
                return Err("패턴 뿌리의 ?".into());
            }
            let n = u16::try_from(p.m.patterns.len()).map_err(|_| "패턴이 너무 많다")?;
            p.m.patterns.push(Pattern { tests: std::mem::take(&mut p.tests), prune: e.alts.iter().any(|s| skips(s) || blank_first(s)) });
            let any = p.m.roots.len() - 1;
            for s in e.alts {
                let slot = if usize::from(s.kind) < any { usize::from(s.kind) } else { any };
                p.m.roots[slot].push((n, s));
            }
        }
        Ok(p.m)
    }

    pub fn count(&self) -> usize {
        self.patterns.len()
    }

    /// 못 짓는 정규식이 있는가 — 쓸 때 짓기에 앞서 시험이 본다
    pub fn bad_regex(&self) -> Option<&str> {
        self.regexes.iter().find(|r| r.1.get_or_init(|| Regex::new(&r.0).ok()).is_none()).map(|r| r.0.as_str())
    }

    /// 편 나무에서 매치를 모두 찾아 맞추기가 끝난 차례로 준다. late 가 참을 내면 그만둔다
    pub fn run(&self, tree: &[Flat], src: &[u8], mut late: impl FnMut() -> bool) -> Matches {
        let mut r = Run { m: self, tree, src, out: Matches::default(), caps: Vec::new(), pattern: 0, root: 0, last: 0, first: 0 };
        let any = self.roots.len() - 1;
        for (i, f) in tree.iter().enumerate() {
            if i % 4096 == 4095 && late() {
                break;
            }
            let here = self.roots.get(usize::from(f.kind)).filter(|_| f.kind != ERROR);
            for (pattern, step) in here.into_iter().flatten().chain(&self.roots[any]) {
                (r.pattern, r.root, r.first) = (*pattern, i as u32, r.out.found.len());
                r.step(step, i as u32, &Place { elems: &[], from: 0, end: 0, free: false, up: None });
                if self.patterns[usize::from(*pattern)].prune {
                    r.prune();
                }
            }
        }
        let Matches { mut found, caps } = r.out;
        found.sort_by_key(|f| f.key);
        Matches { found, caps }
    }
}

fn skips(s: &Step) -> bool {
    s.kids.iter().any(|e| e.skip || e.alts.iter().any(skips))
}

fn named(s: &Step) -> bool {
    !s.caps.is_empty() || s.kids.iter().any(|e| e.alts.iter().any(named))
}

/// 이름표 없는 자식 자리 뒤에 이름표 있는 자리가 온다
fn blank_first(s: &Step) -> bool {
    let has = |e: &Elem| e.alts.iter().any(named);
    s.kids.iter().skip_while(|e| has(e)).any(has) || s.kids.iter().any(|e| e.alts.iter().any(blank_first))
}

impl Run<'_, '_> {
    /// 노드 i 가 s 에 맞으면 이름표를 달고 그 아래와 나머지(rest)를 마저 견준다
    fn step(&mut self, s: &Step, i: u32, rest: &Place) {
        let f = &self.tree[i as usize];
        let kind = match s.kind {
            NAMED => f.named && f.kind != ERROR,
            ANY => f.kind != ERROR,
            k => f.kind == k,
        };
        if !kind || (s.field != 0 && s.field != f.field) || (!s.kids.is_empty() && f.end == i + 1) || s.without.iter().any(|w| f.node.child_by_field_id(*w).is_some()) {
            return;
        }
        let (kept, last) = (self.caps.len(), self.last);
        self.caps.extend(s.caps.iter().map(|c| (*c, i)));
        self.last = i;
        if s.kids.is_empty() {
            self.rest(rest);
        } else {
            self.rest(&Place { elems: &s.kids, from: i + 1, end: f.end, free: false, up: Some(rest) });
        }
        self.caps.truncate(kept);
        self.last = last;
    }

    /// 남은 자식 자리를 차례로 견준다. 다 맞으면 매치 하나
    fn rest(&mut self, p: &Place) {
        let Some((e, more)) = p.elems.split_first() else {
            return match p.up {
                Some(up) => self.rest(up),
                None => self.emit(),
            };
        };
        let mut c = p.from;
        while c < p.end {
            let (named, end) = (self.tree[c as usize].named, self.tree[c as usize].end);
            if !e.last || !self.named_after(end, p.end) {
                for s in &e.alts {
                    self.step(s, c, &Place { elems: more, from: end, free: false, ..*p });
                }
            }
            if e.next && named && !p.free {
                break;
            }
            c = end;
        }
        if e.skip {
            self.rest(&Place { elems: more, free: true, ..*p });
        }
    }

    fn named_after(&self, from: u32, end: u32) -> bool {
        let mut c = from;
        while c < end {
            if self.tree[c as usize].named {
                return true;
            }
            c = self.tree[c as usize].end;
        }
        false
    }

    fn emit(&mut self) {
        // 이름표 없는 노드만 다른 매치는 하나로 — 바로 앞엣것하고만 견준다(같은 것은 잇달아 나온다)
        if self.out.found[self.first..].last().is_some_and(|f| self.out.of(f) == self.caps) || !self.passes() {
            return;
        }
        let from = self.out.caps.len() as u32;
        self.out.caps.extend_from_slice(&self.caps);
        self.out.found.push(Found { key: (self.last, self.root, self.pattern), caps: (from, self.out.caps.len() as u32) });
    }

    /// 같은 뿌리에서 다른 매치와 이름표가 같거나 그 일부뿐인 매치를 버린다(query.c 의 longest-match)
    fn prune(&mut self) {
        if self.out.found.len() < self.first + 2 {
            return;
        }
        let group = self.out.found.split_off(self.first);
        let within = |a: &Found, b: &Found| self.out.of(a).iter().all(|c| self.out.of(b).contains(c));
        let kept: Vec<bool> = group.iter().enumerate().map(|(i, a)| !group.iter().enumerate().any(|(j, b)| i != j && within(a, b) && (j < i || !within(b, a)))).collect();
        self.out.found.extend(group.into_iter().zip(kept).filter(|g| g.1).map(|g| g.0));
    }

    fn passes(&self) -> bool {
        self.m.patterns[usize::from(self.pattern)].tests.iter().all(|(t, want)| {
            let of = |c: u8| self.caps.iter().filter(move |x| x.0 == c).map(|x| &self.src[self.tree[x.1 as usize].node.byte_range()]);
            match t {
                Test::Eq(c, s) => of(*c).all(|t| (t == s.as_bytes()) == *want),
                Test::AnyOf(c, all) => of(*c).all(|t| all.iter().any(|s| t == s.as_bytes()) == *want),
                Test::Same(a, b) => of(*a).count() == of(*b).count() && of(*a).zip(of(*b)).all(|(x, y)| (x == y) == *want),
                Test::Match(c, r) => {
                    let (text, built) = &self.m.regexes[*r];
                    built.get_or_init(|| Regex::new(text).ok()).as_ref().is_some_and(|r| of(*c).all(|t| r.is_match(t) == *want))
                }
            }
        })
    }
}

/// 질의 글 읽기
struct Parse<'a> {
    lang: &'a Language,
    text: &'a str,
    at: usize,
    m: Matcher,
    /// 지금 읽는 패턴의 조건들
    tests: Vec<(Test, bool)>,
}

impl Parse<'_> {
    fn peek(&self) -> u8 {
        self.text.as_bytes().get(self.at).copied().unwrap_or(0)
    }

    /// 빈칸과 `;` 주석을 넘긴다
    fn space(&mut self) {
        loop {
            match self.peek() {
                b';' => self.at += self.text[self.at..].find('\n').unwrap_or(self.text.len() - self.at),
                c if c.is_ascii_whitespace() => self.at += 1,
                _ => return,
            }
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        let hit = self.peek() == c;
        if hit {
            self.at += 1;
            self.space();
        }
        hit
    }

    fn word(&mut self) -> &str {
        let from = self.at;
        while matches!(self.peek(), b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-' | b'.') {
            self.at += 1;
        }
        let to = self.at;
        self.space();
        &self.text[from..to]
    }

    fn string(&mut self) -> Result<String, String> {
        let mut out = String::new();
        let mut chars = self.text[self.at + 1..].char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    self.at += i + 2;
                    self.space();
                    return Ok(out);
                }
                '\\' => out.push(match chars.next().map(|x| x.1) {
                    Some('n') => '\n',
                    Some('r') => '\r',
                    Some('t') => '\t',
                    Some('0') => '\0',
                    Some(c) => c,
                    None => break,
                }),
                c => out.push(c),
            }
        }
        Err("닫히지 않은 글".into())
    }

    fn capture(&mut self) -> Result<u8, String> {
        self.at += 1;
        let name = self.word().to_string();
        let i = self.m.names.iter().position(|n| *n == name).unwrap_or_else(|| {
            self.m.names.push(name);
            self.m.names.len() - 1
        });
        u8::try_from(i).map_err(|_| "이름표가 너무 많다".into())
    }

    fn kind(&self, name: &str, named: bool) -> Result<u16, String> {
        match self.lang.id_for_node_kind(name, named) {
            0 => Err(format!("모르는 노드 {name}")),
            k if named && k != ERROR && self.lang.node_kind_is_supertype(k) => Err(format!("상위 종류 {name}")),
            k => Ok(k),
        }
    }

    fn field(&self, name: &str) -> Result<u16, String> {
        self.lang.field_id_for_name(name).map(|f| f.get()).ok_or_else(|| format!("모르는 필드 {name}"))
    }

    /// 자리 하나와 그 뒤의 이름표 · `?`
    fn elem(&mut self, next: bool) -> Result<Elem, String> {
        let mut alts = match self.peek() {
            b'[' => {
                self.eat(b'[');
                let mut all = Vec::new();
                while !self.eat(b']') {
                    let e = self.elem(false)?;
                    if e.skip {
                        return Err("갈래 안의 ?".into());
                    }
                    all.extend(e.alts);
                }
                all
            }
            b'(' => {
                self.eat(b'(');
                match self.peek() {
                    // 노드 하나와 조건들을 묶은 것
                    b'(' | b'[' | b'"' => {
                        let e = self.elem(false)?;
                        while self.peek() == b'(' && self.text[self.at + 1..].trim_start().starts_with('#') {
                            self.eat(b'(');
                            self.test()?;
                        }
                        if !self.eat(b')') || e.skip {
                            return Err("형제를 묶은 것".into());
                        }
                        e.alts
                    }
                    _ => vec![self.node()?],
                }
            }
            b'"' => {
                let s = self.string()?;
                vec![Step { kind: self.kind(&s, false)?, field: 0, without: Vec::new(), caps: Vec::new(), kids: Vec::new() }]
            }
            _ => {
                let w = self.word().to_string();
                if w == "_" {
                    vec![Step { kind: ANY, field: 0, without: Vec::new(), caps: Vec::new(), kids: Vec::new() }]
                } else if !w.is_empty() && self.eat(b':') {
                    let field = self.field(&w)?;
                    let mut e = self.elem(next)?;
                    e.alts.iter_mut().for_each(|s| s.field = field);
                    return Ok(e);
                } else {
                    return Err(format!("모르는 글 {w}{}", self.text[self.at..].chars().take(12).collect::<String>()));
                }
            }
        };
        let mut skip = false;
        loop {
            match self.peek() {
                b'@' => {
                    let c = self.capture()?;
                    // tree-sitter 는 노드 하나에 셋까지만 단다
                    alts.iter_mut().filter(|s| s.caps.len() < 3).for_each(|s| s.caps.push(c));
                }
                b'?' => {
                    self.eat(b'?');
                    skip = true;
                }
                b'*' | b'+' => return Err("되풀이(* +)".into()),
                _ => return Ok(Elem { alts, next, last: false, skip }),
            }
        }
    }

    /// `(` 뒤의 노드 — 닫는 괄호까지
    fn node(&mut self) -> Result<Step, String> {
        let name = self.word().to_string();
        let kind = match name.as_str() {
            "" | "MISSING" => return Err(format!("모르는 노드 {}", self.text[self.at..].chars().take(12).collect::<String>())),
            "_" => NAMED,
            n => self.kind(n, true)?,
        };
        let mut s = Step { kind, field: 0, without: Vec::new(), caps: Vec::new(), kids: Vec::new() };
        let mut next = false;
        loop {
            if self.eat(b'.') {
                next = true;
            } else if self.eat(b')') {
                if next {
                    let e = s.kids.last_mut().filter(|e| !e.skip).ok_or("자식 없는 .")?;
                    e.last = true;
                }
                return Ok(s);
            } else if self.eat(b'!') {
                let f = self.word().to_string();
                s.without.push(self.field(&f)?);
            } else if self.peek() == b'(' && self.text[self.at + 1..].trim_start().starts_with('#') {
                self.eat(b'(');
                self.test()?;
            } else {
                let e = self.elem(next)?;
                // `_ . (x)` 는 글자 노드까지 셈에 넣는 따로의 규칙이고, `. (x)?` 는 못 박은 자리를 옮긴다 — 쓰는 곳이 없어 두지 않는다
                if next && (e.skip || s.kids.last().is_some_and(|p| p.alts.iter().any(|a| a.kind == ANY))) {
                    return Err("못 다루는 .".into());
                }
                s.kids.push(e);
                next = false;
            }
        }
    }

    /// 조건 — `(` 뒤 `#` 부터 닫는 괄호까지
    fn test(&mut self) -> Result<(), String> {
        self.at += 1;
        let name = self.word().to_string();
        if !self.eat(b'?') {
            return Err(format!("모르는 조건 #{name}"));
        }
        if self.peek() != b'@' {
            return Err(format!("#{name}? 의 첫 자리는 이름표다"));
        }
        let cap = self.capture()?;
        let (want, base) = name.strip_prefix("not-").map_or((true, name.as_str()), |b| (false, b));
        let test = match base {
            "eq" if self.peek() == b'@' => Test::Same(cap, self.capture()?),
            "eq" => Test::Eq(cap, self.string()?),
            "match" => {
                let r = self.string()?;
                let i = self.m.regexes.iter().position(|x| x.0 == r).unwrap_or_else(|| {
                    self.m.regexes.push((r, OnceLock::new()));
                    self.m.regexes.len() - 1
                });
                Test::Match(cap, i)
            }
            "any-of" => {
                let mut all = Vec::new();
                while self.peek() == b'"' {
                    all.push(self.string()?);
                }
                Test::AnyOf(cap, all)
            }
            _ => return Err(format!("모르는 조건 #{name}?")),
        };
        self.tests.push((test, want));
        if self.eat(b')') { Ok(()) } else { Err(format!("#{name}? 가 안 닫혔다")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{self, pick, Engine};
    use std::collections::BTreeSet;
    use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

    /// (패턴, [(이름표, 노드 자리)])
    type Match = (usize, Vec<(String, usize, usize)>);
    /// 차례는 보지 않는다
    type Seen = BTreeSet<Match>;

    fn both(lang: &Language, q: &Query, m: &Matcher, src: &str) -> (Seen, Seen) {
        let (ours, theirs) = lists(lang, q, m, src);
        (ours.into_iter().collect(), theirs.into_iter().collect())
    }

    fn lists(lang: &Language, q: &Query, m: &Matcher, src: &str) -> (Vec<Match>, Vec<Match>) {
        let mut p = Parser::new();
        p.set_language(lang).unwrap();
        let tree = p.parse(src, None).unwrap();
        let at = |name: &str, n: Node| (name.to_string(), n.start_byte(), n.end_byte());
        let flat = flatten(tree.root_node(), || false).unwrap();
        let ours = m.run(&flat, src.as_bytes(), || false).iter().map(|(p, c)| (p, c.iter().map(|c| at(&m.names[usize::from(c.0)], flat[c.1 as usize].node)).collect())).collect();
        let mut cursor = QueryCursor::new();
        let mut ms = cursor.matches(q, tree.root_node(), src.as_bytes());
        let mut theirs = Vec::new();
        while let Some(x) = ms.next() {
            theirs.push((x.pattern_index, x.captures.iter().map(|c| at(q.capture_names()[c.index as usize], c.node)).collect()));
        }
        (ours, theirs)
    }

    /// walk 를 켠 언어는 fixture 의 모든 파일에서 tree-sitter 와 같은 매치를 낸다
    #[test]
    fn walked_languages_match_what_tree_sitter_matches() {
        let specs = spec::load(None).unwrap();
        let check = &|s: &spec::Spec| {
            let Engine::Own(m) = &s.compiled(&specs).unwrap().engine else { panic!("{}", s.id) };
            assert_eq!(m.bad_regex(), None, "{}", s.id);
            let lang = s.language.as_ref().unwrap();
            // tree-sitter 의 질의 짓기가 느리다(Swift 는 최적화 없이 1분이 넘는다) — 언어마다 한 번만
            let q = Query::new(lang, &s.tags).unwrap();
            let mut n = 0;
            for (path, src) in crate::fixture::parse(&s.fixture).0 {
                if pick(&specs, &path, &src).is_some_and(|i| specs[i].id == s.id) {
                    let (mut ours, theirs) = both(lang, &q, m, &src);
                    // Scala `extends A with B with C` 의 부모는 모두 같은 필드의 형제인데 tree-sitter 는 첫째만 낸다 — 나머지를 내는 우리가 맞다
                    ours.retain(|x| s.id != "scala" || theirs.contains(x) || !x.1.iter().any(|c| c.0 == "base"));
                    assert_eq!(ours.difference(&theirs).collect::<Vec<_>>(), Vec::<&_>::new(), "{path}: 우리만 낸 것");
                    assert_eq!(theirs.difference(&ours).collect::<Vec<_>>(), Vec::<&_>::new(), "{path}: 우리가 못 낸 것");
                    n += ours.len();
                }
            }
            assert!(n > 50, "{}: 매치 {n}개로는 견준 것이 아니다", s.id);
        };
        std::thread::scope(|t| {
            let all: Vec<_> = specs.iter().filter(|s| s.conf.walk).map(|s| t.spawn(move || check(s))).collect();
            assert!(!all.is_empty());
            all.into_iter().for_each(|h| h.join().unwrap());
        });
    }

    /// 진짜 파일들로 매치를 하나하나 견준다. 내는 차례는 다를 수 있어(품은 것과 안의 것, 한 노드에서 끝난 두 패턴) 세기만 한다 — 쓰는 쪽은 자리로 다시 세운다.
    /// 새 언어에 walk 를 켜거나 matcher 를 고쳤을 때 손으로 돌린다:
    /// `CODE_LANES_MATCH_FILES=<파일 이름이 한 줄에 하나> cargo test --release … -- --ignored real_files`
    #[test]
    #[ignore = "견줄 파일 목록이 있어야 한다"]
    fn real_files_match_what_tree_sitter_matches() {
        let list = std::fs::read_to_string(std::env::var("CODE_LANES_MATCH_FILES").unwrap()).unwrap();
        let specs = spec::load(None).unwrap();
        let check = &|s: &spec::Spec| {
            let Engine::Own(m) = &s.compiled(&specs).unwrap().engine else { panic!("{}", s.id) };
            let lang = s.language.as_ref().unwrap();
            let q = Query::new(lang, &s.tags).unwrap();
            let (mut files, mut broken, mut n, mut more, mut moved, mut bad) = (0, 0, 0, 0, 0, 0);
            for path in list.lines() {
                let Ok(src) = std::fs::read_to_string(path) else { continue };
                if src.len() > 300_000 || pick(&specs, path, &src).is_none_or(|i| specs[i].id != s.id) {
                    continue;
                }
                let (mut ours, mut theirs) = lists(lang, &q, m, &src);
                if s.id == "scala" {
                    // 같은 필드의 형제(`with` 뒤의 부모 · `implicit x =>`)는 우리만 낸다(머리말) — 덜 내는 것은 없어야 한다
                    let known: Seen = theirs.iter().cloned().collect();
                    let before = ours.len();
                    ours.retain(|x| known.contains(x));
                    more += before - ours.len();
                }
                (files, n) = (files + 1, n + theirs.len());
                let mut p = Parser::new();
                p.set_language(lang).unwrap();
                broken += usize::from(p.parse(&src, None).unwrap().root_node().has_error());
                let same_order = ours == theirs;
                ours.sort();
                theirs.sort();
                if ours != theirs {
                    bad += 1;
                    let i = ours.iter().zip(&theirs).take_while(|(a, b)| a == b).count();
                    println!("{path}: 우리 {} · tree-sitter {} · 첫 다른 곳 {i}: {:?} / {:?}", ours.len(), theirs.len(), ours.get(i), theirs.get(i));
                } else {
                    moved += usize::from(!same_order);
                }
            }
            println!("{}: 파일 {files}(못 읽은 자리가 있는 것 {broken}) · 매치 {n} · 우리만 낸 것 {more} · 차례만 다른 파일 {moved} · 다른 파일 {bad}", s.id);
            bad
        };
        let bad: usize = std::thread::scope(|t| {
            let all: Vec<_> = specs.iter().filter(|s| s.conf.walk).map(|s| t.spawn(move || check(s))).collect();
            all.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!(bad, 0);
    }

    /// Scala 의 부모는 `with` 뒤의 것까지 적은 차례대로 모두 낸다 — tree-sitter 는 여기서 둘째부터 빠뜨린다
    #[test]
    fn scala_gives_every_parent() {
        let specs = spec::load(None).unwrap();
        let scala = specs.iter().find(|s| s.id == "scala").unwrap();
        let Engine::Own(m) = &scala.compiled(&specs).unwrap().engine else { panic!("walk 가 꺼졌다") };
        let src = "class D(n: Int) extends A(n) with B[Int] with C { def f = 1 }\ntrait T extends A with B\nobject O extends C\n";
        let mut p = Parser::new();
        p.set_language(scala.language.as_ref().unwrap()).unwrap();
        let tree = p.parse(src, None).unwrap();
        let flat = flatten(tree.root_node(), || false).unwrap();
        let mut seen: Vec<(String, String)> = Vec::new();
        for (_, caps) in m.run(&flat, src.as_bytes(), || false).iter() {
            let of = |name: &str| caps.iter().find(|c| m.names[usize::from(c.0)] == name).map(|c| &src[flat[c.1 as usize].node.byte_range()]);
            if let (Some(n), Some(b)) = (of("name"), of("base")) {
                seen.push((n.into(), b.into()));
            }
        }
        let want = [("D", "A"), ("D", "B"), ("D", "C"), ("T", "A"), ("T", "B"), ("O", "C")];
        assert_eq!(seen.iter().map(|x| (x.0.as_str(), x.1.as_str())).collect::<Vec<_>>(), want);
    }

    /// 나무의 맨 끝에 있는 노드까지 자식이 문법의 것과 같다 — 파일이 `if … { }` 로 끝나면 그 노드가 맨 끝이다
    #[test]
    fn children_of_the_last_node_stop_at_the_end() {
        let specs = spec::load(None).unwrap();
        let swift = specs.iter().find(|s| s.id == "swift").and_then(|s| s.language.clone()).unwrap();
        let mut p = Parser::new();
        p.set_language(&swift).unwrap();
        let tree = p.parse("let a = 1\nif a > 0 { print(a) }", None).unwrap();
        let flat = flatten(tree.root_node(), || false).unwrap();
        for (i, f) in flat.iter().enumerate() {
            let mut c = f.node.walk();
            assert_eq!(children(&flat, i).map(|k| flat[k].node).collect::<Vec<_>>(), f.node.children(&mut c).collect::<Vec<_>>());
        }
    }

    #[test]
    fn text_it_cannot_follow_is_an_error() {
        let specs = spec::load(None).unwrap();
        let java = specs.iter().find(|s| s.id == "java").and_then(|s| s.language.clone()).unwrap();
        for bad in ["(identifier)+ @x", "((identifier) (identifier)) @x", "(expression) @x", "(nothing_like_this) @x", "(class_declaration nope: (_)) @x", "((identifier) @x (#lua-match? @x \"a\"))", "(identifier", "(class_body . _ . (_)) @x", "(_ .) @x"] {
            assert!(Matcher::new(&java, bad).is_err(), "{bad}");
        }
        let ok = "; 주석\n(class_declaration name: (identifier) @n !permits body: (class_body . (_)? @f (method_declaration) @m .)) @c\n[(identifier) \"class\"] @k";
        assert_eq!(Matcher::new(&java, ok).map(|m| m.count()).map_err(|e| e.to_string()).unwrap_or(0), 0, "못 박은 ? 는 아직 모른다");
        assert_eq!(Matcher::new(&java, &ok.replace(". (_)?", "(_)?")).unwrap().count(), 2);
    }

    #[test]
    fn anchors_fields_and_optional_children_follow_tree_sitter() {
        let specs = spec::load(None).unwrap();
        let java = specs.iter().find(|s| s.id == "java").and_then(|s| s.language.clone()).unwrap();
        let src = "class A { int a; /* c */ void f(int x, String y) { g(x, /* c */ y); h(x, y); this.k(1, 2, 3); }\n @Override void z() {} static class B extends A implements C, D { } }";
        for tags in [
            "(argument_list . (_) @first)",
            "(argument_list (_) @last .)",
            "(argument_list (identifier) @a . (identifier) @b)",
            "(argument_list (_) @a (_) @b)",
            "(method_declaration (modifiers)? @m name: (identifier) @n) @d",
            "(class_declaration \"class\" name: (_) @n !superclass) @c",
            "(class_body (field_declaration) (method_declaration name: (identifier) @n) @m) @b",
            "(method_invocation !object name: [(identifier) @n] arguments: (argument_list \"(\" . (_) @one)) @c",
            "(_ name: (identifier) @n) @any",
            "((identifier) @x (#any-of? @x \"x\" \"y\"))\n((identifier) @x (#not-match? @x \"^[a-z]\"))\n((formal_parameter type: (_) @t name: (_) @n) @p (#not-eq? @t \"int\"))",
        ] {
            let (ours, theirs) = both(&java, &Query::new(&java, tags).unwrap(), &Matcher::new(&java, tags).unwrap(), src);
            assert!(!theirs.is_empty(), "{tags}");
            assert_eq!(ours, theirs, "{tags}");
        }
    }
}
