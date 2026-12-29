//! 고친 뒤 반영의 모음(`build::assemble`)을 표가 바뀐 구간만 갈아 끼우는 쪽 — watch 의 다시 짓는 차례(`Held::emit`)만 쓴다.
//!
//! 모음은 고칠 때마다 읽개 표 전체를 줄마다 읽어 선 · 정의 원을 처음부터 만든다(hcl 약 50ms, graphql-js 약 160ms).
//! 여기서는 표를 "첫 칸(쓴 파일)이 같은 줄이 이어진 구간"으로 나누어 구간 글의 지문(길이 + 해시 둘)이 지난번과 같으면
//! 그 구간으로 만든 선 · 정의 몫 · 쓰임 몫을 그대로 쓴다. 파일 하나의 줄이 밀려 다른 파일 줄의 정의 줄 칸(여섯째)이 달라지는 것도
//! 표 글의 차이로 잡히므로 "고친 파일 몫만"이 아니라 "글이 달라진 구간만" 다시 만든다.
//!
//! 같음(처음부터 모은 결과와 바이트까지) 근거:
//! - 한 쓴 파일(from)의 구간들은 표 차례대로 한 단위(Unit)로 묶어 앞에서 뒤로 한 번에 읽는다 — `seen` 의 열쇠에 from 이 들어 있어
//!   중복 제거가 from 안에서만 일어나므로 단위 밖 상태는 없다(두 읽개가 읽는 PHP 의 짐작 버리기도 열쇠에 from 이 든다). 선은 구간마다(Seg) 따로 쥐고 표 차례 · 구간 차례로 이어 붙인다.
//! - 단위 밖에 닿는 전역 상태 셋은 따로 합친다. kinds 는 구간마다 첫 등장 차례의 (이름, 수)를 쥐고 구간 차례로 합쳐 첫 등장 차례를 지킨다.
//!   정의 원은 구간마다 쥔 항목을 OR · AND 로 합치고(첫 항목이 (파일, 이름)을 정한다) id 차례로 낸다.
//!   join(`refgraph::join_pairs` · `join_trim`)은 문법 읽개 줄의 id 만 바꾸므로, 그런 줄이 있는 단위는 물어본 (파일, 이름)과 그 답을 쥐고 있다가
//!   이번 join 의 답이 달라졌으면 그 단위를 다시 만든다.
//! - 파일 목록 · 읽지 않는 파일 · server 가 지난번과 다르면 모두 버리고 처음부터 만든다. 한 표 안에서 같은 from 이 떨어져 두 번 나오면(구간이 끊김)
//!   갈아 끼우지 않고 통째로 모은다(`refgraph::sites` 그대로).
//!
//! 선 값(Value)은 복제하지 않는다: 모은 그래프의 `links` 를 `recycle` 이 쓰기가 끝난 뒤 구간 길이대로 잘라 단위로 돌려 받는다.
//! 돌려 받지 못한 단위(쓰기 실패 등)는 다음 차례에 다시 만든다.

use crate::refgraph::{self, names, relation, sym_of, to_whole_file, Cols, DEF_ORIGIN};
use crate::xref::{FxMap, FxSet};
use crate::{build, i18n::kof};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// 구간 글의 지문 — 길이와 서로 다른 두 해시. 같은 글이면 같고, 다른 글이 같을 일은 없다고 본다
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Sig {
    grammar: bool,
    len: usize,
    a: u64,
    b: u64,
}

fn sig_of(grammar: bool, text: &str) -> Sig {
    let (mut a, mut b) = (0u64, 0x243f_6a88_85a3_08d3u64);
    let mut rest = text.as_bytes();
    while rest.len() >= 8 {
        let w = u64::from_le_bytes([rest[0], rest[1], rest[2], rest[3], rest[4], rest[5], rest[6], rest[7]]);
        a = (a.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
        b = (b ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
        rest = &rest[8..];
    }
    for &x in rest {
        a = (a.rotate_left(5) ^ u64::from(x)).wrapping_mul(0x517c_c1b7_2722_0a95);
        b = (b ^ u64::from(x)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29);
    }
    Sig { grammar, len: text.len(), a, b }
}

/// 표 안의 한 구간 — 첫 칸이 같은 줄(빈 줄 · `#` 줄은 건너뜀)이 이어진 글
struct Slot<'t> {
    from: &'t str,
    text: &'t str,
    sig: Sig,
}

/// 표를 구간으로 나눈다. 같은 from 이 떨어져 두 번 나오면 None(갈아 끼우지 않는다)
fn slots(grammar: bool, table: &str) -> Option<Vec<Slot<'_>>> {
    let mut out: Vec<Slot> = Vec::new();
    let mut seen: FxSet<&str> = Default::default();
    let mut pos = 0;
    let mut cur: Option<(usize, &str)> = None; // (구간 시작, from)
    let mut last_end = 0; // 마지막으로 본 줄의 끝(줄 바꿈 뒤)
    while pos < table.len() {
        let next = table[pos..].find('\n').map_or(table.len(), |i| pos + i + 1);
        // str::lines 와 같게 — 줄 바꿈이 있을 때만 그 앞의 \r 을 뗀다
        let row = match table[pos..next].strip_suffix('\n') {
            Some(r) => r.strip_suffix('\r').unwrap_or(r),
            None => &table[pos..next],
        };
        if !row.is_empty() && !row.starts_with('#') {
            let from = &row[..row.find('\t').unwrap_or(row.len())];
            match cur {
                Some((_, f)) if f == from => {}
                _ => {
                    if let Some((s, f)) = cur {
                        let text = &table[s..last_end];
                        out.push(Slot { from: f, text, sig: sig_of(grammar, text) });
                    }
                    if !seen.insert(from) {
                        return None;
                    }
                    cur = Some((pos, from));
                }
            }
            last_end = next;
        }
        pos = next;
    }
    if let Some((s, f)) = cur {
        let text = &table[s..last_end];
        out.push(Slot { from: f, text, sig: sig_of(grammar, text) });
    }
    Some(out)
}

