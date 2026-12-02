extends SceneTree

## Real GPU M09c 600-Entity 3-Faction + Naval + 3-Superweapon + 3-Bucket VFX + Protected <= 24ch Audio
## Stress Gate, AR+EN Localization Verification, Data-Driven 2D Codex (87 Units + 48 Structures + 7x8 Matrix),
## Vulkan Mobile <-> GLES3 Structural Parity, and IRON_HORIZON_SMOKE_FALSIFY=1 Harness.
##
## Run via:
##   1) Vulkan Mobile (Mesa lavapipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" godot --audio-driver Dummy --rendering-method mobile --path godot_client -s res://tests/run_vfx_audio_codex_test.gd
##   2) GLES3 Fallback + Structural Parity (Mesa llvmpipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" env LIBGL_ALWAYS_SOFTWARE=1 godot --audio-driver Dummy --rendering-driver opengl3 --rendering-method gl_compatibility --path godot_client -s res://tests/run_vfx_audio_codex_test.gd -- --require-backend-parity
##   3) Negative Falsification Probe (MUST exit != 0):
##      ! IRON_HORIZON_SMOKE_FALSIFY=1 xvfb-run -a -s "-screen 0 2400x1080x24" godot --audio-driver Dummy --rendering-method mobile --path godot_client -s res://tests/run_vfx_audio_codex_test.gd

const STRESS_MAP_W: int = 96
const STRESS_MAP_H: int = 96
const STRESS_SEED: int = 420903
const STRESS_COMBAT_TICKS: int = 12
const FOCUS_X_CM: int = 14400
const FOCUS_Y_CM: int = 13800
const REQUIRED_FRAMES: int = 64
const CODEX_PREVIEW_FRAMES: int = 6

const MAX_MID_DRAW_CALLS: int = 140
const MAX_MID_VRAM_BYTES: int = 256 * 1024 * 1024
const MAX_PIXEL_PACK_BYTES: int = 220 * 1024 * 1024
const MAX_AUDIO_PACK_BYTES: int = 260 * 1024 * 1024
const MAX_HUD_COVERAGE_RATIO: float = 0.28
const MAX_PARITY_MAE: float = 0.08
const MIN_PARITY_BLOCK_CORR: float = 0.92
const SAMPLE_GRID_COLS: int = 40
const SAMPLE_GRID_ROWS: int = 22

const SUPERWEAPON_CLIPS: PackedStringArray = [
	"solaris_orbital_lance",
	"tremor_siege_salvo",
	"eclipse_tectonic_swarm",
]

func _initialize() -> void:
	call_deferred("_run_m09c_stress_and_codex_gate")

func _fail(reason: String) -> void:
	printerr("[M09C_GATE_FAIL] " + reason)
	quit(1)

