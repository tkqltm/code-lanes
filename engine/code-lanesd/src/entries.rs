//! 들머리 후보 — `code-lanes map brief` 의 목록. 프로그램을 시작하는 줄이 든 파일(남이 불러도), 아무도 안 부르는 파일, 이름만 들머리 같은 파일 차례.
//! 시험 · 개발용 코드는 뒤로 물린다: 부르는 이가 없어 어느 목록에서든 맨 앞을 차지하고, 정작 서버의 들머리를 가린다.
use crate::draft::{dev_code, s, skipped, BUILD_RE};
use crate::links::{par_map, CodePair};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

/// 이름만으로 시작점일 법한 파일 — 다시 내보내기만 하는 파일(`index.ts` · `lib.rs`)은 부름이 없어 달리는 안 잡힌다
const NAMES: [&str; 12] = ["main", "index", "app", "cli", "server", "lib", "mod", "manage", "program", "__main__", "__init__", "wsgi"];
/// 갈래마다 보여 줄 수 — 시작하는 줄이 있는 것 · 아무도 안 부르는 것 · 이름뿐인 것 · 시험 · 개발용
const SHOWN: [usize; 4] = [14, 12, 6, 5];
/// 이보다 큰 파일은 사람이 쓴 들머리가 아니다
const READ_MAX: u64 = 1 << 20;
/// 닿는 파일을 셀 후보 수 — 들머리가 수천인 저장소에서 답이 늦지 않게
const WALKED: usize = 400;

