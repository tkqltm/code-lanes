//! 셸 명령 글을 읽는 것 — 끼워 주는 훅(assist)이 쓴다.

use crate::assist::{Ask, Kind};
use crate::trace::normpath;
use regex::Regex;
use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

macro_rules! re {
    ($vis:vis $name:ident, $pat:expr) => {
        $vis fn $name() -> Option<&'static Regex> {
            static R: OnceLock<Option<Regex>> = OnceLock::new();
            R.get_or_init(|| Regex::new(&$pat).ok()).as_ref()
        }
    };
}

re!(heredoc_head, r#"<<-?\s*['"]?(\w+)['"]?"#);

pub(crate) fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// HEREDOC = <<-?\s*['"]?(\w+)['"]?.*?\n\1\b (re.S) 을 지운다 — 되짚기(\1)는 regex 에 없어 끝 표를 손으로 찾는다.
pub(crate) fn strip_heredocs(text: &str) -> String {
    let (mut out, mut pos) = (String::new(), 0);
    while let Some(m) = heredoc_head().and_then(|r| r.captures_at(text, pos)) {
        let (Some(whole), Some(word)) = (m.get(0), m.get(1)) else { break };
        let needle = format!("\n{}", word.as_str());
        let mut from = whole.end();
        let mut end = None;
        while let Some(at) = text[from..].find(&needle).map(|a| a + from) {
            let after = at + needle.len();
            if !text[after..].chars().next().is_some_and(word_char) {
                end = Some(after);
                break;
            }
            from = at + 1;
        }
        match end {
            Some(e) => {
                out.push_str(&text[pos..whole.start()]);
                pos = e;
            }
            None => {
                let step = whole.start() + text[whole.start()..].chars().next().map_or(1, char::len_utf8);
                out.push_str(&text[pos..step]);
                pos = step;
            }
        }
    }
    out.push_str(&text[pos..]);
    out
}

/// 명령 글을 차례로 읽은 것
#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    /// 괄호 · 역따옴표가 여닫는 딴 셸 — 그 안의 `cd` 는 밖으로 나오지 않는다
    Open,
    Close,
    /// 단순 명령 하나. bool = 파이프 뒤
    Run(bool, Vec<String>),
}

/// 낱말을 모으는 중간 상태
#[derive(Default)]
struct Words {
    out: Vec<Step>,
    words: Vec<String>,
    word: Option<String>,
    piped: bool,
    /// 다음 낱말은 방향 바꾸기의 대상이라 버린다
    skip: bool,
    /// 역따옴표 안
    ticked: bool,
}

impl Words {
    fn push(&mut self, c: char) {
        self.word.get_or_insert_default().push(c);
    }

    fn end_word(&mut self) {
        if let Some(word) = self.word.take() {
            if !std::mem::take(&mut self.skip) {
                self.words.push(word);
            }
        }
    }

    /// 명령 하나 끝 — 낱말이 없으면 '파이프 뒤' 를 그대로 물려준다(`a |` 다음 줄)
    fn end(&mut self, pipe: bool) {
        self.end_word();
        if !self.words.is_empty() {
            self.out.push(Step::Run(self.piped, std::mem::take(&mut self.words)));
            self.piped = pipe;
        } else {
            self.piped |= pipe;
        }
        self.skip = false;
    }

    /// 딴 셸이 열리거나 닫힌다
    fn shell(&mut self, step: Step) {
        self.end(false);
        self.out.push(step);
    }

    /// `>` · `<` 앞의 숫자는 파일 서술자라 낱말이 아니다
    fn redirect(&mut self) {
        if self.word.as_ref().is_some_and(|w| w.chars().all(|c| c.is_ascii_digit())) {
            self.word = None;
        }
        self.end_word();
    }
}