/// 정의 원 항목 하나 — id = `파일#이름[#줄]` (파일 = id[..to_len], 이름 = id[to_len+1..][..name_len])
struct DefEnt {
    id: String,
    to_len: usize,
    name_len: usize,
    call: bool,
    markup: bool,
}

/// 한 구간으로 만든 것
#[derive(Default)]
struct Seg {
    links: Vec<Value>,
    /// 이 구간에서 센 쓰임 종류별 수 — 첫 등장 차례
    kinds: Vec<(String, usize)>,
    /// 이 구간이 닿은 정의 원 — 첫 등장 차례
    defs: Vec<DefEnt>,
}

/// 한 파일(from)의 구간들(표 차례)로 만든 것
struct Unit {
    sigs: Vec<Sig>,
    segs: Vec<Seg>,
    /// 문법 읽개가 아닌 구간이 join 에 내는 (파일, 이름)
    pairs: Vec<(String, String)>,
    /// 문법 읽개 구간이 줄 칸이 있는 줄에서 join 에 물은 (파일, 이름)과 그 답
    consults: Vec<(String, String, bool)>,
    /// (정의 파일, 확실한가, 다시 내보내기뿐인가) — `refgraph::use_links` 의 한 from 몫, 정의 파일 차례
    uses: Vec<(String, bool, bool)>,
    /// 선 값이 단위에 들어 있다(그래프로 나가 있으면 false)
    loaded: bool,
}

/// 갈아 끼운 몫이 기대는 바깥 상태 — 달라지면 모두 버린다
#[derive(PartialEq)]
struct Ctx {
    files: Vec<String>,
    unread: Vec<String>,
    server: bool,
}

/// 모은 결과 — `refgraph::sites` 의 (노드, 선)과 `use_links`(server 만)
pub struct Merged {
    pub nodes: Vec<Value>,
    pub links: Vec<Value>,
    pub uses: Option<Vec<Value>>,
}

#[derive(Default)]
pub struct Asm {
    /// 시험이 보는 셈 — 지난번 것을 그대로 쓴 단위 수 · 다시 만든 단위 수
    #[cfg(test)]
    pub(crate) reused: usize,
    #[cfg(test)]
    pub(crate) rebuilt: usize,
    ctx: Option<Ctx>,
    units: FxMap<String, Unit>,
    /// 마지막으로 모은 선의 구간 차례 — (단위, 구간 번호, 선 수). recycle 이 이대로 잘라 돌려 준다
    layout: Vec<(String, usize, usize)>,
}

fn count(kinds: &mut Vec<(String, usize)>, k: &str) {
    match kinds.iter_mut().find(|(n, _)| n == k) {
        Some(e) => e.1 += 1,
        None => kinds.push((k.to_string(), 1)),
    }
}

/// 한 단위를 읽은 결과 — (구간들, join 에 물은 답, 쓰임)
type Computed = (Vec<Seg>, Vec<(String, String, bool)>, Vec<(String, bool, bool)>);

