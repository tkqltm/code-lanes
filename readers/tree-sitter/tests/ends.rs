//! 정의의 끝 줄(@def 노드의 마지막 줄)과 부름을 담은 정의 — 같은 파일 안 부름(local.rs)과 "어느 함수 안인가"가 여기에 기댄다.

mod common;

use code_lanes_tsread::read::{self, ReadOpts};
use code_lanes_tsread::resolve::FileFacts;
use code_lanes_tsread::{report, spec};

/// 파일들을 정의 목록을 낼 때처럼(PHP 안 <script> 까지) 읽는다
fn read_html(files: &[(&str, &str)]) -> Vec<FileFacts> {
    let owned: Vec<(String, String)> = files.iter().map(|(f, t)| (f.to_string(), t.to_string())).collect();
    let d = common::temp("ends");
    common::write(&d, &owned);
    let specs = spec::load(None).unwrap();
    let list: Vec<String> = owned.iter().map(|(f, _)| f.clone()).collect();
    let (facts, notes) = read::read_files(&specs, &d, &list, &ReadOpts { html: true, ..Default::default() });
    let _ = std::fs::remove_dir_all(&d);
    assert!(notes.is_empty(), "{notes:?}");
    facts
}

/// 정의 목록(--ends) → (파일, 이름, 이름 줄, 끝 줄)
fn ends_of(facts: &[FileFacts]) -> Vec<(String, String, u32, u32)> {
    let specs = spec::load(None).unwrap();
    let (text, _) = report::defs_tsv(&specs, facts, true);
    text.lines()
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            assert_eq!(c.len(), 7, "{l}");
            (c[0].to_string(), c[3].to_string(), c[1].parse().unwrap(), c[6].parse().unwrap())
        })
        .collect()
}

#[test]
fn def_end_lines_cover_bodies() {
    let files = [
        ("a.go", "package p\n\nfunc one() int { return 1 }\n\nfunc two(\n\ta int,\n) int {\n\treturn a\n}\n"),
        // 데코레이터 줄은 정의 밖 — 이름 줄부터 몸 끝까지
        ("b.py", "@deco\ndef f():\n    pass\n\n\nclass C:\n    def m(self):\n        x = 1\n        return x\n"),
        // 애너테이션은 메서드 노드 안 — 이름 줄은 2, 끝은 4
        ("A.java", "class A { @Override\n    public void run() {\n        go();\n    }\n}\n"),
        ("c.ts", "export const f = (a: number) => {\n  return a\n}\nconst g = () => 1\n"),
        // 매크로 노드는 줄 바꿈까지 품어 다음 줄 첫 칸에서 끝난다 — 그 앞줄이 끝
        ("d.c", "#define SQ(x) ((x) * (x))\nint add(int a, int b)\n{\n    return a + b;\n}\n"),
        ("e.rb", "class K\n  def m\n    1\n  end\nend\n"),
        ("f.rs", "pub struct S;\n\nimpl S {\n    pub fn go(&self) -> u32 {\n        1\n    }\n}\n"),
        // PHP 안 <script> — HTML 로 다시 읽어도 줄이 그대로
        ("g.php", "<?php\nfunction p() {\n}\n?>\n<script>\nfunction js_fn() {\n  return 1;\n}\n</script>\n"),
        // HTML 안 script 는 끼운 글 — 앞 줄 수(line0)를 끝 줄에도 더한다
        ("h.html", "<html>\n<body>\n<script>\nfunction h() {\n  return 1;\n}\n</script>\n</body>\n</html>\n"),
    ];
    let got = ends_of(&read_html(&files));
    let want: Vec<(&str, &str, u32, u32)> = vec![
        ("a.go", "one", 3, 3),
        ("a.go", "two", 5, 9),
        ("b.py", "f", 2, 3),
        ("b.py", "C", 6, 9),
        ("b.py", "m", 7, 9),
        ("A.java", "A", 1, 5),
        ("A.java", "run", 2, 4),
        ("c.ts", "f", 1, 3),
        ("c.ts", "g", 4, 4),
        ("d.c", "SQ", 1, 1),
        ("d.c", "add", 2, 5),
        ("e.rb", "K", 1, 5),
        ("e.rb", "m", 2, 4),
        ("f.rs", "S", 1, 1),
        ("f.rs", "go", 4, 6),
        ("g.php", "p", 2, 3),
        ("g.php", "js_fn", 6, 8),
        ("h.html", "h", 4, 6),
    ];
    let want: Vec<(String, String, u32, u32)> = want.into_iter().map(|(f, n, l, e)| (f.to_string(), n.to_string(), l, e)).collect();
    assert_eq!(got, want);
}

