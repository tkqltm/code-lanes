//! 파일별 사실 캐시(cache.rs) — 켜도 · 꺼도 낸 표가 바이트까지 같고, 내용이 같은 파일은 다시 읽지 않고, 바뀐 것 · 깨진 것 · 질의가 바뀐 것은 조용히 다시 읽는다.
//! 모두 명령(code-lanes-tsread)을 환경 변수와 함께 돌려 본다 — 서버가 부르는 꼴 그대로다(CODE_LANES_TSREAD_CACHE 로 폴더를 준다).

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 한 번 돌린 결과 — 표(--out 파일 글), 표준 오류, 캐시 줄의 수들(없으면 None)
struct Ran {
    table: String,
    local: String,
    err: String,
    hit: Option<u64>,
    miss: Option<u64>,
}

fn tsread(cmd: &str, root: &Path, list: &Path, cache: Option<&Path>, queries: Option<&Path>, out: &Path) -> Ran {
    let mut c = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread"));
    for v in ["CODE_LANES_TSREAD_CACHE", "CODE_LANES_TSREAD_CACHE_MB", "CODE_LANES_TSREAD_QUERIES", "CODE_LANES_TSREAD_FILE_MS", "CODE_LANES_TSREAD_PARSE_MS", "CODE_LANES_TSREAD_JOURNAL"] {
        c.env_remove(v);
    }
    // 시계 윗선이 부하에 따라 파일을 끊으면 표가 달라진다 — 끈다
    c.env("CODE_LANES_TSREAD_FILE_MS", "0").env("CODE_LANES_TSREAD_PARSE_MS", "0").env("CODE_LANES_TSREAD_LAPS", "1");
    c.arg(cmd).arg(root).arg("--files").arg(list).arg("--out").arg(out);
    let local = out.with_extension("local");
    match cmd {
        "defs" => {
            c.arg("--ends").arg("--local").arg(&local);
        }
        "serve" => {
            c.stdin(Stdio::null());
        }
        _ => {}
    }
    if let Some(q) = queries {
        c.arg("--queries").arg(q);
    }
    if let Some(d) = cache {
        c.env("CODE_LANES_TSREAD_CACHE", d);
    }
    let o = c.output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(o.status.success(), "{cmd}: {err}");
    let num = |key: &str| err.lines().find_map(|l| l.split("cache\t").nth(1)).and_then(|l| l.split('\t').find_map(|f| f.strip_prefix(key)?.trim().parse::<u64>().ok()));
    Ran { table: std::fs::read_to_string(out).unwrap_or_default(), local: std::fs::read_to_string(&local).unwrap_or_default(), hit: num("hit "), miss: num("miss "), err }
}

/// 말뭉치(모든 언어의 시험 자료)를 디스크에 쓴 폴더 · 목록 · 쓴 파일 수
fn tree(tag: &str) -> (PathBuf, PathBuf, usize) {
    let d = common::temp(tag);
    let files = common::corpus();
    common::write(&d, &files);
    let list = d.join("list.txt");
    let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
    std::fs::write(&list, names.join("\n")).unwrap();
    (d, list, names.len())
}

