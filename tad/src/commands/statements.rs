//! `tad statements [queries|records]`: the named statements this place keeps.
use crate::reply::Reply;
use anyhow::Result;
use std::path::Path;
use tad::statements::{self, Kind};

pub fn run(tables: &Path, kind: Option<Kind>) -> Result<Reply> {
    let root = statements::root_of(tables);
    let mut text = String::new();
    match kind {
        Some(kind) => {
            for n in statements::names(&root, kind) {
                text.push_str(&format!("{n}\n"));
            }
        }
        None => {
            for kind in Kind::ALL {
                let names = statements::names(&root, kind);
                if names.is_empty() {
                    continue;
                }
                text.push_str(&format!("{}/\n", kind.folder()));
                for n in names {
                    match statements::load(&root, kind, &n) {
                        Ok(s) => text.push_str(&format!("  {}\n", s.usage())),
                        Err(e) => text.push_str(&format!("  {n}  - does not read: {e:#}\n")),
                    }
                }
            }
        }
    }
    Ok(Reply::default().stdout(text))
}
