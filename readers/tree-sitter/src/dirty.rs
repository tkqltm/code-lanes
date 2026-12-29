//! 바뀐 파일의 옛 · 새 사실 → 더러워진 열쇠(tables.rs 의 Key). 열쇠를 읽었다고 적은 파일만 다시 푼다(incr.rs).
//!
//! 견주는 것은 해시가 아니라 서명 바이트다 — 바뀐 파일은 옛 · 새 사실이 다 있다. 서명에 드는 칸은 남의 파일을 읽는 좁은 형
//! (Shape · DefView · vars_of)과 찾기 표(Tables::add)가 내보이는 것과 같아야 한다. 뽑은 것의 구조는 `..` 없이 풀어 써,
//! 칸이 늘면 컴파일러가 여기를 고치게 한다.

use crate::extract::{Def, Facts, Import, Part};
use crate::resolve::{dir_of, FileFacts};
use crate::spec::{Kind, Spec};
use crate::tables::{base_key, global_key, globals, package_key, qualified_key, Key};
use std::collections::{BTreeMap, HashMap};

/// 더러워진 열쇠 모음. mute 의 비트가 선 갈래는 버린다(시험에서 끈 열쇠가 정말 쓰이는지 볼 때)
pub(crate) struct Dirty {
    keys: Vec<u32>,
    mute: u32,
    sorted: bool,
}

impl Dirty {
    pub(crate) fn new(mute: u32) -> Dirty {
        Dirty { keys: Vec::new(), mute, sorted: true }
    }

    pub(crate) fn add(&mut self, key: Key) {
        self.push(key.kind(), key.id());
    }

    fn push(&mut self, kind: u8, id: u32) {
        if self.mute & (1 << kind) == 0 {
            self.keys.push(id);
            self.sorted = false;
        }
    }

    /// 정렬 · 겹침 없는 목록
    pub(crate) fn keys(&mut self) -> &[u32] {
        if !self.sorted {
            self.keys.sort_unstable();
            self.keys.dedup();
            self.sorted = true;
        }
        &self.keys
    }
}

/// 둘 다 정렬된 목록에 같은 것이 있는가 — 짧은 쪽을 돌며 긴 쪽에서 이진 찾기
pub(crate) fn hits(a: &[u32], b: &[u32]) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.iter().any(|k| long.binary_search(k).is_ok())
}

/// 서명 바이트 — 길이를 앞에 적어 칸의 경계가 섞이지 않게
#[derive(Default)]
struct Sig(Vec<u8>);

impl Sig {
    fn num(&mut self, n: usize) {
        self.0.extend_from_slice(&(n as u32).to_le_bytes());
    }
    fn byte(&mut self, b: u8) {
        self.0.push(b);
    }
    fn text(&mut self, s: &str) {
        self.num(s.len());
        self.0.extend_from_slice(s.as_bytes());
    }
    fn opt(&mut self, s: Option<&str>) {
        self.byte(u8::from(s.is_some()));
        self.text(s.unwrap_or(""));
    }
    fn texts(&mut self, v: &[String]) {
        self.num(v.len());
        v.iter().for_each(|s| self.text(s));
    }
    /// 정의의 줄 아닌 칸(이름 빼고) — 꼴과 Def 열쇠가 함께 쓴다
    fn def(&mut self, d: &Def) {
        let Def { name: _, kind, line: _, end: _, container, bases, bases_full, top, arity, broken: _, layout, data, renaming, ret, single, twin, listed: _ } = d;
        self.byte(*kind as u8);
        self.text(container);
        self.texts(bases);
        self.texts(bases_full);
        self.byte(u8::from(*top));
        self.byte(u8::from(arity.is_some()));
        let (lo, hi) = arity.unwrap_or_default();
        self.num(usize::from(lo));
        self.num(usize::from(hi));
        self.num(layout.len());
        for (name, data) in layout {
            self.text(name);
            self.byte(u8::from(*data));
        }
        self.byte(u8::from(*data));
        self.opt(renaming.as_deref());
        self.opt(ret.as_deref());
        self.byte(u8::from(*single));
        self.byte(u8::from(*twin));
    }
}

