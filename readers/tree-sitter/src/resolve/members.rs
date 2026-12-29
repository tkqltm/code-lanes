//! Java 멤버 찾기(Conf.class_first) — javac 처럼 상위 클래스 사슬을 끝까지 먼저 보고, 없으면 인터페이스를 가까운 것부터 본다.
//! 부모를 끝 이름으로 모으던 길(ancestors · in_parents)과 달리, 적은 부모 이름을 그 정의 파일에서 보이는 타입 하나로 풀어 따라간다.
//! 풀 수 없는 상위 클래스(저장소 밖 · 모르는 이름)가 있었는데 사슬에서 못 찾으면 open 으로 알려, 부른 쪽이 예전 길로 갈 수 있게 한다.

use super::{dir_of, mod_segs, msep_of, View};
use crate::extract::PRIVATE;
use crate::spec::{Kind, Spec};
use crate::tables::{DefRef, Fam};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// java.lang.Object 의 메서드 — 클래스 타입에서 부르면 인터페이스 선언이 아니라 Object(또는 상위 클래스)의 것이다
pub(super) const OBJECT_METHODS: [&str; 9] = ["clone", "equals", "finalize", "getClass", "hashCode", "notify", "notifyAll", "toString", "wait"];

/// Object 의 그 메서드와 매개변수 수가 같은가(wait 는 0~2, equals 는 1, 나머지는 0) — 수가 다르면 이름만 같은 남의 것이다
fn object_shape(key: &str, params: usize) -> bool {
    OBJECT_METHODS.contains(&key)
        && match key {
            "equals" => params == 1,
            "wait" => params <= 2,
            _ => params == 0,
        }
}

/// bases_full 에 얹은 "익명 클래스 몸에 둔 것" 표시(extract 의 anon_bodies)
pub(super) const ANON_BODY: &str = "anonbody:";
/// bases_full 에 얹은 "멤버 자리에 못 읽은 데가 있는 클래스" 표시(extract 의 loose_errors)
pub(super) const TORN: &str = "torn:";
/// bases_full 에 얹은 "이 부모는 타입 인자를 달았다" 표시의 앞글(C# `Foo` 와 `Foo<T>`)
pub(super) const GENERIC: &str = "generic:";
/// bases_full 에 얹은 "같은 함수가 #if 의 다른 갈래에도 있다" 표시(Conf.cond_twins)
pub(crate) const COND_TWIN: &str = "cond:";
/// bases_full 에 얹은 매개변수 타입 서명의 앞글(extract 의 signature)
const SIG: &str = "sig:";

/// 인자 수가 같은데 타입이 다르다 — 덮어쓴 것이 아니라 겹이름이다(`?` 는 타입 변수라 무엇과도 맞다)
pub(super) fn overload(a: &str, b: &str) -> bool {
    let any = |x: &str| x.starts_with('?');
    a.split(',').count() == b.split(',').count() && a.split(',').zip(b.split(',')).any(|(x, y)| x != y && !any(x) && !any(y))
}

type Id = (u32, u16, u32);

fn id(d: DefRef) -> Id {
    (d.file, d.part, d.def)
}

/// 타입 정의 하나의 풀린 부모
#[derive(Default)]
pub(super) struct Supers {
    classes: Vec<DefRef>,
    ifaces: Vec<DefRef>,
    /// 풀 수 없는 상위 클래스가 있다
    open: bool,
    /// 풀 수 없는 인터페이스가 있다
    iface_open: bool,
}

/// 적어 둔 이름을 푼 타입들(못 풀면 None)
type Named = Option<Vec<DefRef>>;

/// 파일 하나를 푸는 동안의 기억 — 타입 정의의 풀린 부모, 익명 클래스 머리에 적은 타입 이름을 푼 것, 적어 둔 타입의 같은 이름 타입들
#[derive(Default)]
pub(super) struct SuperMemo {
    supers: RefCell<HashMap<Id, Rc<Supers>>>,
    named: RefCell<HashMap<(Id, String), Named>>,
    every: RefCell<HashMap<String, Rc<Vec<DefRef>>>>,
}

