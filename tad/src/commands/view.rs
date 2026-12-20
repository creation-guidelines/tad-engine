//! `tad view build DIR` and `tad view serve [DIR]`: the base on the web.
use super::{declaration, Finished};
use crate::invocation::{Places, View};
use crate::reply::Reply;
use anyhow::Result;
use std::path::Path;
use tad::view::serve::{Server, DEFAULT_LISTEN};
use tad::view::EngineChoice;

pub fn run(view: View) -> Result<Finished> {
    match view {
        View::Build {
            places,
            tad_home,
            engine,
            out,
        } => {
            let built = build(&places, tad_home.as_deref(), engine, &out)?;
            Ok(Finished::Said(
                Reply::default().stdout(format!("{built}\n")),
            ))
        }
        View::Serve {
            places,
            tad_home,
            engine,
            folder,
            listen,
        } => serve(
            &places,
            tad_home.as_deref(),
            engine,
            folder,
            listen.as_deref(),
        ),
    }
}

/// Shows a folder: the one given as it is, else the base built into a scratch folder first (what the build
/// says is for the person, on stderr: stdout is the address alone). The address is said, then the server runs.
fn serve(
    places: &Places,
    tad_home: Option<&Path>,
    engine: EngineChoice,
    folder: Option<std::path::PathBuf>,
    listen: Option<&str>,
) -> Result<Finished> {
    let mut said = Reply::default();
    let shown = match folder {
        Some(dir) => dir,
        None => {
            let scratch = tad::view::scratch_folder(&places.tables, tad_home)?;
            said = said.stderr(format!("{}\n", build(places, tad_home, engine, &scratch)?));
            scratch
        }
    };
    // what was said of the build stays said, though the server could not start
    let server = match Server::bind(&shown, listen.unwrap_or(DEFAULT_LISTEN)) {
        Ok(server) => server,
        Err(e) => return Ok(Finished::Said(said.failed(&e))),
    };
    let url = match server.url() {
        Ok(url) => url,
        Err(e) => return Ok(Finished::Said(said.failed(&e))),
    };
    said = said.stdout(format!("{url}\n"));
    if !server.is_loopback() {
        said = said.stderr(format!(
            "warning: {url} is not this machine's own address: whoever can reach it can read {}\n",
            shown.display()
        ));
    }
    said = said.stderr(format!("serving {} (Ctrl+C stops)\n", shown.display()));
    Ok(Finished::Serving(said, server))
}

/// Builds the viewer in `out`; what it says of it.
fn build(
    places: &Places,
    tad_home: Option<&Path>,
    engine: EngineChoice,
    out: &Path,
) -> Result<String> {
    let built = tad::view::build(
        &places.tables,
        &places.data,
        &declaration(&places.tables)?,
        out,
        env!("CARGO_PKG_VERSION"),
        &engine.source(tad_home)?,
    )?;
    Ok(built.said(out))
}
