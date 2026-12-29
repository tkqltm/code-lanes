//! 통합 시험이 함께 쓰는 것 — 내장 fixture 를 한 저장소로 모은 말뭉치, 읽기, 섞기.
#![allow(dead_code)] // 시험 파일마다 쓰는 것이 다르다

use code_lanes_tsread::read::{self, ReadOpts};
use code_lanes_tsread::resolve::FileFacts;
use code_lanes_tsread::{fixture, spec};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// 내장 fixture 의 모든 파일을 `<언어>/` 아래에 모은 (경로, 글) — 경로가 언어끼리 겹치지 않는다
pub fn corpus() -> Vec<(String, String)> {
    let specs = spec::load(None).unwrap();
    let mut out = Vec::new();
    for s in specs.iter().filter(|s| !s.fixture.trim().is_empty()) {
        out.extend(fixture::parse(&s.fixture).0.into_iter().map(|(p, src)| (format!("{}/{p}", s.id), src)));
    }
    out
}

/// 겹치지 않는 임시 폴더(비어 있다). 부른 쪽이 지운다
pub fn temp(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!("code-lanes-tsread-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub fn write(root: &Path, files: &[(String, String)]) {
    for (f, t) in files {
        let p = root.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap();
    }
}

/// 파일들을 디스크에 쓰고 `read_files` 로 읽는다(주어진 차례대로)
pub fn facts(files: &[(String, String)]) -> Vec<FileFacts> {
    let d = temp("facts");
    write(&d, files);
    let specs = spec::load(None).unwrap();
    let list: Vec<String> = files.iter().map(|(f, _)| f.clone()).collect();
    let (facts, notes) = read::read_files(&specs, &d, &list, &ReadOpts::default());
    let _ = std::fs::remove_dir_all(&d);
    assert!(notes.is_empty(), "{notes:?}");
    facts
}

/// xorshift 로 섞는다(같은 seed 는 같은 차례)
pub fn shuffle<T>(v: &mut [T], seed: u64) {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

/// 두 표가 다르면 처음 어긋나는 줄을 보이며 깨뜨린다(표 전체는 찍지 않는다)
pub fn same_text(want: &str, got: &str, what: &str) {
    if want == got {
        return;
    }
    let (w, g): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    let i = (0..w.len().max(g.len())).find(|&i| w.get(i) != g.get(i)).unwrap_or(0);
    panic!("{what}: 줄 수 {} → {}, {}번째 줄부터 다름\n  원래 {:?}\n  지금 {:?}", w.len(), g.len(), i + 1, w.get(i), g.get(i));
}
