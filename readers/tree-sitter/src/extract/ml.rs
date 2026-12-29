//! 모듈 언어(OCaml)의 이름 자리 — 값 · 모듈 이름이 무엇을 가리키는지는 글에 적힌 차례와 둘러싼 자리로만 정해진다.
//! 나무를 한 번 걸으며(할 일 더미 — 깊이 겹친 글에도 스레드 더미를 쓰지 않는다) 이름표를 고쳐 가고, 두 가지를 남긴다. 푸는 몫은 resolve/ml.rs.
//!
//! 1. 파일의 모듈 표(Part.fields): 첫 줄 `(MARK, 모듈 수, "")`, 이어서 모듈(번호 0 = 파일 자신), 이어서 연 차례(번호 1 부터).
//!    모듈 글: `S 칸 칸 …`(struct — 칸은 적은 차례로 `v이름=줄`(let 하나에 이름 하나가 아니면 `v이름=`) · `m이름=모듈` · `i모듈`(include)) · `F 모듈`(펑터의 몸) ·
//!    `P 모듈`(펑터를 부른 것) · `A 길`(다른 이름) · `p`(펑터 매개변수) · `?`(일급 모듈 등 모르는 것).
//!    연 것의 글: `앞의 연 것 모듈 l`(open · include — 식 안에서만 열었으면 끝에 l).
//! 2. 부름의 글(Call.made): 길 뒤에 `:이름` — 이름은 ' 까지 적은 그대로.
//!
//! 길 = `여기까지 연 것:그 이름을 묶을 때까지 연 것:묶은 것:A.B` — 뒤의 둘 사이에 연 것들이 이름을 가릴 수 있다. 묶은 것 = 이 파일이 묶은 모듈 번호,
//! 한정어 없는 값이면 `L`(매개변수 · let … in) · `D줄`(맨 위 · struct 의 것), 묶은 적이 없으면 빈 글.

use super::{row, text, Import};
use std::collections::{HashMap, HashSet};
use tree_sitter::{Node, TreeCursor};

/// 모듈 표의 첫 줄
pub(crate) const MARK: &str = "=ml";

/// 서명 파일(.mli)이 내놓은 모듈 이름 줄 — `(SHOWN, 다 못 적었으면 "*", 이름 이름 …)`
pub(crate) const SHOWN: &str = "=mli";

/// 서명 파일 맨 위가 내놓은 모듈 이름들. include 가 있거나 못 읽은 자리가 있으면 다 적은 것이 아니다
pub(super) fn shown(root: Node, src: &str) -> Vec<(String, String, String)> {
    let (mut more, mut names) = ("", Vec::new());
    let mut c = root.walk();
    for n in root.named_children(&mut c) {
        match n.kind() {
            "include_module_type" | "ERROR" => more = "*",
            "module_definition" => {
                let mut c = n.walk();
                names.extend(n.named_children(&mut c).filter(|b| b.kind() == "module_binding").filter_map(|b| child(b, "module_name")).map(|m| text(m, src)));
            }
            _ => {}
        }
    }
    vec![(SHOWN.into(), more.into(), names.join(" "))]
}

pub(super) struct Scopes {
    pub fields: Vec<(String, String, String)>,
    /// 부름 이름 노드의 자리 → 부름의 글
    pub calls: HashMap<usize, String>,
    pub imports: Vec<Import>,
}

