//! 찾기(find)가 함수 · 클래스 말고도 나열하는 정의 — 읽개는 `@listed` 를 단 정의에 `defs --ends` 의 여덟째 칸 `listed` 를 적는다.
//! 몸 없는 선언(proto) · 값의 이름(value) · 형 별칭(alias)은 표시 없이도 나열되므로 여기서는 종류 칸만 본다. 함수를 담은 이름은 `held` 로 적힌다.

mod common;

use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::resolve::{self, ResolveOpts};
use code_lanes_tsread::{report, spec};

/// 파일들을 읽어 정의 표(--ends)를 (파일, 줄, 종류, 이름, 여덟째 칸) 로
fn rows(files: &[(&str, &str)], ends: bool) -> Vec<(String, u32, String, String, String)> {
    let owned: Vec<(String, String)> = files.iter().map(|(f, t)| (f.to_string(), t.to_string())).collect();
    let facts = common::facts(&owned);
    let specs = spec::load(None).unwrap();
    let (text, _) = report::defs_tsv(&specs, &facts, ends);
    text.lines()
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            (c[0].to_string(), c[1].parse().unwrap(), c[2].to_string(), c[3].to_string(), c.get(7).copied().unwrap_or("").to_string())
        })
        .collect()
}

fn row(file: &str, line: u32, kind: &str, name: &str, mark: &str) -> (String, u32, String, String, String) {
    (file.into(), line, kind.into(), name.into(), mark.into())
}

#[test]
fn lua_local_functions_are_listed_but_plain_locals_are_not() {
    let src = "local M = {}\nlocal function helper(x) return x end\nfunction M.pub(x) return helper(x) end\nlocal g = function(y) return y end\nlocal v = 1\nreturn M\n";
    let got = rows(&[("a.lua", src)], true);
    assert_eq!(got, vec![row("a.lua", 1, "value", "M", ""), row("a.lua", 2, "const", "helper", "listed"), row("a.lua", 3, "method", "pub", ""), row("a.lua", 4, "const", "g", "listed"), row("a.lua", 5, "value", "v", "")]);
}

#[test]
fn matlab_later_functions_are_listed_but_variables_are_not() {
    let src = "function r = main(x)\n  r = sub1(x);\nend\nfunction r = sub1(x)\n  r = x;\nend\n";
    let got = rows(&[("a.m", src)], true);
    // 첫 함수는 그대로 function, 뒤 함수는 const + listed, 매개변수 · 돌려주는 값 · 대입한 변수는 표시가 없다
    assert!(got.contains(&row("a.m", 1, "function", "main", "")), "{got:?}");
    assert!(got.contains(&row("a.m", 4, "const", "sub1", "listed")), "{got:?}");
    for (_, _, kind, name, mark) in &got {
        if kind == "const" && matches!(name.as_str(), "r" | "x") {
            assert_eq!(mark, "", "{name}");
        }
    }
}

#[test]
fn clojure_def_values_are_listed() {
    let got = rows(&[("a.clj", "(ns a)\n(def foo 12)\n(defn bar [x] x)\n")], true);
    assert_eq!(got, vec![row("a.clj", 2, "const", "foo", "listed"), row("a.clj", 3, "function", "bar", "")]);
}

#[test]
fn typescript_type_aliases_and_enums_are_listed_but_object_literals_are_not() {
    let src = "export type Foo = string | number;\ntype Bar = { a: number };\nexport enum Color { Red, Green }\nexport interface Shape { area(): number }\nconst api = { go() {} };\n";
    let got = rows(&[("a.ts", src)], true);
    for (line, name) in [(1, "Foo"), (2, "Bar"), (3, "Color")] {
        assert!(got.contains(&row("a.ts", line, "type", name, "listed")), "{name}: {got:?}");
    }
    // 객체 글(`const api = {…}`)은 타입이 아니다 — 표시 없는 type
    assert!(got.contains(&row("a.ts", 5, "type", "api", "")), "{got:?}");
    assert!(got.contains(&row("a.ts", 4, "interface", "Shape", "")), "{got:?}");
}

#[test]
fn ocaml_interface_modules_are_listed_and_specs_are_protos() {
    let got = rows(&[("a.mli", "val f : int -> int\nmodule M : sig\n  val g : int\nend\n")], true);
    assert!(got.contains(&row("a.mli", 1, "proto", "f", "")), "{got:?}");
    assert!(got.contains(&row("a.mli", 2, "module", "M", "listed")), "{got:?}");
}

