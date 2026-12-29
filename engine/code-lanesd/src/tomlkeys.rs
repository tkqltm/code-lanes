//! TOML 에서 "어느 열쇠에 어떤 글자열이 있나"만 읽는 작은 읽개 — Cargo.toml 이 가리키는 폴더를 가릴 때 쓴다.
//! cargo 가 받는 글은 다 읽고(이스케이프를 푼다), 모르는 꼴은 오류(부르는 쪽은 거절한다).

/// 읽은 것: 글자열 값(열쇠 경로, 값 — 배열 안 값은 그 배열의 열쇠)
#[derive(Default, Debug)]
pub struct Keys {
    pub strings: Vec<(Vec<String>, String)>,
}

const MAX_NEST: usize = 32;

struct Reader<'a> {
    s: &'a [char],
    at: usize,
    out: Keys,
}

pub fn read(text: &str) -> Result<Keys, String> {
    let chars: Vec<char> = text.strip_prefix('\u{feff}').unwrap_or(text).chars().collect();
    let mut r = Reader { s: &chars, at: 0, out: Keys::default() };
    r.document()?;
    Ok(r.out)
}

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.at).copied()
    }

    fn eat(&mut self, c: char) -> bool {
        let yes = self.peek() == Some(c);
        self.at += usize::from(yes);
        yes
    }

    fn need(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) { Ok(()) } else { Err(format!("expected '{c}' at character {}", self.at)) }
    }

    /// 빈칸 · (lines 면 줄바꿈도) · 주석
    fn space(&mut self, lines: bool) {
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\r' => self.at += 1,
                '\n' if lines => self.at += 1,
                '#' => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.at += 1;
                    }
                }
                _ => break,
            }
        }
    }

    fn end_of_line(&mut self) -> Result<(), String> {
        self.space(false);
        if self.peek().is_none() || self.eat('\n') { Ok(()) } else { Err(format!("unexpected text at character {}", self.at)) }
    }

    fn document(&mut self) -> Result<(), String> {
        let mut table: Vec<String> = Vec::new();
        loop {
            self.space(true);
            let Some(c) = self.peek() else { return Ok(()) };
            if c == '[' {
                self.at += 1;
                let array = self.eat('[');
                self.space(false);
                table = self.key()?;
                self.need(']')?;
                if array {
                    self.need(']')?;
                }
                self.end_of_line()?;
            } else {
                self.pair(&table, 0)?;
                self.end_of_line()?;
            }
        }
    }

    fn pair(&mut self, table: &[String], nest: usize) -> Result<(), String> {
        let key = self.key()?;
        self.need('=')?;
        let mut full = table.to_vec();
        full.extend(key);
        self.space(false);
        self.value(&full, nest)
    }

    /// `a.b."c d"` — 뒤 빈칸까지 먹는다
    fn key(&mut self) -> Result<Vec<String>, String> {
        let mut segs = Vec::new();
        loop {
            self.space(false);
            let seg = match self.peek() {
                Some('"' | '\'') => self.string()?,
                _ => {
                    let from = self.at;
                    while self.peek().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                        self.at += 1;
                    }
                    if from == self.at {
                        return Err(format!("expected a key at character {from}"));
                    }
                    self.s[from..self.at].iter().collect()
                }
            };
            segs.push(seg);
            self.space(false);
            if !self.eat('.') {
                return Ok(segs);
            }
        }
    }

    fn value(&mut self, key: &[String], nest: usize) -> Result<(), String> {
        if nest > MAX_NEST {
            return Err("nested too deeply".into());
        }
        match self.peek() {
            Some('"' | '\'') => {
                let v = self.string()?;
                self.out.strings.push((key.to_vec(), v));
                Ok(())
            }
            Some('[') => {
                self.at += 1;
                loop {
                    self.space(true);
                    if self.eat(']') {
                        return Ok(());
                    }
                    self.value(key, nest + 1)?;
                    self.space(true);
                    if !self.eat(',') {
                        return self.need(']');
                    }
                }
            }
            Some('{') => {
                self.at += 1;
                loop {
                    // TOML 1.1 은 인라인 표를 여러 줄로 쓰게 한다 — 읽어 둔다
                    self.space(true);
                    if self.eat('}') {
                        return Ok(());
                    }
                    self.pair(key, nest + 1)?;
                    self.space(true);
                    if !self.eat(',') {
                        return self.need('}');
                    }
                }
            }
            // 참 · 거짓 · 수 · 날짜
            _ => {
                let from = self.at;
                while self.peek().is_some_and(|c| !matches!(c, ',' | ']' | '}' | '\n' | '#')) {
                    self.at += 1;
                }
                let word: String = self.s[from..self.at].iter().collect();
                let word = word.trim();
                let plain = matches!(word, "true" | "false" | "inf" | "+inf" | "-inf" | "nan" | "+nan" | "-nan") || word.starts_with(|c: char| c.is_ascii_digit() || c == '+' || c == '-');
                if plain { Ok(()) } else { Err(format!("unknown value at character {from}")) }
            }
        }
    }

    /// 네 가지 글자열 — `"…"` · `'…'` · 세 겹 둘
    fn string(&mut self) -> Result<String, String> {
        let q = self.peek().filter(|c| matches!(c, '"' | '\'')).ok_or("expected a string")?;
        let triple = self.s.get(self.at + 1) == Some(&q) && self.s.get(self.at + 2) == Some(&q);
        self.at += if triple { 3 } else { 1 };
        if triple {
            self.eat('\r');
            self.eat('\n');
        }
        let mut out = String::new();
        loop {
            let c = self.peek().ok_or("string is not closed")?;
            self.at += 1;
            if c == q {
                if !triple {
                    return Ok(out);
                }
                // 세 겹 닫기: 따옴표가 셋 이상 이어지면 마지막 셋이 닫는 것
                let mut n = 1;
                while self.eat(q) {
                    n += 1;
                }
                if n >= 3 {
                    out.extend(std::iter::repeat_n(q, n - 3));
                    return Ok(out);
                }
                out.extend(std::iter::repeat_n(q, n));
            } else if c == '\n' && !triple {
                return Err("string is not closed".into());
            } else if c == '\\' && q == '"' {
                let e = self.peek().ok_or("string is not closed")?;
                self.at += 1;
                match e {
                    'b' => out.push('\u{8}'),
                    't' => out.push('\t'),
                    'n' => out.push('\n'),
                    'f' => out.push('\u{c}'),
                    'r' => out.push('\r'),
                    'e' => out.push('\u{1b}'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'x' | 'u' | 'U' => {
                        let n = match e {
                            'x' => 2,
                            'u' => 4,
                            _ => 8,
                        };
                        let hex: String = self.s.get(self.at..self.at + n).ok_or("bad escape")?.iter().collect();
                        self.at += n;
                        out.push(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32).ok_or("bad escape")?);
                    }
                    // 줄 끝 `\` — 다음 글자까지의 빈칸 · 줄바꿈을 지운다
                    ' ' | '\t' | '\r' | '\n' if triple => {
                        while self.peek().is_some_and(char::is_whitespace) {
                            self.at += 1;
                        }
                    }
                    _ => return Err("unknown escape".into()),
                }
            } else {
                out.push(c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at<'a>(k: &'a Keys, key: &str) -> Vec<&'a str> {
        k.strings.iter().filter(|(p, _)| p.join(".") == key).map(|(_, v)| v.as_str()).collect()
    }

    #[test]
    fn reads_every_way_a_manifest_can_write_a_path() {
        let text = "# c\n[package]\nname = \"a\" # t\ndescription = \"\"\"\nx \"y\" \\\n   z\"\"\"\n\"work\\u0073pace\" = '../w'\n[dependencies]\nx = { path = \"../x\", features = [\"f\"], optional = true }\ny.path = \"\\u002e\\u002e/y\"\n\
                    [target.'cfg(unix)'.dependencies.z]\npath = '''../z'''\n[[bin]]\nname = \"b\"\npath = \"src/b.rs\"\n[workspace]\nmembers = [\n  \"a\", # one\n  \"b/*\",\n]\nresolver = \"2\"\nn = 3.5\nwhen = 1979-05-27T07:32:00Z\n";
        let k = read(text).expect("읽힘");
        assert_eq!(at(&k, "package.workspace"), ["../w"]);
        assert_eq!(at(&k, "package.description"), ["x \"y\" z"]);
        assert_eq!(at(&k, "dependencies.x.path"), ["../x"]);
        assert_eq!(at(&k, "dependencies.y.path"), ["../y"]);
        assert_eq!(at(&k, "target.cfg(unix).dependencies.z.path"), ["../z"]);
        assert_eq!(at(&k, "bin.path"), ["src/b.rs"]);
        assert_eq!(at(&k, "workspace.members"), ["a", "b/*"]);
    }

    #[test]
    fn what_it_does_not_understand_is_an_error() {
        for bad in ["a = \n", "a = \"x\n", "[a\n", "a = [\"x\"\n", "a = {b = 1\n", "a = what\n", "a = \"\\q\"\n", "= 1\n", "a = \"x\" b = 1\n"] {
            assert!(read(bad).is_err(), "{bad:?}");
        }
    }
}