/// 부른 메서드의 서명 c 가 s 를 넘겨 부르는 꼴인가 — 앞 칸들의 타입이 s 와 어긋나지 않는다
fn delegates(c: &str, s: &str) -> bool {
    let n = s.split(',').count();
    let head: Vec<&str> = c.split(',').take(n).collect();
    head.len() == n && !overload(&head.join(","), s)
}

/// 사슬에서 찾은 것
pub(super) struct Walk {
    pub found: Vec<DefRef>,
    /// 풀 수 없는 상위 클래스를 지나쳤다
    pub open: bool,
    /// 풀 수 없는 인터페이스를 지나쳤다(못 찾았을 때만 뜻이 있다)
    pub iface_open: bool,
    /// 이름은 있지만 위에 타입만 다른 겹이름이 있어 어느 것인지 모른다(found 는 비고 open 이 선다)
    pub mixed: bool,
    /// found 가 타입으로 겹쳐 둔 이름이고 그 위에 저장소 밖 클래스가 있다 — 인자에 따라 거기 것일 수 있다
    pub unseen: bool,
}

/// 받는 쪽 없는 부름 · this. · super. 의 답
pub(super) enum SelfCall {
    /// 부모 쪽에서 찾았다
    Found(Vec<DefRef>),
    /// 가장 가까운 정의가 쓴 파일 안이다(줄을 내지 않는다)
    Own(Vec<DefRef>),
    /// 둘러싼 클래스 · 그 부모 어디에도 없다 — 가져온 이름(static import)만 남는다
    Closed,
    /// 모른다(풀 수 없는 상위 클래스) — 예전 길로
    Open,
}