enum Module<'s> {
    Struct(Vec<(char, &'s str, Option<u32>)>),
    Functor(u32),
    Applied(u32),
    Alias(String),
    Param,
    Unknown,
}

#[derive(Clone, Copy)]
enum Value {
    Local,
    Def(u32),
}

enum Task<'t, 's> {
    /// 식 · 그 밖의 노드
    Walk(Node<'t>),
    /// struct 의 한 칸(둘째 = 그 모듈, 없으면 let … in 의 것)
    Item(Node<'t>, Option<u32>),
    /// 매개변수 하나
    Param(Node<'t>),
    /// 패턴이 묶는 이름들
    Bind(Node<'t>),
    /// value_definition · external 이 묶는 이름들
    Define(Node<'t>, Option<u32>),
    /// 모듈 식을 읽어 그 번호의 모듈로
    Fill(Node<'t>, u32),
    Name(&'s str, u32, Option<u32>),
    /// 모듈을 연다 — 셋째는 include 한 모듈 안, 넷째는 식 안에서만인가
    Open(u32, Option<u32>, bool),
    /// 이름표 · 연 것을 되돌린다
    Leave(usize, u32),
}

struct Walk<'a, 't, 's> {
    src: &'s str,
    line0: u32,
    wanted: &'a HashSet<usize>,
    tasks: Vec<Task<'t, 's>>,
    values: HashMap<&'s str, Vec<(Value, u32)>>,
    modules: HashMap<&'s str, Vec<(u32, u32)>>,
    /// 묶은 차례(모듈 이름인가) — Leave 가 거꾸로 푼다
    bound: Vec<(bool, &'s str)>,
    nodes: Vec<Module<'s>>,
    opens: Vec<(u32, u32, bool)>,
    open: u32,
    calls: HashMap<usize, String>,
    imports: Vec<Import>,
    /// 자식을 도는 손잡이 — 노드마다 새로 만들지 않는다
    cursor: TreeCursor<'t>,
}

/// wanted = 부름 이름 노드의 자리
pub(super) fn read(root: Node, src: &str, line0: u32, wanted: &HashSet<usize>) -> Scopes {
    let mut w = Walk { src, line0, wanted, tasks: Vec::new(), values: HashMap::new(), modules: HashMap::new(), bound: Vec::new(), nodes: vec![Module::Struct(Vec::new())], opens: Vec::new(), open: 0, calls: HashMap::new(), imports: Vec::new(), cursor: root.walk() };
    w.items(root, Some(0));
    while let Some(t) = w.tasks.pop() {
        w.step(t);
    }
    let mut fields = vec![(MARK.to_string(), w.nodes.len().to_string(), String::new())];
    fields.extend(w.nodes.iter().map(|n| (String::new(), String::new(), n.text())));
    fields.extend(w.opens.iter().map(|(up, m, here)| (String::new(), String::new(), format!("{up} {m}{}", if *here { " l" } else { "" }))));
    Scopes { fields, calls: w.calls, imports: w.imports }
}

impl Module<'_> {
    fn text(&self) -> String {
        match self {
            Module::Struct(items) => {
                let mut out = String::from("S");
                for (k, name, at) in items {
                    out.push(' ');
                    out.push(*k);
                    out.push_str(name);
                    if *k != 'i' {
                        out.push('=');
                    }
                    out.extend(at.map(|a| a.to_string()));
                }
                out
            }
            Module::Functor(body) => format!("F {body}"),
            Module::Applied(functor) => format!("P {functor}"),
            Module::Alias(path) => format!("A {path}"),
            Module::Param => "p".into(),
            Module::Unknown => "?".into(),
        }
    }
}

fn has_word(n: Node, word: &str) -> bool {
    let mut c = n.walk();
    let found = n.children(&mut c).any(|x| x.kind() == word);
    found
}

fn child<'t>(n: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut c = n.walk();
    let found = n.named_children(&mut c).find(|x| x.kind() == kind);
    found
}

/// 이름 하나(연산자 `(+)` 는 아니다)
fn plain(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '\''))
}

impl<'t, 's> Walk<'_, 't, 's> {
    fn text(&self, n: Node) -> &'s str {
        text(n, self.src)
    }

    /// 할 일들을 적은 차례대로 하게 넣는다
    fn plan(&mut self, tasks: impl IntoIterator<Item = Task<'t, 's>>) {
        let at = self.tasks.len();
        self.tasks.extend(tasks);
        self.tasks[at..].reverse();
    }

    fn walk_all(&mut self, n: Node<'t>) {
        let at = self.tasks.len();
        self.tasks.extend(n.named_children(&mut self.cursor).map(Task::Walk));
        self.tasks[at..].reverse();
    }

    fn items(&mut self, n: Node<'t>, into: Option<u32>) {
        let mut c = n.walk();
        self.plan(n.named_children(&mut c).map(|x| Task::Item(x, into)));
    }

    fn leave(&self) -> Task<'t, 's> {
        Task::Leave(self.bound.len(), self.open)
    }

    fn module(&mut self, m: Module<'s>) -> u32 {
        self.nodes.push(m);
        self.nodes.len() as u32 - 1
    }

    fn put(&mut self, into: Option<u32>, item: (char, &'s str, Option<u32>)) {
        if let Some(Module::Struct(items)) = into.and_then(|i| self.nodes.get_mut(i as usize)) {
            items.push(item);
        }
    }

    fn bind(&mut self, name: &'s str, v: Value) {
        if plain(name) {
            self.values.entry(name).or_default().push((v, self.open));
            self.bound.push((false, name));
        }
    }

    fn name_module(&mut self, name: &'s str, node: u32) {
        self.modules.entry(name).or_default().push((node, self.open));
        self.bound.push((true, name));
    }

    /// `A.B` 의 조각들. 주석이 끼었거나 펑터를 부른 꼴이면 없음
    fn segs(&self, n: Node) -> Option<Vec<&'s str>> {
        let segs: Vec<&str> = self.text(n).split('.').map(str::trim).collect();
        segs.iter().all(|s| plain(s)).then_some(segs)
    }

    /// 길의 글(resolve/ml.rs 가 읽는다)
    fn path(&self, segs: &[&str]) -> String {
        let (node, stop) = self.modules.get(segs[0]).and_then(|v| v.last()).map_or((String::new(), 0), |(n, o)| (n.to_string(), *o));
        format!("{}:{stop}:{node}:{}", self.open, segs.join("."))
    }

    /// 길의 첫 모듈이 이 파일 밖의 것이면 그 이름과 길 — 이 파일이 붙인 다른 이름은 따라간다. 이 파일의 struct · 펑터 매개변수 · 펑터가 만든 것이면 없음
    fn outside(&self, segs: &[&'s str]) -> Option<String> {
        let mut path = self.path(segs);
        for _ in 0..8 {
            let mut p = path.splitn(4, ':').skip(2);
            let (node, whole) = (p.next()?, p.next()?);
            let Ok(node) = node.parse::<usize>() else { return Some(whole.to_string()) };
            let Module::Alias(next) = self.nodes.get(node)? else { return None };
            path.clone_from(next);
        }
        None
    }

    /// 파일 밖 모듈에 기대는 줄 — 첫 모듈 이름을 경로로 찾는다(foo.ml ↔ Foo)
    fn import(&mut self, n: Node, segs: &[&'s str], alias: Option<&str>, open: bool) {
        let Some(whole) = self.outside(segs) else { return };
        let first = whole.split('.').next().map(String::from);
        let items = if open { vec!["*".to_string()] } else { Vec::new() };
        self.imports.push(Import { line: row(n, self.line0), path: first, module: Some(whole), alias: alias.map(String::from), items, renamed: Vec::new(), export: false, tail: false, lazy: Default::default(), arm: Default::default(), types: false });
    }

    fn step(&mut self, t: Task<'t, 's>) {
        match t {
            Task::Walk(n) => self.walk(n),
            Task::Item(n, into) => self.item(n, into),
            Task::Param(n) => match n.child_by_field_name("pattern") {
                Some(p) => self.plan(n.child_by_field_name("default").map(Task::Walk).into_iter().chain([Task::Bind(p)])),
                None => self.names(n, &mut |w, name, _| w.bind(name, Value::Local)),
            },
            Task::Bind(n) => self.names(n, &mut |w, name, _| w.bind(name, Value::Local)),
            Task::Define(n, into) => self.define(n, into),
            Task::Fill(n, id) => self.fill(n, id),
            Task::Name(name, node, into) => {
                self.name_module(name, node);
                self.put(into, ('m', name, Some(node)));
            }
            Task::Open(node, into, here) => {
                self.opens.push((self.open, node, here));
                self.open = self.opens.len() as u32;
                self.put(into, ('i', "", Some(node)));
            }
            Task::Leave(bound, open) => {
                for (module, name) in self.bound.drain(bound..).rev() {
                    if module {
                        self.modules.get_mut(name).and_then(Vec::pop);
                    } else {
                        self.values.get_mut(name).and_then(Vec::pop);
                    }
                }
                self.open = open;
            }
        }
    }

    /// 패턴 n 이 묶는 값 이름마다 f, 일급 모듈을 푼 이름 `(module M)` 은 모르는 모듈로 묶는다
    fn names(&mut self, n: Node<'t>, f: &mut dyn FnMut(&mut Self, &'s str, Node<'t>)) {
        let mut left = vec![n];
        while let Some(n) = left.pop() {
            match n.kind() {
                "value_name" | "value_pattern" => f(self, self.text(n), n),
                // `{ loc; txt = t }` — 값을 안 적은 칸은 칸 이름이 곧 변수다
                "field_pattern" => match n.child_by_field_name("pattern") {
                    Some(p) => left.push(p),
                    None => {
                        if let Some(path) = child(n, "field_path") {
                            f(self, self.text(path).rsplit('.').next().unwrap_or("").trim(), path);
                        }
                    }
                },
                "package_pattern" => {
                    if let Some(m) = child(n, "module_name") {
                        let node = self.module(Module::Unknown);
                        self.name_module(self.text(m), node);
                    }
                }
                "module_path" | "constructor_path" | "type_constructor_path" | "attribute" => {}
                _ => {
                    let mut c = n.walk();
                    let at = left.len();
                    left.extend(n.named_children(&mut c));
                    left[at..].reverse();
                }
            }
        }
    }

    fn define(&mut self, n: Node<'t>, into: Option<u32>) {
        let one = |w: &mut Self, name: &'s str, at: Option<u32>| {
            match at.filter(|_| into.is_some()) {
                Some(d) => w.bind(name, Value::Def(d)),
                None => w.bind(name, Value::Local),
            }
            if plain(name) {
                w.put(into, ('v', name, at));
            }
        };
        if n.kind() == "external" {
            if let Some(v) = child(n, "value_name") {
                one(self, self.text(v), Some(row(v, self.line0)));
            }
            return;
        }
        let mut c = n.walk();
        let bindings: Vec<Node> = n.named_children(&mut c).filter(|b| b.kind() == "let_binding").collect();
        for b in bindings {
            let Some(p) = b.child_by_field_name("pattern").or_else(|| child(b, "value_name")) else { continue };
            let at = (p.kind() == "value_name").then(|| row(p, self.line0));
            self.names(p, &mut |w, name, _| one(w, name, at));
        }
    }

    /// 매개변수들 · 몸을 제 자리 안에서
    fn with_params(&mut self, n: Node<'t>) {
        let leave = self.leave();
        let mut c = n.walk();
        let pattern = n.child_by_field_name("pattern").map(|p| p.id());
        let parts: Vec<Task> = n.named_children(&mut c).filter(|x| Some(x.id()) != pattern).map(|x| if x.kind() == "parameter" { Task::Param(x) } else { Task::Walk(x) }).chain([leave]).collect();
        self.plan(parts);
    }

    fn item(&mut self, n: Node<'t>, into: Option<u32>) {
        match n.kind() {
            "value_definition" => {
                let mut c = n.walk();
                let bodies: Vec<Task> = n.named_children(&mut c).filter(|b| b.kind() == "let_binding").map(Task::Walk).collect();
                if has_word(n, "rec") {
                    self.plan([Task::Define(n, into)].into_iter().chain(bodies));
                } else {
                    self.plan(bodies.into_iter().chain([Task::Define(n, into)]));
                }
            }
            "external" => self.define(n, into),
            "module_definition" => {
                let mut c = n.walk();
                let bindings: Vec<Node> = n.named_children(&mut c).filter(|b| b.kind() == "module_binding").collect();
                let (mut names, mut bodies) = (Vec::new(), Vec::new());
                for b in bindings {
                    let id = self.module(Module::Unknown);
                    bodies.push(Task::Fill(b, id));
                    names.extend(child(b, "module_name").map(|m| Task::Name(self.text(m), id, into)));
                }
                if has_word(n, "rec") {
                    self.plan(names.into_iter().chain(bodies));
                } else {
                    self.plan(bodies.into_iter().chain(names));
                }
            }
            "open_module" | "include_module" => {
                let Some(m) = n.child_by_field_name("module") else { return };
                let include = n.kind() == "include_module";
                if let (true, true, Some(segs)) = (into.is_some(), m.kind() == "module_path", self.segs(m)) {
                    self.import(n, &segs, None, true);
                }
                let id = self.module(Module::Unknown);
                self.plan([Task::Fill(m, id), Task::Open(id, into.filter(|_| include), into.is_none())]);
            }
            "module_type_definition" | "value_specification" | "attribute" | "floating_attribute" | "item_attribute" => {}
            // 못 읽은 자리 안의 정의들도 이 자리의 것이다
            "ERROR" => self.items(n, into),
            _ => self.walk(n),
        }
    }

    fn fill(&mut self, n: Node<'t>, id: u32) {
        let mut n = n;
        // 타입을 적은 것 · 괄호 — 속의 것
        while matches!(n.kind(), "typed_module_expression" | "parenthesized_module_expression") {
            let mut c = n.walk();
            let Some(inner) = n.child_by_field_name("module").or_else(|| n.named_children(&mut c).find(|x| !x.kind().contains("comment"))) else { return };
            n = inner;
        }
        let made = match n.kind() {
            "structure" => {
                let leave = self.leave();
                let mut c = n.walk();
                self.plan(n.named_children(&mut c).map(|x| Task::Item(x, Some(id))).chain([leave]));
                Module::Struct(Vec::new())
            }
            "module_path" => match self.segs(n) {
                Some(segs) => Module::Alias(self.path(&segs)),
                None => Module::Unknown,
            },
            // module F (X : S) = 몸 · functor (X : S) -> 몸 · module M = 몸
            "module_binding" | "functor" => {
                let mut c = n.walk();
                let params: Vec<Node> = n.named_children(&mut c).filter(|p| p.kind() == "module_parameter").collect();
                let Some(body) = n.child_by_field_name("body") else { return };
                if params.is_empty() {
                    if let (true, Some(segs), Some(name)) = (body.kind() == "module_path", self.segs(body), child(n, "module_name")) {
                        let name = self.text(name);
                        self.import(n, &segs, Some(name), false);
                    }
                    return self.fill(body, id);
                }
                self.tasks.push(self.leave());
                let many = params.len();
                for p in params {
                    if let Some(name) = child(p, "module_name") {
                        let node = self.module(Module::Param);
                        self.name_module(self.text(name), node);
                    }
                }
                let mut inner = self.module(Module::Unknown);
                self.tasks.push(Task::Fill(body, inner));
                // 매개변수마다 한 겹 — F (A) (B) 는 두 번 부른 것이다
                for _ in 1..many {
                    inner = self.module(Module::Functor(inner));
                }
                Module::Functor(inner)
            }
            "module_application" => {
                for part in ["functor", "argument"] {
                    if let Some((m, segs)) = n.child_by_field_name(part).filter(|m| m.kind() == "module_path").and_then(|m| Some((m, self.segs(m)?))) {
                        self.import(m, &segs, None, false);
                    }
                }
                let functor = self.module(Module::Unknown);
                let argument = n.child_by_field_name("argument").map(|a| Task::Fill(a, self.module(Module::Unknown)));
                self.plan(n.child_by_field_name("functor").map(|f| Task::Fill(f, functor)).into_iter().chain(argument));
                Module::Applied(functor)
            }
            _ => {
                self.walk_all(n);
                Module::Unknown
            }
        };
        self.nodes[id as usize] = made;
    }

    fn walk(&mut self, n: Node<'t>) {
        // 잎에는 볼 것이 없다 — 노드의 태반이라 종류를 묻기 전에 넘긴다
        if n.named_child_count() == 0 {
            return;
        }
        match n.kind() {
            "value_path" => self.used(n),
            "let_expression" | "let_class_expression" | "let_open_class_expression" => {
                let leave = self.leave();
                let mut c = n.walk();
                let body = n.child_by_field_name("body").map(|b| b.id());
                let parts: Vec<Task> = n.named_children(&mut c).map(|x| if Some(x.id()) == body { Task::Walk(x) } else { Task::Item(x, None) }).chain([leave]).collect();
                self.plan(parts);
            }
            "let_binding" | "fun_expression" | "class_function" | "class_binding" | "method_definition" => self.with_params(n),
            "match_case" => {
                let leave = self.leave();
                let mut c = n.walk();
                let pattern = n.child_by_field_name("pattern").map(|b| b.id());
                let parts: Vec<Task> = n.named_children(&mut c).map(|x| if Some(x.id()) == pattern { Task::Bind(x) } else { Task::Walk(x) }).chain([leave]).collect();
                self.plan(parts);
            }
            "for_expression" => {
                let leave = self.leave();
                let mut c = n.walk();
                let name = n.child_by_field_name("name");
                let (ends, body): (Vec<Node>, Vec<Node>) = n.named_children(&mut c).filter(|x| Some(x.id()) != name.map(|m| m.id())).partition(|x| x.kind() != "do_clause");
                self.plan(ends.into_iter().map(Task::Walk).chain(name.map(Task::Bind)).chain(body.into_iter().map(Task::Walk)).chain([leave]));
            }
            // M.( … )
            "local_open_expression" => {
                let (Some(m), Some(e)) = (child(n, "module_path"), n.child_by_field_name("expression")) else { return self.walk_all(n) };
                let leave = self.leave();
                let id = self.module(Module::Unknown);
                self.plan([Task::Fill(m, id), Task::Open(id, None, true), Task::Walk(e), leave]);
            }
            "object_expression" => {
                let leave = self.leave();
                let mut c = n.walk();
                let me = n.child_by_field_name("self").map(|b| b.id());
                let parts: Vec<Task> = n.named_children(&mut c).map(|x| if Some(x.id()) == me { Task::Bind(x) } else { Task::Walk(x) }).chain([leave]).collect();
                self.plan(parts);
            }
            "instance_variable_definition" => {
                if let Some(v) = child(n, "instance_variable_name") {
                    self.bind(self.text(v), Value::Local);
                }
                self.walk_all(n);
            }
            "package_expression" => match n.child_by_field_name("module") {
                Some(m) => {
                    let id = self.module(Module::Unknown);
                    self.tasks.push(Task::Fill(m, id));
                }
                None => self.walk_all(n),
            },
            "structure" => {
                let id = self.module(Module::Unknown);
                self.fill(n, id);
            }
            // new M.c
            "new_expression" => {
                if let Some(m) = child(n, "class_path").and_then(|c| child(c, "module_path")) {
                    if let Some(segs) = self.segs(m) {
                        self.import(m, &segs, None, false);
                    }
                }
            }
            "module_type_definition" | "signature" => {}
            "value_definition" | "module_definition" | "open_module" | "include_module" | "external" => self.item(n, None),
            _ => self.walk_all(n),
        }
    }

    /// 부름의 이름이면 그 자리에서 보이는 것을 적는다
    fn used(&mut self, n: Node<'t>) {
        if !self.wanted.contains(&n.start_byte()) {
            return;
        }
        let Some(name) = child(n, "value_name").map(|v| self.text(v)).filter(|v| plain(v)) else { return };
        let path = match child(n, "module_path") {
            Some(m) => {
                let Some(segs) = self.segs(m) else { return };
                self.import(n, &segs, None, false);
                self.path(&segs)
            }
            None => {
                let (what, stop) = self.values.get(name).and_then(|v| v.last()).map_or((String::new(), 0), |(v, open)| (match v { Value::Local => "L".into(), Value::Def(d) => format!("D{d}") }, *open));
                format!("{}:{stop}:{what}:", self.open)
            }
        };
        self.calls.insert(n.start_byte(), format!("{path}:{name}"));
    }
}