#[test]
fn a_warm_cache_reads_nothing_again_and_gives_the_same_bytes() {
    let (d, list, n) = tree("cache-same");
    let cache = d.join("facts");
    for cmd in ["sites", "defs", "serve"] {
        let _ = std::fs::remove_dir_all(&cache);
        let plain = tsread(cmd, &d, &list, None, None, &d.join(format!("{cmd}-plain.tsv")));
        let cold = tsread(cmd, &d, &list, Some(&cache), None, &d.join(format!("{cmd}-cold.tsv")));
        let warm = tsread(cmd, &d, &list, Some(&cache), None, &d.join(format!("{cmd}-warm.tsv")));
        assert!(!plain.table.is_empty(), "{cmd}");
        assert_eq!((&cold.table, &cold.local), (&plain.table, &plain.local), "{cmd}: 처음 채우며 읽어도 표가 같다");
        assert_eq!((&warm.table, &warm.local), (&plain.table, &plain.local), "{cmd}: 따뜻한 캐시로 읽어도 표가 같다");
        assert_eq!(cold.hit, Some(0), "{cmd}: {}", cold.err);
        assert!(cold.miss.unwrap() > 100, "{cmd}: 읽은 파일 수 {n} 가운데 {:?}", cold.miss);
        assert_eq!(warm.miss, Some(0), "{cmd}: 다시 읽은 파일이 있다\n{}", warm.err);
        assert!(warm.hit.unwrap() > 100, "{cmd}: {:?}", warm.hit);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn only_the_edited_file_is_read_again() {
    let (d, list, _) = tree("cache-edit");
    let cache = d.join("facts");
    let first = tsread("sites", &d, &list, Some(&cache), None, &d.join("a.tsv"));
    let warm = tsread("sites", &d, &list, Some(&cache), None, &d.join("b.tsv"));
    assert_eq!(warm.miss, Some(0));
    // 파이썬 파일 하나에 정의를 더한다
    let f = common::corpus().into_iter().find(|(p, _)| p.starts_with("python/") && p.ends_with(".py")).unwrap().0;
    let old = std::fs::read_to_string(d.join(&f)).unwrap();
    std::fs::write(d.join(&f), format!("{old}\n\ndef brand_new_function_for_the_cache_test(a):\n    return a\n")).unwrap();
    let after = tsread("sites", &d, &list, Some(&cache), None, &d.join("c.tsv"));
    assert_eq!(after.miss, Some(1), "{}", after.err);
    assert_eq!(after.hit, warm.hit.map(|h| h - 1));
    let plain = tsread("sites", &d, &list, None, None, &d.join("d.tsv"));
    assert_eq!(after.table, plain.table, "고친 뒤에도 캐시 없이 읽은 것과 같다");
    // 되돌리면 앞서 맡긴 옛 내용이 적중한다
    std::fs::write(d.join(&f), &old).unwrap();
    let back = tsread("sites", &d, &list, Some(&cache), None, &d.join("e.tsv"));
    assert_eq!((back.miss, &back.table), (Some(0), &first.table));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn changing_a_query_file_empties_the_cache() {
    let (d, list, _) = tree("cache-queries");
    let cache = d.join("facts");
    let q = d.join("queries");
    copy_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("queries"), &q);
    let cold = tsread("sites", &d, &list, Some(&cache), Some(&q), &d.join("a.tsv"));
    let warm = tsread("sites", &d, &list, Some(&cache), Some(&q), &d.join("b.tsv"));
    assert_eq!((cold.hit, warm.miss), (Some(0), Some(0)), "{}", warm.err);
    // 질의 한 글자를 바꾼다(주석 한 줄 — 읽는 법은 그대로여도 지문이 달라 버린다. 질의 파일이 바뀌었다는 것만 본다)
    let tags = q.join("python").join("tags.scm");
    let text = std::fs::read_to_string(&tags).unwrap();
    std::fs::write(&tags, format!("; 시험으로 더한 줄\n{text}")).unwrap();
    let changed = tsread("sites", &d, &list, Some(&cache), Some(&q), &d.join("c.tsv"));
    assert_eq!(changed.hit, Some(0), "질의가 바뀌었는데 옛 사실을 썼다\n{}", changed.err);
    assert!(changed.err.contains("사실 캐시 머리가 다르다"), "{}", changed.err);
    assert_eq!(changed.table, warm.table, "주석만 바꿨으니 표는 같다");
    // 다시 한 번은 바뀐 질의 아래에서 적중한다
    let again = tsread("sites", &d, &list, Some(&cache), Some(&q), &d.join("d.tsv"));
    assert_eq!(again.miss, Some(0));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_damaged_pack_is_ignored_and_the_tables_stay_the_same() {
    let (d, list, _) = tree("cache-damage");
    let cache = d.join("facts");
    let plain = tsread("sites", &d, &list, None, None, &d.join("p.tsv"));
    let _ = tsread("sites", &d, &list, Some(&cache), None, &d.join("a.tsv"));
    let pack = cache.join(cache::FILE);
    let clean = std::fs::read(&pack).unwrap();
    // ① 가운데 바이트들이 뒤집혔다 ② 꼬리가 잘렸다 ③ 쓰레기 ④ 비었다 ⑤ 머리만 있다
    let mut flipped = clean.clone();
    for i in (clean.len() / 3..clean.len() / 3 + 40).step_by(3) {
        flipped[i] ^= 0xa5;
    }
    let cases: Vec<(&str, Vec<u8>)> = vec![("뒤집힘", flipped), ("잘림", clean[..clean.len() - 1001].to_vec()), ("쓰레기", b"garbage garbage".to_vec()), ("빔", Vec::new()), ("머리만", clean[..64].to_vec())];
    for (name, bytes) in cases {
        std::fs::write(&pack, bytes).unwrap();
        let got = tsread("sites", &d, &list, Some(&cache), None, &d.join("x.tsv"));
        assert_eq!(got.table, plain.table, "{name}: 깨진 캐시가 표를 바꿨다\n{}", got.err);
        // 한 번 읽고 나면 캐시는 다시 쓸 만하다
        let healed = tsread("sites", &d, &list, Some(&cache), None, &d.join("y.tsv"));
        assert_eq!(healed.table, plain.table, "{name}");
        assert_eq!(healed.miss, Some(0), "{name}: 깨진 캐시를 고치지 못했다\n{}", healed.err);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_unwritable_cache_folder_changes_nothing() {
    let (d, list, _) = tree("cache-nowrite");
    let plain = tsread("sites", &d, &list, None, None, &d.join("p.tsv"));
    // 폴더 자리에 일반 파일이 있다 — 폴더를 못 만든다
    let blocker = d.join("not-a-folder");
    std::fs::write(&blocker, "x").unwrap();
    let got = tsread("sites", &d, &list, Some(&blocker.join("facts")), None, &d.join("a.tsv"));
    assert_eq!(got.table, plain.table);
    assert!(got.err.contains("사실 캐시를 못 열었다"), "{}", got.err);
    let _ = std::fs::remove_dir_all(&d);
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

use code_lanes_tsread::cache;
