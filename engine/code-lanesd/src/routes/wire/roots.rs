//! 서버가 스스로 적은 앞 길 — 그 밑으로 오는 요청은 그 서버가 받는다.
//! - 서블릿 context-root: `WEB-INF/jboss-web.xml` · `META-INF/application.xml`
//! - 맨 http 서버의 길 갈림: `path === '/a/b'` · `path.startsWith('/a/')`

use super::*;

pub(super) struct Root {
    pub(super) path: Vec<String>,
    pub(super) file: String,
    pub(super) line: i32,
    /// "" = 어느 방식이든
    pub(super) method: String,
    /// 참 = 그 밑의 길 모두
    pub(super) under: bool,
    /// 이 폴더 안에서 부르는 것은 자기 자신이라 잇지 않는다
    pub(super) home: String,
}

re!(context_root, r"<context-root>\s*(/[^<\s]+)\s*</context-root>");
re!(web_class, r"<(servlet|listener|filter)-class>\s*([\w.]+)\s*</");
re!(path_is, r#"\b(?:path|pathname|url|req\.url)\s*===?\s*["'`]"#);
re!(path_under, r#"\b(?:path|pathname|url|req\.url)\s*\.\s*startsWith\s*\(\s*["'`]"#);
re!(method_is, r#"^\s*&&\s*(?:req|request)\.method\s*===?\s*["'`]([A-Za-z]+)["'`]"#);

/// files = 저장소의 모든 파일(읽지 않는 것 포함)
pub(super) fn context_roots(root: &Path, files: &[String]) -> Vec<Root> {
    let mut out = Vec::new();
    for xml in files {
        let Some(at) = ["WEB-INF/jboss-web.xml", "META-INF/application.xml"].iter().find_map(|n| xml.strip_suffix(n)) else { continue };
        let Some(text) = text_inside(root, xml, SEARCH_BYTES) else { continue };
        // 모듈 폴더 = `src/main/…` 앞
        let home = at.find("src/main/").map_or(at, |i| &at[..i]).to_string();
        for c in context_root().captures_iter(&text) {
            let (Some(whole), path) = (c.get(0), segments(&c[1])) else { continue };
            // 주석 안의 것은 아니다
            let before = &text[..whole.start()];
            if path.is_empty() || before.rfind("<!--").is_some_and(|open| before[open..].find("-->").is_none()) {
                continue;
            }
            let (file, line) = served_class(root, files, at, &home).unwrap_or_else(|| (xml.clone(), before.matches('\n').count() as i32 + 1));
            out.push(Root { path, file, line, method: String::new(), under: true, home: home.clone() });
        }
    }
    out
}

/// 그 web.xml 이 이름 적은 servlet · listener · filter 클래스 가운데 이 모듈 둘레에 있는 첫 것
fn served_class(root: &Path, files: &[String], web_inf: &str, home: &str) -> Option<(String, i32)> {
    let text = text_inside(root, &format!("{web_inf}WEB-INF/web.xml"), SEARCH_BYTES)?;
    let around = home.trim_end_matches('/').rsplit_once('/').map_or("", |x| x.0);
    let classes: Vec<(String, String)> = web_class().captures_iter(&text).map(|c| (c[1].to_string(), c[2].to_string())).collect();
    ["servlet", "listener", "filter"].iter().flat_map(|kind| classes.iter().filter(move |c| c.0 == *kind)).find_map(|(_, class)| {
        let tail = format!("{}.java", class.replace('.', "/"));
        let file = files.iter().find(|f| (around.is_empty() || f.starts_with(&format!("{around}/"))) && (**f == tail || f.ends_with(&format!("/{tail}"))))?;
        let name = class.rsplit('.').next().unwrap_or(class);
        let code = text_inside(root, file, SEARCH_BYTES)?;
        let line = code.lines().position(|l| l.contains("class ") && l.contains(name)).map_or(1, |i| i as i32 + 1);
        Some((file.clone(), line))
    })
}

/// 맨 http 서버(express 따위 없이 `req.url` 을 직접 가르는 파일)의 길 갈림
pub(super) fn raw_routes(code: &Code, file: &str, out: &mut Vec<Root>) {
    if !code.text.contains("req.url") || js_gate().find_iter(code.text).any(|m| code.live(m.start())) {
        return;
    }
    let found = |re: &Regex, under: bool| -> Vec<(usize, usize, bool)> { re.find_iter(&code.mask).map(|m| (m.start(), m.end() - 1, under)).collect() };
    for (start, quote, under) in found(path_is(), false).into_iter().chain(found(path_under(), true)) {
        // `!path.startsWith(…)` · `x.url === …` 는 갈림이 아니다
        if code.mask[..start].trim_end().ends_with(['!', '.']) {
            continue;
        }
        let Some(&(from, to, end)) = code.strings.get(&quote) else { continue };
        let text = &code.text[from..to];
        if !text.starts_with('/') || text.contains("${") {
            continue;
        }
        let path = segments(text);
        if path.is_empty() {
            continue;
        }
        let method = if under { None } else { method_is().captures(&code.text[end..]).map(|c| c[1].to_ascii_uppercase()) };
        out.push(Root { path, file: file.to_string(), line: code.line(start), method: method.unwrap_or_default(), under, home: String::new() });
    }
}
