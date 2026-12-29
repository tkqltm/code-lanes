//! 파일 하나를 함수로 나눠 여러 원에 앉히기(flow.parts). 규칙에 적은 파일만 본다 — 안 적으면 아무것도 읽지 않고 지도는 그 전과 바이트까지 같다.
//! 한 파일이 찾기 · 검사 · 실행을 다 하면(cobra 의 command.go) 파일 원 하나로는 그 일의 차례를 그릴 수 없다.
use super::*;
use std::io::Read;

/// 함수 · 클래스 하나 — 담은 것(메서드의 클래스)이 없으면 owner 는 빈 글
struct Def {
    name: String,
    owner: String,
    from: i64,
    to: i64,
    /// 함수를 담은 변수 · 열쇠다(refgraph::HELD)
    held: bool,
}

impl Def {
    fn full(&self) -> String {
        if self.owner.is_empty() { self.name.clone() } else { format!("{}.{}", self.owner, self.name) }
    }
}

/// 선이 닿는 정의 — 줄, 또는 줄이 없으면 이름(같은 이름의 정의가 여럿이라 하나로 못 정한 것 — 트레잇 메서드)
enum Aim {
    Line(i64),
    Name(String),
}

/// 나눈 파일의 정의와, 그 파일에 닿는 확인된 선(받는 정의를 붙여서). 같은 파일 안 부름도 든다
#[derive(Default)]
pub(super) struct Table {
    files: BTreeSet<String>,
    defs: BTreeMap<String, Vec<Def>>,
    calls: Vec<Call>,
}

/// 나눈 파일에 닿는 선 하나. known = 부름 · 쓰임(아니면 가져오기 줄 — 이 파일이 저 파일을 안다는 것뿐)
struct Call {
    pair: CodePair,
    to: Aim,
    known: bool,
}

#[derive(Deserialize)]
struct PNode<'a> {
    #[serde(borrow)]
    id: Option<Field<'a>>,
    #[serde(borrow)]
    label: Option<Field<'a>>,
    #[serde(borrow)]
    source_file: Option<Field<'a>>,
    #[serde(borrow)]
    source_location: Option<Field<'a>>,
    #[serde(rename = "_end")]
    end: Option<i64>,
    #[serde(rename = "_owner", borrow)]
    owner: Option<Field<'a>>,
    #[serde(rename = "_listed", borrow)]
    listed: Option<Field<'a>>,
}

#[derive(Deserialize)]
struct PGraph<'a> {
    #[serde(default, borrow)]
    nodes: Vec<PNode<'a>>,
    #[serde(default, borrow)]
    links: Vec<GLink<'a>>,
    #[serde(default, borrow)]
    local_links: Vec<GLink<'a>>,
}

/// 규칙이 나누는 파일 — 없으면 아래 셋은 그래프를 읽지 않는다
fn split_files(conf: &Value) -> Option<BTreeSet<&str>> {
    let files: BTreeSet<&str> = arr(&conf["flow"]["parts"]).iter().map(|p| s(&p["file"])).filter(|f| !f.is_empty()).collect();
    (!files.is_empty()).then_some(files)
}

pub(super) fn of_file(conf: &Value, gpath: &Path) -> Result<Option<Table>, String> {
    let Some(files) = split_files(conf) else { return Ok(None) };
    let raw = std::fs::read(gpath).map_err(|e| format!("{}: {e}", gpath.display()))?;
    let graph: PGraph = serde_json::from_slice(&raw).map_err(|e| format!("{}: {e}", gpath.display()))?;
    Ok(Some(table(&files, &graph)))
}

pub(super) fn of_value(conf: &Value, graph: &Value) -> Result<Option<Table>, String> {
    let Some(files) = split_files(conf) else { return Ok(None) };
    let graph = PGraph::deserialize(graph).map_err(|e| kof("그래프 풀기: {}", &[&e]))?;
    Ok(Some(table(&files, &graph)))
}

pub(super) fn of_text(conf: &Value, text: &crate::textgraph::TextGraph) -> Result<Option<Table>, String> {
    let Some(files) = split_files(conf) else { return Ok(None) };
    let links = |key: &str| text.par_map(key, |b| serde_json::from_slice::<Vec<GLink>>(b).map_err(|e| e.to_string()));
    let nodes = text.par_map("nodes", |b| serde_json::from_slice::<Vec<PNode>>(b).map_err(|e| e.to_string()));
    let graph = nodes.and_then(|nodes| Ok(PGraph { nodes, links: links("links")?, local_links: links("local_links")? })).map_err(|e| kof("그래프 풀기: {}", &[&e]))?;
    Ok(Some(table(&files, &graph)))
}

