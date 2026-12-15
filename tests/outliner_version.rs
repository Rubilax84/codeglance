//! Outlines are cached by `OUTLINER_VERSION`, not by the release, so a
//! release keeps them all. That holds only while the version is raised
//! whenever the same bytes are outlined differently: this test outlines
//! samples of every language and compares them with what they were at the
//! version recorded beside it.
//!
//! When it fails because the outlines changed, raise `OUTLINER_VERSION` in
//! src/cache.rs and run `UPDATE_OUTLINES=1 cargo test --test outliner_version`.

use codeglance::cache::{MemoryCache, OUTLINER_VERSION};
use codeglance::outline::{Outline, Outliners};
use codeglance::outlines::{MAX_PARSE_BYTES, Outlines};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

const RECORDED: &str = "tests/outliner_version.json";

const TYPESCRIPT: &str = r#"import { Base } from './base';
export interface Cart { total(): number; readonly id: string }
export type Id = string | number;
export enum Color { Red, Green }
export const LIMIT = 10;
export function sum(a: number, b: number): number { return a + b; }
@Injectable({ providedIn: 'root' })
export abstract class Shop<T> extends Base implements Cart {
  static create(): Shop<string> { return null!; }
  private readonly items: T[] = [];
  readonly id = 'shop';
  constructor(private name: string) { super(); }
  get size(): number { return this.items.length; }
  set size(value: number) {}
  total(): number { return 0; }
  async load(): Promise<void> {}
}
export default function () {}
const twice = (n: number) => n * 2;
export let count = 0, step = 1;
var legacy = 2;
export const { useCart, cart: shopCart, ...restCart } = api, [first] = list;
declare module 'm' { export function f(): void; }
namespace Space { export const a = 1; }
"#;

const TSX: &str = r#"export function Button({ label }: { label: string }) {
  return <button>{label}</button>;
}
export const Card = () => <div />;
export class Page extends Component {
  render() { return <Card />; }
}
"#;

const JAVASCRIPT: &str = r#"export class Store {
  constructor() {}
  get all() { return []; }
  add(item) {}
  static of() {}
}
export function load() {}
export const save = async () => {};
function* numbers() {}
module.exports = { load };
"#;

const RUST: &str = r#"pub mod net {
    pub fn ping() {}
}
pub struct Cart { items: Vec<u32> }
pub enum Color { Red }
pub trait Total { fn total(&self) -> u32; }
impl Total for Cart { fn total(&self) -> u32 { 0 } }
impl Cart {
    pub fn new() -> Self { Cart { items: vec![] } }
    const MAX: usize = 3;
}
pub type Id = u64;
pub const LIMIT: usize = 10;
static NAME: &str = "x";
macro_rules! twice { ($e:expr) => { $e; $e }; }
#[cfg(test)]
mod tests {
    #[test]
    fn works() {}
}
// SAFETY: a note is part of what a sample outlines as
"#;

const PYTHON: &str = r#"LIMIT = 10
_SECRET = "x"
plain = 1

@dataclass
class Cart:
    def __init__(self):
        pass

    @property
    def total(self):
        return 0

def load():
    def inner():
        pass
    return inner

async def _fetch():
    pass
# WHY: a note is part of what a sample outlines as
"#;

const GO: &str = r#"package shop

type Cart struct {
	items []int
}

type Priced interface {
	Price() int
}

type Id string

const Limit = 10

var count = 0

func NewCart() *Cart { return &Cart{} }

func (c *Cart) Total() int {
	return len(c.items)
}

func (c Cart) reset() {}
"#;

const JAVA: &str = r#"package shop;

@Entity
public class Cart<T> {
    public static final int LIMIT = 10;
    private int count;
    public Cart(Repo repo) {}
    @Override
    public int total() { return 0; }
    enum Color { RED }
    record Point(int x) {}
}
interface Priced { int price(); }
"#;

const VUE: &str = "<template><p /></template>\n<script setup lang=\"ts\">\nexport function total(a: number) { return a; }\n</script>\n";

const ASTRO: &str = "---\ninterface Props { title: string }\n---\n<h1 />\n<script>\nfunction track() {}\n</script>\n";

/// A syntax error halfway: the outline stops there, and says so.
const BROKEN: &str =
    "export function ok1() {}\nexport function broken( {\nexport function ok2() {}\n";

const MARKDOWN: &str = "# Title\n\nIntro.\n\n## Steps\n\n1. First step\n   goes on here.\n2. Second\n\n### Deep\n\nText.\n";

fn samples() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("sample.ts", TYPESCRIPT.into()),
        ("sample.tsx", TSX.into()),
        ("sample.js", JAVASCRIPT.into()),
        ("sample.rs", RUST.into()),
        ("sample.py", PYTHON.into()),
        ("sample.go", GO.into()),
        ("Sample.java", JAVA.into()),
        ("sample.vue", VUE.into()),
        ("sample.svelte", VUE.into()),
        ("sample.astro", ASTRO.into()),
        ("sample.md", MARKDOWN.into()),
        ("broken.ts", BROKEN.into()),
        ("notes.txt", b"one\ntwo\nthree".to_vec()),
        ("image.ts", b"\x89PNG\x00\x01".to_vec()),
        (
            "bundle.ts",
            "export const a = 1;\n"
                .repeat(MAX_PARSE_BYTES / 19 + 1)
                .into_bytes(),
        ),
    ]
}

#[derive(Serialize, Deserialize, PartialEq)]
struct Recorded {
    version: String,
    outlines: BTreeMap<String, Outline>,
}

#[test]
fn the_outliner_version_is_raised_whenever_the_outlines_change() {
    let outlines = Outlines::new(Box::new(MemoryCache::default()), Outliners::standard());
    let now: BTreeMap<String, Outline> = samples()
        .into_iter()
        .map(|(path, bytes)| (path.to_owned(), outlines.parse(path, &bytes)))
        .collect();
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(RECORDED);
    let recorded: Recorded = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    if now == recorded.outlines {
        assert_eq!(
            OUTLINER_VERSION, recorded.version,
            "OUTLINER_VERSION was raised, yet the samples outline as before: \
             add a sample that shows what changed, or put the version back"
        );
        return;
    }
    let raised = OUTLINER_VERSION != recorded.version;
    if raised && std::env::var_os("UPDATE_OUTLINES").is_some() {
        let update = Recorded {
            version: OUTLINER_VERSION.to_owned(),
            outlines: now,
        };
        std::fs::write(&file, serde_json::to_string_pretty(&update).unwrap() + "\n").unwrap();
        return;
    }
    panic!(
        "the samples outline differently than at {}: {}",
        recorded.version,
        match raised {
            false =>
                "raise OUTLINER_VERSION in src/cache.rs, then run \
                      UPDATE_OUTLINES=1 cargo test --test outliner_version",
            true => "run UPDATE_OUTLINES=1 cargo test --test outliner_version",
        }
    );
}
