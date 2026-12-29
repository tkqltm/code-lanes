//! 같은 파일 안 부름은 `defs --local <tsv>` 로만 낸다 — sites 와 defs 의 글은 그대로이고, 모르는 받는 쪽은 긋지 않는다.

mod common;

use std::path::Path;
use std::process::Command;

fn run(root: &Path, cmd: &str, extra: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread")).arg(cmd).arg(root).args(extra).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// 파일들을 임시 저장소에 쓰고 `defs --local` 이 낸 줄
fn local_of(files: &[(&str, &str)]) -> Vec<String> {
    let owned: Vec<(String, String)> = files.iter().map(|(f, t)| (f.to_string(), t.to_string())).collect();
    let d = common::temp("local");
    common::write(&d, &owned);
    let out = d.join("local.tsv");
    run(&d, "defs", &["--local", out.to_str().unwrap()]);
    let text = std::fs::read_to_string(&out).unwrap_or_else(|e| panic!("--local 표가 없다: {e}"));
    let _ = std::fs::remove_dir_all(&d);
    text.lines().map(String::from).collect()
}

/// 기대 줄 — 쓴 파일(= 정의 파일) · 줄 · 이름 · 정의 줄 · 등급 · 방식
fn row(file: &str, line: u32, name: &str, defline: u32, grade: &str, strategy: &str) -> String {
    format!("{file}\t{line}\t{file}\t{name}\tcall\t{defline}\t{grade}\t{strategy}")
}

const GO: &str = "package p\n\ntype T struct{}\n\nfunc (t *T) step() {}\n\nfunc (t *T) Run(x X) {\n\tt.step()\n\thelper()\n\tx.step()\n}\n\nfunc helper() {}\n";
const PY: &str = "def f():\n    pass\n\n\nclass C:\n    def g(self):\n        pass\n\n    def run(self, x):\n        self.g()\n        f()\n        x.g()\n";
const JAVA: &str = "class A {\n    void g() {}\n    void run(Object x) {\n        this.g();\n        B.h();\n        x.g();\n        B b = new B();\n        b.h();\n    }\n}\n\nclass B {\n    static void h() {}\n}\n";

#[test]
fn same_file_calls_are_listed_only_when_asked() {
    let files = [("a.go", GO), ("b.py", PY), ("J.java", JAVA)];
    let got = local_of(&files);
    let mut want = vec![
        row("J.java", 4, "g", 2, "INFERRED", "same-file-self"),
        row("J.java", 5, "h", 13, "INFERRED", "same-file-type"),
        row("J.java", 7, "B", 12, "INFERRED", "same-file"),
        row("J.java", 8, "h", 13, "INFERRED", "same-file-type"),
        row("a.go", 8, "step", 5, "INFERRED", "same-file-self"),
        row("a.go", 9, "helper", 13, "INFERRED", "same-file"),
        row("b.py", 10, "g", 6, "INFERRED", "same-file-self"),
        row("b.py", 11, "f", 1, "INFERRED", "same-file"),
    ];
    want.sort();
    let mut sorted = got.clone();
    sorted.sort();
    assert_eq!(sorted, want);

    // --local 이 없으면 표를 만들지 않고, defs 글은 있든 없든 같고, sites 에는 같은 파일 줄이 없다
    let d = common::temp("local-same");
    common::write(&d, &files.map(|(f, t)| (f.to_string(), t.to_string())));
    let sites_before = run(&d, "sites", &[]);
    let plain = run(&d, "defs", &[]);
    assert!(!d.join("local.tsv").exists());
    let with = run(&d, "defs", &["--local", d.join("local.tsv").to_str().unwrap()]);
    assert_eq!(plain, with);
    assert!(d.join("local.tsv").is_file());
    let sites_after = run(&d, "sites", &[]);
    common::same_text(&sites_before, &sites_after, "sites");
    for l in sites_after.lines() {
        let c: Vec<&str> = l.split('\t').collect();
        assert_ne!(c[0], c[2], "sites 에 같은 파일 줄: {l}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn same_file_rules_do_not_guess() {
    // 같은 이름이 넷이면 긋지 않고, 둘이면 둘 다 AMBIGUOUS
    let four = "def k():\n    pass\ndef k():\n    pass\ndef k():\n    pass\ndef k():\n    pass\nk()\n";
    assert_eq!(local_of(&[("four.py", four)]), Vec::<String>::new());
    let two = "def k():\n    pass\ndef k():\n    pass\nk()\n";
    assert_eq!(local_of(&[("two.py", two)]), vec![row("two.py", 5, "k", 1, "AMBIGUOUS", "same-file"), row("two.py", 5, "k", 3, "AMBIGUOUS", "same-file")]);

    // 함수 안 함수는 그 함수 밖에서 닿지 않는다
    let nested = "def outer():\n    def inner():\n        pass\n    inner()\n\ndef other():\n    inner()\n";
    assert_eq!(local_of(&[("n.py", nested)]), vec![row("n.py", 4, "inner", 2, "INFERRED", "same-file")]);

    // 부모 것을 부르는 낱말은 자기 것이 아니다
    let sup_java = "class D extends E {\n    void g() {\n        super.g();\n    }\n}\n";
    let sup_py = "class D(E):\n    def g(self):\n        super().g()\n        super(D, self).g()\n";
    let sup_cs = "class D : E {\n    void g() {\n        base.g();\n    }\n}\n";
    assert_eq!(local_of(&[("D.java", sup_java), ("d.py", sup_py), ("D.cs", sup_cs)]), Vec::<String>::new());

    // 인자 수가 확실히 안 맞으면 같은 이름의 다른 겹이름이다(여기서는 부모 것)
    let over = "class A extends B {\n    boolean validate() { return true; }\n    void run(Object x) {\n        validate(x);\n        this.validate(x);\n        validate();\n    }\n}\n";
    assert_eq!(local_of(&[("A.java", over)]), vec![row("A.java", 6, "validate", 2, "INFERRED", "same-file")]);

    // 가져온 이름은 이 파일 것인지 알 수 없다
    let imported = "from m import f\nfrom m import C as D\n\ndef f():\n    pass\n\nclass D:\n    def g(self):\n        pass\n\nf()\nD.g()\n";
    assert_eq!(local_of(&[("i.py", imported)]), Vec::<String>::new());

    // 필드 · 속성 받는 쪽은 타입을 알 때만 — 이름이 클래스와 같다는 것만으로는 긋지 않는다
    let field = "class store:\n    def get(self):\n        pass\n\nclass S:\n    def run(self):\n        self.store.get()\n";
    assert_eq!(local_of(&[("s.py", field)]), Vec::<String>::new());

    // 원형과 몸이 함께 있으면 몸
    let c = "static void s(void);\nvoid t(void) {\n    s();\n}\nstatic void s(void) {\n}\n";
    assert_eq!(local_of(&[("p.c", c)]), vec![row("p.c", 3, "s", 5, "INFERRED", "same-file")]);
}

#[test]
fn a_definition_head_is_not_a_call() {
    // 머리의 `run(args)` 는 부름 꼴로 읽히지만 부름이 아니다 — 부르지 않는 함수는 0줄
    let ex = "defmodule A do\n  def run(args) do\n    args\n  end\n\n  def k(0), do: 0\n  def k(n) when n > 0, do: n\n\n  defp hidden(x) when is_list(x) do\n    x\n  end\nend\n";
    let jl = "function push_heap(h, x)\n    x\nend\nshort(x) = x\nfunction typed(x)::Int\n    x\nend\nbounded(x::T) where T = x\nshort(x, y) = y\n";
    let cr = "class A\n  def self.after_all(x : Int32) : Nil\n    x\n  end\n\n  macro yield_content(key)\n  end\nend\n";
    let nim = "template withCfg(body: untyped) =\n  body\n";
    assert_eq!(local_of(&[("a.ex", ex), ("b.jl", jl), ("c.cr", cr), ("d.nim", nim)]), Vec::<String>::new());

    // 머리가 아닌 부름은 그대로 — 다음 줄의 부름, 한 줄에 눌러 담은 되부름
    let ex = "defmodule A do\n  def run(x) do\n    helper(x)\n  end\n\n  def helper(x), do: x\n\n  def down(n), do: down(n - 1)\nend\n";
    let jl = "fact(n) = n * fact(n - 1)\n";
    let mut want = vec![row("a.ex", 3, "helper", 6, "INFERRED", "same-file"), row("a.ex", 8, "down", 8, "INFERRED", "same-file"), row("b.jl", 1, "fact", 1, "INFERRED", "same-file")];
    want.sort();
    let mut got = local_of(&[("a.ex", ex), ("b.jl", jl)]);
    got.sort();
    assert_eq!(got, want);
}

#[test]
fn elixir_type_annotations_and_attribute_names_are_not_calls() {
    // `@spec run(…)` 은 타입 선언이고 `@doc` · `@type` 은 속성 이름이다 — 같은 이름 함수가 있어도 0줄
    let quiet = "defmodule A do\n  @moduledoc \"m\"\n\n  @type t(a) :: a\n  @typep u() :: integer()\n  @opaque v :: list(t(u()))\n  @callback init(state :: term()) :: term()\n  @macrocallback build(term()) :: term()\n\n  @doc \"d\"\n  @spec run(term()) :: t(term())\n  def run(x), do: x\n\n  @spec init(x) :: x\n        when x: term()\n  def init(x), do: x\n\n  def doc(x), do: x\n  def moduledoc(x), do: x\n  def type(x), do: x\n  def spec(x), do: x\n  def term(), do: 1\n  def list(x), do: x\n  def build(x), do: x\nend\n";
    assert_eq!(local_of(&[("a.ex", quiet)]), Vec::<String>::new());

    // 속성 값 안의 부름은 진짜 부름이다(컴파일 때 돈다). 속성 이름(`limit`)은 아니다
    let value = "defmodule B do\n  def limit(), do: 1\n  def opts(), do: []\n\n  @limit 5\n  @defaults opts()\nend\n";
    assert_eq!(local_of(&[("b.ex", value)]), vec![row("b.ex", 6, "opts", 3, "INFERRED", "same-file")]);
}

#[test]
fn ruby_bare_names_call_methods_of_the_same_class() {
    // 값 자리의 맨 이름(지역 변수 · 매개변수가 아니면)은 self 의 메서드 부름이다. self.x 안에서는 self 메서드만
    const RB: &str = "module Rack\n  class Request\n    def post\n      pairs = form_pairs\n      pairs\n    end\n\n    def form_pairs\n      parse_from_env\n    end\n\n    def parse_from_env(form_pairs = nil)\n      form_pairs\n    end\n\n    def self.parse(x)\n      new(x)\n    end\n\n    def parse\n      log.each { |parse| parse }\n      x = 1\n      x\n    end\n\n    def self.run\n      value = parse\n    end\n  end\n\n  class Other\n    def go\n      form_pairs\n    end\n  end\nend\n";
    let got = local_of(&[("r.rb", RB)]);
    let bare: Vec<&String> = got.iter().filter(|r| r.ends_with("\tsame-file-bare")).collect();
    let want = [row("r.rb", 4, "form_pairs", 8, "INFERRED", "same-file-bare"), row("r.rb", 9, "parse_from_env", 12, "INFERRED", "same-file-bare"), row("r.rb", 27, "parse", 16, "INFERRED", "same-file-bare")];
    assert_eq!(bare, want.iter().collect::<Vec<_>>(), "{got:?}");
}

#[test]
fn ruby_deep_expression_does_not_overflow_the_stack() {
    // 생성한 파일 하나의 깊게 겹친 식이 읽개를 죽이면 저장소 전체(다른 언어까지)의 정의가 사라진다
    let deep = format!("x = {}1\n", "1 + ".repeat(100_000));
    let rb = "class A\n  def run\n    x = step\n  end\n\n  def step\n    1\n  end\nend\n";
    assert_eq!(local_of(&[("deep.rb", &deep), ("a.rb", rb)]), vec![row("a.rb", 3, "step", 6, "INFERRED", "same-file-bare")]);
}

#[test]
fn shell_redefinitions_pick_the_one_that_must_have_run() {
    // 같은 파일에서 서로 다른 `if` 안에 같은 이름을 두 번 정의 — 부름이 든 갈래에서 정의가 먼저면 그 정의가 돈다.
    // 갈래 밖 부름은 어느 쪽이 돌았는지 몰라 둘 다(AMBIGUOUS)
    let ifs = "if [ -n \"$A\" ]; then\n  sign() { echo a; }\n  sign\nfi\nif [ -n \"$B\" ]; then\n  sign() { echo b; }\n  sign\nfi\nsign\n";
    assert_eq!(
        local_of(&[("ifs.sh", ifs)]),
        vec![
            row("ifs.sh", 3, "sign", 2, "INFERRED", "same-file"),
            row("ifs.sh", 7, "sign", 6, "INFERRED", "same-file"),
            row("ifs.sh", 9, "sign", 2, "AMBIGUOUS", "same-file"),
            row("ifs.sh", 9, "sign", 6, "AMBIGUOUS", "same-file"),
        ]
    );
    // if · else 양쪽 정의 — 뒤의 부름은 어느 쪽인지 모른다
    let both = "if x; then\n  pick() { :; }\nelse\n  pick() { :; }\nfi\npick\n";
    assert_eq!(local_of(&[("both.sh", both)]), vec![row("both.sh", 6, "pick", 2, "AMBIGUOUS", "same-file"), row("both.sh", 6, "pick", 4, "AMBIGUOUS", "same-file")]);
    // 차례로 다시 정의 — 부름 바로 앞의 것
    let seq = "say() { :; }\nsay\nsay() { :; }\nsay\n";
    assert_eq!(local_of(&[("seq.sh", seq)]), vec![row("seq.sh", 2, "say", 1, "INFERRED", "same-file"), row("seq.sh", 4, "say", 3, "INFERRED", "same-file")]);
    // 함수 몸 안의 부름은 언제 불릴지 몰라 그대로 둘 다
    let later = "step() { :; }\nrun() { step; }\nstep() { :; }\nrun\n";
    assert_eq!(
        local_of(&[("later.sh", later)]),
        vec![row("later.sh", 2, "step", 1, "AMBIGUOUS", "same-file"), row("later.sh", 2, "step", 3, "AMBIGUOUS", "same-file"), row("later.sh", 4, "run", 2, "INFERRED", "same-file")]
    );
    // 늘 도는 정의 뒤에 갈래 안 정의 — 덮였을 수도 있다
    let maybe = "note() { :; }\nif x; then\n  note() { :; }\nfi\nnote\n";
    assert_eq!(local_of(&[("maybe.sh", maybe)]), vec![row("maybe.sh", 5, "note", 1, "AMBIGUOUS", "same-file"), row("maybe.sh", 5, "note", 3, "AMBIGUOUS", "same-file")]);
    // 되풀이 안: 뒤의 정의도 앞 바퀴에서 돌았을 수 있다
    let looped = "tick() { :; }\nfor i in 1 2; do\n  tick\n  tick() { :; }\ndone\n";
    assert_eq!(local_of(&[("loop.sh", looped)]), vec![row("loop.sh", 3, "tick", 1, "AMBIGUOUS", "same-file"), row("loop.sh", 3, "tick", 4, "AMBIGUOUS", "same-file")]);
    // `&&` 오른쪽 · case 갈래 안 정의는 늘 돌지 않는다 — 같은 갈래 안 부름만 확실하다
    let arms = "case $1 in\n  a)\n    go() { :; }\n    go\n    ;;\n  b)\n    go() { :; }\n    go\n    ;;\nesac\n";
    assert_eq!(local_of(&[("case.sh", arms)]), vec![row("case.sh", 4, "go", 3, "INFERRED", "same-file"), row("case.sh", 8, "go", 7, "INFERRED", "same-file")]);
    // 없을 때만 채우는 꼴(`|| 이름() {…}`)은 늘 도는 정의가 아니다 — 앞의 것과 둘 다
    let fill = "warn() { :; }\ncommand -v warn >/dev/null || warn() { :; }\nwarn\n";
    assert_eq!(local_of(&[("fill.sh", fill)]), vec![row("fill.sh", 3, "warn", 1, "AMBIGUOUS", "same-file"), row("fill.sh", 3, "warn", 2, "AMBIGUOUS", "same-file")]);
    // `then` 안 정의는 `else` 부름에 "반드시 돈 것" 이 아니다 — 그 정의 하나로 좁히지 않고 둘 다 남긴다
    let other = "out() { :; }\nif x; then\n  out() { :; }\nelse\n  out\nfi\n";
    assert_eq!(local_of(&[("else.sh", other)]), vec![row("else.sh", 5, "out", 1, "AMBIGUOUS", "same-file"), row("else.sh", 5, "out", 3, "AMBIGUOUS", "same-file")]);
    // 다른 함수 몸 안의 정의는 "반드시 돈 것" 이 아니다 — 맨 위 정의를 밀어내 줄이 없어지면 안 된다
    let nested = "run() { :; }\nsetup() {\n  run() { :; }\n}\nrun\n";
    assert_eq!(local_of(&[("nested.sh", nested)]), vec![row("nested.sh", 5, "run", 1, "INFERRED", "same-file")]);
}

#[test]
fn shell_definitions_made_in_another_shell_do_not_rebind_the_callers() {
    // `&` 로 띄운 묶음 · ( ) · 파이프 토막 안의 정의는 다른 셸에서 돌아 밖의 이름을 덮지 않는다
    let bg = "g() { :; }\n{ g() { :; }; } &\ng\n";
    assert_eq!(local_of(&[("bg.sh", bg)]), vec![row("bg.sh", 3, "g", 1, "INFERRED", "same-file")]);
    let many = "g() { :; }\n{ g() { :; }; } &\ng\n(g() { :; }) ; g\ng() { :; } | cat\ng\n";
    assert_eq!(local_of(&[("many.sh", many)]), [3, 4, 6].map(|l| row("many.sh", l, "g", 1, "INFERRED", "same-file")).to_vec());
    // 같은 ( ) 안의 부름에는 안의 정의가 돈다
    let inside = "g() { :; }\n(\n  g() { :; }\n  g\n)\ng\n";
    assert_eq!(local_of(&[("in.sh", inside)]), vec![row("in.sh", 4, "g", 3, "INFERRED", "same-file"), row("in.sh", 6, "g", 1, "INFERRED", "same-file")]);
    // 다른 함수가 만드는 정의는 그 함수가 불린 뒤에 덮는다 — 한 줄에 눌러 쓴 꼴도 후보에서 빼지 않는다
    let one = "setup() { curl() { :; }; }\ncurl() { :; }\nsetup\ncurl\n";
    assert_eq!(
        local_of(&[("one.sh", one)]),
        vec![row("one.sh", 3, "setup", 1, "INFERRED", "same-file"), row("one.sh", 4, "curl", 1, "AMBIGUOUS", "same-file"), row("one.sh", 4, "curl", 2, "AMBIGUOUS", "same-file")]
    );
}

#[test]
fn extensionless_shell_scripts_are_read_by_their_first_line() {
    let body = "go_now() { :; }\ngo_now\n";
    let with = |first: &str| format!("{first}\n{body}");
    let files = [
        ("bin/run", with("#!/bin/bash")),
        ("bin/env-run", with("#!/usr/bin/env bash")),
        ("bin/posix", with("#! /bin/sh -e")),
        ("hooks/pre-commit", with("#!/usr/bin/env -S bash -eu")),
        // 셸이 아닌 첫 줄 · 첫 줄이 없는 글 · 확장자가 있는 파일은 읽지 않는다
        ("bin/py", with("#!/usr/bin/env python3")),
        ("bin/fishy", with("#!/usr/bin/fish")),
        ("bin/data", body.to_string()),
        ("bin/notes.txt", with("#!/bin/bash")),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|(f, t)| (*f, t.as_str())).collect();
    let mut want = vec![
        row("hooks/pre-commit", 3, "go_now", 2, "INFERRED", "same-file"),
        row("bin/env-run", 3, "go_now", 2, "INFERRED", "same-file"),
        row("bin/posix", 3, "go_now", 2, "INFERRED", "same-file"),
        row("bin/run", 3, "go_now", 2, "INFERRED", "same-file"),
    ];
    want.sort();
    let mut got = local_of(&files);
    got.sort();
    assert_eq!(got, want);
}

#[test]
fn kickstart_script_sections_are_read_as_shell() {
    // %pre · %post 같은 구역의 몸만 셸이다. 꾸러미 목록 · 셸이 아닌 해석기의 구역 · 구역 밖 줄은 읽지 않는다
    let ks = "\
lang en_US
%packages
helper() { :; }
helper
%end
%post --log=/root/post.log
setup_repo() { echo x; }
setup_repo
cat > /etc/motd <<EOF
setup_repo
EOF
%end
%post --interpreter=/usr/bin/python3
def helper(): pass
helper()
%end
%pre
wipe() { :; }
wipe
%end
rootpw --lock
";
    assert_eq!(local_of(&[("img/node.ks", ks)]), vec![row("img/node.ks", 8, "setup_repo", 7, "INFERRED", "same-file"), row("img/node.ks", 19, "wipe", 18, "INFERRED", "same-file")]);
    // 구역이 없는 .ks(다른 말일 수 있다)는 아무것도 내지 않는다
    let other = "function run { print \"x\". }\nrun().\n";
    assert_eq!(local_of(&[("boot/launch.ks", other)]), Vec::<String>::new());
}

/// Rust 시험 모듈의 `use super::이름` 은 같은 파일의 것이다 — 그 이름을 부르는 곳이 파일 전체에서 사라지면 안 된다.
/// 파일 맨 위의 `use super::…`(다른 파일), 이름을 바꿔 들여온 것, 모듈 하나를 더 거치는 것은 그대로 밖에서 온 이름이다
#[test]
fn names_a_nested_module_takes_from_its_own_file_are_not_foreign() {
    let near = "fn helper() {}\n\nfn other() {}\n\npub fn run() {\n    helper();\n    other();\n}\n\nmod tests {\n    use super::helper;\n    use super::{\n        other,\n    };\n\n    fn t() {\n        helper();\n        other();\n    }\n}\n";
    let far = "use super::helper;\n\nfn helper2() {}\n\npub fn run() {\n    helper();\n    helper2();\n}\n\nmod inner {\n    pub fn helper() {}\n}\n";
    let deep = "fn f() {}\n\nfn g() {}\n\npub fn run() {\n    f();\n    g();\n}\n\nmod tests {\n    use super::super::f;\n    use super::other::g;\n}\n";
    let named = "fn f() {}\n\nfn g() {}\n\npub fn run() {\n    f();\n    g();\n}\n\nmod tests {\n    use super::{g as f};\n}\n";
    let mut got = local_of(&[("near.rs", near), ("far.rs", far), ("deep.rs", deep), ("named.rs", named)]);
    got.sort();
    let mut want = vec![
        row("near.rs", 6, "helper", 1, "INFERRED", "same-file"),
        row("near.rs", 7, "other", 3, "INFERRED", "same-file"),
        row("near.rs", 17, "helper", 1, "INFERRED", "same-file"),
        row("near.rs", 18, "other", 3, "INFERRED", "same-file"),
        row("far.rs", 7, "helper2", 3, "INFERRED", "same-file"),
        row("named.rs", 7, "g", 3, "INFERRED", "same-file"),
    ];
    want.sort();
    assert_eq!(got, want);
}
