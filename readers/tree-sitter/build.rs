//! queries/<언어>/ 의 lang.json · tags.scm · fixture.txt 를 실행 파일에 박는 표(EMBEDDED)를 만든다.
//! 표에는 파일의 자리가 아니라 글을 적는다. 자리를 적으면 빌드 폴더를 함께 쓰는 다른 작업 폴더의 질의가 박히고, 그 폴더를 지우면 빌드가 깨진다.

fn main() {
    // 늘 이 꾸러미의 폴더에서 돈다(cargo 의 약속). 컴파일할 때의 자리(env!)를 쓰면 다른 작업 폴더를 볼 수 있다.
    let dir = std::path::Path::new("queries");
    // 폴더 감시는 하위 파일까지 본다. 파일마다 적으면 없는 파일(fixture 없는 언어)이 늘 "바뀜" 이 되어 매번 다시 빌드한다.
    println!("cargo:rerun-if-changed=queries");
    let mut ids: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.path().join("lang.json").is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    ids.sort();
    let mut out = String::from("pub static EMBEDDED: &[(&str, &str, &str, &str)] = &[\n");
    for id in &ids {
        let p = dir.join(id);
        let inc = |f: &str| match std::fs::read_to_string(p.join(f)) {
            Ok(text) => format!("{text:?}"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "\"\"".into(),
            Err(e) => panic!("{}: {e}", p.join(f).display()),
        };
        out.push_str(&format!("    ({id:?}, {}, {}, {}),\n", inc("lang.json"), inc("tags.scm"), inc("fixture.txt")));
    }
    out.push_str("];\n");
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("queries.rs");
    std::fs::write(dest, out).expect("queries.rs 쓰기");
}