#[test]
fn ada_packages_are_listed_and_specs_are_protos() {
    let src = "package Pkg is\n   procedure Run;\n   function Size return Natural;\nend Pkg;\n";
    let got = rows(&[("pkg.ads", src)], true);
    assert!(got.contains(&row("pkg.ads", 1, "module", "Pkg", "listed")), "{got:?}");
    assert!(got.contains(&row("pkg.ads", 2, "proto", "Run", "")), "{got:?}");
}

#[test]
fn the_listed_mark_is_only_in_the_ends_table() {
    let files = [("a.lua", "local function helper(x) return x end\n"), ("a.ts", "type Foo = string;\n")];
    for (_, _, _, _, mark) in rows(&files, false) {
        assert_eq!(mark, "");
    }
    let text = |ends| {
        let owned: Vec<(String, String)> = files.iter().map(|(f, t)| (f.to_string(), t.to_string())).collect();
        report::defs_tsv(&spec::load(None).unwrap(), &common::facts(&owned), ends).0
    };
    // 표시가 없는 표(--ends 없음)는 여섯 칸 그대로
    assert!(text(false).lines().all(|l| l.matches('\t').count() == 5), "{}", text(false));
    assert!(text(true).lines().all(|l| l.ends_with("\tlisted") && l.matches('\t').count() == 7), "{}", text(true));
}

#[test]
fn ruby_reopened_modules_are_listed_in_every_file() {
    let a = "module Rack\n  module Auth\n    class Handler\n    end\n  end\nend\n";
    let b = "module Rack\n  VERSION = 1\nend\n";
    let got = rows(&[("lib/a.rb", a), ("lib/b.rb", b)], true);
    for (file, line, name) in [("lib/a.rb", 1, "Rack"), ("lib/a.rb", 2, "Auth"), ("lib/b.rb", 1, "Rack")] {
        assert!(got.contains(&row(file, line, "module", name, "listed")), "{file}:{line} {name}: {got:?}");
    }
    assert!(got.contains(&row("lib/a.rb", 3, "class", "Handler", "")), "{got:?}");
    // include · extend 한 모듈도 같은 줄이 한 번만, 표시를 지니고
    let c = "module Mixed\n  include Comparable\nend\n";
    let got = rows(&[("lib/c.rb", c)], true);
    assert_eq!(got.iter().filter(|r| r.3 == "Mixed").collect::<Vec<_>>(), vec![&row("lib/c.rb", 1, "module", "Mixed", "listed")], "{got:?}");
}

#[test]
fn crystal_reopened_modules_are_listed_in_every_file() {
    let a = "module Kemal\n  class Config\n  end\nend\n";
    let b = "module Kemal\n  module Auth\n  end\nend\n";
    let got = rows(&[("src/a.cr", a), ("src/b.cr", b)], true);
    for (file, line, name) in [("src/a.cr", 1, "Kemal"), ("src/b.cr", 1, "Kemal"), ("src/b.cr", 2, "Auth")] {
        assert!(got.contains(&row(file, line, "module", name, "listed")), "{file}:{line} {name}: {got:?}");
    }
}

#[test]
fn cpp_test_macro_lines_are_not_function_definitions() {
    // gtest · Catch2 · Boost.Test 의 시험 매크로는 함수 머리처럼 읽히지만 정의가 아니다 — 안의 일반 함수는 그대로
    let src = "TEST_F(DBTest, Empty) {\n  Run();\n}\nTEST(CRC, Values) { Run(); }\nTEST_CASE(\"adds\") { Run(); }\nBOOST_AUTO_TEST_CASE(basic) { Run(); }\nvoid Run() {}\nint Total(int x) { return x; }\n";
    let got = rows(&[("db/a_test.cc", src)], false);
    let names: Vec<&str> = got.iter().filter(|r| r.2 == "function").map(|r| r.3.as_str()).collect();
    assert_eq!(names, vec!["Run", "Total"], "{got:?}");
}

#[test]
fn groovy_spock_feature_methods_are_not_named_def() {
    // def '문자열'() { … } — 이름이 문자열이라 키워드 def 가 이름으로 나오던 것
    let src = "class FooSpec extends Spock {\n    def 'nested view without closure'() {\n        expect:\n        true\n    }\n\n    def \"double quoted\"() {\n        given:\n        def x = 1\n    }\n\n    def plain() {\n        1\n    }\n}\n";
    let got = rows(&[("src/test/FooSpec.groovy", src)], false);
    assert!(got.iter().all(|r| r.3 != "def"), "{got:?}");
    assert!(got.contains(&row("src/test/FooSpec.groovy", 12, "method", "plain", "")), "{got:?}");
    assert!(got.contains(&row("src/test/FooSpec.groovy", 1, "class", "FooSpec", "")), "{got:?}");
}

