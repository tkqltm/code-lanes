//! p13 ruby-dsl — Ruby 블록 DSL(`Foo.new do … end` · `Class.new(Base) { … }`) 안 받는 쪽 없는 부름을 새 하위 클래스의 단일 메서드 사슬로 잇는다(block-self).
//! 잇는 줄과 잇지 않는 줄의 목록, 고쳐 온 길(incr)이 처음부터 푼 표와 바이트까지 같은지만 고정한다. 정답표로 채점한 숫자는 이 시험이 다루지 않는다.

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

/// 블록의 self 는 새로 만든 하위 클래스다. `Class.new(Base) { … }` 는 Base 상수 하나일 때, `Foo.new do … end` 는 Foo 가 `def self.new` 를 딱 하나 두고 그 몸이
/// `v = Class.new(매개변수)` · `v.class_eval(&블록)` · `v` 세 문장일 때만 — 부름은 그 부모(인자가 없으면 기본값)의 단일 메서드 사슬(자기 · `extend` 한 모듈 · 부모)에서 찾는다.
/// 블록 안에 `def` · 다른 DSL 블록 · `extend` · `register` · `def self.` 가 있거나 `def self.new` 몸이 다른 꼴이면 잇지 않는다(예전 짐작 길).
#[test]
fn ruby_block_self_links_only_where_the_block_self_is_known() {
    assert_fixture(RB_DSL);
}

const RB_DSL: &str = r####"=== lib/ds/base.rb
module Ds
  class Base
    class << self
      def set(k, v)
        1
      end
      def helpers(*m)
        2
      end
    end
    def inst
      3
    end
  end
  class Sub < Base
    def self.extra(x)
      4
    end
  end
  class Odd
    def self.new(base = Base, &block)
      base = Class.new(base)
      puts 1
      base.class_eval(&block)
      base
    end
  end
  def self.new(base = Base, &block)
    base = Class.new(base)
    base.class_eval(&block) if block_given?
    base
  end
end
=== spec/use_spec.rb
Ds.new do
  set :a, 1
  helpers Foo
end
Ds.new(Ds::Sub) do
  extra 5
  set :b, 2
end
Ds.new do
  extend Foo
  set :c, 3
end
Class.new(Ds::Sub) do
  extra 6
  [1].each { set :d, 4 }
  def inst2
    set :e, 5
  end
end
Ds.new do
  get '/' do
    set :f, 6
  end
end
Ds::Odd.new do
  set :g, 7
end
Class.new(Ds::Sub) do |k|
  set :h, 8
end
--- expect
# 읽개가 낸 줄을 베낀 것이 아니라 아래 뜻을 확인한 목록이다(소스 읽기)
# use_spec.rb 1-3: `Ds.new do` — Ds 의 def self.new 가 (base = Base, &block) · `base = Class.new(base)` · `base.class_eval(&block)` · `base` 세 문장이라 블록의 self 는 Base 의 새 하위 클래스. set · helpers 는 Base 의 단일 메서드(class << self)
# use_spec.rb 5-7: `Ds.new(Ds::Sub) do` — 인자가 부모. extra 는 Sub 자신의 def self.extra, set 은 부모 Base 것
# use_spec.rb 9-11: 블록에 extend 가 있어 단일 메서드 사슬이 달라질 수 있다 — 잇지 않는다
# use_spec.rb 13-15: `Class.new(Ds::Sub) do` — 블록 직속 부름(14)은 확정. each 블록은 self 를 안 바꾸지만 직속이 아니라(15) 짐작으로만 잇는다(p15: 람다 · each 를 지난 것은 짐작)
# use_spec.rb 16-18: 블록 안 def 몸의 부름(17)은 이 길이 아니다
# use_spec.rb 20-24: get '/' do … end 는 self 를 바꾸는 다른 DSL 블록이라 안의 set(22)은 잇지 않는다
# use_spec.rb 25-27: Odd.new 의 def self.new 는 세 문장이 아니라(puts) 블록이 어디에 쓰이는지 글만으로 모른다 — set(26)은 잇지 않는다
# use_spec.rb 28-30: 블록 매개변수가 있어도 self 는 그대로 새 하위 클래스(29)
spec/use_spec.rb 1 lib/ds/base.rb Ds call singleton-new EXTRACTED
spec/use_spec.rb 2 lib/ds/base.rb:4 set call block-new INFERRED
spec/use_spec.rb 3 lib/ds/base.rb:7 helpers call block-new INFERRED
spec/use_spec.rb 5 lib/ds/base.rb Ds call singleton-new EXTRACTED
spec/use_spec.rb 6 lib/ds/base.rb:16 extra call block-new INFERRED
spec/use_spec.rb 7 lib/ds/base.rb:4 set call block-new INFERRED
spec/use_spec.rb 9 lib/ds/base.rb Ds call singleton-new EXTRACTED
spec/use_spec.rb 14 lib/ds/base.rb:16 extra call block-self EXTRACTED
spec/use_spec.rb 15 lib/ds/base.rb:4 set call block-nested INFERRED
spec/use_spec.rb 20 lib/ds/base.rb Ds call singleton-new EXTRACTED
spec/use_spec.rb 25 lib/ds/base.rb Odd call qualified
spec/use_spec.rb 29 lib/ds/base.rb:4 set call block-self EXTRACTED
"####;