/// 명령 글 → 단순 명령들. 낱말은 따옴표를 벗긴 것. 방향 바꾸기의 대상(`<` 만 남김)과 heredoc 은 뺀다
pub(crate) fn simple_commands(cmd: &str) -> Vec<Step> {
    let text = strip_heredocs(cmd);
    let mut chars = text.chars().peekable();
    let mut w = Words::default();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\r' => w.end_word(),
            '\n' | ';' => w.end(false),
            '(' => w.shell(Step::Open),
            ')' => w.shell(Step::Close),
            '`' => {
                w.ticked = !w.ticked;
                let step = if w.ticked { Step::Open } else { Step::Close };
                w.shell(step);
            }
            '\'' => {
                w.word.get_or_insert_default();
                chars.by_ref().take_while(|c| *c != '\'').for_each(|c| w.push(c));
            }
            '"' => {
                w.word.get_or_insert_default();
                while let Some(c) = chars.next().filter(|c| *c != '"') {
                    match (c, chars.peek()) {
                        ('\\', Some('"' | '\\' | '$' | '`')) => chars.next().into_iter().for_each(|c| w.push(c)),
                        ('\\', Some('\n')) => {
                            chars.next();
                        }
                        _ => w.push(c),
                    }
                }
            }
            '\\' => chars.next().filter(|c| *c != '\n').into_iter().for_each(|c| w.push(c)),
            '#' if w.word.is_none() => while chars.next_if(|c| *c != '\n').is_some() {},
            '|' => {
                let or = chars.next_if_eq(&'|').is_some();
                chars.next_if_eq(&'&');
                w.end(!or);
            }
            '&' if chars.next_if_eq(&'>').is_some() => {
                chars.next_if_eq(&'>');
                w.end_word();
                w.skip = true;
            }
            '&' => {
                chars.next_if_eq(&'&');
                w.end(false);
            }
            '>' => {
                w.redirect();
                chars.next_if(|c| matches!(c, '>' | '|'));
                if chars.next_if_eq(&'&').is_some() {
                    while chars.next_if(|c| c.is_ascii_digit() || *c == '-').is_some() {}
                } else {
                    w.skip = true;
                }
            }
            '<' => {
                w.redirect();
                // `<<끝표` · `<<<글` 은 파일이 아니다. `< 파일` 의 파일은 읽는 것이라 남긴다
                if chars.next_if_eq(&'<').is_some() {
                    chars.next_if_eq(&'<');
                    chars.next_if_eq(&'-');
                    w.skip = true;
                }
            }
            '$' if chars.peek() == Some(&'\'') => {}
            c => w.push(c),
        }
    }
    w.end(false);
    w.out
}

/// 한 번에 지도에 물을 것의 윗선
const ASKS_MAX: usize = 8;
/// 글로 넘긴 명령(`sh -c '…'`)을 따라 들어가는 깊이
const NESTED_MAX: usize = 3;

fn base_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// 앞의 옵션들을 버린다 — `valued` 에 있는 것은 뒤 낱말까지
fn skip_options<'a>(mut words: &'a [String], valued: &[&str]) -> &'a [String] {
    while let Some(flag) = words.first().filter(|f| f.len() > 1 && f.starts_with('-')) {
        let n = if valued.contains(&flag.as_str()) { 2 } else { 1 };
        words = &words[n.min(words.len())..];
    }
    words
}

/// 앞의 예약어 · 대입 · 감싸는 명령(timeout · sudo …)을 벗긴다
fn unwrapped(mut words: &[String]) -> &[String] {
    while let Some(first) = words.first() {
        if matches!(first.as_str(), "do" | "then" | "else" | "elif" | "if" | "while" | "until" | "!" | "{" | "}") || assignment(first) {
            words = &words[1..];
            continue;
        }
        let valued: &[&str] = match base_name(first) {
            "sudo" => &["-u", "-g", "-h", "-p", "-C"],
            "nice" => &["-n"],
            "timeout" => &["-s", "-k", "--signal", "--kill-after"],
            "env" => &["-u", "-C"],
            "time" | "command" | "nohup" | "exec" | "stdbuf" | "setsid" => &[],
            _ => break,
        };
        let timeout = base_name(first) == "timeout";
        words = skip_options(&words[1..], valued);
        if timeout && !words.is_empty() {
            words = &words[1..]; // 시간
        }
    }
    words
}

