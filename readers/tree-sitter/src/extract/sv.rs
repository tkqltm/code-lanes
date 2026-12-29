//! Verilog · SystemVerilog 의 짜임새 — 문법(tree-sitter-verilog)이 클래스 몸 하나를 놓치면 그 파일의 나머지 메서드가 어느 클래스 것인지,
//! 심하면 정의인지조차 모르게 된다. class · function · module 과 그 끝 낱말은 예약어라 낱말만 훑어도 짝이 맞으니, 정의와 담는 곳은 여기서 읽는다.
//! 부름은 문법이 찾은 자리를 쓰되, 그 자리의 글이 부름 꼴인지와 앞에 붙은 한정어(`C#(T)::f` · `super.f`)는 글로 다시 본다.
//!
//! `ifdef 갈래는 갈래마다 같은 자리에서 시작한 것으로 본다(앞 갈래에서 연 것은 `else 에서 닫는다) — 갈래마다 머리를 따로 적고 몸을 함께 쓰는 꼴에서 짝이 어긋나지 않게.

use crate::spec::Kind;

/// 이름 붙은 덩이 하나
#[derive(Debug, PartialEq)]
pub struct Unit {
    pub kind: Kind,
    /// 이름 글의 범위
    pub name: (usize, usize),
    /// 밖에서 쓴 메서드 `function void C::f(…)` 의 C
    pub owner: Option<(usize, usize)>,
    /// 여는 낱말부터 끝 낱말까지
    pub range: (usize, usize),
    /// 부모 클래스 이름(끝 조각). 부모가 타입 매개변수면(`class A #(type B = C) extends B`) 기본값 C 와 B 둘 — 넣기에 따라 C 가 아닐 수 있다
    pub bases: Vec<String>,
}

/// 파일 하나의 짜임새
pub struct Shape {
    /// 글 차례. 생성자(이름 new)도 든다 — 그 안의 부름 · 변수가 어느 클래스 것인지 가리는 데 쓴다
    pub units: Vec<Unit>,
    /// `define 한 줄(이은 줄까지)의 범위와 그 안의 이름 범위
    pub defines: Vec<((usize, usize), (usize, usize))>,
    /// 변수 선언(필드 · 매개변수 · 지역) — 글 차례
    vars: Vec<Var>,
    /// `begin … end` · `fork … join` 의 범위 — 여는 자리 차례. 그 안의 선언은 그 안에서만 보인다
    blocks: Vec<(usize, usize)>,
}

/// 변수 하나 — 이름과 적은 타입의 끝 이름(없으면 int · string 같은 기본 타입), 몇 겹의 배열 · 큐인가
struct Var {
    name: (usize, usize),
    ty: Option<(usize, usize)>,
    many: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tok {
    Word,
    /// 백틱 뒤 이름(`ifdef · `uvm_info)
    Tick,
    Text,
    Sign(u8),
}

struct Lex<'s> {
    b: &'s [u8],
    at: usize,
    defines: Vec<((usize, usize), (usize, usize))>,
}

pub fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c >= 0x80
}

/// 빈칸과 주석을 건너뛴 자리
pub fn skip(b: &[u8], mut i: usize) -> usize {
    loop {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        match b.get(i..i + 2) {
            Some(b"//") => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            Some(b"/*") => {
                i += 2;
                while i < b.len() && !b[i..].starts_with(b"*/") {
                    i += 1;
                }
                i = (i + 2).min(b.len());
            }
            _ => return i,
        }
    }
}

/// 여는 괄호 자리 → 짝 닫는 괄호 다음 자리(글 · 주석 안의 괄호는 세지 않는다)
fn past(b: &[u8], open: usize) -> usize {
    let mut lex = Lex { b, at: open, defines: Vec::new() };
    let mut depth = 0usize;
    while let Some((t, _, e)) = lex.next() {
        match t {
            Tok::Sign(b'(' | b'[' | b'{') => depth += 1,
            Tok::Sign(b')' | b']' | b'}') => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return e;
                }
            }
            _ => {}
        }
    }
    b.len()
}

impl<'s> Lex<'s> {
    fn next(&mut self) -> Option<(Tok, usize, usize)> {
        let b = self.b;
        loop {
            let s = skip(b, self.at);
            let &c = b.get(s)?;
            let mut e = s + 1;
            let run = |mut i: usize| {
                while i < b.len() && word(b[i]) {
                    i += 1;
                }
                i
            };
            let t = match c {
                b'"' => {
                    while e < b.len() && b[e] != b'"' && b[e] != b'\n' {
                        // 이은 줄(`\` 다음 줄 바꿈)도 글 안이다
                        e += if b[e] == b'\\' { 2 } else { 1 };
                    }
                    e = (e + 1).min(b.len());
                    Tok::Text
                }
                // 빠져나온 이름(\a+b )은 빈칸까지가 이름이다
                b'\\' => {
                    while e < b.len() && !b[e].is_ascii_whitespace() {
                        e += 1;
                    }
                    Tok::Word
                }
                b'`' => {
                    e = run(e);
                    if &b[s..e] == b"`define" {
                        let n = skip(b, e);
                        let name = (n, run(n));
                        // `\` 로 이은 줄까지
                        while e < b.len() && !(b[e] == b'\n' && b[e - 1] != b'\\' && !b[..e].ends_with(b"\\\r")) {
                            e += 1;
                        }
                        self.defines.push(((s, e), name));
                        self.at = e;
                        continue;
                    }
                    Tok::Tick
                }
                c if word(c) => {
                    e = run(e);
                    Tok::Word
                }
                c => Tok::Sign(c),
            };
            self.at = e;
            return Some((t, s, e));
        }
    }

    fn peek(&mut self) -> Option<(Tok, usize, usize)> {
        let (at, n) = (self.at, self.defines.len());
        let t = self.next();
        self.at = at;
        self.defines.truncate(n);
        t
    }

