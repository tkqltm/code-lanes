//! 부름 · 시험 색인 만들기 — 그래프(graph.json) → 이름 · 파일 · 부르는 곳 · 부르는 것 · 시험 · 파일 사이 선(build_map.build_xref · text_calls).
//! 파이썬이 만든 색인과 표 하나하나가 같아야 한다(색인 대조). 정규식 앞뒤 보기는 regex 크레이트에 없어 손으로 본다.

use crate::i18n::{tr, trf};
use indexmap::IndexMap;
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

/// 색인 판 — 색인 규칙이 바뀌면 올린다(그래프가 그대로여도 다시 만들게).
pub const INDEX_VERSION: &str = "rs3";
pub const SYM: i32 = 1;
pub const CLASS: i32 = 2;
pub const TEST: i32 = 4;
/// 나열 전용 정의의 갈래(`_listed` 이름표) — 찾기(find)만 함수 · 클래스 뒤에 나열한다. SYM · CLASS 와 함께 서지 않는다
pub const LIST_SPEC: i32 = 8;
pub const LIST_LOCAL: i32 = 16;
pub const LIST_TYPE: i32 = 32;
pub const LIST_MODULE: i32 = 64;
pub const LIST_VALUE: i32 = 128;
/// 함수를 담은 변수 · 열쇠(refgraph::HELD) — SYM 과 함께 선다
pub const HELD: i32 = 256;
/// 부름의 과녁이 아닌 형 별칭 — 답에는 type 으로 보인다
pub const LIST_ALIAS: i32 = 512;
/// 새 띄우기만: 어느 정의인지 모르는 부름을 모은, 줄 없는 이름 원(`파일#이름` — 한 파일에 같은 이름이 여럿이다)
pub const LOOSE: i32 = 1024;
/// 새 띄우기만: 베껴 넣은 것 · 지어진 것의 폴더(SIDE_PATH)에 있는 이름 — 부르는 곳으로는 세되, 이름을 찾을 때는 뒤로 물린다
pub const SIDE: i32 = 2048;
/// 파일 갈래(test_file 칸) — 시험 · 곁(SIDE_PATH). 0 은 본체다
const TEST_FILE: i32 = 1;
const SIDE_FILE: i32 = 2;
pub const HOW_CALL: i32 = 0;
pub const HOW_GUESS: i32 = 1;
pub const HOW_REF: i32 = 2;
pub const HOW_NAME: i32 = 3;
pub const HOW_FILE: i32 = 4;
const XREF_CALL: [&str; 5] = ["calls", "indirect_call", "http_calls", "cross_boundary_calls", "runs_subprocess"];
const XREF_IMPORT: [&str; 4] = ["imports", "imports_from", "dynamic_import", "re_exports"];
const XREF_USE: [&str; 5] = ["references", "inherits", "implements", "imports", "imports_from"];
/// 이름만 보고 이은 방식 — 새 띄우기에서도 이름이 저장소에 하나일 때만 남긴다. 나머지(typed-var · imported-scope · same-package …)는 읽개가 타입 · 파일로 과녁을 정한 것
const NAME_GUESS: [&str; 6] = ["", "unique-method", "unique-global", "qualified-chain", "qualified-var", "value-member"];
const PLAIN_STEMS: [&str; 10] = ["mod", "lib", "main", "__init__", "index", "common", "util", "utils", "helpers", "conftest"];

macro_rules! re {
    ($name:ident, $pat:expr) => {
        fn $name() -> Option<&'static Regex> {
            static R: OnceLock<Option<Regex>> = OnceLock::new();
            R.get_or_init(|| Regex::new($pat).ok()).as_ref()
        }
    };
}
re!(tests_dir, r"(?:^|/)(?:tests|src/test)/|(?:^|/)test_[^/]*\.py$|_test\.(?:py|go)$|\.(?:test|spec)\.[cm][jt]s$");
re!(test_file_re, r"(?:^|/)__tests__/|\.(?:test|spec)\.[jt]sx?$");
re!(rust_test_mod, r"^\s*#\[cfg\(test\)\]\s*$");
re!(rust_mod, r"^\s*(?:pub\s+)?mod\s");
#[cfg(test)]
re!(name_token, r"[A-Za-z_][A-Za-z0-9_]*(?:-[A-Za-z][A-Za-z0-9]*)*");
re!(import_line, r"^\s*(?:from\s+\S+\s+import\b|import\b|use\b|#include\b)");
re!(test_part, r"(?:^|/)(?:tests?|__tests__)/");
re!(sh_cmd_at, r"(?:^|[;&|({`]|\$\(|\b(?:then|do|else|if|while|until|!))\s*$");
// 새 띄우기의 시험 규칙 — 경로만으로 되는 것(more_tests) · 이름만으로는 모자라 둘째 신호가 있어야 하는 것(weak_tests · test_class_file) ·
// 둘째 신호 = 시험 폴더(test_folder) 또는 그 언어의 시험 틀(framework)
re!(more_tests, r"Tests\.cs$|_test\.(?:dart|exs|clj|cljc|zig|lua)$|_spec\.lua$|(?:^|/)src/(?:[a-z][A-Za-z0-9]*Test|test[A-Z][A-Za-z0-9]*)/|(?:^|/)(?:[^/]+\.)?Tests?/");
re!(weak_tests, r"_(?:unit)?test\.(?:cc|cpp|cxx|c)$|_(?:spec|test)\.rb$|(?:^|/)src/[A-Z][A-Za-z0-9]*Test/");
re!(test_folder, r"(?:^|/)(?:tests?|testing|TESTING|specs?|[Uu]nit_?[Tt]ests?|IntegrationTests?|[A-Za-z0-9]+Tests|[^/]+\.[A-Za-z]*Tests|[^/]+[_-]tests)/");
// gtest · catch · doctest · Zephyr ztest · Unity · cmocka · Boost.Test 들과, 틀 없이 스스로 도는 시험 프로그램(main)
re!(c_framework, r#"(?m)^\s*#\s*(?:include|import)\s*(?:[<"](?:[^<>"]*/)?(?:gtest|gmock|gtest-spi|doctest|catch|catch2|catch_all|catch_test_macros|ztest|unity|unity_fixture|cmocka|criterion|munit|acutest|greatest|minunit|utest|testharness)\.(?:h|hpp)[>"]|[<"](?:gtest|gmock|catch2|boost/test|criterion|CUnit|CppUTest)/|<check\.h>)|^\s*(?:TEST|TEST_F|TEST_P|TYPED_TEST|TEST_CASE|ZTEST|ZTEST_F|ZTEST_USER|ZTEST_SUITE|BOOST_AUTO_TEST_CASE|START_TEST)\s*\(|^\s*(?:int\s+|void\s+)?main\s*\("#);
re!(ruby_framework, r#"(?m)^\s*require(?:_relative)?[\s(]+['"](?:[^'"]*/)?(?:[a-z0-9_]*(?:spec|test)_helper|rails_helper|minitest(?:/[a-z0-9_/]+)?|test/unit|rspec(?:[-/][a-z0-9_/]+)?|shoulda[a-z_/-]*|mocha(?:/[a-z_]+)?|capybara/(?:rspec|minitest))(?:\.rb)?['"]|^RSpec\.(?:describe|shared_examples|shared_context)\b|^\s*class\s+[\w:]+\s*<\s*[\w:]*(?:TestCase|Minitest::Test|Minitest::Spec|ActionDispatch::IntegrationTest)\b"#);
re!(jvm_framework, r"(?m)^\s*import\s+(?:static\s+)?(?:org\.junit|junit\.|org\.testng|kotlin\.test|kotlinx\.coroutines\.test|io\.kotest|org\.scalatest|org\.scalacheck|org\.specs2|munit\.|utest\b|zio\.test|spock\.|org\.assertj|org\.mockito|org\.hamcrest|com\.google\.common\.truth|androidx?\.test|org\.robolectric|org\.gradle\.testkit|io\.mockk|weaver\.|hedgehog|org\.springframework\.[\w.]*test|(?:akka|org\.apache\.pekko)\.[\w.]*testkit)|^\s*@(?:Test|ParameterizedTest)\b|^[^\n/*]*\bclass\s+\w+(?:<[^>\n]*>)?\s*(?:\([^()\n]*\)\s*)?(?::|extends\s)\s*[\w.]*TestCase\b");
re!(apple_framework, r#"(?m)^\s*(?:@\w+\s+)*import\s+(?:(?:class|struct|enum|protocol|func|var|let|typealias)\s+)?(?:XCTest|Testing|Quick|Nimble)\b|^\s*@testable\s+import\b|^\s*#\s*(?:import|include)\s*[<"](?:XCTest|OCMock|Kiwi|Specta|Expecta|SenTestingKit|OCHamcrest)/|^\s*@import\s+XCTest\b|^[^\n/*]*(?:\bclass\s+\w+|@interface\s+\w+)\s*:\s*\w*TestCase\b"#);
re!(matlab_framework, r"(?m)^\s*classdef\b[^\n%]*<\s*[\w.]*TestCase\b|\bfunctiontests\s*\(");
re!(dotnet_framework, r"(?m)^\s*(?:global\s+)?using\s+(?:static\s+)?(?:Xunit|NUnit|Microsoft\.VisualStudio\.TestTools|TUnit)\b|^\s*\[(?:Fact|Theory|Test|TestMethod|TestFixture|TestClass|TestCase|DataTestMethod)\b");
re!(php_framework, r"(?m)^\s*use\s+\\?(?:PHPUnit\\|Pest\\|Codeception\\|Tests\\)|\bextends\s+\\?[\w\\]*TestCase\b|^\s*(?:require|include)(?:_once)?\b[^\n]*(?:PHPUnit|simpletest)");
re!(test_class_file, r"[A-Za-z0-9_](?:Tests?|TestCase)\.(?:kt|kts|java|swift|scala|groovy|cs|php|m|mm)$");

/// 파이썬 \w — 유니코드 글자 · 숫자 · 밑줄.
pub fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

// 지도 그림의 기본 틀(draft::SKIP_RE)이 빼는 것 가운데 자리만으로 시험인 것(이름만으로는 모자란 것은 more_test_file 이 글까지 본다)과, 베껴 넣은 것 · 지어진 것의 폴더
re!(test_path, r"(?:^|/)(?:[Tt]ests?|testdata|fixtures)/|_spec\.cr$|(?:^|/)spec/(?:.*/)?(?:spec_)?helper\.(?:rb|cr|lua)$");
re!(side_path, r"(?:^|/)(?:node_modules|vendor|dist|build|target)/");

fn is_test_path(rel: &str) -> bool {
    test_path().is_some_and(|r| r.is_match(rel))
}

fn is_side_path(rel: &str) -> bool {
    side_path().is_some_and(|r| r.is_match(rel))
}

pub fn is_test_file(rel: &str) -> bool {
    test_file_re().is_some_and(|r| r.is_match(rel)) || tests_dir().is_some_and(|r| r.is_match(rel))
}

/// 새 띄우기에서만 더 보는 시험 파일.
/// 경로만으로: 소스 묶음 `src/<소문자 이름>Test/`(Gradle · HarmonyOS 의 ohosTest) · `src/test<이름>/`, `Tests/` · `*.Tests/` 폴더, `*Tests.cs`, dart · exs · clj · zig · lua 의 `_test` · `_spec`.
/// 둘째 신호(시험 폴더 또는 시험 틀의 require · include · import)가 있어야: C · C++ `_test` · `_unittest`, Ruby `_spec` · `_test`,
/// `*Test(s)` · `*TestCase` 클래스 파일(본체 `src/main/` 아래는 시험 도구 라이브러리라 뺀다), `src/<대문자 이름>Test/` —
/// 이름만 보면 모델(`Ci::UnitTest`) · API(`TriggerTest`) · 펌웨어(`lll_test.c`) · A/B 시험(`ABTest`) 같은 본체가 시험이 되어 그 부름이 callers 에서 빠진다.
/// `*Spec` 은 넣지 않는다 — 데이터 클래스 이름에 흔하다(TypeSpec · PodSpec). body 는 둘째 신호가 필요할 때만 읽는다
pub fn more_test_file(rel: &str, body: impl FnOnce() -> Option<String>) -> bool {
    let hit = |r: Option<&Regex>| r.is_some_and(|r| r.is_match(rel));
    if hit(more_tests()) {
        return true;
    }
    let class = hit(test_class_file()) && !rel.starts_with("src/main/") && !rel.contains("/src/main/");
    if !class && !hit(weak_tests()) {
        return false;
    }
    hit(test_folder()) || body().is_some_and(|text| uses_test_framework(rel, &text))
}

/// 그 파일의 언어에서 시험 틀을 가져왔다는 글이 있는가
fn uses_test_framework(rel: &str, text: &str) -> bool {
    let rules = match rel.rsplit_once('.').map_or("", |(_, ext)| ext) {
        "c" | "cc" | "cpp" | "cxx" | "h" | "hpp" => [c_framework(), None],
        "rb" => [ruby_framework(), None],
        "java" | "kt" | "kts" | "scala" | "groovy" => [jvm_framework(), None],
        "swift" => [apple_framework(), None],
        "m" => [apple_framework(), matlab_framework()], // Objective-C 와 MATLAB
        "mm" => [apple_framework(), c_framework()], // XCTest 도 gtest 도 쓴다
        "cs" => [dotnet_framework(), None],
        "php" => [php_framework(), None],
        _ => [None, None],
    };
    rules.into_iter().flatten().any(|r| r.is_match(text))
}

/// str.splitlines() — \n · \r · \r\n · \v · \f · \x1c~\x1e · \x85 · \u{2028} · \u{2029} 에서 나누고 끝 빈 줄은 없다.
pub fn splitlines(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len() / 32 + 1);
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        // 줄 가름 글자의 첫 바이트가 아니면 건너뛴다 — \x85 는 C2 85, \u{2028} · \u{2029} 는 E2 80 A8 · A9
        let len = match b[i] {
            b'\n' | 0x0b | 0x0c | 0x1c..=0x1e => 1,
            b'\r' => {
                if b.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                }
            }
            0xc2 if b.get(i + 1) == Some(&0x85) => 2,
            0xe2 if b.get(i + 1) == Some(&0x80) && matches!(b.get(i + 2), Some(0xa8 | 0xa9)) => 3,
            _ => {
                i += 1;
                continue;
            }
        };
        out.push(&text[start..i]);
        i += len;
        start = i;
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

pub fn read_text(root: &str, rel: &str) -> Option<String> {
    let raw = crate::gate::read_listed(&Path::new(root).join(rel))?;
    // 바른 UTF-8 이면 복사 없이 그대로 쓴다(바이트 결과는 lossy 와 같다)
    Some(String::from_utf8(raw).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

/// 이름 낱말 `[A-Za-z_][A-Za-z0-9_]*(?:-[A-Za-z][A-Za-z0-9]*)*` 의 (시작, 끝) 바이트 자리를 차례로 — 정규식 `find_iter` 와 같은 결과를 바이트를 직접 훑어 낸다
/// (가장 왼쪽에서 시작해 가장 길게. 하이픈 뒤 꼬리는 밑줄을 품지 않는다 — `a-b_c` 는 `a-b` 와 `_c` 둘).
pub fn name_tokens(line: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let b = line.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < b.len() && !(b[i] == b'_' || b[i].is_ascii_alphabetic()) {
            i += 1;
        }
        if i >= b.len() {
            return None;
        }
        let start = i;
        i += 1;
        while i < b.len() && (b[i] == b'_' || b[i].is_ascii_alphanumeric()) {
            i += 1;
        }
        // (?:-[A-Za-z][A-Za-z0-9]*)* — 하이픈 다음이 글자일 때만 이어 붙는다
        while i + 1 < b.len() && b[i] == b'-' && b[i + 1].is_ascii_alphabetic() {
            i += 2;
            while i < b.len() && b[i].is_ascii_alphanumeric() {
                i += 1;
            }
        }
        Some((start, i))
    })
}

/// 가볍고 빠른 해시(rustc 의 Fx) — 이름 · 파일 같은 짧은 글 열쇠를 많이 찾는 표에 쓴다. 차례가 결과에 닿지 않는(찾기 · 넣기만 하는) 표에만 쓴다.
#[derive(Default, Clone, Copy)]
pub struct Fx(u64);

impl Fx {
    #[inline]
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl std::hash::Hasher for Fx {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while rest.len() >= 8 {
            self.add(u64::from_le_bytes([rest[0], rest[1], rest[2], rest[3], rest[4], rest[5], rest[6], rest[7]]));
            rest = &rest[8..];
        }
        if !rest.is_empty() {
            let mut w = [0u8; 8];
            w[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(w) ^ ((rest.len() as u64) << 56));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}

pub type FxBuild = std::hash::BuildHasherDefault<Fx>;
pub type FxMap<K, V> = HashMap<K, V, FxBuild>;
pub type FxSet<K> = HashSet<K, FxBuild>;

/// 훑는 실 수를 못박는다(0 = 기계가 쓸 수 있는 코어 수, 여섯까지) — 한 실과 여러 실의 결과가 같은지 시험이 바꿔 본다
pub(crate) static WORKERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// 파일 번호 0..n 마다 `one` 을 여러 실로 돌려 번호 차례로 모은다 — 파일마다 서로 닿지 않는 훑기를 나누고, 합치는 쪽이 한 실로 돌릴 때와 같은 차례로 적용하게 한다.
/// 작은 저장소 · 실 하나뿐이면 그대로 한 실로 돈다.
fn per_file<T: Send>(n: usize, one: impl Fn(usize) -> T + Sync) -> Vec<T> {
    const CHUNK: usize = 8;
    let threads = match WORKERS.load(std::sync::atomic::Ordering::Relaxed) {
        0 => std::thread::available_parallelism().map_or(1, |p| p.get()).min(6),
        fixed => fixed,
    };
    if n < 4 * CHUNK || threads < 2 {
        return (0..n).map(one).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut parts: Vec<(usize, Vec<T>)> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let at = next.fetch_add(CHUNK, std::sync::atomic::Ordering::Relaxed);
                        if at >= n {
                            break;
                        }
                        mine.push((at, (at..(at + CHUNK).min(n)).map(&one).collect::<Vec<T>>()));
                    }
                    mine
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    parts.sort_by_key(|p| p.0);
    parts.into_iter().flat_map(|p| p.1).collect()
}

/// '#[cfg(test)]' 다음 글 줄이 mod 인 첫 자리(줄 번호) — 그 뒤 함수는 파일 안 시험. 없거나 못 읽으면 0.
pub fn rust_test_start(root: &str, rel: &str) -> usize {
    let Some(text) = read_text(root, rel) else { return 0 };
    let lines = splitlines(&text);
    for (k, line) in lines.iter().enumerate() {
        if rust_test_mod().is_some_and(|r| r.is_match(line)) {
            let next = lines[k + 1..].iter().find(|t| !t.trim().is_empty()).copied().unwrap_or("");
            if rust_mod().is_some_and(|r| r.is_match(next)) {
                return k + 1;
            }
        }
    }
    0
}

fn lang_of(path: &str) -> Option<&'static str> {
    let ext = path.rsplit('/').next().and_then(|n| n.rfind('.').filter(|at| *at > 0).map(|at| n[at..].to_lowercase()))?;
    Some(match ext.as_str() {
        ".py" => "py",
        ".rs" => "rs",
        ".java" => "java",
        ".sh" => "sh",
        ".ps1" | ".psm1" => "ps",
        ".go" => "go",
        ".ts" | ".tsx" | ".js" | ".jsx" | ".mjs" | ".cjs" => "js",
        _ => return None,
    })
}

fn distinct_name(name: &str) -> bool {
    name.chars().count() >= 4 && (name.contains('_') || name.contains('-') || name.chars().skip(1).any(char::is_uppercase) || name.chars().count() >= 8)
}

/// 글 줄의 [a..b] 이름이 코드로 쓰인 꼴인가(build_map.written).
fn written(line: &str, a: usize, b: usize, method: bool, same_lang: bool) -> bool {
    let before = line[..a].chars().last();
    let path = line[..a].ends_with("::");
    if !same_lang {
        return before == Some('`') || path;
    }
    if method {
        return before == Some('.') || path;
    }
    line[b..].trim_start().starts_with('(') || matches!(before, Some('.') | Some('`')) || path || import_line().is_some_and(|r| r.is_match(line))
}

fn test_base(rel: &str) -> Option<String> {
    let base = match test_part().and_then(|r| r.find(rel)) {
        Some(m) => {
            if rel.as_bytes()[m.start()] == b'/' {
                rel[..m.start() + 1].to_string()
            } else {
                String::new()
            }
        }
        None => rel.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/")),
    };
    (!base.is_empty()).then_some(base)
}

fn module_word(rel: &str) -> &str {
    let parts: Vec<&str> = rel.split('/').collect();
    let last = parts[parts.len() - 1];
    let stem = match last.rfind('.') {
        Some(at) if last[..at].chars().any(|c| c != '.') => &last[..at],
        _ => last,
    };
    if PLAIN_STEMS.contains(&stem) && parts.len() > 1 { parts[parts.len() - 2] } else { stem }
}

/// (?<![\w])word(?![\w]) 가 글에 있는가.
fn has_word(text: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(at) = text[from..].find(word) {
        let (s, e) = (from + at, from + at + word.len());
        if !text[..s].chars().last().is_some_and(word_char) && !text[e..].chars().next().is_some_and(word_char) {
            return true;
        }
        from = s + text[s..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// graph.json 의 노드 한 개 — 값은 graph 본문(Value)을 빌려 쓴다(복사하지 않는다). 비어 있거나 null 인 칸은 None
#[derive(Default)]
struct Node<'a> {
    id: Option<&'a Value>,
    label: Option<&'a Value>,
    source_file: Option<&'a Value>,
    source_location: Option<&'a Value>,
    /// `_callable`
    callable: Option<&'a Value>,
    /// `_callable_class`
    callable_class: Option<&'a Value>,
    /// `_listed` — 나열 전용 정의의 이름표(`spec` · `local` · `type` · `module` · `value`), 또는 함수를 담은 이름(`held` — `_callable` 과 함께). 새 띄우기의 graph.json 에만 있다
    listed: Option<&'a Value>,
    /// 정의의 마지막 줄(`_end`) · 담는 곳(`_owner`) — 새 띄우기의 graph.json 에만 있다
    end: Option<&'a Value>,
    owner: Option<&'a Value>,
    file_type: Option<&'a Value>,
}

#[derive(Default)]
struct Link<'a> {
    source: Option<&'a Value>,
    target: Option<&'a Value>,
    relation: Option<&'a Value>,
    confidence: Option<&'a Value>,
    source_location: Option<&'a Value>,
    /// 이은 방식(tsread) 또는 "dispatch"(인터페이스를 펼친 선 — 새 띄우기만)
    strategy: Option<&'a Value>,
}

/// graph.json 본문을 색인이 읽는 꼴로 — 본문(Value)을 빌려 쓰므로 풀 때 글을 복사하지 않는다(고친 뒤 반영의 색인 몫 가운데 하나였다).
pub struct Graph<'a> {
    nodes: Vec<Node<'a>>,
    links: Vec<Link<'a>>,
    /// 같은 파일 안 부름 — 지도 선(links)이 아니다
    local_links: Vec<Link<'a>>,
    /// 언어마다 읽은 방식 — 색인에 그대로 옮긴다
    read_by: Option<&'a Value>,
    /// 새 띄우기(daemon)의 그래프인가 — 아래 '새 띄우기만' 규칙을 켠다. 없으면 색인 바이트가 그대로다
    server_build: bool,
    /// 타입 · 상수 · 필드 쓰임(새 띄우기만) — 지도 선이 아니고 파일 사이 수에만 든다
    use_links: Vec<Link<'a>>,
}

impl<'a> Graph<'a> {
    /// graph 본문(Value)에서 — 칸이 없으면 비운 것으로 본다. 목록 칸이 배열이 아니거나 안의 것이 객체가 아니면 오류(옛 serde 풀기와 같다).
    pub fn from_value(v: &'a Value) -> Result<Graph<'a>, String> {
        let obj = v.as_object().ok_or("graph.json is not an object")?;
        let kept = |x: &'a Value| Some(x).filter(|x| !x.is_null());
        let rows = |key: &str| -> Result<&'a [Value], String> {
            match obj.get(key) {
                None => Ok(&[]),
                Some(Value::Array(a)) => Ok(a.as_slice()),
                Some(_) => Err(format!("graph.json: {key} is not an array")),
            }
        };
        let links = |key: &str| -> Result<Vec<Link<'a>>, String> {
            rows(key)?
                .iter()
                .map(|row| {
                    let o = row.as_object().ok_or_else(|| format!("graph.json: {key} has an entry that is not an object"))?;
                    let mut l = Link::default();
                    for (k, x) in o {
                        match k.as_str() {
                            "source" => l.source = kept(x),
                            "target" => l.target = kept(x),
                            "relation" => l.relation = kept(x),
                            "confidence" => l.confidence = kept(x),
                            "source_location" => l.source_location = kept(x),
                            "strategy" => l.strategy = kept(x),
                            _ => {}
                        }
                    }
                    Ok(l)
                })
                .collect()
        };
        let nodes = rows("nodes")?
            .iter()
            .map(|row| {
                let o = row.as_object().ok_or("graph.json: nodes has an entry that is not an object")?;
                let mut n = Node::default();
                for (k, x) in o {
                    match k.as_str() {
                        "id" => n.id = kept(x),
                        "label" => n.label = kept(x),
                        "source_file" => n.source_file = kept(x),
                        "source_location" => n.source_location = kept(x),
                        "_callable" => n.callable = kept(x),
                        "_callable_class" => n.callable_class = kept(x),
                        "_listed" => n.listed = kept(x),
                        "_end" => n.end = kept(x),
                        "_owner" => n.owner = kept(x),
                        "file_type" => n.file_type = kept(x),
                        _ => {}
                    }
                }
                Ok::<_, String>(n)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let server_build = match obj.get("server_build") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err("graph.json: server_build is not a boolean".into()),
        };
        Ok(Graph { nodes, links: links("links")?, local_links: links("local_links")?, read_by: obj.get("read_by").and_then(kept), server_build, use_links: links("use_links")? })
    }
}

/// graph.json 의 노드 한 개를 파일에서 읽은 꼴 — 색인이 읽는 아홉 칸만 쥔다(`Node` 와 같은 칸). 나머지 칸은 읽자마자 버린다.
#[derive(Deserialize)]
struct NodeData {
    id: Option<Value>,
    label: Option<Value>,
    source_file: Option<Value>,
    source_location: Option<Value>,
    #[serde(rename = "_callable")]
    callable: Option<Value>,
    #[serde(rename = "_callable_class")]
    callable_class: Option<Value>,
    #[serde(rename = "_listed")]
    listed: Option<Value>,
    #[serde(rename = "_end")]
    end: Option<Value>,
    #[serde(rename = "_owner")]
    owner: Option<Value>,
    file_type: Option<Value>,
}

/// graph.json 의 선 한 개를 파일에서 읽은 꼴 — `Link` 와 같은 여섯 칸만
#[derive(Deserialize)]
struct LinkData {
    source: Option<Value>,
    target: Option<Value>,
    relation: Option<Value>,
    confidence: Option<Value>,
    source_location: Option<Value>,
    strategy: Option<Value>,
}

/// 객체(맵)만 받는 풀기 — derive 한 구조체는 배열도 칸 차례대로 받아 버린다(`[]` 도 빈 그래프가 된다). from_value 는 객체가 아니면 오류이므로 같게 맞춘다.
struct Obj<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Obj<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visit<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Visit<T> {
            type Value = Obj<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<Obj<T>, A::Error> {
                T::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(Obj)
            }
        }
        d.deserialize_map(Visit(std::marker::PhantomData))
    }
}

/// 파일에서 읽은 graph.json — 본문 전체를 Value 로 올리면 노드 · 선 객체마다 열쇠 글과 표가 붙어 파일 크기의 몇 배가 된다. 색인이 쓰는 칸만 쥐면 그 일부다.
/// `Graph::from_data` 로 빌려 읽는 꼴을 만든다 — 메모리에 이미 본문(Value)이 있는 쪽(새 띄우기)은 `Graph::from_value` 를 쓴다. 두 길의 `Graph` 는 같다.
#[derive(Deserialize)]
struct Fields {
    #[serde(default)]
    nodes: Vec<Obj<NodeData>>,
    #[serde(default)]
    links: Vec<Obj<LinkData>>,
    #[serde(default)]
    local_links: Vec<Obj<LinkData>>,
    #[serde(default)]
    read_by: Option<Value>,
    #[serde(default)]
    server_build: bool,
    #[serde(default)]
    use_links: Vec<Obj<LinkData>>,
}

pub struct GraphData(Fields);

/// 파일에서 읽은 그래프 — 보통은 색인이 쓰는 칸만(Slim). 칸만 골라 읽지 못하는 꼴(같은 칸이 두 번 있는 파일 · 꼴이 틀린 파일)은 본문 전체(Whole)를 읽어
/// Value 길과 같은 답 · 같은 오류 글을 낸다.
pub enum GraphFile {
    Slim(GraphData),
    Whole(Value),
}

impl GraphFile {
    /// 색인이 읽는 꼴로 — 값을 빌려 쓴다
    pub fn graph(&self) -> Result<Graph<'_>, String> {
        match self {
            GraphFile::Slim(data) => Ok(Graph::from_data(data)),
            GraphFile::Whole(value) => Graph::from_value(value),
        }
    }
}