fn fresh(specs: &[Spec], files: &[FileFacts]) -> String {
    report::tsv(&resolve::resolve(specs, files, &ResolveOpts { emit: None, threads: 1 }, &mut Laps::default()))
}

/// 고친 파일만 받아 고치는 길(incr)이 블록 DSL 의 부모 · `def self.new` 몸 · 단일 메서드 정의 · 쓰는 쪽이 바뀐 뒤에도 처음부터 푼 표와 바이트까지 같다.
/// 풀이가 `set` 의 정의뿐 아니라 Ds · Base · Sub 의 이름과 `new` 의 정의 몸꼴(bases_full 의 `blk:`)도 읽으니 그 열쇠들이 더러워져야 쓰는 파일이 다시 풀린다.
#[test]
fn ruby_block_self_incremental_matches_a_fresh_resolve() {
    let specs = spec::load(None).unwrap();
    let (files, ..) = fixture::parse(RB_DSL);
    let mut texts: Vec<(String, String)> = files;
    let mut facts = common::facts(&texts);
    let (mut incr, _) = Incr::new(&specs, common::facts(&texts), None::<std::collections::HashSet<String>>, IncrOpts::default(), &mut Laps::default());
    assert_eq!(incr.table(), fresh(&specs, &facts));
    let before = incr.table();
    assert!(before.contains("block-self") && before.contains("block-new"), "{before}");
    let base = texts.iter().find(|(p, _)| p == "lib/ds/base.rb").unwrap().1.clone();
    let user = texts.iter().find(|(p, _)| p == "spec/use_spec.rb").unwrap().1.clone();
    let edits: Vec<(&str, String)> = vec![
        // Ds.new 의 몸이 세 문장이 아니게 되면 Ds.new 블록의 줄이 사라진다
        ("lib/ds/base.rb", base.replacen("    base.class_eval(&block) if block_given?\n    base\n", "    puts 2\n    base.class_eval(&block) if block_given?\n    base\n", 1)),
        ("lib/ds/base.rb", base.clone()),
        // 단일 메서드 set 의 이름이 바뀌면 set 줄이 사라진다
        ("lib/ds/base.rb", base.replacen("def set(k, v)", "def put(k, v)", 1)),
        ("lib/ds/base.rb", base.clone()),
        // Sub 가 부모를 잃으면 Sub 를 부모로 쓰는 블록의 set 이 사라진다
        ("lib/ds/base.rb", base.replacen("class Sub < Base", "class Sub", 1)),
        ("lib/ds/base.rb", base.clone()),
        // 쓰는 쪽이 부모를 Base 로 바꾸면 extra 가 사라진다
        ("spec/use_spec.rb", user.replacen("Class.new(Ds::Sub) do\n  extra 6", "Class.new(Ds::Base) do\n  extra 6", 1)),
        ("spec/use_spec.rb", user.clone()),
        // Ds 의 def self.new 가 없어지면 Ds.new 블록 줄이 모두 사라진다
        ("lib/ds/base.rb", base.replacen("  def self.new(base = Base, &block)\n    base = Class.new(base)\n    base.class_eval(&block) if block_given?\n    base\n  end\n", "", 1)),
        ("lib/ds/base.rb", base.clone()),
    ];
    for (i, (path, text)) in edits.into_iter().enumerate() {
        let one = common::facts(&[(path.to_string(), text.clone())]).remove(0);
        let at = facts.iter().position(|f| f.path == path).unwrap();
        facts[at] = common::facts(&[(path.to_string(), text.clone())]).remove(0);
        texts[at].1 = text;
        incr.apply(vec![Change { path: path.to_string(), facts: Some(one.facts) }], None::<std::collections::HashSet<String>>, &mut Laps::default());
        assert_eq!(incr.table(), fresh(&specs, &facts), "고침 {i} ({path}) 뒤 표가 처음부터 푼 것과 다르다");
        if i == 0 {
            let t = incr.table();
            assert!(!t.contains("block-new") && t.contains("block-self"), "def self.new 몸이 바뀌어도 block-new 가 남았다\n{t}");
        }
    }
}