const LISTENS: &str = "listens on a port";
/// (확장자, 프로그램을 시작하는 줄, 보여 줄 까닭)
const STARTS: [(&[&str], &str, &str); 12] = [
    (&["go"], r"(?m)^func main\(\)", "func main"),
    (&["py"], r#"(?m)^if\s+__name__\s*==\s*["']__main__["']"#, "runs as a script"),
    // 웹 서버(gunicorn · uvicorn …)가 이름으로 집어 드는 것 — 파일 안에는 띄우는 줄이 없다
    (&["py"], r"(?m)^(?:def application\(|application\s*=|\w+\s*(?::[^=\n]+)?=\s*(?:\w+\.)?(?:(?:Flask|FastAPI|Starlette|Quart|Sanic|Bottle)|(?:create|make|build)_app(?:lication)?)\()", "web application object"),
    (&["rs"], r"(?m)^(?:pub )?(?:async )?fn main\(", "fn main"),
    (&["java"], r"\bstatic\s+(?:final\s+)?(?:public\s+)?void\s+main\s*\(", "static main"),
    (&["kt"], r"(?m)^\s*(?:@JvmStatic\s+)?(?:suspend\s+)?fun\s+main\s*\(", "fun main"),
    (&["cs"], r"\bstatic\s+(?:async\s+)?(?:void|int|Task(?:<int>)?)\s+Main\s*\(", "static Main"),
    (&["js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx"], r"(?m)^[^\n/*]*\.listen\(\s*[^)\n]*(?i:port|\b\d{2,5}\b|env\.)", LISTENS),
    (&["c", "cc", "cpp", "cxx", "m", "mm"], r"(?m)^(?:int|void|auto)\s+main\s*\(", "main()"),
    (&["rb"], r"(?m)^if\s+(?:__FILE__\s*==\s*\$(?:0|PROGRAM_NAME)|\$(?:0|PROGRAM_NAME)\s*==\s*__FILE__)", "runs as a script"),
    (&["swift", "scala"], r"(?m)^@main\b|\bdef\s+main\s*\(\s*args|\bextends\s+App\b", "main"),
    (&["dart"], r"(?m)^(?:Future<void>\s+|void\s+)?main\s*\(", "main()"),
];

const JS: [&str; 10] = ["js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "vue", "svelte"];
const JVM: [&str; 4] = ["java", "kt", "scala", "groovy"];
/// (확장자, 스스로 도는 일을 거는 줄) — 첫 묶음이 거는 말, 둘째가 돌게 될 함수(적혀 있을 때만)
const LOOPS: [(&[&str], &str); 20] = [
    (&["py"], r"\b(\w*[Tt]hread\w*|[Tt]imer)\(\s*(?:[^()]*?,\s*)?(?:target|function)\s*=\s*([\w.]+)"),
    (&["py"], r"\b(Timer)\(\s*[\w.*]+\s*,\s*([\w.]+)"),
    (&["py"], r"\.(add_job|add_periodic_task)\(\s*([\w.]+)?"),
    (&["py"], r"\basyncio\.(create_task|ensure_future)\(\s*([\w.]+)"),
    (&["py"], r"(?m)^[ \t]*@(?:\w+\.)*(shared_task|periodic_task|repeat_every|scheduled_job|(?:celery|app|celery_app)\.task)\b[^\n]*\n(?:[ \t]*@[^\n]*\n)*[ \t]*(?:async\s+)?def\s+(\w+)"),
    (&JS, r"\b(setInterval)\(\s*(?:([\w$.]+)\s*,)?"),
    // 손잡이를 쥐고 이름 있는 함수를 거는 것 — 돌 때마다 저를 다시 거는 일에 쓴다. 그냥 미루는 setTimeout(() => …) 은 화면마다 있다
    (&JS, r"=\s*(setTimeout)\(\s*([\w$.]+)\s*,"),
    (&JS, r"\b(cron\.schedule|scheduleJob)\("),
    (&JS, r"\bnew\s+(Cron|CronJob|Worker)\("),
    (&JS, r"(?m)^\s*@(Cron|Interval)\("),
    (&["go"], r"\btime\.(NewTicker|Tick|AfterFunc)\("),
    (&["go"], r"\.(AddFunc)\("),
    (&["rs"], r"\b(thread::spawn)\(\s*([a-z][\w:]*\s*[,)])?"),
    (&["rs"], r"\b(time::interval(?:_at)?)\("),
    (&JVM, r"(?m)^\s*@(Scheduled)\b[^\n]*\n(?:\s*@[^\n]*\n)*[^\n(=]*?(\w+)\s*\("),
    (&JVM, r"\.(scheduleAtFixedRate|scheduleWithFixedDelay)\("),
    (&["cs"], r"(?::|,)\s*(BackgroundService|IHostedService)\b|\bRecurringJob\.(AddOrUpdate)\b"),
    (&["rb"], r"\binclude\s+(Sidekiq::(?:Worker|Job))\b|\b(Thread\.new)\b"),
    (&["php"], r"(?:\$schedule->|\bSchedule::)(command|job|call|exec)\("),
    (&["ex", "exs"], r"\b(Process\.send_after|:timer\.send_interval)\("),
];
/// 스스로 도는 일 — 보여 줄 파일 수 · 파일마다 보여 줄 자리 수
const LOOP_FILES: usize = 10;
const LOOP_PLACES: usize = 4;

/// 묻는 이 없이 도는 일을 거는 자리들 — "도는 함수:줄". 부름을 따라가는 목록에는 안 보인다: 거는 줄은 함수를 부르지 않고 이름만 넘긴다
fn loops<'a>(f: &str, table: &[(&[&str], Regex)], text: impl Fn() -> Option<&'a str>) -> Vec<String> {
    let Some((_, ext)) = base(f).rsplit_once('.') else { return Vec::new() };
    let mine: Vec<_> = table.iter().filter(|x| x.0.contains(&ext)).collect();
    if mine.is_empty() {
        return Vec::new();
    }
    let Some(text) = text() else { return Vec::new() };
    let mut found: Vec<(usize, String)> = Vec::new();
    let mut ends: Vec<usize> = Vec::new(); // 줄이 끝나는 자리들 — 거는 줄이 수만인 파일에서 자리마다 처음부터 줄을 세지 않게 한 번만 센다
    for c in mine.iter().flat_map(|x| x.1.captures_iter(text)) {
        let Some(at) = c.get(1).or(c.get(2)) else { continue };
        if ends.is_empty() {
            ends = text.match_indices('\n').map(|x| x.0).chain([text.len()]).collect();
        }
        let row = ends.partition_point(|&end| end < at.start());
        let begin = if row == 0 { 0 } else { ends[row - 1] + 1 };
        let line = text[begin..ends[row]].trim_start();
        // 주석 · 그런 이름의 함수를 정의하는 줄은 거는 줄이 아니다
        if ["//", "#", "*", "/*", "def ", "async def "].iter().any(|p| line.starts_with(p)) {
            continue;
        }
        let no = row + 1;
        let runs = c.get(2).filter(|r| r.start() != at.start()).map(|r| r.as_str().trim_end_matches([' ', ',', ')'])).filter(|r| !r.is_empty());
        found.push((no, format!("{}:{no}", runs.unwrap_or(at.as_str()))));
    }
    found.sort();
    found.dedup_by_key(|x| x.0);
    found.into_iter().map(|x| x.1).collect()
}

fn base(f: &str) -> &str {
    f.rsplit('/').next().unwrap_or(f)
}

fn folder(f: &str) -> &str {
    f.rsplit_once('/').map_or("", |x| x.0)
}

/// 프로그램을 시작하는 파일인가 — 글을 읽어 까닭을 적는다
fn begins<'a>(f: &str, starts: &[(&[&str], Option<Regex>, &'static str)], text: impl Fn() -> Option<&'a str>) -> Option<&'static str> {
    let name = base(f);
    let (_, ext) = name.rsplit_once('.')?;
    let mine: Vec<_> = starts.iter().filter(|x| x.0.contains(&ext)).collect();
    if mine.is_empty() {
        return None;
    }
    if name == "__main__.py" {
        return Some("runs with python -m");
    }
    // build.rs · examples/ 의 fn main 은 이 프로그램의 것이 아니다
    let inner = f.rsplit("src/").next().unwrap_or("");
    if ext == "rs" && !(f.contains("src/") && (inner == "main.rs" || inner.starts_with("bin/"))) {
        return None;
    }
    let text = text()?;
    // 꾸러미 이름이 main 이 아닌 func main 은 실행 파일이 아니다
    if ext == "go" && !text.lines().any(|l| l.trim_end() == "package main" || l.starts_with("package main ")) {
        return None;
    }
    mine.iter().find(|x| x.1.as_ref().is_some_and(|re| re.is_match(text))).map(|x| x.2)
}

