use std::path::PathBuf;

use aa_matome_studio_lib::application::{content, legacy, project, publish, AppState};

/// ローカルに旧projectがある場合だけ明示実行するread-only smoke test。
#[test]
#[ignore = "AA_LEGACY_PROJECT を指定して実データ検証するときだけ実行"]
fn imports_publishes_and_reopens_a_real_legacy_project() {
    let legacy_root = PathBuf::from(std::env::var("AA_LEGACY_PROJECT").expect("AA_LEGACY_PROJECT"));
    let scan = legacy::scan_legacy_project(&legacy_root).expect("scan real legacy project");
    assert!(scan.database_path.is_some(), "legacy DB must exist");
    assert!(scan.counts.threads > 0);
    assert!(scan.counts.posts > 0);

    let selected = scan
        .json_candidates
        .iter()
        .filter(|candidate| candidate.valid)
        .max_by_key(|candidate| match candidate.directory.as_str() {
            "006_episodes" => 4,
            "005_episodes" => 3,
            "004_json" => 2,
            "004_episodes" => 1,
            _ => 0,
        })
        .map(|candidate| vec![candidate.path.clone()])
        .unwrap_or_default();

    let temporary = tempfile::tempdir().expect("temporary smoke root");
    let project_root = temporary.path().join("imported-project");
    let state = AppState::default();
    project::create_project(&state, &project_root, "実データsmoke").expect("create target");
    let imported = legacy::import_legacy_project(&state, &legacy_root, &selected).expect("import");
    eprintln!(
        "real smoke: threads={}, posts={}, references={}, episodes={}, episode_posts={}, raw_files={}, warnings={}, conflicts={}",
        imported.counts.threads,
        imported.counts.posts,
        imported.counts.references,
        imported.counts.episodes,
        imported.counts.episode_posts,
        imported.counts.raw_files,
        imported.counts.warnings,
        imported.counts.conflicts,
    );
    assert!(imported.counts.threads > 0);
    assert!(imported.counts.posts > 0);
    assert!(imported.counts.episodes > 0);
    assert!(imported.counts.episode_posts > 0);

    let built = publish::publish_site(&state).expect("publish imported project");
    assert!(PathBuf::from(&built.output_path)
        .join("index.html")
        .is_file());
    project::close_project(&state).expect("close");
    project::open_project(&state, &project_root).expect("reopen");
    let episodes = content::list_episodes(&state).expect("persistent episodes");
    assert!(!episodes.is_empty());
}