#[test]
fn private_class_member_names_keep_their_hash() {
    // `#name` 비공개 멤버는 이름에 # 가 든 채로 나간다(astro · js · ts 같음) — 이름 칸이 비면 안 된다
    let src = "class Tabs {\n  #persist(label) {\n    return label;\n  }\n  static #getLabel(tab) {\n    return tab;\n  }\n  run() {}\n}\n";
    for file in ["a.ts", "a.js"] {
        let got = rows(&[(file, src)], false);
        for (line, name) in [(2, "#persist"), (5, "#getLabel")] {
            assert!(got.iter().any(|r| r.1 == line && r.2 == "method" && r.3 == name), "{file} {name}: {got:?}");
        }
    }
}

#[test]
fn listed_only_types_are_listed_but_never_become_call_targets() {
    // type · enum 은 찾기에 나열하려고만 읽는다 — 풀이가 그 줄로 부름을 잇지 않는다(`new NS.X()` 가 별칭 줄로 가던 것)
    let sc = "class CircleShape {\n  constructor(public name: string) {}\n}\ntype CircleShapeType = CircleShape;\n\nexport class Drawing {\n  declare static CircleShape: typeof CircleShape;\n}\nexport namespace Drawing {\n  export type CircleShape = CircleShapeType;\n}\nexport enum Color { Red, Green }\n";
    let files: Vec<(String, String)> = vec![("sc.ts".into(), sc.into()), ("use.ts".into(), "import { Drawing, Color } from './sc';\nconst a = new Drawing.CircleShape('x');\nconst c = Color.Red;\n".into())];
    let facts = common::facts(&files);
    let specs = spec::load(None).unwrap();
    let table = report::tsv(&resolve::resolve(&specs, &facts, &ResolveOpts::default(), &mut Laps::default()));
    assert!(!table.contains("\tcall\t"), "별칭 줄로 잇지 않는다: {table}");
    let (defs, _) = report::defs_tsv(&specs, &facts, true);
    for want in ["sc.ts\t4\ttype\tCircleShapeType\t\ttypescript\t4\tlisted", "sc.ts\t10\ttype\tCircleShape\tDrawing\ttypescript\t10\tlisted", "sc.ts\t12\ttype\tColor\t\ttypescript\t12\tlisted"] {
        assert!(defs.lines().any(|l| l == want), "{want}\n{defs}");
    }
}

#[test]
fn groovy_same_name_methods_are_picked_by_argument_count() {
    // 같은 클래스의 겹이름(인자 수가 다름)은 부름의 인자 수로 가른다. 기본값 있는 매개변수는 빼도 되는 자리로 센다
    let text = "=== src/A.groovy\npackage src\n\nclass A {\n    static String details() { 'x' }\n\n    static String details(List items) { 'y' }\n\n    void warn(String message, String more = 'z') {}\n\n    void warn() {}\n}\n=== src/B.groovy\npackage src\n\nimport src.A\n\nclass B {\n    void run(list, A a) {\n        A.details(list)\n        A.details()\n        a.warn('m')\n        a.warn()\n    }\n}\n";
    let specs = spec::load(None).unwrap();
    let (rows, notes) = code_lanes_tsread::fixture::rows_of(&specs, text);
    assert!(notes.is_empty(), "{notes:?}");
    let mut got: Vec<String> = rows.iter().filter(|r| r.kind == "call").map(|r| format!("{} {} > {}", r.name, r.line, r.defline.unwrap_or(0))).collect();
    got.sort();
    let want = ["details 7 > 6", "details 8 > 4", "warn 10 > 10", "warn 9 > 8"];
    assert_eq!(got, want.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "인자 수가 맞는 정의로: {rows:?}");
}

#[test]
fn bicep_declarations_are_listed_consts_and_modules() {
    // param · var · resource · output 은 이 파일 안 이름(const), module 은 module — 모두 찾기에 나열만 한다(클래스로 올리면 파일 안 모호 이음이 번진다)
    let src = "param name string\nvar prefix = 'x'\nresource sa 'Microsoft.Storage/storageAccounts@2021-09-01' = {\n  name: name\n}\nmodule net './n.bicep' = {\n  name: 'net'\n}\noutput id string = sa.id\nfunc f(a string) string => a\n";
    let got = rows(&[("a.bicep", src)], true);
    for (line, kind, name) in [(1, "const", "name"), (2, "const", "prefix"), (3, "const", "sa"), (6, "module", "net"), (9, "const", "id")] {
        assert!(got.contains(&row("a.bicep", line, kind, name, "listed")), "{name}: {got:?}");
    }
    assert!(got.contains(&row("a.bicep", 10, "function", "f", "")), "{got:?}");
}

