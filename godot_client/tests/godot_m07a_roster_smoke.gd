extends SceneTree

## Real GPU M07a 3-Faction (`ATC`, `VID`, `HFS`), 9 Sub-Commander, 149/149 Canonical Entity,
## and 10-Logical-Atlas Verification Smoke Harness.
##
## Run via:
##   1) Vulkan Mobile (Mesa lavapipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" godot --audio-driver Dummy --rendering-method mobile --path godot_client -s res://tests/godot_m07a_roster_smoke.gd
##   2) GLES3 Fallback (Mesa llvmpipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" env LIBGL_ALWAYS_SOFTWARE=1 godot --audio-driver Dummy --rendering-driver opengl3 --rendering-method gl_compatibility --path godot_client -s res://tests/godot_m07a_roster_smoke.gd

const SHOWCASE_W: int = 96
const SHOWCASE_H: int = 96
const SHOWCASE_SEED: int = 420701
const REQUIRED_FRAMES: int = 64
const MAX_MID_DRAW_CALLS: int = 140
const MAX_MID_VRAM_BYTES: int = 256 * 1024 * 1024
const SAMPLE_GRID_COLS: int = 40
const SAMPLE_GRID_ROWS: int = 22

func _initialize() -> void:
	call_deferred("_run_m07a_roster_smoke")

func _fail(reason: String) -> void:
	printerr("[M07A_SMOKE_FAIL] " + reason)
	quit(1)

