//! 낯선 저장소의 첫 흐름 규칙 — 자동 초안(폴더 = 원, 부르는 방향 = 층) · AI 에게 줄 요약 · 규칙 검사.
//!   code-lanesd draft <저장소> <캐시 폴더> [--out <규칙 파일>]   요약과 다듬기 안내를 찍고, --out 에 {"<저장소>": {"flow": …}} 를 쓴다
//!   code-lanesd check <저장소> <캐시 폴더> <규칙 파일>  고칠 것을 찍는다(있으면 종료값 1)
//! 단계의 뜻 · 차례는 기계가 못 정한다(부르는 방향만 안다) — 자동 초안은 첫 그림이고, 다듬기는 AI · 사람이 한다.

use crate::i18n::{self, tr, trf, Lang};
use crate::links::CodePair;
use indexmap::IndexMap;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// 원 하나에 담는 파일 수 — 넘으면 아래 폴더로 쪼갠다(원 수 상한 안에서, 큰 원부터).
pub(crate) const MAX_NODE_FILES: usize = 30;
/// 첫 그림의 원 수 상한 — 맨 위 폴더가 이보다 많으면 맨 위 폴더 수만큼.
const TARGET_NODES: usize = 28;
/// 큰 저장소의 원 수 상한 — 파일이 BUDGET_FROM 의 두 배가 될 때마다 BUDGET_STEP 개씩 늘어 이것까지.
const MOST_NODES: usize = 48;
const BUDGET_FROM: f64 = 2000.0;
const BUDGET_STEP: f64 = 8.0;
/// 코드 원에 안 걸린, 읽지 않는 파일이 앉는 원의 키(폴더 이름과 겹치지 않게 '+' 로 시작). 원 수 상한 밖의 하나다.
const UNREAD_NODE: &str = "+unread";
/// 흐름에서 뺀 파일(SKIP_RE)이 앉는 '흐름 밖' 원 (키 · 이름표 · 고르는 틀 · 까닭). 앞에서부터 처음 맞는 것이고, 틀이 빈 것은 나머지 전부.
/// 층 · 선 · 원 상한에는 들지 않는다 — 파일을 볼 자리만 낸다.
pub(crate) const ASIDE: [(&str, &str, &str, &str); 5] = [
    ("+vendor", "받은 것", r"(?:^|/)(?:node_modules|vendor)/", "밖에서 받아 둔 파일이라 흐름에서 뺐다"), // i18n:data
    ("+output", "빌드 폴더", r"(?:^|/)(?:dist|build|target)/", "build · dist · target 폴더라 흐름에서 뺐다"), // i18n:data
    ("+build", "빌드 선언", ASIDE_BUILD_RE, "빌드 도구가 읽는 선언이라 흐름에서 뺐다"), // i18n:data
    ("+scripts", "도구 · 문서 코드", SCRIPTS_RE, "코드가 부르지 않는 scripts · docs 폴더라 흐름에서 뺐다"), // i18n:data
    ("+tests", "시험", "", "시험 · 시험 자료라 흐름에서 뺐다"), // i18n:data
];
const MAX_STAGES: usize = 6;
/// 한 단계(열)에 그리는 원 수 — 넘으면 같은 윗폴더의 원을 더 접는다(한눈에 읽히는 수).
const COLUMN_MAX: usize = 8;
/// 두 원의 부름이 한쪽이 다른 쪽의 KNOT 분의 1 보다 적으면 그 적은 쪽은 방향이 있다고 보지 않는다(얽힘 판정).
const KNOT: usize = 10;
/// 단계를 하나 더 건너뛰는 선이 잃는 몫 — 크면 이웃 단계끼리 모이고, 작으면 부르는 방향만 따른다.
const SKIP_COST: f64 = 0.15;
/// 같은 폴더 아래에서 아무도 안 부르고 부르는 곳이 똑같은 형제 원이 이만큼 모이면 한 원으로 묶는다.
const SAME_ENTRIES: usize = 5;
/// HTTP 를 받는 파일이 이보다 큰 원에 묻혀 있으면 그 모듈(빌드 선언이 있는 가장 가까운 폴더)을 따로 원으로 — ENTRY_EXTRA 개까지 원 수 상한을 넘긴다.
const ENTRY_BURIED: usize = 10 * MAX_NODE_FILES;
const ENTRY_EXTRA: usize = 4;
/// 파일이 한 폴더에 평평하게 놓여 저장소 부름의 이만큼 분의 1 이상이 원 하나 안에 묻히면, 그 폴더의 파일을 따로 원으로 꺼낸다.
const FLAT_SHARE: usize = 3;
/// 그렇게 꺼내는 파일 원 수 — 많이 이어진 파일부터(저장소 전체에서).
const FLAT_FILES: usize = 14;
/// 여러 층이 함께 쓰는 바탕 — 부르는 쪽이 이만큼 서로 다른 층에 걸친 원.
const BASE_STAGES: usize = 3;
/// 바탕을 빼고도 남아야 하는 흐름 선 수 — 모자라면 바탕을 따로 빼지 않는다(흐름이 비지 않게).
const BASE_KEEP: usize = 2;
/// 폴더 이름 → 구실 말 — 널리 쓰는 이름만(근거는 이름뿐이라 단계 설명에 '이름으로 짐작' 이라고 적는다). 한 층 파일의 절반 넘게가 한 구실이어야 그 말을 쓴다.
/// internal(Go 에서는 밖에서 못 가져감) · service(s) 는 하는 일을 말해 주지 않아 넣지 않는다.
pub(crate) const ROLES: [(&str, &[&str]); 12] = [ // i18n:data — 구실 말은 화면(web/app.js 의 DRAFT 표)과 명령줄(cli.rs Local::role)이 옮긴다
    ("명령줄", &["cmd", "cmds", "cli", "bin", "command", "commands"]), // i18n:data
    ("요청 받기", &["api", "apis", "route", "routes", "router", "routers", "controller", "controllers", "handler", "handlers", "endpoint", "endpoints", "rest", "rpc", "restapi", "webapi", "jaxrs"]), // i18n:data
    ("화면", &["ui", "gui", "view", "views", "page", "pages", "component", "components", "widget", "widgets", "template", "templates", "theme", "themes", "skin", "skins", "layout", "layouts"]), // i18n:data
    ("도메인", &["domain", "business", "usecase", "usecases", "bll"]), // i18n:data
    ("핵심", &["core"]), // i18n:data
    ("자료", &["db", "dal", "dao", "store", "storage", "repo", "repository", "repositories", "model", "models", "entity", "entities", "schema", "schemas", "migration", "migrations", "database"]), // i18n:data
    ("확장", &["plugin", "plugins", "ext", "extend", "extension", "extensions", "addon", "addons", "contrib"]), // i18n:data
    ("관리", &["admin", "adm", "manage", "management", "backoffice"]), // i18n:data
    ("설정", &["config", "configs", "conf", "setting", "settings"]), // i18n:data
    ("공용", &["util", "utils", "utility", "utilities", "helper", "helpers", "common", "shared", "lib", "libs", "support", "jsutils"]), // i18n:data
    ("예제", &["example", "examples", "sample", "samples", "demo", "demos"]), // i18n:data
    ("스크립트", &["script", "scripts"]), // i18n:data
];
/// 꾸러미(빌드 선언이 든 폴더) 판정용 선언 — 흐름 밖 규칙(BUILD_RE)과 따로 둔다(그쪽은 바꾸지 않는다)
const PACKAGE_RE: &str = r"(?:^|/)(?:pom\.xml|build\.gradle(?:\.kts)?|build\.sbt|package\.json|Cargo\.toml|go\.mod|composer\.json|pyproject\.toml|setup\.py|mix\.exs|Gemfile|Package\.swift|pubspec\.yaml|[^/]+\.csproj)$";
/// 꾸러미 선언이라도 이 폴더 안의 것은 꾸러미로 치지 않는다(시험 자료 · 받아 둔 것 · 빌드 산출물)
const PACKAGE_SKIP_RE: &str = r"(?:^|/)(?:tests?|__tests__|testdata|fixtures|node_modules|vendor|dist|build|target)/";
/// 꾸러미마다 층을 세고 이어 붙일 때 단계 수 상한 — 이를 넘기면 옛 배치를 그대로 쓴다
const BAND_STAGES: usize = 7;
/// 두 꾸러미 사이 부름이 한쪽이 다른 쪽의 이만큼 배를 넘어야 앞뒤가 있다고 본다
const BAND_DOMINANT: usize = 3;
/// 꾸러미 안에서 단계를 합칠 때 HTTP 선을 잃는 값 — 어떤 부름 무게보다 크다
const HTTP_COST: usize = 1 << 40;
/// 꾸러미를 이어 붙인 뒤 그려지는 선의 무게(접은 뒤에는 남은 원 수도)가 옛 배치의 이 몫(분자/분모) 아래로 줄면 옛 배치를 쓴다
const BAND_KEEP_NUM: usize = 9;
const BAND_KEEP_DEN: usize = 10;
/// 화면 글 파일 확장자 — 꾸러미 파일의 4분의 1 이상이면 화면 쪽 꾸러미
const SCREEN_EXTS: [&str; 5] = ["tsx", "jsx", "vue", "svelte", "astro"];
const BASE_WHY: &str = "여러 층이 함께 쓰는 바탕이라 흐름에서 뺐다 (자동 초안)"; // i18n:data — 서버 자료의 글, 화면(web/app.js)이 옮긴다
const BASE_ONLY_WHY: &str = "흐름에 이어진 부름이 바탕 원과만 오간다 (자동 초안)"; // i18n:data
/// 자리 없는 파일이 이 몫을 넘으면 검사 실패.
const UNPLACED_OK: f64 = 0.05;
const TOP: usize = 15;
const SKIP_RE: &str = r"(?:^|/)(?:[Tt]ests?|__tests__|testdata|fixtures|node_modules|vendor|dist|build|target)/|(?:^|/)test_[^/]*\.py$|_test\.(?:go|py)$|\.(?:test|spec)\.[jt]sx?$|_spec\.(?:rb|cr|lua)$|(?:^|/)spec/(?:.*/)?(?:spec_)?helper\.(?:rb|cr|lua)$|[a-z0-9]Tests?\.(?:swift|java|kt|cs|scala)$|(?:^|/)\.[^/]+\.(?:ya?ml|json|toml)$|(?:^|/)(?:pom\.xml|(?:settings|build)\.gradle(?:\.kts)?|build\.sbt|package\.json|tsconfig[^/]*\.json|Cargo\.toml|go\.mod|composer\.json|CMakeLists\.txt|(?:vite|vitest|webpack|rollup|babel|jest|postcss|tailwind|eslint)[^/]*\.config\.[cm]?[jt]s)$";
/// 빌드 도구가 읽는 선언 · 설정 — 그 안의 `module` · 의존 줄 · 개발 서버 중계는 실행 흐름이 아니다
pub(crate) const BUILD_RE: &str = r"(?:^|/)(?:pom\.xml|(?:settings|build)\.gradle(?:\.kts)?|build\.sbt|package\.json|tsconfig[^/]*\.json|Cargo\.toml|go\.mod|composer\.json|CMakeLists\.txt|(?:vite|vitest|webpack|rollup|babel|jest|postcss|tailwind|eslint)[^/]*\.config\.[cm]?[jt]s)$";
/// '빌드 선언' 원에 앉는 것 — 선언(BUILD_RE)과 점으로 시작하는 도구 설정(`.rubocop.yml` …). 설정에 적힌 길은 부름이 아니다
const ASIDE_BUILD_RE: &str = r"(?:^|/)\.[^/]+\.(?:ya?ml|json|toml)$|(?:^|/)(?:pom\.xml|(?:settings|build)\.gradle(?:\.kts)?|build\.sbt|package\.json|tsconfig[^/]*\.json|Cargo\.toml|go\.mod|composer\.json|CMakeLists\.txt|(?:vite|vitest|webpack|rollup|babel|jest|postcss|tailwind|eslint)[^/]*\.config\.[cm]?[jt]s)$";
/// 맨 위의 도구 스크립트 · 문서 폴더(`tool_scripts` 가 참일 때만 뺀다)
const SCRIPTS_RE: &str = r"^(?:scripts|docs)/";
/// 시험 · 개발에만 쓰는 코드의 자리 — 시험 폴더 밖에 둔 시험 도구(`internal/testkit/`) · 흉내 구현(`fake_store.go`)까지
const TEST_CODE_RE: &str = r"(?i)(?:^|/)(?:tests?|__tests__|testing|test[-_]?(?:kit|utils?|support|helpers?|data|fixtures?)|__mocks__|mocks?|fakes?|stubs?|fixtures?|dev|dev[-_]?tools?)/|(?:^|/)(?:mock|fake|stub)s?_[^/]*$|_(?:mock|fake|stub)s?\.[a-z]+$";
/// 거기에 본보기 · 재기 · 도구 묶음(`tools_gen/`)과, 맨 위에 있을 때만 도구인 폴더 — 안쪽의 `tools/` 는 제품 코드일 때가 많다
const DEV_CODE_RE: &str = r"(?i)(?:^|/)(?:examples?|samples?|demos?|bench(?:es|marks?|marking)?|e2e|tools?[-_][^/]+)/|^(?:tools?|scripts?|docs?|hack|contrib|misc|ci)/";
pub(crate) const AUTO: &str = "(자동 초안)"; // i18n:data — 규칙 파일(지도 자료)의 글 끝에 붙는 표시. 화면(web/app.js)이 영어로 옮긴다

pub(crate) fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

pub(crate) fn arr(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// 원 = (폴더("" = 맨 위, 묶음이면 묶음 id), 그 원의 파일).
type Node<'a> = (String, Vec<&'a str>);
/// 묶음 id → 묶은 폴더(파일 많은 차례).
type Merged = BTreeMap<String, Vec<String>>;

/// 묶은 원의 이름 — 둘이면 둘 다, 셋부터는 파일이 가장 많은 폴더 + "외 N"(`rating 외 9`). 원 칸이 좁아 이름이 길면 여러 줄로 꺾인다.
/// 묶은 폴더 전부는 원의 자리(prefixes) · 원 찾기 · 옆 칸에 남는다.
fn group_label(members: &[String]) -> String {
    match members {
        [a, b] => format!("{a} · {b}"),
        [a, rest @ ..] => format!("{a} 외 {}", rest.len()), // i18n:data — 원 이름표(화면이 옮김)
        [] => String::new(),
    }
}

/// 맨 위 폴더가 원 수 상한보다 많을 때 묶는다(맨 위 파일 원은 묶지 않는다).
/// 부르는 원 · 불리는 원이 똑같은 폴더끼리를 한 원으로 — 선이 적은 묶음부터라서 선이 하나도 없는 폴더끼리가 맨 먼저다.
/// 똑같은 이웃이 더 없으면 이웃이 가장 많이 겹치는 둘(같으면 선 · 파일이 적은 둘)을 묶는다. 상한 안이 되면 멈춘다.
/// 돌려주는 것 = 묶은 원 id(폴더를 '+' 로 이음) → 묶은 폴더(파일 많은 차례).
fn merge_top(nodes: &mut Vec<Node<'_>>, pairs: &[CodePair]) -> Merged {
    let n = nodes.len();
    let at: HashMap<&str, usize> = nodes.iter().enumerate().flat_map(|(i, (_, fs))| fs.iter().map(move |f| (*f, i))).collect();
    // 맨 위 폴더 사이 무게 — 둘 다 원에 든 파일(시험 · 생성물은 뺌)의 (쓴 파일, 받는 파일, 줄)
    let mut weight = vec![vec![0usize; n]; n];
    for (a, b, _) in pairs.iter().collect::<BTreeSet<_>>() {
        if let (Some(&x), Some(&y)) = (at.get(a.as_str()), at.get(b.as_str())) {
            if x != y {
                weight[x][y] += 1;
            }
        }
    }
    let mut owner: Vec<usize> = (0..n).collect(); // 폴더 → 묶음(묶음 번호 = 그 묶음의 첫 폴더)
    let size = |g: &[usize]| g.iter().map(|i| nodes[*i].1.len()).sum::<usize>();
    loop {
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, g) in owner.iter().enumerate() {
            groups.entry(*g).or_default().push(i);
        }
        if groups.len() <= TARGET_NODES {
            break;
        }
        // 묶음마다 (부르는 묶음, 불리는 묶음, 경계를 넘는 선 수)
        let mut side: BTreeMap<usize, (BTreeSet<usize>, BTreeSet<usize>, usize)> = BTreeMap::new();
        for (x, row) in weight.iter().enumerate() {
            for (y, w) in row.iter().enumerate().filter(|(y, w)| **w > 0 && owner[x] != owner[*y]) {
                let (gx, gy) = (owner[x], owner[y]);
                let e = side.entry(gx).or_default();
                e.0.insert(gy);
                e.2 += w;
                let e = side.entry(gy).or_default();
                e.1.insert(gx);
                e.2 += w;
            }
        }
        let empty = (BTreeSet::new(), BTreeSet::new(), 0);
        let free: Vec<usize> = groups.keys().copied().filter(|g| !nodes[*g].0.is_empty()).collect();
        let mut same: BTreeMap<(&BTreeSet<usize>, &BTreeSet<usize>), Vec<usize>> = BTreeMap::new();
        for g in &free {
            let (o, i, _) = side.get(g).unwrap_or(&empty);
            same.entry((o, i)).or_default().push(*g);
        }
        let lines = |gs: &[usize]| gs.iter().map(|g| side.get(g).map_or(0, |x| x.2)).sum::<usize>();
        let files = |gs: &[usize]| gs.iter().map(|g| size(&groups[g])).sum::<usize>();
        let pick: Vec<usize> = match same.into_values().filter(|gs| gs.len() > 1).min_by_key(|gs| (lines(gs), files(gs), gs[0])) {
            Some(gs) => gs,
            None => {
                // 이웃 겹침 = 같은 쪽 같은 이웃 수 / 모든 이웃 수 — 나눗셈 없이 견준다
                // (같은 이웃 수, 모든 이웃 수) · (선, 파일, 앞 묶음, 뒤 묶음)
                type Score = ((usize, usize), (usize, usize, usize, usize));
                let mut best: Option<Score> = None;
                for (k, a) in free.iter().enumerate() {
                    for b in &free[k + 1..] {
                        let ((oa, ia, _), (ob, ib, _)) = (side.get(a).unwrap_or(&empty), side.get(b).unwrap_or(&empty));
                        let shared = oa.intersection(ob).count() + ia.intersection(ib).count();
                        let all = oa.union(ob).count() + ia.union(ib).count();
                        let key = (lines(&[*a, *b]), files(&[*a, *b]), *a, *b);
                        let better = best.is_none_or(|((s0, a0), k0)| shared * a0 > s0 * all.max(1) || (shared * a0 == s0 * all.max(1) && key < k0));
                        if better {
                            best = Some(((shared, all.max(1)), key));
                        }
                    }
                }
                match best {
                    Some((_, (_, _, a, b))) => vec![a, b],
                    None => break, // 묶을 폴더가 둘도 안 남음
                }
            }
        };
        for o in owner.iter_mut().filter(|o| pick.contains(o)) {
            *o = pick[0];
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, g) in owner.iter().enumerate() {
        groups.entry(*g).or_default().push(i);
    }
    let mut merged = BTreeMap::new();
    let mut out = Vec::new();
    for mut members in groups.into_values() {
        if members.len() == 1 {
            out.push(std::mem::take(&mut nodes[members[0]]));
            continue;
        }
        members.sort_by_key(|i| (std::cmp::Reverse(nodes[*i].1.len()), nodes[*i].0.clone()));
        let names: Vec<String> = members.iter().map(|i| nodes[*i].0.clone()).collect();
        let id = names.join("+");
        out.push((id.clone(), members.iter().flat_map(|i| std::mem::take(&mut nodes[*i].1)).collect()));
        merged.insert(id, names);
    }
    *nodes = out;
    merged
}

/// 같은 폴더 아래 형제 원(맨 위 폴더 형제는 merge_top 의 몫이라 빼고) 가운데 아무도 부르지 않고 부르는 원이 똑같은 것이 SAME_ENTRIES 개 이상이면 한 원(묶음)으로 — 예제 폴더 열넷이 모두 src 만 부르는데
/// 원 열넷으로 갈라 놓지 않는다(이웃이 같아 갈라 보여 줄 구조가 없다). 묶었으면 true.
fn merge_same_entries(nodes: &mut Vec<Node<'_>>, merged: &mut Merged, pairs: &[CodePair]) -> bool {
    let at: HashMap<&str, usize> = nodes.iter().enumerate().flat_map(|(i, (_, fs))| fs.iter().map(move |f| (*f, i))).collect();
    let mut out: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); nodes.len()];
    let mut called = vec![false; nodes.len()];
    for (a, b, _) in pairs {
        if let (Some(&x), Some(&y)) = (at.get(a.as_str()), at.get(b.as_str())) {
            if x != y {
                out[x].insert(y);
                called[y] = true;
            }
        }
    }
    let mut groups: BTreeMap<(String, Vec<usize>), Vec<usize>> = BTreeMap::new();
    for (i, (dir, _)) in nodes.iter().enumerate() {
        // 맨 위 폴더 형제는 merge_top 의 몫이라 하위 폴더끼리만 본다
        if dir.contains('/') && !merged.contains_key(dir) && !called[i] && !out[i].is_empty() {
            groups.entry((dir.rsplit_once('/').map_or("", |p| p.0).to_string(), out[i].iter().copied().collect())).or_default().push(i);
        }
    }
    let mut gone: BTreeSet<usize> = BTreeSet::new();
    let mut added: Vec<Node<'_>> = Vec::new();
    for mut members in groups.into_values().filter(|m| m.len() >= SAME_ENTRIES) {
        members.sort_by_key(|i| (std::cmp::Reverse(nodes[*i].1.len()), nodes[*i].0.clone()));
        let names: Vec<String> = members.iter().map(|i| nodes[*i].0.clone()).collect();
        let id = names.join("+");
        added.push((id.clone(), members.iter().flat_map(|i| std::mem::take(&mut nodes[*i].1)).collect()));
        merged.insert(id, names);
        gone.extend(members);
    }
    if added.is_empty() {
        return false;
    }
    let mut keep: Vec<Node<'_>> = std::mem::take(nodes).into_iter().enumerate().filter(|(i, _)| !gone.contains(i)).map(|(_, n)| n).collect();
    keep.extend(added);
    *nodes = keep;
    true
}

/// 원(파일 묶음)마다 경계를 넘는 선 수 — 선을 한 번만 훑는다(원마다 다시 훑으면 큰 저장소의 초안이 수십 초 걸린다).
fn crossings(nodes: &[Node<'_>], ends: &[(&str, &str)]) -> Vec<usize> {
    let owner: HashMap<&str, usize> = nodes.iter().enumerate().flat_map(|(i, (_, fs))| fs.iter().map(move |f| (*f, i))).collect();
    let mut out = vec![0; nodes.len()];
    for (a, b) in ends {
        let (x, y) = (owner.get(a), owner.get(b));
        if x != y {
            for &i in x.into_iter().chain(y) {
                out[i] += 1;
            }
        }
    }
    out
}

/// 저장소 크기에 따른 원 수 상한.
fn node_budget(files: usize) -> usize {
    let grown = TARGET_NODES as f64 + BUDGET_STEP * (files.max(1) as f64 / BUDGET_FROM).log2();
    (grown.round().max(0.0) as usize).clamp(TARGET_NODES, MOST_NODES)
}

/// 원 안에서 서로 부르는 하위 폴더 하나 — 꺼내면 새로 보일 부름 수가 가장 많은 것. (부름 수, 파일 수, 폴더)
type Cut<'a> = (usize, usize, &'a str);

/// 원의 폴더 key 아래 모든 폴더(깊이 상관없이) 가운데, 그 폴더와 원의 나머지 사이 부름이 한 방향으로 가장 많은 것.
/// 지도의 선은 앞 단계에서 뒤 단계로만 가므로 두 방향 가운데 많은 쪽만 센다. 부름이 없거나 원 전체인 폴더는 아니다.
/// inside = 두 끝이 이 원에 든 (쓴 파일, 받는 파일).
fn best_cut<'a>(key: &str, files: &[&'a str], inside: &[(&'a str, &'a str)]) -> Option<Cut<'a>> {
    let base = if key.is_empty() { 0 } else { key.len() + 1 };
    // 파일의 폴더들 — key 바로 아래부터 안쪽으로
    let folders = |f: &'a str| f.char_indices().filter(move |(at, c)| *c == '/' && *at > base).map(move |(at, _)| &f[..at]);
    // 폴더 → (파일 수, 밖으로 부름, 안으로 불림)
    let mut seen: HashMap<&'a str, (usize, usize, usize)> = HashMap::new();
    for f in files {
        for dir in folders(f) {
            seen.entry(dir).or_default().0 += 1;
        }
    }
    for (a, b) in inside {
        let (mut x, mut y) = (folders(a), folders(b));
        let (mut i, mut j) = (x.next(), y.next());
        while i.is_some() && i == j {
            (i, j) = (x.next(), y.next());
        }
        while let Some(dir) = i {
            seen.entry(dir).or_default().1 += 1;
            i = x.next();
        }
        while let Some(dir) = j {
            seen.entry(dir).or_default().2 += 1;
            j = y.next();
        }
    }
    let depth = |dir: &str| dir.matches('/').count();
    seen.into_iter()
        .filter(|(_, (size, out, into))| *size < files.len() && (*out).max(*into) > 0)
        .map(|(dir, (size, out, into))| (out.max(into), size, dir))
        // 같은 파일 묶음을 가리키는 폴더 줄(a/b · a/b/src/main)은 가장 바깥 이름으로
        .max_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then_with(|| depth(b.2).cmp(&depth(a.2))).then_with(|| b.2.cmp(a.2)))
}

/// 큰 원(파일이 MAX_NODE_FILES 를 넘음)에서 서로 부르는 하위 폴더를 하나씩 꺼낸다 — 원 수가 상한이 될 때까지, 새로 보이는 부름이 많은 것부터.
/// 깊은 폴더도 바로 꺼낸다(폴더가 하나씩 겹친 자바 꼴 `a/src/main/java/org/…` 도 갈라진 곳에서 잘린다). 꺼내고 남은 파일은 원래 원에 남는다.
fn split_by_calls<'a>(nodes: &mut Vec<Node<'a>>, merged: &Merged, pairs: &[(&'a str, &'a str)], budget: usize) {
    let mut cache: HashMap<String, Option<Cut<'a>>> = HashMap::new();
    while nodes.len() < budget {
        let open: Vec<usize> = (0..nodes.len()).filter(|&i| nodes[i].1.len() > MAX_NODE_FILES && !merged.contains_key(&nodes[i].0)).collect();
        let stale: Vec<usize> = open.iter().copied().filter(|&i| !cache.contains_key(&nodes[i].0)).collect();
        if !stale.is_empty() {
            let owner: HashMap<&str, usize> = stale.iter().flat_map(|&i| nodes[i].1.iter().map(move |f| (*f, i))).collect();
            let mut inside: HashMap<usize, Vec<(&'a str, &'a str)>> = HashMap::new();
            for (a, b) in pairs {
                if let Some(i) = owner.get(a).filter(|i| owner.get(b) == Some(i)) {
                    inside.entry(*i).or_default().push((a, b));
                }
            }
            for i in stale {
                let cut = best_cut(&nodes[i].0, &nodes[i].1, inside.get(&i).map_or(&[], Vec::as_slice));
                cache.insert(nodes[i].0.clone(), cut);
            }
        }
        let depth = |dir: &str| dir.matches('/').count();
        let pick = open
            .iter()
            .filter_map(|&i| cache[&nodes[i].0].map(|cut| (cut, i)))
            .max_by(|(a, _), (b, _)| (a.0, a.1).cmp(&(b.0, b.1)).then_with(|| depth(b.2).cmp(&depth(a.2))).then_with(|| b.2.cmp(a.2)));
        let Some(((_, _, dir), i)) = pick else { break };
        let under = format!("{dir}/");
        let (moved, rest): (Vec<&str>, Vec<&str>) = nodes[i].1.iter().copied().partition(|f| f.starts_with(&under));
        cache.remove(&nodes[i].0);
        cache.remove(dir);
        if rest.is_empty() {
            nodes.remove(i);
        } else {
            nodes[i].1 = rest;
        }
        // 같은 이름의 원(그 폴더 바로 아래 파일)이 이미 있으면 합친다
        match nodes.iter_mut().find(|n| n.0 == dir) {
            Some(n) => n.1.extend(moved),
            None => nodes.push((dir.to_string(), moved)),
        }
    }
}

