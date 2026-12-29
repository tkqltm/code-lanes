//! 경로 → 자리(층 · 모듈 · 흐름 원) 규칙 — match · classify · locate · locate_flow(규칙 파일).

use crate::i18n::trf;
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;

pub const FLOW_ID: &str = "flow:";

/// 규칙 파일이 적는 정규식 하나가 메모리에서 차지할 윗선 — 받은 저장소의 `\w{1000}` 같은 틀 몇 개가 서버의 메모리를 다 쓰지 않게
const PATTERN_MAX: usize = 1 << 20;

/// 규칙 파일이 적은 정규식(skip_re · aside)을 짓는다. 너무 큰 것은 잘못으로 돌려준다
pub fn pattern(text: &str) -> Result<Regex, regex::Error> {
    regex::RegexBuilder::new(text).size_limit(PATTERN_MAX).build()
}

/// fnmatch.fnmatchcase — `*` · `?` · `[…]`. 지은 틀을 쥐지 않고 그 자리에서 견준다: 규칙 파일이 틀을 수만 개 적어도 메모리가 늘지 않는다
pub fn fnmatch(seg: &str, want: &str) -> bool {
    let (mut left, mut want) = (seg, want);
    let mut star: Option<(&str, &str)> = None; // 마지막 `*` 뒤의 틀 · 그 `*` 뒤로 남긴 글
    loop {
        if let Some(rest) = want.strip_prefix('*') {
            star = Some((rest, left));
            want = rest;
            continue;
        }
        let Some(c) = left.chars().next() else { return want.is_empty() };
        if let Some(rest) = one_char(c, want) {
            (left, want) = (&left[c.len_utf8()..], rest);
            continue;
        }
        // 어긋났다 — 마지막 `*` 이 한 글자 더 삼키고 다시 견준다
        let Some((after, kept)) = star else { return false };
        let mut kept = kept.chars();
        kept.next();
        (left, want) = (kept.as_str(), after);
        star = Some((after, left));
    }
}

/// 글자 하나를 틀의 앞(`*` 이 아닌 것) 하나와 견준다 — 맞으면 남은 틀
fn one_char(c: char, want: &str) -> Option<&str> {
    let mut rest = want.chars();
    let first = rest.next()?;
    let rest = rest.as_str();
    if first == '[' {
        // 닫는 괄호가 없으면 `[` 는 글자다. 맨 앞(또는 `!` 바로 뒤)의 `]` 도 글자다
        let body = rest.strip_prefix('!').unwrap_or(rest);
        let from = usize::from(body.starts_with(']'));
        if let Some(end) = body[from..].find(']').map(|i| i + from) {
            let not = body.len() < rest.len();
            return (among(c, &body[..end]) != not).then_some(&body[end + 1..]);
        }
    }
    (first == '?' || first == c).then_some(rest)
}

/// `[…]` 안에 그 글자가 있나 — `a-z` 는 사이의 글자 전부
fn among(c: char, body: &str) -> bool {
    let all: Vec<char> = body.chars().collect();
    let mut i = 0;
    while i < all.len() {
        let to = if i + 2 < all.len() && all[i + 1] == '-' { i + 2 } else { i };
        if (all[i]..=all[to]).contains(&c) {
            return true;
        }
        i = to + 1;
    }
    false
}

/// 틀이 경로 조각에 맞으면 틀 조각 수, 아니면 None. '/' 로 끝나면 그 폴더 아래 전부.
pub fn match_(pattern: &str, segs: &[&str]) -> Option<usize> {
    if pattern.is_empty() {
        return Some(0);
    }
    // 경로마다 · 규칙마다 불리므로 조각 목록을 새로 잡지 않고 두 번 훑는다
    let body = pattern.trim_end_matches('/');
    let n = body.split('/').count();
    let fits = if pattern.ends_with('/') { segs.len() > n } else { segs.len() == n };
    let same = |(want, seg): (&str, &&str)| if want.contains(['*', '?', '[']) { fnmatch(seg, want) } else { want == *seg };
    (fits && body.split('/').zip(segs).all(same)).then_some(n)
}

