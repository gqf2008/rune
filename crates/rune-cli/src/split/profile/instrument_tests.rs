//! Unit tests for `rune split --instrument` data-segment coalescing and hash preservation.

use wasmparser::Validator;

use crate::split::patch::{write_section, write_sleb128_i64, write_str, write_uleb128_u32};
use crate::split::profile::{
    ProfileSpec, compute_profile_module_hash, encode_binary_profile, instrument_wasm_bytes,
    resolve_hot_funcs,
};
use crate::split::reloc::parse_wasm_module_owned;

#[test]
fn instrument_coalesces_over_100k_data_segments_and_keeps_input_hash() {
    const COUNT: u32 = 100_005;
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    // Type: () -> i32
    write_section(1, &[0x01, 0x60, 0x00, 0x01, 0x7F], &mut wasm);
    // Function: 1 defined
    write_section(3, &[0x01, 0x00], &mut wasm);
    // Memory: 4 pages (256 KiB)
    write_section(5, &[0x01, 0x00, 0x04], &mut wasm);
    // Export: entry
    let mut exp = vec![0x01];
    write_str("entry", &mut exp);
    exp.extend_from_slice(&[0x00, 0x00]);
    write_section(7, &exp, &mut wasm);
    // Code: entry returns 7
    write_section(10, &[0x01, 0x04, 0x00, 0x41, 0x07, 0x0B], &mut wasm);
    // Data: 100,004 1-byte segments (contiguous, plus a 4-byte alignment gap at index 10)
    // and 1 segment after a 64-byte gap so it stays separate.
    let mut data = Vec::with_capacity(COUNT as usize * 8);
    write_uleb128_u32(COUNT, &mut data);
    let mut off = 16u32;
    for i in 0..COUNT {
        if i == 10 {
            off += 4;
        } else if i == COUNT - 1 {
            off += 64;
        }
        data.extend_from_slice(&[0x00, 0x41]);
        write_sleb128_i64(i64::from(off), &mut data);
        data.extend_from_slice(&[0x0B, 0x01, (i & 0xFF) as u8]);
        off += 1;
    }
    write_section(11, &data, &mut wasm);

    // Raw input exceeds wasmparser's 100,000-segment validation ceiling.
    assert!(Validator::new().validate_all(&wasm).is_err());

    let orig_hash = compute_profile_module_hash(&wasm);
    let (inst, summary) = instrument_wasm_bytes(&wasm).expect("instrument >100k data segments");
    assert_eq!(summary.module_hash, orig_hash);
    Validator::new().validate_all(&inst).expect("instrumented wasm validates");

    let parsed_inst = parse_wasm_module_owned(inst).expect("parse instrumented wasm");
    assert_eq!(parsed_inst.data_segments.len(), 2);
    assert_eq!(parsed_inst.data_segments[0].data.len(), (COUNT - 1 + 4) as usize);
    assert_eq!(&parsed_inst.data_segments[0].data[10..14], &[0, 0, 0, 0]);
    assert_eq!(parsed_inst.data_segments[1].data, vec![((COUNT - 1) & 0xFF) as u8]);

    // A profile stamped with the instrumented module's hash matches the original input.
    let parsed_orig = parse_wasm_module_owned(wasm).expect("parse original wasm");
    let spec = ProfileSpec {
        profiles: vec![("start.prof".into(), encode_binary_profile(summary.module_hash, 1, &[1]))],
        default_keep: false,
        ..ProfileSpec::default()
    };
    let hot = resolve_hot_funcs(&parsed_orig, orig_hash, &spec).expect("profile matches input");
    assert!(hot.contains(0));
}

#[test]
fn instrument_coalesces_data_with_data_count_and_bulk_memory() {
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    // Type: () -> ()
    write_section(1, &[0x01, 0x60, 0x00, 0x00], &mut wasm);
    // Function: 1 defined
    write_section(3, &[0x01, 0x00], &mut wasm);
    // Memory: 1 page
    write_section(5, &[0x01, 0x00, 0x01], &mut wasm);
    // DataCount (12): 3 segments
    write_section(12, &[0x03], &mut wasm);
    // Code: memory.init 2, 0 (dst=64, src=0, len=2); data.drop 2
    let body = [
        0x00, // 0 locals
        0x41, 0xC0, 0x00, // i32.const 64
        0x41, 0x00, // i32.const 0
        0x41, 0x02, // i32.const 2
        0xFC, 0x08, 0x02, 0x00, // memory.init data=2 mem=0
        0xFC, 0x09, 0x02, // data.drop data=2
        0x0B,
    ];
    let mut code = vec![0x01];
    write_uleb128_u32(body.len() as u32, &mut code);
    code.extend_from_slice(&body);
    write_section(10, &code, &mut wasm);
    // Data: 2 contiguous active segments (0, 1) + 1 passive segment (2)
    let data = [
        0x03,
        0x00, 0x41, 0x00, 0x0B, 0x02, b'a', b'b',
        0x00, 0x41, 0x02, 0x0B, 0x02, b'c', b'd',
        0x01, 0x02, b'x', b'y',
    ];
    write_section(11, &data, &mut wasm);

    let (inst, _) = instrument_wasm_bytes(&wasm).expect("instrument bulk-memory wasm");
    Validator::new().validate_all(&inst).expect("data count and remapped indices validate");
    let parsed = parse_wasm_module_owned(inst).expect("parse instrumented wasm");
    assert_eq!(parsed.data_segments.len(), 2);
    assert_eq!(parsed.data_segments[0].data, b"abcd");
    assert_eq!(parsed.data_segments[1].data, b"xy");
}