fn line_no(at: &Option<Field>) -> i64 {
    opt_str(at).strip_prefix('L').and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn table(files: &BTreeSet<&str>, graph: &PGraph) -> Table {
    let mut out = Table { files: files.iter().map(|f| f.to_string()).collect(), ..Table::default() };
    let bare = |n: &PNode| opt_str(&n.label).trim_end_matches("()").trim_start_matches('.').to_string();
    let mut at: HashMap<Cow<str>, (&str, i64, &PNode), Fx> = HashMap::default();
    for n in &graph.nodes {
        let (file, from) = (opt_str(&n.source_file), line_no(&n.source_location));
        at.insert(id_key(&n.id), (file, from, n));
        // 값의 이름(변수 · 상수) · 형 별칭은 원에 앉힐 함수가 아니다
        if let (true, Some(to)) = (from > 0 && files.contains(file) && !matches!(opt_str(&n.listed), "value" | "alias"), n.end.filter(|to| *to >= from)) {
            out.defs.entry(file.to_string()).or_default().push(Def { name: bare(n), owner: opt_str(&n.owner).to_string(), from, to, held: opt_str(&n.listed) == crate::refgraph::HELD });
        }
    }
    let ends = |l: &GLink| Some((*at.get(&*id_key(&l.source))?, *at.get(&*id_key(&l.target))?));
    let aim = |line: i64, n: &PNode| if line > 0 { Aim::Line(line) } else { Aim::Name(bare(n)) };
    for l in graph.links.iter().filter(|l| link_ok(l)) {
        let Some(((fa, ..), (fb, to, n))) = ends(l) else { continue };
        if fa != fb && (files.contains(fa) || files.contains(fb)) {
            let pair = (fa.to_string(), fb.to_string(), link_line(l).filter(|_| opt_str(&l.source_file) == fa));
            out.calls.push(Call { pair, to: aim(to, n), known: opt_str(&l.relation) == "calls" });
        }
    }
    // 같은 파일 안 부름은 이름으로 맞춘 것이다 — 후보가 여럿인 것(AMBIGUOUS)은 긋지 않는다
    for l in graph.local_links.iter().filter(|l| l.confidence.as_ref().and_then(Field::as_str) != Some("AMBIGUOUS")) {
        let Some(((fa, ..), (fb, to, n))) = ends(l) else { continue };
        if fa == fb && files.contains(fa) {
            let pair = (fa.to_string(), fb.to_string(), Some(line_no(&l.source_location)).filter(|n| *n > 0));
            out.calls.push(Call { pair, to: aim(to, n), known: true });
        }
    }
    out
}

/// 함수로 나눈 원 하나 — 그 파일도 이 원에 앉는다
struct Seat {
    nid: String,
    label: String,
    file: String,
    names: BTreeSet<String>,
}

/// 앉은 함수의 줄 범위 — 겹치면(함수 안 함수) 짧은 것이 이긴다
struct Span {
    from: i64,
    to: i64,
    seat: usize,
}

/// 나눈 파일의 줄 → 원, 그리고 그 파일에 닿는 선의 두 끝
#[derive(Default)]
pub struct Split {
    seats: Vec<Seat>,
    spans: BTreeMap<String, Vec<Span>>,
    /// code_pairs 가운데 이 차례부터가 나눈 파일에 닿는 선이고, ends 가 그 두 끝의 원이다(None = 그 파일의 규칙대로)
    first: usize,
    ends: Vec<[Option<usize>; 2]>,
    /// 맞는 함수가 없는 이름 — (파일, 이름)
    pub(super) missing: Vec<(String, String)>,
    /// 적은 함수가 모두 다른 원에 앉아 이 파일에서 아무것도 받지 못한 원 — (파일, 원)
    pub(super) idle: Vec<(String, String)>,
    /// 어느 원의 함수를 부르는지 몰라 긋지 않은 부름 — (파일, 이름) → 수
    unsure: BTreeMap<(String, String), usize>,
}

/// 이름 하나가 정의에 맞는가 — 0 = 담은 클래스까지 적은 이름, 1 = 이름만, 2 = `*` 틀, 3 = 담은 클래스의 이름. 작을수록 콕 집은 것이다
fn fits(def: &Def, want: &str) -> Option<u8> {
    let full = def.full();
    if want == full {
        return Some(0);
    }
    if want == def.name {
        return Some(1);
    }
    if want.contains(['*', '?', '[']) && (rules::fnmatch(&def.name, want) || rules::fnmatch(&full, want)) {
        return Some(2);
    }
    (!def.owner.is_empty() && want == def.owner).then_some(3)
}

impl Split {
    /// pairs = 파일 사이 선. 나눈 파일에 닿는 것을 빼고 표의 것(같은 파일 안 부름까지)을 뒤에 붙인다.
    pub(super) fn new(flow: &Value, table: &Table, pairs: &mut Vec<CodePair>) -> Split {
        let mut out = Split::default();
        // 파일마다 정의 차례대로 — 그 정의가 앉은 (얼마나 콕 집었나, 원). 함수 하나는 한 원에만 앉는다: 더 콕 집은 이름, 같으면 먼저 적은 것
        let mut won: BTreeMap<&str, Vec<Option<(u8, usize)>>> = BTreeMap::new();
        for part in arr(&flow["parts"]) {
            let (file, nid) = (s(&part["file"]), format!("{FLOW_ID}{}:{}", s(&part["stage"]), s(&part["node"])));
            let defs = table.defs.get(file).map_or(&[][..], Vec::as_slice);
            let seat = out.seats.iter().position(|x| x.nid == nid && x.file == file).unwrap_or(out.seats.len());
            if seat == out.seats.len() {
                // 규칙이 만드는 원에 끼어 앉으면 이름은 규칙의 것이다(파일 차례에 따라 이 쪽이 원을 먼저 만들 수 있다).
                // 같은 원에 여러 번 앉히면서 한 번만 이름을 적을 수 있다 — 적은 것 가운데 첫째를 쓴다
                let same = |r: &&Value| r["stage"] == part["stage"] && r["node"] == part["node"] && !s(&r["label"]).is_empty();
                let named = arr(&flow["rules"]).iter().find(same).or_else(|| arr(&flow["parts"]).iter().find(same));
                out.seats.push(Seat { nid, label: s(&named.unwrap_or(part)["label"]).to_string(), file: file.to_string(), names: BTreeSet::new() });
            }
            let won = won.entry(file).or_insert_with(|| vec![None; defs.len()]);
            // 같은 이름을 되풀이해 적어도 한 번만 맞춰 본다
            for want in strs(&part["defs"]).into_iter().collect::<BTreeSet<String>>() {
                let mut any = false;
                // 이름 하나를 콕 집은 것은 진짜 함수 · 클래스가 먼저다 — 같은 이름을 담은 변수(TS 의 `interface A` 와 `const A = make(…)`)까지 앉히면 전에 그린 지도가 바뀐다
                let real = defs.iter().any(|d| !d.held && fits(d, &want).is_some_and(|near| near < 2));
                for (def, won) in defs.iter().zip(won.iter_mut()) {
                    let Some(near) = fits(def, &want).filter(|near| !(def.held && real && *near < 2)) else { continue };
                    any = true;
                    if won.is_none_or(|(best, _)| near < best) {
                        *won = Some((near, seat));
                    }
                }
                if !any {
                    out.missing.push((file.to_string(), want));
                }
            }
        }
        for (file, won) in won {
            let defs = table.defs.get(file).map_or(&[][..], Vec::as_slice);
            let spans = out.spans.entry(file.to_string()).or_default();
            for (def, (_, seat)) in defs.iter().zip(won).filter_map(|(d, w)| Some((d, w?))) {
                spans.push(Span { from: def.from, to: def.to, seat });
                out.seats[seat].names.insert(format!("{file}: {}", def.full()));
            }
            spans.sort_by_key(|x| (x.to - x.from, x.from));
        }
        out.spans.retain(|_, v| !v.is_empty());
        let gone: BTreeSet<&str> = out.missing.iter().map(|m| m.0.as_str()).collect();
        out.idle = out.seats.iter().filter(|x| x.names.is_empty() && !gone.contains(x.file.as_str())).map(|x| (x.file.clone(), x.nid.clone())).collect();
        pairs.retain(|(a, b, _)| !table.files.contains(a) && !table.files.contains(b));
        out.first = pairs.len();
        // 가져오기 줄은 파일 머리에 있어 어느 함수의 것도 아니다 — 그 파일을 부르는 줄이 따로 있으면 그 줄이 말한다
        let called: HashSet<(&str, &str)> = table.calls.iter().filter(|c| c.known).map(|c| (c.pair.0.as_str(), c.pair.1.as_str())).collect();
        for Call { pair, to, known } in &table.calls {
            if !known && called.contains(&(pair.0.as_str(), pair.1.as_str())) {
                continue;
            }
            let Ok(aimed) = out.aimed(table, &pair.1, to) else {
                if let Aim::Name(name) = to {
                    *out.unsure.entry((pair.1.clone(), name.clone())).or_default() += 1;
                }
                continue;
            };
            let ends = [out.seat(&pair.0, pair.2.unwrap_or(0)), aimed];
            if pair.0 != pair.1 || ends[0] != ends[1] {
                pairs.push(pair.clone());
                out.ends.push(ends);
            }
        }
        out
    }

    fn seat(&self, file: &str, line: i64) -> Option<usize> {
        self.spans.get(file)?.iter().find(|x| x.from <= line && line <= x.to).map(|x| x.seat)
    }

    /// 선이 닿는 정의가 앉은 원(None = 파일의 규칙대로). 이름뿐인데 그 이름의 정의들이 서로 다른 원에 앉았으면 어느 쪽인지 모른다(Err)
    fn aimed(&self, table: &Table, file: &str, to: &Aim) -> Result<Option<usize>, ()> {
        match to {
            Aim::Line(line) => Ok(self.seat(file, *line)),
            Aim::Name(name) => {
                let mut seats = table.defs.get(file).into_iter().flatten().filter(|d| d.name == *name).map(|d| self.seat(file, d.from));
                let first = seats.next().flatten();
                if seats.all(|x| x == first) { Ok(first) } else { Err(()) }
            }
        }
    }

    /// 그 줄을 담은 함수가 앉은 원(나눈 것이 아니면 None — 파일의 규칙대로)
    pub fn at(&self, file: &str, line: i64) -> Option<&str> {
        self.seat(file, line).map(|k| self.seats[k].nid.as_str())
    }

    /// code_pairs 의 k 째 선의 끝(0 = 부른 쪽, 1 = 불린 쪽)이 앉은 원
    pub fn end(&self, k: usize, side: usize) -> Option<&str> {
        self.ends.get(k.checked_sub(self.first)?)?[side].map(|seat| self.seats[seat].nid.as_str())
    }

    /// 그 파일이 함수로 나뉘어 앉는 원들 — (원, 이름표)
    pub(super) fn circles<'a>(&'a self, file: &'a str) -> impl Iterator<Item = (String, String)> + 'a {
        self.seats.iter().filter(move |x| x.file == file && !x.names.is_empty()).map(|x| (x.nid.clone(), x.label.clone()))
    }

    /// 원 → 그 원에 앉은 함수(`command.go: Command.Find`)
    pub fn names(&self) -> impl Iterator<Item = (&str, &BTreeSet<String>)> {
        self.seats.iter().map(|x| (x.nid.as_str(), &x.names))
    }

    pub(super) fn unsure(&self) -> Value {
        self.unsure.iter().map(|((file, name), n)| json!([file, name, n])).collect()
    }

    /// 지도 자료에 싣는 표 — 파일 → [[첫 줄, 끝 줄, 원]] (앞의 것이 이긴다). 줄이 있는 답(refs)이 함수의 원을 적는다
    pub(super) fn json(&self) -> Value {
        self.spans.iter().map(|(f, v)| (f.clone(), v.iter().map(|x| json!([x.from, x.to, self.seats[x.seat].nid])).collect())).collect::<Map<String, Value>>().into()
    }
}

/// 함수가 많은 파일 하나 — names = 부름이 많이 닿는 함수(줄, 이름)를 적힌 차례로
pub struct Crowded {
    pub file: String,
    pub functions: usize,
    pub lines: i64,
    pub names: Vec<(i64, String)>,
}

/// 이보다 함수가 적거나 짧은 파일은 나눌 일이 없다
const MANY_FUNCTIONS: usize = 15;
const MANY_LINES: i64 = 400;
const NAMES_SHOWN: usize = 30;

/// 함수가 많은 파일 — 긴 것부터
pub fn crowded(graphs: &Path, repo: &str) -> Result<Vec<Crowded>, String> {
    let gpath = graphs.join(repo).join("graph-out").join("graph.json");
    let raw = std::fs::read(&gpath).map_err(|e| format!("{}: {e}", gpath.display()))?;
    let graph: PGraph = serde_json::from_slice(&raw).map_err(|e| format!("{}: {e}", gpath.display()))?;
    let files: BTreeSet<&str> = graph.nodes.iter().map(|n| opt_str(&n.source_file)).filter(|f| !f.is_empty()).collect();
    let t = table(&files, &graph);
    let mut used: HashMap<(&str, i64), usize> = HashMap::new();
    for Call { pair: (fa, fb, line), to, .. } in &t.calls {
        if let Aim::Line(to) = to {
            *used.entry((fb, *to)).or_default() += 1;
        }
        // 부르는 쪽은 그 줄을 담은 가장 짧은 함수
        let holder = line.and_then(|n| t.defs.get(fa)?.iter().filter(|d| d.from <= n && n <= d.to).min_by_key(|d| d.to - d.from));
        if let Some(d) = holder {
            *used.entry((fa, d.from)).or_default() += 1;
        }
    }
    let mut out: Vec<Crowded> = Vec::new();
    for (file, defs) in &t.defs {
        let lines = defs.iter().map(|d| d.to).max().unwrap_or(0);
        if defs.len() < MANY_FUNCTIONS || lines < MANY_LINES {
            continue;
        }
        let mut busy: Vec<(usize, &Def)> = defs.iter().map(|d| (used.get(&(file.as_str(), d.from)).copied().unwrap_or(0), d)).filter(|x| x.0 > 0).collect();
        busy.sort_by_key(|(n, d)| (std::cmp::Reverse(*n), d.from));
        busy.truncate(NAMES_SHOWN);
        busy.sort_by_key(|(_, d)| d.from);
        out.push(Crowded { file: file.clone(), functions: defs.len(), lines, names: busy.iter().map(|(_, d)| (d.from, d.full())).collect() });
    }
    out.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.file.cmp(&b.file)));
    Ok(out)
}

