//! 새 띄우기(server)의 다시 짓는 차례에 graph.json 을 `Value` 나무 없이 글 덩어리로 바로 모은다(`textgraph`).
//!
//! `build::assemble` 이 참조 없는 바탕(파일 원뿐) 위에 쓰임 표 · 정의 목록 · 같은 파일 부름 표를 더해 만드는 것과 같은 그래프를,
//! 선과 원을 `Value` 로 만들지 않고 행 글로 바로 쓴다 — 줄 읽기 · 짝짓기는 `refgraph` 가 쥔 같은 걸음(`sites_into` · `pick_defs` ·
//! `local_hits` · `use_pairs`)을 쓰고, 여기는 결과를 글로 쓰는 일만 맡는다. 글자는 `serde_json::to_vec(&build::assemble(..))` 와 같다(시험이 견준다).
//!
//! 이름에 `#` 이 든 파일이 있으면 원 id 로 파일과 정의를 가를 수 없으므로 None 을 돌려 `Value` 쪽으로 돌린다.

use crate::build::{lap, GAP};
use crate::i18n::trf;
use crate::refgraph::{self, SiteDef, Sym, DEF_ORIGIN};
use crate::textgraph::{push_esc, push_str, Part, RowBuilder, TextGraph};
use crate::xref::FxSet;
use serde_json::Value;
use std::io::Write;

/// 한 차례를 이루는 몫들 — `build::assemble` 이 받는 것과 같다
pub struct Input<'a> {
    pub files: &'a [String],
    pub unread: &'a [String],
    pub tables: &'a [(bool, &'a str)],
    pub defs: &'a str,
    pub local: &'a str,
    pub read_by: Option<&'a Value>,
    pub notes: &'a [String],
    pub commit: &'a str,
}

/// 정의 원에 단 자리 · 갈래(`refgraph` 의 node_for 가 넣는 칸들)
struct Ext {
    line: u64,
    class: bool,
    held: bool,
    end: Option<u64>,
    owner: String,
}

impl Ext {
    fn of(d: &refgraph::Def) -> Ext {
        Ext { line: d.line, class: d.sym == Sym::Class, held: d.held, end: d.end, owner: d.owner.to_string() }
    }

    /// `_callable` 부터 뒤 칸들(자리 `source_location` 은 앞서 쓴다)
    fn tail(&self, b: &mut Vec<u8>) {
        b.extend_from_slice(b",\"_callable\":true");
        if self.class {
            b.extend_from_slice(b",\"_callable_class\":true");
        }
        if self.held {
            let _ = write!(b, ",\"_listed\":\"{}\"", refgraph::HELD);
        }
        if let Some(end) = self.end {
            let _ = write!(b, ",\"_end\":{end}");
            if !self.owner.is_empty() {
                b.extend_from_slice(b",\"_owner\":");
                push_str(b, &self.owner);
            }
        }
    }
}

/// 정의 원 하나
struct Node {
    id: String,
    label: String,
    file: String,
    /// 화면 틀의 줄만 닿는 원(`_origin` defs)
    origin: bool,
    ext: Option<Ext>,
}

fn file_row(b: &mut Vec<u8>, f: &str, kind: &str) {
    b.extend_from_slice(b"{\"id\":");
    push_str(b, f);
    b.extend_from_slice(b",\"label\":");
    push_str(b, f.rsplit('/').next().unwrap_or(f));
    b.extend_from_slice(b",\"source_file\":");
    push_str(b, f);
    b.extend_from_slice(b",\"file_type\":");
    push_str(b, kind);
    b.push(b'}');
}

/// sites 가 만든 원 — id · 이름표 · 파일 · 종류, 그 뒤에 add_defs 가 단 칸들
fn site_row(b: &mut Vec<u8>, n: &Node) {
    b.extend_from_slice(b"{\"id\":");
    push_str(b, &n.id);
    b.extend_from_slice(b",\"label\":");
    push_str(b, &n.label);
    b.extend_from_slice(b",\"source_file\":");
    push_str(b, &n.file);
    b.extend_from_slice(b",\"file_type\":\"code\"");
    if n.origin {
        let _ = write!(b, ",\"_origin\":\"{DEF_ORIGIN}\"");
    }
    if let Some(e) = &n.ext {
        let _ = write!(b, ",\"source_location\":\"L{}\"", e.line);
        e.tail(b);
    }
    b.push(b'}');
}

