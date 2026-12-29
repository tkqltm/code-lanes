//! 문법 읽개(code-lanes-tsread)가 파일을 읽다 죽었을 때 — 범인 파일을 가려 건너뛰고 같은 읽기를 다시 한다.
//!
//! 읽개는 파일을 읽는 동안 그 경로를 일지(env CODE_LANES_TSREAD_JOURNAL 이 가리키는 파일, readers/tree-sitter/src/journal.rs)에 적어 둔다.
//! 읽개가 시한 · 멈춤이 아닌 까닭으로 끝나지 못하면(신호로 죽음 — scanner assert · 분할 오류 · 스택 넘침 · 메모리 상한으로 죽임 — 또는 오류 종료)
//! 일지에 남은 파일이 범인 후보다. 후보가 하나면 그 파일을 읽을 목록에서 빼 다시 읽는다(처음 읽기 뒤 최대 RETRIES 번).
//! 후보가 여럿이면(나란히 읽다 죽었다) 한 스레드로 다시 읽어 가린다(그때는 한 파일만 남는다). 가려진 파일은 이 프로세스가 사는 동안
//! 건너뛰되, 파일이 고쳐지면(도장이 달라지면) 다시 읽어 본다. 그래도 죽으면 지금처럼 문법 줄을 비운다.
//! 건너뛴 파일은 읽을 목록에서 빠지고 "있다는 것만 아는 파일"(--paths)에 들어가 지도에는 파일 원으로만 남는다 — 너무 큰 파일과 같은 길이다.

use crate::i18n::{kof, trf};
use crate::readers::{output, Run};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::time::SystemTime;

/// 읽개가 일지를 읽는 법(칸 크기 · 칸 읽기)은 읽개의 파일을 그대로 쓴다 — 쓰는 쪽(Journal)은 여기서 안 쓴다
#[path = "../../../readers/tree-sitter/src/journal.rs"]
#[allow(dead_code)]
mod tsread_journal;

/// 처음 읽기 뒤에 다시 읽어 보는 수
pub const RETRIES: u8 = 3;
/// 한 저장소에서 건너뛰는 파일의 수 윗선 — 넘으면 더 올리지 않는다(읽개가 거의 모든 파일에서 죽는 것이니 건너뛰어도 소용이 없다)
const MAX_KEPT: usize = 200;

/// 파일 도장 — (바뀐 시각, 크기)
type Stamp = (SystemTime, u64);

/// 읽다 죽어 건너뛰는 파일 — 저장소 뿌리마다 (경로 → 그때의 도장)
static CULPRITS: Mutex<BTreeMap<PathBuf, BTreeMap<String, Stamp>>> = Mutex::new(BTreeMap::new());

fn culprits() -> std::sync::MutexGuard<'static, BTreeMap<PathBuf, BTreeMap<String, Stamp>>> {
    CULPRITS.lock().unwrap_or_else(|e| e.into_inner())
}

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// 지금도 건너뛰는 파일들(경로 차례). 도장이 달라진(고친 · 지운) 파일은 목록에서 빼 다시 읽어 보게 한다.
pub fn skipped(root: &Path) -> Vec<String> {
    let mut all = culprits();
    let Some(mine) = all.get_mut(root) else { return Vec::new() };
    mine.retain(|rel, at| stamp(&root.join(rel)) == Some(*at));
    mine.keys().cloned().collect()
}

/// rel 을 범인으로 올린다. 새로(또는 고친 뒤 다시) 올랐으면 true — 이미 건너뛰는 파일이거나 없는 파일이거나 윗선이 찼으면 false.
fn blame(root: &Path, rel: &str) -> bool {
    let Some(at) = stamp(&root.join(rel)) else { return false };
    let mut all = culprits();
    let mine = all.entry(root.to_path_buf()).or_default();
    if !mine.contains_key(rel) && mine.len() >= MAX_KEPT {
        return false;
    }
    mine.insert(rel.to_string(), at) != Some(at)
}

/// 읽을 목록(read)과 줄 낼 목록(emit)에서 건너뛰는 파일을 빼고, 있다는 것만 아는 목록(paths)에 더한다. 건너뛰는 파일이 없으면 그대로.
pub fn without_skipped<'a>(root: &Path, read: &[&'a str], emit: &[&'a str], paths: &[String]) -> (Vec<&'a str>, Vec<&'a str>, Vec<String>) {
    let skip = skipped(root);
    if skip.is_empty() {
        return (read.to_vec(), emit.to_vec(), paths.to_vec());
    }
    let is = |f: &&str| skip.iter().any(|s| s == f);
    let mut known = paths.to_vec();
    known.extend(read.iter().filter(|f| is(f)).map(|f| f.to_string()));
    known.dedup();
    (read.iter().copied().filter(|f| !is(f)).collect(), emit.iter().copied().filter(|f| !is(f)).collect(), known)
}

