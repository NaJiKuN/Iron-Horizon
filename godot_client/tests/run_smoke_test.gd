extends SceneTree

## Normative Real GPU >= 60-Frame Visual Receipt, Vulkan Mobile <-> GLES3 Structural Parity,
## and IRON_HORIZON_SMOKE_FALSIFY=1 Verification Harness (v4.2 SPEC.md §0 & M03 §4).
##
## Run via:
##   1) Vulkan Mobile (Mesa lavapipe):
##      xvfb-run -a godot --audio-driver Dummy --rendering-method mobile --path godot_client -s res://tests/run_smoke_test.gd
##   2) GLES3 Fallback + Structural Parity (Mesa llvmpipe):
##      xvfb-run -a env LIBGL_ALWAYS_SOFTWARE=1 godot --audio-driver Dummy --rendering-driver opengl3 --rendering-method gl_compatibility --path godot_client -s res://tests/run_smoke_test.gd -- --require-backend-parity
##   3) Mandatory Negative Falsification Probe (MUST exit != 0):
##      ! IRON_HORIZON_SMOKE_FALSIFY=1 xvfb-run -a godot --audio-driver Dummy --rendering-method mobile --path godot_client -s res://tests/run_smoke_test.gd

const SMOKE_SEED: int = 420303
const SMOKE_MAP_W: int = 64
const SMOKE_MAP_H: int = 64
const SMOKE_CAPTURE_TICK: int = 40
const REQUIRED_RENDER_FRAMES: int = 64

const MAX_MID_DRAW_CALLS: int = 140
const MAX_MID_VRAM_BYTES: int = 256 * 1024 * 1024
const MAX_PARITY_MAE: float = 0.08
const MIN_PARITY_BLOCK_CORR: float = 0.92
const MAX_HUD_COVERAGE_RATIO: float = 0.28

func _initialize() -> void:
	call_deferred("_run_smoke_pipeline")

func _fail(reason: String) -> void:
	printerr("[SMOKE_FAIL] " + reason)
	quit(1)

