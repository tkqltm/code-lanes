//! lib 으로 읽고 풀어 낸 표가 명령(`code-lanes-tsread sites`)의 표와 바이트까지 같아야 한다 — 지도 서버가 lib 으로 붙여도 같은 선이 나온다.

use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::read::{self, ReadOpts};
use code_lanes_tsread::resolve::{self, ResolveOpts};
use code_lanes_tsread::{report, spec};
use std::collections::HashSet;
use std::process::Command;

#[test]
#[allow(clippy::needless_update)] // ResolveOpts 에 칸이 늘어도 `..Default::default()` 로 시험은 그대로
fn library_gives_the_same_bytes_as_the_command() {
    let d = std::env::temp_dir().join(format!("code-lanes-tsread-api-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let files = [
        ("pkg/a.go", "package pkg\n\nfunc Load() int { return 1 }\n"),
        ("pkg/b.go", "package pkg\n\nfunc Run() {\n\tLoad()\n}\n"),
        ("app/util.py", "def helper():\n    return 1\n"),
        ("app/run.py", "from app.util import helper\n\n\ndef run():\n    return helper()\n"),
    ];
    for (f, t) in files {
        std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
        std::fs::write(d.join(f), t).unwrap();
    }
    let list: Vec<String> = files.iter().map(|(f, _)| f.to_string()).collect();
    std::fs::write(d.join("list"), list.join("\n")).unwrap();
    let cli = |extra: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread"));
        c.env("HOME", &d).env_remove("CODE_LANES_TSREAD_QUERIES").env_remove("CODE_LANES_TSREAD_LAPS").arg("sites").arg(&d).arg("--files").arg(d.join("list")).args(extra);
        let out = c.output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };

    let specs = spec::load(None).unwrap();
    let (facts, notes) = read::read_files(&specs, &d, &list, &ReadOpts::default());
    assert!(notes.is_empty(), "{notes:?}");
    let rows = resolve::resolve(&specs, &facts, &ResolveOpts::default(), &mut Laps::default());
    let lib = report::tsv(&rows);
    assert!(lib.contains("pkg/b.go\t4\tpkg/a.go\tLoad\tcall"), "{lib}");
    assert!(lib.contains("app/run.py\t5\tapp/util.py\thelper\tcall"), "{lib}");
    assert_eq!(lib, cli(&[]));

    // emit 도 lib 과 명령이 같게 — 그 파일에서 쓴 줄만
    std::fs::write(d.join("emit"), "app/run.py\n").unwrap();
    let emit: HashSet<String> = ["app/run.py".to_string()].into();
    let only = resolve::resolve(&specs, &facts, &ResolveOpts { emit: Some(&emit), ..Default::default() }, &mut Laps::default());
    let only = report::tsv(&only);
    assert!(!only.contains("pkg/b.go") && only.contains("app/run.py"), "{only}");
    assert_eq!(only, cli(&["--emit", d.join("emit").to_str().unwrap()]));
    let _ = std::fs::remove_dir_all(&d);
}

/// `--paths` 의 `/` 로 시작하는 줄 = 지도에 원만 있는 읽지 않는 파일. 모듈 · 꾸러미 · 꺾쇠 머리 이름은 그런 파일에 닿지 않고,
/// 경로를 그대로 적은 자리만 닿는다. `/` 없는 줄(다른 읽개 몫 코드 파일)은 전과 같이 닿는다.
#[test]
#[allow(clippy::needless_update)]
fn unread_files_are_reached_only_by_a_written_path() {
    let d = std::env::temp_dir().join(format!("code-lanes-tsread-unread-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let read_files = [
        ("app/main.cpp", "#include <version>\n#include <iostream>\n#include <vector>\n#include <string>\n#include <memory>\n#include \"tables.def\"\nint main() { return 0; }\n"),
        ("pkg/a.go", "package a\n\nimport (\n\t\"errors\"\n\t\"fmt\"\n\t\"log\"\n\t\"time\"\n)\n"),
        ("bin/cli.js", "const e = require('express')\nconst f = require('fs')\nconst p = require('path')\nconst v = require('vue')\nconst d = require('./data.txt')\n"),
        ("main.zig", "const std = @import(\"std\");\n"),
        ("main.nim", "import os\n"),
        ("init.lua", "require 'config'\n"),
        ("src/c.cr", "require \"json\"\nrequire \"./json\"\nrequire \"yaml\"\n"),
        ("src/json.cr", "def j\nend\n"),
        ("CMakeLists.txt", "include(CTest)\nconfigure_file(version.h.in out.h)\n"),
        ("m.m", "#import <Foundation>\n"),
        ("docker/Dockerfile", "FROM x\nCOPY conf /etc/conf\nCOPY .npmrc ./\nCOPY bin/setup /x\n"),
        ("sh/run.sh", ". ./env\nsource settings\n"),
        // include 의 글이 곧 파일 이름이다(.config · config.status 는 읽는 소스가 아니다) — 변수로 시작한 경로 · 시스템 절대 경로는 닿지 않는다
        ("mk/Makefile", "include config.status\n-include $(TOPDIR)/rules.mk\ninclude /etc/os.mk\n"),
        // 그 밖에 적은 글이 곧 파일 경로인 가져오기 — pip -r · -c, dune (include …), HOCON include "…", git 설정 include.path (읽는 소스가 아닌 파일)
        ("req/requirements.txt", "-r base.txt\n-c ../constraints/pins.txt\nrequests\n"),
        ("ocaml/dune", "(include dune.inc)\n"),
        ("conf/app.hocon", "include \"db.conf\"\n"),
        ("g/.gitconfig", "[include]\n\tpath = work.cfg\n"),
        ("web/a.css", "body { background: url(img/x.png); }\n"),
        ("web/index.html", "<script src=\"boot\"></script>\n"),
        // Kconfig source 는 @module 이지만 글이 곧 파일 경로다
        ("Kconfig", "source \"arch/Kconfig.ia32\"\n"),
        // 꺾쇠 포함도 @path 로 잡히는 언어 — 확장자 없는 읽지 않는 파일에 닿으면 안 된다
        ("gl/a.frag", "#version 450\n#include <common>\nvoid main() {}\n"),
        ("dt/a.dts", "#include <board>\n/ { };\n"),
        ("f/a.F90", "program p\n#include <mpif>\nend program\n"),
        // 다른 읽개 몫 코드 파일(web/util.ts)로 가는 선
        ("top.mjs", "import u from './web/util'\nimport t from 'lib/thing'\n"), // 점 없이 적은 이름은 밖 꾸러미다 — 곁의 lib/thing.ts 가 아니다
    ];
    let unread = [
        "version", "app/version", "iostream", "app/iostream", "vector", "app/vector", "string", "app/string", "memory", "app/memory", "app/tables.def",
        "errors", "fmt", "log", "time", "bin/express", "bin/fs", "bin/path", "bin/vue", "bin/data.txt", "std", "os", "config", "src/json", "src/yaml",
        "CTest", "version.h.in", "Foundation", "docker/conf", "docker/.npmrc", "docker/bin/setup", "sh/env", "sh/settings", "mk/config.status", "mk/rules.mk", "etc/os.mk", "rules.mk", "req/base.txt", "constraints/pins.txt", "ocaml/dune.inc", "conf/db.conf", "g/work.cfg", "web/img/x.png", "web/boot", "arch/Kconfig.ia32", "gl/common", "dt/board", "f/mpif",
    ];
    for (f, t) in read_files {
        std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
        std::fs::write(d.join(f), t).unwrap();
    }
    let specs = spec::load(None).unwrap();
    let list: Vec<String> = read_files.iter().map(|(f, _)| f.to_string()).collect();
    let paths: Vec<String> = unread.iter().map(|f| format!("/{f}")).chain(["web/util.ts", "lib/thing.ts"].map(String::from)).collect();
    let (mut facts, notes) = read::read_files(&specs, &d, &list, &ReadOpts::default());
    assert!(notes.is_empty(), "{notes:?}");
    read::add_paths(&mut facts, &paths);
    let tsv = report::tsv(&resolve::resolve(&specs, &facts, &ResolveOpts::default(), &mut Laps::default()));
    let got: std::collections::BTreeSet<String> = tsv
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|c| c[4] == "import")
        .map(|c| format!("{}:{} > {}", c[0], c[1], c[2]))
        .collect();
    let want: std::collections::BTreeSet<String> = [
        "app/main.cpp:6 > app/tables.def",
        "bin/cli.js:5 > bin/data.txt",
        "CMakeLists.txt:2 > version.h.in",
        "Kconfig:1 > arch/Kconfig.ia32",
        "docker/Dockerfile:2 > docker/conf",
        "docker/Dockerfile:3 > docker/.npmrc",
        "docker/Dockerfile:4 > docker/bin/setup",
        "sh/run.sh:1 > sh/env",
        "sh/run.sh:2 > sh/settings",
        "mk/Makefile:1 > mk/config.status",
        "req/requirements.txt:1 > req/base.txt",
        "req/requirements.txt:2 > constraints/pins.txt",
        "ocaml/dune:1 > ocaml/dune.inc",
        "conf/app.hocon:1 > conf/db.conf",
        "g/.gitconfig:2 > g/work.cfg",
        "src/c.cr:1 > src/json.cr",
        "src/c.cr:2 > src/json.cr",
        "top.mjs:1 > web/util.ts",
        "web/a.css:1 > web/img/x.png",
        "web/index.html:1 > web/boot",
    ]
    .map(String::from)
    .into();
    assert_eq!(got, want, "{tsv}");
    let _ = std::fs::remove_dir_all(&d);
}

