//! 이름 · 파일 · 부름 · 시험 색인 — 파이썬이 만든 캐시(<캐시 폴더>/<저장소>/code-map-index.json)를 읽어 답한다.

use crate::i18n::{self, kof, trf};
use crate::maps::Loaded;
use crate::rules::Conf;
use base64::Engine;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

const SYM: i32 = 1;
const CLASS: i32 = 2;
const TEST: i32 = 4;
/// 나열 전용 정의의 갈래(xref::LIST_*) — 찾기만 함수 · 클래스 뒤에 나열한다
const LIST_SPEC: i32 = 8;
const LIST_LOCAL: i32 = 16;
const LIST_TYPE: i32 = 32;
const LIST_MODULE: i32 = 64;
const LIST_VALUE: i32 = 128;
const HELD: i32 = 256;
const LIST_ALIAS: i32 = 512;
const LOOSE: i32 = 1024;
const SIDE: i32 = 2048;
const LISTED: i32 = LIST_SPEC | LIST_LOCAL | LIST_TYPE | LIST_MODULE | LIST_VALUE | LIST_ALIAS;
const W: i32 = 1;
const R: i32 = 2;
const HOW: [&str; 5] = ["call", "guess", "ref", "name", "file"];
pub const XREF_MAX: i64 = 5000;

/// CSR 표 — i 줄의 칸들은 cols[*][off[i]..off[i+1]].
#[derive(Default)]
pub struct Table {
    off: Vec<i32>,
    cols: Vec<Vec<i32>>,
}

impl Table {
    fn range(&self, i: usize) -> std::ops::Range<usize> {
        // 색인에 없는 표(새 띄우기에만 있는 것)는 빈 줄
        if self.off.is_empty() {
            return 0..0;
        }
        self.off[i] as usize..self.off[i + 1] as usize
    }

    fn degree(&self, i: usize) -> usize {
        self.range(i).len()
    }
}

/// 숫자 목록 — {"i32": base64(작은 끝 4바이트씩)} 또는 그냥 목록.
fn ints(v: &Value) -> Vec<i32> {
    match v["i32"].as_str() {
        Some(text) => base64::engine::general_purpose::STANDARD
            .decode(text)
            .unwrap_or_default()
            .chunks_exact(4)
            .map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect(),
        None => v.as_array().into_iter().flatten().filter_map(|x| x.as_i64()).map(|x| x as i32).collect(),
    }
}

fn table(v: &Value) -> Table {
    let mut cols: Vec<Vec<i32>> = v["cols"].as_array().into_iter().flatten().map(ints).collect();
    // 줄이 하나도 없으면 쓰는 쪽(xref::csr)이 열 수를 몰라 cols 를 비운다 — 빈 열을 채워 cols[0] 이 넘치지 않게 한다.
    if cols.is_empty() {
        cols = vec![Vec::new(); 4];
    }
    Table { off: ints(&v["off"]), cols }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().map(|s| s.as_str().unwrap_or("").to_string()).collect()
}

fn fix_of(files: &[String]) -> HashMap<String, usize> {
    files.iter().enumerate().map(|(i, f)| (f.clone(), i)).collect()
}

/// 자료 계약 — 자리(site)는 열쇠 차례.
pub struct Contracts {
    keys: Vec<String>,
    files: Vec<String>,
    langs: Vec<String>,
    hows: Vec<String>,
    site_file: Vec<i32>,
    site_line: Vec<i32>,
    site_key: Vec<i32>,
    site_role: Vec<i32>,
    site_lang: Vec<i32>,
    site_how: Vec<i32>,
    link_w: Vec<i32>,
    link_r: Vec<i32>,
    link_shared: Vec<i32>,
    value: Value,
    owner: Value,
    link_same: Value,
    key_off: Vec<usize>,
    kix: HashMap<String, usize>,
    fix: HashMap<String, usize>,
    by_file: HashMap<i32, Vec<usize>>,
    out_of: HashMap<usize, Vec<usize>>,
    by_kf: HashMap<(i32, i32, i32), Vec<usize>>,
}

fn contracts(c: &Value) -> Option<Contracts> {
    if !c.is_object() {
        return None;
    }
    let col = |name: &str| ints(&c[name]);
    let (keys, files) = (strings(&c["keys"]), strings(&c["files"]));
    let (site_file, site_key, site_role, link_w, link_r) = (col("site_file"), col("site_key"), col("site_role"), col("link_w"), col("link_r"));
    let mut key_off = vec![0usize; keys.len() + 1];
    for k in &site_key {
        key_off[*k as usize + 1] += 1;
    }
    for k in 0..keys.len() {
        key_off[k + 1] += key_off[k];
    }
    let (mut by_file, mut out_of, mut by_kf) = (HashMap::<i32, Vec<usize>>::new(), HashMap::<usize, Vec<usize>>::new(), HashMap::<_, Vec<usize>>::new());
    for (i, f) in site_file.iter().enumerate() {
        by_file.entry(*f).or_default().push(i);
    }
    for (li, (w, r)) in link_w.iter().zip(&link_r).enumerate() {
        let (w, r) = (*w as usize, *r as usize);
        out_of.entry(w).or_default().push(li);
        by_kf.entry((site_key[w], site_file[w], W)).or_default().push(li);
        by_kf.entry((site_key[r], site_file[r], R)).or_default().push(li);
    }
    Some(Contracts {
        kix: fix_of(&keys),
        fix: fix_of(&files),
        langs: strings(&c["langs"]),
        hows: strings(&c["hows"]),
        site_line: col("site_line"),
        site_lang: col("site_lang"),
        site_how: col("site_how"),
        link_shared: col("link_shared"),
        value: c["value"].clone(),
        owner: c["owner"].clone(),
        link_same: c["link_same"].clone(),
        keys,
        files,
        site_file,
        site_key,
        site_role,
        link_w,
        link_r,
        key_off,
        by_file,
        out_of,
        by_kf,
    })
}

/// 파일 하나의 이음(Index::file_links) — 이름은 많이 쓰는 차례
#[derive(Default)]
pub(crate) struct FileLinks<'a> {
    pub in_total: usize,
    pub out_total: usize,
    pub tests_total: usize,
    pub used_by: Vec<&'a str>,
    pub uses: Vec<&'a str>,
    pub tests: Vec<&'a str>,
    pub maybe_used_by: Vec<&'a str>,
    pub maybe_uses: Vec<&'a str>,
    pub maybe_tests: Vec<&'a str>,
}

/// overview 의 위쪽 목록 — (쓰는 파일 수, 파일 번호) 많은 차례, (확실한 부르는 곳, 부르는 곳, 원) 많은 차례
pub type Tops = (Vec<(usize, usize)>, Vec<(usize, usize, usize)>);

/// 글 여러 개를 '\n' 으로 이어 붙인 한 덩이 — 부분 글을 글마다 `contains` 하지 않고 덩이를 한 번 훑어 찾는다(글마다 따로 담은 String 목록보다
/// 메모리도 적다). 글 안에 '\n' 이 있어도 되지만, 찾는 글(q)에 '\n' 이 있으면 글마다 묻는다.
pub(crate) struct Flat {
    text: String,
    /// i 번째 글의 시작(바이트) — 끝에 덩이 길이를 하나 더 둔다. 글 하나는 text[starts[i]..starts[i + 1] - 1]
    starts: Vec<u32>,
}

impl Flat {
    pub(crate) fn new<S: AsRef<str>>(items: impl IntoIterator<Item = S>) -> Flat {
        let items = items.into_iter();
        let (mut text, mut starts) = (String::new(), Vec::with_capacity(items.size_hint().0 + 1));
        for item in items {
            starts.push(text.len() as u32);
            text.push_str(item.as_ref());
            text.push('\n');
        }
        starts.push(text.len() as u32);
        text.shrink_to_fit();
        starts.shrink_to_fit();
        Flat { text, starts }
    }

    pub(crate) fn len(&self) -> usize {
        self.starts.len() - 1
    }

    pub(crate) fn get(&self, i: usize) -> &str {
        &self.text[self.starts[i] as usize..self.starts[i + 1] as usize - 1]
    }

    /// q 가 든 글의 번호(작은 것부터, 한 글은 한 번)
    pub(crate) fn containing(&self, q: &str) -> Vec<u32> {
        let by_text = || (0..self.len()).filter(|i| self.get(*i).contains(q)).map(|i| i as u32).collect();
        if q.is_empty() || q.contains('\n') {
            return by_text();
        }
        let Ok(re) = regex::bytes::Regex::new(&regex::escape(q)) else { return by_text() };
        let (mut out, mut at) = (Vec::new(), 0);
        while let Some(found) = re.find_at(self.text.as_bytes(), at) {
            let i = self.starts.partition_point(|start| *start as usize <= found.start()) - 1;
            out.push(i as u32);
            // 같은 글의 남은 곳은 건너뛴다
            at = self.starts[i + 1] as usize;
        }
        out
    }

    /// `containing` 과 같은 답을 정규식 없이 — 덩이를 `str::find` 로 한 번 훑는다. 물음마다 부르는 곳(찾기)이 쓰므로 정규식을 새로 만들지 않는다
    pub(crate) fn scanning(&self, q: &str) -> Vec<u32> {
        if q.is_empty() || q.contains('\n') {
            return (0..self.len()).filter(|i| self.get(*i).contains(q)).map(|i| i as u32).collect();
        }
        let (mut out, mut at) = (Vec::new(), 0usize);
        while let Some(found) = self.text[at..].find(q) {
            let i = self.starts.partition_point(|start| *start as usize <= at + found) - 1;
            out.push(i as u32);
            // 같은 글의 남은 곳은 건너뛴다
            at = self.starts[i + 1] as usize;
        }
        out
    }

    /// 이 덩이 어느 글에든 q 가 들어 있는가(한 번 훑되 처음 나온 자리에서 멈춘다)
    fn holds(&self, q: &str) -> bool {
        regex::bytes::Regex::new(&regex::escape(q)).map_or_else(|_| (0..self.len()).any(|i| self.get(i).contains(q)), |re| re.is_match(self.text.as_bytes()))
    }
}

/// q 의 앞머리 가운데 `holds` 가 참인 가장 긴 것의 바이트 수 — 없으면 0. 앞머리는 앞 `from` 글자부터 q 전체까지 한 글자씩 길어진다.
/// 앞머리가 길수록 드물므로 "든다 · 안 든다"를 반으로 갈라 짚는다(앞머리마다 묻지 않고 몇 번만).
fn longest_prefix_held(q: &str, from: usize, holds: impl Fn(&str) -> bool) -> usize {
    // 앞머리가 끝나는 자리(바이트)
    let ends: Vec<usize> = q.char_indices().map(|(i, _)| i).skip(from).chain(std::iter::once(q.len())).collect();
    if !holds(&q[..ends[0]]) {
        return 0;
    }
    // ends[..=held] 는 든다고 알고, ends[held + 1..] 은 아직 모른다
    let (mut held, mut over) = (0, ends.len());
    while held + 1 < over {
        let mid = (held + over) / 2;
        if holds(&q[..ends[mid]]) {
            held = mid;
        } else {
            over = mid;
        }
    }
    ends[held]
}

/// 세 바이트 틀 → 그 틀이 든 이름들의 찾기표. 부분 글 찾기를 덩이 전체를 훑지 않고 드문 틀의 목록에서 시작한다(목록의 이름마다 `contains` 로 확인하므로
/// 틀이 겹쳐 같은 칸에 든 것은 답에 영향이 없다). 글이 같은 이름은 맨 앞 번호 하나만 목록에 들고 나머지는 `same` 으로 따라간다.
/// 너무 흔한 틀(이름의 1/128 넘게 든)은 목록을 두지 않는다 — 그런 틀뿐인 글은 덩이를 훑는다. 뒤에서 만들어 다 되기 전에는 없다.
pub(crate) struct Grams {
    /// 칸(틀을 해시한 것) → posts 의 범위
    offs: Vec<u32>,
    posts: Vec<u32>,
    /// 같은 글을 가진 다음 이름의 번호(없으면 u32::MAX)
    same: Vec<u32>,
    /// 목록이 없는 칸(너무 흔한 틀)
    common: Vec<bool>,
}

impl Grams {
    const CELLS: usize = 1 << 16;

    fn cell(gram: &[u8]) -> usize {
        ((u32::from(gram[0]) << 16 | u32::from(gram[1]) << 8 | u32::from(gram[2])).wrapping_mul(0x9E37_79B1) >> 16) as usize
    }

    /// 이름의 1/128 넘게 든 틀은 목록을 두지 않는다(목록이 길어 거르는 힘이 없고 메모리만 든다)
    const COMMON_SHARE: usize = 128;

    /// 이름이 이보다 적은 색인은 찾기표를 짓지 않는다
    pub(crate) const MIN_NAMES: usize = 32_768;

    pub(crate) fn build(flat: &Flat) -> Grams {
        let n = flat.len();
        let mut same = vec![u32::MAX; n];
        let (mut last, mut firsts): (HashMap<&str, u32>, Vec<u32>) = (HashMap::with_capacity(n), Vec::new());
        for i in 0..n {
            match last.insert(flat.get(i), i as u32) {
                Some(prev) => same[prev as usize] = i as u32,
                None => firsts.push(i as u32),
            }
        }
        drop(last);
        // 한 이름 안에서는 같은 칸을 한 번만 센다
        let cells_of = |i: u32, out: &mut Vec<usize>| {
            out.clear();
            out.extend(flat.get(i as usize).as_bytes().windows(3).map(Grams::cell));
            out.sort_unstable();
            out.dedup();
        };
        let (mut counts, mut cells) = (vec![0u32; Grams::CELLS + 1], Vec::new());
        for &i in &firsts {
            cells_of(i, &mut cells);
            for c in &cells {
                counts[*c] += 1;
            }
        }
        let limit = (firsts.len() / Grams::COMMON_SHARE).max(64) as u32;
        let common: Vec<bool> = counts[..Grams::CELLS].iter().map(|c| *c > limit).collect();
        let mut offs = vec![0u32; Grams::CELLS + 1];
        for c in 0..Grams::CELLS {
            offs[c + 1] = offs[c] + if common[c] { 0 } else { counts[c] };
        }
        let mut at: Vec<u32> = offs[..Grams::CELLS].to_vec();
        let mut posts = vec![0u32; offs[Grams::CELLS] as usize];
        for &i in &firsts {
            cells_of(i, &mut cells);
            for c in cells.iter().filter(|c| !common[**c]) {
                posts[at[*c] as usize] = i;
                at[*c] += 1;
            }
        }
        Grams { offs, posts, same, common }
    }

    /// q(세 바이트 이상)가 든 이름의 번호(작은 것부터, 글이 같은 이름은 모두). 쓸 만한 틀이 하나도 없으면 None
    fn containing(&self, flat: &Flat, q: &str) -> Option<Vec<u32>> {
        let mut rarest: Option<&[u32]> = None;
        for gram in q.as_bytes().windows(3) {
            let cell = Grams::cell(gram);
            if self.common[cell] {
                continue;
            }
            let list = &self.posts[self.offs[cell] as usize..self.offs[cell + 1] as usize];
            if rarest.is_none_or(|r| list.len() < r.len()) {
                rarest = Some(list);
            }
        }
        let mut out = Vec::new();
        for &first in rarest? {
            if flat.get(first as usize).contains(q) {
                let mut at = first;
                while at != u32::MAX {
                    out.push(at);
                    at = self.same[at as usize];
                }
            }
        }
        out.sort_unstable();
        Some(out)
    }

    /// q 가 든 이름이 하나라도 있는가 — 쓸 만한 틀이 없으면 None
    fn holds(&self, flat: &Flat, q: &str) -> Option<bool> {
        let mut rarest: Option<&[u32]> = None;
        for gram in q.as_bytes().windows(3) {
            let cell = Grams::cell(gram);
            if self.common[cell] {
                continue;
            }
            let list = &self.posts[self.offs[cell] as usize..self.offs[cell + 1] as usize];
            if rarest.is_none_or(|r| list.len() < r.len()) {
                rarest = Some(list);
            }
        }
        Some(rarest?.iter().any(|first| flat.get(*first as usize).contains(q)))
    }
}

