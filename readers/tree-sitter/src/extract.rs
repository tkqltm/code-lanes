//! 파일 하나 → 정의 · 부름 · 가져오기(Facts). 언어마다 tags.scm 의 이름표만 보고, 담는 곳(container)은 노드 자리로 정한다.

use crate::matcher;
use crate::spec::{Engine, Kind, Role, Spec};
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

mod chain;
mod lisp;
pub(crate) mod ml;
mod nim;
mod perl;
mod sv;
mod typed;
mod values;
pub(crate) use typed::EXTENDS;

use tree_sitter::{Node, ParseOptions, ParseState, Parser, QueryCursor, QueryCursorOptions, QueryCursorState, StreamingIterator, Tree};

#[derive(Clone, Debug)]
pub struct Def {
    pub name: String,
    pub kind: Kind,
    /// 이름이 있는 줄
    pub line: u32,
    /// 정의 노드(@def)의 마지막 줄 — line 보다 작지 않다. 몸통 없는 선언만 잡는 곳(proto · Haskell class 서명 · Dart `declaration`)은 선언의 끝이다
    pub end: u32,
    /// 담는 곳 조각을 "." 로 이은 것(파일 이름공간은 빼고)
    pub container: String,
    /// 부모 클래스 · 섞어 넣은 모듈의 끝 이름
    pub bases: Vec<String>,
    /// 클래스 · 타입 안이 아니고 한정어 없이 함수로 정의됐다 — 받는 쪽 없는 부름이 닿을 수 있다(모듈 · 이름공간 안은 된다).
    /// 질의가 메서드로 잡은 것(객체 글 안 메서드 · Go 받는 쪽 메서드)은 아니다.
    pub top: bool,
    /// 매개변수 수(적어도, 많아야 — 남는 인자를 다 받으면 u16::MAX). @args · @arg · @arity 를 안 달면 None.
    /// 적어도 = LEAST_UNKNOWN 이면 뺄 수 있는 것이 있는지 모른다
    pub arity: Option<(u16, u16)>,
    /// 정의 노드가 문법이 못 읽은 자리(ERROR 노드) 바로 밑에 있다 — dump 에 '못읽음' 으로 찍는다(문법 · 질의 고칠 때). 등급은 바꾸지 않는다
    pub broken: bool,
    /// member_path 언어에서 들여쓰기로 센, 이 정의를 담은 (모듈 · record · data 이름, data 인가) — 바깥부터. 다른 언어는 비어 있다
    pub layout: Vec<(String, bool)>,
    /// member_path 언어에서 이 정의의 머리 줄이 `data` 다
    pub data: bool,
    /// 다른 것의 다른 이름을 적는 선언이다(`@renaming` — Ada `procedure P (…) renames Q;`). 몸이 아니라 Q 의 것이다.
    /// 담는 글은 Q 가 점 없는 이름 하나일 때 그 이름(`@renamed`), 아니면 빈 글
    pub renaming: Option<String>,
    /// 반환형으로 소스에 적힌 첫 타입 이름(`@ret` — `Foo` · `Foo<T>` 의 Foo). 이름 하나가 아니거나(배열 · 원시 · 한정 이름 · 못 읽은 꼴)
    /// 타입 매개변수 이름이면 None — 이름만 적고 어느 타입인지는 정의 파일 안에서 resolve 가 푼다(lang.json return_type)
    pub ret: Option<String>,
    /// 부모 클래스 · 섞어 넣은 모듈을 적은 그대로(한정 `A::B` 는 `A.B`) — `bases` 는 끝 이름뿐이라 같은 끝 이름의 둘을 못 가른다(Ruby single_scope 가 쓴다)
    pub bases_full: Vec<String>,
    /// 클래스 · 모듈 자신의 메서드다(`@single` — Ruby `def self.m` · `class << self` 안 def). 같은 이름의 인스턴스 메서드와 다른 것이다
    pub single: bool,
    /// 같은 이름이어도 `new Foo` 가 닿는 평범한 클래스와 다른 짝이다(`@twin` — C# 타입 매개변수가 붙은 `class Foo<T>`, Scala `object Foo`).
    /// Conf.new_scoped_unique 가 부름 쪽 표시(Call.twin)와 같은 정의끼리만 센다
    pub twin: bool,
    /// 찾기(find)가 나열할 정의다(`@listed`) — const · module · type 종류에서 `defs --ends` 의 여덟째 칸으로 나간다. 부름 풀이에는 쓰지 않는다
    pub listed: bool,
}

#[derive(Clone, Debug)]
pub struct Call {
    pub name: String,
    /// 받는 쪽 · 한정어("." 로 고친 글). 식이 복잡하면 "?"
    pub recv: Option<String>,
    pub line: u32,
    pub new: bool,
    /// 부름을 둘러싼 정의가 든 담는 곳(클래스 · 받는 쪽 타입)의 끝 이름
    pub owner: Option<String>,
    /// 받는 쪽이 @recv 노드(값)에서 왔다 — 이름 자리 한정어(A::f)가 아니다
    pub value: bool,
    /// 받는 쪽이 자기 것의 필드 · 속성(`r.store.f()` 의 r 이 받는 변수) — 가져온 이름 · 클래스 이름으로 보지 않는다
    pub member: bool,
    /// 받는 쪽이 타입 · 꾸러미 이름이라고 질의가 적었다(`@recv.type`) — 변수로 보지 않는다
    pub typed: bool,
    /// 받는 쪽이 인자 없는 부름의 결과다(`f().g()` · `x.F().g()` — 받는 쪽 글 끝의 `()` 를 떼어 `f` · `x.F` 로 적었다)
    pub called: bool,
    /// 받는 쪽 첫 조각이 이 부름을 둘러싼 함수 · 메서드 안의 값 이름(`@value`)이거나 이 파일 맨 위 값 이름이다 — 변수이지 타입 이름이 아니다.
    /// self 를 뗀 필드(member)면 거짓
    pub local: bool,
    /// 인자 수(@args · @arg · @arity). 모르면 None
    pub arity: Option<u16>,
    /// 문법이 못 읽은 자리에서 나온 부름: 이름 · 받는 쪽 노드가 ERROR 바로 밑(두 대 안)이거나 그 안에 ERROR · MISSING 이 있다.
    /// 인자 자리만 못 읽은 것(D `q{…}` · Scheme `#u32(…)`)은 아니다. dump 에 '못읽음' 으로 찍는다 — 등급은 바꾸지 않는다(resolve.rs 머리 주석)
    pub broken: bool,
    /// 부름을 둘러싼 가장 안쪽 부를 수 있는 정의(함수 · 메서드 · 매크로)의 자리 — 같은 Part.defs. 어느 정의 안에도 없으면 None
    pub caller: Option<u32>,
    /// 부름 꼴로 읽혔지만 부름이 아니다: 이름 노드가 정의의 이름 노드다(머리 `def f(x)` · `function f(x)`),
    /// 또는 질의가 `@nocall` 로 적은 노드 안이다. sites 는 보지 않는다 — 같은 파일 부름(local.rs)만 뺀다
    pub not_a_call: bool,
    /// 읽는 자리에서 곧바로 값이 정해지는 자리의 변수 쓰기다(질의의 `@eager`) — include_order 언어에서 앞서 넣지 않은 파일의 정의에는 확정으로 잇지 않는다
    pub eager: bool,
    /// 부르는 자리가 아닐 수 있는 자리의 부름 꼴이다(질의의 `@unsure`) — 줄은 내되 확정하지 않는다
    pub unsure: bool,
    /// 만들기의 타입에 타입 인자가 붙었다(`@twin` — C# `new Foo<T>()`)
    pub twin: bool,
    /// 받는 쪽이 부름 식이고 그 부름도 이 몫의 부름으로 읽혔다 — 그 부름의 자리(Part.calls). 인자가 있든 없든(`f(x).g()`) 구조로 안다
    pub recv_call: Option<u32>,
    /// 받는 쪽이 이름 하나인 변수이고 그 이름을 정한 자리가 모두 같은 타입의 만든 값 대입이다(`x = Foo()` · `const x = new Foo()`, `@made` · `@bound`) —
    /// 그 타입 이름(`Foo` · `m.Foo`). 부름을 둘러싼 가장 안쪽 함수가 그 이름을 정했으면 그 함수에서 정한 자리만, 아니면 바깥 함수로 한 겹씩 올라 처음 정한 곳에서 본다
    /// Ruby(single_scope): 받는 쪽 없는 부름이 `Foo.new(Base) do … end` · `Class.new(Base) { … }` 블록에 곧바로 들었으면(그 사이에 self 를 바꿀 블록 · def 가 없다) 이 칸에 `둘러싼 이름공간|Foo|Base`(인자가 없으면 Base 는 빈 글)를 담는다 —
    /// 받는 쪽 있는 부름의 `둘러싼 이름공간|타입`과 한 칸을 나눠 쓴다(둘은 겹치지 않는다. 칸을 늘리면 모든 부름이 그만큼 메모리를 쓴다). 블록이 단일 메서드를 늘릴 수 있는 글(`extend` · `include` · `register` · `def self.` · `class <<` · `singleton` · `*_eval`)을 품으면 비운다
    pub made: Option<String>,
    /// 클래스 · 모듈 몸의 문장 그 자체다(`@body` — 블록 · 인자 · 메서드 몸 안이 아니다). 받는 쪽 없으면 self 가 그 클래스 · 모듈이다
    pub body: bool,
    /// 클래스 몸에 곧바로 든 인스턴스 메서드(`def m`) 몸 안의 부름이다 — 그 사이에 self 를 바꿀 수 있는 블록이 없다(Conf.single_scope, Ruby `inst-scope`)
    pub inst: bool,
    /// bare_local(C++): 받는 쪽이 이름 하나인 변수이고, 이 파일에서 그 이름을 정한 모든 자리(매개변수 · auto · 람다 매개변수 · 필드 · 지역 변수 — `@value`)가
    /// 타입을 적은 선언(`@var`)이며(수가 같다), 부름을 둘러싼 함수 안(또는 파일 맨 위)에서도 정했다 — 같은 이름에 다른 타입 · 타입 모르는 정함이 섞일 수 없다.
    /// 변수 표가 파일 단위라 틀릴 수 있던 typed-var 가운데 이 경우만 typed-var-strict 로 낸다
    pub typed_only: bool,
}

#[derive(Clone, Debug)]
pub struct Import {
    pub line: u32,
    pub path: Option<String>,
    pub module: Option<String>,
    pub alias: Option<String>,
    pub items: Vec<String>,
    /// 바꿔 묶은 고른 이름(쓴 이름, 진짜 이름) — `from m import a as b` 의 (b, a). `@item.name` 으로 잡는다
    pub renamed: Vec<(String, String)>,
    /// 다시 내보내기(@export — Dart export)
    pub export: bool,
    /// path 가 앞을 모르는 글의 뒤 조각이다(@tail — 셸 `"${DIR}x"` 의 x). 읽지 않는 파일에는 잇지 않는다
    pub tail: bool,
    /// 모듈을 돌릴 때 실행되지 않는 자리의 가져오기인가, 그렇다면 어느 갈래인가(lang.json module.lazy_in · lazy_if —
    /// Python 함수 몸 안 · `if TYPE_CHECKING:` 안). Repo::loads(실행되는 것만 센다)와 Repo::item_tiers(갈래마다 세는 벌이 다르다)가 본다
    pub lazy: Lazy,
    /// 실행되는 자리 가운데서도 늘 도는 곳인가(lang.json module.branch_in · except_in). lazy 와 따로다 — 갈래 안 것도
    /// Repo::loads 는 '실행됨' 으로 센다. Repo::item_tiers 가 본다
    pub arm: Arm,
    /// 타입만 가져온다(`@import.use` — TS `import type { T } from './x'`) — 불러오지 않으니 줄은 선(import)이 아니라 쓰임(use)이다. 이름은 다른 가져오기처럼 묶는다
    pub types: bool,
}

/// 가져오기가 어느 갈래에 있는가 — `if` 의 한쪽이나 `except` 손잡이 안 것은 늘 돌지는 않는다
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arm {
    /// 갈래 밖 · try 몸(손잡이가 빈 언어는 늘 이것)
    #[default]
    Always,
    /// branch_in 노드의 갈래 안(Python 보통 `if` · `elif` · `else` · `case`)
    Branch,
    /// except_in 노드 안(Python `except` 손잡이) — 대신하는 길
    Except,
}

/// 가져오기가 모듈을 돌릴 때 실행되는 자리에 있는가 — 실행되지 않는 두 갈래는 뜻이 달라 따로 적는다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lazy {
    /// 모듈을 돌릴 때 실행된다(손잡이가 빈 언어는 늘 이것)
    #[default]
    No,
    /// lazy_if 조건의 참 쪽 안(Python `if TYPE_CHECKING:`) — 실행 때는 돌지 않지만 타입 검사기는 읽는다
    Cond,
    /// lazy_in 노드 안(Python 함수 · lambda 몸) — 그 몸을 부를 때만 돌고, 돌아도 그 몸의 이름만 묶는다.
    /// Cond 안의 함수 몸 · 함수 몸 안의 Cond 는 둘 다 이것이다
    Body,
}

impl Part {
    /// 가져온 이름에 sigil 을 붙여 쓴 부름(Svelte `$t('x')` · `$form.reset()`)을 그 이름으로 — page_sigil
    fn unsigil(&mut self, sigil: &str, runes: &[String]) {
        if sigil.is_empty() {
            return;
        }
        let own: std::collections::HashSet<&str> = self.imports.iter().flat_map(|i| i.items.iter().chain(&i.alias)).map(String::as_str).collect();
        let bare = |n: &str| {
            let (head, tail) = n.split_at(n.find('.').unwrap_or(n.len()));
            let name = head.strip_prefix(sigil).filter(|_| !runes.iter().any(|r| r == head))?;
            own.contains(name).then(|| format!("{name}{tail}"))
        };
        for c in &mut self.calls {
            let word = c.recv.as_mut().unwrap_or(&mut c.name);
            if let Some(n) = bare(word) {
                *word = n;
            }
        }
    }
}

impl Import {
    /// 고른 이름(이 파일에서 쓰는 이름)의 진짜 이름 — 바꿔 묶지 않았으면 그대로
    pub fn real_name<'s>(&'s self, item: &'s str) -> &'s str {
        self.renamed.iter().find(|(l, r)| l == item && r != DEFAULT).map_or(item, |(_, r)| r.as_str())
    }

    /// es_exports: 그 이름으로 받은 것이 저쪽 모듈에서 무엇인가 — 고른 이름의 진짜 이름 · `*`(모듈 전체) · `default`(이름 하나로만 받은 것)
    pub fn asked<'s>(&'s self, name: &'s str) -> &'s str {
        match self.renamed.iter().find(|(l, _)| l == name) {
            Some((_, r)) if r == DEFAULT => "default",
            Some((_, r)) => r,
            None if self.items.iter().any(|i| i == name) => name,
            None => "default",
        }
    }
}

/// 한 언어로 읽은 몫 — 파일 하나에 여럿일 수 있다(HTML 안 script 는 JS 몫).
#[derive(Clone, Debug, Default)]
pub struct Part {
    pub lang: usize,
    pub defs: Vec<Def>,
    pub calls: Vec<Call>,
    pub imports: Vec<Import>,
    pub package: Option<String>,
    /// package 를 문법이 못 읽어 글자로 읽었다(C# `#if` 가 갈라 놓은 파일)
    pub package_text: bool,
    /// 별칭 없이 이 파일을 가져온 쪽이 쓰는 이름(`@bind`, Go package 절) — 꾸러미 열쇠에는 쓰지 않는다
    pub bind: Option<String>,
    /// 변수 이름 → 타입 끝 이름(한 파일 안에서 다르게 쓰인 이름은 빠짐)
    pub vars: Vec<(String, String)>,
    /// 필드 타입(Conf.field_types) — (둘러싼 클래스 끝 이름, 필드 이름, 타입 글). 그 클래스 안에서 그 필드에 쓰는 자리가 모두 같은 한 타입을 적었을 때만 있다
    pub fields: Vec<(String, String, String)>,
    /// 파일 전체를 덮는 클래스(GDScript class_name) 이름 — Conf.file_class
    pub file_class: Option<String>,
    /// 모듈을 돌릴 때 모듈의 이름에 대입하는 곳(@rebind) — (이름, 줄, 갈래 안인가). 함수 · 클래스 몸 · `except` 안 것은 빼고 담는다
    pub rebinds: Vec<(String, u32, bool)>,
    /// 덮어쓰기 언어(Conf.last_def_wins)에서 같은 이름 정의 가운데 그 부름에 닿을 수 있는 것만 — (부름 자리, 정의 자리들). 부름 자리 차례
    pub narrowed: Vec<(u32, Vec<u32>)>,
    /// 찾기에만 나열하는 정의(`@def.type @listed` — TypeScript `type` 별칭 · `enum`). `defs` 와 따로 두어 부름 풀이 · 같은 파일 선 · 찾기 표가 못 본다 —
    /// 별칭은 만들 수 있는 값이 아니라서(`new NS.X()` 가 별칭 줄로 가면 틀린 줄이다) 풀이에 넣지 않는다. 정의 표(`defs`)에만 나간다
    pub listed_defs: Vec<Def>,
}

/// Part.fields 에서 다시 내보내는 칸(@forward)의 담는 곳 자리에 적는 표시 — 클래스 이름으로 나올 수 없는 글
pub(crate) const FORWARD: &str = "=";
/// Part.fields 에서 전역 이름(Conf.qual_proof)의 담는 곳 자리에 적는 표시 — (GLOBAL, 이름, 빈 글). 찾기 표에는 모듈 이름 `GLOBAL + 이름` 으로 든다
pub(crate) const GLOBAL: &str = "=global ";
/// Part.fields 에서 모듈 맨 위의 이름 없는 require(`window.utils = require('./utils')` · `{ Foo: require('./foo') }`)의 표시 — (REQUIRE, 경로, 빈 글).
/// 가져오기 줄로는 내지 않고, 이름이 어디서 왔는지 따라갈 때만 본다(Conf.qual_proof)
pub(crate) const REQUIRE: &str = "=require";
/// Part.fields 맨 앞에 적는, 모듈이 내보내는 이름(esm.rs)의 표시 — (SHOWN, 밖 이름, 안 이름). 안 이름은 `f#1`(이 몫에서 그 이름의 둘째 정의) · `f`(가져온 이름) ·
/// `<f`(다른 모듈에서 받아 그대로 내보낸 이름) · 빈 글(함수도 클래스도 아닌 값). 밖 이름이 빈 글이면 이 파일이 ES 모듈이라는 표시다
pub(crate) const SHOWN: &str = "=shown";
/// SHOWN 의 밖 이름 자리 — `export default memo(Foo)` 가 넘긴 이름들
pub(crate) const WRAPPED: &str = "default?";
/// 바꿔 묶은 이름의 진짜 이름이 `default` 일 때(es_exports) Import.renamed 에 적는 글 — 정의 이름이 아니라서 real_name 은 쓴 이름을 준다
const DEFAULT: &str = "=default";
/// Def.bases_full 에 얹은 "밖에서 못 쓴다" 표시 — Java private 타입 · Nim 의 `*` 없는 정의
pub(crate) const PRIVATE: &str = "private:";

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub parts: Vec<Part>,
    /// 문법이 못 읽은 자리(ERROR · MISSING 노드) 수
    pub errors: usize,
    /// 꾸러미 이름을 적은 파일(lang.json path.pkg_manifest — Dart pubspec.yaml)이면 그 꾸러미 이름
    pub manifest: Option<String>,
    /// GWT 모듈 파일(`*.gwt.xml`)이면 super-source 의 보이는 범위에 드는 것(gwt.rs)
    pub gwt: Option<Box<crate::gwt::Module>>,
    /// tsconfig · jsconfig 이면 가져오기 별칭에 드는 것(alias.rs)
    pub alias: Option<Box<crate::alias::Config>>,
    /// 맡을 파일인데 읽지 않고 건너뛰었다(그러면 parts 는 비어 있다)
    pub skipped: Option<Skip>,
    /// 있다는 것만 아는 파일(--paths) — 읽지 않았고, 경로를 그대로 적은 가져오기의 대상만 된다(꼬리 · 폴더 찾기에는 넣지 않는다)
    pub path_only: bool,
    /// path_only 가운데 지도에 원만 있는 읽지 않는 파일(--paths 의 `/` 줄) — 글 그대로의 경로로만 닿는다(PathRule::unread)
    pub unread: bool,
}

/// 파일을 건너뛴 까닭
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// limits::MAX_BYTES 보다 크다
    TooBig { bytes: u64 },
    /// 파일 하나에 둔 시간 윗선(ms)을 넘겼다
    TimedOut { ms: u64 },
}

/// 줄 머리가 `이름 :=` · `이름 ::=`(앞에 export · override · private 가 올 수 있다)인 줄의 이름 → 그 줄이 시작하는 글 자리(처음 것).
/// 문법 노드를 보지 않고 글로 본다 — make 가 레시피 줄로 읽혀 대입 정의로 안 잡히는 탭 줄(`ifeq` 안 `\tCFLAGS := …`)도 `:=` 로 정한 것이다.
/// `@eager` 에 이름을 단 패턴(`X += …`)이 그 이름을 앞서 `:=` 로 정했는지 보는 데 쓴다(`=` · `?=` · `!=` 로 정한 변수는 나중에 펼친다).
fn first_simple_assignments(src: &str) -> std::collections::HashMap<&str, usize> {
    let mut out: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut at = 0;
    for line in src.split_inclusive('\n') {
        let mut rest = line.trim_start();
        while let Some(w) = ["export", "override", "private"].into_iter().find(|w| rest.strip_prefix(*w).is_some_and(|r| r.starts_with([' ', '\t']))) {
            rest = rest[w.len()..].trim_start();
        }
        let name_len = rest.find(|c: char| c.is_whitespace() || c == ':' || c == '=').unwrap_or(0);
        let (name, after) = rest.split_at(name_len);
        if name_len > 0 && (after.trim_start().starts_with(":=") || after.trim_start().starts_with("::=")) {
            out.entry(name).or_insert(at);
        }
        at += line.len();
    }
    out
}

/// rel 이 어느 언어의 path.pkg_manifest 이면 맨 앞(들여쓰지 않은) `name:` 줄의 값
pub fn manifest_name(specs: &[Spec], rel: &str, src: &str) -> Option<String> {
    let base = rel.rsplit('/').next().unwrap_or(rel);
    if !specs.iter().any(|s| !s.conf.path.pkg_manifest.is_empty() && s.conf.path.pkg_manifest == base) {
        return None;
    }
    src.lines().find_map(|l| l.strip_prefix("name:")).map(|v| v.split('#').next().unwrap_or("").trim().trim_matches(['"', '\'']).to_string()).filter(|v| !v.is_empty())
}

/// 시간 윗선 하나. 이 스레드가 실제로 일한 시간(CPU 시간)으로 잰다 — 시계로 재면 기계가 바쁠 때 차례를 기다린 시간까지 세어,
/// 1초면 읽을 파일이 지도에서 빠진다. 일은 않고 멈춰 있기만 할 때(스왑 · 답 없는 디스크)를 위해 시계로도 WAIT 배에서 끊는다.
/// CPU 시간은 스레드마다 따로 흐르므로 만든 스레드에서만 본다(Worker 가 스레드마다 하나다).
#[derive(Clone, Copy)]
pub struct Due {
    limit: Duration,
    from: Instant,
    worked: Duration,
}

/// 시계로는 윗선의 몇 배까지 기다리나
const WAIT: u32 = 10;

/// 이 스레드가 지금까지 쓴 CPU 시간
fn worked() -> Duration {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: t 는 이 함수가 쥔 자리이고, 이 시계는 부른 스레드의 것을 적어 준다
    if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) } != 0 {
        return Duration::ZERO;
    }
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}

impl Due {
    /// 지금부터 limit 만큼 일하면 지나는 윗선
    pub fn after(limit: Duration) -> Self {
        Due { limit, from: Instant::now(), worked: worked() }
    }

    /// 지났는가. 한 스레드가 일한 시간은 흐른 시간보다 길 수 없으니, 흐른 시간이 윗선을 넘기 전에는 CPU 시계(시스템 부름)를 읽지 않는다
    pub fn passed(&self) -> bool {
        let gone = self.from.elapsed();
        gone >= self.limit && (gone >= self.limit.saturating_mul(WAIT) || worked().saturating_sub(self.worked) >= self.limit)
    }
}