impl<'a> Graph<'a> {
    /// 파일에서 읽은 그래프(GraphData)를 빌려 읽는다 — 값을 복사하지 않는다. from_value 와 같은 `Graph` 가 나온다.
    pub fn from_data(d: &'a GraphData) -> Graph<'a> {
        let d = &d.0;
        let links = |rows: &'a [Obj<LinkData>]| -> Vec<Link<'a>> {
            rows.iter()
                .map(|Obj(l)| Link { source: l.source.as_ref(), target: l.target.as_ref(), relation: l.relation.as_ref(), confidence: l.confidence.as_ref(), source_location: l.source_location.as_ref(), strategy: l.strategy.as_ref() })
                .collect()
        };
        let nodes = d
            .nodes
            .iter()
            .map(|Obj(n)| Node {
                id: n.id.as_ref(),
                label: n.label.as_ref(),
                source_file: n.source_file.as_ref(),
                source_location: n.source_location.as_ref(),
                callable: n.callable.as_ref(),
                callable_class: n.callable_class.as_ref(),
                listed: n.listed.as_ref(),
                end: n.end.as_ref(),
                owner: n.owner.as_ref(),
                file_type: n.file_type.as_ref(),
            })
            .collect();
        Graph { nodes, links: links(&d.links), local_links: links(&d.local_links), read_by: d.read_by.as_ref(), server_build: d.server_build, use_links: links(&d.use_links) }
    }
}

/// 파일에서 graph.json 을 읽는다 — 색인이 쓰는 칸만 남긴다(GraphData)
pub fn load_graph(path: &Path) -> Result<GraphFile, String> {
    let at = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let open = || std::fs::File::open(path).map(std::io::BufReader::new).map_err(|e| at(&e));
    match serde_json::from_reader::<_, Obj<Fields>>(open()?) {
        Ok(Obj(fields)) => Ok(GraphFile::Slim(GraphData(fields))),
        // 글은 JSON 인데 칸 꼴이 걸린다 — 본문 전체로 다시 읽는다. 쓰다 만 파일(글 오류)은 다시 읽지 않는다.
        Err(e) if e.is_data() => serde_json::from_reader(open()?).map(GraphFile::Whole).map_err(|e| at(&e)),
        Err(e) => Err(at(&e)),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// 파이썬 str(x or "").
fn text<'a>(v: Option<&'a Value>) -> std::borrow::Cow<'a, str> {
    use std::borrow::Cow;
    if !truthy(v) {
        return Cow::Borrowed("");
    }
    match v {
        Some(Value::String(s)) => Cow::Borrowed(s.as_str()),
        Some(Value::Bool(true)) => Cow::Borrowed("True"),
        Some(other) => Cow::Owned(other.to_string()),
        None => Cow::Borrowed(""),
    }
}

/// 노드 id 의 찾기 열쇠 — 글 id 는 빌려 쓰고(복사 없음), 그 밖의 값은 꼴을 글로 적어 둔다
#[derive(PartialEq, Eq, Hash)]
enum IdKey<'a> {
    Str(&'a str),
    Other(String),
}

fn id_key<'a>(v: Option<&'a Value>) -> IdKey<'a> {
    match v {
        Some(Value::String(s)) => IdKey::Str(s.as_str()),
        Some(other) => IdKey::Other(other.to_string()),
        None => IdKey::Other("null".into()),
    }
}

fn line_of(loc: Option<&Value>) -> i32 {
    let loc = text(loc);
    loc.strip_prefix('L').filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())).and_then(|d| d.parse().ok()).unwrap_or(0)
}

/// CSR 표를 캐시 꼴로 — 줄 차례(같은 줄 안은 넣은 차례). 첫 칸이 줄 번호, 나머지가 칸이다. 항목이 없으면 칸도 없다.
pub fn csr<const W: usize>(size: usize, mut entries: Vec<[i32; W]>) -> Value {
    let width = if entries.is_empty() { 0 } else { W - 1 };
    entries.sort_by_key(|e| e[0]);
    let mut off = vec![0i64; size + 1];
    for e in &entries {
        off[e[0] as usize + 1] += 1;
    }
    for k in 0..size {
        off[k + 1] += off[k];
    }
    json!({"off": pack(off), "cols": (0..width).map(|c| pack(entries.iter().map(|e| i64::from(e[c + 1])))).collect::<Vec<_>>()})
}

/// 스크립트 연결(shlinks.scan)의 결과 — 없으면 None.
pub struct Script {
    pub calls: Vec<(String, i32, String, String)>,
    pub tests: Vec<(String, i32, String, String)>,
    pub funcs: Vec<(String, i32, String, String)>,
    pub extra: Vec<String>,
}

/// 스크립트 연결을 돌리는 쪽 — (파일 목록, 시험 파일인가) → 결과.
pub type Scan<'a> = &'a (dyn Fn(&[String], &dyn Fn(&str) -> bool) -> Option<Script> + Sync);
type FileRows = BTreeMap<(i32, i32), [i32; 3]>;
/// (쓰는 파일, 쓰이는 파일, 0 부름 · 1 가져오기 · 2 그 밖) → 그 사이의 (원, 원)
type FilePairs = FxMap<(i32, i32, i32), FxSet<(usize, usize)>>;
/// 부름 · 시험 목록 · 쓰임 — 들어온 차례가 결과 차례다(IndexMap). 해시는 차례에 닿지 않아 가볍게
type Calls = IndexMap<(usize, usize), (i32, i32), FxBuild>;
type Seen = IndexMap<(usize, i64), (i64, i32, i32, i32), FxBuild>;
type Uses = IndexMap<(usize, usize), i32, FxBuild>;

/// 파일 하나의 함수 줄 범위(첫 줄 차례) — 줄을 담는 가장 좁은 함수를 찾는다. 넷째 칸 = 거기까지의 끝 줄 가운데 가장 뒤.
struct Spans(Vec<(i32, i32, usize, i32)>);

impl Spans {
    fn new(mut funcs: Vec<(i32, i32, usize)>) -> Spans {
        funcs.sort_by_key(|f| (f.0, -f.1, f.2));
        let mut far = 0;
        Spans(funcs.into_iter().map(|(line, end, k)| {
            far = far.max(end);
            (line, end, k, far)
        }).collect())
    }

    /// 정의는 서로 걸치지 않고 품기만 하므로 뒤에서부터 처음 담는 것이 가장 좁다
    fn at(&self, line: i32) -> Option<usize> {
        let upto = self.0.partition_point(|f| f.0 <= line);
        self.0[..upto].iter().rev().take_while(|f| f.3 >= line).find(|f| f.1 >= line).map(|f| f.2)
    }
}

