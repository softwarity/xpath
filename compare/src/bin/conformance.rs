//! Evaluates the hand-written corpus of the differential tests
//! (tests/corpus) with every crate, and counts the cases where each one
//! gives the same result as xpath, whose results the differential tests
//! check against libxml2 and the specification.
//!
//! `cargo run --release -p xpath-compare --bin conformance [dump-dir]`
//!
//! With a directory, writes there each crate's differences, one file per
//! crate, to classify them.

use std::fmt::Write as _;
use std::path::Path;

use xpath_compare::{Engine, Outcome};

fn main() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/corpus");
    let text = std::fs::read_to_string(corpus.join("expressions.txt")).unwrap();
    let exprs: Vec<&str> = text
        .lines()
        .map(|l| l.split("  #!").next().unwrap().trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let mut docs: Vec<_> = std::fs::read_dir(&corpus)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "xml"))
        .collect();
    docs.sort();
    let dump = std::env::args().nth(1);
    let mut reference = Vec::new();
    for doc in &docs {
        let xml = std::fs::read_to_string(doc).unwrap();
        reference.push(Engine::Xpath.outcomes(&xml, &exprs).unwrap());
    }
    println!(
        "{} documents x {} expressions = {} cases",
        docs.len(),
        exprs.len(),
        docs.len() * exprs.len()
    );
    for engine in Engine::ALL {
        let (mut same, mut refused, mut differ) = (0, 0, 0);
        let mut report = String::new();
        for (doc, expected) in docs.iter().zip(&reference) {
            let name = doc.file_name().unwrap().to_string_lossy();
            let xml = std::fs::read_to_string(doc).unwrap();
            let got = match engine.outcomes(&xml, &exprs) {
                Ok(got) => got,
                Err(e) => {
                    writeln!(report, "{name}: document refused: {e}").unwrap();
                    refused += exprs.len();
                    continue;
                }
            };
            for ((e, x), g) in exprs.iter().zip(expected).zip(&got) {
                if x == g {
                    same += 1;
                } else {
                    if matches!(g, Outcome::Error(_)) {
                        refused += 1;
                    } else {
                        differ += 1;
                    }
                    writeln!(
                        report,
                        "{name}\t{e}\n    xpath: {x:?}\n    {}: {g:?}",
                        engine.name()
                    )
                    .unwrap();
                }
            }
        }
        println!(
            "  {:<10} same {same:>5}   refused {refused:>5}   different {differ:>5}",
            engine.name()
        );
        if let Some(dir) = &dump {
            std::fs::write(
                Path::new(dir).join(format!("{}.txt", engine.name())),
                report,
            )
            .unwrap();
        }
    }
}