/// 폴더 → 원. 맨 위는 늘 하위 폴더로 나누고(맨 위 폴더가 상한보다 많으면 merge_top 으로 묶고), 먼저 서로 부르는 하위 폴더를 꺼내고(split_by_calls),
/// 자리가 남으면 파일이 MAX_NODE_FILES 를 넘는 원 가운데 경계를 넘는 선이 많은 원부터 하위 폴더로 쪼갠다.
/// 원 수가 상한(node_budget)을 넘게 되면 선이 많은 하위 폴더부터 남은 자리만큼만 꺼내고 나머지는 그 폴더 원에 남긴다.
/// (폴더("" = 맨 위, 묶음이면 묶음 id), 그 원의 파일)과 묶음 id → 묶은 폴더.
fn split_nodes<'a>(files: &[&'a str], pairs: &[CodePair]) -> (Vec<Node<'a>>, Merged) {
    let ends: Vec<(&str, &str)> = pairs.iter().map(|(a, b, _)| (a.as_str(), b.as_str())).filter(|(a, b)| a != b).collect();
    let open = |dir: &str, fs: &[&'a str]| -> Vec<(String, Vec<&'a str>)> {
        let cut = if dir.is_empty() { 0 } else { dir.len() + 1 };
        let (mut direct, mut subs): (Vec<&str>, BTreeMap<String, Vec<&str>>) = (Vec::new(), BTreeMap::new());
        for f in fs {
            match f.get(cut..).unwrap_or("").split_once('/') {
                Some((sub, _)) => subs.entry(if dir.is_empty() { sub.to_string() } else { format!("{dir}/{sub}") }).or_default().push(*f),
                None => direct.push(*f),
            }
        }
        let mut out = Vec::new();
        if !direct.is_empty() {
            out.push((dir.to_string(), direct));
        }
        out.extend(subs);
        out
    };
    let mut nodes = open("", files);
    let mut merged = if nodes.len() > TARGET_NODES { merge_top(&mut nodes, pairs) } else { BTreeMap::new() };
    let budget = node_budget(files.len());
    let called: Vec<(&str, &str)> = {
        let held: std::collections::HashSet<&str> = files.iter().copied().collect();
        let mut seen = std::collections::HashSet::new();
        pairs.iter().filter_map(|(a, b, _)| Some((*held.get(a.as_str())?, *held.get(b.as_str())?))).filter(|p| p.0 != p.1 && seen.insert(*p)).collect()
    };
    split_by_calls(&mut nodes, &merged, &called, budget);
    // 폴더 → 그 아래 파일 수. 부름으로 하위 폴더를 먼저 꺼낸 원은 남은 것이 적어도 원래 큰 폴더라 크기로 마저 연다
    let mut under: HashMap<&str, usize> = HashMap::new();
    for f in files {
        for (at, _) in f.match_indices('/') {
            *under.entry(&f[..at]).or_default() += 1;
        }
    }
    // 묶은 원은 폴더가 아니라 쪼개지 않는다
    let mut whole: BTreeSet<String> = merged.keys().cloned().collect();
    let mut blocked: BTreeSet<String> = BTreeSet::new(); // 원 수 상한에 막혀 못 연 원
    let split_pass = |nodes: &mut Vec<Node<'a>>, whole: &mut BTreeSet<String>, blocked: &mut BTreeSet<String>| loop {
        let crossed = crossings(nodes, &ends);
        let pick = nodes
            .iter()
            .enumerate()
            .filter(|(_, (d, fs))| (fs.len() > MAX_NODE_FILES || under.get(d.as_str()).is_some_and(|n| *n > MAX_NODE_FILES)) && !whole.contains(d))
            // 지금도 크고 부름이 닿는 원이 먼저 — 남은 자리는 큰 것이 쓴다. 부름이 없는 자료 폴더가 크다고 자리를 다 쓰지 않게
            .map(|(i, (d, fs))| (fs.len() > MAX_NODE_FILES && crossed[i] > 0, crossed[i], fs.len(), std::cmp::Reverse(d.clone()), i))
            .max()
            .map(|x| x.4);
        let Some(i) = pick else { break };
        let dir = nodes[i].0.clone();
        let opened = open(&dir, &nodes[i].1);
        whole.insert(dir.clone());
        if opened.len() < 2 {
            continue;
        }
        // 앞에서 부름으로 꺼낸 폴더와 같은 이름이 나오면 그 원과 합쳐야 해 원 수를 따로 센다
        let fresh = opened.iter().filter(|(d, _)| !nodes.iter().enumerate().any(|(j, n)| j != i && &n.0 == d)).count();
        if nodes.len() - 1 + fresh <= budget {
            nodes.splice(i..=i, opened);
            join_same(nodes);
            whole.remove(&dir); // 남은 바로 아래 파일 원은 더 쪼갤 것이 없다
            continue;
        }
        let room = budget.saturating_sub(nodes.len());
        if room == 0 {
            blocked.insert(dir);
            continue;
        }
        let (direct, subs): (Vec<_>, Vec<_>) = opened.into_iter().partition(|(d, _)| *d == dir);
        let crossed = crossings(&subs, &ends);
        let mut subs: Vec<(usize, Node<'a>)> = crossed.into_iter().zip(subs).collect();
        subs.sort_by_cached_key(|(n, (d, fs))| (std::cmp::Reverse(*n), std::cmp::Reverse(fs.len()), d.clone()));
        let mut subs: Vec<Node<'a>> = subs.into_iter().map(|x| x.1).collect();
        let rest: Vec<&str> = direct.into_iter().chain(subs.split_off(room.min(subs.len()))).flat_map(|(_, fs)| fs).collect();
        subs.push((dir, rest));
        nodes.splice(i..=i, subs);
        join_same(nodes);
    };
    split_pass(&mut nodes, &mut whole, &mut blocked);
    // 이웃이 같은 형제를 묶으면 자리가 나니, 자리가 없어 못 연 원을 다시 연다
    if merge_same_entries(&mut nodes, &mut merged, pairs) {
        split_by_calls(&mut nodes, &merged, &called, budget);
        whole.extend(merged.keys().cloned());
        whole.retain(|d| !blocked.contains(d));
        split_pass(&mut nodes, &mut whole, &mut blocked);
    }
    nodes.sort_by(|a, b| a.0.cmp(&b.0));
    (nodes, merged)
}

/// 같은 폴더를 가리키는 원 둘(부름으로 먼저 꺼낸 폴더가 크기로 쪼갤 때 다시 나옴)을 하나로.
fn join_same(nodes: &mut Vec<Node<'_>>) {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Node<'_>> = Vec::with_capacity(nodes.len());
    for (dir, files) in std::mem::take(nodes) {
        match at.get(&dir) {
            Some(&i) => out[i].1.extend(files),
            None => {
                at.insert(dir.clone(), out.len());
                out.push((dir, files));
            }
        }
    }
    *nodes = out;
}

/// 고리를 가장 적게 거스르는 한 줄 차례(Eades): 부르기만 하는 원은 앞, 불리기만 하는 원은 뒤, 남으면 내보내는 무게가 받는 것보다 가장 큰 원을 앞에.
fn call_sequence(n: usize, calls: &[(usize, usize, f64)]) -> Vec<usize> {
    let (mut front, mut back) = (Vec::new(), Vec::new());
    let mut alive: BTreeSet<usize> = (0..n).collect();
    while !alive.is_empty() {
        loop {
            let done: Vec<(usize, bool)> = alive
                .iter()
                .filter_map(|&v| {
                    let has = |from: bool| calls.iter().any(|&(a, b, _)| if from { a == v && alive.contains(&b) } else { b == v && alive.contains(&a) });
                    (!has(true)).then_some((v, false)).or_else(|| (!has(false)).then_some((v, true)))
                })
                .collect();
            if done.is_empty() {
                break;
            }
            for (v, first) in done {
                alive.remove(&v);
                if first { front.push(v) } else { back.push(v) }
            }
        }
        let flow = |v: usize| calls.iter().map(|&(a, b, x)| if a == v && alive.contains(&b) { x } else if b == v && alive.contains(&a) { -x } else { 0.0 }).sum::<f64>();
        if let Some(v) = alive.iter().copied().max_by(|a, b| flow(*a).total_cmp(&flow(*b)).then(b.cmp(a))) {
            alive.remove(&v);
            front.push(v);
        }
    }
    front.extend(back.into_iter().rev());
    front
}

