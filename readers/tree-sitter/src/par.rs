//! 일 n 개를 스레드 여럿이 나눠 하기 — 읽기(read.rs)와 풀기(resolve.rs)가 함께 쓴다.

use std::sync::atomic::{AtomicUsize, Ordering};

/// 스레드 수 — 0 이면 저절로(쓸 수 있는 CPU 수를 1~16 으로. taskset 을 따른다)
pub(crate) fn threads(asked: usize) -> usize {
    match asked {
        0 => std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16),
        n => n,
    }
}

/// 0..n 번 일을 스레드들이 앞 번호부터 하나씩 가져가 하고, 결과를 번호 차례로 낸다. init 은 스레드마다 한 번(파서 · 기억 칸).
/// 일꾼이 패닉하면 부른 쪽에서 그 패닉을 다시 던진다 — 그 일꾼 몫의 결과가 조용히 빠지지 않게
pub(crate) fn run<W, T: Send>(n: usize, asked: usize, init: impl Fn() -> W + Sync, job: impl Fn(&mut W, usize) -> T + Sync) -> Vec<T> {
    run_in(None, n, asked, init, job)
}

/// run 과 같되 일을 가져가는 차례를 `order`(0..n 의 순열)로 정한다 — 결과는 그래도 번호 차례다.
/// 크기가 들쭉날쭉한 일은 큰 것부터 나눠야 끝에 큰 일 하나를 쥔 스레드 하나만 남는 꼬리가 짧아진다(read.rs 의 big_first)
pub(crate) fn run_in<W, T: Send>(order: Option<&[usize]>, n: usize, asked: usize, init: impl Fn() -> W + Sync, job: impl Fn(&mut W, usize) -> T + Sync) -> Vec<T> {
    debug_assert!(order.is_none_or(|o| o.len() == n));
    let next = AtomicUsize::new(0);
    let workers = threads(asked).min(n.max(1));
    let mut done: Vec<(usize, T)> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..workers)
            .map(|_| {
                sc.spawn(|| {
                    let mut w = init();
                    let mut mine = Vec::new();
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        if k >= n {
                            break;
                        }
                        let i = order.map_or(k, |o| o[k]);
                        mine.push((i, job(&mut w, i)));
                    }
                    mine
                })
            })
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    done.sort_unstable_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, t)| t).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn results_come_back_in_job_order() {
        for asked in [0, 1, 16] {
            assert_eq!(super::run(100, asked, || (), |_, i| i * 2), (0..100).map(|i| i * 2).collect::<Vec<_>>());
        }
        assert!(super::run(0, 4, || (), |_, i| i).is_empty());
    }

    #[test]
    fn a_given_order_changes_who_goes_first_not_what_comes_back() {
        let order: Vec<usize> = (0..50).rev().collect();
        assert_eq!(super::run_in(Some(&order), 50, 1, || (), |_, i| i * 3), (0..50).map(|i| i * 3).collect::<Vec<_>>());
        // 스레드 하나면 가져가는 차례가 곧 order 다
        let seen = std::sync::Mutex::new(Vec::new());
        super::run_in(Some(&order), 50, 1, || (), |_, i| seen.lock().unwrap().push(i));
        assert_eq!(seen.into_inner().unwrap(), order);
    }

    #[test]
    #[should_panic(expected = "다섯 번째 일")]
    fn a_panicking_job_reaches_the_caller() {
        super::run(10, 4, || (), |_, i| assert!(i != 5, "다섯 번째 일"));
    }
}
