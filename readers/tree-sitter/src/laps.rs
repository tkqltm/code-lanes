//! 풀기 단계별 시간 — 어느 단계가 느린지 견줄 때 본다.
//!
//! 늘 모으고, 켰을 때만(명령의 환경 변수 `CODE_LANES_TSREAD_LAPS=1`) 명령이 표준 오류에 `lap\t<이름>\t<ms>` 줄로 찍는다.
//! 모은 차례가 곧 찍는 차례다.
//! - `sites`: read · tables · tails · prefixes · imports · local_first · rows · sort · dedup · emit · free-repo · tsv · write · total
//! - `serve` 한 바퀴: read · stat · parse · held · tables · … · emit · free-repo · tsv · summary · rehold · list · write · free-round · total
//!
//! stat(도장 찍고 다시 뽑을 것 고르기) · parse(바뀐 파일 읽기) · held(들고 있던 것 옮기기)는 read 안의 몫이라, total 과 견줄 때는 빼고 더한다.
//! free-round 는 줄 · 글 · 목록 놓기, rehold 는 다음 바퀴에 들고 갈 것(도장) 고치기, list 는 목록 파일 읽기
//! (바퀴의 맨 처음에 하지만 read 가 한 벌의 첫 줄이라 뒤에 적는다).
//!
//! CODE_LANES_VERIFY=1 인 serve 의 바뀜 바퀴에는 tsv 뒤에 verify(통째로 풀어 견주기)가 낀다.
//! serve 는 표를 들고 있어, 처음 뒤의 tables 는 바뀐 파일만 빼고 넣는 시간이고 free-repo 는 앞 바퀴의 푼 것만 놓는다(sites 는 표 · 푼 것).
//! serve 의 rows 는 조각 글 만들기 · 줄 놓기까지 일꾼 안에서 하고, tsv 는 앞 조각과 견주어 갈아 끼우기,
//! write 는 --out(조각을 이어서) 또는 --delta(달라진 조각만) 쓰기다.
//! 값은 모두 벽시계다(일꾼별 시간의 합이 아니다). local_first 는 imports 안에서, sort · dedup · emit 은 rows 안에서 함께 해 0 이다.

use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Laps {
    pub items: Vec<(&'static str, Duration)>,
    /// 부름을 풀며 접근자로 꺼내 본 정의 수(흔한 이름을 통째로 다시 훑는지 보는 자리). 요약을 처음 만들 때 묶음을 한 번 훑는 것은 빼고 센다
    pub defs_visited: u64,
    /// 줄을 만든 파일(서로 다른 경로) 수 — emit 이 있으면 그 파일들만 푼다
    pub files_resolved: usize,
}

impl Laps {
    /// since 부터 지금까지를 name 단계로 적는다
    pub fn add(&mut self, name: &'static str, since: Instant) {
        self.items.push((name, since.elapsed()));
    }

    /// 앞서 재 둔 시간을 name 단계로 적는다 — 일한 차례와 적는 차례가 다를 때
    pub fn took(&mut self, name: &'static str, d: Duration) {
        self.items.push((name, d));
    }

    /// 따로 걸린 시간이 없는 단계(다른 단계 안에서 함께 한다) — 단계 줄의 이름과 차례를 지키려고 0 으로 적는다
    pub fn none(&mut self, name: &'static str) {
        self.items.push((name, Duration::ZERO));
    }

    /// 모은 차례대로 `lap\t<이름>\t<ms>`
    pub fn lines(&self) -> Vec<String> {
        self.items.iter().map(|(n, d)| format!("lap\t{n}\t{:.3}", d.as_secs_f64() * 1000.0)).collect()
    }
}