/// 규칙의 match — 틀 하나이거나 틀 목록.
pub fn patterns(rule: &Value) -> Vec<&str> {
    each_pattern(rule).collect()
}

/// patterns 를 목록 없이 차례로.
fn each_pattern(rule: &Value) -> impl Iterator<Item = &str> {
    let (many, one) = match &rule["match"] {
        Value::Array(items) => (items.as_slice(), None),
        one => (&[][..], one.as_str()),
    };
    many.iter().filter_map(Value::as_str).chain(one)
}

pub fn matches_any(rule: &Value, segs: &[&str]) -> bool {
    each_pattern(rule).any(|p| match_(p, segs).is_some())
}

#[derive(Debug, Default, PartialEq)]
pub struct Class {
    /// 맞은 규칙 차례(맞는 규칙이 없으면 규칙 수)
    pub index: usize,
    pub tool: Option<String>,
    pub skip: bool,
    pub layer: Option<String>,
    pub key: String,
    /// 원 이름표 · 틀(지도 만들기만 쓴다)
    pub label: String,
    pub prefix: String,
}

/// os.path.splitext 의 앞쪽 — 앞머리 점만 있는 이름은 그대로.
fn stem(name: &str) -> &str {
    match name.rfind('.') {
        Some(at) if name[..at].chars().any(|c| c != '.') => &name[..at],
        _ => name,
    }
}

/// 경로 → 자리. 규칙은 처음 맞는 하나.
pub fn classify(rules: &Value, default_layer: Option<&str>, rel: &str) -> Class {
    let segs: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    let all = rules.as_array().map_or(&[][..], Vec::as_slice);
    for (index, rule) in all.iter().enumerate() {
        let Some((n, pattern)) = each_pattern(rule).find_map(|p| match_(p, &segs).map(|n| (n, p))) else { continue };
        if let Some(tool) = rule.get("tool") {
            return Class { index, tool: Some(tool.as_str().unwrap_or("").to_string()), ..Class::default() };
        }
        if rule["skip"].as_bool() == Some(true) {
            return Class { index, skip: true, ..Class::default() };
        }
        let mut key = rule.get("module").or(rule.get("node")).and_then(Value::as_str).unwrap_or("").to_string();
        let mut label = rule["label"].as_str().unwrap_or("").to_string();
        let mut prefix = pattern.to_string();
        let split = rule["split"].as_str().unwrap_or("");
        if !key.is_empty() && !split.is_empty() && segs.len() > n && (split == "file" || segs.len() > n + 1) {
            let child = if segs.len() == n + 1 { stem(segs[n]) } else { segs[n] };
            prefix = segs[..n + 1].join("/") + if segs.len() > n + 1 { "/" } else { "" };
            key = format!("{key}/{child}");
            label = rule["names"][child].as_str().unwrap_or(child).to_string();
        } else if !key.is_empty() && !split.is_empty() {
            prefix = segs[..n].join("/") + "/*"; // 나눈 폴더 바로 아래 파일만 담는 모듈
        }
        let layer = rule.get("layer").or(rule.get("stage")).and_then(Value::as_str).map(String::from);
        return Class { index, layer, key, label, prefix, ..Class::default() };
    }
    Class { index: all.len(), layer: default_layer.map(String::from), ..Class::default() }
}

/// 폴더 자리를 볼 때 그 폴더 바로 아래 '파일' 자리에 넣는 조각(실제 경로에는 없는 글자 — build_map.SENTINEL).
pub const SENTINEL: &str = "\u{0}";