/// 읽지 않는 파일에는 적은 글이 그대로 풀릴 때만 닿는다 — 변수 · 명령 뒤 꼬리(`$(dirname "$0")/.env` · `${E}.env`)와
/// 시스템 절대 경로(`/etc/profile`)는 저장소의 같은 이름 파일을 뜻하지 않는다.
#[test]
#[allow(clippy::needless_update)]
fn unread_files_are_not_reached_by_a_computed_or_system_path() {
    let d = std::env::temp_dir().join(format!("code-lanes-tsread-computed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let sh = [
        ". \"$(dirname \"$0\")/.env\"",
        "source \"${SCRIPT_DIR}/common\"",
        "source \"$VIRTUAL_ENV/bin/activate\"",
        ". \"$HOME/.cargo/env\"",
        "source /etc/profile",
        ". \"$(dirname \"${BASH_SOURCE[0]}\")/functions\"",
        "source \"${ENVIRONMENT}.env\"",
        ". \"${DIR}conf\"",
        ". $X.profile",
        "source \"$DIR/../up\"",
        ". $NVM_DIR/loader",
        "source ~/../home.rc",
        // 여기부터는 적은 글 그대로 — 이어져야 한다
        "source ./env.local",
        ". env.plain",
    ]
    .join("\n");
    let read_files = [
        ("s/run.sh", sh.as_str()),
        ("f/a.fish", "source /etc/fishrc\nsource (dirname (status -f))/near.conf\n"),
        ("js/a.js", "const a = require('/usr/lib/thing')\nimport h from '/etc/hosts'\nconst s = require('/var/data/seed')\n"),
        ("c/a.c", "#include \"/usr/local/x.def\"\nint main(void) { return 0; }\n"),
        // 앞머리 바꾸기가 만든 "/" 는 저장소 뿌리라는 뜻이 정해져 있다
        ("c/CMakeLists.txt", "include(/etc/sys.txt)\ninclude(${FOO}/../data.txt)\ninclude(${CMAKE_SOURCE_DIR}/top.txt)\nconfigure_file(${PROJECT_SOURCE_DIR}/proj.h.in p.h)\n"),
        // 뿌리 CMakeLists.txt 의 SOURCE_DIR 둘은 저장소 뿌리, 아래 폴더의 PROJECT_SOURCE_DIR 는 그 project() 폴더일 수 있다
        ("CMakeLists.txt", "include(${CMAKE_SOURCE_DIR}/top.txt)\nconfigure_file(${PROJECT_SOURCE_DIR}/proj.h.in p.h)\n"),
        // .cmake 안의 CURRENT_SOURCE_DIR 는 부른 쪽 폴더라 모른다
        ("cmake/f.cmake", "configure_file(${CMAKE_CURRENT_SOURCE_DIR}/near.in n)\nconfigure_file(${CMAKE_CURRENT_LIST_DIR}/list.in l)\n"),
        // Dockerfile 의 앞 "/" 는 빌드 뿌리
        ("Dockerfile", "FROM x\nCOPY /rootconf /x\n"),
        // Kconfig source 는 @module 로 읽지 않는 파일에 닿는다 — 여기도 글이 그대로일 때만
        ("Kconfig", "source \"$(SRC)/../kc.inc\"\nsource \"sub/kc.inc\"\n"),
    ];
    let unread = [
        ".env", "s/.env", "common", "s/common", "bin/activate", ".cargo/env", "etc/profile", "functions", "s/functions", "conf", "s/conf",
        ".profile", "up", "s/up", "loader", "home.rc", "env.local", "env.plain", "etc/fishrc", "f/near.conf", "usr/lib/thing", "etc/hosts",
        "var/data/seed", "usr/local/x.def", "etc/sys.txt", "data.txt", "c/data.txt", "top.txt", "proj.h.in", "rootconf", "kc.inc", "sub/kc.inc", "cmake/near.in", "cmake/list.in",
    ];
    for (f, t) in read_files {
        std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
        std::fs::write(d.join(f), t).unwrap();
    }
    let specs = spec::load(None).unwrap();
    let list: Vec<String> = read_files.iter().map(|(f, _)| f.to_string()).collect();
    let paths: Vec<String> = unread.iter().map(|f| format!("/{f}")).collect();
    let (mut facts, notes) = read::read_files(&specs, &d, &list, &ReadOpts::default());
    assert!(notes.is_empty(), "{notes:?}");
    read::add_paths(&mut facts, &paths);
    let tsv = report::tsv(&resolve::resolve(&specs, &facts, &ResolveOpts::default(), &mut Laps::default()));
    let got: std::collections::BTreeSet<String> = tsv
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|c| c[4] == "import")
        .map(|c| format!("{}:{} > {}", c[0], c[1], c[2]))
        .collect();
    let want: std::collections::BTreeSet<String> = [
        "s/run.sh:13 > env.local",
        "s/run.sh:14 > env.plain",
        "f/a.fish:2 > f/near.conf",
        "c/CMakeLists.txt:3 > top.txt",
        "CMakeLists.txt:1 > top.txt",
        "CMakeLists.txt:2 > proj.h.in",
        "cmake/f.cmake:2 > cmake/list.in",
        "Dockerfile:2 > rootconf",
        "Kconfig:2 > sub/kc.inc",
    ]
    .map(String::from)
    .into();
    assert_eq!(got, want, "{tsv}");
    let _ = std::fs::remove_dir_all(&d);
}


