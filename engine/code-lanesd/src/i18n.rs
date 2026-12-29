//! 사람이 읽는 글의 두 언어 — 영어가 기본이고 한국어는 `CODE_LANES_LANG=ko` 로 고른다.
//! 한국어 글을 열쇠로 쓰고 영어는 표(`EN`)에 둔다(web/app.js 의 `t()` 와 같은 방식).
//!
//! - `tr(ko)` · `trf(ko, 값들)` — 지금 언어의 글. 한국어면 열쇠가 그대로 나오고 `{}` 자리만 채워진다(옛 `format!` 과 바이트까지 같다).
//!   열쇠의 `{}` 는 차례대로 값 하나씩이다. 영어 글은 `{0}` `{1}` 로 순서를 바꿀 수 있고, `{0:file:files}` 는 그 값이 1 이면 앞 낱말, 아니면 뒤 낱말이다.
//!   소수점 같은 모양은 부르는 쪽에서 글로 만들어 넘긴다(`format!("{:.1}", x)`).
//! - `kof(ko, 값들)` — 늘 한국어. 지도 자료(graph.json 의 `index_notes`)에 들어가는 글을 짓는다. 자료는 언어와 상관없이 같아야 하고
//!   캐시 열쇠가 바뀌면 안 된다. 사람에게 보일 때(찾기 명령 답 · 짓기 알림)만 `note()` 가 `NOTES` · `SCRIPT_NOTES` 표로 영어로 옮긴다.
//! - 언어는 문맥마다 정한다: `with(lang, …)` 가 그 스레드에서 한 번의 일(찾기 명령 답 하나) 동안 언어를 바꾼다. 그 밖의 글(서버 로그 ·
//!   짓기 알림)은 프로세스 기본(`set_default`)을 쓴다. 기본은 한국어이고, 새 띄우기(`code-lanesd daemon`)만 환경 변수 `CODE_LANES_LANG` 을
//!   읽어 바꾼다 — 옛 띄우기와 옛 명령은 환경을 보지 않으므로 늘 한국어다. 다만 명령줄 `draft` · `check`(draft.rs)는 `CODE_LANES_LANG` 을 정했을 때만 그 언어로 찍는다(안 정했으면 한국어 그대로).
//! - AI 가 읽는 글(MCP 답 · 훅 · 도구 설명)은 여기를 거치지 않는다. 처음부터 영어다.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Ko,
    En,
}

impl Lang {
    /// 글 하나(`ko` · `en`)를 언어로. 모르는 글은 None. `ko_KR.UTF-8` 같은 꼴도 한국어로 받는다.
    pub fn parse(text: &str) -> Option<Lang> {
        let text = text.trim().to_ascii_lowercase();
        let head = text.split(['_', '-', '.', '@']).next().unwrap_or("");
        match head {
            "ko" => Some(Lang::Ko),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    /// `CODE_LANES_LANG` — 새 방식의 기본은 영어. `ko` 일 때만 한국어.
    pub fn from_env() -> Lang {
        std::env::var("CODE_LANES_LANG").ok().and_then(|v| Lang::parse(&v)).unwrap_or(Lang::En)
    }

    /// `code-lanes`(같은 파일을 쓰는 클라이언트)가 요청에 싣는 이름
    #[allow(dead_code)]
    pub fn name(self) -> &'static str {
        match self {
            Lang::Ko => "ko",
            Lang::En => "en",
        }
    }
}

/// 프로세스 기본 언어 — 0 = 한국어. 새 띄우기만 `set_default` 로 바꾼다.
static DEFAULT: AtomicU8 = AtomicU8::new(0);

thread_local! {
    /// 이 스레드가 지금 하는 일의 언어(`with`)
    static HERE: Cell<Option<Lang>> = const { Cell::new(None) };
}

pub fn set_default(lang: Lang) {
    DEFAULT.store(u8::from(lang == Lang::En), Ordering::Relaxed);
}

pub fn current() -> Lang {
    HERE.with(Cell::get).unwrap_or(if DEFAULT.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Ko })
}

/// f 를 도는 동안 이 스레드의 언어를 lang 으로(끝나거나 패닉이 나면 되돌린다).
pub fn with<R>(lang: Lang, f: impl FnOnce() -> R) -> R {
    struct Back(Option<Lang>);
    impl Drop for Back {
        fn drop(&mut self) {
            HERE.with(|h| h.set(self.0));
        }
    }
    let _back = Back(HERE.with(|h| h.replace(Some(lang))));
    f()
}

/// 열쇠의 `{}` 를 값으로 채운다. 영어 글은 `{N}` · `{N:하나:여럿}` 도 쓴다. 모르는 꼴 · 모자란 값은 `?`.
fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let (mut next, mut rest) = (0usize, template);
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let spec = &after[..close];
        let mut parts = spec.splitn(3, ':');
        let (num, one, many) = (parts.next().unwrap_or(""), parts.next(), parts.next());
        let index = if num.is_empty() { Some(next) } else { num.parse::<usize>().ok() };
        match (index, args) {
            (Some(i), _) if i < args.len() => {
                let value = args[i].to_string();
                match (one, many) {
                    (Some(one), Some(many)) => out.push_str(if value == "1" { one } else { many }),
                    _ => out.push_str(&value),
                }
                if num.is_empty() {
                    next += 1;
                }
            }
            _ => {
                out.push('?');
                if num.is_empty() {
                    next += 1;
                }
            }
        }
        rest = &after[close + 1..];
    }
    out.push_str(rest);
    out
}

fn index(table: &'static [(&'static str, &'static str)]) -> HashMap<&'static str, &'static str> {
    table.iter().copied().collect()
}

fn english(ko: &str) -> Option<&'static str> {
    static MAP: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| index(EN)).get(ko).copied()
}

/// 지금 언어의 글. 영어 표에 없는 열쇠는 한국어 그대로(시험이 없는 열쇠를 잡는다).
pub fn tr(ko: &str) -> String {
    match current() {
        Lang::En => english(ko).unwrap_or(ko).to_string(),
        Lang::Ko => ko.to_string(),
    }
}

/// 지금 언어의 글에 값을 끼워 넣는다.
pub fn trf(ko: &str, args: &[&dyn Display]) -> String {
    let text = match current() {
        Lang::En => english(ko).unwrap_or(ko),
        Lang::Ko => ko,
    };
    fill(text, args)
}

/// 늘 한국어 — 지도 자료에 들어가는 글(알림). 영어는 `note()` 가 사람에게 보일 때만 만든다.
pub fn kof(ko: &str, args: &[&dyn Display]) -> String {
    fill(ko, args)
}

/// 알림 한 줄을 옮기는 데 쓸 수 있는 걸음 수(열쇠 하나를 대어 봄 · 가를 자리 하나를 봄 = 한 걸음, 긴 글을 훑으면 그만큼 더). 가를 자리가 많은 긴 글
/// (저장소의 경로 · 도구의 오류 글이 알림에 그대로 낀다)은 가르는 방법이 자리마다 곱으로 늘어 끝나지 않을 수 있다 — 다 쓰면 옮기지 않고 원문을 낸다.
/// 보통 알림은 천 걸음 안팎, 4천 바이트짜리 오류 글이 낀 것도 1만 안쪽이다(`ordinary_notes_stay_far_below_the_step_limit`).
const STEPS: usize = 50_000;

/// 남은 걸음에서 text 를 한 번 훑는 값을 뺀다. 모자라면 false — 그 뒤로는 늘 false
fn step(left: &Cell<usize>, text: &str) -> bool {
    let cost = 1 + text.len() / 64;
    left.set(left.get().saturating_sub(cost));
    left.get() > 0
}

/// 열쇠 꼴(`{}` 자리)에 글이 맞으면 자리마다 든 글 — 맞는 가르는 방법이 여럿이면 첫째
pub fn pieces<'a>(key: &str, text: &'a str) -> Option<Vec<&'a str>> {
    cuts(key, text, &Cell::new(STEPS)).into_iter().next()
}

/// 열쇠를 `{}` 에서 잘라 글에 맞추는 모든 방법 → 방법마다 자리에 든 글. 열쇠에 `{}` 가 없으면 글이 열쇠와 같아야 한다.
/// 자리 사이 글이 여러 곳에서 나오면(`{} {}` 에 `a b c`) 가르는 곳이 여럿이다 — 어느 것이 맞는지는 `translate` 가 값이 옮겨지는지로 고른다.
/// 걸음(left)이 다하면 그때까지 찾은 것만 낸다.
fn cuts<'a>(key: &str, text: &'a str, left: &Cell<usize>) -> Vec<Vec<&'a str>> {
    const MANY: usize = 24;
    // mids: (자리 사이 글, 그 글이 여기까지는 있어야 뒤의 글이 모두 들어갈 자리가 남는다) — 끝까지 갈 수 없는 길로는 들어가지 않는다
    fn go<'a>(mids: &[(&str, usize)], text: &'a str, from: usize, got: &mut Vec<&'a str>, out: &mut Vec<Vec<&'a str>>, left: &Cell<usize>) {
        let Some(((piece, last), more)) = mids.split_first() else {
            got.push(&text[from..]);
            out.push(got.clone());
            got.pop();
            return;
        };
        for (at, _) in text[from..].match_indices(piece) {
            if from + at > *last || !step(left, &text[from + at..]) {
                return;
            }
            got.push(&text[from..from + at]);
            go(more, text, from + at + piece.len(), got, out, left);
            got.pop();
            if out.len() >= MANY {
                return;
            }
        }
    }
    let pieces: Vec<&str> = key.split("{}").collect();
    if pieces.len() == 1 {
        return if key == text { vec![Vec::new()] } else { Vec::new() };
    }
    let (first, last) = (pieces[0], pieces[pieces.len() - 1]);
    let Some(mid) = text.strip_prefix(first).and_then(|rest| rest.strip_suffix(last)) else { return Vec::new() };
    // 뒤에서부터 맞춰 본 마지막 자리들
    let (mut mids, mut end) = (Vec::new(), mid.len());
    for piece in pieces[1..pieces.len() - 1].iter().rev() {
        let Some(at) = mid[..end].rfind(piece) else { return Vec::new() };
        mids.push((*piece, at));
        end = at;
    }
    mids.reverse();
    let mut out = Vec::new();
    go(&mids, mid, 0, &mut Vec::new(), &mut out, left);
    out
}

