//! 받는 값의 타입이 소스에 적혀 있을 때만 `x.m()` 을 푼다 — 컴파일러의 타입 추론은 하지 않는다.
//! 적힌 곳: 매개변수 · `let x: T` · 구조체 필드 · self · 부른 함수가 적어 둔 돌려주는 타입 · 구조체 글자.
//! 구체 타입은 그 타입의 고유 메서드 하나로만, `dyn` · `impl` · 트레이트로 묶인 제네릭은 트레이트의 선언으로.
//! 하나로 정해지지 않으면 내지 않는다. 나오는 줄은 모두 짐작 등급이다(지도는 안 그린다).

use super::*;

/// 소스에서 읽어 낸 타입
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ty {
    /// 작업 공간의 구조체 · 열거형 · 유니온
    Item(DefId),
    /// `dyn` · `impl` · 제네릭 묶음에 적힌 트레이트들
    Traits(Vec<DefId>),
    /// Box · Rc · Arc 안 — 껍데기가 가진 이름의 메서드는 껍데기 것이다
    Ptr(Box<Ty>),
    /// Result<T> · Option<T> — `?` · unwrap · `Some(x)` · `Ok(x)` 로 벗길 때만 T
    Fallible(Box<Ty>),
}

/// 껍데기(Box · Rc · Arc) 자신이나 표준 프렐류드 트레이트가 가진 이름 — 껍데기를 거친 받는 값에서는 안쪽 메서드로 보지 않는다
const WRAPPER_METHODS: &[&str] = &[
    "clone", "clone_from", "clone_into", "as_ref", "as_mut", "borrow", "borrow_mut", "into", "from", "try_into", "try_from", "eq", "ne", "cmp", "partial_cmp", "lt", "le", "gt", "ge", "max", "min", "clamp", "hash", "fmt", "to_owned",
    "to_string", "default", "type_id", "drop", "deref", "deref_mut", "as_ptr", "ptr_eq", "strong_count", "weak_count", "new", "pin", "leak", "into_inner", "downcast", "downcast_ref", "downcast_mut", "try_unwrap", "unwrap_or_clone",
    "make_mut", "get_mut", "into_raw", "from_raw", "downgrade", "upgrade", "as_pin_ref", "as_pin_mut", "iter", "into_iter",
];

/// 식 · 타입을 따라 들어가는 깊이 한도
const DEPTH: usize = 24;

