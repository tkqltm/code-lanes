//! 타입으로 증명하기(Conf.prove) — 받는 쪽의 뿌리(extract/typed.rs 가 Call.made 에 적은 글)에서 시작해, 적어 둔 타입 · 필드 타입 · 반환형을 따라
//! 부름의 과녁을 하나로 정한다. 컴파일러처럼 다 풀지는 않는다: 이름이 어느 클래스인지 · 부모가 모두 무엇인지 하나라도 모르면 증명하지 않고 옛 길의 줄을 그대로 둔다.
//!
//! 방식: typed-new(만들기) · typed-self(자기 · 부모의 것) · typed-recv(적어 둔 타입의 변수 · 필드) · typed-static(타입 이름) · typed-chain(부름 결과의 타입) ·
//! typed-func(같은 꾸러미 · 모듈의 함수). lang.json grades 에서 EXTRACTED 로 올린 방식만 쓴다.
//!
//! 타입 이름 풀기(find_type): 안에 둔 타입 → 가져온 이름 → 같은 꾸러미 → 통째로 연 꾸러미. 언어마다 차례가 다르다(ProveRule.types).
//! 멤버 찾기(lookup): 그 클래스에 직접 적은 것 → 부모. 부모 가운데 하나라도 저장소 밖이면, 밖의 것이 먼저일 수 있는 자리에서는 멈춘다.
//! 인자 수로도 하나로 안 갈리는 겹이름은 한 파일 안의 것일 때만 정의 줄을 비워 파일까지만 가리킨다.

use super::{arity_fit, mod_segs, msep_of, Row, View};
use crate::extract::{Call, Part};
use crate::spec::{Kind, ProveRule, Spec};
use crate::tables::{DefRef, Fam};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

/// 부름의 받는 쪽 변수가 만든 값 대입으로 안 타입(new-assign 이 쓰는 것) — prove 언어는 Call.made 를 받는 쪽 글로 쓰니 그 가운데 `:T` 만
pub(super) fn built<'c>(spec: &Spec, c: &'c Call) -> Option<&'c str> {
    let made = c.made.as_deref()?;
    if spec.conf.prove.is_none() {
        return Some(made);
    }
    made.split('^').next()?.strip_prefix(':')
}

/// 클래스 하나 — 여러 파일에 나눠 적었으면(C# partial) 정의가 여럿
pub(super) struct Cls {
    unit: String,
    /// 담는 곳부터 이름까지(열쇠)
    path: Vec<String>,
    defs: Vec<DefRef>,
    /// Scala: `object` 쪽인가 — 같은 이름의 class 와 object 는 다른 값이다. 다른 언어는 늘 거짓
    obj: bool,
}

impl Cls {
    /// 한 클래스를 다른 것과 가르는 글
    fn id(&self) -> String {
        format!("{}|{}|{}", self.unit, self.path.join("."), self.obj)
    }
}

/// 타입 이름을 푸는 자리: 파일 · 몫 · 둘러싼 클래스
#[derive(Clone)]
struct Place {
    file: u32,
    part: usize,
    path: Vec<String>,
    /// Scala: 가장 안쪽 클래스가 `object` 인가 — 모르면 None
    obj: Option<bool>,
}

/// 부름이 바라는 꼴 — 인자 수, 타입 인자를 적었는가(C# `M<T>(x)` 는 타입 매개변수가 있는 겹이름만)
#[derive(Clone, Copy, Default)]
struct Want {
    arity: Option<u16>,
    generic: bool,
}

/// 멤버 찾기의 답
enum Look {
    Found(Vec<DefRef>),
    /// 저장소 안 부모까지 다 보았는데 없다
    Missing,
    /// 저장소 밖 부모 · 못 푼 이름이 있어 모른다
    Unknown,
}

/// 받는 쪽의 타입
#[derive(Clone)]
enum Recv {
    /// 값
    Value(Rc<Cls>),
    /// 타입 이름 자체
    Static(Rc<Cls>),
    /// 부모부터(super)
    Super(Rc<Cls>),
}

/// 부름 하나를 푼 것
#[derive(Clone)]
struct Hit {
    defs: Vec<DefRef>,
    /// 부름의 값의 타입(만들기면 그 클래스)
    value: Option<Rc<Cls>>,
    how: &'static str,
}

/// 바로 위 부모들과 모두 풀렸는가
type Parents = (Vec<Rc<Cls>>, bool);

struct Prover<'v, 'r> {
    v: &'v View<'r>,
    spec: &'v Spec,
    rule: &'v ProveRule,
    fam: &'r Fam,
    part: &'v Part,
    pi: usize,
    fi: u32,
    /// (파일, 몫, 둘러싼 클래스, 쓴 이름) → 타입
    types: HashMap<(u32, usize, String, String), Option<Rc<Cls>>>,
    hits: Vec<Option<Option<Rc<Hit>>>>,
    /// 클래스(단위 + 이름) → 그 부모들
    ups: HashMap<String, Rc<Parents>>,
    /// Dart: 파일 → 통째로 연 파일들(다시 내보낸 것까지)과 거기서 보이는 이름
    opened: HashMap<(u32, usize), Rc<Seen>>,
}

/// Kotlin 여러 판 저장소의 공통 소스 폴더(`src/commonMain/` · `src/commonTest/`)에 든 파일인가
fn common_set(path: &str) -> bool {
    path.split('/').zip(path.split('/').skip(1)).any(|(a, b)| a == "src" && b.starts_with("common"))
}

/// 소스 폴더(`…/src/`) 앞 — 한 저장소에 모듈이 여럿이면 이것이 다른 파일은 서로 안 보일 수 있다
fn src_root(path: &str) -> &str {
    path.find("/src/").map_or("", |i| &path[..i])
}

fn upper(s: &str) -> bool {
    s.trim_start_matches('_').starts_with(char::is_uppercase)
}

impl<'r> View<'r> {
    /// prove: 부름마다 증명해 보고, 증명됐으면 그 부름의 확정이 아닌 옛 줄을 새 줄로 바꾼다. 이미 확정인 줄은 건드리지 않는다
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prove_rows(&self, spec: &Spec, fam: &'r Fam, pi: usize, part: &Part, spans: &[usize], moved: &BTreeSet<usize>, out: Vec<Row>, fi: u32, path: &str) -> Vec<Row> {
        let Some(rule) = &spec.conf.prove else { return out };
        let mut decls = (rule.types == "zig").then(|| super::prove_decl::Decls::new(self, spec, fam, part, fi));
        let mut p = Prover { v: self, spec, rule, fam, part, pi, fi, types: HashMap::new(), hits: vec![None; part.calls.len()], ups: HashMap::new(), opened: HashMap::new() };
        let mut next: Vec<Row> = Vec::with_capacity(out.len());
        next.extend(out[..spans[0]].iter().cloned());
        for (ci, c) in part.calls.iter().enumerate() {
            let old = &out[spans[ci]..spans[ci + 1]];
            let sure = old.iter().any(|r| r.grade == "EXTRACTED");
            let hit = match &mut decls {
                Some(d) => match d.hit(ci) {
                    Some(super::prove_decl::Found::Std) => {
                        next.extend(old.iter().filter(|r| r.grade == "EXTRACTED").cloned());
                        continue;
                    }
                    Some(super::prove_decl::Found::Def(d, how)) => Some(Rc::new(Hit { defs: vec![d], value: None, how })),
                    None => None,
                },
                None => p.hit(ci, 0),
            };
            let hit = hit.filter(|h| !h.defs.is_empty() && spec.grade(h.how) == "EXTRACTED");
            let Some(hit) = hit.filter(|h| !sure || p.corrects(old, h, c, moved.contains(&ci))) else {
                next.extend(old.iter().cloned());
                continue;
            };
            let d = hit.defs[0];
            // 같은 파일 안의 것은 지도 줄이 아니다 — 다른 파일을 가리키던 짐작은 틀린 것이라 뺀다
            if d.file == fi {
                continue;
            }
            let defline = (hit.defs.len() == 1).then(|| self.def_line(d));
            next.push(Row { from: path.into(), line: c.line, to: self.path(d.file).into(), name: c.name.replace(crate::extract::DOT, "."), kind: "call", defline, strategy: hit.how, grade: "EXTRACTED" });
        }
        next.extend(out[spans[part.calls.len()]..].iter().cloned());
        next
    }
}

