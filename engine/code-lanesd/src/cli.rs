//! 찾기 명령(code-lanes find · file · node · stage · sym · field · impact)을 서버 안에서 돌린다(/api/cli).
//! 글 출력은 파이썬 판과 줄 하나까지 같다(parity). 쓰는 법 글은 argparse 가 내던 것을 그대로 둔다(교체 뒤 이름만 바꾼다).

use crate::i18n::{self, tr, trf, Lang};
use crate::index::truthy;
use crate::maps::{self, Loaded, Maps};
use crate::rules::fnmatch;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 저장소 목록(이름 순 — 파이썬 판이 내던 차례).
fn all_repos() -> Vec<&'static str> {
    let mut all = maps::repos().to_vec();
    all.sort_unstable();
    all
}
const LIMIT: usize = 60; // 줄 글 상한(--all 이면 없음)
const EACH: usize = 10; // 목록마다 싣는 수
const NAMES: usize = 30; // file 의 안의 이름 수
const ALL: usize = 5000; // --all 일 때 서버에 묻는 수
const WIDE: usize = 100; // 이름 · 파일을 한 줄에 이어 쓸 때 줄 너비
fn how_guess() -> String {
    tr(" (이름으로 이음)")
}
fn how_use() -> String {
    tr(" (씀 — new · 타입 · 물려받음 · 가져옴)")
}
const TOP_USAGE: &str = "usage: code-lanes [-h] {find,file,node,stage,sym,field,impact,trace} ...\n";
const COMMANDS: [(&str, &str); 8] =
    [("find", "words"), ("file", "path"), ("node", "id"), ("stage", "key"), ("sym", "name"), ("field", "name"), ("impact", "files"), ("trace", "name")];

pub struct Fail(String);
type Res<T> = Result<T, Fail>;

/// 서버 안 API 부름 — (길, 질의) → (상태, 본문). code_lanes_cli.get 의 서버 안 판.
pub type Api<'a> = &'a dyn Fn(&str, &[(&str, String)]) -> (u16, Vec<u8>);

pub struct Cli<'a> {
    pub api: Api<'a>,
    pub maps: &'a Maps,
    /// 부른 쪽 폴더(없으면 서버가 도는 폴더)
    pub cwd: String,
    /// 새 방식 — 부른 폴더가 든 프로젝트(등록 id, 뿌리). 옛 방식은 None.
    pub project: Option<(&'static str, PathBuf)>,
    /// 답의 언어 — 새 방식은 부른 쪽이 정하고(없으면 서버 기본), 옛 방식은 늘 한국어
    pub lang: Lang,
}

fn short(repo: &str) -> &str {
    repo
}

fn alias(arg: &str) -> &str {
    arg
}

