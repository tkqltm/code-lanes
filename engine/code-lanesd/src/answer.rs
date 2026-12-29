//! MCP 도구의 답 — 도구 하나에 답 하나(글 줄 + 구조 자료).
//! AI 가 읽으므로 우리가 지은 글은 짧은 영어 · ASCII 이고 저장소의 경로 · 이름 · 코드 줄만 그대로다. 지도 이름표는
//! 한국어일 수 있어 싣지 않는다(지도 자리는 원 id `단계/원`). 직렬화한 답 하나는 MAX_REPLY 를 넘지 않는다.

use crate::index::{is_component, Index, Step, View, Why};
use crate::registry::Refusal;
use crate::routes::Routes;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

/// 물음 하나의 단계별 시간 표식 — CODE_LANES_TIMING 이 있을 때만 켜지고(없으면 아무 일도 안 한다) 서버 일지에 `askphase 도구 단계=누적µs …` 로 남는다
pub mod laps {
    use std::cell::RefCell;
    use std::time::Instant;

    /// (시작한 때, (단계, 누적 µs) 들)
    type Marks = (Instant, Vec<(&'static str, u64)>);

    thread_local! {
        static NOW: RefCell<Option<Marks>> = const { RefCell::new(None) };
    }

    pub fn begin() {
        if std::env::var_os("CODE_LANES_TIMING").is_some() {
            NOW.with(|now| *now.borrow_mut() = Some((Instant::now(), Vec::new())));
        }
    }

    pub fn mark(stage: &'static str) {
        NOW.with(|now| {
            if let Some((start, rows)) = now.borrow_mut().as_mut() {
                rows.push((stage, start.elapsed().as_micros() as u64));
            }
        });
    }

    /// 켜져 있었으면 `단계=누적µs …` 한 줄
    pub fn end() -> Option<String> {
        NOW.with(|now| now.borrow_mut().take()).map(|(_, rows)| rows.iter().map(|(stage, us)| format!("{stage}={us}")).collect::<Vec<_>>().join(" "))
    }
}

pub enum Status {
    Fresh,
    /// 지난 지도로 답한다 — 까닭
    Stale(String),
    /// 아직 지도가 없다
    Building { state: &'static str, elapsed_s: u64 },
    /// 타입 엔진의 답이 오기 전 — 문법 읽개의 임시 답이다. 엔진이 못 푼 부름은 비어 있고, 엔진 답이 오면 지도 · 줄이 갈아 끼워진다(두 빠르기)
    Provisional,
}

pub struct Ctx<'a> {
    pub id: &'a str,
    pub root: &'a Path,
    pub commit: &'a str,
    pub status: &'a Status,
    pub view: Option<&'a View<'a>>,
    /// HTTP 길 — routes · trace 일 때만 만든다
    pub routes: Option<&'a Routes>,
    pub log: &'a Path,
    /// 서버가 알릴 것(손 규칙 잘못 등) — notes 에 싣는다
    pub warnings: &'a [String],
}

pub struct Answer {
    pub text: String,
    pub data: Value,
    pub is_error: bool,
}

/// 싣는 도구(proto/tools.json 과 같다)
/// dataflow(자료 계약)와 하위 프로세스 선은 재 보고 싣지 않았다(12-14, 공개 저장소 5개): 계약은 쓰는 곳 → 읽는 곳 이음이
/// 0개, 하위 프로세스 선은 함수 밖의 줄을 앞 함수의 부름으로 내는 틀린 선이 있었다
pub const TOOLS: &[&str] = &["find", "refs", "impact", "trace", "overview", "search", "file", "routes"];
/// {content, structuredContent, isError} 를 직렬화한 바이트의 윗선
pub const MAX_REPLY: usize = 24 * 1024 - 512;

type Args = Map<String, Value>;

/// 도구의 인자 틀 — 앞문(code-lanes mcp)이 내거는 것과 같은 파일
const SCHEMA: &str = include_str!("../../proto/tools.json");
/// 어느 도구에서나 말없이 버리는 인자(Gemini CLI 가 덧붙인다)
const DROPPED: &str = "wait_for_previous";
const DEFAULT_LIMIT: usize = 20;
/// 경로 · 이름 하나의 윗선(글자) — 한 줄이 답 윗선을 넘지 못하게
const PATH_MAX: usize = 600;
const NAME_MAX: usize = 200;
/// 짓는 중 답이 권하는 다시 묻기까지(초)
const RETRY_AFTER_S: u64 = 10;

/// 오류 답 — `error <code>: <text>`, rows = 뒤에 붙이는 후보 줄
struct Fail {
    code: &'static str,
    text: String,
    rows: Vec<(String, Value)>,
}

fn fail(code: &'static str, text: impl Into<String>) -> Fail {
    Fail { code, text: text.into(), rows: Vec::new() }
}

/// 도구 하나의 답(꾸미기 전)
#[derive(Default)]
struct Page {
    summary: String,
    /// 이번 쪽의 (글 줄, 구조 항목)
    rows: Vec<(String, Value)>,
    /// 쪽을 나누기 전 줄 수
    total: usize,
    /// 쪽에 안 드는 줄
    tail: Vec<String>,
    /// 도구만의 구조 칸
    data: Args,
    notes: Vec<String>,
    /// 읽기 알림(index_notes)도 글에 싣는다 — 빈 답(total 0)에는 늘 싣는다
    loud: bool,
}

/// 시험으로 올리기엔 근거가 없는 부름 — 수와 앞 두 파일만
fn loose_note(files: &BTreeSet<&str>) -> Option<String> {
    let first: Vec<String> = files.iter().take(2).map(|f| clean(f, PATH_MAX)).collect();
    (!first.is_empty()).then(|| format!("tests in {} call a name defined here without importing or mentioning it: check {}.", plural(files.len(), "file"), first.join(", ")))
}

/// 밖에서 온 글(경로 · 이름 · 물음) — 제어 글자 · 줄 가르개는 빈칸으로(줄 꼴을 못 깨게), 글자 방향을 뒤집는 글자와 보이지 않는 꼬리표 글자는 `?` 로, 길면 자른다
fn clean(text: &str, max: usize) -> String {
    text.chars().take(max).map(|c| if crate::plain::is_break(c) { ' ' } else if crate::plain::is_trick(c) { '?' } else { c }).collect()
}

/// 검색어를 다음 부름에 그대로 옮겨 쓸 수 있는 꼴("..")로
fn quoted(text: &str) -> String {
    Value::from(clean(text, NAME_MAX)).to_string()
}

/// 알림 글 — ASCII 가 아니면 `앞 낱말: see the log`
fn ascii_note(note: &str) -> String {
    if note.is_ascii() {
        return clean(note, PATH_MAX);
    }
    match note.split_once(": ") {
        Some((code, _)) if code.is_ascii() => format!("{code}: see the log"),
        _ => "see the log".into(),
    }
}

fn short(commit: &str) -> &str {
    let hex = commit.len() >= 4 && commit.bytes().all(|b| b.is_ascii_hexdigit());
    if hex { &commit[..commit.len().min(8)] } else { "-" }
}

fn word(status: &Status) -> &'static str {
    match status {
        Status::Fresh => "fresh",
        Status::Stale(_) => "stale",
        Status::Building { .. } => "building",
        Status::Provisional => "provisional",
    }
}

fn head(cx: &Ctx, tool: &str, summary: &str) -> String {
    format!("{tool} {}@{} {} | {summary}", cx.id, short(cx.commit), word(cx.status))
}

/// 늘 글에 싣는 알림 — 낡은 까닭 · 서버 알림
fn server_notes(cx: &Ctx) -> Vec<String> {
    let stale = match cx.status {
        Status::Stale(why) => Some(format!("stale: {}", if why.is_ascii() { clean(why, PATH_MAX) } else { "see the log".into() })),
        Status::Provisional => Some("provisional: the type engine is still reading; this answer comes from the grammar reader alone, lines the engine would add are missing, and it is replaced when the engine finishes. Ask again in a few seconds for the final answer".into()),
        _ => None,
    };
    stale.into_iter().chain(cx.warnings.iter().map(|w| ascii_note(w))).collect()
}

/// 지도가 모자란 까닭 — 윗선 알림 · 안 읽고 올린 파일 알림(영어 · ASCII)은 그대로, 나머지는 몇 줄인지만
fn reading_notes(cx: &Ctx) -> Vec<String> {
    let all = cx.view.and_then(|v| v.map.payload["index_notes"].as_array()).map_or(&[][..], Vec::as_slice);
    let (limits, others): (Vec<&Value>, Vec<&Value>) = all.iter().partition(|n| n.as_str().is_some_and(|n| (n.starts_with("limit ") || n.starts_with("listed without reading: ")) && n.is_ascii()));
    let mut out: Vec<String> = limits.iter().filter_map(|n| n.as_str()).map(|n| clean(n, PATH_MAX)).collect();
    if !others.is_empty() {
        out.push(format!("{} other reading notes", others.len()));
    }
    out
}

/// 읽개의 구멍(build.rs GAP) 가운데 물은 것과 상관있는 언어의 글. keys = None 이면 모두. "*" 는 모든 언어
fn gap_notes(view: &View, keys: Option<&BTreeSet<&str>>) -> Vec<String> {
    let all = view.map.payload["read_gaps"].as_array().map_or(&[][..], Vec::as_slice);
    all.iter()
        .filter_map(|g| g.as_str()?.strip_prefix(crate::build::GAP)?.split_once(": "))
        .filter(|(key, _)| *key == "*" || keys.is_none_or(|k| k.contains(key)))
        .map(|(_, text)| ascii_note(text))
        .collect()
}

/// 파일들의 언어 열쇠. 화면 틀 파일(.vue · .svelte · .astro)은 TS · JS 가 불러오므로 ts 의 구멍도 함께 싣는다
fn keys_of<'a>(paths: impl Iterator<Item = &'a str>) -> BTreeSet<&'static str> {
    paths.flat_map(|p| std::iter::once(language(p).1).chain([".vue", ".svelte", ".astro"].iter().any(|e| p.ends_with(e)).then_some("ts"))).collect()
}

/// 쓰지 않고 길이만 세는 쓰기 대상
struct Count(usize);

impl std::io::Write for Count {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 값 하나를 JSON 으로 쓸 때의 바이트(옮겨 담지 않고 센다)
fn json_len<T: serde::Serialize + ?Sized>(value: &T) -> usize {
    let mut count = Count(0);
    let _ = serde_json::to_writer(&mut count, value);
    count.0
}

impl Answer {
    /// MCP 도구 답으로 직렬화한 바이트 — 글 · 구조 자료를 옮겨 담지 않고 길이만 센다
    fn size(&self) -> usize {
        // {"content":[{"type":"text","text":<글>}],"structuredContent":<자료>,"isError":<참거짓>}
        let (mut text, mut data) = (Count(0), Count(0));
        let counted = serde_json::to_writer(&mut text, &self.text).and(serde_json::to_writer(&mut data, &self.data));
        match counted {
            Ok(()) => r#"{"content":[{"type":"text","text":}],"structuredContent":,"isError":}"#.len() + text.0 + data.0 + if self.is_error { 4 } else { 5 },
            Err(_) => json!({"content": [{"type": "text", "text": self.text}], "structuredContent": self.data, "isError": self.is_error}).to_string().len(),
        }
    }

    /// 줄을 다 덜어내도 넘는 답(그럴 일은 없어야 한다) — 글만 잘라 낸다
    fn cut(mut self) -> Answer {
        self.text = self.text.chars().take(MAX_REPLY / 8).collect();
        self.data = json!({"project": self.data["project"], "status": self.data["status"], "items": [], "notes": ["reply cut at the size limit"]});
        self
    }
}

fn next_call(tool: &str, args: &Args, offset: usize) -> String {
    let mut again = args.clone();
    again.retain(|name, value| name != DROPPED && !value.is_null());
    again.insert("offset".into(), json!(offset));
    let text = Value::Object(again).to_string();
    if text.len() > PATH_MAX {
        format!("{tool} with the same arguments and offset={offset}")
    } else {
        format!("{tool} {text}")
    }
}

/// 글 · 구조 답으로. 윗선을 넘으면 쪽의 줄을 뒤에서 덜고(next_offset 이 따라간다), 그래도 넘으면 꼬리 줄을 덜어낸다.
fn finish(cx: &Ctx, tool: &str, args: &Args, page: Page) -> Answer {
    let offset = number(args, "offset", 0);
    let Page { summary, mut rows, total, mut tail, mut data, notes, loud } = page;
    let mut told = server_notes(cx);
    told.extend(notes);
    let reading = reading_notes(cx);
    let loud = loud || total == 0;
    let mut probed = false;
    loop {
        let next = offset + rows.len();
        let more = (next < total).then_some(next);
        let mut lines = vec![head(cx, tool, &summary)];
        lines.extend(rows.iter().map(|r| r.0.clone()));
        lines.extend(tail.iter().cloned());
        if let Some(next) = more {
            lines.push(format!("... {} more (offset={next})", total - next));
            lines.push(format!("next: {}", next_call(tool, args, next)));
        }
        lines.extend(told.iter().chain(reading.iter().filter(|_| loud)).map(|n| format!("note: {n}")));
        let mut out = Args::new();
        out.insert("project".into(), json!(cx.id));
        out.insert("status".into(), json!(word(cx.status)));
        // 줄의 구조 자료와 덧붙일 자료는 답으로 옮겨 담는다 — 윗선을 넘어 다시 지을 때만 되돌려 받는다
        out.insert("items".into(), rows.iter_mut().map(|r| std::mem::take(&mut r.1)).collect());
        out.insert("total".into(), json!(total));
        out.insert("next_offset".into(), json!(more));
        out.insert("notes".into(), told.iter().chain(&reading).cloned().collect());
        let extra: Vec<String> = data.keys().cloned().collect();
        out.extend(std::mem::take(&mut data));
        let mut answer = Answer { text: lines.join("\n"), data: Value::Object(out), is_error: false };
        let size = answer.size();
        if size <= MAX_REPLY {
            return answer;
        }
        // 처음 넘을 때만 — 뒤 줄들이 덜어 주는 바이트를 더해, 하나씩 덜어도 어차피 계속 넘는 줄은 한꺼번에 덜어낸다(줄마다 답을 다시 짓지 않게)
        let skip = if probed { 0 } else { surely_over(&rows, answer.data["items"].as_array().map_or(&[][..], Vec::as_slice), size - MAX_REPLY) };
        probed = true;
        if let Value::Object(out) = &mut answer.data {
            if let Some(Value::Array(items)) = out.remove("items") {
                for (row, item) in rows.iter_mut().zip(items) {
                    row.1 = item;
                }
            }
            for key in extra {
                if let Some(value) = out.remove(&key) {
                    data.insert(key, value);
                }
            }
        }
        if rows.len() > 1 {
            rows.truncate(rows.len().saturating_sub(1 + skip).max(1));
        } else if tail.pop().is_none() {
            return answer.cut();
        }
    }
}

/// 뒤에서부터 덜어낼 줄 가운데, 넘친 만큼(over)에 한참 못 미쳐 덜어도 아직 넘는 줄의 수 — 줄의 글(`\n` 이음 둘 포함)과 구조 자료(쉼표 하나 포함)가 덜어 주는 바이트를
/// 그대로 더하되, 이음 줄의 숫자 자릿수 같은 몇 바이트 어긋남(FOOTER_SLACK)은 남긴다. 그만큼 덜어도 `answer.size()` 는 아직 윗선 위이므로 하나씩 덜던 길과 같은 자리에서 멈춘다
fn surely_over(rows: &[(String, Value)], items: &[Value], over: usize) -> usize {
    const FOOTER_SLACK: usize = 64;
    let (mut saved, mut skip) = (0, 0);
    for (row, item) in rows.iter().zip(items).rev().take(rows.len().saturating_sub(1)) {
        saved += json_len(&row.0) + json_len(item) + 1;
        if saved + FOOTER_SLACK >= over {
            break;
        }
        skip += 1;
    }
    skip
}

pub fn error(code: &str, text: &str) -> Answer {
    Answer { text: format!("error {code}: {text}"), data: json!({"error": code, "message": text}), is_error: true }
}

/// 프로젝트를 정한 뒤의 오류 — 후보 줄을 뒤에 붙인다
fn failed(cx: &Ctx, fail: Fail) -> Answer {
    let mut answer = error(fail.code, &fail.text);
    for row in &fail.rows {
        answer.text.push('\n');
        answer.text.push_str(&row.0);
    }
    // 지금 파일의 지도가 아니면 "없다" 도 그만큼만 믿을 수 있다
    if matches!(cx.status, Status::Stale(_) | Status::Provisional) {
        for note in server_notes(cx).iter().take(1) {
            answer.text.push_str("\nnote: ");
            answer.text.push_str(note);
        }
    }
    answer.data["project"] = json!(cx.id);
    answer.data["status"] = json!(word(cx.status));
    answer.data["items"] = fail.rows.into_iter().map(|r| r.1).filter(|item| !item.is_null()).collect();
    answer
}

pub fn refused(why: &Refusal, cwd: &str) -> Answer {
    match why {
        Refusal::NotGitRoot => error(why.code(), &format!("{} is not inside a git repository. Pass project=<repo dir>, or register it once: code-lanes add <dir>", clean(cwd, PATH_MAX))),
        _ => error(why.code(), "this folder cannot be a project. Pass project=<repo dir>."),
    }
}

pub fn unknown_project(name: &str) -> Answer {
    error("unknown_project", &format!("no project '{}'. Pass an absolute repository path.", clean(name, PATH_MAX)))
}

pub fn build_failed(why: &str, log: &Path) -> Answer {
    let why = if why.is_ascii() { clean(why, PATH_MAX) } else { "see the log".into() };
    error("build_failed", &format!("{why}. Log: {}", log.display()))
}

/// 첫 지도가 아직 없는 동안의 답 — 오류가 아니다
fn building(cx: &Ctx, tool: &str, state: &str, elapsed_s: u64) -> Answer {
    let notes = server_notes(cx);
    let mut lines = vec![head(cx, tool, &format!("reading files, {elapsed_s}s elapsed. Retry in {RETRY_AFTER_S}s; search works now."))];
    lines.extend(notes.iter().map(|n| format!("note: {n}")));
    let data = json!({"project": cx.id, "status": "building", "state": state, "elapsed_s": elapsed_s, "retry_after_s": RETRY_AFTER_S,
                      "items": [], "total": 0, "next_offset": null, "notes": notes});
    Answer { text: lines.join("\n"), data, is_error: false }
}

fn tools() -> &'static [Value] {
    static TOOLS_JSON: OnceLock<Vec<Value>> = OnceLock::new();
    TOOLS_JSON.get_or_init(|| serde_json::from_str(SCHEMA).unwrap_or_default())
}

/// 0 이상의 정수(20.0 처럼 온 것도)
fn whole(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_f64().filter(|f| f.fract() == 0.0 && (0.0..1e15).contains(f)).map(|f| f as u64))
}