#[test]
fn bicep_declarations_inside_unread_regions_are_still_listed() {
    // 타입 끝 ? 뒤 줄바꿈의 import 를 문법이 삼항식으로 읽어 그 뒤 선언 머리가 오류 속에 든다 — 그래도 이름을 나열한다
    let src = "param links string?\n\nimport { lockType } from 'br/public:avm/utl/types/avm-common-types:0.6.1'\n@description('lock')\nparam lock lockType?\n\nimport { roleType } from 'br/public:avm/utl/types/avm-common-types:0.6.1'\n@description('roles')\nparam roleAssignments roleType[]?\n\nvar builtInRoleNames = {\n  Contributor: 'x'\n}\n";
    let got = rows(&[("a.bicep", src)], true);
    for (line, name) in [(1, "links"), (5, "lock"), (9, "roleAssignments"), (11, "builtInRoleNames")] {
        assert!(got.iter().any(|r| r.1 == line && r.2 == "const" && r.3 == name && r.4 == "listed"), "{name}: {got:?}");
    }
}

#[test]
fn qml_properties_elisp_variables_racket_values_and_fsharp_lets_are_listed() {
    let q = rows(&[("a.qml", "import QtQuick\nItem {\n  property int count: 0\n  function inc() { count++ }\n}\n")], true);
    assert!(q.contains(&row("a.qml", 3, "const", "count", "listed")), "{q:?}");
    let e = rows(&[("a.el", "(defvar my-var 1)\n(defcustom my-opt 2 \"doc\")\n(defvar declared-only)\n(defun f () 1)\n")], true);
    assert!(e.contains(&row("a.el", 1, "const", "my-var", "listed")) && e.contains(&row("a.el", 2, "const", "my-opt", "listed")), "{e:?}");
    // 값 없는 앞선언은 정의가 아니다
    assert!(!e.iter().any(|r| r.3 == "declared-only"), "{e:?}");
    let r = rows(&[("a.rkt", "#lang racket\n(define top-val 42)\n(define (g)\n  (define inner 1)\n  inner)\n")], true);
    assert!(r.contains(&row("a.rkt", 2, "const", "top-val", "listed")), "{r:?}");
    // 함수 안 define 은 지역 이름이다
    assert!(!r.iter().any(|x| x.3 == "inner"), "{r:?}");
    let f = rows(&[("a.fs", "module M\n\nlet value = 42\nlet f x = x\n")], true);
    assert!(f.contains(&row("a.fs", 3, "const", "value", "listed")), "{f:?}");
}

#[test]
fn clojure_defmethod_and_ocaml_module_substitution_are_listed() {
    let c = rows(&[("a.clj", "(ns a)\n(defmulti area :shape)\n(defmethod area :circle [{:keys [r]}] r)\n")], true);
    assert!(c.contains(&row("a.clj", 2, "function", "area", "")) && c.contains(&row("a.clj", 3, "const", "area", "listed")), "{c:?}");
    let o = rows(&[("a.mli", "module Uchar := Uchar0\nval f : int -> int\n")], true);
    assert!(o.contains(&row("a.mli", 1, "module", "Uchar", "listed")) && o.contains(&row("a.mli", 2, "proto", "f", "")), "{o:?}");
}

#[test]
fn groovy_empty_single_quote_strings_do_not_swallow_the_file() {
    // 문법이 `''` 를 못 읽어 파일 전체가 못 읽은 자리가 되던 것 — 코드 자리의 `''` 는 같은 길이의 `""` 로 읽는다. 글 · 주석 · 세겹따옴표 안은 그대로
    let src = "class A {\n  String x = ''\n  void foo(String p = '') { y() }\n  // don't '' touch\n  void bar() { def s = \"it''s\"; def t = '''a '' b'''; z('') }\n  void baz() {}\n}\n";
    let got = rows(&[("a.groovy", src)], true);
    for (line, name) in [(3, "foo"), (5, "bar"), (6, "baz")] {
        assert!(got.iter().any(|r| r.1 == line && r.3 == name), "{name}: {got:?}");
    }
}

