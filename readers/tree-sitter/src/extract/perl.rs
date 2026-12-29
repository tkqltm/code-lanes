//! Perl 변수에 든 값의 타입 — `my $x = Foo::Bar->new(…)`(Conf.new_vars).
//!
//! 질의로는 "그 변수에 다른 것을 넣은 자리가 없다" 를 말할 수 없고, `new` 로 끝나는 부름을 왼쪽 변까지 묶는 패턴은 질의를 짜는 값이
//! 이 언어 전체와 맞먹는다. 그래서 나무를 한 번 걸어 선언 · 넣는 자리 · 보이는 범위를 함께 모은다.

use super::text;
use std::collections::HashMap;
use tree_sitter::Node;

/// 넣은 값
#[derive(Clone, PartialEq)]
enum Put {
    /// 타입을 바꾸지 않는다(값 없는 선언 · undef)
    Nothing,
    /// `Foo::Bar->new` 가 준 값 — 꾸러미 이름 전체를 점으로
    New(String),
    Unknown,
}

struct Seen {
    /// 이 자리부터 end 앞까지 보인다
    from: usize,
    end: usize,
    put: Put,
}

#[derive(Default)]
pub struct Vars {
    /// 변수 이름 → 선언들(보이기 시작하는 차례)
    seen: HashMap<String, Vec<Seen>>,
    /// 파일 단위 짐작에 쓰는 (이름, 타입 끝 이름) — `my $x = Foo->new` 꼴만
    pub news: Vec<(String, String)>,
    /// 제 꾸러미 이름으로 부른 자리(`package YAML` 안의 `YAML->f`). 이 파일에 f 가 없으면 부모 것인데, 끝 이름이 같은 남의 꾸러미로 갈 수 있다
    pub own: Vec<(usize, usize)>,
    /// 꾸러미가 다스리는 범위(시작, 끝, 점으로 적은 이름) — 시작하는 차례
    packages: Vec<(usize, usize, String)>,
}

impl Vars {
    /// 자리 at 의 sub 가 owner 꾸러미의 것인가 — 질의는 앞의 `package` 형제마다 하나씩 잡아, 한 파일에 꾸러미가 여럿이면 뒤 꾸러미의 sub 가
    /// 앞 꾸러미에도 든다. 꾸러미를 못 본 자리면 그대로 믿는다
    pub fn owns(&self, owner: &str, at: usize) -> bool {
        let near = self.packages[..self.packages.partition_point(|p| p.0 <= at)].iter().rev().find(|p| at < p.1);
        near.is_none_or(|p| p.2 == owner)
    }

    /// 자리 at 에서 보이는 변수 name 이 담을 수 있는 타입이 하나뿐이면 그 꾸러미 이름
    pub fn type_at(&self, name: &str, at: usize) -> Option<&str> {
        let all = self.seen.get(name)?;
        let near = all[..all.partition_point(|s| s.from <= at)].iter().rev().find(|s| at < s.end)?;
        match &near.put {
            Put::New(t) => Some(t),
            _ => None,
        }
    }
}

/// 넣은 값의 노드 → 타입. package = 둘러싼 꾸러미(`__PACKAGE__->new`)
fn put_of(value: Node, src: &str, package: Option<&str>) -> Put {
    if text(value, src) == "undef" {
        return Put::Nothing;
    }
    let made = || {
        if value.kind() != "method_invocation" || text(value.child_by_field_name("function_name")?, src) != "new" {
            return None;
        }
        let class = text(value.child_by_field_name("package_name")?, src).trim_matches(['\'', '"']);
        let class = if class == "__PACKAGE__" { package? } else { class };
        let plain = !class.is_empty() && class.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | ':'));
        plain.then(|| class.trim_start_matches("::").replace("::", "."))
    };
    made().map_or(Put::Unknown, Put::New)
}