/// 인자를 tools.json 의 틀로 본다 — 모르는 도구 · 이름, 빠진 것, 꼴 · 범위가 틀린 것은 고칠 값을 적어 거절
fn check(tool: &str, args: &Args) -> Result<(), Fail> {
    let bad = |text: String| fail("invalid_argument", text);
    let Some(schema) = tools().iter().find(|t| t["name"] == tool && TOOLS.contains(&tool)).map(|t| &t["inputSchema"]) else {
        return Err(bad(format!("unknown tool '{}'", clean(tool, NAME_MAX))));
    };
    let Some(known) = schema["properties"].as_object() else { return Ok(()) };
    let required: Vec<&str> = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if let Some(name) = required.iter().find(|name| args.get(**name).is_none_or(Value::is_null)) {
        return Err(bad(format!("{name} must be given; got nothing")));
    }
    for (name, value) in args {
        if name == DROPPED || value.is_null() {
            continue;
        }
        let Some(rule) = known.get(name) else {
            let takes: Vec<&str> = known.keys().map(String::as_str).collect();
            return Err(bad(format!("unknown argument '{}'; {tool} takes: {}", clean(name, NAME_MAX), takes.join(", "))));
        };
        let want = |shape: String| Err(bad(format!("{name} must be {shape}; got {}", clean(&value.to_string(), NAME_MAX))));
        match rule["type"].as_str() {
            Some("string") => {
                let Some(text) = value.as_str() else { return want("a string".into()) };
                if required.contains(&name.as_str()) && text.trim().is_empty() {
                    return want("a non-empty string".into());
                }
                if let Some(options) = rule["enum"].as_array().filter(|o| !o.contains(value)) {
                    return want(format!("one of {}", options.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")));
                }
            }
            Some("integer") => {
                let (min, max) = (rule["minimum"].as_u64().unwrap_or(0), rule["maximum"].as_u64());
                if !whole(value).is_some_and(|n| n >= min && max.is_none_or(|max| n <= max)) {
                    return want(match max {
                        Some(max) => format!("an integer {min}..{max}"),
                        None => format!("an integer >= {min}"),
                    });
                }
            }
            Some("boolean") if !value.is_boolean() => return want("true or false".into()),
            Some("array") => {
                let max = rule["maxItems"].as_u64().unwrap_or(u64::MAX);
                if !value.as_array().is_some_and(|a| a.len() as u64 <= max && a.iter().all(Value::is_string)) {
                    return want(format!("a list of at most {max} strings"));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn arg<'a>(args: &'a Args, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Value::as_str)
}

fn number(args: &Args, name: &str, default: usize) -> usize {
    args.get(name).and_then(whole).map_or(default, |n| n as usize)
}

/// 이번 쪽(offset 부터 limit 개)
fn window<'a, T>(all: &'a [T], args: &Args) -> &'a [T] {
    let from = number(args, "offset", 0).min(all.len());
    &all[from..all.len().min(from + number(args, "limit", DEFAULT_LIMIT))]
}

/// 지도 자리 `단계/원` — 흐름 규칙에 안 걸리는 파일은 없다
fn place(view: &View, rel: &str) -> Option<String> {
    // 같은 지도 · 같은 규칙이면 파일의 자리는 늘 같다 — 줄마다 규칙을 처음부터 맞춰 보지 않는다
    view.map.places.get_or(view.conf.uid, rel, || {
        view.conf.locate_flow(view.map.flow_ids.as_ref(), rel).first().map(|id| circle(id))
    })
}

/// 줄이 있는 자리 — 손 지도가 함수로 나눈 파일(flow.parts)이면 그 줄을 담은 함수의 원
fn place_at(view: &View, rel: &str, line: i32) -> Option<String> {
    match view.circle_at(rel, line) {
        Some(circles) => circles.first().map(|id| circle(id)),
        None => place(view, rel),
    }
}

fn place_of(view: &View, k: usize) -> Option<String> {
    place_at(view, view.idx.file_name(k), view.idx.line_of(k))
}

fn circle(id: &str) -> String {
    clean(&id.strip_prefix("flow:").unwrap_or(id).replacen(':', "/", 1), NAME_MAX)
}

fn tag(place: Option<String>) -> String {
    place.map_or_else(String::new, |p| format!(" [{p}]"))
}

/// 색인의 이름은 메서드 앞에 '.' 이 붙어 있을 수 있다
fn bare(name: &str) -> &str {
    name.trim_start_matches('.')
}

fn qualified(idx: &Index, k: usize) -> String {
    let (owner, name) = (idx.owner(k), bare(idx.name(k)));
    clean(&if owner.is_empty() { name.to_string() } else { format!("{owner}.{name}") }, NAME_MAX)
}

/// `path:line` — 줄이 없으면(파일 원) path 만
fn spot(path: &str, line: i32) -> String {
    let path = clean(path, PATH_MAX);
    if line > 0 { format!("{path}:{line}") } else { path }
}

fn defined(idx: &Index, k: usize) -> String {
    spot(idx.file_name(k), idx.line_of(k))
}

/// 구조 항목 — path · line · owner · at 은 그 원의 정의, evidence 는 이 줄의 근거 자리
fn item(view: &View, k: usize, grade: &str, evidence: String) -> Value {
    let idx = view.idx;
    let (owner, line) = (idx.owner(k), idx.line_of(k));
    json!({"path": clean(idx.file_name(k), PATH_MAX), "line": (line > 0).then_some(line), "name": clean(bare(idx.name(k)), NAME_MAX),
           "owner": (!owner.is_empty()).then(|| clean(owner, NAME_MAX)), "at": place_of(view, k), "grade": grade, "evidence": evidence})
}

/// 부름 선의 꼴(0 부름 · 1 이름으로 이음 · 2 씀) → 글 표시 · 구조 등급
fn mark(how: i32) -> (&'static str, &'static str) {
    match how {
        0 => ("!", "certain"),
        1 => ("?", "inferred"),
        _ => ("use", "use"),
    }
}

/// 훅이 덧붙이는 글의 윗선(글자)
const HOOK_MAX: usize = 600;
/// 정의 하나에 적는 부르는 곳
const HOOK_CALLERS: usize = 5;
/// grep 이 답하는 정의 수의 윗선 — 더 많으면 흔한 이름이라 도움이 안 된다
const HOOK_DEFS: usize = 3;

/// 훅 글 한 줄 — 머리에 목록을 붙인다
struct Line {
    head: String,
    /// (앞에 붙이는 글, 항목, 덜어낸 수)
    lists: Vec<(&'static str, Vec<String>, usize)>,
}

fn rendered(lines: &[Line]) -> String {
    let one = |line: &Line| {
        let mut out = line.head.clone();
        for (label, items, left) in line.lists.iter().filter(|list| !list.1.is_empty()) {
            out.push_str(label);
            out.push_str(&items.join(", "));
            if *left > 0 {
                out.push_str(&format!(" (+{left})"));
            }
        }
        out
    };
    lines.iter().map(one).collect::<Vec<_>>().join("\n")
}

/// HOOK_MAX 를 넘으면 가장 긴 목록의 끝 항목부터, 목록이 다 비면 끝 줄부터 던다
fn fit(mut lines: Vec<Line>) -> String {
    loop {
        let text = rendered(&lines);
        if text.chars().count() <= HOOK_MAX {
            return text;
        }
        match lines.iter_mut().flat_map(|l| l.lists.iter_mut()).filter(|l| !l.1.is_empty()).max_by_key(|l| l.1.len()) {
            Some(list) => {
                list.1.pop();
                list.2 += 1;
            }
            None => {
                lines.pop();
            }
        }
    }
}

/// 찾는 말이 이름이나 `Owner.name` 이면 그 정의와 확실히 부르는 곳
fn hook_grep(idx: &Index, q: &str) -> Vec<Line> {
    let mut text = q.trim();
    text = text.strip_prefix(r"\b").unwrap_or(text);
    while let Some(rest) = [r"\b", r"\(", "("].iter().find_map(|end| text.strip_suffix(end)) {
        text = rest;
    }
    let text = text.replace(r"\.", ".");
    let (owner, name) = text.split_once('.').map_or((None, text.as_str()), |(owner, name)| (Some(owner), name));
    let word = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$');
    if !word(name) || !owner.is_none_or(word) {
        return Vec::new();
    }
    let mut hits: Vec<usize> = (0..idx.files.len())
        .flat_map(|fk| idx.defs_in(fk))
        .filter(|&k| bare(idx.name(k)) == name && owner.is_none_or(|owner| idx.owner(k).rsplit('.').next() == Some(owner)))
        .collect();
    if owner.is_none() && !hits.iter().any(|k| !idx.is_kept_name(*k)) {
        // 화면 조각 — `Icon` 은 Icon.vue, `ShowcaseCard` 는 showcase-card.astro. 소문자로만 다른 것은 다른 말이다
        let upper = name.starts_with(char::is_uppercase);
        hits.extend(idx.parts_named(name).into_iter().filter(|k| idx.part_name(*k) == name || upper && idx.part_name(*k).contains(['-', '_'])));
    }
    prefer(&mut hits, |k| idx.is_main(k));
    // 같은 이름의 변수 · 열쇠가 많다고 선언 두셋으로 하던 답을 멈추지 않는다
    if hits.len() > HOOK_DEFS {
        prefer(&mut hits, |k| !idx.is_kept_name(k));
    }
    if hits.len() > HOOK_DEFS {
        return Vec::new();
    }
    let line = |k: usize| {
        let mut from: Vec<(&str, i32, usize)> = idx.edges(k, true).into_iter().filter(|e| e.2 == 0 && (idx.is_test(k) || !idx.is_test(e.0))).map(|e| (idx.file_name(e.0), e.1, e.0)).collect();
        from.sort_unstable();
        let mut seen = HashSet::new();
        from.retain(|e| seen.insert(e.2));
        let left = from.len().saturating_sub(HOOK_CALLERS);
        let callers = from.iter().take(HOOK_CALLERS).map(|&(file, line, who)| format!("{} {}", spot(file, line), qualified(idx, who))).collect();
        let said = if idx.is_whole_file(k) { clean(idx.part_name(k), NAME_MAX) } else { qualified(idx, k) };
        Line { head: format!("code-lanes: {said} defined {}", defined(idx, k)), lists: vec![(" | callers: ", callers, left)] }
    };
    hits.into_iter().map(line).collect()
}

/// 파일의 함수와, 그 함수를 확실히 부르는 다른 파일
fn hook_read(idx: &Index, rel: &str) -> Vec<Line> {
    let Some(&fk) = idx.fix.get(rel) else { return Vec::new() };
    let test = idx.is_test_path(fk);
    let functions: Vec<usize> = idx.defs_in(fk).filter(|&k| idx.is_function(k) && (test || !idx.is_test(k))).collect();
    let whole = idx.part_of(fk);
    let users: BTreeSet<&str> = functions
        .iter()
        .copied()
        .chain(whole)
        .flat_map(|k| idx.edges(k, true))
        .filter(|e| e.2 == 0)
        .map(|e| idx.file_name(e.0))
        .filter(|file| *file != rel && idx.fix.get(*file).is_none_or(|fk| test || !idx.is_test_path(*fk)))
        .collect();
    if functions.is_empty() && users.is_empty() {
        return Vec::new();
    }
    let names = functions.iter().map(|&k| format!("{}:{}", qualified(idx, k), idx.line_of(k))).collect();
    let users = users.into_iter().map(|file| clean(file, PATH_MAX)).collect();
    vec![Line { head: format!("code-lanes: {}", clean(rel, PATH_MAX)), lists: vec![(" functions: ", names, 0), (" | called from: ", users, 0)] }]
}

/// 앞의 `**/` 를 뗀 나머지가 지도의 파일 하나만 가리키면 그 파일
fn hook_glob<'a>(idx: &'a Index, q: &str) -> Option<&'a str> {
    let mut rest = q.trim();
    while let Some(tail) = rest.strip_prefix("**/") {
        rest = tail;
    }
    let pattern = glob::Pattern::new(rest).ok().filter(|_| !rest.is_empty())?;
    let opts = glob::MatchOptions { require_literal_separator: true, ..Default::default() };
    let hit = |file: &str| std::iter::once(0).chain(file.match_indices('/').map(|(i, _)| i + 1)).any(|at| pattern.matches_with(&file[at..], opts));
    let mut found = idx.files.iter().filter(|file| hit(file));
    found.next().filter(|_| found.next().is_none()).map(String::as_str)
}

/// 훅이 도구 결과에 덧붙일 글(영어, 확실한 선만, HOOK_MAX 까지). 답할 것이 없으면 "". 색인이 메모리에 있을 때 부른다
pub fn hook(idx: &Index, root: &Path, kind: &str, q: &str) -> String {
    let lines = match kind {
        "grep" => hook_grep(idx, q),
        "read" if q.starts_with('/') => within(root, q).map_or_else(Vec::new, |rel| hook_read(idx, &rel)),
        "glob" => hook_glob(idx, q).map_or_else(Vec::new, |rel| hook_read(idx, rel)),
        _ => Vec::new(),
    };
    fit(lines)
}

/// 절대 경로가 뿌리 안을 가리키면 뿌리 기준 경로
fn within(root: &Path, full: &str) -> Option<String> {
    let (full, base) = (Path::new(full), root.canonicalize().unwrap_or_else(|_| root.to_path_buf()));
    // 받은 꼴 → 정리한 뿌리 → 링크를 따라간 꼴
    let rel = full.strip_prefix(root).or_else(|_| full.strip_prefix(&base)).ok().map(Path::to_path_buf).or_else(|| {
        crate::gate::real_missing(Path::new("/"), full)?.strip_prefix(&base).ok().map(Path::to_path_buf)
    });
    rel.as_deref().and_then(Path::to_str).and_then(|rel| crate::gate::safe_rel(root, rel).ok())
}

/// 인자의 경로를 뿌리 기준으로 — 뿌리 안을 가리키는 절대 경로는 앞을 뗀다
fn path_arg(cx: &Ctx, given: &str) -> Result<String, Fail> {
    let text = given.trim();
    let outside = || fail("path_outside_project", format!("'{}' is outside {}. Use a path relative to the repository root.", clean(text, PATH_MAX), cx.root.display()));
    if !text.starts_with('/') {
        return crate::gate::safe_rel(cx.root, text).map_err(|_| outside());
    }
    within(cx.root, text).ok_or_else(outside)
}

/// 하나라도 맞으면 맞는 것만 남긴다
fn prefer(hits: &mut Vec<usize>, fits: impl Fn(usize) -> bool) {
    if hits.iter().any(|k| fits(*k)) {
        hits.retain(|k| fits(*k));
    }
}

/// 정의의 종류 글
fn what_of(idx: &Index, k: usize) -> &'static str {
    match () {
        _ if idx.is_class(k) => "class",
        _ if !idx.is_whole_file(k) => "function",
        _ if is_component(idx.file_name(k)) => "component",
        _ => "file",
    }
}

/// 글로 찾을 때 쓸 이름 — 파일 자체인 원은 확장자를 뗀 이름(쓰는 쪽에는 그 이름이 적혀 있다)
fn written(idx: &Index, k: usize) -> &str {
    if idx.is_whole_file(k) { idx.part_name(k) } else { bare(idx.name(k)) }
}

/// 이름이 given 인, 파일이 곧 정의인 것(`Icon` → `ui/Icon.vue`) — 꼭 같은 이름, 시험 아닌 것이 있으면 그것만
fn parts(view: &View, given: &str) -> Vec<usize> {
    let text = given.trim().trim_end_matches("()");
    let mut hits = view.idx.parts_named(text);
    prefer(&mut hits, |k| view.idx.part_name(k) == text);
    prefer(&mut hits, |k| view.idx.is_main(k));
    hits
}

/// 부름은 닿는데 정의 줄을 모르는 이름(다시 내보낸 것 · 매크로가 만든 것) — 앞에 파일이나 폴더 이름을 붙이면(`toml.get_value`) 그 파일의 것만
fn strays(view: &View, given: &str) -> Vec<usize> {
    let idx = view.idx;
    let text = given.trim().trim_end_matches("()");
    let mut hits = idx.strays_named(&text.to_lowercase());
    if let Some((owner, name)) = text.rsplit_once("::").or_else(|| text.rsplit_once('.')).filter(|_| hits.is_empty()) {
        let owner = owner.rsplit(['.', ':']).next().unwrap_or(owner);
        hits = idx.strays_named(&name.to_lowercase()).into_iter().filter(|k| {
            let mut parts = idx.file_name(*k).rsplit('/');
            parts.next().and_then(|f| f.split('.').next()) == Some(owner) || parts.next() == Some(owner)
        }).collect();
    }
    prefer(&mut hits, |k| text.ends_with(bare(idx.name(k))));
    prefer(&mut hits, |k| idx.is_main(k));
    hits
}

/// 이름 하나가 가리키는 함수 · 클래스
struct Named {
    /// 답할 정의. 여럿이면 되묻는다
    hits: Vec<usize>,
    /// 이름이 같지만 답에 들지 않는 정의 — 답에 한 줄로 알린다(없는 것으로 읽히지 않게)
    beside: Vec<usize>,
}

/// 이름 · `Owner.name` · `Owner::name` 으로 정의 찾기 — 선언한 함수 · 클래스가 답하고, 함수를 담은 변수 · 열쇠는 물은 글에 더 가까울 때만 앞선다(`engine` 과 `Engine`).
/// 선언 하나로 하던 답은 되묻기로 바꾸지 않는다
fn named(view: &View, given: &str) -> Named {
    let (mut declared, mut held, nearer) = rivals(view, given);
    match (declared.len(), held.len()) {
        (0, _) => Named { hits: held, beside: Vec::new() },
        (_, 1) if nearer => Named { hits: held, beside: declared },
        (1, _) => Named { hits: declared, beside: held },
        _ if nearer => {
            held.append(&mut declared);
            Named { hits: held, beside: Vec::new() }
        }
        _ => {
            declared.append(&mut held);
            Named { hits: declared, beside: Vec::new() }
        }
    }
}

/// `named` 에 화면 조각까지, 그래도 없으면 정의 줄을 모르는 이름까지 — 함수 하나로 하던 답은 그대로 두고 조각은 알림에 적는다. 조각만 대소문자까지 같거나(`Button` 을 물었는데 함수는 `button`)
/// 같은 이름의 함수가 시험에만 있으면 조각이 답이다
fn named_whole(view: &View, given: &str) -> Named {
    let (Named { mut hits, mut beside }, mut whole) = (named(view, given), parts(view, given));
    let text = given.trim().trim_end_matches("()");
    let only = |fits: &dyn Fn(usize) -> bool, of_hit: &dyn Fn(usize) -> bool| whole.iter().any(|k| fits(*k)) && !hits.iter().any(|k| of_hit(*k));
    let nearer = only(&|k| view.idx.part_name(k) == text, &|k| text.ends_with(bare(view.idx.name(k)))) || only(&|k| view.idx.is_main(k), &|k| view.idx.is_main(k));
    match hits.len() {
        0 if whole.is_empty() => hits = strays(view, given),
        _ if whole.is_empty() => {}
        0 => hits = whole,
        _ if nearer => {
            hits.append(&mut beside);
            (hits, beside) = (whole, hits);
        }
        1 => beside.append(&mut whole),
        _ => hits.append(&mut whole),
    }
    // 정의는 여기 있는데 부름은 다른 파일의 선언 · 다시 내보낸 이름에 닿은 것 — 말하지 않으면 부르는 곳이 적은 것으로 읽힌다
    let names: Vec<&str> = hits.iter().map(|k| bare(view.idx.name(*k))).collect();
    let loose = strays(view, given).into_iter().filter(|k| names.contains(&bare(view.idx.name(*k))) && !hits.contains(k));
    match hits.len() {
        0 => {}
        1 => beside.extend(loose),
        _ => hits.extend(loose.collect::<Vec<_>>()),
    }
    Named { hits, beside }
}

/// 이름이 같은 (선언한 함수 · 클래스, 함수를 담은 변수 · 열쇠, 담은 것이 물은 글에 더 가까운가). 선언보다 먼 담은 이름(시험의 가짜 객체 `{ load: vi.fn() }`)은 들지 않는다
fn rivals(view: &View, given: &str) -> (Vec<usize>, Vec<usize>, bool) {
    let kept = |k: usize| view.idx.is_kept_name(k);
    let declared = named_by(view, given, &|k| !kept(k));
    let versus = view.versus(given, &declared);
    let held = named_by(view, given, &|k| kept(k) && versus(k).is_le());
    let nearer = held.first().is_some_and(|k| versus(*k).is_lt());
    (declared, held, nearer)
}

/// fits 인 것 가운데서 — 대소문자까지 같은 것, 시험 아닌 것이 있으면 그것만
fn named_by(view: &View, given: &str, fits: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let idx = view.idx;
    let exact = |name: &str| -> Vec<usize> { view.exact_syms(name).into_iter().filter(|k| fits(*k)).collect() };
    let text = given.trim().trim_end_matches("()");
    let (mut hits, mut want) = (Vec::new(), text);
    if let Some((owner, name)) = text.rsplit_once("::").or_else(|| text.rsplit_once('.')).filter(|(owner, name)| !owner.is_empty() && !name.is_empty()) {
        let owner = owner.rsplit(['.', ':']).next().unwrap_or(owner);
        let all = exact(name);
        hits = all.iter().copied().filter(|k| idx.owner(*k).rsplit('.').next().is_some_and(|o| o.eq_ignore_ascii_case(owner))).collect();
        if hits.is_empty() {
            // 모듈 · 꾸러미 이름으로 부른 꼴(store.save · pkg.Func) — 파일 이름이나 그 폴더 이름
            hits = all.iter().copied().filter(|k| {
                let mut parts = idx.file_name(*k).rsplit('/');
                let stem = parts.next().and_then(|f| f.split('.').next());
                stem == Some(owner) || parts.next() == Some(owner)
            }).collect();
        }
        if !hits.is_empty() {
            want = name;
        }
    }
    if hits.is_empty() && !text.is_empty() {
        hits = exact(text);
    }
    prefer(&mut hits, |k| bare(idx.name(k)) == bare(want));
    prefer(&mut hits, |k| idx.is_main(k));
    hits
}

/// 가까운 이름 셋까지 — 이름이 든 것, 없으면 뒤 글자를 하나씩 떼어 가며(세 글자까지)
fn close_names(view: &View, name: &str) -> Vec<String> {
    let mut hits = view.closest_symbols(&name.to_lowercase());
    prefer(&mut hits, |k| view.idx.is_main(k));
    hits.sort_by_key(|k| view.idx.is_kept_name(*k));
    hits.iter().take(3).map(|k| format!("{} ({})", qualified(view.idx, *k), defined(view.idx, *k))).collect()
}

/// `path:line` 꼴인가 — 앞이 파일로 보일 때만
fn file_line(text: &str) -> Option<(&str, i32)> {
    let (path, line) = text.rsplit_once(':')?;
    let line = line.parse().ok().filter(|l| *l > 0)?;
    (path.contains(['/', '.']) && !path.ends_with(':')).then_some((path, line))
}

/// 함수 · 클래스 한 줄 — 부르는 곳 수 · 시험 수까지
fn counted(view: &View, k: usize, callers: usize, tests: usize) -> String {
    let (idx, what) = (view.idx, what_of(view.idx, k));
    let name = if idx.is_whole_file(k) { clean(idx.part_name(k), NAME_MAX) } else { qualified(idx, k) };
    format!("{} {name}{} {what} callers={callers}{} tests={tests}", defined(idx, k), tag(place_of(view, k)), more_guessed(unplaced_callers(view.idx, k)))
}

/// 알림 한 줄에 적는, 이름이 같지만 답에 들지 않은 정의의 수
const BESIDE: usize = 3;

/// 이름이 같지만 답에 들지 않은 정의 — 자리와 부르는 곳 수, 그것을 묻는 법
fn beside_note(view: &View, arg_name: &str, given: &str, beside: &[usize]) -> Option<String> {
    let rows: Vec<String> = beside.iter().take(BESIDE).map(|k| counted(view, *k, caller_count(view.idx, *k), view.idx.tests_of(*k).len())).collect();
    let more = if beside.len() > BESIDE { format!(" (+{} more; use find)", beside.len() - BESIDE) } else { String::new() };
    (!rows.is_empty()).then(|| format!("'{}' also names {}{more}. Not part of this answer: retry with {arg_name}=<{}>.", clean(given.trim(), NAME_MAX), rows.join(", "), again(view.idx, beside)))
}

/// 후보 하나를 다시 물을 때 쓸 꼴 — 줄이 없는 것은 화면 조각이면 경로만, 정의 줄을 모르는 이름이면 `파일:이름`
fn again(idx: &Index, hits: &[usize]) -> &'static str {
    let (lone, loose) = (|k: &usize| idx.is_whole_file(*k), |k: &usize| idx.is_loose(*k));
    match (hits.iter().any(|k| !lone(k) && !loose(k)), hits.iter().any(lone), hits.iter().any(loose)) {
        (false, true, false) => "file",
        (false, false, true) => "file:name",
        (_, false, false) => "file:line",
        (_, true, false) => "file:line, or the path alone where no line is shown",
        (_, _, true) => "file:line, or file:name where no line is shown",
    }
}

/// 파일 이름이나 경로로 물은 것 — (화면 조각의 원, 조각이 아닌 파일들). 이름만 적었으면 그 이름의 파일 모두
fn by_path(cx: &Ctx, view: &View, given: &str) -> (Vec<usize>, Vec<String>) {
    let idx = view.idx;
    let text = given.trim();
    if !text.contains(['.', '/']) {
        return Default::default();
    }
    let rel = path_arg(cx, text).ok();
    let found: Vec<usize> = match rel.as_ref().and_then(|rel| idx.fix.get(rel)) {
        Some(fk) => vec![*fk],
        None => (0..idx.files.len()).filter(|fk| idx.files[*fk].strip_suffix(text).is_some_and(|head| head.ends_with('/'))).collect(),
    };
    let (mut whole, mut other) = (Vec::new(), Vec::new());
    for fk in found {
        match idx.part_of(fk) {
            Some(k) => whole.push(k),
            None => other.push(idx.files[fk].clone()),
        }
    }
    prefer(&mut whole, |k| idx.is_main(k));
    (whole, other)
}

/// `path:name` · `path:Owner.name` — 그 파일의 그 이름인 정의, 없으면 정의 줄 없이 부름만 닿은 그 이름. 앞이 지도에 든 파일이 아니거나 그 이름이 없으면 None
fn name_in(cx: &Ctx, view: &View, given: &str) -> Option<Vec<usize>> {
    let idx = view.idx;
    let (path, name) = given.trim().trim_end_matches("()").rsplit_once(':').filter(|(path, name)| path.contains(['/', '.']) && !path.ends_with(':') && !name.is_empty())?;
    let fk = *idx.fix.get(&path_arg(cx, path).ok()?)?;
    let tail = format!(".{name}");
    let mut hits: Vec<usize> = idx.defs_in(fk).filter(|k| bare(idx.name(*k)) == name || qualified(idx, *k) == name || qualified(idx, *k).ends_with(&tail)).collect();
    if hits.is_empty() {
        hits = idx.strays_named(&name.to_lowercase()).into_iter().filter(|k| idx.file_name(*k) == idx.files[fk] && bare(idx.name(*k)) == name).collect();
    }
    (!hits.is_empty()).then_some(hits)
}

/// 자리는 알지만 함수 · 클래스가 아니라 부르는 곳을 적어 두지 않은 이름의 답
fn uncalled(idx: &Index, k: usize, what: &str, text: &str) -> Fail {
    let name = text.rsplit(['.', ':']).next().unwrap_or(text);
    fail("unknown_symbol", format!("'{}' is a {what} at {}, not a function or class; the map keeps no callers of it. Try search {{\"pattern\":{}}}.", clean(text, NAME_MAX), defined(idx, k), quoted(name)))
}

/// 그 줄이 적은 나열 전용 이름(`find` 가 `spec` · `value` 로 알려 준 자리)으로 답할 정의 — 부름이 정의 줄 없이 그 파일의 그 이름에 닿았으면 그것,
/// 몸 없는 선언이면 이름이 같은 하나뿐인 정의(어디의 것인지 notes 에)
fn told_at(view: &View, fk: usize, line: i32, notes: &mut Vec<String>) -> Option<usize> {
    let idx = view.idx;
    let listed = idx.listed_at(fk, line);
    let stray = |k: usize| idx.strays_named(&bare(idx.name(k)).to_lowercase()).into_iter().find(|s| idx.file_name(*s) == idx.files[fk] && bare(idx.name(*s)) == bare(idx.name(k)));
    listed.iter().find_map(|k| stray(*k)).or_else(|| {
        let k = *listed.iter().find(|k| idx.listed_kind(**k) == Some("spec"))?;
        let [only] = named(view, bare(idx.name(k))).hits[..] else { return None };
        notes.push(format!("{} only declares '{}'; this answers its one definition, {}.", defined(idx, k), clean(bare(idx.name(k)), NAME_MAX), defined(idx, only)));
        Some(only)
    })
}

/// 인자 arg 의 글 → 정의 하나(이름이 같은 다른 것이 있으면 그 알림은 notes 에). 여럿 · 없음은 다음에 할 일을 적은 오류
fn resolve(cx: &Ctx, view: &View, arg_name: &str, given: &str, notes: &mut Vec<String>) -> Result<usize, Fail> {
    let idx = view.idx;
    if let Some((path, line)) = file_line(given.trim()) {
        let rel = path_arg(cx, path)?;
        let shown = clean(&rel, PATH_MAX);
        let Some(&fk) = idx.fix.get(&rel) else {
            return Err(fail("unknown_symbol", format!("{shown} is not in the map (not code, over a limit, or new). Use search.")));
        };
        // 그 줄에서 시작하는 정의가 먼저(후보를 file:line 으로 다시 물을 때), 다음은 그 줄이 적은 이름, 없으면 그 줄을 담은 함수
        if let Some(k) = idx.defs_in(fk).find(|k| idx.line_of(*k) == line).or_else(|| told_at(view, fk, line, notes)).or_else(|| idx.holder(&rel, line)) {
            return Ok(k);
        }
        return Err(match idx.listed_at(fk, line).iter().find_map(|k| Some((*k, idx.listed_kind(*k)?))) {
            // 몸 없는 선언의 정의가 여럿이면 이름으로 되묻는다
            Some((k, "spec")) if named(view, bare(idx.name(k))).hits.len() > 1 => return resolve(cx, view, arg_name, bare(idx.name(k)), notes),
            Some((k, what)) => uncalled(idx, k, what, bare(idx.name(k))),
            None => fail("unknown_symbol", format!("no definition at {shown}:{line}. Try file {{\"path\":{}}}.", quoted(&rel))),
        });
    }
    let Named { mut hits, beside } = match name_in(cx, view, given) {
        Some(hits) => Named { hits, beside: Vec::new() },
        None => named_whole(view, given),
    };
    let mut plain = Vec::new();
    if hits.is_empty() {
        (hits, plain) = by_path(cx, view, given);
    }
    match hits.len() {
        1 => {
            notes.extend(beside_note(view, arg_name, given, &beside));
            Ok(hits[0])
        }
        0 => {
            let text = given.trim().trim_end_matches("()");
            let name = text.rsplit(['.', ':']).next().unwrap_or(text);
            // 함수 · 클래스는 아니지만 자리를 아는 이름 — 없다고 하지 않고 무엇인지와 자리를 말한다
            if let Some((k, what)) = listed_by(view, given, &|_| true).first().and_then(|k| Some((*k, idx.listed_kind(*k)?))) {
                return Err(uncalled(idx, k, what, text));
            }
            if let Some(path) = plain.first() {
                let more = if plain.len() > 1 { format!(" ({} files have that name)", plain.len()) } else { String::new() };
                return Err(fail("unknown_symbol", format!("{} is a file, not a function{more}. Its functions and the files that use it: file {{\"path\":{}}}.", clean(path, PATH_MAX), quoted(path))));
            }
            let close = close_names(view, name);
            let next = if close.is_empty() {
                format!("Try search {{\"pattern\":{}}}.", quoted(name))
            } else {
                format!("Close names: {}. Or search {{\"pattern\":{}}}.", close.join(", "), quoted(name))
            };
            Err(fail("unknown_symbol", format!("no definition named '{}'. {next}", clean(text, NAME_MAX))))
        }
        n => {
            // 선언한 것 열, 담은 것 열, 화면 조각 열까지 따로 — 전에 보이던 후보가 밀려 빠지지 않게
            let mut seen = [0, 0, 0, 0];
            let again = match again(idx, &hits).split_once(',') {
                Some((first, rest)) => format!("<{first}>,{rest}"),
                None => format!("<{}>", again(idx, &hits)),
            };
            let shown: Vec<usize> = hits.into_iter().filter(|k| {
                let lane = if idx.is_loose(*k) { 3 } else if idx.is_whole_file(*k) { 2 } else { usize::from(idx.is_kept_name(*k)) };
                seen[lane] += 1;
                seen[lane] <= 10
            }).collect();
            let rows = shown.iter().map(|k| {
                let line = format!("{} {}{}", defined(idx, *k), qualified(idx, *k), tag(place_of(view, *k)));
                (line, item(view, *k, "certain", defined(idx, *k)))
            });
            let mut rows: Vec<(String, Value)> = rows.collect();
            if n > shown.len() {
                rows.push((format!("... {} more; use find", n - shown.len()), Value::Null));
            }
            let mut why = fail("ambiguous_symbol", format!("'{}' has {n} definitions; retry with {arg_name}={}:", clean(given.trim(), NAME_MAX), clean(&again, NAME_MAX)));
            why.rows = rows;
            Err(why)
        }
    }
}