func _run_smoke_pipeline() -> void:
	var user_args := OS.get_cmdline_user_args()
	var require_parity := user_args.has("--require-backend-parity")
	var expect_dev_inspector := user_args.has("--expect-dev-inspector")
	var falsify_mode := OS.get_environment("IRON_HORIZON_SMOKE_FALSIFY") == "1"

	var render_method := RenderingServer.get_current_rendering_method()
	var backend_key := "vulkan_mobile"
	if render_method == "gl_compatibility":
		backend_key = "gles3"
	elif render_method != "mobile" and render_method != "forward_plus":
		_fail("Unsupported rendering method for real GPU gate: '%s' (NEVER mock with headless Dummy!)" % render_method)
		return

	var reports_dir := ProjectSettings.globalize_path("res://").path_join("../target/smoke_reports").simplify_path()
	var mk_err := DirAccess.make_dir_recursive_absolute(reports_dir)
	if mk_err != OK:
		_fail("Failed to create smoke reports directory '%s' (err=%d)" % [reports_dir, mk_err])
		return

	# Ensure deterministic viewport size for bit-aligned Vulkan Mobile <-> GLES3 parity
	var vp := root.get_viewport()
	vp.size = Vector2i(1280, 720)
	RenderingServer.viewport_set_update_mode(root.get_viewport_rid(), RenderingServer.VIEWPORT_UPDATE_ALWAYS)

	var scene_res := load("res://scenes/main_match.tscn") as PackedScene
	if scene_res == null:
		_fail("Failed to load res://scenes/main_match.tscn")
		return

	var match_root := scene_res.instantiate() as IronHorizonMainMatch
	match_root.auto_boot_on_ready = false
	root.add_child(match_root)

	if not match_root.boot_match(SMOKE_MAP_W, SMOKE_MAP_H, SMOKE_SEED):
		_fail("IronHorizonSimBridge.boot_vertical_slice failed")
		return

	var platform := match_root.platform_services
	var bridge := match_root.sim_bridge
	var cam := match_root.camera_rig
	var fsm := match_root.touch_fsm
	var hud := match_root.hud_layer

	if platform == null or bridge == null or cam == null or fsm == null or hud == null:
		_fail("Missing core scene nodes (PlatformServices/SimBridge/CameraRig/TouchInputFsm/HudLayer)")
		return

	# Verify PlatformServices: PAD .pck mount fallback, renderer backend match,
	# Play Integrity desktop mock nonce, and 5s step-down / 15s step-up thermal hysteresis.
	var pack_status := platform.get_mounted_packs_status()
	if not pack_status.has("pixel_pack") or not pack_status.has("audio_pack"):
		_fail("PlatformServices missing external pack status keys: %s" % str(pack_status))
		return
	if platform.get_active_renderer_backend() != backend_key:
		_fail("PlatformServices renderer backend mismatch: got '%s', expected '%s'" % [
			platform.get_active_renderer_backend(), backend_key
		])
		return
	var dev_hints := platform.get_device_tier_hints()
	if int(dev_hints.get("cpu_cores", 0)) <= 0 or int(dev_hints.get("total_ram_mb", 0)) <= 0:
		_fail("PlatformServices device tier hints invalid: %s" % str(dev_hints))
		return
	var safe_vec := platform.get_safe_area_insets_px()
	if safe_vec.x < 0 or safe_vec.y < 0 or safe_vec.z < 0 or safe_vec.w < 0:
		_fail("PlatformServices safe_area_insets_px negative: %s" % str(safe_vec))
		return
	var nonce_box := {"token": ""}
	platform.integrity_token_ready.connect(func(tok: String) -> void: nonce_box["token"] = tok, CONNECT_ONE_SHOT)
	platform.request_play_integrity_token("m04_smoke_nonce_001")
	if not str(nonce_box["token"]).begins_with("DEV_MOCK_NONCE:"):
		_fail("PlatformServices desktop Play Integrity fallback failed: %s" % str(nonce_box))
		return
	platform.reset_thermal_governor_state()
	# 4.5s at THERMAL_STATUS_MODERATE (2) must NOT step down yet (needs >= 5.0s)
	if platform.step_thermal_governor(4.5, 2) != IronHorizonPlatformServices.QUALITY_TIER_HIGH:
		_fail("Thermal governor stepped down prematurely before 5.0s hold")
		return
	# +0.6s (total 5.1s >= 5.0s) MUST step down to QUALITY_TIER_MEDIUM (1)
	if platform.step_thermal_governor(0.6, 2) != IronHorizonPlatformServices.QUALITY_TIER_MEDIUM:
		_fail("Thermal governor failed to step down after >= 5.0s hold")
		return
	# 14.0s at THERMAL_STATUS_NONE (0) must NOT step back up yet (needs >= 15.0s)
	if platform.step_thermal_governor(14.0, 0) != IronHorizonPlatformServices.QUALITY_TIER_MEDIUM:
		_fail("Thermal governor stepped up prematurely before 15.0s hold")
		return
	# +1.2s (total 15.2s >= 15.0s) MUST step back up to QUALITY_TIER_HIGH (0)
	if platform.step_thermal_governor(1.2, 0) != IronHorizonPlatformServices.QUALITY_TIER_HIGH:
		_fail("Thermal governor failed to step back up after >= 15.0s hold")
		return
	platform.reset_thermal_governor_state()

	# Verify dev_inspector isolation contract
	var has_inspector := bridge.has_method("dump_dev_frame_inspection_json")
	if expect_dev_inspector and not has_inspector:
		_fail("Expected dump_dev_frame_inspection_json in --features dev_inspector build, but missing")
		return
	if (not expect_dev_inspector) and has_inspector:
		_fail("FORBIDDEN: default = [] staged libsim_bridge_gdext.so leaked dump_dev_frame_inspection_json!")
		return

	# Lock simulation stepping to deterministic command sequence & exact SMOKE_CAPTURE_TICK
	bridge.call("set_auto_step_enabled", false)
	cam.configure_map_bounds(SMOKE_MAP_W, SMOKE_MAP_H, Vector2i(4200, 5100))
	cam.set_quantized_zoom_preset(1, true)
	match_root._sync_camera_culling_to_bridge()

	# 1. Execute all 10 mandatory commands through IronHorizonSimBridge (36B LE wire loopback)
	var mbt_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_vanguard_mbt"))
	var inf_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_sentinel_squad"))
	var rover_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_hound_ew_rover"))
	var mcr_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_command_mcr"))
	var bar_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_infantry_barracks"))
	var wf_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_war_factory"))
	var jet_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_talon_strike_jet"))

	if mbt_id <= 0 or inf_id <= 0 or bar_id <= 0 or wf_id <= 0 or mcr_id <= 0:
		_fail("Expected starting ATC entities missing (mbt=%d, inf=%d, bar=%d, wf=%d, mcr=%d)" % [mbt_id, inf_id, bar_id, wf_id, mcr_id])
		return

	var pwr_hash := int(bridge.call("lookup_prototype_hash", "atc_fusion_plant"))
	var sentinel_hash := int(bridge.call("lookup_prototype_hash", "atc_sentinel_squad"))
	var combat_units := PackedInt32Array([mbt_id, inf_id, rover_id])

	# (1) PlaceScaffold
	bridge.call("submit_command", 0, 16, 0, pwr_hash, 0, 2700, 2700, 0, 0, PackedInt32Array())
	# (2) EnqueueOrCancelUnit
	bridge.call("submit_command", 0, 19, 0, sentinel_hash, bar_id, 0, 0, 0, 0, PackedInt32Array())
	# (4) SetRallyPoint
	bridge.call("submit_command", 0, 20, 0, wf_id, 0, 5700, 6600, 0, 0, PackedInt32Array())
	# (5) Move
	bridge.call("submit_command", 0, 1, 0, 0, 0, 5400, 5700, 0, 0, PackedInt32Array([mbt_id]))
	# (6) AttackMove
	bridge.call("submit_command", 0, 2, 0, 0, 0, 6000, 6300, 0, 0, PackedInt32Array([inf_id]))
	# (7) DrawFormation
	bridge.call("submit_command", 0, 6, 0, 0, 0, 4800, 5400, 5700, 5400, combat_units)
	# (8) AttackGround
	bridge.call("submit_command", 0, 5, 0, 0, 0, 6300, 6000, 0, 0, PackedInt32Array([rover_id]))
	# (9) TacticalPing
	bridge.call("submit_command", 0, 25, 0, 0, 0, 5400, 5400, 0, 0, PackedInt32Array())
	# (10) DeployOrPackMcr
	bridge.call("submit_command", 0, 15, 0, mcr_id, 0, 0, 0, 0, 0, PackedInt32Array([mcr_id]))

	bridge.call("step_simulation_ticks", 20)
	# (3) PauseProduction mid-queue so production_queues[32] reflects live progress + paused badge
	bridge.call("submit_command", 0, 28, 0, bar_id, 0, 0, 0, 0, 0, PackedInt32Array())
	bridge.call("step_simulation_ticks", SMOKE_CAPTURE_TICK - 20)

	var final_tick := int(bridge.call("current_tick"))
	if final_tick != SMOKE_CAPTURE_TICK:
		_fail("Expected locked capture tick %d, got %d" % [SMOKE_CAPTURE_TICK, final_tick])
		return

	# Select combat units & spawn a live 1.0s confirmation line so overlays are active in captured frame
	fsm.set_selection_explicit(combat_units, mbt_id)
	bridge.call("add_command_confirmation_line", 4200, 5400, 5700, 6000, 0)
	# Step 0 ticks just to refresh selected_entity telemetry into curr_frame
	bridge.call("step_simulation_ticks", 1)
	final_tick = int(bridge.call("current_tick"))

	# 2. Functional Gate: TouchInputFSM Radial Wheel 120dp drag invariant (NEVER triggers DrawFormation!)
	var before_form_count := fsm.draw_formation_trigger_count
	fsm.simulate_touch_press(Vector2(640.0, 360.0), 1000)
	fsm.simulate_touch_move(Vector2(640.0, 360.0), 1300) # >= 260ms -> RADIAL_WHEEL
	if fsm.state != IronHorizonTouchInputFsm.FsmState.RADIAL_WHEEL:
		_fail("TouchInputFSM failed to enter RADIAL_WHEEL on >=260ms long-press with selection (state=%d)" % int(fsm.state))
		return
	var drag_120dp_px := 120.0 * fsm.get_dp_scale()
	fsm.simulate_touch_move(Vector2(640.0 + drag_120dp_px, 360.0), 1340)
	if fsm.state != IronHorizonTouchInputFsm.FsmState.RADIAL_WHEEL:
		_fail("TouchInputFSM illegally left RADIAL_WHEEL on 120dp drag (state=%d)" % int(fsm.state))
		return
	var rel_res := fsm.simulate_touch_release(Vector2(640.0 + drag_120dp_px, 360.0), 1360)
	if bool(rel_res.get("triggered_draw_formation", false)) or fsm.draw_formation_trigger_count != before_form_count:
		_fail("TouchInputFSM Radial Wheel release at 120dp illegally triggered DrawFormation!")
		return
	if not str(rel_res.get("committed_action", "")).begins_with("radial_"):
		_fail("TouchInputFSM Radial Wheel release at 120dp failed to commit radial action: %s" % str(rel_res))
		return

	# 3. Functional Gate: Strict Orthographic Picking Priority (Unit > Aircraft Disc > Structure)
	var mbt_info: Dictionary = bridge.call("get_entity_summary", mbt_id)
	var mbt_world := Vector3(
		float(mbt_info.get("pos_x_cm", 5100)) * 0.01,
		0.5,
		float(mbt_info.get("pos_y_cm", 6600)) * 0.01
	)
	var pick_dir := -cam.camera_3d.global_basis.z.normalized()
	var pick_res: Dictionary = bridge.call("pick_entity_detailed_at_ray", mbt_world - pick_dir * 120.0, pick_dir)
	if int(pick_res.get("entity_id", 0)) != mbt_id or int(pick_res.get("tier", 0)) != 1:
		_fail("Orthographic pick failed to select MBT at Tier 1 DirectUnitOrAirframe: %s" % str(pick_res))
		return
	if jet_id > 0:
		var jet_info: Dictionary = bridge.call("get_entity_summary", jet_id)
		var jet_ground := Vector3(
			float(jet_info.get("pos_x_cm", 6600)) * 0.01,
			0.0,
			float(jet_info.get("pos_y_cm", 4500)) * 0.01
		)
		var jet_pick: Dictionary = bridge.call("pick_entity_detailed_at_ray", jet_ground - pick_dir * 120.0, pick_dir)
		var jet_tier := int(jet_pick.get("tier", 0))
		if int(jet_pick.get("entity_id", 0)) != jet_id or (jet_tier != 1 and jet_tier != 2):
			_fail("Aircraft dual picking failed for Strike Jet #%d: %s" % [jet_id, str(jet_pick)])
			return

	# 4. Render >= 64 REAL GPU frames (await RenderingServer.frame_post_draw)
	var draws_peak := 0
	var vram_peak := 0
	for _f in range(REQUIRED_RENDER_FRAMES):
		await RenderingServer.frame_post_draw
		var dc := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME))
		var vram := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_VIDEO_MEM_USED))
		draws_peak = maxi(draws_peak, dc)
		vram_peak = maxi(vram_peak, vram)

	# 5. HUD Coverage & 4-10 Hz Minimap Upload Throttling Assertions
	var hud_cov := hud.measure_hud_coverage_ratio()
	if hud_cov > MAX_HUD_COVERAGE_RATIO:
		_fail("HUD viewport coverage %.3f exceeded <= %.2f cap (>=72%% open viewport required)" % [hud_cov, MAX_HUD_COVERAGE_RATIO])
		return
	var mm_uploads := hud.minimap_texture_upload_count
	if mm_uploads <= 0 or mm_uploads > 12:
		_fail("Minimap texture upload throttling failed: %d uploads across %d frames (expected 1..12 at 4-10 Hz)" % [mm_uploads, REQUIRED_RENDER_FRAMES])
		return

	var telemetry: Dictionary = bridge.call("get_hud_telemetry")
	var sel_telem: Dictionary = telemetry.get("selected_entity", {})
	if int(sel_telem.get("entity_id", 0)) != mbt_id:
		_fail("HUD selected_entity binding mismatch: expected #%d, got %s" % [mbt_id, str(sel_telem)])
		return
	var queues: Array = telemetry.get("production_queues", [])
	if queues.is_empty():
		_fail("HUD production_queues[32] binding empty after EnqueueOrCancelUnit + PauseProduction")
		return

	# 6. Capture Viewport Image & normalize strictly via FORMAT_RGBA8 (`Vulkan Mobile` RGB8 vs `GLES3` RGBA8!)
	var img := vp.get_texture().get_image()
	if img == null or img.is_empty():
		_fail("Viewport texture capture returned null/empty Image")
		return
	img.convert(Image.FORMAT_RGBA8)

	# Mandatory Negative Falsification Probe (`IRON_HORIZON_SMOKE_FALSIFY=1`)
	if falsify_mode:
		img.fill(Color(0.0, 0.0, 0.0, 1.0))

	var img_w := img.get_width()
	var img_h := img.get_height()
	var rgba_bytes := img.get_data()
	var img_sha256 := _sha256_hex(rgba_bytes)

	# 7. Automated ROI Visual Quality Checks (`Terrain`, `Units`, `HUD` — non-black, non-monotone!)
	var roi_hud := _analyze_roi(img, Rect2i(0, 0, img_w, 60))
	var roi_units := _analyze_roi(img, Rect2i(int(img_w * 0.25), int(img_h * 0.22), int(img_w * 0.50), int(img_h * 0.50)))
	var roi_terrain := _analyze_roi(img, Rect2i(int(img_w * 0.20), int(img_h * 0.14), int(img_w * 0.62), int(img_h * 0.62)))

	for roi_name in ["terrain", "units", "hud"]:
		var r: Dictionary = roi_terrain if roi_name == "terrain" else (roi_units if roi_name == "units" else roi_hud)
		if float(r["mean_luma"]) <= 0.02 or float(r["stddev_luma"]) <= 0.01 or int(r["unique_colors"]) < 6:
			_fail("Visual ROI '%s' failed non-black/non-monotone gate: %s" % [roi_name, str(r)])
			return

	# 8. Live RenderingServer Draw Calls & VRAM Gates
	var atlas_vram_bytes := int(bridge.call("get_entity_atlas_vram_bytes"))
	if draws_peak <= 0 or draws_peak > MAX_MID_DRAW_CALLS:
		_fail("Draw Calls gate failed: peak=%d (required >0 and <= %d)" % [draws_peak, MAX_MID_DRAW_CALLS])
		return
	if vram_peak <= 0 or vram_peak >= MAX_MID_VRAM_BYTES:
		_fail("VRAM gate failed: peak=%d bytes (required >0 and < %d)" % [vram_peak, MAX_MID_VRAM_BYTES])
		return

	var sub_hashes: Dictionary = bridge.call("get_split_sub_hashes_hex")
	if str(sub_hashes.get("world", "")).length() != 18:
		_fail("SplitSubHashes hex format invalid: %s" % str(sub_hashes))
		return

	var png_path := reports_dir.path_join("%s_frame.png" % backend_key)
	var save_err := img.save_png(png_path)
	if save_err != OK:
		_fail("Failed to save PNG screenshot '%s' (err=%d)" % [png_path, save_err])
		return

	# 9. Vulkan Mobile <-> GLES3 Structural Visual Parity Gate (`--require-backend-parity`)
	var parity_report := {}
	if require_parity:
		var ref_json_path := reports_dir.path_join("vulkan_mobile_receipt.json")
		var ref_png_path := reports_dir.path_join("vulkan_mobile_frame.png")
		if not FileAccess.file_exists(ref_json_path) or not FileAccess.file_exists(ref_png_path):
			_fail("--require-backend-parity set, but fresh vulkan_mobile receipt/PNG missing at '%s'" % ref_json_path)
			return
		var ref_parsed: Variant = JSON.parse_string(FileAccess.get_file_as_string(ref_json_path))
		if typeof(ref_parsed) != TYPE_DICTIONARY:
			_fail("Failed to parse vulkan_mobile_receipt.json")
			return
		var ref_receipt: Dictionary = ref_parsed
		if int(ref_receipt.get("seed", -1)) != SMOKE_SEED or int(ref_receipt.get("sim_tick", -1)) != final_tick:
			_fail("Backend parity seed/tick mismatch: ref=(%s,%s) vs cur=(%d,%d)" % [
				str(ref_receipt.get("seed")), str(ref_receipt.get("sim_tick")), SMOKE_SEED, final_tick
			])
			return
		var ref_hashes: Dictionary = ref_receipt.get("split_sub_hashes", {})
		for hk in sub_hashes.keys():
			if str(ref_hashes.get(hk, "")) != str(sub_hashes[hk]):
				_fail("SplitSubHashes mismatch between Vulkan Mobile and GLES3 on key '%s': %s vs %s" % [
					str(hk), str(ref_hashes.get(hk, "")), str(sub_hashes[hk])
				])
				return

		var ref_img := Image.new()
		if ref_img.load(ref_png_path) != OK:
			_fail("Failed to load reference PNG '%s'" % ref_png_path)
			return
		ref_img.convert(Image.FORMAT_RGBA8)
		parity_report = _compute_visual_parity(ref_img, img)
		if float(parity_report["mae"]) > MAX_PARITY_MAE or float(parity_report["block_8x8_corr"]) < MIN_PARITY_BLOCK_CORR:
			_fail("Vulkan Mobile <-> GLES3 visual parity gate FAILED: %s (limits: MAE <= %.2f, corr >= %.2f)" % [
				str(parity_report), MAX_PARITY_MAE, MIN_PARITY_BLOCK_CORR
			])
			return

	var dev_inspection := {}
	if has_inspector:
		var raw_dev: String = str(bridge.call("dump_dev_frame_inspection_json"))
		var parsed_dev: Variant = JSON.parse_string(raw_dev)
		if typeof(parsed_dev) == TYPE_DICTIONARY:
			dev_inspection = parsed_dev

	var receipt := {
		"backend": backend_key,
		"rendering_method": render_method,
		"seed": SMOKE_SEED,
		"sim_tick": final_tick,
		"frames_rendered": REQUIRED_RENDER_FRAMES,
		"viewport_size": [img_w, img_h],
		"image_format": "FORMAT_RGBA8",
		"image_sha256": img_sha256,
		"png_path": png_path,
		"draw_calls_peak": draws_peak,
		"vram_bytes_peak": vram_peak,
		"vram_mib_peak": snappedf(float(vram_peak) / (1024.0 * 1024.0), 0.01),
		"entity_atlas_vram_bytes": atlas_vram_bytes,
		"external_hot_swap_atlases_loaded": int(telemetry.get("external_hot_swap_atlases_loaded", 0)),
		"hud_coverage_ratio": snappedf(hud_cov, 0.001),
		"minimap_texture_uploads": mm_uploads,
		"split_sub_hashes": sub_hashes,
		"rois": {
			"terrain": roi_terrain,
			"units": roi_units,
			"hud": roi_hud,
		},
		"parity": parity_report,
		"dev_inspector_present": has_inspector,
		"dev_inspector": dev_inspection,
	}

	var receipt_path := reports_dir.path_join("%s_receipt.json" % backend_key)
	var f := FileAccess.open(receipt_path, FileAccess.WRITE)
	if f == null:
		_fail("Failed to open receipt file for writing: '%s'" % receipt_path)
		return
	f.store_string(JSON.stringify(receipt, "\t"))
	f.close()

	# 10. Verify p95 60Hz VSync Governor Recovery, SafeArea Insets, 20:9 HiDPI HUD Scale & HQ Ring
	# 10a. p95 Governor: drop to 30Hz on 35ms startup spike, then recover via <= 18.0ms 60Hz VSync frames
	hud.p95_frame_ms = 16.67
	hud.governor_fps_cap = 60
	for _i in range(120):
		hud.hud_frame_count += 1
		hud._update_p95_governor(35.0)
	if hud.get_governor_fps_cap() != 30:
		_fail("HUD p95 governor failed to drop to 30Hz under 35ms frame time (got %d)" % hud.get_governor_fps_cap())
		return
	for _i in range(120):
		hud.hud_frame_count += 1
		hud._update_p95_governor(18.5)
	if hud.get_governor_fps_cap() != 45:
		_fail("HUD p95 governor failed to step up 30->45Hz at 18.5ms (got %d)" % hud.get_governor_fps_cap())
		return
	for _i in range(120):
		hud.hud_frame_count += 1
		hud._update_p95_governor(16.67)
	if hud.get_governor_fps_cap() != 60:
		_fail("HUD p95 governor stayed stuck below 60Hz at 16.67ms 60Hz VSync (got %d)" % hud.get_governor_fps_cap())
		return

	# 10b. 20:9 HiDPI Phone Layout + SafeArea Cutout Insets (RH+EN and LH+AR RTL)
	vp.size = Vector2i(2400, 1080)
	hud.set_debug_responsive_overrides(Vector4i(120, 16, 40, 24), 400.0, 1)
	await RenderingServer.frame_post_draw
	var vp_20_9 := vp.get_visible_rect().size
	if hud.get_ui_scale() < 1.60:
		_fail("Expected responsive phone ui_scale >= 1.60 on 2400x1080@400dpi, got %.2f" % hud.get_ui_scale())
		return
	if hud._lbl_cash.get_theme_font_size("font_size") < 24:
		_fail("Expected phone status font_size >= 24, got %d" % hud._lbl_cash.get_theme_font_size("font_size"))
		return
	var top_rect := hud._top_bar.get_global_rect()
	var mm_rect_rh := hud._minimap_panel.get_global_rect()
	var pill_rect_rh := hud._left_pill_bar.get_global_rect()
	var drw_rect_rh := hud._context_drawer.get_global_rect()
	if top_rect.position.x < 119.0 or top_rect.end.x > vp_20_9.x - 39.0 or top_rect.position.y < 15.0:
		_fail("TopStatusBar violated safe-area cutout insets on 20:9 phone: %s vs vp=%s" % [str(top_rect), str(vp_20_9)])
		return
	if mm_rect_rh.position.x < 119.0 or pill_rect_rh.position.x < 119.0 or pill_rect_rh.end.y > vp_20_9.y - 23.0 or drw_rect_rh.end.x > vp_20_9.x - 39.0:
		_fail("RH panels violated safe-area cutout insets: mm=%s pill=%s drw=%s" % [str(mm_rect_rh), str(pill_rect_rh), str(drw_rect_rh)])
		return
	if mm_rect_rh.end.x > vp_20_9.x * 0.5 or pill_rect_rh.end.x > vp_20_9.x * 0.5 or drw_rect_rh.position.x < vp_20_9.x * 0.5:
		_fail("RH panel side assignment invalid: mm=%s pill=%s drw=%s" % [str(mm_rect_rh), str(pill_rect_rh), str(drw_rect_rh)])
		return
	var cov_20_9_rh := hud.measure_hud_coverage_ratio()
	if cov_20_9_rh > MAX_HUD_COVERAGE_RATIO:
		_fail("20:9 RH HUD coverage %.3f exceeded <= %.2f cap" % [cov_20_9_rh, MAX_HUD_COVERAGE_RATIO])
		return

	hud.set_left_handed(true)
	hud.set_language_rtl(true)
	await RenderingServer.frame_post_draw
	var top_rect_lh_ar := hud._top_bar.get_global_rect()
	var mm_rect_lh := hud._minimap_panel.get_global_rect()
	var pill_rect_lh := hud._left_pill_bar.get_global_rect()
	var drw_rect_lh := hud._context_drawer.get_global_rect()
	if top_rect_lh_ar.position.x < 119.0 or top_rect_lh_ar.end.x > vp_20_9.x - 39.0 or top_rect_lh_ar.position.y < 15.0:
		_fail("TopStatusBar violated safe-area cutout insets in LH+AR RTL mode: %s vs vp=%s" % [str(top_rect_lh_ar), str(vp_20_9)])
		return
	if mm_rect_lh.end.x > vp_20_9.x - 39.0 or pill_rect_lh.end.x > vp_20_9.x - 39.0 or drw_rect_lh.position.x < 119.0 or pill_rect_lh.end.y > vp_20_9.y - 23.0 or drw_rect_lh.end.y > vp_20_9.y - 23.0:
		_fail("LH+AR panels violated safe-area cutout insets: mm=%s pill=%s drw=%s" % [str(mm_rect_lh), str(pill_rect_lh), str(drw_rect_lh)])
		return
	if mm_rect_lh.position.x < vp_20_9.x * 0.5 or pill_rect_lh.position.x < vp_20_9.x * 0.5 or drw_rect_lh.end.x > vp_20_9.x * 0.5:
		_fail("LH+AR panel handedness decoupled invariant broken (RTL mirrored panels!): mm=%s pill=%s drw=%s" % [str(mm_rect_lh), str(pill_rect_lh), str(drw_rect_lh)])
		return
	var cov_20_9_lh := hud.measure_hud_coverage_ratio()
	if cov_20_9_lh > MAX_HUD_COVERAGE_RATIO:
		_fail("20:9 LH+AR HUD coverage %.3f exceeded <= %.2f cap" % [cov_20_9_lh, MAX_HUD_COVERAGE_RATIO])
		return

	# Verify 16:9 mobile (1920x1080 @ 400dpi) has 0 steady-state relayout thrash AND stays <= 0.28 coverage even WITH alert banner
	vp.size = Vector2i(1920, 1080)
	hud.set_debug_responsive_overrides(Vector4i(0, 0, 0, 0), 400.0, 1)
	await RenderingServer.frame_post_draw
	var cached_scale := hud.get_ui_scale()
	var sync_insets := hud._insets_px_to_canvas(vp.get_visible_rect().size, hud._query_safe_area_insets_px())
	var recomputed_scale := hud._compute_responsive_ui_scale(vp.get_visible_rect().size, sync_insets.x, sync_insets.z)
	if absf(recomputed_scale - hud._last_target_ui_scale) > 0.01:
		_fail("1920x1080@400dpi steady-state scale drift would thrash relayout: recomputed=%.3f last_target=%.3f (ui_scale=%.3f)" % [
			recomputed_scale, hud._last_target_ui_scale, cached_scale
		])
		return
	hud.set_debug_responsive_overrides(Vector4i(96, 0, 0, 20), 400.0, 1)
	await RenderingServer.frame_post_draw
	var prev_banner_vis := hud._banner_panel.visible
	hud._banner_panel.visible = true
	var cov_16_9_mobile := hud.measure_hud_coverage_ratio()
	hud._banner_panel.visible = prev_banner_vis
	if cov_16_9_mobile > MAX_HUD_COVERAGE_RATIO:
		_fail("16:9 HiDPI mobile HUD coverage with banner %.3f exceeded <= %.2f cap" % [cov_16_9_mobile, MAX_HUD_COVERAGE_RATIO])
		return

	vp.size = Vector2i(2400, 1080)
	hud.set_debug_responsive_overrides(Vector4i(120, 16, 40, 24), 400.0, 1)
	await RenderingServer.frame_post_draw

	# 10c. Undamaged HQ (#1 atc_command_hq, HP 4000/4000) selection ring check:
	#      Ring MUST render cleanly WITHOUT any green/dark HP bar above it (`g_norm >= 0.999`).
	hud.set_left_handed(false)
	hud.set_language_rtl(false)
	var hq_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_command_hq"))
	if hq_id <= 0:
		_fail("Expected owned atc_command_hq entity for undamaged selection ring gate")
		return
	var hq_info: Dictionary = bridge.call("get_entity_summary", hq_id)
	if int(hq_info.get("hp_ratio_bps", 0)) != 10000:
		_fail("Expected atc_command_hq at full 10000 bps HP before undamaged ring gate, got %s" % str(hq_info))
		return
	fsm.set_selection_explicit(PackedInt32Array([hq_id]), hq_id)
	cam.set_quantized_zoom_preset(1, true)
	cam.configure_map_bounds(SMOKE_MAP_W, SMOKE_MAP_H, Vector2i(3600, 4200))
	match_root._sync_camera_culling_to_bridge()
	bridge.call("step_simulation_ticks", 1)
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var hq_img := vp.get_texture().get_image()
	if hq_img == null or hq_img.is_empty():
		_fail("Failed to capture undamaged HQ viewport image")
		return
	hq_img.convert(Image.FORMAT_RGBA8)
	var hq_ring_scale := 208.0 * (sqrt(2.0) / 16.0) * 1.18
	var hq_world := _sim_cm_to_godot_yup(
		int(hq_info.get("pos_x_cm", 2400)),
		int(hq_info.get("pos_y_cm", 3000)),
		int(hq_info.get("pos_z_cm", 0))
	)
	var hq_az := cam.get_camera_azimuth_cdeg()
	var hq_ring_px := _count_selection_ring_pixels(hq_img, cam, hq_world, hq_ring_scale, hq_az)
	if hq_ring_px < 6:
		_fail("Undamaged HQ selection ring not visibly rendered (ring_green_px=%d)" % hq_ring_px)
		return
	var hq_ground_bar_counts := _count_hp_bar_pixels(hq_img, cam, hq_world, hq_ring_scale, hq_az)
	var hq_billboard_counts := _count_billboard_hp_bar_pixels(hq_img, cam, hq_world, 7.60, 0.80, 6.79, 3.6, hq_az)
	if int(hq_ground_bar_counts["bright_fill"]) > 0 or int(hq_ground_bar_counts["dark_track"]) > 0 or int(hq_billboard_counts["bright_fill"]) > 0 or int(hq_billboard_counts["dark_track"]) > 0 or int(hq_billboard_counts["gold_pips"]) > 0:
		_fail("Undamaged HQ (100%% HP) illegally rendered an HP bar: ground=%s billboard=%s" % [
			str(hq_ground_bar_counts), str(hq_billboard_counts)
		])
		return
	if user_args.has("--save-phone-preview"):
		hq_img.save_png(reports_dir.path_join("%s_phone_20_9_hq_preview.png" % backend_key))

	hud.set_left_handed(true)
	hud.set_language_rtl(true)
	cam.rotate_snap_90(1)
	match_root._sync_camera_culling_to_bridge()
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var hq_snap1_img := vp.get_texture().get_image()
	if hq_snap1_img != null and not hq_snap1_img.is_empty():
		hq_snap1_img.convert(Image.FORMAT_RGBA8)
		var snap1_az := cam.get_camera_azimuth_cdeg()
		var snap1_ground_counts := _count_hp_bar_pixels(hq_snap1_img, cam, hq_world, hq_ring_scale, snap1_az)
		var snap1_billboard_counts := _count_billboard_hp_bar_pixels(hq_snap1_img, cam, hq_world, 7.60, 0.80, 6.79, 3.6, snap1_az)
		if int(snap1_ground_counts["bright_fill"]) > 0 or int(snap1_ground_counts["dark_track"]) > 0 or int(snap1_billboard_counts["bright_fill"]) > 0 or int(snap1_billboard_counts["dark_track"]) > 0 or int(snap1_billboard_counts["gold_pips"]) > 0:
			_fail("Undamaged HQ (100%% HP) illegally rendered an HP bar at snap1: ground=%s billboard=%s" % [
				str(snap1_ground_counts), str(snap1_billboard_counts)
			])
			return
		if user_args.has("--save-phone-preview"):
			hq_snap1_img.save_png(reports_dir.path_join("%s_phone_20_9_ar_lh_snap1_preview.png" % backend_key))

	# 10d. Damaged entity selection ring + floating horizontal HP bar check (`g_norm < 0.999`):
	#      Issue Stop to mbt_id and AttackGround from atc_talon_strike_jet (25% allied HE splash)
	#      until mbt_id takes genuine simulation damage (`0 < hp_ratio_bps < 10000`), then verify
	#      BOTH the selection ring AND the horizontal HP bar (filled + dark track/border) render cleanly.
	hud.set_left_handed(false)
	hud.set_language_rtl(false)
	cam.reset_north_up_compass()
	bridge.call("submit_command", 0, 7, 0, 0, 0, 0, 0, 0, 0, PackedInt32Array([mbt_id, inf_id, rover_id]))
	bridge.call("step_simulation_ticks", 2)
	var mbt_dmg_info: Dictionary = bridge.call("get_entity_summary", mbt_id)
	var bomb_x := int(mbt_dmg_info.get("pos_x_cm", 5100))
	var bomb_y := int(mbt_dmg_info.get("pos_y_cm", 5400))
	if jet_id <= 0:
		_fail("Expected atc_talon_strike_jet to test damaged unit HP bar")
		return
	bridge.call("submit_command", 0, 5, 0, 0, 0, bomb_x, bomb_y, 0, 0, PackedInt32Array([jet_id]))
	var got_damaged := false
	for _t in range(200):
		bridge.call("step_simulation_ticks", 1)
		mbt_dmg_info = bridge.call("get_entity_summary", mbt_id)
		var bps := int(mbt_dmg_info.get("hp_ratio_bps", 10000))
		if bps > 0 and bps < 10000:
			got_damaged = true
			break
	if got_damaged and int(mbt_dmg_info.get("hp_ratio_bps", 10000)) > 8800:
		for _t2 in range(45):
			bridge.call("step_simulation_ticks", 1)
			mbt_dmg_info = bridge.call("get_entity_summary", mbt_id)
			if int(mbt_dmg_info.get("hp_ratio_bps", 10000)) <= 8800:
				break
	bridge.call("submit_command", 0, 7, 0, 0, 0, 0, 0, 0, 0, PackedInt32Array([jet_id]))
	bridge.call("step_simulation_ticks", 2)
	mbt_dmg_info = bridge.call("get_entity_summary", mbt_id)
	var final_mbt_bps := int(mbt_dmg_info.get("hp_ratio_bps", 10000))
	if not got_damaged or final_mbt_bps <= 0 or final_mbt_bps >= 10000:
		_fail("Failed to damage atc_vanguard_mbt via Strike Jet AttackGround splash (hp_ratio_bps=%d)" % final_mbt_bps)
		return

	fsm.set_selection_explicit(PackedInt32Array([mbt_id]), mbt_id)
	cam.set_quantized_zoom_preset(0, true)
	cam.configure_map_bounds(
		SMOKE_MAP_W,
		SMOKE_MAP_H,
		Vector2i(int(mbt_dmg_info.get("pos_x_cm", bomb_x)), int(mbt_dmg_info.get("pos_y_cm", bomb_y)))
	)
	match_root._sync_camera_culling_to_bridge()
	bridge.call("step_simulation_ticks", 1)
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var dmg_img := vp.get_texture().get_image()
	if dmg_img == null or dmg_img.is_empty():
		_fail("Failed to capture damaged unit viewport image")
		return
	dmg_img.convert(Image.FORMAT_RGBA8)
	var mbt_dmg_world := _sim_cm_to_godot_yup(
		int(mbt_dmg_info.get("pos_x_cm", bomb_x)),
		int(mbt_dmg_info.get("pos_y_cm", bomb_y)),
		int(mbt_dmg_info.get("pos_z_cm", 0))
	)
	var mbt_ring_scale := 3.45
	var mbt_az := cam.get_camera_azimuth_cdeg()
	var mbt_ring_px := _count_selection_ring_pixels(dmg_img, cam, mbt_dmg_world, mbt_ring_scale, mbt_az)
	if mbt_ring_px < 4:
		_fail("Damaged unit selection ring not visibly rendered (ring_green_px=%d)" % mbt_ring_px)
		return
	var mbt_bar_counts := _count_billboard_hp_bar_pixels(dmg_img, cam, mbt_dmg_world, 3.4, 0.68, 2.49, 2.2, mbt_az)
	if user_args.has("--save-phone-preview"):
		dmg_img.save_png(reports_dir.path_join("%s_phone_20_9_damaged_unit_preview.png" % backend_key))
	if int(mbt_bar_counts["bright_fill"]) < 6 or int(mbt_bar_counts["dark_track"]) < 1:
		_fail("Damaged unit (hp_ratio_bps=%d) missing expected floating HP bar fill+track above ring: %s" % [
			final_mbt_bps, str(mbt_bar_counts)
		])
		return

	# 10e. Damaged 4x4 Structure (#1 atc_command_hq) selection ring + floating HP bar check:
	var hq_x := int(hq_info.get("pos_x_cm", 2400))
	var hq_y := int(hq_info.get("pos_y_cm", 3000))
	bridge.call("submit_command", 0, 5, 0, 0, 0, hq_x, hq_y, 0, 0, PackedInt32Array([jet_id]))
	var hq_damaged := false
	for _thq in range(360):
		bridge.call("step_simulation_ticks", 1)
		hq_info = bridge.call("get_entity_summary", hq_id)
		var hq_bps := int(hq_info.get("hp_ratio_bps", 10000))
		if hq_bps > 0 and hq_bps < 10000:
			hq_damaged = true
			break
	bridge.call("submit_command", 0, 7, 0, 0, 0, 0, 0, 0, 0, PackedInt32Array([jet_id]))
	bridge.call("step_simulation_ticks", 2)
	hq_info = bridge.call("get_entity_summary", hq_id)
	var final_hq_bps := int(hq_info.get("hp_ratio_bps", 10000))
	if not hq_damaged or final_hq_bps <= 0 or final_hq_bps >= 10000:
		_fail("Failed to damage atc_command_hq via Strike Jet AttackGround splash (hp_ratio_bps=%d)" % final_hq_bps)
		return
	fsm.set_selection_explicit(PackedInt32Array([hq_id]), hq_id)
	cam.set_quantized_zoom_preset(1, true)
	cam.configure_map_bounds(SMOKE_MAP_W, SMOKE_MAP_H, Vector2i(hq_x + 600, hq_y + 600))
	match_root._sync_camera_culling_to_bridge()
	bridge.call("step_simulation_ticks", 1)
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var dmg_hq_img := vp.get_texture().get_image()
	if dmg_hq_img == null or dmg_hq_img.is_empty():
		_fail("Failed to capture damaged HQ viewport image")
		return
	dmg_hq_img.convert(Image.FORMAT_RGBA8)
	var dmg_hq_az := cam.get_camera_azimuth_cdeg()
	var dmg_hq_ring_px := _count_selection_ring_pixels(dmg_hq_img, cam, hq_world, hq_ring_scale, dmg_hq_az)
	if dmg_hq_ring_px < 6:
		_fail("Damaged HQ selection ring not visibly rendered (ring_green_px=%d)" % dmg_hq_ring_px)
		return
	var dmg_hq_bar := _count_billboard_hp_bar_pixels(dmg_hq_img, cam, hq_world, 7.60, 0.80, 6.79, 3.6, dmg_hq_az)
	if user_args.has("--save-phone-preview"):
		dmg_hq_img.save_png(reports_dir.path_join("%s_phone_20_9_damaged_hq_preview.png" % backend_key))
	if int(dmg_hq_bar["bright_fill"]) < 8 or int(dmg_hq_bar["dark_track"]) < 1:
		_fail("Damaged HQ (hp_ratio_bps=%d) missing expected floating HP bar above building: %s" % [
			final_hq_bps, str(dmg_hq_bar)
		])
		return

	# 10f. Elevated Tier-1 Plateau selection ring check (`pos_z_cm >= 250`, `world_pos.y + 0.04`):
	bridge.call("submit_command", 0, 1, 0, 0, 0, 9600, 8450, 0, 0, PackedInt32Array([rover_id]))
	bridge.call("step_simulation_ticks", 75)
	bridge.call("submit_command", 0, 1, 0, 0, 0, 9600, 9600, 0, 0, PackedInt32Array([rover_id]))
	var on_plateau := false
	var rover_info: Dictionary = {}
	for _tp in range(120):
		bridge.call("step_simulation_ticks", 1)
		rover_info = bridge.call("get_entity_summary", rover_id)
		if int(rover_info.get("pos_z_cm", 0)) >= 250 and int(rover_info.get("pos_y_cm", 0)) >= 9300:
			on_plateau = true
			break
	if not on_plateau:
		_fail("atc_hound_ew_rover failed to climb Tier-1 plateau for elevation ring gate: %s" % str(rover_info))
		return
	fsm.set_selection_explicit(PackedInt32Array([rover_id]), rover_id)
	cam.set_quantized_zoom_preset(1, true)
	cam.configure_map_bounds(
		SMOKE_MAP_W,
		SMOKE_MAP_H,
		Vector2i(int(rover_info.get("pos_x_cm", 9600)), int(rover_info.get("pos_y_cm", 9600)))
	)
	match_root._sync_camera_culling_to_bridge()
	bridge.call("step_simulation_ticks", 1)
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var plat_img := vp.get_texture().get_image()
	if plat_img == null or plat_img.is_empty():
		_fail("Failed to capture plateau unit viewport image")
		return
	plat_img.convert(Image.FORMAT_RGBA8)
	var rover_plat_world := _sim_cm_to_godot_yup(
		int(rover_info.get("pos_x_cm", 9600)),
		int(rover_info.get("pos_y_cm", 9600)),
		int(rover_info.get("pos_z_cm", 300))
	)
	var plat_ring_px := _count_selection_ring_pixels(plat_img, cam, rover_plat_world, 3.45, cam.get_camera_azimuth_cdeg())
	if plat_ring_px < 6:
		_fail("Plateau unit (pos_z_cm=%d) selection ring clipped/occluded by plateau (ring_green_px=%d)" % [
			int(rover_info.get("pos_z_cm", 0)), plat_ring_px
		])
		return

	# 10g. Full-HP Veteran Unit (`veterancy_rank >= 1`, `hp_ratio_bps == 10000`) check:
	#      Move rover_id north of vid_reactor_core ($600 >= $550, 0 weapons, out of enemy combat range),
	#      destroy vid_reactor_core to earn genuine V1 promotion at 100% HP, and verify gold veterancy
	#      pips render cleanly centered with ZERO green/red HP bar fill pixels!
	bridge.call("submit_command", 0, 1, 0, 0, 0, 14700, 12900, 0, 0, PackedInt32Array([rover_id]))
	for _tm in range(180):
		bridge.call("step_simulation_ticks", 1)
		rover_info = bridge.call("get_entity_summary", rover_id)
		var dx := int(rover_info.get("pos_x_cm", 0)) - 14700
		var dy := int(rover_info.get("pos_y_cm", 0)) - 12900
		if dx * dx + dy * dy <= 700 * 700:
			break
	var vid_pwr_id := int(bridge.call("get_owned_entity_id_by_prototype", 1, "vid_reactor_core"))
	if vid_pwr_id <= 0:
		_fail("Expected vid_reactor_core visible to promote veteran rover_id")
		return
	bridge.call("submit_command", 0, 3, 0, 0, vid_pwr_id, 0, 0, 0, 0, PackedInt32Array([rover_id]))
	var promoted_vet := false
	for _tv in range(900):
		bridge.call("step_simulation_ticks", 1)
		rover_info = bridge.call("get_entity_summary", rover_id)
		if int(rover_info.get("veterancy_rank", 0)) >= 1:
			promoted_vet = true
			break
	rover_info = bridge.call("get_entity_summary", rover_id)
	if not promoted_vet or int(rover_info.get("hp_ratio_bps", 0)) != 10000:
		_fail("Failed to promote full-HP veteran rover_id cleanly: %s" % str(rover_info))
		return
	fsm.set_selection_explicit(PackedInt32Array([rover_id]), rover_id)
	cam.set_quantized_zoom_preset(0, true)
	cam.configure_map_bounds(
		SMOKE_MAP_W,
		SMOKE_MAP_H,
		Vector2i(int(rover_info.get("pos_x_cm", 14700)), int(rover_info.get("pos_y_cm", 12900)))
	)
	match_root._sync_camera_culling_to_bridge()
	bridge.call("step_simulation_ticks", 1)
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw
	var vet_img := vp.get_texture().get_image()
	if vet_img == null or vet_img.is_empty():
		_fail("Failed to capture full-HP veteran unit viewport image")
		return
	vet_img.convert(Image.FORMAT_RGBA8)
	var vet_world := _sim_cm_to_godot_yup(
		int(rover_info.get("pos_x_cm", 14700)),
		int(rover_info.get("pos_y_cm", 12900)),
		int(rover_info.get("pos_z_cm", 0))
	)
	var vet_az := cam.get_camera_azimuth_cdeg()
	var vet_ring_px := _count_selection_ring_pixels(vet_img, cam, vet_world, 3.45, vet_az)
	var vet_bar_counts := _count_billboard_hp_bar_pixels(vet_img, cam, vet_world, 3.4, 0.68, 2.05, 2.2, vet_az)
	var vet_outer_hp_counts := _count_billboard_hp_bar_pixels(
		vet_img, cam, vet_world, 3.4, 0.68, 2.05, 2.2, vet_az,
		[0.12, 0.24, 0.34, 0.66, 0.76, 0.88]
	)
	if user_args.has("--save-phone-preview"):
		vet_img.save_png(reports_dir.path_join("%s_phone_20_9_veteran_fullhp_preview.png" % backend_key))
	if vet_ring_px < 4:
		_fail("Full-HP veteran unit missing selection ring (ring_green_px=%d)" % vet_ring_px)
		return
	if int(vet_bar_counts["gold_pips"]) < 4 or int(vet_bar_counts["bright_fill"]) > 0 or int(vet_outer_hp_counts["dark_track"]) > 0:
		_fail("Full-HP veteran unit (V%d, 100%% HP) failed clean gold-pips-only gate: all=%s outer=%s" % [
			int(rover_info.get("veterancy_rank", 0)), str(vet_bar_counts), str(vet_outer_hp_counts)
		])
		return

	print("[SMOKE_PASS] backend=%s tick=%d frames=%d sha256=%s draw_calls=%d vram_mib=%.2f hud_cov=%.3f mm_uploads=%d parity=%s" % [
		backend_key,
		final_tick,
		REQUIRED_RENDER_FRAMES,
		img_sha256,
		draws_peak,
		float(vram_peak) / (1024.0 * 1024.0),
		hud_cov,
		mm_uploads,
		str(parity_report)
	])
	quit(0)

