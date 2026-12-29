//! 길찾기(code-lanes trace) — 이름 하나에서 부르는 쪽 · 부르는 것을 여러 단계 따라간다(지도 색인의 call_in · call_out).

use crate::i18n::kof;
use crate::index::View;
use serde_json::{json, Map, Value};
use std::collections::HashSet;

pub struct Trace<'a> {
    pub view: &'a View<'a>,
    pub each: usize,
}

impl Trace<'_> {
    fn info(&self, k: usize) -> Map<String, Value> {
        let idx = self.view.idx;
        let (name, file, line, test, func) = (idx.name(k), idx.file_name(k), idx.line_of(k), idx.is_test(k), idx.is_function(k));
        let mut out = Map::new();
        out.insert("name".into(), json!(name));
        out.insert("kind".into(), json!(if func { "function" } else { "other" }));
        out.insert("file".into(), json!(file));
        out.insert("line".into(), json!(line));
        out.insert("test".into(), json!(test));
        if let Value::Object(place) = self.view.place_at(file, line) {
            out.extend(place);
        }
        out
    }

    /// 이웃 — (이웃, 부른 파일, 부른 줄, 꼴: 0 정확 · 1 이름으로 이음 · 2 씀).
    fn next(&self, k: usize, up: bool) -> Vec<(usize, String, i32, i32)> {
        let idx = self.view.idx;
        idx.edges(k, up).into_iter().map(|(other, line, how)| (other, idx.file_name(if up { other } else { k }).to_string(), line, how)).collect()
    }

    fn key(&self, k: usize) -> String {
        let i = self.info(k);
        format!("{}:{}:{}", i["file"], i["line"], i["name"])
    }

    fn walk(&self, k: usize, up: bool, depth: usize, seen: &mut HashSet<String>) -> (usize, Vec<Value>) {
        let mut found = self.next(k, up);
        // 같은 이웃이 여러 줄에서 부르면 첫 줄만(파일 · 줄 차례)
        found.sort_by(|a, b| (a.1.as_str(), a.2).cmp(&(b.1.as_str(), b.2)));
        let mut once = HashSet::new();
        found.retain(|(n, ..)| once.insert(self.key(*n)));
        let total = found.len();
        let rows = found
            .into_iter()
            .take(self.each)
            .map(|(n, _, line, how)| {
                let mut row = self.info(n);
                row.insert("at".into(), json!(line));
                row.insert("how".into(), json!(["exact", "guess", "use"].get(how as usize).copied().unwrap_or("guess")));
                let fresh = seen.insert(self.key(n));
                row.insert("again".into(), json!(!fresh));
                if fresh && depth > 1 {
                    let (more, kids) = self.walk(n, up, depth - 1, seen);
                    row.insert("total".into(), json!(more));
                    row.insert("children".into(), json!(kids));
                }
                Value::Object(row)
            })
            .collect();
        (total, rows)
    }

    /// 이름(같은 이름 전부, 선언한 것 5개 · 담은 것 5개까지) → [{뿌리 칸…, source, up: {total, items}, down: {total, items}}].
    pub fn view(&self, q: &str, depth: usize, up: bool, down: bool) -> Value {
        let (mut hits, mut held): (Vec<usize>, Vec<usize>) = self.view.exact_syms(q).into_iter().partition(|k| !self.view.idx.is_kept_name(*k));
        // 함수를 담은 변수 · 열쇠도 낸다 — 선언한 함수 · 클래스의 다섯 자리를 빼앗지 않게 따로 다섯까지, 물은 글에 더 가까운 것만 앞에
        let versus = self.view.versus(q, &hits);
        held.retain(|k| versus(*k).is_le());
        held.sort_by_key(|k| versus(*k));
        let total = hits.len() + held.len();
        hits.truncate(5);
        held.truncate(5);
        let ahead = held.partition_point(|k| versus(*k).is_lt());
        let items: Vec<Value> = held[..ahead]
            .iter()
            .chain(&hits)
            .chain(&held[ahead..])
            .map(|k| {
                let mut row = self.info(*k);
                row.insert("source".into(), json!(kof("지도 색인", &[])));
                for (on, way, name) in [(up, true, "up"), (down, false, "down")] {
                    if on {
                        let mut seen = HashSet::from([self.key(*k)]);
                        let (total, kids) = self.walk(*k, way, depth, &mut seen);
                        row.insert(name.into(), json!({"total": total, "items": kids}));
                    }
                }
                Value::Object(row)
            })
            .collect();
        json!({"total": total, "depth": depth, "items": items})
    }
}