fn tag(repos: &[String], repo: &str) -> String {
    if repos.len() > 1 { format!("[{}] ", short(repo)) } else { String::new() }
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

fn num(v: &Value, key: &str) -> i64 {
    v[key].as_i64().unwrap_or(0)
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

/// 파이썬 '%s' — None · True · False, 글은 그대로.
fn py(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// `x or "?"` 꼴 — 빈 값이면 대신 글.
fn or(v: &Value, other: &str) -> String {
    if truthy(v) { py(v) } else { other.to_string() }
}

fn lang(v: &Value) -> String {
    match v.as_str() {
        Some("py") => tr("파이썬"),
        Some("rs") => "Rust".into(),
        Some("sh") => tr("셸"),
        Some("ps") => "PowerShell".into(),
        Some("json") => "JSON".into(),
        _ => py(v),
    }
}

fn site_how(v: &Value) -> String {
    match v.as_str().unwrap_or("") {
        "struct" => tr("구조체 칸"),
        "literal" => tr("구조체 값"),
        "assign" => tr("칸에 넣기"),
        "json" => tr("json! 열쇠"),
        "insert" => tr("넣기"),
        "dict" => tr("사전 열쇠"),
        "index" => tr("[열쇠]"),
        "get" => ".get".to_string(),
        "in" => tr("견줌"),
        "view" => tr("보기 칸"),
        "marker" => tr("표지"),
        "data" => tr("자료 파일"),
        "hash" => tr("해시 열쇠"),
        "print" => tr("찍는 열쇠"),
        _ => py(v),
    }
}

fn test_how(v: &Value) -> String {
    match v.as_str().unwrap_or("") {
        "guess" => how_guess(),
        "ref" => tr(" (가져옴 · 참조)"),
        "name" => tr(" (이름만 적음)"),
        "file" => tr(" (파일을 읽음 · 돌림)"),
        _ => String::new(),
    }
}

const AUTO: &str = "(자동 초안)"; // i18n:data — draft.rs 가 층 · 원 설명 끝에 붙이는 표시(지도 자료)

/// 사람에게 보이는 이름 — 영어 판에서만, 서버가 지도 자료에 넣어 둔 말(자동 초안의 층 · 원 이름, 그 밖 파일, 부름 선)을 옮긴다.
/// web/app.js 의 localMap · draftName 과 같은 규칙이다: 사람이 규칙에 적은 이름과 폴더 · 파일 · 함수 이름은 그대로 두고,
/// 자동 초안(층 설명이 `(자동 초안)` 으로 끝남)일 때만 초안이 붙인 말을 옮긴다. 지도 자료는 건드리지 않고 읽어 온 사본에서만 바꾼다.
#[derive(Clone, Copy)]
struct Local {
    en: bool,
    draft: bool,
    stages: usize,
}

thread_local! {
    /// `--json` 으로 묻는 동안 — 서버 답을 그대로 내야 하므로 이름을 옮기지 않는다
    static RAW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `RAW` 를 이 물음 동안만 켠다
struct Raw;

impl Raw {
    fn on(json: bool) -> Raw {
        RAW.with(|r| r.set(json));
        Raw
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        RAW.with(|r| r.set(false));
    }
}

impl Local {
    /// 서버가 지도 자료에 넣은 낱말 → 영어(영어 표는 `tr` 열쇠로 한 곳에 있다)
    fn word(p: &str) -> Option<String> {
        Some(match p {
            "들머리" => tr("들머리"), // i18n:data
            "바탕" => tr("바탕"), // i18n:data
            "받은 것" => tr("받은 것"), // i18n:data
            "빌드 폴더" => tr("빌드 폴더"), // i18n:data
            "시험" => tr("시험"), // i18n:data
            "맨 위 파일" => tr("맨 위 파일"), // i18n:data
            "그 밖 파일" => tr("그 밖 파일"), // i18n:data
            "부름" => tr("부름"), // i18n:data
            "빌드 선언" => tr("빌드 선언"), // i18n:data
            "도구 · 문서 코드" => tr("도구 · 문서 코드"), // i18n:data
            _ => return Local::role(p),
        })
    }

    /// 단계의 구실 말(draft.rs ROLES) → 영어. web/app.js 의 DRAFT 표와 같은 낱말이다
    fn role(p: &str) -> Option<String> {
        Some(match p {
            "명령줄" => tr("명령줄"), // i18n:data
            "요청 받기" => tr("요청 받기"), // i18n:data
            "화면" => tr("화면"), // i18n:data
            "도메인" => tr("도메인"), // i18n:data
            "핵심" => tr("핵심"), // i18n:data
            "자료" => tr("자료"), // i18n:data
            "확장" => tr("확장"), // i18n:data
            "관리" => tr("관리"), // i18n:data
            "설정" => tr("설정"), // i18n:data
            "공용" => tr("공용"), // i18n:data
            "예제" => tr("예제"), // i18n:data
            "스크립트" => tr("스크립트"), // i18n:data
            _ => return None,
        })
    }

    fn of(maps: &Maps, repo: &str) -> Local {
        if i18n::current() != Lang::En || RAW.with(std::cell::Cell::get) {
            return Local { en: false, draft: false, stages: 0 };
        }
        let Some(map) = maps.get(repo) else { return Local { en: true, draft: false, stages: 0 } };
        let stages = list(&map.payload["flow"], "stages");
        Local { en: true, draft: stages.iter().any(|st| s(st, "desc").ends_with(AUTO)), stages: stages.len() }
    }

    /// 이름 조각 하나 — 초안이 붙인 `맨 위 파일` · `… 외 N` 만 옮긴다
    fn part(p: &str) -> String {
        if let Some((head, n)) = p.rsplit_once(" 외 ").filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) { // i18n:data
            return format!("{} +{n}", Local::part(head));
        }
        if p == "맨 위 파일" { // i18n:data
            return Local::word(p).unwrap_or_default();
        }
        p.to_string()
    }

    /// 원 이름 — 흐름에서 뺀 파일의 원(id 가 `단계:+…`)은 사람이 다듬은 지도에도 있고 이름은 늘 서버가 붙인다
    fn name(&self, id: &str, label: &str) -> String {
        if !self.en {
            return label.to_string();
        }
        if let Some(word) = id.contains(":+").then(|| Local::word(label)).flatten() {
            return word;
        }
        if label == "그 밖 파일" { // i18n:data
            return Local::word(label).unwrap_or_default();
        }
        if self.draft { label.split(" · ").map(Local::part).collect::<Vec<_>>().join(" · ") } else { label.to_string() }
    }

    /// 층 이름 — 번호 · 첫 층의 들머리 · 끝 층의 바탕 · 구실 말 · 이름 조각
    fn stage(&self, label: &str, index: usize) -> String {
        if !self.en || !self.draft {
            return label.to_string();
        }
        if let Some(n) = label.strip_suffix('층').filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) { // i18n:data
            return trf("{}층", &[&n]);
        }
        let parts: Vec<&str> = label.split(" · ").collect();
        let role = (index == 0 && parts[0] == "들머리") || (index + 1 == self.stages && parts[0] == "바탕"); // i18n:data
        parts.iter().enumerate().map(|(j, p)| if role && j == 0 { Local::word(p).unwrap_or_else(|| p.to_string()) } else { Local::role(p).unwrap_or_else(|| Local::part(p)) }).collect::<Vec<_>>().join(" · ")
    }

    /// 선 이름
    fn edge(&self, label: &str) -> String {
        if self.en && label == "부름" { Local::word(label).unwrap_or_default() } else { label.to_string() } // i18n:data
    }

    /// 서버가 준 답(찾기 · 쓰임 · 영향)의 자리 글을 옮긴다 — `stage_n` 과 `stage_label` 이 함께 든 칸, 이웃 원의 이름
    fn items(&self, v: &mut Value) {
        match v {
            Value::Object(o) => {
                if let (Some(n), Some(Value::String(label))) = (o.get("stage_n").and_then(Value::as_u64), o.get("stage_label")) {
                    let shown = self.stage(label, (n as usize).saturating_sub(1));
                    o.insert("stage_label".into(), Value::String(shown));
                    if let Some(Value::String(name)) = o.get("label") {
                        let shown = self.name(o.get("id").and_then(Value::as_str).unwrap_or(""), name);
                        o.insert("label".into(), Value::String(shown));
                    }
                }
                if let Some(Value::String(name)) = o.get("neighbors").and_then(|nb| nb.get("label")) {
                    let shown = self.name(s(&o["neighbors"], "id"), name);
                    o["neighbors"]["label"] = Value::String(shown);
                }
                o.values_mut().for_each(|child| self.items(child));
            }
            Value::Array(rows) => rows.iter_mut().for_each(|row| self.items(row)),
            _ => {}
        }
    }
}

/// 자리 → '6 판정 › 웹 · WAS 판정' 또는 '묶음 도구 스크립트' 또는 '자리 모름'.
fn place_text(item: &Value) -> String {
    let circle = |f: &Value| {
        let stage = if truthy(&f["stage_label"]) { py(&f["stage_label"]) } else { or(&f["stage"], "") };
        format!("{} {} › {}", or(&f["stage_n"], "?"), stage, if truthy(&f["label"]) { py(&f["label"]) } else { py(&f["id"]) })
    };
    let flow = list(item, "flow");
    if !flow.is_empty() {
        let most = if item["split"] == true { flow.len() } else { 1 };
        return flow.iter().take(most).map(circle).collect::<Vec<_>>().join(" | ");
    }
    let g = &item["group"];
    if truthy(g) {
        let name = if truthy(&g["label"]) { py(&g["label"]) } else { py(&g["id"]) };
        return if truthy(&g["tool"]) { trf("묶음 {}", &[&name]) } else { trf("모듈 {}", &[&name]) };
    }
    tr("자리 모름")
}

fn counts_text(item: &Value, callers: &str) -> String {
    if item.get("callers_total").is_none() {
        return String::new();
    }
    trf(" · {} {} · 시험 {}", &[&callers, &num(item, "callers_total"), &num(item, "tests_total")])
}

fn call_name(item: &Value) -> String {
    format!("{}{}", s(item, "name"), if item["kind"] == "function" { "()" } else { "" })
}

/// 낱말들을 WIDE 너비 줄로 이어 쓴다(쉼표).
fn packed(words: impl Iterator<Item = String>) -> Vec<String> {
    let (indent, mut out, mut cur) = ("    ", Vec::new(), String::new());
    for w in words {
        if !cur.is_empty() && indent.len() + cur.chars().count() + 2 + w.chars().count() > WIDE {
            out.push(format!("{indent}{cur}"));
            cur = w;
        } else if cur.is_empty() {
            cur = w;
        } else {
            cur = format!("{cur}, {w}");
        }
    }
    if !cur.is_empty() {
        out.push(format!("{indent}{cur}"));
    }
    out
}

fn more(total: i64, shown: usize, indent: &str) -> Vec<String> {
    if total > shown as i64 { vec![trf("{}… {}개 더", &[&indent, &(total - shown as i64)])] } else { Vec::new() }
}

fn lines_text(site: &Value) -> String {
    let lines: Vec<String> = match list(site, "lines") {
        [] => vec![py(&site["line"])],
        many => many.iter().map(py).collect(),
    };
    format!("{}{}", lines[..lines.len().min(6)].join(","), if lines.len() > 6 { ",…" } else { "" })
}

fn branch_text(b: &Value) -> String {
    let ahead = if truthy(&b["ahead"]) { trf(" · 커밋 {}", &[&py(&b["ahead"])]) } else { String::new() };
    let days = if b["days"].is_null() { "?".to_string() } else { py(&b["days"]) };
    let stale = if truthy(&b["stale"]) { tr(" · 오래됨") } else { String::new() };
    trf("{} · {}일 전{}{}", &[&s(b, "name"), &days, &ahead, &stale])
}

/// 파일 답의 branches → 줄들. 오래된 가지(stale)는 뒤에.
fn branch_lines(branches: &[Value]) -> Vec<String> {
    if branches.is_empty() {
        return Vec::new();
    }
    let (fresh, stale): (Vec<&Value>, Vec<&Value>) = branches.iter().partition(|b| !truthy(&b["stale"]));
    let old = if stale.is_empty() { String::new() } else { trf(" (오래된 가지 {})", &[&stale.len()]) };
    let mut out = vec![trf("  다른 가지에서 고치는 중 {}{}", &[&branches.len(), &old])];
    out.extend(fresh.iter().chain(&stale).map(|b| format!("    {}", branch_text(b))));
    out.truncate(EACH + 1); // 머리 줄 + 가지 EACH 개
    out
}

/// 파일 · 이름 답의 contracts → '자료 계약' 묶음(선이 있는 칸만).
fn contract_lines(c: &Value, indent: &str) -> Vec<String> {
    if num(c, "writes_total") == 0 && num(c, "reads_total") == 0 {
        return Vec::new();
    }
    let mut out = vec![trf("{}자료 계약 — 쓰는 칸 {} · 읽는 칸 {}", &[&indent, &num(c, "writes_total"), &num(c, "reads_total")])];
    for (side, word, arrow, peers) in [("writes", tr("쓰는 칸"), "→", "to"), ("reads", tr("읽는 칸"), "←", "from")] {
        for g in list(c, side) {
            let shown: Vec<String> = list(g, peers).iter().map(|p| format!("{}:{} ({})", s(p, "file"), py(&p["line"]), lang(&p["lang"]))).collect();
            let extra = num(g, &format!("{peers}_total")) - list(g, peers).len() as i64;
            let lines: Vec<String> = list(g, "lines").iter().take(6).map(py).collect();
            let tail = if extra > 0 { trf(" … {}개 더", &[&extra]) } else { String::new() };
            out.push(format!("{indent}  {word} {}:{} {arrow} {}{tail}", s(g, "key"), lines.join(","), shown.join(", ")));
        }
        out.extend(more(num(c, &format!("{side}_total")), list(c, side).len(), &format!("{indent}  {word} ")));
    }
    out
}

fn site_text(site: &Value) -> String {
    let val = if truthy(&site["value"]) { format!(" {}", py(&site["value"])) } else { String::new() };
    let owner = if truthy(&site["owner"]) { format!(" ({})", py(&site["owner"])) } else { String::new() };
    format!("{}:{} · {} {}{owner}{val} → {}", s(site, "file"), lines_text(site), lang(&site["lang"]), site_how(&site["how"]), place_text(site))
}

fn link_text(f: &Value) -> String {
    let parts: Vec<String> = [(tr("부름"), "calls"), (tr("가져옴"), "imports"), (tr("그 밖"), "other")].iter().filter(|(_, key)| num(f, key) != 0).map(|(word, key)| format!("{word} {}", num(f, key))).collect();
    format!("{} · {} → {}", s(f, "file"), if parts.is_empty() { "—".into() } else { parts.join(" · ") }, place_text(f))
}

/// /api/xref?path= 답 → 줄들(안의 이름 · 부르는 파일 · 이 파일이 부르는 파일 · 시험 파일 · 같은 원 파일).
fn file_sections(view: &Value, n: usize) -> Vec<String> {
    if !truthy(&view["known"]) {
        return vec![tr("  (그래프에 없는 파일 — 부름 · 시험 모름)")];
    }
    let syms = list(view, "symbols");
    let syms = &syms[..syms.len().min(NAMES.max(n))];
    let inner = num(view, "test_symbols");
    let cut = if inner != 0 { trf("(시험 함수 {} 은 뺌)", &[&inner]) } else { String::new() };
    let mut out = vec![trf("  안의 이름 {}{}", &[&num(view, "symbols_total"), &cut])];
    out.extend(packed(syms.iter().map(|x| format!("{}:{}", s(x, "name"), or(&x["line"], "?")))));
    out.extend(more(num(view, "symbols_total"), syms.len(), "    "));
    for (head, key, total, arrow) in [(tr("부르는 파일"), "in", "in_total", "←"), (tr("이 파일이 부르는 파일"), "out", "out_total", "→")] {
        out.push(format!("  {head} {}", num(view, total)));
        out.extend(list(view, key).iter().map(|f| format!("    {arrow} {}", link_text(f))));
        out.extend(more(num(view, total), list(view, key).len(), "    "));
    }
    out.push(trf("  시험 파일 {}", &[&num(view, "tests_total")]));
    out.extend(list(view, "tests").iter().map(|t| format!("    {} · {}", s(t, "file"), num(t, "n"))));
    out.extend(more(num(view, "tests_total"), list(view, "tests").len(), "    "));
    out.extend(contract_lines(&view["contracts"], "  "));
    out.extend(branch_lines(list(view, "branches")));
    let near = &view["neighbors"];
    if truthy(near) {
        let files = list(near, "files");
        let shown = &files[..files.len().min(EACH.max(n))];
        out.push(trf("  같은 원 파일 {} · {}", &[&num(near, "total"), &if truthy(&near["label"]) { py(&near["label"]) } else { py(&near["id"]) }]));
        out.extend(packed(shown.iter().map(py)));
        out.extend(more(num(near, "total"), shown.len(), "    "));
    }
    out
}

/// /api/xref?sym= 항목 하나 → 줄들. 자세히(callers)가 실린 항목은 부르는 곳 · 부르는 것 · 시험을 그 아래에.
fn sym_block(repos: &[String], repo: &str, it: &Value) -> Vec<String> {
    let head = format!("{}{}:{} · {} · {}", tag(repos, repo), s(it, "file"), or(&it["line"], "?"), call_name(it), place_text(it));
    if it.get("callers").is_none() {
        return vec![format!("{head}{}", counts_text(it, &tr("부르는 곳")))];
    }
    let how = |c: &Value| if truthy(&c["guess"]) { how_guess() } else if truthy(&c["use"]) { how_use() } else { String::new() };
    let mut out = vec![head, trf("  부르는 곳 {}", &[&num(it, "callers_total")])];
    out.extend(list(it, "callers").iter().map(|c| format!("    ← {} · {}:{}{}", call_name(c), s(c, "file"), or(&c["line"], "?"), how(c))));
    out.extend(more(num(it, "callers_total"), list(it, "callers").len(), "    "));
    out.push(trf("  부르는 것 {}", &[&num(it, "callees_total")]));
    out.extend(list(it, "callees").iter().map(|c| trf("    → {} · {}:{} (부른 줄 {}){}", &[&call_name(c), &s(c, "file"), &or(&c["line"], "?"), &or(&c["at"], "?"), &how(c)])));
    out.extend(more(num(it, "callees_total"), list(it, "callees").len(), "    "));
    out.push(trf("  시험 {}", &[&num(it, "tests_total")]));
    for t in list(it, "tests") {
        let who = if truthy(&t["name"]) { format!("{}() · ", s(t, "name")) } else { String::new() };
        out.push(format!("    ← {who}{}:{}{}", s(t, "file"), or(&t["line"], "?"), test_how(&t["how"])));
    }
    out.extend(more(num(it, "tests_total"), list(it, "tests").len(), "    "));
    out.extend(contract_lines(&it["contracts"], "  "));
    out
}

/// os.path.normpath(os.path.join(base, path))
fn norm_join(base: &str, path: &str) -> String {
    let joined = if path.starts_with('/') { path.to_string() } else { format!("{base}/{path}") };
    let mut parts: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if !matches!(parts.last(), None | Some(&"..")) {
                    parts.pop();
                } else if !joined.starts_with('/') {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    match (joined.starts_with('/'), parts.is_empty()) {
        (true, _) => format!("/{}", parts.join("/")),
        (false, true) => ".".into(),
        (false, false) => parts.join("/"),
    }
}

fn read(path: &str) -> String {
    std::fs::read(path).map(|raw| String::from_utf8_lossy(&raw).into_owned()).unwrap_or_default()
}

fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) => "/",
        Some(at) => &path[..at],
        None => "",
    }
}

