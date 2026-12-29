//! 손 지도(`.code-lanes/flow.json`)의 `runtime` — 코드가 도는 자리(상자) · 상자 사이 통신 · 일이 끝나고 남는 결과.
//! 지도 만들기가 읽는 꼴(places · outputs · 갈래의 bands)로 바꾸고, `code-lanes map check` 가 짚을 것을 모은다. 읽는 쪽이 AI 라 글은 영어다.
use crate::draft::{arr, s};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

const BOXES: usize = 16;
const LINKS: usize = 48;
const RESULTS: usize = 16;
const MATCHES: usize = 1000;
const PROOFS: usize = 200;
/// 화면의 좁은 칸에 두세 줄로 들어가는 이름 길이 · 그 칸 한 줄에 드는 낱말 길이(더 길면 낱말 가운데서 꺾인다)
const NAME: usize = 40;
const WORD: usize = 16;

fn named(v: &Value) -> bool {
    v.as_str().is_some_and(|t| !t.trim().is_empty() && !t.contains(char::is_control))
}

/// 통신이 어느 갈래의 것인지 — `lane` 은 글 하나이거나 글의 목록이다(flow.edges 와 같은 꼴). 없으면 모든 갈래의 것
fn lanes_of(link: &Value) -> Vec<&str> {
    let one = &link["lane"];
    one.as_array().map_or_else(|| one.as_str().into_iter().collect(), |all| all.iter().filter_map(Value::as_str).collect())
}

/// 이대로는 그릴 수 없는 곳 — 이런 파일은 받지 않는다(앞 지도가 남는다)
pub(crate) fn misshapen(run: &Value) -> Vec<String> {
    if run.is_null() {
        return Vec::new();
    }
    let Some(map) = run.as_object() else { return vec!["runtime must be an object with \"boxes\", \"links\" and \"results\"".into()] };
    let mut out: Vec<String> = map.keys().filter(|k| !["boxes", "links", "results"].contains(&k.as_str())).map(|k| format!("runtime: {k:?} is not a key: the keys are boxes, links, results")).collect();
    let all = |key: &str, field: &str| arr(&run[key]).iter().map(|x| x[field].as_array().map_or(1, Vec::len)).sum::<usize>();
    let proofs = ["boxes", "links", "results"].iter().map(|k| all(k, "at")).sum();
    for (what, n, most) in [("boxes", arr(&run["boxes"]).len(), BOXES), ("links", arr(&run["links"]).len(), LINKS), ("results", arr(&run["results"]).len(), RESULTS), ("boxes: match", all("boxes", "match"), MATCHES), ("at", proofs, PROOFS)] {
        if n > most {
            return vec![format!("runtime.{what}: {n} entries, the limit is {most}")];
        }
    }
    let mut boxes = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for key in ["boxes", "links", "results"] {
        if !run[key].is_null() && !run[key].is_array() {
            out.push(format!("runtime.{key} must be a list"));
        }
        for one in arr(&run[key]) {
            if !one["at"].is_null() && !one["at"].is_array() {
                out.push(format!("runtime.{key}: \"at\" must be a list of {{\"file\", \"re\"}}"));
            }
            if key == "links" {
                if !one["lane"].is_null() && (lanes_of(one).is_empty() || lanes_of(one).len() != one["lane"].as_array().map_or(1, Vec::len)) {
                    out.push(format!("runtime.links: \"lane\" must be a lane id or a list of lane ids (got {})", one["lane"]));
                }
                continue;
            }
            match one["id"].as_str().filter(|id| named(&one["id"]) && !id.contains(':')) {
                Some(id) => {
                    if !seen.insert((key, id)) {
                        out.push(format!("runtime.{key}: two entries have the id {id:?}"));
                    }
                    if key == "boxes" {
                        boxes.insert(id);
                    }
                }
                None => out.push(format!("runtime.{key}: every entry needs an \"id\": a text without ':' (got {})", one["id"])),
            }
            if !named(&one["label"]) {
                out.push(format!("runtime.{key}: {} needs a \"label\"", one["id"]));
            }
        }
    }
    for (key, ends) in [("links", &["from", "to"][..]), ("results", &["after"][..])] {
        for one in arr(&run[key]) {
            for end in ends.iter().filter(|e| !one[**e].as_str().is_some_and(|b| boxes.contains(b))) {
                out.push(format!("runtime.{key}: {end} {} is not the id of a box", one[*end]));
            }
        }
    }
    out
}