pub fn vars(root: Node, src: &str) -> Vars {
    let language = root.language();
    let id = |kind: &str| language.id_for_node_kind(kind, true);
    let scopes = [
        "source_file", "block", "function_definition", "anonymous_function", "for_statement_1", "for_statement_2", "if_statement", "unless_statement", "while_statement", "until_statement",
    ]
    .map(id);
    let [package, declare, binary, each, reference, signature, scalar, array, invoke] =
        ["package_statement", "variable_declaration", "binary_expression", "for_statement_2", "to_reference", "function_signature", "scalar_variable", "array", "method_invocation"].map(id);
    let scalars = |n: Node| -> Vec<usize> {
        let mut c = n.walk();
        n.named_children(&mut c).filter(|x| x.kind_id() == scalar).map(|x| x.start_byte()).collect()
    };
    // 변수 노드의 자리 → 이름
    let name_at = |at: usize| -> &str {
        let rest = src.get(at + 1..).unwrap_or("");
        rest.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | ':'))).next().unwrap_or("")
    };
    let mut out = Vars::default();
    let mut puts: Vec<(&str, usize, Put)> = Vec::new();
    let mut open: Vec<(usize, usize)> = Vec::new(); // 둘러싼 보이는 범위(시작, 끝)
    let mut inside: Vec<(&str, usize)> = Vec::new(); // 둘러싼 꾸러미(이름, 끝)
    let mut cur = root.walk();
    'walk: loop {
        let n = cur.node();
        let (kind, at) = (n.kind_id(), n.start_byte());
        while open.last().is_some_and(|s| s.1 <= at) {
            open.pop();
        }
        while inside.last().is_some_and(|p| p.1 <= at) {
            inside.pop();
        }
        // 못 읽은 자리로 통째로 묶인 파일(뿌리가 ERROR)에는 보이는 범위가 없다 — 그 선언은 모르는 값으로 둔다
        let end = open.last().map(|s| s.1);
        let here = inside.last().map(|p| p.0);
        let mut declared = |name: &'_ str, from: usize, end: Option<usize>, put: Put| {
            let put = if end.is_some() { put } else { Put::Unknown };
            out.seen.entry(name.to_string()).or_default().push(Seen { from, end: end.unwrap_or(src.len()), put });
        };
        if scopes.contains(&kind) {
            open.push((at, n.end_byte()));
        } else if kind == declare {
            let mut c = n.walk();
            let single = n.child_by_field_name("variable_name").filter(|x| x.kind_id() == scalar).map(|x| x.start_byte());
            let names = single.map_or_else(|| n.named_children(&mut c).filter(|x| x.kind_id() == array).flat_map(scalars).collect(), |x| vec![x]);
            // `my $x = …` 의 왼쪽 변이면 넣은 값. 오른쪽 변의 같은 이름은 아직 바깥 것이라 대입이 끝난 자리부터 보인다
            let set = n.parent().filter(|p| p.kind_id() == binary && p.child(0).is_some_and(|x| x.id() == n.id()) && p.child(1).is_some_and(|o| o.kind() == "="));
            let value = set.and_then(|p| p.child(2));
            // our · local 은 다른 데서도 넣을 수 있다
            let mine = matches!(n.child(0).map(|x| text(x, src)), Some("my" | "state"));
            for &x in &names {
                let put = match value {
                    None => Put::Nothing,
                    Some(v) if names.len() == 1 => put_of(v, src, here),
                    Some(_) => Put::Unknown,
                };
                if let Put::New(t) = &put {
                    out.news.push((name_at(x).to_string(), t.rsplit('.').next().unwrap_or(t).to_string()));
                }
                declared(name_at(x), set.map_or(n.end_byte(), |p| p.end_byte()), end, if mine { put } else { Put::Unknown });
            }
        } else if kind == signature {
            // sub f ($x, $y = 1) { … }
            let mut c = n.walk();
            for p in n.named_children(&mut c) {
                let x = if p.kind_id() == binary { p.child(0).unwrap_or(p) } else { p };
                if x.kind_id() == scalar {
                    declared(name_at(x.start_byte()), at, end, Put::Unknown);
                }
            }
        } else if kind == each {
            open.push((at, n.end_byte()));
            let mut c = n.walk();
            let mine = n.named_children(&mut c).any(|x| x.kind() == "scope");
            for x in scalars(n) {
                if mine {
                    declared(name_at(x), at, Some(n.end_byte()), Put::Unknown);
                } else {
                    puts.push((name_at(x), at, Put::Unknown));
                }
            }
        } else if kind == reference {
            // \$x — 받은 쪽이 무엇이든 넣을 수 있다
            puts.extend(scalars(n).into_iter().map(|x| (name_at(x), at, Put::Unknown)));
        } else if kind == invoke {
            if let (Some(p), Some(f)) = (n.child_by_field_name("package_name"), n.child_by_field_name("function_name")) {
                if here.is_some_and(|h| h == text(p, src)) {
                    out.own.push((f.start_byte(), f.end_byte()));
                }
            }
        } else if kind == package {
            if let Some(name) = n.named_child(0) {
                let end = if n.child_by_field_name("body").is_some() { n.end_byte() } else { end.unwrap_or(src.len()) };
                inside.push((text(name, src), end));
                out.packages.push((at, end, text(name, src).replace("::", ".")));
            }
        } else if kind == binary {
            if let (Some(left), Some(op), Some(value)) = (n.child(0), n.child(1), n.child(2)) {
                let op = op.kind();
                let sets = op.ends_with('=') && !matches!(op, "==" | "!=" | "<=" | ">=");
                let names = if !sets {
                    Vec::new()
                } else if left.kind_id() == scalar {
                    vec![left.start_byte()]
                } else if left.kind_id() == array {
                    scalars(left)
                } else {
                    Vec::new()
                };
                for &x in &names {
                    let put = if names.len() == 1 && matches!(op, "=" | "||=" | "//=") { put_of(value, src, here) } else { Put::Unknown };
                    puts.push((name_at(x), x, put));
                }
            }
        }
        if cur.goto_first_child() {
            continue;
        }
        while !cur.goto_next_sibling() {
            if !cur.goto_parent() {
                break 'walk;
            }
        }
    }
    for v in out.seen.values_mut() {
        v.sort_by_key(|s| s.from);
    }
    // 넣은 자리마다 거기서 보이는 선언에 — 서로 다른 것을 넣으면 모른다
    for (name, at, put) in puts {
        let Some(all) = out.seen.get_mut(name) else { continue };
        let n = all.partition_point(|s| s.from <= at);
        let Some(s) = all[..n].iter_mut().rev().find(|s| at < s.end) else { continue };
        s.put = match (std::mem::replace(&mut s.put, Put::Unknown), put) {
            (a, Put::Nothing) => a,
            (Put::Nothing, b) => b,
            (a, b) if a == b => a,
            _ => Put::Unknown,
        };
    }
    out
}
