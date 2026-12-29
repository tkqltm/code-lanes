//! 같은 파일 안 부름 — 파일 하나의 Facts 만 보고 그 파일 안 정의로 가는 부름을 따로 낸다(`defs … --local <tsv>`, 8칸 쓰임 표).
//!
//! sites 에 넣지 않는 까닭: sites 는 정확한 읽개가 맡은 언어를 읽지 않는다. 모든 언어를 읽는 명령은 defs 뿐이다.
//! 지도 선이 아니다 — 지도 만들기(code-lanesd refgraph::sites)는 같은 파일 줄을 버린다. resolve.rs 는 이 파일을 모른다.
//!
//! 내는 것(그 밖은 내지 않는다):
//! - 받는 쪽 없는 부름 → 이 파일의 같은 이름 정의 가운데 클래스 밖 것(top), 없으면 함수를 담은 맨 위 이름(`const h = wrap(() => …)`). bare 가 self · both 인 언어는 부름을 담은 클래스의 메서드 먼저(`same-file`)
//! - self 부름(받는 쪽이 self_names · 메서드의 받는 쪽 변수) → 부름을 담은 곳의 메서드(`same-file-self`)
//! - 타입을 아는 변수 · 필드 → 이 파일 그 타입의 메서드 / 받는 쪽이 이 파일의 클래스 · 모듈 이름 → 그 안의 것(`same-file-type`)
//! - Ruby 의 값 자리 맨 이름(`x = form_pairs`) — 그 메서드 안의 지역 변수 · 매개변수가 아니면 self 의 메서드 부름(`same-file-bare`, [`ruby_bare_rows`])
//!
//! 긋지 않는 것: 부름 꼴이지만 부름이 아닌 것(정의 머리 · 타입 선언 · 속성 이름 — Call::not_a_call), 부모를 부르는 낱말(super · base · parent · inherited · super_names), 타입을 모르는 값 · 필드 받는 쪽, 식 받는 쪽,
//! 가져온 이름과 같은 것, 그 자리에서 닿지 않는 함수 안 정의, 인자 수가 확실히 안 맞는 정의.
//!
//! 등급: 후보 1 = INFERRED(lang.json grades 에 그 방식이 있으면 그것), 2~3 = AMBIGUOUS 로 각각, 4 이상은 내지 않는다.
//! 방식 이름이 resolve::GRADES 에 없으므로 Spec::grade 를 거치지 않는다(거치면 모두 AMBIGUOUS).
//!
//! 한계: 매개변수 · 지역 값이 함수 이름을 가려도 받는 쪽 없는 부름은 함수로 잇는다(부른 이름이 값 이름인지는 읽지 않는다).
//! 인자 수가 같고 타입만 다른 겹이름이 부모에 있으면 가리지 못한다. 한 줄에 눌러 담은 글은 함수 안 정의를 가리지 못한다.
//! 절(clause)마다 정의가 따로인 언어(Haskell · Erlang · Elixir)의 여러 절 함수는 후보가 여럿이 된다.

use crate::extract::{Call, Def, Import, Part, DOT};
use crate::resolve::{arity_fit, mod_segs, msep_of, FileFacts, Row};
use crate::spec::{Kind, Spec};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use tree_sitter::{Node, Parser};

const SAME: &str = "same-file";
const SAME_SELF: &str = "same-file-self";
const SAME_TYPE: &str = "same-file-type";
const SAME_BARE: &str = "same-file-bare";

/// 부모 것을 부르는 받는 쪽 낱말(소문자로 견준다) — self_names 에 섞여 있어도 자기 것으로 보지 않는다
const PARENT_WORDS: &[&str] = &["super", "base", "parent", "inherited"];

