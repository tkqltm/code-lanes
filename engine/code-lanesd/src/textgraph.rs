//! 그래프(graph.json 본문)를 글 그대로 쥐는 꼴 — 노드 · 선 수십만 개를 `serde_json::Value` 나무로 쥐지 않는다.
//!
//! `Value` 나무는 선 하나가 키마다 글을 따로 잡아 약 1KB 를 차지하고(파일 글은 약 0.2KB), 만드는 데도 놓는 데도 선 하나에 몇 마이크로초가 든다
//! (1만 4천 파일짜리 저장소 크기의 노드 + 선 + 같은 파일 부름 60만 개: 만들기 약 4.7초 · 놓기 약 1.1초 · 메모리 약 1.1GB). 여기서는 배열을 칸마다
//! "[행,행,…]" 글 덩어리(chunk)로 쥔다. graph.json 을 쓸 때는 덩어리를 그대로 잇고(글자는 `serde_json::to_writer(&Value)` 와 같다),
//! 색인 · 지도는 덩어리를 여러 실로 나눠 읽는다(`par_map`).

use serde_json::Value;
use std::io::Write;

/// 덩어리 하나의 행 수 — 읽는 실이 고르게 나눠 갖도록 작게(선 33만 → 20덩어리)
pub const CHUNK_ROWS: usize = 16 * 1024;
/// 글 덩어리로 쥐는 배열 칸 — 나머지 칸(읽개 · 알림 · 수 …)은 Value 그대로(시험이 Value 그래프를 글로 바꿀 때 쓴다)
#[cfg(test)]
pub const ROW_KEYS: [&str; 4] = ["nodes", "links", "local_links", "use_links"];

/// 배열 칸 하나 — 덩어리마다 "[행,행,…]"(빈 덩어리 = "[]")
#[derive(Default, Debug, PartialEq)]
pub struct Rows {
    pub chunks: Vec<Vec<u8>>,
    pub len: usize,
}

#[derive(Debug, PartialEq)]
pub enum Part {
    Rows(Rows),
    Value(Value),
}

/// 최상위 칸을 graph.json 에 적힌 차례대로 쥔 그래프
#[derive(Default, Debug, PartialEq)]
pub struct TextGraph {
    parts: Vec<(String, Part)>,
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |p| p.get()).clamp(1, 6)
}

/// 할 일 조각들을 `n` 개 실이 나눠 하고 결과를 조각 차례로 돌려준다
fn run_pieces<A: Send, R: Send>(pieces: Vec<A>, n: usize, work: impl Fn(A) -> R + Sync) -> Vec<R> {
    let total = pieces.len();
    if n < 2 || total < 2 {
        return pieces.into_iter().map(work).collect();
    }
    let queue = std::sync::Mutex::new(pieces.into_iter().enumerate().collect::<std::collections::VecDeque<_>>());
    let done = std::sync::Mutex::new(Vec::<(usize, R)>::with_capacity(total));
    std::thread::scope(|s| {
        for _ in 0..n.min(total) {
            s.spawn(|| loop {
                let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                let Some((k, piece)) = next else { break };
                let r = work(piece);
                done.lock().unwrap_or_else(|e| e.into_inner()).push((k, r));
            });
        }
    });
    let mut out = done.into_inner().unwrap_or_else(|e| e.into_inner());
    out.sort_by_key(|(k, _)| *k);
    out.into_iter().map(|(_, r)| r).collect()
}

/// 행을 하나씩 글로 써 덩어리를 쌓는다(Value 를 거치지 않고 바로 graph.json 글을 만드는 쪽이 쓴다)
#[derive(Default)]
pub struct RowBuilder {
    chunks: Vec<Vec<u8>>,
    cur: Vec<u8>,
    n: usize,
    len: usize,
}

impl RowBuilder {
    /// 행 하나 — f 가 JSON 객체 글을 buf 끝에 쓴다
    pub fn row(&mut self, f: impl FnOnce(&mut Vec<u8>)) {
        if self.cur.is_empty() {
            self.cur.reserve(CHUNK_ROWS * 160);
            self.cur.push(b'[');
        }
        if self.n > 0 {
            self.cur.push(b',');
        }
        f(&mut self.cur);
        self.n += 1;
        self.len += 1;
        if self.n == CHUNK_ROWS {
            self.cur.push(b']');
            self.chunks.push(std::mem::take(&mut self.cur));
            self.n = 0;
        }
    }