/// 만든 값 대입(new-assign, 방식 이름 · 규칙은 spec.rs Conf.new_assign) — 되살릴 줄과 그리면 안 되는 줄. fixture 말뭉치(delta 시험이 고치는 것)를 키우지 않으려고 여기에 둔다.
/// 기대 줄은 원문의 뜻으로 적었다 — 없는 줄 · 더 있는 줄 모두 틀림(fixture.rs run).
fn assert_fixture(text: &str) {
    let specs = spec::load(None).unwrap();
    let (missing, extra, notes, _gaps) = code_lanes_tsread::fixture::run(&specs, text);
    assert!(missing.is_empty() && extra.is_empty() && notes.is_empty(), "모자람 {missing:?}\n남음 {extra:?}\n알림 {notes:?}");
}

#[test]
fn new_assign_python_draws_only_proven_values() {
    assert_fixture(PY_NEW_ASSIGN);
}

#[test]
fn new_assign_typescript_draws_only_proven_values() {
    assert_fixture(TS_NEW_ASSIGN);
}

/// 늦게 부르는 파일 — import() 와 함수 안 require() 는 가져오기 줄이다. 타입 자리의 import() · 없는 파일 · 맨 위의 이름 없는 require() ·
/// 매개변수로 받은 require 는 줄이 아니다. TS 읽개의 같은 시험은 engine/code-lanesd/src/readers.rs LAZY_LOADS
#[test]
fn lazy_loads_are_imports_and_type_only_ones_are_not() {
    assert_fixture(LAZY_TS);
    assert_fixture(LAZY_JS);
}

const LAZY_TS: &str = r####"=== web/pages/Home.tsx
export default function Home() { return null; }
export type Props = { id: number };
=== web/pages/Help.vue
<template><p>help</p></template>
=== web/routes.tsx
const Home = lazy(() => import('./pages/Home'));
const Named = lazy(() => import(/* webpackChunkName: "home" */ './pages/Home').then((m) => ({ default: m.default })));
const Help = { path: '/help', component: () => import(`./pages/Help.vue`) };
const Gone = lazy(() => import('./pages/Gone'));
const Any = (n: string) => import(`./pages/${n}`);
const props = typeof import('./pages/Home');
export async function open() {
  const m = await import('./pages/Home');
  return require('./pages/Home').default;
}
=== web/types.ts
export type Whole = typeof import('./pages/Home');
export type One = import('./pages/Home').Props;
export const seen = load<typeof import('./pages/Home')>('./pages/Home');
export function read(p: import('./pages/Home').Props, q: import('./pages/Home')['Props']) { return p; }
export let a: import('./pages/Home')['Props'][] = [], b: Array<import('./pages/Home')['Props']>;
export type Two = import('./pages/Home')['Props'];
export const c = b as import('./pages/Home')['Props'], d = b satisfies import('./pages/Home').Props;
export interface Row { p: import('./pages/Home').Props; q: Promise<typeof import('./pages/Home')['Props']>; }
export const last = import('./pages/Home').finally(() => 1);
export const e = import('./pages/Home') as Promise<Whole>;
export const f: Promise<Whole> = import('./pages/Home') satisfies Promise<Whole>;
=== web/Shell.vue
<script setup lang="ts">
const Help = defineAsyncComponent(() => import('./pages/Help.vue'));
let kind: typeof import('./pages/Help.vue');
</script>
=== web/Shell.svelte
<script lang="ts">
  const page = import('./pages/Home');
</script>
--- expect
web/routes.tsx 1 web/pages/Home.tsx Home import import-path EXTRACTED
web/routes.tsx 2 web/pages/Home.tsx Home import import-path EXTRACTED
web/routes.tsx 3 web/pages/Help.vue Help import import-path EXTRACTED
web/routes.tsx 8 web/pages/Home.tsx Home import import-path EXTRACTED
web/routes.tsx 9 web/pages/Home.tsx Home import import-path EXTRACTED
web/types.ts 9 web/pages/Home.tsx Home import import-path EXTRACTED
web/types.ts 10 web/pages/Home.tsx Home import import-path EXTRACTED
web/types.ts 11 web/pages/Home.tsx Home import import-path EXTRACTED
web/Shell.vue 2 web/pages/Help.vue Help import import-path EXTRACTED
web/Shell.svelte 2 web/pages/Home.tsx Home import import-path EXTRACTED
"####;

const LAZY_JS: &str = r####"=== app/log.js
exports.write = function write() {};
=== app/main.js
require('./log');
const log = require('./log');
function later() {
  require('./log').write();
}
const pick = () => require('./log');
class Box {
  open() { return require('./log'); }
}
import(`./log`).then((m) => m.write());
function gone() { return require('./gone'); }
=== app/amd.js
define(function (require, exports) {
  const inner = () => require('./log');
});
define(['x'], (require) => { require('./log'); });
--- expect
app/main.js 2 app/log.js log import import-path EXTRACTED
app/main.js 4 app/log.js log import import-path EXTRACTED
app/main.js 6 app/log.js log import import-path EXTRACTED
app/main.js 8 app/log.js log import import-path EXTRACTED
app/main.js 10 app/log.js log import import-path EXTRACTED
"####;

/// Rust: 매개변수 · `let` 에 적은 타입(`c: &Circle`)으로 `c.f()` 를 잇는다 — 그 함수 안에서 이름을 정한 자리가 모두 같은 타입일 때만.
/// 그리면 안 되는 꼴(다시 정함 · 가림 · 클로저 · 패턴 · 제네릭 · Box · 경로 타입)의 긴 목록은 여기 있다.
#[test]
fn new_assign_rust_draws_only_typed_names() {
    assert_fixture(RS_TYPED);
}

const RS_TYPED: &str = r####"=== ty/src/lib.rs
mod shapes;
mod user;
=== ty/src/shapes.rs
pub struct Circle;

impl Circle {
    pub fn area(&self) -> u32 { 1 }
    pub fn side(&self) -> u32 { 2 }
}

pub struct Other;

impl Other {
    pub fn area(&self) -> u32 { 3 }
}
=== ty/src/user.rs
use crate::shapes::{self, Circle, Other};

pub fn good(c: &Circle) {
    c.side();
}

pub fn good_mut(c: &mut Circle) {
    c.side();
}