/// 스레드마다 하나 — 파서와 질의 커서를 다시 쓴다.
pub struct Worker {
    parser: Parser,
    cursor: QueryCursor,
    /// 이 윗선이 지나면 읽기 · 질의를 끊는다(None = 끊지 않음)
    deadline: Option<Due>,
    /// 파싱 한 번에 둔 시간 윗선(None = 없음). 파일 윗선(deadline)과 따로 — 파서가 입력 길이의 제곱으로 느려지는 파일(닫히지 않은 따옴표 ·
    /// 겹친 부름 · 같은 연산자의 긴 줄)만 걸러 낸다. 질의는 지켜보지 않으므로 파일 윗선을 안 켜도 쓸 수 있다
    parse_limit: Option<Duration>,
    /// set_deadline 뒤로 끊은 적이 있다 — 끊긴 것은 반쪽이라 그 파일에서 뽑은 것을 버려야 한다
    over: bool,
    /// 끊은 것이 파싱 윗선(parse_limit)이었다 — 아니면 파일 윗선
    over_parse: bool,
    /// 다음에 읽을 화면 글이 스크립트에서 빌려 쓰는 이름들(열쇠) — 그 글의 매개변수가 가렸는지 볼 때 가져온 이름으로 친다
    lent: std::collections::HashSet<String>,
    /// 시험 전용 — 끼운 글(depth > 0)을 읽을 때 윗선이 지난 것으로 둔다
    #[cfg(test)]
    pub(crate) expire_embedded: bool,
}

impl Default for Worker {
    fn default() -> Self {
        Worker {
            parser: Parser::new(),
            cursor: QueryCursor::new(),
            deadline: None,
            parse_limit: None,
            over: false,
            over_parse: false,
            lent: Default::default(),
            #[cfg(test)]
            expire_embedded: false,
        }
    }
}

/// 진행 콜백의 답 — 윗선이 지났으면 표시를 세우고 끊는다
fn watch(deadline: Option<Due>, over: &mut bool) -> ControlFlow<()> {
    if deadline.is_some_and(|d| d.passed()) {
        *over = true;
        ControlFlow::Break(())
    } else {
        ControlFlow::Continue(())
    }
}

/// src 를 parser(언어는 이미 맞춰 둔 것)로 읽는다. 파일 윗선(deadline) · 파싱 윗선(limit)이 둘 다 없으면 선택지 없이 읽는다(글 · 속도가 그대로).
/// 끊기면 None — 끊은 쪽이 파싱 윗선이면 (true), 파일 윗선이면 (false)를 돌려준다. 끊긴 파서의 남은 상태는 다음 읽기 앞의 set_language 가 지운다.
/// 콜백은 파서가 일을 어느 만큼 한 뒤에 불려 아주 작은 글은 걸리지 않는다.
pub(crate) fn parse_within(parser: &mut Parser, src: &str, deadline: Option<Due>, limit: Option<Duration>) -> (Option<Tree>, Option<bool>) {
    let own = limit.map(Due::after);
    if deadline.is_none() && own.is_none() {
        return (parser.parse(src, None), None);
    }
    let bytes = src.as_bytes();
    let mut cut = None;
    let mut tick = |_: &ParseState| {
        if own.is_some_and(|d| d.passed()) {
            cut = Some(true);
        } else if deadline.is_some_and(|d| d.passed()) {
            cut = Some(false);
        }
        if cut.is_some() { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
    };
    let tree = parser.parse_with_options(&mut |i, _| bytes.get(i..).unwrap_or_default(), None, Some(ParseOptions::new().progress_callback(&mut tick)));
    (tree, cut)
}

impl Worker {
    /// 다음 읽기부터의 윗선을 두고 넘음 표시를 지운다
    pub fn set_deadline(&mut self, deadline: Option<Due>) {
        self.deadline = deadline;
        self.over = false;
        self.over_parse = false;
    }

    /// 다음 읽기부터 파싱 한 번에 둘 시간 윗선(None = 없음)
    pub fn set_parse_limit(&mut self, limit: Option<Duration>) {
        self.parse_limit = limit;
    }

    /// set_deadline 뒤로 윗선을 넘겨 끊은 적이 있는가. 콜백은 일을 어느 만큼 한 뒤에야 불려 아주 작은 글은 걸리지 않는다
    pub fn timed_out(&self) -> bool {
        self.over
    }

    /// 끊은 것이 파싱 윗선이었는가(timed_out 일 때만 뜻이 있다) — 아니면 파일 윗선
    pub fn cut_by_parse(&self) -> bool {
        self.over_parse
    }

    /// 파일 윗선이 지났는가 — 지났으면 넘음 표시도 세운다. 질의가 끝난 뒤의 몫(정의 · 부름을 담는 곳에 잇기)은 파일 안의 정의 · 부름 수의 제곱으로
    /// 느려질 수 있어(정의 10만 개짜리 ini 가 수 초) 거기서도 자주 아니게 본다. 윗선이 없으면 시계를 읽지 않는다
    fn late(&mut self) -> bool {
        if self.deadline.is_some_and(|d| d.passed()) {
            self.over = true;
            self.over_parse = false;
        }
        self.over
    }

    /// src 를 지금 문법으로 읽는다. 끊기면 None
    fn parse(&mut self, src: &str) -> Option<Tree> {
        let (tree, cut) = parse_within(&mut self.parser, src, self.deadline, self.parse_limit);
        if let Some(by_parse) = cut {
            self.over = true;
            self.over_parse = by_parse;
        }
        tree
    }
}

/// 질의 뒤의 몫에서 윗선을 보는 사이(반복 몇 번마다) — 한 번의 일이 정의 수만큼 걸릴 수 있어 촘촘히, 시계는 이때만 읽는다.
/// 첫 번째가 아니라 32번째부터 본다 — 정의 · 부름이 서른 개도 안 되는 작은 파일은 윗선이 이미 지났어도 안 걸린다(파싱 콜백과 같은 성질)
const LATE_EVERY: usize = 32;

/// 한정어 글을 "." 로 이은 조각으로: 빈칸 · 제네릭 <…> 를 떼고, 나누는 글은 "." 로. 식(괄호 · 따옴표)이면 None.
/// 이름 안의 "." 을 잠시 바꿔 두는 글자(R 처럼 "." 이 이름 글자인 언어) — 줄을 낼 때 "." 로 되돌린다
pub const DOT: char = '\u{2024}';

/// 한정 이름 글을 "." 로 이은 조각으로. ident = 이 언어에서 이름 글자인 기호(Ruby `?!` · Lisp `<>*` · R `.`) — 떼지 않는다.
pub fn normalize_qual(text: &str, seps: &[&str], ident: &str) -> Option<String> {
    // 거의 모든 이름이 이것이다 — 나눌 것도 뗄 것도 없다
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Some(text.to_string());
    }
    let generics = !ident.contains('<');
    let dot_is_name = ident.contains('.') && !seps.contains(&".");
    let mut t = String::with_capacity(text.len());
    let mut depth = 0i32;
    for c in text.chars() {
        match c {
            '<' if generics => depth += 1,
            '>' if generics && depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            c if c.is_whitespace() => {}
            '.' if dot_is_name => t.push(DOT),
            c => t.push(c),
        }
    }
    if t.is_empty() || t.chars().any(|c| matches!(c, '(' | '[' | '"' | '\'' | '{' | '`') && !ident.contains(c)) {
        return None;
    }
    let mut out = t;
    for s in seps {
        if *s != "." {
            out = out.replace(s, ".");
        }
    }
    let lead: Vec<char> = ['@', '$', '&', '*', '!'].into_iter().filter(|c| !ident.contains(*c)).collect();
    let tail: Vec<char> = ['?', '!'].into_iter().filter(|c| !ident.contains(*c)).collect();
    let out: Vec<&str> = out.split('.').map(|x| x.trim_start_matches(&lead[..]).trim_end_matches(&tail[..])).filter(|x| !x.is_empty()).collect();
    (!out.is_empty()).then(|| out.join("."))
}

/// 변수 이름 글에서 앞뒤 빈칸과 변수 앞 글자(PHP `$`)를 뗀다 — 받는 쪽 글(nq)도 그 글자를 떼므로 열쇠가 맞는다
fn bare_var<'a>(t: &'a str, sigil: &str) -> &'a str {
    let t = t.trim();
    if sigil.is_empty() {
        t
    } else {
        t.trim_start_matches(sigil)
    }
}

/// 경로 · 모듈 글에서 따옴표 · <> · 빈칸을 뗀다.
pub fn unquote(text: &str) -> String {
    unquote_but(text, "")
}

/// keep 에 든 글자는 이름의 일부라 떼지 않는 unquote(정의 · 부름 · 가져온 이름 — lang.json keep_ends).
fn unquote_but(text: &str, keep: &str) -> String {
    text.trim().trim_matches(|c: char| (matches!(c, '"' | '\'' | '`' | '<' | '>') && !keep.contains(c)) || c.is_whitespace()).to_string()
}

fn row(n: Node, line0: u32) -> u32 {
    n.start_position().row as u32 + 1 + line0
}

/// 노드의 마지막 줄 — 줄 바꿈까지 품어 다음 줄 첫 칸에서 끝나면(C `#define`) 그 앞줄
fn end_row(n: Node, line0: u32) -> u32 {
    let (from, to) = (n.start_position().row, n.end_position());
    let last = if to.column == 0 && to.row > from { to.row - 1 } else { to.row };
    last as u32 + 1 + line0
}

/// 반환형 노드의 첫 타입 이름 — `Foo` 와 `Foo<T>` 의 Foo 만. 배열 · 원시 · 한정 이름 · 못 읽은 꼴은 None.
/// 정의 노드 def 나 그것을 감싼 노드의 타입 매개변수 목록(`<T> T get()` · `class Box<T> { T v() }`)에 든 이름이면 타입이 아니라 None
fn ret_name(ty: Node, def: Node, src: &str) -> Option<String> {
    let head = match ty.kind() {
        "type_identifier" => ty,
        "generic_type" => ty.named_child(0).filter(|h| h.kind() == "type_identifier")?,
        _ => return None,
    };
    let name = text(head, src);
    let mut cur = Some(def);
    while let Some(n) = cur {
        for i in 0..n.named_child_count() {
            let Some(c) = n.named_child(i as u32) else { continue };
            if c.kind().ends_with("type_parameters") && text(c, src).split(|ch: char| !(ch.is_alphanumeric() || ch == '_')).any(|w| w == name) {
                return None;
            }
        }
        cur = n.parent();
    }
    Some(name.to_string())
}

pub(crate) fn text<'a>(n: Node, src: &'a str) -> &'a str {
    src.get(n.byte_range()).unwrap_or("")
}

/// 담는 곳 하나(정의 가운데 담는 종류 · @scope)
struct Holder {
    range: (usize, usize),
    segs: Vec<String>,
    /// 클래스 · 타입 같은 담는 곳(모듈 · 이름공간이 아니다)
    class_like: bool,
    /// Scala `object`(`@twin`)
    twin: bool,
}

/// 변수 선언 하나와 그것이 보이는 범위(Conf.var_scopes · field_scopes)
struct Shown {
    pos: usize,
    start: usize,
    end: usize,
    /// 정한 자리 뒤에서만 보인다(필드를 두는 몸이 아니다)
    ordered: bool,
    /// 적어 둔 타입 — None 이면 모르는 타입(타입 없는 람다 매개변수 · `var x = f()`)
    ty: Option<String>,
}

/// 값 이름 노드 n 의 선언에 타입이 적혀 있으면 그 글(var_scopes). 타입 없는 람다 매개변수 · `var` 면 None. 배열 · 가변 인자는 `[]` —
/// 같은 이름의 다른 선언 타입을 빌리면 안 된다
fn written_type(n: Node, src: &str) -> Option<String> {
    let p = n.parent()?;
    let of = |x: Node| -> Option<String> {
        let mut c = x.walk();
        let caught = x.named_children(&mut c).find(|y| y.kind() == "catch_type");
        let t = x.child_by_field_name("type").or(caught)?;
        if t.kind() == "array_type" || x.child_by_field_name("dimensions").is_some() {
            return Some("[]".into());
        }
        let t = text(t, src);
        (t != "var").then(|| t.to_string())
    };
    if p.kind() != "variable_declarator" {
        return of(p);
    }
    let up = p.parent()?;
    if p.child_by_field_name("dimensions").is_some() || up.kind() == "spread_parameter" {
        return Some("[]".into());
    }
    of(up)
}

/// 익명 클래스 몸 — (몸의 첫 자리, 끝 자리, 만든 타입 이름, 첫 줄, 끝 줄)
type Anon = (usize, usize, String, u32, u32);

/// 변수가 보이는 범위(시작, 끝, 정한 자리 뒤에서만 보이는가 — Conf.var_scopes 면 참, field_scopes 면 거짓)와 익명 클래스 몸들(Conf.anon_types).
/// 둘 다 앞에서부터(바깥이 먼저). 나무를 한 번만 걷고 노드 종류는 번호로 견준다 — 글로 견주면 노드마다 이름 길이를 다시 잰다
fn scopes_and_anons(root: Node, src: &str, line0: u32, conf: &crate::spec::Conf) -> (Vec<(usize, usize, bool)>, Vec<Anon>) {
    const ORDERED: u8 = 1;
    const FIELD: u8 = 2;
    const ANON: u8 = 4;
    let language = root.language();
    let marks: Vec<u8> = (0..language.node_kind_count())
        .map(|id| {
            let kind = u16::try_from(id).ok().and_then(|id| language.node_kind_for_id(id));
            let among = |list: &[String]| kind.is_some_and(|k| list.iter().any(|x| x == k));
            (u8::from(among(&conf.var_scopes) || among(&conf.hide_scopes)) * ORDERED) | (u8::from(among(&conf.field_scopes)) * FIELD) | (u8::from(among(&conf.anon_types)) * ANON)
        })
        .collect();
    let (mut scopes, mut anons) = (Vec::new(), Vec::new());
    let mut cur = root.walk();
    'walk: loop {
        let n = cur.node();
        let mark = marks.get(usize::from(n.kind_id())).copied().unwrap_or(0);
        if mark & (ORDERED | FIELD) != 0 {
            scopes.push((n.start_byte(), n.end_byte(), mark & ORDERED != 0));
        }
        if mark & ANON != 0 {
            anons.extend(anon_body(n, src, line0));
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
    (scopes, anons)
}

/// 만들기 식 · 열거 상수 n 이 익명 클래스 몸을 가지면 그 몸
fn anon_body(n: Node, src: &str, line0: u32) -> Option<Anon> {
    let mut c = n.walk();
    let body = n.named_children(&mut c).find(|x| x.kind() == "class_body")?;
    // 만든 타입 — 열거 상수의 몸은 그 열거
    let ty = n.child_by_field_name("type").or_else(|| {
        let mut up = n.parent();
        while let Some(u) = up {
            if u.kind() == "enum_declaration" {
                return u.child_by_field_name("name");
            }
            up = u.parent();
        }
        None
    })?;
    let t: String = text(ty, src).split('<').next().unwrap_or("").split_whitespace().filter(|w| !w.starts_with('@')).collect();
    (!t.is_empty()).then(|| (body.start_byte(), body.end_byte(), t, row(body, line0), end_row(body, line0)))
}

/// Conf.cond_twins — lets(let 함수의 번호) 가운데 한 묶음에 같은 이름 let 함수가 둘 이상이고 `#if` 갈래에 든 것이 있으면 모두에 COND_TWIN 을 달고, 덜 지을 법한 갈래의 것은 이름만 남긴다
fn cond_twins(defs: &mut [Def], lets: &[usize], src: &str, line0: u32) {
    let mut twins: std::collections::HashMap<(String, String), Vec<usize>> = std::collections::HashMap::new();
    for &i in lets {
        twins.entry((defs[i].container.clone(), defs[i].name.clone())).or_default().push(i);
    }
    twins.retain(|_, v| v.len() > 1);
    if twins.is_empty() {
        return;
    }
    // 줄마다 어느 갈래인가 — Some(true) 지을 법한 갈래 · Some(false) 덜 지을 법한 갈래 · None 갈래 밖
    let mut open: Vec<bool> = Vec::new();
    let arms: Vec<Option<bool>> = src
        .lines()
        .map(|l| {
            let l = l.trim_start();
            if let Some(cond) = l.strip_prefix("#if") {
                open.push(cond.trim_start().starts_with('!'));
            } else if l.starts_with("#else") {
                if let Some(o) = open.last_mut() {
                    *o = !*o;
                }
            } else if l.starts_with("#endif") {
                open.pop();
            }
            (!open.is_empty()).then(|| open.iter().all(|o| *o))
        })
        .collect();
    let arm = |d: &Def| arms.get((d.line - line0 - 1) as usize).copied().flatten();
    for v in twins.into_values() {
        if v.iter().all(|&i| arm(&defs[i]).is_none()) {
            continue;
        }
        let likely = v.iter().any(|&i| arm(&defs[i]) != Some(false));
        for i in v {
            if likely && arm(&defs[i]) == Some(false) {
                defs[i].kind = Kind::Const;
                defs[i].listed = true;
            } else {
                defs[i].bases_full.push(crate::resolve::COND_TWIN.to_string());
            }
        }
    }
}

/// 자리를 앞에서부터 물으면 그 자리를 둘러싼 가장 안쪽 범위를 답한다
fn innermost(scopes: &[(usize, usize, bool)]) -> impl FnMut(usize, usize) -> Option<(usize, usize, bool)> + '_ {
    let (mut stack, mut next): (Vec<(usize, usize, bool)>, usize) = (Vec::new(), 0);
    move |pos, up| {
        while next < scopes.len() && scopes[next].0 <= pos {
            while stack.last().is_some_and(|s| s.1 <= scopes[next].0) {
                stack.pop();
            }
            stack.push(scopes[next]);
            next += 1;
        }
        while stack.last().is_some_and(|s| s.1 <= pos) {
            stack.pop();
        }
        stack.iter().rev().nth(up).copied()
    }
}

/// decls(변수 이름 열쇠, 이름 자리, 적어 둔 타입)마다 둘러싼 가장 안쪽 범위를 붙여 이름별로 모은다. 같은 자리의 것은 하나로(타입을 적은 쪽)
fn shown_vars(scopes: &[(usize, usize, bool)], mut decls: Vec<(String, usize, Option<String>)>) -> std::collections::HashMap<String, Vec<Shown>> {
    decls.sort_by(|a, b| (a.1, &a.0, b.2.is_some()).cmp(&(b.1, &b.0, a.2.is_some())));
    decls.dedup_by(|a, b| a.1 == b.1 && a.0 == b.0);
    let mut out: std::collections::HashMap<String, Vec<Shown>> = std::collections::HashMap::new();
    let mut around = innermost(scopes);
    for (name, pos, ty) in decls {
        let (start, end, ordered) = around(pos, 0).unwrap_or((0, usize::MAX, false));
        out.entry(name).or_default().push(Shown { pos, start, end, ordered, ty });
    }
    out
}

/// qual_proof(JS · TS): 이름 잎(at)을 묶은 자리가 보이는 범위 — 둘러싼 가장 안쪽 함수, 없으면 파일 전체.
/// `const` · `let` 이면 둘러싼 블록까지다. 가져오기가 묶은 이름(`const { f } = require(…)` — imports 는 가져오기 노드의 자리)이나 기본값 · 타입에 쓴 이름
/// (`(x = f) => …` · `(x = () => <F />) => …` · `(x: typeof f)`)이면 None. 타입에 적은 함수 꼴(`(f: string) => void`)의 매개변수는 그 꼴 안에서만 이름이다
fn bound_range(root: Node, at: usize, imports: &std::collections::HashSet<usize>) -> Option<(usize, usize)> {
    let mut n = root.descendant_for_byte_range(at, at + 1)?;
    let (mut block, mut declared) = (false, false);
    while let Some(up) = n.parent() {
        let default = |field| up.child_by_field_name(field) == Some(n);
        block |= up.kind() == "lexical_declaration";
        declared |= up.kind() == "variable_declarator" && default("name");
        match up.kind() {
            "variable_declarator" if imports.contains(&up.start_byte()) || default("value") => return None,
            "assignment_pattern" | "object_assignment_pattern" if default("right") => return None,
            "required_parameter" | "optional_parameter" if default("value") => return None,
            "type_annotation" | "type_query" | "type_arguments" | "decorator" | "computed_property_name" => return None,
            "arrow_function" | "function_expression" | "function_declaration" | "generator_function" | "generator_function_declaration" | "method_definition" | "for_in_statement" | "catch_clause" | "function_type" | "constructor_type" => {
                // 몸에 있는데 선언한 이름이 아니면 쓴 이름이다
                return (declared || !default("body")).then_some((up.start_byte(), up.end_byte()));
            }
            "statement_block" | "for_statement" | "switch_body" if block => return Some((up.start_byte(), up.end_byte())),
            k if k.ends_with("_signature") => return Some((up.start_byte(), up.end_byte())),
            _ => n = up,
        }
    }
    Some((0, usize::MAX))
}

/// hide_scopes: 묶은 이름 하나
struct Hiding {
    name: String,
    /// 이름 자리 — usize::MAX 면 어느 범위 안도 아닌 것
    at: usize,
    /// 보이기 시작하는 자리
    from: usize,
    /// 가리는 것이 틀림없는가(`@hide`). 아니면 확정만 막는다(`@value`)
    sure: bool,
    /// 둘러싼 범위 자신의 이름이다(`@hide.out`)
    out: bool,
}

/// 이름마다 보이는 범위(시작, 끝, 틀림없는가)
fn hidden_names(scopes: &[(usize, usize, bool)], mut names: Vec<Hiding>) -> std::collections::HashMap<String, Vec<(usize, usize, bool)>> {
    names.sort_by_key(|n| n.at);
    let mut out: std::collections::HashMap<String, Vec<(usize, usize, bool)>> = std::collections::HashMap::new();
    let mut around = innermost(scopes);
    for n in names {
        let own = around(n.at, 0);
        let range = if n.out {
            // 바깥 범위가 없으면 모듈 바로 아래의 정의다 — 가리는 것이 아니라 그것이 과녁이다
            own.zip(around(n.at, 1)).map(|(own, up)| (own.1, up.1))
        } else {
            Some((n.from, own.map_or(usize::MAX, |s| s.1)))
        };
        out.entry(n.name).or_default().extend(range.map(|(a, b)| (a, b, n.sure)));
    }
    out
}

/// n 을 감싼 선언들(메서드 · 클래스 · 인터페이스 · record)의 타입 매개변수 이름
fn type_vars<'a>(n: Node, src: &'a str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut up = n.parent();
    while let Some(u) = up {
        // 자식을 다 훑지 않는다 — 메서드가 많은 클래스 몸을 메서드마다 훑게 된다
        if let Some(list) = u.child_by_field_name("type_parameters") {
            let mut c = list.walk();
            for p in list.named_children(&mut c).filter(|x| x.kind() == "type_parameter") {
                let mut c = p.walk();
                let name = p.named_children(&mut c).find(|x| matches!(x.kind(), "type_identifier" | "identifier"));
                out.extend(name.map(|x| text(x, src)));
            }
        }
        up = u.parent();
    }
    out
}

/// 매개변수 타입 서명 `sig:A,B[]`(class_first — 물려받은 같은 이름이 덮어쓴 것인지 타입만 다른 겹이름인지 가린다). 타입 인자 · 꾸러미 앞글 · 애너테이션은 떼고,
/// 타입 변수(감싼 선언의 타입 매개변수 · `T` · `K2` 꼴)는 무엇과도 맞는 `?` 로 적는다
fn signature(args: &[Node], src: &str) -> Option<String> {
    let [list] = args else { return None };
    let declared = type_vars(*list, src);
    let mut types = Vec::new();
    let mut c = list.walk();
    for p in list.named_children(&mut c) {
        let (ty, rest) = match p.kind() {
            "formal_parameter" => (p.child_by_field_name("type"), p.child_by_field_name("dimensions").map_or("", |d| text(d, src))),
            "spread_parameter" => {
                let mut c = p.walk();
                let ty = p.named_children(&mut c).find(|x| !matches!(x.kind(), "modifiers" | "variable_declarator") && !x.kind().contains("comment"));
                (ty, "[]")
            }
            _ => continue,
        };
        let mut depth = 0u32;
        let bare: String = text(ty?, src)
            .chars()
            .filter(|&ch| {
                depth += u32::from(ch == '<');
                let keep = depth == 0;
                depth = depth.saturating_sub(u32::from(ch == '>'));
                keep
            })
            .collect();
        let bare: String = bare.split_whitespace().filter(|w| !w.starts_with('@')).collect();
        let bare = bare.rsplit('.').next().unwrap_or(&bare);
        let at = bare.find('[').unwrap_or(bare.len());
        let (name, dims) = bare.split_at(at);
        let mut ch = name.chars();
        let var = declared.contains(&name) || ch.next().is_some_and(|x| x.is_ascii_uppercase()) && ch.all(|x| x.is_ascii_digit());
        types.push(format!("{}{dims}{}", if var { "?" } else { name }, rest.trim()));
    }
    (!types.is_empty()).then(|| format!("sig:{}", types.join(",")))
}

/// 매개변수 목록 글에 타입 없는 이름이 섞였는가 — `(a, b)` · `(String a, b = 1)`. 하나뿐인 `(a)` 는 문법이 못 읽은 자리로 두어 unread_unknown 이 본다
fn bare_param(list: &str) -> bool {
    let word = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || c == '_');
    let parts: Vec<&str> = list.trim_start_matches('(').split(',').collect();
    parts.len() > 1 && parts.iter().enumerate().any(|(i, p)| word(if i == 0 { p } else { p.split(['=', ')']).next().unwrap_or(p) }.trim()))
}

/// Def.arity 의 「적어도」 자리 — 기본값이 조건에 걸려(Pascal `B: Boolean{$IFDEF X} = False{$ENDIF}`) 빼도 되는지 모른다
pub const LEAST_UNKNOWN: u16 = u16::MAX;

