//! TS · JS 가져오기의 두 가지: 타입만 가져온 것은 선이 아니라 쓰임(use)이고, 가져오기 별칭(alias.rs)은 설정을 보고 푼다 — `@/x` 를 가장 가까운 tsconfig · jsconfig 의 paths 로 푼다. 설정이 바뀌면 고치는 길(incr)도 처음부터 푼 표와 같다.
//! 이름만 맞은 `x.f()` 를 확정하는 근거(전역 이름 · 이름 없는 require · 선언 파일)가 다른 파일에서 생기고 사라질 때도 그렇다.

mod common;

use code_lanes_tsread::incr::{Change, Incr, IncrOpts};
use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::resolve::{FileFacts, ResolveOpts};
use code_lanes_tsread::spec::Spec;
use code_lanes_tsread::{fixture, report, resolve, spec};

const VUE: &str = r####"
=== web/tsconfig.json
{ "files": [], "references": [{ "path": "./tsconfig.app.json" }] }
=== web/tsconfig.app.json
{ // create-vue 가 만드는 꼴
  "extends": "@vue/tsconfig/tsconfig.dom.json",
  "compilerOptions": { "paths": { "@/*": ["./src/*"] } },
}
=== web/src/lib/fmt.ts
export function fmt(s: string): string {
  return s.trim();
}
=== web/src/assets/logo.svg
<svg/>
=== web/src/pages/Late.vue
<template><p/></template>
=== web/src/App.vue
<script setup lang="ts">
import { fmt } from '@/lib/fmt';
import { ref } from 'vue';
import gone from '@/lib/gone';
import far from '@acme/ui';
const shown = fmt(ref('x').value);
const page = () => import('@/pages/Late.vue');
import type { Row, Kind as K } from '@/pages/Late.vue';
import type Any from './pages/Late.vue';
import { type One } from './pages/Late.vue';
</script>
=== tool/run.js
import { fmt } from '@/lib/fmt';
fmt('x');
=== src/lib/fmt.ts
export function fmt() {}
--- expect
web/src/App.vue 2 web/src/lib/fmt.ts fmt import import-path
web/src/App.vue 6 web/src/lib/fmt.ts fmt call item EXTRACTED
web/src/App.vue 7 web/src/pages/Late.vue Late import import-path
# 타입만 — 불러오지 않으니 선이 아니다
web/src/App.vue 8 web/src/pages/Late.vue * use import-path
web/src/App.vue 9 web/src/pages/Late.vue * use import-path
# 이름 하나에만 붙은 type — 설정(verbatimModuleSyntax)에 따라 불러오기가 남는다
web/src/App.vue 10 web/src/pages/Late.vue Late import import-path
"####;

#[test]
fn an_alias_reaches_the_file_its_nearest_config_names() {
    let specs = spec::load(None).unwrap();
    let (missing, extra, notes, _) = fixture::run(&specs, VUE);
    let extra: Vec<_> = extra.into_iter().filter(|k| !k.0.ends_with(".json")).collect(); // 설정 글 자신의 references 줄
    assert!(missing.is_empty() && extra.is_empty(), "모자람 {missing:#?}\n남음 {extra:#?}\n{notes:?}");
}

fn fresh(specs: &[Spec], files: &[FileFacts]) -> String {
    report::tsv(&resolve::resolve(specs, files, &ResolveOpts { emit: None, threads: 1 }, &mut Laps::default()))
}

#[test]
fn a_changed_config_resolves_the_imports_again() {
    let specs = spec::load(None).unwrap();
    let (mut texts, ..) = fixture::parse(VUE);
    let (mut incr, _) = Incr::new(&specs, common::facts(&texts), None::<std::collections::HashSet<String>>, IncrOpts::default(), &mut Laps::default());
    let app = "web/src/App.vue\t6\t";
    assert!(incr.table().contains(app), "{}", incr.table());
    let map = |to: &str| Some(format!("{{ \"compilerOptions\": {{ \"paths\": {{ \"@/*\": [\"{to}/*\"] }} }} }}"));
    // (파일, 새 글 — None 은 지움, App.vue 의 fmt() 가 닿을 파일)
    let steps: [(&str, Option<String>, Option<&str>); 7] = [
        ("web/tsconfig.app.json", map("../src"), Some("src/lib/fmt.ts")),
        ("web/tsconfig.app.json", Some("{}".into()), None),
        ("web/tsconfig.app.json", map("./src"), Some("web/src/lib/fmt.ts")),
        ("web/src/tsconfig.json", Some("{}".into()), None), // 더 가까운 설정이 생겼고 별칭이 없다
        ("web/src/tsconfig.json", None, Some("web/src/lib/fmt.ts")),
        ("web/src/lib/fmt.ts", None, None),
        ("web/src/lib/fmt.js", Some("export function fmt() {}\n".into()), Some("web/src/lib/fmt.js")),
    ];
    for (i, (path, text, want)) in steps.into_iter().enumerate() {
        texts.retain(|(p, _)| p != path);
        let facts = text.map(|t| {
            texts.push((path.to_string(), t.clone()));
            common::facts(&[(path.to_string(), t)]).remove(0).facts
        });
        texts.sort();
        incr.apply(vec![Change { path: path.to_string(), facts }], None::<std::collections::HashSet<String>>, &mut Laps::default());
        let table = incr.table();
        assert_eq!(table, fresh(&specs, &common::facts(&texts)), "{i} {path}");
        assert_eq!(table.lines().find_map(|l| l.strip_prefix(app)).and_then(|l| l.split('\t').next()), want, "{i} {path}\n{table}");
    }
}

