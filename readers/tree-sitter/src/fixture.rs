//! queries/<언어>/fixture.txt 시험 — 작은 가짜 저장소를 읽어 낸 줄이 기대와 꼭 같은지 본다.
//!
//! 꼴:
//! ```text
//! === src/a.c            ← 파일 하나 시작(경로)
//! (원문)
//! === src/b.h
//! (원문)
//! --- expect             ← 기대 줄: 쓴 파일 줄 정의 파일 이름 종류 이은 방식 (빈칸 · 탭으로 나눔, # 은 설명)
//! src/a.c 1 src/b.h b import import-path
//! src/a.c 3 src/b.c foo call imported
//! ? src/a.c 5 src/c.c bar call imported   ← 맞는 줄인데 아직 못 내는 것(핵심 코드 한계) — 없어도 틀림이 아니고 "못 함" 으로 알린다
//! src/a.c 7 src/d.c baz call imported INFERRED   ← 일곱째 칸이 있으면 등급도 본다
//! src/a.c 9 src/d.c:12 qux call imported          ← 정의 파일 뒤 :줄 이 있으면 정의 줄도 본다(덮어쓰기 · 인자 수로 고른 줄). :- 는 정의 줄이 비어야 함
//! ```
//! 기대 줄은 원문의 뜻(컴파일러가 이을 곳)으로 쓴다. 읽개가 낸 줄을 베껴 쓰지 않는다. 기대에 없는 줄이 나오면 틀림이다.

use crate::extract::Worker;
use crate::incr::Repo;
use crate::laps::Laps;
use crate::resolve::{FileFacts, ResolveOpts};
use crate::spec::{self, Spec};
use std::collections::{BTreeMap, BTreeSet};

type Key = (String, u32, String, String, String, String);

/// (파일들, 기대 줄, 못 함 줄, 기대 등급, 기대 정의 줄)
type Parsed = (Vec<(String, String)>, BTreeSet<Key>, BTreeSet<Key>, BTreeMap<Key, String>, BTreeMap<Key, u32>);