pub struct Index {
    key: String,
    names: Vec<String>,
    pub files: Vec<String>,
    file: Vec<i32>,
    line: Vec<i32>,
    flag: Vec<i32>,
    /// 마지막 줄 · 담는 곳 · 언어마다 읽은 방식 — 새 방식의 색인에만 있다
    end: Vec<i32>,
    owner: Vec<String>,
    read_by: Value,
    test_file: Vec<i32>,
    pub fix: HashMap<String, usize>,
    sym_ids: Vec<usize>,
    /// 나열 전용 정의(flag 의 LIST_*) — 파일 · 줄 차례. 함수 · 클래스가 아니라서 sym_ids · 부름 표에는 없다(찾기 답만 쓴다)
    listed_ids: Vec<usize>,
    /// 나열 전용 정의의 이름 소문자 글(listed_ids 와 같은 차례) — 적어서 찾기표 없이 훑는다
    llisted: Flat,
    /// 이름(소문자) → listed_ids 자리들(작은 것부터) — 이름이 같은 것을 찾을 때 훑지도 정규식을 만들지도 않는다
    lby: HashMap<String, Vec<u32>>,
    /// 이름의 소문자 글(sym_ids 와 같은 차례) — 뒤에서 정렬하는 실과 나눠 쥔다
    lnames: Arc<Flat>,
    /// 이름(소문자 · 앞 '.' 뗌) 차례로 늘어놓은 lnames 자리 — 뒤에서 만들고(sort_names_behind), 다 되기 전에는 exact_syms 가 훑어 답한다
    by_bare: Arc<std::sync::OnceLock<Vec<u32>>>,
    /// lnames 의 세 바이트 틀 찾기표 — by_bare 와 함께 뒤에서 만든다. 다 되기 전에는 부분 글 찾기가 lnames 를 훑는다
    grams: Arc<std::sync::OnceLock<Grams>>,
    /// by_bare 를 만들기 시작했나 — 색인마다 한 번만
    sorting: std::sync::atomic::AtomicBool,
    /// 같은 이름을 물은 적이 있나 — 있으면 다음 색인은 바꿔 끼우면서 by_bare 를 만든다(Indexes::keep)
    asked: std::sync::atomic::AtomicBool,
    /// overview 의 많이 쓰는 파일 · 많이 불리는 함수 위쪽 목록 — 색인만으로 정해지므로 처음 물을 때 한 번 만든다
    tops: std::sync::OnceLock<Tops>,
    /// 파일 경로의 소문자 글(files 와 같은 차례) — 처음 파일 이름으로 찾을 때 한 번 만든다
    lfiles: std::sync::OnceLock<Flat>,
    file_syms: Table,
    /// 화면 조각 파일(`Icon.vue`)의 원과 부름이 닿은 파일 원 — 파일 하나가 정의 하나다. (견주는 이름, 원), 이름 · 경로 차례
    parts: Vec<(String, usize)>,
    /// 부름이 닿은 이름 가운데 그 파일에 정의 줄이 없는 것(다시 내보낸 것 · 매크로가 만든 것) — (소문자 이름, 원), 이름 · 경로 차례
    strays: Vec<(String, usize)>,
    call_in: Table,
    call_out: Table,
    test_in: Table,
    pub file_in: Table,
    file_out: Table,
    file_test: Table,
    /// 새 띄우기만: 정의 → 어느 정의인지 모르는 부름을 모은 원, 그 원 → 정의들
    loose_of: Table,
    spots_of: Table,
    /// 새 띄우기만: 짐작으로만 이은 파일 쌍(file_in · file_out 과 겹치지 않음) · 후보로만 이은 부름(부르는 것 → 부른 쪽)
    guess_in: Table,
    guess_out: Table,
    call_maybe: Table,
    /// 새 띄우기만: 후보로만 그 파일을 보는 시험 파일(file_test 와 겹치지 않음)
    test_maybe: Table,
    /// 새 띄우기만: 근거 없이 그 파일의 이름만 부르는 시험이 든 파일(시험으로 세지 않는다)
    test_loose: Table,
    /// 새 띄우기만: 그 파일을 다시 내보내기만 하는 파일
    reexport_in: Table,
    contracts: Option<Contracts>,
    impact: Value,
}

impl Index {
    pub fn name(&self, k: usize) -> &str {
        &self.names[k]
    }

    /// 이름 차례 표를 뒤에서 만들기 시작한다(색인마다 한 번). 기호가 16만 개면 정렬에 100ms 안팎이 들어, 물음이 만들며 기다리면 고친 뒤 첫 find 가
    /// 그만큼 늦는다. 부르는 곳은 둘 — 바꿔 끼울 때(keep, 앞 색인을 물은 적이 있으면)와 표 없이 처음 물을 때. 실을 못 띄우면 계속 훑어 답한다
    fn sort_names_behind(&self) {
        if !self.sorting.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let (lnames, order) = (self.lnames.clone(), self.by_bare.clone());
            let _ = std::thread::Builder::new().name("name-order".into()).spawn(move || order.set(name_order(&lnames)));
            // 이름이 적은 저장소는 덩이를 훑어도 수십 µs 라 찾기표를 두지 않는다(표의 고정 몫 수백 KB 가 작은 저장소에는 오히려 크다)
            if self.lnames.len() >= Grams::MIN_NAMES {
                let (lnames, grams) = (self.lnames.clone(), self.grams.clone());
                let _ = std::thread::Builder::new().name("name-grams".into()).spawn(move || grams.set(Grams::build(&lnames)));
            }
        }
    }

    /// q 가 든 이름(소문자 이름 덩이)의 번호 — 작은 것부터. 찾기표(grams)가 있으면 거기서 시작하고, 없거나 틀이 모자라면 덩이를 훑는다
    fn names_containing(&self, q: &str) -> Vec<u32> {
        match self.grams.get().filter(|_| !q.contains('\n')).and_then(|grams| grams.containing(&self.lnames, q)) {
            Some(found) => found,
            None => self.lnames.containing(q),
        }
    }

    /// q 가 든 이름이 있는가 — 찾기표가 있으면 그것으로, 아니면 덩이를 훑어
    fn names_hold(&self, q: &str) -> bool {
        self.grams.get().filter(|_| !q.contains('\n')).and_then(|grams| grams.holds(&self.lnames, q)).unwrap_or_else(|| self.lnames.holds(q))
    }

    pub fn file_name(&self, k: usize) -> &str {
        &self.files[self.file[k] as usize]
    }

    pub fn line_of(&self, k: usize) -> i32 {
        self.line[k]
    }

    /// 정의의 마지막 줄(모르면 0)
    pub fn end_of(&self, k: usize) -> i32 {
        self.end.get(k).copied().unwrap_or(0)
    }

    /// 담는 곳(클래스 · 타입) 이름 — 없으면 ""
    pub fn owner(&self, k: usize) -> &str {
        self.owner.get(k).map_or("", String::as_str)
    }

    /// 언어마다 읽은 방식(build 의 read_by) — 없으면 null
    pub fn read_by(&self) -> &Value {
        &self.read_by
    }

    /// line 을 담는 함수 가운데 가장 좁은 것. 끝 줄을 모르는 색인에서는 없다.
    pub fn holder(&self, file: &str, line: i32) -> Option<usize> {
        let fk = *self.fix.get(file)?;
        self.file_syms.cols[0][self.file_syms.range(fk)]
            .iter()
            .map(|k| *k as usize)
            .filter(|k| self.is_function(*k) && self.line[*k] <= line && line <= self.end_of(*k))
            .min_by_key(|k| (self.end_of(*k) - self.line[*k], -self.line[*k]))
    }

    pub fn is_test(&self, k: usize) -> bool {
        self.flag[k] & TEST != 0
    }

    /// 이름을 찾을 때 앞세울 본체의 이름인가 — 시험도, 베껴 넣은 것 · 지어진 것도 아니다
    pub fn is_main(&self, k: usize) -> bool {
        self.flag[k] & (TEST | SIDE) == 0
    }

    /// 어느 정의인지 모르는 부름을 모은 줄 없는 원인가
    pub(crate) fn is_loose(&self, k: usize) -> bool {
        self.flag[k] & LOOSE != 0
    }

    /// 정의 k 와 파일 · 이름이 같은, 어느 정의인지 모르는 부름을 모은 원
    pub(crate) fn loose_of(&self, k: usize) -> Option<usize> {
        self.loose_of.range(k).next().map(|at| self.loose_of.cols[0][at] as usize)
    }

    /// 그런 원 t 가 가리킬 수 있는 정의들(줄 차례)
    pub(crate) fn spots_of(&self, t: usize) -> Vec<usize> {
        self.spots_of.range(t).map(|at| self.spots_of.cols[0][at] as usize).collect()
    }

    pub fn is_function(&self, k: usize) -> bool {
        self.flag[k] & SYM != 0 && self.flag[k] & CLASS == 0
    }

    pub(crate) fn is_class(&self, k: usize) -> bool {
        self.flag[k] & CLASS != 0
    }

    /// 나열 전용 정의의 종류 이름표(`spec` · `local` · `type` · `module` · `value`) — 함수 · 클래스 · 파일이면 None
    pub(crate) fn listed_kind(&self, k: usize) -> Option<&'static str> {
        let bits = self.flag[k];
        if bits & SYM != 0 {
            return None;
        }
        match bits & LISTED {
            LIST_SPEC => Some("spec"),
            LIST_LOCAL => Some("local"),
            LIST_TYPE | LIST_ALIAS => Some("type"),
            LIST_MODULE => Some("module"),
            LIST_VALUE => Some("value"),
            _ => None,
        }
    }

    /// 값의 이름(변수 · 상수 · enum 원소 · 값 매크로)인가
    pub(crate) fn is_value(&self, k: usize) -> bool {
        self.flag[k] & (SYM | LIST_VALUE) == LIST_VALUE
    }

    /// 변수 · 상수 · 열쇠 · 형 별칭의 이름인가(함수를 담은 것도) — 함수 · 클래스 선언이 아닌 이름이라, 이것만 맞으면 같은 낱말의 파일도 함께 답한다
    pub(crate) fn is_kept_name(&self, k: usize) -> bool {
        self.flag[k] & (LIST_VALUE | LIST_ALIAS | HELD) != 0
    }

    /// 시험 파일인가(파일 번호)
    pub(crate) fn is_test_path(&self, fk: usize) -> bool {
        self.test_file[fk] == 1
    }

    /// 본체의 파일인가 — 시험도, 베껴 넣은 것 · 지어진 것도 아니다
    pub(crate) fn is_main_path(&self, fk: usize) -> bool {
        self.test_file[fk] == 0
    }

    /// 그 파일의 정의(줄 차례)
    pub(crate) fn defs_in(&self, fk: usize) -> impl Iterator<Item = usize> + '_ {
        self.file_syms.cols[0][self.file_syms.range(fk)].iter().map(|k| *k as usize)
    }

    /// 그 줄이 적은 나열 전용 이름(몸 없는 선언 · 값 · 형 …)
    pub(crate) fn listed_at(&self, fk: usize, line: i32) -> &[usize] {
        let spot = (fk as i32, line);
        let of = |k: &usize| (self.file[*k], self.line[*k]);
        let from = self.listed_ids.partition_point(|k| of(k) < spot);
        let n = self.listed_ids[from..].partition_point(|k| of(k) == spot);
        &self.listed_ids[from..from + n]
    }

    /// 부름은 닿는데 정의 줄을 모르는 이름 가운데 low(소문자)와 같은 것
    pub(crate) fn strays_named(&self, low: &str) -> Vec<usize> {
        let from = self.strays.partition_point(|p| p.0.as_str() < low);
        self.strays[from..].iter().take_while(|p| p.0 == low).map(|p| p.1).collect()
    }

    /// 파일이 곧 정의인 것 가운데 이름이 asked 와 같은 것 — 대소문자와 `-` · `_` 는 가리지 않는다
    pub(crate) fn parts_named(&self, asked: &str) -> Vec<usize> {
        let want = part_key(asked);
        let from = self.parts.partition_point(|p| p.0 < want);
        self.parts[from..].iter().take_while(|p| p.0 == want).map(|p| p.1).collect()
    }

    /// 파일이 곧 정의인 것 가운데 이름에 asked 가 든 것
    pub(crate) fn parts_holding(&self, asked: &str) -> Vec<usize> {
        let want = part_key(asked);
        self.parts.iter().filter(|p| !want.is_empty() && p.0.contains(&want)).map(|p| p.1).collect()
    }

    /// 그 파일이 곧 정의이면(화면 조각이거나 부름이 닿은 파일) 그 원
    pub(crate) fn part_of(&self, fk: usize) -> Option<usize> {
        self.parts.iter().map(|p| p.1).find(|k| self.file[*k] as usize == fk)
    }

    /// 함수도 클래스도 나열 전용 이름도 아닌, 파일 자체인 원인가
    pub(crate) fn is_whole_file(&self, k: usize) -> bool {
        self.line[k] == 0 && self.flag[k] & (SYM | LOOSE | LISTED) == 0
    }

    /// 파일 자체인 원의 이름(`Icon.vue` → `Icon`)
    pub(crate) fn part_name(&self, k: usize) -> &str {
        part_name(self.file_name(k))
    }

    /// 그 원을 보는 시험 — (시험 원(없으면 파일 자체), 시험 파일, 줄, 꼴: 0 부름 · 1 짐작 · 2 씀 · 3 이름 · 4 파일)
    pub(crate) fn tests_of(&self, k: usize) -> Vec<(Option<usize>, &str, i32, i32)> {
        let t = &self.test_in;
        t.range(k)
            .map(|at| {
                let node = usize::try_from(t.cols[0][at]).ok().filter(|n| self.flag[*n] & SYM != 0);
                (node, self.files[t.cols[1][at] as usize].as_str(), t.cols[2][at], t.cols[3][at])
            })
            .collect()
    }

    /// 그 파일을 쓰는 파일
    pub(crate) fn users_of(&self, fk: usize) -> impl Iterator<Item = usize> + '_ {
        self.file_in.cols[0][self.file_in.range(fk)].iter().map(|f| *f as usize)
    }

    /// 그 파일이 쓰는 파일
    pub(crate) fn uses_of(&self, fk: usize) -> impl Iterator<Item = usize> + '_ {
        self.file_out.cols[0][self.file_out.range(fk)].iter().map(|f| *f as usize)
    }

    /// 새 띄우기(daemon)의 색인인가 — 확실한 것과 짐작을 갈라 둔다
    pub(crate) fn served(&self) -> bool {
        !self.guess_in.off.is_empty()
    }

    /// 그 파일을 쓰는 것으로 짐작만 되는 파일
    pub(crate) fn maybe_users_of(&self, fk: usize) -> impl Iterator<Item = usize> + '_ {
        self.guess_in.cols[0][self.guess_in.range(fk)].iter().map(|f| *f as usize)
    }

    /// 그 파일이 쓰는 것으로 짐작만 되는 파일
    pub(crate) fn maybe_uses_of(&self, fk: usize) -> impl Iterator<Item = usize> + '_ {
        self.guess_out.cols[0][self.guess_out.range(fk)].iter().map(|f| *f as usize)
    }

    /// caller 가 k 를 부른다는 근거가 후보(2~3 곳 가운데 하나)뿐인가
    pub(crate) fn only_maybe(&self, k: usize, caller: usize) -> bool {
        self.call_maybe.cols[0][self.call_maybe.range(k)].contains(&(caller as i32))
    }

    /// user 가 used 를 다시 내보내기만 하는가(경로)
    pub(crate) fn only_reexports(&self, user: &str, used: &str) -> bool {
        let (Some(&user), Some(&used)) = (self.fix.get(user), self.fix.get(used)) else { return false };
        self.reexport_in.cols[0][self.reexport_in.range(used)].contains(&(user as i32))
    }

    /// 후보로 부르는 것만으로 그 파일을 볼 수도 있는 시험 파일(새 띄우기만)
    pub(crate) fn maybe_file_tests(&self, fk: usize) -> impl Iterator<Item = &str> + '_ {
        self.test_maybe.cols[0][self.test_maybe.range(fk)].iter().map(|f| self.files[*f as usize].as_str())
    }

    /// 시험으로 올리기엔 근거가 모자란 파일(새 띄우기만)
    pub(crate) fn loose_file_tests(&self, fk: usize) -> impl Iterator<Item = &str> + '_ {
        self.test_loose.cols[0][self.test_loose.range(fk)].iter().map(|f| self.files[*f as usize].as_str())
    }

    /// 그 파일을 보는 시험 파일
    pub(crate) fn file_tests(&self, fk: usize) -> impl Iterator<Item = &str> + '_ {
        self.file_test.cols[0][self.file_test.range(fk)].iter().map(|f| self.files[*f as usize].as_str())
    }

    /// 파일 경로의 소문자 글 — files 와 같은 차례(파일 이름 찾기가 파일마다 소문자 글을 새로 짓지 않게)
    pub(crate) fn lower_files(&self) -> &Flat {
        self.lfiles.get_or_init(|| Flat::new(self.files.iter().map(|f| f.to_lowercase())))
    }

    /// overview 의 위쪽 목록 — 없으면 build 로 한 번 만든다
    pub(crate) fn tops(&self, build: impl FnOnce() -> Tops) -> &Tops {
        self.tops.get_or_init(build)
    }

    /// 파일 하나의 이음 — file 도구가 쓰는 것만(file_view 와 같은 차례 · 같은 거름): 파일을 쓰는 곳(시험 파일 빼고) · 쓰는 파일 ·
    /// 보는 시험은 많이 쓰는 차례로 n 개까지와 전체 수, 짐작으로만 이은 것은 새 띄우기에서만.
    pub(crate) fn file_links(&self, fk: usize, n: usize) -> FileLinks<'_> {
        let rows = |t: &Table| -> Vec<[i32; 4]> { t.range(fk).map(|at| std::array::from_fn(|c| t.cols.get(c).map_or(0, |col| col[at]))).collect() };
        let weight = |r: &[i32; 4]| (-(r[1] + r[2] + r[3]), self.files[r[0] as usize].as_str());
        let mut inn: Vec<[i32; 4]> = rows(&self.file_in).into_iter().filter(|r| !self.is_test_path(r[0] as usize)).collect();
        inn.sort_by(|a, b| weight(a).cmp(&weight(b)));
        let mut outs = rows(&self.file_out);
        outs.sort_by(|a, b| weight(a).cmp(&weight(b)));
        let mut tests = rows(&self.file_test);
        tests.sort_by(|a, b| (-a[1], self.files[a[0] as usize].as_str()).cmp(&(-b[1], self.files[b[0] as usize].as_str())));
        let names = |rows: &[[i32; 4]]| rows.iter().take(n).map(|r| self.files[r[0] as usize].as_str()).collect::<Vec<&str>>();
        let mut links = FileLinks { in_total: inn.len(), out_total: outs.len(), tests_total: tests.len(), used_by: names(&inn), uses: names(&outs), tests: names(&tests), ..FileLinks::default() };
        if self.served() {
            links.maybe_used_by = self.maybe_users_of(fk).filter(|f| !self.is_test_path(*f)).map(|f| self.files[f].as_str()).collect();
            links.maybe_uses = self.maybe_uses_of(fk).map(|f| self.files[f].as_str()).collect();
            links.maybe_tests = self.maybe_file_tests(fk).collect();
        }
        links
    }

    /// 부르는 곳(up) 또는 부르는 것 — (이웃, 줄, 꼴: 0 부름 · 1 이름으로 이음 · 2 씀).
    pub fn edges(&self, k: usize, up: bool) -> Vec<(usize, i32, i32)> {
        let t = if up { &self.call_in } else { &self.call_out };
        t.range(k).map(|at| (t.cols[0][at] as usize, t.cols[1][at], t.cols[2][at])).collect()
    }
}

