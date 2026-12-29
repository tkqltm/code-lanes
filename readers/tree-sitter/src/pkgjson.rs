//! 한 저장소에 든 여러 꾸러미 — package.json 의 `name` · `exports` · `workspaces`(pnpm 은 pnpm-workspace.yaml). `import x from '@scope/kit'` 은
//! 설치하면 저장소 안 그 꾸러미의 폴더로 이어진다(npm · yarn · pnpm 이 모두 그렇게 묶는다). 설치하지 않은 저장소에서도 같은 자리를 찾는다.
//!
//! 잇는 것:
//! - 같은 작업 공간(가장 가까운 위의 workspaces) 안 꾸러미의 이름. 쓴 쪽의 package.json 이 바라는 판에 저장소의 것이 들지 않으면(`"kit": "^2"` 인데
//!   3.x) 내려받은 것이라 잇지 않는다. 폴더로 적었으면(`file:` · `link:`) 그 폴더다. 작업 공간 안에 같은 이름이 둘이면 잇지 않는다.
//! - 자기 이름(`exports` 를 적은 꾸러미가 자기를 부름)과 `#이름`(package.json 의 `imports`) — Node 의 규칙이다.
//!
//! 들머리: `exports` 를 적었으면 거기 있는 것만, 아니면 source · types · module · main, 다 없으면 index. 적은 파일이 저장소에 있으면 그것이다(sure).
//! 빌드한 뒤에 생기는 파일(`dist/x.js`)이면 그 바탕(`src/x.ts`)이 하나로 가려질 때만 — 그때는 sure 가 아니다. 둘 이상으로 갈리면 잇지 않는다.

use crate::resolve::{dir_of, join, norm, FileFacts};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};

/// package.json(또는 pnpm-workspace.yaml) 하나에서 잇는 데 드는 것
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub version: String,
    /// 이 꾸러미가 바라는 것 — 이름 → 판 글
    pub wants: HashMap<String, String>,
    /// 작업 공간의 뿌리이면 꾸러미가 놓인 자리의 꼴들(`packages/*`, `!…`)
    pub members: Option<Vec<String>>,
    /// `exports` — 열쇠는 "." · "./x" · "./x/*". 적지 않았으면 None
    pub exports: Option<Entries>,
    /// `imports` — 열쇠가 `#` 으로 시작한다
    pub imports: Entries,
    /// exports 가 없을 때의 들머리들
    pub mains: Vec<String>,
}

/// 열쇠 → 조건마다 적은 과녁들. 앞에 `?` 를 붙인 과녁은 어떤 환경에서만 쓰는 것이다(ONLY)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entries {
    exact: HashMap<String, Vec<String>>,
    /// 별이 든 열쇠
    stars: Vec<(String, Vec<String>)>,
}

/// 받은 저장소의 package.json 이 얼마나 크든 들이는 품에 끝이 있게 — 별이 든 열쇠 · 자리의 꼴 수, 한 열쇠의 과녁 수, 과녁 글의 길이
const STARS: usize = 512;
const TARGETS: usize = 64;
const PATH_LEN: usize = 2048;

/// 들머리를 찾을 때 붙여 보는 확장자 — 바탕 글이 먼저
const EXTS: [&str; 8] = [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"];
/// 빌드한 것이 놓이는 폴더 이름. 이 이름의 첫 조각을 떼고 src 에서 찾는다
const BUILT: [&str; 9] = ["dist", "lib", "build", "out", "output", "es", "esm", "cjs", "types"];
/// 어떤 환경에서만 고르는 조건들 — 다른 조건이 옆에 있으면 그쪽이 여느 때의 것이다
const ONLY: [&str; 17] = ["browser", "react-native", "worker", "workerd", "worklet", "deno", "bun", "edge", "edge-light", "electron", "netlify", "development", "production", "react-server", "storybook", "test", "vitest"];
/// 같은 이름의 꾸러미가 있어도 Node 가 제 것을 주는 이름
const NODE: [&str; 42] = [
    "assert", "async_hooks", "buffer", "child_process", "cluster", "console", "constants", "crypto", "dgram", "dns", "domain", "events", "fs", "http", "http2", "https", "inspector", "module", "net", "os", "path", "perf_hooks",
    "process", "querystring", "readline", "repl", "stream", "timers", "tls", "tty", "url", "util", "vm", "zlib", "diagnostics_channel", "punycode", "string_decoder", "sys", "trace_events", "v8", "wasi", "worker_threads",
];

/// path 가 package.json · pnpm-workspace.yaml 이면 거기서 잇는 데 드는 것
pub(crate) fn package_of(path: &str, src: impl FnOnce() -> Option<String>) -> Option<Package> {
    match path.rsplit('/').next()? {
        "package.json" => parse(&serde_json::from_str(src()?.trim_start_matches('\u{FEFF}')).ok()?),
        "pnpm-workspace.yaml" => Some(Package { members: Some(yaml_packages(&src()?)), ..Default::default() }),
        _ => None,
    }
}

fn parse(v: &Value) -> Option<Package> {
    let o = v.as_object()?;
    let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let list = |v: &Value| v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>());
    // 두 곳에 적었으면 앞의 것이 이긴다(뒤에서부터 넣어 앞의 것이 덮는다)
    let wants = ["optionalDependencies", "dependencies", "devDependencies", "peerDependencies"].iter().rev().filter_map(|k| o.get(*k)?.as_object()).flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
    let members = o.get("workspaces").and_then(|w| list(w).or_else(|| list(w.get("packages")?)));
    let entries = |v: &Value, head: char| -> Entries {
        let named = v.as_object().filter(|m| m.keys().any(|k| k.starts_with(head)));
        // 너무 많거나 긴 과녁은 어느 것인지 가리지 않는다(빈 것 — 잇지 않는다)
        let of = |v: &Value| Some(targets(v)).filter(|t| t.len() <= TARGETS && t.iter().all(|t| t.len() <= PATH_LEN)).unwrap_or_default();
        let mut out = Entries::default();
        for (k, v) in named.into_iter().flatten().filter(|(k, _)| k.starts_with(head)) {
            match k.contains('*') {
                true => out.stars.push((k.clone(), of(v))),
                false => drop(out.exact.insert(k.clone(), of(v))),
            }
        }
        if out.stars.len() > STARS {
            out.stars.clear();
        }
        if named.is_none() && head == '.' {
            out.exact.insert(".".into(), of(v));
        }
        out
    };
    Some(Package {
        name: text("name"),
        version: text("version"),
        wants,
        members,
        exports: o.get("exports").filter(|v| !v.is_null()).map(|v| entries(v, '.')),
        imports: o.get("imports").map(|v| entries(v, '#')).unwrap_or_default(),
        mains: ["source", "types", "typings", "module", "main"].iter().map(|k| text(k)).filter(|t| !t.is_empty() && t.len() <= PATH_LEN).collect(),
    })
}

