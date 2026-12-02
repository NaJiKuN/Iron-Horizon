extends SceneTree

## Real GPU M09a Live `pixel_pack.pck` Mount, 9-Faction + VFX Atlas Verification,
## and 3-Faction `.vox`-Baked Sprite Render Smoke Harness.
##
## Run via:
##   1) Vulkan Mobile (Mesa lavapipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" godot --audio-driver Dummy --rendering-method mobile --path godot_client -s res://tests/godot_m09a_pixel_pack_smoke.gd
##   2) GLES3 Fallback (Mesa llvmpipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" env LIBGL_ALWAYS_SOFTWARE=1 godot --audio-driver Dummy --rendering-driver opengl3 --rendering-method gl_compatibility --path godot_client -s res://tests/godot_m09a_pixel_pack_smoke.gd

const SHOWCASE_W: int = 96
const SHOWCASE_H: int = 96
const SHOWCASE_SEED: int = 420901
const REQUIRED_FRAMES: int = 64
const MAX_MID_DRAW_CALLS: int = 140
const MAX_MID_VRAM_BYTES: int = 256 * 1024 * 1024
const MAX_PIXEL_PACK_BYTES: int = 220 * 1024 * 1024
const SAMPLE_GRID_COLS: int = 40
const SAMPLE_GRID_ROWS: int = 22

const FACTION_ATLAS_STEMS: PackedStringArray = [
	"atc_units",
	"atc_buildings",
	"atc_naval",
	"vid_units",
	"vid_buildings",
	"vid_naval",
	"hfs_units",
	"hfs_buildings",
	"hfs_naval",
]

func _initialize() -> void:
	call_deferred("_run_m09a_pixel_pack_smoke")

func _fail(reason: String) -> void:
	printerr("[M09A_SMOKE_FAIL] " + reason)
	quit(1)

