mod support;

use codeglance::repo::Root;
use codeglance::tools::Tools;
use support::TempRepo;

fn tools(repo: &TempRepo) -> Tools {
    Tools::standard(&Root::find(repo.root()).unwrap())
}

#[test]
fn map_file_outlines_a_document_by_its_headings_and_steps() {
    let repo = TempRepo::new();
    repo.write(
        "docs/runbook.md",
        "# Runbook\n\n## Before the release\n\n1. **Freeze** first:\n   then tag.\n2. One line.\n\n## Checks\n\nRun them.\n",
    )
    .commit();
    let tools = tools(&repo);
    assert_eq!(
        tools.map_file("docs/runbook.md").unwrap(),
        "section Runbook L1-11\n  \
           section Before the release L3-7\n    \
             item 1. Freeze L5-6\n  \
           section Checks L9-11\n\
         11 lines"
    );
    assert_eq!(
        tools.map_project("docs", None).unwrap(),
        "dir docs  1 files\nrunbook.md  11",
        "a document exports nothing"
    );
}

#[test]
fn a_heading_is_no_definition_for_find_or_read() {
    let repo = TempRepo::new();
    repo.write("README.md", "# Cart\n\n## Cart totals\ntext\n")
        .write("src/cart.ts", "export class Cart {}\n")
        .commit();
    let tools = tools(&repo);
    assert_eq!(
        tools.find_symbol("Cart", None).unwrap(),
        "src/cart.ts:1  class  Cart"
    );
    assert_eq!(
        tools.read_symbol("Cart", None).unwrap(),
        "src/cart.ts:1-1  class  Cart\n1\texport class Cart {}"
    );
    assert_eq!(
        tools.find_symbol("Cart totals", None).unwrap(),
        "no definition of `Cart totals`"
    );
}