/// 한 단위의 구간들을 앞에서 뒤로 읽는다(`refgraph::sites` · `use_links` 의 줄 읽기와 같다 — 단위가 from 하나라 열쇠에서 from 만 빠진다)
fn compute(from: &str, runs: &[(Sig, &str)], have: &FxSet<&str>, quiet: &FxSet<&str>, join: Option<&FxSet<(&str, &str)>>, server: bool) -> Computed {
    let markup = refgraph::is_markup(from);
    let mut seen: FxSet<(&str, String, &str)> = Default::default();
    let mut asked: FxSet<(&str, &str)> = Default::default();
    let mut consults = Vec::new();
    let mut segs = Vec::with_capacity(runs.len());
    // 문법 읽개가 아닌 읽개가 하나를 짚은 부름 자리(줄, 이름) — 열쇠에 from 이 들어 이 단위 안에서만 정해진다. PHP 가 아니면 늘 비어 훑지 않는다
    let mut settled: FxSet<(&str, &str)> = Default::default();
    if refgraph::two_readers_call(from, "calls", "_") {
        for row in runs.iter().filter(|(s, _)| !s.grammar).flat_map(|(_, t)| t.lines()).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let c = Cols::of(row);
            let [f, line, to, name, kind, ..] = c.all()[..] else { continue };
            if f != to && have.contains(f) && have.contains(to) && refgraph::two_readers_call(f, relation(kind), name) {
                settled.insert((line, name));
            }
        }
    }
    for (sig, text) in runs {
        let grammar = sig.grammar;
        let mut seg = Seg::default();
        let mut at: FxMap<String, usize> = Default::default();
        for row in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let c = Cols::of(row);
            let c = c.all();
            let [f, line, to, name, kind, ..] = c[..] else { continue };
            let unread = !have.contains(to);
            let whole_import = (grammar && relation(kind) == "imports_from") || (kind == "import" && name.is_empty());
            if f == to || !have.contains(f) || (unread && !(whole_import && quiet.contains(to))) {
                continue;
            }
            let name = if unread || (grammar && to_whole_file(f, kind, c.get(7))) { "" } else { name };
            let rel = relation(kind);
            let line_col = c.get(5).copied().filter(|l| !l.is_empty());
            let id = match line_col {
                _ if name.is_empty() => to.to_string(),
                Some(l) => {
                    let joined = grammar
                        && join.is_some_and(|j| {
                            let r = j.contains(&(to, name));
                            if asked.insert((to, name)) {
                                consults.push((to.to_string(), name.to_string(), r));
                            }
                            r
                        });
                    if joined { format!("{to}#{name}") } else { format!("{to}#{name}#{l}") }
                }
                None => format!("{to}#{name}"),
            };
            let grade = c.get(6).copied().filter(|g| matches!(*g, "INFERRED" | "AMBIGUOUS")).unwrap_or("EXTRACTED");
            if grammar && grade != "EXTRACTED" && !settled.is_empty() && refgraph::two_readers_call(f, rel, name) && settled.contains(&(line, name)) {
                continue;
            }
            if !seen.insert((line, id.clone(), rel)) {
                continue;
            }
            if rel.is_empty() {
                count(&mut seg.kinds, if kind == "dispatch-std" { &names().std_iface } else { &names().other });
                continue;
            }
            if grade == "EXTRACTED" {
                count(&mut seg.kinds, kind);
            } else {
                count(&mut seg.kinds, &kof("{}({} · 안 그림)", &[&kind, &grade]));
            }
            if !name.is_empty() {
                let call = matches!(kind, "call" | "jsx" | "funcval" | "dispatch");
                match at.get(&id) {
                    Some(&i) => seg.defs[i].call |= call,
                    None => {
                        at.insert(id.clone(), seg.defs.len());
                        seg.defs.push(DefEnt { id: id.clone(), to_len: to.len(), name_len: name.len(), call, markup });
                    }
                }
            }
            let mut link = json!({"source": from, "target": id, "relation": rel, "confidence": grade, "source_file": from, "source_location": format!("L{line}")});
            if let Some(how) = c.get(7).filter(|s| !s.is_empty()) {
                link["strategy"] = json!(how);
            } else if server && kind == "dispatch" {
                link["strategy"] = json!("dispatch");
            }
            if kind == "include-any" {
                link["any"] = json!(true);
            }
            seg.links.push(link);
        }
        segs.push(seg);
    }
    let mut uses = Vec::new();
    if server {
        // (확실한가, 다시 내보내기뿐인가) — `refgraph::use_links`
        let mut got = BTreeMap::<&str, (bool, bool)>::new();
        for (_, text) in runs {
            for row in text.lines().filter(|l| !l.starts_with('#')) {
                let c = Cols::of(row);
                let c = c.all();
                let [f, _, to, _, kind @ ("type" | "const" | "field" | "errvar" | "use" | "reexport"), ..] = c[..] else { continue };
                let grade = c.get(6).copied().unwrap_or("");
                if f != to && have.contains(f) && have.contains(to) && grade != "AMBIGUOUS" {
                    let pair = got.entry(to).or_insert((false, true));
                    pair.0 |= grade != "INFERRED";
                    pair.1 &= kind == "reexport";
                }
            }
        }
        uses = got.into_iter().map(|(to, (sure, again))| (to.to_string(), sure, again)).collect();
    }
    (segs, consults, uses)
}

/// 문법 읽개가 아닌 구간들이 join 에 내는 (파일, 이름) — `refgraph::join_pairs`
fn pairs_of(from: &str, runs: &[(Sig, &str)], have: &FxSet<&str>) -> Vec<(String, String)> {
    let mut got: FxSet<(&str, &str)> = Default::default();
    let mut out = Vec::new();
    for (_, text) in runs.iter().filter(|(s, _)| !s.grammar) {
        for row in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let c = Cols::of(row);
            let c = c.all();
            let [f, _, to, name, kind, ..] = c[..] else { continue };
            if f != to && have.contains(f) && have.contains(to) && !relation(kind).is_empty() && c.get(5).is_none_or(|l| l.is_empty()) && got.insert((to, name)) {
                out.push((to.to_string(), name.to_string()));
            }
        }
    }
    let _ = from;
    out
}

impl Asm {
    fn reset(&mut self) {
        self.ctx = None;
        self.units.clear();
        self.layout.clear();
    }

