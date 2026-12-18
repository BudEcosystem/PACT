//! P23. A skill folder is an Agent Skills bundle: beside SKILL.md it may carry any files (a `core/` package its
//! scripts import, a `requirements.txt`). They used to be read as fields and refused as unknown ones; they are the
//! skill's `files` now, by path, while `scripts/` and the fields stay what they were.

use camino::Utf8PathBuf;
use pact_diag::Diagnostics;
use pact_doc::Value;
use pact_loader::Loader;
use std::fs;

fn tree() -> Utf8PathBuf {
    let base = Utf8PathBuf::from(std::env::temp_dir().to_string_lossy().to_string())
        .join(format!("pact-p23-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let skill = base.join("skills/gif");
    fs::create_dir_all(skill.join("core")).unwrap();
    fs::create_dir_all(skill.join("scripts")).unwrap();
    fs::write(base.join("workspace.yaml"), "name: gifs\n").unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\nname: gif\ndescription: Makes small GIFs for chat.\n---\nRun scripts/make.py.\n",
    )
    .unwrap();
    fs::write(skill.join("core/easing.py"), "def ease(t):\n    return t\n").unwrap();
    fs::write(skill.join("requirements.txt"), "pillow\n").unwrap();
    fs::write(skill.join("scripts/make.py"), "print('gif')\n").unwrap();
    base
}

#[test]
fn a_skills_other_files_are_its_files_and_nothing_else_changes() {
    let root = tree();
    let mut d = Diagnostics::new();
    let doc = Loader::new(root.clone()).load(&root, &mut d).expect("the workspace loads");
    let _ = fs::remove_dir_all(&root);
    assert!(!d.has_errors(), "{}", d.render());

    let skill = doc.get("skills").and_then(|s| s.get("gif")).expect("the skill is read");
    assert!(skill.get("core").is_none() && skill.get("requirements").is_none(), "no unknown fields");
    let Some(Value::Payload(files)) = skill.get("files").map(|n| &n.value) else {
        panic!("the other files are a payload: {:?}", skill.get("files"))
    };
    let paths: Vec<&str> = files.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["core/easing.py", "requirements.txt"]);
    assert!(files.files.iter().all(|f| !f.digest.is_empty() && f.size_bytes > 0));
    let Some(Value::Payload(scripts)) = skill.get("scripts").map(|n| &n.value) else {
        panic!("scripts/ stays its own payload")
    };
    assert_eq!(scripts.files.len(), 1);
    assert!(skill.get("description").is_some() && skill.get("content").is_some());
}
