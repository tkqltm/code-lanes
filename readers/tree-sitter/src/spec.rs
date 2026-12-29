//! 언어 설명 — queries/<언어>/ 의 lang.json(확장자 · 이름 찾는 법) · tags.scm(문법 질의) · fixture.txt(시험 자료).
//! 실행 파일에 박아 넣은 것을 쓰고, --queries <폴더>(또는 CODE_LANES_TSREAD_QUERIES)를 주면 그 폴더의 것을 읽는다(다시 빌드하지 않고 질의를 고쳐 볼 때).
//!
//! ## tags.scm 에 쓰는 이름표(capture)
//! 한 패턴에 "할 일" 이름표 하나와 그 부품 이름표를 단다. 모르는 이름표는 무시한다(`@_x` 꼴은 조건 걸기용).
//! - 정의: `@def.function` `@def.method` `@def.class` `@def.interface` `@def.module` `@def.type` `@def.macro` `@def.const` `@def.proto` `@def.element`
//!   (proto = 몸통 없는 선언: C 머리 파일 원형, Ada 명세, OCaml .mli …) + `@name`(이름 노드).
//!   이름이 `A::B::f` · `M.f` 꼴이면 마지막 조각이 이름이고 앞은 담는 곳(container)이 된다.
//! - 찾기에 나열할 정의: 정의 패턴에 `@listed` 를 더한다(`const` · `module` · `type` 종류에서만 뜻이 있다) — 함수 · 클래스가 아니어도 `find` 가 이름을 나열하는 자리
//!   (Lua `local function` · MATLAB 뒤 함수 · Clojure `def` 값 · TypeScript `type` · `enum` · Ada · OCaml 명세의 `module`). 부름 풀이는 그대로이고 `defs --ends` 표의 여덟째 칸으로만 나간다.
//!   몸 없는 선언(`@def.proto`)은 표시 없이도 나열된다.
//! - 값의 이름: `@def.value` — 맨 위 변수 · 상수 · 클래스 상수 · enum 원소 · 값 매크로. `@def.alias` — 부름의 과녁이 아닌 형 별칭. 부름 풀이는 이 둘을 보지 못한다(Part.listed_defs).
//!   `@def.value @listed` 는 어디에 적혀도 나열한다 — 함수 · 클래스 안인지 보지 않는다(C `#define` · enum 의 원소).
//!   `@def.value` 에 처음 값 노드 `@from` 을 함께 달면 그 값이 함수인지 본다(lang.json func_values): 함수 글이거나 함수 글을 받은 부름이면
//!   함수를 담은 이름이다 — 정의 표에 `function`(담는 곳이 있으면 `method`)과 여덟째 칸 `held` 로 나간다.
//!   `@def.held` — 값이 함수일 때만 정의다(객체의 열쇠 · `exports.f = wrap(…)`). 문장 몸(func_values.block) 안의 것은 지역 값이라 버린다.
//! - 담는 곳만: `@scope` + `@name` — 그 노드 안의 정의 · 부름이 이 이름 아래에 든다(Rust impl, Swift extension 같은 것). 자기는 정의가 아니다.
//! - 파일 이름공간: `@package` + `@name` — 파일 전체가 드는 꾸러미 · 이름공간(Java package, C# file-scoped namespace, Haskell module …).
//! - 가져오는 이름: `@bind` + `@name` — 별칭 없이 이 파일을 가져온 쪽이 받는 쪽으로 쓰는 이름(Go `package hcl` 절: 경로가 `…/hcl/v2` 여도 `hcl.F()`).
//!   `@package` 와 달리 꾸러미 열쇠 · 한정 이름에는 쓰지 않는다(Go 꾸러미 열쇠는 폴더다 — 다른 폴더의 `package main` 을 섞지 않게).
//! - 정의에 `@owner` 를 달면 그 글이 담는 곳이 된다(Go `func (r *Repo) Get()` 의 Repo — 노드 안에 들지 않은 메서드).
//! - 메서드 정의에 `@selfname` 을 달면 그 몸 안에서 그 이름을 받는 쪽으로 쓴 부름은 self 부름이 된다(Go 받는 쪽 변수 `r`).
//! - 정의에 `@base` 를 여럿 달면 부모 클래스 · 섞어 넣은 모듈 이름(받는 쪽 없는 부름을 부모에서 찾는다).
//! - 부름: `@call` + `@name`(부른 이름) [+ `@recv`(받는 쪽 · 한정어: `a.b.f()` 의 `a.b`, `A::f` 의 `A`)].
//!   받는 쪽이 값이 아니라 타입 · 꾸러미 이름인 자리(Verilog `pkg::f(x)` · PowerShell `[T]::M()`)는 `@recv.type` — 변수로 보지 않고
//!   가져온 이름 · 아는 클래스 · 꾸러미로만 찾는다(못 찾으면 멈춤). value_recv 언어에서도 이름 자리 한정어(`A::f`)처럼 다룬다.
//! - 만들기: `@new` + `@name`(타입 이름) [+ `@recv`] — `new Foo()`, `Foo.new`, `Foo{}` …
//! - 가져오기: `@import` + `@path`(파일 경로 글: 따옴표 · <> 는 떼어 냄) 또는 `@module`(모듈 이름) [+ `@alias`] [+ `@item` 여럿]
//!   [+ `@open`: 그 모듈 이름을 다 연다 — Go `import . "x"`, Java `import a.b.*` 의 `*` 노드 같은 것]
//!   [+ `@export`: 다시 내보내기다 — Dart `export 'src/x.dart';`. 이 파일을 연(open) 가져오기는 그 과녁까지 본다(이은 방식 reexport)]
//!   [+ `@tail`: 그 `@path` 는 앞을 모르는 글의 뒤 조각이다(셸 `"${DIR}x"` 의 x) — 읽지 않는 파일에는 잇지 않는다]
//!   [+ `@item.name`: 고른 이름을 바꿔 묶을 때(`from m import a as b`) 바꾸기 전 진짜 이름 a — `@item` 은 이 파일에서 쓰는 이름 b 그대로 둔다.
//!   한 매치에 `@item` 과 수가 같을 때만 짝짓는다. 모듈 안에서 그 이름을 다시 찾을 때(ModuleRule.item_target) · 고른 이름이 하위 모듈인 받는 쪽(`m.f()`)을 풀 때 쓴다].
//! - 변수 타입: `@var` + `@name`(변수 이름) + `@type`(타입 노드) — `Foo foo` · `foo: Foo` · `x = new Foo()` · `x = Foo()`.
//!   받는 쪽이 그 변수면 그 타입(과 부모)의 메서드로 찾는다(`typed-var`). 한 파일에서 같은 이름이 다른 타입이면 쓰지 않는다.
//! - 종류 조건: `(#kind? @x "a" "b")` · `(#not-kind? @x …)` · `(#in-kind? @x …)`(바로 위 노드의 종류) — 갈래 `[(a) (b)]` 가 많거나 바깥 노드에서
//!   시작해 느린 무늬에 쓴다(Compiled::kinds). 이 셋과 tree-sitter 가 아는 조건(`#eq?` · `#match?` · `#any-of?` 와 그 not) 밖의 것은 질의 오류다.
//! - 만든 값 대입: `@made` + `@name`(변수 이름 노드) + `@type`(만든 타입 노드) — `x = Foo()` · `const x = new Foo()`. 적어 둔 타입 없이 한 줄에서 변수가
//!   한 클래스의 값으로 만들어졌다는 것뿐이다. `@bound`(아래)가 그 변수 이름을 정하는 모든 자리를 적어야 쓸모가 있다. Conf.new_assign.
//! - 필드 타입: `@field` + `@name`(필드 이름 노드) + `@type`(타입 노드) — 클래스 안에서 `self.x = Foo()` · `this.x = new Foo()` · `x: Foo` · `private x: Foo` ·
//!   `constructor(private x: Foo)` 처럼 필드 x 의 타입이 한 클래스로 적힌 자리. `@field.bound` + `@name` 은 타입을 모르는 채 필드에 쓰는 모든 자리(`self.x = None` ·
//!   `self.x += 1` · `for self.x in …`)다. 필드(둘러싼 가장 안쪽 클래스, 이름)마다 쓰는 자리가 모두 같은 타입을 적었을 때만 그 필드의 타입이 있다. Conf.field_types.
//! - 이름을 정하는 자리: `@bound` + `@name`(이름 노드) — 매개변수 · `for` 변수 · `with … as` · `except … as` · 구조 풀기 · 다시 대입처럼 변수 이름을
//!   정하는 모든 자리(만든 값 대입도 함께 적는다). 부름을 둘러싼 가장 안쪽 함수 안(어느 함수도 아니면 파일 맨 위)에서 그 이름을 정한 자리가
//!   모두 같은 타입으로 만든 값 대입일 때만 그 변수를 그 타입으로 본다. 정한 자리를 하나라도 놓치면 틀린 선이 되니 모르는 꼴은 넉넉히 적는다.
//! - `@bound.file`: `@bound` 와 같되 그 이름을 파일 어디에선가 정하는 자리다(Python `global x` · `nonlocal x`, JS 의 선언 없는 `x = …` — 바깥 변수에 쓴다).
//!   그 이름은 어느 부름에서도 만든 값 대입으로 보지 않는다.
//! - 값 이름: `@value` + `@name`(이름 노드) — 매개변수 · 받는 쪽 변수 · `x :=` · `var x` · range 변수처럼 값을 정하는 이름(타입은 몰라도 된다).
//!   이름을 둘러싼 가장 안쪽 함수 · 메서드 정의 안에서만 값이고, 어느 정의 안에도 없으면(꾸러미 변수 · 맨 위 함수 literal 의 매개변수) 그 파일 전체에서 값이다.
//!   Conf.qual_var 가 켜진 언어에서 받는 쪽 이름이 이런 값이면 아는 이름 길(qualified)로 찾은 곳을 짐작으로 낸다.
//! - 타입으로 증명하기(lang.json prove, resolve/prove.rs) — 받는 쪽의 타입을 적어 둔 것만 따라가 확정하는 길이 쓰는 이름표:
//!   `@local` + `@name`: 지역 변수 · 매개변수를 정하는 모든 자리. 적은 타입이 있으면 `@type`, 처음 값이 있으면 `@from`(그 값 식 노드). 셋 다 없으면 모르는 타입이고,
//!   `@name` 도 없으면 그 노드 안의 이름 모두를 모르는 것으로 둔다(구조 풀기 · 패턴). 정하는 자리를 놓치면 바깥 것으로 보아 틀린 선이 된다 — 넉넉히 적는다.
//!   `@member` + `@name` [+ `@type` | `@from`]: 클래스의 필드 · 속성. `@tparam`: 타입 매개변수 이름(이 파일에서 그 이름은 타입으로 풀지 않는다).
//!   `@blur`: 받는 쪽 없는 이름 · self 의 뜻이 바뀌었을 수 있는 몸(받는 쪽 있는 람다 · 익명 클래스 몸), `@blur.not`: 그 가운데 그렇지 않은 것.
//!   정의의 반환형은 `@ret`, 인자 수는 `@args` · `@arg` 를 함께 쓴다(겹이름을 가른다).
//!   Conf.self_scoped 언어(JS · TS)는 prove 없이도 `@blur` 를 쓴다 — 그 안의 `this` 는 둘러싼 클래스의 것이 아닐 수 있다.
//! - 전역 이름: `@global` + `@name` — `window.utils = …`. 안 가져오고 안 정한 이름 `utils` 가 무엇인지 아는 근거로 쓴다(Conf.qual_proof).
//! - 부름이 아닌 자리: `@nocall` — 그 노드 안에서 잡힌 부름 꼴에 표시를 한다(Elixir `@spec f(x)` 같은 타입 선언 · 속성 이름 `@doc`).
//!   표시를 보는 것은 같은 파일 부름(local.rs)뿐이다 — sites 는 그대로. 정의의 이름 노드를 잡은 부름(머리)은 질의 없이도 표시된다.
//! - 곧바로 펼치는 자리: `@eager` — 그 노드 안에서 잡힌 부름 꼴에 표시를 한다(Makefile `X := $(Y)` · `ifneq ($(shell $(CC)…` 처럼 읽는 그 자리에서 값이
//!   정해지는 자리). lang.json `include_order` 가 켜진 언어에서, 이 표시가 있는 변수 쓰기가 가져오기(include) 줄보다 앞에 있으면 그 가져오기로
//!   닿는 파일의 정의에는 확정으로 잇지 않는다. `@name` 을 함께 달면(`X += $(Y)`) 그 이름을 앞 줄에서 `:=` · `::=` 로 먼저 정한 파일일 때만
//!   곧바로 펼친다(`+=` 는 바로 앞 정의가 `:=` 일 때만 곧바로 펼치고, `=` · `!=` · 정의 없음이면 나중에 펼친다). 앞 줄은 문법 노드가 아니라 글로 본다 —
//!   문법이 레시피 줄로 읽는 탭으로 시작한 대입(`ifeq` 안)도 센다.
//! - 부름이라고 단정할 수 없는 자리: `@unsure` — 그 노드 안에서 잡힌 부름 꼴은 줄은 내되 확정(EXTRACTED)하지 않고 짐작(INFERRED)으로 낸다
//!   (Macaulay2 `f X := …` 의 f — 부르는 자리가 아니라 그 함수에 메서드를 더하는 자리다. 이어 가는 곳은 맞으나 호출 위치로 세면 틀린다).
//!   AMBIGUOUS 처럼 이미 낮은 등급은 그대로다.
//! - 같은 이름의 다른 짝: `@twin` — 같은 질의 안에서 만들기(C# `new Foo<T>()` 의 타입 노드) 또는 정의(C# `class Foo<T>` 의 타입 매개변수 목록 · Scala `object Foo`)에 단다.
//!   Call.twin · Def.twin 이 된다. `Foo` 와 `Foo<T>` 는 다른 타입이고 `object Foo` 는 `new Foo` 가 닿는 클래스가 아니다 — lang.json new_scoped_unique 가 부름과 짝 표시가 같은 정의만 센다.
//! - 끼워 넣은 다른 언어: `@embed.<언어 id>` — 그 노드 글을 그 언어로 읽는다(줄 번호는 이어진다). 예: HTML 의 script 를 `@embed.javascript`.
//! - 인자 수(arity) — 같은 파일의 같은 이름 정의 가운데 고르는 데 쓴다. 정의 · 부름 패턴에 함께 단다. 한 담는 곳 안의 겹이름은 수를 아는 언어면
//!   언제나 수로 고르고(받는 것이 하나도 없으면 확정하지 않는다), lang.json `overload` 가 참이면 담는 곳이 달라도 수가 맞는 것을 먼저 본다.
//!   `@args`: 매개변수 · 인자 목록 노드 — 이름 있는 자식 수를 센다(주석 · 그 패턴의 @name 노드는 빼고, `arity.kinds` 가 있으면 그 종류만).
//!   `@arg`: 하나 더(Elixir `a |> f(b)` 의 a, Kotlin 뒤따르는 람다). `@arity`: 글이 곧 수(Erlang `fun f/2`, Elixir `&f/2`).
//!   하나도 안 달면 모른다(고를 때 중립). 수량자(`(x)* @arg`)로 하나씩 세지 않는다 — 부분 일치가 따로 나와 수가 틀린다.
//!
//! tree-sitter 는 노드(step) 하나에 이름표를 3개까지만 단다 — 넷째부터는 오류 없이 버려진다(query.c MAX_STEP_CAPTURE_COUNT).
//! `( … ) @x` 묶음 뒤 이름표는 묶음 첫 노드에, `[ … ] @x` 뒤 이름표는 갈래마다 첫 노드에 붙는다. `capture_overflow` 가 찾아 check · langs 에 알린다.

