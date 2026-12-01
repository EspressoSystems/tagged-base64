# Fuzz targets

Coverage-guided fuzzing of `tagged-base64` with [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz). The crate is its
own workspace, so `cargo build` and `cargo test` at the repository root never compile libFuzzer.

| Target       | Input                                                                                   | Oracle                                                                                                                                                                  |
| ------------ | --------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `parse`      | bytes, lossy UTF-8, into `TaggedBase64::parse`, `FromStr` and JSON (raw and as a string literal) | no panic; `parse` and `FromStr` agree; accepted text equals `Display` of the value; safe tag, consistent checksum, `Display`/`parse` round trip                       |
| `binary`     | bytes into `CanonicalDeserialize` (compressed and uncompressed, checked and unchecked), bincode, postcard and CBOR | no panic; checked accept re-serializes to the consumed bytes; bincode accept re-encodes to the input; every accept passes the `parse` oracle; unchecked accept differs from checked only in tag safety or checksum |
| `tagged`     | first byte selects text, bincode, or a raw `TaggedBase64::new(tag, value)`; the rest is the payload; decoded as three `#[tagged]` types (checked compressed BN254 `G1Affine`, checked compressed BLS12-381 `G1Affine` (cofactor greater than one), default-flag scalar plus `Vec<u8>`, nested `Vec<Vec<u8>>`) | no panic; accepted value re-encodes to the input (text, bincode, raw value bytes); checked point is on the curve and in the subgroup; a tag mismatch is rejected |
| `structured` | `arbitrary`-derived tag, value, checksum xor, trailing bytes and bit flips, built into text, canonical and bincode encodings | the three oracles above, starting from near-valid encodings                                                                                                             |

## Run

Run from the repository root. Sanitizer builds need a nightly toolchain.

- Replay `fuzz/seeds/` and `fuzz/regressions/` on stable: `cargo test --manifest-path fuzz/Cargo.toml`
- Regenerate `fuzz/seeds/`: `cargo run --manifest-path fuzz/Cargo.toml --example seed`
- Fuzz one target for 60 s:
  `mkdir -p fuzz/corpus/<target> && cargo +nightly fuzz run --fuzz-dir fuzz --target x86_64-unknown-linux-gnu <target> fuzz/corpus/<target> fuzz/seeds/<target> -- -max_total_time=60 -rss_limit_mb=2048 -malloc_limit_mb=2048`
- Replay one crash artifact with the fuzzer: `cargo +nightly fuzz run --fuzz-dir fuzz --target x86_64-unknown-linux-gnu <target> <artifact>`
- Replay one input file on stable: `cargo run --manifest-path fuzz/Cargo.toml --example replay <target> <file>`

- `fuzz/seeds/<target>/` is committed: honest encodings (tags of length 0, 3 and 8, value lengths 0, 1, 31, 32, 33, 1000)
  written by `fuzz/src/seeds.rs`. A test fails when the committed files differ from the generator output.
- `fuzz/regressions/<target>/` is committed: crash inputs. The replay test runs them and fails until the library is fixed.
- `fuzz/corpus/` and `fuzz/artifacts/` are gitignored.
- Fork mode (`-fork=N`) is not used.

## Add a target

1. `fuzz/src/<target>.rs`: `pub fn run(data: &[u8])` and a test calling `crate::replay_seeds("<target>", run)`. Declare the
   module in `fuzz/src/lib.rs`.
2. `fuzz/fuzz_targets/<target>.rs` calling `run`, plus a `[[bin]]` entry in `fuzz/Cargo.toml` with `test = false`.
3. A generator in `fuzz/src/seeds.rs`, listed in `TARGETS`. Run `cargo run --manifest-path fuzz/Cargo.toml --example seed` and commit `fuzz/seeds/<target>/`.

## Known deviation

`ark-ec` 0.6 ignores the coordinates of a short Weierstrass point whose infinity flag is set, so many encodings decode to
the identity point. The `tagged` and `structured` oracles still require the tag, the outer text, JSON and bincode round
trip, no trailing bytes and a 32-byte value with the infinity flag. Only the coordinate bytes of an identity value are
compared loosely (`Case::same_value_bytes` in `fuzz/src/tagged.rs`). The unit test `compressed_infinity_ignores_x_bytes`
fails when `ark-ec` changes.