func _run_m07a_roster_smoke() -> void:
	var render_method := RenderingServer.get_current_rendering_method()
	var backend_key := "vulkan_mobile"
	if render_method == "gl_compatibility":
		backend_key = "gles3"
	elif render_method != "mobile" and render_method != "forward_plus":
		_fail("Unsupported rendering method for real GPU gate: '%s' (NEVER mock with headless Dummy!)" % render_method)
		return

	var reports_dir := ProjectSettings.globalize_path("res://").path_join("../target/smoke_reports").simplify_path()
	if DirAccess.make_dir_recursive_absolute(reports_dir) != OK:
		_fail("Failed to create smoke reports directory '%s'" % reports_dir)
		return

	var vp := root.get_viewport()
	vp.size = Vector2i(2400, 1080)
	RenderingServer.viewport_set_update_mode(root.get_viewport_rid(), RenderingServer.VIEWPORT_UPDATE_ALWAYS)

	var scene_res := load("res://scenes/main_match.tscn") as PackedScene
	if scene_res == null:
		_fail("Failed to load res://scenes/main_match.tscn")
		return

	var match_root := scene_res.instantiate() as IronHorizonMainMatch
	match_root.auto_boot_on_ready = false
	root.add_child(match_root)

	var bridge := match_root.sim_bridge
	var cam := match_root.camera_rig
	if bridge == null or cam == null:
		_fail("Missing SimBridge or CameraRig on main_match.tscn")
		return
	if bridge.has_method("dump_dev_frame_inspection_json"):
		_fail("FORBIDDEN: default = [] staged libsim_bridge_gdext.so leaked dump_dev_frame_inspection_json!")
		return

	if not match_root.boot_full_roster_showcase(
		SHOWCASE_W,
		SHOWCASE_H,
		SHOWCASE_SEED,
		"atc_sterling_helion_def",
		"vid_chen_arc_emp",
		"hfs_nyx_ew_chameleon"
	):
		_fail("boot_full_roster_showcase failed")
		return

	bridge.call("set_auto_step_enabled", false)
	cam.set_quantized_zoom_preset(1, true)
	match_root._sync_camera_culling_to_bridge()

	# 1. Verify 149/149 AssetManifest & 3-Faction / 9-Sub-Commander metadata report
	var manifest_report: Dictionary = bridge.call("get_full_roster_manifest_report")
	if not bool(manifest_report.get("ok", false)):
		_fail("get_full_roster_manifest_report failed: %s" % str(manifest_report))
		return
	if int(manifest_report.get("faction_count", 0)) != 3:
		_fail("Expected 3 factions, got %s" % str(manifest_report))
		return
	if int(manifest_report.get("structure_count", 0)) != 48 or int(manifest_report.get("unit_count", 0)) != 87 or int(manifest_report.get("neutral_sub_count", 0)) != 14:
		_fail("Expected 48 structures + 87 units + 14 neutral/sub, got %s" % str(manifest_report))
		return
	if int(manifest_report.get("total_canonical_entities", 0)) != 149 or int(manifest_report.get("manifest_entity_count", 0)) != 149:
		_fail("Expected 149/149 canonical & manifest entities, got %s" % str(manifest_report))
		return
	if int(manifest_report.get("sub_commander_count", 0)) != 9 or int(manifest_report.get("doctrine_count", 0)) != 9 or int(manifest_report.get("general_power_count", 0)) != 8:
		_fail("Expected 9 sub-commanders + 9 doctrines + 8 general powers, got %s" % str(manifest_report))
		return
	if int(manifest_report.get("loaded_atlas_count", 0)) != 10:
		_fail("Expected all 10/10 logical atlases loaded, got %s" % str(manifest_report))
		return
	var missing_arr: Array = manifest_report.get("missing_manifest_entities", [])
	var overflow_arr: Array = manifest_report.get("lut_overflow_entities", [])
	if not missing_arr.is_empty() or not overflow_arr.is_empty():
		_fail("Manifest missing=%s overflow=%s" % [str(missing_arr), str(overflow_arr)])
		return

	# 2. Verify all 149 entities & all 9 Sub-Commanders spawn and resolve valid LUT bounds
	var spawn_audit: Dictionary = bridge.call("verify_all_9_sub_commanders_and_149_spawns")
	if not bool(spawn_audit.get("ok", false)):
		_fail("verify_all_9_sub_commanders_and_149_spawns failed: %s" % str(spawn_audit))
		return
	if int(spawn_audit.get("max_lut_frame_idx", 9999)) > 2047:
		_fail("LUT frame index overflow > 2047: %s" % str(spawn_audit))
		return

	# 3. Verify live spawned showcase entities from ALL 3 factions + Heroes + Naval
	var live_checks := [
		[0, "atc_command_hq"],
		[0, "atc_cmdr_solis"],
		[0, "atc_helios_citadel_tank"],
		[0, "atc_trident_laser_corvette"],
		[1, "vid_command_hq"],
		[1, "vid_marshal_volkov"],
		[1, "vid_magnetar_arc_colossus"],
		[1, "vid_storm_arc_frigate"],
		[2, "hfs_command_hq"],
		[2, "hfs_zero_trace"],
		[2, "hfs_eclipse_holo_tank"],
		[2, "hfs_hydra_drone_barge"],
	]
	for item in live_checks:
		var slot: int = int(item[0])
		var proto: String = str(item[1])
		var eid := int(bridge.call("get_owned_entity_id_by_prototype", slot, proto))
		if eid <= 0:
			_fail("Missing live spawned showcase entity slot=%d proto='%s'" % [slot, proto])
			return

	# 4. Also verify runtime Sub-Commander reconfiguration across all 9 Sub-Commanders
	var sc_ids: Array = manifest_report.get("sub_commander_ids", [])
	if sc_ids.size() != 9:
		_fail("Expected 9 sub_commander_ids, got %s" % str(sc_ids))
		return
	for sc_raw in sc_ids:
		var sc_id: String = str(sc_raw)
		var slot := 0 if sc_id.begins_with("atc_") else (1 if sc_id.begins_with("vid_") else 2)
		if not bool(bridge.call("configure_ai_player_with_sub_commander", slot, 2, 0, sc_id)):
			_fail("configure_ai_player_with_sub_commander failed for '%s'" % sc_id)
			return

	# 5. Render >= 64 REAL GPU frames while stepping simulation ticks
	var draws_peak := 0
	var vram_peak := 0
	for f_idx in range(REQUIRED_FRAMES):
		if f_idx % 4 == 0:
			bridge.call("step_simulation_ticks", 1)
		await RenderingServer.frame_post_draw
		var dc := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME))
		var vram := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_VIDEO_MEM_USED))
		draws_peak = maxi(draws_peak, dc)
		vram_peak = maxi(vram_peak, vram)

	if draws_peak <= 0 or draws_peak > MAX_MID_DRAW_CALLS:
		_fail("Draw Calls gate failed: peak=%d (required 1..=%d)" % [draws_peak, MAX_MID_DRAW_CALLS])
		return
	if vram_peak <= 0 or vram_peak >= MAX_MID_VRAM_BYTES:
		_fail("VRAM gate failed: peak=%d bytes (%.2f MiB, limit < 256 MiB)" % [vram_peak, float(vram_peak) / (1024.0 * 1024.0)])
		return

	var img := vp.get_texture().get_image()
	if img == null or img.is_empty():
		_fail("Viewport capture returned null/empty Image")
		return
	img.convert(Image.FORMAT_RGBA8)
	var stats := _analyze_frame_stats(img)
	if float(stats["contrast"]) < 0.08 or int(stats["distinct_buckets"]) < 12 or float(stats["center_contrast"]) < 0.04:
		_fail("Rendered black/monotone showcase frame: %s" % str(stats))
		return

	var png_path := reports_dir.path_join("%s_m07a_roster_frame.png" % backend_key)
	if img.save_png(png_path) != OK:
		_fail("Failed saving PNG '%s'" % png_path)
		return

	var receipt := {
		"backend": backend_key,
		"rendering_method": render_method,
		"seed": SHOWCASE_SEED,
		"sim_tick": int(bridge.call("current_tick")),
		"frames_rendered": REQUIRED_FRAMES,
		"viewport": [vp.size.x, vp.size.y],
		"draw_calls_peak": draws_peak,
		"vram_bytes_peak": vram_peak,
		"vram_mib_peak": snappedf(float(vram_peak) / (1024.0 * 1024.0), 0.01),
		"manifest_report": manifest_report,
		"spawn_audit": spawn_audit,
		"frame_stats": stats,
		"png_path": png_path,
		"split_sub_hashes": bridge.call("get_split_sub_hashes_hex"),
	}
	var receipt_path := reports_dir.path_join("%s_m07a_roster_receipt.json" % backend_key)
	var fh := FileAccess.open(receipt_path, FileAccess.WRITE)
	if fh == null:
		_fail("Failed writing receipt '%s'" % receipt_path)
		return
	fh.store_string(JSON.stringify(receipt, "  "))
	fh.close()

	print("[M07A_SMOKE_PASS] backend=%s atlases=%d entities=%d sub_cmdrs=%d dc_peak=%d vram_mib=%.2f" % [
		backend_key,
		int(manifest_report.get("loaded_atlas_count", 0)),
		int(manifest_report.get("total_canonical_entities", 0)),
		int(manifest_report.get("sub_commander_count", 0)),
		draws_peak,
		float(vram_peak) / (1024.0 * 1024.0),
	])
	quit(0)

func _analyze_frame_stats(img: Image) -> Dictionary:
	var w := img.get_width()
	var h := img.get_height()
	var min_luma := 1.0
	var max_luma := 0.0
	var sum_luma := 0.0
	var center_min := 1.0
	var center_max := 0.0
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
			if px > w / 5 and px < (w * 4) / 5 and py > h / 5 and py < (h * 4) / 5:
				center_min = minf(center_min, luma)
				center_max = maxf(center_max, luma)
			var bkey := (int(col.r * 15.0) << 8) | (int(col.g * 15.0) << 4) | int(col.b * 15.0)
			buckets[bkey] = true
	return {
		"min_luma": snappedf(min_luma, 0.0001),
		"max_luma": snappedf(max_luma, 0.0001),
		"mean_luma": snappedf(sum_luma / float(total), 0.0001),
		"contrast": snappedf(max_luma - min_luma, 0.0001),
		"center_contrast": snappedf(center_max - center_min, 0.0001),
		"distinct_buckets": buckets.size(),
	}
