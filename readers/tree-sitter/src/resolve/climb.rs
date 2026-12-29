//! 짜임새를 낱말로 읽는 언어(Conf.shape)의 멤버 찾기 — 클래스 하나에서 부모 쪽으로 한 대씩 올라가며 가장 가까운 것 하나를 찾는다.
//! 담는 곳과 부모를 글에서 그대로 읽었으니(extract/sv.rs) 가까운 대에서 찾은 것이 불리는 것이고, 어디까지 확실한지도 함께 안다.

use super::{View, CHAIN};
use crate::spec::Spec;
use crate::tables::{DefRef, Fam};
use std::collections::BTreeSet;

pub(super) enum Climb {
    /// 부름이 든 파일의 것
    Here,
    /// 다른 파일의 것(파일마다 하나)과, 그것 하나로 확실한가 — 지나온 클래스 이름이 모두 저장소에 하나뿐일 때
    Found(Vec<DefRef>, bool),
    /// 저장소에 없는 부모를 만났다 — 그 부모의 것일 수 있다
    Open,
    /// 사슬 끝까지 없다
    Closed,
}

impl<'r> View<'r> {
    /// 클래스 start(이름 열쇠)에서 이름 key 를 찾는다. above = 자기 것은 건너뛴다(super). near = 같은 이름 클래스가 여럿일 때 먼저 볼 파일
    #[allow(clippy::too_many_arguments)] // 찾는 법 다섯 + 거르기 둘
    pub(super) fn climb(&self, spec: &Spec, fam: &'r Fam, start: &str, above: bool, key: &str, fi: u32, ok: &dyn Fn(&DefRef) -> bool, near: &dyn Fn(u32) -> bool) -> Climb {
        let mut level: Vec<String> = vec![start.to_string()];
        let mut seen: BTreeSet<String> = level.iter().cloned().collect();
        let (mut sure, mut open) = (true, false);
        for depth in 0..CHAIN {
            if depth > 0 || !above {
                let mut found: Vec<DefRef> = self.defs_by_owners(fam, key, &level).filter(|d| ok(d) && !self.def(*d).top()).collect();
                if found.iter().any(|d| d.file == fi) {
                    return Climb::Here;
                }
                if found.iter().any(|d| near(d.file)) {
                    found.retain(|d| near(d.file));
                }
                // 몸이 있으면 몸 없는 선언(extern · pure virtual)은 보지 않는다
                if found.iter().any(|d| self.def(*d).kind() != crate::spec::Kind::Proto) {
                    found.retain(|d| self.def(*d).kind() != crate::spec::Kind::Proto);
                }
                found.dedup_by_key(|d| d.file);
                if !found.is_empty() {
                    let one = found.len() == 1 && level.iter().all(|c| self.defs(fam, c).filter(|d| self.def(*d).kind().holds()).map(|d| d.file).collect::<BTreeSet<u32>>().len() == 1);
                    return Climb::Found(found, sure && one);
                }
            }
            let up = self.above(fam, &level, fi, near);
            (sure, open) = (sure && up.sure, open || up.open);
            let next: Vec<String> = up.homes.iter().flat_map(|d| self.def(*d).bases().iter().map(|b| spec.key(b))).filter(|b| seen.insert(b.clone())).collect();
            if next.is_empty() {
                break;
            }
            level = next;
        }
        if open {
            Climb::Open
        } else {
            Climb::Closed
        }
    }

    /// 이 이름들의 클래스 정의 — 같은 이름이 여러 파일이면 가까운 파일 것만
    fn above(&self, fam: &'r Fam, level: &[String], fi: u32, near: &dyn Fn(u32) -> bool) -> Homes {
        let mut out = Homes { homes: Vec::new(), sure: true, open: false };
        for c in level {
            let mut homes: Vec<DefRef> = self.defs(fam, c).filter(|d| self.def(*d).kind().holds()).collect();
            out.open |= homes.is_empty();
            if homes.iter().any(|d| d.file != homes[0].file) {
                out.sure = false;
                let mine = |d: &DefRef| d.file == fi || near(d.file);
                if homes.iter().any(mine) {
                    homes.retain(mine);
                }
            }
            out.homes.extend(homes);
        }
        out
    }