    fn text(&self, r: (usize, usize)) -> &'s [u8] {
        &self.b[r.0..r.1]
    }

    /// 다음이 `#( … )` 면 그 안의 범위까지 읽고 지나간다
    fn params(&mut self) -> Option<(usize, usize)> {
        if self.peek()?.0 != Tok::Sign(b'#') {
            return None;
        }
        let back = self.at;
        self.next();
        let Some((Tok::Sign(b'('), s, _)) = self.peek() else {
            self.at = back;
            return None;
        };
        self.at = past(self.b, s);
        Some((s, self.at))
    }

    /// `A` · `p::A` · `A#(T)::B` 의 끝 이름(뒤에 붙은 `#(…)` 까지 지나간다)
    fn path(&mut self) -> Option<(usize, usize)> {
        let mut last = None;
        while let Some((Tok::Word, s, e)) = self.peek() {
            self.next();
            last = Some((s, e));
            self.params();
            let here = skip(self.b, self.at);
            if !self.b[here..].starts_with(b"::") {
                break;
            }
            self.at = here + 2;
        }
        last
    }

    /// 문장 끝 `;` 까지(괄호 안의 것은 빼고)
    fn semi(&mut self) {
        while let Some((t, s, _)) = self.next() {
            match t {
                Tok::Sign(b';') => return,
                Tok::Sign(b'(' | b'[' | b'{') => self.at = past(self.b, s),
                _ => {}
            }
        }
    }
}

/// 타입 매개변수 `type T = 기본값` → (T, 기본값 끝 이름)
fn defaults(b: &[u8], (from, to): (usize, usize)) -> Vec<(Vec<u8>, String)> {
    let mut lex = Lex { b: &b[..to], at: from + 1, defines: Vec::new() };
    let mut out = Vec::new();
    let mut typed = false;
    while let Some((t, s, e)) = lex.next() {
        match t {
            Tok::Word if lex.text((s, e)) == b"type" => typed = true,
            Tok::Word if typed => {
                if let Some((Tok::Sign(b'='), ..)) = lex.peek() {
                    lex.next();
                    if let Some(d) = lex.path() {
                        out.push((b[s..e].to_vec(), String::from_utf8_lossy(&b[d.0..d.1]).into_owned()));
                    }
                }
            }
            // 뒤에 다른 매개변수(`int W = 3`)가 와도 `이름 = 이름` 만 담기니 쓰이지 않는다
            Tok::Sign(b'(' | b'[' | b'{') => lex.at = past(lex.b, s),
            _ => {}
        }
    }
    out
}

/// 끝 낱말 → 닫는 것
fn closes(w: &[u8]) -> Option<&'static [&'static [u8]]> {
    Some(match w {
        b"endmodule" => &[b"module", b"macromodule"],
        b"endclass" => &[b"class"],
        b"endfunction" => &[b"function"],
        b"endtask" => &[b"task"],
        b"endpackage" => &[b"package"],
        b"endinterface" => &[b"interface"],
        b"endprogram" => &[b"program"],
        b"endprimitive" => &[b"primitive"],
        _ => return None,
    })
}

/// 기본 타입 — 뒤의 이름은 클래스 값이 아니다
const BASIC: &[&[u8]] = &[
    b"bit", b"byte", b"chandle", b"event", b"int", b"integer", b"logic", b"longint", b"real", b"realtime", b"reg", b"shortint", b"shortreal", b"string", b"time", b"tri", b"wire", b"signed", b"unsigned", b"process", b"mailbox", b"semaphore",
];
/// 선언 앞에 붙는 낱말
const LEAD: &[&[u8]] = &[b"input", b"output", b"inout", b"ref", b"const", b"static", b"automatic", b"local", b"protected", b"rand", b"randc", b"var", b"virtual"];
/// `낱말 이름 ;` 꼴로 쓰지만 선언이 아닌 것
const VERB: &[&[u8]] = &[
    b"return", b"assign", b"deassign", b"force", b"release", b"disable", b"wait", b"else", b"typedef", b"import", b"export", b"default", b"posedge", b"negedge", b"edge", b"or", b"and", b"not", b"buf", b"nand", b"nor", b"xor", b"xnor", b"genvar", b"parameter", b"localparam", b"modport",
    b"clocking", b"case", b"casex", b"casez", b"if", b"for", b"foreach", b"while", b"repeat", b"do", b"begin", b"end", b"fork", b"join", b"join_any", b"join_none", b"extends", b"implements", b"unique", b"priority", b"enum", b"struct", b"union", b"packed", b"with", b"inside", b"iff", b"supply0", b"supply1",
    b"specparam", b"defparam", b"constraint", b"solve", b"before", b"cover", b"assert", b"assume", b"property", b"sequence", b"void", b"extern", b"pure", b"type", b"endcase", b"endgenerate", b"generate", b"endgroup", b"covergroup", b"coverpoint", b"cross", b"bins", b"alias", b"bind", b"always", b"initial", b"final",
    b"always_comb", b"always_ff", b"always_latch", b"tagged", b"this", b"super", b"null", b"class", b"module", b"macromodule", b"interface", b"package", b"program", b"primitive",
];