/// 파일 하나의 같은 파일 부름 줄(쓴 파일 = 정의 파일, 종류 call). 차례는 Row 의 차례, 같은 (줄, 이름, 정의 줄)은 한 번.
pub fn local_rows(specs: &[Spec], file: &FileFacts) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for part in &file.facts.parts {
        let spec = &specs[part.lang];
        let here = Here::new(spec, part);
        for (ci, c) in part.calls.iter().enumerate().filter(|(_, c)| !c.not_a_call) {
            let Some((mut found, strategy)) = here.candidates(c) else { continue };
            if let Some(d) = here.held_by(c).filter(|_| found.is_empty()) {
                rows.push(Row { from: file.path.clone(), line: c.line, to: file.path.clone(), name: c.name.replace(DOT, "."), kind: "call", defline: Some(d.line), strategy: SAME, grade: "INFERRED" });
                continue;
            }
            // 덮어쓰기 언어: 그 자리에 닿을 수 있는 정의만
            if let Ok(at) = part.narrowed.binary_search_by_key(&(ci as u32), |n| n.0) {
                found.retain(|&i| part.narrowed[at].1.contains(&(i as u32)));
            }
            if spec.conf.shape == "sv" {
                // Verilog: `F(…) 은 매크로 F, F(…) 은 함수 F 다
                found.retain(|&i| (part.defs[i].kind == Kind::Macro) == c.twin);
            }
            // 몸이 있으면 몸통 없는 선언(C 원형)은 후보가 아니다
            if found.iter().any(|&i| part.defs[i].kind != Kind::Proto) {
                found.retain(|&i| part.defs[i].kind != Kind::Proto);
            }
            let grade = match found.len() {
                1 => match spec.conf.grades.get(strategy).map(String::as_str) {
                    Some("EXTRACTED") => "EXTRACTED",
                    Some("AMBIGUOUS") => "AMBIGUOUS",
                    _ => "INFERRED",
                },
                2..=3 => "AMBIGUOUS",
                _ => continue,
            };
            for i in found {
                rows.push(Row { from: file.path.clone(), line: c.line, to: file.path.clone(), name: c.name.replace(DOT, "."), kind: "call", defline: Some(part.defs[i].line), strategy, grade });
            }
        }
    }
    // 한 줄에서 두 번 부른 것 — 확실한 쪽을 남긴다
    let rank = |g: &str| match g {
        "EXTRACTED" => 0,
        "INFERRED" => 1,
        _ => 2,
    };
    rows.sort_by(|a, b| (a.line, &a.name, a.defline, rank(a.grade), a.strategy).cmp(&(b.line, &b.name, b.defline, rank(b.grade), b.strategy)));
    rows.dedup_by(|a, b| (a.line, &a.name, a.defline) == (b.line, &b.name, b.defline));
    rows.sort();
    rows
}

/// 메서드 정의 하나 — (담는 클래스 · 모듈 길, self 메서드인가, 이름), 정의 노드
type RubyMethod<'t> = ((String, bool, String), Node<'t>);

/// Ruby: 값 자리의 맨 이름은 지역 변수 · 매개변수가 아니면 self 의 메서드 부름이다(질의는 지역 변수와 못 가려 잡지 않는다).
/// 같은 파일에서 같은 클래스 · 같은 갈래(self. 인가)의 메서드만 잇는다. 정의가 둘 이상이면 후보(AMBIGUOUS).
pub fn ruby_bare_rows(path: &str, src: &str, parse_limit: Option<std::time::Duration>) -> Vec<Row> {
    let mut parser = Parser::new();
    let Some(language) = crate::grammars::language("ruby") else { return Vec::new() };
    if parser.set_language(&language).is_err() {
        return Vec::new();
    }
    // 같은 글을 앞서 읽은 윗선 안에서 이미 한 번 읽었다 — 여기서도 같은 윗선을 둔다(끊기면 이 파일의 줄은 없다)
    let Some(tree) = crate::extract::parse_within(&mut parser, src, None, parse_limit).0 else { return Vec::new() };
    let mut methods: Vec<RubyMethod> = Vec::new();
    ruby_methods(tree.root_node(), src, &mut methods);
    let line = |n: Node| n.start_position().row as u32 + 1;
    let mut defs: HashMap<&(String, bool, String), Vec<u32>> = HashMap::new();
    for (key, node) in &methods {
        defs.entry(key).or_default().push(node.child_by_field_name("name").map_or_else(|| line(*node), line));
    }
    let mut rows = Vec::new();
    for ((class, on_self, _), method) in &methods {
        let (mut names, mut locals) = (Vec::new(), HashSet::new());
        ruby_names(*method, src, &mut names, &mut locals);
        for (name, at) in names.into_iter().filter(|(n, _)| !locals.contains(n.as_str())) {
            let Some(found) = defs.get(&(class.clone(), *on_self, name.clone())) else { continue };
            let grade = match found.len() {
                1 => "INFERRED",
                2..=3 => "AMBIGUOUS",
                _ => continue,
            };
            rows.extend(found.iter().map(|&d| Row { from: path.to_string(), line: at, to: path.to_string(), name: name.clone(), kind: "call", defline: Some(d), strategy: SAME_BARE, grade }));
        }
    }
    rows
}