/// 부르는 곳(시험이 아닌 것만 — 물은 것이 시험이면 다)
fn caller_count(idx: &Index, k: usize) -> usize {
    let mut seen: Vec<usize> = idx.edges(k, true).into_iter().map(|e| e.0).filter(|from| idx.is_test(k) || !idx.is_test(*from)).collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

/// 그 파일의 같은 이름 정의 가운데 어느 것을 부르는지 모르는 곳(k 를 부른다고 이미 아는 곳은 빼고)
fn unplaced_callers(idx: &Index, k: usize) -> usize {
    let Some(loose) = idx.loose_of(k) else { return 0 };
    let known: HashSet<usize> = idx.edges(k, true).into_iter().map(|e| e.0).collect();
    let more: HashSet<usize> = idx.edges(loose, true).into_iter().map(|e| e.0).filter(|from| !known.contains(from) && (idx.is_test(k) || !idx.is_test(*from))).collect();
    more.len()
}

/// 그 가운데 확실한 부름으로 부르는 곳 — 이름 짐작이 순위를 흐리지 않게
fn certain_callers(idx: &Index, k: usize) -> usize {
    let mut seen: Vec<usize> = idx.edges(k, true).into_iter().filter(|e| e.2 == 0 && !idx.is_test(e.0)).map(|e| e.0).collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

/// 나열 전용 정의(`spec` · `local` · `type` · `module` · `value` — 함수 · 클래스가 아닌 이름) 가운데 이름이 같은 것. `named` 와 같은 규칙: `Owner.name` · `Owner::name`,
/// 대소문자까지 같은 것 먼저, 시험 아닌 것이 있으면 그것만. fits 인 것 가운데서
fn listed_by(view: &View, given: &str, fits: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let idx = view.idx;
    let exact = |name: &str| view.listed_syms(&name.to_lowercase(), true).into_iter().filter(|k| fits(*k));
    let text = given.trim().trim_end_matches("()");
    if text.is_empty() {
        return Vec::new();
    }
    let (mut hits, mut want) = (Vec::new(), text);
    if let Some((owner, name)) = text.rsplit_once("::").or_else(|| text.rsplit_once('.')).filter(|(owner, name)| !owner.is_empty() && !name.is_empty()) {
        let owner = owner.rsplit(['.', ':']).next().unwrap_or(owner);
        hits = exact(name).filter(|k| idx.owner(*k).rsplit('.').next().is_some_and(|o| o.eq_ignore_ascii_case(owner))).collect();
        if !hits.is_empty() {
            want = name;
        }
    }
    if hits.is_empty() {
        hits = exact(text).collect();
    }
    prefer(&mut hits, |k| bare(idx.name(k)) == bare(want));
    prefer(&mut hits, |k| idx.is_main(k));
    hits
}

/// 이름으로 찾은 정의(낼 차례대로) · 변수 · 열쇠 · 별칭의 이름만 맞았거나 아무것도 없는가.
/// 먼저 선언(함수 · 클래스 · 형 · 몸 없는 선언 · 모듈)만으로 답을 정하고, 변수 · 열쇠 · 별칭의 이름은 그 답을 하나도 지우지 않은 채 더한다
fn find_names(view: &View, query: &str) -> (Vec<usize>, bool) {
    let idx = view.idx;
    let (kept, shown) = (|k: usize| idx.is_kept_name(k), |k: usize| idx.is_main(k));
    let declared = |k: usize| !kept(k);
    let text = query.trim().trim_end_matches("()");
    let low = text.to_lowercase();
    let holding = |fits: &dyn Fn(usize) -> bool| -> (Vec<usize>, Vec<usize>) { (view.search_symbols(&low).into_iter().filter(|k| fits(*k)).collect(), view.listed_syms(&low, false).into_iter().filter(|k| fits(*k)).collect()) };
    // 이름이 같은 함수 · 클래스가 없으면 이름이 든 것을 찾는다 — 같은 이름의 나열 전용 정의가 있어도 이 걸음을 건너뛰지 않는다.
    // 나열 전용은 같은 이름이 하나라도 있으면 그것만 두고, 없으면 이름이 든 것을 나열한다. 시험 아닌 것이 있으면 시험 것은 감춘다
    let (mut exact, held, _) = rivals(view, query);
    let (mut listed, mut part) = (listed_by(view, query, &declared), Vec::new());
    if exact.is_empty() {
        let (mut hits, mut only) = holding(&declared);
        prefer(&mut hits, shown);
        if listed.is_empty() {
            prefer(&mut only, shown);
            only.retain(|k| shown(*k) || !hits.iter().any(|h| shown(*h)));
            hits.extend(only);
        }
        part = hits;
    } else if exact.iter().any(|k| shown(*k)) {
        listed.retain(|k| shown(*k));
    }
    exact.extend(listed);
    let lone = exact.is_empty() && part.is_empty();
    // 변수 · 열쇠 · 별칭의 이름 — 대소문자와 시험은 같은 규칙
    let mut more = held;
    more.extend(listed_by(view, query, &kept));
    let want = bare(text.rsplit(['.', ':']).next().unwrap_or(text));
    let same = |k: usize| bare(idx.name(k)) == want;
    if exact.iter().chain(&more).any(|k| same(*k)) {
        more.retain(|k| same(*k));
    }
    if exact.iter().chain(&more).any(|k| shown(*k)) {
        more.retain(|k| shown(*k));
    }
    if exact.is_empty() && more.is_empty() {
        let (mut hits, only) = holding(&kept);
        hits.extend(only);
        if part.iter().chain(&hits).any(|k| shown(*k)) {
            hits.retain(|k| shown(*k));
        }
        part.extend(hits);
    }
    exact.extend(more);
    (view.ranked(query, exact, part, DEFAULT_LIMIT), lone)
}

/// 찾은 이름에 화면 조각을 끼운다 — 이름이 꼭 같은 함수 · 클래스 바로 뒤, 그런 것이 없으면 맨 앞. 이름이 같은 것이 하나도 없으면 이름이 든 조각을 이름이 든 함수 뒤에
fn with_parts(view: &View, query: &str, hits: &mut Vec<usize>) {
    let idx = view.idx;
    let text = query.trim().trim_end_matches("()");
    let real = |k: &usize| idx.listed_kind(*k).is_none() && !idx.is_kept_name(*k);
    let same = parts(view, query);
    let exact = hits.iter().take_while(|k| real(k) && text.ends_with(bare(idx.name(**k)))).count();
    if !same.is_empty() {
        hits.splice(exact..exact, same);
    } else if exact == 0 {
        // 같은 이름의 함수 · 조각이 없으면 부름만 닿는 이름도
        hits.splice(0..0, strays(view, query));
        let mut more = idx.parts_holding(text);
        prefer(&mut more, |k| idx.is_main(k));
        let at = hits.iter().rposition(real).map_or(0, |k| k + 1);
        hits.splice(at..at, more);
    }
}

fn find(view: &View, args: &Args) -> Page {
    let idx = view.idx;
    let kind = arg(args, "kind").unwrap_or("symbol");
    let given = arg(args, "query").unwrap_or("").trim();
    let query = if kind == "symbol" { view.without_sigil(given) } else { given };
    let low = query.to_lowercase();
    let none = || vec![format!("no definition or file matches '{}'. The map lists functions, classes, types, declarations, file-level variables and constants, and files, but not local names; try search {{\"pattern\":{}}}.", clean(given, NAME_MAX), quoted(given))];
    let (mut hits, mut lone) = (Vec::new(), false);
    if kind == "symbol" {
        (hits, lone) = find_names(view, query);
        with_parts(view, query, &mut hits);
    }
    let mut files: Vec<usize> = Vec::new();
    let unread = unread_of(view);
    // 이름 답이 없을 때, 그리고 변수 · 상수의 이름만 맞을 때(`errors` — 변수이자 errors/ 폴더) 파일도 찾는다
    if kind == "file" || lone {
        files = idx.lower_files().containing(&low).into_iter().map(|fk| fk as usize).collect();
        // 화면 조각으로 이미 낸 파일은 두 번 내지 않는다
        let told: HashSet<&str> = hits.iter().filter(|k| idx.is_whole_file(**k)).map(|k| idx.file_name(*k)).collect();
        files.retain(|fk| !told.contains(idx.files[*fk].as_str()));
        // 읽는 파일이 먼저 — 읽지 않는 파일(그림 · 문서 · 설정)이 많아도 코드 파일이 첫 쪽 밖으로 밀리지 않게
        files.sort_by_cached_key(|fk| (unread.contains(idx.files[*fk].as_str()), !idx.files[*fk].rsplit('/').next().unwrap_or("").to_lowercase().contains(&low), idx.files[*fk].clone()));
    }
    let total;
    // 0 을 보인 줄의 파일 — 그 언어의 구멍을 말한다
    let mut zeros: Vec<&str> = Vec::new();
    let rows: Vec<(String, Value)> = if kind == "node" {
        let flow = &view.map.payload["_flow_files"];
        let mut circles: Vec<(String, usize)> = view.map.payload["flow"]["nodes"].as_array().into_iter().flatten().filter_map(|n| n["id"].as_str())
            .map(|id| (circle(id), flow[id].as_array().map_or(0, Vec::len)))
            .filter(|(name, _)| name.to_lowercase().contains(&low))
            .collect();
        circles.sort();
        total = circles.len();
        window(&circles, args).iter().map(|(name, n)| (format!("{name} {n} files"), json!({"name": name, "files": n}))).collect()
    } else {
        enum Hit {
            Name(usize),
            File(usize),
        }
        let all: Vec<Hit> = hits.iter().map(|k| Hit::Name(*k)).chain(files.iter().map(|fk| Hit::File(*fk))).collect();
        total = all.len();
        window(&all, args).iter().map(|hit| {
            let k = match hit {
                Hit::Name(k) => *k,
                Hit::File(fk) => {
                    let path = &idx.files[*fk];
                    let (used, tests) = (idx.users_of(*fk).filter(|u| !idx.is_test_path(*u)).count(), idx.file_tests(*fk).count());
                    let quiet = unread.contains(path.as_str());
                    if !quiet && (used == 0 || tests == 0) {
                        zeros.push(path);
                    }
                    let at = place(view, path);
                    let tested = if quiet { " (not read)".to_string() } else { format!(" tests={tests}{}", more_guessed(idx.maybe_file_tests(*fk).count())) };
                    let line = format!("{}{} file used_by={}{}{tested}", clean(path, PATH_MAX), tag(at.clone()), used_text(used, quiet), more_guessed(maybe_used_by(idx, *fk)));
                    let mut row = json!({"path": clean(path, PATH_MAX), "line": null, "name": null, "owner": null, "at": at, "grade": "certain", "evidence": clean(path, PATH_MAX)});
                    if quiet {
                        row["unread"] = json!(true);
                    }
                    return (line, row);
                }
            };
            // 나열 전용(종류 칸이 spec · local · type · module · value)은 부르는 곳 · 시험 수가 없다
            if let Some(what) = idx.listed_kind(k) {
                let line = format!("{} {}{} {what}", defined(idx, k), qualified(idx, k), tag(place_of(view, k)));
                let mut row = item(view, k, "certain", defined(idx, k));
                row["kind"] = json!(what);
                return (line, row);
            }
            let (callers, tests) = (caller_count(idx, k), idx.tests_of(k).len());
            if callers == 0 || tests == 0 {
                zeros.push(idx.file_name(k));
            }
            let mut row = item(view, k, "certain", defined(idx, k));
            if idx.is_whole_file(k) {
                row["name"] = json!(clean(idx.part_name(k), NAME_MAX));
                row["kind"] = json!(what_of(idx, k));
            }
            (counted(view, k, callers, tests), row)
        }).collect()
    };
    let notes = gap_notes(view, (total > 0).then(|| keys_of(zeros.into_iter())).as_ref());
    Page { summary: format!("'{}': {total}", clean(given, NAME_MAX)), rows, total, tail: if total == 0 { none() } else { Vec::new() }, notes, ..Page::default() }
}

/// 부르는 곳(up) · 부르는 것 — 시험 아닌 것부터가 아니라 확실한 것 먼저, 그다음 파일 · 줄
fn neighbors(idx: &Index, k: usize, up: bool, keep_tests: bool) -> Vec<(usize, i32, i32)> {
    let mut rows: Vec<(usize, i32, i32)> = idx.edges(k, up).into_iter().filter(|e| keep_tests || !up || !idx.is_test(e.0)).collect();
    if up {
        rows.sort_by_key(|e| (e.2, idx.file_name(e.0), e.1, e.0));
    } else {
        rows.sort_by_key(|e| (e.2, e.1, e.0));
    }
    rows
}

/// 정의의 자리 — 어느 정의인지 모르는 원이면 후보 줄까지: `lib/set.rs (line 10, 24 or 31)`
fn whereabouts(idx: &Index, k: usize) -> String {
    if !idx.is_loose(k) {
        return defined(idx, k);
    }
    let lines: Vec<i32> = idx.spots_of(k).into_iter().map(|t| idx.line_of(t)).collect();
    let shown: Vec<String> = lines.iter().take(LISTED).map(i32::to_string).collect();
    let which = match shown.split_last() {
        None => String::new(),
        Some((last, [])) => format!(" (line {last})"),
        Some(_) if lines.len() > shown.len() => format!(" (one of {} definitions of that name: line {}, ...)", lines.len(), shown.join(", ")),
        Some((last, rest)) => format!(" (line {} or {last})", rest.join(", ")),
    };
    format!("{}{which}", clean(idx.file_name(k), PATH_MAX))
}

/// 나무의 한 줄 — (깊이, 부모, 원, 줄, 꼴)
type Twig = (usize, usize, usize, i32, i32);

/// 너비 먼저로 깊이를 정하고 나무 차례(부모 바로 아래 자식)로 편다. 한 원은 가장 얕은 곳에 한 번만
/// 부르는 곳을 물었으면 root 바로 위에는 어느 정의인지 모르는 부름(`loose_of`)도 짐작으로 넣는다
fn tree(idx: &Index, root: usize, up: bool, depth: usize) -> Vec<Twig> {
    let keep = idx.is_test(root);
    let loose = idx.loose_of(root).filter(|_| up);
    let mut seen = HashSet::from([root]);
    let mut kids: HashMap<usize, Vec<(usize, i32, i32)>> = HashMap::new();
    let mut front = vec![root];
    for _ in 0..depth {
        let mut next = Vec::new();
        for &k in &front {
            let unplaced = loose.filter(|_| k == root).into_iter().flat_map(|t| neighbors(idx, t, up, keep)).map(|(from, line, how)| (from, line, how.max(1)));
            for edge in neighbors(idx, k, up, keep).into_iter().chain(unplaced) {
                if seen.insert(edge.0) {
                    kids.entry(k).or_default().push(edge);
                    next.push(edge.0);
                }
            }
        }
        front = next;
    }
    fn lay(kids: &HashMap<usize, Vec<(usize, i32, i32)>>, at: usize, level: usize, out: &mut Vec<Twig>) {
        for &(k, line, how) in kids.get(&at).into_iter().flatten() {
            out.push((level, at, k, line, how));
            lay(kids, k, level + 1, out);
        }
    }
    let mut out = Vec::new();
    lay(&kids, root, 1, &mut out);
    out
}

fn refs(cx: &Ctx, view: &View, args: &Args) -> Result<Page, Fail> {
    let idx = view.idx;
    let mut notes = Vec::new();
    let target = resolve(cx, view, "symbol", arg(args, "symbol").unwrap_or(""), &mut notes)?;
    let direction = arg(args, "direction").unwrap_or("callers");
    let (name, at) = (qualified(idx, target), defined(idx, target));
    let whole = idx.is_whole_file(target);
    if idx.is_loose(target) {
        // 몸 없는 선언이나 값 매크로로 적힌 줄이 있으면 그 줄을 말한다
        let told = listed_by(view, bare(idx.name(target)), &|k| idx.file_name(k) == idx.file_name(target)).into_iter().take(BESIDE).map(|k| idx.line_of(k).to_string()).collect::<Vec<_>>().join(", ");
        let found = if told.is_empty() { "the map found no line there that defines it (re-exported from elsewhere, or made by a macro or generator)".to_string() } else { format!("it has no body the map reads there: declared at line {told}") };
        notes.push(format!("the calls lead to '{}' in {}, but {found}.", clean(bare(idx.name(target)), NAME_MAX), clean(idx.file_name(target), PATH_MAX)));
    }
    let mut tests = idx.tests_of(target);
    let (loose, known) = (idx.loose_of(target), tests.len());
    for (node, file, line, how) in loose.into_iter().flat_map(|t| idx.tests_of(t)) {
        if !tests[..known].iter().any(|t| (t.0, t.1) == (node, file)) {
            tests.push((node, file, line, if how == 0 { 1 } else { how }));
        }
    }
    if let Some(loose) = loose.filter(|t| direction != "callees" && (tests.len() > known || !neighbors(idx, *t, true, idx.is_test(target)).is_empty())) {
        let (name, times) = (clean(bare(idx.name(target)), NAME_MAX), idx.spots_of(loose).len());
        if times > 1 {
            notes.push(format!("{} defines '{name}' {times} times, and for some calls the map knows only the file and the name; they are listed here marked ?. Read the cited line to see which one it calls.", clean(idx.file_name(target), PATH_MAX)));
        }
    }
    let (summary, total, rows) = if direction == "tests" {
        // 꼴: 0 부름 · 1 짐작 · 2 씀 · 3 이름 · 4 파일
        let graded = |how: i32| match how {
            0 => mark(0),
            2 => mark(2),
            _ => mark(1),
        };
        tests.sort_by(|a, b| (a.3, a.1, a.2).cmp(&(b.3, b.1, b.2)));
        let rows = window(&tests, args).iter().map(|&(node, file, line, how)| {
            let (shown, grade) = graded(how);
            let label = node.map_or_else(|| file.rsplit('/').next().unwrap_or(file).to_string(), |k| qualified(idx, k));
            let text = format!("{} {}{} {shown}", spot(file, line), clean(&label, NAME_MAX), tag(place_at(view, file, line)));
            let row = node.map_or_else(
                || json!({"path": clean(file, PATH_MAX), "line": (line > 0).then_some(line), "name": clean(&label, NAME_MAX), "owner": null, "at": place_at(view, file, line), "grade": grade, "evidence": spot(file, line)}),
                |k| item(view, k, grade, spot(file, line)),
            );
            (text, row)
        });
        (format!("tests of {name} ({at}): {}", tests.len()), tests.len(), rows.collect::<Vec<_>>())
    } else {
        let up = direction == "callers";
        let all = tree(idx, target, up, number(args, "depth", 1));
        let rows = window(&all, args).iter().map(|&(level, parent, k, line, how)| {
            let (shown, grade) = mark(how);
            // 부른 자리는 부른 쪽 파일의 줄
            let site = spot(idx.file_name(if up { k } else { parent }), line);
            let mut text = format!("{}{site} {}{} {shown}", "  ".repeat(level - 1), qualified(idx, k), tag(place_of(view, k)));
            if !up {
                text.push_str(&format!(" def={}", whereabouts(idx, k)));
            }
            let mut row = item(view, k, grade, site);
            row["depth"] = json!(level);
            (text, row)
        });
        let count = if up { format!(", tests: {}", tests.len()) } else { String::new() };
        (format!("{direction} of {name} ({at}): {}{count}", all.len()), all.len(), rows.collect())
    };
    let empty = format!("no {direction} in the map. It can miss calls through interfaces, function values or names defined twice in one file; check with search {{\"pattern\":{}}}.", quoted(written(idx, target)));
    if whole && direction == "callees" && idx.fix.get(idx.file_name(target)).is_some_and(|fk| idx.defs_in(*fk).next().is_some()) {
        notes.push(format!("only calls in the markup and top-level code; for the functions inside ask file {{\"path\":{}}}.", quoted(idx.file_name(target))));
    }
    if idx.served() && direction == "callees" {
        notes.push("calls through interfaces, fields or values of unknown type may be missing; read the function body.".to_string());
    }
    notes.extend(gap_notes(view, Some(&keys_of([idx.file_name(target)].into_iter()))));
    Ok(Page { summary, rows, total, tail: if total == 0 { vec![empty] } else { Vec::new() }, notes, ..Page::default() })
}

/// git 이 알려 준 바뀐 파일 · 지도에 없는 파일을 글에 늘어놓는 윗선
const LISTED: usize = 10;
const MISSING: usize = 5;
/// trace 가 찾는 길의 윗선
const CHAINS: usize = 100;

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// files 와 since(둘 다 없으면 아직 커밋하지 않은 고침)의 파일 — (전부, 그 가운데 git 이 알려 준 것, since)
#[allow(clippy::type_complexity)]
fn changed<'a>(cx: &Ctx, args: &'a Args) -> Result<(Vec<String>, Vec<String>, Option<&'a str>), Fail> {
    let listed: Vec<&str> = args.get("files").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let mut paths = Vec::new();
    for file in &listed {
        paths.push(path_arg(cx, file)?);
    }
    let since = arg(args, "since").map(str::trim).filter(|s| !s.is_empty()).or_else(|| listed.is_empty().then_some("HEAD"));
    let mut found = Vec::new();
    if let Some(since) = since {
        // '-' 로 시작하는 것은 git 에 넘기지 않는다
        let got = (!since.starts_with('-')).then(|| crate::cli::since_files(cx.root.to_str()?, since, true)).flatten();
        found = got.ok_or_else(|| fail("invalid_argument", format!("since must be a git revision of this repository; got {}. Without git, pass files=[...].", quoted(since))))?;
        paths.extend(found.iter().cloned());
    }
    let mut seen = HashSet::new();
    paths.retain(|p| seen.insert(p.clone()));
    Ok((paths, found, since))
}

fn impact(cx: &Ctx, view: &View, args: &Args) -> Result<Page, Fail> {
    enum Row<'a> {
        /// (단계, 쓰는 파일, 쓰이는 파일, 짐작인가)
        Use(&'static str, &'a str, &'a str, bool),
        Test(&'a str, &'a [Why]),
    }
    let (paths, found, since) = changed(cx, args)?;
    let got = view.idx.impact_rows(&paths, 0, false);
    // 바로 쓰는 것 → 돌릴 시험 → 한 다리 건넌 것. 단계마다 확실한 것 뒤에 짐작
    fn level<'a>(name: &'static str, rows: &'a [(String, String)], guess: bool) -> impl Iterator<Item = Row<'a>> {
        rows.iter().map(move |(user, used)| Row::Use(name, user, used, guess))
    }
    let mut all: Vec<Row> = level("level1", &got.level1, false).chain(level("level1", &got.level1_maybe, true)).collect();
    all.extend(got.tests.iter().map(|(file, whys)| Row::Test(file, whys)));
    all.extend(level("level2", &got.level2, false).chain(level("level2", &got.level2_maybe, true)));
    let rows = window(&all, args).iter().map(|row| match row {
        Row::Use(level, user, used, guess) => {
            let again = view.idx.only_reexports(user, used);
            let verb = if again { "re-exports" } else { "uses" };
            let mut row = json!({"path": clean(user, PATH_MAX), "line": null, "name": null, "owner": null, "at": place(view, user), "grade": guess.then_some("inferred"), "evidence": null,
                                 "kind": level, "uses": clean(used, PATH_MAX)});
            if again {
                row["reexport"] = json!(true);
            }
            (format!("{level} {} {verb} {}{}", clean(user, PATH_MAX), clean(used, PATH_MAX), if *guess { " ?" } else { "" }), row)
        }
        Row::Test(file, whys) => {
            let why: Vec<String> = whys.iter().map(|w| clean(&w.en(), PATH_MAX)).collect();
            (
                format!("test {} - {}", clean(file, PATH_MAX), why.join("; ")),
                json!({"path": clean(file, PATH_MAX), "line": null, "name": null, "owner": null, "at": place(view, file), "grade": null, "evidence": null,
                       "kind": "test", "why": why}),
            )
        }
    });
    let rows: Vec<(String, Value)> = rows.collect();
    // 물은 것 가운데 지도에는 있지만 읽지 않은 파일 — 그 파일의 0 은 "안 쓰임" 이 아니라 모름이다
    let unread = unread_of(view);
    let quiet: Vec<String> = got.files.iter().filter(|f| f.1 && unread.contains(f.0.as_str())).map(|f| clean(&f.0, PATH_MAX)).collect();
    let all_quiet = !quiet.is_empty() && quiet.len() == got.files.iter().filter(|f| f.1).count();
    let mut tail = Vec::new();
    if !found.is_empty() {
        let shown: Vec<String> = found.iter().take(LISTED).map(|f| clean(f, PATH_MAX)).collect();
        let more = if found.len() > LISTED { format!(" (+{} more)", found.len() - LISTED) } else { String::new() };
        tail.push(format!("changed: {}{more}", shown.join(", ")));
    }
    let missing: Vec<&str> = got.files.iter().filter(|f| !f.1).map(|f| f.0.as_str()).collect();
    tail.extend(missing.iter().take(MISSING).map(|f| format!("{} is not in the map (not code, over a limit, or new)", clean(f, PATH_MAX))));
    if missing.len() > MISSING {
        tail.push(format!("{} more files are not in the map", missing.len() - MISSING));
    }
    if got.wide_reach || got.wide_tests {
        tail.push(format!("wide change: only tests that look at the changed files are listed ({} of {})", got.tests.len(), got.tests_total));
    }
    if paths.is_empty() {
        tail.push(match since {
            Some("HEAD") | None => "no uncommitted changes. Pass files=[...] or since=<rev>.".into(),
            Some(since) => format!("no changes since {}.", clean(since, NAME_MAX)),
        });
    }
    // 시험 줄에도 changed 에도 없는, 같은 이름만 부르는 시험 파일
    let listed: BTreeSet<&str> = got.tests.iter().map(|t| t.0.as_str()).chain(got.files.iter().map(|f| f.0.as_str())).collect();
    let loose: BTreeSet<&str> = got.files.iter().filter_map(|f| view.idx.fix.get(&f.0)).flat_map(|fk| view.idx.loose_file_tests(*fk)).filter(|f| !listed.contains(f)).collect();
    let gaps = gap_notes(view, Some(&keys_of(got.files.iter().filter(|f| f.1).map(|f| f.0.as_str()))));
    if !paths.is_empty() && all.is_empty() && missing.len() < paths.len() && !all_quiet {
        let what = if quiet.is_empty() { "these files" } else { "the files that were read" };
        // 불러오는 것을 다 따라가지 못했으면 "없다" 로 끝내지 않는다
        let end = if gaps.iter().any(|g| g.contains(crate::build::BLIND_LOADS)) { format!(", but {}: they can still be used.", crate::build::BLIND_LOADS) } else { ".".into() };
        tail.push(match (view.idx.served(), loose.is_empty()) {
            (true, true) => format!("no use or test of {what} was found in the map{end}"),
            (true, false) => format!("no use of {what} was found in the map{end}"),
            (false, _) => format!("no file in the map uses {what} and no test covers them."),
        });
    }
    // 확실한 사용자가 없을 때 "아무도 안 씀" 으로 읽지 않게 — 읽지 못하는 것을 말한다
    let mut notes = Vec::new();
    if !quiet.is_empty() {
        let more = if quiet.len() > 2 { format!(" (+{} more)", quiet.len() - 2) } else { String::new() };
        notes.push(format!("not read: {}{more} - {UNREAD_HELP}", quiet[..quiet.len().min(2)].join(", ")));
    }
    if view.idx.served() && got.level1.is_empty() {
        let known = || got.files.iter().filter(|f| f.1 && !unread.contains(f.0.as_str())).map(|f| f.0.as_str());
        let partly: BTreeSet<String> = known().filter(|f| view.idx.read_by()[language(f).1] != "exact").filter_map(|f| f.rsplit_once('.').map(|(_, ext)| format!(".{}", clean(ext, 20)))).collect();
        if !partly.is_empty() {
            let exts: Vec<String> = partly.into_iter().collect();
            notes.push(format!("no certain user was found. Uses of types, constants and fields can be missed in {} files: check with search before you delete or change them.", exts.join(", ")));
        }
    }
    if view.idx.served() && got.files.iter().any(|f| f.1 && f.0.ends_with(".go")) && view.idx.read_by()["go"] == "exact" && view.idx.files.iter().any(|f| f.ends_with("_test.go")) {
        notes.push("Go _test.go files are not read for calls: search them for callers.".to_string());
    }
    notes.extend(loose_note(&loose));
    for gap in gaps {
        if !notes.contains(&gap) {
            notes.push(gap);
        }
    }
    let mut data = Args::new();
    data.insert("changed".into(), got.files.iter().take(50).map(|(path, known)| json!({"path": clean(path, PATH_MAX), "in_map": known})).collect());
    let counted = |sure: usize, maybe: usize| if maybe > 0 { format!("{sure} (+{maybe} ?)") } else { sure.to_string() };
    let summary = if all_quiet && all.is_empty() {
        format!("{} changed: users unknown (not read)", paths.len())
    } else {
        format!("{} changed: level1 {}, level2 {}, tests {}", paths.len(), counted(got.level1.len(), got.level1_maybe.len()), counted(got.level2.len(), got.level2_maybe.len()), got.tests.len())
    };
    Ok(Page { summary, rows, total: all.len(), tail, data, notes, ..Page::default() })
}

fn trace(cx: &Ctx, view: &View, args: &Args) -> Result<Page, Fail> {
    let idx = view.idx;
    let mut notes = Vec::new();
    let from = resolve(cx, view, "from", arg(args, "from").unwrap_or(""), &mut notes)?;
    let to = resolve(cx, view, "to", arg(args, "to").unwrap_or(""), &mut notes)?;
    let depth = number(args, "max_depth", 8);
    // 확실한 부름만으로 길이 없을 때 HTTP 이음도 건넌다
    let found = view.path(from, to, depth, CHAINS, cx.routes.map_or(&[][..], |r| &r.links));
    let rows = window(&found, args).iter().map(|chain| {
        let mut text = format!("{} {}", defined(idx, from), qualified(idx, from));
        let (mut at, mut worst, mut hops) = (from, 0, Vec::new());
        for &(next, step) in chain {
            let (line, how, via) = match step {
                Step::Call { line, how } => (line, how, ""),
                Step::Http { line } => (line, 1, " via http"),
            };
            let site = spot(idx.file_name(at), line);
            let (shown, grade) = mark(how);
            text.push_str(&format!(" -> {} {} (call at {site}) {shown}{via}", defined(idx, next), qualified(idx, next)));
            hops.push(json!({"name": qualified(idx, next), "path": clean(idx.file_name(next), PATH_MAX), "line": idx.line_of(next), "call_at": site, "grade": grade}));
            (at, worst) = (next, worst.max(how));
        }
        let first = hops.first().map_or_else(|| defined(idx, from), |hop| hop["call_at"].as_str().unwrap_or("").to_string());
        let mut row = item(view, from, mark(worst).1, first);
        row["hops"] = json!(hops);
        (text, row)
    });
    let rows: Vec<(String, Value)> = rows.collect();
    let more = if found.len() == CHAINS { "+" } else { "" };
    let count = match found.first() {
        Some(chain) => format!("{}{more} path{}, {}", found.len(), if found.len() == 1 { "" } else { "s" }, plural(chain.len(), "hop")),
        None => "0 paths".into(),
    };
    let mut none = format!("no chain of direct calls within {depth} hops. Calls through interfaces, function values or subprocesses are not followed; HTTP only through routes written as literal paths.");
    if idx.served() {
        none.push_str(&format!(" A name defined twice in one file or passed as a value can also hide a call; check with search {{\"pattern\":{}}}.", quoted(written(idx, to))));
    }
    let tail = if found.is_empty() { vec![none] } else { Vec::new() };
    if found.is_empty() {
        notes.extend(gap_notes(view, Some(&keys_of([idx.file_name(from), idx.file_name(to)].into_iter()))));
    }
    Ok(Page { summary: format!("{} -> {}: {count}", qualified(idx, from), qualified(idx, to)), rows, total: found.len(), tail, notes, ..Page::default() })
}

/// 글자 찾기의 시간 윗선
const SEARCH_BUDGET: Duration = Duration::from_secs(3);
/// overview 가 내는 많이 쓰는 파일 · 많이 불리는 함수의 수(간단히 · 자세히)
const TOP: usize = 10;
const TOP_FULL: usize = 30;
/// overview 한 줄에 적는 원의 수
const PER_ROW: usize = 20;
/// 폴더 이름 줄의 윗선
const FOLDERS: usize = 30;
/// 폴더 하나가 밖으로 쓰는 파일을 적는 줄의 윗선(간단히) — 넘으면 모두 몇 개인지 먼저 적는다
const OUTSIDE: usize = 30;

/// 확장자 → (글에 쓰는 이름, read_by 의 열쇠 — 정확한 읽개가 없는 언어는 "")
fn language(path: &str) -> (String, &'static str) {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map_or("", |(_, ext)| ext).to_ascii_lowercase();
    match ext.as_str() {
        "py" | "pyi" => ("py".into(), "py"),
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => ("ts/js".into(), "ts"),
        "go" => (ext, "go"),
        "rs" => (ext, "rs"),
        "php" => (ext, "php"),
        "java" => (ext, "java"),
        "" => ("other".into(), ""),
        _ => (clean(&ext, 20), ""),
    }
}

/// 읽개가 읽지 않고 올린 파일(지도의 `_unread`) — 안에 무엇이 있는지 모르므로 0 이라 말하지 않는다
fn unread_of<'a>(view: &View<'a>) -> &'a HashSet<String> {
    view.map.unread.get_or_init(|| view.map.payload["_unread"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect())
}