    pub fn finish(mut self) -> Rows {
        if self.n > 0 || self.chunks.is_empty() {
            if self.cur.is_empty() {
                self.cur.push(b'[');
            }
            self.cur.push(b']');
            self.chunks.push(self.cur);
        }
        Rows { chunks: self.chunks, len: self.len }
    }
}

/// JSON 글 하나(따옴표 포함)를 쓴다 — `serde_json` 이 글을 쓰는 것과 같은 글자(`"` · `\` · 제어 글자만 바꾸고 나머지는 그대로)
pub fn push_str(buf: &mut Vec<u8>, s: &str) {
    buf.push(b'"');
    push_esc(buf, s);
    buf.push(b'"');
}

/// 따옴표 없이 글자만(여러 조각을 한 글로 이을 때)
pub fn push_esc(buf: &mut Vec<u8>, s: &str) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let bytes = s.as_bytes();
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let esc: &[u8] = match b {
            b'"' => b"\\\"",
            b'\\' => b"\\\\",
            0x08 => b"\\b",
            0x0c => b"\\f",
            b'\n' => b"\\n",
            b'\r' => b"\\r",
            b'\t' => b"\\t",
            0..=0x1f => {
                buf.extend_from_slice(&bytes[start..i]);
                buf.extend_from_slice(b"\\u00");
                buf.push(HEX[(b >> 4) as usize]);
                buf.push(HEX[(b & 0xf) as usize]);
                start = i + 1;
                continue;
            }
            _ => continue,
        };
        buf.extend_from_slice(&bytes[start..i]);
        buf.extend_from_slice(esc);
        start = i + 1;
    }
    buf.extend_from_slice(&bytes[start..]);
}

impl Rows {
    /// 값 배열을 글 덩어리로 — 값은 읽기만 한다(놓는 일은 부르는 쪽 몫: 같은 구역에서 한 실이 놓는 것이 여러 실이 구역 자물쇠를 다투는 것보다 빠르다). 덩어리는 실들이 나눠 만든다.
    #[cfg(test)]
    fn from_values(items: &[Value]) -> Rows {
        let pieces: Vec<&[Value]> = if items.is_empty() { vec![items] } else { items.chunks(CHUNK_ROWS).collect() };
        let chunks = run_pieces(pieces, threads(), |piece| {
            let mut buf: Vec<u8> = Vec::with_capacity(piece.len() * 192 + 2);
            buf.push(b'[');
            for (k, v) in piece.iter().enumerate() {
                if k > 0 {
                    buf.push(b',');
                }
                // Value 를 글로 쓰는 것은 실패하지 않는다(열쇠는 글)
                let _ = serde_json::to_writer(&mut buf, v);
            }
            buf.push(b']');
            buf
        });
        Rows { chunks, len: items.len() }
    }

    fn write_to(&self, w: &mut dyn Write) -> std::io::Result<()> {
        let mut first = true;
        for c in &self.chunks {
            let inner = &c[1..c.len() - 1];
            if inner.is_empty() {
                continue;
            }
            if !first {
                w.write_all(b",")?;
            }
            first = false;
            w.write_all(inner)?;
        }
        Ok(())
    }
}

impl TextGraph {
    /// 칸들을 차례대로 — 짓는 쪽이 값 · 글 덩어리를 직접 넘길 때
    pub fn from_parts(parts: Vec<(String, Part)>) -> TextGraph {
        TextGraph { parts }
    }

