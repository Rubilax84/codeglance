//! Refine an already import-checked edge with syntax from the declaring
//! file. Header references belong to the class even on a one-line body.
use super::Place;
use crate::find::Definition;
use crate::outline::{Outline, Outliners, SymbolKind};
use crate::repo::Repo;
use std::collections::HashMap;
use tree_sitter::{Node, Parser};

#[derive(Default)]
pub(super) struct Heritage {
    files: HashMap<String, Vec<Edge>>,
}

struct Edge {
    base: String,
    line: usize,
    owner: usize,
    implementing_type: Option<String>,
    relation: &'static str,
}

impl Heritage {
    fn edge(&mut self, repo: &Repo, d: &Definition, p: &Place) -> Option<&Edge> {
        if !matches!(
            d.kind,
            SymbolKind::Class | SymbolKind::Interface | SymbolKind::Trait | SymbolKind::Type
        ) {
            return None;
        }
        self.files
            .entry(p.path.clone())
            .or_insert_with(|| parse(repo, &p.path).unwrap_or_default())
            .iter()
            .find(|e| e.line == p.line && e.base == d.name)
    }

    pub(super) fn relation(
        &mut self,
        repo: &Repo,
        d: &Definition,
        p: &Place,
    ) -> Option<&'static str> {
        Some(self.edge(repo, d, p)?.relation)
    }

    pub(super) fn owner(
        &mut self,
        repo: &Repo,
        d: &Definition,
        p: &Place,
        outline: &Outline,
    ) -> Option<Definition> {
        let edge = self.edge(repo, d, p)?;
        let mut symbols = outline
            .symbols
            .iter()
            .filter(|s| match &edge.implementing_type {
                Some(name) => {
                    s.name == *name && matches!(s.kind, SymbolKind::Struct | SymbolKind::Enum)
                }
                None => {
                    s.name_line.unwrap_or(s.start_line) == edge.owner
                        && matches!(s.kind, SymbolKind::Class | SymbolKind::Interface)
                }
            });
        let symbol = symbols.next()?;
        symbols
            .next()
            .is_none()
            .then(|| Definition::of(&p.path, symbol, None))
    }
}

fn parse(repo: &Repo, path: &str) -> Option<Vec<Edge>> {
    let bytes = repo.read(path).ok()?;
    let mut parser = Parser::new();
    parser
        .set_language(&Outliners::code().grammar(path)?)
        .ok()?;
    let tree = parser.parse(&bytes, None)?;
    let mut edges = Vec::new();
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        if matches!(node.kind(), "type_identifier" | "identifier")
            && let Some(edge) = edge(node, &bytes)
        {
            edges.push(edge);
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return Some(edges);
            }
        }
    }
}

fn edge(node: Node<'_>, source: &[u8]) -> Option<Edge> {
    let mut clause = node.parent()?;
    if matches!(clause.kind(), "generic_type" | "type_list") {
        if clause.kind() == "generic_type" && clause.named_child(0)? != node {
            return None;
        }
        clause = clause.parent()?;
    }
    let relation = match clause.kind() {
        "implements_clause" | "super_interfaces" => "Implemented by",
        "extends_clause"
        | "extends_type_clause"
        | "superclass"
        | "extends_interfaces"
        | "class_heritage" => "Extended by",
        "argument_list" if clause.parent()?.kind() == "class_definition" => "Extended by",
        "impl_item" if clause.child_by_field_name("trait")? == node => "Implemented by",
        _ => return None,
    };
    let mut owner = clause.parent()?;
    if owner.kind() == "class_heritage" {
        owner = owner.parent()?;
    }
    let declaration = if clause.kind() == "impl_item" {
        clause
    } else {
        owner.child_by_field_name("name")?
    };
    Some(Edge {
        implementing_type: if clause.kind() == "impl_item" {
            let ty = clause.child_by_field_name("type")?;
            Some(ty.utf8_text(source).ok()?.to_owned())
        } else {
            None
        },
        base: node.utf8_text(source).ok()?.to_owned(),
        line: node.start_position().row + 1,
        owner: declaration.start_position().row + 1,
        relation,
    })
}