/// `sh -c '…'` 가 받은 명령 글. 파일을 돌리는 것이면 None
fn shell_text(args: &[String]) -> Option<&str> {
    let (mut text, mut rest) = (false, args.iter().map(String::as_str));
    while let Some(arg) = rest.next() {
        if arg.starts_with("--") {
            if matches!(arg, "--rcfile" | "--init-file") {
                rest.next();
            }
        } else if let Some(flags) = arg.strip_prefix(['-', '+']) {
            text |= flags.contains('c');
            if flags.contains(['o', 'O']) {
                rest.next();
            }
        } else {
            return text.then_some(arg);
        }
    }
    None
}

/// 인자가 가리키는 절대 자리. 풀 수 없으면(변수 · `~남`) None. 별표 든 마디부터는 버린다
pub(crate) fn place(base: Option<&str>, arg: &str) -> Option<String> {
    if arg.contains(['$', '`']) {
        return None;
    }
    let arg = match arg.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{}{rest}", std::env::var("HOME").ok()?),
        Some(_) => return None,
        None => arg.to_string(),
    };
    let kept = arg.split('/').take_while(|part| !part.contains(['*', '?', '[', '{'])).collect::<Vec<_>>().join("/");
    let full = match (arg.starts_with('/'), kept.is_empty()) {
        (true, true) => "/".into(),
        (true, false) => kept,
        (false, _) => format!("{}/{kept}", base?),
    };
    Some(normpath(&full))
}

pub(crate) fn parent(path: &str) -> String {
    Path::new(path).parent().map_or_else(|| path.to_string(), |p| p.to_string_lossy().into_owned())
}

/// 찾는 자리는 폴더다 — 파일이면 그 부모
pub(crate) fn folder(path: String) -> String {
    if Path::new(&path).is_file() {
        parent(&path)
    } else {
        path
    }
}

/// 파일 하나를 집은 인자인가
fn one_file(base: Option<&str>, arg: &str) -> bool {
    !arg.contains(['*', '?', '[', '{']) && place(base, arg).is_some_and(|p| Path::new(&p).is_file())
}

#[derive(Clone, Copy, PartialEq)]
enum Search {
    Rg,
    Grep,
    Git,
}

#[derive(Default)]
struct Parsed<'a> {
    pattern: Option<&'a str>,
    /// 찾는 말 뒤의 자리 인자(`-e` · `-f` · `--files` 면 모든 자리 인자)
    paths: Vec<&'a str>,
    /// `--` 뒤의 것
    after_dashes: Option<Vec<&'a str>>,
    recursive: bool,
    /// rg --files — 파일 이름을 훑는다
    files: bool,
    glob: Option<&'a str>,
}

