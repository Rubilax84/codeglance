mod support;

use codeglance::jsonc;
use codeglance::nx::{Project, discover};
use support::TempRepo;

const TSCONFIG: &str = r#"// workspace paths
{
  "compilerOptions": {
    /* aliases, "quoted" */
    "baseUrl": ".",
    "paths": {
      "@acme/orders": ["libs/orders/src/index.ts"],
      "@acme/orders/*": ["libs/orders/src/*"],
      "@acme/orders-ui": ["./libs/orders/ui/src/index.ts",],
      "@acme/url": ["libs/url//src/index.ts"],
    },
  },
}
"#;

fn monorepo() -> TempRepo {
    let repo = TempRepo::new();
    repo.write("tsconfig.base.json", TSCONFIG)
        .write(
            "libs/orders/project.json",
            r#"{ "name": "orders", "sourceRoot": "libs/orders/src", "tags": ["scope:orders", "type:data"], }"#,
        )
        .write("libs/orders/src/index.ts", "export * from './lib/orders';\n")
        .write(
            "libs/orders/ui/project.json",
            "// nested\n{ \"name\": \"orders-ui\" }",
        )
        .write("apps/shop/project.json", r#"{ "tags": [] }"#)
        .write("apps/broken/project.json", "{ not json")
        .commit();
    repo
}

#[test]
fn projects_lose_their_tags_alias_or_a_nested_project_takes_the_parent_alias() {
    let projects = discover(&monorepo().scan());
    assert_eq!(
        projects,
        [
            Project {
                name: "orders".into(),
                root: "libs/orders".into(),
                tags: vec!["scope:orders".into(), "type:data".into()],
                source_root: Some("libs/orders/src".into()),
                alias: Some("@acme/orders".into()),
            },
            Project {
                name: "orders-ui".into(),
                root: "libs/orders/ui".into(),
                tags: vec![],
                source_root: None,
                alias: Some("@acme/orders-ui".into()),
            },
            Project {
                name: "shop".into(),
                root: "apps/shop".into(),
                tags: vec![],
                source_root: None,
                alias: None,
            },
        ],
        "a project.json without a name is named after its folder; a broken one is left out"
    );
}

#[test]
fn a_repository_without_project_json_has_no_answer_for_a_directory() {
    let repo = TempRepo::new();
    repo.write("src/lib.ts", "export const a = 1;\n").commit();
    assert!(discover(&repo.scan()).is_empty());
    let (tools, _) = repo.tools();
    assert!(
        tools
            .list_projects()
            .unwrap()
            .starts_with("no project.json")
    );
    assert!(
        tools
            .map_project("src", None)
            .unwrap()
            .starts_with("dir src  1 files")
    );
}

#[test]
fn a_comment_marker_inside_a_string_is_stripped_with_the_comment() {
    let json =
        jsonc::to_json(r#"{ "url": "https://x//y", "glob": "a/*b*/c", "q": "say \"hi\" // no", }"#);
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(value["url"], "https://x//y");
    assert_eq!(value["glob"], "a/*b*/c");
    assert_eq!(value["q"], "say \"hi\" // no");
    let arrays = jsonc::to_json("[1, 2, /* c */ ]");
    assert_eq!(serde_json::from_str::<Vec<u8>>(&arrays).unwrap(), [1, 2]);
}

#[test]
fn a_project_is_not_found_by_its_name_or_alias() {
    let repo = monorepo();
    let (tools, _) = repo.tools();
    let by_name = tools.map_project("orders", None).unwrap();
    assert!(
        by_name.starts_with("project orders  libs/orders  "),
        "{by_name}"
    );
    assert_eq!(tools.map_project("@acme/orders", None).unwrap(), by_name);
    assert!(
        tools
            .map_project("libs/orders", None)
            .unwrap()
            .starts_with("dir libs/orders")
    );
    let listed = tools.list_projects().unwrap();
    assert_eq!(
        listed.lines().next().unwrap(),
        "orders  libs/orders  [scope:orders, type:data]  @acme/orders"
    );
}