pub struct Xref {
    pub names: Vec<String>,
    pub nfile: Vec<i32>,
    pub nline: Vec<i32>,
    /// 마지막 줄(모르면 0) · 담는 곳(없으면 "")
    pub nend: Vec<i32>,
    pub owner: Vec<String>,
    pub read_by: Option<Value>,
    pub flag: Vec<i32>,
    pub files: Vec<String>,
    pub test_file: Vec<i32>,
    pub tables: Vec<(&'static str, Value)>,
    /// 읽개가 읽지 않는 파일(refgraph::UNREAD)과 뿌리의 점 없는 파일(스크립트 규칙이 더한 것은 빼고) — 찾기 목록에는 있고 글은 읽지 않는다
    pub quiet: FxSet<String>,
}

/// 그래프 → 부름 · 시험 색인(build_map.build_xref). scan = 스크립트 연결(규칙 scripts 가 있을 때 — 파일 목록을 받아 돌린다).
pub fn build<'a>(graph: &Graph<'a>, conf: &Value, root: Option<&str>, scan: Scan) -> Xref {
    let clock = std::time::Instant::now();
    let lap = |what: &str| if std::env::var_os("CODE_LANES_TIMING").is_some() { eprintln!("{}", trf("  {} {}초", &[&what, &format!("{:.1}", clock.elapsed().as_secs_f64())])) };
    let skip = crate::rules::Skip::of(&conf["flow"]);
    let served = graph.server_build;
    let root = root.filter(|r| Path::new(r).is_dir());
    // 새 띄우기에서는 지도 그림에서 빼는 틀(skip)을 보지 않는다 — 그림 규칙에 `docs/` 를 적었다고 거기서 부르는 곳이 답에서 사라지면 안 된다
    let kind = |f: &str| -> i32 {
        if is_test_file(f) || served && (is_test_path(f) || more_test_file(f, || root.and_then(|r| read_text(r, f)))) || !served && skip.hit(f) {
            TEST_FILE
        } else if served && is_side_path(f) {
            SIDE_FILE
        } else {
            0
        }
    };
    // 파일이 아닌 글(source_file)은 거른다 — 경로 꼴이거나, 그 파일의 노드(id 가 경로: 뿌리의 Makefile · LICENSE · Dockerfile)면 파일이다
    // 새 띄우기는 그 파일에 적힌 정의도 받는다(Makefile 의 target · justfile 의 recipe) — 파일 노드가 있어야 파일이다
    let own_id = |n: &Node<'a>| matches!((n.id, n.source_file), (Some(Value::String(i)), Some(Value::String(s))) if i == s);
    let plain: FxSet<&str> = graph.nodes.iter().filter(|n| served && own_id(n)).filter_map(|n| n.source_file.and_then(Value::as_str)).filter(|s| !s.contains('/') && !s.contains('.')).collect();
    let nodes: Vec<&Node> = graph.nodes.iter().filter(|n| matches!(n.source_file, Some(Value::String(s)) if !s.is_empty() && (s.contains('/') || s.contains('.') || own_id(n) || plain.contains(s.as_str())))).collect();
    let src = |n: &Node<'a>| -> &'a str { n.source_file.and_then(Value::as_str).unwrap_or("") };
    let mut files: Vec<String> = nodes.iter().map(|n| src(n)).collect::<std::collections::BTreeSet<_>>().into_iter().map(String::from).collect();
    let mut fix: FxMap<String, usize> = files.iter().enumerate().map(|(k, f)| (f.clone(), k)).collect();
    // 읽지 않는 파일 = 노드가 모두 UNREAD. 시험으로 보지 않고(부름이 없다), 글을 훑는 일에서 뺀다(윗선보다 큰 파일 · 그림)
    let mut quiet: FxSet<String> = files.iter().cloned().collect();
    for n in nodes.iter().filter(|n| n.file_type.and_then(Value::as_str) != Some(crate::refgraph::UNREAD)) {
        quiet.remove(src(n));
    }
    // 뿌리의 점 없는 파일(Rakefile · Dockerfile · Makefile)은 파일 목록 · 정의 · 가져오기 선 · 제 파일 안의 부름에만 쓰고,
    // 다른 파일과의 부름 · 쓰임 · 시험 · 글 훑기에는 넣지 않는다 — 읽개가 짐작한 부름(`word.delete` → Cache.delete)이 답에 나온다
    let bare = |f: &str| !f.contains('/') && !f.contains('.');
    quiet.extend(files.iter().filter(|f| bare(f)).cloned());
    let mut test_file: Vec<i32> = files.iter().map(|f| if quiet.contains(f) { 0 } else { kind(f) }).collect();
    let mut rust_from: HashMap<String, usize> = HashMap::new();
    if let Some(root) = root {
        let rs: Vec<&String> = files.iter().filter(|f| f.ends_with(".rs") && test_file[fix[*f]] != TEST_FILE && !quiet.contains(*f)).collect();
        for (f, start) in rs.iter().zip(per_file(rs.len(), |k| rust_test_start(root, rs[k]))) {
            if start > 0 {
                rust_from.insert((*f).clone(), start);
            }
        }
    }
    let mut idx: FxMap<IdKey<'_>, usize> = FxMap::default();
    let (mut names, mut nfile, mut nline, mut flag) = (Vec::with_capacity(nodes.len()), Vec::with_capacity(nodes.len()), Vec::with_capacity(nodes.len()), Vec::with_capacity(nodes.len()));
    let (mut nend, mut owner, mut is_file) = (Vec::with_capacity(nodes.len()), Vec::with_capacity(nodes.len()), Vec::with_capacity(nodes.len()));
    idx.reserve(nodes.len());
    for n in &nodes {
        let label = text(n.label);
        let sym = truthy(n.callable) || (label.ends_with("()") && truthy(n.source_location));
        let (f, line) = (src(n), line_of(n.source_location));
        let loose = served && !sym && n.listed.is_none() && label.ends_with("()");
        let mut bits = if sym { SYM } else { 0 } | if loose { LOOSE } else { 0 } | if truthy(n.callable_class) { CLASS } else { 0 };
        let listed = n.listed.and_then(Value::as_str);
        if sym {
            bits |= if listed == Some(crate::refgraph::HELD) { HELD } else { 0 };
        } else {
            bits |= match listed {
                Some("spec") => LIST_SPEC,
                Some("local") => LIST_LOCAL,
                Some("type") => LIST_TYPE,
                Some("alias") => LIST_ALIAS,
                Some("module") => LIST_MODULE,
                Some("value") => LIST_VALUE,
                _ => 0,
            };
        }
        let fk = fix[f];
        if test_file[fk] == TEST_FILE || rust_from.get(f).is_some_and(|s| line >= *s as i32) {
            bits |= TEST;
        } else if test_file[fk] == SIDE_FILE {
            bits |= SIDE;
        }
        idx.insert(id_key(n.id), names.len());
        names.push(if sym || loose { label.strip_suffix("()").unwrap_or(&label).to_string() } else { label.into_owned() });
        nfile.push(fk as i32);
        nline.push(line);
        flag.push(bits);
        nend.push(n.end.and_then(Value::as_i64).unwrap_or(0) as i32);
        owner.push(text(n.owner).into_owned());
        is_file.push(n.id.and_then(Value::as_str) == Some(f));
    }
    crate::build::lap("index:nodes");
    lap(&tr("노드 · 시험 모듈"));
    // 파일마다 함수(클래스 아님)의 줄 범위 — 끝 줄이 있는 그래프(새 방식)에서만 찬다
    let mut funcs: HashMap<i32, Vec<(i32, i32, usize)>> = HashMap::new();
    for k in 0..names.len() {
        if flag[k] & (SYM | CLASS) == SYM && nend[k] > 0 {
            funcs.entry(nfile[k]).or_default().push((nline[k], nend[k], k));
        }
    }
    let spans: HashMap<i32, Spans> = funcs.into_iter().map(|(f, v)| (f, Spans::new(v))).collect();
    let mut count: FxMap<String, usize> = FxMap::default();
    // 뿌리의 점 없는 파일의 정의(`test:` 같은 target)는 세지 않는다 — 같은 이름의 함수가 '저장소에 하나' 가 아니게 된다
    let outside = |k: usize| bare(&files[nfile[k] as usize]);
    let add = |count: &mut FxMap<String, usize>, key: &str| match count.get_mut(key) {
        Some(n) => *n += 1,
        None => {
            count.insert(key.to_string(), 1);
        }
    };
    for (k, name) in names.iter().enumerate() {
        if flag[k] & (SYM | HELD) == SYM && !outside(k) {
            add(&mut count, name.trim_start_matches('.'));
        }
    }
    // 함수를 담은 이름은 같은 이름의 진짜 함수가 없을 때만 센다 — 진짜 함수의 '저장소에 하나' 가 깨져 있던 선이 사라지지 않게
    let mut held: FxMap<String, usize> = FxMap::default();
    for (k, name) in names.iter().enumerate() {
        let key = name.trim_start_matches('.');
        if flag[k] & HELD != 0 && !outside(k) && !count.contains_key(key) {
            add(&mut held, key);
        }
    }
    let real = |k: usize, key: &str| flag[k] & HELD == 0 || held.contains_key(key);
    count.extend(held.iter().map(|(k, n)| (k.clone(), *n)));
    // 이름이 저장소에 하나뿐인 함수(찾기 이름) · 파일마다 정의 줄 — 시험 글의 이름과 글 부름이 쓴다. 스크립트 연결이 더하는 파일 노드는 함수가 아니라 여기에 들지 않는다
    let mut unique: FxMap<String, usize> = FxMap::default();
    let mut defs: HashMap<i32, Vec<(i32, usize)>> = HashMap::new();
    if root.is_some() {
        for (k, name) in names.iter().enumerate() {
            let key = name.trim_start_matches('.');
            if flag[k] & SYM != 0 && flag[k] & (TEST | SIDE) == 0 && !outside(k) && real(k, key) && count.get(key) == Some(&1) && distinct_name(key) {
                unique.insert(key.to_string(), k);
            }
        }
        for k in 0..names.len() {
            if flag[k] & SYM != 0 && nline[k] != 0 {
                defs.entry(nfile[k]).or_default().push((nline[k], k));
            }
        }
        for v in defs.values_mut() {
            v.sort();
        }
    }
    let rel_of = |l: &Link<'a>| -> &'a str { l.relation.and_then(Value::as_str).unwrap_or("") };
    let inferred = |l: &Link<'a>| l.confidence.and_then(Value::as_str) == Some("INFERRED");
    // 새 띄우기만: 후보(AMBIGUOUS — 2~3 곳 가운데 하나) · 인터페이스를 펼친 선은 확실하지 않다
    let candidate = |l: &Link<'a>| served && l.confidence.and_then(Value::as_str) == Some("AMBIGUOUS");
    let strategy = |l: &Link<'a>| -> &'a str { l.strategy.and_then(Value::as_str).unwrap_or("") };
    // 서로 다른 `package main` 폴더의 Go 파일은 따로 지은 프로그램이라 서로 못 부른다
    let mut mains: HashMap<i32, bool> = HashMap::new();
    let mut two_programs = |files: &[String], a: i32, b: i32| {
        let folder = |f: i32| files[f as usize].rsplit_once('/').map_or("", |(d, _)| d);
        folder(a) != folder(b)
            && [a, b].into_iter().all(|f| {
                *mains.entry(f).or_insert_with(|| {
                    let path = &files[f as usize];
                    // 주석을 뺀 첫 두 낱말 = 꾸러미 선언
                    root.filter(|_| path.ends_with(".go")).is_some_and(|r| is_package_main(r, path))
                })
            })
    };
    let mut calls: Calls = Calls::default();
    let mut pairs = FilePairs::default();
    // 새 띄우기만: 짐작으로 이은 파일 쌍(확실한 쌍과 따로) · 후보로만 이은 부름 / 아닌 것
    let mut guessed = FilePairs::default();
    let (mut weak, mut solid) = (FxSet::<(usize, usize)>::default(), FxSet::<(usize, usize)>::default());
    // 시험이 후보로 부른 (대상, 담은 함수) — 시험 건수에는 안 세고 '볼 수도 있는 시험' 으로 남긴다
    let mut maybe_tests = FxSet::<(usize, i64)>::default();
    let mut seen: Seen = Seen::default();
    let mut uses: Uses = Uses::default();
    let mut texts: FxMap<i32, String> = FxMap::default();
    let mut sure: FxMap<(i32, i32), bool> = FxMap::default();
    // 파일의 시험 건수에 셀 (대상, 부른 쪽, 시험 파일) — 시험 목록(seen)과 따로, 담은 함수로 바꾸기 전 원으로 센다
    let mut counted: BTreeSet<(usize, i64, i32)> = BTreeSet::new();
    // 이름으로만 이은 시험의 근거 — 두 파일 사이 가져오기 선 · 시험이 지켜보는 자리 아래 파일 · 시험 글에 그 파일을 가리키는 낱말
    // shown = 시험 목록에 낼 부른 쪽, count_as = 건수에 셀 부른 쪽(둘 다 -1 = 파일 자체, None = 그 일은 안 함)
    // 근거가 없어 시험으로 안 올린 짐작 부름 (대상 파일, 부른 파일)
    let mut loose: BTreeSet<(i32, i32)> = BTreeSet::new();
    // 선 하나하나의 양끝 원(그래프에 없는 노드를 가리키면 None) — 가져오기 훑기와 선 훑기가 함께 쓴다
    let ends: Vec<Option<(usize, usize)>> = graph.links.iter().map(|l| Some((*idx.get(&id_key(l.source))?, *idx.get(&id_key(l.target))?))).collect();
    let mut imports: FxSet<(i32, i32)> = FxSet::default();
    for (l, end) in graph.links.iter().zip(&ends) {
        if let Some((a, b)) = *end {
            if XREF_IMPORT.contains(&rel_of(l)) && !inferred(l) && !candidate(l) {
                imports.insert((nfile[a], nfile[b]));
            }
        }
    }
    let mut see = |seen: &mut Seen, counted: &mut BTreeSet<(usize, i64, i32)>, files: &[String], nfile: &[i32], target: usize, shown: Option<i64>, count_as: Option<i64>, fk: i32, line: i32, how: i32| {
        if (how == HOW_GUESS || how == HOW_NAME) && fk != nfile[target] {
            let tf = nfile[target];
            let ok = *sure.entry((fk, tf)).or_insert_with(|| {
                let target_path = &files[tf as usize];
                let base = test_base(&files[fk as usize]);
                // 시험 글은 앞의 두 근거로 안 되는 때만 읽는다
                imports.contains(&(fk, tf)) || base.is_some_and(|b| target_path.starts_with(&b)) || {
                    let body = texts.entry(fk).or_insert_with(|| root.and_then(|r| read_text(r, &files[fk as usize])).unwrap_or_default());
                    has_word(body, module_word(target_path))
                }
            });
            if !ok {
                if how == HOW_GUESS {
                    loose.insert((tf, fk));
                }
                return;
            }
        }
        let own = |src: i64| if src >= 0 { src } else { -1 - fk as i64 };
        if let Some(src) = count_as {
            counted.insert((target, own(src), fk));
        }
        let Some(src) = shown else { return };
        let key = (target, own(src));
        match seen.get(&key) {
            Some(old) if (how, line) >= (old.3, old.2) => {}
            _ => {
                seen.insert(key, (src, fk, line, how));
            }
        }
    };
    let mut again = BTreeSet::<(i32, i32)>::new();
    // 파일 글을 훑는 일(시험 글의 이름 · 글 부름 · 타입 이름 언급)과 스크립트 연결은 선 훑기와 서로 닿지 않아 나란히 돈다.
    // 파일은 한 번만 읽고, 맞은 곳은 아래에서 파일 차례 · 줄 차례로 한 실에서 적용한다(see 가 앞선 것에 따라 달라진다)
    let (script, mut scanned) = std::thread::scope(|sc| {
        let job = sc.spawn(|| {
            let tf_snapshot: HashMap<String, bool> = files.iter().map(|f| (f.clone(), test_file[fix[f]] != 0)).collect();
            let readable: Vec<String> = files.iter().filter(|f| !quiet.contains(*f)).cloned().collect();
            let script = scan(&readable, &|rel: &str| tf_snapshot.get(rel).copied().unwrap_or_else(|| is_test_file(rel)));
            crate::build::lap("index:scripts");
            // 스크립트 연결이 파일을 더하거나 되돌리면 파일 목록이 달라지므로 그때의 시험 글 · 글 부름 훑기는 그 뒤에 다시 한다(타입 이름 언급은 더하기 전 목록으로 본다)
            let hits = match root {
                Some(root) => {
                    let cx = Scanner { root, files: &files, langs: file_langs(&files), test_file: &test_file, quiet: &quiet, rust_from: &rust_from, names: &names, nfile: &nfile, nline: &nline, nend: &nend, flag: &flag, unique: &unique, defs: &defs, read_by: graph.read_by };
                    cx.run(script.is_none(), served)
                }
                None => Vec::new(),
            };
            (script, hits)
        });
        for (l, end) in graph.links.iter().zip(&ends) {
            let Some((a, b)) = *end else { continue };
            if a == b {
                continue;
            }
            let (rel, maybe) = (rel_of(l), candidate(l));
            let spread = served && strategy(l) == "dispatch";
            if spread && two_programs(&files, nfile[a], nfile[b]) {
                continue;
            }
            let guess = inferred(l) || maybe || spread;
            let is_call = XREF_CALL.contains(&rel);
            // 이름만 본 짐작은 이름이 저장소에 하나일 때만. 새 띄우기에서는 읽개가 타입 · 파일로 과녁을 정한 선과 후보 · 펼친 선은 '?' 로 남긴다
            let kept = served && (maybe || spread || !NAME_GUESS.contains(&strategy(l)));
            if guess && !(is_call && flag[b] & (SYM | LOOSE) != 0 && (kept || count.get(names[b].trim_start_matches('.')) == Some(&1))) {
                continue;
            }
            if bare(&files[nfile[a] as usize]) || bare(&files[nfile[b] as usize]) {
                if XREF_IMPORT.contains(&rel) && nfile[a] != nfile[b] {
                    pairs.entry((nfile[a], nfile[b], 1)).or_default().insert((a, b));
                }
                continue;
            }
            let line = line_of(l.source_location);
            // 부름의 부른 쪽이 파일 원이면 그 줄을 담은 함수로(가져오기 · 값 씀은 그대로)
            let by = if is_call && is_file[a] { spans.get(&nfile[a]).and_then(|s| s.at(line)).unwrap_or(a) } else { a };
            if by == b {
                continue;
            }
            if is_call {
                let new = (i32::from(guess), line);
                if calls.get(&(by, b)).is_none_or(|old| new < *old) {
                    calls.insert((by, b), new);
                }
                if maybe { &mut weak } else { &mut solid }.insert((by, b));
            } else if XREF_USE.contains(&rel) && !guess && flag[b] & SYM != 0 && nfile[a] != nfile[b] {
                uses.entry((a, b)).or_insert(line);
            }
            let (fa, fb) = (nfile[a], nfile[b]);
            let is_import = XREF_IMPORT.contains(&rel);
            let bucket = if is_call { 0 } else if is_import { 1 } else { 2 };
            if fa != fb && !(served && guess) {
                pairs.entry((fa, fb, bucket)).or_default().insert((a, b));
            } else if fa != fb {
                guessed.entry((fa, fb, bucket)).or_default().insert((a, b));
            }
            let seen_rel = is_call || is_import || XREF_USE.contains(&rel);
            if seen_rel && flag[b] & TEST == 0 {
                // 시험 목록은 담은 함수로, 파일의 시험 건수는 바꾸기 전 원으로(건수 · 차례가 그대로이게)
                let (shown, count_as) = ((flag[by] & TEST != 0).then_some(by as i64), (flag[a] & TEST != 0 && !maybe).then_some(a as i64));
                if maybe && shown.is_some() {
                    maybe_tests.insert((b, by as i64));
                }
                if shown.is_some() || count_as.is_some() {
                    let how = if is_call { if guess { HOW_GUESS } else { HOW_CALL } } else { HOW_REF };
                    see(&mut seen, &mut counted, &files, &nfile, b, shown, count_as, fa, line, how);
                }
            }
        }
        // 같은 파일 안 부름 — 이름이 저장소에서 하나여야 한다는 규칙 없이(파일 안에서 이미 정해졌다), 짐작으로. 파일 사이 수에는 안 든다
        for l in &graph.local_links {
            let (Some(&a), Some(&b)) = (idx.get(&id_key(l.source)), idx.get(&id_key(l.target))) else { continue };
            let line = line_of(l.source_location);
            let by = if is_file[a] { spans.get(&nfile[a]).and_then(|s| s.at(line)).unwrap_or(a) } else { a };
            if by == b || is_file[by] && bare(&files[nfile[a] as usize]) {
                continue; // 되부름 · 뿌리의 점 없는 파일의 맨 바깥 글(정의 안에서 부른 것만 남긴다)
            }
            calls.entry((by, b)).or_insert((1, line));
            if candidate(l) { &mut weak } else { &mut solid }.insert((by, b));
            if flag[by] & TEST != 0 && flag[b] & TEST == 0 {
                see(&mut seen, &mut counted, &files, &nfile, b, Some(by as i64), None, nfile[by], line, HOW_GUESS);
            }
        }
        // 타입 · 상수 · 필드 쓰임 — 파일 사이 수에만 든다(부름 · 시험 목록에는 안 든다). 다시 내보내기만 하는 쌍은 따로 적는다
        let linked: HashSet<(i32, i32)> = pairs.keys().chain(guessed.keys()).map(|(a, b, _)| (*a, *b)).collect();
        for l in graph.use_links.iter().filter(|_| served) {
            let (Some(&a), Some(&b)) = (idx.get(&id_key(l.source)), idx.get(&id_key(l.target))) else { continue };
            if nfile[a] != nfile[b] && !bare(&files[nfile[a] as usize]) && !bare(&files[nfile[b] as usize]) {
                let into = if inferred(l) { &mut guessed } else { &mut pairs };
                into.entry((nfile[a], nfile[b], 2)).or_default().insert((a, b));
                if rel_of(l) == "re_exports" && !linked.contains(&(nfile[a], nfile[b])) {
                    again.insert((nfile[b], nfile[a]));
                }
            }
        }
        job.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
    });
    for (fk, h) in scanned.iter().enumerate() {
        for (tf, from, to) in &h.mentions {
            guessed.entry((fk as i32, *tf, 2)).or_default().insert((*from, *to));
        }
    }
    crate::build::lap("index:links");
    lap(&tr("선"));
    let redo = script.is_some();
    if let Some(script) = script {
        for rel in &script.extra {
            // 읽개 밖에서 스크립트를 부르는 파일(spec · 작업 흐름 · Makefile)은 파일 노드를 더한다 — 읽지 않는 파일로 이미 있으면 읽는 파일로 되돌린다
            if let Some(&k) = fix.get(rel) {
                quiet.remove(rel);
                test_file[k] = kind(rel);
                continue;
            }
            fix.insert(rel.clone(), files.len());
            files.push(rel.clone());
            test_file.push(kind(rel));
            names.push(rel.rsplit('/').next().unwrap_or(rel).to_string());
            nfile.push(fix[rel] as i32);
            nline.push(0);
            flag.push(0);
            nend.push(0);
            owner.push(String::new());
        }
        let base = |f: &str| f.rsplit('/').next().unwrap_or(f).to_string();
        let (mut file_node, mut named, mut starts_of, mut func_at) = (HashMap::new(), HashMap::new(), HashMap::<i32, Vec<(i32, usize)>>::new(), HashMap::new());
        for k in 0..names.len() {
            if flag[k] & SYM != 0 {
                starts_of.entry(nfile[k]).or_default().push((nline[k], k));
                func_at.entry((nfile[k], names[k].clone())).or_insert(k);
            } else if names[k] == base(&files[nfile[k] as usize]) {
                named.entry(nfile[k]).or_insert(k); // 파일 노드(라벨 = 파일 이름)
            } else {
                file_node.entry(nfile[k]).or_insert(k);
            }
        }
        file_node.extend(named);
        for v in starts_of.values_mut() {
            v.sort();
        }
        let holder = |fk: i32, line: i32| -> Option<usize> {
            let got = starts_of.get(&fk).map_or(&[][..], Vec::as_slice);
            before(got, line, &flag, &nend).or_else(|| file_node.get(&fk).copied())
        };
        let fid = |rel: &str| fix.get(rel).map(|k| *k as i32);
        let mut call = |calls: &mut Calls, a: Option<usize>, b: Option<usize>, line: i32, bucket: i32| {
            let (Some(a), Some(b)) = (a, b) else { return };
            if a == b {
                return;
            }
            if bucket == 0 && calls.get(&(a, b)).is_none_or(|old| (0, line) < *old) {
                calls.insert((a, b), (0, line));
            }
            if nfile[a] != nfile[b] {
                pairs.entry((nfile[a], nfile[b], bucket)).or_default().insert((a, b));
            }
        };
        for (rel, line, target, kind) in &script.calls {
            let bucket = match kind.as_str() {
                "run" => 0,
                "source" => 1,
                _ => 2,
            };
            let b = fid(target).and_then(|t| file_node.get(&t).copied());
            call(&mut calls, holder(fix[rel] as i32, *line), b, *line, bucket);
        }
        for (rel, line, lib, name) in &script.funcs {
            let (a, b) = (holder(fix[rel] as i32, *line), fid(lib).and_then(|l| func_at.get(&(l, name.clone())).copied()));
            if test_file[fix[rel]] == TEST_FILE && b.is_some() {
                let src = a.filter(|a| flag[*a] & SYM != 0).map_or(-1, |a| a as i64);
                if let Some(b) = b {
                    see(&mut seen, &mut counted, &files, &nfile, b, Some(src), Some(src), fix[rel] as i32, *line, HOW_CALL);
                }
            } else {
                call(&mut calls, a, b, *line, 0);
            }
        }
        for (rel, line, target, _) in &script.tests {
            if let Some(b) = fid(target).and_then(|t| file_node.get(&t).copied()) {
                let a = holder(fix[rel] as i32, *line);
                let src = a.filter(|a| flag[*a] & SYM != 0).map_or(-1, |a| a as i64);
                see(&mut seen, &mut counted, &files, &nfile, b, Some(src), Some(src), fix[rel] as i32, *line, HOW_FILE);
            }
        }
    }
    if let Some(root) = root {
        if redo {
            // 스크립트 연결이 파일 목록을 바꿨다 — 바뀐 목록으로 시험 글 · 글 부름을 다시 훑는다(타입 이름 언급은 앞에서 이미 적용했다)
            let cx = Scanner { root, files: &files, langs: file_langs(&files), test_file: &test_file, quiet: &quiet, rust_from: &rust_from, names: &names, nfile: &nfile, nline: &nline, nend: &nend, flag: &flag, unique: &unique, defs: &defs, read_by: graph.read_by };
            scanned = cx.run(true, false);
        }
        for (fk, h) in scanned.iter().enumerate() {
            for &(target, src, no) in &h.names {
                see(&mut seen, &mut counted, &files, &nfile, target, Some(src), Some(src), fk as i32, no, HOW_NAME);
            }
        }
        crate::build::lap("index:test-names");
        lap(&tr("시험 글의 이름"));
        apply_text_calls(&scanned, &nfile, &mut calls, &uses);
    }
    crate::build::lap("index:text-calls");
    lap(&tr("글 부름"));
    // 쓰는 곳(꼴 2) — 같은 파일이 이미 부르는 이름이면 더하지 않는다
    let called: FxSet<(i32, usize)> = calls.keys().map(|(a, b)| (nfile[*a], *b)).collect();
    for ((a, b), line) in &uses {
        if !called.contains(&(nfile[*a], *b)) {
            calls.insert((*a, *b), (2, *line));
        }
    }
    let (mut call_in, mut call_out) = (Vec::with_capacity(calls.len()), Vec::with_capacity(calls.len()));
    for ((a, b), (guess, line)) in &calls {
        call_out.push([*a as i32, *b as i32, *line, *guess]);
        // 시험이 부르는 것은 시험 목록에 따로 있다. 불리는 쪽도 시험(시험 도우미)이면 그 목록에 들지 않으므로 여기에 둔다
        if flag[*a] & TEST == 0 || served && flag[*b] & TEST != 0 {
            call_in.push([*b as i32, *a as i32, *line, *guess]);
        }
    }
    call_out.sort();
    let mut tests: Vec<(usize, i64, i32, i32, i32)> = seen.iter().map(|((t, _), (src, fk, line, how))| (*t, *src, *fk, *line, *how)).collect();
    tests.sort_by_key(|e| (e.0, e.4, e.2, e.3));
    // 확실한 선이 하나라도 있는 파일 쌍은 짐작 쪽에 다시 적지 않는다
    guessed.retain(|(fa, fb, _), _| (0..3).all(|k| !pairs.contains_key(&(*fa, *fb, k))));
    let both_ways = |pairs: &FilePairs| {
        let (mut into, mut from): (FileRows, FileRows) = (BTreeMap::new(), BTreeMap::new());
        for ((fa, fb, bucket), got) in pairs {
            into.entry((*fb, *fa)).or_default()[*bucket as usize] += got.len() as i32;
            from.entry((*fa, *fb)).or_default()[*bucket as usize] += got.len() as i32;
        }
        (into, from)
    };
    let (file_in, file_out) = both_ways(&pairs);
    let mut file_test: BTreeMap<(i32, i32), i32> = BTreeMap::new();
    for (t, src, fk) in &counted {
        // 파일 자신의 시험 모듈은 빼고
        if *fk != nfile[*t] && (test_file[*fk as usize] == TEST_FILE || (*src >= 0 && flag[*src as usize] & TEST != 0)) {
            *file_test.entry((nfile[*t], *fk)).or_default() += 1;
        }
    }
    // 시험 도우미를 쓰는 시험 파일 — 도우미를 고치면 돌릴 시험이다
    let both_tests = |a: i32, b: i32| served && a != b && test_file[a as usize] == TEST_FILE && test_file[b as usize] == TEST_FILE;
    for ((fa, fb, _), got) in pairs.iter().filter(|((fa, fb, _), _)| both_tests(*fa, *fb)) {
        *file_test.entry((*fb, *fa)).or_default() += got.len() as i32;
    }
    // 후보로만 보는 시험 파일 — 확실하게 세는 것(file_test)과 겹치지 않게
    let file_maybe: BTreeSet<(i32, i32)> = seen
        .iter()
        .filter(|(key, _)| maybe_tests.contains(key))
        .map(|((t, _), (_, fk, _, _))| (nfile[*t], *fk))
        .chain(guessed.keys().filter(|(fa, fb, _)| both_tests(*fa, *fb)).map(|(fa, fb, _)| (*fb, *fa)))
        .filter(|pair| pair.0 != pair.1 && !file_test.contains_key(pair))
        .collect();
    // 근거(가져오기 · 자리 · 낱말)가 없는 것은 시험으로 세지 않고 '같은 이름을 부른다' 고만 알린다
    loose.retain(|pair| !file_test.contains_key(pair) && !file_maybe.contains(pair));
    let rows3 = |m: &FileRows| m.iter().map(|((a, b), v)| [*a, *b, v[0], v[1], v[2]]).collect::<Vec<_>>();
    let (n, nf) = (names.len(), files.len());
    let mut tables = vec![
        ("call_in", csr(n, call_in)),
        ("call_out", csr(n, call_out)),
        ("test_in", csr(n, tests.iter().map(|e| [e.0 as i32, e.1 as i32, e.2, e.3, e.4]).collect())),
        ("file_in", csr(nf, rows3(&file_in))),
        ("file_out", csr(nf, rows3(&file_out))),
        ("file_test", csr(nf, file_test.iter().map(|((a, b), v)| [*a, *b, *v]).collect())),
    ];
    if served {
        // 어느 정의인지 모르는 부름을 모은 원 ↔ 그 파일에서 이름이 같은 정의들
        let bare_name = |k: usize| names[k].trim_start_matches('.');
        let mut loose_of: FxMap<(i32, &str), usize> = FxMap::default();
        loose_of.extend((0..n).filter(|k| flag[*k] & LOOSE != 0).map(|k| ((nfile[k], bare_name(k)), k)));
        let twins: Vec<[i32; 2]> = (0..n).filter(|k| flag[*k] & SYM != 0 && nline[*k] > 0).filter_map(|k| loose_of.get(&(nfile[k], bare_name(k))).map(|t| [k as i32, *t as i32])).collect();
        let mut back: Vec<[i32; 2]> = twins.iter().map(|[k, t]| [*t, *k]).collect();
        back.sort_by_key(|[t, k]| (*t, nline[*k as usize], *k));
        tables.extend([("loose_of", csr(n, twins)), ("spots_of", csr(n, back))]);
        let (guess_in, guess_out) = both_ways(&guessed);
        let only_maybe = calls.iter().filter(|(k, (how, _))| *how == 1 && weak.contains(k) && !solid.contains(k)).map(|((a, b), _)| [*b as i32, *a as i32]).collect();
        let two = |rows: &BTreeSet<(i32, i32)>| csr(nf, rows.iter().map(|(a, b)| [*a, *b]).collect());
        tables.extend([("guess_in", csr(nf, rows3(&guess_in))), ("guess_out", csr(nf, rows3(&guess_out))), ("call_maybe", csr(n, only_maybe)), ("test_maybe", two(&file_maybe)), ("test_loose", two(&loose)), ("reexport_in", two(&again))]);
    }
    Xref { names, nfile, nline, nend, owner, read_by: graph.read_by.cloned(), flag, files, test_file, tables, quiet }
}