/// 파일 하나가 화면 조각 하나인 언어의 파일인가
pub(crate) fn is_component(path: &str) -> bool {
    [".vue", ".svelte", ".astro"].iter().any(|ext| path.ends_with(ext))
}

/// 파일이 곧 정의인 것의 이름 — 확장자를 뗀 파일 이름, `index.vue` 는 그 폴더의 이름
fn part_name(path: &str) -> &str {
    let (dir, file) = path.rsplit_once('/').unwrap_or(("", path));
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    match stem {
        "" => file,
        "index" if !dir.is_empty() => dir.rsplit('/').next().unwrap_or(dir),
        _ => stem,
    }
}

/// 그 이름을 견주는 꼴 — 파일 `showcase-card.astro` 를 쓰는 쪽은 `ShowcaseCard` 로 부른다
fn part_key(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, '-' | '_')).flat_map(char::to_lowercase).collect()
}

fn prepare(data: &Value, key: String) -> Index {
    let (names, files) = (strings(&data["names"]), strings(&data["files"]));
    let (file, line, flag) = (ints(&data["file"]), ints(&data["line"]), ints(&data["flag"]));
    let sym_ids: Vec<usize> = (0..flag.len()).filter(|k| flag[*k] & SYM != 0).collect();
    let mut order = sym_ids.clone();
    order.sort_by_key(|k| (file[*k], line[*k], *k));
    let mut off = vec![0i32; files.len() + 1];
    for k in &order {
        off[file[*k] as usize + 1] += 1;
    }
    for k in 0..files.len() {
        off[k + 1] += off[k];
    }
    let mut listed_ids: Vec<usize> = (0..flag.len()).filter(|k| flag[*k] & LISTED != 0 && flag[*k] & SYM == 0).collect();
    listed_ids.sort_by_key(|k| (file[*k], line[*k], *k));
    let mut lby: HashMap<String, Vec<u32>> = HashMap::new();
    for (at, k) in listed_ids.iter().enumerate() {
        lby.entry(names[*k].to_lowercase()).or_default().push(at as u32);
    }
    let (call_in, test_in, spots_of) = (table(&data["call_in"]), table(&data["test_in"]), table(&data["spots_of"]));
    let path_of = |k: usize| &files[file[k] as usize];
    let mut strays: Vec<(String, usize)> = (0..flag.len())
        .filter(|k| flag[*k] & LOOSE != 0 && call_in.degree(*k) + test_in.degree(*k) > 0 && spots_of.degree(*k) == 0)
        .map(|k| (names[k].trim_start_matches('.').to_lowercase(), k))
        .collect();
    strays.sort_by(|a, b| (&a.0, path_of(a.1)).cmp(&(&b.0, path_of(b.1))));
    let mut parts: Vec<(String, usize)> = (0..flag.len())
        .filter(|k| line[*k] == 0 && flag[*k] & (SYM | LOOSE | LISTED) == 0 && (call_in.degree(*k) > 0 || is_component(path_of(*k))) && path_of(*k).ends_with(&names[*k]))
        .map(|k| (part_key(part_name(path_of(k))), k))
        .collect();
    parts.sort_by(|a, b| (&a.0, path_of(a.1)).cmp(&(&b.0, path_of(b.1))));
    Index {
        key,
        parts,
        strays,
        llisted: Flat::new(listed_ids.iter().map(|k| names[*k].to_lowercase())),
        lby,
        listed_ids,
        lnames: Arc::new(Flat::new(sym_ids.iter().map(|k| names[*k].to_lowercase()))),
        by_bare: Arc::default(),
        grams: Arc::default(),
        sorting: Default::default(),
        asked: Default::default(),
        tops: std::sync::OnceLock::new(),
        lfiles: std::sync::OnceLock::new(),
        file_syms: Table { off, cols: vec![order.iter().map(|k| *k as i32).collect()] },
        fix: fix_of(&files),
        test_file: ints(&data["test_file"]),
        call_in,
        call_out: table(&data["call_out"]),
        test_in,
        file_in: table(&data["file_in"]),
        file_out: table(&data["file_out"]),
        file_test: table(&data["file_test"]),
        loose_of: table(&data["loose_of"]),
        spots_of,
        guess_in: table(&data["guess_in"]),
        guess_out: table(&data["guess_out"]),
        call_maybe: table(&data["call_maybe"]),
        test_maybe: table(&data["test_maybe"]),
        test_loose: table(&data["test_loose"]),
        reexport_in: table(&data["reexport_in"]),
        end: ints(&data["end"]),
        owner: strings(&data["owner"]),
        read_by: data["read_by"].clone(),
        contracts: contracts(&data["contracts"]),
        impact: data["impact"].clone(),
        names,
        files,
        file,
        line,
        flag,
        sym_ids,
    }
}

/// 저장소마다 색인 — 그래프(graph.json) · 규칙이 그대로면 기억한 것, 캐시 파일(code-map-index.rs.json)이 맞으면 그것,
/// 아니면 이 프로세스에서 다시 만들어 캐시에 쓴다.
pub struct Indexes {
    graphs: PathBuf,
    /// 저장소 → (규칙, 규칙 해시 conf_hash) — 해시는 물음마다 규칙을 글로 풀어 다시 세지 않게 규칙을 올릴 때 센다
    rules: RwLock<HashMap<String, (Arc<Value>, u64)>>,
    memo: Mutex<HashMap<String, Arc<Index>>>,
    building: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    /// 색인을 새로 짓고 나면 놓인 힙을 운영체제에 돌려준다
    trim: bool,
}

/// 규칙 글과 실행 파일 도장을 해시한 것 — 색인 열쇠에서 그래프 파일 도장 말고 나머지. 규칙이 그대로인 동안 같으므로 규칙을 올릴 때 한 번만 센다.
pub fn conf_hash(conf: &Value) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // Option 째 해시한다 — 디스크에 있는 색인 캐시의 열쇠와 바이트가 같아야 다시 만들지 않는다
    Some(conf.to_string()).hash(&mut h);
    // 판이 바뀌면 옛 색인도 다시 만든다
    crate::mapbuild::program_stamp().to_string().hash(&mut h);
    h.finish()
}

/// 색인 열쇠 — 색인 판 · 그래프 파일 도장(수정 시각 ns · 크기) · 규칙 글. 디스크의 색인 캐시 열쇠와 바이트가 같아야 다시 만들지 않는다.
pub fn key_of(conf: &Value, meta: &std::fs::Metadata) -> String {
    key_with(conf_hash(conf), meta)
}

/// key_of 를, 센 규칙 해시(conf_hash)로
fn key_with(conf_hash: u64, meta: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!("{}:{}:{}:{:x}", crate::xref::INDEX_VERSION, meta.mtime() as i128 * 1_000_000_000 + meta.mtime_nsec() as i128, meta.size(), conf_hash)
}

impl Index {
    /// 미리 만든 색인 자료(열쇠 칸은 비어 있다)로 색인을 만든다. 열쇠는 set_key 로 채운다.
    pub fn ahead(data: &Value) -> Index {
        prepare(data, String::new())
    }

    pub fn set_key(&mut self, key: String) {
        self.key = key;
    }

    #[cfg(test)]
    pub fn key(&self) -> &str {
        &self.key
    }
}

impl Indexes {
    /// 지금 목록(repos)에 있고 layers 에 규칙이 있는 저장소를 찾는다. 그 뒤의 더하기 · 바꾸기는 put_rules · forget.
    pub fn new(graphs: PathBuf, layers: Value) -> Indexes {
        let indexes = Indexes { graphs, rules: RwLock::default(), memo: Mutex::default(), building: Mutex::default(), trim: false };
        for (repo, conf) in crate::maps::repos().iter().filter_map(|r| layers.get(r).map(|conf| (r, conf))) {
            indexes.put_rules(repo, conf.clone());
        }
        indexes
    }

    fn rule(&self, repo: &str) -> Option<Arc<Value>> {
        self.rules.read().unwrap_or_else(|e| e.into_inner()).get(repo).map(|r| r.0.clone())
    }

    /// 저장소 규칙을 넣거나 바꾼다. 달라졌으면 기억해 둔 색인을 버리고 true.
    pub fn put_rules(&self, repo: &str, conf: Value) -> bool {
        {
            // 색인 열쇠처럼 규칙 '글' 로 견준다(Value 의 == 는 객체 안 차례를 안 본다)
            let text = conf.to_string();
            let mut rules = self.rules.write().unwrap_or_else(|e| e.into_inner());
            if rules.get(repo).is_some_and(|r| r.0.to_string() == text) {
                return false;
            }
            let hash = conf_hash(&conf);
            rules.insert(repo.to_string(), (Arc::new(conf), hash));
        }
        self.memo.lock().unwrap_or_else(|e| e.into_inner()).remove(repo);
        true
    }

    /// 저장소를 잊는다 — 규칙 · 기억한 색인 · 짓기 자물쇠.
    pub fn forget(&self, repo: &str) {
        self.rules.write().unwrap_or_else(|e| e.into_inner()).remove(repo);
        self.memo.lock().unwrap_or_else(|e| e.into_inner()).remove(repo);
        self.building.lock().unwrap_or_else(|e| e.into_inner()).remove(repo);
    }

    /// 그 저장소의 짓기 자물쇠를 쥐고 f 를 돌린다. 재진입은 안 된다 — 안에서 같은 저장소의 get 을 부르면 멈춘다.
    pub fn with_build_lock<T>(&self, repo: &str, f: impl FnOnce() -> T) -> T {
        let lock = self.building.lock().unwrap_or_else(|e| e.into_inner()).entry(repo.to_string()).or_default().clone();
        let _guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        f()
    }

    /// 색인 열쇠 — 색인 판 · 그래프 파일 도장 · 그 저장소 규칙.
    fn key(&self, repo: &str, conf_hash: u64) -> Option<String> {
        let meta = std::fs::metadata(self.graphs.join(repo).join("graph-out").join("graph.json")).ok()?;
        Some(key_with(conf_hash, &meta))
    }

    /// 지금 올라간 규칙 — 없으면 None.
    pub fn rule_now(&self, repo: &str) -> Option<Arc<Value>> {
        self.rule(repo)
    }

    /// 미리 만든 색인(graph.json 을 쓰는 동안 메모리의 그래프로 만든 것)을 기억에 올린다. 열쇠(index.key)는 그 graph.json 의 도장으로 채워져 있다 —
    /// get 이 지금 파일의 열쇠와 견주므로 그 사이 그래프나 규칙이 바뀌었으면 쓰이지 않는다.
    /// 돌려주는 것 = 밀려난 앞 색인(Maps::put_ahead 와 같은 까닭으로 부른 쪽이 이름을 바꾼 뒤에 버린다)
    pub fn put_ahead(&self, repo: &str, index: Index) -> Option<Arc<Index>> {
        self.keep(repo, &Arc::new(index))
    }

    /// 색인을 기억에 올린다. 밀려난 색인에 같은 이름을 물은 적이 있으면 새 색인의 이름 차례 표를 바로 뒤에서 만든다 — 묻고 고치고 또 묻는 동안에는
    /// 고친 뒤 물음이 표를 기다리지도 훑지도 않는다. 아무도 안 묻는 저장소는 고침마다 만들지 않는다
    fn keep(&self, repo: &str, index: &Arc<Index>) -> Option<Arc<Index>> {
        let old = self.memo.lock().unwrap_or_else(|e| e.into_inner()).insert(repo.to_string(), index.clone());
        if old.as_ref().is_some_and(|old| old.asked.load(std::sync::atomic::Ordering::Relaxed)) {
            index.sort_names_behind();
        }
        old
    }

    /// 캐시 파일(code-map-index.rs.json)의 자리
    pub fn cache_file(&self, repo: &str) -> PathBuf {
        self.graphs.join(repo).join("code-map-index.rs.json")
    }

    /// 메모리에 있는 색인(그 뒤 graph.json 이 바뀌었어도) — 없으면 None. 만들지 않는다
    pub fn peek(&self, repo: &str) -> Option<Arc<Index>> {
        self.memo.lock().unwrap_or_else(|e| e.into_inner()).get(repo).cloned()
    }

    pub fn get(&self, repo: &str) -> Option<Arc<Index>> {
        let (conf, hash) = self.rules.read().unwrap_or_else(|e| e.into_inner()).get(repo).cloned()?;
        let key = self.key(repo, hash)?;
        let remembered = |key: &str| self.memo.lock().unwrap_or_else(|e| e.into_inner()).get(repo).filter(|m| m.key == key).cloned();
        if let Some(found) = remembered(&key) {
            return Some(found);
        }
        // 한 저장소를 만드는 동안 다른 저장소 찾기는 기다리지 않게 — 저장소마다 자물쇠
        let built = std::cell::Cell::new(false);
        let found = self.with_build_lock(repo, || {
            // 자물쇠를 기다리는 사이 graph.json 이 바뀌어 미리 만든 색인이 올라왔을 수 있다 — 기다리기 전에 읽은 열쇠로 견주면 새 색인을 못 알아보고
            // 이미 있는 색인을 다시 만든다. 자물쇠 안에서 열쇠를 새로 읽는다(Maps::get 과 같다).
            let key = self.key(repo, hash)?;
            if let Some(found) = remembered(&key) {
                crate::build::lap("get:late");
                return Some(found);
            }
            let cache = self.graphs.join(repo).join("code-map-index.rs.json");
            let cached: Option<Value> = std::fs::read(&cache).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).filter(|d: &Value| d["key"] == key.as_str());
            let data = match cached {
                Some(data) => data,
                None => {
                    let clock = std::time::Instant::now();
                    built.set(true);
                    let data = match crate::xref::build_index(&self.graphs, repo, &conf, &key) {
                        Ok(data) => data,
                        Err(why) => {
                            eprintln!("{}", trf("code-lanesd: {} 색인 만들기 실패: {}", &[&repo, &i18n::show(&why)]));
                            return None;
                        }
                    };
                    if let Err(why) = crate::maps::write_atomic(&cache, &data) {
                        eprintln!("{}", trf("code-lanesd: {} 쓰기 실패: {}", &[&cache.display(), &why]));
                    }
                    eprintln!("{}", trf("code-lanesd: {} 색인 다시 만듦 {}초", &[&repo, &format_args!("{:.1}", clock.elapsed().as_secs_f64())]));
                    data
                }
            };
            let index = Arc::new(prepare(&data, key.clone()));
            self.keep(repo, &index);
            Some(index)
        });
        // 짓기 자물쇠를 놓은 뒤에 돌려준다 — 돌려주는 동안 같은 저장소의 다른 물음이 기다리지 않게
        if self.trim && built.get() {
            crate::build::trim_heap();
        }
        found
    }
}

/// lnames 자리를 이름(앞 '.' 뗌) 차례로 — 같은 이름은 자리 차례(안정)
fn name_order(lnames: &Flat) -> Vec<u32> {
    let name = |i: &u32| lnames.get(*i as usize).trim_start_matches('.');
    let mut all: Vec<u32> = (0..lnames.len() as u32).collect();
    all.sort_by(|a, b| name(a).cmp(name(b)));
    all
}

/// <캐시 폴더>/<저장소>/branches.json — 아직 합치지 않은 원격 가지가 바꾼 파일.
pub struct Branches {
    pub data: Value,
    by_file: HashMap<String, Vec<usize>>,
}