fn parse_search(tool: Search, args: &[String]) -> Option<Parsed<'_>> {
    let short_valued = match tool {
        Search::Rg => "efgtTABCmEMjrd",
        Search::Grep => "efmABCdD",
        Search::Git => "efmABC",
    };
    let long_valued = |name: &str| {
        matches!(name, "--regexp" | "--file" | "--max-count" | "--after-context" | "--before-context" | "--context" | "--max-depth" | "--threads")
            || match tool {
                Search::Rg => matches!(
                    name,
                    "--glob" | "--iglob" | "--type" | "--type-not" | "--type-add" | "--replace" | "--maxdepth" | "--max-columns" | "--encoding" | "--sort" | "--sortr" | "--color" | "--colors" | "--engine" | "--pre" | "--pre-glob"
                        | "--context-separator" | "--field-match-separator" | "--field-context-separator" | "--path-separator" | "--max-filesize" | "--ignore-file" | "--dfa-size-limit" | "--regex-size-limit"
                ),
                Search::Grep => matches!(name, "--include" | "--exclude" | "--exclude-dir" | "--exclude-from" | "--label" | "--binary-files" | "--devices" | "--directories"),
                Search::Git => false,
            }
    };
    let mut got = Parsed { recursive: tool != Search::Grep, ..Parsed::default() };
    let (mut positional, mut explicit) = (Vec::new(), None::<Option<&str>>);
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        if arg == "--" {
            got.after_dashes = Some(rest.by_ref().collect());
        } else if arg.starts_with("--") {
            let (name, value) = match arg.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None if long_valued(arg) => (arg, rest.next()),
                None => (arg, None),
            };
            match name {
                "--recursive" | "--dereference-recursive" => got.recursive = true,
                "--directories" => got.recursive |= value == Some("recurse"),
                "--files" if tool == Search::Rg => got.files = true,
                "--type-list" | "--help" | "--version" => return None,
                "--regexp" => explicit = explicit.or(Some(value)),
                "--file" => explicit = explicit.or(Some(Some(""))),
                "--glob" | "--iglob" => got.glob = got.glob.or(value.filter(|v| !v.starts_with('!'))),
                _ => {}
            }
        } else if let Some(cluster) = arg.strip_prefix('-').filter(|c| !c.is_empty()) {
            for (at, flag) in cluster.char_indices() {
                if !short_valued.contains(flag) {
                    got.recursive |= tool == Search::Grep && matches!(flag, 'r' | 'R');
                    continue;
                }
                let attached = &cluster[at + flag.len_utf8()..];
                let value = if attached.is_empty() { rest.next() } else { Some(attached) };
                match flag {
                    'e' => explicit = explicit.or(Some(value)),
                    'f' => explicit = explicit.or(Some(Some(""))),
                    'g' => got.glob = got.glob.or(value.filter(|v| !v.starts_with('!'))),
                    'd' => got.recursive |= tool == Search::Grep && value == Some("recurse"),
                    _ => {}
                }
                break;
            }
        } else {
            positional.push(arg);
        }
    }
    let mut positional = positional.into_iter();
    got.pattern = match explicit {
        Some(pattern) => pattern,
        None if got.files => None,
        None => positional.next().or_else(|| got.after_dashes.as_mut().filter(|a| !a.is_empty()).map(|a| a.remove(0))),
    };
    got.paths = positional.collect();
    Some(got)
}

/// 명령 글을 읽는 동안의 것
struct Reading {
    /// 지금 폴더 — `cd` 를 따라간다. 모르면 None
    base: Option<String>,
    wide: Vec<Ask>,
    narrow: Vec<Ask>,
    /// 폴더를 훑는 찾기의 자리 하나하나(같은 자리는 한 번) — `wide` 는 찾기마다 첫 자리만 든다
    swept: Vec<Ask>,
    seen: HashSet<String>,
    /// 이 파이프 줄에서 앞서 찾은 자리(xargs 가 거기 파일을 받는다)
    found: Option<String>,
}

impl Reading {
    fn add(&mut self, wide: bool, ask: Ask) {
        let list = if wide { &mut self.wide } else { &mut self.narrow };
        // 넘친 것은 어차피 버린다
        if list.len() < ASKS_MAX && !list.contains(&ask) {
            list.push(ask);
        }
    }

    /// 훑는 찾기의 자리들을 적는다. 표준 입력은 훑는 것이 아니다. 파일을 집은 것은 막기가 볼 때 거른다 —
    /// 여기서 자리마다 디스크를 보면 자리가 많은 명령에서 훅의 시간이 다 간다
    fn sweep(&mut self, kind: Kind, q: &str, base: Option<&str>, places: &[&str]) {
        for at in places.iter().filter(|p| **p != "-").filter_map(|p| place(base, p)) {
            self.swept_at(kind, q, at);
        }
    }

    fn swept_at(&mut self, kind: Kind, q: &str, at: String) {
        if self.seen.insert(at.clone()) {
            self.swept.push(Ask { kind, q: q.to_string(), at });
        }
    }

