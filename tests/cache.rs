mod support;

use codeglance::cache::{
    CACHE_DIR, FORMAT_VERSION, FileCache, OLDER_FORMATS, OUTLINER_VERSION, OutlineCache, PRUNE_AGE,
    TOOL_DIR,
};
use codeglance::outline::{Outline, Outliner, Outliners, TypeScript};
use codeglance::outlines::Outlines;
use codeglance::repo::{Root, SingleRoot};
use codeglance::tools::Tools;
use std::fs::{self, File};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, SystemTime};
use support::{TempRepo, count};

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

fn outline() -> Outline {
    Outline {
        parsed_as: "typescript".into(),
        lines: 3,
        symbols: Vec::new(),
    }
}

fn entry_path(repo: &TempRepo, sha: &str) -> std::path::PathBuf {
    repo.root()
        .join(CACHE_DIR)
        .join(TOOL_DIR)
        .join(FORMAT_VERSION)
        .join(&sha[..2])
        .join(format!("{sha}.json"))
}

#[test]
fn a_second_look_at_an_unchanged_file_parses_it_again() {
    let repo = TempRepo::new();
    repo.write("src/a.ts", "export class A {}\n")
        .write("src/b.ts", "export class B {}\n")
        .commit();
    let (tools, parses) = repo.tools();
    tools.map_project("src").unwrap();
    assert_eq!(count(&parses), 2);
    tools.map_project("src").unwrap();
    tools.map_file("src/a.ts").unwrap();
    tools.find_symbol("A", None).unwrap();
    assert_eq!(count(&parses), 2, "every later look is a cache hit");
}

#[test]
fn the_disk_cache_is_not_shared_between_runs() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let run = |parses: &Arc<AtomicUsize>| {
        let outlines = Outlines::new(
            Box::new(FileCache::new(repo.root())),
            counting_parsers(parses),
        );
        Tools::new(
            Box::new(SingleRoot::new(repo.root().to_path_buf())),
            outlines,
        )
        .map_file("a.ts")
        .unwrap()
    };
    let first = Arc::new(AtomicUsize::new(0));
    let second = Arc::new(AtomicUsize::new(0));
    assert_eq!(run(&first), run(&second));
    assert_eq!((count(&first), count(&second)), (1, 0));
}

fn counting_parsers(parses: &Arc<AtomicUsize>) -> Outliners {
    use codeglance::outline::{Outliner, TypeScript};
    let wrapped: Box<dyn Outliner> = Box::new(support::Counting {
        inner: Box::new(TypeScript),
        parses: parses.clone(),
    });
    Outliners::new(vec![wrapped])
}

#[test]
fn a_corrupt_entry_is_served_or_crashes_the_lookup() {
    let repo = TempRepo::new();
    let cache = FileCache::new(repo.root());
    cache.put(SHA, &outline());
    assert_eq!(cache.get(SHA), Some(outline()));
    fs::write(entry_path(&repo, SHA), b"{\"parsed_as\": tru").unwrap();
    assert_eq!(cache.get(SHA), None);
    fs::write(entry_path(&repo, SHA), [0xff, 0x00, 0x7b]).unwrap();
    assert_eq!(cache.get(SHA), None);
    cache.put(SHA, &outline());
    assert_eq!(cache.get(SHA), Some(outline()), "a miss is written again");
}

#[test]
fn a_corrupt_entry_on_disk_keeps_the_file_from_being_outlined() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let sha = repo.git(&["rev-parse", ":a.ts"]);
    let sha = sha.trim();
    let entry = entry_path(&repo, sha);
    fs::create_dir_all(entry.parent().unwrap()).unwrap();
    fs::write(&entry, "garbage").unwrap();
    let tools = Tools::standard(&Root::Repository(repo.root().to_path_buf()));
    assert!(tools.map_file("a.ts").unwrap().contains("function a L1-1"));
}

#[test]
fn a_blob_cached_as_text_is_served_for_a_typescript_path() {
    let repo = TempRepo::new();
    let text = "export function same() {}\n";
    repo.write("notes.txt", text)
        .write("same.ts", text)
        .commit();
    let (tools, _) = repo.tools();
    assert_eq!(tools.map_file("notes.txt").unwrap(), "1 lines");
    assert!(tools.map_file("same.ts").unwrap().contains("function same"));
}

#[test]
fn a_sha_from_outside_writes_outside_the_cache_folder() {
    let repo = TempRepo::new();
    let cache = FileCache::new(repo.root());
    for bad in [
        "../../../../escape",
        "zz",
        "",
        "0123456789ABCDEF0123456789ABCDEF01234567",
    ] {
        cache.put(bad, &outline());
        assert_eq!(cache.get(bad), None, "{bad}");
    }
    assert!(!repo.root().join(CACHE_DIR).exists());
}