/// 원 → 단계(0 부터, MAX_STAGES 아래). calls = (부르는 원, 불리는 원) → 파일 쌍 수.
/// 두 원이 서로 부르면 많은 쪽만 차례를 정하고, 똑같으면 한 단계에 모은다(PHP 의 페이지 → 스킨 대 스킨 → 페이지처럼 되돌아오는 선이 층을 뭉개지 않게).
/// 셋 넘게 도는 고리는 가벼운 쪽을 되돌아오는 선으로 두고(call_sequence) 가장 긴 길로 층을 매긴 뒤, 원을 하나씩 옮겨
/// 앞 → 뒤로 가는 선의 무게를 키운다(건너뛰는 단계마다 SKIP_COST 만큼 덜 친다). 아무도 안 부르는 원은 첫 단계에 남는다.
fn stage_order(n: usize, calls: &BTreeMap<(usize, usize), usize>) -> Vec<usize> {
    let (mut ahead, mut even) = (Vec::new(), Vec::new());
    for (&(a, b), &w) in calls {
        let weight = 1.0 + (w as f64).log2();
        match calls.get(&(b, a)).copied().unwrap_or(0) {
            back if w > back => ahead.push((a, b, weight)),
            back if w == back && a < b => even.push((a, b, weight)),
            _ => {}
        }
    }
    let seq = call_sequence(n, &ahead);
    let mut at = vec![0; n];
    for (i, v) in seq.iter().enumerate() {
        at[*v] = i;
    }
    let mut stage = vec![0usize; n];
    for &v in &seq {
        for &(a, b, _) in ahead.iter().filter(|&&(a, b, _)| a == v && at[a] < at[b]) {
            stage[b] = stage[b].max(stage[a] + 1);
        }
    }
    let deep = stage.iter().max().map_or(1, |m| m + 1);
    if deep > MAX_STAGES {
        stage.iter_mut().for_each(|k| *k = *k * MAX_STAGES / deep);
    }
    let gain = |a: usize, b: usize, x: f64| if a < b { x * (1.0 - SKIP_COST * (b - a - 1) as f64) } else { 0.0 };
    let worth = |v: usize, k: usize, stage: &[usize]| -> f64 {
        let ahead: f64 = ahead.iter().map(|&(a, b, x)| if a == v { gain(k, stage[b], x) } else if b == v { gain(stage[a], k, x) } else { 0.0 }).sum();
        let same: f64 = even.iter().filter(|&&(a, b, _)| (a == v && stage[b] == k) || (b == v && stage[a] == k)).map(|e| e.2).sum();
        ahead + same
    };
    // 들머리(아무도 안 부르고 남을 부름)는 옮기지 않는다
    let entry: Vec<bool> = (0..n).map(|v| calls.keys().any(|&(a, _)| a == v) && !calls.keys().any(|&(_, b)| b == v)).collect();
    for _ in 0..50 {
        let mut moved = false;
        for &v in seq.iter().filter(|v| !entry[**v]) {
            let now = worth(v, stage[v], &stage);
            let best = (0..MAX_STAGES).map(|k| (worth(v, k, &stage), k)).max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.abs_diff(stage[v]).cmp(&a.1.abs_diff(stage[v]))));
            if let Some((_, k)) = best.filter(|b| b.0 > now + 1e-9) {
                stage[v] = k;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let used: BTreeSet<usize> = stage.iter().copied().collect();
    let rank: HashMap<usize, usize> = used.into_iter().enumerate().map(|(i, k)| (k, i)).collect();
    stage.iter().map(|k| rank[k]).collect()
}

/// HTTP 를 받는 원은 부른 원보다 뒤 단계에 — 한 단계에 두면 그 선이 그림에서 사라진다. 이미 앞 → 뒤였던 부름은 그대로 앞 → 뒤로 남긴다.
/// 단계 수 상한(MAX_STAGES)에 닿으면 그대로 둔다.
fn push_receivers(stage: &mut [usize], http: &BTreeSet<(usize, usize)>, calls: &BTreeMap<(usize, usize), usize>) {
    if http.iter().all(|&(a, b)| stage[b] > stage[a]) {
        return;
    }
    let forward: BTreeSet<(usize, usize)> = calls.keys().copied().filter(|&(a, b)| stage[b] > stage[a]).chain(http.iter().copied()).collect();
    // 고리(받는 쪽이 코드로 부른 쪽을 다시 부름)가 있어도 상한까지만 돈다
    for _ in 0..MAX_STAGES {
        let mut moved = false;
        for &(a, b) in &forward {
            if stage[b] <= stage[a] && stage[a] + 1 < MAX_STAGES {
                stage[b] = stage[a] + 1;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let used: BTreeSet<usize> = stage.iter().copied().collect();
    let rank: HashMap<usize, usize> = used.into_iter().enumerate().map(|(i, k)| (k, i)).collect();
    stage.iter_mut().for_each(|k| *k = rank[k]);
}

/// HTTP 를 받는 파일이 큰 원(ENTRY_BURIED 넘음)에 묻혀 있으면, 그 파일의 모듈 폴더(빌드 선언이 있는 가장 가까운 폴더, 그 원보다 안쪽)를
/// 따로 원으로 꺼낸다 — 요청을 받는 곳이 지도에서 제 이름으로 보이게.
/// 돌려주는 것 = 따로 꺼낸 모듈 원.
fn pull_entries<'a>(nodes: &mut Vec<Node<'a>>, merged: &Merged, wired: &[CodePair], modules: &BTreeSet<&str>) -> BTreeSet<String> {
    let mut pulled = BTreeSet::new();
    let entries: BTreeSet<&str> = wired.iter().map(|(_, to, _)| to.as_str()).collect();
    for entry in entries {
        if pulled.len() == ENTRY_EXTRA {
            break;
        }
        let Some(i) = nodes.iter().position(|(_, fs)| fs.contains(&entry)) else { continue };
        let (dir, files) = (&nodes[i].0, &nodes[i].1);
        if files.len() <= ENTRY_BURIED || merged.contains_key(dir) {
            continue;
        }
        let inside = |m: &str| dir.is_empty() || m.strip_prefix(dir.as_str()).is_some_and(|rest| rest.starts_with('/'));
        let module = entry.match_indices('/').rev().map(|(at, _)| &entry[..at]).find(|m| modules.contains(m));
        let Some(module) = module.filter(|m| inside(m)) else { continue };
        let under = format!("{module}/");
        let (moved, rest): (Vec<&str>, Vec<&str>) = files.iter().copied().partition(|f| f.starts_with(&under));
        if rest.is_empty() {
            continue;
        }
        let module = module.to_string();
        nodes[i].1 = rest;
        match nodes.iter_mut().find(|n| n.0 == module) {
            Some(n) => n.1.extend(moved),
            None => nodes.push((module.clone(), moved)),
        }
        pulled.insert(module);
    }
    nodes.sort_by(|a, b| a.0.cmp(&b.0));
    pulled
}

/// 파일이 한 폴더에 평평하게 놓인 저장소(Go 의 맨 위 꾸러미 · 파이썬의 한 꾸러미)는 폴더로 더 쪼갤 수 없어 부름이 거의 다 원 하나에 묻힌다.
/// 그런 원(그 폴더 바로 아래 파일끼리의 부름이 저장소 부름의 FLAT_SHARE 분의 1 이상)에서, 그 안에서 가장 많은 파일과 이어진 파일부터 파일 하나짜리 원으로 꺼낸다.
/// 원 수 상한(budget)과 FLAT_FILES 를 넘지 않는다. 꺼내고 남은 파일은 원래 폴더 원에 남는다. 돌려주는 것 = 꺼낸 파일(그 원의 id).
/// 그 부름의 절반 넘게가 목록 파일의 것이면(`rules/index.js` 하나가 규칙 수백 개를 부른다) 나머지가 다 똑같이 이어져 이름 차례로밖에 못 고른다 —
/// 꺼낼 원(room)보다 이미 부름이 있는 원 짝이 많으면 그 폴더는 열지 않는다. 짝이 적으면 그대로 연다(안 열면 지도가 빈다).
fn open_flat(nodes: &mut Vec<Node<'_>>, merged: &Merged, pairs: &[CodePair], budget: usize) -> BTreeSet<String> {
    let node_of: HashMap<&str, usize> = nodes.iter().enumerate().flat_map(|(i, (_, fs))| fs.iter().map(move |f| (*f, i))).collect();
    let calls: BTreeSet<(&str, &str)> = pairs.iter().map(|(a, b, _)| (a.as_str(), b.as_str())).filter(|(a, b)| a != b && node_of.contains_key(a) && node_of.contains_key(b)).collect();
    // 규칙의 틀로 쓸 수 없는 이름(`[id].tsx` 의 대괄호는 글자 묶음으로 읽힌다)은 꺼내지 않는다
    let direct = |f: &str, dir: &str| f.rsplit_once('/').map_or("", |x| x.0) == dir && !f.contains(['*', '?', '[']);
    let mut hidden: BTreeMap<usize, BTreeMap<&str, BTreeSet<&str>>> = BTreeMap::new(); // 원 → 파일 → 그 안에서 이어진 파일
    let mut loads: BTreeMap<usize, BTreeMap<&str, usize>> = BTreeMap::new(); // 원 → 파일 → 그 안에서 부르는 파일 수
    let mut weight: BTreeMap<usize, usize> = BTreeMap::new();
    let mut shown: BTreeSet<(usize, usize)> = BTreeSet::new(); // 서로 부름이 있는 원 둘(방향 없이) — 열지 않아도 보일 선
    for (a, b) in &calls {
        let (i, j) = (node_of[a], node_of[b]);
        if i != j {
            shown.insert((i.min(j), i.max(j)));
        } else if !merged.contains_key(&nodes[i].0) && direct(a, &nodes[i].0) && direct(b, &nodes[i].0) {
            let of = hidden.entry(i).or_default();
            of.entry(a).or_default().insert(b);
            of.entry(b).or_default().insert(a);
            *loads.entry(i).or_default().entry(a).or_default() += 1;
            *weight.entry(i).or_default() += 1;
        }
    }
    let mut wide: Vec<(usize, usize)> = weight.into_iter().filter(|(_, n)| n * FLAT_SHARE >= calls.len()).map(|(i, n)| (n, i)).collect();
    wide.sort_by_key(|&(n, i)| (std::cmp::Reverse(n), i));
    let mut out: BTreeSet<String> = BTreeSet::new();
    for (n, i) in wide {
        let room = (FLAT_FILES - out.len()).min(budget.saturating_sub(nodes.len()));
        // 목록 파일 = 그 파일과 그것이 부르는 파일이 자리에 다 못 들어가는 파일
        let listed: usize = loads[&i].values().filter(|k| **k >= room).sum();
        if listed * 2 > n && shown.len() > room {
            continue;
        }
        let mut files: Vec<(usize, &str)> = hidden[&i].iter().map(|(f, near)| (near.len(), *f)).collect();
        files.sort_by_key(|&(n, f)| (std::cmp::Reverse(n), f));
        files.truncate(room);
        if files.len() < 2 {
            continue; // 하나만 꺼내면 그 파일과 나머지 사이 선 하나뿐이다
        }
        let taken: BTreeSet<String> = files.iter().map(|(_, f)| f.to_string()).collect();
        let (moved, rest): (Vec<&str>, Vec<&str>) = nodes[i].1.iter().copied().partition(|f| taken.contains(*f));
        nodes[i].1 = rest;
        nodes.extend(moved.into_iter().map(|f| (f.to_string(), vec![f])));
        out.extend(taken);
    }
    nodes.retain(|(_, fs)| !fs.is_empty());
    nodes.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// 파일 원이 한 단계에 COLUMN_MAX 넘게 몰리면 넘는 만큼(적게 이어진 것부터) 제 폴더 원으로 되돌린다 — 안 그러면 그 열의 진짜 폴더 원이 대신 접힌다.
/// 되돌리면 단계가 달라질 수 있어 다시 센다(많아야 FLAT_FILES 번). lay = layout(원).
fn close_crowded<'a>(nodes: &mut Vec<Node<'a>>, flat: &mut BTreeSet<String>, lay: &dyn Fn(&[Node<'a>]) -> Layout) {
    for _ in 0..FLAT_FILES {
        if flat.is_empty() {
            return;
        }
        let (stage, base, weight, _) = lay(nodes);
        let lines = |i: usize| weight.keys().filter(|(a, b)| *a == i || *b == i).count();
        let mut back: Vec<String> = Vec::new();
        for column in crowded(&(0..nodes.len()).collect::<Vec<_>>(), &stage, &base, &weight).into_values() {
            let mut files: Vec<usize> = column.iter().copied().filter(|&i| flat.contains(&nodes[i].0)).collect();
            files.sort_by_key(|&i| (lines(i), std::cmp::Reverse(nodes[i].0.clone())));
            back.extend(files.into_iter().take(column.len() - COLUMN_MAX).map(|i| nodes[i].0.clone()));
        }
        if back.is_empty() {
            return;
        }
        for file in back {
            flat.remove(&file);
            let Some(i) = nodes.iter().position(|n| n.0 == file) else { continue };
            let (_, own) = nodes.remove(i);
            let dir = file.rsplit_once('/').map_or("", |x| x.0);
            match nodes.iter_mut().find(|n| n.0 == dir) {
                Some(n) => n.1.extend(own),
                None => nodes.push((dir.to_string(), own)),
            }
        }
        nodes.sort_by(|a, b| a.0.cmp(&b.0));
    }
}

/// 규칙이 파일 하나를 가리키는 원의 파일들(open_flat 이 꺼낸 것) — 그 파일이 없어지면 초안을 다시 그린다
pub(crate) fn file_circles(conf: &Value) -> impl Iterator<Item = &str> {
    arr(&conf["flow"]["rules"]).iter().filter(|r| r["match"] == r["node"]).filter_map(|r| r["match"].as_str())
}

/// 원 id → 그 원의 폴더들. 접지 않은 원은 제 폴더 하나(맨 위 묶음은 묶은 폴더 여럿, 파일 원은 그 파일).
type Parts = BTreeMap<String, Vec<String>>;

/// 원 사이 무게 = (쓴 파일, 받는 파일, 줄) 수
fn circle_weights(nodes: &[Node<'_>], pairs: &[CodePair]) -> BTreeMap<(usize, usize), usize> {
    let node_of: HashMap<&str, usize> = nodes.iter().enumerate().flat_map(|(i, (_, fs))| fs.iter().map(move |f| (*f, i))).collect();
    let mut weight = BTreeMap::new();
    for (a, b, _) in pairs.iter().collect::<BTreeSet<_>>() {
        if let (Some(x), Some(y)) = (node_of.get(a.as_str()), node_of.get(b.as_str())) {
            if x != y {
                *weight.entry((*x, *y)).or_default() += 1;
            }
        }
    }
    weight
}

/// 원이 든 모듈 = 가장 가까운 빌드 선언 폴더("" = 맨 위)
fn module_of<'m>(dir: &str, modules: &BTreeSet<&'m str>) -> &'m str {
    std::iter::once(dir).chain(dir.rmatch_indices('/').map(|(at, _)| &dir[..at])).find_map(|d| modules.get(d).copied()).unwrap_or("")
}

/// 여러 폴더가 함께 든 가장 안쪽 폴더
fn common_dir(dirs: &[String]) -> &str {
    let Some(first) = dirs.first() else { return "" };
    dirs.iter().skip(1).fold(first.as_str(), |mut at, d| {
        while !at.is_empty() && !inside(d, at) {
            at = at.rsplit_once('/').map_or("", |x| x.0);
        }
        at
    })
}

/// d 가 폴더 a 거나 그 아래인가
fn inside(d: &str, a: &str) -> bool {
    a.is_empty() || d.strip_prefix(a).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// 접을 수 있는 원인가 — 맨 위 파일 원과 fixed(맨 위 묶음(폴더가 아님) · 따로 꺼낸 HTTP 받는 모듈)는 그대로 둔다
fn foldable(id: &str, fixed: &BTreeSet<String>) -> bool {
    !id.is_empty() && !fixed.contains(id)
}

/// 그리는 원(뒤 단계로 선이 있는 원의 두 끝)이 COLUMN_MAX 를 넘는 단계들. of = 원 → 묶음.
fn crowded(of: &[usize], stage: &[usize], base: &BTreeSet<usize>, weight: &BTreeMap<(usize, usize), usize>) -> BTreeMap<usize, Vec<usize>> {
    let drawn: BTreeSet<usize> = weight.keys().filter(|(a, b)| of[*a] != of[*b] && !base.contains(a) && !base.contains(b) && stage[of[*b]] > stage[of[*a]]).flat_map(|(a, b)| [of[*a], of[*b]]).collect();
    let mut columns: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for r in drawn {
        columns.entry(stage[r]).or_default().push(r);
    }
    columns.retain(|_, c| c.len() > COLUMN_MAX);
    columns
}

/// 원의 부모 폴더 — 다른 원도 든 가장 안쪽 윗폴더(모듈 뿌리보다 위는 아니다). home = 원마다 그 원의 폴더("" = 접지 않는 원).
fn parent_of<'h>(i: usize, home: &[&'h str], module: &str, holds: impl Fn(&str) -> bool) -> Option<&'h str> {
    let dir = home[i];
    dir.rmatch_indices('/').map(|(at, _)| &dir[..at]).filter(|a| inside(a, module)).find(|a| holds(a))
}

/// 열이 붐비는 지도의 단계를 셀 때만 쓴다. 빌드 모듈(맨 위 빼고) 안의 한 꾸러미 폴더 아래 형제 원이 서로 부르며 얽혀 있으면(고리) 한
/// 덩어리(같은 단계) — 그 안의 방향은 차례를 말해 주지 않아, 단계로 흩어 놓으면 같은 곳에 선을 긋는 형제 원만 늘어난다. 모듈 뿌리 바로 아래 폴더들(api · service · model 처럼 층이 갈리는 곳)은
/// 얽힘으로 접지 않는다.
fn tangles(nodes: &[Node<'_>], fixed: &BTreeSet<String>, modules: &BTreeSet<&str>, weight: &BTreeMap<(usize, usize), usize>) -> Vec<usize> {
    let n = nodes.len();
    let home: Vec<&str> = nodes.iter().map(|(d, _)| if foldable(d, fixed) { d.as_str() } else { "" }).collect();
    let module: Vec<&str> = home.iter().map(|d| module_of(d, modules)).collect();
    let holds = |a: &str, not: usize| (0..n).any(|j| j != not && inside(&nodes[j].0, a));
    // 꾸러미 폴더 → 그 바로 아래 원과 그 폴더의 원
    let mut families: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for i in (0..n).filter(|&i| !home[i].is_empty() && !module[i].is_empty()) {
        let own = Some(home[i]).filter(|d| holds(d, i));
        for a in parent_of(i, &home, module[i], |a| holds(a, i)).into_iter().chain(own).filter(|a| *a != module[i]) {
            families.entry(a).or_default().insert(i);
        }
    }
    let mut of: Vec<usize> = (0..n).collect();
    for members in families.values() {
        let reach: BTreeMap<usize, BTreeSet<usize>> = members
            .iter()
            .map(|&i| {
                let (mut seen, mut todo) = (BTreeSet::new(), vec![i]);
                while let Some(a) = todo.pop() {
                    for (&(_, b), &w) in weight.range((a, 0)..=(a, usize::MAX)) {
                        // 되부름이 견줘 아주 적은 선(타입 하나 가져오기 따위)은 얽힘으로 치지 않는다
                        let back = weight.get(&(b, a)).copied().unwrap_or(0);
                        if members.contains(&b) && w * KNOT >= back && seen.insert(b) {
                            todo.push(b);
                        }
                    }
                }
                (i, seen)
            })
            .collect();
        for (&i, seen) in &reach {
            for &j in seen.iter().filter(|j| reach[j].contains(&i)) {
                join(&mut of, i, j);
            }
        }
    }
    (0..n).map(|i| head(&mut of, i)).collect()
}

/// (원의 단계, 바탕 원, 원 사이 선의 무게, 꾸러미 띠를 썼는가)
type Layout = (Vec<usize>, BTreeSet<usize>, BTreeMap<(usize, usize), usize>, bool);

/// 접을 둘: (비슷함 점수, 원, 원, 함께 든 폴더)
type Pick = ((usize, usize, std::cmp::Reverse<usize>), usize, usize, String);

fn head(of: &mut [usize], i: usize) -> usize {
    if of[i] != i {
        of[i] = head(of, of[i]);
    }
    of[i]
}

fn join(of: &mut [usize], a: usize, b: usize) {
    let (a, b) = (head(of, a), head(of, b));
    of[a.max(b)] = a.min(b);
}

/// 한 단계에 그리는 원(뒤 단계로 선이 있는 원)이 COLUMN_MAX 를 넘는 열에서만, 그 열의 가장 비슷한 원 둘씩을 그 안에 들 때까지 접는다.
/// 넘지 않는 열은 건드리지 않는다. 비슷함 = 함께 든 윗폴더가 깊은 쪽(형제, 맨 위 폴더끼리는 맨 나중) → 선의 상대가 많이 겹치는 쪽 → 합쳐도 작은 쪽.
/// 같은 빌드 모듈(빌드 선언 폴더) 안에서만. 같은 단계끼리 합치고 선은 앞 단계 → 뒤 단계만 그리니 합쳐서 사라지는 선은 없다.
/// 돌려주는 것 = 원마다 합친 묶음의 첫 원.
fn fold_crowded(nodes: &[Node<'_>], parts: &Parts, fixed: &BTreeSet<String>, modules: &BTreeSet<&str>, stage: &[usize], base: &BTreeSet<usize>, weight: &BTreeMap<(usize, usize), usize>) -> Vec<usize> {
    let n = nodes.len();
    // 원 묶음이 든 폴더("" = 맨 위)와 파일 수. None = 접지 않는 원(맨 위 묶음 · 따로 꺼낸 HTTP 받는 모듈 · 바탕)
    let mut home: Vec<Option<String>> = nodes.iter().enumerate().map(|(i, (d, _))| (foldable(d, fixed) && !base.contains(&i)).then(|| common_dir(&parts[d]).to_string())).collect();
    let mut size: Vec<usize> = nodes.iter().map(|x| x.1.len()).collect();
    let mut of: Vec<usize> = (0..n).collect();
    loop {
        let roots: Vec<usize> = (0..n).map(|i| head(&mut of, i)).collect();
        let columns = crowded(&roots, stage, base, weight);
        let mut near: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for &(a, b) in weight.keys().filter(|(a, b)| roots[*a] != roots[*b] && !base.contains(a) && !base.contains(b)) {
            near.entry(roots[a]).or_default().insert(roots[b]);
            near.entry(roots[b]).or_default().insert(roots[a]);
        }
        let mut best: Option<Pick> = None;
        for column in columns.values() {
            for (at, &a) in column.iter().enumerate() {
                for &b in &column[at + 1..] {
                    let (Some(x), Some(y)) = (&home[a], &home[b]) else { continue };
                    let module = module_of(x, modules);
                    if module != module_of(y, modules) {
                        continue;
                    }
                    let both = [x.clone(), y.clone()];
                    let shared = common_dir(&both);
                    let depth = if shared.is_empty() { 0 } else { shared.matches('/').count() + 1 };
                    let same = near[&a].intersection(&near[&b]).count();
                    let all = near[&a].union(&near[&b]).filter(|&&r| r != a && r != b).count();
                    let alike = (same * 1000).checked_div(all).unwrap_or(0);
                    let score = (depth, alike, std::cmp::Reverse(size[a] + size[b]));
                    if best.as_ref().is_none_or(|x| score > x.0) {
                        best = Some((score, a, b, shared.to_string()));
                    }
                }
            }
        }
        let Some((_, a, b, shared)) = best else { break };
        join(&mut of, a, b);
        let first = head(&mut of, a);
        size[first] = size[a] + size[b];
        home[first] = Some(shared);
    }
    (0..n).map(|i| head(&mut of, i)).collect()
}

/// 묶음대로 원을 합친다. 합친 원의 id = 묶은 폴더를 모두 품은 폴더 — 그 폴더 아래에 다른 원이 남아 있고 그 폴더 바로 아래 파일이
/// 이 묶음에 없으면, 파일이 가장 많은 원의 것. 돌려주는 것 = 옛 원 번호 → 새 원 번호.
fn regroup(nodes: &mut Vec<Node<'_>>, parts: &mut Parts, group_of: &[usize]) -> Vec<usize> {
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, g) in group_of.iter().enumerate() {
        groups.entry(*g).or_default().push(i);
    }
    let mut made: Vec<(String, Vec<String>, Vec<usize>)> = Vec::new();
    for members in groups.into_values() {
        let mut by_size = members.clone();
        by_size.sort_by_key(|&i| (std::cmp::Reverse(nodes[i].1.len()), nodes[i].0.clone()));
        let dirs: Vec<String> = by_size.iter().flat_map(|&i| parts[&nodes[i].0].clone()).collect();
        let id = if members.len() == 1 {
            nodes[members[0]].0.clone()
        } else {
            let top = common_dir(&dirs);
            let others = (0..nodes.len()).filter(|j| !members.contains(j)).any(|j| parts[&nodes[j].0].iter().any(|p| inside(p, top)));
            if !top.is_empty() && (!others || dirs.iter().any(|d| d == top)) { top.to_string() } else { nodes[by_size[0]].0.clone() }
        };
        made.push((id, dirs, members));
    }
    made.sort_by(|a, b| a.0.cmp(&b.0));
    let mut moved = vec![0; nodes.len()];
    let old = std::mem::take(nodes);
    parts.clear();
    for (at, (id, dirs, members)) in made.into_iter().enumerate() {
        let mut files = Vec::new();
        for i in members {
            moved[i] = at;
            files.extend(old[i].1.iter().copied());
        }
        files.sort_unstable();
        parts.insert(id.clone(), dirs);
        nodes.push((id, files));
    }
    moved
}

/// 원의 규칙 — 깊은 폴더 먼저(처음 맞는 규칙이 원이라서). 합친 원은 폴더 깊이마다 규칙을 따로 둔다: 얕은 폴더를 가진 합친 원이
/// 그 안쪽에 따로 남은 원의 파일을 가로채지 않게. 깊이는 폴더 이름으로 센다(묶음 이름에 든 '/' 를 세면 그 안쪽 원보다 앞선다).
/// 파일 원(files)은 그 파일 하나만 맞는 틀이다.
fn circle_rules(nodes: &[Node<'_>], parts: &Parts, files: &BTreeSet<String>, stage: impl Fn(usize) -> String, labels: &[String]) -> Vec<Value> {
    let mut placed: Vec<(std::cmp::Reverse<usize>, &str, usize, Vec<&str>)> = Vec::new();
    for (i, (id, _)) in nodes.iter().enumerate() {
        let mut deep: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
        for d in &parts[id] {
            deep.entry(d.matches('/').count() + usize::from(!d.is_empty())).or_default().push(d);
        }
        placed.extend(deep.into_iter().map(|(depth, dirs)| (std::cmp::Reverse(depth), id.as_str(), i, dirs)));
    }
    // 파일이 모두 파일 원으로 나간 폴더도 제 규칙은 둔다 — 나중에 그 폴더에 생긴 파일이 앉을 자리(원은 파일이 있을 때만 생긴다)
    let mut bare: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, (id, _)) in nodes.iter().enumerate().filter(|(_, n)| files.contains(&n.0)) {
        let dir = id.rsplit_once('/').map_or("", |x| x.0);
        if !parts.values().flatten().any(|d| d == dir) {
            bare.entry(dir).or_insert(i);
        }
    }
    placed.extend(bare.iter().map(|(dir, &i)| (std::cmp::Reverse(dir.matches('/').count() + usize::from(!dir.is_empty())), *dir, i, vec![*dir])));
    placed.sort();
    placed
        .iter()
        .map(|(_, id, i, dirs)| {
            let label = if bare.contains_key(id) { node_labels(&[*id]).remove(0) } else { labels[*i].clone() };
            let at = match dirs.as_slice() {
                [""] => json!("*"),
                [one] if files.contains(*one) => json!(one),
                [one] => json!(format!("{one}/")),
                many => json!(many.iter().map(|m| format!("{m}/")).collect::<Vec<_>>()),
            };
            json!({"match": at, "stage": stage(*i), "node": if id.is_empty() { "root" } else { id }, "label": label})
        })
        .collect()
}

/// 여러 층이 함께 부르는 바탕 — 부르는 쪽이 BASE_STAGES 층 이상에 걸치고 흐름에서 스스로는 아무것도 안 부르는 원. 흐름에 두면 앞 층마다 건너뛰는
/// 선이 들어와 그림을 덮으므로 흐름 밖에 둔다(그리로 가는 선은 코드 의존에 남는다). 바탕을 빼고 남는 선이 BASE_KEEP 보다 적으면 비운다.
fn shared_base(n: usize, calls: &BTreeMap<(usize, usize), usize>, stage: &[usize]) -> BTreeSet<usize> {
    let mut callers: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    let mut calls_out = vec![false; n];
    for &(a, b) in calls.keys() {
        callers[b].insert(stage[a]);
        calls_out[a] = true;
    }
    let base: BTreeSet<usize> = (0..n).filter(|&v| callers[v].len() >= BASE_STAGES && !calls_out[v]).collect();
    let kept = calls.keys().filter(|(a, b)| !base.contains(a) && !base.contains(b)).count();
    if kept < BASE_KEEP {
        BTreeSet::new()
    } else {
        base
    }
}

pub(crate) fn test_code(rel: &str) -> bool {
    static R: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    skipped(R.get_or_init(|| regex::Regex::new(TEST_CODE_RE).ok()).as_ref(), rel)
}

pub(crate) fn dev_code(rel: &str) -> bool {
    static R: std::sync::OnceLock<Option<regex::Regex>> = std::sync::OnceLock::new();
    test_code(rel) || skipped(R.get_or_init(|| regex::Regex::new(DEV_CODE_RE).ok()).as_ref(), rel)
}

pub(crate) fn skipped(re: Option<&regex::Regex>, rel: &str) -> bool {
    re.is_some_and(|r| r.is_match(rel))
}

/// `src/main/java/org/…` 의 꾸러미 폴더를 뺀 길 — 마지막 폴더만 남긴다. 그런 꼴이 아니거나 남는 것이 없으면 그대로.
fn without_packages(dir: &str) -> String {
    let parts: Vec<&str> = dir.split('/').collect();
    let root = parts.windows(3).position(|w| w[0] == "src" && matches!(w[1], "main" | "test") && matches!(w[2], "java" | "kotlin" | "scala"));
    let Some(at) = root else { return dir.to_string() };
    let mut kept = parts[..at].to_vec();
    if parts.len() > at + 3 {
        kept.extend(parts.last());
    }
    if kept.is_empty() { dir.to_string() } else { kept.join("/") }
}

/// 원 이름 = 폴더 끝 두 마디. 이름이 겹치는 원끼리는 겹치지 않을 때까지 앞 마디를 더 붙인다
/// (`theme/basic/skin/board` 와 `mobile/skin/board` 가 둘 다 `skin/board` 로 보이지 않게).
/// 겹쳐서 늘릴 때는 자바 꼴 꾸러미 폴더를 뺀 길(`a/src/main/java/org/x/res` → `a/res`)에서 늘린다 — 이름이 길 전체가 되지 않게.
fn node_labels(dirs: &[&str]) -> Vec<String> {
    let tail = |dir: &str, n: usize| {
        let parts: Vec<&str> = dir.split('/').collect();
        parts[parts.len().saturating_sub(n)..].join("/")
    };
    let short: Vec<String> = dirs.iter().map(|d| without_packages(d)).collect();
    // 줄인 길끼리 같아지면 갈라낼 수 없으니 그것은 원래 길을 쓴다
    let short: Vec<&str> = short.iter().zip(dirs).map(|(s, d)| if short.iter().filter(|o| *o == s).count() == 1 { s.as_str() } else { *d }).collect();
    let mut path: Vec<&str> = dirs.to_vec();
    let mut depth = vec![2; dirs.len()];
    loop {
        let labels: Vec<String> = path.iter().zip(&depth).map(|(d, n)| if d.is_empty() { "맨 위 파일".to_string() } else { tail(d, *n) }).collect(); // i18n:data
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for l in &labels {
            *seen.entry(l.as_str()).or_default() += 1;
        }
        let mut grew = false;
        for (i, l) in labels.iter().enumerate() {
            if seen[l.as_str()] > 1 && path[i] != short[i] {
                path[i] = short[i];
                grew = true;
            } else if seen[l.as_str()] > 1 && depth[i] < path[i].split('/').count() {
                depth[i] += 1;
                grew = true;
            }
        }
        if !grew {
            return labels;
        }
    }
}

/// 코드 원 규칙에 안 걸린 읽지 않는 파일(설정 · 문서 · 그림만 든 폴더)은 한 원에 — 폴더마다 원을 만들면 코드 지도가 문서 폴더에 묻힌다.
/// 맨 뒤 규칙이라 코드 원의 폴더에 든 파일은 그 원에 앉는다. 남는 것이 없으면 None.
fn unread_rule(rules: &[Value], rest: &[&str], stage: String) -> Option<Value> {
    let mut by: BTreeMap<&str, usize> = BTreeMap::new();
    for f in rest {
        let segs: Vec<&str> = f.split('/').collect();
        if !rules.iter().any(|r| crate::rules::matches_any(r, &segs)) {
            *by.entry(f.split_once('/').map_or("", |(top, _)| top)).or_default() += 1;
        }
    }
    let mut tops: Vec<(&str, usize)> = by.into_iter().collect();
    tops.sort_by_key(|(top, n)| (std::cmp::Reverse(*n), *top));
    let at: Vec<String> = tops.iter().map(|(top, _)| if top.is_empty() { "*".to_string() } else { format!("{top}/") }).collect();
    let names: Vec<String> = tops.iter().map(|(top, _)| if top.is_empty() { "맨 위 파일".to_string() } else { top.to_string() }).collect(); // i18n:data
    let label = match names.as_slice() {
        [] => return None,
        [one] => one.clone(),
        many => group_label(many),
    };
    Some(json!({"match": at, "stage": stage, "node": UNREAD_NODE, "label": label}))
}

/// 맨 위 `scripts/` · `docs/` 가 곁 도구인가 — 코드의 작은 몫(3분의 1 아래)이고 밖에서 부르는 곳이 없다
fn tool_scripts(files: &[String], pairs: &[CodePair]) -> bool {
    let skip = regex::Regex::new(SKIP_RE).ok();
    let Ok(tools) = regex::Regex::new(SCRIPTS_RE) else { return false };
    let kept = files.iter().filter(|f| !skipped(skip.as_ref(), f));
    let (inside, all) = kept.fold((0, 0), |(i, n), f| (i + usize::from(tools.is_match(f)), n + 1));
    inside > 0 && inside * 3 < all && !pairs.iter().any(|(a, b, _)| tools.is_match(b) && !tools.is_match(a) && !skipped(skip.as_ref(), a))
}

/// 흐름에서 뺄 파일의 틀
pub(crate) fn skip_text(scripts: bool) -> String {
    if scripts { format!("{SKIP_RE}|{SCRIPTS_RE}") } else { SKIP_RE.to_string() }
}

/// 흐름에서 뺀 파일이 앉는 '흐름 밖' 원들
pub(crate) fn aside_groups(scripts: bool) -> Vec<Value> {
    ASIDE.iter().filter(|a| scripts || a.0 != "+scripts").map(|(node, label, re, why)| json!({"node": node, "label": label, "re": re, "why": format!("{why} {AUTO}")})).collect()
}

/// 자동 초안의 층 설명 — 규칙 글에는 이것만 두고, 숫자가 든 설명은 지도를 지을 때 짓는다(describe).
fn stage_what() -> String {
    format!("앞 층이 부르고 뒤 층을 부른다 — 부르는 방향으로만 나눈 층 {AUTO}") // i18n:data
}

/// 자동 초안 — 폴더를 원으로, 부르는 방향을 층으로. 돌려주는 것 = flow 규칙.
/// files = 읽개가 읽는 파일(원과 층을 정한다). unread = 읽지 않는 파일(자리만 잡는다).
pub fn auto(files: &[String], unread: &[String], pairs: &[CodePair]) -> Value {
    auto_with(files, unread, pairs, &[])
}

/// 원의 단계와 바탕 원 — (단계, 바탕, 원 사이 선의 무게)
fn layout(nodes: &[Node<'_>], pairs: &[CodePair], wired: &[CodePair], packs: &Packs) -> Layout {
    let weight = circle_weights(nodes, pairs);
    let node_of: HashMap<&str, usize> = nodes.iter().enumerate().flat_map(|(i, (_, fs))| fs.iter().map(move |f| (*f, i))).collect();
    // 원 사이 HTTP 부름 — 양쪽으로 다 있으면 차례를 정하지 않는다
    let asked: BTreeSet<(usize, usize)> = wired.iter().filter_map(|(a, b, _)| Some((*node_of.get(a.as_str())?, *node_of.get(b.as_str())?))).filter(|(a, b)| a != b).collect();
    let http: BTreeSet<(usize, usize)> = asked.iter().copied().filter(|(a, b)| !asked.contains(&(*b, *a))).collect();
    let first = stage_order(nodes.len(), &weight);
    let mut base = shared_base(nodes.len(), &weight, &first);
    // 요청을 받는 서버는 여러 층이 함께 쓰는 바탕이 아니다
    base.retain(|i| !asked.iter().any(|(_, to)| to == i));
    let mut stage = if base.is_empty() {
        first
    } else {
        let flow: BTreeMap<(usize, usize), usize> = weight.iter().filter(|((a, b), _)| !base.contains(a) && !base.contains(b)).map(|(k, w)| (*k, *w)).collect();
        stage_order(nodes.len(), &flow)
    };
    push_receivers(&mut stage, &http, &weight);
    let banded = separate(nodes, &weight, &http, &base, packs, &stage);
    let used = banded.is_some();
    if let Some(banded) = banded {
        stage = banded;
    }
    (stage, base, weight, used)
}

/// 꾸러미 = 빌드 선언(PACKAGE_RE)이 든 폴더. 파일의 꾸러미 = 그 위쪽 폴더 가운데 가장 바깥의 꾸러미("" = 어느 꾸러미에도 안 든 것 · 뿌리 선언의 몫).
struct Packs {
    dirs: BTreeSet<String>,
}

impl Packs {
    /// 꾸러미를 가르지 않는 판 — 옛 배치
    fn none() -> Packs {
        Packs { dirs: BTreeSet::new() }
    }

    fn new(files: &[String], unread: &[String]) -> Packs {
        let (Ok(decl), Ok(skip)) = (regex::Regex::new(PACKAGE_RE), regex::Regex::new(PACKAGE_SKIP_RE)) else { return Packs { dirs: BTreeSet::new() } };
        let dirs = files.iter().chain(unread).filter(|f| decl.is_match(f) && !skip.is_match(f)).filter_map(|f| f.rsplit_once('/').map(|x| x.0.to_string())).collect();
        Packs { dirs }
    }

    fn of<'f>(&self, file: &'f str) -> &'f str {
        file.match_indices('/').map(|(at, _)| &file[..at]).find(|d| self.dirs.contains(*d)).unwrap_or("")
    }

    /// 원의 꾸러미 = 파일이 가장 많은 꾸러미(같으면 이름 차례)
    fn of_circle<'f>(&self, files: &[&'f str]) -> &'f str {
        let mut count: BTreeMap<&str, usize> = BTreeMap::new();
        for f in files {
            *count.entry(self.of(f)).or_default() += 1;
        }
        count.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map_or("", |x| *x.0)
    }
}

pub(crate) fn is_screen(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, e)| SCREEN_EXTS.contains(&e))
}

/// 두 원이 서로 부르면 더 많이 부르는 쪽(같으면 둘 다)의 방향만 — 지도의 선과 시작점이 쓰는 방향
fn leading_of(weight: &BTreeMap<(usize, usize), usize>) -> BTreeSet<(usize, usize)> {
    weight.iter().filter(|((a, b), w)| **w >= weight.get(&(*b, *a)).copied().unwrap_or(0)).map(|(k, _)| *k).collect()
}

/// 꾸러미 단계 몫 — 위 단계 폭(wide)을 합이 cap 이하가 되게 줄인다. 하나씩은 남긴다. 단계 칸이 모자라면 None.
fn band_room(wide: &[usize], cap: usize) -> Option<Vec<usize>> {
    let total: usize = wide.iter().sum();
    if wide.len() > cap {
        return None;
    }
    if total <= cap {
        return Some(wide.to_vec());
    }
    let mut room: Vec<usize> = wide.iter().map(|d| ((*d as f64 * cap as f64 / total as f64).round() as usize).max(1)).collect();
    while room.iter().sum::<usize>() > cap {
        let at = (0..room.len()).filter(|&k| room[k] > 1).max_by_key(|&k| (room[k], std::cmp::Reverse(k)))?;
        room[at] -= 1;
    }
    Some(room)
}

/// 꾸러미 안에서 단계를 k 개로 줄인다 — 이웃한 두 단계 사이의 앞 → 뒤 선의 무게가 가장 적은 곳부터 합친다. 돌려주는 것 = 옛 단계 → 새 차례.
fn squeeze(members: &[usize], stage: &[usize], lead: &BTreeMap<(usize, usize), usize>, http: &BTreeSet<(usize, usize)>, k: usize) -> BTreeMap<usize, usize> {
    let mut groups: Vec<BTreeSet<usize>> = members.iter().map(|&i| stage[i]).collect::<BTreeSet<_>>().into_iter().map(|s| BTreeSet::from([s])).collect();
    while groups.len() > k.max(1) {
        // HTTP 선은 지도에서 가장 눈에 띄는 선이라 이웃 단계를 합칠 때 가장 나중에 잃는다
        let cost = |g: usize| lead.iter().filter(|((a, b), _)| members.contains(a) && members.contains(b) && groups[g].contains(&stage[*a]) && groups[g + 1].contains(&stage[*b])).map(|(e, w)| if http.contains(e) { w + HTTP_COST } else { *w }).sum::<usize>();
        let at = (0..groups.len() - 1).min_by_key(|&g| (cost(g), g)).unwrap_or(0);
        let next = groups.remove(at + 1);
        groups[at].extend(next);
    }
    groups.iter().enumerate().flat_map(|(r, g)| g.iter().map(move |s| (*s, r))).collect()
}