static func _sha256_hex(data: PackedByteArray) -> String:
	var ctx := HashingContext.new()
	ctx.start(HashingContext.HASH_SHA256)
	ctx.update(data)
	return ctx.finish().hex_encode()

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

	# 8x8 structural block Pearson correlation over block luminance means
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

static func _sim_cm_to_godot_yup(x_cm: int, y_cm: int, z_cm: int) -> Vector3:
	return Vector3(
		float(x_cm) * 0.01,
		float(z_cm) * 0.01 * 0.8164966,
		float(y_cm) * 0.01
	)

static func _project_ring_uv_px(
	cam: IronHorizonCameraController,
	world_pos: Vector3,
	ring_scale: float,
	az_cdeg: int,
	u: float,
	v: float
) -> Vector2:
	var az_rad := float(az_cdeg) * (PI / 18000.0)
	var sin_a := sin(az_rad)
	var cos_a := cos(az_rad)
	var right := Vector3(cos_a * ring_scale, 0.0, -sin_a * ring_scale)
	var back := Vector3(sin_a * ring_scale, 0.0, cos_a * ring_scale)
	var pt := world_pos + Vector3(0.0, 0.07, 0.0) + right * (u - 0.5) + back * (v - 0.5)
	return cam.camera_3d.unproject_position(pt)