    /// rg · grep · git grep. `fed` 는 xargs 가 파일을 넘겨주는 꼴
    fn search(&mut self, tool: Search, args: &[String], base: Option<&str>, piped: bool, fed: bool) {
        let Some(got) = parse_search(tool, args) else { return };
        let (kind, q) = if got.files {
            (Kind::Glob, got.glob.unwrap_or(""))
        } else {
            let Some(pattern) = got.pattern else { return };
            (Kind::Grep, pattern)
        };
        let mut paths = got.paths;
        if let Some(after) = got.after_dashes {
            if tool == Search::Git {
                paths = after; // `--` 앞의 것은 판 이름
            } else {
                paths.extend(after);
            }
        } else if tool == Search::Git {
            paths.retain(|p| place(base, p).is_some_and(|p| Path::new(&p).exists()));
        }
        paths.retain(|p| !p.starts_with(':'));
        let wide = if fed {
            paths.clear();
            true
        } else if paths.is_empty() {
            // 파일 인자가 없는 grep · 파이프 뒤의 rg 는 표준 입력을 읽는다
            if !got.recursive || (piped && tool == Search::Rg) {
                return;
            }
            true
        } else if paths == ["-"] {
            return;
        } else {
            got.recursive && !paths.iter().all(|p| one_file(base, p))
        };
        if wide {
            self.sweep(kind, q, base, &paths);
        }
        // 훑지 않는 grep 의 인자는 파일이다
        let at = match paths.first() {
            Some(path) => place(base, path).map(|p| if got.recursive || Path::new(&p).is_dir() { folder(p) } else { parent(&p) }),
            None if fed && piped => self.found.clone().or_else(|| base.map(String::from)),
            None => base.map(String::from),
        };
        let Some(at) = at else { return };
        self.found = Some(at.clone());
        let ask = Ask { kind, q: q.to_string(), at };
        if wide && paths.is_empty() {
            self.swept_at(kind, q, ask.at.clone());
        }
        self.add(wide, ask);
    }

    fn find(&mut self, args: &[String]) {
        let mut rest = args;
        while let Some(flag) = rest.first().filter(|f| matches!(f.as_str(), "-H" | "-L" | "-P" | "-D") || f.starts_with("-O")) {
            let n = if flag == "-D" { 2 } else { 1 };
            rest = &rest[n.min(rest.len())..];
        }
        let count = rest.iter().take_while(|w| !w.starts_with('-') && !matches!(w.as_str(), "(" | ")" | "!" | ",")).count();
        let (starts, expr) = rest.split_at(count);
        let at = match starts.first() {
            Some(start) => place(self.base.as_deref(), start).map(folder),
            None => self.base.clone(),
        };
        let wide = !(starts.len() == 1 && one_file(self.base.as_deref(), &starts[0]));
        let (mut name, mut path, mut inner) = (None, None, Vec::new());
        let mut i = 0;
        while let Some(word) = expr.get(i) {
            let negated = i > 0 && matches!(expr[i - 1].as_str(), "!" | "-not");
            let pruned = expr.get(i + 2).is_some_and(|w| w == "-prune");
            match word.as_str() {
                "-name" | "-iname" | "-path" | "-ipath" | "-wholename" | "-iwholename" => {
                    let slot = if word.ends_with("name") && !word.ends_with("wholename") { &mut name } else { &mut path };
                    if !negated && !pruned && slot.is_none() {
                        *slot = expr.get(i + 1).map(String::as_str);
                    }
                    i += 1;
                }
                "-exec" | "-execdir" | "-ok" | "-okdir" => {
                    let end = expr[i + 1..].iter().position(|w| w == ";" || w == "+").map_or(expr.len(), |n| i + 1 + n);
                    inner.push(&expr[i + 1..end]);
                    i = end;
                }
                _ => {}
            }
            i += 1;
        }
        let q = name.or(path).unwrap_or("");
        let base = self.base.clone();
        if wide {
            self.sweep(Kind::Glob, q, base.as_deref(), &starts.iter().map(String::as_str).collect::<Vec<_>>());
        }
        let Some(at) = at else { return };
        let ask = Ask { kind: Kind::Glob, q: q.to_string(), at: at.clone() };
        if starts.is_empty() {
            self.swept_at(Kind::Glob, q, at.clone());
        }
        self.add(wide, ask);
        self.found = Some(at.clone());
        for words in inner {
            let words = unwrapped(words);
            let tool = match words.first().map(|w| base_name(w)) {
                Some("grep" | "egrep" | "fgrep") => Search::Grep,
                Some("rg") => Search::Rg,
                _ => continue,
            };
            if let Some(q) = parse_search(tool, &words[1..]).and_then(|got| got.pattern) {
                self.add(wide, Ask { kind: Kind::Grep, q: q.to_string(), at: at.clone() });
            }
        }
    }

