//! 고약한 입력 — 파서가 입력 길이의 제곱으로 느려지는 파일 하나가 읽개 전체를 붙잡지 않고(파싱 윗선), 읽다 죽은 파일은 일지에 남는다(일지).
//! 모두 명령(code-lanes-tsread)을 환경 변수와 함께 돌려 본다 — 서버가 부르는 꼴 그대로다.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// 닫히지 않은 따옴표가 줄마다 이어진 C# — 문법(파서)이 입력 길이의 제곱으로 느려진다(이 기계에서 2만 줄 약 3초 · 3만 줄 약 6초)
fn slow_cs(lines: usize) -> String {
    format!("class Bad {{ void F() {{\n{}}} }}\n", "\"abc\n".repeat(lines))
}

/// 정의 9만 개짜리 ini — 문법은 0.2초에 읽지만 읽은 뒤 정의를 담는 곳에 잇는 몫이 정의 수의 제곱이다(이 기계에서 수십 초)
fn slow_ini(sections: usize) -> String {
    (0..sections).map(|i| format!("[s{i}]\n")).collect()
}

fn put(root: &Path, rel: &str, text: &str) {
    std::fs::write(root.join(rel), text).unwrap();
}

/// 환경을 비운 명령 — 시험이 필요한 변수만 켠다
fn tsread(cmd: &str, root: &Path, list: &str) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread"));
    for v in ["CODE_LANES_TSREAD_PARSE_MS", "CODE_LANES_TSREAD_FILE_MS", "CODE_LANES_TSREAD_JOURNAL", "CODE_LANES_TSREAD_QUERIES", "CODE_LANES_TSREAD_LAPS", "CODE_LANES_TSREAD_THREADS"] {
        c.env_remove(v);
    }
    c.arg(cmd).arg(root).arg("--files").arg(root.join(list));
    c
}

/// 일지 글 → 읽고 있던 파일들 — 칸은 4096바이트, 칸마다 `경로 NUL`(journal.rs 의 꼴을 바이트로 따로 읽는다)
fn in_flight(journal: &Path) -> Vec<String> {
    let bytes = std::fs::read(journal).unwrap_or_default();
    bytes.chunks(4096).filter_map(|slot| slot.iter().position(|&b| b == 0).filter(|&e| e > 0).map(|e| String::from_utf8_lossy(&slot[..e]).into_owned())).collect()
}

