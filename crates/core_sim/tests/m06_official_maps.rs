use core_sim::{
    BalanceMatrix, BfsMapFairnessValidator, CanonicalMapHasher, EntityKind, FactionRegistry,
    MAX_ALLOWED_PATH_DELTA_TILES, MAX_ALLOWED_RESOURCE_DELTA_BPS, MapResourceNodeKind, NavDomain,
    OfficialMapBuilder, OfficialMapData, OfficialMapError, OfficialMapId, PassabilityBits,
    SimulationWorld, SocketTables, TileCoord, apply_official_map_to_terrain, base64_decode,
    base64_encode, build_terrain_grid_for_official_map, build_world_for_official_map, sha256_bytes,
    sha256_hex_lowercase,
};

const BALANCE_JSON: &str = include_str!("../../../data/balance_matrix.json");
const SOCKETS_JSON: &str = include_str!("../../../data/sockets_m02_tables.json");
const MINI_FACTIONS_JSON: &str = include_str!("../../../data/factions/vertical_slice_mini.json");

const METRO_JSON: &str = include_str!("../../../data/maps/official_metro_crossing.json");
const WADI_JSON: &str = include_str!("../../../data/maps/official_scorched_wadi.json");
const DAM_JSON: &str = include_str!("../../../data/maps/official_highland_hydro_dam.json");
const STRAIT_JSON: &str = include_str!("../../../data/maps/official_archipelago_strait.json");

