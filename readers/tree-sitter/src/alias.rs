//! 가져오기 별칭 — tsconfig · jsconfig 의 `paths`. `import x from '@/api'` 는 상대 경로가 아니라 이 설정이 정한 자리의 파일이다.
//!
//! 쓴 파일에서 위로 올라가며 처음 만나는 폴더의 설정이 정한다(tsconfig.json, 없으면 jsconfig.json — TypeScript 와 같다). 거기에 별칭이 없으면 더
//! 올라가지 않는다: 위 폴더의 별칭은 그 프로젝트의 것이 아니다. `paths` 는 extends 로 물려받고, 자기 것을 적으면 통째로 갈린다.
//! `references` 로 나눈 설정(tsconfig.app.json …)은 그 설정이 놓인 폴더 안에서 쓴 가져오기에만 보고, 둘이 다른 자리를 가리키면 풀지 않는다
//! (어느 설정이 그 파일을 담는지는 include 를 풀어야 안다).
//!
//! 풀지 않는 것: 열쇠 `*`(꾸러미 이름까지 다 맞는다) · 과녁이 여럿인 열쇠(어느 것이 있는지는 빌드한 뒤에 안다) · `baseUrl` 만으로 적은 맨 이름
//! (꾸러미 이름과 가릴 수 없다) · 꾸러미에서 물려받는 설정(글이 저장소에 없다) · 번들러 설정(식을 돌려야 안다).
//!
//! Rails 의 `config/importmap.rb` 도 이름의 자리를 정한다: `pin "application"` = `app/javascript/application.js`. 적은 파일이 저장소에 있을 때만
//! 푼다 — 같은 꼴로 꾸러미(gem · CDN)의 이름도 적는다.

use crate::resolve::{dir_of, join, norm, FileFacts};
use std::collections::{HashMap, HashSet};

/// 설정 글 하나에서 별칭에 드는 것(경로는 적은 그대로)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub extends: Vec<String>,
    pub references: Vec<String>,
    pub base: Option<String>,
    /// None = 적지 않았다(물려받는다). 과녁이 하나가 아닌 열쇠는 빈 글로 — 맞아도 풀지 않는다
    pub paths: Option<Vec<(String, String)>>,
    pub pins: Vec<Pin>,
    /// package.json · pnpm-workspace.yaml 이면 그 꾸러미(pkgjson.rs)
    pub package: Option<crate::pkgjson::Package>,
}

/// importmap.rb 한 줄
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pin {
    /// `pin "이름", to: "파일"` — to 를 안 적으면 이름.js
    One { name: String, to: String },
    /// `pin_all_from "폴더", under: "앞머리"` — 폴더 안의 파일마다 앞머리/길(under 를 안 적으면 길만)
    All { dir: String, under: String },
}

/// Rails 의 이름표가 놓이는 자리 — 앱의 뿌리는 config 폴더의 위다
const IMPORTMAP: &str = "config/importmap.rb";

/// path 가 이름표이면 그것이 맡는 앱의 뿌리
fn rails_root(path: &str) -> Option<&str> {
    path.strip_suffix(IMPORTMAP).filter(|d| d.is_empty() || d.ends_with('/')).map(|d| d.trim_end_matches('/'))
}

/// path 가 package.json · tsconfig · jsconfig 이거나 그것이 물려받을 만한 글(길에 그 이름이 든 .json)이면 별칭에 드는 것 — 읽는 모든 길(read.rs · fixture.rs)이 Facts.alias 에 담는다
pub(crate) fn config_of(path: &str, src: impl FnOnce() -> Option<String>) -> Option<Box<Config>> {
    if rails_root(path).is_some() {
        return src().map(|s| Config { pins: s.lines().filter_map(pin).collect(), ..Default::default() }).filter(|c| !c.pins.is_empty()).map(Box::new);
    }
    if matches!(path.rsplit('/').next(), Some("package.json" | "pnpm-workspace.yaml")) {
        return crate::pkgjson::package_of(path, src).map(|p| Box::new(Config { package: Some(p), ..Default::default() }));
    }
    (path.ends_with(".json") && (path.contains("tsconfig") || path.contains("jsconfig"))).then(src).flatten().and_then(|s| parse(&s)).map(Box::new)
}