/// runtime → 지도 만들기가 읽는 places. 모르는 칸은 옮기지 않는다(근거를 넓게 찾는 outputs.from 같은 칸은 저장소 파일에 열지 않는다)
pub(crate) fn fill(conf: &mut Value) {
    let Some(run) = conf.get_mut("runtime").map(Value::take) else { return };
    if let Some(map) = conf.as_object_mut() {
        map.remove("runtime");
    }
    if arr(&run["boxes"]).is_empty() {
        return;
    }
    let of = |v: &Value| format!("place:{}", s(v));
    let copy = |v: &Value, keys: &[&str]| -> Map<String, Value> { keys.iter().filter_map(|k| v.get(*k).map(|x| (k.to_string(), x.clone()))).collect() };
    let boxes: Vec<Value> = arr(&run["boxes"])
        .iter()
        .map(|b| {
            let mut one = copy(b, &["label", "desc", "at"]);
            one.insert("id".into(), json!(of(&b["id"])));
            Value::Object(one)
        })
        .collect();
    let attach: Vec<Value> = arr(&run["boxes"]).iter().filter(|b| !b["match"].is_null()).map(|b| json!({"match": b["match"], "box": of(&b["id"])})).collect();
    let links: Vec<Value> = arr(&run["links"])
        .iter()
        .map(|l| {
            let mut one = copy(l, &["label", "at", "lane"]);
            one.insert("from".into(), json!(of(&l["from"])));
            one.insert("to".into(), json!(of(&l["to"])));
            Value::Object(one)
        })
        .collect();
    let results: Vec<Value> = arr(&run["results"])
        .iter()
        .map(|r| {
            let mut one = copy(r, &["label", "desc", "at"]);
            one.insert("id".into(), json!(format!("out:{}", s(&r["id"]))));
            one.insert("after".into(), json!(of(&r["after"])));
            Value::Object(one)
        })
        .collect();
    conf["places"] = json!({"from_project": true, "boxes": boxes, "links": links, "attach": attach, "results": results});
}

/// 흐름의 원 → 상자 (attach 에는 폴더 모듈의 줄도 섞여 있다)
fn seated(places: &Value) -> impl Iterator<Item = &Value> {
    arr(&places["attach"]).iter().filter(|a| s(&a["source"]).starts_with("flow:"))
}

/// 갈래마다 단계를 따라가며 어느 상자에서 도는지 — 그 단계에 앉은 원이 가장 많이 도는 상자. 상자가 바뀌는 단계에서 띠가 새로 시작한다.
/// 상자가 하나뿐인 지도에는 띠를 두지 않는다: 갈래마다 같은 이름만 되풀이된다.
pub(crate) fn bands(flow: &Value, places: &Value) -> BTreeMap<String, Value> {
    let mut runs: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    // 원의 파일이 여러 상자에서 돌면 가장 많은 파일이 도는 상자가 그 원의 자리다(같으면 둘 다)
    let mut most: BTreeMap<&str, u64> = BTreeMap::new();
    let files = |a: &Value| a["files"].as_u64().unwrap_or(1);
    seated(places).for_each(|a| {
        let top = most.entry(s(&a["source"])).or_default();
        *top = (*top).max(files(a));
    });
    for a in seated(places).filter(|a| most.get(s(&a["source"])) == Some(&files(a))) {
        runs.entry(s(&a["source"])).or_default().push(s(&a["target"]));
    }
    let mut out = BTreeMap::new();
    if runs.values().flatten().collect::<BTreeSet<_>>().len() < 2 {
        return out;
    }
    let order: Vec<&str> = arr(&places["boxes"]).iter().map(|b| s(&b["id"])).collect();
    let stage: BTreeMap<&str, &str> = arr(&flow["nodes"]).iter().map(|n| (s(&n["id"]), s(&n["stage"]))).collect();
    for lane in arr(&flow["lanes"]) {
        let id = s(&lane["id"]);
        let circles: BTreeSet<&str> = arr(&flow["edges"]).iter().chain(arr(&flow["inner"])).filter(|e| arr(&e["lanes"]).iter().any(|l| s(l) == id)).flat_map(|e| [s(&e["source"]), s(&e["target"])]).collect();
        let (mut got, mut now): (Vec<Value>, &str) = (Vec::new(), "");
        for st in arr(&flow["stages"]).iter().map(|st| s(&st["id"])) {
            let here = circles.iter().filter(|c| stage.get(*c) == Some(&st)).filter_map(|c| runs.get(c)).flatten();
            let mut votes: BTreeMap<&str, usize> = BTreeMap::new();
            here.for_each(|b| *votes.entry(b).or_default() += 1);
            // 같은 수면 앞 단계의 상자가 이어지고, 그것도 아니면 파일에 먼저 적은 상자
            let best = votes.iter().max_by_key(|(b, n)| (**n, **b == now, std::cmp::Reverse(order.iter().position(|o| o == *b)))).map(|(b, _)| *b);
            if let Some(b) = best.filter(|b| *b != now) {
                got.push(match (now, talk(places, id, now, b)) {
                    ("", _) => json!({"stage": st, "box": b}),
                    (_, Some(via)) => json!({"stage": st, "box": b, "via": via}),
                    (_, None) => json!({"stage": st, "box": b, "apart": true}),
                });
                now = b;
            }
        }
        if !got.is_empty() {
            out.insert(id.to_string(), json!(got));
        }
    }
    out
}

