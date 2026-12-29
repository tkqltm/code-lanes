//! Nim 의 정의와 가져오기 — 이 문법(tree-sitter-nim 0.1)은 import · export · type · template · 내보내기 표시(*)를 몰라 낱말 조각으로 쪼갠다.
//! 문장의 첫 낱말과 들여쓰기만 보면 둘 다 바로 읽히니, 질의로 조각을 줍지 않고 여기서 글로 읽는다. 부름 자리는 문법이 찾은 것을 쓴다.

use super::values::Written;
use crate::spec::Kind;

/// 정의 하나(proc · template · type 마디의 타입)
#[derive(Debug, PartialEq)]
pub struct Unit {
    pub kind: Kind,
    /// 이름 글의 범위(백틱은 뺀다)
    pub name: (usize, usize),
    /// 이름 뒤에 `*` 가 있다 — 없으면 이 파일(과 include 로 끼워 넣은 파일)에서만 보인다
    pub public: bool,
    pub range: (usize, usize),
}

/// 가져오기 하나 — `import a, b/[c, d]` 는 셋이다
#[derive(Debug, Default, PartialEq)]
pub struct Module {
    /// 경로 첫 낱말의 자리
    pub at: usize,
    pub path: String,
    pub alias: Option<String>,
    /// `from x import a, b as c` 의 a, c. include 는 `*`
    pub items: Vec<String>,
    /// (쓴 이름, 진짜 이름)
    pub renamed: Vec<(String, String)>,
    /// 이 파일이 다시 내보낸다(`export a`)
    pub export: bool,
}

/// 낱말로 된 연산자
const OPERATORS: [&str; 14] = ["and", "or", "not", "xor", "shl", "shr", "div", "mod", "in", "notin", "is", "isnot", "of", "as"];

#[derive(Default)]
pub struct Shape {
    /// 글 차례
    pub units: Vec<Unit>,
    pub modules: Vec<Module>,
    /// 찾기에만 나열하는 이름(const · let · var 마디의 것 · enum 의 원소 · 형 별칭)
    pub listed: Vec<Written>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tok {
    Word,
    /// `이름` — 범위는 백틱 안
    Quoted,
    Text,
    Sign(u8),
}

#[derive(Clone, Copy, Debug)]
struct Token {
    tok: Tok,
    at: (usize, usize),
    /// 줄의 첫 낱말이면 들여쓴 칸 수
    first: Option<usize>,
}

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

/// 주석을 뺀 낱말들
fn tokens(src: &str) -> Vec<Token> {
    let b = src.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 4);
    let (mut i, mut line, mut fresh) = (0, 0, true);
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            (line, fresh) = (i + 1, true);
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c == b'#' {
            let from = i;
            i = comment(b, i);
            // 여러 줄 주석 뒤에 온 것은 새 줄이다
            if let Some(n) = b[from..i].iter().rposition(|&x| x == b'\n') {
                (line, fresh) = (from + n + 1, true);
            }
            continue;
        }
        let first = fresh.then_some(i - line);
        fresh = false;
        let (tok, s, e, next) = match c {
            b'"' => {
                let e = text(b, i, false);
                (Tok::Text, i, e, e)
            }
            b'\'' => {
                // 'a' · '\n' · '\x41' — 숫자 뒤 묶음(1'u8)은 낱말로 읽는다
                let mut e = i + 1;
                while e < b.len() && b[e] != b'\'' && b[e] != b'\n' {
                    e += if b[e] == b'\\' { 2 } else { 1 };
                }
                let e = (e + 1).min(b.len());
                (Tok::Text, i, e, e)
            }
            b'`' => {
                let e = b[i + 1..].iter().position(|&x| x == b'`' || x == b'\n').map_or(b.len(), |n| i + 1 + n);
                (Tok::Quoted, i + 1, e, (e + 1).min(b.len()))
            }
            _ if word(c) => {
                let mut e = i;
                while e < b.len() && (word(b[e]) || (b[e] == b'\'' && c.is_ascii_digit())) {
                    e += 1;
                }
                // 낱말에 붙은 글(fmt"…" · r"…")은 날글이다
                if b.get(e) == Some(&b'"') {
                    let end = text(b, e, true);
                    (Tok::Text, i, end, end)
                } else {
                    (Tok::Word, i, e, e)
                }
            }
            _ => (Tok::Sign(c), i, i + 1, i + 1),
        };
        if let Some(n) = b[i..next].iter().rposition(|&x| x == b'\n') {
            line = i + n + 1;
        }
        out.push(Token { tok, at: (s, e), first });
        i = next;
    }
    out
}

