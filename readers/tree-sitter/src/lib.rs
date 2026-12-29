//! code-lanes-tsread 의 몸 — 읽기(read) · 풀기(resolve) · 내기(report). 명령(main.rs)은 인자 · 환경 변수를 읽어 이것을 부른다.
//!
//! 여기서는 표준 출력에 찍거나, 프로세스를 끝내거나, 환경 변수를 읽지 않는다 — 값은 부르는 쪽이 넘긴다.
//! 예외는 명령의 약속을 그대로 담은 둘: serve::serve(stdin · stdout 한 줄 규약)와 fixture::check(시험 결과 출력).
//!
//! 쓰는 차례: spec::load → read::read_files → resolve::resolve → report::tsv.

pub mod alias;
pub mod cache;
mod dirty;
mod esm;
pub mod extract;
pub mod fixture;
pub mod grammars;
pub mod gwt;
pub mod incr;
pub mod journal;
pub mod laps;
pub mod limits;
pub mod local;
pub mod markup;
pub mod matcher;
mod par;
pub mod pkgjson;
pub mod read;
pub mod report;
pub mod resolve;
pub mod serve;
pub mod spec;
mod tables;
