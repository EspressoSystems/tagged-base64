#![no_main]

use libfuzzer_sys::fuzz_target;
use tagged_base64_fuzz::structured;

fuzz_target!(|data: &[u8]| structured::run(data));