    /// 표 구간을 갈아 끼워 `refgraph::sites`(+ server 면 `use_links`)와 같은 결과를 낸다. 갈아 끼울 수 없는 모양이면 None(kinds 는 건드리지 않음)
    #[allow(clippy::too_many_arguments)] // assemble 이 쥔 몫들 그대로
    fn sites(&mut self, have: &FxSet<&str>, quiet: &FxSet<&str>, files: &[String], unread: &[String], tables: &[(bool, &str)], def_list: &str, kinds: &mut Vec<(String, usize)>, server: bool) -> Option<Merged> {
        let per: Vec<Vec<Slot>> = tables.iter().map(|(g, t)| slots(*g, t)).collect::<Option<_>>()?;
        if !self.ctx.as_ref().is_some_and(|c| c.server == server && c.files == files && c.unread == unread) {
            self.reset();
            self.ctx = Some(Ctx { files: files.to_vec(), unread: unread.to_vec(), server });
        }
        // 구간을 쓴 파일별로 묶는다(표 차례) — order 는 표 차례 · 구간 차례의 (from, 그 단위의 몇째 구간)
        let mut by: FxMap<&str, Vec<(Sig, &str)>> = Default::default();
        let mut order: Vec<(&str, usize)> = Vec::new();
        for t in &per {
            for s in t {
                let runs = by.entry(s.from).or_default();
                order.push((s.from, runs.len()));
                runs.push((s.sig, s.text));
            }
        }
        // 지난번 단위가 그대로 쓸 수 있는가 — 지문이 같고 선 값이 돌아와 있어야 한다
        let same = |u: &Unit, runs: &[(Sig, &str)]| u.loaded && u.sigs.len() == runs.len() && u.sigs.iter().zip(runs).all(|(a, (b, _))| a == b);
        let mut fresh: FxMap<&str, Vec<(String, String)>> = Default::default(); // 글이 달라진 단위의 join 몫
        for (from, runs) in &by {
            if !self.units.get(*from).is_some_and(|u| same(u, runs)) {
                fresh.insert(from, pairs_of(from, runs, have));
            }
        }
        build::lap("asm:scanned");
        let any_grammar = by.values().any(|r| r.iter().any(|(s, _)| s.grammar));
        let mut computed: Vec<(String, Unit)> = Vec::new();
        {
            let join: Option<FxSet<(&str, &str)>> = any_grammar.then(|| {
                let mut join: FxSet<(&str, &str)> = Default::default();
                for from in by.keys() {
                    let pairs = fresh.get(from).or_else(|| self.units.get(*from).map(|u| &u.pairs)).into_iter().flatten();
                    join.extend(pairs.map(|(a, b)| (a.as_str(), b.as_str())));
                }
                let mut once: FxSet<(&str, &str)> = Default::default();
                for row in def_list.lines() {
                    let c = Cols::of(row);
                    let c = c.all();
                    let [file, _, kind, name, _, lang, ..] = c[..] else { continue };
                    if sym_of(kind, lang).is_some() && c.get(7) != Some(&refgraph::HELD) && !once.insert((file, name)) {
                        join.remove(&(file, name));
                    }
                }
                join
            });
            let join = join.as_ref();
            for (from, runs) in &by {
                let old = self.units.get(*from).filter(|u| same(u, runs));
                // 문법 읽개 줄이 물었던 답이 달라졌으면 다시 만든다
                let valid = old.is_some_and(|u| u.consults.iter().all(|(to, name, was)| join.is_some_and(|j| j.contains(&(to.as_str(), name.as_str())) == *was)));
                if valid {
                    continue;
                }
                let pairs = fresh.get(from).cloned().unwrap_or_else(|| old.map_or_else(Vec::new, |u| u.pairs.clone()));
                let (segs, consults, uses) = compute(from, runs, have, quiet, join, server);
                computed.push((from.to_string(), Unit { sigs: runs.iter().map(|r| r.0).collect(), segs, pairs, consults, uses, loaded: true }));
            }
        }
        // 이 차례에 안 나온 단위는 버리고, 새로 만든 것을 넣는다
        #[cfg(test)]
        {
            self.rebuilt += computed.len();
            self.reused += by.len() - computed.len();
        }
        self.units.retain(|k, _| by.contains_key(k.as_str()));
        self.units.extend(computed);
        build::lap("asm:computed");
        // 합치기 — 첫째 걸음: 읽기만으로 kinds · 정의 원 · 쓰임을 모은다
        let mut agg: FxMap<&str, (usize, usize, bool, bool)> = Default::default();
        let mut total = 0;
        for &(from, k) in &order {
            let seg = &self.units[from].segs[k];
            total += seg.links.len();
            for (name, n) in &seg.kinds {
                match kinds.iter_mut().find(|(x, _)| x == name) {
                    Some(e) => e.1 += n,
                    None => kinds.push((name.clone(), *n)),
                }
            }
            for d in &seg.defs {
                match agg.entry(d.id.as_str()) {
                    std::collections::hash_map::Entry::Occupied(mut e) => {
                        let v = e.get_mut();
                        v.2 |= d.call;
                        v.3 &= d.markup;
                    }
                    std::collections::hash_map::Entry::Vacant(v) => {
                        v.insert((d.to_len, d.name_len, d.call, d.markup));
                    }
                }
            }
        }
        let mut ids: Vec<&str> = agg.keys().copied().collect();
        ids.sort_unstable();
        let nodes: Vec<Value> = ids
            .into_iter()
            .map(|id| {
                let (to_len, name_len, call, markup) = agg[id];
                let (file, name) = (&id[..to_len], &id[to_len + 1..to_len + 1 + name_len]);
                let mut n = serde_json::Map::with_capacity(5);
                n.insert("id".into(), Value::String(id.to_string()));
                n.insert("label".into(), Value::String(if call { format!("{name}()") } else { name.to_string() }));
                n.insert("source_file".into(), Value::String(file.to_string()));
                n.insert("file_type".into(), Value::String("code".to_string()));
                if markup {
                    n.insert("_origin".into(), Value::String(DEF_ORIGIN.to_string()));
                }
                Value::Object(n)
            })
            .collect();
        build::lap("asm:nodes");
        let uses = server.then(|| {
            let mut froms: Vec<&str> = by.keys().copied().collect();
            froms.sort_unstable();
            let mut out = Vec::new();
            for from in froms {
                for (to, sure, again) in &self.units[from].uses {
                    let mut link = serde_json::Map::with_capacity(4);
                    link.insert("source".into(), Value::String(from.to_string()));
                    link.insert("target".into(), Value::String(to.clone()));
                    link.insert("confidence".into(), Value::String(if *sure { "EXTRACTED" } else { "INFERRED" }.to_string()));
                    if *again {
                        link.insert("relation".into(), Value::String("re_exports".to_string()));
                    }
                    out.push(Value::Object(link));
                }
            }
            out
        });
        // 둘째 걸음: 선 값을 단위에서 꺼내 이어 붙인다 — 복제하지 않는다
        let mut links = Vec::with_capacity(total);
        self.layout.clear();
        for &(from, k) in &order {
            let seg = &mut self.units.get_mut(from).expect("단위").segs[k];
            self.layout.push((from.to_string(), k, seg.links.len()));
            links.append(&mut seg.links);
        }
        for u in self.units.values_mut() {
            u.loaded = false;
        }
        build::lap("asm:linked");
        Some(Merged { nodes, links, uses })
    }

