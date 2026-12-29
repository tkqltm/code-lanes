//! 컴파일러 색인 참조(`code-lanesd scip` 결과 JSON) → 지도가 읽는 graph.json.
//!
//! 참조 하나를 선으로 그을지는 그 참조가 있는 원문 줄을 보고 정한다(색인기는 '부름'과 '그 밖의 쓰임'을 가르지 않는다).
//! - 가져오기 줄(파이썬 import 문장) → `imports_from`
//! - `이름(` · `이름[T](` → 부름
//! - 받는 쪽(`recv`): `이름.메서드(` 의 이름 → 그 객체를 만든 파일로 가는 부름
//! - 화면 부품(`jsx`): `.tsx`/`.jsx` 의 `<이름` (바로 앞이 이름이면 제네릭 `useState<T>` 라 뺌), 그리고 `이름(…) {` 로 시작하는 줄은 메서드 정의라 뺌
//! - 값으로 넘김(`values`): 함수 이름이나 Go 패키지 변수(오류 값 빼고)를 부르지 않고 넘기는 것
//!
//! 같은 파일 안의 참조는 선이 아니다. 시험 변환기 conv.py 와 같은 답을 내야 한다(지도 대조).

use crate::i18n::{kof, trf};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};

/// 지도에 넣는 파일 종류(git 이 아는 파일 가운데)
pub const CODE: [&str; 11] = [".py", ".go", ".sh", ".ts", ".tsx", ".js", ".rs", ".yml", ".yaml", ".mod", ".java"];

/// 문법 읽개(code-lanes-tsread)가 읽는 확장자 — readers/tree-sitter/queries/*/lang.json 의 exts 가운데 PHP(readers/php 몫)를 뺀 것.
/// 마크업 · 설정 · 틀(html · svelte · erb · hcl · proto · nix)도 넣는다: 그 파일도 원이 되고, 문법 읽개가 내는 가져오기 · 부름이 선이 된다
/// (전에는 빠져서 원도 선도 없었다). 정확한 읽개가 있는 언어(.go · .ts · .py …)도 들어 있지만 그 파일은 build::Lang::Tree 가
/// 넘기지 않는다(도구가 없어 대신 읽을 때만). 시험 `tree_exts_match_reader_queries` 가 어긋나지 않게 지킨다.
pub const TREE: &[&str] = &[
    ".abas",
    ".ac",
    ".actions",
    ".ada",
    ".adb",
    ".ads",
    ".agc",
    ".agda",
    ".ahk",
    ".als",
    ".apex",
    ".asax",
    ".ascx",
    ".asd",
    ".ashx",
    ".asl",
    ".asm",
    ".asmx",
    ".asn",
    ".asn1",
    ".aspx",
    ".astro",
    ".avdl",
    ".awk",
    ".bas",
    ".bash",
    ".bats",
    ".bazel",
    ".bean",
    ".beancount",
    ".belt",
    ".bicep",
    ".bicepparam",
    ".blk",
    ".blobl",
    ".bsl",
    ".bt",
    ".bzl",
    ".bzlmod",
    ".c",
    ".c++",
    ".cc",
    ".cel",
    ".cfc",
    ".cfm",
    ".cfml",
    ".cfs",
    ".cjs",
    ".cl",
    ".clj",
    ".cljc",
    ".cljs",
    ".cls",
    ".cmake",
    ".cmd",
    ".comp",
    ".comp.md",
    ".compact",
    ".cpp",
    ".cql",
    ".cr",
    ".cry",
    ".cs",
    ".cshtml",
    ".css",
    ".cstack",
    ".cts",
    ".cu",
    ".cuh",
    ".cxx",
    ".d",
    ".dart",
    ".db",
    ".dbc",
    ".dbd",
    ".di",
    ".diff",
    ".dm",
    ".dme",
    ".dockerfile",
    ".dpk",
    ".dpr",
    ".dshl",
    ".dsl",
    ".dts",
    ".dtsi",
    ".duper",
    ".dwl",
    ".el",
    ".elm",
    ".elv",
    ".elvts",
    ".erb",
    ".erl",
    ".ets",
    ".ex",
    ".exs",
    ".f03",
    ".f08",
    ".f18",
    ".f90",
    ".f95",
    ".fish",
    ".flutmax",
    ".fpcore",
    ".frag",
    ".frm",
    ".fs",
    ".fsh",
    ".fsi",
    ".fsx",
    ".ftl",
    ".g",
    ".gawk",
    ".gd",
    ".gemspec",
    ".geom",
    ".gi",
    ".gitattributes",
    ".gitconfig",
    ".gitignore",
    ".gleam",
    ".glsl",
    ".go",
    ".gql",
    ".gramdoc",
    ".graphql",
    ".graphqls",
    ".groovy",
    ".gs",
    ".gsh",
    ".gsp",
    ".gsx",
    ".gvy",
    ".gy",
    ".gyp",
    ".gypi",
    ".h",
    ".h++",
    ".handlebars",
    ".hbs",
    ".hcl",
    ".hh",
    ".hocon",
    ".hpp",
    ".hrl",
    ".hs",
    ".htm",
    ".html",
    ".hxx",
    ".ibas",
    ".ifc",
    ".ini",
    ".inl",
    ".ino",
    ".ipp",
    ".irule",
    ".irules",
    ".j2",
    ".java",
    ".javadoc",
    ".jinja",
    ".jinja2",
    ".jl",
    ".js",
    ".jsdoc",
    ".json",
    ".json5",
    ".jsonc",
    ".jsonnet",
    ".jsx",
    ".just",
    ".kconfig",
    ".kdl",
    ".keymap",
    ".ks",
    ".ksh",
    ".kt",
    ".libsonnet",
    ".lisp",
    ".ll",
    ".lp",
    ".lpr",
    ".lsp",
    ".lua",
    ".luau",
    ".m",
    ".m2",
    ".macaulay2",
    ".master",
    ".mermaid",
    ".mesh",
    ".mjs",
    ".mk",
    ".ml",
    ".mli",
    ".mm",
    ".mmd",
    ".mojo",
    ".moo",
    ".ms",
    ".mts",
    ".ncl",
    ".nim",
    ".nix",
    ".odin",
    ".osl",
    ".overlay",
    ".pas",
    ".patch",
    ".pl",
    ".pm",
    ".po",
    ".pot",
    ".pp",
    ".prisma",
    ".proto",
    ".ps1",
    ".psm1",
    ".py",
    ".pyi",
    ".pyw",
    ".qml",
    ".r",
    ".rahit",
    ".rake",
    ".razor",
    ".rb",
    ".rcall",
    ".rchit",
    ".regex",
    ".regexp",
    ".rgen",
    ".rhtml",
    ".rint",
    ".rkt",
    ".rktl",
    ".rmiss",
    ".rs",
    ".rst",
    ".ru",
    ".s",
    ".scala",
    ".scm",
    ".scss",
    ".sh",
    ".sky",
    ".sld",
    ".sls",
    ".smali",
    ".sol",
    ".soql",
    ".sosl",
    ".sps",
    ".ss",
    ".st",
    ".star",
    ".stt",
    ".subs",
    ".substitutions",
    ".sv",
    ".svelte",
    ".svh",
    ".swift",
    ".t",
    ".task",
    ".tcl",
    ".template",
    ".tesc",
    ".tese",
    ".test",
    ".tf",
    ".tm",
    ".toml",
    ".tpp",
    ".trigger",
    ".ts",
    ".tsx",
    ".typ",
    ".v",
    ".vb",
    ".vdb",
    ".vert",
    ".vh",
    ".vhd",
    ".vhdl",
    ".vim",
    ".vsh",
    ".vue",
    ".xhtml",
    ".xml",
    ".xsd",
    ".xsl",
    ".xslt",
    ".yaml",
    ".yml",
    ".zig",
    ".zsh",
    ".🔥",
    "requirements.in",
    "requirements.txt",
];

/// 확장자 없이 이름으로 맡는 파일 — queries/*/lang.json 의 names 합. 문법 읽개처럼 글자 그대로 견준다.
pub const TREE_NAMES: &[&str] = &[
    ".Justfile", ".bash_profile", ".bashrc", ".bumpversion.cfg", ".coveragerc", ".editorconfig", ".exrc", ".flake8",
    ".gitattributes", ".gitconfig", ".gitignore", ".gvimrc", ".isort.cfg", ".justfile", ".mailmap", ".profile",
    ".pylintrc", ".pypirc", ".vimrc", ".zshrc", "BUCK", "BUILD", "CMakeLists.txt", "Capfile", "Config.in",
    "Config.in.host", "Config.in.legacy", "Config.src", "Containerfile", "Dockerfile", "Dockerfile.alpine",
    "Dockerfile.build", "Dockerfile.ci", "Dockerfile.debug", "Dockerfile.dev", "Dockerfile.prod", "Dockerfile.release",
    "Dockerfile.test", "GNUmakefile", "Gemfile", "Guardfile", "JUSTFILE", "Justfile", "Kconfig", "Kconfig.binfmt",
    "Kconfig.board", "Kconfig.cpu", "Kconfig.debug", "Kconfig.defconfig", "Kconfig.defconfig.series", "Kconfig.freezer",
    "Kconfig.hz", "Kconfig.kexec", "Kconfig.locks", "Kconfig.machine", "Kconfig.platforms", "Kconfig.preempt",
    "Kconfig.projbuild", "Kconfig.shield", "Kconfig.soc", "Kconfig.sysbuild", "Kconfig.zephyr", "Makefile",
    "Makefile.include", "Rakefile", "Tiltfile", "WORKSPACE", "_exrc", "_gvimrc", "_vimrc", "application.conf",
    "configure.ac", "configure.in", "constraints.txt", "dune", "dune-project", "dune-workspace", "go.mod", "go.sum",
    "gvimrc", "justfile", "makefile", "pylintrc", "reference.conf", "requirements-ci.txt", "requirements-dev.txt",
    "requirements-docs.txt", "requirements-lint.txt", "requirements-test.txt", "requirements-tests.txt",
    "requirements_dev.txt", "requirements_docs.txt", "requirements_test.txt", "setup.cfg", "vimrc",
];

/// 화면 틀(html · svelte · erb · astro · jinja)과 자료 · 설정(json · ini · css · diff · git 설정) 파일 — 이 파일이 쓴 줄만 닿는 정의 원은
/// 찾기 이름으로만 둔다(`_origin` defs, sites).
/// 지도의 기호 수 · 원 차례 · 대표 파일은 코드끼리의 선으로 정한다 — 이런 파일이 원이 되어도 그 전부터 있던 .js · .rb 파일의 자리는 그대로.
const MARKUP: [&str; 19] = [
    ".html", ".htm", ".xhtml", ".svelte", ".erb", ".rhtml", ".astro", ".j2", ".jinja", ".jinja2",
    ".css", ".json", ".jsonc", ".json5", ".ini", ".diff", ".patch", ".gitignore", ".gitattributes",
];

/// 이름으로 맡는 것 가운데 설정 파일(TREE_NAMES 의 부분)
const MARKUP_NAMES: [&str; 10] = [
    "go.mod", "setup.cfg", ".editorconfig", ".flake8", ".pylintrc", "pylintrc", ".coveragerc", ".isort.cfg", ".pypirc", ".bumpversion.cfg",
];

fn file_name(f: &str) -> &str {
    f.rsplit('/').next().unwrap_or(f)
}

pub fn is_markup(f: &str) -> bool {
    let lower = f.to_ascii_lowercase();
    MARKUP.iter().any(|e| lower.ends_with(e)) || MARKUP_NAMES.contains(&file_name(f))
}

/// 문법 읽개가 읽는 파일인가 — 확장자(작은 글자로 견준다) 또는 파일 이름(글자 그대로)
pub fn is_tree(f: &str) -> bool {
    let lower = f.to_ascii_lowercase();
    TREE.iter().any(|e| lower.ends_with(e)) || TREE_NAMES.contains(&file_name(f))
}

/// 지도에 넣는 코드 파일인가 — CODE 확장자, PHP(.php · .PHP, 옛 사이트에 대문자가 섞여 있다), 문법 읽개 언어.
pub fn is_code(f: &str) -> bool {
    CODE.iter().any(|e| f.ends_with(e)) || crate::readers::is_php(f) || is_tree(f)
}

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub jsx: bool,
    pub recv: bool,
    pub values: bool,
}

impl Rules {
    pub const ALL: Rules = Rules { jsx: true, recv: true, values: true };
    pub fn parse(s: &str) -> Result<Rules, String> {
        let mut r = Rules { jsx: false, recv: false, values: false };
        for w in s.split(',').map(str::trim).filter(|w| !w.is_empty()) {
            match w {
                "jsx" => r.jsx = true,
                "recv" => r.recv = true,
                "values" => r.values = true,
                "none" => {}
                _ => return Err(trf("모르는 규칙 {} (jsx · recv · values · none)", &[&w])),
            }
        }
        Ok(r)
    }
}

/// 줄을 보는 꼴들 — 이름을 넣지 않은 고정 정규식만 쓴다(이름마다 정규식을 만들면 큰 저장소에서 메모리가 수 GB 로 는다).
/// 이름은 글자 찾기로 자리를 잡고, 앞 글자는 손으로, 뒤 꼴은 아래 정규식으로 본다 — conv.py 의 정규식과 같은 뜻.
struct Pats {
    call_tail: Regex,
    recv_tail: Regex,
    modifier: Regex,
    method_tail: Regex,
}

impl Pats {
    fn new() -> Pats {
        let rx = |s: &str| Regex::new(s).expect("fixed pattern");
        Pats {
            call_tail: rx(r"^\s*(?:\[[^\]]*\])?\s*\("),
            recv_tail: rx(r"^\s*\??\.\s*[A-Za-z_$][\w$]*\s*\("),
            modifier: rx(r"^(?:public|private|protected|static|async|override|readonly)\s+"),
            method_tail: rx(r"^\s*(?:<[^>]*>)?\s*\([^)]*\)\s*(?::[^{=]+)?\{\s*$"),
        }
    }
}

fn ascii_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// 파이썬 정규식의 \w(유니코드 글자 · 숫자 · 밑줄)
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// 이름이 나오는 모든 바이트 자리(겹쳐도 다 — 정규식이 모든 시작 자리를 보듯이)
fn occurrences<'a>(t: &'a str, name: &'a str) -> impl Iterator<Item = usize> + 'a {
    let mut from = 0;
    std::iter::from_fn(move || {
        if from > t.len() {
            return None;
        }
        let at = from + t[from..].find(name)?;
        from = at + t[at..].chars().next().map_or(1, char::len_utf8);
        Some(at)
    })
}

/// `이름(` · `이름[T](` — 앞 글자가 [A-Za-z0-9_] 가 아님
fn is_call(t: &str, name: &str, p: &Pats) -> bool {
    occurrences(t, name).any(|i| !t[..i].chars().next_back().is_some_and(ascii_word) && p.call_tail.is_match(&t[i + name.len()..]))
}

/// `이름.메서드(` · `이름?.메서드(` — 앞 글자가 [A-Za-z0-9_.] 가 아님
fn is_recv(t: &str, name: &str, p: &Pats) -> bool {
    occurrences(t, name).any(|i| !t[..i].chars().next_back().is_some_and(|c| ascii_word(c) || c == '.') && p.recv_tail.is_match(&t[i + name.len()..]))
}

/// 줄 전체가 `[꾸밈말 ]이름[<T>](…)[: 타입] {` — 메서드 정의
fn is_method_def(t: &str, name: &str, p: &Pats) -> bool {
    let mut at = t.len() - t.trim_start().len();
    loop {
        if t[at..].starts_with(name) && p.method_tail.is_match(&t[at + name.len()..]) {
            return true;
        }
        match p.modifier.find(&t[at..]) {
            Some(m) => at += m.end(),
            None => return false,
        }
    }
}

/// `<이름` 이 부품 쓰임인가: 바로 앞(빈칸 건너)이 이름 글자 · `$` · `]` 인 자리가 하나라도 있으면 제네릭(`useState<T>`)이라 아니다.
fn is_jsx(t: &str, name: &str) -> bool {
    let (mut ok, mut generic) = (false, false);
    for i in occurrences(t, name) {
        if !t[..i].ends_with('<') || t[i + name.len()..].chars().next().is_some_and(ascii_word) {
            continue;
        }
        let before = &t[..i - 1];
        // (?<![\w$.\])])\s*<이름 : '<' 바로 앞이 빈칸이거나 줄 처음이거나 그 묶음 밖 글자
        if before.chars().next_back().is_none_or(|c| c.is_whitespace() || !(word(c) || "$.])".contains(c))) {
            ok = true;
        }
        // [\w$\]]\s*<이름 : 빈칸을 건너 바로 앞 글자
        if before.trim_end().chars().next_back().is_some_and(|c| word(c) || c == '$' || c == ']') {
            generic = true;
        }
    }
    ok && !generic
}