#[test]
fn groovy_double_quoted_method_names_do_not_swallow_the_file() {
    // Spock 시험의 기능 이름 `def "이름"() { … }` · `def '이름'() { … }` 가 필드 뒤에 오면 문법이 클래스 전체를 못 읽은 자리로 삼키던 것 — 메서드 이름 자리의 글만 읽기 전에 `_Q___` 로 바꾸고
    // 질의는 그 이름을 정의로 치지 않는다. 본문 안의 글(`$` 보간 포함)과 주석 안은 그대로다.
    let src = "class FooSpec {\n  Svc svc\n  def \"first feature\"() {\n    expect:\n    x = \"a ${b} c\"\n  }\n  // def \"doc\"() {\n  def plain() { y() }\n  private void 'other one' () { z() }\n  def \"한글 이름\"() { w() }\n}\n";
    let got = rows(&[("FooSpec.groovy", src)], true);
    assert!(got.iter().any(|r| r.1 == 1 && r.2 == "class" && r.3 == "FooSpec"), "{got:?}");
    assert!(got.iter().any(|r| r.1 == 8 && r.3 == "plain"), "{got:?}");
    assert!(got.iter().all(|r| r.3 != "def" && !r.3.starts_with("_Q")), "{got:?}");
    // 작은따옴표 이름도 필드 뒤에서는 같다(공백 한 칸 낀 `'이름' ()` 포함)
    let single = "class BarSpec {\n  Svc svc\n  def 'only one' () {\n    given:\n    svc.g() >> 1\n  }\n  def tail() { q() }\n}\n";
    let got = rows(&[("BarSpec.groovy", single)], true);
    assert!(got.iter().any(|r| r.1 == 1 && r.2 == "class" && r.3 == "BarSpec"), "{got:?}");
    assert!(got.iter().any(|r| r.1 == 7 && r.3 == "tail"), "{got:?}");
}

#[test]
fn scheme_outer_values_are_listed_but_locals_and_name_lists_are_not() {
    let src = "(define-library (a b)\n (begin\n  (define limit 10)\n  (define (f x)\n   (define step 1)\n   (define go (make x))\n   (go step)))\n (cond-expand\n  (gauche (begin (define shown display)))\n  (else (begin (define made (make 1))))))\n(define-record-type point (make-point x) point?)\n(define index '((define-record-type (scheme base)) (map (scheme base))))\n(define-record-type empty)\n";
    let mut got = rows(&[("a.sld", src)], true);
    got.sort();
    let want = [
        row("a.sld", 3, "const", "limit", "listed"),
        row("a.sld", 4, "function", "f", ""),
        row("a.sld", 9, "const", "shown", "listed"),
        row("a.sld", 10, "function", "made", ""),
        row("a.sld", 11, "function", "make-point", ""),
        row("a.sld", 11, "function", "point?", ""),
        row("a.sld", 11, "type", "point", "listed"),
        row("a.sld", 12, "const", "index", "listed"),
        row("a.sld", 13, "type", "empty", "listed"),
    ];
    // 함수 안 step · go 는 지역 이름이고, 자료 목록 안 (define-record-type (scheme base)) 는 이름을 늘어놓은 것이다
    assert_eq!(got, want);
}

/// 값의 이름 · 형 별칭 · 함수를 담은 이름만 `줄 이름` · `줄 type 이름` · `줄 fn 이름` 으로(이름은 담는 곳까지)
fn kept(file: &str, src: &str) -> Vec<String> {
    let facts = common::facts(&[(file.to_string(), src.to_string())]);
    let (text, _) = report::defs_tsv(&spec::load(None).unwrap(), &facts, true);
    text.lines()
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let what = match (c[2], c.get(7)) {
                ("value", _) => "",
                ("alias", _) => "type ",
                (_, Some(&"held")) => "fn ",
                _ => return None,
            };
            Some(format!("{} {what}{}{}{}", c[1], c[4], if c[4].is_empty() { "" } else { "." }, c[3]))
        })
        .collect()
}