static func _count_selection_ring_pixels(
	img: Image,
	cam: IronHorizonCameraController,
	world_pos: Vector3,
	ring_scale: float,
	az_cdeg: int
) -> int:
	var samples := [
		Vector2(0.50, 0.865),
		Vector2(0.135, 0.50),
		Vector2(0.865, 0.50),
	]
	var count := 0
	var w := img.get_width()
	var h := img.get_height()
	for uv in samples:
		var px := _project_ring_uv_px(cam, world_pos, ring_scale, az_cdeg, uv.x, uv.y)
		var cx := int(round(px.x))
		var cy := int(round(px.y))
		for dy in range(-3, 4):
			for dx in range(-3, 4):
				var sx := cx + dx
				var sy := cy + dy
				if sx < 0 or sy < 0 or sx >= w or sy >= h:
					continue
				var c := img.get_pixel(sx, sy)
				if c.g >= 0.78 and (c.g - c.r) >= 0.25:
					count += 1
	return count

static func _count_hp_bar_pixels(
	img: Image,
	cam: IronHorizonCameraController,
	world_pos: Vector3,
	ring_scale: float,
	az_cdeg: int
) -> Dictionary:
	var bright_fill := 0
	var dark_track := 0
	var w := img.get_width()
	var h := img.get_height()
	var visited := {}
	for v in [0.025, 0.045, 0.065]:
		for u in [0.22, 0.30, 0.38, 0.47, 0.56, 0.65, 0.73]:
			var px := _project_ring_uv_px(cam, world_pos, ring_scale, az_cdeg, u, v)
			var cx := int(round(px.x))
			var cy := int(round(px.y))
			for dy in range(-2, 3):
				for dx in range(-2, 3):
					var sx := cx + dx
					var sy := cy + dy
					if sx < 0 or sy < 0 or sx >= w or sy >= h:
						continue
					var key := sy * w + sx
					if visited.has(key):
						continue
					visited[key] = true
					var c := img.get_pixel(sx, sy)
					var is_fill := (c.g >= 0.78 and (c.g - c.r) >= 0.22) or (c.r >= 0.78 and (c.r - c.b) >= 0.28)
					var is_track := (c.b > c.r + 0.02) and (c.b >= c.g) and (c.g < 0.52)
					if is_fill:
						bright_fill += 1
					elif is_track:
						dark_track += 1
	return {
		"bright_fill": bright_fill,
		"dark_track": dark_track,
	}