fn brief(b: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("name".into(), b["name"].clone());
    out.insert("days".into(), b["days"].clone());
    out.insert("stale".into(), json!(truthy(&b["stale"])));
    out.insert("ahead".into(), b["ahead"].clone());
    out
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

impl Branches {
    /// graph-out 은 진짜 자리로의 고리라, 맞추기가 쓰는 파일은 고리가 가리키는 쪽 폴더에 있다(real_repo_dir).
    pub fn load(graphs: &Path, repo: &str) -> Option<Branches> {
        let out = graphs.join(repo).join("graph-out");
        let dir = out.canonicalize().unwrap_or(out);
        let data: Value = serde_json::from_slice(&std::fs::read(dir.parent()?.join("branches.json")).ok()?).ok()?;
        let mut by_file: HashMap<String, Vec<usize>> = HashMap::new();
        for (k, b) in items(&data["branches"]).iter().enumerate() {
            for f in items(&b["files"]) {
                by_file.entry(f.as_str().unwrap_or("").to_string()).or_default().push(k);
            }
        }
        Some(Branches { data, by_file })
    }

    fn of_file(&self, rel: &str) -> Vec<Value> {
        self.by_file.get(rel).into_iter().flatten().map(|k| Value::Object(brief(&self.data["branches"][*k]))).collect()
    }
}

/// 시험 파일을 고른 까닭. 글은 내는 쪽이 말에 맞춰 그린다.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Why {
    /// 고친 시험 파일
    Edited,
    /// 그 파일을 바로 보는 시험
    Sees(String),
    /// 후보 부름만으로 그 파일을 볼 수도 있는 시험
    MaybeSees(String),
    /// 부르는 파일의 시험
    CallerTest(String),
    /// 부르는 듯한 파일(짐작)의 시험
    MaybeCallerTest(String),
    /// 이름이 같은 시험 파일(Go x.go ↔ x_test.go — 부름은 읽지 않았다)
    SameName(String),
    /// 자료 계약의 칸을 읽는 파일의 시험
    Contract { key: String, reader: String },
}

impl Why {
    pub fn ko(&self) -> String {
        match self {
            Why::Edited => kof("고친 시험 파일", &[]),
            Why::Sees(file) => kof("봄 → {}", &[file]),
            Why::MaybeSees(file) => kof("볼 수도 있음 → {}", &[file]),
            Why::CallerTest(file) => kof("부르는 파일 {} 의 시험", &[file]),
            Why::MaybeCallerTest(file) => kof("부르는 듯한 파일 {} 의 시험", &[file]),
            Why::SameName(file) => kof("{} 와 이름이 같은 시험(그 안의 부름은 읽지 않음)", &[file]),
            Why::Contract { key, reader } => kof("자료 칸 {} 을 읽는 {} 의 시험", &[key, reader]),
        }
    }

    /// AI 가 읽는 글 — 우리가 지은 낱말은 영어 · ASCII(경로 · 칸 이름은 저장소 것 그대로)
    pub fn en(&self) -> String {
        match self {
            Why::Edited => "edited test file".into(),
            Why::Sees(file) => format!("covers {file}"),
            Why::MaybeSees(file) => format!("may cover {file} ?"),
            Why::CallerTest(file) => format!("test of caller {file}"),
            Why::MaybeCallerTest(file) => format!("test of possible caller {file}"),
            Why::SameName(file) => format!("same name as {file} (calls inside _test.go are not read)"),
            Why::Contract { key, reader } => format!("test of {reader}, which reads field {key}"),
        }
    }
}

/// 길의 한 걸음 — 그 원에 어떻게 닿았나.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// 부름 — 부른 쪽 파일의 줄, 꼴(0 부름 · 1 이름으로 이음)
    Call { line: i32, how: i32 },
    /// HTTP 길 — 부르는 곳의 줄
    Http { line: i32 },
}

/// 고친 파일들의 영향 — 말이 없는 자료. /api/impact(impact_view)와 MCP 답이 함께 쓴다.
pub struct Impact {
    /// (경로, 지도에 있나)
    pub files: Vec<(String, bool)>,
    /// 고친 파일을 쓰는 파일과, 그것을 쓰는 파일 — (파일, 그것이 쓰는 파일). 시험 파일 · 고친 파일은 뺀다
    pub level1: Vec<(String, String)>,
    pub level2: Vec<(String, String)>,
    /// 짐작으로만 닿는 것(새 띄우기만) — 위와 같은 꼴, 겹치지 않는다
    pub level1_maybe: Vec<(String, String)>,
    pub level2_maybe: Vec<(String, String)>,
    /// 돌릴 시험 → 까닭(넷까지). 넓으면 고친 파일을 바로 보는 것만
    pub tests: IndexMap<String, Vec<Why>>,
    /// 넓음 거르기 전의 시험 수
    pub tests_total: usize,
    /// 부르거나 읽는 파일 수
    pub reach: usize,
    pub wide_reach: bool,
    pub wide_tests: bool,
    /// 자료 계약 줄 — with_contracts 일 때만
    pub contracts: Vec<Value>,
}

/// from 에서 앞으로 깊이 먼저 — 다음 원 차례(파일, 줄)대로라 같은 그래프면 같은 답. n 개에서 멈춘다
fn walk(at: usize, to: usize, on: &HashMap<usize, Vec<(usize, Step)>>, n: usize, chain: &mut Vec<(usize, Step)>, out: &mut Vec<Vec<(usize, Step)>>) {
    if at == to {
        out.push(chain.clone());
        return;
    }
    for &(next, step) in on.get(&at).into_iter().flatten() {
        if out.len() >= n {
            return;
        }
        chain.push((next, step));
        walk(next, to, on, n, chain, out);
        chain.pop();
    }
}

impl Index {
    /// from 에서 to 까지 가장 짧은 부름 길 n 개까지 — 길마다 (닿은 원, 어떻게) 차례. from == to 면 빈 길 하나.
    /// 확실한 부름만으로 먼저 찾고, 없을 때만 짐작 선과 extra(부르는 함수, 처리 함수, 줄 — HTTP 이음)도 넣는다. 값 씀은 안 따라간다.
    pub fn path(&self, from: usize, to: usize, max_depth: usize, n: usize, extra: &[(usize, usize, i32)]) -> Vec<Vec<(usize, Step)>> {
        if n == 0 {
            return Vec::new();
        }
        if from == to {
            return vec![Vec::new()];
        }
        let sure = self.shortest(from, to, max_depth, n, 0, &[]);
        if sure.is_empty() {
            self.shortest(from, to, max_depth, n, 1, extra)
        } else {
            sure
        }
    }

    /// worst = 따라갈 꼴의 윗선
    fn shortest(&self, from: usize, to: usize, max_depth: usize, n: usize, worst: i32, extra: &[(usize, usize, i32)]) -> Vec<Vec<(usize, Step)>> {
        let mut more: HashMap<usize, Vec<(usize, i32)>> = HashMap::new();
        for &(a, b, line) in extra {
            more.entry(a).or_default().push((b, line));
        }
        // 너비 먼저 — back = 원 → 가장 짧은 길에서 그 앞 원들
        let mut depth: HashMap<usize, usize> = HashMap::from([(from, 0)]);
        let mut back: HashMap<usize, Vec<(usize, Step)>> = HashMap::new();
        let mut front = vec![from];
        for d in 1..=max_depth {
            let mut found = Vec::new();
            for &k in &front {
                let calls = self.call_out.range(k).map(|at| (self.call_out.cols[0][at] as usize, self.call_out.cols[1][at], self.call_out.cols[2][at]));
                let calls = calls.filter(|c| c.2 <= worst).map(|(next, line, how)| (next, Step::Call { line, how }));
                for (next, step) in calls.chain(more.get(&k).into_iter().flatten().map(|&(next, line)| (next, Step::Http { line }))) {
                    if *depth.entry(next).or_insert_with(|| {
                        found.push(next);
                        d
                    }) == d
                    {
                        let prev = back.entry(next).or_default();
                        if !prev.iter().any(|p| p.0 == k) {
                            prev.push((k, step));
                        }
                    }
                }
            }
            if depth.contains_key(&to) || found.is_empty() {
                break;
            }
            front = found;
        }
        // to 에서 거꾸로 — 가장 짧은 길에 든 걸음만 앞 원 → 다음 원으로
        let mut on: HashMap<usize, Vec<(usize, Step)>> = HashMap::new();
        let (mut todo, mut done) = (vec![to], HashSet::from([to]));
        while let Some(k) = todo.pop() {
            for &(prev, step) in back.get(&k).into_iter().flatten() {
                on.entry(prev).or_default().push((k, step));
                if done.insert(prev) {
                    todo.push(prev);
                }
            }
        }
        for next in on.values_mut() {
            next.sort_by(|a, b| (self.file_name(a.0), self.line[a.0], a.0).cmp(&(self.file_name(b.0), self.line[b.0], b.0)));
        }
        let mut out = Vec::new();
        walk(from, to, &on, n, &mut Vec::new(), &mut out);
        out
    }

    /// n = 자료 계약 줄에 적는 읽는 파일 수. with_contracts 가 아니면 자료 계약을 시험 고르기에도 reach 에도 안 센다.
    pub fn impact_rows(&self, paths: &[String], n: usize, with_contracts: bool) -> Impact {
        let idx = self;
        let rules = &idx.impact;
        let limit = |name: &str, default: usize| rules[name].as_u64().filter(|v| *v != 0).map_or(default, |v| v as usize);
        let c = idx.contracts.as_ref().filter(|_| with_contracts);
        let mut tests: IndexMap<String, Vec<Why>> = IndexMap::new();
        let (mut near, mut reach, mut contract_rows) = (HashSet::new(), HashSet::new(), Vec::new());
        fn add(tests: &mut IndexMap<String, Vec<Why>>, t: &str, why: Why) {
            let whys = tests.entry(t.to_string()).or_default();
            if !whys.contains(&why) && whys.len() < 4 {
                whys.push(why);
            }
        }
        let file_tests = |fk: usize| idx.file_test.cols[0][idx.file_test.range(fk)].iter().map(|f| idx.files[*f as usize].as_str());
        let users = |fk: usize| idx.file_in.cols[0][idx.file_in.range(fk)].iter().map(|f| *f as usize);
        let (mut files, mut edited) = (Vec::new(), Vec::new());
        for rel in paths {
            let fk = idx.fix.get(rel).copied();
            files.push((rel.clone(), fk.is_some()));
            let Some(fk) = fk else { continue };
            edited.push(fk);
            if idx.is_test_path(fk) {
                add(&mut tests, rel, Why::Edited);
                near.insert(rel.as_str());
            }
            for t in file_tests(fk) {
                add(&mut tests, t, Why::Sees(rel.clone()));
                near.insert(t);
            }
            // Go 를 타입 아는 읽개가 읽으면 _test.go 의 부름은 선이 없다 — 이름이 같은 시험 파일은 넣는다
            let go = idx.served() && matches!(idx.read_by["go"].as_str(), Some("exact" | "mixed"));
            let sibling = rel.strip_suffix(".go").filter(|stem| go && !stem.ends_with("_test")).and_then(|stem| idx.fix.get_key_value(&format!("{stem}_test.go")));
            if let Some((t, _)) = sibling {
                add(&mut tests, t, Why::SameName(rel.clone()));
                near.insert(t.as_str());
            }
            for (other, sure) in users(fk).map(|f| (f, true)).chain(idx.maybe_users_of(fk).map(|f| (f, false))) {
                // 고친 것이 시험 도우미이면 그것을 쓰는 다른 도우미를 거쳐 보는 시험까지
                if !idx.is_test_path(other) || idx.is_test_path(fk) {
                    if !idx.is_test_path(other) {
                        reach.insert(other);
                    }
                    for t in file_tests(other) {
                        let file = idx.files[other].clone();
                        add(&mut tests, t, if sure { Why::CallerTest(file) } else { Why::MaybeCallerTest(file) });
                    }
                }
            }
            for t in idx.maybe_file_tests(fk) {
                add(&mut tests, t, Why::MaybeSees(rel.clone()));
                near.insert(t);
            }
            let Some((c, cf)) = c.and_then(|c| c.fix.get(rel).map(|cf| (c, *cf as i32))) else { continue };
            let keys: BTreeSet<i32> = c.by_file.get(&cf).into_iter().flatten().filter(|i| c.site_role[**i] == W).map(|i| c.site_key[*i]).collect();
            for key in keys {
                let lis = c.by_kf.get(&(key, cf, W)).map_or(&[][..], Vec::as_slice);
                let readers: BTreeSet<&String> = lis.iter().map(|li| &c.files[c.site_file[c.link_r[*li] as usize] as usize]).collect();
                if readers.is_empty() {
                    continue;
                }
                let name = &c.keys[key as usize];
                contract_rows.push(json!({"key": name, "from": rel, "readers_total": readers.len(), "readers": readers.iter().take(n).collect::<Vec<_>>()}));
                if readers.len() <= limit("contract_readers", 8) {
                    for reader in readers {
                        let Some(rk) = idx.fix.get(reader) else { continue };
                        reach.insert(*rk);
                        for t in file_tests(*rk) {
                            add(&mut tests, t, Why::Contract { key: name.clone(), reader: reader.clone() });
                        }
                    }
                }
            }
        }
        let (wide_reach, wide_tests) = (reach.len() > limit("wide_files", 40), tests.len() > limit("wide_tests", 25));
        let tests_total = tests.len();
        if wide_reach || wide_tests {
            // 넓음 — 고친 파일을 바로 보는 시험만, 까닭도 그것만
            tests = tests
                .into_iter()
                .filter(|(t, _)| near.contains(t.as_str()))
                .map(|(t, w)| (t, w.into_iter().filter(|x| matches!(x, Why::Edited | Why::Sees(_) | Why::MaybeSees(_) | Why::SameName(_))).collect()))
                .collect();
        }
        // 쓰는 파일 두 단계 — 한 파일은 처음 닿은 단계에 한 번만
        let mut seen: HashSet<usize> = edited.iter().copied().collect();
        let mut step = |of: &[usize], maybe: bool| {
            let (mut next, mut rows) = (Vec::new(), Vec::new());
            for &used in of {
                let found: Vec<usize> = if maybe { idx.maybe_users_of(used).collect() } else { users(used).collect() };
                for user in found {
                    if !idx.is_test_path(user) && seen.insert(user) {
                        next.push(user);
                        rows.push((idx.files[user].clone(), idx.files[used].clone()));
                    }
                }
            }
            (next, rows)
        };
        // 확실한 것 먼저 자리를 잡는다. 짐작 단계를 거쳐 닿는 것은 끝까지 짐작이다
        let (first, level1) = step(&edited, false);
        let (first_maybe, level1_maybe) = step(&edited, true);
        let (_, level2) = step(&first, false);
        // 두 번째 단계의 짐작은 "확실 뒤 짐작" 과 "짐작 뒤 확실" 까지만 — 짐작의 짐작은 싣지 않는다
        let (_, mut level2_maybe) = step(&first_maybe, false);
        level2_maybe.extend(step(&first, true).1);
        Impact { files, level1, level2, level1_maybe, level2_maybe, tests, tests_total, reach: reach.len(), wide_reach, wide_tests, contracts: contract_rows }
    }
}

/// 한 요청이 보는 것 — 지도 · 규칙 · 색인 · 가지.
pub struct View<'a> {
    pub map: &'a Loaded,
    pub conf: &'a Conf,
    pub idx: &'a Index,
    pub branches: Option<&'a Branches>,
}

/// /api/branches — 색인 없이 지도 · 규칙만 본다.
pub fn branches_view(branches: Option<&Branches>, map: Option<&Loaded>, conf: &Conf) -> Value {
    let Some(br) = branches else { return json!({"base": null, "branches": [], "nodes": {}}) };
    let data = &br.data;
    let mut nodes: Map<String, Value> = Map::new();
    for b in items(&data["branches"]) {
        let mut per: IndexMap<String, Vec<&Value>> = IndexMap::new();
        for f in items(&b["files"]) {
            if let Some(first) = conf.locate_flow(map.and_then(|m| m.flow_ids.as_ref()), f.as_str().unwrap_or("")).into_iter().next() {
                per.entry(first).or_default().push(f);
            }
        }
        for (nid, files) in per {
            let mut row = brief(b);
            row.insert("files_total".into(), json!(files.len()));
            row.insert("files".into(), json!(files[..files.len().min(20)]));
            if let Value::Array(rows) = nodes.entry(nid).or_insert_with(|| json!([])) {
                rows.push(Value::Object(row));
            }
        }
    }
    let list: Vec<Value> = items(&data["branches"])
        .iter()
        .map(|b| {
            let mut row = brief(b);
            row.insert("files_total".into(), json!(items(&b["files"]).len()));
            Value::Object(row)
        })
        .collect();
    json!({"base": data["base"], "remote": data["remote"], "at": data["at"], "stale_days": data["stale_days"], "branches": list, "nodes": nodes})
}

