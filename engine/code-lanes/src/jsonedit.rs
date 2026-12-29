//! 설정 파일(JSON · JSONC)을 다시 직렬화하지 않고 고친다 — 자리를 찾아 조각을 끼우고 도려낸다.
//!
//! 읽기 · 끼우기는 엄격한 JSON 만 받는다(주석 · 끝 쉼표 · 겹친 열쇠는 오류). 도려내기(cut · cut_hooks)는 사용자나
//! 도구가 남긴 주석 · 끝 쉼표를 건너뛴다. 어느 쪽도 손대지 않는 바이트는 그대로 둔다.
use serde_json::Value;

/// 이보다 깊게 겹친 글은 읽지 않는다(되부름이 쌓이지 않게)
const DEPTH: usize = 128;

/// 끼운 조각 하나 — 되짚을 때 쓴다
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Splice {
    /// 넣은 곳의 열쇠 길(그때 이미 있던 가장 깊은 곳)
    pub at: Vec<String>,
    pub inserted: String,
    pub replaced: String,
}

/// 글의 한 값과 그 자리
struct Node {
    start: usize,
    end: usize,
    body: Body,
}

enum Body {
    Object(Vec<Member>),
    Array(Vec<Node>),
    Scalar,
}

struct Member {
    key: String,
    /// 열쇠의 따옴표 자리
    start: usize,
    value: Node,
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    /// 주석 · 끝 쉼표를 건너뛴다
    lenient: bool,
}

/// 공백(과 `lenient` 면 주석)을 건너뛴 자리
fn skip(text: &str, mut at: usize, lenient: bool) -> usize {
    let s = text.as_bytes();
    loop {
        match s.get(at) {
            Some(b' ' | b'\t' | b'\r' | b'\n') => at += 1,
            Some(b'/') if lenient && s.get(at + 1) == Some(&b'/') => at = text[at..].find('\n').map_or(s.len(), |n| at + n),
            Some(b'/') if lenient && s.get(at + 1) == Some(&b'*') => match text[at + 2..].find("*/") {
                Some(n) => at += n + 4,
                // 닫히지 않은 주석은 값 자리에서 오류가 된다
                None => return at,
            },
            _ => return at,
        }
    }
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn skip(&mut self) {
        self.at = skip(self.text, self.at, self.lenient);
    }

    fn wrong(&self, what: &str) -> String {
        let line = self.text[..self.at.min(self.text.len())].matches('\n').count() + 1;
        format!("not valid JSON: {what} at line {line}")
    }

    fn string(&mut self) -> Result<String, String> {
        let start = self.at;
        let s = self.text.as_bytes();
        if self.peek() != Some(b'"') {
            return Err(self.wrong("expected a string"));
        }
        self.at += 1;
        loop {
            match s.get(self.at) {
                Some(b'\\') => self.at += 2,
                Some(b'"') => break,
                Some(_) => self.at += 1,
                None => return Err(self.wrong("unterminated string")),
            }
        }
        self.at += 1;
        // 탈출 글자 · 제어 글자 검사는 serde_json 에 맡긴다
        self.text.get(start..self.at).and_then(|raw| serde_json::from_str(raw).ok()).ok_or_else(|| self.wrong("bad string"))
    }

    /// `[` · `{` 다음부터 닫힘까지 — 칸마다 `item` 을 부른다
    fn list(&mut self, close: u8, item: &mut dyn FnMut(&mut Self) -> Result<(), String>) -> Result<(), String> {
        self.at += 1;
        self.skip();
        if self.peek() == Some(close) {
            self.at += 1;
            return Ok(());
        }
        loop {
            item(self)?;
            self.skip();
            match self.peek() {
                Some(b',') => {
                    self.at += 1;
                    self.skip();
                    if self.peek() == Some(close) {
                        if !self.lenient {
                            return Err(self.wrong("trailing comma"));
                        }
                        break;
                    }
                }
                Some(c) if c == close => break,
                _ => return Err(self.wrong("expected , or a closing bracket")),
            }
        }
        self.at += 1;
        Ok(())
    }

    fn value(&mut self, depth: usize) -> Result<Node, String> {
        if depth > DEPTH {
            return Err(self.wrong("nested too deeply"));
        }
        let start = self.at;
        let body = match self.peek() {
            Some(b'{') => {
                let mut members: Vec<Member> = Vec::new();
                let mut keys = std::collections::HashSet::new();
                self.list(b'}', &mut |p| {
                    let start = p.at;
                    let key = p.string()?;
                    if !keys.insert(key.clone()) {
                        return Err(p.wrong("duplicate key"));
                    }
                    p.skip();
                    if p.peek() != Some(b':') {
                        return Err(p.wrong("expected :"));
                    }
                    p.at += 1;
                    p.skip();
                    let value = p.value(depth + 1)?;
                    members.push(Member { key, start, value });
                    Ok(())
                })?;
                Body::Object(members)
            }
            Some(b'[') => {
                let mut items = Vec::new();
                self.list(b']', &mut |p| {
                    items.push(p.value(depth + 1)?);
                    Ok(())
                })?;
                Body::Array(items)
            }
            Some(b'"') => {
                self.string()?;
                Body::Scalar
            }
            _ => {
                while self.peek().is_some_and(|c| !matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b',' | b']' | b'}' | b'/' | b':')) {
                    self.at += 1;
                }
                let ok = self.text.get(start..self.at).is_some_and(|raw| serde_json::from_str::<Value>(raw).is_ok());
                if !ok {
                    return Err(self.wrong("bad value"));
                }
                Body::Scalar
            }
        };
        Ok(Node { start, end: self.at, body })
    }
}