/// 한국어로 지은 알림 한 줄(자료)을 영어로 옮긴다 — `kof` 로 지은 열쇠 가운데 맞는 것을 고르고, 안에 낀 값도 같은 방식으로 옮긴다.
/// 열쇠가 하나도 안 맞거나 걸음(STEPS)이 다하면 None. 한국어 판 · ASCII 글(영어로 지은 알림)은 그대로 낸다.
pub fn note(text: &str) -> Option<String> {
    if current() == Lang::Ko || text.is_ascii() {
        return Some(text.to_string());
    }
    let left = Cell::new(STEPS);
    let (out, _, hit) = translate(text, 0, &left, &mut Seen::new());
    (hit && left.get() > 0).then_some(out)
}

/// 사람에게 보일 때 — 알림(자료)을 지금 언어로 옮기고, 옮길 수 없으면 그대로.
pub fn show(text: &str) -> String {
    note(text).unwrap_or_else(|| text.to_string())
}

/// 알림 하나를 옮기는 동안 이미 옮긴 조각 → 그 결과
type Seen<'a> = HashMap<(&'a str, u8), (String, usize, bool)>;

/// (옮긴 글, 못 옮긴 값 수, 열쇠가 맞았는가). 못 옮긴 값은 그대로 둔다(저장소의 경로 · 이름일 수 있다).
/// 같은 글에 열쇠 · 가르는 방법이 여럿 맞으면 못 옮긴 값이 가장 적은 것, 같으면 열쇠의 고정 글이 가장 긴 것을 고른다.
/// 가르는 방법이 여럿이면 같은 조각이 되풀이해 나온다 — 한 번 옮긴 조각(글 · 깊이)은 seen 에서 다시 쓴다.
fn translate<'a>(text: &'a str, depth: u8, left: &Cell<usize>, seen: &mut Seen<'a>) -> (String, usize, bool) {
    if text.is_ascii() {
        return (text.to_string(), 0, true);
    }
    if depth > 4 {
        return (text.to_string(), 1, false);
    }
    if let Some(done) = seen.get(&(text, depth)) {
        return done.clone();
    }
    let done = translate_anew(text, depth, left, seen);
    seen.insert((text, depth), done.clone());
    done
}

fn translate_anew<'a>(text: &'a str, depth: u8, left: &Cell<usize>, seen: &mut Seen<'a>) -> (String, usize, bool) {
    let mut best: Option<(usize, std::cmp::Reverse<usize>, String)> = None;
    for (key, en) in NOTES.iter().chain(SCRIPT_NOTES) {
        if !step(left, "") {
            return (text.to_string(), 1, false);
        }
        let fixed = key.len() - 2 * key.matches("{}").count();
        for cut in cuts(key, text, left) {
            let parts: Vec<(String, usize, bool)> = cut.iter().map(|v| translate(v, depth + 1, left, seen)).collect();
            let missed: usize = parts.iter().map(|p| usize::from(!p.2) + p.1).sum();
            let values: Vec<&String> = parts.iter().map(|p| &p.0).collect();
            let refs: Vec<&dyn Display> = values.iter().map(|v| *v as &dyn Display).collect();
            let rank = (missed, std::cmp::Reverse(fixed));
            if best.as_ref().is_none_or(|b| rank < (b.0, b.1)) {
                best = Some((rank.0, rank.1, fill(en, &refs)));
            }
        }
    }
    match best {
        Some((missed, _, out)) => (out, missed, true),
        None => (text.to_string(), 1, false),
    }
}