/// i 의 `#` 이 여는 주석의 끝 — `#[ … ]#` 은 겹친다
fn comment(b: &[u8], i: usize) -> usize {
    let open = if b[i..].starts_with(b"##[") { 3 } else { 2 };
    if !b[i..].starts_with(b"#[") && open == 2 {
        return b[i..].iter().position(|&c| c == b'\n').map_or(b.len(), |n| i + n);
    }
    let (mut at, mut depth) = (i + open, 1);
    while at < b.len() && depth > 0 {
        if b[at..].starts_with(b"#[") {
            (at, depth) = (at + 2, depth + 1);
        } else if b[at..].starts_with(b"]#") {
            (at, depth) = (at + 2, depth - 1);
        } else {
            at += 1;
        }
    }
    at
}

/// i 의 `"` 가 여는 글의 끝. raw = `\` 가 글자 그대로다
fn text(b: &[u8], i: usize, raw: bool) -> usize {
    if b[i..].starts_with(b"\"\"\"") {
        let mut e = i + 3;
        while e < b.len() && !b[e..].starts_with(b"\"\"\"") {
            e += 1;
        }
        e = (e + 3).min(b.len());
        // 끝 따옴표가 더 붙으면(`""""`) 글에 든 것이다
        while b.get(e) == Some(&b'"') {
            e += 1;
        }
        return e;
    }
    let mut e = i + 1;
    while e < b.len() && b[e] != b'\n' {
        match b[e] {
            b'"' if raw && b.get(e + 1) == Some(&b'"') => e += 2,
            b'"' => return e + 1,
            b'\\' if !raw => e += 2,
            _ => e += 1,
        }
    }
    e.min(b.len())
}

pub fn shape(src: &str) -> Shape {
    let toks = tokens(src);
    let r = Reader { src, toks };
    let mut out = r.units();
    out.modules = r.modules();
    out
}

/// 이름 자리 at 의 글이 부름 꼴인가 — `f(x)` · `f[T](x)` · `(ref Foo)(x: 1)`. 문법은 줄을 바꾼 괄호와 `Foo]()` 의 Foo 도 부름으로 읽는다.
/// `x.f.g(…)` 의 f 는 괄호 없이 부른 것일 수 있어 둔다(받는 쪽이 있어 짐작이 된다)
pub fn is_call(src: &str, at: (usize, usize)) -> bool {
    let b = src.as_bytes();
    let blank = |mut i: usize| {
        while matches!(b.get(i), Some(b' ' | b'\t')) {
            i += 1;
        }
        i
    };
    let mut i = blank(at.1 + usize::from(b.get(at.1) == Some(&b'`')));
    if b.get(i) == Some(&b'[') {
        let mut depth = 0;
        while i < b.len() {
            depth += i32::from(b[i] == b'[') - i32::from(b[i] == b']');
            i += 1;
            if depth == 0 {
                break;
            }
        }
        i = blank(i);
    } else if b.get(i) == Some(&b')') && ["ref", "ptr"].iter().any(|w| src[..at.0].trim_end().ends_with(w)) {
        i += 1;
    }
    b.get(i) == Some(&b'(') || (b.get(i) == Some(&b'.') && receiver(src, at.0).is_some())
}