/// 그 폴더가 든 git 사본 → (저장소 이름, 사본 뿌리). git 을 띄우지 않고 .git 과 config 의 url 줄을 읽는다.
fn git_repo_of(path: &str) -> (Option<&'static str>, Option<String>) {
    let mut d = norm_join("/", path);
    while !Path::new(&format!("{d}/.git")).exists() {
        if d == "/" {
            return (None, None);
        }
        d = parent(&d).to_string();
    }
    let (root, dot) = (d.clone(), format!("{d}/.git"));
    let mut common = dot.clone();
    if Path::new(&dot).is_file() {
        // 작업 사본 · 하위 모듈: 'gitdir: <경로>', 그 안 commondir 이 공용 저장소
        let text = read(&dot);
        let gitdir = text.trim().strip_prefix("gitdir:").map_or(dot.clone(), |rest| norm_join(&root, rest.trim()));
        let shared = read(&format!("{gitdir}/commondir"));
        common = if shared.trim().is_empty() { gitdir } else { norm_join(&gitdir, shared.trim()) };
    }
    let mut hint: Vec<String> = read(&format!("{common}/config")).lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| k.trim() == "url").map(|(_, v)| v.trim().to_string()).collect();
    hint.push(common);
    hint.push(root.clone());
    let hint = hint.join("\n");
    (all_repos().into_iter().find(|repo| hint.contains(repo)), Some(root))
}

/// git 한 번의 줄들. strict(새 방식)면 저장소 설정이 명령을 못 돌리게 단속하고, 단속을 못 걸면 돌리지 않는다.
fn git_lines(cwd: &str, args: &[&str], strict: bool) -> Option<Vec<String>> {
    let root = Path::new(cwd);
    let mut cmd = crate::gate::git(root);
    if strict {
        crate::gate::lock_down(&mut cmd);
        crate::gate::filter_off(root, &mut cmd).map_err(|why| eprintln!("code-lanesd: {cwd}: {why}")).ok()?;
    }
    // quotepath 를 끄지 않으면 ASCII 가 아닌 파일 이름이 따옴표 · 8진수로 나와 그 파일을 못 찾는다
    cmd.args(["-c", "core.quotepath=off"]);
    let (verb, rest) = args.split_first()?;
    // quotepath 를 끄지 않으면 ASCII 가 아닌 파일 이름이 따옴표 · 8진수로 나와 그 파일을 못 찾는다
    cmd.args(["-c", "core.quotepath=off"]);
    cmd.arg(verb);
    if strict && matches!(*verb, "diff" | "show") {
        cmd.args(crate::gate::DIFF_SAFE);
    }
    let done = cmd.args(rest).stderr(std::process::Stdio::null()).output().ok()?;
    done.status.success().then(|| String::from_utf8_lossy(&done.stdout).lines().filter(|l| !l.trim().is_empty()).map(String::from).collect())
}

/// since 뒤로 지금까지 고친 파일(뿌리 기준) — 커밋한 것 · 안 한 것 · 새로 만든 것. 모르는 커밋이면 None.
/// since 는 git 에 옵션으로 읽히지 않게 --end-of-options 뒤에 둔다.
pub(crate) fn since_files(root: &str, since: &str, strict: bool) -> Option<Vec<String>> {
    let others = |more: &[&str]| git_lines(root, &[&["ls-files"], more, &["--others", "--exclude-standard"]].concat(), strict);
    match git_lines(root, &["diff", "--name-only", "--end-of-options", since], strict) {
        Some(mut files) => {
            files.extend(others(&[]).unwrap_or_default());
            Some(files)
        }
        // 커밋이 하나도 없는 저장소에는 HEAD 가 없다 — 커밋에 안 든 파일(git add 한 것도) 모두. 새 띄우기만, 옛 명령은 전처럼 오류
        None if strict && since == "HEAD" && git_lines(root, &["rev-parse", "--verify", "--quiet", "HEAD"], strict).is_none() => others(&["--cached"]),
        None => None,
    }
}

/// 저장소 하나의 실행 흐름 지도 + 원 자세히(code_lanes_cli.Map).
struct FlowMap {
    map: Arc<Loaded>,
    six: HashMap<String, usize>,
    nodes: Vec<Value>,
    by_id: HashMap<String, usize>,
    local: Local,
}

impl FlowMap {
    fn new(maps: &Maps, repo: &str) -> Res<FlowMap> {
        let map = maps.get(repo).ok_or_else(|| Fail(trf("{} 응답 {}", &[&"/api/map", &404])))?;
        let flow = &map.payload["flow"];
        let six = list(flow, "stages").iter().enumerate().map(|(i, st)| (s(st, "id").to_string(), i)).collect();
        let mut nodes: Vec<Value> = list(flow, "nodes").iter().filter(|n| truthy(&n["id"])).cloned().collect();
        let local = Local::of(maps, repo);
        if local.en {
            // 영어 판 — 이름을 사람에게 보일 꼴로(처음 이름은 label_ko 에 두어 한국어 이름으로도 찾는다)
            for n in &mut nodes {
                let raw = s(n, "label").to_string();
                let shown = local.name(s(n, "id"), &raw);
                if shown != raw {
                    n["label_ko"] = json!(raw);
                    n["label"] = json!(shown);
                }
            }
        }
        let by_id = nodes.iter().enumerate().map(|(i, n)| (s(n, "id").to_string(), i)).collect();
        Ok(FlowMap { map, six, nodes, by_id, local })
    }

    fn stages(&self) -> &[Value] {
        list(&self.map.payload["flow"], "stages")
    }

    fn stage_text(&self, stage: &Value) -> String {
        match stage.as_str().and_then(|id| self.six.get(id)) {
            Some(i) => format!("{} {}", i + 1, self.local.stage(s(&self.stages()[*i], "label"), *i)),
            None => tr("흐름 밖"),
        }
    }

    fn node(&self, id: &str) -> Option<&Value> {
        self.by_id.get(id).map(|i| &self.nodes[*i])
    }

    fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.node(id).map_or(id, |n| s(n, "label"))
    }

    fn detail(&self, id: &str) -> Res<Value> {
        maps::node_view(&self.map.payload, id).ok_or_else(|| Fail(trf("{} 응답 {}", &[&"/api/node", &404])))
    }

    fn files(&self, id: &str) -> Vec<&str> {
        list(&self.map.payload["_flow_files"], id).iter().filter_map(|row| row[0].as_str()).filter(|f| !f.is_empty()).collect()
    }

    fn order_of(&self, stage: &Value, label: &str) -> (usize, String) {
        (stage.as_str().and_then(|id| self.six.get(id)).copied().unwrap_or(99), label.to_string())
    }

    fn order(&self, node: &Value) -> (usize, String) {
        self.order_of(&node["stage"], s(node, "label"))
    }

    fn sorted(&self) -> Vec<&Value> {
        let mut nodes: Vec<&Value> = self.nodes.iter().collect();
        nodes.sort_by_cached_key(|n| self.order(n));
        nodes
    }

    /// id · 'flow:' 없는 id · 이름(같거나 든) → 원 하나. 여럿이면 실패에 후보.
    fn resolve(&self, key: &str) -> Res<Option<&Value>> {
        if let Some(found) = self.node(key).or_else(|| self.node(&format!("flow:{key}"))) {
            return Ok(Some(found));
        }
        let mut part: Vec<&Value> = self.nodes.iter().filter(|n| s(n, "label") == key || s(n, "label_ko") == key).collect();
        if part.is_empty() {
            part = self.nodes.iter().filter(|n| s(n, "label").to_lowercase().contains(&key.to_lowercase())).collect();
        }
        if part.len() > 1 {
            part.sort_by_cached_key(|n| self.order(n));
            let names: Vec<String> = part.iter().take(8).map(|n| format!("{}({})", s(n, "label"), s(n, "id"))).collect();
            return Err(Fail(trf("원이 여럿: {}", &[&names.join(", ")])));
        }
        Ok(part.first().copied())
    }
}