/// Rails 의 이름표(config/importmap.rb) — 이름표나 가리킨 파일이 생기고 사라지면 가져온 이름의 부름도 따라온다
#[test]
fn a_rails_import_map_is_followed_as_it_changes() {
    let specs = spec::load(None).unwrap();
    let mut texts: Vec<(String, String)> = [
        ("app/javascript/application.js", "export const qS = (s) => document.querySelector(s);\n"),
        ("app/javascript/user.js", "import { qS } from \"application\";\nqS('#a');\n"),
        ("config/importmap.rb", "pin \"application\"\npin \"user\", preload: true\n"),
    ]
    .map(|(p, t)| (p.to_string(), t.to_string()))
    .into();
    let (mut incr, _) = Incr::new(&specs, common::facts(&texts), None::<std::collections::HashSet<String>>, IncrOpts::default(), &mut Laps::default());
    let call = "app/javascript/user.js\t2\tapp/javascript/application.js\tqS\tcall\t1\tEXTRACTED";
    assert!(incr.table().contains(call), "{}", incr.table());
    let steps: [(&str, Option<&str>, bool); 5] = [
        ("config/importmap.rb", Some("pin \"user\"\n"), false),
        ("config/importmap.rb", Some("pin \"application\"\n"), true),
        ("config/importmap.rb", None, false),
        ("config/importmap.rb", Some("pin_all_from \"app/javascript\"\n"), true),
        ("app/javascript/application.js", None, false),
    ];
    for (i, (path, text, want)) in steps.into_iter().enumerate() {
        texts.retain(|(p, _)| p != path);
        let facts = text.map(|t| {
            texts.push((path.to_string(), t.to_string()));
            common::facts(&[(path.to_string(), t.to_string())]).remove(0).facts
        });
        texts.sort();
        incr.apply(vec![Change { path: path.to_string(), facts }], None::<std::collections::HashSet<String>>, &mut Laps::default());
        let table = incr.table();
        assert_eq!(table, fresh(&specs, &common::facts(&texts)), "{i} {path}");
        assert_eq!(table.contains(call), want, "{i} {path}\n{table}");
    }
}