func _run_m09c_stress_and_codex_gate() -> void:
	var user_args := OS.get_cmdline_user_args()
	var require_parity := user_args.has("--require-backend-parity")
	var falsify_mode := OS.get_environment("IRON_HORIZON_SMOKE_FALSIFY") == "1"

	var render_method := RenderingServer.get_current_rendering_method()
	var backend_key := "vulkan_mobile"
	if render_method == "gl_compatibility":
		backend_key = "gles3"
	elif render_method != "mobile" and render_method != "forward_plus":
		_fail("Unsupported rendering method for real GPU gate: '%s'" % render_method)
		return

	var res_root := ProjectSettings.globalize_path("res://")
	var reports_dir := res_root.path_join("../target/smoke_reports").simplify_path()
	if DirAccess.make_dir_recursive_absolute(reports_dir) != OK:
		_fail("Failed to create smoke reports directory '%s'" % reports_dir)
		return

	# 1. Verify PAD packs (pixel_pack.pck <= 220 MiB, audio_pack.pck <= 260 MiB) & Superweapon manifest bounds
	var pad_pixel_dir := res_root.path_join("android/build/pad_pixel_pack/src/main/assets").simplify_path()
	var pad_audio_dir := res_root.path_join("android/build/pad_audio_pack/src/main/assets").simplify_path()
	var pixel_pck_path := pad_pixel_dir.path_join("pixel_pack.pck")
	var audio_pck_path := pad_audio_dir.path_join("audio_pack.pck")
	var pixel_pck_bytes := _file_byte_len(pixel_pck_path)
	var audio_pck_bytes := _file_byte_len(audio_pck_path)
	if pixel_pck_bytes <= 0 or pixel_pck_bytes > MAX_PIXEL_PACK_BYTES:
		_fail("pixel_pack.pck size %d outside (0..=%d]" % [pixel_pck_bytes, MAX_PIXEL_PACK_BYTES])
		return
	if audio_pck_bytes <= 0 or audio_pck_bytes > MAX_AUDIO_PACK_BYTES:
		_fail("audio_pack.pck size %d outside (0..=%d]" % [audio_pck_bytes, MAX_AUDIO_PACK_BYTES])
		return

	var manifest_path := res_root.path_join("../data/asset_manifest.json").simplify_path()
	var manifest_json = JSON.parse_string(FileAccess.get_file_as_string(manifest_path))
	if typeof(manifest_json) != TYPE_DICTIONARY:
		_fail("Failed parsing data/asset_manifest.json")
		return
	var vfx_clips: Dictionary = (manifest_json as Dictionary).get("vfx_clips", {})
	for sw_clip in SUPERWEAPON_CLIPS:
		if not vfx_clips.has(sw_clip):
			_fail("Missing superweapon clip '%s' in data/asset_manifest.json" % sw_clip)
			return
		var fsz: Array = (vfx_clips[sw_clip] as Dictionary).get("frame_size_px", [])
		if fsz.size() != 2 or int(fsz[0]) <= 0 or int(fsz[0]) > 192 or int(fsz[1]) <= 0 or int(fsz[1]) > 192:
			_fail("Superweapon clip '%s' exceeds <= 192x192 px cap: %s" % [sw_clip, str(fsz)])
			return

	# 2. Boot 600-Entity 3-Faction + Naval Combat Stress Showcase with 10/10 Atlases & PAD Packs
	var vp := root.get_viewport()
	vp.size = Vector2i(2400, 1080)
	RenderingServer.viewport_set_update_mode(root.get_viewport_rid(), RenderingServer.VIEWPORT_UPDATE_ALWAYS)

	var scene_res := load("res://scenes/main_match.tscn") as PackedScene
	if scene_res == null:
		_fail("Failed loading res://scenes/main_match.tscn")
		return

	var match_root := scene_res.instantiate() as IronHorizonMainMatch
	match_root.auto_boot_on_ready = false
	root.add_child(match_root)

	var platform := match_root.platform_services
	var bridge := match_root.sim_bridge
	var mixer := match_root.protected_audio_mixer
	var cam := match_root.camera_rig
	var fsm := match_root.touch_fsm
	var hud := match_root.hud_layer
	if platform == null or bridge == null or mixer == null or cam == null or fsm == null or hud == null:
		_fail("Missing core nodes on main_match.tscn")
		return
	if bridge.has_method("dump_dev_frame_inspection_json"):
		_fail("FORBIDDEN: default = [] libsim_bridge_gdext.so leaked dump_dev_frame_inspection_json!")
		return

	var pack_status := platform.mount_external_packs(PackedStringArray([pad_pixel_dir, pad_audio_dir]))
	if str(pack_status.get("pixel_pack", "")) != "mounted" or str(pack_status.get("audio_pack", "")) != "mounted":
		_fail("Failed mounting external PAD packs: %s" % str(pack_status))
		return

	if not match_root.boot_600_combat_stress_showcase(STRESS_MAP_W, STRESS_MAP_H, STRESS_SEED):
		_fail("boot_600_combat_stress_showcase failed")
		return

	bridge.call("set_auto_step_enabled", false)
	cam.configure_map_bounds(STRESS_MAP_W, STRESS_MAP_H, Vector2i(FOCUS_X_CM, FOCUS_Y_CM))
	cam.set_quantized_zoom_preset(1, true)
	match_root._sync_camera_culling_to_bridge()

	var loaded_atlases := int(bridge.call("loaded_atlas_count"))
	var live_boot := int(bridge.call("live_entity_count"))
	var vis_boot := int(bridge.call("visible_entity_count"))
	if loaded_atlases != 10:
		_fail("Expected 10/10 entity atlases loaded in 3-faction naval stress showcase, got %d" % loaded_atlases)
		return
	if live_boot < 600 or vis_boot < 600:
		_fail("Expected >= 600 live & visible entities at boot, got live=%d visible=%d" % [live_boot, vis_boot])
		return

	var banned_node := _find_forbidden_vfx_node(match_root)
	if not banned_node.is_empty():
		_fail("Found forbidden Node2D/2D VFX node in scene tree: %s" % banned_node)
		return

	# Step deterministic combat ticks so units/ships engage, fire projectiles, and emit VFX/Audio events
	bridge.call("step_simulation_ticks", STRESS_COMBAT_TICKS)
	var live_after := int(bridge.call("live_entity_count"))
	var vis_after := int(bridge.call("visible_entity_count"))
	if live_after < 600 or vis_after < 600:
		_fail("Expected >= 600 live & visible entities after %d combat ticks, got live=%d visible=%d" % [
			STRESS_COMBAT_TICKS, live_after, vis_after
		])
		return

	# Verify live EN/AR i18n HUD binding + selected entity localized name
	var mbt_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_vanguard_mbt"))
	if mbt_id <= 0:
		_fail("Expected owned atc_vanguard_mbt for HUD i18n inspection check")
		return
	fsm.set_selection_explicit(PackedInt32Array([mbt_id]), mbt_id)
	hud.set_language_rtl(false)
	hud._refresh_telemetry_and_ui(false)
	var cdx_btn := hud.get_hud_control_for_highlight("btn_codex") as Button
	if cdx_btn == null or cdx_btn.text != "CDX":
		_fail("Missing or mislabeled EN btn_codex (expected 'CDX', got '%s')" % (cdx_btn.text if cdx_btn != null else "null"))
		return
	var en_i18n_raw := str(bridge.call("get_embedded_data_json", "data/i18n/en.json"))
	var ar_i18n_raw := str(bridge.call("get_embedded_data_json", "data/i18n/ar.json"))
	var en_i18n = JSON.parse_string(en_i18n_raw)
	var ar_i18n = JSON.parse_string(ar_i18n_raw)
	if typeof(en_i18n) != TYPE_DICTIONARY or typeof(ar_i18n) != TYPE_DICTIONARY:
		_fail("IronHorizonSimBridge.get_embedded_data_json failed for data/i18n/{en,ar}.json")
		return
	var expected_en_mbt := str((((en_i18n as Dictionary).get("entities", {}) as Dictionary).get("atc_vanguard_mbt", {}) as Dictionary).get("name", ""))
	var expected_ar_mbt := str((((ar_i18n as Dictionary).get("entities", {}) as Dictionary).get("atc_vanguard_mbt", {}) as Dictionary).get("name", ""))
	if expected_en_mbt.is_empty() or not hud._lbl_selected.text.contains(expected_en_mbt):
		_fail("HUD selected entity label missing EN i18n name '%s': got '%s'" % [expected_en_mbt, hud._lbl_selected.text])
		return
	hud.set_language_rtl(true)
	hud._refresh_telemetry_and_ui(false)
	if cdx_btn.text != "موسوعة":
		_fail("Arabic btn_codex expected 'موسوعة', got '%s'" % cdx_btn.text)
		return
	if expected_ar_mbt.is_empty() or not hud._lbl_selected.text.contains(expected_ar_mbt):
		_fail("HUD selected entity label missing AR i18n name '%s': got '%s'" % [expected_ar_mbt, hud._lbl_selected.text])
		return
	hud.set_language_rtl(false)
	hud._refresh_telemetry_and_ui(false)

	# 3. Verify 3-Bucket VFX Pools (512/512/128), 3 Superweapons, and Thermal/Zoom/Clarity Immunity
	var mmi_add := _find_mmi_by_name(match_root, "vfx_additive_512")
	var mmi_cos := _find_mmi_by_name(match_root, "vfx_alpha_cosmetic_512")
	var mmi_pz := _find_mmi_by_name(match_root, "vfx_persistent_zones_128")
	for entry in [
		["vfx_additive_512", mmi_add, 512],
		["vfx_alpha_cosmetic_512", mmi_cos, 512],
		["vfx_persistent_zones_128", mmi_pz, 128],
	]:
		var node_mmi: MultiMeshInstance3D = entry[1]
		if node_mmi == null or node_mmi.multimesh == null or node_mmi.multimesh.instance_count != int(entry[2]):
			_fail("Invalid 3-bucket VFX MultiMesh pool '%s'" % str(entry[0]))
			return

	bridge.set_process(false)
	bridge.call("set_night_combat_mode", true)
	bridge.call("emit_test_vfx_showcase", FOCUS_X_CM, FOCUS_Y_CM, 4)
	bridge.call("spawn_test_hazmat_zone", FOCUS_X_CM - 450, FOCUS_Y_CM + 300, true, 20.0)

	var vfx_t0: Dictionary = bridge.call("get_vfx_telemetry_dictionary")
	if not bool(vfx_t0.get("vfx_atlas_loaded", false)) or int(vfx_t0.get("superweapon_spectacles_triggered", 0)) < 3:
		_fail("VFX atlas or 3 Superweapons inactive in stress gate: %s" % str(vfx_t0))
		return
	var base_cos_vis := mmi_cos.multimesh.visible_instance_count
	var base_pz_vis := mmi_pz.multimesh.visible_instance_count
	if base_cos_vis <= 0 or base_pz_vis <= 0 or mmi_add.multimesh.visible_instance_count <= 0:
		_fail("3-bucket VFX pools not active after superweapons: add=%d cos=%d pz=%d" % [
			mmi_add.multimesh.visible_instance_count, base_cos_vis, base_pz_vis
		])
		return

	# Thermal Tier 0 -> 3 -> 0: Persistent Tactical Zones stay 100% immune while Alpha Cosmetic culls to 0
	bridge.call("set_thermal_governor_tier", 3)
	if mmi_cos.multimesh.visible_instance_count != 0 or mmi_pz.multimesh.visible_instance_count != base_pz_vis:
		_fail("Thermal Tier 3 immunity failed (cos=%d expected 0, pz=%d expected %d)" % [
			mmi_cos.multimesh.visible_instance_count, mmi_pz.multimesh.visible_instance_count, base_pz_vis
		])
		return
	bridge.call("set_thermal_governor_tier", 0)

	# Strategic Zoom (z3) + Clarity Mode immunity check
	cam.set_quantized_zoom_preset(3, true)
	cam._process(0.05)
	if mmi_cos.multimesh.visible_instance_count != 0 or mmi_pz.multimesh.visible_instance_count != base_pz_vis:
		_fail("Strategic Zoom violated Persistent Zone immunity")
		return
	cam.set_quantized_zoom_preset(1, true)
	cam._process(0.05)
	hud.set_competitive_clarity_mode(true)
	if mmi_cos.multimesh.visible_instance_count != 0 or mmi_pz.multimesh.visible_instance_count != base_pz_vis:
		_fail("Competitive Clarity Mode violated Persistent Zone immunity")
		return
	hud.set_competitive_clarity_mode(false)

	# 4. Protected <= 24ch Audio Stress Verification
	var bus_check := mixer.verify_bus_topology()
	if not bool(bus_check.get("ok", false)):
		_fail("AudioServer Protected <=24ch topology failed: %s" % str(bus_check))
		return
	var idx_combat := AudioServer.get_bus_index(&"Combat_SFX")
	var idx_near := AudioServer.get_bus_index(&"Combat_Near")
	var idx_far := AudioServer.get_bus_index(&"Combat_Far")
	if idx_combat < 0 or String(AudioServer.get_bus_send(idx_near)) != "Combat_SFX" or String(AudioServer.get_bus_send(idx_far)) != "Combat_SFX" or String(AudioServer.get_bus_send(idx_combat)) != "Master":
		_fail("Invalid Protected Audio bus send chain")
		return
	var has_fast_comp := false
	for ei in range(AudioServer.get_bus_effect_count(idx_combat)):
		var fx := AudioServer.get_bus_effect(idx_combat, ei)
		if fx is AudioEffectCompressor:
			var comp := fx as AudioEffectCompressor
			if comp.attack_us <= 500.0 and comp.ratio >= 4.0:
				has_fast_comp = true
	if not has_fast_comp:
		_fail("Combat_SFX missing fast-attack AudioEffectCompressor upstream of ducking & Master")
		return

	mixer.reset_telemetry_and_pools()
	mixer.set_camera_focus_cm(FOCUS_X_CM, FOCUS_Y_CM)
	mixer.set_competitive_clarity_mode(false)
	mixer.set_mute_taunts(false)
	mixer.set_online_pvp(false)
	mixer.set_strategic_zoom(false)
	var flood: Array = []
	for k in range(100):
		var bus_k := 4 if k < 8 else (5 if k < 14 else 1)
		var cue_k := (100 + k) if k < 8 else (20 if k < 14 else ((k % 4) + 1))
		var chunk_idx := 0 if k < 32 else (k - 31)
		flood.append({
			"cue_id": cue_k,
			"bus_id": bus_k,
			"priority": 64 + (k % 16),
			"x_cm": FOCUS_X_CM + (chunk_idx % 8) * 5000,
			"y_cm": FOCUS_Y_CM + int(chunk_idx / 8) * 5000,
			"source_entity_id": 1000 + k,
			"is_visible": true,
		})
	mixer.process_sim_audio_events(flood, bridge, 100.0)
	var t_flood: Dictionary = mixer.get_mixer_telemetry()
	if int(t_flood.get("peak_active_tac_com", 99)) > 4 or int(t_flood.get("peak_active_barks", 99)) > 2 or int(t_flood.get("peak_active_combat_sfx", 99)) > 18 or int(t_flood.get("peak_total_active_protected_channels", 99)) > 24:
		_fail("Protected <=24ch channel cap violated: %s" % str(t_flood))
		return

	mixer.reset_telemetry_and_pools()
	var fow_res: Dictionary = mixer.process_sim_audio_events([
		{"cue_id": 1, "bus_id": 1, "priority": 80, "x_cm": 150, "y_cm": 150, "source_entity_id": 2001, "is_enemy": true},
		{"cue_id": 90, "bus_id": 3, "priority": 255, "x_cm": 150, "y_cm": 150, "source_entity_id": 2002, "is_enemy": true},
	], bridge, 200.0)
	if int(fow_res.get("fow_dropped", 0)) != 1 or int(fow_res.get("played", 0)) != 1:
		_fail("FoW Audio Gate failed: %s" % str(fow_res))
		return

	mixer.reset_telemetry_and_pools()
	mixer.process_sim_audio_events([
		{"cue_id": 8, "bus_id": 1, "priority": 90, "x_cm": FOCUS_X_CM, "y_cm": FOCUS_Y_CM, "source_entity_id": 3001, "is_visible": true, "is_ciws": true},
		{"cue_id": 8, "bus_id": 1, "priority": 90, "x_cm": FOCUS_X_CM + 300, "y_cm": FOCUS_Y_CM, "source_entity_id": 3002, "is_visible": true, "is_ciws": true},
		{"cue_id": 8, "bus_id": 1, "priority": 90, "x_cm": FOCUS_X_CM + 600, "y_cm": FOCUS_Y_CM, "source_entity_id": 3003, "is_visible": true, "is_ciws": true},
	], bridge, 300.0)
	mixer.advance_time(0.15)
	var t_ciws: Dictionary = mixer.get_mixer_telemetry()
	if int(t_ciws.get("ciws_cap_dropped_count", 0)) != 1 or int(t_ciws.get("ciws_spindown_count", 0)) < 2:
		_fail("100ms Lease CIWS cap/spin-down failed: %s" % str(t_ciws))
		return

	if not mixer.trigger_vacuum_duck(400.0) or float(mixer.get_mixer_telemetry().get("combat_sfx_bus_db", 0.0)) > -9.9:
		_fail("0.15s Vacuum Duck failed")
		return
	mixer.advance_time(0.20)
	mixer.set_online_pvp(true)
	if mixer.trigger_sub_commander_taunt("atc_vance_air_drone", "FirstBlood", 450.0) or not mixer.trigger_sub_commander_taunt("atc_vance_air_drone", "Intro", 450.1):
		_fail("Online PvP taunt rationing failed")
		return

	# 5. Lock Deterministic State, Render >= 64 Real GPU Frames, Verify Draw Calls/VRAM/ROIs/Parity
	var steady_hud_cov := hud.measure_hud_coverage_ratio()
	if steady_hud_cov > MAX_HUD_COVERAGE_RATIO or hud.is_codex_open():
		_fail("Steady-state HUD coverage %.3f > %.2f or Codex unexpectedly open" % [steady_hud_cov, MAX_HUD_COVERAGE_RATIO])
		return

	platform.set_process(false)
	platform.reset_thermal_governor_state()
	bridge.set_process(false)
	bridge.call("set_thermal_governor_tier", 0)
	bridge.call("set_night_combat_mode", true)
	bridge.call("emit_test_vfx_showcase", FOCUS_X_CM, FOCUS_Y_CM, 4)
	bridge.call("spawn_test_hazmat_zone", FOCUS_X_CM - 450, FOCUS_Y_CM + 300, true, 20.0)

	var draws_peak := 0
	var vram_peak := 0
	for _f in range(REQUIRED_FRAMES):
		await RenderingServer.frame_post_draw
		var dc := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME))
		var vram := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_VIDEO_MEM_USED))
		draws_peak = maxi(draws_peak, dc)
		vram_peak = maxi(vram_peak, vram)

	if draws_peak <= 0 or draws_peak > MAX_MID_DRAW_CALLS:
		_fail("600-unit Stress Draw Calls gate failed: peak=%d (required 1..=%d)" % [draws_peak, MAX_MID_DRAW_CALLS])
		return
	if vram_peak <= 0 or vram_peak >= MAX_MID_VRAM_BYTES:
		_fail("600-unit Stress VRAM gate failed: peak=%.2f MiB (limit < 256 MiB)" % [float(vram_peak) / (1024.0 * 1024.0)])
		return

	var stress_img := vp.get_texture().get_image()
	if stress_img == null or stress_img.is_empty():
		_fail("600-unit Stress viewport capture returned null/empty Image")
		return
	stress_img.convert(Image.FORMAT_RGBA8)
	if falsify_mode:
		stress_img.fill(Color(0.0, 0.0, 0.0, 1.0))

	var img_w := stress_img.get_width()
	var img_h := stress_img.get_height()
	var stress_sha256 := _sha256_hex(stress_img.get_data())

	var roi_hud := _analyze_roi(stress_img, Rect2i(0, 0, img_w, 60))
	var roi_units := _analyze_roi(stress_img, Rect2i(int(img_w * 0.25), int(img_h * 0.22), int(img_w * 0.50), int(img_h * 0.50)))
	var roi_terrain := _analyze_roi(stress_img, Rect2i(int(img_w * 0.20), int(img_h * 0.14), int(img_w * 0.62), int(img_h * 0.62)))
	for roi_name in ["terrain", "units", "hud"]:
		var r: Dictionary = roi_terrain if roi_name == "terrain" else (roi_units if roi_name == "units" else roi_hud)
		if float(r["mean_luma"]) <= 0.02 or float(r["stddev_luma"]) <= 0.01 or int(r["unique_colors"]) < 6:
			_fail("Stress ROI '%s' failed non-black/non-monotone gate: %s" % [roi_name, str(r)])
			return

	var stress_png_path := reports_dir.path_join("%s_m09c_stress_frame.png" % backend_key)
	if stress_img.save_png(stress_png_path) != OK:
		_fail("Failed saving stress PNG '%s'" % stress_png_path)
		return

	var sub_hashes: Dictionary = bridge.call("get_split_sub_hashes_hex")
	if str(sub_hashes.get("world", "")).length() != 18:
		_fail("SplitSubHashes hex format invalid: %s" % str(sub_hashes))
		return

	var parity_report := {}
	if require_parity:
		var ref_json_path := reports_dir.path_join("vulkan_mobile_m09c_stress_receipt.json")
		var ref_png_path := reports_dir.path_join("vulkan_mobile_m09c_stress_frame.png")
		if not FileAccess.file_exists(ref_json_path) or not FileAccess.file_exists(ref_png_path):
			_fail("--require-backend-parity set, but missing vulkan_mobile_m09c_stress receipt/PNG")
			return
		var ref_parsed = JSON.parse_string(FileAccess.get_file_as_string(ref_json_path))
		if typeof(ref_parsed) != TYPE_DICTIONARY:
			_fail("Failed parsing vulkan_mobile_m09c_stress_receipt.json")
			return
		var ref_receipt: Dictionary = ref_parsed
		var ref_hashes: Dictionary = ref_receipt.get("split_sub_hashes", {})
		for hk in sub_hashes.keys():
			if str(ref_hashes.get(hk, "")) != str(sub_hashes[hk]):
				_fail("M09c Stress SplitSubHashes mismatch on '%s': %s vs %s" % [
					str(hk), str(ref_hashes.get(hk, "")), str(sub_hashes[hk])
				])
				return
		var ref_img := Image.new()
		if ref_img.load(ref_png_path) != OK:
			_fail("Failed loading reference stress PNG '%s'" % ref_png_path)
			return
		ref_img.convert(Image.FORMAT_RGBA8)
		parity_report = _compute_visual_parity(ref_img, stress_img)
		if float(parity_report["mae"]) > MAX_PARITY_MAE or float(parity_report["block_8x8_corr"]) < MIN_PARITY_BLOCK_CORR:
			_fail("M09c Vulkan Mobile <-> GLES3 stress visual parity FAILED: %s" % str(parity_report))
			return

	# 6. Data-Driven 2D Codex Gate (87 Units + 48 Structures + 7x8 Counter Matrix in EN LTR & AR RTL)
	hud.open_codex("units")
	if not hud.is_codex_open():
		_fail("hud.open_codex() failed to open Codex2D")
		return
	var codex := hud.get_codex_controller()
	if codex == null:
		_fail("hud.get_codex_controller() returned null")
		return

	var codex_report: Dictionary = codex.verify_all_entries_both_locales()
	if not bool(codex_report.get("ok", false)) or int(codex_report.get("verified_units", 0)) != 87 or int(codex_report.get("verified_structures", 0)) != 48 or int(codex_report.get("verified_matrix_cells", 0)) != 56 or not (codex_report.get("errors", []) as Array).is_empty():
		_fail("Codex exhaustive EN+AR verification failed: %s" % str(codex_report))
		return

	# Capture EN (LTR) Codex Screenshot
	hud.set_language_rtl(false)
	codex.switch_tab("units")
	codex.select_entity("atc_vanguard_mbt")
	for _ce in range(CODEX_PREVIEW_FRAMES):
		await RenderingServer.frame_post_draw
	var codex_en_img := vp.get_texture().get_image()
	codex_en_img.convert(Image.FORMAT_RGBA8)
	var codex_en_stats := _analyze_frame_stats(codex_en_img)
	if float(codex_en_stats["contrast"]) < 0.08 or int(codex_en_stats["distinct_buckets"]) < 10:
		_fail("Codex EN screenshot black/monotone: %s" % str(codex_en_stats))
		return
	var codex_en_png := reports_dir.path_join("%s_m09c_codex_en.png" % backend_key)
	if codex_en_img.save_png(codex_en_png) != OK:
		_fail("Failed saving Codex EN PNG '%s'" % codex_en_png)
		return

	# Capture AR (RTL) Codex Screenshot
	hud.set_language_rtl(true)
	codex.switch_tab("structures")
	codex.select_entity("vid_command_hq")
	for _ca in range(CODEX_PREVIEW_FRAMES):
		await RenderingServer.frame_post_draw
	var codex_ar_img := vp.get_texture().get_image()
	codex_ar_img.convert(Image.FORMAT_RGBA8)
	var codex_ar_stats := _analyze_frame_stats(codex_ar_img)
	if float(codex_ar_stats["contrast"]) < 0.08 or int(codex_ar_stats["distinct_buckets"]) < 10:
		_fail("Codex AR screenshot black/monotone: %s" % str(codex_ar_stats))
		return
	var codex_ar_png := reports_dir.path_join("%s_m09c_codex_ar.png" % backend_key)
	if codex_ar_img.save_png(codex_ar_png) != OK:
		_fail("Failed saving Codex AR PNG '%s'" % codex_ar_png)
		return

	codex.switch_tab("matrix")
	await RenderingServer.frame_post_draw

	hud.set_language_rtl(false)
	hud.close_codex()
	if hud.is_codex_open():
		_fail("hud.close_codex() failed to close Codex2D")
		return
	var post_codex_cov := hud.measure_hud_coverage_ratio()
	if post_codex_cov > MAX_HUD_COVERAGE_RATIO:
		_fail("Post-Codex HUD coverage %.3f > %.2f" % [post_codex_cov, MAX_HUD_COVERAGE_RATIO])
		return

	var receipt := {
		"backend": backend_key,
		"rendering_method": render_method,
		"seed": STRESS_SEED,
		"sim_tick": int(bridge.call("current_tick")),
		"frames_rendered": REQUIRED_FRAMES,
		"viewport_size": [img_w, img_h],
		"image_format": "FORMAT_RGBA8",
		"image_sha256": stress_sha256,
		"loaded_atlas_count": loaded_atlases,
		"live_entity_count_boot": live_boot,
		"visible_entity_count_boot": vis_boot,
		"live_entity_count": live_after,
		"visible_entity_count": vis_after,
		"pixel_pack_bytes": pixel_pck_bytes,
		"audio_pack_bytes": audio_pck_bytes,
		"draw_calls_peak": draws_peak,
		"vram_bytes_peak": vram_peak,
		"vram_mib_peak": snappedf(float(vram_peak) / (1024.0 * 1024.0), 0.01),
		"hud_coverage_ratio": snappedf(steady_hud_cov, 0.001),
		"codex_report": {
			"ok": bool(codex_report.get("ok", false)),
			"verified_units": int(codex_report.get("verified_units", 0)),
			"verified_structures": int(codex_report.get("verified_structures", 0)),
			"verified_matrix_cells": int(codex_report.get("verified_matrix_cells", 0)),
		},
		"rois": {
			"terrain": roi_terrain,
			"units": roi_units,
			"hud": roi_hud,
		},
		"parity": parity_report,
		"stress_png_path": stress_png_path,
		"codex_en_png_path": codex_en_png,
		"codex_ar_png_path": codex_ar_png,
		"split_sub_hashes": sub_hashes,
	}
	var receipt_path := reports_dir.path_join("%s_m09c_stress_receipt.json" % backend_key)
	var fh := FileAccess.open(receipt_path, FileAccess.WRITE)
	if fh == null:
		_fail("Failed writing receipt '%s'" % receipt_path)
		return
	fh.store_string(JSON.stringify(receipt, "  "))
	fh.close()

	print("[M09C_GATE_PASS] backend=%s live=%d vis=%d dc_peak=%d vram_mib=%.2f hud_cov=%.3f codex=%d/%d/%d parity=%s" % [
		backend_key,
		live_after,
		vis_after,
		draws_peak,
		float(vram_peak) / (1024.0 * 1024.0),
		steady_hud_cov,
		int(codex_report.get("verified_units", 0)),
		int(codex_report.get("verified_structures", 0)),
		int(codex_report.get("verified_matrix_cells", 0)),
		str(parity_report),
	])

	mixer.shutdown_audio()
	match_root.queue_free()
	await process_frame
	await process_frame
	quit(0)

