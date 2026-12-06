//! Pins the binary decoding of `TaggedBase64`: `CanonicalDeserialize` in every
//! mode and binary serde. A decoder may change how it reads the fields, but not
//! what it accepts, what it returns, or how many bytes it consumes.

#![cfg(not(target_arch = "wasm32"))]

use ark_serialize::{
    CanonicalDeserialize, CanonicalSerialize, Compress, SerializationError, Validate,
};
use tagged_base64::TaggedBase64;

const TAGS: [&str; 3] = ["", "BLS_SIG", "SLH_DSA_SHA2_128F_QC"];
const VALUE_LENS: [usize; 7] = [0, 1, 31, 32, 33, 1000, 1_708_800];
const EXTRA: &[u8] = &[0xAA, 0xBB, 0xCC];
const HUGE_LENGTHS: [u64; 3] = [u64::MAX, 1 << 62, 1 << 40];
const UNSAFE_TAGS: [&str; 6] = ["~", " ", "TAG~", "A B", "\u{e9}", "T\0G"];
const NON_UTF8_TAGS: [&[u8]; 4] = [&[0xFF], &[b'T', 0xC3], &[0xC3, 0x28], &[0xED, 0xA0, 0x80]];

// A. Round trips. Values here go up to 1.7 MB, so comparisons use `assert!`
// to keep a failure message short.

#[test]
fn canonical_decode_round_trips_in_every_mode() {
    for tag in TAGS {
        for len in VALUE_LENS {
            let tb = TaggedBase64::new(tag, &value_bytes(len)).unwrap();
            let encoded = encode(&tb);
            let layout = block(tag.as_bytes(), &tb.value(), checksum_of(&tb));
            assert!(encoded == layout, "layout of tag {tag:?}, len {len}");
            let uncompressed = encode_with(&tb, Compress::No);
            assert!(
                uncompressed == encoded,
                "Compress::No of tag {tag:?}, len {len}"
            );
            for (compress, validate) in MODES {
                assert_eq!(tb.serialized_size(compress), encoded.len());
                let (decoded, consumed) = decode(&encoded, compress, validate).unwrap();
                assert!(
                    decoded == tb,
                    "tag {tag:?}, len {len}, {}",
                    mode_name(compress, validate)
                );
                assert_eq!(consumed, encoded.len());
            }
        }
    }
}

#[test]
fn canonical_decode_leaves_the_reader_at_the_first_extra_byte() {
    for tag in TAGS {
        for len in VALUE_LENS {
            let tb = TaggedBase64::new(tag, &value_bytes(len)).unwrap();
            let input = [encode(&tb), EXTRA.to_vec()].concat();
            for (compress, validate) in MODES {
                let mut reader = &input[..];
                let decoded =
                    TaggedBase64::deserialize_with_mode(&mut reader, compress, validate).unwrap();
                assert!(
                    decoded == tb,
                    "tag {tag:?}, len {len}, {}",
                    mode_name(compress, validate)
                );
                assert!(
                    reader == EXTRA,
                    "tag {tag:?}, len {len}: reader not at the extra bytes"
                );
                assert_eq!(input.len() - reader.len(), tb.serialized_size(compress));
            }
        }
    }
}

// B. Same verdict as the reference decoder on malformed input.

#[test]
fn truncated_encodings_are_rejected_like_the_reference() {
    for tb in mutation_bases() {
        let encoded = encode(&tb);
        for cut in 0..encoded.len() {
            for (compress, validate) in MODES {
                let accepted = assert_same_verdict(&encoded[..cut], compress, validate);
                assert!(!accepted, "prefix of {cut} bytes of {tb:?} accepted");
            }
        }
    }
}

#[test]
fn wrong_declared_lengths_match_the_reference() {
    let mut accepted = 0;
    for tb in mutation_bases() {
        let (tag, value, checksum) = (tb.tag(), tb.value(), checksum_of(&tb));
        let (tag_len, value_len) = (tag.len() as u64, value.len() as u64);
        for delta in [-2i64, -1, 1, 2] {
            let inputs = [
                tag_len.checked_add_signed(delta).map(|bad| {
                    block_with_lengths(bad, tag.as_bytes(), value_len, &value, checksum)
                }),
                value_len
                    .checked_add_signed(delta)
                    .map(|bad| block_with_lengths(tag_len, tag.as_bytes(), bad, &value, checksum)),
            ];
            for input in inputs.into_iter().flatten() {
                for suffix in [&[][..], EXTRA] {
                    let input = [&input[..], suffix].concat();
                    for (compress, validate) in MODES {
                        accepted += assert_same_verdict(&input, compress, validate) as usize;
                    }
                }
            }
        }
    }
    // A too-long value length that swallows the checksum, followed by extra
    // bytes, decodes unchecked. Make sure such accepts are compared too.
    assert!(accepted > 0);
}

