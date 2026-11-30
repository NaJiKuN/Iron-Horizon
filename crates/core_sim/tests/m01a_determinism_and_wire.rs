use core_sim::data::pure_int_json::{PureIntJsonErrorKind, PureIntJsonValue, parse_pure_int_json};
use core_sim::serialization::codec::DeterministicXxh64;
use core_sim::{
    CommandHeader, CommandOpcode, DecodedPlayerTurnBatch, Fixed64, LockstepCommandView,
    MAX_PLAYER_TURN_BYTES, MAX_PLAYER_TURN_COMMANDS, MAX_SELECTION_UNIT_IDS, WireProtocolError,
    Xoshiro256StarStar, angle_delta_cdeg, atan2_cdeg, atan2_cm, atan2_fixed64, cos_cdeg,
    cos_lut_index, decode_command_le, decode_player_turn_le, encode_command_le,
    encode_player_turn_le, normalize_cdeg, sin_cdeg, sin_lut_index,
};

#[test]
fn fixed64_fast_vs_portable_bit_identity() {
    // 1. Explicit division-by-zero & saturation contract
    assert_eq!(Fixed64::ZERO.div(Fixed64::ZERO), Fixed64::ZERO);
    assert_eq!(
        Fixed64::ZERO.div_portable_limbs(Fixed64::ZERO),
        Fixed64::ZERO
    );
    assert_eq!(Fixed64::ONE.div(Fixed64::ZERO), Fixed64::MAX);
    assert_eq!(Fixed64::NEG_ONE.div(Fixed64::ZERO), Fixed64::MIN);
    assert_eq!(Fixed64::from_raw(1).div(Fixed64::ZERO), Fixed64::MAX);
    assert_eq!(Fixed64::from_raw(-1).div(Fixed64::ZERO), Fixed64::MIN);

    // 2. Boundary cross-product verification
    let boundaries: [i64; 25] = [
        i64::MIN,
        i64::MIN + 1,
        i64::MIN + 2,
        -(1_i64 << 62),
        -(1_i64 << 48),
        -(1_i64 << 33),
        Fixed64::NEG_ONE.raw,
        Fixed64::NEG_ONE.raw + 1,
        -Fixed64::HALF.raw,
        -10_000,
        -2,
        -1,
        0,
        1,
        2,
        10_000,
        Fixed64::HALF.raw,
        Fixed64::ONE.raw - 1,
        Fixed64::ONE.raw,
        1_i64 << 33,
        1_i64 << 48,
        1_i64 << 62,
        i64::MAX - 2,
        i64::MAX - 1,
        i64::MAX,
    ];

    for &ra in &boundaries {
        for &rb in &boundaries {
            let a = Fixed64::from_raw(ra);
            let b = Fixed64::from_raw(rb);
            assert_eq!(
                a.mul(b),
                a.mul_portable_limbs(b),
                "mul mismatch for raw ({ra}, {rb})"
            );
            assert_eq!(
                a.div(b),
                a.div_portable_limbs(b),
                "div mismatch for raw ({ra}, {rb})"
            );
        }
    }

    // 3. 150,000+ deterministic PRNG fuzz pairs across full 64-bit dynamic range and Q32.32 scale
    let mut prng = Xoshiro256StarStar::from_seed(0x4952_4F4E_4D30_3141);
    let mut running_hash = DeterministicXxh64::canonical();

    for i in 0..150_000_u32 {
        let raw_a = match i % 4 {
            0 => prng.next_u64() as i64,
            1 => (prng.next_u64() as i64) >> 16,
            2 => (prng.next_u64() as i64) >> 28,
            _ => (prng.next_range_i32(-50_000, 50_000) as i64) << 20,
        };
        let raw_b = match (i / 4) % 4 {
            0 => prng.next_u64() as i64,
            1 => (prng.next_u64() as i64) >> 16,
            2 => (prng.next_u64() as i64) >> 28,
            _ => (prng.next_range_i32(-50_000, 50_000) as i64) << 20,
        };

        let a = Fixed64::from_raw(raw_a);
        let b = Fixed64::from_raw(raw_b);

        let prod_fast = a.mul(b);
        let prod_port = a.mul_portable_limbs(b);
        assert_eq!(
            prod_fast, prod_port,
            "mul mismatch at iter {i}: ({raw_a}, {raw_b})"
        );

        let quot_fast = a.div(b);
        let quot_port = a.div_portable_limbs(b);
        assert_eq!(
            quot_fast, quot_port,
            "div mismatch at iter {i}: ({raw_a}, {raw_b})"
        );

        let root = a.sqrt();
        if raw_a <= 0 {
            assert_eq!(root, Fixed64::ZERO);
        } else {
            let target_u128 = (raw_a as u128) << 32;
            let r_u128 = root.raw as u128;
            assert!(r_u128 * r_u128 <= target_u128, "sqrt overshot for {raw_a}");
            assert!(
                (r_u128 + 1) * (r_u128 + 1) > target_u128,
                "sqrt undershot for {raw_a}"
            );
        }

        running_hash.write_i64_le(prod_fast.raw);
        running_hash.write_i64_le(quot_fast.raw);
        running_hash.write_i64_le(root.raw);
    }

    // Exact unit conversions & perfect squares
    assert_eq!(Fixed64::from_meters(3).to_cm_trunc(), 300);
    assert_eq!(Fixed64::from_cm(300), Fixed64::from_meters(3));
    assert_eq!(Fixed64::from_bps(10_000), Fixed64::ONE);
    assert_eq!(Fixed64::from_bps(5_000), Fixed64::HALF);
    for m in [0_i32, 1, 2, 3, 9, 25, 100, 1024, 30_000] {
        let sq = Fixed64::from_meters(m).mul(Fixed64::from_meters(m));
        assert_eq!(sq.sqrt(), Fixed64::from_meters(m));
    }

    // 4. LutTrig & Canonical Angle Law: 0 cdeg = +X East, +9000 = +Y South, +18000 = -X West, -9000 = -Y North
    assert_eq!(cos_cdeg(0), Fixed64::ONE);
    assert_eq!(sin_cdeg(0), Fixed64::ZERO);
    assert_eq!(cos_cdeg(9000), Fixed64::ZERO);
    assert_eq!(sin_cdeg(9000), Fixed64::ONE);
    assert_eq!(cos_cdeg(18000), Fixed64::NEG_ONE);
    assert_eq!(sin_cdeg(18000), Fixed64::ZERO);
    assert_eq!(cos_cdeg(-18000), Fixed64::NEG_ONE);
    assert_eq!(sin_cdeg(-18000), Fixed64::ZERO);
    assert_eq!(cos_cdeg(-9000), Fixed64::ZERO);
    assert_eq!(sin_cdeg(-9000), Fixed64::NEG_ONE);
    assert_eq!(sin_lut_index(0), Fixed64::ZERO);
    assert_eq!(cos_lut_index(0), Fixed64::ONE);

    assert_eq!(normalize_cdeg(-18000), 18000);
    assert_eq!(normalize_cdeg(18000), 18000);
    assert_eq!(normalize_cdeg(18001), -17999);
    assert_eq!(angle_delta_cdeg(17900, -17900), 200);
    assert_eq!(angle_delta_cdeg(-17900, 17900), -200);

    assert_eq!(atan2_cdeg(i64::MIN, i64::MIN), -13500);
    assert_eq!(atan2_cm(0, 0), 0);
    assert_eq!(atan2_cm(0, 100), 0); // +X East
    assert_eq!(atan2_cm(100, 100), 4500); // +X +Y South-East
    assert_eq!(atan2_cm(100, 0), 9000); // +Y South (Refinery / Airfield runway)
    assert_eq!(atan2_cm(100, -100), 13500); // -X +Y South-West
    assert_eq!(atan2_cm(0, -100), 18000); // -X West (strictly +18000 in (-18000, +18000])
    assert_eq!(atan2_cm(-100, -100), -13500); // -X -Y North-West
    assert_eq!(atan2_cm(-100, 0), -9000); // -Y North
    assert_eq!(atan2_cm(-100, 100), -4500); // +X -Y North-East

    // Round-trip every 5 cdeg across (-18000, +18000] verifying unit circle identity and <= 1 cdeg atan2 error
    let mut cdeg = -17_995_i32;
    while cdeg <= 18_000 {
        let s = sin_cdeg(cdeg);
        let c = cos_cdeg(cdeg);
        let norm_sq = s.mul(s).saturating_add(c.mul(c));
        let unit_err = (norm_sq.raw - Fixed64::ONE.raw).abs();
        assert!(
            unit_err <= 4_096,
            "sin^2 + cos^2 drift {unit_err} at {cdeg} cdeg"
        );

        let recovered = atan2_fixed64(s, c);
        assert!(
            recovered > -18_000 && recovered <= 18_000,
            "atan2 out of (-18000, +18000]: {recovered}"
        );
        let delta = angle_delta_cdeg(cdeg as i16, recovered).abs();
        assert!(
            delta <= 1,
            "atan2 round-trip error {delta} cdeg at {cdeg} (got {recovered})"
        );
        running_hash.write_i16_le(recovered);
        cdeg += 5;
    }

    let math_digest = running_hash.finish();
    assert_ne!(math_digest, 0);
}