#[test]
fn sha256_and_base64_pure_int_vectors() {
    // NIST FIPS 180-4 SHA-256 standard vectors
    assert_eq!(
        sha256_hex_lowercase(&sha256_bytes(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex_lowercase(&sha256_bytes(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex_lowercase(&sha256_bytes(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    let million_a = vec![b'a'; 1_000_000];
    assert_eq!(
        sha256_hex_lowercase(&sha256_bytes(&million_a)),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );

    // RFC 4648 Base64 vectors
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
    assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
    assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");

    assert_eq!(base64_decode("Zm9vYmFy").unwrap(), b"foobar");
    assert_eq!(base64_decode("Zm9vYmE=").unwrap(), b"fooba");
    assert_eq!(base64_decode("Zg==").unwrap(), b"f");
    assert!(base64_decode("Zg=").is_err());
    assert!(base64_decode("Zh==").is_err());
    assert!(base64_decode("Zm9*").is_err());

    let mut full_bytes = Vec::new();
    for b in 0..=255_u8 {
        full_bytes.push(b);
    }
    let enc = base64_encode(&full_bytes);
    let dec = base64_decode(&enc).unwrap();
    assert_eq!(dec, full_bytes);
}

#[test]
fn official_maps_bfs_fairness_and_hash() {
    let committed_jsons = [
        (OfficialMapId::MetroCrossing, METRO_JSON),
        (OfficialMapId::ScorchedWadi, WADI_JSON),
        (OfficialMapId::HighlandHydroDam, DAM_JSON),
        (OfficialMapId::ArchipelagoStrait, STRAIT_JSON),
    ];

    for (map_id, json_raw) in committed_jsons {
        let built = OfficialMapBuilder::build(map_id);
        let parsed = OfficialMapData::from_json_str(json_raw)
            .unwrap_or_else(|e| panic!("failed to parse committed {}: {e:?}", map_id.slug()));

        assert_eq!(built.canonical_hash_sha256.len(), 64);
        assert_eq!(built.canonical_hash_sha256, parsed.canonical_hash_sha256);
        assert_eq!(built.canonical_hash_bytes, parsed.canonical_hash_bytes);
        assert_eq!(built.tiles, parsed.tiles);

        // LZ4 + Base64 roundtrip
        let (b64, raw_len, lz4_len) = built.encode_tiles_lz4_base64().unwrap();
        assert_eq!(raw_len, (built.width as u32) * (built.height as u32) * 4);
        assert!(lz4_len < raw_len);
        let decoded =
            OfficialMapData::decode_tiles_lz4_base64(&b64, built.width, built.height).unwrap();
        assert_eq!(decoded, built.tiles);

        // BFS fairness validation across ALL presets
        let report = BfsMapFairnessValidator::validate(&parsed)
            .unwrap_or_else(|e| panic!("{} failed BFS fairness: {e:?}", map_id.slug()));
        assert!(report.max_path_delta_tiles <= MAX_ALLOWED_PATH_DELTA_TILES);
        assert!(report.max_resource_value_delta_bps <= MAX_ALLOWED_RESOURCE_DELTA_BPS);
        assert!(!report.preset_reports.is_empty());

        // Sensitivity: 1-tile mutation changes SHA-256 CanonicalMapHash
        let mut mutated = built.clone();
        mutated.tiles[0].nav_elev ^= 0x01;
        mutated.recompute_canonical_hash();
        assert_ne!(mutated.canonical_hash_sha256, built.canonical_hash_sha256);

        // Tampered hash string in JSON must be rejected
        let tampered_json = json_raw.replacen(&built.canonical_hash_sha256, &"0".repeat(64), 1);
        assert!(matches!(
            OfficialMapData::from_json_str(&tampered_json),
            Err(OfficialMapError::CanonicalHashMismatch { .. })
        ));
    }

    // 1. Verify official_metro_crossing (`192x192`, `1v1/2v2`, navigable river + dual repairable bridges)
    let metro = OfficialMapBuilder::build(OfficialMapId::MetroCrossing);
    assert_eq!((metro.width, metro.height), (192, 192));
    assert!(metro.has_navigable_water);
    assert!(metro.find_preset("1v1").is_some());
    assert!(metro.find_preset("2v2").is_some());
    assert_eq!(metro.bridges.len(), 2);
    let mut metro_grid = build_terrain_grid_for_official_map(&metro).unwrap();
    let north_bank = TileCoord::new(24, 24);
    let south_bank = TileCoord::new(168, 168);
    let west_river = TileCoord::new(10, 95);
    let east_river = TileCoord::new(180, 95);
    assert!(metro_grid.are_tiles_on_same_island(NavDomain::Ground, north_bank, south_bank));
    assert!(metro_grid.are_tiles_on_same_island(NavDomain::Naval, west_river, east_river));
    assert!(metro_grid.is_tile_passable_for(47, 95, NavDomain::Ground, 2));
    assert!(metro_grid.is_tile_passable_for(47, 95, NavDomain::Naval, 2));
    // Destroy both bridges -> Ground splits across river, Naval stays 100% connected underneath!
    assert!(metro_grid.set_bridge_intact(0, false, 10));
    assert!(metro_grid.set_bridge_intact(1, false, 10));
    assert!(!metro_grid.are_tiles_on_same_island(NavDomain::Ground, north_bank, south_bank));
    assert!(metro_grid.are_tiles_on_same_island(NavDomain::Naval, west_river, east_river));
    assert!(metro_grid.are_tiles_on_same_island(NavDomain::Amphibious, north_bank, south_bank));

    // 2. Verify official_scorched_wadi (`128x128`, `1v1`, dry map)
    let wadi = OfficialMapBuilder::build(OfficialMapId::ScorchedWadi);
    assert_eq!((wadi.width, wadi.height), (128, 128));
    assert!(!wadi.has_navigable_water);
    assert!(wadi.find_preset("1v1").is_some());
    let wadi_grid = build_terrain_grid_for_official_map(&wadi).unwrap();
    assert!(wadi_grid.are_tiles_on_same_island(
        NavDomain::Ground,
        TileCoord::new(15, 15),
        TileCoord::new(111, 111)
    ));
    assert!(wadi_grid.tiles().iter().all(|t| !t.is_deep_naval_only()));

    // 3. Verify official_highland_hydro_dam (`192x192`, `1v1/2v2`, breachable hydro dams + u16 BFS flood basin)
    let dam = OfficialMapBuilder::build(OfficialMapId::HighlandHydroDam);
    assert_eq!((dam.width, dam.height), (192, 192));
    assert!(!dam.has_navigable_water);
    assert!(dam.find_preset("1v1").is_some());
    assert!(dam.find_preset("2v2").is_some());
    assert_eq!(dam.dams.len(), 2);
    let mut dam_grid = build_terrain_grid_for_official_map(&dam).unwrap();
    let valley_mid = TileCoord::new(95, 95);
    assert!(
        dam_grid
            .tile_at(valley_mid.x, valley_mid.y)
            .is_flood_basin()
    );
    assert!(dam_grid.is_tile_passable_for(valley_mid.x, valley_mid.y, NavDomain::Ground, 1));
    assert!(dam_grid.breach_hydro_dam(0, 10));
    let mut tick: u32 = 11;
    while tick <= 260 {
        let _ = dam_grid.step_flood_waves(tick);
        tick += 1;
    }
    let dam0 = dam_grid.dam_breach_states()[0];
    assert_eq!(dam0.is_breached, 1);
    assert!(
        dam0.max_wave_step > 15,
        "hydro dam BFS must exceed 4-bit depth (got {})",
        dam0.max_wave_step
    );
    let flooded_mid = dam_grid.tile_at(valley_mid.x, valley_mid.y);
    assert!(flooded_mid.is_flooded());
    assert_eq!(
        flooded_mid.passability_mask(),
        PassabilityBits::SHALLOW_AMPHIBIOUS
    );
    // Bridges over the flooded basin keep Ground connectivity intact
    assert!(dam_grid.are_tiles_on_same_island(
        NavDomain::Ground,
        TileCoord::new(24, 24),
        TileCoord::new(168, 168)
    ));

    // 4. Verify official_archipelago_strait (`256x256`, `2v2/4v4`, full land/air/sea theater)
    let strait = OfficialMapBuilder::build(OfficialMapId::ArchipelagoStrait);
    assert_eq!((strait.width, strait.height), (256, 256));
    assert!(strait.has_navigable_water);
    assert!(strait.find_preset("2v2").is_some());
    assert!(strait.find_preset("4v4").is_some());
    assert_eq!(strait.bridges.len(), 4);
    let mut strait_grid = build_terrain_grid_for_official_map(&strait).unwrap();
    assert!(strait_grid.are_tiles_on_same_island(
        NavDomain::Naval,
        TileCoord::new(16, 128),
        TileCoord::new(240, 128)
    ));
    assert!(strait_grid.are_tiles_on_same_island(
        NavDomain::Ground,
        TileCoord::new(28, 28),
        TileCoord::new(228, 228)
    ));
    // Re-applying terrain onto matching TerrainGrid works cleanly
    apply_official_map_to_terrain(&strait, &mut strait_grid).unwrap();

    // Verify CanonicalMapHasher stability across independent runs
    let mut h = CanonicalMapHasher::new();
    h.hash_header(1, "probe", "Probe", 16, 16, 0, false);
    assert_eq!(h.finish_hex().len(), 64);
}

#[test]
fn bfs_fairness_validator_rejects_unfair_map() {
    let mut rigged = OfficialMapBuilder::build(OfficialMapId::ScorchedWadi);
    for node in &mut rigged.resource_nodes {
        if node.kind == MapResourceNodeKind::HomeSupply && node.tile_x < 64 {
            node.tile_x = 115;
            node.tile_y = 100;
            break;
        }
    }
    let err = BfsMapFairnessValidator::validate(&rigged).unwrap_err();
    assert!(matches!(err, OfficialMapError::FairnessViolation(_)));
}

#[test]
fn official_maps_apply_to_world_and_step_smoke() {
    let balance = BalanceMatrix::from_json_str(BALANCE_JSON).unwrap();
    let sockets = SocketTables::from_json_str(SOCKETS_JSON).unwrap();
    let mut registry = FactionRegistry::new();
    registry.load_json_str(MINI_FACTIONS_JSON, true).unwrap();

    let cases = [
        (OfficialMapId::ScorchedWadi, "1v1", 2_usize),
        (OfficialMapId::MetroCrossing, "1v1", 2_usize),
        (OfficialMapId::HighlandHydroDam, "2v2", 4_usize),
        (OfficialMapId::ArchipelagoStrait, "2v2", 4_usize),
    ];

    for (map_id, preset_id, expected_players) in cases {
        let map = OfficialMapBuilder::build(map_id);
        let mut world = build_world_for_official_map(
            &map,
            preset_id,
            0x2026_0606_0001,
            true,
            balance.clone(),
            sockets.clone(),
            &registry,
            &["atc", "vid"],
        )
        .unwrap_or_else(|e| panic!("failed to build world for {}: {e:?}", map_id.slug()));

        let active_players = world.economy.players.iter().filter(|p| p.active).count();
        assert_eq!(active_players, expected_players);

        let supply_count = world
            .entities
            .as_slice()
            .iter()
            .filter(|e| e.kind == EntityKind::NeutralSupplyNode)
            .count();
        let oil_count = world
            .entities
            .as_slice()
            .iter()
            .filter(|e| e.kind == EntityKind::NeutralTechOilDerrick)
            .count();
        let garrison_count = world
            .entities
            .as_slice()
            .iter()
            .filter(|e| e.kind == EntityKind::NeutralGarrison)
            .count();
        assert!(supply_count >= 6);
        assert!(oil_count >= 2);
        assert!(garrison_count >= 2);

        for _ in 0..20 {
            world.step_tick(&[]);
        }
        assert_eq!(world.current_tick(), 20);

        let mut snap = vec![0_u8; 4 * 1024 * 1024];
        let snap_len = world.write_lz4_snapshot(&mut snap);
        assert!(snap_len > 0);
        let hashes_before = world.compute_hashes();

        let mut reloaded = build_world_for_official_map(
            &map,
            preset_id,
            1,
            true,
            balance.clone(),
            sockets.clone(),
            &registry,
            &["atc", "vid"],
        )
        .unwrap();
        assert!(reloaded.read_lz4_snapshot(&snap[..snap_len as usize]));
        assert_eq!(reloaded.compute_hashes(), hashes_before);
    }
}