/// 갈래마다, 제 단계의 띠가 말하는 상자에서는 돌지 않는 원 → 그 원이 도는 상자들. 띠는 그 단계의 원 대부분이 도는 곳이라
/// 섞여 앉은 원에는 틀린 말이 된다 — 화면이 그 원의 이름 밑에 제 자리를 적는다
pub(crate) fn strays(flow: &Value, places: &Value) -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
    let mut runs: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    seated(places).for_each(|a| runs.entry(s(&a["source"])).or_default().push(s(&a["target"])));
    let order: BTreeMap<&str, usize> = arr(&flow["stages"]).iter().enumerate().map(|(i, st)| (s(&st["id"]), i)).collect();
    let stage: BTreeMap<&str, usize> = arr(&flow["nodes"]).iter().filter_map(|n| Some((s(&n["id"]), *order.get(s(&n["stage"]))?))).collect();
    let mut out: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
    for lane in arr(&flow["lanes"]) {
        let strip = |at: usize| arr(&lane["bands"]).iter().rfind(|b| order.get(s(&b["stage"])).is_some_and(|i| *i <= at)).map(|b| s(&b["box"]));
        for id in arr(&flow["edges"]).iter().chain(arr(&flow["inner"])).filter(|e| arr(&e["lanes"]).contains(&lane["id"])).flat_map(|e| [s(&e["source"]), s(&e["target"])]) {
            let (Some(own), Some(here)) = (runs.get(id), stage.get(id).and_then(|at| strip(*at))) else { continue };
            if !own.contains(&here) {
                out.entry(s(&lane["id"]).to_string()).or_default().entry(id.to_string()).or_insert_with(|| own.iter().map(|b| b.to_string()).collect());
            }
        }
    }
    out
}

/// 두 상자가 말을 주고받는 길의 글 — 모든 통신이 한쪽으로 이어질 때만(되돌아오는 길은 거꾸로 이어진다).
/// 방향을 안 보면 "브라우저 → 서버 → 검색 ← 적재기" 처럼 같은 상자를 쓰는 남남을 이어 없는 통신을 말하게 된다
/// 갈래를 적은 통신은 그 갈래의 띠에만 나오고, 거기서는 같은 두 상자 사이의 갈래 없는 통신을 대신한다 — 상태 페이지는 HTTP 로만
/// 묻는데 대시보드가 쓰는 웹소켓까지 띠에 적히면 틀린 말이 된다
fn talk(places: &Value, lane: &str, from: &str, to: &str) -> Option<String> {
    let all = arr(&places["links"]);
    let own = |l: &Value| lanes_of(l).contains(&lane);
    let used: Vec<&Value> = all.iter().filter(|l| own(l) || (lanes_of(l).is_empty() && !all.iter().any(|o| own(o) && o["source"] == l["source"] && o["target"] == l["target"]))).collect();
    let walk = |a: &str, b: &str| -> Option<Vec<String>> {
        let mut seen: BTreeMap<&str, Vec<String>> = BTreeMap::from([(a, Vec::new())]);
        let mut todo = std::collections::VecDeque::from([a]);
        while let Some(at) = todo.pop_front() {
            if at == b {
                return seen.remove(at);
            }
            for l in used.iter().filter(|l| s(&l["source"]) == at) {
                let next = s(&l["target"]);
                if !seen.contains_key(next) {
                    let mut said = seen[at].clone();
                    said.push(s(&l["label"]).to_string());
                    seen.insert(next, said);
                    todo.push_back(next);
                }
            }
        }
        None
    };
    let said = walk(from, to).or_else(|| walk(to, from).map(|mut back| {
        back.reverse();
        back
    }))?;
    Some(said.join(" · "))
}