/// 파일 하나의 줄과 (파이썬이면) 가져오기 줄.
struct Src {
    text: String,
    starts: Vec<usize>, // 줄마다 시작 자리 — 줄마다 String 을 따로 두지 않는다
    imports: BTreeSet<usize>,
}

impl Src {
    fn new(text: String, imports: BTreeSet<usize>) -> Self {
        let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
        Src { text, starts, imports }
    }

    /// 1부터 센 줄(`\n` 으로 나눈 것, 끝의 `\n` 은 빼고).
    fn line(&self, n: usize) -> Option<&str> {
        let s = *self.starts.get(n.checked_sub(1)?)?;
        let e = self.starts.get(n).map_or(self.text.len(), |e| e - 1);
        Some(&self.text[s..e])
    }
}

/// Go 파일의 패키지 변수 줄(`var x` · `var ( … )` 안, 오류 값 정의는 뺌).
fn go_var_lines(lines: &[String]) -> BTreeSet<usize> {
    let (mut out, mut block) = (BTreeSet::new(), false);
    for (i, t) in lines.iter().enumerate() {
        if t.starts_with("var (") {
            block = true;
        } else if block && t.starts_with(')') {
            block = false;
        } else if (t.starts_with("var ") || block) && !t.contains("errors.New(") && !t.contains("fmt.Errorf(") {
            out.insert(i + 1);
        }
    }
    out
}

/// 참조 JSON 여럿을 하나로(정의 번호를 밀어 잇는다). 정의는 `[파일, 줄, 이름, 함수인가, 끝 줄]`, 참조는 `[정의, 파일, 줄, …]`.
/// 넘겨받은 것을 그대로 옮긴다(베끼지 않음 — 큰 저장소는 참조 JSON 만 1억 바이트가 넘는다).
pub fn concat(parts: Vec<Value>) -> (Vec<Value>, Vec<Value>) {
    let (mut defs, mut refs) = (Vec::new(), Vec::new());
    for mut p in parts {
        let off = defs.len() as u64;
        if let Value::Array(d) = p["defs"].take() {
            defs.extend(d);
        }
        let Value::Array(rs) = p["refs"].take() else { continue };
        for mut r in rs {
            let Some(a) = r.as_array_mut() else { continue };
            if let Some(d) = a.first().and_then(Value::as_u64) {
                a[0] = json!(d + off);
            }
            refs.push(r);
        }
    }
    (defs, refs)
}

/// 파일마다 원 하나(지도의 파일 노드).
pub fn file_nodes(files: &[String]) -> Vec<Value> {
    files.iter().map(|f| file_node(f, "code")).collect()
}

/// 읽개가 읽지 않는 파일의 원 · 정의 표지(file_type) — 기호로 세지 않고, 글을 훑는 선 · 시험 판별에서 뺀다.
pub const UNREAD: &str = "unread";

/// 읽개가 읽지 않는 파일의 원(지도에 있다는 것만).
pub fn unread_nodes(files: &[String]) -> Vec<Value> {
    files.iter().map(|f| file_node(f, UNREAD)).collect()
}

fn file_node(f: &str, kind: &str) -> Value {
    json!({"id": f, "label": f.rsplit('/').next().unwrap_or(f), "source_file": f, "file_type": kind})
}

/// 쓰임 갈래 이름 가운데 고정된 것 — 참조마다 짓지 않게 한 번만 짓는다. 지도 자료 글이라 늘 한국어이고(`kof`), 사람에게 보일 때만 `i18n::show` 가 옮긴다.
pub(crate) struct Names {
    pub(crate) std_iface: String,
    pub(crate) other: String,
    by_value: String,
    recv: String,
    jsx: String,
}

pub(crate) fn names() -> &'static Names {
    static NAMES: std::sync::OnceLock<Names> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| Names {
        std_iface: kof("표준 인터페이스 구현(안 그림)", &[]),
        other: kof("그 밖의 쓰임(안 그림)", &[]),
        by_value: kof("값으로 넘김", &[]),
        recv: kof("받는 쪽 부름", &[]),
        jsx: kof("JSX 부품", &[]),
    })
}

/// 표 한 줄을 탭으로 나눈 칸들 — 줄마다 Vec 을 만들지 않고 몸 안 배열에 담는다(아홉 칸까지, 표의 칸은 여덟 이하). 쓰임 표 · 정의 표를 줄마다 읽는 곳이 쓴다.
pub(crate) struct Cols<'a> {
    v: [&'a str; 9],
    n: usize,
}

impl<'a> Cols<'a> {
    pub(crate) fn of(row: &'a str) -> Cols<'a> {
        let mut v = [""; 9];
        let mut n = 0;
        for part in row.split('\t').take(9) {
            v[n] = part;
            n += 1;
        }
        Cols { v, n }
    }

    pub(crate) fn all(&self) -> &[&'a str] {
        &self.v[..self.n]
    }
}

/// 타입을 아는 읽개(문법 읽기 + 엔진)가 낸 쓰임 표 → 정의 노드와 선.
/// 한 줄 = `쓴 파일 \t 줄 \t 정의 파일 \t 이름 \t 종류 [\t 정의 줄 [\t 등급 \t 이은 방식]]` (채점기 eval.py 와 같은 꼴, `#` 줄은 건너뜀).
/// 등급은 문법만 읽는 읽개(code-lanes-tsread)가 단다 — EXTRACTED 만 지도에 그리고(mapbuild::link_ok), INFERRED · AMBIGUOUS 는 graph.json 에만 남긴다. 없으면 EXTRACTED.
/// 종류가 이미 타입으로 갈렸으니 원문 줄을 다시 보지 않는다: 부름 · 화면 부품 · 넘긴 함수 · 패키지 변수 · 인터페이스 구현(`dispatch`) → `calls`,
/// `import` → `imports_from`, 나머지(타입 · 상수 · 칸 · 오류 값 · 표준 인터페이스 구현 `dispatch-std` …)는 안 그린다. 같은 파일 · 지도 밖 파일은 선이 아니다.
///
/// tables = (문법 읽개(code-lanes-tsread)가 낸 표인가, 표) — 차례대로 한 표처럼 읽는다(설정 · 모듈이 겹친 줄은 한 번만).
/// 문법 읽개의 줄은 다른 읽개 몫 파일도 가리킨다(설정 밖 .ts · .mjs 가 tsconfig 안 .ts 를 부름). 그 읽개가 정의 줄 없는 원(`a.ts#f`)을 만들었으면
/// 그 원으로 잇는다 — 정의 하나가 두 원(`a.ts#f` · `a.ts#f#3`)으로 갈리지 않게. 어느 정의인지 확실할 때만이다(join, def_list = 정의 목록).
///
/// server(새 띄우기) 면 인터페이스를 펼친 `dispatch` 줄의 선에 이은 방식 "dispatch" 를 단다 — 색인이 '?' 로 본다(지도 선 · 등급은 그대로).
pub fn sites<S: std::hash::BuildHasher + Sync>(have: &std::collections::HashSet<&str, S>, quiet: &std::collections::HashSet<&str, S>, tables: &[(bool, &str)], def_list: &str, kinds: &mut Vec<(String, usize)>, server: bool) -> (Vec<Value>, Vec<Value>) {
    let mut links = Vec::new();
    let defs = sites_into(have, quiet, tables, def_list, kinds, server, |l| links.push(l.value()));
    let nodes = defs
        .into_iter()
        .map(|(id, d)| {
            let mut n = json!({"id": id, "label": d.label(), "source_file": d.file, "file_type": "code"});
            if d.markup {
                n["_origin"] = json!(DEF_ORIGIN); // 화면 틀만 닿는 정의 — 찾기 이름(지도 기호 수에 세지 않음)
            }
            n
        })
        .collect();
    (nodes, links)
}

/// sites 가 내는 선 한 줄 — `Value` 로도 글로도 만들 수 있게 값만 담는다(`value` · 글은 `textasm`)
pub(crate) struct SiteLink<'a> {
    pub(crate) from: &'a str,
    pub(crate) id: &'a str,
    pub(crate) rel: &'static str,
    pub(crate) grade: &'a str,
    pub(crate) line: &'a str,
    /// 이은 방식(strategy) — 표의 여덟째 칸, 없으면 새 띄우기의 `dispatch`
    pub(crate) how: Option<&'a str>,
    /// `include-any` — 한 줄이 여러 파일로 가는 후보
    pub(crate) any: bool,
}

impl SiteLink<'_> {
    fn value(&self) -> Value {
        let mut link = json!({"source": self.from, "target": self.id, "relation": self.rel, "confidence": self.grade, "source_file": self.from, "source_location": format!("L{}", self.line)});
        if let Some(how) = self.how {
            link["strategy"] = json!(how);
        }
        if self.any {
            link["any"] = json!(true); // 지도 무게는 (쓴 줄, 받는 원)마다 한 번만 센다(mapbuild)
        }
        link
    }
}

/// sites 가 선이 닿는 정의 원마다 모은 것 — 원 id 로 정렬된다
pub(crate) struct SiteDef {
    pub(crate) file: String,
    pub(crate) name: String,
    /// 부르는 것인가(이름표에 `()`)
    pub(crate) call: bool,
    /// 화면 틀 파일의 줄만 닿는가
    pub(crate) markup: bool,
}

impl SiteDef {
    pub(crate) fn label(&self) -> String {
        if self.call { format!("{}()", self.name) } else { self.name.clone() }
    }
}

/// sites — 선은 하나씩 `sink` 에 넘기고, 선이 닿는 정의 원을 id 순으로 돌려준다.
pub(crate) fn sites_into<S: std::hash::BuildHasher + Sync>(have: &std::collections::HashSet<&str, S>, quiet: &std::collections::HashSet<&str, S>, tables: &[(bool, &str)], def_list: &str, kinds: &mut Vec<(String, usize)>, server: bool, sink: impl FnMut(&SiteLink)) -> std::collections::BTreeMap<String, SiteDef> {
    sites_on(local_threads(), SPLIT_BYTES, have, quiet, tables, def_list, kinds, server, sink)
}

/// sites_into — 읽는 실 수와 잘라 읽는 표 크기를 정해 돌린다(시험이 어느 쪽으로 돌려도 같은 답인지 본다)
#[allow(clippy::too_many_arguments)] // sites 의 몫들에 실 수와 자르는 크기
fn sites_on<S: std::hash::BuildHasher + Sync>(threads: usize, split: usize, have: &std::collections::HashSet<&str, S>, quiet: &std::collections::HashSet<&str, S>, tables: &[(bool, &str)], def_list: &str, kinds: &mut Vec<(String, usize)>, server: bool, mut sink: impl FnMut(&SiteLink)) -> std::collections::BTreeMap<String, SiteDef> {
    let mut count = |k: &str| match kinds.iter_mut().find(|(n, _)| n == k) {
        Some(e) => e.1 += 1,
        None => kinds.push((k.to_string(), 1)),
    };
    // 큰 표는 줄 경계에서 잘라 여러 실이 읽는다(줄 하나하나의 읽기는 서로 닿지 않는다). 걸러내기 · 세기 · 정의 원 모으기는 아래에서 표 차례대로 한 실이 한다.
    let pieces = split_tables(tables, threads, split);
    let joined = par_ordered(&pieces, threads, |&(grammar, t)| if grammar { Default::default() } else { join_pairs(have, rows_of(t)) });
    let mut join: crate::xref::FxSet<(&str, &str)> = Default::default();
    for j in joined {
        join.extend(j);
    }
    let join = join_trim(join, def_list);
    let recs = par_ordered(&pieces, threads, |&(grammar, t)| read_piece(grammar, t, have, quiet, &join, server));
    // 정의 원 id → (파일, 이름, 부르는 것인가, 화면 틀 파일의 줄만 닿는가)
    let mut defs = std::collections::BTreeMap::<String, SiteDef>::new();
    let mut seen: crate::xref::FxSet<(&str, &str, &str, &str)> = Default::default();
    seen.reserve(recs.iter().map(Vec::len).sum());
    let by = || pieces.iter().zip(&recs).flat_map(|(p, recs)| recs.iter().map(|r| (p.0, r)));
    fn call<'r>(r: &Rec<'r>) -> Option<(&'r str, &'r str, &'r str)> {
        r.def.filter(|(_, name)| two_readers_call(r.from, r.rel, name)).map(|(_, name)| (r.from, r.line, name))
    }
    let settled: crate::xref::FxSet<(&str, &str, &str)> = by().filter(|(grammar, _)| !grammar).filter_map(|(_, r)| call(r)).collect();
    for (grammar, r) in by() {
        if grammar && r.grade != "EXTRACTED" && !settled.is_empty() && call(r).is_some_and(|at| settled.contains(&at)) {
            continue;
        }
        if !seen.insert((r.from, r.line, r.id.as_str(), r.rel)) {
            continue;
        }
        if r.rel.is_empty() {
            // 표준 라이브러리 인터페이스(io.Writer …) 구현 선은 CHA 로는 헛선이 섞여(한 Go 저장소에서 48 중 17) 바로 긋지 않는다.
            // 값 흐름(VTA)으로 확인된 것만 `dispatch` 로 다시 넣으면 그린다.
            count(if r.kind == "dispatch-std" { &names().std_iface } else { &names().other });
            continue;
        }
        if r.grade == "EXTRACTED" {
            count(r.kind);
        } else {
            count(&kof("{}({} · 안 그림)", &[&r.kind, &r.grade]));
        }
        if let Some((to, name)) = r.def {
            let d = defs.entry(r.id.clone()).or_insert_with(|| SiteDef { file: to.to_string(), name: name.to_string(), call: false, markup: true });
            d.call |= matches!(r.kind, "call" | "jsx" | "funcval" | "dispatch");
            d.markup &= is_markup(r.from);
        }
        sink(&SiteLink { from: r.from, id: &r.id, rel: r.rel, grade: r.grade, line: r.line, how: r.how, any: r.kind == "include-any" });
    }
    defs
}

/// 두 읽개가 함께 읽는 부름 자리인가 — PHP 는 readers/php 와 문법 읽개가 같이 읽는다(build 의 Lang::Tree). readers/php 가 include 사슬로 하나를 짚은
/// 자리(파일 · 줄 · 이름)에서는 문법 읽개의 짐작(EXTRACTED 가 아닌 줄 — 같은 이름의 다른 정의)을 버린다. 갈아 끼우는 모음(asmcache)도 이 규칙을 쓴다.
pub(crate) fn two_readers_call(from: &str, rel: &str, name: &str) -> bool {
    rel == "calls" && !name.is_empty() && crate::readers::is_php(from)
}

/// 이 크기(바이트) 이상의 표 글만 잘라 여러 실이 읽는다 — 작은 표는 실을 띄우는 값이 더 든다
const SPLIT_BYTES: usize = 4 << 20;

/// 표의 줄들(빈 줄 · `#` 줄 빼고)
fn rows_of(t: &str) -> impl Iterator<Item = &str> {
    t.lines().filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// 큰 표를 줄 경계에서 자른 조각들(표 차례 · 줄 차례 그대로) — 작으면 표 그대로
fn split_tables<'a>(tables: &[(bool, &'a str)], threads: usize, split: usize) -> Vec<(bool, &'a str)> {
    let total: usize = tables.iter().map(|t| t.1.len()).sum();
    if threads < 2 || total < split {
        return tables.to_vec();
    }
    let want = (total / (threads * 4)).max(split / 4).max(1);
    let mut out = Vec::new();
    for &(grammar, text) in tables {
        let mut rest = text;
        while rest.len() > want + want / 2 {
            // 줄바꿈 바로 뒤에서 자른다(줄바꿈은 한 바이트 글자라 글자 가운데를 자르지 않는다)
            let cut = rest.as_bytes()[want..].iter().position(|&b| b == b'\n').map_or(rest.len(), |i| want + i + 1);
            let (head, tail) = rest.split_at(cut);
            out.push((grammar, head));
            rest = tail;
        }
        out.push((grammar, rest));
    }
    out
}