/// 조건 갈래를 여는 표시인가 — `{$IFDEF X}` · `{$IF …}` · `(*$IFNDEF X*)`. `{$IFEND}` 는 닫는 것이다
fn opens_branch(t: &str) -> bool {
    let word: String = t.chars().skip_while(|c| !c.is_alphanumeric()).take_while(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    word.starts_with("if") && word != "ifend"
}

/// 한 일치의 인자 · 매개변수 수(적어도, 많아야). args = @args 목록 노드들, extra = @arg 수, num = @arity 글, name = 그 패턴의 @name(목록 안 머리 낱말은 세지 않는다),
/// def = 정의의 매개변수인가(아니면 부름의 인자)
fn arity_of(args: &[Node], extra: u16, num: Option<Node>, name: Option<Node>, src: &str, rule: &crate::spec::ArityRule, def: bool) -> Option<(u16, u16)> {
    if let Some(n) = num {
        let v: u16 = text(n, src).trim().parse().ok()?;
        return Some((v, v));
    }
    if args.is_empty() && extra == 0 {
        return None;
    }
    let (mut min, mut max) = (extra, extra);
    let mut rest = false;
    let (mut last_opt, mut least_unknown) = (false, false);
    for a in args {
        if rule.bare_unknown && a.kind().ends_with("parameters") && bare_param(text(*a, src)) {
            return None;
        }
        let mut opt_mode = false;
        let mut merged = false;
        let mut c = a.walk();
        if rule.after_eq {
            let mut many = false; // 바로 앞이 `vararg`
            for ch in a.children(&mut c) {
                let t = text(ch, src).trim();
                if rule.rest.iter().any(|r| r == t) {
                    (rest, many) = (true, true);
                } else if t == "=" {
                    min = min.saturating_sub(1);
                } else if rule.opt.iter().any(|o| o == t) {
                    opt_mode = true;
                } else if rule.kinds.iter().any(|k| k == ch.kind()) || ch.is_named() && !ch.kind().contains("comment") && rule.lists.iter().any(|k| k == a.kind()) {
                    if many || (t.ends_with(['.', '*']) && ch.kind().contains("param") && (t.ends_with("...") || t.ends_with('*'))) {
                        (rest, many) = (true, false);
                        continue;
                    }
                    max = max.saturating_add(1);
                    // 기본값이 매개변수 노드 안에 있거나(C#), 없이도 부르는 것(확장 메서드의 `this Foo x`)
                    let mut c = ch.walk();
                    let free = opt_mode || rule.opt.iter().any(|o| o.ends_with(' ') && t.starts_with(o.as_str())) || ch.kind().contains("param") && ch.children(&mut c).any(|x| text(x, src) == "=");
                    min = min.saturating_add(u16::from(!free));
                }
            }
            continue;
        }
        for ch in a.named_children(&mut c) {
            if ch.kind().contains("comment") || name.is_some_and(|n| n.id() == ch.id()) {
                continue;
            }
            // 목록 한가운데 낀 조건 표시(Pascal `{$IFDEF X} a {$ELSE} b {$ENDIF}`) — 갈래마다 수가 다르다. 문법이 못 읽은 자리(ERROR)도 is_extra 다.
            // 정의에서 기본값만 감싼 것(`B: Boolean{$IFDEF X} = False{$ENDIF}`)은 여는 표시가 매개변수 안에 있고 닫는 표시만 목록에 남는다 — 매개변수는 그대로고 빼도 되는지만 모른다
            if def && ch.is_extra() && !ch.is_error() && !opens_branch(text(ch, src)) {
                least_unknown |= last_opt;
                continue;
            }
            if ch.is_extra() || rule.unread_unknown && (ch.is_error() || ch.is_missing()) {
                return None;
            }
            // Mojo `out result: Self` — 부르는 쪽이 넘기지 않는 결과 자리. 이름이 out 인 매개변수(`out: Int`)는 첫 자식이 이름 노드다
            if def && !rule.unpassed.is_empty() && ch.child(0).is_some_and(|k| !k.is_named() && rule.unpassed.iter().any(|w| w == text(k, src))) {
                continue;
            }
            if rule.merge.iter().any(|m| m == ch.kind()) {
                if merged {
                    continue;
                }
                merged = true;
            }
            if !rule.kinds.is_empty() && !rule.kinds.iter().any(|k| k == ch.kind()) {
                continue;
            }
            if rule.rest_kinds.iter().any(|k| k == ch.kind()) {
                rest = true;
                continue;
            }
            let t = text(ch, src).trim();
            if rule.rest.iter().any(|r| r == t) {
                rest = true;
                break;
            }
            if rule.opt.iter().any(|o| o == t) {
                opt_mode = true;
                continue;
            }
            if rule.rest.iter().any(|r| t.contains(r.as_str())) {
                rest = true;
                continue;
            }
            // 묶음(B, C : String)은 그 안의 이름 수
            let n: u16 = match rule.group.get(ch.kind()) {
                Some(nk) => (0..ch.child_count() as u32)
                    .filter(|&i| ch.child(i).is_some_and(|x| x.kind() == nk.as_str()) && ch.field_name_for_child(i).is_none_or(|f| f == "name"))
                    .count()
                    .max(1) as u16,
                None => 1,
            };
            max = max.saturating_add(n);
            last_opt = rule.opt.iter().any(|o| t.contains(o.as_str()));
            if !opt_mode && !last_opt {
                min = min.saturating_add(n);
            }
        }
    }
    Some((if least_unknown { LEAST_UNKNOWN } else { min }, if rest { u16::MAX } else { max }))
}

fn count_errors(root: Node) -> usize {
    if !root.has_error() {
        return 0;
    }
    let mut n = 0;
    let mut c = root.walk();
    loop {
        let node = c.node();
        if node.is_error() || node.is_missing() {
            n += 1;
        }
        if node.has_error() && c.goto_first_child() {
            continue;
        }
        loop {
            if c.goto_next_sibling() {
                break;
            }
            if !c.goto_parent() {
                return n;
            }
        }
    }
}

/// 줄마다 (그 줄을 담은 (모듈 · record · data 이름, data 인가), 이 줄이 data 머리인가) — Agda 의 들여쓰기 규칙: 머리 줄보다 깊은 줄이 몸이다.
/// 파일 맨 위 module(파일 자신) · 이름 없는 `module _` 은 넣지 않는다. 주석 줄(`--` · `{- -}`)은 들여쓰기를 끊지 않는다.
fn layout_paths(src: &str) -> Vec<(Vec<(String, bool)>, bool)> {
    let mut out = Vec::new();
    // (머리 줄의 들여쓰기, 이름, data 인가)
    let mut stack: Vec<(usize, String, bool)> = Vec::new();
    let (mut comment, mut top_seen) = (0usize, false);
    for line in src.lines() {
        let code = line.trim_start();
        let skip = comment > 0 || code.is_empty() || code.starts_with("--") || code.starts_with("{-");
        // 블록 주석 깊이(겹칠 수 있다) — `--` 뒤의 `{-` 는 주석 열기가 아니다
        let b = line.as_bytes();
        let mut i = 0;
        while i + 1 < b.len() {
            match (b[i], b[i + 1]) {
                (b'{', b'-') => {
                    comment += 1;
                    i += 2;
                }
                (b'-', b'}') if comment > 0 => {
                    comment -= 1;
                    i += 2;
                }
                (b'-', b'-') if comment == 0 && (i == 0 || b[i - 1] == b' ') => break,
                _ => i += 1,
            }
        }
        if skip {
            out.push((Vec::new(), false));
            continue;
        }
        let indent = line.len() - code.len();
        while stack.last().is_some_and(|s| s.0 >= indent) {
            stack.pop();
        }
        out.push((stack.iter().map(|s| (s.1.clone(), s.2)).collect(), false));
        let mut words = code.split(|c: char| c.is_whitespace() || matches!(c, '(' | '{' | ':')).filter(|w| !w.is_empty()).skip_while(|w| matches!(*w, "private" | "public" | "abstract" | "instance"));
        let (Some(head @ ("module" | "record" | "data")), Some(name)) = (words.next(), words.next()) else { continue };
        if let Some(last) = out.last_mut() {
            last.1 = head == "data";
        }
        if head == "module" && !top_seen {
            top_seen = true;
        } else if !matches!(name, "_" | "where") {
            stack.push((indent, name.to_string(), head == "data"));
        }
    }
    out
}

/// 부를 수 있는 정의의 몸(bodies) 밖에 있는 못 읽은 자리들 — 뿌리가 통째로 ERROR 면 뿌리도 든다
fn loose_errors(root: Node, bodies: &std::collections::HashSet<(usize, usize)>) -> Vec<(usize, usize)> {
    let (mut out, mut todo) = (Vec::new(), vec![root]);
    while let Some(n) = todo.pop() {
        let at = (n.start_byte(), n.end_byte());
        if n.is_error() || n.is_missing() && n.kind() == "}" {
            out.push(at);
            if n.id() != root.id() {
                continue;
            }
        }
        if n.has_error() && !bodies.contains(&at) {
            todo.extend((0..n.child_count()).filter_map(|i| n.child(i as _)));
        }
    }
    out
}

/// 노드 자신 · 부모 · 조부모 가운데 ERROR 노드가 있다(문법이 못 읽고 건너뛴 자리 바로 밑).
/// 더 위는 보지 않는다 — 매크로 하나를 못 읽어도 함수 전체를 ERROR 로 감싸는데(C chibi-scheme), 그 안의 부름은 대개 제대로 읽혀 있다
/// (12-11: 조상 전부를 보면 chibi 의 C 부름 3,102 줄이 못 읽은 자리로 잡혔다).
fn in_error(n: Node) -> bool {
    let mut cur = Some(n);
    for _ in 0..3 {
        match cur {
            Some(x) if x.is_error() => return true,
            Some(x) => cur = x.parent(),
            None => break,
        }
    }
    false
}

/// JS · TS 의 함수 노드 — 그 몸은 부를 때 돈다
const JS_FUNCTIONS: [&str; 6] = ["function_declaration", "function_expression", "generator_function_declaration", "generator_function", "arrow_function", "method_definition"];

/// 부름 node(`require('./x')`)가 함수 안에 있는가 — 그 함수를 부를 때 불러온다. 부르는 이름을 매개변수로 받은 함수(AMD · 묶음 파일의 `function (require, …)`)
/// 안이면 그 함수가 받은 것이라 아니다. readers/ts/syntax.js 의 walk 와 같은 규칙
fn called_late(node: Node, src: &str) -> bool {
    let Some(name) = node.child_by_field_name("function").map(|f| text(f, src)) else { return false };
    let (mut late, mut cur) = (false, node.parent());
    while let Some(p) = cur {
        if JS_FUNCTIONS.contains(&p.kind()) {
            let given = |list: Node| list.named_children(&mut list.walk()).any(|c| text(c.child_by_field_name("pattern").unwrap_or(c), src) == name);
            if p.child_by_field_name("parameters").is_some_and(given) || p.child_by_field_name("parameter").is_some_and(|c| text(c, src) == name) {
                return false;
            }
            late = true;
        }
        cur = p.parent();
    }
    late
}

/// 가져오기 노드 n 이 모듈을 돌릴 때 실행되지 않는 자리에 있는가(ModuleRule.lazy_in · lazy_if) — 뿌리까지 올라가며
/// lazy_in 종류 노드(함수 · lambda)를 만나면 Body, 조건 글이 lazy_if 인 노드의 `consequence` 칸만 거쳐 왔으면 Cond.
/// 둘 다 만나면 Body 다(함수 몸은 어느 쪽에서도 모듈의 이름을 묶지 않는다). 클래스 몸 · try · 보통 if · else 쪽은 실행된다. 손잡이가 비면 늘 No.
fn lazy_at(n: Node, src: &str, rule: &crate::spec::ModuleRule) -> Lazy {
    if rule.lazy_in.is_empty() && rule.lazy_if.is_empty() {
        return Lazy::No;
    }
    let mut found = Lazy::No;
    let mut child = n;
    while let Some(p) = child.parent() {
        if rule.lazy_in.iter().any(|k| k == p.kind()) {
            return Lazy::Body;
        }
        if found == Lazy::No && p.child_by_field_name("consequence").is_some_and(|c| c.id() == child.id()) && lazy_cond(p, src, rule) {
            found = Lazy::Cond;
        }
        child = p;
    }
    found
}

/// p 의 조건 글(빈칸을 뺀 것)이 lazy_if 인가
fn lazy_cond(p: Node, src: &str, rule: &crate::spec::ModuleRule) -> bool {
    if rule.lazy_if.is_empty() {
        return false;
    }
    let cond: String = p.child_by_field_name("condition").map(|c| text(c, src)).unwrap_or("").chars().filter(|c| !c.is_whitespace()).collect();
    rule.lazy_if.contains(&cond)
}

/// 노드 n 의 갈래(ModuleRule.branch_in · except_in) — 뿌리까지 올라가며 except_in 안이면 Except, branch_in 노드의 조건 칸이 아닌 곳이면 Branch.
/// 조건 글이 lazy_if 인 if 는 갈래로 치지 않는다(참 쪽은 lazy 가 적고, else 쪽은 실행 때 늘 돈다)
fn arm_at(n: Node, src: &str, rule: &crate::spec::ModuleRule) -> Arm {
    if rule.branch_in.is_empty() && rule.except_in.is_empty() {
        return Arm::Always;
    }
    let mut found = Arm::Always;
    let mut child = n;
    while let Some(p) = child.parent() {
        if rule.except_in.iter().any(|k| k == p.kind()) {
            return Arm::Except;
        }
        if rule.branch_in.iter().any(|k| k == p.kind()) && p.child_by_field_name("condition").is_none_or(|c| c.id() != child.id()) && !lazy_cond(p, src, rule) {
            found = Arm::Branch;
        }
        child = p;
    }
    found
}

/// 대입 n 이 모듈을 돌릴 때 모듈의 이름을 묶으면 그 갈래 — 함수 몸 · `if TYPE_CHECKING:` · except 손잡이 · rebind_out(클래스 몸) 안이면 None
fn module_level(n: Node, src: &str, rule: &crate::spec::ModuleRule) -> Option<Arm> {
    let arm = arm_at(n, src, rule);
    if lazy_at(n, src, rule) != Lazy::No || arm == Arm::Except {
        return None;
    }
    let mut cur = n;
    while let Some(p) = cur.parent() {
        if rule.rebind_out.iter().any(|k| k == p.kind()) {
            return None;
        }
        cur = p;
    }
    Some(arm)
}

/// spec.conf.html_text 가 있는 언어(PHP)의 글에서 HTML 조각(그 종류 노드)만 남기고 나머지 바이트는 빈칸으로 — 줄 바꿈은 그대로라 줄 · 자리가 같다.
/// 조각이 없으면 None.
pub fn html_only(w: &mut Worker, spec: &Spec, src: &str) -> Option<String> {
    let kind = spec.conf.html_text.as_str();
    if kind.is_empty() {
        return None;
    }
    w.parser.set_language(spec.language.as_ref()?).ok()?;
    let tree = w.parse(src)?;
    let mut out: Vec<u8> = src.bytes().map(|b| if b == b'\n' { b'\n' } else { b' ' }).collect();
    let mut found = false;
    let mut c = tree.root_node().walk();
    loop {
        let n = c.node();
        if n.kind() == kind {
            out[n.byte_range()].copy_from_slice(&src.as_bytes()[n.byte_range()]);
            found = true;
        } else if c.goto_first_child() {
            continue;
        }
        loop {
            if c.goto_next_sibling() {
                break;
            }
            if !c.goto_parent() {
                return found.then(|| String::from_utf8(out).ok()).flatten();
            }
        }
    }
}

/// src 를 specs[lang] 로 읽는다. line0 = 앞 줄 수(끼워 넣은 글), depth = 끼워 넣기 깊이.
/// 블록을 받아도 안에서 self 가 그대로인 메서드 이름(반복 · 한 번 쓰는 블록). 이 밖(`instance_eval` · `class_eval` · `Class.new` · `describe` 같은 DSL)은 self 를 바꿀 수 있다
const SELF_KEEPING_BLOCKS: &[&str] = &[
    "each", "each_with_index", "each_with_object", "each_pair", "each_key", "each_value", "each_slice", "each_cons", "each_line", "each_char", "each_index", "reverse_each", "map", "flat_map", "collect",
    "select", "filter", "filter_map", "reject", "find", "detect", "find_all", "find_index", "any?", "all?", "none?", "one?", "count", "sum", "min_by", "max_by", "sort_by", "group_by", "partition", "reduce",
    "inject", "take_while", "drop_while", "times", "upto", "downto", "step", "tap", "then", "loop", "catch", "synchronize", "delete_if", "keep_if", "uniq", "tally",
];

/// 시험 틀의 블록 가운데 몸이 시험 클래스의 인스턴스에서 도는 것(`test "…" do` · `it` · `should`), 그런 블록이 있는 클래스에서만 그렇게 보는 것(`setup do`), 그 둘을 묶기만 하는 것(`context "…" do`)
const TEST_BLOCKS: &[&str] = &["test", "it", "should", "specify"];
const AROUND_BLOCKS: &[&str] = &["setup", "teardown", "before", "after"];
const GROUP_BLOCKS: &[&str] = &["context", "describe"];

/// Ruby(single_scope): 블록을 받는 부름의 (이름, 받는 쪽이 없는가). `->{}` 는 빈 이름
fn ruby_block_call<'s>(block: Node, src: &'s str) -> Option<(&'s str, bool)> {
    let q = block.parent()?;
    match q.kind() {
        "lambda" => Some(("", true)),
        "call" => Some((text(q.child_by_field_name("method")?, src), q.child_by_field_name("receiver").is_none())),
        _ => None,
    }
}

/// 블록을 받아도 안에서 self 가 그대로인 부름 — SELF_KEEPING_BLOCKS · 람다 · 시험 틀의 단언(`assert_raises(E) { … }` 은 블록을 그 자리에서 부르기만 한다)
fn ruby_keeps_self((name, bare): (&str, bool)) -> bool {
    name.is_empty() || SELF_KEEPING_BLOCKS.contains(&name) || bare && (name == "lambda" || name == "proc" || name == "expect" || name.starts_with("assert_") || name.starts_with("refute_"))
}

/// Ruby(single_scope): 부름이 클래스 · 모듈 몸에 곧바로 든 인스턴스 메서드(`def m`) 몸 안에 있고, 둘 사이에 self 를 바꿀 수 있는 블록이 없다(Some(false)).
/// 정의 속 정의 · `def self.m` · `class << self` · 맨 위 `def` · 블록 속 `def`(`Class.new do def x` · `describe do def x`)는 아니다. 블록은 self 가 그대로인 것(ruby_keeps_self)만 지나간다.
/// `def` 대신 클래스 몸의 시험 블록(`test "…" do`)에 든 것은 Some(true) — 시험 틀이 그 블록을 인스턴스에서 돌린다
fn in_instance_method(node: Node, src: &str) -> Option<bool> {
    let (mut cur, mut inside) = (node.parent(), None);
    // `setup do` 를 지났는가 — 그 클래스에 시험 블록이 있을 때만 시험 틀의 것이다
    let mut around = false;
    while let Some(p) = cur {
        match p.kind() {
            "method" if inside.is_none() => inside = Some(false),
            "method" | "singleton_method" | "singleton_class" | "program" => return None,
            "module" if inside == Some(true) => return None,
            "class" if around => {
                let mut c = p.walk();
                let body = p.child_by_field_name("body")?;
                let tests = body.named_children(&mut c).any(|s| s.kind() == "call" && s.child_by_field_name("receiver").is_none() && s.child_by_field_name("block").is_some() && s.child_by_field_name("method").is_some_and(|m| TEST_BLOCKS.contains(&text(m, src)) || GROUP_BLOCKS.contains(&text(m, src))));
                return inside.filter(|_| tests);
            }
            "class" | "module" => return inside,
            "block" | "do_block" => {
                let call = ruby_block_call(p, src)?;
                match inside {
                    None if call.1 && (TEST_BLOCKS.contains(&call.0) || AROUND_BLOCKS.contains(&call.0)) => {
                        inside = Some(true);
                        around = AROUND_BLOCKS.contains(&call.0);
                    }
                    None => {
                        if !ruby_keeps_self(call) {
                            return None;
                        }
                    }
                    Some(true) if call.1 && GROUP_BLOCKS.contains(&call.0) => {}
                    Some(_) => return None,
                }
            }
            _ => {}
        }
        cur = p.parent();
    }
    None
}

/// Ruby(single_scope): 인스턴스 변수 `@x` 가 누구의 것인가 — (그 자리를 둘러싼 클래스 · 모듈의 시작, 클래스 자신의 것인가). 클래스 밖(spec 파일의 `describe` 속)은 파일이 한 덩어리다.
/// read = 읽는 자리: self 를 바꿀 수 있는 블록 안이면 다른 객체의 것일 수 있으니 None. 쓰는 자리는 그런 블록 안이어도 센다(다른 타입을 넣으면 모르는 변수가 된다)
fn ruby_ivar_scope(node: Node, src: &str, read: bool) -> Option<(usize, bool)> {
    // 둘러싼 메서드가 클래스 자신의 것인가 — None = 메서드 밖
    let (mut cur, mut single, mut block) = (node.parent(), None, false);
    while let Some(p) = cur {
        match p.kind() {
            "method" => single = single.or(Some(false)),
            "singleton_method" => single = single.or(Some(true)),
            "singleton_class" => single = Some(true),
            "class" | "module" => return Some((p.start_byte(), single.unwrap_or(!block))),
            "block" | "do_block" => {
                let call = ruby_block_call(p, src);
                let known = call.is_some_and(|c| ruby_keeps_self(c) || c.1 && single.is_none() && [TEST_BLOCKS, AROUND_BLOCKS, GROUP_BLOCKS].iter().any(|b| b.contains(&c.0)));
                if read && !known {
                    return None;
                }
                block = true;
            }
            _ => {}
        }
        cur = p.parent();
    }
    Some((usize::MAX, single.unwrap_or(false)))
}

/// Ruby(single_scope): 부모 이름 노드들의 표시 — 부모 클래스는 `super:이름`, `include X` 한 모듈은 클래스 몸에서 몇째 문장인지 `mix:00003:X`(인자가 하나일 때만. `prepend` 는 차례가 달라 적지 않는다)
fn ruby_base_marks(holder: Node, bases: &[Node], src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for b in bases {
        let Some(p) = b.parent() else { continue };
        let name = text(*b, src).replace("::", ".");
        if p.kind() == "superclass" {
            out.push(format!("super:{}", name.trim_start_matches('.')));
        } else if let Some(call) = p.parent().filter(|c| p.named_child_count() == 1 && c.child_by_field_name("method").is_some_and(|m| text(m, src) == "include")) {
            let Some(body) = holder.child_by_field_name("body") else { continue };
            let mut c = body.walk();
            let nth = body.named_children(&mut c).filter(|s| s.kind() == "call" && s.child_by_field_name("method").is_some_and(|m| text(m, src) == "include")).position(|s| s.id() == call.id());
            out.extend(nth.map(|n| format!("mix:{n:05}:{}", name.trim_start_matches('.'))));
        }
    }
    out
}

/// Ruby(single_scope): 자리 at 를 둘러싼 클래스 · 모듈을 바깥부터 `.` 로 잇되, `class A::B` 한 줄 꼴은 한 칸(`A:B`) — 상수 풀이는 그 칸 하나만 보고 `A` 는 안 본다
fn ruby_lex(holders: &[Holder], at: usize) -> String {
    holders.iter().filter(|h| h.range.0 <= at && at < h.range.1).map(|h| h.segs.join(":")).collect::<Vec<_>>().join(".")
}

/// 상수 글(`A::B` → `A.B`) — 맨 앞 `::` · 상수 아닌 조각이 끼면 None
fn ruby_const_text(n: Node, src: &str) -> Option<String> {
    if !matches!(n.kind(), "constant" | "scope_resolution") {
        return None;
    }
    let t = text(n, src).replace("::", ".");
    (!t.is_empty() && !t.starts_with('.') && t.split('.').all(|g| !g.is_empty() && g.chars().all(|c| c.is_alphanumeric() || c == '_'))).then_some(t)
}