static func _file_byte_len(path: String) -> int:
	if not FileAccess.file_exists(path):
		return -1
	var fh := FileAccess.open(path, FileAccess.READ)
	if fh == null:
		return -1
	var n := fh.get_length()
	fh.close()
	return n

static func _sha256_hex(data: PackedByteArray) -> String:
	var ctx := HashingContext.new()
	ctx.start(HashingContext.HASH_SHA256)
	ctx.update(data)
	return ctx.finish().hex_encode()

static func _find_forbidden_vfx_node(node: Node) -> String:
	var cls := node.get_class()
	var nname := node.name
	var pfx_token := "Pixel" + "Fx"
	if cls.contains(pfx_token) or nname.contains(pfx_token):
		return "%s (%s)" % [nname, cls]
	if node is Node2D:
		return "%s (Node2D)" % nname
	for child in node.get_children():
		var found := _find_forbidden_vfx_node(child)
		if not found.is_empty():
			return found
	return ""

static func _find_mmi_by_name(node: Node, target_name: String) -> MultiMeshInstance3D:
	if node is MultiMeshInstance3D and node.name == target_name:
		return node as MultiMeshInstance3D
	for child in node.get_children():
		var found := _find_mmi_by_name(child, target_name)
		if found != null:
			return found
	return null