/// 조건마다 적은 과녁을 모두(`{ "import": …, "require": … }`, 안쪽 조건까지). 빈 것(null)은 막은 것이라 없다. 어떤 환경에서만 쓰는 것은 다른 조건이
/// 있으면 `?` 를 붙인다
fn targets(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a.iter().flat_map(targets).collect(),
        Value::Object(o) => {
            let all: Vec<(bool, Vec<String>)> = o.iter().map(|(k, v)| (ONLY.contains(&k.as_str()), targets(v))).collect();
            let plain = all.iter().any(|(only, t)| !only && !t.is_empty());
            all.into_iter().flat_map(|(only, t)| t.into_iter().map(move |t| if plain && only && !t.starts_with('?') { format!("?{t}") } else { t })).collect()
        }
        _ => Vec::new(),
    }
}

/// pnpm-workspace.yaml 의 `packages:` 아래 `- 꼴` 줄들
fn yaml_packages(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut on = false;
    for line in src.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(item) = t.strip_prefix("- ").filter(|_| on) {
            let item = item.trim();
            let q = item.chars().next().filter(|c| matches!(c, '"' | '\''));
            out.push(match q {
                Some(q) => item[1..].split(q).next().unwrap_or_default().to_string(),
                None => item.split(" #").next().unwrap_or_default().trim().to_string(),
            });
        } else if !line.starts_with([' ', '\t']) {
            on = t.split(" #").next().is_some_and(|t| t.trim_end() == "packages:");
        }
    }
    out
}

/// 저장소의 꾸러미들
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packages {
    /// package.json 이 놓인 폴더 → 그 꾸러미
    at: HashMap<String, Package>,
    /// 꾸러미 폴더 → 그것이 든 작업 공간의 뿌리
    root: HashMap<String, String>,
    /// 작업 공간의 뿌리 → 꾸러미 이름 → 폴더(같은 이름이 둘이면 None)
    names: HashMap<String, HashMap<String, Option<String>>>,
}

impl Packages {
    /// 잇는 데 쓸 것(작업 공간 · `#이름` · 자기 이름)이 하나도 없으면 None
    pub(crate) fn build(files: &[FileFacts]) -> Option<Packages> {
        let mut out = Packages::default();
        let mut roots: HashMap<String, Members> = HashMap::new();
        for f in files {
            let Some(p) = f.facts.alias.as_deref().and_then(|c| c.package.as_ref()) else { continue };
            let dir = dir_of(&f.path).to_string();
            if let Some(m) = &p.members {
                roots.entry(dir.clone()).or_default().add(m);
            }
            if f.path.ends_with("package.json") {
                out.at.insert(dir, p.clone());
            }
        }
        out.root = out.at.keys().filter_map(|dir| Some((dir.clone(), root_of(&roots, dir)?.to_string()))).collect();
        for (dir, p) in out.at.iter().filter(|(_, p)| !p.name.is_empty()) {
            let Some(root) = out.root.get(dir) else { continue };
            let slot = out.names.entry(root.clone()).or_default().entry(p.name.clone());
            slot.and_modify(|d| *d = None).or_insert_with(|| Some(dir.clone()));
        }
        (!out.names.is_empty() || out.at.values().any(|p| p.imports != Entries::default() || p.exports.is_some())).then_some(out)
    }