/// 지은 지도(data)와 적은 것(conf.places)을 견줘 — 고칠 것
pub(crate) fn todo(conf: &Value, data: &Value) -> Vec<String> {
    let mut out: Vec<String> = arr(&data["_stats"]["places"]["dropped"]).iter().map(|d| {
        let (kind, name) = (s(&d[0]), s(&d[1]));
        match kind {
            "box" => format!("runtime box {name:?} is not drawn: its \"match\" takes no file of a circle and none of its \"at\" matches a line"),
            "link" => format!("runtime link {name} is not drawn: a box of it is missing, or none of its \"at\" matches a line"),
            _ => format!("runtime result {name:?} is not drawn: its box is missing, or none of its \"at\" matches a line"),
        }
    }).collect();
    let label = names(data);
    if !arr(&conf["places"]["boxes"]).is_empty() {
        for lane in arr(&data["flow"]["lanes"]) {
            for pair in arr(&lane["bands"]).windows(2) {
                let (a, b) = (s(&pair[0]["box"]), s(&pair[1]["box"]));
                if s(&pair[1]["link"]).is_empty() {
                    out.push(format!("lane {:?} goes from {:?} to {:?}, but no runtime link joins them: add one that says how they talk (HTTP, a queue, a file)", s(&lane["label"]), label(a), label(b)));
                }
            }
        }
    }
    let known: BTreeSet<&str> = arr(&data["flow"]["lanes"]).iter().map(|l| s(&l["id"])).collect();
    for l in arr(&conf["places"]["links"]) {
        for lane in lanes_of(l).into_iter().filter(|lane| !known.contains(lane)) {
            out.push(format!("runtime link {:?} -> {:?}: {lane:?} is not a lane id", label(s(&l["from"])), label(s(&l["to"]))));
        }
    }
    let mut once = BTreeSet::new();
    out.retain(|row| once.insert(row.clone()));
    out
}

fn names(data: &Value) -> impl Fn(&str) -> String + '_ {
    let all: BTreeMap<&str, &str> = arr(&data["places"]["boxes"]).iter().map(|b| (s(&b["id"]), s(&b["label"]))).collect();
    move |id: &str| all.get(id).copied().unwrap_or(id).to_string()
}

/// 읽기 어렵거나 빠진 듯한 곳
pub(crate) fn hints(data: &Value) -> Vec<String> {
    let boxes = arr(&data["places"]["boxes"]);
    if boxes.is_empty() {
        return vec!["the page has room for a Runtime and a Results column at the right, and this file has no \"runtime\": say where the code runs, what it talks to and what the user gets".into()];
    }
    let label = names(data);
    let mut out = Vec::new();
    let long: Vec<String> = boxes.iter().chain(arr(&data["outputs"])).map(|b| s(&b["label"])).filter(|l| l.chars().count() > NAME).map(|l| format!("{l:?}")).collect();
    if !long.is_empty() {
        out.push(format!("runtime names longer than {NAME} characters do not fit their box: {}", long.join(", ")));
    }
    let split: Vec<String> = boxes.iter().map(|b| s(&b["label"])).filter(|l| l.split_whitespace().any(|w| w.chars().count() > WORD)).map(|l| format!("{l:?}")).collect();
    if !split.is_empty() {
        out.push(format!("runtime names with a word longer than {WORD} characters break inside that word: {}", split.join(", ")));
    }
    if arr(&data["outputs"]).is_empty() {
        out.push("runtime has no \"results\": what does the user have when a job is done (a page, text on the terminal, a file, a row in a database)?".into());
    }
    let (flow, places) = (&data["flow"], &data["places"]);
    let name: BTreeMap<&str, &str> = arr(&flow["nodes"]).iter().map(|n| (s(&n["id"]), s(&n["label"]))).collect();
    let away = strays(flow, places);
    let mut once = BTreeSet::new();
    let odd: Vec<String> = arr(&flow["lanes"])
        .iter()
        .flat_map(|lane| away.get(s(&lane["id"])).into_iter().flatten().map(move |(id, own)| (lane, id, own)))
        .filter(|(_, id, _)| once.insert(*id))
        .map(|(lane, id, own)| format!("{:?} in {} (lane {:?})", name.get(id.as_str()).copied().unwrap_or(id), own.iter().map(|b| format!("{:?}", label(b))).collect::<Vec<_>>().join(" and "), s(&lane["label"])))
        .collect();
    if !odd.is_empty() {
        out.push(format!("circles that do not run where the strip over their stage says; the page writes their own place under the name: {}. If the next stage runs in that place, move the circle there; if the place is wrong, correct the box's \"match\"", odd.join(", ")));
    }
    out
}