pub fn good_let() {
    let c: Circle = make();
    c.side();
}

pub fn two_types(flag: bool, v: &Circle, w: Option<Other>) {
    if flag {
        let v: Other = take();
        v.area();
    }
    v.area();
}

pub fn shadowed(c: &Circle) {
    let c = c.clone();
    c.side();
}

pub fn closure_param(c: &Circle) {
    let f = |c| c.side();
    f(1);
}

pub fn pattern(c: &Circle, o: Option<Other>) {
    if let Some(c) = o {
        c.area();
    }
}

pub fn generic<T>(c: T) {
    c.side();
}

pub fn boxed(c: Box<Circle>) {
    c.side();
}

pub fn path_typed(c: &shapes::Circle) {
    c.side();
}

pub fn match_arm(c: &Circle, o: Option<Other>) {
    match o {
        Some(c) => c.area(),
        None => 0,
    };
}

pub fn for_loop(c: &Circle, items: Vec<Other>) {
    for c in items {
        c.area();
    }
}
--- expect
ty/src/lib.rs 1 ty/src/shapes.rs shapes import import-module
ty/src/lib.rs 2 ty/src/user.rs user import import-module
ty/src/user.rs 1 ty/src/shapes.rs shapes import import-module
# 이으면 되는 꼴: 매개변수 `&Circle` · `&mut Circle` · `let c: Circle` — 그 함수 안에서 이름을 정한 자리가 모두 같은 타입이다
ty/src/user.rs 4 ty/src/shapes.rs:5 side call new-assign INFERRED
ty/src/user.rs 8 ty/src/shapes.rs:5 side call new-assign INFERRED
ty/src/user.rs 13 ty/src/shapes.rs:5 side call new-assign INFERRED
# 그리면 안 되는 꼴(new-assign 줄 없음, 이름 하나로 짐작한 줄만): 같은 이름을 다른 타입으로 다시 정함 · let 으로 가림 · 클로저 매개변수 · if let · match 갈래 · for ·
# 타입 매개변수 · Box<Circle> · 경로로 적은 타입 `shapes::Circle`
ty/src/user.rs 19 ty/src/shapes.rs area call unique-method INFERRED
ty/src/user.rs 21 ty/src/shapes.rs:4 area call new-assign INFERRED
ty/src/user.rs 26 ty/src/shapes.rs side call unique-method INFERRED
ty/src/user.rs 30 ty/src/shapes.rs side call unique-method INFERRED
ty/src/user.rs 36 ty/src/shapes.rs area call unique-method INFERRED
ty/src/user.rs 41 ty/src/shapes.rs side call unique-method INFERRED
ty/src/user.rs 45 ty/src/shapes.rs side call unique-method INFERRED
ty/src/user.rs 49 ty/src/shapes.rs side call unique-method INFERRED
ty/src/user.rs 54 ty/src/shapes.rs area call unique-method INFERRED
ty/src/user.rs 61 ty/src/shapes.rs area call unique-method INFERRED"####;

const PY_NEW_ASSIGN: &str = r####"=== nw/shapes.py
class Circle:
    def area(self):
        return 1

class Square(Circle):
    def side(self):
        return 2

class Other:
    def area(self):
        return 3
=== nw/use.py
from nw.shapes import Circle, Square, Other
import nw.shapes as sh

def good():
    c = Circle()
    c.area()
    s = sh.Square()
    s.side()

def two_types(flag):
    v = Circle()
    if flag:
        v = Other()
    v.area()

def param(c):
    c.area()

def reassigned():
    k = Circle()
    k = k.area()
    k.area()

def annotated():
    a: Other = Circle()
    a.area()

def inherited():
    q = Square()
    q.area()

def poisoned():
    z = Circle()
    def inner():
        nonlocal z
        z = Other()
    inner()
    z.area()

def closure():
    w = Circle()
    def inner2():
        w.area()
    inner2()

def lambda_param():
    f = Circle()
    g = lambda f: f.area()
    return g
--- expect
# 만든 값 대입 — 같은 함수 안에서 이름을 정한 자리가 모두 한 클래스를 만든 것일 때만 그 클래스의 메서드로 잇는다(방식 new-assign)
nw/use.py 1 nw/shapes.py shapes import import-module
nw/use.py 2 nw/shapes.py shapes import import-module
nw/use.py 5 nw/shapes.py Circle call item
nw/use.py 6 nw/shapes.py:2 area call new-assign EXTRACTED
nw/use.py 7 nw/shapes.py Square call alias
nw/use.py 8 nw/shapes.py:6 side call new-assign EXTRACTED
# 같은 함수에서 이름이 두 클래스의 값이 되면(v) · 매개변수(c) · 만든 값을 다시 대입(k) · 적어 둔 타입(a) · 물려받은 메서드(q) ·
# 안쪽 함수가 nonlocal 로 다시 대입(z) · 람다 매개변수가 같은 이름(f)이면 new-assign 으로 잇지 않는다 — 예전 길(받는 쪽 변수는 이름이 하나뿐인 메서드로, 짐작)만 남는다
nw/use.py 11 nw/shapes.py Circle call item
nw/use.py 13 nw/shapes.py Other call item
nw/use.py 14 nw/shapes.py area call unique-method
nw/use.py 17 nw/shapes.py area call unique-method
nw/use.py 20 nw/shapes.py Circle call item
nw/use.py 21 nw/shapes.py area call unique-method
nw/use.py 22 nw/shapes.py area call unique-method
nw/use.py 25 nw/shapes.py Circle call item
nw/use.py 26 nw/shapes.py area call unique-method
nw/use.py 29 nw/shapes.py Square call item
nw/use.py 30 nw/shapes.py area call unique-method
nw/use.py 33 nw/shapes.py Circle call item
nw/use.py 36 nw/shapes.py Other call item
nw/use.py 38 nw/shapes.py area call unique-method
# 안쪽 함수(inner2)가 바깥 함수(closure)의 만든 값을 쓴다
nw/use.py 41 nw/shapes.py Circle call item
nw/use.py 43 nw/shapes.py:2 area call new-assign EXTRACTED
nw/use.py 47 nw/shapes.py Circle call item
nw/use.py 48 nw/shapes.py area call unique-method
"####;

const TS_NEW_ASSIGN: &str = r####"=== nw/shapes.ts
export class Circle {
  area() { return 1 }
}
export class Square extends Circle {
  side() { return 2 }
}
export class Other {
  area() { return 3 }
}
export default class Main {
  run() { return 4 }
}
=== nw/legacy.js
import { Circle } from './shapes'
export function good() { var c = new Circle(); c.area() }
=== nw/legacy2.js
import { Circle } from './shapes'
export function bad() { var c = new Circle(); c = other(); c.area() }
=== nw/use.ts
import { Circle, Square, Other } from './shapes'
import Main from './shapes'
import * as sh from './shapes'