/// 파일의 메서드 정의를 담는 곳과 함께(앞에서 뒤 차례). `class << self` 안 것은 self 메서드.
/// 재귀하지 않는다 — 깊게 겹친 식 하나가 스택을 넘기면 읽개가 죽어 저장소 전체의 정의가 사라진다
fn ruby_methods<'t>(root: Node<'t>, src: &str, out: &mut Vec<RubyMethod<'t>>) {
    let text = |n: Option<Node>| n.and_then(|n| src.get(n.byte_range())).unwrap_or("").to_string();
    let mut left: Vec<(Node<'t>, Rc<str>, bool)> = vec![(root, Rc::from(""), false)];
    while let Some((node, mut class, mut on_self)) = left.pop() {
        match node.kind() {
            "class" | "module" => {
                class = format!("{class}::{}", text(node.child_by_field_name("name"))).into();
                on_self = false;
            }
            "singleton_class" => on_self = true,
            "method" | "singleton_method" => {
                let single = on_self || node.kind() == "singleton_method";
                out.push(((class.to_string(), single, text(node.child_by_field_name("name"))), node));
            }
            _ => {}
        }
        let mut cursor = node.walk();
        let at = left.len();
        left.extend(node.named_children(&mut cursor).map(|child| (child, class.clone(), on_self)));
        left[at..].reverse();
    }
}

/// 메서드 몸의 값 자리 이름(이름, 줄)과 그 안에서 값으로 묶은 이름(매개변수 · 대입 · 블록 매개변수 · 패턴 …). 안쪽 def 는 따로 본다
fn ruby_names(method: Node, src: &str, names: &mut Vec<(String, u32)>, locals: &mut HashSet<String>) {
    let mut cursor = method.walk();
    let mut left: Vec<(Node, bool)> = method.named_children(&mut cursor).filter(|c| method.child_by_field_name("name") != Some(*c)).map(|c| (c, false)).collect();
    while let Some((node, binding)) = left.pop() {
        let kind = node.kind();
        if matches!(kind, "method" | "singleton_method" | "class" | "module" | "singleton_class" | "alias" | "undef") {
            continue;
        }
        if kind == "identifier" {
            let name = src.get(node.byte_range()).unwrap_or("").to_string();
            if binding {
                locals.insert(name);
            } else {
                names.push((name, node.start_position().row as u32 + 1));
            }
            continue;
        }
        // 이 노드 아래가 이름을 묶는 자리인가
        let binds = matches!(
            kind,
            "method_parameters" | "block_parameters" | "lambda_parameters" | "destructured_parameter" | "splat_parameter" | "hash_splat_parameter" | "block_parameter" | "left_assignment_list" | "rest_assignment"
                | "destructured_left_assignment" | "exception_variable" | "array_pattern" | "find_pattern" | "hash_pattern" | "as_pattern" | "alternative_pattern"
        );
        let mut walker = node.walk();
        for (i, child) in node.children(&mut walker).enumerate() {
            if !child.is_named() {
                continue;
            }
            let field = node.field_name_for_child(i as u32);
            // 부름의 메서드 이름은 이미 부름으로 잡는다
            if kind == "call" && field == Some("method") {
                continue;
            }
            let child_binds = match (kind, field) {
                ("assignment" | "operator_assignment", Some("left")) | ("for", Some("pattern")) | ("in_clause", Some("pattern")) => true,
                // 매개변수의 기본값은 값 자리
                ("optional_parameter" | "keyword_parameter", Some("value")) => false,
                ("optional_parameter" | "keyword_parameter", _) => true,
                // 왼쪽의 `a[i] = …` · `a.b = …` 안 이름은 읽는 것
                ("element_reference" | "call", _) => false,
                _ => binding || binds,
            };
            left.push((child, child_binds));
        }
    }
}