impl<'r> View<'r> {
    /// encl = 부름을 둘러싼 타입들(안쪽부터, 쓴 파일 것). Java 는 안쪽 클래스부터 그 클래스와 부모에게 있는 이름을 찾고, 없으면 바깥 클래스로 나간다.
    /// super.x() 는 가장 안쪽 클래스의 상위 클래스 사슬에서만, this.x() 는 가장 안쪽 클래스에서만 찾는다
    #[allow(clippy::too_many_arguments)]
    pub(super) fn self_call(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, encl: &[DefRef], fi: u32, recv: Option<&str>, key: &str, ok: &dyn Fn(&DefRef) -> bool, anon: Option<&str>, caller: Option<&str>) -> SelfCall {
        let Some(&inner) = encl.first() else { return SelfCall::Open };
        let answer = |w: Walk| if w.found.iter().any(|d| d.file == fi) { SelfCall::Own(w.found) } else { SelfCall::Found(w.found) };
        let says = |words: &[String]| recv.is_some_and(|r| r.split('.').any(|s| words.iter().any(|n| spec.key(n) == spec.key(s))));
        let is_super = says(&spec.conf.super_names);
        // super.x() 를 같은 이름 메서드 안에서 부르면 대개 그 서명을 덮어쓴 것이다 — 찾은 것이 모두 타입이 다른 겹이름이면 더 위(저장소 밖일 수 있다)의 것이라 모른다
        let other_sig = |found: &[DefRef]| is_super && caller.is_some_and(|c| found.iter().all(|&d| self.sig(d).is_some_and(|s| overload(c, s))));
        // 같은 이름 메서드 안의 super.x() 는 대개 제 서명(의 앞 칸들)을 넘긴다 — 그 서명과 맞는 정의
        let passed = |d: DefRef| is_super && caller.is_some_and(|c| self.sig(d).is_some_and(|s| delegates(c, s)));
        // 위에 저장소 밖 겹이름이 있을 수 있는 답은 버린다. 다만 쓴 파일 안의 것, 제 서명을 넘겨 부르는 super.x() 는 그대로 쓴다
        let hidden = |w: &Walk| w.unseen && !w.found.iter().any(|&d| d.file == fi || passed(d));
        // 겹이름이 여럿 남으면 넘겨받는 서명의 것만
        let answer = |mut w: Walk| {
            if w.found.iter().any(|&d| passed(d)) {
                w.found.retain(|&d| passed(d));
            }
            answer(w)
        };
        // 익명 클래스 몸(안쪽부터 `타입:첫 줄:끝 줄`): 몸에 둔 메서드 → 만든 타입과 그 부모. 거기 없으면 바깥 클래스로
        for entry in anon.into_iter().flat_map(|a| a.split('|')) {
            let mut it = entry.rsplitn(3, ':');
            let (Some(to), Some(from), Some(ty)) = (it.next().and_then(|x| x.parse::<u32>().ok()), it.next().and_then(|x| x.parse::<u32>().ok()), it.next()) else { continue };
            if !is_super {
                let own: Vec<DefRef> = self.defs_in_file(fam, key, fi).filter(|d| (from..=to).contains(&self.def_line(*d)) && ok(d)).collect();
                if !own.is_empty() {
                    return SelfCall::Own(own);
                }
            }
            // 바깥 클래스 자신을 잇는 익명 클래스 · 열거 상수의 몸
            let named = if spec.key(ty) == spec.key(self.def(inner).name()) { Some(vec![inner]) } else { self.named_inside(spec, fam, memo, inner, ty) };
            let only = is_super || recv.is_some();
            let Some(starts) = named else {
                if only {
                    return SelfCall::Open;
                }
                continue;
            };
            let w = self.member_walk(spec, fam, memo, &starts, key, ok, is_super, false);
            if w.mixed || !w.found.is_empty() && (other_sig(&w.found) || hidden(&w)) {
                return SelfCall::Open;
            }
            if !w.found.is_empty() {
                return answer(w);
            }
            if only {
                return if w.open { SelfCall::Open } else { SelfCall::Closed };
            }
        }
        if is_super {
            let (starts, open) = self.class_supers(spec, fam, memo, inner);
            let w = self.member_walk(spec, fam, memo, &starts, key, ok, true, false);
            return if !w.found.is_empty() && (other_sig(&w.found) || hidden(&w)) {
                SelfCall::Open
            } else if !w.found.is_empty() {
                answer(w)
            } else if open || w.open {
                SelfCall::Open
            } else {
                SelfCall::Closed
            };
        }
        let mut open = false;
        for &e in if recv.is_some() { &encl[..1] } else { encl } {
            let w = self.member_walk(spec, fam, memo, &[e], key, ok, false, false);
            if w.mixed || !w.found.is_empty() && hidden(&w) {
                return SelfCall::Open;
            }
            open |= w.open;
            if !w.found.is_empty() {
                return answer(w);
            }
        }
        if open {
            SelfCall::Open
        } else {
            SelfCall::Closed
        }
    }

    /// `new X()` 의 X 가 둘러싼 타입(안쪽부터)이나 그 부모의 안쪽 타입이면 그것. 없거나, 풀 수 없는 부모가 있어 모르면 None
    pub(super) fn member_type(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, encl: &[DefRef], key: &str) -> Option<Vec<DefRef>> {
        for &e in encl {
            let w = self.member_walk(spec, fam, memo, &[e], key, &|_| true, false, true);
            if !w.found.is_empty() {
                return Some(w.found);
            }
            if w.open {
                break;
            }
        }
        None
    }