export function good() {
  const c = new Circle()
  c.area()
  let s = new sh.Square()
  s.side()
}
export function twoTypes(flag: boolean) {
  const v = new Circle()
  const w = flag ? v : new Other()
  w.area()
}
export function param(c: Circle) { c.area() }
export function annotated() { const a: Other = new Circle(); a.area() }
export function inherited() { const q = new Square(); q.area() }
export function closure() { const w = new Circle(); [1].forEach(() => { w.area() }) }
export function shadowedByArrow() { const z = new Circle(); return [1].map((z) => z.area()) }
export function defaultImport() { const m = new Main(); m.run() }
export function reassigned() { let k = new Circle(); k = new Other(); k.area() }
--- expect
nw/legacy.js 1 nw/shapes.ts shapes import import-path
nw/legacy.js 2 nw/shapes.ts Circle call item
nw/legacy.js 2 nw/shapes.ts:2 area call new-assign EXTRACTED
nw/legacy2.js 1 nw/shapes.ts shapes import import-path
nw/legacy2.js 2 nw/shapes.ts Circle call item
nw/legacy2.js 2 nw/shapes.ts area call unique-method
# 만든 값 대입(const x = new Foo()) — 같은 함수 안에서 이름을 정한 자리가 모두 한 클래스를 만든 것일 때만 그 클래스의 메서드로 잇는다(방식 new-assign)
nw/use.ts 1 nw/shapes.ts shapes import import-path
nw/use.ts 2 nw/shapes.ts shapes import import-path
nw/use.ts 3 nw/shapes.ts shapes import import-path
nw/use.ts 6 nw/shapes.ts Circle call item
nw/use.ts 7 nw/shapes.ts:2 area call new-assign EXTRACTED
nw/use.ts 8 nw/shapes.ts Square call alias
nw/use.ts 9 nw/shapes.ts:5 side call new-assign EXTRACTED
# 값이 다른 식(w)에서 오면 · 매개변수(c) · 적어 둔 타입(a) · 물려받은 메서드(q) · 같은 이름 화살표 함수 매개변수(z) · 기본 가져오기(Main) ·
# 선언 없는 대입으로 다시 정한 이름(k)이면 new-assign 으로 잇지 않는다 — 예전 길(이름이 하나뿐인 메서드, 짐작)만 남는다
nw/use.ts 12 nw/shapes.ts Circle call item
nw/use.ts 13 nw/shapes.ts Other call item
nw/use.ts 14 nw/shapes.ts area call unique-method
nw/use.ts 16 nw/shapes.ts area call unique-method
nw/use.ts 17 nw/shapes.ts Circle call item
nw/use.ts 17 nw/shapes.ts area call unique-method
nw/use.ts 18 nw/shapes.ts Square call item
nw/use.ts 18 nw/shapes.ts area call unique-method
# 화살표 함수 콜백은 부름이 든 함수(closure)가 정한 이름을 그대로 쓴다
nw/use.ts 19 nw/shapes.ts Circle call item
nw/use.ts 19 nw/shapes.ts:2 area call new-assign EXTRACTED
nw/use.ts 20 nw/shapes.ts Circle call item
nw/use.ts 20 nw/shapes.ts area call unique-method
nw/use.ts 21 nw/shapes.ts Main call item
nw/use.ts 21 nw/shapes.ts run call unique-method
nw/use.ts 22 nw/shapes.ts Circle call item
nw/use.ts 22 nw/shapes.ts Other call item
nw/use.ts 22 nw/shapes.ts area call unique-method
"####;

/// Ruby 클래스 · 모듈 몸의 부름(body-single, Conf.single_scope)과 `def self.new`(singleton-new). 둘러싼 이름공간에서 부모를 풀고, 클래스 메서드(`def self.m` · `class << self`)와
/// 인스턴스 메서드를 가르고, 블록 속 · 저장소 밖 부모 · extend 한 저장소 모듈이 끼면 확정하지 않는 것을 고정한다. fixture 말뭉치를 키우지 않으려고 여기에 둔다.
#[test]
fn ruby_body_single_draws_only_class_level_calls() {
    assert_fixture(RB_BODY_SINGLE);
}

const RB_BODY_SINGLE: &str = r####"=== lib/app/base.rb
module App
  class Base
    def self.helpers(*mods)
      mods
    end
    def self.default_options(h)
      h
    end
    def default_options
      {}
    end
    def inst_only
      1
    end
    class << self
      def macro(x)
        x
      end
    end
  end
  def self.register(*e)
    e
  end
  def self.new(base = nil)
    base
  end
end
=== lib/app/common.rb
module Common
  extend Loader
  default_options :x
end
=== lib/app/ext.rb
module App
  module Ext
    def ext_inst
      1
    end
  end
  register Ext
  ext_inst
end
=== lib/app/ext_parent.rb
class Wild < Unknown::Thing
  default_options 1
  macro :w
end
class Mixed < App::Base
  extend Loader
  default_options 1
end
=== lib/app/mod.rb
module Loader
  def default_options(x)
    x
  end
end
=== lib/app/other.rb
module Other
  class Sub3 < Base
    default_options a: 2
  end
  class Sub4 < App::Base
    default_options a: 3
  end
end
=== lib/app/other_base.rb
module Other
  class Base
    def self.default_options(h)
      h
    end
  end
end
=== lib/app/sub.rb
module App
  class Sub < Base
    default_options a: 1
    macro :x
    inst_only 1
    helpers do
      macro :y
    end
    def run
      default_options
    end
  end
  class Sub2 < Sub
    macro :z
  end
end
=== lib/app/use.rb
app = App.new
--- expect
# 모듈 몸의 `register Ext` 는 그 모듈 자신의 `def self.register`(base.rb 21)다
lib/app/ext.rb 7 lib/app/base.rb:21 register call body-single EXTRACTED
# 부모(Unknown::Thing)가 저장소 밖이면 몸의 부름은 예전 길 그대로(후보 여럿이라 ambiguous · 짐작)
lib/app/ext_parent.rb 2 lib/app/base.rb default_options call ambiguous
lib/app/ext_parent.rb 2 lib/app/mod.rb default_options call ambiguous
lib/app/ext_parent.rb 2 lib/app/other_base.rb default_options call ambiguous
lib/app/ext_parent.rb 3 lib/app/base.rb macro call inherited
# extend 한 저장소 모듈(Loader)의 인스턴스 메서드는 그 클래스(모듈) 자신의 클래스 메서드다 — 자기 것 바로 뒤, 부모 클래스(App::Base) 것 앞이다
lib/app/ext_parent.rb 7 lib/app/mod.rb:2 default_options call body-single EXTRACTED
lib/app/common.rb 3 lib/app/mod.rb:2 default_options call body-single EXTRACTED
# 같은 끝 이름 Base 가 둘이어도 둘러싼 이름공간부터 풀어 Other::Base(other_base.rb)로, 한정해 적은 App::Base 는 base.rb 로
lib/app/other.rb 3 lib/app/other_base.rb:3 default_options call body-single EXTRACTED
lib/app/other.rb 6 lib/app/base.rb:6 default_options call body-single EXTRACTED
# 클래스 몸의 부름은 부모 클래스의 클래스 메서드(`def self.default_options` 6)다 — 같은 이름 인스턴스 메서드(9)가 아니다. `class << self` 안 def(16) · 블록을 받는 문장(6) · 두 대 위 부모(14)도
lib/app/sub.rb 3 lib/app/base.rb:6 default_options call body-single EXTRACTED
lib/app/sub.rb 4 lib/app/base.rb:16 macro call body-single EXTRACTED
# 인스턴스 메서드(inst_only)를 클래스 몸에서 부르는 것(5) · 블록 속 부름(7, self 가 바뀔 수 있다)은 body-single 이 아니다 — 예전 길(짐작)만 남는다
lib/app/sub.rb 5 lib/app/base.rb inst_only call inherited
lib/app/sub.rb 6 lib/app/base.rb:3 helpers call body-single EXTRACTED
lib/app/sub.rb 7 lib/app/base.rb macro call inherited
lib/app/sub.rb 14 lib/app/base.rb:16 macro call body-single EXTRACTED
# Foo.new 의 Foo 가 `def self.new` 를 두었으면 그것이 불린다(짐작)
lib/app/use.rb 1 lib/app/base.rb:24 App call singleton-new
"####;

