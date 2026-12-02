use codeglance::embed::ModelLocation;
use codeglance::embed::shape::{LENGTHS, PAD_ID, pad};
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn tokens_take_the_smallest_length_that_holds_them() {
    let short = pad(&[101, 7, 102], &LENGTHS);
    assert_eq!(short.length, 128);
    assert_eq!(&short.input_ids[..4], &[101, 7, 102, PAD_ID]);
    assert_eq!(short.input_ids.len(), 128);
    assert_eq!(short.attention_mask.iter().sum::<i32>(), 3);
    assert_eq!(&short.attention_mask[..4], &[1, 1, 1, 0]);
    assert_eq!(pad(&[1; 128], &LENGTHS).length, 128);
    assert_eq!(pad(&[1; 129], &LENGTHS).length, 256);
    assert_eq!(pad(&[1; 300], &LENGTHS).length, 512);
}

#[test]
fn tokens_past_the_longest_length_are_cut() {
    let long = pad(&[5; 700], &LENGTHS);
    assert_eq!(long.length, 512);
    assert_eq!(long.input_ids, vec![5; 512]);
    assert_eq!(long.attention_mask, vec![1; 512]);
}

struct Layout {
    _dir: tempfile::TempDir,
    home: PathBuf,
}

/// A home with the default model and tokenizer, and a custom model folder
/// with its own tokenizer beside it.
fn layout() -> Layout {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().to_path_buf();
    let mk_model = |path: &Path| fs::create_dir_all(path).unwrap();
    let mk_file = |path: &Path| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "{}").unwrap();
    };
    mk_model(&home.join(".cache/codeglance/coreml/CodeRankEmbed-3c4b608.mlpackage"));
    mk_file(&home.join(".cache/codeglance/models/CodeRankEmbed-3c4b608/tokenizer.json"));
    mk_model(&home.join("custom/m.mlpackage"));
    mk_file(&home.join("custom/tokenizer.json"));
    mk_model(&home.join("bare/m.mlpackage"));
    mk_file(&home.join("elsewhere/tok.json"));
    Layout { _dir: dir, home }
}

#[test]
fn the_default_model_is_found_under_home() {
    let l = layout();
    let found = ModelLocation::resolve(None, None, None, Some(l.home.clone())).unwrap();
    assert!(
        found
            .model
            .ends_with("coreml/CodeRankEmbed-3c4b608.mlpackage")
    );
    assert!(
        found
            .tokenizer
            .ends_with("CodeRankEmbed-3c4b608/tokenizer.json")
    );
    assert_eq!(
        ModelLocation::resolve(None, None, None, None),
        None,
        "no home"
    );
}

#[test]
fn an_explicit_model_wins_and_takes_the_tokenizer_beside_it() {
    let l = layout();
    let custom = l.home.join("custom/m.mlpackage");
    let env = Some(l.home.join("bare/m.mlpackage").into_os_string());
    let found = ModelLocation::resolve(
        Some(custom.clone()),
        None,
        env.clone(),
        Some(l.home.clone()),
    )
    .unwrap();
    assert_eq!(found.model, custom, "the argument beats the environment");
    assert_eq!(found.tokenizer, l.home.join("custom/tokenizer.json"));
    let from_env = ModelLocation::resolve(None, None, env, Some(l.home.clone())).unwrap();
    assert_eq!(from_env.model, l.home.join("bare/m.mlpackage"));
    assert!(
        from_env
            .tokenizer
            .ends_with("CodeRankEmbed-3c4b608/tokenizer.json"),
        "nothing beside it: the default tokenizer"
    );
    let tokenizer = l.home.join("elsewhere/tok.json");
    let explicit =
        ModelLocation::resolve(Some(custom), Some(tokenizer.clone()), None, None).unwrap();
    assert_eq!(explicit.tokenizer, tokenizer);
}

#[test]
fn a_missing_model_or_tokenizer_is_no_model_and_never_the_default() {
    let l = layout();
    let home = Some(l.home.clone());
    let missing = l.home.join("nowhere.mlpackage");
    assert_eq!(
        ModelLocation::resolve(Some(missing.clone()), None, None, home.clone()),
        None
    );
    let env = Some(missing.into_os_string());
    assert_eq!(ModelLocation::resolve(None, None, env, home.clone()), None);
    let custom = Some(l.home.join("custom/m.mlpackage"));
    let no_tokenizer = Some(l.home.join("custom/none.json"));
    assert_eq!(
        ModelLocation::resolve(custom, no_tokenizer, None, home),
        None
    );
    let a_file = Some(l.home.join("custom/tokenizer.json"));
    assert_eq!(
        ModelLocation::resolve(a_file, None, None, None),
        None,
        "not a package"
    );
}
