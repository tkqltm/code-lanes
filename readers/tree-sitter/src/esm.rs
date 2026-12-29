//! JS · TS 모듈이 밖으로 내놓는 이름(lang.json es_exports) — 맨 위 문장만 걸어 읽는다. 내보내지 않은 함수, 다른 함수 안의 함수, `inst.parse = () => …` 처럼
//! 속성에 넣은 함수는 이름이 같아도 그 모듈의 것이 아니다. 이것을 모르면 `export *` 를 따라가다 우연히 같은 이름에 선다.
//!
//! CommonJS 는 `module.exports = f` · `module.exports = { a: b }` · `exports.a = b` 처럼 밖 이름과 안 이름이 다른 것만 읽는다(같은 것은 정의 이름이 곧 그 이름이다).

use crate::extract::text;
use std::collections::HashSet;
use tree_sitter::Node;

/// 밖 이름이 가리키는 것
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// 이 문장에서 선언한 이름 — 이름 노드의 자리
    Here(usize),
    /// 이 파일 맨 위의 이름(선언했거나 가져온 것)
    Name(String),
    /// 다른 모듈에서 받아 그대로 내보내는 이름(`export { a as b } from './m'` 의 b)
    From(String),
    /// `export default memo(Foo)` 의 Foo — 감싼 것일 수도, 그냥 넘긴 것일 수도 있다
    Wrapped(String),
    /// 이름 없는 값(`export default { … }`)
    Value,
}

#[derive(Default)]
pub struct Exports {
    /// import · export 문장이 있다 — 적지 않은 이름은 밖에서 못 쓴다
    pub module: bool,
    /// 맨 위에서 선언한 이름 노드들의 자리
    pub tops: HashSet<usize>,
    /// (밖 이름, 가리키는 것)
    pub out: Vec<(String, What)>,
}

pub const DEFAULT: &str = "default";
/// `module.exports = x` 의 밖 이름
pub const CJS: &str = "exports";

pub fn read(root: Node, src: &str) -> Exports {
    let mut e = Exports::default();
    let mut c = root.walk();
    for n in root.named_children(&mut c) {
        match n.kind() {
            "import_statement" => e.module = true,
            "export_statement" => {
                e.module = true;
                exported(n, src, &mut e);
            }
            "expression_statement" => {
                commonjs(n, src, &mut e);
                declared(n, &mut |x| {
                    e.tops.insert(x.start_byte());
                });
            }
            _ => declared(n, &mut |x| {
                e.tops.insert(x.start_byte());
            }),
        }
    }
    e
}

fn exported(n: Node, src: &str, e: &mut Exports) {
    let has = |word: &str| (0..n.child_count()).any(|i| n.child(i as u32).is_some_and(|c| c.kind() == word));
    let name = |n: Node| unquoted(text(n, src));
    let from = n.child_by_field_name("source").is_some();
    if has("default") || has("=") {
        let out = if has("=") { CJS } else { DEFAULT };
        if let Some(d) = n.child_by_field_name("declaration") {
            let mut found = What::Value;
            declared(d, &mut |x| {
                e.tops.insert(x.start_byte());
                found = What::Here(x.start_byte());
            });
            e.out.push((out.into(), found));
            return;
        }
        let mut c = n.walk();
        let last = n.named_children(&mut c).filter(|x| x.kind() != "comment").last();
        for what in last.map_or(vec![What::Value], |v| value(v, src)) {
            e.out.push((out.into(), what));
        }
        return;
    }
    if let Some(d) = n.child_by_field_name("declaration") {
        declared(d, &mut |x| {
            e.tops.insert(x.start_byte());
            e.out.push((name(x), What::Here(x.start_byte())));
        });
        return;
    }
    let mut c = n.walk();
    for x in n.named_children(&mut c) {
        match x.kind() {
            "export_clause" => {
                let mut c = x.walk();
                for s in x.named_children(&mut c).filter(|s| s.kind() == "export_specifier") {
                    let Some(inner) = s.child_by_field_name("name") else { continue };
                    let out = name(s.child_by_field_name("alias").unwrap_or(inner));
                    let what = if from { What::From(out.clone()) } else { What::Name(name(inner)) };
                    e.out.push((out, what));
                }
            }
            "namespace_export" => {
                if let Some(n) = x.named_child(0) {
                    e.out.push((name(n), What::From(name(n))));
                }
            }
            _ => {}
        }
    }
}