#[test]
fn java_new_scoped_draws_only_unshadowed_classes() {
    assert_fixture(JAVA_NEW_SCOPED);
}

// 만들기(new Foo())가 같은 꾸러미 · a.b.* 로 연 꾸러미에서 클래스 하나로 풀리면 확정(방식 new-same-package · new-imported-scope).
// 그래도 저장소 어딘가에 같은 이름의 안쪽 타입(다른 클래스 안에 든 클래스)이 있으면 물려받은 안쪽 타입이 가릴 수 있어 예전 이름 그대로(짐작).
const JAVA_NEW_SCOPED: &str = r####"=== nw/a/Widget.java
package nw.a;

public class Widget {}
=== nw/a/Gadget.java
package nw.a;

public class Gadget {}
=== nw/a/Holder.java
package nw.a;

public class Holder {
    public static class Gadget {}
}
=== nw/a/Use.java
package nw.a;

public class Use {
    Widget w = new Widget();
    Object g = new Gadget();
}
=== nw/b/Open.java
package nw.b;

import nw.a.*;

public class Open {
    Object w = new Widget();
}
=== nw/c/Widget.java
package nw.c;

public class Widget {}
=== nw/c/Own.java
package nw.c;

import nw.a.Widget;

public class Own {
    Object w = new Widget();
}
=== nw/d/Dup.java
package nw.d;

public class Dup {}
=== src/test/nw/d/Dup.java
package nw.d;

public class Dup {}
=== nw/d/User.java
package nw.d;

public class User {
    Object d = new Dup();
}
--- expect
# 같은 꾸러미 · a.b.* 로 연 꾸러미의 클래스 하나를 만들면 확정
nw/a/Use.java 4 nw/a/Widget.java Widget call new-same-package EXTRACTED
nw/b/Open.java 6 nw/a/Widget.java Widget call new-imported-scope EXTRACTED
# 같은 이름의 안쪽 타입(Holder.Gadget)이 저장소에 있으면 짐작으로 남는다 · 가져온 한 이름이 이기고(item) · 같은 꾸러미에 같은 이름이 둘이면 ambiguous
nw/a/Use.java 5 nw/a/Gadget.java Gadget call same-package
nw/c/Own.java 3 nw/a/Widget.java Widget import import-module
nw/c/Own.java 6 nw/a/Widget.java Widget call item
nw/d/User.java 4 nw/d/Dup.java Dup call ambiguous
nw/d/User.java 4 src/test/nw/d/Dup.java Dup call ambiguous
"####;

/// new-assign 줄만 뽑아 "쓴 파일:줄 > 정의 파일:정의 줄 등급" 으로 적는다(차례대로). 다른 방식의 줄은 보지 않는다 —
/// PHP 의 typed-var 처럼 예전 길이 낸 줄까지 기대에 베끼지 않으려고
fn new_assign_rows(text: &str) -> Vec<String> {
    rows_by(text, "new-assign")
}

fn rows_by(text: &str, strategy: &str) -> Vec<String> {
    let specs = spec::load(None).unwrap();
    let (rows, notes) = code_lanes_tsread::fixture::rows_of(&specs, text);
    assert!(notes.is_empty(), "{notes:?}");
    let mut v: Vec<String> = rows.iter().filter(|r| r.strategy == strategy).map(|r| format!("{}:{} > {}:{} {}", r.from, r.line, r.to, r.defline.unwrap_or(0), r.grade)).collect();
    v.sort();
    v
}

#[test]
fn new_assign_php_draws_only_proven_values() {
    assert_eq!(new_assign_rows(PHP_NEW_ASSIGN), ["src/Use.php:24 > src/Shapes.php:5 EXTRACTED", "src/Use.php:25 > src/Shapes.php:5 EXTRACTED", "src/Use.php:5 > src/Shapes.php:5 EXTRACTED"]);
}

#[test]
fn new_assign_swift_draws_only_proven_values() {
    assert_eq!(new_assign_rows(SWIFT_NEW_ASSIGN), ["Sources/App/Use.swift:1 > Sources/App/Shapes.swift:3 EXTRACTED", "Sources/App/Use.swift:15 > Sources/App/Shapes.swift:3 EXTRACTED", "Sources/App/Use.swift:6 > Sources/App/Shapes.swift:3 EXTRACTED", "Sources/App/Use.swift:8 > Sources/App/Shapes.swift:12 EXTRACTED", "Sources/App/Use.swift:9 > Sources/App/Solo.swift:2 EXTRACTED"]);
}

#[test]
fn new_assign_dart_draws_only_proven_values() {
    // Dart 는 받는 쪽 타입을 증명해(prove) 짐작이던 new-assign 줄이 모두 typed-recv 로 확정된다. 12 줄은 `var v = Circle()` 이라 v 의 타입이 Circle 로 굳고(다른 타입을 다시 넣지 못한다),
    // 14 · 15 줄은 적어 둔 타입, 16 줄은 부모에게 물려받은 ring 이다. 람다가 가린 이름(18) · 이름 붙은 만들기(19) · 가져오지 않은 클래스(use2)는 여전히 확정하지 않는다
    assert!(new_assign_rows(DART_NEW_ASSIGN).is_empty());
    assert_eq!(
        rows_by(DART_NEW_ASSIGN, "typed-recv"),
        ["12 > lib/shapes.dart:3", "14 > lib/shapes.dart:3", "15 > lib/shapes.dart:9", "16 > lib/shapes.dart:3", "17 > lib/shapes.dart:3", "5 > lib/shapes.dart:3", "7 > lib/shapes.dart:9"].map(|r| format!("lib/use.dart:{r} EXTRACTED"))
    );
}

#[test]
fn new_assign_objc_draws_only_proven_values() {
    assert_eq!(new_assign_rows(OBJC_NEW_ASSIGN), ["Use/Use.m:6 > Shapes/Circle.m:3 INFERRED", "Use/Use.m:8 > Shapes/Other.m:3 INFERRED"]);
}