/// 일감 조각들을 `threads` 개 실이 나눠 하고 결과를 조각 차례로 돌려준다
fn par_ordered<A: Sync, R: Send>(items: &[A], threads: usize, work: impl Fn(&A) -> R + Sync) -> Vec<R> {
    if threads < 2 || items.len() < 2 {
        return items.iter().map(work).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(Vec::<(usize, R)>::with_capacity(items.len()));
    std::thread::scope(|sc| {
        for _ in 0..threads.min(items.len()) {
            sc.spawn(|| loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some(item) = items.get(k) else { break };
                let r = work(item);
                done.lock().unwrap_or_else(|e| e.into_inner()).push((k, r));
            });
        }
    });
    let mut out = done.into_inner().unwrap_or_else(|e| e.into_inner());
    out.sort_by_key(|(k, _)| *k);
    out.into_iter().map(|(_, r)| r).collect()
}

/// sites 가 한 줄에서 얻는 것 — 걸러내기를 지난 줄만. 같은 줄 거르기(seen)와 세기 · 정의 원 모으기는 표 차례로 한 실이 한다.
struct Rec<'a> {
    from: &'a str,
    line: &'a str,
    id: String,
    rel: &'static str,
    kind: &'a str,
    grade: &'a str,
    how: Option<&'a str>,
    /// 정의 원이 되는 (정의 파일, 이름) — 이름이 빈 줄 · 그리지 않는 줄은 None
    def: Option<(&'a str, &'a str)>,
}

/// 표 조각의 줄들을 읽는다 — sites 의 줄 읽기(위 걸러내기 · id 만들기)
fn read_piece<'a, S: std::hash::BuildHasher>(grammar: bool, text: &'a str, have: &std::collections::HashSet<&str, S>, quiet: &std::collections::HashSet<&str, S>, join: &crate::xref::FxSet<(&str, &str)>, server: bool) -> Vec<Rec<'a>> {
    let mut out = Vec::new();
    for row in rows_of(text) {
        let c = Cols::of(row);
        let c = c.all();
        let [from, line, to, name, kind, ..] = c[..] else { continue };
        // 읽지 않는 파일(quiet)은 가져오기 줄만 가리킬 수 있다 — 안에 무엇이 있는지 모르므로 부름은 없다
        // (`<img src={logo}>` 가 부름 줄로 나와도 svg 를 부르는 것이 아니다. 가져오기 줄은 따로 있다).
        // 문법 읽개가 아닌 줄은 이름 없이 파일 자체를 가리키는 것만(TS 읽개가 적은 경로 그대로 낸 것 · 실행 때 불러오는 import())
        let unread = !have.contains(to);
        let whole_import = (grammar && relation(kind) == "imports_from") || (kind == "import" && name.is_empty());
        if from == to || !have.contains(from) || (unread && !(whole_import && quiet.contains(to))) {
            continue;
        }
        let name = if unread || (grammar && to_whole_file(from, kind, c.get(7))) { "" } else { name };
        let rel = relation(kind);
        // 이름이 빈 줄(읽지 않은 파일 · 점으로 시작하는 파일)은 파일 자체를 가리킨다 — 원은 파일 원 그대로
        let id = match c.get(5).filter(|l| !l.is_empty() && !(grammar && join.contains(&(to, name)))) {
            _ if name.is_empty() => to.to_string(),
            Some(l) => format!("{to}#{name}#{l}"),
            None => format!("{to}#{name}"),
        };
        let grade = c.get(6).copied().filter(|g| matches!(*g, "INFERRED" | "AMBIGUOUS")).unwrap_or("EXTRACTED");
        let how = c.get(7).copied().filter(|s| !s.is_empty()).or(if server && kind == "dispatch" { Some("dispatch") } else { None });
        out.push(Rec { from, line, id, rel, kind, grade, how, def: (!name.is_empty()).then_some((to, name)) });
    }
    out
}

/// 부름이 아닌 쓰임(타입 · 상수 · 칸 · 오류 값 · 그 밖) 줄 → 파일 → 정의 파일. 지도에 안 그리고 색인의 파일 사이 수에만 쓴다
/// (graph.json 의 use_links — 새 띄우기만). 후보(AMBIGUOUS)는 뺀다. 다시 내보내기만 하는 쌍은 relation = re_exports.
pub fn use_links<S: std::hash::BuildHasher>(have: &std::collections::HashSet<&str, S>, tables: &[(bool, &str)]) -> Vec<Value> {
    use_pairs(have, tables)
        .into_iter()
        .map(|((from, to), (sure, again))| {
            let mut link = json!({"source": from, "target": to, "confidence": if sure { "EXTRACTED" } else { "INFERRED" }});
            if again {
                link["relation"] = json!("re_exports");
            }
            link
        })
        .collect()
}

/// use_links 의 쌍들 — (쓴 파일, 정의 파일) → (확실한가, 다시 내보내기뿐인가), 쌍 순서대로
pub(crate) fn use_pairs<'a, S: std::hash::BuildHasher>(have: &std::collections::HashSet<&str, S>, tables: &[(bool, &'a str)]) -> std::collections::BTreeMap<(&'a str, &'a str), (bool, bool)> {
    let mut got = std::collections::BTreeMap::<(&str, &str), (bool, bool)>::new();
    for row in tables.iter().flat_map(|(_, t)| t.lines().filter(|l| !l.starts_with('#'))) {
        let c = Cols::of(row);
        let c = c.all();
        let [from, _, to, _, kind @ ("type" | "const" | "field" | "errvar" | "use" | "reexport"), ..] = c[..] else { continue };
        let grade = c.get(6).copied().unwrap_or("");
        if from != to && have.contains(from) && have.contains(to) && grade != "AMBIGUOUS" {
            let pair = got.entry((from, to)).or_insert((false, true));
            pair.0 |= grade != "INFERRED";
            pair.1 &= kind == "reexport";
        }
    }
    got
}

/// 문법 읽개의 줄이 그 안의 이름이 아니라 파일 자체를 가리키는가 — 파일을 통째로 옮기거나 끼우는 가져오기, 그리고 화면 조각(`Icon.vue`)의 부름(how = component).
/// 조각 줄의 이름은 쓰는 쪽이 붙인 이름이라(`import Link from './LinkCard.astro'`) 이름마다 원을 만들면 부르는 곳이 갈린다
pub(crate) fn to_whole_file(from: &str, kind: &str, how: Option<&&str>) -> bool {
    how == Some(&"component") || kind == "import" && takes_whole_files(from)
}

/// 가져오기가 늘 파일 통째인 파일 — Dockerfile(COPY · ADD) · CMake(include · add_subdirectory) · go.mod(replace) · 패치 · git 설정.
fn takes_whole_files(from: &str) -> bool {
    let base = file_name(from);
    matches!(base, "Dockerfile" | "Containerfile" | "CMakeLists.txt" | "go.mod" | ".gitattributes" | ".gitignore")
        || base.starts_with("Dockerfile.")
        || [".dockerfile", ".cmake", ".patch", ".diff"].iter().any(|e| base.ends_with(e))
}

/// 쓰임 종류 → 선 종류("" 는 그리지 않음)
pub(crate) fn relation(kind: &str) -> &'static str {
    match kind {
        "call" | "jsx" | "funcval" | "pkgvar" | "dispatch" | "recv" => "calls", // recv = 받는 쪽 이름(usersApi.list() 의 usersApi)을 만든 파일
        "import" | "include-any" => "imports_from", // include-any = 실행 때 정해지는 경로의 후보 하나(PHP 스킨 등) — 한 줄이 여러 파일로 간다
        _ => "",
    }
}

/// join — 문법 읽개 줄이 정의 줄을 떼고 `파일#이름` 원으로 이을 (파일, 이름)(`join_pairs` 로 모으고 `join_trim` 으로 거른다): 다른 읽개의 줄이 정의 줄 없이 그 원을 만들고(TS · Python · Rust 읽개),
/// 정의 목록에서 그 파일의 그 이름이 둘 이상이 아닌 것. 둘 이상이면 어느 정의인지 알 수 없는 원이라 잇지 않는다(문법 읽개가 짚은 줄의 원 `파일#이름#줄`).
/// 줄 있는 원(golite · PHP 읽개 · 컴파일러 참조)은 따로 이을 것이 없다 — 정의 줄이 같으면 id 가 같고, 다르면 잇지 않는다. 한 줄 옆은 흔히 다른 정의다
/// (한 줄짜리 메서드가 붙어 있는 꼴). golite 와 문법 읽개는 둘 다 이름이 적힌 줄을 정의 줄로 낸다.
///
/// 첫 걸음 — 다른 읽개의 줄이 정의 줄 없이 원을 만드는 (파일, 이름). 줄마다 따로 정해지므로 표를 나눠 읽은 것을 합쳐도 된다.
fn join_pairs<'a, S: std::hash::BuildHasher>(have: &std::collections::HashSet<&str, S>, rows: impl Iterator<Item = &'a str>) -> crate::xref::FxSet<(&'a str, &'a str)> {
    let mut join = crate::xref::FxSet::default();
    for row in rows {
        let c = Cols::of(row);
        let c = c.all();
        let [from, _, to, name, kind, ..] = c[..] else { continue };
        // sites 가 원을 만드는 줄(다른 파일 · 지도 안 · 그리는 종류)만
        if from != to && have.contains(from) && have.contains(to) && !relation(kind).is_empty() && c.get(5).is_none_or(|l| l.is_empty()) {
            join.insert((to, name));
        }
    }
    join
}

/// join 의 둘째 걸음 — 정의 목록에서 그 파일의 그 이름이 둘 이상이면 어느 정의인지 알 수 없어 뺀다
fn join_trim<'a>(mut join: crate::xref::FxSet<(&'a str, &'a str)>, defs: &'a str) -> crate::xref::FxSet<(&'a str, &'a str)> {
    let mut once = crate::xref::FxSet::default();
    for row in defs.lines() {
        let c = Cols::of(row);
        let c = c.all();
        let [file, _, kind, name, _, lang, ..] = c[..] else { continue };
        // 함수를 담은 이름(held)은 세지 않는다 — 같은 이름의 진짜 함수 하나에 잇던 줄이 갈리지 않게
        if sym_of(kind, lang).is_some() && c.get(7) != Some(&HELD) && !once.insert((file, name)) {
            join.remove(&(file, name));
        }
    }
    join
}

/// 같은 파일 안 부름(`code-lanes-tsread defs --local`, 8칸 쓰임 표) → graph.json 의 local_links. add_defs 뒤에 부른다.
/// links 에 넣지 않으므로 지도 선은 그대로다(색인만 읽는다). 대상은 (파일, 정의 줄, 끝 이름)이 같은 `_callable` 원 —
/// 원 id 의 줄은 꾸밈 줄일 수 있어 id 로 찾지 않는다. 후보(AMBIGUOUS)는 그 등급 그대로 담고, 부른 쪽은 파일 원이다(색인이 담은 함수로 바꾼다).
pub fn local_links(graph: &Value, local_tsv: &str) -> Vec<Value> {
    local_links_on(graph, local_tsv, local_threads())
}

/// 같은 파일 부름 표에서 Go 의 부름을 타입을 푼 읽개(code-lanes-golite -local)의 답으로 바꾼다 — 문법 읽개는 타입을 모르는 변수
/// (`cmd.execute(…)`) · 부름 결과(`c.Root().Usage()`)로 부른 자리를 긋지 못하고, 매개변수가 함수 이름을 가린 부름을 함수로 잇는다.
/// 바꾸는 것은 그 읽개가 답을 낸 부름(줄 · 이름)뿐이다: `call` · `funcval`(함수를 담은 꾸러미 변수를 값으로 건넸다) = 이 정의다, `away` = 이 파일의 것이 아니다. 답이 없는 부름은 문법 읽개 것 그대로 —
/// 고치는 중이라 문법이 깨진 파일은 깨진 곳 뒤의 부름을 타입 읽개가 읽지 못한다.
pub fn exact_local<'a>(tables: &[(bool, &str)], local: &'a str) -> std::borrow::Cow<'a, str> {
    let is_go = |row: &str| row.split('\t').next().is_some_and(|f| f.ends_with(".go"));
    // 쓴 파일 = 정의 파일인 줄인가 — 표의 대부분은 다른 파일로 가는 줄이라 칸을 다 가르기 전에 앞만 보고 넘긴다
    let same_file = |row: &str| row.split_once('\t').is_some_and(|(from, rest)| rest.split('\t').nth(1) == Some(from));
    let mut out = String::new();
    let mut told: crate::xref::FxSet<(&str, &str, &str)> = Default::default();
    // 다른 언어의 큰 표는 첫 줄만 보고 넘긴다(읽개마다 표가 따로다)
    for (_, t) in tables.iter().filter(|(grammar, t)| !grammar && t.lines().next().is_some_and(is_go)) {
        for row in t.lines().filter(|r| same_file(r)) {
            let c = Cols::of(row);
            let [from, line, _, name, kind @ ("call" | "funcval" | "away"), at] = c.all()[..] else { continue };
            told.insert((from, line, name));
            if kind != "away" {
                out.extend([from, "\t", line, "\t", from, "\t", name, "\tcall\t", at, "\tINFERRED\tsame-file\n"]);
            }
        }
    }
    if told.is_empty() {
        return local.into();
    }
    let known = |row: &str| {
        let mut c = row.split('\t');
        let (Some(from), Some(line), _, Some(name)) = (c.next().filter(|f| f.ends_with(".go")), c.next(), c.next(), c.next()) else { return false };
        told.contains(&(from, line, last_part(name)))
    };
    for row in local.lines().filter(|r| !known(r)) {
        out.push_str(row);
        out.push('\n');
    }
    out.into()
}

/// 같은 파일 부름 한 줄이 가리키는 (부른 파일, 줄, 대상 원 id) — 줄 하나만 보므로 줄들을 나눠 돌려도 된다
pub(crate) type LocalKey<'a> = (&'a str, u64, &'a str);

/// 이름의 마지막 조각(`a.b.c` → `c`)
pub(crate) fn last_part(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// 같은 파일 부름 표의 한 줄 → (가리키는 곳, 등급)(대상 원을 못 찾았거나 이 표의 줄이 아니면 None)
fn local_hit<'a>(at: &crate::xref::FxMap<LocalKey<'a>, &'a str>, row: &'a str) -> Option<(LocalKey<'a>, &'static str)> {
    let c = Cols::of(row);
    let c = c.all();
    let [from, line, to, name, "call", defline, grade, ..] = c[..] else { return None };
    if from != to || !matches!(grade, "INFERRED" | "EXTRACTED" | "AMBIGUOUS") {
        return None;
    }
    let grade = if grade == "AMBIGUOUS" { "AMBIGUOUS" } else { "INFERRED" };
    let (Ok(line), Ok(defline)) = (line.parse::<u64>(), defline.parse::<u64>()) else { return None };
    let id = *at.get(&(to, defline, last_part(name)))?;
    Some(((from, line, id), grade))
}

/// 같은 파일 부름 선의 값(색인이 담은 함수로 바꾼다)
fn local_value(key: LocalKey, grade: &str) -> Value {
    let (from, line, id) = key;
    json!({"source": from, "target": id, "relation": "calls", "confidence": grade, "source_location": format!("L{line}")})
}

/// 정의 줄에서 (파일, 줄, 끝 이름) → 원 id 를 찾는 자리를 만든다 — 노드마다 (id, 파일, 이름표, 위치 "L줄")
pub(crate) fn local_at<'a>(callables: impl Iterator<Item = (&'a str, &'a str, &'a str, u64)>) -> crate::xref::FxMap<LocalKey<'a>, &'a str> {
    let mut at: crate::xref::FxMap<LocalKey, &str> = Default::default();
    for (id, file, label, line) in callables {
        let name = label.trim_start_matches('.').trim_end_matches("()");
        at.entry((file, line, last_part(name))).or_insert(id);
    }
    at
}

/// local_links — 표 줄을 `threads` 몫으로 나눠 선을 찾는다(줄 차례대로 모으고 같은 (파일, 줄, 대상)은 처음 것만 남기므로 한 실로 돌린 것과 같다).
pub(crate) fn local_hits<'a>(at: &crate::xref::FxMap<LocalKey<'a>, &'a str>, local_tsv: &'a str, threads: usize) -> Vec<(LocalKey<'a>, &'static str)> {
    // 작은 표는 한 실로(실을 띄우는 값이 더 든다)
    let rows: Vec<&str> = local_tsv.lines().collect();
    let parts: Vec<Vec<(LocalKey, &'static str)>> = if threads < 2 || rows.len() < 4096 {
        vec![rows.iter().filter_map(|row| local_hit(at, row)).collect()]
    } else {
        std::thread::scope(|sc| {
            let jobs: Vec<_> = rows.chunks(rows.len().div_ceil(threads)).map(|chunk| sc.spawn(|| chunk.iter().filter_map(|row| local_hit(at, row)).collect::<Vec<_>>())).collect();
            jobs.into_iter().map(|j| j.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
        })
    };
    let mut seen = crate::xref::FxSet::default();
    parts.into_iter().flatten().filter(|(key, _)| seen.insert(*key)).collect()
}

pub(crate) fn local_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |p| p.get()).min(6)
}