fn parse(text: &str, lenient: bool) -> Result<Node, String> {
    let at = if text.starts_with('\u{feff}') { 3 } else { 0 };
    let mut parser = Parser { text, at, lenient };
    parser.skip();
    let root = parser.value(0)?;
    parser.skip();
    if parser.at != text.len() {
        return Err(parser.wrong("text after the value"));
    }
    Ok(root)
}

fn to_value(text: &str, node: &Node) -> Value {
    match &node.body {
        Body::Object(members) => Value::Object(members.iter().map(|m| (m.key.clone(), to_value(text, &m.value))).collect()),
        Body::Array(items) => Value::Array(items.iter().map(|n| to_value(text, n)).collect()),
        // parse 가 이미 검사했다
        Body::Scalar => serde_json::from_str(&text[node.start..node.end]).unwrap_or(Value::Null),
    }
}

/// 엄격한 JSON(맨 앞 BOM 은 둔다)
pub fn read(text: &str) -> Result<Value, String> {
    parse(text, false).map(|root| to_value(text, &root))
}

/// 주석 · 끝 쉼표를 견디는 읽기 — 확인하고 도려낼 때만
pub fn read_lenient(text: &str) -> Result<Value, String> {
    parse(text, true).map(|root| to_value(text, &root))
}

fn member<'a>(node: &'a Node, key: &str) -> Option<&'a Member> {
    match &node.body {
        Body::Object(members) => members.iter().find(|m| m.key == key),
        _ => None,
    }
}

fn walk<'a>(mut node: &'a Node, path: &[impl AsRef<str>]) -> Option<&'a Node> {
    for key in path {
        node = &member(node, key.as_ref())?.value;
    }
    Some(node)
}

/// 원문의 모양 — 줄 끝, 들여쓰기 한 칸, 여러 줄인지, 한 줄 글의 빈칸
struct Style {
    newline: &'static str,
    unit: String,
    spaced: bool,
}