#[test]
fn non_utf8_tags_are_rejected_like_the_reference() {
    let value = value_bytes(5);
    for tag in NON_UTF8_TAGS {
        for checksum in 0..=u8::MAX {
            let input = block(tag, &value, checksum);
            for (compress, validate) in MODES {
                let accepted = assert_same_verdict(&input, compress, validate);
                assert!(!accepted, "non-UTF-8 tag {tag:?} accepted");
            }
        }
    }
}

#[test]
fn unsafe_tags_decode_only_unchecked_like_the_reference() {
    let value = value_bytes(5);
    for tag in UNSAFE_TAGS {
        for checksum in 0..=u8::MAX {
            let input = block(tag.as_bytes(), &value, checksum);
            for (compress, validate) in MODES {
                let accepted = assert_same_verdict(&input, compress, validate);
                assert_eq!(
                    accepted,
                    validate == Validate::No,
                    "tag {tag:?}, {}",
                    mode_name(compress, validate)
                );
            }
        }
    }
}

#[test]
fn changed_checksums_decode_only_unchecked_like_the_reference() {
    for tb in mutation_bases() {
        let (tag, value, good) = (tb.tag(), tb.value(), checksum_of(&tb));
        for checksum in 0..=u8::MAX {
            let input = block(tag.as_bytes(), &value, checksum);
            for (compress, validate) in MODES {
                let accepted = assert_same_verdict(&input, compress, validate);
                let expected = validate == Validate::No || checksum == good;
                assert_eq!(
                    accepted,
                    expected,
                    "{tb:?}, checksum {checksum}, {}",
                    mode_name(compress, validate)
                );
            }
        }
    }
}

#[test]
fn extra_bytes_after_the_checksum_are_left_unread_like_the_reference() {
    for tb in mutation_bases() {
        let encoded = encode(&tb);
        for extra_len in [1, 8, 100] {
            let input = [encoded.clone(), value_bytes(extra_len)].concat();
            for (compress, validate) in MODES {
                let accepted = assert_same_verdict(&input, compress, validate);
                assert!(accepted, "{tb:?} with {extra_len} extra bytes rejected");
            }
        }
    }
}

// C. Declared lengths beyond the input are errors.

#[test]
fn declared_lengths_beyond_the_input_are_canonical_errors() {
    for (what, input) in lying_blocks() {
        for (compress, validate) in MODES {
            assert!(
                decode(&input, compress, validate).is_err(),
                "{what} accepted in {}",
                mode_name(compress, validate)
            );
        }
    }
}

#[test]
fn declared_lengths_beyond_the_input_are_bincode_errors() {
    for (what, input) in lying_blocks() {
        let framed = bincode_frame(&input);
        assert!(
            bincode::deserialize::<TaggedBase64>(&framed).is_err(),
            "{what} from slice"
        );
        assert!(
            bincode::deserialize_from::<_, TaggedBase64>(&framed[..]).is_err(),
            "{what} from reader"
        );
    }
}

/// ark 0.6's generic `Vec` decode converts the declared length to `i32`, so the
/// reference rejects any length above `i32::MAX` with `NotEnoughSpace` before
/// it reads a byte of the payload. The decoder must return the same error and
/// leave the same bytes in the reader. Shorter lengths fail with an I/O error
/// at the end of the input, and after an I/O error `read_exact` leaves the
/// number of bytes read unspecified, so for those only the result is compared.
#[test]
fn lengths_above_i32_max_are_rejected_before_reading_like_the_reference() {
    let tag = b"TAG";
    let tail = value_bytes(100);
    let not_enough_space = format!("{:?}", SerializationError::NotEnoughSpace);
    for bad in [(1 << 31) - 1, 1 << 31, 1 << 32, 1 << 40, u64::MAX] {
        let inputs = [
            ("tag length", [&bad.to_le_bytes()[..], &tail].concat()),
            (
                "value length",
                [
                    &(tag.len() as u64).to_le_bytes()[..],
                    tag,
                    &bad.to_le_bytes(),
                    &tail,
                ]
                .concat(),
            ),
        ];
        for (what, input) in inputs {
            for (compress, validate) in MODES {
                let case = format!("{what} {bad} in {}", mode_name(compress, validate));
                let ((actual, actual_left), (expected, expected_left)) =
                    outcomes(&input, compress, validate);
                assert_eq!(actual, expected, "{case}");
                if bad > i32::MAX as u64 {
                    assert_eq!(expected, Err(not_enough_space.clone()), "{case}: reference");
                    assert_eq!(
                        expected_left,
                        tail.len(),
                        "{case}: reference read the payload"
                    );
                    assert_eq!(actual_left, expected_left, "{case}: bytes left");
                }
            }
        }
    }
}

