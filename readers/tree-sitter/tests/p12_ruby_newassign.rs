//! p12 ruby-newassign — Ruby 만든 값의 메서드(`x = Foo.new; x.bar` · `Foo.new(…).bar`)와 `Foo.new` 의 `def self.new`(singleton-new).
//! 정답표로 채점한 숫자는 이 시험이 다루지 않는다. 여기서는 잇는 줄과 잇지 않는 줄의 목록만 고정한다.

mod common;

use code_lanes_tsread::incr::{Change, Incr, IncrOpts};
use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::resolve::{self, FileFacts, ResolveOpts};
use code_lanes_tsread::spec::Spec;
use code_lanes_tsread::{fixture, report, spec};

fn assert_fixture(text: &str) {
    let specs = code_lanes_tsread::spec::load(None).unwrap();
    let (missing, extra, notes, _gaps) = code_lanes_tsread::fixture::run(&specs, text);
    assert!(missing.is_empty() && extra.is_empty() && notes.is_empty(), "모자람 {missing:?}\n남음 {extra:?}\n알림 {notes:?}");
}

/// 변수를 정한 자리가 모두 같은 `Foo.new` 대입이고 대입이 부름보다 앞서며 부름이 그 대입이 든 블록 · def 안에 있을 때만 이름공간에서 푼 클래스의 인스턴스 메서드로 잇는다.
/// 다시 대입 · 매개변수 · 블록 매개변수 · 대입 앞의 부름 · 형제 블록 · `def self.new` 를 둔 클래스 · 맨 위 이름 · `class A::B` 한 줄 꼴은 잇지 않는다(예전 짐작 길).
#[test]
fn ruby_new_var_and_new_direct_stop_where_the_type_is_unsure() {
    assert_fixture(RB_NEW);
}

const RB_NEW: &str = r####"=== lib/na/base.rb
module Na
  class Base
    def greet
      1
    end
    def shared
      2
    end
  end
end
=== lib/na/widget.rb
module Na
  class Widget < Base
    attr_reader :size
    def run
      3
    end
  end
  class Gadget
    def self.new(*)
      super
    end
    def spin
      4
    end
  end
  class Plain
    def twirl
      5
    end
  end
end
=== lib/na/other.rb
class Plain
  def twirl
    6
  end
end
=== lib/na/wrap.rb
module Na
  class Wrap
    def wrapme
      7
    end
  end
end
=== lib/na/use.rb
module Na
  class Use
    def go
      w = Widget.new
      w.run
      w.greet
      w.size
      Widget.new(1).run
      g = Gadget.new
      g.spin
      z = Widget.new
      z = other
      z.run
      p = Plain.new
      p.twirl
    end
    def later
      late.shared
      late = Widget.new
    end
    def blocks
      items.each { |a| a.run }
      [1].each { b = Widget.new; b.run }
      b.shared
    end
    def args(w)
      w = Widget.new
      w.greet
    end
    def shadow
      x = Widget.new
      [1].each { |x| x.run }
      x.greet
    end
    def inner
      v = Widget.new
      define_method(:m) { v.shared }
    end
  end
end
class Top
  def go
    h = Widget.new
    h.run
  end
end
class Na::Use2
  def go
    q = Wrap.new
    q.wrapme
    r = Na::Wrap.new
    r.wrapme
  end