struct Args {
    cmd: &'static str,
    words: Vec<String>,
    repo: Option<String>,
    since: Option<String>,
    depth: Option<String>,
    up: bool,
    down: bool,
    json: bool,
    all: bool,
}

fn usage(cmd: &str, arg: &str) -> String {
    match cmd {
        "find" => "usage: code-lanes find [-h] [--repo REPO] [--json] [--all]\n                           words [words ...]\n".into(),
        "trace" => "usage: code-lanes trace [-h] [--repo REPO] [--json] [--all] [--depth N] [--up] [--down] name\n".into(),
        "impact" => "usage: code-lanes impact [-h] [--since SINCE] [--repo REPO] [--json]\n                             [--all]\n                             [files ...]\n".into(),
        _ => format!("usage: code-lanes {cmd} [-h] [--repo REPO] [--json] [--all] {arg}\n"),
    }
}

/// argparse 가 하던 인자 해석 — 틀리면 (종료값, 글).
// shortcut: -h 는 쓰는 법 한 줄만(argparse 의 긴 도움말 아님), 옵션 줄임(--js)은 받지 않는다 — 에이전트가 쓰지 않는 꼴
fn parse(argv: &[String]) -> Result<Args, (i32, String)> {
    let Some(at) = argv.iter().position(|a| !a.starts_with('-') || a == "-") else {
        if argv.iter().any(|a| a == "-h" || a == "--help") {
            return Err((0, TOP_USAGE.into()));
        }
        let tail = if argv.is_empty() { String::new() } else { format!("code-lanes: error: unrecognized arguments: {}\n", argv.join(" ")) };
        return Err((2, format!("{TOP_USAGE}{tail}")));
    };
    let Some((cmd, arg)) = COMMANDS.iter().find(|(name, _)| *name == argv[at]) else {
        let choices: Vec<String> = COMMANDS.iter().map(|(name, _)| format!("'{name}'")).collect();
        return Err((2, format!("{TOP_USAGE}code-lanes: error: argument cmd: invalid choice: '{}' (choose from {})\n", argv[at], choices.join(", "))));
    };
    let fail = |text: String| (2, format!("{}code-lanes {cmd}: error: {text}\n", usage(cmd, arg)));
    let mut args = Args { cmd, words: Vec::new(), repo: None, since: None, depth: None, up: false, down: false, json: false, all: false };
    let mut extras: Vec<String> = argv[..at].to_vec();
    let (mut taken, mut i) = (false, at + 1);
    while i < argv.len() {
        let text = argv[i].as_str();
        let (name, inline) = text.split_once('=').map_or((text, None), |(name, value)| (name, Some(value.to_string())));
        match name {
            "-h" | "--help" => return Err((0, usage(cmd, arg))),
            "--json" => args.json = true,
            "--all" => args.all = true,
            "--up" if *cmd == "trace" => args.up = true,
            "--down" if *cmd == "trace" => args.down = true,
            "--repo" | "--since" | "--depth" if name == "--repo" || (*cmd == "impact" && name == "--since") || (*cmd == "trace" && name == "--depth") => {
                let value = match inline {
                    // since 는 git 에 그대로 간다. `-` 로 시작하면 옵션으로 읽히므로(--output= 은 파일을 덮어쓴다) 띄어 쓴 꼴처럼 거절
                    Some(value) if name == "--since" && value.starts_with('-') => return Err(fail(format!("argument {name}: expected one argument"))),
                    Some(value) => value,
                    None => {
                        i += 1;
                        argv.get(i).filter(|v| !v.starts_with('-')).cloned().ok_or_else(|| fail(format!("argument {name}: expected one argument")))?
                    }
                };
                *(match name {
                    "--repo" => &mut args.repo,
                    "--since" => &mut args.since,
                    _ => &mut args.depth,
                }) = Some(value);
            }
            _ if text.starts_with('-') && text != "-" => extras.push(text.to_string()),
            _ => {
                // 옵션 사이에 낀 위치 인자는 처음 한 덩이만 받는다(argparse) — 하나짜리는 1개, 여럿짜리는 그 덩이 전부
                let run = argv[i..].iter().take_while(|a| !a.starts_with('-') || *a == "-").count();
                let take = if taken { 0 } else if matches!(*cmd, "find" | "impact") { run } else { 1 };
                args.words.extend_from_slice(&argv[i..i + take]);
                extras.extend_from_slice(&argv[i + take..i + run]);
                taken = true;
                i += run - 1;
            }
        }
        i += 1;
    }
    if args.words.is_empty() && *cmd != "impact" {
        return Err(fail(format!("the following arguments are required: {arg}")));
    }
    if !extras.is_empty() {
        return Err((2, format!("{TOP_USAGE}code-lanes: error: unrecognized arguments: {}\n", extras.join(" "))));
    }
    Ok(args)
}

