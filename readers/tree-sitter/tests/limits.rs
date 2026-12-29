//! 파일 윗선(크기 · 시간)은 건너뛴 것을 알리고, 반쯤 쓰인 파일 · 한꺼번에 바뀐 파일은 다음 차례에 통째로 읽은 것과 같아진다.

mod common;

use code_lanes_tsread::extract::{self, Skip, Worker};
use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::read::{self, ReadOpts};
use code_lanes_tsread::resolve::{self, ResolveOpts};
use code_lanes_tsread::serve::{Cache, Round};
use code_lanes_tsread::{report, spec};
use code_lanes_tsread::spec::Spec;
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

fn put(root: &Path, rel: &str, text: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// 함수 하나 뒤를 빈칸으로 채워 꼭 len 바이트인 js
fn padded_js(len: usize) -> Vec<u8> {
    let mut t = b"function f() {}\n".to_vec();
    t.resize(len, b' ');
    t
}

/// 메서드가 아주 많은 java 클래스(200KB 남짓)
fn big_java() -> String {
    let mut s = String::from("class Big {\n");
    let mut i = 0;
    while s.len() < 200_000 {
        s.push_str(&format!("    int m{i}(int a) {{ return a + helper(a, {i}); }}\n"));
        i += 1;
    }
    s.push_str("}\n");
    s
}

/// 디스크의 지금 파일들을 처음부터 푼 쓰임 표
fn fresh(root: &Path, list: &[String]) -> String {
    let specs = spec::load(None).unwrap();
    let (facts, _) = read::read_files(&specs, root, list, &ReadOpts::default());
    report::tsv(&resolve::resolve(&specs, &facts, &ResolveOpts::default(), &mut Laps::default()))
}

fn round<'s>(cache: &mut Cache<'s>, specs: &'s [Spec], root: &Path, list: &[String], force: &[&str]) -> Round {
    let force: HashSet<String> = strs(force).into_iter().collect();
    cache.round(specs, root, list, &[], &force, &ReadOpts::default(), &ResolveOpts::default(), &mut Laps::default())
}