static func _analyze_roi(img: Image, rect: Rect2i) -> Dictionary:
	var x0 := clampi(rect.position.x, 0, img.get_width() - 1)
	var y0 := clampi(rect.position.y, 0, img.get_height() - 1)
	var x1 := clampi(rect.position.x + rect.size.x, x0 + 1, img.get_width())
	var y1 := clampi(rect.position.y + rect.size.y, y0 + 1, img.get_height())
	var step := 4
	var count := 0
	var sum_luma := 0.0
	var sum_sq := 0.0
	var palette := {}
	var y := y0
	while y < y1:
		var x := x0
		while x < x1:
			var c := img.get_pixel(x, y)
			var luma := 0.299 * c.r + 0.587 * c.g + 0.114 * c.b
			sum_luma += luma
			sum_sq += luma * luma
			count += 1
			var qkey := (int(c.r * 15.0) << 8) | (int(c.g * 15.0) << 4) | int(c.b * 15.0)
			palette[qkey] = true
			x += step
		y += step
	var mean := sum_luma / maxf(1.0, float(count))
	var variance := maxf(0.0, (sum_sq / maxf(1.0, float(count))) - mean * mean)
	return {
		"samples": count,
		"mean_luma": snappedf(mean, 0.0001),
		"stddev_luma": snappedf(sqrt(variance), 0.0001),
		"unique_colors": palette.size(),
	}