fn local_links_on(graph: &Value, local_tsv: &str, threads: usize) -> Vec<Value> {
    let callables = graph["nodes"].as_array().into_iter().flatten().filter(|n| n["_callable"] == true).filter_map(|n| {
        let line = n["source_location"].as_str().and_then(|l| l.strip_prefix('L')).and_then(|l| l.parse().ok());
        Some((n["id"].as_str()?, n["source_file"].as_str()?, n["label"].as_str().unwrap_or(""), line?))
    });
    let at = local_at(callables);
    crate::build::lap("local:at");
    local_hits(&at, local_tsv, threads).into_iter().map(|(key, grade)| local_value(key, grade)).collect()
}

/// 정의 목록(code-lanes-tsread defs)에서만 온 원과 화면 틀(MARKUP)의 줄만 닿는 원의 `_origin` — 지도(mapbuild)는 이 원을 파일의 기호 수에 세지 않는다.
/// build 그래프의 기호 수는 그 전처럼 파일 원 + 코드 파일의 선이 닿는 정의만이다(지도의 원 차례 · 대표 파일이 바뀌지 않게).
pub const DEF_ORIGIN: &str = "defs";

/// 찾기 이름이 되는 정의의 갈래 — 색인(xref)의 함수(`이름()`) · 메서드(`.이름()`) · 클래스(`_callable_class`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Sym {
    Func,
    Method,
    Class,
}

/// 정의 표 한 줄의 갈래. 넣지 않는 것: module(이름공간 — C++ namespace · Rust mod 는 파일마다 되풀이) · const ·
/// proto(C · C++ 선언 — 정의는 따로 있다), JS · TS 의 type(맨 위 객체 글 `const api = {…}` — 타입이 아니다).
pub(crate) fn sym_of(kind: &str, lang: &str) -> Option<Sym> {
    match kind {
        "function" | "macro" => Some(Sym::Func),
        "method" => Some(Sym::Method),
        "class" | "interface" => Some(Sym::Class),
        "type" if lang == "scss" => Some(Sym::Func), // @mixin — 부르는 것(@include)이고 제 몸에서 다른 것을 부른다. 읽개는 @function 과 가르려고 type 으로 적는다
        "type" if !matches!(lang, "javascript" | "typescript" | "tsx") => Some(Sym::Class), // Go `type ID string` 도 클래스
        _ => None,
    }
}

/// 정의 표 여덟째 칸이자 원의 `_listed` — 함수를 담은 이름(`var h = wrap(func…)` · `load: () => …`). 찾기 · 부르는 곳 · parts 에서 함수로 다루되(`_callable`),
/// 같은 이름의 진짜 함수가 있으면 그쪽이 먼저다: 이름만으로 짝을 짓거나 '저장소에 하나' 를 셀 때 끼지 않는다.
pub(crate) const HELD: &str = "held";

/// 찾기(find)가 함수 · 클래스 뒤에 나열하는 정의의 이름표 — 부름의 과녁이 아니고 이름만 나열한다. `proto`(몸 없는 선언) · `value`(변수 · 상수 · enum 원소 ·
/// 값 매크로) · `alias`(형 별칭)는 늘, `const` · `module` · `type` 은 읽개가 `listed` 표시를 단 것만(표 여덟째 칸). 이미 함수 · 클래스인 정의는 여기에 들지 않는다.
/// 이름표(`spec` · `local` · `module` · `type` · `value`)는 한 낱말 ASCII — 찾기 답의 종류 칸이 된다(`alias` 는 `type` 으로 보인다 — 이름만 맞아도 답이 끝나지 않는 이름이라 따로 적는다).
pub(crate) fn listed_of(kind: &str, lang: &str, marked: bool) -> Option<&'static str> {
    if sym_of(kind, lang).is_some() {
        return None;
    }
    match kind {
        "proto" => Some("spec"),
        "const" if marked => Some("local"),
        "module" if marked => Some("module"),
        "type" if marked => Some("type"),
        "alias" => Some("alias"),
        "value" => Some("value"),
        _ => None,
    }
}

/// 나열 전용 정의 하나 — (파일, 줄, 이름, 이름표, 끝 줄, 담는 곳)
pub(crate) type Listed<'a> = (&'a str, u64, &'a str, &'static str, Option<u64>, &'a str);

pub(crate) struct Def<'a> {
    pub(crate) line: u64,
    pub(crate) sym: Sym,
    pub(crate) name: &'a str,
    /// 맨 위 정의(담는 곳 없음) — 이름만으로 가져오거나 값으로 넘길 수 있다
    top: bool,
    /// 마지막 줄 · 담는 곳 — 정의 표에 일곱째 칸(`defs --ends`)이 있을 때만 원에 적는다
    pub(crate) end: Option<u64>,
    pub(crate) owner: &'a str,
    /// 함수를 담은 변수 · 열쇠다(HELD)
    pub(crate) held: bool,
}

impl Def<'_> {
    /// 정의의 이름표 — 함수 `이름()` · 메서드 `.이름()` · 클래스 `이름`
    pub(crate) fn label(&self) -> String {
        match self.sym {
            Sym::Func => format!("{}()", self.name),
            Sym::Method => format!(".{}()", self.name),
            Sym::Class => self.name.to_string(),
        }
    }
}

/// 정의 표 → 파일별 정의들(표 차례) — 이름이 비었거나 지도 밖 파일의 줄은 건너뛴다.
/// listed 면 나열 전용 정의(`listed_of`)도 표 차례대로 모아 돌려준다 — 함수 · 클래스가 아니라 파일별 정의에는 들지 않는다
pub(crate) fn parse_defs<'a, S: std::hash::BuildHasher>(have: &std::collections::HashSet<&str, S>, tsv: &'a str, listed: bool) -> (crate::xref::FxMap<&'a str, Vec<Def<'a>>>, Vec<Listed<'a>>) {
    let mut by_file: crate::xref::FxMap<&str, Vec<Def>> = Default::default();
    let mut only_listed: Vec<Listed> = Vec::new();
    for row in tsv.lines() {
        let c = Cols::of(row);
        let c = c.all();
        let [file, line, kind, name, container, lang, ref more @ ..] = c[..] else { continue };
        let Ok(line) = line.parse::<u64>() else { continue };
        let Some(sym) = sym_of(kind, lang) else {
            if let (true, false, true, Some(label)) = (listed, name.is_empty(), have.contains(file), listed_of(kind, lang, more.get(1) == Some(&"listed"))) {
                only_listed.push((file, line, name, label, more.first().and_then(|e| e.parse().ok()), container));
            }
            continue;
        };
        if !name.is_empty() && have.contains(file) {
            let end = more.first().and_then(|e| e.parse().ok());
            by_file.entry(file).or_default().push(Def { line, sym, name, top: container.is_empty(), end, owner: container, held: more.get(1) == Some(&HELD) });
        }
    }
    (by_file, only_listed)
}

/// 나열 전용 정의 원의 id — `파일#이름#줄`. 같은 id 가 이미 쓰였으면(부름이 닿은 과녁으로 줄 없는 원이 먼저 있던 것) 그 원은 건드리지 않고 `#listed` 를 붙여 따로 둔다. 둘 다 쓰였으면 None.
/// `insert` 는 id 를 쓴 것으로 적고 새로 적었으면 true 를 돌려준다.
pub(crate) fn listed_id(file: &str, name: &str, line: u64, mut insert: impl FnMut(&str) -> bool) -> Option<String> {
    let plain = format!("{file}#{name}#{line}");
    if insert(&plain) {
        return Some(plain);
    }
    let alt = format!("{plain}#listed");
    insert(&alt).then_some(alt)
}

/// 기존 정의 원 하나 — (원 자리, 파일, 이름, 줄, 부르는 것인가). 줄 있는 것 · 줄 없는 것 모두
pub(crate) type Existing<'a> = (usize, &'a str, String, Option<u64>, bool);

/// 기존 정의 원마다 짝이 되는 정의를 고른다 — (원 자리, 파일, 정의 자리) 목록과 이름이 겹쳐 못 고른 수.
/// `existing` 은 짝을 짓는 차례로 정렬해 넘긴다(줄 있는 것 먼저, 화면 틀만 닿는 원은 맨 뒤), `taken` 은 이미 짝이 있는 정의.
pub(crate) fn pick_defs<'a>(by_file: &crate::xref::FxMap<&'a str, Vec<Def<'a>>>, existing: Vec<Existing<'a>>, taken: &mut crate::xref::FxSet<(&'a str, usize)>) -> (Vec<(usize, &'a str, usize)>, usize) {
    // 값으로 쓴 원(이름표에 `()` 없음)은 클래스 · 맨 위 함수와만 — 같은 이름의 필드 · 모듈을 메서드와 잇지 않는다
    let fits = |call: bool, d: &Def| call || d.sym == Sym::Class || (d.sym == Sym::Func && d.top);
    let mut ambiguous = 0;
    let mut put: Vec<(usize, &str, usize)> = Vec::new(); // (노드 자리, 파일, 정의 자리)
    for (i, file, name, line, call) in existing {
        let defs = &by_file[file];
        let free = |k: usize| !taken.contains(&(file, k));
        let pick = match line {
            // JVM 의 만들개(`<init>`)는 같은 줄의 메서드(클래스 이름) — 저절로 생긴 만들개는 정의 줄이 없어 짝이 없다
            Some(line) if matches!(name.as_str(), "<init>" | "<clinit>") => (0..defs.len()).find(|k| defs[*k].line == line && defs[*k].sym == Sym::Method && free(*k)),
            Some(line) => (0..defs.len())
                .filter(|k| defs[*k].name == name && defs[*k].line.abs_diff(line) <= 2 && fits(call, &defs[*k]) && free(*k))
                .min_by_key(|k| (defs[*k].line.abs_diff(line), defs[*k].held, defs[*k].line)),
            None => {
                let mut same: Vec<usize> = (0..defs.len()).filter(|k| defs[*k].name == name).collect();
                // 함수를 담은 이름은 같은 이름의 진짜 정의가 없을 때만 — 전에 짝지던 것이 '여럿' 이 되어 사라지지 않게
                if same.iter().any(|k| !defs[*k].held) {
                    same.retain(|k| !defs[*k].held);
                }
                if same.len() > 1 {
                    ambiguous += 1;
                }
                same.first().copied().filter(|k| same.len() == 1 && fits(call, &defs[*k]) && free(*k))
            }
        };
        if let Some(k) = pick {
            taken.insert((file, k));
            put.push((i, file, k));
        }
    }
    (put, ambiguous)
}

/// 정의 노드 id `파일#이름[#정의 줄]` → (이름, 줄).
pub(crate) fn split_def_id<'a>(id: &'a str, file: &str) -> Option<(&'a str, Option<u64>)> {
    let rest = id.strip_prefix(file)?.strip_prefix('#')?;
    Some(match rest.rsplit_once('#') {
        Some((name, l)) if !name.is_empty() && !l.is_empty() && l.bytes().all(|b| b.is_ascii_digit()) => (name, l.parse().ok()),
        _ => (rest, None),
    })
}

/// 정의 표를 그래프에 더한 수
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DefStats {
    /// 이미 있던 정의 노드(선이 닿는 정의)에 자리 · 갈래를 단 것
    pub matched: usize,
    /// 새로 넣은 정의 노드
    pub added: usize,
    /// 이름이 같은 정의가 파일에 둘 이상이라 줄 없는 노드를 고르지 못한 것
    pub ambiguous: usize,
}

/// 정의 표(파일 \t 줄 \t 종류 \t 이름 \t 담는 곳 \t 언어 [\t 끝 줄])를 graph.json 에 넣는다 — 모든 함수 · 메서드 · 클래스 · 타입이 찾기 이름이 되게.
/// 끝 줄 칸이 있으면 원에 `_end`, 담는 곳이 있으면 `_owner` 도 적는다(지도 만들기는 안 읽는다).
/// 선이 이미 닿는 정의 노드(sites · 컴파일러 참조가 만든 `파일#이름[#줄]`)는 id 를 그대로 두고 자리(source_location) · 이름표 · 갈래만 단다:
/// 1) id 에 줄이 있으면 같은 이름이 2줄 안(Java 는 꾸밈 줄 `@Typed` 을 정의 줄로 적는다), JVM 의 `<init>` 은 같은 줄의 메서드,
/// 2) id 에 줄이 없으면(Python · TS 읽개) 그 파일에 그 이름의 정의가 하나뿐일 때.
///
/// 값으로 쓴 원(이름표에 `()` 없음)은 클래스 · 맨 위 함수와만 잇는다 — 같은 이름의 필드 · 모듈과 메서드를 잇지 않게.
/// 짝이 없는 정의는 `파일#이름#줄` 노드로 더하고(`_origin` defs), 짝이 없는 기존 노드(패키지 변수 · 인터페이스 메서드 선언 …)는 건드리지 않는다.
///
/// listed 면(새 띄우기 — `server`) 나열 전용 정의(`listed_of`: 몸 없는 선언 · 표시한 const · module · type)도 `_listed` 이름표를 단 원으로 더한다.
/// 이 원은 `_callable` 도 이름표의 `()` 도 없고 `_origin` 이 defs 라서 지도 선 · 부름 풀이 · 지도 기호 수에 닿지 않는다 — 찾기 답이 함수 · 클래스 뒤에 붙여 나열할 뿐이다.
pub fn add_defs<S: std::hash::BuildHasher>(graph: &mut Value, have: &std::collections::HashSet<&str, S>, tsv: &str, listed: bool) -> DefStats {
    add_defs_on(graph, have, tsv, local_threads(), listed)
}

/// 새 정의 원을 만드는 값이 큰 정의 표(이 줄 수 이상)에서만 파일들을 `threads` 몫으로 나눠 만든다
const DEFS_SPLIT: usize = 2000;

