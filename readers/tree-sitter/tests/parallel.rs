//! 파일별로 나란히 읽고 풀어도 한 줄기와 같은 표가 나와야 한다 — 일이 끝나는 차례 · 목록 차례가 남으면 안 된다.

mod common;

use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::read::{self, ReadOpts};
use code_lanes_tsread::resolve::{self, FileFacts, ResolveOpts, Row};
use code_lanes_tsread::{report, spec};
use std::collections::HashSet;

fn rows(specs: &[spec::Spec], facts: &[FileFacts], o: &ResolveOpts, laps: &mut Laps) -> Vec<Row> {
    resolve::resolve(specs, facts, o, laps)
}

/// 낸 줄은 Row 차례이고 (쓴 파일, 줄, 정의 파일, 이름) 이 겹치지 않는다 — 전체를 한 번에 정렬 · 겹침 제거한 것과 같다
fn sorted_without_repeats(rows: &[Row]) {
    for w in rows.windows(2) {
        assert!(w[0] < w[1], "차례가 어긋남: {:?} → {:?}", w[0], w[1]);
        assert!((&w[0].from, w[0].line, &w[0].to, &w[0].name) != (&w[1].from, w[1].line, &w[1].to, &w[1].name), "겹친 줄: {:?}", w[1]);
    }
}