func _run_m09a_pixel_pack_smoke() -> void:
	var render_method := RenderingServer.get_current_rendering_method()
	var backend_key := "vulkan_mobile"
	if render_method == "gl_compatibility":
		backend_key = "gles3"
	elif render_method != "mobile" and render_method != "forward_plus":
		_fail("Unsupported rendering method for real GPU gate: '%s' (NEVER mock with headless Dummy!)" % render_method)
		return

	var res_root := ProjectSettings.globalize_path("res://")
	var reports_dir := res_root.path_join("../target/smoke_reports").simplify_path()
	if DirAccess.make_dir_recursive_absolute(reports_dir) != OK:
		_fail("Failed to create smoke reports directory '%s'" % reports_dir)
		return

	# 1. Verify & mount external PAD `pixel_pack.pck` (`<= 220 MiB`)
	var pad_dir := res_root.path_join("android/build/pad_pixel_pack/src/main/assets").simplify_path()
	var pck_path := pad_dir.path_join("pixel_pack.pck")
	if not FileAccess.file_exists(pck_path):
		_fail("Missing external pixel_pack.pck at '%s' (run `cargo xtask pack-pad`)" % pck_path)
		return
	var pck_fh := FileAccess.open(pck_path, FileAccess.READ)
	if pck_fh == null:
		_fail("Failed to open '%s'" % pck_path)
		return
	var pck_size := pck_fh.get_length()
	pck_fh.close()
	if pck_size <= 0 or pck_size > MAX_PIXEL_PACK_BYTES:
		_fail("pixel_pack.pck size %d bytes outside (0..=%d]" % [pck_size, MAX_PIXEL_PACK_BYTES])
		return

	var mounted := ProjectSettings.load_resource_pack(pck_path, true)
	if not mounted:
		_fail("ProjectSettings.load_resource_pack('%s') returned false" % pck_path)
		return

	# 2. Verify data/asset_manifest.json pure-int schema & invariants
	var manifest_path := res_root.path_join("../data/asset_manifest.json").simplify_path()
	var manifest_raw := FileAccess.get_file_as_string(manifest_path)
	var manifest_json = JSON.parse_string(manifest_raw)
	if typeof(manifest_json) != TYPE_DICTIONARY:
		_fail("Failed to parse data/asset_manifest.json")
		return
	var manifest_dict: Dictionary = manifest_json
	var atlases_dict: Dictionary = manifest_dict.get("atlases", {})
	if atlases_dict.size() != 10:
		_fail("Expected exactly 10 entries in data/asset_manifest.json 'atlases', got %d" % atlases_dict.size())
		return
	if not manifest_dict.has("vfx_flipbook_atlas") or not manifest_dict.has("vfx_clips"):
		_fail("data/asset_manifest.json missing top-level 'vfx_flipbook_atlas' or 'vfx_clips'")
		return
	var vfx_clips_dict: Dictionary = manifest_dict.get("vfx_clips", {})
	if vfx_clips_dict.is_empty():
		_fail("data/asset_manifest.json 'vfx_clips' must not be empty")
		return

	# 3. Verify all 9 faction atlases + map_neutral_props + vfx_flipbook_atlas + LUTs load via ResourceLoader
	var loaded_textures: int = 0
	var loader := ResourceLoader
	for stem in FACTION_ATLAS_STEMS:
		var expected_max_h := 2048 if stem.ends_with("_units") else 1024
		for suffix in ["diffuse", "normal", "mask", "lut"]:
			var res_path := "res://assets_baked/pixel_packs/%s_%s.png" % [stem, suffix]
			if not loader.exists(res_path):
				_fail("ResourceLoader.exists('%s') is false after mounting pixel_pack.pck" % res_path)
				return
			var tex := loader.load(res_path) as Texture2D
			if tex == null:
				_fail("ResourceLoader.load('%s') returned null" % res_path)
				return
			var import_cfg := ConfigFile.new()
			if import_cfg.load(res_path + ".import") != OK or bool(import_cfg.get_value("params", "mipmaps/generate", true)):
				_fail("Mipmaps MUST be disabled on '%s'" % res_path)
				return
			var tex_img := tex.get_image()
			if tex_img != null and tex_img.has_mipmaps():
				_fail("Loaded Image reports mipmaps on '%s'" % res_path)
				return
			var tw := tex.get_width()
			var th := tex.get_height()
			if suffix == "lut":
				if tw != 2048 or th != 2:
					_fail("LUT '%s' expected 2048x2, got %dx%d" % [res_path, tw, th])
					return
			else:
				if tw <= 0 or tw > 2048 or th <= 0 or th > expected_max_h:
					_fail("Atlas '%s' dims %dx%d exceed <= 2048x%d" % [res_path, tw, th, expected_max_h])
					return
			loaded_textures += 1

	var vfx_atlas_path := "res://assets_baked/pixel_packs/vfx_flipbook_atlas.png"
	var vfx_lut_path := "res://assets_baked/pixel_packs/vfx_flipbook_lut.png"
	var vfx_tex := loader.load(vfx_atlas_path) as Texture2D
	var vfx_lut := loader.load(vfx_lut_path) as Texture2D
	if vfx_tex == null or vfx_lut == null:
		_fail("Failed to load vfx_flipbook_atlas or vfx_flipbook_lut via ResourceLoader")
		return
	var vfx_import := ConfigFile.new()
	var vfx_lut_import := ConfigFile.new()
	if vfx_import.load(vfx_atlas_path + ".import") != OK or bool(vfx_import.get_value("params", "mipmaps/generate", true)):
		_fail("Mipmaps MUST be disabled on vfx_flipbook_atlas")
		return
	if vfx_lut_import.load(vfx_lut_path + ".import") != OK or bool(vfx_lut_import.get_value("params", "mipmaps/generate", true)):
		_fail("Mipmaps MUST be disabled on vfx_flipbook_lut")
		return
	var vfx_img := vfx_tex.get_image()
	var vfx_lut_img := vfx_lut.get_image()
	if (vfx_img != null and vfx_img.has_mipmaps()) or (vfx_lut_img != null and vfx_lut_img.has_mipmaps()):
		_fail("Loaded Image reports mipmaps on vfx_flipbook_atlas or vfx_flipbook_lut")
		return
	if vfx_tex.get_width() <= 0 or vfx_tex.get_width() > 2048 or vfx_tex.get_height() <= 0 or vfx_tex.get_height() > 2048:
		_fail("vfx_flipbook_atlas dims %dx%d exceed <= 2048x2048" % [vfx_tex.get_width(), vfx_tex.get_height()])
		return
	if vfx_lut.get_width() != 2048 or vfx_lut.get_height() != 2:
		_fail("vfx_flipbook_lut expected 2048x2, got %dx%d" % [vfx_lut.get_width(), vfx_lut.get_height()])
		return
	loaded_textures += 2

	# 4. Boot 3-faction showcase & verify live rendering of `.vox`-baked sprites on real GPU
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

	var platform := match_root.platform_services
	var bridge := match_root.sim_bridge
	var cam := match_root.camera_rig
	if platform == null or bridge == null or cam == null:
		_fail("Missing PlatformServices, SimBridge, or CameraRig on main_match.tscn")
		return

	var pack_status := platform.mount_external_packs(PackedStringArray([pad_dir]))
	if str(pack_status.get("pixel_pack", "")) != "mounted":
		_fail("PlatformServices.mount_external_packs failed to mount pixel_pack.pck: %s" % str(pack_status))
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

	var manifest_report: Dictionary = bridge.call("get_full_roster_manifest_report")
	if not bool(manifest_report.get("ok", false)) or int(manifest_report.get("loaded_atlas_count", 0)) != 10:
		_fail("Expected 10/10 loaded atlases in manifest_report, got %s" % str(manifest_report))
		return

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
		_fail("Rendered black/monotone pixel_pack showcase frame: %s" % str(stats))
		return

	var png_path := reports_dir.path_join("%s_m09a_pixel_pack_frame.png" % backend_key)
	if img.save_png(png_path) != OK:
		_fail("Failed saving PNG '%s'" % png_path)
		return

	var receipt := {
		"backend": backend_key,
		"rendering_method": render_method,
		"seed": SHOWCASE_SEED,
		"sim_tick": int(bridge.call("current_tick")),
		"frames_rendered": REQUIRED_FRAMES,
		"pixel_pack_bytes": pck_size,
		"loaded_textures_verified": loaded_textures,
		"vfx_atlas_size_px": [vfx_tex.get_width(), vfx_tex.get_height()],
		"vfx_clips_count": vfx_clips_dict.size(),
		"draw_calls_peak": draws_peak,
		"vram_bytes_peak": vram_peak,
		"vram_mib_peak": snappedf(float(vram_peak) / (1024.0 * 1024.0), 0.01),
		"frame_stats": stats,
		"png_path": png_path,
		"split_sub_hashes": bridge.call("get_split_sub_hashes_hex"),
	}
	var receipt_path := reports_dir.path_join("%s_m09a_pixel_pack_receipt.json" % backend_key)
	var fh := FileAccess.open(receipt_path, FileAccess.WRITE)
	if fh == null:
		_fail("Failed writing receipt '%s'" % receipt_path)
		return
	fh.store_string(JSON.stringify(receipt, "  "))
	fh.close()

	print("[M09A_SMOKE_PASS] backend=%s pck_mib=%.2f textures=%d vfx=%dx%d clips=%d dc_peak=%d vram_mib=%.2f" % [
		backend_key,
		float(pck_size) / (1024.0 * 1024.0),
		loaded_textures,
		vfx_tex.get_width(),
		vfx_tex.get_height(),
		vfx_clips_dict.size(),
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