/// add_defs — 새 원의 id · 칸은 파일마다 따로 만들 수 있어 나눠 돌리고, 같은 id 를 거르는 일(앞서 넣은 것이 이긴다)은 파일 차례 · 줄 차례로 한 실에서 한다(한 실로 돌린 것과 같다).
fn add_defs_on<S: std::hash::BuildHasher>(graph: &mut Value, have: &std::collections::HashSet<&str, S>, tsv: &str, threads: usize, listed: bool) -> DefStats {
    let (by_file, only_listed) = parse_defs(have, tsv, listed);
    crate::build::lap("defs:parsed");
    let mut stats = DefStats::default();
    let Some(nodes) = graph["nodes"].as_array_mut() else { return stats };
    let ids: crate::xref::FxSet<String> = nodes.iter().filter_map(|n| n["id"].as_str().map(String::from)).collect();
    // 기존 정의 노드(노드 자리, 파일, 이름, 줄, 부르는 것인가) — 줄 있는 것 먼저(줄 없는 것이 그 짝을 가로채지 않게),
    // 화면 틀만 닿는 원(_origin defs)은 맨 뒤(코드 파일의 줄이 닿는 원이 화면 틀이 없던 때처럼 먼저 짝을 짓게)
    let mut existing: Vec<(usize, &str, String, Option<u64>, bool)> = Vec::new();
    let mut taken: crate::xref::FxSet<(&str, usize)> = Default::default();
    for (i, n) in nodes.iter().enumerate() {
        let (Some(id), Some(file)) = (n["id"].as_str(), n["source_file"].as_str()) else { continue };
        let Some((file, defs)) = by_file.get_key_value(file) else { continue };
        if let Some(at) = n["source_location"].as_str() {
            // 이미 자리가 있는 원(앞서 넣은 것)은 그 정의를 차지한다 — 두 번 넣어도 둘이 되지 않게
            let (name, line) = (n["label"].as_str().unwrap_or("").trim_start_matches('.').trim_end_matches("()"), at.strip_prefix('L').and_then(|l| l.parse::<u64>().ok()));
            taken.extend((0..defs.len()).filter(|k| Some(defs[*k].line) == line && defs[*k].name == name).map(|k| (*file, k)));
            continue;
        }
        if let Some((name, line)) = split_def_id(id, file) {
            // 화면 틀만 닿는 줄 없는 원(`a.js#a` — html 가져오기 줄의 과녁)은 이름만으로 짝을 짓지 않는다:
            // 짝을 지으면 그 정의의 `파일#이름#줄` 원이 생기지 않아 화면 틀이 없던 때와 원 id 가 달라진다
            if line.is_none() && n["_origin"] == DEF_ORIGIN {
                continue;
            }
            existing.push((i, file, name.to_string(), line, n["label"].as_str().is_some_and(|l| l.ends_with("()"))));
        }
    }
    existing.sort_by_key(|e| (nodes[e.0]["_origin"] == DEF_ORIGIN, e.3.is_none(), e.0));
    let (put, ambiguous) = pick_defs(&by_file, existing, &mut taken);
    stats.ambiguous += ambiguous;
    crate::build::lap("defs:matched");
    let node_for = |file: &str, d: &Def| -> serde_json::Map<String, Value> {
        let mut m = serde_json::Map::new();
        m.insert("label".into(), json!(d.label()));
        m.insert("source_file".into(), json!(file));
        m.insert("source_location".into(), json!(format!("L{}", d.line)));
        m.insert("_callable".into(), json!(true));
        if d.sym == Sym::Class {
            m.insert("_callable_class".into(), json!(true));
        }
        if d.held {
            m.insert("_listed".into(), json!(HELD));
        }
        if let Some(end) = d.end {
            m.insert("_end".into(), json!(end));
            if !d.owner.is_empty() {
                m.insert("_owner".into(), json!(d.owner));
            }
        }
        m
    };
    for (i, file, k) in put {
        if let Some(n) = nodes[i].as_object_mut() {
            n.extend(node_for(file, &by_file[file][k]));
            stats.matched += 1;
        }
    }
    let mut ids = ids;
    let mut files: Vec<&str> = by_file.keys().copied().collect();
    files.sort_unstable();
    // 짝을 못 찾은 정의마다 (id, 칸) — 파일마다 따로 만든다
    let made = |file: &str| -> Vec<(String, serde_json::Map<String, Value>)> {
        let defs = &by_file[file];
        defs.iter().enumerate().filter(|(k, _)| !taken.contains(&(file, *k))).map(|(_, d)| (format!("{file}#{}#{}", d.name, d.line), node_for(file, d))).collect()
    };
    let total: usize = by_file.values().map(Vec::len).sum();
    let batches: Vec<Vec<(String, serde_json::Map<String, Value>)>> = if threads < 2 || total < DEFS_SPLIT || files.len() < 2 {
        files.iter().map(|f| made(f)).collect()
    } else {
        std::thread::scope(|sc| {
            let jobs: Vec<_> = files.chunks(files.len().div_ceil(threads)).map(|part| sc.spawn(|| part.iter().map(|f| made(f)).collect::<Vec<_>>())).collect();
            jobs.into_iter().flat_map(|j| j.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
        })
    };
    for (id, mut m) in batches.into_iter().flatten() {
        if !ids.insert(id.clone()) {
            continue; // 같은 id 의 노드가 이미 있다(짝이 맞지 않은 기존 노드 — 둘로 만들지 않는다)
        }
        m.insert("id".into(), json!(id));
        m.insert("file_type".into(), json!("code"));
        m.insert("_origin".into(), json!(DEF_ORIGIN));
        nodes.push(Value::Object(m));
        stats.added += 1;
    }
    // 나열 전용 정의 — 표 차례 그대로. 이름표만 있고 `_callable` 은 없다(부름의 과녁이 아니다).
    // 같은 id 의 줄 없는 원(부름이 닿은 과녁으로 이미 있는 `파일#이름#줄`)은 건드리지 않고 `#listed` 를 붙인 id 로 따로 더한다 — 그 원의 이름표 · 선은 지도에 닿는다.
    // 이미 나열 원이 있으면(두 번 넣을 때) 더하지 않는다
    let have_listed: crate::xref::FxSet<String> = nodes.iter().filter(|n| n.get("_listed").is_some_and(|l| l != HELD)).filter_map(|n| n["id"].as_str().map(String::from)).collect();
    for (file, line, name, label, end, owner) in only_listed {
        if have_listed.contains(&format!("{file}#{name}#{line}")) || have_listed.contains(&format!("{file}#{name}#{line}#listed")) {
            continue;
        }
        let Some(id) = listed_id(file, name, line, |id| ids.insert(id.to_string())) else { continue };
        let mut m = serde_json::Map::new();
        m.insert("id".into(), json!(id));
        m.insert("label".into(), json!(name));
        m.insert("source_file".into(), json!(file));
        m.insert("source_location".into(), json!(format!("L{line}")));
        m.insert("file_type".into(), json!("code"));
        m.insert("_origin".into(), json!(DEF_ORIGIN));
        m.insert("_listed".into(), json!(label));
        if let Some(end) = end {
            m.insert("_end".into(), json!(end));
            if !owner.is_empty() {
                m.insert("_owner".into(), json!(owner));
            }
        }
        nodes.push(Value::Object(m));
    }
    stats
}

/// graph.json 의 nodes · links 와 종류별 수. `read` 는 저장소 안 경로 → 원문(못 읽으면 None).
pub fn build(files: &[String], defs: &[Value], refs: &[Value], rules: Rules, read: impl Fn(&str) -> Option<String>) -> (Value, Vec<(String, usize)>) {
    let have: std::collections::HashSet<&str> = files.iter().map(String::as_str).collect();
    let mut nodes = file_nodes(files);
    let mut ids: HashMap<usize, String> = HashMap::new();
    for (i, d) in defs.iter().enumerate() {
        let (Some(path), Some(line), Some(name)) = (d[0].as_str(), d[1].as_u64(), d[2].as_str()) else { continue };
        if have.contains(path) {
            let id = format!("{path}#{name}#{line}");
            let label = if d[3].as_bool() == Some(true) { format!("{name}()") } else { name.to_string() };
            nodes.push(json!({"id": id, "label": label, "source_file": path, "file_type": "code"}));
            ids.insert(i, id);
        }
    }
    let mut kinds: Vec<(String, usize)> = Vec::new();
    let mut count = |k: &str| match kinds.iter_mut().find(|(n, _)| n == k) {
        Some(e) => e.1 += 1,
        None => kinds.push((k.to_string(), 1)),
    };
    let (mut srcs, mut govars): (HashMap<String, Src>, HashMap<String, BTreeSet<usize>>) = (HashMap::new(), HashMap::new());
    let pats = Pats::new();
    let mut links = Vec::new();
    for r in refs {
        let (Some(di), Some(path), Some(line)) = (r[0].as_u64().map(|d| d as usize), r[1].as_str(), r[2].as_u64().map(|l| l as usize)) else { continue };
        let Some(target) = ids.get(&di) else { continue };
        let def = &defs[di];
        let def_path = def[0].as_str().unwrap_or("");
        if !have.contains(path) || def_path == path {
            continue;
        }
        let src = srcs.entry(path.to_string()).or_insert_with(|| {
            let text = read(path).unwrap_or_default();
            let imports = if path.ends_with(".py") { crate::pysrc::import_lines(&text) } else { BTreeSet::new() };
            Src::new(text, imports)
        });
        let name = def[2].as_str().unwrap_or("").rsplit('.').next().unwrap_or("");
        let text = src.line(line);
        let rel = if src.imports.contains(&line) {
            "imports_from"
        } else if let Some(t) = text {
            if rules.jsx && is_method_def(t, name, &pats) {
                count(&names().other); // list(spec): … { — 인터페이스를 채우는 메서드 정의, 부름이 아니다
                continue;
            }
            classify(t, path, name, rules, &pats, &mut count)
        } else {
            ""
        };
        let rel = if !rel.is_empty() {
            count(rel);
            rel
        } else if rules.values && is_value(def, def_path, &read, &mut govars) {
            count(&names().by_value);
            "calls"
        } else {
            count(&names().other);
            continue;
        };
        links.push(json!({"source": path, "target": target, "relation": rel, "confidence": "EXTRACTED", "source_file": path, "source_location": format!("L{line}")}));
    }
    (json!({"nodes": nodes, "links": links}), kinds)
}

/// 부름(`calls`) · 받는 쪽 부름 · 화면 부품이면 "calls", 아니면 "".
fn classify(t: &str, path: &str, name: &str, rules: Rules, p: &Pats, count: &mut impl FnMut(&str)) -> &'static str {
    if is_call(t, name, p) {
        return "calls";
    }
    if rules.recv && is_recv(t, name, p) {
        count(&names().recv); // usersApi.list() — 그 객체를 만든 파일로 간다
        return "calls";
    }
    if rules.jsx && (path.ends_with(".tsx") || path.ends_with(".jsx")) && is_jsx(t, name) {
        count(&names().jsx); // <Button …/> 은 부품을 쓰는 것 — 부름과 같게 그린다
        return "calls";
    }
    ""
}

