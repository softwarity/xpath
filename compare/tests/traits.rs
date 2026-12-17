//! What each crate's compiled form allows, checked by the compiler.

fn send_sync<T: Send + Sync>() {}

/// xpath's compiled expression and uppsala's evaluator can be shared between
/// threads; sxd-xpath's XPath, libxml's Expression and xee-xpath's queries
/// cannot (they hold a trait object, a raw pointer, an Rc).
#[test]
fn shared_between_threads() {
    send_sync::<xpath::XPath>();
    send_sync::<uppsala::XPathEvaluator>();
}

#[test]
fn error_messages() {
    for e in xpath_compare::Engine::ALL {
        for expr in ["1 +", "/a[", "count(/a, 1)"] {
            let r = e.compile(expr).err().unwrap_or_else(|| "accepted".into());
            println!("{:<10} {expr:<14} {r}", e.name());
        }
    }
}
