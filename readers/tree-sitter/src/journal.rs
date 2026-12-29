//! 읽는 중인 파일 일지 — 읽개가 파일을 읽다 죽으면(문법의 scanner assert · abort · 분할 오류 · 스택 넘침 · 패닉) 서버가 이것을 보고
//! 범인 파일을 가려 건너뛴 뒤 다시 읽는다. 켜는 법: 환경 변수 `CODE_LANES_TSREAD_JOURNAL=<파일>`(main.rs) — 없으면 아무것도 안 한다.
//!
//! 꼴: 4096바이트 칸 64개. 읽는 스레드마다 제 칸이 있어(스레드가 처음 쓸 때 차례대로 받는다) 파일을 읽기 전에 칸의 맨 앞에 `경로 NUL` 을 쓰고(`pwrite` 한 번),
//! 다 읽으면 칸의 첫 바이트를 NUL 로 지운다(한 번 더). 그래서 죽은 뒤에 남은 칸이 곧 그 순간 읽고 있던 파일들이다 — 나란히 읽다 죽어도
//! 한 칸만 남지 않고 스레드 수만큼 남을 수 있고, 어느 것이 범인인지는 이것만으로 가리지 못한다(서버가 읽개를 한 스레드로 다시 돌려 가린다).
//! 패닉으로 되감기는 중에는 지우지 않는다(패닉한 파일이 칸에 남는다). 경로는 저장소 기준 상대 경로라 4095바이트를 넘지 않는다.
//!
//! code-lanesd(readers.rs)도 `#[path]` 로 이 파일을 그대로 써서 칸 크기와 읽는 법을 한 곳에 둔다 — 그래서 표준 라이브러리만 쓴다.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 칸 하나의 바이트 수
pub const SLOT: usize = 4096;
/// 칸 수 — 읽는 스레드는 16 이하가 보통이다(par::threads). 넘치면 칸을 같이 쓴다(죽을 때 범인이 가려지지 않을 뿐)
pub const SLOTS: usize = 64;

/// 열어 둔 일지 하나
pub struct Journal {
    file: File,
}

/// 스레드가 가진 칸 번호 — 처음 쓸 때 받는다
fn my_slot() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    thread_local! {
        static SLOT_OF_THREAD: usize = NEXT.fetch_add(1, Ordering::Relaxed) % SLOTS;
    }
    SLOT_OF_THREAD.with(|s| *s)
}

impl Journal {
    /// 일지를 새로 만든다(있던 내용은 비운다). 0600 으로 — 저장소 경로가 들어간다
    pub fn open(path: &Path) -> io::Result<Journal> {
        Ok(Journal { file: OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)? })
    }

    /// 지금 이 스레드가 rel 을 읽는다고 적는다. 돌려준 것을 놓으면(Drop) 지운다. 쓰기에 실패하면 조용히 넘긴다 — 일지는 돕는 것일 뿐이다
    pub fn enter(&self, rel: &str) -> Entered<'_> {
        let at = (my_slot() * SLOT) as u64;
        let bytes = rel.as_bytes();
        let mut line = Vec::with_capacity(bytes.len().min(SLOT - 1) + 1);
        line.extend_from_slice(&bytes[..bytes.len().min(SLOT - 1)]);
        line.push(0);
        let _ = self.file.write_all_at(&line, at);
        Entered { journal: self, at }
    }
}

/// 읽는 중이라는 적어 둠 — 놓으면 지운다(패닉으로 되감기는 중이면 남긴다)
pub struct Entered<'a> {
    journal: &'a Journal,
    at: u64,
}

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = self.journal.file.write_all_at(&[0], self.at);
        }
    }
}

/// 일지 파일의 글(바이트) → 그 순간 읽고 있던 파일들(칸 차례). 칸이 비었거나 NUL 이 없는 칸은 건너뛴다
pub fn reading(bytes: &[u8]) -> Vec<String> {
    bytes
        .chunks(SLOT)
        .filter_map(|slot| {
            let end = slot.iter().position(|&b| b == 0)?;
            (end > 0).then(|| String::from_utf8_lossy(&slot[..end]).into_owned())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("code-lanes-journal-{tag}-{}", std::process::id()))
    }

    #[test]
    fn a_file_is_named_while_read_and_cleared_after() {
        let path = temp("one");
        let j = Journal::open(&path).unwrap();
        assert!(reading(&std::fs::read(&path).unwrap()).is_empty());
        {
            let _a = j.enter("src/a.py");
            assert_eq!(reading(&std::fs::read(&path).unwrap()), ["src/a.py"]);
        }
        assert!(reading(&std::fs::read(&path).unwrap()).is_empty());
        // 더 짧은 이름이 긴 이름을 덮어써도 앞 이름의 끝이 남지 않는다(NUL 이 끝을 정한다)
        let long = j.enter("a/very/long/path/to/some/file/name.rb");
        drop(long);
        let _c = j.enter("b.rb");
        assert_eq!(reading(&std::fs::read(&path).unwrap()), ["b.rb"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn threads_keep_their_own_slots() {
        let path = temp("threads");
        let j = Journal::open(&path).unwrap();
        let (ready, go) = (std::sync::Barrier::new(4), std::sync::Barrier::new(4));
        std::thread::scope(|s| {
            for i in 0..3 {
                let (j, ready, go) = (&j, &ready, &go);
                s.spawn(move || {
                    let _at = j.enter(&format!("f{i}.rb"));
                    ready.wait();
                    go.wait();
                });
            }
            ready.wait();
            let mut got = reading(&std::fs::read(&path).unwrap());
            got.sort();
            assert_eq!(got, ["f0.rb", "f1.rb", "f2.rb"]);
            go.wait();
        });
        assert!(reading(&std::fs::read(&path).unwrap()).is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_panic_leaves_the_file_named() {
        let path = temp("panic");
        let j = Journal::open(&path).unwrap();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _at = j.enter("boom.rb");
            panic!("읽다 죽음");
        }));
        assert!(caught.is_err());
        assert_eq!(reading(&std::fs::read(&path).unwrap()), ["boom.rb"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn slots_are_read_in_order_and_junk_is_skipped() {
        let mut bytes = vec![0u8; SLOT * 3];
        bytes[..4].copy_from_slice(b"a.rb");
        bytes[SLOT * 2..SLOT * 2 + 4].copy_from_slice(b"c.rb");
        assert_eq!(reading(&bytes), ["a.rb", "c.rb"]);
        // NUL 이 없는 칸(칸을 넘친 글)은 이름을 믿을 수 없어 건너뛴다 · 끝이 잘린 짧은 일지도 읽는다
        assert!(reading(&vec![b'x'; SLOT]).is_empty());
        assert_eq!(reading(b"x.rb\0"), ["x.rb"]);
    }
}
