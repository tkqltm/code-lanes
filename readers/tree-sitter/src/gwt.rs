//! GWT 모듈 파일(`*.gwt.xml`)의 super-source. `<super-source path="p">` 아래 파일은 GWT 컴파일러만 읽는 바꿔 끼우기 소스
//! (JRE · 외부 라이브러리 · 저장소 클래스의 흉내)이고, 꾸러미를 그 자리를 뺀 경로로 적는다(`p/org/x/Log.java` = `package org.x`).
//! javac 는 이 파일들을 보지 않으므로, 한정 이름이 같다는 까닭만으로 다른 코드가 닿으면 틀린 선이다.
//!
//! 보이는 곳: 그 선언을 한 모듈을 **함께 컴파일하는** 모듈(어느 모듈의 inherits 닫힘에 둘이 같이 드는 것)의 `source` ·
//! `super-source` 파일. 나머지에게는 없는 파일이다. 모듈의 source 는 그 gwt.xml 이 있는 폴더 아래로만 본다
//! (`src/<묶음>/resources` 와 `src/<묶음>/java` 는 같은 자리) — 다른 빌드 모듈의 소스를 classpath 로 끌어다 컴파일하는 것
//! (서버와 나눠 쓰는 코드)은 그쪽 javac 의 뜻이 먼저라 보이지 않는다고 친다(틀린 선보다 빠진 선).
//! super-source 가 저장소에 하나도 없으면 아무것도 달라지지 않는다.

use crate::resolve::{dir_of, FileFacts};
use std::collections::{BTreeSet, HashMap};

/// gwt.xml 의 `<source>` · `<super-source>` 하나
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    /// 모듈 파일 폴더에서의 상대 경로("" = 그 폴더)
    pub path: String,
    /// Ant 무늬 — 비었으면 모두
    pub includes: Vec<String>,
    pub excludes: Vec<String>,
}

/// gwt.xml 하나에서 파일이 어디서 보이는지에 드는 것
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Module {
    pub sources: Vec<Tree>,
    pub supers: Vec<Tree>,
    /// `<inherits name="a.b.C">` 의 이름들
    pub inherits: Vec<String>,
}

/// 태그 하나 — 이름 · 속성 · 닫는 태그인가 · 스스로 닫는가
struct Tag<'s> {
    name: &'s str,
    attrs: Vec<(&'s str, &'s str)>,
    closing: bool,
    empty: bool,
}

/// 태그들을 차례대로(주석 · CDATA · 선언은 건너뛴다). 깨진 글은 거기서 끝
fn tags(src: &str) -> Vec<Tag<'_>> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        let skip = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<!", ">"), ("<?", "?>")].into_iter().find(|(open, _)| rest.starts_with(open));
        if let Some((open, close)) = skip {
            let Some(end) = rest[open.len()..].find(close) else { break };
            rest = &rest[open.len() + end + close.len()..];
            continue;
        }
        rest = &rest[1..];
        let closing = rest.starts_with('/');
        rest = rest.strip_prefix('/').unwrap_or(rest);
        let len = rest.find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(rest.len());
        let (name, mut body) = rest.split_at(len);
        let mut attrs = Vec::new();
        let empty = loop {
            body = body.trim_start();
            if let Some(r) = body.strip_prefix("/>") {
                body = r;
                break true;
            }
            if let Some(r) = body.strip_prefix('>') {
                body = r;
                break false;
            }
            let Some(eq) = body.find('=') else { return out };
            let key = body[..eq].trim();
            let value = body[eq + 1..].trim_start();
            let Some(quote) = value.chars().next().filter(|c| matches!(c, '"' | '\'')) else { return out };
            let Some(end) = value[1..].find(quote) else { return out };
            attrs.push((key, &value[1..=end]));
            body = &value[end + 2..];
        };
        out.push(Tag { name, attrs, closing, empty });
        rest = body;
    }
    out
}