/// 폴더 segs 가 여러 규칙(모듈)에 걸치는가 → (걸침, 걸친 층들). c = 그 폴더 바로 아래 파일 자리의 classify 결과(build_map.spanned).
fn spanned(rules: &Value, c: &Class, segs: &[&str]) -> (bool, Vec<String>) {
    let all = rules.as_array().map_or(&[][..], Vec::as_slice);
    let mut layers = vec![c.layer.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| "tools".into())];
    let mut spans = false;
    for earlier in &all[..c.index.min(all.len())] {
        for pattern in patterns(earlier) {
            let parts: Vec<&str> = pattern.split('/').filter(|p| !p.is_empty()).collect();
            // 이 폴더 아래 일부를 먼저 가져가는 규칙이 있으면 여러 모듈에 걸친다
            if parts.len() > segs.len() && segs.iter().zip(&parts).all(|(seg, want)| fnmatch(seg, want)) {
                let layer = earlier.get("layer").or(earlier.get("stage")).and_then(Value::as_str).filter(|l| !l.is_empty()).unwrap_or("tools");
                if !layers.iter().any(|l| l == layer) {
                    layers.push(layer.to_string());
                }
                spans = true;
            }
        }
    }
    if let Some(rule) = all.get(c.index).filter(|r| r["split"].as_str().is_some_and(|s| !s.is_empty())) {
        let mut probe: Vec<&str> = segs.to_vec();
        probe.push(SENTINEL);
        if patterns(rule).iter().any(|p| match_(p, &probe) == Some(segs.len())) {
            spans = true; // 모듈마다 나눈 폴더 그 자체
        }
    }
    (spans, layers)
}

/// 흐름에서 빼는 틀(flow.skip_re)과, 그 틀에 걸려도 규칙이 이름을 대어 앉힌 자리(flow.skip_named — 손 지도의 기본 틀에서만 생긴다).
/// `build/` 라는 이름의 진짜 코드 폴더를 규칙이 적었는데 기본 틀이 말없이 빼 버리지 않게.
pub struct Skip {
    re: Option<Regex>,
    named: Vec<String>,
}

impl Skip {
    pub fn of(flow: &Value) -> Skip {
        let re = flow["skip_re"].as_str().filter(|x| !x.is_empty()).and_then(|x| pattern(x).ok());
        Skip { re, named: flow["skip_named"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect() }
    }

    pub fn hit(&self, rel: &str) -> bool {
        let Some(re) = self.re.as_ref().filter(|r| r.is_match(rel)) else { return false };
        if self.named.is_empty() {
            return true;
        }
        // 이름을 댄 폴더 아래는 그 폴더 안의 길만 본다 — `build/` 를 앉혀도 `build/tests/` 는 시험이다
        let segs: Vec<&str> = rel.split('/').collect();
        self.named.iter().filter_map(|p| match_(p, &segs)).max().is_none_or(|n| re.is_match(&segs[n..].join("/")))
    }
}

/// 한 저장소의 규칙(규칙 파일의 그 저장소 칸).
pub struct Conf {
    pub raw: Value,
    skip: Skip,
    /// 올릴 때마다 다른 번호 — 이 규칙으로 정한 자리를 기억해 둔 곳(maps::PlaceMemo)이 규칙이 바뀐 것을 알아본다
    pub uid: u64,
}

impl Conf {
    pub fn load(layers: &Value, repo: &str) -> Result<Conf, String> {
        let raw = layers.get(repo).cloned().ok_or_else(|| trf("규칙에 {} 없음", &[&repo]))?;
        if let Some(text) = raw["flow"]["skip_re"].as_str().filter(|s| !s.is_empty()) {
            pattern(text).map_err(|e| format!("{repo} flow.skip_re: {e}"))?;
        }
        let skip = Skip::of(&raw["flow"]);
        static UIDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Ok(Conf { raw, skip, uid: UIDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) })
    }

