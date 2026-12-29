//! Java 읽개 잇기 — readers/java/JavaSites.java 를 JDK 의 java 로 소스째 돌린다(따로 빌드하지 않음, JDK 17 이상).
//! javac 타입 분석으로 부름 지점 → 정의 파일(쓰임 표)을 내고, 다른 파일은 classpath 의 class · jar 로 본다.
//! 소스가 class 보다 새것이면(빌드 뒤 고친 파일) javac 가 소스를 읽으므로, 고친 뒤 다시 빌드하지 않아도 답이 맞다.
//!
//! classpath 는 `--java-classpath <파일>` 로 받는다 — 경로를 ':' 나 줄바꿈으로 나눈 목록(모듈마다 class 출력 폴더와
//! 의존 jar, 상대 경로는 저장소 뿌리 기준). 예: Maven 은 모듈마다 `mvn dependency:build-classpath` 결과에
//! `target/classes` 를 더한 것 — 형제 모듈이 `~/.m2` 의 jar 로 들어와도 이 저장소 소스에 있는 타입이면 그 파일로 잇는다.
//! 이 인자가 있으면 Java 는 이 읽개가 맡는다(--refs 의 Java 줄 · 문법 읽개는 Java 를 읽지 않는다).
//! class 출력이 없는 저장소도 jar 만 주면 돈다(소스 뿌리를 -sourcepath 로 넘김) — 다만 느리다.

use crate::i18n::{kof, trf};
use crate::readers::{find_tool, output, Live, Resident, Run};
use std::path::{Path, PathBuf};
use std::process::Command;

/// java 찾기: 인자 → CODE_LANES_JAVA → JAVA_HOME/bin/java → PATH
pub fn find_java(given: Option<&Path>) -> Option<PathBuf> {
    if given.is_none() && std::env::var_os("CODE_LANES_JAVA").is_none_or(|v| v.is_empty()) {
        if let Some(h) = std::env::var_os("JAVA_HOME").filter(|v| !v.is_empty()) {
            let j = PathBuf::from(h).join("bin").join("java");
            if j.is_file() {
                return Some(j);
            }
        }
    }
    find_tool(given, "CODE_LANES_JAVA", "java")
}

/// 읽개를 돌릴 명령 — javac 속 API 셋을 열고, 쓰고 난 힙을 OS 에 돌려주게 한다. CODE_LANES_JAVA_OPTS 로 JVM 옵션을 더한다(예: -Xmx2g).
fn command(java: &Path, root: &Path, readers: &Path) -> Command {
    let mut c = crate::gate::tool(java, root);
    c.args(["-XX:+UseSerialGC", "-XX:MinHeapFreeRatio=5", "-XX:MaxHeapFreeRatio=20", "-Xss8m"]);
    if let Some(o) = std::env::var_os("CODE_LANES_JAVA_OPTS") {
        c.args(o.to_string_lossy().split_whitespace());
    }
    for p in ["api", "code", "tree"] {
        c.arg("--add-exports").arg(format!("jdk.compiler/com.sun.tools.javac.{p}=ALL-UNNAMED"));
    }
    c.arg(readers.join("java").join("JavaSites.java"));
    c
}

fn java_files(files: &[String]) -> Vec<&str> {
    files.iter().filter(|f| f.ends_with(".java")).map(String::as_str).collect()
}

/// 읽개를 돌릴 수 있으면 (java, readers) — 없으면 받는 법을 알린다.
fn ready<'a>(n: usize, java: Option<&'a Path>, readers: Option<&'a Path>) -> Result<(&'a Path, &'a Path), String> {
    let Some(java) = java else {
        return Err(kof("Java 파일 {}개를 읽을 java(JDK 17 이상)가 없어 Java 선을 비웠다 — --java · CODE_LANES_JAVA · JAVA_HOME 으로 알려 준다", &[&n]));
    };
    match readers.filter(|d| d.join("java").join("JavaSites.java").is_file()) {
        Some(d) => Ok((java, d)),
        None => Err(kof("Java 파일 {}개를 읽을 readers/java 를 못 찾아 Java 선을 비웠다 — --readers 나 CODE_LANES_READERS 로 알려 준다", &[&n])),
    }
}

