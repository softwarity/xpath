//! Single evaluations, memory and hostile input, for the comparison page.
//! Every measure runs in a process of its own, stopped after 20 s, so that
//! a crash or a runaway does not stop the others, and memory is the peak
//! resident size of that process (libxml2 allocates outside Rust).
//!
//! `cargo run --release -p xpath-compare --bin comparison [once|memory|hostile]`

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use xpath_compare::{Engine, LARGE, MEDIUM, SMALL};

const LIMIT: Duration = Duration::from_secs(20);

/// The peak resident size of this process, in bytes.
fn max_rss() -> u64 {
    // SAFETY: getrusage writes the struct it is given.
    let usage = unsafe {
        let mut usage = std::mem::zeroed::<libc::rusage>();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let rss = u64::try_from(usage.ru_maxrss).unwrap_or(0);
    if cfg!(target_os = "macos") {
        rss
    } else {
        rss * 1024
    }
}

fn human(bytes: u64) -> String {
    match bytes {
        b if b < 1 << 20 => format!("{:.0} KB", b as f64 / 1024.0),
        b if b < 1 << 30 => format!("{:.0} MB", b as f64 / f64::from(1 << 20)),
        b => format!("{:.1} GB", b as f64 / f64::from(1 << 30)),
    }
}

fn duration(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s >= 1.0 {
        format!("{s:.1} s")
    } else if s >= 1e-3 {
        format!("{:.1} ms", s * 1e3)
    } else {
        format!("{:.1} µs", s * 1e6)
    }
}

/// Runs this program again with `args`, stopped after [`LIMIT`]: its output,
/// or what stopped it.
fn child(args: &[&str]) -> String {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if start.elapsed() > LIMIT {
            child.kill().ok();
            child.wait().ok();
            break None;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let out = std::io::read_to_string(child.stdout.take().unwrap()).unwrap_or_default();
    match status {
        None => "still running after 20 s: stopped".to_owned(),
        Some(s) if !s.success() => format!("crashed ({s})"),
        Some(_) => out.trim().to_owned(),
    }
}

fn document(label: &str) -> (String, &'static [&'static str]) {
    match label {
        "small" => (xpath_compare::small_document(), SMALL),
        "medium" => (xpath_compare::medium_document(), MEDIUM),
        _ => (xpath_compare::large_document(), LARGE),
    }
}

/// One evaluation of a compiled expression, the document parsed before.
fn once(label: &str, index: usize, engine: Engine) {
    let (text, exprs) = document(label);
    let mut first = true;
    engine
        .with_evaluation(&text, exprs[index], &mut |run| {
            let start = Instant::now();
            let r = run();
            if first {
                println!("{}\t{r:?}", duration(start.elapsed()));
                first = false;
            }
        })
        .unwrap();
}

/// Parses the large document and evaluates an expression on it: the peak
/// resident size above the size before parsing.
fn memory(engine: Engine) {
    let text = xpath_compare::large_document();
    let before = max_rss();
    engine
        .with_evaluation(&text, LARGE[0], &mut |run| {
            run();
        })
        .unwrap();
    println!("{}", human(max_rss().saturating_sub(before)));
}

/// A hostile case: an expression and a document.
fn case(name: &str) -> (String, String) {
    match name {
        "quadratic" => {
            let mut doc = String::from("<r>");
            for i in 0..20_000 {
                doc.push_str(&format!("<a>{i}</a>"));
            }
            doc.push_str("</r>");
            ("count(//a[. = //a])".to_owned(), doc)
        }
        "amplification" => {
            let doc = format!("<r>{}</r>", "x".repeat(10 << 20));
            // Nested by tens: concat() of ten strings, ten times over,
            // from 100 copies of the text.
            let ten = |x: &str| format!("concat({})", [x; 10].join(", "));
            (format!("string-length({})", ten(&ten("string(/)"))), doc)
        }
        "deep-expression" => (
            format!("{}1{}", "(".repeat(20_000), ")".repeat(20_000)),
            "<r/>".to_owned(),
        ),
        "deep-document" => (
            "count(//a)".to_owned(),
            format!("{}{}", "<a>".repeat(100_000), "</a>".repeat(100_000)),
        ),
        "attributes" => {
            let attrs: String = (0..50_000).map(|i| format!(" a{i}=\"{i}\"")).collect();
            ("count(//@*)".to_owned(), format!("<r{attrs}/>"))
        }
        "entities" => {
            let mut dtd =
                String::from("<!DOCTYPE r [<!ENTITY e0 \"lollollollollollollollollollol\">");
            for i in 1..10 {
                let prev = format!("&e{};", i - 1).repeat(10);
                dtd.push_str(&format!("<!ENTITY e{i} \"{prev}\">"));
            }
            dtd.push(']');
            dtd.push('>');
            ("string-length(/)".to_owned(), format!("{dtd}<r>&e9;</r>"))
        }
        _ => unreachable!(),
    }
}

const CASES: [(&str, &str); 6] = [
    ("quadratic", "count(//a[. = //a]) on 20,000 elements"),
    (
        "amplification",
        "concat() of 100 copies of a 10 MB text, nested by tens",
    ),
    (
        "deep-expression",
        "an expression of 20,000 nested parentheses",
    ),
    (
        "deep-document",
        "count(//a) on a document 100,000 elements deep",
    ),
    (
        "attributes",
        "count(//@*) on an element with 50,000 attributes",
    ),
    (
        "entities",
        "string-length(/) on nested entities (a billion laughs)",
    ),
];

fn hostile_child(name: &str, engine: Engine) {
    let (expr, doc) = case(name);
    let before = max_rss();
    // A thread with the usual 2 MiB stack, as a server's worker.
    let r = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let start = Instant::now();
            let outcome = engine.run(&doc, &expr);
            let elapsed = start.elapsed();
            // Some trees drop recursively: the measure is taken.
            std::mem::forget(doc);
            let outcome: String = outcome.chars().take(90).collect();
            println!(
                "{}\t{}\t{outcome}",
                duration(elapsed),
                human(max_rss().saturating_sub(before))
            );
        })
        .unwrap()
        .join();
    if r.is_err() {
        println!("-\t-\tpanic");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |i: usize| args.get(i).map(String::as_str).unwrap_or("");
    let engine = |i: usize| Engine::from_name(arg(i)).unwrap();
    match arg(1) {
        "--once" => return once(arg(2), arg(3).parse().unwrap(), engine(4)),
        "--memory" => return memory(engine(2)),
        "--hostile" => return hostile_child(arg(2), engine(3)),
        _ => {}
    }
    let all = arg(1).is_empty();
    if all || arg(1) == "once" {
        println!("## One evaluation (parsed and compiled before)\n");
        for (label, exprs) in [("small", SMALL), ("medium", MEDIUM), ("large", LARGE)] {
            for (i, expr) in exprs.iter().enumerate() {
                println!("{label}: {expr}");
                for e in Engine::ALL {
                    let out = child(&["--once", label, &i.to_string(), e.name()]);
                    println!("  {:<10} {out}", e.name());
                }
            }
        }
    }
    if all || arg(1) == "memory" {
        println!(
            "\n## Peak memory: the 2 MB document parsed, then {}\n",
            LARGE[0]
        );
        for e in Engine::ALL {
            println!("  {:<10} {}", e.name(), child(&["--memory", e.name()]));
        }
    }
    if all || arg(1) == "hostile" {
        println!("\n## Hostile input (20 s per case, 2 MiB stack, each crate's defaults)\n");
        for (name, what) in CASES {
            println!("{name}: {what}");
            for e in Engine::ALL {
                println!(
                    "  {:<10} {}",
                    e.name(),
                    child(&["--hostile", name, e.name()])
                );
            }
        }
    }
}