#[test]
fn pure_int_json_rejects_floats() {
    let float_inputs = [
        "1.5",
        "1e3",
        "1E3",
        "0.0",
        "-0.25",
        "10.0",
        "2.5e-4",
        "-99e+2",
        ".5",
        "{\"speed_mps\": 1.5}",
        "{\"damage_bps\": 1e3}",
        "{\"socket_cm\": [-200, 490.0, 0]}",
    ];

    for bad in float_inputs {
        let err = parse_pure_int_json(bad).expect_err(&format!("expected float rejection: {bad}"));
        assert_eq!(
            err.kind,
            PureIntJsonErrorKind::ForbiddenFloatToken,
            "unexpected error kind for {bad}: {err:?}"
        );
    }

    assert_eq!(
        parse_pure_int_json("01").unwrap_err().kind,
        PureIntJsonErrorKind::LeadingZeroInNumber
    );
    assert_eq!(
        parse_pure_int_json("9223372036854775808").unwrap_err().kind,
        PureIntJsonErrorKind::IntegerOverflow
    );
    assert_eq!(
        parse_pure_int_json("-9223372036854775809")
            .unwrap_err()
            .kind,
        PureIntJsonErrorKind::IntegerOverflow
    );
    assert_eq!(
        parse_pure_int_json("{\"a\": 1, \"a\": 2}")
            .unwrap_err()
            .kind,
        PureIntJsonErrorKind::DuplicateObjectKey
    );

    let valid_schema = r#"{
        "schema_version": 4,
        "tile_size_cm": 300,
        "elevation_step_cm": 300,
        "global_multiplier_clamp_bps": [2500, 22500],
        "refinery_bay_0_dock_cm": [-200, 250, 20],
        "active": true,
        "optional_note": null,
        "faction_id": "atc",
        "i64_bounds": [-9223372036854775808, 9223372036854775807]
    }"#;

    let parsed = parse_pure_int_json(valid_schema).expect("valid pure-int JSON must parse");
    assert_eq!(
        parsed.get_field("schema_version").and_then(|v| v.as_i32()),
        Some(4)
    );
    assert_eq!(
        parsed.get_field("tile_size_cm").and_then(|v| v.as_u32()),
        Some(300)
    );
    assert_eq!(
        parsed.get_field("active").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        parsed.get_field("optional_note"),
        Some(&PureIntJsonValue::Null)
    );
    assert_eq!(
        parsed.get_field("faction_id").and_then(|v| v.as_str()),
        Some("atc")
    );

    let dock = parsed
        .get_field("refinery_bay_0_dock_cm")
        .and_then(|v| v.as_array())
        .expect("dock array");
    assert_eq!(dock[0].as_i32(), Some(-200));
    assert_eq!(dock[1].as_i32(), Some(250));
    assert_eq!(dock[2].as_i32(), Some(20));

    let bounds = parsed
        .get_field("i64_bounds")
        .and_then(|v| v.as_array())
        .expect("bounds array");
    assert_eq!(bounds[0].as_i64(), Some(i64::MIN));
    assert_eq!(bounds[1].as_i64(), Some(i64::MAX));
}

