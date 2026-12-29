//! 모듈 언어(OCaml — Conf.module_scopes)의 부름 풀이: extract/ml.rs 가 남긴 모듈 표와 길을 파일을 넘어 따라간다.
//!
//! 이름을 찾는 차례는 언어의 것 그대로다 — 쓴 자리까지 연 모듈을 안쪽부터, 그다음 이 파일이 묶은 것, 그다음(모듈 이름이면) 다른 파일(foo.ml ↔ Foo).
//! struct 안에서는 뒤에 적은 것이 앞의 것을 가리므로 뒤에서부터 본다. 찾는 길에 속을 모르는 모듈(저장소 밖 · 일급 모듈 · 펑터 매개변수)을 지나면 확정하지 않는다.

use super::{dir_of, join, FileFacts};
use crate::extract::ml::{MARK, SHOWN};
use crate::extract::Call;
use crate::spec::{Kind, Spec};
use crate::tables::View;
use std::cell::RefCell;
use std::collections::HashMap;

/// 서로 물고 도는 모듈에서 멈추는 깊이
const DEEP: u8 = 24;

/// 연산자만 모아 두는 관례 이름 — 속을 몰라도 이름을 가리지 않는 것으로 본다
const OPERATORS: &[&str] = &["O", "Infix", "Syntax"];

/// 밖의 모듈을 통째로 열면 거기서 왔을 수 있는 흔한 이름
const COMMON: &[&str] = &["abs", "compare", "equal", "hash", "ignore", "max", "min", "neg", "not", "of_int", "of_float", "of_string", "to_string", "return", "bind", "map", "print", "printf", "sprintf", "failwith", "fail", "raise"];

/// 모듈이 있는 곳
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Place {
    /// 파일의 모듈 표에서 그 번호
    At(u32, u32),
    /// 대표 파일이 없는 dune 라이브러리 — 폴더의 파일들이 모듈이다
    Library(String),
}

/// 첫 모듈 이름이 뜻하는 파일
pub(super) enum Unit {
    /// 둘째 = 적힌 자리로 확실한가(아니면 이름만 맞는 하나뿐인 파일)
    File(u32, bool),
    Library(String),
    /// 이름만 맞는 파일이 여럿
    Many(Vec<u32>),
}

/// 찾은 것
#[derive(Clone, Debug)]
enum Hit {
    /// 값 — 파일과 정의 줄(정의가 아닌 이름이면 없음)
    Value(u32, Option<u32>),
    Module(Place),
}

/// 찾기의 답. 둘째 = 확실한가
#[derive(Clone, Debug)]
enum Out<T> {
    Found(T, bool),
    /// 거기에는 없다
    Absent,
    /// 속을 몰라 모른다
    Dark,
}

/// 부름의 답
pub(super) enum Answer {
    /// 이 파일의 것이거나 저장소의 것이 아니다 — 줄이 없다
    Nothing,
    /// 이 파일의 이 줄에 정의한 것이다. 셋째 = 확실한가
    Def(u32, u32, bool),
    /// 이 파일의 모듈에 있을 것이다(그 이름의 정의를 못 집었다)
    In(u32),
    /// 모른다
    Unknown,
}

/// (쓴 파일, 첫 모듈 이름) → 그 모듈과 확실한가
type Units = HashMap<(u32, String), Option<(Place, bool)>>;

pub(super) struct Scopes<'v, 'r> {
    view: &'v View<'r>,
    part: usize,
    found: RefCell<HashMap<(Place, bool, String), Out<Hit>>>,
    units: RefCell<Units>,
}

/// 길의 글 하나 — 쓴 자리까지 연 것, 묶을 때까지 연 것, 묶은 것, 모듈 조각들
fn split(path: &str) -> Option<(u32, u32, &str, &str)> {
    let mut p = path.splitn(4, ':');
    Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?, p.next()?))
}

