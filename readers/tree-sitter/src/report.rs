//! 읽고 푼 것 → 글(쓰임 표 · 정의 표 · 요약 · dump). 글을 만들기만 하고 내는 곳은 부르는 쪽이 정한다.
//!
//! 쓰임 표 한 줄 = 쓴 파일 \t 줄 \t 정의 파일 \t 이름 \t 종류(call · import) \t 정의 줄 \t 등급 \t 이은 방식.
//! 정의 표 한 줄 = 파일 \t 줄(이름이 있는 줄) \t 종류(function · method · class …) \t 이름 \t 담는 곳 \t 언어 id [\t 끝 줄(`defs --ends`) [\t listed | held]].
//! 여덟째 칸 `listed` 는 `@listed` 를 단 const · module · type 정의에, `held` 는 함수를 담은 변수 · 열쇠(종류 칸은 function · method)에만 붙는다(`defs --ends` 만 — 그 밖의 줄은 일곱 칸 그대로).

use crate::extract::{self, Facts, Skip};
use crate::resolve::{FileFacts, Row};
use crate::spec::{Kind, Spec};
use std::collections::BTreeMap;
use std::fmt::Write;

/// 줄들 → 쓰임 표 글(줄마다 끝에 줄바꿈)
pub fn tsv(rows: &[Row]) -> String {
    let mut text = String::new();
    for r in rows {
        r.write_tsv(&mut text);
        text.push('\n');
    }
    text
}

/// (이은 방식, 등급)마다 줄 수
pub type Tally = BTreeMap<(&'static str, &'static str), usize>;

pub fn tally(rows: &[Row]) -> Tally {
    let mut by = Tally::new();
    for r in rows {
        *by.entry((r.strategy, r.grade)).or_default() += 1;
    }
    by
}

/// 정의 표(TSV)와 줄 수. 한 파일에 언어가 여럿이면(HTML · PHP 안 script) 몫마다. 같은 (줄, 종류, 이름)은 한 번.
/// ends 면 일곱째 칸에 정의의 마지막 줄을 더한다(앞 6칸은 그대로). `@listed` 를 단 const · module · type 정의는 여덟째 칸에 `listed` 도 적는다.
pub fn defs_tsv(specs: &[Spec], facts: &[FileFacts], ends: bool) -> (String, usize) {
    let (mut text, mut n) = (String::new(), 0);
    for f in facts {
        // 끝 줄은 맨 뒤 — 앞 다섯의 차례와 겹칠 때 남는 줄이 끝 줄에 흔들리지 않게
        let mut rows: Vec<(u32, &str, String, String, &str, u32, &str)> = Vec::new();
        for p in &f.facts.parts {
            for d in p.defs.iter().chain(&p.listed_defs) {
                let (kind, mark) = match d.kind {
                    // --ends 없는 표에는 표시 칸이 없어 진짜 함수와 가를 수 없다
                    Kind::Held if !ends => continue,
                    Kind::Held => (if d.container.is_empty() { Kind::Function } else { Kind::Method }, "held"),
                    Kind::Const | Kind::Module | Kind::Type if d.listed => (d.kind, "listed"),
                    k => (k, ""),
                };
                rows.push((d.line, kind.name(), d.name.replace(extract::DOT, "."), d.container.replace(extract::DOT, "."), specs[p.lang].id.as_str(), d.end, mark));
            }
        }
        rows.sort();
        // 겹친 (줄, 종류, 이름)은 첫 줄을 남기되 끝은 그 가운데 가장 뒤
        rows.dedup_by(|a, b| {
            let same = (a.0, a.1, &a.2) == (b.0, b.1, &b.2);
            if same {
                b.5 = b.5.max(a.5);
                // 진짜 함수와 겹치면(한 줄에 눌러 담은 파일) 진짜 쪽이다
                b.6 = if a.6 == "held" || b.6 == "held" { b.6.min(a.6) } else { b.6.max(a.6) };
            }
            same
        });
        for (line, kind, name, container, lang, end, mark) in rows {
            text.push_str(&format!("{}\t{line}\t{kind}\t{name}\t{container}\t{lang}", f.path));
            if ends {
                let _ = write!(text, "\t{end}");
                if !mark.is_empty() {
                    text.push('\t');
                    text.push_str(mark);
                }
            }
            text.push('\n');
            n += 1;
        }
    }
    (text, n)
}