/// 파일의 변수 선언 — `타입 이름` 다음이 `;` · `=` · `,` · `)` · `[` 인 자리. 문장 머리와, 함수 머리의 매개변수 목록에서만 본다
fn vars(b: &[u8]) -> (Vec<Var>, Vec<(usize, usize)>) {
    let mut lex = Lex { b, at: 0, defines: Vec::new() };
    let mut out: Vec<Var> = Vec::new();
    let mut blocks: Vec<(usize, usize)> = Vec::new();
    // 아직 안 닫은 블록 — blocks 의 자리
    let mut inside: Vec<usize> = Vec::new();
    // 선언이 올 수 있는 자리인가, 앞 선언과 타입을 함께 쓰는 자리인가(`C a, b;`)
    let mut start = true;
    let mut shared: Option<(Option<(usize, usize)>, usize)> = None;
    // 열린 괄호 — 함수 · task 머리의 매개변수 목록인가
    let mut open: Vec<bool> = Vec::new();
    // 이 문장에 function · task 가 나왔고 아직 괄호를 안 열었다
    let mut head = false;
    while let Some((t, s, e)) = lex.next() {
        match t {
            Tok::Sign(c @ (b'(' | b'[' | b'{')) => {
                let list = c == b'(' && head && open.is_empty();
                head &= c != b'(';
                start = list;
                if list {
                    shared = None;
                }
                open.push(list);
            }
            Tok::Sign(b')' | b']' | b'}') => {
                if open.pop() == Some(true) {
                    shared = None;
                }
                start = false;
            }
            Tok::Sign(b';') => {
                (start, shared, head) = (true, None, false);
                open.clear();
            }
            Tok::Sign(b',') => start = shared.is_some() && open.is_empty() || open.last() == Some(&true),
            Tok::Sign(_) | Tok::Text => start = false,
            // 뒤에 `;` 를 붙이지 않는 매크로 한 줄 다음에도 선언이 온다
            Tok::Tick => {
                if let Some((Tok::Sign(b'('), s, _)) = lex.peek() {
                    lex.at = past(b, s);
                }
            }
            Tok::Word => {
                let w = &b[s..e];
                if matches!(w, b"function" | b"task") {
                    (head, start) = (true, false);
                    continue;
                }
                if closes(w).is_some() || matches!(w, b"begin" | b"fork" | b"else" | b"end" | b"join" | b"join_any" | b"join_none") {
                    (start, shared, head) = (true, None, false);
                    match w {
                        b"begin" | b"fork" => {
                            inside.push(blocks.len());
                            blocks.push((s, b.len()));
                        }
                        b"else" => {}
                        b"end" | b"join" | b"join_any" | b"join_none" => inside.pop().into_iter().for_each(|i| blocks[i].1 = e),
                        // 함수 · 클래스가 끝났는데 안 닫힌 블록(`ifdef 가 갈라 놓은 것)
                        _ => inside.drain(..).for_each(|i| blocks[i].1 = e),
                    }
                    // `end : 이름표`
                    if let Some((Tok::Sign(b':'), ..)) = lex.peek() {
                        lex.next();
                        lex.next();
                    }
                    continue;
                }
                if !start || LEAD.contains(&w) {
                    continue;
                }
                start = false;
                if VERB.contains(&w) || w[0].is_ascii_digit() {
                    continue;
                }
                let ends = |t: Option<(Tok, usize, usize)>| matches!(t, Some((Tok::Sign(b';' | b'=' | b',' | b')' | b'['), ..)));
                // 자리 i 부터 이어지는 `[…]` 의 수
                let arrays = |mut i: usize| {
                    let mut n = 0;
                    while b.get(skip(b, i)) == Some(&b'[') {
                        i = past(b, skip(b, i));
                        n += 1;
                    }
                    n
                };
                if let (Some((ty, many)), true) = (shared, ends(lex.peek())) {
                    out.push(Var { name: (s, e), ty, many: many + arrays(e) });
                    continue;
                }
                let basic = BASIC.contains(&w);
                lex.at = s;
                let Some(ty) = lex.path() else { continue };
                // `int unsigned x` · `logic signed [3:0] x` · `C [3:0] x`
                let mut dims = 0;
                while let Some((t, s, e)) = lex.peek() {
                    match t {
                        Tok::Sign(b'[') => {
                            lex.at = past(b, s);
                            dims += 1;
                        }
                        Tok::Word if basic && matches!(&b[s..e], b"signed" | b"unsigned") => {
                            lex.next();
                        }
                        _ => break,
                    }
                }
                let Some((Tok::Word, ns, ne)) = lex.peek() else { continue };
                let back = lex.at;
                lex.next();
                let after = lex.peek();
                if !ends(after) || VERB.contains(&&b[ns..ne]) {
                    lex.at = back;
                    continue;
                }
                let ty = (!basic).then_some(ty);
                shared = Some((ty, dims));
                out.push(Var { name: (ns, ne), ty, many: dims + arrays(ne) });
            }
        }
    }
    (out, blocks)
}