impl<'r> View<'r> {
    /// 모듈 이름 → 파일: 쓴 파일 폴더 → 그 이름의 dune 라이브러리 → 뿌리 · src · lib · bin → 이름만 맞는 파일. 파일은 제 이름으로 자신을 부르지 못한다
    pub(super) fn module_unit(&self, spec: &Spec, from: &str, name: &str) -> Option<Unit> {
        let mut rest = name.chars();
        let first = rest.next()?;
        let small = format!("{}{}", first.to_lowercase(), rest.as_str());
        let ext = spec.conf.exts.first()?;
        let own = self.file(from);
        let here = |dir: &str| [&small, name].into_iter().find_map(|n| self.file(&join(dir, &format!("{n}{ext}")))).filter(|f| Some(*f) != own);
        if let Some(f) = here(dir_of(from)) {
            return Some(Unit::File(f, true));
        }
        if let Some(fam) = self.fam("dune") {
            let common = |d: &str| d.split('/').zip(dir_of(from).split('/')).take_while(|(a, b)| a == b).count();
            let mut dirs: Vec<&str> = self.defs(fam, &small).filter(|d| self.def(*d).kind() == Kind::Class && self.def(*d).container().is_empty()).map(|d| dir_of(self.path(d.file))).collect();
            dirs.dedup();
            let best = dirs.iter().map(|d| common(d)).max();
            dirs.retain(|d| Some(common(d)) == best);
            if let [dir] = dirs[..] {
                return Some(here(dir).map_or_else(|| Unit::Library(dir.to_string()), |f| Unit::File(f, true)));
            }
        }
        if let Some(f) = spec.conf.module.roots.iter().find_map(|r| here(r)) {
            return Some(Unit::File(f, true));
        }
        let wanted = [format!("{small}{ext}"), format!("{name}{ext}")];
        let mut named: Vec<u32> = self.base_files(&wanted[0].to_lowercase()).iter().copied().filter(|f| Some(*f) != own && wanted.iter().any(|w| self.path(*f).rsplit('/').next() == Some(w))).collect();
        match named.len() {
            0 => None,
            1 => named.pop().map(|f| Unit::File(f, false)),
            _ => Some(Unit::Many(named)),
        }
    }
}

impl<'v, 'r> Scopes<'v, 'r> {
    /// 이 파일이 모듈 언어로 읽혔으면
    pub(super) fn new(view: &'v View<'r>, file: &FileFacts, part: usize) -> Option<Self> {
        (file.facts.parts[part].fields.first()?.0 == MARK).then(|| Scopes { view, part, found: RefCell::default(), units: RefCell::default() })
    }

