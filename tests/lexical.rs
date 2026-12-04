mod support;

use codeglance::cache::{CACHE_DIR, MemoryCache, TOOL_DIR};
use codeglance::chunk::{Chunk, Span};
use codeglance::lexical::{
    Bag, DiskTerms, FileTerms, Lexicon, MemoTerms, MemoryTerms, Merged, TERMS_FOLDER, TermCache,
    query_terms, scores, term, words,
};
use codeglance::outline::Outliners;
use codeglance::outlines::Outlines;
use std::fs;
use std::sync::Arc;
use support::TempRepo;

#[test]
fn identifiers_split_at_case_underscores_dashes_and_digits() {
    assert_eq!(words("parseHTTPRequest"), ["parse", "http", "request"]);
    assert_eq!(words("max_failed_logins"), ["max", "failed", "login"]);
    assert_eq!(words("login-lockout.ts"), ["login", "lockout", "ts"]);
    assert_eq!(
        words("base64url utf8 v2 404"),
        ["base", "64", "url", "utf", "404"]
    );
    assert_eq!(words("XMLHttp"), ["xml", "http"]);
    assert_eq!(words("ÜberСпосіб"), ["über", "спосі"]);
}

#[test]
fn common_words_and_single_letters_are_dropped() {
    assert_eq!(
        words("where is the order that we saved, x?"),
        ["order", "saved"]
    );
    assert!(words("what is it for").is_empty());
}

#[test]
fn plurals_fold_to_one_word() {
    assert_eq!(
        words("entries caches orders"),
        ["entry", "cache", "order"],
        "-ies to -y, -es to -e, -s dropped"
    );
    assert_eq!(
        words("status class"),
        ["status", "class"],
        "-us and -ss stay"
    );
    assert_eq!(words("series"), ["sery"], "Harman's rule, not a dictionary");
    assert_eq!(
        words("abeies"),
        ["abeie"],
        "-eies is not -ies: only the s goes"
    );
    assert_eq!(words("toes ideas"), ["toe", "idea"], "-es loses only its s");
    assert_eq!(
        words("gas"),
        ["ga"],
        "a three-letter word still loses its s"
    );
    assert_eq!(
        words("its ies es"),
        ["ie", "es"],
        "too short for -ies or -es"
    );
}

#[test]
fn a_cyrillic_word_is_cut_to_its_start_so_its_forms_meet() {
    assert_eq!(
        words("хранение хранения хранением"),
        ["хране", "хране", "хране"]
    );
    assert_eq!(
        words("Збереження"),
        ["збере"],
        "Ukrainian too, lowercased first"
    );
    assert_eq!(
        words("лимит дни"),
        ["лимит", "дни"],
        "a short word stays whole"
    );
    assert_eq!(
        words("кэшs"),
        ["кэшs"],
        "a word with a Cyrillic letter is not an English plural"
    );
    assert_eq!(
        words("caches"),
        ["cache"],
        "a Latin word keeps the English rule"
    );
}

fn bag(text: &str) -> Bag {
    let chunk = Chunk {
        span: Span {
            start_line: 1,
            end_line: 1,
            kind: "function".into(),
            name: String::new(),
        },
        text: text.into(),
    };
    Bag::of("", &chunk)
}

#[test]
fn a_bag_counts_its_body_its_name_and_its_file_name() {
    let chunk = Chunk {
        span: Span {
            start_line: 1,
            end_line: 3,
            kind: "method".into(),
            name: "Cart.addItem".into(),
        },
        text: "addItem(item) { this.items.push(item) }".into(),
    };
    let counted = Bag::of("libs/shop/cart-store.service.ts", &chunk);
    assert_eq!(counted.count(term("item")), 5);
    assert_eq!(counted.count(term("cart")), 2);
    assert_eq!(
        counted.count(term("service")),
        1,
        "the file name past its last dot"
    );
    assert_eq!(counted.count(term("ts")), 0);
    assert_eq!(
        counted.len(),
        12,
        "6 in the body, 3 in the name, 3 in the file name"
    );
    assert!(!counted.is_empty() && bag("the of").is_empty());
}

#[test]
fn bm25_prefers_rare_words_and_short_chunks() {
    let docs = [
        bag("order order total"),
        bag("order refund"),
        bag("order total total"),
        bag("order refund with a long list of other unrelated words in it"),
    ];
    let got = scores(&query_terms("refund order"), &docs);
    assert!(got[1] > got[3], "same words, shorter wins: {got:?}");
    assert!(
        got[1] > got[0],
        "the rare word beats a repeated common one: {got:?}"
    );
    assert!(got[0] > got[2], "more of a word scores more: {got:?}");
    assert!(got.iter().all(|&s| s > 0.0));
    let one_each = [bag("refund"), bag("order"), bag("order"), bag("order")];
    let got = scores(&query_terms("refund order"), &one_each);
    assert!(
        got[0] > got[1],
        "a word in one chunk of four beats one in three: {got:?}"
    );
}

#[test]
fn bm25_of_nothing_to_match_is_zero() {
    let docs = [bag("order total"), bag("refund")];
    assert_eq!(scores(&query_terms("what is the"), &docs), [0.0, 0.0]);
    assert_eq!(scores(&query_terms("telescope"), &docs), [0.0, 0.0]);
    assert_eq!(scores(&query_terms("refund"), &docs)[0], 0.0);
    assert!(scores::<Bag>(&query_terms("refund"), &[]).is_empty());
}