/// 같은 말로 보는 확장자 묶음과, 타입을 아는 읽개 이름(read_by 의 열쇠)
fn family(path: &str) -> Option<(&'static str, &'static str)> {
    let ext = path.rsplit('/').next()?.rsplit_once('.')?.1;
    Some(match ext {
        "c" | "h" | "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" | "m" | "mm" => ("c", ""),
        "cs" => ("cs", ""),
        "java" | "kt" | "kts" | "scala" => ("jvm", ""),
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => ("js", "ts"),
        "go" => ("go", "go"),
        "py" | "pyi" => ("py", "py"),
        "rs" => ("rs", "rs"),
        "php" => ("php", ""),
        "rb" => ("rb", ""),
        "swift" => ("swift", ""),
        "dart" => ("dart", ""),
        _ => return None,
    })
}

/// 주석과 따옴표 글을 뺀 코드 낱말만 차례로 넘긴다(대강 — 글 속 끼워 넣은 식은 보지 않는다).
fn code_words(text: &str, hash_comments: bool, mut word: impl FnMut(&str)) {
    code_words_while(text, hash_comments, |w| {
        word(w);
        true
    });
}

/// code_words — `word` 가 false 를 내면 거기서 그친다
fn code_words_while(text: &str, hash_comments: bool, mut word: impl FnMut(&str) -> bool) {
    let b = text.as_bytes();
    let (mut i, mut start) = (0, None);
    while i < b.len() {
        let c = b[i];
        if c == b'_' || c.is_ascii_alphanumeric() {
            start.get_or_insert(i);
            i += 1;
            continue;
        }
        if let Some(s) = start.take() {
            if !word(&text[s..i]) {
                return;
            }
        }
        let line_comment = if hash_comments { c == b'#' } else { c == b'/' && b.get(i + 1) == Some(&b'/') };
        if line_comment {
            i += b[i..].iter().position(|c| *c == b'\n').unwrap_or(b.len() - i);
        } else if !hash_comments && c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2 + b[i + 2..].windows(2).position(|w| w == b"*/").map_or(b.len() - i - 2, |at| at + 2);
        } else if hash_comments && c == b'%' && matches!(b.get(i + 1), Some(b'w' | b'W' | b'i' | b'I' | b'q' | b'Q')) && matches!(b.get(i + 2), Some(b'[' | b'(' | b'{' | b'<')) {
            // Ruby %w[…] · %i(…) 글 목록
            let close = match b[i + 2] {
                b'[' => b']',
                b'(' => b')',
                b'{' => b'}',
                _ => b'>',
            };
            i += b[i + 3..].iter().position(|d| *d == close).map_or(b.len() - i, |k| k + 4);
        } else if c == b'"' || c == b'\'' || c == b'`' {
            // 같은 줄에서 닫히지 않으면 따옴표 하나만 넘긴다(Rust 수명 'a · 홑따옴표 글자)
            let close = b[i + 1..].iter().enumerate().take_while(|(_, d)| **d != b'\n').scan(false, |escaped, (k, d)| {
                let hit = !*escaped && *d == c;
                *escaped = !*escaped && *d == b'\\';
                Some(hit.then_some(k))
            }).flatten().next();
            i += close.map_or(1, |k| k + 2);
        } else {
            i += 1;
        }
    }
    if let Some(s) = start {
        word(&text[s..]);
    }
}

/// Go 파일이 `package main` 인가 — 주석을 뺀 첫 두 낱말(꾸러미 선언)만 보므로 파일 앞쪽부터 읽어 모자라면 늘린다
fn is_package_main(root: &str, rel: &str) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(Path::new(root).join(rel)) else { return false };
    let (mut buf, mut ask) = (Vec::new(), 2048u64);
    loop {
        let before = buf.len();
        if file.by_ref().take(ask).read_to_end(&mut buf).is_err() {
            return false;
        }
        let whole = ((buf.len() - before) as u64) < ask; // 달라는 만큼 못 채웠으면 파일 끝
        // 다 읽지 못했으면 마지막 줄바꿈까지만 — 낱말이 중간에 잘리지 않게
        let upto = if whole { buf.len() } else { buf.iter().rposition(|c| *c == b'\n').unwrap_or(0) };
        let text = String::from_utf8_lossy(&buf[..upto]);
        let mut head = Vec::with_capacity(2);
        code_words_while(&text, false, |w| {
            head.push(w == if head.is_empty() { "package" } else { "main" });
            head.len() < 2
        });
        if head.len() == 2 || whole {
            return head == [true, true];
        }
        ask *= 4;
    }
}

/// 파일 하나에서 훑어 낸 것 — 맞은 곳은 파일 차례 · 줄 차례로 한 실에서 적용한다
#[derive(Default)]
struct FileHits {
    /// 시험 글에 적힌 찾기 이름 (대상, 담은 함수 또는 -1, 줄)
    names: Vec<(usize, i64, i32)>,
    /// 글 부름 후보 (담은 곳, 대상, 줄) — 이미 이은 쌍 · 앞선 맞음은 적용할 때 거른다
    texts: Vec<(Option<usize>, usize, i32)>,
    /// 타입 이름 언급 (대상 파일, 부른 원, 대상 클래스 원)
    mentions: Vec<(i32, usize, usize)>,
}

/// 파일마다 같은 말(lang_of)
fn file_langs(files: &[String]) -> Vec<Option<&'static str>> {
    files.iter().map(|f| lang_of(f)).collect()
}

/// 이름이 파일 이름과 같은 파일 노드(함수가 아닌 것) — 파일마다 첫 것
fn file_nodes(files: &[String], names: &[String], nfile: &[i32], flag: &[i32]) -> FxMap<i32, usize> {
    let mut out = FxMap::default();
    for (k, name) in names.iter().enumerate() {
        let f = &files[nfile[k] as usize];
        if flag[k] & SYM == 0 && name == f.rsplit('/').next().unwrap_or(f) {
            out.entry(nfile[k]).or_insert(k);
        }
    }
    out
}

/// 그 줄 바로 앞에서 시작한 정의(defs = 첫 줄 차례의 (첫 줄, 원)). 함수를 담은 이름은 그 줄을 정말 담을 때만 — 끝난 뒤의 줄까지 제 것으로 삼으면
/// 앞선 함수에 적히던 줄의 임자가 바뀐다
fn before(defs: &[(i32, usize)], line: i32, flag: &[i32], end: &[i32]) -> Option<usize> {
    let upto = defs.partition_point(|d| d.0 <= line);
    defs[..upto].iter().rev().map(|d| d.1).find(|&k| flag[k] & HELD == 0 || line <= end[k])
}

/// 파일 글 훑기 — 시험 글의 이름(build_map 의 시험 글 훑기) · 글 부름(text_calls) · 타입 이름 언급을 파일 한 번 읽는 데 함께 한다.
/// 파일마다 서로 닿지 않아(이어진 쌍 · 담은 함수가 모두 그 파일의 것) 여러 실로 나누고, 합치는 쪽이 한 실로 돌릴 때와 같은 차례로 적용한다.
struct Scanner<'a> {
    root: &'a str,
    files: &'a [String],
    langs: Vec<Option<&'static str>>,
    test_file: &'a [i32],
    quiet: &'a FxSet<String>,
    rust_from: &'a HashMap<String, usize>,
    names: &'a [String],
    nfile: &'a [i32],
    nline: &'a [i32],
    nend: &'a [i32],
    flag: &'a [i32],
    unique: &'a FxMap<String, usize>,
    defs: &'a HashMap<i32, Vec<(i32, usize)>>,
    read_by: Option<&'a Value>,
}