/// path 가 GWT 모듈 파일이면 그 모듈 — 읽개의 모든 읽는 길(read.rs · fixture.rs)이 이것을 Facts.gwt 에 담는다
pub(crate) fn module_of(path: &str, src: impl FnOnce() -> Option<String>) -> Option<Box<Module>> {
    path.ends_with(".gwt.xml").then(src).flatten().and_then(|s| parse(&s)).map(Box::new)
}

/// gwt.xml 글 → 모듈. 첫 태그가 `<module>` 이 아니면 None
pub fn parse(src: &str) -> Option<Module> {
    let all = tags(src);
    all.first().filter(|t| t.name == "module" && !t.closing)?;
    let mut m = Module::default();
    // 열려 있는 (super-source 인가, 자리)
    let mut open: Option<(bool, Tree)> = None;
    let list = |v: &str| -> Vec<String> { v.split([',', ' ']).filter(|s| !s.is_empty()).map(String::from).collect() };
    for t in all {
        let attr = |k: &str| t.attrs.iter().find(|a| a.0 == k).map(|a| a.1);
        match t.name {
            "inherits" if !t.closing => m.inherits.extend(attr("name").map(String::from)),
            "source" | "super-source" => {
                let is_super = t.name == "super-source";
                if !t.closing {
                    let tree = Tree { path: attr("path").unwrap_or("").trim_matches('/').to_string(), includes: attr("includes").map(list).unwrap_or_default(), excludes: attr("excludes").map(list).unwrap_or_default() };
                    open = Some((is_super, tree));
                }
                if t.closing || t.empty {
                    if let Some((s, tree)) = open.take() {
                        if s { &mut m.supers } else { &mut m.sources }.push(tree);
                    }
                }
            }
            "include" | "exclude" if !t.closing => {
                if let (Some((_, tree)), Some(name)) = (open.as_mut(), attr("name")) {
                    if t.name == "include" { &mut tree.includes } else { &mut tree.excludes }.push(name.to_string());
                }
            }
            _ => {}
        }
    }
    Some(m)
}

/// 한 조각 무늬(`*` · `?`)
fn segment(pat: &[u8], s: &[u8]) -> bool {
    match pat.split_first() {
        None => s.is_empty(),
        Some((b'*', rest)) => (0..=s.len()).any(|i| segment(rest, &s[i..])),
        Some((&c, rest)) => s.split_first().is_some_and(|(&d, more)| (c == b'?' || c == d) && segment(rest, more)),
    }
}

/// Ant 무늬: `**` = 조각 0 개 이상, 끝의 `/` 는 `/**`
fn ant(pattern: &str, path: &str) -> bool {
    fn go(pat: &[&str], s: &[&str]) -> bool {
        match pat.split_first() {
            None => s.is_empty(),
            Some((&"**", rest)) => (0..=s.len()).any(|i| go(rest, &s[i..])),
            Some((p, rest)) => s.split_first().is_some_and(|(x, more)| segment(p.as_bytes(), x.as_bytes()) && go(rest, more)),
        }
    }
    let mut pat: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    if pattern.ends_with('/') {
        pat.push("**");
    }
    go(&pat, &path.split('/').collect::<Vec<_>>())
}

/// 모듈 폴더 아래 자리의 저장소 경로들 — `src/<묶음>/resources` · `src/<묶음>/java`(과 `src/resources` · `src/java`)는 서로의 짝
fn bases(dir: &str, sub: &str) -> Vec<String> {
    let at = |d: &str| if d.is_empty() || sub.is_empty() { format!("{d}{sub}") } else { format!("{d}/{sub}") };
    let mut out = vec![at(dir)];
    let segs: Vec<&str> = dir.split('/').collect();
    let root = (0..segs.len()).find(|&i| matches!(segs[i], "java" | "resources") && (i >= 1 && segs[i - 1] == "src" || i >= 2 && segs[i - 2] == "src"));
    if let Some(i) = root {
        let mut twin = segs.clone();
        twin[i] = if segs[i] == "java" { "resources" } else { "java" };
        out.push(at(&twin.join("/")));
    }
    out
}