#[test]
fn a_file_scores_as_the_sum_of_its_chunks() {
    let first = [bag("refund"), bag("refund order")];
    let second = [bag("refund refund order")];
    let files = [Merged(&first), Merged(&second), Merged(&[])];
    let got = scores(&query_terms("refund order"), &files);
    assert_eq!(got[0], got[1], "the same words split over two chunks");
    assert_eq!(got[2], 0.0);
}

fn lexicon(cache: Arc<dyn TermCache>) -> Lexicon {
    Lexicon::new(
        Outlines::new(Box::new(MemoryCache::default()), Outliners::code()),
        cache,
    )
}

fn two_functions() -> (TempRepo, &'static str) {
    let repo = TempRepo::new();
    let path = "src/order.ts";
    repo.write(path, "function a() {}\n/** refunds */\nfunction b() {}\n")
        .commit();
    (repo, path)
}

#[test]
fn terms_are_counted_once_and_then_read_from_the_cache() {
    let (repo, path) = two_functions();
    let cache = Arc::new(MemoryTerms::default());
    let lexicon = lexicon(cache.clone());
    assert_eq!(lexicon.space(), "words2.chunks2");
    let counted = lexicon.terms(&repo.scan(), path, 2).unwrap();
    assert_eq!(counted.bags()[1].count(term("refund")), 1);
    let planted = FileTerms::of(path, &[chunk("planted"), chunk("planted")]);
    cache.put(lexicon.space(), &repo.blob_id(path), &planted);
    assert_eq!(
        lexicon.terms(&repo.scan(), path, 2).unwrap(),
        planted,
        "a hit"
    );
}

fn chunk(text: &str) -> Chunk {
    Chunk {
        span: Span {
            start_line: 1,
            end_line: 1,
            kind: "function".into(),
            name: String::new(),
        },
        text: text.into(),
    }
}

#[test]
fn another_space_or_another_length_is_a_miss() {
    let (repo, path) = two_functions();
    let cache = Arc::new(MemoryTerms::default());
    let lexicon = lexicon(cache.clone());
    let planted = FileTerms::of(path, &[chunk("planted"), chunk("planted")]);
    cache.put("words0.chunks2", &repo.blob_id(path), &planted);
    assert_ne!(lexicon.terms(&repo.scan(), path, 2).unwrap(), planted);
    let one = FileTerms::of(path, &[chunk("planted")]);
    cache.put(lexicon.space(), &repo.blob_id(path), &one);
    let got = lexicon.terms(&repo.scan(), path, 2).unwrap();
    assert_eq!(got.bags().len(), 2, "counted again for the two chunks");
    assert!(lexicon.terms(&repo.scan(), "../outside.ts", 0).is_err());
}

#[test]
fn terms_on_disk_round_trip_and_a_corrupt_entry_is_a_miss() {
    let (repo, path) = two_functions();
    let disk = DiskTerms::new(repo.root());
    let sha = repo.blob_id(path);
    let terms = FileTerms::of(path, &[chunk("refund order order"), chunk("")]);
    disk.put("s", &sha, &terms);
    assert_eq!(disk.get("s", &sha), Some(terms.clone()));
    assert_eq!(disk.get("other", &sha), None);
    let entry = repo
        .root()
        .join(CACHE_DIR)
        .join(TOOL_DIR)
        .join(TERMS_FOLDER)
        .join(&sha[..2])
        .join(format!("{sha}.s.terms"));
    let good = fs::read(&entry).unwrap();
    for bad in [
        b"nonsense".to_vec(),
        good[..good.len() - 1].to_vec(),
        [good.as_slice(), b"x"].concat(),
        unsorted(),
        [b"CGT1".as_slice(), &u32::MAX.to_le_bytes()].concat(),
    ] {
        fs::write(&entry, bad).unwrap();
        assert_eq!(disk.get("s", &sha), None);
    }
    let lexicon = lexicon(Arc::new(DiskTerms::new(repo.root())));
    fs::write(
        entry.with_file_name(format!("{sha}.{}.terms", lexicon.space())),
        b"junk",
    )
    .unwrap();
    let counted = lexicon.terms(&repo.scan(), path, 2).unwrap();
    assert_eq!(counted.bags()[1].count(term("refund")), 1, "counted again");
}

/// One bag whose two terms are out of order.
fn unsorted() -> Vec<u8> {
    let mut bytes = b"CGT1".to_vec();
    for value in [1u32, 2, 2] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for term in [9u32, 3] {
        bytes.extend_from_slice(&term.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
    }
    bytes
}

#[test]
fn memory_in_front_of_the_disk_answers_until_its_limit_empties_it() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = ("a".repeat(40), "b".repeat(40));
    let terms = FileTerms::of("a.ts", &[chunk("refund")]);
    let memo = MemoTerms::with_limit(DiskTerms::new(dir.path()), 1);
    memo.put("s", &first, &terms);
    assert_eq!(
        DiskTerms::new(dir.path()).get("s", &first),
        Some(terms.clone()),
        "written through"
    );
    let entry = dir
        .path()
        .join(CACHE_DIR)
        .join(TOOL_DIR)
        .join(TERMS_FOLDER)
        .join("aa")
        .join(format!("{first}.s.terms"));
    fs::write(&entry, b"junk").unwrap();
    assert_eq!(memo.get("s", &first), Some(terms.clone()), "from memory");
    assert_eq!(memo.get("s", &second), None);
    DiskTerms::new(dir.path()).put("s", &second, &terms);
    assert_eq!(
        memo.get("s", &second),
        Some(terms),
        "read from disk, remembered"
    );
    assert_eq!(memo.get("s", &first), None, "the limit emptied the memory");
}