/// p15 — 확정(block-self)은 `Class.new(Base)` 블록 직속이고 훅이 같은 이름 모듈을 끼우지 못할 때만이다.
/// 람다 · `each` 를 지난 부름은 짐작(block-nested). `inherited` 훅이 (저장소 안) 같은 이름의 인스턴스 메서드를 둔 모듈을 끼우거나 풀 수 없는 것을 끼우면 짐작(block-hook).
/// 같은 이름이 없는 모듈을 끼우거나 아무것도 안 끼우는 훅은 확정 그대로. `included` · `extended` 훅이 끼우는 모듈은 클래스 자신의 메서드 바로 뒤라서 자기 메서드를 찾은 곳은 가리지 못한다.
#[test]
fn ruby_block_self_stays_extracted_only_for_direct_and_hook_safe_calls() {
    assert_fixture(RB_NARROW);
}

const RB_NARROW: &str = r####"=== lib/nw/model.rb
class Model
  def self.validates(*a)
    1
  end
  def self.check(n)
    2
  end
  def self.plain(n)
    3
  end
end
=== lib/nw/hooks.rb
class Hk
  def self.inherited(sub)
    super
    sub.extend(Hooked)
  end
  def self.desc(t, n)
    4
  end
  def self.opts
    5
  end
end
module Hooked
  def desc(t, n)
    6
  end
end
class Hk2
  def self.inherited(sub)
    super
    sub.extend(Plain)
  end
  def self.keep(t)
    7
  end
end
module Plain
  def other(t)
    8
  end
end
class Hk3
  def self.inherited(sub)
    mod = Module.new
    sub.extend(mod)
  end
  def self.dyn(t)
    9
  end
end
class Hk4
  def self.inherited(sub)
    sub.extend(Outside::Ext)
  end
  def self.far(t)
    10
  end
end
class Hk5
  def self.inherited(sub)
    super
    sub.instance_variable_set(:@x, 1)
  end
  def self.calm(t)
    11
  end
end
class HkRoot
  def self.inherited(sub)
    sub.send(:extend, Hooked2)
  end
end
class HkMid < HkRoot
  def self.deep(t)
    12
  end
end
module Hooked2
  def deep(t)
    13
  end
end
=== lib/nw/mixed.rb
module Concern
  def self.included(base)
    base.extend(ClassMethods)
  end
  module ClassMethods
    def own_m(t)
      14
    end
    def cm_only(t)
      15
    end
  end
end
class Root
  def self.cm_only(t)
    16
  end
end
class Mixed < Root
  include Concern
  def self.own_m(t)
    17
  end
end
module Ext
  def self.extended(base)
    base.extend(More)
  end
  def ext_m(t)
    18
  end
end
module More
  def ext_m(t)
    19
  end
end
class Ext5
  extend Ext
end
=== spec/nw_spec.rb
Class.new(Model) do
  validates :a, if: -> { check 3 }
  [1].each { plain 4 }
  plain 5
end
Class.new(Hk) do
  desc "x", "y"
  opts()
end
Class.new(Hk2) do
  keep 1
end
Class.new(Hk3) do
  dyn 2
end
Class.new(Hk4) do
  far 3
end
Class.new(Hk5) do
  calm 4
end
Class.new(HkMid) do
  deep 5
end
Class.new(Mixed) do
  own_m 6
  cm_only 7
end
Class.new(Ext5) do
  ext_m 8
