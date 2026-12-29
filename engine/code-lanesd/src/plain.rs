//! 밖에서 온 글(저장소 파일 이름 · 경로)을 터미널이나 AI 에게 내기 전에 거르는 글자 규칙 — code-lanesd 와 code-lanes 가 같은 파일을 쓴다(i18n.rs 처럼).
//! 파일 이름에는 ESC · OSC 같은 제어 글자와 글자 방향을 뒤집는 글자(U+202E 따위)가 들 수 있다. 그대로 찍으면 터미널 제목이 바뀌고,
//! 줄이 위조되고, 글이 다른 순서로 읽힌다.

/// 읽는 이를 속이는 글자 — 글자 방향을 바꾸는 것(끼워 넣기 · 덮기 · 격리 U+202A..U+202E · U+2066..U+2069, 방향 표지 U+200E · U+200F · U+061C)과
/// 보이지 않는 꼬리표(U+E0000..U+E007F — 사람 눈에는 없고 글을 읽는 AI 에게만 보이는 말을 이름에 숨길 수 있다)
pub fn is_trick(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{e0000}'..='\u{e007f}')
}

/// 줄 꼴을 깨는 글자 — 제어 글자와 줄 가르개(U+2028 · U+2029, 제어 글자로 치지 않지만 줄을 바꾸는 것으로 읽는 곳이 있다)
pub fn is_break(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// 사람의 터미널에 내기 앞 — 줄바꿈 · 탭은 그대로, 줄 꼴을 깨거나 읽는 이를 속이는 다른 글자는 `\u{1b}` 꼴 보이는 글자로 바꾼다
#[allow(dead_code)]
pub fn for_terminal(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '\n' || c == '\t' || !(is_break(c) || is_trick(c)) {
            out.push(c);
        } else {
            // String 에 쓰기는 실패하지 않는다.
            let _ = write!(out, "\\u{{{:x}}}", u32::from(c));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_text_loses_escapes_and_direction_marks() {
        assert_eq!(for_terminal("a\tb\nc"), "a\tb\nc");
        assert_eq!(for_terminal("\u{1b}[31mred"), "\\u{1b}[31mred");
        assert_eq!(for_terminal("\u{1b}]8;;x\u{7}link"), "\\u{1b}]8;;x\\u{7}link");
        assert_eq!(for_terminal("a\rb\u{85}c\u{9b}d"), "a\\u{d}b\\u{85}c\\u{9b}d");
        assert_eq!(for_terminal("gpj.\u{202e}exe"), "gpj.\\u{202e}exe");
        for c in ['\u{202a}', '\u{202b}', '\u{202c}', '\u{202d}', '\u{202e}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}', '\u{200e}', '\u{200f}', '\u{061c}', '\u{2028}', '\u{2029}', '\u{e0041}', '\u{e007f}'] {
            assert!(!for_terminal(&format!("x{c}y")).contains(c), "{:x}", u32::from(c));
        }
        // 보통 글은 그대로 — 한글 · 아랍어 · 이모지 · 페르시아어에 쓰이는 너비 0 글자(U+200C)
        assert_eq!(for_terminal("파일 이름 \u{627}\u{644} 🙂 \u{200c}"), "파일 이름 \u{627}\u{644} 🙂 \u{200c}");
    }
}