/// 언어마다 맨 위 변수 · 상수 · enum 원소 · 형 별칭 · 함수를 담은 이름. 함수 안의 지역 값 · 클래스의 보통 필드 · 가져온 모듈은 없어야 한다
#[test]
fn file_and_class_level_names_are_listed_and_locals_are_not() {
    let cases: &[(&str, &str, &[&str])] = &[
        (
            "a.go",
            "package a\n\nimport \"x/y\"\n\nvar h = wrap(func(w int) {\n\tvar loc = 1\n})\nvar k = y.Wrap(1, func() {})\nvar err1, err2 = 1, 2\nvar v = other.Do(func() {})\nconst (\n\tA = iota\n\tB\n)\nvar cmd = &T{\n\tRun: func() { m := T{Run: func() {}} },\n\tN:   1,\n}\nvar _ = 1\n",
            &["5 fn h", "8 fn k", "9 err1", "9 err2", "10 v", "12 A", "13 B", "15 cmd", "16 fn cmd.Run"],
        ),
        (
            "a.ts",
            "import * as z from 'z';\nimport { withUser, IDS } from 'w';\nexport const get = withUser(async () => { const loc = 1; });\nconst s = z.custom(() => 1), ids = IDS.map(x => x.id), p = new Promise(r => r(1));\nexport const { a, b } = make();\nconst r = { load: withUser(async () => { const o = { deep: () => 1 }; }), n: 1 };\nclass C { static K = 1; f = 2; }\nenum E { X, Y = 2 }\nfunction f() { const loc = () => 1; }\nlet late: number;\n",
            &["3 fn get", "4 ids", "4 p", "4 fn s", "5 a", "5 b", "6 r", "6 fn r.load", "7 C.K", "8 E.X", "8 E.Y", "10 late"],
        ),
        (
            "a.js",
            "const { catchAsync } = require('./u');\nconst path = require('path');\nexports.create = catchAsync(async (req) => { save(req); });\nexports.VERSION = '1';\nmodule.exports = { getData: catchAsync(function () {}), n: 1 };\nvar x = 1;\n",
            &["3 fn create", "4 VERSION", "5 fn getData", "6 x"],
        ),
        (
            "a.vue",
            "<script>\nexport default {\n  computed: { ok: wrap(() => 1) },\n  methods: { close: debounce(function () { this.x = 1; }, 5) },\n};\nconst LIMIT = 3;\n</script>\n",
            &["3 fn ok", "4 fn close", "6 LIMIT"],
        ),
        (
            "a.py",
            "import os\nX = 1\nY: int = 2\ntype W = int\nA, B = 1, 2\nf = lambda x: foo(x)\nd = defaultdict(lambda: 0)\nif X:\n    C = 1\nelse:\n    C = 2\nX = 3\nclass Color(Enum):\n    RED = 1\n    name: str\n    def m(self):\n        loc = 1\n",
            &["2 X", "3 Y", "4 type W", "5 A", "5 B", "6 fn f", "7 d", "9 C", "14 Color.RED"],
        ),
        (
            "A.java",
            "class A {\n  static final int MAX = 1, MIN = 2;\n  private final Runnable r = () -> foo();\n  int field = 3;\n  enum Color { RED, GREEN(1) }\n  void m() { final int loc = 1; Runnable q = () -> {}; }\n}\ninterface I { int K = 1; }\n",
            &["2 A.MAX", "2 A.MIN", "3 fn A.r", "5 A.Color.GREEN", "5 A.Color.RED", "8 I.K"],
        ),
        (
            "a.kt",
            "typealias Foo = Map<String, Int>\nconst val MAX = 1\nval f = { a: Int -> foo(a) }\nval mod = module { single { 1 } }\nclass A {\n  companion object {\n    const val K = 1\n  }\n  val field = 1\n  val cb = { foo(1) }\n  enum class E {\n    ONE,\n    TWO(2)\n  }\n  fun m() { val loc = { 1 } }\n}\nobject O {\n  val M = 1\n}\n",
            &["1 type Foo", "2 MAX", "3 fn f", "4 mod", "7 A.K", "10 fn A.cb", "12 A.E.ONE", "13 A.E.TWO", "18 O.M"],
        ),
        (
            "a.scala",
            "object O {\n  val X = 1\n  type T = Map[String, Int]\n  val f = (a: Int) => foo(a)\n  val g: Int => Int = { s =>\n    foo(s)\n  }\n  def m = { val loc = 1; loc }\n}\nclass C { val field = 1 }\nenum Color { case Red, Green }\n",
            &["2 O.X", "3 type O.T", "4 fn O.f", "5 fn O.g", "11 Color.Green", "11 Color.Red"],
        ),
        (
            "a.c",
            "#define MAX 10\n#define EMPTY\nstatic int counter = 0;\nconst char *names[] = {\"a\"};\nvoid (*handler)(int) = foo;\nenum color { RED, GREEN = 2 };\nint proto(int x);\n#ifdef X\nint cond;\n#endif\nint main(void) {\n  int loc = 1;\n#define INNER 2\n  return 0;\n}\n",
            &["1 MAX", "3 counter", "4 names", "5 handler", "6 GREEN", "6 RED", "9 cond", "13 INNER"],
        ),
        (
            "a.cpp",
            "namespace ns {\nconst int kMax = 1;\nusing Vec = std::vector<int>;\ntypedef int myint;\nauto f = [](int x) { return foo(x); };\n}\nclass API_EXPORT Status {\n  enum Code { kOk = 0 };\n  static const int kX = 1;\n  int field = 1;\n};\nTEST(A, B) { int loc = 1; }\nstruct S { static int n; int m; };\n",
            &["2 ns.kMax", "3 type ns.Vec", "4 type ns.myint", "5 fn ns.f", "8 Status.Code.kOk", "9 Status.kX", "13 S.n"],
        ),
        (
            "a.m",
            "#define kMax 10\nstatic NSString * const kName = @\"a\";\ntypedef NS_ENUM(NSInteger, Color) { // 색\n  ColorRed,\n  ColorGreen = (1 << 2),\n};\n@interface A : NSObject\n@property (strong, nonatomic) NSArray<NSString *> *books;\n@end\n@implementation A\n- (void)m { int loc = 1; }\n@end\n",
            &["1 kMax", "2 kName", "3 type Color", "4 ColorRed", "5 ColorGreen"],
        ),
        (
            "a.cs",
            "namespace N {\nclass A {\n  public const int Max = 1, Min = 2;\n  static readonly Func<int,int> F = x => Foo(x);\n  int field = 1;\n  void M() { const int loc = 1; }\n}\nenum Color { Red }\n}\n",
            &["3 A.Max", "3 A.Min", "4 fn A.F", "8 Color.Red"],
        ),
        (
            "a.rs",
            "pub const MAX: u32 = 1;\nstatic F: fn(i32) -> i32 = |x| foo(x);\nconst _: () = ();\nenum Color { Red, Green(u8) }\nstruct A;\nimpl A { const K: u32 = 1; fn m() { const LOC: u32 = 1; } }\nstatic LAZY: Lazy<X> = Lazy::new(|| foo());\n",
            &["1 MAX", "2 fn F", "4 Color.Green", "4 Color.Red", "6 A.K", "7 LAZY"],
        ),
        (
            "a.rb",
            "VERSION = '1'\n$log = 1\nHANDLER = ->(x) { foo(x) }\nH2 = lambda { |x| foo(x) }\nlocal = 1\nmodule M\n  KEY = %w[a].freeze\n  self::Q = 1\n  def m; @iv = 1; end\nend\n",
            &["1 VERSION", "2 log", "3 fn HANDLER", "4 fn H2", "7 M.KEY", "8 M.Q"],
        ),
        (
            "a.php",
            "<?php\nconst MAX = 1;\ndefine('NAME', 1);\n$f = function ($x) { $loc = 1; };\n$config = [];\n$config = [1];\nclass A { const K = 1, L = 2; public static $inst = 1; private $field = 1; }\nenum Suit: string { case Hearts = 'H'; }\n",
            &["2 MAX", "3 NAME", "4 fn f", "5 config", "7 A.K", "7 A.L", "7 A.inst", "8 Suit.Hearts"],
        ),
        (
            "a.swift",
            "let max = 1\nlet f = { (x: Int) in foo(x) }\nlet v: UILabel = { let l = UILabel(); return l }()\nclass A {\n  static let shared = A()\n  let field = 1\n  var done: () -> Void = { foo() }\n  func m() { let loc = { 1 } }\n}\nenum Color: Int { case red = 1, green }\n",
            &["1 max", "2 fn f", "3 v", "5 A.shared", "7 fn A.done", "10 Color.green", "10 Color.red"],
        ),
        (
            "a.dart",
            "const int max = 1;\nfinal p = Provider((ref) => foo(ref));\n@Deprecated('x')\ntypedef Old = New;\nclass A { static const k = 1; final int field = 1; void n() { const loc = 1; } }\nenum Color { red, green }\n",
            &["1 max", "2 fn p", "4 type Old", "5 A.k", "6 Color.green", "6 Color.red"],
        ),
        (
            "a.lua",
            "local M = {}\nlocal u = require('u')\nM.KEY = 1\nM.h = u.wrap(function(a) return foo(a) end)\nlocal f = function() end\nlocal function g() local z = 1 end\nif M then\n  local w = 1\nend\nlocal ok, err = pcall(function() end)\nreturn M\n",
            &["1 M", "3 M.KEY", "4 fn M.h", "8 w", "10 err", "10 ok"],
        ),
        (
            "a.sh",
            "VERSION=1\nexport HOME2=\"a\"\nalias ll='ls -l'\nif true; then COND=1; fi\nVERSION=2\nf() { local loc=1; }\nFOO=1 cmd\n",
            &["1 VERSION", "2 HOME2", "3 ll", "4 COND"],
        ),
        (
            "a.ex",
            "defmodule A do\n  @moduledoc \"x\"\n  @timeout 5000\n  @type t :: integer\n  @spec f(t) :: t\n  def f(x), do: x + @timeout\n  @timeout 6000\nend\n",
            &["3 A.timeout", "4 type A.t"],
        ),
        ("a.hs", "module A where\ndata Color = Red | Blue { bx :: Int }\nnewtype W = Wrap Int\n", &["2 Color.Blue", "2 Color.Red", "3 W.Wrap"]),
        ("a.ml", "type color = Red | Green of int\nexception Bad of string\nlet f x = let y = 1 in x\n", &["1 color.Green", "1 color.Red", "2 Bad"]),
        (
            "a.zig",
            "const std = @import(\"std\");\nconst max = 10;\nconst Point = struct { x: i32, const K = 1; };\nconst Color = enum { red, green };\nconst Err = error{ Bad };\nfn f() void { const loc = 1; }\n",
            &["2 max", "3 Point.K", "4 Color.green", "4 Color.red", "5 Err", "5 Err.Bad"],
        ),
        (
            "a.nim",
            "const Max* = 1\nvar\n  y*: int = f(\n    2)\n  z, w: string\ntype\n  Name* = string\n  Color* = enum\n    red = \"r\", green\n  Obj = object\n    f: int\nlet cb = proc (x: int) = foo(x)\nproc f() =\n  let loc = 1\ntest \"a\":\n  let inner = 1\nwhen defined(x):\n  const C = 1\n",
            &["1 Max", "3 y", "5 w", "5 z", "7 type Name", "9 Color.green", "9 Color.red", "12 fn cb", "18 C"],
        ),
        ("a.r", "x <- 1\nf <- function(a) { loc <- 1 }\n3 -> z\nx <- 2\n", &["1 x", "3 z"]),
        (
            "a.jl",
            "module M\nconst MAX = 1\nf = a -> foo(a)\ng(a) = a\n@enum Color red green=2\nx = 1\nx = 2\n@enum Kind::UInt8 begin\n  open = 0\n  shut\nend\n@testset \"a\" begin\n  loc = 1\n  cb = r -> foo(r)\nend\nend\n",
            &["2 M.MAX", "3 fn M.f", "5 type M.Color", "5 M.green", "5 M.red", "6 M.x", "8 type M.Kind", "9 M.open", "10 M.shut"],
        ),
        (
            "a.groovy",
            "class A {\n  static final int MAX = 1\n  static at = { title == 'a' }\n  static final Comparator C = (a, b) -> {\n    return 1\n  }\n  static final V = { 1 }()\n  static void run(int x) {}\n  Closure c2 = { x -> foo(x) }\n  def field = 1\n  enum Color { RED }\n  void m() { def loc = { 1 } }\n  private String b = Q.B\n\n  /** x */\n  static void save(int y) { y }\n}\n",
            &["2 A.MAX", "3 fn A.at", "4 fn A.C", "7 A.V", "9 fn A.c2", "11 A.Color.RED"],
        ),
    ];
    for (file, src, want) in cases {
        let mut got = kept(file, src);
        // 한 줄의 여럿은 (종류, 이름) 차례로 나온다 — 견줄 때는 줄 다음 이름 차례로
        got.sort_by_key(|x| (x.split(' ').next().and_then(|n| n.parse::<u32>().ok()), x.rsplit(' ').next().map(String::from)));
        assert_eq!(got, *want, "{file}");
    }
}