use crate::matcher::Matcher;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;
use tree_sitter::{Language, Query, QueryMatch, QueryPredicateArg};

/// lang.json
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Conf {
    /// grammars.rs 의 문법 이름
    pub grammar: String,
    /// 서로 이름을 찾아 주는 언어 무리(c · jvm · dotnet · js …). 비면 언어 id.
    pub family: String,
    /// 맡는 확장자(점 포함, 작은 글자로 견준다)
    pub exts: Vec<String>,
    /// 맡는 파일 이름(Rakefile · Gemfile …)
    pub names: Vec<String>,
    /// 같은 확장자를 여러 언어가 맡을 때 파일 앞 8KB 에 이 글 가운데 하나가 있어야 맡는다(비면 늘 맡음)
    pub sniff: Vec<String>,
    /// 이 확장자는 이 언어 하나만 맡아도 sniff 를 본다 — 문법 읽개에 없는 다른 언어가 같은 확장자를 쓸 때
    /// (Verilog .v · .vh ↔ Coq, Pascal .pp ↔ Puppet · Pollen). 그래서 sniff 글은 그 언어 파일에 늘 있는 낱말이어야 한다
    /// (Verilog module · endmodule · `define, Pascal unit · program · library · begin).
    pub sniff_alone: Vec<String>,
    /// 같은 확장자에서 높은 쪽이 먼저(sniff 를 지나간 것 가운데)
    pub priority: i32,
    /// 자기 자신을 가리키는 받는 쪽(self · this · super …)
    pub self_names: Vec<String>,
    /// 한정어를 나누는 글(비면 . :: -> :)
    pub seps: Vec<String>,
    /// 이름 글자인 기호 — 떼거나 나누지 않는다(Ruby · Elixir `?!` · Lisp `<>*!?` · R `.`)
    pub ident: String,
    /// 가져오지 않고 보이는 범위: file(가져온 것만) · package(같은 꾸러미 · 폴더) · global(저장소 전체)
    pub scope: String,
    /// 받는 쪽 없는 부름이 무엇을 부르나: any(가져온 함수 · 같은 꾸러미 함수도) · self(자기 클래스와 부모 것만 — Java · C#)
    /// · both(자기 클래스 · 부모를 먼저 보고, 없으면 가져온 · 같은 꾸러미 함수 — C++ · Swift · Kotlin 처럼 this 를 빼고 쓰는 언어)
    pub bare: String,
    /// 고른 이름 없는 가져오기(`#include "a.h"` · Haskell `import M` · Ruby `require`)가 그 파일의 이름을 다 여는가.
    /// 거짓이면(Python `import m` · JS · Go) 받는 쪽 없는 부름을 그 파일에서 찾지 않는다. `@item` 이 "*" 이면 늘 연다.
    pub open_import: bool,
    /// 부품 파일(Vue · Svelte · Astro) — 화면 글의 식(`@page.*`)과 부품 태그(`@call`)를 읽을 언어. 비면 부품 파일이 아니다
    pub page_lang: String,
    /// 화면 글에 이름을 빌려주는 스크립트의 노드 종류(`@embed.*` 로 잡힌 것 가운데) — Astro 의 `<script>` 는 따로 도는 모듈이라 앞머리만이다
    pub page_scripts: Vec<String>,
    /// 스크립트의 여는 태그에 이 속성이 있어야 화면 글의 식이 가져온 이름을 본다(Vue `<script setup>` — 없으면 식의 이름은 부품이 내놓은 것이다). 부품 태그는
    /// 그래도 가져온 부품으로 읽는다(`components: { Card }`). 비면 늘 본다
    pub page_setup: String,
    /// 가져온 이름 앞에 붙여 그 값을 읽는 글자(Svelte 스토어 — `import { t }` 를 `$t('x')` 로 부른다). 가져온 이름일 때만 뗀다
    pub page_sigil: String,
    /// 그 글자로 시작해도 언어가 준 이름인 것(Svelte `$state` · `$props` …) — 떼지 않는다
    pub page_runes: Vec<String>,
    /// 모듈이 내보낸 이름을 ECMAScript 의 차례로 따라가는가(JS 무리) — 제 정의 → 골라 내보낸 것(바꾼 이름까지) → `export *`(Repo::es_export)
    pub es_exports: bool,
    /// 경로 가져오기가 그 파일이 가져온 것도 보이게 하는가(C 머리 파일)
    pub transitive: bool,
    /// 고른 이름 · 별칭 없는 경로 가져오기가 경로 끝 이름을 받는 쪽 이름으로 묶는가(Odin `import "../util"` → `util.f()`)
    pub path_alias: bool,
    /// 타입 · 클래스 안 정의도 받는 쪽 없이 부르는 이름이다(Haskell 레코드 필드 · 타입 클래스 메서드)
    pub flat: bool,
    /// 모듈 안 함수는 섞어 넣을(include) 메서드다 — 받는 쪽 없는 부름이 가져오기만으로 닿지 않는다(Ruby · Crystal). 모듈 안 클래스는 그대로 닿는다.
    pub mixin: bool,
    /// 받는 쪽 노드(@recv)는 값이지 모듈 · 타입 이름이 아니다 — `.` · `->` 와 `::` 가 다른 언어(Rust · C++ · PHP)
    pub value_recv: bool,
    /// `my $x = Foo::Bar->new(…)` — 변수에 넣은 것이 모두 한 꾸러미의 new 면 그 꾸러미 이름 전체로 메서드를 찾는다(typed-var-strict, Perl)
    pub new_vars: bool,
    /// value_recv 인 언어에서, 타입을 모르는 변수가 가져온 · 아는 클래스와 이름이 같으면(`$Document->find` · PPI::Document) 그 클래스의 것으로
    /// 짐작한다(qualified-var). 확정은 아니다 — 이름이 같을 뿐이다
    pub value_name: bool,
    /// 이름의 큰 · 작은 글자를 가리지 않는다(Pascal · Ada · Fortran …)
    pub case_insensitive: bool,
    /// 이 언어 파일 안 HTML 조각의 노드 종류(PHP `text`). 정의 목록(defs)은 그 조각만 남긴 글(나머지는 빈칸, 줄 바꿈은 그대로)을
    /// HTML 로 다시 읽어 <script> 안 함수도 낸다 — 조각 사이에 끼운 PHP 를 지운 채 읽으므로 나뉜 <script> 도 한 덩이다. 쓰임 표(sites)는 읽지 않는다.
    pub html_text: String,
    /// 이름 자리 한정어(`A::f` 의 A — @recv 가 아닌 것)는 변수가 아니다: 같은 이름 변수 · 매개변수의 타입(typed-var)으로 찾지 않는다
    /// (C++ `new log::Writer()` 가 매개변수 `Logger* log` 때문에 Logger 에서 찾다 멈추지 않게). `@recv.type` 받는 쪽은 이 손잡이 없이도 늘 그렇다.
    pub qual_type: bool,
    /// qual_type 에 더해, 이름 자리 한정어가 아는 담는 곳 · 꾸러미가 아니면 `unique-method` 로 가지 않고 멈춘다
    /// (C++ `fmt::format` · `testing::get` 이 저장소의 같은 이름 메서드로 가지 않게 — 작은 글자 typedef 타입 `x128::zeros()` 도 멈춘다).
    pub qual_stop: bool,
    /// 받는 쪽이 값인 부름(`unique-method` · `imported-method` · self 부름의 마지막 길)은 클래스 · 타입 안 메서드만 과녁으로 —
    /// 이름공간 · 모듈 안 자유 함수(Def.top)는 아니다(C++ `v.size()` 가 저장소의 `ns::size` 로 가지 않게)
    pub class_methods: bool,
    /// 부모 클래스를 이 파일 클래스들이 아니라 부름을 둘러싼 클래스(owner)의 정의에서 찾는다 — 그 클래스가 다른 파일(머리 파일 · 다른 unit)에 정의돼도.
    /// owner 가 없으면 지금처럼 이 파일 클래스들의 부모.
    pub owner_parents: bool,
    /// 저장소 밖 클래스에 메서드를 덧붙일 수 있는 언어(Objective-C 카테고리) — 받는 쪽 타입이 저장소 밖이어도 그 이름을 덧붙인 것이 있으면 짐작으로 잇는다.
    /// 그 타입에 덧붙인 것이 없으면 다른 밖 타입에 덧붙인 것 모두(NSMutableString 변수로 NSString 에 덧붙인 것을 부를 수 있다)
    pub added_methods: bool,
    /// 부모 것을 부르는 받는 쪽(Perl `SUPER` · Pascal `inherited`) — self_names 에도 들어 있어야 self 부름 길로 온다. 이 파일에 같은 이름 정의가 있어도(덮어쓴 메서드 안)
    /// 멈추지 않고 자기 타입을 건너뛰어 부모에서만 찾는다(못 찾으면 멈춤).
    pub super_names: Vec<String>,
    /// 받는 쪽 변수 타입을 이 파일에서 모르면 같은 폴더 · 같은 줄기의 넣은 파일(`db_impl.cc` ↔ `db_impl.h`)의 변수 타입에서 찾는다(C++ 멤버 필드)
    pub header_vars: bool,
    /// 받는 쪽이 가져온 이름(alias)이나 아는 클래스(qualified)인데 그 안에 메서드가 없으면 그 클래스의 부모(3 대까지)에서 찾는다
    /// (`alias-parent` · `qualified-parent`, INFERRED). Perl `Foo::Bar->m` 의 m 이 부모에만 있을 때.
    /// @base 에 부모 클래스와 섞어 넣은 모듈이 함께 있는 언어는 켜지 않는다 — Ruby `Foo.bar` 는 include 한 모듈의 인스턴스 메서드로 가서
    /// (12-10 rack: `Request.forwarded_priority` 8 줄이 모두 Helpers 의 인스턴스 메서드로, 맞는 것은 `class << self` 속성).
    pub parent_recv: bool,
    /// 아는 이름 길(`qualified`)은 과녁 정의가 이 파일에 보일 때만 잇는다 — 받는 쪽 이름이 저장소 어딘가의 같은 이름
    /// 클래스 · 타입이라는 것만으로는 잇지 않는다(Pascal `TStopwatch.StartNew` 가 uses 하지 않은 unit 의 같은 이름 record 로,
    /// Go `body.PartialContent` 의 변수 body 가 다른 꾸러미의 body 타입으로 가지 않게).
    /// 보이는 파일: 이 파일 · 같은 꾸러미(scope=package) · 연 가져오기(uses · import . · using · `*`) · 받는 쪽 첫 · 끝 조각을 고른 이름으로 가져온 파일.
    /// 받는 쪽이 여러 조각(`x.F` · `a.b.T`)이거나 self 를 뗀 필드(`self.F`)면 가져오기가 가리킨 파일 모두(별칭 가져오기 포함)도 — 필드의 타입은 이름 없이도 닿으니 넓게 본다.
    /// 보이는 파일이 같은 이름 타입을 그 이름 그대로 다시 적었으면(Pascal `TFoo = Unit.TFoo;` — 부모가 자기 이름인 타입) 그 파일이 가져온 파일도 한 번 건너 본다.
    /// 그 이름의 담는 정의가 보이는 파일에 하나도 없으면 아는 이름이 아니라 변수로 보고 아래 길(unique-method …)로 간다 —
    /// 받는 쪽이 꾸러미 · 이름공간 이름과 같으면 변수여도 아래로 가지 않고 멈춘다 — 이름만 보고 꾸러미인지 변수인지는 가리지 않는다
    /// (Pascal `Exception.Create` 가 unit Horse.Exception 의 꼬리와 같을 때).
    /// 저장소 어디서나 모듈 이름이 보이는 언어(Ruby 자동 로딩 · Elixir · Erlang)는 켜지 않는다.
    pub qual_visible: bool,
    /// 아는 이름 길에서 받는 쪽이 값을 거치면(여러 조각 `a.B.f()` · self 를 뗀 필드 `r.B.f()` 의 B · 부름 결과 `x.B().f()`)
    /// 찾은 곳을 `qualified-chain`(INFERRED)으로 낸다 — 꼬리 이름 B 가 어떤 타입 이름과 같다는 것뿐이지 B 의 타입을 안 것이 아니다
    /// (12-11 Go 표준 라이브러리: `ln.Addr().String()` 이 net/netip 의 Addr 로, `v.Type().Elem()` 이 internal/abi 의 Type 으로 갔다).
    /// 받는 쪽 이름 하나(`T.f` · 보이는 타입과 같은 이름)는 그대로 `qualified`. 보이는 파일 규칙(qual_visible · private_files)은 두 방식에 같다.
    /// Go 만 켠다 — Go 는 받는 쪽 첫 조각이 가져온 꾸러미면 가져온 이름 길(alias)로 먼저 가므로 여기 오는 여러 조각은 늘 값을 거친다.
    /// 여러 조각이 unit · 이름공간 이름인 언어는 켜지 않는다(Pascal `Horse.Mime.THorseMimeTypes.GetFileType` · proto `a.b.T` · Ruby `A::B.f`) —
    /// 12-11 표본 75 저장소에서 모든 언어에 켜 보니 Java 맞음 179 · Python 맞음 7 줄을 잃고 없앤 틀린 줄은 0 이었다.
    pub qual_chain: bool,
    /// 아는 이름 길에서 받는 쪽 이름(첫 조각)이 값 이름(`@value`)이면 — 부름을 둘러싼 함수 · 메서드 안에서 정한 이름이거나
    /// 이 파일 맨 위의 값(꾸러미 변수 · 상수) — 찾은 곳을 `qualified-var`(INFERRED)로 낸다.
    /// 변수 이름이 보이는 타입 이름과 같다는 것뿐이지 변수의 타입을 안 것이 아니다(12-11 go.opencensus.io trace:
    /// `func endSpan(span *Span) { span.End() }` 이 소문자 타입 span 의 End 로 — qualified 39 줄 가운데 38 줄이 틀림, 타입 검사로 채점).
    /// 함수 안 이름은 그 함수 전체에서 값으로 본다(블록 · 선언 앞뒤 · 안쪽 함수 literal 을 가리지 않음 — 덜 그리는 쪽). Go 에서 같은 꾸러미의
    /// 꾸러미 변수와 타입은 같은 이름일 수 없으니, 값 이름이 아닌 받는 쪽 이름 하나(`T.M(x)` 메서드 식)는 그대로 `qualified`.
    /// 같은 꾸러미 다른 파일의 꾸러미 변수는 보지 않는다 — 빌드 태그로 갈린 파일끼리만 타입과 이름이 겹칠 수 있고, 12-11 잰 Go 13 저장소에서
    /// 그것으로 더 내려갈 줄은 0 이었다(그 표를 만드는 데 표준 라이브러리 읽기 최대 메모리가 약 45MB 늘었다).
    /// 이 넓은 범위는 가져온 이름 길(alias)에는 쓰지 않는다 — 함수 뒤쪽 블록의 `time := …` 이 앞의 꾸러미 부름 `time.Now()` 까지 가린다
    /// (표준 라이브러리에서 이 범위에 걸리는 alias 줄이 205, 그 가운데 cmd/compile/internal/ssa/compile.go:96 같은 꾸러미 부름이 섞임).
    /// Go 만 켠다(@value 를 적은 언어도 Go 뿐이다).
    pub qual_var: bool,
    /// 남이 가져올 수 없는 파일의 이름 꼬리(Go `_test.go` — package x_test 든 x 든 다른 꾸러미에서는 보이지 않는다).
    /// 아는 이름 길(qual_visible)에서 다른 꾸러미의 이런 파일은 과녁이 되지 않는다. 같은 꾸러미의 이런 파일은 이 파일도 이런 파일일 때만 본다.
    pub private_files: Vec<String>,
    /// 선언만 적힌 파일의 이름 꼬리(TS `.d.ts`) — 도는 코드는 다른 데 있다(옆의 .js · 밖 꾸러미). 가져오기의 차례(PathRule.decl_exts)가 본다.
    pub decl_files: Vec<String>,
    /// 아는 이름 길에서 받는 쪽이 정말 그 담는 곳이라는 근거가 있을 때만 `qualified` 로 확정한다(JS · TS): 담는 곳이 받는 쪽 조각 그대로이고, 받는 쪽의 첫 이름이
    /// (1) 고른 이름으로 가져온 것이며 그 가져오기(다시 내보내기까지)가 과녁 파일에 닿거나, (2) 이 파일이 어디서도 정하지 않은 전역 이름이고 그 이름을 내놓은
    /// 파일(`@global` · 모듈이 아닌 스크립트)에서 과녁에 닿을 때. 매개변수 · 지역 변수가 그 이름을 묶었거나(Call.local) 값을 거치면(`res.headers.get()` 의 headers)
    /// 이름만 같은 것이라 `qualified-var` · `qualified-chain`(INFERRED)으로 낸다 — 이 언어의 객체 이름(`headers` · `Model`)은 저장소 어디에나 있어,
    /// 근거 없이 이으면 시험 파일의 흉내 객체로도 간다.
    pub qual_proof: bool,
    /// `this` 가 둘러싼 클래스의 것이 아닐 수 있는 몸(`@blur` — function · 객체의 메서드 · 이름 없는 클래스) 안이거나 어느 클래스 안도 아니면
    /// self 로 시작하는 부름을 확정하지 않는다(JS · TS). 화살표 함수는 바깥의 this 를 그대로 쓰니 넘어간다.
    pub self_scoped: bool,
    /// 가져온 이름이 그 파일의 타입이면(`use a::Foo` 뒤 `Foo::new()`) 부름 f 는 그 타입 안의 것만 잇는다 — 파일의 아무 f 나 고르지 않는다(Rust).
    /// 타입 별칭(`type Range = Match`)은 안에 메서드가 없어 짐작(alias-file)으로만 간다.
    pub typed_items: bool,
    /// 받는 쪽 한정어에서 큰 글자 조각(object · 타입) 바로 뒤의 작은 글자 조각은 그 object 의 값(val · def)이다 —
    /// Scala `Decoder.resultInstance.map2(…)` 의 map2 는 resultInstance 의 타입(cats Monad) 것이지 Decoder 파일의 같은 이름이 아니다.
    /// 그런 부름은 가져온 이름(alias) · 아는 이름(qualified) 길로 찾은 곳을 EXTRACTED 로 내지 않고 `value-member`(INFERRED)로 낸다
    /// (값이 그 object 의 타입이면 맞는 짐작이다 — `Printer.noSpaces.print`).
    /// 그 조각이 앞 조각 안에 정의된 object(담는 정의)면 값이 아니라 그대로다. `X.f` · `X.Inner.f` 는 바뀌지 않는다.
    pub member_values: bool,
    /// 받는 쪽이 가져온 모듈 뒤에 그 안의 모듈 이름을 더 적으면(Agda `Base.◇.reindex` · `open … using (module Join)` 뒤 `Join.join` ·
    /// `using (Poset)` 뒤 `Poset.Carrier`) 그 모듈 · record · data 안의 정의만 잇는다(`alias`). 그런 것이 없으면 파일까지만
    /// (`alias-file`, INFERRED) — 파일의 같은 이름 첫 정의로 가면 다른 모듈의 것이다(agda-stdlib: `◇.reindex` 가 `□` 의 reindex 로).
    /// 정의가 든 모듈 자리는 문법의 담는 곳이 아니라 들여쓰기로 센다(extract::layout_paths) — Agda 문법은 매개변수 있는 모듈의 몸을 담지 못한다.
    pub member_path: bool,
    /// 이름 끝의 `<` `>` 도 이름인 언어(Elisp `magit-git-version<` 와 `magit-git-version` 은 다른 함수) — ident 에 적은 글자를
    /// 정의 · 부름 이름의 끝에서 떼지 않는다. 거짓(기본)이면 예전대로 뗀다.
    pub keep_ends: bool,
    /// 가져오며 바꾼 타입 이름(`import a.Item as Entry` · `using R = X.Repo;`)을 진짜 이름(Item · Repo)으로 본다 —
    /// `Entry x; x.m()` 은 typed-var, `new Entry()` 는 Item 의 정의로.
    pub alias_types: bool,
    /// 파일이 곧 타입(Zig `Foo.zig` · GDScript 스크립트): 가져온 이름이 파일 하나를 가리키면 그 이름을 변수 타입으로 쓸 수 있다 —
    /// 그 파일 맨 위 정의(담는 곳 없음, 또는 파일 전체를 덮는 클래스 안)가 메서드(`typed-var`).
    pub file_class: bool,
    /// @base 글이 따옴표로 시작하면 따옴표를 뗀다(Perl `use parent 'Foo::Bar'` — 문법에 안쪽 노드가 없다)
    pub base_unquote: bool,
    /// 같은 파일에 같은 이름 정의가 여럿이면(덮어쓰기 · 절 · 같은 이름 클래스) 부름에 맞는 것을 고른다:
    /// 인자 수가 맞는 것(@args · @arg · @arity) → 부를 수 있는 종류(함수 · 메서드 · 매크로, 만들기면 클래스 · 타입) → 클래스 밖 → 앞 줄.
    /// 고르는 차례만 바꾸고 과녁 파일은 그대로다. 거짓(기본)이면 예전대로 파일마다 첫 정의(받는 쪽 없는 부름은 클래스 밖 것 먼저).
    pub overload: bool,
    /// 매개변수 타입만 다른 겹쳐 쓰기가 있는 언어(Apex) — 타입은 읽지 않으므로, 고른 정의와 같은 파일 · 같은 담는 곳에 이름이 같고
    /// 인자 수로 못 가르는 정의가 더 있으면 어느 것인지 모른다.
    pub typed_overload: bool,
    /// overload 로 고를 때 인자 수가 맞는 몸통 없는 선언(proto)을 몸과 같은 차례로 본다 — 인자 수가 맞는 것끼리는 앞 줄이 먼저
    /// (Ada 명세는 공개 선언이 private 보다 앞). 인자 수가 안 맞는 선언은 예전대로 몸 뒤다.
    /// 거짓(기본)이면 몸이 선언보다 먼저라, 명세 private 쪽의 다른 겹이름 식 함수(`function Set (This : Wrapper) … is (…)`)가
    /// 인자 수만 같으면 공개 선언(`function Set (Text : String)`)을 밀어낸다. 인자 수로는 같은 수 겹이름의 어느 것인지 모르니 선언을 앞세운다.
    /// 받는 쪽이 값인 부름(unique-method)의 메서드 고르기에는 쓰지 않는다(선언이 뽑히면 그 파일의 메서드가 빠진다).
    pub overload_decl: bool,
    /// 선언만 보고 고른 부름은 확정하지 않는다(EXTRACTED → INFERRED). [선언 확장자, 몸 확장자] — Ada `[".ads", ".adb"]`. 없으면 끔.
    /// 선언만인 것은 둘이다 — 바꿔 부르는 선언(`@renaming`, Ada `renames`: 그 일은 다른 것이 한다. 제 파일에서 끝낸 이름 `@renamed` 를
    /// 바꿔 부른 것은 그 파일이 맞다), 몸이 짝 몸 파일에 있는데
    /// 어느 것인지 못 골라 남은 몸통 없는 선언(proto). 몸이 어디에도 없는 선언(Ada `pragma Import` · 추상 부프로그램)과 명세 안에서
    /// 끝낸 선언은 그 파일이 정의라 그대로다
    pub decl_unsure: Option<(String, String)>,
    /// 인자 수 세는 법(overload · arity_walk 와 함께)
    pub arity: ArityRule,
    /// 타입 · 부모 클래스로 걸어 올라가며 메서드를 찾을 때(typed-var · inherited · 부모 대 걷기) 부름 인자 수와 매개변수 수가
    /// 확실히 안 맞는 겹이름 정의는 후보에서 뺀다 — 그 대에 맞는 것이 없으면 위 대로 간다
    /// (Java `orderDao.get(id)` 는 OrderDao 의 get(a, b, c) 가 아니라 부모 ReadDao 의 get(id)). 한쪽 수를 모르면 맞는 것으로 친다.
    /// 받는 쪽 없는 부름(inherited)은 3 대 안의 같은 이름이 모두 안 맞아 빠졌을 때만 6 대까지 더 올라가 본다.
    /// @args 를 달아야 쓸모가 있다. overload 와 달리 과녁 파일이 바뀐다.
    pub arity_walk: bool,
    /// 고른 정의와 부름의 인자 수가 확실히 안 맞으면(둘 다 알고 범위 밖) 확정하지 않고 짐작(INFERRED)으로 낸다 — 이름이 같아도 인자 수가 다르면
    /// 다른 것인 언어(Clingo `link(X,Y,1)` 은 `link/2` 가 아니다). 줄은 그대로 낸다. @args 를 달아야 쓸모가 있다.
    pub arity_unsure: bool,
    /// 이름의 뜻이 적힌 차례와 둘러싼 자리로만 정해지는 모듈 언어(OCaml)다 — 부름과 가져오기를 질의가 아니라 나무를 한 번 걸어 얻은 모듈 표로 푼다(extract/ml.rs · resolve/ml.rs).
    /// 표로 못 푼 부름만 다른 길로 짐작하고 확정하지 않는다
    pub module_scopes: bool,
    /// 모듈 언어의 서명 파일(.mli)이다 — 내놓은 모듈 이름을 적어 둔다. 거기 없는 .ml 의 모듈은 밖에서 보이지 않으니 module_scopes 의 풀이가 건너뛴다
    pub module_shown: bool,
    /// 꾸러미 정의가 남의 꾸러미 이름을 제 것으로 내놓는 언어(Common Lisp `(:use-reexport a)` · `(:import-from b x)`)다 — 꾸러미를 붙인 부름(`p:f`)이 그 꾸러미 안에
    /// 없으면 그 길을 따라가 정의가 하나면 확정하고, 저장소에 있는 꾸러미인데 길을 못 찾으면 이름만 맞는 정의로 짐작한다(extract/lisp.rs)
    pub package_forms: bool,
    /// 짝 표시(`@twin`)가 다르면 다른 이름인 언어(Julia — 매크로 `@m` 과 함수 `m`)다. 부름과 표시가 같은 정의에만 잇는다
    pub twin_apart: bool,
    /// 변수 · 필드 · 매개변수에 적어 둔 타입 이름을 이 파일에서 푼다(typed-var): 가져온 한 타입(`import a.b.T`) → 이 파일 클래스 → 같은 꾸러미
    /// (nearest_copy 면 가까운 사본) → `a.b.*` 로 연 꾸러미 차례로 찾은 파일의 그 이름 클래스에서만(부모는 그 클래스의 부모).
    /// 가져온 한 타입이 저장소 밖이면 밖 타입으로 보고 멈춘다 — 같은 짧은 이름의 저장소 클래스(`api.model.Order` 대신
    /// 저장소의 `Order`)로 가지 않는다. 한정 이름으로 적은 타입(`org.x.Step`)은 그 한정 이름 클래스로, 저장소에 없고
    /// 작은 글자 꾸러미 이름으로 시작하면 밖 타입이다. 짧은 이름이 그 차례와 부모 클래스 안 클래스(물려받은 멤버 타입) 어디에도 없으면
    /// 밖 타입(java.lang)이거나 타입 매개변수(`T p`)로 보고 멈춘다 — 저장소 어딘가의 같은 이름 클래스(시험 파일 안 `class T`)로 가지 않는다.
    /// 한 파일에서 같은 변수 이름에 적은 타입이 여럿이면 모두 같은 클래스로 풀릴 때만 쓴다(`Step s` · `org.x.Step s`) — extract 가 버리지 않고 넘긴다.
    /// 제 클래스에서 걷게 되므로 부모 대 걷기를 4 대에서 6 대로 늘린다.
    pub type_imports: bool,
    /// 부름 결과를 거치는 받는 쪽(`a.b().c()`)의 앞 부름이 확정으로 한 정의로 풀리면 그 정의의 반환형(`@ret`)을 정의 파일에서 풀어
    /// 그 타입 안에서 뒤 부름을 찾는다(return-type). 반환형은 소스에 적힌 첫 타입 이름만 쓴다 — 제네릭 인자 · 배열 · 타입 매개변수 ·
    /// 원시 타입 · 한정 이름은 읽을 수 없는 것으로 둔다. 이 파일 안 클래스 · 가져온 한 타입 · 같은 꾸러미 차례로만 풀고
    /// (a.b.* 로 연 꾸러미 · java.lang 은 풀지 않는다), 못 풀면 아무것도 잇지 않는다
    pub return_type: bool,
    /// 만든 값 대입(`x = Foo()` · `const x = new Foo()` — `@made`)으로 변수가 한 클래스의 값이 된 것을 받는 쪽(`x.bar()`)에서 쓴다(new-assign).
    /// 그 변수 이름을 정한 자리(`@bound`)가 부름을 둘러싼 함수 안에서(그 함수가 이름을 정하지 않았으면 파일 전체에서) 모두 같은 타입의
    /// 만든 값 대입일 때만 — extract 가 Call.made 에 적는다. 타입은 가져온 이름 · 한정 이름(`m.Foo`)으로만 푼다(이 파일 클래스 · 저장소 밖 · 같은 이름이 여럿이면 잇지 않는다).
    pub new_assign: bool,
    /// 클래스 · 모듈 몸의 문장 부름(`@body`, 받는 쪽 없음)은 self 가 그 클래스 · 모듈이다 — 그 클래스(담는 곳)와 부모 클래스 사슬의 자기 메서드(`@single`)에서만 찾는다.
    /// 부모 이름이 저장소에서 한 경로(꾸러미 + 담는 곳)로만 풀리고 모두 클래스일 때만(같은 이름 클래스가 둘이거나 모듈이면 멈춘다). 방식 `body-single`.
    /// 인스턴스 메서드 몸의 받는 쪽 없는 부름(`Call.inst`)도 이 길로 푼다 — 그 클래스 자신 → 섞은 저장소 모듈 → 부모 클래스를 메서드 찾는 차례대로 한 곳으로 가려질 때만(방식 `inst-scope`).
    pub single_scope: bool,
    /// 받는 쪽 없는 부름 `f()` 의 이름이 이 함수(또는 파일 맨 위)에서 정한 값 이름(`@value` — 람다를 담은 변수 `auto f = [&]{…}` · 매개변수 · 필드)이면
    /// Call.local 로 적는다(C++). 그런 부름은 같은 이름 함수가 아니라 그 값을 부르는 것일 수 있어 self-type 을 `self-type-loose`(짐작)로 내린다.
    /// 또 이 파일이 넣은 머리 파일 어디에도 선언이 없는 이름공간 함수(다른 .cc 안 static · 이름 없는 이름공간 것일 수 있다)도 같다.
    pub bare_local: bool,
    /// 이 노드(함수)가 이름을 가둔다(R) — 부른 자리에서 보이는 매개변수 · 지역 이름(`@value`)을 받는 쪽 없이 부른 것(`function(resolve) resolve(1)`)은 저장소의
    /// 같은 이름 함수가 아니라 그 값일 수 있어 확정하지 않는다. 함수 밖에서 정한 이름은 파일 전체에 보인다.
    /// `@hide` 로 단 이름(F#)은 가리는 것이 틀림없어 아예 잇지 않는다
    pub hide_scopes: Vec<String>,
    /// 못 읽은 자리(ERROR)를 통째로 클래스로 되찾은 정의는 그 머리 앞의 것을 담지 않고, 머리보다 깊지 않게 들여 쓴 다음 클래스 앞에서 끝난다(Groovy)
    pub torn_class: bool,
    /// 꾸러미는 함수를 바로 담지 않는다(Groovy) — 받는 쪽 한 조각이 타입이 아니라 꾸러미 이름과만 같으면(`navigator.f()` 와 package a.navigator)
    /// 그 이름의 변수다. 꾸러미 안에서 못 찾았다고 멈추지 않고 모르는 변수처럼 짐작한다
    pub pkg_vars: bool,
    /// 변수의 타입으로 메서드를 찾을 때 그 타입의 정의가 부른 파일 안에 있으면 거기서 멈춘다(D · Groovy) — 부모의 같은 이름으로 넘어가지 않는다
    pub typed_here: bool,
    /// 한 묶음에 같은 이름 함수가 둘이면 `#if` 로 갈린 것이다(F#) — 어느 쪽을 짓는지 모르므로 확정하지 않는다. 정하지 않은 이름이 보통이라
    /// `#if 이름` 의 `#else` 쪽(`#if !이름` 이면 앞쪽)을 과녁으로 삼는다
    pub cond_twins: bool,
    /// 확장자 · 파일 이름으로 맡는 언어가 없는 확장자 없는 파일을, 첫 줄 `#!` 의 해석기가 이 가운데 하나면 이 언어가 읽는다(셸).
    pub shebangs: Vec<String>,
    /// 같은 이름 함수를 다시 정의하면 뒤의 것이 덮는 언어(셸) — 같은 파일 부름을 그 자리에서 반드시 돌았을 정의 쪽으로 좁힌다(extract::still_bound).
    pub last_def_wins: bool,
    /// 킥스타트: `%pre` · `%post` 같은 구역의 몸만 남기고 나머지 줄은 빈칸으로 바꿔 읽는다(줄 · 자리는 그대로) — extract::kickstart_shell.
    pub kickstart_sections: bool,
    /// C++: 줄 하나가 대문자 매크로 이름뿐이고 다음 줄이 `template` 으로 시작하면(`SANITIZER_IGNORE_ATOMIC_ALIGNMENT_BEGIN` + `template <typename T>` + 인라인 함수)
    /// 그 매크로 줄을 읽기 전에 빈칸으로 바꾼다(줄 · 자리는 그대로). 문법은 그 매크로를 앞 선언의 타입 이름으로 읽고 뒤 템플릿 함수 전체를 ERROR 로 삼켜
    /// 정의가 안 읽히고(같은 이름의 다른 플랫폼 변형만 후보로 남아 틀린 확정이 그어진다) 뒤 정의의 담는 이름공간도 잃는다.
    pub blank_macro_before_template: bool,
    /// Groovy: 문법이 빈 작은따옴표 글 `''` 와 메서드 이름 자리의 큰따옴표 글 `def "이름"() {`(Spock 시험의 기능 이름)를 못 읽어 그 줄이 든 파일 전체(클래스 · 메서드까지)를
    /// 못 읽은 자리로 삼킨다 — 코드 자리의 `''` 는 같은 길이의 `""` 로, `def "이름"(` 의 글은 같은 길이의 `'이름'` 으로 바꿔 읽는다
    /// (글 · 주석 · 세겹따옴표 글 안은 건드리지 않는다. 줄 · 자리는 그대로) — extract::fix_quotes.
    pub fix_quotes: bool,
    /// 만들기(`new Foo()` · `Foo()` — `@new`)가 받는 쪽 없이 같은 꾸러미(same-package) · 열어 둔 이름공간(imported-scope)에서 클래스 하나로 풀리고
    /// 저장소 어디에도 같은 이름의 안쪽 타입(다른 클래스 안에 든 클래스 — 물려받은 안쪽 타입이 같은 꾸러미 클래스를 가린다)이 없으면, 방식 이름을
    /// `new-same-package` · `new-imported-scope` 로 가른다. 안쪽 타입이 있으면 예전 이름 그대로(짐작). 등급은 lang.json grades 에서 따로 올린다.
    pub new_scoped: bool,
    /// new_scoped 를 더 좁힌다(C# · Scala): 부름의 짝 표시(`@twin`)와 같은 클래스 · 인터페이스 정의가 저장소에 하나뿐일 때만 방식 이름을 가른다.
    /// 이름 규칙이 Java 와 달라(C# 은 바깥 이름공간 · 타입 인자 유무로 같은 이름을 가르고 Scala 는 가져온 이름이 같은 꾸러미 다른 파일 정의를 가린다)
    /// 한 이름이 둘 이상이면 어느 쪽이 보이는지 우리가 못 가리기 때문이다. new_scoped 가 켜져 있어야 한다.
    pub new_scoped_unique: bool,
    /// new_scoped 를 더 좁힌다(Scala): 이 파일에 저장소 밖 꾸러미를 통째로 여는 가져오기(`import cats.implicits._`)가 있으면 가르지 않는다 —
    /// 와일드카드로 가져온 이름이 다른 파일의 같은 꾸러미 정의보다 먼저 보이므로, 밖 꾸러미에 같은 이름이 있으면 틀린다. new_scoped 가 켜져 있어야 한다.
    pub new_scoped_closed: bool,
    /// 한 파일에서 같은 변수 이름에 적어 둔 타입이 여럿이고 서로 다른 곳으로 풀릴 때(예전엔 그 변수를 버려 이름 하나뿐인 메서드 짐작으로 샜다):
    /// 타입 하나라도 저장소 밖이거나 저장소 클래스가 아니면 그 변수의 부름은 밖 것일 수 있어 잇지 않고, 모두 저장소 안 타입이고 각 타입의 가까운 대에서
    /// 같은 정의 하나로 모일 때만 `typed-var-multi` 로 잇는다. 등급은 lang.json grades 에서 따로 올린다.
    pub multi_var: bool,
    /// 변수 타입으로 푼 앞 부름에서 시작한 부름 결과 길(return-type, 늘 짐작)을 좁은 조건에서 `return-type-var` 로 가른다 — 길의 모든 부름 이름이 이 파일 안에
    /// 정의가 없고, 끝 정의를 담은 타입의 위 부모(6 대)에 같은 이름이 없을 때(덮어쓴 것 · 타입으로만 갈리는 겹이름이 아니다). 등급은 lang.json grades 에서 따로 올린다.
    pub chain_clean: bool,
    /// 멤버를 javac 처럼 찾는다(Java): 상위 클래스 사슬을 끝까지(부모 이름은 적은 파일에서 보이는 타입 하나로 푼다), 없으면 인터페이스(`@base.iface`)를
    /// 가까운 것부터. 가장 가까운 정의가 쓴 파일 안이면 부모로 넘어가 잇지 않는다. 풀 수 없는 상위 클래스를 지나 못 찾으면 예전 길 그대로(resolve/members.rs)
    pub class_first: bool,
    /// 변수 타입을 파일이 아니라 부른 자리에서 보이는 선언으로 정한다(Java) — 그 이름을 정한 자리를 둘러싼 가장 안쪽의 이 노드가 범위이고, 정한 자리 뒤에서만 보인다.
    /// 보이는 선언에 타입이 없으면(타입 없는 람다 매개변수 · `var x = f()`) 모르는 변수다
    pub var_scopes: Vec<String>,
    /// var_scopes 와 같되 정한 자리 앞에서도 보인다(필드를 두는 몸)
    pub field_scopes: Vec<String>,
    /// 익명 클래스 몸(`class_body` 자식)을 가질 수 있는 노드(Java) — 그 몸 안의 받는 쪽 없는 부름 · this. · super. 는 만든 타입부터 찾는다(Conf.class_first)
    pub anon_types: Vec<String>,
    /// 만든 값 대입의 타입 이름을 가져온 이름이 아니라 이 파일에서 보이는 클래스로 푼다(PHP · Swift · Dart · ObjC — 가져온 이름 표가 없거나 `open_import` 인 언어).
    /// 값은 "home"(같은 꾸러미 → 연 파일 차례로 같은 이름 맨 위 클래스가 하나뿐이면 그것) · "global"(home 에 더해, 못 풀었고 그 이름을 가져온 적도 없고 쓰는 파일 · 클래스 파일 모두 이름공간이 없으면
    /// 저장소 전체에서 그 이름의 정의가 하나뿐일 때 그것 — PHP 전역 이름공간 · Swift · ObjC) · ""(끔).
    /// 메서드는 그 클래스에 직접 정의된 하나일 때만(물려받은 것은 잇지 않는다). new_assign 이 켜져 있어야 한다.
    pub new_assign_home: String,
    /// 변수 앞에 붙는 글자(PHP `$`). 켜면 만든 값 대입은 받는 쪽 글이 이 글자로 시작할 때만 쓴다 — `A::m()` 의 A 가 같은 이름(큰 · 작은 글자를 안 가림) 변수 `$a` 로 보이지 않게
    pub var_sigil: String,
    /// 함수 · 메서드 몸은 바깥 함수 · 파일 맨 위의 변수를 보지 못한다(PHP — `global` · `use` 로 가져와야 한다). 만든 값 대입이 부름을 둘러싼 함수 안의 정한 자리만 본다
    /// (함수 밖 부름은 파일 맨 위 것). 화살표 함수 · 람다는 함수 정의가 아니라 둘러싼 함수로 센다
    pub closed_scope: bool,
    /// 필드의 타입(`@field` · `@field.bound`)을 읽어 `self.x.f()` · `this.x.f()` 의 f 를 그 필드 타입 클래스의 메서드로 푼다(field-type).
    /// 필드(둘러싼 클래스, 이름)에 쓰는 자리가 모두 같은 한 타입을 적었을 때만 — extract 가 Part.fields 에 적는다. 그 클래스에 같은 이름 메서드 · 속성이 있거나
    /// 같은 이름 클래스가 파일에 둘이면 적지 않는다. 타입은 만든 값 대입(new-assign)처럼 가져온 이름 · 한정 이름(`m.Foo`)으로만 푼다.
    pub field_types: bool,
    /// 선언만 해 두고(`let x;`) 다른 함수에서 넣는 변수(JS 시험의 beforeEach)도 만든 값 대입으로 본다 — 그 이름을 선언한 자리가 파일에 하나뿐이고 정한 자리가
    /// 파일 통틀어 모두 같은 타입의 `x = new Foo()` 이거나 값이 없는 선언 · null(`@type` 없는 `@made`)일 때만. new_assign 이 켜져 있어야 한다.
    pub new_assign_wide: bool,
    /// 언어에 든 타입의 이름(JS `Map` · `Set`). 받는 쪽이 이 타입의 만든 값이면 저장소 안 과녁이 없다 — 이름만 보고 잇는 짐작을 내지 않는다. 파일이 같은 이름을 정하거나 가져오면 아니다
    pub builtin_types: Vec<String>,
    /// 언어 · 브라우저에 든 전역 값의 이름(JS `console` · `document`). 파일이 정하거나 가져오지 않은 이 이름에 바로 부른 것(`console.log()`)도 위와 같다
    pub builtin_values: Vec<String>,
    /// 값 글자의 노드 종류 → builtin_types 의 이름(JS array → Array)
    pub literal_types: std::collections::BTreeMap<String, String>,
    /// 표준 모듈 → 그 인스턴스 메서드 이름들(Ruby FileUtils). 클래스가 섞은 저장소 밖 모듈은 무엇을 두었는지 몰라 거기서 멈추는데(inst-scope), 여기 적은 모듈은 이 이름들이 아니면 지나간다
    pub std_modules: std::collections::BTreeMap<String, Vec<String>>,
    /// 한정 이름 가져오기(module.by_def)가 같은 한정 이름 클래스를 둔 파일 여럿으로 풀리면(시험 받침 stub 사본 · 옮겨 둔 소스 사본)
    /// 쓴 파일과 앞 폴더가 가장 길게 같은 파일만 남긴다 — 가장 긴 것이 하나일 때만(같으면 예전대로 모두).
    /// 빌드는 한 모듈 · 소스 나무 안의 것을 먼저 쓰기 때문이다. 한 클래스를 여러 파일에 나눠 쓰는 언어(C# partial)는 켜지 않는다.
    pub nearest_copy: bool,
    /// 가져오기(include) 줄이 읽는 차례를 정하는 언어(Makefile): `@eager` 로 적은 곧바로 펼치는 자리의 변수 쓰기가 그 가져오기 줄보다 앞에 있으면
    /// 그 가져오기로 닿는 파일(넣은 파일이 또 넣은 것까지)의 변수 정의에는 확정으로 잇지 않고 짐작으로 내린다 — make 는 그 줄을 읽을 때
    /// 변수를 펼치므로 뒤에 넣는 파일의 정의는 아직 없다. 나중에 펼치는 자리(`=` · 레시피) · 규칙 이름 · 앞서 넣은 파일의 정의는 그대로다.
    pub include_order: bool,
    /// tags.scm 을 tree-sitter 대신 우리가 푼다(matcher.rs) — 큰 문법에서 질의를 짓는 시간이 없어지고 맞추기도 빠르다. 쓸 수 있는 글이 조금 좁다
    pub walk: bool,
    /// 적어 둔 타입으로 부름의 과녁을 증명한다(resolve/prove.rs) — 증명된 부름의 줄(typed-…)은 확정이 아닌 옛 줄을 바꾼다.
    pub prove: Option<ProveRule>,
    /// 몸통 없는 선언(proto)을 몸으로 넘길 때 담는 곳(클래스)의 끝 이름이 같은 몸만 본다(Pascal 명세 `TFoo.Bar` → 구현부 `TFoo.Bar`).
    /// 거짓(기본)이면 예전대로 이름만 보고, 같은 이름 몸이 한 파일에만 있으면 그 파일 첫 몸으로.
    pub proto_owner: bool,
    /// `@module`(또는 `@path`) 조각이 여럿이면 글 차례대로 이 글로 잇는다(Scala `import a.b.c` 는 조각 노드만 준다 · Lisp asd 의
    /// `(:module "m" (:file "x"))` 는 "m" 과 "x"). 같은 `@import` 노드를 잡은 매치들은 한 가져오기로 모은다(조각마다 한 매치가 나와도 된다).
    /// 비면 매치마다 따로, 마지막 조각만 쓴다.
    pub join: String,
    pub path: PathRule,
    pub module: ModuleRule,
    /// 이 언어에서 잰 정밀도로 바꾼 등급(이은 방식 → EXTRACTED · INFERRED · AMBIGUOUS). 잰 값은 note 에 적는다.
    pub grades: BTreeMap<String, String>,
    /// 문법이 자주 깨뜨리는 언어의 짜임새를 낱말로 따로 읽는다 — "sv"(Verilog · SystemVerilog, extract/sv.rs): 클래스 · 함수 · 모듈 정의와 담는 곳을
    /// 질의 대신 여기서 얻고, 질의가 찾은 부름은 그 자리의 글이 부름 꼴인지 다시 본다.
    pub shape: String,
    /// 변수 · 열쇠에 담긴 값이 함수인지 가리는 법(`@def.value` · `@def.held` 의 `@from`)
    pub func_values: FuncValues,
    /// 지역 값을 품는 몸(Python `function_definition` · C `compound_statement`) — `@def.value` 가운데 이 안의 것은 버린다. 맨 위 · if · try 를 자리마다
    /// 패턴으로 적으면 질의를 짓는 데 더 들어, 대입 하나를 패턴 하나로 적고 이것으로 가른다
    pub value_block: Vec<String>,
    /// C++ · Objective-C: 매크로가 낀 클래스 머리(`class API Foo { … }`)의 몸은 문장 몸으로 읽힌다 — 그런 몸은 들어가 보고, 거기 적힌 선언은
    /// `static` 이 있어야 값이다(나머지는 필드)
    pub value_static: bool,
    /// 문법이 자주 찢기는 언어(Objective-C `@property … <T> *x;`): 줄머리에서 시작하는 선언만 맨 위 값으로 본다. value_block 과 함께 쓴다
    pub value_head: bool,
    /// 열거를 여는 매크로 이름(Objective-C `NS_ENUM`) — `이름(형, 열거 이름) { 원소, … }` 을 글로 읽어 값의 이름으로 나열한다
    pub enum_macros: Vec<String>,
    /// 문법이 자주 찢기는 언어(Groovy): 줄머리 꾸밈말에 `static` 이 있는 필드를 글로 읽어 값의 이름으로 나열한다
    pub static_lines: bool,
    /// 대입이 곧 정의인 언어(Python · Ruby · 셸 · R) — 같은 곳의 같은 이름은 처음 자리만 값으로 나열한다
    pub value_once: bool,
    /// 사람이 읽는 메모(무엇을 읽고 무엇을 못 읽는지)
    pub note: String,
}

