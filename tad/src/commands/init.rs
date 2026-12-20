//! `tad init DIR`: a bare database.
use crate::reply::Reply;
use anyhow::Result;
use std::path::Path;
use tad::base::TABLES_FILE;

pub fn run(dir: &Path) -> Result<Reply> {
    let written = tad::init::init(dir, env!("CARGO_PKG_VERSION"))?;
    let said = Reply::default().stdout(format!(
        "a bare database in {}: {}\n",
        dir.display(),
        written.join(", ")
    ));
    // what was written stays said, though the line about tad.toml could not be
    let said = match tad::base::declare_for_init(dir) {
        Ok(Some(line)) => said.stdout(format!("{line}\n")),
        Ok(None) => said,
        Err(e) => return Ok(said.failed(&e)),
    };
    Ok(said.stdout(format!(
        "next: declare its tables in {TABLES_FILE}; after each change tad canon; commit it all\n"
    )))
}
