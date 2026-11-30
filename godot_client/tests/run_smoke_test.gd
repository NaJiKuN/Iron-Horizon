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
