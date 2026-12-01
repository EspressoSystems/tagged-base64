//! Runs one harness on one input file. Usage: `cargo run --example replay <target> <file>`.

use std::{env, fs};
use tagged_base64_fuzz::{binary, parse, structured, tagged};

fn main() {
    let args: Vec<String> = env::args().collect();
    let [_, target, path] = args.as_slice() else {
        panic!("usage: replay <parse|binary|tagged|structured> <file>");
    };
    let data = fs::read(path).unwrap_or_else(|e| panic!("reading {path}: {e}"));
    match target.as_str() {
        "parse" => parse::run(&data),
        "binary" => binary::run(&data),
        "tagged" => tagged::run(&data),
        "structured" => structured::run(&data),
        other => panic!("unknown target {other}"),
    }
    println!("ok");
}