    /// from 에서 적은 맨 이름 s 가 가리키는 저장소 안 파일과 그것이 적은 그대로인가. has 는 저장소에 그 파일이 있는가
    pub(crate) fn path_of(&self, from: &str, s: &str, has: &dyn Fn(&str) -> bool) -> Option<(String, bool)> {
        if s.starts_with(['.', '/']) {
            return None;
        }
        let mut home = dir_of(from);
        while !self.at.contains_key(home) {
            if home.is_empty() {
                return None;
            }
            home = dir_of(home);
        }
        let own = &self.at[home];
        if s.starts_with('#') {
            let to = matched(&own.imports, s)?;
            // `./` 로 시작하지 않는 과녁은 파일이 아니라 다른 꾸러미의 이름이다
            return match (to.iter().any(|t| t.trim_start_matches('?').starts_with("./")), &to[..]) {
                (false, [name]) if !name.starts_with('#') => self.path_of(from, name, has),
                (false, _) => None,
                (true, _) if to.iter().any(|t| !t.starts_with("./") && !t.starts_with('?')) => None,
                (true, _) => entry(home, &to, true, has),
            };
        }
        let cut = if s.starts_with('@') { s.match_indices('/').nth(1) } else { s.match_indices('/').next() }.map_or(s.len(), |(i, _)| i);
        let (name, sub) = (&s[..cut], s[cut..].trim_start_matches('/'));
        if NODE.contains(&name) {
            return None;
        }
        let (dir, told) = if name == own.name && own.exports.is_some() { (home, true) } else { self.linked(home, name)? };
        let to = &self.at[dir];
        let key = if sub.is_empty() { ".".to_string() } else { format!("./{sub}") };
        let (file, sure) = match &to.exports {
            Some(e) => entry(dir, &matched(e, &key)?, true, has),
            None if !sub.is_empty() => {
                // 그 이름의 파일이 없고 폴더에 package.json 이 있으면 그 들머리다
                let at = join(dir, sub);
                let inner = self.at.get(&at).filter(|n| !n.mains.is_empty() && !has(&at) && !EXTS.iter().any(|e| has(&format!("{at}{e}"))));
                match inner {
                    Some(n) => entry(dir, &n.mains.iter().filter_map(|m| norm(&join(sub, m))).collect::<Vec<_>>(), false, has),
                    None => entry(dir, &[sub.to_string()], false, has),
                }
            }
            None if to.mains.is_empty() => entry(dir, &["index".to_string()], false, has),
            None => entry(dir, &to.mains, false, has),
        }?;
        Some((file, sure && told))
    }

    /// 폴더 home 의 꾸러미가 name 으로 받는 저장소 안 꾸러미의 폴더와, 그것이 틀림없는가. 바라는 판을 적지 않았으면 작업 공간의 것이다
    fn linked<'a>(&'a self, home: &str, name: &str) -> Option<(&'a str, bool)> {
        let root = self.root.get(home);
        let named = |n: &str| self.names.get(root?)?.get(n)?.as_deref();
        let folder = |base: &str, rel: &str| self.at.get_key_value(&norm(&join(base, rel.trim_end_matches('/')))?).map(|(d, _)| d.as_str());
        let Some(want) = self.at[home].wants.get(name) else { return Some((named(name)?, true)) };
        let want = want.trim();
        if let Some(rel) = ["file:", "link:", "portal:"].iter().find_map(|p| want.strip_prefix(p)) {
            return Some((folder(home, rel)?, true));
        }
        if let Some(w) = want.strip_prefix("workspace:") {
            // `workspace:../kit` · `workspace:packages/kit` · `workspace:kit@*` · `workspace:^`
            let dir = match w.rsplit_once('@').filter(|(n, _)| !n.is_empty()) {
                _ if w.starts_with('.') => folder(home, w),
                Some((other, _)) => named(other),
                None if w.contains('/') => folder(root?, w),
                None => named(name),
            };
            return Some((dir?, true));
        }
        let dir = named(name)?;
        // 판이 다른 파일(pnpm-workspace.yaml 의 catalog)에 적혀 있다 — 읽지 않으니 짐작이다
        if want.starts_with("catalog:") {
            return Some((dir, false));
        }
        (matches!(want, "" | "*" | "latest" | "x") || satisfies(want, &self.at[dir].version)).then_some((dir, true))
    }
}

/// 열쇠 key 에 맞는 과녁들 — 꼭 같은 열쇠 먼저, 다음은 별 앞이 긴 열쇠, 같으면 전체가 긴 열쇠. 적지 않은 것은 None(밖에서 부를 수 없다)
fn matched(entries: &Entries, key: &str) -> Option<Vec<String>> {
    if let Some(t) = entries.exact.get(key) {
        return Some(t.clone());
    }
    let (_, mid, t) = entries.stars.iter().filter_map(|(k, t)| {
        let (head, tail) = k.split_once('*')?;
        let mid = key.strip_prefix(head)?.strip_suffix(tail).filter(|m| !m.is_empty())?;
        Some(((head.len(), k.len()), mid, t))
    }).max_by_key(|x| x.0)?;
    let long = |t: &String| t.len() + t.matches('*').count() * mid.len() > PATH_LEN;
    (!t.iter().any(long)).then(|| t.iter().map(|t| t.replace('*', mid)).collect())
}