/// 꾸러미(빌드 선언이 든 맨 바깥 폴더)가 둘 이상이면, 꾸러미마다 층을 세고 꾸러미를 부름 차례로 이어 붙인다 — 화면 꾸러미의 원과 서버 꾸러미의 원이
/// 같은 단계 열에 섞이지 않게. 꾸러미 안의 차례는 지금 단계를 그대로 따른다(단계를 줄여야 할 때만 이웃 단계를 합침).
/// 꾸러미 사이 앞뒤 = 부름이 한쪽으로 크게 기운 쪽이 앞, 부름이 없는 화면 꾸러미(화면 글 파일 4분의 1 이상)와 그 밖의 꾸러미는 화면이 앞.
/// 틀린 그림보다 안 그리기 — 이어 붙인 뒤 (단계 상한 안 · 섞인 원이 줄어듦 · 그려지는 선의 무게가 9할 아래로 줄지 않음 · HTTP 선이 앞 → 뒤로 남음)이 모두 맞을 때만 쓰고, 아니면 None.
fn separate(nodes: &[Node<'_>], weight: &BTreeMap<(usize, usize), usize>, http: &BTreeSet<(usize, usize)>, base: &BTreeSet<usize>, packs: &Packs, stage: &[usize]) -> Option<Vec<usize>> {
    if packs.dirs.is_empty() {
        return None;
    }
    let live: Vec<usize> = (0..nodes.len()).filter(|i| !base.contains(i)).collect();
    // 맨 위 파일 원(어느 꾸러미의 것도 아닌 시작 파일들)이 첫 단계에 있으면 그대로 첫 단계에 둔다 — 꾸러미를 가르는 데 끼지 않는다
    let top: BTreeSet<usize> = live.iter().copied().filter(|&i| nodes[i].0.is_empty() && stage[i] == 0).collect();
    let packed: Vec<usize> = live.iter().copied().filter(|i| !top.contains(i)).collect();
    let pack: BTreeMap<usize, &str> = packed.iter().map(|&i| (i, packs.of_circle(&nodes[i].1))).collect();
    let mut members: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (&i, &p) in &pack {
        members.entry(p).or_default().push(i);
    }
    if members.len() < 2 {
        return None;
    }
    let order: Vec<&str> = members.keys().copied().collect();
    let mut cross: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for (&(a, b), &x) in weight {
        if let (Some(&pa), Some(&pb)) = (pack.get(&a), pack.get(&b)) {
            if pa != pb {
                *cross.entry((pa, pb)).or_default() += x;
            }
        }
    }
    let said = |a: &str, b: &str| cross.get(&(a, b)).copied().unwrap_or(0);
    let mut ahead: BTreeSet<(&str, &str)> = BTreeSet::new();
    for &a in &order {
        for &b in order.iter().filter(|b| **b != a) {
            if said(a, b) > 0 && said(a, b) >= BAND_DOMINANT * said(b, a) {
                ahead.insert((a, b));
            }
        }
    }
    let reaches = |from: &str, to: &str, ahead: &BTreeSet<(&str, &str)>| -> bool {
        let (mut seen, mut todo) = (BTreeSet::from([from]), vec![from]);
        while let Some(x) = todo.pop() {
            for &(_, q) in ahead.iter().filter(|(p, _)| *p == x) {
                if seen.insert(q) {
                    todo.push(q);
                }
            }
        }
        seen.contains(to)
    };
    // 부름이 없는 쌍은 화면 꾸러미가 앞
    let screen: BTreeMap<&str, bool> = members
        .iter()
        .map(|(p, ms)| {
            let files: Vec<&str> = ms.iter().flat_map(|&i| nodes[i].1.iter().copied()).collect();
            (*p, files.iter().filter(|f| is_screen(f)).count() * 4 >= files.len().max(1) && files.iter().any(|f| is_screen(f)))
        })
        .collect();
    for &a in &order {
        for &b in order.iter().filter(|b| **b != a) {
            if screen[a] && !screen[b] && said(a, b) == 0 && said(b, a) == 0 && !reaches(a, b, &ahead) && !reaches(b, a, &ahead) {
                ahead.insert((a, b));
            }
        }
    }
    let mut level: BTreeMap<&str, usize> = order.iter().map(|p| (*p, 0)).collect();
    for _ in 0..=order.len() {
        let mut moved = false;
        for &(a, b) in &ahead {
            if level[b] < level[a] + 1 {
                level.insert(b, level[a] + 1);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    // 앞 · 뒤가 고리를 이루면 차례를 정할 수 없다
    if level.values().any(|&l| l >= order.len()) {
        return None;
    }
    let mut depth: BTreeMap<&str, usize> = BTreeMap::new();
    for (p, ms) in &members {
        depth.insert(*p, ms.iter().map(|&i| stage[i]).collect::<BTreeSet<_>>().len());
    }
    let levels = level.values().max().map_or(0, |m| m + 1);
    let wide: Vec<usize> = (0..levels).map(|l| order.iter().filter(|p| level[**p] == l).map(|p| depth[*p]).max().unwrap_or(0)).collect();
    let room = band_room(&wide, BAND_STAGES)?;
    let lead: BTreeMap<(usize, usize), usize> = leading_of(weight).into_iter().filter(|(a, b)| !base.contains(a) && !base.contains(b)).map(|e| (e, weight[&e])).collect();
    let mut out = stage.to_vec();
    for (p, ms) in &members {
        let l = level[*p];
        let off: usize = room[..l].iter().sum();
        let rank: BTreeMap<usize, usize> = if depth[*p] > room[l] {
            squeeze(ms, stage, &lead, http, room[l])
        } else {
            ms.iter().map(|&i| stage[i]).collect::<BTreeSet<_>>().into_iter().enumerate().map(|(r, s)| (s, r)).collect()
        };
        for &i in ms {
            out[i] = off + rank[&stage[i]];
        }
    }
    // 쓰지 않는 칸을 뺀다
    let used: BTreeSet<usize> = packed.iter().map(|&i| out[i]).collect();
    let squeezed: HashMap<usize, usize> = used.iter().enumerate().map(|(r, s)| (*s, r)).collect();
    for &i in &packed {
        out[i] = squeezed[&out[i]];
    }
    for &i in &top {
        out[i] = 0;
    }
    // 새 배치가 나은지 — 섞인 원 수 · 그려지는 선의 무게 · HTTP 선
    let mixed = |st: &[usize]| -> usize {
        let mut columns: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &i in &packed {
            columns.entry(st[i]).or_default().push(i);
        }
        columns
            .values()
            .filter(|c| c.len() >= 2)
            .map(|c| {
                let mut files: BTreeMap<&str, usize> = BTreeMap::new();
                for &i in c {
                    *files.entry(pack[&i]).or_default() += nodes[i].1.len();
                }
                let main = files.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map(|x| *x.0);
                c.iter().filter(|&&i| Some(pack[&i]) != main).count()
            })
            .sum()
    };
    let drawn = |st: &[usize]| lead.iter().filter(|((a, b), _)| st[*b] > st[*a]).map(|(_, w)| *w).sum::<usize>();
    let kept = http.iter().filter(|(a, b)| !base.contains(a) && !base.contains(b)).all(|(a, b)| stage[*b] <= stage[*a] || out[*b] > out[*a]);
    let wide_enough = used.len() <= BAND_STAGES;
    (wide_enough && kept && mixed(&out) < mixed(stage) && drawn(&out) * BAND_KEEP_DEN >= drawn(stage) * BAND_KEEP_NUM).then_some(out)
}

/// 원마다의 단계 · 바탕 · 접을 묶음 한 벌 — 꾸러미 띠를 쓴 것과 안 쓴 것을 견주려고 한 벌로 묶는다.
struct Arranged {
    stage: Vec<usize>,
    base: BTreeSet<usize>,
    /// 원마다 접어 합친 묶음의 첫 원
    alike: Vec<usize>,
    /// 꾸러미 띠를 실제로 썼는가
    banded: bool,
}

impl Arranged {
    /// 접은 뒤 남는 원 수
    fn circles(&self) -> usize {
        self.alike.iter().collect::<BTreeSet<_>>().len()
    }

    /// plain(꾸러미 띠를 안 쓴 판)보다 원을 1할 넘게 더 접었거나 그려지는 선의 무게가 1할 넘게 줄었는가
    fn worse_than(&self, plain: &Arranged, weight: &BTreeMap<(usize, usize), usize>) -> bool {
        self.circles() * BAND_KEEP_DEN < plain.circles() * BAND_KEEP_NUM || self.drawn(weight) * BAND_KEEP_DEN < plain.drawn(weight) * BAND_KEEP_NUM
    }

    /// plain 에서 제 원끼리 선이 있던 꾸러미가 통째로 지도 밖으로 나갔는가(그 꾸러미의 어느 원에도 선이 없다). pack = 원마다 제 꾸러미("" 는 꾸러미가 아니다).
    /// 꾸러미 띠는 단계 상한에 맞추려고 단계를 합친다. 다른 꾸러미와 부름이 없는 작은 꾸러미가 한 단계로 합쳐지면 선이 하나도 안 남는데,
    /// 그 무게가 전체의 1할이 안 돼 worse_than 은 받아들인다.
    fn loses_package(&self, plain: &Arranged, weight: &BTreeMap<(usize, usize), usize>, pack: &[&str]) -> bool {
        let left: BTreeSet<&str> = self.lines(weight).flat_map(|((a, b), _)| [pack[a], pack[b]]).collect();
        plain.lines(weight).any(|((a, b), _)| pack[a] == pack[b] && !pack[a].is_empty() && !left.contains(pack[a]))
    }

    /// 접은 뒤 앞 → 뒤 단계로 그려지는 선의 무게
    fn drawn(&self, weight: &BTreeMap<(usize, usize), usize>) -> usize {
        self.lines(weight).map(|(_, w)| w).sum()
    }

    /// 접은 뒤 앞 → 뒤 단계로 그려지는 원 사이 부름과 그 무게
    fn lines<'w>(&'w self, weight: &'w BTreeMap<(usize, usize), usize>) -> impl Iterator<Item = ((usize, usize), usize)> + 'w {
        let (of, stage) = (&self.alike, &self.stage);
        weight.iter().filter(|((a, b), _)| of[*a] != of[*b] && !self.base.contains(a) && !self.base.contains(b) && stage[of[*b]] > stage[of[*a]]).map(|(k, w)| (*k, *w))
    }
}

/// 단계 · 바탕을 세고(붐비면 얽힌 형제를 한 덩어리로 보고 다시 센다) 붐비는 열을 접을 묶음을 정한다. 원은 아직 합치지 않는다.
fn arrange(nodes: &[Node<'_>], parts: &Parts, fixed: &BTreeSet<String>, modules: &BTreeSet<&str>, pairs: &[CodePair], wired: &[CodePair], packs: &Packs) -> (Arranged, BTreeMap<(usize, usize), usize>) {
    let (mut stage, mut base, weight, mut banded) = layout(nodes, pairs, wired, packs);
    // 열이 붐비는 지도는 얽힌 형제를 한 덩어리로 보고 단계 · 바탕을 다시 센다(원은 합치지 않는다) — 안 그러면 한 꾸러미가
    // 여러 단계에 흩어져 차례가 흐려진다
    if !crowded(&(0..nodes.len()).collect::<Vec<_>>(), &stage, &base, &weight).is_empty() {
        let (mut knotted, mut whole) = (nodes.to_vec(), parts.clone());
        let moved = regroup(&mut knotted, &mut whole, &tangles(nodes, fixed, modules, &weight));
        let (k_stage, k_base, _, k_banded) = layout(&knotted, pairs, wired, packs);
        stage = moved.iter().map(|&k| k_stage[k]).collect();
        base = (0..nodes.len()).filter(|&i| k_base.contains(&moved[i])).collect();
        banded = k_banded;
    }
    // 원이 한눈에 안 읽히게 붐비는 열만 접는다
    let alike = fold_crowded(nodes, parts, fixed, modules, &stage, &base, &weight);
    (Arranged { stage, base, alike, banded }, weight)
}

/// wired = pairs 가운데 HTTP 로 확인된 (부른 파일, 받는 파일, 줄). 받는 모듈은 따로 원으로 보이고 부르는 쪽보다 뒤 단계에 앉는다.
fn auto_with(files: &[String], unread: &[String], pairs: &[CodePair], wired: &[CodePair]) -> Value {
    let scripts = tool_scripts(files, pairs);
    let skip_text = skip_text(scripts);
    let skip = regex::Regex::new(&skip_text).ok();
    let kept: Vec<&str> = files.iter().map(String::as_str).filter(|f| !skipped(skip.as_ref(), f)).collect();
    // 읽지 않는 파일로 가는 선은 원 · 층을 정하지 않는다 — 원을 쪼갤 차례(경계를 넘는 선 수)가 그림 · 설정 참조에 밀리지 않게
    let quiet: std::collections::HashSet<&str> = unread.iter().map(String::as_str).collect();
    let pairs: Vec<CodePair> = pairs.iter().filter(|(_, b, _)| !quiet.contains(b.as_str())).cloned().collect();
    let pairs = &pairs[..];
    let (mut nodes, mut merged) = split_nodes(&kept, pairs);
    let manifest = regex::Regex::new(BUILD_RE).ok();
    let modules: BTreeSet<&str> = files.iter().chain(unread).filter(|f| manifest.as_ref().is_some_and(|r| r.is_match(f))).filter_map(|f| f.rsplit_once('/').map(|x| x.0)).collect();
    let pulled = pull_entries(&mut nodes, &merged, wired, &modules);
    let packs = Packs::new(files, unread);
    let mut flat = open_flat(&mut nodes, &merged, pairs, node_budget(kept.len()));
    close_crowded(&mut nodes, &mut flat, &|nodes| layout(nodes, pairs, wired, &packs));
    let mut parts: Parts = nodes.iter().map(|(d, _)| (d.clone(), merged.get(d).cloned().unwrap_or_else(|| vec![d.clone()]))).collect();
    // 접지 않는 원 — 맨 위 묶음과 따로 꺼낸 HTTP 받는 모듈 · 파일 원
    let fixed: BTreeSet<String> = merged.keys().chain(&pulled).chain(&flat).cloned().collect();
    // 선 · 시작점에 쓰는 방향 — 두 원이 서로 부르면 더 많이 부르는 쪽(같으면 둘 다)
    let leading = leading_of;
    let (mut arranged, weight) = arrange(&nodes, &parts, &fixed, &modules, pairs, wired, &packs);
    // 틀린 그림보다 안 그리기 — 꾸러미 띠가 접은 뒤 원을 1할 넘게 더 접거나 그려지는 선의 무게를 1할 넘게 줄이거나,
    // 제 원끼리 부르던 꾸러미 하나가 통째로 지도에서 빠지면 옛 배치를 쓴다
    if arranged.banded {
        let (plain, _) = arrange(&nodes, &parts, &fixed, &modules, pairs, wired, &Packs::none());
        let pack: Vec<&str> = nodes.iter().map(|(_, fs)| packs.of_circle(fs)).collect();
        if arranged.worse_than(&plain, &weight) || arranged.loses_package(&plain, &weight, &pack) {
            arranged = plain;
        }
    }
    let Arranged { stage, base, alike, .. } = arranged;
    let moved = regroup(&mut nodes, &mut parts, &alike);
    let mut kept_stage = vec![0; nodes.len()];
    moved.iter().zip(&stage).for_each(|(&to, &k)| kept_stage[to] = k);
    let stage = kept_stage;
    let base: BTreeSet<usize> = base.into_iter().map(|i| moved[i]).collect();
    // 맨 위 폴더끼리 합친 원은 한 폴더 이름으로 부를 수 없어 묶음 이름을 쓴다
    for (id, dirs) in parts.iter().filter(|(_, d)| d.len() > 1 && common_dir(d).is_empty()) {
        merged.entry(id.clone()).or_insert_with(|| dirs.clone());
    }
    let weight = circle_weights(&nodes, pairs);
    let edges_all = leading(&weight);
    let edges: BTreeSet<(usize, usize)> = edges_all.iter().filter(|(a, b)| !base.contains(a) && !base.contains(b)).copied().collect();
    // 바탕은 층을 매기는 데서 빠지고 맨 끝 층에 앉는다
    let n_stages = (0..nodes.len()).filter(|i| !base.contains(i)).map(|i| stage[i]).max().map_or(1, |m| m + 1);
    let stage_of = |i: usize| if base.contains(&i) { n_stages - 1 } else { stage[i] };
    let sid = |k: usize| format!("s{}", k + 1);
    let mut labels = node_labels(&nodes.iter().map(|n| n.0.as_str()).collect::<Vec<_>>());
    let twice = |name: &str| flat.iter().filter(|f| f.rsplit('/').next() == Some(name)).count() > 1;
    for (label, (dir, _)) in labels.iter_mut().zip(&nodes) {
        if let Some(members) = merged.get(dir) {
            *label = group_label(members);
        } else if let Some(name) = dir.rsplit('/').next().filter(|name| flat.contains(dir) && !twice(name)) {
            *label = name.to_string(); // 파일 원은 파일 이름만
        }
    }
    // 층 이름 = 그 층의 큰 원 둘(파일 수 차례) — "2층" 만으로는 무엇이 있는지 모른다. 묶은 원은 둘이어도 "첫 폴더 외 N"(' · ' 가 겹치지 않게).
    let big = |k: usize| -> String {
        let mut mine: Vec<usize> = (0..nodes.len()).filter(|i| stage_of(*i) == k && edges.iter().any(|(a, b)| a == i || b == i)).collect();
        mine.sort_by_key(|i| (std::cmp::Reverse(nodes[*i].1.len()), nodes[*i].0.clone()));
        let short = |i: usize| merged.get(&nodes[i].0).map_or_else(|| labels[i].clone(), |m| format!("{} 외 {}", m[0], m.len() - 1)); // i18n:data
        mine.iter().take(2).map(|i| short(*i)).collect::<Vec<_>>().join(" · ")
    };
    let stages: Vec<Value> = (0..n_stages)
        .map(|k| {
            // 번호는 화면이 붙인다(01 · 02 …). 첫 층 = 들머리(앞에서 아무도 안 부름), 끝 층 = 바탕(부르기만 받음).
            // 바탕 원을 따로 뺀 지도의 끝 층은 그냥 가장 깊은 층이라 '바탕' 이라 부르지 않는다(바탕은 흐름 밖 띠에 있다).
            let role = if k == 0 { Some("들머리") } else if k + 1 == n_stages && base.is_empty() { Some("바탕") } else { None }; // i18n:data
            let label = [role.map(String::from), Some(big(k)).filter(|x| !x.is_empty())].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let label = if label.is_empty() { format!("{}층", k + 1) } else { label }; // i18n:data
            // auto = 지어 준 이름. 이름 · 설명을 손대지 않은 단계는 지도를 지을 때 센 것으로 보인다(describe)
            json!({"id": sid(k), "label": label, "desc": stage_what(), "auto": label})
        })
        .collect();
    let key = |dir: &str| if dir.is_empty() { "root".to_string() } else { dir.to_string() };
    let mut rules = circle_rules(&nodes, &parts, &flat, |i| sid(stage_of(i)), &labels);
    let rest: Vec<&str> = unread.iter().map(String::as_str).filter(|f| !skipped(skip.as_ref(), f)).collect();
    let quiet = unread_rule(&rules, &rest, sid(n_stages - 1));
    rules.extend(quiet);
    // 갈래 시작 = 앞 층에서 불리지 않으면서 뒤 층을 부르는 원(첫 층이 아니어도)
    let forward: Vec<&(usize, usize)> = edges.iter().filter(|(a, b)| stage_of(*b) > stage_of(*a)).collect();
    let (calls, called): (BTreeSet<usize>, BTreeSet<usize>) = (forward.iter().map(|e| e.0).collect(), forward.iter().map(|e| e.1).collect());
    let start: Vec<String> = (0..nodes.len()).filter(|i| calls.contains(i) && !called.contains(i)).map(|i| format!("{}:{}", sid(stage_of(i)), key(&nodes[i].0))).collect();
    let pass: Map<String, Value> = (0..n_stages).map(|k| (sid(k), json!(format!("이 층을 거치지 않고 바로 부른다 {AUTO}")))).collect(); // i18n:data
    // 바탕 원 · 부름이 바탕으로만 가는 원은 선이 없는 까닭을 여기서 단다(settle 이 '확인된 부름이 없다' 로 덮지 않게)
    let at = |i: usize| format!("{}:{}", sid(stage_of(i)), key(&nodes[i].0));
    let touching: BTreeSet<usize> = edges_all.iter().filter(|(a, b)| base.contains(a) || base.contains(b)).flat_map(|(a, b)| [*a, *b]).collect();
    let flowing: BTreeSet<usize> = edges.iter().flat_map(|(a, b)| [*a, *b]).collect();
    let mut alone = Map::new();
    for i in 0..nodes.len() {
        if base.contains(&i) {
            alone.insert(at(i), json!(BASE_WHY));
        } else if touching.contains(&i) && !flowing.contains(&i) {
            alone.insert(at(i), json!(BASE_ONLY_WHY));
        }
    }
    let mut derive = json!({"lanes": {"inherit_from": sid(0)}});
    if !base.is_empty() {
        derive["skip"] = json!(base.iter().map(|i| at(*i)).collect::<Vec<_>>());
    }
    // 지금 뺄 파일이 없어도 둔다(나중에 생긴 시험 파일이 앉을 자리). 파일이 하나도 없는 저장소에는 두지 않는다
    let aside: Vec<Value> = if files.is_empty() && unread.is_empty() { Vec::new() } else { aside_groups(scripts) };
    json!({
        "_doc": format!("{AUTO} 폴더를 원으로, 부르는 방향을 층으로 놓은 첫 그림 — 단계의 뜻과 차례는 다듬어야 한다"), // i18n:data
        "skip_re": skip_text,
        "stages": stages,
        "lanes": [{"id": "calls", "label": "부름 흐름", "desc": format!("앞 층이 뒤 층을 부른다 {AUTO}"), "start": start, "end": (0..n_stages).map(sid).collect::<Vec<_>>()}], // i18n:data
        "rules": rules,
        "aside": aside,
        "derive": derive,
        "edges": [],
        "pass": {"*": pass},
        "alone": alone,
    })
}

/// 폴더 경로의 구실 — 끝 마디부터 거슬러 올라가며 처음 아는 이름.
fn role_of(dir: &str) -> Option<&'static str> {
    dir.trim_matches('/').rsplit('/').find_map(|seg| {
        let seg = seg.to_ascii_lowercase();
        ROLES.iter().find(|(_, names)| names.contains(&seg.as_str())).map(|(role, _)| *role)
    })
}

/// 구실을 말해 주지 않는 폴더 낱말
const EMPTY_WORDS: [&str; 15] = ["src", "main", "java", "kotlin", "org", "com", "net", "io", "lib", "app", "modules", "packages", "crates", "pkg", "internal"];

/// 폴더의 마지막 뜻 있는 마디 — 단계 이름에 쓴다. src · java 처럼 뜻 없는 마디는 건너뛰고, 다 그런 마디면 마지막 마디.
fn short_name(dir: &str) -> &str {
    dir.rsplit('/').find(|seg| !EMPTY_WORDS.contains(seg)).unwrap_or_else(|| dir.rsplit('/').next().unwrap_or(dir))
}

/// 갈래에서 부르기만 하는 원 가운데 파일이 가장 많은 것과, 거기서 닿는 불리기만 하는 원 가운데 파일이 가장 많은 것의 이름 — "시작 → 끝". 고리뿐이면 None
fn lane_ends(edges: &[(&str, &str)], nodes: &[Value]) -> Option<String> {
    let largest = |ids: &BTreeSet<&str>| nodes.iter().filter(|n| ids.contains(s(&n["id"]))).min_by_key(|n| (std::cmp::Reverse(n["files"].as_u64().unwrap_or(0)), s(&n["id"])));
    let (from, to): (BTreeSet<&str>, BTreeSet<&str>) = edges.iter().copied().unzip();
    let first = largest(&from.difference(&to).copied().collect())?;
    let (mut reach, mut todo) = (BTreeSet::from([s(&first["id"])]), vec![s(&first["id"])]);
    while let Some(at) = todo.pop() {
        todo.extend(edges.iter().filter(|e| e.0 == at).map(|e| e.1).filter(|b| reach.insert(b)));
    }
    let last = largest(&reach.into_iter().filter(|n| !from.contains(n)).collect())?;
    Some(format!("{} → {}", s(&first["label"]), s(&last["label"])))
}

/// 시작과 끝을 댈 수 없는 갈래의 이름
fn plain_lane(i: usize) -> String {
    if i == 0 { "부름 흐름".to_string() } else { format!("부름 흐름 {}", i + 1) } // i18n:data
}

/// 자동 초안이 지은 갈래 이름(auto)을 지금 선으로 다시 짓는다 — 코드가 바뀌어 끝에 닿지 않게 됐는데 옛 이름이 남지 않게
fn name_lanes(rules: &Value, flow: &mut Value) {
    let mut names: Vec<(usize, String)> = Vec::new();
    for (i, lane) in arr(&flow["lanes"]).iter().enumerate() {
        if !arr(&rules["lanes"]).iter().any(|r| r["id"] == lane["id"] && !r["auto"].is_null() && r["auto"] == r["label"]) {
            continue;
        }
        let edges: Vec<(&str, &str)> = arr(&flow["edges"]).iter().filter(|e| arr(&e["lanes"]).contains(&lane["id"])).map(|e| (s(&e["source"]), s(&e["target"]))).collect();
        // 선이 다 사라졌거나 고리뿐이면 끝을 댈 수 없다
        names.push((i, lane_ends(&edges, arr(&flow["nodes"])).unwrap_or_else(|| plain_lane(i))));
    }
    for (i, name) in names {
        flow["lanes"][i]["label"] = json!(name);
    }
}

/// 자동 초안 단계의 이름과 설명을 지금 지도에서 센 사실로 바꿔 보인다. 지도를 지을 때마다 부른다(mapbuild) — 규칙 글에 숫자를 굳히면
/// 파일이 늘어도 규칙을 다시 짓기 전까지 설명이 낡는다. rules = 흐름 규칙, flow = 방금 지은 흐름(원 · 선 · 시험 · 단계).
/// 손대지 않은 것만 바꾼다: 단계에 `auto`(초안이 지은 이름)가 있고, 이름은 label 이 그것 그대로일 때, 설명은 초안의 층 설명 그대로일 때.
/// 이름: 한 층 파일의 절반 넘게가 같은 구실의 폴더이면 구실 말, 아니면 그 층에서 파일이 가장 많은 원의 폴더 한 마디. 구실은 폴더 이름으로만 짐작한 것이라 설명에 그 폴더를 적는다.
/// 설명: 원 수 · 파일 수 · 앞 층에서 오는 선 · 뒤 층으로 가는 선 · 가장 많이 불리는 원 · 시험 파일 수.
pub(crate) fn describe(rules: &Value, flow: &mut Value, files_in: &IndexMap<String, Vec<String>>) {
    name_lanes(rules, flow);
    let written = arr(&rules["stages"]);
    if written.iter().all(|st| st["auto"].is_null()) {
        return;
    }
    let what = stage_what();
    let nodes: Vec<&Value> = arr(&flow["nodes"]).iter().filter(|n| n["alone"].is_null()).collect();
    let edges = arr(&flow["edges"]);
    let folders = |n: &Value| -> Vec<String> { arr(&n["prefixes"]).iter().map(|p| s(p).trim_end_matches('/').to_string()).collect() };
    // 원의 이름 = 화면에 보이는 원 이름표. 묶은 원의 이름표("a 외 N" · "a · b")는 첫 폴더 이름으로
    let circle_name = |n: &Value| -> String {
        let label = s(&n["label"]);
        match folders(n).first().filter(|_| label.contains(" 외 ") || label.contains(" · ")) { // i18n:data
            Some(f) => node_labels(&[f.as_str()])[0].clone(),
            None => label.to_string(),
        }
    };
    let callers = |id: &str| -> usize { edges.iter().filter(|e| s(&e["target"]) == id).map(|e| s(&e["source"])).collect::<BTreeSet<_>>().len() };
    let files_of = |n: &Value| n["files"].as_u64().unwrap_or(0);
    let has_base = !arr(&rules["derive"]["skip"]).is_empty();
    let mut taken: BTreeSet<&str> = BTreeSet::new(); // 앞 층이 쓴 구실 말 — 같은 말이 두 층 이름이 되지 않게
    let shown = arr(&flow["stages"]);
    let mut put: Vec<(usize, &str, String)> = Vec::new(); // (단계, 칸, 값) — 원 · 선을 다 읽은 뒤에 쓴다
    for (k, stage) in shown.iter().enumerate() {
        let id = s(&stage["id"]);
        let Some(rule) = written.iter().find(|st| s(&st["id"]) == id) else { continue };
        let name_auto = !rule["auto"].is_null() && rule["label"] == rule["auto"];
        let desc_auto = !rule["auto"].is_null() && s(&rule["desc"]) == what;
        let mine: Vec<&Value> = nodes.iter().copied().filter(|n| s(&n["stage"]) == id).collect();
        if mine.is_empty() || !(name_auto || desc_auto) {
            continue;
        }
        let files: u64 = mine.iter().map(|n| files_of(n)).sum();
        let in_lines = edges.iter().filter(|e| mine.iter().any(|n| e["target"] == n["id"])).count();
        let out_lines = edges.iter().filter(|e| mine.iter().any(|n| e["source"] == n["id"])).count();
        // 원마다의 시험 파일을 합친다 — 한 시험 파일이 두 원에 걸려도 한 번
        let tests: BTreeSet<&str> = mine.iter().flat_map(|n| arr(&flow["tests"][s(&n["id"])]["files"]).iter().map(s)).collect();
        // 구실: 원의 폴더를 모두 품은 폴더가 구실을 말하면 원의 파일 수만큼, 아니면 폴더마다 (원 파일 수 ÷ 원의 폴더 수) 만큼 표를 준다
        let mut votes: BTreeMap<&str, (f64, Vec<String>)> = BTreeMap::new();
        for n in &mine {
            let fs = folders(n);
            let whole = common_dir(&fs).to_string();
            let voters = if role_of(&whole).is_some() { vec![whole] } else { fs };
            let each = n["files"].as_f64().unwrap_or(0.0) / voters.len().max(1) as f64;
            for f in voters {
                if let Some(role) = role_of(&f) {
                    let v = votes.entry(role).or_default();
                    v.0 += each;
                    if v.1.len() < 3 && !v.1.contains(&f) {
                        v.1.push(f);
                    }
                }
            }
        }
        // 코드가 스스로 말하는 구실 — 화면 글 파일 · HTTP 를 받는 원 · SQL 파일이 그 층의 절반을 넘는가
        let listed: Vec<&str> = mine.iter().flat_map(|n| files_in.get(s(&n["id"])).into_iter().flatten().map(String::as_str)).collect();
        let half = |count: usize| !listed.is_empty() && count * 2 > listed.len();
        let ending = |ends: &[&str]| listed.iter().filter(|f| f.rsplit_once('.').is_some_and(|(_, e)| ends.contains(&e))).count();
        let received: BTreeSet<&str> = edges.iter().filter(|e| arr(&e["evidence"]).iter().any(|v| !v["to"].is_null())).map(|e| s(&e["target"])).collect();
        let receivers: Vec<&str> = mine.iter().map(|n| s(&n["id"])).filter(|id| received.contains(id)).collect();
        // 큰 원 하나가 부름 하나를 받는다고 층 전체가 '요청 받기' 는 아니다 — 원 수로도 절반을 넘어야 한다
        let serving: usize = if receivers.len() * 2 > mine.len() { receivers.iter().map(|id| files_in.get(*id).map_or(0, Vec::len)).sum() } else { 0 };
        let calls_in = edges.iter().filter(|e| mine.iter().any(|n| e["target"] == n["id"])).flat_map(|e| arr(&e["evidence"])).filter(|v| !v["to"].is_null()).count();
        let pages = ending(&["tsx", "jsx", "vue", "svelte"]);
        let tables = ending(&["sql"]);
        let stated: Option<(&str, String)> = if half(pages) {
            Some(("화면", format!("이름은 파일 종류로 정함: 화면 글 파일 {pages}"))) // i18n:data
        } else if half(serving) {
            Some(("요청 받기", format!("이름은 HTTP 선으로 정함: 받는 부름 근거 {calls_in}"))) // i18n:data
        } else if half(tables) {
            Some(("자료", format!("이름은 파일 종류로 정함: SQL 파일 {tables}"))) // i18n:data
        } else {
            None
        };
        // 손으로 지은 이름의 단계는 구실 말을 쓰지 않으니 뒤 층의 몫을 가로채지 않는다
        let stated = stated.filter(|(role, _)| name_auto && !taken.contains(role));
        taken.extend(stated.as_ref().map(|(role, _)| *role));
        let top_role = votes.iter().filter(|(role, _)| name_auto && stated.is_none() && !taken.contains(*role)).max_by(|a, b| a.1 .0.total_cmp(&b.1 .0).then(b.0.cmp(a.0))).filter(|(_, v)| v.0 * 2.0 > files as f64);
        taken.extend(top_role.map(|(role, _)| *role));
        if name_auto {
            let name = match stated.as_ref().map(|r| r.0).or(top_role.map(|(role, _)| *role)) {
                Some(role) => role.to_string(),
                None => {
                    // 그 층에서 가장 큰 자리를 차지하는 원(파일 수 × 선 수)의 폴더 — 앞 층이 이미 쓴 이름이면 다음 원. 층은 부르는 방향으로
                    // 나눈 것이라, 파일이 많아도 선이 거의 없는 폴더(문서 · 예제 묶음)도 선만 많은 작은 폴더도 그 층을 말해 주지 않는다
                    let mut largest: Vec<&&Value> = mine.iter().collect();
                    let lines = |n: &Value| edges.iter().filter(|e| e["source"] == n["id"] || e["target"] == n["id"]).count() as u64;
                    largest.sort_by_key(|n| (std::cmp::Reverse(files_of(n) * lines(n)), std::cmp::Reverse(files_of(n)), s(&n["label"])));
                    let said = |name: &str| put.iter().any(|(_, key, text)| *key == "label" && text.rsplit(" · ").next() == Some(name));
                    let names: Vec<String> = largest.iter().map(|n| short_name(&circle_name(n)).to_string()).collect();
                    // src 처럼 뜻 없는 낱말만 남는 원은 다른 원이 있으면 이름으로 쓰지 않는다
                    let meant = || names.iter().filter(|name| !EMPTY_WORDS.contains(&name.as_str()));
                    meant().find(|name| !said(name)).or_else(|| meant().next()).or_else(|| names.first()).cloned().unwrap_or_default()
                }
            };
            let position = if k == 0 { Some("들머리") } else if k + 1 == shown.len() && !has_base { Some("바탕") } else { None }; // i18n:data
            put.push((k, "label", [position.map(String::from), Some(name)].into_iter().flatten().collect::<Vec<_>>().join(" · ")));
        }
        if desc_auto {
            let mut desc = format!("원 {} · 파일 {files} · 앞 층에서 오는 선 {in_lines} · 뒤 층으로 가는 선 {out_lines}", mine.len()); // i18n:data
            // 가장 많이 불리는 원 = 부르는 원이 가장 많은 원(같으면 파일 수 · 이름 차례) — 두 곳부터 적는다
            if let Some(n) = mine.iter().min_by_key(|n| (std::cmp::Reverse(callers(s(&n["id"]))), std::cmp::Reverse(files_of(n)), s(&n["label"]))) {
                let c = callers(s(&n["id"]));
                if c >= 2 {
                    let who = circle_name(n);
                    desc += &format!(" · 가장 많이 불리는 원 {who} ({c}곳)"); // i18n:data
                }
            }
            if !tests.is_empty() {
                desc += &format!(" · 시험 파일 {}", tests.len()); // i18n:data
            }
            if let Some((_, why)) = &stated {
                desc += &format!(" · {why}");
            }
            if let Some((_, (_, why))) = top_role {
                desc += &format!(" · 이름은 폴더 이름으로 짐작: {}", why.join(", ")); // i18n:data
            }
            put.push((k, "desc", format!("{desc} {AUTO}")));
        }
    }
    for (k, key, text) in put {
        flow["stages"][k][key] = json!(text);
    }
}

/// 지도를 한 번 만들어 보고, 선이 없는 원에 까닭을 달고 시작점에서 뺀다. 갈래를 못 받은 원은 시작점에 더한다.
fn settle(flow: &mut Value, data: &Value) {
    let lonely: Vec<String> = arr(&data["_stats"]["flow"]["errors"]).iter().filter_map(|e| s(e).strip_prefix("외딴 원(까닭 없음): flow:")).map(String::from).collect(); // i18n:data — links.rs 가 kof 로 지은 자료 글을 읽는다
    for id in &lonely {
        flow["alone"][id] = json!(format!("다른 원과 주고받는 확인된 부름이 없다 {AUTO}")); // i18n:data
    }
    // 타입만 가져오는 줄로만 불리는 원은 '불린다'고 시작점에서 빠지는데 흐름 선은 서지 않아 갈래를 못 받는다(그 원이 화면에서
    // 사라진다). 들어오는 선이 없는 원만 시작점에 더하면 그 뒤는 물려받는다
    let edges = arr(&data["flow"]["edges"]);
    let bare: BTreeSet<&str> = arr(&data["_stats"]["flow"]["errors"]).iter()
        .filter_map(|e| s(e).strip_prefix("갈래 없는 선: ")?.split(" → ").next()) // i18n:data — links.rs 가 kof 로 지은 자료 글을 읽는다
        .filter(|from| !edges.iter().any(|e| s(&e["target"]) == *from))
        .collect();
    if let Some(start) = flow["lanes"][0]["start"].as_array_mut() {
        start.retain(|n| !lonely.iter().any(|l| l == s(n)));
        start.extend(bare.iter().map(|n| json!(n.trim_start_matches("flow:"))));
    }
    // 원 사이 확인된 부름이 하나도 없으면 부름 갈래도 두지 않는다 — 실을 선이 없는 갈래다(셸 · 설정뿐인 저장소)
    if arr(&data["flow"]["edges"]).is_empty() {
        flow["lanes"] = json!([]);
    } else {
        split_lanes(flow, edges, arr(&data["flow"]["nodes"]));
    }
}

/// 서로 이어지지 않은 덩어리마다 갈래를 따로 둔다 — 한 갈래가 여러 조각이면 검사(check)가 '끊어진 조각' 으로 막는다.
/// 바탕을 흐름에서 빼면 바탕으로만 이어 주던 덩어리가 떨어져 나오므로 그때 생긴다. 큰 덩어리가 첫 갈래(calls)다.
/// 갈래 이름 = 그 덩어리의 시작 원 → 끝 원(파일이 가장 많은 것) — "부름 흐름 2" 로는 무엇의 흐름인지 모른다.
fn split_lanes(flow: &mut Value, edges: &[Value], nodes: &[Value]) {
    let mut up: HashMap<&str, &str> = HashMap::new();
    fn find<'a>(up: &mut HashMap<&'a str, &'a str>, x: &'a str) -> &'a str {
        let p = *up.entry(x).or_insert(x);
        if p == x {
            return x;
        }
        let r = find(up, p);
        up.insert(x, r);
        r
    }
    for e in edges {
        let (a, b) = (find(&mut up, s(&e["source"])), find(&mut up, s(&e["target"])));
        up.insert(a, b);
    }
    let mut parts: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for n in up.keys().copied().collect::<Vec<_>>() {
        let r = find(&mut up, n);
        parts.entry(r).or_default().insert(n);
    }
    let mut parts: Vec<BTreeSet<&str>> = parts.into_values().collect();
    if parts.len() < 2 {
        return;
    }
    parts.sort_by_key(|p| (std::cmp::Reverse(p.len()), p.iter().next().copied()));
    let ends_of = |part: &BTreeSet<&str>| lane_ends(&edges.iter().map(|e| (s(&e["source"]), s(&e["target"]))).filter(|e| part.contains(e.0)).collect::<Vec<_>>(), nodes);
    let (first, given): (Value, Vec<String>) = (flow["lanes"][0].clone(), arr(&flow["lanes"][0]["start"]).iter().map(|n| s(n).to_string()).collect());
    let lanes: Vec<Value> = parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            let mut start: Vec<String> = given.iter().filter(|n| part.contains(format!("flow:{n}").as_str())).cloned().collect();
            if start.is_empty() {
                start = part.iter().filter(|n| !edges.iter().any(|e| s(&e["target"]) == **n)).map(|n| n.trim_start_matches("flow:").to_string()).collect();
            }
            if i == 0 {
                // 선이 없는 원의 시작점도 첫 갈래에 둔다
                start.extend(given.iter().filter(|n| !parts.iter().any(|p| p.contains(format!("flow:{n}").as_str()))).cloned());
            }
            let mut lane = first.clone();
            lane["id"] = json!(if i == 0 { "calls".to_string() } else { format!("calls{}", i + 1) });
            lane["label"] = json!(ends_of(part).unwrap_or_else(|| plain_lane(i)));
            lane["auto"] = lane["label"].clone();
            lane["start"] = json!(start);
            lane
        })
        .collect();
    flow["lanes"] = json!(lanes);
}

