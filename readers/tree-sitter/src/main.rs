//! code-lanes-tsread — 문법 읽개. tree-sitter 로 여러 언어를 읽어 코드 지도 쓰임 표(TSV)를 낸다.
//!
//! 쓰는 법:
//!   code-lanes-tsread langs                              맡는 언어 · 확장자 · 질의 상태
//!   code-lanes-tsread dump <파일>…                        파일에서 뽑은 정의 · 부름 · 가져오기(질의 고칠 때)
//!   code-lanes-tsread sites <뿌리> [--files <목록|->] [--emit <목록>] [--paths <목록>] [--out <tsv>] [--only id,…] [--skip id,…]
//!                                                     --emit: 목록 파일 가운데 이 파일들에서 쓴 줄만 낸다(나머지는 이름을 찾는 데만)
//!                                                     --paths: 읽지 않고 있다는 것만 아는 파일(경로를 그대로 적은 가져오기만 닿는다).
//!                                                     `/` 로 시작하는 줄은 코드도 아닌 읽지 않는 파일 — 모듈 · 머리 이름은 닿지 않는다(read::add_paths)
//!   code-lanes-tsread defs <뿌리> [--files <목록|->] [--out <tsv>] [--only id,…] [--skip id,…] [--ends] [--local <tsv>]
//!                                                     정의 목록만(이름을 풀지 않음) — 지도 자료의 이름 찾기 몫
//!                                                     --ends: 일곱째 칸에 정의의 마지막 줄을 더한다(`@listed` 를 단 const · module · type 정의는 여덟째 칸 `listed` 도)
//!                                                     --local: 같은 파일 안 부름을 그 파일에 쓰임 표 꼴로 따로 낸다(local.rs)
//!   code-lanes-tsread serve <뿌리> --files <목록> [--emit <목록>] [--paths <목록>] --out <tsv> [--delta <파일>] [--defs <목록> --defs-out <tsv> --defs-local <tsv>] [--only …] [--skip …]
//!                                                     띄워 두기 — 바뀐 파일만 다시 뽑고 sites 와 같은 표를 다시 쓴다.
//!                                                     --delta 를 주면 처음 뒤에는 달라진 조각만 그 파일에 쓴다(serve.rs)
//!                                                     --defs 를 주면 처음에 `defs --ends --local` 의 두 표도 같은 프로세스에서 낸다(serve.rs)
//!   code-lanes-tsread check [언어 id …]                   queries/<언어>/fixture.txt 시험
//! 모두 --queries <폴더>(또는 CODE_LANES_TSREAD_QUERIES)로 박아 넣은 질의 대신 그 폴더 것을 쓴다.
//! CODE_LANES_TSREAD_LAPS=1 이면 sites · serve 가 풀기 단계별 시간(`lap\t<이름>\t<ms>`)을 표준 오류에 낸다(laps.rs).
//! CODE_LANES_TSREAD_THREADS=N 은 읽기 · 풀기 스레드 수(없거나 0 이면 CPU 수, 16 까지). 낸 표는 수와 상관없이 같다.
//! CODE_LANES_TSREAD_FULL_PCT=N 은 serve 에서 다시 풀 파일이 줄을 내는 파일의 N% 를 넘으면 전부 다시 푸는 문턱(incr.rs, 기본 30 · 100 = 그 길을 끔).
//! CODE_LANES_VERIFY=1 이면 serve 가 바뀜 바퀴마다 처음부터 푼 것과 견준다(serve.rs, 기본 끔 — 바퀴가 통째 풀이만큼 느려진다).
//! CODE_LANES_TSREAD_PARSE_MS=N 은 파싱 한 번에 둔 시간 윗선(기본 10000 · 0 이면 없음 · 수가 아닌 글은 기본). 파서가 입력 길이의 제곱으로 느려지는 파일
//!   (닫히지 않은 따옴표 · 겹친 HTML 태그)가 읽개 전체를 붙잡지 않게 그 파일만 건너뛴다.
//! CODE_LANES_TSREAD_FILE_MS=N 은 파일 하나를 읽는 시간 윗선 전체(파싱 + 질의 맞추기 + 뒷처리, 기본 30000 · 0 이면 없음). 파싱은 빠른데 뒤가 느린
//!   파일(`&&` 만 수천 개 · 구역 수만 개인 ini · 겹친 부름)을 위한 것이다. 넘긴 파일은 통째로 건너뛰고 알린다.
//! 두 윗선 모두 그 파일에 쓴 CPU 시간으로 잰다(extract::Due — 시계로는 열 배에서 끊는다). 정상 파일은 걸리지 않게 잡았다 — 저장소 75개를 기계 부하 24 쯤에서 돌렸을 때 FILE_MS=1000 은 7개 저장소에서
//!   파일을 끊었고(큰 min.css · min.js · 큰 헤더 · lisp), 3000 · 10000 은 하나도 끊지 않아 낸 표가 윗선 없을 때와 바이트까지 같았다. 기본 30초는 그 10배다.
//!   그래도 시간이라서, 아주 느린 기계에서는 그 선 가까이 걸리는 파일이 달라질 수 있다(한 파일이 빠질 뿐 나머지 표는 그대로).
//!   같은 표가 꼭 필요한 시험은 0 으로 꺼서 돌린다.
//! CODE_LANES_TSREAD_CACHE=<폴더>(또는 --cache <폴더>)이면 sites · defs · serve 가 파일별 사실 캐시(cache.rs)를 그 폴더에 둔다 — 내용이 같은 파일은 문법 읽기를 건너뛴다. 없으면 끈다.
//!   CODE_LANES_TSREAD_CACHE_MB=N 은 크기 윗선(기본 512). 낸 표는 캐시를 쓰든 안 쓰든 바이트까지 같다.
//! CODE_LANES_TSREAD_JOURNAL=<파일> 이면 파일을 읽는 동안 그 경로를 이 파일에 적어 둔다(journal.rs). 읽개가 죽으면 서버가 이것으로 범인을 가려 건너뛴다.
//! 크기 윗선(limits.rs)이나 시간 윗선으로 건너뛴 파일은 표준 오류에 `알림: 너무 큼 N개: …` · `알림: 시간 넘음 N개: …` 로 낸다.
//!
//! 쓰임 표 · 정의 표의 칸은 report.rs, 이은 방식과 등급(EXTRACTED 지도에 그림 · INFERRED 추정 · AMBIGUOUS 후보)은 resolve.rs.
//! 여기서는 인자 · 환경 변수를 읽고 lib(lib.rs)을 불러 그 결과를 낸다.