/// 폴더 dir 에서 적은 과녁들이 가리키는 파일 하나와, 적은 그대로인가. choice 면 과녁들이 조건마다 다른 파일일 수 있다(`exports`) —
/// 바탕 글 하나와 다른 이름의 코드가 함께 있으면 가리지 못한다
fn entry(dir: &str, targets: &[String], choice: bool, has: &dyn Fn(&str) -> bool) -> Option<(String, bool)> {
    let (only, targets): (Vec<&str>, Vec<&str>) = targets.iter().map(String::as_str).partition(|t| t.starts_with('?'));
    let find = |rel: &str| -> Option<String> {
        let p = norm(&join(dir, rel))?;
        // 앞머리 폴더 안이 아니면(`../x`) 그 꾸러미의 것이 아니다
        if !dir.is_empty() && !p.starts_with(&format!("{dir}/")) {
            return None;
        }
        if has(&p) {
            return Some(p);
        }
        EXTS.iter().map(|e| format!("{p}{e}")).chain(EXTS.iter().map(|e| format!("{p}/index{e}"))).find(|p| has(p))
    };
    // 여럿이면 바탕 글(ts) 하나, 없으면 코드 하나(옆에 적은 css 따위는 뺀다). 그래도 여럿이면 가리지 못한다
    let one = |found: BTreeSet<String>| -> Result<Option<String>, ()> {
        let ends = |exts: &[&str]| -> Vec<&String> { found.iter().filter(|p| exts.iter().any(|e| p.ends_with(e))).collect() };
        match (found.len(), ends(&EXTS[..4]).as_slice(), ends(&EXTS).as_slice()) {
            (0, ..) => Ok(None),
            (1, ..) => Ok(found.iter().next().cloned()),
            (_, [t], all) if !choice || all.iter().all(|p| stem(p) == stem(t)) => Ok(Some((*t).clone())),
            (_, [], [t]) => Ok(Some((*t).clone())),
            _ => Err(()),
        }
    };
    // 선언(`x.d.ts`)은 옆의 코드가 있으면 그것, 없으면 뒤에서 바탕을 찾는다
    let code: BTreeSet<String> = targets.iter().filter_map(|t| find(undeclared(t).unwrap_or(t))).collect();
    if let Some(p) = one(code).ok()? {
        return Some((p, true));
    }
    let source: BTreeSet<String> = targets.iter().filter_map(|t| {
        let t = t.trim_start_matches("./");
        let stem = undeclared(t).or_else(|| [".js", ".mjs", ".cjs", ".jsx"].iter().find_map(|e| t.strip_suffix(e)))?;
        // 떼는 폴더는 몇 겹까지만(`dist/esm/types/x`)
        let bare = |r: &str| r.split_once('/').filter(|(h, _)| BUILT.contains(h)).map(|(_, r)| r.len());
        std::iter::successors(Some(stem), |r| Some(&r[r.len() - bare(r)?..])).take(5).find_map(|rest| find(&join("src", rest)).filter(|p| p.contains("/src/") || p.starts_with("src/")))
    }).collect();
    if let Some(p) = one(source).ok()? {
        // 바탕을 `development` 같은 조건으로 적어 두었으면 짐작이 아니다
        let told = only.iter().any(|t| find(&t[1..]).as_ref() == Some(&p));
        return Some((p, told));
    }
    // 코드도 바탕도 없으면 손으로 적은 선언 파일
    let told: BTreeSet<String> = targets.iter().filter(|t| undeclared(t).is_some()).filter_map(|t| find(t)).collect();
    (told.len() == 1).then(|| told.into_iter().next()).flatten().map(|p| (p, true))
}

/// 폴더와 확장자를 뗀 파일 이름
fn stem(p: &str) -> &str {
    let name = p.rsplit('/').next().unwrap_or(p);
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

/// 선언 파일 이름이면 확장자를 뗀 것
fn undeclared(t: &str) -> Option<&str> {
    [".d.ts", ".d.mts", ".d.cts"].iter().find_map(|e| t.strip_suffix(e))
}

/// 작업 공간의 뿌리 하나가 적은 자리의 꼴들 — 넣는 것과 빼는 것(`!`)
#[derive(Default)]
struct Members {
    put: Globs,
    cut: Globs,
}

#[derive(Default)]
struct Globs {
    /// 별이 없는 것 — 그 폴더 하나
    plain: HashSet<String>,
    stars: Vec<String>,
}

impl Members {
    fn add(&mut self, pats: &[String]) {
        for p in pats {
            let (to, p) = match p.strip_prefix('!') {
                Some(p) => (&mut self.cut, p),
                None => (&mut self.put, p.as_str()),
            };
            let p = p.trim_start_matches("./").trim_end_matches('/').to_string();
            if p.contains('*') {
                to.stars.push(p);
            } else {
                to.plain.insert(p);
            }
        }
    }

    /// rel 폴더를 담는가. 뺀 것이 이긴다. 꼴이 너무 많으면 가리지 않는다
    fn holds(&self, rel: &str) -> bool {
        let parts: Vec<&str> = rel.split('/').collect();
        let hit = |g: &Globs| g.plain.contains(rel) || g.stars.iter().any(|p| glob(&p.split('/').collect::<Vec<_>>(), &parts));
        self.put.stars.len() + self.cut.stars.len() <= STARS && hit(&self.put) && !hit(&self.cut)
    }
}

/// 꾸러미 폴더 dir 가 든 작업 공간의 뿌리 — 가까운 것부터, 그 꼴에 맞는 것. 뿌리 자신도 제 작업 공간에 든다
fn root_of<'a>(roots: &HashMap<String, Members>, dir: &'a str) -> Option<&'a str> {
    let mut d = dir;
    loop {
        if let Some(m) = roots.get(d) {
            let rel = dir[d.len()..].trim_start_matches('/');
            if rel.is_empty() || m.holds(rel) {
                return Some(d);
            }
        }
        if d.is_empty() {
            return None;
        }
        d = dir_of(d);
    }
}