/// 건너뛴 파일 알림(표준 오류에 낼 줄) — 까닭마다 한 줄, 파일은 셋까지 적는다
pub fn skip_notes(skipped: &[(&str, Skip)]) -> Vec<String> {
    let line = |what: &str, big: bool| {
        let mut paths: Vec<&str> = skipped.iter().filter(|(_, s)| matches!(s, Skip::TooBig { .. }) == big).map(|(p, _)| *p).collect();
        paths.sort_unstable();
        paths.dedup();
        let more = if paths.len() > 3 { " …" } else { "" };
        (!paths.is_empty()).then(|| format!("{what} {}개: {}{more}", paths.len(), paths[..paths.len().min(3)].join(", ")))
    };
    [line("너무 큼", true), line("시간 넘음", false)].into_iter().flatten().collect()
}

/// 파일 하나에서 뽑은 정의 · 부름 · 가져오기(질의를 고칠 때 보는 글)
pub fn dump_text(specs: &[Spec], path: &str, f: &Facts) -> String {
    let mut out = String::new();
    // String 에 쓰기는 실패하지 않는다
    let _ = writeln!(out, "# {path} — 못 읽은 자리 {}", f.errors);
    for p in &f.parts {
        let _ = writeln!(out, "## {} 꾸러미={}{}", specs[p.lang].id, p.package.as_deref().unwrap_or("-"), p.bind.as_deref().map(|b| format!(" 가져오는 이름={b}")).unwrap_or_default());
        for d in &p.defs {
            let _ = writeln!(out, "def\t{}\t{}\t{}\t{}{}", d.line, d.kind.name(), d.container, d.name.replace(extract::DOT, "."), if d.broken { "\t못읽음" } else { "" });
        }
        for c in &p.calls {
            let _ = writeln!(out, "{}\t{}\t{}\t{}{}", if c.new { "new" } else { "call" }, c.line, c.recv.as_deref().unwrap_or("-"), c.name.replace(extract::DOT, "."), if c.broken { "\t못읽음" } else { "" });
        }
        for i in &p.imports {
            let _ = writeln!(out, "import\t{}\tpath={}\tmodule={}\talias={}\titems={}", i.line, i.path.as_deref().unwrap_or("-"), i.module.as_deref().unwrap_or("-"), i.alias.as_deref().unwrap_or("-"), i.items.join(","));
        }
    }
    out
}

/// 언어마다 읽은 수 · 이은 방식마다 줄 수(표준 오류에 낼 줄들)
pub fn summary(specs: &[Spec], facts: &[FileFacts], rows: &[Row], read_s: f64, all_s: f64) -> Vec<String> {
    summary_of(specs, facts, &tally(rows), read_s, all_s)
}