/// 안 읽은 파일을 물었을 때의 말 — 경로를 그대로 적은 가져오기 가운데 일부만 잇는다(정확한 읽개 · 실행 때 만드는 경로 · 별칭은 빠진다).
const UNREAD_HELP: &str = "only some references that spell its path are linked, so it can have users not shown here. Search for its name.";

/// 쓰는 파일 수의 글 — 안 읽은 파일에 이은 선이 없으면 0 이 아니라 모름이다(UNREAD_HELP)
fn used_text(used: usize, unread: bool) -> String {
    if unread && used == 0 { "unknown".into() } else { used.to_string() }
}

/// 그 파일을 쓰는 파일 수(시험 파일 빼고)
fn used_by(idx: &Index, fk: usize) -> usize {
    idx.users_of(fk).filter(|u| !idx.is_test_path(*u)).count()
}

/// 그 파일을 쓰는 것으로 짐작되는 파일 수(시험 파일 빼고)
fn maybe_used_by(idx: &Index, fk: usize) -> usize {
    idx.maybe_users_of(fk).filter(|u| !idx.is_test_path(*u)).count()
}

/// 확실한 수 뒤에 붙이는 짐작 수
fn more_guessed(n: usize) -> String {
    if n > 0 { format!(" (+{n} ?)") } else { String::new() }
}

fn overview(view: &View, args: &Args) -> Result<Page, Fail> {
    if let Some(node) = arg(args, "node").map(str::trim).filter(|n| !n.is_empty()) {
        return folder(view, args, node);
    }
    let idx = view.idx;
    let full = arg(args, "detail") == Some("full");
    let top = if full { TOP_FULL } else { TOP };
    let partly: BTreeSet<&str> = view.map.payload["read_gaps"].as_array().into_iter().flatten().filter_map(|g| g.as_str()?.strip_prefix(crate::build::GAP)?.split_once(": ")).map(|g| g.0).collect();
    let mut langs: BTreeMap<String, (usize, &str)> = BTreeMap::new();
    let unread = unread_of(view);
    let mut quiet = 0;
    for file in &idx.files {
        // 안 읽은 파일은 언어 줄에 넣지 않는다 — 문법 읽개가 읽은 것처럼 보인다
        if unread.contains(file.as_str()) {
            quiet += 1;
            continue;
        }
        let (name, key) = language(file);
        let mut read = idx.read_by()[key].as_str().unwrap_or("grammar");
        // 구멍이 있는 언어를 exact 라고 하지 않는다
        if read == "exact" && partly.contains(key) {
            read = "partial";
        }
        langs.entry(name).or_insert((0, if read.is_ascii() { read } else { "grammar" })).0 += 1;
    }
    let mut langs: Vec<(String, usize, &str)> = langs.into_iter().map(|(name, (n, read))| (name, n, read)).collect();
    langs.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
    let payload = &view.map.payload;
    let list = |v: &'_ Value| v.as_array().cloned().unwrap_or_default();
    let (stages, nodes) = (list(&payload["flow"]["stages"]), list(&payload["flow"]["nodes"]));
    let (mut layers, mut groups) = (Vec::new(), 0);
    for (i, stage) in stages.iter().enumerate() {
        let mut circles: Vec<(String, usize)> = nodes.iter().filter(|n| n["stage"] == stage["id"]).filter_map(|n| n["id"].as_str())
            .map(|id| (circle(id), payload["_flow_files"][id].as_array().map_or(0, Vec::len)))
            .collect();
        circles.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
        groups += circles.len();
        let place = match i {
            0 => " (entry)",
            i if i + 1 == stages.len() => " (base)",
            _ => "",
        };
        let id = clean(stage["id"].as_str().unwrap_or(""), NAME_MAX);
        let shown = if full { circles.len() } else { circles.len().min(TOP) };
        for (at, part) in circles[..shown].chunks(PER_ROW).enumerate() {
            let names: Vec<String> = part.iter().map(|(name, n)| format!("{name} {}", plural(*n, "file"))).collect();
            let more = if (at + 1) * PER_ROW >= shown && circles.len() > shown { format!(", +{} more", circles.len() - shown) } else { String::new() };
            let row = json!({"name": id, "kind": "layer", "groups": part.iter().map(|(name, n)| json!({"id": name, "files": n})).collect::<Vec<_>>()});
            layers.push((format!("layer {id}{place}: {}{more}", names.join(", ")), row));
        }
    }
    // 많이 쓰는 파일 · 많이 불리는 함수는 색인만으로 정해진다 — 자세히(TOP_FULL 개)까지 한 번 지어 두고 간단히는 앞의 TOP 개
    let (top_files, top_functions) = idx.tops(|| {
        let mut files: Vec<(usize, usize)> = (0..idx.files.len()).filter(|fk| idx.is_main_path(*fk)).map(|fk| (used_by(idx, fk), fk)).filter(|f| f.0 > 0).collect();
        files.sort_by(|a, b| (b.0, idx.files[a.1].as_str()).cmp(&(a.0, idx.files[b.1].as_str())));
        files.truncate(TOP_FULL);
        let all = (0..idx.files.len()).flat_map(|fk| idx.defs_in(fk)).filter(|k| idx.is_function(*k) && idx.is_main(*k));
        // (확실한 것, 전부, 원) — 후보로만 부른 곳은 세지 않는다
        let ranked = |k: usize| {
            let callers: BTreeSet<usize> = idx.edges(k, true).into_iter().map(|e| e.0).filter(|from| !idx.is_test(*from) && !idx.only_maybe(k, *from)).collect();
            callers.len()
        };
        let mut functions: Vec<(usize, usize, usize)> = all.map(|k| (certain_callers(idx, k), ranked(k), k)).filter(|f| f.1 > 0).collect();
        functions.sort_by_cached_key(|&(sure, n, k)| (usize::MAX - sure, usize::MAX - n, idx.file_name(k).to_string(), idx.line_of(k), k));
        functions.truncate(TOP_FULL);
        (files, functions)
    });
    let files: Vec<(usize, &str)> = top_files.iter().take(top).map(|(n, fk)| (*n, idx.files[*fk].as_str())).collect();
    let functions = &top_functions[..top.min(top_functions.len())];
    let mut tail: Vec<String> = files.iter().map(|(n, path)| format!("most used file: {} (used by {})", clean(path, PATH_MAX), plural(*n, "file"))).collect();
    tail.extend(functions.iter().map(|&(sure, n, k)| {
        let doubt = if sure < n { format!(", {sure} certain") } else { String::new() };
        format!("most called function: {} {} ({}{doubt})", defined(idx, k), qualified(idx, k), plural(n, "caller"))
    }));
    let mut data = Args::new();
    data.insert("languages".into(), langs.iter().map(|(name, n, read)| json!({"lang": name, "files": n, "read": read})).collect());
    data.insert("top_files".into(), files.iter().map(|(n, path)| json!({"path": clean(path, PATH_MAX), "used_by": n})).collect());
    data.insert("top_functions".into(), functions.iter().map(|&(sure, n, k)| json!({"path": clean(idx.file_name(k), PATH_MAX), "line": idx.line_of(k), "name": qualified(idx, k), "callers": n, "certain": sure})).collect());
    let spoken: Vec<String> = langs.iter().take(6).map(|(name, n, read)| format!("{name} {n} {read}")).collect();
    let mut more = if langs.len() > 6 { format!(", +{} more", langs.len() - 6) } else { String::new() };
    if quiet > 0 {
        more.push_str(&format!("; {quiet} listed, not read"));
        data.insert("unread".into(), json!(quiet));
    }
    // 아무도 다듬지 않은 자동 초안이면 다듬는 길을 한 줄로 — 폴더 이름뿐인 지도로 끝나지 않게
    if stages.iter().any(|st| st["desc"].as_str().is_some_and(|d| d.ends_with(crate::draft::AUTO))) {
        tail.push("map page: an automatic draft named after folders; if the user wants a readable map, run `code-lanes map brief`".to_string());
    }
    let summary = format!("files {} ({}{more}), layers {}, groups {groups}", idx.files.len(), spoken.join(", "), stages.len());
    let rows = window(&layers, args).to_vec();
    Ok(Page { summary, rows, total: layers.len(), tail, data, notes: gap_notes(view, None), loud: true })
}

/// overview node=<폴더 | 원 id> — 바로 안의 파일 · 하위 폴더 · 밖으로 쓰는 파일
fn folder(view: &View, args: &Args, node: &str) -> Result<Page, Fail> {
    let idx = view.idx;
    let want = node.trim_start_matches("./").trim_end_matches('/');
    let want = if want == "." { "" } else { want };
    let flow = view.map.payload["flow"]["nodes"].as_array().into_iter().flatten().filter_map(|n| n["id"].as_str()).find(|id| circle(id) == want || *id == want);
    let (mut files, mut folders): (Vec<usize>, BTreeSet<&str>) = (Vec::new(), BTreeSet::new());
    let shown = if let Some(id) = flow {
        let rows = view.map.payload["_flow_files"][id].as_array();
        files = rows.into_iter().flatten().filter_map(|row| idx.fix.get(row[0].as_str()?).copied()).collect();
        circle(id)
    } else {
        let prefix = if want.is_empty() { String::new() } else { format!("{want}/") };
        for (fk, file) in idx.files.iter().enumerate() {
            let Some(rest) = file.strip_prefix(&prefix) else { continue };
            match rest.split_once('/') {
                Some((folder, _)) => {
                    folders.insert(folder);
                }
                None => files.push(fk),
            }
        }
        if files.is_empty() && folders.is_empty() {
            return Err(fail("unknown_node", format!("'{}'. Call overview without node to list folders.", clean(node, NAME_MAX))));
        }
        if want.is_empty() { ".".into() } else { clean(want, PATH_MAX) }
    };
    files.sort_by_cached_key(|fk| (usize::MAX - used_by(idx, *fk), idx.files[*fk].clone()));
    let mut unsure = false;
    let unread = unread_of(view);
    let rows: Vec<(String, Value)> = window(&files, args).iter().map(|&fk| {
        let (path, used, maybe) = (&idx.files[fk], used_by(idx, fk), maybe_used_by(idx, fk));
        unsure |= used == 0 || maybe > 0;
        let functions = (!unread.contains(path.as_str())).then(|| idx.defs_in(fk).filter(|k| idx.is_function(*k)).count());
        let guessed = if maybe > 0 { format!(" +{maybe} ?") } else { String::new() };
        let inside = functions.map_or_else(|| "not read".to_string(), |n| plural(n, "function"));
        // 함수 수가 없는 줄 = 안 읽은 파일
        let known = (used > 0 || functions.is_some()).then_some(used);
        let by = known.map_or_else(|| used_text(used, true), |n| plural(n, "file"));
        let line = format!("{} (used by {by}{guessed}, {inside})", clean(path, PATH_MAX));
        (line, json!({"path": clean(path, PATH_MAX), "line": null, "name": null, "owner": null, "at": place(view, path), "grade": null, "evidence": null,
                      "used_by": known, "functions": functions}))
    }).collect();
    let mut tail = Vec::new();
    if !folders.is_empty() {
        let names: Vec<String> = folders.iter().take(FOLDERS).map(|f| format!("{}/", clean(f, NAME_MAX))).collect();
        let more = if folders.len() > FOLDERS { format!(" (+{} more)", folders.len() - FOLDERS) } else { String::new() };
        tail.push(format!("folders: {}{more}", names.join(", ")));
    }
    // 밖으로 쓰는 파일 — 여기 파일 몇 개가 쓰는가
    let inside: HashSet<usize> = files.iter().copied().collect();
    let mut outside: HashMap<usize, usize> = HashMap::new();
    for &fk in &files {
        for used in idx.uses_of(fk).filter(|u| !inside.contains(u)) {
            *outside.entry(used).or_default() += 1;
        }
    }
    let mut outside: Vec<(usize, &str)> = outside.into_iter().map(|(fk, n)| (n, idx.files[fk].as_str())).collect();
    outside.sort_by(|a, b| (b.0, a.1).cmp(&(a.0, b.1)));
    let most = if arg(args, "detail") == Some("full") { usize::MAX } else { OUTSIDE };
    // 모두 몇 개인지는 줄보다 앞에 — 답이 윗선에 걸리면 꼬리는 뒤에서부터 빠진다
    if outside.len() > OUTSIDE {
        let cut = if outside.len() > most { format!(", {most} listed; detail=full lists more") } else { String::new() };
        tail.push(format!("uses {} files outside{cut}", outside.len()));
    }
    tail.extend(outside.iter().take(most).map(|(n, path)| format!("uses outside: {} ({} here)", clean(path, PATH_MAX), plural(*n, "file"))));
    let mut maybe: HashMap<usize, usize> = HashMap::new();
    for &fk in &files {
        for used in idx.maybe_uses_of(fk).filter(|u| !inside.contains(u)) {
            *maybe.entry(used).or_default() += 1;
        }
    }
    let mut maybe: Vec<(usize, &str)> = maybe.into_iter().filter(|(fk, _)| !outside.iter().any(|o| o.1 == idx.files[*fk])).map(|(fk, n)| (n, idx.files[fk].as_str())).collect();
    maybe.sort_by(|a, b| (b.0, a.1).cmp(&(a.0, b.1)));
    if maybe.len() > TOP {
        tail.push(format!("may use {} more files outside, {TOP} listed ?", maybe.len()));
    }
    tail.extend(maybe.iter().take(TOP).map(|(n, path)| format!("may use outside: {} ({} here) ?", clean(path, PATH_MAX), plural(*n, "file"))));
    let mut notes = if idx.served() && unsure { vec!["'used by' counts certain imports and calls; '+N ?' are guesses, and uses of types and fields can be missed.".to_string()] } else { Vec::new() };
    notes.extend(gap_notes(view, Some(&keys_of(files.iter().map(|fk| idx.files[*fk].as_str())))));
    let summary = format!("{shown}: files {}, folders {}", files.len(), folders.len());
    // 파일이 없어도 하위 폴더가 있으면 빈 답이 아니다
    Ok(Page { summary, rows, total: files.len(), tail, notes, loud: true, ..Page::default() })
}

fn search(cx: &Ctx, args: &Args) -> Result<Page, Fail> {
    // 기억한 목록(감시가 지켜 본 것)이 있으면 그것, 없으면 옛 길 — 두 길의 목록은 같다
    let (files, how, cache) = match crate::searchlist::get(cx.root) {
        Some(got) => got,
        None => {
            let files = crate::build::searchable(cx.root).map_err(|why| {
                eprintln!("code-lanesd: {}: {why}", cx.id);
                fail("io_error", format!("cannot list the files. Log: {}", cx.log.display()))
            })?;
            (std::sync::Arc::new(files), "fallback", None)
        }
    };
    laps::mark(how); // 어느 길로 목록을 얻었나 — 시간 일지(CODE_LANES_TIMING)에서 가른다
    laps::mark("listed");
    let pattern = arg(args, "pattern").unwrap_or("");
    let literal = args.get("literal").and_then(Value::as_bool).unwrap_or(true);
    let glob = arg(args, "path_glob").filter(|g| !g.is_empty());
    let (offset, limit) = (number(args, "offset", 0), number(args, "limit", DEFAULT_LIMIT));
    let found = crate::search::search_with(cx.root, &files, pattern, literal, glob, offset, limit, SEARCH_BUDGET, cache.as_ref()).map_err(|why| fail("invalid_argument", why))?;
    laps::mark("scanned");
    let rows: Vec<(String, Value)> = found.hits.iter().map(|hit| {
        let at = cx.view.and_then(|view| place_at(view, &hit.file, hit.line));
        let holder = cx.view.and_then(|view| view.idx.holder(&hit.file, hit.line).map(|k| (view.idx, k)));
        let inside = holder.map_or_else(String::new, |(idx, k)| format!(" [in {}]", qualified(idx, k)));
        let site = spot(&hit.file, hit.line);
        let line = format!("{site}{}{inside} {}", tag(at.clone()), hit.text);
        let row = json!({"path": clean(&hit.file, PATH_MAX), "line": hit.line, "name": holder.map(|(idx, k)| clean(bare(idx.name(k)), NAME_MAX)),
                         "owner": holder.map(|(idx, k)| idx.owner(k)).filter(|o| !o.is_empty()), "at": at, "grade": null, "evidence": site, "text": hit.text});
        (line, row)
    }).collect();
    let partial = if found.timed_out { " partial (time limit)" } else { "" };
    let summary = format!("'{}': {}{partial}", clean(pattern, NAME_MAX), plural(found.total, "hit"));
    let tail = if found.total == 0 { vec![format!("no match for '{}' in {}.", clean(pattern, NAME_MAX), plural(found.scanned, "file"))] } else { Vec::new() };
    let building = matches!(cx.status, Status::Building { .. });
    let notes = if building { vec!["the map is still building: hits have no function names yet".into()] } else { Vec::new() };
    Ok(Page { summary, rows, total: found.total, tail, notes, ..Page::default() })
}

/// 파일 하나의 요약 — 자리 · 정의 · 쓰는 파일 · 쓰이는 파일 · 시험
fn file(cx: &Ctx, view: &View, args: &Args) -> Result<Page, Fail> {
    let idx = view.idx;
    let rel = path_arg(cx, arg(args, "path").unwrap_or(""))?;
    let shown = clean(&rel, PATH_MAX);
    let Some(&fk) = idx.fix.get(&rel) else {
        return Ok(Page { summary: format!("{shown} is not in the map (not code, over a limit, or new). Use search."), ..Page::default() });
    };
    // 시험 파일은 시험 함수가 그 파일의 정의다
    let defs: Vec<usize> = idx.defs_in(fk).filter(|k| idx.is_test_path(fk) || !idx.is_test(*k)).collect();
    let classes = defs.iter().filter(|k| idx.is_class(**k)).count();
    // file_view 는 화면용으로 자리 · 정의 · 계약 · 같은 원의 파일까지 지어 내므로 이 답에 쓰는 이음만 바로 뽑는다
    let got = idx.file_links(fk, 2 * LISTED);
    let cleaned = |list: &[&str]| -> Vec<String> { list.iter().map(|f| clean(f, PATH_MAX)).collect() };
    let (guessed, maybe_tests) = (got.maybe_used_by.len(), got.maybe_tests.len());
    let unread = unread_of(view).contains(rel.as_str());
    let mut summary = if unread {
        format!("{shown}{} listed by name only (not read), used by {}{}", tag(place(view, &rel)), used_text(got.in_total, true), more_guessed(guessed))
    } else {
        format!("{shown}{} functions {}, used by {}{}, uses {}, tests {}{}", tag(place(view, &rel)), defs.len() - classes, got.in_total, more_guessed(guessed), got.out_total, got.tests_total, more_guessed(maybe_tests))
    };
    if classes > 0 {
        summary.push_str(&format!(", classes {classes}"));
    }
    let rows: Vec<(String, Value)> = window(&defs, args).iter().map(|&k| {
        let what = if idx.is_class(k) { " class" } else { "" };
        let line = format!("{} {}{what} callers={}{} tests={}", defined(idx, k), qualified(idx, k), caller_count(idx, k), more_guessed(unplaced_callers(idx, k)), idx.tests_of(k).len());
        (line, item(view, k, "certain", defined(idx, k)))
    }).collect();
    let mut data = Args::new();
    let mut tail = Vec::new();
    for (label, field, names, count) in [("used by", "used_by", &got.used_by, got.in_total), ("uses", "uses", &got.uses, got.out_total), ("tests", "tests", &got.tests, got.tests_total)] {
        let list = cleaned(names);
        if !list.is_empty() {
            let shown = &list[..list.len().min(LISTED)];
            let more = if count > shown.len() { format!(" (+{} more)", count - shown.len()) } else { String::new() };
            tail.push(format!("{label}: {}{more}", shown.join(", ")));
        }
        data.insert(field.into(), json!(list));
    }
    for (label, field, names) in [("maybe used by", "maybe_used_by", &got.maybe_used_by), ("maybe uses", "maybe_uses", &got.maybe_uses), ("maybe tests", "maybe_tests", &got.maybe_tests)] {
        let list = cleaned(names);
        if list.is_empty() {
            continue;
        }
        let more = if list.len() > LISTED { format!(" (+{} more)", list.len() - LISTED) } else { String::new() };
        tail.push(format!("{label}: {}{more} ?", list[..list.len().min(LISTED)].join(", ")));
        data.insert(field.into(), json!(list[..list.len().min(2 * LISTED)]));
    }
    let mut notes = gap_notes(view, Some(&keys_of([rel.as_str()].into_iter())));
    notes.extend(loose_note(&idx.loose_file_tests(fk).collect()));
    if unread {
        notes.insert(0, format!("this file was not read: {UNREAD_HELP}"));
    }
    Ok(Page { summary, rows, total: defs.len(), tail, data, notes, ..Page::default() })
}

/// 선언한 길 하나에 적는 부르는 곳
const ROUTE_CALLERS: usize = 10;

/// HTTP 길 — 선언은 `!`, 부름 이음은 `?`. 처리 함수를 모르면 선언한 자리만
fn routes(cx: &Ctx, view: &View, args: &Args) -> Result<Page, Fail> {
    let idx = view.idx;
    let Some(routes) = cx.routes else { return Err(fail("io_error", format!("cannot list the files. Log: {}", cx.log.display()))) };
    let query = arg(args, "query").unwrap_or("").trim();
    let low = query.to_lowercase();
    let mut found: Vec<(String, &str, &str, i32, usize)> = routes.declared.iter().enumerate().map(|(at, (end, _))| {
        let path = clean(&end.written(), PATH_MAX);
        (path, end.method.as_str(), end.file.as_str(), end.line, at)
    }).filter(|route| route.0.to_lowercase().contains(&low)).collect();
    found.sort();
    let mut open = false;
    let rows: Vec<(String, Value)> = window(&found, args).iter().map(|(path, method, file, line, at)| {
        let (end, handler) = &routes.declared[*at];
        open |= end.open;
        let method = if method.is_empty() { "ANY".to_string() } else { clean(method, NAME_MAX) };
        let site = spot(file, *line);
        let mut text = match handler {
            Some(k) => format!("{method} {path} -> {} {}{} !", defined(idx, *k), qualified(idx, *k), tag(place_of(view, *k))),
            None => format!("{method} {path} -> declared at {site} !"),
        };
        let callers: Vec<(usize, i32)> = routes.links.iter().zip(&routes.via).filter(|(_, via)| *via == at).map(|(link, _)| (link.0, link.2)).collect();
        for &(from, called) in callers.iter().take(ROUTE_CALLERS) {
            text.push_str(&format!("\n  called from {} {} ?", spot(idx.file_name(from), called), qualified(idx, from)));
        }
        if callers.len() > ROUTE_CALLERS {
            text.push_str(&format!("\n  +{} more callers", callers.len() - ROUTE_CALLERS));
        }
        let mut row = handler.map_or_else(
            || json!({"path": clean(file, PATH_MAX), "line": line, "name": null, "owner": null, "at": place_at(view, file, *line), "grade": "certain", "evidence": site}),
            |k| item(view, k, "certain", site.clone()),
        );
        row["method"] = json!(method);
        row["route"] = json!(path);
        row["callers"] = callers.iter().take(ROUTE_CALLERS).map(|&(from, called)| json!({"path": clean(idx.file_name(from), PATH_MAX), "line": called, "name": qualified(idx, from), "grade": "inferred"})).collect();
        (text, row)
    }).collect();
    let count = plural(found.len(), "route");
    let summary = if query.is_empty() { count } else { format!("'{}': {count}", clean(query, NAME_MAX)) };
    let shown = if query.is_empty() { "/" } else { query };
    let none = format!("no HTTP route found. Only Flask, FastAPI, Express, Koa, Nest, Spring and Go declarations with literal paths are read; try search {{\"pattern\":{}}}.", quoted(shown));
    let tail = if found.is_empty() { vec![none] } else { Vec::new() };
    let notes = if open { vec!["a path starting with ... may have a prefix added where its router or app is mounted".into()] } else { Vec::new() };
    Ok(Page { summary, rows, total: found.len(), tail, notes, ..Page::default() })
}

fn run(cx: &Ctx, tool: &str, args: &Args) -> Result<Page, Fail> {
    // 글자 찾기는 지도 없이도 답한다
    if tool == "search" {
        return search(cx, args);
    }
    let Some(view) = cx.view else {
        return Err(fail("build_failed", format!("see the log. Log: {}", cx.log.display())));
    };
    match tool {
        "find" => Ok(find(view, args)),
        "refs" => refs(cx, view, args),
        "impact" => impact(cx, view, args),
        "trace" => trace(cx, view, args),
        "overview" => overview(view, args),
        "file" => file(cx, view, args),
        "routes" => routes(cx, view, args),
        _ => Err(fail("invalid_argument", format!("unknown tool '{}'", clean(tool, NAME_MAX)))),
    }
}