fn or_null(n: i32) -> Value {
    if n == 0 { Value::Null } else { json!(n) }
}

fn put(into: &mut Map<String, Value>, from: Value) {
    if let Value::Object(map) = from {
        into.extend(map);
    }
}

impl View<'_> {
    /// 파일 → 흐름 원(단계 번호 · 이름)과 묶음 — {flow, group}.
    pub fn place(&self, rel: &str) -> Value {
        let circles = self.conf.locate_flow(self.map.flow_ids.as_ref(), rel);
        let mut got = self.place_in(rel, &circles);
        if !self.map.payload["_parts"][rel].is_null() {
            got["split"] = json!(true); // 손 지도가 함수로 나눈 파일 — 원이 여럿이고 어느 하나가 이 파일의 자리는 아니다
        }
        got
    }

    /// 줄이 있는 자리 — 손 지도가 함수로 나눈 파일(flow.parts)이면 그 줄을 담은 함수의 원, 적지 않은 함수면 나머지가 앉는 원
    pub fn place_at(&self, rel: &str, line: i32) -> Value {
        match self.circle_at(rel, line) {
            Some(circles) => self.place_in(rel, &circles),
            None => self.place(rel),
        }
    }

    /// 나눈 파일의 그 줄이 앉은 원들(나누지 않은 파일이면 None)
    pub fn circle_at(&self, rel: &str, line: i32) -> Option<Vec<String>> {
        let spans = self.map.payload["_parts"][rel].as_array()?;
        let line = Some(i64::from(line));
        let held = spans.iter().find(|x| x[0].as_i64() <= line && line <= x[1].as_i64()).and_then(|x| x[2].as_str());
        Some(held.map_or_else(|| self.conf.locate_flow_rest(self.map.flow_ids.as_ref(), rel), |id| vec![id.to_string()]))
    }

    fn place_in(&self, rel: &str, circles: &[String]) -> Value {
        let map = self.map;
        let flow: Vec<Value> = circles
            .iter()
            .filter_map(|id| map.fnodes.get(id).map(|node| (id, node)))
            .map(|(id, node)| {
                let stage = map.stages.get(node["stage"].as_str().unwrap_or(""));
                json!({"id": id, "label": node["label"], "stage": node["stage"], "stage_n": stage.map(|s| s.0),
                       "stage_label": stage.map_or("", |s| s.1.as_str())})
            })
            .collect();
        let group = self.conf.locate(&map.node_ids, rel).map(|node| {
            let tool = map.tools.get(&node);
            let label = tool.or(map.mods.get(&node)).filter(|l| !l.is_empty()).cloned().unwrap_or_else(|| node.clone());
            json!({"id": node, "label": label, "tool": tool.is_some()})
        });
        json!({"flow": flow, "group": group})
    }

    fn file_of(&self, k: usize) -> &str {
        &self.idx.files[self.idx.file[k] as usize]
    }

    fn node(&self, k: usize) -> Map<String, Value> {
        let bits = self.idx.flag[k];
        let kind = if bits & CLASS != 0 { "class" } else if bits & SYM != 0 { "function" } else { "file" };
        let mut out = Map::new();
        out.insert("name".into(), json!(self.idx.names[k]));
        out.insert("kind".into(), json!(kind));
        out.insert("file".into(), json!(self.file_of(k)));
        out.insert("line".into(), or_null(self.idx.line[k]));
        out.insert("test".into(), json!(bits & TEST != 0));
        out
    }

    /// 이름에 q(소문자)가 든 이름 노드 — 같은 이름 · 앞머리가 같은 이름 · 파일 · 줄 차례.
    pub(crate) fn search_symbols(&self, q: &str) -> Vec<usize> {
        let idx = self.idx;
        let at: Vec<u32> = if q.is_empty() {
            (0..idx.sym_ids.len() as u32).collect()
        } else if q.contains('\n') {
            Vec::new()
        } else {
            idx.names_containing(q)
        };
        self.ordered(at, q)
    }

    /// 이름을 뒤에서부터 한 글자씩 떼며(세 글자까지) 처음으로 이름에 드는 앞머리로 찾은 정의 — search_symbols 를 거듭하던 것과 같은 답을,
    /// 앞 세 글자가 든 자리마다 이어 맞는 길이를 재어 한 번 훑어 낸다. `low` 는 소문자. 안 맞으면 빈 목록
    pub(crate) fn closest_symbols(&self, low: &str) -> Vec<usize> {
        if low.is_empty() || low.contains('\n') {
            return Vec::new();
        }
        if low.chars().nth(3).is_none() {
            return self.search_symbols(low);
        }
        match longest_prefix_held(low, 3, |part| self.idx.names_hold(part)) {
            0 => Vec::new(),
            cut => self.search_symbols(&low[..cut]),
        }
    }

    /// 이름 자리(lnames 의 자리)를 같은 이름 · 앞머리가 같은 이름 · 파일 · 줄 차례로 — 같은 것끼리는 앞선 것이 먼저(안정).
    fn ordered(&self, at: Vec<u32>, q: &str) -> Vec<usize> {
        let idx = self.idx;
        let bare = q.trim_start_matches('.');
        let key = |i: &u32| {
            let (low, k) = (idx.lnames.get(*i as usize), idx.sym_ids[*i as usize]);
            (low.trim_start_matches('.') != bare, !low.starts_with(q), self.file_of(k), idx.line[k])
        };
        // 열쇠는 이름마다 한 번만 짓고(견줄 때마다 다시 짓지 않는다) 앞선 자리를 끝 열쇠로 두어, 안정 정렬과 같은 차례를 낸다
        let mut keyed: Vec<_> = at.iter().enumerate().map(|(pos, i)| (key(i), pos, *i)).collect();
        keyed.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        keyed.into_iter().map(|(_, _, i)| idx.sym_ids[i as usize]).collect()
    }

    /// 같은 이름(대소문자 무시, 앞 '.' 무시)인 이름 노드 — 찾기 차례. 이름 차례 표가 있으면 이진 찾기로 짚고,
    /// 아직 없으면(묻지 않던 저장소의 첫 물음이거나 만드는 중) 기다리지 않고 한 번 훑는다. 두 길은 같은 자리를 같은 차례로 낸다.
    pub fn exact_syms(&self, q: &str) -> Vec<usize> {
        let ql = q.to_lowercase();
        if ql.contains('\n') {
            return Vec::new();
        }
        let idx = self.idx;
        let bare = ql.trim_start_matches('.');
        let name = |i: &u32| idx.lnames.get(*i as usize).trim_start_matches('.');
        let holds = |i: &u32| idx.lnames.get(*i as usize).contains(ql.as_str());
        idx.asked.store(true, std::sync::atomic::Ordering::Relaxed);
        let at: Vec<u32> = match idx.by_bare.get() {
            Some(order) => {
                let from = order.partition_point(|i| name(i) < bare);
                let upto = from + order[from..].partition_point(|i| name(i) == bare);
                order[from..upto].iter().copied().filter(holds).collect()
            }
            None => {
                idx.sort_names_behind();
                (0..idx.sym_ids.len() as u32).filter(|i| name(i) == bare && holds(i)).collect()
            }
        };
        self.ordered(at, &ql)
    }

    /// 나열 전용 정의(몸 없는 선언 · 그 파일 안 이름 · 형 · 모듈 · 값) 가운데 이름이 q(소문자)와 같은(exact) 것, 아니면 q 가 든 것 —
    /// 같은 이름 · 값 아닌 것 · 앞머리가 같은 이름 · 파일 · 줄 차례(값을 가르는 것 말고는 search_symbols 와 같다). 없으면 빈 목록 — 함수 · 클래스 답에 닿지 않는다
    pub(crate) fn listed_syms(&self, q: &str, exact: bool) -> Vec<usize> {
        let idx = self.idx;
        if idx.listed_ids.is_empty() || q.contains('\n') {
            return Vec::new();
        }
        let bare = q.trim_start_matches('.');
        // 이름이 같은 것은 이름표에서 바로, 이름이 든 것은 덩이를 정규식 없이 한 번 훑는다 — 찾을 때마다 정규식을 만들지 않게
        let mut at: Vec<usize> = if exact && !q.starts_with('.') {
            idx.lby.get(bare).map_or_else(Vec::new, |v| v.iter().map(|i| idx.listed_ids[*i as usize]).collect())
        } else {
            idx.llisted.scanning(q).into_iter().map(|i| i as usize).filter(|i| !exact || idx.llisted.get(*i) == bare).map(|i| idx.listed_ids[i]).collect()
        };
        at.sort_by_cached_key(|k| {
            let low = idx.names[*k].to_lowercase();
            (low != bare, idx.is_value(*k), !low.starts_with(q), self.file_of(*k).to_string(), idx.line[*k], *k)
        });
        at
    }

    /// 물은 글(asked)에서 이름이 얼마나 먼가 — (대소문자가 다른가, 시험인가). 작을수록 가깝다. k 는 이름이 대소문자를 빼고 같은 정의다
    fn apart(&self, asked: &str, k: usize) -> (bool, bool) {
        (!asked.trim().trim_end_matches("()").ends_with(self.idx.names[k].trim_start_matches('.')), !self.idx.is_main(k))
    }

    /// 함수를 담은 변수 · 열쇠를 이름이 같은 선언(declared)과 견주는 자 — Less: 선언보다 가깝다(대소문자까지 같은 것, 그다음 시험이 아닌 것), Equal: 나란하다,
    /// Greater: 더 멀다. 시험의 가짜 객체에 든 열쇠는 대소문자가 같아도 시험 아닌 선언보다 가깝지 않다
    pub(crate) fn versus<'s>(&'s self, asked: &'s str, declared: &[usize]) -> impl Fn(usize) -> std::cmp::Ordering + 's {
        use std::cmp::Ordering;
        let best = declared.iter().map(|k| self.apart(asked, *k)).min();
        let shown = declared.iter().any(|k| self.idx.is_main(*k));
        move |k| match best {
            None => Ordering::Less,
            Some(_) if shown && !self.idx.is_main(k) => Ordering::Greater,
            Some(best) => self.apart(asked, k).cmp(&best),
        }
    }

    /// 찾은 이름을 낼 차례로 — 이름이 꼭 같은 것(exact)이 이름이 든 것(part)보다, 선언한 함수 · 클래스가 함수를 담은 변수 · 열쇠보다, 그것이 형보다, 형이 값보다 먼저다.
    /// 다만 담은 이름이 물은 글(asked)에 더 가까우면(versus) 선언보다도 먼저다 — `engine` 을 물었는데 `Engine` 이 앞에 서지 않게.
    /// 흔한 이름(render · name)의 열쇠와 값이 수백이면 이름이 든 함수가 첫 쪽(page 줄) 밖으로 밀리니, 앞에는 한 쪽의 반(값은 반의 반)까지만 내고 나머지는 뒤로 보낸다
    pub(crate) fn ranked(&self, asked: &str, exact: Vec<usize>, part: Vec<usize>, page: usize) -> Vec<usize> {
        let idx = self.idx;
        let real = |k: usize| idx.flag[k] & (SYM | HELD) == SYM;
        let (mut names, mut values) = (0, 0);
        let mut out: Vec<(u8, usize)> = Vec::with_capacity(exact.len() + part.len());
        let (declared, mut rest): (Vec<usize>, Vec<usize>) = exact.into_iter().partition(|k| real(*k));
        let versus = self.versus(asked, &declared);
        // 담은 이름끼리만 가까운 차례로 — 형 · 값이 앞자리를 세는 차례는 그대로 둔다
        let mut held: Vec<usize> = rest.iter().copied().filter(|k| idx.flag[*k] & HELD != 0).collect();
        held.sort_by_key(|k| self.apart(asked, *k));
        for (slot, k) in rest.iter_mut().filter(|k| idx.flag[**k] & HELD != 0).zip(held) {
            *slot = k;
        }
        out.extend(declared.into_iter().map(|k| (1, k)));
        for k in rest {
            let rank = if idx.is_value(k) {
                values += 1;
                if values <= page / 4 { 4 } else { 7 }
            } else {
                names += 1;
                if names > page / 2 { 6 } else if idx.flag[k] & HELD == 0 { 3 } else if versus(k).is_lt() { 0 } else { 2 }
            };
            out.push((rank, k));
        }
        out.extend(part.into_iter().map(|k| (if real(k) { 5 } else if !idx.is_kept_name(k) { 8 } else if idx.flag[k] & HELD != 0 { 9 } else { 10 }, k)));
        out.sort_by_key(|(rank, _)| *rank);
        out.into_iter().map(|(_, k)| k).collect()
    }

    /// 변수의 앞 기호(`$config` · `@timeout`)는 정의 이름에 들지 않는다 — 떼고 찾을 글을 준다. 기호까지 꼭 맞는 이름이나 기호가 든 파일이 있으면 그대로 두고,
    /// 떼어서 꼭 맞는 것이 있거나 기호까지 든 이름이 하나도 없을 때 뗀다
    pub(crate) fn without_sigil<'q>(&self, q: &'q str) -> &'q str {
        let Some(bare) = q.strip_prefix(['$', '@']).filter(|b| !b.is_empty()) else { return q };
        let (low, low_bare) = (q.to_lowercase(), bare.to_lowercase());
        let exact = |q: &str| !self.listed_syms(q, true).is_empty() || self.search_symbols(q).iter().any(|k| self.idx.names[*k].to_lowercase().trim_start_matches('.') == q);
        let held = |q: &str| !self.listed_syms(q, false).is_empty() || !self.search_symbols(q).is_empty();
        if exact(&low) || !self.idx.lower_files().containing(&low).is_empty() || (held(&low) && !exact(&low_bare)) { q } else { bare }
    }

    fn file_counts(&self, rel: &str) -> Value {
        let idx = self.idx;
        let Some(fk) = idx.fix.get(rel) else { return json!({"callers_total": 0, "tests_total": 0}) };
        let callers = idx.file_in.cols[0][idx.file_in.range(*fk)].iter().filter(|other| !idx.is_test_path(**other as usize)).count();
        json!({"callers_total": callers, "tests_total": idx.file_test.degree(*fk)})
    }

    /// /api/symbols · /api/files. asked = 물은 글 그대로(대소문자는 차례를 정할 때만 본다), listed = 함수 · 클래스 뒤에 나열 전용 정의(형 · 값 …)도 낸다(명령줄 찾기 — 화면은 묻지 않는다), exact = 이름이 같은 것만
    pub fn search(&self, files: bool, asked: &str, n: usize, listed: bool, exact: bool) -> Value {
        let idx = self.idx;
        let asked = if listed && !files { self.without_sigil(asked) } else { asked };
        let low = asked.to_lowercase();
        let q = low.as_str();
        let (total, rows): (usize, Vec<Value>) = if files {
            // 읽는 파일이 먼저 — 읽지 않는 파일(그림 · 문서 · 설정)이 많아도 코드 파일이 윗선 밖으로 밀리지 않게
            let unread: HashSet<&str> = items(&self.map.payload["_unread"]).iter().filter_map(Value::as_str).collect();
            let mut hits: Vec<&String> = idx.files.iter().filter(|f| f.to_lowercase().contains(q)).collect();
            hits.sort_by_cached_key(|f| (unread.contains(f.as_str()), !f.rsplit('/').next().unwrap_or("").to_lowercase().contains(q), f.to_string()));
            let rows = hits.iter().take(n).map(|f| {
                let mut row = Map::new();
                row.insert("path".into(), json!(f));
                put(&mut row, self.file_counts(f));
                put(&mut row, self.place(f));
                if unread.contains(f.as_str()) {
                    row.insert("unread".into(), json!(true));
                }
                Value::Object(row)
            });
            (hits.len(), rows.collect())
        } else {
            let mut hits = self.search_symbols(q);
            if listed {
                hits.extend(self.listed_syms(q, exact));
            }
            let (same, part): (Vec<usize>, Vec<usize>) = hits.into_iter().partition(|k| idx.names[*k].to_lowercase().trim_start_matches('.') == q);
            let hits = self.ranked(asked, same, if exact { Vec::new() } else { part }, n);
            let rows = hits.iter().take(n).map(|k| {
                let mut row = self.node(*k);
                row.remove("test");
                if let Some(what) = idx.listed_kind(*k) {
                    row.insert("kind".into(), json!(what));
                    put(&mut row, self.place_at(self.file_of(*k), idx.line[*k]));
                    return Value::Object(row);
                }
                row.insert("callers_total".into(), json!(idx.call_in.degree(*k)));
                row.insert("tests_total".into(), json!(idx.test_in.degree(*k)));
                put(&mut row, self.place_at(self.file_of(*k), idx.line[*k]));
                Value::Object(row)
            });
            (hits.len(), rows.collect())
        };
        json!({"total": total, "items": rows})
    }

    /// /api/locate
    pub fn locate(&self, rel: &str) -> Value {
        let idx = self.idx;
        let fk = idx.fix.get(rel);
        let mut callers: Vec<&String> = fk.map_or(Vec::new(), |fk| idx.file_in.cols[0][idx.file_in.range(*fk)].iter().map(|f| &idx.files[*f as usize]).collect());
        callers.sort();
        let mut body = Map::new();
        body.insert("path".into(), json!(rel));
        body.insert("known".into(), json!(fk.is_some()));
        body.insert("callers_total".into(), json!(callers.len()));
        let rows: Vec<Value> = callers
            .iter()
            .take(10)
            .map(|c| {
                let mut row = Map::new();
                row.insert("file".into(), json!(c));
                put(&mut row, self.place(c));
                Value::Object(row)
            })
            .collect();
        body.insert("callers".into(), json!(rows));
        put(&mut body, self.place(rel));
        Value::Object(body)
    }

    /// /api/xref?sym= — {total, exact, items}. 같은 이름이면(없고 하나만 맞으면 그것) 부르는 곳 · 부르는 것 · 시험을 n 개까지.
    pub fn sym_view(&self, q: &str, n: usize) -> Value {
        let idx = self.idx;
        let ql = q.to_lowercase();
        let hits = self.search_symbols(&ql);
        let bare = ql.trim_start_matches('.');
        let (exact, part): (Vec<usize>, Vec<usize>) = hits.into_iter().partition(|k| idx.names[*k].to_lowercase().trim_start_matches('.') == bare);
        let mut full: HashSet<usize> = exact.iter().copied().collect();
        // 같은 이름이 없고 이름이 든 것이 하나뿐이면 그것 — 변수 · 열쇠의 이름은 선언한 것이 없을 때만 센다
        let declared = |k: &&usize| !idx.is_kept_name(**k);
        if !exact.iter().any(|k| declared(&k)) {
            let named: Vec<&usize> = part.iter().filter(declared).collect();
            match (&named[..], &part[..]) {
                ([one], _) => full.insert(**one),
                ([], [one]) if exact.is_empty() => full.insert(*one),
                _ => false,
            };
        }
        let (count, hits) = (exact.len(), self.ranked(q, exact, part, n));
        let rows: Vec<Value> = hits
            .iter()
            .take(n)
            .map(|k| {
                let mut item = self.node(*k);
                item.insert("callers_total".into(), json!(idx.call_in.degree(*k)));
                item.insert("callees_total".into(), json!(idx.call_out.degree(*k)));
                item.insert("tests_total".into(), json!(idx.test_in.degree(*k)));
                put(&mut item, self.place_at(self.file_of(*k), idx.line[*k]));
                if full.contains(k) {
                    put(&mut item, self.detail(*k, n));
                }
                Value::Object(item)
            })
            .collect();
        json!({"total": hits.len(), "exact": count, "items": rows})
    }

    fn detail(&self, k: usize, n: usize) -> Value {
        let idx = self.idx;
        let here = idx.line[k];
        let next = idx.file_syms.cols[0][idx.file_syms.range(idx.file[k] as usize)].iter().map(|j| idx.line[*j as usize]).filter(|l| *l > here).min();
        let span = (here != 0).then(|| (here, next.map_or(1_000_000_000, |l| l - 1)));
        let rows = |t: &Table| -> Vec<Vec<i32>> { t.range(k).map(|at| t.cols.iter().map(|col| col[at]).collect()).collect() };
        let (mut callers, mut callees, mut tests) = (rows(&idx.call_in), rows(&idx.call_out), rows(&idx.test_in));
        callers.sort_by_key(|r| (r[2], self.file_of(r[0] as usize).to_string(), r[1]));
        callees.sort_by_key(|r| (r[2], r[1], r[0]));
        tests.sort_by_key(|r| (r[3], idx.files[r[1] as usize].clone(), r[2]));
        let callers: Vec<Value> = callers
            .iter()
            .take(n)
            .map(|r| {
                let mut row = self.node(r[0] as usize);
                row.insert("line".into(), json!(r[1]));
                row.insert("def_line".into(), or_null(idx.line[r[0] as usize]));
                row.insert("guess".into(), json!(r[2] == 1));
                row.insert("use".into(), json!(r[2] == 2));
                Value::Object(row)
            })
            .collect();
        let callees: Vec<Value> = callees
            .iter()
            .take(n)
            .map(|r| {
                let mut row = self.node(r[0] as usize);
                row.insert("at".into(), json!(r[1]));
                row.insert("guess".into(), json!(r[2] == 1));
                row.insert("use".into(), json!(r[2] == 2));
                Value::Object(row)
            })
            .collect();
        let tests: Vec<Value> = tests
            .iter()
            .take(n)
            .map(|r| {
                let name = (r[0] >= 0 && idx.flag[r[0] as usize] & SYM != 0).then(|| &idx.names[r[0] as usize]);
                json!({"name": name, "file": idx.files[r[1] as usize], "line": or_null(r[2]), "how": HOW[r[3] as usize]})
            })
            .collect();
        json!({"callers": callers, "callees": callees, "tests": tests,
               "contracts": span.map(|span| self.file_contracts(self.file_of(k), n, Some(span)))})
    }

    /// /api/xref?path= — 파일 → 자리 + 안의 이름 · 부르는 파일 · 부르는 것 · 시험 · 같은 원의 다른 파일.
    pub fn file_view(&self, rel: &str, n: usize) -> Value {
        let idx = self.idx;
        let fk = idx.fix.get(rel).copied();
        let place = self.place(rel);
        let (mut syms, mut inner, mut inn, mut outs, mut tests) = (Vec::new(), 0, Vec::new(), Vec::new(), Vec::new());
        if let Some(fk) = fk {
            for k in &idx.file_syms.cols[0][idx.file_syms.range(fk)] {
                if idx.flag[*k as usize] & TEST != 0 {
                    inner += 1;
                } else {
                    syms.push(*k as usize);
                }
            }
            let rows = |t: &Table| -> Vec<Vec<i32>> { t.range(fk).map(|at| t.cols.iter().map(|col| col[at]).collect()).collect() };
            let weight = |r: &Vec<i32>| (-(r[1] + r[2] + r[3]), idx.files[r[0] as usize].clone());
            inn = rows(&idx.file_in).into_iter().filter(|r| !idx.is_test_path(r[0] as usize)).collect();
            inn.sort_by_cached_key(weight);
            outs = rows(&idx.file_out);
            outs.sort_by_cached_key(weight);
            tests = rows(&idx.file_test);
            tests.sort_by_cached_key(|r| (-r[1], idx.files[r[0] as usize].clone()));
        }
        let link = |r: &Vec<i32>| {
            let file = &idx.files[r[0] as usize];
            let mut row = Map::new();
            row.insert("file".into(), json!(file));
            row.insert("calls".into(), json!(r[1]));
            row.insert("imports".into(), json!(r[2]));
            row.insert("other".into(), json!(r[3]));
            put(&mut row, self.place(file));
            Value::Object(row)
        };
        let guesses: Vec<(&str, Vec<&str>)> = fk.filter(|_| idx.served()).map_or_else(Vec::new, |fk| {
            let paths = |got: Vec<usize>| got.into_iter().map(|f| idx.files[f].as_str()).collect();
            let tests = idx.maybe_file_tests(fk).collect();
            vec![("maybe_in", paths(idx.maybe_users_of(fk).filter(|f| !idx.is_test_path(*f)).collect())), ("maybe_out", paths(idx.maybe_uses_of(fk).collect())), ("maybe_tests", tests)]
        });
        let symbols: Vec<Value> = syms
            .iter()
            .take(n.max(30))
            .map(|k| {
                json!({"name": idx.names[*k], "kind": self.node(*k)["kind"], "line": or_null(idx.line[*k]),
                       "callers_total": idx.call_in.degree(*k), "tests_total": idx.test_in.degree(*k)})
            })
            .collect();
        let neighbors = place["flow"].get(0).map(|first| {
            let near: Vec<&Value> = items(&self.map.payload["_flow_files"][first["id"].as_str().unwrap_or("")]).iter().map(|row| &row[0]).filter(|f| *f != rel).collect();
            json!({"id": first["id"], "label": first["label"], "total": near.len(), "files": near[..near.len().min(n.max(10))]})
        });
        let mut view = Map::new();
        view.insert("path".into(), json!(rel));
        view.insert("known".into(), json!(fk.is_some()));
        put(&mut view, place);
        put(
            &mut view,
            json!({"symbols_total": syms.len(), "test_symbols": inner, "symbols": symbols, "in_total": inn.len(), "out_total": outs.len(),
                   "tests_total": tests.len(),
                   "tests": tests.iter().take(n).map(|r| json!({"file": idx.files[r[0] as usize], "n": r[1]})).collect::<Vec<_>>(),
                   "in": inn.iter().take(n).map(link).collect::<Vec<_>>(), "out": outs.iter().take(n).map(link).collect::<Vec<_>>(),
                   "contracts": self.file_contracts(rel, n, None),
                   "branches": self.branches.map_or(Vec::new(), |b| b.of_file(rel)), "neighbors": neighbors}),
        );
        for (key, files) in guesses {
            view.insert(key.into(), json!(files));
        }
        Value::Object(view)
    }

    fn site(&self, c: &Contracts, i: usize, place: bool) -> Map<String, Value> {
        let file = &c.files[c.site_file[i] as usize];
        let at = i.to_string();
        let mut out = Map::new();
        out.insert("file".into(), json!(file));
        out.insert("line".into(), json!(c.site_line[i]));
        out.insert("key".into(), json!(c.keys[c.site_key[i] as usize]));
        out.insert("lang".into(), json!(c.langs[c.site_lang[i] as usize]));
        out.insert("how".into(), json!(c.hows[c.site_how[i] as usize]));
        out.insert("value".into(), c.value.get(&at).cloned().unwrap_or(Value::Null));
        out.insert("owner".into(), c.owner.get(&at).cloned().unwrap_or(Value::Null));
        if place {
            put(&mut out, self.place_at(file, c.site_line[i]));
        }
        out
    }

    /// 그 파일에서 그 열쇠를 쓰는(읽는) 줄 전부(줄 차례).
    fn key_lines(c: &Contracts, key: i32, file: i32, role: i32) -> Vec<i32> {
        let lines: BTreeSet<i32> = (c.key_off[key as usize]..c.key_off[key as usize + 1]).filter(|i| c.site_file[*i] == file && c.site_role[*i] == role).map(|i| c.site_line[i]).collect();
        lines.into_iter().collect()
    }

    fn link_view(&self, c: &Contracts, li: usize, place: bool) -> Value {
        let (w, r) = (c.link_w[li] as usize, c.link_r[li] as usize);
        let (mut ws, mut rs) = (self.site(c, w, place), self.site(c, r, place));
        ws.insert("lines".into(), json!(Self::key_lines(c, c.site_key[w], c.site_file[w], W)));
        rs.insert("lines".into(), json!(Self::key_lines(c, c.site_key[r], c.site_file[r], R)));
        let same = (!ws["value"].is_null() && !rs["value"].is_null()).then(|| ws["value"] == rs["value"]);
        json!({"key": ws["key"], "w": ws, "r": rs, "shared": c.link_same.get(li.to_string()).cloned().unwrap_or_else(|| json!([])), "same_value": same})
    }

    /// /api/xref?field= — 칸 이름 → 쓰는 자리 · 읽는 자리 · 선.
    pub fn field_view(&self, q: &str, n: usize) -> Value {
        let Some(c) = &self.idx.contracts else { return json!({"total": 0, "items": [], "indexed": false}) };
        let ql = q.to_lowercase();
        let mut keys: Vec<&String> = c.keys.iter().filter(|k| k.to_lowercase() == ql).collect();
        if keys.is_empty() {
            keys = c.keys.iter().filter(|k| k.to_lowercase().contains(&ql)).collect();
        }
        keys.sort_by_cached_key(|k| (k.to_lowercase() != ql, k.to_string()));
        let mut rows: Vec<Value> = Vec::new();
        for key in keys.iter().take(n.max(10)) {
            let ki = c.kix[*key];
            let sites = c.key_off[ki]..c.key_off[ki + 1];
            let writes: Vec<usize> = sites.clone().filter(|i| c.site_role[*i] == W).collect();
            let reads: Vec<usize> = sites.filter(|i| c.site_role[*i] == R).collect();
            let found: BTreeSet<usize> = writes.iter().flat_map(|i| c.out_of.get(i).into_iter().flatten().copied()).collect();
            let file_at = |site: i32| &c.files[c.site_file[site as usize] as usize];
            let mut lis: Vec<usize> = found.into_iter().collect();
            lis.sort_by_cached_key(|li| (-c.link_shared[*li], file_at(c.link_w[*li]).clone(), file_at(c.link_r[*li]).clone()));
            let linked: HashSet<usize> = lis.iter().flat_map(|li| [c.link_w[*li] as usize, c.link_r[*li] as usize]).collect();
            let first = |xs: &[usize]| {
                let mut xs = xs.to_vec();
                xs.sort_by_cached_key(|i| (!linked.contains(i), c.files[c.site_file[*i] as usize].clone(), c.site_line[*i]));
                xs
            };
            let mut item = Map::new();
            item.insert("key".into(), json!(key));
            item.insert("writes_total".into(), json!(writes.len()));
            item.insert("reads_total".into(), json!(reads.len()));
            item.insert("links_total".into(), json!(lis.len()));
            if rows.len() < 3 || keys.len() == 1 {
                item.insert("writes".into(), first(&writes).iter().take(n).map(|i| Value::Object(self.site(c, *i, true))).collect());
                item.insert("reads".into(), first(&reads).iter().take(n).map(|i| Value::Object(self.site(c, *i, true))).collect());
                item.insert("links".into(), lis.iter().take(n).map(|li| self.link_view(c, *li, true)).collect());
            }
            rows.push(Value::Object(item));
        }
        json!({"total": keys.len(), "items": rows, "indexed": true})
    }

    /// 파일(또는 그 안 줄 범위)이 쓰는 칸 → 읽는 파일, 읽는 칸 ← 쓰는 파일. 선이 있는 칸만.
    fn file_contracts(&self, rel: &str, n: usize, span: Option<(i32, i32)>) -> Value {
        let found = self.idx.contracts.as_ref().and_then(|c| c.fix.get(rel).map(|fi| (c, *fi as i32)));
        let Some((c, fi)) = found else { return json!({"writes": [], "reads": [], "writes_total": 0, "reads_total": 0}) };
        struct Group {
            lines: BTreeSet<i32>,
            peers: IndexMap<(String, i32), String>,
        }
        let mut groups: [IndexMap<&str, Group>; 2] = [IndexMap::new(), IndexMap::new()];
        let mut sites = c.by_file.get(&fi).cloned().unwrap_or_default();
        sites.sort_by_key(|i| c.site_line[*i]);
        for i in sites {
            let (line, role) = (c.site_line[i], c.site_role[i]);
            if span.is_some_and(|(a, b)| line < a || line > b) || !(role == W || role == R) {
                continue;
            }
            let Some(lis) = c.by_kf.get(&(c.site_key[i], fi, role)) else { continue };
            let g = groups[(role == R) as usize].entry(c.keys[c.site_key[i] as usize].as_str()).or_insert_with(|| Group { lines: BTreeSet::new(), peers: IndexMap::new() });
            g.lines.insert(line);
            for li in lis {
                let other = if role == W { c.link_r[*li] } else { c.link_w[*li] } as usize;
                g.peers.entry((c.files[c.site_file[other] as usize].clone(), c.site_line[other])).or_insert_with(|| c.langs[c.site_lang[other] as usize].clone());
            }
        }
        let rows = |groups: &IndexMap<&str, Group>, side: &str| -> Vec<Value> {
            groups
                .iter()
                .map(|(key, g)| {
                    let mut peers: Vec<_> = g.peers.iter().collect();
                    peers.sort();
                    let mut row = Map::new();
                    row.insert("key".into(), json!(key));
                    row.insert("lines".into(), json!(g.lines));
                    row.insert(format!("{side}_total"), json!(peers.len()));
                    row.insert(side.into(), peers.iter().take(n).map(|((f, line), lang)| json!({"file": f, "line": line, "lang": lang})).collect());
                    Value::Object(row)
                })
                .collect()
        };
        let (writes, reads) = (rows(&groups[0], "to"), rows(&groups[1], "from"));
        let keep = n.max(30);
        json!({"writes": writes[..writes.len().min(keep)], "reads": reads[..reads.len().min(keep)], "writes_total": writes.len(), "reads_total": reads.len()})
    }

    /// /api/xref?node= — 흐름 원 → 상대 원마다 오가는 칸. 파일의 원 = 그 파일의 첫 흐름 원.
    pub fn node_contracts(&self, node: &str, n: usize) -> Value {
        let Some(c) = &self.idx.contracts else { return json!({"node": node, "partners": [], "indexed": false}) };
        let first: Vec<Option<String>> = c.files.iter().map(|f| self.conf.locate_flow(self.map.flow_ids.as_ref(), f).into_iter().next()).collect();
        let label = |id: &str| self.map.fnodes.get(id).and_then(|x| x["label"].as_str()).unwrap_or(id).to_string();
        #[derive(Default)]
        struct Partner {
            sides: [Vec<usize>; 2],
            keys: [IndexMap<String, i32>; 2],
        }
        let mut partners: IndexMap<&str, Partner> = IndexMap::new();
        for (li, (w, r)) in c.link_w.iter().zip(&c.link_r).enumerate() {
            let (Some(a), Some(b)) = (&first[c.site_file[*w as usize] as usize], &first[c.site_file[*r as usize] as usize]) else { continue };
            if a == b || (a != node && b != node) || a.is_empty() || b.is_empty() {
                continue;
            }
            let (other, side) = if a == node { (b, 0) } else { (a, 1) };
            let p = partners.entry(other.as_str()).or_default();
            p.sides[side].push(li);
            *p.keys[side].entry(c.keys[c.site_key[*w as usize] as usize].clone()).or_default() += 1 + c.link_shared[li];
        }
        let mut out: Vec<(usize, String, Value)> = partners
            .into_iter()
            .map(|(id, mut p)| {
                let mut row = Map::new();
                row.insert("id".into(), json!(id));
                row.insert("label".into(), json!(label(id)));
                let mut total = 0;
                for (side, name) in ["out", "in"].iter().enumerate() {
                    let lis = &mut p.sides[side];
                    lis.sort_by_cached_key(|li| (-c.link_shared[*li], c.keys[c.site_key[c.link_w[*li] as usize] as usize].clone()));
                    total += lis.len();
                    let mut keys: Vec<(&String, &i32)> = p.keys[side].iter().collect();
                    keys.sort_by_key(|(k, count)| (-**count, k.to_string()));
                    row.insert(format!("{name}_total"), json!(lis.len()));
                    row.insert(name.to_string(), lis.iter().take(n).map(|li| self.link_view(c, *li, false)).collect());
                    row.insert(format!("{name}_keys"), keys.iter().map(|(k, _)| json!(k)).collect());
                }
                (total, id.to_string(), Value::Object(row))
            })
            .collect();
        out.sort_by(|x, y| (y.0, &x.1).cmp(&(x.0, &y.1)));
        json!({"node": node, "label": label(node), "partners": out.into_iter().map(|p| p.2).collect::<Vec<_>>(), "indexed": true})
    }

    pub fn impact_rows(&self, paths: &[String], n: usize, with_contracts: bool) -> Impact {
        self.idx.impact_rows(paths, n, with_contracts)
    }

    /// A 에서 B 까지의 부름 길(Index::path)
    pub fn path(&self, from: usize, to: usize, max_depth: usize, n: usize, extra: &[(usize, usize, i32)]) -> Vec<Vec<(usize, Step)>> {
        self.idx.path(from, to, max_depth, n, extra)
    }

    /// /api/impact — 고친 파일 → 돌릴 시험 · 자료 계약 · 가지.
    pub fn impact_view(&self, paths: &[String], n: usize) -> Value {
        let Impact { files, tests, tests_total: total, reach, wide_reach, wide_tests, contracts: contract_rows, .. } = self.impact_rows(paths, n, true);
        let heads: Vec<Value> = files
            .iter()
            .map(|(rel, known)| {
                let mut head = Map::new();
                head.insert("path".into(), json!(rel));
                head.insert("known".into(), json!(known));
                put(&mut head, self.place(rel));
                Value::Object(head)
            })
            .collect();
        let mut wide_why = Vec::new();
        if wide_reach {
            wide_why.push(kof("부르거나 읽는 파일 {}", &[&reach]));
        }
        if wide_tests {
            wide_why.push(kof("시험 파일 {}", &[&total]));
        }
        let branch_rows: Vec<Value> = paths
            .iter()
            .filter_map(|p| self.branches.map(|b| b.of_file(p)).filter(|found| !found.is_empty()).map(|found| json!({"file": p, "branches": found})))
            .collect();
        json!({
            "files": heads, "tests_total": total, "tests_shown_total": tests.len(), "wide": !wide_why.is_empty(), "wide_why": wide_why,
            "tests": tests.iter().take(n.max(30)).map(|(t, w)| json!({"file": t, "why": w.iter().map(Why::ko).collect::<Vec<_>>()})).collect::<Vec<_>>(),
            "contracts": contract_rows[..contract_rows.len().min(n.max(10))], "contracts_total": contract_rows.len(),
            "branches": branch_rows, "branches_base": self.branches.map_or(Value::Null, |b| b.data["base"].clone()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 원 "파일#함수" 들과 선(부른 것, 대상, 종류, 짐작)으로 색인을 만든다. 선의 줄 = 차례 + 1.
    fn idx_of(nodes: &[&str], links: &[(&str, &str, &str, bool)]) -> Index {
        let node = |id: &&str| {
            let (file, name) = id.split_once('#').unwrap();
            json!({"id": id, "label": format!("{name}()"), "source_file": file, "source_location": "L1", "_callable": true})
        };
        let links: Vec<Value> = links
            .iter()
            .enumerate()
            .map(|(i, (a, b, rel, guess))| json!({"source": a, "target": b, "relation": rel, "confidence": if *guess { "INFERRED" } else { "EXTRACTED" }, "source_location": format!("L{}", i + 1)}))
            .collect();
        let body = json!({"nodes": nodes.iter().map(node).collect::<Vec<_>>(), "links": links});
        let graph = crate::xref::Graph::from_value(&body).unwrap();
        prepare(&crate::xref::index_json(&crate::xref::build(&graph, &json!({}), None, &|_, _| None), &json!({}), Value::Null, "k"), "k".into())
    }

    const FOUR: [&str; 4] = ["a.py#a", "b.py#b", "c.py#c", "d.py#d"];

    fn at(idx: &Index, id: &str) -> usize {
        let (file, name) = id.split_once('#').unwrap();
        (0..idx.names.len()).find(|k| idx.file_name(*k) == file && idx.name(*k) == name).unwrap_or_else(|| panic!("{id} 없음"))
    }

    fn four(idx: &Index) -> [usize; 4] {
        FOUR.map(|id| at(idx, id))
    }

    fn call(line: i32, how: i32) -> Step {
        Step::Call { line, how }
    }

    impl Index {
        /// 시험용 — 같은 이름 찾기를 한 번 물어 몇 개 나오는지(이름 차례 표를 뒤에서 짓기 시작하게 한다)
        fn exact_syms_for_test(&self, q: &str) -> usize {
            let (map, conf) = (crate::maps::loaded_ahead(json!({})), Conf::load(&json!({"r": {}}), "r").unwrap());
            View { map: &map, conf: &conf, idx: self, branches: None }.exact_syms(q).len()
        }
    }

    /// 이름 찾기의 옛 길(전체를 훑고 이름마다 소문자 글을 새로 지어 정렬) — 새 길과 같은 답을 내야 한다
    fn scanned(view: &View, q: &str) -> Vec<usize> {
        let idx = view.idx;
        let mut hits: Vec<usize> = if q.is_empty() {
            idx.sym_ids.clone()
        } else if q.contains('\n') {
            Vec::new()
        } else {
            (0..idx.lnames.len()).filter(|i| idx.lnames.get(*i).contains(q)).map(|i| idx.sym_ids[i]).collect()
        };
        let bare = q.trim_start_matches('.');
        hits.sort_by_cached_key(|k| {
            let low = idx.names[*k].to_lowercase();
            (low.trim_start_matches('.') != bare, !low.starts_with(q), view.file_of(*k).to_string(), idx.line[*k])
        });
        hits
    }

    /// 규칙 해시를 미리 센 열쇠가 옛 방식(물음마다 규칙을 글로 풀어 해시)과 글자까지 같다 — 디스크의 색인 캐시 열쇠와 어긋나면 안 된다
    #[test]
    fn the_index_key_with_a_counted_rule_hash_is_the_old_key() {
        use std::hash::{Hash, Hasher};
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata("/proc/self/exe").unwrap();
        for conf in [json!({}), json!({"flow": {"stages": [{"id": "s", "label": "한글"}], "rules": []}, "z": [1, 2.5, null]}), json!({"a": "\"\\\n"})] {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            Some(conf.to_string()).hash(&mut h);
            crate::mapbuild::program_stamp().to_string().hash(&mut h);
            let old = format!("{}:{}:{}:{:x}", crate::xref::INDEX_VERSION, meta.mtime() as i128 * 1_000_000_000 + meta.mtime_nsec() as i128, meta.size(), h.finish());
            assert_eq!(key_of(&conf, &meta), old);
            assert_eq!(key_with(conf_hash(&conf), &meta), old);
        }
    }

    /// 글 여러 개를 한 덩이로 이은 것이 글마다 `contains` 한 것과 같은 번호를 낸다 — 겹치는 글 · 비어 있는 글 · 한글 · 줄바꿈이 든 글 · 덩이에 없는 글
    #[test]
    fn flat_text_finds_the_same_pieces_as_asking_each_text() {
        let items = ["", "foo", "foofoo", ".foo", "aaa", "aaaa", "한글이름", "a\nb", "foo bar", "bar", "ab", "b", "xxfooxx", "ÉCOLE", "Σίσυφος"];
        let flat = Flat::new(items);
        assert_eq!(flat.len(), items.len());
        for (i, item) in items.iter().enumerate() {
            assert_eq!(flat.get(i), *item, "{i}");
        }
        for q in ["", "f", "fo", "foo", "oo", "aa", "aaa", "aaaa", "aaaaa", "글", "한글", "이름", "b", "a\nb", "\n", "o b", " ", "x", "xx", "É", "é", "ς", "zzz", "foofoofoo", ".", ".f"] {
            let want: Vec<u32> = (0..items.len() as u32).filter(|i| items[*i as usize].contains(q)).collect();
            assert_eq!(flat.containing(q), want, "{q:?}");
            assert_eq!(flat.scanning(q), want, "scanning {q:?}");
        }
        assert_eq!(Flat::new(Vec::<String>::new()).containing("a"), Vec::<u32>::new());
    }

    /// 앞머리를 한 글자씩 떼며 search_symbols 를 거듭하던 옛 길 — 가까운 이름의 답과 같아야 한다
    fn trimmed(view: &View, low: &str) -> Vec<usize> {
        let mut cut = low;
        loop {
            let mut hits = view.search_symbols(cut);
            if hits.iter().any(|k| !view.idx.is_test(*k)) {
                hits.retain(|k| !view.idx.is_test(*k));
            }
            if !hits.is_empty() && !cut.is_empty() {
                return hits;
            }
            if cut.chars().count() <= 3 {
                return Vec::new();
            }
            cut = &cut[..cut.char_indices().next_back().map_or(0, |(i, _)| i)];
        }
    }

    #[test]
    fn closest_symbols_match_trimming_the_name_one_letter_at_a_time() {
        let nodes = [
            "a.py#getName", "a.py#getNameList", "b.py#get_default", "b.py#.getDefaultHost", "c.py#default_host", "c.py#DEFAULT_PORT", "d.py#Défaut", "d.py#défautHôte",
            "e.py#fire", "e.py#firewall", "e.py#fireguard_rule", "f.py#x", "f.py#xy", "f.py#xyz", "f.py#xyzzy", "g.py#aaaac", "g.py#aaaab", "h.py#한글이름", "h.py#한글", "tests/t.py#test_default_host",
            "tests/t.py#test_only_here_unique",
        ];
        let idx = idx_of(&nodes, &[]);
        let (map, conf) = (crate::maps::loaded_ahead(json!({})), Conf::load(&json!({"r": {}}), "r").unwrap());
        let view = View { map: &map, conf: &conf, idx: &idx, branches: None };
        let mut found = 0;
        for low in [
            "default_other_host", "default_host", "defaultx", "defa", "def", "de", "d", "", "get", "getname", "getnamelist2", "getdefaultport", "fire", "fireguard", "firewall_zone", "fireguard_rules_x",
            "xyzzyx", "xyzz", "xyzzy", "xy", "x", "xz", "xzy", "aaaab", "aaaaab", "aaab", "aaabq", "aaaabq", "aab", "aaaa", "aaaaaaaa", "한글이름들", "한글이", "한글", "한", "défautx", "défaut", "dé", "défa", "zzz", "zzzzzz", "abc\ndef", ".get", "..getd", "test_only_here_unique_x",
            "test_only", "get_name_list", "t",
        ] {
            let got = view.closest_symbols(low);
            let mut want = trimmed(&view, low);
            // 옛 길은 시험이 아닌 것이 있으면 그것만 남긴다 — 새 길도 같은 목록을 돌려주고 호출하는 쪽이 거른다
            let mut got_filtered = got.clone();
            if got_filtered.iter().any(|k| !idx.is_test(*k)) {
                got_filtered.retain(|k| !idx.is_test(*k));
            }
            assert_eq!(got_filtered, want, "{low:?}");
            found += usize::from(!want.is_empty());
            want.clear();
        }
        assert!(found >= 20, "시험 자료가 비었다: {found}");
    }

    /// 앞머리가 흔한 이름(자리가 예순네 곳을 넘는다) — 한 글자씩 늘려 가는 길도 옛 길과 같은 답을 낸다
    #[test]
    fn closest_symbols_stay_the_same_when_the_head_is_common() {
        let mut ids: Vec<String> = (0..120).map(|i| format!("m.py#default{i}")).collect();
        ids.extend(["m.py#defaultzone".into(), "m.py#dexterity".into(), "m.py#xdefx".into(), "tests/t.py#test_defaultzone_only".into(), "n.py#한글이름가".into()]);
        ids.extend((0..90).map(|i| format!("n.py#한글이름{i}")));
        let nodes: Vec<&str> = ids.iter().map(String::as_str).collect();
        let idx = idx_of(&nodes, &[]);
        let (map, conf) = (crate::maps::loaded_ahead(json!({})), Conf::load(&json!({"r": {}}), "r").unwrap());
        let view = View { map: &map, conf: &conf, idx: &idx, branches: None };
        let mut found = 0;
        for low in ["defaultzonex", "defaultz", "defaulq", "defx", "default7", "default77x", "default119x", "default120", "defaultzone", "defaultzonexyz", "dex", "dexq", "de", "xdefxy", "한글이름가나", "한글이름7x", "한글이름", "한글이름99", "한글이", "한글가"] {
            let mut got = view.closest_symbols(low);
            let mut want = trimmed(&view, low);
            for hits in [&mut got, &mut want] {
                if hits.iter().any(|k| !idx.is_test(*k)) {
                    hits.retain(|k| !idx.is_test(*k));
                }
            }
            assert_eq!(got, want, "{low:?}");
            found += usize::from(!want.is_empty());
        }
        assert!(found >= 15, "시험 자료가 비었다: {found}");
    }


    /// 틀 찾기표(Grams)가 낸 번호가 덩이를 훑은 것과 같다 — 같은 이름이 여러 곳에 · 흔한 틀뿐인 글 · 세 바이트 못 미치는 글 · 한글 · 앞 '.' · 틀 칸이 겹친 글
    #[test]
    fn name_grams_find_the_same_names_as_scanning_the_text() {
        let mut ids: Vec<String> = (0..120).map(|i| format!("m{}.py#default{i}", i % 3)).collect();
        ids.extend(["a.py#getName", "b.py#getName", "c.py#getName", "a.py#.getName", "a.py#Défaut", "b.py#défautHôte", "a.py#한글이름", "b.py#한글이름", "a.py#x", "a.py#xy", "a.py#xyz", "a.py#xyzzy"].map(String::from));
        ids.extend((0..40).map(|i| format!("z.py#zq{}", (i * 7919) % 1000)));
        let nodes: Vec<&str> = ids.iter().map(String::as_str).collect();
        let idx = idx_of(&nodes, &[]);
        idx.sorting.store(true, std::sync::atomic::Ordering::Relaxed); // 뒤에서 짓는 실이 끼지 않게
        let grams = Grams::build(&idx.lnames);
        let (mut used, mut scanned_only) = (0, 0);
        for q in [
            "default", "defaul", "default7", "default119", "default1", "lt7", "getname", "getnam", "etname", ".getname", "tname", "ame", "am", "x", "xy", "xyz", "xyzz", "xyzzy", "défaut", "éfa", "défauth", "hôte", "한글이름", "글이", "이름", "름", "zq1",
            "zq", "q99", "zzzzzz", "ab", "abc", "abcd", ".py", "default0", "efault", "fault7", "t12", "m0", "default\n", "\n",
        ] {
            let want = idx.lnames.containing(q);
            match grams.containing(&idx.lnames, q) {
                Some(got) => {
                    assert_eq!(got, want, "찾기 {q:?}");
                    assert_eq!(grams.holds(&idx.lnames, q), Some(!want.is_empty()), "있나 {q:?}");
                    used += 1;
                }
                None => {
                    assert_eq!(grams.holds(&idx.lnames, q), None, "{q:?}");
                    scanned_only += 1;
                }
            }
        }
        // 찾기표가 답한 것과 덩이를 훑어야 한 것이 둘 다 시험에 든다
        assert!(used >= 20 && scanned_only >= 4, "찾기표 {used} · 훑음 {scanned_only}");
        // 같은 이름(getname 셋 + 앞 '.' 하나)이 모두 나온다
        assert_eq!(grams.containing(&idx.lnames, "getname").unwrap().len(), 4);
        // 표가 있을 때 · 없을 때 search_symbols 답이 같다
        let (map, conf) = (crate::maps::loaded_ahead(json!({})), Conf::load(&json!({"r": {}}), "r").unwrap());
        let view = View { map: &map, conf: &conf, idx: &idx, branches: None };
        let before: Vec<Vec<usize>> = ["getname", "default7", "한글이름", "zq1", "xyz"].iter().map(|q| view.search_symbols(q)).collect();
        idx.grams.set(grams).ok().unwrap();
        for (q, want) in ["getname", "default7", "한글이름", "zq1", "xyz"].iter().zip(&before) {
            assert_eq!(&view.search_symbols(q), want, "{q:?}");
            assert_eq!(view.search_symbols(q), scanned(&view, q), "{q:?}");
        }
        assert!(before.iter().all(|b| !b.is_empty()));
    }

    #[test]
    fn name_lookup_keeps_the_scan_order() {
        // 대소문자 · 앞 '.' · 같은 이름이 여러 파일에 · 앞머리만 같은 이름이 섞여 있다
        let nodes = ["b.py#foo", "a.py#foo", "a.py#Foo", "c.py#.foo", "a.py#.Foo", "c.py#foo_bar", "d.py#bar_foo", "d.py#foo", "e.py#FOO", "e.py#bar", "e.py#x"];
        let idx = idx_of(&nodes, &[("a.py#foo", "b.py#foo", "calls", false)]);
        let (map, conf) = (crate::maps::loaded_ahead(json!({})), Conf::load(&json!({"r": {}}), "r").unwrap());
        let view = View { map: &map, conf: &conf, idx: &idx, branches: None };
        let mut seen = 0;
        // 이름 차례 표를 만들기 전(훑기)과 만든 뒤(이진 찾기) 두 길 모두
        idx.sorting.store(true, std::sync::atomic::Ordering::Relaxed); // 훑는 길을 다 지나기 전에 표가 생기지 않게
        for sorted in [false, true] {
            if sorted {
                idx.by_bare.set(name_order(&idx.lnames)).unwrap();
            }
            assert_eq!(idx.by_bare.get().is_some(), sorted);
            for q in ["foo", "Foo", "FOO", ".foo", "..foo", "fo", "oo", "o", "bar", "_bar", "zzz", "", "foo\nbar", ".", "x", "e.py"] {
                let ql = q.to_lowercase();
                assert_eq!(view.search_symbols(&ql), scanned(&view, &ql), "부분 일치 {q:?}");
                let bare = ql.trim_start_matches('.');
                let old_exact: Vec<usize> = scanned(&view, &ql).into_iter().filter(|k| idx.names[*k].to_lowercase().trim_start_matches('.') == bare).collect();
                assert_eq!(view.exact_syms(q), old_exact, "같은 이름 {q:?} 표={sorted}");
                seen += old_exact.len();
            }
        }
        assert!(seen >= 24, "시험 자료가 비었다: {seen}");
    }

    /// 찾기표(Grams)는 이름이 많은 색인에만 뒤에서 짓는다 — 작은 저장소는 훑어도 수십 µs 라 표의 고정 메모리가 오히려 크다
    #[test]
    fn name_grams_are_built_behind_only_for_big_indexes() {
        let wait = |ready: &dyn Fn() -> bool| {
            let began = std::time::Instant::now();
            while !ready() && began.elapsed() < std::time::Duration::from_secs(30) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            ready()
        };
        let small = idx_of(&["a.py#foo", "b.py#foobar", "c.py#bar"], &[]);
        assert_eq!(small.exact_syms_for_test("foo"), 1);
        assert!(wait(&|| small.by_bare.get().is_some()));
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(small.grams.get().is_none(), "작은 색인에 찾기표를 지었다");
        let ids: Vec<String> = (0..Grams::MIN_NAMES + 10).map(|i| format!("f{}.py#name{i}", i % 500)).collect();
        let big = idx_of(&ids.iter().map(String::as_str).collect::<Vec<_>>(), &[]);
        assert_eq!(big.exact_syms_for_test("name7"), 1);
        assert!(wait(&|| big.grams.get().is_some()), "큰 색인에 찾기표가 안 생겼다");
        let (map, conf) = (crate::maps::loaded_ahead(json!({})), Conf::load(&json!({"r": {}}), "r").unwrap());
        let view = View { map: &map, conf: &conf, idx: &big, branches: None };
        assert_eq!(view.search_symbols("name3333"), scanned(&view, "name3333"));
        assert_eq!(view.search_symbols("name3333").len(), 1);
    }

    /// 누가 이름 차례 표를 짓고 있는 동안에도 같은 이름 찾기는 기다리지 않고 답한다 — 고친 뒤 첫 find 가 정렬을 기다리지 않게
    #[test]
    fn name_lookup_does_not_wait_while_the_name_order_is_being_sorted() {
        let idx = idx_of(&["b.py#foo", "a.py#Foo", "c.py#.foo", "c.py#bar"], &[]);
        let (map, conf) = (crate::maps::loaded_ahead(json!({})), Conf::load(&json!({"r": {}}), "r").unwrap());
        let view = View { map: &map, conf: &conf, idx: &idx, branches: None };
        let (started, on_start) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let got = std::thread::scope(|s| {
            let sorting = &idx;
            // 짓다가 멈춰 있는 쪽
            s.spawn(move || {
                sorting.by_bare.get_or_init(|| {
                    started.send(()).unwrap();
                    let _ = held.recv();
                    Vec::new()
                });
            });
            on_start.recv().unwrap();
            let (answer, answered) = std::sync::mpsc::channel();
            let view = &view;
            s.spawn(move || {
                let _ = answer.send(view.exact_syms("foo"));
            });
            let got = answered.recv_timeout(std::time::Duration::from_secs(5));
            drop(release);
            got
        });
        assert_eq!(got.expect("표를 짓는 동안 찾기가 멈췄다").len(), 3);
    }

    /// 색인을 바꿔 끼울 때(미리 만든 것 · 파일에서 읽은 것) 이름 차례 표는 밀려난 색인에 같은 이름을 물은 적이 있을 때만 미리 짓는다.
    /// 아무도 안 묻는 저장소는 고침마다 짓지 않고, 처음 물음은 훑어 답한 뒤 뒤에서 짓는다
    #[test]
    fn the_name_order_is_sorted_ahead_only_when_the_last_index_was_asked() {
        let sorted = |index: &Index, why: &str| {
            let began = std::time::Instant::now();
            while index.by_bare.get().is_none() {
                assert!(began.elapsed() < std::time::Duration::from_secs(10), "{why}: 이름 차례 표가 안 지어졌다");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        let unsorted = |index: &Index, why: &str| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            assert!(index.by_bare.get().is_none(), "{why}: 안 지어야 하는데 지었다");
        };
        let ask = |index: &Index| {
            let (map, conf) = (crate::maps::loaded_ahead(json!({})), Conf::load(&json!({"r": {}}), "r").unwrap());
            assert_eq!(View { map: &map, conf: &conf, idx: index, branches: None }.exact_syms("foo").len(), 1);
        };
        let d = crate::gate::testkit::temp("name-order-asked");
        let indexes = Indexes::new(d.clone(), json!({}));
        // 그래프를 쓰며 미리 만든 색인(put_ahead)
        let ahead = || {
            indexes.put_ahead("r", idx_of(&["a.py#foo"], &[]));
            indexes.peek("r").expect("올린 색인")
        };
        // graph.json 옆의 색인 캐시를 읽는 길(get) — n 이 늘면 graph.json 이 달라져 새 색인이 된다
        let conf = json!({});
        let cached = |n: usize| {
            std::fs::create_dir_all(d.join("r/graph-out")).unwrap();
            std::fs::write(d.join("r/graph-out/graph.json"), " ".repeat(n)).unwrap();
            let key = key_of(&conf, &std::fs::metadata(d.join("r/graph-out/graph.json")).unwrap());
            let data = json!({"key": key, "names": ["foo"], "files": ["a.py"], "file": [0], "line": [1], "flag": [SYM], "test_file": [0]});
            std::fs::write(d.join("r/code-map-index.rs.json"), data.to_string()).unwrap();
            let index = indexes.get("r").expect("캐시에서 읽은 색인");
            assert_eq!(index.key, key);
            index
        };
        for path in ["put_ahead", "get"] {
            let swap = |n: usize| if path == "get" { cached(n) } else { ahead() };
            indexes.put_rules("r", conf.clone()); // 기억을 비운다
            unsorted(&swap(1), path);
            let second = swap(2);
            unsorted(&second, path); // 앞 색인에 안 물었다
            ask(&second);
            sorted(&second, path);
            let third = swap(3);
            sorted(&third, path); // 앞 색인에 물었다 — 묻기 전에 짓는다
            ask(&third); // 표가 있는 색인에 물은 것도 물은 것
            let fourth = swap(4);
            sorted(&fourth, path);
            unsorted(&swap(5), path); // 넷째는 아무도 안 물었다 — 잇달아 짓지 않는다
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 짓기 자물쇠를 기다리는 사이 graph.json 이 바뀌고 미리 만든 색인이 올라오면, 기다린 get 은 그 색인을 쓴다 —
    /// 기다리기 전에 읽은 옛 열쇠로 견주면 이미 있는 색인을 모르고 처음부터 다시 만든다(큰 저장소에서 100ms 넘게 고친 뒤 반영에 얹혔다)
    #[test]
    fn a_get_that_waited_for_the_lock_uses_the_index_put_ahead_meanwhile() {
        let d = crate::gate::testkit::temp("get-late");
        let indexes = Indexes::new(d.clone(), json!({}));
        let conf = json!({});
        indexes.put_rules("r", conf.clone());
        std::fs::create_dir_all(d.join("r/graph-out")).unwrap();
        let graph = d.join("r/graph-out/graph.json");
        std::fs::write(&graph, "{}").unwrap();
        let got = std::thread::scope(|s| {
            indexes.with_build_lock("r", || {
                // 물음이 옛 열쇠를 읽고 자물쇠에서 기다린다
                let asking = s.spawn(|| indexes.get("r"));
                std::thread::sleep(std::time::Duration::from_millis(300));
                // 그 사이 쓰는 쪽이 새 graph.json 을 달고 미리 만든 색인을 올린다
                std::fs::write(&graph, "{ }").unwrap();
                let key = key_of(&conf, &std::fs::metadata(&graph).unwrap());
                let mut ahead = idx_of(&["a.py#foo"], &[]);
                ahead.set_key(key.clone());
                indexes.put_ahead("r", ahead);
                (asking, key)
            })
            .0
            .join()
            .unwrap()
        });
        let want = key_of(&conf, &std::fs::metadata(&graph).unwrap());
        let index = got.expect("기다린 물음이 색인을 받아야 한다");
        assert_eq!(index.key, want, "올라온 색인을 써야 한다(옛 열쇠로 다시 만들면 열쇠가 다르다)");
        assert!(!d.join("r/code-map-index.rs.json").exists(), "다시 만들어 캐시를 썼다");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn path_prefers_certain_edges() {
        let links = [("a.py#a", "b.py#b", "calls", false), ("b.py#b", "c.py#c", "calls", false), ("a.py#a", "c.py#c", "calls", true), ("a.py#a", "d.py#d", "calls", true), ("c.py#c", "a.py#a", "references", false)];
        let idx = idx_of(&FOUR, &links);
        let [a, b, c, d] = four(&idx);
        // 두 걸음이어도 확실한 길이 한 걸음 짐작보다 먼저
        assert_eq!(idx.path(a, c, 8, 10, &[]), [vec![(b, call(1, 0)), (c, call(2, 0))]]);
        // 확실한 길이 없으면 짐작 선으로
        assert_eq!(idx.path(a, d, 8, 10, &[]), [vec![(d, call(4, 1))]]);
        // 값 씀(c 가 a 를 씀)은 따라가지 않는다
        assert_eq!(idx.edges(c, false), [(a, 5, 2)]);
        assert!(idx.path(c, a, 8, 10, &[]).is_empty());
        assert_eq!(idx.path(a, a, 8, 10, &[]), [Vec::new()]);
        assert!(idx.path(a, c, 8, 0, &[]).is_empty());
    }

    #[test]
    fn path_lists_shortest_chains_in_file_order() {
        // a 에서 d 로 두 길(b 를 거쳐 · c 를 거쳐) — 선을 넣은 차례가 아니라 파일 차례
        let links = [("a.py#a", "c.py#c", "calls", false), ("a.py#a", "b.py#b", "calls", false), ("c.py#c", "d.py#d", "calls", false), ("b.py#b", "d.py#d", "calls", false)];
        let idx = idx_of(&FOUR, &links);
        let [a, b, c, d] = four(&idx);
        let via_b = vec![(b, call(2, 0)), (d, call(4, 0))];
        assert_eq!(idx.path(a, d, 8, 10, &[]), [via_b.clone(), vec![(c, call(1, 0)), (d, call(3, 0))]]);
        assert_eq!(idx.path(a, d, 8, 1, &[]), [via_b]);
    }

    #[test]
    fn path_stops_at_max_depth() {
        let links = [("a.py#a", "b.py#b", "calls", false), ("b.py#b", "c.py#c", "calls", false), ("c.py#c", "d.py#d", "calls", false)];
        let idx = idx_of(&FOUR, &links);
        let [a, _, _, d] = four(&idx);
        assert!(idx.path(a, d, 2, 10, &[]).is_empty());
        assert_eq!(idx.path(a, d, 3, 10, &[]).iter().map(Vec::len).collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn path_follows_extra_edges() {
        let links = [("a.py#a", "b.py#b", "calls", false), ("c.py#c", "d.py#d", "calls", false)];
        let idx = idx_of(&FOUR, &links);
        let [a, b, c, d] = four(&idx);
        assert!(idx.path(a, d, 8, 10, &[]).is_empty());
        assert_eq!(idx.path(a, d, 8, 10, &[(b, c, 9)]), [vec![(b, call(1, 0)), (c, Step::Http { line: 9 }), (d, call(2, 0))]]);
    }

    #[test]
    fn impact_rows_lists_two_levels_of_users() {
        // b 가 a 를, c 가 b 를, d 가 c 를 부른다
        let links = [("b.py#b", "a.py#a", "calls", false), ("c.py#c", "b.py#b", "calls", false), ("d.py#d", "c.py#c", "calls", false)];
        let got = idx_of(&FOUR, &links).impact_rows(&["a.py".into()], 10, false);
        assert_eq!(got.files, [("a.py".to_string(), true)]);
        assert_eq!(got.level1, [("b.py".to_string(), "a.py".to_string())]);
        assert_eq!(got.level2, [("c.py".to_string(), "b.py".to_string())]);
    }

    #[test]
    fn impact_why_renders_the_same_korean() {
        let all = [Why::Edited, Why::Sees("a.py".into()), Why::CallerTest("b.py".into()), Why::Contract { key: "job_id".into(), reader: "r.py".into() }];
        assert_eq!(all.iter().map(Why::ko).collect::<Vec<_>>(), ["고친 시험 파일", "봄 → a.py", "부르는 파일 b.py 의 시험", "자료 칸 job_id 을 읽는 r.py 의 시험"]);
        assert!(all.iter().all(|w| w.en().is_ascii()));
    }

    #[test]
    fn index_carries_end_owner_and_holder() {
        let node = |id: &str, label: &str, line: u32, end: u32| json!({"id": id, "label": label, "source_file": "a.py", "source_location": format!("L{line}"), "_callable": true, "_end": end});
        let mut method = node("a.py#save", ".save()", 3, 5);
        method["_owner"] = json!("Store");
        let mut class = node("a.py#Store", "Store", 1, 9);
        class["_callable_class"] = json!(true);
        let body = json!({"nodes": [class, method, node("a.py#run", "run()", 11, 20), node("a.py#inner", "inner()", 13, 14)], "links": [], "read_by": {"py": "exact"}});
        let graph = crate::xref::Graph::from_value(&body).unwrap();
        let idx = prepare(&crate::xref::index_json(&crate::xref::build(&graph, &json!({}), None, &|_, _| None), &json!({}), Value::Null, "k"), "k".into());
        let at = |line| idx.holder("a.py", line).map(|k| idx.name(k).to_string());
        // 클래스는 담는 함수가 아니다. 겹치면 가장 좁은 것
        assert_eq!((at(4), at(8), at(13), at(20), at(21)), (Some(".save".into()), None, Some("inner".into()), Some("run".into()), None));
        let save = idx.holder("a.py", 4).unwrap();
        assert_eq!((idx.end_of(save), idx.owner(save), idx.read_by()["py"].as_str()), (5, "Store", Some("exact")));
        assert!(idx.holder("b.py", 4).is_none());
    }

    /// 줄이 하나도 없는 표(시험이 없는 저장소의 file_test 등)도 첫 열을 읽을 수 있어야 한다.
    #[test]
    fn empty_table_still_has_columns() {
        let t = table(&crate::xref::csr::<4>(2, Vec::new()));
        for col in 0..4 {
            assert!(t.cols[col][t.range(1)].is_empty());
        }
    }
}