#[test]
fn oversized_file_is_skipped_and_reported() {
    let specs = spec::load(None).unwrap();
    let d = common::temp("oversized");
    put(&d, "big.js", &padded_js(1_500_001));
    put(&d, "edge.js", &padded_js(1_500_000));
    // 글이 아닌 큰 파일(동영상 .ts)은 읽을 파일이 아니었으므로 알리지 않는다
    put(&d, "movie.ts", &[0x47, 0x00, 0xff, 0xfe].repeat(500_000));
    let list = strs(&["big.js", "edge.js", "movie.ts"]);
    let (facts, notes) = read::read_files(&specs, &d, &list, &ReadOpts::default());
    assert_eq!(facts[0].facts.skipped, Some(Skip::TooBig { bytes: 1_500_001 }));
    assert!(facts[0].facts.parts.is_empty());
    assert_eq!((facts[1].facts.skipped, facts[1].facts.parts[0].defs.len()), (None, 1), "윗선과 같은 크기는 읽는다");
    assert_eq!(facts[2].facts.skipped, None);
    assert_eq!(read::skipped(&facts), vec![("big.js", Skip::TooBig { bytes: 1_500_001 })]);
    assert_eq!(notes, vec!["너무 큼 1개: big.js".to_string()]);

    // 명령은 표준 오류에 알린다(표는 표준 출력)
    let out = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread")).arg("sites").arg(&d).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.lines().any(|l| l == "알림: 너무 큼 1개: big.js"), "{err}");

    // 띄워 둔 읽개는 다시 뽑은 파일의 것만 알린다
    let mut cache = Cache::default();
    assert_eq!(round(&mut cache, &specs, &d, &list, &[]).notes, vec!["너무 큼 1개: big.js".to_string()]);
    let again = round(&mut cache, &specs, &d, &list, &[]);
    assert_eq!((again.reread, again.notes.len()), (0, 0));
    assert_eq!(round(&mut cache, &specs, &d, &list, &["big.js"]).notes, vec!["너무 큼 1개: big.js".to_string()]);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn next_file_is_whole_after_a_timeout() {
    let specs = spec::load(None).unwrap();
    let java = specs.iter().position(|s| s.id == "java").unwrap();
    let big = big_java();
    let small = "class S {\n    void a() { b(); }\n    void b() {}\n}\n";

    let mut w = Worker::default();
    w.set_deadline(Some(extract::Due::after(Duration::ZERO)));
    let _ = extract::extract(&mut w, &specs, java, &big, 0, 0);
    assert!(w.timed_out(), "지난 윗선으로 200KB 를 다 읽었다");
    // 윗선을 풀면 같은 Worker 가 새 Worker 와 같은 것을 낸다 — 끊긴 읽기가 남지 않는다
    w.set_deadline(None);
    assert!(!w.timed_out());
    let after = extract::extract(&mut w, &specs, java, small, 0, 0).unwrap();
    let clean = extract::extract(&mut Worker::default(), &specs, java, small, 0, 0).unwrap();
    assert_eq!(format!("{after:?}"), format!("{clean:?}"));

    let d = common::temp("timeout");
    put(&d, "Big.java", big.as_bytes());
    put(&d, "S.java", small.as_bytes());
    let list = strs(&["Big.java", "S.java"]);
    let limit = ReadOpts { file_deadline: Some(Duration::ZERO), threads: 1, ..Default::default() };
    let (facts, notes) = read::read_files(&specs, &d, &list, &limit);
    assert_eq!(facts[0].facts.skipped, Some(Skip::TimedOut { ms: 0 }));
    assert!(facts[0].facts.parts.is_empty(), "반쯤 읽은 것을 남기지 않는다");
    assert_eq!(notes, vec!["시간 넘음 1개: Big.java".to_string()]);

    // 윗선이 없으면(기본) 다 읽고, 넉넉하면 윗선이 있어도 같다
    let (all, notes) = read::read_files(&specs, &d, &list, &ReadOpts::default());
    assert!(notes.is_empty() && all[0].facts.skipped.is_none() && all[0].facts.parts[0].defs.len() > 1000);
    let roomy = ReadOpts { file_deadline: Some(Duration::from_secs(600)), ..Default::default() };
    let (watched, notes) = read::read_files(&specs, &d, &list, &roomy);
    assert!(notes.is_empty());
    for (a, b) in all.iter().zip(&watched) {
        assert_eq!(format!("{:?}", a.facts), format!("{:?}", b.facts), "{}", a.path);
    }

    // 명령은 기본 윗선(30초)이 있고, 환경 변수로 바꾼다 — 작은 파일은 기본에서도 안 걸린다
    let run = |env: Option<&str>| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread"));
        c.arg("defs").arg(&d).env_remove("CODE_LANES_TSREAD_FILE_MS");
        if let Some(v) = env {
            c.env("CODE_LANES_TSREAD_FILE_MS", v);
        }
        let out = c.output().unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    assert!(!run(None).contains("시간 넘음"));
    assert!(!run(Some("600000")).contains("시간 넘음"));
    let _ = std::fs::remove_dir_all(&d);
}

/// 기다린 시간은 세지 않는다 — 바쁜 기계에서 차례를 못 얻었을 뿐인 파일이 지도에서 빠지지 않게. 일한 시간과, 시계로 열 배는 센다
#[test]
fn the_limit_counts_work_not_waiting() {
    let ms = Duration::from_millis;
    let due = extract::Due::after(ms(200));
    std::thread::sleep(ms(400));
    assert!(!due.passed(), "자고 있던 시간을 일한 시간으로 셌다");
    let spin = Instant::now();
    while !due.passed() {
        assert!(spin.elapsed() < Duration::from_secs(60), "일한 시간을 세지 않는다");
    }
    let stuck = extract::Due::after(ms(20));
    std::thread::sleep(ms(250));
    assert!(stuck.passed(), "멈춰 있기만 한 읽기를 끝없이 기다린다");
}

#[test]
fn parse_limit_cuts_the_file_and_names_its_own_limit() {
    let specs = spec::load(None).unwrap();
    let d = common::temp("parse-limit");
    put(&d, "Big.java", big_java().as_bytes());
    put(&d, "S.java", b"class S {\n    void a() { b(); }\n    void b() {}\n}\n");
    let list = strs(&["Big.java", "S.java"]);
    // 파일 윗선은 넉넉하고 파싱 윗선만 지난 것 — 알리는 시간은 파싱 윗선의 것이다
    let tight = ReadOpts { parse_deadline: Some(Duration::ZERO), file_deadline: Some(Duration::from_secs(600)), threads: 1, ..Default::default() };
    let (facts, notes) = read::read_files(&specs, &d, &list, &tight);
    assert_eq!(facts[0].facts.skipped, Some(Skip::TimedOut { ms: 0 }));
    assert!(facts[0].facts.parts.is_empty());
    assert_eq!(notes, vec!["시간 넘음 1개: Big.java".to_string()]);
    assert!(facts[1].facts.skipped.is_none() && !facts[1].facts.parts[0].defs.is_empty(), "작은 파일은 걸리지 않는다");
    // 반대로 파일 윗선만 지났으면 파일 윗선의 시간이다
    let other = ReadOpts { parse_deadline: Some(Duration::from_secs(600)), file_deadline: Some(Duration::ZERO), threads: 1, ..Default::default() };
    assert_eq!(read::read_files(&specs, &d, &list, &other).0[0].facts.skipped, Some(Skip::TimedOut { ms: 0 }));
    let both = ReadOpts { parse_deadline: Some(Duration::from_secs(600)), file_deadline: Some(Duration::from_secs(900)), ..Default::default() };
    let (watched, notes) = read::read_files(&specs, &d, &list, &both);
    let (plain, _) = read::read_files(&specs, &d, &list, &ReadOpts::default());
    assert!(notes.is_empty());
    for (a, b) in plain.iter().zip(&watched) {
        assert_eq!(format!("{:?}", a.facts), format!("{:?}", b.facts), "{}: 윗선이 넉넉하면 윗선이 없을 때와 같다", a.path);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn minified_one_line_file_is_read() {
    let specs = spec::load(None).unwrap();
    let body = "var q=a;".repeat(33);
    let min: String = (0..3000).map(|i| format!("export function f{i}(a){{{body}return q}}")).collect();
    assert!(min.len() > 800_000 && min.len() < 1_500_000 && !min.contains('\n'), "{}", min.len());
    let d = common::temp("minified");
    put(&d, "min.js", min.as_bytes());
    put(&d, "use.js", b"import { f7 } from './min.js';\nf7(1);\n");
    let list = strs(&["min.js", "use.js"]);
    let (facts, notes) = read::read_files(&specs, &d, &list, &ReadOpts::default());
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(facts[0].facts.parts[0].defs.len(), 3000);
    let text = fresh(&d, &list);
    let calls: Vec<&str> = text.lines().filter(|l| l.split('\t').nth(4) == Some("call")).collect();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].starts_with("use.js\t2\tmin.js\tf7\t"), "{}", calls[0]);
    assert_eq!(fresh(&d, &list), text);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn half_written_file_is_healed_by_the_next_round() {
    let d = common::temp("half");
    put(&d, "lib.py", b"def load():\n    pass\n\ndef save():\n    pass\n");
    put(&d, "app.py", b"from lib import load\n\ndef run():\n    load()\n");
    let list = strs(&["lib.py", "app.py"]);
    let specs = spec::load(None).unwrap();
    let mut cache = Cache::default();
    round(&mut cache, &specs, &d, &list, &[]);
    assert_eq!(cache.table(), fresh(&d, &list));

    let full = "from lib import load, save\n\ndef run():\n    load()\n    save()\n    print(\"\"\"done\"\"\")\n";
    // 쓰는 중에 잘린 꼴들 — 괄호 · 여러 줄 글이 안 닫힌다
    for cut in [10, 33, full.len() - 6] {
        put(&d, "app.py", &full.as_bytes()[..cut]);
        round(&mut cache, &specs, &d, &list, &["app.py"]);
        assert_eq!(cache.table(), fresh(&d, &list));
    }
    put(&d, "app.py", full.as_bytes());
    round(&mut cache, &specs, &d, &list, &[]);
    let healed = cache.table();
    assert_eq!(healed, fresh(&d, &list));
    assert!(healed.contains("app.py\t5\tlib.py\tsave"), "{healed}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn bulk_change_round_equals_fresh_run() {
    let d = common::temp("bulk");
    let module = |i: usize, extra: &str| format!("def f{i}():\n    pass\n{extra}");
    let caller = |mods: &[(String, usize)]| mods.iter().map(|(m, i)| format!("from {m} import f{i}\nf{i}()\n")).collect::<String>();
    let mut mods: Vec<(String, usize)> = (0..200).map(|i| (format!("m{i}"), i)).collect();
    for (m, i) in &mods {
        put(&d, &format!("{m}.py"), module(*i, "").as_bytes());
    }
    put(&d, "main.py", caller(&mods).as_bytes());
    let list_of = |mods: &[(String, usize)]| mods.iter().map(|(m, _)| format!("{m}.py")).chain(["main.py".to_string()]).collect::<Vec<_>>();
    let specs = spec::load(None).unwrap();
    let mut cache = Cache::default();
    let first = round(&mut cache, &specs, &d, &list_of(&mods), &[]);
    let first_text = cache.table();
    assert_eq!((first.reread, &first_text), (201, &fresh(&d, &list_of(&mods))));

    // 0..100 지우고 · 100..150 이름 바꾸고 · 150..200 고치고 · 50 개 새로
    for (m, _) in &mods[..100] {
        std::fs::remove_file(d.join(format!("{m}.py"))).unwrap();
    }
    for (m, i) in &mut mods[100..150] {
        std::fs::rename(d.join(format!("{m}.py")), d.join(format!("n{i}.py"))).unwrap();
        *m = format!("n{i}");
    }
    for (m, i) in &mods[150..] {
        put(&d, &format!("{m}.py"), module(*i, "\ndef g():\n    pass\n").as_bytes());
    }
    mods.drain(..100);
    for i in 200..250 {
        put(&d, &format!("a{i}.py"), module(i, "").as_bytes());
        mods.push((format!("a{i}"), i));
    }
    put(&d, "main.py", caller(&mods).as_bytes());
    let after = round(&mut cache, &specs, &d, &list_of(&mods), &[]);
    assert_eq!(cache.table(), fresh(&d, &list_of(&mods)));
    assert_ne!(cache.table(), first_text);
    // 이름 바꾼 50 · 새 50 · 고친 50 · main
    assert_eq!(after.reread, 151);
    let _ = std::fs::remove_dir_all(&d);
}
