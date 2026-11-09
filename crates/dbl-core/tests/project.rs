//! Projects on disk.

use std::path::PathBuf;

use dbl_core::project::{Project, default_projects_dir};
use dbl_core::{ChipType, builtins};

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dbl-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn default_folder_is_named_after_the_app() {
    let dir = default_projects_dir();
    if std::env::var_os("DBL_PROJECTS_DIR").is_none() {
        assert!(dir.ends_with("DigitalBinaryLogic/Projects") || dir.ends_with("DigitalBinaryLogic\\Projects"));
    }
}

#[test]
fn create_save_and_load() {
    let root = temp_dir("project");
    let mut p = Project::create(&root, "Bench").expect("creates");
    let mut chip = builtins::all()
        .into_iter()
        .find(|c| c.chip_type == ChipType::Nand)
        .expect("nand");
    chip.name = "MY_NAND".into();
    chip.chip_type = ChipType::Custom;
    p.save_chip(chip).expect("saves");
    assert_eq!(Project::list(&root), vec!["Bench".to_string()]);

    let (loaded, warnings) = Project::load(&root.join("Bench")).expect("loads");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert!(loaded.library.get("my_nand").is_some());
    assert!(loaded.library.get("RAM-64K").is_some());
    // Every built-in is in some bottom-bar group.
    for t in builtins::default_collections().into_iter().flat_map(|(_, c)| c) {
        assert!(
            loaded
                .description
                .chip_collections
                .iter()
                .any(|c| c.chips.iter().any(|n| n == t.name())),
            "{} missing",
            t.name()
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn project_names_cannot_be_paths() {
    let root = temp_dir("names");
    assert!(Project::create(&root, "../escape").is_err());
    assert!(Project::create(&root, "a/b").is_err());
    let _ = std::fs::remove_dir_all(&root);
}
