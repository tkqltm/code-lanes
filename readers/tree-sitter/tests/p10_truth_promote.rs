//! p10 truth-promote — Python 필드 타입의 `None` 중립(field-type-none)과 다시 내보내기를 거친 만든 값 · 필드 타입의 따로 이름(…-reexport).
//! 정답표로 채점한 숫자는 이 시험이 다루지 않는다. 여기서는 잇는 줄과 잇지 않는 줄의 목록만 고정한다.

fn assert_fixture(text: &str) {
    let specs = code_lanes_tsread::spec::load(None).unwrap();
    let (missing, extra, notes, _gaps) = code_lanes_tsread::fixture::run(&specs, text);
    assert!(missing.is_empty() && extra.is_empty() && notes.is_empty(), "모자람 {missing:?}\n남음 {extra:?}\n알림 {notes:?}");
}

/// `self.x = None` 은 타입을 정하지 않는 중립 자리다 — 다른 자리가 모두 한 클래스면 그 클래스로 잇되 짐작(field-type-none)으로만 낸다.
/// 다른 부름 · 매개변수 대입이 끼면 잇지 않고, 타입 글이 있는 `x: Foo = None` 은 그 타입으로(field-type…), None 뿐인 필드는 못 잇는다.
/// 다시 내보내기(`__init__` 의 `from … import Client`)를 거친 클래스는 가져오기가 확정이면 …-reexport(Python 은 확정).
#[test]
fn python_none_is_neutral_and_reexport_has_its_own_names() {
    assert_fixture(PY_NONE);
}

const PY_NONE: &str = r####"=== rp/pkg/__init__.py
from rp.pkg.core import Client
=== rp/pkg/core.py
class Client:
    def get_c(self):
        return 1

    def get_d(self):
        return 2
=== rp/use.py
from rp.pkg import Client


class Holder:
    def __init__(self):
        self.c = None

    def open(self):
        self.c = Client()

    def run(self):
        self.c.get_c()


class Both:
    def __init__(self, other):
        self.c = Client()
        self.c = other

    def run(self):
        self.c.get_d()


class Annotated:
    def __init__(self):
        self.c: Client = None

    def run(self):
        self.c.get_c()


class Reset:
    def __init__(self):
        self.c = Client()

    def close(self):
        self.c = None

    def run(self):
        self.c.get_d()


class Unset:
    def __init__(self):
        self.c = None

    def run(self):
        self.c.get_c()


def make():
    x = Client()
    x.get_c()
--- expect
# 가져오기 · 클래스 이름(다시 내보내기 reexport 로 core.py 의 Client)
rp/pkg/__init__.py 1 rp/pkg/core.py core import import-module
rp/use.py 1 rp/pkg/core.py core import import-module
rp/use.py 9 rp/pkg/core.py Client call reexport
rp/use.py 17 rp/pkg/core.py Client call reexport
rp/use.py 34 rp/pkg/core.py Client call reexport
rp/use.py 52 rp/pkg/core.py Client call reexport
# Holder: None 뒤 Client() — 중립이라 잇되 짐작(다시 내보내기를 거쳐 field-type-none-loose)
rp/use.py 12 rp/pkg/core.py:2 get_c call field-type-none-loose INFERRED
# Both: 다른 자리가 매개변수를 그대로 담음(타입 모름) — 잇지 않고 예전 길(이름 하나뿐인 메서드)
rp/use.py 21 rp/pkg/core.py:5 get_d call unique-method
# Annotated: 타입 글이 있는 `self.c: Client = None` 은 적은 타입으로(다시 내보내기를 거친 field-type-reexport, Python 은 확정)
rp/use.py 29 rp/pkg/core.py:2 get_c call field-type-reexport EXTRACTED
# Reset: Client() 뒤 close 에서 None 으로 되돌림 — 중립
rp/use.py 40 rp/pkg/core.py:5 get_d call field-type-none-loose INFERRED
# Unset: None 뿐인 필드는 타입이 없다
rp/use.py 48 rp/pkg/core.py:2 get_c call unique-method
# 만든 값 대입을 다시 내보내기로 푼 것(new-assign-reexport, Python 은 확정)
rp/use.py 53 rp/pkg/core.py:2 get_c call new-assign-reexport EXTRACTED
"####;

/// TypeScript 는 `…-reexport` 이름을 grades 에 적지 않았으므로 다시 내보내기를 거친 필드 타입 · 만든 값은 예전대로 …-loose(짐작)다.
#[test]
fn typescript_reexport_stays_loose() {
    assert_fixture(TS_REEXPORT);
}

const TS_REEXPORT: &str = r####"=== rt/impl.ts
export class Svc {
  run() { return 1 }
}
=== rt/index.ts
export { Svc } from './impl'
=== rt/use.ts
import { Svc } from './index'

export class Ctor {
  private svc: Svc
  constructor() {
    this.svc = new Svc()
  }
  go() { this.svc.run() }
}

export function make() {
  const s = new Svc()
  s.run()
}
--- expect
rt/index.ts 1 rt/impl.ts impl import import-path
rt/use.ts 1 rt/index.ts index import import-path
rt/use.ts 6 rt/impl.ts Svc call reexport
rt/use.ts 8 rt/impl.ts:2 run call field-type-loose INFERRED
rt/use.ts 12 rt/impl.ts Svc call reexport
rt/use.ts 13 rt/impl.ts:2 run call new-assign-loose INFERRED
"####;