    /// 받는 쪽 글(extract/sv.rs receiver — `C.b[]` · `^a.b`)이 가리키는 클래스의 이름 열쇠. owner = 부름을 둘러싼 클래스.
    /// 빈 글 = 클래스 값이 아니다, None = 모른다(저장소에 없는 타입 이름 — 타입 매개변수 · typedef 도)
    pub(super) fn value_class(&self, spec: &Spec, fam: &'r Fam, owner: Option<&str>, value: &str, fi: u32, near: &dyn Fn(u32) -> bool) -> Option<String> {
        let mut steps = value.split('.');
        let first = steps.next()?;
        let mut at = match first.strip_prefix('^') {
            Some(field) => self.field_class(spec, fam, &spec.key(owner?), field, fi, near)?,
            None => first.to_string(),
        };
        for field in steps {
            if at.is_empty() {
                return None;
            }
            at = self.field_class(spec, fam, &spec.key(&at), field, fi, near)?;
        }
        let key = spec.key(&at);
        (at.is_empty() || self.holders(fam, &key).is_some()).then_some(key)
    }

    /// 클래스 class 의 필드 field(`x` · 하나를 골라 낸 `x[]` · 두 겹에서 `x[][]`)에 적은 타입 — 자기 클래스부터 부모 쪽으로. 빈 글 = 클래스 값이 아니다
    fn field_class(&self, spec: &Spec, fam: &'r Fam, class: &str, field: &str, fi: u32, near: &dyn Fn(u32) -> bool) -> Option<String> {
        // 겹의 수가 같아야 클래스 값이다 — 덜 골라 냈으면 아직 배열이다
        let layers = |t: &str| (t.len() - t.trim_end_matches("[]").len()) / 2;
        let name = field.trim_end_matches("[]");
        let mut level = vec![class.to_string()];
        let mut seen: BTreeSet<String> = level.iter().cloned().collect();
        for _ in 0..CHAIN {
            let homes = self.above(fam, &level, fi, near).homes;
            let mut found: Option<&str> = None;
            for d in &homes {
                let fields = self.fields_of(d.file, d.part as usize);
                let own = self.def(*d).name();
                let from = fields.partition_point(|f| (f.0.as_str(), f.1.as_str()) < (own, name));
                for f in fields[from..].iter().take_while(|f| f.0 == own && f.1 == name) {
                    if found.is_some_and(|t| t != f.2) {
                        return None;
                    }
                    found = Some(&f.2);
                }
            }
            if let Some(ty) = found {
                return Some(if layers(ty) == layers(field) { ty.trim_end_matches("[]").to_string() } else { String::new() });
            }
            level = homes.iter().flat_map(|d| self.def(*d).bases().iter().map(|b| spec.key(b))).filter(|b| seen.insert(b.clone())).collect();
            if level.is_empty() {
                break;
            }
        }
        None
    }

    /// 저장소 밖 타입 ty 의 자식 클래스들이 둔 key — 밖 타입 변수로 부르면 그 가운데 하나가 불릴 수 있다
    pub(super) fn overrides(&self, spec: &Spec, fam: &'r Fam, ty: &str, key: &str, fi: u32, ok: &dyn Fn(&DefRef) -> bool) -> Vec<DefRef> {
        let mut out: Vec<DefRef> = self
            .defs(fam, key)
            .filter(|d| d.file != fi && ok(d) && !self.def(*d).top())
            .filter(|d| self.ancestors(spec, fam, vec![spec.key(self.def(*d).container().rsplit('.').next().unwrap_or(""))], CHAIN).contains(ty))
            .collect();
        out.dedup_by_key(|d| d.file);
        out
    }
}

struct Homes {
    homes: Vec<DefRef>,
    /// 이름마다 한 파일에만 있다
    sure: bool,
    /// 저장소에 없는 이름이 있다
    open: bool,
}