/// 자리(저장소 경로 · 무늬)
type Place<'m> = (String, &'m Tree);

/// path 가 자리 안이면 그 자리에서의 상대 경로
fn inside<'p>((base, tree): &Place, path: &'p str) -> Option<&'p str> {
    let rel = if base.is_empty() { path } else { path.strip_prefix(base.as_str())?.strip_prefix('/')? };
    let hit = |v: &[String]| v.iter().any(|p| ant(p, rel));
    ((tree.includes.is_empty() || hit(&tree.includes)) && !hit(&tree.excludes)).then_some(rel)
}

/// 저장소 전체에서 셈한 보이는 범위
#[derive(Default)]
pub(crate) struct Gwt {
    /// super-source 파일 → 그것을 둔 모듈의 자리(classes 의 칸)
    stubs: HashMap<u32, Vec<usize>>,
    /// [파일] → classes 번호
    class_of: Vec<usize>,
    /// [갈래][super-source 를 둔 모듈] 보이는가
    classes: Vec<Vec<bool>>,
}

impl Gwt {
    /// super-source 파일이 하나도 없으면 None
    pub(crate) fn build(files: &[FileFacts]) -> Option<Gwt> {
        let mods: Vec<(&str, &Module)> = files.iter().filter_map(|f| Some((f.path.strip_suffix(".gwt.xml")?, f.facts.gwt.as_deref()?))).collect();
        if mods.iter().all(|(_, m)| m.supers.is_empty()) {
            return None;
        }
        // source 도 super-source 도 안 적으면 client
        let client = Tree { path: "client".into(), ..Default::default() };
        let places = |name: &str, trees: &[Tree]| -> Vec<(String, usize)> { trees.iter().enumerate().flat_map(|(i, t)| bases(dir_of(name), &t.path).into_iter().map(move |b| (b, i))).collect() };
        let supers: Vec<Vec<Place>> = mods.iter().map(|(name, m)| places(name, &m.supers).into_iter().map(|(b, i)| (b, &m.supers[i])).collect()).collect();
        let sources: Vec<Vec<Place>> = mods
            .iter()
            .map(|(name, m)| {
                if m.sources.is_empty() && m.supers.is_empty() {
                    return bases(dir_of(name), &client.path).into_iter().map(|b| (b, &client)).collect();
                }
                places(name, &m.sources).into_iter().map(|(b, i)| (b, &m.sources[i])).collect()
            })
            .collect();
        // super-source 파일: 자리 안이고, 적은 꾸러미가 자리에서의 폴더와 같다
        let mut by_module: Vec<(u32, usize)> = Vec::new();
        for (fi, f) in files.iter().enumerate() {
            if !f.path.ends_with(".java") {
                continue;
            }
            let package = f.facts.parts.iter().find_map(|p| p.package.as_deref()).unwrap_or("");
            for (mi, places) in supers.iter().enumerate() {
                if places.iter().any(|p| inside(p, &f.path).is_some_and(|rel| dir_of(rel).replace('/', ".") == package)) {
                    by_module.push((fi as u32, mi));
                }
            }
        }
        if by_module.is_empty() {
            return None;
        }
        // inherits 이름(a.b.C) → 저장소의 a/b/C.gwt.xml (밖 모듈은 빠진다)
        let edges: Vec<Vec<usize>> = mods
            .iter()
            .map(|(_, m)| {
                let wanted = m.inherits.iter().map(|n| n.replace('.', "/"));
                wanted.flat_map(|w| mods.iter().enumerate().filter(move |(_, (name, _))| name.strip_suffix(w.as_str()).is_some_and(|head| head.is_empty() || head.ends_with('/'))).map(|(j, _)| j)).collect()
            })
            .collect();
        let closure: Vec<BTreeSet<usize>> = (0..mods.len())
            .map(|i| {
                let mut seen = BTreeSet::from([i]);
                let mut todo = vec![i];
                while let Some(x) = todo.pop() {
                    todo.extend(edges[x].iter().copied().filter(|&y| seen.insert(y)));
                }
                seen
            })
            .collect();
        let declaring: Vec<usize> = by_module.iter().map(|&(_, m)| m).collect::<BTreeSet<_>>().into_iter().collect();
        // [자리] → 그 모듈과 함께 컴파일되는 모듈들
        let with: Vec<BTreeSet<usize>> = declaring.iter().map(|&d| closure.iter().filter(|c| c.contains(&d)).flatten().copied().collect()).collect();
        let mut stubs: HashMap<u32, Vec<usize>> = HashMap::new();
        for (fi, m) in by_module {
            stubs.entry(fi).or_default().extend(declaring.binary_search(&m).ok());
        }
        let mut classes: Vec<Vec<bool>> = Vec::new();
        let mut known: HashMap<Vec<bool>, usize> = HashMap::new();
        let class_of = files
            .iter()
            .map(|f| {
                let mine: Vec<usize> = (0..mods.len()).filter(|&m| sources[m].iter().chain(&supers[m]).any(|p| inside(p, &f.path).is_some())).collect();
                let seen: Vec<bool> = with.iter().map(|w| mine.iter().any(|m| w.contains(m))).collect();
                *known.entry(seen).or_insert_with_key(|seen| {
                    classes.push(seen.clone());
                    classes.len() - 1
                })
            })
            .collect();
        Some(Gwt { stubs, class_of, classes })
    }

