//! 코드 지도 훅 실행 파일 하나 — 도구 호출마다 따로 띄우던 훅을 하나로 모았다.
//!   code-lanes-hook assist --agent X 끼워 주는 훅(claude · codex · gemini · opencode) — 찾고 읽는 자리에 지도가 아는 것을 덧붙인다
//!   code-lanes-hook trace --managed 작업 기록(PostToolUse · UserPromptSubmit · Stop · SubagentStart · SubagentStop) — code-lanes 에 등록된 프로젝트의 것만 ~/.cache/code-lanes/trace/events.jsonl 에
//!   (안에서만) trace-write — 느린 파일 시스템에서도 훅이 오래 멈추지 않게 쓰기를 맡는 자식 프로세스

mod assist;
mod shell;
mod trace;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("assist") => assist::main(&args[1..]),
        Some("trace") if args.get(1).map(String::as_str) == Some("--managed") => {
            trace::main();
            0
        }
        Some("trace-write") if args.len() == 2 || (args.len() == 3 && args[2] == "private") => {
            trace::write_child(&args[1], args.len() == 3);
            0
        }
        _ => {
            eprintln!("usage: code-lanes-hook assist --agent claude|codex|gemini|opencode | trace --managed");
            0
        }
    };
    std::process::exit(code);
}