/// 값으로 넘기는 것: 함수, 또는 Go 패키지 변수.
fn is_value(def: &Value, def_path: &str, read: &impl Fn(&str) -> Option<String>, govars: &mut HashMap<String, BTreeSet<usize>>) -> bool {
    if def[3].as_bool() == Some(true) {
        return true;
    }
    if !def_path.ends_with(".go") {
        return false;
    }
    let line = def[1].as_u64().unwrap_or(0) as usize;
    govars
        .entry(def_path.to_string())
        .or_insert_with(|| go_var_lines(&read(def_path).unwrap_or_default().split('\n').map(String::from).collect::<Vec<_>>()))
        .contains(&line)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (`파일:줄`, 대상 id, 관계)
    type Link = (String, String, String);

    fn run(files: &[(&str, &str)], defs: Value, refs: Value, rules: Rules) -> (Vec<Link>, Vec<(String, usize)>) {
        let names: Vec<String> = files.iter().map(|(f, _)| f.to_string()).collect();
        let text: HashMap<String, String> = files.iter().map(|(f, t)| (f.to_string(), t.to_string())).collect();
        let (g, kinds) = build(&names, defs.as_array().unwrap(), refs.as_array().unwrap(), rules, |p| text.get(p).cloned());
        let links = g["links"].as_array().unwrap().iter().map(|l| (format!("{}:{}", l["source"].as_str().unwrap(), l["source_location"].as_str().unwrap()), l["target"].as_str().unwrap().to_string(), l["relation"].as_str().unwrap().to_string())).collect();
        (links, kinds)
    }

    /// 읽지 않는 파일은 가져오기 줄만 가리킬 수 있고(다른 읽개 것은 이름 없이 파일 자체를 가리킬 때), 그 선은 파일 원에 닿는다.
    /// 부름 줄 · 그 파일에서 나가는 줄은 없다.
    #[test]
    fn only_grammar_rows_may_point_at_unread_files() {
        let have: std::collections::HashSet<&str> = ["a.ts"].into();
        let quiet: std::collections::HashSet<&str> = ["s.scss"].into();
        let row = "a.ts\t1\ts.scss\tx\timport\n";
        let used = "a.ts\t9\ts.scss\tx\tcall\t2\n";
        let (nodes, links) = sites(&have, &quiet, &[(true, row), (true, used)], "", &mut Vec::new(), false);
        assert!(nodes.is_empty(), "{nodes:?}");
        assert_eq!(links.iter().map(|l| l["target"].as_str()).collect::<Vec<_>>(), [Some("s.scss")]);
        assert!(sites(&have, &quiet, &[(false, row)], "", &mut Vec::new(), false).1.is_empty(), "다른 읽개가 그 안의 이름을 가리키는 줄");
        // 정확한 읽개(TS)가 적은 경로 그대로 낸 줄 — 파일 자체를 가리키는 가져오기만
        let whole = "a.ts\t1\ts.scss\t\timport\na.ts\t2\tgone.scss\t\timport\n";
        let (nodes, links) = sites(&have, &quiet, &[(false, whole)], "", &mut Vec::new(), false);
        assert!(nodes.is_empty(), "{nodes:?}");
        assert_eq!(links.iter().map(|l| (l["target"].as_str(), l["relation"].as_str())).collect::<Vec<_>>(), [(Some("s.scss"), Some("imports_from"))]);
        for kind in ["call", "include-any", "use"] {
            let other = format!("a.ts\t1\ts.scss\t\t{kind}\n");
            assert!(sites(&have, &quiet, &[(false, &other)], "", &mut Vec::new(), false).1.is_empty(), "{kind}");
        }
        assert!(sites(&have, &quiet, &[(true, "s.scss\t1\ta.ts\t\timport\n")], "", &mut Vec::new(), false).1.is_empty(), "나가는 줄");
    }

    /// 늦게 불러오는 파일(TS 읽개의 'import' 줄)은 가져오기 선이다 — 이름이 있으면 그 선언으로, 없으면 파일로. 타입만 가져온 'use' 줄은 선이 아니라 파일 사이 쓰임이다
    #[test]
    fn a_run_time_load_is_an_import_line_and_a_type_only_one_is_not() {
        let have: std::collections::HashSet<&str> = ["routes.ts", "Home.ts", "About.ts", "types.ts"].into();
        let rows = "routes.ts\t1\tHome.ts\tHome\timport\nroutes.ts\t2\tAbout.ts\t\timport\nroutes.ts\t3\ttypes.ts\t*\tuse\n";
        let (_, links) = sites(&have, &std::collections::HashSet::<&str>::new(), &[(false, rows)], "", &mut Vec::new(), false);
        let got: Vec<_> = links.iter().map(|l| ["target", "relation", "confidence", "source_location"].map(|k| l[k].as_str().unwrap_or(""))).collect();
        assert_eq!(got, [["Home.ts#Home", "imports_from", "EXTRACTED", "L1"], ["About.ts", "imports_from", "EXTRACTED", "L2"]]);
        let uses = use_links(&have, &[(false, rows)]);
        assert_eq!(uses.iter().map(|l| l["target"].as_str()).collect::<Vec<_>>(), [Some("types.ts")]);
    }

    #[test]
    fn calls_imports_and_same_file_refs() {
        let files = [("a.py", "def f():\n    pass\n"), ("b.py", "from a import (\n    f)\nx = f\ny = f(1)\n"), ("c.py", "f(2)\n")];
        let defs = json!([["a.py", 1, "f", true, 2], ["c.py", 1, "g", true, 1]]);
        let refs = json!([[0, "b.py", 2, -1], [0, "b.py", 3, -1], [0, "b.py", 4, -1], [0, "a.py", 1, -1], [0, "c.py", 1, -1]]);
        let (links, _) = run(&files, defs.clone(), refs.clone(), Rules::parse("none").unwrap());
        let rel: Vec<&str> = links.iter().map(|l| l.2.as_str()).collect();
        assert_eq!(rel, ["imports_from", "calls", "calls"]); // b:2 가져오기 · b:3 값(규칙 꺼짐이라 안 그림) · b:4 부름 · a 자기 파일 · c 부름
        let (links, kinds) = run(&files, defs, refs, Rules::ALL);
        assert_eq!(links.len(), 4);
        assert!(kinds.contains(&("값으로 넘김".to_string(), 1)));
    }

    #[test]
    fn jsx_component_generic_and_method_definition() {
        let files = [
            ("ui/Button.tsx", "export function Button() {}\n"),
            ("ui/Page.tsx", "const [s] = useState<Button>(x)\nreturn <Button kind=\"a\" />\n  Button(spec: Spec): Promise<X> {\nlist.map(b => <Button />)\n"),
        ];
        let defs = json!([["ui/Button.tsx", 1, "Button", true, 1]]);
        let refs = json!([[0, "ui/Page.tsx", 1, -1], [0, "ui/Page.tsx", 2, -1], [0, "ui/Page.tsx", 3, -1], [0, "ui/Page.tsx", 4, -1]]);
        // conv.py 와 같게: 1줄 제네릭 · 3줄 메서드 정의는 아니고, 2줄 `return <Button` 도 앞 낱말 때문에 제네릭으로 본다
        let (links, kinds) = run(&files, defs.clone(), refs.clone(), Rules::parse("jsx,recv").unwrap());
        assert_eq!(links.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["ui/Page.tsx:L4"]);
        assert!(kinds.contains(&("JSX 부품".to_string(), 1)) && kinds.contains(&("그 밖의 쓰임(안 그림)".to_string(), 3)));
        // 값으로 넘김을 켜면 함수 이름이 나온 1 · 2줄도 선(conv.py VALUES=1 과 같음), 3줄 메서드 정의는 여전히 아님
        let (links, _) = run(&files, defs, refs, Rules::ALL);
        assert_eq!(links.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["ui/Page.tsx:L1", "ui/Page.tsx:L2", "ui/Page.tsx:L4"]);
    }

    #[test]
    fn receiver_and_go_package_vars() {
        let files = [
            ("api/users.ts", "export const usersApi = make()\n"),
            ("ui/a.ts", "usersApi.list()\nusersApi?.get(1)\nconst x = usersApi\n"),
            ("conf/c.go", "package conf\nvar Default = 1\nvar ErrX = errors.New(\"x\")\nvar (\n\tLimit = 2\n)\n"),
            ("m/m.go", "package m\nuse(conf.Default)\nif e == conf.ErrX {}\nn := conf.Limit\n"),
        ];
        let defs = json!([["api/users.ts", 1, "usersApi", false, 1], ["conf/c.go", 2, "Default", false, 2], ["conf/c.go", 3, "ErrX", false, 3], ["conf/c.go", 5, "Limit", false, 5]]);
        let refs = json!([[0, "ui/a.ts", 1, -1], [0, "ui/a.ts", 2, -1], [0, "ui/a.ts", 3, -1], [1, "m/m.go", 2, -1], [2, "m/m.go", 3, -1], [3, "m/m.go", 4, -1]]);
        let (links, kinds) = run(&files, defs, refs, Rules::ALL);
        let at: Vec<(&str, &str)> = links.iter().map(|l| (l.0.as_str(), l.1.as_str())).collect();
        assert_eq!(at, [("ui/a.ts:L1", "api/users.ts#usersApi#1"), ("ui/a.ts:L2", "api/users.ts#usersApi#1"), ("m/m.go:L2", "conf/c.go#Default#2"), ("m/m.go:L4", "conf/c.go#Limit#5")]);
        assert!(kinds.contains(&("받는 쪽 부름".to_string(), 2)) && kinds.contains(&("값으로 넘김".to_string(), 2)));
    }

    #[test]
    fn tree_exts_match_reader_queries() {
        // TREE = readers/tree-sitter/queries/*/lang.json 의 exts 합 — PHP(정확한 읽개 몫)만 뺀다
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers/tree-sitter/queries");
        let mut want: Vec<String> = Vec::new();
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            let Ok(raw) = std::fs::read_to_string(e.path().join("lang.json")) else { continue };
            if id == "php" {
                continue;
            }
            let conf: Value = serde_json::from_str(&raw).unwrap();
            for x in conf["exts"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                want.push(x.to_ascii_lowercase());
            }
        }
        want.sort();
        want.dedup();
        let mut have: Vec<String> = TREE.iter().map(|s| s.to_string()).collect();
        have.sort();
        assert_eq!(have, want, "refgraph::TREE 를 queries 의 확장자에 맞춘다");
    }

    #[test]
    fn tree_names_match_reader_queries() {
        // TREE_NAMES = queries/*/lang.json 의 names 합 — 확장자 없이 이름으로 맡는 파일(Dockerfile · go.mod …)
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers/tree-sitter/queries");
        let mut want: Vec<String> = Vec::new();
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let Ok(raw) = std::fs::read_to_string(e.path().join("lang.json")) else { continue };
            let conf: Value = serde_json::from_str(&raw).unwrap();
            want.extend(conf["names"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from));
        }
        want.sort();
        want.dedup();
        let mut have: Vec<String> = TREE_NAMES.iter().map(|s| s.to_string()).collect();
        have.sort();
        assert_eq!(have, want, "refgraph::TREE_NAMES 를 queries 의 names 에 맞춘다");
    }

    #[test]
    fn files_claimed_by_name_are_code() {
        // 문법 읽개처럼 파일 이름을 글자 그대로 견준다 — 이름이 뒤에 붙은 다른 파일은 아니다
        for f in ["Dockerfile", "deploy/Dockerfile.dev", "go.mod", "CMakeLists.txt", "app/Gemfile", "justfile", "Kconfig", "setup.cfg", ".bashrc"] {
            assert!(is_tree(f) && is_code(f), "{f}");
        }
        for f in ["notDockerfile", "dockerfile.md", "go.mod.bak", "Gemfile.lock", "cmakelists.md"] {
            assert!(!is_tree(f), "{f}");
        }
        // 설정 파일은 기호로 세지 않는 쪽, 짓기 차례를 적은 파일은 코드 쪽
        assert!(is_markup("go.mod") && is_markup("a/setup.cfg") && is_markup(".editorconfig"));
        assert!(!is_markup("Dockerfile") && !is_markup("CMakeLists.txt") && !is_markup("Gemfile"));
    }

    #[test]
    fn a_row_without_a_name_points_at_the_file_itself() {
        // 파일을 통째로 가리키는 줄(읽지 않은 .go, 점으로 시작하는 파일)은 이름이 비었다 — 가짜 기호 원 `파일#` 를 만들지 않는다
        let have: std::collections::HashSet<&str> = ["Dockerfile", "main.go", ".yarnrc.yml"].into_iter().collect();
        let tsv = "Dockerfile\t2\tmain.go\t\timport\t\tEXTRACTED\timport-path\nDockerfile\t3\t.yarnrc.yml\t\timport\t\tEXTRACTED\timport-path\n";
        let (nodes, links) = sites(&have, &Default::default(), &[(true, tsv)], "main.go\t9\tfunction\tmain\t\tgo\n", &mut Vec::new(), false);
        assert!(nodes.is_empty(), "{nodes:?}");
        let to: Vec<&str> = links.iter().map(|l| l["target"].as_str().unwrap()).collect();
        assert_eq!(to, ["main.go", ".yarnrc.yml"]);
    }

    #[test]
    fn files_copied_whole_are_not_references_to_a_function_of_the_same_name() {
        // `COPY main.go` · CMake `include(...)` 는 파일을 가리킨다 — 같은 이름 함수(main)를 부른 곳이 되면 안 된다. 코드의 가져오기는 그대로.
        // 화면 조각의 부름도 파일을 가리킨다 — 쓰는 쪽이 붙인 이름이 달라도 한 원이다.
        let have: std::collections::HashSet<&str> = ["a/Dockerfile", "a/main.go", "CMakeLists.txt", "cmake/helpers.cmake", "web/app.js", "web/api.js", "web/page.vue", "web/link-card.vue"].into_iter().collect();
        let tsv = "a/Dockerfile\t2\ta/main.go\tmain\timport\t\tEXTRACTED\timport-path\n\
                   CMakeLists.txt\t1\tcmake/helpers.cmake\thelpers\timport\t\tEXTRACTED\timport-path\n\
                   web/app.js\t1\tweb/api.js\tapi\timport\t\tEXTRACTED\timport-path\n\
                   web/page.vue\t3\tweb/link-card.vue\tLink\tcall\t\tEXTRACTED\tcomponent\n\
                   web/page.vue\t4\tweb/link-card.vue\tLinkCard\tcall\t\tEXTRACTED\tcomponent\n";
        let defs = "a/main.go\t9\tfunction\tmain\t\tgo\ncmake/helpers.cmake\t1\tfunction\thelpers\t\tcmake\n";
        let (nodes, links) = sites(&have, &Default::default(), &[(true, tsv)], defs, &mut Vec::new(), false);
        let to: Vec<&str> = links.iter().map(|l| l["target"].as_str().unwrap()).collect();
        assert_eq!(to, ["a/main.go", "cmake/helpers.cmake", "web/api.js#api", "web/link-card.vue", "web/link-card.vue"]);
        let ids: Vec<&str> = nodes.iter().map(|n| n["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["web/api.js#api"]);
    }

    #[test]
    fn sites_keep_grammar_reader_grade_as_confidence() {
        // code-lanes-tsread 줄: 7 번째 칸이 등급, 8 번째가 이은 방식 — EXTRACTED 가 아니면 지도에 안 그린다(mapbuild::link_ok)
        let have: std::collections::HashSet<&str> = ["a.cpp", "b.cpp"].into_iter().collect();
        let tsv = "a.cpp\t3\tb.cpp\tRun\tcall\t10\tEXTRACTED\titem\n\
                   a.cpp\t4\tb.cpp\tget\tcall\t12\tINFERRED\tunique-method\n\
                   a.cpp\t5\tb.cpp\tput\tcall\t14\tAMBIGUOUS\tambiguous\n\
                   a.cpp\t6\tb.cpp\tOld\tcall\t16\n";
        let mut kinds = Vec::new();
        let (_, links) = sites(&have, &Default::default(), &[(true, tsv)], "", &mut kinds, false);
        let got: Vec<(&str, &str)> = links.iter().map(|l| (l["source_location"].as_str().unwrap(), l["confidence"].as_str().unwrap())).collect();
        assert_eq!(got, [("L3", "EXTRACTED"), ("L4", "INFERRED"), ("L5", "AMBIGUOUS"), ("L6", "EXTRACTED")]);
        assert_eq!(links[1]["strategy"], "unique-method");
        assert!(links[3].get("strategy").is_none());
        for (k, n) in [("call", 2), ("call(INFERRED · 안 그림)", 1), ("call(AMBIGUOUS · 안 그림)", 1)] {
            assert!(kinds.contains(&(k.to_string(), n)), "{k} {n} {kinds:?}");
        }
    }

    #[test]
    fn sites_draw_calls_values_and_dispatch_only() {
        let have: std::collections::HashSet<&str> = ["a.go", "b.go", "c.go"].into_iter().collect();
        let tsv = "a.go\t3\tb.go\tRun\tcall\t10\n\
                   a.go\t4\tb.go\tRun\tcall\t10\n\
                   a.go\t4\tb.go\tRun\tcall\t10\n\
                   a.go\t5\tb.go\tLimit\tpkgvar\t2\n\
                   a.go\t6\tb.go\tErrX\terrvar\t3\n\
                   a.go\t7\tb.go\tT\ttype\t4\n\
                   a.go\t8\ta.go\tself\tcall\t1\n\
                   a.go\t9\tz.go\tGone\tcall\t1\n\
                   a.go\t10\tc.go\tWrite\tdispatch\n\
                   a.go\t11\tc.go\tClose\tdispatch-std\t5\n\
                   #site\ta.go:10\t1\n\
                   c.go\t2\tb.go\tf\tfuncval\t20\n\
                   c.go\t3\tb.go\tapi\trecv\n";
        let mut kinds = Vec::new();
        let (nodes, links) = sites(&have, &Default::default(), &[(false, tsv)], "", &mut kinds, false);
        let ids: Vec<&str> = nodes.iter().map(|n| n["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["b.go#Limit#2", "b.go#Run#10", "b.go#api", "b.go#f#20", "c.go#Write"]);
        let labels: Vec<&str> = nodes.iter().map(|n| n["label"].as_str().unwrap()).collect();
        assert_eq!(labels, ["Limit", "Run()", "api", "f()", "Write()"]);
        let got: Vec<(&str, &str, &str)> = links.iter().map(|l| (l["source"].as_str().unwrap(), l["source_location"].as_str().unwrap(), l["target"].as_str().unwrap())).collect();
        assert_eq!(got, [("a.go", "L3", "b.go#Run#10"), ("a.go", "L4", "b.go#Run#10"), ("a.go", "L5", "b.go#Limit#2"), ("a.go", "L10", "c.go#Write"), ("c.go", "L2", "b.go#f#20"), ("c.go", "L3", "b.go#api")]);
        assert!(links.iter().all(|l| l["relation"] == "calls"));
        for (k, n) in [("call", 2), ("pkgvar", 1), ("dispatch", 1), ("funcval", 1), ("recv", 1), ("그 밖의 쓰임(안 그림)", 2), ("표준 인터페이스 구현(안 그림)", 1)] {
            assert!(kinds.contains(&(k.to_string(), n)), "{k} {n} {kinds:?}");
        }
    }

    #[test]
    fn server_sites_mark_dispatch_lines_and_keep_type_uses_apart() {
        let have: std::collections::HashSet<&str> = ["a.go", "b.go", "c.go"].into_iter().collect();
        let tsv = "a.go\t3\tb.go\tRun\tcall\t10\n\
                   a.go\t4\tc.go\tWrite\tdispatch\n\
                   a.go\t5\tb.go\tT\ttype\t4\n\
                   a.go\t6\tb.go\tT\ttype\t4\n\
                   a.go\t7\tc.go\tMax\tconst\t2\n\
                   a.go\t8\tc.go\tClose\tdispatch-std\n\
                   a.go\t9\ta.go\tSelf\ttype\t1\n\
                   b.go\t2\tc.go\tname\tfield\t3\n\
                   c.go\t2\tb.go\tX\tuse\t1\tAMBIGUOUS\tambiguous\n\
                   c.go\t3\ta.go\tErrY\terrvar\t9\tINFERRED\tunique-global\n";
        let how = |server: bool| {
            let (_, links) = sites(&have, &Default::default(), &[(false, tsv)], "", &mut Vec::new(), server);
            links.iter().map(|l| l["strategy"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>()
        };
        assert_eq!(how(true), ["", "dispatch"]);
        assert_eq!(how(false), ["", ""]);
        let got: Vec<(String, String, String)> = use_links(&have, &[(false, tsv)]).iter().map(|l| (l["source"].as_str().unwrap().into(), l["target"].as_str().unwrap().into(), l["confidence"].as_str().unwrap().into())).collect();
        let want = [("a.go", "b.go", "EXTRACTED"), ("a.go", "c.go", "EXTRACTED"), ("b.go", "c.go", "EXTRACTED"), ("c.go", "a.go", "INFERRED")];
        assert_eq!(got, want.map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string())));
    }

    /// PHP 는 두 읽개가 함께 읽는다 — readers/php 가 하나를 짚은 부름 자리에는 문법 읽개의 짐작을 두지 않는다. 같은 것을 짚은 줄은 하나로 접히고, 다른 자리 · 다른 언어의 짐작은 남는다
    #[test]
    fn php_calls_settled_by_the_include_reader_drop_the_guesses() {
        let have: std::collections::HashSet<&str> = ["a.php", "b.php", "c.php", "a.rb", "b.rb", "c.rb"].into_iter().collect();
        let php = "a.php\t3\tb.php\tsave\tcall\t2\na.rb\t3\tb.rb\tsave\tcall\t2\n";
        let tree = "a.php\t3\tc.php\tsave\tcall\t5\tAMBIGUOUS\tambiguous\n\
                    a.php\t3\tb.php\tsave\tcall\t2\tEXTRACTED\timport\n\
                    a.php\t3\tc.php\topen\tcall\t7\tINFERRED\tunique-method\n\
                    a.php\t4\tc.php\tsave\tcall\t5\tINFERRED\tunique-method\n\
                    a.php\t5\tc.php\tsave\tcall\t5\tEXTRACTED\ttyped-local\n\
                    a.rb\t3\tc.rb\tsave\tcall\t5\tAMBIGUOUS\tambiguous\n";
        for tables in [[(false, php), (true, tree)], [(true, tree), (false, php)]] {
            let (_, links) = sites(&have, &Default::default(), &tables, "", &mut Vec::new(), true);
            let mut got: Vec<String> = links.iter().map(|l| ["source", "source_location", "target", "confidence"].map(|k| l[k].as_str().unwrap()).join(" ")).collect();
            got.sort();
            assert_eq!(got, ["a.php L3 b.php#save#2 EXTRACTED", "a.php L3 c.php#open#7 INFERRED", "a.php L4 c.php#save#5 INFERRED", "a.php L5 c.php#save#5 EXTRACTED", "a.rb L3 b.rb#save#2 EXTRACTED", "a.rb L3 c.rb#save#5 AMBIGUOUS"]);
        }
    }

    /// 표를 줄 경계에서 잘라 여러 실이 읽어도 한 실로 읽은 것과 같다 — 선 · 정의 원 · 종류별 수와 그 차례, 표를 가로지르는 같은 줄 거르기 · 문법 읽개 join 까지
    #[test]
    fn sites_give_the_same_when_the_tables_are_cut_and_read_on_many_threads() {
        let files: Vec<String> = (0..40).map(|i| format!("d{}/f{i}.{}", i % 3, if i % 4 == 0 { "tsx" } else { "ts" })).collect();
        let have: std::collections::HashSet<&str> = files.iter().map(String::as_str).chain(["Dockerfile"]).collect();
        let quiet: std::collections::HashSet<&str> = ["img/logo.svg"].into_iter().collect();
        let kinds = ["call", "call", "import", "type", "const", "dispatch", "dispatch-std", "jsx", "funcval", "include-any", "use", "reexport"];
        let (mut state, mut tables) = (0x2545F4914F6CDD1Du64, Vec::new());
        let mut next = move |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        for t in 0..3 {
            let mut text = String::from("# header\n\n");
            for _ in 0..600 {
                let to = match next(12) {
                    0 => "img/logo.svg".to_string(),
                    1 => "gone/never.ts".to_string(),
                    _ => files[next(files.len())].clone(),
                };
                let mut cols = vec![files[next(files.len())].clone(), (1 + next(30)).to_string(), to, ["Foo", "Bar", "run", "한글", ""][next(5)].to_string(), kinds[next(kinds.len())].to_string()];
                match next(4) {
                    0 => {}
                    1 => cols.push(String::new()),
                    2 => cols.push((1 + next(30)).to_string()),
                    _ => cols.extend([(1 + next(30)).to_string(), ["INFERRED", "AMBIGUOUS", "", "EXTRACTED"][next(4)].to_string(), ["", "viaX"][next(2)].to_string()]),
                }
                text.push_str(&cols.join("\t"));
                text.push('\n');
                if next(5) == 0 {
                    text.push_str(text.clone().lines().last().unwrap_or(""));
                    text.push('\n'); // 같은 줄이 다시 — 조각을 가로질러도 처음 것만 남는다
                }
            }
            tables.push((t == 2, text));
        }
        let tables: Vec<(bool, &str)> = tables.iter().map(|(g, t)| (*g, t.as_str())).collect();
        let defs = format!("{}\t3\tfunction\tFoo\t\ttypescript\n{}\t4\tmethod\tFoo\t\ttypescript\n", files[1], files[1]);
        let run = |threads: usize, split: usize| {
            let (mut kinds, mut links) = (Vec::new(), Vec::new());
            let found = sites_on(threads, split, &have, &quiet, &tables, &defs, &mut kinds, true, |l| links.push(l.value()));
            let found: Vec<(String, String, String, bool, bool)> = found.into_iter().map(|(id, d)| (id, d.file, d.name, d.call, d.markup)).collect();
            (links, found, kinds)
        };
        let one = run(1, usize::MAX);
        assert!(one.0.len() > 200 && one.1.len() > 20 && one.2.len() > 5, "{} {} {}", one.0.len(), one.1.len(), one.2.len());
        for (threads, split) in [(2, 64), (4, 64), (6, 1000), (3, 5000)] {
            assert_eq!(run(threads, split), one, "{threads} threads, cut at {split}");
        }
    }

    /// 다시 내보내기만 하는 쌍에는 표시를 단다 — 같은 쌍에 다른 쓰임이 있으면 보통 쓰임이다
    #[test]
    fn use_links_mark_pairs_that_only_reexport() {
        let have: std::collections::HashSet<&str> = ["a.ts", "b.ts", "c.ts"].into_iter().collect();
        let tsv = "a.ts\t1\tc.ts\tx\treexport\nb.ts\t1\tc.ts\tx\treexport\nb.ts\t2\tc.ts\ty\tuse\n";
        let got: Vec<(String, bool)> = use_links(&have, &[(false, tsv)]).iter().map(|l| (l["source"].as_str().unwrap().into(), l["relation"] == "re_exports")).collect();
        assert_eq!(got, [("a.ts".to_string(), true), ("b.ts".to_string(), false)]);
    }

    #[test]
    fn grammar_rows_join_the_node_the_owning_reader_made() {
        // 문법 읽개(설정 밖 tools/x.ts · .mjs)가 TS 읽개 몫 파일의 함수를 부르면 TS 읽개가 만든 원(줄 없는 `파일#이름`)으로 잇는다 — 두 원으로 갈리지 않는다
        let have: std::collections::HashSet<&str> = ["web/app.ts", "shared/util.ts", "tools/x.ts", "s/run.mjs", "a.go", "b.go", "C.java", "D.java", "k.go"].into_iter().collect();
        let ts = "web/app.ts\t5\tshared/util.ts\thelper\tcall\nweb/app.ts\t6\tshared/util.ts\tsame\tcall\nweb/app.ts\t7\tshared/util.ts\tclose\tcall\n";
        let tree = "tools/x.ts\t1\tshared/util.ts\tutil\timport\t\tEXTRACTED\timport-path\n\
                    tools/x.ts\t2\tshared/util.ts\thelper\tcall\t1\tEXTRACTED\titem\n\
                    s/run.mjs\t3\tshared/util.ts\tsame\tcall\t9\tEXTRACTED\titem\n\
                    s/run.mjs\t4\tshared/util.ts\tonly\tcall\t12\tEXTRACTED\titem\n\
                    tools/x.ts\t5\tshared/util.ts\tclose\tcall\t2\tEXTRACTED\titem\n";
        // 정의 목록: close 는 셋(함수 하나 · 메서드 둘) — 줄 없는 원 `#close` 는 어느 것인지 알 수 없으니 잇지 않는다
        let list = "shared/util.ts\t1\tfunction\thelper\t\ttypescript\n\
                    shared/util.ts\t2\tfunction\tclose\t\ttypescript\n\
                    shared/util.ts\t3\tmethod\tclose\tDoor\ttypescript\n\
                    shared/util.ts\t4\tmethod\tclose\tFile\ttypescript\n\
                    shared/util.ts\t9\tfunction\tsame\t\ttypescript\n";
        // 줄 있는 원(golite · 컴파일러 참조)은 정의 줄이 같을 때만 같은 원 — 한 줄 옆은 다른 정의다(한 줄짜리 Close 둘)
        let go = "b.go\t3\ta.go\tClose\tcall\t11\nb.go\t4\ta.go\tClose\tcall\t30\n";
        let tree_go = "k.go\t1\ta.go\tClose\tcall\t10\tEXTRACTED\titem\n\
                       k.go\t2\ta.go\tClose\tcall\t30\tEXTRACTED\titem\n\
                       k.go\t3\ta.go\tClose\timport\t\tEXTRACTED\titem\n";
        // 문법 읽개 줄끼리는 잇지 않는다(D.java 의 줄 없는 가져오기 과녁과 줄 있는 부름 과녁은 따로 — 전과 같음)
        let tree_java = "C.java\t1\tD.java\tD\timport\t\tEXTRACTED\timport-path\nC.java\t5\tD.java\tD\tcall\t3\tEXTRACTED\titem\n";
        let (nodes, links) = sites(&have, &Default::default(), &[(false, ts), (false, go), (true, tree), (true, tree_go), (true, tree_java)], list, &mut Vec::new(), false);
        let ids: Vec<&str> = nodes.iter().map(|n| n["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["D.java#D", "D.java#D#3", "a.go#Close", "a.go#Close#10", "a.go#Close#11", "a.go#Close#30", "shared/util.ts#close", "shared/util.ts#close#2", "shared/util.ts#helper", "shared/util.ts#only#12", "shared/util.ts#same", "shared/util.ts#util"]);
        let to: Vec<(&str, &str, &str)> = links.iter().map(|l| (l["source"].as_str().unwrap(), l["source_location"].as_str().unwrap(), l["target"].as_str().unwrap())).collect();
        assert_eq!(
            to[5..],
            [
                ("tools/x.ts", "L1", "shared/util.ts#util"),   // 가져오기 과녁(모듈)은 TS 읽개 원이 없어 그대로
                ("tools/x.ts", "L2", "shared/util.ts#helper"), // TS 읽개 원으로
                ("s/run.mjs", "L3", "shared/util.ts#same"),    // 그 이름의 정의가 하나면 정의 줄을 떼고 그 원
                ("s/run.mjs", "L4", "shared/util.ts#only#12"), // TS 읽개가 만들지 않은 원 — 제 id
                ("tools/x.ts", "L5", "shared/util.ts#close#2"), // 이름이 겹치면 문법 읽개가 짚은 정의의 원
                ("k.go", "L1", "a.go#Close#10"),               // 11 줄 원이 있어도 10 줄은 다른 정의
                ("k.go", "L2", "a.go#Close#30"),               // 정의 줄이 같으면 같은 원
                ("k.go", "L3", "a.go#Close"),                  // 정의 줄 없는 줄은 제 id
                ("C.java", "L1", "D.java#D"),
                ("C.java", "L5", "D.java#D#3"),
            ]
        );
        // 정의 목록을 더하면 TS 읽개 원이 자리 · 부르는 것 표시를 그대로 받는다(main 에서 tools/x.ts 가 없던 때와 같음)
        let mut g = json!({"nodes": nodes, "links": links});
        add_defs(&mut g, &have, list, false);
        let helper: Vec<&Value> = g["nodes"].as_array().unwrap().iter().filter(|n| n["id"].as_str().unwrap().starts_with("shared/util.ts#helper")).collect();
        assert_eq!(helper.len(), 1);
        assert_eq!((helper[0]["source_location"].as_str(), helper[0]["_callable"].as_bool()), (Some("L1"), Some(true)));
        let close = g["nodes"].as_array().unwrap().iter().find(|n| n["id"] == "shared/util.ts#close#2").unwrap();
        assert_eq!(close["source_location"].as_str(), Some("L2"));
    }

    #[test]
    fn markup_rows_leave_the_existing_nodes_as_they_were() {
        // 화면 틀(html · svelte · erb)과 자료 파일(json)의 줄만 닿는 정의 원은 찾기 이름(_origin defs) — 코드 파일의 줄도 닿으면 전처럼 기호로 센다
        let have: std::collections::HashSet<&str> = ["a.js", "b.js", "p/index.html", "C.svelte", "v.html.erb", "m.rb", "package.json"].into_iter().collect();
        // b.js 의 h 는 줄 없는 원(TS · Python 읽개처럼) — 화면 틀이 같은 정의를 줄과 함께 가리켜도 짝은 b.js 쪽 원이 먼저 짓는다
        let code = "b.js\t7\ta.js\tg\tcall\t4\tEXTRACTED\timported\nb.js\t8\ta.js\th\tcall\n";
        let markup = "p/index.html\t3\ta.js\ta\timport\t\tEXTRACTED\timport-path\nC.svelte\t5\ta.js\tf\tcall\t2\tEXTRACTED\timported\nC.svelte\t6\ta.js\tg\tcall\t4\tEXTRACTED\timported\nC.svelte\t7\ta.js\th\tcall\t6\tEXTRACTED\timported\nv.html.erb\t1\tm.rb\tshow\tcall\t9\tINFERRED\tunique-method\npackage.json\t2\tb.js\tb\timport\t\tEXTRACTED\timport-path\n";
        let defs = "a.js\t1\tfunction\ta\t\tjavascript\na.js\t2\tfunction\tf\t\tjavascript\na.js\t4\tfunction\tg\t\tjavascript\na.js\t6\tfunction\th\t\tjavascript\nm.rb\t9\tmethod\tshow\tM\truby\n";
        let graph = |tsv: &str| {
            let (nodes, links) = sites(&have, &Default::default(), &[(false, tsv)], "", &mut Vec::new(), false);
            let mut g = json!({"nodes": nodes, "links": links});
            add_defs(&mut g, &have, defs, false);
            g
        };
        let (before, after) = (graph(code), graph(&format!("{code}{markup}")));
        let marks: Vec<(&str, Option<&str>)> = after["nodes"].as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap(), n["_origin"].as_str())).collect();
        assert_eq!(marks, [("a.js#a", Some("defs")), ("a.js#f#2", Some("defs")), ("a.js#g#4", None), ("a.js#h", None), ("a.js#h#6", Some("defs")), ("b.js#b", Some("defs")), ("m.rb#show#9", Some("defs")), ("a.js#a#1", Some("defs"))]);
        let at = |id: &str| after["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap()["source_location"].clone();
        assert_eq!((at("a.js#h"), at("a.js#h#6")), (json!("L6"), Value::Null));
        // 화면 틀이 없던 때의 원은 모두 그대로(표시 · 자리 포함) — 줄 없는 a.js#a 는 이름으로 짝짓지 않아 a.js#a#1 이 그대로 생긴다
        for n in before["nodes"].as_array().unwrap() {
            assert!(after["nodes"].as_array().unwrap().contains(n), "{n}");
        }
        assert_eq!(after["links"].as_array().unwrap().len(), 8);
    }

    #[test]
    fn add_defs_fills_referenced_definitions_and_adds_the_rest_once() {
        let files = ["b.go", "p.py", "C.java", "w.ts", "inc.php", "h.cpp"];
        let have: std::collections::HashSet<&str> = files.into_iter().collect();
        let node = |id: &str, label: &str| json!({"id": id, "label": label, "source_file": id.split('#').next().unwrap(), "file_type": "code"});
        let mut g = json!({"nodes": [
            {"id": "b.go", "label": "b.go", "source_file": "b.go", "file_type": "code"},
            node("b.go#Run#10", "Run()"), node("b.go#Limit#2", "Limit"),
            node("p.py#f", "f()"), node("p.py#names", "names()"), node("p.py#mod", "mod"), node("p.py#Cfg", "Cfg"),
            node("C.java#<init>#5", "<init>()"), node("C.java#C#3", "C"), node("C.java#x#20", "x"), node("C.java#run#30", "run()"),
            node("inc.php#inc.php", "inc.php"),
        ], "links": [{"source": "b.go", "target": "b.go#Run#10"}]});
        let tsv = [
            "b.go\t4\tclass\tT\t\tgo",
            "b.go\t6\ttype\tID\t\tgo",
            "b.go\t10\tmethod\tRun\tT\tgo",
            "b.go\t12\tfunction\thelper\t\tgo",
            "p.py\t1\tclass\tCfg\t\tpython",
            "p.py\t2\tmethod\tnames\tCfg\tpython",
            "p.py\t3\tmethod\tmod\tCfg\tpython",
            "p.py\t5\tfunction\tf\t\tpython",
            "p.py\t8\tmethod\tnames\tOther\tpython",
            "C.java\t4\tclass\tC\t\tjava",
            "C.java\t5\tmethod\tC\tC\tjava",
            "C.java\t21\tmethod\tx\tC\tjava",
            "C.java\t31\tmethod\trun\tC\tjava",
            "w.ts\t1\ttype\tapi\t\ttypescript",
            "w.ts\t2\tmethod\tlist\tapi\ttypescript",
            "h.cpp\t1\tmodule\tns\t\tcpp",
            "h.cpp\t2\tproto\tdecl\t\tcpp",
            "gone.go\t1\tfunction\tlost\t\tgo",
        ]
        .map(|r| format!("{r}\n"))
        .concat();
        let tsv = tsv.as_str();
        let stats = add_defs(&mut g, &have, tsv, false);
        let by_id: HashMap<&str, &Value> = g["nodes"].as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap(), n)).collect();
        let view = |id: &str| {
            let n = by_id.get(id).unwrap_or_else(|| panic!("{id} 없음"));
            (n["label"].as_str().unwrap().to_string(), n["source_location"].as_str().map(String::from), n["_callable"] == true, n["_callable_class"] == true, n["_origin"].as_str().map(String::from))
        };
        let at = |l: &str| Some(l.to_string());
        // 선이 닿는 정의: id 는 그대로, 자리와 갈래만 단다
        assert_eq!(view("b.go#Run#10"), (".Run()".into(), at("L10"), true, false, None));
        assert_eq!(view("p.py#f"), ("f()".into(), at("L5"), true, false, None)); // 줄 없는 id — 그 이름이 하나뿐
        assert_eq!(view("p.py#Cfg"), ("Cfg".into(), at("L1"), true, true, None)); // 값으로 쓴 원 + 클래스
        assert_eq!(view("C.java#<init>#5"), (".C()".into(), at("L5"), true, false, None)); // JVM 만들개 = 같은 줄의 메서드
        assert_eq!(view("C.java#C#3"), ("C".into(), at("L4"), true, true, None)); // 꾸밈 줄(@…)을 적은 클래스 — 이름 줄로
        assert_eq!(view("C.java#run#30"), (".run()".into(), at("L31"), true, false, None));
        // 짝이 없거나 고를 수 없는 노드는 건드리지 않는다
        for id in ["b.go#Limit#2", "p.py#names", "p.py#mod", "C.java#x#20", "inc.php#inc.php"] {
            assert_eq!(view(id).1, None, "{id}");
        }
        // 나머지 정의는 새 원 — 같은 정의를 둘로 만들지 않는다
        let added: Vec<&str> = g["nodes"].as_array().unwrap().iter().filter(|n| n["_origin"] == DEF_ORIGIN).map(|n| n["id"].as_str().unwrap()).collect();
        assert_eq!(added, ["C.java#x#21", "b.go#T#4", "b.go#ID#6", "b.go#helper#12", "p.py#names#2", "p.py#mod#3", "p.py#names#8", "w.ts#list#2"]);
        assert_eq!(view("b.go#T#4"), ("T".into(), at("L4"), true, true, Some("defs".into())));
        assert!(view("b.go#ID#6").3); // Go 의 이름 붙인 타입도 클래스
        assert_eq!(view("b.go#helper#12").0, "helper()");
        assert_eq!(view("w.ts#list#2").0, ".list()"); // 객체 글(type)은 넣지 않고 그 안 함수만
        assert_eq!(stats, DefStats { matched: 6, added: 8, ambiguous: 1 });
        assert_eq!(g["links"], json!([{"source": "b.go", "target": "b.go#Run#10"}]));
        // 두 번 넣어도 그대로(이미 자리가 있는 노드 · 같은 id 는 건너뛴다)
        let before = g.clone();
        assert_eq!(add_defs(&mut g, &have, tsv, false), DefStats { matched: 0, added: 0, ambiguous: 1 });
        assert_eq!(g, before);
    }

    #[test]
    fn add_defs_adds_end_and_owner_only_with_seven_columns() {
        let have: std::collections::HashSet<&str> = ["a.py"].into_iter().collect();
        let graph = || json!({"nodes": [{"id": "a.py#load", "label": "load()", "source_file": "a.py", "file_type": "code"}], "links": []});
        let six = "a.py\t1\tclass\tStore\t\tpython\na.py\t2\tmethod\tsave\tStore\tpython\na.py\t5\tfunction\tload\t\tpython\n";
        let mut old = graph();
        add_defs(&mut old, &have, six, false);
        assert!(!old.to_string().contains("_end") && !old.to_string().contains("_owner"), "{old}");
        let seven = "a.py\t1\tclass\tStore\t\tpython\t3\na.py\t2\tmethod\tsave\tStore\tpython\t3\na.py\t5\tfunction\tload\t\tpython\t9\n";
        let mut new = graph();
        add_defs(&mut new, &have, seven, false);
        let got: Vec<(&str, Option<u64>, Option<&str>)> = new["nodes"].as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap(), n["_end"].as_u64(), n["_owner"].as_str())).collect();
        // 이미 있던 원(a.py#load)도, 새로 넣은 원도. 담는 곳이 없으면 _owner 가 없다
        assert_eq!(got, [("a.py#load", Some(9), None), ("a.py#Store#1", Some(3), None), ("a.py#save#2", Some(3), Some("Store"))]);
        // 두 칸을 빼면 6칸으로 만든 것과 같다
        for n in new["nodes"].as_array_mut().unwrap() {
            let n = n.as_object_mut().unwrap();
            n.remove("_end");
            n.remove("_owner");
        }
        assert_eq!(new, old);
    }

    /// 나열 전용 정의 — 서버 그래프에서만, 함수 · 클래스 원과 따로 선다(`_callable` 이 없다). 표시가 없는 const · type 은 넣지 않는다
    #[test]
    fn add_defs_lists_declarations_and_marked_names_only_for_the_server() {
        let have: std::collections::HashSet<&str> = ["a.h", "a.lua", "a.ts", "a.mli"].into_iter().collect();
        let tsv = "a.h\t3\tproto\tpub\t\tc\t3\n\
                   a.lua\t1\tconst\thelper\t\tlua\t4\tlisted\n\
                   a.lua\t6\tconst\ttmp\t\tlua\t6\n\
                   a.ts\t2\ttype\tCfg\t\ttypescript\t5\tlisted\n\
                   a.ts\t7\ttype\tapi\t\ttypescript\t9\n\
                   a.mli\t1\tmodule\tS\t\tocaml_interface\t8\tlisted\n\
                   a.lua\t9\tfunction\trun\t\tlua\t12\n";
        let mut off = json!({"nodes": [], "links": []});
        let stats = add_defs(&mut off, &have, tsv, false);
        // 끄면 함수만 — 이전과 같은 그래프
        let ids = |g: &Value| g["nodes"].as_array().unwrap().iter().map(|n| n["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(ids(&off), ["a.lua#run#9"], "{off}");
        let mut on = json!({"nodes": [], "links": []});
        let got = add_defs(&mut on, &have, tsv, true);
        assert_eq!((got.matched, got.added), (stats.matched, stats.added), "나열 원은 함수 · 클래스 수에 들지 않는다");
        assert_eq!(ids(&on), ["a.lua#run#9", "a.h#pub#3", "a.lua#helper#1", "a.ts#Cfg#2", "a.mli#S#1"], "{on}");
        let by = |id: &str| on["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap().clone();
        for (id, kind, label) in [("a.h#pub#3", "spec", "pub"), ("a.lua#helper#1", "local", "helper"), ("a.ts#Cfg#2", "type", "Cfg"), ("a.mli#S#1", "module", "S")] {
            let n = by(id);
            assert_eq!((n["_listed"].as_str(), n["label"].as_str(), n["_origin"].as_str()), (Some(kind), Some(label), Some("defs")), "{n}");
            assert!(n.get("_callable").is_none() && n.get("_callable_class").is_none(), "함수 · 클래스로 세지 않는다: {n}");
        }
        assert_eq!(by("a.lua#helper#1")["_end"], 4);
        // 한 번 더 넣어도 늘지 않는다
        add_defs(&mut on, &have, tsv, true);
        assert_eq!(ids(&on).len(), 5);
        // 읽지 않은 파일의 줄은 넣지 않는다
        let mut skip = json!({"nodes": [], "links": []});
        let only: std::collections::HashSet<&str> = ["a.lua"].into_iter().collect();
        add_defs(&mut skip, &only, tsv, true);
        assert_eq!(ids(&skip), ["a.lua#run#9", "a.lua#helper#1"]);
    }

    /// 부름이 닿은 과녁으로 `파일#이름#줄` 원(줄 없음)이 이미 있어도 나열 정의는 빠지지 않는다 — 그 원은 건드리지 않고 `#listed` id 로 따로 더한다
    #[test]
    fn add_defs_lists_a_definition_even_when_a_call_target_node_already_has_its_id() {
        let have: std::collections::HashSet<&str> = ["a.rb", "a.h"].into_iter().collect();
        let tsv = "a.rb\t5\tmodule\tStream\tSinatra\truby\t9\tlisted\na.h\t33\tproto\tget\t\tc\t33\n";
        let target = |id: &str, label: &str, file: &str| json!({"id": id, "label": label, "source_file": file, "file_type": "code"});
        let mut g = json!({"nodes": [target("a.rb#Stream#5", "Stream()", "a.rb"), target("a.h#get#33", "get()", "a.h")], "links": []});
        add_defs(&mut g, &have, tsv, true);
        let ids = |g: &Value| g["nodes"].as_array().unwrap().iter().map(|n| n["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(ids(&g), ["a.rb#Stream#5", "a.h#get#33", "a.rb#Stream#5#listed", "a.h#get#33#listed"], "{g}");
        let n = &g["nodes"][2];
        assert_eq!((n["_listed"].as_str(), n["label"].as_str(), n["source_location"].as_str(), n["_owner"].as_str()), (Some("module"), Some("Stream"), Some("L5"), Some("Sinatra")), "{n}");
        // 과녁 원은 그대로
        assert_eq!(g["nodes"][0], target("a.rb#Stream#5", "Stream()", "a.rb"));
        // 두 번 넣어도 늘지 않는다
        add_defs(&mut g, &have, tsv, true);
        assert_eq!(ids(&g).len(), 4);
    }

    /// 이름이 `#` 로 시작하는 비공개 멤버(`#persist`) — 노드 id(`파일##persist#줄`)를 다시 읽어도 이름 · 줄이 그대로이고, 두 번 넣어도 늘지 않는다
    #[test]
    fn add_defs_keeps_private_member_names_that_start_with_a_hash() {
        let have: std::collections::HashSet<&str> = ["a.astro"].into_iter().collect();
        let tsv = "a.astro\t4\tclass\tTabs\t\ttypescript\t16\na.astro\t6\tmethod\t#persist\tTabs\ttypescript\t8\na.astro\t9\tmethod\t#getLabel\tTabs\ttypescript\t11\n";
        let mut g = json!({"nodes": [], "links": []});
        add_defs(&mut g, &have, tsv, false);
        let labels = |g: &Value| g["nodes"].as_array().unwrap().iter().map(|n| (n["id"].as_str().unwrap().to_string(), n["label"].as_str().unwrap().to_string())).collect::<Vec<_>>();
        let first = labels(&g);
        assert!(first.contains(&("a.astro##persist#6".to_string(), ".#persist()".to_string())), "{first:?}");
        assert_eq!(split_def_id("a.astro##persist#6", "a.astro"), Some(("#persist", Some(6))));
        add_defs(&mut g, &have, tsv, false);
        assert_eq!(labels(&g), first, "다시 넣어도 같다");
    }

    #[test]
    fn local_links_keep_candidates_as_ambiguous() {
        let have: std::collections::HashSet<&str> = ["a.py"].into_iter().collect();
        let mut g = json!({"nodes": [], "links": []});
        add_defs(&mut g, &have, "a.py\t1\tfunction\tload\t\tpython\t3\na.py\t5\tmethod\tsave\tStore\tpython\t8\na.py\t9\tmethod\tsave\tOther\tpython\t9\n", false);
        let row = |line: u32, name: &str, to: u32, grade: &str| format!("a.py\t{line}\ta.py\t{name}\tcall\t{to}\t{grade}\tsame-file\n");
        let tsv = [row(6, "load", 1, "INFERRED"), row(7, "save", 5, "AMBIGUOUS"), row(7, "save", 9, "AMBIGUOUS")].concat();
        // 후보(2~3 곳)는 '후보' 그대로 — 색인이 '?' 로 보이고 많이 불리는 함수에서 뺀다
        let link = |line: u32, to: &str, grade: &str| json!({"source": "a.py", "target": to, "relation": "calls", "confidence": grade, "source_location": format!("L{line}")});
        assert_eq!(local_links(&g, &tsv), [link(6, "a.py#load#1", "INFERRED"), link(7, "a.py#save#5", "AMBIGUOUS"), link(7, "a.py#save#9", "AMBIGUOUS")]);
        // EXTRACTED 도 받는다. 대상은 (파일, 정의 줄, 끝 이름) — 줄이나 이름이 다르면 잇지 않고, 같은 줄의 같은 대상은 한 번
        let tsv = [row(2, "Store.save", 5, "EXTRACTED"), row(2, "save", 5, "INFERRED"), row(2, "load", 5, "INFERRED"), row(2, "load", 2, "INFERRED")].concat();
        let to: Vec<String> = local_links(&g, &tsv).iter().map(|l| l["target"].as_str().unwrap().to_string()).collect();
        assert_eq!(to, ["a.py#save#5"]);
    }

    /// 타입 읽개가 답을 낸 부름만 바뀐다 — 답이 없는 부름(문법이 깨진 곳 뒤 · 타입을 못 푼 것)은 같은 파일이어도 문법 읽개의 줄이 남는다
    #[test]
    fn the_typed_go_reader_replaces_only_the_same_file_calls_it_resolved() {
        let typed = "a.go\t3\tb.go\tRun\tcall\t1\na.go\t4\ta.go\texecute\tcall\t9\na.go\t5\ta.go\tlimit\tconst\t2\na.go\t6\ta.go\tlimit\taway\t\n";
        let other = "x.ts\t1\tx.ts\tf\tcall\t2\n"; // 다른 언어의 표는 보지 않는다
        let row = |file: &str, line: u32, name: &str, to: u32| format!("{file}\t{line}\t{file}\t{name}\tcall\t{to}\tINFERRED\tsame-file\n");
        let kept = [row("a.go", 7, "Close", 8), row("skipped.go", 2, "f", 1), row("x.ts", 4, "g", 6)].concat();
        let guess = [row("a.go", 4, "execute", 12), row("a.go", 6, "limit", 2)].concat() + &kept;
        let got = exact_local(&[(false, typed), (false, other), (true, typed)], &guess);
        assert_eq!(got, row("a.go", 4, "execute", 9) + &kept);
        // 같은 파일 줄을 내지 않는 읽개(옛 판)면 그대로
        assert_eq!(exact_local(&[(false, "a.go\t3\tb.go\tRun\tcall\t1\n")], &guess), guess);
    }

    /// 표 줄을 여러 실로 나눠 돌려도 한 실로 돌린 것과 같다 — 같은 (파일, 줄, 대상)은 처음 것만, 줄 차례 그대로
    #[test]
    fn local_links_give_the_same_on_any_number_of_threads() {
        let files: Vec<String> = (0..40).map(|f| format!("src/f{f}.py")).collect();
        let have: std::collections::HashSet<&str> = files.iter().map(String::as_str).collect();
        let defs: String = files.iter().flat_map(|f| (1..=30).map(move |d| format!("{f}\t{}\tfunction\tfn{d}\t\tpython\t{}\n", d * 10, d * 10 + 5))).collect();
        let mut g = json!({"nodes": [], "links": []});
        add_defs(&mut g, &have, &defs, false);
        // 4096 줄을 넘겨 실을 나누게 하고, 같은 줄을 되풀이 · 없는 정의 · 다른 파일 · 등급 밖 줄을 섞는다
        let mut tsv = String::new();
        for i in 0..9000usize {
            let (f, d) = (&files[i * 7 % 40], 1 + i * 13 % 30);
            let (to, line, grade) = (if i % 11 == 0 { &files[(i + 1) % 40] } else { f }, 1 + i % 400, ["INFERRED", "AMBIGUOUS", "EXTRACTED", "WEIRD"][i % 4]);
            tsv.push_str(&format!("{f}\t{line}\t{to}\tfn{}\tcall\t{}\t{grade}\tsame-file\n", if i % 17 == 0 { 99 } else { d }, d * 10));
        }
        let one = local_links_on(&g, &tsv, 1);
        assert!(one.len() > 500 && one.len() < 9000, "{}", one.len()); // 걸러지고 겹쳐 줄어든다(900 안팎)
        for threads in [2, 3, 6] {
            assert_eq!(local_links_on(&g, &tsv, threads), one, "{threads}");
        }
        assert_eq!(local_links(&g, &tsv), one);
    }

    /// 새 정의 원을 여러 실로 나눠 만들어도 한 실로 만든 것과 같다 — 같은 id(같은 파일 · 이름 · 줄이 되풀이된 줄)는 앞의 것만
    #[test]
    fn add_defs_gives_the_same_graph_on_any_number_of_threads() {
        let files: Vec<String> = (0..60).map(|f| format!("src/m{f}/f{f}.go")).collect();
        let have: std::collections::HashSet<&str> = files.iter().map(String::as_str).collect();
        let mut tsv = String::new();
        for i in 0..6000usize {
            let (f, kind) = (&files[i * 7 % 60], ["function", "method", "class", "type", "const"][i % 5]);
            // 되풀이된 줄(같은 id)과 담는 곳 · 끝 줄이 있는 줄을 섞는다
            let (line, name) = (1 + i % 700, format!("n{}", i % 450));
            tsv.push_str(&format!("{f}\t{line}\t{kind}\t{name}\t{}\tgo\t{}\n", if i % 3 == 0 { "Owner" } else { "" }, line + 3));
        }
        let again: String = tsv.lines().take(300).map(|l| format!("{l}\n")).collect();
        tsv.push_str(&again);
        let base = || {
            let nodes: Vec<Value> = files.iter().take(30).map(|f| json!({"id": f, "label": f, "source_file": f, "file_type": "code"})).chain((0..40).map(|k| json!({"id": format!("{}#n{k}#{}", files[k % 30], 1 + k), "label": format!("n{k}()"), "source_file": files[k % 30], "file_type": "code"}))).collect();
            json!({"nodes": nodes, "links": []})
        };
        let mut one = base();
        let stats = add_defs_on(&mut one, &have, &tsv, 1, false);
        assert!(stats.added > 2000, "{}", stats.added);
        for threads in [2, 3, 6] {
            let mut many = base();
            let got = add_defs_on(&mut many, &have, &tsv, threads, false);
            assert_eq!((got.matched, got.added, got.ambiguous), (stats.matched, stats.added, stats.ambiguous), "{threads}");
            assert_eq!(many.to_string(), one.to_string(), "{threads}");
        }
    }

    #[test]
    fn lines_match_split_on_newline() {
        for text in ["", "a", "a\n", "a\r\nb\n\nc", "\n"] {
            let src = Src::new(text.to_string(), BTreeSet::new());
            let want: Vec<&str> = text.split('\n').collect();
            let got: Vec<&str> = (1..=want.len() + 1).map_while(|n| src.line(n)).collect();
            assert_eq!(got, want, "{text:?}");
            assert_eq!(src.line(0), None);
        }
    }

    #[test]
    fn concat_shifts_definition_numbers() {
        let a = json!({"defs": [["x.ts", 1, "a", true, 1]], "refs": [[0, "y.ts", 3, -1]]});
        let b = json!({"defs": [["z.go", 2, "b", true, 2]], "refs": [[0, "x.ts", 5, -1]]});
        let (defs, refs) = concat(vec![a, b]);
        assert_eq!(defs.len(), 2);
        assert_eq!(refs, vec![json!([0, "y.ts", 3, -1]), json!([1, "x.ts", 5, -1])]);
    }
}