#[test]
fn calls_know_their_enclosing_def() {
    let files = [
        // 함수 literal 은 정의가 아니다 — 둘러싼 함수가 담는다. 꾸러미 변수 첫 값의 부름은 담는 것이 없다
        ("a.go", "package p\n\nvar x = mk()\n\nfunc f() {\n\tfunc() { g() }()\n}\n"),
        // 여럿이 담으면 가장 좁은 것. 클래스 몸(메서드 밖)의 부름은 담는 함수가 없다
        ("b.py", "def outer():\n    def inner():\n        a()\n    b()\n\nclass C:\n    y = d()\n\n    def m(self):\n        e()\n"),
        ("A.java", "class A {\n    int n = first();\n    void m() {\n        second();\n    }\n}\n"),
        ("c.ts", "const h = () => {\n  third()\n}\n"),
    ];
    let facts = read_html(&files);
    let mut got: Vec<(String, String, Option<String>)> = Vec::new();
    for f in &facts {
        for p in &f.facts.parts {
            for c in &p.calls {
                got.push((f.path.clone(), c.name.clone(), c.caller.map(|i| p.defs[i as usize].name.clone())));
            }
        }
    }
    let want = [
        ("a.go", "mk", None),
        ("a.go", "g", Some("f")),
        ("b.py", "a", Some("inner")),
        ("b.py", "b", Some("outer")),
        ("b.py", "d", None),
        ("b.py", "e", Some("m")),
        ("A.java", "first", None),
        ("A.java", "second", Some("m")),
        ("c.ts", "third", Some("h")),
    ];
    for (file, name, caller) in want {
        let found = got.iter().find(|(f, n, _)| f == file && n == name).unwrap_or_else(|| panic!("{file} 의 부름 {name} 이 없다: {got:?}"));
        assert_eq!(found.2.as_deref(), caller, "{file} 의 {name}");
    }
}

#[test]
fn every_fixture_def_ends_at_or_after_its_line() {
    let facts = common::facts(&common::corpus());
    let specs = spec::load(None).unwrap();
    let mut n = 0;
    let mut bad: Vec<String> = Vec::new();
    for f in &facts {
        for p in &f.facts.parts {
            for d in &p.defs {
                n += 1;
                if d.end < d.line {
                    bad.push(format!("{} {} {}: {} < {}", specs[p.lang].id, f.path, d.name, d.end, d.line));
                }
            }
        }
    }
    assert!(n > 500, "말뭉치 정의가 너무 적다: {n}");
    assert!(bad.is_empty(), "끝 줄이 이름 줄보다 앞: {bad:#?}");
}

#[test]
fn defs_default_has_six_columns() {
    let facts = common::facts(&common::corpus());
    let specs = spec::load(None).unwrap();
    let (six, n) = report::defs_tsv(&specs, &facts, false);
    let (seven, _) = report::defs_tsv(&specs, &facts, true);
    // 함수를 담은 이름(`held`)은 표시 칸이 있는 표에만 나온다 — 여섯 칸 표에서는 진짜 함수와 가를 수 없다
    let seven: Vec<&str> = seven.lines().filter(|l| !l.ends_with("\theld")).collect();
    assert_eq!(n, seven.len());
    assert!(n > 500);
    for (a, b) in six.lines().zip(seven) {
        assert_eq!(a.matches('\t').count(), 5, "{a}");
        // 앞 6칸은 같고 일곱째 칸(끝 줄)만 더한다 — `@listed` 를 단 const · module · type 정의는 여덟째 칸 `listed` 도
        let b = b.strip_suffix("\tlisted").unwrap_or(b);
        let (head, end) = b.rsplit_once('\t').unwrap();
        assert_eq!(head, a);
        assert!(end.parse::<u32>().unwrap() >= a.split('\t').nth(1).unwrap().parse::<u32>().unwrap(), "{b}");
    }
}

#[test]
fn ends_flag_adds_the_seventh_column_to_defs() {
    let d = common::temp("ends-flag");
    common::write(&d, &[("b.py".to_string(), "def f():\n    pass\n".to_string())]);
    let run = |extra: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread")).arg("defs").arg(&d).args(extra).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(run(&[]), "b.py\t1\tfunction\tf\t\tpython\n");
    assert_eq!(run(&["--ends"]), "b.py\t1\tfunction\tf\t\tpython\t2\n");
    let _ = std::fs::remove_dir_all(&d);
}