/// 값이 함수인가 — 함수 글이거나, 함수 글을 받은 부름이다. 노드 종류 이름으로 적는다. 비면(기본) `@from` 을 보지 않는다.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct FuncValues {
    /// 함수 글(JS `arrow_function` · Go `func_literal` …)
    pub literal: Vec<String>,
    /// 부름 식. 비면 함수를 받은 부름은 함수로 보지 않는다 — 꼬리 묶음으로 값을 짓는 언어(Kotlin `module { … }` · Swift · Ruby)는 비운다
    pub call: Vec<String>,
    /// 받는 쪽이 있는 부른 이름(JS `member_expression`) — 받는 쪽이 가져온 이름일 때만 함수로 본다. `items.map(x => …)` 는 값이다
    pub member: Vec<String>,
    /// 함수 글을 받아도 값을 내는, 언어가 준 모음 · 약속의 메서드 이름(JS `map` · `filter` · `then`)
    pub gives: Vec<String>,
    /// 뜻이 같은 껍데기(괄호 · `as T`) — 첫 이름 있는 자식을 본다
    pub peel: Vec<String>,
    /// 문장 몸(JS `statement_block`) — `@def.held` 는 이 안의 것을 버린다
    pub block: Vec<String>,
}

/// `@path` 가져오기를 파일로 푸는 법.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct PathRule {
    /// 글 끝에 붙여 볼 확장자(글 그대로를 먼저 본다)
    pub exts: Vec<String>,
    /// 폴더를 가리키면 그 안에서 볼 파일(index.js · __init__.py …)
    pub index: Vec<String>,
    /// 쓴 파일 폴더 다음에 볼 저장소 안 폴더("" = 뿌리, "include" …)
    pub roots: Vec<String>,
    /// 위에서 못 찾으면 경로 꼬리가 같은 파일이 하나뿐일 때 그것으로(import-suffix)
    pub suffix: bool,
    /// 쓴 파일 폴더 · roots 에서 찾은 파일도, 적은 경로가 꼬리인 파일이 저장소에 둘 이상이면 확정하지 않고 짐작(import-suffix)으로 낸다 —
    /// 빌드가 넣는 폴더 차례(incDir)로 찾아 쓴 파일 폴더의 것이 아닐 수 있는 언어(DSHL). 꼬리가 같은 파일이 하나뿐이면 그대로(import-path).
    pub dup_tail: bool,
    /// 앞머리 바꾸기({"@/": "src/"})
    pub prefix_map: BTreeMap<String, String>,
    /// 역빗금도 폴더를 나누는 글이다(PowerShell `$PSScriptRoot\..\lib\x.ps1`) — 앞머리 바꾸기 전에 "/" 로 고친다
    pub backslash: bool,
    /// `.` · `..` 이거나 ./ · ../ 로 시작하는 경로만 쓴 파일 폴더에서 찾고(roots 는 보지 않음), 나머지는 roots 에서만 찾는다
    /// (Crystal `require "json"` 이 옆 파일 json.cr 로, JS `require('util')` 이 옆 파일 util.js 로 가지 않게). 거짓이면 늘 쓴 파일 폴더 → roots.
    pub dot_relative: bool,
    /// 선언 파일(Conf.decl_files) 안의 가져오기와 타입만 가져오는 문장이 exts · index 대신 보는 차례 — 바라는 것이 타입이라 옆의 코드(x.js)가 아니라
    /// 선언(x.d.ts)이 먼저다. 비면 exts · index 그대로
    pub decl_exts: Vec<String>,
    pub decl_index: Vec<String>,
    /// 적은 확장자 → 저장소에서 대신 찾는 확장자들(TypeScript 는 빌드한 뒤의 이름을 적는다: `./x.js` = x.ts)
    pub built_exts: BTreeMap<String, Vec<String>>,
    /// built_exts 를 적은 그대로의 파일보다 먼저 보는가 — TypeScript 는 x.js 와 x.ts 가 함께 있으면 x.ts 를 읽는다(선언 .d.ts 는 먼저 보지 않는다)
    pub built_first: bool,
    /// 꾸러미 가져오기 앞머리(Dart "package:") — 뒤 첫 조각이 꾸러미 이름, 나머지는 그 꾸러미 폴더의 pkg_dir 안 경로(이은 방식 import-package)
    pub pkg_prefix: String,
    /// 꾸러미 이름을 적은 파일 이름(pubspec.yaml) — 맨 앞 `name:` 줄이 이름, 그 파일 폴더가 꾸러미 폴더(같은 이름이 여럿이면 쓴 파일을 담은 가장 깊은 것)
    pub pkg_manifest: String,
    /// 꾸러미 폴더 안에서 가져오기 경로가 시작하는 폴더(Dart "lib")
    pub pkg_dir: String,
    /// 읽지 않는 파일(--paths 의 `/` 줄)을 가리킬 수 있는 글. "" = `./` · `../`(과 뿌리를 뜻하는 `/` — root_slash)로 시작하는 것만(JS 의 맨 글 'fs' 는 꾸러미),
    /// "any" = 적은 글이 곧 파일 이름(Dockerfile `COPY conf` · 셸 `source env` · CSS `url()`), "ext" = 끝 조각에 확장자가 있는 것만
    /// (C 계열 `<vector>` · `<version>` 은 머리 이름), "never" = 가져오기가 읽는 소스만 부른다(확장자를 붙여 찾는다 — Ruby · Crystal · Nim).
    /// `@module` 이름은 어느 값이든 닿지 않는다.
    pub unread: String,
    /// 적은 글의 앞 "/" 가 저장소(빌드) 뿌리다(Dockerfile `COPY /x`). 거짓이면 읽지 않는 파일에는 "/" 로 적은 글이 닿지 않는다
    /// (`source /etc/profile` · `require('/etc/hosts')` 는 시스템 경로). prefix_map 이 만든 "/" 는 이 값과 상관없이 뿌리다.
    pub root_slash: bool,
    /// 그 앞머리(prefix_map 의 열쇠)로 적은 글은 조건이 맞을 때만 읽지 않는 파일에 닿는다 — 앞머리가 늘 그 폴더를 뜻하지는 않아서다.
    /// "root_file" = 쓴 파일이 뿌리의 index 파일(cmake `${PROJECT_SOURCE_DIR}`: 아래 폴더의 project() 가 바꾼다),
    /// "root_index" = 저장소 뿌리에 index 파일이 있다(`${CMAKE_SOURCE_DIR}`: 없으면 빌드 뿌리는 다른 폴더다),
    /// "index_file" = 쓴 파일이 index 파일(`${CMAKE_CURRENT_SOURCE_DIR}`: .cmake 안에서는 부른 쪽 폴더다). 모르는 값은 닿지 않는다.
    pub unread_when: BTreeMap<String, String>,
    /// 상대 경로가 아닌 글을 가장 가까운 tsconfig · jsconfig 의 paths 로 바꿔 보고(alias.rs), 아니면 저장소 안 꾸러미의 이름으로 푼다(pkgjson.rs) — JS 무리
    pub tsconfig: bool,
}

