//! HTTP/1.0 요청 읽기 · 답 쓰기(표준 라이브러리만).

use serde_json::Value;
use std::io::{Read, Write};

pub struct Request {
    pub method: String,
    pub path: String,
    query: Vec<(String, String)>,
}

pub struct Response {
    pub status: u16,
    pub ctype: &'static str,
    pub extra: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

pub const JSON: &str = "application/json; charset=utf-8";

impl Response {
    pub fn json(status: u16, value: &Value) -> Response {
        Response { status, ctype: JSON, extra: Vec::new(), body: value.to_string().into_bytes() }
    }

    pub fn error(status: u16, code: &str) -> Response {
        Response::json(status, &serde_json::json!({ "error": code }))
    }
}

/// %XX 풀기(잘못된 UTF-8 은 대체 글자 — urllib unquote 와 같음). `plus` 면 '+' 를 띄어쓰기로.
pub fn unquote(text: &str, plus: bool) -> String {
    let raw = text.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match raw[i] {
            b'%' if i + 2 < raw.len() => match (hex(raw[i + 1]), hex(raw[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push((h * 16 + l) as u8);
                    i += 2;
                }
                _ => out.push(b'%'),
            },
            b'+' if plus => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// parse_qs — '&' 로 나누고, '=' 가 없거나 값이 빈 쌍은 버린다.
fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(_, value)| !value.is_empty())
        .map(|(name, value)| (unquote(name, true), unquote(value, true)))
        .collect()
}

impl Request {
    pub fn parse(head: &str) -> Option<Request> {
        let mut parts = head.lines().next()?.split(' ');
        let (method, target) = (parts.next()?, parts.next()?);
        let target = target.split('#').next().unwrap_or(target);
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        Some(Request { method: method.to_string(), path: path.to_string(), query: parse_query(query) })
    }

    /// 서버 안에서 만든 요청(찾기 명령이 API 를 부를 때).
    pub fn inner(path: &str, query: &[(&str, String)]) -> Request {
        Request { method: "GET".into(), path: path.into(), query: query.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.to_string(), v.clone())).collect() }
    }

    /// 첫 값(없으면 빈 글).
    pub fn arg(&self, name: &str) -> &str {
        self.query.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str())
    }

    pub fn args(&self, name: &str) -> Vec<&str> {
        self.query.iter().filter(|(k, _)| k == name).map(|(_, v)| v.as_str()).collect()
    }
}

/// 요청 머리에서 그 이름의 칸 값들(이름은 대소문자를 가리지 않음, 첫 줄과 빈 줄 뒤는 안 본다).
pub fn headers<'a>(head: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    head.lines().skip(1).take_while(|l| !l.is_empty()).filter_map(move |l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()))
}

/// 첫 칸 값
pub fn header<'a>(head: &'a str, name: &'a str) -> Option<&'a str> {
    headers(head, name).next()
}

/// 요청 머리(빈 줄까지)를 읽는다. 64KiB 를 넘거나 끊기면 None.
pub fn read_head(sock: &mut impl Read) -> Option<String> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    while !raw.windows(4).any(|w| w == b"\r\n\r\n") && !raw.windows(2).any(|w| w == b"\n\n") {
        let n = match sock.read(&mut buf) {
            // 시한이 걸린 소켓의 읽기는 신호(멈췄다 이어 감)에도 끊긴다 — 끊긴 연결이 아니다
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            got => got.ok()?,
        };
        if n == 0 || raw.len() > 65536 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
    }
    Some(String::from_utf8_lossy(&raw).into_owned())
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

fn head(r: &Response) -> String {
    let mut head = format!("HTTP/1.0 {} {}\r\nServer: code-lanes\r\nContent-Type: {}\r\n", r.status, reason(r.status), r.ctype);
    for (name, value) in &r.extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    // 글꼴(2MB)만 브라우저가 일주일 둔다 — 프로젝트를 누를 때마다 다시 받지 않게. 화면 · 자료는 고치면 바로 보여야 하므로 두지 않는다
    let cache = if r.status == 200 && r.ctype == "font/woff2" { "max-age=604800" } else { "no-store" };
    head.push_str(&format!("Content-Length: {}\r\nCache-Control: {cache}\r\nX-Content-Type-Options: nosniff\r\n\r\n", r.body.len()));
    head
}

pub fn write(sock: &mut impl Write, r: &Response) -> std::io::Result<()> {
    sock.write_all(head(r).as_bytes())?;
    sock.write_all(&r.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 신호로 끊긴 읽기는 다시 읽는다 — 요청을 버리지 않는다
    #[test]
    fn an_interrupted_read_is_read_again() {
        struct Broken(Vec<std::io::Result<&'static [u8]>>);
        impl std::io::Read for Broken {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let part = self.0.remove(0)?;
                buf[..part.len()].copy_from_slice(part);
                Ok(part.len())
            }
        }
        let cut = || Err(std::io::ErrorKind::Interrupted.into());
        let mut sock = Broken(vec![cut(), Ok(b"GET / HTTP/1.0\r\n"), cut(), Ok(b"\r\n")]);
        assert_eq!(read_head(&mut sock).as_deref(), Some("GET / HTTP/1.0\r\n\r\n"));
    }

    #[test]
    fn query_follows_parse_qs() {
        let r = Request::parse("GET /api/cli?a=find&a=x+y&b=&c&d=%ED%95%9C%2F&e=%zz HTTP/1.0\r\n").expect("요청");
        assert_eq!((r.method.as_str(), r.path.as_str()), ("GET", "/api/cli"));
        assert_eq!(r.args("a"), ["find", "x y"]);
        assert_eq!((r.arg("b"), r.arg("c"), r.arg("d"), r.arg("e"), r.arg("none")), ("", "", "한/", "%zz", ""));
        assert_eq!(unquote("a+b%2", false), "a+b%2");
        assert!(Request::parse("").is_none());
    }

    #[test]
    fn headers_are_found_by_name_and_reasons_are_named() {
        let head = "GET / HTTP/1.0\r\nHost: localhost:1\r\nLast-Event-ID:  7 \r\nhost: evil\r\n\r\nCookie: body";
        assert_eq!((header(head, "last-event-id"), header(head, "cookie"), header(head, "GET / HTTP/1.0")), (Some("7"), None, None));
        assert_eq!(headers(head, "Host").collect::<Vec<_>>(), ["localhost:1", "evil"]);
        for (status, want) in [(302, "Found"), (401, "Unauthorized"), (403, "Forbidden"), (409, "Conflict"), (503, "Service Unavailable")] {
            assert_eq!(reason(status), want);
        }
    }

    #[test]
    fn only_the_font_is_kept_by_the_browser() {
        let of = |ctype, status| head(&Response { status, ctype, extra: Vec::new(), body: vec![0] });
        for (h, want) in [(of("font/woff2", 200), "max-age=604800"), (of("text/css; charset=utf-8", 200), "no-store"), (of(JSON, 404), "no-store")] {
            assert_eq!(h.matches("Cache-Control:").count(), 1, "{h}");
            assert!(h.contains(&format!("Cache-Control: {want}\r\n")), "{h}");
        }
    }
}
