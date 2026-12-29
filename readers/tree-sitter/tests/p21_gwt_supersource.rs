//! GWT super-source: `*.gwt.xml` 의 `<super-source path>` 아래 파일은 같은 이름 클래스를 GWT 컴파일러에게만 바꿔 보이는 것이다.
//! 그 모듈을 함께 컴파일하는 GWT 모듈의 소스에서만 보이고, 다른 코드(서버 · 도구)에게는 없는 파일이어야 한다.
//! 기대 줄은 컴파일러의 뜻으로 적었다: 서버 코드의 `org.example.log.Log` 는 저장소 밖 라이브러리다.

mod common;

use code_lanes_tsread::incr::{Change, Incr, IncrOpts};
use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::resolve::{self, FileFacts, ResolveOpts};
use code_lanes_tsread::spec;
use std::collections::BTreeSet;

/// 공통 뼈대: shim(스텁을 두는 모듈) · widgets(shim 을 잇지 않지만 app 이 함께 컴파일) · app(맨 위) · svc(서버) · core(진짜 클래스)
const SHIM_XML: &str = r#"<?xml version="1.0"?>
<module>
  <!-- <super-source path="nothing"/> 주석 안은 보지 않는다 -->
  <source path="client"/>
  <super-source path="emul" />
</module>
"#;

fn repo(shim_xml: &str) -> Vec<(String, String)> {
    let mut v: Vec<(&str, String)> = vec![
        // 외부 라이브러리를 흉내 낸 스텁(저장소에 진짜가 없다)
        ("shim/src/main/java/org/acme/shim/emul/org/example/log/Log.java", "package org.example.log;\npublic class Log {\n    public static Log get() { return new Log(); }\n    public void say(String m) {}\n}\n".into()),
        // 스텁끼리: 같은 super-source 안에서는 서로 보인다
        ("shim/src/main/java/org/acme/shim/emul/org/example/log/Logs.java", "package org.example.log;\npublic class Logs {\n    public static void both() { Log.get(); }\n}\n".into()),
        // 저장소의 진짜 클래스를 바꿔 끼우는 스텁
        ("shim/src/main/java/org/acme/shim/emul/org/acme/util/Text.java", "package org.acme.util;\npublic class Text {\n    public static String pad(String s) { return s; }\n}\n".into()),
        ("shim/src/main/java/org/acme/shim/client/Panel.java", "package org.acme.shim.client;\nimport org.example.log.Log;\npublic class Panel {\n    private Log log;\n    void show() {\n        log.say(\"x\");\n    }\n}\n".into()),
        ("widgets/src/main/java/org/acme/Widgets.gwt.xml", "<module>\n  <source path=\"ui\">\n    <exclude name=\"server/**\"/>\n  </source>\n</module>\n".into()),
        ("widgets/src/main/java/org/acme/ui/Button.java", "package org.acme.ui;\nimport org.example.log.Log;\nimport org.acme.util.Text;\npublic class Button {\n    private Log log;\n    void click() {\n        log.say(Text.pad(\"x\"));\n    }\n}\n".into()),
        // source 안이지만 exclude 로 뺀 서버 코드
        ("widgets/src/main/java/org/acme/ui/server/Page.java", "package org.acme.ui.server;\nimport org.example.log.Log;\npublic class Page {\n    private Log log;\n    void render() {\n        log.say(\"x\");\n    }\n}\n".into()),
        // gwt.xml 은 resources, 소스는 java 에 있는 배치 · source 를 안 적으면 client
        ("app/src/main/resources/org/acme/app/App.gwt.xml", "<module>\n  <inherits name=\"com.google.gwt.core.Core\"/>\n  <inherits name='org.acme.shim.Shim'/>\n  <inherits name=\"org.acme.Widgets\"/>\n</module>\n".into()),
        ("app/src/main/java/org/acme/app/client/Start.java", "package org.acme.app.client;\nimport org.example.log.Log;\npublic class Start {\n    void go() {\n        Log.get();\n    }\n}\n".into()),
        ("core/src/main/java/org/acme/util/Text.java", "package org.acme.util;\npublic class Text {\n    public static String pad(String s) { return s; }\n}\n".into()),
        ("svc/src/main/java/org/acme/svc/Job.java", "package org.acme.svc;\nimport org.example.log.Log;\nimport org.acme.util.Text;\npublic class Job {\n    private Log log;\n    void run() {\n        Log.get().say(Text.pad(\"x\"));\n        log.say(\"y\");\n    }\n}\n".into()),
        // 스텁 클래스와 같은 꾸러미에 있는 다른 모듈 코드 — 같은 꾸러미라도 스텁은 안 보인다
        ("svc/src/main/java/org/example/log/Audit.java", "package org.example.log;\npublic class Audit {\n    void audit() {\n        Log.get();\n    }\n}\n".into()),
    ];
    if !shim_xml.is_empty() {
        v.push(("shim/src/main/java/org/acme/shim/Shim.gwt.xml", shim_xml.into()));
    }
    v.into_iter().map(|(p, t)| (p.to_string(), t)).collect()
}