impl PathRule {
    /// 적은 경로 p(앞머리를 바꾼 뒤)가 읽지 않는 파일의 이름일 수 있는가 — 글이 그대로 풀리는 것만.
    /// mapped = p 의 앞 "/" 를 prefix_map 이 만들었다(cmake `${CMAKE_SOURCE_DIR}/` · gdscript `res://`).
    pub fn may_be_unread(&self, p: &str, mapped: bool) -> bool {
        // 변수 · 명령 · 집 폴더 조각은 무엇인지 모른다 — ".." 이 그 조각을 지우면 적지 않은 경로가 맞는다(`$DIR/../x`)
        if p.contains(['$', '`']) || p.starts_with('~') {
            return false;
        }
        if p.starts_with('/') && !(mapped || self.root_slash) {
            return false;
        }
        let written = || p.starts_with("./") || p.starts_with("../") || p.starts_with('/');
        match self.unread.as_str() {
            "any" => true,
            "ext" => p.rsplit('/').next().is_some_and(|base| base.rfind('.').is_some_and(|at| at > 0)),
            "never" => false,
            _ => written(),
        }
    }
}

/// `@args` 목록 노드의 자식을 인자 · 매개변수로 세는 법.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct ArityRule {
    /// 셀 자식 종류(비면 이름 있는 자식 모두 — 주석은 늘 뺀다). Solidity 처럼 정의 노드에 바로 붙은 parameter 만 셀 때
    pub kinds: Vec<String>,
    /// 기본값이 있는 매개변수 표시: 자식 글이 이것과 같으면 그 뒤가 모두 기본값 있음(Lisp `&optional`), 들어 있으면 그 자식만(Elixir `\\`)
    pub opt: Vec<String>,
    /// 남는 인자를 다 받는 표시: 자식 글이 이것과 같으면 거기서 세기를 멈추고(Lisp `&rest`), 들어 있으면 그 자식이(D `...`) 개수 끝을 연다
    pub rest: Vec<String>,
    /// 남는 인자를 다 받는 매개변수의 노드 종류(Java `spread_parameter` — `String... xs`): 그 자식은 세지 않고 개수 끝을 연다.
    /// 글을 보지 않으므로 부름 쪽 인자 글(`log.info("Loading...")`)에는 걸리지 않는다(rest 는 글에 "..." 이 들어 있기만 해도 연다)
    pub rest_kinds: Vec<String>,
    /// 이름 여럿을 한 번에 적는 매개변수 묶음 종류 → 그 안의 이름 노드 종류(Ada `B, C : String` · Pascal `B, C: string`).
    /// 묶음 하나가 그 안의 이름 수(칸 이름이 없거나 name 인 것)만큼 센다
    pub group: BTreeMap<String, String>,
    /// 이 종류의 자식은 목록 안에서 몇 개가 나와도 하나로 센다(Groovy `f(a: 1, b: 2)` 의 이름 붙은 인자 — 모두 Map 하나로 넘어간다)
    pub merge: Vec<String>,
    /// 자식 가운데 못 읽은 자리(ERROR)가 있으면 수를 모른다고 본다(None — 겹이름을 수로 가르지 않는다). Groovy Spock `_ as Map` 처럼 문법이 못 읽는 인자
    pub unread_unknown: bool,
    /// 매개변수 목록에 타입 없는 이름이 섞이면(Groovy `f(a, b)`) 수를 모른다고 본다 — 그 문법은 타입 a 이름 b 인 매개변수 하나로 읽는다
    pub bare_unknown: bool,
    /// 기본값이 매개변수 노드 밖에 `= 값` 으로 이어지는 문법(Kotlin · Swift) — 바로 앞 매개변수를 빼도 되는 것으로 센다. rest 와 글이 같은 자식은 kinds 에 없어도 본다
    pub after_eq: bool,
    /// after_eq: 이 종류의 목록은 이름 있는 자식을 모두 센다(Scala `arguments` — 인자가 식 그대로다)
    pub lists: Vec<String>,
    /// 정의 앞에 이 낱말이 있으면(Kotlin · Scala · Swift `override`) 기본값을 부모에게 물려받아 여기 안 적는다 — 적어도 넣을 수는 모르니 0 으로
    pub inherit: Vec<String>,
    /// 괄호 없이 적은 이름은 부름일 수도, 메서드를 값으로 넘긴 것일 수도 있다(Pascal `@T.M` · `OnClick := T.M`) — 인자 0 은 겹이름을 고르는 데만 쓰고,
    /// 0 을 받는 것이 없어도 틀린 줄로 보지 않는다
    pub bare_name: bool,
    /// 바로 위가 이 종류면 부름 꼴이어도 괄호 안이 인자가 아니다 — 수를 모른다고 본다(Ada `new Pkg.Sort (Item)` 의 Item 은 틀에 넣는 타입)
    pub not_under: Vec<String>,
    /// 받는 쪽이 첫 인자일 수 있는 언어(Ada `Obj.Op (X)` = `Op (Obj, X)`) — 하나 더 센 수를 받는 정의도 맞는 것으로 본다
    pub recv_first: bool,
    /// 부르는 쪽이 넘기지 않는 매개변수의 앞 낱말(Mojo `out result: Self`) — 정의의 수에서 뺀다
    pub unpassed: Vec<String>,
    /// 기본값을 선언에만 적어도 되는 언어(Pascal) — 제 선언을 못 읽은 몸은 인자가 모자라도 안 맞는다고 보지 않는다(뺄 수 있는 것인지 모른다)
    pub decl_defaults: bool,
}