    fn table(&self, file: u32) -> Option<&'r [(String, String, String)]> {
        // .ml 은 한 언어로만 읽혀 몫이 하나다
        let part = if file == self.view.me() { self.part } else { 0 };
        Some(self.view.fields_of(file, part)).filter(|t| t.first().is_some_and(|f| f.0 == MARK))
    }

    fn node(&self, file: u32, node: u32) -> &'r str {
        self.table(file).and_then(|t| t.get(node as usize + 1)).map_or("?", |f| f.2.as_str())
    }

    /// 연 것 at → (앞의 연 것, 모듈, 식 안에서만 열었는가)
    fn opened(&self, file: u32, at: u32) -> Option<(u32, u32, bool)> {
        let t = self.table(file)?;
        let nodes: usize = t[0].1.parse().ok()?;
        let mut w = t.get(nodes + at as usize)?.2.split(' ');
        Some((w.next()?.parse().ok()?, w.next()?.parse().ok()?, w.next().is_some()))
    }

    fn unit(&self, spec: &Spec, file: u32, name: &str) -> Option<(Place, bool)> {
        if let Some(u) = self.units.borrow().get(&(file, name.to_string())) {
            return u.clone();
        }
        let u = match self.view.module_unit(spec, self.view.path(file), name) {
            Some(Unit::File(f, sure)) => Some((Place::At(f, 0), sure)),
            Some(Unit::Library(d)) => Some((Place::Library(d), true)),
            _ => None,
        };
        self.units.borrow_mut().insert((file, name.to_string()), u.clone());
        u
    }

    /// 길이 가리키는 모듈
    fn path(&self, spec: &Spec, file: u32, path: &str, deep: u8) -> Out<Place> {
        self.path_after(spec, file, path, 0, deep)
    }

    /// 길이 가리키는 모듈 — 첫 모듈 이름의 후보를 가까운 것부터 skip 개 건너뛰고(후보가 더 없으면 Dark)
    fn path_after(&self, spec: &Spec, file: u32, path: &str, skip: usize, deep: u8) -> Out<Place> {
        let Some((start, stop, bound, segs)) = split(path) else { return Out::Dark };
        let mut segs = segs.split('.');
        let Some(head) = segs.next() else { return Out::Dark };
        let mut place = match self.head(spec, file, (start, stop, bound), head, skip, deep) {
            Out::Found(p, sure) => (p, sure),
            other => return other,
        };
        for s in segs {
            place = match self.find(spec, &place.0, true, s, deep) {
                Out::Found(Hit::Module(p), sure) => (p, sure && place.1),
                Out::Absent => return Out::Absent,
                _ => return Out::Dark,
            };
        }
        Out::Found(place.0, place.1)
    }

    fn head(&self, spec: &Spec, file: u32, (start, stop, bound): (u32, u32, &str), name: &str, skip: usize, deep: u8) -> Out<Place> {
        let (mut at, mut skip) = (start, skip);
        while at != stop && at != 0 {
            let Some((up, node, _)) = self.opened(file, at) else { break };
            if let Out::Found(Hit::Module(p), sure) = self.find(spec, &Place::At(file, node), true, name, deep) {
                if skip == 0 {
                    return Out::Found(p, sure);
                }
                skip -= 1;
            }
            at = up;
        }
        if skip > 0 {
            return Out::Dark;
        }
        if let Ok(node) = bound.parse() {
            return Out::Found(Place::At(file, node), true);
        }
        self.unit(spec, file, name).map_or(Out::Dark, |(p, sure)| Out::Found(p, sure))
    }

    /// 모듈 place 안의 이름(module = 모듈 이름인가)
    fn find(&self, spec: &Spec, place: &Place, module: bool, name: &str, deep: u8) -> Out<Hit> {
        if deep >= DEEP {
            return Out::Dark;
        }
        let (file, node) = match place {
            Place::At(f, n) => (*f, *n),
            Place::Library(dir) => {
                let Some(ext) = spec.conf.exts.first().filter(|_| module) else { return Out::Absent };
                let mut c = name.chars();
                let small = c.next().map(|x| format!("{}{}", x.to_lowercase(), c.as_str())).unwrap_or_default();
                return self.view.file(&join(dir, &format!("{small}{ext}"))).map_or(Out::Dark, |f| Out::Found(Hit::Module(Place::At(f, 0)), true));
            }
        };
        let key = (place.clone(), module, name.to_string());
        if let Some(o) = self.found.borrow().get(&key) {
            return o.clone();
        }
        let out = if module && node == 0 && self.hidden(file, name) { Out::Absent } else { self.look(spec, file, self.node(file, node), module, name, deep + 1) };
        self.found.borrow_mut().insert(key, out.clone());
        out
    }

    /// 다른 파일의 맨 위 모듈인데 그 파일의 서명(.mli)이 내놓지 않은 이름인가 — 밖에서 그 이름을 쓰면 다른 데서 온 것이다
    fn hidden(&self, file: u32, name: &str) -> bool {
        file != self.view.me()
            && self.view.file(&format!("{}i", self.view.path(file))).and_then(|i| self.view.fields_of(i, 0).first()).is_some_and(|(mark, more, names)| mark == SHOWN && more.is_empty() && !names.split(' ').any(|n| n == name))
    }

    fn look(&self, spec: &Spec, file: u32, text: &str, module: bool, name: &str, deep: u8) -> Out<Hit> {
        let (kind, rest) = text.split_once(' ').unwrap_or((text, ""));
        match kind {
            "S" => {
                // 적어 둔 이름을 뒤에서 모르는 것의 include 가 다시 가리는 일은 흔한 이름(펑터가 만드는 compare · to_string)에서만 의심한다
                let (mut dark, common) = (false, !module && COMMON.contains(&name));
                // 펑터의 결과에서는 서명이 내놓은 이름만 보인다 — 몸 안의 도우미일 수 있으니, 앞에 적은 같은 이름이 있으면 그것을 짐작으로 고른다
                let mut made: Option<(Hit, bool)> = None;
                for item in rest.rsplit(' ') {
                    if let Some(node) = item.strip_prefix('i') {
                        let Ok(node) = node.parse() else { continue };
                        match self.find(spec, &Place::At(file, node), module, name, deep) {
                            Out::Found(h, sure) if made.is_none() && !module && self.applied(spec, file, node) => made = Some((h, sure && !(dark && common))),
                            Out::Found(h, sure) => return Out::Found(h, sure && made.is_none() && !(dark && common)),
                            Out::Absent => {}
                            Out::Dark => dark = true,
                        }
                    } else if let Some((n, at)) = item.strip_prefix(if module { 'm' } else { 'v' }).and_then(|i| i.split_once('=')) {
                        if n == name {
                            let at = at.parse().ok();
                            return match at.filter(|_| module) {
                                Some(node) => Out::Found(Hit::Module(Place::At(file, node)), true),
                                None => Out::Found(Hit::Value(file, at), made.is_none() && !(dark && common)),
                            };
                        }
                    }
                }
                match made {
                    Some((h, sure)) => Out::Found(h, sure),
                    None if dark => Out::Dark,
                    None => Out::Absent,
                }
            }
            "A" => match self.path(spec, file, rest, deep) {
                Out::Found(p, sure) => match self.find(spec, &p, module, name, deep) {
                    Out::Found(h, s) => Out::Found(h, s && sure),
                    other => other,
                },
                _ => Out::Dark,
            },
            "P" => match rest.parse().ok().and_then(|f| self.body(spec, Place::At(file, f), deep)) {
                Some((p, sure)) => match self.find(spec, &p, module, name, deep) {
                    Out::Found(h, s) => Out::Found(h, s && sure),
                    other => other,
                },
                None => Out::Dark,
            },
            _ => Out::Dark,
        }
    }

    /// 펑터의 몸
    fn body(&self, spec: &Spec, functor: Place, deep: u8) -> Option<(Place, bool)> {
        if deep >= DEEP {
            return None;
        }
        let Place::At(file, node) = functor else { return None };
        let (kind, rest) = self.node(file, node).split_once(' ')?;
        match kind {
            "F" => Some((Place::At(file, rest.parse().ok()?), true)),
            "A" => match self.path(spec, file, rest, deep + 1) {
                Out::Found(p, sure) => self.body(spec, p, deep + 1).map(|(b, s)| (b, s && sure)),
                _ => None,
            },
            // 인자를 하나씩 주는 펑터 — F (A) (B)
            "P" => {
                let (inner, sure) = self.body(spec, Place::At(file, rest.parse().ok()?), deep + 1)?;
                self.body(spec, inner, deep + 1).map(|(b, s)| (b, s && sure))
            }
            _ => None,
        }
    }

    /// 펑터를 불러 만든 모듈인가(다른 이름은 따라간다)
    fn applied(&self, spec: &Spec, file: u32, node: u32) -> bool {
        let mut at = Place::At(file, node);
        for _ in 0..DEEP {
            let Place::At(file, node) = at else { return false };
            at = match self.node(file, node).split_once(' ') {
                Some(("P", _)) => return true,
                Some(("A", path)) => match self.path(spec, file, path, 1) {
                    Out::Found(p, _) => p,
                    _ => return false,
                },
                _ => return false,
            };
        }
        false
    }

    /// 다른 이름 · 펑터를 부른 것을 벗겨 정말 글이 적힌 모듈로 — 그 이름의 정의를 못 집어도 어느 파일인지는 안다
    fn behind(&self, spec: &Spec, place: Place) -> Place {
        let mut place = place;
        for _ in 0..DEEP {
            let Place::At(file, node) = place else { break };
            let next = match self.node(file, node).split_once(' ') {
                Some(("A", path)) => match self.path(spec, file, path, 1) {
                    Out::Found(p, _) => Some(p),
                    _ => None,
                },
                Some(("P", functor)) => functor.parse().ok().and_then(|f| self.body(spec, Place::At(file, f), 1)).map(|b| b.0),
                _ => None,
            };
            let Some(next) = next else { break };
            place = next;
        }
        place
    }

    /// 펑터 매개변수로 부른 모듈들(부름의 첫 모듈 이름, 매개변수 이름) — 무엇을 넘기는지 모르니 이름이 같은 파일로 짐작한다. 매개변수에 붙인 다른 이름(`module D = Disk`)도 따라간다
    pub(super) fn params(&self, calls: &[Call]) -> Vec<(String, String)> {
        let me = self.view.me();
        let of = |c: &Call| {
            let (path, _) = c.made.as_deref()?.rsplit_once(':')?;
            let (_, _, mut bound, segs) = split(path)?;
            let called = segs.split('.').next().filter(|s| !s.is_empty())?;
            let mut name = called;
            for _ in 0..DEEP {
                match self.node(me, bound.parse().ok()?).split_once(' ') {
                    Some(("A", path)) => {
                        let (_, _, next, segs) = split(path).filter(|p| !p.3.contains('.'))?;
                        (bound, name) = (next, segs);
                    }
                    None if self.node(me, bound.parse().ok()?) == "p" => return Some((called.to_string(), name.to_string())),
                    _ => return None,
                }
            }
            None
        };
        let mut out: Vec<(String, String)> = calls.iter().filter_map(of).collect();
        out.sort();
        out.dedup();
        out
    }

    /// 부름 하나
    pub(super) fn call(&self, spec: &Spec, c: &Call) -> Answer {
        let me = self.view.me();
        let Some((path, name)) = c.made.as_deref().and_then(|m| m.rsplit_once(':')) else { return Answer::Unknown };
        let Some((start, stop, bound, segs)) = split(path) else { return Answer::Unknown };
        let def = |f: u32, line: u32, sure: bool| if f == me { Answer::Nothing } else { Answer::Def(f, line, sure) };
        if !segs.is_empty() {
            // 먼저 잡힌 모듈에 그 값이 없으면 .mli 가 감춘 모듈이거나 값이 만들어지는 것이다 — 다음 후보에 있으면 짐작으로
            let mut first = None;
            for skip in 0..4 {
                let (p, sure) = match self.path_after(spec, me, path, skip, 0) {
                    Out::Found(p, sure) => (p, sure),
                    Out::Absent => continue,
                    Out::Dark => break,
                };
                match self.find(spec, &p, false, name, 0) {
                    Out::Found(Hit::Value(f, Some(at)), s) => return def(f, at, s && sure && skip == 0),
                    Out::Found(Hit::Value(f, None), _) if f != me => return Answer::In(f),
                    out => {
                        first.get_or_insert(p);
                        if !matches!(out, Out::Absent) {
                            break;
                        }
                    }
                }
            }
            return match first.map(|p| self.behind(spec, p)) {
                Some(Place::At(f, _)) if f != me => Answer::In(f),
                Some(Place::At(_, node)) if self.node(me, node) != "p" => Answer::Nothing,
                _ => Answer::Unknown,
            };
        }
        // 한정어 없는 이름 — 안쪽에서 연 것부터
        let (mut at, mut dark) = (start, false);
        while at != stop && at != 0 {
            let Some((up, node, here)) = self.opened(me, at) else { return Answer::Unknown };
            match self.find(spec, &Place::At(me, node), false, name, 0) {
                Out::Found(Hit::Value(f, Some(d)), sure) => return def(f, d, sure && !dark),
                Out::Found(..) => return Answer::Unknown,
                Out::Absent => {}
                Out::Dark => dark |= !self.harmless(me, node, name, here),
            }
            at = up;
        }
        match bound {
            "" if dark || start != 0 => Answer::Unknown,
            _ => Answer::Nothing,
        }
    }

    /// 속을 모르는 모듈을 열었어도 그 이름이 거기서 왔다고 볼 까닭이 없는가 — 파일에서 통째로 연 것은 흔한 이름만, 식 안에서만 연 것은 연산자 모듈이 아니면 늘 의심한다
    fn harmless(&self, file: u32, node: u32, name: &str, here: bool) -> bool {
        let last = self.node(file, node).rsplit(['.', ':']).next().unwrap_or("");
        !COMMON.contains(&name) && (!here || OPERATORS.contains(&last))
    }
}
