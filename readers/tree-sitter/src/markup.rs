//! 화면 글(Vue · Svelte · Astro)에 적은 식 — `{{ f(x) }}` · `:a="f(x)"` · `{f(x)}` 의 부름도 그 부품의 것이다. 식마다 따로 읽으면 몫이 수백 개라,
//! 식이 아닌 자리를 빈칸으로 지운 같은 길이의 글 하나로 만들어 한 번에 읽는다(줄 · 자리가 그대로다).
//!
//! 식은 `[ … ]` 로 싼다 — 물체 글(`{ a: f(x) }`) · 펼치기(`...f(x)`) · v-for 의 `x in f()` 가 모두 그 안에서 식이고, 사이에 `;` 를 넣을 자리가 없어 둘이
//! 붙어도(`{a}{b}`) 부름이 되지 않는다(괄호로 싸면 `(a)(b)` 가 a 를 부르는 글이 된다).

use std::collections::HashSet;
use tree_sitter::Node;

/// 질의의 `@page.*`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bit {
    /// 식 글 하나(앞뒤 한 글자는 따옴표나 괄호다)
    Expr,
    /// 문장들(`@click="a(); b()"`)
    Stmt,
    /// 안에 요소를 품는 식(Astro `{list.map((x) => <Card />)}`) — 괄호까지
    Wrap,
    /// Wrap 안의 글 조각
    Text,
    /// Wrap 안의 요소 — 그 자리에는 값 하나가 있다
    Hole,
    /// 화면 글이 이름을 묶는 자리(v-for · v-slot · `{#each … as x}` · `{#snippet row(x)}`) — 식이 아니라 names 가 읽는다
    Bound,
}

/// 식만 남긴 글. 식이 없으면 빈 글
pub fn script_of(src: &str, bits: &[(Bit, usize, usize)]) -> String {
    let from = src.as_bytes();
    let mut out: Vec<u8> = from.iter().map(|b| if *b == b'\n' { b'\n' } else { b' ' }).collect();
    // 바깥 것부터 — 안쪽 것이 바깥이 지운 자리에 쓴다
    let mut bits = bits.to_vec();
    bits.sort_by_key(|(_, s, e)| (*s, std::cmp::Reverse(*e)));
    bits.dedup();
    let mut wrapped = 0; // 이 자리까지는 Wrap 안이다 — 그 안에는 `;` 를 넣지 않는다
    for (bit, s, e) in bits {
        if s >= e || e > from.len() {
            continue;
        }
        let mut put = |at: Option<usize>, c: u8| {
            if let Some(b) = at.and_then(|i| out.get_mut(i)).filter(|b| **b != b'\n') {
                *b = c;
            }
        };
        match bit {
            Bit::Expr | Bit::Stmt => {
                let (open, close) = if bit == Bit::Expr { (b'[', b']') } else { (b';', b';') };
                put(s.checked_sub(1), open);
                put(Some(e), close);
                out[s..e].copy_from_slice(&from[s..e]);
            }
            Bit::Wrap => {
                put(Some(s), b'[');
                put(Some(e - 1), b']');
            }
            Bit::Text => out[s..e].copy_from_slice(&from[s..e]),
            Bit::Hole => put(Some(s), b'0'),
            Bit::Bound => continue,
        }
        if matches!(bit, Bit::Expr | Bit::Wrap) && s >= wrapped {
            let lead = if bit == Bit::Expr { s.checked_sub(2) } else { s.checked_sub(1) };
            if let Some(b) = lead.and_then(|i| out.get_mut(i)).filter(|b| **b == b' ') {
                *b = b';';
            }
        }
        if bit == Bit::Wrap {
            wrapped = wrapped.max(e);
        }
    }
    // 여러 바이트 글자를 반만 덮은 일은 없다 — 식은 글자 경계에서 시작하고 끝나며 나머지는 빈칸이다
    String::from_utf8(out).unwrap_or_default()
}

/// Bound 자리의 글이 묶는 이름들 — `(item, i) in list` · `{ row, id: key }` · `item, i (item.id)` · `x = f(y)` · `p then value`. 어느 이름인지 모르면
/// 넉넉히 준다(구조 풀기의 칸 이름까지) — 이 이름들은 가져온 이름으로 치지 않을 뿐이다
pub fn names(text: &str) -> HashSet<String> {
    let text = [" then ", " catch "].iter().find_map(|w| text.split_once(w)).map_or(text, |(_, t)| t).trim();
    let mut depth = 0;
    let mut end = text.len();
    for (i, c) in text.char_indices() {
        let word = |w: &str| text[i..].starts_with(w);
        // 묶는 꼴이 끝나는 곳 — v-for 의 in · of, 값을 넣는 `=`, `{#each}` 의 열쇠
        if depth == 0 && (word(" in ") || word(" of ") || c == '=' || c == '(' && i > 0) {
            end = i;
            break;
        }
        depth += i32::from(matches!(c, '(' | '[' | '{')) - i32::from(matches!(c, ')' | ']' | '}'));
    }
    words(&text[..end])
}

