//! 파이썬 소스에서 가져오기 문장이 차지하는 줄을 찾는다 — 부름 줄과 가져오기 줄을 가르는 데 쓴다(ast Import · ImportFrom 의 lineno ~ end_lineno 와 같은 답).
//! 낱말로 나눈 뒤 논리 줄마다 겹 문장 머리를 건너고 ';' 로 갈라 import · from 으로 시작하는 문장만 고른다. 글자 · 주석 속은 보지 않는다.
//! shortcut: 문법 오류를 가리지 않는다(그대로 푼다), match 문의 같은 줄 몸은 보지 않는다.

use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Name,
    Op,
    /// 글자 · 숫자
    Value,
    Newline,
}

struct Tok {
    kind: Kind,
    text: String,
    line: usize,
}

fn ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn ident_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

struct Lexer<'a> {
    s: &'a [char],
    i: usize,
    line: usize,
}

impl Lexer<'_> {
    fn peek(&self, k: usize) -> Option<char> {
        self.s.get(self.i + k).copied()
    }

    fn bump(&mut self) {
        if self.s[self.i] == '\n' {
            self.line += 1;
        }
        self.i += 1;
    }

    fn run(mut self) -> Vec<Tok> {
        let mut out: Vec<Tok> = Vec::new();
        let mut depth = 0usize;
        while self.i < self.s.len() {
            let (c, line, start) = (self.s[self.i], self.line, self.i);
            let kind = if c == '#' {
                while self.peek(0).is_some_and(|c| c != '\n') {
                    self.bump();
                }
                continue;
            } else if c == '\\' && self.peek(1) == Some('\n') {
                self.bump();
                self.bump();
                continue;
            } else if c == '\n' {
                self.bump();
                if depth > 0 || out.last().is_none_or(|t| t.kind == Kind::Newline) {
                    continue;
                }
                Kind::Newline
            } else if c.is_whitespace() {
                self.bump();
                continue;
            } else if ident_start(c) {
                while self.peek(0).is_some_and(ident_char) {
                    self.bump();
                }
                let low = self.s[start..self.i].iter().collect::<String>().to_lowercase();
                if matches!(self.peek(0), Some('"' | '\'')) && ["r", "u", "b", "br", "rb", "f", "fr", "rf"].contains(&low.as_str()) {
                    self.string();
                    Kind::Value
                } else {
                    Kind::Name
                }
            } else if c.is_ascii_digit() || (c == '.' && self.peek(1).is_some_and(|d| d.is_ascii_digit())) {
                while self.peek(0).is_some_and(|d| ident_char(d) || d == '.') {
                    self.bump();
                }
                Kind::Value
            } else if c == '"' || c == '\'' {
                self.string();
                Kind::Value
            } else {
                self.bump();
                if c == ':' && self.peek(0) == Some('=') {
                    self.bump(); // := 는 머리의 ':' 이 아니다
                }
                match c {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                Kind::Op
            };
            let text = if matches!(kind, Kind::Name | Kind::Op) { self.s[start..self.i].iter().collect() } else { String::new() };
            out.push(Tok { kind, text, line });
        }
        out
    }

    /// 따옴표 자리에서 글자 하나를 건넌다.
    fn string(&mut self) {
        let q = self.s[self.i];
        let triple = self.peek(1) == Some(q) && self.peek(2) == Some(q);
        let n = if triple { 3 } else { 1 };
        for _ in 0..n {
            self.bump();
        }
        while let Some(c) = self.peek(0) {
            if c == '\\' {
                self.bump();
                if self.i < self.s.len() {
                    self.bump();
                }
            } else if c == q && (!triple || (self.peek(1) == Some(q) && self.peek(2) == Some(q))) {
                for _ in 0..n {
                    self.bump();
                }
                return;
            } else if c == '\n' && !triple {
                return;
            } else {
                self.bump();
            }
        }
    }
}

fn is_kw(t: &Tok, k: &str) -> bool {
    t.kind == Kind::Name && t.text == k
}

fn is_op(t: &Tok, o: &str) -> bool {
    t.kind == Kind::Op && t.text == o
}

fn delta(t: &Tok) -> i32 {
    if t.kind != Kind::Op {
        return 0;
    }
    match t.text.as_str() {
        "(" | "[" | "{" => 1,
        ")" | "]" | "}" => -1,
        _ => 0,
    }
}

/// 겹 문장 머리의 끝 ':' — 괄호 밖, lambda 의 ':' 는 건너뛴다.
fn header_colon(toks: &[Tok]) -> usize {
    let (mut d, mut lambdas) = (0, 0);
    for (k, t) in toks.iter().enumerate() {
        if d == 0 {
            if is_kw(t, "lambda") {
                lambdas += 1;
            } else if is_op(t, ":") {
                if lambdas == 0 {
                    return k;
                }
                lambdas -= 1;
            }
        }
        d += delta(t);
    }
    toks.len()
}

/// 논리 줄 하나(겹 문장 머리면 같은 줄 몸만)에서 가져오기 문장의 줄을 모은다.
fn logical(toks: &[Tok], out: &mut BTreeSet<usize>) {
    let Some(first) = toks.first().filter(|t| !is_op(t, "@")) else { return };
    if is_kw(first, "async") {
        return logical(&toks[1..], out);
    }
    let compound = ["def", "class", "if", "elif", "while", "else", "try", "finally", "for", "with", "except"].iter().any(|k| is_kw(first, k));
    let from = if compound { (header_colon(toks) + 1).min(toks.len()) } else { 0 };
    let mut d = 0;
    let simple = toks[from..].split(|t| {
        d += delta(t);
        d == 0 && is_op(t, ";")
    });
    for st in simple {
        if let (Some(a), Some(b)) = (st.first().filter(|t| is_kw(t, "import") || is_kw(t, "from")), st.last()) {
            out.extend(a.line..=b.line);
        }
    }
}

/// 파이썬 소스 → 가져오기 문장이 차지하는 줄(1 부터).
pub fn import_lines(text: &str) -> BTreeSet<usize> {
    let chars: Vec<char> = text.chars().collect();
    let toks = Lexer { s: &chars, i: 0, line: 1 }.run();
    let mut out = BTreeSet::new();
    for line in toks.split(|t| t.kind == Kind::Newline) {
        logical(line, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_lines_follow_ast_spans() {
        let src = "\"\"\"doc\nfrom fake import nothing\n\"\"\"\nfrom a import (\n    b,\n    c)\nimport d, \\\n    e\nx = 1; import f\ndef g():\n    import h\n    s = 'import i'\n";
        assert_eq!(import_lines(src).into_iter().collect::<Vec<_>>(), [4, 5, 6, 7, 8, 9, 11]);
    }

    /// 겹 문장의 같은 줄 몸 · lambda 와 := 의 콜론 · 글자와 주석 속은 가르고, from 으로 이어지는 yield 는 가져오기가 아니다
    #[test]
    fn same_line_bodies_and_lookalikes() {
        let src = "try: import a\nexcept ImportError: import b\nif (f := lambda x: x): from c import d\nasync def g(k: int = 3, *r): import e; yield 1\n# import no\ny = f\"{x!r:>{w}} import no\"\ndef h():\n    yield from no\nz = {'import': 1}\n";
        assert_eq!(import_lines(src).into_iter().collect::<Vec<_>>(), [1, 2, 3, 4]);
    }
}
