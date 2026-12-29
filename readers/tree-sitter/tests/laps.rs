//! 풀기 단계별 시간(lap 줄)은 CODE_LANES_TSREAD_LAPS=1 일 때만 표준 오류에 나오고, 표(stdout · --out)는 켜든 끄든 같아야 한다.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `sites` 에서 나와야 하는 단계 이름과 차례
const SITES: [&str; 14] = ["read", "tables", "tails", "prefixes", "imports", "local_first", "rows", "sort", "dedup", "emit", "free-repo", "tsv", "write", "total"];

/// `serve` 한 바퀴 — 바퀴마다 드는 것을 빠짐없이 센다(stat · parse · held 는 read 안)
const SERVE: [&str; 21] = [
    "read", "stat", "parse", "held", "tables", "tails", "prefixes", "imports", "local_first", "rows", "sort", "dedup", "emit", "free-repo", "tsv", "summary", "rehold", "list", "write", "free-round", "total",
];

/// 파일 둘짜리 ts 저장소와 그 옆의 빈 HOME
fn repo(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("code-lanes-tsread-laps-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("src")).unwrap();
    std::fs::create_dir_all(d.join("home")).unwrap();
    std::fs::write(d.join("src/a.ts"), "export function load() {}\n").unwrap();
    std::fs::write(d.join("src/b.ts"), "import { load } from './a';\nload();\n").unwrap();
    std::fs::write(d.join("list"), "src/a.ts\nsrc/b.ts\n").unwrap();
    d
}

/// 읽개 명령 — 바깥의 설정 · 캐시를 보지 않게 HOME · XDG 를 임시 폴더로, lap 스위치는 인자대로만
fn tsread(d: &Path, laps: bool) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread"));
    let home = d.join("home");
    c.env("HOME", &home).env("XDG_CONFIG_HOME", &home).env("XDG_CACHE_HOME", &home).env("XDG_RUNTIME_DIR", &home).env_remove("CODE_LANES_TSREAD_QUERIES").env_remove("CODE_LANES_TSREAD_LAPS").env_remove("CODE_LANES_VERIFY");
    if laps {
        c.env("CODE_LANES_TSREAD_LAPS", "1");
    }
    c
}

/// `<앞>lap\t<이름>\t<ms>` 줄들의 이름. ms 가 0 이상의 수가 아니면 시험이 깨진다.
fn lap_names<'a>(stderr: &'a str, prefix: &str) -> Vec<&'a str> {
    stderr
        .lines()
        .filter_map(|l| l.strip_prefix(prefix)?.strip_prefix("lap\t"))
        .map(|l| {
            let (name, ms) = l.split_once('\t').expect("lap 줄은 이름과 ms 두 칸");
            assert!(ms.parse::<f64>().is_ok_and(|v| v >= 0.0), "ms 가 수가 아니다: {l}");
            name
        })
        .collect()
}

#[test]
fn laps_only_when_asked() {
    let d = repo("sites");
    let run = |laps: bool| tsread(&d, laps).arg("sites").arg(&d).arg("--files").arg(d.join("list")).output().unwrap();
    let off = run(false);
    let on = run(true);
    assert!(off.status.success() && on.status.success());
    assert!(String::from_utf8_lossy(&off.stdout).contains("src/b.ts\t2\tsrc/a.ts\tload\tcall"), "{}", String::from_utf8_lossy(&off.stdout));
    assert_eq!(off.stdout, on.stdout);
    let off_err = String::from_utf8_lossy(&off.stderr);
    let on_err = String::from_utf8_lossy(&on.stderr);
    assert!(!off_err.contains("lap\t"), "{off_err}");
    assert_eq!(lap_names(&on_err, ""), SITES, "{on_err}");

    // serve 는 ready 와 done 마다 한 벌, 다른 줄처럼 "문법 읽개: " 를 앞에 붙인다
    for laps in [false, true] {
        let out = d.join(if laps { "on.tsv" } else { "off.tsv" });
        let mut child = tsread(&d, laps).arg("serve").arg(&d).arg("--files").arg(d.join("list")).arg("--out").arg(&out).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let ready = lines.next().unwrap().unwrap();
        assert!(ready.starts_with("ready "), "{ready}");
        writeln!(stdin, "changed\tM:src/b.ts").unwrap();
        stdin.flush().unwrap();
        let done = lines.next().unwrap().unwrap();
        assert!(done.starts_with("done "), "{done}");
        drop(stdin);
        let end = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&end.stderr);
        if laps {
            assert_eq!(lap_names(&err, "문법 읽개: "), [SERVE, SERVE].concat(), "{err}");
        } else {
            assert!(!err.contains("lap\t"), "{err}");
        }
        assert_eq!(std::fs::read(&out).unwrap(), off.stdout, "serve 표는 sites 와 같다(켜든 끄든)");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// `CODE_LANES_VERIFY=1` 이면 serve 의 바뀜 바퀴마다 통째로 푼 것과 견준다(verify 단계가 tsv 뒤에 낀다). 처음은 이미 통째라 견주지 않는다.
/// 맞으면 다름 줄이 없고 표는 그대로다
#[test]
fn verify_env_checks_every_change_round() {
    let d = repo("verify");
    let out = d.join("t.tsv");
    let mut child = tsread(&d, true).env("CODE_LANES_VERIFY", "1").arg("serve").arg(&d).arg("--files").arg(d.join("list")).arg("--out").arg(&out).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(lines.next().unwrap().unwrap().starts_with("ready "));
    for src in ["import { load } from './a';\nload();\nload();\n", "load();\n"] {
        std::fs::write(d.join("src/b.ts"), src).unwrap();
        writeln!(stdin, "changed\tM:src/b.ts").unwrap();
        stdin.flush().unwrap();
        assert!(lines.next().unwrap().unwrap().starts_with("done "));
    }
    drop(stdin);
    let end = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&end.stderr);
    let mut checked = SERVE.to_vec();
    checked.insert(SERVE.iter().position(|n| *n == "tsv").unwrap() + 1, "verify");
    assert_eq!(lap_names(&err, "문법 읽개: "), [SERVE.to_vec(), checked.clone(), checked].concat(), "{err}");
    assert!(!err.contains("확인: 다름"), "{err}");
    let sites = tsread(&d, false).arg("sites").arg(&d).arg("--files").arg(d.join("list")).output().unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), sites.stdout);
    let _ = std::fs::remove_dir_all(&d);
}
