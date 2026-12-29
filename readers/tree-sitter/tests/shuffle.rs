//! 같은 저장소면 목록 차례 · 실행 횟수와 상관없이 같은 바이트가 나와야 한다 — 바뀐 파일만 다시 푸는 일 · 나란히 푸는 일의 울타리.

mod common;

use code_lanes_tsread::extract::{self, Worker};
use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::resolve::{self, FileFacts, ResolveOpts};
use code_lanes_tsread::{fixture, report, spec};
use std::process::Command;

fn table(specs: &[spec::Spec], facts: &[FileFacts]) -> String {
    report::tsv(&resolve::resolve(specs, facts, &ResolveOpts::default(), &mut Laps::default()))
}

#[test]
fn shuffled_file_list_gives_same_bytes() {
    let specs = spec::load(None).unwrap();
    let mut facts = common::facts(&common::corpus());
    let want = table(&specs, &facts);
    assert!(want.lines().count() > 500, "말뭉치가 낸 줄이 너무 적다: {}", want.lines().count());
    let first: Vec<String> = facts.iter().map(|f| f.path.clone()).collect();
    for seed in 1..=5 {
        common::shuffle(&mut facts, seed);
        assert!(facts.iter().map(|f| &f.path).ne(first.iter()), "seed {seed} 가 차례를 안 바꿨다");
        common::same_text(&want, &table(&specs, &facts), &format!("seed {seed}"));
    }
}

#[test]
fn shuffled_files_arg_gives_same_bytes() {
    let files = common::corpus();
    let d = common::temp("shuffle-arg");
    common::write(&d, &files);
    let mut list: Vec<&str> = files.iter().map(|(f, _)| f.as_str()).collect();
    let run = |list: &[&str]| {
        std::fs::write(d.join("list"), list.join("\n")).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread"))
            .env("HOME", &d)
            .env_remove("CODE_LANES_TSREAD_QUERIES")
            .env_remove("CODE_LANES_TSREAD_LAPS")
            .arg("sites")
            .arg(&d)
            .arg("--files")
            .arg(d.join("list"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    let want = run(&list);
    assert!(want.lines().count() > 500);
    for seed in 1..=5 {
        common::shuffle(&mut list, seed);
        common::same_text(&want, &run(&list), &format!("seed {seed}"));
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// 가져오기를 조각으로 모으는 언어(lang.json join)의 내장 fixture — 뽑은 것의 차례까지 늘 같다
#[test]
fn extract_is_stable_across_runs() {
    let specs = spec::load(None).unwrap();
    let mut w = Worker::default();
    let mut most_imports = 0;
    for id in ["commonlisp", "scala"] {
        let s = specs.iter().find(|s| s.id == id).unwrap();
        for (path, src) in fixture::parse(&s.fixture).0 {
            let Some(l) = spec::pick(&specs, &path, &src) else { continue };
            let facts = |w: &mut Worker| extract::extract(w, &specs, l, &src, 0, 0).unwrap();
            let first = facts(&mut w);
            most_imports = most_imports.max(first.parts.iter().map(|p| p.imports.len()).sum());
            let want = format!("{first:?}");
            for run in 1..50 {
                assert_eq!(format!("{:?}", facts(&mut w)), want, "{id} {path} {run}번째");
            }
        }
    }
    assert!(most_imports >= 2, "가져오기 차례를 볼 파일이 없다");
}

/// 시작 바이트가 같은 @import 노드가 둘인 질의 — 모은 가져오기의 차례가 실행마다 바뀌면 안 된다.
/// 지금 박아 넣은 질의에는 이런 짝이 없어, 그런 질의를 임시 폴더에 만들어 본다
#[test]
fn imports_starting_at_one_byte_keep_one_order() {
    let d = common::temp("same-start");
    std::fs::create_dir_all(d.join("scala")).unwrap();
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/queries/scala/lang.json"), d.join("scala/lang.json")).unwrap();
    // 파일 맨 위(compilation_unit)와 첫 가져오기(import_declaration)는 둘 다 0 바이트에서 시작한다. 차례가 보이게 앞의 것만 @open(`*`)
    std::fs::write(d.join("scala/tags.scm"), "(compilation_unit (import_declaration (identifier) @module @open)) @import\n(import_declaration (identifier) @module) @import\n").unwrap();
    let specs = spec::load(Some(&d)).unwrap();
    let _ = std::fs::remove_dir_all(&d);
    let src = "import a.b\n";
    let mut w = Worker::default();
    let mut facts = || format!("{:?}", extract::extract(&mut w, &specs, 0, src, 0, 0).unwrap().parts[0].imports);
    let want = facts();
    assert_eq!(want.matches("Import {").count(), 2, "{want}");
    for run in 1..50 {
        assert_eq!(facts(), want, "{run}번째");
    }
}