use code_lanes_tsread::cache::{self, FactCache};
use code_lanes_tsread::extract::{self, Worker};
use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::read::{self, ReadOpts};
use code_lanes_tsread::resolve::{self, ResolveOpts};
use code_lanes_tsread::{fixture, grammars, journal, report, serve, spec};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 파싱 윗선의 기본(위 CODE_LANES_TSREAD_PARSE_MS)
const PARSE_DEFAULT: Duration = Duration::from_secs(10);
/// 파일 하나 전체 윗선의 기본(위 CODE_LANES_TSREAD_FILE_MS)
const FILE_DEFAULT: Duration = Duration::from_secs(30);

/// 환경 변수 값(밀리초) → 시간 윗선. 없거나 수가 아닌 글 = 기본, 0 = 윗선 없음
fn time_limit(var: Option<&str>, default: Duration) -> Option<Duration> {
    match var.and_then(|v| v.trim().parse::<u64>().ok()) {
        Some(0) => None,
        Some(ms) => Some(Duration::from_millis(ms)),
        None => Some(default),
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("code-lanes-tsread: {e}");
        std::process::exit(2);
    }
}

fn run() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let show_laps = std::env::var_os("CODE_LANES_TSREAD_LAPS").is_some_and(|v| v == "1");
    let mut queries: Option<PathBuf> = std::env::var_os("CODE_LANES_TSREAD_QUERIES").map(PathBuf::from);
    // 값 없는 깃발 — take 는 뒤 인자를 값으로 함께 빼므로 먼저 따로 뺀다
    let ends = {
        let before = args.len();
        args.retain(|a| a != "--ends");
        args.len() != before
    };
    let mut take = |flag: &str| -> Option<String> {
        let i = args.iter().position(|a| a == flag)?;
        args.remove(i);
        (i < args.len()).then(|| args.remove(i))
    };
    if let Some(q) = take("--queries") {
        queries = Some(q.into());
    }
    let cache_dir: Option<PathBuf> = take("--cache").map(PathBuf::from).or_else(|| std::env::var_os("CODE_LANES_TSREAD_CACHE").map(PathBuf::from)).filter(|p| !p.as_os_str().is_empty());
    let files_arg = take("--files");
    let out_arg = take("--out");
    let emit_arg = take("--emit");
    // 읽지 않지만 있는 파일 — 경로를 그대로 적은 가져오기의 대상만 된다
    let paths_arg = take("--paths");
    let local_arg = take("--local");
    let delta_arg = take("--delta");
    let (defs_arg, defs_out_arg, defs_local_arg) = (take("--defs"), take("--defs-out"), take("--defs-local"));
    let only: Option<Vec<String>> = take("--only").map(|s| s.split(',').map(String::from).collect());
    let skip: Vec<String> = take("--skip").map(|s| s.split(',').map(String::from).collect()).unwrap_or_default();
    let threads: usize = std::env::var("CODE_LANES_TSREAD_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    // 0 · 수가 아닌 글 = 윗선 없음
    let file_deadline = time_limit(std::env::var("CODE_LANES_TSREAD_FILE_MS").ok().as_deref(), FILE_DEFAULT);
    let parse_deadline = time_limit(std::env::var("CODE_LANES_TSREAD_PARSE_MS").ok().as_deref(), PARSE_DEFAULT);
    // 일지를 못 열면 일지 없이 읽는다 — 다만 알린다(죽었을 때 범인을 못 가린다)
    let journal = std::env::var_os("CODE_LANES_TSREAD_JOURNAL").filter(|p| !p.is_empty()).and_then(|p| journal::Journal::open(Path::new(&p)).map_err(|e| eprintln!("알림: 일지를 못 열었다 — {}: {e}", Path::new(&p).display())).ok());
    let specs = spec::load(queries.as_deref())?;
    let cmd = if args.is_empty() { String::new() } else { args.remove(0) };
    // 사실 캐시는 파일을 읽는 명령에서만 연다. 못 열면(폴더를 못 만듦 · 읽기 전용) 캐시 없이 읽는다
    let cache = cache_dir.as_deref().filter(|_| matches!(cmd.as_str(), "sites" | "defs" | "serve")).and_then(|d| {
        let mb = std::env::var("CODE_LANES_TSREAD_CACHE_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).filter(|n| *n > 0);
        let c = FactCache::open(d, &specs, mb.map_or(cache::DEFAULT_MAX_BYTES, |n| n << 20));
        if c.is_none() {
            eprintln!("알림: 사실 캐시를 못 열었다 — {}", d.display());
        } else if let Some(n) = c.as_ref().and_then(|c| c.note.as_deref()) {
            eprintln!("알림: 사실 캐시 {n}");
        }
        c
    });
    let read_opts = ReadOpts { only: only.as_deref(), skip: &skip, html: false, threads, file_deadline, parse_deadline, journal: journal.as_ref(), cache: cache.as_ref() };
    match cmd.as_str() {
        "langs" => {
            for s in &specs {
                let q = match s.compiled(&specs) {
                    Ok(c) => format!("{} query patterns", c.patterns()),
                    Err(e) => format!("bad query: {e}"),
                };
                let fx = if s.fixture.trim().is_empty() { "no fixture" } else { "fixture" };
                let over: Vec<String> = spec::capture_overflow(&s.tags).iter().map(|(l, c)| format!("line {l}: {}", c.len())).collect();
                let over = if over.is_empty() { String::new() } else { format!("\ttoo many captures (from the fourth on they are dropped): {}", over.join(", ")) };
                println!("{}\t{}\t{}\t{}\t{q}\t{fx}{over}", s.id, s.family(), s.conf.grammar, s.conf.exts.join(" "));
            }
            let used: Vec<&str> = specs.iter().map(|s| s.conf.grammar.as_str()).collect();
            let idle: Vec<&str> = grammars::NAMES.iter().copied().filter(|n| !used.contains(n)).collect();
            if !idle.is_empty() {
                println!("# grammars without queries: {}", idle.join(" "));
            }
            Ok(())
        }
        "dump" => {
            let mut w = Worker::default();
            for f in &args {
                let src = read::read_text(Path::new(f)).ok_or_else(|| format!("{f}: 못 읽음"))?;
                let Some(l) = spec::pick(&specs, f, read::head(&src)) else {
                    println!("# {f}: 맡는 언어 없음");
                    continue;
                };
                let facts = extract::extract(&mut w, &specs, l, &src, 0, 0)?;
                print!("{}", report::dump_text(&specs, f, &facts));
            }
            Ok(())
        }
        "defs" => {
            // 정의만 — 부름을 풀지 않으므로 sites 와 따로 돌린다(정확한 읽개가 맡은 언어도 읽는다 — 줄 풀이에 섞이지 않게)
            let root = PathBuf::from(args.first().ok_or("쓰는 법: code-lanes-tsread defs <뿌리> [--files <목록|->] [--out <tsv>] [--ends] [--local <tsv>]")?);
            let list = read::file_list(&root, files_arg.as_deref())?;
            let clock = std::time::Instant::now();
            // 파일마다 읽자마자 줄로 바꾸고 Facts 는 놓는다(read::read_defs) — 정의 목록은 파일끼리 풀지 않아 모든 파일의 Facts 를 쥘 까닭이 없다
            let got = read::read_defs(&specs, &root, &list, &ReadOpts { html: true, ..read_opts }, ends, local_arg.is_some());
            if let Some(to) = &local_arg {
                // 같은 파일 안 부름(local.rs) — 정의 표와 따로, 목록 차례와 상관없이 같은 글이 되게 정렬
                let mut rows = got.local;
                rows.sort();
                rows.dedup();
                std::fs::write(to, report::tsv(&rows)).map_err(|e| format!("{to}: {e}"))?;
            }
            let (text, n, files, notes) = (got.text, got.n, got.files, got.notes);
            match out_arg {
                Some(o) => std::fs::write(&o, text).map_err(|e| format!("{o}: {e}"))?,
                None => print!("{text}"),
            }
            for n in &notes {
                eprintln!("알림: {n}");
            }
            eprintln!("정의 {n}(파일 {files}) · 읽기 {:.2}초", clock.elapsed().as_secs_f64());
            if show_laps {
                cache_line(cache.as_ref());
            }
            Ok(())
        }
        "sites" => {
            let root = PathBuf::from(args.first().ok_or("쓰는 법: code-lanes-tsread sites <뿌리> [--files <목록|->] [--out <tsv>]")?);
            let list = read::file_list(&root, files_arg.as_deref())?;
            let emit: Option<HashSet<String>> = emit_arg.as_deref().map(read::read_list).transpose()?.map(|l| l.into_iter().collect());
            let clock = std::time::Instant::now();
            let mut laps = Laps::default();
            let known = paths_arg.as_deref().map(read::read_list).transpose()?.unwrap_or_default();
            let (mut facts, notes) = read::read_files(&specs, &root, &list, &read_opts);
            read::add_paths(&mut facts, &known);
            let read_s = clock.elapsed().as_secs_f64();
            laps.add("read", clock);
            let rows = resolve::resolve(&specs, &facts, &ResolveOpts { emit: emit.as_ref(), threads }, &mut laps);
            let tsv_clock = std::time::Instant::now();
            let text = report::tsv(&rows);
            laps.add("tsv", tsv_clock);
            let write_clock = std::time::Instant::now();
            match out_arg {
                Some(o) => std::fs::write(&o, text).map_err(|e| format!("{o}: {e}"))?,
                None => print!("{text}"),
            }
            laps.add("write", write_clock);
            laps.add("total", clock);
            for n in &notes {
                eprintln!("알림: {n}");
            }
            for l in report::summary(&specs, &facts, &rows, read_s, clock.elapsed().as_secs_f64()) {
                eprintln!("{l}");
            }
            if show_laps {
                laps.lines().iter().for_each(|l| eprintln!("{l}"));
                cache_line(cache.as_ref());
            }
            Ok(())
        }
        "serve" => {
            // 일꾼 스레드가 생기기 전에
            return_large_blocks_on_free();
            let root = PathBuf::from(args.first().ok_or(serve::USAGE)?);
            let out = out_arg.ok_or(serve::USAGE)?;
            let full_pct = std::env::var("CODE_LANES_TSREAD_FULL_PCT").ok().and_then(|v| v.parse().ok());
            let verify = std::env::var_os("CODE_LANES_VERIFY").is_some_and(|v| v == "1");
            let defs = match (defs_arg.as_deref(), defs_out_arg.as_deref(), defs_local_arg.as_deref()) {
                (Some(list), Some(out), Some(local)) => Some(serve::DefsArgs { list, out, local }),
                (None, None, None) => None,
                _ => return Err("--defs · --defs-out · --defs-local 은 함께 준다".into()),
            };
            serve::serve(&specs, &root, files_arg.as_deref(), emit_arg.as_deref(), paths_arg.as_deref(), &out, delta_arg.as_deref(), defs, &read_opts, &ResolveOpts { threads, ..Default::default() }, full_pct, verify, show_laps)
        }
        "check" => fixture::check(&specs, &args),
        _ => Err("쓰는 법: code-lanes-tsread langs | dump <파일>… | sites <뿌리> [--files <목록|->] [--out <tsv>] | defs <뿌리> [--files <목록|->] [--out <tsv>] | serve <뿌리> --files <목록> --out <tsv> | check [언어…]  (--queries <폴더>)".into()),
    }
}

/// 사실 캐시를 켰으면 맞춘 것 · 못 맞춘 것 · 새로 맡긴 것 · 깨진 것 · 파일 크기를 표준 오류에 한 줄로 낸다(CODE_LANES_TSREAD_LAPS=1 일 때)
fn cache_line(c: Option<&FactCache>) {
    if let Some(c) = c {
        eprintln!("{}", c.stats_line());
    }
}

/// 띄워 두는 읽개만 부른다. 처음과 바퀴마다 큰 덩이(도장 · 경로 모음, 처음에는 푼 것)를 잡았다 놓는데, glibc 는 mmap 으로 내준 큰 덩이를 놓을 때마다
/// 그 크기까지 mmap 기준을 올린다(64비트에서 32MB 까지). 그 뒤로는 같은 크기를 스레드별 구역에서 내주고 거의 돌려주지 않아
/// 상주 메모리가 바퀴를 따라 는다. 기준을 glibc 의 첫 값 128KB 로 못 박으면(못 박는 순간 저절로 올리기가 꺼진다)
/// 큰 덩이는 늘 mmap 이라 놓는 즉시 운영체제로 돌아간다. 구역 수는 묶지 않는다 — 나란히 풀 때 잠금에 걸린다.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn return_large_blocks_on_free() {
    // SAFETY: 할당기 설정값 하나를 바꿀 뿐이다. 실패(0)하면 전과 같이 돈다
    unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, 128 * 1024) };
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn return_large_blocks_on_free() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_limits_default_on_and_zero_turns_them_off() {
        let ten = Duration::from_secs(10);
        assert_eq!(time_limit(None, ten), Some(ten));
        assert_eq!(time_limit(Some(""), ten), Some(ten), "빈 글은 수가 아니다 — 끄지 않는다");
        assert_eq!(time_limit(Some("abc"), ten), Some(ten));
        assert_eq!(time_limit(Some("250"), ten), Some(Duration::from_millis(250)));
        assert_eq!(time_limit(Some(" 250 "), ten), Some(Duration::from_millis(250)));
        assert_eq!(time_limit(Some("0"), ten), None);
        assert_eq!(FILE_DEFAULT, Duration::from_secs(30));
        assert_eq!(PARSE_DEFAULT, ten);
    }
}
