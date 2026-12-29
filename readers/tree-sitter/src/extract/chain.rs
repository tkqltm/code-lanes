//! 이름의 뜻이 글자 자리로만 정해지는 언어(Zig — 이름 가리기 · 상속 · 겹이름이 없다)의 식 · 타입 글을 `뿌리/칸/칸…` 한 줄로 줄인다.
//! 푸는 몫은 resolve/prove_decl.rs.
//!
//! 뿌리: 이름 · `@`(`@This()` — 적은 자리를 둘러싼 묶음) · `"길"`(`@import("길")`).
//! 칸: 이름 · `()` 부른 값(인자에 타입 이름이 있으면 `(T)`) · `{}` 그 타입의 값 · `[]` 원소 · `][` 그것의 배열 · 조각.
//! 타입 `[]const *Foo.Bar` 의 값은 `Foo/Bar/{}/][`. 포인터 · 없을 수 있음 · 오류 합은 벗긴다 — 메서드를 부르는 자리에서는 컴파일러가 이미 벗겨 놓았다.

/// 식 · 타입 하나 — 뿌리와 칸들
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Chain {
    pub head: String,
    pub ops: Vec<String>,
}

impl Chain {
    /// 뿌리가 이름인가(지역 변수일 수 있다)
    pub(super) fn named(&self) -> bool {
        !self.head.starts_with(['@', '"'])
    }

    pub(super) fn text(&self) -> String {
        let mut out = self.head.clone();
        for o in &self.ops {
            out.push('/');
            out.push_str(o);
        }
        out
    }
}

/// 빈칸 · 줄 주석을 건너뛴다
fn gap(s: &str) -> &str {
    let mut t = s.trim_start();
    while t.starts_with("//") {
        t = t.split_once('\n').map_or("", |x| x.1).trim_start();
    }
    t
}

/// 여는 괄호로 시작하는 글을 짝까지 잘라 (속, 뒤). `..` 가 맨 바깥 깊이에 있으면 둘째 값이 참(조각 내기)
fn balanced(s: &str) -> Option<(&str, &str, bool)> {
    let b = s.as_bytes();
    let (mut depth, mut i, mut range) = (0usize, 0usize, false);
    while i < b.len() {
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some((s.get(1..i)?, s.get(i + 1..)?, range));
                }
            }
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'\\' if b.get(i + 1) == Some(&b'\\') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'.' if depth == 1 && b.get(i + 1) == Some(&b'.') => range = true,
            _ => {}
        }
        i += 1;
    }
    None
}

fn word(s: &str) -> Option<(&str, &str)> {
    let end = s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len());
    (end > 0 && !s.starts_with(|c: char| c.is_ascii_digit())).then(|| s.split_at(end))
}

/// 앞에 붙은 낱말을 뗀다 — 뒤에 이름 글자가 이어지면 다른 이름이다
fn lead<'a>(s: &'a str, w: &str) -> Option<&'a str> {
    s.strip_prefix(w).filter(|r| !r.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'))
}

/// 뿌리 하나와 뒤 글
fn head(s: &str) -> Option<(Chain, &str)> {
    let one = |h: &str| Chain { head: h.to_string(), ops: Vec::new() };
    if let Some(r) = s.strip_prefix('@') {
        let (w, r) = word(r)?;
        let (args, rest, _) = balanced(gap(r)).filter(|_| gap(r).starts_with('('))?;
        return match w {
            "This" => Some((one("@"), rest)),
            "import" => {
                let p = args.trim().strip_prefix('"')?.strip_suffix('"')?;
                (!p.contains(['^', '"', '\\', '|'])).then(|| (one(&format!("\"{}\"", p.replace('/', "|"))), rest))
            }
            // 적어 준 타입의 값
            "as" => Some((written(split_comma(args))?, rest)),
            _ => None,
        };
    }
    if s.starts_with('(') {
        let (inside, rest, _) = balanced(s)?;
        return Some((value(inside)?, rest));
    }
    let (w, rest) = word(s)?;
    Some((one(w), rest))
}

fn split_comma(args: &str) -> &str {
    let mut depth = 0i32;
    for (i, c) in args.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => return &args[..i],
            _ => {}
        }
    }
    args
}

/// 인자에 타입으로 보이는 이름(대문자로 시작)이나 내장 함수가 있는가 — 있으면 부른 값의 타입이 그 인자에 달렸을 수 있다
fn typed(args: &str) -> bool {
    args.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '@')).any(|w| w.starts_with(|c: char| c.is_ascii_uppercase() || c == '@'))
}