/// 타입으로 증명하기(resolve/prove.rs) — 언어마다 다른 것
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct ProveRule {
    /// 타입 이름을 푸는 차례와 클래스의 짝: jvm(Kotlin) · scala · dotnet · php · swift · dart
    pub types: String,
    /// 지역 변수가 보이는 범위의 노드 종류
    pub scopes: Vec<String>,
    /// 값을 그대로 넘기는 꺼풀(`try` · `await` · 괄호 · `!!`)의 노드 종류
    pub through: Vec<String>,
    /// 부모를 가리키는 받는 쪽(super · base · parent)
    pub supers: Vec<String>,
    /// 타입 글 앞에 붙는 말(Swift `inout ` · PHP `?`)
    pub type_words: Vec<String>,
    /// 타입이 아닌 이름(C# `var` · `dynamic`)
    pub not_types: Vec<String>,
    /// 자기 타입을 돌려준다고 적는 이름(Swift `Self` · PHP `static` · Scala `this.type`)
    pub self_types: Vec<String>,
    /// 받는 쪽을 그대로 돌려주는 표준 함수(Kotlin `apply` · `also`)
    pub same: Vec<String>,
    /// 타입 인자를 `[ ]` 로 적는다(Scala)
    pub square: bool,
    /// 변수에 다른 타입의 값을 다시 넣을 수 있다 — 한 범위에서 정한 자리가 모두 같은 타입일 때만(PHP)
    pub dynamic: bool,
    /// 이 파일에서 정한 자리가 안 보이는 변수는 모르는 것이다(PHP — 필드는 `$this->` 로만 쓴다). scopes(함수) 안에서는 파일 맨 위 변수도 안 보인다
    pub closed: bool,
    /// 정한 자리 없이 쓰는 이름(C# setter 의 `value`) — 필드로 보지 않는다
    pub unseen: Vec<String>,
}

