//! 이름의 뜻이 적은 자리로만 정해지는 언어(Zig)의 증명 — extract/chain.rs 가 적은 칸 글을 한 칸씩 따라가 부름의 과녁을 하나로 정한다.
//!
//! Zig 는 바깥 이름을 가리지 못하고(같은 이름이면 컴파일이 안 된다) 상속 · 겹이름이 없어, 칸마다 답이 하나 아니면 모름이다.
//! 한 묶음(파일 · `const Foo = struct { … }` · 타입을 돌려주는 함수)은 (파일, 담는 곳 이름들)로 가리킨다.
//! 하나라도 모르는 칸이 있으면 증명하지 않는다: 저장소 밖 가져오기 · 빌드 스크립트가 정한 꾸러미 이름 · `anytype` · 컴파일 때 고르는 값 · 한 자리에 같은 이름 정의가 둘.
//! 받는 쪽이 표준 라이브러리 타입의 값으로 증명되면 이름만 보고 이은 저장소 안 짐작은 틀린 것이라 뺀다(저장소 타입에 메서드를 덧붙이는 문법이 없다).

use super::View;
use crate::extract::Part;
use crate::spec::Spec;
use crate::tables::{DefRef, Fam};
use std::collections::HashMap;

/// 묶음 하나
#[derive(Clone, PartialEq, Debug)]
struct Nest {
    file: u32,
    path: Vec<String>,
}

/// 칸 글 하나가 뜻하는 것
#[derive(Clone)]
enum Ent {
    Type(Nest),
    /// 그 타입의 값. 수는 배열 · 조각이 몇 겹인가
    Value(Nest, u8),
    Func(DefRef),
    /// 표준 라이브러리(`@import("std")`)의 것. 참이면 타입 인자를 받은 것이라 그 필드 · 반환값은 저장소 타입일 수 있다
    Std(bool),
}

/// 부름 하나를 푼 것
pub(super) enum Found {
    Def(DefRef, &'static str),
    /// 받는 쪽이 표준 라이브러리 타입의 값이다 — 저장소 안 과녁이 있을 수 없다
    Std,
}

pub(super) struct Decls<'v, 'r> {
    pub v: &'v View<'r>,
    pub spec: &'v Spec,
    pub fam: &'r Fam,
    pub part: &'v Part,
    pub fi: u32,
    memo: HashMap<(u32, String, String), Option<Ent>>,
}

/// 함수 · 필드를 따라가는 깊이
const DEEP: u8 = 32;

impl<'v, 'r> Decls<'v, 'r> {
    pub(super) fn new(v: &'v View<'r>, spec: &'v Spec, fam: &'r Fam, part: &'v Part, fi: u32) -> Self {
        Decls { v, spec, fam, part, fi, memo: HashMap::new() }
    }

    /// 부름 하나의 과녁과 방식
    pub(super) fn hit(&mut self, ci: usize) -> Option<Found> {
        let c = &self.part.calls[ci];
        if c.broken || c.not_a_call || c.unsure {
            return None;
        }
        let (head, path) = match c.made.as_deref().and_then(|m| m.split_once('^')) {
            Some((h, p)) => (Some(h), p),
            None => (c.made.as_deref(), c.caller.and_then(|i| self.part.defs.get(i as usize)).map_or("", |d| d.container.as_str())),
        };
        let at = Nest { file: self.fi, path: path.split('.').filter(|x| !x.is_empty()).map(String::from).collect() };
        let head = head.filter(|h| !h.is_empty());
        let (ent, how) = if c.recv.is_none() {
            if head.is_some() {
                return None; // 지역 변수를 부른 것
            }
            (self.outward(&at, &c.name, 0)?, "typed-func")
        } else {
            let head = head.filter(|h| *h != "?")?;
            let on = self.eval(&at, head, 0)?;
            let how = match &on {
                Ent::Std(_) => return Some(Found::Std),
                Ent::Type(_) => "typed-static",
                _ if head.split('/').any(|s| s.starts_with('(')) => "typed-chain",
                _ => "typed-recv",
            };
            (self.step(on, &c.name, 0)?, how)
        };
        match ent {
            Ent::Func(d) if !c.new => Some(Found::Def(d, how)),
            Ent::Type(n) if c.new => Some(Found::Def(self.nest_def(&n)?, "typed-new")),
            _ => None,
        }
    }

    fn key(&self, s: &str) -> String {
        self.spec.key(s)
    }

    /// 묶음에 바로 적은 정의 하나 — 같은 이름이 둘 이상이면(갈래마다 다른 정의 · 함수마다 둔 같은 이름) Err
    fn def_in(&self, n: &Nest, name: &str) -> Result<Option<DefRef>, ()> {
        let owner = n.path.join(".");
        let mut it = self.v.defs_in_file(self.fam, &self.key(name), n.file).filter(|d| {
            let def = self.v.def(*d);
            def.name() == name && def.container() == owner && !def.bases_full().iter().any(|b| b == super::members::ANON_BODY)
        });
        match (it.next(), it.next()) {
            (Some(_), Some(_)) => Err(()),
            (d, _) => Ok(d),
        }
    }

    /// 묶음을 정한 정의 — 파일 자체면 없다
    fn nest_def(&self, n: &Nest) -> Option<DefRef> {
        let (last, up) = n.path.split_last()?;
        let d = self.def_in(&Nest { file: n.file, path: up.to_vec() }, last).ok()??;
        self.v.def(d).kind().holds().then_some(d)
    }

