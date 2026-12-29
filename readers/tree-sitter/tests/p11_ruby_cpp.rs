//! p11 ruby-cpp — Ruby 인스턴스 메서드의 받는 쪽 없는 부름(inst-scope) · attr_* 정의 · C++ 대문자 매크로 줄 뒤 template 함수.
//! 정답표로 채점한 숫자는 이 시험이 다루지 않는다. 여기서는 잇는 줄과 잇지 않는 줄의 목록만 고정한다.

fn assert_fixture(text: &str) {
    let specs = code_lanes_tsread::spec::load(None).unwrap();
    let (missing, extra, notes, _gaps) = code_lanes_tsread::fixture::run(&specs, text);
    assert!(missing.is_empty() && extra.is_empty() && notes.is_empty(), "모자람 {missing:?}\n남음 {extra:?}\n알림 {notes:?}");
}

/// 같은 클래스 안 자기 것과 섞은 모듈 것이 겹치면(prepend 인지 include 인지 모른다) 가리지 않고, 모듈 메서드의 부름(섞어 넣은 클래스가 덮어쓸 수 있다)도 가리지 않는다.
/// 섞은 모듈 하나만 그 이름을 두면 그 모듈로(확정), 이름이 `?` 로 끝나면 `?` 없는 부름과 다른 메서드다.
#[test]
fn ruby_inst_scope_stops_where_the_chain_forks() {
    assert_fixture(RB_FORK);
}

const RB_FORK: &str = r####"=== lib/fk/shared.rb
module Fk
  module Shared
    def twice(x)
      x * 2
    end
    def both(x)
      x
    end
    def ready?
      true
    end
    def call_up
      twice(1)
    end
  end
end
=== lib/fk/box.rb
module Fk
  class Box
    include Shared
    def both(x)
      x + 1
    end
    def ready
      true
    end
  end
end
=== lib/fk/user.rb
module Fk
  class User < Box
    def run
      twice(2)
      both(3)
      ready
      ready?
    end
  end
end
--- expect
lib/fk/user.rb 4 lib/fk/shared.rb twice call inst-scope EXTRACTED
lib/fk/user.rb 6 lib/fk/box.rb ready call inst-scope EXTRACTED
lib/fk/user.rb 7 lib/fk/shared.rb ready? call inst-scope EXTRACTED
# 자기 것(Box#both)은 섞은 모듈 것(Shared#both)보다 먼저 불린다 — 이 방식은 갈림에서 멈추지만 부모 사슬이 가까운 것 하나를 짐작으로 낸다
lib/fk/user.rb 5 lib/fk/box.rb both call inherited INFERRED
"####;

/// attr_reader · attr_accessor 가 만든 읽기 메서드는 정의다 — `class << self` 안의 것은 클래스 자신의 메서드라 `Config.limit` 이 그것으로 간다(qualified).
/// attr_writer 는 읽기 메서드를 만들지 않아 `Config.level` 은 줄이 없다. alias_method 의 새 이름도 정의다.
/// `class << self` 안의 attr · alias_method 는 클래스 자신의 메서드(single)라 인스턴스 메서드의 부름(inst-scope)을 가리지 않는다.
#[test]
fn ruby_attr_and_alias_method_are_definitions() {
    assert_fixture(RB_ATTR);
}

const RB_ATTR: &str = r####"=== lib/at/config.rb
module At
  class Config
    class << self
      attr_accessor :limit
      attr_writer :level
      def fetch_all
        1
      end
      alias_method :fetch_every, :fetch_all
    end
  end
end
=== lib/at/base.rb
module At
  class Base
    def limit
      1
    end
  end
end
=== lib/at/child_cfg.rb
module At
  class Child < Base
    class << self
      attr_accessor :limit
    end
  end
end
=== lib/at/child.rb
module At
  class Child < Base
    def run
      limit
      nil
    end
  end
end
=== lib/at/use.rb
module At
  def self.run
    Config.limit
    Config.level
    Config.fetch_every
  end
end
--- expect
lib/at/use.rb 3 lib/at/config.rb limit call qualified
lib/at/use.rb 5 lib/at/config.rb fetch_every call qualified
# 다른 파일에서 다시 연 `class << self` 안의 attr_accessor 는 클래스 자신의 메서드라 인스턴스 메서드 limit 의 부름(Base#limit)을 가리지 않는다
lib/at/child.rb 4 lib/at/base.rb limit call inst-scope EXTRACTED
"####;