/// PHP: `$x = new Foo` 로 변수가 한 클래스의 값이 된다. 함수 몸은 바깥 변수를 보지 못하고(closed_scope), `A::m()` 의 A 는 변수가 아니다(var_sigil).
/// 아래 줄 가운데 5(함수 안) · 24(파일 맨 위) · 25(화살표 함수가 바깥 변수를 그대로 씀) 줄만 잇는다 — 같은 이름이 두 클래스 · 다시 대입 · foreach · global · use(&) · list · 매개변수 · 한정 이름 · 물려받은 메서드 · 함수 밖 변수는 잇지 않는다
const PHP_NEW_ASSIGN: &str = r####"=== src/Shapes.php
<?php
namespace App;
class Circle {
    public function area() { return 1; }
    public function ring() { return 5; }
}
class Square extends Circle {
    public function side() { return 2; }
}
class Other {
    public function area() { return 3; }
}
=== src/Use.php
<?php
namespace App;
function good() {
    $c = new Circle();
    $c->ring();
}
function twoTypes($f) {
    $v = new Circle();
    if ($f) { $v = new Other(); }
    $v->ring();
}
function param(Circle $c) { $c->ring(); }
function reassigned() { $k = new Circle(); $k = foo(); $k->ring(); }
function inherited() { $q = new Square(); $q->ring(); }
function viaForeach($zs) { $z = new Circle(); foreach ($zs as $z) { } $z->ring(); }
function globalVar() { global $g; $g = new Circle(); $g->ring(); }
function useClause() { $u = new Circle(); $f = function () use (&$u) { $u = new Other(); }; $f(); $u->ring(); }
function listAssign() { $a = new Circle(); [$a, $b] = pair(); $a->ring(); }
function staticCall() { $circle = new Other(); Circle::ring(); }
function arrow() { $w = new Circle(); return array_map(fn($w) => $w->ring(), []); }
function qualified() { $n = new \Lib\Circle(); $n->ring(); }
function noSee() { $top->ring(); }
$top = new Circle();
$top->ring();
function capture() { $c = new Circle(); $f = fn() => $c->ring(); }
"####;

/// Swift: `let x = Foo()` — 한 타깃이 한 모듈이라 저장소에서 그 이름의 정의가 하나뿐이면 가져오지 않아도 쓴다. 안쪽 타입과 이름이 같은 클래스 · 매개변수 ·
/// 적어 둔 타입 · 물려받은 메서드 · 같은 이름 클로저 매개변수 · if let · for in · guard let · 튜플 풀기는 잇지 않는다
const SWIFT_NEW_ASSIGN: &str = r####"=== Sources/App/Shapes.swift
class Circle {
    func area() -> Int { return 1 }
    func ring() -> Int { return 5 }
}
class Square: Circle {
    func side() -> Int { return 2 }
}
class Other {
    func area() -> Int { return 3 }
}
extension Other {
    func extra() {}
}
class Outer {
    class Inner { func deep() {} }
}
class Inner { func deep() {} }
=== Sources/App/Solo.swift
class Solo {
    func ping() {}
}
=== Sources/App/Use.swift
func good() { let c = Circle(); c.ring() }
func twoTypes(flag: Bool) { var v = Circle(); if flag { v = Other() }; v.ring() }
func param(c: Circle) { c.ring() }
func typed() { let a: Other = Circle(); a.ring() }
func inherited() { let q = Square(); q.ring() }
func closure() { let w = Circle(); [1].forEach { _ in w.ring() } }
func shadow() { let z = Circle(); [1].map { z in z.ring() } }
func ext() { let e = Other(); e.extra() }
func solo() { let s = Solo(); s.ping() }
func nestedType() { let n = Inner(); n.deep() }
func tuple() { let (p, q) = (Circle(), Circle()); p.ring() }
func forIn(zs: [Int]) { let r = Circle(); for r in zs { r.ring() } }
func optional(o: Circle?) { let k = Circle(); if let k = o { k.ring() } }
func guarded(n: Circle?) { let g = Circle(); guard let g = n else { return }; g.ring() }
func nested() { let n = Circle(); func inner() { n.ring() }; inner() }
"####;

/// Dart: `final x = Foo()` · `var x = new Foo()` — 가져온 파일의 클래스일 때만(같은 폴더라는 까닭으로는 보이지 않는다)
const DART_NEW_ASSIGN: &str = r####"=== lib/shapes.dart
class Circle {
  double area() => 1;
  double ring() => 5;
}
class Square extends Circle {
  double side() => 2;
}
class Other {
  double area() => 3;
}
=== lib/lonely.dart
class Circle {
  double ring() => 9;
}
=== lib/use.dart
import 'shapes.dart';

void good() {
  final c = Circle();
  c.ring();
  var n = new Other();
  n.area();
}
void twoTypes(bool flag) {
  var v = Circle();
  if (flag) { v = Other(); }
  v.ring();
}
void param(Circle c) { c.ring(); }
void typed() { Other a = Circle(); a.area(); }
void inherited() { final q = Square(); q.ring(); }
void closure() { final w = Circle(); [1].forEach((_) { w.ring(); }); }
void shadow() { final z = Circle(); [1].map((z) => z.ring()); }
void named() { final m = Circle.named(); m.ring(); }
=== lib/use2.dart
void nothingImported() { final c = Circle(); c.ring(); }
"####;

/// ObjC: `Foo *x = [[Foo alloc] init];` · `[Foo new]` — 초기값 있는 선언만(다시 대입 · ivar · 선언만 한 변수는 타입을 모른다)
const OBJC_NEW_ASSIGN: &str = r####"=== Shapes/Circle.h
#import <Foundation/Foundation.h>
@interface Circle : NSObject
- (int)ring;
@end
=== Shapes/Circle.m
#import "Circle.h"
@implementation Circle
- (int)ring { return 1; }
@end
=== Shapes/Other.h
#import <Foundation/Foundation.h>
@interface Other : NSObject
- (int)area;
@end
=== Shapes/Other.m
#import "Other.h"
@implementation Other
- (int)area { return 3; }
@end
=== Use/Use.m
#import "Circle.h"
#import "Other.h"
@implementation Use
- (void)good {
    Circle *c = [[Circle alloc] init];
    [c ring];
    Other *n = [Other new];
    [n area];
}
- (void)twoTypes:(BOOL)flag {
    id v = [[Circle alloc] init];
    if (flag) { v = [[Other alloc] init]; }
    [v ring];
}
- (void)param:(Circle *)c { [c ring]; }
- (void)ivarStyle { _x = [[Circle alloc] init]; [_x ring]; }
- (void)declared { Circle *d; d = [[Circle alloc] init]; [d ring]; }
- (void)loop:(NSArray *)zs { Circle *z = [[Circle alloc] init]; for (Other *z in zs) { [z ring]; } }
@end
"####;

/// 필드 타입(field-type, 규칙은 spec.rs Conf.field_types) — `self.x.f()` · `this.x.f()` 의 x 가 그 클래스 안에서 한 타입으로만 적힌 필드일 때 이을 줄과 잇지 않을 줄.
#[test]
fn field_type_python_draws_only_single_typed_fields() {
    assert_fixture(PY_FIELD_TYPE);
}