/// 남의 파일이 읽을 수 있는 꼴(Shape) — 부름 · vars · 정의 줄 · 끝 줄은 없다.
/// 가져오기 · 다시 대입의 줄은 둘을 합친 줄 모음 안 순위로 넣는다(한 줄인가 · 어느 것이 앞인가만 남는다)
pub(crate) fn shape_sig(f: &FileFacts) -> Vec<u8> {
    // gwt 는 표가 아니라 보이는 범위를 바꾼다 — 달라지면 Incr::compare 가 통째로 다시 푼다. alias 는 가져오기 글의 뜻만 바꾼다 — 거기서 가져오기를 모두 다시 푼다.
    // path_only 는 따로 둔 열쇠(Key::PathOnly)다. unread 는 남의 파일에서 읽지 않는다 — 어느 표에 드는가만 바꾸고, 그것은 contrib 의 Dir 서명과 Incr::compare 가 안다
    let Facts { parts, errors: _, manifest, gwt: _, alias: _, skipped: _, path_only: _, unread: _ } = &f.facts;
    let mut lines: Vec<u32> = parts.iter().flat_map(|p| p.imports.iter().map(|i| i.line).chain(p.rebinds.iter().map(|r| r.1))).collect();
    lines.sort_unstable();
    lines.dedup();
    let rank = |l: u32| lines.binary_search(&l).unwrap_or_default();
    let mut s = Sig::default();
    s.opt(manifest.as_deref());
    s.num(parts.len());
    for part in parts {
        let Part { lang, defs, calls: _, imports, package, package_text, bind, vars: _, fields: _, file_class, rebinds, narrowed: _, listed_defs: _ } = part;
        s.num(*lang);
        s.opt(package.as_deref());
        s.byte(u8::from(*package_text));
        s.opt(bind.as_deref());
        s.opt(file_class.as_deref());
        // fields 가운데 찾기 표에 드는 것은 전역 이름뿐이다 — 이것만 달라져도 표를 고쳐야 한다
        s.num(globals(part).count());
        globals(part).for_each(|name| s.text(name));
        s.num(defs.len());
        for d in defs {
            s.text(&d.name);
            s.def(d);
        }
        s.num(imports.len());
        for i in imports {
            let Import { line, path, module, alias, items, renamed, export, tail, lazy, arm, types: _ } = i; // types 는 제 줄의 종류와 고를 확장자만 가른다 — 고른 파일이 달라지면 Res 로 안다
            s.num(rank(*line));
            s.opt(path.as_deref());
            s.opt(module.as_deref());
            s.opt(alias.as_deref());
            s.texts(items);
            s.num(renamed.len());
            for (a, b) in renamed {
                s.text(a);
                s.text(b);
            }
            s.byte(u8::from(*export));
            s.byte(u8::from(*tail));
            s.byte(*lazy as u8);
            s.byte(*arm as u8);
        }
        s.num(rebinds.len());
        for (name, line, branch) in rebinds {
            s.text(name);
            s.num(rank(*line));
            s.byte(u8::from(*branch));
        }
    }
    s.0
}

/// 남의 파일의 vars(vars_of) · fields(fields_of) — 몫마다 (언어, vars, fields)
pub(crate) fn vars_sig(f: &FileFacts) -> Vec<u8> {
    let mut s = Sig::default();
    s.num(f.facts.parts.len());
    for part in &f.facts.parts {
        s.num(part.lang);
        s.num(part.vars.len());
        for (n, t) in &part.vars {
            s.text(n);
            s.text(t);
        }
        s.num(part.fields.len());
        for (o, n, t) in &part.fields {
            s.text(o);
            s.text(n);
            s.text(t);
        }
    }
    s.0
}

/// (무리, 이름 열쇠) → 파일 안 그 이름 정의들(몫 · 정의 차례)
fn by_name<'f>(specs: &'f [Spec], f: &'f Facts) -> BTreeMap<(&'f str, String), Vec<(&'f Part, &'f Def)>> {
    let mut out: BTreeMap<(&str, String), Vec<(&Part, &Def)>> = BTreeMap::new();
    for part in &f.parts {
        let spec = &specs[part.lang];
        for d in &part.defs {
            out.entry((spec.family(), spec.key(&d.name))).or_default().push((part, d));
        }
    }
    out
}