#[test]
fn bincode_rejects_a_frame_length_beyond_the_input() {
    for tb in mutation_bases() {
        let inner = encode(&tb);
        let honest = inner.len() as u64;
        for outer in [1 << 40, 1 << 62, u64::MAX, honest + 1] {
            let framed = [&outer.to_le_bytes()[..], &inner].concat();
            assert!(
                bincode::deserialize::<TaggedBase64>(&framed).is_err(),
                "{tb:?} in a frame of {outer} from slice"
            );
            assert!(
                bincode::deserialize_from::<_, TaggedBase64>(&framed[..]).is_err(),
                "{tb:?} in a frame of {outer} from reader"
            );
        }
    }
}

// D. Binary serde behaviour.

#[test]
fn bincode_round_trips() {
    for tag in TAGS {
        for len in VALUE_LENS {
            let tb = TaggedBase64::new(tag, &value_bytes(len)).unwrap();
            let bytes = bincode::serialize(&tb).unwrap();
            let what = format!("tag {tag:?}, len {len}");
            assert!(bytes == bincode_frame(&encode(&tb)), "frame of {what}");
            let from_slice = bincode::deserialize::<TaggedBase64>(&bytes).unwrap();
            assert!(from_slice == tb, "{what} from slice");
            let from_reader = bincode::deserialize_from::<_, TaggedBase64>(&bytes[..]).unwrap();
            assert!(from_reader == tb, "{what} from reader");
        }
    }
}

#[test]
fn bincode_rejects_a_byte_after_the_checksum() {
    for tb in mutation_bases() {
        let framed = bincode_frame(&[encode(&tb), vec![0]].concat());
        assert!(bincode::deserialize::<TaggedBase64>(&framed).is_err());
        assert!(bincode::deserialize_from::<_, TaggedBase64>(&framed[..]).is_err());
    }
}

#[test]
fn bincode_rejects_a_wrong_checksum() {
    for tb in mutation_bases() {
        let (tag, value, good) = (tb.tag(), tb.value(), checksum_of(&tb));
        for checksum in 0..=u8::MAX {
            let framed = bincode_frame(&block(tag.as_bytes(), &value, checksum));
            let decoded = bincode::deserialize::<TaggedBase64>(&framed);
            assert_eq!(
                decoded.is_ok(),
                checksum == good,
                "{tb:?}, checksum {checksum}"
            );
            let from_reader = bincode::deserialize_from::<_, TaggedBase64>(&framed[..]);
            assert_eq!(
                from_reader.is_ok(),
                checksum == good,
                "{tb:?}, checksum {checksum}"
            );
        }
    }
}

#[test]
fn bincode_rejects_an_unsafe_tag() {
    let value = value_bytes(5);
    for tag in UNSAFE_TAGS {
        for checksum in 0..=u8::MAX {
            let inner = block(tag.as_bytes(), &value, checksum);
            // The block itself is well formed: only the checked decode rejects it.
            assert!(decode(&inner, Compress::Yes, Validate::No).is_ok());
            let framed = bincode_frame(&inner);
            assert!(
                bincode::deserialize::<TaggedBase64>(&framed).is_err(),
                "tag {tag:?}"
            );
            assert!(
                bincode::deserialize_from::<_, TaggedBase64>(&framed[..]).is_err(),
                "tag {tag:?}"
            );
        }
    }
}