/// `@module` 가져오기를 파일로 푸는 법.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct ModuleRule {
    /// 모듈 이름 조각을 나누는 글(비면 . :: /)
    pub seps: Vec<String>,
    /// 조각을 파일 이름으로: keep · lower · snake · kebab
    pub case: String,
    /// 붙일 확장자(비면 이 언어 확장자)
    pub exts: Vec<String>,
    /// 조각들이 폴더면 그 안에서 볼 파일(__init__.py · mod.rs · init.lua …)
    pub index: Vec<String>,
    /// 정의 · 꾸러미 이름(@package · @def.module · @def.class)으로 찾는다
    pub by_def: bool,
    /// by_def 로 못 찾으면 모듈 이름 글 그대로(나누지 않고) + 확장자를 파일 이름으로 본다(Pascal: unit `A.B.C` 는 파일 A.B.C.pas) —
    /// 문법이 unit 머리를 못 읽은 파일(꾸러미 이름이 없는 파일)도 찾게. 경로 꼬리로 찾으니 `import-suffix`(INFERRED)
    pub file_name: bool,
    /// 조각을 경로로 바꿔 찾는다(뿌리 · roots · 경로 꼬리)
    pub by_path: bool,
    /// by_path 로 볼 저장소 안 폴더(비면 뿌리와 경로 꼬리)
    pub roots: Vec<String>,
    /// by_path 가 roots 에서 못 찾아도 경로 꼬리로 찾지 않는다(Haskell `import Prelude` 가 저장소의 X/Prelude.hs 로 가지 않게)
    pub no_suffix: bool,
    /// 저장소 밖 앞머리를 배운다(Go 의 go.mod 모듈 이름처럼 저장소 폴더 앞에 붙는 글) — 가져오기들에서 "앞머리/저장소 폴더" 꼴이 2 번 넘게 나온 앞머리
    pub learn_prefix: bool,
    /// 첫 조각이 이 글이면 크레이트 뿌리(root_files 가 있는 가장 가까운 위 폴더)에서(Rust `crate`)
    pub root_word: String,
    pub root_files: Vec<String>,
    /// 첫 조각이 이 글이면 지금 모듈 폴더(Rust `self`) · 그 위(Rust `super`, 여러 번 가능)에서
    pub self_word: String,
    pub parent_word: String,
    /// 지금 모듈 폴더에서 먼저 찾는다(Rust 2018 `use foo::x` · `mod foo;`). 지금 모듈 폴더 = 파일이 index · root_files 면 그 폴더, 아니면 폴더/파일 이름
    pub relative_first: bool,
    /// 고른 이름 가져오기(`from pkg import x`)의 가져오기 줄을 모듈 파일이 아니라 x 가 있는 파일로 잇는다.
    /// 차례는 Python 과 같다 — 모듈(`pkg/__init__.py`)을 돌린 뒤의 속성 x 를 먼저 보고, 없을 때만 하위 모듈 `pkg.x` 를 불러온다
    /// (pysites `member_of_module` 도 이 차례):
    /// 1. 모듈 파일에 x 의 맨 위 정의가 있으면 그 파일
    /// 2. 모듈 파일이 x 를 가져와 묶었으면(`from .a import x` · `from .a import y as x` · `import a as x`) 따라간다(4 단까지) —
    ///    따라간 파일에 정의도 묶기도 없으면 그 파일에 대입한 변수로 보고 그 파일(`FilterOrBool = Filter | bool`).
    ///    묶은 과녁이 모듈 파일 자신이면(`__init__.py` 의 `from . import x`) 하위 모듈 x
    /// 3. `*` 로 연 파일들 가운데 한 곳에만 있으면 그곳(`_` 로 시작하는 이름은 빼고, `__all__` 은 읽지 않는다)
    /// 4. 모듈 파일이 index 이고 x 가 하위 모듈(`pkg/x.py` · `pkg/x/__init__.py`)이면 그 파일
    ///
    /// 묶은 가져오기가 저장소 밖 · 과녁 여럿 · 서로 엇갈림이면 모듈 파일 그대로. 과녁이 하나인 가져오기만 — 방식 · 등급은 그 가져오기 것.
    /// 가져오기 줄을 바꾸고, 고른 이름을 하위 모듈로 쓰는 부름(`from pkg import m; m.f()`)도 1)~3) 이 다른 파일을 가리키면 그 파일에서 찾는다.
    /// 그 밖의 부름을 찾는 범위는 그대로. 바꿔 묶은 이름(`as`)은 `@item.name` 의 진짜 이름으로 찾는다. 바꿔 묶은 이름을 거친
    /// `m.C.f()` 는 m 이 간 파일의 클래스 C(와 부모) · 모듈에 대입한 C 에서만 찾고, 아니면 보통 길(받는 쪽 이름)로 넘긴다.
    ///
    /// 따라가지 않는 것(Repo::item_tiers): 접미(import-suffix)로 짐작해 푼 과녁이 그 이름으로 부를 수 없는 자리(꾸러미 안)이거나
    /// 따라간 파일에 그 이름이 없을 때 · 가져온 뒤에 같은 이름에 대입할 때(rebind_out) · 통째 `import x`(다른 갈래의 답과 엇갈리게만 한다) ·
    /// `except` 손잡이 안 가져오기만 있을 때(except_in). `if` 갈래 안 가져오기로만 온 이름은 같은 이름의 하위 모듈이 먼저다(branch_in).
    /// 모듈 파일 안 대입(`x = …`)은 정의로 잡지 않으므로 같은 이름의 하위 모듈이 있으면 하위 모듈로 간다(한계).
    ///
    /// 위 차례의 묶기(2) · `*` 찾기(3)는 실행되는 가져오기만 먼저 센다. 실행되지 않는 자리(lazy_if · lazy_in)에서만 묶은 이름은
    /// 모듈의 속성이 아니라서 하위 모듈(4)보다 뒤다. 위 차례로 못 찾았을 때 `if TYPE_CHECKING:` 안 가져오기까지 세어 다시 보고,
    /// 그래도 없으면 함수 몸 안 가져오기까지 세어 본다(Repo::item_tiers).
    pub item_target: bool,
    /// 모듈을 돌릴 때 실행되지 않는 가져오기 자리 — 이 종류 노드 안(Python function_definition · lambda: 그 몸을 부를 때만 돈다).
    /// 그 가져오기에 Import.lazy = Body 를 단다. 몸 안 가져오기는 그 몸의 이름만 묶으니 모듈의 속성이 아니다. 그래서
    /// - item_target 3) 의 "`*` 로 연 파일이 하위 모듈을 스스로 불러오는가"(Repo::loads)에서 세지 않는다.
    /// - item_target 2) 3) 의 묶기 · `*` 찾기에서 맨 마지막에만 센다 — 실행되는 묶기 · 하위 모듈 · lazy_if 묶기가 하나도 없을 때
    ///   (`def test(): from pkg.testing import _r as r` 가 하위 모듈 `pkg/r.py` 를 가리지 않는다. 모듈의 `__getattr__` 이 몸 안에서 가져와 내주는 이름은 여기서 잡힌다).
    ///
    /// lazy 가져오기도 제 가져오기 줄은 그대로 낸다. 바뀌는 것은 item_target 의 과녁 — 그 이름을 고른 가져오기 줄과,
    /// 고른 이름을 하위 모듈로 쓰는 부름(`from pkg import m; m.f()`) — 이다. 비면(다른 언어) 모든 가져오기가 실행된다고 본다.
    pub lazy_in: Vec<String>,
    /// 조건 글(빈칸을 뺀 것)이 이것과 꼭 같은 if · elif 의 참 쪽(`consequence` 칸) 안 가져오기도 실행되지 않는다(Import.lazy = Cond) —
    /// Python `if TYPE_CHECKING:` · `if typing.TYPE_CHECKING:`. else 쪽은 실행된다. `if not TYPE_CHECKING:` 처럼 글이 다르면 보통 if 다.
    /// 실행 때는 돌지 않지만 타입 검사기는 읽는다. 그래서 Repo::loads 에서는 세지 않고, item_target 2) 3) 에서는 4) 하위 모듈 다음에 센다 —
    /// 같은 이름의 하위 모듈이 있으면 하위 모듈이고, 없으면 그 묶기를 따라간다. lazy_in 노드 안에 있으면(어느 쪽이 밖이든) Body 다
    pub lazy_if: Vec<String>,
    /// 실행 때 갈래 가운데 한쪽만 도는 노드(Python if_statement · case_clause) — 조건 칸이 아닌 곳의 가져오기에 Import.arm = Branch 를 단다
    /// (조건 글이 lazy_if 인 if 는 뺀다: 참 쪽은 lazy 이고 else 쪽은 늘 돈다). item_target 에서 갈래 안 가져오기로만 온 이름은
    /// 같은 이름의 하위 모듈이 있으면 하위 모듈이다(Python `if SIM: from .sim import * else: from .dev import *` 와 하위 모듈)
    pub branch_in: Vec<String>,
    /// 대신하는 길 노드(Python except_clause) — 그 안 가져오기(Import.arm = Except)는 item_target 의 과녁을 혼자서 정하지 못한다
    /// (try 몸의 답과 다르면 엇갈림). 그 안 대입은 세지 않는다
    pub except_in: Vec<String>,
    /// 이 종류 노드 안의 대입(@rebind)은 모듈의 속성이 아니다(Python class_definition. lazy_in · lazy_if · except_in 안도 아니다).
    /// 모듈 수준 대입은 item_target 에서 둘로 쓴다 — 같은 이름을 가져온 뒤에 대입하면 그 파일의 속성이고(`angle = wrap(angle)`.
    /// 갈래 안 대입은 가져오기도 갈래 안일 때만),
    /// `*` 로 연 파일이 대입만 하면 다른 `*` 의 답과 겹치는 것으로 본다
    pub rebind_out: Vec<String>,
    /// 별칭 없는 모듈 가져오기의 첫 조각이 이 파일에서 앞서 묶은 모듈 이름이면 파일보다 그것이 먼저(OCaml `module L = List0` 뒤 `L.f` ·
    /// `module T = struct … end` 뒤 `T.f`): 별칭 가져오기면 그 별칭이 푼 곳, 몸이 이 파일에 있으면(@def.module) 이 파일 — 줄을 내지 않는다
    pub local_first: bool,
    /// `@module` 글이 곧 파일 경로다(Kconfig `source "arch/Kconfig.ia32"`) — 읽지 않는 파일에도 roots 에서 글 그대로 닿는다.
    /// 거짓(기본)이면 모듈 이름은 읽지 않는 파일에 닿지 않는다.
    pub unread: bool,
}

/// 이름표가 하는 일
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Def(Kind),
    Scope,
    Package,
    Bind,
    Call,
    New,
    Import,
    /// 함수 안에서 부를 때만 가져오기로 세는 부름(`@import.late` — JS `require('./x')`). 맨 위의 것은 가져오기 줄이 따로 있거나(`const x = require()`) 예전대로 세지 않는다
    ImportLate,
    /// 가져오기 꼴이지만 타입 자리라 불러오지 않는 부름(`@import.type` — TS `typeof import('./x')` · `import('./x').T`)
    ImportType,
    /// 타입만 가져오는 문장(`@import.use` — TS `import type … from` · `export type … from`): 이름은 묶되 줄은 쓰임(use)으로 낸다(Import.types)
    ImportUse,
    Name,
    Recv,
    /// 받는 쪽이 타입 · 꾸러미 이름(`@recv.type`)
    RecvType,
    Path,
    Module,
    Alias,
    Item,
    /// 바꿔 묶은 고른 이름의 진짜 이름(`@item.name`)
    ItemName,
    Base,
    /// `extend X` 한 모듈(`@base.extend`) — 부모 · 섞은 모듈(`@base`)과 같이 bases 에 들지만, 클래스 자신의 메서드를 늘리는 것이라 따로 안다(Conf.single_scope)
    BaseExtend,
    /// 인터페이스 부모(`@base.iface` — Java implements · 인터페이스의 extends). bases 에는 상위 클래스와 함께 들고 bases_full 에는 `iface:` 를 앞에 붙인다(Conf.class_first)
    BaseIface,
    /// private 타입(`@private` — Java). bases_full 에 `private:` 를 얹는다: 자식 클래스는 그 안쪽 타입을 물려받지 않는다(Conf.class_first)
    Private,
    /// 찾기(find)가 나열할 정의(`@listed`) — `const` · `module` · `type` 정의에 단다(몸 없는 선언 `proto` 는 표시 없이도 나열한다).
    /// 지도 선 · 부름 풀이에는 닿지 않는다. `defs --ends` 표의 여덟째 칸 `listed` 로만 나간다
    Listed,
    /// 맨 위에 적은 것만 정의다(`@outer` — Scheme `(define x 값)`, extract/lisp.rs outermost). 함수 안이면 지역 이름이라 버린다
    Outer,
    Owner,
    Open,
    Export,
    Tail,
    /// 이 정의는 다른 것의 다른 이름을 적는 선언이다(`@renaming`)
    Renaming,
    /// 바꿔 부른 것이 점 없는 이름 하나일 때 그 이름(`@renamed`)
    Renamed,
    SelfName,
    Var,
    /// 변수가 한 클래스의 값으로 만들어진 대입(`@made` — `@name` 변수, `@type` 만든 타입)
    Made,
    /// 필드 한 자리의 타입(`@field` — `@name` 필드 이름, `@type` 타입 노드)
    Field,
    /// 타입을 모르는 채 필드에 쓰는 자리(`@field.bound` — `@name` 필드 이름)
    FieldBound,
    /// 변수 이름을 정하는 자리(`@bound`)
    Bound,
    /// 변수 이름을 파일 어디에선가 정하는 자리(`@bound.file` — Python `global` · `nonlocal`, JS 의 선언 없는 대입). 그 이름은 어느 부름에서도 타입을 모르는 이름이다
    BoundFile,
    /// 값 이름(`@value`)
    Value,
    /// 여기서 묶은 이름(`@hide` — 매개변수 · 무늬 · 지역 let). 둘러싼 가장 안쪽 범위(Conf.hide_scopes)에서 이 이름을 받는 쪽 없이 부르면 그 값이다.
    /// `@hide.out` 은 그 범위 자신의 이름이라 범위가 끝난 뒤 그 바깥 범위에서 보인다(`let f x = … in …` 의 f)
    Hide,
    HideOut,
    Type,
    /// 메서드 정의의 반환형 노드(`@ret`) — 정의와 같은 질의 안에서 단다
    Ret,
    /// 모듈 이름에 대입(`@rebind`)
    Rebind,
    /// 모듈 표의 칸에 다른 모듈의 칸을 그대로 넣는 줄(`@forward` — Lua `dir.path = core.path`). `@name` 은 쓰는 자리(`dir.path`), `@from` 은 넣은 것(`core.path`).
    /// `@from` 없는 것은 그 자리에 쓴다는 것만 적는다 — 같은 자리에 두 번 쓰면 무엇이 남는지 모르니 잇지 않는다
    Forward,
    /// 온 저장소가 보는 이름에 넣는 줄(`@global` — JS `window.utils = …`). `@name` 이 그 이름이다
    Global,
    /// 지역 변수 · 매개변수를 정하는 자리(`@local`)와 클래스의 필드 · 속성(`@member`) — `@name`(없으면 그 노드 안의 이름 모두를 모르는 것으로), `@type` 적은 타입, `@from` 처음 값(Conf.prove)
    Local,
    Member,
    From,
    /// 타입 매개변수 이름 노드(`@tparam`)
    TypeParam,
    /// 받는 쪽 없는 이름의 뜻이 바뀌었을 수 있는 몸(`@blur` — 받는 쪽 있는 람다 · 익명 클래스 몸)과 그렇지 않은 것(`@blur.not`)
    Blur,
    Clear,
    /// 이 노드 안의 부름 꼴은 부름이 아니다(`@nocall`)
    NoCall,
    /// 이 노드 안의 부름 꼴은 읽는 자리에서 곧바로 값이 정해진다(`@eager`, 이름을 함께 달면 앞 줄에서 `:=` 로 먼저 정한 이름일 때만)
    Eager,
    /// 이 노드 안의 부름 꼴은 부르는 자리가 아닐 수 있어 확정하지 않는다(`@unsure`)
    Unsure,
    /// 같은 이름의 다른 짝이다(`@twin` — C# `new Foo<T>()` · `class Foo<T>`, Scala `object Foo`). 부름 · 정의와 같은 질의 안에서 단다
    Twin,
    /// 이 정의는 클래스 · 모듈 자신의 메서드다(`@single` — Ruby `def self.m` · `class << self` 안 def). 같은 이름의 인스턴스 메서드와 다른 것이다
    Single,
    /// 이 부름은 클래스 · 모듈 몸의 문장 그 자체다(`@body` — 블록 · 인자 · 메서드 몸 안이 아니다). self 가 그 클래스 · 모듈 자신이다
    Body,
    Embed(usize),
    /// 화면 글의 식(`@page.expr` · `.stmt` · `.wrap` · `.text` · `.hole` — markup.rs)
    Page(crate::markup::Bit),
    /// 인자 · 매개변수 목록(자식 수), 하나 더, 글이 곧 수
    Args,
    Arg,
    Arity,
    Ignore,
}