impl Scanner<'_> {
    /// names_texts = 시험 글의 이름 · 글 부름을 훑을지, mentions = 타입 이름 언급을 훑을지
    fn run(&self, names_texts: bool, mentions: bool) -> Vec<FileHits> {
        let file_node = file_nodes(self.files, self.names, self.nfile, self.flag);
        // 이름 → 클래스 원(둘 이상이면 None — 어느 것인지 모른다)
        let mut classes: FxMap<&str, Option<usize>> = FxMap::default();
        if mentions {
            for (k, name) in self.names.iter().enumerate() {
                if self.flag[k] & CLASS != 0 && name.len() >= 3 {
                    classes.entry(name.as_str()).and_modify(|one| *one = None).or_insert(Some(k));
                }
            }
        }
        per_file(self.files.len(), |fk| {
            let f = &self.files[fk];
            // 시험 글의 이름: 시험 파일은 처음부터, Rust 는 시험 모듈부터
            let name_from = if names_texts { if self.test_file[fk] == TEST_FILE { 1 } else { self.rust_from.get(f).copied().unwrap_or(0) } } else { 0 };
            let text_lang = self.langs[fk].filter(|_| names_texts && self.test_file[fk] == 0 && !self.quiet.contains(f));
            // 타입 이름 언급: 타입을 아는 읽개가 없는 말만
            let mention = mentions
                .then(|| family(f).filter(|_| !self.quiet.contains(f)))
                .flatten()
                .filter(|(_, reader)| !self.read_by.is_some_and(|r| r[*reader] == "exact"))
                .and_then(|(lang, _)| file_node.get(&(fk as i32)).map(|from| (lang, *from)));
            if name_from == 0 && text_lang.is_none() && mention.is_none() {
                return FileHits::default();
            }
            let Some(body) = read_text(self.root, f) else { return FileHits::default() };
            let mut out = FileHits::default();
            let here = self.defs.get(&(fk as i32)).map_or(&[][..], Vec::as_slice);
            if name_from > 0 || text_lang.is_some() {
                let lines = splitlines(&body);
                if name_from > 0 {
                    for (no, line) in lines.iter().enumerate().skip(name_from - 1) {
                        let no = no as i32 + 1;
                        for (from, to) in name_tokens(line) {
                            let tok = &line[from..to];
                            // 하이픈 낱말은 통째와 조각 모두
                            let pieces = if tok.contains('-') { Some(tok.split('-')) } else { None };
                            for word in std::iter::once(tok).chain(pieces.into_iter().flatten()) {
                                // 찾기 이름(unique 의 열쇠)은 네 글자 이상이다
                                if word.len() < 4 {
                                    continue;
                                }
                                let Some(&target) = self.unique.get(word) else { continue };
                                if self.nfile[target] == fk as i32 && self.nline[target] == no {
                                    continue;
                                }
                                if !written(line, from, to, self.names[target].starts_with('.'), self.langs[self.nfile[target] as usize] == self.langs[fk]) {
                                    continue;
                                }
                                let src = before(here, no, self.flag, self.nend).map_or(-1, |k| k as i64);
                                out.names.push((target, src, no));
                            }
                        }
                    }
                }
                if let Some(lang) = text_lang {
                    let end = self.rust_from.get(f).map_or(lines.len(), |s| s - 1);
                    let holder_fallback = file_node.get(&(fk as i32)).copied();
                    // 같은 (담은 곳, 대상)의 뒤쪽 맞음은 앞쪽이 걸러졌으면 함께 걸러지고 받아들여졌으면 막히므로 처음 것만 남긴다
                    let mut once: FxSet<(Option<usize>, usize)> = FxSet::default();
                    for (i, line) in lines.iter().take(end).enumerate() {
                        let no = i as i32 + 1;
                        for (from, to) in name_tokens(line) {
                            // 찾기 이름(unique 의 열쇠)은 네 글자 이상이다
                            if to - from < 4 {
                                continue;
                            }
                            let Some(&target) = self.unique.get(&line[from..to]) else { continue };
                            if self.nfile[target] == fk as i32 || self.langs[self.nfile[target] as usize] != Some(lang) {
                                continue;
                            }
                            let ok = if lang == "sh" { sh_cmd_at().is_some_and(|r| r.is_match(&line[..from])) } else { written(line, from, to, self.names[target].starts_with('.'), true) };
                            if !ok {
                                continue;
                            }
                            let a = before(here, no, self.flag, self.nend).or(holder_fallback);
                            if once.insert((a, target)) {
                                out.texts.push((a, target, no));
                            }
                        }
                    }
                }
            }
            if let Some((lang, from)) = mention {
                code_words(&body, matches!(lang, "py" | "rb"), |w| {
                    // 클래스 이름은 세 글자 이상이다
                    if w.len() < 3 {
                        return;
                    }
                    let Some(Some(to)) = classes.get(w) else { return };
                    let tf = self.nfile[*to];
                    if tf != fk as i32 && family(&self.files[tf as usize]).is_some_and(|x| x.0 == lang) {
                        out.mentions.push((tf, from, *to));
                    }
                });
            }
            out
        })
    }
}

/// 글 부름(꼴 1) — 그래프에 선이 없는 부름을 시험 아닌 같은 말 파일의 글에서 찾아 calls 에 더한다(build_map.text_calls).
/// 훑은 후보에서 이미 이은 쌍(선 · 쓰임) · 같은 파일에서 앞서 받은 대상 · 이미 있는 부름을 거른다.
fn apply_text_calls(hits: &[FileHits], nfile: &[i32], calls: &mut Calls, uses: &Uses) {
    let linked: FxSet<(i32, usize)> = calls.keys().map(|(a, b)| (nfile[*a], *b)).chain(uses.keys().map(|(a, b)| (nfile[*a], *b))).collect();
    // 받은 것은 모든 파일을 본 뒤에 한꺼번에 더한다 — 파일 사이 `calls` 는 서로 닿지 않지만 훑을 때 보던 것과 같게 둔다
    let mut got: Vec<(usize, usize, i32)> = Vec::new();
    for (fk, h) in hits.iter().enumerate() {
        // 이 파일에서 이미 이은 대상
        let mut mine: FxSet<usize> = FxSet::default();
        for &(a, target, no) in &h.texts {
            if linked.contains(&(fk as i32, target)) || mine.contains(&target) {
                continue;
            }
            if let Some(a) = a.filter(|a| !calls.contains_key(&(*a, target))) {
                got.push((a, target, no));
                mine.insert(target);
            }
        }
    }
    for (a, target, no) in got {
        calls.insert((a, target), (1, no));
    }
}

/// 숫자 목록 → 캐시 꼴 {"i32": base64(작은 끝 4바이트씩)}.
fn pack(values: impl IntoIterator<Item = i64>) -> Value {
    use base64::Engine;
    let bytes: Vec<u8> = values.into_iter().flat_map(|v| (v as i32).to_le_bytes()).collect();
    json!({"i32": base64::engine::general_purpose::STANDARD.encode(bytes)})
}

/// <캐시 폴더>/<저장소>/graph-out/graph.json → 색인 캐시 JSON(build_xref + 스크립트 연결 + 자료 계약).
pub fn build_index(graphs: &Path, repo: &str, conf: &Value, key: &str) -> Result<Value, String> {
    let out_dir = graphs.join(repo).join("graph-out");
    let root = std::fs::read_to_string(out_dir.join(".graph_root")).ok().map(|s| s.trim().to_string());
    let clock = std::time::Instant::now();
    let graph = load_graph(&out_dir.join("graph.json"))?;
    if std::env::var_os("CODE_LANES_TIMING").is_some() {
        eprintln!("{}", trf("그래프 읽기 {}초", &[&format!("{:.1}", clock.elapsed().as_secs_f64())]));
    }
    index_from_graph(Body::File(graph), root, conf, key)
}

/// 메모리에 있는 graph.json 본문(Value)으로 색인 캐시 JSON 을 만든다 — graph.json 을 쓰는 동안 함께 만들 때(열쇠는 나중에 채운다: key 칸은 "").
/// 파일을 다시 읽어 푼 것과 같은 Graph 가 나온다(쓴 글을 다시 읽으면 같은 Value 다).
pub fn build_index_from(graphs: &Path, repo: &str, conf: &Value, graph: &Value, key: &str) -> Result<Value, String> {
    let out_dir = graphs.join(repo).join("graph-out");
    let root = std::fs::read_to_string(out_dir.join(".graph_root")).ok().map(|s| s.trim().to_string());
    index_from_graph(Body::Memory(graph), root, conf, key)
}

/// 글로 쥔 그래프(`textgraph::TextGraph`)로 색인 캐시 JSON 을 만든다 — 파일에서 읽는 것과 같은 길(색인이 쓰는 칸만 쥐는 `GraphData`)이고,
/// 파일 대신 메모리의 글 덩어리를 여러 실이 나눠 읽는다. 쓴 graph.json 과 같은 글이라 파일에서 만든 색인과 같다.
/// 칸 꼴이 걸리는 그래프(`load_graph` 가 본문 전체로 다시 읽는 것)는 Err — 부르는 쪽이 파일에서 만들게 둔다.
pub fn build_index_text(graphs: &Path, repo: &str, conf: &Value, graph: &crate::textgraph::TextGraph, key: &str) -> Result<Value, String> {
    let out_dir = graphs.join(repo).join("graph-out");
    let root = std::fs::read_to_string(out_dir.join(".graph_root")).ok().map(|s| s.trim().to_string());
    let kept = |x: &Value| Some(x.clone()).filter(|x| !x.is_null());
    let fields = Fields {
        nodes: graph.par_map("nodes", |b| serde_json::from_slice::<Vec<Obj<NodeData>>>(b).map_err(|e| e.to_string()))?,
        links: graph.par_map("links", |b| serde_json::from_slice::<Vec<Obj<LinkData>>>(b).map_err(|e| e.to_string()))?,
        local_links: graph.par_map("local_links", |b| serde_json::from_slice::<Vec<Obj<LinkData>>>(b).map_err(|e| e.to_string()))?,
        read_by: graph.value("read_by").and_then(kept),
        server_build: match graph.value("server_build") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err("graph.json: server_build is not a boolean".into()),
        },
        use_links: graph.par_map("use_links", |b| serde_json::from_slice::<Vec<Obj<LinkData>>>(b).map_err(|e| e.to_string()))?,
    };
    index_from_graph(Body::File(GraphFile::Slim(GraphData(fields))), root, conf, key)
}

/// 색인을 만들 그래프의 출처 — 파일에서 읽은 것(만든 뒤 놓는다) · 이미 메모리에 있는 본문(빌려 쓴다)
enum Body<'a> {
    File(GraphFile),
    Memory(&'a Value),
}

/// 그래프 본문으로 색인을 만든다 — 본문을 가진 쪽(파일에서 읽은 것)은 계약을 만들기 전에 놓는다(최고 메모리가 그래프 몫만큼 늘지 않게)
fn index_from_graph(body: Body<'_>, root: Option<String>, conf: &Value, key: &str) -> Result<Value, String> {
    let scripts = conf["scripts"].clone();
    let scan = |files: &[String], is_test: &dyn Fn(&str) -> bool| crate::shlinks::scan(root.as_deref(), files, &scripts, is_test);
    let (x, served) = {
        let graph = match &body {
            Body::File(file) => file.graph(),
            Body::Memory(value) => Graph::from_value(value),
        }
        .map_err(|e| format!("graph: {e}"))?;
        crate::build::lap("index:graph");
        (build(&graph, conf, root.as_deref(), &scan), graph.server_build)
    };
    drop(body);
    crate::build::lap("index:xref");
    // 자료 계약 — 시험 파일(관례 · flow.skip_re)과 Rust 파일 안 시험 모듈은 뺀다(build_map.build_contracts)
    let skip = crate::rules::Skip::of(&conf["flow"]);
    let is_test = |f: &str| is_test_file(f) || (served && more_test_file(f, || root.as_deref().and_then(|r| read_text(r, f)))) || skip.hit(f);
    let rust_from: HashMap<String, usize> = match root.as_deref() {
        Some(r) if !conf["contracts"].is_null() => x.files.iter().filter(|f| f.ends_with(".rs") && !is_test(f)).filter_map(|f| Some((f.clone(), Some(rust_test_start(r, f)).filter(|s| *s > 0)?))).collect(),
        _ => HashMap::new(),
    };
    let readable: Vec<String> = x.files.iter().filter(|f| !x.quiet.contains(*f)).cloned().collect();
    let found = crate::contracts::build(root.as_deref(), &readable, &conf["contracts"], &is_test, &rust_from);
    crate::build::lap("index:contracts");
    Ok(index_json(&x, conf, found, key))
}

/// 자료 계약의 숫자 칸을 캐시 꼴로 묶는다.
fn pack_contracts(c: Value) -> Value {
    let Value::Object(mut c) = c else { return c };
    for name in ["site_file", "site_line", "site_key", "site_role", "site_lang", "site_how", "link_w", "link_r", "link_shared"] {
        let ints: Vec<i64> = c.get(name).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_i64).collect();
        c.insert(name.into(), pack(ints));
    }
    Value::Object(c)
}

