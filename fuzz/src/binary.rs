//! Binary decoding of `TaggedBase64`: `CanonicalDeserialize` in every mode and
//! the binary serde formats.

use crate::parse::assert_valid;
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize, Compress, Validate};
use bincode::Options;
use tagged_base64::TaggedBase64;

/// Same encoding as `bincode::serialize`, but rejecting trailing bytes so that
/// an accepted input has exactly one possible re-encoding.
pub fn bincode_options() -> impl Options {
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .reject_trailing_bytes()
}

/// Decodes `data` with every binary entry point. Panics on a decoder panic or
/// when an accepted value violates the invariants of [`check_canonical`],
/// [`check_bincode`] and [`check_serde`].
pub fn run(data: &[u8]) {
    for compress in [Compress::Yes, Compress::No] {
        check_canonical(data, compress);
    }
    check_bincode(data);
    check_serde(data);
}

/// Decodes `data` with `CanonicalDeserialize`, checked and unchecked.
///
/// A checked accept must re-serialize to exactly the consumed bytes and pass
/// [`assert_valid`]. An unchecked accept may differ from the checked decoder
/// only in an unsafe tag or an inconsistent checksum.
pub fn check_canonical(data: &[u8], compress: Compress) {
    let decode = |validate| {
        let mut reader = data;
        let result = TaggedBase64::deserialize_with_mode(&mut reader, compress, validate);
        result.map(|tb| (tb, data.len() - reader.len()))
    };
    let checked = decode(Validate::Yes);
    let unchecked = decode(Validate::No);

    if let Ok((tb, consumed)) = &checked {
        assert_valid(tb);
        let mut encoded = Vec::new();
        tb.serialize_with_mode(&mut encoded, compress).unwrap();
        assert_eq!(encoded, data[..*consumed], "checked re-encoding differs");
        assert_eq!(tb.serialized_size(compress), *consumed);
        assert_eq!(unchecked.as_ref().ok(), Some(&(tb.clone(), *consumed)));
    }

    if let (Ok((tb, _)), Err(_)) = (&unchecked, &checked) {
        let tag = tb.tag();
        if TaggedBase64::is_safe_base64_tag(&tag) {
            let rebuilt = TaggedBase64::new(&tag, &tb.value()).unwrap();
            assert_ne!(&rebuilt, tb, "checked decoder rejected a valid value");
        }
    }
}

/// Decodes `data` as bincode. An accepted value re-encodes to `data` and
/// passes [`assert_valid`].
pub fn check_bincode(data: &[u8]) {
    if let Ok(tb) = bincode_options().deserialize::<TaggedBase64>(data) {
        assert_valid(&tb);
        let encoded = bincode_options().serialize(&tb).unwrap();
        assert_eq!(encoded, data, "bincode re-encoding differs");
    }
}

/// Decodes `data` as postcard and CBOR. These formats have several encodings
/// of one value, so only [`assert_valid`] is checked.
pub fn check_serde(data: &[u8]) {
    if let Ok((tb, _)) = postcard::take_from_bytes::<TaggedBase64>(data) {
        assert_valid(&tb);
    }
    if let Ok(tb) = ciborium::from_reader::<TaggedBase64, _>(data) {
        assert_valid(&tb);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn replays_seed_corpus() {
        crate::replay_seeds("binary", super::run);
    }
}