/// 확장자가 없는 파일을 세는 안쪽 표시(찍을 때 `tr` — 세는 차례가 언어에 따라 바뀌지 않게 늘 이 글로 센다)
const NO_EXT: &str = "(확장자 없음)"; // i18n:data

fn ext(f: &str) -> &str {
    let name = f.rsplit('/').next().unwrap_or(f);
    name.rsplit_once('.').map_or(NO_EXT, |(_, e)| e)
}

/// 딸린 파일이 많은 차례로 위에서 TOP 개.
fn top<'a>(m: &HashMap<&'a str, BTreeSet<&'a str>>, only: &dyn Fn(&str) -> bool) -> Vec<(&'a str, usize)> {
    let mut rows: Vec<(&str, usize)> = m.iter().filter(|(f, _)| only(f)).map(|(f, set)| (*f, set.len())).collect();
    rows.sort_by_key(|(f, n)| (std::cmp::Reverse(*n), *f));
    rows.truncate(TOP);
    rows
}

/// 요약의 한 줄에 적는 원의 자리 수 · 원 이름의 글자 수 — 맨 위 폴더 수백 개를 묶은 원 하나가 요약을 다 차지하지 않게
const PLACES: usize = 24;
const ID_CHARS: usize = 100;

fn short_id(id: &str) -> String {
    let id = id.trim_start_matches("flow:");
    match id.char_indices().nth(ID_CHARS) {
        Some((at, _)) => format!("{}…", &id[..at]),
        None => id.to_string(),
    }
}

/// AI 에게 줄 요약 — 무엇이 있고, 어디서 시작하고, 무엇이 무엇을 부르는지. entries = 들머리 목록을 대신할 글(`map brief` 는 파일을 읽어 더 잘 안다)
pub(crate) fn brief(repo: &str, files: &[String], unread: &[String], pairs: &[CodePair], data: &Value, entries: Option<&str>) -> String {
    use std::fmt::Write as _;
    let skip = regex::Regex::new(SKIP_RE).ok();
    let kept: BTreeSet<&str> = files.iter().map(String::as_str).filter(|f| !skipped(skip.as_ref(), f)).collect();
    let mut out = String::new();
    let mut by_ext: BTreeMap<&str, usize> = BTreeMap::new();
    for f in &kept {
        *by_ext.entry(ext(f)).or_default() += 1;
    }
    let mut exts: Vec<(&str, usize)> = by_ext.into_iter().collect();
    exts.sort_by_key(|(e, n)| (std::cmp::Reverse(*n), *e));
    let ext_text = exts.iter().map(|(e, n)| format!("{} {n}", if *e == NO_EXT { tr("(확장자 없음)") } else { e.to_string() })).collect::<Vec<_>>().join(" · ");
    let _ = writeln!(out, "{}", trf("# {} — 흐름 지도 요약\n색인된 코드 파일 {}(시험 · 생성물로 뺀 것 {}) · {}", &[&repo, &kept.len(), &(files.len() - kept.len()), &ext_text]));
    let _ = writeln!(out, "{}", trf("읽지 않는 파일 {}개(설정 · 문서 · 그림 · 읽개가 모르는 언어)는 원의 파일 수에만 들고 아래 부름 · 파일 목록에는 없다 — 필요하면 저장소에서 직접 본다.\n\n## 자동 초안의 원(단계 · 원 · 파일 수 · 담은 자리)", &[&unread.len()]));
    for n in arr(&data["flow"]["nodes"]) {
        let at = arr(&n["prefixes"]);
        let more = if at.len() > PLACES { format!(" … +{}", at.len() - PLACES) } else { String::new() };
        let _ = writeln!(out, "- {} · {} · {} · {}{more}", s(&n["stage"]), short_id(s(&n["id"])), n["files"], at.iter().take(PLACES).map(s).collect::<Vec<_>>().join(" "));
    }
    let mut callers: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    let mut callees: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for (a, b, _) in pairs.iter().filter(|(a, b, _)| kept.contains(a.as_str()) && kept.contains(b.as_str())) {
        callers.entry(b).or_default().insert(a);
        callees.entry(a).or_default().insert(b);
    }
    if let Some(entries) = entries {
        out += entries;
    } else {
        let _ = writeln!(out, "{}", tr("\n## 들머리 후보 — 아무도 부르지 않는데 남을 부르는 파일(부르는 파일 수)"));
        for (f, n) in top(&callees, &|f| !callers.contains_key(f)) {
            let _ = writeln!(out, "- {f} ({n})");
        }
    }
    let _ = writeln!(out, "{}", tr("\n## 가운데서 여럿을 부르는 파일(부르는 파일 수)"));
    for (f, n) in top(&callees, &|f| callers.contains_key(f)) {
        let _ = writeln!(out, "- {f} ({n})");
    }
    let _ = writeln!(out, "{}", tr("\n## 가장 많이 불리는 파일(부르는 쪽 파일 수)"));
    for (f, n) in top(&callers, &|_| true) {
        let _ = writeln!(out, "- {f} ({n})");
    }
    let _ = writeln!(out, "{}", tr("\n## 원 사이 확인된 부름(무게 · 근거 한 줄) — 층과 무관하게 전부"));
    let mut deps: Vec<&Value> = arr(&data["_flow_code"]).iter().collect();
    deps.sort_by_key(|d| std::cmp::Reverse(d["weight"].as_i64().unwrap_or(0)));
    for d in deps.iter().take(TOP * 4) {
        let ev = &d["evidence"][0];
        let _ = writeln!(out, "- {} → {} ×{} ({}:{})", short_id(s(&d["source"])), short_id(s(&d["target"])), d["weight"], s(&ev["file"]), ev["line"]);
    }
    out
}