#[test]
fn json_round_trips_through_the_string_form() {
    for tag in TAGS {
        for len in [0, 1, 33, 1000] {
            let tb = TaggedBase64::new(tag, &value_bytes(len)).unwrap();
            let json = serde_json::to_string(&tb).unwrap();
            assert_eq!(json, format!("\"{tb}\""));
            assert!(json.starts_with(&format!("\"{tag}~")));
            assert_eq!(serde_json::from_str::<TaggedBase64>(&json).unwrap(), tb);
        }
    }
}

// Helpers.

const MODES: [(Compress, Validate); 4] = [
    (Compress::Yes, Validate::Yes),
    (Compress::Yes, Validate::No),
    (Compress::No, Validate::Yes),
    (Compress::No, Validate::No),
];

fn mode_name(compress: Compress, validate: Validate) -> &'static str {
    match (compress, validate) {
        (Compress::Yes, Validate::Yes) => "Compress::Yes, Validate::Yes",
        (Compress::Yes, Validate::No) => "Compress::Yes, Validate::No",
        (Compress::No, Validate::Yes) => "Compress::No, Validate::Yes",
        (Compress::No, Validate::No) => "Compress::No, Validate::No",
    }
}

/// The fields of a decoded value, compared without going through `PartialEq`
/// of `TaggedBase64`, so the reference can hold invalid combinations.
#[derive(Debug, PartialEq, Eq)]
struct Parts {
    tag: String,
    value: Vec<u8>,
    checksum: u8,
}

/// Decodes `input` with `TaggedBase64` and the reference decoder, and checks
/// that both accept or both reject. When both accept, the fields and the
/// consumed byte counts must be equal. Returns whether the input was accepted.
fn assert_same_verdict(input: &[u8], compress: Compress, validate: Validate) -> bool {
    let actual = decode(input, compress, validate).map(|(tb, consumed)| (parts(&tb), consumed));
    let expected = reference_decode(input, compress, validate);
    match (&actual, &expected) {
        (Ok(actual), Ok(expected)) => {
            assert_eq!(
                actual,
                expected,
                "{input:?} in {}",
                mode_name(compress, validate)
            )
        }
        (Err(_), Err(_)) => {}
        _ => panic!(
            "verdicts differ on {input:?} in {}: got {actual:?}, reference {expected:?}",
            mode_name(compress, validate)
        ),
    }
    actual.is_ok()
}

/// Today's decoder, rebuilt from ark's generic field reads.
fn reference_decode(
    input: &[u8],
    compress: Compress,
    validate: Validate,
) -> Result<(Parts, usize), SerializationError> {
    let mut reader = input;
    let tag = String::deserialize_with_mode(&mut reader, compress, validate)?;
    let value = Vec::<u8>::deserialize_with_mode(&mut reader, compress, validate)?;
    let checksum = u8::deserialize_with_mode(&mut reader, compress, validate)?;
    if validate == Validate::Yes {
        if !TaggedBase64::is_safe_base64_tag(&tag) {
            return Err(SerializationError::InvalidData);
        }
        let expected = checksum_of(&TaggedBase64::new(&tag, &value).unwrap());
        if checksum != expected {
            return Err(SerializationError::InvalidData);
        }
    }
    let consumed = input.len() - reader.len();
    Ok((
        Parts {
            tag,
            value,
            checksum,
        },
        consumed,
    ))
}

/// The decoded fields, or the `Debug` form of the error, and the number of
/// bytes left in the reader.
type Outcome = (Result<Parts, String>, usize);

/// Decodes `input` with `TaggedBase64` and with the reference, each from a
/// `&mut &[u8]`. Returns the actual outcome, then the reference's.
fn outcomes(input: &[u8], compress: Compress, validate: Validate) -> (Outcome, Outcome) {
    let mut reader = input;
    let actual =
        TaggedBase64::deserialize_with_mode(&mut reader, compress, validate).map(|tb| parts(&tb));
    let actual = (actual.map_err(|err| format!("{err:?}")), reader.len());
    let mut reader = input;
    let expected = reference_decode_from(&mut reader, compress, validate);
    let expected = (expected.map_err(|err| format!("{err:?}")), reader.len());
    (actual, expected)
}