/// Java 쓰임 표 · 알림(한 번 돌리기).
pub fn sites(root: &Path, files: &[String], java: Option<&Path>, readers: Option<&Path>, cp: &Path, run: &Run) -> (Vec<String>, Vec<String>) {
    let list = java_files(files);
    if list.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let (java, dir) = match ready(list.len(), java, readers) {
        Ok(x) => x,
        Err(n) => return (Vec::new(), vec![n]),
    };
    let tmp = crate::maps::scratch("java");
    let (list_p, out, notes_p) = (tmp.with_extension("files"), tmp.with_extension("tsv"), tmp.with_extension("notes.txt"));
    let mut notes = Vec::new();
    if let Err(e) = std::fs::write(&list_p, list.join("\n")) {
        return (Vec::new(), vec![kof("Java: 파일 목록을 못 씀 — {}", &[&e])]);
    }
    let mut tables = Vec::new();
    let t0 = std::time::Instant::now();
    match output(command(java, root, dir).arg(root).arg(&list_p).arg(cp).arg(&out).arg(&notes_p), run) {
        Err(e) => notes.push(kof("Java 파일 {}개를 읽을 {} 를 못 돌려 Java 선을 비웠다 — {}", &[&list.len(), &java.display(), &e])),
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            if o.status.success() {
                let t = std::fs::read_to_string(&out).unwrap_or_default();
                eprintln!("{}", trf("Java: 쓰임 {}줄 · {}초", &[&t.lines().count(), &format_args!("{:.1}", t0.elapsed().as_secs_f64())]));
                tables.push(t);
                notes.extend(std::fs::read_to_string(&notes_p).unwrap_or_default().lines().filter(|l| !l.is_empty()).map(String::from));
            } else {
                let why = String::from_utf8_lossy(&o.stdout);
                let last = err.trim().lines().last().or_else(|| why.trim().lines().last()).unwrap_or("").to_string();
                notes.push(kof("Java 읽개가 실패해 Java 선을 비웠다 — {}", &[&last]));
            }
        }
    }
    for p in [&list_p, &out, &notes_p] {
        let _ = std::fs::remove_file(p);
    }
    (tables, notes)
}

/// 띄워 둔 Java 읽개 — JVM 하나가 처음 다 읽은 뒤 바뀐 .java 만 다시 분석한다(바깥 모양이 바뀌면 그 타입을 만난 파일까지).
/// 결과는 한 번 돌리기(sites)와 같다. 파일: 쓰임 표 · 알림 · 파일 목록.
pub struct JavaResident(Resident);

impl JavaResident {
    /// 띄우고 처음 결과까지 기다린다. Java 파일 · java · 읽개가 없으면 None(그때는 sites 가 알림까지 낸다).
    pub fn start(root: &Path, files: &[String], java: Option<&Path>, readers: Option<&Path>, cp: &Path, run: &Run) -> Result<Option<JavaResident>, String> {
        let list = java_files(files);
        if list.is_empty() {
            return Ok(None);
        }
        let Ok((java, dir)) = ready(list.len(), java, readers) else { return Ok(None) };
        let base = crate::maps::scratch("javares");
        let paths = vec![base.with_extension("tsv"), base.with_extension("notes.txt"), base.with_extension("files")];
        std::fs::write(&paths[2], list.join("\n")).map_err(|e| kof("Java: 파일 목록을 못 씀 — {}", &[&e]))?;
        let mut cmd = command(java, root, dir);
        cmd.arg(root).arg(&paths[2]).arg(cp).arg(&paths[0]).arg(&paths[1]).arg("--live");
        let mut r = Resident::spawn(cmd, "Java".into(), paths, run)?;
        r.ready(run)?;
        Ok(Some(JavaResident(r)))
    }
}

impl Live for JavaResident {
    fn tables(&self) -> (Vec<String>, Vec<String>) {
        (vec![self.0.read(0)], self.0.read(1).lines().filter(|l| !l.is_empty()).map(String::from).collect())
    }

    fn update(&mut self, changes: &[(char, String)], _all: &[String], _files: &[String], run: &Run) -> Result<(), String> {
        self.0.tell(changes, run)?;
        self.0.done(run)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 작은 두 파일 저장소: 한 번 돌리기와 띄워 둔 읽개가 고친 뒤에도 같은 줄을 낸다. JDK 가 없으면 건너뛴다.
    #[test]
    fn resident_matches_one_shot_after_rename() {
        let Some(java) = find_java(None) else { return };
        let readers = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../readers");
        let d = std::env::temp_dir().join(format!("code-lanes-javatest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("src/p")).unwrap();
        let put = |f: &str, s: &str| std::fs::write(d.join(f), s).unwrap();
        put("src/p/A.java", "package p;\npublic class A {\n  public static int one() { return 1; }\n  public int f;\n}\n");
        put("src/p/B.java", "package p;\nclass B {\n  int g(A a) {\n    return A.one() + a.f + new A().hashCode();\n  }\n}\n");
        put("cp.txt", "");
        let files = vec!["src/p/A.java".to_string(), "src/p/B.java".to_string()];
        let cp = d.join("cp.txt");
        let run = Run::default();
        let (t, n) = sites(&d, &files, Some(&java), Some(&readers), &cp, &run);
        assert!(n.is_empty(), "{n:?}");
        assert_eq!(t, ["src/p/B.java\t4\tsrc/p/A.java\tone\tcall\nsrc/p/B.java\t4\tsrc/p/A.java\t<init>\tcall\n"]);
        let mut live = JavaResident::start(&d, &files, Some(&java), Some(&readers), &cp, &run).unwrap().unwrap();
        assert_eq!(live.tables().0, t);
        put("src/p/A.java", "package p;\npublic class A {\n  public static int two() { return 1; }\n  public int f;\n}\n"); // 이름 바꿈 — B 의 one() 은 못 푼다
        live.update(&[('M', "src/p/A.java".to_string())], &files, &files, &run).unwrap();
        let (t2, _) = sites(&d, &files, Some(&java), Some(&readers), &cp, &run);
        assert_eq!(t2, ["src/p/B.java\t4\tsrc/p/A.java\t<init>\tcall\n"]);
        assert_eq!(live.tables().0, t2);
        drop(live);
        let _ = std::fs::remove_dir_all(&d);
    }
}