end
--- expect
# 읽개가 낸 줄을 베낀 것이 아니라 아래 뜻을 확인한 목록이다(소스 읽기)
# use.rb 5-7 · 8: x = Widget.new 뒤 x.run · Widget.new(1).run — Na::Widget 의 인스턴스 메서드. 부모 Base 것(greet)과 attr_reader(size)도 같은 길
# use.rb 10: Gadget 은 def self.new 를 둔다 — Gadget.new 가 Gadget 인스턴스라는 보장이 없어 g.spin 은 잇지 않는다(예전 짐작 길)
# use.rb 13 · 33: z 를 다시 대입했다 · 블록 매개변수 x 가 같은 이름을 가린다 — 타입을 모른다
# use.rb 15: 맨 위에도 Plain 이 있으나 부름이 든 이름공간(Na)의 Na::Plain 이 먼저 보인다
# use.rb 18: 대입보다 앞선 부름은 지역 변수가 아니라 메서드 부름이다
# use.rb 23-24: 블록 안에서 정하고 그 블록 안에서 쓴 b 는 잇고, 블록 밖의 b.shared 는 다른 이름이다
# use.rb 28: 매개변수 w 와 대입이 섞여 있다
# use.rb 37: define_method 블록은 def 의 지역 변수를 본다
# use.rb 44: 클래스 Top 은 Na 밖이라 Widget 을 한 클래스로 풀 수 없다
# use.rb 50-52: class Na::Use2 의 상수 풀이는 Na 를 보지 않는다 — 안쪽 Wrap 은 풀 수 없고, 한정한 Na::Wrap 은 푼다
lib/na/use.rb 4 lib/na/widget.rb Widget call unique-global
lib/na/use.rb 5 lib/na/widget.rb run call new-var EXTRACTED
lib/na/use.rb 6 lib/na/base.rb greet call new-var EXTRACTED
lib/na/use.rb 7 lib/na/widget.rb size call new-var EXTRACTED
lib/na/use.rb 8 lib/na/widget.rb Widget call unique-global
lib/na/use.rb 8 lib/na/widget.rb run call new-direct EXTRACTED
lib/na/use.rb 9 lib/na/widget.rb Gadget call singleton-new EXTRACTED
lib/na/use.rb 10 lib/na/widget.rb spin call unique-method
lib/na/use.rb 11 lib/na/widget.rb Widget call unique-global
lib/na/use.rb 13 lib/na/widget.rb run call unique-method
lib/na/use.rb 14 lib/na/other.rb Plain call ambiguous
lib/na/use.rb 14 lib/na/widget.rb Plain call ambiguous
lib/na/use.rb 15 lib/na/widget.rb twirl call new-var EXTRACTED
lib/na/use.rb 18 lib/na/base.rb shared call unique-method
lib/na/use.rb 19 lib/na/widget.rb Widget call unique-global
lib/na/use.rb 22 lib/na/widget.rb run call unique-method
lib/na/use.rb 23 lib/na/widget.rb Widget call unique-global
lib/na/use.rb 23 lib/na/widget.rb run call new-var EXTRACTED
lib/na/use.rb 24 lib/na/base.rb shared call unique-method
lib/na/use.rb 27 lib/na/widget.rb Widget call unique-global
lib/na/use.rb 28 lib/na/base.rb greet call unique-method
lib/na/use.rb 31 lib/na/widget.rb Widget call unique-global
lib/na/use.rb 32 lib/na/widget.rb run call unique-method
lib/na/use.rb 33 lib/na/base.rb greet call unique-method
lib/na/use.rb 36 lib/na/widget.rb Widget call unique-global
lib/na/use.rb 37 lib/na/base.rb shared call new-var EXTRACTED
lib/na/use.rb 43 lib/na/widget.rb Widget call unique-global
lib/na/use.rb 44 lib/na/widget.rb run call unique-method
lib/na/use.rb 49 lib/na/wrap.rb Wrap call unique-global
lib/na/use.rb 50 lib/na/wrap.rb wrapme call unique-method
lib/na/use.rb 51 lib/na/wrap.rb Wrap call qualified
lib/na/use.rb 52 lib/na/wrap.rb wrapme call new-var EXTRACTED
"####;

/// 상수는 부름이 든 이름공간에서 안쪽부터 푼다 — 안쪽 `Tg::Cfg` 가 맨 위 `Cfg` 보다 먼저 보인다(inner.rb). 맨 위 클래스 안(Tg2)에서 맨 위 이름 `Cfg` 를 쓰면
/// 부모 클래스의 상수가 먼저 보일 수 있고 같은 이름이 다른 이름공간에도 있으니 잇지 않는다(runner.rb). 이름공간 밖 맨 위 스크립트는 맨 위 이름이 곧 그것이다(script.rb).
#[test]
fn ruby_new_var_resolves_the_constant_by_namespace() {
    assert_fixture(RB_NS);
}

const RB_NS: &str = r####"=== lib/tg/cfg.rb
module Tg
  class Cfg
    def apply
      1
    end
  end
end
=== lib/cfg.rb
class Cfg
  def apply
    2
  end
end
=== lib/tg/runner.rb
module Tg2
  class Runner
    def go
      c = Cfg.new
      c.apply
    end
  end
end
=== lib/tg/script.rb
d = Cfg.new
d.apply
=== lib/tg/inner.rb
module Tg
  class Cfg2 < Cfg
    def go
      e = Cfg.new
      e.apply
    end
  end