/// 정의 종류
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Kind {
    Function,
    Method,
    Class,
    Interface,
    Module,
    Type,
    Macro,
    Const,
    Proto,
    /// 애너테이션 원소(Java `@interface` 의 `String key();`) — 받는 쪽 타입을 알 때만 닿는 메서드. 이름만 보는 짐작의 후보가 아니다.
    /// 밖으로는 method 로 적는다
    Element,
    /// 값의 이름(`@def.value` — 변수 · 상수 · enum 원소 · 값 매크로). 찾기에만 나열한다 — 부름의 과녁이 아니다
    Value,
    /// 부름의 과녁이 아닌 형 별칭(`@def.alias`). 찾기에만 나열한다
    Alias,
    /// 함수를 담은 이름(`var h = wrap(func…)` · `load: () => …`). 부름 풀이의 정의(Part.defs)에 들지 않고 정의 표에 `held` 표시로 나간다
    Held,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "function" => Kind::Function,
            "method" => Kind::Method,
            "class" => Kind::Class,
            "interface" => Kind::Interface,
            "module" => Kind::Module,
            "type" => Kind::Type,
            "macro" => Kind::Macro,
            "const" => Kind::Const,
            "proto" => Kind::Proto,
            "element" => Kind::Element,
            "value" => Kind::Value,
            "alias" => Kind::Alias,
            "held" => Kind::Held,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Kind::Function => "function",
            Kind::Method | Kind::Element => "method",
            Kind::Class => "class",
            Kind::Interface => "interface",
            Kind::Module => "module",
            Kind::Type => "type",
            Kind::Macro => "macro",
            Kind::Const => "const",
            Kind::Proto => "proto",
            Kind::Value => "value",
            Kind::Alias => "alias",
            Kind::Held => "function",
        }
    }
    /// 찾기에만 나열하는 종류 — 부름 풀이가 보는 정의에 넣지 않는다
    pub fn list_only(self) -> bool {
        matches!(self, Kind::Value | Kind::Alias | Kind::Held)
    }
    /// 다른 정의를 담는 종류(이름이 한정어가 된다)
    pub fn holds(self) -> bool {
        matches!(self, Kind::Class | Kind::Interface | Kind::Module | Kind::Type)
    }
    /// 부를 수 있는 것(부름의 과녁)
    pub fn callable(self) -> bool {
        matches!(self, Kind::Function | Kind::Method | Kind::Macro | Kind::Proto | Kind::Class | Kind::Element)
    }
}

/// 질의를 푸는 이
pub enum Engine {
    TreeSitter(Query),
    /// Conf.walk
    Own(Matcher),
}

/// `(#kind? @x "a" "b")` · `#not-kind?` · `#in-kind?` · `#not-in-kind?`(바로 위 노드의 종류) — (이름표, 노드 종류, 위 노드를 보는가, 그 종류여야 하는가)
type KindRule = (u32, Vec<u16>, bool, bool);

pub struct Compiled {
    pub engine: Engine,
    pub roles: Vec<Role>,
    /// 노드 종류 번호 → 이름이 보이는 범위인가(ProveRule.scopes)
    pub scopes: Vec<bool>,
    /// 무늬마다 종류 조건. 갈래 `[(a) (b)]` 는 자리마다(못 읽은 자리 ERROR 면 자식 수천 개마다) 갈래 수만큼, 바깥 노드에서 시작하는 무늬는
    /// 그 자식마다 상태를 늘린다 — 뒤가 다 맞은 다음에 종류를 보면 상태가 하나다
    kinds: Vec<Vec<KindRule>>,
}

impl Compiled {
    pub fn patterns(&self) -> usize {
        match &self.engine {
            Engine::TreeSitter(q) => q.pattern_count(),
            Engine::Own(m) => m.count(),
        }
    }

    fn kinds_of(query: &Query, lang: &Language) -> Result<Vec<Vec<KindRule>>, String> {
        (0..query.pattern_count())
            .map(|i| {
                query
                    .general_predicates(i)
                    .iter()
                    .map(|p| match p.args.split_first() {
                        Some((QueryPredicateArg::Capture(c), rest)) if ["kind?", "not-kind?", "in-kind?", "not-in-kind?"].contains(&p.operator.as_ref()) => {
                            let ids = rest.iter().filter_map(|a| if let QueryPredicateArg::String(s) = a { Some(lang.id_for_node_kind(s, true)) } else { None }).collect();
                            Ok((*c, ids, p.operator.ends_with("in-kind?"), !p.operator.starts_with("not-")))
                        }
                        _ => Err(format!("모르는 조건 #{}", p.operator)),
                    })
                    .collect()
            })
            .collect()
    }

    /// 종류 조건을 모두 지키는가
    pub fn fits(&self, m: &QueryMatch) -> bool {
        self.kinds[m.pattern_index].iter().all(|(c, ids, up, want)| m.nodes_for_capture_index(*c).all(|n| if *up { n.parent() } else { Some(n) }.is_some_and(|n| ids.contains(&n.kind_id())) == *want))
    }
}

pub struct Spec {
    pub id: String,
    pub conf: Conf,
    pub tags: String,
    pub fixture: String,
    pub language: Option<Language>,
    /// conf.exts 를 소문자로 바꿔 둔 것 — 파일마다 모든 언어의 확장자를 다시 바꾸지 않는다(read::named)
    pub(crate) exts_low: Vec<String>,
    /// 이 언어를 읽는 법의 지문 — lang.json · tags.scm 의 글 · 문법의 모양(상태 · 노드 종류 · 필드 수). 사실 캐시(cache.rs)가 옛 사실을 못 쓰게 하는 열쇠다
    pub print: u64,
    compiled: OnceLock<Result<Compiled, String>>,
}

impl Spec {
    pub fn family(&self) -> &str {
        if self.conf.family.is_empty() {
            &self.id
        } else {
            &self.conf.family
        }
    }

    pub fn seps(&self) -> Vec<&str> {
        if self.conf.seps.is_empty() {
            vec!["::", "->", ".", ":"]
        } else {
            self.conf.seps.iter().map(String::as_str).collect()
        }
    }

    /// 이은 방식의 등급 — lang.json grades 가 있으면 그것, 없으면 resolve::GRADES
    pub fn grade(&self, strategy: &str) -> &'static str {
        match self.conf.grades.get(strategy).map(String::as_str) {
            Some("EXTRACTED") => "EXTRACTED",
            Some("INFERRED") => "INFERRED",
            Some("AMBIGUOUS") => "AMBIGUOUS",
            _ => crate::resolve::grade(strategy),
        }
    }

    /// 이름 견줄 열쇠(큰 · 작은 글자를 가리지 않는 언어는 작은 글자로)
    pub fn key(&self, name: &str) -> String {
        if self.conf.case_insensitive {
            name.to_lowercase()
        } else {
            name.to_string()
        }
    }

    /// 첫 줄 `#!` 만으로 이 언어가 읽는 파일인가 — 확장자 없는 실행 스크립트(이름으로 맡는 `.bashrc` · `.profile` 은 아니다)
    pub fn runs_only(&self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        !self.conf.shebangs.is_empty() && crate::limits::extensionless(path) && !self.conf.names.iter().any(|n| n == name)
    }

    /// 남이 가져올 수 없는 파일인가(Conf.private_files)
    pub fn private(&self, path: &str) -> bool {
        self.conf.private_files.iter().any(|s| path.ends_with(s.as_str()))
    }

    /// 선언만 적힌 파일인가(Conf.decl_files)
    pub fn declares_only(&self, path: &str) -> bool {
        self.conf.decl_files.iter().any(|s| path.ends_with(s.as_str()))
    }

    /// 질의를 처음 쓸 때 한 번 엮는다 — 틀린 질의는 이 언어만 못 쓴다.
    pub fn compiled(&self, specs: &[Spec]) -> Result<&Compiled, String> {
        self.compiled
            .get_or_init(|| {
                let lang = self.language.as_ref().ok_or_else(|| format!("{}: 모르는 문법 {}", self.id, self.conf.grammar))?;
                if self.tags.trim().is_empty() {
                    return Err(format!("{}: tags.scm 이 비었다", self.id));
                }
                let engine = if self.conf.walk {
                    Engine::Own(Matcher::new(lang, &self.tags).map_err(|e| format!("{}: tags.scm {e}", self.id))?)
                } else {
                    Engine::TreeSitter(Query::new(lang, &self.tags).map_err(|e| format!("{}: tags.scm {}줄 {}칸: {:?} {}", self.id, e.row + 1, e.column + 1, e.kind, e.message))?)
                };
                let roles = match &engine {
                    Engine::TreeSitter(q) => q.capture_names().iter().map(|n| role_of(n, specs)).collect(),
                    Engine::Own(m) => m.names.iter().map(|n| role_of(n, specs)).collect(),
                };
                let wide = self.conf.prove.as_ref().map_or(&[][..], |r| &r.scopes);
                let scopes = if wide.is_empty() { Vec::new() } else { (0..lang.node_kind_count() as u16).map(|k| lang.node_kind_is_named(k) && lang.node_kind_for_id(k).is_some_and(|n| wide.iter().any(|w| w == n))).collect() };
                let kinds = match &engine {
                    Engine::TreeSitter(q) => Compiled::kinds_of(q, lang).map_err(|e| format!("{}: tags.scm {e}", self.id))?,
                    Engine::Own(_) => Vec::new(),
                };
                Ok(Compiled { engine, roles, scopes, kinds })
            })
            .as_ref()
            .map_err(Clone::clone)
    }
}

fn role_of(name: &str, specs: &[Spec]) -> Role {
    if let Some(k) = name.strip_prefix("def.") {
        return Kind::parse(k).map_or(Role::Ignore, Role::Def);
    }
    if let Some(l) = name.strip_prefix("embed.") {
        return specs.iter().position(|s| s.id == l).map_or(Role::Ignore, Role::Embed);
    }
    match name {
        "page.expr" => Role::Page(crate::markup::Bit::Expr),
        "page.stmt" => Role::Page(crate::markup::Bit::Stmt),
        "page.wrap" => Role::Page(crate::markup::Bit::Wrap),
        "page.text" => Role::Page(crate::markup::Bit::Text),
        "page.hole" => Role::Page(crate::markup::Bit::Hole),
        "page.bound" => Role::Page(crate::markup::Bit::Bound),
        "scope" => Role::Scope,
        "package" => Role::Package,
        "bind" => Role::Bind,
        "call" => Role::Call,
        "new" => Role::New,
        "import" => Role::Import,
        "import.late" => Role::ImportLate,
        "import.type" => Role::ImportType,
        "import.use" => Role::ImportUse,
        "name" => Role::Name,
        "recv" => Role::Recv,
        "recv.type" => Role::RecvType,
        "path" => Role::Path,
        "module" => Role::Module,
        "alias" => Role::Alias,
        "item" => Role::Item,
        "item.name" => Role::ItemName,
        "base" => Role::Base,
        "base.extend" => Role::BaseExtend,
        "base.iface" => Role::BaseIface,
        "private" => Role::Private,
        "listed" => Role::Listed,
        "outer" => Role::Outer,
        "owner" => Role::Owner,
        "open" => Role::Open,
        "export" => Role::Export,
        "tail" => Role::Tail,
        "renaming" => Role::Renaming,
        "renamed" => Role::Renamed,
        "selfname" => Role::SelfName,
        "var" => Role::Var,
        "made" => Role::Made,
        "field" => Role::Field,
        "field.bound" => Role::FieldBound,
        "bound" => Role::Bound,
        "bound.file" => Role::BoundFile,
        "value" => Role::Value,
        "hide" => Role::Hide,
        "hide.out" => Role::HideOut,
        "type" => Role::Type,
        "ret" => Role::Ret,
        "rebind" => Role::Rebind,
        "forward" => Role::Forward,
        "global" => Role::Global,
        "local" => Role::Local,
        "member" => Role::Member,
        "from" => Role::From,
        "tparam" => Role::TypeParam,
        "blur" => Role::Blur,
        "blur.not" => Role::Clear,
        "nocall" => Role::NoCall,
        "eager" => Role::Eager,
        "unsure" => Role::Unsure,
        "twin" => Role::Twin,
        "single" => Role::Single,
        "body" => Role::Body,
        "args" => Role::Args,
        "arg" => Role::Arg,
        "arity" => Role::Arity,
        _ => Role::Ignore,
    }
}