/// 몫 하나에서 찾을 때 보는 것
struct Here<'a> {
    spec: &'a Spec,
    part: &'a Part,
    /// 이름 열쇠 → 부를 수 있거나 담는 정의의 자리
    named: HashMap<String, Vec<usize>>,
    /// 정의마다 — 이 줄들을 품은 가장 안쪽 함수 · 메서드(그 밖에서는 이름만으로 닿지 않는다)
    inside_fn: Vec<Option<usize>>,
    /// 정의마다 — 바로 위 정의가 함수 · 메서드다(클래스의 구성원이 아니다)
    local_def: Vec<bool>,
    /// 가져오며 묶은 이름 열쇠
    imported: HashSet<String>,
    /// 변수 · 필드 이름 열쇠 → 적어 둔 타입들
    vars: HashMap<String, Vec<&'a str>>,
    self_names: HashSet<String>,
    super_names: HashSet<String>,
    /// 함수를 담은 맨 위 이름(`const save = asyncHandler(…)`) 열쇠 → listed_defs 자리. 파일에 같은 이름의 정의가 따로 있거나 둘이면 없다
    held: HashMap<String, usize>,
}

/// 파일 안에 적은 모듈이 같은 파일의 것을 들여온 것인가 — Rust `mod tests { use super::f; }`. 밖에서 온 이름이 아니므로 `use super::*` 와 같게 본다.
/// super 의 수만큼 이 파일의 모듈 안에 들어 있어야 하고, 그 뒤에는 이름 하나뿐이어야 한다(`super::other::f` 는 다른 파일일 수 있다)
fn from_here(spec: &Spec, part: &Part, imp: &Import) -> bool {
    let up = spec.conf.module.parent_word.as_str();
    let Some(module) = imp.module.as_deref().filter(|_| !up.is_empty()) else { return false };
    let segs = mod_segs(module, &msep_of(&spec.conf.module));
    let ups = segs.iter().take_while(|s| **s == up).count();
    let around = part.defs.iter().filter(|d| d.kind == Kind::Module && d.line < imp.line && imp.line <= d.end).count();
    ups > 0 && ups <= around && segs.len() == ups + usize::from(imp.items.is_empty())
}

/// 부를 수 있지만 담지는 않는 것(함수 · 메서드 · 매크로 · 선언)
fn function_like(d: &Def) -> bool {
    d.kind.callable() && !d.kind.holds()
}

