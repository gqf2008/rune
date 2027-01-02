//! Unit and outlining-guard tests for the RFC 7932 static dictionary (#14106).

use crate::dict::{MAX_TRANSFORMED_WORD_LEN, MAX_WORD_LEN, MIN_WORD_LEN, decode_word};
use crate::error::BrotliError;

#[test]
fn decode_word_identity_transforms_and_bounds() {
    let mut buf = [0u8; MAX_TRANSFORMED_WORD_LEN];

    // Length 4, index 0, transform 0 (Identity) is "time".
    let n = decode_word(MIN_WORD_LEN, 0, &mut buf).expect("identity word 0");
    assert_eq!(&buf[..n], b"time");

    // Length 4 (10 size bits), index 0, transform 4 (FermentFirst + trailing space) is "Time ".
    let n = decode_word(MIN_WORD_LEN, 4 << 10, &mut buf).expect("transform 4");
    assert_eq!(&buf[..n], b"Time ");

    // Length 4, last valid transform (120) succeeds within the output buffer.
    let n = decode_word(MIN_WORD_LEN, 120 << 10, &mut buf).expect("transform 120");
    assert!(n <= MAX_TRANSFORMED_WORD_LEN);

    // Length 24 (5 size bits): first and last word indices decode to 24 bytes under Identity.
    for idx in [0usize, (1 << 5) - 1] {
        let n = decode_word(MAX_WORD_LEN, idx, &mut buf).expect("len-24 identity word");
        assert_eq!(n, MAX_WORD_LEN);
    }

    // Transform 121 is out of range for every word length.
    assert_eq!(
        decode_word(MIN_WORD_LEN, 121 << 10, &mut buf),
        Err(BrotliError::InvalidTransform),
    );
    assert_eq!(
        decode_word(MAX_WORD_LEN, 121 << 5, &mut buf),
        Err(BrotliError::InvalidTransform),
    );
}

#[test]
fn static_dictionary_stays_scoped_to_outlined_decode_word() {
    let src = include_str!("dict.rs");
    let fn_pos = src.find("pub(crate) fn decode_word(").expect("decode_word fn");
    let next_fn_pos = src[fn_pos..].find("fn copy_cstr(").expect("copy_cstr fn") + fn_pos;

    let before = &src[..fn_pos];
    let mut has_cold = false;
    let mut has_inline_never = false;
    let mut has_inline_always = false;
    for line in before.lines().rev().map(str::trim).take_while(|l| l.starts_with("#[")) {
        has_cold |= line == "#[cold]";
        has_inline_never |= line == "#[inline(never)]";
        has_inline_always |= line == "#[inline(always)]";
    }
    assert!(has_cold, "decode_word must carry #[cold]");
    assert!(has_inline_never, "decode_word must carry #[inline(never)]");
    assert!(!has_inline_always, "decode_word must not carry #[inline(always)]");

    let body = &src[fn_pos..next_fn_pos];
    assert!(
        body.contains("static DICTIONARY: [u8; 122_784] = *include_bytes!(\"dict.bin\");"),
        "DICTIONARY must be a direct byte-array static scoped inside decode_word",
    );
    assert!(!before.contains("DICTIONARY"), "DICTIONARY must not appear before decode_word");
    assert!(
        !src[next_fn_pos..].contains("DICTIONARY"),
        "DICTIONARY must not appear after decode_word",
    );
    assert_eq!(src.matches("include_bytes!").count(), 1, "dict.bin must be embedded only once");
}