/// 이름 자리 at 앞의 받는 쪽 — `x.f` 의 x(이름 하나가 아니면 빈 글). `0..f(x)` 는 받는 쪽이 아니다
pub fn receiver(src: &str, at: usize) -> Option<&str> {
    let before = src[..at].trim_end_matches([' ', '\t']).strip_suffix('.').filter(|s| !s.ends_with('.'))?;
    let from = before.bytes().rposition(|c| !word(c)).map_or(0, |i| i + 1);
    Some(if before[..from].ends_with('.') { "" } else { &before[from..] })
}

struct Reader<'s> {
    src: &'s str,
    toks: Vec<Token>,
}

impl Reader<'_> {
    fn is(&self, i: usize, w: &str) -> bool {
        self.toks.get(i).is_some_and(|t| t.tok == Tok::Word && &self.src[t.at.0..t.at.1] == w)
    }

    fn sign(&self, i: usize, c: u8) -> bool {
        self.toks.get(i).is_some_and(|t| t.tok == Tok::Sign(c))
    }

    fn text(&self, i: usize) -> &str {
        let (s, e) = self.toks[i].at;
        &self.src[s..e]
    }

    /// i 의 여는 괄호의 짝 다음 자리
    fn past(&self, i: usize) -> usize {
        let mut depth = 0;
        for (k, t) in self.toks.iter().enumerate().skip(i) {
            match t.tok {
                Tok::Sign(b'(' | b'[' | b'{') => depth += 1,
                Tok::Sign(b')' | b']' | b'}') if depth <= 1 => return k + 1,
                Tok::Sign(b')' | b']' | b'}') => depth -= 1,
                _ => {}
            }
        }
        self.toks.len()
    }

    /// 문장 첫머리인가 — 줄 처음이거나 `when x: import a` 의 `:` 뒤
    fn head(&self, i: usize) -> bool {
        self.toks[i].first.is_some() || (i > 0 && matches!(self.toks[i - 1].tok, Tok::Sign(b':' | b';')))
    }

    fn units(&self) -> Shape {
        let mut out = Shape::default();
        // 아직 닫히지 않은 정의: (들여쓴 칸, units 안 자리). 덜 들여쓴 줄이 오면 닫는다
        let mut open: Vec<(usize, usize)> = Vec::new();
        let mut depth = 0usize;
        // type 마디의 들여쓴 칸
        let mut types: Option<usize> = None;
        // const · let · var 마디의 (들여쓴 칸, 이름들이 선 칸)과 아직 닫히지 않은 이름들: (들여쓴 칸, listed 안 첫 자리)
        let mut section: Option<(usize, Option<usize>)> = None;
        let mut names: Option<(usize, usize)> = None;
        // 지금 줄을 담은 줄들의 (들여쓴 칸, when 의 가지인가) — 값은 맨 왼쪽이나 when 안에 적혀야 파일의 것이다(`test "…":` 안의 let 은 지역 값)
        let mut above: Vec<(usize, bool)> = Vec::new();
        let mut last = 0;
        for (i, t) in self.toks.iter().enumerate() {
            let w = if t.tok == Tok::Word { self.text(i) } else { "" };
            let kind = match w {
                "proc" | "func" | "method" | "iterator" | "converter" => Some(Kind::Function),
                "template" | "macro" => Some(Kind::Macro),
                _ => None,
            };
            if let Some(col) = t.first {
                // 괄호가 어긋난 파일에서도 맨 왼쪽의 정의 · 마디는 새 문장이다
                if col == 0 && (kind.is_some() || matches!(w, "type" | "import" | "from" | "const" | "let" | "var" | "when")) {
                    depth = 0;
                }
                if depth == 0 {
                    while let Some((_, u)) = open.pop_if(|o| col <= o.0) {
                        out.units[u].range.1 = last;
                    }
                    if types.is_some_and(|c| col <= c) {
                        types = None;
                    }
                    if section.is_some_and(|s| col <= s.0) {
                        section = None;
                    }
                    if let Some((_, from)) = names.take_if(|n| col <= n.0) {
                        out.listed[from..].iter_mut().for_each(|v| v.2 .1 = last);
                    }
                }
            }
            if let (Some(col), 0) = (t.first, depth) {
                let mut before = false;
                while let Some((_, when)) = above.pop_if(|a| col <= a.0) {
                    before = when;
                }
                let file = above.iter().all(|a| a.1);
                above.push((col, w == "when" || (matches!(w, "else" | "elif") && before)));
                let own = if matches!(w, "const" | "let" | "var") && file {
                    // 한 줄에 적은 것이면 아래로 이어지는 줄은 그 값이다
                    let inline = self.toks.get(i + 1).is_some_and(|n| n.first.is_none());
                    section = Some((col, inline.then_some(col)));
                    inline.then_some(i + 1)
                } else if let Some((_, at)) = &mut section {
                    (*at.get_or_insert(col) == col).then_some(i)
                } else {
                    None
                };
                if let Some(i) = own {
                    let from = out.listed.len();
                    self.values(i, &mut out.listed);
                    // `a, b = f()` 의 이름들은 서로 품지 않게 이름 자리만 갖는다
                    names = (out.listed.len() == from + 1).then_some((col, from));
                }
            }
            let mut found = None;
            if let (Some(kind), true) = (kind, self.head(i)) {
                found = self.name(i + 1).map(|(n, public)| (kind, n, public));
            } else if w == "type" && t.first.is_some() && depth == 0 {
                types = t.first;
                // `type Foo = object` 를 한 줄에 적은 것
                found = self.typed(i + 1).filter(|_| self.toks[i + 1].first.is_none());
            } else if types.is_some() && t.first.is_some() && depth == 0 {
                found = self.typed(i);
                // 타입의 몸 안에 적힌 `player = "x"` 는 enum 의 원소다
                let inner = open.last().is_some_and(|o| Some(o.0) > types && t.first > Some(o.0));
                if let (None, Some(name), false) = (found, self.alias(i), inner) {
                    out.listed.push((Kind::Alias, name, name));
                }
            }
            if let Some((Kind::Class, name, _)) = found {
                self.members(name, &mut out.listed);
            }
            if let Some((kind, name, public)) = found {
                let col = t.first.unwrap_or_else(|| self.toks[..i].iter().rev().find_map(|t| t.first).unwrap_or(0));
                open.push((col, out.units.len()));
                out.units.push(Unit { kind, name, public, range: (t.at.0, t.at.1) });
            }
            match t.tok {
                Tok::Sign(b'(' | b'[' | b'{') => depth += 1,
                Tok::Sign(b')' | b']' | b'}') => depth = depth.saturating_sub(1),
                _ => {}
            }
            last = t.at.1;
        }
        for (_, u) in open {
            out.units[u].range.1 = last;
        }
        if let Some((_, from)) = names {
            out.listed[from..].iter_mut().for_each(|v| v.2 .1 = last);
        }
        out
    }

    /// `a*, b: int = 1` · `(a, b) = f()` 의 이름들. 값이 이름 없는 proc 이면 함수다
    fn values(&self, mut i: usize, out: &mut Vec<Written>) {
        let from = out.len();
        i += usize::from(self.sign(i, b'('));
        while let Some((name, public)) = self.name(i) {
            out.push((Kind::Value, name, name));
            i += 1 + usize::from(public);
            while self.sign(i, b'{') {
                i = self.past(i);
            }
            if !self.sign(i, b',') {
                break;
            }
            i += 1;
        }
        if out.len() == from + 1 && self.sign(i, b'=') && ["proc", "func", "iterator"].iter().any(|w| self.is(i + 1, w)) {
            out[from].0 = Kind::Held;
        }
    }

    /// i 가 `Name* [T] = 다른 형` 의 이름인가 — object · enum 따위 몸이 있는 것은 typed 가 읽는다
    fn alias(&self, i: usize) -> Option<(usize, usize)> {
        let (name, public) = self.name(i)?;
        let mut at = i + 1 + usize::from(public);
        while self.sign(at, b'[') || self.sign(at, b'{') {
            at = self.past(at);
        }
        self.sign(at, b'=').then_some(name)
    }

    /// 이름이 name 인 타입이 enum 이면 그 원소들 — 줄이나 쉼표마다 하나, 값(`a = "x"`)은 건너뛴다
    fn members(&self, name: (usize, usize), out: &mut Vec<Written>) {
        let Ok(at) = self.toks.binary_search_by_key(&name.0, |t| t.at.0) else { return };
        let col = self.toks[..=at].iter().rev().find_map(|t| t.first).unwrap_or(0);
        let Some(mut i) = (at..self.toks.len()).find(|&i| self.sign(i, b'=')).map(|i| i + 1).filter(|&i| self.is(i, "enum")) else { return };
        i += 1;
        let mut fresh = true;
        while let Some(t) = self.toks.get(i).filter(|t| t.first.is_none_or(|c| c > col)) {
            if fresh || t.first.is_some() {
                if let Some((n, _)) = self.name(i) {
                    out.push((Kind::Value, n, n));
                }
            }
            fresh = t.tok == Tok::Sign(b',');
            i = if matches!(t.tok, Tok::Sign(b'(' | b'[' | b'{')) { self.past(i) } else { i + 1 };
        }
    }

    /// i 가 정의 이름이면 그 범위와 `*` 가 붙었는가. 연산자(`==` · `not`)는 이름으로 부르지 않으니 뺀다 — `not(x)` 는 거의 언제나 내장 not 이다
    fn name(&self, i: usize) -> Option<((usize, usize), bool)> {
        let t = self.toks.get(i)?;
        let named = match t.tok {
            Tok::Word => !self.src.as_bytes()[t.at.0].is_ascii_digit(),
            Tok::Quoted => t.at.0 < t.at.1 && self.src.as_bytes()[t.at.0..t.at.1].iter().all(|&c| word(c)) && !OPERATORS.contains(&self.text(i)),
            _ => false,
        };
        named.then_some((t.at, self.sign(i + 1, b'*')))
    }

    /// i 가 고르거나 내보내는 이름 하나인가 — `` `$` `` 같은 연산자도 목록의 한 칸이다
    fn item(&self, i: usize) -> bool {
        self.toks.get(i).is_some_and(|t| t.tok == Tok::Quoted) || self.name(i).is_some()
    }

    /// i 가 `Foo* [T] {.pure.} = object` 의 Foo 인가
    fn typed(&self, i: usize) -> Option<(Kind, (usize, usize), bool)> {
        let (name, public) = self.name(i)?;
        let mut at = i + 1 + usize::from(public);
        while self.sign(at, b'[') || self.sign(at, b'{') {
            at = self.past(at);
        }
        let body = self.sign(at, b'=') && ["object", "ref", "ptr", "enum", "tuple", "distinct", "concept"].iter().any(|w| self.is(at + 1, w));
        body.then_some((Kind::Class, name, public))
    }

    fn modules(&self) -> Vec<Module> {
        let mut out: Vec<Module> = Vec::new();
        let mut exports: Vec<&str> = Vec::new();
        let mut i = 0;
        while i < self.toks.len() {
            let t = self.toks[i];
            if t.tok != Tok::Word || !self.head(i) {
                i += 1;
                continue;
            }
            match self.text(i) {
                "import" => i = self.list(i + 1, false, &mut out),
                "include" => i = self.list(i + 1, true, &mut out),
                "from" => {
                    let mut found = Vec::new();
                    i = self.path(i + 1, "", &mut found);
                    if let ([m], true) = (&mut found[..], self.is(i, "import")) {
                        i += 1;
                        while self.item(i) {
                            let real = self.text(i);
                            i += 1;
                            let mut used = real;
                            if self.is(i, "as") && self.item(i + 1) {
                                used = self.text(i + 1);
                                m.renamed.push((used.to_string(), real.to_string()));
                                i += 2;
                            }
                            if real != "nil" && self.name(i - 1).is_some() {
                                m.items.push(used.to_string());
                            }
                            if !self.sign(i, b',') {
                                break;
                            }
                            i += 1;
                        }
                        // 고른 이름이 없으면(`from a import nil`) 모듈 이름으로만 쓴다
                        if m.items.is_empty() && m.alias.is_none() {
                            m.alias = Some(tail(&m.path).to_string());
                        }
                        out.append(&mut found);
                    }
                }
                "export" => {
                    i += 1;
                    while self.item(i) {
                        // `export a.b` 는 a 의 b 하나다
                        let whole = !self.sign(i + 1, b'.');
                        if whole {
                            exports.push(self.text(i));
                        }
                        i += if whole { 1 } else { 3 };
                        if !self.sign(i, b',') {
                            break;
                        }
                        i += 1;
                    }
                }
                _ => i += 1,
            }
        }
        for m in &mut out {
            m.export = exports.iter().any(|e| m.alias.as_deref().unwrap_or(tail(&m.path)) == *e || m.items.iter().any(|x| x == e));
        }
        out
    }

    /// `a, b/[c, d], e as f except g` — 쉼표가 이어지는 동안. 끝난 자리를 준다
    fn list(&self, mut i: usize, include: bool, out: &mut Vec<Module>) -> usize {
        loop {
            let from = out.len();
            i = self.path(i, "", out);
            if out.len() == from {
                return i;
            }
            if self.is(i, "as") && self.name(i + 1).is_some() {
                if let [m] = &mut out[from..] {
                    m.alias = Some(self.text(i + 1).to_string());
                    m.items.push("*".into());
                }
                i += 2;
            }
            if include {
                for m in &mut out[from..] {
                    m.items.push("*".into());
                }
            }
            // `except a, b` 의 쉼표 뒤는 모듈이 아니라 뺀 이름이다
            if !self.sign(i, b',') {
                return i;
            }
            i += 1;
        }
    }

    /// 경로 하나(묶음이면 여럿)를 읽는다 — `a/b` · `../a` · `"a b"/c` · `a/[b, c/d]`
    fn path(&self, mut i: usize, before: &str, out: &mut Vec<Module>) -> usize {
        let mut path = before.to_string();
        let mut at = None;
        while let Some(t) = self.toks.get(i) {
            match t.tok {
                Tok::Word | Tok::Quoted => path += self.text(i),
                Tok::Text => path += self.text(i).trim_matches('"'),
                Tok::Sign(b'.') => {
                    path.push('.');
                    i += 1;
                    at = at.or(Some(t.at.0));
                    if self.sign(i, b'.') || self.sign(i, b'/') {
                        continue;
                    }
                    break;
                }
                Tok::Sign(b'/') if at.is_some() => {
                    path.push('/');
                    i += 1;
                    continue;
                }
                Tok::Sign(b'[') if path.ends_with('/') => {
                    i += 1;
                    loop {
                        let n = out.len();
                        i = self.path(i, &path, out);
                        if out.len() == n || !self.sign(i, b',') {
                            break;
                        }
                        i += 1;
                    }
                    return if self.sign(i, b']') { i + 1 } else { i };
                }
                _ => break,
            }
            at = at.or(Some(t.at.0));
            i += 1;
            if !self.sign(i, b'/') {
                break;
            }
        }
        if let Some(at) = at.filter(|_| !path.is_empty()) {
            out.push(Module { at, path, ..Module::default() });
        }
        i
    }
}