/// summary 와 같은 글 — 줄을 들고 있지 않고 세어 둔 것만 있을 때(serve)
pub fn summary_of(specs: &[Spec], facts: &[FileFacts], by_s: &Tally, read_s: f64, all_s: f64) -> Vec<String> {
    let mut by_lang: BTreeMap<&str, [usize; 6]> = BTreeMap::new();
    for f in facts {
        for (i, p) in f.facts.parts.iter().enumerate() {
            let e = by_lang.entry(specs[p.lang].id.as_str()).or_default();
            if i == 0 {
                e[0] += 1;
                e[4] += f.facts.errors;
                e[5] += usize::from(f.facts.errors > 0);
            }
            e[1] += p.defs.len();
            e[2] += p.calls.len();
            e[3] += p.imports.len();
        }
    }
    let mut out: Vec<String> = by_lang.iter().map(|(l, [n, d, c, i, err, bad])| format!("{l}: 파일 {n} · 정의 {d} · 부름 {c} · 가져오기 {i} · 못 읽은 자리 {err}(파일 {bad})")).collect();
    let s: Vec<String> = by_s.iter().map(|((k, g), v)| format!("{k} {v}({g})")).collect();
    out.push(format!("줄 {} — {} · 읽기 {read_s:.2}초 · 모두 {all_s:.2}초", by_s.values().sum::<usize>(), s.join(" · ")));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::{read_files, ReadOpts};
    use crate::spec;

    #[test]
    fn defs_list_every_definition_with_kind_line_and_language() {
        let d = std::env::temp_dir().join(format!("code-lanes-tsread-defs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("p")).unwrap();
        let files = [
            ("p/a.go", "package p\n\ntype T struct{}\n\ntype ID string\n\nfunc (t *T) Run() {}\n\nfunc helper() int { return 1 }\n"),
            ("b.py", "class C:\n    def m(self):\n        pass\n\n@deco\ndef f():\n    pass\n"),
            ("c.ts", "export const api = {\n  list: () => 1,\n}\nexport function g() {}\n"),
            ("README.md", "# 읽지 않는다\n"),
            // PHP 틀 안 <script> — 끼운 PHP 로 나뉜 조각도 이어 읽는다
            ("t.php", "<?php function php_f() {} ?>\n<script>\n$(function() {\n<?php if ($x) { ?>\n  go();\n<?php } ?>\n});\nfunction set_value(obj) {\n  obj.value = \"<?php echo $v ?>\";\n}\n</script>\n"),
        ];
        for (f, t) in files {
            std::fs::write(d.join(f), t).unwrap();
        }
        let specs = spec::load(None).unwrap();
        let list: Vec<String> = files.iter().map(|(f, _)| f.to_string()).collect();
        let (facts, notes) = read_files(&specs, &d, &list, &ReadOpts { html: true, ..Default::default() });
        let _ = std::fs::remove_dir_all(&d);
        assert!(notes.is_empty(), "{notes:?}");
        let (text, n) = defs_tsv(&specs, &facts, false);
        let want = "p/a.go\t3\tclass\tT\t\tgo\n\
                    p/a.go\t5\ttype\tID\t\tgo\n\
                    p/a.go\t7\tmethod\tRun\tT\tgo\n\
                    p/a.go\t9\tfunction\thelper\t\tgo\n\
                    b.py\t1\tclass\tC\t\tpython\n\
                    b.py\t2\tmethod\tm\tC\tpython\n\
                    b.py\t6\tfunction\tf\t\tpython\n\
                    c.ts\t1\ttype\tapi\t\ttypescript\n\
                    c.ts\t1\tvalue\tapi\t\ttypescript\n\
                    c.ts\t2\tmethod\tlist\tapi\ttypescript\n\
                    c.ts\t4\tfunction\tg\t\ttypescript\n\
                    t.php\t1\tfunction\tphp_f\t\tphp\n\
                    t.php\t8\tfunction\tset_value\t\tjavascript\n";
        assert_eq!(text, want);
        assert_eq!(n, 13);
        // 쓰임 표용 읽기(html = false)는 PHP 안 <script> 를 읽지 않는다 — 줄 풀이가 그대로
        let d2 = std::env::temp_dir().join(format!("code-lanes-tsread-defs2-{}", std::process::id()));
        std::fs::create_dir_all(&d2).unwrap();
        std::fs::write(d2.join("t.php"), files[4].1).unwrap();
        let (facts, _) = read_files(&specs, &d2, &["t.php".to_string()], &ReadOpts::default());
        let _ = std::fs::remove_dir_all(&d2);
        assert_eq!(defs_tsv(&specs, &facts, false).0, "t.php\t1\tfunction\tphp_f\t\tphp\n");
    }
}
