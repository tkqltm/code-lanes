//! 만들기(`new Foo()`)의 같은 이름공간 · 연 이름공간 풀이를 C# · Scala 에서 확정으로 올리는 규칙(Conf.new_scoped_unique · new_scoped_closed)의 시험.
//! Java · Kotlin 은 tests/api.rs 의 java_new_scoped_draws_only_unshadowed_classes 가 본다. 기대 줄은 원문의 뜻으로 적었다 — 없는 줄 · 더 있는 줄 모두 틀림.

fn assert_fixture(text: &str) {
    let specs = code_lanes_tsread::spec::load(None).unwrap();
    let (missing, extra, notes, _gaps) = code_lanes_tsread::fixture::run(&specs, text);
    assert!(missing.is_empty() && extra.is_empty() && notes.is_empty(), "모자람 {missing:?}\n남음 {extra:?}\n알림 {notes:?}");
}

/// C#: `Foo` 와 `Foo<T>` 는 다른 타입이다(@twin). 부름과 짝 표시가 같은 클래스 · 구조체 · 인터페이스가 저장소에 하나뿐일 때만 확정한다.
#[test]
fn csharp_new_scoped_draws_only_unique_untwinned_types() {
    assert_fixture(CS_NEW_SCOPED);
}

/// Scala: `object Foo` 는 `new Foo` 가 닿는 클래스가 아니다(@twin). 클래스 · 트레이트가 하나뿐이고 이 파일이 밖 꾸러미를 통째로 열지 않았을 때만 확정한다.
#[test]
fn scala_new_scoped_draws_only_unique_classes_in_closed_files() {
    assert_fixture(SC_NEW_SCOPED);
}

const CS_NEW_SCOPED: &str = r####"=== nw/a/Box.cs
namespace Nw.A;

public class Box<T> { }
=== nw/a/Cell.cs
namespace Nw.A;

public class Cell { }
=== nw/a/Dup.cs
namespace Nw.A;

public class Dup { }
=== nw/a/Gadget.cs
namespace Nw.A;

public class Gadget { }
=== nw/a/Holder.cs
namespace Nw.A;

public class Holder
{
    public class Gadget { }
}
=== nw/a/Pair.cs
namespace Nw.A;

public class Pair { }
public class Pair<T> { }
=== nw/a/Slot.cs
namespace Nw.A;

public class Slot<T> { }
=== nw/a/Use.cs
namespace Nw.A;

public class Use
{
    public void Run()
    {
        var w = new Widget();
        var b = new Box<int>();
        var c = new Cell<int>();
        var s = new Slot();
        var p = new Pair();
        var q = new Pair<int>();
        var g = new Gadget();
        var d = new Dup();
    }
}
=== nw/a/Widget.cs
namespace Nw.A;

public class Widget { }
=== nw/b/Open.cs
using Nw.A;

namespace Nw.B;

public class Open
{
    public void Run()
    {
        var w = new Widget();
        var b = new Box<string>();
    }
}
=== nw/c/Dup.cs
namespace Nw.C;

public class Dup { }
--- expect
# 같은 이름공간 · using 으로 연 이름공간의 클래스 하나를 만들면 확정(new-same-package · new-imported-scope)
nw/a/Use.cs 7 nw/a/Widget.cs Widget call new-same-package EXTRACTED
nw/b/Open.cs 9 nw/a/Widget.cs Widget call new-imported-scope EXTRACTED
# 타입 인자가 붙은 만들기는 타입 매개변수가 붙은 정의와 짝일 때만 확정 — Box<T> 를 new Box<int>() 로 만들기
nw/a/Use.cs 8 nw/a/Box.cs Box call new-same-package EXTRACTED
nw/b/Open.cs 10 nw/a/Box.cs Box call new-imported-scope EXTRACTED
# 짝이 안 맞으면 짐작: new Cell<int>() 는 인자 없는 Cell 이 아니다 · new Slot() 은 Slot<T> 가 아니다(둘 다 같은 이름의 밖 타입일 수 있다)
nw/a/Use.cs 9 nw/a/Cell.cs Cell call same-package
nw/a/Use.cs 10 nw/a/Slot.cs Slot call same-package
# 한 파일에 Pair 와 Pair<T> 가 둘 다 있으면 타입 인자로 가른다 — new Pair<int>() 는 넷째 줄의 Pair<T>(prove 의 typed-new)
nw/a/Use.cs 11 nw/a/Pair.cs:3 Pair call new-same-package EXTRACTED
nw/a/Use.cs 12 nw/a/Pair.cs:4 Pair call typed-new EXTRACTED
# 이름만으로는 여럿이어도 보이는 자리로는 하나다 — Use 는 부모가 없어 Holder.Gadget 이 안 보이고, Nw.C.Dup 은 열지 않았다(typed-new)
nw/a/Use.cs 13 nw/a/Gadget.cs Gadget call typed-new EXTRACTED
nw/a/Use.cs 14 nw/a/Dup.cs Dup call typed-new EXTRACTED
"####;

const SC_NEW_SCOPED: &str = r####"=== p/a/Dup.scala
package p.a

class Dup
=== p/a/Pt.scala
package p.a

case class Pt(x: Int)

object Pt {
  val zero: Pt = Pt(0)
}
=== p/a/Registry.scala
package p.a

object Registry {
  def apply(n: Int): Int = n
}
=== p/a/Use.scala
package p.a

class Use {
  val w = new Widget
  val p = Pt(1)
  val r = Registry(2)
  val d = new Dup
}
=== p/a/Widget.scala
package p.a

class Widget
=== p/b/Open.scala
package p.b

import p.a._

class Open {
  val w = new Widget
}
=== p/a/syntax.scala
package p.a

object syntax {
  val x = 1
}
=== p/a/UseRel.scala
package p.a

import syntax._

class UseRel {
  val w = new Widget
}
=== p/c/Ext.scala
package p.c

import cats.implicits._
import p.a._

class Ext {
  val w = new Widget
}
=== p/d/Dup.scala
package p.d

class Dup
--- expect
# 같은 꾸러미 · import p.a._ 로 연 꾸러미의 클래스 하나를 만들면 확정. case class 의 짝 object 가 있어도(Pt) 클래스 하나면 Pt(1) 도 확정
p/a/Use.scala 4 p/a/Widget.scala Widget call new-same-package EXTRACTED
p/a/Use.scala 5 p/a/Pt.scala Pt call new-same-package EXTRACTED
p/b/Open.scala 6 p/a/Widget.scala Widget call new-imported-scope EXTRACTED
# object 뿐인 이름(Registry(2) — 클래스가 아니라 object 의 apply) · 같은 이름 클래스가 꾸러미 둘에 있는 Dup · 밖 꾸러미를 통째로 연 파일(import cats.implicits._)은 짐작
p/a/Use.scala 6 p/a/Registry.scala Registry call same-package
p/a/Use.scala 7 p/a/Dup.scala Dup call same-package
p/c/Ext.scala 7 p/a/Widget.scala Widget call imported-scope
# 상대 import(import syntax._ — 우리 읽개가 풀지 못한다)가 있는 파일도 닫힌 파일이 아니라 짐작
p/a/UseRel.scala 6 p/a/Widget.scala Widget call same-package
"####;