    /// 경로 → 모듈 id(도구면 도구 id). 지도에 없는 모듈은 그 층의 그 밖 파일 모듈, 그것도 없으면 None(build_map.locate).
    pub fn locate(&self, node_ids: &HashSet<String>, rel: &str) -> Option<String> {
        let c = classify(&self.raw["rules"], self.raw["default_layer"].as_str(), rel);
        if c.tool.is_some() {
            return c.tool;
        }
        let layer = c.layer?;
        let key = if c.key.is_empty() { "etc" } else { &c.key };
        [format!("{layer}:{key}"), format!("{layer}:etc")].into_iter().find(|nid| node_ids.contains(nid))
    }

    /// 경로 → (모듈 id, 층 id). 도구는 (도구 id, 'tools'). 폴더는 그 폴더 바로 아래 파일 자리로 보되, 여러 규칙(모듈)에 걸치면
    /// 모듈을 비우고 걸친 층이 하나면 그 층만, 아니면 둘 다 비운다(build_map.locate).
    pub fn place(&self, node_ids: &HashSet<String>, rel: &str, is_dir: bool) -> (Option<String>, Option<String>) {
        let segs: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
        let probe = if is_dir { format!("{}/{SENTINEL}", segs.join("/")).trim_start_matches('/').to_string() } else { rel.to_string() };
        let c = classify(&self.raw["rules"], self.raw["default_layer"].as_str(), &probe);
        if is_dir {
            let (spans, layers) = spanned(&self.raw["rules"], &c, &segs);
            if spans {
                return (None, if layers.len() == 1 { layers.into_iter().next() } else { None });
            }
        }
        if let Some(tool) = c.tool {
            return (Some(tool), Some("tools".into()));
        }
        let Some(layer) = c.layer else { return (None, None) };
        let key = if c.key.is_empty() { "etc" } else { &c.key };
        let found = [format!("{layer}:{key}"), format!("{layer}:etc")].into_iter().find(|nid| node_ids.contains(nid));
        (found, Some(layer))
    }

    /// 경로 → 그 파일이 돌거나 닿는 실행 자리 상자 id 목록(places.attach). 폴더는 그 폴더 바로 아래 파일 자리로(build_map.boxes_of).
    pub fn boxes_of(&self, rel: &str, is_dir: bool) -> Vec<String> {
        let mut segs: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
        if rel.is_empty() {
            return Vec::new();
        }
        if is_dir {
            segs.push(SENTINEL);
        }
        let mut out: Vec<String> = Vec::new();
        for rule in self.raw["places"]["attach"].as_array().into_iter().flatten() {
            let bx = rule["box"].as_str().unwrap_or("").to_string();
            if !out.contains(&bx) && matches_any(rule, &segs) {
                out.push(bx);
            }
        }
        out
    }

    /// 폴더 → 그 폴더가 흐름 원 하나 안일 때만 그 원(여러 원에 걸치면 빈 목록).
    pub fn locate_flow_dir(&self, flow_ids: Option<&HashSet<String>>, rel: &str) -> Vec<String> {
        let flow = &self.raw["flow"];
        if !flow.is_object() || rel.is_empty() {
            return Vec::new();
        }
        let segs: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
        let probe = format!("{}/{SENTINEL}", segs.join("/"));
        let c = classify(&flow["rules"], None, probe.trim_start_matches('/'));
        let layer = match (&c.tool, c.skip, c.layer.as_deref().filter(|l| !l.is_empty())) {
            (None, false, Some(layer)) if !spanned(&flow["rules"], &c, &segs).0 => layer.to_string(),
            _ => return Vec::new(),
        };
        self.resolve(flow_ids, vec![format!("{FLOW_ID}{layer}:{}", c.key)])
    }

    fn resolve(&self, flow_ids: Option<&HashSet<String>>, out: Vec<String>) -> Vec<String> {
        let mut resolved: Vec<String> = Vec::new();
        for nid in out {
            let known = |id: &str| flow_ids.is_none_or(|ids| ids.contains(id));
            // 그래프를 다시 만들기 전의 새 파일도 위 흐름 원으로
            let pick = if known(&nid) { Some(nid) } else { nid.rsplit_once('/').map(|(up, _)| up.to_string()).filter(|up| known(up)) };
            if let Some(pick) = pick.filter(|p| !resolved.contains(p)) {
                resolved.push(pick);
            }
        }
        resolved
    }

