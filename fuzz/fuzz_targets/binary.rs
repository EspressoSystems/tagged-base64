#![no_main]

use libfuzzer_sys::fuzz_target;
use tagged_base64_fuzz::binary;

fuzz_target!(|data: &[u8]| binary::run(data));