/// 그 자리가 든 줄의 앞 빈칸
fn indent_of(text: &str, at: usize) -> &str {
    let start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let start = if start == 0 && text.starts_with('\u{feff}') { 3 } else { start };
    let line = &text[start..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

fn style(text: &str) -> Style {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // 뿌리 바로 밑 줄의 들여쓰기 = 첫 들여쓴 줄
    let unit = text.lines().map(|l| &l[..l.len() - l.trim_start_matches([' ', '\t']).len()]).find(|i| !i.is_empty()).unwrap_or("  ").to_string();
    Style { newline, unit, spaced: text.contains("\": ") || !text.contains("\":") }
}

fn quoted(s: &str) -> String {
    // 글 하나의 JSON 꼴 만들기는 실패하지 않는다
    serde_json::to_string(s).unwrap_or_default()
}

/// `src` 의 값을 `dst` 의 모양으로 다시 쓴다. `base` = 그 값이 시작하는 줄의 들여쓰기, None = 한 줄
fn render(src: &str, node: &Node, base: Option<&str>, style: &Style) -> String {
    let (open, close, parts): (char, char, Vec<(Option<&str>, &Node)>) = match &node.body {
        Body::Object(members) => ('{', '}', members.iter().map(|m| (Some(m.key.as_str()), &m.value)).collect()),
        Body::Array(items) => ('[', ']', items.iter().map(|n| (None, n)).collect()),
        Body::Scalar => return src[node.start..node.end].to_string(),
    };
    if parts.is_empty() {
        return format!("{open}{close}");
    }
    let inner = base.map(|b| format!("{b}{}", style.unit));
    let colon = if base.is_some() || style.spaced { ": " } else { ":" };
    let written: Vec<String> = parts
        .into_iter()
        .map(|(key, value)| {
            let head = key.map(|k| format!("{}{colon}", quoted(k))).unwrap_or_default();
            format!("{}{head}{}", inner.as_deref().unwrap_or(""), render(src, value, inner.as_deref(), style))
        })
        .collect();
    match base {
        Some(base) => format!("{open}{nl}{}{nl}{base}{close}", written.join(&format!(",{}", style.newline)), nl = style.newline),
        None => format!("{open}{}{close}", written.join(if style.spaced { ", " } else { "," })),
    }
}

/// `path[from..]` 를 만들어 끝 배열에 `item` 을 둔 글(한 줄). from == path.len() 이면 item 그대로
fn nest(path: &[&str], from: usize, item: &str) -> String {
    let Some(deeper) = path.get(from + 1..) else { return item.to_string() };
    deeper.iter().rev().fold(format!("[{item}]"), |inside, key| format!("{{{}:{inside}}}", quoted(key)))
}

/// 값에 `path` 배열을 만들고 `item` 을 뒤에 붙인 것 — 끼운 결과의 검산용
fn expect(mut value: Value, path: &[&str], item: Value) -> Option<Value> {
    let mut at = &mut value;
    for (i, key) in path.iter().enumerate() {
        let empty = if i + 1 == path.len() { Value::Array(Vec::new()) } else { Value::Object(serde_json::Map::new()) };
        at = at.as_object_mut()?.entry((*key).to_string()).or_insert(empty);
    }
    at.as_array_mut()?.push(item);
    Some(value)
}

/// `path` 의 배열 맨 뒤에 `item` 을 끼운다. 없는 열쇠 · 배열은 만든다. 낸 글을 다시 읽어 "원래 값 + 넣은 것" 과 다르면 Err.
pub fn append(text: &str, path: &[&str], item: &str) -> Result<(String, Splice), String> {
    let shaped = parse(item, false)?;
    if path.is_empty() {
        return Err("no key path".into());
    }
    let blank = text.trim_start_matches('\u{feff}').trim().is_empty();
    let (new, splice) = if blank {
        let whole = format!("{{{}:{}}}", quoted(path[0]), nest(path, 0, item));
        let written = format!("{}\n", render(&whole, &parse(&whole, false)?, Some(""), &style("")));
        let bom = if text.starts_with('\u{feff}') { "\u{feff}" } else { "" };
        let new = format!("{bom}{written}");
        (new.clone(), Splice { at: Vec::new(), inserted: new, replaced: text.to_string() })
    } else {
        insert(text, path, item, &shaped)?
    };
    let before = if blank { Value::Object(serde_json::Map::new()) } else { read(text)? };
    if read(&new).ok() != expect(before, path, to_value(item, &shaped)) {
        return Err("edit did not come out as planned".into());
    }
    Ok((new, splice))
}

fn insert(text: &str, path: &[&str], item: &str, shaped: &Node) -> Result<(String, Splice), String> {
    let root = parse(text, false)?;
    if !matches!(root.body, Body::Object(_)) {
        return Err("the file is not a JSON object".into());
    }
    let (mut node, mut found) = (&root, 0);
    while found < path.len() {
        if !matches!(node.body, Body::Object(_)) {
            return Err(format!("\"{}\" is not an object", path[..found].join(".")));
        }
        let Some(next) = member(node, path[found]) else { break };
        node = &next.value;
        found += 1;
    }
    let (empty, first, last): (bool, Option<usize>, usize) = match &node.body {
        Body::Object(m) if found < path.len() => (m.is_empty(), m.first().map(|m| m.start), m.last().map_or(0, |m| m.value.end)),
        Body::Array(a) if found == path.len() => (a.is_empty(), a.first().map(|n| n.start), a.last().map_or(0, |n| n.end)),
        _ => return Err(format!("\"{}\" has an unexpected type", path[..found].join("."))),
    };
    let style = style(text);
    let inside = &text[node.start..node.end];
    let one_line_file = !text[root.start..root.end].contains('\n');
    // 빈 뿌리(`{}`)는 여러 줄로 편다. 그 밖의 한 줄 글 · 한 줄 배열은 한 줄로 잇는다
    let flat = if one_line_file { !(found == 0 && empty) } else { !empty && !inside.contains('\n') };
    let line = indent_of(text, node.start);
    let child = match first.filter(|&at| text[..at].trim_end_matches([' ', '\t']).ends_with('\n')) {
        Some(at) => indent_of(text, at).to_string(),
        None => format!("{line}{}", style.unit),
    };
    let base = (!flat).then_some(child.as_str());
    let entry = if found < path.len() {
        let value = nest(path, found, item);
        let colon = if flat && !style.spaced { ":" } else { ": " };
        format!("{}{colon}{}", quoted(path[found]), render(&value, &parse(&value, false)?, base, &style))
    } else {
        render(item, shaped, base, &style)
    };
    let (from, to, inserted) = if empty {
        let inserted = if flat { entry } else { format!("{nl}{child}{entry}{nl}{line}", nl = style.newline) };
        (node.start + 1, node.end - 1, inserted)
    } else {
        let gap = if flat { String::from(if style.spaced { " " } else { "" }) } else { format!("{}{child}", style.newline) };
        (last, last, format!(",{gap}{entry}"))
    };
    let replaced = text[from..to].to_string();
    let new = format!("{}{inserted}{}", &text[..from], &text[to..]);
    let at = path[..found].iter().map(|k| (*k).to_string()).collect();
    Ok((new, Splice { at, inserted, replaced }))
}

/// 끼운 조각을 되돌린다. `s.at` 의 값 안에 조각이 꼭 한 번 있고 되돌린 글이 엄격한 JSON 일 때만 Some —
/// 아니면 부른 쪽이 `cut` · `cut_hooks` 로 도려낸다.
pub fn undo(text: &str, s: &Splice) -> Option<String> {
    // 빈 글에서 새로 만든 것
    if s.at.is_empty() && s.replaced.trim_start_matches('\u{feff}').trim().is_empty() && text == s.inserted {
        return Some(s.replaced.clone());
    }
    let root = parse(text, false).ok()?;
    let node = walk(&root, &s.at)?;
    let region = &text[node.start..node.end];
    if s.inserted.is_empty() || region.match_indices(&s.inserted).count() != 1 {
        return None;
    }
    let at = node.start + region.find(&s.inserted)?;
    let new = format!("{}{}{}", &text[..at], s.replaced, &text[at + s.inserted.len()..]);
    parse(&new, false).ok().map(|_| new)
}

/// 떼어 낼 자리 — 그 칸이 줄 하나(들)를 혼자 쓰면 줄째, 아니면 앞이나 뒤의 빈칸까지
fn widen(text: &str, start: usize, end: usize, comma_after: bool) -> (usize, usize) {
    let s = text.as_bytes();
    let mut head = start;
    while head > 0 && matches!(s[head - 1], b' ' | b'\t') {
        head -= 1;
    }
    let mut tail = end;
    while tail < s.len() && matches!(s[tail], b' ' | b'\t' | b'\r') {
        tail += 1;
    }
    let own_line = (head == 0 || s[head - 1] == b'\n') && (tail == s.len() || s[tail] == b'\n');
    if own_line {
        (head, (tail + 1).min(s.len()))
    } else if comma_after {
        let mut tail = end;
        while tail < s.len() && matches!(s[tail], b' ' | b'\t') {
            tail += 1;
        }
        (start, tail)
    } else {
        (head, end)
    }
}

/// 칸들(시작, 끝) 가운데 `index` 를 쉼표와 함께 뺀다
fn remove(text: &str, spans: &[(usize, usize)], index: usize) -> String {
    let (start, end) = spans[index];
    let next = skip(text, end, true);
    if text.as_bytes().get(next) == Some(&b',') {
        let (from, to) = widen(text, start, next + 1, true);
        return format!("{}{}", &text[..from], &text[to..]);
    }
    let (from, to) = widen(text, start, end, false);
    // 마지막 칸이면 앞 쉼표도 뺀다
    let comma = index.checked_sub(1).map(|i| skip(text, spans[i].1, true)).filter(|&at| text.as_bytes().get(at) == Some(&b','));
    match comma {
        Some(at) => format!("{}{}{}", &text[..at], &text[at + 1..from], &text[to..]),
        None => format!("{}{}", &text[..from], &text[to..]),
    }
}

fn spans(node: &Node) -> Vec<(usize, usize)> {
    match &node.body {
        Body::Object(m) => m.iter().map(|m| (m.start, m.value.end)).collect(),
        Body::Array(a) => a.iter().map(|n| (n.start, n.end)).collect(),
        Body::Scalar => Vec::new(),
    }
}

/// 열쇠 길로 닿는 칸이 `ours` 면 그 칸만 도려낸다. 없거나 남의 것이면 글 그대로. 읽을 수 없으면 Err.
pub fn cut(text: &str, path: &[&str], ours: &dyn Fn(&Value) -> bool) -> Result<String, String> {
    let root = parse(text, true)?;
    let same = || Ok(text.to_string());
    let Some((last, way)) = path.split_last() else { return same() };
    let Some(holder) = walk(&root, way) else { return same() };
    let Body::Object(members) = &holder.body else { return same() };
    match members.iter().position(|m| m.key == *last) {
        Some(i) if ours(&to_value(text, &members[i].value)) => Ok(remove(text, &spans(holder), i)),
        _ => same(),
    }
}

/// `hooks.<event>` 의 그룹들
fn groups<'a>(root: &'a Node, event: &str) -> Option<&'a Node> {
    walk(root, &["hooks", event]).filter(|n| matches!(n.body, Body::Array(_)))
}

