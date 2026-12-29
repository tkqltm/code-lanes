//! axios 객체를 감싸 내보낸 요청 함수 — `request = (config) => http.request({ ...config, headers })` 꼴.
//! 받은 설정이 주소 · 방식 그대로 객체에 넘어갈 때만, 그 함수에 주는 설정 객체를 그 객체의 부름으로 읽는다.

use super::*;

re!(js_function_head, r"(?m)^[ \t]*(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s+([A-Za-z_$][\w$]*)\s*(?:<[^()]*>)?\s*\(");
re!(js_arrow_head, r"(?m)^[ \t]*(?:export\s+)?const\s+([A-Za-z_$][\w$]*)\s*(?::[^=\n]*)?=\s*(?:async\s*)?(?:<[^()=]*>\s*)?\(");
re!(js_name_head, r"^[A-Za-z_$][\w$]*");

/// `instance` 에 받은 설정을 그대로(또는 펼쳐) 넘기는 함수 이름들
pub(super) fn wrappers(code: &Code, instance: &str) -> Vec<String> {
    let pattern = format!(r"(?:^|[^\w$.]){}\s*(?:\.\s*request\s*)?(?:<[^()=;]*>)?\s*\(", regex::escape(instance));
    let Ok(pass) = Regex::new(&pattern) else { return Vec::new() };
    let functions = js_function_head().captures_iter(&code.mask).map(|c| (c, false));
    let arrows = js_arrow_head().captures_iter(&code.mask).map(|c| (c, true));
    let mut out = Vec::new();
    for (c, arrow) in functions.chain(arrows) {
        let (Some(whole), Some(name)) = (c.get(0), c.get(1)) else { continue };
        let Some((params, after)) = code.args(whole.end() - 1) else { continue };
        let Some(param) = params.first().and_then(|p| js_name_head().find(code.slice(*p))).map(|m| m.as_str()) else { continue };
        let Some(body) = body_after(code, after, arrow) else { continue };
        if forwards(code, body, &pass, param) {
            out.push(name.as_str().to_string());
        }
    }
    out
}

/// 매개변수 괄호 뒤의 몸통 자리 — 화살표면 `=>` 뒤의 덩이나 식, 아니면 반환 꼴 뒤의 `{}`
fn body_after(code: &Code, after: usize, arrow: bool) -> Option<(usize, usize)> {
    let mask = code.mask.as_str();
    if arrow {
        let at = code.skip_space(after + mask.get(after..)?.find("=>")? + 2);
        if mask[at..].starts_with('{') {
            return code.args(at).map(|(_, end)| (at, end));
        }
        return Some((at, consts::statement_end(code, at)));
    }
    let mut angle = 0i32;
    for (at, byte) in mask.bytes().enumerate().skip(after) {
        match byte {
            b'<' => angle += 1,
            b'>' => angle -= 1,
            b';' if angle == 0 => return None,
            b'{' if angle == 0 => return code.args(at).map(|(_, end)| (at, end)),
            _ => {}
        }
    }
    None
}

fn forwards(code: &Code, body: (usize, usize), pass: &Regex, param: &str) -> bool {
    let inside = code.masked(body);
    // 몸통에서 주소 · 방식을 바꿔 쓰면 부르는 쪽의 것이 아니다
    let changed = format!(r"(?:^|[^\w$.]){}\s*\.\s*(?:url|baseURL|method)\s*\+?=[^=]", regex::escape(param));
    let Ok(changed) = Regex::new(&changed) else { return false };
    if changed.is_match(inside) {
        return false;
    }
    pass.find_iter(inside).any(|m| {
        let Some((args, _)) = code.args(body.0 + m.end() - 1) else { return false };
        let Some(&first) = args.first() else { return false };
        if code.masked(first) == param {
            return true;
        }
        if !code.masked(first).starts_with('{') {
            return false;
        }
        let Some((fields, _)) = code.args(first.0) else { return false };
        let mut spread = false;
        for field in fields {
            let written = code.masked(field);
            if let Some(rest) = written.strip_prefix("...") {
                if rest.trim() != param {
                    return false;
                }
                spread = true;
            } else if ["url", "baseURL", "method"].contains(&js_name_head().find(written).map_or("", |m| m.as_str())) {
                return false;
            }
        }
        spread
    })
}
