//! 괄호 언어에서 질의로 적기 어려운 둘.
//!
//! 하나, 맨 위 정의인지(`outermost`). 둘, Common Lisp 의 꾸러미가 남의 꾸러미 이름을 제 것으로 내놓는 길 — `(defpackage p (:use a) (:import-from b x))` · `(uiop:define-package p (:use-reexport a))` · `(reexport-from :a)`.
//! Part.fields 에 (꾸러미, 가져온 이름 — 통째로면 빈 글, 그것이 온 꾸러미)로 남긴다. 푸는 몫은 resolve.rs 의 package_rows.

use super::text;
use tree_sitter::Node;

/// `:shop.db` · `#:shop.db` · `"SHOP.DB"` → shop.db
fn plain(t: &str) -> String {
    t.trim_start_matches(['#', ':']).trim_matches('"').to_lowercase()
}

fn parts<'t>(n: Node<'t>) -> Vec<Node<'t>> {
    let mut c = n.walk();
    n.named_children(&mut c).filter(|x| !x.kind().contains("comment")).collect()
}

/// package = 이 파일의 꾸러미(`reexport-from` 이 더하는 곳)
pub(super) fn packages(root: Node, src: &str, package: Option<&str>) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for form in parts(root).into_iter().filter(|f| f.kind() == "list_lit") {
        let form = parts(form);
        let [head, name, rest @ ..] = &form[..] else { continue };
        let head = text(*head, src).to_lowercase();
        let (head, name) = (head.rsplit(':').next().unwrap_or(""), plain(text(*name, src)));
        match head {
            "defpackage" | "define-package" => {
                for option in rest.iter().filter(|o| o.kind() == "list_lit") {
                    let option: Vec<String> = parts(*option).into_iter().map(|x| plain(text(x, src))).collect();
                    match &option[..] {
                        [k, from, names @ ..] if k == "import-from" || k == "shadowing-import-from" => out.extend(names.iter().map(|n| (name.clone(), n.clone(), from.clone()))),
                        [k, all @ ..] if matches!(k.as_str(), "use" | "use-reexport" | "reexport" | "mix" | "mix-reexport") => out.extend(all.iter().map(|p| (name.clone(), String::new(), p.clone()))),
                        _ => {}
                    }
                }
            }
            "reexport-from" => out.extend(package.map(|p| (p.to_lowercase(), String::new(), name))),
            _ => {}
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 파일 맨 위이거나 `(define-library …)` · `(begin …)` · `(cond-expand (갈래 …))` 만 둘러싼 자리인가(`@outer` — Scheme `(define x 값)`).
/// 함수 안의 (define x 값)은 지역 이름이라 정의로 치지 않는다. 둘러싼 꼴마다 질의를 따로 적으면 목록이 겹칠수록 맞춰 볼 자리가 불어 느려진다
pub(super) fn outermost(node: Node, src: &str) -> bool {
    let head = |n: &Node| n.named_child(0).filter(|h| h.kind() == "symbol").map(|h| text(h, src));
    let mut at = node;
    while let Some(up) = at.parent() {
        // 뿌리
        let Some(over) = up.parent() else { return true };
        at = match head(&up) {
            Some("define-library" | "begin" | "cond-expand") => up,
            _ if head(&over) == Some("cond-expand") => over,
            _ => return false,
        };
    }
    true
}