    /// Value 그래프를 글로 바꾼다(읽기만 한다 — 그래프는 그대로 남고, 놓는 것은 부르는 쪽 몫). 객체가 아니면 None.
    /// ROW_KEYS 의 배열 칸만 덩어리로, 나머지 칸은 Value 사본으로 쥔다.
    #[cfg(test)]
    pub fn from_value(graph: &Value) -> Option<TextGraph> {
        let map = graph.as_object()?;
        let parts = map
            .iter()
            .map(|(k, v)| match v {
                Value::Array(a) if ROW_KEYS.contains(&k.as_str()) => (k.clone(), Part::Rows(Rows::from_values(a))),
                v => (k.clone(), Part::Value(v.clone())),
            })
            .collect();
        Some(TextGraph { parts })
    }

    fn part(&self, key: &str) -> Option<&Part> {
        self.parts.iter().find(|(k, _)| k == key).map(|(_, p)| p)
    }

    /// 칸이 값으로 든 것(작은 배열 · 글 · 수 …) — 긴 배열(덩어리)이면 None
    pub fn value(&self, key: &str) -> Option<&Value> {
        match self.part(key)? {
            Part::Value(v) => Some(v),
            Part::Rows(_) => None,
        }
    }

    /// 배열 칸의 길이(없거나 배열이 아니면 0)
    pub fn len_of(&self, key: &str) -> usize {
        match self.part(key) {
            Some(Part::Rows(r)) => r.len,
            Some(Part::Value(v)) => v.as_array().map_or(0, Vec::len),
            None => 0,
        }
    }

    /// 노드 + 선 수 — 미리 만들기 윗선 · 기록에 쓰는 크기
    pub fn size(&self) -> usize {
        self.len_of("nodes") + self.len_of("links")
    }

    /// graph.json 글을 그대로 쓴다 — `serde_json::to_writer(&Value)` 와 같은 글자
    pub fn write_to(&self, w: &mut dyn Write) -> std::io::Result<()> {
        w.write_all(b"{")?;
        for (k, (key, part)) in self.parts.iter().enumerate() {
            if k > 0 {
                w.write_all(b",")?;
            }
            serde_json::to_writer(&mut *w, key)?;
            w.write_all(b":")?;
            match part {
                Part::Value(v) => serde_json::to_writer(&mut *w, v)?,
                Part::Rows(r) => {
                    w.write_all(b"[")?;
                    r.write_to(w)?;
                    w.write_all(b"]")?;
                }
            }
        }
        w.write_all(b"}")
    }