    /// `build::assemble` 와 같은 결과(그래프 · 종류별 수)를 낸다. 쓰기가 끝난 뒤 `recycle` 로 그래프를 돌려 주면 다음 차례가 갈아 끼운다.
    #[allow(clippy::too_many_arguments)] // build::assemble 과 같은 몫
    pub fn assemble(&mut self, mut graph: Value, mut kinds: Vec<(String, usize)>, files: &[String], unread: &[String], tables: &[(bool, &str)], defs: &str, local: &str, read_by: Option<&Value>, notes: &[String], commit: &str, server: bool) -> Result<(Value, Vec<(String, usize)>), String> {
        // 선이 이미 있는 바탕(컴파일러 참조) · 이름에 '#' 이 든 파일은 갈아 끼우지 않는다 — 원 id 가 겹칠 수 있다
        if !graph["links"].as_array().is_some_and(Vec::is_empty) || files.iter().chain(unread).any(|f| f.contains('#')) {
            self.reset();
            return build::assemble(graph, kinds, files, unread, tables, defs, local, read_by, notes, commit, server);
        }
        let have: FxSet<&str> = files.iter().map(String::as_str).collect();
        let may: FxSet<&str> = unread.iter().map(String::as_str).collect();
        let (nodes, links, uses) = match self.sites(&have, &may, files, unread, tables, defs, &mut kinds, server) {
            Some(m) => (m.nodes, m.links, m.uses),
            None => {
                build::lap("asm:interleaved");
                self.reset();
                let (nodes, links) = refgraph::sites(&have, &may, tables, defs, &mut kinds, server);
                (nodes, links, None)
            }
        };
        build::lap("assemble:sites");
        let known: std::collections::HashSet<String> = graph["nodes"].as_array().into_iter().flatten().filter_map(|n| n["id"].as_str().map(String::from)).collect();
        let missing: Vec<String> = files.iter().filter(|f| !known.contains(f.as_str())).cloned().collect();
        let new = refgraph::file_nodes(&missing).into_iter().chain(nodes.into_iter().filter(|x| !x["id"].as_str().is_some_and(|i| known.contains(i))));
        graph["nodes"].as_array_mut().ok_or("nodes")?.extend(new);
        graph["links"].as_array_mut().ok_or("links")?.extend(links);
        if !defs.is_empty() {
            let got = refgraph::add_defs(&mut graph, &have, defs, server);
            eprintln!("{}", crate::i18n::trf("정의 목록: 선이 닿는 정의에 자리를 단 것 {} · 새 정의 원 {} · 이름이 겹쳐 못 고른 것 {}", &[&got.matched, &got.added, &got.ambiguous]));
        }
        build::lap("assemble:defs");
        let quiet: Vec<String> = unread.iter().filter(|f| !known.contains(f.as_str())).cloned().collect();
        graph["nodes"].as_array_mut().ok_or("nodes")?.extend(refgraph::unread_nodes(&quiet));
        let same_file = refgraph::local_links(&graph, local);
        build::lap("assemble:local");
        if !same_file.is_empty() {
            graph["local_links"] = Value::Array(same_file);
        }
        if let Some(by) = read_by {
            graph["read_by"] = by.clone();
        }
        if server {
            graph["server_build"] = json!(true);
            let uses = uses.unwrap_or_else(|| refgraph::use_links(&have, tables));
            build::lap("assemble:uses");
            if !uses.is_empty() {
                graph["use_links"] = Value::Array(uses);
            }
        }
        graph["built_at_commit"] = json!(commit);
        let (gaps, notes): (Vec<&String>, Vec<&String>) = notes.iter().partition(|n| n.starts_with(build::GAP));
        if !notes.is_empty() {
            graph["index_notes"] = json!(notes);
        }
        if server && !gaps.is_empty() {
            let mut seen = std::collections::BTreeSet::new();
            graph["read_gaps"] = json!(gaps.into_iter().filter(|g| seen.insert(g.as_str())).collect::<Vec<_>>());
        }
        Ok((graph, kinds))
    }

    /// 갈아 끼운 몫을 모두 버린다 — 글 덩어리로 모은 차례는 선 값을 돌려 받지 않으므로 지난 기억이 남지 않게
    pub fn forget(&mut self) {
        self.reset();
    }