impl<'a> Here<'a> {
    fn new(spec: &'a Spec, part: &'a Part) -> Here<'a> {
        let mut named: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, d) in part.defs.iter().enumerate() {
            if d.kind.callable() || d.kind.holds() {
                named.entry(spec.key(&d.name)).or_default().push(i);
            }
        }
        // 줄 범위로 겹쳐 담긴 것 — 앞 줄 먼저(같으면 긴 것 먼저) 훑으며 열린 정의를 쌓는다
        let mut order: Vec<usize> = (0..part.defs.len()).collect();
        order.sort_by_key(|&i| (part.defs[i].line, std::cmp::Reverse(part.defs[i].end)));
        let (mut inside_fn, mut local_def) = (vec![None; part.defs.len()], vec![false; part.defs.len()]);
        let mut open: Vec<usize> = Vec::new();
        for i in order {
            let d = &part.defs[i];
            while open.last().is_some_and(|&t| part.defs[t].end < d.end) {
                open.pop();
            }
            // 줄 범위가 똑같은 것(한 줄에 둘)은 서로를 담지 않는다
            let holds_me = |t: &usize| part.defs[*t].line < d.line || d.end < part.defs[*t].end;
            local_def[i] = open.iter().rev().find(|t| holds_me(t)).is_some_and(|&t| function_like(&part.defs[t]));
            inside_fn[i] = open.iter().rev().copied().find(|t| holds_me(t) && function_like(&part.defs[*t]));
            if d.kind.callable() || d.kind.holds() {
                open.push(i);
            }
        }
        let mut imported: HashSet<String> = HashSet::new();
        for imp in &part.imports {
            imported.extend(imp.alias.iter().map(|a| spec.key(a)));
            let here = from_here(spec, part, imp);
            let renamed = |i: &String| imp.renamed.iter().any(|(to, _)| to == i);
            imported.extend(imp.items.iter().filter(|i| *i != "*" && (!here || renamed(i))).map(|i| spec.key(i.rsplit('.').next().unwrap_or(i))));
            if let (Some(m), true, None, false) = (&imp.module, imp.items.is_empty(), &imp.alias, here) {
                imported.extend(mod_segs(m.trim_start_matches('.'), &msep_of(&spec.conf.module)).last().map(|s| spec.key(s)));
            }
        }
        let mut vars: HashMap<String, Vec<&str>> = HashMap::new();
        for (n, t) in &part.vars {
            vars.entry(spec.key(n)).or_default().push(t);
        }
        let keys = |v: &[String]| v.iter().map(|s| spec.key(s)).collect::<HashSet<String>>();
        let mut held: HashMap<String, usize> = HashMap::new();
        let mut twice: HashSet<String> = HashSet::new();
        for (i, d) in part.listed_defs.iter().enumerate().filter(|(_, d)| d.kind == Kind::Held && d.container.is_empty()) {
            let key = spec.key(&d.name);
            if held.insert(key.clone(), i).is_some() {
                twice.insert(key);
            }
        }
        if !held.is_empty() {
            part.defs.iter().for_each(|d| {
                held.remove(&spec.key(&d.name));
            });
            held.retain(|k, _| !twice.contains(k));
        }
        Here { spec, part, named, inside_fn, local_def, imported, vars, self_names: keys(&spec.conf.self_names), super_names: keys(&spec.conf.super_names), held }
    }

    /// 받는 쪽 없는 부름이 이 파일의 함수를 담은 이름을 부르는가
    fn held_by(&self, c: &Call) -> Option<&'a Def> {
        let at = self.held.get(&self.spec.key(&c.name)).filter(|_| c.recv.is_none() && !c.new)?;
        self.part.listed_defs.get(*at)
    }

    /// 같은 이름 정의 가운데 ok 인 것 — 부름 자리에서 닿는 것만. new 면 타입 · 함수(resolve 와 같은 뜻)
    fn named_that(&self, c: &Call, ok: impl Fn(usize, &Def) -> bool) -> Vec<usize> {
        let Some(all) = self.named.get(&self.spec.key(&c.name)) else { return Vec::new() };
        all.iter()
            .copied()
            .filter(|&i| {
                let d = &self.part.defs[i];
                let wanted = if c.new { d.kind.holds() || d.kind == Kind::Function } else { d.kind.callable() };
                let reached = self.inside_fn[i].is_none_or(|f| (self.part.defs[f].line..=self.part.defs[f].end).contains(&c.line));
                // 인자 수가 확실히 안 맞으면 다른 겹이름이다(부모 · 다른 파일 것) — 인자 수를 적는 언어만 값이 있다
                wanted && reached && (!self.spec.conf.twin_apart || d.twin == c.twin) && arity_fit(d.arity, c.arity) != 2 && ok(i, d)
            })
            .collect()
    }

    /// 부름을 담은 곳의 메서드 — 담은 함수의 담는 곳 전체가 같은 것. 클래스 몸의 부름은 담는 곳 끝 이름이 같은 것
    fn own_methods(&self, c: &Call) -> Vec<usize> {
        let Some(owner) = &c.owner else { return Vec::new() };
        let full = c.caller.map(|i| self.part.defs[i as usize].container.as_str()).filter(|s| !s.is_empty()).map(|s| self.spec.key(s));
        let owner = self.spec.key(owner);
        self.named_that(c, |i, d| {
            !self.local_def[i]
                && match &full {
                    Some(f) => self.spec.key(&d.container) == *f,
                    None => !d.container.is_empty() && self.spec.key(d.container.rsplit('.').next().unwrap_or(&d.container)) == owner,
                }
        })
    }

    /// 적은 이름(`Foo` · `a.b.Foo`)이 가리키는 이 파일의 담는 정의들의 전체 이름(담는 곳.이름)
    fn classes(&self, written: &str) -> HashSet<String> {
        let segs: Vec<String> = written.split('.').map(|s| self.spec.key(s)).collect();
        let Some((last, before)) = segs.split_last() else { return HashSet::new() };
        let Some(all) = self.named.get(last) else { return HashSet::new() };
        all.iter()
            .map(|&i| &self.part.defs[i])
            .filter(|d| d.kind.holds())
            .filter(|d| {
                // 앞 조각은 (꾸러미 + 담는 곳)의 끝과 같아야 한다
                let outer: Vec<String> = self.part.package.iter().chain([&d.container]).flat_map(|s| s.split('.')).filter(|s| !s.is_empty()).map(|s| self.spec.key(s)).collect();
                outer.ends_with(before)
            })
            .map(|d| self.spec.key(&if d.container.is_empty() { d.name.clone() } else { format!("{}.{}", d.container, d.name) }))
            .collect()
    }

    fn members_of(&self, c: &Call, classes: &HashSet<String>) -> Vec<usize> {
        if classes.is_empty() {
            return Vec::new();
        }
        self.named_that(c, |i, d| !self.local_def[i] && classes.contains(&self.spec.key(&d.container)))
    }

    fn parent_word(&self, seg: &str) -> bool {
        PARENT_WORDS.contains(&seg.to_lowercase().as_str()) || self.super_names.contains(&self.spec.key(seg))
    }

    /// 부름 하나의 후보와 방식. 긋지 않는 꼴이면 None
    fn candidates(&self, c: &Call) -> Option<(Vec<usize>, &'static str)> {
        // 모듈 언어: 그 자리에서 보이는 것이 적혀 있다 — 지역 값이면 없고, 이 파일의 정의면 그것 하나
        if let Some(bound) = c.made.as_deref().filter(|_| self.spec.conf.module_scopes && c.recv.is_none()).and_then(|m| m.split(':').nth(2)) {
            if bound == "L" {
                return None;
            }
            if let Some(line) = bound.strip_prefix('D').and_then(|d| d.parse::<u32>().ok()) {
                let here = self.named.get(&self.spec.key(&c.name)).into_iter().flatten().copied();
                return Some((here.filter(|&i| self.part.defs[i].line == line).collect(), SAME));
            }
        }
        let Some(recv) = c.recv.as_deref() else {
            if self.imported.contains(&self.spec.key(&c.name)) {
                return None;
            }
            if !c.new && matches!(self.spec.conf.bare.as_str(), "self" | "both") {
                let own = self.own_methods(c);
                if !own.is_empty() {
                    return Some((own, SAME));
                }
            }
            // new 는 담는 클래스 안에 둔 클래스도(`new Inner()`)
            let owner = c.owner.as_ref().map(|o| self.spec.key(o));
            let top = self.named_that(c, |_, d| d.top || (c.new && d.container.rsplit('.').next().map(|s| self.spec.key(s)) == owner));
            return Some((top, SAME));
        };
        if recv == "?" {
            return None;
        }
        let mut segs: Vec<&str> = recv.split('.').filter(|s| !s.is_empty()).collect();
        let n = segs.len();
        if segs.first().is_some_and(|s| self.parent_word(s)) {
            return None;
        }
        while segs.first().is_some_and(|s| self.self_names.contains(&self.spec.key(s))) {
            if self.parent_word(segs.remove(0)) {
                return None;
            }
        }
        // 빈 받는 쪽은 메서드의 받는 쪽 변수(`r.f()`)를 읽개가 뗀 것
        if segs.is_empty() {
            return (!c.called).then(|| (self.own_methods(c), SAME_SELF));
        }
        // 자기 것의 필드 · 속성(`self.store.f()`)
        let member = c.member || segs.len() < n;
        let written = segs.join(".");
        // 타입을 아는 변수 · 필드 — resolve 와 같은 조건. 타입이 이 파일 것이 아니면 이름이 같은 클래스로 넘어가지 않는다
        let may_be_var = segs.len() == 1 && !c.typed && !c.called && !((self.spec.conf.qual_type || self.spec.conf.qual_stop) && !c.value);
        if let Some(types) = self.vars.get(&self.spec.key(&written)).filter(|_| may_be_var) {
            if types.windows(2).any(|w| w[0] != w[1]) {
                return None;
            }
            let ty = *types.first()?;
            if self.imported.contains(&self.spec.key(ty.rsplit('.').next().unwrap_or(ty))) {
                return None;
            }
            return Some((self.members_of(c, &self.classes(ty)), SAME_TYPE));
        }
        // 클래스 · 모듈 이름 — 값 · 필드 받는 쪽은 이름이 같아도 그 클래스가 아니다
        if member || c.local || (self.spec.conf.value_recv && c.value) || (c.called && segs.len() > 1) {
            return None;
        }
        if segs.iter().any(|s| self.imported.contains(&self.spec.key(s))) {
            return None;
        }
        Some((self.members_of(c, &self.classes(&written)), SAME_TYPE))
    }
}
