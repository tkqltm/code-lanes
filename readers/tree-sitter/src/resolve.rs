//! 파일들의 Facts → 쓰임 표 줄. 문법만 읽었으니 이름을 이어 붙이고, 줄마다 이은 방식(strategy)과 등급을 단다.
//!
//! 이은 방식(먼저 맞는 것 하나):
//! - 가져오기 줄: `import-path`(경로가 바로 파일) · `import-root`(`./` · `../` 경로가 쓴 파일 폴더에는 없고 roots 로만 맞음 — 짐작) · `import-suffix`(경로 꼬리가 같은 파일 하나) · `import-module`(모듈 이름이 파일 하나) · `import-many`(파일 2~3개)
//!   · `import-package`(꾸러미 이름 → 저장소 안 꾸러미 파일(pubspec.yaml)의 폴더, Dart `package:x/`. JS · TS 는 package.json 이 적은 들머리가 빌드한 뒤에 생기는 파일이라 그 바탕 글로 이은 것 — pkgjson.rs)
//!   · ModuleRule.item_target 이면 고른 이름 가져오기(`from pkg import x`)의 줄은 모듈 파일 대신 x 가 있는 파일(다시 내보낸 정의 · 하위 모듈, Python 차례)로 — 방식은 그대로
//! - 받는 쪽이 가져온 이름(`np.f`, `M.f`): `alias`(그 파일에 정의 있음) · `alias-file`(파일 하나로 갔지만 정의는 못 찾음)
//!   · `overload-file`(typed_overload 언어: 고른 정의와 타입으로만 갈리는 겹이름이 있다 — 정의 줄을 비워 파일까지만. 등급은 원래 방식의 것)
//!   · `value-member`(member_values: 한정어가 `X.v` 처럼 object 의 값을 거친다 — alias · qualified 로 찾은 곳을 짐작으로만)
//! - 받는 쪽이 아는 클래스 · 모듈 · 꾸러미 이름(`Foo.bar`, `A::f`, `acme.v1.Money`): `qualified`(받는 쪽 조각과 정의의 담는 곳 꼬리가 맞을 때)
//!   · qual_visible 언어는 과녁 파일이 이 파일에 보일 때만(가져온 · 같은 꾸러미 파일) — 그 이름의 담는 정의가 하나도 안 보이면 변수로 보고 아래로
//!   (받는 쪽이 꾸러미 · 이름공간 이름과 같으면 변수여도 멈춤). 남이 못 가져오는 private_files(Go _test.go)는 다른 꾸러미에서 보이지 않는다
//!   · `qualified-chain`(qual_chain 언어): 받는 쪽이 값을 거친다(여러 조각 `a.B` · self 를 뗀 필드 · 부름 결과 `f()`) — 꼬리 이름 B 가
//!   어떤 타입 이름과 같다는 것뿐이라 짐작(INFERRED). Go `ln.Addr().String()` 의 Addr 는 메서드이지 netip.Addr 가 아니다
//!   · 가져온 이름 길에서도(모든 언어) 값 식이 별칭 · 고른 이름 너머를 거치면(`p.Default.f()` · `p.New().f()`) `qualified-chain` —
//!   담는 곳이 뒤 조각 그대로인 정의(`p.Kit.mend` · 메서드 식 `p.T.M`)와, 타입 이름의 상수 · 정적 멤버(Java `Foo.X.f`)를 거쳐 그 타입
//!   (또는 이름 댄 안쪽 타입) 안에 있는 정의만 `alias`
//!   · `qualified-var`(qual_var 언어): 받는 쪽 이름이 부름을 둘러싼 함수 안(또는 이 파일 맨 위)의 값 이름(@value)이다 — 변수 이름이
//!   타입 이름과 같다는 것뿐이라 짐작(INFERRED). Go `func endSpan(span *Span) { span.End() }` 의 span 은 타입 span 이 아니다
//! - 받는 쪽이 변수: `unique-method`(그 이름의 메서드가 저장소에 하나)
//! - 받는 쪽이 self · this(또는 Java · C# 처럼 bare=self 인 언어의 받는 쪽 없는 부름): `inherited`(부모 클래스에 정의)
//!   · 못 찾으면 self 는 `unique-method`, bare=self 는 `item`(static import)만 보고 멈춘다
//! - 받는 쪽 없음: `item`(가져온 이름) · `item-file` · `imported`(가져온 파일에 정의) · `same-package`(같은 꾸러미 · 폴더) · `imported-scope`(using · import a.b.* 로 연 이름공간)
//!   · `forward`(가져온 모듈의 칸이 다른 모듈의 칸을 그대로 넣은 것이라 그 정의까지 따라감 — `@forward`) · `reexport`(가져온 파일이 다시 내보낸 것을 따라가 찾음 — 연 가져오기는 @export 로 적은 다시 내보내기만 따라간다) · `unique-global`(scope=global 언어에서 그 이름이 저장소에 하나)
//!   · `component`(가져온 것이 부품 파일(page_lang — Vue · Svelte · Astro)의 기본 내보내기 — 파일 전체가 그 부품이라 정의 줄 없이 파일로)
//!   · es_exports 언어는 골라 받은 이름을 ECMAScript 의 차례대로 끝까지 따라가 닿은 정의 하나로만 잇는다(View::es_export)
//!   scope=file · package 언어는 가져온 것 · 같은 꾸러미에서 못 찾으면 멈춘다(밖 라이브러리 · 내장 함수일 것).
//! - 받는 쪽이 변수인데 그 이름 메서드가 2~3 곳이면, 이 파일이 가져온 파일 안에 하나뿐일 때 `imported-method`
//! - 2~3 곳이면 `ambiguous`(곳마다 한 줄). 더 많으면 줄을 내지 않는다.
//! - GWT super-source 파일(gwt.rs)은 그 모듈을 함께 컴파일하는 GWT 소스에서만 있는 파일이다. 모든 방식에 같다 — 표의 접근자가 거른다.
//!   다만 이름만 보는 짐작(unique-method · imported-method)의 「몇 곳인가」는 가리기 전 수로도 따진다 — 가렸다고 줄이 늘지 않게
//!
//! 등급(grade)은 방식으로 정한다 — 정확한 읽개가 있는 언어에서 잰 정밀도로 고른다(GRADES). 방식과 상관없이 내리는 것은 둘:
//! 짐작으로만 가져온 파일(weak), 선언뿐인 과녁(Conf.decl_unsure — Ada 명세의 선언 · renames).
//! 문법이 못 읽은 자리(ERROR 노드 바로 밑)에서 나온 줄은 따로 내리지 않는다 — 12-11 에 그 규칙이 내리는 348 줄을 모두 열어 보니 맞음 342 · 틀림 6 이었고,
//! 틀린 6 줄은 lang.json grades(언어 × 방식, 손검사로 정함)로 이미 INFERRED 였다. 못 읽은 자리는 dump 에 '못읽음' 으로만 찍는다.

mod climb;
mod members;
mod ml;
pub(crate) use members::COND_TWIN;
mod prove;
mod prove_decl;

use crate::extract::{Arm, Facts, Import, Lazy, Part, FORWARD, PRIVATE, REQUIRE, SHOWN};
use crate::laps::Laps;
use crate::spec::{Kind, Spec};
use crate::tables::{global_key, At, DefRef, Defs, Fam, ImportShape, Keys, View};
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Instant;

/// bases_full 에 얹은 Ruby 표시 — 어느 이름이 부모 클래스이고(`super:`) 섞은 모듈이 몇째인가(`mix:`). 이름 그대로도 따로 들어 있다
fn mark(b: &str) -> bool {
    b.starts_with("super:") || b.starts_with("mix:")
}

/// 시험 파일의 자리인가 — 시험 폴더 안이거나 이름에 `.test.` · `.spec.` 이 들었다(JS · TS 의 버릇)
fn in_tests(path: &str) -> bool {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    dir.split('/').any(|s| matches!(s, "test" | "tests" | "__tests__" | "__mocks__" | "spec" | "specs" | "e2e" | "fixtures")) || [".test.", ".spec."].iter().any(|t| name.contains(t))
}

/// 모듈이 그 이름으로 내놓는 것(View::es_export)
#[derive(Clone, Debug, PartialEq, Eq)]
enum Es {
    Def(DefRef),
    /// 부품 파일의 default — 파일 전체가 그 부품이라 정의 줄이 없다
    Part(u32),
    /// 모듈 전체(`export * as key from './m'`)
    Space(u32),
    /// 이 파일까지만 안다 — 함수도 클래스도 아닌 값, 저장소 밖에서 받아 그대로 내놓은 것, ES 모듈인데 내놓지 않은 이름
    Value(u32),
    /// `export *` 둘 이상이 다른 것을 준다
    Many(Vec<DefRef>),
    /// 모른다 — 내놓는 이름을 적지 않는 파일(CommonJS · 선언 파일)에서 못 찾았거나, `export *` 로 물은 모듈에 없다
    None,
    /// 다 보지 못했다(ES_FILES) — 찾은 것이 있어도 믿지 않는다
    Cut,
}

/// (가져온 모듈, 저쪽에서의 이름, 그것이 닿은 것)
type EsAt = (u32, String, Es);

/// 같은 이름으로 온 것들을 하나로 — 정의가 있으면 정의만 보고(타입 · 값이 같은 이름을 나눠 쓴다), 다른 정의가 둘 이상이면 Many
fn es_one(found: Vec<Es>) -> Es {
    let mut defs: Vec<DefRef> = Vec::new();
    let mut rest = Es::None;
    for x in found {
        match x {
            Es::Cut => return Es::Cut,
            Es::Def(d) => defs.push(d),
            Es::Many(v) => defs.extend(v),
            Es::None => {}
            x if rest == Es::None => rest = x,
            _ => {}
        }
    }
    defs.sort_by_key(|d| (d.file, d.part, d.def));
    defs.dedup();
    match defs[..] {
        [] => rest,
        [d] => Es::Def(d),
        _ => Es::Many(defs),
    }
}

/// `import * as x` · `export * as x` 의 진짜 이름 자리에 적는 글(Import.renamed)
const ES_ALL: &str = "*";
const ES_DEFAULT: &str = "default";
/// es_export 가 한 이름을 찾아 도는 파일 수의 윗선
const ES_FILES: usize = 1024;
/// es_export 가 지나온 (모듈 파일, 이름)
type EsSeen = HashSet<(u32, String)>;

/// 섞은 모듈에서 찾은 답(View::mixed)
enum Mixed {
    /// (그 모듈의 경로, 정의)
    Hit(String, Vec<DefRef>),
    /// 둘 이상이 두었거나, 찾았지만 모르는 모듈과 차례를 못 가림
    Many,
    /// 없음
    None,
    /// 모르는 모듈이 있어 모름
    Unknown,
}

/// 방식 → 등급. EXTRACTED 만 지도에 그린다. 잰 값은 따로 기록한다.
pub const GRADES: &[(&str, &str)] = &[
    ("import-path", "EXTRACTED"),
    ("import-root", "INFERRED"),
    ("import-module", "EXTRACTED"),
    ("import-suffix", "INFERRED"),
    ("import-many", "AMBIGUOUS"),
    ("import-package", "INFERRED"),
    ("alias", "EXTRACTED"),
    ("alias-file", "INFERRED"),
    ("item", "EXTRACTED"),
    ("item-file", "INFERRED"),
    ("component", "EXTRACTED"),
    ("imported", "EXTRACTED"),
    ("qualified", "EXTRACTED"),
    ("qualified-chain", "INFERRED"),
    ("return-type", "INFERRED"),
    ("qualified-var", "INFERRED"),
    ("value-class", "INFERRED"),
    ("same-package", "INFERRED"),
    ("new-same-package", "INFERRED"),
    ("imported-scope", "INFERRED"),
    ("new-imported-scope", "INFERRED"),
    ("reexport", "INFERRED"),
    ("forward", "INFERRED"),
    ("imported-method", "INFERRED"),
    ("unique-global", "INFERRED"),
    ("unique-method", "INFERRED"),
    ("inherited", "INFERRED"),
    ("inherited-loose", "INFERRED"),
    ("alias-parent", "INFERRED"),
    ("qualified-parent", "INFERRED"),
    ("value-member", "INFERRED"),
    ("self-type", "INFERRED"),
    ("body-single", "INFERRED"),
    ("inst-scope", "INFERRED"),
    ("block-self", "INFERRED"),
    ("block-nested", "INFERRED"),
    ("block-hook", "INFERRED"),
    ("block-new", "INFERRED"),
    ("singleton-new", "INFERRED"),
    ("inst-block", "INFERRED"),
    ("new-var", "INFERRED"),
    ("new-ivar", "INFERRED"),
    ("new-direct", "INFERRED"),
    ("self-type-loose", "INFERRED"),
    ("typed-var", "INFERRED"),
    ("typed-var-multi", "INFERRED"),
    ("typed-var-multi-loose", "INFERRED"),
    ("return-type-var", "INFERRED"),
    ("return-type-own", "INFERRED"),
    ("new-member", "INFERRED"),
    ("typed-var-strict", "INFERRED"),
    ("new-assign", "INFERRED"),
    ("new-assign-loose", "INFERRED"),
    ("new-assign-wide", "INFERRED"),
    ("field-type", "INFERRED"),
    ("field-type-loose", "INFERRED"),
    ("field-type-reexport", "INFERRED"),
    ("new-assign-reexport", "INFERRED"),
    ("field-type-none", "INFERRED"),
    ("field-type-none-loose", "INFERRED"),
    ("typed-new", "INFERRED"),
    ("typed-self", "INFERRED"),
    ("typed-recv", "INFERRED"),
    ("typed-static", "INFERRED"),
    ("typed-chain", "INFERRED"),
    ("typed-func", "INFERRED"),
    ("ambiguous", "AMBIGUOUS"),
];

/// 정의의 매개변수 수와 부름의 인자 수가 맞는 정도: 0 맞음 · 1 모름 · 2 안 맞음
pub(crate) fn arity_fit(def: Option<(u16, u16)>, call: Option<u16>) -> u8 {
    match (def, call) {
        (Some((crate::extract::LEAST_UNKNOWN, hi)), Some(n)) if n < hi => 1,
        (Some((crate::extract::LEAST_UNKNOWN, hi)), Some(n)) if n == hi => 0,
        (Some((lo, hi)), Some(n)) => {
            if lo <= n && n <= hi {
                0
            } else {
                2
            }
        }
        _ => 1,
    }
}

/// 정의가 든 모듈 자리(바깥부터)가 want 로 끝나는가. data 이름은 적어도, 안 적어도 닿는다(생성자는 바깥에서도 보인다)
fn ends_in(layout: &[(String, bool)], want: &[String], key: &dyn Fn(&str) -> String) -> bool {
    let Some((w, wrest)) = want.split_last() else { return true };
    let Some(((name, data), rest)) = layout.split_last() else { return false };
    (key(name) == *w && ends_in(rest, wrest, key)) || (*data && ends_in(rest, want, key))
}

pub fn grade(strategy: &str) -> &'static str {
    GRADES.iter().find(|(s, _)| *s == strategy).map_or("AMBIGUOUS", |(_, g)| g)
}

/// 풀 때 고를 것
#[derive(Clone, Copy, Default)]
pub struct ResolveOpts<'a> {
    /// 이 파일들에서 쓴 줄만 낸다(None = 모두). 이름 잇기는 늘 목록 전체로 한다
    pub emit: Option<&'a HashSet<String>>,
    /// 가져오기 풀기 · 줄 만들기에 쓸 스레드 수(0 = 저절로, par.rs). 낸 줄은 수와 상관없이 같다
    pub threads: usize,
}

/// 읽은 파일들 → 쓰임 표 줄. files 의 차례가 파일 번호가 되지만, 낸 줄은 차례와 상관없이 정렬돼 있다.
pub fn resolve(specs: &[Spec], files: &[FileFacts], o: &ResolveOpts, laps: &mut Laps) -> Vec<Row> {
    let repo = crate::incr::Repo::new(specs, files, o.threads, laps);
    let rows = repo.rows(o, laps);
    let clock = Instant::now();
    drop(repo);
    laps.add("free-repo", clock);
    rows
}

/// 읽은 파일
pub struct FileFacts {
    pub path: String,
    pub facts: Facts,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub from: String,
    pub line: u32,
    pub to: String,
    pub name: String,
    pub kind: &'static str,
    pub defline: Option<u32>,
    pub strategy: &'static str,
    pub grade: &'static str,
}

impl Row {
    /// 쓰임 표 한 줄(줄바꿈 없이)을 out 뒤에 쓴다 — 칸은 report.rs
    pub fn write_tsv(&self, out: &mut String) {
        use std::fmt::Write;
        // String 에 쓰기는 실패하지 않는다
        let _ = write!(out, "{}\t{}\t{}\t{}\t{}\t", self.from, self.line, self.to, self.name, self.kind);
        if let Some(l) = self.defline {
            let _ = write!(out, "{l}");
        }
        let _ = write!(out, "\t{}\t{}", self.grade, self.strategy);
    }
}

/// 모듈 안에서 고른 이름을 찾은 결과(View::item_in)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Found {
    /// 그 이름이 있는 파일
    File(u32),
    /// 가져오기 · 정의는 없고 그 파일(여럿이면 MANY)이 대입한다 — `*` 로 연 파일에서 나오면 보이지 않는 후보가 있는 것
    Var(u32),
    /// 이 파일에 가져오기 · 정의 · 대입이 없다(없는 이름이거나 못 읽는 꼴)
    Here,
    /// 따라가다 저장소 밖 · 여러 곳 · 엇갈림을 만남
    Lost,
}

/// Found::Var — 대입하는 파일이 둘 이상
const MANY: u32 = u32::MAX;

/// 한 벌의 답 — branch = 갈래(`if` 의 한쪽) 안 가져오기로만 얻었다
#[derive(Clone, Copy)]
struct Ans {
    found: Found,
    branch: bool,
}

impl Ans {
    const fn of(found: Found) -> Ans {
        Ans { found, branch: false }
    }
}

/// `*` 로 연 파일 안의 답 — (그 가져오기를 세기 시작하는 벌, 갈래, 뒤에 다시 대입하는가, 벌마다의 답)
type StarAns = (usize, Arm, bool, [Ans; TIERS]);
// 적어 둔 타입 글을 이 파일에서 푼 곳 — Err 면 저장소 밖 타입, Ok(None) 이면 못 풂
type TypeHome = Result<Option<BTreeSet<u32>>, ()>;

/// View::item_found 의 답 기억 — (언어, 모듈 파일, 고른 이름) → (찾은 결과, 그것을 찾으며 읽은 열쇠)
pub(crate) type ItemMemo = HashMap<(usize, u32, String), (Found, Keys)>;

/// View::item_tiers 의 벌 수 — 0 실행 · 1 타입 검사기 · 2 마지막(함수 몸 안까지)
const TIERS: usize = 3;

/// 가져오기를 세기 시작하는 벌(View::item_tiers) — 실행되는 것은 모든 벌에서, `if TYPE_CHECKING:` 안은 1 벌부터, 함수 몸 안은 2 벌에서만
fn tier_of(lazy: Lazy) -> usize {
    match lazy {
        Lazy::No => 0,
        Lazy::Cond => 1,
        Lazy::Body => 2,
    }
}

/// 벌마다의 답 가운데 upto 벌까지에서 처음 나온 파일 · Lost. 없으면 대입(Var), 그것도 없으면 Here
fn first_tier(tiers: &[Ans; TIERS], upto: usize) -> Ans {
    let some = &tiers[..=upto];
    some.iter().find(|a| matches!(a.found, Found::File(_) | Found::Lost)).or_else(|| some.iter().find(|a| matches!(a.found, Found::Var(_)))).copied().unwrap_or(Ans::of(Found::Here))
}

/// 가져오기 하나를 푼 것
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Res {
    targets: Vec<u32>,
    /// 이름공간(여러 파일)을 연 것 — 줄은 내지 않고 보이는 범위만 넓힌다
    scope: bool,
    /// 저장소 밖(못 찾음)
    external: bool,
    strategy: &'static str,
}

/// emit 은 후보를 0 · 1 · 2~3 · 그보다 많음으로만 가른다 — 서로 다른 파일이 이만큼이면 더 찾지 않는다
const ENOUGH: usize = 4;

/// 한 클래스의 부모를 따라 올라가는 윗선(대) — 이름이 돌고 도는 저장소에서 멈추게
const CHAIN: usize = 12;

/// 파일을 좁히는 집합이 정의 목록보다 이 배수보다 더 작으면, 목록을 훑지 않고 집합의 파일 자리만 찾아본다
const SPARSE: usize = 16;

/// 후보를 둘 파일들
#[derive(Clone, Copy)]
enum Only<'s> {
    All,
    Set(&'s BTreeSet<u32>),
    /// 두 집합 가운데 어느 하나에 든 파일
    Either(&'s BTreeSet<u32>, &'s BTreeSet<u32>),
}

/// list(파일 차례) 가운데 only 파일의 keep 을 지난 정의를 파일마다 하나(choose 가 그 파일 것들에서 고른다) — limit 파일에서 멈춘다.
/// 낸 차례는 파일 번호 차례
fn per_file(list: Defs, only: Only, mut keep: impl FnMut(DefRef) -> bool, choose: impl Fn(&[DefRef]) -> DefRef, limit: usize) -> Vec<DefRef> {
    let mut out: Vec<DefRef> = Vec::new();
    let mut group: Vec<DefRef> = Vec::new();
    let sparse = |files: usize| files * SPARSE < list.len();
    let files: Option<Box<dyn Iterator<Item = u32> + '_>> = match only {
        Only::Set(s) if sparse(s.len()) => Some(Box::new(s.iter().copied())),
        Only::Either(a, b) if sparse(a.len() + b.len()) => Some(Box::new(a.union(b).copied())),
        _ => None,
    };
    match files {
        Some(files) => {
            for f in files {
                group.clear();
                group.extend(list.clone().in_file(f).filter(|&d| keep(d)));
                if !group.is_empty() {
                    out.push(choose(&group));
                    if out.len() >= limit {
                        break;
                    }
                }
            }
        }
        None => {
            let inside = |f: u32| match only {
                Only::All => true,
                Only::Set(s) => s.contains(&f),
                Only::Either(a, b) => a.contains(&f) || b.contains(&f),
            };
            for d in list {
                // 다음 파일로 넘어가면 앞 파일의 것을 고른다
                if group.first().is_some_and(|g| g.file != d.file) {
                    out.push(choose(&group));
                    group.clear();
                    if out.len() >= limit {
                        return out;
                    }
                }
                if inside(d.file) && keep(d) {
                    group.push(d);
                }
            }
            if !group.is_empty() {
                out.push(choose(&group));
            }
        }
    }
    out
}

/// list 가운데 files 에 든 파일의 정의 모두(파일 차례)
fn within(list: Defs, files: &BTreeSet<u32>) -> Vec<DefRef> {
    if files.len() * SPARSE < list.len() {
        files.iter().flat_map(|&f| list.clone().in_file(f)).collect()
    } else {
        list.filter(|d| files.contains(&d.file)).collect()
    }
}

/// 모듈 글을 조각으로(나누는 글 · "*" · 빈 조각 뺌, 글자 그대로)
pub(crate) fn mod_segs<'s>(m: &'s str, msep: &[&str]) -> Vec<&'s str> {
    let mut out = vec![m];
    for s in msep {
        out = out.into_iter().flat_map(|x| x.split(s)).collect();
    }
    out.into_iter().filter(|x| !x.is_empty() && *x != "*").collect()
}

pub(crate) fn msep_of(rule: &crate::spec::ModuleRule) -> Vec<&str> {
    if rule.seps.is_empty() {
        vec!["::", ".", "/"]
    } else {
        rule.seps.iter().map(String::as_str).collect()
    }
}

pub(crate) fn dir_of(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}

/// a/./b/../c → a/c. 뿌리 밖으로 나가면 None.
pub(crate) fn norm(p: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for s in p.split('/') {
        match s {
            "" | "." => {}
            ".." => {
                out.pop()?;
            }
            s => out.push(s),
        }
    }
    Some(out.join("/"))
}

pub(crate) fn join(a: &str, b: &str) -> String {
    if a.is_empty() {
        b.to_string()
    } else if b.is_empty() {
        a.to_string()
    } else {
        format!("{a}/{b}")
    }
}

fn snake(s: &str) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// 푸는 일 — 표 · 남의 파일은 View 의 접근자(tables.rs)로만 읽는다
impl<'r> View<'r> {
    /// 지금 파일(begin)의 [몫][가져오기] 를 푼다. 이 파일에서 앞서 묶은 모듈 이름이 파일보다 먼저(ModuleRule.local_first — 제 파일 것만 본다)
    pub(crate) fn imports_of(&self) -> Vec<Vec<Res>> {
        let (fi, f) = (self.me(), self.own());
        f.facts
            .parts
            .iter()
            .map(|part| {
                let spec = &self.specs[part.lang];
                let mut res: Vec<Res> = part.imports.iter().map(|imp| self.resolve_import(&f.path, spec, imp)).collect();
                if !spec.conf.module.local_first {
                    return res;
                }
                let msep = msep_of(&spec.conf.module);
                // (이름 열쇠, 줄, 별칭 가져오기 번호 — 없으면 이 파일의 모듈 정의)
                let mut binds: Vec<(String, u32, Option<usize>)> = part.defs.iter().filter(|d| d.kind == Kind::Module).map(|d| (spec.key(&d.name), d.line, None)).collect();
                binds.extend(part.imports.iter().enumerate().filter_map(|(ii, imp)| imp.alias.as_ref().map(|a| (spec.key(a), imp.line, Some(ii)))));
                if binds.is_empty() {
                    return res;
                }
                for (ii, imp) in part.imports.iter().enumerate() {
                    let Some(m) = imp.module.as_deref().filter(|_| imp.alias.is_none()) else { continue };
                    let Some(first) = mod_segs(m, &msep).first().map(|s| spec.key(s)) else { continue };
                    // 가장 가까이 앞선 묶기
                    let Some((_, _, j)) = binds.iter().filter(|(k, l, _)| *k == first && *l <= imp.line).max_by_key(|(_, l, _)| *l) else { continue };
                    res[ii] = match j {
                        Some(j) => res[*j].clone(),
                        None => Res { targets: vec![fi], strategy: "import-module", ..Default::default() },
                    };
                }
                res
            })
            .collect()
    }

    /// 파일들 가운데 from 과 앞 폴더가 가장 길게 같은 것 하나(nearest_copy) — 그런 것이 하나가 아니면 그대로
    fn nearest_copy(&self, files: Vec<u32>, from: &str) -> Vec<u32> {
        if files.len() < 2 {
            return files;
        }
        let common = |f: u32| dir_of(self.path(f)).split('/').zip(dir_of(from).split('/')).take_while(|(a, b)| a == b).count();
        let best = files.iter().map(|&f| common(f)).max().unwrap_or(0);
        let near: Vec<u32> = files.iter().copied().filter(|&f| common(f) == best).collect();
        if near.len() == 1 {
            near
        } else {
            files
        }
    }

    /// 꾸러미 이름 → 꾸러미 폴더. 같은 이름이 여럿이면 쓴 파일을 담은 가장 깊은 것, 담은 것이 없으면 하나뿐일 때만.
    fn pkg_dir(&self, name: &str, from: &str) -> Option<String> {
        let ds = self.pkg_dirs(name)?;
        let inside = ds.iter().filter(|d| d.is_empty() || from.starts_with(&format!("{d}/"))).max_by_key(|d| d.len());
        inside.or_else(|| (ds.len() == 1).then(|| &ds[0])).cloned()
    }

    /// 경로 하나를 파일로(글 그대로 · 확장자 붙이기 · 폴더 안 index · 폴더 통째)
    fn try_path(&self, base: &str, exts: &[String], index: &[String], dirs: bool) -> Vec<u32> {
        let Some(base) = norm(base) else { return Vec::new() };
        if let Some(f) = self.file(&base) {
            return vec![f];
        }
        for e in exts {
            if let Some(f) = self.file(&format!("{base}{e}")) {
                return vec![f];
            }
        }
        for ix in index {
            if let Some(f) = self.file(&join(&base, ix)) {
                return vec![f];
            }
        }
        if dirs {
            if let Some(fs) = self.dir_files(&base) {
                return fs.to_vec();
            }
        }
        Vec::new()
    }

    /// 경로 꼬리가 tail 인 파일들(확장자를 붙여 보며)
    fn by_suffix(&self, tail: &str, exts: &[String]) -> Vec<u32> {
        let tail = tail.trim_start_matches("./").trim_start_matches("../");
        let Some(tail) = norm(tail) else { return Vec::new() };
        if tail.is_empty() {
            return Vec::new();
        }
        let mut out = BTreeSet::new();
        for cand in std::iter::once(tail.clone()).chain(exts.iter().map(|e| format!("{tail}{e}"))) {
            let base = cand.rsplit('/').next().unwrap_or(&cand).to_lowercase();
            for &f in self.base_files(&base) {
                let p = self.path(f);
                if p == cand || p.ends_with(&format!("/{cand}")) {
                    out.insert(f);
                }
            }
        }
        out.into_iter().collect()
    }