#[test]
fn one_and_sixteen_threads_give_same_bytes() {
    let specs = spec::load(None).unwrap();
    let mut files = common::corpus();
    // 줄을 내는 파일 하나를 목록에 두 번, 목록은 경로 차례가 아니게
    let first = rows(&specs, &common::facts(&files), &ResolveOpts::default(), &mut Laps::default());
    let twice = first[first.len() / 2].from.clone();
    let again = files.iter().find(|(f, _)| *f == twice).unwrap().clone();
    files.push(again);
    common::shuffle(&mut files, 7);
    assert!(!files.is_sorted_by(|a, b| a.0 <= b.0));

    let d = common::temp("parallel");
    common::write(&d, &files);
    let list: Vec<String> = files.iter().map(|(f, _)| f.clone()).collect();
    let run = |threads: usize| {
        let (facts, notes) = read::read_files(&specs, &d, &list, &ReadOpts { threads, ..Default::default() });
        assert!(notes.is_empty(), "{notes:?}");
        assert!(facts.iter().map(|f| &f.path).eq(list.iter()), "읽은 것은 목록 차례");
        let out = rows(&specs, &facts, &ResolveOpts { threads, ..Default::default() }, &mut Laps::default());
        sorted_without_repeats(&out);
        assert!(out.iter().any(|r| r.from == twice), "두 번 나온 {twice} 의 줄이 없다");
        report::tsv(&out)
    };
    let one = run(1);
    assert!(one.lines().count() > 500, "말뭉치가 낸 줄이 너무 적다: {}", one.lines().count());
    for round in 0..3 {
        common::same_text(&one, &run(16), &format!("16 스레드 {round}번째"));
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn emit_resolves_only_listed_files() {
    let specs = spec::load(None).unwrap();
    let facts = common::facts(&common::corpus());
    let mut laps = Laps::default();
    let all = rows(&specs, &facts, &ResolveOpts::default(), &mut laps);
    assert_eq!(laps.files_resolved, facts.len());
    let emit: HashSet<String> = [all[0].from.clone(), all[all.len() - 1].from.clone(), "목록에-없는-파일".into()].into();
    assert_eq!(emit.len(), 3);
    for threads in [1, 16] {
        let mut laps = Laps::default();
        let got = rows(&specs, &facts, &ResolveOpts { emit: Some(&emit), threads }, &mut laps);
        assert_eq!(laps.files_resolved, 2, "emit 에 든 파일만 푼다");
        let want: Vec<Row> = all.iter().filter(|r| emit.contains(&r.from)).cloned().collect();
        assert_eq!(got, want);
    }
}

/// 띄워 둔 읽개(serve)는 오래 산다 — 일꾼들이 바퀴마다 큰 덩이를 잡았다 놓아도 상주 메모리가 바퀴를 따라 쌓이지 않는다.
/// 저절로 올라가는 glibc 의 mmap 기준을 그대로 두면, 놓은 덩이가 스레드별 구역에 남아 처음의 1.35~1.65배가 된다.
/// 못 박으면 높아야 1.2배 언저리다(둘 다 CPU 2~48개에 묶어, 바퀴마다 전부 다시 풀고 표를 한 덩이로 쓰던 때 잰 것). 한도는 그 사이인 1.3배.
/// CPU 가 하나면 일꾼도 하나라 기준을 그대로 두어도 걸리지 않을 수 있다.
/// 줄을 파일마다 놓고 표를 조각으로 쓰는 지금은 큰 덩이가 없어, 이 크기에서는 기준을 못 박지 않아도 1.13배다(2026-12-15 잰 것).
/// 그래서 이 시험이 보는 것은 바퀴를 따라 늘어나는 것 자체다(못 박기만 따로 지키지는 못한다).
///
/// 바퀴마다 파일을 실제로 고친다 — 홀수 바퀴는 모두가 부르는 정의의 줄을 밀어 전부 다시 풀고(조각 400여 개가 새로 난다),
/// 짝수 바퀴는 파일 하나의 몸만 고친다. --out 을 통째로 쓰는 길과 --delta 길을 다 본다
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[test]
fn resident_memory_does_not_grow_with_rounds() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    // 표가 수 MB 가 되는 크기: 파일 400, 파일마다 함수 20, 함수마다 다른 파일 둘을 다섯 번씩 부른다
    const FILES: usize = 400;
    let names = |m: usize| (0..20).map(|j| format!("f{m}_{j}")).collect::<Vec<_>>().join(", ");
    let module = |i: usize, extra: bool| {
        let (a, b) = ((i + 1) % FILES, (i + 7) % FILES);
        let mut text = format!("import {{ {} }} from './m{a}';\nimport {{ {} }} from './m{b}';\nimport {{ hub }} from './hub';\n", names(a), names(b));
        for j in 0..20 {
            let body = format!("  f{a}_{j}(x);\n  f{b}_{j}(x);\n").repeat(5);
            let more = if extra && j == 19 { "  hub(x);\n" } else { "" };
            text += &format!("export function f{i}_{j}(x: number) {{\n  hub(x);\n{body}{more}}}\n");
        }
        text
    };
    let hub = |shifted: bool| format!("{}export function hub(x: number) {{}}\n", if shifted { "\n" } else { "" });
    let mut files: Vec<(String, String)> = (0..FILES).map(|i| (format!("m{i}.ts"), module(i, false))).collect();
    files.push(("hub.ts".into(), hub(false)));
    let list: Vec<&str> = files.iter().map(|(f, _)| f.as_str()).collect();
    let list = list.join("\n");
    files.push(("list".into(), list));

    for delta in [false, true] {
        let d = common::temp("resident");
        common::write(&d, &files);

        let mut command = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread"));
        command.arg("serve").arg(&d).arg("--files").arg(d.join("list")).arg("--out").arg(d.join("out.tsv"));
        if delta {
            command.arg("--delta").arg(d.join("delta"));
        }
        let mut child = command
            // 일꾼 수는 제품 기본(쓸 수 있는 CPU 수, 16 까지) — 코어보다 많이 띄우면 구역에 남는 몫이 기계마다 크게 달라진다
            .env_remove("CODE_LANES_TSREAD_THREADS")
            .env_remove("CODE_LANES_TSREAD_FULL_PCT")
            // 시험을 돌리는 쪽의 할당기 설정을 물려받지 않는다
            .env_remove("MALLOC_ARENA_MAX")
            .env_remove("MALLOC_MMAP_THRESHOLD_")
            .env_remove("GLIBC_TUNABLES")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut answer = |want: &str| -> Vec<String> {
            let line = output.next().expect("읽개가 먼저 끝났다").unwrap();
            assert!(line.starts_with(want), "{line}");
            line.split(' ').map(String::from).collect()
        };
        let status = format!("/proc/{}/status", child.id());
        let resident_kb = || -> u64 {
            let text = std::fs::read_to_string(&status).unwrap();
            text.lines().find_map(|l| l.strip_prefix("VmRSS:")).unwrap().split_whitespace().next().unwrap().parse().unwrap()
        };

        answer("ready");
        let first = resident_kb();
        let mut later = Vec::new();
        let mut shifted = false;
        for round in 1..=40 {
            let changed = if round % 2 == 1 {
                shifted = !shifted;
                std::fs::write(d.join("hub.ts"), hub(shifted)).unwrap();
                "hub.ts".to_string()
            } else {
                let k = (round * 37) % FILES;
                std::fs::write(d.join(format!("m{k}.ts")), module(k, true)).unwrap();
                format!("m{k}.ts")
            };
            writeln!(input, "changed\tM:{changed}").unwrap();
            let done = answer("done");
            let pieces: usize = done[3].parse().unwrap();
            let least = if round % 2 == 1 { FILES } else { 1 };
            assert!(pieces >= least, "{round}바퀴({changed}): 바뀐 조각 {pieces} — 고친 것이 일이 되지 않았다");
            if round > 30 {
                later.push(resident_kb());
            }
        }
        drop(input);
        assert!(child.wait().unwrap().success());
        let _ = std::fs::remove_dir_all(&d);
        later.sort_unstable();
        let end = later[later.len() / 2];
        eprintln!("상주 메모리(delta {delta}): 처음 {}MB → 31~40바퀴 가운데값 {}MB", first / 1024, end / 1024);
        assert!(end * 10 <= first * 13, "상주 메모리가 바퀴를 따라 늘었다(delta {delta}): 처음 {}MB → 31~40바퀴 가운데값 {}MB", first / 1024, end / 1024);
    }
}