/// 이름이 있는 함수 하나 — 첫 줄, 끝 줄, 담은 것(없으면 빈 글), 이름
pub struct Function {
    pub from: usize,
    pub to: usize,
    pub owner: String,
    pub name: String,
}

#[derive(Deserialize)]
struct FNode<'a> {
    #[serde(borrow)]
    label: Option<Field<'a>>,
    #[serde(borrow)]
    source_file: Option<Field<'a>>,
    #[serde(borrow)]
    source_location: Option<Field<'a>>,
    #[serde(rename = "_end")]
    end: Option<i64>,
    #[serde(rename = "_owner", borrow)]
    owner: Option<Field<'a>>,
    #[serde(rename = "_callable")]
    callable: Option<bool>,
    #[serde(rename = "_callable_class")]
    class: Option<bool>,
}

#[derive(Deserialize)]
struct FGraph<'a> {
    #[serde(default, borrow)]
    nodes: Vec<FNode<'a>>,
}

/// 파일마다 이름이 있는 함수 — 클래스는 제 메서드를 모두 품어 무엇을 하는 파일인지 말해 주지 않아 뺀다
pub fn functions(graphs: &Path, repo: &str, files: &BTreeSet<&str>) -> Result<BTreeMap<String, Vec<Function>>, String> {
    let gpath = graphs.join(repo).join("graph-out").join("graph.json");
    let mut out: BTreeMap<String, Vec<Function>> = BTreeMap::new();
    each_node(&gpath, |n| {
        if n.callable != Some(true) || n.class == Some(true) {
            return;
        }
        let (file, from) = (opt_str(&n.source_file), line_no(&n.source_location));
        if let (true, Some(to)) = (from > 0 && files.contains(file), n.end.filter(|to| *to >= from)) {
            let name = opt_str(&n.label).trim_end_matches("()").trim_start_matches('.').to_string();
            out.entry(file.to_string()).or_default().push(Function { from: from as usize, to: to as usize, owner: opt_str(&n.owner).to_string(), name });
        }
    }).map_err(|e| format!("{}: {e}", gpath.display()))?;
    Ok(out)
}