    /// 쓰기가 끝난 그래프에서 선 값을 구간 길이대로 잘라 단위로 돌려 받는다. 크기가 윗선을 넘거나 길이가 안 맞으면 모두 비운다.
    pub fn recycle(&mut self, mut graph: Value) {
        let size = graph["nodes"].as_array().map_or(0, Vec::len) + graph["links"].as_array().map_or(0, Vec::len);
        let total: usize = self.layout.iter().map(|l| l.2).sum();
        let Some(Value::Array(mut links)) = graph.get_mut("links").map(Value::take) else { return self.reset() };
        if size > build::ahead_max() || links.len() != total {
            return self.reset();
        }
        for (from, k, n) in std::mem::take(&mut self.layout).into_iter().rev() {
            let tail = links.split_off(links.len() - n);
            match self.units.get_mut(&from) {
                Some(u) => u.segs[k].links = tail,
                None => return self.reset(),
            }
        }
        for u in self.units.values_mut() {
            u.loaded = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험용 난수(xorshift) — 같은 씨앗이면 같은 고침 차례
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
    const NAMES: [&str; 8] = ["Foo", "Bar", "run", "Run", "parse", "x", "init", ""];
    const DEF_KINDS: [&str; 8] = ["function", "method", "class", "type", "const", "module", "value", "alias"];
    const LANGS: [&str; 3] = ["go", "typescript", "ruby"];

    /// 파일별 묶음(쓴 파일, 그 줄들)
    type Blocks = Vec<(String, Vec<String>)>;

    /// 시험 상태 — 표 셋(둘은 문법 읽개가 아님 · 하나는 문법 읽개)을 파일별 묶음으로, 정의 · 같은 파일 부름 표, 파일 목록 · 읽지 않는 파일
    #[derive(Clone)]
    struct State {
        files: Vec<String>,
        unread: Vec<String>,
        tables: Vec<(bool, Blocks)>,
        defs: Vec<(String, Vec<String>)>,
        local: Vec<(String, Vec<String>)>,
        junk: bool,
    }

    fn row(r: &mut Rng, st: &State, from: &str) -> String {
        let to = match r.below(10) {
            0 => st.unread.first().cloned().unwrap_or_default(),
            1 => "gone/never.go".to_string(),
            2 => from.to_string(),
            _ => r.pick(&st.files).clone(),
        };
        let mut cols = vec![from.to_string(), (1 + r.below(120)).to_string(), to, r.pick(&NAMES).to_string(), r.pick(&KINDS).to_string()];
        let extra = r.below(4);
        if extra >= 1 {
            cols.push(if r.chance(40) { String::new() } else { (1 + r.below(120)).to_string() });
        }
        if extra >= 2 {
            cols.push(r.pick(&["", "EXTRACTED", "INFERRED", "AMBIGUOUS"]).to_string());
        }
        if extra >= 3 {
            cols.push(r.pick(&["", "", "viaX", "component"]).to_string());
        }
        cols.join("\t")
    }

    fn def_row(r: &mut Rng, file: &str) -> String {
        let mut cols = vec![file.to_string(), (1 + r.below(120)).to_string(), r.pick(&DEF_KINDS).to_string(), r.pick(&NAMES[..7]).to_string(), if r.chance(50) { String::new() } else { "Owner".to_string() }, r.pick(&LANGS).to_string()];
        if r.chance(60) {
            cols.push((1 + r.below(200)).to_string());
            if r.chance(40) {
                cols.push(r.pick(&["listed", "held"]).to_string());
            }
        }
        cols.join("\t")
    }

    fn local_row(r: &mut Rng, file: &str) -> String {
        [file.to_string(), (1 + r.below(120)).to_string(), file.to_string(), r.pick(&NAMES[..7]).to_string(), "call".to_string(), (1 + r.below(120)).to_string(), r.pick(&["INFERRED", "AMBIGUOUS", "EXTRACTED", "x"]).to_string()].join("\t")
    }

    fn block(r: &mut Rng, st: &State, from: &str) -> Vec<String> {
        (0..1 + r.below(7)).map(|_| row(r, st, from)).collect()
    }

    fn start(r: &mut Rng) -> State {
        let mut st = State { files: Vec::new(), unread: vec!["img/logo.svg".into(), "doc/a.png".into()], tables: vec![(false, Vec::new()), (false, Vec::new()), (true, Vec::new())], defs: Vec::new(), local: Vec::new(), junk: false };
        for i in 0..12 {
            st.files.push(format!("{}/f{i}.{}", r.pick(&["a", "b", "c"]), r.pick(&["go", "ts", "rb", "html", "js", "php"])));
        }
        st.files.sort();
        st.files.dedup();
        for ti in 0..3 {
            for f in st.files.clone() {
                if r.chance(60) {
                    let b = block(r, &st, &f);
                    st.tables[ti].1.push((f, b));
                }
            }
        }
        for f in st.files.clone() {
            st.defs.push((f.clone(), (0..r.below(7)).map(|_| def_row(r, &f)).collect()));
            st.local.push((f.clone(), (0..r.below(4)).map(|_| local_row(r, &f)).collect()));
        }
        st
    }

    /// 파일 하나의 줄이 한 줄씩 밀린 것처럼 — 그 파일에서 나가는 줄 칸과 그 파일을 가리키는 정의 줄 칸이 모두 달라진다
    fn shift(st: &mut State, file: &str) {
        for (_, blocks) in &mut st.tables {
            for (from, rows) in blocks.iter_mut() {
                for r in rows.iter_mut() {
                    let mut c: Vec<String> = r.split('\t').map(String::from).collect();
                    if from == file {
                        if let Some(l) = c.get(1).and_then(|l| l.parse::<usize>().ok()) {
                            c[1] = (l + 1).to_string();
                        }
                    }
                    if c.get(2).is_some_and(|t| t == file) {
                        if let Some(l) = c.get(5).and_then(|l| l.parse::<usize>().ok()) {
                            c[5] = (l + 1).to_string();
                        }
                    }
                    *r = c.join("\t");
                }
            }
        }
        for (f, rows) in st.defs.iter_mut().chain(st.local.iter_mut()) {
            if f == file {
                for r in rows.iter_mut() {
                    let mut c: Vec<String> = r.split('\t').map(String::from).collect();
                    if let Some(l) = c.get(1).and_then(|l| l.parse::<usize>().ok()) {
                        c[1] = (l + 1).to_string();
                    }
                    *r = c.join("\t");
                }
            }
        }
    }

    fn edit(r: &mut Rng, st: &mut State, history: &[State]) {
        match r.below(14) {
            0..=2 => {
                // 한 표의 한 파일 줄들을 새로 쓴다(없던 파일이면 더한다)
                let ti = r.below(3);
                let f = r.pick(&st.files).clone();
                let b = block(r, st, &f);
                match st.tables[ti].1.iter_mut().find(|(x, _)| *x == f) {
                    Some(e) => e.1 = b,
                    None => {
                        let at = r.below(st.tables[ti].1.len() + 1);
                        st.tables[ti].1.insert(at, (f, b));
                    }
                }
            }
            3 | 4 => {
                let f = r.pick(&st.files).clone();
                shift(st, &f);
            }
            5 => {
                // 새 파일(줄은 비어 있을 수 있다)
                let f = format!("{}/new{}.{}", r.pick(&["a", "b", "z"]), r.below(40), r.pick(&["go", "ts", "html"]));
                if !st.files.contains(&f) {
                    st.files.push(f.clone());
                    st.files.sort();
                    let b = block(r, st, &f);
                    let ti = r.below(3);
                    st.tables[ti].1.push((f.clone(), b));
                    let d: Vec<String> = (0..r.below(5)).map(|_| def_row(r, &f)).collect();
                    st.defs.push((f, d));
                }
            }
            6 => {
                // 파일 지움 — 그 파일에서 나가는 줄 · 정의는 사라지고 다른 파일의 줄은 그 파일이 읽지 않는 것이 된다
                if st.files.len() > 3 {
                    let f = st.files.remove(r.below(st.files.len()));
                    for (_, blocks) in &mut st.tables {
                        blocks.retain(|(x, _)| *x != f);
                    }
                    st.defs.retain(|(x, _)| *x != f);
                    st.local.retain(|(x, _)| *x != f);
                }
            }
            7 => {
                // 같은 이름 정의를 더하거나 지운다 — join 이 뒤집힌다
                let f = r.pick(&st.files).clone();
                if let Some(e) = st.defs.iter_mut().find(|(x, _)| *x == f) {
                    if r.chance(50) && !e.1.is_empty() {
                        let d = e.1[r.below(e.1.len())].clone();
                        e.1.push(d);
                    } else if !e.1.is_empty() {
                        e.1.remove(r.below(e.1.len()));
                    } else {
                        let d = def_row(r, &f);
                        e.1.push(d);
                    }
                }
            }
            8 => {
                // 되돌리기
                if !history.is_empty() {
                    *st = r.pick(history).clone();
                }
            }
            9 => {
                // 한 표에서 파일 묶음의 차례를 바꾼다
                let ti = r.below(3);
                let n = st.tables[ti].1.len();
                if n > 1 {
                    let (a, b) = (r.below(n), r.below(n));
                    st.tables[ti].1.swap(a, b);
                }
            }
            10 => {
                // 읽지 않는 파일 하나를 더하거나 뺀다
                if st.unread.len() > 1 && r.chance(50) {
                    st.unread.pop();
                } else {
                    st.unread.push(format!("img/p{}.png", r.below(4)));
                    st.unread.dedup();
                }
            }
            11 => {
                // 같은 파일 안 부름 · 정의 줄 하나를 바꾼다
                let f = r.pick(&st.files).clone();
                let d = def_row(r, &f);
                let l = local_row(r, &f);
                if let Some(e) = st.defs.iter_mut().find(|(x, _)| *x == f) {
                    e.1.push(d);
                }
                if let Some(e) = st.local.iter_mut().find(|(x, _)| *x == f) {
                    e.1.push(l);
                }
            }
            12 => {
                // 한 표를 비우거나 주석 · 빈 줄을 끼운다 · 한 파일 묶음을 떨어뜨려 두 번 나오게 한다(갈아 끼우지 않는 모양)
                let ti = r.below(3);
                match r.below(3) {
                    0 => st.tables[ti].1.clear(),
                    1 => st.junk = !st.junk,
                    _ => {
                        if let Some(e) = st.tables[ti].1.first().cloned() {
                            st.tables[ti].1.push(e);
                        }
                    }
                }
            }
            _ => {
                // 같은 줄을 다른 표에도 — 표를 넘는 중복 제거
                let f = r.pick(&st.files).clone();
                let src = st.tables.iter().flat_map(|t| t.1.iter()).find(|(x, _)| *x == f).cloned();
                if let Some(b) = src {
                    let ti = r.below(3);
                    match st.tables[ti].1.iter_mut().find(|(x, _)| *x == f) {
                        Some(e) => e.1.extend(b.1),
                        None => st.tables[ti].1.push(b),
                    }
                }
            }
        }
    }

    fn render(st: &State) -> (Vec<(bool, String)>, String, String) {
        let tables = st
            .tables
            .iter()
            .map(|(g, blocks)| {
                let mut t = String::new();
                if st.junk {
                    t.push_str("# 머리\n\n");
                }
                for (_, rows) in blocks {
                    for r in rows {
                        t.push_str(r);
                        t.push('\n');
                    }
                    if st.junk {
                        t.push('\n');
                    }
                }
                (*g, t)
            })
            .collect();
        let join = |parts: &[(String, Vec<String>)]| -> String { st.files.iter().flat_map(|f| parts.iter().filter(move |(x, _)| x == f)).flat_map(|(_, rows)| rows.iter()).map(|r| format!("{r}\n")).collect() };
        (tables, join(&st.defs), join(&st.local))
    }

    /// 갈아 끼운 모음이 매번 통째로 모은 것과 바이트까지 같다 — 여러 씨앗 · server 둘 · 고침 여러 종류
    #[test]
    fn swapped_assembly_equals_whole_assembly() {
        let (mut reused, mut rebuilt, mut busy) = (0, 0, 0);
        for server in [true, false] {
            for seed in 1..=12u64 {
                let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
                let mut st = start(&mut r);
                let mut asm = Asm::default();
                let mut history: Vec<State> = Vec::new();
                for step in 0..60 {
                    if step > 0 {
                        edit(&mut r, &mut st, &history);
                    }
                    history.push(st.clone());
                    let (tables, defs, local) = render(&st);
                    let tabs: Vec<(bool, &str)> = tables.iter().map(|(g, t)| (*g, t.as_str())).collect();
                    let graph = || json!({"nodes": refgraph::file_nodes(&st.files), "links": []});
                    let whole = build::assemble(graph(), Vec::new(), &st.files, &st.unread, &tabs, &defs, &local, None, &[], "c", server).unwrap();
                    let cached = asm.assemble(graph(), Vec::new(), &st.files, &st.unread, &tabs, &defs, &local, None, &[], "c", server).unwrap();
                    let (a, b) = (serde_json::to_string(&whole.0).unwrap(), serde_json::to_string(&cached.0).unwrap());
                    assert!(a == b, "seed {seed} step {step} server {server}: 그래프가 다르다\n통째: {}\n갈아: {}", &a[..a.len().min(3000)], &b[..b.len().min(3000)]);
                    assert_eq!(whole.1, cached.1, "seed {seed} step {step}: 종류별 수가 다르다");
                    busy += usize::from(whole.0["links"].as_array().is_some_and(|l| l.len() > 10));
                    assert!(server || !whole.0["use_links"].as_array().is_some_and(|u| !u.is_empty()), "server 가 아니면 use_links 가 없다");
                    asm.recycle(cached.0);
                }
                reused += asm.reused;
                rebuilt += asm.rebuilt;
            }
        }
        // 갈아 끼우기가 실제로 일어났는지 — 지난번 단위를 쓴 것이 다시 만든 것보다 많아야 한다
        assert!(reused > rebuilt, "reused {reused} rebuilt {rebuilt}");
        // 빈 그래프끼리 견준 것이 아니다 — 선이 열 개를 넘는 단계가 대부분이어야 한다
        assert!(busy > 1000, "busy {busy}");
    }

    /// PHP 를 두 읽개가 함께 읽을 때 문법 읽개의 짐작을 버리는 규칙(`refgraph::two_readers_call`)도 통째로 모은 것과 같다 — 선 · 정의 원 · 종류별 수,
    /// 표 차례 둘, 그리고 짚은 줄이 생기고 없어지는 고침 뒤에도(단위를 다시 쓰는 길)
    #[test]
    fn guesses_at_settled_php_calls_are_dropped_like_the_whole_assembly() {
        let files: Vec<String> = ["a.php", "a.rb", "b.php", "b.rb", "c.php", "c.rb", "z.php"].map(String::from).into();
        let settled = "a.php\t3\tb.php\tsave\tcall\t2\nz.php\t1\tb.php\tsave\tcall\t2\n";
        let ruby = "a.rb\t3\tb.rb\tsave\tcall\t2\n";
        let tree = "a.php\t3\tc.php\tsave\tcall\t5\tAMBIGUOUS\tambiguous\n\
                    a.php\t3\tb.php\tsave\tcall\t2\tEXTRACTED\timport\n\
                    a.php\t3\tc.php\topen\tcall\t7\tINFERRED\tunique-method\n\
                    a.php\t4\tc.php\tsave\tcall\t5\tINFERRED\tunique-method\n\
                    a.php\t5\tc.php\tsave\tcall\t5\tEXTRACTED\ttyped-local\n\
                    a.rb\t3\tc.rb\tsave\tcall\t5\tAMBIGUOUS\tambiguous\n";
        let ids = |g: &Value| -> Vec<String> { g["links"].as_array().unwrap().iter().map(|l| format!("{} {} {} {}", l["source"].as_str().unwrap(), l["source_location"].as_str().unwrap(), l["target"].as_str().unwrap(), l["confidence"].as_str().unwrap())).collect() };
        for tree_first in [false, true] {
            let mut asm = Asm::default();
            // 짚은 줄이 있다 → 없다 → 다시 있다
            for (round, on) in [true, false, true].into_iter().enumerate() {
                let php = if on { format!("{settled}{ruby}") } else { ruby.to_string() };
                let tables: Vec<(bool, &str)> = if tree_first { vec![(true, tree), (false, &php)] } else { vec![(false, &php), (true, tree)] };
                let graph = || json!({"nodes": refgraph::file_nodes(&files), "links": []});
                let whole = build::assemble(graph(), Vec::new(), &files, &[], &tables, "", "", None, &[], "c", true).unwrap();
                let cached = asm.assemble(graph(), Vec::new(), &files, &[], &tables, "", "", None, &[], "c", true).unwrap();
                assert_eq!(ids(&cached.0), ids(&whole.0), "tree_first {tree_first} round {round}");
                assert_eq!(cached.1, whole.1, "종류별 수: tree_first {tree_first} round {round}");
                assert_eq!(serde_json::to_string(&cached.0).unwrap(), serde_json::to_string(&whole.0).unwrap());
                // 헛시험이 아니게 — 버린 짐작은 짚은 줄이 있을 때만 없고, 다른 이름 · 다른 줄 · 다른 언어의 짐작은 늘 있다
                let got = ids(&cached.0);
                assert_eq!(got.contains(&"a.php L3 c.php#save#5 AMBIGUOUS".to_string()), !on, "{got:?}");
                for kept in ["a.php L3 c.php#open#7 INFERRED", "a.php L4 c.php#save#5 INFERRED", "a.rb L3 c.rb#save#5 AMBIGUOUS"] {
                    assert!(got.contains(&kept.to_string()), "{kept}: {got:?}");
                }
                asm.recycle(cached.0);
            }
            assert!(asm.reused > 0, "갈아 끼우는 길을 안 지났다");
        }
    }

    /// 선 값이 돌아오지 않은(쓰기 실패 등) 단위는 다음 차례에 다시 만든다
    #[test]
    fn units_without_returned_links_are_rebuilt() {
        let mut r = Rng(7);
        let st = start(&mut r);
        let (tables, defs, local) = render(&st);
        let tabs: Vec<(bool, &str)> = tables.iter().map(|(g, t)| (*g, t.as_str())).collect();
        let graph = || json!({"nodes": refgraph::file_nodes(&st.files), "links": []});
        let mut asm = Asm::default();
        let first = asm.assemble(graph(), Vec::new(), &st.files, &st.unread, &tabs, &defs, &local, None, &[], "c", true).unwrap();
        drop(first); // recycle 을 부르지 않았다
        let whole = build::assemble(graph(), Vec::new(), &st.files, &st.unread, &tabs, &defs, &local, None, &[], "c", true).unwrap();
        let again = asm.assemble(graph(), Vec::new(), &st.files, &st.unread, &tabs, &defs, &local, None, &[], "c", true).unwrap();
        assert_eq!(serde_json::to_string(&whole.0).unwrap(), serde_json::to_string(&again.0).unwrap());
    }
}