/// 대문자 매크로 한 줄 뒤에 `template` 이 오면 그 줄을 비우고 읽는다 — 앞 줄 매크로가 뒤 템플릿 함수 전체를 ERROR 로 삼켜 정의가 안 읽히던 것.
/// 그래서 플랫폼 변형 둘이 모두 후보가 되어(ambiguous) 한쪽으로 확정하지 않고, 같은 파일 뒤쪽 정의는 이름공간을 잃지 않는다.
#[test]
fn cpp_macro_line_before_template_does_not_hide_the_definition() {
    assert_fixture(CPP_MACRO);
}

const CPP_MACRO: &str = r####"=== inc/pl/clang.h
#pragma once
namespace pl {
PL_IGNORE_ALIGNMENT_BEGIN
template <typename T>
inline T fetch(const volatile T *a) {
  return *a;
}
PL_IGNORE_ALIGNMENT_END
}
=== inc/pl/msvc.h
#pragma once
namespace pl {
template <typename T>
inline T fetch(const volatile T *a) { return *a; }
}
=== inc/pl/all.h
#pragma once
#include "pl/clang.h"
#include "pl/msvc.h"
=== src/pl/use.cc
#include "pl/all.h"
namespace pl {
int go(int *p) { return fetch(p); }
}
--- expect
src/pl/use.cc 1 inc/pl/all.h all import import-path
inc/pl/all.h 2 inc/pl/clang.h clang import import-path
inc/pl/all.h 3 inc/pl/msvc.h msvc import import-path
src/pl/use.cc 3 inc/pl/clang.h fetch call ambiguous AMBIGUOUS
src/pl/use.cc 3 inc/pl/msvc.h fetch call ambiguous AMBIGUOUS
"####;

/// 다른 클래스(`FormBuilder`)가 `attr_reader :wrapper` 로 같은 이름의 메서드를 이 파일에 두어도, 받는 쪽 `SimpleForm.wrapper` 의 것은 아니다 —
/// 받는 쪽 클래스를 이 파일이 다시 열었다는 것만으로 "이 파일 안 클래스의 것" 이라 보고 줄을 버리면 맞게 잇던 확정(qualified)을 잃는다.
/// 받는 쪽 클래스 안(`Local.wrapper` 가 아니라 `Local` 이 두 `def self.wrapper`)에 같은 이름이 있으면 여전히 이 파일 것이라 잇지 않는다.
#[test]
fn ruby_attr_reader_of_the_same_name_in_another_class_does_not_hide_a_qualified_call() {
    assert_fixture(RB_ATTR_NAME);
}

const RB_ATTR_NAME: &str = r####"=== lib/sf.rb
module Sf
  def self.wrapper(name)
    name
  end
end
=== lib/sf/builder.rb
module Sf
  class Builder < Base
    attr_reader :wrapper
    def initialize(options)
      @wrapper = Sf.wrapper(options)
    end
  end
end
=== lib/lc.rb
module Lc
  def self.wrapper(name)
    name
  end
end
=== lib/lc/own.rb
module Lc
  def self.wrapper(name)
    name
  end
  def self.use
    Lc.wrapper(1)
  end
end
--- expect
lib/sf/builder.rb 5 lib/sf.rb wrapper call qualified
"####;

/// `Foo.x = 1` 은 읽기 메서드 `x` 가 아니라 쓰기 메서드 `x=` 의 부름이다. attr_reader 가 정의로 읽힌 뒤에도 읽기 정의로 잇지 않고(틀린 확정),
/// 명시한 `def x=` 로 잇는다. `Foo.x` 는 그대로 읽기 메서드로, `+=` · `||=` 는 읽기도 하니 읽기 메서드로 간다. attr_accessor 의 쓰기는 정의로 읽지 않아 줄이 없다.
#[test]
fn ruby_assignment_call_goes_to_the_writer_not_the_reader() {
    assert_fixture(RB_WRITER);
}

const RB_WRITER: &str = r####"=== lib/wr/conf.rb
module Wr
  class << self
    attr_reader :level
    def level=(v)
      @level = v
    end
    attr_accessor :mode
  end
end
=== lib/wr/use.rb
Wr.level = 1
Wr.level
Wr.level ||= 2
Wr.mode = :fast
Wr.mode
--- expect
lib/wr/use.rb 1 lib/wr/conf.rb level= call qualified
lib/wr/use.rb 2 lib/wr/conf.rb level call qualified
lib/wr/use.rb 3 lib/wr/conf.rb level call qualified
lib/wr/use.rb 5 lib/wr/conf.rb mode call qualified
"####;