pub fn call(cx: &Ctx, tool: &str, args: &Map<String, Value>) -> Answer {
    if let Err(why) = check(tool, args) {
        return failed(cx, why);
    }
    if let (Status::Building { state, elapsed_s }, false) = (cx.status, tool == "search") {
        return building(cx, tool, state, *elapsed_s);
    }
    laps::mark("checked");
    let page = run(cx, tool, args);
    laps::mark("ran");
    let answer = match page {
        Ok(page) => finish(cx, tool, args, page),
        Err(why) => failed(cx, why),
    };
    laps::mark("finished");
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::testkit::{mcp_sources, temp, MCP_SOURCES};
    use crate::index::{Index, Indexes, View};
    use crate::maps::{Loaded, Maps};
    use crate::rules::Conf;
    use std::path::PathBuf;
    use std::sync::Arc;

    /// (파일, 이름, 첫 줄, 끝 줄) — 첫 줄 0 은 줄을 모르는 원(`파일#이름`)
    type Def<'a> = (&'a str, &'a str, u32, u32);
    /// (부른 파일, 대상 (파일, 이름, 첫 줄), 부른 줄)
    type Call<'a> = (&'a str, (&'a str, &'a str, u32), u32);

    /// 원문과 graph.json 을 써서 진짜 지도 · 색인을 만든 자리. 이름표 · 읽기 알림은 일부러 한국어다
    struct Fix {
        dir: PathBuf,
        src: PathBuf,
        map: Arc<Loaded>,
        conf: Conf,
        idx: Arc<Index>,
        status: Status,
        commit: String,
        warnings: Vec<String>,
    }

    impl Drop for Fix {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Fix {
        fn new(name: &str, sources: &[(&str, &str)], defs: &[Def], calls: &[Call], local: &[Call]) -> Fix {
            Fix::graphed(name, sources, defs, calls, local, json!({}))
        }

        /// extra = graph.json 에 더하거나 갈아 끼울 열쇠
        fn graphed(name: &str, sources: &[(&str, &str)], defs: &[Def], calls: &[Call], local: &[Call], extra: Value) -> Fix {
            let dir = temp(&format!("answer-{name}"));
            let (src, out) = (dir.join("src"), dir.join("cache/fix/graph-out"));
            std::fs::create_dir_all(&out).unwrap();
            let mut files: Vec<String> = sources.iter().map(|s| s.0.to_string()).collect();
            files.sort();
            for (rel, text) in sources {
                std::fs::create_dir_all(src.join(rel).parent().unwrap()).unwrap();
                std::fs::write(src.join(rel), text).unwrap();
            }
            let id = |file: &str, name: &str, line: u32| if line == 0 { format!("{file}#{name}") } else { format!("{file}#{name}#{line}") };
            let mut nodes = crate::refgraph::file_nodes(&files);
            for (file, name, line, end) in defs {
                // 이름의 `Owner.` 는 담는 곳
                let (owner, bare) = name.rsplit_once('.').unwrap_or(("", name));
                nodes.push(json!({"id": id(file, bare, *line), "label": format!("{bare}()"), "source_file": file, "file_type": "code", "source_location": format!("L{line}"), "_end": end, "_owner": owner}));
                if *line == 0 {
                    nodes.last_mut().and_then(Value::as_object_mut).expect("원").retain(|key, _| !["source_location", "_end", "_owner"].contains(&key.as_str()));
                }
            }
            let links = |rows: &[Call], sure: &str| -> Vec<Value> {
                rows.iter().map(|(from, (file, name, line), at)| json!({"source": from, "target": id(file, name, *line), "relation": "calls", "confidence": sure, "source_location": format!("L{at}")})).collect()
            };
            let mut graph = json!({"nodes": nodes, "links": links(calls, "EXTRACTED"), "local_links": links(local, "INFERRED"),
                               "read_by": {"py": "exact"}, "index_notes": ["파이썬 읽개가 없어 문법으로 읽음"], "built_at_commit": "abc1234567890"});
            for (key, value) in extra.as_object().expect("객체") {
                graph[key.as_str()] = value.clone();
            }
            std::fs::write(out.join(".graph_root"), format!("{}\n", src.display())).unwrap();
            std::fs::write(out.join("graph.json"), graph.to_string()).unwrap();
            let conf = json!({"flow": {"stages": [{"id": "s", "label": "들머리"}], "rules": [{"match": "*/", "stage": "s", "node": "all", "label": "전부"}]}, "show_index_notes": true});
            let cache = dir.join("cache");
            let maps = Maps::new(cache.clone(), json!({}));
            maps.put_rules("fix", conf.clone());
            let indexes = Indexes::new(cache, json!({}));
            indexes.put_rules("fix", conf.clone());
            let (map, idx) = (maps.get("fix").expect("지도"), indexes.get("fix").expect("색인"));
            let conf = Conf::load(&json!({"fix": conf}), "fix").expect("규칙");
            Fix { dir, src, map, conf, idx, status: Status::Fresh, commit: "abc1234567890".into(), warnings: Vec::new() }
        }

        /// 계획 §19 의 시험 자료: run → load(같은 파일) · save, test_save → save
        fn standard(name: &str) -> Fix {
            let fix = Fix::new(
                name,
                &MCP_SOURCES,
                &[("app/main.py", "run", 1, 3), ("app/main.py", "load", 5, 6), ("app/store.py", "save", 1, 2), ("tests/test_store.py", "test_save", 1, 2)],
                &[("app/main.py", ("app/store.py", "save", 1), 3), ("tests/test_store.py", ("app/store.py", "save", 1), 2)],
                &[("app/main.py", ("app/main.py", "load", 5), 2)],
            );
            mcp_sources(&fix.src);
            fix
        }

        fn ask(&self, tool: &str, args: Value) -> Answer {
            let view = View { map: &self.map, conf: &self.conf, idx: &self.idx, branches: None };
            let view = (!matches!(self.status, Status::Building { .. })).then_some(&view);
            let log = self.dir.join("daemon.log");
            let routes = crate::routes::build(&self.src, &self.idx.files, &self.idx);
            let cx = Ctx { id: "fix", root: &self.src, commit: &self.commit, status: &self.status, view, routes: Some(&routes), log: &log, warnings: &self.warnings };
            call(&cx, tool, args.as_object().expect("객체"))
        }

        fn text(&self, tool: &str, args: Value) -> String {
            self.ask(tool, args).text
        }
    }

    /// 한 파일에 `new` 가 둘이고 읽개가 어느 것인지 말하지 못한 부름 — 두 정의의 답에 짐작으로 나오고, 까닭과 후보 줄을 말한다
    #[test]
    fn calls_to_one_of_several_same_names_are_told() {
        let fix = Fix::graphed(
            "twin",
            &[
                ("lib/set.rs", "impl Set {\n  fn new() {\n  }\n}\nimpl Bag {\n  fn new() {\n  }\n}\n"),
                ("app/a.rs", "fn one() {\n  Set::new();\n}\n"),
                ("app/b.rs", "fn two() {\n  Bag::new();\n}\n"),
                ("tests/t.rs", "fn test_bag() {\n  Bag::new();\n}\n"),
            ],
            &[("lib/set.rs", "Set.new", 2, 3), ("lib/set.rs", "Bag.new", 6, 7), ("lib/set.rs", "new", 0, 0), ("app/a.rs", "one", 1, 3), ("app/b.rs", "two", 1, 3), ("tests/t.rs", "test_bag", 1, 3)],
            &[("app/a.rs", ("lib/set.rs", "new", 2), 2), ("app/b.rs", ("lib/set.rs", "new", 0), 2), ("tests/t.rs", ("lib/set.rs", "new", 0), 2)],
            &[],
            json!({"server_build": true}),
        );
        let told = "note: lib/set.rs defines 'new' 2 times, and for some calls the map knows only the file and the name; they are listed here marked ?. Read the cited line to see which one it calls.";
        let set = fix.text("refs", json!({"symbol": "Set.new"}));
        assert!(set.starts_with("refs fix@abc12345 fresh | callers of Set.new (lib/set.rs:2): 2, tests: 1\napp/a.rs:2 one [s/all] !\napp/b.rs:2 two [s/all] ?\n") && set.contains(told), "{set}");
        let bag = fix.text("refs", json!({"symbol": "lib/set.rs:6"}));
        assert!(bag.starts_with("refs fix@abc12345 fresh | callers of Bag.new (lib/set.rs:6): 1, tests: 1\napp/b.rs:2 two [s/all] ?\n") && bag.contains(told), "{bag}");
        let tests = fix.text("refs", json!({"symbol": "Bag.new", "direction": "tests"}));
        assert!(tests.contains("tests of Bag.new (lib/set.rs:6): 1\ntests/t.rs:2 test_bag [s/all] ?\n") && tests.contains(told), "{tests}");
        let down = fix.text("refs", json!({"symbol": "two", "direction": "callees"}));
        assert!(down.contains("app/b.rs:2 new [s/all] ! def=lib/set.rs (line 2 or 6)") && !down.contains(told), "{down}");
        // 줄 없는 원은 정의로 나오지 않는다 — 찾기 · 파일 답은 진짜 정의 둘과, 어느 것인지 모르는 부름의 수
        let found = fix.text("find", json!({"query": "new"}));
        assert!(found.contains("'new': 2\nlib/set.rs:2 Set.new [s/all] function callers=1 (+1 ?) tests=0\nlib/set.rs:6 Bag.new [s/all] function callers=0 (+1 ?) tests=0"), "{found}");
        let file = fix.text("file", json!({"path": "lib/set.rs"}));
        assert!(file.contains(" functions 2,") && file.contains("lib/set.rs:6 Bag.new callers=0 (+1 ?) tests=0"), "{file}");
    }

    /// 지도 그림에서 빼는 폴더(`docs/` · `vendor/`)에서 부르는 곳도 부르는 곳이다. 지어진 사본(`dist/`)의 같은 이름은 되묻지 않고 뒤로 물린다.
    /// 시험 도우미는 그것을 부르는 시험이 부르는 곳이고, 도우미를 고치면 그 시험들을 돌린다
    #[test]
    fn callers_outside_the_drawing_and_in_tests_are_told() {
        let fix = Fix::graphed(
            "aside",
            &[
                ("app/core.py", "def run():\n    pass\n"),
                ("dist/core.py", "def run():\n    pass\n"),
                ("docs/demo.py", "def show():\n    run()\n"),
                ("vendor/x/dep.py", "def dep():\n    run()\n"),
                ("test/helper.py", "def make():\n    run()\n"),
                ("test/test_a.py", "def test_a():\n    make()\n"),
            ],
            &[("app/core.py", "run", 1, 2), ("dist/core.py", "run", 1, 2), ("docs/demo.py", "show", 1, 2), ("vendor/x/dep.py", "dep", 1, 2), ("test/helper.py", "make", 1, 2), ("test/test_a.py", "test_a", 1, 2)],
            &[("docs/demo.py", ("app/core.py", "run", 1), 2), ("vendor/x/dep.py", ("app/core.py", "run", 1), 2), ("test/helper.py", ("app/core.py", "run", 1), 2), ("test/test_a.py", ("test/helper.py", "make", 1), 2)],
            &[],
            json!({"server_build": true}),
        );
        let run = fix.text("refs", json!({"symbol": "run"}));
        assert!(run.contains("callers of run (app/core.py:1): 2, tests: 1\ndocs/demo.py:2 show") && run.contains("\nvendor/x/dep.py:2 dep") && !run.contains("test/helper.py"), "{run}");
        let make = fix.text("refs", json!({"symbol": "make"}));
        assert!(make.contains("callers of make (test/helper.py:1): 1, tests: 0\ntest/test_a.py:2 test_a"), "{make}");
        let file = fix.text("file", json!({"path": "app/core.py"}));
        assert!(file.contains("used by 2,") && file.contains("tests 1"), "{file}");
        let helper = fix.text("file", json!({"path": "test/helper.py"}));
        assert!(helper.contains("tests 1") && helper.contains("make callers=1 tests=0"), "{helper}");
        let hit = fix.text("impact", json!({"files": ["test/helper.py"]}));
        assert!(hit.contains("tests 2") && hit.contains("test/test_a.py"), "{hit}");
    }

    #[test]
    fn answer_size_counts_what_the_wire_carries() {
        // 옮겨 담지 않고 센 길이가 옛 길(통째로 지어 글로 만든 길이)과 같다
        for (text, is_error) in [("", false), ("find fix@abc 1 | 'x'\napp/a.py:1 f", false), ("따옴표 \" · 역슬래시 \\ · 줄바꿈 \n · 탭 \t · 한글 · \u{7f} \u{1}", true)] {
            let data = json!({"project": "fix", "items": [{"path": "a\"b.py", "line": 1, "name": "한글", "owner": null}], "total": 1, "notes": [text]});
            let answer = Answer { text: text.to_string(), data: data.clone(), is_error };
            let old = json!({"content": [{"type": "text", "text": text}], "structuredContent": data, "isError": is_error}).to_string().len();
            assert_eq!(answer.size(), old, "{text:?}");
        }
    }

    /// 넘는 쪽에서 줄을 한꺼번에 덜어도, 줄을 하나씩 덜며 맞던 길과 같은 줄 수에서 멈춘다 — 줄 길이 · 따옴표 · 한글 · 빈 자료 · 이음 줄(남은 쪽이 있을 때 · 없을 때)을 섞어
    #[test]
    fn oversize_pages_stop_where_dropping_one_row_at_a_time_stops() {
        let fix = Fix::new("oversize2", &[("app/a.py", "def f():\n    pass\n")], &[("app/a.py", "f", 1, 2)], &[], &[]);
        let view = View { map: &fix.map, conf: &fix.conf, idx: &fix.idx, branches: None };
        let log = fix.dir.join("daemon.log");
        let cx = Ctx { id: "fix", root: &fix.src, commit: &fix.commit, status: &fix.status, view: Some(&view), routes: None, log: &log, warnings: &fix.warnings };
        let mut seed = 7u64;
        let mut roll = |below: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % below
        };
        let (mut cut_short, mut whole) = (0, 0);
        for round in 0..60 {
            let total_rows = 20 + roll(400) as usize;
            let rows: Vec<(String, Value)> = (0..total_rows)
                .map(|i| {
                    let pad = "x".repeat(roll(260) as usize);
                    let quote = if roll(4) == 0 { "\" \\ \t 한글" } else { "" };
                    let item = if roll(5) == 0 { Value::Null } else { json!({"path": "app/a.py", "line": i, "name": format!("n{i}{quote}"), "evidence": "y".repeat(roll(200) as usize)}) };
                    (format!("app/a.py:{i} n{i} {quote}{pad}"), item)
                })
                .collect();
            let (offset, total) = (roll(3) as usize * 100, if round % 3 == 0 { total_rows } else { total_rows + 1 + roll(5000) as usize });
            let page = |n: usize| Page { summary: "s".into(), total: offset + total, rows: rows[..n].to_vec(), ..Page::default() };
            let args: Args = json!({"offset": offset}).as_object().unwrap().clone();
            let got = finish(&cx, "find", &args, page(total_rows));
            // 줄을 하나씩 덜던 길: 앞 n 줄만 담아 지어 보아 윗선에 드는 가장 많은 n
            let want = (1..=total_rows).rev().find(|n| finish(&cx, "find", &args, page(*n)).data["items"].as_array().map(Vec::len) == Some(*n));
            let want = want.unwrap_or(0);
            assert_eq!(got.data["items"].as_array().unwrap().len(), want, "round {round} rows {total_rows} total {total}");
            assert!(got.size() <= MAX_REPLY);
            assert_eq!(got.text, finish(&cx, "find", &args, page(want)).text);
            if want < total_rows {
                cut_short += 1;
            } else {
                whole += 1;
            }
        }
        assert!(cut_short >= 30 && whole >= 1, "시험 자료가 한쪽으로 쏠렸다: 잘림 {cut_short} · 통째 {whole}");
    }

    #[test]
    fn oversize_pages_shrink_the_same_way() {
        // 윗선을 넘는 쪽은 뒤에서부터 줄을 덜고 next_offset 이 따라간다 — 옮겨 담은 구조 자료가 되돌아와 다시 지어도 같다
        let fix = Fix::new("oversize", &[("app/a.py", "def f():\n    pass\n")], &[("app/a.py", "f", 1, 2)], &[], &[]);
        let mut page = Page { summary: "big".into(), total: 120, ..Page::default() };
        for i in 0..100 {
            page.rows.push((format!("row {i} {}", "x".repeat(300)), json!({"path": "app/a.py", "line": i, "name": format!("n{i}"), "evidence": "y".repeat(300)})));
        }
        page.data.insert("extra".into(), json!({"keep": "me"}));
        page.data.insert("languages".into(), json!([1, 2, 3]));
        let view = View { map: &fix.map, conf: &fix.conf, idx: &fix.idx, branches: None };
        let log = fix.dir.join("daemon.log");
        let cx = Ctx { id: "fix", root: &fix.src, commit: &fix.commit, status: &fix.status, view: Some(&view), routes: None, log: &log, warnings: &fix.warnings };
        let got = finish(&cx, "find", &Args::new(), page);
        let items = got.data["items"].as_array().unwrap().len();
        assert!(items > 1 && items < 100, "{items}");
        assert!(got.size() <= MAX_REPLY);
        assert_eq!(got.data["total"], json!(120));
        assert_eq!(got.data["next_offset"], json!(items));
        assert_eq!((&got.data["extra"], &got.data["languages"]), (&json!({"keep": "me"}), &json!([1, 2, 3])));
        assert_eq!(got.data["items"][items - 1]["name"], json!(format!("n{}", items - 1)));
        assert_eq!(got.data["items"][0]["evidence"], json!("y".repeat(300)));
        assert_eq!(got.text.matches("\nrow ").count(), items, "글의 줄 수와 구조 줄 수가 같다");
        let keys: Vec<&String> = got.data.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["project", "status", "items", "total", "next_offset", "notes", "extra", "languages"]);
    }

    const NOTE: &str = "note: 1 other reading notes";

    #[test]
    fn answer_find_matches() {
        let fix = Fix::standard("find");
        let got = fix.ask("find", json!({"query": "save"}));
        assert_eq!(got.text, "find fix@abc12345 fresh | 'save': 1\napp/store.py:1 save [s/all] function callers=1 tests=1");
        assert!(!got.is_error);
        assert_eq!(got.data["items"], json!([{"path": "app/store.py", "line": 1, "name": "save", "owner": null, "at": "s/all", "grade": "certain", "evidence": "app/store.py:1"}]));
        assert_eq!((&got.data["project"], &got.data["status"], &got.data["total"], &got.data["next_offset"]), (&json!("fix"), &json!("fresh"), &json!(1), &json!(null)));
        assert_eq!(got.data["notes"], json!(["1 other reading notes"]));
        assert_eq!(fix.text("find", json!({"query": "store", "kind": "file"})), "find fix@abc12345 fresh | 'store': 2\napp/store.py [s/all] file used_by=1 tests=1\ntests/test_store.py [s/all] file used_by=0 tests=0");
        assert_eq!(fix.text("find", json!({"query": "all", "kind": "node"})), "find fix@abc12345 fresh | 'all': 1\ns/all 3 files");
        // 정의가 없으면 파일 이름에서
        assert_eq!(fix.text("find", json!({"query": "store.py"})), "find fix@abc12345 fresh | 'store.py': 2\napp/store.py [s/all] file used_by=1 tests=1\ntests/test_store.py [s/all] file used_by=0 tests=0");
        let none = format!("find fix@abc12345 fresh | 'zzz': 0\nno definition or file matches 'zzz'. The map lists functions, classes, types, declarations, file-level variables and constants, and files, but not local names; try search {{\"pattern\":\"zzz\"}}.\n{NOTE}");
        assert_eq!(fix.text("find", json!({"query": "zzz"})), none);
    }

    #[test]
    fn find_prefers_exact_and_non_test() {
        let src = [("app/a.py", "def save():\n    pass\n\ndef save_all():\n    pass\n"), ("tests/test_a.py", "def save():\n    pass\n\ndef only_here():\n    pass\n")];
        let fix = Fix::new("exact", &src, &[("app/a.py", "save", 1, 2), ("app/a.py", "save_all", 4, 5), ("tests/test_a.py", "save", 1, 2), ("tests/test_a.py", "only_here", 4, 5)], &[], &[]);
        let paths = |q: &str| -> Vec<String> { fix.ask("find", json!({"query": q})).data["items"].as_array().unwrap().iter().map(|i| format!("{}:{}", i["path"].as_str().unwrap(), i["line"])).collect() };
        assert_eq!(paths("save"), ["app/a.py:1"]);
        assert_eq!(paths("SAVE"), ["app/a.py:1"]);
        assert_eq!(paths("save()"), ["app/a.py:1"]);
        assert_eq!(paths("sav"), ["app/a.py:1", "app/a.py:4"]);
        assert_eq!(paths("only_here"), ["tests/test_a.py:4"], "시험에만 있으면 보인다");
    }

    /// 함수 · 클래스가 아닌 이름(몸 없는 선언 · 그 파일 안 이름 · 형)은 함수 · 클래스 뒤에 종류 이름표를 달고 나열한다 — 부르는 곳 · 시험 수는 없다
    #[test]
    fn find_lists_declarations_and_file_local_names_after_functions() {
        let src = [
            ("a/lib.lua", "local function helper(x) end\nfunction M.pub() end\n\n\nlocal Cfg = {}\n"),
            ("a/api.h", "int pub(void);\n"),
            ("a/api.c", "int pub(void) { return 1; }\n"),
            ("tests/t.lua", "local function helper() end\n"),
        ];
        let mut files: Vec<String> = src.iter().map(|s| s.0.to_string()).collect();
        files.sort();
        let listed = |file: &str, name: &str, line: u32, kind: &str| json!({"id": format!("{file}#{name}#{line}"), "label": name, "source_file": file, "file_type": "code", "source_location": format!("L{line}"), "_origin": "defs", "_listed": kind});
        let mut nodes = crate::refgraph::file_nodes(&files);
        nodes.push(json!({"id": "a/api.c#pub#1", "label": "pub()", "source_file": "a/api.c", "file_type": "code", "source_location": "L1", "_callable": true, "_end": 1}));
        nodes.extend([listed("a/lib.lua", "helper", 1, "local"), listed("a/api.h", "pub", 1, "spec"), listed("a/lib.lua", "Cfg", 5, "type"), listed("tests/t.lua", "helper", 1, "local")]);
        let fix = Fix::graphed("find-listed", &src, &[], &[], &[], json!({"nodes": nodes}));
        let rows = |q: &str| -> Vec<String> { fix.text("find", json!({"query": q})).lines().filter(|l| l.starts_with("a/") || l.starts_with("tests/")).map(String::from).collect() };
        // 함수 먼저, 그 뒤에 선언 — 이름이 같은 것끼리
        assert_eq!(rows("pub"), ["a/api.c:1 pub [s/all] function callers=0 tests=0", "a/api.h:1 pub [s/all] spec"]);
        // 시험 아닌 것이 있으면 시험의 같은 이름은 감춘다. 이름이 든 것(부분 글)도 나열한다
        assert_eq!(rows("helper"), ["a/lib.lua:1 helper [s/all] local"]);
        assert_eq!(rows("hel"), ["a/lib.lua:1 helper [s/all] local"]);
        assert_eq!(rows("Cfg"), ["a/lib.lua:5 Cfg [s/all] type"]);
        let got = fix.ask("find", json!({"query": "pub"}));
        assert_eq!(got.data["total"], json!(2));
        // 구조 항목: 나열 전용에만 kind 가 있다
        assert_eq!(got.data["items"][0].get("kind"), None);
        assert_eq!(got.data["items"][1]["kind"], json!("spec"));
        // find 가 알려 준 자리를 refs 에 그대로 넣어도 된다 — 몸 없는 선언은 하나뿐인 정의로, 나머지는 무엇인지 말한다
        let of = |at: &str| fix.text("refs", json!({"symbol": at}));
        assert!(of("a/api.h:1").contains("callers of pub (a/api.c:1): 0") && of("a/api.h:1").contains("note: a/api.h:1 only declares 'pub'; this answers its one definition, a/api.c:1."), "{}", of("a/api.h:1"));
        assert_eq!(of("a/lib.lua:5"), "error unknown_symbol: 'Cfg' is a type at a/lib.lua:5, not a function or class; the map keeps no callers of it. Try search {\"pattern\":\"Cfg\"}.");
        // 쪽 나누기에 함께 든다
        let page = fix.ask("find", json!({"query": "pub", "limit": 1, "offset": 1}));
        assert_eq!(page.data["items"].as_array().map(Vec::len), Some(1));
        assert_eq!(page.data["items"][0]["path"], json!("a/api.h"));
        // 이름 답이 하나라도 있으면(나열 전용만이어도) 파일 이름 답으로 넘어가지 않는다 — 파일 줄(`file used_by=`)이 없다
        assert!(!fix.text("find", json!({"query": "Cfg"})).contains(" file used_by="));
    }

    /// 변수 · 상수(value)와 함수를 담은 이름(held): 이름이 꼭 같으면 먼저, 흔한 이름의 값이 많아도 이름이 든 함수를 밀어내지 않고, 값의 이름만 맞으면 파일도 함께 답한다
    #[test]
    fn find_answers_values_and_functions_kept_in_variables() {
        let mut src = vec![("web/res.go", "var getHandler = withUser(func() {\n\tsave()\n})\nvar errors = 1\nconst Limit = 3\nfunc save() {}\nfunc configure() {}\n"), ("errors/list.go", "package errors\n"), ("web/http.go", "func routes() { handle(getHandler) }\n"), ("tests/x_test.go", "var getHandler = 1\n")];
        let many: Vec<(String, String)> = (0..9).map(|i| (format!("cfg/c{i}.go"), "var config = 1\n".to_string())).collect();
        src.extend(many.iter().map(|(f, t)| (f.as_str(), t.as_str())));
        let mut files: Vec<String> = src.iter().map(|s| s.0.to_string()).collect();
        files.sort();
        let mut nodes = crate::refgraph::file_nodes(&files);
        let node = |file: &str, name: &str, line: u32, end: u32, mark: &str| {
            let mut n = json!({"id": format!("{file}#{name}#{line}"), "label": if mark.is_empty() || mark == "held" { format!("{name}()") } else { name.to_string() }, "source_file": file, "file_type": "code", "source_location": format!("L{line}"), "_origin": "defs", "_end": end});
            if mark.is_empty() || mark == "held" {
                n["_callable"] = json!(true);
            }
            if !mark.is_empty() {
                n["_listed"] = json!(mark);
            }
            n
        };
        nodes.extend([node("web/res.go", "getHandler", 1, 3, "held"), node("web/res.go", "errors", 4, 4, "value"), node("web/res.go", "$errorsOf", 4, 4, "value"), node("web/res.go", "Limit", 5, 5, "value"), node("web/res.go", "save", 6, 6, ""), node("web/res.go", "configure", 7, 7, ""), node("web/http.go", "routes", 1, 1, ""), node("tests/x_test.go", "getHandler", 1, 1, "value")]);
        nodes.extend(many.iter().map(|(f, _)| node(f, "config", 1, 1, "value")));
        let call = |from: &str, to: &str, line: u32| json!({"source": from, "target": to, "relation": "calls", "confidence": "EXTRACTED", "source_location": format!("L{line}")});
        let fix = Fix::graphed("find-values", &src, &[], &[], &[], json!({"nodes": nodes, "links": [call("web/http.go", "web/res.go#getHandler#1", 1)], "local_links": [call("web/res.go", "web/res.go#save#6", 2)]}));
        let rows = |q: &str| -> Vec<String> { fix.text("find", json!({"query": q})).lines().filter(|l| l.contains(" [s/")).map(String::from).collect() };
        assert_eq!(rows("getHandler"), ["web/res.go:1 getHandler [s/all] function callers=1 tests=0"], "시험의 같은 이름은 감춘다");
        assert_eq!(rows("Limit"), ["web/res.go:5 Limit [s/all] value"]);
        assert_eq!(rows("$Limit"), rows("Limit"), "앞 기호는 이름에 들지 않는다");
        assert_eq!(rows("$errors"), rows("errors"), "기호까지 든 다른 이름($errorsOf)이 있어도 꼭 맞는 이름이 먼저다");
        let kept = rows("errors");
        assert_eq!(kept.first().map(String::as_str), Some("web/res.go:4 errors [s/all] value"));
        assert!(kept.iter().any(|r| r.starts_with("errors/list.go [")), "값의 이름이 파일 답을 가리지 않는다: {kept:?}");
        // 이름이 같은 값 아홉 가운데 다섯만 이름이 든 함수 앞에
        let common = rows("config");
        assert_eq!(common.iter().position(|r| r.contains(" configure ")), Some(DEFAULT_LIMIT / 4), "{common:?}");
        assert_eq!(common.iter().filter(|r| r.ends_with(" value")).count(), 9);
        // 담은 함수 안의 부름은 그 이름의 것이다. 값에 부르는 곳을 물으면 무엇인지와 자리를 말한다
        assert!(fix.text("refs", json!({"symbol": "save"})).contains("web/res.go:2 getHandler"), "{}", fix.text("refs", json!({"symbol": "save"})));
        let told = fix.text("refs", json!({"symbol": "Limit"}));
        assert!(told.contains("'Limit' is a value at web/res.go:5, not a function or class"), "{told}");
    }

    /// 변수 · 열쇠의 이름이 더해져도 선언(함수 · 클래스 · 형)만으로 하던 답은 하나도 사라지지 않고, 이름 하나를 묻는 도구는 선언한 것을 고른다
    #[test]
    fn kept_names_never_hide_declared_ones() {
        let src = [("db/user.go", "type User struct {}\ntype Config = int\nfunc closeModal() {}\nfunc load() {}\nfunc renderRow() {}\n"), ("tests/mock.js", "const m = { user: () => 1, close: () => 1, load: () => 1, config: 1 }\n"), ("web/pages.js", "{ render }\n")];
        let files: Vec<String> = src.iter().map(|s| s.0.to_string()).collect();
        let mut nodes = crate::refgraph::file_nodes(&files);
        let mut add = |file: &str, name: &str, line: u32, more: Value| {
            let mut n = json!({"id": format!("{file}#{name}#{line}"), "label": name, "source_file": file, "file_type": "code", "source_location": format!("L{line}"), "_origin": "defs", "_end": line});
            n.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            nodes.push(n);
        };
        let (func, held) = (json!({"_callable": true}), json!({"_callable": true, "_listed": "held"}));
        add("db/user.go", "User", 1, json!({"_callable": true, "_callable_class": true}));
        add("db/user.go", "Config", 2, json!({"_listed": "type"}));
        for (name, line) in [("closeModal()", 3), ("load()", 4), ("renderRow()", 5)] {
            add("db/user.go", name, line, func.clone());
        }
        for name in ["user()", "close()", "load()"] {
            add("tests/mock.js", name, 1, held.clone());
        }
        add("tests/mock.js", "config", 1, json!({"_listed": "value"}));
        for line in 1..=30 {
            add("web/pages.js", "render()", line, held.clone());
        }
        let fix = Fix::graphed("find-kept", &src, &[], &[], &[], json!({"nodes": nodes}));
        let rows = |q: &str| -> Vec<String> { fix.text("find", json!({"query": q})).lines().filter(|l| l.contains(" [s/")).map(|l| l.split(" [").next().unwrap().to_string()).collect() };
        assert_eq!(rows("user"), ["db/user.go:1 User"], "시험의 가짜 user 가 클래스를 가리지 않는다");
        assert_eq!(rows("config"), ["db/user.go:2 Config"]);
        assert_eq!(rows("load"), ["db/user.go:4 load"]);
        assert_eq!(rows("close"), ["tests/mock.js:1 close", "db/user.go:3 closeModal"], "이름이 꼭 같은 것 먼저, 이름이 든 함수도 남는다");
        let first = rows("render");
        assert_eq!((first.len(), first.iter().position(|r| r.ends_with("renderRow"))), (DEFAULT_LIMIT, Some(DEFAULT_LIMIT / 2)), "흔한 열쇠 서른이 첫 쪽을 다 차지하지 않는다: {first:?}");
        for (symbol, at) in [("user", "db/user.go:1"), ("load", "db/user.go:4"), ("close", "tests/mock.js:1")] {
            let told = fix.text("refs", json!({"symbol": symbol}));
            assert!(told.contains(at) && !told.contains("ambiguous"), "{symbol}: {told}");
        }
    }

    /// 함수를 담은 변수 · 열쇠와 선언한 이름을 함께 견준다 — 대소문자까지 같은 것 · 시험이 아닌 것이 앞서고, 나란하면 선언이 답하며 담은 것은 한 줄로 알린다
    #[test]
    fn kept_functions_answer_when_they_are_nearer_and_are_told_when_not() {
        let src = [("go/gin.go", "type Engine struct {}\nfunc Boot() {}\n"), ("go/gins.go", "var engine = once(func() {})\nfunc Use() { engine() }\n"), ("web/actions.js", "function create() {}\nfunction Page() { create() }\nclass Render {}\n"),
                   ("api/users.js", "const create = handler(() => 1)\nconst check = handler(() => 1)\nfunction mount() { check(); create() }\n"), ("api/rows.js", "{ render }\n"), ("tests/users.js", "function check() {}\nfunction twice() {}\n"),
                   ("lib/a.js", "function twin() {}\nfunction Wide() {}\n"), ("lib/b.js", "function twin() {}\nconst twin = handler(() => 1)\nfunction Wide() {}\n"), ("lib/rows.js", "{ wide }\n")];
        let files: Vec<String> = src.iter().map(|s| s.0.to_string()).collect();
        let mut nodes = crate::refgraph::file_nodes(&files);
        let id = |file: &str, name: &str, line: u32| format!("{file}#{name}#{line}");
        let mut add = |file: &str, name: &str, line: u32, held: bool| {
            let mut n = json!({"id": id(file, name, line), "label": format!("{name}()"), "source_file": file, "file_type": "code", "source_location": format!("L{line}"), "_origin": "defs", "_end": line, "_callable": true});
            if held {
                n["_listed"] = json!("held");
            }
            nodes.push(n);
        };
        for (file, name, line) in [("go/gin.go", "Engine", 1), ("go/gin.go", "Boot", 2), ("go/gins.go", "Use", 2), ("web/actions.js", "create", 1), ("web/actions.js", "Page", 2), ("web/actions.js", "Render", 3), ("api/users.js", "mount", 3), ("tests/users.js", "check", 1), ("lib/a.js", "twin", 1), ("lib/a.js", "Wide", 2), ("lib/b.js", "twin", 1), ("lib/b.js", "Wide", 3)] {
            add(file, name, line, false);
        }
        for (file, name, line) in [("go/gins.go", "engine", 1), ("api/users.js", "create", 1), ("api/users.js", "check", 2), ("lib/b.js", "twin", 2)] {
            add(file, name, line, true);
        }
        add("web/actions.js", "title", 2, false);
        for line in 1..=5 {
            add("api/rows.js", "title", line, true);
        }
        for line in 1..=30 {
            add("api/rows.js", "render", line, true);
            add("lib/rows.js", "wide", line, true);
        }
        let call = |from: (&str, &str, u32), to: (&str, &str, u32)| json!({"source": id(from.0, from.1, from.2), "target": id(to.0, to.1, to.2), "relation": "calls", "confidence": "INFERRED", "source_location": format!("L{}", from.2)});
        let links = [
            call(("go/gins.go", "Use", 2), ("go/gins.go", "engine", 1)),
            call(("web/actions.js", "Page", 2), ("web/actions.js", "create", 1)),
            call(("api/users.js", "mount", 3), ("api/users.js", "create", 1)),
            call(("api/users.js", "mount", 3), ("api/users.js", "check", 2)),
        ];
        let fix = Fix::graphed("find-nearer", &src, &[], &[], &[], json!({"nodes": nodes, "links": links}));
        let told = |symbol: &str| fix.text("refs", json!({"symbol": symbol}));
        let rows = |q: &str| -> Vec<String> { fix.text("find", json!({"query": q})).lines().filter(|l| l.contains(" [s/")).map(|l| l.split(" [").next().unwrap().to_string()).collect() };
        // 대소문자까지 같은 담은 이름이 대소문자만 다른 선언보다 먼저다. 전에 답하던 선언은 알림에 남는다
        for (symbol, at) in [("engine", "callers of engine (go/gins.go:1): 1"), ("engine()", "callers of engine (go/gins.go:1): 1"), ("Engine", "callers of Engine (go/gin.go:1): 0")] {
            assert!(told(symbol).contains(at), "{symbol}: {}", told(symbol));
        }
        assert!(told("engine").contains("note: 'engine' also names go/gin.go:1 Engine [s/all] function callers=0 tests=0. Not part of this answer: retry with symbol=<file:line>."), "{}", told("engine"));
        assert!(!told("Engine").contains("also names"), "{}", told("Engine"));
        assert_eq!((rows("engine"), rows("Engine")), (vec!["go/gins.go:1 engine".to_string(), "go/gin.go:1 Engine".into()], vec!["go/gin.go:1 Engine".to_string()]));
        // 시험에만 있는 선언은 시험 밖의 담은 이름을 가리지 않는다
        assert!(told("check").contains("callers of check (api/users.js:2): 1") && told("check").contains("also names tests/users.js:1 check"), "{}", told("check"));
        assert_eq!(rows("check"), ["api/users.js:2 check", "tests/users.js:1 check"]);
        // 이름까지 같으면 선언이 답하고 담은 것은 부르는 곳 수와 함께 알린다 — trace 도 어느 인자인지 말한다
        assert!(told("create").contains("callers of create (web/actions.js:1): 1") && told("create").contains("also names api/users.js:1 create [s/all] function callers=1 tests=0."), "{}", told("create"));
        let trace = fix.text("trace", json!({"from": "mount", "to": "create"}));
        assert!(trace.contains("'create' also names api/users.js:1 create") && trace.contains("retry with to=<file:line>"), "{trace}");
        // 담은 것이 여럿이면 하던 답을 되묻기로 바꾸지 않는다
        assert!(told("render").contains("callers of Render (web/actions.js:3): 0") && told("render").contains("(+27 more; use find)"), "{}", told("render"));
        // 이미 되묻던 이름이면 담은 것도 후보에 든다
        assert!(told("twin").contains("has 3 definitions") && told("twin").contains("lib/b.js:2 twin"), "{}", told("twin"));
        let wide = told("wide");
        assert!(wide.contains("lib/rows.js:10 wide") && wide.contains("lib/a.js:2 Wide") && wide.contains("lib/b.js:3 Wide") && wide.ends_with("... 20 more; use find"), "{wide}");
        // 찾기 앞의 귀띔: 담은 이름이 많으면 선언한 것만 말하고, 담은 이름뿐이면 말하지 않는다
        assert_eq!(hint(&fix, "grep", "title"), "code-lanes: title defined web/actions.js:2");
        assert_eq!(hint(&fix, "grep", "render"), "");
        // 명령줄 — 찾기의 차례와 trace 의 뿌리
        let view = View { map: &fix.map, conf: &fix.conf, idx: &fix.idx, branches: None };
        let at = |got: Value| -> Vec<String> { got["items"].as_array().unwrap().iter().map(|i| format!("{}:{} {}", i["file"].as_str().unwrap(), i["line"], i["name"].as_str().unwrap())).collect() };
        assert_eq!(at(view.search(false, "engine", 10, true, true)), ["go/gins.go:1 engine", "go/gin.go:1 Engine"]);
        assert_eq!(at(view.search(false, "Engine", 10, true, true)), ["go/gin.go:1 Engine", "go/gins.go:1 engine"]);
        let roots = |q: &str| crate::nav::Trace { view: &view, each: 10 }.view(q, 1, true, false);
        assert_eq!(at(roots("engine")), ["go/gins.go:1 engine", "go/gin.go:1 Engine"]);
        assert_eq!(at(roots("create")), ["web/actions.js:1 create", "api/users.js:1 create"]);
        let many = roots("render");
        assert_eq!((at(many.clone()).len(), many["total"].clone()), (6, json!(31)));
        assert!(at(many).contains(&"web/actions.js:3 Render".to_string()));
    }

    /// 이름이 같은 나열 전용 정의(module · type …)가 있어도, 이름이 같은 함수 · 클래스가 없으면 이름이 든 함수 · 클래스를 여전히 낸다(나열 정의가 없던 때의 답을 줄이지 않는다)
    #[test]
    fn find_keeps_substring_hits_when_a_listed_name_matches_exactly() {
        let src = [("a/w.rb", "module Widget\nend\nclass WidgetFactory\nend\ndef make_widget\nend\n")];
        let files: Vec<String> = src.iter().map(|s| s.0.to_string()).collect();
        let mut nodes = crate::refgraph::file_nodes(&files);
        nodes.push(json!({"id": "a/w.rb#WidgetFactory#3", "label": "WidgetFactory", "source_file": "a/w.rb", "file_type": "code", "source_location": "L3", "_callable": true, "_callable_class": true, "_end": 4}));
        nodes.push(json!({"id": "a/w.rb#make_widget#5", "label": "make_widget()", "source_file": "a/w.rb", "file_type": "code", "source_location": "L5", "_callable": true, "_end": 6}));
        nodes.push(json!({"id": "a/w.rb#Widget#1", "label": "Widget", "source_file": "a/w.rb", "file_type": "code", "source_location": "L1", "_origin": "defs", "_listed": "module"}));
        let fix = Fix::graphed("find-listed-part", &src, &[], &[], &[], json!({"nodes": nodes}));
        let rows: Vec<String> = fix.text("find", json!({"query": "Widget"})).lines().filter(|l| l.starts_with("a/")).map(String::from).collect();
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert!(rows.iter().any(|r| r.starts_with("a/w.rb:3 WidgetFactory") && r.contains(" class ")), "{rows:?}");
        assert!(rows.iter().any(|r| r.starts_with("a/w.rb:5 make_widget") && r.contains(" function ")), "{rows:?}");
        assert_eq!(rows.first().map(String::as_str), Some("a/w.rb:1 Widget [s/all] module"), "이름이 꼭 같은 것이 먼저");
    }

    #[test]
    fn answer_refs_matches() {
        let fix = Fix::standard("refs");
        let callers = "refs fix@abc12345 fresh | callers of save (app/store.py:1): 1, tests: 1\napp/main.py:3 run [s/all] !";
        for symbol in ["save", "save()", "app/store.py:1", "app/store.py:2", "store.save"] {
            assert_eq!(fix.text("refs", json!({"symbol": symbol})), callers, "{symbol}");
        }
        assert_eq!(fix.text("refs", json!({"symbol": "load"})), "refs fix@abc12345 fresh | callers of load (app/main.py:5): 1, tests: 0\napp/main.py:2 run [s/all] ?");
        assert_eq!(fix.text("refs", json!({"symbol": "run", "direction": "callees"})), "refs fix@abc12345 fresh | callees of run (app/main.py:1): 2\napp/main.py:3 save [s/all] ! def=app/store.py:1\napp/main.py:2 load [s/all] ? def=app/main.py:5");
        assert_eq!(fix.text("refs", json!({"symbol": "save", "direction": "tests"})), "refs fix@abc12345 fresh | tests of save (app/store.py:1): 1\ntests/test_store.py:2 test_save [s/all] !");
        // 시험 함수를 물으면 시험이 부른 것도 부르는 곳
        assert_eq!(fix.text("refs", json!({"symbol": "test_save", "direction": "callees"})), "refs fix@abc12345 fresh | callees of test_save (tests/test_store.py:1): 1\ntests/test_store.py:2 save [s/all] ! def=app/store.py:1");
        let empty = format!("refs fix@abc12345 fresh | callers of run (app/main.py:1): 0, tests: 0\nno callers in the map. It can miss calls through interfaces, function values or names defined twice in one file; check with search {{\"pattern\":\"run\"}}.\n{NOTE}");
        assert_eq!(fix.text("refs", json!({"symbol": "run"})), empty);
        let got = fix.ask("refs", json!({"symbol": "save"}));
        assert_eq!(got.data["items"], json!([{"path": "app/main.py", "line": 1, "name": "run", "owner": null, "at": "s/all", "grade": "certain", "evidence": "app/main.py:3", "depth": 1}]));
    }

    #[test]
    fn refs_depth_indents_the_next_level() {
        let src = [("app/x.py", "def a():\n    b()\n"), ("app/y.py", "def b():\n    c()\n"), ("app/z.py", "def c():\n    pass\n")];
        let fix = Fix::new("depth", &src, &[("app/x.py", "a", 1, 2), ("app/y.py", "b", 1, 2), ("app/z.py", "c", 1, 2)], &[("app/x.py", ("app/y.py", "b", 1), 2), ("app/y.py", ("app/z.py", "c", 1), 2)], &[]);
        assert_eq!(fix.text("refs", json!({"symbol": "c", "depth": 2})), "refs fix@abc12345 fresh | callers of c (app/z.py:1): 2, tests: 0\napp/y.py:2 b [s/all] !\n  app/x.py:2 a [s/all] !");
        assert_eq!(fix.text("refs", json!({"symbol": "a", "direction": "callees", "depth": 5})), "refs fix@abc12345 fresh | callees of a (app/x.py:1): 2\napp/x.py:2 b [s/all] ! def=app/y.py:1\n  app/y.py:2 c [s/all] ! def=app/z.py:1");
    }

    #[test]
    fn errors_name_the_next_step() {
        let src = [("app/a.py", "def save():\n    pass\n"), ("app/b.py", "def save():\n    pass\n")];
        let fix = Fix::new("errors", &src, &[("app/a.py", "save", 1, 2), ("app/b.py", "save", 1, 2)], &[], &[]);
        let error = |tool: &str, args: Value| {
            let got = fix.ask(tool, args);
            assert!(got.is_error, "{}", got.text);
            got.text
        };
        assert_eq!(error("refs", json!({"symbol": "sav"})), "error unknown_symbol: no definition named 'sav'. Close names: save (app/a.py:1), save (app/b.py:1). Or search {\"pattern\":\"sav\"}.");
        assert_eq!(error("refs", json!({"symbol": "qqqq"})), "error unknown_symbol: no definition named 'qqqq'. Try search {\"pattern\":\"qqqq\"}.");
        assert_eq!(error("refs", json!({"symbol": "save"})), "error ambiguous_symbol: 'save' has 2 definitions; retry with symbol=<file:line>:\napp/a.py:1 save [s/all]\napp/b.py:1 save [s/all]");
        assert_eq!(fix.text("refs", json!({"symbol": "app/b.py:1"})).lines().next().unwrap(), "refs fix@abc12345 fresh | callers of save (app/b.py:1): 0, tests: 0");
        assert!(error("refs", json!({"symbol": "app/a.py:9"})).starts_with("error unknown_symbol: no definition at app/a.py:9."));
        assert!(error("refs", json!({"symbol": "../x.py:1"})).starts_with("error path_outside_project: '../x.py' is outside "));
        for (tool, args, want) in [
            ("refs", json!({}), "symbol must be given"),
            ("refs", json!({"symbol": " "}), "symbol must be a non-empty string"),
            ("refs", json!({"symbol": "save", "depth": 9}), "depth must be an integer 1..5; got 9"),
            ("refs", json!({"symbol": "save", "limit": 0}), "limit must be an integer 1..100; got 0"),
            ("refs", json!({"symbol": "save", "offset": -1}), "offset must be an integer >= 0; got -1"),
            ("refs", json!({"symbol": "save", "direction": "up"}), "direction must be one of callers, callees, tests; got \"up\""),
            ("refs", json!({"symbol": 3}), "symbol must be a string; got 3"),
            ("refs", json!({"symbol": "save", "nope": 1}), "unknown argument 'nope'; refs takes: symbol, direction, depth, project, limit, offset"),
            ("nope", json!({}), "unknown tool 'nope'"),
        ] {
            let got = error(tool, args);
            assert!(got.starts_with(&format!("error invalid_argument: {want}")), "{got}");
        }
        // 서버가 내는 것
        assert_eq!(refused(&Refusal::NotGitRoot, "/tmp/plain").text, "error not_a_git_repo: /tmp/plain is not inside a git repository. Pass project=<repo dir>, or register it once: code-lanes add <dir>");
        assert_eq!(refused(&Refusal::HomeDir, "/root").text, "error home_dir: this folder cannot be a project. Pass project=<repo dir>.");
        assert_eq!(unknown_project("zz").text, "error unknown_project: no project 'zz'. Pass an absolute repository path.");
        assert_eq!(build_failed("no_code", Path::new("/c/daemon.log")).text, "error build_failed: no_code. Log: /c/daemon.log");
    }

    #[test]
    fn answers_are_ascii_english() {
        let mut fix = Fix::standard("ascii");
        fix.status = Status::Stale("그래프를 못 읽음".into());
        fix.warnings = vec!["hand_rules_invalid: .code-lanes/flow.json: 한글 까닭".into()];
        fix.commit = "커밋 없음".into();
        let ascii = |got: &Answer| {
            let data = got.data.to_string();
            assert!(got.text.is_ascii() && data.is_ascii(), "{}\n{data}", got.text);
        };
        let got = fix.ask("refs", json!({"symbol": "save"}));
        ascii(&got);
        assert_eq!(got.text, "refs fix@- stale | callers of save (app/store.py:1): 1, tests: 1\napp/main.py:3 run [s/all] !\nnote: stale: see the log\nnote: hand_rules_invalid: see the log");
        for (tool, args) in [("routes", json!({})), ("find", json!({"query": "save"})), ("find", json!({"query": "zzz"})), ("refs", json!({"symbol": "zzz"}))] {
            ascii(&fix.ask(tool, args));
        }
        for (tool, args) in [("overview", json!({})), ("overview", json!({"node": "app"})), ("overview", json!({"node": "x"})), ("file", json!({"path": "app/store.py"})),
                             ("file", json!({"path": "x.py"})), ("search", json!({"pattern": "save"})), ("search", json!({"pattern": "(", "literal": false}))] {
            ascii(&fix.ask(tool, args));
        }
        fix.status = Status::Stale("re-reading".into());
        assert!(fix.text("find", json!({"query": "save"})).contains("note: stale: re-reading"));
        ascii(&build_failed("지도를 못 만듦", Path::new("/c/daemon.log")));
        fix.status = Status::Building { state: "building", elapsed_s: 12 };
        let got = fix.ask("refs", json!({"symbol": "save"}));
        ascii(&got);
        assert_eq!(got.text.lines().next().unwrap(), "refs fix@- building | reading files, 12s elapsed. Retry in 10s; search works now.");
        assert_eq!((&got.data["status"], &got.data["retry_after_s"], &got.data["elapsed_s"], got.is_error), (&json!("building"), &json!(10), &json!(12), false));
    }

    /// 글 · 구조 자료의 모든 글에서 제어 글자(글의 줄바꿈 빼고)와 글자 방향 글자를 찾는다
    fn raw_chars(got: &Answer) -> Vec<char> {
        fn walk(v: &Value, out: &mut Vec<char>) {
            match v {
                Value::String(s) => out.extend(s.chars().filter(|c| crate::plain::is_break(*c) || crate::plain::is_trick(*c))),
                Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                Value::Object(o) => o.iter().for_each(|(k, x)| {
                    out.extend(k.chars().filter(|c| crate::plain::is_break(*c) || crate::plain::is_trick(*c)));
                    walk(x, out);
                }),
                _ => {}
            }
        }
        let mut out: Vec<char> = got.text.chars().filter(|c| *c != '\n' && (crate::plain::is_break(*c) || crate::plain::is_trick(*c))).collect();
        walk(&got.data, &mut out);
        out
    }

    /// 파일 이름의 ESC · OSC · 글자 방향 글자는 어느 도구의 글 · 구조 답으로도 날것으로 나가지 않는다
    #[test]
    fn hostile_file_names_do_not_reach_the_ai_raw() {
        assert_eq!(clean("a\u{1b}[31m\u{202e}b\tc\u{7}", 100), "a [31m?b c ");
        assert_eq!(clean("a\u{2028}b\u{2029}c\u{e0041}d", 100), "a b c?d");
        let hostile = "app/ev\u{1b}]8;;x\u{7}il\u{202e}\u{2028}\u{e0041}.py";
        let src = [(hostile, "def evil():\n    pass\n"), ("app/user.py", "def use_it():\n    evil()\n")];
        let fix = Fix::new("hostile", &src, &[(hostile, "evil", 1, 2), ("app/user.py", "use_it", 1, 2)], &[("app/user.py", (hostile, "evil", 1), 2)], &[]);
        for (tool, args) in [
            ("find", json!({"query": "evil"})),
            ("find", json!({"query": "ev", "kind": "file"})),
            ("refs", json!({"symbol": "evil"})),
            ("file", json!({"path": "app/user.py"})),
            ("impact", json!({"files": [hostile]})),
            ("search", json!({"pattern": "evil"})),
            ("overview", json!({"node": "app"})),
            ("overview", json!({})),
            ("file", json!({"path": hostile})),
            ("find", json!({"query": "no\u{1b}[2Jhit\u{202e}"})),
        ] {
            let got = fix.ask(tool, args.clone());
            assert_eq!(raw_chars(&got), Vec::<char>::new(), "{tool} {args}\n{}", got.text);
        }
        // 이름이 답에 실리는 도구가 있어야 이 시험이 뜻이 있다
        assert!(fix.text("find", json!({"query": "evil"})).contains("il?"), "{}", fix.text("find", json!({"query": "evil"})));
    }

    #[test]
    fn absolute_path_inside_root_is_answered() {
        let fix = Fix::standard("absolute");
        let full = format!("{}/app/store.py", fix.src.display());
        assert_eq!(fix.text("refs", json!({"symbol": format!("{full}:1")})), fix.text("refs", json!({"symbol": "app/store.py:1"})));
        let got = fix.ask("refs", json!({"symbol": "/etc/passwd:1"}));
        assert!(got.text.starts_with("error path_outside_project: '/etc/passwd' is outside "), "{}", got.text);
    }

    /// target 을 app/callers.py 의 함수 n 개가 부른다
    fn many(name: &str, dir: &str, n: u32) -> Fix {
        let (callers, target) = (format!("{dir}callers.py"), format!("{dir}target.py"));
        let body: String = (0..n).map(|i| format!("def caller_{i:05}():\n    target()\n")).collect();
        let names: Vec<String> = (0..n).map(|i| format!("caller_{i:05}")).collect();
        let mut defs: Vec<Def> = vec![(target.as_str(), "target", 1, 2)];
        defs.extend(names.iter().enumerate().map(|(i, name)| (callers.as_str(), name.as_str(), 2 * i as u32 + 1, 2 * i as u32 + 2)));
        let calls: Vec<Call> = (0..n).map(|i| (callers.as_str(), (target.as_str(), "target", 1), 2 * i + 2)).collect();
        // 같은 파일 선이 아니라 다른 파일 선 — 부른 쪽은 끝 줄로 정해진다
        Fix::new(name, &[(&callers, &body), (&target, "def target():\n    pass\n")], &defs, &calls, &[])
    }

    #[test]
    fn limit_and_offset_paginate() {
        let fix = many("page", "app/", 25);
        let got = fix.ask("refs", json!({"symbol": "target"}));
        let lines: Vec<&str> = got.text.lines().collect();
        assert_eq!(lines.len(), 1 + 20 + 2, "{}", got.text);
        assert_eq!(lines[0], "refs fix@abc12345 fresh | callers of target (app/target.py:1): 25, tests: 0");
        assert_eq!(lines[1], "app/callers.py:2 caller_00000 [s/all] !");
        assert_eq!(lines[21..], ["... 5 more (offset=20)", "next: refs {\"symbol\":\"target\",\"offset\":20}"]);
        assert_eq!((&got.data["total"], &got.data["next_offset"], got.data["items"].as_array().unwrap().len()), (&json!(25), &json!(20), 20));
        let rest = fix.ask("refs", json!({"symbol": "target", "offset": 20, "limit": 10}));
        assert_eq!(rest.text.lines().count(), 6, "{}", rest.text);
        assert_eq!(rest.data["next_offset"], json!(null));
        assert_eq!(rest.text.lines().nth(1), Some("app/callers.py:42 caller_00020 [s/all] !"));
        let past = fix.ask("refs", json!({"symbol": "target", "offset": 100}));
        assert_eq!(past.text, "refs fix@abc12345 fresh | callers of target (app/target.py:1): 25, tests: 0");
    }

    #[test]
    fn answer_never_exceeds_24kib() {
        let dir = format!("{}/", ["d".repeat(60), "e".repeat(60), "f".repeat(60), "g".repeat(60), "h".repeat(60)].join("/"));
        let fix = many("big", &dir, 5000);
        let got = fix.ask("refs", json!({"symbol": "target", "limit": 100}));
        let wire = json!({"content": [{"type": "text", "text": got.text}], "structuredContent": got.data, "isError": got.is_error}).to_string();
        assert!(wire.len() <= MAX_REPLY && wire.len() <= 24 * 1024, "{}", wire.len());
        let items = got.data["items"].as_array().unwrap().len();
        let rows = got.text.lines().filter(|l| l.contains("callers.py:")).count();
        assert!(items > 10 && items < 100, "{items}");
        assert_eq!((rows, got.data["next_offset"].as_u64(), got.data["total"].as_u64()), (items, Some(items as u64), Some(5000)));
        assert!(got.text.contains(&format!("... {} more (offset={items})", 5000 - items)), "{}", &got.text[got.text.len() - 200..]);
    }

    #[test]
    fn gemini_extra_argument_is_ignored() {
        let fix = many("gemini", "app/", 25);
        let plain = fix.text("refs", json!({"symbol": "target"}));
        assert_eq!(fix.text("refs", json!({"symbol": "target", "wait_for_previous": true})), plain);
        assert!(plain.contains("... 5 more (offset=20)") && !plain.contains("wait_for_previous"), "{plain}");
    }

    /// a ← b ← c 로 쓰는 셋과, b 를 보는 시험
    fn layered(name: &str) -> Fix {
        let src = [("app/a.py", "def a():\n    pass\n"), ("app/b.py", "def b():\n    a()\n"), ("app/c.py", "def c():\n    b()\n"), ("tests/test_b.py", "def test_b():\n    b()\n")];
        Fix::new(
            name,
            &src,
            &[("app/a.py", "a", 1, 2), ("app/b.py", "b", 1, 2), ("app/c.py", "c", 1, 2), ("tests/test_b.py", "test_b", 1, 2)],
            &[("app/b.py", ("app/a.py", "a", 1), 2), ("app/c.py", ("app/b.py", "b", 1), 2), ("tests/test_b.py", ("app/b.py", "b", 1), 2)],
            &[],
        )
    }

    #[test]
    fn answer_impact_matches() {
        let fix = Fix::standard("impact");
        let want = "impact fix@abc12345 fresh | 1 changed: level1 1, level2 0, tests 1\nlevel1 app/main.py uses app/store.py\ntest tests/test_store.py - covers app/store.py";
        let got = fix.ask("impact", json!({"files": ["app/store.py"]}));
        assert_eq!(got.text, want);
        assert_eq!(got.data["items"][0], json!({"path": "app/main.py", "line": null, "name": null, "owner": null, "at": "s/all", "grade": null, "evidence": null, "kind": "level1", "uses": "app/store.py"}));
        assert_eq!(got.data["items"][1]["why"], json!(["covers app/store.py"]));
        assert_eq!(got.data["changed"], json!([{"path": "app/store.py", "in_map": true}]));
        let gone = fix.text("impact", json!({"files": ["app/gone.py"]}));
        assert_eq!(gone, format!("impact fix@abc12345 fresh | 1 changed: level1 0, level2 0, tests 0\napp/gone.py is not in the map (not code, over a limit, or new)\n{NOTE}"));
        // 두 단계 · 부르는 파일의 시험
        let deep = layered("impact-deep");
        assert_eq!(deep.text("impact", json!({"files": ["app/a.py"]})), "impact fix@abc12345 fresh | 1 changed: level1 1, level2 1, tests 1\nlevel1 app/b.py uses app/a.py\ntest tests/test_b.py - test of caller app/b.py\nlevel2 app/c.py uses app/b.py");
        assert_eq!(deep.text("impact", json!({"files": ["app/c.py"]})), format!("impact fix@abc12345 fresh | 1 changed: level1 0, level2 0, tests 0\nno file in the map uses these files and no test covers them.\n{NOTE}"));
    }

    /// 새 띄우기 색인: user 는 store.save 를 확실히, maybe 는 store.load 를 짐작으로, cand 는 store.save 를 후보로 부른다. far → user, test_maybe → maybe
    fn served(name: &str) -> Fix {
        let src = [
            ("app/store.py", "def save():\n    pass\n\ndef load():\n    pass\n"),
            ("app/user.py", "def use_it():\n    save()\n"),
            ("app/maybe.py", "def guess_it():\n    x.load()\n"),
            ("app/cand.py", "def pick():\n    y.save()\n"),
            ("app/far.py", "def far():\n    use_it()\n"),
            ("app/lonely.cs", "class Lonely { }\n"),
            ("tests/test_maybe.py", "def test_it():\n    guess_it()\n"),
        ];
        let defs = [("app/store.py", "save", 1, 2), ("app/store.py", "load", 4, 5), ("app/user.py", "use_it", 1, 2), ("app/maybe.py", "guess_it", 1, 2), ("app/cand.py", "pick", 1, 2), ("app/far.py", "far", 1, 2), ("tests/test_maybe.py", "test_it", 1, 2)];
        let link = |from: &str, to: &str, grade: &str| json!({"source": from, "target": to, "relation": "calls", "confidence": grade, "source_location": "L2"});
        let links = json!([
            link("app/user.py", "app/store.py#save#1", "EXTRACTED"),
            link("app/maybe.py", "app/store.py#load#4", "INFERRED"),
            link("app/cand.py", "app/store.py#save#1", "AMBIGUOUS"),
            link("app/far.py", "app/user.py#use_it#1", "EXTRACTED"),
            link("tests/test_maybe.py", "app/maybe.py#guess_it#1", "EXTRACTED"),
        ]);
        Fix::graphed(name, &src, &defs, &[], &[], json!({"server_build": true, "links": links}))
    }

    #[test]
    fn served_impact_keeps_guessed_users_apart() {
        let fix = served("served-impact");
        let want = "impact fix@abc12345 fresh | 1 changed: level1 1 (+2 ?), level2 1, tests 1\nlevel1 app/user.py uses app/store.py\nlevel1 app/cand.py uses app/store.py ?\nlevel1 app/maybe.py uses app/store.py ?\ntest tests/test_maybe.py - test of possible caller app/maybe.py\nlevel2 app/far.py uses app/user.py";
        let got = fix.ask("impact", json!({"files": ["app/store.py"]}));
        assert_eq!(got.text, want);
        assert_eq!((&got.data["items"][0]["grade"], &got.data["items"][1]["grade"]), (&json!(null), &json!("inferred")));
    }

    /// 후보(2~3 곳 가운데 하나)로만 쓰이는 파일을 "아무도 안 씀" 이라고 답하지 않는다
    #[test]
    fn served_answers_never_call_a_candidate_only_file_unused() {
        let src = [("app/store.py", "def save():\n    pass\n"), ("app/user.py", "def use_it():\n    x.save()\n"), ("tests/test_user.py", "# store\ndef test_use():\n    x.save()\n")];
        let defs = [("app/store.py", "save", 1, 2), ("app/user.py", "use_it", 1, 2), ("tests/test_user.py", "test_use", 2, 3)];
        let link = |from: &str| json!({"source": from, "target": "app/store.py#save#1", "relation": "calls", "confidence": "AMBIGUOUS", "source_location": "L2"});
        let fix = Fix::graphed("served-candonly", &src, &defs, &[], &[], json!({"server_build": true, "links": [link("app/user.py"), link("tests/test_user.py")]}));
        let refs = fix.text("refs", json!({"symbol": "save"}));
        assert!(refs.contains("app/user.py:2 use_it [s/all] ?"), "{refs}");
        let impact = fix.text("impact", json!({"files": ["app/store.py"]}));
        assert!(!impact.contains("no use or test"), "{impact}");
        assert!(impact.contains("level1 0 (+1 ?)") && impact.contains("\nlevel1 app/user.py uses app/store.py ?") && impact.contains("\ntest tests/test_user.py - may cover app/store.py ?"), "{impact}");
        let file = fix.text("file", json!({"path": "app/store.py"}));
        assert!(file.contains("used by 0 (+1 ?), uses 0, tests 0 (+1 ?)") && file.contains("\nmaybe used by: app/user.py ?") && file.contains("\nmaybe tests: tests/test_user.py ?"), "{file}");
        let found = fix.text("find", json!({"query": "store", "kind": "file"}));
        assert!(found.contains("app/store.py [s/all] file used_by=0 (+1 ?) tests=0 (+1 ?)"), "{found}");
        let folder = fix.text("overview", json!({"node": "app"}));
        assert!(folder.contains("app/store.py (used by 0 files +1 ?, 1 function)"), "{folder}");
        // 순위에는 후보를 안 센다
        let top = fix.text("overview", json!({}));
        assert!(!top.contains("most used file") && !top.contains("most called function"), "{top}");
    }

    /// 시험의 후보 부름에 가져오기 · 이름 근거가 없으면 시험 줄로 올리지는 않되, 조용히 "0 · 안 씀" 으로 끝내지 않는다
    #[test]
    fn served_answers_mention_tests_that_only_share_a_name() {
        let src = [("app/store.py", "def save():\n    pass\n"), ("tests/test_other.py", "def test_use():\n    x.save()\n")];
        let defs = [("app/store.py", "save", 1, 2), ("tests/test_other.py", "test_use", 1, 2)];
        let links = json!([{"source": "tests/test_other.py", "target": "app/store.py#save#1", "relation": "calls", "confidence": "AMBIGUOUS", "source_location": "L2"}]);
        let fix = Fix::graphed("served-loosetest", &src, &defs, &[], &[], json!({"server_build": true, "links": links}));
        let note = "note: tests in 1 file call a name defined here without importing or mentioning it: check tests/test_other.py.";
        let impact = fix.text("impact", json!({"files": ["app/store.py"]}));
        assert!(impact.contains("tests 0") && impact.contains(note) && !impact.contains("no use or test"), "{impact}");
        let file = fix.text("file", json!({"path": "app/store.py"}));
        assert!(file.contains("tests 0") && file.contains(note), "{file}");
    }

    /// 다시 내보내기만 하는 파일도 '고치면 깨지는 것' 이다 — 'uses' 와 갈라 're-exports' 로 적고 그 파일을 쓰는 쪽까지 따라간다
    #[test]
    fn served_impact_lists_reexporting_files_apart() {
        let src = [("lib/core.ts", "export const a = 1;\n"), ("lib/index.ts", "export * from './core';\n"), ("app/page.ts", "import * as lib from '../lib';\n"), ("app/direct.ts", "import { a } from '../lib';\n")];
        let use_links = json!([
            {"source": "lib/index.ts", "target": "lib/core.ts", "confidence": "EXTRACTED", "relation": "re_exports"},
            {"source": "app/direct.ts", "target": "lib/core.ts", "confidence": "EXTRACTED"},
            {"source": "app/page.ts", "target": "lib/index.ts", "confidence": "EXTRACTED"},
        ]);
        let fix = Fix::graphed("served-reexport", &src, &[], &[], &[], json!({"server_build": true, "use_links": use_links}));
        let got = fix.ask("impact", json!({"files": ["lib/core.ts"]}));
        assert!(got.text.contains("\nlevel1 app/direct.ts uses lib/core.ts\nlevel1 lib/index.ts re-exports lib/core.ts\nlevel2 app/page.ts uses lib/index.ts"), "{}", got.text);
        assert_eq!((&got.data["items"][0]["reexport"], &got.data["items"][1]["reexport"]), (&json!(null), &json!(true)));
        let file = fix.text("file", json!({"path": "lib/core.ts"}));
        assert!(file.contains("used by 2") && file.contains("lib/index.ts"), "{file}");
    }

    /// 읽개 · 타입 엔진의 구멍은 ASCII 영어로 그 언어의 답에 싣는다 — "1 other reading notes" 뒤에 숨기지 않고, exact 라고 하지 않는다
    #[test]
    fn served_answers_say_which_calls_were_not_read() {
        const PY: &str = "Python: the ty type checker is not installed, so 19 calls like obj.m() are unresolved; use search.";
        let src = [("app/store.py", "def save():\n    pass\n\ndef lost():\n    pass\n"), ("app/user.py", "def use_it():\n    save()\n"), ("web/a.ts", "export function t() {}\n")];
        let defs = [("app/store.py", "save", 1, 2), ("app/store.py", "lost", 4, 5), ("app/user.py", "use_it", 1, 2), ("web/a.ts", "t", 1, 1)];
        let extra = json!({"server_build": true, "read_by": {"py": "exact", "ts": "exact"}, "read_gaps": [format!("gap py: {PY}"), "gap go: Go calls across go.mod modules are not read: search for callers."]});
        let fix = Fix::graphed("served-gapnotes", &src, &defs, &[("app/user.py", ("app/store.py", "save", 1), 2)], &[], extra);
        let note = format!("\nnote: {PY}");
        for (tool, args) in [
            ("refs", json!({"symbol": "lost"})),
            ("refs", json!({"symbol": "save"})),
            ("find", json!({"query": "lost"})),
            ("find", json!({"query": "store", "kind": "file"})),
            ("file", json!({"path": "app/store.py"})),
            ("impact", json!({"files": ["app/store.py"]})),
            ("trace", json!({"from": "lost", "to": "save"})),
            ("overview", json!({})),
            ("overview", json!({"node": "app"})),
        ] {
            let got = fix.text(tool, args.clone());
            assert!(got.contains(&note), "{tool} {args}\n{got}");
            assert_eq!(got.matches(PY).count(), 1, "{got}");
        }
        assert!(fix.text("overview", json!({})).contains("py 2 partial, ts/js 1 exact"), "{}", fix.text("overview", json!({})));
        // 다른 언어의 답에는 안 붙는다
        for (tool, args) in [("refs", json!({"symbol": "t"})), ("file", json!({"path": "web/a.ts"}))] {
            let got = fix.text(tool, args);
            assert!(!got.contains("Python:") && !got.contains("go.mod"), "{got}");
        }
    }

    #[test]
    fn served_impact_says_what_it_did_not_read() {
        let fix = served("served-lonely");
        let got = fix.text("impact", json!({"files": ["app/lonely.cs"]}));
        assert!(got.contains("no use or test of these files was found in the map."), "{got}");
        assert!(got.contains("note: no certain user was found. Uses of types, constants and fields can be missed in .cs files: check with search before you delete or change them."), "{got}");
        // 확실한 사용자가 있으면 말을 더하지 않는다
        assert!(!fix.text("impact", json!({"files": ["app/store.py"]})).contains("no certain user"));
    }

    /// 불러오는 것을 다 따라가지 못한 언어의 답은 "안 쓰임" 을 단정하지 않는다. 다른 언어의 답은 그대로다
    #[test]
    fn served_impact_does_not_call_a_file_unused_past_unfollowed_loads() {
        let src = [("web/page.ts", "export function page() {}\n"), ("app/lonely.py", "def lonely():\n    pass\n")];
        let defs = [("web/page.ts", "page", 1, 1), ("app/lonely.py", "lonely", 1, 2)];
        let gap = format!("gap ts: TS: {}, so 'used by 0' can be wrong. Use search.", crate::build::BLIND_LOADS);
        let extra = json!({"server_build": true, "read_by": {"py": "exact", "ts": "exact"}, "read_gaps": [gap]});
        let fix = Fix::graphed("served-blind", &src, &defs, &[], &[], extra);
        let got = fix.text("impact", json!({"files": ["web/page.ts"]}));
        assert!(got.contains("no use or test of these files was found in the map, but some loads could not be followed: they can still be used."), "{got}");
        assert!(!got.contains("found in the map."), "{got}");
        assert!(got.contains("\nnote: TS: some loads could not be followed"), "{got}");
        let file = fix.text("file", json!({"path": "web/page.ts"}));
        assert!(file.contains("used by 0") && file.contains("\nnote: TS: some loads could not be followed"), "{file}");
        let other = fix.text("impact", json!({"files": ["app/lonely.py"]}));
        assert!(other.contains("no use or test of these files was found in the map.") && !other.contains("loads"), "{other}");
    }

    #[test]
    fn served_impact_lists_the_go_test_file_of_the_same_name() {
        let src = [("p/a.go", "package p\n\nfunc A() {}\n"), ("p/a_test.go", "package p\n\nfunc TestA() { A() }\n")];
        let graph = |read: Value| json!({"server_build": true, "read_by": read});
        let fix = Fix::graphed("served-gotest", &src, &[("p/a.go", "A", 3, 3)], &[], &[], graph(json!({"go": "exact"})));
        let got = fix.text("impact", json!({"files": ["p/a.go"]}));
        assert!(got.contains("test p/a_test.go - same name as p/a.go (calls inside _test.go are not read)"), "{got}");
        assert!(got.contains("note: Go _test.go files are not read for calls: search them for callers."), "{got}");
        let grammar = Fix::graphed("served-gotest-grammar", &src, &[("p/a.go", "A", 3, 3)], &[], &[], graph(json!({})));
        assert!(!grammar.text("impact", json!({"files": ["p/a.go"]})).contains("same name as"));
    }

    #[test]
    fn served_overview_counts_certain_users_only() {
        let fix = served("served-overview");
        let got = fix.text("overview", json!({"node": "app"}));
        assert!(got.contains("app/store.py (used by 1 file +2 ?, 2 functions)"), "{got}");
        assert!(got.contains("note: 'used by' counts certain imports and calls; '+N ?' are guesses, and uses of types and fields can be missed."), "{got}");
        let top = fix.text("overview", json!({}));
        assert!(top.contains("most called function: app/store.py:1 save (1 caller)"), "후보로만 부른 곳은 세지 않는다 {top}");
        assert!(top.contains("most used file: app/store.py (used by 1 file)"), "{top}");
        // 부르는 곳 목록에는 후보도 '?' 로 남는다
        let refs = fix.text("refs", json!({"symbol": "save"}));
        assert!(refs.contains("app/user.py:2 use_it [s/all] !\napp/cand.py:2 pick [s/all] ?"), "{refs}");
    }

    #[test]
    fn served_file_lists_guesses_apart() {
        let fix = served("served-file");
        let got = fix.text("file", json!({"path": "app/store.py"}));
        assert!(got.contains("\nused by: app/user.py\n") && got.contains("\nmaybe used by: app/cand.py, app/maybe.py ?"), "{got}");
        let got = fix.text("file", json!({"path": "app/maybe.py"}));
        assert!(got.contains("\nmaybe uses: app/store.py ?"), "{got}");
    }

    #[test]
    fn served_callees_and_trace_admit_gaps() {
        let fix = served("served-gaps");
        let got = fix.text("refs", json!({"symbol": "use_it", "direction": "callees"}));
        assert!(got.contains("note: calls through interfaces, fields or values of unknown type may be missing; read the function body."), "{got}");
        let got = fix.text("trace", json!({"from": "save", "to": "load"}));
        assert!(got.contains("A name defined twice in one file or passed as a value can also hide a call; check with search {\"pattern\":\"load\"}."), "{got}");
        // 훅은 확실한 것만
        let read = hook(&fix.idx, &fix.src, "read", fix.src.join("app/store.py").to_str().unwrap());
        assert!(read.contains("app/user.py") && !read.contains("maybe.py") && !read.contains("cand.py"), "{read}");
    }

    #[test]
    fn impact_reads_changes_from_git() {
        use crate::gate::testkit::git_ok;
        let fix = Fix::standard("impact-git");
        // git 저장소가 아니면 files 를 달라고 한다
        let got = fix.ask("impact", json!({}));
        assert_eq!(got.text, "error invalid_argument: since must be a git revision of this repository; got \"HEAD\". Without git, pass files=[...].");
        git_ok(&fix.src, &["init", "-q"]);
        git_ok(&fix.src, &["add", "app", "tests"]);
        git_ok(&fix.src, &["commit", "-qm", "c"]);
        let none = format!("impact fix@abc12345 fresh | 0 changed: level1 0, level2 0, tests 0\nno uncommitted changes. Pass files=[...] or since=<rev>.\n{NOTE}");
        assert_eq!(fix.text("impact", json!({})), none);
        assert_eq!(fix.text("impact", json!({"files": []})), none);
        std::fs::write(fix.src.join("app/store.py"), "def save(x):\n    return x\n").unwrap();
        let changed = "impact fix@abc12345 fresh | 1 changed: level1 1, level2 0, tests 1\nlevel1 app/main.py uses app/store.py\ntest tests/test_store.py - covers app/store.py\nchanged: app/store.py";
        assert_eq!(fix.text("impact", json!({})), changed);
        assert_eq!(fix.text("impact", json!({"since": "HEAD"})), changed);
        // files 와 since 를 함께 주면 합친다(겹치면 한 번)
        assert!(fix.text("impact", json!({"files": ["app/store.py", "app/main.py"], "since": "HEAD"})).starts_with("impact fix@abc12345 fresh | 2 changed:"));
        for since in ["nope", "--output=x", "-p"] {
            let got = fix.ask("impact", json!({"since": since}));
            assert!(got.is_error && got.text.starts_with("error invalid_argument: since must be a git revision"), "{}", got.text);
        }
        assert!(!fix.src.join("x").exists(), "git 옵션으로 읽히지 않는다");
        let outside = fix.ask("impact", json!({"files": ["../x.py"]}));
        assert!(outside.text.starts_with("error path_outside_project: '../x.py' is outside "), "{}", outside.text);
        let full = format!("{}/app/store.py", fix.src.display());
        assert_eq!(fix.text("impact", json!({"files": [full]})), fix.text("impact", json!({"files": ["./app/store.py"]})));
        let ascii = fix.ask("impact", json!({}));
        assert!(ascii.text.is_ascii() && ascii.data.to_string().is_ascii(), "{}", ascii.text);
    }

    #[test]
    fn answer_trace_matches() {
        let fix = Fix::standard("trace");
        let got = fix.ask("trace", json!({"from": "run", "to": "save"}));
        assert_eq!(got.text, "trace fix@abc12345 fresh | run -> save: 1 path, 1 hop\napp/main.py:1 run -> app/store.py:1 save (call at app/main.py:3) !");
        assert_eq!(got.data["items"], json!([{"path": "app/main.py", "line": 1, "name": "run", "owner": null, "at": "s/all", "grade": "certain", "evidence": "app/main.py:3",
                                              "hops": [{"name": "save", "path": "app/store.py", "line": 1, "call_at": "app/main.py:3", "grade": "certain"}]}]));
        assert_eq!(fix.text("trace", json!({"from": "run", "to": "load"})), "trace fix@abc12345 fresh | run -> load: 1 path, 1 hop\napp/main.py:1 run -> app/main.py:5 load (call at app/main.py:2) ?");
        assert_eq!(fix.text("trace", json!({"from": "save", "to": "save"})), "trace fix@abc12345 fresh | save -> save: 1 path, 0 hops\napp/store.py:1 save");
        let none = format!("trace fix@abc12345 fresh | save -> run: 0 paths\nno chain of direct calls within 8 hops. Calls through interfaces, function values or subprocesses are not followed; HTTP only through routes written as literal paths.\n{NOTE}");
        assert_eq!(fix.text("trace", json!({"from": "save", "to": "run"})), none);
        let deep = layered("trace-deep");
        assert_eq!(deep.text("trace", json!({"from": "c", "to": "a"})), "trace fix@abc12345 fresh | c -> a: 1 path, 2 hops\napp/c.py:1 c -> app/b.py:1 b (call at app/c.py:2) ! -> app/a.py:1 a (call at app/b.py:2) !");
        assert!(deep.text("trace", json!({"from": "c", "to": "a", "max_depth": 1})).contains("within 1 hops"));
        let two = Fix::new("trace-two", &[("app/a.py", "def save():\n    pass\n"), ("app/b.py", "def save():\n    pass\n")], &[("app/a.py", "save", 1, 2), ("app/b.py", "save", 1, 2)], &[], &[]);
        let got = two.text("trace", json!({"from": "app/a.py:1", "to": "save"}));
        assert!(got.starts_with("error ambiguous_symbol: 'save' has 2 definitions; retry with to=<file:line>:"), "{got}");
    }

    /// 길 하나를 여는 서버 파일과 그것을 부르는 화면 파일
    fn web(name: &str) -> Fix {
        let api = "from fastapi import FastAPI\napp = FastAPI()\n\n@app.get(\"/items/{item_id}\")\ndef get_item(item_id):\n    pass\n";
        let client = "export function load() {\n  fetch('/items/5')\n}\n";
        Fix::new(name, &[("app/api.py", api), ("web/client.ts", client)], &[("app/api.py", "get_item", 5, 6), ("web/client.ts", "load", 1, 3)], &[], &[])
    }

    #[test]
    fn answer_routes_matches() {
        let fix = web("routes");
        let shown = "routes fix@abc12345 fresh | 'items': 1 route\nGET /items/{item_id} -> app/api.py:5 get_item [s/all] !\n  called from web/client.ts:2 load ?";
        assert_eq!(fix.text("routes", json!({"query": "items"})), shown);
        assert_eq!(fix.text("routes", json!({})).lines().next().unwrap(), "routes fix@abc12345 fresh | 1 route");
        let got = fix.ask("routes", json!({"query": "items"}));
        assert_eq!(got.data["items"], json!([{"path": "app/api.py", "line": 5, "name": "get_item", "owner": null, "at": "s/all", "grade": "certain", "evidence": "app/api.py:4",
                                              "method": "GET", "route": "/items/{item_id}", "callers": [{"path": "web/client.ts", "line": 2, "name": "load", "grade": "inferred"}]}]));
        let none = format!("routes fix@abc12345 fresh | 'zzz': 0 routes\nno HTTP route found. Only Flask, FastAPI, Express, Koa, Nest, Spring and Go declarations with literal paths are read; try search {{\"pattern\":\"zzz\"}}.\n{NOTE}");
        assert_eq!(fix.text("routes", json!({"query": "zzz"})), none);
        // 앞 길을 모르는 선언은 `...` 로 적고 까닭을 단다
        let api = "from fastapi import APIRouter\nrouter = APIRouter()\n\n@router.get(\"/x\")\ndef x():\n    pass\n";
        let open = Fix::new("routes-open", &[("app/r.py", api)], &[("app/r.py", "x", 5, 6)], &[], &[]);
        assert_eq!(open.text("routes", json!({})), "routes fix@abc12345 fresh | 1 route\nGET .../x -> app/r.py:5 x [s/all] !\nnote: a path starting with ... may have a prefix added where its router or app is mounted");
    }

    #[test]
    fn trace_crosses_an_http_call() {
        let fix = web("trace-http");
        let got = fix.ask("trace", json!({"from": "load", "to": "get_item"}));
        assert_eq!(got.text, "trace fix@abc12345 fresh | load -> get_item: 1 path, 1 hop\nweb/client.ts:1 load -> app/api.py:5 get_item (call at web/client.ts:2) ? via http");
        assert_eq!(got.data["items"][0]["grade"], "inferred");
    }

    /// 밖으로 쓰는 파일이 윗선보다 많으면 모두 몇 개인지 먼저 말한다 — 말없이 자르면 읽는 쪽이 다 본 것으로 안다
    #[test]
    fn overview_of_a_folder_says_how_many_outside_files_it_uses() {
        let ask = |name: &str, count: usize, args: Value| {
            let libs: Vec<(String, String)> = (0..count).map(|n| (format!("lib/m{n:02}.py"), format!("f{n:02}"))).collect();
            let bodies: Vec<String> = libs.iter().map(|(_, f)| format!("def {f}():\n    pass\n")).collect();
            let main = format!("def run():\n{}", libs.iter().map(|(_, f)| format!("    {f}()\n")).collect::<String>());
            let mut sources: Vec<(&str, &str)> = libs.iter().zip(&bodies).map(|((file, _), body)| (file.as_str(), body.as_str())).collect();
            sources.push(("app/main.py", &main));
            let mut defs: Vec<Def> = libs.iter().map(|(file, f)| (file.as_str(), f.as_str(), 1, 2)).collect();
            defs.push(("app/main.py", "run", 1, count as u32 + 1));
            let calls: Vec<Call> = libs.iter().zip(2..).map(|((file, f), at)| ("app/main.py", (file.as_str(), f.as_str(), 1), at)).collect();
            Fix::new(name, &sources, &defs, &calls, &[]).text("overview", args)
        };
        let listed = |text: &str| text.matches("\nuses outside: lib/").count();
        let all = ask("overview-outside-all", OUTSIDE, json!({"node": "app"}));
        assert_eq!((listed(&all), all.contains("files outside")), (OUTSIDE, false), "{all}");
        let cut = ask("overview-outside-cut", OUTSIDE + 3, json!({"node": "app"}));
        assert_eq!(listed(&cut), OUTSIDE, "{cut}");
        assert!(cut.contains(&format!("\nuses {} files outside, {OUTSIDE} listed; detail=full lists more\nuses outside: lib/", OUTSIDE + 3)), "{cut}");
        let full = ask("overview-outside-full", OUTSIDE + 3, json!({"node": "app", "detail": "full"}));
        assert_eq!(listed(&full), OUTSIDE + 3, "{full}");
        assert!(full.contains(&format!("\nuses {} files outside\nuses outside: lib/", OUTSIDE + 3)), "{full}");
    }

    #[test]
    fn answer_overview_matches() {
        let fix = Fix::standard("overview");
        let got = fix.ask("overview", json!({}));
        assert_eq!(got.text, format!("overview fix@abc12345 fresh | files 3 (py 3 exact), layers 1, groups 1\nlayer s (entry): s/all 3 files\nmost used file: app/store.py (used by 1 file)\nmost called function: app/store.py:1 save (1 caller)\nmost called function: app/main.py:5 load (1 caller, 0 certain)\n{NOTE}"));
        assert_eq!(got.data["languages"], json!([{"lang": "py", "files": 3, "read": "exact"}]));
        // 이름 짐작으로 이은 부름은 순위에서 뒤로 — 같은 이름이 흔하면 엉뚱한 함수가 맨 위에 온다
        assert_eq!((&got.data["top_functions"][0]["certain"], &got.data["top_functions"][1]["certain"]), (&json!(1), &json!(0)));
        assert_eq!(fix.text("overview", json!({"node": "app"})), format!("overview fix@abc12345 fresh | app: files 2, folders 0\napp/store.py (used by 1 file, 1 function)\napp/main.py (used by 0 files, 2 functions)\n{NOTE}"));
        assert_eq!(fix.text("overview", json!({"node": "tests/"})), format!("overview fix@abc12345 fresh | tests: files 1, folders 0\ntests/test_store.py (used by 0 files, 1 function)\nuses outside: app/store.py (1 file here)\n{NOTE}"));
        assert_eq!(fix.text("overview", json!({"node": "."})), format!("overview fix@abc12345 fresh | .: files 0, folders 2\nfolders: app/, tests/\n{NOTE}"));
        for circle in ["s/all", "flow:s:all"] {
            assert_eq!(fix.text("overview", json!({"node": circle})).lines().next().unwrap(), "overview fix@abc12345 fresh | s/all: files 3, folders 0", "{circle}");
        }
        assert_eq!(fix.text("overview", json!({"node": "x"})), "error unknown_node: 'x'. Call overview without node to list folders.");
        let mixed = Fix::new("overview-mixed", &[("app/a.py", "def a():\n    pass\n"), ("web/b.ts", "function b() {}\n"), ("web/c.js", "function c() {}\n")], &[("app/a.py", "a", 1, 2)], &[], &[]);
        assert!(mixed.text("overview", json!({"detail": "full"})).starts_with("overview fix@abc12345 fresh | files 3 (ts/js 2 grammar, py 1 exact), layers 1, groups 1\n"));
    }

    #[test]
    fn answer_search_matches() {
        let mut fix = Fix::standard("search");
        let got = fix.ask("search", json!({"pattern": "save("}));
        assert_eq!(got.text, "search fix@abc12345 fresh | 'save(': 4 hits\napp/main.py:3 [s/all] [in run] save(1)\napp/store.py:1 [s/all] [in save] def save(x):\ntests/test_store.py:1 [s/all] [in test_save] def test_save():\ntests/test_store.py:2 [s/all] [in test_save] save(2)");
        assert_eq!(got.data["items"][0], json!({"path": "app/main.py", "line": 3, "name": "run", "owner": null, "at": "s/all", "grade": null, "evidence": "app/main.py:3", "text": "save(1)"}));
        assert_eq!(fix.text("search", json!({"pattern": r"^def \w+\(x\)", "literal": false})), "search fix@abc12345 fresh | '^def \\w+\\(x\\)': 1 hit\napp/store.py:1 [s/all] [in save] def save(x):");
        assert_eq!(fix.text("search", json!({"pattern": "save(", "path_glob": "tests/*"})).lines().count(), 3);
        assert_eq!(fix.text("search", json!({"pattern": "save(", "offset": 1, "limit": 2})).lines().skip(3).collect::<Vec<_>>(), ["... 1 more (offset=3)", "next: search {\"pattern\":\"save(\",\"offset\":3,\"limit\":2}"]);
        assert_eq!(fix.text("search", json!({"pattern": "zzz"})), format!("search fix@abc12345 fresh | 'zzz': 0 hits\nno match for 'zzz' in 3 files.\n{NOTE}"));
        assert!(fix.text("search", json!({"pattern": "(", "literal": false})).starts_with("error invalid_argument: pattern must be a valid regular expression"));
        // 지도가 아직 없어도 답한다
        fix.status = Status::Building { state: "building", elapsed_s: 3 };
        let got = fix.ask("search", json!({"pattern": "save(1"}));
        assert!(!got.is_error);
        assert_eq!(got.text, "search fix@abc12345 building | 'save(1': 1 hit\napp/main.py:3 save(1)\nnote: the map is still building: hits have no function names yet");
    }

    #[test]
    fn answer_file_matches() {
        let fix = Fix::standard("file");
        let got = fix.ask("file", json!({"path": "app/store.py"}));
        assert_eq!(got.text, "file fix@abc12345 fresh | app/store.py [s/all] functions 1, used by 1, uses 0, tests 1\napp/store.py:1 save callers=1 tests=1\nused by: app/main.py\ntests: tests/test_store.py");
        assert_eq!((&got.data["used_by"], &got.data["uses"], &got.data["tests"]), (&json!(["app/main.py"]), &json!([]), &json!(["tests/test_store.py"])));
        assert_eq!(fix.text("file", json!({"path": "app/main.py"})), "file fix@abc12345 fresh | app/main.py [s/all] functions 2, used by 0, uses 1, tests 0\napp/main.py:1 run callers=0 tests=0\napp/main.py:5 load callers=1 tests=0\nuses: app/store.py");
        assert_eq!(fix.text("file", json!({"path": "tests/test_store.py"})), "file fix@abc12345 fresh | tests/test_store.py [s/all] functions 1, used by 0, uses 1, tests 0\ntests/test_store.py:1 test_save callers=0 tests=0\nuses: app/store.py", "시험 파일은 시험 함수를 보인다");
        assert_eq!(fix.text("file", json!({"path": "app/x.py"})), format!("file fix@abc12345 fresh | app/x.py is not in the map (not code, over a limit, or new). Use search.\n{NOTE}"));
        assert_eq!(fix.text("file", json!({"path": format!("{}/app/store.py", fix.src.display())})), got.text);
    }

    /// 지도에는 있지만 읽지 않은 파일(문서 · 설정)은 "0" 이나 "읽음" 이라 하지 않고 안 읽었다고 말한다.
    /// 그 파일로 가는 선은 일부만 잇는다 — 이은 선이 없으면 "안 쓰임" 이 아니라 모름, 이은 것은 그대로 센다.
    #[test]
    fn answers_say_a_listed_file_was_not_read() {
        let src = [("app/conf.toml", "a = 1\n"), ("app/main.py", "def run():\n    pass\n"), ("app/notes.md", "x\n"), ("app/used.toml", "b = 1\n")];
        let mut nodes = crate::refgraph::file_nodes(&["app/main.py".to_string()]);
        nodes.extend(crate::refgraph::unread_nodes(&["app/conf.toml", "app/notes.md", "app/used.toml"].map(String::from)));
        nodes.push(json!({"id": "app/main.py#run#1", "label": "run()", "source_file": "app/main.py", "file_type": "code", "source_location": "L1", "_end": 2}));
        let links = json!([{"source": "app/main.py", "target": "app/used.toml", "relation": "imports_from", "confidence": "EXTRACTED", "source_location": "L1"}]);
        let extra = json!({"server_build": true, "nodes": nodes, "links": links, "index_notes": ["listed without reading: 3 files (.toml 2, .md 1)"]});
        let fix = Fix::graphed("unread", &src, &[], &[], &[], extra);
        let got = fix.text("overview", json!({}));
        assert!(got.contains("files 4 (py 1 exact; 3 listed, not read), ") && got.contains("note: listed without reading: 3 files (.toml 2, .md 1)"), "{got}");
        let got = fix.text("overview", json!({"node": "app"}));
        assert!(got.contains("app/conf.toml (used by unknown, not read)") && got.contains("app/main.py (used by 0 files, 1 function)"), "{got}");
        assert!(got.contains("app/used.toml (used by 1 file, not read)"), "{got}");
        // 안 읽었다는 알림 — "경로를 적은 가져오기는 보인다" 고 약속하지 않는다
        const WHY: &str = "only some references that spell its path are linked, so it can have users not shown here. Search for its name.";
        let got = fix.text("file", json!({"path": "app/conf.toml"}));
        assert!(got.contains("app/conf.toml [s/all] listed by name only (not read), used by unknown\n") && got.contains(&format!("note: this file was not read: {WHY}")), "{got}");
        let got = fix.text("file", json!({"path": "app/used.toml"}));
        assert!(got.contains("listed by name only (not read), used by 1\nused by: app/main.py\n") && got.contains(&format!("note: this file was not read: {WHY}")), "{got}");
        let got = fix.text("find", json!({"query": "app", "kind": "file"}));
        let lines: Vec<&str> = got.lines().skip(1).take(4).collect();
        assert_eq!(lines, ["app/main.py [s/all] file used_by=0 tests=0", "app/conf.toml [s/all] file used_by=unknown (not read)", "app/notes.md [s/all] file used_by=unknown (not read)", "app/used.toml [s/all] file used_by=1 (not read)"], "{got}");
        let got = fix.text("impact", json!({"files": ["app/conf.toml"]}));
        assert!(got.contains("| 1 changed: users unknown (not read)\n") && !got.contains("no use") && !got.contains("level1 0"), "{got}");
        assert!(got.contains(&format!("note: not read: app/conf.toml - {WHY}")) && !got.contains(".toml files"), "{got}");
        // 읽은 파일과 섞어 물어도 안 읽은 것까지 "쓰는 곳 없음" 이라 하지 않는다
        let got = fix.text("impact", json!({"files": ["app/conf.toml", "app/main.py"]}));
        assert!(got.contains("| 2 changed: level1 0, level2 0, tests 0") && !got.contains("no use or test of these files"), "{got}");
        assert!(got.contains("no use or test of the files that were read was found in the map.") && got.contains("note: not read: app/conf.toml - "), "{got}");
        let got = fix.text("impact", json!({"files": ["app/used.toml"]}));
        assert!(got.contains("level1 1") && got.contains("\nlevel1 app/main.py uses app/used.toml\n"), "{got}");
    }

    /// 화면 조각 — 파일 하나가 정의 하나인 언어(Astro · Vue · Svelte). 부름이 파일 자체에 닿고, 부르는 쪽도 파일의 맨 위 글이다
    fn components(name: &str) -> Fix {
        let src = [
            ("ui/Icon.astro", "---\n---\n<svg/>\n"),
            ("ui/showcase-card.astro", "---\nimport Icon from './Icon.astro';\n---\n<Icon/>\n"),
            ("ui/tabs/index.vue", "<template/>\n"),
            ("ui/Box.svelte", "<div/>\n"),
            ("lib/box.ts", "export class Box {}\nexport function icon() {}\n"),
            ("lib/size.ts", "export function iconSize() {}\n"),
            ("pages/home.astro", "---\nfunction load() {}\n---\n<Card/>\n<Icon/>\n"),
            ("ui/Lone.astro", "<p/>\n"),
            ("tests/icon.test.ts", "function test_icon() {}\nfunction Tabs() {}\n"),
        ];
        let defs = [("tests/icon.test.ts", "Tabs", 2, 2), ("lib/box.ts", "Box", 1, 1), ("lib/box.ts", "icon", 2, 2), ("lib/size.ts", "iconSize", 1, 1), ("pages/home.astro", "load", 2, 2), ("tests/icon.test.ts", "test_icon", 1, 1)];
        let link = |from: &str, to: &str, line: u32| json!({"source": from, "target": to, "relation": "calls", "confidence": "EXTRACTED", "source_location": format!("L{line}")});
        let links = json!([
            link("ui/showcase-card.astro", "ui/Icon.astro", 4),
            link("pages/home.astro", "ui/showcase-card.astro", 4),
            link("pages/home.astro", "ui/Icon.astro", 5),
            link("pages/home.astro", "ui/tabs/index.vue", 6),
            link("pages/home.astro", "ui/Box.svelte", 7),
            link("tests/icon.test.ts", "ui/Icon.astro", 1),
        ]);
        Fix::graphed(name, &src, &defs, &[], &[], json!({"server_build": true, "links": links}))
    }

    /// 부름이 닿는 파일 · 이름은 알지만 정의 줄은 모르는 이름 — 없는 이름이라 하지 않고 부르는 곳을 답한다
    #[test]
    fn callers_of_a_name_without_a_definition_line_are_told() {
        let src = [("lib/toml.f90", "use tomlf, only : get_value\n"), ("lib/json.f90", "use jsonf, only : get_value\n"), ("app/a.f90", "call get_value()\n"), ("app/b.f90", "call get_value()\ncall set_value()\n")];
        let defs = [("lib/toml.f90", "get_value", 0, 0), ("lib/toml.f90", "set_value", 0, 0), ("lib/json.f90", "get_value", 0, 0), ("app/a.f90", "one", 1, 1), ("app/b.f90", "two", 1, 2)];
        let calls = [("app/a.f90", ("lib/toml.f90", "get_value", 0), 1), ("app/b.f90", ("lib/json.f90", "get_value", 0), 1), ("app/b.f90", ("lib/toml.f90", "set_value", 0), 2)];
        let fix = Fix::graphed("stray", &src, &defs, &calls, &[], json!({"server_build": true}));
        let got = fix.text("refs", json!({"symbol": "set_value"}));
        assert!(got.starts_with("refs fix@abc12345 fresh | callers of set_value (lib/toml.f90): 1, tests: 0\napp/b.f90:2 two [s/all] !\n"), "{got}");
        assert!(got.contains("note: the calls lead to 'set_value' in lib/toml.f90, but the map found no line there that defines it (re-exported from elsewhere, or made by a macro or generator)."), "{got}");
        assert_eq!(fix.text("refs", json!({"symbol": "get_value"})), "error ambiguous_symbol: 'get_value' has 2 definitions; retry with symbol=<file:name>:\nlib/json.f90 get_value [s/all]\nlib/toml.f90 get_value [s/all]");
        for q in ["toml.get_value", "lib/toml.f90:get_value"] {
            assert!(fix.text("refs", json!({"symbol": q})).contains("callers of get_value (lib/toml.f90): 1, tests: 0\napp/a.f90:1 one"), "{q}");
        }
        assert!(fix.text("refs", json!({"symbol": "app/b.f90:two", "direction": "callees"})).contains("callees of two (app/b.f90:1): 2"));
        // 같은 이름의 정의가 다른 파일에 있으면 그 정의로 답하되, 정의 줄 없이 닿은 부름이 따로 있다고 알린다
        let defs = [("impl/err.cc", "last_error", 1, 1), ("api/dpi.svh", "last_error", 0, 0), ("tb/top.sv", "top", 1, 1)];
        let src = [("impl/err.cc", "int last_error() { return 0; }\n"), ("api/dpi.svh", "import \"DPI-C\" function int last_error();\n"), ("tb/top.sv", "initial last_error();\n")];
        let split = Fix::graphed("stray-beside", &src, &defs, &[("tb/top.sv", ("api/dpi.svh", "last_error", 0), 1)], &[], json!({"server_build": true}));
        let got = split.text("refs", json!({"symbol": "last_error"}));
        assert!(got.contains("callers of last_error (impl/err.cc:1): 0") && got.contains("note: 'last_error' also names api/dpi.svh last_error [s/all] function callers=1 tests=0. Not part of this answer: retry with symbol=<file:name>."), "{got}");
        assert!(split.text("refs", json!({"symbol": "api/dpi.svh:last_error"})).contains("callers of last_error (api/dpi.svh): 1, tests: 0\ntb/top.sv:1 top [s/all] !"));
        assert!(fix.text("find", json!({"query": "set_value"})).contains("'set_value': 1\nlib/toml.f90 set_value [s/all] function callers=1 tests=0"));
        // 선언한 줄을 아는 이름(함수를 가리키는 매크로) — find 가 알려 준 그 줄로 물어도 같은 답
        let mut nodes = crate::refgraph::file_nodes(&["app/a.c".into(), "lib/gl.h".into()]);
        nodes.push(json!({"id": "app/a.c#draw#1", "label": "draw()", "source_file": "app/a.c", "file_type": "code", "source_location": "L1", "_callable": true, "_end": 1}));
        nodes.push(json!({"id": "lib/gl.h#glBind", "label": "glBind()", "source_file": "lib/gl.h", "file_type": "code"}));
        nodes.push(json!({"id": "lib/gl.h#glBind#2", "label": "glBind", "source_file": "lib/gl.h", "file_type": "code", "source_location": "L2", "_origin": "defs", "_listed": "value"}));
        let fix = Fix::graphed("stray-line", &[("app/a.c", "void draw() { glBind(); }\n"), ("lib/gl.h", "\n#define glBind table.Bind\n")], &[], &[("app/a.c", ("lib/gl.h", "glBind", 0), 1)], &[], json!({"server_build": true, "nodes": nodes}));
        for q in ["glBind", "lib/gl.h:2"] {
            let got = fix.text("refs", json!({"symbol": q}));
            assert!(got.contains("callers of glBind (lib/gl.h): 1, tests: 0\napp/a.c:1 draw [s/all] !\n") && got.contains("declared at line 2"), "{q}: {got}");
        }
    }

    #[test]
    fn a_component_file_is_a_definition() {
        let fix = components("parts");
        let first = |tool: &str, args: Value| fix.text(tool, args).lines().take(3).collect::<Vec<_>>().join("\n");
        // 이름 · 파일 이름 · 경로 어느 쪽으로 물어도 같은 답. 대소문자만 다른 함수 `icon` 은 알림에
        let want = "refs fix@abc12345 fresh | callers of Icon.astro (ui/Icon.astro): 2, tests: 1\npages/home.astro:5 home.astro [s/all] !\nui/showcase-card.astro:4 showcase-card.astro [s/all] !";
        for q in ["Icon", "Icon.astro", "ui/Icon.astro"] {
            assert_eq!(first("refs", json!({"symbol": q})), want, "{q}");
        }
        assert!(fix.text("refs", json!({"symbol": "Icon"})).contains("note: 'Icon' also names lib/box.ts:2 icon [s/all] function callers=0 tests=0. Not part of this answer: retry with symbol=<file:line>."));
        assert!(fix.text("refs", json!({"symbol": "Icon", "direction": "tests"})).contains("tests of Icon.astro (ui/Icon.astro): 1\ntests/icon.test.ts:1 "));
        // 함수 하나로 하던 답은 그대로, 조각은 알림에
        let low = fix.text("refs", json!({"symbol": "icon"}));
        assert!(low.contains("callers of icon (lib/box.ts:2): 0") && !low.contains("Icon.astro ["), "{low}");
        let both = fix.text("refs", json!({"symbol": "Box"}));
        assert!(both.contains("callers of Box (lib/box.ts:1): 0") && both.contains("note: 'Box' also names ui/Box.svelte Box [s/all] component callers=1 tests=0. Not part of this answer: retry with symbol=<file>."), "{both}");
        // 쓰는 쪽의 이름(ShowcaseCard) · index 파일(폴더 이름)
        assert!(first("refs", json!({"symbol": "ShowcaseCard"})).contains("callers of showcase-card.astro (ui/showcase-card.astro): 1"));
        assert!(first("refs", json!({"symbol": "Lone"})).contains("callers of Lone.astro (ui/Lone.astro): 0, tests: 0"));
        assert!(first("refs", json!({"symbol": "Tabs"})).contains("callers of index.vue (ui/tabs/index.vue): 1"));
        let down = fix.text("refs", json!({"symbol": "home.astro", "direction": "callees"}));
        assert!(down.contains("callees of home.astro (pages/home.astro): 4") && down.contains("pages/home.astro:5 Icon.astro [s/all] ! def=ui/Icon.astro") && down.contains("note: only calls in the markup and top-level code; for the functions inside ask file {\"path\":\"pages/home.astro\"}."), "{down}");
        let path = fix.text("trace", json!({"from": "home.astro", "to": "Icon"}));
        assert!(path.contains("1 path, 1 hop\npages/home.astro home.astro -> ui/Icon.astro Icon.astro (call at pages/home.astro:5) !"), "{path}");
        // 화면 조각이 아닌 파일은 무엇을 물을지 알려 준다
        assert_eq!(fix.text("refs", json!({"symbol": "lib/size.ts"})), "error unknown_symbol: lib/size.ts is a file, not a function. Its functions and the files that use it: file {\"path\":\"lib/size.ts\"}.");
        // 찾기 — 이름이 같은 조각이 이름이 든 함수보다 먼저, 이름이 든 조각도 나온다. 파일로 두 번 내지 않는다
        assert_eq!(first("find", json!({"query": "Icon"})), "find fix@abc12345 fresh | 'Icon': 2\nui/Icon.astro Icon [s/all] component callers=2 tests=1\nlib/box.ts:2 icon [s/all] function callers=0 tests=0");
        assert_eq!(first("find", json!({"query": "Box"})), "find fix@abc12345 fresh | 'Box': 2\nlib/box.ts:1 Box [s/all] function callers=0 tests=0\nui/Box.svelte Box [s/all] component callers=1 tests=0");
        assert_eq!(first("find", json!({"query": "Showcase"})), "find fix@abc12345 fresh | 'Showcase': 1\nui/showcase-card.astro showcase-card [s/all] component callers=1 tests=0");
        // 훅
        assert_eq!(hint(&fix, "grep", "ShowcaseCard"), "code-lanes: showcase-card defined ui/showcase-card.astro | callers: pages/home.astro:4 home.astro");
        assert_eq!(hint(&fix, "read", &format!("{}/ui/Icon.astro", fix.src.display())), "code-lanes: ui/Icon.astro | called from: pages/home.astro, ui/showcase-card.astro");
        assert_eq!(hint(&fix, "read", &format!("{}/ui/Lone.astro", fix.src.display())), "");
    }

    fn hint(fix: &Fix, kind: &str, q: &str) -> String {
        hook(&fix.idx, &fix.src, kind, q)
    }

    #[test]
    fn hook_answers_each_kind() {
        let fix = Fix::standard("hook");
        for q in ["save", "save(", r"\bsave\b", r"\bsave\("] {
            assert_eq!(hint(&fix, "grep", q), "code-lanes: save defined app/store.py:1 | callers: app/main.py:3 run", "{q}");
        }
        let read = "code-lanes: app/store.py functions: save:1 | called from: app/main.py";
        assert_eq!(hint(&fix, "read", &format!("{}/app/store.py", fix.src.display())), read);
        for pattern in ["**/store.py", "app/store.py", "**/app/st*.py"] {
            assert_eq!(hint(&fix, "glob", pattern), read, "{pattern}");
        }
        assert_eq!(hint(&fix, "read", &format!("{}/app/main.py", fix.src.display())), "code-lanes: app/main.py functions: run:1, load:5");
        for (kind, q) in [("grep", "sav.*"), ("grep", "nope"), ("grep", "sav"), ("grep", "Save"), ("grep", ""), ("read", "/etc/passwd"), ("read", "app/store.py"), ("glob", "**/*.py"), ("glob", "**/nope.py"), ("bash", "save")] {
            assert_eq!(hint(&fix, kind, q), "", "{kind} {q}");
        }
        // Owner.name, 그리고 정의가 셋까지일 때만
        let same = "def go():\n    pass\n";
        let owned = "class Store:\n    def put(self):\n        pass\n";
        let fix = Fix::new("hook-names", &[("a.py", same), ("b.py", same), ("c.py", same), ("d.py", owned)],
                           &[("a.py", "go", 1, 2), ("b.py", "go", 1, 2), ("c.py", "go", 1, 2), ("d.py", "Store.put", 2, 3)], &[], &[]);
        assert_eq!(hint(&fix, "grep", "go"), "code-lanes: go defined a.py:1\ncode-lanes: go defined b.py:1\ncode-lanes: go defined c.py:1");
        for q in ["put", "Store.put", r"Store\.put("] {
            assert_eq!(hint(&fix, "grep", q), "code-lanes: Store.put defined d.py:2", "{q}");
        }
        assert_eq!(hint(&fix, "grep", "Other.put"), "");
        let fix = Fix::new("hook-common", &[("a.py", same), ("b.py", same), ("c.py", same), ("d.py", same)],
                           &[("a.py", "go", 1, 2), ("b.py", "go", 1, 2), ("c.py", "go", 1, 2), ("d.py", "go", 1, 2)], &[], &[]);
        assert_eq!(hint(&fix, "grep", "go"), "", "흔한 이름은 말하지 않는다");
    }

    #[test]
    fn hook_omits_guessed_lines() {
        let fix = Fix::standard("hook-guess");
        // run → load 는 짐작 선(같은 파일)이라 부르는 곳으로 적지 않는다
        assert_eq!(hint(&fix, "grep", "load"), "code-lanes: load defined app/main.py:5");
    }

    #[test]
    fn hook_text_fits_600_chars() {
        let dir = "a_rather_long_folder_name/".repeat(6);
        let fix = many("hook-long", &dir, 40);
        let got = hint(&fix, "grep", "target");
        assert!(got.chars().count() <= 600, "{got}");
        assert!(got.starts_with(&format!("code-lanes: target defined {dir}target.py:1 | callers: {dir}callers.py:2 caller_00000, ")), "{got}");
        assert!(got.ends_with(" (+38)"), "{got}");
        let got = hint(&fix, "read", &format!("{}/{dir}callers.py", fix.src.display()));
        assert!(got.chars().count() <= 600 && got.contains(" functions: caller_00000:1, ") && got.ends_with(')'), "{got}");
    }

    #[test]
    fn every_listed_tool_has_handler() {
        use crate::gate::testkit::git_ok;
        let listed: Vec<Value> = serde_json::from_str(SCHEMA).unwrap();
        assert_eq!(listed.iter().map(|t| t["name"].as_str().unwrap()).collect::<Vec<_>>(), TOOLS);
        let fix = Fix::standard("listed");
        git_ok(&fix.src, &["init", "-q"]);
        git_ok(&fix.src, &["add", "app", "tests"]);
        git_ok(&fix.src, &["commit", "-qm", "c"]);
        for tool in &listed {
            // 내건 인자를 모두 채워 부른다 — 틀에 있는데 안 받는 것이 없게
            let args: Map<String, Value> = tool["inputSchema"]["properties"].as_object().unwrap().keys().map(|name| {
                let value = match name.as_str() {
                    "limit" => json!(1),
                    "offset" => json!(0),
                    "depth" | "max_depth" => json!(2),
                    "literal" => json!(true),
                    "files" => json!(["app/store.py"]),
                    "since" => json!("HEAD"),
                    "kind" => json!("symbol"),
                    "direction" => json!("callers"),
                    "detail" => json!("full"),
                    "node" => json!("app"),
                    "path" => json!("app/store.py"),
                    "path_glob" => json!("app/*"),
                    "from" => json!("run"),
                    _ => json!("save"),
                };
                (name.clone(), value)
            }).collect();
            let name = tool["name"].as_str().unwrap();
            let got = fix.ask(name, Value::Object(args));
            assert!(!got.is_error && got.text.starts_with(&format!("{name} fix@")), "{}", got.text);
        }
    }
}