func _analyze_frame_stats(img: Image) -> Dictionary:
	var w := img.get_width()
	var h := img.get_height()
	var min_luma := 1.0
	var max_luma := 0.0
	var sum_luma := 0.0
	var buckets: Dictionary = {}
	var total := SAMPLE_GRID_COLS * SAMPLE_GRID_ROWS
	for gy in range(SAMPLE_GRID_ROWS):
		var py := int((float(gy) + 0.5) * float(h) / float(SAMPLE_GRID_ROWS))
		for gx in range(SAMPLE_GRID_COLS):
			var px := int((float(gx) + 0.5) * float(w) / float(SAMPLE_GRID_COLS))
			var col := img.get_pixel(px, py)
			var luma := col.r * 0.2126 + col.g * 0.7152 + col.b * 0.0722
			min_luma = minf(min_luma, luma)
			max_luma = maxf(max_luma, luma)
			sum_luma += luma
			var bkey := (int(col.r * 15.0) << 8) | (int(col.g * 15.0) << 4) | int(col.b * 15.0)
			buckets[bkey] = true
	return {
		"min_luma": snappedf(min_luma, 0.0001),
		"max_luma": snappedf(max_luma, 0.0001),
		"mean_luma": snappedf(sum_luma / float(total), 0.0001),
		"contrast": snappedf(max_luma - min_luma, 0.0001),
		"distinct_buckets": buckets.size(),
	}