    /// 파일 viewer 가 보는 것
    pub(crate) fn seen(&self, viewer: u32) -> &[bool] {
        self.class_of.get(viewer as usize).map_or(&[], |&c| self.classes[c].as_slice())
    }

    /// seen 을 가진 쪽에게 파일 file 이 없는 것인가
    pub(crate) fn hides(&self, seen: &[bool], file: u32) -> bool {
        self.stubs.get(&file).is_some_and(|at| !at.iter().any(|&r| seen.get(r).copied().unwrap_or(false)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_tags_that_matter() {
        let m = parse("<?xml version=\"1.0\"?>\n<!DOCTYPE module PUBLIC \"-//G//EN\" \"http://x/y.dtd\">\n<module rename-to='a'>\n <!-- <super-source path=\"no\"/> -->\n <inherits name='a.b.C' />\n <source path=\"ui\" excludes=\"x/**, y/*.java\">\n  <exclude name=\"server/**\"/>\n  <include name=\"a/B.java\"></include>\n </source>\n <super-source path=\"/emul/\"/>\n <set-property name=\"p\" value=\"a>b\"/>\n</module>\n").unwrap();
        assert_eq!(m.inherits, ["a.b.C"]);
        assert_eq!(m.sources, [Tree { path: "ui".into(), includes: vec!["a/B.java".into()], excludes: vec!["x/**".into(), "y/*.java".into(), "server/**".into()] }]);
        assert_eq!(m.supers, [Tree { path: "emul".into(), ..Default::default() }]);
        assert_eq!(parse("<project><source path=\"a\"/></project>"), None);
    }

    #[test]
    fn ant_patterns() {
        assert!(ant("server/**", "server/a/B.java") && ant("server/", "server/B.java") && ant("**/*.java", "B.java") && ant("a/*Test.java", "a/XTest.java"));
        assert!(!ant("server/**", "servers/B.java") && !ant("a/*.java", "a/b/C.java"));
    }

    #[test]
    fn resources_and_java_are_the_same_place() {
        assert_eq!(bases("m/src/main/resources/org/a", "client"), ["m/src/main/resources/org/a/client", "m/src/main/java/org/a/client"]);
        assert_eq!(bases("src/java/org", ""), ["src/java/org", "src/resources/org"]);
        assert_eq!(bases("web/org/java", "x"), ["web/org/java/x"]);
    }
}