impl Cli<'_> {
    fn get(&self, endpoint: &str, query: &[(&str, String)]) -> Res<Value> {
        let (code, body) = (self.api)(endpoint, query);
        if code != 200 {
            return Err(Fail(trf("{} 응답 {}", &[&endpoint, &code])));
        }
        let mut got: Value = serde_json::from_slice(&body).map_err(|_| Fail(trf("{} 응답이 JSON 이 아님", &[&endpoint])))?;
        if let Some((_, repo)) = query.iter().find(|(k, _)| *k == "repo") {
            let local = Local::of(self.maps, repo);
            if local.en {
                local.items(&mut got);
            }
        }
        Ok(got)
    }

    /// 그 길을 모르거나(404) 물음이 틀리면(400) None.
    fn soft(&self, endpoint: &str, query: &[(&str, String)]) -> Res<Option<Value>> {
        match self.get(endpoint, query) {
            Ok(got) => Ok(Some(got)),
            // 어느 언어든 이 까닭은 상태 숫자로 끝난다(get)
            Err(Fail(why)) if why.ends_with(" 404") || why.ends_with(" 400") => Ok(None),
            Err(other) => Err(other),
        }
    }

    fn xref(&self, repo: &str, n: usize, key: &'static str, value: &str) -> Res<Option<Value>> {
        self.soft("/api/xref", &[("repo", repo.into()), ("n", n.to_string()), (key, value.into())])
    }

    fn search(&self, path: &str, repo: &str, q: &str, n: usize, exact: bool) -> Res<Option<Value>> {
        self.soft(path, &[("repo", repo.into()), ("q", q.into()), ("n", n.to_string()), ("listed", "1".into()), ("exact", u8::from(exact).to_string())])
    }

    fn pick_repos(&self, arg: Option<&str>) -> Res<Vec<String>> {
        if let Some(arg) = arg.filter(|a| !a.is_empty()) {
            let repo = alias(arg);
            return if all_repos().contains(&repo) { Ok(vec![repo.to_string()]) } else { Err(Fail(trf("모르는 저장소: {} ({})", &[&arg, &all_repos().join(" | ")]))) };
        }
        if let Some((id, _)) = &self.project {
            return Ok(vec![id.to_string()]);
        }
        Ok(match git_repo_of(&self.cwd).0 {
            Some(repo) => vec![repo.to_string()],
            None => all_repos().iter().map(|r| r.to_string()).collect(),
        })
    }

    fn sym_lines(&self, repos: &[String], repo: &str, q: &str, limit: usize, exact: bool) -> Res<(Vec<String>, Vec<Value>)> {
        let Some(got) = self.search("/api/symbols", repo, q, limit, exact)? else { return Ok((Vec::new(), Vec::new())) };
        let mut out: Vec<String> = list(&got, "items")
            .iter()
            .map(|it| format!("{}{}:{} · {} · {}{}", tag(repos, repo), s(it, "file"), or(&it["line"], "?"), call_name(it), place_text(it), if it.get("callers_total").is_some() { counts_text(it, &tr("부르는 곳")) } else { format!(" · {}", s(it, "kind")) }))
            .collect();
        if num(&got, "total") > out.len() as i64 {
            out.push(trf("{}… 앞 {} · 모두 {}", &[&tag(repos, repo), &out.len(), &num(&got, "total")]));
        }
        Ok((out, list(&got, "items").to_vec()))
    }

    fn file_lines(&self, repos: &[String], repo: &str, q: &str, limit: usize, outside_only: bool) -> Res<(Vec<String>, Vec<Value>)> {
        let Some(got) = self.search("/api/files", repo, q, if outside_only { 200 } else { limit }, false)? else { return Ok((Vec::new(), Vec::new())) };
        // 읽지 않는 파일은 원의 '걸린 파일' 칸에 안 나오므로 원이 있어도 여기서 낸다
        let rows: Vec<&Value> = list(&got, "items").iter().filter(|it| !(outside_only && truthy(&it["flow"]) && !truthy(&it["unread"]))).collect();
        let mut out: Vec<String> = rows.iter().take(limit).map(|it| format!("{}{} → {}{}", tag(repos, repo), s(it, "path"), place_text(it), counts_text(it, &tr("부르는 파일")))).collect();
        if rows.len() > limit {
            let what = if rows.iter().any(|it| truthy(&it["unread"])) { tr("흐름 밖 · 읽지 않는 파일") } else { tr("흐름 밖 파일") };
            out.push(trf("{}… {} 앞 {} · 모두 {}", &[&tag(repos, repo), &what, &limit, &rows.len()]));
        }
        Ok((out, rows.iter().take(limit).map(|it| with_repo(it, repo)).collect()))
    }

    fn cmd_find(&self, repos: &[String], words: &[String]) -> Res<(Vec<String>, Value)> {
        let asked = words.join(" ");
        let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
        let (mut out, mut circles, mut files_js, mut names_js) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for repo in repos {
            let m = FlowMap::new(self.maps, repo)?;
            // 흐름에서 뺀 파일의 원과 읽지 않는 파일은 원 답을 고르지 않는다 — 원이 걸리면 이름을 찾지 않아, 여기에 걸리면 함수 답이 사라진다.
            // 그 파일은 아래 파일 줄이 낸다
            let unread: HashSet<&str> = list(&m.map.payload, "_unread").iter().filter_map(Value::as_str).collect();
            let aside = list(&m.map.payload, "_aside");
            for n in m.sorted() {
                let (id, every) = (s(n, "id"), m.files(s(n, "id")));
                let files: Vec<&str> = every.iter().copied().filter(|f| !unread.contains(f)).collect();
                if (files.is_empty() && !every.is_empty()) || aside.iter().any(|a| a == id) {
                    continue;
                }
                let mut hay = vec![s(n, "label"), s(n, "label_ko"), id];
                hay.extend(list(n, "prefixes").iter().filter_map(Value::as_str));
                hay.extend(&files);
                let hay = hay.join(" ").to_lowercase();
                if !words.iter().all(|w| hay.contains(w)) {
                    continue;
                }
                let mut hit: Vec<&str> = files.iter().copied().filter(|f| words.iter().any(|w| f.to_lowercase().contains(w))).collect();
                if hit.is_empty() {
                    hit = files.clone();
                }
                hit.truncate(3);
                let callers = list(&m.map.payload, "_flow_code").iter().filter(|e| e["target"] == id && e["source"] != id).map(|e| s(e, "source")).collect::<HashSet<_>>().len();
                let tests = &m.map.payload["flow"]["tests"][id];
                let count = if truthy(&n["files"]) { num(n, "files") } else { every.len() as i64 };
                out.push(trf(
                    "{}{} · {} · {} · 파일 {} · 부르는 원 {} · 시험 {} · {}",
                    &[&tag(repos, repo), &m.stage_text(&n["stage"]), &s(n, "label"), &id, &count, &callers, &num(tests, "count"), &if hit.is_empty() { "—".to_string() } else { hit.join(", ") }],
                ));
                let stage_n = n["stage"].as_str().and_then(|st| m.six.get(st)).map(|i| i + 1);
                circles.push(json!({"repo": repo, "id": id, "label": n["label"], "stage": n["stage"], "stage_n": stage_n, "files": count,
                                    "callers": callers, "tests": num(tests, "count"), "hits": hit}));
            }
        }
        let q = words.join(" ");
        if !out.is_empty() {
            // 원이 있어도 흐름 밖 파일(시험 · 도구 스크립트 · 문서)은 덧붙인다
            for repo in repos {
                let (lines, rows) = self.file_lines(repos, repo, &q, 5, true)?;
                out.extend(lines);
                files_js.extend(rows);
                // 원 · 파일 이름에 걸린 낱말이 정의 이름과 꼭 같으면 그 정의도 — 원에 가려 '없다' 로 읽히지 않게
                let (lines, rows) = self.sym_lines(repos, repo, &asked, 5, true)?;
                out.extend(lines.iter().map(|x| trf("이름 {}", &[x])));
                names_js.extend(rows.iter().map(|it| with_repo(it, repo)));
            }
        } else {
            for repo in repos {
                let (lines, rows) = self.file_lines(repos, repo, &q, 10, false)?;
                out.extend(lines.iter().map(|x| trf("파일 {}", &[x])));
                files_js.extend(rows);
                let (lines, rows) = self.sym_lines(repos, repo, &asked, 10, false)?;
                out.extend(lines.iter().map(|x| trf("이름 {}", &[x])));
                names_js.extend(rows.iter().map(|it| with_repo(it, repo)));
            }
        }
        if out.is_empty() {
            return Err(Fail(trf("낱말이 든 원 · 파일 · 이름 없음: {}", &[&q])));
        }
        Ok((out, json!({"cmd": "find", "repos": repos, "circles": circles, "files": files_js, "names": names_js})))
    }

    /// 경로 → [(저장소, 저장소 기준 경로)]. 절대 경로 · 지금 폴더에 있는 경로는 그 git 사본 뿌리 기준, 아니면 그대로.
    fn repo_relative(&self, path: &str, repos: &[String]) -> Vec<(String, String)> {
        let full = norm_join(&self.cwd, path);
        let each = |rel: &str| repos.iter().map(|r| (r.clone(), rel.to_string())).collect::<Vec<_>>();
        if path.starts_with('/') || Path::new(&full).exists() {
            // 새 방식: 프로젝트 안이면 그 뿌리 기준(안의 다른 git 사본 기준이 아니라)
            if let Some(rel) = self.project.as_ref().and_then(|(_, root)| Path::new(&full).strip_prefix(root).ok()) {
                return each(rel.to_str().filter(|r| !r.is_empty()).unwrap_or("."));
            }
            let mut probe = if Path::new(&full).is_dir() { full.as_str() } else { parent(&full) };
            while !probe.is_empty() && !Path::new(probe).is_dir() {
                probe = if probe == "/" { "" } else { parent(probe) };
            }
            let (repo, root) = if probe.is_empty() { (None, None) } else { git_repo_of(probe) };
            if let Some(root) = root.filter(|root| format!("{full}/").starts_with(&format!("{}/", root.trim_end_matches('/')))) {
                let rel = full.strip_prefix(&format!("{}/", root.trim_end_matches('/'))).unwrap_or(".");
                return repo.map_or_else(|| each(rel), |repo| vec![(repo.to_string(), rel.to_string())]);
            }
            for repo in all_repos() {
                // git 이 없는 자리(다른 서버 경로): /…/<저장소>/… 또는 /…/.worktrees/<사본>/…
                if let Some((_, rest)) = full.split_once(&format!("/{repo}/")) {
                    let mut rel = rest;
                    for wt in [".worktrees/", ".claude/worktrees/"] {
                        if let Some(inner) = rel.strip_prefix(wt) {
                            rel = inner.split_once('/').map_or(inner, |(_, tail)| tail);
                        }
                    }
                    return vec![(repo.to_string(), rel.to_string())];
                }
            }
            if let Some((_, rest)) = full.split_once("/.worktrees/") {
                return each(rest.split_once('/').map_or(rest, |(_, tail)| tail));
            }
        }
        each(if path.starts_with("./") { path.trim_start_matches(['.', '/']) } else { path })
    }

    fn cmd_file(&self, repos: &[String], path: &str, n: usize) -> Res<(Vec<String>, Value)> {
        let pairs = self.repo_relative(path, repos);
        let repos: Vec<String> = pairs.iter().map(|(r, _)| r.clone()).collect::<BTreeSet<_>>().into_iter().collect();
        // (저장소, 저장소 기준 경로, 그래프에 있는 파일인가, 줄들, locate 답)
        let mut found = Vec::new();
        for (repo, rel) in &pairs {
            let m = FlowMap::new(self.maps, repo)?;
            let exact: Vec<&Value> = m.sorted().into_iter().filter(|node| m.files(s(node, "id")).contains(&rel.as_str())).collect();
            if !exact.is_empty() {
                let lines = exact.iter().map(|x| format!("{}{rel} → {} · {} · {}", tag(&repos, repo), m.stage_text(&x["stage"]), s(x, "label"), s(x, "id"))).collect();
                found.push((repo, rel, true, lines, None));
                continue;
            }
            let loc = self.soft("/api/locate", &[("repo", repo.clone()), ("path", rel.clone())])?;
            if let Some(loc) = loc.filter(|loc| truthy(&loc["flow"]) || truthy(&loc["group"])) {
                let known = truthy(&loc["known"]);
                let line = format!("{}{rel} → {}{}", tag(&repos, repo), place_text(&loc), if known { String::new() } else { tr(" (그래프에 없는 파일 — 규칙으로)") });
                found.push((repo, rel, known, vec![line], Some(loc)));
                continue;
            }
            let mut lines = Vec::new();
            for node in &m.nodes {
                if let Some(p) = list(node, "prefixes").iter().filter_map(Value::as_str).find(|p| (p.ends_with('/') && rel.starts_with(p)) || fnmatch(rel, p)) {
                    lines.push(trf("{}{} → {} · {} · {} (파일 틀 {})", &[&tag(&repos, repo), &rel, &m.stage_text(&node["stage"]), &s(node, "label"), &s(node, "id"), &p]));
                }
            }
            if !lines.is_empty() {
                found.push((repo, rel, false, lines, None));
            }
        }
        if found.iter().any(|x| x.2) {
            found.retain(|x| x.2); // 두 저장소를 다 물었으면 그 파일이 실제로 있는 저장소만
        }
        let (mut out, mut data) = (Vec::new(), Vec::new());
        for (repo, rel, _, lines, loc) in found {
            let view = self.xref(repo, n, "path", rel)?;
            out.extend(lines.iter().cloned());
            if let Some(view) = &view {
                out.extend(file_sections(view, n));
            } else if let Some(loc) = &loc {
                out.extend(list(loc, "callers").iter().map(|c| trf("  ← 부르는 파일 {} → {}", &[&s(c, "file"), &place_text(c)])));
                if num(loc, "callers_total") > list(loc, "callers").len() as i64 {
                    out.push(trf("  … 부르는 파일 모두 {}", &[&num(loc, "callers_total")]));
                }
            }
            data.push(json!({"repo": repo, "path": rel, "head": lines, "xref": view}));
        }
        if out.is_empty() {
            return Err(Fail(trf("그 파일 자리 모름(두 저장소 그래프 · 규칙 어디에도 없음): {}", &[&path])));
        }
        Ok((out, json!({"cmd": "file", "results": data})))
    }

    fn cmd_node(&self, repos: &[String], key: &str) -> Res<Vec<String>> {
        for repo in repos {
            let m = FlowMap::new(self.maps, repo)?;
            let Some(n) = m.resolve(key)? else { continue };
            let id = s(n, "id");
            let (d, files) = (m.detail(id)?, m.files(id));
            let mut out = vec![trf("{}{} · {} · {} · 파일 {}", &[&tag(repos, repo), &m.stage_text(&n["stage"]), &s(n, "label"), &id, &files.len()])];
            let prefixes: Vec<&str> = list(n, "prefixes").iter().filter_map(Value::as_str).collect();
            if !prefixes.is_empty() {
                out.push(trf("파일 틀: {}", &[&prefixes.join(", ")]));
            }
            let edge_line = |e: &Value, way_in: bool| {
                let other = s(e, if way_in { "source" } else { "target" });
                let place = m.node(other).map_or_else(|| tr("흐름 밖"), |on| m.stage_text(&on["stage"]));
                let label = if truthy(&e["label"]) { m.local.edge(&py(&e["label"])) } else { or(&e["kind"], "") };
                format!("  {} {place} · {} · {other} — {label}", if way_in { "←" } else { "→" }, m.name(other))
            };
            for (head, mine, theirs, way_in) in [(tr("들어오는 선"), "target", "source", true), (tr("나가는 선"), "source", "target", false)] {
                let mut edges: Vec<&Value> = list(&d, "edges").iter().filter(|e| e.is_object() && e[mine] == id).collect();
                edges.sort_by_cached_key(|e| m.node(s(e, theirs)).map_or_else(|| m.order_of(&Value::Null, s(e, theirs)), |on| m.order(on)));
                out.push(format!("{head} {}", edges.len()));
                out.extend(edges.iter().map(|e| edge_line(e, way_in)));
            }
            let code: Vec<&Value> = list(&d, "code").iter().filter(|e| e.is_object()).collect();
            if !code.is_empty() {
                out.push(trf("코드 부름 {}", &[&code.len()]));
                out.extend(code.iter().map(|e| edge_line(e, e["target"] == id)));
            }
            out.push(trf("파일 {}", &[&files.len()]));
            out.extend(files.iter().map(|f| format!("  {f}")));
            return Ok(out);
        }
        Err(Fail(trf("그 원 없음: {}", &[&key])))
    }

    fn cmd_stage(&self, repos: &[String], key: &str) -> Res<Vec<String>> {
        let mut out = Vec::new();
        for repo in repos {
            let m = FlowMap::new(self.maps, repo)?;
            let stages = m.stages();
            let by_number = key.parse::<usize>().ok().filter(|k| key.bytes().all(|b| b.is_ascii_digit()) && (1..=stages.len()).contains(k)).map(|k| k - 1);
            let found = by_number.or_else(|| {
                stages.iter().enumerate().position(|(i, st)| {
                    let shown = m.local.stage(s(st, "label"), i);
                    key == s(st, "id") || key == s(st, "label") || key == shown || s(st, "label").to_lowercase().contains(&key.to_lowercase()) || shown.to_lowercase().contains(&key.to_lowercase())
                })
            });
            let Some(at) = found else { continue };
            let st = &stages[at];
            let nodes: Vec<&Value> = m.sorted().into_iter().filter(|n| n["stage"] == st["id"]).collect();
            out.push(trf("{}{} {}({}) — 원 {}", &[&tag(repos, repo), &(at + 1), &m.local.stage(s(st, "label"), at), &s(st, "id"), &nodes.len()]));
            out.extend(nodes.iter().map(|n| trf("  {} · {} · 파일 {}", &[&s(n, "label"), &s(n, "id"), &num(n, "files")])));
        }
        if out.is_empty() {
            return Err(Fail(trf("그 단계 없음: {}", &[&key])));
        }
        Ok(out)
    }

    fn cmd_sym(&self, repos: &[String], q: &str, n: usize) -> Res<(Vec<String>, Value)> {
        let (mut out, mut data) = (Vec::new(), Vec::new());
        for repo in repos {
            let Some(got) = self.xref(repo, n, "sym", q)? else {
                let (lines, rows) = self.sym_lines(repos, repo, q, 30, false)?;
                out.extend(lines);
                data.push(json!({"repo": repo, "total": rows.len(), "exact": null, "items": rows}));
                continue;
            };
            for it in list(&got, "items") {
                out.extend(sym_block(repos, repo, it));
            }
            out.extend(more(num(&got, "total"), list(&got, "items").len(), &trf("{}이름 ", &[&tag(repos, repo)])));
            data.push(with_repo(&got, repo));
        }
        if out.is_empty() {
            return Err(Fail(trf("그 이름 없음(함수 · 클래스 · 메서드): {}", &[&q])));
        }
        Ok((out, json!({"cmd": "sym", "results": data})))
    }

    /// 칸 이름 → 쓰는 곳 · 읽는 곳 · 계약 선(/api/xref?field=).
    fn cmd_field(&self, repos: &[String], q: &str, n: usize) -> Res<(Vec<String>, Value)> {
        let (mut out, mut data) = (Vec::new(), Vec::new());
        for repo in repos {
            let Some(got) = self.xref(repo, n, "field", q)?.filter(|got| truthy(&got["indexed"])) else { continue };
            for it in list(&got, "items") {
                out.push(trf("{}칸 {} — 쓰는 곳 {} · 읽는 곳 {} · 계약 선 {}", &[&tag(repos, repo), &s(it, "key"), &num(it, "writes_total"), &num(it, "reads_total"), &num(it, "links_total")]));
                if it.get("links").is_none() {
                    continue;
                }
                for (word, side) in [(tr("쓰는 곳"), "writes"), (tr("읽는 곳"), "reads")] {
                    out.push(format!("  {word}"));
                    let mut groups: Vec<Value> = Vec::new(); // 같은 파일 · 꼴은 줄을 이어 한 줄로
                    for site in list(it, side) {
                        match groups.last_mut().filter(|last| last["file"] == site["file"] && last["how"] == site["how"] && last["owner"] == site["owner"]) {
                            Some(last) => {
                                if let Value::Array(lines) = &mut last["lines"] {
                                    lines.push(site["line"].clone());
                                }
                            }
                            None => {
                                let mut group = site.clone();
                                group["lines"] = json!([site["line"]]);
                                groups.push(group);
                            }
                        }
                    }
                    out.extend(groups.iter().map(|g| format!("    {}", site_text(g))));
                    out.extend(more(num(it, &format!("{side}_total")), list(it, side).len(), "    "));
                }
                out.push(tr("  계약 선(쓰는 곳 → 읽는 곳 · 같이 오가는 칸)"));
                for ln in list(it, "links") {
                    let (w, r) = (&ln["w"], &ln["r"]);
                    let val = match ln["same_value"].as_bool() {
                        Some(false) => trf(" · 판 다름 {} → {}", &[&py(&w["value"]), &py(&r["value"])]),
                        Some(true) => trf(" · 판 {}", &[&py(&w["value"])]),
                        None => String::new(),
                    };
                    let shared: Vec<String> = list(ln, "shared").iter().map(py).collect();
                    let shared = if shared.is_empty() { String::new() } else { format!(" · {}", shared.join(" · ")) };
                    out.push(format!("    {}:{} ({}) → {}:{} ({}){shared}{val}", s(w, "file"), lines_text(w), lang(&w["lang"]), s(r, "file"), lines_text(r), lang(&r["lang"])));
                }
                out.extend(more(num(it, "links_total"), list(it, "links").len(), "    "));
            }
            out.extend(more(num(&got, "total"), list(&got, "items").len(), &trf("{}칸 ", &[&tag(repos, repo)])));
            data.push(with_repo(&got, repo));
        }
        if out.is_empty() {
            return Err(Fail(trf("그 칸 없음(자료 계약 색인): {}", &[&q])));
        }
        Ok((out, json!({"cmd": "field", "results": data})))
    }

    /// 이름 → 부르는 쪽 · 부르는 것을 여러 단계(/api/nav). Rust 는 컴파일러 참조, 다른 언어는 지도 색인.
    fn cmd_trace(&self, repos: &[String], q: &str, depth: Option<&str>, (up, down): (bool, bool), n: usize) -> Res<(Vec<String>, Value)> {
        let dir = match (up, down) {
            (true, false) => "up",
            (false, true) => "down",
            _ => "both",
        };
        let depth = depth.unwrap_or("3").to_string();
        let (mut out, mut data) = (Vec::new(), Vec::new());
        for repo in repos {
            let query = [("repo", repo.clone()), ("q", q.to_string()), ("depth", depth.clone()), ("dir", dir.to_string()), ("n", n.to_string())];
            let Some(got) = self.soft("/api/nav", &query)? else { continue };
            for it in list(&got, "items") {
                out.push(trf("{}{}:{} · {} · {} · 근거 {}", &[&tag(repos, repo), &s(it, "file"), &py(&it["line"]), &call_name(it), &place_text(it), &i18n::show(s(it, "source"))]));
                for (key, head, arrow) in [("up", tr("부르는 쪽"), "←"), ("down", tr("부르는 것"), "→")] {
                    if it.get(key).is_none() {
                        continue;
                    }
                    let outside = if key == "up" && num(it, "outside") > 0 { trf(" · 함수 밖 쓰임(use · 상수 등) {}", &[&num(it, "outside")]) } else { String::new() };
                    out.push(trf("  {} {} (최대 {}단계){}", &[&head, &num(&it[key], "total"), &py(&got["depth"]), &outside]));
                    trace_lines(list(&it[key], "items"), num(&it[key], "total"), "    ", arrow, &mut out);
                }
            }
            if num(&got, "total") > 5 {
                out.push(trf("{}같은 이름 {} 중 앞 5개만", &[&tag(repos, repo), &num(&got, "total")]));
            }
            if !list(&got, "items").is_empty() {
                data.push(with_repo(&got, repo));
            }
        }
        if out.is_empty() {
            return Err(Fail(trf("그 이름 없음(함수 · 클래스 · 메서드): {}", &[&q])));
        }
        Ok((out, json!({"cmd": "trace", "results": data})))
    }

    /// impact 의 고친 파일 → (저장소, [저장소 기준 경로], [출처 글]). 있는 경로는 파일, 아니면 커밋(그 커밋이 바꾼 파일).
    fn changed_files(&self, args: &[String], since: Option<&str>) -> Res<(Option<String>, Vec<String>, Vec<String>)> {
        let strict = self.project.is_some();
        let (mut repo, root) = match &self.project {
            // 새 방식: git 은 프로젝트 뿌리에서만(그냥 폴더로 더한 프로젝트는 git 없음)
            Some((id, root)) => (Some(id.to_string()), root.join(".git").exists().then(|| root.to_string_lossy().into_owned())),
            None => {
                let (found, root) = git_repo_of(&self.cwd);
                (found.map(String::from), root)
            }
        };
        let (mut files, mut said) = (Vec::new(), Vec::new());
        for arg in args {
            if Path::new(&norm_join(&self.cwd, arg)).exists() {
                let scope: Vec<String> = repo.clone().map_or_else(|| all_repos().iter().map(|r| r.to_string()).collect(), |r| vec![r]);
                let (first, rel) = self.repo_relative(arg, &scope).swap_remove(0);
                repo.get_or_insert(first);
                files.push(rel);
                continue;
            }
            let commit = root.as_deref().filter(|root| git_lines(root, &["rev-parse", "--verify", "--quiet", &format!("{arg}^{{commit}}")], strict).is_some_and(|l| !l.is_empty()));
            if let Some(root) = commit {
                // 첫 커밋은 부모가 없어 show 로
                let got = git_lines(root, &["diff", "--name-only", &format!("{arg}^1"), arg], strict).or_else(|| git_lines(root, &["show", "--name-only", "--format=", arg], strict)).unwrap_or_default();
                files.extend(got);
                said.push(trf("커밋 {}", &[&arg]));
                continue;
            }
            files.push(if arg.starts_with("./") { arg.trim_start_matches(['.', '/']).to_string() } else { arg.clone() });
        }
        if let Some(since) = since.filter(|x| !x.is_empty()) {
            let root = root.as_deref().ok_or_else(|| Fail(trf("--since 는 git 작업 사본 안에서: {}", &[&self.cwd])))?;
            files.extend(since_files(root, since, strict).ok_or_else(|| Fail(trf("모르는 커밋: {}", &[&since])))?);
            said.push(trf("{} 뒤 지금까지", &[&since]));
        }
        let mut seen = HashSet::new();
        files.retain(|f| seen.insert(f.clone()));
        Ok((repo, files, said))
    }

    fn cmd_impact(&self, repos: &[String], args: &[String], since: Option<&str>, n: usize) -> Res<(Vec<String>, Value)> {
        let (repo, files, said) = self.changed_files(args, since)?;
        if files.is_empty() {
            return Err(Fail(tr("고친 파일이 없다(파일 · 커밋 · --since 를 준다)")));
        }
        let repos: Vec<String> = repo.map_or_else(|| repos.to_vec(), |r| vec![r]);
        let (mut out, mut data) = (Vec::new(), Vec::new());
        for repo in &repos {
            let mut query: Vec<(&str, String)> = vec![("repo", repo.clone())];
            query.extend(files.iter().map(|f| ("path", f.clone())));
            query.push(("n", n.to_string()));
            let got = self.get("/api/impact", &query).map_err(|Fail(why)| Fail(if why.ends_with(" 404") { tr("지도 서버가 영향 범위를 모른다(옛 판) — 잠시 뒤 다시") } else { why }))?;
            let texts = |v: &Value, key: &str, take: usize| list(v, key).iter().take(take).map(py).collect::<Vec<_>>().join(", ");
            out.push(trf("{}영향 — 고친 파일 {}{}", &[&tag(&repos, repo), &files.len(), &if said.is_empty() { String::new() } else { format!(" ({})", said.join(", ")) }]));
            let heads = list(&got, "files");
            out.extend(heads.iter().take(n).map(|h| format!("  {} → {}{}", s(h, "path"), place_text(h), if truthy(&h["known"]) { String::new() } else { tr(" (그래프에 없음)") })));
            out.extend(more(heads.len() as i64, heads.len().min(n), "  "));
            let tests = list(&got, "tests");
            let tests = &tests[..tests.len().min(n.max(30))];
            let shown = got["tests_shown_total"].as_i64().unwrap_or(list(&got, "tests").len() as i64);
            if truthy(&got["wide"]) {
                let why: Vec<String> = list(&got, "wide_why").iter().map(|w| i18n::show(&py(w))).collect();
                out.push(trf("돌릴 시험 — 넓음({}): 단계 끝에 전체 실행을 권함. 고친 파일을 바로 보는 시험 {} 만:", &[&why.join(" · "), &shown]));
            } else {
                out.push(trf("돌릴 시험 {}", &[&shown]));
            }
            out.extend(tests.iter().map(|t| format!("    {} — {}", s(t, "file"), list(t, "why").iter().map(|w| i18n::show(&py(w))).collect::<Vec<_>>().join(" · "))));
            out.extend(more(shown, tests.len(), "    "));
            let touched = list(&got, "branches");
            if !touched.is_empty() {
                out.push(trf("다른 가지에서 고치는 중 — 고친 파일 {} (기준 {}, 아직 합치지 않음)", &[&touched.len(), &or(&got["branches_base"], "?")]));
                for t in touched.iter().take(n.max(10)) {
                    out.push(format!("    {} ← {}", s(t, "file"), list(t, "branches").iter().take(4).map(branch_text).collect::<Vec<_>>().join(", ")));
                }
            }
            let rows = list(&got, "contracts");
            let rows = &rows[..rows.len().min(n.max(10))];
            if !rows.is_empty() {
                out.push(tr("자료 계약 — 고친 파일이 쓰는 칸을 읽는 파일"));
                for r in rows {
                    let rest = num(r, "readers_total") - 3;
                    out.push(format!("    {}({}) → {}{}", s(r, "key"), s(r, "from"), texts(r, "readers", 3), if rest > 0 { trf(" … {}개 더", &[&rest]) } else { String::new() }));
                }
                out.extend(more(num(&got, "contracts_total"), rows.len(), "    "));
            }
            data.push(with_repo(&got, repo));
        }
        Ok((out, json!({"cmd": "impact", "files": files, "results": data})))
    }

    /// 명령 하나 → (종료값, 글 — 성공이면 출력, 아니면 오류).
    pub fn run(&self, argv: &[String]) -> (i32, String) {
        i18n::with(self.lang, || self.run_in(argv))
    }

    fn run_in(&self, argv: &[String]) -> (i32, String) {
        let args = match parse(argv) {
            Ok(args) => args,
            Err(early) => return early,
        };
        let _raw = Raw::on(args.json);
        let n = if args.all { ALL } else { EACH };
        let first = args.words.first().map_or("", String::as_str);
        let done = self.pick_repos(args.repo.as_deref()).and_then(|repos| match args.cmd {
            "find" => self.cmd_find(&repos, &args.words).map(|(lines, data)| (lines, Some(data))),
            "file" => self.cmd_file(&repos, first, n).map(|(lines, data)| (lines, Some(data))),
            "node" => self.cmd_node(&repos, first).map(|lines| (lines, None)),
            "sym" => self.cmd_sym(&repos, first, n).map(|(lines, data)| (lines, Some(data))),
            "field" => self.cmd_field(&repos, first, n).map(|(lines, data)| (lines, Some(data))),
            "trace" => self.cmd_trace(&repos, first, args.depth.as_deref(), (args.up, args.down), n).map(|(lines, data)| (lines, Some(data))),
            "impact" => self.cmd_impact(&repos, &args.words, args.since.as_deref(), n).map(|(lines, data)| (lines, Some(data))),
            _ => self.cmd_stage(&repos, first).map(|lines| (lines, None)),
        });
        let notes = self.notes();
        // 지도 알림(자료)은 한국어로 지어 두었으므로 사람에게 보일 때 옮긴다 — 못 옮기는 것은 개수만 알린다
        let said = |mut text: String| {
            let mut lost = 0usize;
            for note in &notes {
                match i18n::note(note) {
                    Some(line) => text += &(trf("알림: {}", &[&line]) + "\n"),
                    None => lost += 1,
                }
            }
            if lost > 0 {
                text += &(trf("알림: 읽기 알림 {}개는 옮기지 못했다 — --json 의 index_notes 에 원문이 있다", &[&lost]) + "\n");
            }
            text
        };
        let (mut lines, data) = match done {
            Ok(done) => done,
            Err(Fail(why)) => return (1, said(format!("code-lanes: {why}\n"))),
        };
        if args.json {
            let mut data = data.unwrap_or_else(|| json!({"cmd": args.cmd, "lines": lines}));
            if !notes.is_empty() {
                data["index_notes"] = json!(notes);
            }
            return (0, format!("{data}\n"));
        }
        if !args.all && lines.len() > LIMIT {
            let rest = lines.len() - LIMIT + 1;
            lines.truncate(LIMIT - 1);
            lines.push(trf("… {}줄 더 — --all 로 모두", &[&rest]));
        }
        (0, said(format!("{}\n", lines.join("\n"))))
    }

    /// 새 방식 — 그 프로젝트의 지도가 모자란 까닭(읽개 없음 · 윗선). 답 끝에 붙인다.
    fn notes(&self) -> Vec<String> {
        let map = self.project.as_ref().and_then(|(id, _)| self.maps.get(id));
        map.map_or_else(Vec::new, |m| list(&m.payload, "index_notes").iter().map(py).collect())
    }
}

