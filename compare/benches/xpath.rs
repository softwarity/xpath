//! Criterion benchmarks of xpath, sxd-xpath, libxml, uppsala and xee-xpath:
//! compile, evaluate a compiled expression, and parse then evaluate.
//!
//! `cargo bench -p xpath-compare` (libxml needs libxml2 and pkg-config).
//! Before measuring, checks that every crate gives the same result.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use xpath_compare::{Engine, LARGE, Light, MEDIUM, SMALL};

/// The same result, numbers compared as numbers (xee-xpath's count() is an
/// integer) and sums within rounding: XPath does not say in which order
/// sum() adds, and sxd-xpath does not add in document order.
fn same(a: &Light, b: &Light) -> bool {
    match (a, b) {
        (Light::Number(x), Light::Count(n)) | (Light::Count(n), Light::Number(x)) => {
            *x == *n as f64
        }
        (Light::Number(x), Light::Number(y)) => x == y || (x - y).abs() <= 1e-9 * x.abs(),
        _ => a == b,
    }
}

fn bench(c: &mut Criterion) {
    let filter = std::env::var("ENGINES").ok();
    let engines: Vec<Engine> = Engine::ALL
        .into_iter()
        .filter(|e| {
            filter
                .as_ref()
                .is_none_or(|f| f.split(',').any(|n| n == e.name()))
        })
        .collect();

    let mut group = c.benchmark_group("compile");
    for expr in SMALL.iter().chain(MEDIUM) {
        for &engine in &engines {
            if engine == Engine::Uppsala {
                continue; // no compiled form
            }
            group.bench_function(format!("{}/{expr}", engine.name()), |b| {
                b.iter(|| engine.compile(black_box(expr)).unwrap());
            });
        }
    }
    group.finish();

    for (label, text, exprs) in [
        ("small", xpath_compare::small_document(), SMALL),
        ("medium", xpath_compare::medium_document(), MEDIUM),
        ("large", xpath_compare::large_document(), LARGE),
    ] {
        let mut group = c.benchmark_group(format!("evaluate/{label}"));
        if label == "large" {
            group.sample_size(10);
        }
        for expr in exprs {
            // Quadratic in three crates (over 20 s an evaluation): measured
            // once each by the comparison program instead.
            if expr.contains("following-sibling") {
                continue;
            }
            let mut expected = None;
            for &engine in &engines {
                engine
                    .with_evaluation(&text, expr, &mut |run| {
                        let got = run();
                        let first = expected.get_or_insert_with(|| got.clone());
                        // A wrong result is measured all the same, marked.
                        let mark = if same(first, &got) {
                            ""
                        } else {
                            eprintln!("{}: {expr}: {got:?}, expected {first:?}", engine.name());
                            " (wrong)"
                        };
                        group.bench_function(format!("{}{mark}/{expr}", engine.name()), |b| {
                            b.iter(&mut *run);
                        });
                    })
                    .unwrap_or_else(|e| panic!("{}: {expr}: {e}", engine.name()));
            }
        }
        group.finish();

        let mut group = c.benchmark_group(format!("parse+evaluate/{label}"));
        if label != "small" {
            group.sample_size(10);
        }
        let expr = exprs[0];
        for &engine in &engines {
            engine
                .with_parse_and_evaluation(&text, expr, &mut |run| {
                    group.bench_function(format!("{}/{expr}", engine.name()), |b| {
                        b.iter(&mut *run);
                    });
                })
                .unwrap();
        }
        group.finish();
    }
}

criterion_group!(benches, bench);
criterion_main!(benches);