pub fn parse(text: &str) -> Parsed {
    let mut files: Vec<(String, String)> = Vec::new();
    let mut expect = BTreeSet::new();
    let mut gaps = BTreeSet::new();
    let mut grades = BTreeMap::new();
    let mut deflines = BTreeMap::new();
    let mut in_expect = false;
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("=== ") {
            files.push((p.trim().to_string(), String::new()));
            in_expect = false;
            continue;
        }
        if line.trim() == "--- expect" {
            in_expect = true;
            continue;
        }
        if in_expect {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let (gap, t) = match t.strip_prefix("? ") {
                Some(rest) => (true, rest.trim()),
                None => (false, t),
            };
            let c: Vec<&str> = t.split_whitespace().collect();
            let set = if gap { &mut gaps } else { &mut expect };
            if let [from, l, to, name, kind, strat, ..] = c[..] {
                // 정의 파일 칸 끝의 :줄 = 기대 정의 줄
                let (to, dl) = match to.rsplit_once(':') {
                    Some((p, "-")) => (p, Some(0)),
                    Some((p, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (p, n.parse::<u32>().ok()),
                    _ => (to, None),
                };
                let k: Key = (from.to_string(), l.parse().unwrap_or(0), to.to_string(), name.to_string(), kind.to_string(), strat.to_string());
                if let Some(g) = c.get(6) {
                    grades.insert(k.clone(), g.to_string());
                }
                if let Some(n) = dl {
                    deflines.insert(k.clone(), n);
                }
                set.insert(k);
            } else {
                set.insert(("(틀린 기대 줄)".into(), 0, t.to_string(), String::new(), String::new(), String::new()));
            }
        } else if let Some((_, body)) = files.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    (files, expect, gaps, grades, deflines)
}

/// 시험 자료를 읽어 낸 줄 전부(기대 줄은 보지 않는다) — 어떤 방식이 어느 줄에서 나왔는지만 보는 시험이 쓴다
pub fn rows_of(specs: &[Spec], text: &str) -> (Vec<crate::resolve::Row>, Vec<String>) {
    let (files, ..) = parse(text);
    read_rows(specs, &files)
}

fn read_rows(specs: &[Spec], files: &[(String, String)]) -> (Vec<crate::resolve::Row>, Vec<String>) {
    let mut w = Worker::default();
    let mut notes = Vec::new();
    let facts: Vec<FileFacts> = files
        .iter()
        .map(|(p, src)| {
            // 꾸러미 이름을 적은 파일(pubspec.yaml)은 맡을 언어가 있어도 이름만 읽는다 — read.rs 와 같은 차례
            let manifest = crate::extract::manifest_name(specs, p, src);
            let mut facts = match spec::pick(specs, p, crate::read::head(src)).filter(|_| manifest.is_none()) {
                Some(l) => crate::extract::extract(&mut w, specs, l, src, 0, 0).unwrap_or_else(|e| {
                    notes.push(e);
                    Default::default()
                }),
                None => crate::extract::Facts { manifest, ..Default::default() },
            };
            facts.gwt = crate::gwt::module_of(p, || Some(src.clone()));
            facts.alias = crate::alias::config_of(p, || Some(src.clone()));
            FileFacts { path: p.clone(), facts }
        })
        .collect();
    let mut laps = Laps::default();
    let rows = Repo::new(specs, &facts, 0, &mut laps).rows(&ResolveOpts::default(), &mut laps);
    (rows, notes)
}

/// 시험 하나: (모자란 줄, 남는 줄, 알림, 못 낸 한계 줄)
pub fn run(specs: &[Spec], text: &str) -> (Vec<Key>, Vec<Key>, Vec<String>, Vec<Key>) {
    let (files, expect, gaps, grades, deflines) = parse(text);
    let (rows, mut notes) = read_rows(specs, &files);
    let got: BTreeSet<Key> = rows.iter().map(|r| (r.from.clone(), r.line, r.to.clone(), r.name.clone(), r.kind.to_string(), r.strategy.to_string())).collect();
    for r in &rows {
        let k: Key = (r.from.clone(), r.line, r.to.clone(), r.name.clone(), r.kind.to_string(), r.strategy.to_string());
        if let Some(g) = grades.get(&k).filter(|g| g.as_str() != r.grade) {
            notes.push(format!("등급 {} {} {} {} — 기대 {g}, 나옴 {}", k.0, k.1, k.3, k.5, r.grade));
        }
        if let Some(n) = deflines.get(&k).filter(|n| **n != r.defline.unwrap_or(0)) {
            notes.push(format!("정의 줄 {} {} {} {} — 기대 {n}, 나옴 {}", k.0, k.1, k.3, k.5, r.defline.map_or("-".into(), |l| l.to_string())));
        }
    }
    let extra = got.iter().filter(|k| !expect.contains(*k) && !gaps.contains(*k)).cloned().collect();
    (expect.difference(&got).cloned().collect(), extra, notes, gaps.difference(&got).cloned().collect())
}

pub fn check(specs: &[Spec], ids: &[String]) -> Result<(), String> {
    let mut failed = 0;
    let mut ran = 0;
    for s in specs.iter().filter(|s| ids.is_empty() || ids.contains(&s.id)) {
        // 노드 하나에 이름표 넷 이상 — tree-sitter 가 넷째부터 조용히 버린다(시험이 맞아도 틀림으로 센다)
        let over = crate::spec::capture_overflow(&s.tags);
        if !over.is_empty() {
            failed += 1;
            println!("{}: wrong (query)", s.id);
            for (line, caps) in &over {
                println!("  note tags.scm line {line}: {} captures on one node ({}); from the fourth on they are dropped: {}", caps.len(), caps.iter().map(|c| format!("@{c}")).collect::<Vec<_>>().join(" "), caps[3..].iter().map(|c| format!("@{c}")).collect::<Vec<_>>().join(" "));
            }
        }
        if s.fixture.trim().is_empty() {
            if !ids.is_empty() {
                println!("{}: no fixture", s.id);
                failed += 1;
            }
            continue;
        }
        ran += 1;
        let (missing, extra, notes, gaps) = run(specs, &s.fixture);
        if missing.is_empty() && extra.is_empty() && notes.is_empty() {
            if gaps.is_empty() {
                println!("{}: ok", s.id);
            } else {
                println!("{}: ok ({} known gaps)", s.id, gaps.len());
                for k in gaps {
                    println!("  gap     {} {} {} {} {} {}", k.0, k.1, k.2, k.3, k.4, k.5);
                }
            }
            continue;
        }
        failed += 1;
        println!("{}: wrong", s.id);
        for n in notes {
            println!("  note {n}");
        }
        for k in missing {
            println!("  missing {} {} {} {} {} {}", k.0, k.1, k.2, k.3, k.4, k.5);
        }
        for k in extra {
            println!("  extra   {} {} {} {} {} {}", k.0, k.1, k.2, k.3, k.4, k.5);
        }
    }
    println!("fixtures {ran}, failed {failed}");
    if failed > 0 {
        Err(format!("{failed} fixtures failed"))
    } else {
        Ok(())
    }
}