/// 저장소 안 꾸러미(pkgjson.rs)와 바꿔 묶어 내보낸 이름 — package.json · 들머리 · 배럴이 바뀌면 그 이름을 가져온 파일의 부름도 따라온다
#[test]
fn a_package_and_its_barrel_are_followed_as_they_change() {
    let specs = spec::load(None).unwrap();
    let kit = |name: &str, main: &str| format!("{{ \"name\": \"{name}\", \"version\": \"1.0.0\", \"main\": \"{main}\" }}");
    let mut texts: Vec<(String, String)> = [
        ("package.json", "{ \"private\": true, \"workspaces\": [\"packages/*\"] }".to_string()),
        ("packages/kit/package.json", kit("@acme/kit", "./src/index.ts")),
        ("packages/kit/src/index.ts", "export { draw as paint } from './draw';\n".into()),
        ("packages/kit/src/draw.ts", "export function draw() {}\n".into()),
        ("packages/kit/src/pen.ts", "function pen() {}\nexport { pen as paint };\n".into()),
        ("packages/app/package.json", "{ \"name\": \"app\", \"dependencies\": { \"@acme/kit\": \"workspace:*\" } }".into()),
        ("packages/app/main.ts", "import { paint } from '@acme/kit';\npaint();\n".into()),
    ]
    .map(|(p, t)| (p.to_string(), t))
    .into();
    let (mut incr, _) = Incr::new(&specs, common::facts(&texts), None::<std::collections::HashSet<String>>, IncrOpts { full_pct: 100, ..IncrOpts::default() }, &mut Laps::default());
    let (draw, pen) = (Some("packages/kit/src/draw.ts"), Some("packages/kit/src/pen.ts"));
    let end = |table: &str| table.lines().find(|l| l.starts_with("packages/app/main.ts\t2\t") && l.contains("\tEXTRACTED")).and_then(|l| l.split('\t').nth(2)).map(str::to_string);
    assert_eq!(end(&incr.table()).as_deref(), draw, "{}", incr.table());
    let steps: [(&str, Option<String>, Option<&str>); 12] = [
        ("packages/kit/package.json", Some(kit("@acme/other", "./src/index.ts")), None),
        ("packages/kit/package.json", Some(kit("@acme/kit", "./src/pen.ts")), pen),
        ("packages/kit/package.json", Some(kit("@acme/kit", "./src/index.ts")), draw),
        ("packages/kit/src/index.ts", Some("export * from './pen';\n".into()), pen),
        ("packages/kit/src/index.ts", Some("export { draw } from './draw';\n".into()), None),
        ("packages/kit/src/index.ts", Some("export { default as paint } from './draw';\n".into()), None),
        ("packages/kit/src/draw.ts", Some("export default function draw() {}\n".into()), draw),
        ("packages/kit/src/draw.ts", None, None),
        ("packages/kit/src/draw.ts", Some("function draw() {}\nexport default draw;\n".into()), draw),
        ("packages/kit/package.json", None, None),
        ("packages/kit/package.json", Some(kit("@acme/kit", "./dist/index.js")), draw), // 지은 파일이 없다 — 소스 들머리로
        ("packages/kit/src/index.ts", None, None),
    ];
    for (i, (path, text, want)) in steps.into_iter().enumerate() {
        texts.retain(|(p, _)| p != path);
        let facts = text.map(|t| {
            texts.push((path.to_string(), t.clone()));
            common::facts(&[(path.to_string(), t)]).remove(0).facts
        });
        texts.sort();
        incr.apply(vec![Change { path: path.to_string(), facts }], None::<std::collections::HashSet<String>>, &mut Laps::default());
        let table = incr.table();
        assert_eq!(table, fresh(&specs, &common::facts(&texts)), "{i} {path}");
        assert_eq!(end(&table).as_deref(), want, "{i} {path}\n{table}");
    }
}

#[test]
fn evidence_in_another_file_moves_the_lines_that_lean_on_it() {
    let specs = spec::load(None).unwrap();
    let mut texts: Vec<(String, String)> = [
        ("decl/index.d.ts", "import { VNode } from '../src/index';\n"),
        ("lib/utils.js", "class utils {\n  static trim(s) { return s; }\n}\nmodule.exports = utils;\n"),
        ("page/boot.js", "window.utils = require('../lib/utils');\n"),
        ("page/view.js", "require('./x');\nutils.trim(' a');\n"),
        ("src/index.js", "export function render() {}\n"),
    ]
    .map(|(p, t)| (p.to_string(), t.to_string()))
    .into();
    let (mut incr, _) = Incr::new(&specs, common::facts(&texts), None::<std::collections::HashSet<String>>, IncrOpts { full_pct: 100, ..IncrOpts::default() }, &mut Laps::default());
    // (바꿀 파일, 새 글 — None 은 지움, view.js 2 줄의 끝, 선언 파일이 가리킬 파일)
    let (sure, guess) = ("EXTRACTED", "INFERRED");
    let steps: [(&str, Option<&str>, &str, &str); 7] = [
        ("page/view.js", Some("utils.trim(' a');\n"), sure, "src/index.js"),
        ("page/boot.js", Some("window.other = require('../lib/utils');\n"), guess, "src/index.js"),
        ("page/boot.js", Some("window.utils = require('../lib/utils');\n"), sure, "src/index.js"),
        ("page/boot.js", Some("window.utils = require('../lib/gone');\n"), guess, "src/index.js"),
        ("src/index.d.ts", Some("export interface VNode { type: string }\n"), guess, "src/index.d.ts"),
        ("page/boot.js", Some("window.utils = require('../lib/utils');\n"), sure, "src/index.d.ts"),
        ("src/index.d.ts", None, sure, "src/index.js"),
    ];
    for (i, (path, text, grade, told)) in steps.into_iter().enumerate() {
        texts.retain(|(p, _)| p != path);
        let facts = text.map(|t| {
            texts.push((path.to_string(), t.to_string()));
            common::facts(&[(path.to_string(), t.to_string())]).remove(0).facts
        });
        texts.sort();
        incr.apply(vec![Change { path: path.to_string(), facts }], None::<std::collections::HashSet<String>>, &mut Laps::default());
        let table = incr.table();
        assert_eq!(table, fresh(&specs, &common::facts(&texts)), "{i} {path}");
        let call = table.lines().find(|l| l.starts_with("page/view.js\t1\tlib/utils.js\t"));
        assert!(call.is_some_and(|l| l.split('\t').any(|c| c == grade)), "{i} {path}\n{table}");
        assert!(table.contains(&format!("decl/index.d.ts\t1\t{told}\t")), "{i} {path}\n{table}");
    }
}