    /// cat · sed · head … 가 읽는 파일
    fn read(&mut self, name: &str, args: &[String]) {
        let (short_valued, long_valued): (&str, &[&str]) = match name {
            "head" | "tail" => ("nc", &["--lines", "--bytes"]),
            "nl" => ("bdfhilnsvw", &[]),
            "sed" => ("efl", &["--expression", "--file"]),
            "awk" => ("Fvf", &["--field-separator", "--assign", "--file"]),
            "bat" => ("rlH", &["--line-range", "--language", "--highlight-line", "--style", "--theme"]),
            "less" => ("pbx", &[]),
            _ => ("", &[]),
        };
        // 첫 자리 인자가 파일이 아니라 할 일인 것
        let mut script = matches!(name, "sed" | "awk");
        let mut files = Vec::new();
        let mut rest = args.iter().map(String::as_str);
        while let Some(arg) = rest.next() {
            if arg == "--" {
                continue;
            } else if arg.starts_with("--") {
                let (option, value) = arg.split_once('=').map_or((arg, None), |(o, v)| (o, Some(v)));
                if value.is_none() && long_valued.contains(&option) {
                    rest.next();
                }
                script &= !matches!(option, "--expression" | "--file");
            } else if let Some(cluster) = arg.strip_prefix('-').filter(|c| !c.is_empty()) {
                if let Some((at, flag)) = cluster.char_indices().find(|(_, c)| short_valued.contains(*c)) {
                    if cluster[at + flag.len_utf8()..].is_empty() {
                        rest.next();
                    }
                    script &= !(matches!(flag, 'f') || (name == "sed" && flag == 'e'));
                }
            } else if !(arg.starts_with('+') || arg == "-" || (name == "awk" && assignment(arg))) {
                files.push(arg);
            }
        }
        for file in files.into_iter().skip(usize::from(script)) {
            if file.ends_with('/') || file.contains(['*', '?', '[', '{']) {
                continue;
            }
            let Some(full) = place(self.base.as_deref(), file).filter(|f| !Path::new(f).is_dir()) else { continue };
            let at = parent(&full);
            self.add(false, Ask { kind: Kind::Read, q: full, at });
        }
    }

    /// 명령 글 하나를 차례로 읽는다. `fed` 는 글 전체가 파이프 뒤에 있는 것(`… | sh -c '…'`)
    fn script(&mut self, cmd: &str, fed: bool, depth: usize) {
        // 여는 괄호마다 돌아갈 폴더. None 은 `case` — esac 까지의 짝 없는 닫기는 갈래의 `)` 다
        let mut outer: Vec<Option<Option<String>>> = Vec::new();
        for step in simple_commands(cmd) {
            match step {
                Step::Open => outer.push(Some(self.base.clone())),
                Step::Close => {
                    if let Some(Some(base)) = outer.pop_if(|o| o.is_some()) {
                        self.base = base;
                    }
                }
                Step::Run(piped, words) => {
                    match unwrapped(&words).first().map(String::as_str) {
                        Some("case") => outer.push(None),
                        Some("esac") => drop(outer.pop_if(|o| o.is_none())),
                        _ => {}
                    }
                    let piped = piped || fed;
                    if !piped {
                        self.found = None;
                    }
                    self.command(piped, &words, depth);
                }
            }
        }
    }