end
--- expect
# 읽개가 낸 줄을 베낀 것이 아니라 아래 뜻을 확인한 목록이다(소스 읽기)
# nw_spec.rb 2: validates 는 블록 직속 — Model 의 def self.validates. check 는 `if:` 람다 안이라 인스턴스에서 풀릴 수도 있어 직속이 아니면 짐작(block-nested)
# nw_spec.rb 3-4: each 블록 안(3)은 직속이 아니라 짐작, 직속(4)은 확정
# nw_spec.rb 7-8: Hk 의 inherited 훅이 `sub.extend(Hooked)` 로 desc 를 둔 모듈을 끼운다 — 실제 대상은 Hooked#desc 라 Hk.desc 를 확정으로 못 낸다(7). opts 는 Hooked 에 없다(8)
# nw_spec.rb 11: Hk2 의 훅이 끼우는 Plain 에는 keep 이 없다 — 확정 그대로
# nw_spec.rb 14: Hk3 의 훅이 변수 `mod` 를 끼운다 — 무엇인지 몰라 짐작
# nw_spec.rb 17: Hk4 의 훅이 저장소 밖 Outside::Ext 를 끼운다 — 몰라서 짐작
# nw_spec.rb 20: Hk5 의 훅은 아무것도 안 끼운다 — 확정
# nw_spec.rb 23: 부모 HkRoot 의 훅이 send(:extend, Hooked2) 로 deep 을 둔 모듈을 끼운다 — 하위 클래스 사슬 맨 앞이라 HkMid.deep 보다 먼저 닿는다 — 짐작
# nw_spec.rb 26: own_m 은 Mixed 자기 메서드(21) — Concern.included 가 끼운 ClassMethods 에도 own_m 이 있지만 자기 메서드 뒤라 가리지 못한다 — 확정
# nw_spec.rb 27: cm_only 는 부모 Root 의 것(15) — Mixed 가 섞은 Concern 의 included 훅이 끼운 ClassMethods 에 cm_only 가 있어 Root 보다 먼저 닿는다 — 짐작
# nw_spec.rb 30: ext_m 은 Ext5 가 extend 한 Ext 의 것(29) — Ext.extended 훅이 끼운 More 에도 ext_m 이 있고 더 나중에 끼웠으니 먼저 닿는다 — 짐작
spec/nw_spec.rb 2 lib/nw/model.rb:2 validates call block-self EXTRACTED
spec/nw_spec.rb 2 lib/nw/model.rb:5 check call block-nested INFERRED
spec/nw_spec.rb 3 lib/nw/model.rb:8 plain call block-nested INFERRED
spec/nw_spec.rb 4 lib/nw/model.rb:8 plain call block-self EXTRACTED
spec/nw_spec.rb 7 lib/nw/hooks.rb:6 desc call block-hook INFERRED
spec/nw_spec.rb 8 lib/nw/hooks.rb:9 opts call block-self EXTRACTED
spec/nw_spec.rb 11 lib/nw/hooks.rb:23 keep call block-self EXTRACTED
spec/nw_spec.rb 14 lib/nw/hooks.rb:37 dyn call block-hook INFERRED
spec/nw_spec.rb 17 lib/nw/hooks.rb:45 far call block-hook INFERRED
spec/nw_spec.rb 20 lib/nw/hooks.rb:54 calm call block-self EXTRACTED
spec/nw_spec.rb 23 lib/nw/hooks.rb:64 deep call block-hook INFERRED
spec/nw_spec.rb 26 lib/nw/mixed.rb:21 own_m call block-self EXTRACTED
spec/nw_spec.rb 27 lib/nw/mixed.rb:15 cm_only call block-hook INFERRED
spec/nw_spec.rb 30 lib/nw/mixed.rb:29 ext_m call block-hook INFERRED
"####;