#[test]
fn listed_values_never_become_call_targets_and_held_functions_only_guess_inside_the_file() {
    let files: Vec<(String, String)> = [
        ("a.js", "const get = wrap(async () => { save(); });\nfunction use() { get(); LIMIT(); }\nfunction save() {}\nconst LIMIT = 3;\n"),
        ("b.js", "function other() { get(); LIMIT(); }\n"),
    ]
    .map(|(f, s)| (f.to_string(), s.to_string()))
    .to_vec();
    let facts = common::facts(&files);
    let specs = spec::load(None).unwrap();
    let got = resolve::resolve(&specs, &facts, &ResolveOpts::default(), &mut Laps::default());
    assert!(got.iter().all(|r| r.name != "get" && r.name != "LIMIT"), "{:?}", got.iter().map(|r| (&r.from, &r.name, r.grade)).collect::<Vec<_>>());
    let near: Vec<(u32, String, Option<u32>, &str)> = code_lanes_tsread::local::local_rows(&specs, &facts[0]).into_iter().map(|r| (r.line, r.name, r.defline, r.grade)).collect();
    assert!(near.contains(&(2, "get".into(), Some(1), "INFERRED")), "{near:?}");
    assert!(near.iter().all(|r| r.1 != "LIMIT"), "{near:?}");
}