/// `module.exports = x` · `module.exports = { a: b }` · `exports.a = b` · `module.exports.a = b`
fn commonjs(n: Node, src: &str, e: &mut Exports) {
    let Some(a) = n.named_child(0).filter(|a| a.kind() == "assignment_expression") else { return };
    let (Some(left), Some(right)) = (a.child_by_field_name("left"), a.child_by_field_name("right")) else { return };
    let left: String = text(left, src).split_whitespace().collect();
    let ident = |n: Node| (n.kind() == "identifier").then(|| text(n, src).to_string());
    if left == "module.exports" {
        if matches!(right.kind(), "identifier" | "call_expression") {
            e.out.extend(value(right, src).into_iter().map(|w| (CJS.to_string(), w)));
        }
        if right.kind() == "object" {
            let mut c = right.walk();
            for p in right.named_children(&mut c).filter(|p| p.kind() == "pair") {
                let (Some(k), Some(v)) = (p.child_by_field_name("key"), p.child_by_field_name("value").and_then(ident)) else { continue };
                let k = unquoted(text(k, src));
                if k != v {
                    e.out.push((k, What::Name(v)));
                }
            }
        }
    } else if let Some(k) = left.strip_prefix("module.").unwrap_or(&left).strip_prefix("exports.").filter(|k| !k.contains(['.', '['])) {
        if let Some(v) = ident(right).filter(|v| v != k) {
            e.out.push((k.to_string(), What::Name(v)));
        }
    }
}

/// `export default 식` 의 식 — 이름 하나면 그것, 부름이면 넘긴 이름들
fn value(mut v: Node, src: &str) -> Vec<What> {
    while matches!(v.kind(), "parenthesized_expression" | "as_expression" | "satisfies_expression" | "non_null_expression" | "type_assertion") {
        let inner = if v.kind() == "type_assertion" { v.named_child(v.named_child_count().saturating_sub(1) as u32) } else { v.named_child(0) };
        match inner {
            Some(i) => v = i,
            None => break,
        }
    }
    if v.kind() == "identifier" {
        return vec![What::Name(text(v, src).to_string())];
    }
    let mut out = vec![What::Value];
    let mut stack = vec![(v, false)];
    while let Some((n, passed)) = stack.pop() {
        match n.kind() {
            "identifier" if passed => out.push(What::Wrapped(text(n, src).to_string())),
            "call_expression" if out.len() < 16 => {
                stack.extend(n.child_by_field_name("function").map(|f| (f, false)));
                if let Some(a) = n.child_by_field_name("arguments") {
                    let mut c = a.walk();
                    stack.extend(a.named_children(&mut c).map(|x| (x, true)));
                }
            }
            _ => {}
        }
    }
    out
}

/// 선언문이 맨 위에 묶는 이름들
fn declared(n: Node, f: &mut dyn FnMut(Node)) {
    match n.kind() {
        "lexical_declaration" | "variable_declaration" => {
            let mut c = n.walk();
            for name in n.named_children(&mut c).filter_map(|d| d.child_by_field_name("name")) {
                bound(name, f);
            }
        }
        "ambient_declaration" | "expression_statement" => {
            let mut c = n.walk();
            for x in n.named_children(&mut c) {
                declared(x, f);
            }
        }
        k if k.ends_with("_declaration") || matches!(k, "function_signature" | "internal_module" | "module") => {
            if let Some(name) = n.child_by_field_name("name") {
                f(name);
            }
        }
        _ => {}
    }
}

/// 구조 풀기가 묶는 이름들
fn bound(n: Node, f: &mut dyn FnMut(Node)) {
    match n.kind() {
        "identifier" | "shorthand_property_identifier_pattern" => f(n),
        "pair_pattern" => n.child_by_field_name("value").into_iter().for_each(|v| bound(v, f)),
        "assignment_pattern" | "object_assignment_pattern" => n.child_by_field_name("left").into_iter().for_each(|v| bound(v, f)),
        "object_pattern" | "array_pattern" | "rest_pattern" => {
            let mut c = n.walk();
            for x in n.named_children(&mut c) {
                bound(x, f);
            }
        }
        _ => {}
    }
}

fn unquoted(t: &str) -> String {
    t.trim_matches(['"', '\'']).to_string()
}