    fn command(&mut self, piped: bool, words: &[String], depth: usize) {
        let words = unwrapped(words);
        let Some(first) = words.first() else { return };
        let (name, args) = (base_name(first), &words[1..]);
        let base = self.base.clone();
        match name {
            "cd" => {
                self.base = match skip_options(args, &[]).first().map(String::as_str) {
                    None => place(base.as_deref(), "~"),
                    Some("-") => None,
                    Some(dir) => place(base.as_deref(), dir),
                };
            }
            "rg" => self.search(Search::Rg, args, base.as_deref(), piped, false),
            "grep" | "egrep" | "fgrep" => self.search(Search::Grep, args, base.as_deref(), piped, false),
            "git" => {
                let (mut rest, mut dir) = (args, base);
                while let Some(flag) = rest.first().filter(|f| f.starts_with('-')) {
                    let n = if matches!(flag.as_str(), "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace") { 2 } else { 1 };
                    if flag == "-C" {
                        dir = rest.get(1).and_then(|d| place(dir.as_deref(), d));
                    }
                    rest = &rest[n.min(rest.len())..];
                }
                if rest.first().is_some_and(|c| c == "grep") {
                    self.search(Search::Git, &rest[1..], dir.as_deref(), piped, false);
                }
            }
            "find" => self.find(args),
            "xargs" => {
                let inner = unwrapped(skip_options(args, &["-I", "-n", "-P", "-L", "-d", "-E", "-s", "-a"]));
                let tool = match inner.first().map(|w| base_name(w)) {
                    Some("grep" | "egrep" | "fgrep") => Search::Grep,
                    Some("rg") => Search::Rg,
                    _ => return,
                };
                self.search(tool, &inner[1..], base.as_deref(), piped, true);
            }
            "cat" | "head" | "tail" | "less" | "more" | "sed" | "awk" | "nl" | "bat" => self.read(name, args),
            "bash" | "sh" | "zsh" | "dash" if depth < NESTED_MAX => {
                if let Some(text) = shell_text(args) {
                    self.script(text, piped, depth + 1);
                    self.base = base;
                }
            }
            _ => {}
        }
    }
}