#[test]
fn wire_command_round_trip() {
    assert_eq!(core::mem::size_of::<CommandHeader>(), 36);
    assert_eq!(MAX_PLAYER_TURN_COMMANDS, 16);
    assert_eq!(CommandOpcode::ALL.len(), 30);
    assert_eq!(CommandOpcode::PauseProduction as u8, 28);
    assert_eq!(CommandOpcode::UnlockGeneralPower as u8, 29);
    assert_eq!(CommandOpcode::from_u8(30), None);

    let mut max_selection = [0_u32; 200];
    for (idx, slot) in max_selection.iter_mut().enumerate() {
        *slot = 10_000 + (idx as u32) * 3;
    }

    for (raw_idx, &opcode) in CommandOpcode::ALL.iter().enumerate() {
        assert_eq!(CommandOpcode::from_u8(raw_idx as u8), Some(opcode));

        let ids_slice: &[u32] = if opcode == CommandOpcode::DrawFormation {
            &max_selection[..]
        } else if opcode == CommandOpcode::Move {
            &max_selection[..12]
        } else {
            &[]
        };

        let hdr = CommandHeader {
            turn_id: 420 + (raw_idx as u32),
            player_slot: (raw_idx % 8) as u8,
            opcode,
            flags: if opcode == CommandOpcode::PauseProduction {
                0b10
            } else {
                0b01
            },
            primary_id: 1_000 + (raw_idx as u32),
            target_entity_id: 2_000 + (raw_idx as u32),
            target_x_cm: -12_300 + (raw_idx as i32) * 100,
            target_y_cm: 45_600 - (raw_idx as i32) * 50,
            aux_x_cm: if opcode == CommandOpcode::DrawFormation {
                18_900
            } else {
                raw_idx as i32
            },
            aux_y_cm: if opcode == CommandOpcode::DrawFormation {
                -9_600
            } else {
                -(raw_idx as i32)
            },
            sel_count: ids_slice.len() as u16,
            reserved: 0,
        };

        let view = LockstepCommandView {
            hdr,
            unit_ids: ids_slice,
        };
        let mut wire_buf = [0_u8; 1024];
        let written = encode_command_le(&view, &mut wire_buf).expect("single command encode");
        assert_eq!(written, 36 + (ids_slice.len() as u32) * 4);

        let mut id_scratch = [0_u32; 200];
        let (decoded_view, consumed) =
            decode_command_le(&wire_buf[..written as usize], &mut id_scratch)
                .expect("single command decode");
        assert_eq!(consumed, written);
        assert_eq!(decoded_view, view);
    }

    let mut batch_cmds = [LockstepCommandView::default(); 16];
    let sample_ids: [u32; 4] = [101, 202, 303, 404];
    for (i, slot) in batch_cmds.iter_mut().enumerate() {
        let op = CommandOpcode::ALL[(i + 14) % 30];
        *slot = LockstepCommandView {
            hdr: CommandHeader {
                turn_id: 77,
                player_slot: 2,
                opcode: op,
                flags: i as u16,
                primary_id: 500 + (i as u32),
                target_entity_id: 900 + (i as u32),
                target_x_cm: (i as i32) * 300,
                target_y_cm: -(i as i32) * 300,
                aux_x_cm: 1200,
                aux_y_cm: 2400,
                sel_count: 4,
                reserved: 0,
            },
            unit_ids: &sample_ids,
        };
    }

    let mut turn_wire = [0_u8; MAX_PLAYER_TURN_BYTES as usize];
    let batch_bytes =
        encode_player_turn_le(77, 2, &batch_cmds, &mut turn_wire).expect("16-cmd batch encode");
    assert!(batch_bytes <= MAX_PLAYER_TURN_BYTES);

    let mut decoded_batch = DecodedPlayerTurnBatch::new();
    let count = decode_player_turn_le(&turn_wire[..batch_bytes as usize], &mut decoded_batch)
        .expect("16-cmd batch decode");
    assert_eq!(count as u32, MAX_PLAYER_TURN_COMMANDS);
    let mut out_views = [LockstepCommandView::default(); 16];
    let views_slice = decoded_batch.populate_views(&mut out_views);
    assert_eq!(views_slice, &batch_cmds[..]);

    let seventeen_cmds = [LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 88,
            player_slot: 1,
            opcode: CommandOpcode::Stop,
            ..CommandHeader::default()
        },
        unit_ids: &[],
    }; 17];
    let mut big_buf = [0_u8; 4096];
    assert_eq!(
        encode_player_turn_le(88, 1, &seventeen_cmds, &mut big_buf),
        Err(WireProtocolError::TooManyTurnCommands { count: 17 })
    );

    let mut forged_17_wire = turn_wire;
    forged_17_wire[3] = 17;
    assert_eq!(
        decode_player_turn_le(&forged_17_wire[..batch_bytes as usize], &mut decoded_batch),
        Err(WireProtocolError::TooManyTurnCommands { count: 17 })
    );

    let three_huge_cmds = [LockstepCommandView {
        hdr: CommandHeader {
            turn_id: 99,
            player_slot: 0,
            opcode: CommandOpcode::Move,
            sel_count: MAX_SELECTION_UNIT_IDS,
            ..CommandHeader::default()
        },
        unit_ids: &max_selection,
    }; 3];
    assert!(matches!(
        encode_player_turn_le(99, 0, &three_huge_cmds, &mut big_buf),
        Err(WireProtocolError::TurnBytesExceeded { byte_len: _ })
    ));
    assert_eq!(
        decode_player_turn_le(&big_buf[..2049], &mut decoded_batch),
        Err(WireProtocolError::TurnBytesExceeded { byte_len: 2049 })
    );

    let mut bad_hdr_bytes = CommandHeader::default().to_le_bytes();
    bad_hdr_bytes[32..34].copy_from_slice(&201_u16.to_le_bytes());
    assert_eq!(CommandHeader::from_le_bytes(&bad_hdr_bytes), None);
}