/// 이름표 한 줄. 이름을 글로 적지 않은 줄(변수 · 끼운 식)은 돌려 봐야 알아 None
fn pin(line: &str) -> Option<Pin> {
    let quoted = |s: &str| {
        let s = s.trim_start();
        let q = s.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        s[1..].split_once(q).map(|(t, _)| t.to_string()).filter(|t| !t.is_empty() && !t.contains("#{"))
    };
    let named = |key: &str| line.split_once(key).map(|(_, rest)| quoted(rest));
    let line = line.trim_start();
    let args = |word: &str| line.strip_prefix(word).filter(|r| r.starts_with([' ', '('])).map(|r| r.trim_start_matches([' ', '(']));
    if let Some(name) = args("pin").and_then(quoted) {
        let to = named(" to:").unwrap_or_else(|| Some(format!("{name}.js")))?;
        return Some(Pin::One { name, to });
    }
    let dir = args("pin_all_from").and_then(quoted)?;
    Some(Pin::All { dir, under: named(" under:").unwrap_or_else(|| Some(String::new()))? })
}

fn parse(src: &str) -> Option<Config> {
    let v = jsonc(src)?;
    let text = |v: &serde_json::Value| v.as_str().map(String::from);
    let extends = match &v["extends"] {
        serde_json::Value::Array(a) => a.iter().filter_map(text).collect(),
        one => text(one).into_iter().collect(),
    };
    let references = v["references"].as_array().into_iter().flatten().filter_map(|r| text(&r["path"])).collect();
    let opts = &v["compilerOptions"];
    let paths = opts["paths"].as_object().map(|o| {
        o.iter()
            .map(|(k, to)| {
                let one = to.as_array().filter(|a| a.len() == 1).and_then(|a| text(&a[0]));
                (k.clone(), one.unwrap_or_default())
            })
            .collect()
    });
    let got = Config { extends, references, base: text(&opts["baseUrl"]), paths, pins: Vec::new(), package: None };
    (got != Config::default()).then_some(got)
}

