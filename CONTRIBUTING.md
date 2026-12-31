# Contributing

## Checks

```sh
cargo test                       # unit tests, doctests, differential tests
cargo clippy --all-targets -- -D warnings
cargo fmt --all --check
cargo fmt --all --check --manifest-path fuzz/Cargo.toml
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

The differential tests compare every result with libxml2 and need `xmllint`
(`libxml2-utils` on Debian and Ubuntu; macOS ships it). Without it they are
skipped, unless `XPATH_REQUIRE_XMLLINT=1`. To see the full report, or to
generate more expressions:

```sh
XPATH_DIFF_GENERATED=3000 XPATH_DIFF_SEED=7 \
  cargo test --release --test differential -- --nocapture
```

A difference with libxml2 fails the test unless it is one of the documented
libxml2 deviations (`KNOWN_DEVIATIONS` in `tests/differential.rs`), each
recognized by its signature. Generated expressions run by default against
libxml2 2.9 (macOS's `/usr/bin/xmllint`), whose deviations are fully
classified; from 2.12, libxml2 sorts some node-sets out of document order,
so only the hand-written expressions run against newer releases unless
`XPATH_DIFF_GENERATED` asks for more. `XMLLINT` selects the binary, and the
report prints the seed. Add
expressions to `tests/corpus/expressions.txt` and documents to `tests/corpus`.

Fuzzing needs a nightly toolchain and `cargo install cargo-fuzz`:

```sh
cargo +nightly fuzz run parse_eval -- -max_total_time=300 -max_len=70000 -dict=fuzz/xpath.dict
```

Benchmarks: `cargo bench`.

The `compare` crate (not published) measures xpath against sxd-xpath, libxml,
uppsala and xee-xpath, for the Comparison and Performance pages of the site.
It needs libxml2 and pkg-config (`brew install libxml2` and
`PKG_CONFIG_PATH=/opt/homebrew/opt/libxml2/lib/pkgconfig` on macOS,
`apt install libxml2-dev pkg-config` on Debian and Ubuntu):

```sh
cargo bench -p xpath-compare                                  # speed
cargo run --release -p xpath-compare --bin comparison         # hostile input, memory
cargo run --release -p xpath-compare --bin conformance        # the corpus through every crate
```

## Release notes

Every change worth telling goes in `RELEASE_NOTES.md`, under
`## NEXT RELEASE`, and nowhere else: the release turns that heading into the
version number.

## Maintainers: releases

Every green run of `.github/workflows/ci.yml` on `main` ends on the job
**Release (approve to publish)**. Approve it (**Review deployments**) to
release the tested commit: an empty comment is a `patch`, otherwise write
`minor` or `major`. A commit whose message contains `[skip release]` offers
no release. The job writes the next version into `Cargo.toml` and both
lockfiles, and uses
[`softwarity/release-flow`](https://github.com/softwarity/release-flow); it

1. turns `## NEXT RELEASE` into `## X.Y.Z`, opens a fresh, empty
   `## NEXT RELEASE` above it, and commits both with the version;
2. tags `vX.Y.Z` and runs `cargo publish` (after checking that `Cargo.toml`
   carries the tag's version) — before pushing anything, so a refused
   publication leaves no tag and no commit behind;
3. pushes and publishes the GitHub Release from the notes.

It pushes with the release App of the organization; a ruleset lets nothing
else create a `v*` tag. crates.io takes the crate through
[Trusted Publishing](https://crates.io/docs/trusted-publishing): there is no
stored token.

### One-time setup of Trusted Publishing

1. On crates.io, in the crate's **Settings → Trusted Publishing**, add a
   GitHub publisher: owner `softwarity`, repository `xpath`, workflow
   `ci.yml`, environment `release`.
2. On GitHub, in **Settings → Environments**, create (or open) the `release`
   environment, and restrict it to the `main` branch; add required reviewers
   if every publication must be approved.

To forbid any other way in, enable "trusted publishing only" in the crate's
crates.io settings.