    /// 묶음에 적은 `const` · `var`(name) 나 필드(`.name`)의 칸 글
    fn noted(&self, n: &Nest, name: &str) -> Option<&'r str> {
        let owner = n.path.join(".");
        let all = self.v.fields_of(n.file, 0);
        let i = all.partition_point(|(o, x, _)| (o.as_str(), x.as_str()) < (owner.as_str(), name));
        all.get(i).filter(|(o, x, _)| *o == owner && x == name).map(|f| f.2.as_str())
    }

    /// 묶음 안의 이름 — 정의 · const. 없으면 Ok(None), 있는데 모르면 Err
    fn decl(&mut self, n: &Nest, name: &str, depth: u8) -> Result<Option<Ent>, ()> {
        let noted = self.noted(n, name);
        match (self.def_in(n, name)?, noted) {
            (Some(_), Some(_)) => Err(()),
            (Some(d), None) => {
                let def = self.v.def(d);
                if def.kind().holds() {
                    let mut path = n.path.clone();
                    path.push(name.to_string());
                    return Ok(Some(Ent::Type(Nest { file: n.file, path })));
                }
                if def.kind().callable() { Ok(Some(Ent::Func(d))) } else { Err(()) }
            }
            (None, Some(t)) => self.eval(n, t, depth + 1).map(Some).ok_or(()),
            (None, None) => Ok(None),
        }
    }

    /// 받는 쪽 없는 이름 — 안쪽 묶음부터 파일 맨 위까지
    fn outward(&mut self, at: &Nest, name: &str, depth: u8) -> Option<Ent> {
        for i in (0..=at.path.len()).rev() {
            if let Some(e) = self.decl(&Nest { file: at.file, path: at.path[..i].to_vec() }, name, depth).ok()? {
                return Some(e);
            }
        }
        None
    }

    /// 칸 글을 at 자리에서 푼다
    fn eval(&mut self, at: &Nest, text: &str, depth: u8) -> Option<Ent> {
        if depth > DEEP || text.starts_with('?') {
            return None;
        }
        let k = (at.file, at.path.join("."), text.to_string());
        if let Some(e) = self.memo.get(&k) {
            return e.clone();
        }
        self.memo.insert(k.clone(), None);
        let e = self.eval_new(at, text, depth);
        self.memo.insert(k, e.clone());
        e
    }

    fn eval_new(&mut self, at: &Nest, text: &str, depth: u8) -> Option<Ent> {
        let mut ops = text.split('/');
        let head = ops.next()?;
        let mut last = head;
        let mut cur = if head == "@" {
            Ent::Type(at.clone())
        } else if head == "\"std\"" {
            Ent::Std(false)
        } else if let Some(p) = head.strip_prefix('"').and_then(|h| h.strip_suffix('"')) {
            Ent::Type(Nest { file: self.imported(at.file, &p.replace('|', "/"))?, path: Vec::new() })
        } else {
            self.outward(at, head, depth)?
        };
        for op in ops {
            cur = match cur {
                Ent::Std(open) => Ent::Std(match op {
                    // 타입을 돌려주는 함수는 대문자로 시작한다(`std.ArrayList(T)`). 그 밖의 부름은 타입 인자가 없을 때만 표준 라이브러리 타입의 값이다
                    "()" | "(T)" if last.starts_with(|c: char| c.is_ascii_uppercase()) => true,
                    "{}" | "][" => open,
                    "(T)" => return None,
                    _ if open => return None,
                    _ => false,
                }),
                cur => self.step(cur, op, depth)?,
            };
            last = op;
        }
        Some(cur)
    }

    /// `@import("길")` 이 가리키는 저장소 안 파일
    fn imported(&self, file: u32, path: &str) -> Option<u32> {
        let mut got: Option<u32> = None;
        for (p, res) in self.v.other(file).parts().zip(self.v.res_of(file)) {
            for (i, r) in p.imports().zip(res) {
                if i.path() != Some(path) {
                    continue;
                }
                let [t] = r.targets.as_slice() else { return None };
                if r.external || r.scope || got.is_some_and(|g| g != *t) || !self.v.path(*t).ends_with(".zig") {
                    return None;
                }
                got = Some(*t);
            }
        }
        got
    }

    fn step(&mut self, cur: Ent, op: &str, depth: u8) -> Option<Ent> {
        match (cur, op) {
            (Ent::Type(n), "{}") => Some(Ent::Value(n, 0)),
            (Ent::Value(n, d), "][") => Some(Ent::Value(n, d + 1)),
            (Ent::Value(n, d), "[]") => Some(Ent::Value(n, d.checked_sub(1)?)),
            (Ent::Func(d), "()" | "(T)") => {
                let def = self.v.def(d);
                let ret = def.ret()?;
                let mut at = Nest { file: d.file, path: def.container().split('.').filter(|x| !x.is_empty()).map(String::from).collect() };
                if ret == "type/{}" {
                    // 타입을 돌려주는 함수 — 그 자리에서 적은 묶음(@scope)이 있을 때만
                    at.path.push(def.name().to_string());
                    let owner = at.path.join(".");
                    let any = self.v.fields_of(d.file, 0).iter().any(|f| f.0 == owner) || self.v.other(d.file).parts().any(|p| p.defs().any(|x| x.container() == owner));
                    return any.then_some(Ent::Type(at));
                }
                self.eval(&at, ret, depth + 1)
            }
            (_, "()" | "(T)" | "{}" | "[]" | "][") => None,
            (Ent::Type(n), name) => self.decl(&n, name, depth).ok()?,
            (Ent::Value(n, 0), name) => {
                if let Some(t) = self.noted(&n, &format!(".{name}")) {
                    return self.eval(&n, t, depth + 1);
                }
                // 값에 점을 찍어 부를 수 있는 것은 그 타입의 함수뿐이다
                self.decl(&n, name, depth).ok()?.filter(|e| matches!(e, Ent::Func(_)))
            }
            _ => None,
        }
    }
}