    /// 적어 둔 타입(끝 이름 tk, written = 적은 글, home 파일의 것)의 값으로 부른 key — Some((정의들, 찾은 타입 이름이 저장소에서 하나뿐인가)) · None = 예전 길로.
    /// 가장 가까운 정의가 쓴 파일(fi) 안이면 그것만 돌려준다(줄을 내지 않게)
    #[allow(clippy::too_many_arguments)]
    pub(super) fn typed_call(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, tk: &str, written: Option<&str>, home: Option<&BTreeSet<u32>>, fi: u32, key: &str, ok: &dyn Fn(&DefRef) -> bool) -> Option<(Vec<DefRef>, bool)> {
        let starts = self.type_starts(spec, fam, memo, tk, written, home);
        if starts.is_empty() {
            return None;
        }
        let w = self.member_walk(spec, fam, memo, &starts, key, ok, false, false);
        if w.found.is_empty() {
            return (!w.open && !w.iface_open).then(|| (Vec::new(), false));
        }
        let own: Vec<DefRef> = w.found.iter().copied().filter(|d| d.file == fi).collect();
        if !own.is_empty() {
            return Some((own, false));
        }
        if w.unseen {
            return None;
        }
        let lone = |k: &str| self.defs(fam, k).filter(|d| self.def(*d).kind().holds()).take(2).count() == 1;
        let sole = lone(tk) && w.found.iter().all(|d| lone(&spec.key(self.def(*d).container().rsplit('.').next().unwrap_or(""))));
        Some((w.found, sole))
    }

    /// 적어 둔 타입의 정의들 — `Outer.Inner` 로 적었으면 그 바깥 이름 안의 것(꾸러미 이름으로 적은 것은 맞는 것이 없어 그대로)
    fn type_starts(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, tk: &str, written: Option<&str>, home: Option<&BTreeSet<u32>>) -> Rc<Vec<DefRef>> {
        let holds = |d: &DefRef| self.def(*d).kind().holds();
        // 흔한 이름의 묶음을 부름마다 훑지 않는다 — 타입이 선 파일을 알면 그 파일들만, 모르면 한 번 모아 적어 둔다
        let starts: Rc<Vec<DefRef>> = match home {
            Some(h) => Rc::new(h.iter().flat_map(|&f| self.defs_in_file(fam, tk, f).filter(holds)).collect()),
            None => {
                let known = memo.every.borrow().get(tk).cloned();
                known.unwrap_or_else(|| {
                    let v: Rc<Vec<DefRef>> = Rc::new(self.defs(fam, tk).filter(holds).collect());
                    memo.every.borrow_mut().insert(tk.to_string(), v.clone());
                    v
                })
            }
        };
        let mut outer: Vec<String> = written.map(|w| w.split('.').map(|x| spec.key(x)).collect()).unwrap_or_default();
        outer.pop();
        if outer.is_empty() {
            return starts;
        }
        let within: Vec<DefRef> = starts.iter().copied().filter(|d| self.type_path(spec, *d).split_last().is_some_and(|(_, c)| c.ends_with(&outer))).collect();
        if within.is_empty() {
            starts
        } else {
            Rc::new(within)
        }
    }

    /// 적어 둔 타입과 저장소 안 조상이 선언한 key 모두 — 익명 클래스 몸의 것 · 이름만 같은 다른 타입의 것은 그 타입의 멤버가 아니다
    #[allow(clippy::too_many_arguments)]
    pub(super) fn declared_by(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, tk: &str, written: Option<&str>, home: Option<&BTreeSet<u32>>, key: &str) -> Vec<DefRef> {
        let mut queue: Vec<DefRef> = self.type_starts(spec, fam, memo, tk, written, home).to_vec();
        let mut seen: HashSet<Id> = queue.iter().map(|&d| id(d)).collect();
        let mut out = Vec::new();
        let mut i = 0;
        while let Some(&c) = queue.get(i) {
            i += 1;
            out.extend(self.members(spec, fam, key, c, false));
            let s = self.supers_of(spec, fam, memo, c);
            queue.extend(s.classes.iter().chain(&s.ifaces).copied().filter(|&p| seen.insert(id(p))));
        }
        out
    }