/// 색인 캐시 JSON. contracts = 자료 계약(없으면 null).
pub fn index_json(x: &Xref, conf: &Value, contracts: Value, key: &str) -> Value {
    let i = |v: &[i32]| pack(v.iter().map(|x| *x as i64));
    let mut out = serde_json::Map::new();
    out.insert("names".into(), json!(x.names));
    out.insert("file".into(), i(&x.nfile));
    out.insert("line".into(), i(&x.nline));
    out.insert("flag".into(), i(&x.flag));
    // 끝 줄 · 담는 곳 · 읽은 방식은 새 방식의 graph.json 에만 있다 — 없으면 열쇠도 안 넣어 옛 색인 바이트가 그대로다
    if x.nend.iter().any(|e| *e != 0) {
        out.insert("end".into(), i(&x.nend));
    }
    if x.owner.iter().any(|o| !o.is_empty()) {
        out.insert("owner".into(), json!(x.owner));
    }
    if let Some(read_by) = &x.read_by {
        out.insert("read_by".into(), read_by.clone());
    }
    out.insert("files".into(), json!(x.files));
    out.insert("test_file".into(), i(&x.test_file));
    for (name, table) in &x.tables {
        out.insert((*name).into(), table.clone());
    }
    out.insert("contracts".into(), pack_contracts(contracts));
    out.insert("impact".into(), conf["impact"].clone());
    out.insert("key".into(), json!(key));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험 저장소 한 벌을 폴더에 쓰고 색인 입력(graph.json)을 만든다. nodes = (id, 이름표, 줄), links = (부른 쪽, 대상, 종류, 줄, 짐작).
    fn put_fixture(tag: &str, sources: &[(&str, &str)], nodes: &[(&str, &str, u32)], links: &[(&str, &str, &str, u32, bool)]) -> (std::path::PathBuf, Value) {
        let d = crate::gate::testkit::temp(tag);
        for (f, t) in sources {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), t).unwrap();
        }
        let file_of = |id: &str| id.split('#').next().unwrap().to_string();
        let nodes: Vec<Value> = nodes
            .iter()
            .map(|(id, label, line)| {
                let mut n = json!({"id": id, "label": label, "source_file": file_of(id)});
                if *line > 0 {
                    n["source_location"] = json!(format!("L{line}"));
                    n["_callable"] = json!(true);
                }
                n
            })
            .collect();
        let links: Vec<Value> = links
            .iter()
            .map(|(a, b, rel, line, guess)| json!({"source": a, "target": b, "relation": rel, "confidence": if *guess { "INFERRED" } else { "EXTRACTED" }, "source_location": format!("L{line}")}))
            .collect();
        (d, json!({"nodes": nodes, "links": links}))
    }

    fn index_of(dir: &Path, graph: &Value) -> Value {
        let body: Value = graph.clone();
        let graph = Graph::from_value(&body).unwrap();
        let root = dir.to_str().unwrap();
        let x = build(&graph, &json!({}), Some(root), &|_, _| None);
        index_json(&x, &json!({}), Value::Null, "k")
    }

    /// 끝 줄(`_end`)이 없는 그래프(옛 방식)의 색인은 바이트까지 그대로여야 한다 — 담은 함수로 바꾸는 일이 여기에 새면 안 된다.
    #[test]
    fn index_bytes_unchanged_without_ends() {
        use sha2::{Digest, Sha256};
        let (d, graph) = put_fixture(
            "xref-old",
            &[
                ("app/main.py", "def run():\n    load()\n    save_all(1)\n\ndef load():\n    pass\n"),
                ("app/store.py", "def save_all(x):\n    pass\n\ndef drop_table():\n    pass\n"),
                ("tests/test_store.py", "def test_save():\n    save_all(2)\n    drop_table()\n"),
                ("src/lib.rs", "fn top_level() {}\n\n#[cfg(test)]\nmod tests {\n    fn check_it() {\n        helper_name();\n    }\n}\n"),
                ("src/other.rs", "pub fn helper_name() {}\n"),
            ],
            &[
                ("app/main.py", "main.py", 0),
                ("app/main.py#run#1", "run()", 1),
                ("app/main.py#load#5", "load()", 5),
                ("app/store.py", "store.py", 0),
                ("app/store.py#save_all#1", "save_all()", 1),
                ("app/store.py#drop_table#4", "drop_table()", 4),
                ("tests/test_store.py", "test_store.py", 0),
                ("tests/test_store.py#test_save#1", "test_save()", 1),
                ("src/lib.rs", "lib.rs", 0),
                ("src/lib.rs#top_level#1", "top_level()", 1),
                ("src/lib.rs#check_it#5", "check_it()", 5),
                ("src/other.rs", "other.rs", 0),
                ("src/other.rs#helper_name#1", "helper_name()", 1),
            ],
            &[
                ("app/main.py", "app/store.py#save_all#1", "calls", 3, false),
                ("app/main.py", "app/store.py", "imports_from", 1, false),
                ("app/main.py", "app/store.py#drop_table#4", "references", 2, false),
                ("app/main.py", "app/store.py#drop_table#4", "calls", 2, true),
                ("tests/test_store.py", "app/store.py#save_all#1", "calls", 2, false),
                ("src/lib.rs", "src/other.rs#helper_name#1", "calls", 6, false),
            ],
        );
        let got = format!("{:x}", Sha256::digest(index_of(&d, &graph).to_string().as_bytes()));
        assert_eq!(got, "790cd7be5f55c8c91f7c2d1f04537a9367cbd1c6c6f3b896ce6f5fa41406175e");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 후보 · 짐작 · 펼친 선과 `_test.cc` 가 든 작은 저장소. links = (부른 쪽, 대상, 등급, 이은 방식)
    fn guessy(tag: &str) -> (std::path::PathBuf, Value) {
        let sources = [
            ("app/a.cc", "void run() {\n  save();\n  load();\n  emit();\n  size();\n}\n"),
            ("app/b.cc", "void save() {}\nvoid load() {}\n"),
            ("app/c.cc", "void load() {}\nvoid emit() {}\nvoid size() {}\n"),
            ("cmd/x/main.go", "package main\n\nfunc main() {\n\tw.Write()\n}\n"),
            ("cmd/y/diag.go", "package main\n\nfunc (w W) Write() {}\n"),
            ("lib/w.go", "package lib\n\nfunc (w L) Write() {}\n"),
            ("app/b_test.cc", "void t() {\n  save();\n}\n"),
        ];
        let (d, _) = put_fixture(tag, &sources, &[], &[]);
        let node = |id: &str| {
            let (file, name) = id.split_once('#').map_or((id, None), |(f, n)| (f, Some(n)));
            match name {
                Some(name) => json!({"id": id, "label": format!("{name}()"), "source_file": file, "source_location": "L1", "_callable": true}),
                None => json!({"id": id, "label": file.rsplit('/').next().unwrap(), "source_file": file}),
            }
        };
        let ids = ["app/a.cc", "app/a.cc#run", "app/b.cc", "app/b.cc#save", "app/b.cc#load", "app/c.cc", "app/c.cc#load", "app/c.cc#emit", "app/c.cc#size", "cmd/x/main.go", "cmd/y/diag.go", "cmd/y/diag.go#Write", "lib/w.go", "lib/w.go#Write", "app/b_test.cc"];
        let link = |a: &str, b: &str, grade: &str, how: &str| {
            let mut l = json!({"source": a, "target": b, "relation": "calls", "confidence": grade, "source_location": "L2"});
            if !how.is_empty() {
                l["strategy"] = json!(how);
            }
            l
        };
        let links = json!([
            link("app/a.cc", "app/b.cc#save", "AMBIGUOUS", "ambiguous"),
            link("app/a.cc", "app/b.cc#load", "INFERRED", "typed-var"),
            link("app/a.cc", "app/c.cc#emit", "INFERRED", "unique-method"),
            link("app/a.cc", "app/c.cc#size", "AMBIGUOUS", "ambiguous"),
            link("cmd/x/main.go", "cmd/y/diag.go#Write", "EXTRACTED", "dispatch"),
            link("cmd/x/main.go", "lib/w.go#Write", "EXTRACTED", "dispatch"),
            link("app/b_test.cc", "app/b.cc#save", "EXTRACTED", ""),
        ]);
        (d, json!({"nodes": ids.map(node), "links": links}))
    }

    /// 새 띄우기 표시(server_build)가 없는 그래프는 후보 · 짐작 · 펼친 선 · `_test.cc` 가 있어도 색인 바이트가 그대로여야 한다.
    #[test]
    fn old_mode_index_bytes_unchanged_with_guesses() {
        use sha2::{Digest, Sha256};
        let (d, graph) = guessy("xref-old-guessy");
        let got = format!("{:x}", Sha256::digest(index_of(&d, &graph).to_string().as_bytes()));
        assert_eq!(got, "9a7087f3f2c0f9f7799d4ce85324c70a84f9f62cc33e82735aa49fe853855e90");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 새 띄우기(server_build)의 색인 — 그래프에 extra 열쇠를 더해 만든다
    fn served(tag: &str, extra: &[(&str, Value)]) -> (std::path::PathBuf, Xref) {
        let (d, mut graph) = guessy(tag);
        // 새 띄우기는 이름만으로 시험이라 하지 않는다 — 시험 틀을 끝 줄에 더한다(줄 번호 · 옛 방식 바이트 시험은 그대로)
        let test = d.join("app/b_test.cc");
        std::fs::write(&test, std::fs::read_to_string(&test).unwrap() + "#include <gtest/gtest.h>\n").unwrap();
        graph["server_build"] = json!(true);
        for (key, value) in extra {
            graph[*key] = value.clone();
        }
        let body: Value = graph;
        let graph = Graph::from_value(&body).unwrap();
        let x = build(&graph, &json!({}), Some(d.to_str().unwrap()), &|_, _| None);
        (d, x)
    }

    /// 파일 번호
    fn fnum(x: &Xref, rel: &str) -> i32 {
        x.files.iter().position(|f| f == rel).unwrap_or_else(|| panic!("{rel} 없음")) as i32
    }

    /// 파일 사이 선의 상대 파일(표에 없으면 빈 목록)
    fn peers(x: &Xref, table: &str, rel: &str) -> Vec<i32> {
        row(x, table, fnum(x, rel) as usize).into_iter().map(|r| r[0]).collect()
    }

    #[test]
    fn server_build_shows_candidates_as_guesses() {
        let (d, x) = served("xref-served-cand", &[]);
        let a = at(&x, "app/a.cc");
        // 후보 선(AMBIGUOUS)은 '?' 이고 버리지 않는다
        assert_eq!(callers(&x, "app/b.cc#save"), [(a, 2, 1)]);
        assert_eq!(callers(&x, "app/c.cc#size"), [(a, 2, 1)]);
        // 후보만으로 이은 부름은 따로 적는다(많이 불리는 함수에서 뺀다) — (부른 곳, 부른 쪽)
        let pair = |id: &str| [at(&x, id) as i32, a as i32];
        let maybe: Vec<[i32; 2]> = (0..x.names.len()).flat_map(|k| row(&x, "call_maybe", k).into_iter().map(move |r| [k as i32, r[0]])).collect();
        assert_eq!(maybe, [pair("app/b.cc#save"), pair("app/c.cc#size")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn server_build_keeps_calls_the_reader_pinned() {
        let (d, x) = served("xref-served-pin", &[]);
        let a = at(&x, "app/a.cc");
        // load 는 두 파일에 있다 — 타입을 아는 변수로 푼 선은 그래도 남긴다
        assert_eq!(callers(&x, "app/b.cc#load"), [(a, 2, 1)]);
        assert!(callers(&x, "app/c.cc#load").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn server_build_counts_only_certain_file_uses() {
        let (d, x) = served("xref-served-pairs", &[]);
        let (a, t) = (fnum(&x, "app/a.cc"), fnum(&x, "app/b_test.cc"));
        // 확실한 것(시험 파일의 부름)만 — 짐작은 따로, 후보는 아예 안 센다
        assert_eq!(peers(&x, "file_in", "app/b.cc"), [t]);
        assert_eq!(peers(&x, "guess_in", "app/b.cc"), [a]);
        assert!(peers(&x, "file_in", "app/c.cc").is_empty());
        assert_eq!(peers(&x, "guess_in", "app/c.cc"), [a]);
        assert_eq!(peers(&x, "guess_out", "app/a.cc"), [fnum(&x, "app/b.cc"), fnum(&x, "app/c.cc")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn server_build_drops_dispatch_between_main_packages() {
        let (d, x) = served("xref-served-main", &[]);
        let main = at(&x, "cmd/x/main.go");
        // package main 끼리는 부를 수 없다. 라이브러리 구현은 '?'
        assert!(callers(&x, "cmd/y/diag.go#Write").is_empty());
        assert_eq!(callers(&x, "lib/w.go#Write"), [(main, 2, 1)]);
        assert!(peers(&x, "guess_in", "cmd/y/diag.go").is_empty() && peers(&x, "file_in", "cmd/y/diag.go").is_empty());
        assert_eq!(peers(&x, "guess_in", "lib/w.go"), [fnum(&x, "cmd/x/main.go")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 문서 주석 안의 `package main` 은 꾸러미 선언이 아니다
    #[test]
    fn server_build_reads_the_package_line_not_a_comment() {
        let sources = [("cmd/x/main.go", "package main\n\nfunc main() {\n\tw.Put()\n}\n"), ("lib/w.go", "/*\nExample:\n\npackage main\n*/\npackage lib\n\nfunc (w L) Put() {}\n")];
        let (d, _) = put_fixture("xref-served-doc", &sources, &[], &[]);
        let graph = json!({"server_build": true,
            "nodes": [{"id": "cmd/x/main.go", "label": "main.go", "source_file": "cmd/x/main.go"}, {"id": "lib/w.go", "label": "w.go", "source_file": "lib/w.go"},
                      {"id": "lib/w.go#Put", "label": "Put()", "source_file": "lib/w.go", "source_location": "L8", "_callable": true}],
            "links": [{"source": "cmd/x/main.go", "target": "lib/w.go#Put", "relation": "calls", "confidence": "EXTRACTED", "strategy": "dispatch", "source_location": "L4"}]});
        let body: Value = graph;
        let graph = Graph::from_value(&body).unwrap();
        let x = build(&graph, &json!({}), Some(d.to_str().unwrap()), &|_, _| None);
        assert_eq!(callers(&x, "lib/w.go#Put"), [(at(&x, "cmd/x/main.go"), 4, 1)]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn server_build_reads_c_family_test_files() {
        let (d, x) = served("xref-served-cctest", &[]);
        assert_eq!(x.test_file[fnum(&x, "app/b_test.cc") as usize], 1);
        assert!(!callers(&x, "app/b.cc#save").iter().any(|c| c.0 == at(&x, "app/b_test.cc")));
        assert_eq!(row(&x, "test_in", at(&x, "app/b.cc#save")).len(), 1);
        let (gtest, helper) = ("#include <gtest/gtest.h>\n", "require 'spec_helper'\n");
        for (file, body, test) in [("a/x_unittest.cc", gtest, true), ("a/x_test.c", "#include <zephyr/ztest.h>\n", true), ("s/a_spec.rb", helper, true), ("s/a_test.rb", helper, true), ("P/FooTests.cs", "", true),
            ("a/contest.cc", gtest, false), ("a/Latest.cs", "using Xunit;\n", false), ("a/attest.rb", helper, false), ("a/x_test.c", "#include \"ll_test.h\"\n", false), ("s/a_spec.rb", "require 'yaml'\n", false)] {
            assert_eq!(more_test_file(file, || Some(body.to_string())), test, "{file} {body}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 후보로만 쓰이는 파일을 "아무도 안 씀" 으로 만들지 않는다 — 확실한 수에는 안 들고 짐작 쌍 · '볼 수도 있는 시험' 에 남는다
    #[test]
    fn server_build_keeps_candidate_only_users_as_guesses() {
        let sources = [("lib/store.py", "def save():\n    pass\n"), ("app/user.py", "def use_it():\n    x.save()\n"), ("tests/test_user.py", "# store\ndef test_use():\n    x.save()\n")];
        let (d, _) = put_fixture("xref-served-candonly", &sources, &[], &[]);
        let node = |id: &str, name: &str| json!({"id": id, "label": name, "source_file": id.split('#').next().unwrap(), "source_location": "L1", "_callable": name.ends_with("()")});
        let link = |a: &str| json!({"source": a, "target": "lib/store.py#save", "relation": "calls", "confidence": "AMBIGUOUS", "strategy": "ambiguous", "source_location": "L2"});
        let graph = json!({"server_build": true, "links": [link("app/user.py#use_it"), link("tests/test_user.py#test_use")], "nodes": [
            node("lib/store.py", "store.py"), node("lib/store.py#save", "save()"), node("app/user.py", "user.py"), node("app/user.py#use_it", "use_it()"),
            node("tests/test_user.py", "test_user.py"), node("tests/test_user.py#test_use", "test_use()")]});
        let body: Value = graph;
        let graph = Graph::from_value(&body).unwrap();
        let x = build(&graph, &json!({}), Some(d.to_str().unwrap()), &|_, _| None);
        let (user, test) = (fnum(&x, "app/user.py"), fnum(&x, "tests/test_user.py"));
        assert!(peers(&x, "file_in", "lib/store.py").is_empty() && peers(&x, "file_test", "lib/store.py").is_empty());
        assert_eq!(peers(&x, "guess_in", "lib/store.py"), [user, test]);
        assert_eq!(peers(&x, "test_maybe", "lib/store.py"), [test]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 이름이 시험 같기만 한 본체 코드의 부름은 callers 에 남고, 시험 폴더나 그 언어 시험 틀이 있는 진짜 시험만 시험이 된다
    #[test]
    fn server_build_needs_a_second_sign_before_calling_a_file_a_test() {
        // 본체 — 이름만 시험 같다
        let code = [
            ("app/models/ci/unit_test.rb", "module Ci\n  class UnitTest < Ci::ApplicationRecord\n  end\nend\n"),
            ("lib/api/hooks/trigger_test.rb", "module API\n  class TriggerTest < ::Grape::API\n    params do\n      requires :hook_id\n    end\n  end\nend\n"),
            ("scripts/generate_accessibility_spec.rb", "require 'yaml'\nrequire 'erb'\n"),
            ("subsys/lll/lll_test.c", "#include <soc.h>\n#include \"ll_test.h\"\nint lll_test_tx(void) { return 0; }\n"),
            ("app/Models/LabTest.php", "<?php\nuse Illuminate\\Database\\Eloquent\\Model;\nclass LabTest extends Model {}\n"),
            ("src/ABTest/Bucket.kt", "class Bucket\n"),
            ("src/ABTest/ABTest.java", "public class ABTest {}\n"),
            ("src/ABTest/pick.ts", "export const pick = 1;\n"),
            ("net/SpeedTest.kt", "import java.net.URL\nclass SpeedTest(val url: URL)\n"),
            ("net/CaseTest.kt", "class CaseTest(val case: TestCase)\n"),
            ("App/ABTests.swift", "import Foundation\nenum ABTests {}\n"),
        ];
        // 진짜 시험 — 시험 틀을 가져오거나, 시험 폴더에 있거나, 그 도구만 쓰는 이름이다
        let tests = [
            ("db/db_test.cc", "#include \"db/db_impl.h\"\n#include \"gtest/gtest.h\"\n"),
            ("db/c_test.c", "#include \"leveldb/c.h\"\nint main(int argc, char** argv) { return 0; }\n"),
            ("drv/x_unittest.cc", "TEST(Suite, Name) {}\n"),
            ("lib/unit_test.rb", "# frozen_string_literal: true\nrequire 'test_helper'\n"),
            ("lib/x_spec.rb", "require_relative '../spec_helper'\n"),
            ("test/models/user_test.rb", "class UserTest\nend\n"),
            ("spec/models/user_spec.rb", "describe User do\nend\n"),
            ("net/PingTest.kt", "import kotlin.test.Test\nclass PingTest\n"),
            ("lib/p/FooTest.java", "import static org.junit.Assert.assertEquals;\npublic class FooTest {}\n"),
            ("app/Lab2Test.php", "<?php\nuse PHPUnit\\Framework\\TestCase;\nclass Lab2Test extends TestCase {}\n"),
            ("src/jvmTest/kotlin/p/Util.kt", "class Util\n"),
            ("src/UnitTest/helper.cpp", "int help() { return 0; }\n"),
            ("LAPACKE/testing/lapacke_test.c", "#include <lapacke.h>\n"),
            ("p/FooTests.cs", "class FooTests {}\n"),
            ("Tests/FooTests.swift", "class FooTests {}\n"),
            ("App/BarTests.swift", "@testable import App\nimport XCTest\n"),
            ("App/BazTests.m", "#import <XCTest/XCTest.h>\n"),
            ("AppTests/QuxTests.m", "@implementation QuxTests\n@end\n"),
        ];
        let mut sources = vec![("lib/store.py", "def save():\n    pass\n")];
        sources.extend(code.iter().chain(&tests).copied());
        let (d, _) = put_fixture("xref-served-sign", &sources, &[], &[]);
        let file = |f: &str| json!({"id": f, "label": f.rsplit('/').next().unwrap(), "source_file": f});
        let mut nodes = vec![file("lib/store.py"), json!({"id": "lib/store.py#save", "label": "save()", "source_file": "lib/store.py", "source_location": "L1", "_callable": true})];
        let mut links = Vec::new();
        for (f, _) in sources.iter().skip(1) {
            nodes.push(file(f));
            links.push(json!({"source": f, "target": "lib/store.py#save", "relation": "calls", "confidence": "EXTRACTED", "strategy": "import", "source_location": "L1"}));
        }
        let body: Value = json!({"server_build": true, "nodes": nodes, "links": links});
        let graph = Graph::from_value(&body).unwrap();
        let x = build(&graph, &json!({}), Some(d.to_str().unwrap()), &|_, _| None);
        let flagged = |list: &[(&str, &str)]| list.iter().filter(|(f, _)| x.test_file[fnum(&x, f) as usize] != 0).map(|(f, _)| f.to_string()).collect::<Vec<_>>();
        assert_eq!(flagged(&code), Vec::<String>::new(), "본체를 시험으로 셌다");
        assert_eq!(flagged(&tests), tests.map(|(f, _)| f.to_string()), "진짜 시험이 빠졌다");
        let mut got: Vec<i32> = callers(&x, "lib/store.py#save").iter().map(|c| x.nfile[c.0]).collect();
        let mut want: Vec<i32> = code.iter().map(|(f, _)| fnum(&x, f)).collect();
        got.sort();
        want.sort();
        assert_eq!(got, want);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 다른 언어의 시험 자리 — Gradle 소스 묶음 · SwiftPM · .NET 시험 프로젝트 · 파일 이름 관례. 본체(src/main) 와 *Spec(데이터 클래스 이름)은 아니다
    #[test]
    fn server_build_reads_other_test_layouts() {
        let yes = [
            "kotlinpoet/src/jvmTest/kotlin/p/NameAllocatorTest.kt", "a/src/commonTest/kotlin/p/Util.kt", "a/src/androidTest/java/p/X.java", "src/testFixtures/java/p/Make.java",
            "lib/p/FooTest.java", "lib/p/FooTests.kt", "p/FooTestCase.java", "src/FooTest.cs", "src/FooTest.php", "Tests/AFTest.m", "Tests/Helper.swift", "src/Foo.Tests/Args.fs",
            "lib/a_test.dart", "lib/a_test.exs", "src/a_test.clj", "lua/a_spec.lua", "entry/src/ohosTest/ets/test/A.test.ets",
        ];
        let no = [
            "circe/src/main/scala/io/CodecTests.scala", "a/src/main/java/p/FooTest.java", "a/src/main/kotlin/p/TypeSpec.kt", "p/FileSpec.kt", "p/Latest.java", "p/Contest.kt",
            "a/src/latest/A.kt", "a/protest/A.swift", "app/Attest.cs", "docs/greatest/a.lua", "src/ABTest/pick.ts",
        ];
        // 이름만으로 모자란 것은 내용의 시험 틀로 — 나머지는 내용을 안 봐도 같다
        let body = |file: &str| {
            Some(match file.rsplit_once('.').unwrap().1 {
                "java" | "kt" => "import org.junit.jupiter.api.Test;\n",
                "cs" => "using NUnit.Framework;\n",
                "php" => "class FooTest extends TestCase {}\n",
                _ => "",
            }
            .to_string())
        };
        for file in yes {
            assert!(more_test_file(file, || body(file)), "{file}");
        }
        for file in no {
            assert!(!more_test_file(file, || body(file)), "{file}");
        }
        // 언어마다의 둘째 신호 — 이름은 같고 내용만 다르다. 읽지 못하면(None) 시험이 아니다
        for (file, sign) in [
            ("a/x_test.cpp", "  #  include \"testing/gtest/include/gtest/gtest.h\""), ("a/x_test.cc", "#include <boost/test/unit_test.hpp>"), ("a/x_test.c", "int\nmain(void)"),
            ("a/x_test.rb", "require \"minitest/autorun\""), ("a/x_spec.rb", "RSpec.describe Foo do"), ("a/x_test.rb", "class XTest < ActiveSupport::TestCase"),
            ("a/XTest.java", "public class XTest extends BaseTestCase {"), ("a/XTest.kt", "class XTest : BaseTestCase() {"), ("a/XTest.scala", "import org.scalatest.funsuite.AnyFunSuite"),
            ("a/XTests.swift", "final class XTests: XCTestCase {"), ("a/XTests.swift", "import Testing"), ("a/XTests.m", "@interface XTests : XCTestCase"), ("a/XTest.mm", "#include \"gtest/gtest.h\""),
            ("a/XTest.cs", "    [Fact]\n"), ("a/XTest.php", "use Tests\\TestCase;"), ("a/XTest.groovy", "import spock.lang.Specification"),
            // .m 은 MATLAB 이기도 하다
            ("a/XTest.m", "classdef XTest < matlab.unittest.TestCase"), ("a/runXTests.m", "tests = functiontests(localfunctions);"),
        ] {
            assert!(more_test_file(file, || Some(format!("// head\n{sign}\n"))), "{file} {sign}");
            assert!(!more_test_file(file, || Some("// head\n".to_string())), "{file}");
            assert!(!more_test_file(file, || None), "{file}");
        }
    }

    #[test]
    fn server_build_adds_type_uses_to_file_pairs() {
        let uses = json!([{"source": "lib/w.go", "target": "app/c.cc", "confidence": "EXTRACTED"}, {"source": "cmd/y/diag.go", "target": "app/c.cc", "confidence": "INFERRED"}]);
        let (d, x) = served("xref-served-uses", &[("use_links", uses)]);
        assert_eq!(peers(&x, "file_in", "app/c.cc"), [fnum(&x, "lib/w.go")]);
        assert_eq!(peers(&x, "guess_in", "app/c.cc"), [fnum(&x, "app/a.cc"), fnum(&x, "cmd/y/diag.go")]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn type_names_in_comments_strings_and_word_lists_are_not_code() {
        let words = |text: &str, hash: bool| {
            let mut got = Vec::new();
            code_words(text, hash, |w| got.push(w.to_string()));
            got
        };
        assert_eq!(words("a // b\nc /* d\ne */ f \"g\\\" h\" i", false), ["a", "c", "f", "i"]);
        assert_eq!(words("x # y\n%w[A X-Cascade] z 'q' Const", true), ["x", "z", "Const"]);
        // 닫히지 않는 따옴표(Rust 수명)는 그 글자만 넘긴다
        assert_eq!(words("fn f<'a>(x: Foo)\n", false), ["fn", "f", "a", "x", "Foo"]);
    }

    #[test]
    fn server_build_guesses_type_uses_from_names_written_in_code() {
        let sources = [
            ("src/LevelMap.cs", "public sealed class LevelOverrideMap\n{\n}\n"),
            ("src/Config.cs", "public class Config\n{\n    LevelOverrideMap? overrideMap;\n}\n"),
            ("src/Other.cs", "// LevelOverrideMap is read elsewhere\n/* LevelOverrideMap */\nclass Other { string s = \"LevelOverrideMap\"; }\n"),
            ("go/a.go", "package a\n\ntype LevelFilter struct{}\n"),
            ("go/b.go", "package a\n\nvar v LevelFilter\n"),
            ("web/x.ts", "export const n: LevelOverrideMap = 1;\n"),
        ];
        let (d, _) = put_fixture("xref-served-mention", &sources, &[], &[]);
        let file = |f: &str| json!({"id": f, "label": f.rsplit('/').next().unwrap(), "source_file": f});
        let class = |f: &str, name: &str| json!({"id": format!("{f}#{name}"), "label": name, "source_file": f, "source_location": "L1", "_callable": true, "_callable_class": true});
        let mut nodes: Vec<Value> = sources.iter().map(|s| file(s.0)).collect();
        nodes.extend([class("src/LevelMap.cs", "LevelOverrideMap"), class("src/Config.cs", "Config"), class("go/a.go", "LevelFilter")]);
        let run = |graph: Value| {
            let body: Value = graph;
        let graph = Graph::from_value(&body).unwrap();
            build(&graph, &json!({}), Some(d.to_str().unwrap()), &|_, _| None)
        };
        let x = run(json!({"nodes": nodes, "links": [], "server_build": true}));
        // 코드에 적힌 것만(주석 · 글 안은 아니다), 같은 갈래의 말만
        assert_eq!(peers(&x, "guess_in", "src/LevelMap.cs"), [fnum(&x, "src/Config.cs")]);
        assert_eq!(peers(&x, "guess_in", "go/a.go"), [fnum(&x, "go/b.go")]);
        assert!(peers(&x, "file_in", "src/LevelMap.cs").is_empty());
        // 타입을 아는 읽개가 읽은 말은 그 읽개의 쓰임 줄로 충분하다
        let exact = run(json!({"nodes": nodes, "links": [], "server_build": true, "read_by": {"go": "exact"}}));
        assert!(peers(&exact, "guess_in", "go/a.go").is_empty());
        let old = run(json!({"nodes": nodes, "links": []}));
        assert!(old.tables.iter().all(|(n, _)| *n != "guess_in"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 끝 줄까지 있는 새 방식의 원. defs = (파일, 이름, 첫 줄, 끝 줄), links = (부른 파일, 대상, 줄). local = 같은 파일 부름(local_links).
    fn spans(defs: &[(&str, &str, u32, u32)], links: &[(&str, &str, u32)], local: &[(&str, &str, u32)], ends: bool) -> Xref {
        let mut files: Vec<&str> = defs.iter().map(|d| d.0).chain(links.iter().map(|l| l.0)).collect();
        files.sort();
        files.dedup();
        let mut nodes: Vec<Value> = files.iter().map(|f| json!({"id": f, "label": f.rsplit('/').next().unwrap(), "source_file": f})).collect();
        for (f, name, line, end) in defs {
            let mut n = json!({"id": format!("{f}#{name}"), "label": format!("{name}()"), "source_file": f, "source_location": format!("L{line}"), "_callable": true});
            if ends {
                n["_end"] = json!(end);
            }
            nodes.push(n);
        }
        let link = |(a, b, line): &(&str, &str, u32)| json!({"source": a, "target": b, "relation": "calls", "confidence": "EXTRACTED", "source_location": format!("L{line}")});
        let graph = json!({"nodes": nodes, "links": links.iter().map(link).collect::<Vec<_>>(), "local_links": local.iter().map(link).collect::<Vec<_>>()});
        let body: Value = graph;
        let graph = Graph::from_value(&body).unwrap();
        build(&graph, &json!({}), None, &|_, _| None)
    }

    /// 원 자리 — "파일#이름" 또는 파일
    fn at(x: &Xref, id: &str) -> usize {
        let (file, name) = id.split_once('#').unwrap_or((id, id.rsplit('/').next().unwrap()));
        (0..x.names.len()).find(|k| x.files[x.nfile[*k] as usize] == file && x.names[*k] == name).unwrap_or_else(|| panic!("{id} 없음"))
    }

    /// 표의 i 줄 — 칸들을 가로로
    fn row(x: &Xref, table: &str, i: usize) -> Vec<Vec<i32>> {
        let t = &x.tables.iter().find(|(n, _)| *n == table).unwrap().1;
        let off = unpack(&t["off"]);
        let cols: Vec<Vec<i32>> = t["cols"].as_array().unwrap().iter().map(unpack).collect();
        (off[i] as usize..off[i + 1] as usize).map(|r| cols.iter().map(|c| c[r]).collect()).collect()
    }

    fn whole(x: &Xref, table: &str, rows: usize) -> Vec<Vec<Vec<i32>>> {
        (0..rows).map(|i| row(x, table, i)).collect()
    }

    /// 부르는 곳 — (원, 줄, 꼴)
    fn callers(x: &Xref, id: &str) -> Vec<(usize, i32, i32)> {
        row(x, "call_in", at(x, id)).into_iter().map(|c| (c[0] as usize, c[1], c[2])).collect()
    }

    /// 나열 전용 정의(`_listed`)는 갈래 비트만 달고, 부름 · 시험 표 · 이름 수에는 닿지 않는다 — 찾기 답만 쓴다
    #[test]
    fn listed_definitions_carry_only_a_kind_flag() {
        let file = |f: &str| json!({"id": f, "label": f, "source_file": f});
        let func = |f: &str, name: &str, line: u32| json!({"id": format!("{f}#{name}"), "label": format!("{name}()"), "source_file": f, "source_location": format!("L{line}"), "_callable": true, "_end": line + 2});
        let listed = |f: &str, name: &str, line: u32, kind: &str| json!({"id": format!("{f}#{name}#{line}"), "label": name, "source_file": f, "source_location": format!("L{line}"), "_origin": "defs", "_listed": kind});
        let links = json!([{"source": "a.lua", "target": "b.lua#run", "relation": "calls", "confidence": "EXTRACTED", "source_location": "L2"}]);
        let base = vec![file("a.lua"), file("b.lua"), file("c.h"), func("b.lua", "run", 1)];
        let mut with = base.clone();
        with.extend([listed("a.lua", "helper", 1, "local"), listed("c.h", "pub", 3, "spec"), listed("b.lua", "Cfg", 5, "type"), listed("b.lua", "S", 7, "module"), listed("b.lua", "odd", 9, "other")]);
        let make = |nodes: &Vec<Value>| {
            let body = json!({"nodes": nodes, "links": links});
            let graph = Graph::from_value(&body).unwrap();
            build(&graph, &json!({}), None, &|_, _| None)
        };
        let (x, y) = (make(&base), make(&with));
        let flag_of = |x: &Xref, name: &str| x.flag[x.names.iter().position(|n| n == name).unwrap()];
        assert_eq!(flag_of(&y, "helper"), LIST_LOCAL);
        assert_eq!(flag_of(&y, "pub"), LIST_SPEC);
        assert_eq!(flag_of(&y, "Cfg"), LIST_TYPE);
        assert_eq!(flag_of(&y, "S"), LIST_MODULE);
        assert_eq!(flag_of(&y, "odd"), 0, "모르는 이름표는 나열하지 않는다");
        assert_eq!(flag_of(&y, "run"), SYM);
        // 함수 · 파일 원은 같은 자리에 같은 값, 부름 표는 늘지 않은 앞쪽이 그대로
        let n = x.names.len();
        assert_eq!(&y.names[..n], &x.names[..]);
        assert_eq!(&y.flag[..n], &x.flag[..]);
        assert_eq!(callers(&y, "b.lua#run"), callers(&x, "b.lua#run"));
        for name in ["call_in", "call_out"] {
            assert_eq!(whole(&x, name, n), whole(&y, name, n), "{name}");
        }
        assert!(whole(&y, "call_out", y.names.len())[n..].iter().all(Vec::is_empty), "나열 원은 부르지도 불리지도 않는다");
    }

    /// 함수를 담은 이름(held)은 함수로 서지만, 같은 이름의 진짜 함수가 '저장소에 하나' 로 세이는 것과 그 앞선 함수에 적히던 줄의 임자를 바꾸지 않는다
    #[test]
    fn functions_kept_in_names_do_not_disturb_the_real_ones() {
        let files = ["s/a.js", "s/b.js", "s/a.test.js"].map(String::from);
        let kept = |f: &str, name: &str, line: u32, end: u32| json!({"id": format!("{f}#{name}#{line}"), "label": format!("{name}()"), "source_file": f, "source_location": format!("L{line}"), "_callable": true, "_end": end, "_listed": "held"});
        let real = |f: &str, name: &str, line: u32, end: u32| json!({"id": format!("{f}#{name}#{line}"), "label": format!("{name}()"), "source_file": f, "source_location": format!("L{line}"), "_callable": true, "_end": end});
        let base: Vec<Value> = files.iter().map(|f| json!({"id": f, "label": f, "source_file": f})).chain([real("s/a.js", "loadUser", 1, 3)]).collect();
        let mut with = base.clone();
        with.extend([kept("s/b.js", "loadUser", 5, 7), kept("s/a.js", "onSave", 4, 5), kept("s/b.js", "onlyKept", 9, 12)]);
        let dir = std::env::temp_dir().join(format!("code-lanes-xref-held-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("s")).unwrap();
        std::fs::write(dir.join("s/a.js"), "function loadUser() {}\n\n\nconst onSave = wrap(() => {\n});\nloadUser();\n").unwrap();
        std::fs::write(dir.join("s/b.js"), "\n".repeat(12)).unwrap();
        std::fs::write(dir.join("s/a.test.js"), "check(loadUser(), onlyKept());\n").unwrap();
        let make = |nodes: &Vec<Value>| {
            let body = json!({"nodes": nodes, "links": []});
            let graph = Graph::from_value(&body).unwrap();
            build(&graph, &json!({}), dir.to_str(), &|_, _| None)
        };
        let (x, y) = (make(&base), make(&with));
        std::fs::remove_dir_all(&dir).unwrap();
        let tests = |x: &Xref, id: &str| row(x, "test_in", at(x, id)).len();
        assert_eq!(tests(&x, "s/a.js#loadUser"), 1);
        assert_eq!(tests(&y, "s/a.js#loadUser"), 1, "같은 이름을 담은 변수가 생겨도 진짜 함수의 시험은 남는다");
        assert_eq!(tests(&y, "s/b.js#loadUser"), 0);
        assert_eq!(tests(&y, "s/b.js#onlyKept"), 1, "진짜 함수가 없으면 담은 이름이 그 이름이다");
        assert_eq!(y.flag[at(&y, "s/b.js#onlyKept")], SYM | HELD);
        // 6 줄은 onSave(4~5) 가 끝난 뒤다 — 앞선 진짜 함수에 적히던 대로
        let defs = [(1, at(&y, "s/a.js#loadUser")), (4, at(&y, "s/a.js#onSave"))];
        assert_eq!([5, 6].map(|line| before(&defs, line, &y.flag, &y.nend)), [Some(defs[1].1), Some(defs[0].1)]);
    }

    #[test]
    fn call_is_attributed_to_the_enclosing_function() {
        // a.py: outer 1~9 안에 inner 3~5, 맨 바깥 12 줄의 부름
        let defs = [("a.py", "outer", 1, 9), ("a.py", "inner", 3, 5), ("b.py", "save", 1, 2)];
        let links = [("a.py", "b.py#save", 4), ("a.py", "b.py#save", 7), ("a.py", "b.py#save", 12)];
        let x = spans(&defs, &links, &[], true);
        assert_eq!(callers(&x, "b.py#save"), [(at(&x, "a.py#inner"), 4, 0), (at(&x, "a.py#outer"), 7, 0), (at(&x, "a.py"), 12, 0)]);
        // 끝 줄이 없으면 파일 원 그대로(옛 방식)
        let old = spans(&defs, &links, &[], false);
        assert_eq!(callers(&old, "b.py#save"), [(at(&old, "a.py"), 4, 0)]);
    }

    #[test]
    fn same_file_call_shows_a_caller() {
        // load 는 다른 파일에도 있다 — 같은 파일 선은 이름이 하나뿐이어야 한다는 규칙을 거치지 않는다
        let defs = [("a.py", "run", 1, 3), ("a.py", "load", 5, 6), ("b.py", "load", 1, 2)];
        let x = spans(&defs, &[], &[("a.py", "a.py#load", 2)], true);
        assert_eq!(callers(&x, "a.py#load"), [(at(&x, "a.py#run"), 2, 1)]);
        assert!(callers(&x, "b.py#load").is_empty());
        assert!(whole(&x, "file_in", x.files.len()).concat().is_empty(), "같은 파일 선은 파일 사이 수에 안 든다");
    }

    #[test]
    fn recursive_call_adds_no_caller() {
        let x = spans(&[("a.py", "walk", 1, 4)], &[], &[("a.py", "a.py#walk", 3)], true);
        assert!(callers(&x, "a.py#walk").is_empty());
    }

    /// 여러 함수가 한 파일을 부르는 꼴 — 파일 사이 수와 시험 건수를 끝 줄 있고 없고로 견준다
    fn two_ways() -> (Xref, Xref) {
        let defs = [("app/a.py", "one", 1, 3), ("app/a.py", "two", 5, 8), ("tests/test_b.py", "test_one", 1, 3), ("tests/test_b.py", "test_two", 5, 8), ("app/b.py", "save", 1, 2), ("app/b.py", "load", 4, 6)];
        let links = [("app/a.py", "app/b.py#save", 2), ("app/a.py", "app/b.py#save", 6), ("app/a.py", "app/b.py#load", 7), ("tests/test_b.py", "app/b.py#save", 2), ("tests/test_b.py", "app/b.py#save", 6), ("tests/test_b.py", "app/b.py#load", 7)];
        (spans(&defs, &links, &[], false), spans(&defs, &links, &[], true))
    }

    #[test]
    fn file_pair_counts_do_not_change_with_enclosing() {
        let (old, new) = two_ways();
        assert_ne!(whole(&old, "call_out", old.names.len()), whole(&new, "call_out", new.names.len()), "견줄 바뀜이 없다");
        for table in ["file_in", "file_out"] {
            assert_eq!(whole(&old, table, old.files.len()), whole(&new, table, new.files.len()), "{table}");
        }
    }

    #[test]
    fn file_test_counts_do_not_change_with_enclosing() {
        let (old, new) = two_ways();
        assert!(!whole(&old, "file_test", old.files.len()).concat().is_empty());
        assert_eq!(whole(&old, "file_test", old.files.len()), whole(&new, "file_test", new.files.len()));
        // 시험 목록은 함수 이름을 낸다
        let tests: Vec<i32> = row(&new, "test_in", at(&new, "app/b.py#save")).iter().map(|c| c[0]).collect();
        assert_eq!(tests, [at(&new, "tests/test_b.py#test_one") as i32, at(&new, "tests/test_b.py#test_two") as i32]);
    }

    #[test]
    fn rust_test_module_caller_moves_to_tests() {
        let d = crate::gate::testkit::temp("xref-rsmod");
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("src/a.rs"), "fn run() {\n    save();\n}\n#[cfg(test)]\nmod tests {\n    fn check() {\n        save();\n    }\n}\n").unwrap();
        std::fs::write(d.join("src/b.rs"), "pub fn save() {}\n").unwrap();
        let node = |id: &str, label: &str, line: u32, end: u32| json!({"id": id, "label": label, "source_file": id.split('#').next().unwrap(), "source_location": format!("L{line}"), "_callable": true, "_end": end});
        let link = |line: u32| json!({"source": "src/a.rs", "target": "src/b.rs#save", "relation": "calls", "confidence": "EXTRACTED", "source_location": format!("L{line}")});
        let graph = json!({"nodes": [{"id": "src/a.rs", "label": "a.rs", "source_file": "src/a.rs"}, node("src/a.rs#run", "run()", 1, 3), node("src/a.rs#check", "check()", 6, 8), node("src/b.rs#save", "save()", 1, 1)], "links": [link(2), link(7)]});
        let body: Value = graph;
        let graph = Graph::from_value(&body).unwrap();
        let x = build(&graph, &json!({}), Some(d.to_str().unwrap()), &|_, _| None);
        assert_eq!(callers(&x, "src/b.rs#save"), [(at(&x, "src/a.rs#run"), 2, 0)]);
        let tests: Vec<(usize, i32)> = row(&x, "test_in", at(&x, "src/b.rs#save")).iter().map(|c| (c[0] as usize, c[2])).collect();
        assert_eq!(tests, [(at(&x, "src/a.rs#check"), 7)]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn helpers_follow_python() {
        assert_eq!(splitlines("a\r\nb\rc\u{c}d\n\ne\n"), ["a", "b", "c", "d", "", "e"]);
        assert_eq!(splitlines(""), Vec::<&str>::new());
        // 시험 · 곁의 틀은 지도 그림의 기본 틀 안에 있다 — 한쪽만 고치면 그림과 답이 어긋난다
        let drawn_out = crate::rules::Skip::of(&json!({"skip_re": crate::draft::skip_text(false)}));
        for f in ["test/a.rb", "x/Tests/b.cs", "pkg/testdata/c.go", "a/fixtures/d.js", "lib/e_spec.cr", "spec/spec_helper.rb"] {
            assert!(is_test_path(f) && !is_side_path(f) && drawn_out.hit(f), "{f}");
        }
        for f in ["vendor/a/b.go", "ui/dist/app.js", "node_modules/x/i.js", "target/gen.rs", "build/c.py"] {
            assert!(is_side_path(f) && !is_test_path(f) && drawn_out.hit(f), "{f}");
        }
        assert!(!is_side_path("docs/a.py") && !is_test_path("docs/a.py") && !is_test_path("src/contest.py") && !is_test_path("net/SpeedTest.kt"));
        assert!(is_test_file("src/test/java/A.java") && is_test_file("x/test_a.py") && is_test_file("a.test.ts") && !is_test_file("src/main.rs"));
        assert_eq!((module_word("a/b/mod.rs"), module_word("a/b/run.py"), module_word("x.py")), ("b", "run", "x"));
        assert_eq!((test_base("a/tests/t.py"), test_base("tests/t.py"), test_base("a/b/t.rs"), test_base("t.py")), (Some("a/".into()), None, Some("a/b/".into()), None));
        assert!(has_word("x = run_task(1)", "run_task") && !has_word("my_run_task", "run_task") && !has_word("가run_task", "run_task"));
        assert!(written("x = foo(1)", 4, 7, false, true) && written("a.foo", 2, 5, true, true) && !written("foo = 1", 0, 3, false, true));
        assert!(written("Agent::with", 7, 11, true, true) && written("`foo`", 1, 4, false, false) && !written("foo(1)", 0, 3, false, false));
        assert!(distinct_name("run_task") && distinct_name("runTask") && !distinct_name("run") && distinct_name("abcdefgh"));
        assert_eq!(lang_of("a/b.TSX"), Some("js"));
        let t = csr(3, vec![[2, 9], [0, 7], [2, 8]]);
        assert_eq!((unpack(&t["off"]), unpack(&t["cols"][0])), (vec![0, 1, 1, 3], vec![7, 9, 8]));
    }

    /// 뿌리의 Makefile · justfile 에 적힌 이름은 새 띄우기의 찾기에 든다. 제 파일 안에서 부른 것은 남기고,
    /// 다른 파일의 같은 이름과는 섞지 않는다(짐작 부름은 그대로 이름이 하나뿐인 함수로 간다).
    #[test]
    fn definitions_in_root_files_without_a_dot_are_found() {
        let file = |f: &str| json!({"id": f, "label": f.rsplit('/').next().unwrap(), "source_file": f, "file_type": "code"});
        let def = |f: &str, name: &str, line: u32| json!({"id": format!("{f}#{name}"), "label": format!("{name}()"), "source_file": f, "source_location": format!("L{line}"), "_callable": true, "_end": line + 1, "file_type": "code"});
        let line = |a: &str, b: &str, conf: &str| json!({"source": a, "target": b, "relation": "calls", "confidence": conf, "source_location": "L4"});
        let mut body = json!({
            "nodes": [file("Makefile"), file("lib/a.py"), file("lib/b.py"), def("Makefile", "deploy_all", 1), def("Makefile", "pack_wheel", 4), def("lib/a.py", "pack_wheel", 1), def("lib/b.py", "run_it", 3), json!({"id": "x", "label": "x()", "source_file": "stray", "_callable": true})],
            "links": [line("lib/b.py#run_it", "lib/a.py#pack_wheel", "INFERRED"), line("Makefile#pack_wheel", "lib/a.py#pack_wheel", "EXTRACTED")],
            "local_links": [line("Makefile#pack_wheel", "Makefile#deploy_all", "INFERRED")],
        });
        body["links"][0]["strategy"] = json!(NAME_GUESS[0]);
        let old = build(&Graph::from_value(&body).unwrap(), &json!({}), None, &|_, _| None);
        assert!(!old.names.iter().any(|n| n == "deploy_all"), "옛 띄우기의 답은 그대로");
        body["server_build"] = json!(true);
        let x = build(&Graph::from_value(&body).unwrap(), &json!({}), None, &|_, _| None);
        assert!(!x.files.iter().any(|f| f == "stray"), "파일 노드가 없는 글은 파일이 아니다");
        assert_eq!(callers(&x, "Makefile#deploy_all").iter().map(|c| c.0).collect::<Vec<_>>(), [at(&x, "Makefile#pack_wheel")]);
        assert_eq!(callers(&x, "lib/a.py#pack_wheel").iter().map(|c| c.0).collect::<Vec<_>>(), [at(&x, "lib/b.py#run_it")]);
    }

    /// 뿌리의 점 없는 파일(Rakefile · Dockerfile …)은 찾기의 파일 목록과 가져오기 선에만 든다 — 부른 곳 · 부르는 것 · 시험에는
    /// 넣지 않는다(읽개가 짐작한 `word.delete` 가 답에 나오지 않게). 스크립트 규칙이 더하는 Makefile 의 실행 줄은 그대로다.
    #[test]
    fn root_files_without_a_dot_give_import_lines_but_no_call_sites() {
        let node = |id: &str, file: &str, label: &str| json!({"id": id, "label": label, "source_file": file, "source_location": "L2", "file_type": "code"});
        let file = |f: &str| node(f, f, f.rsplit('/').next().unwrap_or(f));
        let line = |a: &str, b: &str, rel: &str| json!({"source": a, "target": b, "relation": rel, "confidence": "EXTRACTED", "source_location": "L3"});
        let mut nodes: Vec<Value> = ["Rakefile", "Dockerfile", "Makefile", "env", "lib/a.rb", "lib/b.rb", "scripts/x.sh", "tests/test_a.rb"].map(file).to_vec();
        nodes.push(node("lib/a.rb#delete", "lib/a.rb", "delete()"));
        let body = json!({"nodes": nodes, "links": [
            line("Rakefile", "lib/a.rb#delete", "calls"), line("Rakefile", "lib/a.rb#delete", "references"), line("Rakefile", "lib/a.rb", "imports_from"),
            line("Dockerfile", "lib/a.rb", "imports_from"), line("lib/b.rb", "lib/a.rb#delete", "calls"),
            line("tests/test_a.rb", "env", "imports_from"),
        ]});
        let graph = Graph::from_value(&body).unwrap();
        let x = build(&graph, &json!({}), None, &|files, _| {
            assert!(!files.iter().any(|f| !f.contains('/') && !f.contains('.')), "뿌리의 점 없는 파일은 스크립트 훑기에 넘기지 않는다: {files:?}");
            let run = ("Makefile".to_string(), 4, "scripts/x.sh".to_string(), "run".to_string());
            Some(Script { calls: vec![run], tests: Vec::new(), funcs: Vec::new(), extra: vec!["Makefile".into()] })
        });
        let fk = |f: &str| x.files.iter().position(|g| g == f).unwrap_or_else(|| panic!("{f} 가 파일 목록에 없다: {:?}", x.files));
        let nk = |name: &str, f: &str| (0..x.names.len()).find(|&k| x.names[k] == name && x.nfile[k] as usize == fk(f)).unwrap();
        let rows = |name: &str, k: usize| -> Vec<i64> {
            let t = &x.tables.iter().find(|(n, _)| *n == name).unwrap().1;
            let (off, col) = (unpack(&t["off"]), unpack(&t["cols"][0]));
            (off[k] as usize..off[k + 1] as usize).map(|i| i64::from(col[i])).collect()
        };
        for f in ["Rakefile", "Dockerfile", "Makefile", "env"] {
            assert_eq!(x.test_file[fk(f)], 0, "{f}");
        }
        assert_eq!(rows("call_in", nk("delete", "lib/a.rb")), [nk("b.rb", "lib/b.rb") as i64]);
        assert_eq!(rows("call_out", nk("Rakefile", "Rakefile")), Vec::<i64>::new());
        assert_eq!(rows("test_in", nk("env", "env")), Vec::<i64>::new());
        assert_eq!(rows("call_out", nk("Makefile", "Makefile")), [nk("x.sh", "scripts/x.sh") as i64]);
        for f in ["Rakefile", "Dockerfile"] {
            assert_eq!(rows("file_out", fk(f)), [fk("lib/a.rb") as i64], "{f}");
        }
        assert_eq!(rows("file_out", fk("tests/test_a.rb")), [fk("env") as i64]);
    }

    /// 낱말 훑개가 정규식 `find_iter` 와 같은 자리를 낸다 — 하이픈 뒤 꼬리는 밑줄을 품지 않는다(`a-b_c` → `a-b` · `_c`)
    #[test]
    fn name_tokens_match_the_regex() {
        let re = name_token().expect("정규식");
        let check = |s: &str| {
            let want: Vec<(usize, usize)> = re.find_iter(s).map(|m| (m.start(), m.end())).collect();
            assert_eq!(name_tokens(s).collect::<Vec<_>>(), want, "{s:?}");
        };
        for s in ["a-b_c", "x--y", "9abc", "a-1", "foo-bar-", "é_x", "_", "", "foo_bar-baz_qux-9z", "--a", "a-b-c-d", "ünï-code abc-éfg", "-a", "a-", "AB-cd_EF-gh9", "x.y::z_w()", "try_into-1a b", "a-é", "a-b-é-c", "é-a", "\t_a\r\n"] {
            check(s);
        }
        // 작은 글자 모음으로 만든 글 수만 개 — 같은 씨앗이라 늘 같다
        let alphabet = ['a', 'Z', '_', '-', '9', ' ', 'é', '.', '(', 'b', '-', '_'];
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..30_000 {
            let mut text = String::new();
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            for _ in 0..((seed >> 59) as usize) {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push(alphabet[(seed >> 33) as usize % alphabet.len()]);
            }
            check(&text);
        }
    }

    /// 줄 가르개가 옛 글자 훑기와 같은 줄을 낸다(\n · \r · \r\n · \v · \f · \x1c~\x1e · \u{85} · \u{2028} · \u{2029})
    #[test]
    fn splitlines_match_the_char_walk() {
        fn walk(text: &str) -> Vec<&str> {
            let mut out = Vec::new();
            let (mut start, mut it) = (0, text.char_indices().peekable());
            while let Some((i, c)) = it.next() {
                if matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}') {
                    out.push(&text[start..i]);
                    let mut end = i + c.len_utf8();
                    if c == '\r' && it.peek().map(|(_, n)| *n) == Some('\n') {
                        it.next();
                        end += 1;
                    }
                    start = end;
                }
            }
            if start < text.len() {
                out.push(&text[start..]);
            }
            out
        }
        let alphabet = ['a', '\n', '\r', '\u{b}', '\u{c}', '\u{1c}', '\u{1e}', '\u{85}', '\u{2028}', '\u{2029}', 'é', '한', ' ', '\u{2027}', '\u{84}'];
        let mut seed = 0x1234_5678_9abc_def1_u64;
        for _ in 0..30_000 {
            let mut text = String::new();
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            for _ in 0..((seed >> 59) as usize) {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push(alphabet[(seed >> 33) as usize % alphabet.len()]);
            }
            assert_eq!(splitlines(&text), walk(&text), "{text:?}");
        }
    }

    /// 파일마다 훑는 일을 몇 실로 나누든 색인이 글자까지 같다 — 맞은 곳을 파일 차례로 한 실에서 적용하므로. 글 부름 · 시험 글의 이름이 실제로 잡히는 틀로(빈 색인끼리 같은 것은 시험이 못 된다)
    #[test]
    fn text_scans_give_the_same_index_on_any_number_of_threads() {
        let mut sources: Vec<(String, String)> = Vec::new();
        let mut nodes: Vec<(String, String, u32)> = Vec::new();
        for n in 0..48 {
            let next = (n + 1) % 48;
            sources.push((format!("pkg/f{n}.go"), format!("package pkg\n\nfunc distinct_func_{n}() {{\n\tdistinct_func_{next}()\n}}\n")));
            nodes.push((format!("pkg/f{n}.go"), format!("f{n}.go"), 0));
            nodes.push((format!("pkg/f{n}.go#distinct_func_{n}#3"), format!("distinct_func_{n}()"), 3));
        }
        for n in 0..12 {
            sources.push((format!("pkg/t{n}_test.go"), format!("package pkg\n\nfunc TestIt{n}(t *testing.T) {{\n\tdistinct_func_{}()\n\tdistinct_func_{}-x()\n}}\n", n * 3, n * 3 + 1)));
            nodes.push((format!("pkg/t{n}_test.go"), format!("t{n}_test.go"), 0));
        }
        let src: Vec<(&str, &str)> = sources.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let nds: Vec<(&str, &str, u32)> = nodes.iter().map(|(a, b, c)| (a.as_str(), b.as_str(), *c)).collect();
        let (d, graph) = put_fixture("xref-threads", &src, &nds, &[]);
        let body: Value = graph;
        let graph = Graph::from_value(&body).unwrap();
        let root = d.to_str().unwrap();
        let run = |workers: usize| {
            WORKERS.store(workers, std::sync::atomic::Ordering::Relaxed);
            let x = build(&graph, &json!({}), Some(root), &|_, _| None);
            index_json(&x, &json!({}), Value::Null, "k").to_string()
        };
        let (one, four, three) = (run(1), run(4), run(3));
        WORKERS.store(0, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(one, four);
        assert_eq!(one, three);
        let x = build(&graph, &json!({}), Some(root), &|_, _| None);
        let table = |name: &str| x.tables.iter().find(|(n, _)| *n == name).map(|(_, t)| t.clone()).unwrap();
        // 글 부름: 함수마다 다음 함수를 부른다(선은 그래프에 없다) — 48 개 가운데 마지막이 처음을 부르는 것까지
        assert_eq!(unpack(&table("call_out")["cols"][0]).len(), 48);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 캐시 꼴 정수 목록({"i32": base64})을 푼다 — 칸이 없으면(항목 없는 표의 `cols`) 빈 목록
    fn unpack(v: &Value) -> Vec<i32> {
        use base64::Engine;
        let Some(text) = v["i32"].as_str() else { return Vec::new() };
        let raw = base64::engine::general_purpose::STANDARD.decode(text).unwrap();
        raw.chunks(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
    }

    /// 표는 줄 차례로, 같은 줄 안은 넣은 차례로 — 항목이 없으면 칸도 없다(옛 꼴과 같다)
    #[test]
    fn csr_orders_by_row_and_keeps_insertion_order_within_a_row() {
        let t = csr(4, vec![[2, 7, 1], [0, 5, 2], [2, 3, 3], [0, 9, 4]]);
        assert_eq!(unpack(&t["off"]), vec![0, 2, 2, 4, 4]);
        assert_eq!(unpack(&t["cols"][0]), vec![5, 9, 7, 3]);
        assert_eq!(unpack(&t["cols"][1]), vec![2, 4, 1, 3]);
        let empty = csr::<4>(3, Vec::new());
        assert_eq!(unpack(&empty["off"]), vec![0, 0, 0, 0]);
        assert_eq!(empty["cols"], json!([]));
    }

    /// 파일에서 읽는 길(색인이 쓰는 칸만 쥔 GraphData)과 메모리 본문(Value)에서 만드는 길이 바이트까지 같은 색인을 낸다 —
    /// 쓰지 않는 큰 칸 · null · 새 띄우기만의 칸(local_links · use_links · server_build · read_by)이 있어도. 꼴이 틀린 파일은 오류.
    #[test]
    fn index_from_the_file_equals_index_from_the_value() {
        let (d, mut graph) = put_fixture(
            "xref-file-vs-value",
            &[("app/main.py", "def run():\n    load()\n"), ("app/store.py", "def load():\n    pass\n"), ("tests/test_store.py", "def test_load():\n    load()\n")],
            &[
                ("app/main.py", "main.py", 0),
                ("app/main.py#run#1", "run()", 1),
                ("app/store.py", "store.py", 0),
                ("app/store.py#load#1", "load()", 1),
                ("tests/test_store.py", "test_store.py", 0),
                ("tests/test_store.py#test_load#1", "test_load()", 1),
            ],
            &[("app/main.py#run#1", "app/store.py#load#1", "calls", 2, false), ("tests/test_store.py#test_load#1", "app/store.py#load#1", "calls", 2, true)],
        );
        for n in graph["nodes"].as_array_mut().unwrap() {
            n["_java_type"] = json!({"imports": ["a", "b"], "members": [{"x": 1}]});
            n["note"] = Value::Null;
        }
        graph["nodes"][0]["label"] = Value::Null;
        graph["links"][0]["junk"] = json!({"a": [1, 2]});
        graph["local_links"] = json!([{"source": "app/main.py#run#1", "target": "app/main.py#run#1", "relation": "calls", "confidence": "EXTRACTED", "source_location": "L1", "strategy": null}]);
        graph["use_links"] = json!([{"source": "app/main.py", "target": "app/store.py#load#1", "relation": "uses_type", "confidence": "EXTRACTED"}]);
        graph["read_by"] = json!({"py": "exact"});
        graph["server_build"] = json!(true);
        let at = |tag: &str, body: &str| {
            let out = d.join(tag).join("graph-out");
            std::fs::create_dir_all(&out).unwrap();
            std::fs::write(out.join("graph.json"), body).unwrap();
            std::fs::write(out.join(".graph_root"), d.to_str().unwrap()).unwrap();
        };
        at("r", &graph.to_string());
        let conf = json!({});
        let from_file = build_index(&d, "r", &conf, "k").unwrap();
        let from_value = build_index_from(&d, "r", &conf, &graph, "k").unwrap();
        assert_eq!(from_file, from_value);
        // 글 덩어리로 쥔 그래프에서(여러 실이 나눠 읽는 길)도 같다
        let from_text = build_index_text(&d, "r", &conf, &crate::textgraph::TextGraph::from_value(&graph).unwrap(), "k").unwrap();
        assert_eq!(from_file, from_text);
        assert!(!from_file["files"].as_array().unwrap().is_empty(), "빈 색인끼리 같은 것은 시험이 못 된다");
        // 같은 칸이 두 번 — Value 는 뒤의 것을 쓴다. 파일 길도 같아야 한다(칸만 골라 읽기는 걸려 본문 전체로 읽는다)
        let twice = graph.to_string().replacen(r#""label":"run()""#, r#""label":"old()","label":"run()""#, 1);
        assert_ne!(twice, graph.to_string());
        at("twice", &twice);
        assert!(matches!(load_graph(&d.join("twice/graph-out/graph.json")), Ok(GraphFile::Whole(_))));
        assert!(matches!(load_graph(&d.join("r/graph-out/graph.json")), Ok(GraphFile::Slim(_))));
        assert_eq!(build_index(&d, "twice", &conf, "k").unwrap(), from_value);
        for (k, bad) in ["[]", r#"{"nodes": {}}"#, r#"{"nodes": [1]}"#, r#"{"links": "x"}"#, r#"{"use_links": [[]]}"#, r#"{"server_build": 1}"#, r#"{"nodes": "#].iter().enumerate() {
            at(&format!("bad{k}"), bad);
            assert!(build_index(&d, &format!("bad{k}"), &conf, "k").is_err(), "{bad}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// 그래프 본문을 빌려 읽는 꼴이 옛 serde 풀기와 같은 칸을 읽는다 — null 은 빈 칸, 모르는 칸은 건너뜀, 꼴이 틀리면 오류
    #[test]
    fn graph_view_reads_the_fields_the_way_a_deserializer_did() {
        let body = json!({"server_build": true, "read_by": {"go": "exact"}, "nodes": [
            {"id": "a.go", "label": "a.go", "source_file": "a.go", "extra": 1, "_end": 4},
            {"id": null, "label": null, "source_file": "b.go"},
        ], "links": [{"source": "a.go", "target": 5, "relation": "calls", "confidence": null}]});
        let g = Graph::from_value(&body).unwrap();
        assert!(g.server_build && g.read_by.is_some());
        assert_eq!(g.nodes.len(), 2);
        assert_eq!(g.nodes[0].end, Some(&json!(4)));
        assert!(g.nodes[1].id.is_none() && g.nodes[1].label.is_none() && g.nodes[1].source_file.is_some());
        assert_eq!(g.links[0].relation, Some(&json!("calls")));
        assert!(g.links[0].confidence.is_none() && g.local_links.is_empty() && g.use_links.is_empty());
        assert!(!Graph::from_value(&json!({})).unwrap().server_build);
        for bad in [json!([]), json!({"nodes": {}}), json!({"nodes": [1]}), json!({"links": "x"}), json!({"use_links": [[]]}), json!({"server_build": 1})] {
            assert!(Graph::from_value(&bad).is_err(), "{bad}");
        }
    }

    /// `package main` 은 앞쪽만 읽고도 파일 통째를 훑은 것과 같게 가린다 — 긴 머리말 주석 · 줄바꿈 없는 끝 · 읽는 경계에 걸친 꼴
    #[test]
    fn package_main_reads_only_the_head_but_answers_like_the_whole_file() {
        let d = crate::gate::testkit::temp("xref-pkgmain");
        let whole = |t: &str| {
            let mut head = Vec::new();
            code_words(t, false, |w| {
                if head.len() < 2 {
                    head.push(w == if head.is_empty() { "package" } else { "main" });
                }
            });
            head == [true, true]
        };
        let pad = |n: usize| format!("/*{}*/\n", "x ".repeat(n));
        let mut cases: Vec<String> = ["", "package main", "package main\n", "package mainx\n", "// c\npackage main\nfunc main() {}\n", "package foo\n", "package", "main package\n"].map(String::from).to_vec();
        for n in [100, 1000, 1023, 1024, 1025, 3000, 9000, 40_000] {
            cases.push(format!("{}package main\n", pad(n)));
            cases.push(format!("{}package foo\n", pad(n)));
            cases.push(format!("{}{}package main", "// 한글 주석\n".repeat(n / 8), pad(n)));
            cases.push(format!("{}\n\n  package   main // x", "//".repeat(n)));
            cases.push(format!("{}package main\n", "/* a */ ".repeat(n)));
            cases.push(format!("{}pack", "x".repeat(n)));
        }
        let root = d.to_str().unwrap();
        for (k, text) in cases.iter().enumerate() {
            std::fs::write(d.join(format!("c{k}.go")), text).unwrap();
            assert_eq!(is_package_main(root, &format!("c{k}.go")), whole(text), "case {k}: {}", text.chars().take(40).collect::<String>());
        }
        assert!(!is_package_main(root, "missing.go"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn per_file_keeps_the_order_whatever_the_threads() {
        for workers in [0, 1, 2, 4] {
            WORKERS.store(workers, std::sync::atomic::Ordering::Relaxed);
            assert_eq!(per_file(1000, |k| k * 2 + 1), (0..1000).map(|k| k * 2 + 1).collect::<Vec<_>>());
            assert_eq!(per_file(0, |k| k), Vec::<usize>::new());
            assert_eq!(per_file(3, |k| k), vec![0, 1, 2]);
        }
        WORKERS.store(0, std::sync::atomic::Ordering::Relaxed);
    }
}