impl<'r> Prover<'_, 'r> {
    /// 이미 확정인 줄을 바로잡을 것인가 — 옛 길은 겹이름을 안 가르기도 한다: 같은 파일의 다른 정의를 증명했거나, 옛 과녁이 이 부름의 인자 수를 받지 않을 때만.
    /// moved = 옛 길이 처음 고른 것은 인자 수를 받지 않아 수가 맞는 첫 겹이름으로 옮긴 줄 — 수만 본 것이라 증명한 쪽(여럿이면 줄을 비움)을 믿는다
    fn corrects(&self, old: &[Row], hit: &Hit, c: &Call, moved: bool) -> bool {
        let (d, [r]) = (hit.defs[0], old) else { return false };
        // 받는 쪽이 적어 둔 타입의 변수 · 필드인데 옛 길은 같은 이름의 타입으로 보았다(C# `ITraceWriter TraceWriter`)
        if hit.how == "typed-recv" && r.to != self.v.path(d.file) && d.file != self.fi {
            return true;
        }
        // PHP `new Expr\Error()` — 옛 길은 끝 이름만 보고 가져온 Error 로 보았다
        if hit.how == "typed-new" && self.rule.types == "php" && c.made.as_deref().is_some_and(|m| m.starts_with('#')) && r.to != self.v.path(d.file) {
            return true;
        }
        if moved && d.file != self.fi {
            return true;
        }
        if d.file == self.fi || hit.defs.iter().any(|d| r.defline == Some(self.v.def_line(*d)) && r.to == self.v.path(d.file)) {
            return false;
        }
        hit.defs.len() == 1 && r.to == self.v.path(d.file) && r.defline.is_some()
            || self.v.defs(self.fam, &self.key(&c.name)).any(|o| self.v.path(o.file) == r.to && Some(self.v.def_line(o)) == r.defline && arity_fit(self.v.def(o).arity(), c.arity) == 2)
    }

    fn key(&self, s: &str) -> String {
        self.spec.key(s)
    }

    /// key(s) == k — 글을 새로 만들지 않고
    fn same(&self, s: &str, k: &str) -> bool {
        if self.spec.conf.case_insensitive { self.key(s) == k } else { s == k }
    }

    fn keys(&self, path: &str) -> Vec<String> {
        path.split('.').filter(|x| !x.is_empty()).map(|x| self.key(x)).collect()
    }

    /// 정의가 든 단위 — 이것과 담는 곳 · 이름이 같으면 한 클래스다(꾸러미 · Swift 는 저장소 통째 · Dart 는 파일)
    fn unit(&self, d: DefRef) -> String {
        match self.rule.types.as_str() {
            "swift" => String::new(),
            "dart" => format!("file:{}", d.file),
            _ => self.pkg_of(d.file, d.part as usize),
        }
    }

    fn pkg_of(&self, file: u32, part: usize) -> String {
        self.v.other(file).parts().nth(part).and_then(|p| p.package()).map(|p| self.key(p)).unwrap_or_default()
    }

    fn path_of(&self, d: DefRef) -> Vec<String> {
        let def = self.v.def(d);
        let mut p = self.keys(def.container());
        p.push(self.key(def.name()));
        p
    }

    /// 끝 이름이 last 인 담는 정의 가운데 ok 인 것을 클래스로 — 서로 다른 클래스가 섞이면 None.
    /// generic = 타입 인자를 달고 썼는가(C# `Foo` 와 `Foo<T>` 는 다른 타입)
    fn class_from(&self, last: &str, generic: bool, near: u32, ok: &dyn Fn(DefRef, &[String]) -> bool) -> Option<Option<Rc<Cls>>> {
        let net = self.rule.types == "dotnet";
        let mut found: Vec<(DefRef, Vec<String>, String)> = Vec::new();
        for d in self.v.defs(self.fam, last).filter(|d| self.v.def(*d).kind().holds()) {
            let path = self.path_of(d);
            if ok(d, &path) && (!net || self.v.def(d).twin() == generic) {
                found.push((d, path, self.unit(d)));
            }
        }
        if found.is_empty() {
            return None;
        }
        // 타입 별칭 · 모듈은 클래스가 아니다
        if found.iter().any(|(d, ..)| !matches!(self.v.def(*d).kind(), Kind::Class | Kind::Interface)) {
            return Some(None);
        }
        if found.iter().any(|f| f.1 != found[0].1 || f.2 != found[0].2) {
            return Some(None);
        }
        if !net {
            // 같은 이름 클래스가 여러 파일에 있으면(벌마다 다른 구현 · 사본) 가까운 파일 하나, 못 가리면 모른다
            let files: BTreeSet<u32> = found.iter().map(|f| f.0.file).collect();
            if files.len() > 1 {
                let left = if files.contains(&near) { vec![near] } else { self.v.nearest_copy(files.into_iter().collect(), self.v.path(near)) };
                if left.len() != 1 {
                    return Some(None);
                }
                found.retain(|f| f.0.file == left[0]);
            }
        }
        // Scala: class 와 companion object 는 한 이름의 두 짝이라 함께 둔다. 그 밖에 한 파일에 같은 이름이 둘이면(#if 갈래) 모른다
        if !net && self.rule.types != "scala" && found.len() > 1 {
            return Some(None);
        }
        let (_, path, unit) = found[0].clone();
        let obj = self.rule.types == "scala" && found.iter().all(|f| self.v.def(f.0).twin());
        Some(Some(Rc::new(Cls { unit, path, defs: found.into_iter().map(|f| f.0).collect(), obj })))
    }

    /// 타입 이름을 값 자리에 쓴 것 — Scala 는 `object` 쪽이고 없으면(손으로 적지 않은 짝) 모른다
    fn stat(&self, c: Rc<Cls>) -> Option<Rc<Cls>> {
        if self.rule.types == "scala" { self.side(&c, true) } else { Some(c) }
    }

    /// Scala: 같은 이름의 짝 가운데 한쪽
    fn side(&self, c: &Rc<Cls>, obj: bool) -> Option<Rc<Cls>> {
        c.defs.iter().any(|d| self.v.def(*d).twin() == obj).then(|| Rc::new(Cls { unit: c.unit.clone(), path: c.path.clone(), defs: c.defs.clone(), obj }))
    }

    /// 이 쪽의 정의들
    fn mine<'c>(&'c self, c: &'c Cls) -> impl Iterator<Item = DefRef> + 'c {
        let scala = self.rule.types == "scala";
        c.defs.iter().copied().filter(move |d| !scala || self.v.def(*d).twin() == c.obj)
    }

    /// 타입 글을 클래스로
    fn find_type(&mut self, at: &Place, text: &str) -> Option<Rc<Cls>> {
        let k = (at.file, at.part, at.path.join("."), text.to_string());
        if let Some(t) = self.types.get(&k) {
            return t.clone();
        }
        self.types.insert(k.clone(), None);
        let t = self.find_type_new(at, text);
        self.types.insert(k, t.clone());
        t
    }

    fn find_type_new(&mut self, at: &Place, text: &str) -> Option<Rc<Cls>> {
        let generic = text.ends_with('<');
        let text = text.trim_end_matches('<');
        let absolute = text.starts_with('.');
        let segs: Vec<&str> = text.split('.').filter(|x| !x.is_empty()).collect();
        let (last, outer) = segs.split_last()?;
        if self.rule.types == "php" && text.eq_ignore_ascii_case("self") {
            // 적은 자리를 둘러싼 클래스
            let (c, near) = (at.path.last()?.clone(), at.file);
            return self.class_from(&c, false, near, &|d, p| p == at.path && d.file == near).flatten();
        }
        if self.rule.types == "php" && (absolute || !outer.is_empty()) {
            // PHP: `\A\B` 는 그대로, `A\B` 는 가져온 A 아래나 이 이름공간 아래
            let full = if absolute {
                segs.join(".")
            } else {
                match self.import_named(at, segs[0]) {
                    Named::Module(m) => format!("{m}.{}", segs[1..].join(".")),
                    Named::None => {
                        let p = self.pkg_of(at.file, at.part);
                        if p.is_empty() { segs.join(".") } else { format!("{p}.{}", segs.join(".")) }
                    }
                    _ => return None,
                }
            };
            return self.class_named(last, &full, generic, at.file).flatten();
        }
        if outer.is_empty() {
            return self.one_type(at, last, generic);
        }
        // `Outer.Inner` — 바깥을 풀고 그 안에서. 못 풀면 꾸러미까지 적은 한정 이름
        if let Some(o) = self.find_type(at, &outer.join(".")) {
            let mut want = o.path.clone();
            want.push(self.key(last));
            let unit = o.unit.clone();
            return self.class_from(&self.key(last), generic, at.file, &|d, p| p == want && self.unit(d) == unit).flatten();
        }
        if self.rule.types == "swift" {
            return None;
        }
        self.class_named(last, &segs.join("."), generic, at.file).flatten()
    }

    /// 한정 이름(꾸러미까지)이 full 인 클래스
    fn class_named(&self, last: &str, full: &str, generic: bool, near: u32) -> Option<Option<Rc<Cls>>> {
        let want = self.key(full);
        self.class_from(&self.key(last), generic, near, &|d, _| {
            let pkg = self.v.other(d.file).parts().nth(d.part as usize).and_then(|p| p.package());
            self.v.def_key(self.spec, pkg, d) == want
        })
    }

    /// 이름 하나의 타입
    fn one_type(&mut self, at: &Place, name: &str, generic: bool) -> Option<Rc<Cls>> {
        let k = self.key(name);
        // 1) 둘러싼 클래스 안에 둔 타입(안쪽부터)과 그 부모에게 물려받은 것
        let unit = if self.rule.types == "swift" { String::new() } else if self.rule.types == "dart" { format!("file:{}", at.file) } else { self.pkg_of(at.file, at.part) };
        if !matches!(self.rule.types.as_str(), "php" | "dart") {
            let nested: Vec<DefRef> = self.v.defs(self.fam, &k).filter(|d| self.v.def(*d).kind().holds() && !self.v.def(*d).container().is_empty()).collect();
            if !nested.is_empty() {
                for i in (1..=at.path.len()).rev() {
                    // 둘러싼 클래스 자신의 이름
                    if at.path[i - 1] == k {
                        let want = at.path[..i].to_vec();
                        if let Some(c) = self.class_from(&k, generic, at.file, &|d, p| p == want && self.unit(d) == unit) {
                            return c;
                        }
                    }
                    let mut want = at.path[..i].to_vec();
                    want.push(k.clone());
                    if let Some(c) = self.class_from(&k, generic, at.file, &|d, p| p == want && self.unit(d) == unit) {
                        return c;
                    }
                }
                // 부모 안에 둔 타입 — 부모를 이름만으로 넓게 보아, 하나라도 걸리면 모르는 것으로
                if !at.path.is_empty() {
                    let starts: Vec<String> = at.path.iter().flat_map(|c| self.v.defs(self.fam, c).filter(|d| self.v.def(*d).kind().holds()).flat_map(|d| self.v.def(d).bases().to_vec()).collect::<Vec<_>>()).map(|b| self.key(&b)).collect();
                    let up = self.v.ancestors(self.spec, self.fam, starts, 6);
                    if nested.iter().any(|d| self.v.def(*d).container().rsplit('.').next().is_some_and(|o| up.contains(&self.key(o)))) {
                        return None;
                    }
                }
            }
        }
        match self.rule.types.as_str() {
            "swift" => {
                // 한 모듈은 가져오지 않아도 다 보인다
                let c = self.class_from(&k, generic, at.file, &|_, p| p.len() == 1).flatten()?;
                self.module_seen(at, c.defs[0].file).then_some(c)
            }
            "dart" => {
                if let Some(c) = self.class_from(&k, generic, at.file, &|d, p| p.len() == 1 && d.file == at.file) {
                    return c;
                }
                match self.import_named(at, name) {
                    Named::Files(real, fs) => {
                        let rk = self.key(&real);
                        if let Some(c) = self.class_from(&rk, generic, at.file, &|d, p| p.len() == 1 && fs.contains(&d.file)) {
                            return c;
                        }
                        let more = self.v.reexport(self.spec, self.fam, &rk, &fs);
                        self.class_from(&rk, generic, at.file, &|d, p| p.len() == 1 && more.contains(&d.file)).flatten()
                    }
                    Named::None => {
                        let open = self.opened(at.file, at.part);
                        self.class_from(&k, generic, at.file, &|d, p| p.len() == 1 && shown(&open, d.file, &k)).flatten()
                    }
                    _ => None,
                }
            }
            "dotnet" => {
                // 둘러싼 이름공간들(안쪽부터, 전역까지) → using
                let pkg = self.pkg_of(at.file, at.part);
                let mut ns = pkg.as_str();
                loop {
                    if let Some(c) = self.class_from(&k, generic, at.file, &|d, p| p.len() == 1 && self.pkg_of(d.file, d.part as usize) == ns) {
                        return c;
                    }
                    if ns.is_empty() {
                        break;
                    }
                    ns = ns.rsplit_once('.').map_or("", |x| x.0);
                }
                match self.import_named(at, name) {
                    Named::Module(m) => {
                        let last = m.rsplit('.').next().unwrap_or(&m).to_string();
                        return self.class_named(&last, &m, generic, at.file).flatten();
                    }
                    Named::None => {}
                    _ => return None,
                }
                self.star_type(at, &k, generic).flatten()
            }
            _ => {
                match self.import_named(at, name) {
                    Named::Module(m) => {
                        let last = m.rsplit('.').next().unwrap_or(&m).to_string();
                        return self.class_named(&last, &m, generic, at.file).flatten();
                    }
                    Named::None => {}
                    _ => return None,
                }
                let scala = self.rule.types == "scala";
                let pkg = unit;
                let same = self.class_from(&k, generic, at.file, &|d, p| p.len() == 1 && self.pkg_of(d.file, d.part as usize) == pkg);
                if self.rule.types == "php" {
                    return same.flatten();
                }
                let star = self.star_type(at, &k, generic);
                match (same, star) {
                    (Some(s), None) => {
                        // Scala: 밖 꾸러미를 통째로 연 이름이 같은 꾸러미 다른 파일 정의보다 먼저 보인다
                        let c = s?;
                        (!scala || c.defs.iter().any(|d| d.file == at.file) || !self.open_outside(at)).then_some(c)
                    }
                    (Some(s), Some(t)) if !scala => {
                        // 같은 꾸러미 것이 먼저 보이지만, 다른 모듈의 같은 꾸러미는 이 파일에서 안 보일 수 있다 — 어느 쪽인지 모른다
                        let here = src_root(self.v.path(at.file));
                        let near = |c: &Option<Rc<Cls>>| c.as_ref().is_some_and(|c| c.defs.iter().any(|d| src_root(self.v.path(d.file)) == here));
                        if near(&s) || matches!((&s, &t), (Some(a), Some(b)) if a.id() == b.id()) {
                            s
                        } else {
                            // 제 모듈의 클래스 안을 통째로 연 것(`import a.b.Box.*`)은 그 안의 이름을 쓰려고 적은 것이다
                            t.filter(|c| c.path.len() > 1).filter(|c| near(&Some(c.clone())))
                        }
                    }
                    (None, Some(s)) => s,
                    _ => None,
                }
            }
        }
    }

    /// Swift: `Sources/<모듈>/` · `Tests/<모듈>/` 꼴 저장소면 다른 모듈의 타입은 그 모듈을 가져왔을 때만
    fn module_seen(&self, at: &Place, def: u32) -> bool {
        let module = |p: &str| -> Option<String> {
            let segs: Vec<&str> = p.split('/').collect();
            segs.windows(2).position(|w| matches!(w[0], "Sources" | "Tests")).map(|i| segs[i + 1].to_string()).filter(|m| !m.contains('.'))
        };
        let (Some(a), Some(b)) = (module(self.v.path(at.file)), module(self.v.path(def))) else { return true };
        a == b || self.v.other(at.file).parts().any(|p| p.imports().any(|i| i.module() == Some(b.as_str())))
    }

    /// 파일의 가져오기 가운데 이 이름을 묶은 것
    fn import_named(&self, at: &Place, name: &str) -> Named {
        let shape = self.v.other(at.file);
        let Some(part) = shape.parts().nth(at.part) else { return Named::None };
        let Some(res) = self.v.res_of(at.file).get(at.part) else { return Named::None };
        let msep = msep_of(&self.spec.conf.module);
        let k = self.key(name);
        let mut out = Named::None;
        for (imp, r) in part.imports().zip(res) {
            // 이름마다 모든 가져오기 줄을 보니, 모듈 이름을 나누는 일은 맞을 수 있는 줄에서만 한다
            let module = || imp.module().map(|m| mod_segs(m.trim_start_matches('\\'), &msep).join("."));
            let hit = if let Some(a) = imp.alias() {
                self.same(a, &k).then(module)
            } else if imp.items().is_empty() {
                // 이름만 연 것(using · import a.b)은 끝 조각이 그 이름일 때 — C# `using A.B;` 는 이름을 묶지 않는다
                let may = self.rule.types != "dotnet" && imp.module().is_some_and(|m| self.spec.conf.case_insensitive || m.contains(name));
                may.then(module).filter(|m| m.as_deref().and_then(|m| m.rsplit('.').next()).is_some_and(|l| self.same(l, &k)))
            } else {
                imp.items().iter().find(|i| *i != "*" && self.same(i.rsplit('.').next().unwrap_or(i), &k)).map(|i| module().map(|m| format!("{m}.{}", imp.real_name(i))))
            };
            let Some(m) = hit else { continue };
            let got = match m {
                _ if r.external => Named::Outside,
                Some(m) => Named::Module(m),
                None => {
                    let real = imp.items().iter().find(|i| self.same(i.rsplit('.').next().unwrap_or(i), &k)).map_or(name, |i| imp.real_name(i));
                    Named::Files(real.to_string(), r.targets.clone())
                }
            };
            match (&out, &got) {
                (Named::None, _) => out = got,
                (a, b) if a == b => {}
                _ => return Named::Outside,
            }
        }
        out
    }

    /// 통째로 연 꾸러미 · 이름공간 · 타입(`a.b.*` · `using A.B;`)에서
    fn star_type(&self, at: &Place, k: &str, generic: bool) -> Option<Option<Rc<Cls>>> {
        let opened = self.star_scopes(at);
        if opened.is_empty() {
            return None;
        }
        self.class_from(k, generic, at.file, &|d, _| {
            let pkg = self.v.other(d.file).parts().nth(d.part as usize).and_then(|p| p.package());
            self.v.def_key(self.spec, pkg, d).rsplit_once('.').is_some_and(|(o, _)| opened.contains(o))
        })
    }

    /// 통째로 연 꾸러미 · 이름공간 · 타입의 열쇠들
    fn star_scopes(&self, at: &Place) -> BTreeSet<String> {
        let msep = msep_of(&self.spec.conf.module);
        let Some(part) = self.v.other(at.file).parts().nth(at.part) else { return BTreeSet::new() };
        part.imports().filter(|i| i.items().iter().any(|x| x == "*")).filter_map(|i| i.module()).map(|m| self.key(&mod_segs(m, &msep).join("."))).collect()
    }

    /// 저장소 밖 꾸러미를 통째로 열었는가
    fn open_outside(&self, at: &Place) -> bool {
        let shape = self.v.other(at.file);
        let Some(part) = shape.parts().nth(at.part) else { return true };
        let Some(res) = self.v.res_of(at.file).get(at.part) else { return true };
        let any = part.imports().zip(res).any(|(i, r)| r.external && i.items().iter().any(|x| x == "*"));
        any
    }

    /// Dart: 통째로 연 파일들과 그 파일들이 다시 내보낸 것, 같은 라이브러리(part). `export … show A, B` 는 그 이름만 보인다
    fn opened(&mut self, file: u32, part: usize) -> Rc<Seen> {
        if let Some(o) = self.opened.get(&(file, part)) {
            return o.clone();
        }
        let mut out: Seen = Seen::new();
        let mut front: Vec<(u32, bool, Option<BTreeSet<String>>)> = vec![(file, true, None)];
        for _ in 0..6 {
            let mut next = Vec::new();
            for (t, first, lim) in front {
                for (p, res) in self.v.other(t).parts().zip(self.v.res_of(t)) {
                    for (imp, r) in p.imports().zip(res) {
                        let open = imp.items().iter().any(|i| i == "*");
                        if r.external || r.scope || !(if first { open } else { imp.export() }) {
                            continue;
                        }
                        let own: Option<BTreeSet<String>> = (!open).then(|| imp.items().iter().map(|i| self.key(i)).collect());
                        let names = match (&lim, own) {
                            (None, o) => o,
                            (Some(a), None) => Some(a.clone()),
                            (Some(a), Some(b)) => Some(a.intersection(&b).cloned().collect()),
                        };
                        for &x in r.targets.iter().filter(|x| **x != file) {
                            // 먼저 본 것보다 새 이름이 보일 때만 더 따라간다
                            let grew = match (out.get_mut(&x), &names) {
                                (None, n) => {
                                    out.insert(x, n.clone());
                                    true
                                }
                                (Some(None), _) => false,
                                (Some(have), None) => {
                                    *have = None;
                                    true
                                }
                                (Some(Some(have)), Some(n)) => {
                                    let was = have.len();
                                    have.extend(n.iter().cloned());
                                    have.len() > was
                                }
                            };
                            if grew {
                                next.push((x, false, names.clone()));
                            }
                        }
                    }
                }
            }
            front = next;
        }
        let out = Rc::new(out);
        self.opened.insert((file, part), out.clone());
        out
    }

    /// 정의 d 의 자리(그 정의를 담은 클래스 안)
    fn place(&self, d: DefRef) -> Place {
        Place { file: d.file, part: d.part as usize, path: self.keys(self.v.def(d).container()), obj: None }
    }

    /// 클래스의 바로 위 부모들과, 적은 부모가 모두 풀렸는가
    fn bases(&mut self, c: &Rc<Cls>) -> Rc<Parents> {
        let id = format!("{}|{}", c.id(), c.defs[0].file);
        if let Some(b) = self.ups.get(&id) {
            return b.clone();
        }
        let mut out: Vec<Rc<Cls>> = Vec::new();
        let mut all = true;
        for d in self.mine(c).collect::<Vec<_>>() {
            let at = self.place(d);
            let def = self.v.def(d);
            // Dart: implements 한 타입의 멤버는 물려받는 것이 아니다 — 못 찾으면 모르는 것으로만 둔다
            all &= self.rule.types != "dart" || !def.bases_full().iter().any(|b| b.starts_with("iface:"));
            let written: Vec<String> = def.bases_full().iter().filter(|b| self.rule.types != "dart" || !b.starts_with("iface:")).map(|b| b.strip_prefix("iface:").unwrap_or(b).to_string()).filter(|b| !b.contains(':')).collect();
            for b in written {
                let generic = def.bases_full().iter().any(|x| x.strip_prefix(super::members::GENERIC) == Some(b.as_str()));
                let found = if generic { self.find_type(&at, &format!("{b}<")) } else { self.find_type(&at, &b) };
                match found {
                    Some(x) if !out.iter().any(|o| o.id() == x.id()) => out.push(x),
                    Some(_) => {}
                    None => all = false,
                }
            }
        }
        let out = Rc::new((out, all));
        self.ups.insert(id, out.clone());
        out
    }

    fn is_iface(&self, c: &Cls) -> bool {
        self.mine(c).all(|d| self.v.def(d).kind() == Kind::Interface)
    }

    /// 함수 안에 둔 함수 · 이름 없는 클래스 몸의 메서드(담는 곳은 바깥 클래스로 적혀 있다)
    fn loose(&self, d: DefRef) -> bool {
        self.v.def(d).bases_full().iter().any(|b| b == super::members::ANON_BODY)
    }

    /// 멤버 자리에 문법이 못 읽은 데가 있는 클래스 — 안 보이는 멤버가 더 있을 수 있다
    fn torn(&self, c: &Cls) -> bool {
        c.defs.iter().any(|d| self.v.def(*d).bases_full().iter().any(|b| b == super::members::TORN))
    }

    /// C#: 한 파일에 `Foo` 와 `Foo<T>` 가 다 있으면 담는 곳 이름이 같다 — 멤버 d 바로 앞에서 연 것이 c 인가
    fn twinless(&self, c: &Cls, d: DefRef) -> bool {
        let Some(last) = c.path.last() else { return false };
        let line = self.v.def_line(d);
        let open = self.v.defs_in_file(self.fam, last, d.file).filter(|x| x.part == d.part && self.v.def(*x).kind().holds() && self.v.def_line(*x) <= line && self.path_of(*x) == c.path).max_by_key(|x| self.v.def_line(*x));
        open.is_none_or(|x| c.defs.iter().any(|y| y.file == x.file && y.part == x.part && y.def == x.def))
    }

    /// 클래스에 직접 적은 멤버(부를 수 있는 것)
    fn own_members(&self, c: &Cls, key: &str) -> Vec<DefRef> {
        let Some(last) = c.path.last() else { return Vec::new() };
        let net = self.rule.types == "dotnet"; // 한 파일의 `Foo` 와 `Foo<T>` 는 담는 곳 이름이 같다
        self.v
            .defs_by_owner(self.fam, key, last)
            .filter(|d| {
                let def = self.v.def(*d);
                def.kind().callable() && !def.kind().holds() && self.keys(def.container()) == c.path && (self.rule.types == "swift" || c.defs.iter().any(|x| x.file == d.file && x.part == d.part) && (!net || self.twinless(c, *d))) && !self.loose(*d) && (self.rule.types != "scala" || def.single() == c.obj)
            })
            .collect()
    }

    /// 클래스에 직접 적은 필드의 타입 글과 그 자리들 — 한 클래스로 보이는 사본이 둘이면(C# 은 이름공간으로 묶는다) 자리도 둘이다
    fn own_field(&self, c: &Cls, name: &str) -> Option<(Vec<Place>, &'r str)> {
        let owner = c.path.join(".");
        let n = self.key(name);
        let files: BTreeSet<(u32, u16)> = c.defs.iter().map(|d| (d.file, d.part)).collect();
        let mut got: Option<(Vec<Place>, &'r str)> = None;
        for (f, p) in files {
            for (o, x, t) in self.v.fields_of(f, p as usize) {
                if self.same(x, &n) && self.keys(o).join(".") == owner {
                    let here = Place { file: f, part: p as usize, path: c.path.clone(), obj: None };
                    let (at, text) = got.get_or_insert_with(|| (Vec::new(), t));
                    at.push(here);
                    if *text != t {
                        *text = "?";
                    }
                }
            }
        }
        got
    }

    /// 부모 쪽으로 한 대씩. at 은 클래스 하나에서 찾기 — Some 이면 찾은 것. 클래스 줄기를 끝까지 먼저 보고, 인터페이스의 것은 클래스 어디에도 없을 때만 쓴다
    /// 셋째 칸이 거짓이면 저장소 밖 부모의 같은 이름이 앞설 수 있다
    fn climb<T>(&mut self, start: &Rc<Cls>, skip_first: bool, at: &mut dyn FnMut(&mut Self, &Rc<Cls>) -> Option<T>) -> Result<Option<(T, Rc<Cls>, bool)>, ()> {
        let mut level = vec![start.clone()];
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let (mut open, mut open_cls, mut low_open) = (false, false, false); // 못 푼 부모가 있었다 · 그 가운데 클래스의 부모가 · low 를 찾기 앞에
        let mut low: Vec<(T, Rc<Cls>)> = Vec::new(); // 가장 가까운 대의 인터페이스에서 찾은 것
        for depth in 0..12 {
            if !(depth == 0 && skip_first) {
                let mut found: Vec<(T, Rc<Cls>)> = Vec::new();
                let mut faces: Vec<(T, Rc<Cls>)> = Vec::new();
                for c in &level {
                    if let Some(x) = at(self, c) {
                        if self.is_iface(c) { &mut faces } else { &mut found }.push((x, c.clone()));
                    }
                }
                if found.len() > 1 {
                    return Err(());
                }
                if let Some(x) = found.pop() {
                    // Scala trait 은 뒤에 섞은 것이 이긴다 — 부모 클래스에도 있으면 어느 쪽인지 모른다
                    return if self.rule.types == "scala" && !(low.is_empty() && faces.is_empty()) { Err(()) } else { Ok(Some((x.0, x.1, true))) };
                }
                if low.is_empty() {
                    (low, low_open) = (faces, open);
                }
            }
            let mut next: Vec<Rc<Cls>> = Vec::new();
            for c in &level {
                let b = self.bases(c);
                open |= !b.1;
                open_cls |= !b.1 && !self.is_iface(c);
                for x in &b.0 {
                    if seen.insert(x.id()) {
                        next.push(x.clone());
                    }
                }
            }
            if next.is_empty() {
                // 클래스의 못 푼 부모는 저장소 밖 클래스일 수 있고, 그쪽 것이 인터페이스의 것보다 먼저다
                return match low.len() {
                    0 if !open => Ok(None),
                    1 => Ok(low.pop().map(|x| (x.0, x.1, !low_open && !open_cls))),
                    _ => Err(()),
                };
            }
            level = next;
        }
        Err(())
    }

    /// 클래스에 직접 적은 멤버 가운데 이 부름을 받을 수 있는 것
    fn fitting(&self, c: &Cls, key: &str, want: Want) -> Vec<DefRef> {
        self.own_members(c, key).into_iter().filter(|d| arity_fit(self.v.def(*d).arity(), want.arity) != 2 && (!want.generic || self.v.def(*d).twin())).collect()
    }

    /// 멤버 찾기 — 인자 수가 안 맞는 것은 뺀다(그 대에 맞는 것이 없으면 위 대로)
    fn lookup(&mut self, c: &Rc<Cls>, key: &str, want: Want, from_parent: bool) -> Look {
        let k = key.to_string();
        let got = self.climb(c, from_parent, &mut |p: &mut Self, c: &Rc<Cls>| {
            let ds = p.fitting(c, &k, want);
            if !ds.is_empty() {
                return Some(Ok(ds));
            }
            // 같은 이름의 필드(부를 수 있는 값)
            (p.own_field(c, &k).is_some() || p.torn(c)).then_some(Err(()))
        });
        match got {
            Ok(Some((Ok(ds), at, sure))) => {
                if !sure && !self.alone(want, &ds) {
                    return Look::Unknown;
                }
                // 겹이름을 부모 것까지 한데 놓고 고르는 언어 — 부모에 재정의되지 않은 겹이름이 더 있으면 그쪽일 수 있다(C# 도 타입이 안 맞으면 부모 것으로 간다)
                if matches!(self.rule.types.as_str(), "jvm" | "scala" | "swift" | "dotnet") && self.more_above(&at, key, want, &ds) {
                    return Look::Unknown;
                }
                if self.unseen_above(&at, key, want, &ds) || self.extended(c, key, want) {
                    return Look::Unknown;
                }
                Look::Found(ds)
            }
            Ok(None) => Look::Missing,
            _ => Look::Unknown,
        }
    }

    /// Scala: 인자 없는 정의를 인자 없이 부른다 — 섞은 트레이트 둘에 같은 꼴이 있으면 컴파일러가 막으니, 저장소 밖 트레이트가 곁에 있어도 이것이다
    fn alone(&self, want: Want, ds: &[DefRef]) -> bool {
        self.rule.types == "scala" && want.arity.is_none_or(|n| n == 0) && ds.iter().any(|d| self.v.def(*d).arity().is_none_or(|a| a.1 == 0))
    }

    /// 클래스 c 에서 찾은 ds 말고, 저장소 안 부모에 인자 수가 맞는 다른 겹이름이 더 있는가 — 인자 수가 같은 것끼리 세어 부모 쪽이 많으면 있다
    fn more_above(&mut self, c: &Rc<Cls>, key: &str, want: Want, ds: &[DefRef]) -> bool {
        let most = |p: &Self, d: DefRef| p.v.def(d).arity().map(|a| a.1);
        let mine: Vec<Option<u16>> = ds.iter().map(|d| most(self, *d)).collect();
        // C# 인터페이스는 부모 인터페이스의 것을 재정의하지 못한다 — 인자 수가 같아도 따로 있는 겹이름이다
        let apart = self.rule.types == "dotnet" && self.is_iface(c);
        let (mut level, mut seen) = (self.bases(c).0.clone(), BTreeSet::new());
        for _ in 0..12 {
            let mut next = Vec::new();
            for b in level {
                if !seen.insert(b.id()) {
                    continue;
                }
                let theirs = self.fitting(&b, key, want);
                // `I<T>` 와 `I` 는 같은 이름이라 부모로 저 자신이 오기도 한다 — 찾은 것 말고 다른 것이 있을 때만
                if apart && theirs.iter().any(|d| !ds.contains(d)) {
                    return true;
                }
                let theirs: Vec<Option<u16>> = theirs.into_iter().map(|d| most(self, d)).collect();
                if theirs.iter().any(|m| theirs.iter().filter(|x| *x == m).count() > mine.iter().filter(|x| *x == m).count()) {
                    return true;
                }
                next.extend(self.bases(&b).0.iter().cloned());
            }
            if next.is_empty() {
                break;
            }
            level = next;
        }
        false
    }

    /// Scala: 클래스 c 에서 찾은 ds 보다 저장소 밖 트레이트의 같은 이름이 앞설 수 있는가 — 못 푼 부모가 있고, 인자 목록 없이 쓴 것(`a.size`)인데 ds 는 모두 인자를 받거나,
    /// 여러 벌로 겹쳐 둔 이름인데 이 부름은 기본값을 빌려야만 맞을 때(기본값 없이 맞는 것이 밖에 있으면 컴파일러는 그것을 고른다)
    fn unseen_above(&mut self, c: &Rc<Cls>, key: &str, want: Want, ds: &[DefRef]) -> bool {
        if self.rule.types != "scala" {
            return false;
        }
        let loose = match want.arity {
            None => ds.iter().all(|d| self.v.def(*d).arity().is_some_and(|a| a.0 > 0)),
            Some(n) => ds.iter().all(|d| self.v.def(*d).arity().is_some_and(|a| n < a.1 && a.1 != u16::MAX)) && self.own_members(c, key).len() > ds.len(),
        };
        loose && self.open_above(c)
    }

    /// 부모 사슬에 못 푼 부모가 있는가
    fn open_above(&mut self, c: &Rc<Cls>) -> bool {
        let (mut level, mut seen) = (vec![c.clone()], BTreeSet::new());
        for _ in 0..12 {
            let mut next = Vec::new();
            for b in level.iter().filter(|b| seen.insert(b.id())) {
                let up = self.bases(b);
                if !up.1 {
                    return true;
                }
                next.extend(up.0.iter().cloned());
            }
            if next.is_empty() {
                return false;
            }
            level = next;
        }
        true
    }

    /// C#: 값 c 에 점을 찍어 부를 수 있는 같은 이름의 확장 메서드(`static F(this T x, …)`)가 이 인자 수를 받는가 — 멤버가 인자 타입에 안 맞으면 그쪽이다.
    /// 인자 없이 부른 것은 늘 멤버의 것이다
    fn extended(&mut self, c: &Rc<Cls>, key: &str, want: Want) -> bool {
        let Some(n) = want.arity.filter(|n| *n > 0 && self.rule.types == "dotnet") else { return false };
        // `this` 자리는 없어도 되는 것으로 세어 두었다(lang.json arity.opt) — 점을 찍어 부를 때는 그 자리를 뺀 것이 인자다
        let fits = |a: Option<(u16, u16)>| a.is_none_or(|(lo, hi)| lo <= n && n < hi);
        let all: Vec<(DefRef, &'r str)> = self.v.defs(self.fam, key).filter(|d| fits(self.v.def(*d).arity())).filter_map(|d| Some((d, self.v.def(d).bases_full().iter().find_map(|b| b.strip_prefix(crate::extract::EXTENDS))?))).collect();
        all.into_iter().any(|(d, t)| {
            let at = self.place(d);
            match self.find_type(&at, t) {
                Some(t) => self.under(c, &t),
                // 타입 매개변수 · 저장소 밖 타입 — 밖 부모가 있으면 그것일 수 있다
                None => t == "?" || t == "object" || self.open_above(c),
            }
        })
    }

    /// c 가 t 이거나 그 아래인가
    fn under(&mut self, c: &Rc<Cls>, t: &Cls) -> bool {
        let (mut level, mut seen, want) = (vec![c.clone()], BTreeSet::new(), t.id());
        for _ in 0..12 {
            let mut next = Vec::new();
            for b in level.iter() {
                if b.id() == want {
                    return true;
                }
                if seen.insert(b.id()) {
                    next.extend(self.bases(b).0.iter().cloned());
                }
            }
            level = next;
        }
        false
    }

    /// 필드의 타입
    fn field(&mut self, c: &Rc<Cls>, name: &str) -> Result<Option<Rc<Cls>>, ()> {
        let n = name.to_string();
        match self.climb(c, false, &mut |p: &mut Self, c: &Rc<Cls>| p.own_field(c, &n).map(Some).or_else(|| p.torn(c).then_some(None))) {
            Ok(Some((None, _, _) | (_, _, false))) => Err(()),
            Ok(Some((Some((at, t)), _, true))) => {
                // 자리마다 연 이름공간이 다를 수 있다 — 모두 같은 클래스로 풀릴 때만
                let all: Vec<Option<Rc<Cls>>> = at.iter().map(|a| self.written(a, t)).collect();
                let first = all.first().cloned().flatten().ok_or(())?;
                if all.iter().any(|x| x.as_ref().is_none_or(|x| x.id() != first.id())) { Err(()) } else { self.own_side(first).map(Some).ok_or(()) }
            }
            Ok(None) => {
                // 인자 없이 부르는 정의(Scala `def x: Foo`)
                if self.rule.types == "scala" {
                    if let Look::Found(ds) = self.lookup(c, &self.key(name), Want::default(), false) {
                        return self.returned(&ds, Some(c)).map(Some).ok_or(());
                    }
                }
                Ok(None)
            }
            Err(()) => Err(()),
        }
    }

    /// 필드 글(`=T` · `!T`)을 클래스로
    fn written(&mut self, at: &Place, t: &str) -> Option<Rc<Cls>> {
        if let Some(t) = t.strip_prefix('=') {
            return self.find_type(at, t);
        }
        let t = t.strip_prefix('!')?;
        let c = self.find_type(at, t)?;
        self.plain_new(at, &c, t).then_some(c)
    }

    /// 이름만 부른 것이 그 클래스를 만드는 것인가 — 같은 이름의 함수 · 부름 연산이 있으면 아니다
    fn plain_new(&mut self, _at: &Place, c: &Rc<Cls>, name: &str) -> bool {
        let k = self.key(name.rsplit('.').next().unwrap_or(name));
        if self.is_iface(c) {
            return false;
        }
        let made = |d: DefRef| self.v.def(d).kind().callable() && !self.v.def(d).kind().holds() && self.v.def(d).container().is_empty();
        if self.v.defs(self.fam, &k).any(made) {
            return false;
        }
        match self.rule.types.as_str() {
            "jvm" => self.own_members(c, "invoke").is_empty(),
            // 짝인 object 에 apply 를 손으로 적었으면 그것을 부른 것이다
            "scala" => self.side(c, true).is_none_or(|o| self.own_members(&o, "apply").is_empty()),
            _ => true,
        }
    }

    /// 정의들의 반환형 — 모두 같을 때만. me = 부른 값의 타입(`Self` 를 풀 때)
    fn returned(&mut self, ds: &[DefRef], me: Option<&Rc<Cls>>) -> Option<Rc<Cls>> {
        let first = *ds.first()?;
        let t = self.v.def(first).ret()?;
        if ds.iter().any(|d| self.v.def(*d).ret() != Some(t)) {
            return None;
        }
        if self.rule.self_types.iter().any(|s| s == t) {
            return me.cloned();
        }
        let mut at = self.place(first);
        // Kotlin 확장 함수의 담는 곳은 받는 타입이다 — 안에 둔 타입으로 보지 않는다
        if !self.v.defs_in_file(self.fam, at.path.last().map_or("", String::as_str), first.file).any(|d| self.v.def(d).kind().holds()) {
            at.path.clear();
        }
        self.find_type(&at, t).and_then(|c| self.own_side(c))
    }

    /// Kotlin 여러 판: 공통 폴더의 함수 · 필드가 적은 타입은 expect 선언이다 — 판에 딸린 파일(jvmTest …)에서 부르면 실제로 닿는 것은 그 판의 actual 이라, 짝이 있으면 모르는 것으로
    fn own_side(&self, c: Rc<Cls>) -> Option<Rc<Cls>> {
        let from = c.defs[0].file;
        let apart = self.rule.types == "jvm" && from != self.fi && common_set(self.v.path(from)) && !common_set(self.v.path(self.fi));
        let twin = |d: DefRef| d.file != from && self.v.def(d).kind().holds() && self.path_of(d) == c.path && self.unit(d) == c.unit;
        if apart && self.v.defs(self.fam, c.path.last().map_or("", String::as_str)).any(twin) { None } else { Some(c) }
    }

    /// 이 몫의 부름을 둘러싼 클래스들의 자리
    fn here(&self, c: &Call) -> Place {
        let path = match c.made.as_deref().and_then(|m| m.split_once('^')) {
            Some((_, p)) => self.keys(p),
            None => c.caller.and_then(|i| self.part.defs.get(i as usize)).map(|d| self.keys(&d.container)).unwrap_or_default(),
        };
        // 적은 정의가 이 클래스의 것일 때만 어느 쪽인지 안다
        let obj = c.caller.filter(|_| c.made.as_deref().is_none_or(|m| !m.contains('^'))).and_then(|i| self.part.defs.get(i as usize)).map(|d| d.single);
        Place { file: self.fi, part: self.pi, path, obj }
    }

    /// 둘러싼 클래스 — 이 파일에 적은 것이면 그것, 아니면(Swift extension · Kotlin 확장) 그 이름의 타입
    fn class_at(&mut self, at: &Place, depth: usize) -> Option<Rc<Cls>> {
        let want = at.path.get(..depth)?.to_vec();
        let last = want.last()?.clone();
        let unit = if self.rule.types == "swift" { String::new() } else if self.rule.types == "dart" { format!("file:{}", self.fi) } else { self.pkg_of(self.fi, self.pi) };
        if self.rule.types == "dotnet" {
            // 타입 인자가 붙은 것과 안 붙은 것이 다 있으면 어느 쪽 안인지 모른다
            let a = self.class_from(&last, false, self.fi, &|d, p| p == want && self.unit(d) == unit).flatten();
            let b = self.class_from(&last, true, self.fi, &|d, p| p == want && self.unit(d) == unit).flatten();
            return match (a, b) {
                (Some(x), None) | (None, Some(x)) => Some(x),
                _ => None,
            };
        }
        if let Some(c) = self.class_from(&last, false, self.fi, &|d, p| p == want && self.unit(d) == unit && d.file == self.fi) {
            if self.rule.types == "scala" {
                // class 와 object 가 다 있으면 부름이 어느 쪽 안인지 알 때만
                let c = c?;
                return match (at.obj.filter(|_| depth == at.path.len()), self.side(&c, true), self.side(&c, false)) {
                    (Some(true), o, _) => o,
                    (Some(false), _, k) => k,
                    (None, Some(x), None) | (None, None, Some(x)) => Some(x),
                    _ => None,
                };
            }
            return c;
        }
        let top = Place { file: self.fi, part: self.pi, path: Vec::new(), obj: None };
        self.find_type(&top, &want.join("."))
    }

    /// 받는 쪽 글 → 타입. 둘째 값은 방식
    fn recv(&mut self, h: &str, at: &Place, depth: u8) -> Option<(Recv, &'static str)> {
        let mut it = h.split('/');
        let base = it.next()?;
        let (mut cur, mut how): (Recv, &'static str) = match base.as_bytes().first()? {
            b'=' | b':' => (Recv::Value(self.find_type(at, &base[1..])?), "typed-recv"),
            b'#' => {
                let t = self.find_type(at, &base[1..])?;
                (Recv::Static(self.stat(t)?), "typed-static")
            }
            b'@' => {
                let i: usize = base[1..].parse().ok()?;
                let hit = self.hit(i, depth + 1)?;
                (Recv::Value(hit.value.clone()?), if hit.how == "typed-new" { "typed-recv" } else { "typed-chain" })
            }
            b'&' if base == "&&" => (Recv::Super(self.class_at(at, at.path.len())?), "typed-self"),
            b'&' => (Recv::Value(self.class_at(at, at.path.len())?), "typed-self"),
            b'$' => {
                let name = &base[1..];
                let mut got = None;
                for i in (1..=at.path.len()).rev() {
                    // 이름이 둘러싼 클래스의 필드인가 — 부모를 모르면 필드일 수도 있어 멈춘다
                    let Some(c) = self.class_at(at, i) else {
                        if upper(name) { continue } else { return None }
                    };
                    match self.field(&c, name) {
                        Ok(Some(t)) => {
                            got = Some((Recv::Value(t), "typed-recv"));
                            break;
                        }
                        Ok(None) => {}
                        Err(()) if upper(name) && self.own_field(&c, name).is_none() => {}
                        Err(()) => return None,
                    }
                }
                if got.is_none() && self.rule.types == "dart" {
                    // 맨 위 변수(`final Get = _Get()`) — 같은 이름의 타입은 있을 수 없다
                    if let Some(t) = self.top_var(at, name) {
                        got = Some((Recv::Value(t?), "typed-recv"));
                    }
                }
                match got {
                    Some(g) => g,
                    None if upper(name) => {
                        let t = self.find_type(at, name)?;
                        (Recv::Static(self.stat(t)?), "typed-static")
                    }
                    None => return None,
                }
            }
            _ => return None,
        };
        for f in it {
            cur = match cur {
                Recv::Value(c) => {
                    let t = self.field(&c, f).ok()??;
                    how = if how == "typed-chain" { how } else { "typed-recv" };
                    Recv::Value(t)
                }
                Recv::Static(c) => {
                    // `Outer.Inner` · 정적 필드
                    if self.own_field(&c, f).is_some() {
                        how = "typed-recv";
                        Recv::Value(self.field(&c, f).ok()??)
                    } else if upper(f) {
                        let mut want = c.path.clone();
                        want.push(self.key(f));
                        let unit = c.unit.clone();
                        let t = self.class_from(&self.key(f), false, self.fi, &|d, p| p == want && self.unit(d) == unit).flatten()?;
                        Recv::Static(self.stat(t)?)
                    } else {
                        return None;
                    }
                }
                Recv::Super(_) => return None,
            };
        }
        Some((cur, how))
    }

    /// Dart: 이 파일 · 고른 이름 · 연 파일에서 보이는 맨 위 변수의 타입. 그런 변수가 없으면 None, 있는데 모르면 Some(None)
    fn top_var(&mut self, at: &Place, name: &str) -> Option<Option<Rc<Cls>>> {
        let n = self.key(name);
        let find = |p: &Self, files: &mut dyn Iterator<Item = u32>| -> Vec<(Place, &'r str)> {
            files.flat_map(|f| p.v.fields_of(f, 0).iter().filter(|(o, x, _)| o.is_empty() && p.key(x) == n).map(move |(_, _, t)| (Place { file: f, part: 0, path: Vec::new(), obj: None }, t.as_str())).collect::<Vec<_>>()).collect()
        };
        let mut got = find(self, &mut std::iter::once(at.file));
        if got.is_empty() {
            let files: Vec<u32> = match self.import_named(at, name) {
                Named::Files(real, fs) if self.key(&real) == n => fs,
                Named::None => self.opened(at.file, at.part).iter().filter(|(_, l)| l.as_ref().is_none_or(|l| l.contains(&n))).map(|(f, _)| *f).collect(),
                _ => return Some(None),
            };
            got = find(self, &mut files.into_iter());
        }
        let (place, t) = got.first()?.clone();
        Some(if got.len() == 1 { self.written(&place, t) } else { None })
    }

    /// Dart 의 받는 쪽 없는 부름 — 글자로 가까운 것이 먼저다: 이 클래스에 적은 것 → 맨 위 함수 → 물려받은 것
    fn bare_dart(&mut self, c: &Call, key: &str, at: &Place) -> Option<Hit> {
        let cls = if at.path.is_empty() { None } else { Some(self.class_at(at, at.path.len())?) };
        if let Some(cls) = &cls {
            if self.own_field(cls, key).is_some() {
                return None;
            }
            let own = self.own_members(cls, key);
            if !own.is_empty() {
                return self.found(own, Some(cls), "typed-self");
            }
            // 이 파일의 extension 에 적은 것
            if self.v.defs_in_file(self.fam, key, self.fi).any(|d| self.v.def(d).kind().callable() && self.keys(self.v.def(d).container()) == at.path) {
                return None;
            }
        }
        if self.top_var(at, &c.name).is_some() {
            return None;
        }
        let files: Vec<u32> = match self.import_named(at, &c.name) {
            Named::Files(real, fs) if self.key(&real) == key => fs,
            Named::None => self.opened(at.file, at.part).iter().filter(|(_, l)| l.as_ref().is_none_or(|l| l.contains(key))).map(|(f, _)| *f).collect(),
            _ => return None,
        };
        let tops: Vec<DefRef> = self.v.defs(self.fam, key).filter(|d| files.contains(&d.file) && self.v.def(*d).kind().callable() && !self.v.def(*d).kind().holds() && self.v.def(*d).container().is_empty()).collect();
        if !tops.is_empty() {
            return if tops.len() == 1 { self.found(tops, None, "typed-func") } else { None };
        }
        let cls = cls?;
        match self.lookup(&cls, key, Want::default(), true) {
            Look::Found(ds) => self.found(ds, Some(&cls), "typed-self"),
            _ => None,
        }
    }

    /// 만들기 한 줄 — 그 클래스의 정의
    fn made(&mut self, c: Rc<Cls>, want: Want) -> Option<Hit> {
        let ds: Vec<DefRef> = self.mine(&c).collect();
        let mut ds = if ds.is_empty() { c.defs.clone() } else { ds };
        // C# partial: 이 인자 수를 받는 생성자가 한 파일에만 있으면 그 파일의 것
        if self.rule.types == "dotnet" && ds.len() > 1 {
            let name = c.path.last().cloned().unwrap_or_default();
            let at: BTreeSet<u32> = self.fitting(&c, &name, Want { generic: false, ..want }).iter().map(|d| d.file).collect();
            if at.len() == 1 {
                ds.retain(|d| at.contains(&d.file));
            }
        }
        // 여러 파일에 나눠 적은 클래스는 어느 파일로 가리킬지 정할 수 없다 — 줄은 내지 않고 타입만 넘긴다
        let one = !ds.is_empty() && ds.iter().all(|d| d.file == ds[0].file);
        Some(Hit { defs: if one { vec![ds[0]] } else { Vec::new() }, value: Some(c), how: "typed-new" })
    }

    /// 찾은 정의들로 — 한 파일 안의 것일 때만
    fn found(&mut self, ds: Vec<DefRef>, me: Option<&Rc<Cls>>, how: &'static str) -> Option<Hit> {
        if ds.iter().any(|d| d.file != ds[0].file) {
            return None;
        }
        // 인자 수가 확실히 맞는 것이 있으면 그것만
        let value = self.returned(&ds, me);
        Some(Hit { defs: ds, value, how })
    }

    fn hit(&mut self, ci: usize, depth: u8) -> Option<Rc<Hit>> {
        if let Some(h) = self.hits.get(ci)? {
            return h.clone();
        }
        if depth > 24 {
            return None;
        }
        self.hits[ci] = Some(None);
        let h = self.solve(ci, depth).map(Rc::new);
        self.hits[ci] = Some(h.clone());
        h
    }

    fn solve(&mut self, ci: usize, depth: u8) -> Option<Hit> {
        let c = &self.part.calls[ci];
        if c.broken || c.not_a_call || c.unsure {
            return None;
        }
        let key = self.key(&c.name);
        let at = self.here(c);
        let head = c.made.as_deref().map(|m| m.split('^').next().unwrap_or(m)).filter(|m| !m.is_empty());
        let want = Want { arity: c.arity, generic: c.twin && self.rule.types == "dotnet" };
        if c.recv.is_none() {
            return self.bare(c, &key, &at, head, want);
        }
        let head = head?;
        let (r, how) = self.recv(head, &at, depth)?;
        let (cls, up, is_static) = match r {
            Recv::Value(c) => (c, false, false),
            Recv::Static(c) => (c, false, true),
            Recv::Super(c) => (c, true, false),
        };
        // Dart 의 정적 멤버 · 이름 붙은 생성자는 물려받지 않는다
        if is_static && self.rule.types == "dart" {
            let own = self.own_members(&cls, &key);
            return if own.is_empty() { None } else { self.found(own, Some(&cls), how) };
        }
        match self.lookup(&cls, &key, want, up) {
            Look::Found(ds) => self.found(ds, Some(&cls), how),
            Look::Missing | Look::Unknown if is_static && upper(&c.name) => {
                // `Outer.Inner(…)` — 안에 둔 타입을 만든다
                let mut inner = cls.path.clone();
                inner.push(key.clone());
                let unit = cls.unit.clone();
                let t = self.class_from(&key, false, self.fi, &|d, p| p == inner && self.unit(d) == unit).flatten()?;
                if !self.plain_new(&at, &t, &c.name) {
                    return None;
                }
                self.made(t, want)
            }
            // Scala 는 필드도 `a.b` 로 읽으니 값의 타입만 넘긴다
            Look::Missing | Look::Unknown if self.rule.types == "scala" && !up && c.arity.is_none() => {
                let value = self.field(&cls, &c.name).ok()??;
                Some(Hit { defs: Vec::new(), value: Some(value), how })
            }
            Look::Missing | Look::Unknown if !is_static && self.rule.same.contains(&c.name) => Some(Hit { defs: Vec::new(), value: Some(cls), how: "typed-chain" }),
            _ => None,
        }
    }

    /// 받는 쪽 없는 부름
    fn bare(&mut self, c: &Call, key: &str, at: &Place, head: Option<&str>, want: Want) -> Option<Hit> {
        if head == Some("?") {
            return None;
        }
        // 만들기 — 이름이 타입이면. `new` 라고 적는 언어(C# · PHP)에서는 그것만 만들기이고 함수일 수 없다
        let says_new = matches!(self.rule.types.as_str(), "dotnet" | "php");
        if c.new || upper(&c.name) && !says_new {
            let text = match head.and_then(|h| h.strip_prefix('#')) {
                Some(full) => full.to_string(),
                None if c.twin => format!("{}<", c.name),
                None => c.name.clone(),
            };
            if let Some(t) = self.find_type(at, &text) {
                if !says_new && !self.plain_new(at, &t, &c.name) {
                    return None;
                }
                return self.made(t, want);
            }
            if says_new || upper(&c.name) || self.rule.types == "scala" {
                return None;
            }
        }
        // 이 파일에 클래스 밖 같은 이름 정의(지역 함수 · 맨 함수)가 있으면 그쪽일 수 있다
        let mine = self.v.defs_in_file(self.fam, key, self.fi).any(|d| self.v.def(d).kind().callable() && (self.v.def(d).container().is_empty() || self.v.def(d).kind() == Kind::Function || self.loose(d)));
        if mine || head == Some("~") {
            return None;
        }
        if self.rule.types == "dart" {
            return self.bare_dart(c, key, at);
        }
        if self.rule.types != "php" {
            for i in (1..=at.path.len()).rev() {
                let cls = self.class_at(at, i)?;
                match self.lookup(&cls, key, want, false) {
                    Look::Found(ds) => return self.found(ds, Some(&cls), "typed-self"),
                    Look::Missing => {}
                    Look::Unknown => return None,
                }
            }
        }
        self.function(key, at, c.arity)
    }

    /// 클래스 밖 함수 — 같은 꾸러미 · 모듈에 하나뿐일 때
    fn function(&mut self, key: &str, at: &Place, arity: Option<u16>) -> Option<Hit> {
        let pkg = self.pkg_of(at.file, at.part);
        let tops: Vec<DefRef> = self.v.defs(self.fam, key).filter(|d| self.v.def(*d).kind().callable() && !self.v.def(*d).kind().holds() && self.v.def(*d).container().is_empty()).collect();
        let ds: Vec<DefRef> = match self.rule.types.as_str() {
            "swift" => tops.into_iter().filter(|d| self.module_seen(at, d.file)).collect(),
            "jvm" | "php" => {
                if !matches!(self.import_named(at, key), Named::None) {
                    return None;
                }
                let same: Vec<DefRef> = tops.iter().copied().filter(|d| self.pkg_of(d.file, d.part as usize) == pkg).collect();
                // 다른 모듈의 같은 꾸러미 것만 있는데 통째로 연 꾸러미에도 그 이름이 있으면 어느 쪽인지 모른다
                let here = src_root(self.v.path(at.file));
                if self.rule.types == "jvm" && !same.is_empty() && !same.iter().any(|d| src_root(self.v.path(d.file)) == here) {
                    let open = self.star_scopes(at);
                    if tops.iter().any(|d| open.contains(&self.pkg_of(d.file, d.part as usize)) && self.pkg_of(d.file, d.part as usize) != pkg) {
                        return None;
                    }
                }
                // PHP: 이름공간에 없는 함수는 전역에서 찾는다
                if same.is_empty() && self.rule.types == "php" { tops.into_iter().filter(|d| self.pkg_of(d.file, d.part as usize).is_empty()).collect() } else { same }
            }
            _ => return None,
        };
        let ds: Vec<DefRef> = ds.into_iter().filter(|d| arity_fit(self.v.def(*d).arity(), arity) != 2).collect();
        if ds.is_empty() {
            return None;
        }
        self.found(ds, None, "typed-func")
    }
}

/// 연 파일 → 거기서 보이는 이름(None = 다)
type Seen = HashMap<u32, Option<BTreeSet<String>>>;

fn shown(open: &Seen, file: u32, key: &str) -> bool {
    open.get(&file).is_some_and(|l| l.as_ref().is_none_or(|l| l.contains(key)))
}

/// 가져온 이름 하나
#[derive(PartialEq)]
enum Named {
    None,
    /// 저장소 밖이거나 어느 것인지 모른다
    Outside,
    /// 한정 이름
    Module(String),
    /// (진짜 이름, 파일들) — 경로로 가져오는 언어(Dart)
    Files(String, Vec<u32>),
}

impl<'r> View<'r> {
    /// 담는 정의의 한정 이름 열쇠
    fn def_key(&self, spec: &Spec, package: Option<&str>, d: DefRef) -> String {
        let def = self.def(d);
        let mut q: Vec<&str> = package.into_iter().collect();
        q.extend((!def.container().is_empty()).then(|| def.container()));
        q.push(def.name());
        spec.key(&q.join("."))
    }
}
