#![no_main]

use libfuzzer_sys::fuzz_target;
use tagged_base64_fuzz::parse;

fuzz_target!(|data: &[u8]| parse::run(data));
