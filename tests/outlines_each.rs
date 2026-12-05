//! Outlines read side by side answer in the order of the paths, and a file
//! that cannot be read is an error, as it was when they were read in turn.

mod support;

use codeglance::cache::MemoryCache;
use codeglance::outline::Outliners;
use codeglance::outlines::Outlines;
use support::TempRepo;

/// Enough files for several readers.
const FILES: usize = 300;

fn repo() -> (TempRepo, Vec<String>) {
    let repo = TempRepo::new();
    let paths: Vec<String> = (0..FILES).map(|n| format!("src/f{n:03}.ts")).collect();
    for (n, path) in paths.iter().enumerate() {
        repo.write(path, &format!("export const c{n} = {n};\n"));
    }
    repo.commit();
    (repo, paths)
}

fn outlines() -> Outlines {
    Outlines::new(Box::new(MemoryCache::default()), Outliners::standard())
}

#[test]
fn every_answer_comes_in_the_order_of_its_path() {
    let (repo, paths) = repo();
    let scanned = repo.scan();
    let names = outlines()
        .each(&scanned, &paths, |path, outline| {
            (path.to_owned(), outline.symbols[0].name.clone())
        })
        .unwrap();
    let expected: Vec<(String, String)> = paths
        .iter()
        .enumerate()
        .map(|(n, path)| (path.clone(), format!("c{n}")))
        .collect();
    assert_eq!(names, expected);
    let few = outlines()
        .each(&scanned, &paths[..2], |path, _| path.to_owned())
        .unwrap();
    assert_eq!(few, paths[..2]);
}

#[test]
fn a_file_git_does_not_know_is_an_error_wherever_it_is() {
    let (repo, mut paths) = repo();
    let scanned = repo.scan();
    paths.insert(FILES / 2, "src/missing.ts".to_owned());
    let error = outlines()
        .each(&scanned, &paths, |_, _| ())
        .unwrap_err()
        .to_string();
    assert!(error.contains("src/missing.ts"), "{error}");
    assert!(
        outlines()
            .each(&scanned, &paths[FILES / 2..FILES / 2 + 1], |_, _| ())
            .is_err()
    );
}