/// 일지 파일을 읽어 지금 읽고 있던 파일들 — root 안에 실제로 있는 것만(경로 차례, 겹침 없이)
pub fn suspects(root: &Path, journal: &Path) -> Vec<String> {
    let mut names = tsread_journal::reading(&std::fs::read(journal).unwrap_or_default());
    names.retain(|n| root.join(n).is_file());
    names.sort();
    names.dedup();
    names
}

/// 읽개가 죽은 뒤 다시 읽는 차례 — 한 번 돌릴 때(run_rescued)와 띄워 둔 읽개가 시작할 때(TreeResident::start)가 함께 쓴다
pub struct Ladder {
    left: u8,
    single: bool,
}

impl Ladder {
    pub fn new() -> Ladder {
        Ladder { left: RETRIES, single: false }
    }

    /// 다음 읽기를 한 스레드로 해야 하는가(범인을 가리는 중이다)
    pub fn single(&self) -> bool {
        self.single
    }

    /// 읽개가 죽었다 — suspects 는 일지에 남은 파일들. 다시 읽어 볼 만하면 true.
    /// 후보가 없으면 파일 때문이 아니다(그만둔다). 하나면 건너뛸 목록에 올리고, 여럿이면 한 스레드로 다시 읽어 가린다.
    pub fn again(&mut self, root: &Path, suspects: &[String]) -> bool {
        let progress = match suspects {
            [] => return false,
            [one] => {
                self.single = false;
                blame(root, one)
            }
            // 한 스레드로 읽는데도 여럿이면 일지를 믿을 수 없다
            _ if self.single => return false,
            _ => {
                self.single = true;
                true
            }
        };
        if self.left == 0 || !progress {
            return false;
        }
        self.left -= 1;
        true
    }
}

/// 띄워 둔 읽개가 바뀐 파일을 읽다 죽었을 때 — 후보가 하나면 그 파일을 건너뛸 목록에 올린다(다시 띄울 때 빠진다). 올렸으면 true
pub fn blame_single(root: &Path, suspects: &[String]) -> bool {
    matches!(suspects, [one] if blame(root, one))
}

/// 문법 읽개를 한 번 돌린다(readers::output 처럼 — 시한 · 멈춤 · 메모리 상한을 따른다). 죽으면 범인을 건너뛰고 다시 돌린다.
/// make = 건너뛸 목록(without_skipped)을 반영해 목록 파일을 쓰고 명령을 지어 준다 — 돌 때마다 부른다.
/// 돌려주는 것은 마지막으로 돈 결과다(성공이면 그 결과, 포기했으면 마지막 실패).
pub fn run_rescued(root: &Path, run: &Run, journal: &Path, mut make: impl FnMut() -> Result<Command, String>) -> std::io::Result<Output> {
    let mut ladder = Ladder::new();
    let got = loop {
        // 앞 읽기의 일지가 남아 있으면 이번에 읽개가 일지를 열기 전에 죽었을 때 옛 이름을 범인으로 읽는다
        let _ = std::fs::remove_file(journal);
        let mut cmd = make().map_err(std::io::Error::other)?;
        cmd.env("CODE_LANES_TSREAD_JOURNAL", journal);
        if ladder.single() {
            cmd.env("CODE_LANES_TSREAD_THREADS", "1");
        }
        let o = output(&mut cmd, run)?;
        // 시한 · 멈춤으로 죽인 것은 파일 탓이 아니다
        if o.status.success() || run.over() {
            break o;
        }
        let who = suspects(root, journal);
        if !ladder.again(root, &who) {
            break o;
        }
        let names = who.join(", ");
        eprintln!("{}", if ladder.single() { trf("문법 읽개가 {} 를 읽다 끝나지 못해 한 스레드로 다시 읽는다", &[&names]) } else { trf("문법 읽개가 {} 를 읽다 끝나지 못해 그 파일을 빼고 다시 읽는다", &[&names]) });
    };
    let _ = std::fs::remove_file(journal);
    Ok(got)
}

