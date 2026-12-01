//! Regenerates `seeds/<target>/`. Run with `cargo run --example seed`.

fn main() {
    tagged_base64_fuzz::seeds::write_all();
}