/// 화면(html)이 불러오는 저장소의 스크립트 — 브라우저에서 도는 프로그램은 여기서 시작한다. 여럿이면 마지막 것(앞의 것은 거의 라이브러리다)
fn loaded<'a>(root: &str, page: &str, script: &Regex, known: &BTreeSet<&'a str>) -> Option<&'a str> {
    if std::fs::metadata(Path::new(root).join(page)).ok()?.len() > READ_MAX {
        return None;
    }
    let text = crate::links::read(root, page)?;
    let find = |src: &str| {
        let src = src.trim_start_matches("./").trim_start_matches('/');
        let full = if folder(page).is_empty() { src.to_string() } else { format!("{}/{src}", folder(page)) };
        known.get(full.as_str()).copied()
    };
    script.captures_iter(&text).filter_map(|c| find(&c[1])).last()
}

/// package.json 이 시작으로 적은 파일 — bin · main 과, 띄우는 스크립트(start · dev …)의 명령에 나오는 파일.
/// 파일을 안 적고 도구만 부르면(`vite`) 그 도구의 설정 파일(`vite.config.*`)이 시작하는 자리다
fn declared<'a>(root: &str, manifest: &str, known: &BTreeSet<&'a str>) -> Vec<(&'a str, String)> {
    let Some(conf) = crate::links::read(root, manifest).and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return Vec::new() };
    let at = folder(manifest);
    let find = |path: &str| -> Option<&'a str> {
        let path = path.trim_matches(['"', '\'']).trim_start_matches("./");
        let full = if at.is_empty() { path.to_string() } else { format!("{at}/{path}") };
        known.get(full.as_str()).copied()
    };
    let mut out = Vec::new();
    let bins = conf["bin"].as_object().into_iter().flatten().map(|x| s(x.1)).chain(conf["bin"].as_str());
    out.extend(bins.filter_map(&find).map(|f| (f, "package.json bin".to_string())));
    out.extend(conf["main"].as_str().and_then(&find).map(|f| (f, "package.json main".to_string())));
    let runs = |name: &str| ["start", "dev", "serve", "server", "develop", "worker", "daemon"].contains(&name.split([':', '-', '.']).next().unwrap_or(""));
    for (name, line) in conf["scripts"].as_object().into_iter().flatten().filter(|x| runs(x.0)) {
        let words: Vec<&str> = s(line).split([' ', '=']).filter(|w| !w.is_empty()).collect();
        let mut hit: Vec<&str> = words.iter().filter_map(|w| find(w)).collect();
        if hit.is_empty() {
            hit.extend(known.iter().filter(|f| folder(f) == at && words.iter().any(|w| base(f).strip_prefix(w).is_some_and(|r| r.starts_with(".config.")))));
        }
        out.extend(hit.into_iter().map(|f| (f, format!("package.json script {name:?}"))));
    }
    out
}