/// 길찾기 나무 → 줄들(들여 쓰기로 단계).
fn trace_lines(rows: &[Value], total: i64, indent: &str, arrow: &str, out: &mut Vec<String>) {
    for r in rows {
        let how = match r["how"].as_str() {
            Some("guess") => how_guess(),
            Some("use") => how_use(),
            _ => String::new(),
        };
        let who = if r["name"].is_null() { tr("(파일 머리 — use 등)") } else { call_name(r) };
        let test = if truthy(&r["test"]) { tr(" · 시험") } else { String::new() };
        let again = if truthy(&r["again"]) { tr(" (앞에 나옴)") } else { String::new() };
        out.push(trf("{}{} {} · {}:{} (줄 {}){}{} · {}{}", &[&indent, &arrow, &who, &s(r, "file"), &or(&r["line"], "?"), &py(&r["at"]), &how, &test, &place_text(r), &again]));
        if let Some(kids) = r.get("children") {
            trace_lines(kids.as_array().map_or(&[], Vec::as_slice), num(r, "total"), &format!("{indent}  "), arrow, out);
        }
    }
    out.extend(more(total, rows.len(), indent));
}

fn with_repo(v: &Value, repo: &str) -> Value {
    let mut out: Map<String, Value> = v.as_object().cloned().unwrap_or_default();
    out.insert("repo".into(), json!(repo));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    fn early(text: &str) -> (i32, String) {
        parse(&argv(text)).err().unwrap_or((0, "(받음)".into()))
    }

    #[test]
    fn argument_errors_read_like_argparse() {
        assert_eq!(early(""), (2, TOP_USAGE.to_string()));
        assert_eq!(early("stage").1, "usage: code-lanes stage [-h] [--repo REPO] [--json] [--all] key\ncode-lanes stage: error: the following arguments are required: key\n");
        assert!(early("nope").1.ends_with("invalid choice: 'nope' (choose from 'find', 'file', 'node', 'stage', 'sym', 'field', 'impact', 'trace')\n"));
        assert_eq!(early("sym x y").1, format!("{TOP_USAGE}code-lanes: error: unrecognized arguments: y\n"));
        assert!(early("sym --bogus").1.ends_with("required: name\n"));
        assert!(early("sym x --repo").1.ends_with("code-lanes sym: error: argument --repo: expected one argument\n"));
        assert!(early("impact --since").1.ends_with("code-lanes impact: error: argument --since: expected one argument\n"));
        assert!(early("sym x --since y").1.contains("unrecognized arguments: --since y"));
        assert!(early("find a --repo r b").1.contains("unrecognized arguments: b"));
    }

    /// `--since=값` 처럼 붙여 쓴 값이 `-` 로 시작하면 git 이 옵션으로 받는다(`--output=` 은 아무 파일이나 덮어쓴다) — 파서에서 거절한다.
    #[test]
    fn rev_starting_with_dash_is_refused() {
        for text in ["impact --since=--output=/nonexistent/x", "impact --since=-x", "impact --since=-"] {
            assert_eq!(early(text).0, 2, "{text}");
            assert!(early(text).1.ends_with("code-lanes impact: error: argument --since: expected one argument\n"), "{text}");
        }
        let got = parse(&argv("impact --since=HEAD~1")).unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!(got.since.as_deref(), Some("HEAD~1"));
    }

    /// 커밋이 하나도 없는 저장소에는 HEAD 가 없다 — 새 띄우기는 커밋에 안 든 파일을 낸다. 옛 명령은 전처럼 모르는 커밋
    #[test]
    fn since_files_in_repo_without_commits() {
        use crate::gate::testkit::{git_ok, temp};
        let d = temp("since-empty");
        let root = d.to_str().unwrap();
        assert!(since_files(root, "HEAD", true).is_none(), "git 저장소가 아니면 없다");
        git_ok(&d, &["init", "-q"]);
        std::fs::write(d.join("a.py"), "a\n").unwrap();
        std::fs::write(d.join("b.py"), "b\n").unwrap();
        git_ok(&d, &["add", "b.py"]);
        let sorted = |since: &str| {
            since_files(root, since, true).map(|mut f| {
                f.sort();
                f
            })
        };
        assert_eq!(sorted("HEAD"), Some(vec!["a.py".to_string(), "b.py".to_string()]));
        assert!(since_files(root, "HEAD", false).is_none());
        assert_eq!(sorted("nope"), None);
        // 커밋이 생기면 그 뒤에 고친 것 · 새로 만든 것
        git_ok(&d, &["commit", "-qm", "c"]);
        assert_eq!(sorted("HEAD"), Some(vec!["a.py".to_string()]));
        std::fs::write(d.join("b.py"), "bb\n").unwrap();
        assert_eq!(sorted("HEAD"), Some(vec!["a.py".to_string(), "b.py".to_string()]));
        assert_eq!(sorted("nope"), None);
        // ASCII 가 아닌 이름도 그대로 — 따옴표 · 8진수로 바뀌면 그 파일을 못 찾는다
        git_ok(&d, &["config", "core.quotepath", "true"]);
        std::fs::write(d.join("새.py"), "").unwrap();
        assert_eq!(sorted("HEAD"), Some(vec!["a.py".to_string(), "b.py".to_string(), "새.py".to_string()]));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 파서를 거치지 않고 git 앞까지 온 값도 옵션으로 읽히지 않는다 — 파일이 덮이지 않는다.
    #[test]
    fn git_never_reads_since_as_an_option() {
        let dir = std::env::temp_dir().join(format!("code-lanes-since-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sh = |a: &[&str]| std::process::Command::new("git").arg("-C").arg(&dir).args(a).output().is_ok_and(|o| o.status.success());
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        assert!(sh(&["init", "-q"]) && sh(&["add", "a.txt"]) && sh(&["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "x"]));
        std::fs::write(dir.join("a.txt"), "b").unwrap();
        let victim = dir.join("victim");
        std::fs::write(&victim, "keep\n").unwrap();
        let maps = Maps::new(dir.clone(), json!({}));
        let api = |_: &str, _: &[(&str, String)]| (404u16, Vec::new());
        let cli = Cli { api: &api, maps: &maps, cwd: dir.to_string_lossy().into_owned(), project: None, lang: Lang::Ko };
        let got = cli.changed_files(&[], Some(&format!("--output={}", victim.display())));
        let kept = std::fs::read_to_string(&victim).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept, "keep\n");
        assert!(got.is_err());
    }

    /// 고친 파일 · 새 파일 이름이 ASCII 가 아니어도 그대로 읽는다(impact 가 그 파일을 놓치지 않게).
    #[test]
    fn git_lines_keeps_non_ascii_names() {
        let dir = std::env::temp_dir().join(format!("code-lanes-gitnames-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sh = |a: &[&str]| std::process::Command::new("git").arg("-C").arg(&dir).args(a).output().is_ok_and(|o| o.status.success());
        std::fs::write(dir.join("인사.py"), "a").unwrap();
        assert!(sh(&["init", "-q"]) && sh(&["config", "core.quotepath", "true"]) && sh(&["add", "인사.py"]) && sh(&["-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "x"]));
        std::fs::write(dir.join("인사.py"), "b").unwrap();
        std::fs::write(dir.join("새.py"), "").unwrap();
        let root = dir.to_string_lossy().into_owned();
        let got: Vec<_> = [false, true]
            .into_iter()
            .map(|strict| (git_lines(&root, &["diff", "--name-only", "HEAD"], strict).unwrap(), git_lines(&root, &["ls-files", "--others", "--exclude-standard"], strict).unwrap()))
            .collect();
        let _ = std::fs::remove_dir_all(&dir);
        for one in got {
            assert_eq!(one, (vec!["인사.py".to_string()], vec!["새.py".to_string()]));
        }
    }

    #[test]
    fn arguments_are_collected() {
        let got = parse(&argv("find a b --repo sec --json")).unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!((got.cmd, got.words.len(), got.repo.as_deref(), got.json, got.all), ("find", 2, Some("sec"), true, false));
        let got = parse(&argv("impact --since HEAD~1 a.py --all --repo=product")).unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!((got.words, got.since.as_deref(), got.repo.as_deref(), got.all), (vec!["a.py".to_string()], Some("HEAD~1"), Some("product"), true));
        assert!(parse(&argv("impact")).is_ok());
    }

    /// 초안이 붙이는 이름은 영어 답에 한국어로 나가지 않는다 — 초안에 낱말이 늘면 여기서 걸린다. 폴더 이름은 그대로 둔다
    #[test]
    fn every_name_the_draft_gives_has_english() {
        i18n::with(Lang::En, || {
            let draft = Local { en: true, draft: true, stages: 7 };
            let hand = Local { draft: false, ..draft };
            for (role, _) in crate::draft::ROLES {
                let got = draft.stage(role, 5);
                assert!(got.is_ascii() && draft.stage(&format!("{role} · web"), 5) == format!("{got} · web"), "{role} {got}");
                assert_eq!(hand.stage(role, 5), role, "사람이 지은 이름은 그대로");
            }
            for (node, label, _, _) in crate::draft::ASIDE {
                for map in [draft, hand] {
                    assert!(map.name(&format!("flow:s1:{node}"), label).is_ascii(), "{label}");
                }
                assert_eq!(hand.name("flow:s1:mine", label), label);
            }
            assert_eq!((draft.stage("들머리 · 요청 받기", 0), draft.stage("6층", 5)), ("Entry · Requests".into(), "Layer 6".into()));
            let mut near = json!({"flow": [{"id": "flow:s6:api", "stage_n": 6, "stage_label": "요청 받기", "label": "맨 위 파일"}], "neighbors": {"id": "flow:s1:+tests", "label": "시험"}});
            draft.items(&mut near);
            assert_eq!((place_text(&near), s(&near["neighbors"], "label")), ("6 Requests › Top-level files".into(), "Tests"));
        });
    }

    #[test]
    fn text_helpers_follow_the_python_ones() {
        assert_eq!(norm_join("/a/b", "../c/./d//e"), "/a/c/d/e");
        assert_eq!((norm_join("/a", "/x/../y"), norm_join("/", ".."), parent("/a/b"), parent("/a")), ("/y".into(), "/".into(), "/a", "/"));
        assert_eq!(place_text(&json!({"flow": [{"stage_n": 6, "stage_label": "판정", "label": "웹"}]})), "6 판정 › 웹");
        // 둘째부터는 곁들인 원이라 적지 않지만, 함수로 나눈 파일은 원마다 자리다
        let two = json!([{"stage_n": 6, "stage_label": "판정", "label": "웹"}, {"stage_n": 7, "stage_label": "적기", "label": "표"}]);
        assert_eq!((place_text(&json!({ "flow": two })), place_text(&json!({"flow": two, "split": true}))), ("6 판정 › 웹".into(), "6 판정 › 웹 | 7 적기 › 표".into()));
        assert_eq!(place_text(&json!({"flow": [], "group": {"id": "tool:x", "label": "도구", "tool": true}})), "묶음 도구");
        assert_eq!(place_text(&json!({"group": null})), "자리 모름");
        assert_eq!(more(12, 10, "  "), ["  … 2개 더"]);
        assert!(more(10, 10, "").is_empty());
        let words = (0..40).map(|i| format!("name{i:02}:1"));
        assert!(packed(words).iter().all(|line| line.chars().count() <= WIDE && line.starts_with("    ")));
        assert_eq!(lines_text(&json!({"lines": [1, 2, 3, 4, 5, 6, 7]})), "1,2,3,4,5,6,…");
        assert_eq!(lines_text(&json!({"line": 9})), "9");
        assert_eq!(branch_text(&json!({"name": "b", "days": 0.0, "ahead": 3, "stale": true})), "b · 0.0일 전 · 커밋 3 · 오래됨");
        assert_eq!(py(&Value::Null), "None");
    }
}
