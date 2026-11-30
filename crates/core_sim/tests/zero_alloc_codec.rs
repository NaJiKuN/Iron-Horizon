#[path = "common/counting_alloc.rs"]
mod counting_alloc;

use counting_alloc::CountingAllocator;

use core_sim::serialization::codec::{
    CANONICAL_XXH64_SEED, DeterministicXxh64, lz4_compress_block_into, lz4_compress_framed_into,
    lz4_decompress_block_into, lz4_decompress_framed_into, xxh64_canonical, xxh64_checksum,
};
use core_sim::{
    CommandHeader, CommandOpcode, DecodedPlayerTurnBatch, Fixed64, LockstepCommandView,
    MAX_PLAYER_TURN_BYTES, Xoshiro256StarStar, atan2_cm, cos_cdeg, decode_player_turn_le,
    encode_player_turn_le,
};

#[global_allocator]
static ZERO_ALLOC_GATE: CountingAllocator = CountingAllocator::new();

#[test]
fn lz4_and_xxh64_codec_round_trip() {
    let mut payload = [0_u8; 8192];
    let mut prng = Xoshiro256StarStar::from_seed(0xC0DE_C420_2026_0001);
    for (idx, b) in payload.iter_mut().enumerate() {
        *b = if (idx % 64) < 40 {
            ((idx / 64) & 0xFF) as u8
        } else {
            (prng.next_u32() & 0xFF) as u8
        };
    }

    let mut compressed = [0_u8; 10_240];
    let mut decompressed = [0_u8; 8192];
    let sample_ids: [u32; 4] = [101, 202, 303, 404];
    let cmd = [LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 12,
            player_slot: 0,
            opcode: CommandOpcode::Move,
            sel_count: 4,
            ..CommandHeader::default()
        },
        unit_ids: &sample_ids,
    }];
    let mut turn_wire = [0_u8; MAX_PLAYER_TURN_BYTES as usize];
    let mut decoded_batch = DecodedPlayerTurnBatch::new();
    let mut out_views = [LockstepCommandView::default(); 16];

    // Measure strictly inside an isolated single-test binary so no concurrent test thread allocates
    ZERO_ALLOC_GATE.reset();

    let wire_len = encode_player_turn_le(12, 0, &cmd, &mut turn_wire).expect("wire encode");
    let wire_cnt =
        decode_player_turn_le(&turn_wire[..wire_len as usize], &mut decoded_batch).expect("decode");
    let wire_views = decoded_batch.populate_views(&mut out_views);

    let raw_len = lz4_compress_block_into(&payload, &mut compressed).expect("lz4 block compress");
    let raw_dec_len = lz4_decompress_block_into(&compressed[..raw_len as usize], &mut decompressed)
        .expect("lz4 block decompress");

    decompressed.fill(0);
    let framed_len =
        lz4_compress_framed_into(&payload, &mut compressed).expect("lz4 framed compress");
    let framed_dec_len =
        lz4_decompress_framed_into(&compressed[..framed_len as usize], &mut decompressed)
            .expect("lz4 framed decompress");

    let empty_framed_len =
        lz4_compress_framed_into(&[], &mut compressed).expect("empty lz4 framed compress");
    let empty_dec_len =
        lz4_decompress_framed_into(&compressed[..empty_framed_len as usize], &mut decompressed)
            .expect("empty lz4 framed decompress");

    let oneshot_hash = xxh64_canonical(&payload);
    let mut streamer = DeterministicXxh64::canonical();
    streamer.update(&payload[..1024]);
    streamer.update(&payload[1024..4096]);
    streamer.update(&payload[4096..]);
    let streamed_hash = streamer.finish();

    let alloc_ops = ZERO_ALLOC_GATE.total_alloc_ops();
    assert_eq!(
        alloc_ops, 0,
        "wire_protocol + lz4_flex + xxhash-rust must perform 0 heap allocations, saw {alloc_ops}"
    );

    assert_eq!(wire_cnt, 1);
    assert_eq!(wire_views, &cmd[..]);
    assert_eq!(raw_dec_len, payload.len() as u32);
    assert_eq!(framed_dec_len, payload.len() as u32);
    assert!(framed_len < (payload.len() as u32));
    assert_eq!(empty_dec_len, 0);
    assert_eq!(&decompressed[..], &payload[..]);
    assert_eq!(oneshot_hash, streamed_hash);
    assert_eq!(
        xxh64_checksum(b"", 0),
        0xEF46_DB37_51D8_E999_u64,
        "standard XXH64 empty seed=0 vector"
    );

    if let Ok(out_path) = std::env::var("IRON_HORIZON_GOLDEN_DIGEST_OUT") {
        let mut golden = DeterministicXxh64::new(CANONICAL_XXH64_SEED);
        golden.write_u64_le(oneshot_hash);
        golden.write_u32_le(framed_len);
        golden.update(&compressed[..framed_len as usize]);
        golden.write_i64_le(Fixed64::from_cm(-450).mul(cos_cdeg(3000)).raw);
        golden.write_i16_le(atan2_cm(540, -260));
        let digest = golden.finish();

        let raw_path = std::path::PathBuf::from(&out_path);
        let resolved_path = if raw_path.is_relative() {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(raw_path)
        } else {
            raw_path
        };
        if let Some(parent) = resolved_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(
            &resolved_path,
            format!("m01a_golden_xxh64=0x{digest:016x}\n"),
        )
        .expect("write golden xxh64 digest");
    }
}