/// 화살표 함수의 매개변수 이름들(Astro `{list.map((Card) => <Card />)}` 의 Card)
pub fn arrow_names(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for (i, _) in text.match_indices("=>") {
        let head = text[..i].trim_end();
        let from = if head.ends_with(')') {
            let mut depth = 0;
            head.char_indices().rev().find(|(_, c)| {
                depth += i32::from(*c == ')') - i32::from(*c == '(');
                depth == 0
            }).map_or(0, |(i, _)| i)
        } else {
            head.rfind(|c: char| !part_of_name(c)).map_or(0, |i| i + head[i..].chars().next().map_or(1, char::len_utf8))
        };
        out.extend(words(&head[from..]));
    }
    out
}

fn part_of_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !part_of_name(c)).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// 이 글을 담은 요소의 여는 태그에 name 속성이 있는가(`<script setup>`)
pub fn has_attribute(body: Node, name: &str, src: &str) -> bool {
    let Some(tag) = body.parent().and_then(|e| e.child(0)) else { return false };
    let mut c = tag.walk();
    let found = tag.named_children(&mut c).any(|a| a.kind() == "attribute" && a.child(0).is_some_and(|n| src.get(n.byte_range()) == Some(name)));
    found
}

/// 태그로 적은 부품 이름(`my-button`)을 가져온 이름 꼴(`MyButton`)로
pub fn pascal(tag: &str) -> String {
    tag.split('-').filter_map(|p| p.chars().next().map(|c| c.to_uppercase().chain(p.chars().skip(1)).collect::<String>())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bit(src: &str, b: Bit, t: &str) -> (Bit, usize, usize) {
        let s = src.find(t).unwrap();
        (b, s, s + t.len())
    }

    #[test]
    fn only_the_expressions_stay_where_they_were() {
        let src = "<b :a=\"f(1)\"\n @x=\"g(); h()\">가{{ i(2) }}</b>";
        let out = script_of(src, &[bit(src, Bit::Expr, "f(1)"), bit(src, Bit::Stmt, "g(); h()"), bit(src, Bit::Expr, " i(2) ")]);
        assert_eq!(out, "     ;[f(1)]\n    ;g(); h();    ;[ i(2) ]     ");
        assert_eq!(out.len(), src.len());
        // 붙은 두 식은 부름이 되지 않는다
        assert_eq!(script_of("{a}{b}", &[(Bit::Expr, 1, 2), (Bit::Expr, 4, 5)]), "[a][b]");
        assert_eq!(script_of("<b>글</b>", &[]).trim(), "");
    }

    #[test]
    fn an_element_inside_an_expression_is_a_value() {
        let src = "{l(1).map((r) => <C v={f(r)}>{g(r)}</C>)}";
        let hole = src.find("<C").unwrap();
        let end = src.rfind(")}").unwrap();
        let out = script_of(src, &[(Bit::Wrap, 0, src.len()), (Bit::Text, 1, hole), (Bit::Hole, hole, end), bit(src, Bit::Expr, "f(r)"), bit(src, Bit::Expr, "g(r)"), (Bit::Text, end, end + 1)]);
        assert_eq!(out, "[l(1).map((r) => 0    [f(r)] [g(r)]    )]");
    }

    #[test]
    fn markup_binds_names() {
        let sorted = |s: HashSet<String>| {
            let mut v: Vec<String> = s.into_iter().collect();
            v.sort();
            v.join(" ")
        };
        for (text, want) in [
            ("(item, i) in rows(list)", "i item"),
            ("item of list", "item"),
            ("{ row, id: key }", "id key row"),
            ("item, i (keyOf(item))", "i item"),
            ("{ a, b = 1 }, i", "1 a b i"),
            ("total = sum(x)", "total"),
            ("load() then value", "value"),
            ("fmt", "fmt"),
            ("", ""),
        ] {
            assert_eq!(sorted(names(text)), want, "{text}");
        }
        assert_eq!(sorted(arrow_names("list.map((Card, i) => x).filter(r => g(({ data: D }) => 1))")), "Card D data i r");
        assert_eq!(sorted(arrow_names("가=> f(1)")), "가");
    }

    #[test]
    fn tags_name_their_component() {
        assert_eq!(pascal("my-button"), "MyButton");
        assert_eq!(pascal("x-1a-b"), "X1aB");
    }
}