fn stderr_of(c: &mut Command) -> (bool, String, String) {
    let out = c.output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn a_slow_parse_is_cut_and_the_other_files_are_still_read() {
    let d = common::temp("slow-parse");
    put(&d, "bad.cs", &slow_cs(30_000));
    put(&d, "ok.cs", "class Ok {\n    void G() {}\n    void H() { G(); }\n}\n");
    put(&d, "list", "bad.cs\nok.cs\n");
    for cmd in ["defs", "sites"] {
        let (ok, out, err) = stderr_of(tsread(cmd, &d, "list").env("CODE_LANES_TSREAD_PARSE_MS", "200"));
        assert!(ok, "{cmd}: {err}");
        assert!(err.lines().any(|l| l == "알림: 시간 넘음 1개: bad.cs"), "{cmd}: 느린 파일을 못 읽은 것으로 알리지 않았다\n{err}");
        if cmd == "defs" {
            assert!(out.contains("ok.cs\t1\tclass\tOk\t"), "{out}");
            assert!(!out.contains("bad.cs"), "끊긴 파일의 반쪽이 남았다: {out}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_parse_limit_can_be_turned_off_or_tightened_by_the_environment() {
    let d = common::temp("parse-env");
    // 한 번 읽는 데 1초쯤 걸리는 길이 — 1ms 윗선에는 걸리고, 끄면(0) 끝까지 읽는다
    put(&d, "mid.cs", &slow_cs(12_000));
    put(&d, "list", "mid.cs\n");
    let (ok, out, err) = stderr_of(tsread("defs", &d, "list").env("CODE_LANES_TSREAD_PARSE_MS", "1"));
    assert!(ok && err.contains("알림: 시간 넘음 1개: mid.cs") && !out.contains("mid.cs"), "{out}{err}");
    let (ok, out, err) = stderr_of(tsread("defs", &d, "list").env("CODE_LANES_TSREAD_PARSE_MS", "0"));
    assert!(ok && !err.contains("시간 넘음") && out.contains("mid.cs\t1\tclass\tBad\t"), "{out}{err}");
    let _ = std::fs::remove_dir_all(&d);
}

/// 파싱이 아닌 몫(질의 맞추기 · 정의를 담는 곳에 잇기)이 느려지는 파일은 파일 윗선(FILE_MS)이 끊는다 — 파싱 윗선만으로는 안 걸린다
#[test]
fn the_file_limit_also_covers_what_comes_after_the_parse() {
    let d = common::temp("file-limit");
    put(&d, "huge.ini", &slow_ini(90_000));
    put(&d, "ok.ini", "[main]\nname = x\n");
    put(&d, "list", "huge.ini\nok.ini\n");
    let (ok, out, err) = stderr_of(tsread("defs", &d, "list").env("CODE_LANES_TSREAD_PARSE_MS", "0").env("CODE_LANES_TSREAD_FILE_MS", "3000"));
    assert!(ok && err.contains("알림: 시간 넘음 1개: huge.ini"), "{err}");
    assert!(out.contains("ok.ini\t1\t") && !out.contains("huge.ini"), "{out}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_file_that_dies_mid_read_stays_named_in_the_journal() {
    let d = common::temp("journal");
    put(&d, "bad.cs", &slow_cs(30_000));
    put(&d, "list", "bad.cs\n");
    let journal = d.join("journal");
    // 윗선을 꺼서 오래 읽게 하고, 읽는 중에 SIGKILL — 읽개가 scanner assert · 분할 오류로 죽는 것과 같은 꼴(마지막 말을 못 한다)
    let mut child = tsread("defs", &d, "list").env("CODE_LANES_TSREAD_PARSE_MS", "0").env("CODE_LANES_TSREAD_JOURNAL", &journal).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let start = Instant::now();
    while !in_flight(&journal).contains(&"bad.cs".to_string()) {
        assert!(start.elapsed() < Duration::from_secs(20), "일지에 읽는 파일이 안 떴다: {:?}", in_flight(&journal));
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(in_flight(&journal), ["bad.cs"], "죽은 뒤에도 범인이 남아야 한다");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_journal_is_empty_after_a_clean_run_and_off_without_the_variable() {
    let d = common::temp("journal-clean");
    put(&d, "a.sh", "g() { :; }\n");
    put(&d, "b.py", "def h():\n    pass\n");
    put(&d, "list", "a.sh\nb.py\n");
    for cmd in ["defs", "sites"] {
        let journal: PathBuf = d.join(format!("journal-{cmd}"));
        let (ok, _, err) = stderr_of(tsread(cmd, &d, "list").env("CODE_LANES_TSREAD_JOURNAL", &journal));
        assert!(ok, "{cmd}: {err}");
        assert!(journal.is_file(), "{cmd}: 일지를 만들지 않았다");
        assert!(in_flight(&journal).is_empty(), "{cmd}: 다 읽은 뒤에 남은 이름 {:?}", in_flight(&journal));
    }
    // 변수가 없거나 비어 있으면 아무 일도 하지 않는다 — 파일을 만들지 않고, 알림도 없다
    let before = std::fs::read_dir(&d).unwrap().count();
    for empty in [None, Some("")] {
        let mut c = tsread("defs", &d, "list");
        if let Some(v) = empty {
            c.env("CODE_LANES_TSREAD_JOURNAL", v);
        }
        let (ok, _, err) = stderr_of(c.current_dir(&d));
        assert!(ok && !err.contains("일지"), "{err}");
    }
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), before, "변수가 없는데 파일이 생겼다");
    // 열 수 없는 곳이면 일지 없이 읽고 알린다
    let (ok, out, err) = stderr_of(tsread("defs", &d, "list").env("CODE_LANES_TSREAD_JOURNAL", d.join("no/such/dir/journal")));
    assert!(ok && out.contains("a.sh\t1\tfunction\tg\t") && err.contains("알림: 일지를 못 열었다"), "{out}{err}");
    let _ = std::fs::remove_dir_all(&d);
}
