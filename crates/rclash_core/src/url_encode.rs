use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

/// Strict path-segment encoding set: encodes spaces, `/`, `?`, `#`, `%`, `&`, `+`, and all non-ASCII UTF-8 bytes.
const PATH_SEGMENT_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

pub fn encode_path_segment(segment: &str) -> String {
    utf8_percent_encode(segment, PATH_SEGMENT_ENCODE_SET).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_cjk_emoji_spaces_and_slashes() {
        assert_eq!(
            encode_path_segment("2x专线-新加坡-1"),
            "2x%E4%B8%93%E7%BA%BF-%E6%96%B0%E5%8A%A0%E5%9D%A1-1"
        );
        assert_eq!(
            encode_path_segment("🇺🇸 US/West 01?%"),
            "%F0%9F%87%BA%F0%9F%87%B8%20US%2FWest%2001%3F%25"
        );
    }
}