    /// 배열 칸을 덩어리마다 여러 실로 읽어 차례대로 이어 붙인다. 없는 칸 · 빈 배열 = 빈 목록. 읽은 것이 덩어리의 글을 빌려 쓸 수 있도록 f 는 `&'a [u8]` 를 받는다.
    pub fn par_map<'a, T: Send + 'a>(&'a self, key: &str, f: impl Fn(&'a [u8]) -> Result<Vec<T>, String> + Sync) -> Result<Vec<T>, String> {
        match self.part(key) {
            None => Ok(Vec::new()),
            Some(Part::Value(Value::Array(a))) if a.is_empty() => Ok(Vec::new()),
            Some(Part::Value(_)) => Err(format!("{key} is not an array")),
            Some(Part::Rows(r)) => {
                let pieces: Vec<&[u8]> = r.chunks.iter().map(Vec::as_slice).collect();
                let parts = run_pieces(pieces, threads(), &f);
                let mut out = Vec::with_capacity(r.len);
                for p in parts {
                    out.extend(p?);
                }
                Ok(out)
            }
        }
    }

    /// 시험 · 비교용 — 글 전체를 다시 Value 로
    #[cfg(test)]
    pub fn to_value(&self) -> Value {
        let mut buf = Vec::new();
        self.write_to(&mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn big_graph(n: usize) -> Value {
        let nodes: Vec<Value> = (0..n / 2).map(|i| json!({"id": format!("f{}.ts#n{i}", i % 7), "label": "한글 \"따옴표\" \\ 줄\n바꿈", "source_file": format!("f{}.ts", i % 7), "file_type": "code"})).collect();
        let links: Vec<Value> = (0..n).map(|i| json!({"source": format!("f{}.ts", i % 7), "target": format!("f{}.ts#n{}", (i + 1) % 7, i % 11), "relation": "calls", "confidence": "EXTRACTED", "source_file": "a.ts", "source_location": format!("L{i}")})).collect();
        json!({"nodes": nodes, "links": links, "local_links": [], "server_build": true, "use_links": (0..10).map(|i| json!({"source": format!("a{i}"), "target": "b", "confidence": "INFERRED"})).collect::<Vec<_>>(), "built_at_commit": "abc", "index_notes": null})
    }

    #[test]
    fn writes_the_same_bytes_as_the_value() {
        for n in [0, 3, 4095, 4097, CHUNK_ROWS, CHUNK_ROWS * 2 + 5, CHUNK_ROWS * 3 + 1] {
            let g = big_graph(n);
            let want = serde_json::to_vec(&g).unwrap();
            let t = TextGraph::from_value(&g).unwrap();
            let mut got = Vec::new();
            t.write_to(&mut got).unwrap();
            assert_eq!(got, want, "n = {n}");
            assert_eq!(t.to_value(), g);
            assert_eq!(t.len_of("links"), n);
            assert_eq!(t.size(), n + n / 2);
        }
    }

    #[test]
    fn keeps_the_order_of_the_top_level_keys() {
        let t = TextGraph::from_value(&big_graph(10)).unwrap();
        let keys: Vec<&str> = t.parts.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["nodes", "links", "local_links", "server_build", "use_links", "built_at_commit", "index_notes"]);
    }

    #[test]
    fn a_graph_that_is_not_an_object_comes_back() {
        assert!(TextGraph::from_value(&json!([1, 2])).is_none());
    }

    #[test]
    fn par_map_reads_every_row_once_in_order() {
        let n = CHUNK_ROWS * 3 + 7;
        let t = TextGraph::from_value(&big_graph(n)).unwrap();
        let locs = t.par_map("links", |b| serde_json::from_slice::<Vec<Value>>(b).map(|v| v.iter().map(|l| l["source_location"].as_str().unwrap().to_string()).collect()).map_err(|e| e.to_string())).unwrap();
        assert_eq!(locs.len(), n);
        assert!(locs.iter().enumerate().all(|(i, l)| *l == format!("L{i}")));
        // 짧은 배열도 덩어리 · 없는 칸
        assert_eq!(t.par_map("use_links", |b| serde_json::from_slice::<Vec<Value>>(b).map_err(|e| e.to_string())).unwrap().len(), 10);
        assert!(t.par_map("local_links", |b| serde_json::from_slice::<Vec<Value>>(b).map_err(|e| e.to_string())).unwrap().is_empty());
        assert!(t.par_map("nothing", |b| serde_json::from_slice::<Vec<Value>>(b).map_err(|e| e.to_string())).unwrap().is_empty());
    }

    #[test]
    fn a_row_that_fails_to_read_fails_the_whole_read() {
        let t = TextGraph::from_value(&big_graph(4097)).unwrap();
        assert!(t.par_map("links", |_| Err::<Vec<u8>, _>("no".into())).is_err());
    }

    #[test]
    fn row_builder_makes_the_same_chunks_as_from_values() {
        for n in [0, 1, CHUNK_ROWS - 1, CHUNK_ROWS, CHUNK_ROWS + 3, CHUNK_ROWS * 2] {
            let g = big_graph(n);
            let items = g["links"].as_array().unwrap();
            let mut b = RowBuilder::default();
            for v in items {
                b.row(|buf| buf.extend_from_slice(v.to_string().as_bytes()));
            }
            assert_eq!(b.finish(), Rows::from_values(items), "n = {n}");
        }
    }

    #[test]
    fn push_str_writes_what_serde_json_writes() {
        let mut all: Vec<String> = (0u32..0x250).filter_map(char::from_u32).map(String::from).collect();
        all.extend(["", "plain", "a\"b\\c", "줄\n바꿈\t탭\r", "\u{7f}\u{1f}\u{0}\u{8}\u{c}", "한글 😀 ", "src/a b/\"x\".ts"].map(String::from));
        all.push((0u32..0x30).filter_map(char::from_u32).collect());
        for s in all {
            let mut got = Vec::new();
            push_str(&mut got, &s);
            assert_eq!(got, serde_json::to_vec(&s).unwrap(), "{s:?}");
        }
    }
}