/// Ruby(single_scope): `def self.new(base = Base, &block)` 가 받은 블록을 `Class.new(base)` 로 만든 새 하위 클래스에 `class_eval(&block)` 하는 몸인가 — 기본 부모 글(점으로 맞춤).
/// 매개변수는 `기본값 있는 하나 + &블록` 뿐이고 몸은 꼭 세 문장이다: `v = Class.new(그 매개변수)` · `v.class_eval(&블록)`(`class_exec` · `instance_eval` · `instance_exec` 도, 뒤에 `if block_given?` · `if 블록` 이 붙어도 됨) · `v`.
/// 그 밖의 몸은 블록이 어디에 쓰이는지 글만으로 모르니 None
fn ruby_block_eval(def_node: Node, src: &str) -> Option<String> {
    let params = def_node.child_by_field_name("parameters")?;
    let named: Vec<Node> = (0..params.named_child_count()).filter_map(|i| params.named_child(i as u32)).collect();
    let [opt, bp] = named.as_slice() else { return None };
    if opt.kind() != "optional_parameter" || bp.kind() != "block_parameter" {
        return None;
    }
    let (p_name, base) = (text(opt.child_by_field_name("name")?, src), ruby_const_text(opt.child_by_field_name("value")?, src)?);
    let b_name = text(bp.child_by_field_name("name")?, src);
    let body = def_node.child_by_field_name("body")?;
    let stmts: Vec<Node> = (0..body.named_child_count()).filter_map(|i| body.named_child(i as u32)).filter(|c| c.kind() != "comment").collect();
    let [s1, s2, s3] = stmts.as_slice() else { return None };
    // v = Class.new(p)
    if s1.kind() != "assignment" {
        return None;
    }
    let v = s1.child_by_field_name("left").filter(|l| l.kind() == "identifier").map(|l| text(l, src))?;
    let r = s1.child_by_field_name("right").filter(|r| r.kind() == "call")?;
    fn only_arg(c: Node) -> Option<Node> {
        let a = c.child_by_field_name("arguments")?;
        if a.named_child_count() == 1 { a.named_child(0) } else { None }
    }
    if r.child_by_field_name("receiver").map(|x| text(x, src)) != Some("Class") || r.child_by_field_name("method").map(|x| text(x, src)) != Some("new") || r.child_by_field_name("block").is_some() {
        return None;
    }
    if only_arg(r).filter(|a| a.kind() == "identifier").map(|a| text(a, src)) != Some(p_name) {
        return None;
    }
    // v.class_eval(&b) [if block_given? | if b]
    let call = match s2.kind() {
        "call" => *s2,
        "if_modifier" => {
            let cond = s2.child_by_field_name("condition")?;
            if !["block_given?", b_name].contains(&text(cond, src).trim()) {
                return None;
            }
            s2.child_by_field_name("body").filter(|c| c.kind() == "call")?
        }
        _ => return None,
    };
    if call.child_by_field_name("receiver").map(|x| text(x, src)) != Some(v)
        || !call.child_by_field_name("method").is_some_and(|m| matches!(text(m, src), "class_eval" | "class_exec" | "instance_eval" | "instance_exec"))
        || call.child_by_field_name("block").is_some()
    {
        return None;
    }
    let arg = only_arg(call).filter(|a| a.kind() == "block_argument")?;
    if arg.named_child(0).map(|x| text(x, src)) != Some(b_name) {
        return None;
    }
    // 마지막 문장이 v
    (s3.kind() == "identifier" && text(*s3, src) == v).then_some(base)
}