/// 파일 → 그 파일이 부르는(또는 그 파일을 부르는) 파일들
type Calls<'a> = HashMap<&'a str, BTreeSet<&'a str>>;

/// 부름을 따라가면 닿는 파일 수 — 이름이 같은 main 여럿 가운데 진짜 프로그램은 닿는 것이 많다
fn reach(from: &str, calls: &Calls) -> usize {
    let (mut seen, mut todo) = (HashSet::from([from]), vec![from]);
    while let Some(at) = todo.pop() {
        todo.extend(calls.get(at).into_iter().flatten().filter(|n| seen.insert(**n)));
    }
    seen.len() - 1
}

/// 목록 글. files = 읽개가 읽는 파일, unread = 읽지 않는 파일(package.json 이 어느 쪽에든 있다), kept = 시험 · 빌드 선언을 뺀 것
pub(crate) fn listed(root: &str, files: &[String], unread: &[String], kept: &BTreeSet<&str>, pairs: &[CodePair]) -> String {
    let build = Regex::new(BUILD_RE).ok();
    let to_kept: HashSet<&str> = pairs.iter().filter(|(a, b, _)| a != b && kept.contains(b.as_str())).map(|(a, ..)| a.as_str()).collect();
    // 빌드 설정으로 빼 둔 파일도 저장소의 코드를 부르면 프로그램을 띄우는 자리일 수 있다
    let script = |f: &str| STARTS.iter().any(|x| x.2 == LISTENS && base(f).rsplit_once('.').is_some_and(|(_, ext)| x.0.contains(&ext)));
    let known: BTreeSet<&str> = kept.iter().copied().chain(files.iter().map(String::as_str).filter(|f| skipped(build.as_ref(), f) && script(f) && to_kept.contains(f))).collect();
    let (mut calls, mut callers) = (Calls::new(), Calls::new());
    for (a, b, _) in pairs.iter().filter(|(a, b, _)| a != b && known.contains(a.as_str()) && known.contains(b.as_str())) {
        calls.entry(a).or_default().insert(b);
        callers.entry(b).or_default().insert(a);
    }
    let starts: Vec<(&[&str], Option<Regex>, &'static str)> = STARTS.iter().map(|(exts, re, why)| (*exts, Regex::new(re).ok(), *why)).collect();
    let all: Vec<&str> = known.iter().copied().collect();
    // 낱말 끝은 영문자로만 본다 — 온 글자로 보면 한글 · 그림 글자가 든 파일에서 스무 배쯤 느리다(재어 봄: 파이썬 130개에 197ms, 이렇게 10ms)
    let table: Vec<(&[&str], Regex)> = LOOPS.iter().filter_map(|(exts, re)| Some((*exts, Regex::new(&re.replace(r"\b", r"(?-u:\b)")).ok()?))).collect();
    let mut why: HashMap<&str, String> = HashMap::new();
    let mut alone: Vec<(&str, Vec<String>)> = Vec::new();
    for (f, (how, runs)) in all.iter().zip(par_map(&all, |f| {
        // 두 물음이 같은 글을 본다 — 볼 까닭이 있을 때 한 번만 읽는다
        let kept = std::cell::OnceCell::new();
        let text = || kept.get_or_init(|| std::fs::metadata(Path::new(root).join(f)).ok().filter(|m| m.len() <= READ_MAX).and_then(|_| crate::links::read(root, f))).as_deref();
        (begins(f, &starts, text), if dev_code(f) { Vec::new() } else { loops(f, &table, text) })
    })) {
        why.extend(how.map(|w| (*f, w.to_string())));
        alone.extend((!runs.is_empty()).then_some((*f, runs)));
    }
    for manifest in files.iter().chain(unread).filter(|f| base(f) == "package.json" && !dev_code(f)) {
        for (f, how) in declared(root, manifest, &known) {
            why.entry(f).or_insert(how);
        }
    }
    if let Ok(script) = Regex::new(r#"(?i)<script\b[^>]*\bsrc\s*=\s*["']([^"'?#]+)"#) {
        let mut pages: Vec<&String> = files.iter().chain(unread).filter(|f| (f.ends_with(".html") || f.ends_with(".htm")) && !dev_code(f)).collect();
        pages.sort_by_key(|f| (f.matches('/').count(), *f));
        pages.truncate(WALKED);
        for (page, f) in pages.iter().zip(par_map(&pages, |f| loaded(root, f, &script, &known))) {
            if let Some(f) = f {
                why.entry(f).or_insert_with(|| format!("loaded by {page}"));
            }
        }
    }
    let stem = |f: &str| base(f).split('.').next().unwrap_or("").to_ascii_lowercase();
    let depth = |f: &str| f.matches('/').count();
    // 꾸러미마다 있는 이름(`__init__` · `mod`)은 맨 바깥 것만 — 스무 줄이 다 그것으로 차지 않게
    let outer: HashMap<String, usize> = known.iter().fold(HashMap::new(), |mut m, f| {
        let least = m.entry(stem(f)).or_insert(usize::MAX);
        *least = depth(f).min(*least);
        m
    });
    let wired = |f: &str| calls.contains_key(f) || callers.contains_key(f);
    let named = |f: &str| {
        let name = stem(f);
        NAMES.contains(&name.as_str()) && !f.ends_with("css") && (!["__init__", "mod"].contains(&name.as_str()) || outer.get(&name) == Some(&depth(f)) && wired(f))
    };
    let mut tiers: [Vec<&str>; 4] = Default::default();
    for f in &known {
        let alone = !callers.contains_key(f) && calls.contains_key(f);
        let tier = match (why.contains_key(f), alone) {
            (starts, alone) if (starts || alone) && dev_code(f) => 3,
            (true, _) => 0,
            (_, true) => 1,
            _ if named(f) && !dev_code(f) => 2,
            _ => continue,
        };
        tiers[tier].push(f);
    }
    let mut left = WALKED;
    let mut out = String::new();
    // 저장소가 통째로 본보기 · 도구이면 그것이 곧 프로그램이다
    let only_dev = tiers[..3].iter().all(Vec::is_empty);
    for (k, tier) in tiers.iter().enumerate() {
        let direct = |f: &str| calls.get(f).map_or(0, BTreeSet::len);
        let mut rows: Vec<(usize, &str)> = tier.iter().map(|f| (direct(f), *f)).collect();
        rows.sort_by_key(|(n, f)| (std::cmp::Reverse(*n), depth(f), *f));
        for row in rows.iter_mut().take(left) {
            row.0 = reach(row.1, &calls);
        }
        left = left.saturating_sub(rows.len());
        rows.sort_by_key(|(n, f)| (std::cmp::Reverse(*n), depth(f), *f));
        let more = rows.len().saturating_sub(SHOWN[k]);
        rows.truncate(SHOWN[k]);
        if k == 3 && !only_dev {
            if !rows.is_empty() {
                let more = if more > 0 { format!(", +{more} more") } else { String::new() };
                out += &format!("- (test and developer code that starts by itself: {}{more})\n", rows.iter().map(|x| x.1).collect::<Vec<_>>().join(", "));
            }
            continue;
        }
        for (n, f) in rows {
            let how = why.get(f).map_or(if k == 1 { "nobody calls it" } else { "only named like an entry" }, String::as_str);
            out += &format!("- {f}: {how}, calls {}, reaches {n}\n", direct(f));
        }
        if more > 0 {
            out += &format!("- and {more} more like these\n");
        }
    }
    if out.is_empty() {
        out = "- none found: look for the function the README shows first\n".into();
    }
    // 많이 부르는 파일의 타이머가 프로그램의 큰 일이다. 화면의 타이머(껌벅임 · 되묻기)는 그런 때가 드물어 뒤에 둔다
    alone.sort_by_cached_key(|(f, _)| (crate::draft::is_screen(f), std::cmp::Reverse(calls.get(f).map_or(0, BTreeSet::len)), depth(f), *f));
    let mut jobs = String::new();
    for (f, got) in alone.iter().take(LOOP_FILES) {
        let more = if got.len() > LOOP_PLACES { format!(", +{} more", got.len() - LOOP_PLACES) } else { String::new() };
        jobs += &format!("- {f}: {}{more}\n", got[..got.len().min(LOOP_PLACES)].join(", "));
    }
    if alone.len() > LOOP_FILES {
        jobs += &format!("- and {} more files like these\n", alone.len() - LOOP_FILES);
    }
    if !jobs.is_empty() {
        jobs.insert_str(0, "\n## Background work (lines that start a timer, a schedule or a thread, as what-runs:line; a job that nobody asks for begins at one of these)\n");
    }
    format!("\n## Entry candidates (where a run may begin: files that start a program, then files nobody calls, then files only named like an entry; calls = files it calls itself, reaches = files it leads to in all)\n{out}{jobs}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 파일(길, 글) · 부름으로 저장소를 만들어 목록을 낸다
    fn list(tag: &str, files: &[(&str, &str)], calls: &[(&str, &str)]) -> Vec<String> {
        let d = std::env::temp_dir().join(format!("code-lanes-entries-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for (f, text) in files {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), text).unwrap();
        }
        let names: Vec<String> = files.iter().map(|f| f.0.to_string()).collect();
        let build = Regex::new(BUILD_RE).unwrap();
        let kept: BTreeSet<&str> = names.iter().map(String::as_str).filter(|f| !build.is_match(f)).collect();
        let pairs: Vec<CodePair> = calls.iter().map(|(a, b)| (a.to_string(), b.to_string(), Some(1))).collect();
        let text = listed(d.to_str().unwrap(), &names, &[], &kept, &pairs);
        let _ = std::fs::remove_dir_all(&d);
        text.lines().skip(2).map(String::from).collect()
    }

    /// 언어마다 프로그램을 시작하는 줄 — 남이 불러도 앞에 선다. 비슷하지만 시작이 아닌 것은 빠진다
    #[test]
    fn a_file_that_starts_a_program_comes_first_even_if_others_call_it() {
        let starts = [
            ("cmd/app/run.go", "package main\n\nfunc main() {\n}\n", "func main"),
            ("tool.py", "def f(): pass\nif __name__ == '__main__':\n    f()\n", "runs as a script"),
            ("pkg/__main__.py", "f()\n", "runs with python -m"),
            ("crates/a/src/main.rs", "fn main() {}\n", "fn main"),
            ("crates/a/src/bin/b.rs", "#[tokio::main]\nasync fn main() {}\n", "fn main"),
            ("A.java", "class A { public static void main(String[] a) {} }\n", "static main"),
            ("B.kt", "fun main(args: Array<String>) {}\n", "fun main"),
            ("C.cs", "class C { static async Task Main(string[] a) {} }\n", "static Main"),
            ("gateway/app.py", "from flask import Flask\n\napp = Flask(__name__)\n", "web application object"),
            ("gateway/made.py", "def create_app():\n    app = Flask(__name__)\n    return app\n\n\napp = create_app()\n", "web application object"),
            ("web/wsgi.py", "def application(environ, start_response):\n    pass\n", "web application object"),
            ("web/boot.ts", "const app = x();\napp.listen(PORT, () => log());\n", "listens on a port"),
        ];
        for (f, text, why) in starts {
            let got = list("start", &[("z.none", ""), (f, text), ("a.none", ""), ("b.none", "")], &[("a.none", "b.none"), ("a.none", f)]);
            assert!(got[0].starts_with(&format!("- {f}: {why}, calls 0")) && got[1].starts_with("- a.none: nobody calls it, calls 2, reaches 2"), "{f}: {got:?}");
        }
        for (f, text) in [("lib/x.go", "package lib\n\nfunc main() {\n}\n"), ("examples.rs", "fn main() {}\n"), ("web/say.ts", "// app.listen(PORT)\nevents.listen('close', stop);\n")] {
            let got = list("not", &[(f, text), ("a.none", "")], &[("a.none", f)]);
            assert!(!got.iter().any(|l| l.contains(f)), "{f}: {got:?}");
        }
    }

    /// 거는 줄이 수만인 1MB 파일 — 자리마다 처음부터 줄을 세면 파일 하나에 몇 분이 걸린다
    #[test]
    fn a_file_full_of_loops_does_not_hold_the_answer() {
        let text = format!("{}{}", "new Worker(\n".repeat(20_000), "\n".repeat(700_000));
        let table = vec![(&JS[..], Regex::new(r"\bnew\s+(Cron|CronJob|Worker)\(").unwrap())];
        let begun = std::time::Instant::now();
        let got = loops("w.js", &table, || Some(&text));
        assert!(got.len() == 20_000 && got[0] == "Worker:1" && got[19_999] == "Worker:20000", "{} {:?}", got.len(), got.first());
        assert!(begun.elapsed().as_secs() < 5, "{:?}", begun.elapsed());
        assert_eq!(loops("w.js", &table, || Some("a\n// new Worker(\n  new Worker(x)")), ["Worker:3"]);
    }

    /// 스스로 도는 일 — 거는 줄은 함수를 부르지 않아 부름을 따라가는 목록에 없다. 주석 · 정의 · 시험 · 개발용 코드는 뺀다
    #[test]
    fn background_work_is_listed_with_what_it_runs() {
        let files = [
            ("app/boot.py", "import threading\n# Thread(target=old)\ndef start_thread(target=None): pass\nt = start_supervised_thread(\n    target=check_due_pages,\n    name='x')\nthreading.Timer(30, sweep).start()\n@shared_task(bind=True)\ndef send_mail(self):\n    pass\n"),
            ("srv/beat.js", "this.beat = setTimeout(safeBeat, ms);\nsetTimeout(() => close(), 10);\nsetInterval(check, 1000);\nsetInterval(() => {\n}, 5);\nconst job = new Cron('* * * * *', run);\n"),
            ("srv/tick.go", "package srv\nfunc f() {\n\tt := time.NewTicker(time.Second)\n}\n"),
            ("srv/Clean.java", "class Clean {\n  @Scheduled(fixedRate = 5)\n  public void purge() {}\n}\n"),
            ("srv/Loop.cs", "class Loop : BackgroundService {}\n"),
            ("ui/Page.vue", "<script>setInterval(blink, 5)</script>\n"),
            ("examples/demo.js", "setInterval(demo, 5)\n"),
            ("srv/plain.py", "def target(): pass\nrun(target=1)\n"),
        ];
        let got = list("loops", &files, &[("srv/tick.go", "srv/beat.js")]);
        let from = got.iter().position(|l| l.starts_with("## Background work")).unwrap();
        assert_eq!(got[from + 1..], ["- srv/tick.go: NewTicker:3", "- app/boot.py: check_due_pages:4, sweep:7, send_mail:8", "- srv/Clean.java: purge:2", "- srv/Loop.cs: BackgroundService:1",
            "- srv/beat.js: safeBeat:1, check:3, setInterval:4, Cron:6", "- ui/Page.vue: blink:1"], "{got:?}");
        assert!(!list("no-loops", &[("a.py", "x = 1\n")], &[]).iter().any(|l| l.contains("Background")));
        // 규칙마다 한 줄씩 — 식이 어긋난 규칙은 말없이 죽는다
        let each = [
            ("a.py", "s.add_job(sweep, 'cron')", "sweep:1"), ("a.py", "asyncio.create_task(pump())", "pump:1"), ("a.py", "@app.task\ndef mail(): pass", "mail:1"), ("a.py", "Timer(5, sweep)", "sweep:1"),
            ("a.ts", "cron.schedule('* * * * *', run)", "cron.schedule:1"), ("a.ts", "@Cron('5 * * * *')", "Cron:1"), ("a.ts", "new Worker('w.js')", "Worker:1"),
            ("a.go", "\ttime.AfterFunc(d, f)", "AfterFunc:1"), ("a.go", "\tc.AddFunc(\"@daily\", f)", "AddFunc:1"), ("a.rs", "std::thread::spawn(watch)", "watch:1"), ("a.rs", "tokio::time::interval(d)", "time::interval:1"),
            ("a.java", "pool.scheduleAtFixedRate(r, 0, 5, S)", "scheduleAtFixedRate:1"), ("a.cs", "RecurringJob.AddOrUpdate(x)", "AddOrUpdate:1"), ("a.rb", "include Sidekiq::Worker", "Sidekiq::Worker:1"), ("a.rb", "Thread.new { go }", "Thread.new:1"),
            ("a.php", "$schedule->command('x')", "command:1"), ("a.ex", "Process.send_after(self(), :go, 5)", "Process.send_after:1"),
        ];
        for (f, text, want) in each {
            assert!(list("each-loop", &[(f, text)], &[]).contains(&format!("- {f}: {want}")), "{f} {text}");
        }
    }

    /// package.json 이 적은 시작 — bin · main · 띄우는 스크립트. 도구만 부르는 스크립트는 그 도구의 설정 파일이 시작하는 자리다
    #[test]
    fn package_json_names_the_entries() {
        let manifest = r#"{"bin": {"x": "./bin/x.js"}, "main": "lib/api.js", "scripts": {"dev": "vite --host", "start:worker": "node jobs/worker.js", "test": "node check.js"}}"#;
        let files = [("ui/package.json", manifest), ("ui/bin/x.js", ""), ("ui/lib/api.js", ""), ("ui/jobs/worker.js", ""), ("ui/check.js", ""), ("ui/vite.config.mjs", ""), ("ui/server.js", "")];
        let got = list("package", &files, &[("ui/vite.config.mjs", "ui/server.js"), ("ui/server.js", "ui/lib/api.js"), ("ui/lib/api.js", "ui/check.js")]).join("\n");
        for want in ["- ui/vite.config.mjs: package.json script \"dev\", calls 1, reaches 3", "- ui/bin/x.js: package.json bin", "- ui/lib/api.js: package.json main", "- ui/jobs/worker.js: package.json script \"start:worker\""] {
            assert!(got.contains(want), "{want}\n{got}");
        }
        assert!(got.starts_with("- ui/vite.config.mjs") && !got.contains("ui/check.js"), "{got}");
    }

    /// 화면이 불러오는 스크립트 — 아무도 안 부르는 화면 파일 수십 개에 묻히지 않는다
    #[test]
    fn the_script_a_page_loads_is_an_entry() {
        let page = r#"<script src="https://x.y/lib.js"></script><script src="./old.js"></script><script type="module" src="/src/main.tsx?v=1"></script>"#;
        let files = [("ui/index.html", page), ("ui/src/main.tsx", ""), ("ui/old.js", ""), ("ui/src/app.tsx", ""), ("ui/src/big.tsx", ""), ("ui/src/x.ts", "")];
        let got = list("page", &files, &[("ui/src/main.tsx", "ui/src/app.tsx"), ("ui/src/big.tsx", "ui/src/app.tsx"), ("ui/src/big.tsx", "ui/src/x.ts")]);
        assert!(got[0].starts_with("- ui/src/main.tsx: loaded by ui/index.html, calls 1") && got[1].starts_with("- ui/src/big.tsx: nobody calls it"), "{got:?}");
    }

    /// 시험 · 개발용 코드는 맨 끝 한 줄로 — 부르는 이가 없어 가장 많이 부르는 파일로 보인다
    #[test]
    fn test_and_developer_code_goes_last() {
        let go = "package main\n\nfunc main() {\n}\n";
        let files = [("cmd/server/main.go", go), ("internal/a.go", ""), ("internal/b.go", ""), ("internal/testkit/kit.go", ""), ("tools/gen/main.go", go), ("examples/hello/main.go", go), ("mocks/m.go", "")];
        let calls = [("cmd/server/main.go", "internal/a.go"), ("internal/testkit/kit.go", "internal/a.go"), ("internal/testkit/kit.go", "internal/b.go"), ("tools/gen/main.go", "internal/b.go"), ("tools/gen/main.go", "internal/a.go"), ("mocks/m.go", "internal/a.go")];
        let got = list("dev", &files, &calls);
        assert!(got.len() == 2 && got[0].starts_with("- cmd/server/main.go: func main") && got[1].starts_with("- (test and developer code that starts by itself: "), "{got:?}");
        for f in ["internal/testkit/kit.go", "tools/gen/main.go", "examples/hello/main.go", "mocks/m.go"] {
            assert!(got[1].contains(f), "{f} {got:?}");
        }
        // 저장소가 통째로 도구이면 그것이 프로그램이다
        let got = list("only-dev", &[("tools/gen/main.go", go), ("tools/gen/x.go", "")], &[("tools/gen/main.go", "tools/gen/x.go")]);
        assert!(got[0].starts_with("- tools/gen/main.go: func main, calls 1"), "{got:?}");
        assert!(list("none", &[("x.go", "")], &[])[0].contains("none found"));
    }

    #[test]
    fn developer_folders_are_told_from_product_folders() {
        use crate::draft::test_code;
        for f in ["internal/testkit/x.go", "a/tests/x.py", "pkg/mocks/m.go", "x/fixtures/a.js", "store/fake_store.go"] {
            assert!(test_code(f) && dev_code(f), "{f}");
        }
        for f in ["examples/a.go", "scripts/run.py", "tools/x.go", "a/examples/x.js"] {
            assert!(!test_code(f) && dev_code(f), "{f}");
        }
        // 제품 안의 tools 폴더(보조 프로그램이 쓰는 도구 …)는 제품이다
        for f in ["src/tools/search.py", "internal/latest/x.go", "src/contest.js", "app/scripts.ts"] {
            assert!(!dev_code(f), "{f}");
        }
    }
}