    fn resolve_import(&self, from: &str, spec: &Spec, imp: &Import) -> Res {
        let own_exts: Vec<String> = spec.conf.exts.clone();
        let found = |targets: Vec<u32>, strategy: &'static str| -> Res {
            let scope = targets.len() > 3 || (targets.len() > 1 && strategy == "import-module");
            Res { scope, external: targets.is_empty(), strategy: if targets.len() > 1 && !scope { "import-many" } else { strategy }, targets }
        };
        if let (Some(name), true) = (&imp.path, spec.conf.module_scopes) {
            return match self.module_unit(spec, from, name) {
                Some(ml::Unit::File(f, sure)) => found(vec![f], if sure { "import-path" } else { "import-suffix" }),
                Some(ml::Unit::Many(fs)) if fs.len() <= 3 => found(fs, "import-suffix"),
                _ => Res { external: true, ..Default::default() },
            };
        }
        if let Some(p) = &imp.path {
            let rule = &spec.conf.path;
            let mut p = if rule.backslash { p.replace('\\', "/") } else { p.clone() };
            let for_types = imp.types || spec.declares_only(from);
            let index = if for_types && !rule.decl_index.is_empty() { &rule.decl_index } else { &rule.index };
            let exts = if for_types && !rule.decl_exts.is_empty() { &rule.decl_exts } else { &rule.exts };
            let exts: Vec<String> = if exts.is_empty() { own_exts.clone() } else { exts.clone() };
            let dirs = rule.index.iter().any(|x| x == "*");
            // 꾸러미 가져오기(package:x/a.dart) — 저장소 안 꾸러미 x 의 pkg_dir 에서
            if let Some(rest) = p.strip_prefix(rule.pkg_prefix.as_str()).filter(|_| !rule.pkg_prefix.is_empty()) {
                let (name, sub) = rest.split_once('/').unwrap_or((rest, ""));
                let t = self.pkg_dir(name, from).map(|d| self.try_path(&join(&join(&d, &rule.pkg_dir), sub), &exts, &rule.index, dirs)).unwrap_or_default();
                return if t.is_empty() { Res { external: true, ..Default::default() } } else { found(t, "import-package") };
            }
            let mut mapped_root = false; // prefix_map 이 만든 앞 "/" = 저장소 뿌리
            if let Some(t) = rule.tsconfig.then(|| self.alias_path(from, &p)).flatten() {
                (p, mapped_root) = (format!("/{t}"), true);
            } else if let Some((f, sure)) = rule.tsconfig.then(|| self.package_file(from, &p)).flatten() {
                // 빌드한 뒤에 생기는 들머리는 그 바탕 글로 이었다 — 줄의 방식으로 가른다
                return found(vec![f], if sure { "import-path" } else { "import-package" });
            }
            let mut unread_prefix = true; // 바꾼 앞머리가 적은 그 폴더를 뜻하는가(PathRule::unread_when)
            for (k, v) in &rule.prefix_map {
                if let Some(rest) = p.strip_prefix(k.as_str()) {
                    mapped_root = v.starts_with('/');
                    let index = |name: &str| rule.index.iter().any(|x| x == name);
                    unread_prefix = match rule.unread_when.get(k).map(String::as_str) {
                        None => true,
                        Some("root_file") => index(from),
                        Some("root_index") => rule.index.iter().any(|x| self.file(x).is_some()),
                        Some("index_file") => index(from.rsplit('/').next().unwrap_or(from)),
                        Some(_) => false,
                    };
                    p = format!("{v}{rest}");
                    break;
                }
            }
            let mut bases = Vec::new();
            if let Some(abs) = p.strip_prefix('/') {
                bases.push(abs.to_string());
            } else if rule.dot_relative {
                // . · .. · ./ · ../ 만 쓴 파일 폴더에서, 나머지는 roots 에서만
                if p == "." || p == ".." || p.starts_with("./") || p.starts_with("../") {
                    bases.push(join(dir_of(from), &p));
                } else {
                    bases.extend(rule.roots.iter().map(|r| join(r, &p)));
                }
            } else {
                bases.push(join(dir_of(from), &p));
                for r in &rule.roots {
                    bases.push(join(r, &p));
                }
            }
            // ./ · ../ 는 쓴 파일 폴더 기준이라고 적은 경로다 — 거기서 못 찾고 roots 로만 맞으면 짐작(import-root).
            // PHP 의 "/" 는 prefix_map 이 뿌리 밖 "../…" 로 바꿔 어느 base 로도 맞지 않고 꼬리 찾기로 간다.
            let dotted = p.starts_with("./") || p.starts_with("../");
            for (i, b) in bases.iter().enumerate() {
                // 선언(x.d.ts)은 적은 그대로의 파일(x.js)이 없을 때만 — 돌 때 불리는 것은 코드다
                let source = |told: bool| -> Vec<u32> {
                    let at = norm(b).unwrap_or_default();
                    rule.built_exts.iter().filter_map(|(built, src)| Some((at.strip_suffix(built.as_str())?, src))).find_map(|(stem, src)| src.iter().filter(|e| told || !e.starts_with(".d.")).find_map(|e| self.file(&format!("{stem}{e}")))).into_iter().collect()
                };
                let mut t = if rule.built_first { source(false) } else { Vec::new() };
                if t.is_empty() {
                    t = self.try_path(b, &exts, index, dirs);
                }
                if t.is_empty() {
                    t = source(true);
                }
                if !t.is_empty() {
                    if i > 0 && dotted {
                        return found(t, "import-root");
                    }
                    // dup_tail: 적은 경로가 꼬리인 파일이 저장소에 또 있으면 쓴 파일 폴더의 것이 맞는지 모른다 — 짐작
                    let dup = rule.dup_tail && self.by_suffix(&p, &exts).len() > 1;
                    return found(t, if dup { "import-suffix" } else { "import-path" });
                }
            }
            // 읽지 않는 파일은 위에서 못 찾았을 때, 적은 경로 글 그대로만(확장자 · index 없음). 모듈 · 머리 이름은 닿지 않는다(PathRule::unread)
            if !imp.tail && unread_prefix && rule.may_be_unread(&p, mapped_root) {
                for (i, b) in bases.iter().enumerate() {
                    if let Some(t) = norm(b).and_then(|b| self.unread_file(&b)) {
                        return found(vec![t], if i > 0 && dotted { "import-root" } else { "import-path" });
                    }
                }
            }
            if rule.suffix {
                let t = self.by_suffix(&p, &exts);
                if !t.is_empty() && t.len() <= 3 {
                    return found(t, "import-suffix");
                }
            }
            return Res { external: true, ..Default::default() };
        }
        let Some(m) = &imp.module else { return Res { external: true, ..Default::default() } };
        let rule = &spec.conf.module;
        // 앞 점(.a.b) = 쓴 파일 폴더에서(파이썬 상대 가져오기)
        let dots = m.chars().take_while(|c| *c == '.').count();
        let body = &m[dots..];
        let msep: Vec<&str> = msep_of(rule);
        let mut segs_text = body.to_string();
        for s in &msep {
            segs_text = segs_text.replace(s, "/");
        }
        let segs: Vec<String> = segs_text
            .split('/')
            .filter(|s| !s.is_empty() && *s != "*")
            .map(|s| match rule.case.as_str() {
                "lower" => s.to_lowercase(),
                "snake" => snake(s),
                "kebab" => snake(s).replace('_', "-"),
                _ => s.to_string(),
            })
            .collect();
        let exts: Vec<String> = if rule.exts.is_empty() { own_exts } else { rule.exts.clone() };
        let dirs = rule.index.iter().any(|x| x == "*");
        if dots > 0 {
            let mut d = dir_of(from).to_string();
            for _ in 1..dots {
                d = dir_of(&d).to_string();
            }
            let t = self.try_path(&join(&d, &segs.join("/")), &exts, &rule.index, dirs);
            return if t.is_empty() { Res { external: true, ..Default::default() } } else { found(t, "import-module") };
        }
        // 닻(crate · self · super) · 지금 모듈 폴더 · 배운 앞머리 — 뒤 조각은 모듈 안 이름일 수 있어 2 개까지 떼어 본다
        let try_tail = |base: &str, segs: &[String], strategy: &'static str| -> Option<Res> {
            for drop in 0..=2.min(segs.len()) {
                let rel = segs[..segs.len() - drop].join("/");
                // 조각이 다 떨어지면 base 폴더 자체가 모듈(store/ → store.rs · store/mod.rs · lib.rs)
                let mut t = self.try_path(&join(base, &rel), &exts, &rule.index, dirs);
                if t.is_empty() && rel.is_empty() {
                    t = rule.root_files.iter().filter_map(|f| self.file(&join(base, f))).take(1).collect();
                }
                if !t.is_empty() {
                    return Some(found(t, strategy));
                }
            }
            None
        };
        let first = segs.first().map(String::as_str).unwrap_or("");
        let mdir = {
            let name = from.rsplit('/').next().unwrap_or(from);
            if rule.index.iter().chain(&rule.root_files).any(|x| x == name) {
                dir_of(from).to_string()
            } else {
                join(dir_of(from), name.split('.').next().unwrap_or(name))
            }
        };
        if !rule.root_word.is_empty() && first == rule.root_word {
            let mut d = dir_of(from).to_string();
            let root = loop {
                if rule.root_files.iter().any(|f| self.file(&join(&d, f)).is_some()) {
                    break Some(d.clone());
                }
                if d.is_empty() {
                    break None;
                }
                d = dir_of(&d).to_string();
            };
            if let Some(root) = root {
                return try_tail(&root, &segs[1..], "import-module").unwrap_or(Res { external: true, ..Default::default() });
            }
        }
        if !rule.self_word.is_empty() && first == rule.self_word {
            return try_tail(&mdir, &segs[1..], "import-module").unwrap_or(Res { external: true, ..Default::default() });
        }
        if !rule.parent_word.is_empty() && first == rule.parent_word {
            let ups = segs.iter().take_while(|s| **s == rule.parent_word).count();
            let mut d = mdir.clone();
            for _ in 0..ups {
                d = dir_of(&d).to_string();
            }
            return try_tail(&d, &segs[ups..], "import-module").unwrap_or(Res { external: true, ..Default::default() });
        }
        if rule.relative_first {
            if let Some(r) = try_tail(&mdir, &segs, "import-module") {
                return r;
            }
        }
        if let Some(ps) = self.prefixes(spec.family()) {
            let whole = mod_segs(body, &msep).join("/");
            for p in ps {
                if whole == *p {
                    let t = self.try_path("", &exts, &rule.index, dirs);
                    if !t.is_empty() {
                        return found(t, "import-module");
                    }
                }
                if let Some(rest) = whole.strip_prefix(&format!("{p}/")) {
                    let t = self.try_path(rest, &exts, &rule.index, dirs);
                    return if t.is_empty() { Res { external: true, ..Default::default() } } else { found(t, "import-module") };
                }
            }
        }
        if rule.by_def {
            if let Some(fam) = self.fam(spec.family()) {
                let dotted = body.split(|c: char| msep.iter().any(|s| s.len() == 1 && s.starts_with(c))).filter(|s| !s.is_empty() && *s != "*").collect::<Vec<_>>().join(".");
                if let Some((fs, ns)) = self.module(fam, &spec.key(&dotted)) {
                    let mut t: Vec<u32> = fs.iter().copied().collect();
                    // nearest_copy: 같은 한정 이름 클래스가 여러 파일이면 쓴 파일과 앞 폴더가 가장 길게 같은 것 하나
                    if spec.conf.nearest_copy && !ns {
                        t = self.nearest_copy(t, from);
                    }
                    let mut r = found(t, "import-module");
                    r.scope |= ns && r.targets.len() > 1;
                    return r;
                }
            }
        }
        if rule.file_name && !body.is_empty() {
            let t = self.by_suffix(body, &exts);
            if !t.is_empty() && t.len() <= 3 {
                return found(t, "import-suffix");
            }
        }
        if rule.by_path && !segs.is_empty() {
            let rel = segs.join("/");
            let roots: Vec<String> = if rule.roots.is_empty() { vec![String::new()] } else { rule.roots.clone() };
            for r in &roots {
                let t = self.try_path(&join(r, &rel), &exts, &rule.index, dirs);
                if !t.is_empty() {
                    return found(t, "import-module");
                }
            }
            // 글이 곧 파일 경로인 언어(Kconfig source)만 읽지 않는 파일에 — 적은 글 그대로(ModuleRule::unread)
            if rule.unread {
                if let Some(t) = roots.iter().find_map(|r| self.unread_file(&norm(&join(r, body))?)) {
                    return found(vec![t], "import-module");
                }
            }
            if rule.no_suffix {
                return Res { external: true, ..Default::default() };
            }
            let mut t = self.by_suffix(&rel, &exts);
            if t.is_empty() {
                for ix in rule.index.iter().filter(|x| *x != "*") {
                    t = self.by_suffix(&join(&rel, ix), &[]);
                    if !t.is_empty() {
                        break;
                    }
                }
            }
            if !t.is_empty() && t.len() <= 3 {
                return found(t, "import-suffix");
            }
        }
        Res { external: true, ..Default::default() }
    }

    /// 가져오기가 가리킨 파일들(같은 언어 무리)이 적은 가져오는 이름(@bind)들 — 저장소 밖이거나 짐작으로 푼 가져오기(import-suffix:
    /// Go `import "errors"` 가 저장소의 errors.go 로)면 없음. 여러 파일 꾸러미(Go 폴더)는 scope 로 풀리지만 이름은 묶는다
    fn binds_of(&self, spec: &Spec, r: &Res) -> BTreeSet<String> {
        if r.external || spec.grade(r.strategy) != "EXTRACTED" {
            return BTreeSet::new();
        }
        r.targets
            .iter()
            .flat_map(|&t| self.other(t).parts())
            .filter(|p| self.specs[p.lang()].family() == spec.family())
            .filter_map(|p| p.bind().map(String::from))
            .collect()
    }

    /// 부모 이름들에서 위로 depth 대까지(시작 이름 포함) — 끝 이름 열쇠
    fn ancestors(&self, spec: &Spec, fam: &'r Fam, start: Vec<String>, depth: usize) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = BTreeSet::new();
        let mut frontier = start;
        for _ in 0..depth {
            let mut next = Vec::new();
            for b in frontier {
                if !out.insert(b.clone()) {
                    continue;
                }
                for d in self.defs(fam, &b) {
                    let def = self.def(d);
                    if def.kind().holds() {
                        next.extend(def.bases().iter().map(|x| spec.key(x)));
                    }
                }
            }
            frontier = next;
        }
        out
    }

    /// 부모 사슬에서 찾은 같은 이름의 정의 가운데 덮어써진 것을 뺀다 — 담는 클래스가 다른 후보의 조상이면 불리지 않는다.
    /// 이름이 돌고 돌아 서로 조상이거나, 가리는 클래스와 같은 이름의 클래스가 다른 파일에도 있으면 어느 것의 사슬인지 모르므로 둘 다 둔다.
    fn most_derived(&self, spec: &Spec, fam: &'r Fam, found: Vec<DefRef>) -> Vec<DefRef> {
        let key_of = |d: &DefRef| spec.key(self.def(*d).container().rsplit('.').next().unwrap_or(""));
        let owners: BTreeSet<String> = found.iter().map(key_of).collect();
        if owners.len() < 2 {
            return found;
        }
        let above: BTreeMap<&String, BTreeSet<String>> = owners.iter().map(|o| (o, self.ancestors(spec, fam, vec![o.clone()], CHAIN))).collect();
        let sole = |o: &String| {
            let mut files = self.defs(fam, o).filter(|d| self.def(*d).kind().holds()).map(|d| d.file);
            files.next().is_some_and(|f| files.all(|g| g == f))
        };
        // 매개변수 타입을 아는 언어(Java)에서는 타입이 다르면 덮어쓴 것이 아니라 겹이름이다 — 인자 타입을 모르므로 둘 다 둔다
        let same_shape = |by: &String, d: DefRef| self.sig(d).is_none_or(|s| found.iter().any(|b| key_of(b) == *by && self.sig(*b).is_none_or(|m| !members::overload(m, s))));
        let hidden = |d: DefRef| {
            let o = key_of(&d);
            owners.iter().any(|by| *by != o && above[by].contains(&o) && !above[&o].contains(by) && sole(by) && same_shape(by, d))
        };
        found.iter().copied().filter(|d| !hidden(*d)).collect()
    }

    /// 정의의 담는 곳까지 붙인 이름
    fn full_name(&self, d: DefRef) -> String {
        let def = self.def(d);
        if def.container().is_empty() { def.name().to_string() } else { format!("{}.{}", def.container(), def.name()) }
    }

    /// new_vars: 이름 전체가 class 인 꾸러미의 메서드 key — 제 꾸러미에 없으면 부모(left 대까지)에서. 찾기 전에 저장소에 하나로 정해지지 않는
    /// 꾸러미를 만나면(밖의 부모 · 같은 이름이 여러 파일) Err, 끝까지 없으면 Ok(None). 부모를 적은 차례는 남지 않으므로 부모마다 다른 것이 나와도 Err
    fn made_method(&self, spec: &Spec, fam: &'r Fam, class: &str, key: &str, left: u8) -> Result<Option<DefRef>, ()> {
        let last = spec.key(class.rsplit('.').next().unwrap_or(class));
        let mut homes: Vec<DefRef> = self.defs(fam, &last).filter(|d| self.def(*d).kind().holds() && self.full_name(*d) == class).collect();
        let own: Vec<DefRef> = self.defs_by_owner(fam, key, &last).filter(|d| self.def(*d).kind().callable() && self.def(*d).container() == class).collect();
        // 여러 파일이 연 꾸러미면 이름대로 놓인 파일(Foo/Bar.pm)이 제 집이다 — `use Foo::Bar` 가 싣는 것이 그 파일이다
        if homes.iter().any(|d| d.file != homes[0].file) {
            let tail = class.replace('.', "/");
            homes.retain(|d| self.path(d.file).rsplit_once('.').is_some_and(|(p, _)| p.strip_suffix(&tail).is_some_and(|dir| dir.is_empty() || dir.ends_with('/'))));
        }
        let Some(home) = homes.first().map(|d| d.file).filter(|f| left > 0 && homes.iter().all(|d| d.file == *f)) else { return Err(()) };
        let here: Vec<DefRef> = own.iter().copied().filter(|d| d.file == home).collect();
        match here[..] {
            [d] => return Ok(Some(d)),
            [] if own.is_empty() => {}
            _ => return Err(()),
        }
        let mut found: Option<DefRef> = None;
        for base in homes.iter().flat_map(|d| self.def(*d).bases_full()).filter(|b| !b.contains(':')).collect::<BTreeSet<_>>() {
            let d = self.made_method(spec, fam, base, key, left - 1)?;
            if let (Some(a), Some(b)) = (d, found) {
                if (a.file, a.part, a.def) == (b.file, b.part, b.def) {
                    continue;
                }
                return Err(());
            }
            found = found.or(d);
        }
        Ok(found)
    }

    /// 클래스 · 모듈 몸의 문장 부름(`@body`)의 과녁 — self 가 그 클래스 · 모듈이므로 그 자신의 메서드(`@single`)만 본다:
    /// 부름이 든 담는 곳(owner, 이 파일 것) → `extend` 한 저장소 모듈의 인스턴스 메서드 → 부모 클래스 사슬(같은 차례를 한 대씩 위로).
    /// 담는 곳 · 부모 · 모듈 이름은 적은 그대로(`bases_full`)를 둘러싼 이름공간에서 안쪽부터 풀어 저장소의 한 경로(꾸러미 + 담는 곳 + 이름)로 정한다 —
    /// 풀리지 않으면(저장소 밖 부모) 거기서 끝, 같은 단계에서 부모 클래스가 둘이거나 `extend` 한 모듈 둘이 같은 이름을 두었으면 None.
    /// 섞어 넣은(`include`) 모듈은 클래스 자신의 메서드를 늘리지 않으니 보지 않는다. None = 가릴 수 없다(예전 길로), Some(빈 것) = 사슬에 없다.
    fn single_scope(&self, spec: &Spec, fam: &'r Fam, key: &str, owner: &str, fi: u32, ok: &dyn Fn(&DefRef) -> bool) -> Option<Vec<DefRef>> {
        let full_of = |d: DefRef| {
            let def = self.def(d);
            if def.container().is_empty() {
                def.name().to_string()
            } else {
                format!("{}.{}", def.container(), def.name())
            }
        };
        let own: BTreeSet<String> = self.defs(fam, &spec.key(owner)).filter(|d| d.file == fi && self.def(*d).kind().holds()).map(full_of).collect();
        let path = match own.len() {
            1 => own.into_iter().next()?,
            _ => return None,
        };
        self.single_walk(spec, fam, key, path, ok)
    }

    /// `single_scope` 의 몸 — 클래스 경로 path 에서 시작해 그 자신의 메서드(`@single`) → `extend` 한 저장소 모듈 → 부모 클래스를 한 대씩 위로 찾는다
    fn single_walk(&self, spec: &Spec, fam: &'r Fam, key: &str, start: String, ok: &dyn Fn(&DefRef) -> bool) -> Option<Vec<DefRef>> {
        let mut path = start;
        // 둘러싼 이름공간 outer 에서 안쪽부터 b 를 풀어 저장소의 담는 정의 경로와 그 종류들을 찾는다
        let resolve = |outer: &[&str], b: &str| -> Option<(String, Vec<Kind>)> {
            let parts: Vec<&str> = b.split('.').collect();
            for k in (0..=outer.len()).rev() {
                let mut cand: Vec<&str> = outer[..k].to_vec();
                cand.extend(parts.iter().copied());
                let (cc, cl) = (cand[..cand.len() - 1].join("."), cand[cand.len() - 1]);
                let kinds: Vec<Kind> = self.defs(fam, &spec.key(cl)).filter(|d| self.def(*d).kind().holds() && self.def(*d).container() == cc).map(|d| self.def(d).kind()).collect();
                if !kinds.is_empty() {
                    return Some((cand.join("."), kinds));
                }
            }
            None
        };
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for _ in 0..6 {
            if !seen.insert(path.clone()) {
                return None;
            }
            let (cont, last) = path.rsplit_once('.').unwrap_or(("", path.as_str()));
            let holders: Vec<DefRef> = self.defs(fam, &spec.key(last)).filter(|d| self.def(*d).kind().holds() && self.def(*d).container() == cont).collect();
            // 이 담는 곳 자신의 메서드
            let hits: Vec<DefRef> = per_file(self.defs_by_owner(fam, key, &spec.key(last)), Only::All, |d| ok(&d) && self.def(d).single() && self.def(d).container() == path, |g| g[0], ENOUGH);
            if !hits.is_empty() {
                return Some(hits);
            }
            let mut parents: BTreeSet<String> = BTreeSet::new();
            let mut mods: BTreeSet<String> = BTreeSet::new();
            for h in &holders {
                let hd = self.def(*h);
                let outer: Vec<&str> = if hd.container().is_empty() { Vec::new() } else { hd.container().split('.').collect() };
                // `extend X` 는 이 담는 곳의 몸 안에서 적으니 자기 이름 안쪽부터 푼다
                let mut inner = outer.clone();
                inner.push(hd.name());
                for b in hd.bases_full().iter().filter(|b| !mark(b)) {
                    if let Some(e) = b.strip_prefix("extend:") {
                        if let Some((p, kinds)) = resolve(&inner, e) {
                            if kinds.iter().all(|k| *k == Kind::Module) {
                                mods.insert(p);
                            }
                        }
                    } else if let Some((p, kinds)) = resolve(&outer, b) {
                        if kinds.iter().all(|k| *k == Kind::Class) {
                            parents.insert(p);
                        }
                    }
                }
            }
            // extend 한 모듈의 인스턴스 메서드는 이 클래스 자신의 것 바로 뒤, 부모 클래스 것 앞이다
            let mut found: Vec<(String, Vec<DefRef>)> = Vec::new();
            for m in &mods {
                let ml = m.rsplit('.').next().unwrap_or(m);
                let v = per_file(self.defs_by_owner(fam, key, &spec.key(ml)), Only::All, |d| ok(&d) && !self.def(d).single() && self.def(d).container() == m.as_str(), |g| g[0], ENOUGH);
                if !v.is_empty() {
                    found.push((m.clone(), v));
                }
            }
            match found.len() {
                0 => {}
                1 => return found.pop().map(|(_, v)| v),
                _ => return None,
            }
            match parents.len() {
                0 => return Some(Vec::new()),
                1 => path = parents.into_iter().next()?,
                _ => return None,
            }
        }
        None
    }

    /// 인스턴스 메서드 몸의 받는 쪽 없는 부름(`inst`)의 과녁 — Ruby 메서드 찾는 차례를 따라 올라가되 틀릴 수 있는 갈림에서는 멈춘다(None = 가릴 수 없다, 예전 길로).
    /// 이름은 적은 그대로 견준다(`save` 와 `save?` · `save!` 는 다른 메서드 — 열쇠(key)는 끝 `?!` 를 떼므로 후보를 뽑을 때만 쓴다).
    /// 부름이 든 클래스(이 파일의 한 경로, 클래스일 때만 — 모듈 메서드는 섞어 넣은 클래스가 덮어쓸 수 있다)의 자신의 인스턴스 메서드(`attr_*` · `alias_method` 포함)
    /// → 섞어 넣은 저장소 모듈 → 부모 클래스를 한 대씩. 이름은 `single_scope` 처럼 적은 그대로를 둘러싼 이름공간에서 안쪽부터 풀어 저장소의 한 경로로 정한다.
    /// 멈추는 때: 풀리지 않는 부모 · 모듈(저장소 밖 — 부모인지 섞은 모듈인지 갈라 적지 않았다, 자기 몫에서 찾았을 때만 지나간다) · 모듈 둘 이상이 같은 이름을 둠 ·
    /// 자기 것과 섞은 모듈 것이 겹침(`prepend` 인지 `include` 인지 모른다) · 부모가 둘 · 이름이 부모 사슬 어디에도 없음 · 같은 클래스가 클래스 아닌 것으로도 열림.
    fn inst_scope(&self, spec: &Spec, fam: &'r Fam, name: &str, owner: &str, fi: u32, ok: &dyn Fn(&DefRef) -> bool) -> Option<Vec<DefRef>> {
        let full_of = |d: DefRef| {
            let def = self.def(d);
            if def.container().is_empty() {
                def.name().to_string()
            } else {
                format!("{}.{}", def.container(), def.name())
            }
        };
        let own: BTreeSet<String> = self.defs(fam, &spec.key(owner)).filter(|d| d.file == fi && self.def(*d).kind().holds()).map(full_of).collect();
        let path = match own.len() {
            1 => own.into_iter().next()?,
            _ => return None,
        };
        self.inst_walk(spec, fam, name, path, false, ok)
    }

    /// 둘러싼 이름공간 outer(바깥부터) 안에서 적은 클래스 · 모듈 이름 b(`A.B`)를 안쪽부터 풀어 저장소의 한 경로와 그 종류들을 찾는다(Ruby 상수 풀이 — 한 단계씩 바깥으로).
    fn lex_path(&self, spec: &Spec, fam: &'r Fam, outer: &[&str], b: &str) -> Option<(String, Vec<Kind>)> {
        let parts: Vec<&str> = b.split('.').collect();
        for k in (0..=outer.len()).rev() {
            let mut cand: Vec<&str> = outer[..k].to_vec();
            cand.extend(parts.iter().copied());
            let (cc, cl) = (cand[..cand.len() - 1].join("."), cand[cand.len() - 1]);
            let kinds: Vec<Kind> = self.defs(fam, &spec.key(cl)).filter(|d| self.def(*d).kind().holds() && self.def(*d).container() == cc).map(|d| self.def(d).kind()).collect();
            if !kinds.is_empty() {
                return Some((cand.join("."), kinds));
            }
        }
        None
    }

    /// Ruby 만든 값 대입(`x = Foo.new; x.bar` · `Foo.new.bar`)의 과녁 — 부름이 든 이름공간 lex(`A.B`, 비면 맨 위)에서 타입 이름 ty 를 상수 풀이로 한 클래스 경로로 정하고
    /// 그 클래스의 인스턴스 메서드 name 을 메서드 찾는 차례(자기 → 섞은 저장소 모듈 → 부모)로 한 곳으로 가려질 때만 잇는다(`inst_walk`).
    /// 멈추는 때: 풀리지 않는 이름 · 클래스가 아닌 것 · 맨 위 이름인데 같은 이름이 다른 이름공간에도 있다(부모의 상수가 먼저 보일 수 있다) ·
    /// 그 클래스나 부모가 `def self.new` 를 둔다(`Foo.new` 가 Foo 의 인스턴스를 돌려준다는 보장이 없다).
    fn new_assign_ruby(&self, spec: &Spec, fam: &'r Fam, name: &str, made: &str, ok: &dyn Fn(&DefRef) -> bool) -> Option<Vec<DefRef>> {
        let (lex, ty) = made.split_once('|')?;
        let (path, kinds) = self.const_path(spec, fam, lex, ty)?;
        if kinds.iter().any(|k| *k != Kind::Class) {
            return None;
        }
        self.inst_walk(spec, fam, name, path, true, ok)
    }

    /// 둘러싼 이름공간 lex(바깥부터 `.`, `class A::B` 한 줄 꼴은 `A:B` 한 칸)에서 적은 상수 ty(`A.B`)를 Ruby 상수 풀이로 한 경로와 그 종류들로 정한다 — 상수는 그 칸들의 앞쪽 이름공간에서만 안쪽부터 찾는다.
    /// 풀리지 않거나, 맨 위 이름인데 같은 이름이 다른 이름공간에도 있고 부름이 이름공간 안이면(부모의 상수가 먼저 보일 수 있다) None.
    fn const_path(&self, spec: &Spec, fam: &'r Fam, lex: &str, ty: &str) -> Option<(String, Vec<Kind>)> {
        let entries: Vec<Vec<&str>> = lex.split('.').filter(|e| !e.is_empty()).map(|e| e.split(':').collect()).collect();
        let parts: Vec<&str> = ty.split('.').collect();
        let (path, kinds) = (0..=entries.len()).rev().find_map(|k| {
            let mut cand: Vec<&str> = entries[..k].concat();
            cand.extend(parts.iter().copied());
            let (cc, cl) = (cand[..cand.len() - 1].join("."), cand[cand.len() - 1]);
            let kinds: Vec<Kind> = self.defs(fam, &spec.key(cl)).filter(|d| self.def(*d).kind().holds() && self.def(*d).container() == cc).map(|d| self.def(d).kind()).collect();
            (!kinds.is_empty()).then(|| (cand.join("."), kinds))
        })?;
        if !entries.is_empty() && !path.contains('.') && self.defs(fam, &spec.key(&path)).any(|d| self.def(d).kind().holds() && !self.def(d).container().is_empty()) {
            return None;
        }
        Some((path, kinds))
    }

    /// Ruby 블록 DSL 안 받는 쪽 없는 부름(`Foo.new do … set :a, 1 end` · `Class.new(Base) do … end`)의 과녁. dsl(Call.made) = `둘러싼 이름공간|Foo|Base`.
    /// 블록의 self 는 새로 만든 하위 클래스라 부름은 그 단일 메서드 사슬(Base 자신의 `def self.m` · `class << self` → `extend` 한 모듈 → 부모)에서 찾는다.
    /// `Class.new(Base)` 는 Base 가 상수 하나일 때. `Foo.new` 는 Foo 가 저장소에서 한 클래스 · 모듈로 풀리고 `def self.new` 를 **딱 하나** 두며 그 몸이 `ruby_block_eval` 꼴(기본 부모 매개변수 + 블록을
    /// 새 하위 클래스에 class_eval)일 때 — 부모는 인자가 없으면 그 기본값(그 정의의 이름공간에서 풀이), 상수 하나면 그것. 어느 하나라도 아니면 None(예전 길로).
    fn block_dsl_scope(&self, spec: &Spec, fam: &'r Fam, key: &str, dsl: &str, ok: &dyn Fn(&DefRef) -> bool) -> Option<(Vec<DefRef>, &'static str)> {
        let mut it = dsl.splitn(4, '|');
        let (lex, recv, arg) = (it.next()?, it.next()?, it.next()?);
        // 끝 `n` = 람다나 self 를 안 바꾸는 블록(`each` 같은 것)을 지나온 부름 — 블록 직속이 아니라 확정으로 올리지 않는다
        let nested = it.next().is_some();
        let via = if recv == "Class" { "block-self" } else { "block-new" };
        let base = if recv == "Class" {
            // 저장소가 `Class` 를 다시 정의했으면 표준 `Class` 가 아니다
            if arg.is_empty() || self.defs(fam, &spec.key("Class")).any(|d| self.def(d).kind().holds()) {
                return None;
            }
            self.const_path(spec, fam, lex, arg)?
        } else {
            let (path, _) = self.const_path(spec, fam, lex, recv)?;
            let last = path.rsplit('.').next().unwrap_or(&path);
            let news: Vec<DefRef> = self.defs_by_owner(fam, &spec.key("new"), &spec.key(last)).filter(|d| self.def(*d).single() && self.def(*d).container() == path).collect();
            let [d] = news.as_slice() else { return None };
            let (lex2, default) = self.def(*d).blk()?.split_once('|')?;
            if arg.is_empty() { self.const_path(spec, fam, lex2, default)? } else { self.const_path(spec, fam, lex, arg)? }
        };
        if base.1.iter().any(|k| *k != Kind::Class) {
            return None;
        }
        let found = self.single_walk(spec, fam, key, base.0.clone(), ok)?;
        // 확정으로 낼 수 있는 것은 `Class.new(Base)` 블록 직속뿐이다. 훅이 같은 이름 모듈을 끼울 수 있거나 블록 직속이 아니면 짐작으로 둔다
        let via = if via != "block-self" || found.is_empty() {
            via
        } else if self.hook_risk(spec, fam, key, &base.0, &found) {
            "block-hook"
        } else if nested {
            "block-nested"
        } else {
            via
        };
        Some((found, via))
    }

    /// 훅 정의(`def self.inherited` · `class << self` 속 `def included` 따위, single 이 같은 것)가 몸에서 끼우는 모듈들 — 풀린 모듈 경로, 풀리지 않는(변수 · 저장소 밖 · 모듈 아닌) 것은 None.
    /// container 는 훅을 둔 클래스 · 모듈의 경로. 훅이 아무것도 안 끼우면 비어 있다(extract 가 `hook:` 표시를 안 단다)
    fn hook_inserts(&self, spec: &Spec, fam: &'r Fam, hook: &str, container: &str, single: bool) -> Vec<Option<String>> {
        let last = container.rsplit('.').next().unwrap_or(container);
        let mut out: Vec<Option<String>> = Vec::new();
        for d in self.defs_by_owner(fam, &spec.key(hook), &spec.key(last)).filter(|d| self.def(*d).single() == single && self.def(*d).container() == container) {
            let Some((lex, targets)) = self.def(d).hook().and_then(|h| h.split_once('|')) else { continue };
            for t in targets.split(',') {
                out.push(if t == "*" { None } else { self.const_path(spec, fam, lex, t).filter(|(_, kinds)| kinds.iter().all(|k| *k == Kind::Module)).map(|(p, _)| p) });
            }
        }
        out
    }

    /// 모듈 m(경로) 이 이름 key 의 인스턴스 메서드를 두었는가 — m 이 섞거나 `extend` 한 저장소 모듈 안(세 단계까지)도 본다. 저장소 밖 모듈은 못 본다
    fn module_defines(&self, spec: &Spec, fam: &'r Fam, key: &str, m: &str, depth: u8) -> bool {
        let last = m.rsplit('.').next().unwrap_or(m);
        if self.defs_by_owner(fam, key, &spec.key(last)).any(|d| !self.def(d).single() && self.def(d).container() == m) {
            return true;
        }
        if depth >= 3 {
            return false;
        }
        let cont = m.rsplit_once('.').map_or("", |(c, _)| c);
        let outer: Vec<&str> = if cont.is_empty() { Vec::new() } else { cont.split('.').collect() };
        let mut inner = outer.clone();
        inner.push(last);
        let holders: Vec<DefRef> = self.defs(fam, &spec.key(last)).filter(|d| self.def(*d).kind().holds() && self.def(*d).container() == cont).collect();
        let mods: BTreeSet<String> = holders
            .iter()
            .flat_map(|h| self.def(*h).bases_full().iter())
            .filter(|b| !b.starts_with("blk:") && !b.starts_with("hook:") && !mark(b))
            .filter_map(|b| {
                let (scope, name) = b.strip_prefix("extend:").map_or((&outer, b.as_str()), |e| (&inner, e));
                self.lex_path(spec, fam, scope, name).filter(|(_, kinds)| kinds.iter().all(|k| *k == Kind::Module)).map(|(p, _)| p)
            })
            .collect();
        mods.iter().any(|x| x != m && self.module_defines(spec, fam, key, x, depth + 1))
    }

    /// `Class.new(Base)` 블록 직속 부름 key 의 단일 메서드 사슬 풀이(found, 찾은 자리 = found 의 담는 곳)가 훅이 끼운 모듈에 가려질 수 있는가 —
    /// 하위 클래스를 만들 때 불리는 `inherited`(사슬 어느 클래스의 `def self.inherited`, `extend` 한 모듈의 인스턴스 메서드 `inherited`)는 사슬 맨 앞에 모듈을 끼울 수 있어 사슬 전체를 본다.
    /// 섞은 모듈의 `included` · `prepended`, `extend` 한 모듈의 `extended` 훅은 그 클래스 자신의 메서드 바로 뒤에 모듈을 끼우니 찾은 자리보다 앞선 대(찾은 곳이 자기 메서드인 대는 빼고)만 본다.
    /// 끼우는 것이 풀리지 않거나(변수 · 저장소 밖) 그 모듈이 같은 이름의 인스턴스 메서드를 두었을 때만 true. 사슬을 못 읽으면 true
    fn hook_risk(&self, spec: &Spec, fam: &'r Fam, key: &str, start: &str, found: &[DefRef]) -> bool {
        struct Level {
            path: String,
            ext: Vec<String>,
            inc: Vec<String>,
        }
        let hit = self.def(found[0]).container();
        let mut levels: Vec<Level> = Vec::new();
        let mut path = start.to_string();
        for _ in 0..6 {
            if levels.iter().any(|l| l.path == path) {
                break;
            }
            let (cont, last) = path.rsplit_once('.').unwrap_or(("", path.as_str()));
            let outer: Vec<&str> = if cont.is_empty() { Vec::new() } else { cont.split('.').collect() };
            let mut inner = outer.clone();
            inner.push(last);
            let (mut parents, mut ext, mut inc): (BTreeSet<String>, BTreeSet<String>, BTreeSet<String>) = Default::default();
            for h in self.defs(fam, &spec.key(last)).filter(|d| self.def(*d).kind().holds() && self.def(*d).container() == cont) {
                for b in self.def(h).bases_full().iter().filter(|b| !b.starts_with("blk:") && !b.starts_with("hook:") && !mark(b)) {
                    let (scope, name, ext_only) = b.strip_prefix("extend:").map_or((&outer, b.as_str(), false), |e| (&inner, e, true));
                    let Some((p, kinds)) = self.lex_path(spec, fam, scope, name) else { continue };
                    if kinds.iter().all(|k| *k == Kind::Module) {
                        let into = if ext_only { &mut ext } else { &mut inc };
                        into.insert(p);
                    } else if !ext_only && kinds.iter().all(|k| *k == Kind::Class) {
                        parents.insert(p);
                    }
                }
            }
            levels.push(Level { path: path.clone(), ext: ext.into_iter().collect(), inc: inc.into_iter().collect() });
            match parents.len() {
                1 => path = parents.into_iter().next().unwrap_or_default(),
                _ => break,
            }
        }
        // 찾은 자리: (대, 그 대가 extend 한 모듈 안인가)
        let at = levels.iter().enumerate().find_map(|(i, l)| if l.path == hit { Some((i, false)) } else { l.ext.iter().any(|m| m == hit).then_some((i, true)) });
        let Some((hit_level, in_module)) = at else { return true };
        let bad = |ins: Vec<Option<String>>| ins.iter().any(|m| m.as_ref().is_none_or(|m| self.module_defines(spec, fam, key, m, 0)));
        levels.iter().enumerate().any(|(i, l)| {
            bad(self.hook_inserts(spec, fam, "inherited", &l.path, true))
                || l.ext.iter().any(|m| bad(self.hook_inserts(spec, fam, "inherited", m, false)))
                || ((i < hit_level || (i == hit_level && in_module))
                    && (l.inc.iter().any(|m| bad(self.hook_inserts(spec, fam, "included", m, true)) || bad(self.hook_inserts(spec, fam, "prepended", m, true)))
                        || l.ext.iter().any(|m| bad(self.hook_inserts(spec, fam, "extended", m, true)))))
        })
    }

    /// 클래스 · 모듈 path 를 연 정의들과 거기 섞은 이름(적은 그대로) — (정의, 이름)
    fn mixins(&self, spec: &Spec, fam: &'r Fam, path: &str) -> (Vec<DefRef>, Vec<(DefRef, &'r str)>) {
        let (cont, last) = path.rsplit_once('.').unwrap_or(("", path));
        let holders: Vec<DefRef> = self.defs(fam, &spec.key(last)).filter(|d| self.def(*d).kind().holds() && self.def(*d).container() == cont).collect();
        let mut out = Vec::new();
        for h in &holders {
            let all = self.def(*h).bases_full();
            let supers: Vec<&str> = all.iter().filter_map(|b| b.strip_prefix("super:")).collect();
            // 부모 클래스와 같은 이름을 섞을 수는 없다(클래스는 include 되지 않는다)
            out.extend(all.iter().filter(|b| !b.starts_with("extend:") && !mark(b) && !supers.contains(&b.as_str())).map(|b| (*h, b.as_str())));
        }
        (holders, out)
    }

    /// 클래스 · 모듈 path 에 섞은 모듈들에서 인스턴스 메서드 name 을 찾는다(섞은 모듈이 또 섞은 것은 세 단까지). 한 곳에서 `include` 한 것들은 뒤에 적은 것이 먼저다(`mix:` 표시) —
    /// 앞서는 것 가운데 모르는 모듈(저장소 밖)이 있으면 Unknown. 표준 모듈은 그 메서드 이름들(Conf.std_modules)에 없으면 지나간다
    #[allow(clippy::too_many_arguments)] // 찾는 법 넷 + 돌려줄 정의 고르기 + 건너뛸 것 · 깊이
    fn mixed(&self, spec: &Spec, fam: &'r Fam, name: &str, path: &str, instance_of: &dyn Fn(&str) -> Vec<DefRef>, skip: &BTreeSet<String>, depth: u8) -> Mixed {
        let (holders, names) = self.mixins(spec, fam, path);
        // 차례 → 거기 섞은 것의 답. 차례를 모르면(다시 연 클래스 · prepend · 한 줄에 여럿) 모두 같은 자리로 본다
        let ordered = holders.len() == 1;
        let mut by_rank: BTreeMap<u32, Vec<Mixed>> = BTreeMap::new();
        for (h, b) in names {
            let hd = self.def(h);
            let rank = hd.bases_full().iter().filter_map(|m| m.strip_prefix("mix:")?.split_once(':')).find(|(_, n)| *n == b).and_then(|(r, _)| r.parse::<u32>().ok());
            let outer: Vec<&str> = hd.container().split('.').filter(|x| !x.is_empty()).collect();
            let ans = match self.lex_path(spec, fam, &outer, b) {
                Some((p, _)) if skip.contains(&p) => Mixed::None,
                Some((p, kinds)) if kinds.iter().all(|k| *k == Kind::Module) => {
                    let v = instance_of(&p);
                    match v.is_empty() {
                        false => Mixed::Hit(p, v),
                        true if depth >= 3 => Mixed::Unknown,
                        true => self.mixed(spec, fam, name, &p, instance_of, skip, depth + 1),
                    }
                }
                Some(_) => Mixed::Unknown,
                None if spec.conf.std_modules.get(b).is_some_and(|names| !names.iter().any(|n| n == name)) => Mixed::None,
                None => Mixed::Unknown,
            };
            by_rank.entry(rank.filter(|_| ordered).map_or(u32::MAX, |r| r)).or_default().push(ans);
        }
        if by_rank.contains_key(&u32::MAX) && by_rank.len() > 1 {
            let all = std::mem::take(&mut by_rank).into_values().flatten().collect();
            by_rank.insert(0, all);
        }
        for (_, answers) in by_rank.into_iter().rev() {
            let unknown = answers.iter().any(|a| matches!(a, Mixed::Unknown));
            let mut hits: Vec<Mixed> = answers.into_iter().filter(|a| matches!(a, Mixed::Hit(..) | Mixed::Many)).collect();
            match (hits.len(), unknown) {
                (0, false) => {}
                (1, false) => return hits.pop().unwrap_or(Mixed::Many),
                (0, true) => return Mixed::Unknown,
                _ => return Mixed::Many,
            }
        }
        Mixed::None
    }

    /// 클래스 path 나 그 부모(여섯 대까지)가 모듈 m 을 섞었는가
    fn mixes(&self, spec: &Spec, fam: &'r Fam, path: &str, m: &str, depth: u8) -> bool {
        let (holders, names) = self.mixins(spec, fam, path);
        let outer = |h: DefRef| -> Vec<&'r str> { self.def(h).container().split('.').filter(|x| !x.is_empty()).collect() };
        names.iter().any(|(h, b)| self.lex_path(spec, fam, &outer(*h), b).is_some_and(|(p, _)| p == m))
            || depth < 6 && holders.iter().any(|h| self.def(*h).bases_full().iter().filter_map(|b| b.strip_prefix("super:")).any(|b| self.lex_path(spec, fam, &outer(*h), b).is_some_and(|(p, _)| p != path && self.mixes(spec, fam, &p, m, depth + 1))))
    }

    /// 클래스 경로 path 에서 시작해 인스턴스 메서드 name 을 메서드 찾는 차례로 찾는다(`inst_scope` 의 몸). new_stop 이면 걷는 클래스 어디에든 `def self.new` 가 있으면 멈춘다.
    fn inst_walk(&self, spec: &Spec, fam: &'r Fam, name: &str, start: String, new_stop: bool, ok: &dyn Fn(&DefRef) -> bool) -> Option<Vec<DefRef>> {
        let key = spec.key(name);
        let key = key.as_str();
        let mut path = start;
        let instance_of = |p: &str| -> Vec<DefRef> {
            let last = p.rsplit('.').next().unwrap_or(p);
            per_file(self.defs_by_owner(fam, key, &spec.key(last)), Only::All, |d| ok(&d) && !self.def(d).single() && self.def(d).container() == p && self.def(d).name() == name, |g| g[0], ENOUGH)
        };
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for level in 0..6 {
            if !seen.insert(path.clone()) {
                return None;
            }
            let (cont, last) = path.rsplit_once('.').unwrap_or(("", path.as_str()));
            let holders: Vec<DefRef> = self.defs(fam, &spec.key(last)).filter(|d| self.def(*d).kind().holds() && self.def(*d).container() == cont).collect();
            if holders.iter().any(|h| self.def(*h).kind() != Kind::Class) {
                return None;
            }
            if new_stop && self.defs_by_owner(fam, &spec.key("new"), &spec.key(last)).any(|d| self.def(d).single() && self.def(d).container() == path) {
                return None;
            }
            // 부모 클래스와 섞은 모듈을 가른다 — 저장소 밖 부모는 섞은 모듈보다 뒤라, 섞은 모듈에서 찾으면 몰라도 된다
            let mut parents: BTreeSet<String> = BTreeSet::new();
            let mut outside = false;
            for h in &holders {
                let hd = self.def(*h);
                let outer: Vec<&str> = hd.container().split('.').filter(|x| !x.is_empty()).collect();
                for b in hd.bases_full().iter().filter_map(|b| b.strip_prefix("super:")) {
                    match self.lex_path(spec, fam, &outer, b) {
                        Some((p, kinds)) if kinds.iter().all(|k| *k == Kind::Class) => {
                            parents.insert(p);
                        }
                        Some(_) => return None,
                        None => outside = true,
                    }
                }
            }
            let hits = instance_of(&path);
            // 부모가 이미 섞은 모듈은 자식에서 다시 섞어도 부모 뒤에 남는다 — 이 대에서는 건너뛴다
            let mut skip: BTreeSet<String> = BTreeSet::new();
            let mixed = loop {
                match self.mixed(spec, fam, name, &path, &instance_of, &skip, 0) {
                    Mixed::Hit(m, _) if !skip.contains(&m) && parents.iter().any(|p| self.mixes(spec, fam, p, &m, 0)) => skip.insert(m),
                    found => break found,
                };
            };
            if !hits.is_empty() {
                // 자기 것과 섞은 것이 겹치면 `prepend` 인지 `include` 인지 모른다. 저장소 밖 모듈은 자기 것보다 뒤로 본다
                return (!matches!(mixed, Mixed::Hit(..) | Mixed::Many)).then_some(hits);
            }
            match mixed {
                Mixed::Hit(_, found) => return Some(found),
                Mixed::None => {}
                Mixed::Many | Mixed::Unknown => return None,
            }
            if outside || level == 5 {
                return None;
            }
            match parents.len() {
                1 => path = parents.into_iter().next()?,
                _ => return None,
            }
        }
        None
    }

    /// `Foo.new`(받는 쪽 없이 적은 클래스 · 모듈 이름 Foo) 가 부르는, Foo 자신이 둔 `def self.new` — 생성자 initialize 가 아니라 그것이 불린다.
    /// Foo 가 저장소에서 한 경로로만 풀릴 때만, 이 파일에도 `self.new` 가 있으면(다시 연 것) 멈춘다. 없으면 None.
    fn single_new(&self, spec: &Spec, fam: &'r Fam, key: &str, fi: u32) -> Option<Vec<DefRef>> {
        let paths: BTreeSet<String> = self
            .defs(fam, key)
            .filter(|d| self.def(*d).kind().holds())
            .map(|d| {
                let def = self.def(d);
                if def.container().is_empty() { def.name().to_string() } else { format!("{}.{}", def.container(), def.name()) }
            })
            .collect();
        let path = (paths.len() == 1).then(|| paths.into_iter().next()).flatten()?;
        let (nk, is_new) = (spec.key("new"), |d: DefRef| self.def(d).single() && self.def(d).container() == path && self.def(d).kind().callable());
        if self.defs_by_owner(fam, &nk, key).any(|d| d.file == fi && is_new(d)) {
            return None;
        }
        let news = per_file(self.defs_by_owner(fam, &nk, key), Only::All, is_new, |g| g[0], ENOUGH);
        (!news.is_empty()).then_some(news)
    }

    /// 몸통 없는 선언(proto)이면 같은 이름의 몸통 정의가 저장소에 한 파일에만 있을 때 그리로.
    /// proto_owner 면 담는 곳 끝 이름이 같은 몸만, overload 면 그 파일 몸 가운데 인자 수가 맞는 것 먼저.
    fn body_of(&self, spec: &Spec, fam: &'r Fam, key: &str, d: DefRef, arity: Option<u16>) -> DefRef {
        let def = self.def(d);
        if def.kind() != Kind::Proto {
            return d;
        }
        let owner = def.container().rsplit('.').next().filter(|s| !s.is_empty()).map(|s| spec.key(s));
        let mut bodies: Vec<DefRef> = self
            .defs(fam, key)
            .filter(|x| self.def(*x).kind().callable() && self.def(*x).kind() != Kind::Proto)
            .filter(|x| !spec.conf.proto_owner || owner.as_ref().is_none_or(|o| self.def(*x).container().rsplit('.').next().is_some_and(|s| spec.key(s) == *o)))
            .collect();
        let files: BTreeSet<u32> = bodies.iter().map(|x| x.file).collect();
        if files.len() == 1 {
            if spec.conf.overload {
                // 기본값을 선언에만 적었으면(Pascal) 몸의 수로는 어느 것도 안 맞는다 — 그때는 선언과 매개변수 수가 같은 몸이 먼저
                let most = |x: DefRef| self.def(x).arity().map(|a| a.1);
                bodies.sort_by_key(|x| match arity_fit(self.def(*x).arity(), arity) {
                    0 => (0, false, 0),
                    n => (1, arity.is_some() && most(*x) != most(d), n),
                });
            }
            bodies[0]
        } else {
            d
        }
    }

    /// 고른 정의가 선언뿐이다(Conf.decl_unsure = (선언 확장자, 몸 확장자)) — 바꿔 부르는 선언이거나, 몸을 두고 선언에 남은 것.
    /// 바꿔 부른 것은 그 이름의 몸이 같은 파일에 있으면(`URL renames Version` — 식 함수) 과녁 파일이 맞아 선언뿐이 아니다.
    /// 선언 파일(x.ads)의 proto 는 짝 몸 파일(x.adb)에 그 이름의 몸이 있으면 그렇다 — 다른 단위의 같은 이름 몸은 상관없고,
    /// 명세 안에서 끝낸 선언(private 쪽 식 함수)은 과녁 파일이 맞다. 짝 몸 파일이 없으면 제 파일에 몸이 없고 저장소 어딘가에 있을 때
    fn only_declared(&self, spec: &Spec, (decl_ext, body_ext): (&str, &str), fam: &'r Fam, key: &str, d: DefRef) -> bool {
        let def = self.def(d);
        let body = |x: DefRef| {
            let o = self.def(x);
            o.kind().callable() && o.kind() != Kind::Proto
        };
        let pair = || self.path(d.file).strip_suffix(decl_ext).and_then(|stem| self.file(&format!("{stem}{body_ext}")));
        match def.renaming() {
            Some(to) => {
                let to = spec.key(to);
                let here = !to.is_empty() && self.defs_in_file(fam, &to, d.file).any(|x| body(x) && self.def(x).renaming().is_none());
                !here || pair().is_some_and(|p| self.defs_in_file(fam, &to, p).any(body))
            }
            None if def.kind() != Kind::Proto => false,
            None => match pair() {
                Some(p) => self.defs_in_file(fam, key, p).any(body),
                None => !self.defs_in_file(fam, key, d.file).any(body) && self.defs(fam, key).any(body),
            },
        }
    }

    /// 고른 정의 d 가 이 부름의 인자 수를 받지 않으면, 같은 파일 · 같은 담는 곳의 같은 이름 정의 가운데 받는 첫 것.
    /// 다른 담는 곳은 받는 쪽이 이름 댄 타입(`Foo.f(x)` 의 Foo)일 때만 본다 — 아니면 수만 맞는 남의 클래스 것이 된다.
    /// 둘째 값 = 겹이름이 여럿인데 아무도 받지 않는다(그때는 d 그대로). 한쪽 수를 모르거나(@args 가 없는 언어) d 가 받으면 언제나 d 다
    fn by_arity(&self, spec: &Spec, fam: &'r Fam, key: &str, d: DefRef, c: &crate::extract::Call, wanted: &dyn Fn(&DefRef) -> bool) -> (DefRef, bool) {
        let def = self.def(d);
        let rule = &spec.conf.arity;
        // 인자가 모자라 보이지만 정말 모자란지 모른다 — 기본값이 조건에 걸렸거나, 기본값을 적은 선언을 못 읽은 몸이다
        let hidden = |x: DefRef| {
            let (Some((lo, hi)), Some(n)) = (self.def(x).arity(), c.arity) else { return false };
            n < hi && (lo == crate::extract::LEAST_UNKNOWN || rule.decl_defaults && lo == hi && self.decl_unread(spec, fam, key, x))
        };
        let direct = |x: DefRef| if hidden(x) { 1 } else { arity_fit(self.def(x).arity(), c.arity) };
        // recv_first: 받는 쪽까지 센 수를 받는 것도 맞다
        let fit = |x: DefRef| match direct(x) {
            2 if rule.recv_first && c.recv.is_some() => arity_fit(self.def(x).arity(), c.arity.map(|n| n.saturating_add(1))),
            n => n,
        };
        let unsure = hidden(d);
        if fit(d) != 2 && !unsure {
            return (d, false);
        }
        // 다른 언어에서 부르면 기본값 · 확장 함수의 받는 쪽을 세는 법이 다르다(Java 는 Kotlin 의 기본값을 못 빼고 확장 함수에는 하나 더 넣는다) — 견주지 않는다
        let lang = self.other(d.file).parts().nth(d.part as usize).map(|p| &self.specs[p.lang()]);
        if lang.is_some_and(|l| l.id != spec.id && l.conf.arity.after_eq) {
            return (d, false);
        }
        let tail = |s: &str| spec.key(s.rsplit('.').next().unwrap_or(s));
        let container = spec.key(def.container());
        let named = c.recv.as_deref().map(tail).filter(|r| !r.is_empty() && *r != tail(&container));
        let of_named = |x: &DefRef| named.as_ref().is_some_and(|r| tail(self.def(*x).container()) == *r);
        // 받는 것이 여럿이면 앞 줄이다 — 타입을 모르니 수가 꼭 같은 것을 가변 인자보다 앞세워도 나아지지 않는다(재 보니 맞힌 만큼 틀렸다)
        // C# `M<T>(x)` 는 타입 매개변수가 있는 겹이름만 부른다
        let generic = c.twin && spec.conf.prove.as_ref().is_some_and(|r| r.types == "dotnet");
        let twins = self.defs_in_file(fam, key, d.file).filter(|x| {
            let o = self.def(*x);
            x.part == d.part && *x != d && wanted(x) && (spec.key(o.container()) == container || of_named(x)) && !o.bases_full().iter().any(|b| b == members::ANON_BODY)
        });
        match twins.min_by_key(|x| (fit(*x), !hidden(*x), direct(*x), !of_named(x), generic && !self.def(*x).twin())) {
            Some(x) if fit(x) == 0 => (x, false),
            _ if unsure || rule.bare_name && c.arity == Some(0) => (d, false),
            // d 는 확실히 아니고, 남은 것 가운데 받을 수 있는 것은 이것이다
            Some(x) if hidden(x) => (x, false),
            Some(_) => (d, true),
            None => (d, false),
        }
    }

    /// 몸 x 의 선언을 읽지 못했다 — 같은 파일 · 같은 담는 곳에 매개변수 수가 같은 선언이 몸보다 적다(문법이 클래스를 놓치면 그 안의 선언은 담는 곳을 잃는다)
    fn decl_unread(&self, spec: &Spec, fam: &'r Fam, key: &str, x: DefRef) -> bool {
        let def = self.def(x);
        if def.kind() == Kind::Proto {
            return false;
        }
        let (container, most) = (spec.key(def.container()), def.arity().map(|a| a.1));
        let (mut decls, mut bodies) = (0, 0);
        for o in self.defs_in_file(fam, key, x.file).filter(|o| o.part == x.part).map(|o| self.def(o)) {
            if o.kind().callable() && o.arity().map(|a| a.1) == most && spec.key(o.container()) == container {
                *(if o.kind() == Kind::Proto { &mut decls } else { &mut bodies }) += 1;
            }
        }
        decls < bodies
    }

    /// 고른 정의 d 와 같은 파일 · 같은 담는 곳에, 이름이 같고 인자 수로도 못 가르는 다른 정의가 있다(Conf.typed_overload)
    fn has_rival(&self, spec: &Spec, fam: &'r Fam, key: &str, d: DefRef, new: bool, arity: Option<u16>) -> bool {
        let container = spec.key(self.def(d).container());
        let line = self.def_line(d);
        self.defs_in_file(fam, key, d.file).any(|x| {
            let o = self.def(x);
            let wanted = if new { o.kind().holds() || o.kind() == Kind::Function } else { o.kind().callable() };
            self.def_line(x) != line && wanted && spec.key(o.container()) == container && arity_fit(o.arity(), arity) != 2
        })
    }

    /// 파일들이 key 를 다시 내보내는 곳(`from .m import key` · `export {key} from './m'` · `export * from` · `pub use`)을 3 단까지 따라간 파일들.
    /// es_exports 면 그 언어의 차례(es_export)로 하나에 닿을 때 그 파일만
    fn reexport(&self, spec: &Spec, fam: &'r Fam, key: &str, from: &[u32]) -> BTreeSet<u32> {
        if let (true, &[t]) = (spec.conf.es_exports, from) {
            let same = |d: &DefRef| spec.key(self.def(*d).name()) == key;
            match self.es_export(spec, fam, t, key, &mut EsSeen::new()) {
                Es::Def(d) if same(&d) => return BTreeSet::from([d.file]),
                Es::Many(v) => return v.iter().filter(|d| same(d)).map(|d| d.file).collect(),
                Es::Cut => {}
                _ if self.es_module(spec, t) => return BTreeSet::new(),
                _ => {}
            }
        }
        let mut out = BTreeSet::new();
        let mut frontier: Vec<u32> = from.to_vec();
        let mut seen: BTreeSet<u32> = frontier.iter().copied().collect();
        for _ in 0..3 {
            let mut next = Vec::new();
            for t in frontier {
                for (part, res) in self.other(t).parts().zip(self.res_of(t)) {
                    if self.specs[part.lang()].family() != spec.family() {
                        continue;
                    }
                    for (imp, r) in part.imports().zip(res) {
                        if r.external || r.scope {
                            continue;
                        }
                        let hit = imp.items().iter().any(|i| i == "*" || spec.key(i.rsplit('.').next().unwrap_or(i)) == key);
                        if !hit {
                            continue;
                        }
                        for &x in &r.targets {
                            if seen.insert(x) {
                                out.insert(x);
                                next.push(x);
                            }
                        }
                    }
                }
            }
            frontier = next;
        }
        out
    }

    /// es_exports: 파일 t 의 몫 p 가 내놓는 이름들(esm.rs) — 몫의 fields 맨 앞에 밖 이름 차례로 있다. 이 언어들의 열쇠는 이름 그대로다
    fn es_rows(&self, t: u32, p: usize) -> &'r [(String, String, String)] {
        let all = self.fields_of(t, p);
        &all[..all.partition_point(|f| f.0 == SHOWN)]
    }

    /// 내놓는 이름을 모두 적는 파일인가 — import · export 문장이 있고 선언 파일이 아니다. 여기에 없는 이름은 밖에서 못 쓴다
    fn es_module(&self, spec: &Spec, t: u32) -> bool {
        !spec.declares_only(self.path(t)) && (0..self.other(t).parts().count()).any(|p| self.es_rows(t, p).first().is_some_and(|f| f.1.is_empty()))
    }

    /// es_exports: 모듈 파일 t 가 key 라는 이름으로 내놓는 것 — ECMAScript 의 차례다. 적어 내보낸 것(제 정의 · 바꾼 이름 · 골라 다시 내보낸 것)이
    /// `export *` 로 온 것을 가린다. `export *` 둘이 다른 것을 주면 가리지 못한다(Many). 내놓는 이름을 적지 않는 파일(CommonJS)이면 맨 위 정의가 곧 그것이다
    fn es_export(&self, spec: &Spec, fam: &'r Fam, t: u32, key: &str, seen: &mut EsSeen) -> Es {
        if seen.len() >= ES_FILES {
            return Es::Cut;
        }
        if !seen.insert((t, key.to_string())) {
            return Es::None;
        }
        let default = key == ES_DEFAULT;
        let mut found = Vec::new();
        for p in 0..self.other(t).parts().count() {
            let rows = self.es_rows(t, p);
            for out in [Some(key), default.then_some(crate::esm::CJS)].into_iter().flatten() {
                let from = rows.partition_point(|f| f.1.as_str() < out);
                for (_, _, inner) in rows[from..].iter().take_while(|f| f.1 == out) {
                    found.push(self.es_inner(spec, fam, (t, p), inner, seen));
                }
            }
        }
        match es_one(found) {
            Es::None => {}
            Es::Value(_) if default && self.component(t) => return Es::Part(t),
            x => return x,
        }
        if default && self.component(t) {
            return Es::Part(t);
        }
        let ours = || self.other(t).parts().zip(self.res_of(t)).filter(|(p, _)| self.specs[p.lang()].family() == spec.family()).flat_map(|(p, res)| p.imports().zip(res));
        if !self.es_module(spec, t) {
            let callable = |d: &DefRef| self.def(*d).kind().callable() || self.def(*d).kind() == Kind::Class;
            if let Some(d) = self.defs_in_file(fam, key, t).filter(|d| self.def(*d).top()).min_by_key(|d| !callable(d)) {
                return Es::Def(d);
            }
            if let Some(x) = ours().find_map(|(imp, r)| self.es_from(spec, fam, imp, r, key, seen)) {
                return x;
            }
        }
        if default {
            return Es::None; // `export *` 는 default 를 나르지 않는다
        }
        let mut found = Vec::new();
        for (_, r) in ours().filter(|(i, r)| i.export() && !i.types() && i.items().iter().any(|x| x == "*") && !r.external && !r.scope) {
            found.extend(r.targets.iter().map(|&to| self.es_export(spec, fam, to, key, seen)));
        }
        es_one(found)
    }

    /// es_rows 의 안 이름이 가리키는 것 — 이 파일의 정의면 그 정의, 가져온 이름이면 그것이 온 곳까지
    fn es_inner(&self, spec: &Spec, fam: &'r Fam, (t, p): (u32, usize), inner: &str, seen: &mut EsSeen) -> Es {
        if let Some((name, nth)) = inner.rsplit_once('#').and_then(|(n, k)| Some((n, k.parse::<usize>().ok()?))) {
            return self.defs_in_file(fam, &spec.key(name), t).filter(|d| d.part as usize == p).nth(nth).map_or(Es::Value(t), Es::Def);
        }
        let (export, name) = inner.strip_prefix('<').map_or((false, inner), |n| (true, n));
        let part = self.other(t).parts().nth(p);
        let ours = part.into_iter().flat_map(|x| x.imports()).zip(self.res_of(t).get(p).into_iter().flatten());
        ours.filter(|(i, _)| i.export() == export).find_map(|(imp, r)| self.es_from(spec, fam, imp, r, name, seen)).unwrap_or(Es::Value(t))
    }

    /// 가져오기 imp 가 name 을 묶으면 그것이 온 모듈에서 찾은 것. 저장소 밖이나 여러 파일에서 왔으면 거기까지다(None → 부른 쪽이 그 파일로)
    fn es_from(&self, spec: &Spec, fam: &'r Fam, imp: ImportShape<'r>, r: &Res, name: &str, seen: &mut EsSeen) -> Option<Es> {
        let bound = imp.items().iter().map(String::as_str).find(|i| *i != "*" && *i == name).or_else(|| imp.alias().filter(|a| *a == name))?;
        let (false, false, &[to]) = (r.external, r.scope, &r.targets[..]) else { return None };
        Some(match self.es_asked(spec, fam, to, imp.asked(bound), name, seen) {
            Es::None => Es::Value(to),
            x => x,
        })
    }

    /// 모듈 t 에서 real 을 local 이라는 이름으로 받을 때 닿는 것. default 가 무엇인지 모르면(`export default memo(Foo)`) 넘긴 것 가운데 같은 이름일 때만 안다
    fn es_asked(&self, spec: &Spec, fam: &'r Fam, t: u32, real: &str, local: &str, seen: &mut EsSeen) -> Es {
        if real == ES_ALL {
            return Es::Space(t);
        }
        let module = self.es_module(spec, t);
        match self.es_export(spec, fam, t, real, seen) {
            x @ (Es::Value(_) | Es::None) if real == ES_DEFAULT => {
                let passed = (0..self.other(t).parts().count()).flat_map(|p| self.es_rows(t, p).iter().map(move |f| (p, f))).find(|(_, f)| f.1 == crate::extract::WRAPPED && f.2.rsplit_once('#').is_some_and(|n| n.0 == local));
                match passed {
                    Some((p, f)) => self.es_inner(spec, fam, (t, p), &f.2, seen),
                    None if module => Es::Value(t),
                    None => self.defs_in_file(fam, local, t).find(|d| self.def(*d).top()).map_or(x, Es::Def),
                }
            }
            Es::None if module => Es::Value(t),
            x => x,
        }
    }

    /// 파일 전체가 부품 하나다(Vue · Svelte · Astro — page_lang)
    fn component(&self, t: u32) -> bool {
        self.other(t).parts().next().is_some_and(|p| !self.specs[p.lang()].conf.page_lang.is_empty())
    }

    /// 이름공간으로 받은 모듈 t 의 `t.a.b` 가 가리키는 모듈 — 조각마다 이름공간이어야 한다
    fn es_space(&self, spec: &Spec, fam: &'r Fam, t: u32, segs: &[&str]) -> Option<u32> {
        segs.iter().try_fold(t, |t, s| match self.es_export(spec, fam, t, s, &mut EsSeen::new()) {
            Es::Space(x) => Some(x),
            _ => None,
        })
    }

    /// from 파일들에서 가져오기를 세 단까지 따라가 to 에 닿는가(qual_proof). name 이 있으면 그 이름을 나를 수 있는 가져오기만 —
    /// 그 이름 · `*` · default 를 고른 것과, 이름 없이 불러온 것(`module.exports = { Foo: require('./foo') }` — REQUIRE)
    fn leads(&self, spec: &Spec, name: Option<&str>, from: &[u32], to: u32) -> bool {
        let mut frontier: Vec<u32> = from.to_vec();
        let mut seen: BTreeSet<u32> = frontier.iter().copied().collect();
        for step in 0..=3 {
            if seen.contains(&to) {
                return true;
            }
            if step == 3 {
                break;
            }
            let mut next = Vec::new();
            for t in frontier {
                for (pi, (part, res)) in self.other(t).parts().zip(self.res_of(t)).enumerate() {
                    let tspec = &self.specs[part.lang()];
                    if tspec.family() != spec.family() {
                        continue;
                    }
                    for (_, p, _) in self.fields_of(t, pi).iter().filter(|f| f.0 == REQUIRE) {
                        let imp = Import { line: 0, path: Some(p.clone()), module: None, alias: None, items: Vec::new(), renamed: Vec::new(), export: false, tail: false, lazy: Lazy::No, arm: Arm::Always, types: false };
                        next.extend(self.resolve_import(self.path(t), tspec, &imp).targets.into_iter().filter(|&x| seen.insert(x)));
                    }
                    for (imp, r) in part.imports().zip(res).filter(|(_, r)| !r.external && !r.scope) {
                        let carries = name.is_none_or(|k| (imp.alias().is_none() && imp.items().is_empty()) || imp.alias().is_some_and(|a| spec.key(a) == k) || imp.items().iter().any(|i| i == "*" || i == "default" || spec.key(i) == k));
                        if carries {
                            next.extend(r.targets.iter().copied().filter(|&x| seen.insert(x)));
                        }
                    }
                }
            }
            frontier = next;
        }
        false
    }

    /// 모듈 파일 t 의 칸 key 가 다른 모듈의 칸을 그대로 넣은 것이면(@forward — Lua `dir.path = core.path`) 그 정의.
    /// 넣은 곳을 네 단까지 따라가 그 파일에 그 이름의 정의가 하나일 때만 답한다
    fn forwarded(&self, spec: &Spec, fam: &'r Fam, key: &str, t: u32) -> Option<DefRef> {
        let (mut t, mut key) = (t, key.to_string());
        for _ in 0..4 {
            let p = self.other(t).parts().position(|p| self.specs[p.lang()].family() == spec.family())?;
            let mut slots = self.fields_of(t, p).iter().filter(|(o, n, _)| o == FORWARD && spec.key(n) == key);
            let (Some((_, _, what)), None) = (slots.next(), slots.next()) else { return None };
            if let Some((alias, item)) = what.split_once('.') {
                let i = self.other(t).parts().nth(p)?.imports().position(|i| i.alias() == Some(alias))?;
                let r = self.res_of(t).get(p)?.get(i)?;
                let (false, false, &[to]) = (r.external, r.scope, &r.targets[..]) else { return None };
                (t, key) = (to, spec.key(item));
            } else {
                key = spec.key(what);
            }
            let mut defs = self.defs_in_file(fam, &key, t);
            match (defs.next(), defs.next()) {
                (Some(d), None) => return Some(d),
                (None, _) => {}
                _ => return None,
            }
        }
        None
    }

    /// 모듈 파일 t 에서 고른 이름 real 을 찾은 결과(ModuleRule.item_target) — 가져오기 줄의 과녁(File 이 아니면 t) · 1b 부름의 하위 모듈 거르기.
    /// 같은 (언어, t, real) 은 여러 파일이 가져오므로 memo 에 담아 한 번만 찾는다. 맨 위 답만 담는다 —
    /// item_in 의 속 부름은 depth 끊기에 따라 답이 달라질 수 있어 담지 않는다.
    fn item_found(&self, spec: &Spec, lang: usize, t: u32, real: &str, memo: &mut ItemMemo) -> Found {
        match memo.entry((lang, t, real.to_string())) {
            Entry::Occupied(e) => {
                let (found, keys) = e.get();
                self.replay(keys);
                *found
            }
            Entry::Vacant(e) => {
                let mark = self.mark();
                let found = self.item_in(spec, t, real, 0, false);
                e.insert((found, self.since(mark)));
                found
            }
        }
    }

    /// 모듈 파일 t 안에서 이름 real 을 찾는다 — item_tiers 의 세 벌 답 가운데 앞 벌부터 처음 나온 것(first_tier).
    /// 실행 때의 답이 있으면 그것, 없으면 `if TYPE_CHECKING:` 안 묶기까지 센 답, 그것도 없으면 함수 몸 안 묶기까지 센 답이다.
    fn item_in(&self, spec: &Spec, t: u32, real: &str, depth: u8, star: bool) -> Found {
        first_tier(&self.item_tiers(spec, t, real, depth, star), TIERS - 1).found
    }

    /// 모듈 파일 t 안에서 이름 real 을 찾은 답을 벌마다 — 벌은 세는 가져오기가 다르다(Import.lazy, tier_of).
    ///
    /// - 0 실행: t 를 돌릴 때 실행되는 가져오기만. Python 이 `from t import real` 을 푸는 차례(t 를 돌린 뒤 t 의 속성 → 없을 때만 하위 모듈)
    /// - 1 타입 검사기: `if TYPE_CHECKING:` 안 가져오기도. 실행 때는 t 의 속성이 아니라서 같은 이름의 하위 모듈(0 벌의 4)보다 뒤다
    /// - 2 마지막: 함수 · lambda 몸 안 가져오기도. 그 몸의 이름만 묶으니 t 의 속성이 아니다 — 앞 두 벌이 아무것도 못 찾았을 때만 본다
    ///   (모듈의 `def __getattr__(name): from .a import real; return real` 처럼 몸 안에서 가져와 내주는 꼴이 여기서 잡힌다)
    ///
    /// 한 벌 안의 차례:
    /// 1. t 의 맨 위 정의
    /// 2. t 가 그 이름을 가져와 묶은 곳(`from .a import real` · `from .a import x as real` · `import a as real`)을 따라감.
    ///    묶은 가져오기의 과녁이 t 자신이면(`pkg/__init__.py` 의 `from . import real`) 따라가지 않고 그 하위 모듈로 — 없으면 Lost.
    ///    따라간 파일에서는 세 벌을 다 본다(item_in) — t 의 속성인 것은 정해졌고 그것이 어디서 왔는지만 찾으면 된다.
    ///    가져온 뒤에 t 가 같은 이름에 다시 대입하면(`angle = wrap(angle)`) 그 속성은 t 의 것이다
    /// 3. `*` 로 연 파일들 가운데 하나에만 있으면 그곳(`_` 로 시작하는 이름은 `*` 로 오지 않는다. `__all__` 은 읽지 않는다).
    ///    `*` 로 연 파일 안은 지금 벌까지만 본다 — 그 파일이 TYPE_CHECKING · 함수 몸 안에서만 묶은 이름은 실행 때 `*` 로 오지 않는다.
    ///    다른 `*` 파일이 같은 이름에 대입만 하면(Var — 답과 다른 파일) 어느 쪽이 남는지 모르니 Lost
    /// 4. 하위 모듈(t 가 index 파일일 때 그 폴더의 real). `*` 로 연 파일 안을 찾을 때(star)는 t 가 그 하위 모듈을 스스로 불러올 때만 —
    ///    불러온 하위 모듈은 t 의 속성이 되어 `*` 로 오고(`from .real import x` · `from .real import *` · `from . import real as r` · `import pkg.real` · `from .real.deep import x`),
    ///    아직 불러오지 않은 하위 모듈은 `*` 로 오지 않는다. 함수 몸 안 · `if TYPE_CHECKING:` 안 가져오기는 t 를 돌릴 때 실행되지 않으니 불러온 것이 아니다(어느 벌에서나)
    ///
    /// 2 · 3 이 보지 않는 것 · 뒤로 미루는 것:
    /// - `except` 손잡이 안 가져오기(Arm::Except)는 대신하는 길이라 혼자서는 답을 정하지 못한다(`from _decimal import *` 의 대신인 `_pydecimal`).
    ///   try 몸의 답과 다르면 다른 엇갈림처럼 Lost 다(`from ._speedups import f` / `from ._native import f`)
    /// - 답이 `if` 의 갈래 안 가져오기(Arm::Branch)로만 왔으면 같은 이름의 하위 모듈(4)이 먼저다 — 어느 갈래가 도는지 모른다
    /// - 접미(import-suffix)로 짐작해 푼 것은 그 이름으로 부를 수 있는 자리(on_path)일 때만 쓰고, 따라간 파일에 그 이름이 없으면 Lost.
    ///   아니면 io.py 의 `from _io import StringIO` 를 따라가 `from io import StringIO` 가 상관없는 `_io.py` 로 간다
    ///
    /// 아무것도 없으면 t 안의 대입(Var)이나 없는 이름(Here). 묶은 가져오기가 저장소 밖 · 여러 곳이거나 서로 다르면 Lost.
    fn item_tiers(&self, spec: &Spec, t: u32, real: &str, depth: u8, star: bool) -> [Ans; TIERS] {
        if depth > 4 {
            return [Ans::of(Found::Lost); TIERS];
        }
        let rule = &spec.conf.module;
        let f = self.other(t);
        // t 가 index 파일(`pkg/__init__.py`)이면 그 폴더의 하위 모듈 name
        let sub = |name: &str| -> Option<u32> {
            let base = f.path().rsplit('/').next().unwrap_or(f.path());
            if !rule.index.iter().any(|x| x == base) {
                return None;
            }
            let exts: Vec<String> = if rule.exts.is_empty() { spec.conf.exts.clone() } else { rule.exts.clone() };
            match self.try_path(&join(dir_of(f.path()), name), &exts, &rule.index, false)[..] {
                [s] => Some(s),
                _ => None,
            }
        };
        let key = spec.key(real);
        // t 가 real 에 대입하는 곳 — (줄, 갈래 안인가)
        let rebinds: Vec<(At, bool)> = f.parts().filter(|p| self.specs[p.lang()].family() == spec.family()).flat_map(|p| p.rebinds()).filter(|(n, ..)| spec.key(n) == key).map(|(_, l, b)| (l, b)).collect();
        // (그 가져오기를 세기 시작하는 벌, 갈래, 답)
        let mut bound: Vec<(usize, Arm, Found)> = Vec::new();
        // `*` 로 연 파일 — (벌, 갈래, 뒤에 다시 대입하는가, 파일)
        let mut stars: Vec<(usize, Arm, bool, u32)> = Vec::new();
        for (pi, part) in f.parts().enumerate() {
            if self.specs[part.lang()].family() != spec.family() {
                continue;
            }
            if part.defs().any(|d| spec.key(d.name()) == key && d.file_level()) {
                return [Ans::of(Found::File(t)); TIERS];
            }
            for (imp, r) in part.imports().zip(&self.res_of(t)[pi]) {
                let tier = tier_of(imp.lazy());
                // 가져온 뒤의 대입 — 갈래 안 대입은 가져오기도 갈래 안일 때만 센다(`if X: from .a import y  else: y = z`).
                // 늘 도는 가져오기를 가끔 도는 대입(`if BACKEND == 'sage': f = …`)이 덮는다고 보지 않는다
                let rebound = imp.lazy() == Lazy::No && rebinds.iter().any(|&(l, b)| l > imp.at() && (!b || imp.arm() == Arm::Branch));
                let guess = r.strategy == "import-suffix";
                let one = match r.targets[..] {
                    [x] if !r.external && !r.scope && (!guess || imp.module().is_none_or(|m| self.on_path(spec, x, m))) => Some(x),
                    _ => None,
                };
                if imp.items().iter().any(|i| i == "*") {
                    stars.extend(one.filter(|&x| x != t).map(|x| (tier, imp.arm(), rebound, x)));
                    continue;
                }
                let found = if let Some(local) = imp.items().iter().find(|i| spec.key(i) == key) {
                    let name = imp.real_name(local);
                    match one {
                        _ if rebound => Found::File(t),
                        // 제 꾸러미에서 고른 이름(`from . import real`)은 하위 모듈이다 — 따라가면 제자리로 돈다
                        Some(x) if x == t => sub(name).map_or(Found::Lost, Found::File),
                        Some(x) => match self.item_in(spec, x, name, depth + 1, false) {
                            Found::Here if guess => Found::Lost,
                            Found::Here | Found::Var(_) => Found::File(x),
                            other => other,
                        },
                        None => Found::Lost,
                    }
                } else if imp.items().is_empty() && imp.alias().or(imp.module()).is_some_and(|a| spec.key(a) == key) {
                    // `import a as real` · `import real` — 둘 다 이름 real 을 그 모듈에 묶는다(점 있는 `import a.b` 는 열쇠와 같을 수 없다).
                    // `import real` 은 따라가지 않고 Lost — 다른 갈래의 답과 엇갈리게만 한다. 따라가면 표준 모듈(`import re`)이 상관없는
                    // `re.py` 로 가고, 플랫폼에 따라 None 이 되는 것(`if IS_WIN: import colorama`)을 그은다
                    match one {
                        _ if rebound => Found::File(t),
                        Some(x) if imp.alias().is_some() => Found::File(x),
                        _ => Found::Lost,
                    }
                } else {
                    continue;
                };
                bound.push((tier, imp.arm(), found));
            }
        }
        // `*` 로 연 파일 안의 답과 하위 모듈은 묶기로 정해지지 않는 벌이 있을 때만, 한 번만 찾는다(벌마다 같다)
        let mut inner: Option<Vec<StarAns>> = None;
        let mut below: Option<Option<u32>> = None;
        std::array::from_fn(|tier| {
            // 4 의 하위 모듈
            let mut module = || *below.get_or_insert_with(|| sub(real).filter(|&s| !star || self.loads(spec, t, s, &key)));
            // except 손잡이에서 못 푼 것(`except ImportError: from cmdline import f`)은 손잡이 밖의 묶기가 있으면 치지 않는다
            let outside = bound.iter().any(|b| b.0 <= tier && b.1 != Arm::Except);
            let mut mine = bound.iter().filter(|b| b.0 <= tier && !(outside && b.1 == Arm::Except && b.2 == Found::Lost));
            if let Some(&(_, arm, mut found)) = mine.next() {
                let (mut branch, mut fallback) = (arm == Arm::Branch, arm == Arm::Except);
                for &(_, arm, other) in mine {
                    branch &= arm == Arm::Branch;
                    fallback &= arm == Arm::Except;
                    if other != found {
                        found = Found::Lost;
                    }
                }
                // except 손잡이에서만 묶었으면 무엇이 되는지 모른다
                if fallback {
                    return Ans::of(Found::Lost);
                }
                return match (branch && matches!(found, Found::File(_))).then(&mut module).flatten() {
                    Some(s) => Ans::of(Found::File(s)),
                    None => Ans { found, branch },
                };
            }
            // `*` 로 연 파일 가운데 대입만 하는 곳 — 이 벌까지
            let mut unseen: Option<u32> = None;
            if !real.starts_with('_') {
                let inner = inner.get_or_insert_with(|| stars.iter().map(|&(from, arm, rebound, x)| (from, arm, rebound, self.item_tiers(spec, x, real, depth + 1, true))).collect());
                // 과녁 → (갈래 안 가져오기로만 왔는가, except 손잡이로만 왔는가)
                let mut hits: BTreeMap<u32, (bool, bool)> = BTreeMap::new();
                for &(from, arm, rebound, ref tiers) in inner.iter() {
                    if from > tier {
                        continue;
                    }
                    let a = first_tier(tiers, tier);
                    match a.found {
                        Found::File(g) => {
                            let e = hits.entry(if rebound { t } else { g }).or_insert((true, true));
                            e.0 &= arm == Arm::Branch || a.branch;
                            e.1 &= arm == Arm::Except;
                        }
                        Found::Var(v) => unseen = Some(if unseen.is_none_or(|u| u == v) { v } else { MANY }),
                        Found::Here | Found::Lost => {}
                    }
                }
                if hits.len() > 1 {
                    return Ans::of(Found::Lost);
                }
                if let Some((g, (branch, _))) = hits.pop_first().filter(|h| !h.1 .1) {
                    return match branch.then(&mut module).flatten() {
                        Some(s) => Ans::of(Found::File(s)),
                        None if unseen.is_some_and(|v| v != g) => Ans::of(Found::Lost),
                        None => Ans { found: Found::File(g), branch },
                    };
                }
            }
            Ans::of(match module() {
                Some(s) => Found::File(s),
                None if !rebinds.is_empty() => Found::Var(if unseen.is_none_or(|v| v == t) { t } else { MANY }),
                None => unseen.map_or(Found::Here, Found::Var),
            })
        })
    }

    /// 접미(import-suffix)로 짐작해 푼 과녁 x 를 모듈 글 module 로 정말 부를 수 있는가 — 이름 앞의 폴더(sys.path 에 놓여야 하는 곳)가
    /// 꾸러미(index 파일이 있는 폴더)면 아니라고 본다. 꾸러미 안 파일은 그 짧은 이름으로 불리지 않는다(`from _io import x` 는 `pkg/client/_io.py` 가 아니다)
    fn on_path(&self, spec: &Spec, x: u32, module: &str) -> bool {
        let rule = &spec.conf.module;
        let path = self.path(x);
        let (dir, base) = path.rsplit_once('/').unwrap_or(("", path));
        let stem = if rule.index.iter().any(|i| i == base) { dir.to_string() } else { join(dir, base.rsplit_once('.').map_or(base, |(s, _)| s)) };
        let name = mod_segs(module, &msep_of(rule)).join("/");
        let Some(root) = stem.strip_suffix(name.as_str()) else { return true };
        let root = root.trim_end_matches('/');
        root.is_empty() || !rule.index.iter().any(|i| self.file(&join(root, i)).is_some())
    }

    /// 모듈 파일 t 가 하위 모듈 s(이름의 key 는 key)를 스스로 불러오는가 — 가져오기 과녁에 s 가 있거나(`from .s import x` · `from .s import *` · `import pkg.s`),
    /// s 가 꾸러미(index 파일)이고 과녁이 그 안이거나(`from .s.deep import x` — 안을 불러오면 s 도 불러온다),
    /// 과녁이 t 자신인 가져오기가 s 를 고른다(`from . import s` · `from . import s as r`). 저장소 밖 · 이름공간(scope) 가져오기는 세지 않는다.
    /// t 를 돌릴 때 실행되는 가져오기만 센다 — 함수 · lambda 몸 안, `if TYPE_CHECKING:` 안 가져오기(Import.lazy)는 그 몸을 부르거나
    /// 타입 검사기가 읽을 때만 돌아서 t 를 `*` 로 여는 때에는 하위 모듈이 아직 속성이 아니다. 클래스 몸 · try · 보통 if 안은 센다.
    fn loads(&self, spec: &Spec, t: u32, s: u32, key: &str) -> bool {
        let sp = self.path(s);
        let base = sp.rsplit('/').next().unwrap_or(sp);
        let inside = spec.conf.module.index.iter().any(|x| x == base).then(|| format!("{}/", dir_of(sp)));
        let hit = |x: u32| x == s || inside.as_ref().is_some_and(|d| self.path(x).starts_with(d.as_str()));
        self.other(t).parts().zip(self.res_of(t)).filter(|(part, _)| self.specs[part.lang()].family() == spec.family()).any(|(part, res)| {
            part.imports().zip(res).any(|(imp, r)| {
                imp.lazy() == Lazy::No && !r.external && !r.scope && (r.targets.iter().any(|&x| hit(x)) || (r.targets[..] == [t] && imp.items().iter().any(|i| spec.key(imp.real_name(i)) == key)))
            })
        })
    }

    /// 지금 파일(begin)에서 쓴 줄(정렬하기 전 · 겹친 것 있음)
    pub(crate) fn file_rows(&self, memo: &mut ItemMemo) -> Vec<Row> {
        let (fi, f) = (self.me(), self.own());
        let path = f.path.as_str();
        let mut out: Vec<Row> = Vec::new();
        for (pi, part) in f.facts.parts.iter().enumerate() {
            let spec = &self.specs[part.lang];
            let Some(fam) = self.fam(spec.family()) else { continue };
            let res = &self.own_res()[pi];
            // 가져오기 줄
            for (imp, r) in part.imports.iter().zip(res) {
                // 글자로 읽은 이름공간이 끼면 그 이름공간의 파일이 정말 여럿인지 덜 확실하다 — 두셋이면 모두 짐작으로 적는다
                let unsure = r.scope && r.targets.len() < 4 && r.targets.iter().any(|&t| self.other(t).parts().any(|p| p.package_text()));
                if (r.scope && !unsure) || r.external || r.targets.len() > 3 {
                    continue;
                }
                let how = if unsure { "import-many" } else { r.strategy };
                // item_target: 과녁이 하나인 고른 이름 가져오기는 이름마다 그 이름이 있는 파일로
                let tos: Vec<u32> = match r.targets[..] {
                    [t] if spec.conf.module.item_target && imp.module.is_some() && imp.items.iter().any(|i| i != "*") => {
                        imp.items.iter().filter(|i| *i != "*").map(|i| match self.item_found(spec, part.lang, t, imp.real_name(i), memo) {
                                Found::File(g) => g,
                                Found::Var(_) | Found::Here | Found::Lost => t,
                            })
                            .collect()
                    }
                    _ => r.targets.clone(),
                };
                for t in tos {
                    if t == fi {
                        continue;
                    }
                    let to = self.path(t);
                    let base = to.rsplit('/').next().unwrap_or(to);
                    // 읽지 않은 파일(--paths)은 안의 이름을 모른다 — 이름을 비워 파일 자체를 가리킨다
                    let name = if self.path_only(t) { String::new() } else { base.split('.').next().unwrap_or(base).to_string() };
                    // 타입만 가져온 것은 불러오지 않는다 — 지도 선이 아니라 파일 사이 쓰임으로(TS 읽개의 `*` · use 줄과 같은 꼴)
                    let (name, kind) = if imp.types { ("*".into(), "use") } else { (name, "import") };
                    out.push(Row { from: path.into(), line: imp.line, to: to.into(), name, kind, defline: None, strategy: how, grade: spec.grade(how) });
                }
            }
            let scopes = spec.conf.module_scopes.then(|| ml::Scopes::new(self, f, pi)).flatten();
            let guessed: Vec<(String, Res)> = scopes.iter().flat_map(|s| s.params(&part.calls)).map(|(called, m)| (spec.key(&called), self.resolve_import(path, spec, &Import { line: 0, path: Some(m), module: None, alias: None, items: Vec::new(), renamed: Vec::new(), export: false, tail: false, lazy: Lazy::No, arm: Arm::Always, types: false }))).collect();
            // 받는 쪽 이름 · 가져온 이름 표
            let mut aliases: HashMap<String, &Res> = HashMap::new();
            // typed_items: 바꿔 묶은 이름(`use a::ContextSeparator as Separator`)의 진짜 끝 조각 — 소유자 impl 을 찾을 때 쓴다
            let mut alias_tail: HashMap<String, String> = HashMap::new();
            let mut items: HashMap<String, &Res> = HashMap::new();
            // 고른 이름 → 그 가져오기(받는 쪽이 하위 모듈일 때 다시 풀어 본다)
            let mut item_of: HashMap<String, (&Import, String, &Res)> = HashMap::new();
            // 이름 → 묶은 곳(모듈, 진짜 이름). 서로 다른 곳에 두 번 묶인 이름(if · try 갈래)은 split — 어느 것이 도는지 모른다
            let mut bound_as: HashMap<String, (Option<&str>, &str)> = HashMap::new();
            let mut split: HashSet<String> = HashSet::new();
            let mut imported: BTreeSet<u32> = BTreeSet::new();
            // include_order: imported 파일 → 그 파일이 이 파일에 처음 닿는 가져오기 줄(넣은 파일이 또 넣은 것은 그 위 가져오기의 줄)
            let mut included_at: HashMap<u32, u32> = HashMap::new();
            let mut scope_files: BTreeSet<u32> = BTreeSet::new();
            // 가져오기가 가리킨 파일 전부(고른 이름 · 별칭 · 이름공간 가리지 않고)
            let mut visible: BTreeSet<u32> = BTreeSet::new();
            // new_scoped_closed: 저장소 밖 꾸러미를 통째로 여는 가져오기(`import cats.implicits._`)가 이 파일에 있다
            let mut open_ext = false;
            for (imp, r) in part.imports.iter().zip(res) {
                // `export { a } from './m'` · `export * from './m'` 는 이 파일에 이름을 묶지 않는다
                if spec.conf.es_exports && imp.export {
                    visible.extend(r.targets.iter().copied().filter(|_| !r.external));
                    continue;
                }
                if let Some(a) = &imp.alias {
                    aliases.insert(spec.key(a), r);
                    if let (true, Some(m)) = (spec.conf.typed_items, &imp.module) {
                        if let Some(last) = mod_segs(m.trim_start_matches('.'), &msep_of(&spec.conf.module)).last() {
                            alias_tail.insert(spec.key(a), last.to_string());
                        }
                    }
                } else if let (Some(m), true) = (&imp.module, imp.items.is_empty()) {
                    let segs = mod_segs(m.trim_start_matches('.'), &msep_of(&spec.conf.module));
                    if let Some(last) = segs.last() {
                        aliases.entry(spec.key(&segs.join("."))).or_insert(r);
                        // 과녁 파일들이 가져오는 이름(@bind, Go package 절)을 적었으면 경로 끝 조각 대신 그 이름들로 묶는다(`…/hcl/v2` → hcl)
                        let binds = self.binds_of(spec, r);
                        if binds.is_empty() {
                            aliases.entry(spec.key(last)).or_insert(r);
                        }
                        for b in binds {
                            aliases.entry(spec.key(&b)).or_insert(r);
                        }
                    }
                } else if let (Some(p), true, true) = (&imp.path, imp.items.is_empty(), spec.conf.path_alias) {
                    let base = p.trim_end_matches('/').rsplit(['/', ':']).next().unwrap_or(p);
                    let stem = base.split('.').next().unwrap_or(base);
                    if !stem.is_empty() {
                        aliases.entry(spec.key(stem)).or_insert(r);
                    }
                }
                let from = imp.module.as_deref().or(imp.path.as_deref());
                let mut bind = |k: String, to| {
                    if bound_as.insert(k.clone(), to).is_some_and(|old| old != to) {
                        split.insert(k);
                    }
                };
                if let Some(a) = &imp.alias {
                    bind(spec.key(a), (from, ""));
                }
                for it in &imp.items {
                    if it != "*" {
                        let k = spec.key(it.rsplit('.').next().unwrap_or(it));
                        bind(k.clone(), (from, imp.real_name(it)));
                        items.insert(k.clone(), r);
                        item_of.insert(k, (imp, it.clone(), r));
                    }
                }
                if !r.external {
                    visible.extend(r.targets.iter().copied());
                }
                let opens = imp.items.iter().any(|i| i == "*") || (imp.items.is_empty() && imp.alias.is_none() && spec.conf.open_import);
                if r.external || !opens {
                    open_ext |= r.external && opens;
                    continue;
                }
                if r.scope {
                    scope_files.extend(r.targets.iter().copied());
                } else {
                    imported.extend(r.targets.iter().copied());
                    if spec.conf.include_order {
                        for &t in &r.targets {
                            let at = included_at.entry(t).or_insert(imp.line);
                            *at = (*at).min(imp.line);
                        }
                    }
                }
            }
            for (m, r) in &guessed {
                aliases.entry(m.clone()).or_insert(r);
            }
            if spec.conf.transitive {
                let mut frontier: Vec<u32> = imported.iter().copied().collect();
                for _ in 0..3 {
                    let mut next = Vec::new();
                    for t in frontier {
                        for (tp, tr) in self.other(t).parts().zip(self.res_of(t)) {
                            if self.specs[tp.lang()].family() != spec.family() {
                                continue;
                            }
                            for r in tr.iter().filter(|r| !r.external && !r.scope) {
                                for &x in &r.targets {
                                    if imported.insert(x) {
                                        next.push(x);
                                    }
                                    // 더 이른 줄로도 닿으면 그 줄을 쓴다 — 이미 본 파일의 줄이 내려가도 그 밑은 다시 걷지 않는다(늦은 줄로 남으면 짐작으로 내릴 뿐 틀린 확정은 안 생긴다)
                                    if let Some(&from) = included_at.get(&t).filter(|_| spec.conf.include_order) {
                                        let at = included_at.entry(x).or_insert(from);
                                        *at = (*at).min(from);
                                    }
                                }
                            }
                        }
                    }
                    frontier = next;
                }
            }
            imported.remove(&fi);
            // 연 파일들이 @export 로 다시 내보낸 파일(3 단까지) → 보이는 이름(None = 다, show 면 그 이름들) — 받는 쪽 없는 부름이 imported 다음에 본다(reexport)
            let mut exported: HashMap<u32, Option<HashSet<String>>> = HashMap::new();
            if self.any_export() {
                let mut frontier: Vec<(u32, Option<HashSet<String>>)> = imported.iter().map(|&t| (t, None)).collect();
                for _ in 0..3 {
                    let mut next = Vec::new();
                    for (t, lim) in frontier {
                        for (part_t, res_t) in self.other(t).parts().zip(self.res_of(t)) {
                            if self.specs[part_t.lang()].family() != spec.family() {
                                continue;
                            }
                            for (timp, r) in part_t.imports().zip(res_t) {
                                if !timp.export() || r.external || r.scope {
                                    continue;
                                }
                                let own: Option<HashSet<String>> = if timp.items().is_empty() || timp.items().iter().any(|i| i == "*") {
                                    None
                                } else {
                                    Some(timp.items().iter().map(|i| spec.key(i.rsplit('.').next().unwrap_or(i))).collect())
                                };
                                let names = match (&lim, own) {
                                    (None, o) => o,
                                    (Some(a), None) => Some(a.clone()),
                                    (Some(a), Some(b)) => Some(a.intersection(&b).cloned().collect()),
                                };
                                for &x in &r.targets {
                                    if x == fi || imported.contains(&x) {
                                        continue;
                                    }
                                    let grew = match exported.get_mut(&x) {
                                        None => {
                                            exported.insert(x, names.clone());
                                            true
                                        }
                                        Some(None) => false,
                                        Some(Some(have)) => match &names {
                                            None => {
                                                exported.insert(x, None);
                                                true
                                            }
                                            Some(more) => {
                                                let n = have.len();
                                                have.extend(more.iter().cloned());
                                                have.len() > n
                                            }
                                        },
                                    };
                                    if grew {
                                        next.push((x, exported[&x].clone()));
                                    }
                                }
                            }
                        }
                    }
                    frontier = next;
                }
            }
            // 확실한(EXTRACTED) 가져오기로만 닿는 파일들 — 나머지(경로 꼬리로 짐작한 #include <unistd.h> 등)로만 닿는 파일의 부름은 EXTRACTED 로 내지 않는다
            let strong: BTreeSet<u32> = {
                let mut st: BTreeSet<u32> = part.imports.iter().zip(res).filter(|(_, r)| !r.external && spec.grade(r.strategy) == "EXTRACTED").flat_map(|(_, r)| r.targets.iter().copied()).collect();
                if spec.conf.transitive {
                    let mut frontier: Vec<u32> = st.iter().copied().collect();
                    for _ in 0..3 {
                        let mut next = Vec::new();
                        for t in frontier {
                            for (tp, tr) in self.other(t).parts().zip(self.res_of(t)) {
                                let tspec = &self.specs[tp.lang()];
                                if tspec.family() != spec.family() {
                                    continue;
                                }
                                for r in tr.iter().filter(|r| !r.external && !r.scope && tspec.grade(r.strategy) == "EXTRACTED") {
                                    for &x in &r.targets {
                                        if st.insert(x) {
                                            next.push(x);
                                        }
                                    }
                                }
                            }
                        }
                        frontier = next;
                    }
                }
                st
            };
            let weak = |f: u32| (imported.contains(&f) || visible.contains(&f) || scope_files.contains(&f)) && !strong.contains(&f);
            let pkg_key = part.package.as_ref().map(|p| spec.key(p)).unwrap_or_else(|| format!("dir:{}", dir_of(path)));
            let local: HashSet<String> = part.defs.iter().map(|d| spec.key(&d.name)).collect();
            let self_names: Vec<String> = spec.conf.self_names.iter().map(|s| spec.key(s)).collect();
            // 이 파일 클래스들의 부모(3 대까지) — 끝 이름 열쇠
            let file_bases_of = || -> Vec<String> { part.defs.iter().filter(|d| d.kind.holds()).flat_map(|d| d.bases.iter().map(|b| spec.key(b))).collect() };
            let parents: BTreeSet<String> = self.ancestors(spec, fam, file_bases_of(), 3);
            let deep: std::cell::OnceCell<BTreeSet<String>> = std::cell::OnceCell::new();
            let bare_self = spec.conf.bare == "self";
            let bare_both = spec.conf.bare == "both";
            let mut vars: HashMap<String, &String> = part.vars.iter().map(|(n, t)| (spec.key(n), t)).collect();
            // 필드 타입(Conf.field_types): (둘러싼 클래스 열쇠, 필드 열쇠) → 타입 글
            let fields: HashMap<(String, String), &str> = part.fields.iter().map(|(o, n, t)| ((spec.key(o), spec.key(n)), t.as_str())).collect();
            // 제 표 이름(@forward)
            let own_tables: BTreeSet<&str> = part.fields.iter().filter(|(o, n, _)| o == FORWARD && n.is_empty()).map(|(_, _, t)| t.as_str()).collect();
            // header_vars: 같은 폴더 · 같은 줄기의 넣은 파일(db_impl.cc ↔ db_impl.h)의 변수 타입 — 이 파일에 없는 이름만, 파일끼리 다르면 뺀다
            if spec.conf.header_vars {
                let stem = |p: &str| -> String {
                    let b = p.rsplit('/').next().unwrap_or(p);
                    b.split('.').next().unwrap_or(b).to_string()
                };
                let (my_dir, my_stem) = (dir_of(path), stem(path));
                let mut extra: HashMap<String, Option<&String>> = HashMap::new();
                let twins: BTreeSet<u32> = res.iter().filter(|r| !r.external && !r.scope).flat_map(|r| r.targets.iter().copied()).filter(|&t| t != fi && dir_of(self.path(t)) == my_dir && stem(self.path(t)) == my_stem).collect();
                for t in twins {
                    for (lang, theirs) in self.vars_of(t) {
                        if self.specs[lang].family() != spec.family() {
                            continue;
                        }
                        for (n, ty) in theirs {
                            let e = extra.entry(spec.key(n)).or_insert(Some(ty));
                            if e.is_some_and(|x| x != ty) {
                                *e = None;
                            }
                        }
                    }
                }
                for (n, ty) in extra {
                    if let Some(ty) = ty {
                        vars.entry(n).or_insert(ty);
                    }
                }
            }
            // type_imports: 한 이름에 적어 둔 타입이 여럿인 변수(extract 가 버리지 않고 넘긴다) — 이름 → 적어 둔 타입들
            let mut var_types: HashMap<String, Vec<&str>> = HashMap::new();
            if spec.conf.type_imports {
                for (n, t) in &part.vars {
                    var_types.entry(spec.key(n)).or_default().push(t);
                }
                var_types.retain(|_, ts| ts.len() > 1);
            }
            // type_imports: 적어 둔 타입 이름(한정 이름일 수 있다)을 이 파일에서 풀어 그 클래스를 둔 파일들 —
            // 가져온 한 타입 → 이 파일 → 같은 꾸러미(nearest_copy 면 가까운 사본) → a.b.* 로 연 꾸러미 차례.
            // Err = 저장소 밖 타입, Ok(None) = 못 풂
            let type_home = |w: &str| -> Result<Option<BTreeSet<u32>>, ()> {
                let segs: Vec<&str> = w.split('.').collect();
                let lk = spec.key(segs.last().copied().unwrap_or(w));
                let holder_files = |ok: &dyn Fn(u32) -> bool| -> Vec<u32> {
                    let fs: BTreeSet<u32> = self.defs(fam, &lk).filter(|d| self.def(*d).kind().holds() && ok(d.file)).map(|d| d.file).collect();
                    fs.into_iter().collect()
                };
                let near = |fs: Vec<u32>| if spec.conf.nearest_copy { self.nearest_copy(fs, path) } else { fs };
                let some = |fs: Vec<u32>| Ok((!fs.is_empty()).then(|| fs.into_iter().collect()));
                if segs.len() > 1 {
                    // 이 파일에 둔 타입을 바깥 이름부터 적은 것(`Own.Setter` · `Own.Mid.Setter`) — 이 파일의 그 타입이다(안에 둔 타입은 꾸러미 · 가져온 이름보다 가깝다).
                    // 여기서 막지 않으면 못 풂(Ok(None))이 되어 끝 이름이 같은 다른 파일의 타입(남의 Setter)으로 이었다.
                    // 이 파일에 적혀 있지 않은 것(부모에게 물려받은 안쪽 타입)은 아래 길 그대로
                    let outer: Vec<String> = segs[..segs.len() - 1].iter().map(|s| spec.key(s)).collect();
                    let own = part.defs.iter().any(|d| {
                        let held: Vec<String> = d.container.split('.').filter(|y| !y.is_empty()).map(|y| spec.key(y)).collect();
                        d.kind.holds() && spec.key(&d.name) == lk && held.ends_with(&outer)
                    });
                    if own {
                        return some(vec![fi]);
                    }
                    // 한정 이름(org.x.Step · Outer.Inner)
                    return match (self.module(fam, &spec.key(w)), aliases.get(&spec.key(segs[0]))) {
                        (Some((fs, false)), _) => some(near(holder_files(&|f| fs.contains(&f)))),
                        (_, Some(a)) if a.external => Err(()),
                        (_, Some(a)) => some(holder_files(&|f| a.targets.contains(&f))),
                        // 작은 글자 꾸러미 이름으로 시작하는데 저장소에 없는 한정 이름 — 밖 타입
                        _ if segs[0].starts_with(|ch: char| ch.is_lowercase()) => Err(()),
                        // class_first: `X.Y` 의 X 라는 타입이 저장소에 없다 — 밖 타입의 안쪽 타입(Map.Entry)
                        _ if spec.conf.class_first && !self.defs(fam, &spec.key(segs[0])).any(|d| self.def(d).kind().holds()) => Err(()),
                        _ => Ok(None),
                    };
                }
                let held = self.package(fam, &pkg_key);
                let same = held.as_deref();
                // class_first: 남의 안쪽 타입은 끝 이름만으로 안 보인다 — 물려받았거나(부모 이름 — 깊은 사슬까지) `import a.Outer.*` 로 연 것만
                let inherited = |k: &str| parents.contains(k) || deep.get_or_init(|| self.ancestors(spec, fam, file_bases_of(), 12)).contains(k);
                let seen = |d: DefRef| {
                    let outer = self.def(d).container().rsplit('.').next().unwrap_or("");
                    !spec.conf.class_first || outer.is_empty() || inherited(&spec.key(outer)) || part.imports.iter().any(|i| i.items.iter().any(|x| x == "*") && i.module.as_deref().and_then(|m| m.rsplit('.').next()) == Some(outer))
                };
                let visible_in = |ok: &dyn Fn(u32) -> bool| -> Vec<u32> {
                    let fs: BTreeSet<u32> = self.defs(fam, &lk).filter(|&d| self.def(d).kind().holds() && ok(d.file) && seen(d)).map(|d| d.file).collect();
                    fs.into_iter().collect()
                };
                match aliases.get(&lk) {
                    Some(a) if a.external => Err(()),
                    Some(a) => some(holder_files(&|f| a.targets.contains(&f))),
                    None if local.contains(&lk) && !holder_files(&|f| f == fi).is_empty() => some(vec![fi]),
                    None => {
                        let fs = near(visible_in(&|f| same.is_some_and(|s| s.contains(&f))));
                        let fs = if fs.is_empty() { visible_in(&|f| imported.contains(&f) || scope_files.contains(&f)) } else { fs };
                        // 부모 클래스 안에 둔 클래스(물려받은 멤버 타입)
                        let fs = if fs.is_empty() {
                            let ds = self.defs(fam, &lk).filter(|d| {
                                let def = self.def(*d);
                                def.kind().holds() && def.container().rsplit('.').next().is_some_and(|o| parents.contains(&spec.key(o)))
                            });
                            ds.map(|d| d.file).collect::<BTreeSet<u32>>().into_iter().collect()
                        } else {
                            fs
                        };
                        // 어디서도 안 보이는 이름 — java.lang 같은 밖 타입이거나 타입 매개변수(T)다
                        if fs.is_empty() {
                            return Err(());
                        }
                        some(fs)
                    }
                }
            };
            let overload = spec.conf.overload;
            // alias_types: 가져오며 바꾼 타입 이름 → 진짜 끝 이름(`import a.Item as Entry` · `using R = X.Repo;`).
            // 가져오기가 저장소 밖이면 None — 밖 타입(`using IMelLogger = Microsoft…ILogger`)을 끝 이름이 같은 저장소 클래스로 보지 않는다
            let type_alias: HashMap<String, Option<String>> = if spec.conf.alias_types {
                part.imports
                    .iter()
                    .zip(res)
                    .filter_map(|(imp, r)| {
                        let (a, m) = (imp.alias.as_ref()?, imp.module.as_ref()?);
                        let real = mod_segs(m, &msep_of(&spec.conf.module)).last()?.to_string();
                        (spec.key(&real) != spec.key(a)).then(|| (spec.key(a), (!r.external).then_some(real)))
                    })
                    .collect()
            } else {
                HashMap::new()
            };
            let super_keys: Vec<String> = spec.conf.super_names.iter().map(|s| spec.key(s)).collect();
            // 이 파일 클래스들의 바로 위 부모(super_names 부름이 가까운 대부터 찾는 시작점)
            let file_bases: Vec<String> = part.defs.iter().filter(|d| d.kind.holds()).flat_map(|d| d.bases.iter().map(|b| spec.key(b))).collect();
            // 부름을 둘러싼 클래스의 바로 위 부모(owner_parents) — 그 클래스 정의가 이 파일에 있으면 그것, 없으면 보이는 파일, 없으면 저장소 전체의 같은 이름 클래스
            let owner_bases = |o: &str| -> Vec<String> {
                let ok = spec.key(o);
                let ds: Vec<DefRef> = self.defs(fam, &ok).filter(|d| self.def(*d).kind().holds()).collect();
                let here: Vec<DefRef> = ds.iter().copied().filter(|d| d.file == fi).collect();
                let seen_files: Vec<DefRef> = ds.iter().copied().filter(|d| visible.contains(&d.file) || imported.contains(&d.file)).collect();
                let chosen = if !here.is_empty() {
                    here
                } else if !seen_files.is_empty() {
                    seen_files
                } else {
                    ds
                };
                chosen.iter().flat_map(|d| self.def(*d).bases().iter().map(|b| spec.key(b))).collect()
            };

            // 남이 가져올 수 없는 파일(private_files) — 다른 꾸러미 것은 늘, 같은 꾸러미 것은 이 파일이 그런 파일이 아닐 때 보이지 않는다
            let me_private = spec.private(path);
            let same_held = self.package(fam, &pkg_key);
            let same_pkg = same_held.as_deref();
            let none: BTreeSet<u32> = BTreeSet::new();
            let hidden = |g: u32| -> bool { g != fi && spec.private(self.path(g)) && !(me_private && same_pkg.is_some_and(|s| s.contains(&g))) };
            // 첫 줄 #! 로만 읽는 실행 스크립트가 있는 무리면 그 규칙을 가진 언어(.bats 처럼 셸 무리의 다른 언어에서 부를 때도)
            let by_shebang = self.specs.iter().find(|s| !s.conf.shebangs.is_empty() && s.family() == spec.family());

            // 몫 하나 안의 기억 — 같은 것을 부름마다 다시 풀지 않는다. 답이 기대는 aliases · imported · visible · local · pkg_key 가
            // 몫마다 달라 몫을 넘겨 쓰지 않는다
            let mut homes: HashMap<String, Result<Option<BTreeSet<u32>>, ()>> = HashMap::new(); // 적어 둔 타입 → type_home
            let mut es_spaces: HashMap<(String, String), Option<EsAt>> = HashMap::new(); // es_exports: (이름공간 받는 쪽, 부른 이름) → 위와 같은 것
            let mut es_items: HashMap<String, Option<EsAt>> = HashMap::new(); // es_exports: 묶은 이름 → (가져온 모듈, 저쪽에서의 이름, 그것이 닿은 것)
            let mut reexports: HashMap<(String, String), BTreeSet<u32>> = HashMap::new(); // (쓴 이름, 찾는 이름) → 다시 내보낸 파일
            let mut submodules: HashMap<String, Res> = HashMap::new(); // 받는 쪽 첫 조각 → 하위 모듈 가져오기 푼 것
            let mut bases_of: HashMap<&str, Vec<String>> = HashMap::new(); // 주인 → 바로 위 부모
            // (주인, 없으면 None = 이 파일 클래스들) → 부모에서 3 대까지 · 6 대까지 더 올라야 나오는 것
            let mut ups3: HashMap<&str, BTreeSet<String>> = HashMap::new();
            let mut ups6: HashMap<Option<&str>, BTreeSet<String>> = HashMap::new();
            let mut ups_own: HashMap<(&str, usize), BTreeSet<String>> = HashMap::new(); // 이 파일에 있는 주인 · 몇 대까지 → 조상

            // class_first: 부모 기억과 이 파일의 타입들(첫 줄, 끝 줄, 정의 자리)
            let supers = members::SuperMemo::default();
            let own_types: Vec<(u32, u32, usize)> = if spec.conf.class_first { part.defs.iter().enumerate().filter(|(_, d)| d.kind.holds()).map(|(i, d)| (d.line, d.end, i)).collect() } else { Vec::new() };
            // 그 줄을 둘러싼 타입들 — 안쪽부터
            let enclosing_types = |line: u32| -> Vec<DefRef> {
                let mut v: Vec<&(u32, u32, usize)> = own_types.iter().filter(|t| t.0 <= line && line <= t.1).collect();
                v.sort_by_key(|t| (t.1 - t.0, u32::MAX - t.0));
                v.into_iter().map(|t| DefRef { file: fi, part: pi as u16, def: t.2 as u32 }).collect()
            };
            // return-type: 부름마다 이 몫의 줄이 든 자리(spans[i]..spans[i + 1])와, 확정 여부와 함께 낸 정의들
            let typed_calls = spec.conf.return_type && part.calls.iter().any(|c| c.recv_call.is_some());
            let mut spans: Vec<usize> = Vec::with_capacity(part.calls.len() + 1);
            let mut seen: Vec<Vec<(DefRef, bool, &'static str)>> = vec![Vec::new(); if typed_calls { part.calls.len() } else { 0 }];
            let by_shape = spec.conf.shape == "sv";
            // Nim: `*` 없는 정의는 그 파일에서만 보인다. include 로 끼워 넣은 파일은 이 파일의 글이다
            let marked = spec.conf.shape == "nim";
            let included: BTreeSet<u32> = part.imports.iter().zip(res).filter(|(i, r)| marked && i.alias.is_none() && !r.external && i.items.iter().any(|x| x == "*")).flat_map(|(_, r)| r.targets.iter().copied()).collect();
            // 인자 수로 다른 겹이름을 고른 부름들(prove 가 옛 줄을 바로잡을지 볼 때 쓴다)
            let mut moved: BTreeSet<usize> = BTreeSet::new();
            for (ci, c) in part.calls.iter().enumerate() {
                spans.push(out.len());
                // shape: 둘러싼 클래스의 부모 하나가 저장소 밖이라 그 부모의 것일 수 있다 — 바깥 함수로 이은 줄을 확정하지 않는다
                let doubt = std::cell::Cell::new(false);
                if let Some(answer) = scopes.as_ref().map(|s| s.call(spec, c)) {
                    let how = if c.recv.is_some() { "alias" } else { "imported" };
                    let mut row = |to: u32, defline: Option<u32>, strategy: &'static str, sure: bool| {
                        out.push(Row { from: path.into(), line: c.line, to: self.path(to).into(), name: c.name.clone(), kind: "call", defline, strategy, grade: if sure { "EXTRACTED" } else { "INFERRED" } });
                    };
                    match answer {
                        ml::Answer::Nothing => continue,
                        ml::Answer::Def(to, line, sure) => {
                            row(to, Some(line), how, sure);
                            continue;
                        }
                        ml::Answer::In(t) => {
                            // 그 파일의 다른 모듈에 있는 같은 이름 — 담는 모듈 이름이 맞는 것 먼저
                            let owner = c.recv.as_deref().and_then(|r| r.rsplit('.').next()).unwrap_or("");
                            let same: Vec<DefRef> = self.defs_in_file(fam, &spec.key(&c.name), t).filter(|d| self.def(*d).kind().callable()).collect();
                            match same.iter().find(|d| self.def(**d).container().rsplit('.').next() == Some(owner)).or(same.first()) {
                                Some(d) => row(t, Some(self.def_line(*d)), how, false),
                                None => row(t, None, "alias-file", false),
                            }
                            continue;
                        }
                        ml::Answer::Unknown => {}
                    }
                }
                // look = 가져온 이름표에서 찾는 열쇠(쓴 이름), key = 정의를 찾는 열쇠 — alias_types 면 `new Entry()` 의 Entry 를 진짜 이름으로
                let look = spec.key(&c.name);
                // es_exports · hide_scopes: 가져온 이름을 이 함수의 매개변수 · 지역 이름이 가렸다 — 부른 것은 그 값이다
                if (spec.conf.es_exports || !spec.conf.hide_scopes.is_empty()) && c.recv.is_none() && c.local {
                    continue;
                }
                // es: 가져온 이름(`import { a as b }` 의 b, `import * as z` 의 `z.b`)을 내보낸 차례대로 따라가 닿은 것
                let es: Option<(u32, String, Es)> = if !spec.conf.es_exports || c.called || c.member || c.local {
                    None
                } else {
                    let segs: Vec<&str> = c.recv.as_deref().unwrap_or(&c.name).split('.').collect();
                    let bound = es_items.entry(segs[0].to_string()).or_insert_with_key(|k| {
                        if split.contains(k) || local.contains(k) {
                            return None;
                        }
                        let (imp, it, r) = match item_of.get(k) {
                            Some((imp, it, r)) => (*imp, it.as_str(), *r),
                            None => {
                                let imp = part.imports.iter().find(|i| !i.export && i.alias.as_ref() == Some(k))?;
                                (imp, imp.alias.as_deref()?, *aliases.get(k)?)
                            }
                        };
                        let (false, false, &[t]) = (r.external, r.scope, &r.targets[..]) else { return None };
                        let real = imp.asked(it);
                        Some((t, real.to_string(), self.es_asked(spec, fam, t, real, k, &mut EsSeen::new()))).filter(|e| e.2 != Es::Cut)
                    });
                    match (&*bound, &c.recv) {
                        (b, None) => b.clone(),
                        (Some((t, _, Es::Space(s))), Some(r)) => es_spaces.entry((r.clone(), look.clone())).or_insert_with(|| self.es_space(spec, fam, *s, &segs[1..]).map(|s| (*t, look.clone(), self.es_asked(spec, fam, s, &look, &look, &mut EsSeen::new()))).filter(|e| e.2 != Es::Cut)).clone(),
                        _ => None,
                    }
                };
                let key = match (c.new, type_alias.get(&look), &es) {
                    (_, _, Some((_, _, Es::Def(d)))) => spec.key(self.def(*d).name()),
                    // 못 찾은 `a as C` 를 저쪽 파일의 C 로 찾지 않는다 — 우연히 같은 이름이다
                    (_, _, Some((_, real, Es::None))) if *real != look && real != ES_DEFAULT => real.clone(),
                    (true, Some(Some(real)), _) => spec.key(real),
                    _ => look.clone(),
                };
                let wanted = |d: &DefRef| {
                    let k = self.def(*d).kind();
                    if spec.conf.twin_apart && self.def(*d).twin() != c.twin {
                        return false;
                    }
                    // `F(…) 은 매크로 F, F(…) 은 함수 F 다
                    let other = by_shape && (k == Kind::Macro) != c.twin;
                    if other || (marked && d.file != fi && !included.contains(&d.file) && self.def(*d).bases_full().iter().any(|b| b == PRIVATE)) {
                        false
                    } else if c.new {
                        k.holds() || k == Kind::Function
                    } else {
                        k.callable()
                    }
                };
                let mut push = |d: Option<DefRef>, to: u32, strategy: &'static str| {
                    // 같은 파일 메서드(class_first) — 선은 아니지만 부름 결과 길의 첫 고리로 적어 둔다
                    if strategy == "return-type-own" {
                        if let (true, Some(d)) = (typed_calls, d) {
                            seen[ci].push((d, true, strategy));
                        }
                        return;
                    }
                    if to == fi {
                        return;
                    }
                    let mut unfit = false;
                    let (to, def) = match d {
                        Some(d) => {
                            // 어느 길로 골랐든 파일 · 담는 곳까지만 가린 것이다 — 그 안의 겹이름은 여기서 인자 수로 고른다.
                            // 몸을 찾기 전에 본다 — 기본값은 선언에만 적는 언어(Pascal)가 있어 몸의 수로는 안 맞아 보인다
                            let (fit, none) = self.by_arity(spec, fam, &key, d, c, &wanted);
                            if fit != d {
                                moved.insert(ci);
                            }
                            unfit = none;
                            let d = self.body_of(spec, fam, &key, fit, c.arity);
                            if d.file == fi {
                                return;
                            }
                            (d.file, Some(d))
                        }
                        None => (to, None),
                    };
                    // new_scoped: 같은 꾸러미 · 열어 둔 이름공간의 클래스를 만드는 부름은 같은 이름의 안쪽 타입이 저장소에 없을 때만 방식 이름을 가른다
                    // new_scoped_unique: 부름과 짝 표시(@twin)가 같은 타입이 저장소에 하나뿐일 때만 · new_scoped_closed: 밖 꾸러미를 통째로 연 파일은 제외
                    let narrow = |d: DefRef| {
                        (!spec.conf.new_scoped_unique || (self.def(d).twin() == c.twin && self.defs(fam, &key).filter(|&o| self.def(o).kind().holds() && self.def(o).twin() == c.twin).count() == 1)) && !(spec.conf.new_scoped_closed && open_ext)
                    };
                    let strategy = match (strategy, def) {
                        ("same-package" | "imported-scope", Some(d)) if spec.conf.new_scoped && c.new && matches!(self.def(d).kind(), Kind::Class | Kind::Interface) && self.def(d).top() && !self.defs(fam, &key).any(|o| self.def(o).kind().holds() && !self.def(o).top()) && narrow(d) => {
                            if strategy == "same-package" { "new-same-package" } else { "new-imported-scope" }
                        }
                        _ => strategy,
                    };
                    let mut grade = spec.grade(strategy);
                    if grade == "EXTRACTED" && matches!(strategy, "alias" | "item" | "imported" | "reexport" | "imported-scope") && weak(to) {
                        grade = "INFERRED";
                    }
                    // include_order: 곧바로 펼치는 변수 쓰기가 그 변수를 정의한 파일을 넣는 include 줄보다 앞에 있다 — make 가 그 줄을 읽을 때
                    // 그 정의는 아직 없다. 규칙 이름(함수)은 읽은 뒤에 이으므로 차례를 보지 않는다
                    if grade == "EXTRACTED" && strategy == "imported" && c.eager && def.is_some_and(|d| self.def(d).kind() == Kind::Macro) && included_at.get(&to).is_some_and(|&l| l > c.line) {
                        grade = "INFERRED";
                    }
                    // module_scopes: 표로 못 푼 부름이다
                    if grade == "EXTRACTED" && scopes.is_some() {
                        grade = "INFERRED";
                    }
                    // arity_unsure: 이름은 같아도 인자 수가 확실히 안 맞는 정의는 다른 것이다 — 줄은 내되 확정하지 않는다
                    if grade == "EXTRACTED" && spec.conf.arity_unsure && def.is_some_and(|d| arity_fit(self.def(d).arity(), c.arity) == 2) {
                        grade = "INFERRED";
                    }
                    // 겹이름이 여럿인데 어느 것도 이 인자 수를 받지 않는다 — 다른 곳의 것이다
                    if grade == "EXTRACTED" && unfit {
                        grade = "INFERRED";
                    }
                    if grade == "EXTRACTED" && spec.conf.cond_twins && def.is_some_and(|d| self.def(d).bases_full().iter().any(|b| b == members::COND_TWIN)) {
                        grade = "INFERRED";
                    }
                    // @unsure: 부르는 자리가 아닐 수 있는 자리(Macaulay2 `f X := …` 메서드 더하기)의 부름 꼴 — 줄은 내되 확정하지 않는다
                    if grade == "EXTRACTED" && (c.unsure || doubt.get()) {
                        grade = "INFERRED";
                    }
                    if let (true, Some((decl, body)), Some(d)) = (grade == "EXTRACTED", &spec.conf.decl_unsure, def) {
                        if self.only_declared(spec, (decl.as_str(), body.as_str()), fam, &key, d) {
                            grade = "INFERRED";
                        }
                    }
                    // typed_overload: 타입으로만 갈리는 겹이름이면 정의 줄을 비워 파일까지만 가리킨다(overload-file). 등급은 원래 방식의 것
                    let blurred = spec.conf.typed_overload && def.is_some_and(|d| self.has_rival(spec, fam, &key, d, c.new, c.arity));
                    let strategy = if blurred { "overload-file" } else { strategy };
                    let defline = def.filter(|_| !blurred).map(|d| self.def_line(d));
                    if let (true, Some(d)) = (typed_calls, def) {
                        seen[ci].push((d, grade == "EXTRACTED", strategy));
                    }
                    out.push(Row { from: path.into(), line: c.line, to: self.path(to).into(), name: c.name.replace(crate::extract::DOT, "."), kind: "call", defline, strategy, grade });
                };
                // arity_walk: 타입 · 부모로 걸을 때 인자 수가 확실히 안 맞는 겹이름은 후보가 아니다(그 대에 없으면 위 대로)
                let fits = |d: &DefRef| !spec.conf.arity_walk || arity_fit(self.def(*d).arity(), c.arity) != 2;
                // 담는 곳 끝 이름이 이 가운데 하나인 같은 이름 정의 가운데 인자 수가 안 맞아 뺀 것이 있는가
                let unfit_in = |holders: &BTreeSet<String>| self.defs_by_owners(fam, &key, holders).any(|d| d.file != fi && wanted(&d) && !fits(&d));
                // overload: 같은 파일 안 같은 이름 정의 가운데 고르는 차례 — 인자 수가 맞는 것 → 부를 수 있는 종류 → 클래스 밖
                // decl = overload_decl 을 쓰는가(메서드만 남기는 methods() 는 쓰지 않는다)
                let rank = |d: &DefRef, decl: bool| -> (u8, u8, bool) {
                    let def = self.def(*d);
                    let k = def.kind();
                    let fit = arity_fit(def.arity(), c.arity);
                    let kind = if c.new {
                        if k.holds() {
                            0
                        } else if k == Kind::Function {
                            1
                        } else {
                            2
                        }
                    } else {
                        match k {
                            Kind::Function | Kind::Method | Kind::Macro | Kind::Element => 0,
                            // overload_decl: 인자 수가 맞는 선언은 몸과 같은 차례 — 앞 줄(공개 선언)이 먼저. 안 맞으면 예전대로
                            Kind::Proto if decl && fit == 0 => 0,
                            Kind::Proto => 1,
                            _ => 2,
                        }
                    };
                    (fit, kind, !def.top())
                };
                // 파일 하나의 같은 이름 정의들 가운데 하나 — overload 면 rank 차례, 아니면 들어온 차례(파일 안 정의 차례) 첫 것
                let first_of = |group: &[DefRef], decl: bool| -> DefRef {
                    if overload {
                        group.iter().copied().min_by_key(|d| rank(d, decl)).unwrap_or(group[0])
                    } else {
                        group[0]
                    }
                };
                let decl = spec.conf.overload_decl;
                // 파일마다 하나(class_first 가 낸 후보) — ENOUGH 파일까지
                let one_per_file = |mut v: Vec<DefRef>| -> Vec<DefRef> {
                    v.sort_by_key(|d| (d.file, d.part, d.def));
                    v.chunk_by(|a, b| a.file == b.file).take(ENOUGH).map(|g| first_of(g, decl)).collect()
                };
                // 파일들 가운데 이 이름의 정의(파일마다 하나, 클래스 밖 정의를 먼저). top = 클래스 밖 정의만
                let pick_by = |only: Only, top: bool, decl: bool, limit: usize| -> Vec<DefRef> {
                    let keep = |d: DefRef| d.file != fi && wanted(&d) && (!top || self.def(d).top());
                    let choose = |group: &[DefRef]| if overload { first_of(group, decl) } else { group.iter().copied().min_by_key(|d| !self.def(*d).top()).unwrap_or(group[0]) };
                    per_file(self.defs(fam, &key), only, keep, choose, limit)
                };
                let pick = |only: Only| pick_by(only, false, decl, ENOUGH);
                // 받는 쪽 없는 부름이 가져온 · 같은 꾸러미 파일에서 찾는 것 — 클래스 안 메서드는 닿지 않는다
                let pick_top = |only: Only| pick_by(only, true, decl, ENOUGH);
                let emit = |cands: Vec<DefRef>, strategy: &'static str, push: &mut dyn FnMut(Option<DefRef>, u32, &'static str)| -> bool {
                    match cands.len() {
                        0 => false,
                        1 => {
                            push(Some(cands[0]), cands[0].file, strategy);
                            true
                        }
                        2..=3 => {
                            for d in cands {
                                push(Some(d), d.file, "ambiguous");
                            }
                            true
                        }
                        _ => true, // 너무 많다 — 줄을 내지 않고 멈춘다
                    }
                };
                // 가져온 이름은 그것이 닿은 곳에서 끝난다 — 이 파일이나 가져온 파일에 같은 이름의 다른 정의가 있어도 그것이 아니다
                if let Some((t, _, found)) = es.filter(|e| e.2 != Es::None) {
                    let (near, file) = if c.recv.is_none() { ("item", "item-file") } else { ("alias", "alias-file") };
                    match found {
                        Es::Def(d) if wanted(&d) => push(Some(d), d.file, if d.file == t { near } else { "reexport" }),
                        Es::Def(DefRef { file: f, .. }) | Es::Space(f) | Es::Value(f) => push(None, f, file),
                        Es::Part(f) => push(None, f, "component"),
                        Es::Many(v) => {
                            // 부를 수 있는 것이 하나뿐이면 가려진 것이다 — 나머지는 같은 이름의 타입이라 실행 때는 없다
                            emit(v.into_iter().filter(|d| wanted(d)).collect(), "reexport", &mut push);
                        }
                        Es::None | Es::Cut => {}
                    }
                    continue;
                }
                // chain = parents 가 한 클래스의 조상들이다 — 덮어써진 것을 뺀다. 여러 클래스의 조상을 모은 것이면 가리지 못한다
                let in_parents = |parents: &BTreeSet<String>, chain: bool| -> Vec<DefRef> {
                    let found: Vec<DefRef> = self.defs_by_owners(fam, &key, parents).filter(|d| wanted(d) && fits(d)).collect();
                    let found = if chain { self.most_derived(spec, fam, found) } else { found };
                    one_per_file(found.into_iter().filter(|d| d.file != fi).collect())
                };
                // 부모 이름들에서 위로 한 대씩 — 가까운 대에서 찾으면 멈춘다(덮어쓴 메서드는 가까운 것이 불린다)
                let nearest = |start: Vec<String>| -> Vec<DefRef> {
                    let mut level: Vec<String> = start;
                    let mut seen_t: BTreeSet<String> = level.iter().cloned().collect();
                    for _ in 0..3 {
                        // 이 파일 안 부모의 것도 센다(찾으면 멈춤 — 같은 파일 줄은 push 가 내지 않는다)
                        let cands = per_file(self.defs_by_owners(fam, &key, &level), Only::All, |d| wanted(&d) && fits(&d), |g| g[0], ENOUGH);
                        if !cands.is_empty() {
                            return cands;
                        }
                        let mut next = Vec::new();
                        for ty in &level {
                            for d in self.defs(fam, ty) {
                                let def = self.def(d);
                                if def.kind().holds() {
                                    next.extend(def.bases().iter().map(|b| spec.key(b)).filter(|b| seen_t.insert(b.clone())));
                                }
                            }
                        }
                        if next.is_empty() {
                            break;
                        }
                        level = next;
                    }
                    Vec::new()
                };
                // 받는 쪽이 값인 부름의 과녁 — 이 이름의 메서드(파일마다 하나, 이 파일 것은 빼고). class_methods 면 이름공간 안 자유 함수(top)는 뺀다.
                // 앞은 처음 ENOUGH 파일까지(emit 은 그 너머를 가리지 않는다). 뒤는 narrow 일 때 그 가운데 보이는 파일 것 — 하나뿐인지만 보니 둘까지
                let methods = |narrow: bool| -> (Vec<DefRef>, Vec<DefRef>) {
                    if overload {
                        // 파일마다 고르기가 부름(인자 수 · new)에 달려 담아 두지 않고 훑는다
                        let all: Vec<DefRef> = if spec.conf.class_methods {
                            let mut seen = BTreeSet::new();
                            self.defs(fam, &key).filter(|d| d.file != fi && wanted(d) && self.def(*d).kind() == Kind::Method && !self.def(*d).top() && seen.insert(d.file)).collect()
                        } else {
                            // 파일마다 하나 고른 뒤 메서드만 — overload_decl 을 쓰면 앞 줄 선언이 뽑혀 그 파일의 메서드가 빠지므로 여기서는 쓰지 않는다
                            // 원소(Element)는 고르기 전에 뺀다 — 같은 파일의 진짜 메서드를 밀어내지 않게
                            let keep = |d: DefRef| d.file != fi && wanted(&d) && self.def(d).kind() != Kind::Element;
                            per_file(self.defs(fam, &key), Only::All, keep, |g| first_of(g, false), usize::MAX).into_iter().filter(|d| self.def(*d).kind() == Kind::Method).collect()
                        };
                        let shown = if narrow { all.iter().copied().filter(|d| visible.contains(&d.file)).take(2).collect() } else { Vec::new() };
                        (all.into_iter().take(ENOUGH).collect(), shown)
                    } else if c.new {
                        (Vec::new(), Vec::new())
                    } else {
                        let list = || self.methods(fam, &key, spec.conf.class_methods);
                        let first: Vec<DefRef> = list().filter(|d| d.file != fi).take(ENOUGH).collect();
                        let shown = if !narrow || first.len() < 2 {
                            Vec::new()
                        } else if visible.len() * SPARSE < list().len() {
                            visible.iter().filter(|&&f| f != fi).flat_map(|&f| list().in_file(f)).take(2).collect()
                        } else {
                            list().filter(|d| d.file != fi && visible.contains(&d.file)).take(2).collect()
                        };
                        (first, shown)
                    }
                };
                // 이름만 보는 짐작은 못 보는 super-source 파일까지 있던 때보다 줄을 더 내지 않는다.
                // 가져온 것이 스텁이면(저장소 밖 타입을 import 한 것) 「가져온 정의가 하나뿐」으로 치지 않는다
                let stub_imported = || {
                    self.with_hidden(|| {
                        let stubs: BTreeSet<u32> = part.imports.iter().flat_map(|imp| self.resolve_import(path, spec, imp).targets).filter(|&f| self.is_hidden(f)).collect();
                        !stubs.is_empty() && self.defs(fam, &key).any(|d| stubs.contains(&d.file) && wanted(&d) && self.def(d).kind() == Kind::Method)
                    })
                    .unwrap_or(false)
                };
                // 스텁까지 세어 네 곳 이상이던 이름은 흔한 이름이다
                let by_name = |push: &mut dyn FnMut(Option<DefRef>, u32, &'static str), cands: Vec<DefRef>| {
                    if !self.with_hidden(|| methods(false).0.len()).is_some_and(|n| n >= ENOUGH) {
                        emit(cands, "unique-method", push);
                    }
                };
                // member_path: 파일들에서 모듈 자리가 want 로 끝나는 정의(파일마다 하나 — overload 면 rank 차례, 아니면 파일 안 첫 것)
                let in_layout = |files: &BTreeSet<u32>, want: &[String]| -> Vec<DefRef> {
                    let keep = |d: DefRef| d.file != fi && wanted(&d) && ends_in(self.def(d).layout(), want, &|n| spec.key(n));
                    per_file(self.defs(fam, &key), Only::Set(files), keep, |g| first_of(g, decl), ENOUGH)
                };
                // 파일들에서 담는 곳이 조각들 owners 그대로인 정의(`p.Kit.mend` 의 [Kit] — 다른 클래스의 mend 가 아니다). 비었으면 없음
                let in_owner = |files: &BTreeSet<u32>, owners: &[String]| -> Vec<DefRef> {
                    let Some(last) = owners.last() else { return Vec::new() };
                    let keep = |d: DefRef| d.file != fi && wanted(&d) && self.def(d).container().split('.').map(|x| spec.key(x)).eq(owners.iter().cloned());
                    per_file(self.defs_by_owner(fam, &key, last), Only::Set(files), keep, |g| first_of(g, decl), ENOUGH)
                };
                // 가져온 이름 head 가 타입이다(module.by_def — Java · Kotlin · C# `import a.b.Foo` 의 `Foo.X.f()`): 뒤 조각은 모듈 너머의 값이
                // 아니라 그 타입의 상수 · 정적 멤버 · 안쪽 타입일 수 있다. 다만 타입 파일이 X 를 변수로 적었는데 head 타입인 것이 하나도 없으면
                // (`Foo.LOG.f()` 의 LOG 는 Logger) f 는 그 타입 것이 아니다. 뒤 조각 뒤의 부름 결과(`Foo.x().f()`)는 돌려주는 타입을
                // 읽지 않으니 여기에 들지 않는다 — 타입에 같은 이름의 정적 메서드가 있어도 그것이라 할 수 없다
                let held = |d: &DefRef| matches!(self.def(*d).kind(), Kind::Class | Kind::Interface | Kind::Type);
                let type_head = |head: &str, beyond: &[String], files: &BTreeSet<u32>| -> bool {
                    if !spec.conf.module.by_def || (c.called && !beyond.is_empty()) || !within(self.defs(fam, head), files).iter().any(held) {
                        return false;
                    }
                    let Some(x) = beyond.first() else { return true };
                    let declared: Vec<bool> = files
                        .iter()
                        .flat_map(|&t| self.vars_of(t))
                        .filter(|(lang, _)| self.specs[*lang].family() == spec.family())
                        .flat_map(|(_, vs)| vs)
                        .filter(|(n, _)| spec.key(n) == *x)
                        .map(|(_, ty)| spec.key(ty.rsplit('.').next().unwrap_or(ty)) == head)
                        .collect();
                    declared.is_empty() || declared.contains(&true)
                };
                // 타입 head 의 과녁: 받는 쪽이 head 에서 이어서 이름 댄 가장 안쪽 타입(head · head.X · head.X.Y …) 바로 안의 정의만.
                // 그 바깥 타입의 같은 이름은 아니다(`SnapType.STILL.equals` · `Snap.SnapType.STILL.equals` 는 Snap 의 equals 가 아니다)
                let in_head = |files: &BTreeSet<u32>, head: &str, beyond: &[String]| -> Vec<DefRef> {
                    // d 를 담은 곳에서 head 뒤의 조각
                    let after = |d: DefRef| -> Option<Vec<String>> {
                        let owners: Vec<String> = self.def(d).container().split('.').map(|x| spec.key(x)).collect();
                        owners.iter().rposition(|x| x == head).map(|i| owners[i + 1..].to_vec())
                    };
                    let nested = |n: usize| within(self.defs(fam, &beyond[n]), files).iter().any(|d| held(d) && after(*d).is_some_and(|a| a == beyond[..n]));
                    let depth = (0..beyond.len()).take_while(|&n| nested(n)).count();
                    let keep = |d: DefRef| d.file != fi && wanted(&d) && after(d).is_some_and(|a| a == beyond[..depth]);
                    per_file(self.defs(fam, &key), Only::Set(files), keep, |g| first_of(g, decl), ENOUGH)
                };
                // typed_items: 가져온 이름 head 가 받는 파일들의 타입(Class · Interface · Type)이면 f 는 그 타입 안의 것이다 —
                // 파일의 아무 f 나 고르면 같은 파일 다른 타입의 f 가 된다(`Range::new` 가 같은 파일 `Encoding::new` 로 가던 것).
                // 타입 별칭(`type Range = Match`)은 안에 메서드가 없어 후보가 비고, 짐작(alias-file)으로만 간다.
                // 그 파일들이 head 를 정의하지 않았는데 큰 글자로 시작하면(`pub use` 로 다시 내보낸 타입) 타입이다 — 그 파일의 아무 f 나 고르지 않고 비운다.
                // 작은 글자로 시작하는 이름(모듈 · 함수)은 그대로.
                // 모듈 별칭 뒤에 타입이 오는 꼴(`links::LaneMeta::new()` 의 받는 쪽 `links.LaneMeta`)은 마지막 조각이 그 타입이다
                let owned = |cands: Vec<DefRef>, files: &BTreeSet<u32>, head: &str| -> Vec<DefRef> {
                    let head = head.rsplit('.').next().unwrap_or(head);
                    let hk = spec.key(head);
                    if !spec.conf.typed_items {
                        cands
                    } else if within(self.defs(fam, &hk), files).iter().any(held) {
                        // 담는 곳의 마지막 조각이 그 타입이면 된다 — 그 타입이 파일 안 `mod` 안에 있으면 담는 곳이 `container.Ctx` 처럼 길다
                        let keep = |d: DefRef| d.file != fi && wanted(&d) && self.def(d).container().rsplit('.').next().is_some_and(|x| spec.key(x) == hk);
                        per_file(self.defs_by_owner(fam, &key, &hk), Only::Set(files), keep, |g| first_of(g, decl), ENOUGH)
                    } else if head.starts_with(|c: char| c.is_ascii_uppercase()) {
                        Vec::new()
                    } else {
                        cands
                    }
                };
                // self.x.f() · this.x.f() — x 는 필드 · 속성이다(가져온 이름 · 클래스 이름이 아니다)
                let mut member = c.member;
                let recv = c.recv.as_deref().map(|r| {
                    let mut segs: Vec<&str> = r.split('.').collect();
                    let n = segs.len();
                    while segs.first().is_some_and(|s| self_names.contains(&spec.key(s))) {
                        segs.remove(0);
                    }
                    member |= segs.len() < n && !segs.is_empty();
                    segs.join(".")
                });
                // shape: 이 이름의 메서드를 만들어 내는 매크로가 있다 — 가까운 클래스가 그 매크로를 썼으면 그쪽 것이 불린다
                let macro_made = || self.defs(fam, &key).any(|d| self.def(d).container().starts_with('`'));
                // shape: 받는 쪽 값의 타입을 글에서 읽었으면 그 클래스에서 한 대씩 올라간다. 모르는 타입이면 아래 길로
                if let (true, Some(value), false) = (by_shape, c.made.as_deref(), c.typed) {
                    let near = |f: u32| imported.contains(&f);
                    match self.value_class(spec, fam, c.owner.as_deref(), value, fi, &near) {
                        // 배열 · 글의 메서드(size · push_back)는 언어의 것이다
                        Some(ty) if ty.is_empty() => continue,
                        Some(ty) => match self.climb(spec, fam, &ty, false, &key, fi, &|d| wanted(d), &near) {
                            climb::Climb::Found(found, sure) => {
                                emit(found, if sure && !macro_made() { "typed-var-strict" } else { "typed-var" }, &mut push);
                                continue;
                            }
                            climb::Climb::Here | climb::Climb::Closed => continue,
                            climb::Climb::Open => {}
                        },
                        None if !value.contains(['.', '^']) && emit(self.overrides(spec, fam, value, &key, fi, &|d| wanted(d)), "unique-method", &mut push) => continue,
                        None => {}
                    }
                    by_name(&mut push, methods(false).0);
                    continue;
                }
                match recv.as_deref() {
                    Some(r) if !r.is_empty() => {
                        // single_scope(Ruby): `x = Foo.new; x.bar` · `Foo.new.bar` — 만든 타입의 인스턴스 메서드 한 곳으로 가려질 때만(그 밖은 아래 예전 길로)
                        if let (true, Some(made), false, false, false) = (spec.conf.single_scope, c.made.as_deref(), c.new, c.typed, member) {
                            let direct = r == "?" || r.contains('.');
                            let (made, ivar) = made.strip_prefix('@').map_or((made, false), |m| (m, true));
                            if let Some(found) = self.new_assign_ruby(spec, fam, &c.name, made, &|d: &DefRef| wanted(d)) {
                                if emit(found, if ivar { "new-ivar" } else if direct { "new-direct" } else { "new-var" }, &mut push) {
                                    continue;
                                }
                            }
                            // 언어에 든 클래스(Conf.builtin_types — StringIO · Set)의 값이면 저장소 안 과녁이 없다. 저장소가 그 클래스를 다시 열었거나 모든 객체에 붙인 메서드(class Object)면 예전 길로
                            let ty = made.rsplit('|').next().unwrap_or(made);
                            if spec.conf.builtin_types.iter().any(|b| b == ty)
                                && !self.defs(fam, &spec.key(ty.rsplit('.').next().unwrap_or(ty))).any(|d| self.def(d).kind().holds())
                                && !["Object", "Kernel", "BasicObject", "Enumerable", "Comparable"].iter().any(|o| self.defs_by_owner(fam, &key, &spec.key(o)).next().is_some())
                            {
                                continue;
                            }
                        }
                        if r == "?" {
                            // 식 받는 쪽 — 값이면 이름 하나뿐인 메서드로. 타입 자리(@recv.type, `[List[string]]::M`)면 모르는 타입이라 멈춘다
                            if !c.typed {
                                by_name(&mut push, methods(false).0);
                            }
                            continue;
                        }
                        let first = r.split('.').next().unwrap_or(r);
                        let last = r.rsplit('.').next().unwrap_or(r);
                        let as_value = spec.conf.value_recv && c.value;
                        // member_values: 큰 글자 조각 바로 뒤 작은 글자 조각(앞 조각 안에 정의된 object 가 아닌 것)은 값이다 —
                        // `X.v.f` 의 f 는 v 의 타입 것이라 X 파일에서 이름으로 찾은 것은 짐작(value-member, INFERRED)
                        let via_value = spec.conf.member_values
                            && r.split('.').collect::<Vec<_>>().windows(2).any(|w| {
                                w[0].chars().next().is_some_and(char::is_uppercase)
                                    && w[1].chars().next().is_some_and(char::is_lowercase)
                                    && !self.defs_by_owner(fam, &spec.key(w[1]), &spec.key(w[0])).any(|d| self.def(d).kind().holds())
                            });
                        // qual_chain: 받는 쪽이 값을 거치면(여러 조각 `a.B` · self 를 뗀 필드 · 부름 결과 `f()`) 아는 이름 길로 찾은 곳은
                        // 꼬리 이름이 그 타입 이름과 같다는 것뿐이라 짐작(qualified-chain, INFERRED)
                        let chain = spec.conf.qual_chain && (r.contains('.') || member || c.called);
                        // qual_var: 받는 쪽 이름이 이 함수 안(또는 이 파일 맨 위)의 값 이름이면 변수다 — 그 이름과 같은 타입은 짐작(qualified-var, INFERRED)
                        let var_recv = spec.conf.qual_var && c.local;
                        let (alias_s, qual_s) = if via_value {
                            ("value-member", "value-member")
                        } else if chain {
                            ("alias", "qualified-chain")
                        } else if var_recv {
                            ("alias", "qualified-var")
                        } else {
                            ("alias", "qualified")
                        };
                        // 별칭 · 고른 이름은 받는 쪽의 그 조각까지만 가리킨다. 값 식이 그 너머를 거치면(뒤 조각 `p.Default.f()` · 부름 결과
                        // `p.New().f()`) f 는 거쳐 간 값의 타입 것이지 모듈의 같은 이름이 아니다 — 담는 곳이 뒤 조각 그대로인 정의
                        // (`p.Kit.mend` · `p.Kit().build` · Go 메서드 식 `p.T.M(x)`)만 확정하고 나머지는 qualified-chain(INFERRED).
                        // member_path(Agda)는 in_layout 이 뒤 조각의 자리까지 맞춰 보고, value-member 는 이미 짐작이라 둔다
                        let hops = c.value && !via_value && !spec.conf.member_path;
                        // new_vars: 변수에 넣은 것이 모두 `Foo::Bar->new` 다 — 이름 전체가 같은 꾸러미와 그 부모에서 찾는다
                        if let (true, true, Some(class)) = (spec.conf.new_vars, c.typed_only, c.made.as_deref()) {
                            if let Ok(Some(d)) = self.made_method(spec, fam, class, &key, 8) {
                                push(Some(d), d.file, "typed-var-strict");
                                continue;
                            }
                        }
                        // es_exports: 가져온 이름을 매개변수 · 지역 이름이 가렸다
                        let hidden_name = spec.conf.es_exports && c.local;
                        // 1) 가져온 이름(별칭) — 값 · 필드 받는 쪽(self.store.f())은 가져온 이름이 아니다
                        if let (false, Some(a)) = (as_value || member || hidden_name, aliases.get(&spec.key(r)).or_else(|| aliases.get(&spec.key(first)))) {
                            if a.external {
                                continue;
                            }
                            let ts: BTreeSet<u32> = a.targets.iter().copied().collect();
                            // member_path: 별칭이 받는 쪽 첫 조각뿐이면(`Base.◇.f` 의 Base) 나머지 조각은 그 파일 안 모듈이다
                            let want: Vec<String> = if spec.conf.member_path && !aliases.contains_key(&spec.key(r)) { r.split('.').skip(1).map(|x| spec.key(x)).collect() } else { Vec::new() };
                            let cands = if want.is_empty() { pick(Only::Set(&ts)) } else { in_layout(&ts, &want) };
                            let cands = if want.is_empty() { owned(cands, &ts, alias_tail.get(&spec.key(r)).map_or(r, String::as_str)) } else { cands };
                            let mut alias_s = alias_s;
                            // 받는 쪽 전체가 별칭이 아니면 첫 조각만 맞은 것. qual_chain(Go)은 꾸러미를 한 이름으로만 쓰니 점이 있으면 늘 값이다
                            let whole = aliases.contains_key(&spec.key(r));
                            if hops && (c.called || !whole || (spec.conf.qual_chain && r.contains('.'))) {
                                let segs: Vec<String> = r.split('.').map(|x| spec.key(x)).collect();
                                // 별칭이 가리키는 이름과 그 너머의 조각
                                let (head, beyond) = if whole { (&segs[segs.len() - 1], &segs[..0]) } else { (&segs[0], &segs[1..]) };
                                let exact = if type_head(head, beyond, &ts) { in_head(&ts, head, beyond) } else { in_owner(&ts, beyond) };
                                if emit(exact, alias_s, &mut push) {
                                    continue;
                                }
                                alias_s = "qualified-chain";
                            }
                            if emit(cands, alias_s, &mut push) {
                                continue;
                            }
                            // parent_recv: 그 파일 클래스들의 부모에서
                            if spec.conf.parent_recv {
                                let bases: Vec<String> = ts.iter().flat_map(|&t| self.other(t).parts().filter(|p| self.specs[p.lang()].family() == spec.family())).flat_map(|p| p.defs().filter(|d| d.kind().holds()).flat_map(|d| d.bases().iter().map(|b| spec.key(b)))).collect();
                                if !bases.is_empty() && emit(nearest(bases), "alias-parent", &mut push) {
                                    continue;
                                }
                            }
                            if a.targets.len() == 1 {
                                match self.forwarded(spec, fam, &key, a.targets[0]).filter(|d| whole && !c.called && wanted(d)) {
                                    Some(d) => push(Some(d), d.file, "forward"),
                                    None => push(None, a.targets[0], "alias-file"),
                                }
                            }
                            continue;
                        }
                        // 1b) 고른 이름이 하위 모듈(`from pkg import mod; mod.f()` · 바꿔 묶은 `from pkg import mod as m; m.f()` 는 진짜 이름 mod 로)
                        if let (false, Some((imp, it, ir))) = (as_value || member || hidden_name, item_of.get(&spec.key(first))) {
                            // 갈래마다 다른 곳에 묶인 이름은 진짜 이름도 item_target 도 보지 않는다 — item_of 에는 마지막 갈래만 남는다
                            // (psutil `_psplatform` 이 AIX 용 _psaix 로 가던 것)
                            let known = !split.contains(&spec.key(first));
                            // 바꿔 묶은 이름 뒤에 조각이 더 있으면(`m.Class.f()` · `m.obj.f()`) f 는 모듈이 아니라 그 안 것의 것이다
                            let deeper = known && r != first && imp.real_name(it) != it.as_str();
                            let it = if known { imp.real_name(it) } else { it.as_str() };
                            if let Some(m) = &imp.module {
                                let sep = spec.conf.module.seps.first().map_or(".", String::as_str);
                                let joined = if m.ends_with(sep) || m.chars().all(|c| c == '.') { format!("{m}{it}") } else { format!("{m}{sep}{it}") };
                                // joined 는 첫 조각 열쇠가 정한다(item_of · split)
                                let sub = submodules.entry(spec.key(first)).or_insert_with(|| self.resolve_import(path, spec, &Import { line: imp.line, path: None, module: Some(joined), alias: None, items: Vec::new(), renamed: Vec::new(), export: false, tail: false, lazy: imp.lazy, arm: imp.arm, types: false }));
                                if !sub.external && !sub.scope {
                                    let mut ts: BTreeSet<u32> = sub.targets.iter().copied().collect();
                                    // item_target: 모듈 파일이 그 이름을 하위 모듈 아닌 것(정의 · 다른 모듈 · `*`)에 묶었으면 그곳에서 찾는다 —
                                    // Python 은 `from pkg import x` 에서 pkg 의 속성 x 를 하위 모듈 pkg/x.py 보다 먼저 본다
                                    if let (true, &[t]) = (known && spec.conf.module.item_target && !ir.external && !ir.scope, &ir.targets[..]) {
                                        if let Found::File(g) = self.item_found(spec, part.lang, t, it, memo) {
                                            if !ts.contains(&g) {
                                                ts = BTreeSet::from([g]);
                                            }
                                        }
                                    }
                                    if !deeper {
                                        // member_path: 고른 이름이 가져온 파일 안의 모듈 · record · data 면(`using (module Join)` 뒤 `Join.f`)
                                        // f 는 그 안 것, 하위 모듈 파일이면 뒤에 더 적은 조각만 그 안의 모듈이다
                                        let mut want: Vec<String> = Vec::new();
                                        let mut data = false;
                                        if spec.conf.member_path {
                                            let ik = spec.key(it);
                                            // ir 가 하위 모듈 가져오기(sub)와 같은 곳을 가리킬 때만 그 파일 안의 담는 정의를 본다
                                            let holders: Vec<DefRef> = if ir.targets == sub.targets { within(self.defs(fam, &ik), &ts).into_iter().filter(|d| self.def(*d).kind().holds()).collect() } else { Vec::new() };
                                            data = !holders.is_empty() && holders.iter().all(|d| self.def(*d).data());
                                            want.extend((!holders.is_empty()).then_some(ik));
                                            want.extend(r.split('.').skip(1).map(|x| spec.key(x)));
                                        }
                                        let mut cands = if want.is_empty() { pick(Only::Set(&ts)) } else { in_layout(&ts, &want) };
                                        if want.is_empty() && r == first {
                                            cands = owned(cands, &ts, it);
                                        }
                                        // data 모듈에는 생성자뿐이다 — 거기 없으면 `X` 는 같은 이름의 모듈 별칭이다
                                        // (`import M args as Tree⁺ using (Tree⁺)` — 인자가 낀 `as` 는 별칭으로 못 읽는다)
                                        if cands.is_empty() && data && want.len() == 1 {
                                            cands = pick(Only::Set(&ts));
                                        }
                                        let mut alias_s = alias_s;
                                        if hops && (c.called || r != first) {
                                            let beyond: Vec<String> = r.split('.').skip(1).map(|x| spec.key(x)).collect();
                                            let head = spec.key(it);
                                            let exact = if type_head(&head, &beyond, &ts) { in_head(&ts, &head, &beyond) } else { in_owner(&ts, &beyond) };
                                            if emit(exact, alias_s, &mut push) {
                                                continue;
                                            }
                                            alias_s = "qualified-chain";
                                        }
                                        if let (false, Some(&one)) = (emit(cands, alias_s, &mut push), ts.first().filter(|_| ts.len() == 1)) {
                                            push(None, one, "alias-file");
                                        }
                                        continue;
                                    }
                                    // `m.X.f()`: X 가 그 모듈의 클래스면 X 의 f(없으면 부모의 것), 그 모듈의 변수면 모듈에 하나뿐인 f.
                                    // 아니면 아래 2) · 3) 으로 — 모듈의 아무 f 나 고르면 같은 이름의 다른 클래스 것이 된다
                                    if let Some(x) = r.split_once('.').map(|x| x.1).filter(|x| !x.contains('.')) {
                                        let xk = spec.key(x);
                                        let classes: Vec<DefRef> = within(self.defs(fam, &xk), &ts).into_iter().filter(|d| d.file != fi && self.def(*d).kind().holds()).collect();
                                        if !classes.is_empty() {
                                            let own = per_file(self.defs_by_owner(fam, &key, &xk), Only::Set(&ts), |d| d.file != fi && wanted(&d), |g| first_of(g, decl), ENOUGH);
                                            if emit(own, alias_s, &mut push) {
                                                continue;
                                            }
                                            let bases: Vec<String> = classes.iter().flat_map(|d| self.def(*d).bases().iter().map(|b| spec.key(b))).collect();
                                            if !bases.is_empty() && emit(nearest(bases), "inherited", &mut push) {
                                                continue;
                                            }
                                        } else if ts.iter().any(|&t| self.other(t).parts().any(|p| p.rebinds().any(|(n, ..)| spec.key(n) == xk))) {
                                            let only: Vec<DefRef> = within(self.defs(fam, &key), &ts).into_iter().filter(|d| d.file != fi && wanted(d)).collect();
                                            // 모듈 변수 x 의 타입은 모른다 — 모듈에 f 가 하나뿐이어도 확정하지 않는다
                                            if only.len() == 1 && emit(only, if hops { "qualified-chain" } else { alias_s }, &mut push) {
                                                continue;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        // 제 표의 칸(@forward) — 이 파일이 `function M.f` 로 채운 칸이면 같은 파일 것이니 남의 파일로 잇지 않고, 다른 모듈의 칸을 넣은 것이면 그 정의로
                        if !as_value && !member && !c.called && own_tables.contains(r) {
                            if self.defs_in_file(fam, &key, fi).any(|d| self.def(d).container() == r) {
                                continue;
                            }
                            if let Some(d) = self.forwarded(spec, fam, &key, fi).filter(wanted) {
                                push(Some(d), d.file, "forward");
                                continue;
                            }
                        }
                        // 2a0) 만든 값 대입 — `x = Foo()` · `const x = new Foo()` 로 이름을 정한 자리가 모두 같은 타입을 만든 변수(extract 의 Call.made, Conf.new_assign).
                        // 적어 둔 타입이 있는 변수 · 가져온 이름 · 이 파일 정의 · 같은 이름 클래스가 있는 이름은 위 · 아래 길로 간다. 타입은 가져온 이름(`import Foo` · `m.Foo`)이
                        // 가리키는 파일의 맨 위 클래스 하나로만 풀고(이 파일 클래스 · 저장소 밖 · 같은 이름이 여럿이면 잇지 않는다), 메서드는 그 클래스에 직접 정의된 하나일 때만
                        // (물려받은 것 · 겹이름은 못 잇고 아래 길로). 가져오기가 확정이 아니거나 다시 내보내기를 거쳤으면 new-assign-loose
                        // 2a0b) 필드 타입 — `self.x.f()` · `this.x.f()` 의 x 가 이 클래스 안에서 한 타입으로만 적힌 필드(extract 의 Part.fields, Conf.field_types).
                        // 같은 길(가져온 이름이 가리키는 파일의 맨 위 클래스 하나 → 직접 정의된 메서드 하나)로 풀고 방식 이름만 field-type
                        let field_t: Option<&str> = match (spec.conf.field_types, member, c.owner.as_deref(), c.recv.as_deref()) {
                            (true, true, Some(o), Some(rc))
                                if !r.contains('.')
                                    && !vars.contains_key(&spec.key(r))
                                    // 필드 이름이 가져온 모듈 · 이름과 같으면(`self.socket` 의 `import socket`) 가져온 이름 길이 이미 확정으로 그린다 — 짐작으로 가로채 등급을 내리지 않는다
                                    && !aliases.contains_key(&spec.key(r))
                                    && !items.contains_key(&spec.key(r))
                                    && !item_of.contains_key(&spec.key(r))
                                    && rc.split('.').count() == 2 && rc.split('.').next().is_some_and(|h| ["self", "this", "cls"].contains(&h)) => fields.get(&(spec.key(o), spec.key(r))).copied(),
                            _ => None,
                        };
                        // 언어에 든 타입의 값 · 전역 값(Conf.builtin_types · builtin_values)이 받는 쪽이면 저장소 안 과녁이 없다
                        let inside = |t: &str| {
                            let k = spec.key(t.split('.').next().unwrap_or(t));
                            local.contains(&k) || aliases.contains_key(&k) || items.contains_key(&k) || item_of.contains_key(&k)
                        };
                        let known = if member { field_t } else { prove::built(spec, c) }.map(|t| t.trim_start_matches(['?', '*']));
                        if known.is_some_and(|t| (spec.conf.builtin_types.iter().any(|b| b == t) || spec.conf.builtin_values.iter().any(|b| b == t)) && !inside(t)) {
                            continue;
                        }
                        // 다시 내보내기를 거쳐 찾은 클래스(가져오기 자체는 확정)는 그 이름(…-reexport)을 lang.json grades 에 적은 언어만 따로 부른다 — 안 적은 언어는 예전대로 …-loose
                        let reex = |n: &'static str, d: &'static str| if spec.conf.grades.contains_key(n) { n } else { d };
                        let made_src: Option<(&str, &'static str, &'static str, &'static str)> = match (spec.conf.new_assign && !spec.conf.single_scope, member, vars.get(&spec.key(r)), prove::built(spec, c)) {
                            (true, false, None, Some(t)) if !r.contains('.') && !local.contains(&spec.key(r)) && self.holders(fam, &spec.key(r)).is_none() && t.starts_with('*') => Some((&t[1..], "new-assign-wide", "new-assign-loose", "new-assign-loose")),
                            (true, false, None, Some(t)) if !r.contains('.') && !local.contains(&spec.key(r)) && self.holders(fam, &spec.key(r)).is_none() => Some((t, "new-assign", "new-assign-loose", reex("new-assign-reexport", "new-assign-loose"))),
                            _ => field_t.map(|t| match t.strip_prefix('?') {
                                // `self.x = None` 이 끼어 있는 필드(extract 가 타입 글 앞에 '?' 를 붙임)는 따로 센다
                                Some(t) => (t, "field-type-none", "field-type-none-loose", "field-type-none-loose"),
                                None => (t, "field-type", "field-type-loose", reex("field-type-reexport", "field-type-loose")),
                            }),
                        };
                        if let Some((t, how_ok, how_loose, how_reex)) = made_src {
                            let segs: Vec<&str> = t.split('.').collect();
                            let head = spec.key(segs[0]);
                            // 한 조각이면 고른 이름(`from m import Foo as Bar` 의 Bar 는 진짜 이름 Foo 로 찾는다 — 기본 가져오기는 이름을 마음대로 묶으니 쓰지 않는다),
                            // 두 조각이면 모듈 별칭(`import m` · `import * as m`)
                            let found: Option<(&Res, String)> = if segs.len() == 1 {
                                // typed_items(Rust): `use a::Foo;` 는 고른 이름이 아니라 모듈 가져오기(별칭 Foo)로 들어온다 — 그 이름도 타입 이름으로 본다
                                item_of
                                    .get(&head)
                                    .map(|(imp, it, ir)| (*ir, spec.key(imp.real_name(it).rsplit('.').next().unwrap_or(it))))
                                    .or_else(|| aliases.get(&head).filter(|_| spec.conf.typed_items).map(|a| (*a, head.clone())))
                            } else {
                                aliases.get(&head).map(|a| (*a, spec.key(segs[1])))
                            };
                            if let (Some((a, tk)), false, false) = (found.filter(|(a, _)| !a.external && !a.scope), split.contains(&head), local.contains(&head)) {
                                let classes = |files: &BTreeSet<u32>| -> Vec<DefRef> { within(self.defs(fam, &tk), files).into_iter().filter(|d| d.file != fi && self.def(*d).kind() == Kind::Class && self.def(*d).top()).collect() };
                                let direct: BTreeSet<u32> = a.targets.iter().copied().collect();
                                let mut cl = classes(&direct);
                                let import_ok = spec.grade(a.strategy) == "EXTRACTED";
                                let mut how = if import_ok { how_ok } else { how_loose };
                                if cl.is_empty() {
                                    cl = classes(&self.reexport(spec, fam, &tk, &a.targets));
                                    how = if import_ok { how_reex } else { how_loose };
                                }
                                if let ([ty], false) = (&cl[..], local.contains(&tk)) {
                                    if let Some(m) = self.method_of(spec, fam, &key, *ty, c.arity, None).filter(|m| m.file != fi) {
                                        emit(vec![m], how, &mut push);
                                        continue;
                                    }
                                }
                            }
                        }
                        // 2a0h) 만든 값 대입(Conf.new_assign_home) — 가져온 이름 표가 없는 언어(PHP · Swift · Dart · ObjC): 만든 타입 이름을 type_home(같은 꾸러미 → 연 파일)으로 풀어
                        // 그 안에 같은 이름 맨 위 클래스가 하나뿐일 때. "global" 이면 못 풀고 그 이름을 가져온 적도 없을 때 저장소 전체에서 그 이름의 정의가 하나뿐인 클래스일 때.
                        // 메서드는 그 클래스(저장소에서 그 이름의 클래스 정의가 하나뿐이면 그 클래스를 담는 곳으로 하는 모든 파일 — Swift extension · ObjC @implementation 의 .m)에
                        // 직접 정의된 하나일 때만(물려받은 것 · 겹이름은 아래 길로). 변수 이름이 이 파일 정의 · 클래스 이름과 겹치면 잇지 않는다(var_sigil 언어는 `$` 로 변수를 가렸으니 클래스 이름과 겹쳐도 된다)
                        if let (true, false, Some(t)) = (!spec.conf.new_assign_home.is_empty(), member, prove::built(spec, c)) {
                            let (vk, tk) = (spec.key(r), spec.key(t));
                            if !r.contains('.') && !t.contains('.') && !local.contains(&vk) && !local.contains(&tk) && (!spec.conf.var_sigil.is_empty() || self.holders(fam, &vk).is_none()) {
                                // scope = file(Dart)은 가져온 파일의 이름만 보인다 — 같은 폴더라는 까닭(type_home 의 같은 꾸러미)으로는 보이지 않는다. 가져오며 이름을 고른 · 바꾼 것(aliases)은 type_home 이 푼다
                                let home = if spec.conf.scope == "file" && !aliases.contains_key(&tk) {
                                    Ok(Some(imported.iter().chain(scope_files.iter()).copied().collect::<BTreeSet<u32>>()))
                                } else {
                                    match homes.get(t) {
                                        Some(h) => h.clone(),
                                        None => {
                                            let h = type_home(t);
                                            homes.insert(t.to_string(), h.clone());
                                            h
                                        }
                                    }
                                };
                                // 같은 이름의 클래스 · 타입 정의(안에 둔 것 포함)가 이 파일들에 하나뿐이고 그것이 맨 위 클래스일 때만(안쪽 `Outer.Foo` 가 따로 있으면 어느 쪽인지 모른다)
                                let holders_in = |only: Option<&BTreeSet<u32>>| -> Vec<DefRef> { self.defs(fam, &tk).filter(|d| self.def(*d).kind().holds() && only.is_none_or(|fs| fs.contains(&d.file))).collect() };
                                // "global": 못 풀었을 때 저장소에 그 이름의 정의가 하나뿐이고 이름공간(꾸러미)이 없는 곳끼리일 때(PHP 전역 이름공간 · Swift · ObjC 는 늘 없다).
                                // 그 이름을 가져온 적도 없어야 한다
                                let (cl, via_global): (Vec<DefRef>, bool) = match &home {
                                    Ok(Some(fs)) => (holders_in(Some(fs)), false),
                                    Err(()) if spec.conf.new_assign_home == "global" && part.package.is_none() && !aliases.contains_key(&tk) && !items.contains_key(&tk) && self.defs(fam, &tk).count() == 1 => (holders_in(None), true),
                                    _ => (Vec::new(), false),
                                };
                                if let [ty] = &cl[..] {
                                    let ty_ok = ty.file != fi && self.def(*ty).kind() == Kind::Class && self.def(*ty).top() && (!via_global || self.other(ty.file).parts().all(|p| p.package().is_none()));
                                    let unique = self.defs(fam, &tk).filter(|d| self.def(*d).kind().holds()).count() == 1;
                                    let found: Option<DefRef> = if !ty_ok {
                                        None
                                    } else if unique {
                                        let ms: Vec<DefRef> = self.defs_by_owner(fam, &key, &tk).filter(|d| self.def(*d).kind().callable() && !self.def(*d).kind().holds()).collect();
                                        match &ms[..] {
                                            [m] if arity_fit(self.def(*m).arity(), c.arity) != 2 && m.file != fi => Some(*m),
                                            _ => None,
                                        }
                                    } else {
                                        self.method_of(spec, fam, &key, *ty, c.arity, None).filter(|m| m.file != fi)
                                    };
                                    if let Some(m) = found {
                                        emit(vec![m], "new-assign", &mut push);
                                        continue;
                                    }
                                }
                            }
                        }
                        // 2a) 타입을 아는 변수 · 필드 · 속성 — 그 타입의 메서드, 없으면 부모 것(클래스 이름보다 먼저: C# `ILogger Logger` 속성)
                        // 타입 이름이 가져오며 바꾼 이름(`import a.Item as Entry`)이면 타입으로는 못 찾으니 아래 변수 길로 간다
                        // alias_types 면 바꾼 이름을 진짜 이름으로 돌려 본다. file_class 면 파일 하나를 가리키는 가져온 이름도 타입이다(Zig `const Repo = @import("Repo.zig")`)
                        // @recv.type 받는 쪽은 변수가 아니다
                        let file_of = |tk: &str| -> Option<u32> {
                            let a = aliases.get(tk).filter(|_| spec.conf.file_class)?;
                            (!a.external && !a.scope && a.targets.len() == 1).then(|| a.targets[0])
                        };
                        // var_scopes: 부른 자리에서 보이는 선언에 적힌 타입(Call.made). 빈 글은 선언은 보이는데 타입이 없는 것(타입 없는 람다 매개변수 · var) —
                        // 파일의 같은 이름 타입을 빌린다(맞을 때가 훨씬 많다). 다만 그 빌린 타입으로는 Object 메서드를 부모까지 찾지 않는다
                        let here: Option<&str> = c.made.as_deref().filter(|t| !spec.conf.var_scopes.is_empty() && !t.is_empty());
                        let borrowed = !spec.conf.var_scopes.is_empty() && c.made.as_deref() == Some("");
                        let written: Option<&str> = if r.contains('.') || c.typed || ((spec.conf.qual_type || spec.conf.qual_stop) && !c.value) {
                            None
                        } else {
                            here.or_else(|| vars.get(&spec.key(r)).map(|t| t.as_str()))
                        };
                        // type_imports: 적어 둔 타입을 이 파일에서 푼 클래스 파일들 — Err 면 저장소 밖 타입(멈춤), Ok(None) 이면 못 풂(예전대로 같은 이름 클래스 모두).
                        // 한 이름에 적어 둔 타입이 여럿이면(org.x.Step · Step) 모두 같은 곳으로 풀릴 때만 쓰고, 아니면 모르는 변수다
                        let mut home_of = |w: &str| match homes.get(w) {
                            Some(h) => h.clone(),
                            None => {
                                let h = type_home(w);
                                homes.insert(w.to_string(), h.clone());
                                h
                            }
                        };
                        // multi_var: 적어 둔 타입이 여럿이고 서로 다른 곳으로 풀리는 변수의 (타입 글, 푼 곳)들
                        let mut multi: Option<Vec<(&str, TypeHome)>> = None;
                        let (written, home): (Option<&str>, TypeHome) = match written {
                            Some(w) if spec.conf.type_imports => match var_types.get(&spec.key(r)).filter(|_| here.is_none()) {
                                Some(ws) => {
                                    // 같은 곳 = 푼 파일과 끝 이름이 모두 같다(한 파일 안 다른 클래스 둘이면 다르다)
                                    let hs: Vec<_> = ws.iter().map(|w| (home_of(w), spec.key(w.rsplit('.').next().unwrap_or(w)))).collect();
                                    if hs.windows(2).all(|x| x[0] == x[1]) {
                                        (Some(w), hs[0].0.clone())
                                    } else {
                                        if spec.conf.multi_var {
                                            multi = Some(ws.iter().zip(hs).map(|(w, h)| (*w, h.0)).collect());
                                        }
                                        (None, Ok(None))
                                    }
                                }
                                None => (Some(w), home_of(w)),
                            },
                            _ => (written, Ok(None)),
                        };
                        let typed: Option<String> = written.map(|w| {
                            // 찾기는 끝 이름으로(type_imports 면 적어 둔 것이 한정 이름일 수 있다)
                            // 밖 타입 · 밖 타입의 별칭이면 빈 이름 — 아래에서 "저장소 밖 타입" 으로 멈춘다
                            let t = w.rsplit('.').next().unwrap_or(w);
                            match type_alias.get(&spec.key(t)) {
                                _ if home.is_err() => String::new(),
                                Some(Some(real)) => real.clone(),
                                Some(None) => String::new(),
                                None => t.to_string(),
                            }
                        }).filter(|t| {
                            let tk = spec.key(t);
                            self.holders(fam, &tk).is_some() || !(aliases.contains_key(&tk) || items.contains_key(&tk)) || file_of(&tk).is_some()
                        });
                        // class_first(Java): 파일의 같은 이름 타입만으로는 몰랐던 타입(부른 자리의 선언으로 안 것)이면, 그 타입과 저장소 안 조상이
                        // 선언한 것만 인정한다 — 아래 길은 주인 이름만 보아 익명 클래스 몸의 것 · 이름만 같은 다른 타입의 것까지 잡는다. 조상이 밖이면 긋지 않는다
                        let last_key = |w: &str| spec.key(w.rsplit('.').next().unwrap_or(w));
                        let only_members = spec.conf.class_first && here.is_some_and(|h| {
                            let at = (home_of(h), last_key(h));
                            let mut same = |w: &str| (home_of(w), last_key(w)) == at;
                            !match var_types.get(&spec.key(r)) {
                                Some(ws) => ws.iter().all(|w| same(w)),
                                None => vars.get(&spec.key(r)).is_some_and(|w| same(w)),
                            }
                        });
                        // typed_walk: 타입 열쇠 tk 에서 부모 쪽으로 한 대씩 — 가까운 대에서 찾은 정의들과(비면 저장소 안에 없다) typed-var-strict 인가
                        let typed_walk = |tk: String, home: &Option<BTreeSet<u32>>, within: Option<&str>| -> (Vec<DefRef>, bool, bool) {
                            // 타입에서 부모 쪽으로 한 대씩 — 가까운 대에서 찾으면 멈춘다(첫 대는 home 파일의 클래스만)
                            // typed_only(C++): 변수에 적은 타입 이름과 부모 이름이 저장소에서 클래스 하나뿐일 때만 확정한다 — `Iterator` 처럼 이름이 같은 클래스가 여럿이면
                            // (leveldb::Iterator · SkipList::Iterator) 이름만으로 메서드를 찾아 엉뚱한 클래스로 갈 수 있다
                            let lone = |k: &str| self.defs(fam, k).filter(|d| self.def(*d).kind().holds()).take(2).count() == 1;
                            let strict0 = c.typed_only && lone(&tk);
                            if spec.conf.class_first && !(borrowed && members::OBJECT_METHODS.contains(&key.as_str())) {
                                // 선언이 안 보이는 이름(물려받은 필드)에 빌려 온 타입이 이 파일 자신을 가리키면 믿지 않는다 — 부모 쪽 길로
                                let doubted = |found: &[DefRef]| here.is_none() && !found.is_empty() && found.iter().all(|d| d.file == fi);
                                if let Some((found, sole)) = self.typed_call(spec, fam, &supers, &tk, within, home.as_ref(), fi, &key, &|d: &DefRef| wanted(d) && fits(d)).filter(|(f, _)| !doubted(f)) {
                                    let cands = one_per_file(found);
                                    let many = cands.len() > 1;
                                    let near: Vec<DefRef> = if many { cands.iter().copied().filter(|d| visible.contains(&d.file) || same_pkg.is_some_and(|s| s.contains(&d.file))).collect() } else { Vec::new() };
                                    return (if near.len() == 1 { near } else { cands }, strict0 && sole, many);
                                }
                            }
                            let mine = only_members.then(|| self.declared_by(spec, fam, &supers, &tk, within, home.as_ref(), &key));
                            let is_mine = |d: &DefRef| mine.as_ref().is_none_or(|m| m.iter().any(|x| (x.file, x.part, x.def) == (d.file, d.part, d.def)));
                            let mut level: Vec<String> = vec![tk.clone()];
                            let mut seen_t: BTreeSet<String> = BTreeSet::from([tk]);
                            // 4 대까지(type_imports 면 6 대 — 이름 겹침 덕에 가까운 남의 클래스로 닿던 깊은 부모를 제 클래스에서 걸어 닿게)
                            let walk = if spec.conf.type_imports { 6 } else { 4 };
                            for depth in 0..walk {
                                let in_home = |f: u32| depth > 0 || home.as_ref().is_none_or(|h| h.contains(&f));
                                // typed_here: 이 대의 정의가 부른 파일 안에 있다 — 부모의 같은 이름은 덮어쓴 것이다
                                if spec.conf.typed_here && in_home(fi) && level.iter().any(|k| self.defs_by_owner(fam, &key, k).any(|d| d.file == fi && wanted(&d) && fits(&d))) {
                                    break;
                                }
                                let of_level = |only: Only, limit: usize| per_file(self.defs_by_owners(fam, &key, &level), only, |d| d.file != fi && in_home(d.file) && wanted(&d) && fits(&d) && is_mine(&d), |g| first_of(g, decl), limit);
                                let cands = of_level(match &home {
                                    Some(h) if depth == 0 => Only::Set(h),
                                    _ => Only::All,
                                }, ENOUGH);
                                // 여럿이면 보이는 파일 · 같은 꾸러미 것이 하나뿐일 때 그것
                                let raw_many = cands.len() > 1;
                                let cands = if raw_many {
                                    let v = of_level(Only::Either(&visible, same_pkg.unwrap_or(&none)), 2);
                                    if v.len() == 1 { v } else { cands }
                                } else {
                                    cands
                                };
                                if !cands.is_empty() {
                                    return (cands, strict0 && level.iter().all(|k| lone(k)), raw_many);
                                }
                                let mut next = Vec::new();
                                for ty in &level {
                                    for d in self.defs(fam, ty) {
                                        let def = self.def(d);
                                        if def.kind().holds() && in_home(d.file) {
                                            for b in def.bases() {
                                                if seen_t.insert(spec.key(b)) {
                                                    next.push(spec.key(b));
                                                }
                                            }
                                        }
                                    }
                                }
                                if next.is_empty() {
                                    break;
                                }
                                level = next;
                            }
                            (Vec::new(), false, false)
                        };
                        // multi_var: 타입이 여럿이고 서로 다른 곳 — 하나라도 저장소 밖 · 저장소에 없는 타입이면 그 부름은 밖 것일 수 있어 잇지 않는다.
                        // 모두 저장소 클래스이고 각 타입의 가까운 대에서 같은 정의 하나로 모일 때만 잇는다
                        if let Some(ms) = multi.take() {
                            let mut got: Vec<DefRef> = Vec::new();
                            let mut sure = true; // 가까운 대에서 후보가 하나뿐이고(보이는 파일로 좁히지 않았고) 이 파일 안에 같은 이름 메서드 정의가 없다
                            for (w, h) in &ms {
                                let tk = spec.key(w.rsplit('.').next().unwrap_or(w));
                                let Ok(hm) = h else { break };
                                if type_alias.contains_key(&tk) || self.holders(fam, &tk).is_none() {
                                    break;
                                }
                                match typed_walk(tk, hm, None) {
                                    (ds, _, narrowed) if ds.len() == 1 => {
                                        sure &= !narrowed;
                                        got.push(ds[0]);
                                    }
                                    _ => break,
                                }
                            }
                            if got.len() == ms.len() && got.windows(2).all(|x| (x[0].file, x[0].part, x[0].def) == (x[1].file, x[1].part, x[1].def)) {
                                sure &= !self.defs_in_file(fam, &key, fi).any(|x| self.def(x).kind().callable());
                                emit(vec![got[0]], if sure { "typed-var-multi" } else { "typed-var-multi-loose" }, &mut push);
                            }
                            continue;
                        }
                        // value_name: 타입을 모르는 변수와 이름이 같은 가져온 · 아는 클래스 — 그 클래스 · 부모의 메서드, 이름이 하나뿐인 메서드, 없으면 그 파일까지. 모두 짐작이다
                        let by_same_name = |push: &mut dyn FnMut(Option<DefRef>, u32, &'static str)| {
                            let rk = spec.key(r);
                            let files: BTreeSet<u32> = match aliases.get(&rk) {
                                _ if r.contains('.') || member || c.called => BTreeSet::new(),
                                Some(a) if a.external => BTreeSet::new(),
                                Some(a) => a.targets.iter().copied().collect(),
                                None => self.holders(fam, &rk).as_deref().into_iter().flatten().copied().collect(),
                            };
                            // 변수 이름은 작은 글자로 쓰는 언어다 — 클래스 이름 그대로(`$Document`)면 그 클래스의 값이라고 적은 것이다. 끝 이름이 그런 꾸러미가 저장소에
                            // 하나뿐이고 다른 꾸러미의 new 를 넣지 않았을 때만 확정으로 친다(value-class). `$base` · Digest::base 는 아래 짐작
                            if !files.is_empty() && !c.typed_only && r.starts_with(|x: char| x.is_ascii_uppercase()) {
                                let named: BTreeSet<String> = self.defs(fam, &rk).filter(|d| self.def(*d).kind().holds()).map(|d| self.full_name(d)).collect();
                                if let (Some(class), 1) = (named.first(), named.len()) {
                                    if let Ok(Some(d)) = self.made_method(spec, fam, class, &key, 8) {
                                        push(Some(d), d.file, "value-class");
                                        return;
                                    }
                                }
                            }
                            let own = per_file(self.defs_by_owner(fam, &key, &rk), Only::Set(&files), |d| d.file != fi && wanted(&d), |g| first_of(g, decl), ENOUGH);
                            if emit(own, "qualified-var", push) {
                                return;
                            }
                            let bases: Vec<String> = within(self.defs(fam, &rk), &files).into_iter().filter(|d| self.def(*d).kind().holds()).flat_map(|d| self.def(d).bases().iter().map(|b| spec.key(b))).collect();
                            if !bases.is_empty() && emit(nearest(bases), "qualified-parent", push) {
                                return;
                            }
                            let (ms, vis) = methods(true);
                            match (&ms[..], &vis[..], files.first()) {
                                ([_, _, ..], [one], _) => push(Some(*one), one.file, "imported-method"),
                                ([], _, Some(&f)) if files.len() == 1 => push(None, f, "alias-file"),
                                ([_, _, _, _, ..], _, Some(&f)) if files.len() == 1 => push(None, f, "alias-file"),
                                _ => by_name(push, ms),
                            }
                        };
                        if let Some(t) = typed {
                            let mut tk = spec.key(&t);
                            let tk_same = tk == spec.key(r);
                            if self.holders(fam, &tk).is_none() {
                                let Some(f) = file_of(&tk) else {
                                    if spec.conf.added_methods {
                                        let to = |d: &DefRef| spec.key(self.def(*d).container().rsplit('.').next().unwrap_or(""));
                                        let mut added: Vec<DefRef> = self.defs(fam, &key).filter(|d| wanted(d) && !self.def(*d).top() && self.holders(fam, &to(d)).is_none()).collect();
                                        if added.iter().any(|d| to(d) == tk) {
                                            added.retain(|d| to(d) == tk);
                                        }
                                        if added.iter().all(|d| d.file != fi) {
                                            emit(one_per_file(added), "unique-method", &mut push);
                                        }
                                    }
                                    continue; // 저장소 밖 타입(List · ILogger …)의 메서드
                                };
                                // 파일이 곧 타입 — 파일 전체를 덮는 클래스가 있으면 그 클래스로(부모도 따라감), 없으면 그 파일 맨 위 정의
                                match self.other(f).parts().filter(|p| self.specs[p.lang()].family() == spec.family()).find_map(|p| p.file_class()) {
                                    Some(fc) if self.holders(fam, &spec.key(fc)).is_some() => tk = spec.key(fc),
                                    _ => {
                                        let cands: Vec<DefRef> = self.defs_in_file(fam, &key, f).filter(|d| d.file != fi && wanted(d) && self.def(*d).file_level()).take(1).collect();
                                        emit(cands, "typed-var", &mut push);
                                        continue;
                                    }
                                }
                            }
                            let home: Option<BTreeSet<u32>> = home.clone().unwrap_or(None);
                            let (cands, strict, _) = typed_walk(tk, &home, written);
                            if cands.is_empty() && spec.conf.value_name && tk_same {
                                by_same_name(&mut push);
                                continue;
                            }
                            emit(cands, if strict && !by_shape { "typed-var-strict" } else { "typed-var" }, &mut push);
                            continue; // 타입은 알지만 저장소 안에 그 메서드가 없다(라이브러리 부모 것)
                        }
                        // 2) 아는 클래스 · 모듈 · 꾸러미 이름(`Foo.bar` · `a::b::f` · `acme.v1.Money`)
                        //    받는 쪽 조각과 정의의 (꾸러미 +) 담는 곳 조각 가운데 하나가 다른 것의 꼬리여야 한다
                        let held = self.holders(fam, &spec.key(last));
                        let hs = held.as_deref();
                        let pkg_hit = self.module(fam, &spec.key(r)).is_some_and(|(_, ns)| ns) || self.is_pkg_tail(fam, &spec.key(r));
                        // qual_visible: 이 받는 쪽으로 닿는 파일인가(Conf.qual_visible) — 이 파일 · 같은 꾸러미 · 연 가져오기 · 받는 쪽 첫 · 끝 조각을
                        // 고른 이름으로 가져온 파일. 여러 조각 · self 를 뗀 필드(`self.x.f()` 의 x)는 값을 거친다 — 그 타입은 이름 없이도 닿는다
                        let wide = r.contains('.') || member;
                        let picked = [first, last].map(|n| items.get(&spec.key(n)).filter(|a| !a.external));
                        let reached = |g: u32| {
                            g == fi
                                || imported.contains(&g)
                                || scope_files.contains(&g)
                                || (spec.conf.scope == "package" && same_pkg.is_some_and(|s| s.contains(&g)))
                                || (wide && visible.contains(&g))
                                || picked.iter().flatten().any(|a| a.targets.contains(&g))
                        };
                        // 보이는 파일이 같은 이름 타입을 자기 이름 그대로 다시 적었으면(`TFoo = Unit.TFoo;`) 그 파일이 가져온 파일까지 한 번
                        let mut via: BTreeSet<u32> = BTreeSet::new();
                        if spec.conf.qual_visible {
                            let lk = spec.key(last);
                            for &g in hs.into_iter().flatten() {
                                if !reached(g) || !self.defs_in_file(fam, &lk, g).any(|d| self.def(d).kind().holds() && self.def(d).bases().iter().any(|b| spec.key(b) == lk)) {
                                    continue;
                                }
                                for (tp, tr) in self.other(g).parts().zip(self.res_of(g)) {
                                    if self.specs[tp.lang()].family() == spec.family() {
                                        via.extend(tr.iter().filter(|x| !x.external).flat_map(|x| x.targets.iter().copied()));
                                    }
                                }
                            }
                        }
                        // 남이 가져올 수 없는 파일은 보이는 파일에 들어 있어도 뺀다
                        let vis_ok = |g: u32| !spec.conf.qual_visible || (!hidden(g) && (reached(g) || via.contains(&g)));
                        // 보이는 파일에 그 이름의 담는 정의가 없으면 아는 이름이 아니다(변수 · 밖 라이브러리의 같은 이름) — 아래 변수 길로.
                        // 다만 받는 쪽이 꾸러미 · 이름공간 이름과 같으면(pkg_hit) 변수여도 변수 길로 보내지 않는다 — 이름만 보고 꾸러미인지 변수인지는 가리지 않는다.
                        // 보이는 파일 것만 잇고 없으면 멈춘다
                        // (Pascal `raise Exception.Create(…)`: unit Horse.Exception 의 꼬리와 같은 RTL 클래스 — 변수 길로 보내면 Create 후보 10 줄이 모두 틀림, 12-11 horse.
                        //  Go 는 @package · @def.module 이 없어 pkg_hit 가 서지 않는다)
                        let known_here = !spec.conf.qual_visible || pkg_hit || hs.is_some_and(|hs| hs.iter().any(|f| vis_ok(*f)));
                        let mut pkg_var = false;
                        if !as_value && known_here && (hs.is_some() || pkg_hit) {
                            let rsegs: Vec<String> = r.split('.').map(|x| spec.key(x)).collect();
                            // 받는 쪽 클래스를 이 파일이 다시 열어 같은 이름의 메서드를 두었으면 이 파일 안 클래스의 것이라 잇지 않는다.
                            // single_scope(Ruby)는 `attr_reader :wrapper` 가 다른 클래스(`FormBuilder`)의 메서드 이름을 이 파일에 두어도 받는 쪽 `SimpleForm` 의 것은 아니다 —
                            // 그 이름의 정의가 이 파일에서 받는 쪽 클래스 안(담는 곳이 맞음)에 있을 때만 건너뛴다(예전에는 이름만 보고 건너뛰어 맞게 잇던 줄을 잃었다)
                            if hs.is_some_and(|hs| hs.contains(&fi)) && local.contains(&key) {
                                let in_recv = !spec.conf.single_scope
                                    || self.defs_by_tail(fam, &key, rsegs.last().map_or("", String::as_str)).any(|(d, info)| {
                                        let cont = &info.full[info.full.len() - info.cont..];
                                        d.file == fi && (cont == rsegs || info.full.ends_with(&rsegs) || (!cont.is_empty() && rsegs.ends_with(cont)))
                                    });
                                if in_recv {
                                    continue; // 이 파일 안 클래스의 것
                                }
                            }
                            // 맞는 정도: 0 = 담는 곳이 받는 쪽과 같다 · 1 = 정의 쪽이 더 길다(꾸러미 · 바깥 타입) · 2 = 받는 쪽이 더 길다(crate::a::Foo) ·
                            // 3 = package_forms 에서 꾸러미 이름의 끝만 맞다 — 꾸러미 이름은 통째로 하나라(`sql` 과 `app.sql` 은 남남) 짐작으로만(qualified-chain)
                            let tail_only;
                            let inside: Vec<DefRef> = {
                                // 아래 세 맞음은 모두 (꾸러미 + 담는 곳)의 끝 조각이 받는 쪽 끝 조각과 같아야 한다
                                let mut cands: Vec<(u8, DefRef)> = self
                                    .defs_by_tail(fam, &key, rsegs.last().map_or("", String::as_str))
                                    .filter_map(|(d, info)| {
                                        if d.file == fi || !wanted(&d) {
                                            return None;
                                        }
                                        let full = &info.full;
                                        let cont = &full[full.len() - info.cont..];
                                        if cont == rsegs {
                                            Some((0, d))
                                        } else if full.ends_with(&rsegs) {
                                            Some((if spec.conf.package_forms && full.len() > rsegs.len() { 3 } else { 1 }, d))
                                        } else if !cont.is_empty() && rsegs.ends_with(cont) {
                                            Some((2, d))
                                        } else {
                                            None
                                        }
                                    })
                                    .collect();
                                cands.retain(|(_, d)| vis_ok(d.file));
                                let best = cands.iter().map(|(t, _)| *t).min();
                                tail_only = best == Some(3);
                                cands.retain(|(t, _)| Some(*t) == best);
                                let found: Vec<DefRef> = cands.into_iter().map(|(_, d)| d).collect();
                                found.chunk_by(|a, b| a.file == b.file).map(|g| first_of(g, decl)).collect()
                            };
                            // 여럿이면 이 파일에 보이는 것(가져온 · 같은 꾸러미)으로 좁혀 본다
                            let inside = if inside.len() > 1 {
                                let held = self.package(fam, &pkg_key);
                                let same = held.as_deref();
                                let item_files: BTreeSet<u32> = items.get(&spec.key(last)).map(|a| a.targets.iter().copied().collect()).unwrap_or_default();
                                let vis: Vec<DefRef> = inside.iter().copied().filter(|d| item_files.contains(&d.file) || visible.contains(&d.file) || imported.contains(&d.file) || scope_files.contains(&d.file) || same.is_some_and(|s| s.contains(&d.file))).collect();
                                if vis.len() == 1 { vis } else { inside }
                            } else {
                                inside
                            };
                            // qual_proof: 그 담는 곳이라는 근거가 있을 때만 확정(Conf.qual_proof)
                            let proved = |d: &DefRef| {
                                let k = spec.key(first);
                                let to = self.path(d.file);
                                !(member || c.called || c.local)
                                    && self.def(*d).container().split('.').map(|x| spec.key(x)).eq(rsegs.iter().cloned())
                                    && match items.get(&k) {
                                        Some(a) => !a.external && !split.contains(&k) && self.leads(spec, Some(&k), &a.targets, d.file),
                                        // 전역 이름 — 이 파일의 정의도 아니다(이름공간은 여러 파일이 이어 적는다). 시험 파일이 내놓은 흉내는 시험에서만 보인다
                                        None => {
                                            !part.defs.iter().any(|x| x.kind != Kind::Module && x.kind != Kind::Method && spec.key(&x.name) == k)
                                                && !spec.declares_only(to)
                                                && (in_tests(path) || !in_tests(to))
                                                && self.module(fam, &global_key(spec, first)).is_some_and(|(by, _)| self.leads(spec, None, &by.iter().copied().collect::<Vec<_>>(), d.file))
                                        }
                                    }
                            };
                            let how = if !tail_only && (!spec.conf.qual_proof || matches!(&inside[..], [d] if proved(d))) {
                                qual_s
                            } else if tail_only || member || c.called || rsegs.len() > 1 {
                                "qualified-chain"
                            } else {
                                "qualified-var"
                            };
                            if emit(inside, how, &mut push) {
                                continue;
                            }
                            // parent_recv: 그 이름 클래스의 부모(3 대까지)에서
                            if spec.conf.parent_recv {
                                let lk = spec.key(last);
                                let bases: Vec<String> = self.defs(fam, &lk).filter(|d| self.def(*d).kind().holds()).flat_map(|d| self.def(d).bases().iter().map(|b| spec.key(b))).collect();
                                if !bases.is_empty() {
                                    emit(nearest(bases), "qualified-parent", &mut push);
                                }
                            }
                            // 아는 이름인데 그 안에 없다 — 밖 부모 · 라이브러리 것이라 멈춘다.
                            // pkg_vars: 타입이 아니라 꾸러미 이름과만 같은 한 조각이면(`navigator.f()` 와 package a.navigator) 변수다 — 아래 짐작 길로
                            pkg_var = spec.conf.pkg_vars && hs.is_none() && !r.contains('.');
                            if !pkg_var {
                                continue;
                            }
                        }
                        // 3) 변수 — 그 이름의 메서드가 하나뿐일 때. 타입 · 꾸러미 이름 자리(@recv.type, qual_stop 이면 이름 자리 한정어 A::f)는 변수가 아니다
                        if c.typed || (spec.conf.qual_stop && !c.value) {
                            continue;
                        }
                        if spec.conf.value_name && as_value {
                            by_same_name(&mut push);
                            continue;
                        }
                        if as_value || first.chars().next().is_some_and(|ch| ch.is_lowercase() || ch == '_') || spec.conf.case_insensitive {
                            let (ms, vis) = methods(true);
                            if ms.len() > 1 && vis.len() == 1 && !stub_imported() {
                                push(Some(vis[0]), vis[0].file, "imported-method");
                                continue;
                            }
                            // 꾸러미와 이름이 같은 변수의 흔한 이름은 이 파일의 꾸러미 안에 하나뿐이면 그것
                            if let (true, Some(own)) = (pkg_var && ms.len() >= ENOUGH, same_pkg) {
                                if let [d] = pick(Only::Set(own))[..] {
                                    push(Some(d), d.file, "unique-method");
                                }
                                continue;
                            }
                            by_name(&mut push, ms);
                        }
                    }
                    _ if by_shape && !c.new && !c.twin => {
                        // shape: 둘러싼 클래스 · 부모에서 가까운 것, 없으면 이 파일의 바깥 함수, 그다음 가져온 이름 · 온 저장소(꾸러미 함수)
                        let above = c.recv.as_deref().is_some_and(|r| r.ends_with("super"));
                        let climbed = c.owner.as_deref().map_or(climb::Climb::Closed, |o| self.climb(spec, fam, &spec.key(o), above, &key, fi, &|d| wanted(d), &|f| imported.contains(&f)));
                        match climbed {
                            climb::Climb::Here => continue,
                            climb::Climb::Found(found, sure) => {
                                emit(found, if sure && !macro_made() { "inherited" } else { "self-type" }, &mut push);
                                continue;
                            }
                            // 부모를 다 보지 못했고, 저장소 어디에선가 이 이름을 메서드로 쓴다
                            climb::Climb::Open => doubt.set(self.defs(fam, &key).any(|d| wanted(&d) && !self.def(d).top())),
                            climb::Climb::Closed => {}
                        }
                        if c.recv.is_some() {
                            by_name(&mut push, methods(false).0);
                            continue;
                        }
                        // 바깥 함수이거나, 부름을 둘러싼 모듈 · 클래스 안에 바로 둔 것
                        let around = c.caller.and_then(|i| part.defs.get(i as usize)).map_or("", |d| d.container.as_str());
                        if self.defs_in_file(fam, &key, fi).any(|d| wanted(&d) && (self.def(d).top() || around.strip_prefix(self.def(d).container()).is_some_and(|r| r.is_empty() || r.starts_with('.')))) {
                            continue;
                        }
                        if let Some(a) = items.get(&look) {
                            if !a.external {
                                let ts: BTreeSet<u32> = a.targets.iter().copied().collect();
                                if !emit(pick(Only::Set(&ts)), "item", &mut push) && a.targets.len() == 1 {
                                    push(None, a.targets[0], "item-file");
                                }
                            }
                            continue;
                        }
                        if emit(pick_top(Only::Set(&imported)), "imported", &mut push) || emit(pick_top(Only::Set(&scope_files)), "imported-scope", &mut push) {
                            continue;
                        }
                        emit(pick_top(Only::All), "unique-global", &mut push);
                    }
                    _ => {
                        // class_first(Java): 둘러싼 클래스에서 바깥으로, 클래스마다 상위 클래스 사슬 먼저. closed = 어디에도 없어 가져온 이름만 남는다
                        let mut closed = false;
                        // 둘러싼 클래스 · 그 부모의 안쪽 타입은 가져온 이름 · 같은 꾸러미의 같은 이름보다 가깝다
                        if spec.conf.class_first && c.new && c.recv.is_none() {
                            if let Some(found) = self.member_type(spec, fam, &supers, &enclosing_types(c.line), &key) {
                                let found = one_per_file(found);
                                if let [d] = found[..] {
                                    if d.file != fi {
                                        emit(vec![d], "new-member", &mut push);
                                    }
                                    continue;
                                }
                            }
                        }
                        if spec.conf.class_first && !c.new {
                            let anon = c.made.as_deref().and_then(|m| m.strip_prefix("anon:"));
                            // 부른 메서드가 같은 이름이면 그 매개변수 타입(super.x() 겹이름 가리기)
                            let caller = c.caller.and_then(|i| part.defs.get(i as usize)).filter(|d| d.name == c.name).and_then(|d| d.bases_full.iter().find_map(|b| b.strip_prefix("sig:")));
                            match self.self_call(spec, fam, &supers, &enclosing_types(c.line), fi, c.recv.as_deref(), &key, &|d: &DefRef| wanted(d) && fits(d), anon, caller) {
                                members::SelfCall::Found(found) => {
                                    emit(one_per_file(found), "inherited", &mut push);
                                    continue;
                                }
                                members::SelfCall::Own(found) => {
                                    // 담는 곳이 하나일 때만(겹이름의 반환형이 같은지는 ret_type 이 본다)
                                    let place = |d: &DefRef| (d.file, d.part, self.def(*d).container());
                                    if let Some(&d) = found.first().filter(|d| d.file == fi && found.iter().all(|x| place(x) == place(d))) {
                                        push(Some(d), fi, "return-type-own");
                                    }
                                    continue;
                                }
                                members::SelfCall::Closed => closed = true,
                                members::SelfCall::Open => {}
                            }
                        }
                        // 부모 것을 부르는 받는 쪽(SUPER · inherited) — 같은 이름이 이 파일에 있어도(덮어쓴 메서드) 부모에서만 찾는다.
                        // class_first 는 super 를 위에서 풀고, 못 풀면 예전 길(자기 것처럼)로 둔다
                        let is_super = !spec.conf.class_first && !super_keys.is_empty() && c.recv.as_deref().is_some_and(|r| r.split('.').any(|s| super_keys.contains(&spec.key(s))));
                        // 부름을 둘러싼 클래스가 이 파일에 있으면 그 이름
                        // 이름 없는 클래스 몸 안의 부름은 둘러싼 클래스의 것이 아니다 — 누구 것인지 모르니 이 파일 클래스들의 부모를 보고 짐작에만 둔다.
                        // anon_types 언어(Java)는 그 몸이 무엇의 하위인지 적어 두어 위에서 이미 풀었다
                        let nameless = spec.conf.anon_types.is_empty() && c.caller.and_then(|i| part.defs.get(i as usize)).is_some_and(|d| d.bases_full.iter().any(|b| b == members::ANON_BODY));
                        let own: Option<&str> = c.owner.as_deref().filter(|o| !nameless && self.defs_in_file(fam, &spec.key(o), fi).any(|d| self.def(d).kind().holds()));
                        // owner_parents 면 부름을 둘러싼 클래스의 부모(그 클래스가 머리 파일 · 다른 unit 에 있어도). self · super 는 어느 언어든 그 클래스의 부모만 —
                        // 옆 클래스의 부모까지 보면 남의 메서드로 간다. 그 밖(받는 쪽 없는 부름 · 클래스를 모름)은 이 파일 클래스들의 부모
                        let owner: Option<&str> = c.owner.as_deref().filter(|_| spec.conf.owner_parents).or(own.filter(|_| c.recv.is_some()));
                        // 부모를 찾는 시작 이름
                        let start: &Vec<String> = match owner {
                            Some(o) => bases_of.entry(o).or_insert_with(|| owner_bases(o)),
                            None => &file_bases,
                        };
                        if is_super {
                            // 가까운 대부터 — 덮어쓴 메서드는 바로 위 부모 것이 불린다
                            emit(nearest(start.clone()), "inherited", &mut push);
                            continue;
                        }
                        let parents: &BTreeSet<String> = match owner {
                            Some(o) => ups3.entry(o).or_insert_with(|| self.ancestors(spec, fam, start.clone(), 3)),
                            None => &parents,
                        };
                        if local.contains(&key) && !(closed && c.recv.is_none()) {
                            continue;
                        }
                        // single_scope: 블록 DSL(`Foo.new do … end` · `Class.new(Base) { … }`) 안의 부름 — 새 하위 클래스의 단일 메서드 사슬
                        if let (true, Some(dsl), false, None) = (spec.conf.single_scope, c.made.as_deref(), c.new, &c.recv) {
                            if let Some((found, via)) = self.block_dsl_scope(spec, fam, &key, dsl, &|d: &DefRef| wanted(d)) {
                                if emit(found, via, &mut push) {
                                    continue;
                                }
                            }
                        }
                        // single_scope: 클래스 · 모듈 몸의 문장 부름 — 그 클래스 자신의 메서드와 부모 클래스 사슬의 것
                        if let (true, true, false, None, Some(o)) = (spec.conf.single_scope, c.body, c.new, &c.recv, &c.owner) {
                            if let Some(found) = self.single_scope(spec, fam, &key, o, fi, &|d: &DefRef| wanted(d)) {
                                if emit(found, "body-single", &mut push) {
                                    continue;
                                }
                            }
                        }
                        // inst: 클래스 몸에 든 인스턴스 메서드 몸의 부름 — 그 클래스 자신 · 섞은 저장소 모듈 · 부모 클래스 사슬에서 한 곳으로 가려질 때만
                        if let (true, true, false, None, Some(o)) = (spec.conf.single_scope, c.inst, c.new, &c.recv, &c.owner) {
                            if let Some(found) = self.inst_scope(spec, fam, &c.name, o, fi, &|d: &DefRef| wanted(d)) {
                                if emit(found, if c.made.as_deref().is_some_and(|m| m.ends_with("|&")) { "inst-block" } else { "inst-scope" }, &mut push) {
                                    continue;
                                }
                            }
                        }
                        if let (true, true, None) = (spec.conf.single_scope, c.new, &c.recv) {
                            // 가져온 파일에서 하나로 풀리는 예전 길(imported, 확정)이 있으면 그대로 둔다 — 확정이 짐작으로 내려가지 않게
                            if pick_top(Only::Set(&imported)).len() != 1 {
                                if let Some(found) = self.single_new(spec, fam, &key, fi) {
                                    if emit(found, "singleton-new", &mut push) {
                                        continue;
                                    }
                                }
                            }
                        }
                        let had_self = c.recv.is_some();
                        // self 부름 · Java 같은 받는 쪽 없는 부름: 같은 타입의 다른 파일(Go 꾸러미 · partial class) → 부모
                        let bare_self = bare_self && !c.new; // new Foo() 는 가져온 · 같은 꾸러미 클래스
                        // both: 메서드 안의 받는 쪽 없는 부름은 자기 타입 · 부모 것을 먼저 본다
                        let implicit = bare_self || (bare_both && !c.new && c.owner.is_some());
                        if let (true, Some(o)) = (!closed && (had_self || implicit), &c.owner) {
                            let ok = spec.key(o);
                            let of_type = |only: Only| per_file(self.defs_by_owner(fam, &key, &ok), only, |d| d.file != fi && wanted(&d), |g| first_of(g, decl), ENOUGH);
                            let same_type = of_type(Only::All);
                            // 여럿이면 같은 꾸러미 것만(없으면 그대로)
                            let same_type = if same_type.len() > 1 {
                                let v = of_type(Only::Set(same_pkg.unwrap_or(&none)));
                                if v.is_empty() { same_type } else { v }
                            } else {
                                same_type
                            };
                            // bare_local(C++): 받는 쪽 없는 부름의 이름이 이 함수에서 정한 값 이름이거나(람다 변수), 이름공간 함수인데 후보가 모두 이름공간 블록 안에서 정의한 것(Function)이고
                            // 이 파일이 넣은 머리 파일에 그 이름 정의 · 선언이 없으면(다른 .cc 안 static · 이름 없는 이름공간 것일 수 있다) 같은 후보여도 짐작으로만 낸다 — 후보를 빼지 않는다.
                            // `void ns::f() {}` 처럼 한정 이름으로 쓴 정의(Method)는 밖에서 보이는 것이다(앞서 선언돼 있어야 쓸 수 있다)
                            let loose = spec.conf.bare_local
                                && !had_self
                                && (c.local
                                    || (!self.defs(fam, &ok).any(|d| self.def(d).kind() == Kind::Class)
                                        && !same_type.iter().all(|d| self.def(*d).kind() == Kind::Method)
                                        && !imported.iter().any(|f| self.defs_in_file(fam, &key, *f).next().is_some()))
                                    // 같은 이름의 담는 곳 없는 함수가 다른 파일에도 있으면 후보가 하나뿐이라고 믿을 수 없다 — 조건부 컴파일로 플랫폼마다 따로 정의한 함수 ·
                                    // 읽기 오류로 이름공간을 잃은 정의는 이름공간 안의 정의와 같은 함수의 다른 변형일 수 있다. 같은 후보여도 짐작으로만 낸다
                                    || (!self.defs(fam, &ok).any(|d| self.def(d).kind() == Kind::Class)
                                        && self.defs_by_owner(fam, &key, "").any(|d| d.file != fi && self.def(d).kind() == Kind::Function)));
                            if emit(same_type, if loose { "self-type-loose" } else { "self-type" }, &mut push) {
                                continue;
                            }
                        }
                        if !closed && (had_self || implicit) && !parents.is_empty() {
                            // 받는 쪽 없는 부름 — 둘러싼 클래스의 부모에 있으면 그것(안쪽 클래스가 바깥 클래스의 부모 것을 부를 수 있어, 없으면 이 파일 것 전부를 본다)
                            if let (None, Some(o)) = (owner, own) {
                                let mine = ups_own.entry((o, 3)).or_insert_with(|| self.ancestors(spec, fam, owner_bases(o), 3));
                                if emit(in_parents(mine, true), "inherited", &mut push) {
                                    continue;
                                }
                            }
                            let how = if nameless { "inherited-loose" } else { "inherited" };
                            if emit(in_parents(parents, owner.is_some()), how, &mut push) {
                                continue;
                            }
                            // arity_walk: 3 대 안의 같은 이름이 모두 인자 수가 안 맞으면 6 대까지 더 위에서(getOrder() 가 4 대 위에 있는 꼴)
                            if spec.conf.arity_walk && unfit_in(parents) {
                                let deeper = ups6.entry(owner).or_insert_with(|| self.ancestors(spec, fam, start.clone(), 6).difference(parents).cloned().collect());
                                if emit(in_parents(deeper, owner.is_some()), how, &mut push) {
                                    continue;
                                }
                            }
                            // 3 대 안에 없으면 둘러싼 클래스 하나의 사슬만 끝까지
                            if let (false, Some(o)) = (spec.conf.owner_parents, own) {
                                let mine = ups_own.entry((o, CHAIN)).or_insert_with(|| self.ancestors(spec, fam, owner_bases(o), CHAIN));
                                if emit(in_parents(mine, true), "inherited", &mut push) {
                                    continue;
                                }
                            }
                        }
                        if had_self {
                            by_name(&mut push, methods(false).0);
                            continue;
                        }
                        if bare_self {
                            if let Some(a) = items.get(&key) {
                                let ts: BTreeSet<u32> = a.targets.iter().copied().collect();
                                emit(pick(Only::Set(&ts)), "item", &mut push);
                            }
                            continue;
                        }
                        // 가져온 이름(쓴 이름으로 찾는다 — alias_types 의 `new Entry()` 는 Entry 의 가져오기에서 Item 을)
                        if let Some(a) = items.get(&look).or_else(|| aliases.get(&look)) {
                            if a.external {
                                continue;
                            }
                            let ts: BTreeSet<u32> = a.targets.iter().copied().collect();
                            if emit(pick(Only::Set(&ts)), "item", &mut push) {
                                continue;
                            }
                            // a 는 쓴 이름(look)이 정하고, 찾는 이름(key)은 new 에 따라 다를 수 있다
                            let re = reexports.entry((look.clone(), key.clone())).or_insert_with(|| self.reexport(spec, fam, &key, &a.targets));
                            if !emit(pick_top(Only::Set(re)), "reexport", &mut push) && a.targets.len() == 1 {
                                push(None, a.targets[0], "item-file");
                            }
                            continue;
                        }
                        let shown: BTreeSet<u32> = exported.iter().filter(|(_, n)| n.as_ref().is_none_or(|n| n.contains(&key))).map(|(&f, _)| f).collect();
                        // Nim: 연 모듈의 것과 그 모듈이 다시 내보낸 것은 똑같이 보인다 — 같은 이름이 양쪽에 있으면 타입으로 고르는 겹이름이다
                        doubt.set(marked && !shown.is_empty() && !pick_top(Only::Set(&shown)).is_empty());
                        // `Foo.init(…)` — 보이는 init 이 여럿이면 타입 Foo 를 둔 파일의 것
                        if let (true, Some(of)) = (marked, c.made.as_deref()) {
                            let homes: BTreeSet<u32> = self.holders(fam, &spec.key(of)).iter().flat_map(|h| h.iter().copied()).filter(|f| imported.contains(f) || shown.contains(f)).collect();
                            if emit(pick_top(Only::Set(&homes)), "imported", &mut push) {
                                continue;
                            }
                        }
                        if emit(pick_top(Only::Set(&imported)), "imported", &mut push) {
                            continue;
                        }
                        doubt.set(false);
                        if !shown.is_empty() && emit(pick_top(Only::Set(&shown)), "reexport", &mut push) {
                            continue;
                        }
                        if spec.conf.scope == "package" && emit(pick_top(Only::Set(same_pkg.unwrap_or(&none))), "same-package", &mut push) {
                            continue;
                        }
                        if emit(pick_top(Only::Set(&scope_files)), "imported-scope", &mut push) {
                            continue;
                        }
                        if spec.conf.scope == "global" {
                            // 첫 줄 #! 로만 읽는 실행 스크립트의 함수는 그 프로세스 안에서만 보인다(source 로 넣으면 위의 가져온 길로 닿는다) —
                            // 이름만 보는 추정의 과녁 · 후보로 삼지 않는다. 그러지 않으면 밖 명령 이름을 감싼 함수가 온 저장소의 그 명령을 끌어간다
                            let cands = match by_shebang {
                                Some(sh) => per_file(self.defs(fam, &key), Only::All, |d| d.file != fi && wanted(&d) && self.def(d).top() && !sh.runs_only(self.path(d.file)), |g| g[0], ENOUGH),
                                None => pick_top(Only::All),
                            };
                            emit(cands, "unique-global", &mut push);
                        }
                    }
                }
            }
            if spec.conf.prove.is_some() {
                spans.push(out.len());
                out = self.prove_rows(spec, fam, pi, part, &spans, &moved, out, fi, path);
            } else if typed_calls {
                spans.push(out.len());
                out = self.return_type_rows(spec, fam, &supers, part, &seen, &spans, out, fi, path, &hidden);
            } else if spec.conf.package_forms {
                spans.push(out.len());
                self.package_rows(spec, fam, pi, part, &spans, &mut out);
            }
        }
        out
    }

    /// package_forms: 꾸러미를 붙였는데 줄이 없는 부름(`p:f`) — 꾸러미 p 가 f 를 남의 꾸러미에서 가져와 내놓았으면 그 정의로. p 가 저장소의 꾸러미인데 길을 못 찾으면
    /// 그 이름의 하나뿐인 정의로 짐작한다(저장소에 없는 꾸러미의 것은 남의 것이라 잇지 않는다)
    fn package_rows(&self, spec: &Spec, fam: &'r Fam, pi: usize, part: &Part, spans: &[usize], out: &mut Vec<Row>) {
        let me = self.me();
        for (_, c) in part.calls.iter().enumerate().filter(|(ci, c)| c.typed && !c.not_a_call && spans[*ci] == spans[ci + 1]) {
            let Some(from) = c.recv.as_deref().map(|r| spec.key(r)).filter(|p| self.package(fam, p).is_some()) else { continue };
            let key = spec.key(&c.name);
            if part.defs.iter().any(|d| spec.key(&d.name) == key) && part.package.as_deref().is_some_and(|p| spec.key(p) == from) {
                continue;
            }
            let ok = |d: DefRef| self.def(d).kind().callable();
            let (mut left, mut been, mut found) = (vec![from.clone()], BTreeSet::new(), Vec::new());
            while let Some(p) = left.pop() {
                let Some(files) = self.package(fam, &p).filter(|_| been.len() < 64 && !been.contains(&p)) else { continue };
                let own = per_file(self.defs(fam, &key), Only::Set(&files), ok, |g| g[0], ENOUGH);
                been.insert(p.clone());
                if !own.is_empty() {
                    found.extend(own);
                    continue;
                }
                let forms: Vec<&(String, String, String)> = files.iter().flat_map(|&f| self.fields_of(f, if f == me { pi } else { 0 })).filter(|f| f.0 == p).collect();
                // 이름을 적어 가져온 것이 통째로 연 것보다 먼저다
                let named: Vec<String> = forms.iter().filter(|f| f.1 == key).map(|f| f.2.clone()).collect();
                left.extend(if named.is_empty() { forms.iter().filter(|f| f.1.is_empty()).map(|f| f.2.clone()).collect() } else { named });
            }
            let mut row = |d: DefRef, strategy: &'static str, grade: &'static str| {
                if d.file != me {
                    out.push(Row { from: self.path(me).into(), line: c.line, to: self.path(d.file).into(), name: c.name.clone(), kind: "call", defline: Some(self.def_line(d)), strategy, grade });
                }
            };
            match found[..] {
                [d] => row(d, "reexport", if c.unsure { "INFERRED" } else { "EXTRACTED" }),
                [] => {
                    if let [d] = per_file(self.defs(fam, &key), Only::All, |d| ok(d) && self.def(d).top(), |g| g[0], ENOUGH)[..] {
                        row(d, "unique-global", "INFERRED");
                    }
                }
                _ => {}
            }
        }
    }

    /// return-type: 부름 결과를 거치는 받는 쪽(`a.b().c()`)을 풀어 줄을 바꾼다.
    /// 앞 부름이 확정(EXTRACTED)으로 한 정의로 풀렸고 그 반환형이 정의 파일 안에서 저장소 안 타입 하나로 풀리면, 뒤 부름은 그 타입 안에 직접
    /// 정의된 메서드다(인자 수가 맞는 것이 하나일 때). 앞 부름이 또 이 길로 풀린 것이어도 이어 간다(`a.b().c().d()`).
    /// 이 길로 얻은 정의가 있으면 그 부름의 확정이 아닌 옛 줄(qualified-chain · unique-method · ambiguous …)은 뺀다. 이미 확정 줄이 있는데 이 길이
    /// 다른 정의로 가면(이 길이 틀렸거나 옛 줄이 틀렸다) 어느 쪽도 손대지 않고 이 길을 버린다.
    #[allow(clippy::too_many_arguments)]
    fn return_type_rows(&self, spec: &Spec, fam: &'r Fam, supers: &members::SuperMemo, part: &crate::extract::Part, seen: &[Vec<(DefRef, bool, &'static str)>], spans: &[usize], out: Vec<Row>, fi: u32, path: &str, hidden: &dyn Fn(u32) -> bool) -> Vec<Row> {
        let calls = &part.calls;
        let sure_grade = spec.grade("return-type") == "EXTRACTED";
        let mut memo: Vec<Option<Option<(DefRef, bool)>>> = vec![None; calls.len()];
        let mut found: Vec<Option<(DefRef, bool)>> = vec![None; calls.len()];
        for ci in 0..calls.len() {
            if calls[ci].recv_call.is_none() {
                continue;
            }
            found[ci] = self.hop(spec, fam, supers, calls, seen, &mut memo, ci, sure_grade, 0);
        }
        if found.iter().all(Option::is_none) {
            return out;
        }
        // 같은 줄의 다른 부름이 이미 같은 (줄, 과녁 파일, 이름)을 냈으면 더하지 않는다 — 표는 그 셋이 같은 줄을 하나로 줄이는데 남는 것은 방식 이름이
        // 앞선 쪽이라(Row 차례), 짐작인 이 길의 줄이 같은 줄의 확정 줄을 가릴 수 있다
        let mut at: HashMap<(u32, &str, &str), u32> = HashMap::new();
        for r in &out {
            *at.entry((r.line, r.to.as_str(), r.name.as_str())).or_default() += 1;
        }
        let mut next: Vec<Row> = Vec::with_capacity(out.len() + 8);
        next.extend(out[..spans[0]].iter().cloned());
        for (ci, c) in calls.iter().enumerate() {
            let old = &out[spans[ci]..spans[ci + 1]];
            let Some((m, sure)) = found[ci].filter(|(m, _)| m.file != fi && !hidden(m.file)) else {
                next.extend(old.iter().cloned());
                continue;
            };
            let have: Vec<DefRef> = seen[ci].iter().filter(|(_, x, _)| *x).map(|(d, _, _)| *d).collect();
            if !have.is_empty() {
                // 이미 확정 줄이 있다 — 같은 정의면 더할 것이 없고 다르면 이 길을 버린다
                next.extend(old.iter().cloned());
                continue;
            }
            let key = spec.key(&c.name);
            let d = self.body_of(spec, fam, &key, m, c.arity);
            let (to, name) = (self.path(d.file), c.name.replace(crate::extract::DOT, "."));
            let mine = old.iter().filter(|r| r.to == to && r.name == name).count() as u32;
            if d.file == fi || at.get(&(c.line, to, name.as_str())).copied().unwrap_or(0) > mine {
                next.extend(old.iter().cloned());
                continue;
            }
            next.extend(old.iter().filter(|r| r.grade == "EXTRACTED").cloned());
            // 반환형이 prove 를 쓰는 다른 언어의 정의에서 온 길(Java 가 Kotlin 정의를 부른 것)은 짐작에 둔다 — 겹이름 · 짝 선언(expect/actual)을 이 길은 가리지 못하고, 맞는지 잰 줄도 모자라다
            let mut link = calls[ci].recv_call;
            let mut other = false;
            while let Some(p) = link.map(|p| p as usize).filter(|&p| !other && p < calls.len()) {
                other = memo[p].flatten().is_some_and(|(x, _)| self.other(x.file).parts().nth(x.part as usize).is_some_and(|q| self.specs[q.lang()].conf.prove.is_some()));
                link = calls[p].recv_call;
            }
            let sure = sure && !other;
            // chain_clean: 변수 타입에서 시작한 길도 좁은 조건이면 방식 이름을 가른다(등급은 lang.json grades)
            let clean = !sure && !other && spec.conf.chain_clean && self.chain_clean(spec, fam, calls, seen, ci, fi, d);
            // 길의 뿌리가 같은 파일 메서드면 방식 이름을 가른다
            let mut root = ci;
            for _ in 0..12 {
                match calls[root].recv_call.map(|p| p as usize).filter(|&p| p < calls.len()) {
                    Some(p) => root = p,
                    None => break,
                }
            }
            let (strategy, grade) = if sure && seen[root].iter().any(|(_, _, st)| *st == "return-type-own") {
                ("return-type-own", spec.grade("return-type-own"))
            } else if sure {
                ("return-type", "EXTRACTED")
            } else if clean {
                ("return-type-var", spec.grade("return-type-var"))
            } else {
                ("return-type", "INFERRED")
            };
            next.push(Row { from: path.into(), line: c.line, to: to.into(), name, kind: "call", defline: Some(self.def_line(d)), strategy, grade });
        }
        next.extend(out[spans[calls.len()]..].iter().cloned());
        next
    }

    /// chain_clean: 부름 결과 길(ci 의 받는 쪽을 거슬러 올라가는 부름들)이 좁은 조건을 지키는가 — 뿌리 변수가 typed-var-strict 이고, 길의 모든 부름 이름이 이 파일(fi) 안에 정의가 없고
    /// (같은 이름이 안쪽 클래스에 있으면 컴파일러는 그쪽으로 풀 수 있다), 끝 정의 d 를 담은 타입의 위 부모(6 대)에 같은 이름이 없다
    /// (덮어쓴 것 · 타입으로만 갈리는 겹이름이면 어느 것인지 모른다).
    #[allow(clippy::too_many_arguments)]
    fn chain_clean(&self, spec: &Spec, fam: &'r Fam, calls: &[crate::extract::Call], seen: &[Vec<(DefRef, bool, &'static str)>], ci: usize, fi: u32, d: DefRef) -> bool {
        let mut at = Some(ci);
        let mut hops = 0;
        while let Some(i) = at {
            let key = spec.key(&calls[i].name);
            if self.defs_in_file(fam, &key, fi).any(|x| self.def(x).kind().callable()) {
                return false;
            }
            let up = calls[i].recv_call.map(|p| p as usize).filter(|&p| p < calls.len());
            // 뿌리 부름은 변수의 적어 둔 타입으로 푼 것이고 그 변수 이름을 정한 자리가 모두 타입을 적은 선언이어야 한다(typed-var-strict — 람다 매개변수 · 타입 없는 정함이 가리지 못한다)
            if up.is_none() && !seen[i].iter().any(|(_, x, st)| *x && *st == "typed-var-strict") {
                return false;
            }
            at = up;
            hops += 1;
            if hops > 12 {
                return false;
            }
        }
        let key = spec.key(&calls[ci].name);
        let owner = spec.key(self.def(d).container().rsplit('.').next().unwrap_or(""));
        let mut bases: Vec<String> = self.defs(fam, &owner).filter(|x| self.def(*x).kind().holds()).flat_map(|x| self.def(x).bases().iter().map(|b| spec.key(b))).collect();
        if spec.conf.class_first {
            // 끝 타입이 직접 적은 메서드는 인터페이스의 같은 이름 선언을 덮는다 — 겹치는지는 상위 클래스만 본다
            let ifaces: BTreeSet<String> = self.defs(fam, &owner).filter(|x| self.def(*x).kind().holds()).flat_map(|x| self.def(x).bases_full().iter().filter_map(|b| b.strip_prefix("iface:")).map(|b| spec.key(b.rsplit('.').next().unwrap_or(b)))).collect();
            bases.retain(|b| !ifaces.contains(b));
        }
        if bases.is_empty() {
            return true;
        }
        let up = self.ancestors(spec, fam, bases, 6);
        !self.defs_by_owners(fam, &key, &up).any(|x| self.def(x).kind().callable())
    }

    /// 부름 ci 가 가리키는 정의 — 받는 쪽이 부름 식이면 그 부름의 정의의 반환형 타입 안에서, 아니면 이 부름이 확정으로 한 정의로 풀렸을 때 그것.
    /// 둘째 값은 확정인가(EXTRACTED 로 낼 수 있는가)
    #[allow(clippy::too_many_arguments)]
    fn hop(&self, spec: &Spec, fam: &'r Fam, supers: &members::SuperMemo, calls: &[crate::extract::Call], seen: &[Vec<(DefRef, bool, &'static str)>], memo: &mut Vec<Option<Option<(DefRef, bool)>>>, ci: usize, sure_grade: bool, depth: u8) -> Option<(DefRef, bool)> {
        if let Some(m) = memo[ci] {
            return m;
        }
        let c = &calls[ci];
        let got = match c.recv_call.map(|p| p as usize) {
            // 변수의 적어 둔 타입으로 푼 것(typed-var)은 한 파일 안 같은 이름 변수가 범위를 가리지 못해 틀린 확정이 섞여 있다 — 그 길은 짐작으로만 잇는다
            None => match &seen[ci][..] {
                [(d, true, st)] if !c.new => Some((*d, !matches!(*st, "typed-var" | "typed-var-multi") && !(spec.conf.chain_clean && *st == "typed-var-strict"))),
                _ => None,
            },
            Some(p) if p < calls.len() && depth < 12 && !c.new => {
                memo[ci] = Some(None);
                let key = spec.key(&c.name);
                self.hop(spec, fam, supers, calls, seen, memo, p, sure_grade, depth + 1).and_then(|(prev, sure)| {
                    let ty = self.ret_type(spec, fam, prev, calls[p].arity)?;
                    let m = self.method_of(spec, fam, &key, ty, c.arity, Some(supers))?;
                    // 이 부름이 이미 다른 정의로 확정됐으면(이 길이나 그 줄이 틀렸다) 이 부름 뒤로 이어 가지 않는다
                    if seen[ci].iter().any(|(d, x, _)| *x && (d.file, d.part, d.def) != (m.file, m.part, m.def)) {
                        return None;
                    }
                    Some((m, sure && sure_grade))
                })
            }
            Some(_) => None,
        };
        memo[ci] = Some(got);
        got
    }

    /// 정의 d(메서드)의 반환형을 그 파일 안에서 푼 타입 정의 — 풀 수 없거나 여럿이면 None.
    /// 차례(Java): 감싼 클래스들의 멤버 타입(안쪽부터. 물려받은 멤버 타입이 가릴 수 있으면 멈춘다) → 가져온 한 타입(저장소 밖이면 멈춘다) →
    /// 같은 꾸러미의 맨 위 타입. a.b.* 로 연 꾸러미 · java.lang 은 풀지 않는다. 부름의 인자 수로 가려지는 겹이름이 반환형이 다르면 풀지 않는다.
    fn ret_type(&self, spec: &Spec, fam: &'r Fam, d: DefRef, arity: Option<u16>) -> Option<DefRef> {
        let def = self.def(d);
        let name = def.ret()?;
        let key = spec.key(name);
        let t = d.file;
        // 같은 클래스 안에서 인자 수가 맞는 같은 이름 정의의 반환형이 모두 같아야 한다(타입으로만 갈리는 겹이름은 어느 것인지 모른다)
        let dkey = spec.key(def.name());
        let same_ret = self.defs_in_file(fam, &dkey, t).all(|x| {
            let o = self.def(x);
            x.part != d.part || o.container() != def.container() || !matches!(o.kind(), Kind::Method | Kind::Function | Kind::Element) || arity_fit(o.arity(), arity) == 2 || o.ret() == def.ret()
        });
        if !same_ret {
            return None;
        }
        let shape = self.other(t);
        let part = shape.parts().nth(d.part as usize)?;
        let segs: Vec<String> = def.container().split('.').filter(|x| !x.is_empty()).map(|x| spec.key(x)).collect();
        let owner_of = |x: &DefRef| -> Vec<String> { self.def(*x).container().split('.').filter(|y| !y.is_empty()).map(|y| spec.key(y)).collect() };
        let holds = |x: &DefRef| self.def(*x).kind().holds();
        // 1) 이 파일의 타입: 감싼 클래스 안쪽부터, 담는 곳이 segs[..i] 인 같은 이름 타입
        let here: Vec<DefRef> = self.defs_in_file(fam, &key, t).filter(|x| x.part == d.part && holds(x)).collect();
        for i in (0..=segs.len()).rev() {
            let at: Vec<DefRef> = here.iter().copied().filter(|x| owner_of(x) == segs[..i]).collect();
            if at.is_empty() {
                continue;
            }
            if at.len() > 1 {
                return None;
            }
            // 더 안쪽 감싼 클래스의 부모가 같은 이름의 멤버 타입을 물려줄 수 있으면 어느 것인지 모른다
            for j in (i + 1)..=segs.len() {
                let inner: Vec<DefRef> = self.defs_in_file(fam, &segs[j - 1], t).filter(|x| x.part == d.part && holds(x) && owner_of(x) == segs[..j - 1]).collect();
                let bases: Vec<String> = inner.iter().flat_map(|x| self.def(*x).bases().iter().map(|b| spec.key(b))).collect();
                if bases.is_empty() {
                    continue;
                }
                let up = self.ancestors(spec, fam, bases, 6);
                if self.defs(fam, &key).any(|x| holds(&x) && owner_of(&x).last().is_some_and(|o| up.contains(o))) {
                    return None;
                }
            }
            return Some(at[0]);
        }
        // 2) 가져온 한 타입
        let msep = msep_of(&spec.conf.module);
        let res = self.res_of(t).get(d.part as usize)?;
        for (imp, r) in part.imports().zip(res) {
            if !imp.items().is_empty() || imp.alias().is_some() {
                continue;
            }
            let Some(m) = imp.module() else { continue };
            if mod_segs(m, &msep).last().map(|x| spec.key(x)).as_deref() != Some(key.as_str()) {
                continue;
            }
            if r.external || r.scope || r.targets.is_empty() {
                return None;
            }
            let files = self.nearest_copy(r.targets.clone(), self.path(t));
            let ds: Vec<DefRef> = self.defs(fam, &key).filter(|x| files.contains(&x.file) && holds(x)).collect();
            return (ds.len() == 1).then(|| ds[0]);
        }
        // 3) 같은 꾸러미의 맨 위 타입
        let pkg_key = part.package().map(|p| spec.key(p)).unwrap_or_else(|| format!("dir:{}", dir_of(self.path(t))));
        let same = self.package(fam, &pkg_key)?;
        let tops: Vec<DefRef> = self.defs(fam, &key).filter(|x| same.contains(&x.file) && holds(x) && self.def(*x).container().is_empty()).collect();
        let files: BTreeSet<u32> = tops.iter().map(|x| x.file).collect();
        let near = self.nearest_copy(files.into_iter().collect(), self.path(t));
        let ds: Vec<DefRef> = tops.into_iter().filter(|x| near.contains(&x.file)).collect();
        (ds.len() == 1).then(|| ds[0])
    }

    /// 타입 정의 ty 안에 직접 정의된 메서드 key — 인자 수가 맞는 것이 하나일 때만(부모에서 물려받은 것 · 겹이름이 여럿인 것은 풀지 않는다)
    /// memo 를 주면 class_first 언어에서는 부모에게 물려받은 것까지(상위 클래스 먼저)
    fn method_of(&self, spec: &Spec, fam: &'r Fam, key: &str, ty: DefRef, arity: Option<u16>, memo: Option<&members::SuperMemo>) -> Option<DefRef> {
        if let (true, Some(memo)) = (spec.conf.class_first, memo) {
            let ok = |x: &DefRef| matches!(self.def(*x).kind(), Kind::Method | Kind::Function | Kind::Element) && arity_fit(self.def(*x).arity(), arity) != 2;
            let w = self.member_walk(spec, fam, memo, &[ty], key, &ok, false, false);
            // 위(저장소 안 · 밖)의 겹이름 가운데 어느 것인지 모르면 고르지 않는다
            if w.mixed || w.unseen {
                return None;
            }
            if !w.found.is_empty() {
                return (w.found.len() == 1).then(|| w.found[0]);
            }
            if !w.open {
                return None;
            }
        }
        let tdef = self.def(ty);
        let mut owner: Vec<String> = tdef.container().split('.').filter(|y| !y.is_empty()).map(|y| spec.key(y)).collect();
        owner.push(spec.key(tdef.name()));
        let found: Vec<DefRef> = self
            .defs_in_file(fam, key, ty.file)
            .filter(|x| {
                let d = self.def(*x);
                x.part == ty.part && matches!(d.kind(), Kind::Method | Kind::Function | Kind::Element) && arity_fit(d.arity(), arity) != 2 && !d.bases_full().iter().any(|b| b == members::ANON_BODY) && d.container().split('.').filter(|y| !y.is_empty()).map(|y| spec.key(y)).eq(owner.iter().cloned())
            })
            .collect();
        (found.len() == 1).then(|| found[0])
    }
}

#[cfg(test)]
mod tests {
    use crate::spec;

    /// 요약(tables.rs)은 정의의 담는 곳 · 꾸러미 열쇠를 정의한 언어의 key 로 만든다 — 한 무리 안에서 큰 · 작은 글자 가림이 같아야 묻는 쪽 열쇠와 맞는다
    #[test]
    fn family_members_agree_on_case() {
        let specs = spec::load(None).unwrap();
        for a in &specs {
            for b in &specs {
                assert!(a.family() != b.family() || a.conf.case_insensitive == b.conf.case_insensitive, "{} 과 {} ({})", a.id, b.id, a.family());
            }
        }
    }
}
