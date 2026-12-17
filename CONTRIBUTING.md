# Contributing

## Checks

```sh
cargo test                       # unit tests, doctests, differential tests
cargo clippy --all-targets -- -D warnings
cargo fmt --all --check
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
libxml2 deviations (`KNOWN_DEVIATIONS` in `tests/differential.rs`). These are
fully classified for libxml2 2.9 (macOS's `/usr/bin/xmllint`); from 2.12,
libxml2 sorts some node-sets out of document order, so run generated
expressions against 2.9, and only the hand-written ones (`XPATH_DIFF_GENERATED=0`)
against newer releases. `XMLLINT` selects the binary. Add
expressions to `tests/corpus/expressions.txt` and documents to `tests/corpus`.

Fuzzing needs a nightly toolchain and `cargo install cargo-fuzz`:

```sh
cargo +nightly fuzz run parse_eval -- -max_total_time=300
```

Benchmarks: `cargo bench`.

## Maintainers: releases

Releases are published to crates.io by `.github/workflows/release.yml` when
a `v*` tag is pushed, through
[Trusted Publishing](https://crates.io/docs/trusted-publishing): no token is
stored in GitHub. Trusted Publishing can only be configured on a crate that
already exists, so the first version is published by hand.

### One-time setup

1. Publish the first version by hand, from an up-to-date `main` whose
   `Cargo.toml` has that version, with a crates.io API token
   (`cargo login`):

   ```sh
   cargo publish --dry-run   # check the list of packaged files
   cargo publish
   git tag v0.1.0 && git push origin v0.1.0
   ```

   The release workflow runs for that tag too, sees that the version is
   already on crates.io, and stops without publishing.
2. On crates.io, in the crate's **Settings → Trusted Publishing**, add a
   GitHub publisher: owner `softwarity`, repository `xpath`, workflow
   `release.yml`, environment `release`.
3. On GitHub, in **Settings → Environments**, create the `release`
   environment. Restrict it to tags matching `v*`, and add required
   reviewers if every publication must be approved.
4. Revoke the API token used for the first publish if it is no longer
   needed.

### Each release

1. Set the new version in `Cargo.toml`, and turn the `## Unreleased` section
   of `CHANGELOG.md` into `## X.Y.Z - YYYY-MM-DD`.
2. Commit, then tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`.
   The workflow checks that the tag matches `Cargo.toml`, runs the tests and
   publishes.
