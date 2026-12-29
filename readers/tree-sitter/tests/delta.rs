//! `serve --delta` — 처음에만 --out 을 통째로 쓰고, 그 뒤 바퀴는 달라진 파일의 조각만 --delta 에 쓴다.
//! 받은 조각을 경로마다 갈아 끼워 경로 차례로 이은 글은 늘 같은 목록(--files · --emit · --paths)의 `sites` 와 바이트까지 같다.

mod common;

use code_lanes_tsread::laps::Laps;
use code_lanes_tsread::read::{self, ReadOpts};
use code_lanes_tsread::resolve::{self, ResolveOpts};
use code_lanes_tsread::spec::{self, Spec};
use code_lanes_tsread::report;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{BufRead, BufReader, Lines, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// 띄운 읽개 하나. 놓을 때 stdin 을 닫아 끝내고, 시험이 깨진 길에서는 이 시험이 띄운 것만 죽인다
struct Reader {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Lines<BufReader<ChildStdout>>,
}

impl Reader {
    /// work 의 목록 파일 files(· emit · paths)로 띄우고 ready 줄의 칸들을 함께 낸다
    fn spawn(root: &Path, work: &Path, lists: &[&str], out: &str, delta: Option<&str>, full_pct: Option<&str>) -> (Reader, Vec<String>) {
        let mut c = Command::new(env!("CARGO_BIN_EXE_code-lanes-tsread"));
        c.env("HOME", work).env("XDG_CONFIG_HOME", work).env("XDG_CACHE_HOME", work).env("XDG_RUNTIME_DIR", work);
        c.env_remove("CODE_LANES_TSREAD_QUERIES").env_remove("CODE_LANES_TSREAD_LAPS").env_remove("CODE_LANES_TSREAD_FULL_PCT");
        if let Some(p) = full_pct {
            c.env("CODE_LANES_TSREAD_FULL_PCT", p);
        }
        c.arg("serve").arg(root);
        for name in lists {
            c.arg(format!("--{name}")).arg(work.join(name));
        }
        c.arg("--out").arg(work.join(out));
        // 서버는 --delta 를 맨 뒤에 붙인다
        if let Some(d) = delta {
            c.arg("--delta").arg(work.join(d));
        }
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut me = Reader { child, stdin, stdout };
        let ready = me.answer("ready");
        (me, ready)
    }

    fn answer(&mut self, want: &str) -> Vec<String> {
        let line = self.stdout.next().expect("읽개가 먼저 끝났다").unwrap();
        let cells: Vec<String> = line.split(' ').map(String::from).collect();
        assert_eq!(cells[0], want, "{line}");
        cells
    }

    /// "changed\tM:…" 한 줄을 보내고 done 줄의 칸들을 받는다
    fn tell(&mut self, changed: &[String]) -> Vec<String> {
        let line: String = std::iter::once("changed".to_string()).chain(changed.iter().cloned()).collect::<Vec<_>>().join("\t");
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").and_then(|_| stdin.flush()).unwrap();
        self.answer("done")
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        drop(self.stdin.take());
        if std::thread::panicking() {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

/// delta 파일 → (차례, [(경로, 글)]). 머리에 적은 조각 수 · 줄 수가 실제와 다르거나 남는 줄이 있으면 깨진다
fn parse_delta(text: &str) -> (u64, Vec<(String, String)>) {
    let mut lines = text.split_inclusive('\n');
    let head = |what: &str, lines: &mut std::str::SplitInclusive<'_, char>| -> Vec<String> {
        let l = lines.next().unwrap_or_else(|| panic!("{what} 머리가 없다:\n{text}"));
        let l = l.strip_suffix('\n').unwrap_or_else(|| panic!("{what} 머리에 줄바꿈이 없다: {l:?}"));
        let cells: Vec<String> = l.split('\t').map(String::from).collect();
        assert_eq!((cells.len(), cells[0].as_str()), (3, what), "{l:?}");
        cells
    };
    let first = head("#delta", &mut lines);
    let (seq, count): (u64, usize) = (first[1].parse().unwrap(), first[2].parse().unwrap());
    let mut out = Vec::new();
    for _ in 0..count {
        let file = head("#file", &mut lines);
        let (path, n): (&str, usize) = (&file[1], file[2].parse().unwrap());
        let body: String = (0..n)
            .map(|_| {
                let l = lines.next().unwrap_or_else(|| panic!("{path}: 줄이 모자란다"));
                assert!(l.ends_with('\n') && l.split('\t').next() == Some(path), "{path}: 남의 줄 {l:?}");
                l
            })
            .collect();
        out.push((path.to_string(), body));
    }
    assert_eq!(lines.next(), None, "남는 줄:\n{text}");
    (seq, out)
}

/// 표를 쓴 파일(첫 칸)마다 나눈다
fn by_file(table: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for l in table.split_inclusive('\n') {
        out.entry(l.split('\t').next().unwrap().to_string()).or_default().push_str(l);
    }
    out
}

/// 지금의 목록 · emit · paths 를 처음부터 푼 표(명령 `sites` 와 같은 길 — tests/api.rs)
fn fresh(specs: &[Spec], root: &Path, files: &[String], emit: Option<&HashSet<String>>, paths: &[String]) -> String {
    let (mut facts, _) = read::read_files(specs, root, files, &ReadOpts::default());
    read::add_paths(&mut facts, paths);
    report::tsv(&resolve::resolve(specs, &facts, &ResolveOpts { emit, ..Default::default() }, &mut Laps::default()))
}

fn list_text(v: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    v.into_iter().map(|s| format!("{}\n", s.as_ref())).collect()
}

/// 작은 ts 저장소와 그 옆의 작업 폴더(목록 파일 files)
fn small(tag: &str) -> (PathBuf, PathBuf) {
    let d = common::temp(tag);
    let (root, work) = (d.join("root"), d.join("work"));
    std::fs::create_dir_all(&work).unwrap();
    common::write(&root, &[("src/a.ts".into(), "export function load() {}\nexport function save() {}\n".into()), ("src/b.ts".into(), "import { load } from './a';\nload();\n".into()), ("src/c.ts".into(), "import { save } from './a';\nsave();\n".into())]);
    std::fs::write(work.join("files"), list_text(["src/a.ts", "src/b.ts", "src/c.ts"])).unwrap();
    (root, work)
}

#[test]
fn ready_says_delta_only_when_asked() {
    let (root, work) = small("delta-ready");
    for delta in [None, Some("delta")] {
        let (mut r, ready) = Reader::spawn(&root, &work, &["files"], "out.tsv", delta, None);
        assert_eq!(ready.len(), if delta.is_some() { 3 } else { 2 }, "{ready:?}");
        assert!(ready[1].parse::<f64>().is_ok(), "{ready:?}");
        assert_eq!(ready.get(2).map(String::as_str), delta.map(|_| "delta"), "{ready:?}");
        // done 은 늘 <초> <다시 뽑은 수> <바뀐 조각 수>
        let done = r.tell(&["M:src/b.ts".into()]);
        assert_eq!((done.len(), done[2].as_str(), done[3].as_str()), (4, "1", "0"), "{done:?}");
    }
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

#[test]
fn delta_run_leaves_out_file_alone() {
    let (root, work) = small("delta-out");
    let (mut r, _) = Reader::spawn(&root, &work, &["files"], "out.tsv", Some("delta"), None);
    let out = work.join("out.tsv");
    let mark = || {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata(&out).unwrap();
        (std::fs::read_to_string(&out).unwrap(), m.ino(), m.modified().unwrap())
    };
    let first = mark();
    assert!(first.0.contains("src/b.ts\t2\tsrc/a.ts\tload\tcall"), "{}", first.0);
    assert!(!work.join("delta").exists(), "처음에는 --out 만 쓴다");
    let delta = || parse_delta(&std::fs::read_to_string(work.join("delta")).unwrap());

    // 부름 하나 더함 → 그 파일의 조각만
    std::fs::write(root.join("src/b.ts"), "import { load } from './a';\nload();\nload();\n").unwrap();
    let done = r.tell(&["M:src/b.ts".into()]);
    assert_eq!(done[3], "1", "{done:?}");
    let (seq, pieces) = delta();
    assert_eq!((seq, pieces.len(), pieces[0].0.as_str(), pieces[0].1.lines().count()), (1, 1, "src/b.ts", 3), "{pieces:?}");

    // 바뀐 것이 없어도 바퀴마다 delta 를 쓴다(차례가 건너뛰지 않게)
    r.tell(&[]);
    assert_eq!(delta(), (2, Vec::new()));

    // 목록에서 빠진 파일은 줄 수 0 인 조각
    std::fs::remove_file(root.join("src/c.ts")).unwrap();
    std::fs::write(work.join("files"), list_text(["src/a.ts", "src/b.ts"])).unwrap();
    r.tell(&["D:src/c.ts".into()]);
    assert_eq!(delta(), (3, vec![("src/c.ts".to_string(), String::new())]));

    assert_eq!(mark(), first, "--delta 를 받았으면 처음 뒤에는 --out 을 안 쓴다");
    let mut left: Vec<String> = std::fs::read_dir(&work).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    assert_eq!(left, ["delta", "files", "out.tsv"], "임시 파일이 남지 않는다");
    drop(r);
    let _ = std::fs::remove_dir_all(root.parent().unwrap());
}

/// 씨앗 고정 난수(xorshift)
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// 디스크에 있는 것과 목록 세 벌
struct Repo {
    root: PathBuf,
    work: PathBuf,
    /// 디스크의 파일 → 글
    disk: BTreeMap<String, String>,
    /// 읽는 목록에서 뺀 파일(디스크에는 있다 — --paths 로만 안다)
    unread: BTreeSet<String>,
    /// 줄을 안 내는 파일
    quiet: BTreeSet<String>,
    /// --paths 에 `/` 를 붙여 적는 파일(읽지 않는 파일)
    bare: BTreeSet<String>,
}

impl Repo {
    fn files(&self) -> Vec<String> {
        self.disk.keys().filter(|f| !self.unread.contains(*f)).cloned().collect()
    }

    fn emit(&self) -> HashSet<String> {
        self.files().into_iter().filter(|f| !self.quiet.contains(f)).collect()
    }

    fn paths(&self) -> Vec<String> {
        self.disk.keys().map(|p| if self.bare.contains(p) { format!("/{p}") } else { p.clone() }).collect()
    }

    fn write_lists(&self) {
        std::fs::write(self.work.join("files"), list_text(self.files())).unwrap();
        let mut emit: Vec<String> = self.emit().into_iter().collect();
        emit.sort();
        std::fs::write(self.work.join("emit"), list_text(emit)).unwrap();
        std::fs::write(self.work.join("paths"), list_text(self.paths())).unwrap();
    }

    fn put(&mut self, f: &str, text: String) {
        common::write(&self.root, &[(f.to_string(), text.clone())]);
        self.disk.insert(f.to_string(), text);
    }

    fn pick(&self, rng: &mut Rng) -> String {
        self.disk.keys().nth(rng.below(self.disk.len())).unwrap().clone()
    }

    /// 읽는 목록에 없는 파일 하나의 `/` 표시를 뒤집는다(코드 파일 ↔ 읽지 않는 파일). 그런 파일이 없으면 None
    fn flip(&mut self, rng: &mut Rng) -> Option<String> {
        let out: Vec<&String> = self.unread.iter().collect();
        let p = (!out.is_empty()).then(|| out[rng.below(out.len())].clone())?;
        if !self.bare.remove(&p) {
            self.bare.insert(p.clone());
        }
        Some(p)
    }

    /// 고침 하나. 알릴 칸들("M:…" 등)과 무엇을 했는지를 낸다. 도장만으로 찾는 길도 지나게 글 고침은 크기가 늘 달라진다
    fn edit(&mut self, rng: &mut Rng, step: usize) -> (Vec<String>, String) {
        let f = self.pick(rng);
        let lines: Vec<String> = self.disk[&f].split_inclusive('\n').map(String::from).collect();
        match rng.below(10) {
            0 | 1 => {
                let mut l = lines.clone();
                l.insert(rng.below(l.len() + 1), "\n".into());
                self.put(&f, l.concat());
                (vec![format!("M:{f}")], format!("줄 넣기 {f}"))
            }
            2 => {
                let mut l = lines.clone();
                if !l.is_empty() {
                    l.remove(rng.below(l.len()));
                }
                self.put(&f, l.concat());
                (vec![format!("M:{f}")], format!("줄 빼기 {f}"))
            }
            3 => {
                let mut l = lines.clone();
                let from = rng.below(l.len());
                let block: Vec<String> = l.iter().skip(from).take(2 + rng.below(8)).cloned().collect();
                let at = rng.below(l.len() + 1);
                l.splice(at..at, block);
                self.put(&f, l.concat());
                (vec![format!("M:{f}")], format!("덩이 베끼기 {f}"))
            }
            4 => {
                // 같은 폴더(같은 이름의 정의가 늘어남) 또는 새 폴더에 베껴 더한다
                let (dir, base) = f.rsplit_once('/').unwrap_or(("", f.as_str()));
                let to = if rng.below(2) == 0 { format!("{dir}/n{step}_{base}") } else { format!("{dir}/d{step}/{base}") };
                let to = to.trim_start_matches('/').to_string();
                self.put(&to, lines.concat());
                (vec![format!("A:{to}")], format!("더하기 {f} → {to}"))
            }
            5 => {
                std::fs::remove_file(self.root.join(&f)).unwrap();
                self.disk.remove(&f);
                self.unread.remove(&f);
                self.quiet.remove(&f);
                self.bare.remove(&f);
                (vec![format!("D:{f}")], format!("지우기 {f}"))
            }
            6 => {
                self.put(&f, lines.concat());
                (vec![format!("M:{f}")], format!("도장만 {f}"))
            }
            7 => {
                if !self.quiet.remove(&f) {
                    self.quiet.insert(f.clone());
                }
                (Vec::new(), format!("emit 들고 남 {f}"))
            }
            _ => {
                if !self.unread.remove(&f) {
                    self.unread.insert(f.clone());
                }
                (Vec::new(), format!("읽는 목록 ↔ 경로만 {f}"))
            }
        }
    }
}

#[test]
fn applied_deltas_equal_a_fresh_sites_run() {
    const STEPS: usize = 200;
    const LANGS: [&str; 9] = ["typescript", "javascript", "python", "java", "go", "c", "ruby", "php", "bash"];
    let specs = spec::load(None).unwrap();
    let d = common::temp("delta-steps");
    let mut repo = Repo { root: d.join("root"), work: d.join("work"), disk: BTreeMap::new(), unread: BTreeSet::new(), quiet: BTreeSet::new(), bare: BTreeSet::new() };
    std::fs::create_dir_all(&repo.work).unwrap();
    for (f, t) in common::corpus() {
        if LANGS.contains(&f.split('/').next().unwrap()) {
            repo.put(&f, t);
        }
    }
    assert!(repo.disk.len() >= 40, "말뭉치가 너무 작다: {}", repo.disk.len());
    repo.write_lists();

    // 두 벌 — 기본 문턱(30%)과 100%(늘 좁혀 푼다)
    let lists = ["files", "emit", "paths"];
    let want = fresh(&specs, &repo.root, &repo.files(), Some(&repo.emit()), &repo.paths());
    assert!(want.lines().count() > 100, "낸 줄이 너무 적다: {}", want.lines().count());
    let mut readers: Vec<(Reader, &str, BTreeMap<String, String>)> = [("delta30", None), ("delta100", Some("100"))]
        .into_iter()
        .map(|(delta, pct)| {
            let out = format!("{delta}.tsv");
            let (r, _) = Reader::spawn(&repo.root, &repo.work, &lists, &out, Some(delta), pct);
            common::same_text(&want, &std::fs::read_to_string(repo.work.join(&out)).unwrap(), "처음 --out");
            (r, delta, by_file(&want))
        })
        .collect();

    let mut rng = Rng(0x5EED_D311A);
    // `/` 표시 뒤집기는 난수를 따로 쓴다 — 디스크 고침의 차례가 그것 때문에 달라지지 않게
    let mut marks = Rng(0x0BAD_5EED);
    let (mut changed_steps, mut flips) = (0, 0);
    for step in 1..=STEPS {
        let (mut told, mut what) = repo.edit(&mut rng, step);
        // 셋에 하나는 같은 걸음에 `/` 표시도 뒤집는다 — 표를 바꾸는 고침의 몫은 줄이지 않게
        if marks.below(3) == 0 {
            if let Some(p) = repo.flip(&mut marks) {
                what = format!("{what} · 코드 ↔ 읽지 않음 {p}");
                flips += 1;
            }
        }
        repo.write_lists();
        // 셋에 하나는 알리지 않는다 — 도장과 목록만으로 찾아야 한다
        if rng.below(3) == 0 {
            told.clear();
        }
        let want = fresh(&specs, &repo.root, &repo.files(), Some(&repo.emit()), &repo.paths());
        for (r, delta, shadow) in &mut readers {
            let done = r.tell(&told);
            let (seq, pieces) = parse_delta(&std::fs::read_to_string(repo.work.join(&delta)).unwrap());
            let what = format!("{delta} {step}걸음 {what} (알림 {told:?})");
            assert_eq!((seq, pieces.len().to_string()), (step as u64, done[3].clone()), "{what}");
            changed_steps += usize::from(!pieces.is_empty());
            for (path, text) in pieces {
                if text.is_empty() {
                    assert!(shadow.remove(&path).is_some(), "{what}: 없던 조각을 비웠다 {path}");
                } else {
                    assert_ne!(shadow.get(&path), Some(&text), "{what}: 안 바뀐 조각을 냈다 {path}");
                    shadow.insert(path, text);
                }
            }
            common::same_text(&want, &shadow.values().map(String::as_str).collect::<String>(), &what);
        }
    }
    // 걸음마다 어느 파일을 고칠지는 난수와 말뭉치 크기가 정해, 시험 파일을 더하면 몫이 조금 흔들린다(192/400 도 나왔다) — 40% 아래일 때만 막는다
    assert!(changed_steps * 5 > STEPS * 2 * 2, "표가 바뀐 걸음이 너무 적다: {changed_steps}/{}", STEPS * 2);
    assert!(flips > STEPS / 10, "`/` 표시를 뒤집은 걸음이 너무 적다: {flips}");
    drop(readers);
    let _ = std::fs::remove_dir_all(&d);
}
