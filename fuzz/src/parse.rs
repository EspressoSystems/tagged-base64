//! Text decoding of `TaggedBase64`: `parse`, `FromStr` and JSON.

use serde_json::from_str;
use tagged_base64::TaggedBase64;

/// Decodes `data` (lossy UTF-8) as text in every text entry point. Panics on
/// a decoder panic or when an accepted value is not in its unique string form.
pub fn run(data: &[u8]) {
    check_text(&String::from_utf8_lossy(data));
}

/// Checks the text entry points on `text`, raw and as a JSON string literal.
pub fn check_text(text: &str) {
    let parsed = TaggedBase64::parse(text);
    let via_trait = text.parse::<TaggedBase64>();
    assert_eq!(
        parsed.as_ref().ok(),
        via_trait.as_ref().ok(),
        "parse and FromStr disagree on {text:?}"
    );

    if let Ok(tb) = &parsed {
        assert_valid(tb);
        assert_eq!(tb.to_string(), text, "accepted text is not canonical");
    }

    // The raw text is rarely valid JSON, so also present it as a string literal.
    let quoted = serde_json::to_string(text).unwrap();
    assert_eq!(
        from_str::<TaggedBase64>(&quoted).ok(),
        parsed.as_ref().ok().cloned(),
        "JSON string literal and parse disagree on {text:?}"
    );

    if let Ok(tb) = from_str::<TaggedBase64>(text) {
        assert_valid(&tb);
        let json = serde_json::to_string(&tb).unwrap();
        assert_eq!(from_str::<TaggedBase64>(&json).unwrap(), tb);
    }
}

/// Invariants of every accepted value: safe tag, consistent checksum, and a
/// lossless `Display`/`parse` round trip.
pub fn assert_valid(tb: &TaggedBase64) {
    let tag = tb.tag();
    assert!(TaggedBase64::is_safe_base64_tag(&tag), "unsafe tag {tag:?}");
    let rebuilt = TaggedBase64::new(&tag, &tb.value()).unwrap();
    assert_eq!(&rebuilt, tb, "checksum inconsistent with tag and value");
    let displayed = tb.to_string();
    assert_eq!(&TaggedBase64::parse(&displayed).unwrap(), tb);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_seed_corpus() {
        crate::replay_seeds("parse", run);
    }

    /// The base64 decoder rejects non-zero trailing bits, so an accepted
    /// string has exactly one spelling.
    #[test]
    fn rejects_non_canonical_trailing_bits() {
        let canonical = TaggedBase64::new("t", b"a").unwrap().to_string();
        let stem = &canonical[..canonical.len() - 1];
        let accepted = ('A'..='Z')
            .chain('a'..='z')
            .chain('0'..='9')
            .chain(['-', '_'])
            .map(|c| format!("{stem}{c}"))
            .filter(|s| TaggedBase64::parse(s).is_ok())
            .collect::<Vec<_>>();
        assert_eq!(accepted, [canonical]);
    }
}