/// 영어 표 — 열쇠는 소스의 `tr("…")` · `trf("…", …)` 에 적힌 한국어 글 그대로. `main.rs` 의 `every_server_text_has_english` 가 열쇠가 소스와 맞는지 본다.
pub(crate) const EN: &[(&str, &str)] = &[
    ("{}: 파일 {} · 정의 {} · 부름 {} · 가져오기 {} · 못 읽은 자리 {}(파일 {})", "{0}: {1} {1:file:files} · {2} {2:definition:definitions} · {3} {3:call:calls} · {4} {4:import:imports} · {5} unread {5:spot:spots} ({6} {6:file:files})"),
    ("줄 {} — {} · 읽기 {}초 · 모두 {}초", "{0} {0:line:lines} — {1} · read {2}s · total {3}s"),
    ("정의 {}(파일 {}) · 읽기 {}초", "{0} {0:definition:definitions} ({1} {1:file:files}) · read {2}s"),
    ("살림", "housekeeping"),
    ("code-lanesd: {} 캐시를 못 지움: {}", "code-lanesd: could not remove the cache of {}: {}"),
    ("code-lanesd: {}: 남겨 둔 규칙을 못 올림: {}", "code-lanesd: {}: could not publish the leftover rules: {}"),
    ("들머리", "Entry"),
    ("바탕", "Base"),
    ("받은 것", "Fetched files"),
    ("빌드 폴더", "Build folders"),
    ("시험", "Tests"),
    ("맨 위 파일", "Top-level files"),
    ("그 밖 파일", "Other files"),
    ("빌드 선언", "Build files"),
    ("도구 · 문서 코드", "Tool and doc code"),
    ("명령줄", "Command line"),
    ("요청 받기", "Requests"),
    ("화면", "UI"),
    ("도메인", "Domain"),
    ("핵심", "Core"),
    ("자료", "Data"),
    ("확장", "Plugins"),
    ("관리", "Admin"),
    ("설정", "Config"),
    ("공용", "Shared"),
    ("예제", "Examples"),
    ("스크립트", "Scripts"),
    ("{}층", "Layer {}"),
    (" (이름으로 이음)", " (linked by name)"),
    (" (씀 — new · 타입 · 물려받음 · 가져옴)", " (used — new · type · inherited · imported)"),
    ("파이썬", "Python"),
    ("셸", "Shell"),
    ("구조체 칸", "struct field"),
    ("구조체 값", "struct value"),
    ("칸에 넣기", "field assignment"),
    ("json! 열쇠", "json! key"),
    ("넣기", "insert"),
    ("사전 열쇠", "dict key"),
    ("[열쇠]", "[key]"),
    ("견줌", "comparison"),
    ("보기 칸", "view field"),
    ("표지", "marker"),
    ("자료 파일", "data file"),
    ("해시 열쇠", "hash key"),
    ("찍는 열쇠", "printed key"),
    (" (가져옴 · 참조)", " (imported · referenced)"),
    (" (이름만 적음)", " (name only)"),
    (" (파일을 읽음 · 돌림)", " (reads or runs the file)"),
    ("묶음 {}", "bundle {}"),
    ("모듈 {}", "module {}"),
    ("자리 모름", "place unknown"),
    (" · {} {} · 시험 {}", " · {} {} · tests {}"),
    ("{}… {}개 더", "{}… {} more"),
    (" · 커밋 {}", " · {} commits ahead"),
    (" · 오래됨", " · stale"),
    ("{} · {}일 전{}{}", "{} · {}d ago{}{}"),
    (" (오래된 가지 {})", " ({} stale)"),
    ("  다른 가지에서 고치는 중 {}{}", "  changing on other branches {}{}"),
    ("{}자료 계약 — 쓰는 칸 {} · 읽는 칸 {}", "{}data contract — write fields {} · read fields {}"),
    ("쓰는 칸", "write fields"),
    ("읽는 칸", "read fields"),
    (" … {}개 더", " … {} more"),
    ("부름", "calls"),
    ("가져옴", "imports"),
    ("그 밖", "other"),
    ("  (그래프에 없는 파일 — 부름 · 시험 모름)", "  (file not in the graph — calls and tests unknown)"),
    ("(시험 함수 {} 은 뺌)", "(excluding {0} test {0:function:functions})"),
    ("  안의 이름 {}{}", "  names inside {}{}"),
    ("부르는 파일", "caller files"),
    ("이 파일이 부르는 파일", "files this file calls"),
    ("  시험 파일 {}", "  test files {}"),
    ("  같은 원 파일 {} · {}", "  files in the same node {} · {}"),
    ("부르는 곳", "callers"),
    ("  부르는 곳 {}", "  callers {}"),
    ("  부르는 것 {}", "  callees {}"),
    ("    → {} · {}:{} (부른 줄 {}){}", "    → {} · {}:{} (called at line {}){}"),
    ("  시험 {}", "  tests {}"),
    ("{} 응답 {}", "{} replied {}"),
    ("흐름 밖", "outside the flow"),
    ("원이 여럿: {}", "several nodes match: {}"),
    ("{} 응답이 JSON 이 아님", "{} reply is not JSON"),
    ("모르는 저장소: {} ({})", "unknown repository: {} ({})"),
    ("{}… 앞 {} · 모두 {}", "{}… first {} of {}"),
    ("흐름 밖 · 읽지 않는 파일", "outside the flow · unread files"),
    ("흐름 밖 파일", "files outside the flow"),
    ("{}… {} 앞 {} · 모두 {}", "{}… {} first {} of {}"),
    ("{}{} · {} · {} · 파일 {} · 부르는 원 {} · 시험 {} · {}", "{}{} · {} · {} · files {} · caller nodes {} · tests {} · {}"),
    ("파일 {}", "files {}"),
    ("이름 {}", "names {}"),
    ("낱말이 든 원 · 파일 · 이름 없음: {}", "no node, file or name contains the word: {}"),
    (" (그래프에 없는 파일 — 규칙으로)", " (file not in the graph — placed by rules)"),
    ("{}{} → {} · {} · {} (파일 틀 {})", "{}{} → {} · {} · {} (file pattern {})"),
    ("  ← 부르는 파일 {} → {}", "  ← caller file {} → {}"),
    ("  … 부르는 파일 모두 {}", "  … all caller files {}"),
    ("그 파일 자리 모름(두 저장소 그래프 · 규칙 어디에도 없음): {}", "file place unknown (in neither repository's graph nor rules): {}"),
    ("{}{} · {} · {} · 파일 {}", "{}{} · {} · {} · files {}"),
    ("파일 틀: {}", "file patterns: {}"),
    ("들어오는 선", "incoming lines"),
    ("나가는 선", "outgoing lines"),
    ("코드 부름 {}", "code calls {}"),
    ("그 원 없음: {}", "no such node: {}"),
    ("{}{} {}({}) — 원 {}", "{}{} {}({}) — nodes {}"),
    ("  {} · {} · 파일 {}", "  {} · {} · files {}"),
    ("그 단계 없음: {}", "no such stage: {}"),
    ("{}이름 ", "{}names "),
    ("그 이름 없음(함수 · 클래스 · 메서드): {}", "no such name (function · class · method): {}"),
    ("{}칸 {} — 쓰는 곳 {} · 읽는 곳 {} · 계약 선 {}", "{}field {} — writers {} · readers {} · contract lines {}"),
    ("쓰는 곳", "writers"),
    ("읽는 곳", "readers"),
    ("  계약 선(쓰는 곳 → 읽는 곳 · 같이 오가는 칸)", "  contract lines (writer → reader · shared fields)"),
    (" · 판 다름 {} → {}", " · value differs {} → {}"),
    (" · 판 {}", " · value {}"),
    ("{}칸 ", "{}fields "),
    ("그 칸 없음(자료 계약 색인): {}", "no such field (data contract index): {}"),
    ("{}{}:{} · {} · {} · 근거 {}", "{}{}:{} · {} · {} · basis {}"),
    ("부르는 쪽", "callers"),
    ("부르는 것", "callees"),
    (" · 함수 밖 쓰임(use · 상수 등) {}", " · uses outside functions (use · constants etc.) {}"),
    ("  {} {} (최대 {}단계){}", "  {} {} (up to {} levels){}"),
    ("{}같은 이름 {} 중 앞 5개만", "{}same name, first 5 of {}"),
    ("커밋 {}", "commit {}"),
    ("--since 는 git 작업 사본 안에서: {}", "--since works inside a git working copy: {}"),
    ("모르는 커밋: {}", "unknown commit: {}"),
    ("{} 뒤 지금까지", "since {}"),
    ("고친 파일이 없다(파일 · 커밋 · --since 를 준다)", "no changed files (give files, a commit or --since)"),
    ("지도 서버가 영향 범위를 모른다(옛 판) — 잠시 뒤 다시", "the map server does not know impact ranges (old version) — try again shortly"),
    ("{}영향 — 고친 파일 {}{}", "{}impact — changed files {}{}"),
    (" (그래프에 없음)", " (not in the graph)"),
    ("돌릴 시험 — 넓음({}): 단계 끝에 전체 실행을 권함. 고친 파일을 바로 보는 시험 {} 만:", "tests to run — wide ({}): a full run at the end of the stage is advised. Tests that look directly at the changed files, {} only:"),
    ("돌릴 시험 {}", "tests to run {}"),
    ("다른 가지에서 고치는 중 — 고친 파일 {} (기준 {}, 아직 합치지 않음)", "changing on another branch — changed files {} (base {}, not merged yet)"),
    ("자료 계약 — 고친 파일이 쓰는 칸을 읽는 파일", "data contract — files that read the fields the changed files write"),
    ("알림: {}", "notice: {}"),
    ("알림: 읽기 알림 {}개는 옮기지 못했다 — --json 의 index_notes 에 원문이 있다", "notice: {0} reading {0:notice:notices} could not be translated — the originals are in index_notes of --json"),
    ("… {}줄 더 — --all 로 모두", "… {} more lines — use --all for everything"),
    ("(파일 머리 — use 등)", "(file head — use etc.)"),
    (" · 시험", " · test"),
    (" (앞에 나옴)", " (shown earlier)"),
    ("{}{} {} · {}:{} (줄 {}){}{} · {}{}", "{}{} {} · {}:{} (line {}){}{} · {}{}"),
    ("알림: 모르는 도구 자리 {}", "notice: unknown tool option {}"),
    ("알림: 임시 지도를 못 썼다 — {}", "notice: the provisional map could not be written — {}"),
    ("정의 목록: 선이 닿는 정의에 자리를 단 것 {} · 새 정의 원 {} · 이름이 겹쳐 못 고른 것 {}", "definitions: placed on definitions that lines reach {} · new definition nodes {} · skipped for ambiguous names {}"),
    ("{}: graph.json 과 지도 함께 씀 {}초", "{}: wrote graph.json and the map together in {}s"),
    ("알림: {} 지도를 미리 만들지 못해 서버가 만든다 — {}", "notice: could not build the {} map ahead, the server will build it — {}"),
    ("{}: 파일 {} · 연결 {} ({}) → {}", "{}: files {} · links {} ({}) → {}"),
    ("알림: {} 읽개를 띄워 두지 못해 한 번씩 돌린다 — {}", "notice: could not keep the {} reader running, running it once per pass — {}"),
    ("알림: {} 읽개를 미리 깨우지 못해 내린다 — {}", "notice: could not wake the {} reader ahead of the edit, shutting it down — {}"),
    ("알림: {} — {} 읽개를 다시 띄운다", "notice: {} — restarting the {} reader"),
    ("알림: 읽기 알림 하나를 옮기지 못했다 — graph.json 의 index_notes 에 원문이 있다", "notice: one reading notice could not be translated — the original is in index_notes of graph.json"),
    ("{} · 처음 {}초", "{} · first build {}s"),
    ("watch: {} 의 바뀐 파일을 {}초마다 본다", "watch: checking {} for changed files every {}s"),
    ("없음", "none"),
    ("{} · 바뀐 파일 {}개({}) · 다시 읽은 언어 {} · {}초(읽개 {}초)", "{0} · {1} changed {1:file:files} ({2}) · re-read languages {3} · {4}s (readers {5}s)"),
    ("맨 위", "top level"),
    ("Go({}): 쓰임 {}줄 · 구현 {}줄 · {}초", "Go({0}): {1} use {1:line:lines} · {2} implementation {2:line:lines} · {3}s"),
    ("TS({}): {}초", "TS({}): {}s"),
    ("{}: 띄워 둠 · {}초", "{}: kept running · {}s"),
    ("문법 읽개", "grammar reader"),
    ("정의 목록", "definitions"),
    ("Rust({}): 쓰임 {}줄 · {}초", "Rust({0}): {1} use {1:line:lines} · {2}s"),
    ("Java: 쓰임 {}줄 · {}초", "Java: {0} use {0:line:lines} · {1}s"),
    ("code-lanesd: {} 색인 만들기 실패: {}", "code-lanesd: failed to build the index for {}: {}"),
    ("code-lanesd: {} 쓰기 실패: {}", "code-lanesd: failed to write {}: {}"),
    ("code-lanesd: {} 색인 다시 만듦 {}초", "code-lanesd: rebuilt the index for {} in {}s"),
    ("code-lanesd: {} 지도 다시 만듦 {}초", "code-lanesd: rebuilt the map for {} in {}s"),
    ("code-lanesd: {} 지도 만들기 실패: {}", "code-lanesd: failed to build the map for {}: {}"),
    ("임시 폴더는 한 번만 정한다", "the scratch folder can be set only once"),
    ("code-lanesd: {} 를 읽지 못해 그대로 두고 메모리로만 돈다", "code-lanesd: could not read {}, leaving it as is and running in memory only"),
    ("code-lanesd: {} 가운데 panic — 다음 차례에 다시 한다", "code-lanesd: panic in {} — will retry on the next turn"),
    ("사건 읽기", "event reading"),
    ("web 폴더 {}: {} — --web 으로 알려 준다", "web folder {}: {} — point to it with --web"),
    ("web 폴더 {} 에 index.html 이 없음", "web folder {} has no index.html"),
    ("쓰는 법: code-lanesd daemon [--port <포트, 0 = 빈 포트>] [--web <web 폴더>]", "usage: code-lanesd daemon [--port <port, 0 = any free port>] [--web <web folder>]"),
    ("모르는 인자 {} — {}", "unknown argument {} — {}"),
    ("code-lanesd: web 폴더를 못 찾아 화면 없이 뜸 — --web 으로 알려 줄 수 있다", "code-lanesd: web folder not found, starting without the screen — you can point to it with --web"),
    ("/ 로 못 옮김: {}", "could not change directory to /: {}"),
    ("code-lanesd: 소켓 {} · http://127.0.0.1:{}/", "code-lanesd: socket {} · http://127.0.0.1:{}/"),
    ("지도를 짓는 중({}초) — 잠시 뒤 다시", "the map is being built ({}s) — try again shortly"),
    ("code-lanesd: 연결 줄기를 못 만듦: {}", "code-lanesd: could not start a connection thread: {}"),
    ("code-lanesd: 연결을 못 받음: {}", "code-lanesd: could not accept a connection: {}"),
    ("code-lanesd: 받기를 못 기다림: {}", "code-lanesd: could not wait for connections: {}"),
    ("code-lanesd: 감시가 {}초 안에 안 멈춤", "code-lanesd: the watcher did not stop within {}s"),
    ("code-lanesd: 127.0.0.1:{} 가 차 있어 빈 포트를 쓴다", "code-lanesd: 127.0.0.1:{} is in use, using a free port"),
    ("지도 서버를 못 찾음 — `code-lanes open` 으로 띄운다", "no code-lanes server found; start it with `code-lanes open`"),
    ("지도 서버를 띄우거나 붙지 못함: {}. 다음: `code-lanesd daemon` 을 직접 돌려 오류를 보거나 `code-lanes doctor` 를 돌린다", "could not start or reach the map server: {}. Next: run `code-lanesd daemon` yourself to see its error, or run `code-lanes doctor`"),
    ("지도 서버에 보내지 못함: {} ({})", "could not send to the map server: {} ({})"),
    ("지도 서버가 {}초 안에 답하지 않음 — 그래프가 바뀌어 지도를 다시 만드는 중일 수 있다. 잠시 뒤 다시 ({})", "the map server did not answer within {}s — it may be rebuilding the map after a graph change. Try again shortly ({})"),
    ("지도 서버 답을 읽지 못함: {} ({})", "could not read the map server's answer: {} ({})"),
    ("새 서버 소켓", "new-server socket"),
    ("usage: code-lanes open | add <폴더> | remove <폴더>", "usage: code-lanes open | add <folder> | remove <folder>"),
    ("지도 서버 응답 {}", "the map server replied {}"),
    ("등록: {} ({})", "registered: {} ({})"),
    ("뺌: {}", "removed: {}"),
    ("지도 서버 답의 머리가 깨짐 ({})", "the map server's reply header is broken ({})"),
    ("지도 서버에 /api/cli 가 없다(옛 판 — 서버를 새 판으로 바꿔 끼워야 한다) ({})", "the map server has no /api/cli (an old version — replace it with the new one) ({})"),
    ("지도 서버 응답 {} ({})", "the map server replied {} ({})"),
    ("{} — 읽다 끝나지 못한 파일을 빼고 다시 띄운다: {}", "{0} — starting it again without the file(s) it did not finish: {1}"),
    ("문법 읽개가 {} 를 읽다 끝나지 못해 한 스레드로 다시 읽는다", "the grammar reader did not finish reading {}; reading again with one thread"),
    ("문법 읽개가 {} 를 읽다 끝나지 못해 그 파일을 빼고 다시 읽는다", "the grammar reader did not finish reading {}; reading again without that file"),
    ("문법 읽개: 처음 표를 못 읽음 — {}", "grammar reader: could not read the first table — {}"),
    ("문법 읽개: 정의 표를 못 읽음 — {}", "grammar reader: could not read the definition table — {}"),
    ("문법 읽개: delta 를 못 읽음 — {}", "grammar reader: could not read the delta — {}"),
    ("문법 읽개: delta 가 틀림 — {}", "grammar reader: the delta is invalid — {}"),
    ("머리 줄이 없다", "the header line is missing"),
    ("머리 줄을 못 읽음", "could not read the header line"),
    ("차례 {} 다음에 {} 가 왔다", "sequence {1} came after {0}"),
    ("조각 머리가 없다", "a piece header is missing"),
    ("조각 머리를 못 읽음", "could not read a piece header"),
    ("경로에 탭이 있다", "the path contains a tab"),
    ("{} 의 줄이 {} 개보다 적다", "{0} has fewer than {1} lines"),
    ("조각 수보다 많이 있다", "there is more data than the piece count says"),
    // ── draft.rs · links.rs · refgraph.rs · xref.rs · contracts.rs · rules.rs (명령줄 draft · check 와 짓기 로그)
    ("(확장자 없음)", "(no extension)"),
    ("# {} — 흐름 지도 요약\n색인된 코드 파일 {}(시험 · 생성물로 뺀 것 {}) · {}", "# {0} — flow map summary\nIndexed code files: {1} ({2} tests and generated files left out) · {3}"),
    ("읽지 않는 파일 {}개(설정 · 문서 · 그림 · 읽개가 모르는 언어)는 원의 파일 수에만 들고 아래 부름 · 파일 목록에는 없다 — 필요하면 저장소에서 직접 본다.\n\n## 자동 초안의 원(단계 · 원 · 파일 수 · 담은 자리)", "{0} unread {0:file:files} (config, docs, images, languages no reader knows) count only in the file totals below; open them in the repository if you need them.\n\n## Nodes of the auto draft (stage · node · files · paths covered)"),
    ("\n## 들머리 후보 — 아무도 부르지 않는데 남을 부르는 파일(부르는 파일 수)", "\n## Entry candidates — files nobody calls that call others (number of files they call)"),
    ("\n## 가운데서 여럿을 부르는 파일(부르는 파일 수)", "\n## Files in the middle that call many (number of files they call)"),
    ("\n## 가장 많이 불리는 파일(부르는 쪽 파일 수)", "\n## Most called files (number of calling files)"),
    ("\n## 원 사이 확인된 부름(무게 · 근거 한 줄) — 층과 무관하게 전부", "\n## Confirmed calls between nodes (weight · one evidence line)"),
    (r#"
## 다듬는 법
규칙 파일은 {"<저장소>": {"flow": {…}}} 꼴이다. 위 요약과 실제 코드를 읽고 flow 를 고친 뒤 `code-lanesd check` 가 '통과'라고 할 때까지 되풀이한다.
- stages: [{id, label, desc}] — 프로그램이 실제로 돌 때의 차례(요청이 들어와 답이 나가기까지). 부르는 방향이 아니라 일이 흘러가는 차례다.
- rules: [{match, stage, node, label}] — 처음 맞는 규칙 하나가 그 파일의 원이다. match 는 "폴더/"(그 아래 전부) · "폴더/파일" · 목록. 시험 · 생성물은 {match, skip: true}.
- lanes: [{id, label, desc, start: ["단계:원"], end: [끝나도 되는 단계 id]}] — 서로 다른 일의 길(예: 읽기 / 쓰기).
- derive: {"lanes": {"inherit_from": "<첫 단계 id>"}} — 코드에서 확인된 부름 가운데 앞 단계 → 뒤 단계인 것을 선으로 그린다. 그대로 둔다.
- edges: [{lane, from: "단계:원", to: "단계:원", label, at: [{file, re}]}] — 코드 부름으로 안 잡히는 넘김(이름표로 찾아 부르기 · HTTP · 파일 · 큐). re 는 그 파일의 실제 한 줄에 맞는 정규식이어야 한다 — 안 맞으면 그 선은 그려지지 않는다.
- pass: {"*": {"<건너뛴 단계 id>": "왜 건너뛰는지"}} · alone: {"단계:원": "왜 선이 없는지"} — 까닭을 실제 코드에 맞게 적는다.
지킬 것: 읽지 않은 코드를 짐작으로 잇지 않는다. 근거 줄을 못 찾은 선은 넣지 않는다. 파일을 skip 으로 숨겨 검사를 넘기지 않는다.
"#, r#"
## How to refine it
The rules file has the shape {"<repo>": {"flow": {…}}}. Read the summary above and the real code, fix flow, and repeat until `code-lanesd check` says "pass".
- stages: [{id, label, desc}] — the order in which the program really runs (from a request coming in to the answer going out). It is the order work flows, not the direction of calls.
- rules: [{match, stage, node, label}] — the first rule that matches decides a file's node. match is "folder/" (everything below it), "folder/file", or a list. Tests and generated files are {match, skip: true}.
- lanes: [{id, label, desc, start: ["stage:node"], end: [ids of stages where a lane may end]}] — the separate paths work takes (for example read / write).
- derive: {"lanes": {"inherit_from": "<first stage id>"}} — among the calls confirmed in code, those going from an earlier stage to a later one are drawn as lines. Leave it as it is.
- edges: [{lane, from: "stage:node", to: "stage:node", label, at: [{file, re}]}] — hand-offs that code calls do not catch (looking something up by name and calling it · HTTP · files · queues). re must be a regex that matches one real line of that file — if it does not match, the line is not drawn.
- pass: {"*": {"<skipped stage id>": "why it is skipped"}} · alone: {"stage:node": "why it has no lines"} — write the reasons to fit the real code.
Rules: do not connect code you have not read on a hunch. Leave out any line whose evidence line you could not find. Do not hide files with skip to get past the check.
"#),
    ("자동 초안 → {}", "auto draft → {}"),
    ("흐름 규칙(flow)이 없다", "there are no flow rules (flow)"),
    ("규칙의 단계가 stages 에 없다: {} (match {})", "the rule's stage is not in stages: {} (match {})"),
    ("손 선의 {} 가 없는 원이다: {}", "the {} of a hand line is not a node: {}"),
    ("근거 파일이 없다: {}", "evidence file not found: {}"),
    ("갈래 {}: {}", "lane {}: {}"),
    ("자리 없는 파일이 {}% 다(5% 까지) — rules 에 더하거나, 시험 · 생성물이면 skip", "{}% of the files have no place (up to 5% is allowed) — add them to rules, or mark them skip if they are tests or generated files"),
    ("원 {} · 선 {} · 파일 {} = 자리 잡음 {} + 건너뜀 {} + 자리 없음 {}", "nodes {} · lines {} · files {} = placed {} + skipped {} + unplaced {}"),
    ("지도의 원 {} + 지도 아래 {} · 선 {} · 파일 {} = 자리 잡음 {} + 건너뜀 {} + 자리 없음 {}", "circles: {} on the map + {} below it · lines {} · files {} = placed {} + skipped {} + unplaced {}"),
    ("\n자리 없는 파일: {}{}", "\nunplaced files: {}{}"),
    ("규칙 {}: {}", "rules {}: {}"),
    ("{} 에 {} 없음", "no {1} in {0}"),
    ("읽지 않는 파일 {}개는 위 셈에 넣지 않는다", "{0} unread {0:file:files} are not counted above"),
    ("통과", "pass"),
    ("고칠 것 {} — 실패", "{} to fix — failed"),
    ("code-lanesd: 정규식 {}: {}", "code-lanesd: pattern {}: {}"),
    ("모르는 규칙 {} (jsx · recv · values · none)", "unknown rule {} (jsx · recv · values · none)"),
    ("  {} {}초", "  {0} {1}s"),
    ("    계약 {} {}초", "    contract {0} {1}s"),
    ("그래프 읽기 {}초", "reading the graph {}s"),
    ("노드 · 시험 모듈", "nodes · test modules"),
    ("선", "lines"),
    ("시험 글의 이름", "names in test text"),
    ("글 부름", "text calls"),
    ("글 자르기", "cutting text"),
    ("구조체", "structs"),
    ("보기 클래스", "view classes"),
    ("파일마다 자리", "place per file"),
    ("규칙에 {} 없음", "no {} in the rules"),
];

/// 알림 표 — 열쇠는 `kof("…", …)` 에 적힌 한국어 글. 열쇠마다 `{}` 가 이웃하지 않는다(글에서 값을 도로 떼어 내야 해서).
pub(crate) const NOTES: &[(&str, &str)] = &[
    ("{}: 폴더가 아니다", "{}: not a folder"),
    ("{}: git ls-files 실패", "{}: git ls-files failed"),
    (" — 받는 법: {}", " — how to get it: {}"),
    ("{} {} 선을 비웠다{}", "{0}, so the {1} lines were left empty{2}"),
    ("{} 정확한 읽개도 읽지 않으므로 문법 읽개(code-lanes-tsread)로 읽었다", "{}; the exact reader reads nothing there either, so the grammar reader (code-lanes-tsread) read them"),
    ("{} 문법 읽개(code-lanes-tsread)로 대신 읽었다(정확한 읽개보다 선이 적다){}", "{0}, so the grammar reader (code-lanes-tsread) read them instead (fewer lines than the exact reader){1}"),
    ("Java 파일 {}개는 classpath 없이 문법 읽개(code-lanes-tsread)로만 읽었다(javac 타입 분석보다 선이 적다){}", "{0} Java {0:file:files} {0:was:were} read only by the grammar reader (code-lanes-tsread) because no classpath was given (fewer lines than javac type analysis){1}"),
    ("--java-classpath 에 class 폴더 · 의존 jar 를 적은 파일을 준다", "pass --java-classpath with a file that lists class folders and dependency jars"),
    ("{} 파일 {}개를 읽을 readers/{} 를 못 찾아", "readers/{2}, needed to read {1} {0} {1:file:files}, was not found"),
    ("--readers 나 CODE_LANES_READERS 로 알려 준다", "point to it with --readers or CODE_LANES_READERS"),
    ("{} 파일 {}개를 읽을 {}({})이 프로젝트 안의 것이라 쓰지 않아", "{2} ({3}), needed to read {1} {0} {1:file:files}, is inside the project, so it is not used"),
    ("서버를 띄우는 환경의 {} 에 프로젝트 밖의 것을 적는다", "put one from outside the project in {} in the environment that starts the server"),
    ("{} 파일 {}개가 있지만 이름에 탭이나 줄바꿈이 든 파일({})이 있어 정확한 읽개를 돌리지 않고", "there {1:is:are} {1} {0} {1:file:files}, but the exact reader is not run because a file name contains a tab or line break ({2})"),
    ("Go 파일 {}개가 있지만 go.mod 가 없어", "there {0:is:are} {0} Go {0:file:files} but no go.mod"),
    ("Go 파일 {}개를 읽을 code-lanes-golite 가 없어", "code-lanes-golite, needed to read {0} Go {0:file:files}, is missing"),
    ("저장소의 readers/go 에서 `go build -o <code-lanesd 옆>/code-lanes-golite .`(--golite · CODE_LANES_GOLITE 로 알려 줘도 된다)", "run `go build -o <next to code-lanesd>/code-lanes-golite .` in the repository's readers/go (or point to it with --golite or CODE_LANES_GOLITE)"),
    ("TS 파일 {}개가 있지만 tsconfig.json 이 없어", "there {0:is:are} {0} TS {0:file:files} but no tsconfig.json"),
    ("TS 파일 {}개를 읽을 node 가 없어", "node, needed to read {0} TS {0:file:files}, is missing"),
    ("Node.js 18 이상을 깐다(--node · CODE_LANES_NODE 로 알려 줘도 된다)", "install Node.js 18 or newer (or point to it with --node or CODE_LANES_NODE)"),
    ("TS 파일 {}개를 읽을 typescript 가 없어", "typescript, needed to read {0} TS {0:file:files}, is missing"),
    ("Python 파일 {}개를 읽을 python3 가 없어", "python3, needed to read {0} Python {0:file:files}, is missing"),
    ("Python 3.8 이상을 깐다(--python · CODE_LANES_PYTHON 으로 알려 줘도 된다)", "install Python 3.8 or newer (or point to it with --python or CODE_LANES_PYTHON)"),
    ("Rust 파일 {}개가 있지만 Cargo.toml 이 없어", "there {0:is:are} {0} Rust {0:file:files} but no Cargo.toml"),
    ("Rust 파일 {}개를 읽을 code-lanes-rsyn 이 없어", "code-lanes-rsyn, needed to read {0} Rust {0:file:files}, is missing"),
    ("저장소의 readers/rust 에서 `cargo build --release` 뒤 target/release/code-lanes-rsyn 을 code-lanesd 옆에(--rsyn · CODE_LANES_RSYN 으로 알려 줘도 된다)", "run `cargo build --release` in the repository's readers/rust and put target/release/code-lanes-rsyn next to code-lanesd (or point to it with --rsyn or CODE_LANES_RSYN)"),
    ("PHP 파일 {}개를 읽을 php 가 없어", "php, needed to read {0} PHP {0:file:files}, is missing"),
    ("PHP 8.1 이상을 깐다(--php · CODE_LANES_PHP 로 알려 줘도 된다)", "install PHP 8.1 or newer (or point to it with --php or CODE_LANES_PHP)"),
    ("PHP 파일 {}개를 읽을 nikic/php-parser 가 없어", "nikic/php-parser, needed to read {0} PHP {0:file:files}, is missing"),
    ("code-lanes-tsread(문법 읽개)가 없어 찾기 이름이 선이 닿는 정의뿐이다 — 받는 법: 이 저장소 맨 위에서 `cargo build --release -p code-lanes-tsread` 뒤 target/release/code-lanes-tsread 를 code-lanesd 옆에", "code-lanes-tsread (the grammar reader) is missing, so search names cover only definitions that lines reach — how to get it: run `cargo build --release -p code-lanes-tsread` at the top of this repository and put target/release/code-lanes-tsread next to code-lanesd"),
    ("go.mod 이 든 폴더", "a folder with go.mod"),
    ("tsconfig 들이 담는 파일", "the files the tsconfigs include"),
    ("답이 잘렸다", "the answer was cut short"),
    ("Cargo.toml 이 든 폴더", "a folder with Cargo.toml"),
    ("{} 파일 {}개가 {} 밖에 있어 정확한 읽개가 읽지 않으므로 문법 읽개(code-lanes-tsread)로 읽었다", "{1} {0} {1:file:files} {1:is:are} outside {2}, so the exact reader does not read them; the grammar reader (code-lanes-tsread) read them instead"),
    ("{} 읽개의 {} 를 못 찾음", "the {} reader's {} was not found"),
    ("파일 {}개를 읽을 code-lanes-tsread(문법 읽개)가 없어 그 선을 비웠다 — 받는 법: 이 저장소 맨 위에서 `cargo build --release -p code-lanes-tsread` 뒤 target/release/code-lanes-tsread 를 code-lanesd 옆에", "code-lanes-tsread (the grammar reader), needed to read {0} {0:file:files}, is missing, so those lines were left empty — how to get it: run `cargo build --release -p code-lanes-tsread` at the top of this repository and put target/release/code-lanes-tsread next to code-lanesd"),
    ("정의 목록 실이 멈췄다", "the definitions thread stopped"),
    ("문법 읽개", "grammar reader"),
    ("읽개 없이 컴파일러 색인(--refs)으로만 그리는 파일 {}개가 색인 뒤 바뀌었다(예: {}) — 그 선은 마지막 색인 그대로다, 색인을 다시 뽑아야 바뀐다", "{0} {0:file:files} drawn only from the compiler index (--refs), with no reader, changed after the index was built (e.g. {1}) — their lines stay as in the last index until the index is rebuilt"),
    ("읽개 실 하나가 멈췄다", "a reader thread stopped"),
    ("읽개 실이 멈췄다", "a reader thread stopped"),
    ("{} 읽개가 실패해 앞 결과를 그대로 쓴다 — {}", "the {} reader failed, so the previous result is kept — {}"),
    ("시한이 지났거나 멈추라고 해 돌리지 않음", "not run because the time limit passed or a stop was requested"),
    ("문법 읽개: {}", "grammar reader: {}"),
    ("맨 위", "top level"),
    ("Go({}): 표준 라이브러리 타입이 없어 io.Writer 같은 표준 값의 메서드 부름을 놓친다 — Go 를 깔거나(GOROOT) 표준 타입 캐시를 code-lanesd 옆 go-std/ 에 둔다", "Go({}): no standard library types, so method calls on standard values such as io.Writer are missed — install Go (GOROOT) or put the standard type cache in go-std/ next to code-lanesd"),
    ("Go({}): go.mod 은 Go {} 인데 표준 타입 캐시는 {} — 그 사이에 생긴 표준 함수를 쓰는 값의 메서드 부름을 놓칠 수 있다(Go {} 이상을 깔면 풀림)", "Go({0}): go.mod says Go {1} but the standard type cache is {2} — method calls on values from standard functions added in between may be missed (installing Go {3} or newer fixes it)"),
    ("TS: {} 를 읽지 못함 — {}", "TS: could not read {} — {}"),
    ("TS 읽개가 쓸 typescript 가 없어 TS 선을 비웠다 — 받는 법: `cd {} && npm install`", "typescript, needed by the TS reader, is missing, so the TS lines were left empty — how to get it: `cd {} && npm install`"),
    ("TS 파일 {}개가 있지만 어느 tsconfig 에도 들지 않아 TS 선을 비웠다", "there {0:is:are} {0} TS {0:file:files} but no tsconfig includes any, so the TS lines were left empty"),
    ("TS({}): 문법 읽기 실패 — {}", "TS({}): grammar read failed — {}"),
    ("TS({}): tsgo 엔진이 실패해 obj.m() 꼴 부름을 놓쳤다 — {}", "TS({}): the tsgo engine failed, so calls shaped like obj.m() were missed — {}"),
    ("{}: 시한이 지났거나 멈추라고 해 돌리지 않음", "{}: not run because the time limit passed or a stop was requested"),
    ("{}: 띄워 둔 읽개와 잇지 못함", "{}: could not connect to the resident reader"),
    ("{}: 띄워 둔 읽개가 끝났다", "{}: the resident reader ended"),
    ("Python: 파일 목록을 못 씀 — {}", "Python: could not write the file list — {}"),
    ("Python 파일 {}개를 읽을 {} 를 못 돌려 Python 선을 비웠다 — {}", "could not run {1}, needed to read {0} Python {0:file:files}, so the Python lines were left empty — {2}"),
    ("Python 읽개가 실패해 Python 선을 비웠다 — {}", "the Python reader failed, so the Python lines were left empty — {}"),
    ("PHP 파일 {}개를 읽을 nikic/php-parser 가 없어 PHP 선을 비웠다 — 받는 법: `cd {} && composer install`", "nikic/php-parser, needed to read {0} PHP {0:file:files}, is missing, so the PHP lines were left empty — how to get it: `cd {1} && composer install`"),
    ("PHP: 파일 목록을 못 씀 — {}", "PHP: could not write the file list — {}"),
    ("PHP 파일 {}개를 읽을 {} 를 못 돌려 PHP 선을 비웠다 — {}", "could not run {1}, needed to read {0} PHP {0:file:files}, so the PHP lines were left empty — {2}"),
    ("PHP 읽개가 실패해 PHP 선을 비웠다 — {}", "the PHP reader failed, so the PHP lines were left empty — {}"),
    ("문법 읽개: 파일 목록을 못 씀 — {}", "grammar reader: could not write the file list — {}"),
    ("파일 {}개를 읽을 {} 를 못 돌려 그 선을 비웠다 — {}", "could not run {1}, needed to read {0} {0:file:files}, so those lines were left empty — {2}"),
    ("문법 읽개가 실패해 그 선을 비웠다 — {}", "the grammar reader failed, so those lines were left empty — {}"),
    ("정의 목록: 파일 목록을 못 씀 — {}", "definitions: could not write the file list — {}"),
    ("{} 를 못 돌려 찾기 이름이 선이 닿는 정의뿐이다 — {}", "could not run {}, so search names cover only definitions that lines reach — {}"),
    ("문법 읽개가 정의 목록을 못 내 찾기 이름이 선이 닿는 정의뿐이다 — {}", "the grammar reader could not produce the definitions, so search names cover only definitions that lines reach — {}"),
    ("Rust({}): Cargo 폴더 밖을 가리키는 path 의존 {}개를 읽지 못해 그리로 가는 선이 빠질 수 있다(프로젝트 밖이거나 Cargo.toml 이 없다)", "Rust({0}): {1} path dependencies that point outside the Cargo folder could not be read (outside the project, or no Cargo.toml), so calls into them can be missing"),
    ("Rust({}): {} 를 못 돌림 — {}", "Rust({}): could not run {} — {}"),
    ("Rust({}): 문법 읽기 실패 — {}", "Rust({}): grammar read failed — {}"),
    ("Rust({}): Cargo.toml 에서 패키지를 못 찾아 그 아래 선을 비웠다", "Rust({}): no package found in Cargo.toml, so the lines below it were left empty"),
    ("Python: {} 때문에 ty 를 묻지 않았다 — 이런 설정은 저장소가 고른 프로그램을 실행시킬 수 있다", "Python: because of {}, ty was not asked — such settings can run programs that the repository picks"),
    ("Rust({}): {} 때문에 rust-analyzer 를 묻지 않고 문법 줄만 썼다 — 이런 설정은 프로그램을 실행시킬 수 있다(못 푼 지점 {}곳)", "Rust({0}): because of {1}, rust-analyzer was not asked and only the grammar lines were used — such settings can run programs ({2} unresolved {2:spot:spots})"),
    ("Rust({}): rust-analyzer{} 가 없어 문법으로 못 푼 지점 {}곳(메서드 부름 등)을 확인하지 못했다 — 받는 법: `rustup component add rust-analyzer rust-src` 뒤 PATH 에 두거나 --rust-analyzer · CODE_LANES_RUST_ANALYZER", "Rust({0}): rust-analyzer{1} is missing, so {2} {2:spot:spots} the grammar could not resolve (method calls etc.) were not checked — how to get it: run `rustup component add rust-analyzer rust-src` and put it on PATH, or use --rust-analyzer or CODE_LANES_RUST_ANALYZER"),
    ("(와 python3)", " (and python3)"),
    ("Rust({}): rust-analyzer 묻기가 실패해 문법 줄만 썼다 — {}", "Rust({}): asking rust-analyzer failed, so only the grammar lines were used — {}"),
    ("Rust({}): {} 를 못 돌려 문법 줄만 썼다 — {}", "Rust({}): could not run {}, so only the grammar lines were used — {}"),
    ("Java 파일 {}개를 읽을 java(JDK 17 이상)가 없어 Java 선을 비웠다 — --java · CODE_LANES_JAVA · JAVA_HOME 으로 알려 준다", "java (JDK 17 or newer), needed to read {0} Java {0:file:files}, is missing, so the Java lines were left empty — point to it with --java, CODE_LANES_JAVA or JAVA_HOME"),
    ("Java 파일 {}개를 읽을 readers/java 를 못 찾아 Java 선을 비웠다 — --readers 나 CODE_LANES_READERS 로 알려 준다", "readers/java, needed to read {0} Java {0:file:files}, was not found, so the Java lines were left empty — point to it with --readers or CODE_LANES_READERS"),
    ("Java: 파일 목록을 못 씀 — {}", "Java: could not write the file list — {}"),
    ("Java 파일 {}개를 읽을 {} 를 못 돌려 Java 선을 비웠다 — {}", "could not run {1}, needed to read {0} Java {0:file:files}, so the Java lines were left empty — {2}"),
    ("Java 읽개가 실패해 Java 선을 비웠다 — {}", "the Java reader failed, so the Java lines were left empty — {}"),
    ("고친 시험 파일", "edited test file"),
    ("봄 → {}", "sees → {}"),
    ("볼 수도 있음 → {}", "may see → {}"),
    ("부르는 파일 {} 의 시험", "test of caller file {}"),
    ("부르는 듯한 파일 {} 의 시험", "test of probable caller file {}"),
    ("{} 와 이름이 같은 시험(그 안의 부름은 읽지 않음)", "test with the same name as {} (calls inside it are not read)"),
    ("자료 칸 {} 을 읽는 {} 의 시험", "test of {1}, which reads data field {0}"),
    ("부르거나 읽는 파일 {}", "files that call or read: {}"),
    ("시험 파일 {}", "test files: {}"),
    ("그래프 풀기: {}", "reading the graph: {}"),
    ("{}: 도장을 못 읽음", "{}: could not read the stamp"),
    ("지도 색인", "map index"),
    ("{} — 읽개가 쓰는 메모리 {}MB 가 상한 {}MB 를 넘어 죽였다", "{0} — the reader's memory use of {1} MB went over the {2} MB limit, so it was killed"),
    ("문법 읽개가 파일 하나를 읽는 시간 윗선(파싱 기본 10초 · 파일 기본 30초, CODE_LANES_TSREAD_PARSE_MS · FILE_MS)을 넘겨 건너뛴 파일 {}개: {}", "the grammar reader skipped {0} {0:file:files} that took longer than the per-file time limit (parsing 10 s, whole file 30 s by default; CODE_LANES_TSREAD_PARSE_MS, CODE_LANES_TSREAD_FILE_MS): {1}"),
    ("문법 읽개가 읽다 죽은 파일 {}개는 건너뛰었다(지도에는 파일 원으로만 있다, 파일을 고치면 다시 읽어 본다): {}", "the grammar reader crashed on {0} {0:file:files}, so {0:it is:they are} skipped (the map keeps only a file circle, and a file is read again once it is edited): {1}"),
    // ── links.rs · refgraph.rs — 지도 자료(`_stats` 오류 · 쓰임 갈래 이름)에 늘 한국어로 들어가는 글. 사람에게 보일 때만 영어로 옮긴다
    ("없는 흐름 원: {}", "no such flow node: {}"),
    ("앞 단계로 가는 손 선: {} → {}", "hand line going to an earlier stage: {} → {}"),
    ("없는 갈래 시작 원: {} {}", "no such lane start node: {} {}"),
    ("갈래 없는 선: {} → {}", "line without a lane: {} → {}"),
    ("통과 까닭 없음: {} → {} ({})", "no reason given for passing: {} → {} ({})"),
    ("외딴 원(까닭 없음): {}", "isolated node (no reason given): {}"),
    ("근거 없는 손 선: {} → {}", "hand line without evidence: {} → {}"),
    ("선 없음", "no lines"),
    ("중간에서 시작: {}", "starts in the middle: {}"),
    ("중간에서 끝남: {}", "ends in the middle: {}"),
    ("끊어진 조각 {}", "broken piece {}"),
    ("{}: 없는 띠 {} {}", "{0}: no such band {1} {2}"),
    ("{}: {} → {} 통신 없음", "{0}: no communication {1} → {2}"),
    ("{}: 끝 {} 통신 없음", "{0}: no communication at the end {1}"),
    ("{} {}: 띠 {} · 원 {}", "{0} {1}: band {2} · nodes {3}"),
    ("갈래 시작 {}", "lane start {}"),
    ("{} {} /{}/", "{0} {1} /{2}/"),
    ("표준 인터페이스 구현(안 그림)", "standard interface implementation (not drawn)"),
    ("그 밖의 쓰임(안 그림)", "other uses (not drawn)"),
    ("{}({} · 안 그림)", "{0} ({1} · not drawn)"),
    ("값으로 넘김", "passed as a value"),
    ("받는 쪽 부름", "receiver-side call"),
    ("JSX 부품", "JSX component"),
];

/// 읽개 스크립트(readers/)가 지은 알림 — 서버 소스에는 이 글이 없다. 빠진 것은 `every_reader_script_note_has_english` 가 스크립트에서 찾는다
pub(crate) const SCRIPT_NOTES: &[(&str, &str)] = &[
    ("Rust({}): rust-analyzer 를 못 띄워 문법으로 못 푼 지점 {}곳(메서드 부름 등)을 확인하지 못했다 — {}", "Rust({0}): could not start rust-analyzer, so {1} {1:spot:spots} the grammar could not resolve (method calls etc.) were not checked — {2}"),
    ("Rust({}): rust-analyzer 가 시작하지 못해 문법으로 못 푼 지점 {}곳을 확인하지 못했다 — {}", "Rust({0}): rust-analyzer did not come up, so {1} {1:spot:spots} the grammar could not resolve were not checked — {2}"),
    ("Rust({}): rust-analyzer 가 작업 공간을 다 읽지 못했다({}, 답이 모자랄 수 있음) — {}", "Rust({}): rust-analyzer could not read the whole workspace ({}, answers may be incomplete) — {}"),
    ("Rust({}): rust-analyzer 가 {} 작업 공간을 다 읽지 못한 채 물었다(답이 모자랄 수 있음) — {}", "Rust({}): rust-analyzer was asked before it had read the whole workspace ({}; answers may be incomplete) — {}"),
    ("끝나서", "it ended"),
    ("15분 안에", "not ready within 15 minutes"),
    ("Rust({}): rust-analyzer 가 도중에 멈춰 문법으로 못 푼 지점 {}곳을 확인하지 못했다 — {}", "Rust({0}): rust-analyzer stopped halfway, so {1} {1:spot:spots} the grammar could not resolve were not checked — {2}"),
    ("Rust({}): rust-analyzer 가 지점 {}곳에 끝내 오류로 답해 그 자리 선을 놓쳤다", "Rust({0}): rust-analyzer kept answering {1} {1:spot:spots} with an error, so the lines there are missing"),
    ("Python: ty 엔진이 실패해 문법으로 못 푼 부름 {}곳(obj.m() 꼴)을 타입으로 확인하지 못했다 — {}", "Python: the ty engine failed, so {0} {0:call:calls} the grammar could not resolve (like obj.m()) were not checked by type — {1}"),
    ("Python: import 뿌리를 알아내지 못해 넣지 않았다 — {}: {}", "Python: could not work out the import roots, so none were added — {}: {}"),
    ("Python: ty 가 부름 {}곳에 끝내 오류로 답해 그 자리 선을 놓쳤다", "Python: ty kept answering {0} {0:call:calls} with an error, so the lines there are missing"),
    ("Python: ty 가 없어 문법으로 못 푼 부름 {}곳(obj.m() · self.m() 꼴)을 타입으로 확인하지 못했다(그중 프로젝트 코드로 가는 부름은 선이 빠짐) — 받는 법: {}(또는 PATH 에 ty 를 두거나 --ty · CODE_LANES_TY)", "Python: ty is missing, so {0} {0:call:calls} the grammar could not resolve (like obj.m() or self.m()) were not checked by type (lines into the project are missing for those) — how to get it: {1} (or put ty on PATH, or use --ty or CODE_LANES_TY)"),
    ("Python: 파일 {}개를 이 Python {} 로 읽지 못해 그 파일의 선을 비웠다 — {}", "Python: {0} {0:file:files} could not be read by this Python {1}, so the lines of those files were left empty — {2}"),
    ("Python: 파일 {}개를 이 Python {} 로 읽지 못해 그 파일의 선을 비웠다 — {} — 더 새 Python 을 --python 이나 CODE_LANES_PYTHON 으로 알려 준다", "Python: {0} {0:file:files} could not be read by this Python {1}, so the lines of those files were left empty — {2} — point to a newer Python with --python or CODE_LANES_PYTHON"),
    ("Python: import 뿌리를 더해 읽음 — {}", "Python: read with extra import roots — {}"),
    ("Python: import 뿌리를 더해 읽음 — {} 외 {}곳", "Python: read with extra import roots — {} and {} more"),
    ("TS({}) 가 baseUrl 을 쓴다 — TypeScript 7(tsgo)은 baseUrl 을 읽지 않아 baseUrl 로 가져온 값의 메서드 부름은 엔진이 못 풀 수 있다(paths 로 옮기면 풀림)", "TS({}) uses baseUrl — TypeScript 7 (tsgo) does not read baseUrl, so the engine may not resolve method calls on values imported through it (moving it to paths fixes that)"),
    ("GOROOT 소스가 없다 — 표준 라이브러리는 남겨 둔 타입 파일만 쓴다: {}", "no GOROOT source — only the saved type files are used for the standard library: {}"),
    ("GOROOT 소스도 남겨 둔 타입 파일도 없어 표준 라이브러리는 빈 껍데기로 푼다: {}", "neither GOROOT source nor saved type files, so the standard library is resolved as empty shells: {}"),
    ("PHP 로 읽지 못한 파일 {}개는 읽은 데까지만 썼다(예: {}) — PHP 가 아닌 코드(ASP 등)가 .php 이름으로 남았거나 문법 오류", "{0} {0:file:files} could not be read as PHP to the end and were used as far as they were read (e.g. {1}) — other code (ASP etc.) left under a .php name, or a syntax error"),
    ("PHP 읽개가 쓸 nikic/php-parser 가 없다 — 받는 법: {}", "nikic/php-parser, needed by the PHP reader, is missing — how to get it: {}"),
    // 진행 줄 — 서버 기록에만 남는다(`readers::forward_stderr` · `script_line`)
    ("Python: 파일 {} · 부름 {}(문법 {} + ty {}, 물은 곳 {} · 이름이 프로젝트에 없어 안 물음 {} · 둘 이상이라 버림 {}) · 가져오기 {} · 모호한 모듈 {} · 문법 {}초 · 모두 {}초", "Python: {0} {0:file:files} · {1} {1:call:calls} (grammar {2} + ty {3}; asked at {4} {4:spot:spots} · not asked, no such name in the project {5} · dropped, more than one answer {6}) · {7} {7:import:imports} · {8} ambiguous {8:module:modules} · grammar {9}s · total {10}s"),
    ("Python: 파일 {} · 부름 {}(문법 {} + ty {}, 물은 곳 {} · 이름이 프로젝트에 없어 안 물음 {} · 둘 이상이라 버림 {}) · 가져오기 {} · 모호한 모듈 {} · 문법 {}초 · 모두 {}초 · 다시 걸은 파일 {}", "Python: {0} {0:file:files} · {1} {1:call:calls} (grammar {2} + ty {3}; asked at {4} {4:spot:spots} · not asked, no such name in the project {5} · dropped, more than one answer {6}) · {7} {7:import:imports} · {8} ambiguous {8:module:modules} · grammar {9}s · total {10}s · {11} {11:file:files} walked again"),
    ("Java: 파일 {} · 줄 {} · {}초", "Java: {0} {0:file:files} · {1} {1:line:lines} · {2}s"),
    ("Java: 쓰기 {}초", "Java: writing {}s"),
    ("Java: 힙 줄이기 {}초", "Java: shrinking the heap {}s"),
    ("Java: 바뀐 파일 {} · 다시 분석 {} · 이름 찾기 {}초 · 분석 {}초", "Java: {0} changed {0:file:files} · {1} analysed again · finding names {2}s · analysis {3}s"),
    ("PHP 변수 include: {}줄 가운데 폴더를 얻어 후보를 찾음 {}줄 · 줄당 후보 가운데값 {} · 최대 {} · {}초", "PHP includes through a variable: {0} {0:line:lines}, candidates found by folder for {1} · candidates per line, median {2} · most {3} · {4}s"),
    ("PHP: 파일 {} · 함수 부름 {}/{} 확정 · new·정적·this {} · include 하나 {} · 못 푼 include {} · $obj->m() 못 풂 {} · {}초", "PHP: {0} {0:file:files} · function calls confirmed {1}/{2} · new, static, $this {3} · includes of one file {4} · unresolved includes {5} · unresolved $obj->m() {6} · {7}s"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_like_format() {
        let (a, b) = (3, "x");
        assert_eq!(fill("{}개 · {}", &[&a, &b]), format!("{a}개 · {b}"));
        assert_eq!(fill("{1}/{0}", &[&a, &b]), "x/3");
        assert_eq!(fill("{0} {0:file:files}", &[&1]), "1 file");
        assert_eq!(fill("{0} {0:file:files}", &[&2]), "2 files");
        assert_eq!(fill("끝 {}", &[]), "끝 ?");
        assert_eq!(fill("열림 {", &[]), "열림 {");
    }

    #[test]
    fn language_scopes_do_not_leak() {
        assert_eq!(current(), Lang::Ko, "시험 프로세스의 기본은 한국어");
        assert_eq!(with(Lang::En, current), Lang::En);
        assert_eq!(with(Lang::En, || with(Lang::Ko, current)), Lang::Ko);
        let _ = std::panic::catch_unwind(|| with(Lang::En, || panic!("멈춤")));
        assert_eq!(current(), Lang::Ko);
        assert_eq!((Lang::parse("ko"), Lang::parse(" KO_kr.UTF-8 "), Lang::parse("en"), Lang::parse("fr"), Lang::parse("")), (Some(Lang::Ko), Some(Lang::Ko), Some(Lang::En), None, None));
    }

    #[test]
    fn every_note_round_trips() {
        for (ko, en) in NOTES.iter().chain(SCRIPT_NOTES) {
            let args: Vec<String> = (0..ko.matches("{}").count()).map(|i| format!("a{i}")).collect();
            let refs: Vec<&dyn Display> = args.iter().map(|a| a as &dyn Display).collect();
            let (sentence, want) = (fill(ko, &refs), fill(en, &refs));
            assert_eq!(with(Lang::En, || note(&sentence)), Some(want), "{ko}");
            assert_eq!(with(Lang::Ko, || note(&sentence)), Some(sentence), "한국어 판은 그대로 낸다: {ko}");
        }
    }

    /// 읽개 스크립트의 알림은 여기 표를 거치지 않고 지어진다 — 소스에서 알림 글을 찾아 영어로 옮겨지는지 본다
    #[test]
    fn every_reader_script_note_has_english() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let (mut seen, mut lost) = (0, Vec::new());
        for (file, open, close) in [("rust/rasites.py", "notes.append('", "'"), ("py/pysites.py", "notes.append('", "'"), ("ts/syntax.js", "notes.push(`", "`)"), ("go/main.go", "note(fmt.Sprintln(\"", "\""), ("php/phpsites.php", "STDERR, \"알림: ", "\\n"),
            ("py/pysites.py", "return rows, notes, ('", "%s'"), ("java/JavaSites.java", "System.err.printf(\"", "%n"), ("php/phpsites.php", "STDERR, sprintf(\"", "\\n")] {
            let text = std::fs::read_to_string(dir.join(file)).unwrap();
            for piece in text.split(open).skip(1) {
                // 값 자리(%d · %s · ${…} · 이어 붙인 PHP 식)를 아무 값으로 채운다
                let mut line = piece.split(close).next().unwrap().replace("%d.%d", "3.9").replace("%d", "3").replace("%s", "x").replace("%.1f", "0.5").replace("%.2f", "0.25").replace("\\$", "$");
                while let Some((a, b)) = line.split_once("${").and_then(|(a, r)| r.split_once('}').map(|(_, b)| (a.to_string(), b.to_string()))) {
                    line = format!("{a}x{b}");
                }
                while let Some((a, b)) = line.split_once("\" . ").and_then(|(a, r)| r.split_once(" . \"").map(|(_, b)| (a.to_string(), b.to_string()))) {
                    line = format!("{a}3{b}");
                }
                if file.starts_with("go/") {
                    line.push_str(" x");
                }
                let line = line.replacen("Rust:", "Rust(.):", 1);
                seen += 1;
                if with(Lang::En, || note(&line)).is_none_or(|en| en.contains(|c| ('가'..='힣').contains(&c))) {
                    lost.push(format!("{file}: {line}"));
                }
            }
        }
        assert!(lost.is_empty(), "영어가 없는 알림:\n{}", lost.join("\n"));
        assert!(seen >= 22, "소스에서 알림을 못 찾았다: {seen}");
    }

    #[test]
    fn composed_notes_translate_piece_by_piece() {
        let what = kof("Go 파일 {}개를 읽을 code-lanes-golite 가 없어", &[&3]);
        let how = kof(" — 받는 법: {}", &[&kof("Node.js 18 이상을 깐다(--node · CODE_LANES_NODE 로 알려 줘도 된다)", &[])]);
        let all = kof("{} {} 선을 비웠다{}", &[&what, &"Go", &how]);
        let en = with(Lang::En, || note(&all)).expect("옮김");
        assert_eq!(en, "code-lanes-golite, needed to read 3 Go files, is missing, so the Go lines were left empty — how to get it: install Node.js 18 or newer (or point to it with --node or CODE_LANES_NODE)");
        // 값 자리에 든 저장소 글(한글 이름)은 그대로 둔다
        let path = kof("{}: 폴더가 아니다", &[&"/내/저장소"]);
        assert_eq!(with(Lang::En, || note(&path)).as_deref(), Some("/내/저장소: not a folder"));
        // 어느 열쇠에도 안 맞는 글은 None, ASCII 글은 그대로
        assert_eq!(with(Lang::En, || note("아무 열쇠에도 안 맞는 글")), None);
        assert_eq!(with(Lang::En, || note("limit 10")).as_deref(), Some("limit 10"));
    }

    /// 보통 알림(값이 짧은 글 · 한글 경로 · 다른 알림)은 걸음 윗선에 한참 못 미치고, 윗선이 없을 때와 같은 글로 옮겨진다
    #[test]
    fn ordinary_notes_stay_far_below_the_step_limit() {
        let keys: Vec<&str> = NOTES.iter().chain(SCRIPT_NOTES).map(|(ko, _)| *ko).collect();
        let nested = kof("{} — 읽개가 쓰는 메모리 {}MB 가 상한 {}MB 를 넘어 죽였다", &[&"문법 읽개", &9000, &8192]);
        let mut most = (0, String::new());
        for key in keys {
            let holes = key.matches("{}").count();
            let error = "cannot open file \"src/a b.py\": Permission denied (os error 13) — line 3: expected one of `;` or `}` · help: try again / see the log ".repeat(3);
            let long = "src/소스/한글 폴더/이름.ts: 구문 오류 (12, 3) — 닫는 괄호가 없다 · 다음 줄\n".repeat(45);
            let plain = ["a1", "소스/한글 이름.py", "TypeScript 읽개의 node"].map(|v| vec![v; holes]);
            // 긴 오류 글 · 다른 알림은 자리 하나에 낀다
            let one = (0..holes).flat_map(|at| [nested.as_str(), error.as_str(), long.as_str()].map(|v| { let mut a = vec!["a1"; holes]; a[at] = v; a }));
            for args in plain.into_iter().chain(one) {
                let refs: Vec<&dyn Display> = args.iter().map(|a| a as &dyn Display).collect();
                let text = fill(key, &refs);
                let free = Cell::new(usize::MAX);
                let (out, _, hit) = translate(&text, 0, &free, &mut Seen::new());
                let used = usize::MAX - free.get();
                if !text.is_ascii() {
                    assert_eq!(with(Lang::En, || note(&text)), hit.then_some(out), "{text}");
                }
                if used > most.0 {
                    most = (used, text);
                }
            }
        }
        eprintln!("가장 많이 쓴 걸음 {} · {}", most.0, most.1.chars().take(120).collect::<String>());
        assert!(most.0 * 4 < STEPS, "{most:?}");
    }

    /// 가르는 자리가 아주 많은 긴 글(저장소의 경로 · 오류 글이 알림에 그대로 낀다)도 곧 끝난다
    #[test]
    fn long_notes_with_many_separators_translate_quickly() {
        // 이 줄기가 쓴 CPU 시간 — 벽시계로 재면 기계가 바쁜 만큼 늘어난다
        let spent = || {
            let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
            // SAFETY: t 는 쓸 자리 하나다
            unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) };
            std::time::Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
        };
        let mut worst = Vec::new();
        for (key, _) in NOTES.iter().chain(SCRIPT_NOTES) {
            let holes: Vec<&str> = key.split("{}").collect();
            if holes.len() < 3 {
                continue;
            }
            // 가운데 글을 여러 번 되풀이하고 마지막 가운데 글만 빠뜨린다 — 거의 다 맞다가 끝에서 어긋난다
            let mids = &holes[1..holes.len() - 1];
            for keep in [mids.len() - 1, mids.len()] {
                let text = format!("{}{}{}", holes[0], mids[..keep].iter().map(|m| format!("가{m}").repeat(40)).collect::<String>(), holes[holes.len() - 1]);
                let clock = spent();
                let _ = with(Lang::En, || note(&text));
                worst.push((spent() - clock, text.len(), *key));
            }
        }
        for text in [" ".repeat(60).replace(' ', "가 "), "가 · 나: 다 — ".repeat(30), "폴더/가 나 · 다(라)/".repeat(30)] {
            let clock = spent();
            let _ = with(Lang::En, || note(&text));
            worst.push((spent() - clock, text.len(), "plain"));
        }
        worst.sort_by_key(|w| std::cmp::Reverse(w.0));
        for w in worst.iter().take(6) {
            eprintln!("{:?} · {} bytes · {}", w.0, w.1, w.2);
        }
        assert!(worst[0].0 < std::time::Duration::from_millis(300), "{:?}", worst[0]);
    }

    #[test]
    fn cuts_pieces_between_holes() {
        let all = |key: &str, text: &'static str| cuts(key, text, &Cell::new(STEPS));
        assert_eq!(all("{} 파일 {}개", "Go 파일 3개"), [vec!["Go", "3"]]);
        assert_eq!(all("{} 끝", "앞 끝 끝"), [vec!["앞 끝"]]);
        assert_eq!(all("앞 {}", "앞 뒤"), [vec!["뒤"]]);
        assert!(all("앞 {}", "옆 뒤").is_empty());
        assert_eq!(all("정확히", "정확히"), [Vec::<&str>::new()]);
        assert!(all("정확히", "정확히 아님").is_empty());
        // 가르는 곳이 여럿이면 모두 낸다
        assert_eq!(all("{} {}", "a b c"), [vec!["a", "b c"], vec!["a b", "c"]]);
        // 끝까지 갈 수 없는 길을 미리 거르는 것은 걸음만 줄인다 — 모든 자리를 다 대어 본 것과 같은 답, 같은 차례
        fn slow<'a>(mids: &[&str], text: &'a str) -> Vec<Vec<&'a str>> {
            let Some((piece, more)) = mids.split_first() else { return vec![vec![text]] };
            text.match_indices(piece).flat_map(|(at, _)| slow(more, &text[at + piece.len()..]).into_iter().map(move |rest| [vec![&text[..at]], rest].concat())).collect()
        }
        let mut n = 7usize;
        let mut pick = |of: usize| { n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (n >> 33) % of };
        let mut many = 0;
        for _ in 0..4000 {
            let mids: Vec<&str> = (0..pick(4)).map(|_| ["가", "나", " ", "가 ", "가가", ""][pick(6)]).collect();
            let text: String = (0..pick(9)).map(|_| ["가", "나", " ", "x"][pick(4)]).collect();
            let mut want = slow(&mids, &text);
            many += usize::from(want.len() > 1);
            want.truncate(24);
            let key = format!("{{}}{}", mids.iter().map(|m| format!("{m}{{}}")).collect::<String>());
            assert_eq!(cuts(&key, &text, &Cell::new(usize::MAX)), want, "{key} · {text}");
        }
        assert!(many > 300, "{many}");
    }
}