/// 노드를 하나씩 풀어 넘기고, 노드가 끝나면 그 뒤의 선은 읽지 않는다.
/// 그래프를 통째로 들면 서버가 쓰는 가장 큰 메모리가 는다(31MB 그래프에서 +55MB, 10%)
fn each_node(path: &Path, mut see: impl FnMut(&FNode)) -> std::io::Result<()> {
    const HEAD: &[u8] = b"{\"nodes\":[";
    const PIECE: u64 = 1 << 20;
    let (mut file, mut buf) = (std::fs::File::open(path)?, Vec::new());
    file.by_ref().take(PIECE).read_to_end(&mut buf)?;
    if !buf.starts_with(HEAD) {
        // 우리가 쓰는 그래프는 nodes 가 맨 앞이다. 아니면 통째로 푼다
        file.read_to_end(&mut buf)?;
        serde_json::from_slice::<FGraph>(&buf)?.nodes.iter().for_each(see);
        return Ok(());
    }
    let mut at = HEAD.len();
    loop {
        match buf.get(at) {
            Some(b']') => return Ok(()),
            Some(b',') => at += 1,
            _ => {}
        }
        let mut rest = serde_json::Deserializer::from_slice(&buf[at..]).into_iter::<FNode>();
        match rest.next() {
            Some(Ok(n)) => {
                see(&n);
                at += rest.byte_offset();
            }
            Some(Err(e)) if !e.is_eof() => return Err(e.into()),
            // 조각이 노드 가운데서 끝났다 — 다 본 앞을 버리고 이어 읽는다
            _ => {
                buf.drain(..at);
                at = 0;
                if file.by_ref().take(PIECE).read_to_end(&mut buf)? == 0 {
                    return Err(std::io::ErrorKind::UnexpectedEof.into());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// command.go 하나가 찾기 · 검사 · 실행을 다 하고, args.go 의 검사를 부른다
    fn graph() -> Value {
        let def = |file: &str, name: &str, owner: &str, from: i64, to: i64| json!({"id": format!("{file}#{name}#{from}"), "label": format!(".{name}()"), "source_file": file, "file_type": "code", "source_location": format!("L{from}"), "_callable": true, "_end": to, "_owner": owner});
        let call = |from: &str, line: i64, to: &str| json!({"source": from, "target": to, "relation": "calls", "confidence": "EXTRACTED", "source_file": from, "source_location": format!("L{line}")});
        let inner = |line: i64, to: &str, grade: &str| json!({"source": "command.go", "target": to, "relation": "calls", "confidence": grade, "source_location": format!("L{line}")});
        json!({"nodes": [
                {"id": "main.go", "label": "main.go", "source_file": "main.go", "file_type": "code"},
                {"id": "command.go", "label": "command.go", "source_file": "command.go", "file_type": "code"},
                {"id": "args.go", "label": "args.go", "source_file": "args.go", "file_type": "code"},
                def("command.go", "Execute", "Command", 10, 20), def("command.go", "Find", "Command", 30, 40), def("command.go", "run", "Command", 50, 60),
                def("command.go", "Name", "Command", 70, 72), def("args.go", "Check", "", 5, 9)],
            "links": [call("main.go", 3, "command.go#Execute#10"), call("command.go", 52, "args.go#Check#5"), call("args.go", 6, "command.go#Name#70")],
            "local_links": [inner(12, "command.go#Find#30", "INFERRED"), inner(14, "command.go#run#50", "INFERRED"), inner(35, "command.go#Name#70", "INFERRED"), inner(36, "command.go#run#50", "AMBIGUOUS")],
            "built_at_commit": "c"})
    }

    fn conf() -> Value {
        json!({"flow": {
            "stages": [{"id": "call", "label": "Call"}, {"id": "find", "label": "Find"}, {"id": "run", "label": "Run"}, {"id": "check", "label": "Check"}],
            "rules": [{"match": "main.go", "stage": "call", "node": "main", "label": "Main"}, {"match": "command.go", "stage": "check", "node": "rest", "label": "The rest"}, {"match": "args.go", "stage": "check", "node": "args", "label": "Arguments"}],
            "parts": [{"file": "command.go", "defs": ["Execute"], "stage": "call", "node": "main", "label": "ignored"}, {"file": "command.go", "defs": ["Command.Find", "Nope"], "stage": "find", "node": "find", "label": "Look it up"},
                {"file": "command.go", "defs": ["ru*"], "stage": "run", "node": "run", "label": "Run it"}],
            "lanes": [{"id": "a", "label": "A", "start": ["call:main"]}], "derive": {"lanes": {"inherit_from": "call"}}}})
    }

    fn built(tag: &str, conf: &Value) -> (Value, Value, Value) {
        let d = std::env::temp_dir().join(format!("code-lanes-parts-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (out, root) = (d.join("r/graph-out"), d.join("src"));
        std::fs::create_dir_all(&out).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        for f in ["main.go", "command.go", "args.go"] {
            std::fs::write(root.join(f), "x()\n".repeat(80)).unwrap();
        }
        let g = graph();
        std::fs::write(out.join("graph.json"), g.to_string()).unwrap();
        std::fs::write(out.join(".graph_root"), root.to_str().unwrap()).unwrap();
        let plain = |mut m: Value| {
            for k in ["built_at", "_stamp", "_stats"] {
                m.as_object_mut().unwrap().remove(k);
            }
            m
        };
        let fresh = plain(build(&d, "r", conf, json!("k"), &mut Default::default()).unwrap());
        let ahead = plain(build_ahead(&d, "r", conf, &g, None).unwrap());
        let text = plain(build_ahead_text(&d, "r", conf, &crate::textgraph::TextGraph::from_value(&g).unwrap(), None).unwrap());
        let _ = std::fs::remove_dir_all(&d);
        (fresh, ahead, text)
    }

    /// 한 파일의 함수들이 저마다의 원에 앉고, 그 사이 부름이 선이 된다. 후보가 여럿인 부름은 긋지 않는다
    #[test]
    fn functions_of_one_file_sit_in_their_own_circles() {
        let (map, ahead, text) = built("split", &conf());
        let line = |e: &Value| format!("{} -> {} {}:{}", s(&e["source"]), s(&e["target"]), s(&e["evidence"][0]["file"]), e["evidence"][0]["line"]);
        let lines: Vec<String> = arr(&map["flow"]["edges"]).iter().map(line).collect();
        assert_eq!(lines, ["flow:call:main -> flow:find:find command.go:12", "flow:call:main -> flow:run:run command.go:14", "flow:find:find -> flow:check:rest command.go:35", "flow:run:run -> flow:check:args command.go:52"]);
        let node = |id: &str| arr(&map["flow"]["nodes"]).iter().find(|n| n["id"] == id).cloned().unwrap();
        // 이미 있는 원에는 함수가 끼어 앉고 이름은 규칙의 것이 남는다
        assert_eq!((node("flow:call:main")["label"].clone(), node("flow:call:main")["prefixes"].clone()), (json!("Main"), json!(["command.go: Command.Execute", "main.go"])));
        assert_eq!((node("flow:find:find")["label"].clone(), node("flow:find:find")["prefixes"].clone()), (json!("Look it up"), json!(["command.go: Command.Find"])));
        assert_eq!(map["_parts_missing"], json!([["command.go", "Nope"]]));
        assert_eq!(map["_parts"]["command.go"][0], json!([10, 20, "flow:call:main"]));
        assert!(map == ahead && map == text, "세 길의 지도가 다르다");
    }

    /// 원 하나에 여러 번 앉히며 이름을 한 번만 적어도 이름이 빈 원은 없다. 어디에도 안 적었으면 검사가 알 수 있게 비워 둔다
    #[test]
    fn a_circle_named_once_keeps_its_name() {
        let mut c = conf();
        c["flow"]["parts"] = json!([{"file": "args.go", "defs": ["Check"], "stage": "run", "node": "run"}, {"file": "command.go", "defs": ["run"], "stage": "run", "node": "run", "label": "Run it"}, {"file": "command.go", "defs": ["Find"], "stage": "find", "node": "find"}]);
        let (map, ..) = built("named", &c);
        let label = |id: &str| arr(&map["flow"]["nodes"]).iter().find(|n| n["id"] == id).map(|n| s(&n["label"]).to_string());
        assert_eq!((label("flow:run:run").as_deref(), label("flow:find:find").as_deref()), (Some("Run it"), Some("")));
    }

    /// 정의가 여럿이라 줄이 없는 이름(트레잇 메서드)으로 가는 부름 — 그 정의들이 모두 한 원에 앉았으면 그 원으로, 갈렸으면 파일의 규칙대로
    #[test]
    fn a_call_to_a_name_with_many_bodies_follows_them_when_they_sit_together() {
        let mut g = graph();
        g["nodes"].as_array_mut().unwrap().push(json!({"id": "command.go#Check", "label": "Check()", "source_file": "command.go", "file_type": "code"}));
        for (from, owner) in [(62, "A"), (65, "B")] {
            g["nodes"].as_array_mut().unwrap().push(json!({"id": format!("command.go#Check#{from}"), "label": ".Check()", "source_file": "command.go", "file_type": "code", "source_location": format!("L{from}"), "_callable": true, "_end": from + 1, "_owner": owner}));
        }
        g["local_links"] = json!([]);
        g["links"] = json!([{"source": "main.go", "target": "command.go#Check", "relation": "calls", "confidence": "EXTRACTED", "source_file": "main.go", "source_location": "L4"}]);
        let to = |defs: Value| {
            let flow = json!({"parts": [{"file": "command.go", "defs": defs, "stage": "run", "node": "run", "label": "Run it"}]});
            let table = of_value(&json!({"flow": flow}), &g).unwrap().unwrap();
            let split = Split::new(&flow, &table, &mut Vec::new());
            (split.ends.len(), split.end(0, 1).map(str::to_string), split.unsure())
        };
        let run = || Some("flow:run:run".to_string());
        assert_eq!((to(json!(["A.Check", "B.Check"])), to(json!(["Check"]))), ((1, run(), json!([])), (1, run(), json!([]))));
        // 아무 데도 안 앉은 이름은 파일의 규칙대로, 갈렸으면 긋지 않고 센다
        assert_eq!((to(json!(["Find"])), to(json!(["A.Check"]))), ((1, None, json!([])), (0, None, json!([["command.go", "Check", 1]]))));
    }

    /// 파일 머리의 가져오기 줄은 그 파일을 부르는 줄이 있으면 선을 따로 만들지 않는다 — 부름은 함수의 원으로 가는데 가져오기만 나머지 원으로 갔다
    #[test]
    fn an_import_line_adds_no_line_when_a_call_tells_where_it_goes() {
        let mut g = graph();
        let import = |from: &str, to: &str| json!({"source": from, "target": to, "relation": "imports_from", "confidence": "EXTRACTED", "source_file": from, "source_location": "L1"});
        g["links"].as_array_mut().unwrap().extend([import("main.go", "command.go"), import("command.go", "main.go")]);
        let table = of_value(&conf(), &g).unwrap().unwrap();
        let mut pairs = Vec::new();
        let split = Split::new(&conf()["flow"], &table, &mut pairs);
        let from_main: Vec<_> = pairs.iter().enumerate().filter(|(_, p)| p.0 == "main.go").map(|(k, p)| (p.2, split.end(k, 1))).collect();
        assert_eq!(from_main, [(Some(3), Some("flow:call:main"))]);
        assert!(pairs.contains(&("command.go".into(), "main.go".into(), Some(1))), "부르는 줄이 없으면 가져오기가 말한다");
    }

    /// 함수 하나는 한 원에만 앉는다 — 클래스까지 적은 이름이 이름만 적은 것을 이기고(적은 차례와 무관), 진 원은 그 함수를 제 것으로 적지 않는다
    #[test]
    fn every_function_sits_in_one_circle_the_most_exact_name_wins() {
        let part = |defs: Value, node: &str| json!({"file": "command.go", "defs": defs, "stage": "run", "node": node, "label": node});
        let flow = json!({"parts": [part(json!(["Command"]), "all"), part(json!(["Find"]), "bare"), part(json!(["Command.Find"]), "full"), part(json!(["r*", "r*", "run"]), "glob")]});
        let table = of_value(&json!({ "flow": flow }), &graph()).unwrap().unwrap();
        let split = Split::new(&flow, &table, &mut Vec::new());
        let names: Vec<(&str, Vec<&str>)> = split.names().map(|(id, n)| (id, n.iter().map(String::as_str).collect())).collect();
        assert_eq!(names, [("flow:run:all", vec!["command.go: Command.Execute", "command.go: Command.Name"]), ("flow:run:bare", vec![]), ("flow:run:full", vec!["command.go: Command.Find"]), ("flow:run:glob", vec!["command.go: Command.run"])]);
        assert_eq!(split.json()["command.go"].as_array().map(Vec::len), Some(4), "줄 표에도 함수마다 한 줄이다");
        assert_eq!(split.idle, [("command.go".to_string(), "flow:run:bare".to_string())]);
    }

    /// 함수를 담은 변수 · 열쇠도 원에 앉힐 수 있다. 값의 이름은 함수가 아니라 없다고 한다
    #[test]
    fn a_function_kept_in_a_variable_can_sit_in_a_circle() {
        let mut g = graph();
        let named = |name: &str, from: i64, to: i64, mark: &str| json!({"id": format!("command.go#{name}#{from}"), "label": if mark == "held" { format!(".{name}()") } else { name.to_string() }, "source_file": "command.go", "file_type": "code", "source_location": format!("L{from}"), "_end": to, "_listed": mark});
        g["nodes"].as_array_mut().unwrap().extend([named("getHandler", 74, 78, "held"), named("limit", 79, 79, "value"), named("Find", 80, 84, "held")]);
        let flow = json!({"parts": [{"file": "command.go", "defs": ["getHandler", "limit"], "stage": "run", "node": "h", "label": "h"}]});
        let table = of_value(&json!({ "flow": flow }), &g).unwrap().unwrap();
        let split = Split::new(&flow, &table, &mut Vec::new());
        assert_eq!(split.names().map(|(_, n)| n.iter().map(String::as_str).collect::<Vec<_>>()).collect::<Vec<_>>(), [vec!["command.go: getHandler"]]);
        assert_eq!(split.missing, [("command.go".to_string(), "limit".to_string())]);
        // 이름을 콕 집으면 진짜 함수가 먼저다 — 틀(`*`)로 적은 것에는 함께 든다
        let seated = |want: &str| {
            let flow = json!({"parts": [{"file": "command.go", "defs": [want], "stage": "run", "node": "h", "label": "h"}]});
            let split = Split::new(&flow, &of_value(&json!({ "flow": flow }), &g).unwrap().unwrap(), &mut Vec::new());
            split.names().flat_map(|(_, n)| n.iter().cloned().collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        assert_eq!(seated("Find"), ["command.go: Command.Find"]);
        assert_eq!(seated("F*d"), ["command.go: Command.Find", "command.go: Find"]);
    }

    /// 물은 파일의 함수만 — 제 메서드를 모두 품는 클래스와, 부를 수 없는 것(상수 · 타입)은 함수가 아니다
    #[test]
    fn only_functions_of_the_asked_files_are_listed() {
        let d = std::env::temp_dir().join(format!("code-lanes-functions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("r/graph-out")).unwrap();
        let mut g = graph();
        g["nodes"].as_array_mut().unwrap().extend([
            json!({"id": "c", "label": "Command()", "source_file": "command.go", "source_location": "L1", "_callable": true, "_callable_class": true, "_end": 75}),
            json!({"id": "t", "label": "Limit", "source_file": "command.go", "source_location": "L2", "_end": 2})]);
        // 통째로 푸는 길과, 우리 그래프처럼 nodes 가 맨 앞이라 조각조각 읽는 길 — 답이 같고, 노드 뒤는 읽지 않는다
        let filler: Vec<String> = (0..20_000).map(|i| json!({"id": format!("f{i}"), "label": format!("채움 \"{i}\" }}],"), "source_file": "other.go", "source_location": "L1", "_callable": true, "_end": 9}).to_string()).collect();
        let nodes: Vec<String> = filler.into_iter().chain(arr(&g["nodes"]).iter().map(Value::to_string)).collect();
        let first = format!("{{\"nodes\":[{}", nodes.join(","));
        assert!(first.len() > 2 << 20, "조각 여럿에 걸쳐야 한다: {}", first.len());
        let read = |text: &str| {
            std::fs::write(d.join("r/graph-out/graph.json"), text).unwrap();
            functions(&d, "r", &BTreeSet::from(["command.go", "gone.go"]))
        };
        for text in [g.to_string(), format!("{first}],\"links\":[끊긴 자료")] {
            let got = read(&text).unwrap();
            let shown: Vec<String> = got["command.go"].iter().map(|f| format!("{}.{} {}-{}", f.owner, f.name, f.from, f.to)).collect();
            assert_eq!((got.len(), shown), (1, ["Command.Execute 10-20", "Command.Find 30-40", "Command.run 50-60", "Command.Name 70-72"].map(String::from).to_vec()));
        }
        assert!(read(&first).is_err() && read(&first[..first.len() - 5]).is_err(), "노드 가운데서 끊긴 그래프는 반쪽만 답하지 않는다");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 안 적으면 지도 자료에 아무 자취도 없다. 없는 파일을 적어도 다른 선은 그대로다
    #[test]
    fn without_parts_nothing_changes() {
        let mut plain = conf();
        plain["flow"].as_object_mut().unwrap().remove("parts");
        let (map, ahead, text) = built("plain", &plain);
        assert!(map.get("_parts").is_none() && map.get("_parts_missing").is_none() && map == ahead && map == text);
        let mut lost = conf();
        lost["flow"]["parts"] = json!([{"file": "gone.go", "defs": ["x"], "stage": "find", "node": "find", "label": "Gone"}]);
        let (other, ..) = built("gone", &lost);
        assert_eq!((&other["flow"]["edges"], &other["_parts_missing"]), (&map["flow"]["edges"], &json!([["gone.go", "x"]])));
        assert!(arr(&other["flow"]["nodes"]).iter().all(|n| n["id"] != "flow:find:find"), "앉은 함수가 없는 원은 생기지 않는다");
    }

    /// 더 콕 집은 이름이 이긴다 — 클래스 이름은 그 메서드를 모두 데려오되, 따로 적은 메서드는 제 원에 남는다
    #[test]
    fn a_method_named_itself_beats_its_class() {
        let mut c = conf();
        c["flow"]["parts"] = json!([{"file": "command.go", "defs": ["Command"], "stage": "run", "node": "run", "label": "All"}, {"file": "command.go", "defs": ["Find"], "stage": "find", "node": "find", "label": "Look it up"}]);
        let (map, ..) = built("class", &c);
        let at = |line: i64| arr(&map["_parts"]["command.go"]).iter().find(|x| x[0].as_i64() <= Some(line) && Some(line) <= x[1].as_i64()).map(|x| s(&x[2]).to_string());
        assert_eq!((at(35).as_deref(), at(12).as_deref(), at(71).as_deref(), at(25)), (Some("flow:find:find"), Some("flow:run:run"), Some("flow:run:run"), None));
    }
}
