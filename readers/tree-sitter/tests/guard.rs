//! 풀이(resolve.rs)의 소스 검사 — 파일 하나를 풀며 읽은 것은 모두 View 의 접근자를 지나야 좁혀 풀기가 맞는다.
//! 남의 파일 · 찾기 표에 손이 닿지 않는 것은 컴파일러가 막는다(tables.rs 의 비공개 칸 · 좁은 형). 여기서는 컴파일러가 못 막는 둘을 본다:
//! 파일을 넘어 살아남는 상태의 선언, 그리고 정의 줄을 읽는 자리의 수(줄이 밀리면 그 자리들이 다시 풀릴 까닭이 된다).

/// 시험을 뺀 풀이 코드
fn code() -> &'static str {
    include_str!("../src/resolve.rs").split("#[cfg(test)]").next().unwrap()
}

/// `def_line` 을 부르는 자리 — has_rival 의 두 줄 견줌과 낸 줄의 정의 줄 칸, return-type 줄 · 모듈 표로 푼 줄(OCaml) · 꾸러미를 거친 줄(Common Lisp)의 정의 줄 칸(모두 정의 줄을 읽는 열쇠를 적는다). 늘릴 때는 그 줄이 밀리면 누가 다시 풀려야 하는지 보고 고친다
const DEF_LINE_CALLS: usize = 6;

#[test]
fn resolve_keeps_no_cross_file_state() {
    for (n, line) in code().lines().enumerate() {
        let t = line.trim_start();
        if t.starts_with("//") {
            continue;
        }
        let head = t.strip_prefix("pub(crate) ").or_else(|| t.strip_prefix("pub ")).unwrap_or(t);
        let global = head.starts_with("static ") || ["thread_local!", "OnceLock", "LazyLock"].iter().any(|w| t.contains(w));
        assert!(!global, "resolve.rs {}줄: 파일을 넘어 살아남는 상태 — {line}", n + 1);
    }
    assert_eq!(code().matches(".def_line(").count(), DEF_LINE_CALLS, "정의 줄을 읽는 자리 수가 달라졌다");
}

/// 찾기 표를 읽는 접근자는 읽은 열쇠를 적는다 — 안 적으면 그 칸이 바뀌어도 읽은 파일이 다시 풀리지 않는다.
/// 지금은 다른 조회가 같은 열쇠를 먼저 적어 드러나지 않는 자리도 여기서 잡는다
#[test]
fn every_table_read_notes_a_key() {
    let code = include_str!("../src/tables.rs").split("#[cfg(test)]\nmod tests").next().unwrap();
    let view = code.split("impl<'r> View<'r> {").nth(1).expect("impl View 가 있다");
    let mut seen = 0;
    for body in view.split("\n    pub(crate) fn ").skip(1) {
        let body = body.split("\n    }\n").next().unwrap();
        if body.contains("self.tables.") {
            seen += 1;
            assert!(body.contains("self.note("), "열쇠를 안 적는 접근자: {}", body.split('(').next().unwrap());
        }
    }
    assert!(seen >= 7, "표를 읽는 접근자를 {seen}개만 찾았다");
}