/// (쓴 파일, 정의 파일) — 자바 파일 사이의 부름 · 가져오기
fn edges(files: &[FileFacts]) -> BTreeSet<(String, String)> {
    let specs = spec::load(None).unwrap();
    let rows = resolve::resolve(&specs, files, &ResolveOpts::default(), &mut Laps::default());
    rows.iter().filter(|r| r.from.ends_with(".java")).map(|r| (short(&r.from), short(&r.to))).collect()
}

/// `shim/src/main/java/org/acme/shim/emul/…/Log.java` → `shim:emul/…/Log` 꼴
fn short(p: &str) -> String {
    let module = p.split('/').next().unwrap_or(p);
    let stem = p.rsplit('/').next().unwrap_or(p).trim_end_matches(".java");
    let emul = if p.contains("/emul/") { "emul:" } else { "" };
    format!("{module}:{emul}{stem}")
}

fn of(edges: &BTreeSet<(String, String)>, from: &str) -> Vec<String> {
    edges.iter().filter(|(f, _)| f == from).map(|(_, t)| t.clone()).collect()
}

#[test]
fn code_outside_the_gwt_compile_never_links_to_a_stub() {
    let e = edges(&common::facts(&repo(SHIM_XML)));
    // 서버: 외부 라이브러리 Log 는 선이 없고, Text 는 진짜 클래스로
    assert_eq!(of(&e, "svc:Job"), ["core:Text"], "{e:?}");
    assert_eq!(of(&e, "svc:Audit"), Vec::<String>::new(), "{e:?}");
    // source 안이라도 exclude 로 뺀 코드
    assert_eq!(of(&e, "widgets:Page"), Vec::<String>::new(), "{e:?}");
}

#[test]
fn code_the_gwt_compiler_sees_keeps_its_links() {
    let e = edges(&common::facts(&repo(SHIM_XML)));
    // 스텁을 둔 모듈의 소스
    assert_eq!(of(&e, "shim:Panel"), ["shim:emul:Log"], "{e:?}");
    // 스텁 모듈을 잇지 않지만 app 이 함께 컴파일하는 모듈의 소스
    assert!(of(&e, "widgets:Button").contains(&"shim:emul:Log".to_string()), "{e:?}");
    // resources 의 gwt.xml · 적지 않은 source(client)
    assert_eq!(of(&e, "app:Start"), ["shim:emul:Log"], "{e:?}");
    // 스텁끼리
    assert_eq!(of(&e, "shim:emul:Logs"), ["shim:emul:Log"], "{e:?}");
}

/// 이름만 보고 잇는 자리: 스텁까지 네 곳에 있는 이름은 흔한 이름이다 — 하나를 가렸다고 후보 줄이 새로 생기지 않는다
#[test]
fn a_hidden_stub_still_counts_toward_a_common_name() {
    let calls = |in_stub: &str| {
        let mut files = repo(SHIM_XML);
        for name in ["One", "Two", "Three"] {
            let text = format!("package org.acme.tally;\npublic class {name} {{\n    public int tally() {{ return 0; }}\n}}\n");
            files.push((format!("core/src/main/java/org/acme/tally/{name}.java"), text));
        }
        let stub = format!("package org.example.log;\npublic class Sink {{\n    public int {in_stub}() {{ return 0; }}\n}}\n");
        files.push(("shim/src/main/java/org/acme/shim/emul/org/example/log/Sink.java".into(), stub));
        // 받는 쪽이 식이라 타입을 모른다 — 남는 근거는 이름뿐
        let sum = "package org.acme.svc;\npublic class Sum {\n    void run() {\n        find().tally();\n    }\n}\n";
        files.push(("svc/src/main/java/org/acme/svc/Sum.java".into(), sum.into()));
        of(&edges(&common::facts(&files)), "svc:Sum")
    };
    assert_eq!(calls("tally"), Vec::<String>::new());
    // 스텁에 그 이름이 없으면 세 곳뿐 — 후보 세 줄은 그대로
    assert_eq!(calls("other"), ["core:One", "core:Three", "core:Two"]);
}