static func _project_billboard_uv_px(
	cam: IronHorizonCameraController,
	world_pos: Vector3,
	bar_w_m: float,
	bar_h_m: float,
	lift_y_m: float,
	fwd_bias_m: float,
	az_cdeg: int,
	u: float,
	v: float
) -> Vector2:
	var az_rad := float(az_cdeg) * (PI / 18000.0)
	var sin_a := sin(az_rad)
	var cos_a := cos(az_rad)
	var cos30 := 0.8660254
	var sin30 := 0.5
	var cam_right := Vector3(cos_a, 0.0, -sin_a)
	var cam_up := Vector3(-sin30 * sin_a, cos30, -sin30 * cos_a)
	var cam_back := Vector3(cos30 * sin_a, sin30, cos30 * cos_a)
	var pt := (
		Vector3(world_pos.x, world_pos.y + lift_y_m, world_pos.z)
		+ cam_back * (fwd_bias_m + 0.03)
		+ cam_right * ((u - 0.5) * bar_w_m)
		- cam_up * ((v - 0.5) * bar_h_m)
	)
	return cam.camera_3d.unproject_position(pt)

static func _count_billboard_hp_bar_pixels(
	img: Image,
	cam: IronHorizonCameraController,
	world_pos: Vector3,
	bar_w_m: float,
	bar_h_m: float,
	lift_y_m: float,
	fwd_bias_m: float,
	az_cdeg: int,
	u_samples: Array = [0.10, 0.22, 0.34, 0.44, 0.50, 0.56, 0.68, 0.80, 0.88, 0.91]
) -> Dictionary:
	var bright_fill := 0
	var dark_track := 0
	var gold_pips := 0
	var w := img.get_width()
	var h := img.get_height()
	var visited := {}
	for v in [0.22, 0.36, 0.50, 0.64, 0.78]:
		for u in u_samples:
			var px := _project_billboard_uv_px(cam, world_pos, bar_w_m, bar_h_m, lift_y_m, fwd_bias_m, az_cdeg, u, v)
			var cx := int(round(px.x))
			var cy := int(round(px.y))
			for dy in range(-1, 2):
				for dx in range(-1, 2):
					var sx := cx + dx
					var sy := cy + dy
					if sx < 0 or sy < 0 or sx >= w or sy >= h:
						continue
					var key := sy * w + sx
					if visited.has(key):
						continue
					visited[key] = true
					var c := img.get_pixel(sx, sy)
					var is_gold := (c.r >= 0.85) and (c.g >= 0.72) and ((c.r - c.b) >= 0.35)
					var is_fill := (not is_gold) and (
						(c.g >= 0.78 and (c.g - c.r) >= 0.22)
						or (c.r >= 0.78 and c.g < 0.75 and (c.r - c.b) >= 0.28)
					)
					var is_track := (c.b > c.r + 0.015) and (c.b >= c.g) and (c.g < 0.50)
					if is_gold:
						gold_pips += 1
					elif is_fill:
						bright_fill += 1
					elif is_track:
						dark_track += 1
	return {
		"bright_fill": bright_fill,
		"dark_track": dark_track,
		"gold_pips": gold_pips,
	}