end
--- expect
lib/tg/inner.rb 4 lib/cfg.rb Cfg call ambiguous AMBIGUOUS
lib/tg/inner.rb 4 lib/tg/cfg.rb Cfg call ambiguous AMBIGUOUS
lib/tg/inner.rb 5 lib/tg/cfg.rb apply call new-var EXTRACTED
lib/tg/runner.rb 4 lib/cfg.rb Cfg call ambiguous AMBIGUOUS
lib/tg/runner.rb 4 lib/tg/cfg.rb Cfg call ambiguous AMBIGUOUS
lib/tg/runner.rb 5 lib/cfg.rb apply call ambiguous AMBIGUOUS
lib/tg/runner.rb 5 lib/tg/cfg.rb apply call ambiguous AMBIGUOUS
lib/tg/script.rb 1 lib/cfg.rb Cfg call ambiguous AMBIGUOUS
lib/tg/script.rb 1 lib/tg/cfg.rb Cfg call ambiguous AMBIGUOUS
lib/tg/script.rb 2 lib/cfg.rb apply call new-var EXTRACTED
"####;

fn fresh(specs: &[Spec], files: &[FileFacts]) -> String {
    report::tsv(&resolve::resolve(specs, files, &ResolveOpts { emit: None, threads: 1 }, &mut Laps::default()))
}

/// 고친 파일만 받아 고치는 길(incr)이 Foo 를 푸는 클래스 파일(부모 · `def self.new` · 메서드 정의)이 바뀐 뒤에도 처음부터 푼 표와 바이트까지 같다.
/// 풀이가 `a.bar` 의 bar 뿐 아니라 Foo · 부모의 이름도 읽으니 그 열쇠들이 더러워져야 쓰는 파일이 다시 풀린다.
#[test]
fn ruby_new_var_incremental_matches_a_fresh_resolve() {
    let specs = spec::load(None).unwrap();
    let (files, ..) = fixture::parse(RB_NEW);
    let mut texts: Vec<(String, String)> = files;
    let mut facts = common::facts(&texts);
    let (mut incr, _) = Incr::new(&specs, common::facts(&texts), None::<std::collections::HashSet<String>>, IncrOpts::default(), &mut Laps::default());
    assert_eq!(incr.table(), fresh(&specs, &facts));
    let before = incr.table();
    assert!(before.contains("new-var"), "{before}");
    // (파일, 새 글) — Widget 이 def self.new 를 두면 w.run 은 못 잇고, 지우면 되살아나고, 자기 run 을 Base 로 옮기면 과녁이 바뀌고, 쓰는 쪽이 다른 클래스로 바꾸면 따라간다
    let widget = texts.iter().find(|(p, _)| p == "lib/na/widget.rb").unwrap().1.clone();
    let base = texts.iter().find(|(p, _)| p == "lib/na/base.rb").unwrap().1.clone();
    let user = texts.iter().find(|(p, _)| p == "lib/na/use.rb").unwrap().1.clone();
    let edits: Vec<(&str, String)> = vec![
        ("lib/na/widget.rb", widget.replacen("    attr_reader :size\n", "    attr_reader :size\n    def self.new(*)\n      super\n    end\n", 1)),
        ("lib/na/widget.rb", widget.clone()),
        ("lib/na/widget.rb", widget.replacen("    def run\n      3\n    end\n", "", 1)),
        ("lib/na/base.rb", base.replacen("    def shared", "    def run\n      9\n    end\n    def shared", 1)),
        ("lib/na/widget.rb", widget.clone()),
        ("lib/na/use.rb", user.replacen("w = Widget.new", "w = Gadget.new", 1)),
        ("lib/na/use.rb", user.clone()),
        ("lib/na/base.rb", base.clone()),
    ];
    for (i, (path, text)) in edits.into_iter().enumerate() {
        // FileFacts 는 복제할 수 없어 같은 글을 두 번 읽는다(하나는 처음부터 풀 표 쪽, 하나는 incr 에 넘김)
        let one = common::facts(&[(path.to_string(), text.clone())]).remove(0);
        let at = facts.iter().position(|f| f.path == path).unwrap();
        facts[at] = common::facts(&[(path.to_string(), text.clone())]).remove(0);
        texts[at].1 = text;
        incr.apply(vec![Change { path: path.to_string(), facts: Some(one.facts) }], None::<std::collections::HashSet<String>>, &mut Laps::default());
        assert_eq!(incr.table(), fresh(&specs, &facts), "고침 {i} ({path}) 뒤 표가 처음부터 푼 것과 다르다");
    }
}