/// 가져온 것 하나가 스텁(저장소 밖 타입을 import 한 것)이면 「가져온 정의가 하나뿐」으로 치지 않는다
#[test]
fn an_imported_stub_does_not_leave_one_imported_definition() {
    let mut files = repo(SHIM_XML);
    let class = |package: &str, name: &str| format!("package {package};\npublic class {name} {{\n    public int width() {{ return 0; }}\n}}\n");
    files.push(("core/src/main/java/org/acme/tally/One.java".into(), class("org.acme.tally", "One")));
    files.push(("core/src/main/java/org/acme/tally/Two.java".into(), class("org.acme.tally", "Two")));
    files.push(("shim/src/main/java/org/acme/shim/emul/org/example/log/Sink.java".into(), class("org.example.log", "Sink")));
    let sum = "package org.acme.svc;\nimport org.acme.tally.One;\nimport org.example.log.Sink;\npublic class Sum {\n    void run() {\n        find().width();\n    }\n}\n";
    files.push(("svc/src/main/java/org/acme/svc/Sum.java".into(), sum.into()));
    // One 하나만 골라 긋지 않고 이름이 같은 진짜 정의 둘을 후보로 남긴다(스텁만 뺀다). 가져오기 줄은 One
    assert_eq!(of(&edges(&common::facts(&files)), "svc:Sum"), ["core:One", "core:Two"]);
}

#[test]
fn without_the_declaration_nothing_changes() {
    // gwt.xml 이 super-source 를 말하지 않으면 그 폴더는 보통 소스다
    for xml in ["", "<module>\n  <source path=\"client\"/>\n</module>\n"] {
        let e = edges(&common::facts(&repo(xml)));
        assert!(of(&e, "svc:Job").contains(&"shim:emul:Log".to_string()), "{xml:?} {e:?}");
    }
}

/// 띄워 둔 읽개: gwt.xml 의 선언이 바뀌거나 파일이 없어지고 생기면 그것에 기대던 줄을 모두 다시 푼다
#[test]
fn a_changed_declaration_resolves_again() {
    let specs = spec::load(None).unwrap();
    let with = common::facts(&repo(SHIM_XML));
    let without = common::facts(&repo("<module>\n  <source path=\"client\"/>\n</module>\n"));
    let at = |files: &[FileFacts]| files.iter().position(|f| f.path.ends_with("Shim.gwt.xml")).unwrap();
    let change = |from: &[FileFacts]| Change { path: from[at(from)].path.clone(), facts: Some(from[at(from)].facts.clone()) };
    let copy = |v: &[FileFacts]| v.iter().map(|f| FileFacts { path: f.path.clone(), facts: f.facts.clone() }).collect::<Vec<_>>();
    let fresh = |v: &[FileFacts]| code_lanes_tsread::report::tsv(&resolve::resolve(&specs, v, &ResolveOpts::default(), &mut Laps::default()));
    let (mut held, _) = Incr::new(&specs, copy(&with), None::<std::collections::HashSet<String>>, IncrOpts::default(), &mut Laps::default());
    assert_eq!(held.table(), fresh(&with));
    for (next, want) in [(&without, fresh(&without)), (&with, fresh(&with))] {
        held.apply(vec![change(next)], None::<std::collections::HashSet<String>>, &mut Laps::default());
        assert_eq!(held.table(), want);
    }
    // gwt.xml 을 지웠다가 다시 만든다
    let gone = Change { path: with[at(&with)].path.clone(), facts: None };
    for (next, want) in [(gone, fresh(&common::facts(&repo("")))), (change(&with), fresh(&with))] {
        held.apply(vec![next], None::<std::collections::HashSet<String>>, &mut Laps::default());
        assert_eq!(held.table(), want);
    }
    assert_ne!(fresh(&with), fresh(&without));
}