/// 훅 정의 · 훅이 끼우는 모듈 · 모듈의 메서드 · 부름이 바뀌어도 고쳐 온 길(incr)이 처음부터 푼 표와 바이트까지 같고, 바뀐 만큼 block-hook 줄이 늘고 준다.
#[test]
fn ruby_block_hook_incremental_matches_a_fresh_resolve() {
    let specs = spec::load(None).unwrap();
    let (files, ..) = fixture::parse(RB_NARROW);
    let mut texts: Vec<(String, String)> = files;
    let mut facts = common::facts(&texts);
    let (mut incr, _) = Incr::new(&specs, common::facts(&texts), None::<std::collections::HashSet<String>>, IncrOpts::default(), &mut Laps::default());
    assert_eq!(incr.table(), fresh(&specs, &facts));
    let count = |t: &str, w: &str| t.matches(w).count();
    let before = incr.table();
    assert_eq!((count(&before, "block-hook"), count(&before, "block-nested")), (6, 2), "{before}");
    let text_of = |texts: &[(String, String)], p: &str| texts.iter().find(|(f, _)| f == p).unwrap().1.clone();
    let (hooks, mixed, spec_rb) = (text_of(&texts, "lib/nw/hooks.rb"), text_of(&texts, "lib/nw/mixed.rb"), text_of(&texts, "spec/nw_spec.rb"));
    // (고침, 고친 뒤 block-hook 줄 수, block-nested 줄 수)
    let edits: Vec<(&str, String, usize, usize)> = vec![
        // Hooked 가 desc 를 잃으면 desc 줄이 확정으로 돌아온다
        ("lib/nw/hooks.rb", hooks.replacen("def desc(t, n)\n    6", "def descx(t, n)\n    6", 1), 5, 2),
        ("lib/nw/hooks.rb", hooks.clone(), 6, 2),
        // Hk 의 훅이 아무것도 안 끼우면 desc 줄이 확정으로 돌아온다
        ("lib/nw/hooks.rb", hooks.replacen("    sub.extend(Hooked)\n", "", 1), 5, 2),
        ("lib/nw/hooks.rb", hooks.clone(), 6, 2),
        // Hk2 의 훅이 끼우는 Plain 에 keep 이 생기면(이름이 other → keep) keep 줄이 짐작으로 내려간다
        ("lib/nw/hooks.rb", hooks.replacen("def other(t)\n    8", "def keep(t)\n    8", 1), 7, 2),
        ("lib/nw/hooks.rb", hooks.clone(), 6, 2),
        // 풀 수 없는 훅(Hk3)이 아무것도 안 끼우면 dyn 이 확정
        ("lib/nw/hooks.rb", hooks.replacen("    sub.extend(mod)\n", "    mod.to_s\n", 1), 5, 2),
        ("lib/nw/hooks.rb", hooks.clone(), 6, 2),
        // ClassMethods 가 cm_only 를 잃으면 cm_only 줄이 확정
        ("lib/nw/mixed.rb", mixed.replacen("def cm_only(t)\n      15", "def cm_onlyx(t)\n      15", 1), 5, 2),
        ("lib/nw/mixed.rb", mixed.clone(), 6, 2),
        // More 가 ext_m 을 잃으면 ext_m 줄이 확정
        ("lib/nw/mixed.rb", mixed.replacen("module More\n  def ext_m(t)", "module More\n  def ext_x(t)", 1), 5, 2),
        ("lib/nw/mixed.rb", mixed.clone(), 6, 2),
        // 쓰는 쪽: 람다 안 check 를 블록 직속으로 올리면 block-nested 가 하나 준다
        ("spec/nw_spec.rb", spec_rb.replacen("validates :a, if: -> { check 3 }", "validates :a\n  check 3", 1), 6, 1),
        ("spec/nw_spec.rb", spec_rb.clone(), 6, 2),
        // 부모 HkRoot 의 훅이 사라지면 deep 이 확정
        ("lib/nw/hooks.rb", hooks.replacen("  def self.inherited(sub)\n    sub.send(:extend, Hooked2)\n  end\n", "", 1), 5, 2),
        ("lib/nw/hooks.rb", hooks.clone(), 6, 2),
    ];
    for (i, (path, text, hooked, nested)) in edits.into_iter().enumerate() {
        let one = common::facts(&[(path.to_string(), text.clone())]).remove(0);
        let at = facts.iter().position(|f| f.path == path).unwrap();
        facts[at] = common::facts(&[(path.to_string(), text.clone())]).remove(0);
        texts[at].1 = text;
        incr.apply(vec![Change { path: path.to_string(), facts: Some(one.facts) }], None::<std::collections::HashSet<String>>, &mut Laps::default());
        let t = incr.table();
        assert_eq!(t, fresh(&specs, &facts), "고침 {i} ({path}) 뒤 표가 처음부터 푼 것과 다르다");
        assert_eq!((count(&t, "block-hook"), count(&t, "block-nested")), (hooked, nested), "고침 {i} ({path}) 뒤 짐작 줄 수가 다르다\n{t}");
    }
}