#[test]
fn field_type_typescript_draws_only_single_typed_fields() {
    assert_fixture(TS_FIELD_TYPE);
}

const PY_FIELD_TYPE: &str = r####"=== fp/shapes.py
class Client:
    def get_c(self):
        return 1

class Other:
    def get_o(self):
        return 2
=== fp/use.py
from fp.shapes import Client, Other
import fp.shapes as sh

class Good:
    def __init__(self):
        self.a = Client()
        self.b = sh.Client()
    def run(self):
        self.a.get_c()
        self.b.get_c()

class Param:
    def __init__(self, c: Client):
        self.c = c
    def run(self):
        self.c.get_c()

class Annot:
    d: Client
    def run(self):
        self.d.get_c()

class TwoTypes:
    def __init__(self, flag):
        self.e = Client()
        if flag:
            self.e = Other()
    def run(self):
        self.e.get_c()

class NoneToo:
    def __init__(self):
        self.f = None
        self.f = Client()
    def run(self):
        self.f.get_c()

class Prop:
    def __init__(self):
        self.h = Client()
    @property
    def h(self):
        return Other()
    def run(self):
        self.h.get_c()

class Unpack:
    def __init__(self):
        self.i = Client()
        self.i, self.j = Other(), 1
    def run(self):
        self.i.get_c()

class Elsewhere:
    def run(self):
        self.a.get_c()
        a = Other()
        a.get_o()
--- expect
# 필드 타입 — 클래스 안에서 그 필드에 쓰는 자리가 모두 같은 한 클래스를 적었을 때만 그 클래스의 메서드로 잇는다(방식 field-type, 짐작)
# Good(a · b: 만든 값, 한정 이름) · Param(c: 매개변수를 그대로 담음) · Annot(d: 클래스 본문 타입)
# TwoTypes(e: 다른 클래스를 다시 대입) · Prop(h: 같은 이름 속성) · Unpack(i: 풀어 담기) · Elsewhere(다른 클래스의 필드)는 잇지 않는다 — 예전 길(이름 하나뿐인 메서드)만 남는다
# NoneToo(f: None 도 씀)는 None 이 중립이라 Client 로 잇되 따로 센다(field-type-none, 짐작) — tests/p10_truth_promote.rs 가 None 만 쓴 필드 · 다른 자리가 낀 필드를 따로 고정한다
fp/use.py 1 fp/shapes.py shapes import import-module
fp/use.py 2 fp/shapes.py shapes import import-module
fp/use.py 6 fp/shapes.py Client call item
fp/use.py 7 fp/shapes.py Client call alias
fp/use.py 9 fp/shapes.py:2 get_c call field-type
fp/use.py 10 fp/shapes.py:2 get_c call field-type
fp/use.py 16 fp/shapes.py:2 get_c call field-type
fp/use.py 21 fp/shapes.py:2 get_c call field-type
fp/use.py 25 fp/shapes.py Client call item
fp/use.py 27 fp/shapes.py Other call item
fp/use.py 29 fp/shapes.py get_c call unique-method
fp/use.py 34 fp/shapes.py Client call item
fp/use.py 36 fp/shapes.py:2 get_c call field-type-none
fp/use.py 40 fp/shapes.py Client call item
fp/use.py 43 fp/shapes.py Other call item
fp/use.py 45 fp/shapes.py get_c call unique-method
fp/use.py 49 fp/shapes.py Client call item
fp/use.py 50 fp/shapes.py Other call item
fp/use.py 52 fp/shapes.py get_c call unique-method
fp/use.py 56 fp/shapes.py get_c call unique-method
fp/use.py 57 fp/shapes.py Other call item
fp/use.py 58 fp/shapes.py:6 get_o call new-assign EXTRACTED
"####;

const TS_FIELD_TYPE: &str = r####"=== fp/ts_shapes.ts
export class Svc {
  run() { return 1 }
}
export class Dep {
  stop() { return 2 }
}
=== fp/use.ts
import { Svc, Dep } from './ts_shapes'

export class Ctor {
  constructor(private svc: Svc, readonly dep: Dep) {}
  go() { this.svc.run(); this.dep.stop() }
}
export class Decl {
  private svc: Svc
  private made = new Dep()
  constructor() { this.svc = new Svc() }
  go() { this.svc.run(); this.made.stop() }
}
export class Mixed {
  private svc: Svc
  constructor(svc: Svc) { this.svc = svc }
  go() { this.svc.run() }
}
export class Reassigned {
  private svc: Svc | null = null
  private dep: Dep
  constructor() { this.dep = new Dep(); this.dep = new Svc() as any }
  go() { this.svc!.run(); this.dep.stop() }
}
export class Untyped {
  constructor(svc) { this.svc = svc }
  go() { this.svc.run() }
}
--- expect
# 필드 타입 — 생성자 매개변수 속성(Ctor) · 선언한 타입 + 만든 값(Decl) · 선언한 타입 + 같은 타입 매개변수를 담음(Mixed)만 field-type 으로 잇는다
# 선언한 타입과 다른 부름을 다시 대입(Reassigned: dep) · 유니온(svc) · 타입 없는 매개변수를 담음(Untyped)은 잇지 않는다
fp/use.ts 1 fp/ts_shapes.ts ts_shapes import import-path
fp/use.ts 5 fp/ts_shapes.ts:2 run call field-type
fp/use.ts 5 fp/ts_shapes.ts:5 stop call field-type
fp/use.ts 9 fp/ts_shapes.ts Dep call item
fp/use.ts 10 fp/ts_shapes.ts Svc call item
fp/use.ts 11 fp/ts_shapes.ts:2 run call field-type
fp/use.ts 11 fp/ts_shapes.ts:5 stop call field-type
fp/use.ts 16 fp/ts_shapes.ts:2 run call field-type
fp/use.ts 21 fp/ts_shapes.ts Dep call item
fp/use.ts 21 fp/ts_shapes.ts Svc call item
fp/use.ts 22 fp/ts_shapes.ts run call unique-method
fp/use.ts 22 fp/ts_shapes.ts stop call unique-method
fp/use.ts 26 fp/ts_shapes.ts run call unique-method
"####;

/// 필드 이름이 가져온 모듈 이름과 같으면(`self.socket.accept()` 의 `socket` 이 `import socket`) 예전 길(모듈의 f, 확정 qualified)이 먼저다 —
/// 필드 타입(짐작)이 같은 정의를 가리키더라도 확정 줄의 등급을 내리지 않는다
#[test]
fn field_type_never_lowers_a_line_the_module_path_already_drew() {
    assert_fixture(PY_FIELD_VS_MODULE);
}

const PY_FIELD_VS_MODULE: &str = r####"=== fc/socket.py
class socket:
    def accept(self):
        return 1
=== fc/srv.py
import fc.socket as socket

class Srv:
    def __init__(self):
        self.socket = socket.socket()
    def go(self):
        self.socket.accept()
--- expect
fc/srv.py 1 fc/socket.py socket import import-module
fc/srv.py 5 fc/socket.py socket call alias
fc/srv.py 7 fc/socket.py accept call qualified
"####;