/// 화면을 못 보는 AI 에게 — 오른쪽 두 칸을 글로
pub(crate) fn told(data: &Value) -> Vec<String> {
    let boxes = arr(&data["places"]["boxes"]);
    if boxes.is_empty() {
        return Vec::new();
    }
    let label = names(data);
    let place = |v: &Value| v["evidence"].get(0).map_or(String::new(), |e| format!(" ({}:{})", s(&e["file"]), e["line"]));
    // 화면의 상자도 흐름에 선 원만 센다 — 지도 아래의 시험 · 빌드 파일 · 켜지 않은 본보기까지 세면 "여기서 돈다" 가 거짓이 된다
    let on_map: BTreeSet<&str> = arr(&data["flow"]["nodes"]).iter().filter(|n| n["alone"].is_null()).map(|n| s(&n["id"])).collect();
    let mut out = vec!["runtime, from top to bottom:".to_string()];
    for b in boxes {
        let id = s(&b["id"]);
        let circles = seated(&data["places"]).filter(|a| s(&a["target"]) == id && on_map.contains(s(&a["source"]))).map(|a| s(&a["source"])).collect::<BTreeSet<_>>().len();
        out.push(format!("  {:?}: {circles} circles of the map run here", s(&b["label"])));
        out.extend(arr(&data["places"]["links"]).iter().filter(|l| s(&l["source"]) == id).map(|l| format!("     -> {:?}: {}{}", label(s(&l["target"])), s(&l["label"]), place(l))));
        out.extend(arr(&data["outputs"]).iter().filter(|o| s(&o["after"]) == id).map(|o| format!("     result {:?}{}", s(&o["label"]), place(o))));
    }
    // 갈래 위의 띠 — 화면에서야 틀린 곳이 보이던 것을 글로도
    let order: Vec<&str> = arr(&data["flow"]["stages"]).iter().map(|st| s(&st["id"])).collect();
    let strips: Vec<String> = arr(&data["flow"]["lanes"]).iter().filter(|l| !arr(&l["bands"]).is_empty()).map(|l| {
        let parts: Vec<String> = arr(&l["bands"]).iter().map(|b| {
            let over = match s(&b["link"]) { "" => String::new(), words => format!(" under the words {words:?}") };
            format!("{:?} from stage {}{over}", label(s(&b["box"])), order.iter().position(|x| *x == s(&b["stage"])).map_or(0, |k| k + 1))
        }).collect();
        format!("  {:?}: {}", s(&l["label"]), parts.join(", "))
    }).collect();
    if !strips.is_empty() {
        out.push("the strip over each lane: the box where most of its circles in a stage run, and the label of the runtime link where the box changes (words of a link without \"lane\" stand over every lane, so they must be true for each):".into());
        out.extend(strips);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runtime_that_cannot_be_drawn_is_refused() {
        assert_eq!(misshapen(&Value::Null), Vec::<String>::new());
        let good = json!({"boxes": [{"id": "a", "label": "Browser", "match": ["web/"]}, {"id": "b", "label": "Server", "match": "srv/"}],
            "links": [{"from": "a", "to": "b", "label": "HTTP", "at": [{"file": "web/a.ts", "re": "fetch"}]}], "results": [{"id": "p", "label": "Page", "after": "a", "at": [{"file": "web/a.ts", "re": "x"}]}]});
        assert_eq!(misshapen(&good), Vec::<String>::new());
        for (bad, want) in [
            (json!([]), "must be an object"),
            (json!({"places": []}), "\"places\" is not a key"),
            (json!({"boxes": {}}), "runtime.boxes must be a list"),
            (json!({"boxes": [{"id": "a:b", "label": "A"}]}), "needs an \"id\""),
            (json!({"boxes": [{"id": "a", "label": "A"}, {"id": "a", "label": "B"}]}), "two entries have the id"),
            (json!({"boxes": [{"id": "a", "label": "x\ny"}]}), "needs a \"label\""),
            (json!({"boxes": [{"id": "a", "label": "A", "at": "x"}]}), "\"at\" must be a list"),
            (json!({"boxes": [{"id": "a", "label": "A"}], "links": [{"from": "a", "to": "zz"}]}), "to \"zz\" is not the id of a box"),
            (json!({"boxes": [{"id": "a", "label": "A"}, {"id": "b", "label": "B"}], "links": [{"from": "a", "to": "b", "lane": 3}]}), "\"lane\" must be a lane id"),
            (json!({"boxes": [{"id": "a", "label": "A"}, {"id": "b", "label": "B"}], "links": [{"from": "a", "to": "b", "lane": ["x", 3]}]}), "\"lane\" must be a lane id"),
            (json!({"results": [{"id": "r", "label": "R", "after": "a"}]}), "after \"a\" is not the id of a box"),
            (json!({"boxes": vec![json!({"id": "a", "label": "A"}); BOXES + 1]}), "the limit is"),
        ] {
            assert!(misshapen(&bad).iter().any(|g| g.contains(want)), "{want} {:?}", misshapen(&bad));
        }
    }

    /// 띠가 바뀌는 자리의 통신 — 한쪽으로 이어진 길만. 같은 상자를 함께 쓸 뿐인 두 자리는 이어진 것이 아니다
    #[test]
    fn two_places_talk_only_along_one_direction() {
        let link = |a: &str, b: &str, l: &str| json!({"source": a, "target": b, "label": l});
        let places = json!({"links": [link("web", "proxy", "HTTPS"), link("proxy", "app", "AJP"), link("app", "index", "query"), link("loader", "index", "chunks")]});
        assert_eq!(talk(&places, "one", "web", "app").as_deref(), Some("HTTPS · AJP"));
        assert_eq!(talk(&places, "one", "app", "web").as_deref(), Some("AJP · HTTPS"));
        assert_eq!(talk(&places, "one", "web", "loader"), None);
        assert_eq!(talk(&places, "one", "app", "loader"), None);
    }

    /// 갈래를 적은 통신은 그 갈래의 띠에만 — 거기서는 같은 두 상자의 갈래 없는 통신을 대신하고, 남의 갈래에는 나오지 않는다
    #[test]
    fn a_link_that_names_its_lanes_speaks_only_there() {
        let places = json!({"links": [{"source": "web", "target": "app", "label": "HTTP"}, {"source": "web", "target": "app", "label": "WebSocket", "lane": ["live", "chat"]}, {"source": "app", "target": "db", "label": "SQL", "lane": "save"}]});
        assert_eq!(talk(&places, "page", "web", "app").as_deref(), Some("HTTP"));
        assert_eq!(talk(&places, "live", "web", "app").as_deref(), Some("WebSocket"));
        assert_eq!(talk(&places, "save", "web", "db").as_deref(), Some("HTTP · SQL"));
        assert_eq!(talk(&places, "page", "app", "db"), None);
    }

    /// 두 상자에서 도는 파일이 든 원은 파일이 더 많이 도는 상자에 선다. 같으면 앞 단계의 상자를 이어 간다
    #[test]
    fn a_band_starts_where_most_of_the_circle_runs() {
        let flow = json!({"stages": [{"id": "a"}, {"id": "b"}, {"id": "c"}], "nodes": [{"id": "flow:a:x", "stage": "a"}, {"id": "flow:b:y", "stage": "b"}, {"id": "flow:c:z", "stage": "c"}],
            "lanes": [{"id": "l"}], "edges": [{"source": "flow:a:x", "target": "flow:b:y", "lanes": ["l"]}, {"source": "flow:b:y", "target": "flow:c:z", "lanes": ["l"]}]});
        let at = |n: &str, b: &str, files: u64| json!({"source": n, "target": b, "files": files});
        let places = json!({"boxes": [{"id": "srv"}, {"id": "job"}, {"id": "fn"}], "links": [{"source": "job", "target": "fn", "label": "call"}],
            "attach": [at("flow:a:x", "srv", 2), at("flow:a:x", "job", 5), at("flow:b:y", "srv", 1), at("flow:b:y", "job", 1), at("flow:c:z", "fn", 3), at("folder", "srv", 9)]});
        assert_eq!(bands(&flow, &places)["l"], json!([{"stage": "a", "box": "job"}, {"stage": "c", "box": "fn", "via": "call"}]));
    }

    /// 띠와 다른 곳에서 도는 원은 제 자리를 이름 밑에 적는다 — 띠의 상자에서도 도는 원 · 어디서 도는지 모르는 원은 적지 않는다
    #[test]
    fn a_circle_that_runs_elsewhere_than_its_strip_says_so() {
        let edge = |a: &str, b: &str| json!({"source": a, "target": b, "lanes": ["l"]});
        let mut flow = json!({"stages": [{"id": "a"}, {"id": "b"}], "nodes": [{"id": "flow:a:x", "stage": "a", "label": "Form"}, {"id": "flow:a:y", "stage": "a", "label": "Socket"}, {"id": "flow:a:n", "stage": "a", "label": "Unknown"}, {"id": "flow:b:z", "stage": "b", "label": "Both"}, {"id": "flow:b:w", "stage": "b", "label": "Page"}],
            "lanes": [{"id": "l", "label": "Ask", "bands": [{"stage": "a", "box": "srv"}]}], "edges": [edge("flow:a:x", "flow:b:z"), edge("flow:a:y", "flow:b:z"), edge("flow:a:n", "flow:b:z")], "inner": [edge("flow:b:z", "flow:b:w")]});
        let at = |n: &str, b: &str| json!({"source": n, "target": b, "files": 1});
        let places = json!({"boxes": [{"id": "srv", "label": "Server"}, {"id": "web", "label": "Browser"}], "attach": [at("flow:a:x", "web"), at("flow:a:y", "srv"), at("flow:b:z", "srv"), at("flow:b:z", "web"), at("flow:b:w", "web")]});
        assert_eq!(json!(strays(&flow, &places)), json!({"l": {"flow:a:x": ["web"], "flow:b:w": ["web"]}}));
        let said = hints(&json!({"flow": flow, "places": places, "outputs": [{"label": "Page"}]}));
        assert!(said.len() == 1 && said[0].starts_with("circles that do not run where the strip") && said[0].contains("\"Form\" in \"Browser\" (lane \"Ask\"), \"Page\" in \"Browser\"") , "{said:?}");
        // 띠가 없는 갈래에는 견줄 말이 없다
        flow["lanes"][0]["bands"] = json!([]);
        assert!(strays(&flow, &places).is_empty());
    }

    /// 상자 한 줄보다 긴 낱말은 화면에서 가운데가 꺾인다 — 긴 이름과 따로 말한다
    #[test]
    fn a_word_too_long_for_its_box_is_named() {
        let data = |label: &str| json!({"places": {"boxes": [{"id": "place:a", "label": label}]}, "outputs": [{"label": "Page"}]});
        assert!(hints(&data("notification-dispatcher queue"))[0].contains("longer than 16 characters break inside that word: \"notification-dispatcher queue\""));
        assert_eq!(hints(&data("Mail and chat services")), Vec::<String>::new());
    }

    #[test]
    fn a_file_without_runtime_keeps_its_rules_as_they_were() {
        let mut conf = json!({"flow": {"stages": []}});
        fill(&mut conf);
        assert_eq!(conf, json!({"flow": {"stages": []}}));
        // 모르는 칸은 옮기지 않는다
        let mut conf = json!({"flow": {}, "runtime": {"boxes": [{"id": "a", "label": "A", "match": "x/", "from": [{"in": ["*"], "re": "."}]}], "results": [{"id": "r", "label": "R", "after": "a", "from": [{"in": ["*"], "re": "."}]}]}});
        fill(&mut conf);
        assert!(conf.get("runtime").is_none() && conf.get("outputs").is_none() && !conf.to_string().contains("\"in\""), "{conf}");
        assert_eq!(conf["places"]["results"][0], json!({"id": "out:r", "label": "R", "after": "place:a"}));
    }
}
