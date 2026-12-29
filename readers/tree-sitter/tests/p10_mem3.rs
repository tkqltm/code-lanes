//! 정의 목록을 띄워 둔 읽개(serve --defs)가 처음 읽기와 함께 낸다 — 따로 돌리는 `defs --ends --local` 과 두 표가 바이트까지 같아야 한다.
//! 읽개가 이미 읽은 파일은 읽은 사실에서 바로 뽑고, 읽지 않는 파일은 나란히 읽고, HTML 조각을 따로 읽는 언어(PHP)는 지금 다시 읽는다.

mod common;

use code_lanes_tsread::read::{self, ReadOpts};
use code_lanes_tsread::{local, report, spec};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_code-lanes-tsread")
}

/// 옛 길 — 모두 읽은 뒤 정의 표 · 같은 파일 안 부름 표를 한 번에(main.rs 가 하던 것)
fn old_way(specs: &[spec::Spec], root: &Path, list: &[String], o: &ReadOpts, ends: bool) -> (String, usize, usize, String, Vec<String>) {
    let (facts, notes) = read::read_files(specs, root, list, o);
    let (text, n) = report::defs_tsv(specs, &facts, ends);
    let mut rows: Vec<_> = facts.iter().flat_map(|f| local::local_rows(specs, f)).collect();
    for f in facts.iter().filter(|f| f.facts.parts.iter().any(|p| specs[p.lang].id == "ruby")) {
        if let Ok(src) = std::fs::read(root.join(&f.path)) {
            rows.extend(local::ruby_bare_rows(&f.path, &String::from_utf8_lossy(&src), o.parse_deadline));
        }
    }
    rows.sort();
    rows.dedup();
    let files = facts.iter().filter(|f| f.facts.parts.iter().any(|p| !p.defs.is_empty() || !p.listed_defs.is_empty())).count();
    (text, n, files, report::tsv(&rows), notes)
}

fn corpus_with_extras() -> Vec<(String, String)> {
    let mut files = common::corpus();
    // PHP 안 <script>(html 읽기) · 너무 큰 파일(알림)
    files.push(("big/huge.js".into(), "function a() { b(); }\n".repeat(80_000)));
    files.push(("php/page.php".into(), "<?php function php_f() {} ?>\n<script>\nfunction html_f(a) { return g(a); }\n</script>\n".into()));
    files
}

#[test]
fn defs_read_streaming_gives_the_same_bytes_as_reading_everything_first() {
    let specs = spec::load(None).unwrap();
    let files = corpus_with_extras();
    let mut list: Vec<String> = files.iter().map(|(f, _)| f.clone()).collect();
    // 목록에 두 번 든 파일 · 없는 파일도 같아야 한다
    list.push(list[list.len() / 2].clone());
    list.push("없는/파일.rs".into());
    let d = common::temp("p10-defs");
    common::write(&d, &files);
    for (threads, ends, html) in [(1, false, true), (0, false, true), (4, true, true), (0, false, false)] {
        let o = ReadOpts { html, threads, ..Default::default() };
        let (text, n, nfiles, local_text, notes) = old_way(&specs, &d, &list, &o, ends);
        let got = read::read_defs(&specs, &d, &list, &o, ends, true);
        let what = format!("threads={threads} ends={ends} html={html}");
        common::same_text(&text, &got.text, &format!("정의 표 {what}"));
        let mut rows = got.local;
        rows.sort();
        rows.dedup();
        common::same_text(&local_text, &report::tsv(&rows), &format!("같은 파일 안 부름 {what}"));
        assert_eq!((n, nfiles), (got.n, got.files), "{what}");
        assert_eq!(notes, got.notes, "{what}");
        assert!(!got.text.is_empty() && got.n > 100, "시험 말뭉치가 비었다: {}", got.n);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn serve_with_defs_writes_the_same_two_tables_as_the_defs_command() {
    let files = corpus_with_extras();
    let d = common::temp("p10-serve-defs");
    common::write(&d, &files);
    let all: Vec<String> = files.iter().map(|(f, _)| f.clone()).collect();
    // 띄워 둔 읽개의 목록 = 짝수째 + PHP(HTML 조각을 따로 읽는 길) — 나머지는 정의 목록만의 파일
    let served: Vec<String> = all.iter().enumerate().filter(|(i, f)| i % 2 == 0 || f.ends_with(".php")).map(|(_, f)| f.clone()).collect();
    assert!(served.len() < all.len() && served.iter().any(|f| f.ends_with("page.php")));
    let (all_list, served_list) = (d.join("all.list"), d.join("served.list"));
    std::fs::write(&all_list, all.join("\n")).unwrap();
    std::fs::write(&served_list, served.join("\n")).unwrap();

    // 따로 돌리는 defs
    let (want_defs, want_local) = (d.join("want.tsv"), d.join("want.local"));
    let out = Command::new(bin()).arg("defs").arg(&d).arg("--files").arg(&all_list).arg("--ends").arg("--local").arg(&want_local).arg("--out").arg(&want_defs).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    // 정의 목록을 함께 내는 serve
    let (got_defs, got_local) = (d.join("got.tsv"), d.join("got.local"));
    let mut child = Command::new(bin())
        .arg("serve")
        .arg(&d)
        .arg("--files")
        .arg(&served_list)
        .arg("--out")
        .arg(d.join("sites.tsv"))
        .arg("--delta")
        .arg(d.join("sites.delta"))
        .arg("--defs")
        .arg(&all_list)
        .arg("--defs-out")
        .arg(&got_defs)
        .arg("--defs-local")
        .arg(&got_local)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut ready).unwrap();
    drop(child.stdin.take()); // stdin 을 닫으면 읽개가 끝난다
    child.wait().unwrap();
    assert!(ready.starts_with("ready ") && ready.trim_end().ends_with(" delta defs"), "{ready:?}");
    let (want, got) = (std::fs::read_to_string(&want_defs).unwrap(), std::fs::read_to_string(&got_defs).unwrap());
    assert!(want.lines().count() > 100, "시험 말뭉치가 비었다");
    common::same_text(&want, &got, "정의 표");
    common::same_text(&std::fs::read_to_string(&want_local).unwrap(), &std::fs::read_to_string(&got_local).unwrap(), "같은 파일 안 부름 표");

    // --defs 를 안 주면 ready 줄에 defs 가 없다(옛 부름과 같다)
    let mut plain = Command::new(bin()).arg("serve").arg(&d).arg("--files").arg(&served_list).arg("--out").arg(d.join("p.tsv")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(plain.stdout.take().unwrap()).read_line(&mut line).unwrap();
    drop(plain.stdin.take());
    plain.wait().unwrap();
    assert!(line.starts_with("ready ") && !line.contains("defs"), "{line:?}");
    let _ = std::fs::remove_dir_all(&d);
}