/// 물려받은 메서드는 가장 가까운 조상의 것이 불린다 — 더 위의 같은 이름(덮어써진 것)으로 확정하거나 후보로 늘어놓지 않는다.
/// 조상끼리 위아래가 아니면(갈래가 다른 두 부모) 예전대로 후보로 둔다.
#[test]
fn inherited_picks_the_nearest_override() {
    assert_fixture(NEAREST_TS);
    assert_fixture(NEAREST_PY);
}

const NEAREST_TS: &str = r####"=== nt/menu.ts
export class Menu {
  refresh() { return 1 }
  close() { return 2 }
}
export class SwitchMenu extends Menu {
  refresh() { return 3 }
}
=== nt/deep.ts
import { SwitchMenu } from './menu'
export class Deep extends SwitchMenu {
  close() { return 4 }
}
=== nt/use.ts
import { Deep } from './deep'
export class Nfc extends Deep {
  go() {
    this.refresh()
    this.close()
  }
}
--- expect
nt/deep.ts 1 nt/menu.ts menu import import-path
nt/use.ts 1 nt/deep.ts deep import import-path
nt/use.ts 4 nt/menu.ts:6 refresh call inherited EXTRACTED
nt/use.ts 5 nt/deep.ts:3 close call inherited EXTRACTED
"####;

const NEAREST_PY: &str = r####"=== np/base.py
class Base:
    def run(self):
        return 1


class Left(Base):
    def run(self):
        return 2


class Right(Base):
    pass
=== np/other.py
class Mixin:
    def run(self):
        return 3
=== np/use.py
from np.base import Left, Right
from np.other import Mixin


class One(Right, Left):
    def go(self):
        self.run()


class Two(Left, Mixin):
    def go(self):
        self.run()
--- expect
np/use.py 1 np/base.py base import import-module
np/use.py 2 np/other.py other import import-module
# 옆 클래스 Two 의 부모(Mixin)는 보지 않고, Base 의 것은 Left 가 덮어썼다
np/use.py 7 np/base.py:7 run call inherited EXTRACTED
np/use.py 12 np/base.py run call ambiguous
np/use.py 12 np/other.py run call ambiguous
"####;

/// 같은 이름의 클래스가 다른 파일에도 있으면 그 이름의 사슬로는 덮어쓴 것을 가리지 못한다 — 후보로 둔다
#[test]
fn inherited_does_not_choose_between_same_named_classes() {
    assert_fixture(SAME_NAME);
}

const SAME_NAME: &str = r####"=== ns/menu.ts
export class Menu {
  refresh() { return 1 }
}
=== ns/slider.ts
import { Menu } from './menu'
export class Slider extends Menu {
  slide() { return 1 }
}
=== ns/phone/slider.ts
export class Slider {
  refresh() { return 2 }
}
=== ns/use.ts
import { Slider } from './slider'
export class Zoom extends Slider {
  go() { this.refresh() }
}
--- expect
ns/slider.ts 1 ns/menu.ts menu import import-path
ns/use.ts 1 ns/slider.ts slider import import-path
ns/use.ts 3 ns/menu.ts refresh call ambiguous
ns/use.ts 3 ns/phone/slider.ts refresh call ambiguous
"####;

/// 블록 안에서만 보이는 이름(`let` · `const`)의 타입은 그 블록 밖의 같은 이름에 붙지 않는다. `var` 는 함수 전체다.
#[test]
fn new_assign_stays_inside_its_block() {
    assert_fixture(BLOCK_TS);
    assert_fixture(BLOCK_LUA);
}

const BLOCK_TS: &str = r####"=== nb/store.ts
export class Store {
  save() { return 1 }
}
=== nb/other.ts
export class Other {
  save() { return 1 }
}
=== nb/use.ts
import { Store } from './store'
import { Other } from './other'

export function free(x: number) {
  if (x) {
    const cur = new Store()
    cur.save()
  }
  cur.save()
}

const top = new Other()
export function shadow(x: number) {
  for (let top = new Store(); x < 1; x++) {
    top.save()
  }
  top.save()
}

export function hoisted(x: number) {
  if (x) {
    var it = new Store()
  }
  it.save()
}
--- expect
nb/use.ts 1 nb/store.ts store import import-path
nb/use.ts 2 nb/other.ts other import import-path
nb/use.ts 6 nb/store.ts Store call item
nb/use.ts 7 nb/store.ts:2 save call new-assign EXTRACTED
# 블록 밖의 cur 는 모르는 이름이다
nb/use.ts 9 nb/other.ts save call ambiguous
nb/use.ts 9 nb/store.ts save call ambiguous
nb/use.ts 12 nb/other.ts Other call item
nb/use.ts 14 nb/store.ts Store call item
nb/use.ts 15 nb/store.ts:2 save call new-assign EXTRACTED
# for 가 끝난 뒤의 top 은 파일 맨 위의 것이다
nb/use.ts 17 nb/other.ts:2 save call new-assign EXTRACTED
nb/use.ts 22 nb/store.ts Store call item
nb/use.ts 24 nb/store.ts:2 save call new-assign EXTRACTED
"####;

const BLOCK_LUA: &str = r####"=== nl/use.lua
local M = {}
function M.go(x)
  if x then
    local f = io.open("a")
    f:close()
  end
  f:close()
end
return M
=== nl/file.lua
local File = {}
function File:close() end
return File
--- expect
# 5 줄의 f 는 io.open 이 연 파일이라 저장소의 close 로 가지 않는다. 블록 밖의 f 는 모르는 이름이라 짐작으로 남는다
nl/use.lua 7 nl/file.lua:2 close call unique-method INFERRED
"####;