/// Ruby: 훅(`inherited` · `included` · `extended` · `prepended`) 정의 몸이 끼우는 모듈들 — `extend` · `include` · `prepend`(받는 쪽이 무엇이든)와 `send(:extend, …)` 의 인자.
/// 상수면 그 글(`A::B` 는 점으로)을 `,` 로 이어 적는다. 풀 수 없는 값(변수 · 호출 · 인자 없음 · `::Foo`)이거나 단일 메서드를 직접 늘릴 수 있는 글(`instance_eval` · `define_singleton_method` ·
/// `singleton_class` · 안의 `class <<` · `def self.` · 블록 없는 `class_eval` 같은 글 평가 · 풀 수 없는 `send`)이 있으면 `*` 를 더한다. 끼우는 것이 없으면 None.
/// 훅이 다른 메서드를 불러 거기서 끼우는 것은 읽지 않는다.
fn ruby_hook_inserts(def_node: Node, src: &str) -> Option<String> {
    if !matches!(def_node.kind(), "method" | "singleton_method") {
        return None;
    }
    let mut targets: Vec<String> = Vec::new();
    let mut unknown = false;
    let add = |args: &[Node], targets: &mut Vec<String>, unknown: &mut bool| {
        if args.is_empty() {
            *unknown = true;
        }
        for a in args {
            let t = text(*a, src);
            if matches!(a.kind(), "constant" | "scope_resolution") && !t.starts_with("::") {
                targets.push(t.replace("::", "."));
            } else {
                *unknown = true;
            }
        }
    };
    let mut stack: Vec<Node> = vec![def_node];
    while let Some(n) = stack.pop() {
        stack.extend((0..n.child_count()).filter_map(|i| n.child(i as u32)));
        match n.kind() {
            "singleton_method" if n.id() != def_node.id() => unknown = true,
            "singleton_class" => unknown = true,
            "call" => {
                let Some(mt) = n.child_by_field_name("method").map(|m| text(m, src)) else { continue };
                let args: Vec<Node> = n.child_by_field_name("arguments").map(|a| (0..a.named_child_count()).filter_map(|i| a.named_child(i as u32)).collect()).unwrap_or_default();
                match mt {
                    "extend" | "include" | "prepend" => add(&args, &mut targets, &mut unknown),
                    "send" | "public_send" | "__send__" => match args.split_first() {
                        Some((f, rest)) if matches!(f.kind(), "simple_symbol" | "string") => {
                            let w = text(*f, src).trim_matches([':', '"', '\'']);
                            if matches!(w, "extend" | "include" | "prepend") {
                                add(rest, &mut targets, &mut unknown);
                            } else if matches!(w, "instance_eval" | "instance_exec" | "define_singleton_method" | "singleton_class" | "extend_object" | "eval" | "class_eval" | "module_eval" | "class_exec" | "module_exec") {
                                unknown = true;
                            }
                        }
                        _ => unknown = true,
                    },
                    "instance_eval" | "instance_exec" | "define_singleton_method" | "singleton_class" | "extend_object" => unknown = true,
                    "class_eval" | "module_eval" | "class_exec" | "module_exec" | "eval" if n.child_by_field_name("block").is_none() => unknown = true,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    targets.sort();
    targets.dedup();
    if unknown {
        targets.push("*".to_string());
    }
    (!targets.is_empty()).then(|| targets.join(","))
}

/// 블록 안에서 단일 메서드 사슬이 달라질 수 있는 글 — 이런 글을 품은 블록 안의 부름은 자기 사슬을 못 믿는다.
/// `include` 도 든다: 섞은 모듈의 `included` 훅이 `base.extend ClassMethods` 로 단일 메서드를 늘리는 꼴이 흔하다
const SINGLETON_CHANGERS: &[&str] = &["extend", "include", "register", "def self.", "class <<", "singleton", "instance_eval", "class_eval", "module_eval", "class_exec", "instance_exec", "send", "method_missing", "prepend"];

/// Ruby(single_scope): 받는 쪽 없는 부름(인자 · 괄호 · 블록이 있는 `call` 노드 — 지역 변수 읽기가 아니다)이 `Foo.new(Base) do … end` · `Class.new(Base) { … }` 블록에 곧바로 들었는가 —
/// 사이에는 self 를 안 바꾸는 블록(SELF_KEEPING_BLOCKS · 람다)만 있다. `Foo|Base`(인자가 없으면 Base 는 빈 글, 인자는 상수 하나뿐), 그런 블록을 지나왔으면 끝에 `|n`. 정의 · 클래스 · 모듈 · 다른 DSL 블록을 만나면 None
fn ruby_block_dsl(node: Node, src: &str) -> Option<String> {
    if node.kind() != "call" {
        return None;
    }
    // 람다 · self 를 안 바꾸는 블록(`each` · `tap` 같은 것)을 지나왔는가 — 람다는 인스턴스에서 풀 수 있고(`validates :a, if: -> { check }`) 지나간 블록 속은 블록 직속이 아니라서 확정으로 올리지 않는다
    let mut nested = false;
    let mut cur = node.parent();
    while let Some(p) = cur {
        match p.kind() {
            "method" | "singleton_method" | "singleton_class" | "class" | "module" | "program" => return None,
            "block" | "do_block" => {
                let q = p.parent()?;
                match q.kind() {
                    "lambda" => nested = true,
                    "call" => {
                        let mt = text(q.child_by_field_name("method")?, src);
                        if mt == "new" {
                            let recv = ruby_const_text(q.child_by_field_name("receiver")?, src)?;
                            let arg = match q.child_by_field_name("arguments") {
                                None => String::new(),
                                Some(a) if a.named_child_count() == 1 => ruby_const_text(a.named_child(0)?, src)?,
                                Some(_) => return None,
                            };
                            let block_text = &src[p.start_byte()..p.end_byte()];
                            if SINGLETON_CHANGERS.iter().any(|w| block_text.contains(w)) {
                                return None;
                            }
                            return Some(format!("{recv}|{arg}{}", if nested { "|n" } else { "" }));
                        }
                        if !SELF_KEEPING_BLOCKS.contains(&mt) {
                            return None;
                        }
                        nested = true;
                    }
                    _ => return None,
                }
            }
            _ => {}
        }
        cur = p.parent();
    }
    None
}

/// 이름 잎 n 을 정한 선언이 블록 안에서만 보이는 꼴이면 그 블록의 범위(JS 계열의 `let` · `const`, Lua 의 `local`, C 계열 · Rust 의 지역 선언).
/// JS 의 `var` 와 매개변수는 함수 전체라 None.
fn block_range(n: tree_sitter::Node) -> Option<(usize, usize)> {
    let mut decl = n.parent()?;
    while !matches!(decl.kind(), "lexical_declaration" | "variable_declaration" | "declaration" | "let_declaration" | "property_declaration") {
        if !matches!(decl.kind(), "variable_declarator" | "init_declarator" | "pointer_declarator" | "assignment_statement" | "variable_list" | "pattern") {
            return None;
        }
        decl = decl.parent()?;
    }
    // Lua 의 variable_declaration 은 `local`, JS 의 것은 `var`
    if decl.kind() == "variable_declaration" && decl.child(0).is_none_or(|c| c.kind() != "local") {
        return None;
    }
    let mut block = decl.parent()?;
    while matches!(block.kind(), "export_statement" | "switch_case" | "switch_default" | "case_statement" | "labeled_statement") {
        block = block.parent()?;
    }
    Some((block.start_byte(), block.end_byte()))
}

/// Ruby(single_scope): 만든 값 대입이 든 가장 안쪽 변수 이름공간 — 블록 · def · class · module · 맨 위(지역 변수는 그 안에서만 보인다)의 (시작, 끝) 바이트
fn ruby_scope_range(node: Node) -> (usize, usize) {
    let mut cur = node.parent();
    while let Some(p) = cur {
        if matches!(p.kind(), "block" | "do_block" | "method" | "singleton_method" | "class" | "module" | "singleton_class" | "program") {
            return (p.start_byte(), p.end_byte());
        }
        cur = p.parent();
    }
    (0, usize::MAX)
}

/// Ruby: 받는 쪽 노드가 `Foo.new(…)` · `A::B.new` 꼴(받는 쪽이 상수, 메서드 이름이 new)이면 그 타입 글(`::` 를 점으로). 아니면 None
fn ruby_new_type(recv: Node, src: &str) -> Option<String> {
    if recv.kind() != "call" || recv.child_by_field_name("method").map(|m| text(m, src)) != Some("new") {
        return None;
    }
    let r = recv.child_by_field_name("receiver").filter(|r| matches!(r.kind(), "constant" | "scope_resolution"))?;
    let t = text(r, src).replace("::", ".");
    (!t.is_empty() && !t.starts_with('.') && t.split('.').all(|g| !g.is_empty() && g.chars().all(|c| c.is_alphanumeric() || c == '_'))).then_some(t)
}

/// spec.conf.blank_macro_before_template: `NAME` 뿐인 줄(대문자 · 숫자 · 밑줄, 세 글자 넘게) 다음 줄(빈 줄 제외)이 `template` 로 시작하면 그 줄의 글자를 빈칸으로.
/// 그런 줄은 문법이 읽을 수 있는 코드가 아니다(매크로). 줄 바꿈 · 다른 줄은 그대로라 줄 · 자리가 같다. 바꿀 줄이 없으면 None.
fn blank_macro_before_template(src: &str) -> Option<String> {
    let mut hits: Vec<(usize, usize)> = Vec::new();
    let (mut pending, mut at) = (None::<(usize, usize)>, 0usize);
    for line in src.split_inclusive('\n') {
        let t = line.trim();
        let is_macro = t.len() > 3 && t.starts_with(|c: char| c.is_ascii_uppercase()) && t.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        if !t.is_empty() {
            if let Some(m) = pending.take() {
                if t.strip_prefix("template").is_some_and(|r| r.starts_with(|c: char| c == '<' || c.is_whitespace())) {
                    hits.push(m);
                }
            }
            if is_macro {
                let lead = line.len() - line.trim_start().len();
                pending = Some((at + lead, at + lead + t.len()));
            }
        }
        at += line.len();
    }
    if hits.is_empty() {
        return None;
    }
    let mut out = src.as_bytes().to_vec();
    for (a, b) in hits {
        out[a..b].fill(b' ');
    }
    String::from_utf8(out).ok()
}

/// 메서드 이름 자리의 글 `def "이름"(` · `def '이름'(` 이면 닫는 따옴표 자리를 돌려준다(Spock 시험의 기능 이름 — 문법이 이 꼴을 못 읽어 앞에 필드가 있으면 클래스 전체를 삼킨다).
/// 앞(그 줄 첫머리부터 따옴표 앞까지)이 `[수식어…] def · void · 타입` 이고, 글은 한 줄 · `\` 없음 · 비어 있지 않고, 닫은 뒤 곧 `(` 가 와야 한다.
fn quoted_method_name(b: &[u8], i: usize) -> Option<usize> {
    let q = b[i];
    let ls = b[..i].iter().rposition(|&c| c == b'\n').map_or(0, |p| p + 1);
    let prefix = std::str::from_utf8(&b[ls..i]).ok()?;
    if !prefix.ends_with([' ', '\t']) {
        return None;
    }
    let toks: Vec<&str> = prefix.split_whitespace().collect();
    let (last, mods) = toks.split_last()?;
    let mods_ok = mods.len() <= 3 && mods.iter().all(|m| matches!(*m, "public" | "private" | "protected" | "static" | "final" | "synchronized" | "abstract"));
    let ty_ok = last.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'<' | b'>' | b'[' | b']' | b',')) && last.as_bytes()[0].is_ascii_alphabetic();
    if !mods_ok || !ty_ok {
        return None;
    }
    let mut j = i + 1;
    while j < b.len() && !matches!(b[j], b'\n' | b'\\') && b[j] != q {
        j += 1;
    }
    if j == i + 1 || b.get(j) != Some(&q) {
        return None;
    }
    let mut k = j + 1;
    while matches!(b.get(k), Some(b' ' | b'\t')) {
        k += 1;
    }
    (b.get(k) == Some(&b'(')).then_some(j)
}

/// spec.conf.fix_quotes: 코드 자리의 빈 작은따옴표 글 `''` 를 같은 길이의 `""` 로 바꾸고, 메서드 이름 자리의 글 `def "이름"(` · `def '이름'(` 는 같은 길이의 `_Q____`(바이트마다 `_`, 앞 둘만 `_Q`)로 바꾼다
/// (질의가 `_Q_+` 이름의 메서드는 정의로 치지 않는다 — 글자 이름은 이름이 아니다).
/// 글(`'…'` · `"…"` · 세겹따옴표) · 줄 주석 · 블록 주석 안은 건드리지 않고, 한 줄짜리 글은 줄이 끝나면 닫힌 것으로 본다(어긋나도 다음 줄에서 바로잡힌다).
/// 줄 · 자리는 그대로다. 바꿀 것이 없으면 None.
fn fix_quotes(src: &str) -> Option<String> {
    #[derive(Clone, Copy, PartialEq)]
    enum St {
        Code,
        Line,
        Block,
        Triple(u8),
        Dq,
        Sq,
    }
    let b = src.as_bytes();
    if !src.contains('\'') && !src.contains('"') {
        return None;
    }
    let mut out: Option<Vec<u8>> = None;
    let (mut i, mut st) = (0usize, St::Code);
    while i < b.len() {
        let c = b[i];
        let next = b.get(i + 1).copied();
        match st {
            St::Code => match (c, next) {
                (b'/', Some(b'/')) => {
                    st = St::Line;
                    i += 2;
                }
                (b'/', Some(b'*')) => {
                    st = St::Block;
                    i += 2;
                }
                (b'\'' | b'"', Some(n)) if n == c && b.get(i + 2) == Some(&c) => {
                    st = St::Triple(c);
                    i += 3;
                }
                (b'\'', Some(b'\'')) => {
                    out.get_or_insert_with(|| b.to_vec())[i..i + 2].copy_from_slice(b"\"\"");
                    i += 2;
                }
                (b'\'' | b'"', _) => {
                    if let Some(end) = quoted_method_name(b, i) {
                        let o = out.get_or_insert_with(|| b.to_vec());
                        o[i..=end].fill(b'_');
                        o[i + 1] = b'Q';
                        i = end + 1;
                    } else {
                        st = if c == b'"' { St::Dq } else { St::Sq };
                        i += 1;
                    }
                }
                _ => i += 1,
            },
            St::Line => {
                if c == b'\n' {
                    st = St::Code;
                }
                i += 1;
            }
            St::Block => {
                if c == b'*' && next == Some(b'/') {
                    st = St::Code;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            St::Triple(q) => {
                if c == b'\\' {
                    i += 2;
                } else if c == q && next == Some(q) && b.get(i + 2) == Some(&q) {
                    st = St::Code;
                    i += 3;
                } else {
                    i += 1;
                }
            }
            St::Dq | St::Sq => {
                let q = if st == St::Dq { b'"' } else { b'\'' };
                if c == b'\\' {
                    i += 2;
                } else {
                    if c == q || c == b'\n' {
                        st = St::Code;
                    }
                    i += 1;
                }
            }
        }
    }
    String::from_utf8(out?).ok()
}

/// 셸 갈래가 도는 꼴 — 늘 돌지는 않거나(Cond), 되풀이해 돌거나(Loop), 언제 돌지 모른다(Body = 함수 몸)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Run {
    Cond,
    Loop,
    Body,
    /// 다른 셸에서 돈다 — 안의 정의는 밖의 이름을 덮지 않는다
    Apart,
}

/// 자리 하나를 둘러싼 갈래(바깥부터) — (갈래를 여는 노드, 갈래의 갈래). `def` = 그 자리에서 시작하는 함수 정의 자신의 몸은 세지 않는다
/// (그 정의가 `||` 오른쪽 · if 몸처럼 늘 돌지는 않는 자리에 놓인 것은 센다).
/// 갈래: if · elif · else 의 몸, case 한 갈래, 되풀이 몸, && · || 의 오른쪽, 함수 몸.
/// 다른 셸(Apart): ( ) · $( ) · <( ) 안, 파이프의 한 토막, `&` 로 띄운 것.
fn arms_at(root: Node, at: usize, def: bool) -> Vec<(usize, Run)> {
    let mut cursor = root.walk();
    let mut arms = Vec::new();
    let mut parent = root;
    while cursor.goto_first_child_for_byte(at).is_some() {
        let node = cursor.node();
        if node.start_byte() > at {
            break;
        }
        // 부모 안에서 늘 돌지는 않는 자리
        let skippable = match node.kind() {
            "elif_clause" | "else_clause" | "case_item" => Some(node.id()),
            _ => match parent.kind() {
                // `then` 뒤의 것 — 조건은 늘 돈다
                "if_statement" if (0..parent.child_count()).filter_map(|i| parent.child(i as u32)).any(|c| c.kind() == "then" && c.end_byte() <= node.start_byte()) => Some(parent.id()),
                "list" if node.is_named() && parent.named_child(0) != Some(node) => Some(node.id()),
                _ => None,
            },
        };
        arms.extend(skippable.map(|id| (id, Run::Cond)));
        if node.is_named() && (parent.kind() == "pipeline" || node.next_sibling().is_some_and(|s| s.kind() == "&")) {
            arms.push((node.id(), Run::Apart));
        }
        if def && node.kind() == "function_definition" && node.start_byte() == at {
            break;
        }
        match node.kind() {
            "subshell" | "command_substitution" | "process_substitution" => arms.push((node.id(), Run::Apart)),
            "function_definition" => arms.push((node.id(), Run::Body)),
            "do_group" => arms.push((node.id(), Run::Loop)),
            _ => {}
        }
        parent = node;
    }
    arms
}

/// 같은 이름 함수를 다시 정의하면 뒤의 것이 덮는 언어(셸): 함수 몸 밖의 부름마다, 그 앞에서 반드시 돈 정의(그 정의를 둘러싼 갈래가
/// 모두 부름도 둘러싼 것) 가운데 마지막 것과 그 뒤에 덮었을 수 있는 것만 남긴다. 반드시 돈 것이 없으면 좁히지 않는다.
/// 부름을 둘러싸지 않은 다른 셸 안의 정의는 버린다. 다른 함수 몸 안의 정의는 "반드시 돈 것" 이 아니고(함수 몸도 갈래),
/// 그 함수가 언제 불렸는지 몰라 글의 앞뒤와 상관없이 남긴다. 못 읽은 자리가 있는 파일은 갈래를 믿을 수 없어 좁히지 않는다.
/// 함수 몸 안의 부름은 언제 불릴지 몰라 좁히지 않는다.
fn still_bound(root: Node, spec: &Spec, part: &Part, def_starts: &[usize], call_starts: &[usize]) -> Vec<(u32, Vec<u32>)> {
    let mut same: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for (i, d) in part.defs.iter().enumerate().filter(|(_, d)| d.kind.callable()) {
        same.entry(spec.key(&d.name)).or_default().push(i);
    }
    same.retain(|_, v| v.len() > 1);
    let mut out = Vec::new();
    if same.is_empty() || root.has_error() {
        return out;
    }
    let mut def_arms: std::collections::HashMap<usize, Vec<(usize, Run)>> = std::collections::HashMap::new();
    for (ci, c) in part.calls.iter().enumerate() {
        if c.recv.is_some() || c.caller.is_some() || c.not_a_call {
            continue;
        }
        let Some(group) = same.get(&spec.key(&c.name)) else { continue };
        let at = call_starts[ci];
        let here = arms_at(root, at, false);
        for &d in group {
            def_arms.entry(d).or_insert_with(|| arms_at(root, def_starts[d], true));
        }
        let ran = group.iter().copied().filter(|&d| def_starts[d] < at && here.starts_with(&def_arms[&d])).max_by_key(|&d| def_starts[d]);
        let Some(last) = ran else { continue };
        let keep: Vec<u32> = group
            .iter()
            .copied()
            .filter(|&d| {
                let (s, arms) = (def_starts[d], &def_arms[&d]);
                if arms.iter().any(|a| a.1 == Run::Apart && !here.contains(a)) {
                    return false;
                }
                // 반드시 돈 것 자신, 함수 몸 안 것, 그 뒤 ~ 부름 앞의 갈래 안 것(덮었을 수 있다), 부름과 같은 되풀이 안 뒤의 것(앞 바퀴에서 돌았을 수 있다)
                d == last || arms.iter().any(|a| a.1 == Run::Body) || (s > def_starts[last] && s < at) || (s > at && arms.iter().any(|a| a.1 == Run::Loop && here.contains(a)))
            })
            .map(|d| d as u32)
            .collect();
        if keep.len() < group.len() {
            out.push((ci as u32, keep));
        }
    }
    out
}

/// lang.json kickstart_sections: 킥스타트의 `%pre` · `%pre-install` · `%post` · `%onerror` · `%traceback` 구역 몸만 셸이다.
/// 구역 밖 명령 줄, `%packages` · `%addon` · `%anaconda` 의 몸, 구역 머리 · `%end`, `--interpreter` 가 셸이 아닌 구역은 빈칸으로(줄 · 자리는 그대로).
/// `%end` 가 있는 파일은 `%end` 만 구역을 닫고(heredoc 안 `%post` 같은 글이 섞여도), 없는 옛 꼴은 다음 구역 머리가 닫는다.
fn kickstart_shell(src: &str) -> String {
    let word = |l: &str| l.split_whitespace().next().unwrap_or("").to_string();
    let has_end = src.lines().any(|l| word(l) == "%end");
    let runs_shell = |head: &str| {
        let mut words = head.split_whitespace();
        while let Some(w) = words.next() {
            let value = match w.strip_prefix("--interpreter") {
                Some("") => words.next(),
                Some(v) => v.strip_prefix('='),
                None => continue,
            };
            return value.is_some_and(|v| crate::limits::SHELLS.contains(&v.trim_matches(['"', '\'']).rsplit('/').next().unwrap_or("")));
        }
        true
    };
    // 지금 구역이 셸인가(None = 구역 밖)
    let mut inside: Option<bool> = None;
    let mut out = String::with_capacity(src.len());
    for line in src.split_inclusive('\n') {
        let header = match word(line).as_str() {
            "%pre" | "%pre-install" | "%post" | "%onerror" | "%traceback" => Some(runs_shell(line)),
            "%packages" | "%addon" | "%anaconda" => Some(false),
            _ => None,
        };
        let keep = match inside {
            None => {
                inside = header;
                false
            }
            Some(_) if word(line) == "%end" => {
                inside = None;
                false
            }
            Some(_) if !has_end && header.is_some() => {
                inside = header;
                false
            }
            Some(shell) => shell,
        };
        if keep {
            out.push_str(line);
        } else {
            out.extend(line.bytes().map(|b| if b == b'\n' || b == b'\r' { b as char } else { ' ' }));
        }
    }
    out
}

pub fn extract(w: &mut Worker, specs: &[Spec], lang: usize, src: &str, line0: u32, depth: u8) -> Result<Facts, String> {
    let spec = &specs[lang];
    let blanked = if spec.conf.blank_macro_before_template {
        blank_macro_before_template(src)
    } else if spec.conf.fix_quotes {
        fix_quotes(src)
    } else if spec.conf.kickstart_sections {
        Some(kickstart_shell(src))
    } else {
        None
    };
    let src = blanked.as_deref().unwrap_or(src);
    let compiled = spec.compiled(specs)?;
    let language = spec.language.as_ref().ok_or("문법 없음")?;
    w.parser.set_language(language).map_err(|e| format!("{}: {e}", spec.id))?;
    #[cfg(test)]
    if depth > 0 && w.expire_embedded {
        w.deadline = Some(Due::after(Duration::ZERO));
    }
    let tree = w.parse(src).ok_or_else(|| format!("{}: 읽기 실패", spec.id))?;
    let root = tree.root_node();
    // 못 읽은 자리가 하나도 없으면 in_error 는 늘 거짓이다 — parent() 는 뿌리부터 내려오므로 부름 · 정의마다 부르면 읽기 시간의 한 덩이가 된다
    let clean = !root.has_error();
    let seps = spec.seps();
    let ident = spec.conf.ident.as_str();
    let keep = if spec.conf.keep_ends { ident } else { "" };
    let join = spec.conf.join.as_str();
    let nq = |t: &str| normalize_qual(t, &seps, ident);
    let mut facts = Facts { parts: Vec::new(), errors: count_errors(root), manifest: None, gwt: None, alias: None, skipped: None, path_only: false, unread: false };

    struct RawDef {
        kind: Kind,
        segs: Vec<String>,
        line: u32,
        end: u32,
        range: (usize, usize),
        bases: Vec<String>,
        bases_full: Vec<String>,
        selfname: Option<String>,
        arity: Option<(u16, u16)>,
        broken: bool,
        renaming: Option<String>,
        ret: Option<String>,
        single: bool,
        twin: bool,
        listed: bool,
        blk: Option<String>,
        /// Ruby(single_scope): 훅(`inherited` 등) 몸이 끼우는 모듈들 — `ruby_hook_inserts`
        hook: Option<String>,
        /// `@def.value` · `@def.held` 의 처음 값(`@from`)을 본 답 — 가져온 이름을 다 모은 뒤에 종류를 정한다
        holds: values::Holds,
        /// 이름 노드의 자리(@def 로 읽은 것만)
        at: usize,
    }
    /// 글로 읽은, 나열만 하는 이름 — 함수 밖의 것임을 읽은 쪽이 이미 보았다(listed)
    fn written((kind, name, range): values::Written, src: &str, starts: &sv::Lines, line0: u32) -> RawDef {
        let line = starts.of(name.0) + line0;
        let holds = if kind == Kind::Held { values::Holds::Function } else { values::Holds::Value };
        RawDef { kind, segs: vec![src[name.0..name.1].to_string()], line, end: (starts.of(range.1) + line0).max(line), range, bases: Vec::new(), bases_full: Vec::new(), selfname: None, arity: None, broken: false, renaming: None, ret: None, single: false, twin: false, listed: true, blk: None, hook: None, holds, at: usize::MAX }
    }
    struct RawCall {
        name: String,
        recv: Option<String>,
        line: u32,
        new: bool,
        at: usize,
        value: bool,
        typed: bool,
        called: bool,
        arity: Option<u16>,
        broken: bool,
        /// 부름 노드(@call · @new)의 범위와, 받는 쪽 노드(@recv)의 범위 — 받는 쪽이 다른 부름 식인지 가리는 데
        span: (usize, usize),
        recv_span: Option<(usize, usize)>,
        /// prove: 받는 쪽 없는 부름의 이름이 한정 이름의 끝 조각이면(PHP `new \A\B`) 그 한정 이름의 범위
        full: Option<(usize, usize)>,
        body: bool,
        inst: bool,
        twin: bool,
        /// 받는 쪽이 변수 꼴이다 — var_sigil 언어(PHP)에서는 받는 쪽 글이 그 글자(`$`)로 시작할 때만(`A::m()` 의 A 가 아니라 `$a->m()`)
        var_recv: bool,
        /// Ruby(single_scope): 받는 쪽이 `Foo.new(…)` · `A::B.new` 식 그 자체다 — 그 타입 글(점으로 맞춤)
        made_new: Option<String>,
        /// Ruby(single_scope): 받는 쪽이 인스턴스 변수 `@x` 면 누구의 것인가(ruby_ivar_scope)와 이름
        ivar: Option<((usize, bool), String)>,
        /// 받는 쪽이 값 글자면 그 타입 이름(Conf.literal_types)
        lit: Option<String>,
        /// Ruby(single_scope): 블록 DSL 안의 받는 쪽 없는 부름 — `Foo|Base`(Call.made 에 앞 이름공간을 붙여 담는다)
        dsl: Option<String>,
    }
    let mut defs: Vec<RawDef> = Vec::new();
    let mut list_only: Vec<RawDef> = Vec::new();
    // Call::not_a_call 을 가리는 것 — 정의 이름 노드의 자리, @nocall 노드의 범위
    let mut def_names: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut nocall: Vec<(usize, usize)> = Vec::new();
    // Call::eager 를 가리는 것 — @eager 노드의 범위(이름을 달면 앞 줄에서 `:=` 로 먼저 정한 이름일 때만)
    let mut eager: Vec<(usize, usize)> = Vec::new();
    let mut eager_if: Vec<(String, usize, usize)> = Vec::new();
    // Call::unsure 를 가리는 것 — @unsure 노드의 범위
    let mut unsure: Vec<(usize, usize)> = Vec::new();
    let mut holders: Vec<Holder> = Vec::new();
    let mut calls: Vec<RawCall> = Vec::new();
    let mut imports: Vec<Import> = Vec::new();
    /// lang.json join — 한 @import 노드에 모인 조각들
    #[derive(Default)]
    struct JoinImport<'t> {
        at: usize,
        line: u32,
        paths: Vec<Node<'t>>,
        modules: Vec<Node<'t>>,
        alias: Option<Node<'t>>,
        items: Vec<String>,
        renamed: Vec<(String, String)>,
        open: bool,
        export: bool,
        tail: bool,
        lazy: Lazy,
        arm: Arm,
    }
    // 처음 본 차례(질의가 낸 차례)로 담고, 노드 → 자리는 표로 — HashMap 을 도는 차례는 실행마다 달라 시작 자리가 같은 둘의 차례가 흔들린다
    let mut joined: Vec<JoinImport> = Vec::new();
    let mut joined_at: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut embeds: Vec<(usize, String, u32, bool)> = Vec::new(); // 끝 = 화면 글에 이름을 빌려준다(page_scripts)
    let mut page: Vec<(crate::markup::Bit, usize, usize)> = Vec::new();
    // 화면 글이 묶은 이름 · 식이 스크립트의 가져온 이름을 보는가(page_setup)
    let mut page_names: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut page_sees = spec.conf.page_setup.is_empty();
    let mut package: Option<String> = None;
    let mut bind: Option<String> = None;
    let mut vars: Vec<(String, String)> = Vec::new();
    // 값 이름(@value): (spec.key 로 고친 이름, 이름 노드 자리)
    let mut values: Vec<(String, usize)> = Vec::new();
    // var_scopes: (변수 이름 열쇠, 이름 자리, 적어 둔 타입)
    let scoped = !spec.conf.var_scopes.is_empty();
    let mut torn_at: Vec<usize> = Vec::new(); // torn_class: 되찾은 클래스의 머리 자리
    // hide_scopes
    let mut hidden: Vec<Hiding> = Vec::new();
    let mut decls: Vec<(String, usize, Option<String>)> = Vec::new();
    // 만든 값 대입(new_assign): 변수 이름을 정하는 자리 (열쇠 이름, 자리, 파일 맨 위에서 정한 것으로 셀 것인가), 그 가운데 만든 값 대입의 (자리 → 만든 타입 글)
    let mut bounds: Vec<(String, usize, bool)> = Vec::new();
    let mut made_at: std::collections::HashMap<usize, String> = std::collections::HashMap::new();
    let mut made_none: std::collections::HashSet<usize> = std::collections::HashSet::new();
    // Ruby(single_scope): 만든 값 대입이 든 가장 안쪽 변수 이름공간(블록 · def · class · module · 맨 위)의 자리 — 지역 변수는 그 안에서만 보인다
    let mut made_scope: std::collections::HashMap<usize, (usize, usize)> = std::collections::HashMap::new();
    // 가져오기 (차례, 노드 자리)와 타입 자리라 빼는 가져오기 노드의 자리(@import.type)
    let mut import_at: Vec<(usize, usize)> = Vec::new();
    let mut type_only: Vec<usize> = Vec::new();
    // 타입만 가져오는 문장의 자리(@import.use) — 가져오기는 두고 표시만 한다
    let mut type_stmts: Vec<usize> = Vec::new();
    let mut file_class: Option<String> = None;
    let mut rebinds: Vec<(String, u32, bool)> = Vec::new();
    let mut requires: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    // 전역에 내놓는 이름(@global)
    let mut globals: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    // 필드 타입(field_types): 필드에 쓰는 자리 (이름 노드 자리, 열쇠 이름, 적은 타입 글 — None = 타입을 모르는 자리)
    let mut field_events: Vec<(usize, String, Option<String>)> = Vec::new();
    // 다시 내보내는 칸(@forward): 쓰는 자리 글 → 자리마다 넣은 것(모르면 None)
    let mut forwards: std::collections::BTreeMap<String, std::collections::BTreeMap<usize, Option<String>>> = std::collections::BTreeMap::new();
    // Ruby(single_scope): 인스턴스 변수에 쓰는 자리 — (누구의 것인가, 이름) → 넣은 타입(빈 글 = 모름). nil 은 세지 않는다. 다른 객체에 쓰는 것(`x.instance_variable_set`)은 파일에서 그 이름을 모두 모름으로
    let mut ivars: std::collections::HashMap<((usize, bool), String), std::collections::BTreeMap<usize, String>> = std::collections::HashMap::new();
    let mut ivar_out: std::collections::HashSet<String> = std::collections::HashSet::new();
    // 타입으로 증명하기(prove)
    let prove = spec.conf.prove.as_ref();
    let mut bag = typed::Bag::default();

    // 윗선이 있으면 나무를 펴고 질의를 푸는 것도 지켜본다 — 끊긴 질의는 오류 없이 반복만 끝나 아래에서 표시를 본다. tick 은 matches 보다 오래 산다
    let (deadline, cursor, over) = (w.deadline, &mut w.cursor, &mut w.over);
    let flat = if prove.is_some() || matches!(compiled.engine, Engine::Own(_)) { matcher::flatten(root, || watch(deadline, over).is_break()).unwrap_or_default() } else { Vec::new() };
    let own = match &compiled.engine {
        Engine::Own(m) => m.run(&flat, src.as_bytes(), || watch(deadline, over).is_break()),
        Engine::TreeSitter(_) => Default::default(),
    };
    let mut own = own.iter();
    let mut tick = |_: &QueryCursorState| watch(deadline, over);
    let mut matches = match (&compiled.engine, deadline) {
        (Engine::Own(_), _) => None,
        (Engine::TreeSitter(q), None) => Some(cursor.matches(q, root, src.as_bytes())),
        (Engine::TreeSitter(q), Some(_)) => Some(cursor.matches_with_options(q, root, src.as_bytes(), QueryCursorOptions::new().progress_callback(&mut tick))),
    };
    let mut captures: Vec<(Role, Node)> = Vec::new();
    // `@def.value` · `@def.held` 가 지역 값인지 볼 문장 몸들 — 처음 물을 때 한 번 모은다
    let (value_in, held_in) = (std::cell::OnceCell::new(), std::cell::OnceCell::new());
    loop {
        captures.clear();
        match &mut matches {
            Some(ms) => match ms.next() {
                Some(m) if !compiled.fits(m) => continue,
                Some(m) => captures.extend(m.captures.iter().map(|c| (compiled.roles[c.index as usize], c.node))),
                None => break,
            },
            None => match own.next() {
                Some((_, caps)) => captures.extend(caps.iter().map(|c| (compiled.roles[usize::from(c.0)], flat[c.1 as usize].node))),
                None => break,
            },
        }
        let mut role: Option<(Role, Node)> = None;
        let (mut name, mut recv, mut alias) = (None, None, None);
        let (mut path, mut module): (Vec<Node>, Vec<Node>) = (Vec::new(), Vec::new());
        let mut recv_type = false;
        let mut items = Vec::new();
        let mut item_names = Vec::new();
        let mut bases = Vec::new();
        let mut base_ext = Vec::new();
        let mut base_iface = Vec::new();
        let (mut owner, mut open, mut selfname, mut vtype, mut from) = (None, false, None, None, None);
        let mut rettype: Option<Node> = None;
        let (mut args, mut extra, mut num): (Vec<Node>, u16, Option<Node>) = (Vec::new(), 0, None);
        let (mut export, mut tail, mut renaming, mut renamed_to) = (false, false, false, None);
        let (mut single, mut body, mut twin, mut private, mut listed, mut outer) = (false, false, false, false, false, false);
        for &(r, at) in &captures {
            match r {
                Role::Def(_) | Role::Scope | Role::Package | Role::Bind | Role::Call | Role::New | Role::Import | Role::ImportLate | Role::ImportType | Role::ImportUse | Role::Var | Role::Made | Role::Field | Role::FieldBound | Role::Bound | Role::BoundFile | Role::Value | Role::Hide | Role::HideOut | Role::Rebind | Role::Forward | Role::Global | Role::NoCall | Role::Eager | Role::Unsure | Role::Local | Role::Member | Role::TypeParam | Role::Blur | Role::Clear | Role::Embed(_) | Role::Page(_) => {
                    if role.is_none() {
                        role = Some((r, at));
                    }
                }
                Role::Name => name = Some(at),
                Role::Recv => recv = Some(at),
                Role::RecvType => {
                    recv = Some(at);
                    recv_type = true;
                }
                Role::Path => path.push(at),
                Role::Module => module.push(at),
                Role::Alias => alias = Some(at),
                Role::Item => items.push(at),
                Role::ItemName => item_names.push(at),
                Role::Base => bases.push(at),
                Role::BaseExtend => base_ext.push(at),
                Role::BaseIface => base_iface.push(at),
                Role::Owner => owner = Some(at),
                Role::Open => open = true,
                Role::Export => export = true,
                Role::Tail => tail = true,
                Role::Renaming => renaming = true,
                Role::Single => single = true,
                Role::Body => body = true,
                Role::Twin => twin = true,
                Role::Private => private = true,
                Role::Listed => listed = true,
                Role::Outer => outer = true,
                Role::Renamed => renamed_to = Some(at),
                Role::SelfName => selfname = Some(at),
                Role::Type => vtype = Some(at),
                Role::Ret => rettype = Some(at),
                Role::From => from = Some(at),
                Role::Args => args.push(at),
                Role::Arg => extra += 1,
                Role::Arity => num = Some(at),
                Role::Ignore => {}
            }
        }
        let Some((r, node)) = role else { continue };
        if prove.is_some_and(|p| p.types == "swift") {
            match r {
                Role::Def(k) if k.callable() => rettype = rettype.or_else(|| typed::arrow_ret(node)),
                Role::Call => args.extend(typed::trailing(node)),
                _ => {}
            }
        }
        let not_args = !spec.conf.arity.not_under.is_empty() && node.parent().is_some_and(|p| spec.conf.arity.not_under.iter().any(|k| k == p.kind()));
        let arity = if not_args { None } else { arity_of(&args, extra, num, name, src, &spec.conf.arity, matches!(r, Role::Def(_))) };
        match r {
            Role::Def(kind) => {
                let Some(n) = name.and_then(|n| if kind.list_only() { values::declared(n) } else { Some(n) }) else { continue };
                if outer && !lisp::outermost(node, src) {
                    continue;
                }
                if kind.list_only() {
                    // 문장 몸 안의 것은 지역 값이다 — 나열할 것을 짓기 전에 거른다(지역 대입이 맨 위 것보다 훨씬 많다)
                    let (seen, kinds) = if kind == Kind::Held { (&held_in, &spec.conf.func_values.block) } else { (&value_in, &spec.conf.value_block) };
                    let local = kind != Kind::Alias && !listed && !spec.conf.value_static && !kinds.is_empty();
                    if local && values::inside(seen.get_or_init(|| values::blocks(root, kinds, &Default::default())), node.start_byte()) {
                        continue;
                    }
                } else {
                    def_names.insert(n.start_byte());
                }
                let name_text = text(n, src);
                // `alias ll='ls -l'` 은 낱말 하나고 `@type t(a) :: …` 은 부름 꼴이다 — 이름은 그 앞
                let name_text = if kind.list_only() { name_text.split(['=', '(']).next().unwrap_or(name_text) } else { name_text };
                // `attr_reader :a` · `alias_method :a, :b` 의 기호 `:a` 가 이름이다
                let name_text = if n.kind() == "simple_symbol" { name_text.strip_prefix(':').unwrap_or(name_text) } else { name_text };
                let Some(mut q) = nq(&unquote_but(name_text, keep)) else { continue };
                if let Some(o) = owner.and_then(|o| nq(text(o, src))) {
                    q = format!("{o}.{q}");
                }
                let bases_of = bases;
                let mut bases_full: Vec<String> = bases_of
                    .iter()
                    .filter_map(|b| {
                        let t = text(*b, src);
                        if spec.conf.base_unquote && t.starts_with(['"', '\'']) {
                            nq(&unquote(t))
                        } else {
                            nq(t)
                        }
                    })
                    .collect();
                // `extend X` 한 모듈은 bases 에는 그대로 들고, bases_full 에는 `extend:` 를 앞에 붙여 구별한다
                let ext_full: Vec<String> = base_ext.iter().filter_map(|b| nq(text(*b, src))).collect();
                let iface_full: Vec<String> = base_iface.iter().filter_map(|b| nq(text(*b, src))).collect();
                let bases: Vec<String> = bases_full.iter().chain(ext_full.iter()).chain(iface_full.iter()).map(|b| b.rsplit('.').next().unwrap_or(b).to_string()).collect();
                bases_full.extend(ext_full.into_iter().map(|e| format!("extend:{e}")));
                bases_full.extend(iface_full.into_iter().map(|e| format!("iface:{e}")));
                // Ruby: 어느 이름이 부모 클래스이고 섞은 모듈이 몇째인지 — `super:이름` · `mix:차례:이름`(resolve inst_walk). 이름 그대로도 따로 들어 있다
                if spec.conf.single_scope && kind.holds() {
                    bases_full.extend(ruby_base_marks(node, &bases_of, src));
                }
                if private {
                    bases_full.push(PRIVATE.into());
                }
                // C# `Foo` 와 `Foo<T>` 는 다른 타입인데 부모 이름에서는 타입 인자를 떼어 냈다
                if prove.is_some_and(|r| r.types == "dotnet") {
                    let this_param = typed::this_param(&args, src, &spec.conf);
                    let args: Vec<String> = bases_of.iter().map(|b| text(*b, src)).filter(|t| t.ends_with('>')).filter_map(&nq).map(|b| format!("generic:{b}")).collect();
                    bases_full.extend(args);
                    bases_full.extend(this_param);
                }
                if spec.conf.class_first && kind.callable() {
                    bases_full.extend(signature(&args, src));
                }
                if kind.holds() && node.id() == root.id() {
                    file_class.get_or_insert_with(|| q.rsplit('.').next().unwrap_or(&q).to_string());
                }
                let selfname = selfname.map(|s| text(s, src).to_string());
                let head = src.get(node.start_byte()..n.start_byte()).unwrap_or("");
                let arity = arity.map(|(lo, hi)| if spec.conf.arity.inherit.iter().any(|w| head.split_whitespace().any(|x| x == w)) { (0, hi) } else { (lo, hi) });
                let line = row(n, line0);
                // torn_class: 되찾은 클래스는 머리부터다 — 그 앞의 클래스 · 꾸러미 줄까지 제 몸으로 삼지 않게
                let torn = spec.conf.torn_class && kind.holds() && node.is_error();
                let start = if torn { n.start_byte() } else { node.start_byte() };
                let raw = RawDef { kind, segs: q.split('.').map(String::from).collect(), line, end: end_row(node, line0).max(line), range: (start, node.end_byte()), bases, bases_full, selfname, arity, broken: !clean && in_error(n), renaming: renaming.then(|| renamed_to.map_or_else(String::new, |t| unquote_but(text(t, src), keep))), ret: rettype.and_then(|t| if prove.is_some() { typed::type_text(text(t, src), &spec.conf) } else { ret_name(t, node, src) }), single, twin, listed, blk: if spec.conf.single_scope && single && text(n, src) == "new" { ruby_block_eval(node, src) } else { None }, hook: if spec.conf.single_scope && matches!(text(n, src), "inherited" | "included" | "extended" | "prepended") { ruby_hook_inserts(node, src) } else { None }, holds: match from {
                        Some(v) if kind.list_only() => values::holds(n, v, src, &spec.conf.func_values),
                        // 값 없이 단 `@def.held` 는 패턴이 이미 함수임을 보였다(Ruby `H = lambda { … }`)
                        None if kind == Kind::Held => values::Holds::Function,
                        _ => values::Holds::Value,
                    }, at: n.start_byte() };
                if torn {
                    torn_at.push(start);
                }
                // 찾기에만 나열하는 type · enum · 값의 이름은 풀이가 못 보게 따로 둔다
                if raw.kind.list_only() || (raw.listed && raw.kind == Kind::Type) {
                    list_only.push(raw);
                } else {
                    defs.push(raw);
                }
            }
            Role::Scope => {
                let Some(n) = name else { continue };
                let Some(q) = nq(text(n, src)) else { continue };
                holders.push(Holder { range: (node.start_byte(), node.end_byte()), segs: q.split('.').map(String::from).collect(), class_like: true, twin: false });
            }
            Role::Package => {
                if package.is_none() {
                    package = name.and_then(|n| nq(&unquote(text(n, src))));
                }
            }
            Role::Bind => {
                if bind.is_none() {
                    bind = name.and_then(|n| nq(&unquote(text(n, src))));
                }
            }
            Role::Call | Role::New => {
                let Some(n) = name else { continue };
                let nm = unquote_but(text(n, src), keep);
                // 이름 자리에 한정어가 붙어 오면(A::f) 마지막 조각이 이름, 앞은 받는 쪽
                let Some(q) = nq(&nm) else { continue };
                let (head, last) = match q.rsplit_once('.') {
                    Some((h, l)) => (Some(h.to_string()), l.to_string()),
                    None => (None, q),
                };
                // Ruby: `Foo.x = 1` 은 읽기 메서드 `x` 가 아니라 쓰기 메서드 `x=` 의 부름이다(`def x=(v)` 는 이름이 `x=`) — attr_reader 가 정의가 된 뒤 읽기 정의로 잘못 잇지 않게.
                // `+=` · `||=` 는 읽기도 하니 그대로 둔다. attr_accessor · attr_writer 의 쓰기 메서드는 정의로 읽지 않아 이 부름은 줄이 없다(예전과 같다)
                let last = if spec.conf.single_scope && node.parent().is_some_and(|p| p.kind() == "assignment" && p.child_by_field_name("left").is_some_and(|l| l.id() == node.id())) { format!("{last}=") } else { last };
                // 받는 쪽이 빈 부름(`super()` · `Foo()`)이면 그 이름으로 본다(called)
                let mut called = false;
                let rv = match recv {
                    Some(rn) => {
                        let t = text(rn, src);
                        // 글자 · 숫자 · 목록 같은 값의 메서드("a".format(), [1].map())는 저장소 안 정의가 아니다
                        if t.starts_with(['"', '\'', '`', '[', '{']) || t.starts_with(|c: char| c.is_ascii_digit()) {
                            continue;
                        }
                        let t = match t.strip_suffix("()") {
                            Some(t) => {
                                called = true;
                                t
                            }
                            None => t,
                        };
                        Some(nq(t).unwrap_or_else(|| "?".into()))
                    }
                    None => head,
                };
                let how = if spec.conf.single_scope && r != Role::New && !body && !recv_type && rv.is_none() { in_instance_method(node, src) } else { None };
                let inst = how.is_some();
                // 시험 블록 속 부름은 `&` 로 표시해 따로 센다(inst-block)
                let dsl = if how == Some(true) { Some("&".to_string()) } else if spec.conf.single_scope && r != Role::New && !recv_type && !body && rv.is_none() { ruby_block_dsl(node, src) } else { None };
                calls.push(RawCall { name: last, recv: rv, line: row(n, line0), new: r == Role::New, at: n.start_byte(), value: recv.is_some() && !recv_type, typed: recv_type, called, arity: arity.map(|(_, hi)| hi), broken: !clean && (in_error(n) || n.has_error() || recv.is_some_and(|rn| rn.has_error() || in_error(rn))), span: (node.start_byte(), node.end_byte()), recv_span: recv.map(|rn| prove.map_or(rn, |r| typed::inner(typed::whole(rn), &r.through))).map(|rn| (rn.start_byte(), rn.end_byte())), full: prove.filter(|_| recv.is_none()).map(|_| typed::whole(n)).filter(|w| w.id() != n.id()).map(|w| (w.start_byte(), w.end_byte())), body, inst, twin, var_recv: spec.conf.var_sigil.is_empty() || recv.is_some_and(|rn| text(rn, src).trim_start().starts_with(spec.conf.var_sigil.as_str())), made_new: if spec.conf.single_scope && r != Role::New && !recv_type { recv.and_then(|rn| ruby_new_type(rn, src)) } else { None }, dsl, ivar: recv.filter(|rn| spec.conf.single_scope && rn.kind() == "instance_variable").and_then(|rn| Some((ruby_ivar_scope(rn, src, true)?, text(rn, src).to_string()))), lit: recv.and_then(|rn| spec.conf.literal_types.get(rn.kind()).cloned()) });
            }
            Role::ImportType => type_only.push(node.start_byte()),
            Role::ImportUse => type_stmts.push(node.start_byte()),
            Role::ImportLate if !called_late(node, src) => {
                if spec.conf.qual_proof && node.parent().is_some_and(|p| p.kind() != "variable_declarator") {
                    // 상대 경로만 — 별칭(tsconfig)으로 적은 것은 설정이 바뀌면 답이 달라지는데 그것을 아는 것은 가져오기 줄뿐이다
                    requires.extend(path.iter().map(|n| unquote(text(*n, src))).filter(|p| p.starts_with('.')));
                }
            }
            Role::Import | Role::ImportLate => {
                let item_text = |i: &Node| Some(unquote_but(text(*i, src), keep)).and_then(|t| nq(&t).or(Some(t))).filter(|s| !s.is_empty());
                let mut item_texts: Vec<String> = items.iter().filter_map(item_text).collect();
                // @item.name 이 @item 과 수가 같으면 짝지어 바꿔 묶은 이름으로(이름이 같으면 뺀다)
                let mut renamed: Vec<(String, String)> = if item_names.len() == items.len() {
                    items.iter().zip(&item_names).filter_map(|(i, n)| Some((item_text(i)?, item_text(n)?))).filter(|(l, r)| l != r).collect()
                } else {
                    Vec::new()
                };
                for (_, r) in renamed.iter_mut().filter(|(_, r)| spec.conf.es_exports && r == "default") {
                    *r = DEFAULT.into();
                }
                // `import * as x` — 별칭의 진짜 이름 자리에 "*"
                if let (Some(a), [], [n]) = (alias, &items[..], &item_names[..]) {
                    renamed.push((unquote(text(a, src)), text(*n, src).to_string()));
                }
                // join 이 있으면 같은 @import 노드를 잡은 매치들(조각마다 한 매치)을 하나로 모은다 — 잇기는 끝에서
                if !join.is_empty() {
                    let i = *joined_at.entry(node.id()).or_insert_with(|| {
                        joined.push(JoinImport { at: node.start_byte(), line: row(node, line0), lazy: lazy_at(node, src, &spec.conf.module), arm: arm_at(node, src, &spec.conf.module), ..Default::default() });
                        joined.len() - 1
                    });
                    let e = &mut joined[i];
                    e.paths.extend(path);
                    e.modules.extend(module);
                    if alias.is_some() {
                        e.alias = alias;
                    }
                    e.items.append(&mut item_texts);
                    e.renamed.append(&mut renamed);
                    e.open |= open;
                    e.export |= export;
                    e.tail |= tail;
                    continue;
                }
                let imp = Import {
                    line: row(node, line0),
                    path: path.last().map(|p| unquote(text(*p, src))).filter(|s| !s.is_empty()),
                    module: module.last().map(|p| unquote(text(*p, src))).filter(|s| !s.is_empty()),
                    alias: alias.map(|a| unquote_but(text(a, src), keep)).filter(|s| !s.is_empty()),
                    items: {
                        if open {
                            item_texts.push("*".into());
                        }
                        item_texts
                    },
                    renamed,
                    export,
                    tail,
                    lazy: lazy_at(node, src, &spec.conf.module),
                    arm: arm_at(node, src, &spec.conf.module),
                    types: false, // 아래에서 (type_stmts)
                };
                if imp.path.is_some() || imp.module.is_some() {
                    import_at.push((imports.len(), node.start_byte()));
                    imports.push(imp);
                }
            }
            Role::Var => {
                if let (Some(n), Some(t)) = (name, vtype) {
                    if let Some(q) = nq(text(t, src)) {
                        // type_imports 면 적어 둔 한정 이름 그대로(org.x.Step) — 가져온 짧은 이름과 가린다. 아니면 끝 이름
                        let ty = if spec.conf.type_imports { q.as_str() } else { q.rsplit('.').next().unwrap_or(&q) };
                        let ty = ty.trim_end_matches("[]").to_string();
                        if !ty.is_empty() {
                            // `$` · `@` 가 이름 글자인 언어(CFML `$x`)는 받는 쪽 글에 남으므로 변수 이름에서도 떼지 않는다
                            let var = text(n, src).trim_start_matches(|c: char| matches!(c, '$' | '@') && !ident.contains(c)).to_string();
                            // `var x = new Foo()` 는 타입 자리의 `var` 와 만든 타입이 둘 다 온다 — `var` 는 타입이 아니다
                            if scoped && ty != "var" {
                                decls.push((spec.key(&var), n.start_byte(), Some(ty.clone())));
                            }
                            vars.push((var, ty));
                        }
                    }
                }
            }
            Role::Made if spec.conf.new_assign => {
                if let (Some(n), None, true) = (name, vtype, spec.conf.new_assign_wide) {
                    // 값이 없는 선언 · null — 타입을 정하지 않는 자리
                    made_none.insert(n.start_byte());
                }
                if let (Some(n), Some(t)) = (name, vtype) {
                    let (var, ty) = (spec.key(bare_var(text(n, src), &spec.conf.var_sigil)), spec.conf.literal_types.get(t.kind()).map_or_else(|| text(t, src).trim(), String::as_str));
                    // Ruby: `A::B.new` 의 한정어는 `::` — 점으로 맞추고 조각 수는 따로 두지 않는다(맨 앞 `::` 는 타입을 모르는 정함으로 둔다)
                    let ruby_ty = spec.conf.single_scope.then(|| ty.replace("::", "."));
                    let ty = ruby_ty.as_deref().unwrap_or(ty);
                    let segs: Vec<&str> = ty.split('.').collect();
                    // 이름 하나 · `m.Foo` 꼴만 — 그 밖(`a?.b` · `f()[0]` · 셋 넘는 조각)은 타입을 모르는 정함이다
                    let plain = (1..=if ruby_ty.is_some() { 8 } else { 2 }).contains(&segs.len()) && segs.iter().all(|g| !g.is_empty() && g.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$')));
                    if !var.is_empty() {
                        bounds.push((var, n.start_byte(), false));
                        if plain {
                            made_at.insert(n.start_byte(), ty.to_string());
                            if ruby_ty.is_some() {
                                made_scope.insert(n.start_byte(), ruby_scope_range(node));
                            } else if let Some(r) = block_range(n) {
                                made_scope.insert(n.start_byte(), r);
                            }
                        }
                    }
                }
            }
            Role::Field | Role::FieldBound if spec.conf.single_scope => {
                let Some(n) = name else { continue };
                let k = text(n, src);
                if let Some(sym) = k.strip_prefix(':') {
                    // attr_writer :x · instance_variable_set(:@x, …) — 밖에서도 넣을 수 있다
                    ivar_out.insert(format!("@{}", sym.trim_start_matches('@')));
                } else if let Some(at) = ruby_ivar_scope(n, src, false) {
                    let slot = ivars.entry((at, k.to_string())).or_default();
                    // 같은 자리를 두 패턴이 잡는다 — 타입을 적은 쪽(@field)이 남는다
                    match vtype {
                        Some(t) => *slot.entry(n.start_byte()).or_default() = text(t, src).replace("::", "."),
                        None => {
                            slot.entry(n.start_byte()).or_default();
                        }
                    }
                }
            }
            Role::Field | Role::FieldBound if spec.conf.field_types => {
                if let Some(n) = name {
                    let key = spec.key(text(n, src).trim());
                    let ty = if r == Role::Field { vtype.map(|t| spec.conf.literal_types.get(t.kind()).cloned().unwrap_or_else(|| text(t, src).trim().to_string())) } else { None };
                    // 이름 하나 · `m.Foo` 꼴만 — 그 밖은 타입을 모르는 자리다
                    let plain = |t: &str| {
                        let segs: Vec<&str> = t.split('.').collect();
                        (1..=2).contains(&segs.len()) && segs.iter().all(|g| !g.is_empty() && g.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$')))
                    };
                    if !key.is_empty() {
                        field_events.push((n.start_byte(), key, ty.filter(|t| plain(t))));
                    }
                }
            }
            Role::Bound | Role::BoundFile if spec.conf.new_assign => {
                // 가리키는 노드 안에서 이름을 정할 수 있는 잎을 모두 적는다 — 구조 풀기 · 매개변수 목록 · 왼쪽 변. 속성 · 아래첨자 · 부름 속은 이름을 정하는 자리가 아니다
                let file_wide = r == Role::BoundFile;
                let mut stack = vec![node];
                let mut seen = 0usize;
                while let Some(n) = stack.pop() {
                    seen += 1;
                    if seen > 4096 {
                        break;
                    }
                    match n.kind() {
                        "attribute" | "member_expression" | "subscript" | "subscript_expression" | "call" | "call_expression" | "string" | "string_literal" | "template_string" | "member_access_expression" | "nullsafe_member_access_expression" | "scoped_property_access_expression" | "member_call_expression" | "function_call_expression" | "navigation_expression" | "message_expression" | "field_expression" | "encapsed_string" | "selector" => {}
                        "identifier" | "shorthand_property_identifier_pattern" | "shorthand_property_identifier" | "shorthand_field_identifier" | "simple_identifier" | "variable_name" => {
                            let t = bare_var(text(n, src), &spec.conf.var_sigil);
                            if !t.is_empty() {
                                bounds.push((spec.key(t), n.start_byte(), file_wide));
                            }
                        }
                        _ => {
                            for i in 0..n.child_count() {
                                if let Some(c) = n.child(i as u32) {
                                    stack.push(c);
                                }
                            }
                        }
                    }
                }
            }
            Role::Hide => hidden.extend(name.map(|n| Hiding { name: spec.key(text(n, src).trim()), at: n.start_byte(), from: node.end_byte(), sure: true, out: false })),
            Role::HideOut => hidden.extend(name.map(|n| Hiding { name: spec.key(text(n, src).trim()), at: n.start_byte(), from: node.end_byte(), sure: true, out: true })),
            Role::Value => {
                if let Some(n) = name {
                    let t = text(n, src).trim();
                    if !t.is_empty() {
                        values.push((spec.key(t), n.start_byte()));
                        if !spec.conf.hide_scopes.is_empty() {
                            // 넣는 값 안에서는 아직 보이지 않는다(`x <- x(1)`). `x <<- f` 는 바깥에서 정한 이름에 넣는 것이라 파일 어디서나 보이는 것으로 친다
                            let outer = node.child_by_field_name("operator").is_some_and(|o| text(o, src) == "<<-");
                            hidden.push(Hiding { name: spec.key(t), at: if outer { usize::MAX } else { n.start_byte() }, from: if outer { 0 } else { node.end_byte() }, sure: false, out: false });
                        }
                        if scoped {
                            // @var 가 잡지 않는 꼴(배열 · 기본 타입 · catch)도 적힌 타입이 있으면 그것
                            let ty = written_type(n, src).map(|w| {
                                let q = nq(&w).unwrap_or_else(|| w.clone());
                                if spec.conf.type_imports || w == "[]" { q } else { q.rsplit('.').next().unwrap_or(&q).to_string() }
                            });
                            decls.push((spec.key(t), n.start_byte(), ty));
                        }
                    }
                }
            }
            Role::Local | Role::Member => {
                let Some(rule) = prove else { continue };
                let written = vtype.and_then(|t| typed::type_text(text(t, src), &spec.conf)).map(typed::Seen::Type);
                let value = from.map(|v| typed::inner(v, &rule.through));
                // 타입을 적었는데 못 읽는 꼴이면 값도 보지 않는다(적은 타입이 값의 타입보다 앞선다)
                let seen = match (vtype, written, value) {
                    (_, Some(w), _) => w,
                    (None, None, Some(v)) if node.kind().starts_with("for_") => typed::Seen::Each(v.start_byte(), v.end_byte()),
                    (None, None, Some(v)) => typed::Seen::Value(v.start_byte(), v.end_byte()),
                    _ => typed::Seen::Unknown,
                };
                let Some(n) = name else {
                    // 구조 풀기 · 패턴 — 안의 이름 모두 모르는 것으로
                    let mut found = Vec::new();
                    typed::leaves(node, src, &spec.conf.var_sigil, &mut found);
                    for (t, at) in found {
                        match r {
                            Role::Member => bag.members.push((at, t, typed::Seen::Unknown)),
                            _ => bag.locals.push((t, at, at, typed::Seen::Unknown)),
                        }
                    }
                    continue;
                };
                let nm = bare_var(text(n, src), &spec.conf.var_sigil).to_string();
                if nm.is_empty() {
                    continue;
                }
                if r == Role::Member {
                    // Zig: 필드(`값.x`)와 묶음 안의 const(`타입.x` · 맨 이름)는 쓰는 자리가 다르다 — 필드 이름 앞에 `.` 을 붙여 가른다. 묶음 정의는 정의로 이미 잡혔다
                    if rule.types == "zig" {
                        if !from.is_some_and(|v| chain::container(text(v, src))) {
                            bag.members.push((n.start_byte(), if node.kind() == "container_field" { format!(".{nm}") } else { nm }, seen));
                        }
                        continue;
                    }
                    bag.members.push((n.start_byte(), nm, seen));
                } else {
                    let after = if compiled.scopes.get(usize::from(node.kind_id())).is_some_and(|w| *w) { [Some(n), vtype, from].iter().flatten().map(|x| x.end_byte()).max().unwrap_or(n.end_byte()) } else { node.end_byte() };
                    bag.locals.push((nm, n.start_byte(), after, seen));
                }
            }
            Role::TypeParam => {
                bag.params.insert(text(node, src).trim().to_string());
            }
            Role::Blur => bag.blur.push((node.start_byte(), node.end_byte())),
            Role::Clear => {
                bag.clear.insert((node.start_byte(), node.end_byte()));
            }
            Role::Rebind => {
                // `__version__ = __version__` 처럼 제 이름을 도로 대입하는 것은 바꾼 것이 아니다
                let same = node.parent().and_then(|p| p.child_by_field_name("right")).is_some_and(|r| text(r, src) == text(node, src));
                if let Some(arm) = module_level(node, src, &spec.conf.module).filter(|_| !same) {
                    rebinds.push((text(node, src).to_string(), row(node, line0), arm == Arm::Branch));
                }
            }
            Role::Forward => {
                let Some(n) = name else { continue };
                let what = from.map(|f| text(f, src).to_string());
                let slot = forwards.entry(text(n, src).to_string()).or_default().entry(n.start_byte()).or_default();
                *slot = slot.take().or(what);
            }
            Role::Global => globals.extend(name.map(|n| text(n, src).to_string())),
            Role::NoCall => nocall.push((node.start_byte(), node.end_byte())),
            Role::Eager => match name.map(|n| text(n, src).trim()).filter(|k| !k.is_empty()) {
                Some(k) => eager_if.push((k.to_string(), node.start_byte(), node.end_byte())),
                None => eager.push((node.start_byte(), node.end_byte())),
            },
            Role::Unsure => unsure.push((node.start_byte(), node.end_byte())),
            Role::Embed(l) => {
                page_sees = page_sees || crate::markup::has_attribute(node, &spec.conf.page_setup, src);
                embeds.push((l, text(node, src).to_string(), node.start_position().row as u32 + line0, spec.conf.page_scripts.iter().any(|k| k == node.kind())));
            }
            Role::Page(crate::markup::Bit::Bound) => page_names.extend(crate::markup::names(text(node, src))),
            Role::Page(b) => page.push((b, node.start_byte(), node.end_byte())),
            _ => {}
        }
    }
    drop(matches);
    // 끊었으면 반쪽이다 — 마저 만들지 않는다
    if w.over {
        return Err(format!("{}: 시간 넘음", spec.id));
    }
    let mut shape_fields = Vec::new();
    if spec.conf.shape == "sv" {
        let shape = sv::shape(src);
        shape_fields = shape.fields(src);
        let starts = sv::Lines::new(src);
        defs.retain(|d| d.kind == Kind::Macro);
        for u in shape.units.iter().filter(|u| &src[u.name.0..u.name.1] != "new") {
            def_names.insert(u.name.0);
            let mut segs: Vec<String> = u.owner.iter().map(|o| src[o.0..o.1].to_string()).collect();
            segs.push(src[u.name.0..u.name.1].to_string());
            let line = starts.of(u.name.0) + line0;
            defs.push(RawDef { kind: u.kind, segs, line, end: (starts.of(u.range.1) + line0).max(line), range: u.range, bases: u.bases.clone(), bases_full: u.bases.clone(), selfname: None, arity: None, broken: false, renaming: None, ret: None, single: false, twin: false, listed: u.kind == Kind::Module, blk: None, hook: None, holds: values::Holds::Value, at: usize::MAX });
        }
        // 매크로가 펼쳐져 생기는 함수 — 어느 클래스에 생길지는 모르니 매크로 이름 밑에 몸 없는 선언으로 둔다
        for (m, n) in shape.made(src) {
            let line = starts.of(n.0) + line0;
            let segs = vec![format!("`{}", &src[m.0..m.1]), src[n.0..n.1].to_string()];
            defs.push(RawDef { kind: Kind::Proto, segs, line, end: line, range: n, bases: Vec::new(), bases_full: Vec::new(), selfname: None, arity: None, broken: false, renaming: None, ret: None, single: false, twin: false, listed: false, blk: None, hook: None, holds: values::Holds::Value, at: usize::MAX });
        }
        calls.retain(|c| shape.is_call(src, c.at, c.new));
        let read: std::collections::HashSet<usize> = calls.iter().map(|c| c.at).collect();
        for (at, end) in sv::dotted(src).into_iter().filter(|n| &src[n.0..n.1] != "new" && !read.contains(&n.0)) {
            calls.push(RawCall { name: src[at..end].to_string(), recv: None, line: starts.of(at) + line0, new: false, at, value: false, typed: false, called: false, arity: None, broken: false, span: (at, end), recv_span: None, full: None, body: false, inst: false, twin: false, var_recv: true, made_new: None, ivar: None, lit: None, dsl: None });
        }
        calls.sort_by_key(|c| c.at);
        // 매크로 몸 안의 부름은 펼친 자리에서 일어난다
        unsure.extend(shape.defines.iter().map(|d| d.0));
        for c in calls.iter_mut().filter(|c| !c.new) {
            c.twin = c.at > 0 && src.as_bytes()[c.at - 1] == b'`';
            if c.recv.is_none() && !c.twin {
                match sv::before(src, c.at) {
                    sv::Before::Nothing => {}
                    sv::Before::Type(t) => (c.recv, c.typed) = (Some(t), true),
                    sv::Before::Value(v) => (c.recv, c.value) = (Some(v), true),
                }
            }
            c.lit = if c.recv.is_some() && !c.typed { shape.receiver(src, c.at) } else { None };
        }
    }
    if spec.conf.static_lines || !spec.conf.enum_macros.is_empty() {
        let mut found = if spec.conf.static_lines { values::static_fields(src) } else { Vec::new() };
        values::macro_enums(src, &spec.conf.enum_macros, &mut found);
        if !found.is_empty() {
            let starts = sv::Lines::new(src);
            list_only.extend(found.into_iter().map(|v| written(v, src, &starts, line0)));
        }
    }
    if spec.conf.shape == "nim" {
        let shape = nim::shape(src);
        let starts = sv::Lines::new(src);
        for u in shape.units {
            def_names.insert(u.name.0);
            let line = starts.of(u.name.0) + line0;
            let end = (starts.of(u.range.1) + line0).max(line);
            // 내보내지 않은 이름(* 없음)은 다른 파일에서 부를 수 없다
            let bases_full = if u.public { Vec::new() } else { vec![PRIVATE.to_string()] };
            let segs = vec![src[u.name.0..u.name.1].to_string()];
            defs.push(RawDef { kind: u.kind, segs, line, end, range: u.range, bases: Vec::new(), bases_full, selfname: None, arity: None, broken: false, renaming: None, ret: None, single: false, twin: false, listed: false, blk: None, hook: None, holds: values::Holds::Value, at: usize::MAX });
        }
        list_only.extend(shape.listed.into_iter().map(|v| written(v, src, &starts, line0)));
        for m in shape.modules {
            imports.push(Import { line: starts.of(m.at) + line0, path: Some(m.path), module: None, alias: m.alias, items: m.items, renamed: m.renamed, export: m.export, tail: false, lazy: Lazy::No, arm: Arm::Always, types: false });
        }
        calls.retain(|c| !def_names.contains(&c.at) && nim::is_call(src, (c.at, c.at + c.name.len())));
        for c in &mut calls {
            if let Some(r) = nim::receiver(src, c.at) {
                // x.f(a) 의 f 는 proc 이 아니라 값에 담긴 proc 필드일 수 있다
                unsure.push((c.at, c.at + 1));
                // `Foo.init(…)` — 타입 이름은 큰 글자로 시작한다
                c.lit = Some(r.to_string()).filter(|r| r.starts_with(|x: char| x.is_ascii_uppercase()));
            }
        }
    }
    for (k, _) in import_at.iter().filter(|(_, at)| type_stmts.contains(at)) {
        imports[*k].types = true;
    }
    if !type_only.is_empty() {
        let mut gone = import_at.iter().filter(|(_, at)| type_only.contains(at)).map(|(k, _)| *k).peekable(); // 늘어나는 차례
        let mut k = 0;
        imports.retain(|_| {
            k += 1;
            gone.next_if_eq(&(k - 1)).is_none()
        });
    }
    if !joined.is_empty() {
        // 조각을 글 차례대로 잇는다(같은 노드는 한 번)
        let glue = |mut ns: Vec<Node>| -> Option<String> {
            ns.sort_by_key(|n| n.start_byte());
            ns.dedup_by_key(|n| n.id());
            let parts: Vec<String> = ns.iter().map(|p| unquote(text(*p, src))).filter(|s| !s.is_empty()).collect();
            (!parts.is_empty()).then(|| parts.join(join))
        };
        // 안정 정렬 — 시작 자리가 같으면 처음 본 차례
        joined.sort_by_key(|j| j.at);
        for j in joined {
            let mut items = j.items;
            items.dedup();
            if j.open {
                items.push("*".into());
            }
            let imp = Import { line: j.line, path: glue(j.paths), module: glue(j.modules), alias: j.alias.map(|a| unquote_but(text(a, src), keep)).filter(|s| !s.is_empty()), items, renamed: j.renamed, export: j.export, tail: j.tail, lazy: j.lazy, arm: j.arm, types: false };
            if imp.path.is_some() || imp.module.is_some() {
                imports.push(imp);
            }
        }
    }

    // 같은 이름 노드의 부름은 하나로 — 받는 쪽이 있는 것 · 만들기가 먼저. 인자 수는 패턴들 가운데 큰 것(Elixir `a |> f(b)` 는 +1 패턴이 따로 잡는다)
    calls.sort_by_key(|c| (c.at, !c.new, c.recv.is_none()));
    calls.dedup_by(|a, b| {
        let same = a.at == b.at;
        if same {
            b.arity = b.arity.max(a.arity);
            b.body |= a.body;
            b.inst |= a.inst;
            b.twin |= a.twin;
            // Kotlin `f(1) { … }` 는 부름 노드가 두 겹이다 — 바깥 것이 그 부름의 값
            if prove.is_some() && a.span.1 > b.span.1 {
                b.span = a.span;
            }
            b.made_new = b.made_new.take().or(a.made_new.take());
            b.dsl = b.dsl.take().or(a.dsl.take());
        }
        same
    });
    // new_vars: 변수에 든 만든 값
    let made_vars = if spec.conf.new_vars { perl::vars(root, src) } else { Default::default() };
    vars.extend(made_vars.news.iter().cloned());
    unsure.extend(made_vars.own.iter().copied());
    if spec.conf.new_vars {
        defs.retain(|d| d.kind.holds() || d.segs.len() < 2 || made_vars.owns(&d.segs[..d.segs.len() - 1].join("."), d.range.0));
    }
    // torn_class: 되찾은 클래스의 몸은 머리보다 깊지 않게 들여 쓴 다음 클래스 앞까지다
    if !torn_at.is_empty() {
        let indent = |at: usize| {
            let line = src[..at].rfind('\n').map_or(0, |i| i + 1);
            src[line..at].len() - src[line..at].trim_start().len()
        };
        let heads: Vec<usize> = defs.iter().filter(|d| d.kind.holds()).map(|d| d.range.0).collect();
        for d in defs.iter_mut().filter(|d| d.kind.holds() && torn_at.contains(&d.range.0)) {
            let deep = indent(d.range.0);
            if let Some(&next) = heads.iter().filter(|&&h| h > d.range.0 && h < d.range.1 && indent(h) <= deep).min() {
                d.range.1 = next;
                d.end = d.end.min(src[..next].matches('\n').count() as u32 + line0).max(d.line);
            }
        }
    }
    // 같은 자리 같은 정의는 하나로(패턴 둘이 같은 노드를 잡을 때)
    defs.sort_by(|a, b| (a.range.0, a.line, &a.segs).cmp(&(b.range.0, b.line, &b.segs)).then(a.kind.cmp(&b.kind)));
    defs.dedup_by(|a, b| {
        let same = a.range.0 == b.range.0 && a.line == b.line && a.segs == b.segs;
        if same {
            // 끝이 다른 짝(같은 자리에서 시작한 두 노드)은 긴 쪽
            b.end = b.end.max(a.end);
            b.bases.append(&mut a.bases);
            b.bases_full.append(&mut a.bases_full);
            if b.selfname.is_none() {
                b.selfname = a.selfname.take();
            }
            if a.renaming > b.renaming {
                b.renaming = a.renaming.take();
            }
            b.single |= a.single;
            b.twin |= a.twin;
            b.ret = b.ret.take().or(a.ret.take());
            b.listed |= a.listed;
            b.blk = b.blk.take().or(a.blk.take());
            b.hook = b.hook.take().or(a.hook.take());
            if a.arity.is_some_and(|x| b.arity.is_none_or(|y| x.1 > y.1)) {
                b.arity = a.arity;
            }
        }
        same
    });
    for d in defs.iter_mut() {
        d.bases.sort();
        d.bases.dedup();
        d.bases_full.sort();
        d.bases_full.dedup();
    }
    let params = std::mem::take(&mut bag.params);
    let named_param = |t: &str| params.contains(t.trim_start_matches('.').trim_end_matches('<').split('.').next().unwrap_or(t));
    if prove.is_some() && !params.is_empty() {
        for d in defs.iter_mut() {
            d.ret = d.ret.take().filter(|t| !named_param(t));
            for b in d.bases_full.iter_mut().filter(|b| b.strip_prefix(typed::EXTENDS).is_some_and(&named_param)) {
                *b = format!("{}?", typed::EXTENDS);
            }
        }
    }

    for d in &defs {
        if d.kind.holds() {
            holders.push(Holder { range: d.range, segs: d.segs.clone(), class_like: d.kind != Kind::Module, twin: d.twin });
        }
    }
    holders.sort_by_key(|h| (h.range.0, std::cmp::Reverse(h.range.1)));
    // 둘러싼 담는 곳 조각(바깥부터). skip = 자기 자신의 자리.
    let enclosing = |at: (usize, usize)| -> (Vec<String>, bool) {
        let mut segs = Vec::new();
        let mut class_like = false;
        for h in &holders {
            if h.range.0 > at.0 {
                break;
            }
            if h.range != at && h.range.0 <= at.0 && at.1 <= h.range.1 {
                segs.extend(h.segs.iter().cloned());
                class_like |= h.class_like;
            }
        }
        (segs, class_like)
    };
    // 자리 at 을 둘러싼 가장 안쪽 부를 수 있는 정의(함수 · 메서드)의 번호 — 부름과 값 이름이 같은 함수 안인지 견줄 때.
    // 정의의 범위는 겹치지 않거나 품으므로, 시작 차례로 세워 두고 at 앞에서 거꾸로 볼 때 처음 만나는 품은 것이 가장 안쪽이다
    let bodies: Vec<((usize, usize), usize)> = {
        let mut v: Vec<_> = defs.iter().enumerate().filter(|(_, d)| d.kind.callable() && !d.kind.holds()).map(|(i, d)| (d.range, i)).collect();
        v.sort_by_key(|&((from, to), i)| (from, std::cmp::Reverse((to, i))));
        v
    };
    // 여기까지의 정의 가운데 가장 멀리 가는 끝 — 이보다 뒤의 자리는 어느 것 안도 아니다
    let reach: Vec<usize> = bodies.iter().scan(0, |far, b| (*far = b.0 .1.max(*far), Some(*far)).1).collect();
    let scope_of = |at: usize| {
        let n = bodies.partition_point(|b| b.0 .0 <= at);
        (0..n).rev().take_while(|&i| at < reach[i]).find(|&i| at < bodies[i].0 .1).map(|i| bodies[i].1)
    };
    // 값 이름 → 그 이름을 정한 함수들(None = 어느 함수 안에도 없음 — 파일 전체)
    let mut value_scopes: std::collections::HashMap<String, Vec<Option<usize>>> = std::collections::HashMap::new();
    for (i, (n, at)) in values.iter().enumerate() {
        if i % LATE_EVERY == LATE_EVERY - 1 && w.late() {
            return Err(format!("{}: 시간 넘음", spec.id));
        }
        value_scopes.entry(n.clone()).or_default().push(scope_of(*at));
    }
    // 변수 이름 → 타입을 적은 선언(@var)의 수(같은 이름이 한 파일에 여럿이어도 센다 — 아래에서 줄이기 전)
    let mut typed_n: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    if spec.conf.bare_local {
        for (n, _) in &vars {
            *typed_n.entry(spec.key(n)).or_default() += 1;
        }
    }
    // 만든 값 대입(new_assign): 변수 이름 → 그 이름을 정한 자리들(둘러싼 가장 안쪽 함수 번호 — None = 파일 맨 위, 만든 타입 글 — None = 타입을 모르는 정함).
    // 클래스 몸 안(함수 밖)에서 정한 것은 그 몸 밖에서 보이는 이름이 아니니 타입을 모르는 정함으로 둔다(맨 위 이름과 섞이지 않게)
    // 넷째 · 다섯째는 Ruby 몫 — 정한 자리의 위치와, 만든 값 대입이면 그 변수가 보이는 이름공간 범위
    type BoundSpot = (Option<usize>, Option<String>, usize, (usize, usize));
    let mut bound_at: std::collections::HashMap<String, Vec<BoundSpot>> = std::collections::HashMap::new();
    // new_assign_wide: 파일 통틀어 정한 자리가 모두 같은 타입의 만든 값이거나 빈 선언인 이름 → 그 타입(None = 아니다)
    let mut wide: std::collections::HashMap<String, Option<String>> = std::collections::HashMap::new();
    // builtin_values: 이 파일이 정하는 이름들 — 전역 값이 아니다
    let own: std::collections::HashSet<String> = if spec.conf.builtin_values.is_empty() { Default::default() } else { bounds.iter().map(|b| b.0.clone()).chain(defs.iter().filter_map(|d| d.segs.last().map(|n| spec.key(n)))).chain(imports.iter().flat_map(|i| i.alias.iter().chain(&i.items)).map(|n| spec.key(n))).collect() };
    // 파일 어디에선가 정하는 이름(@bound.file) — 어느 부름에서도 타입을 모른다
    let mut poisoned: std::collections::HashSet<String> = std::collections::HashSet::new();
    if !made_at.is_empty() {
        bounds.sort_by_key(|b| b.1);
        bounds.dedup_by(|a, b| a.1 == b.1 && (b.2 |= a.2, true).1);
        for (i, (k, at, file_wide)) in bounds.iter().enumerate() {
            if i % LATE_EVERY == LATE_EVERY - 1 && w.late() {
                return Err(format!("{}: 시간 넘음", spec.id));
            }
            if *file_wide {
                poisoned.insert(k.clone());
            }
            if spec.conf.new_assign_wide && !made_none.contains(at) {
                let t = made_at.get(at);
                wide.entry(k.clone()).and_modify(|w| *w = w.take().filter(|x| Some(x) == t)).or_insert_with(|| t.cloned());
            }
            let scope = scope_of(*at);
            let in_body = scope.is_none() && holders.iter().any(|h| h.range.0 <= *at && *at < h.range.1);
            let ty = made_at.get(at).filter(|_| !file_wide && !in_body).cloned();
            let range = ty.as_ref().and_then(|_| made_scope.get(at).copied()).unwrap_or((0, 0));
            bound_at.entry(k.clone()).or_default().push((scope, ty, *at, range));
        }
    }
    // 부름의 받는 쪽 변수가 만든 타입: 부름이 든 함수에서 시작해 바깥 함수 · 파일 맨 위로 한 겹씩 올라 그 이름을 정한 자리가 처음 있는 곳에서 본다 —
    // 그곳의 정한 자리가 모두 같은 타입의 만든 값 대입일 때만(매개변수 · 다시 대입 · 다른 타입 · 모르는 정함이 하나라도 섞이면 없음)
    let made_of = |key: &str, at: Option<usize>, pos: usize| -> Option<String> {
        let bs = bound_at.get(key).filter(|_| !poisoned.contains(key))?;
        let mut chain: Vec<Option<usize>> = vec![at];
        if let (Some(i), false) = (at, spec.conf.closed_scope) {
            let mut outer: Vec<usize> = defs.iter().enumerate().filter(|(j, d)| *j != i && d.kind.callable() && !d.kind.holds() && d.range.0 <= defs[i].range.0 && defs[i].range.1 <= d.range.1).map(|(j, _)| j).collect();
            outer.sort_by_key(|&j| defs[j].range.1 - defs[j].range.0);
            chain.extend(outer.into_iter().map(Some));
            chain.push(None);
        }
        for sc in chain {
            // 블록 안에서 만든 값(`if (x) { const s = new Foo() }`)은 그 블록 밖에서 보이지 않는다 — 밖의 같은 이름은 바깥 겹에서 찾는다
            let seen = |b: &BoundSpot| spec.conf.single_scope || b.3 == (0, 0) || (b.3.0 <= pos && pos < b.3.1);
            let here: Vec<&Option<String>> = bs.iter().filter(|b| b.0 == sc && seen(b)).map(|b| &b.1).collect();
            if here.is_empty() {
                continue;
            }
            let first = here[0].as_ref()?;
            // Ruby: 지역 변수는 대입한 자리 뒤에서, 그 대입이 든 이름공간(블록 · def) 안에서만 보인다 — 아니면 같은 이름의 메서드 부름(`let(:app)` · attr)이다
            if spec.conf.single_scope && !bs.iter().any(|b| b.0 == sc && b.1.is_some() && b.2 < pos && b.3.0 <= pos && pos < b.3.1) {
                return None;
            }
            return here.iter().all(|t| t.as_ref() == Some(first)).then(|| first.clone());
        }
        None
    };
    // qual_proof: 받는 쪽의 첫 이름 → 그 이름을 매개변수 · 지역 변수로 묶은 범위들. 범위는 가져온 이름만 따진다(가린 자리만 빼려고) —
    // 안 가져온 이름은 파일 어디에선가 묶었으면 전역 이름이 아니다. 이 파일에 정의로 적힌 이름은 정의 쪽이 안다
    let mut shadows: std::collections::HashMap<String, Vec<(usize, usize)>> = std::collections::HashMap::new();
    if spec.conf.qual_proof {
        let mut picked: std::collections::HashSet<String> = imports.iter().filter(|i| !(i.export && spec.conf.es_exports)).flat_map(|i| i.items.iter().chain(&i.alias)).map(|n| spec.key(n)).collect();
        picked.extend(std::mem::take(&mut w.lent));
        let own: std::collections::HashSet<String> = defs.iter().filter(|d| d.kind.holds()).filter_map(|d| d.segs.last()).map(|n| spec.key(n)).collect();
        let mut roots: std::collections::HashSet<String> = calls.iter().filter_map(|c| c.recv.as_deref()?.split('.').next()).map(|r| spec.key(r)).filter(|r| !own.contains(r)).collect();
        // 받는 쪽 없이 부른 가져온 이름도 — `import { h }` 를 매개변수 h 가 가린 자리의 `h()` 는 그 매개변수다
        roots.extend(calls.iter().filter(|c| c.recv.is_none()).map(|c| spec.key(&c.name)).filter(|n| picked.contains(n)));
        let starts: std::collections::HashSet<usize> = import_at.iter().map(|i| i.1).collect();
        for (i, (k, at, assigned)) in bounds.iter().filter(|b| roots.contains(&b.0)).enumerate() {
            if i % 256 == 255 && w.late() {
                return Err(format!("{}: 시간 넘음", spec.id));
            }
            let range = if !picked.contains(k) {
                (!shadows.contains_key(k)).then_some((0, usize::MAX))
            } else if *assigned {
                None
            } else {
                bound_range(root, *at, &starts)
            };
            if let Some(range) = range {
                shadows.entry(k.clone()).or_default().push(range);
            }
        }
    }
    // self_scoped: this 가 바뀌는 몸들(시작 차례)
    if spec.conf.self_scoped {
        bag.blur.sort_unstable();
    }
    // prove: 타입 매개변수(`T`)는 타입이 아니다 — 파일 안 어디에서든 그 이름이면 모름으로
    if prove.is_some() && !params.is_empty() {
        let unknown = |s: &mut typed::Seen| {
            if matches!(s, typed::Seen::Type(t) if named_param(t)) {
                *s = typed::Seen::Unknown;
            }
        };
        let mut locals = std::mem::take(&mut bag.locals);
        let mut members = std::mem::take(&mut bag.members);
        locals.iter_mut().for_each(|l| unknown(&mut l.3));
        members.iter_mut().for_each(|m| unknown(&mut m.2));
        (bag.locals, bag.members) = (locals, members);
    }
    let names = prove.map(|_| {
        typed::Names::new(&flat, &compiled.scopes, src, &spec.conf, &mut bag, calls.iter().map(|c| (c.span, (c.recv.is_none() && (c.new || c.name.starts_with(char::is_uppercase))).then(|| c.name.clone()))))
    });
    // C#: `#if` 가 식 · 선언을 가르면 문법이 파일을 뿌리부터 못 읽어 namespace 가 사라진다 — 그 줄을 글자로 읽는다(안 그러면 전역 이름공간의 타입으로 보인다)
    let package_text = package.is_none() && root.has_error() && prove.is_some_and(|r| r.types == "dotnet");
    if package_text {
        package = src.lines().find_map(|l| {
            let name = l.trim().strip_prefix("namespace ")?.trim_end_matches(['{', ';', ' ']).trim();
            name.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '_')).then(|| nq(name)).flatten()
        });
    }
    let mut part = Part { lang, package_text: package_text && package.is_some(), package, bind, file_class, ..Default::default() };
    let flat = specs[lang].conf.flat;
    let mixin = specs[lang].conf.mixin;
    let conf = &specs[lang].conf;
    let (scopes, anons) = if conf.var_scopes.is_empty() && conf.anon_types.is_empty() && hidden.is_empty() { Default::default() } else { scopes_and_anons(root, src, line0, conf) };
    let mut containers: Vec<String> = Vec::with_capacity(defs.len());
    let layouts = if specs[lang].conf.member_path { layout_paths(src) } else { Vec::new() };
    let mut around: Vec<((usize, usize), bool)> = Vec::new(); // prove: 이 정의를 감싼 정의들(범위, 담는 것인가)
    // prove: 문법이 못 읽은 데가 몸 밖(멤버 자리)에 있는 클래스 — 적은 멤버를 다 못 본 것이라, 거기 없는 이름을 부모에게서 찾으면 안 된다
    let torn: Vec<(usize, usize)> = if prove.is_some() && root.has_error() { loose_errors(root, &defs.iter().filter(|d| d.kind.callable() && !d.kind.holds()).map(|d| d.range).collect()) } else { Vec::new() };
    for (i, d) in defs.iter().enumerate() {
        if i % LATE_EVERY == LATE_EVERY - 1 && w.late() {
            return Err(format!("{}: 시간 넘음", spec.id));
        }
        let (mut segs, in_class) = enclosing(d.range);
        // prove: 함수 안에 둔 함수 · 이름 없는 클래스 몸의 메서드는 둘러싼 클래스의 멤버가 아니다. Scala object 의 멤버는 single
        let (mut loose, mut single) = (false, d.single);
        if let Some(names) = &names {
            around.retain(|a| d.range.1 <= a.0 .1);
            let holder = holders.iter().take_while(|h| h.range.0 <= d.range.0).filter(|h| h.class_like && h.range != d.range && d.range.1 <= h.range.1).max_by_key(|h| h.range.0);
            // Zig 는 함수 안에 함수를 바로 두지 못한다 — 함수 안의 함수는 그 안의 묶음 것이다
            loose = d.kind.callable() && !d.kind.holds() && (around.last().is_some_and(|a| !a.1) && spec.conf.prove.as_ref().is_some_and(|r| r.types != "zig") || names.blurred(d.range.0, holder.map(|h| h.range.0)));
            single |= spec.conf.prove.as_ref().is_some_and(|r| r.types == "scala") && holder.is_some_and(|h| h.twin);
            around.push((d.range, d.kind.holds()));
        }
        let in_holder = !segs.is_empty();
        let (name, pre) = d.segs.split_last().map_or((String::new(), &[][..]), |(l, p)| (l.clone(), p));
        segs.extend(pre.iter().cloned());
        let kind = if d.kind == Kind::Function && (in_holder || !pre.is_empty()) { Kind::Method } else { d.kind };
        containers.push(segs.join("."));
        let (layout, data) = layouts.get((d.line - line0 - 1) as usize).cloned().unwrap_or_default();
        // 익명 클래스 몸에 둔 것은 둘러싼 타입의 멤버가 아니다
        let anon = (loose || anons.iter().any(|a| a.0 < d.range.0 && d.range.0 < a.1)).then(|| "anonbody:".to_string());
        part.defs.push(Def { name, kind, line: d.line, end: d.end, container: segs.join("."), bases: d.bases.clone(), bases_full: d.bases_full.iter().cloned().chain(anon).chain((d.kind.holds() && torn.iter().any(|e| e.1 > d.range.0 && !(e.1 <= d.range.1 && defs.iter().any(|x| x.kind.holds() && x.range.0 > d.range.0 && x.range.0 <= e.0 && e.1 <= x.range.1)))).then(|| "torn:".to_string())).chain(d.blk.as_ref().map(|b| format!("blk:{}|{}", ruby_lex(&holders, d.range.0), b))).chain(d.hook.as_ref().map(|h| format!("hook:{}|{}", ruby_lex(&holders, d.range.0), h))).collect(), top: flat || (!in_class && pre.is_empty() && d.kind != Kind::Method && !(mixin && in_holder && d.kind == Kind::Function)), arity: d.arity, broken: d.broken, layout, data, renaming: d.renaming.clone(), ret: names.as_ref().map_or_else(|| d.ret.clone(), |n| n.ret(d.ret.as_deref(), d.range)), single, twin: d.twin, listed: d.listed });
    }
    if spec.conf.cond_twins && src.contains("#if") {
        let lets: Vec<usize> = (0..defs.len()).filter(|&i| defs[i].kind == Kind::Function).collect();
        cond_twins(&mut part.defs, &lets, src, line0);
    }
    // 찾기에만 나열하는 정의 — 풀이가 보는 defs 에는 넣지 않는다
    if !list_only.is_empty() {
        // JS 의 `const api = { … }` 는 풀이가 담는 곳(Type)으로 쥐지만 읽는 사람에게는 값이다 — 표시 없는 Type 은 값의 이름을 가리지 않는다
        let shown: std::collections::HashSet<(u32, &str)> = defs.iter().filter(|d| d.kind.callable() || (d.kind.holds() && d.kind != Kind::Type) || d.listed).filter_map(|d| Some((d.line, d.segs.last()?.as_str()))).collect();
        let taken: std::collections::HashSet<u32> = imports.iter().map(|i| i.line).collect();
        if spec.conf.value_static {
            // 매크로가 낀 클래스 머리(`class API Foo { … }`)는 문법이 함수로 읽는다 — 그 몸은 문장 몸이 아니고, 거기 적힌 선언은 static 이 아니면 필드다
            let mut classes: Vec<(usize, usize)> = defs.iter().filter(|d| matches!(d.kind, Kind::Class | Kind::Interface)).map(|d| d.range).collect();
            let blocks = values::blocks(root, &spec.conf.value_block, &classes.iter().map(|c| c.1).collect());
            classes.sort_unstable();
            classes.dedup_by(|b, a| b.1 <= a.1);
            let own = |at: usize| {
                let head = &src[src[..at].rfind('\n').map_or(0, |n| n + 1)..at];
                let fixed = !values::inside(&classes, at) || head.split_ascii_whitespace().any(|w| w == "static");
                fixed && (!spec.conf.value_head || head.starts_with(|c: char| c.is_alphabetic() || c == '_'))
            };
            list_only.retain(|d| d.kind != Kind::Value || d.listed || (!d.broken && !values::inside(&blocks, d.range.0) && own(d.range.0)));
        }
        list_only.retain_mut(|d| {
            if d.kind == Kind::Type {
                return true;
            }
            let name = d.segs.last().map_or("", String::as_str);
            let function = match &d.holds {
                values::Holds::Function => true,
                values::Holds::Value => false,
                values::Holds::IfModule(m) => values::imports_name(&imports, m),
            };
            // 함수 안의 것은 지역 값이고, 같은 자리에서 이미 함수 · 클래스 · 나열할 것으로 잡은 것 · 가져온 모듈을 담은 변수는 그쪽이 정의다
            let bound = |i: &Import| i.line == d.line && (i.alias.as_deref() == Some(name) || i.items.iter().any(|x| x == name));
            if name == "_" || (d.kind == Kind::Held && !function) || (!d.listed && scope_of(d.range.0).is_some()) || shown.contains(&(d.line, name)) || (taken.contains(&d.line) && imports.iter().any(bound)) {
                return false;
            }
            if function {
                d.kind = Kind::Held;
            }
            true
        });
        // 같은 자리를 값 패턴과 함수 패턴이 함께 잡으면 함수다
        let held: std::collections::HashSet<(u32, String)> = list_only.iter().filter(|d| d.kind == Kind::Held).filter_map(|d| Some((d.line, d.segs.last()?.clone()))).collect();
        if !held.is_empty() {
            list_only.retain(|d| d.kind != Kind::Value || !d.segs.last().is_some_and(|n| held.contains(&(d.line, n.clone()))));
        }
        let mut once: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
        // 담는 곳은 defs 와 같은 규칙에, 나열만 하는 것(enum · 맨 위 값)이 담은 것을 더한다: `Color.Red` · `rootCmd.Run`.
        // 값이 수만인 파일(레지스터 머리 파일)이 있어 담는 곳을 처음부터 다시 훑지 않고, 열린 것만 쥐고 앞에서 뒤로 한 번 간다
        list_only.sort_by_key(|d| (d.range.0, std::cmp::Reverse(d.range.1)));
        let mut open: Vec<((usize, usize), Vec<String>)> = Vec::new();
        let mut next = 0;
        for d in &list_only {
            while next < holders.len() && holders[next].range.0 <= d.range.0 {
                open.push((holders[next].range, holders[next].segs.clone()));
                next += 1;
            }
            open.retain(|o| o.0 .1 > d.range.0);
            let mut segs: Vec<String> = open.iter().filter(|o| o.0 != d.range && d.range.1 <= o.0 .1).flat_map(|o| o.1.iter().cloned()).collect();
            let (name, pre) = d.segs.split_last().map_or((String::new(), &[][..]), |(l, p)| (l.clone(), p));
            segs.extend(pre.iter().filter(|s| !spec.conf.self_names.contains(s)).cloned());
            if spec.conf.value_once && d.kind == Kind::Value && !once.insert((segs.join("."), name.clone())) {
                continue;
            }
            part.listed_defs.push(Def { name, kind: d.kind, line: d.line, end: d.end, container: segs.join("."), bases: Vec::new(), bases_full: Vec::new(), top: false, arity: None, broken: d.broken, layout: Vec::new(), data: false, renaming: None, ret: None, single: false, twin: false, listed: true });
            if d.kind != Kind::Alias && !open.iter().any(|o| o.0 == d.range) {
                open.push((d.range, d.segs.clone()));
            }
        }
    }
    // 필드 타입: 같은 이름 자리의 사건을 하나로(타입이 둘 이상 다르게 적히면 모름) → 둘러싼 가장 안쪽 클래스 → (클래스, 이름)마다 쓰는 자리가 모두 같은 타입일 때만
    if !field_events.is_empty() {
        field_events.sort();
        field_events.dedup();
        let mut per_at: Vec<(usize, String, Option<String>)> = Vec::new();
        for (at, key, ty) in field_events {
            match per_at.last_mut() {
                Some(last) if last.0 == at && last.1 == key => {
                    last.2 = match (&last.2, ty) {
                        (None, t) => t,
                        (Some(a), Some(b)) if *a == b => Some(b),
                        _ => Some(String::new()),
                    };
                }
                _ => per_at.push((at, key, ty)),
            }
        }
        // 둘러싼 클래스 이름이 파일에 둘 이상이면(안쪽 같은 이름) 어느 쪽 필드인지 몰라 쓰지 않는다
        let classes: Vec<&Holder> = holders.iter().filter(|h| h.class_like).collect();
        let mut seen: std::collections::HashMap<(String, String), Option<Option<String>>> = std::collections::HashMap::new();
        let mut nones: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
        for (at, key, ty) in per_at {
            let Some(h) = classes.iter().filter(|h| h.range.0 <= at && at < h.range.1).min_by_key(|h| h.range.1 - h.range.0) else { continue };
            let Some(owner) = h.segs.last() else { continue };
            if classes.iter().filter(|o| o.segs.last() == Some(owner)).count() != 1 {
                continue;
            }
            // Python `self.x = None` · 클래스 본문 `x = None`(타입 글 "None")은 타입을 정하지 않는 중립 자리다 — 다른 자리가 한 타입이면 그 타입으로 보되 None 이 끼었음을 표시(방식 field-type-none)
            if spec.conf.grammar == "python" && ty.as_deref() == Some("None") || spec.conf.grammar == "javascript" && matches!(ty.as_deref(), Some("null" | "undefined")) {
                nones.insert((spec.key(owner), key));
                continue;
            }
            // 빈 글 = 서로 다른 타입을 적은 자리 → 모름
            let ty = ty.filter(|t| !t.is_empty());
            let e = seen.entry((spec.key(owner), key)).or_insert(None);
            *e = match (e.take(), ty) {
                (None, t) => Some(t),
                (Some(Some(a)), Some(b)) if a == b => Some(Some(b)),
                _ => Some(None),
            };
        }
        // 그 클래스에 같은 이름의 메서드 · 속성 정의가 있으면 필드가 아니다
        let named: std::collections::HashSet<(String, String)> = part.defs.iter().map(|d| (spec.key(d.container.rsplit('.').next().unwrap_or("")), spec.key(&d.name))).collect();
        let mut fs: Vec<(String, String, String)> = seen.into_iter().filter(|(k, _)| !named.contains(k)).filter_map(|((o, n), t)| {
            let t = t??;
            // None 이 끼었으면 타입 글 앞에 '?' (resolve 가 방식 이름을 field-type-none 으로 낸다)
            let t = if nones.contains(&(o.clone(), n.clone())) { format!("?{t}") } else { t };
            Some((o, n, t))
        }).collect();
        fs.sort();
        part.fields = fs;
    }
    // prove: 클래스의 필드 · 속성 — (담는 곳 전체, 이름, 타입 글). 같은 이름에 다른 것이 적혔으면 모름
    if let Some(names) = &names {
        bag.members.sort_by_key(|m| (m.0, m.2.rank()));
        bag.members.dedup_by_key(|m| m.0);
        let zig = prove.is_some_and(|r| r.types == "zig");
        let holder = |at: usize| holders.iter().filter(|h| h.class_like && h.range.0 <= at && at < h.range.1).map(|h| h.range.0).max();
        let mut fs: Vec<(String, String, String)> = std::mem::take(&mut bag.members)
            .into_iter()
            .filter(|m| !zig || !names.blurred(m.0, holder(m.0))) // 이름 없는 묶음의 것은 둘러싼 묶음의 것이 아니다
            .map(|(at, n, seen)| (enclosing((at, at + 1)).0.join("."), n, names.member(&seen, at, holder(at))))
            .filter(|f| !f.0.is_empty() || prove.is_some_and(|r| matches!(r.types.as_str(), "dart" | "zig")))
            .collect();
        fs.sort();
        fs.dedup();
        fs.dedup_by(|b, a| {
            let same = a.0 == b.0 && a.1 == b.1;
            if same {
                a.2 = "?".into();
            }
            same
        });
        part.fields = fs;
    }
    if !shape_fields.is_empty() {
        shape_fields.sort();
        shape_fields.dedup();
        part.fields = shape_fields;
    }
    // 다시 내보내는 칸 — (FORWARD, 칸 이름, 넣은 것의 이름, 그것을 든 가져오기의 별칭)을 필드 표에 담는다. 그 칸에도 그 별칭에도 한 번씩만 썼을 때만
    // (`dir.path = core.path` · `local core = require("a.b")`). 제 표의 다른 칸을 넣은 것(`M.a = M.b`)은 별칭이 비어 있다
    let once = |k: &str| forwards.get(k).is_some_and(|w| w.len() == 1);
    // 제 표 — 이 파일이 이름을 한 번만 묶었고(매개변수로도 쓰지 않았다) 칸을 채운 표. (FORWARD, "", 표 이름). 그 이름으로 부른 칸은 이 파일 것이다
    if !forwards.is_empty() {
        let tables: std::collections::BTreeSet<&str> = part.defs.iter().map(|d| d.container.as_str()).chain(forwards.keys().filter_map(|k| k.split_once('.').map(|k| k.0))).filter(|t| !t.is_empty() && once(t)).collect();
        part.fields.extend(tables.into_iter().filter(|t| !imports.iter().any(|i| i.alias.as_deref() == Some(t))).map(|t| (FORWARD.into(), String::new(), t.to_string())));
    }
    for (slot, wrote) in &forwards {
        let ([Some(what)], Some((table, field))) = (&wrote.values().collect::<Vec<_>>()[..], slot.split_once('.')) else { continue };
        let Some((alias, item)) = what.split_once('.') else { continue };
        if alias == table {
            part.fields.push((FORWARD.into(), field.into(), item.into()));
        } else if once(alias) && imports.iter().filter(|i| i.alias.as_deref() == Some(alias)).count() == 1 {
            part.fields.push((FORWARD.into(), field.into(), what.clone()));
        }
    }
    if spec.conf.es_exports {
        let found = crate::esm::read(root, src);
        // 맨 위 정의 이름 → 이 몫의 정의 자리. 같은 이름이 둘이면(함수와 인터페이스) 부를 수 있는 것
        let mut tops: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        let value = |i: usize| part.defs[i].kind.callable() || part.defs[i].kind == Kind::Class;
        for i in (0..defs.len()).filter(|&i| found.tops.contains(&defs[i].at)) {
            tops.entry(part.defs[i].name.as_str()).and_modify(|old| *old = if value(i) && !value(*old) { i } else { *old }).or_insert(i);
        }
        let def = |n: &str| tops.get(n).map(|&i| format!("{n}#{}", part.defs[..i].iter().filter(|d| d.name == n).count()));
        let inner = |what: &crate::esm::What| match what {
            crate::esm::What::Here(at) => src.get(*at..).map(|t| t.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$'))).next().unwrap_or("")).and_then(def),
            crate::esm::What::Name(n) => def(n).or_else(|| imports.iter().any(|i| !i.export && (i.alias.as_deref() == Some(n) || i.items.iter().any(|x| x == n))).then(|| n.clone())),
            crate::esm::What::From(n) => Some(format!("<{n}")),
            crate::esm::What::Wrapped(n) => def(n),
            crate::esm::What::Value => None,
        };
        let mut rows: Vec<(String, String, String)> = found.out.iter().filter_map(|(out, what)| match what {
            crate::esm::What::Wrapped(_) => Some((SHOWN.into(), WRAPPED.into(), inner(what)?)),
            _ => Some((SHOWN.into(), out.clone(), inner(what).unwrap_or_default())),
        }).collect();
        if found.module {
            rows.push((SHOWN.into(), String::new(), String::new()));
        }
        rows.sort();
        rows.dedup();
        // 맨 앞에 밖 이름 차례로 — 찾는 쪽(View::es_rows)이 반씩 갈라 찾는다
        part.fields.splice(0..0, rows);
    }
    if spec.conf.qual_proof {
        // 가져오지도 내보내지도 않는 파일은 모듈이 아니라 스크립트다 — 맨 위 이름이 곧 전역 이름이다. `typeof module` 을 묻고 내보내는 파일은 스크립트로도 쓴다.
        // 다른 파일에 박힌 몸(<script setup>)은 스크립트인지 모른다
        let names = part.defs.iter().filter(|d| d.kind.holds() && d.container.is_empty()).map(|d| d.name.clone());
        let exports = || !src.contains("typeof module") && ["require(", "module.exports", "exports."].iter().any(|t| src.contains(t));
        if depth == 0 && imports.is_empty() && !exports() && !root.children(&mut root.walk()).any(|n| matches!(n.kind(), "import_statement" | "export_statement")) {
            globals.extend(names);
        }
        part.fields.extend(globals.into_iter().map(|n| (GLOBAL.into(), n, String::new())));
        part.fields.extend(requires.into_iter().map(|n| (REQUIRE.into(), n, String::new())));
    }
    // @nocall · @eager · @unsure 범위 — 시작 차례로 세우고 끝은 거기까지의 가장 큰 값으로. 그러면 '어느 범위 안인가' 를 반씩 찾기 한 번으로 안다
    // (@eager 에 이름을 달았으면 그 이름을 앞 줄에서 `:=` 로 먼저 정한 파일일 때만 범위에 든다 — 파일을 한 번만 훑는다)
    if !eager_if.is_empty() {
        let first = first_simple_assignments(src);
        eager.extend(eager_if.into_iter().filter(|(k, from, _)| first.get(k.as_str()).is_some_and(|at| at < from)).map(|(_, from, to)| (from, to)));
    }
    for ranges in [&mut nocall, &mut eager, &mut unsure] {
        ranges.sort_unstable();
        for i in 1..ranges.len() {
            ranges[i].1 = ranges[i].1.max(ranges[i - 1].1);
        }
    }
    let within = |ranges: &[(usize, usize)], at: usize| ranges[..ranges.partition_point(|r| r.0 <= at)].last().is_some_and(|r| at < r.1);
    let in_nocall = |at: usize| within(&nocall, at);
    let in_eager = |at: usize| within(&eager, at);
    let in_unsure = |at: usize| within(&unsure, at);
    // 받는 쪽 노드가 다른 부름 노드와 같은 범위면 그 부름(`f(x).g()` 의 f(x)). 같은 범위를 둘 이상이 잡았거나 `new` 면 가리지 않는다
    let recv_calls: Vec<Option<u32>> = {
        let mut by_span: std::collections::HashMap<(usize, usize), Option<u32>> = std::collections::HashMap::new();
        for (i, c) in calls.iter().enumerate() {
            by_span.entry(c.span).and_modify(|e| *e = None).or_insert((!c.new).then_some(i as u32));
        }
        calls.iter().map(|c| c.recv_span.and_then(|s| by_span.get(&s).copied().flatten())).collect()
    };
    let shown = if scoped { shown_vars(&scopes, decls) } else { Default::default() };
    if spec.conf.package_forms {
        part.fields = lisp::packages(root, src, part.package.as_deref());
    }
    if spec.conf.module_shown {
        part.fields = ml::shown(root, src);
    }
    // 모듈 언어: 이름 자리를 나무를 한 번 걸어 적는다
    let mut lex: std::collections::HashMap<usize, String> = std::collections::HashMap::new();
    if spec.conf.module_scopes {
        let found = ml::read(root, src, line0, &calls.iter().map(|c| c.at).collect());
        part.fields = found.fields;
        imports.extend(found.imports);
        lex = found.calls;
    }
    let hidden = hidden_names(&scopes, hidden);
    let call_starts: Vec<usize> = if spec.conf.last_def_wins { calls.iter().map(|c| c.at).collect() } else { Vec::new() };
    // 부름마다 둘러싼 가장 안쪽 부를 수 있는 정의 — 그 담는 곳 · 받는 쪽 변수
    part.calls = Vec::with_capacity(calls.len());
    for (i, c) in calls.into_iter().enumerate() {
        if i % LATE_EVERY == LATE_EVERY - 1 && w.late() {
            return Err(format!("{}: 시간 넘음", spec.id));
        }
        let inner_at = scope_of(c.at);
        let inner = inner_at.map(|i| (i, &defs[i]));
        // 둘러싼 메서드가 없으면(Ruby 클래스 몸의 블록 · 클래스 안 필드 초기값) 둘러싼 클래스 · 타입
        let owner = inner.map(|(i, _)| containers[i].clone()).filter(|s| !s.is_empty()).map(|s| s.rsplit('.').next().unwrap_or(&s).to_string()).or_else(|| {
            if inner.is_some() {
                return None;
            }
            holders.iter().filter(|h| (h.class_like || c.body) && h.range.0 <= c.at && c.at < h.range.1).min_by_key(|h| h.range.1 - h.range.0).and_then(|h| h.segs.last().cloned())
        });
        let mut recv = c.recv;
        let mut member = false;
        if let (Some((_, d)), Some(r)) = (inner, &recv) {
            if let Some(sn) = &d.selfname {
                if r == sn {
                    recv = Some(String::new());
                } else if let Some(rest) = r.strip_prefix(&format!("{sn}.")) {
                    recv = Some(rest.to_string());
                    member = true;
                }
            }
        }
        // var_scopes: 받는 쪽이 변수 이름 하나(또는 `this.x`)면 여기서 보이는 선언의 타입 — Some("") 은 선언은 보이는데 타입을 모른다, None 은 보이는 선언이 없다
        let seen: Option<String> = recv.as_deref().and_then(|r| {
            let (name, field) = match r.strip_prefix("this.") {
                Some(x) => (x, true),
                None => (r, false),
            };
            let all = shown.get(&spec.key(name))?;
            let visible = all.iter().filter(|d| d.start <= c.at && c.at < d.end && (!d.ordered || d.pos < c.at) && !(field && d.ordered));
            visible.min_by_key(|d| (d.end - d.start, usize::MAX - d.pos)).map(|d| d.ty.clone().unwrap_or_default())
        });
        // 받는 쪽 첫 조각이 이 함수 안(또는 파일 맨 위)에서 정한 값 이름인가
        let local = !member && recv.as_deref().and_then(|r| r.split('.').next()).filter(|f| !f.is_empty()).is_some_and(|f| value_scopes.get(&spec.key(f)).is_some_and(|ss| ss.iter().any(|s| s.is_none() || *s == inner_at)));
        let local = local || (!member && !shadows.is_empty() && recv.as_deref().map_or(Some(c.name.as_str()), |r| r.split('.').next()).is_some_and(|f| shadows.get(&spec.key(f)).is_some_and(|v| v.iter().any(|r| r.0 <= c.at && c.at < r.1))));
        // self_scoped: 이 this 는 둘러싼 클래스의 것이 아닐 수 있다 — 클래스와 부름 사이에 this 를 새로 묶는 몸이 있거나, 어느 클래스 안도 아니다
        let astray = spec.conf.self_scoped
            && recv.as_deref().and_then(|r| r.split('.').next()).is_some_and(|f| spec.conf.self_names.iter().any(|s| s == f))
            && holders.iter().filter(|h| h.class_like && h.range.0 <= c.at && c.at < h.range.1).map(|h| h.range.0).max().is_none_or(|class| {
                let of = |at: usize| bag.blur.partition_point(|b| b.0 < at);
                bag.blur[of(class)..of(c.at + 1)].iter().any(|b| c.at < b.1)
            });
        // hide_scopes: 받는 쪽 없이 부른 이름이 여기서 보이는 매개변수 · 지역 이름이다
        let hiding = |sure: bool| recv.is_none() && hidden.get(&spec.key(&c.name)).is_some_and(|v| v.iter().any(|s| s.2 == sure && s.0 <= c.at && c.at < s.1));
        let (masked, local) = (hiding(false), local || hiding(true));
        // bare_local: 받는 쪽 없는 부름은 그 이름이 이 함수 · 파일 맨 위에서 정한 값 이름이면(`auto clone = [&]{…}; clone(x)`)
        let local = local || (spec.conf.bare_local && recv.is_none() && !c.new && value_scopes.get(&spec.key(&c.name)).is_some_and(|ss| ss.iter().any(|s| s.is_none() || *s == inner_at)));
        let typed_only = spec.conf.bare_local
            && local
            && !member
            && !c.typed
            && !c.new
            && recv.as_deref().filter(|r| !r.is_empty() && !r.contains('.')).is_some_and(|r| {
                let k = spec.key(r);
                typed_n.get(&k).is_some_and(|&n| n > 0 && value_scopes.get(&k).is_some_and(|ss| ss.len() == n))
            });
        // 여기서 보이는 선언에 타입이 적혀 있으면 그 이름은 여기서 타입이 하나다(typed-var-strict)
        let typed_only = typed_only || (local && !member && !c.typed && !c.new && recv.as_deref().is_some_and(|r| !r.contains('.')) && seen.as_deref().is_some_and(|t| !t.is_empty()));
        let made = if bound_at.is_empty() || member || c.typed || c.new || !c.var_recv { None } else { recv.as_deref().filter(|r| !r.is_empty() && !r.contains('.')).and_then(|r| {
            let k = spec.key(r);
            // 여러 함수에 걸쳐 넣은 것은 앞에 `*` 를 붙여 따로 센다(new-assign-wide)
            made_of(&k, inner_at, c.at).or_else(|| wide.get(&k)?.as_ref().map(|t| format!("*{t}")))
        }) };
        // Ruby: `Foo.new(…).bar` — 받는 쪽이 곧바로 만들기 식이면 그 타입. 둘 다 `둘러싼 이름공간|타입` 꼴(resolve 의 new-var · new-direct)
        let made = if spec.conf.single_scope {
            // 둘러싼 클래스 · 모듈을 바깥부터 `.` 로 잇되, `class A::B` 한 줄 꼴은 한 칸(`A:B`) — Ruby 상수 풀이는 그 칸 하나만 보고 `A` 는 안 본다
            // 인스턴스 변수: 쓰는 자리가 모두 같은 `Foo.new`(nil 은 빼고)일 때. 앞에 `@` 를 붙여 따로 센다(new-ivar)
            let field = c.ivar.as_ref().filter(|k| !ivar_out.contains(&k.1)).and_then(|k| {
                let mut tys = ivars.get(k)?.values().filter(|t| *t != "nil");
                let first = tys.next().filter(|t| !t.is_empty() && !t.starts_with('.'))?;
                tys.all(|t| t == first).then_some(first)
            });
            let lex = ruby_lex(&holders, c.at);
            made.or(c.made_new.clone()).or(c.dsl.clone()).map(|t| format!("{lex}|{t}")).or_else(|| field.map(|t| format!("@{lex}|{t}")))
        } else {
            made
        };
        let made = if scoped { seen } else { made.or_else(|| lex.remove(&c.at)) };
        // new_vars: 받는 쪽이 변수 하나이고 거기 넣은 것이 모두 한 꾸러미의 new 면 그 꾸러미 이름 전체
        let put = c.recv_span.filter(|_| spec.conf.new_vars && !member && !c.new).and_then(|(a, b)| made_vars.type_at(src.get(a..b)?.strip_prefix('$')?, c.at)).map(String::from);
        let typed_only = typed_only || put.is_some();
        let made = put.or(made);
        // 받는 쪽이 값 글자(`[…].f()` · `/x/.test()`)거나 전역 값(`console.log()`)
        let made = made.or(c.lit).or_else(|| recv.as_ref().filter(|r| spec.conf.builtin_values.iter().any(|b| b == *r) && !own.contains(&spec.key(r.split('.').next().unwrap_or(r)))).cloned());
        // prove: 받는 쪽의 뿌리 글(typed.rs 머리 주석)
        let made = match &names {
            None => made,
            Some(names) => {
                let start = holders.iter().filter(|h| h.class_like && h.range.0 <= c.at && c.at < h.range.1).map(|h| h.range.0).max();
                let head = match (made, c.recv_span) {
                    (Some(t), _) => Some(format!(":{t}")),
                    (None, Some(span)) => Some(names.expr(span, span.0, start, 0)),
                    (None, None) => match c.full {
                        Some(full) if c.new => Some(names.expr(full, full.0, start, 0)),
                        Some(_) => Some("?".into()),
                        None => names.bare(&c.name, c.at, start),
                    },
                };
                // 둘러싼 클래스 — 부를 수 있는 정의 안이면 그 정의의 담는 곳이라 적지 않는다
                let outer = match (inner, start) {
                    (Some((_, d)), Some(s)) if s <= d.range.0 => None,
                    (Some(_), None) | (None, None) => None,
                    (_, Some(_)) => Some(enclosing((c.at, c.at + 1)).0.join(".")),
                };
                match (head, outer) {
                    (h, None) => h,
                    (h, Some(o)) => Some(format!("{}^{o}", h.unwrap_or_default())),
                }
            }
        };
        // anon_types: 익명 클래스 몸 안의 받는 쪽 없는 부름 · this. · super. 에는 둘러싼 몸들을 안쪽부터 붙인다
        let mine = recv.as_deref().is_none_or(|r| r.is_empty() || spec.conf.self_names.iter().any(|s| s == r));
        let made = if mine && !c.new && !anons.is_empty() {
            let list: Vec<String> = anons.iter().rev().filter(|a| a.0 < c.at && c.at < a.1).map(|a| format!("{}:{}:{}", a.2, a.3, a.4)).collect();
            if list.is_empty() { made } else { Some(format!("anon:{}", list.join("|"))) }
        } else {
            made
        };
        part.calls.push(Call { name: c.name, recv, line: c.line, new: c.new, owner, value: c.value, member, typed: c.typed, called: c.called, local, arity: c.arity, broken: c.broken, caller: inner_at.map(|i| i as u32), not_a_call: def_names.contains(&c.at) || in_nocall(c.at), eager: in_eager(c.at), unsure: in_unsure(c.at) || masked || astray, twin: c.twin, recv_call: recv_calls[i], made, body: c.body, inst: c.inst, typed_only });
    }
    part.imports = imports;
    part.rebinds = rebinds;
    vars.sort();
    vars.dedup();
    let mut bad: std::collections::HashSet<String> = std::collections::HashSet::new();
    for w in vars.windows(2) {
        if w[0].0 == w[1].0 {
            bad.insert(w[0].0.clone());
        }
    }
    // type_imports 면 버리지 않는다 — 적어 둔 꼴만 다른 같은 타입(org.x.Step · Step)인지는 가져오기를 보고 resolve 가 가린다
    part.vars = vars.into_iter().filter(|(n, _)| spec.conf.type_imports || !bad.contains(n)).collect();
    if spec.conf.last_def_wins {
        let def_starts: Vec<usize> = defs.iter().map(|d| d.range.0).collect();
        part.narrowed = still_bound(root, spec, &part, &def_starts, &call_starts);
    }
    facts.parts.push(part);

    let own = facts.parts.len() - 1;
    let mut lent: Vec<Import> = Vec::new();
    for (l, body, start, lends) in embeds {
        if depth >= 2 || specs.get(l).is_none_or(|s| s.language.is_none()) {
            continue;
        }
        if let Ok(mut sub) = extract(w, specs, l, &body, start, depth + 1) {
            sub.parts.iter_mut().filter(|p| specs[p.lang].family() == spec.family()).for_each(|p| p.unsigil(&spec.conf.page_sigil, &spec.conf.page_runes));
            if lends {
                lent.extend(sub.parts.iter().filter(|p| specs[p.lang].family() == spec.family()).flat_map(|p| p.imports.iter().cloned()));
            }
            facts.errors += sub.errors;
            facts.parts.extend(sub.parts);
        }
    }
    // 부품 파일: 화면 글의 식과 부품 태그를 스크립트가 가져온 이름으로 읽는다. 같은 가져오기를 두 몫이 가져도 줄은 하나다(file_rows 가 겹친 줄을 뺀다)
    if let Some(l) = specs.iter().position(|s| !spec.conf.page_lang.is_empty() && s.id == spec.conf.page_lang).filter(|_| !page.is_empty() || !facts.parts[own].calls.is_empty()) {
        let named: std::collections::HashSet<String> = lent.iter().filter(|i| !i.types).flat_map(|i| i.items.iter().chain(&i.alias)).cloned().collect();
        let has = |n: &str| named.contains(n);
        fn root(c: &Call) -> &str {
            c.recv.as_deref().map_or(c.name.as_str(), |r| r.split('.').next().unwrap_or(r))
        }
        w.lent = lent.iter().flat_map(|i| i.items.iter().chain(&i.alias)).cloned().collect();
        let sub = extract(w, specs, l, &crate::markup::script_of(src, &page), line0, depth + 1);
        w.lent.clear();
        if let Ok(sub) = sub {
            // 식을 이어 붙인 글이라 못 읽은 자리를 세지 않는다
            let mut parts = sub.parts;
            if let Some(p) = parts.first_mut() {
                // 화면 글이 묶은 이름은 가져온 이름을 가린다. 어디까지 가리는지는 보지 않는다 — 같은 이름을 두 뜻으로 쓰는 화면이면 모르는 것으로 둔다
                p.calls.iter_mut().filter(|c| page_names.contains(root(c)) || !page_sees && has(root(c))).for_each(|c| c.local = true);
                for (_, s, e) in page.iter().filter(|b| b.0 == crate::markup::Bit::Text) {
                    page_names.extend(crate::markup::arrow_names(&src[*s..*e]));
                }
                for mut c in std::mem::take(&mut facts.parts[own].calls) {
                    if c.name.contains('-') {
                        c.name = crate::markup::pascal(&c.name);
                    }
                    // <Ui.Root /> — 가져온 이름 Ui 가 받는 쪽이다
                    if let Some((of, name)) = c.name.rsplit_once('.').map(|(a, b)| (a.to_string(), b.to_string())) {
                        (c.recv, c.name) = (Some(of), name);
                    }
                    if has(root(&c)) && !page_names.contains(root(&c)) {
                        p.calls.push(c);
                    }
                }
                p.imports = lent;
                p.unsigil(&spec.conf.page_sigil, &spec.conf.page_runes);
            }
            facts.parts.extend(parts);
        }
    }
    Ok(facts)
}