/// add_defs 가 새로 더한 원 — 칸 차례가 다르다(이름표 · 파일 · 자리 · 갈래가 앞, id · 종류 · `_origin` 이 뒤)
fn added_row(b: &mut Vec<u8>, n: &Node, e: &Ext) {
    b.extend_from_slice(b"{\"label\":");
    push_str(b, &n.label);
    b.extend_from_slice(b",\"source_file\":");
    push_str(b, &n.file);
    let _ = write!(b, ",\"source_location\":\"L{}\"", e.line);
    e.tail(b);
    b.extend_from_slice(b",\"id\":");
    push_str(b, &n.id);
    let _ = write!(b, ",\"file_type\":\"code\",\"_origin\":\"{DEF_ORIGIN}\"}}");
}

/// 나열 전용 정의 원 하나 — `add_defs` 가 server 일 때 더하는 `_listed` 원(부름의 과녁이 아니다)
struct ListedNode<'a> {
    id: String,
    name: &'a str,
    file: &'a str,
    line: u64,
    label: &'static str,
    end: Option<u64>,
    owner: &'a str,
}

/// 나열 원 한 줄 — 칸 차례는 `add_defs` 가 칸을 넣는 차례 그대로(id · 이름표 · 파일 · 자리 · 종류 · `_origin` · `_listed` · 끝 줄 · 담는 곳)
fn listed_row(b: &mut Vec<u8>, n: &ListedNode) {
    b.extend_from_slice(b"{\"id\":");
    push_str(b, &n.id);
    b.extend_from_slice(b",\"label\":");
    push_str(b, n.name);
    b.extend_from_slice(b",\"source_file\":");
    push_str(b, n.file);
    let _ = write!(b, ",\"source_location\":\"L{}\",\"file_type\":\"code\",\"_origin\":\"{DEF_ORIGIN}\",\"_listed\":", n.line);
    push_str(b, n.label);
    if let Some(end) = n.end {
        let _ = write!(b, ",\"_end\":{end}");
        if !n.owner.is_empty() {
            b.extend_from_slice(b",\"_owner\":");
            push_str(b, n.owner);
        }
    }
    b.push(b'}');
}

/// 파일 사이 선 한 줄(sites)
fn site_link(b: &mut Vec<u8>, l: &refgraph::SiteLink) {
    b.extend_from_slice(b"{\"source\":");
    push_str(b, l.from);
    b.extend_from_slice(b",\"target\":");
    push_str(b, l.id);
    b.extend_from_slice(b",\"relation\":");
    push_str(b, l.rel);
    b.extend_from_slice(b",\"confidence\":");
    push_str(b, l.grade);
    b.extend_from_slice(b",\"source_file\":");
    push_str(b, l.from);
    b.extend_from_slice(b",\"source_location\":\"L");
    push_esc(b, l.line);
    b.push(b'"');
    if let Some(how) = l.how {
        b.extend_from_slice(b",\"strategy\":");
        push_str(b, how);
    }
    if l.any {
        b.extend_from_slice(b",\"any\":true");
    }
    b.push(b'}');
}