/// 뒤따르는 칸들 — 더 읽을 수 없는 데서 멈추고 남은 글을 낸다
fn tail<'a>(c: &mut Chain, mut s: &'a str) -> Option<&'a str> {
    loop {
        s = gap(s);
        match s.as_bytes().first() {
            Some(b'.') => {
                let r = gap(&s[1..]);
                if let Some(r) = r.strip_prefix(['*', '?']) {
                    s = r;
                    continue;
                }
                if r.starts_with('.') {
                    return Some(s);
                }
                let (w, r) = word(r)?;
                c.ops.push(w.to_string());
                s = r;
            }
            Some(b'(') => {
                let (args, r, _) = balanced(s)?;
                c.ops.push(if typed(args) { "(T)" } else { "()" }.into());
                s = r;
            }
            Some(b'{') => {
                s = balanced(s)?.1;
                c.ops.push("{}".into());
            }
            Some(b'[') => {
                let (_, r, range) = balanced(s)?;
                if !range {
                    c.ops.push("[]".into());
                }
                s = r;
            }
            _ => return Some(s),
        }
    }
}

/// 값 식. `a orelse b` · `a catch b` 는 a 의 값으로 본다(b 는 같은 타입이거나 돌아오지 않는다)
pub(super) fn value(raw: &str) -> Option<Chain> {
    let mut s = gap(raw);
    loop {
        let r = lead(s, "try").or_else(|| lead(s, "comptime")).or_else(|| lead(s, "nosuspend")).or_else(|| s.strip_prefix('&'));
        let Some(r) = r else { break };
        s = gap(r);
    }
    let (mut c, rest) = head(s)?;
    let rest = tail(&mut c, rest)?;
    (rest.is_empty() || lead(rest, "orelse").is_some() || lead(rest, "catch").is_some()).then_some(c)
}

/// 적어 둔 타입의 값
pub(super) fn written(raw: &str) -> Option<Chain> {
    let mut s = gap(raw);
    // 오류 합 `E!T` · `!T` 는 뒤의 T
    let mut depth = 0i32;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '!' if depth == 0 => {
                s = gap(&s[i + 1..]);
                break;
            }
            _ => {}
        }
    }
    let mut lists = 0;
    loop {
        if let Some(r) = s.strip_prefix(['*', '?']).or_else(|| lead(s, "const")).or_else(|| lead(s, "volatile")).or_else(|| lead(s, "allowzero")) {
            s = gap(r);
        } else if let Some(r) = lead(s, "align") {
            s = gap(balanced(gap(r))?.1);
        } else if s.starts_with('[') {
            s = gap(balanced(s)?.1);
            lists += 1;
        } else {
            break;
        }
    }
    let (mut c, rest) = head(s)?;
    if !tail(&mut c, rest)?.is_empty() || c.ops.iter().any(|o| o == "{}") {
        return None;
    }
    c.ops.push("{}".into());
    c.ops.extend((0..lists).map(|_| "][".to_string()));
    Some(c)
}

/// 묶음 정의(`struct { … }`)를 그 자리에 적은 값인가 — 그 이름은 변수가 아니라 정의다
pub(super) fn container(raw: &str) -> bool {
    let mut s = gap(raw);
    while let Some(r) = lead(s, "packed").or_else(|| lead(s, "extern")) {
        s = gap(r);
    }
    ["struct", "enum", "union", "opaque"].iter().any(|w| lead(s, w).is_some_and(|r| gap(r).starts_with(['{', '('])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_and_types_become_steps() {
        let v = |s: &str| value(s).map(|c| c.text());
        let t = |s: &str| written(s).map(|c| c.text());
        assert_eq!(v("try self.make(\")\", .{ 1, 2 })").as_deref(), Some("self/make/()"));
        assert_eq!(v("self.opt.?.*.foo(.{}).bar catch |err| return err").as_deref(), Some("self/opt/foo/()/bar"));
        assert_eq!(v("(try a.b()).c[1..2][0]").as_deref(), Some("a/b/()/c/[]"));
        assert_eq!(v("@import(\"x/y.zig\").Foo{ .a = 1 }").as_deref(), Some("\"x|y.zig\"/Foo/{}"));
        assert_eq!(v("a + b"), None);
        assert_eq!(v("if (x) a else b"), None);
        assert_eq!(v(".{ .a = 1 }"), None);
        assert_eq!(t("error{Bad}!?*const Foo.Bar").as_deref(), Some("Foo/Bar/{}"));
        assert_eq!(t("[]const *List(u8)").as_deref(), Some("List/()/{}/]["));
        assert_eq!(t("std.ArrayList(Foo.Bar)").as_deref(), Some("std/ArrayList/(T)/{}"));
        assert_eq!(t("*@This()").as_deref(), Some("@/{}"));
        assert_eq!(t("fn (a: u8) void"), None);
        assert_eq!(t("struct { a: u8 }"), None);
        assert!(container("packed struct(u8) { a: u8 }") && container("union(enum) { a }") && !container("structure{}"));
    }
}