/// 셸 명령이 찾거나 읽는 것(훑는 것이 앞, 윗선까지)과, 폴더를 훑는 찾기의 자리 모두(막기가 본다)
pub(crate) fn asks_from_shell(cmd: &str, cwd: &str) -> (Vec<Ask>, Vec<Ask>) {
    let mut reading = Reading { base: Some(cwd.to_string()), wide: Vec::new(), narrow: Vec::new(), swept: Vec::new(), seen: HashSet::new(), found: None };
    reading.script(cmd, false, 0);
    let mut asks = reading.wide;
    asks.extend(reading.narrow);
    asks.truncate(ASKS_MAX);
    (asks, reading.swept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grep(q: &str, at: &str) -> Ask {
        Ask { kind: Kind::Grep, q: q.into(), at: at.into() }
    }
    fn glob(q: &str, at: &str) -> Ask {
        Ask { kind: Kind::Glob, q: q.into(), at: at.into() }
    }
    fn read(file: &str) -> Ask {
        Ask { kind: Kind::Read, q: file.into(), at: file.rsplit_once('/').map_or("", |p| p.0).into() }
    }
    fn check(rows: &[(&str, Vec<Ask>, bool)]) {
        for (cmd, asks, wide) in rows {
            let (got, swept) = asks_from_shell(cmd, "/r");
            assert_eq!((got, !swept.is_empty()), (asks.clone(), *wide), "{cmd}");
        }
    }

    #[test]
    fn bash_rg_and_find_are_parsed() {
        check(&[
            ("rg -n save_user app/", vec![grep("save_user", "/r/app")], true),
            ("grep -rn -e 'load' --include=*.py .", vec![grep("load", "/r")], true),
            ("cd src && git grep -n Handle", vec![grep("Handle", "/r/src")], true),
            ("find . -name '*store*'", vec![glob("*store*", "/r")], true),
            ("cat app/store.py", vec![read("/r/app/store.py")], false),
            ("sed -n '1,40p' app/main.py | head", vec![read("/r/app/main.py")], false),
            ("cd /other && rg save", vec![grep("save", "/other")], true),
            ("grep -rn x /etc", vec![grep("x", "/etc")], true),
        ]);
    }

    #[test]
    fn pipeline_grep_is_ignored() {
        check(&[
            ("ps aux | grep python", vec![], false),
            ("echo \"grep x\"", vec![], false),
            ("cat > a <<'EOF'\ngrep -rn x .\nEOF\nls", vec![], false),
            ("ssh h 'grep -rn x .'", vec![], false),
            ("ssh -o X=1 root@h \"rg foo\" ; ls", vec![], false),
            ("git log --oneline | rg fix", vec![], false),
            ("ls | grep -v x | wc -l", vec![], false),
        ]);
    }

    #[test]
    fn words_wrappers_and_options_are_read() {
        let run = |piped, words: &[&str]| Step::Run(piped, words.iter().map(|w| w.to_string()).collect());
        assert_eq!(
            simple_commands("a 'b c' \"d \\\"e\" f\\ g >out 2>&1 < in | h; i && j || (k)\n# l\nm"),
            [
                run(false, &["a", "b c", "d \"e", "f g", "in"]),
                run(true, &["h"]),
                run(false, &["i"]),
                run(false, &["j"]),
                Step::Open,
                run(false, &["k"]),
                Step::Close,
                run(false, &["m"]),
            ]
        );
        check(&[
            ("FOO=1 timeout 10 rg -t py -g '!x' -A 3 'def save' 2>/dev/null", vec![grep("def save", "/r")], true),
            ("git -C /w --no-pager grep -nI -e Handle -- src", vec![grep("Handle", "/w/src")], true),
            ("rg --files -g '*store*'", vec![glob("*store*", "/r")], true),
            ("rg --files | grep store", vec![glob("", "/r")], true),
            ("find /usr/include -type f -name x", vec![glob("x", "/usr/include")], true),
            ("find app -not -name '*.pyc' -name '*.py' -exec grep -n save {} \\;",vec![glob("*.py", "/r/app"), grep("save", "/r/app")], true),
            ("find /w -name '*.h' | xargs -0 grep -n foo", vec![glob("*.h", "/w"), grep("foo", "/w")], true),
            ("for f in a b; do grep -n x \"$f\"; done", vec![], false),
            ("cat \"$HOME_DIR/x.py\"", vec![], false),
            ("head -n 40 a.py b.py > out.txt", vec![read("/r/a.py"), read("/r/b.py")], false),
            ("cat a.py && rg save lib", vec![grep("save", "/r/lib"), read("/r/a.py")], true),
            ("grep save app/store.py", vec![grep("save", "/r/app")], false),
            ("awk -F: '{print $1}' conf/a.txt", vec![read("/r/conf/a.txt")], false),
            ("cd \"$X\" && rg save", vec![], false),
            ("(cd lib; rg a) && rg b", vec![grep("a", "/r/lib"), grep("b", "/r")], true),
            ("bash -lc 'cd lib && rg a'; cat x.py", vec![grep("a", "/r/lib"), read("/r/x.py")], true),
            ("case x in a) cd lib;; esac; rg a", vec![grep("a", "/r/lib")], true),
        ]);
    }

    #[test]
    fn a_search_in_one_existing_file_is_not_wide() {
        let dir = std::env::temp_dir().join(format!("code-lanes-shell-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("app")).expect("폴더");
        std::fs::write(dir.join("app/store.py"), "x\n").expect("파일");
        let root = dir.to_string_lossy().into_owned();
        for cmd in ["rg -n save app/store.py", "grep -rn save app/store.py", "find app/store.py -newer x"] {
            let (asks, swept) = asks_from_shell(cmd, &root);
            assert!(swept.is_empty(), "{cmd}");
            assert_eq!(asks.first().map(|a| a.at.clone()), Some(format!("{root}/app")), "{cmd}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
