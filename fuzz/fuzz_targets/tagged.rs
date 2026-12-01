#![no_main]

use libfuzzer_sys::fuzz_target;
use tagged_base64_fuzz::tagged;

fuzz_target!(|data: &[u8]| tagged::run(data));