pub fn shape(src: &str) -> Shape {
    let b = src.as_bytes();
    let mut lex = Lex { b, at: 0, defines: Vec::new() };
    let mut units: Vec<Unit> = Vec::new();
    // 열린 것 — (여는 낱말, units 의 자리)
    let mut open: Vec<(&[u8], usize)> = Vec::new();
    // `ifdef 자리에서 열려 있던 것들
    let mut arms: Vec<Vec<(&[u8], usize)>> = Vec::new();
    // 지금 문장에 앞서 나온 낱말 — 몸이 없는 선언(extern · pure · import · export), typedef, virtual
    let (mut bare, mut typedef, mut virt) = (false, false, false);
    let mut depth = 0usize;
    let mut before: &[u8] = b"";
    while let Some((t, s, e)) = lex.next() {
        let w = &b[s..e];
        match t {
            Tok::Sign(c) => {
                match c {
                    b';' => (bare, typedef, virt, depth) = (false, false, false, 0),
                    b'(' => depth += 1,
                    b')' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                before = w;
                continue;
            }
            Tok::Tick => {
                match w {
                    b"`ifdef" | b"`ifndef" => {
                        lex.next();
                        arms.push(open.clone());
                    }
                    b"`else" | b"`elsif" => {
                        if w == b"`elsif" {
                            lex.next();
                        }
                        if let Some(was) = arms.last() {
                            for (_, i) in open.iter().filter(|o| !was.contains(o)) {
                                units[*i].range.1 = s;
                            }
                            open.clone_from(was);
                        }
                        (bare, typedef, virt, depth) = (false, false, false, 0);
                    }
                    b"`endif" => {
                        arms.pop();
                    }
                    _ => {}
                }
                continue;
            }
            Tok::Text => continue,
            Tok::Word => {}
        }
        let prev = std::mem::replace(&mut before, w);
        if let Some(kinds) = closes(w) {
            if let Some(i) = open.iter().rposition(|o| kinds.contains(&o.0)) {
                for (_, u) in open.drain(i..) {
                    units[u].range.1 = e;
                }
            }
            // 끝 이름표 `endclass : C`
            if let Some((Tok::Sign(b':'), ..)) = lex.peek() {
                lex.next();
                lex.next();
            }
            (bare, typedef, virt, depth) = (false, false, false, 0);
            continue;
        }
        match w {
            b"extern" | b"pure" | b"import" | b"export" => bare = true,
            b"typedef" => typedef = true,
            b"virtual" => virt = true,
            b"function" | b"task" if depth == 0 && prev != b"with" => {
                // 이름은 첫 `(` 나 `;` 바로 앞 낱말이다 — 그 앞은 돌려주는 타입
                let mut name: Option<(usize, usize)> = None;
                let mut owner = None;
                loop {
                    match lex.peek() {
                        Some((Tok::Word, ..)) => {
                            let from = skip(b, lex.at);
                            // `C::f` 의 C 는 밖에서 쓴 메서드의 담는 곳이거나 타입의 꾸러미다 — 이름에 바로 붙은 것만 담는 곳
                            let Some(last) = lex.path() else { break };
                            owner = None;
                            if last.0 > from {
                                let mut head = Lex { b: &b[..last.0], at: from, defines: Vec::new() };
                                while let Some((Tok::Word, s, e)) = head.next() {
                                    owner = Some((s, e));
                                    head.params();
                                    head.at = skip(b, head.at) + 2;
                                }
                            }
                            name = Some(last);
                        }
                        Some((Tok::Sign(b'['), s, _)) => lex.at = past(b, s),
                        Some((Tok::Tick, ..)) => {
                            lex.next();
                        }
                        _ => break,
                    }
                }
                if matches!(lex.peek(), Some((Tok::Sign(b'(' | b';'), ..))) {
                    lex.semi();
                    if let Some(n) = name {
                        if !bare {
                            // 함수는 겹치지 않는다 — 끝 낱말을 잃은 앞 함수는 여기서 닫는다
                            while let Some((_, u)) = open.pop_if(|o| matches!(o.0, b"function" | b"task")) {
                                units[u].range.1 = s;
                            }
                            open.push((w, units.len()));
                        }
                        let kind = if bare { Kind::Proto } else { Kind::Function };
                        units.push(Unit { kind, name: n, owner, range: (s, lex.at), bases: Vec::new() });
                    }
                }
                (bare, typedef, virt, depth) = (false, false, false, 0);
            }
            b"class" if !typedef && depth == 0 => {
                let iface = prev == b"interface";
                let mut n = lex.next();
                if n.is_some_and(|(_, s, e)| matches!(&b[s..e], b"automatic" | b"static")) {
                    n = lex.next();
                }
                let Some((Tok::Word, ns, ne)) = n else { continue };
                let defs = lex.params().map(|r| defaults(b, r)).unwrap_or_default();
                let mut bases = Vec::new();
                match lex.peek() {
                    Some((Tok::Word, s, e)) if matches!(&b[s..e], b"extends" | b"implements") => {
                        lex.next();
                        if &b[s..e] == b"extends" {
                            if let Some((s, e)) = lex.path() {
                                bases.extend(defs.iter().find(|d| d.0 == b[s..e]).map(|d| d.1.clone()));
                                bases.push(src[s..e].to_string());
                            }
                        }
                    }
                    Some((Tok::Sign(b';'), ..)) => {}
                    _ => continue,
                }
                lex.semi();
                open.push((b"class", units.len()));
                units.push(Unit { kind: if iface { Kind::Interface } else { Kind::Class }, name: (ns, ne), owner: None, range: (s, lex.at), bases });
                (bare, typedef, virt, depth) = (false, false, false, 0);
            }
            b"module" | b"macromodule" | b"package" | b"interface" | b"program" | b"primitive" if !virt && !typedef && !bare && depth == 0 => {
                let back = lex.at;
                let mut n = lex.next();
                if n.is_some_and(|(_, s, e)| matches!(&b[s..e], b"automatic" | b"static")) {
                    n = lex.next();
                }
                // 옛 Verilog 는 이 낱말들을 이름으로도 쓴다 — 뒤에 이름과 머리가 와야 여는 낱말이다
                let head = match lex.peek() {
                    Some((Tok::Sign(b'(' | b'#' | b';'), ..)) => true,
                    Some((Tok::Word, s, e)) => &b[s..e] == b"import",
                    Some((Tok::Tick, ..)) => true,
                    _ => false,
                };
                let Some((Tok::Word, ns, ne)) = n.filter(|n| head && &b[n.1..n.2] != b"class") else {
                    lex.at = back;
                    continue;
                };
                lex.semi();
                let kind = match w {
                    b"package" => Kind::Module,
                    b"interface" => Kind::Interface,
                    _ => Kind::Class,
                };
                open.push((w, units.len()));
                units.push(Unit { kind, name: (ns, ne), owner: None, range: (s, lex.at), bases: Vec::new() });
            }
            _ => {}
        }
    }
    for (_, u) in open {
        units[u].range.1 = b.len();
    }
    let (vars, blocks) = vars(b);
    Shape { units, defines: lex.defines, vars, blocks }
}

/// `받는 쪽.이름(…)` 의 이름 범위 — 문법은 문장으로 쓴 `obj.m(…);` 를 거의 놓치고, 깨진 함수에서는 식 안의 것도 놓친다.
/// 이름으로 잇는 포트 `.clk(x)` 앞에는 이름이나 닫는 괄호가 없다. 글 · 주석 · `define 몸은 지나간다
pub fn dotted(src: &str) -> Vec<(usize, usize)> {
    let b = src.as_bytes();
    let mut lex = Lex { b, at: 0, defines: Vec::new() };
    let mut out = Vec::new();
    // 받는 쪽일 수 있는 것이 바로 앞에 있었나, 그 앞의 낱말이 function · task 인가(`task s.Read(…)` 은 정의다)
    let (mut held, mut told) = (false, false);
    while let Some((t, s, e)) = lex.next() {
        // `ifdef 뒤의 낱말은 매크로 이름이다
        if t == Tok::Tick && matches!(&b[s..e], b"`ifdef" | b"`ifndef" | b"`elsif") {
            lex.next();
            held = false;
            continue;
        }
        if t == Tok::Sign(b'.') && held {
            if let Some((Tok::Word, ns, ne)) = lex.peek() {
                lex.next();
                if !told && matches!(lex.peek(), Some((Tok::Sign(b'('), ..))) {
                    out.push((ns, ne));
                }
                continue;
            }
        }
        if t != Tok::Word || !held {
            told = false;
        }
        told |= t == Tok::Word && matches!(&b[s..e], b"function" | b"task");
        held = match t {
            Tok::Word => !b[s].is_ascii_digit(),
            Tok::Sign(c) => matches!(c, b')' | b']'),
            _ => false,
        };
    }
    out
}

/// 자리 → 줄 번호(1 부터)
pub struct Lines(Vec<usize>);

impl Lines {
    pub fn new(src: &str) -> Lines {
        Lines(src.bytes().enumerate().filter(|(_, b)| *b == b'\n').map(|(i, _)| i).collect())
    }

    pub fn of(&self, at: usize) -> u32 {
        self.0.partition_point(|&n| n < at) as u32 + 1
    }
}

impl Shape {
    /// 매크로 몸이 만들어 내는 함수 · task 이름의 범위 — (매크로 이름, 함수 이름). 이름을 이어 붙이는 것(`do_``T`)은 뺀다
    pub fn made(&self, src: &str) -> Vec<((usize, usize), (usize, usize))> {
        let b = src.as_bytes();
        let mut out = Vec::new();
        for &((_, end), name) in &self.defines {
            let mut lex = Lex { b: &b[..end], at: name.1, defines: Vec::new() };
            // function · task 다음에 나온 낱말 가운데 `(` · `;` 바로 앞의 것
            let (mut head, mut last) = (false, None);
            while let Some((t, s, e)) = lex.next() {
                match t {
                    Tok::Word if matches!(&b[s..e], b"function" | b"task") => (head, last) = (true, None),
                    Tok::Word if head && b[s] != b'\\' => last = (b[s - 1] != b'`' && b.get(e) != Some(&b'`')).then_some((s, e)),
                    // `T#(int) f(…)` 의 매개변수 괄호
                    Tok::Sign(b'#') if matches!(lex.peek(), Some((Tok::Sign(b'('), ..))) => {
                        lex.at = past(lex.b, skip(lex.b, e));
                    }
                    Tok::Sign(b'(' | b';') if head => {
                        out.extend(last.map(|n| (name, n)));
                        head = false;
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// 자리 at 을 둘러싼 함수와, 그 함수 · 자리가 든 클래스(모듈)
    fn around(&self, b: &[u8], at: usize) -> [Option<&Unit>; 2] {
        let near = |fun: bool| self.units.iter().filter(|u| (u.kind == Kind::Function) == fun && u.kind != Kind::Proto && u.range.0 <= at && at < u.range.1).min_by_key(|u| u.range.1 - u.range.0);
        let fun = near(true);
        // 밖에서 쓴 메서드 `C::f` 의 필드는 C 의 것이다
        let class = match fun.and_then(|f| f.owner) {
            Some(o) => self.units.iter().find(|u| u.kind == Kind::Class && b[u.name.0..u.name.1] == b[o.0..o.1]),
            None => near(false),
        };
        [fun, class]
    }

    /// 어느 함수 안의 변수인가(매개변수도 든다)
    fn in_function(&self, v: &Var) -> bool {
        self.units.iter().any(|f| matches!(f.kind, Kind::Function | Kind::Proto) && f.range.0 <= v.name.0 && v.name.0 < f.range.1)
    }

    /// 함수 fun 안에서 자리 at 을 둘러싼 가장 안쪽 블록
    fn block(&self, fun: &Unit, at: usize) -> Option<(usize, usize)> {
        let from = self.blocks.partition_point(|b| b.0 < fun.range.0);
        self.blocks[from..].iter().take_while(|b| b.0 <= at).filter(|b| at < b.1).last().copied()
    }

    /// 자리 at 에서 보이는 변수 name 의 (타입, 몇 겹의 배열인가) — 둘러싼 블록부터 함수의 매개변수까지, 없으면 둘러싼 클래스(모듈)의 필드.
    /// None = 선언이 안 보이거나 여럿이 엇갈린다, 빈 타입 = 클래스 값이 아니다
    fn type_of<'s>(&self, src: &'s str, name: &str, at: usize) -> Option<(&'s str, usize)> {
        for unit in self.around(src.as_bytes(), at).into_iter().flatten() {
            let from = self.vars.partition_point(|v| v.name.0 < unit.range.0);
            // (선언한 블록이 시작하는 자리, 타입) — 안쪽 블록의 것이 바깥 것을 가린다
            let mut seen: Option<(usize, (&str, usize))> = None;
            for v in self.vars[from..].iter().take_while(|v| v.name.0 < unit.range.1).filter(|v| &src[v.name.0..v.name.1] == name) {
                let fun = unit.kind == Kind::Function;
                if !fun && self.in_function(v) {
                    continue;
                }
                let block = if fun { self.block(unit, v.name.0) } else { None };
                if block.is_some_and(|b| at < b.0 || b.1 <= at) {
                    continue;
                }
                let new = (block.map_or(0, |b| b.0), (v.ty.map_or("", |t| &src[t.0..t.1]), v.many));
                match seen {
                    Some(old) if old.0 > new.0 => {}
                    Some(old) if old.0 == new.0 && old.1 != new.1 => return None,
                    _ => seen = Some(new),
                }
            }
            if let Some((_, ty)) = seen {
                return Some(ty);
            }
        }
        None
    }

    /// `q.sort() with (item.f())` · `q.find(x) with (x.f())` — name 이 자리 at 을 둘러싼 with 의 되풀이 이름인가
    fn iterates(b: &[u8], name: &str, at: usize) -> bool {
        let (mut i, mut depth) = (at, 0);
        // with 의 식은 짧다 — 글이 길어도 부름마다 처음까지 훑지 않게
        let far = at.saturating_sub(4096);
        while i > far {
            i -= 1;
            match b[i] {
                b')' => depth += 1,
                b'(' if depth > 0 => depth -= 1,
                b'(' => {
                    let e = back(b, i);
                    let s = begin(b, e);
                    if &b[s..e] == b"with" {
                        let end = back(b, s);
                        let told = if b[..end].ends_with(b")") { opening(b, end).map_or(&b""[..], |o| b[o + 1..end - 1].trim_ascii()) } else { b"" };
                        return name.as_bytes() == if told.is_empty() { b"item" } else { told };
                    }
                }
                b';' => return false,
                _ => {}
            }
        }
        false
    }

    /// `a.b[0].f(…)` 의 부른 이름 자리 at → 받는 쪽이 무엇의 값인가. 첫 이름의 타입에 뒤 필드를 이어 `C.b[]` 로 적는다(`[]` = 한 겹에서 하나를 골라 냈다).
    /// 첫 이름의 선언이 이 파일에 없으면(물려받은 필드) `^a` 로 시작한다. 빈 글 = 클래스 값이 아니다(배열 · 글 · 수), None = 이름만으로 이어지지 않는다
    pub fn receiver(&self, src: &str, at: usize) -> Option<String> {
        let b = src.as_bytes();
        let mut e = back(b, at);
        let mut parts: Vec<(&str, usize)> = Vec::new();
        while e > 0 && b[e - 1] == b'.' {
            e = back(b, e - 1);
            let mut picked = 0;
            while e > 0 && b[e - 1] == b']' {
                e = back(b, opening(b, e)?);
                picked += 1;
            }
            let s = begin(b, e);
            if s == e || b[s].is_ascii_digit() {
                return None;
            }
            parts.push((&src[s..e], picked));
            e = back(b, s);
        }
        if b[..e].ends_with(b"::") {
            return None;
        }
        let own = parts.last().is_some_and(|p| matches!(p.0, "this" | "super"));
        if own {
            parts.pop();
        }
        let (first, picked) = parts.pop()?;
        let mut out = match self.type_of(src, first, at).filter(|_| !own) {
            Some((ty, many)) if many == picked => ty.to_string(),
            Some(_) => String::new(),
            None => format!("^{first}{}", "[]".repeat(picked)),
        };
        if !own && Self::iterates(b, first, at) {
            out.clear();
        }
        if out.is_empty() {
            return parts.is_empty().then_some(out);
        }
        for (name, picked) in parts.into_iter().rev() {
            out.push('.');
            out.push_str(name);
            out.push_str(&"[]".repeat(picked));
        }
        Some(out)
    }

    /// 클래스의 필드 — (클래스 이름, 필드 이름, 타입 글). 배열이면 타입 뒤에 겹마다 `[]`, 클래스 값이 아니면 빈 글
    pub fn fields(&self, src: &str) -> Vec<(String, String, String)> {
        if !self.units.iter().any(|u| u.kind == Kind::Class) {
            return Vec::new();
        }
        let text = |r: (usize, usize)| src[r.0..r.1].to_string();
        let held = self.vars.iter().filter(|v| !self.in_function(v)).filter_map(|v| {
            let class = self.around(src.as_bytes(), v.name.0)[1]?;
            let ty = v.ty.map_or(String::new(), text);
            Some((text(class.name), text(v.name), ty + &"[]".repeat(v.many)))
        });
        held.collect()
    }

    /// 질의가 부름으로 본 이름 자리 at 이 정말 부름 꼴인가 — 정의 이름과 `define 이름이 아니고, 뒤가 `( … )` 이거나 모듈 넣기(`T #(…) u (…)` · `T u [3:0] (…)`) · 만들기(`T u = new`)다.
    /// 문법이 깨진 자리에서는 변수 선언(`C obj;`)과 타입 이름(`C#(T)::f` 의 C)까지 부름으로 읽힌다
    pub fn is_call(&self, src: &str, at: usize, new: bool) -> bool {
        let b = src.as_bytes();
        // 매크로 쓰기(`FOO)는 질의가 가린다
        if at > 0 && b[at - 1] == b'`' {
            return true;
        }
        if self.units.binary_search_by_key(&at, |u| u.name.0).is_ok() || self.defines.binary_search_by_key(&at, |d| d.1 .0).is_ok() {
            return false;
        }
        let mut lex = Lex { b, at, defines: Vec::new() };
        // 이름(`p::f` 도 한 이름이다)
        while let Some((Tok::Word, ..)) = lex.next() {
            let here = skip(b, lex.at);
            if !b[here..].starts_with(b"::") {
                break;
            }
            lex.at = here + 2;
        }
        let with = new && lex.params().is_some();
        let Some((t, s, _)) = lex.next() else { return false };
        // `T u = new` 는 T 를 만든다. 문법은 이것을 모듈 넣기로도 부름으로도 읽는다
        let from = lex.at;
        if t == Tok::Word && matches!(lex.next(), Some((Tok::Sign(b'='), ..))) && matches!(lex.next(), Some((Tok::Word, s, e)) if &b[s..e] == b"new") {
            return true;
        }
        lex.at = from;
        match t {
            Tok::Sign(b'(') => true,
            _ if !new => false,
            // 넣은 것의 이름(과 묶음 크기) 뒤에 `(`
            Tok::Word | Tok::Tick => loop {
                match lex.next() {
                    Some((Tok::Sign(b'('), ..)) => break true,
                    Some((Tok::Sign(b'['), s, _)) => lex.at = past(b, s),
                    Some((Tok::Word, ..)) if t == Tok::Tick => {}
                    _ => break false,
                }
            },
            Tok::Sign(b'[') if !with => {
                lex.at = past(b, s);
                matches!(lex.next(), Some((Tok::Sign(b'('), ..)))
            }
            _ => false,
        }
    }
}

/// 부른 이름 앞에 붙은 것
#[derive(Debug, PartialEq)]
pub enum Before {
    Nothing,
    /// `C::f` · `C#(T)::f` 의 C
    Type(String),
    /// `a.f` 의 a(이름 하나가 아니면 "?")
    Value(String),
}

/// 이름 자리 at 앞의 한정어를 글에서 거꾸로 읽는다 — 문법이 깨진 자리에서는 이것이 떨어져 나가 `C#(T)::set(…)` 이 받는 쪽 없는 set(…) 이 된다
pub fn before(src: &str, at: usize) -> Before {
    let b = src.as_bytes();
    let i = back(b, at);
    if b[..i].ends_with(b"::") {
        let mut e = back(b, i - 2);
        if e > 0 && b[e - 1] == b')' {
            e = opening(b, e).map_or(0, |o| back(b, o));
            e = if e > 0 && b[e - 1] == b'#' { back(b, e - 1) } else { 0 };
        }
        let s = begin(b, e);
        return Before::Type(if s < e { src[s..e].to_string() } else { "?".into() });
    }
    // `.f(x)` 만 있으면 이름으로 잇는 포트다
    let e = if i > 0 && b[i - 1] == b'.' { back(b, i - 1) } else { 0 };
    if e == 0 || !(word(b[e - 1]) || matches!(b[e - 1], b')' | b']')) {
        return Before::Nothing;
    }
    let s = begin(b, e);
    let alone = s < e && !matches!(b[..back(b, s)].last(), Some(b'.' | b':'));
    Before::Value(if alone { src[s..e].to_string() } else { "?".into() })
}

/// 앞쪽 빈칸을 지난 자리
fn back(b: &[u8], mut i: usize) -> usize {
    while i > 0 && b[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    i
}

/// e 에서 끝나는 이름의 첫 자리
fn begin(b: &[u8], e: usize) -> usize {
    e - b[..e].iter().rev().take_while(|c| word(**c)).count()
}

/// e 바로 앞의 닫는 괄호와 짝인 여는 괄호 자리
fn opening(b: &[u8], e: usize) -> Option<usize> {
    let mut depth = 0usize;
    for i in (0..e).rev() {
        match b[i] {
            b')' | b']' => depth += 1,
            b'(' | b'[' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            b';' => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(src: &str) -> Vec<String> {
        shape(src)
            .units
            .iter()
            .map(|u| {
                let line = |at: usize| src[..at].matches('\n').count() + 1;
                let owner = u.owner.map_or(String::new(), |o| format!("{}::", &src[o.0..o.1]));
                let base = if u.bases.is_empty() { String::new() } else { format!(" < {}", u.bases.join("|")) };
                format!("{:?} {owner}{}{base} {}-{}", u.kind, &src[u.name.0..u.name.1], line(u.range.0), line(u.range.1))
            })
            .collect()
    }

    #[test]
    fn units_nest_by_their_closing_words() {
        let src = "typedef class fwd;\n\
                   virtual class pool #(type T = int, type BASE = root #(T)) extends BASE;\n\
                   \x20 extern static function pkg::kind_e get(int id = 3);\n\
                   \x20 function new(string name = \"function\"); super.new(name); endfunction\n\
                   \x20 virtual interface bus_if vif;\n\
                   \x20 static function void put(ref T item [$]);\n\
                   \x20 endfunction : put\n\
                   \x20 covergroup cg with function sample(int x); endgroup\n\
                   endclass : pool\n\
                   function pkg::kind_e pool::get(int id = 3);\n\
                   endfunction\n\
                   module top #(parameter W = 3) (input a);\n\
                   \x20 task run; endtask\n\
                   endmodule\n";
        assert_eq!(list(src), ["Class pool < root|BASE 2-9", "Proto get 3-3", "Function new 4-4", "Function put 6-7", "Function pool::get 10-11", "Class top 12-14", "Function run 13-13"]);
    }

    #[test]
    fn variables_belong_to_the_nearest_function_or_class() {
        let src = "class a extends b;\n\
                   \x20 rand item it; item list[$], one; pool #(item) p;\n\
                   \x20 `helper(a)\n\
                   \x20 local cfg c;\n\
                   \x20 function void f(int it, input box c = null, d, ref item q[$]);\n\
                   \x20   kind k = new(1), m; HERE\n\
                   \x20 endfunction\n\
                   \x20 task g; string s; return p; THERE endtask\n\
                   endclass\n";
        let sh = shape(src);
        let ty = |name: &str, at: &str| sh.type_of(src, name, src.find(at).unwrap());
        assert_eq!(["it", "c", "d", "q", "k", "m", "one", "list"].map(|n| ty(n, "HERE")), [("", 0), ("box", 0), ("box", 0), ("item", 1), ("kind", 0), ("kind", 0), ("item", 0), ("item", 1)].map(Some));
        assert_eq!(["it", "c", "p", "s"].map(|n| ty(n, "THERE")), [("item", 0), ("cfg", 0), ("pool", 0), ("", 0)].map(Some));
        assert_eq!([ty("q", "THERE"), ty("k", "THERE")], [None, None]);
        let fields: Vec<String> = sh.fields(src).into_iter().map(|(o, n, t)| format!("{o}.{n}: {t}")).collect();
        assert_eq!(fields, ["a.it: item", "a.list: item[]", "a.one: item", "a.p: pool", "a.c: cfg"]);
    }

    #[test]
    fn receivers_are_read_back_from_the_text() {
        let src = "class a; item list[$]; item one; int n;\n\
                   function void f(); one.x1(); list[i + g(2)].x2(); list.x3(); far.x4(); far.b[0].c.x5(); one.b.x6(); this.one.x7(); n.x8(); g(1).x9(); C::one.x0(); endfunction\n\
                   endclass\n";
        let sh = shape(src);
        let all = ["x1", "x2", "x3", "x4", "x5", "x6", "x7", "x8", "x9", "x0"].map(|n| sh.receiver(src, src.find(&format!("{n}(")).unwrap()));
        assert_eq!(all, [Some("item"), Some("item"), Some(""), Some("^far"), Some("^far.b[].c"), Some("item.b"), Some("^one"), Some(""), None, None].map(|x| x.map(String::from)));
    }

    #[test]
    fn a_receiver_counts_its_dimensions_and_scopes() {
        let src = "class a;\n\
                   \x20 pkt lanes[4][$]; pkt q[$];\n\
                   \x20 task run(pkt k);\n\
                   \x20   lanes[0].one(); lanes[0][1].two(); q[0].three();\n\
                   \x20   q.sort() with (item.four()); q.find(x) with (x.five()); q.sort() with (k.six());\n\
                   \x20   begin hdr k; k.seven(); end\n\
                   \x20   k.eight();\n\
                   \x20   fork begin int k; k.nine(); end join\n\
                   \x20 endtask\n\
                   endclass\n";
        let sh = shape(src);
        let of = |f: &str| sh.receiver(src, src.find(&format!(".{f}(")).unwrap() + 1).unwrap();
        assert_eq!(["one", "two", "three", "four", "five", "six", "seven", "eight", "nine"].map(of), ["", "pkt", "pkt", "", "", "pkt", "hdr", "pkt", ""]);
    }

    #[test]
    fn dotted_calls_are_read_from_the_text() {
        let src = "`define M(x) x.in_macro(1)\n\
                   fifo u (.clk(c), .d(a.in_port(2)));\n\
                   function void f(); it.go(1); // it.gone(2)\n\
                   \x20 q[i].put (it); super.run(); $display(\"it.text(3)\"); a.b.deep(1.5); x = a.field; f(1).next(); endfunction\n\
                   \x20 task s.Read(input a); endtask\n\
                   a = b.c\n`ifdef M\n.in_arm(1)\n";
        let names: Vec<&str> = dotted(src).into_iter().map(|(s, e)| &src[s..e]).collect();
        assert_eq!(names, ["in_port", "go", "put", "run", "deep", "next"]);
    }

    #[test]
    fn qualifiers_are_read_back_from_the_text() {
        let src = "pool#(item, 3)::get(1); super.run(2); a.b[0].go(3); x = this.y.size(4); base::type_id::make(5); .port(6), f(7)";
        let all = ["get", "run", "go", "size", "make", "port", "f"].map(|n| before(src, src.find(&format!("{n}(")).unwrap()));
        let (t, v) = (|s: &str| Before::Type(s.into()), |s: &str| Before::Value(s.into()));
        assert_eq!(all, [t("pool"), v("super"), v("?"), v("?"), t("type_id"), Before::Nothing, Before::Nothing]);
    }

    #[test]
    fn preprocessor_arms_start_from_the_same_place() {
        let src = "class a;\n\
                   `ifdef X\n\
                   function void f(int p);\n\
                   `else\n\
                   function void f(int p, int q);\n\
                   `endif\n\
                   endfunction\n\
                   function void g(); endfunction\n\
                   endclass\n\
                   `define MAKE(T) \\\n\
                   class T; \\\n\
                   endclass\n\
                   class b; endclass\n";
        assert_eq!(list(src), ["Class a 1-9", "Function f 3-4", "Function f 5-7", "Function g 8-8", "Class b 13-13"]);
    }

    #[test]
    fn placed_modules_and_made_objects_are_calls() {
        let src = "fifo #(8) q (clk); fifo q [1:0] (clk); item one = new; item two = other; item three;";
        let shape = shape(src);
        let call = |new: bool| -> Vec<bool> { src.match_indices("fifo").chain(src.match_indices("item")).map(|(at, _)| shape.is_call(src, at, new)).collect() };
        assert_eq!(call(true), [true, true, true, false, false]);
        assert_eq!(call(false), [false, false, true, false, false]);
    }

    #[test]
    fn macros_make_functions() {
        let src = "`define MAKE(T) \\\n\
                   static function T#(int) get_it (int a); \\\n\
                   endfunction \\\n\
                   task do_``T(); endtask \\\n\
                   virtual task run; endtask\n\
                   function void out(); endfunction\n";
        let made: Vec<String> = shape(src).made(src).into_iter().map(|(m, f)| format!("{}.{}", &src[m.0..m.1], &src[f.0..f.1])).collect();
        assert_eq!(made, ["MAKE.get_it", "MAKE.run"]);
    }

    #[test]
    fn old_verilog_uses_the_words_as_names() {
        let src = "module m(input program, output interface);\n\
                   wire package;\n\
                   assign package = program;\n\
                   endmodule\n\
                   module n; endmodule\n";
        assert_eq!(list(src), ["Class m 1-4", "Class n 5-5"]);
    }
}