    /// 경로 → 흐름 원 id 목록(첫째 = 규칙으로 정한 원, 그 뒤 = also · 함수로 나눈 원). 흐름 밖이면 빈 목록(build_map.locate_flow, 파일만).
    pub fn locate_flow(&self, flow_ids: Option<&HashSet<String>>, rel: &str) -> Vec<String> {
        let mut out = self.locate_flow_rest(flow_ids, rel);
        let split = |part: &&Value| !rel.is_empty() && part["file"] == rel;
        let circles = self.raw["flow"]["parts"].as_array().into_iter().flatten().filter(split).map(|p| format!("{FLOW_ID}{}:{}", p["stage"].as_str().unwrap_or(""), p["node"].as_str().unwrap_or("")));
        for nid in self.resolve(flow_ids, circles.collect()) {
            if !out.contains(&nid) {
                out.push(nid);
            }
        }
        out
    }

    /// locate_flow 에서 함수로 나눈 원(flow.parts)을 뺀 것 — 나눈 파일에서 따로 적지 않은 함수들의 자리
    pub fn locate_flow_rest(&self, flow_ids: Option<&HashSet<String>>, rel: &str) -> Vec<String> {
        let flow = &self.raw["flow"];
        if !flow.is_object() || rel.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if !self.skip.hit(rel) {
            let c = classify(&flow["rules"], None, rel);
            if let (false, None, Some(layer)) = (c.skip, &c.tool, c.layer.as_deref().filter(|l| !l.is_empty())) {
                out.push(format!("{FLOW_ID}{layer}:{}", c.key));
            }
        }
        let segs: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
        for entry in flow["also"].as_array().into_iter().flatten() {
            let nid = format!("{FLOW_ID}{}", entry["node"].as_str().unwrap_or(""));
            if matches_any(entry, &segs) && !out.contains(&nid) {
                out.push(nid);
            }
        }
        self.resolve(flow_ids, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn match_counts_pattern_parts_and_folder_patterns_need_something_below() {
        assert_eq!(match_("", &["a"]), Some(0));
        assert_eq!(match_("src/pages/", &["src", "pages", "a.ts"]), Some(2));
        assert_eq!(match_("src/pages/", &["src", "pages"]), None);
        assert_eq!(match_("apps/*/views/", &["apps", "shop", "views", "cart.py"]), Some(3));
        assert_eq!(match_("a/*.p?", &["a", "x.py"]), Some(2));
        assert_eq!(match_("a/[!x]*.py", &["a", "x.py"]), None);
        assert_eq!(match_("a/b", &["a", "b", "c"]), None);
    }

    /// 파이썬 fnmatch.fnmatchcase 와 같은 답 — 맨 앞의 `]` · 안 닫힌 `[` · 글자로 쓴 `^` · 여러 `*`
    #[test]
    fn fnmatch_answers_as_python_does() {
        for (want, yes, no) in [
            ("*", "", ""), ("a*c*e", "abcde", "abcd"), ("*.spec.?s", "a.b.spec.ts", "a.spec.s"), ("*ab", "aab", "aba"), ("[a-c]x", "bx", "dx"), ("[!a-c]x", "dx", "bx"),
            ("[]a]", "]", "b"), ("[!]a]", "b", "]"), ("[^a]", "^", "b"), ("[a-]", "-", "b"), ("[ab", "[ab", "a"), ("[[]x", "[x", "x"), ("a.c", "a.c", "abc"), ("한?", "한글", "한"), ("a\\b", "a\\b", "ab"),
        ] {
            assert!(fnmatch(yes, want), "{want} {yes}");
            assert!(no.is_empty() || !fnmatch(no, want), "{want} {no}");
        }
        let begun = std::time::Instant::now();
        assert!(!fnmatch(&"a".repeat(4000), &format!("{}b", "*a".repeat(500))));
        assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
    }

    #[test]
    fn a_pattern_that_grows_too_big_is_refused() {
        assert!(pattern("(?:^|/)(?:tests?|vendor)/").is_ok() && pattern("\\w{1000}").is_err());
        assert!(Conf::load(&json!({"r": {"flow": {"skip_re": "\\w{1000}"}}}), "r").is_err());
    }

    #[test]
    fn classify_splits_by_child_and_locate_falls_back_to_etc() {
        let layers = json!({"r": {"default_layer": "common",
            "rules": [{"match": "scripts/", "tool": "tool:scripts"},
                      {"match": "src/pages/", "layer": "screen", "module": "pages", "split": "dir"},
                      {"match": "src/api/", "layer": "client", "module": "api", "split": "file"},
                      {"match": "jobs/*/", "layer": "work", "module": "job"}],
            "flow": {"skip_re": "(?:^|/)tests?/", "rules": [{"match": "x/tests/skipme/", "skip": true},
                     {"match": "jobs/*/", "stage": "work", "node": "job"}, {"match": "feed/", "stage": "collect", "node": ""}],
                     "also": [{"node": "order:queue", "match": ["jobs/mail/a.py"]}]}}});
        let conf = Conf::load(&layers, "r").expect("conf");
        let class = |rel| classify(&conf.raw["rules"], Some("common"), rel);
        assert_eq!(class("scripts/a.sh").tool.as_deref(), Some("tool:scripts"));
        assert_eq!(class("src/pages/vm/tabs/A.tsx").key, "pages/vm");
        assert_eq!(class("src/pages/A.tsx").key, "pages");
        assert_eq!(class("src/api/vms.test.ts").key, "api/vms.test");
        assert_eq!(class("README.md"), Class { index: 4, layer: Some("common".into()), ..Class::default() });
        let ids: HashSet<String> = ["screen:pages/vm", "screen:etc", "common:etc"].iter().map(|s| s.to_string()).collect();
        assert_eq!(conf.locate(&ids, "src/pages/vm/A.tsx").as_deref(), Some("screen:pages/vm"));
        assert_eq!(conf.locate(&ids, "src/pages/host/A.tsx").as_deref(), Some("screen:etc"));
        assert_eq!(conf.locate(&ids, "src/api/a.ts"), None);
        assert_eq!(conf.locate(&ids, "README.md").as_deref(), Some("common:etc"));
        // 폴더: 모듈마다 나눈 폴더 그 자체는 여러 모듈에 걸친다 · 한 모듈 안 폴더는 그 모듈
        assert_eq!(conf.place(&ids, "src/pages", true), (None, Some("screen".to_string())));
        assert_eq!(conf.place(&ids, "src/pages/vm/tabs", true), (Some("screen:pages/vm".to_string()), Some("screen".to_string())));
        assert_eq!(conf.place(&ids, "src", true), (None, None));
        assert_eq!(conf.place(&ids, "scripts/x", true), (Some("tool:scripts".to_string()), Some("tools".to_string())));
        let flows: HashSet<String> = ["flow:order:queue", "flow:work:job"].iter().map(|s| s.to_string()).collect();
        assert_eq!(conf.locate_flow(Some(&flows), "jobs/mail/a.py"), ["flow:work:job", "flow:order:queue"]);
        assert_eq!(conf.locate_flow(Some(&flows), "jobs/new/a.py"), ["flow:work:job"]);
        assert!(conf.locate_flow(Some(&flows), "jobs/mail/tests/a.py").is_empty());
        assert!(conf.locate_flow(Some(&flows), "feed/a.rs").is_empty());
        assert_eq!(conf.locate_flow(None, "feed/a.rs"), ["flow:collect:"]);
        assert_eq!((stem(".bashrc"), stem("a.tar.gz"), stem("x")), (".bashrc", "a.tar", "x"));
    }
}
