extends SceneTree

## Real GPU 4-Official-Map Load, Terrain/Bridge/Water/Flood Basin, Dynamic (map_w, map_h) FoW,
## Draw-Call/VRAM Budget, and Visual Non-Black Frame Verification (`M06` Wave 1 Finale).
##
## Run via:
##   1) Vulkan Mobile (Mesa lavapipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" godot --audio-driver Dummy --rendering-method mobile --path godot_client -s res://tests/godot_map_load_smoke.gd
##   2) GLES3 Fallback (Mesa llvmpipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" env LIBGL_ALWAYS_SOFTWARE=1 godot --audio-driver Dummy --rendering-driver opengl3 --rendering-method gl_compatibility --path godot_client -s res://tests/godot_map_load_smoke.gd

const REQUIRED_FRAMES_PER_MAP: int = 64
const MAX_MID_DRAW_CALLS: int = 140
const MAX_MID_VRAM_BYTES: int = 256 * 1024 * 1024
const SAMPLE_GRID_COLS: int = 40
const SAMPLE_GRID_ROWS: int = 22

func _initialize() -> void:
	call_deferred("_run_map_smoke")

func _fail(reason: String) -> void:
	printerr("[MAP_SMOKE_FAIL] " + reason)
	quit(1)

func _run_map_smoke() -> void:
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

	var cases: Array[Dictionary] = [
		{
			"slug": "official_metro_crossing",
			"path": "res://../data/maps/official_metro_crossing.json",
			"preset": "2v2",
			"w": 192,
			"h": 192,
			"players": 4,
			"expect_bridges": true,
			"expect_water": true,
			"expect_dams": 0,
			"expect_flood_basin": false,
		},
		{
			"slug": "official_scorched_wadi",
			"path": "res://../data/maps/official_scorched_wadi.json",
			"preset": "1v1",
			"w": 128,
			"h": 128,
			"players": 2,
			"expect_bridges": false,
			"expect_water": false,
			"expect_dams": 0,
			"expect_flood_basin": false,
		},
		{
			"slug": "official_highland_hydro_dam",
			"path": "res://../data/maps/official_highland_hydro_dam.json",
			"preset": "2v2",
			"w": 192,
			"h": 192,
			"players": 4,
			"expect_bridges": true,
			"expect_water": false,
			"expect_dams": 2,
			"expect_flood_basin": true,
		},
		{
			"slug": "official_archipelago_strait",
			"path": "res://../data/maps/official_archipelago_strait.json",
			"preset": "4v4",
			"w": 256,
			"h": 256,
			"players": 8,
			"expect_bridges": true,
			"expect_water": true,
			"expect_dams": 0,
			"expect_flood_basin": false,
		},
	]

	var map_receipts: Array[Dictionary] = []

	for idx in range(cases.size()):
		var c: Dictionary = cases[idx]
		var slug: String = str(c["slug"])
		var map_path: String = str(c["path"])
		var preset: String = str(c["preset"])
		var exp_w: int = int(c["w"])
		var exp_h: int = int(c["h"])
		var exp_players: int = int(c["players"])

		if not match_root.boot_official_map(map_path, preset, 9001 + idx, true):
			_fail("boot_official_map failed for '%s' preset '%s'" % [slug, preset])
			return

		bridge.call("set_auto_step_enabled", false)
		cam.set_quantized_zoom_preset(1, true)
		match_root._sync_camera_culling_to_bridge()

		var got_w: int = int(bridge.call("map_width"))
		var got_h: int = int(bridge.call("map_height"))
		if got_w != exp_w or got_h != exp_h:
			_fail("%s dimension mismatch: got %dx%d expected %dx%d" % [slug, got_w, got_h, exp_w, exp_h])
			return

		var fow_dims: Vector2i = bridge.call("fow_texture_dimensions")
		if fow_dims != Vector2i(exp_w, exp_h):
			_fail("%s dynamic FoW texture mismatch: got %s expected %dx%d" % [slug, str(fow_dims), exp_w, exp_h])
			return

		var bridge_fow_sz: Vector2i = bridge.call("get_map_size_tiles")
		if bridge_fow_sz != Vector2i(exp_w, exp_h):
			_fail("%s get_map_size_tiles mismatch: got %s expected %dx%d" % [slug, str(bridge_fow_sz), exp_w, exp_h])
			return

		var meta: Dictionary = bridge.call("get_official_map_metadata")
		if str(meta.get("map_id", "")) != slug or int(meta.get("player_count", 0)) != exp_players:
			_fail("%s metadata mismatch: %s" % [slug, str(meta)])
			return

		var span_cnt: int = int(bridge.call("bridge_span_count"))
		if bool(c["expect_bridges"]) != (span_cnt > 0):
			_fail("%s bridge_span_count mismatch: got %d expect_bridges=%s" % [slug, span_cnt, str(c["expect_bridges"])])
			return

		var dam_cnt: int = int(bridge.call("configured_dam_count"))
		if dam_cnt != int(c["expect_dams"]):
			_fail("%s configured_dam_count mismatch: got %d expected %d" % [slug, dam_cnt, int(c["expect_dams"])])
			return

		var has_water: bool = bool(bridge.call("has_navigable_water"))
		if has_water != bool(c["expect_water"]):
			_fail("%s has_navigable_water mismatch: got %s expected %s" % [slug, str(has_water), str(c["expect_water"])])
			return

		var chunk_info: Dictionary = bridge.call("terrain_chunk_counts")
		if int(chunk_info.get("chunks_x", 0)) * 16 != exp_w or int(chunk_info.get("chunks_y", 0)) * 16 != exp_h:
			_fail("%s terrain_chunk_counts grid mismatch: %s" % [slug, str(chunk_info)])
			return
		if int(chunk_info.get("elevated_tile_count", 0)) <= 0:
			_fail("%s expected elevated terrain tiles for 24px/tier geometry: %s" % [slug, str(chunk_info)])
			return
		if bool(c["expect_bridges"]) and int(chunk_info.get("bridge_tile_count", 0)) <= 0:
			_fail("%s expected bridge tiles in terrain chunks: %s" % [slug, str(chunk_info)])
			return
		if bool(c["expect_water"]) and int(chunk_info.get("water_chunks_with_mesh", 0)) <= 0:
			_fail("%s expected water_chunks_with_mesh > 0: %s" % [slug, str(chunk_info)])
			return

		var basin_tiles: int = int(bridge.call("flood_basin_tile_count"))
		var flooded_tiles: int = 0
		if bool(c["expect_flood_basin"]):
			if basin_tiles <= 100:
				_fail("%s expected flood_basin_tile_count > 100, got %d" % [slug, basin_tiles])
				return
			# Breach dam 0 and advance sim so flood wave propagation builds live water chunk meshes
			if not bool(bridge.call("breach_hydro_dam", 0)):
				_fail("%s breach_hydro_dam(0) returned false" % slug)
				return
			if int(bridge.call("dam_breach_count")) != 1:
				_fail("%s expected dam_breach_count == 1 after breach" % slug)
				return
			bridge.call("step_simulation_ticks", 48)
			flooded_tiles = int(bridge.call("flooded_tile_count"))
			if flooded_tiles <= 0:
				_fail("%s expected flooded_tile_count > 0 after dam breach" % slug)
				return
			chunk_info = bridge.call("terrain_chunk_counts")
			if int(chunk_info.get("water_chunks_with_mesh", 0)) <= 0:
				_fail("%s expected flood water chunk meshes after breach: %s" % [slug, str(chunk_info)])
				return

		# Render >= 60 real GPU frames with deterministic AI stepping
		for f_idx in range(REQUIRED_FRAMES_PER_MAP):
			if f_idx % 4 == 0:
				bridge.call("step_simulation_ticks", 1)
			await RenderingServer.frame_post_draw

		var draw_calls: int = int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME))
		var vram_bytes: int = int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_VIDEO_MEM_USED))
		if draw_calls <= 0 or draw_calls > MAX_MID_DRAW_CALLS:
			_fail("%s Draw Calls out of budget: %d (must be 1..=%d)" % [slug, draw_calls, MAX_MID_DRAW_CALLS])
			return
		if vram_bytes <= 0 or vram_bytes >= MAX_MID_VRAM_BYTES:
			_fail("%s VRAM out of budget: %d bytes (must be < %d)" % [slug, vram_bytes, MAX_MID_VRAM_BYTES])
			return

		var img := vp.get_texture().get_image()
		if img == null or img.is_empty():
			_fail("%s captured null/empty viewport image" % slug)
			return
		img.convert(Image.FORMAT_RGBA8)
		var stats := _analyze_frame_stats(img)
		if float(stats["contrast"]) < 0.08 or int(stats["distinct_buckets"]) < 12 or float(stats["center_contrast"]) < 0.04:
			_fail("%s rendered black/monotone frame: %s" % [slug, str(stats)])
			return

		var png_path := reports_dir.path_join("%s_map_%s.png" % [backend_key, slug])
		if img.save_png(png_path) != OK:
			_fail("Failed saving PNG '%s'" % png_path)
			return

		var hashes: Dictionary = bridge.call("get_split_sub_hashes_hex")
		map_receipts.append({
			"map_id": slug,
			"preset": preset,
			"width": got_w,
			"height": got_h,
			"fow_dims": [fow_dims.x, fow_dims.y],
			"frames_rendered": REQUIRED_FRAMES_PER_MAP,
			"sim_tick": int(bridge.call("current_tick")),
			"bridge_spans": span_cnt,
			"dams_configured": dam_cnt,
			"dams_breached": int(bridge.call("dam_breach_count")),
			"flood_basin_tiles": basin_tiles,
			"flooded_tiles": flooded_tiles,
			"has_navigable_water": has_water,
			"chunk_info": chunk_info,
			"draw_calls": draw_calls,
			"vram_bytes": vram_bytes,
			"frame_stats": stats,
			"png_sha256": _sha256_file(png_path),
			"split_sub_hashes": hashes,
		})

	# Also verify raw JSON load entry point works seamlessly on official_scorched_wadi
	var raw_json_path := ProjectSettings.globalize_path("res://../data/maps/official_scorched_wadi.json").simplify_path()
	var raw_json := FileAccess.get_file_as_string(raw_json_path)
	if raw_json.is_empty() or not bool(bridge.call("load_official_map_from_json", raw_json, "1v1", 7777, true)):
		_fail("load_official_map_from_json failed on official_scorched_wadi.json")
		return
	if int(bridge.call("map_width")) != 128 or int(bridge.call("map_height")) != 128:
		_fail("load_official_map_from_json produced unexpected dimensions")
		return
	if not bool(bridge.call("configure_ai_player", 0, 2, 1)):
		_fail("configure_ai_player(0, 2, 1) failed")
		return
	bridge.call("step_simulation_ticks", 8)

	var receipt_path := reports_dir.path_join("%s_map_load_receipt.json" % backend_key)
	var receipt := {
		"backend": backend_key,
		"rendering_method": render_method,
		"viewport": [vp.size.x, vp.size.y],
		"maps_verified": map_receipts,
	}
	var fh := FileAccess.open(receipt_path, FileAccess.WRITE)
	if fh == null:
		_fail("Failed writing receipt '%s'" % receipt_path)
		return
	fh.store_string(JSON.stringify(receipt, "  "))
	fh.close()

	print("[MAP_SMOKE_PASS] backend=%s maps=%d receipt=%s" % [backend_key, map_receipts.size(), receipt_path])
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

func _sha256_file(path: String) -> String:
	var ctx := HashingContext.new()
	ctx.start(HashingContext.HASH_SHA256)
	var fh := FileAccess.open(path, FileAccess.READ)
	if fh == null:
		return ""
	while fh.get_position() < fh.get_length():
		var chunk := fh.get_buffer(65536)
		ctx.update(chunk)
	fh.close()
	return ctx.finish().hex_encode()