/// The reference decoder on the caller's reader, so a test can see where it
/// stopped after an error.
fn reference_decode_from(
    reader: &mut &[u8],
    compress: Compress,
    validate: Validate,
) -> Result<Parts, SerializationError> {
    let tag = String::deserialize_with_mode(&mut *reader, compress, validate)?;
    let value = Vec::<u8>::deserialize_with_mode(&mut *reader, compress, validate)?;
    let checksum = u8::deserialize_with_mode(&mut *reader, compress, validate)?;
    if validate == Validate::Yes {
        if !TaggedBase64::is_safe_base64_tag(&tag) {
            return Err(SerializationError::InvalidData);
        }
        if checksum != checksum_of(&TaggedBase64::new(&tag, &value).unwrap()) {
            return Err(SerializationError::InvalidData);
        }
    }
    Ok(Parts {
        tag,
        value,
        checksum,
    })
}

/// Decodes `input` with `TaggedBase64` and returns the value and the number of
/// bytes consumed.
fn decode(
    input: &[u8],
    compress: Compress,
    validate: Validate,
) -> Result<(TaggedBase64, usize), SerializationError> {
    let mut reader = input;
    let tb = TaggedBase64::deserialize_with_mode(&mut reader, compress, validate)?;
    Ok((tb, input.len() - reader.len()))
}

/// Small values for exhaustive mutations.
fn mutation_bases() -> Vec<TaggedBase64> {
    [("TAG", 5), ("TAG", 0), ("", 0), ("BLS_SIG", 33)]
        .into_iter()
        .map(|(tag, len)| TaggedBase64::new(tag, &value_bytes(len)).unwrap())
        .collect()
}

/// Encodings whose tag length or value length declares more bytes than the
/// input holds, with a description.
fn lying_blocks() -> Vec<(String, Vec<u8>)> {
    let mut blocks = Vec::new();
    for tb in [
        TaggedBase64::new("TAG", &value_bytes(5)).unwrap(),
        TaggedBase64::new("BLS_SIG", &value_bytes(1000)).unwrap(),
    ] {
        let (tag, value, checksum) = (tb.tag(), tb.value(), checksum_of(&tb));
        let (tag_len, value_len) = (tag.len() as u64, value.len() as u64);
        let after_tag_len = tag_len + 8 + value_len + 1;
        let after_value_len = value_len + 1;
        for bad in HUGE_LENGTHS.into_iter().chain([after_tag_len + 1]) {
            let input = block_with_lengths(bad, tag.as_bytes(), value_len, &value, checksum);
            blocks.push((format!("tag length {bad} of {tb:?}"), input));
        }
        for bad in HUGE_LENGTHS.into_iter().chain([after_value_len + 1]) {
            let input = block_with_lengths(tag_len, tag.as_bytes(), bad, &value, checksum);
            blocks.push((format!("value length {bad} of {tb:?}"), input));
        }
    }
    blocks
}

fn parts(tb: &TaggedBase64) -> Parts {
    Parts {
        tag: tb.tag(),
        value: tb.value(),
        checksum: checksum_of(tb),
    }
}

/// The checksum is not public; it is the last byte of the canonical encoding.
fn checksum_of(tb: &TaggedBase64) -> u8 {
    *encode(tb).last().unwrap()
}

fn encode(tb: &TaggedBase64) -> Vec<u8> {
    encode_with(tb, Compress::Yes)
}

fn encode_with(tb: &TaggedBase64, compress: Compress) -> Vec<u8> {
    let mut bytes = Vec::new();
    tb.serialize_with_mode(&mut bytes, compress).unwrap();
    bytes
}

/// The canonical layout: u64 LE tag length, tag, u64 LE value length, value,
/// checksum.
fn block(tag: &[u8], value: &[u8], checksum: u8) -> Vec<u8> {
    block_with_lengths(tag.len() as u64, tag, value.len() as u64, value, checksum)
}

/// The canonical layout with declared lengths that may not match the fields.
fn block_with_lengths(
    tag_len: u64,
    tag: &[u8],
    value_len: u64,
    value: &[u8],
    checksum: u8,
) -> Vec<u8> {
    [
        &tag_len.to_le_bytes()[..],
        tag,
        &value_len.to_le_bytes(),
        value,
        &[checksum],
    ]
    .concat()
}

/// The bincode form of `TaggedBase64`: an honest u64 LE length, then `inner`.
fn bincode_frame(inner: &[u8]) -> Vec<u8> {
    [&(inner.len() as u64).to_le_bytes()[..], inner].concat()
}

/// Deterministic pseudo-random bytes (xorshift64).
fn value_bytes(len: usize) -> Vec<u8> {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64 ^ len as u64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 56) as u8
        })
        .collect()
}