/// 건너뛰는 파일이 있으면 알림 둘 — 한국어(이름은 셋까지)와 영어 구멍 줄(ASCII — MCP 로 그대로 나간다)
pub fn notes(root: &Path) -> Vec<String> {
    let names = skipped(root);
    let Some(first) = names.first() else { return Vec::new() };
    // 이름은 셋까지 — 더 있으면 " …" (알림 열쇠의 `{}` 는 이웃할 수 없어 한 값으로 만들어 넘긴다)
    let shown = format!("{}{}", names[..names.len().min(3)].join(", "), if names.len() > 3 { " …" } else { "" });
    vec![
        kof("문법 읽개가 읽다 죽은 파일 {}개는 건너뛰었다(지도에는 파일 원으로만 있다, 파일을 고치면 다시 읽어 본다): {}", &[&names.len(), &shown]),
        format!("{}*: the grammar reader crashed on {} file(s) and they are skipped (first: {}), so their calls and definitions are missing. Use search.", crate::build::GAP, names.len(), first.escape_default()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = crate::gate::testkit::temp(tag);
        for f in ["a.rb", "b.rb", "c.rb"] {
            std::fs::write(d.join(f), format!("# {f}\n")).unwrap();
        }
        d
    }

    #[test]
    fn a_blamed_file_leaves_the_read_lists_and_joins_the_known_files() {
        let d = dir("rescue-lists");
        let (read, emit): (Vec<&str>, Vec<&str>) = (vec!["a.rb", "b.rb", "c.rb"], vec!["a.rb", "c.rb"]);
        assert_eq!(without_skipped(&d, &read, &emit, &["x.py".into()]), (read.clone(), emit.clone(), vec!["x.py".to_string()]), "건너뛰는 파일이 없으면 그대로");
        assert!(blame(&d, "b.rb") && !blame(&d, "b.rb"), "같은 도장으로는 다시 올리지 않는다");
        assert!(!blame(&d, "gone.rb"), "없는 파일은 범인이 아니다");
        assert_eq!(without_skipped(&d, &read, &emit, &["x.py".into()]), (vec!["a.rb", "c.rb"], emit.clone(), vec!["x.py".to_string(), "b.rb".to_string()]));
        // 고치면(도장이 달라지면) 풀려서 다시 읽는다
        std::fs::write(d.join("b.rb"), "# 길이가 달라졌다\n").unwrap();
        assert!(skipped(&d).is_empty());
        assert_eq!(without_skipped(&d, &read, &emit, &[]).0, read);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_ladder_blames_one_narrows_many_and_stops_after_three_retries() {
        let d = dir("rescue-ladder");
        let one = |s: &str| vec![s.to_string()];
        let mut l = Ladder::new();
        assert!(!l.again(&d, &[]), "일지가 비었으면 파일 탓이 아니다");
        // 여럿이면 한 스레드로, 그 안에서 하나로 가려지면 건너뛰고 다시 나란히
        assert!(l.again(&d, &["a.rb".into(), "b.rb".into()]) && l.single());
        assert!(l.again(&d, &one("b.rb")) && !l.single());
        assert!(skipped(&d) == ["b.rb"]);
        // 한 스레드인데도 여럿이면 포기
        assert!(l.again(&d, &["a.rb".into(), "c.rb".into()]) && l.single());
        assert!(!l.again(&d, &["a.rb".into(), "c.rb".into()]), "한 스레드로 읽는데도 여럿이다");
        // 이미 건너뛰는 파일이 또 후보면 나아가지 못한 것
        let mut l = Ladder::new();
        assert!(!l.again(&d, &one("b.rb")));
        // 셋을 다 써 버리면 가려내도 그만둔다 — 그래도 범인은 올라 다음에 건너뛴다
        let mut l = Ladder::new();
        assert!(l.again(&d, &one("a.rb")) && l.again(&d, &["a.rb".into(), "c.rb".into()]) && l.again(&d, &one("c.rb")));
        assert!(skipped(&d) == ["a.rb", "b.rb", "c.rb"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn suspects_are_the_journal_names_that_exist() {
        let d = dir("rescue-suspects");
        let mut bytes = vec![0u8; tsread_journal::SLOT * 3];
        bytes[..4].copy_from_slice(b"b.rb");
        bytes[tsread_journal::SLOT..tsread_journal::SLOT + 7].copy_from_slice(b"gone.rb");
        bytes[tsread_journal::SLOT * 2..tsread_journal::SLOT * 2 + 4].copy_from_slice(b"a.rb");
        let j = d.join("journal");
        std::fs::write(&j, bytes).unwrap();
        assert_eq!(suspects(&d, &j), ["a.rb", "b.rb"], "없는 파일은 빼고 경로 차례로");
        assert!(suspects(&d, &d.join("no-journal")).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn notes_name_the_skipped_files_in_both_languages() {
        let d = dir("rescue-notes");
        assert!(notes(&d).is_empty());
        blame(&d, "a.rb");
        let n = notes(&d);
        assert_eq!(n.len(), 2);
        assert!(n[0].contains("a.rb") && n[0].contains('1'), "{n:?}");
        assert!(n[1].starts_with(crate::build::GAP) && n[1].is_ascii() && n[1].contains("a.rb"), "{n:?}");
        // 영어 판은 알림 표를 거쳐 한글 없이 나가고, 한국어 판은 그대로다
        let en = crate::i18n::with(crate::i18n::Lang::En, || crate::i18n::show(&n[0]));
        assert!(en.is_ascii() && en.contains("a.rb") && en.contains("1 file"), "영어 판: {en}");
        assert_eq!(crate::i18n::with(crate::i18n::Lang::Ko, || crate::i18n::show(&n[0])), n[0]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