/// 옮겨 갔거나 없어진 정의의 옛 줄 — 같은 (무리, 이름)의 몇째끼리 짝지어, 줄이 다르거나 짝이 없으면
pub(crate) fn moved_lines(specs: &[Spec], old: &Facts, new: &Facts) -> Vec<u32> {
    let new = by_name(specs, new);
    let mut out = Vec::new();
    for (key, defs) in by_name(specs, old) {
        let next = new.get(&key);
        for (i, (_, d)) in defs.iter().enumerate() {
            if next.and_then(|v| v.get(i)).is_none_or(|(_, n)| n.line != d.line) {
                out.push(d.line);
            }
        }
    }
    out
}

/// 파일 하나가 찾기 표에 내는 몫 — 열쇠마다 (갈래, 서명). Tables::add 와 같은 열쇠 도움 함수를 쓴다.
/// 저장소 전체에서 배우는 것(Fam · Exports · PkgTail · Prefixes)은 여기 없다 — 표를 고친 앞뒤를 견준다(Tables::dirty_since)
#[derive(Default)]
pub(crate) struct Contrib(HashMap<u32, (u8, Vec<u8>)>);

impl Contrib {
    /// 같은 열쇠의 서명은 넣은 차례(몫 · 정의 차례)로 잇는다
    fn put(&mut self, key: Key, sig: &[u8]) {
        self.0.entry(key.id()).or_insert_with(|| (key.kind(), Vec::new())).1.extend_from_slice(sig);
    }

    #[cfg(test)]
    pub(crate) fn has(&self, key: Key) -> bool {
        self.0.contains_key(&key.id())
    }
}

pub(crate) fn contrib(specs: &[Spec], f: &FileFacts) -> Contrib {
    let mut out = Contrib::default();
    if f.path.is_empty() {
        return out;
    }
    // 경로만 아는 파일은 by_path 에만, 읽지 않는 파일은 unread 에만 든다 — file() · unread_file() 이 읽는 Dir 만.
    // 읽는 파일이 되면 dirs 에도 들어 서명이 달라진다
    out.put(Key::Dir(dir_of(&f.path)), &[u8::from(f.facts.path_only), u8::from(f.facts.unread)]);
    if f.facts.path_only {
        return out;
    }
    out.put(Key::Base(&base_key(&f.path)), &[]);
    if let Some(name) = &f.facts.manifest {
        out.put(Key::Pkg(name), &[]);
    }
    // 같은 이름끼리의 줄 순위 — 한 줄에 둘인가 · 어느 것이 앞인가(몫이 둘이어도 파일 전체에서)
    let mut lines: HashMap<(&str, String), Vec<u32>> = HashMap::new();
    for part in &f.facts.parts {
        let spec = &specs[part.lang];
        for d in &part.defs {
            lines.entry((spec.family(), spec.key(&d.name))).or_default().push(d.line);
        }
    }
    lines.values_mut().for_each(|v| {
        v.sort_unstable();
        v.dedup();
    });
    for part in &f.facts.parts {
        let spec = &specs[part.lang];
        let (fam, pkg) = (spec.family(), part.package.as_deref());
        out.put(Key::Package(fam, &package_key(spec, pkg, &f.path)), &[]);
        if let Some(p) = pkg {
            out.put(Key::Module(fam, &spec.key(p)), &[1]);
        }
        for name in globals(part) {
            out.put(Key::Module(fam, &global_key(spec, name)), &[]);
        }
        for d in &part.defs {
            let name = spec.key(&d.name);
            let mut s = Sig::default();
            s.num(part.lang);
            s.def(d);
            s.opt(pkg);
            s.byte(u8::from(d.container.is_empty() || part.file_class.as_deref() == Some(d.container.as_str())));
            s.num(lines[&(fam, name.clone())].binary_search(&d.line).unwrap_or_default());
            out.put(Key::Def(fam, &name), &s.0);
            if d.kind.holds() {
                out.put(Key::Holder(fam, &name), &[]);
                out.put(Key::Module(fam, &qualified_key(spec, pkg, d)), &[u8::from(d.kind == Kind::Module)]);
            }
        }
    }
    out
}

/// 한쪽에만 있거나 서명이 다른 열쇠를 더럽힌다
pub(crate) fn changed_keys(old: &Contrib, new: &Contrib, into: &mut Dirty) {
    for (id, (kind, sig)) in &old.0 {
        if new.0.get(id).is_none_or(|(_, s)| s != sig) {
            into.push(*kind, *id);
        }
    }
    for (id, (kind, _)) in &new.0 {
        if !old.0.contains_key(id) {
            into.push(*kind, *id);
        }
    }
}