impl World {
    fn traits_of<'a>(&self, scope: ScopeId, paths: impl Iterator<Item = (&'a [String], bool)>) -> Option<Ty> {
        let found: Vec<DefId> = paths
            .filter_map(|(p, lead)| match self.resolve(scope, p, lead, Ns::Ty, None, 0) {
                Res::Def(d) if matches!(self.defs[d].kind, DK::Trait(_)) => Some(d),
                _ => None,
            })
            .collect();
        (!found.is_empty()).then_some(Ty::Traits(found))
    }

    fn bound_traits(&self, scope: ScopeId, bounds: &Punctuated<syn::TypeParamBound, Token![+]>) -> Option<Ty> {
        let paths: Vec<(Vec<String>, bool)> = bounds
            .iter()
            .filter_map(|b| match b {
                syn::TypeParamBound::Trait(t) if matches!(t.modifier, syn::TraitBoundModifier::None) => Some((path_segs(&t.path), t.path.leading_colon.is_some())),
                _ => None,
            })
            .collect();
        self.traits_of(scope, paths.iter().map(|(p, l)| (p.as_slice(), *l)))
    }

    pub(crate) fn type_of(&self, t: &syn::Type, scope: ScopeId, bounds: &Bounds, self_ty: Option<&Ty>, depth: usize) -> Option<Ty> {
        if depth > DEPTH {
            return None;
        }
        let again = |t: &syn::Type| self.type_of(t, scope, bounds, self_ty, depth + 1);
        match t {
            syn::Type::Reference(r) => again(&r.elem),
            syn::Type::Paren(p) => again(&p.elem),
            syn::Type::Group(g) => again(&g.elem),
            syn::Type::TraitObject(o) => self.bound_traits(scope, &o.bounds),
            syn::Type::ImplTrait(i) => self.bound_traits(scope, &i.bounds),
            syn::Type::Path(tp) if tp.qself.is_none() => {
                let segs = path_segs(&tp.path);
                let lead = tp.path.leading_colon.is_some();
                let first = segs.first()?;
                if !lead {
                    if first == "Self" {
                        return if segs.len() == 1 { self_ty.cloned() } else { None };
                    }
                    if let Some(bs) = bounds.get(first) {
                        return if segs.len() == 1 { self.traits_of(scope, bs.iter().map(|(p, l)| (p.as_slice(), *l))) } else { None };
                    }
                }
                match self.resolve(scope, &segs, lead, Ns::Ty, None, 0) {
                    Res::Def(d) => match &self.defs[d].kind {
                        DK::Struct | DK::Enum(_) | DK::Union => return Some(Ty::Item(d)),
                        DK::Trait(_) => return Some(Ty::Traits(vec![d])),
                        DK::Alias(..) => {
                            if let Some(x) = self.alias_target(d) {
                                return Some(Ty::Item(x));
                            }
                        }
                        _ => return None,
                    },
                    Res::Variant(..) => return None,
                    _ => {}
                }
                // 작업 공간 밖 이름 가운데 벗길 수 있는 것(`type Result<T> = …` 별칭도 이름으로)
                let last = tp.path.segments.last()?;
                let syn::PathArguments::AngleBracketed(a) = &last.arguments else { return None };
                let inner = a.args.iter().find_map(|g| match g {
                    syn::GenericArgument::Type(t) => Some(t),
                    _ => None,
                })?;
                match last.ident.to_string().as_str() {
                    "Box" | "Rc" | "Arc" => Some(Ty::Ptr(Box::new(again(inner)?))),
                    "Option" | "Result" => Some(Ty::Fallible(Box::new(again(inner)?))),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn written_type(&self, w: &Written, self_ty: Option<&Ty>) -> Option<Ty> {
        self.type_of(&w.ty, w.scope, &w.bounds, self_ty, 0)
    }

    /// 서명의 돌려주는 타입. async 는 `.await` 했을 때만, 아니면 그 값은 Future 라 모른다.
    fn returns(&self, sig: &Sig, self_ty: Option<&Ty>, awaited: bool) -> Option<Ty> {
        if sig.is_async != awaited {
            return None;
        }
        self.written_type(sig.ret.as_ref()?, self_ty)
    }

    /// 받는 값의 타입에서 `name` 이 메서드 하나로 정해지면 (정의 파일, 서명, 그 메서드의 Self). from = 부르는 곳.
    pub(crate) fn method(&self, ty: &Ty, name: &str, from: ScopeId) -> Option<(usize, &Sig, Ty)> {
        match ty {
            Ty::Item(d) => {
                let all = self.assoc.get(&(*d, name.to_string()))?;
                let sig = |im: usize, it: usize| self.impl_sigs.get(&(im, it)).filter(|s| s.recv != Recv::None);
                let own: Vec<(usize, &Sig)> = all
                    .iter()
                    .filter(|(im, _)| self.impls[*im].trait_path.is_none())
                    .filter_map(|&(im, it)| sig(im, it).filter(|s| self.visible(&s.vis, self.scopes[self.impls[im].scope].krate, (from, self.scopes[from].krate))).map(|s| (im, s)))
                    .collect();
                let [(im, found)] = own[..] else { return None };
                // 값으로 받는 트레이트 메서드(self)는 고유 &self 보다 먼저 골라진다 — 그런 짝이 있으면 모른다고 둔다
                let by_value = found.recv == Recv::Ref && all.iter().any(|&(i, it)| self.impls[i].trait_path.is_some() && sig(i, it).is_some_and(|s| s.recv == Recv::Value));
                (!by_value).then(|| (self.impls[im].file, found, ty.clone()))
            }
            Ty::Traits(ds) => {
                let hits: Vec<(DefId, &Sig)> = ds
                    .iter()
                    .filter_map(|&d| {
                        let DK::Trait(items) = &self.defs[d].kind else { return None };
                        let i = items.iter().position(|x| x.0 == name)?;
                        self.trait_sigs.get(&(d, i)).filter(|s| s.recv != Recv::None).map(|s| (d, s))
                    })
                    .collect();
                let [(d, found)] = hits[..] else { return None };
                Some((self.defs[d].file, found, Ty::Traits(vec![d])))
            }
            Ty::Ptr(inner) => (!WRAPPER_METHODS.contains(&name)).then(|| self.method(inner, name, from)).flatten(),
            Ty::Fallible(_) => None,
        }
    }
}

/// 패턴이 묶는 이름 모두
#[derive(Default)]
struct Bound(Vec<String>);

impl<'a> Visit<'a> for Bound {
    fn visit_pat_ident(&mut self, p: &'a syn::PatIdent) {
        self.0.push(p.ident.to_string());
        visit::visit_pat_ident(self, p);
    }
}

impl Walker<'_> {
    /// 지역 값: 없으면 None, 있는데 타입을 모르면 Some(None)
    pub(crate) fn var(&self, name: &str) -> Option<&Option<Ty>> {
        let floor = self.barriers.last().copied().unwrap_or(0);
        self.vars[floor..].iter().rev().find_map(|s| s.get(name))
    }

    pub(crate) fn set(&mut self, name: String, ty: Option<Ty>) {
        if let Some(top) = self.vars.last_mut() {
            top.insert(name, ty);
        }
    }

    pub(crate) fn shadow(&mut self, pat: &Pat) {
        let mut b = Bound::default();
        b.visit_pat(pat);
        for n in b.0 {
            self.set(n, None);
        }
    }

    pub(crate) fn bind(&mut self, pat: &Pat, ty: Option<Ty>) {
        match pat {
            Pat::Ident(p) => {
                if let Some((_, sub)) = &p.subpat {
                    self.shadow(sub);
                }
                self.set(p.ident.to_string(), ty);
            }
            Pat::Type(t) => {
                let ty = self.written(&t.ty);
                self.bind(&t.pat, ty);
            }
            Pat::Reference(r) => self.bind(&r.pat, ty),
            Pat::Paren(p) => self.bind(&p.pat, ty),
            Pat::TupleStruct(t) if t.elems.len() == 1 && t.path.segments.last().is_some_and(|s| s.ident == "Some" || s.ident == "Ok") => match ty {
                Some(Ty::Fallible(inner)) => self.bind(&t.elems[0], Some(*inner)),
                _ => self.shadow(pat),
            },
            _ => self.shadow(pat),
        }
    }

    pub(crate) fn written(&self, t: &syn::Type) -> Option<Ty> {
        self.w.type_of(t, self.scope, &self.bounds, self.self_type().as_ref(), 0)
    }

    fn self_type(&self) -> Option<Ty> {
        if self.in_trait {
            self.cur_trait.map(|d| Ty::Traits(vec![d]))
        } else {
            self.ctx.self_ty.map(Ty::Item)
        }
    }

    /// 식의 타입 — 적힌 것에서만
    pub(crate) fn ty_of(&self, e: &Expr, depth: usize) -> Option<Ty> {
        if depth > DEPTH {
            return None;
        }
        match e {
            Expr::Paren(x) => self.ty_of(&x.expr, depth + 1),
            Expr::Group(x) => self.ty_of(&x.expr, depth + 1),
            Expr::Reference(x) => self.ty_of(&x.expr, depth + 1),
            Expr::Unary(x) if matches!(x.op, syn::UnOp::Deref(_)) => match self.ty_of(&x.expr, depth + 1)? {
                Ty::Ptr(inner) => Some(*inner),
                t => Some(t),
            },
            Expr::Path(p) if p.qself.is_none() => {
                let segs = path_segs(&p.path);
                let lead = p.path.leading_colon.is_some();
                if segs.len() == 1 && !lead {
                    if segs[0] == "self" {
                        return self.self_type();
                    }
                    if let Some(t) = self.var(&segs[0]) {
                        return t.clone();
                    }
                }
                // 단위 구조체 · 단위 변형
                match self.w.resolve(self.scope, &segs, lead, Ns::Val, Some(&self.ctx), 0) {
                    Res::Def(d) if matches!(self.w.defs[d].kind, DK::Struct) => Some(Ty::Item(d)),
                    Res::Variant(d, _) => Some(Ty::Item(d)),
                    _ => None,
                }
            }
            Expr::Field(f) => {
                let syn::Member::Named(name) = &f.member else { return None };
                let mut base = self.ty_of(&f.base, depth + 1)?;
                while let Ty::Ptr(inner) = base {
                    base = *inner;
                }
                let Ty::Item(d) = base else { return None };
                self.w.written_type(self.w.field_types.get(&(d, name.to_string()))?, Some(&Ty::Item(d)))
            }
            Expr::Try(t) => match self.ty_of(&t.expr, depth + 1)? {
                Ty::Fallible(inner) => Some(*inner),
                _ => None,
            },
            Expr::Await(a) => match &*a.base {
                Expr::Call(c) => self.call_type(c, true),
                Expr::MethodCall(m) => self.method_type(m, true, depth + 1),
                _ => None,
            },
            Expr::Call(c) => self.call_type(c, false),
            Expr::MethodCall(m) => self.method_type(m, false, depth + 1),
            Expr::Struct(s) if s.qself.is_none() => match self.w.resolve(self.scope, &path_segs(&s.path), s.path.leading_colon.is_some(), Ns::Ty, Some(&self.ctx), 0) {
                Res::Def(d) => match &self.w.defs[d].kind {
                    DK::Struct | DK::Union => Some(Ty::Item(d)),
                    DK::Alias(..) => self.w.alias_target(d).map(Ty::Item),
                    _ => None,
                },
                Res::Variant(d, _) => Some(Ty::Item(d)),
                _ => None,
            },
            Expr::Cast(c) => self.written(&c.ty),
            _ => None,
        }
    }

    /// `path(..)` 의 타입
    fn call_type(&self, c: &syn::ExprCall, awaited: bool) -> Option<Ty> {
        let Expr::Path(p) = &*c.func else { return None };
        if p.qself.is_some() {
            return None;
        }
        let segs = path_segs(&p.path);
        let lead = p.path.leading_colon.is_some();
        if segs.len() == 1 && !lead && (self.var(&segs[0]).is_some() || self.local(&segs[0])) {
            return None; // 지역 클로저
        }
        match self.w.resolve(self.scope, &segs, lead, Ns::Val, Some(&self.ctx), 0) {
            Res::Def(d) => match &self.w.defs[d].kind {
                DK::Fn => self.w.returns(self.w.fn_sigs.get(&d)?, None, awaited),
                DK::Struct => Some(Ty::Item(d)),
                _ => None,
            },
            Res::Variant(d, _) => Some(Ty::Item(d)),
            Res::Assoc(im, it) => {
                let me = self.w.impl_self.get(im).copied().flatten().map(Ty::Item);
                self.w.returns(self.w.impl_sigs.get(&(im, it))?, me.as_ref(), awaited)
            }
            // `T::default()` · `T::from(x)` 는 T 를 만든다(derive · 트레이트 impl)
            _ if !awaited && segs.len() >= 2 && matches!(segs[segs.len() - 1].as_str(), "default" | "from") => {
                let d = match self.w.resolve(self.scope, &segs[..segs.len() - 1], lead, Ns::Ty, Some(&self.ctx), 0) {
                    Res::Def(d) => match &self.w.defs[d].kind {
                        DK::Struct | DK::Enum(_) | DK::Union => d,
                        _ => return None,
                    },
                    _ => return None,
                };
                let me = Ty::Item(d);
                let same = self.w.assoc.get(&(d, segs[segs.len() - 1].clone())).into_iter().flatten().all(|&(im, it)| {
                    self.w.impls[im].trait_path.is_some() && self.w.impl_sigs.get(&(im, it)).and_then(|s| self.w.returns(s, Some(&me), false)) == Some(me.clone())
                });
                same.then_some(me)
            }
            _ => None,
        }
    }

    /// `recv.name(..)` 의 타입
    fn method_type(&self, m: &syn::ExprMethodCall, awaited: bool, depth: usize) -> Option<Ty> {
        let recv = self.ty_of(&m.receiver, depth + 1)?;
        let name = m.method.to_string();
        if let Ty::Fallible(inner) = &recv {
            return match name.as_str() {
                "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else" | "unwrap_or_default" if !awaited => Some((**inner).clone()),
                "clone" if !awaited => Some(recv.clone()),
                _ => None,
            };
        }
        match self.w.method(&recv, &name, self.scope) {
            Some((_, sig, me)) => self.w.returns(sig, Some(&me), awaited),
            None => (name == "clone" && !awaited).then_some(recv),
        }
    }
}