/// 조각들의 꼴 p(`**` 는 몇 조각이든)가 s 와 맞는가. 되돌아가는 자리는 마지막 `**` 하나뿐이다
fn glob(p: &[&str], s: &[&str]) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while j < s.len() {
        if p.get(i) == Some(&"**") {
            i += 1;
            back = Some((i, j));
        } else if p.get(i).is_some_and(|a| segment(a, s[j])) {
            (i, j) = (i + 1, j + 1);
        } else if let Some((pi, sj)) = back {
            back = Some((pi, sj + 1));
            (i, j) = (pi, sj + 1);
        } else {
            return false;
        }
    }
    p[i..].iter().all(|a| *a == "**")
}

/// 한 조각 안의 `*` — 첫 조각은 앞, 마지막 조각은 뒤, 가운데 것은 앞에서부터 차례로 찾는다
fn segment(p: &str, s: &str) -> bool {
    let Some((head, rest)) = p.split_once('*') else { return p == s };
    let Some(mut s) = s.strip_prefix(head) else { return false };
    let (mids, tail) = rest.rsplit_once('*').unwrap_or(("", rest));
    for m in mids.split('*') {
        let Some(i) = s.find(m) else { return false };
        s = &s[i + m.len()..];
    }
    s.ends_with(tail)
}

/// 판 하나 — 세 숫자와 미리 낸 판의 표시(`-beta.1`)
#[derive(Clone, Debug, PartialEq, Eq)]
struct Version([u64; 3], Vec<String>);