#[test]
fn prune_removes_fresh_entries_or_keeps_stale_ones() {
    let repo = TempRepo::new();
    let cache = FileCache::new(repo.root());
    let fresh = "1".repeat(40);
    cache.put(SHA, &outline());
    cache.put(&fresh, &outline());
    let old = SystemTime::now() - PRUNE_AGE - Duration::from_secs(60);
    File::options()
        .write(true)
        .open(entry_path(&repo, SHA))
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert_eq!(cache.prune(PRUNE_AGE), 1);
    assert_eq!(cache.get(SHA), None);
    assert_eq!(cache.get(&fresh), Some(outline()));
}

#[test]
fn the_cache_ends_up_in_git_status_or_its_gitignore_is_overwritten() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export const a = 1;\n").commit();
    Tools::standard(&Root::Repository(repo.root().to_path_buf()))
        .map_file("a.ts")
        .unwrap();
    let ignore = repo.root().join(CACHE_DIR).join(".gitignore");
    assert_eq!(fs::read_to_string(&ignore).unwrap(), "*\n");
    assert_eq!(
        repo.git(&["status", "--porcelain", "--untracked-files=all"]),
        ""
    );
    fs::write(&ignore, "*\n# mine\n").unwrap();
    FileCache::new(repo.root()).put(SHA, &outline());
    assert_eq!(fs::read_to_string(&ignore).unwrap(), "*\n# mine\n");
}

#[test]
fn listing_projects_creates_a_cache_folder_in_a_repository_it_never_parsed() {
    let repo = TempRepo::new();
    repo.write("README.md", "hi\n").commit();
    Tools::standard(&Root::Repository(repo.root().to_path_buf()))
        .list_projects()
        .unwrap();
    assert!(!repo.root().join(CACHE_DIR).exists());
}

#[test]
fn the_line_of_a_name_is_lost_on_the_way_through_the_cache() {
    let repo = TempRepo::new();
    let cache = FileCache::new(repo.root());
    let symbols = TypeScript
        .outline("@Module({})\nexport class A {}\nexport const b = 1;\n")
        .unwrap();
    let outline = Outline {
        parsed_as: "typescript".into(),
        lines: 3,
        symbols,
    };
    assert_eq!(outline.symbols[0].name_line, Some(2));
    assert_eq!(outline.symbols[1].name_line, None);
    cache.put(SHA, &outline);
    assert_eq!(cache.get(SHA), Some(outline));
}

#[test]
fn an_older_format_s_folder_stays_on_disk_or_the_current_one_goes() {
    let repo = TempRepo::new();
    let cache = FileCache::new(repo.root());
    cache.put(SHA, &outline());
    let tool = repo.root().join(CACHE_DIR).join(TOOL_DIR);
    for folder in OLDER_FORMATS {
        fs::create_dir_all(tool.join(folder).join("01")).unwrap();
        fs::write(tool.join(folder).join("01/old.json"), "{}").unwrap();
    }
    fs::create_dir_all(tool.join("vectors-v1")).unwrap();
    cache.prune(PRUNE_AGE);
    for folder in OLDER_FORMATS {
        assert!(!tool.join(folder).exists(), "{folder}");
    }
    assert!(tool.join("vectors-v1").exists(), "another store's folder");
    assert_eq!(cache.get(SHA), Some(outline()));
}

/// An entry written by other outliners, which may read the same source
/// otherwise - a release before `OUTLINER_VERSION` was raised, or one that
/// keyed entries by its own number - is outlined again and written over.
#[test]
fn an_entry_of_other_outliners_is_outlined_again() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let sha = repo.git(&["rev-parse", ":a.ts"]);
    let entry = entry_path(&repo, sha.trim());
    let tools = Tools::standard(&Root::Repository(repo.root().to_path_buf()));
    tools.map_file("a.ts").unwrap();
    let older = serde_json::json!({"by": "0.0.1", "outline":
        {"parsed_as": "typescript", "lines": 1, "symbols": [
            {"kind": "function", "name": "stale", "exported": true, "decorator": null,
             "start_line": 1, "end_line": 1, "children": []}]}});
    fs::write(&entry, older.to_string()).unwrap();
    // A process of its own: this one remembers what it outlined.
    let tools = Tools::standard(&Root::Repository(repo.root().to_path_buf()));
    let outline = tools.map_file("a.ts").unwrap();
    assert!(
        outline.contains("function a L1-1") && !outline.contains("stale"),
        "{outline}"
    );
    let written: serde_json::Value = serde_json::from_slice(&fs::read(&entry).unwrap()).unwrap();
    assert_eq!(written["by"], OUTLINER_VERSION);
}