    /// 담는 곳 조각 열쇠 + 이름 열쇠
    fn type_path(&self, spec: &Spec, d: DefRef) -> Vec<String> {
        let def = self.def(d);
        def.container().split('.').filter(|x| !x.is_empty()).chain([def.name()]).map(|x| spec.key(x)).collect()
    }

    /// 타입 c 에 직접 둔 key 정의(holds = 안쪽 타입, 아니면 부를 수 있는 것)
    fn members(&self, spec: &Spec, fam: &'r Fam, key: &str, c: DefRef, holds: bool) -> Vec<DefRef> {
        let path = self.type_path(spec, c);
        self.defs_in_file(fam, key, c.file)
            .filter(|x| {
                let d = self.def(*x);
                x.part == c.part && d.kind().holds() == holds && !d.bases_full().iter().any(|b| b == ANON_BODY) && d.container().split('.').filter(|y| !y.is_empty()).map(|y| spec.key(y)).eq(path.iter().cloned())
            })
            .collect()
    }

    /// d 의 몸 안에 적은 타입 이름(익명 클래스의 타입) — 부름마다 다시 풀지 않는다
    fn named_inside(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, d: DefRef, written: &str) -> Named {
        let at = (id(d), written.to_string());
        if let Some(v) = memo.named.borrow().get(&at) {
            return v.clone();
        }
        let v = self.type_named(spec, fam, memo, d, written, true);
        memo.named.borrow_mut().insert(at, v.clone());
        v
    }

    /// 타입 정의 d 의 머리에 적은 타입 이름을 저장소의 타입으로 푼다 — 감싼 클래스의 안쪽 타입(이 파일 맨 위 타입 포함) → 가져온 한 타입 → 같은 꾸러미 →
    /// `a.b.*` 로 연 꾸러미 → 한정 이름. 저장소 밖이거나 모르면 None
    #[allow(clippy::too_many_arguments)]
    fn type_named(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, d: DefRef, written: &str, inside: bool) -> Option<Vec<DefRef>> {
        let shape = self.other(d.file);
        let part = shape.parts().nth(d.part as usize)?;
        let segs: Vec<String> = written.split('.').map(|x| spec.key(x)).collect();
        let head = segs.first()?.as_str();
        let holds = |x: &DefRef| self.def(*x).kind().holds() && id(*x) != id(d);
        let owner_of = |x: DefRef| -> Vec<String> { self.def(x).container().split('.').filter(|y| !y.is_empty()).map(|y| spec.key(y)).collect() };
        let mut outer = self.type_path(spec, d);
        // inside: d 의 몸 안에 적은 이름(익명 클래스의 타입) — d 의 안쪽 타입도 보인다
        if !inside {
            outer.pop();
        }
        let here: Vec<DefRef> = self.defs_in_file(fam, head, d.file).filter(|x| x.part == d.part && holds(x)).collect();
        let mut found: Vec<DefRef> = (0..=outer.len()).rev().map(|i| here.iter().copied().filter(|x| owner_of(*x) == outer[..i]).collect::<Vec<_>>()).find(|v| !v.is_empty()).unwrap_or_default();
        // 감싼 클래스가 부모에게 물려받은 안쪽 타입(안쪽 클래스부터) — 가져온 이름 · 같은 꾸러미보다 가깝다
        if found.is_empty() {
            for i in (1..=outer.len()).rev() {
                let e: Vec<DefRef> = self.defs_in_file(fam, &outer[i - 1], d.file).filter(|x| x.part == d.part && self.def(*x).kind().holds() && self.type_path(spec, *x) == outer[..i]).collect();
                let w = self.member_walk(spec, fam, memo, &e, head, &|x: &DefRef| id(*x) != id(d), false, true);
                if !w.found.is_empty() {
                    found = w.found;
                    break;
                }
            }
        }
        let msep = msep_of(&spec.conf.module);
        let res = self.res_of(d.file).get(d.part as usize)?;
        let from = self.path(d.file);
        let in_files = |files: Vec<u32>, top: bool| -> Vec<DefRef> {
            let near = self.nearest_copy(files, from);
            self.defs(fam, head).filter(|x| near.contains(&x.file) && holds(x) && (!top || self.def(*x).container().is_empty())).collect()
        };
        if found.is_empty() {
            for (imp, r) in part.imports().zip(res) {
                if !imp.items().is_empty() || imp.alias().is_some() || imp.module().and_then(|m| mod_segs(m, &msep).last().map(|x| spec.key(x))).as_deref() != Some(head) {
                    continue;
                }
                if r.external || r.scope || r.targets.is_empty() {
                    return None;
                }
                found = in_files(r.targets.clone(), false);
                if found.is_empty() {
                    return None;
                }
                break;
            }
        }
        if found.is_empty() {
            let pkg_key = part.package().map(|p| spec.key(p)).unwrap_or_else(|| format!("dir:{}", dir_of(from)));
            if let Some(same) = self.package(fam, &pkg_key) {
                let files: BTreeSet<u32> = self.defs(fam, head).filter(|x| same.contains(&x.file) && holds(x) && self.def(*x).container().is_empty()).map(|x| x.file).collect();
                if !files.is_empty() {
                    found = in_files(files.into_iter().collect(), true);
                }
            }
        }
        if found.is_empty() {
            let mut files: BTreeSet<u32> = BTreeSet::new();
            for (imp, r) in part.imports().zip(res) {
                if imp.items().iter().any(|i| i == "*") && !r.external {
                    files.extend(r.targets.iter().copied());
                }
            }
            if !files.is_empty() {
                found = self.defs(fam, head).filter(|x| files.contains(&x.file) && holds(x) && self.def(*x).container().is_empty()).collect();
            }
        }
        let mut rest = 1;
        if found.is_empty() && segs.len() > 1 {
            // 한정 이름(a.b.C · a.b.Outer.Inner) — 긴 앞 조각부터
            for k in (2..=segs.len()).rev() {
                let Some((fs, false)) = self.module(fam, &segs[..k].join(".")) else { continue };
                let near = self.nearest_copy(fs.iter().copied().collect(), from);
                found = self.defs(fam, &segs[k - 1]).filter(|x| near.contains(&x.file) && holds(x) && self.def(*x).container().is_empty()).collect();
                if !found.is_empty() {
                    rest = k;
                    break;
                }
            }
        }
        for seg in &segs[rest..] {
            found = found.iter().flat_map(|&c| self.members(spec, fam, seg, c, true)).collect();
        }
        (!found.is_empty()).then_some(found)
    }