/// JSONC(TypeScript 가 받아 주는 `//` · `/* */` 주석, 끝 쉼표, 앞 BOM)를 JSON 값으로. 글자 안의 것은 그대로. 못 읽으면 None
fn jsonc(text: &str) -> Option<serde_json::Value> {
    let mut plain = String::with_capacity(text.len());
    let mut it = text.strip_prefix('\u{FEFF}').unwrap_or(text).chars().peekable();
    let mut comma: Option<usize> = None; // 마지막 쉼표의 자리 — 그 뒤로 빈칸뿐인 채 닫는 괄호가 오면 지운다
    while let Some(c) = it.next() {
        match (c, it.peek()) {
            ('"', _) => {
                plain.push(c);
                while let Some(s) = it.next() {
                    plain.push(s);
                    match s {
                        '\\' => plain.extend(it.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            ('/', Some('/')) => {
                while it.next_if(|n| *n != '\n').is_some() {}
                continue;
            }
            ('/', Some('*')) => {
                it.next();
                let mut prev = ' ';
                for n in it.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
                continue;
            }
            _ => {
                if let (true, Some(at)) = (matches!(c, '}' | ']'), comma) {
                    plain.replace_range(at..=at, " ");
                }
                plain.push(c);
            }
        }
        comma = if c == ',' { Some(plain.len() - 1) } else { comma.filter(|_| c.is_whitespace()) };
    }
    serde_json::from_str(&plain).ok()
}

/// 설정 하나가 정한 별칭 — 놓인 폴더와 (열쇠, 저장소 기준 과녁 — 풀지 않는 열쇠는 None)
#[derive(Clone, Debug, PartialEq, Eq)]
struct Map {
    at: String,
    keys: Vec<(String, Option<String>)>,
}

impl Map {
    /// 글 s 에 맞는 열쇠의 과녁 — 꼭 같은 열쇠 먼저, 다음은 별 앞이 긴 열쇠(TypeScript 규칙). 맞는 열쇠가 없으면 None, 맞지만 풀지 않으면 Some(None)
    fn find(&self, s: &str) -> Option<Option<String>> {
        let mut best: Option<(usize, Option<String>)> = None;
        for (key, to) in &self.keys {
            let Some((head, tail)) = key.split_once('*') else {
                if key == s {
                    return Some(to.clone());
                }
                continue;
            };
            let Some(mid) = s.strip_prefix(head).and_then(|r| r.strip_suffix(tail)) else { continue };
            if best.as_ref().is_none_or(|(n, _)| head.len() > *n) {
                best = Some((head.len(), to.as_ref().map(|t| t.replacen('*', mid, 1))));
            }
        }
        best.map(|(_, to)| to)
    }
}

/// 저장소의 별칭 — 설정이 놓인 폴더 → 그 폴더가 맡는 별칭들
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Aliases {
    dirs: HashMap<String, Vec<Map>>,
}

/// extends · references 를 따라가는 깊이의 윗선(서로 도는 설정)
const DEEP: usize = 20;

impl Aliases {
    /// 별칭을 적은 설정이 하나도 없으면 None
    pub(crate) fn build(files: &[FileFacts]) -> Option<Aliases> {
        let configs: HashMap<&str, &Config> = files.iter().filter_map(|f| Some((f.path.as_str(), f.facts.alias.as_deref()?))).collect();
        if !configs.values().any(|c| c.paths.is_some() || !c.pins.is_empty()) {
            return None;
        }
        // 별칭에 드는 것이 없는 설정(Facts.alias 가 없다)도 거기서 멈추게 하는 설정이다
        let mut dirs: HashMap<String, Vec<Map>> = HashMap::new();
        for name in ["tsconfig.json", "jsconfig.json"] {
            for f in files.iter().filter(|f| !f.facts.unread && f.path.rsplit('/').next() == Some(name)) {
                dirs.entry(dir_of(&f.path).to_string()).or_insert_with(|| {
                    let mut out = Vec::new();
                    gather(&configs, &f.path, 0, &mut out);
                    out
                });
            }
        }
        for (path, c) in configs.iter().filter(|(_, c)| !c.pins.is_empty()) {
            let Some(at) = rails_root(path) else { continue };
            dirs.entry(at.to_string()).or_default().push(Map { at: at.to_string(), keys: pinned(at, &c.pins, files) });
        }
        Some(Aliases { dirs })
    }

    /// from 에서 적은 맨 이름 s 가 가리키는 저장소 기준 경로(확장자는 적은 대로). 별칭이 아니거나 가릴 수 없으면 None
    pub(crate) fn path_of(&self, from: &str, s: &str) -> Option<String> {
        if s.starts_with(['.', '/']) {
            return None;
        }
        let mut dir = dir_of(from);
        let maps = loop {
            if let Some(m) = self.dirs.get(dir) {
                break m;
            }
            if dir.is_empty() {
                return None;
            }
            dir = dir_of(dir);
        };
        let mut hits = maps.iter().filter(|m| m.at.is_empty() || from.strip_prefix(m.at.as_str()).is_some_and(|r| r.starts_with('/'))).filter_map(|m| m.find(s));
        let first = hits.next()??;
        hits.all(|h| h.as_ref() == Some(&first)).then_some(first)
    }
}

/// 뿌리 at 의 이름표가 저장소 안 파일에 붙인 이름. 같은 이름을 두 번 적으면 뒤의 것(Rails 와 같다)
fn pinned(at: &str, pins: &[Pin], files: &[FileFacts]) -> Vec<(String, Option<String>)> {
    let known: HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let mut keys = Vec::new();
    for p in pins.iter().rev() {
        match p {
            Pin::One { name, to } => {
                // Rails 가 파일을 찾는 폴더들 — 적은 차례가 곧 이기는 차례
                let place = ["app/javascript", "vendor/javascript", "app/assets/javascripts", "lib/assets/javascripts", "vendor/assets/javascripts"].iter().filter_map(|d| norm(&join(&join(at, d), to))).find(|p| known.contains(p.as_str()));
                keys.extend(place.map(|p| (name.clone(), Some(p))));
            }
            Pin::All { dir, under } => {
                let Some(dir) = norm(&join(at, dir)) else { continue };
                for f in files {
                    let Some(rel) = f.path.strip_prefix(dir.as_str()).and_then(|r| r.strip_prefix('/')?.strip_suffix(".js")) else { continue };
                    let rel = if rel == "index" { "" } else { rel.strip_suffix("/index").unwrap_or(rel) };
                    let name = join(under, rel);
                    keys.push((name.trim_matches('/').to_string(), Some(f.path.clone())));
                }
            }
        }
    }
    keys
}

/// 설정 path 와 그것이 references 로 가리키는 설정들의 별칭을 모은다
fn gather(configs: &HashMap<&str, &Config>, path: &str, depth: usize, out: &mut Vec<Map>) {
    let Some(c) = configs.get(path).filter(|_| depth < DEEP) else { return };
    let at = dir_of(path);
    if let Some((dir, paths)) = inherited(configs, path, 0, &|c| c.paths.as_ref()) {
        // 과녁은 baseUrl(적은 설정의 폴더 기준)에서, 없으면 paths 를 적은 설정의 폴더에서
        let base = inherited(configs, path, 0, &|c| c.base.as_ref()).map_or(dir.clone(), |(d, b)| place(&d, at, b).unwrap_or(d));
        let keys = paths.iter().filter(|(k, _)| k != "*").map(|(k, to)| (k.clone(), Some(to).filter(|t| !t.is_empty()).and_then(|t| place(&base, at, code_of(t))))).collect();
        let map = Map { at: at.to_string(), keys };
        if !out.contains(&map) {
            out.push(map);
        }
    }
    for r in &c.references {
        let Some(to) = place(at, at, r) else { continue };
        let to = if configs.contains_key(to.as_str()) { to } else { join(&to, "tsconfig.json") };
        gather(configs, &to, depth + 1, out);
    }
}

/// 설정 path 가 스스로 적었거나 물려받은 것과 그것을 적은 설정의 폴더(extends 가 여럿이면 뒤의 것이 이긴다)
fn inherited<'c, T>(configs: &HashMap<&str, &'c Config>, path: &str, depth: usize, pick: &dyn Fn(&'c Config) -> Option<T>) -> Option<(String, T)> {
    let c = *configs.get(path).filter(|_| depth < DEEP)?;
    if let Some(v) = pick(c) {
        return Some((dir_of(path).to_string(), v));
    }
    c.extends.iter().rev().filter(|e| e.starts_with('.')).find_map(|e| {
        let to = norm(&join(dir_of(path), e))?;
        let to = if to.ends_with(".json") { to } else { format!("{to}.json") };
        inherited(configs, &to, depth + 1, pick)
    })
}

/// 과녁을 선언(`x.d.ts`)으로 적었으면 확장자를 뗀다 — 돌 때 불리는 것은 옆의 코드(x.js)다. 코드가 없으면 확장자를 붙여 보는 차례에서 .d.ts 가 다시 맞는다
fn code_of(to: &str) -> &str {
    to.strip_suffix(".d.ts").unwrap_or(to)
}

/// 폴더 dir 에서 적은 경로 p → 저장소 기준. `${configDir}` 는 읽기 시작한 설정의 폴더(own)다. 저장소 밖이거나 절대 경로면 None
fn place(dir: &str, own: &str, p: &str) -> Option<String> {
    match p.strip_prefix("${configDir}") {
        Some(rest) => norm(&join(own, rest.trim_start_matches('/'))),
        None if p.starts_with('/') => None,
        None => norm(&join(dir, p)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extract::Facts;

    fn repo(files: &[(&str, &str)]) -> Option<Aliases> {
        let facts: Vec<FileFacts> = files.iter().map(|(p, t)| FileFacts { path: p.to_string(), facts: Facts { alias: config_of(p, || Some(t.to_string())), ..Default::default() } }).collect();
        Aliases::build(&facts)
    }

    #[test]
    fn the_nearest_config_names_the_place() {
        let a = repo(&[
            ("tsconfig.json", "{ /* 뿌리 */ \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"], \"@/api/*\": [\"./gen/api/*\"], \"conf\": [\"./conf/index.ts\"], \"two/*\": [\"a/*\", \"b/*\"], \"*\": [\"./types/*\"], }, }, // 끝 쉼표\n}"),
            ("web/tsconfig.json", "{ \"files\": [], \"references\": [{ \"path\": \"./tsconfig.app.json\" }, { \"path\": \"./tsconfig.node.json\" }] }"),
            ("web/tsconfig.app.json", "{ \"extends\": [\"@vue/tsconfig/tsconfig.dom.json\", \"../tsconfig.base\"] }"),
            ("web/tsconfig.node.json", "{ \"compilerOptions\": { \"paths\": { \"~cfg/*\": [\"${configDir}/cfg/*\"] } } }"),
            ("tsconfig.base.json", "{ \"compilerOptions\": { \"baseUrl\": \"./web\", \"paths\": { \"@/*\": [\"src/*\"] } } }"),
            ("old/jsconfig.json", "{ \"compilerOptions\": { \"baseUrl\": \".\", \"paths\": { \"~/*\": [\"lib/*\"] } } }"),
            ("plain/tsconfig.json", "{ \"compilerOptions\": { \"strict\": true } }"),
        ])
        .unwrap();
        let at = |from: &str, s: &str| a.path_of(from, s);
        assert_eq!(at("src/a.vue", "@/x.vue").as_deref(), Some("src/x.vue"));
        assert_eq!(at("src/a.vue", "@/api/user").as_deref(), Some("gen/api/user"), "별 앞이 긴 열쇠가 먼저");
        assert_eq!(at("src/a.vue", "conf").as_deref(), Some("conf/index.ts"));
        assert_eq!(at("web/src/a.vue", "@/x").as_deref(), Some("web/src/x"), "references → extends → baseUrl");
        assert_eq!(at("web/src/a.vue", "~cfg/x").as_deref(), Some("web/cfg/x"));
        assert_eq!(at("old/src/a.js", "~/x").as_deref(), Some("old/lib/x"));
        // 별칭이 아니다: 상대 경로 · 꾸러미(열쇠 `*` 는 보지 않는다) · 과녁이 둘 · 가까운 설정에 별칭이 없다
        for (from, s) in [("src/a.vue", "./x"), ("src/a.vue", "vue"), ("src/a.vue", "two/x"), ("plain/a.vue", "@/x"), ("old/a.js", "@/x")] {
            assert_eq!(at(from, s), None, "{from} {s}");
        }
    }

    #[test]
    fn a_rails_import_map_names_its_files() {
        let a = repo(&[
            (
                "shop/config/importmap.rb",
                "# pin \"off\"\npin \"application\", preload: true\npin 'cart', to: 'shop/cart_page.js'\npin(\"md5\") # @2.3.0\npin \"react\", to: \"https://ga.jspm.io/react.js\"\npin \"@hotwired/stimulus\", to: \"stimulus.min.js\"\npin_all_from \"app/javascript/controllers\", under: \"controllers\"\npin_all_from File.expand_path(\"x\")\npin name, to: \"cart.js\"\n",
            ),
            ("shop/app/javascript/application.js", ""),
            ("shop/app/javascript/shop/cart_page.js", ""),
            ("shop/vendor/javascript/md5.js", ""),
            ("shop/app/javascript/off.js", ""),
            ("shop/app/javascript/controllers/index.js", ""),
            ("shop/app/javascript/controllers/admin/menu_controller.js", ""),
        ])
        .unwrap();
        let at = |s: &str| a.path_of("shop/app/javascript/application.js", s);
        assert_eq!(at("application").as_deref(), Some("shop/app/javascript/application.js"));
        assert_eq!(at("cart").as_deref(), Some("shop/app/javascript/shop/cart_page.js"));
        assert_eq!(at("md5").as_deref(), Some("shop/vendor/javascript/md5.js"));
        assert_eq!(at("controllers").as_deref(), Some("shop/app/javascript/controllers/index.js"));
        assert_eq!(at("controllers/admin/menu_controller").as_deref(), Some("shop/app/javascript/controllers/admin/menu_controller.js"));
        // 저장소에 없는 것(gem · CDN) · 주석 · 이름을 글로 적지 않은 줄 · 이름표에 없는 것
        for s in ["react", "@hotwired/stimulus", "off", "name", "shop/cart_page"] {
            assert_eq!(at(s), None, "{s}");
        }
        assert_eq!(a.path_of("other/x.js", "application"), None, "이름표는 그 앱의 것이다");
        assert!(repo(&[("config/importmap.rb", "# 비었다\n")]).is_none());
    }

    #[test]
    fn projects_that_disagree_leave_the_name_alone() {
        let refs = "{ \"references\": [{ \"path\": \"./tsconfig.a.json\" }, { \"path\": \"./tsconfig.b.json\" }, { \"path\": \"./pkg\" }] }";
        let map = |to: &str| format!("{{ \"compilerOptions\": {{ \"paths\": {{ \"@/*\": [\"{to}/*\"], \"#/*\": [\"lib/*\"] }} }} }}");
        let a = repo(&[("tsconfig.json", refs), ("tsconfig.a.json", &map("one")), ("tsconfig.b.json", &map("two")), ("pkg/tsconfig.json", &map("three"))]).unwrap();
        assert_eq!(a.path_of("x.vue", "@/y"), None);
        assert_eq!(a.path_of("x.vue", "#/y").as_deref(), Some("lib/y"), "pkg 의 별칭은 pkg 안에서만");
        assert_eq!(a.path_of("pkg/x.vue", "#/y").as_deref(), Some("pkg/lib/y"));
        // 선언으로 적은 과녁은 확장자를 뗀다 — 옆의 코드가 먼저 맞게
        let told = repo(&[("tsconfig.json", "{ \"compilerOptions\": { \"paths\": { \"kit\": [\"src/index.d.ts\"] } } }")]).unwrap();
        assert_eq!(told.path_of("a.vue", "kit").as_deref(), Some("src/index"));
        // 서로 물려받아도 멈춘다 · 별칭이 없으면 아무것도 만들지 않는다
        assert!(repo(&[("tsconfig.json", "{ \"extends\": \"./tsconfig.x.json\" }"), ("tsconfig.x.json", "{ \"extends\": \"./tsconfig.json\" }")]).is_none());
        assert!(repo(&[("tsconfig.json", "{ \"compilerOptions\": { \"baseUrl\": \".\" } }")]).is_none());
    }
}