static func _compute_visual_parity(img_a: Image, img_b: Image) -> Dictionary:
	var w := mini(img_a.get_width(), img_b.get_width())
	var h := mini(img_a.get_height(), img_b.get_height())
	var abs_err := 0.0
	var samples := 0
	var step := 4
	var y := 0
	while y < h:
		var x := 0
		while x < w:
			var ca := img_a.get_pixel(x, y)
			var cb := img_b.get_pixel(x, y)
			abs_err += (absf(ca.r - cb.r) + absf(ca.g - cb.g) + absf(ca.b - cb.b)) / 3.0
			samples += 1
			x += step
		y += step
	var mae := abs_err / maxf(1.0, float(samples))

	var bw := maxi(1, int(w / 8))
	var bh := maxi(1, int(h / 8))
	var va := PackedFloat64Array()
	var vb := PackedFloat64Array()
	va.resize(64)
	vb.resize(64)
	var sum_a := 0.0
	var sum_b := 0.0
	for by in range(8):
		for bx in range(8):
			var ba := 0.0
			var bb := 0.0
			var bc := 0
			var py := by * bh
			var py_end := mini(h, py + bh)
			while py < py_end:
				var px := bx * bw
				var px_end := mini(w, px + bw)
				while px < px_end:
					var ca := img_a.get_pixel(px, py)
					var cb := img_b.get_pixel(px, py)
					ba += 0.299 * ca.r + 0.587 * ca.g + 0.114 * ca.b
					bb += 0.299 * cb.r + 0.587 * cb.g + 0.114 * cb.b
					bc += 1
					px += 8
				py += 8
			var idx := by * 8 + bx
			va[idx] = ba / maxf(1.0, float(bc))
			vb[idx] = bb / maxf(1.0, float(bc))
			sum_a += va[idx]
			sum_b += vb[idx]

	var mean_a := sum_a / 64.0
	var mean_b := sum_b / 64.0
	var cov := 0.0
	var var_a := 0.0
	var var_b := 0.0
	for i in range(64):
		var da := va[i] - mean_a
		var db := vb[i] - mean_b
		cov += da * db
		var_a += da * da
		var_b += db * db
	var denom := sqrt(maxf(1e-12, var_a * var_b))
	var corr := cov / denom
	return {
		"mae": snappedf(mae, 0.0001),
		"block_8x8_corr": snappedf(corr, 0.0001),
	}