impl Ord for Version {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        // 숫자 조각은 숫자로, 글 조각보다 앞이다. 표시가 없는 것이 가장 뒤다
        let key = |s: &String| s.parse::<u64>().map_or((1, 0, s.clone()), |n| (0, n, String::new()));
        let pre = |v: &Version| (v.1.is_empty(), v.1.iter().map(key).collect::<Vec<_>>());
        self.0.cmp(&o.0).then_with(|| pre(self).cmp(&pre(o)))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// 판 글 — 적지 않은 자리(`1.2` · `1.x`)는 뒤에서부터 빈다. (채운 판, 적은 자리 수)
fn version(t: &str) -> Option<(Version, usize)> {
    let t = t.trim_start_matches(['v', '=']).split('+').next()?;
    let (core, pre) = t.split_once('-').map_or((t, ""), |(c, p)| (c, p));
    let mut n = [0; 3];
    let mut told = 0;
    for (i, x) in core.split('.').enumerate() {
        match x {
            "x" | "X" | "*" | "" => break,
            x if i < 3 => n[i] = x.parse().ok()?,
            _ => return None,
        }
        told += 1;
    }
    Some((Version(n, pre.split('.').filter(|p| !p.is_empty()).map(String::from).collect()), told))
}

/// npm 의 판 범위(`^1.2` · `~1` · `>=2 <3` · `1.x || 2.x` · `1.2 - 2`)에 판 v 가 드는가. 범위로 못 읽는 글(꼬리표 · 주소)은 들지 않는다
fn satisfies(want: &str, v: &str) -> bool {
    let Some((v, 3)) = version(v.trim()) else { return false };
    want.split("||").any(|set| within(set, &v) == Some(true))
}

fn within(set: &str, v: &Version) -> Option<bool> {
    let set = match set.split_once(" - ") {
        Some((a, b)) => format!(">={} <={}", a.trim(), b.trim()),
        None => set.to_string(),
    };
    // 기호와 숫자 사이의 빈칸을 붙인다
    let mut parts: Vec<String> = Vec::new();
    for t in set.split_whitespace() {
        match parts.last_mut().filter(|p| p.ends_with(['<', '>', '=', '^', '~'])) {
            Some(p) => p.push_str(t),
            None => parts.push(t.to_string()),
        }
    }
    // 미리 낸 판은 같은 숫자의 미리 낸 판을 적은 범위에만 든다
    let mut named = v.1.is_empty();
    for t in &parts {
        let digits = t.find(|c: char| !matches!(c, '<' | '>' | '=' | '^' | '~')).unwrap_or(t.len());
        let (low, told) = version(&t[digits..])?;
        named |= !low.1.is_empty() && low.0 == v.0;
        // 적은 자리의 끝을 하나 올린 것(`1.2` → 1.3.0)
        let next = |at: usize| Version(std::array::from_fn(|i| if i < at { low.0[i] } else { u64::from(i == at) + if i == at { low.0[i] } else { 0 } }), Vec::new());
        let above = |at: usize| told == 0 || *v < next(at);
        let fits = match &t[..digits] {
            "^" => *v >= low && above(low.0[..told].iter().position(|n| *n > 0).unwrap_or(told.max(1) - 1)),
            "~" | "~>" => *v >= low && above(told.clamp(1, 2) - 1),
            ">=" => *v >= low,
            ">" if told == 3 => *v > low,
            ">" => told > 0 && !above(told - 1),
            "<" => *v < low,
            "<=" if told == 3 => *v <= low,
            "<=" => above(told.max(1) - 1),
            "" | "=" if told == 3 => *v == low,
            "" | "=" => *v >= low && above(told.max(1) - 1),
            _ => return None,
        };
        if !fits {
            return Some(false);
        }
    }
    Some(named)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::Facts;

    fn repo(files: &[(&str, &str)]) -> impl Fn(&str, &str) -> Option<(String, bool)> {
        let facts: Vec<FileFacts> = files.iter().map(|(p, t)| FileFacts { path: p.to_string(), facts: Facts { alias: crate::alias::config_of(p, || Some(t.to_string())), ..Default::default() } }).collect();
        let packs = Packages::build(&facts);
        move |from, s| packs.as_ref()?.path_of(from, s, &|p| facts.iter().any(|f| f.path == p))
    }

    #[test]
    fn a_name_in_the_workspace_is_its_folder() {
        let at = repo(&[
            ("package.json", r#"{ "private": true, "workspaces": ["packages/*", "!packages/old"] }"#),
            ("packages/kit/package.json", r#"{ "name": "@acme/kit", "version": "3.1.0", "exports": { ".": { "types": "./dist/index.d.ts", "import": "./dist/index.mjs", "require": "./dist/index.cjs" }, "./form/*": "./src/form/*.ts", "./pkg": "./package.json", "./off": null } }"#),
            ("packages/kit/src/index.ts", ""),
            ("packages/kit/src/form/input.ts", ""),
            ("packages/kit/src/hidden.ts", ""),
            ("packages/plain/package.json", r#"{ "name": "plain", "version": "1.0.0", "main": "lib/main" }"#),
            ("packages/plain/lib/main.js", ""),
            ("packages/plain/util.js", ""),
            ("packages/old/package.json", r#"{ "name": "old", "main": "index.js" }"#),
            ("packages/old/index.js", ""),
            ("packages/fork/package.json", r#"{ "name": "fork", "dependencies": { "@acme/kit": "^2.0.0", "plain": "workspace:*" } }"#),
            ("packages/events/package.json", r#"{ "name": "events", "main": "index.js" }"#),
            ("packages/events/index.js", ""),
            ("demo/package.json", r#"{ "name": "demo" }"#),
        ]);
        let sure = |p: &str| Some((p.to_string(), true));
        assert_eq!(at("packages/plain/x.ts", "@acme/kit"), Some(("packages/kit/src/index.ts".into(), false)), "빌드한 것의 바탕");
        assert_eq!(at("packages/plain/x.ts", "@acme/kit/form/input"), sure("packages/kit/src/form/input.ts"));
        assert_eq!(at("tool.js", "plain"), sure("packages/plain/lib/main.js"), "뿌리에서도 이름으로 부른다");
        assert_eq!(at("tool.js", "plain/util"), sure("packages/plain/util.js"));
        assert_eq!(at("packages/fork/x.ts", "plain"), sure("packages/plain/lib/main.js"));
        // 밖으로 내지 않은 것 · 막은 것 · 다른 판을 바란 것 · 작업 공간에서 뺀 것 · 작업 공간 밖에서 · Node 의 것 · 저장소에 없는 것
        for (from, s) in [("tool.js", "@acme/kit/src/hidden"), ("tool.js", "@acme/kit/off"), ("packages/fork/x.ts", "@acme/kit"), ("tool.js", "old"), ("demo/x.js", "plain"), ("tool.js", "events"), ("tool.js", "react"), ("tool.js", "./plain")] {
            assert_eq!(at(from, s), None, "{from} {s}");
        }
    }

    #[test]
    fn a_package_knows_its_own_names() {
        let at = repo(&[
            ("package.json", r##"{ "name": "solo", "exports": { ".": "./index.js", "./two": { "import": "./two.mjs", "require": "./two.cjs" } }, "imports": { "#db": { "node": "./src/db.js" }, "#u/*": "./src/u/*.js" } }"##),
            ("index.js", ""),
            ("two.mjs", ""),
            ("two.cjs", ""),
            ("src/db.js", ""),
            ("src/u/text.js", ""),
            ("bare/package.json", r#"{ "name": "bare", "main": "main.js" }"#),
            ("bare/main.js", ""),
        ]);
        assert_eq!(at("test/a.js", "solo"), Some(("index.js".into(), true)));
        assert_eq!(at("test/a.js", "#db"), Some(("src/db.js".into(), true)));
        assert_eq!(at("test/a.js", "#u/text"), Some(("src/u/text.js".into(), true)));
        assert_eq!(at("test/a.js", "solo/two"), None, "조건마다 다른 파일이면 가리지 못한다");
        assert_eq!(at("bare/a.js", "bare"), None, "exports 가 없으면 자기 이름으로 부르지 못한다");
        assert_eq!(at("bare/a.js", "solo"), None);
    }

    #[test]
    fn pnpm_lists_its_packages_in_yaml() {
        let at = repo(&[
            ("pnpm-workspace.yaml", "# 묶음\npackages:\n  - 'libs/**' # 안쪽까지\n  - \"!**/fixtures/**\"\n  - docs\n\ncatalog:\n  - nope\n"),
            ("package.json", r#"{ "name": "root" }"#),
            ("libs/a/deep/package.json", r#"{ "name": "deep", "types": "./index.d.ts", "main": "./index.js" }"#),
            ("libs/a/deep/index.js", ""),
            ("libs/a/deep/index.d.ts", ""),
            ("libs/a/fixtures/x/package.json", r#"{ "name": "fx", "main": "i.js" }"#),
            ("libs/a/fixtures/x/i.js", ""),
            ("libs/b/package.json", r#"{ "name": "twin" }"#),
            ("libs/b/index.ts", ""),
            ("libs/c/package.json", r#"{ "name": "twin" }"#),
            ("libs/c/index.ts", ""),
            ("docs/package.json", r#"{ "name": "docs" }"#),
        ]);
        assert_eq!(at("docs/a.ts", "deep"), Some(("libs/a/deep/index.js".into(), true)));
        assert_eq!(at("docs/a.ts", "fx"), None);
        assert_eq!(at("docs/a.ts", "twin"), None, "이름이 둘이면 가리지 못한다");
    }

    #[test]
    fn an_entry_is_what_node_loads() {
        let at = repo(&[
            ("package.json", r#"{ "private": true, "workspaces": ["packages/*"] }"#),
            ("packages/kit/package.json", r#"{ "name": "kit", "exports": { ".": { "browser": "./src/browser.ts", "default": "./src/index.js" }, "./*.js": "./src/*.js", "./*": "./*", "./native": { "react-native": "./src/native.ts", "default": "./dist/web.js" }, "./dev": { "development": "./src/dev.ts", "default": "./dist/dev.js" }, "./web": { "worker": "./src/native.ts" }, "./split": { "node": "./src/dev.ts", "default": "./src/index.js" }, "./both": { "import": "./src/both.ts", "default": "./dist/both.js" } } }"#),
            ("packages/kit/src/browser.ts", ""),
            ("packages/kit/src/index.js", ""),
            ("packages/kit/src/native.ts", ""),
            ("packages/kit/src/dev.ts", ""),
            ("packages/kit/src/both.ts", ""),
            ("packages/kit/dist/both.js", ""),
            ("packages/kit/src/util.js", ""),
            ("packages/kit/util.js", ""),
            ("packages/old/package.json", r#"{ "name": "old", "main": "main.js" }"#),
            ("packages/old/sub/package.json", r#"{ "main": "../deep/real.js" }"#),
            ("packages/old/sub/index.js", ""),
            ("packages/old/deep/real.js", ""),
            ("packages/old/both.js", ""),
            ("packages/old/both/package.json", r#"{ "main": "x.js" }"#),
            ("packages/old/both/x.js", ""),
            ("packages/app/package.json", r##"{ "name": "app", "imports": { "#lib": "lodash", "#kit": "kit", "#two": { "node": "lodash", "default": "./two.js" } } }"##),
            ("packages/app/lodash.js", ""),
            ("packages/app/two.js", ""),
        ]);
        let sure = |p: &str| Some((p.to_string(), true));
        let app = |s: &str| at("packages/app/a.js", s);
        assert_eq!(app("kit"), sure("packages/kit/src/index.js"), "browser 는 여느 때의 것이 아니다");
        assert_eq!(app("kit/util.js"), sure("packages/kit/src/util.js"), "더 긴 꼴이 먼저다");
        assert_eq!(app("kit/native"), None, "어떤 환경의 것만 저장소에 있으면 모른다");
        assert_eq!(app("kit/dev"), sure("packages/kit/src/dev.ts"), "빌드 전 것을 조건으로 적어 두었다");
        assert_eq!(app("kit/web"), sure("packages/kit/src/native.ts"), "조건이 그것뿐이다");
        assert_eq!(app("kit/split"), None, "조건마다 다른 파일이다");
        assert_eq!(app("kit/both"), sure("packages/kit/src/both.ts"));
        assert_eq!(app("old/sub"), sure("packages/old/deep/real.js"), "폴더의 package.json 이 index 보다 먼저다");
        assert_eq!(app("old/both"), sure("packages/old/both.js"), "파일이 폴더보다 먼저다");
        assert_eq!(app("#lib"), None, "과녁이 꾸러미 이름이다");
        assert_eq!(app("#kit"), sure("packages/kit/src/index.js"));
        assert_eq!(app("#two"), None);
    }

    #[test]
    fn a_dependency_names_its_source() {
        let kit = |want: &str| {
            let app = format!(r#"{{ "name": "app", "dependencies": {{ "kit": "{want}" }}, "peerDependencies": {{ "kit": "^9" }} }}"#);
            let at = repo(&[
                ("package.json", r#"{ "private": true, "workspaces": ["packages/*"] }"#),
                ("packages/kit/package.json", r#"{ "name": "kit", "version": "3.4.0", "main": "index.js" }"#),
                ("packages/kit/index.js", ""),
                ("packages/other/package.json", r#"{ "name": "other", "version": "1.0.0", "main": "index.js" }"#),
                ("packages/other/index.js", ""),
                ("vendor/kit/package.json", r#"{ "name": "kit", "version": "2.0.0", "main": "index.js" }"#),
                ("vendor/kit/index.js", ""),
                ("packages/app/package.json", &app),
            ]);
            at("packages/app/a.js", "kit")
        };
        let to = |p: &str, sure: bool| Some((format!("{p}/index.js"), sure));
        for want in ["^3.1.0", "workspace:*", "workspace:^", "workspace:../kit", "workspace:packages/kit", "*", "file:../kit", "link:../kit/"] {
            assert_eq!(kit(want), to("packages/kit", true), "{want}");
        }
        assert_eq!(kit("catalog:"), to("packages/kit", false));
        assert_eq!(kit("workspace:other@*"), to("packages/other", true));
        assert_eq!(kit("file:../../vendor/kit"), to("vendor/kit", true));
        for want in ["3.0.0", "<3", "^3.9.0", "~3.1.0", "file:./vendor/kit-2.0.0.tgz", "npm:other@1", "github:a/kit", "next"] {
            assert_eq!(kit(want), None, "{want}");
        }
    }

    #[test]
    fn patterns_match_in_linear_time() {
        for (p, s, yes) in [("*", "a", true), ("a*", "abc", true), ("*c", "abc", true), ("a*c", "ac", true), ("ab*ba", "aba", false), ("a*b*c", "axxbyyc", true), ("a*b*c", "axxcyyb", false), ("*-*", "a-b", true), ("a", "ab", false)] {
            assert_eq!(segment(p, s), yes, "{p} {s}");
        }
        let at = |p: &str, s: &str| glob(&p.split('/').collect::<Vec<_>>(), &s.split('/').collect::<Vec<_>>());
        for (p, s, yes) in [("libs/**", "libs/a/b", true), ("**/x", "x", true), ("**/x/**", "a/x/b/c", true), ("**/x/*", "x/y/x/z", true), ("a/**/b/**/c", "a/b/b/c", true), ("a/*", "a/b/c", false), ("a/**", "a", true), ("**/b", "a/c", false)] {
            assert_eq!(at(p, s), yes, "{p} {s}");
        }
        // 다시 나눠 보기를 되풀이하면 끝나지 않는 것들
        assert!(!segment(&("*a".repeat(40) + "b"), &"a".repeat(200)));
        assert!(!at(&("**/".repeat(40) + "zzz"), &["a"; 60].join("/")));
    }

    #[test]
    fn a_huge_table_costs_little() {
        let long = "dist/".repeat(20_000);
        let many = (0..5000).map(|i| format!("\"./dist/t{i}.js\"")).collect::<Vec<_>>().join(",");
        let at = repo(&[
            ("package.json", r#"{ "private": true, "workspaces": ["packages/*"] }"#),
            ("packages/long/package.json", &format!(r#"{{ "name": "long", "main": "{long}x.js" }}"#)),
            ("packages/many/package.json", &format!(r#"{{ "name": "many", "exports": {{ ".": [{many}], "./ok": "./ok.js" }} }}"#)),
            ("packages/many/ok.js", ""),
            ("packages/star/package.json", &format!(r##"{{ "name": "star", "imports": {{ "#*": "./{}" }} }}"##, "*".repeat(2000))),
        ]);
        let start = std::time::Instant::now();
        for _ in 0..200 {
            assert_eq!(at("a.js", "long"), None);
            assert_eq!(at("a.js", "many"), None);
            assert_eq!(at("packages/star/a.js", &format!("#{}", "b".repeat(20_000))), None);
        }
        assert_eq!(at("a.js", "many/ok"), Some(("packages/many/ok.js".into(), true)));
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn the_wanted_version_decides() {
        for (want, version, yes) in [
            ("^4.1.0", "4.0.0-beta.1", false),
            ("^4.0.0-beta.1", "4.0.0-beta.10", true),
            ("^4.0.0-beta.1", "4.1.0-beta.1", false),
            ("^4.0.0-beta.1", "4.0.0", true),
            ("4.0.0-beta.2", "4.0.0-beta.2", true),
            ("^1.2.3", "1.9.0", true),
            ("^1.2.3", "2.0.0", false),
            ("^0.3.1", "0.3.9", true),
            ("^0.3.1", "0.4.0", false),
            ("^0.0.3", "0.0.4", false),
            ("^0", "0.9.0", true),
            ("^0.0", "0.0.7", true),
            ("~3.2", "3.2.9", true),
            ("~3.2", "4.0.0", false),
            ("~1", "1.9.0", true),
            (">=2 <3", "2.5.0", true),
            (">= 2.0.0 < 3", "3.0.0", false),
            (">1.2", "1.2.9", false),
            (">1.2", "1.3.0", true),
            ("<=1.2", "1.2.9", true),
            ("<=1", "2.0.0", false),
            ("1.x || 3.x", "3.4.0", true),
            ("1.x || 3.x", "2.0.0", false),
            ("1.2 - 2", "2.9.0", true),
            ("1.2.0 - 2.1.0", "2.1.1", false),
            ("3.4.0", "3.4.0+build", true),
            ("=3.4", "3.5.0", false),
            ("x", "1.0.0", true),
            ("latest", "1.0.0", false),
            ("^1.0.0", "", false),
        ] {
            assert_eq!(satisfies(want, version), yes, "{want} {version}");
        }
    }
}