/// 질의 글에서 노드(step) 하나에 이름표가 3개를 넘는 곳 — tree-sitter 가 넷째부터 조용히 버린다.
/// 돌려주는 것: (줄, 그 노드에 붙는 이름표 차례대로 — 앞 3개만 산다). query.c 의 붙이는 규칙을 따라 한다:
/// 노드 뒤 이름표는 그 노드에, `( … )` 묶음 뒤는 묶음 첫 노드에, `[ … ]` 뒤는 갈래마다 첫 노드에(갈래 안에서 또 따라 내려감).
/// 술어 `(#eq? @x …)` 안의 @x 는 이름표가 아니다.
pub fn capture_overflow(tags: &str) -> Vec<(usize, Vec<String>)> {
    #[derive(Debug)]
    enum Tok {
        Open(usize),
        Close,
        LBr,
        RBr,
        Str(usize),
        Cap(String),
        Word(String, usize),
        /// 수량자 — 참이면 건너뛸 수 있는 것(? · *)
        Quant(bool),
        Other,
    }
    // 낱말로 자르기(주석 · 글 · 술어는 건너뜀)
    let b: Vec<char> = tags.chars().collect();
    let mut toks: Vec<Tok> = Vec::new();
    let (mut i, mut line) = (0usize, 1usize);
    let word = |c: char| c.is_alphanumeric() || "_-.?!/:".contains(c);
    while i < b.len() {
        let c = b[i];
        match c {
            '\n' => {
                line += 1;
                i += 1;
            }
            ';' => {
                while i < b.len() && b[i] != '\n' {
                    i += 1;
                }
            }
            '"' => {
                let at = line;
                i += 1;
                while i < b.len() && b[i] != '"' {
                    if b[i] == '\\' {
                        i += 1;
                    }
                    if i < b.len() && b[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
                i += 1;
                toks.push(Tok::Str(at));
            }
            '(' => {
                // 술어 (#…) 는 짝 괄호까지 통째로 건너뛴다
                let mut j = i + 1;
                while j < b.len() && b[j].is_whitespace() {
                    j += 1;
                }
                if j < b.len() && b[j] == '#' {
                    let mut depth = 0i32;
                    while i < b.len() {
                        match b[i] {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    i += 1;
                                    break;
                                }
                            }
                            '"' => {
                                i += 1;
                                while i < b.len() && b[i] != '"' {
                                    if b[i] == '\\' {
                                        i += 1;
                                    }
                                    i += 1;
                                }
                            }
                            '\n' => line += 1,
                            _ => {}
                        }
                        i += 1;
                    }
                    continue;
                }
                toks.push(Tok::Open(line));
                i += 1;
            }
            ')' => {
                toks.push(Tok::Close);
                i += 1;
            }
            '[' => {
                toks.push(Tok::LBr);
                i += 1;
            }
            ']' => {
                toks.push(Tok::RBr);
                i += 1;
            }
            '@' => {
                let s = i + 1;
                i += 1;
                while i < b.len() && word(b[i]) {
                    i += 1;
                }
                toks.push(Tok::Cap(b[s..i].iter().collect()));
            }
            '*' | '+' | '?' => {
                toks.push(Tok::Quant(c != '+'));
                i += 1;
            }
            c if c.is_whitespace() => i += 1,
            c if word(c) || c == '!' => {
                let s = i;
                i += 1;
                while i < b.len() && word(b[i]) {
                    i += 1;
                }
                let w: String = b[s..i].iter().collect();
                toks.push(Tok::Word(w, line));
            }
            _ => {
                toks.push(Tok::Other);
                i += 1;
            }
        }
    }
    // 노드(step)마다 붙은 이름표와 줄
    struct Step {
        line: usize,
        caps: Vec<String>,
    }
    let mut steps: Vec<Step> = Vec::new();
    // 한 패턴(노드 · 묶음 · 갈래)을 읽고 그 "첫 노드들"을 돌려준다. 수량자 ? · * 가 붙은 첫 것은 다음 것의 첫 노드도 받는다(건너뛸 수 있어서).
    fn elem(t: &[Tok], p: &mut usize, steps: &mut Vec<Step>) -> Option<(Vec<usize>, bool)> {
        let (firsts, optional) = match t.get(*p)? {
            Tok::Open(l) => {
                let l = *l;
                *p += 1;
                match t.get(*p) {
                    // 묶음 ((a) (b)) · ("x" …) · ([…] …)
                    Some(Tok::Open(_) | Tok::Str(_) | Tok::LBr) => {
                        let f = seq(t, p, steps, false);
                        if matches!(t.get(*p), Some(Tok::Close)) {
                            *p += 1;
                        }
                        (f, false)
                    }
                    _ => {
                        // 이름 있는 노드 (kind …) · (_ …)
                        let me = steps.len();
                        steps.push(Step { line: l, caps: Vec::new() });
                        if matches!(t.get(*p), Some(Tok::Word(..))) {
                            *p += 1;
                        }
                        seq(t, p, steps, true);
                        if matches!(t.get(*p), Some(Tok::Close)) {
                            *p += 1;
                        }
                        (vec![me], false)
                    }
                }
            }
            Tok::LBr => {
                *p += 1;
                let mut f = Vec::new();
                while !matches!(t.get(*p), Some(Tok::RBr) | None) {
                    match elem(t, p, steps) {
                        Some((x, _)) => f.extend(x),
                        None => *p += 1,
                    }
                }
                *p += 1;
                (f, false)
            }
            Tok::Str(l) | Tok::Word(_, l) => {
                let l = *l;
                if let Tok::Word(w, _) = &t[*p] {
                    if w.ends_with(':') || w.starts_with('!') || w == "." {
                        return None;
                    }
                }
                *p += 1;
                steps.push(Step { line: l, caps: Vec::new() });
                (vec![steps.len() - 1], false)
            }
            _ => return None,
        };
        let mut optional = optional;
        while let Some(tk) = t.get(*p) {
            match tk {
                Tok::Quant(skip) => optional |= *skip,
                Tok::Cap(c) => {
                    for &s in &firsts {
                        steps[s].caps.push(c.clone());
                    }
                }
                _ => break,
            }
            *p += 1;
        }
        Some((firsts, optional))
    }
    // 차례로 놓인 패턴들(노드 안 자식 · 묶음 안). 첫 노드들을 돌려준다.
    fn seq(t: &[Tok], p: &mut usize, steps: &mut Vec<Step>, _in_node: bool) -> Vec<usize> {
        let mut firsts: Vec<usize> = Vec::new();
        let mut open = true; // 아직 첫 자리(앞 것이 모두 건너뛸 수 있음)
        while let Some(tk) = t.get(*p) {
            match tk {
                Tok::Close | Tok::RBr => break,
                Tok::Word(w, _) if w.ends_with(':') || w.starts_with('!') || w == "." => *p += 1,
                Tok::Other | Tok::Quant(_) | Tok::Cap(_) => *p += 1,
                _ => match elem(t, p, steps) {
                    Some((f, optional)) => {
                        if open {
                            firsts.extend(f);
                            open = optional;
                        }
                    }
                    None => *p += 1,
                },
            }
        }
        firsts
    }
    let mut p = 0;
    while p < toks.len() {
        if elem(&toks, &mut p, &mut steps).is_none() {
            p += 1;
        }
    }
    steps.into_iter().filter(|s| s.caps.len() > 3).map(|s| (s.line, s.caps)).collect()
}

include!(concat!(env!("OUT_DIR"), "/queries.rs"));

/// 언어 설명들 — dir 이 있으면 그 폴더(queries/<언어>/…)에서, 없으면 박아 넣은 것.
pub fn load(dir: Option<&Path>) -> Result<Vec<Spec>, String> {
    let mut raw: Vec<(String, String, String, String)> = Vec::new();
    match dir {
        Some(d) => {
            let rd = std::fs::read_dir(d).map_err(|e| format!("{}: {e}", d.display()))?;
            for e in rd.flatten() {
                let p = e.path();
                let conf = p.join("lang.json");
                if !conf.is_file() {
                    continue;
                }
                let id = e.file_name().to_string_lossy().into_owned();
                let read = |n: &str| std::fs::read_to_string(p.join(n)).unwrap_or_default();
                raw.push((id, read("lang.json"), read("tags.scm"), read("fixture.txt")));
            }
        }
        None => raw.extend(EMBEDDED.iter().map(|(id, c, t, f)| (id.to_string(), c.to_string(), t.to_string(), f.to_string()))),
    }
    raw.sort_by(|a, b| a.0.cmp(&b.0));
    raw.into_iter()
        .map(|(id, conf, tags, fixture)| {
            let parsed: Conf = serde_json::from_str(&conf).map_err(|e| format!("{id}/lang.json: {e}"))?;
            let language = crate::grammars::language(&parsed.grammar);
            let shape = language.as_ref().map_or([0; 4], |l| [l.abi_version(), l.node_kind_count(), l.field_count(), l.parse_state_count()]);
            let print = crate::cache::hash128(&[id.as_bytes(), b"\0", conf.as_bytes(), b"\0", tags.as_bytes(), b"\0", &shape.iter().flat_map(|n| (*n as u64).to_le_bytes()).collect::<Vec<u8>>()].concat());
            Ok(Spec { id, exts_low: lowered(&parsed.exts), conf: parsed, tags, fixture, language, print: (print as u64) ^ ((print >> 64) as u64), compiled: OnceLock::new() })
        })
        .collect()
}

pub(crate) fn lowered(exts: &[String]) -> Vec<String> {
    exts.iter().map(|e| e.to_lowercase()).collect()
}

/// 이 파일을 맡을 언어(확장자 · 파일 이름, 겹치면 sniff · priority). head = 파일 앞부분(sniff 용).
/// 글이 아닌 파일 — head 에 NUL 바이트가 있고 UTF-8 로도 맞지 않는 것(read_text 가 바꿔 넣은 U+FFFD, MPEG-TS 동영상 .ts · 묶은 파일)은
/// 어떤 언어로도 맡지 않는다. NUL 만으로는 가르지 않는다: 글 안에 NUL 을 그대로 쓴 소스가 있다(한 TSX 저장소의 템플릿 글 `${a}\0${b}`).
pub fn pick(specs: &[Spec], path: &str, head: &str) -> Option<usize> {
    if head.contains('\0') && head.contains('\u{FFFD}') {
        return None;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_lowercase();
    // 파일마다 모든 언어의 확장자와 견준다 — 글을 새로 만들지 않는다
    let ends = |e: &String| lower.len() >= e.len() && lower.as_bytes()[lower.len() - e.len()..].eq_ignore_ascii_case(e.as_bytes());
    let hits = |s: &Spec| s.language.is_some() && (s.conf.exts.iter().any(ends) || s.conf.names.iter().any(|n| n == name));
    // sniff 는 이 파일을 맡겠다는 언어가 둘 이상일 때만 본다(.h 는 C · C++ · ObjC — .cpp 는 C++ 하나라 늘 맡는다).
    // sniff_alone 의 확장자(Verilog .v · Pascal .pp)는 하나만 맡아도 본다 — 문법 읽개가 모르는 언어(Coq · Puppet)와 겹친다
    let claimers = specs.iter().filter(|s| hits(s)).count();
    // 이름으로는 아무도 맡지 않는 확장자 없는 파일은 첫 줄 #! 로(`bin/deploy` · `.githooks/pre-commit`)
    if claimers == 0 && crate::limits::extensionless(path) {
        let run = crate::limits::interpreter(head.as_bytes())?;
        return specs.iter().position(|s| s.language.is_some() && s.conf.shebangs.iter().any(|x| x == run));
    }
    let contested = claimers > 1;
    let mut best: Option<(i32, usize)> = None;
    for (i, s) in specs.iter().enumerate() {
        if !hits(s) {
            continue;
        }
        let must = contested || s.conf.sniff_alone.iter().any(ends);
        if must && !s.conf.sniff.is_empty() && !s.conf.sniff.iter().any(|x| head.contains(x.as_str())) {
            continue;
        }
        // 확장자가 긴 쪽(.d.ts 가 .ts 보다)이 먼저, 다음은 priority
        let len = s.conf.exts.iter().filter(|e| ends(e)).map(|e| e.len() as i32).max().unwrap_or(100);
        let score = len * 1000 + s.conf.priority;
        if best.is_none_or(|(b, _)| score > b) {
            best = Some((score, i));
        }
    }
    best.map(|(_, i)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_shell_list_matches_the_shebangs_of_the_queries() {
        let mut have: Vec<String> = load(None).unwrap().iter().flat_map(|s| s.conf.shebangs.clone()).collect();
        have.sort();
        have.dedup();
        assert_eq!(have, crate::limits::SHELLS, "limits::SHELLS 를 queries 의 shebangs 에 맞춘다(서버가 확장자 없는 셸을 이것으로 가린다)");
    }

    #[test]
    fn pick_takes_extensionless_shell_scripts_by_their_first_line() {
        let specs = load(None).unwrap();
        let id = |path: &str, head: &str| pick(&specs, path, head).map(|i| specs[i].id.as_str());
        for first in ["#!/bin/sh", "#!/bin/bash -e", "#! /usr/bin/env bash", "#!/usr/bin/env -S bash -eu", "#!/usr/bin/env LC_ALL=C sh", "#!/usr/local/bin/zsh", "#!/bin/ksh", "#!/bin/dash", "#!/bin/ash"] {
            assert_eq!(id("bin/tool", &format!("{first}\necho hi\n")), Some("bash"), "{first}");
        }
        assert_eq!(id(".githooks/pre-commit", "#!/bin/sh\n"), Some("bash"));
        for first in ["#!/usr/bin/env python3", "#!/usr/bin/fish", "#!/bin/csh", "#!/usr/bin/env", "#!", "plain text", " #!/bin/sh"] {
            assert_eq!(id("bin/tool", &format!("{first}\necho hi\n")), None, "{first}");
        }
        // 확장자가 있거나 이름으로 맡는 파일은 첫 줄을 보지 않는다
        assert_eq!(id("notes.txt", "#!/bin/sh\n"), None);
        assert_eq!(id("Makefile", "#!/bin/sh\n"), Some("makefile"));
        // 둘째 줄의 #! 은 첫 줄이 아니다
        assert_eq!(id("bin/tool", "\n#!/bin/sh\n"), None);
    }

    #[test]
    fn pick_skips_binary_files_and_sniffs_extensions_other_tools_share() {
        let specs = load(None).unwrap();
        let id = |path: &str, head: &str| pick(&specs, path, head).map(|i| specs[i].id.as_str());
        // 글이 아닌 파일 — MPEG-TS 동영상 .ts(0x47 동기 바이트 · NUL · UTF-8 이 아닌 바이트)는 TypeScript 로 읽지 않는다
        let video = String::from_utf8_lossy(b"G@\x00\x10\x00\x00\xb0\x0d\x00\x01\xc1\x00\x00\xff\xfe").into_owned();
        assert_eq!(id("media/seg000.ts", &video), None);
        assert_eq!(id("src/a.ts", "export const a = 1;\n"), Some("typescript"));
        // 글 안에 NUL 을 그대로 쓴 소스(UTF-8 로는 맞음)는 그대로 읽는다
        assert_eq!(id("src/key.tsx", "export const key = (a: string, b: string) => `${a}\u{0}${b}`;\n"), Some("tsx"));
        // .v 는 Verilog 하나만 맡지만 Coq 도 쓴다 — Verilog 낱말이 없으면 맡지 않는다(.sv 는 SystemVerilog 뿐이라 그대로)
        assert_eq!(id("theories/Monad.v", "Require Import List.\nDefinition f (n : nat) := n.\n"), None);
        assert_eq!(id("rtl/counter.v", "module counter(input clk);\nendmodule\n"), Some("verilog"));
        assert_eq!(id("rtl/defs.vh", "`ifndef DEFS_VH\n`define WIDTH 8\n`endif\n"), Some("verilog"));
        assert_eq!(id("rtl/plain.sv", "// 비어 있음\n"), Some("verilog"));
        // .pp 는 Free Pascal 과 Puppet · Pollen 이 함께 쓴다 — Pascal 낱말이 있어야 맡는다(.pas 는 그대로)
        assert_eq!(id("manifests/init.pp", "class nginx {\n  package { 'nginx': ensure => installed }\n}\n"), None);
        assert_eq!(id("pollen/index.html.pp", "#lang pollen\n◊(define (f x) x)\n"), None);
        assert_eq!(id("src/units.pp", "unit units;\ninterface\nimplementation\nend.\n"), Some("pascal"));
        assert_eq!(id("src/plain.pas", "// 비어 있음\n"), Some("pascal"));
    }
}