fn command_of(handler: &Node) -> Option<&Node> {
    member(handler, "command").map(|m| &m.value)
}

/// `hooks.<event>[i].hooks[j]` 가운데 명령이 `ours` 인 항목만 뺀다. 그래서 비게 된 그룹도 뺀다.
pub fn cut_hooks(text: &str, event: &str, ours: &dyn Fn(&str) -> bool) -> Result<String, String> {
    let mut text = text.to_string();
    // 하나 빼고 다시 읽는다 — 자리가 바뀌므로
    loop {
        let root = parse(&text, true)?;
        let Some(list) = groups(&root, event) else { return Ok(text) };
        let Body::Array(all) = &list.body else { return Ok(text) };
        let mine = |h: &Node| command_of(h).is_some_and(|c| to_value(&text, c).as_str().is_some_and(ours));
        let found = all.iter().enumerate().find_map(|(g, group)| {
            let handlers = &member(group, "hooks")?.value;
            let Body::Array(hs) = &handlers.body else { return None };
            let h = hs.iter().position(mine)?;
            Some(if hs.iter().all(mine) { remove(&text, &spans(list), g) } else { remove(&text, &spans(handlers), h) })
        });
        match found {
            Some(new) => text = new,
            None => return Ok(text),
        }
    }
}

/// `hooks.<event>` 안에서 명령이 `old` 인 글 값만 `new` 로 간다
pub fn set_command(text: &str, event: &str, old: &str, new: &str) -> Result<String, String> {
    let root = parse(text, false)?;
    let mut at = Vec::new();
    if let Some(Body::Array(all)) = groups(&root, event).map(|n| &n.body) {
        for group in all {
            if let Some(Body::Array(hs)) = member(group, "hooks").map(|m| &m.value.body) {
                at.extend(hs.iter().filter_map(command_of).filter(|c| to_value(text, c).as_str() == Some(old)).map(|c| (c.start, c.end)));
            }
        }
    }
    let mut out = text.to_string();
    for (start, end) in at.into_iter().rev() {
        out.replace_range(start..end, &quoted(new));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ITEM: &str = r#"{"matcher":"Grep|Glob","hooks":[{"type":"command","command":"'/x/code-lanes-hook' assist --agent claude --managed","timeout":2}]}"#;

    fn ours(command: &str) -> bool {
        command.contains("code-lanes-hook")
    }

    /// 지어낸 바탕 파일 10가지
    fn bases() -> Vec<(&'static str, String)> {
        let two = "{\n  \"model\": \"x\",\n  \"hooks\": {\n    \"PreToolUse\": [\n      {\n        \"matcher\": \"Bash\",\n        \"hooks\": []\n      }\n    ]\n  }\n}\n";
        vec![
            ("2칸", two.to_string()),
            ("4칸", "{\n    \"permissions\": {\n        \"allow\": [\"a\"]\n    }\n}\n".to_string()),
            ("탭", "{\n\t\"env\": {\n\t\t\"A\": \"1\"\n\t}\n}\n".to_string()),
            ("한 줄", "{\"a\": [1, 2], \"b\": {\"c\": true}}".to_string()),
            ("CRLF", two.replace('\n', "\r\n")),
            ("끝 줄바꿈 없음", two.trim_end().to_string()),
            ("BOM", format!("\u{feff}{two}")),
            ("\\u", "{\n  \"a\": \"\\uD55C\\u0041\\/\",\n  \"한글\": 1e3\n}\n".to_string()),
            ("빈 객체", "{}".to_string()),
            ("빈 배열", "{\n  \"hooks\": {\n    \"PreToolUse\": []\n  }\n}\n".to_string()),
        ]
    }

    #[test]
    fn append_then_undo_restores_bytes() {
        for (name, base) in bases() {
            let (new, splice) = append(&base, &["hooks", "PreToolUse"], ITEM).unwrap_or_else(|e| panic!("{name}: {e}"));
            let got = read(&new).unwrap_or_else(|e| panic!("{name}: {e}\n{new}"));
            let list = got["hooks"]["PreToolUse"].as_array().unwrap_or_else(|| panic!("{name}: {new}"));
            assert_eq!(list.last(), Some(&read(ITEM).expect("item")), "{name}");
            assert_eq!(undo(&new, &splice).as_deref(), Some(base.as_str()), "{name}\n{new}");
            if name == "CRLF" {
                assert!(!new.replace("\r\n", "").contains('\n'), "{new:?}");
            }
        }
        // 빈 글(파일이 있지만 비었음)
        let (new, splice) = append("", &["hooks", "PreToolUse"], ITEM).expect("빈 글");
        assert_eq!(read(&new).expect("JSON")["hooks"]["PreToolUse"].as_array().map(Vec::len), Some(1));
        assert_eq!(undo(&new, &splice).as_deref(), Some(""));
    }

    #[test]
    fn append_follows_the_indent_of_the_file() {
        let (new, _) = append("{\n\t\"a\": 1\n}\n", &["hooks", "Stop"], r#"{"hooks":[]}"#).expect("탭");
        assert_eq!(new, "{\n\t\"a\": 1,\n\t\"hooks\": {\n\t\t\"Stop\": [\n\t\t\t{\n\t\t\t\t\"hooks\": []\n\t\t\t}\n\t\t]\n\t}\n}\n");
    }

    #[test]
    fn undo_finds_the_piece_inside_its_own_event() {
        const EVENTS: [&str; 5] = ["PostToolUse", "UserPromptSubmit", "Stop", "SubagentStart", "SubagentStop"];
        let trace = r#"{"hooks":[{"type":"command","command":"'/x/code-lanes-hook' trace --managed","timeout":5}]}"#;
        let mine = EVENTS.map(|e| format!("    \"{e}\": [\n      {{\"hooks\": []}}\n    ]")).join(",\n");
        let base = format!("{{\n  \"hooks\": {{\n{mine}\n  }}\n}}\n");
        let mut text = base.clone();
        let mut done = Vec::new();
        for event in EVENTS {
            let (new, splice) = append(&text, &["hooks", event], trace).expect("끼움");
            text = new;
            done.push(splice);
        }
        // 넣은 차례 그대로 되짚어도 자리를 안 헷갈린다
        for splice in &done {
            text = undo(&text, splice).expect("되짚기");
        }
        assert_eq!(text, base);
    }

    #[test]
    fn undo_in_reverse_removes_keys_it_created() {
        let base = "{\n  \"model\": \"x\"\n}\n";
        let (one, a) = append(base, &["hooks", "PreToolUse"], ITEM).expect("1");
        let (two, b) = append(&one, &["hooks", "PreToolUse"], r#"{"matcher":"mcp__code-lanes__.*","hooks":[]}"#).expect("2");
        let (three, c) = append(&two, &["hooks", "Stop"], r#"{"hooks":[]}"#).expect("3");
        assert_eq!((a.at.len(), b.at.len(), c.at.len()), (0, 2, 1));
        let back = undo(&three, &c).and_then(|t| undo(&t, &b)).and_then(|t| undo(&t, &a));
        assert_eq!(back.as_deref(), Some(base));
    }

    #[test]
    fn undo_refuses_when_the_shape_changed() {
        let (new, splice) = append("{\"hooks\": {\"PreToolUse\": []}}", &["hooks", "PreToolUse"], "{\"n\":1}").expect("끼움");
        // 사용자가 우리 앞 · 뒤에 더함 — 그대로 빼면 쉼표가 남으므로 거절하거나 바르게 빼야 한다
        let before = new.replacen("[", "[{\"u\":1}, ", 1);
        if let Some(got) = undo(&before, &splice) {
            assert_eq!(read(&got).expect("엄격 JSON")["hooks"]["PreToolUse"], json!([{"u":1}]), "{got}");
        }
        assert_eq!(undo("{}", &splice), None);
        assert_eq!(undo("{ broken", &splice), None);
    }

    #[test]
    fn edits_keep_every_other_byte() {
        for (name, base) in bases() {
            let (new, splice) = append(&base, &["hooks", "PreToolUse"], ITEM).expect("끼움");
            assert_eq!(new.len(), base.len() + splice.inserted.len() - splice.replaced.len(), "{name}");
            let at = new.find(&splice.inserted).expect("조각");
            let without = format!("{}{}{}", &new[..at], splice.replaced, &new[at + splice.inserted.len()..]);
            assert_eq!(without, base, "{name}");
        }
    }

    #[test]
    fn broken_json_is_error() {
        for bad in ["{\"a\":1,}", "{// c\n\"a\":1}", "{/* c */}", "{\"a\":1,\"a\":2}", "{\"a\":{\"b\":1,\"b\":1}}", "[1,]", "{\"a\":}", "{} x", "", "{'a':1}", "{\"a\":01}", "{\"a\":\"\t\"}"] {
            assert!(read(bad).is_err(), "{bad:?}");
            if !bad.is_empty() {
                assert!(append(bad, &["hooks", "Stop"], "{}").is_err(), "{bad:?}");
            }
        }
        assert!(append("[]", &["hooks", "Stop"], "{}").is_err(), "뿌리가 객체가 아님");
        assert!(append("{\"hooks\": 1}", &["hooks", "Stop"], "{}").is_err(), "객체가 아닌 곳");
        assert!(append("{\"hooks\": {\"Stop\": {}}}", &["hooks", "Stop"], "{}").is_err(), "배열이 아닌 곳");
        assert_eq!(read("\u{feff}{\"a\":1}"), Ok(json!({"a":1})));
        assert!(read(&format!("{}{}", "[".repeat(100_000), "]".repeat(100_000))).is_err(), "너무 깊음");
    }

    #[test]
    fn cut_tolerates_comments_and_trailing_comma() {
        let text = "{\n  \"$schema\": \"s\",\n  // 내 메모\n  \"mcp\": {\n    \"code-lanes\": {\n      \"command\": [\"/x/code-lanes\", \"mcp\"]\n    }\n  },\n}\n";
        let got = cut(text, &["mcp", "code-lanes"], &|v| v["command"][0] == "/x/code-lanes").expect("도려냄");
        assert_eq!(got, "{\n  \"$schema\": \"s\",\n  // 내 메모\n  \"mcp\": {\n  },\n}\n");
        assert_eq!(cut(text, &["mcp", "code-lanes"], &|_| false).as_deref(), Ok(text), "남의 것은 그대로");
        assert_eq!(cut(text, &["mcp", "none"], &|_| true).as_deref(), Ok(text));
        assert_eq!(cut(text, &["x", "y", "z"], &|_| true).as_deref(), Ok(text));
        assert!(cut("{", &["a"], &|_| true).is_err());
    }

    #[test]
    fn cut_takes_the_comma_with_the_member() {
        let all = |_: &Value| true;
        for (text, key, want) in [
            ("{\n  \"a\": 1,\n  \"b\": 2\n}\n", "b", "{\n  \"a\": 1\n}\n"),
            ("{\n  \"a\": 1,\n  \"b\": 2\n}\n", "a", "{\n  \"b\": 2\n}\n"),
            ("{\"a\": 1, \"b\": 2, \"c\": 3}", "b", "{\"a\": 1, \"c\": 3}"),
            ("{\"a\": 1, \"b\": 2}", "b", "{\"a\": 1}"),
            ("{\"a\": 1}", "a", "{}"),
            ("{\r\n  \"a\": 1,\r\n  \"b\": 2\r\n}", "b", "{\r\n  \"a\": 1\r\n}"),
            ("{\"a\": 1, /* k */ \"b\": 2}", "b", "{\"a\": 1 /* k */}"),
        ] {
            assert_eq!(cut(text, &[key], &all).as_deref(), Ok(want), "{text:?} - {key}");
        }
    }

    #[test]
    fn cut_hooks_keeps_user_handler_in_our_group() {
        let (new, _) = append("{}", &["hooks", "PreToolUse"], ITEM).expect("끼움");
        // 우리 그룹 안에 사용자 항목을 더함
        let edited = new.replacen("\"hooks\": [", "\"hooks\": [\n          {\"type\": \"command\", \"command\": \"mine\"},", 2);
        let edited = if read(&edited).is_ok() { edited } else { panic!("{edited}") };
        let got = cut_hooks(&edited, "PreToolUse", &ours).expect("도려냄");
        let value = read(&got).expect("JSON");
        assert_eq!(value["hooks"]["PreToolUse"][0]["hooks"], json!([{"type":"command","command":"mine"}]), "{got}");
        assert_eq!(value["hooks"]["PreToolUse"][0]["matcher"], "Grep|Glob");
    }

    #[test]
    fn cut_hooks_drops_only_groups_that_became_empty() {
        let text = "{\"hooks\": {\"PreToolUse\": [{\"hooks\": []}, {\"hooks\": [{\"command\": \"code-lanes-hook a\"}, {\"command\": \"code-lanes-hook b\"}]}, {\"matcher\": \"Z\"}]}, \"x\": 1}";
        let got = cut_hooks(text, "PreToolUse", &ours).expect("도려냄");
        assert_eq!(read(&got).expect("JSON"), json!({"hooks":{"PreToolUse":[{"hooks":[]},{"matcher":"Z"}]},"x":1}), "{got}");
        assert_eq!(cut_hooks(text, "Stop", &ours).as_deref(), Ok(text));
        assert_eq!(cut_hooks("{}", "Stop", &ours).as_deref(), Ok("{}"));
    }

    #[test]
    fn set_command_changes_only_the_string() {
        let text = "{ \"hooks\": {\"Stop\": [{\"hooks\": [{\"command\": \"old \\u0041\", \"timeout\": 5}, {\"command\": \"other\"}]}]}, \"n\": \"old A\"}\n";
        let got = set_command(text, "Stop", "old A", "new \"q\"").expect("갈기");
        assert_eq!(got, text.replacen("\"old \\u0041\"", "\"new \\\"q\\\"\"", 1));
    }
}