    fn supers_of(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, d: DefRef) -> Rc<Supers> {
        if let Some(s) = memo.supers.borrow().get(&id(d)) {
            return s.clone();
        }
        // 풀다가 자기로 돌아오면(잘못된 상속 고리) 빈 것으로
        memo.supers.borrow_mut().insert(id(d), Rc::default());
        let def = self.def(d);
        let is_iface = def.kind() == Kind::Interface;
        let mut s = Supers::default();
        for b in def.bases_full().iter().filter(|b| *b != PRIVATE && *b != ANON_BODY && *b != TORN && !b.starts_with(GENERIC)) {
            let (iface, name) = match b.strip_prefix("iface:") {
                Some(n) => (true, n),
                None => (false, b.as_str()),
            };
            match self.type_named(spec, fam, memo, d, name, false) {
                Some(v) if iface || is_iface => s.ifaces.extend(v),
                Some(v) => s.classes.extend(v),
                None => {
                    s.open |= !iface;
                    s.iface_open |= iface;
                }
            }
        }
        let s = Rc::new(s);
        memo.supers.borrow_mut().insert(id(d), s.clone());
        s
    }

    /// starts(타입 정의)에서 key 를 찾는다 — 상위 클래스 사슬을 끝까지(가까운 대에서 찾으면 멈춘다), 없으면 사슬 위 클래스의 인터페이스를 가까운 것부터.
    /// ok 로 거른다(부를 수 있는 것 · 인자 수). classes_only 면 인터페이스는 보지 않는다(super.x()). holds 면 안쪽 타입을 찾는다
    #[allow(clippy::too_many_arguments)]
    pub(super) fn member_walk(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, starts: &[DefRef], key: &str, ok: &dyn Fn(&DefRef) -> bool, classes_only: bool, holds: bool) -> Walk {
        // 부모의 private 안쪽 타입은 물려받지 않는다
        let inherited = |c: DefRef, d: DefRef| !holds || starts.iter().any(|&s| id(s) == id(c)) || !self.def(d).bases_full().iter().any(|b| b == PRIVATE);
        let inherited = &inherited;
        let of = |level: &[DefRef]| -> Vec<(DefRef, DefRef)> { level.iter().flat_map(|&c| self.members(spec, fam, key, c, holds).into_iter().filter(move |&d| ok(&d) && inherited(c, d)).map(move |d| (c, d))).collect() };
        let mut seen: HashSet<Id> = starts.iter().map(|&d| id(d)).collect();
        let mut level = starts.to_vec();
        let mut layers: Vec<Vec<DefRef>> = Vec::new();
        let (mut open, mut iface_open) = (false, false);
        let class_start = starts.iter().any(|&d| self.def(d).kind() != Kind::Interface);
        let end = |found, open, iface_open| Walk { found, open, iface_open, mixed: false, unseen: false };
        while !level.is_empty() {
            let cands = of(&level);
            if !cands.is_empty() {
                let found: Vec<DefRef> = cands.into_iter().map(|(_, d)| d).collect();
                let (higher, unseen) = if holds { (false, false) } else { self.overload_above(spec, fam, memo, &level, &layers.concat(), &found, key, ok) };
                if higher {
                    return Walk { found: Vec::new(), open: true, iface_open, mixed: true, unseen };
                }
                return Walk { unseen, ..end(found, open, iface_open) };
            }
            let (mut next, mut ifaces) = (Vec::new(), Vec::new());
            for &c in &level {
                let s = self.supers_of(spec, fam, memo, c);
                open |= s.open;
                iface_open |= s.iface_open;
                next.extend(s.classes.iter().copied().filter(|&p| seen.insert(id(p))));
                ifaces.extend_from_slice(&s.ifaces);
            }
            layers.push(ifaces);
            level = next;
        }
        // 클래스의 값으로 Object 메서드를 부르면 인터페이스의 같은 꼴 선언이 아니라 Object 것이다
        let object = class_start && !holds && OBJECT_METHODS.contains(&key);
        if classes_only {
            return end(Vec::new(), open, iface_open);
        }
        let mut frontier: Vec<DefRef> = Vec::new();
        let mut i = 0;
        while i < layers.len() || !frontier.is_empty() {
            if let Some(layer) = layers.get(i) {
                frontier.extend(layer.iter().copied().filter(|&p| seen.insert(id(p))));
            }
            let mut cands = of(&frontier);
            if object {
                cands.retain(|&(_, d)| !object_shape(key, self.sig(d).map_or(0, |s| s.split(',').count())));
            }
            if !cands.is_empty() {
                // 더 좁은(하위) 인터페이스의 선언이 그 상위 인터페이스의 선언을 덮는다
                let above: Vec<HashSet<Id>> = cands.iter().map(|&(c, _)| self.iface_closure(spec, fam, memo, c)).collect();
                let (owners, found): (Vec<DefRef>, Vec<DefRef>) = cands.iter().filter(|(c, _)| !above.iter().any(|a| a.contains(&id(*c)))).copied().unzip();
                let (higher, unseen) = if holds { (false, false) } else { self.overload_above(spec, fam, memo, &owners, &layers.concat(), &found, key, ok) };
                if higher {
                    return Walk { found: Vec::new(), open: true, iface_open, mixed: true, unseen };
                }
                return Walk { unseen, ..end(found, open, iface_open) };
            }
            let mut next = Vec::new();
            for &c in &frontier {
                next.extend(self.supers_of(spec, fam, memo, c).ifaces.iter().copied().filter(|&p| seen.insert(id(p))));
            }
            frontier = next;
            i += 1;
        }
        end(Vec::new(), open && !object, iface_open && !object)
    }