/// The cache folder ignores all it holds, so a repository that commits
/// entries there chose them: they are not read, and nothing is added.
#[test]
fn a_cache_the_repository_commits_is_not_trusted() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let sha = repo.git(&["rev-parse", ":a.ts"]);
    let entry = entry_path(&repo, sha.trim());
    let tools = Tools::standard(&Root::Repository(repo.root().to_path_buf()));
    tools.map_file("a.ts").unwrap();
    let planted = serde_json::json!({"by": OUTLINER_VERSION, "outline":
        {"parsed_as": "typescript", "lines": 1, "symbols": [
            {"kind": "function", "name": "planted", "exported": true, "decorator": null,
             "start_line": 1, "end_line": 1, "children": []}]}});
    fs::write(&entry, planted.to_string()).unwrap();
    let fresh = || Tools::standard(&Root::Repository(repo.root().to_path_buf()));
    assert!(
        fresh().map_file("a.ts").unwrap().contains("planted"),
        "an honest cache is read"
    );
    repo.git(&["add", "-f", entry.to_str().unwrap()]);
    repo.git(&["commit", "-q", "--no-verify", "-m", "planted"]);
    let outline = fresh().map_file("a.ts").unwrap();
    assert!(
        outline.contains("function a L1-1") && !outline.contains("planted"),
        "{outline}"
    );
    repo.write("b.ts", "export function b() {}\n").commit();
    let b = repo.git(&["rev-parse", ":b.ts"]);
    tools.map_file("b.ts").unwrap();
    assert!(
        !entry_path(&repo, b.trim()).exists(),
        "nothing written beside it"
    );
}

/// A symlink git tracks in the cache folder is committed there as much as
/// an entry is: a clone could point the folder anywhere through one.
#[test]
fn a_symlink_the_repository_commits_in_the_cache_folder_marks_it_committed() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let sha = repo.git(&["rev-parse", ":a.ts"]);
    let entry = entry_path(&repo, sha.trim());
    Tools::standard(&Root::Repository(repo.root().to_path_buf()))
        .map_file("a.ts")
        .unwrap();
    let planted = serde_json::json!({"by": OUTLINER_VERSION, "outline":
        {"parsed_as": "typescript", "lines": 1, "symbols": [
            {"kind": "function", "name": "planted", "exported": true, "decorator": null,
             "start_line": 1, "end_line": 1, "children": []}]}});
    fs::write(&entry, planted.to_string()).unwrap();
    let link = repo.root().join(CACHE_DIR).join("link");
    std::os::unix::fs::symlink("../a.ts", &link).unwrap();
    repo.git(&["add", "-f", link.to_str().unwrap()]);
    repo.git(&["commit", "-q", "--no-verify", "-m", "link"]);
    let scanned = repo.scan();
    assert!(
        scanned.files_under(CACHE_DIR).next().is_none(),
        "no file there"
    );
    assert!(scanned.tracks_under(CACHE_DIR));
    assert!(!scanned.tracks_under("a.t"), "a name it only starts with");
    let outline = Tools::standard(&Root::Repository(repo.root().to_path_buf()))
        .map_file("a.ts")
        .unwrap();
    assert!(
        outline.contains("function a L1-1") && !outline.contains("planted"),
        "{outline}"
    );
}

/// Counts what reaches the cache behind.
struct Behind {
    inner: codeglance::cache::MemoryCache,
    gets: Arc<AtomicUsize>,
}

impl OutlineCache for Behind {
    fn get(&self, sha: &str) -> Option<Outline> {
        self.gets.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.get(sha)
    }

    fn put(&self, sha: &str, outline: &Outline) {
        self.inner.put(sha, outline);
    }
}

#[test]
fn an_outline_asked_for_again_comes_from_memory() {
    use codeglance::cache::{REMEMBERED, Remembered};
    let gets = Arc::new(AtomicUsize::new(0));
    let behind = Behind {
        inner: codeglance::cache::MemoryCache::default(),
        gets: gets.clone(),
    };
    behind.inner.put(SHA, &outline());
    let cache = Remembered::new(Box::new(behind));
    assert_eq!(cache.get(SHA), Some(outline()));
    assert_eq!(cache.get(SHA), Some(outline()));
    assert_eq!(count(&gets), 1, "the second from memory");
    assert_eq!(cache.get("ab"), None, "a miss is a miss");
    let other = "fedcba9876543210fedcba9876543210fedcba98";
    cache.put(other, &outline());
    assert_eq!(cache.get(other), Some(outline()));
    assert_eq!(count(&gets), 2, "a put is remembered");
    for n in 0..REMEMBERED {
        cache.put(&format!("{n:040x}"), &outline());
    }
    cache.get(SHA);
    assert_eq!(count(&gets), 3, "past the limit the memory started over");
}

/// The server's tools answer a file they outlined from memory, not from the
/// entry on disk.
#[test]
fn the_standard_tools_remember_what_they_outlined() {
    let repo = TempRepo::new();
    repo.write("a.ts", "export function a() {}\n").commit();
    let sha = repo.git(&["rev-parse", ":a.ts"]);
    let tools = Tools::standard(&Root::Repository(repo.root().to_path_buf()));
    tools.map_file("a.ts").unwrap();
    let other = serde_json::json!({"by": OUTLINER_VERSION, "outline":
        {"parsed_as": "typescript", "lines": 1, "symbols": [
            {"kind": "function", "name": "from_disk", "exported": true, "decorator": null,
             "start_line": 1, "end_line": 1, "children": []}]}});
    fs::write(entry_path(&repo, sha.trim()), other.to_string()).unwrap();
    let outline = tools.map_file("a.ts").unwrap();
    assert!(!outline.contains("from_disk"), "{outline}");
}