/// 한 차례의 graph.json 을 글 덩어리로 모은다. None = 이 모양은 못 한다(파일 이름에 `#`) — `Value` 쪽으로.
/// 돌려주는 것 = 그래프와 종류별 수(`kinds` 에 이 차례의 수를 더한 것).
pub fn assemble(i: &Input, mut kinds: Vec<(String, usize)>) -> Option<(TextGraph, Vec<(String, usize)>)> {
    if i.files.iter().chain(i.unread).any(|f| f.contains('#')) {
        return None;
    }
    let have: FxSet<&str> = i.files.iter().map(String::as_str).collect();
    let may: FxSet<&str> = i.unread.iter().map(String::as_str).collect();
    let mut links = RowBuilder::default();
    let found = refgraph::sites_into(&have, &may, i.tables, i.defs, &mut kinds, true, |l| links.row(|b| site_link(b, l)));
    lap("assemble:sites");
    // 선이 닿는 정의 원(id 순) — 파일 원은 id 에 `#` 이 없으므로 서로 겹치지 않는다
    let mut sites: Vec<Node> = found.into_iter().map(|(id, d): (String, SiteDef)| Node { label: d.label(), id, file: d.file, origin: d.markup, ext: None }).collect();
    let mut added: Vec<Node> = Vec::new();
    let mut listed: Vec<ListedNode> = Vec::new();
    if !i.defs.is_empty() {
        let (by_file, only_listed) = refgraph::parse_defs(&have, i.defs, true);
        lap("defs:parsed");
        // 짝을 짓는 차례: 줄 있는 것 먼저, 화면 틀만 닿는 원(_origin defs)은 맨 뒤 — `add_defs` 와 같다
        let mut existing: Vec<(usize, &str, String, Option<u64>, bool)> = Vec::new();
        for (k, n) in sites.iter().enumerate() {
            let Some((file, _)) = by_file.get_key_value(n.file.as_str()) else { continue };
            let Some((name, line)) = refgraph::split_def_id(&n.id, file) else { continue };
            if line.is_none() && n.origin {
                continue;
            }
            existing.push((k, file, name.to_string(), line, n.label.ends_with("()")));
        }
        existing.sort_by_key(|e| (sites[e.0].origin, e.3.is_none(), e.0));
        let mut taken: FxSet<(&str, usize)> = Default::default();
        let (put, ambiguous) = refgraph::pick_defs(&by_file, existing, &mut taken);
        lap("defs:matched");
        let matched = put.len();
        for (k, file, d) in put {
            let d = &by_file[file][d];
            sites[k].label = d.label();
            sites[k].ext = Some(Ext::of(d));
        }
        let ids: FxSet<&str> = sites.iter().map(|n| n.id.as_str()).collect();
        let mut files: Vec<&str> = by_file.keys().copied().collect();
        files.sort_unstable();
        let mut fresh: FxSet<String> = Default::default();
        for file in files {
            for (_, d) in by_file[file].iter().enumerate().filter(|(k, _)| !taken.contains(&(file, *k))) {
                let id = format!("{file}#{}#{}", d.name, d.line);
                if ids.contains(id.as_str()) || !fresh.insert(id.clone()) {
                    continue; // 같은 id 의 원이 이미 있다(짝이 맞지 않은 기존 원 — 둘로 만들지 않는다)
                }
                added.push(Node { id, label: d.label(), file: file.to_string(), origin: true, ext: Some(Ext::of(d)) });
            }
        }
        // 나열 전용 정의 — 표 차례 그대로, `add_defs` 와 같은 id 고르기(이미 쓰인 id 면 `#listed` 를 붙인다)
        let mut used: FxSet<String> = Default::default();
        for (file, line, name, label, end, owner) in only_listed {
            let Some(id) = refgraph::listed_id(file, name, line, |id| !(ids.contains(id) || fresh.contains(id) || used.contains(id)) && used.insert(id.to_string())) else { continue };
            listed.push(ListedNode { id, name, file, line, label, end, owner });
        }
        eprintln!("{}", trf("정의 목록: 선이 닿는 정의에 자리를 단 것 {} · 새 정의 원 {} · 이름이 겹쳐 못 고른 것 {}", &[&matched, &added.len(), &ambiguous]));
    }
    lap("assemble:defs");
    let mut nodes = RowBuilder::default();
    for f in i.files {
        nodes.row(|b| file_row(b, f, "code"));
    }
    for n in &sites {
        nodes.row(|b| site_row(b, n));
    }
    for n in &added {
        if let Some(e) = &n.ext {
            nodes.row(|b| added_row(b, n, e));
        }
    }
    for n in &listed {
        nodes.row(|b| listed_row(b, n));
    }
    // 읽지 않는 파일은 파일 원만
    for f in i.unread.iter().filter(|f| !have.contains(f.as_str())) {
        nodes.row(|b| file_row(b, f, refgraph::UNREAD));
    }
    // 같은 파일 안 부름 — 정의 줄로 대상 원을 찾는다
    let callables = sites.iter().chain(&added).filter_map(|n| n.ext.as_ref().map(|e| (n.id.as_str(), n.file.as_str(), n.label.as_str(), e.line)));
    let at = refgraph::local_at(callables);
    let mut local = RowBuilder::default();
    for ((from, line, id), grade) in refgraph::local_hits(&at, i.local, refgraph::local_threads()) {
        local.row(|b| {
            b.extend_from_slice(b"{\"source\":");
            push_str(b, from);
            b.extend_from_slice(b",\"target\":");
            push_str(b, id);
            b.extend_from_slice(b",\"relation\":\"calls\",\"confidence\":");
            push_str(b, grade);
            let _ = write!(b, ",\"source_location\":\"L{line}\"}}");
        });
    }
    lap("assemble:local");
    let mut uses = RowBuilder::default();
    for ((from, to), (sure, again)) in refgraph::use_pairs(&have, i.tables) {
        uses.row(|b| {
            b.extend_from_slice(b"{\"source\":");
            push_str(b, from);
            b.extend_from_slice(b",\"target\":");
            push_str(b, to);
            b.extend_from_slice(if sure { b",\"confidence\":\"EXTRACTED\"" } else { b",\"confidence\":\"INFERRED\"" });
            if again {
                b.extend_from_slice(b",\"relation\":\"re_exports\"");
            }
            b.push(b'}');
        });
    }
    lap("assemble:uses");
    // 칸 차례는 `build::assemble` 이 칸을 넣는 차례 그대로다
    let mut parts: Vec<(String, Part)> = vec![("nodes".into(), Part::Rows(nodes.finish())), ("links".into(), Part::Rows(links.finish()))];
    let local = local.finish();
    if local.len > 0 {
        parts.push(("local_links".into(), Part::Rows(local)));
    }
    if let Some(by) = i.read_by {
        parts.push(("read_by".into(), Part::Value(by.clone())));
    }
    parts.push(("server_build".into(), Part::Value(Value::Bool(true))));
    let uses = uses.finish();
    if uses.len > 0 {
        parts.push(("use_links".into(), Part::Rows(uses)));
    }
    parts.push(("built_at_commit".into(), Part::Value(Value::from(i.commit))));
    let (gaps, notes): (Vec<&String>, Vec<&String>) = i.notes.iter().partition(|n| n.starts_with(GAP));
    if !notes.is_empty() {
        parts.push(("index_notes".into(), Part::Value(serde_json::json!(notes))));
    }
    if !gaps.is_empty() {
        let mut seen = std::collections::BTreeSet::new();
        parts.push(("read_gaps".into(), Part::Value(serde_json::json!(gaps.into_iter().filter(|g| seen.insert(g.as_str())).collect::<Vec<_>>()))));
    }
    Some((TextGraph::from_parts(parts), kinds))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험용 난수(xorshift) — 같은 씨앗이면 같은 입력
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n as u64) as usize
        }
        fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
            &xs[self.below(xs.len())]
        }
        fn chance(&mut self, percent: usize) -> bool {
            self.below(100) < percent
        }
    }

    const KINDS: [&str; 17] = ["call", "call", "call", "import", "type", "const", "field", "errvar", "use", "reexport", "dispatch", "dispatch-std", "jsx", "funcval", "pkgvar", "recv", "include-any"];
    const NAMES: [&str; 10] = ["Foo", "Bar", "run", "Run", "parse", "x", "init", "a.b.run", "한글\"이름\"", ""];
    const DEF_KINDS: [&str; 10] = ["function", "method", "class", "type", "const", "module", "interface", "proto", "value", "alias"];
    const LANGS: [&str; 3] = ["go", "typescript", "ruby"];

    struct World {
        files: Vec<String>,
        unread: Vec<String>,
        tables: Vec<(bool, String)>,
        defs: String,
        local: String,
        notes: Vec<String>,
    }

    fn world(seed: u64, files: usize) -> World {
        let mut r = Rng(seed | 1);
        let mut names: Vec<String> = (0..files).map(|i| format!("{}/f{i}.{}", r.pick(&["a", "b", "c d"]), r.pick(&["go", "ts", "rb", "html", "js", "tsx"]))).collect();
        names.sort();
        names.dedup();
        let unread = vec!["img/logo.svg".to_string(), "doc/a\"q.png".to_string()];
        let mut tables: Vec<(bool, String)> = Vec::new();
        for ti in 0..3 {
            let mut text = String::from("# header\n");
            for from in &names {
                for _ in 0..r.below(6) {
                    if !r.chance(60) {
                        continue;
                    }
                    let to = match r.below(10) {
                        0 => unread[0].clone(),
                        1 => "gone/never.go".to_string(),
                        2 => from.clone(),
                        _ => r.pick(&names).clone(),
                    };
                    let mut cols = vec![from.clone(), (1 + r.below(120)).to_string(), to, r.pick(&NAMES).to_string(), r.pick(&KINDS).to_string()];
                    let extra = r.below(4);
                    if extra >= 1 {
                        cols.push(if r.chance(40) { String::new() } else { (1 + r.below(120)).to_string() });
                    }
                    if extra >= 2 {
                        cols.push(r.pick(&["", "EXTRACTED", "INFERRED", "AMBIGUOUS"]).to_string());
                    }
                    if extra >= 3 {
                        cols.push(r.pick(&["", "", "viaX", "via\"Y"]).to_string());
                    }
                    text.push_str(&cols.join("\t"));
                    text.push('\n');
                }
            }
            tables.push((ti == 2, text));
        }
        let (mut defs, mut local) = (String::new(), String::new());
        for f in &names {
            let mut rows = Vec::new();
            for _ in 0..r.below(7) {
                let mut cols = vec![f.clone(), (1 + r.below(120)).to_string(), r.pick(&DEF_KINDS).to_string(), r.pick(&NAMES[..9]).to_string(), if r.chance(50) { String::new() } else { "Owner".into() }, r.pick(&LANGS).to_string()];
                if r.chance(60) {
                    cols.push((1 + r.below(200)).to_string());
                    // 표시(여덟째 칸) — listed 는 const · module · type 에서만, held 는 함수에서만 뜻이 있다
                    if r.chance(60) {
                        cols.push(r.pick(&["listed", "held"]).to_string());
                    }
                }
                rows.push(cols);
            }
            for c in &rows {
                defs.push_str(&c.join("\t"));
                defs.push('\n');
            }
            for _ in 0..r.below(4) {
                let Some(c) = rows.first() else { break };
                let row = [f.clone(), (1 + r.below(120)).to_string(), f.clone(), c[3].clone(), "call".into(), if r.chance(80) { c[1].clone() } else { "9999".into() }, r.pick(&["INFERRED", "AMBIGUOUS", "EXTRACTED", "x"]).to_string()];
                local.push_str(&row.join("\t"));
                local.push('\n');
            }
        }
        let notes = vec!["gap go: Go reader failed".to_string(), "no types".to_string(), "gap go: Go reader failed".to_string()];
        World { files: names, unread, tables, defs, local, notes }
    }

    fn same(w: &World, defs: &str, local: &str, read_by: Option<&Value>, notes: &[String], what: &str) -> String {
        let tables: Vec<(bool, &str)> = w.tables.iter().map(|(g, t)| (*g, t.as_str())).collect();
        let base = serde_json::json!({"nodes": refgraph::file_nodes(&w.files), "links": []});
        let kinds0 = vec![("seed".to_string(), 3usize)];
        let (graph, kinds) = crate::build::assemble(base, kinds0.clone(), &w.files, &w.unread, &tables, defs, local, read_by, notes, "abc123", true).unwrap();
        let want = serde_json::to_vec(&graph).unwrap();
        let input = Input { files: &w.files, unread: &w.unread, tables: &tables, defs, local, read_by, notes, commit: "abc123" };
        let (text, tkinds) = assemble(&input, kinds0).unwrap();
        let mut got = Vec::new();
        text.write_to(&mut got).unwrap();
        assert_eq!(String::from_utf8_lossy(&got), String::from_utf8_lossy(&want), "{what}");
        assert_eq!(tkinds, kinds, "{what}: kinds");
        assert_eq!(text.len_of("links"), graph["links"].as_array().unwrap().len(), "{what}");
        String::from_utf8(want).unwrap()
    }

    #[test]
    fn writes_the_same_bytes_as_build_assemble() {
        let by = serde_json::json!({"go": ["a.go"]});
        let mut seen = std::collections::BTreeSet::new();
        for seed in 1..=60u64 {
            let w = world(seed * 7919, 4 + (seed as usize % 16));
            let out = same(&w, &w.defs, &w.local, Some(&by), &w.notes, &format!("seed {seed}"));
            // 시험이 헛돌지 않게 — 갈래마다 한 번은 나와야 한다
            for key in ["\"local_links\"", "\"use_links\"", "\"_origin\"", "\"_callable_class\"", "\"_end\"", "\"_owner\"", "\"_listed\"", "\"strategy\"", "\"any\"", "\"read_gaps\"", "\"index_notes\"", "\"re_exports\"", "\"INFERRED\"", "\"unread\"", "\"source_location\":\"L"] {
                if out.contains(key) {
                    seen.insert(key);
                }
            }
        }
        assert_eq!(seen.len(), 15, "{seen:?}");
    }

    #[test]
    fn writes_the_same_bytes_without_the_optional_parts() {
        for seed in 1..=20u64 {
            let w = world(seed * 104729, 8);
            same(&w, "", "", None, &[], &format!("no defs, seed {seed}"));
            same(&w, &w.defs, "", None, &["only a note".to_string()], &format!("no local, seed {seed}"));
        }
        let empty = World { files: Vec::new(), unread: Vec::new(), tables: Vec::new(), defs: String::new(), local: String::new(), notes: Vec::new() };
        same(&empty, "", "", None, &[], "empty");
    }

    #[test]
    fn many_rows_split_into_chunks_and_still_match() {
        // 덩어리(CHUNK_ROWS)를 넘는 크기 — 원 · 선이 여러 덩어리로 나뉜다
        let w = world(99, 9000);
        let by = serde_json::json!({});
        same(&w, &w.defs, &w.local, Some(&by), &w.notes, "9000 files");
        let tables: Vec<(bool, &str)> = w.tables.iter().map(|(g, t)| (*g, t.as_str())).collect();
        let input = Input { files: &w.files, unread: &w.unread, tables: &tables, defs: &w.defs, local: &w.local, read_by: None, notes: &[], commit: "x" };
        let (text, _) = assemble(&input, Vec::new()).unwrap();
        assert!(text.len_of("nodes") > crate::textgraph::CHUNK_ROWS && text.len_of("links") > crate::textgraph::CHUNK_ROWS, "{} {}", text.len_of("nodes"), text.len_of("links"));
    }

    #[test]
    fn a_file_name_with_a_hash_goes_back_to_the_value_path() {
        let w = World { files: vec!["a#b.ts".into(), "c.ts".into()], unread: Vec::new(), tables: Vec::new(), defs: String::new(), local: String::new(), notes: Vec::new() };
        let input = Input { files: &w.files, unread: &w.unread, tables: &[], defs: "", local: "", read_by: None, notes: &[], commit: "x" };
        assert!(assemble(&input, Vec::new()).is_none());
    }
}