    /// 메서드의 매개변수 타입 서명(extract 의 signature)
    pub(super) fn sig(&self, d: DefRef) -> Option<&'r str> {
        self.def(d).bases_full().iter().find_map(|b| b.strip_prefix(SIG))
    }

    /// level(found 를 찾은 대)보다 위의 타입과 beside(그 아래 클래스들의 인터페이스)에 인자 수가 같고 타입이 다른 같은 이름이 있는가 — 컴파일러는 인자 타입으로 고르는데 우리는 모른다.
    /// (저장소 안에서 보인다, 안 보일 수 있다) — 둘째는 찾은 대부터 타입으로 겹쳐 둔 이름이고 위에 저장소 밖 클래스가 있을 때
    #[allow(clippy::too_many_arguments)]
    fn overload_above(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, level: &[DefRef], beside: &[DefRef], found: &[DefRef], key: &str, ok: &dyn Fn(&DefRef) -> bool) -> (bool, bool) {
        let mine: Vec<&str> = found.iter().filter_map(|&d| self.sig(d)).collect();
        if mine.is_empty() {
            return (false, false);
        }
        let many = mine.iter().any(|m| overload(mine[0], m));
        // 밖 타입을 좁힌 인터페이스(Pred extends java.util.function.Predicate)를 받는 인터페이스 메서드는 밖 부모의 넓은 것과 겹이름일 수 있다
        let outside = |d: DefRef| {
            let s = self.supers_of(spec, fam, memo, d);
            self.def(d).kind() == Kind::Interface && (s.open || s.iface_open)
        };
        let mut unseen = level.iter().any(|&c| outside(c) && mine.iter().flat_map(|m| m.split(',')).any(|t| self.named_inside(spec, fam, memo, c, t).is_some_and(|v| v.into_iter().any(outside))));
        let mut seen: HashSet<Id> = level.iter().map(|&d| id(d)).collect();
        let conflicts = |p: DefRef| self.members(spec, fam, key, p, false).into_iter().filter(|d| ok(d)).filter_map(|d| self.sig(d)).any(|s| mine.iter().all(|m| overload(m, s)));
        let mut stack = level.to_vec();
        for &p in beside {
            if seen.insert(id(p)) {
                if conflicts(p) {
                    return (true, unseen);
                }
                stack.push(p);
            }
        }
        while let Some(c) = stack.pop() {
            let above = self.supers_of(spec, fam, memo, c);
            unseen |= many && above.open;
            for &p in above.classes.iter().chain(&above.ifaces) {
                if !seen.insert(id(p)) {
                    continue;
                }
                if conflicts(p) {
                    return (true, unseen);
                }
                stack.push(p);
            }
        }
        (false, unseen)
    }

    /// 타입 c 의 위 인터페이스 모두(c 는 빼고)
    fn iface_closure(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, c: DefRef) -> HashSet<Id> {
        let mut out = HashSet::new();
        let mut stack = vec![c];
        while let Some(x) = stack.pop() {
            for &p in &self.supers_of(spec, fam, memo, x).ifaces {
                if id(p) != id(c) && out.insert(id(p)) {
                    stack.push(p);
                }
            }
        }
        out
    }

    /// 타입 c 의 바로 위 상위 클래스들과, 풀 수 없는 것이 있는가
    pub(super) fn class_supers(&self, spec: &Spec, fam: &'r Fam, memo: &SuperMemo, c: DefRef) -> (Vec<DefRef>, bool) {
        let s = self.supers_of(spec, fam, memo, c);
        (s.classes.clone(), s.open)
    }
}