/// 경로의 끝 이름 — 그 모듈을 부르는 이름이다
fn tail(path: &str) -> &str {
    let last = path.rsplit('/').next().unwrap_or(path);
    last.strip_suffix(".nim").unwrap_or(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_follow_the_first_word_and_the_indent() {
        let src = "type\n\
                   \x20 Item* [T] {.pure.} = object\n\
                   \x20   id: int\n\
                   \x20 Hidden = ref object of Item\n\
                   \x20 Alias* = Item[int]\n\
                   #[ proc gone*() #[ nested ]# = discard ]#\n\
                   proc newItem*(\n\
                   \x20   id: int,\n\
                   ): Item =\n\
                   \x20 let s = \"\"\"\n\
                   proc text() =\n\
                   \"\"\"\n\
                   \x20 proc inner(x: int) = discard\n\
                   \x20 let f = proc (y: int) = discard fmt\"\\\"\n\
                   \n\
                   template `end`*(x: untyped) = x\n\
                   func `==`*(a, b: Item): bool = true\n\
                   func `not`*(a: Item): Item = a\n\
                   when defined(x): proc late(c: char = '\"') = discard 1'u8\n";
        let got: Vec<String> = shape(src)
            .units
            .iter()
            .map(|u| {
                let line = |at: usize| src[..at].matches('\n').count() + 1;
                format!("{:?} {}{} {}-{}", u.kind, &src[u.name.0..u.name.1], if u.public { "*" } else { "" }, line(u.range.0), line(u.range.1))
            })
            .collect();
        assert_eq!(got, ["Class Item* 2-3", "Class Hidden 4-4", "Function newItem* 7-14", "Function inner 13-13", "Macro end* 16-16", "Function late 19-19"]);
    }

    #[test]
    fn calls_and_receivers_are_read_from_the_text() {
        let src = "a(1) b[int](2) c]() (ref D)(x: 1) (E)(3) Foo.init(4) x.y.z(5) 0..g(6) `h`(7) i\n  (8)";
        let call = |n: &str| {
            let at = src.find(n).unwrap_or(0);
            (is_call(src, (at, at + 1)), receiver(src, at))
        };
        let got: Vec<(bool, Option<&str>)> = ["a(", "b[", "c]", "D)", "E)", "z(", "g(", "h`", "i\n"].iter().map(|n| call(n)).collect();
        assert_eq!(got, [(true, None), (true, None), (false, None), (true, None), (false, None), (true, Some("")), (true, None), (true, None), (false, None)]);
        assert_eq!(receiver(src, src.find("init").unwrap_or(0)), Some("Foo"));
        // x.f.g(1) 의 f 는 괄호 없는 부름일 수 있고, 맨 앞의 x 는 값이나 모듈이다
        let chain = "x.f.g(1)";
        assert_eq!([(0, 1), (2, 3), (4, 5)].map(|at| is_call(chain, at)), [false, true, true]);
    }

    #[test]
    fn modules_read_bundles_and_exports() {
        let src = "import std/[os, strutils], shop/item, ./util as u\n\
                   import\n\
                   \x20 ../base,\n\
                   \x20 \"..\"/[types, parse/user], # note\n\
                   \x20 last except gone, away\n\
                   from pick import one, `$`, two as three\n\
                   from pkg/quiet import nil\n\
                   when defined(x): import winlean else: discard\n\
                   include \"parts/a.nim\"\n\
                   export item, `==`, types,\n\
                   \x20 three\n\
                   export last.thing\n";
        let got: Vec<String> = shape(src).modules.iter().map(|m| format!("{}{}{}{}", m.path, m.alias.as_ref().map_or(String::new(), |a| format!(" as {a}")), if m.items.is_empty() { String::new() } else { format!(" [{}]", m.items.join(",")) }, if m.export { " export" } else { "" })).collect();
        assert_eq!(got, ["std/os", "std/strutils", "shop/item export", "./util as u [*]", "../base", "../types export", "../parse/user", "last", "pick [one,three] export", "pkg/quiet as quiet", "winlean", "parts/a.nim [*]"]);
    }
}