/// 명령줄 `draft` 의 끝에 붙는 다듬는 법
fn guide() -> String {
    tr(r#"
## 다듬는 법
규칙 파일은 {"<저장소>": {"flow": {…}}} 꼴이다. 위 요약과 실제 코드를 읽고 flow 를 고친 뒤 `code-lanesd check` 가 '통과'라고 할 때까지 되풀이한다.
- stages: [{id, label, desc}] — 프로그램이 실제로 돌 때의 차례(요청이 들어와 답이 나가기까지). 부르는 방향이 아니라 일이 흘러가는 차례다.
- rules: [{match, stage, node, label}] — 처음 맞는 규칙 하나가 그 파일의 원이다. match 는 "폴더/"(그 아래 전부) · "폴더/파일" · 목록. 시험 · 생성물은 {match, skip: true}.
- lanes: [{id, label, desc, start: ["단계:원"], end: [끝나도 되는 단계 id]}] — 서로 다른 일의 길(예: 읽기 / 쓰기).
- derive: {"lanes": {"inherit_from": "<첫 단계 id>"}} — 코드에서 확인된 부름 가운데 앞 단계 → 뒤 단계인 것을 선으로 그린다. 그대로 둔다.
- edges: [{lane, from: "단계:원", to: "단계:원", label, at: [{file, re}]}] — 코드 부름으로 안 잡히는 넘김(이름표로 찾아 부르기 · HTTP · 파일 · 큐). re 는 그 파일의 실제 한 줄에 맞는 정규식이어야 한다 — 안 맞으면 그 선은 그려지지 않는다.
- pass: {"*": {"<건너뛴 단계 id>": "왜 건너뛰는지"}} · alone: {"단계:원": "왜 선이 없는지"} — 까닭을 실제 코드에 맞게 적는다.
지킬 것: 읽지 않은 코드를 짐작으로 잇지 않는다. 근거 줄을 못 찾은 선은 넣지 않는다. 파일을 skip 으로 숨겨 검사를 넘기지 않는다.
"#)
}

/// 자동 초안 한 벌 — 파일 · 부름 · 규칙(한 번 만들어 보고 손본 것) · 그 규칙으로 만든 지도.
pub(crate) struct Drafted {
    pub(crate) files: Vec<String>,
    pub(crate) unread: Vec<String>,
    pub(crate) pairs: Vec<CodePair>,
    flow: Value,
    pub(crate) data: Value,
}

pub(crate) fn drafted(graphs: &Path, repo: &str) -> Result<Drafted, String> {
    let crate::mapbuild::FilePairs { code: mut files, unread, pairs, .. } = crate::mapbuild::file_pairs(graphs, repo)?;
    files.retain(|f| !f.starts_with(".code-lanes/")); // 지도 규칙 파일 자신
    // 코드에서 두 끝이 확인된 HTTP 부름도 원을 나누고 층을 매기는 데 쓴다 — 지도의 선은 규칙의 derive.routes 로 긋는다
    let skip = regex::Regex::new(&skip_text(tool_scripts(&files, &pairs))).ok();
    let kept: Vec<String> = files.iter().filter(|f| !skipped(skip.as_ref(), f)).cloned().collect();
    let wires = crate::mapbuild::wires_of(graphs, repo, &kept, &files, &unread);
    let wired: Vec<CodePair> = wires.iter().map(|w| (w.file.clone(), w.to.clone(), Some(i64::from(w.line)))).collect();
    let mut flow = if wired.is_empty() {
        auto(&files, &unread, &pairs)
    } else {
        let mut flow = auto_with(&files, &unread, &pairs.iter().chain(&wired).cloned().collect::<Vec<_>>(), &wired);
        flow["derive"]["routes"] = json!(true);
        flow
    };
    let mut memo = crate::links::Memo::with_wired(wires);
    let first = crate::mapbuild::build(graphs, repo, &json!({"flow": flow}), json!("draft"), &mut memo)?;
    settle(&mut flow, &first);
    let data = crate::mapbuild::build(graphs, repo, &json!({"flow": flow}), json!("draft"), &mut memo)?;
    // 규칙에 적는 이름도 지금 지도에 보이는 이름으로 — 규칙 파일을 읽는 사람이 화면과 같은 이름을 본다(그 뒤에도 지도를 지을 때마다 다시 센다)
    for (st, shown) in flow["stages"].as_array_mut().into_iter().flatten().zip(arr(&data["flow"]["stages"])) {
        st["label"] = shown["label"].clone();
        st["auto"] = shown["label"].clone();
    }
    Ok(Drafted { files, unread, pairs, flow, data })
}

/// `draft --out` 이 쓰는 것 그대로 {<저장소>: {"flow": …}} — 손 규칙이 없는 프로젝트를 서버 안에서 올릴 때.
pub fn auto_rules(graphs: &Path, repo: &str) -> Result<Value, String> {
    Ok(json!({repo: {"flow": drafted(graphs, repo)?.flow}}))
}

/// 명령줄(`draft` · `check`)이 찍는 글의 언어 — `CODE_LANES_LANG` 을 정했고 알아볼 수 있을 때만 그것을 따른다.
/// 안 정했으면 지금 기본 그대로(옛 방식은 한국어 — 바이트까지 같다). 서버가 올리는 자동 초안 규칙(`auto_rules`)은 언어와 상관없이 같다.
fn cli_lang() -> Lang {
    std::env::var("CODE_LANES_LANG").ok().and_then(|v| Lang::parse(&v)).unwrap_or_else(i18n::current)
}

pub fn draft(graphs: &Path, repo: &str, out: Option<&Path>) -> Result<(), String> {
    i18n::with(cli_lang(), || draft_in(graphs, repo, out))
}

fn draft_in(graphs: &Path, repo: &str, out: Option<&Path>) -> Result<(), String> {
    let Drafted { files, unread, pairs, flow, data } = drafted(graphs, repo)?;
    print!("{}{}", brief(repo, &files, &unread, &pairs, &data, None), guide());
    if let Some(path) = out {
        let text = serde_json::to_string_pretty(&json!({repo: {"flow": flow}})).map_err(|e| e.to_string())?;
        std::fs::write(path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("{}", trf("자동 초안 → {}", &[&path.display()]));
    }
    Ok(())
}

/// 고칠 것 목록과 요약 한 줄. files = 읽개가 읽는 파일 — 자리 없는 파일 셈은 이것만 센다(읽지 않는 파일이 섞여도 통과 · 실패가 안 바뀌게).
pub(crate) fn findings(conf: &Value, files: &[String], data: &Value) -> (Vec<String>, String) {
    let fconf = &conf["flow"];
    if !crate::index::truthy(fconf) {
        return (vec![tr("흐름 규칙(flow)이 없다")], String::new());
    }
    let mut todo = Vec::new();
    let stages: BTreeSet<&str> = arr(&fconf["stages"]).iter().map(|st| s(&st["id"])).collect();
    for rule in arr(&fconf["rules"]).iter().filter(|r| r.get("stage").is_some_and(|st| !stages.contains(s(st)))) {
        todo.push(trf("규칙의 단계가 stages 에 없다: {} (match {})", &[&s(&rule["stage"]), &rule["match"]]));
    }
    let nodes: BTreeSet<&str> = arr(&data["flow"]["nodes"]).iter().map(|n| s(&n["id"]).trim_start_matches("flow:")).collect();
    for edge in arr(&fconf["edges"]) {
        for end in ["from", "to"] {
            if !nodes.contains(s(&edge[end])) {
                todo.push(trf("손 선의 {} 가 없는 원이다: {}", &[&end, &s(&edge[end])]));
            }
        }
    }
    let stats = &data["_stats"]["flow"];
    todo.extend(arr(&stats["errors"]).iter().map(|e| i18n::show(s(e))));
    todo.extend(arr(&stats["missing"]).iter().map(|m| trf("근거 파일이 없다: {}", &[&Value::String(i18n::show(s(m)))])));
    for (lane, st) in stats["lanes"].as_object().into_iter().flatten() {
        todo.extend(arr(&st["errors"]).iter().map(|e| trf("갈래 {}: {}", &[lane, &i18n::show(s(e))])));
    }
    let counted: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    let skip = crate::rules::Skip::of(fconf);
    let hidden = |f: &str| skip.hit(f) || crate::rules::classify(&fconf["rules"], None, f).skip;
    // aside 원에 앉은 것은 '건너뜀'으로만 센다
    let aside = !arr(&fconf["aside"]).is_empty();
    let placed: BTreeSet<&str> = data["_flow_files"].as_object().into_iter().flatten().flat_map(|(_, rows)| arr(rows).iter().map(|r| s(&r[0]))).filter(|f| counted.contains(f) && !(aside && hidden(f))).collect();
    let lost: Vec<&str> = files.iter().map(String::as_str).filter(|f| !placed.contains(f) && !hidden(f)).collect();
    let n_hidden = files.iter().filter(|f| hidden(f)).count();
    let share = lost.len() as f64 / (placed.len() + lost.len()).max(1) as f64;
    if share > UNPLACED_OK {
        todo.push(trf("자리 없는 파일이 {}% 다(5% 까지) — rules 에 더하거나, 시험 · 생성물이면 skip", &[&format!("{:.0}", share * 100.0)]));
    }
    let edges = arr(&data["flow"]["edges"]);
    let mut line = if fconf["from_project"] == true {
        // 저장소의 규칙 파일 — 안내가 말하는 원의 수(선이 있는 것)와 같게, 지도 아래 놓이는 원은 따로 센다
        let on_map = edges.iter().chain(arr(&data["flow"]["inner"])).flat_map(|e| [s(&e["source"]), s(&e["target"])]).collect::<BTreeSet<&str>>().len();
        trf("지도의 원 {} + 지도 아래 {} · 선 {} · 파일 {} = 자리 잡음 {} + 건너뜀 {} + 자리 없음 {}", &[&on_map, &(nodes.len() - on_map.min(nodes.len())), &edges.len(), &files.len(), &placed.len(), &n_hidden, &lost.len()])
    } else {
        trf("원 {} · 선 {} · 파일 {} = 자리 잡음 {} + 건너뜀 {} + 자리 없음 {}", &[&nodes.len(), &edges.len(), &files.len(), &placed.len(), &n_hidden, &lost.len()])
    };
    if !lost.is_empty() {
        line += &trf("\n자리 없는 파일: {}{}", &[&lost.iter().take(TOP * 2).copied().collect::<Vec<_>>().join(", "), &if lost.len() > TOP * 2 { " …" } else { "" }]);
    }
    (todo, line)
}

/// 규칙 검사 — 고칠 것이 없으면 true.
pub fn check(graphs: &Path, repo: &str, layers: &Path) -> Result<bool, String> {
    i18n::with(cli_lang(), || check_in(graphs, repo, layers))
}

fn check_in(graphs: &Path, repo: &str, layers: &Path) -> Result<bool, String> {
    let rules: Value = std::fs::read(layers).map_err(|e| e.to_string()).and_then(|raw| serde_json::from_slice(&raw).map_err(|e| e.to_string())).map_err(|e| trf("규칙 {}: {}", &[&layers.display(), &e]))?;
    let conf = rules.get(repo).ok_or_else(|| trf("{} 에 {} 없음", &[&layers.display(), &repo]))?;
    let crate::mapbuild::FilePairs { code: files, unread, .. } = crate::mapbuild::file_pairs(graphs, repo)?;
    let data = crate::mapbuild::build(graphs, repo, conf, json!("check"), &mut Default::default())?;
    let (todo, line) = findings(conf, &files, &data);
    println!("{repo}: {line}");
    if !unread.is_empty() {
        println!("{}", trf("읽지 않는 파일 {}개는 위 셈에 넣지 않는다", &[&unread.len()]));
    }
    for item in &todo {
        println!("- {item}");
    }
    println!("{}", if todo.is_empty() { tr("통과") } else { trf("고칠 것 {} — 실패", &[&todo.len()]) });
    Ok(todo.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 손으로 돌리는 도구: `WIRES_DIR=<캐시> WIRES_REPO=<이름> WIRES_OUT=<파일> cargo test -p code-lanesd dump_wires -- --ignored` — 두 끝이 확인된 HTTP 부름을 시안(파이썬)이 읽게 내린다
    #[test]
    #[ignore]
    fn dump_wires() {
        let (dir, repo, out) = (std::env::var("WIRES_DIR").unwrap(), std::env::var("WIRES_REPO").unwrap(), std::env::var("WIRES_OUT").unwrap());
        let crate::mapbuild::FilePairs { code: files, unread, pairs, .. } = crate::mapbuild::file_pairs(Path::new(&dir), &repo).unwrap();
        let skip = regex::Regex::new(&skip_text(tool_scripts(&files, &pairs))).ok();
        let kept: Vec<String> = files.iter().filter(|f| !skipped(skip.as_ref(), f)).cloned().collect();
        let wires = crate::mapbuild::wires_of(Path::new(&dir), &repo, &kept, &files, &unread);
        let rows: Vec<Value> = wires.iter().map(|w| json!({"file": w.file, "line": w.line, "to": w.to})).collect();
        std::fs::write(out, serde_json::to_string_pretty(&rows).unwrap()).unwrap();
    }

    fn pair(a: &str, b: &str) -> CodePair {
        (a.to_string(), b.to_string(), Some(1))
    }

    /// 서버가 받는 규칙(auto_rules)은 `draft --out` 이 파일에 쓰는 것과 같다.
    #[test]
    fn auto_rules_equals_draft_out() {
        let d = std::env::temp_dir().join(format!("code-lanes-auto-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let out = d.join("r").join("graph-out");
        std::fs::create_dir_all(&out).unwrap();
        let link = |a: &str, b: &str| json!({"source": a, "target": b, "relation": "calls", "confidence": "EXTRACTED", "source_file": a, "source_location": "L1"});
        let graph = json!({"nodes": crate::refgraph::file_nodes(&["main.py", "web/app.py", "core/run.py"].map(String::from)),
            "links": [link("main.py", "web/app.py"), link("web/app.py", "core/run.py")], "built_at_commit": "c"});
        std::fs::write(out.join("graph.json"), graph.to_string()).unwrap();
        let path = d.join("rules.json");
        draft(&d, "r", Some(&path)).unwrap();
        let rules = auto_rules(&d, "r").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), serde_json::to_string_pretty(&rules).unwrap() + "\n");
        assert_eq!(rules["r"]["flow"]["stages"].as_array().map(Vec::len), Some(3), "{rules}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn folders_become_nodes_and_call_direction_becomes_stages() {
        let files: Vec<String> = ["main.py", "web/app.py", "core/run.py", "core/tests/test_run.py", "db/store.py", "util/a.py"].iter().map(|f| f.to_string()).collect();
        let pairs = vec![pair("main.py", "web/app.py"), pair("web/app.py", "core/run.py"), pair("core/run.py", "db/store.py"), pair("db/store.py", "core/run.py"), pair("core/tests/test_run.py", "core/run.py")];
        let flow = auto(&files, &[], &pairs);
        let stage = |node: &str| arr(&flow["rules"]).iter().find(|r| r["node"] == node).map(|r| s(&r["stage"]).to_string());
        assert_eq!((stage("root"), stage("web"), stage("core")), (Some("s1".into()), Some("s2".into()), Some("s3".into())));
        // 서로 부르는 둘은 한 층, 시험은 원이 아니다
        assert_eq!(stage("db"), stage("core"));
        assert_eq!(arr(&flow["rules"]).len(), 5);
        assert_eq!(flow["lanes"][0]["start"], json!(["s1:root"]));
    }

    /// 파일이 한 폴더에 평평하게 놓인 저장소는 많이 이어진 파일을 따로 원으로 — 부름이 원 하나에 묻히지 않는다
    #[test]
    fn a_flat_folder_opens_into_file_circles() {
        let mut files: Vec<String> = (0..40).map(|i| format!("lib/f{i:02}.py")).collect();
        files.push("run.py".into());
        // f00 → f01 → f02 → f03 사슬에 f04…f19 가 f03 을 부른다. f20… 은 아무것도 부르지 않는다
        let mut pairs = vec![pair("run.py", "lib/f00.py"), pair("lib/f00.py", "lib/f01.py"), pair("lib/f01.py", "lib/f02.py"), pair("lib/f02.py", "lib/f03.py")];
        pairs.extend((4..20).map(|i| pair(&format!("lib/f{i:02}.py"), "lib/f03.py")));
        let flow = auto(&files, &[], &pairs);
        let rule = |node: &str| arr(&flow["rules"]).iter().find(|r| r["node"] == node);
        let hub = rule("lib/f03.py").expect("가장 많이 이어진 파일은 원이다");
        assert_eq!((&hub["match"], &hub["label"]), (&json!("lib/f03.py"), &json!("f03.py")));
        // 사슬 넷과, f03 을 부르는 열여섯 가운데 한 단계에 들어갈 만큼만
        let opened = file_circles(&json!({ "flow": flow })).count();
        assert!((4..=FLAT_FILES).contains(&opened), "{opened}");
        assert_eq!(rule("lib").map(|r| &r["match"]), Some(&json!("lib/")), "나머지는 폴더 원에 남는다");
        assert!(rule("lib/f30.py").is_none(), "아무것과도 안 이어진 파일은 꺼내지 않는다");
        // 파일 규칙이 폴더 규칙보다 앞이어야 처음 맞는 규칙이 그 파일이 된다
        let at = |node: &str| arr(&flow["rules"]).iter().position(|r| r["node"] == node).unwrap();
        assert!(at("lib/f03.py") < at("lib"));
    }

    /// 파일 하나가 같은 폴더의 나머지를 다 불러오는 목록 폴더(`commands/index.js`)는 다른 원 사이 선이 이미 보이면 열지 않는다 —
    /// 열면 이름이 앞선 몇 개만 원이 된다. 다른 선이 거의 없는 저장소는 그대로 연다(안 그러면 지도가 빈다).
    #[test]
    fn a_registry_folder_stays_one_circle_when_the_map_already_shows_lines() {
        let mut files: Vec<String> = (0..40).map(|i| format!("commands/c{i:02}.js")).collect();
        files.extend(["commands/index.js", "bin/run.js"].map(String::from));
        let list: Vec<CodePair> = (0..40).map(|i| pair("commands/index.js", &format!("commands/c{i:02}.js"))).collect();
        let opened = |files: &[String], pairs: &[CodePair]| file_circles(&json!({"flow": auto(files, &[], pairs)})).count();
        let alone: Vec<CodePair> = list.iter().cloned().chain([pair("bin/run.js", "commands/index.js")]).collect();
        assert!(opened(&files, &alone) > 1, "나머지 선이 하나뿐이면 연다");
        // 여섯 폴더가 앞에서 뒤로 모두 부른다(원 사이 선 열다섯) + 들머리 하나
        let dirs = ["app", "core", "engine", "format", "store", "util"];
        files.extend(dirs.iter().map(|d| format!("{d}/x.js")));
        let mut pairs: Vec<CodePair> = (0..6).flat_map(|a| (a + 1..6).map(move |b| (a, b))).map(|(a, b)| pair(&format!("{}/x.js", dirs[a]), &format!("{}/x.js", dirs[b]))).collect();
        pairs.extend(list);
        pairs.extend([pair("bin/run.js", "app/x.js"), pair("core/x.js", "commands/index.js")]);
        assert_eq!(opened(&files, &pairs), 0);
        let stage = circle_stages(&auto(&files, &[], &pairs));
        assert!(stage["bin"] < stage["app"] && stage["core"] < stage["commands"], "{stage:?}");
    }

    /// 파일이 모두 파일 원으로 나간 폴더에도 규칙이 남아, 나중에 생긴 파일이 앉을 자리가 있다
    #[test]
    fn a_fully_opened_folder_keeps_its_rule() {
        let files: Vec<String> = ["main.go", "load.go", "run.go", "pkg/a.go", "pkg/b.go", "pkg/c.go"].map(String::from).to_vec();
        let pairs = [("main.go", "load.go"), ("main.go", "run.go"), ("load.go", "run.go"), ("pkg/a.go", "pkg/b.go"), ("pkg/b.go", "pkg/c.go"), ("pkg/a.go", "pkg/c.go")].map(|(a, b)| pair(a, b));
        let flow = auto(&files, &[], &pairs);
        let place = |f: &str| crate::rules::classify(&flow["rules"], None, f).key;
        assert_eq!((place("main.go").as_str(), place("new.go").as_str()), ("main.go", "root"), "{}", flow["rules"]);
        assert_eq!((place("pkg/a.go").as_str(), place("pkg/new.go").as_str()), ("pkg/a.go", "pkg"), "{}", flow["rules"]);
    }

    /// 파일 원이 한 단계에 몰리면 폴더로 되돌리고, 그 열의 진짜 폴더 원을 접지 않는다
    #[test]
    fn crowding_file_circles_go_back_to_their_folder() {
        let tops = ["auth", "billing", "cache", "email", "forms"];
        let mut files: Vec<String> = tops.iter().map(|t| format!("{t}/x.py")).collect();
        files.extend((0..8).map(|i| format!("core/m{i:02}.py")));
        let mut pairs: Vec<CodePair> = tops.iter().map(|t| pair(&format!("{t}/x.py"), "core/m00.py")).collect();
        pairs.extend((1..8).map(|i| pair(&format!("core/m{i:02}.py"), "core/m00.py")));
        let flow = auto(&files, &[], &pairs);
        let nodes: BTreeSet<&str> = arr(&flow["rules"]).iter().map(|r| s(&r["node"])).collect();
        assert!(tops.iter().all(|t| nodes.contains(t)), "{nodes:?}");
        assert!(file_circles(&json!({"flow": flow})).count() <= 1 + COLUMN_MAX - tops.len(), "{nodes:?}");
    }

    /// 부름이 폴더 사이로 드러나는 저장소는 그대로 폴더 원이다 · 틀로 못 쓰는 이름(`[id].tsx`)은 꺼내지 않는다
    #[test]
    fn folders_that_show_their_calls_stay_folders() {
        let files: Vec<String> = ["a/x.py", "a/y.py", "b/x.py", "b/y.py", "c/x.py"].map(String::from).to_vec();
        let pairs = [("a/x.py", "b/x.py"), ("a/y.py", "b/x.py"), ("a/y.py", "b/y.py"), ("b/x.py", "c/x.py"), ("b/y.py", "c/x.py"), ("a/x.py", "c/x.py"), ("a/x.py", "a/y.py")].map(|(a, b)| pair(a, b));
        assert_eq!(file_circles(&json!({"flow": auto(&files, &[], &pairs)})).count(), 0);
        let files: Vec<String> = ["p/[id].tsx", "p/a.tsx", "p/b.tsx"].map(String::from).to_vec();
        let pairs = [("p/[id].tsx", "p/a.tsx"), ("p/a.tsx", "p/b.tsx"), ("p/[id].tsx", "p/b.tsx")].map(|(a, b)| pair(a, b));
        let flow = json!({"flow": auto(&files, &[], &pairs)});
        assert!(file_circles(&flow).all(|f| !f.contains('[')), "{flow}");
    }

    /// 시험용 폴더 — dir 아래 하위 폴더마다 파일 열둘(원 하나씩).
    fn pack_files(dir: &str, subs: &[&str], ext: &str) -> Vec<String> {
        subs.iter().flat_map(|s| (0..12).map(move |i| format!("{dir}/{s}/f{i}.{ext}"))).collect()
    }

    /// 코드 원의 단계(1 부터) — 원 키 → 번호
    fn circle_stages(flow: &Value) -> BTreeMap<String, usize> {
        arr(&flow["rules"]).iter().filter(|r| !s(&r["node"]).starts_with('+')).map(|r| (s(&r["node"]).to_string(), s(&r["stage"]).trim_start_matches('s').parse().unwrap())).collect()
    }

    /// 화면 꾸러미(web)와 서버 꾸러미(server) — 둘 사이 선은 없다. 하위 폴더마다 원이고 앞 → 뒤로 세 단계.
    fn web_and_server() -> (Vec<String>, Vec<String>, Vec<CodePair>) {
        let mut files = pack_files("web", &["pages", "components", "api"], "tsx");
        files.extend(pack_files("server", &["handlers", "services", "store"], "go"));
        let unread = vec!["web/package.json".to_string(), "server/go.mod".to_string()];
        let pairs = vec![
            pair("web/pages/f0.tsx", "web/components/f0.tsx"), pair("web/components/f0.tsx", "web/api/f0.tsx"), pair("web/pages/f0.tsx", "web/api/f0.tsx"),
            pair("server/handlers/f0.go", "server/services/f0.go"), pair("server/services/f0.go", "server/store/f0.go"), pair("server/handlers/f0.go", "server/store/f0.go"),
        ];
        (files, unread, pairs)
    }

    /// 화면 꾸러미와 서버 꾸러미는 같은 단계 열에 섞이지 않고 화면이 앞이다.
    #[test]
    fn screen_and_server_packages_do_not_share_columns() {
        let (files, unread, pairs) = web_and_server();
        let stage = circle_stages(&auto(&files, &unread, &pairs));
        let (web, server): (Vec<usize>, Vec<usize>) = (stage.iter().filter(|(k, _)| k.starts_with("web")).map(|x| *x.1).collect(), stage.iter().filter(|(k, _)| k.starts_with("server")).map(|x| *x.1).collect());
        assert_eq!((web.len(), server.len()), (3, 3), "{stage:?}");
        assert!(web.iter().max() < server.iter().min(), "{stage:?}");
        // 꾸러미 안의 차례는 그대로다
        assert!(stage["web/pages"] < stage["web/components"] && stage["web/components"] < stage["web/api"], "{stage:?}");
        assert!(stage["server/handlers"] < stage["server/services"] && stage["server/services"] < stage["server/store"], "{stage:?}");
        // 같은 입력이면 같은 출력
        assert_eq!(auto(&files, &unread, &pairs), auto(&files, &unread, &pairs));
    }

    /// 선언 파일이 없으면(꾸러미를 알 수 없으면) 옛 배치 그대로 — 화면과 서버가 섞인다.
    #[test]
    fn without_package_declarations_the_old_layout_stays() {
        let (files, _, pairs) = web_and_server();
        let stage = circle_stages(&auto(&files, &[], &pairs));
        assert_eq!(stage["web/pages"], stage["server/handlers"], "{stage:?}");
    }

    /// 화면이 서버를 HTTP 로 부르면 받는 서버 원은 부른 화면 원보다 뒤이고, 서버 안의 다른 입구(받지 않는 원)도 화면과 한 열에 앉지 않는다.
    #[test]
    fn http_receiver_and_other_server_entries_follow_the_screen() {
        let (mut files, unread, mut pairs) = web_and_server();
        files.extend(pack_files("server", &["jobs"], "go"));
        pairs.push(pair("server/jobs/f0.go", "server/store/f0.go"));
        let wired = vec![("web/api/f0.tsx".to_string(), "server/handlers/f0.go".to_string(), Some(1))];
        let all: Vec<CodePair> = pairs.iter().chain(&wired).cloned().collect();
        let stage = circle_stages(&auto_with(&files, &unread, &all, &wired));
        let web: Vec<usize> = stage.iter().filter(|(k, _)| k.starts_with("web")).map(|x| *x.1).collect();
        let server: Vec<usize> = stage.iter().filter(|(k, _)| k.starts_with("server")).map(|x| *x.1).collect();
        assert!(web.iter().max() < server.iter().min(), "{stage:?}");
        assert!(stage["web/api"] < stage["server/handlers"], "{stage:?}");
    }

    /// 단계를 이어 붙이면 상한을 넘는 지도는 옛 배치 그대로 — 선이 줄어드는 그림을 내지 않는다.
    #[test]
    fn packages_too_deep_to_stack_keep_the_old_layout() {
        let chain = |dir: &str, ext: &str| -> (Vec<String>, Vec<CodePair>) {
            let subs = ["c0", "c1", "c2", "c3", "c4"];
            let files = pack_files(dir, &subs, ext);
            let pairs = subs.windows(2).map(|w| pair(&format!("{dir}/{}/f0.{ext}", w[0]), &format!("{dir}/{}/f0.{ext}", w[1]))).collect();
            (files, pairs)
        };
        let (mut files, mut pairs) = chain("web", "tsx");
        let (more, link) = chain("server", "go");
        files.extend(more);
        pairs.extend(link);
        let unread = vec!["web/package.json".to_string(), "server/go.mod".to_string()];
        assert_eq!(circle_stages(&auto(&files, &unread, &pairs)), circle_stages(&auto(&files, &[], &pairs)));
    }

    /// 다른 꾸러미와 부름이 없는 작은 꾸러미가 한 단계로 합쳐져 선이 다 없어질 배치는 쓰지 않는다 — 그 꾸러미가 지도에서 통째로 사라진다.
    #[test]
    fn a_band_that_drops_a_whole_package_is_not_used() {
        let mut files = pack_files("server", &["a", "b", "c", "d", "e"], "go");
        files.extend(pack_files("web", &["a", "b", "c"], "tsx"));
        files.extend(pack_files("tool", &["a", "b", "c"], "go"));
        let lines = |a: &str, b: &str, n: i64| -> Vec<CodePair> { (1..=n).map(|i| (a.to_string(), b.to_string(), Some(i))).collect() };
        // 서버가 화면을 싣고(server → web), 도구는 아무 꾸러미와도 부르지 않는다 — 5 + 3 + 2 단계를 일곱 칸에 넣으면 도구는 한 칸이다
        let pairs = |tool: i64| -> Vec<CodePair> {
            [("server/a/f0.go", "server/b/f0.go", 20), ("server/b/f0.go", "server/c/f0.go", 20), ("server/c/f0.go", "server/d/f0.go", 1), ("server/d/f0.go", "server/e/f0.go", 20),
                ("web/a/f0.tsx", "web/b/f0.tsx", 20), ("web/b/f0.tsx", "web/c/f0.tsx", 1), ("server/a/f0.go", "web/a/f0.tsx", 2), ("tool/a/f0.go", "tool/b/f0.go", tool)]
                .iter().flat_map(|(a, b, n)| lines(a, b, *n)).collect()
        };
        let unread = ["server/go.mod", "web/package.json", "tool/go.mod"].map(String::from);
        let stage = circle_stages(&auto(&files, &unread, &pairs(3)));
        assert!(stage["tool/a"] < stage["tool/b"], "{stage:?}");
        assert_eq!(stage, circle_stages(&auto(&files, &[], &pairs(3))));
        // 잃을 선이 없으면 꾸러미마다 제 칸에 앉는 배치 그대로다
        let stage = circle_stages(&auto(&files, &unread, &pairs(0)));
        assert!(stage["server/e"] < stage["web/a"], "{stage:?}");
    }

    /// 꾸러미가 하나뿐이면 아무것도 바뀌지 않는다.
    #[test]
    fn a_single_package_changes_nothing() {
        let (files, _, pairs) = web_and_server();
        let (web, pairs): (Vec<String>, Vec<CodePair>) = (files.into_iter().filter(|f| f.starts_with("web/")).collect(), pairs.into_iter().filter(|p| p.0.starts_with("web/")).collect());
        let one = vec!["web/package.json".to_string()];
        assert_eq!(circle_stages(&auto(&web, &one, &pairs)), circle_stages(&auto(&web, &[], &pairs)));
    }

    /// 서로 부르지 않는 서버 꾸러미 둘은 앞뒤가 없어 같은 열에 겹쳐 둔다(옛 배치 그대로).
    #[test]
    fn unrelated_server_packages_stay_overlaid() {
        let mut files = pack_files("alpha", &["api", "core", "db"], "go");
        files.extend(pack_files("beta", &["api", "core", "db"], "go"));
        let pairs: Vec<CodePair> = ["alpha", "beta"].iter().flat_map(|d| [pair(&format!("{d}/api/f0.go"), &format!("{d}/core/f0.go")), pair(&format!("{d}/core/f0.go"), &format!("{d}/db/f0.go"))]).collect();
        let unread = vec!["alpha/go.mod".to_string(), "beta/go.mod".to_string()];
        assert_eq!(circle_stages(&auto(&files, &unread, &pairs)), circle_stages(&auto(&files, &[], &pairs)));
    }

    /// 단계를 합칠 때는 사이 선이 가벼운 이웃부터, HTTP 선이 지나는 이웃은 맨 나중에.
    #[test]
    fn squeeze_merges_the_lightest_link_first() {
        let (members, stage) = ([0, 1, 2], [0, 1, 2]);
        let lead = BTreeMap::from([((0, 1), 100), ((1, 2), 5)]);
        let rank = squeeze(&members, &stage, &lead, &BTreeSet::new(), 2);
        assert_eq!(rank, BTreeMap::from([(0, 0), (1, 1), (2, 1)]));
        let rank = squeeze(&members, &stage, &lead, &BTreeSet::from([(1, 2)]), 2);
        assert_eq!(rank, BTreeMap::from([(0, 0), (1, 0), (2, 1)]));
    }

    /// 접은 뒤 원이 1할 넘게 줄거나 그려지는 선의 무게가 1할 넘게 줄면 꾸러미 띠를 버린다 — 딱 1할까지는 받는다.
    #[test]
    fn bands_that_fold_or_thin_the_map_by_more_than_a_tenth_are_dropped() {
        let weight: BTreeMap<(usize, usize), usize> = (0..9).map(|i| ((i, i + 1), if i == 0 { 1 } else { 10 })).collect();
        let arranged = |stage: Vec<usize>, alike: Vec<usize>| Arranged { stage, alike, base: BTreeSet::new(), banded: true };
        let identity: Vec<usize> = (0..10).collect();
        let plain = arranged(identity.clone(), identity.clone());
        assert_eq!((plain.circles(), plain.drawn(&weight)), (10, 81));
        // 가벼운 선 하나(1)만 묻히게 원 하나를 접으면 9/10 원 · 80/81 무게 — 받는다. 셋을 접으면 8/10 원 — 버린다
        let fold = |n: usize| arranged(identity.clone(), (0..10).map(|i| if i < n { 0 } else { i }).collect());
        assert!(!fold(2).worse_than(&plain, &weight), "{} {}", fold(2).circles(), fold(2).drawn(&weight));
        assert!(fold(3).worse_than(&plain, &weight));
        // 원은 그대로인데 두 원이 한 단계에 앉아 선 하나(10)가 안 그려지면 71/81 — 버린다. 아무것도 안 바뀌면 받는다.
        let same_column = arranged(vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 8], identity.clone());
        assert!(same_column.worse_than(&plain, &weight));
        assert!(!arranged(identity.clone(), identity).worse_than(&plain, &weight));
    }

    /// 어느 꾸러미에도 안 드는 맨 위 파일 원은 꾸러미 사이에 끼지 않고 첫 단계에 남는다 — 단계(열)가 하나 늘지 않는다.
    #[test]
    fn top_level_files_stay_in_the_first_column() {
        let (mut files, unread, mut pairs) = web_and_server();
        files.push("main.go".to_string());
        pairs.push(pair("main.go", "server/handlers/f0.go"));
        let flow = auto(&files, &unread, &pairs);
        let stage = circle_stages(&flow);
        assert_eq!(stage["root"], 1, "{stage:?}");
        assert_eq!(arr(&flow["stages"]).len(), 6, "{stage:?}");
        assert!(stage["web/api"] < stage["server/handlers"], "{stage:?}");
    }

    /// 읽지 않는 파일만 든 폴더(문서 · 그림)는 폴더마다 원을 늘리지 않고 맨 뒤 규칙 한 원에 모인다 — 코드 원의 규칙은 그대로다.
    #[test]
    fn folders_without_code_share_one_circle() {
        let files: Vec<String> = ["main.py", "core/run.py"].map(String::from).to_vec();
        let pairs = vec![pair("main.py", "core/run.py")];
        let mut unread: Vec<String> = (0..40).map(|i| format!("doc{i:02}/a.md")).collect();
        unread.extend(["README.md", "core/notes.md", "img/a.png", "img/b.png", "tests/data.csv"].map(String::from));
        let (with, without) = (auto(&files, &unread, &pairs), auto(&files, &[], &pairs));
        let rules = arr(&with["rules"]);
        let (last, code) = rules.split_last().unwrap();
        assert_eq!(code, arr(&without["rules"]), "코드 원 규칙은 그대로");
        // README.md 는 맨 위 원, core/notes.md 는 core 원에 앉고, tests/ 는 건너뛴다 — 남는 것은 코드 없는 폴더뿐
        assert_eq!((s(&last["node"]), s(&last["stage"]), s(&last["label"])), ("+unread", "s2", "img 외 40"));
        assert_eq!((arr(&last["match"]).len(), s(&last["match"][0])), (41, "img/"));
        // 코드가 하나도 없는 저장소도 올릴 수 있는 규칙이 나온다
        let only = auto(&[], &["README.md", "docs/a.md"].map(String::from), &[]);
        assert_eq!(arr(&only["stages"]).len(), 1);
        assert_eq!(only["rules"], json!([{"match": ["*", "docs/"], "stage": "s1", "node": "+unread", "label": "맨 위 파일 · docs"}]));
    }

    /// 읽지 않는 파일로 가는 선은 원을 가르지 않는다 — 원 상한이 빠듯해도 코드 원 규칙은 그 선이 없을 때와 같다.
    #[test]
    fn links_to_unread_files_split_no_circle() {
        let mut files: Vec<String> = ["a", "b"].iter().flat_map(|top| (0..33).map(move |i| format!("{top}/{}/f{i}.py", if i < 16 { "x" } else { "y" }))).collect();
        files.extend((0..25).map(|i| format!("s{i:02}/f.py")));
        let unread: Vec<String> = (0..5).map(|i| format!("img/{i}.png")).collect();
        let code = vec![pair("a/x/f0.py", "s00/f.py")];
        let mut with = code.clone();
        with.extend(unread.iter().map(|u| pair("b/x/f0.py", u)));
        assert_eq!(auto(&files, &unread, &with)["rules"], auto(&files, &unread, &code)["rules"]);
    }

    /// 시험 저장소 한 벌 — 코드 · 읽지 않는 파일 · (보내는, 받는, 관계) 줄로 graph.json 을 쓰고 자동 초안을 만든다. → (자리, 규칙, 지도)
    fn small(name: &str, code: &[&str], unread: &[&str], links: &[(&str, &str, &str)]) -> (std::path::PathBuf, Value, Value) {
        small_at(name, None, code, unread, links)
    }

    /// root = 원문이 든 폴더(줄 글을 보는 시험만). 없으면 빈 자리.
    fn small_at(name: &str, root: Option<&Path>, code: &[&str], unread: &[&str], links: &[(&str, &str, &str)]) -> (std::path::PathBuf, Value, Value) {
        let d = std::env::temp_dir().join(format!("code-lanes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let out = d.join("r").join("graph-out");
        std::fs::create_dir_all(&out).unwrap();
        let own = |fs: &[&str]| fs.iter().map(|f| f.to_string()).collect::<Vec<_>>();
        let mut nodes = crate::refgraph::file_nodes(&own(code));
        nodes.extend(crate::refgraph::unread_nodes(&own(unread)));
        let links: Vec<Value> = links.iter().map(|(a, b, rel)| json!({"source": a, "target": b, "relation": rel, "confidence": "EXTRACTED", "source_file": a, "source_location": "L1"})).collect();
        std::fs::write(out.join("graph.json"), json!({"nodes": nodes, "links": links, "built_at_commit": "c"}).to_string()).unwrap();
        // 뿌리가 있어야 흐름 지도를 그린다
        std::fs::write(out.join(".graph_root"), root.unwrap_or(&d).to_str().unwrap()).unwrap();
        let path = d.join("rules.json");
        draft(&d, "r", Some(&path)).unwrap();
        assert!(check(&d, "r", &path).unwrap(), "자동 초안이 검사를 통과한다");
        let conf: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let data = crate::mapbuild::build(&d, "r", &conf["r"], json!("t"), &mut Default::default()).unwrap();
        (d, conf["r"].clone(), data)
    }

    fn pairs_of(edges: &Value) -> Vec<(&str, &str)> {
        arr(edges).iter().map(|e| (s(&e["source"]).rsplit(':').next().unwrap_or(""), s(&e["target"]).rsplit(':').next().unwrap_or(""))).collect()
    }

    /// 원(키) → 그 원의 파일(차례대로).
    fn seated(data: &Value) -> BTreeMap<&str, Vec<&str>> {
        data["_flow_files"].as_object().into_iter().flatten().map(|(k, rows)| {
            let mut files: Vec<&str> = arr(rows).iter().map(|r| s(&r[0])).collect();
            files.sort_unstable();
            (k.rsplit(':').next().unwrap_or(""), files)
        }).collect()
    }

    /// 읽지 않는 파일로 가는 선은 부름이 아니라 갈래가 없어도 되고, 보내는 원에 갈래가 있으면 지도에 그어진다.
    /// 갈래가 없으면 그릴 자리가 없어 흐름 선에 싣지 않는다 — 코드 의존에는 남는다.
    #[test]
    fn a_line_into_unread_files_needs_no_category() {
        let (d, _, data) = small("quiet-line", &["a/x.css", "b/y.py", "c/z.py"], &["img/logo.png"],
            &[("b/y.py", "c/z.py", "calls"), ("a/x.css", "img/logo.png", "imports_from"), ("b/y.py", "img/logo.png", "imports_from")]);
        assert_eq!(pairs_of(&data["flow"]["edges"]), [("b", "+unread"), ("b", "c")]);
        assert!(pairs_of(&data["_flow_code"]).contains(&("a", "+unread")), "{}", data["_flow_code"]);
        assert_eq!(crate::links::off_screen(&data["flow"]), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 읽지 않는 파일로 가는 선만 가진 원도 화면에 남는다 — 그 선의 두 끝을 '선 있는 원'으로 세면 갈래 줄에도 흐름 밖에도 놓이지 않았다.
    #[test]
    fn a_line_that_cannot_be_drawn_hides_no_circle() {
        let (d, _, data) = small("quiet-only", &["Dockerfile", "app/main.py", "lib/util.py"], &["assets/logo.png"],
            &[("Dockerfile", "assets/logo.png", "imports_from"), ("app/main.py", "lib/util.py", "imports_from")]);
        assert_eq!(seated(&data).keys().copied().collect::<Vec<_>>(), ["+unread", "app", "lib", "root"]);
        assert_eq!(crate::links::off_screen(&data["flow"]), Vec::<String>::new(), "{}", data["flow"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 코드에서 두 끝이 확인된 HTTP 부름은 자동 초안이 층을 매기는 데 쓰고, 지도에는 부른 원에서 받는 원으로 바로 긋는다.
    #[test]
    fn a_confirmed_http_call_becomes_a_line() {
        let src = std::env::temp_dir().join(format!("code-lanes-wire-src-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&src);
        for (rel, text) in [("web/page.js", "export const load = () => fetch('/things/all');\n"), ("server/app.js", "const express = require('express');\nconst app = express();\napp.get('/things/all', list);\n")] {
            std::fs::create_dir_all(src.join(rel).parent().unwrap()).unwrap();
            std::fs::write(src.join(rel), text).unwrap();
        }
        let (d, conf, data) = small_at("wire", Some(&src), &["server/app.js", "web/page.js"], &[], &[]);
        assert_eq!(conf["flow"]["derive"]["routes"], json!(true), "{conf}");
        let edges = arr(&data["flow"]["edges"]);
        assert_eq!(pairs_of(&data["flow"]["edges"]), [("web", "server")], "{edges:?}");
        assert_eq!(edges[0]["label"], "HTTP");
        assert_eq!(edges[0]["evidence"][0], json!({"file": "web/page.js", "line": 1, "text": "GET /things/all", "to": "server/app.js:3"}), "{edges:?}");
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&src);
    }

    #[test]
    fn a_receiver_sits_after_its_caller_and_a_buried_one_gets_its_own_circle() {
        let calls: BTreeMap<(usize, usize), usize> = [((1, 2), 3)].into();
        let mut stage = vec![0, 0, 1];
        push_receivers(&mut stage, &[(0, 1)].into(), &calls);
        assert_eq!(stage, [0, 1, 2], "받는 원이 뒤로 가면 그 원이 부르던 것도 뒤로");
        let big: Vec<String> = (0..ENTRY_BURIED + 1).map(|i| format!("srv/tools/f{i}.java")).chain(["srv/web/src/Main.java".to_string()]).collect();
        let mut nodes: Vec<Node<'_>> = vec![("srv".to_string(), big.iter().map(String::as_str).collect())];
        let wired = [("ui/page.js".to_string(), "srv/web/src/Main.java".to_string(), Some(1))];
        pull_entries(&mut nodes, &Merged::new(), &wired, &["srv/web"].into());
        assert_eq!(nodes.iter().map(|(d, fs)| (d.as_str(), fs.len())).collect::<Vec<_>>(), [("srv", ENTRY_BURIED + 1), ("srv/web", 1)]);
    }

    /// 흐름에서 뺀 파일(시험 · 받은 것 · 빌드 폴더)도 '흐름 밖' 원에 앉아 화면에서 볼 수 있다. 코드 원 · 선 · 시험 붙임은 그대로다.
    #[test]
    fn skipped_files_sit_outside_the_flow() {
        let code = ["app/main.py", "lib/util.py", "tests/test_util.py", "vendor/x/dep.py", "build/gen.py", "pkg/test_thing.py"];
        let unread = ["tests/data.csv", "vendor/x/notes.md", "target/x.txt", "dist/blob"];
        let links = [("app/main.py", "lib/util.py", "imports_from"), ("tests/test_util.py", "lib/util.py", "calls"),
            ("app/main.py", "vendor/x/dep.py", "imports_from"), ("build/gen.py", "lib/util.py", "calls")];
        let (d, conf, data) = small("aside", &code, &unread, &links);
        let got = seated(&data);
        assert_eq!(got.get("+tests").cloned().unwrap_or_default(), ["pkg/test_thing.py", "tests/data.csv", "tests/test_util.py"], "{got:?}");
        assert_eq!(got.get("+vendor").cloned().unwrap_or_default(), ["vendor/x/dep.py", "vendor/x/notes.md"]);
        assert_eq!(got.get("+output").cloned().unwrap_or_default(), ["build/gen.py", "dist/blob", "target/x.txt"]);
        assert_eq!(crate::links::off_screen(&data["flow"]), Vec::<String>::new(), "{}", data["flow"]);
        // 코드 원 · 선 · 코드 의존 · 시험 붙임은 aside 칸이 없는 규칙과 같다
        let mut without = conf.clone();
        without["flow"].as_object_mut().unwrap().remove("aside");
        let before = crate::mapbuild::build(&d, "r", &without, json!("t"), &mut Default::default()).unwrap();
        for key in ["edges", "lanes", "tests", "tests_alone"] {
            assert_eq!(data["flow"][key], before["flow"][key], "{key}");
        }
        assert_eq!(data["_flow_code"], before["_flow_code"]);
        let code_circles = |m: &Value| arr(&m["flow"]["nodes"]).iter().filter(|n| !s(&n["id"]).contains(":+") || s(&n["id"]).ends_with("+unread")).cloned().collect::<Vec<_>>();
        assert_eq!(code_circles(&data), code_circles(&before));
        assert!(!arr(&data["flow"]["tests"]["flow:s2:lib"]["files"]).is_empty(), "{}", data["flow"]["tests"]);
        // 검사 셈은 건너뛴 파일을 두 번 세지 않는다: 파일 = 자리 잡음 + 건너뜀 + 자리 없음
        let code: Vec<String> = code.map(String::from).to_vec();
        let (_, line) = findings(&conf, &code, &data);
        assert!(line.contains("파일 6 = 자리 잡음 2 + 건너뜀 4 + 자리 없음 0"), "{line}");
        // 시험 · 받은 것만 있는 저장소도 지도가 된다. 파일이 하나도 없으면 aside 도 없다
        assert_eq!(auto(&[], &[], &[])["aside"], json!([]));
        assert!(!arr(&auto(&["tests/test_a.py".to_string()], &[], &[])["aside"]).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 타입만 가져오는 줄(import type)은 흐름 선이 되지 않는다. 그런 줄로만 불리는 원도 갈래를 받아 화면에 남는다.
    #[test]
    fn a_circle_reached_only_by_type_imports_keeps_its_category() {
        let name = "type-only";
        let src = std::env::temp_dir().join(format!("code-lanes-{name}-src-{}", std::process::id()));
        for (f, text) in [("a/x.ts", "import type { T } from '../b/y'\n"), ("b/y.ts", "z()\n"), ("c/z.ts", "export function z() {}\n")] {
            std::fs::create_dir_all(src.join(f).parent().unwrap()).unwrap();
            std::fs::write(src.join(f), text).unwrap();
        }
        let (d, _, data) = small_at(name, Some(&src), &["a/x.ts", "b/y.ts", "c/z.ts"], &[], &[("a/x.ts", "b/y.ts", "imports_from"), ("b/y.ts", "c/z.ts", "calls")]);
        assert_eq!(pairs_of(&data["flow"]["edges"]), [("b", "c")]);
        assert_eq!(crate::links::off_screen(&data["flow"]), Vec::<String>::new(), "{}", data["flow"]);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&src);
    }

    #[test]
    fn a_big_folder_splits_and_deep_rules_come_first() {
        let mut files: Vec<String> = (0..MAX_NODE_FILES + 1).map(|i| format!("pkg/a/f{i}.go")).collect();
        files.push("pkg/b/x.go".into());
        files.push("pkg/top.go".into());
        // a 가 b 를 불러 단계가 갈린다 — 갈리지 않으면 다시 한 원으로 접힌다
        let flow = auto(&files, &[], &[pair("pkg/a/f0.go", "pkg/b/x.go")]);
        let order: Vec<&str> = arr(&flow["rules"]).iter().map(|r| s(&r["match"])).collect();
        assert_eq!(order, ["pkg/a/", "pkg/b/", "pkg/"]);
        assert_eq!(stage_order(3, &BTreeMap::from([((0, 1), 1), ((1, 2), 1), ((0, 2), 1)])), [0, 1, 2]);
    }

    #[test]
    fn circles_stay_under_the_budget_and_the_biggest_that_fits_splits() {
        let mut files: Vec<String> = (0..40).flat_map(|i| [format!("big/p{i}/a.php"), format!("big/p{i}/b.php"), format!("big/p{i}/c.php")]).collect();
        files.extend((0..20).flat_map(|i| [format!("mid/a/f{i}.php"), format!("mid/b/f{i}.php")]));
        files.extend((0..5).map(|i| format!("small/f{i}.php")));
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        // mid 는 경계를 넘는 선이 있어 먼저 둘로, big 은 다 쪼개면 상한(28)을 넘어 남은 자리만큼만 꺼내고 나머지는 big 에 남는다
        let pairs = vec![("mid/a/f0.php".to_string(), "small/f0.php".to_string(), Some(1)), ("mid/b/f0.php".to_string(), "small/f1.php".to_string(), Some(1))];
        let dirs: Vec<String> = split_nodes(&refs, &pairs).0.into_iter().map(|(d, _)| d).collect();
        assert_eq!(dirs.len(), TARGET_NODES);
        assert!(["big", "mid/a", "mid/b", "small", "big/p0"].iter().all(|d| dirs.iter().any(|x| x == d)), "{dirs:?}");
        assert!(!dirs.iter().any(|d| d == "mid"));
    }

    #[test]
    fn the_stronger_direction_orders_circles_that_call_each_other() {
        let files: Vec<String> = ["pages/a.php", "pages/b.php", "skins/s.php", "lib/l.php"].iter().map(|f| f.to_string()).collect();
        let at = |a: &str, b: &str, n: i64| (a.to_string(), b.to_string(), Some(n));
        // 페이지가 스킨을 세 줄에서 부르고, 스킨은 페이지 파일 하나를 한 줄에서 되부른다
        let pairs = vec![at("pages/a.php", "skins/s.php", 1), at("pages/a.php", "skins/s.php", 2), at("pages/b.php", "skins/s.php", 3), at("skins/s.php", "pages/b.php", 9), at("skins/s.php", "lib/l.php", 4), at("pages/a.php", "lib/l.php", 5)];
        let flow = auto(&files, &[], &pairs);
        let stage = |node: &str| arr(&flow["rules"]).iter().find(|r| r["node"] == node).map(|r| s(&r["stage"]).to_string());
        assert_eq!((stage("pages"), stage("skins"), stage("lib")), (Some("s1".into()), Some("s2".into()), Some("s3".into())));
        let labels: Vec<&str> = arr(&flow["stages"]).iter().map(|x| s(&x["label"])).collect();
        assert_eq!(labels, ["들머리 · pages", "skins", "바탕 · lib"]);
    }

    /// 여러 층이 함께 부르는 막다른 원(lib)은 가장 긴 길의 끝에 놓여 모든 선이 층 건너뛰기가 된다 — 바탕으로 흐름 밖에 두면 그 점선이 없어지고,
    /// 부름이 바탕으로만 가는 원과 바탕 원에는 맞는 까닭이 달린다(settle 의 '확인된 부름 없음' 이 아니다).
    #[test]
    fn a_node_called_from_many_layers_leaves_the_flow_as_shared_base() {
        let code = ["a/x.py", "b/x.py", "c/x.py", "d/x.py", "lib/x.py", "e/x.py"];
        let links = [("a/x.py", "b/x.py", "calls"), ("b/x.py", "c/x.py", "calls"), ("c/x.py", "d/x.py", "calls"), ("a/x.py", "lib/x.py", "calls"), ("b/x.py", "lib/x.py", "calls"),
            ("c/x.py", "lib/x.py", "calls"), ("d/x.py", "lib/x.py", "calls"), ("e/x.py", "lib/x.py", "calls")];
        let (d, conf, data) = small("shared-base", &code, &[], &links);
        assert_eq!(conf["flow"]["derive"]["skip"], json!(["s4:lib"]));
        assert_eq!(conf["flow"]["alone"]["s4:lib"], BASE_WHY);
        assert_eq!(conf["flow"]["alone"]["s1:e"], BASE_ONLY_WHY, "{}", conf["flow"]["alone"]);
        let mut got = pairs_of(&data["flow"]["edges"]);
        got.sort_unstable();
        assert_eq!(got, [("a", "b"), ("b", "c"), ("c", "d")]);
        assert!(arr(&data["flow"]["edges"]).iter().all(|e| arr(&e["pass"]).is_empty()), "건너뛰는 선이 없다");
        let lib = arr(&data["flow"]["nodes"]).iter().find(|n| s(&n["id"]).ends_with(":lib")).expect("lib 원");
        assert_eq!((lib["base"].as_bool(), s(&lib["alone"])), (Some(true), BASE_WHY));
        // 바탕 원의 파일도 자리가 있다
        assert_eq!(seated(&data).get("lib").map(Vec::len), Some(1));
        // 마지막 층은 바탕이 따로 있으니 '바탕' 이라 부르지 않는다
        assert!(arr(&conf["flow"]["stages"]).iter().chain(arr(&data["flow"]["stages"])).all(|st| !s(&st["label"]).starts_with("바탕")), "{}", data["flow"]["stages"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 바탕을 빼면 흐름이 비는 저장소(모두가 한 원만 부르는 것)는 빼지 않는다.
    #[test]
    fn shared_base_is_not_taken_when_the_flow_would_empty() {
        let n = 6;
        let stage: Vec<usize> = (0..n).collect();
        let calls: BTreeMap<(usize, usize), usize> = (0..n - 1).map(|i| ((i, n - 1), 1)).collect();
        assert_eq!(shared_base(n, &calls, &stage), BTreeSet::new());
        // 앞 층이 둘뿐이면 바탕이 아니다
        let two: BTreeMap<(usize, usize), usize> = [(0, 1), (1, 2), (0, 2), (2, 3)].into_iter().map(|k| (k, 1)).collect();
        assert_eq!(shared_base(4, &two, &stage[..4]), BTreeSet::new());
        // 여러 층이 불러도 스스로 남을 부르는 원은 바탕이 아니다
        let mut calls: BTreeMap<(usize, usize), usize> = [(0, 1), (1, 2), (2, 3), (0, 4), (1, 4), (2, 4)].into_iter().map(|k| (k, 1)).collect();
        assert_eq!(shared_base(5, &calls, &[0, 1, 2, 3, 3]), BTreeSet::from([4]));
        calls.insert((4, 3), 1);
        assert_eq!(shared_base(5, &calls, &[0, 1, 2, 3, 3]), BTreeSet::new());
    }

    /// 같은 폴더 아래 형제 가운데 아무도 안 부르고 부르는 곳이 똑같은 것이 다섯 이상이면 한 원으로 — 이웃이 다른 형제와 맨 위 폴더 형제는 그대로다.
    #[test]
    fn sibling_entries_with_the_same_callees_share_one_circle() {
        let mut files: Vec<String> = vec!["src/core.py".into(), "lib/util.py".into(), "main.py".into()];
        let mut pairs = vec![pair("main.py", "src/core.py")];
        for dir in (0..6).map(|i| format!("examples/e{i}")).chain(["examples/odd".to_string()]) {
            for j in 0..8 {
                files.push(format!("{dir}/f{j}.py"));
            }
            pairs.push(pair(&format!("{dir}/f0.py"), if dir.ends_with("odd") { "lib/util.py" } else { "src/core.py" }));
        }
        // e0 은 파일이 많아 안쪽 폴더가 따로 원이 된다 — 묶음 규칙이 그 원의 파일을 가로채면 안 된다(처음 맞는 규칙이 원)
        files.extend(["a", "b"].iter().flat_map(|sub| (0..12).map(move |j| format!("examples/e0/{sub}/g{j}.py"))));
        let rules = auto(&files, &[], &pairs)["rules"].clone();
        let seat = |f: &str| {
            let segs: Vec<&str> = f.split('/').collect();
            arr(&rules).iter().find(|r| crate::rules::matches_any(r, &segs)).map(|r| s(&r["node"]).to_string())
        };
        assert_eq!(seat("examples/e0/a/g0.py").as_deref(), Some("examples/e0/a"));
        assert!(seat("examples/e1/f1.py").is_some_and(|n| n.starts_with("examples/e0+")), "{rules}");
        let group = arr(&rules).iter().find(|r| s(&r["node"]).starts_with("examples/e0+")).expect("형제 묶음");
        assert_eq!((arr(&group["match"]).len(), s(&group["label"])), (6, "examples/e0 외 5"));
        assert!(arr(&rules).iter().any(|r| r["node"] == "examples/odd"), "이웃이 다른 형제는 그대로");
        // 아무도 안 부르는 형제가 다섯에 못 미치면 묶지 않는다
        let few: Vec<String> = files.iter().filter(|f| !f.starts_with("examples/e4/") && !f.starts_with("examples/e5/")).cloned().collect();
        let few: Vec<&str> = few.iter().map(String::as_str).collect();
        assert!(split_nodes(&few, &pairs).1.is_empty(), "부르는 곳이 같은 형제가 넷이면 묶지 않는다");
    }

    /// 갈래 이름의 끝은 시작에서 정말 닿는 원이다
    #[test]
    fn a_lane_is_named_after_an_end_it_reaches() {
        let code = ["a/1.py", "a/2.py", "b/1.py", "c/1.py", "d/1.py", "d/2.py", "d/3.py", "x/1.py", "y/1.py"];
        let links = [("a/1.py", "b/1.py", "calls"), ("c/1.py", "b/1.py", "calls"), ("c/1.py", "d/1.py", "calls"), ("x/1.py", "y/1.py", "calls")];
        let (d, conf, _) = small("lane-ends", &code, &[], &links);
        let names: Vec<&str> = arr(&conf["flow"]["lanes"]).iter().map(|l| s(&l["label"])).collect();
        assert_eq!(names, ["a → b", "x → y"]);
        // 코드가 바뀌어 끝이 달라지면 지도를 지을 때 이름도 따라간다. 손으로 고친 이름은 그대로 둔다
        let edges = json!([{"source": "flow:s1:a", "target": "flow:s2:d", "lanes": ["calls"]}]);
        let nodes = json!([{"id": "flow:s1:a", "label": "a", "files": 2}, {"id": "flow:s2:d", "label": "d", "files": 3}]);
        let mut flow = json!({"lanes": [{"id": "calls", "label": "a → b"}], "edges": edges, "nodes": nodes});
        name_lanes(&conf["flow"], &mut flow);
        assert_eq!(flow["lanes"][0]["label"], "a → d");
        flow["edges"] = json!([]);
        name_lanes(&conf["flow"], &mut flow);
        assert_eq!(flow["lanes"][0]["label"], "부름 흐름", "선이 없어진 갈래에 옛 이름을 남기지 않는다");
        let mut mine = conf["flow"].clone();
        mine["lanes"][0]["label"] = json!("내 이름");
        flow["lanes"][0]["label"] = json!("내 이름");
        name_lanes(&mine, &mut flow);
        assert_eq!(flow["lanes"][0]["label"], "내 이름");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 서로 이어지지 않은 덩어리는 갈래가 하나씩 — 한 갈래에 두면 검사(small 이 돌린다)가 '끊어진 조각' 으로 막는다.
    #[test]
    fn unconnected_clusters_get_one_lane_each() {
        let code = ["a/x.py", "b/x.py", "c/x.py", "p/x.py", "q/x.py"];
        let links = [("a/x.py", "b/x.py", "calls"), ("b/x.py", "c/x.py", "calls"), ("p/x.py", "q/x.py", "calls")];
        let (d, conf, data) = small("two-lanes", &code, &[], &links);
        let lanes = arr(&conf["flow"]["lanes"]);
        let got: Vec<(&str, &str, &Value)> = lanes.iter().map(|l| (s(&l["id"]), s(&l["label"]), &l["start"])).collect();
        assert_eq!(got, [("calls", "a → c", &json!(["s1:a"])), ("calls2", "p → q", &json!(["s1:p"]))]);
        assert_eq!(arr(&data["flow"]["edges"]).len(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn roles_come_from_folder_names_only() {
        assert_eq!((role_of("cmd"), role_of("plugin/editor"), role_of("crates/core"), role_of("src/Utils"), role_of("misc/x")), (Some("명령줄"), Some("확장"), Some("핵심"), Some("공용"), None));
        // internal(Go: 밖에서 못 가져감) · service(s) 는 구실을 말해 주지 않는다
        assert_eq!((role_of("internal"), role_of("internal/adminapi"), role_of("src/services"), role_of("service")), (None, None, None, None));
    }

    /// 단계 이름은 폴더 이름으로 짐작한 구실 말(절반 넘게) 아니면 그 층에서 가장 큰 원(파일 수 × 선 수)의 폴더 하나, 설명의 숫자는 지도에서 센 값이고 구실의 근거 폴더를 적는다.
    #[test]
    fn stage_names_and_descriptions_are_counted_from_the_map() {
        let code = ["cmd/main.go", "cmd/run.go", "api/h.go", "svc/s.go", "svc/t.go", "alpha/a.go", "beta/b.go", "gamma/c.go"];
        let links = [("cmd/main.go", "api/h.go", "calls"), ("cmd/run.go", "api/h.go", "calls"), ("api/h.go", "svc/s.go", "calls"), ("svc/s.go", "svc/t.go", "calls"),
            ("alpha/a.go", "svc/s.go", "calls"), ("beta/b.go", "svc/s.go", "calls"), ("gamma/c.go", "svc/t.go", "calls")];
        let (d, conf, data) = small("describe", &code, &[], &links);
        let stages = arr(&data["flow"]["stages"]);
        // 규칙에 적힌 이름 = 지도에 보이는 이름
        assert_eq!(arr(&conf["flow"]["stages"]).iter().map(|st| &st["label"]).collect::<Vec<_>>(), stages.iter().map(|st| &st["label"]).collect::<Vec<_>>());
        let label = |k: usize| s(&stages[k]["label"]).to_string();
        // 첫 층: 구실 없는 폴더가 더 많아(cmd 2 · alpha 1 · beta 1 · gamma 1 파일) 절반을 못 넘는다 → 파일이 가장 많은 원의 폴더
        assert_eq!(label(0), "들머리 · cmd");
        assert_eq!(label(1), "요청 받기");
        assert!(s(&stages[1]["desc"]).ends_with(" · 이름은 폴더 이름으로 짐작: api (자동 초안)"), "{}", stages[1]["desc"]);
        // 설명의 숫자는 지도에서 다시 센 값과 같다
        for (st, want) in stages.iter().zip(counted(&data)) {
            assert!(s(&st["desc"]).starts_with(&want), "{} ≠ {want}", st["desc"]);
        }
        let descs: BTreeSet<&str> = stages.iter().map(|st| s(&st["desc"])).collect();
        assert_eq!(descs.len(), stages.len(), "단계마다 설명이 다르다");
        // 가장 많이 불리는 원: svc 는 api · alpha · beta · gamma 네 원이 부른다
        assert!(stages.iter().any(|st| s(&st["desc"]).contains(" · 가장 많이 불리는 원 svc (4곳)")), "{}", data["flow"]["stages"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 단계 이름은 그 층에서 큰 자리를 차지하는 원에서 딴다 — 파일만 많고 선이 거의 없는 폴더(guide)도, 선만 많고 파일이 하나뿐인 폴더(tiny)도 아니다.
    #[test]
    fn a_stage_is_named_after_a_circle_with_both_files_and_lines() {
        let mut code: Vec<String> = (0..9).map(|i| format!("guide/p{i}.go")).chain((0..5).map(|i| format!("widgets/w{i}.go"))).collect();
        code.extend(["tiny/t.go", "first/a.go", "second/a.go", "third/a.go", "last/z.go", "end/z.go"].map(String::from));
        let links = [("first/a.go", "guide/p0.go", "calls"), ("first/a.go", "widgets/w0.go", "calls"), ("second/a.go", "widgets/w1.go", "calls"), ("third/a.go", "widgets/w2.go", "calls"),
            ("first/a.go", "tiny/t.go", "calls"), ("second/a.go", "tiny/t.go", "calls"), ("third/a.go", "tiny/t.go", "calls"),
            ("guide/p0.go", "last/z.go", "calls"), ("widgets/w3.go", "last/z.go", "calls"), ("tiny/t.go", "last/z.go", "calls"), ("tiny/t.go", "end/z.go", "calls")];
        let (d, _, data) = small("bigname", &code.iter().map(String::as_str).collect::<Vec<_>>(), &[], &links);
        // 파일 × 선: guide 9 × 2 · widgets 5 × 4 · tiny 1 × 5
        let names: Vec<&str> = arr(&data["flow"]["stages"]).iter().map(|st| s(&st["label"])).collect();
        assert!(names.len() == 3 && names[1] == "widgets", "{names:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 원 접기: 한 열의 원이 COLUMN_MAX 를 넘을 때만, 가장 깊은 윗폴더를 함께 든 형제부터, 그 안에 들 때까지. 합친 원의 규칙이 따로 남은 안쪽 원의 파일을 가로채지 않는다.
    #[test]
    fn only_a_crowded_column_folds_closest_siblings_first_without_stealing_files() {
        let dirs = ["m/a", "m/b", "m/c", "m/d", "m/e", "m/f", "m/g", "m/x/p", "m/x/q", "m/x/r", "m/t"];
        let files: Vec<String> = dirs.iter().map(|d| format!("{d}/a.go")).collect();
        let (fixed, modules) = (BTreeSet::new(), BTreeSet::from(["m"]));
        // 앞의 원들은 모두 마지막 원을 부른다 — 앞 열의 원 수 = kept
        let fold = |kept: &[usize]| -> Vec<usize> {
            let nodes: Vec<Node> = kept.iter().map(|&i| (dirs[i].to_string(), vec![files[i].as_str()])).collect();
            let parts: Parts = nodes.iter().map(|(d, _)| (d.clone(), vec![d.clone()])).collect();
            let last = nodes.len() - 1;
            let stage: Vec<usize> = (0..nodes.len()).map(|i| usize::from(i == last)).collect();
            let weight: BTreeMap<(usize, usize), usize> = (0..last).map(|i| ((i, last), 1)).collect();
            fold_crowded(&nodes, &parts, &fixed, &modules, &stage, &BTreeSet::new(), &weight)
        };
        // 여덟이면 그대로(형제 p · q 도 따로)
        assert_eq!(fold(&[0, 1, 2, 3, 4, 7, 8, 9, 10]), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        // 열이면 m/x 의 형제 셋이 한 원 — 여덟이 되면 멈춘다
        assert_eq!(fold(&[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), [0, 1, 2, 3, 4, 5, 6, 7, 7, 7, 10]);
        // 함께 든 폴더가 없는 맨 위 폴더끼리도 붐비면 접는다(아홉 → 여덟)
        let top = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "t"];
        let code: Vec<String> = top.iter().map(|d| format!("{d}/a.go")).collect();
        let nodes: Vec<Node> = top.iter().zip(&code).map(|(d, f)| (d.to_string(), vec![f.as_str()])).collect();
        let parts: Parts = nodes.iter().map(|(d, _)| (d.clone(), vec![d.clone()])).collect();
        let weight: BTreeMap<(usize, usize), usize> = (0..9).map(|i| ((i, 9), 1)).collect();
        let stage: Vec<usize> = (0..10).map(|i| usize::from(i == 9)).collect();
        assert_eq!(fold_crowded(&nodes, &parts, &fixed, &BTreeSet::new(), &stage, &BTreeSet::new(), &weight), [0, 0, 2, 3, 4, 5, 6, 7, 8, 9]);
        // 얕은 폴더와 깊은 폴더를 함께 가진 원, 그 사이 깊이에 따로 남은 원 — 깊은 규칙이 먼저라 파일이 제 원에 앉는다
        let parts = Parts::from([("m/x".to_string(), vec!["m/x".to_string(), "m/x/q/deep".to_string()]), ("m/x/q".to_string(), vec!["m/x/q".to_string()])]);
        let nodes: Vec<Node> = vec![("m/x".into(), Vec::new()), ("m/x/q".into(), Vec::new())];
        let rules = circle_rules(&nodes, &parts, &BTreeSet::new(), |i| format!("s{}", i + 1), &["x".into(), "q".into()]);
        let seat = |f: &str| rules.iter().find(|r| crate::rules::matches_any(r, &f.split('/').collect::<Vec<_>>())).map(|r| s(&r["node"]).to_string());
        assert_eq!([seat("m/x/a.go"), seat("m/x/q/a.go"), seat("m/x/q/deep/a.go")], [Some("m/x".into()), Some("m/x/q".into()), Some("m/x".into())]);
    }

    #[test]
    fn only_a_crowded_map_stages_knotted_siblings_together_and_keeps_them_apart() {
        // 모듈 m: top → w* → db → p/a ⇄ p/b(a→b 셋, b→a 하나) → end. w 가 아홉이면 그 열이 붐빈다
        let seats = |wide: usize| {
            let mut files: Vec<String> = ["m/go.mod", "m/top/t.go", "m/db/d.go", "m/end/e.go"].map(String::from).to_vec();
            let mut pairs = Vec::new();
            for w in 0..wide {
                files.extend((0..4).map(|i| format!("m/w{w}/f{i}.go")));
                pairs.push(pair("m/top/t.go", &format!("m/w{w}/f0.go")));
                pairs.push(pair(&format!("m/w{w}/f0.go"), "m/db/d.go"));
            }
            files.extend((0..20).flat_map(|i| [format!("m/p/a/f{i}.go"), format!("m/p/b/f{i}.go")]));
            pairs.push(pair("m/db/d.go", "m/p/a/f0.go"));
            pairs.extend((0..3).map(|i| pair(&format!("m/p/a/f{i}.go"), "m/p/b/f0.go")));
            pairs.push(pair("m/p/b/f1.go", "m/p/a/f1.go"));
            pairs.push(pair("m/p/b/f0.go", "m/end/e.go"));
            let flow = auto(&files, &[], &pairs);
            // 파일이 앉는 원과 그 단계
            let seat = |f: &str| {
                let rule = arr(&flow["rules"]).iter().find(|r| crate::rules::matches_any(r, &f.split('/').collect::<Vec<_>>()));
                rule.map(|r| (s(&r["node"]).to_string(), s(&r["stage"]).to_string())).expect("앉을 원")
            };
            let (a, b) = (seat("m/p/a/f0.go"), seat("m/p/b/f0.go"));
            assert_ne!(a.0, b.0, "두 형제는 제 원에");
            [a.1, b.1]
        };
        // 붐비지 않으면 많이 부르는 쪽이 앞 단계
        assert_eq!(seats(5), ["s4", "s5"]);
        // 붐비면 같은 단계 — 원은 둘 그대로
        assert_eq!(seats(9), ["s4", "s4"]);
    }

    /// 지도에서 다시 센 설명 머리(원 · 파일 · 들어오는 선 · 나가는 선) — 단계 차례.
    fn counted(data: &Value) -> Vec<String> {
        arr(&data["flow"]["stages"]).iter().map(|st| {
            let mine: Vec<&Value> = arr(&data["flow"]["nodes"]).iter().filter(|n| n["stage"] == st["id"] && n["alone"].is_null()).collect();
            let files: u64 = mine.iter().map(|n| n["files"].as_u64().unwrap_or(0)).sum();
            let edges = arr(&data["flow"]["edges"]);
            let into = edges.iter().filter(|e| mine.iter().any(|n| e["target"] == n["id"])).count();
            let out = edges.iter().filter(|e| mine.iter().any(|n| e["source"] == n["id"])).count();
            format!("원 {} · 파일 {files} · 앞 층에서 오는 선 {into} · 뒤 층으로 가는 선 {out}", mine.len())
        }).collect()
    }

    /// graph.json 만 새로 쓴다 — 규칙은 그대로 두고 저장소가 바뀐 것과 같다(서버는 코드 폴더 목록이 바뀔 때만 초안을 다시 짓는다).
    fn regraph(d: &Path, code: &[&str], links: &[(&str, &str, &str)]) {
        let nodes = crate::refgraph::file_nodes(&code.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        let links: Vec<Value> = links.iter().map(|(a, b, rel)| json!({"source": a, "target": b, "relation": rel, "confidence": "EXTRACTED", "source_file": a, "source_location": "L1"})).collect();
        std::fs::write(d.join("r").join("graph-out").join("graph.json"), json!({"nodes": nodes, "links": links, "built_at_commit": "c2"}).to_string()).unwrap();
    }

    /// 있는 폴더에 파일을 더하면 규칙을 다시 짓지 않아도 설명의 숫자 · 이름이 그 지도의 것이다. 손으로 고친 이름 · 설명은 그대로 둔다.
    #[test]
    fn stage_numbers_are_recounted_when_files_are_added_without_redrafting() {
        let code = ["cmd/main.go", "web/w.go", "svc/s.go"];
        let links = [("cmd/main.go", "web/w.go", "calls"), ("web/w.go", "svc/s.go", "calls")];
        let (d, conf, before) = small("recount", &code, &[], &links);
        let more = ["cmd/main.go", "cmd/extra.go", "web/w.go", "web/extra.go", "svc/s.go", "svc/extra.go"];
        let wider = [links[0], links[1], ("cmd/extra.go", "web/extra.go", "calls"), ("cmd/extra.go", "svc/extra.go", "calls")];
        regraph(&d, &more, &wider);
        let build = |conf: &Value| crate::mapbuild::build(&d, "r", conf, json!("t"), &mut Default::default()).unwrap();
        let after = build(&conf);
        assert_ne!(counted(&before), counted(&after), "지도가 실제로 바뀌었다");
        for (st, want) in arr(&after["flow"]["stages"]).iter().zip(counted(&after)) {
            assert!(s(&st["desc"]).starts_with(&want), "{} ≠ {want}", st["desc"]);
        }
        // 규칙 글에는 숫자가 굳어 있지 않다
        for st in arr(&conf["flow"]["stages"]) {
            assert!(!s(&st["desc"]).contains("파일 "), "{st}");
        }
        // 손으로 고친 것: 이름 · 설명을 다 고치면 그대로, 이름만 고치면 이름은 두고 설명만 센다
        let mut hand = conf.clone();
        hand["flow"]["stages"][0]["label"] = json!("읽기");
        hand["flow"]["stages"][0]["desc"] = json!("요청을 읽는 곳");
        hand["flow"]["stages"][1]["label"] = json!("쓰기");
        let got = build(&hand);
        let shown = arr(&got["flow"]["stages"]);
        assert_eq!((s(&shown[0]["label"]), s(&shown[0]["desc"])), ("읽기", "요청을 읽는 곳"));
        assert_eq!(s(&shown[1]["label"]), "쓰기");
        assert!(s(&shown[1]["desc"]).starts_with(&counted(&got)[1]) && !s(&shown[1]["desc"]).contains("폴더 이름으로"), "{}", shown[1]["desc"]);
        // 표시가 없는 규칙(손 지도)은 아무것도 바꾸지 않는다
        for st in hand["flow"]["stages"].as_array_mut().unwrap() {
            st.as_object_mut().unwrap().remove("auto");
        }
        let got = build(&hand);
        for (shown, written) in arr(&got["flow"]["stages"]).iter().zip(arr(&hand["flow"]["stages"])) {
            assert_eq!((&shown["label"], &shown["desc"]), (&written["label"], &written["desc"]));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// '가장 많이 불리는 원' 은 부르는 곳이 가장 많은 원이다 — 이어진 원이 더 많은 원이 아니라.
    #[test]
    fn the_most_called_circle_has_the_most_callers() {
        let code = ["a/m.go", "b/m.go", "c/m.go", "hub/h.go", "used/u.go", "x/x.go", "y/y.go", "z/z.go"];
        let links = [("a/m.go", "used/u.go", "calls"), ("b/m.go", "used/u.go", "calls"), ("c/m.go", "used/u.go", "calls"),
            ("a/m.go", "hub/h.go", "calls"), ("b/m.go", "hub/h.go", "calls"), ("hub/h.go", "x/x.go", "calls"), ("hub/h.go", "y/y.go", "calls"),
            ("hub/h.go", "z/z.go", "calls"), ("used/u.go", "x/x.go", "calls")];
        let (d, _, data) = small("most-called", &code, &[], &links);
        let desc = s(&data["flow"]["stages"][1]["desc"]);
        assert!(desc.contains(" · 가장 많이 불리는 원 used (3곳)"), "{desc}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 한 시험 파일이 같은 단계의 두 원을 시험해도 한 번만 센다.
    #[test]
    fn a_test_file_touching_two_circles_of_a_stage_is_counted_once() {
        let code = ["cmd/main.go", "api/a.go", "web/w.go", "tests/all_test.go"];
        let links = [("cmd/main.go", "api/a.go", "calls"), ("cmd/main.go", "web/w.go", "calls"),
            ("tests/all_test.go", "api/a.go", "calls"), ("tests/all_test.go", "web/w.go", "calls")];
        let (d, _, data) = small("tests-once", &code, &[], &links);
        assert_eq!(data["flow"]["tests"].as_object().map(|m| m.len()), Some(2), "두 원에 걸린다: {}", data["flow"]["tests"]);
        let desc = s(&data["flow"]["stages"][1]["desc"]);
        assert!(desc.contains(" · 시험 파일 1 "), "{desc}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn same_tail_folders_get_distinct_labels() {
        let dirs = ["theme/basic/mobile/skin/board", "theme/basic/skin/board", "mobile/skin/board", "lib", "pkg/util", ""];
        assert_eq!(node_labels(&dirs), ["basic/mobile/skin/board", "basic/skin/board", "mobile/skin/board", "lib", "pkg/util", "맨 위 파일"]);
        // 겹치는 자바 폴더는 꾸러미를 빼고 늘린다. 겹치지 않으면 끝 두 마디 그대로
        let java = ["a/web/src/main/java/org/x/res", "b/web/src/main/java/org/x/res", "m/src/main/java/org/x/core/logic"];
        assert_eq!(node_labels(&java), ["a/web/res", "b/web/res", "core/logic"]);
    }

    #[test]
    fn crowded_top_folders_merge_by_same_neighbours_fewest_lines_first() {
        // 맨 위 35(맨 위 파일 · lib · 선 없는 5 · root 와 lib 를 부르는 16 · lib 만 부르는 12)
        let mut files: Vec<String> = vec!["index.php".into(), "lib/l.php".into()];
        let mut pairs = Vec::new();
        for i in 0..5 {
            files.push(format!("quiet{i}/a.php"));
        }
        for i in 0..16 {
            files.push(format!("page{i:02}/a.php"));
            pairs.push(pair(&format!("page{i:02}/a.php"), "index.php"));
            pairs.push(pair(&format!("page{i:02}/a.php"), "lib/l.php"));
        }
        for i in 0..12 {
            files.push(format!("tool{i:02}/a.php"));
            pairs.push(pair(&format!("tool{i:02}/a.php"), "lib/l.php"));
        }
        let flow = auto(&files, &[], &pairs);
        let rules = arr(&flow["rules"]);
        // 선 없는 다섯이 먼저 하나로(35 → 31), 그래도 넘쳐 선이 적은 tool 열둘이 하나로(→ 20).
        // 그러고도 첫 열에 원이 17개라 선의 상대가 똑같은 page 끼리 접어 8개로(→ 11).
        assert_eq!(rules.len(), 11);
        let quiet = rules.iter().find(|r| r["node"] == "quiet0+quiet1+quiet2+quiet3+quiet4").expect("선 없는 폴더 묶음");
        assert_eq!(quiet["match"], json!(["quiet0/", "quiet1/", "quiet2/", "quiet3/", "quiet4/"]));
        assert_eq!(quiet["label"], "quiet0 외 4");
        let tool = rules.iter().find(|r| s(&r["node"]).starts_with("tool00+")).expect("tool 묶음");
        assert_eq!(arr(&tool["match"]).len(), 12);
        assert_eq!(tool["label"], "tool00 외 11");
        let pages: Vec<usize> = rules.iter().filter(|r| s(&r["node"]).starts_with("page")).map(|r| r["match"].as_array().map_or(1, Vec::len)).collect();
        assert_eq!((pages.len(), pages.iter().sum::<usize>()), (7, 16));
        assert!(rules.iter().any(|r| r["match"] == "*" && r["node"] == "root"));
        // 층 이름에서 묶은 원은 "첫 폴더 외 N" — ' · ' 가 겹치지 않게
        assert!(s(&flow["stages"][0]["label"]).starts_with("들머리 · tool00 외 11 · page"), "{}", flow["stages"][0]);
        let names = |xs: &[&str]| group_label(&xs.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!((names(&["a", "b"]), names(&["a", "b", "c"])), ("a · b".into(), "a 외 2".into()));
    }

    #[test]
    fn crowded_folders_with_all_different_neighbours_still_fit_the_budget() {
        // 맨 위 40 이 줄줄이 다음 폴더를 부른다 — 이웃이 똑같은 폴더가 없다
        let files: Vec<String> = (0..40).map(|i| format!("d{i:02}/a.go")).collect();
        let pairs: Vec<CodePair> = (0..39).map(|i| pair(&format!("d{i:02}/a.go"), &format!("d{:02}/a.go", i + 1))).collect();
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let (nodes, merged) = split_nodes(&refs, &pairs);
        assert!(nodes.len() <= TARGET_NODES, "{}", nodes.len());
        assert_eq!(nodes.iter().map(|n| n.1.len()).sum::<usize>(), 40);
        assert!(!merged.is_empty() && merged.values().all(|m| m.len() >= 2));
        // 같은 입력이면 같은 묶음
        assert_eq!(split_nodes(&refs, &pairs), (nodes, merged));
    }

    #[test]
    fn a_merged_circle_is_not_split_and_keeps_its_label() {
        // 선 없는 맨 위 폴더 29(파일 58 — 원 하나의 파일 상한 30 을 넘는다) + core + 맨 위 파일
        let mut files: Vec<String> = vec!["main.py".into(), "core/x.py".into()];
        files.extend((0..29).flat_map(|i| [format!("q{i:02}/a.py"), format!("q{i:02}/b.py")]));
        let pairs = vec![pair("main.py", "core/x.py")];
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let (nodes, merged) = split_nodes(&refs, &pairs);
        let gid = merged.keys().next().map(String::as_str).unwrap_or_default();
        assert_eq!(nodes.iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["", "core", gid]);
        let flow = auto(&files, &[], &pairs);
        let group = arr(&flow["rules"]).iter().find(|r| r["match"].is_array()).expect("묶음 규칙");
        assert_eq!((arr(&group["match"]).len(), s(&group["label"])), (29, "q00 외 28"));
    }

    #[test]
    fn a_draft_without_any_line_has_no_lane() {
        let mut flow = json!({"lanes": [{"id": "calls", "start": ["s1:a"]}], "alone": {}});
        let data = json!({"flow": {"edges": []}, "_stats": {"flow": {"errors": ["외딴 원(까닭 없음): flow:s1:a"]}}});
        settle(&mut flow, &data);
        assert_eq!(flow["lanes"], json!([]));
        assert!(flow["alone"]["s1:a"].is_string());
    }

    #[test]
    fn check_lists_unknown_stage_and_unplaced_files() {
        let conf = json!({"flow": {"stages": [{"id": "a"}], "rules": [{"match": "x/", "stage": "zz", "node": "x"}, {"match": "gen/", "skip": true}], "edges": [{"from": "a:x", "to": "a:none"}]}});
        let files: Vec<String> = ["x/1.py", "y/2.py", "gen/3.py"].iter().map(|f| f.to_string()).collect();
        let data = json!({"flow": {"nodes": [{"id": "flow:a:x"}], "edges": []}, "_flow_files": {"flow:a:x": [["x/1.py", 1]]}, "_stats": {"flow": {"errors": ["근거 없는 손 선: a → b"], "lanes": {"l": {"errors": ["선 없음"]}}}}});
        let (todo, line) = findings(&conf, &files, &data);
        assert!(todo.iter().any(|t| t.starts_with("규칙의 단계가 stages 에 없다: zz")));
        assert!(todo.iter().any(|t| t == "손 선의 to 가 없는 원이다: a:none"));
        assert!(todo.iter().any(|t| t == "근거 없는 손 선: a → b") && todo.iter().any(|t| t == "갈래 l: 선 없음"));
        assert!(todo.iter().any(|t| t.starts_with("자리 없는 파일이 50%")));
        assert!(line.contains("자리 잡음 1 + 건너뜀 1 + 자리 없음 1") && line.contains("y/2.py"));
    }

    fn has_hangul(text: &str) -> bool {
        text.chars().any(|c| ('가'..='힣').contains(&c))
    }

    /// 같은 입력을 영어로 찍으면 한글이 하나도 없다(고칠 것 · 셈 한 줄). 한국어 판의 글은 위 시험이 지킨다.
    #[test]
    fn english_check_lines_have_no_hangul() {
        let conf = json!({"flow": {"stages": [{"id": "a"}], "rules": [{"match": "x/", "stage": "zz", "node": "x"}, {"match": "gen/", "skip": true}], "edges": [{"from": "a:x", "to": "a:none"}]}});
        let files: Vec<String> = ["x/1.py", "y/2.py", "gen/3.py"].iter().map(|f| f.to_string()).collect();
        // 오류 글은 자료에 늘 한국어로 들어 있다(links.rs 의 kof) — 사람에게 보일 때만 옮긴다
        let errors = json!([crate::i18n::kof("근거 없는 손 선: {} → {}", &[&"a", &"b"]), crate::i18n::kof("{}: {} → {} 통신 없음", &[&"l", &"p", &"q"])]);
        let data = json!({"flow": {"nodes": [{"id": "flow:a:x"}], "edges": []}, "_flow_files": {"flow:a:x": [["x/1.py", 1]]}, "_stats": {"flow": {"errors": errors, "missing": [crate::i18n::kof("{} {} /{}/", &[&crate::i18n::kof("갈래 시작 {}", &[&"calls"]), &"f.py", &"x"])], "lanes": {"l": {"errors": [crate::i18n::kof("선 없음", &[])]}}}}});
        let (ko, _) = findings(&conf, &files, &data);
        assert!(ko.iter().any(|t| t == "근거 없는 손 선: a → b") && ko.iter().any(|t| t == "l: p → q 통신 없음") && ko.iter().any(|t| t == "갈래 l: 선 없음"));
        assert!(ko.iter().any(|t| t == "근거 파일이 없다: \"갈래 시작 calls f.py /x/\""));
        let (todo, line) = i18n::with(Lang::En, || findings(&conf, &files, &data));
        let all = format!("{}\n{line}", todo.join("\n"));
        assert!(!has_hangul(&all), "{all}");
        for want in [
            "the rule's stage is not in stages: zz",
            "the to of a hand line is not a node: a:none",
            "hand line without evidence: a → b",
            "l: no communication p → q",
            "lane l: no lines",
            "evidence file not found: \"lane start calls f.py /x/\"",
            "50% of the files have no place (up to 5% is allowed)",
        ] {
            assert!(todo.iter().any(|t| t.starts_with(want)), "{want}\n{all}");
        }
        assert!(line.contains("placed 1 + skipped 1 + unplaced 1") && line.contains("unplaced files: y/2.py"), "{line}");
        assert_eq!(i18n::with(Lang::En, || findings(&json!({}), &[], &json!({})).0), ["there are no flow rules (flow)"]);
    }

    /// 요약 · 다듬는 법 안내를 영어로 찍으면 한글이 없고, 한국어로 찍으면 옛 글 그대로다(확장자 없는 파일 이름표 포함).
    #[test]
    fn english_brief_has_no_hangul_and_korean_is_unchanged() {
        let (d, _, _) = small("brief-lang", &["a/x.py", "b/y.py", "b/z.py", "Makefile"], &["README.md"], &[("a/x.py", "b/y.py", "calls")]);
        let Drafted { files, unread, pairs, data, .. } = drafted(&d, "r").unwrap();
        let ko = brief("r", &files, &unread, &pairs, &data, None) + &guide(); // `draft` 가 찍는 글
        let en = i18n::with(Lang::En, || brief("r", &files, &unread, &pairs, &data, None) + &guide());
        let _ = std::fs::remove_dir_all(&d);
        assert!(ko.starts_with("# r — 흐름 지도 요약\n색인된 코드 파일 4(시험 · 생성물로 뺀 것 0) · py 3 · (확장자 없음) 1\n읽지 않는 파일 1개(설정 · 문서 · 그림 · 읽개가 모르는 언어)는 "), "{ko}");
        assert!(ko.contains("\n## 들머리 후보 — 아무도 부르지 않는데 남을 부르는 파일(부르는 파일 수)\n") && ko.contains("\n## 원 사이 확인된 부름(무게 · 근거 한 줄) — 층과 무관하게 전부\n"));
        assert!(ko.contains("\n## 다듬는 법\n규칙 파일은 {\"<저장소>\": {\"flow\": {…}}} 꼴이다.") && ko.ends_with("파일을 skip 으로 숨겨 검사를 넘기지 않는다.\n"));
        assert!(!has_hangul(&en), "{en}");
        assert!(en.starts_with("# r — flow map summary\nIndexed code files: 4 (0 tests and generated files left out) · py 3 · (no extension) 1\n1 unread file (config"), "{en}");
        assert!(en.contains("\n## How to refine it\nThe rules file has the shape {\"<repo>\": {\"flow\": {…}}}.") && en.ends_with("Do not hide files with skip to get past the check.\n"));
        // 같은 줄 수 — 번역이 목록 줄을 늘리거나 줄이지 않는다
        assert_eq!(ko.lines().count(), en.lines().count());
    }
}
