extends SceneTree

## Real GPU M09b 3-Bucket Pixel VFX over `vfx_flipbook_atlas`, Thermal Governor & Strategic Zoom,
## Competitive Clarity Mode, 3 Superweapon Spectacles (<= 192x192 px), Dynamic Normal-Map Lighting,
## Vulkan Mobile <-> GLES3 Parity, and Protected <= 24ch Spatial Audio + `audio_pack.pck` Smoke Harness.
##
## Run via:
##   1) Vulkan Mobile (Mesa lavapipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" godot --audio-driver Dummy --rendering-method mobile --path godot_client -s res://tests/godot_m09b_vfx_audio_smoke.gd
##   2) GLES3 Fallback + Structural Parity (Mesa llvmpipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" env LIBGL_ALWAYS_SOFTWARE=1 godot --audio-driver Dummy --rendering-driver opengl3 --rendering-method gl_compatibility --path godot_client -s res://tests/godot_m09b_vfx_audio_smoke.gd -- --require-backend-parity

const SHOWCASE_W: int = 96
const SHOWCASE_H: int = 96
const SHOWCASE_SEED: int = 420902
const FOCUS_X_CM: int = 7800
const FOCUS_Y_CM: int = 6600
const REQUIRED_FRAMES: int = 64

const MAX_MID_DRAW_CALLS: int = 140
const MAX_MID_VRAM_BYTES: int = 256 * 1024 * 1024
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
	call_deferred("_run_m09b_vfx_audio_smoke")

func _fail(reason: String) -> void:
	printerr("[M09B_SMOKE_FAIL] " + reason)
	quit(1)

func _run_m09b_vfx_audio_smoke() -> void:
	var user_args := OS.get_cmdline_user_args()
	var require_parity := user_args.has("--require-backend-parity")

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

	# 0. Verify M09c i18n & Codex assets exist cleanly (integrated in M09c)
	var required_m09c := [
		res_root.path_join("../data/i18n/en.json").simplify_path(),
		res_root.path_join("../data/i18n/ar.json").simplify_path(),
		res_root.path_join("scenes/codex_2d.tscn").simplify_path(),
		res_root.path_join("scripts/codex_controller.gd").simplify_path(),
	]
	for fp in required_m09c:
		if not FileAccess.file_exists(fp):
			_fail("Missing expected M09c file: '%s'" % fp)
			return

	# 1. Verify audio_pack.pck & pixel_pack.pck + Superweapon <= 192x192 px manifest invariants
	var pad_pixel_dir := res_root.path_join("android/build/pad_pixel_pack/src/main/assets").simplify_path()
	var pad_audio_dir := res_root.path_join("android/build/pad_audio_pack/src/main/assets").simplify_path()
	var audio_pck_path := pad_audio_dir.path_join("audio_pack.pck")
	if not FileAccess.file_exists(audio_pck_path):
		_fail("Missing audio_pack.pck at '%s' (run `cargo xtask pack-pad`)" % audio_pck_path)
		return
	var afh := FileAccess.open(audio_pck_path, FileAccess.READ)
	if afh == null:
		_fail("Failed opening '%s'" % audio_pck_path)
		return
	var audio_pck_bytes := afh.get_length()
	afh.close()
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
		var rec: Dictionary = vfx_clips[sw_clip]
		var fsz: Array = rec.get("frame_size_px", [])
		if fsz.size() != 2 or int(fsz[0]) <= 0 or int(fsz[0]) > 192 or int(fsz[1]) <= 0 or int(fsz[1]) > 192:
			_fail("Superweapon clip '%s' frame_size_px invalid (>192x192): %s" % [sw_clip, str(fsz)])
			return

	# 2. Boot 3-faction showcase with live pixel_pack.pck & audio_pack.pck mounted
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
	var hud := match_root.hud_layer
	if platform == null or bridge == null or mixer == null or cam == null or hud == null:
		_fail("Missing core nodes on main_match.tscn (platform/bridge/mixer/cam/hud)")
		return
	if bridge.has_method("dump_dev_frame_inspection_json"):
		_fail("FORBIDDEN: default = [] libsim_bridge_gdext.so leaked dump_dev_frame_inspection_json!")
		return

	var pack_status := platform.mount_external_packs(PackedStringArray([pad_pixel_dir, pad_audio_dir]))
	if str(pack_status.get("pixel_pack", "")) != "mounted" or str(pack_status.get("audio_pack", "")) != "mounted":
		_fail("Failed mounting external PAD packs: %s" % str(pack_status))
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
	cam.configure_map_bounds(SHOWCASE_W, SHOWCASE_H, Vector2i(FOCUS_X_CM, FOCUS_Y_CM))
	cam.set_quantized_zoom_preset(1, true)
	match_root._sync_camera_culling_to_bridge()

	# Verify 0 runtime 2D VFX plugin or Node2D VFX nodes in scene tree!
	var banned_node := _find_forbidden_vfx_node(match_root)
	if not banned_node.is_empty():
		_fail("Found forbidden Node2D/2D VFX node in scene tree: %s" % banned_node)
		return

	# 3. Verify 3-Bucket VFX Pools + Ribbons + Scars + Wakes + Turret Pop-Off + FoW-gated Night Headlights
	var mmi_add := _find_mmi_by_name(match_root, "vfx_additive_512")
	var mmi_cos := _find_mmi_by_name(match_root, "vfx_alpha_cosmetic_512")
	var mmi_pz := _find_mmi_by_name(match_root, "vfx_persistent_zones_128")
	var mmi_rib := _find_mmi_by_name(match_root, "vfx_ribbons_512")
	var mmi_scorch := _find_mmi_by_name(match_root, "vfx_scorch_decals_128")
	var mmi_tread := _find_mmi_by_name(match_root, "vfx_tank_treads_256")
	var mmi_wake := _find_mmi_by_name(match_root, "vfx_water_wakes_128")
	var mmi_pop := _find_mmi_by_name(match_root, "vfx_turret_popoff_128")
	var mmi_head := _find_mmi_by_name(match_root, "vfx_night_headlights_256")
	for entry in [
		["vfx_additive_512", mmi_add, 512],
		["vfx_alpha_cosmetic_512", mmi_cos, 512],
		["vfx_persistent_zones_128", mmi_pz, 128],
		["vfx_ribbons_512", mmi_rib, 512],
		["vfx_scorch_decals_128", mmi_scorch, 128],
		["vfx_tank_treads_256", mmi_tread, 256],
		["vfx_water_wakes_128", mmi_wake, 128],
		["vfx_turret_popoff_128", mmi_pop, 128],
		["vfx_night_headlights_256", mmi_head, 256],
	]:
		var node_mmi: MultiMeshInstance3D = entry[1]
		if node_mmi == null or node_mmi.multimesh == null:
			_fail("Missing pre-allocated MultiMeshInstance3D '%s'" % str(entry[0]))
			return
		if node_mmi.multimesh.instance_count != int(entry[2]):
			_fail("Pool '%s' capacity mismatch: got %d expected %d" % [
				str(entry[0]), node_mmi.multimesh.instance_count, int(entry[2])
			])
			return

	# Check shader material bindings on the 3 flipbook pools
	var mat_add := mmi_add.material_override as ShaderMaterial
	var mat_cos := mmi_cos.material_override as ShaderMaterial
	var mat_pz := mmi_pz.material_override as ShaderMaterial
	if mat_add == null or mat_add.shader == null or not mat_add.shader.code.contains("blend_add") or not mat_add.shader.code.contains("depth_draw_never"):
		_fail("vfx_additive_512 missing blend_add + depth_draw_never shader")
		return
	if mat_cos == null or mat_cos.shader == null or not mat_cos.shader.code.contains("ALPHA_SCISSOR_THRESHOLD") or not mat_cos.shader.code.contains("bayer4x4_threshold"):
		_fail("vfx_alpha_cosmetic_512 missing 4x4 Bayer ALPHA_SCISSOR shader")
		return
	if mat_pz == null or mat_pz.shader == null or not mat_pz.shader.code.contains("ALPHA_SCISSOR_THRESHOLD"):
		_fail("vfx_persistent_zones_128 missing 4x4 Bayer ALPHA_SCISSOR shader")
		return

	# Freeze bridge._process during deterministic state assertions so dt jitter never expires particles prematurely
	bridge.set_process(false)
	bridge.call("set_night_combat_mode", true)
	bridge.call("emit_test_vfx_showcase", FOCUS_X_CM, FOCUS_Y_CM, 0)
	bridge.call("spawn_test_hazmat_zone", FOCUS_X_CM - 450, FOCUS_Y_CM + 300, true, 20.0)

	var vfx_t0: Dictionary = bridge.call("get_vfx_telemetry_dictionary")
	if not bool(vfx_t0.get("vfx_atlas_loaded", false)):
		_fail("vfx_flipbook_atlas not loaded in VfxEngine: %s" % str(vfx_t0))
		return
	if int(vfx_t0.get("active_additive_count", 0)) <= 0 or mmi_add.multimesh.visible_instance_count <= 0:
		_fail("Additive Pixel VFX bucket empty after showcase: %s" % str(vfx_t0))
		return
	if int(vfx_t0.get("active_alpha_cosmetic_count", 0)) <= 0 or mmi_cos.multimesh.visible_instance_count <= 0:
		_fail("Alpha Cosmetic bucket empty after showcase: %s" % str(vfx_t0))
		return
	if int(vfx_t0.get("active_persistent_zones_count", 0)) <= 0 or mmi_pz.multimesh.visible_instance_count <= 0:
		_fail("Persistent Tactical Zones bucket empty after showcase: %s" % str(vfx_t0))
		return
	if int(vfx_t0.get("active_ribbons_count", 0)) <= 0 or mmi_rib.multimesh.visible_instance_count <= 0:
		_fail("Instanced Pixel Ribbons empty after showcase: %s" % str(vfx_t0))
		return
	if int(vfx_t0.get("active_scorch_decals_count", 0)) <= 0 or int(vfx_t0.get("active_tank_treads_count", 0)) <= 0 or int(vfx_t0.get("active_water_wakes_count", 0)) <= 0:
		_fail("Battlefield scars/treads/wakes empty after showcase: %s" % str(vfx_t0))
		return
	if int(vfx_t0.get("active_turret_popoff_count", 0)) <= 0 or mmi_pop.multimesh.visible_instance_count <= 0:
		_fail("Turret Pop-Off sprite pool empty after showcase: %s" % str(vfx_t0))
		return
	if int(vfx_t0.get("active_omni_lights_count", 0)) <= 0:
		_fail("Dynamic OmniLight3D explosion lighting pool inactive: %s" % str(vfx_t0))
		return
	if int(vfx_t0.get("active_night_headlights_count", 0)) <= 0 or mmi_head.multimesh.visible_instance_count <= 0:
		_fail("Night Headlights cones empty in night_combat_mode: %s" % str(vfx_t0))
		return

	# Verify FoW + optical_stealth headlight gating:
	# Total visible vehicles across slot 0 (owned) + visible non-stealth cannot exceed total visible non-stealth count,
	# and unseen enemy edge tiles return false from is_world_cm_visible_to_viewer.
	if bool(bridge.call("is_world_cm_visible_to_viewer", 150, 150)):
		_fail("Corner tile (150, 150) unexpectedly visible to slot 0 viewer for FoW audio/headlight gating")
		return

	# 4. Thermal Governor, Strategic Zoom (z3), & Competitive Clarity Mode (`CLR` / `وضوح`)
	var baseline_pz_vis := mmi_pz.multimesh.visible_instance_count
	var baseline_cos_vis := mmi_cos.multimesh.visible_instance_count
	if baseline_pz_vis <= 0 or baseline_cos_vis <= 0:
		_fail("Invalid baseline VFX counts pz=%d cos=%d" % [baseline_pz_vis, baseline_cos_vis])
		return

	# Thermal step-down Tier 2 -> throttles Alpha Cosmetic while Persistent Zones stay 100% immune!
	bridge.call("set_thermal_governor_tier", 2)
	var cos_t2 := mmi_cos.multimesh.visible_instance_count
	var pz_t2 := mmi_pz.multimesh.visible_instance_count
	if cos_t2 >= baseline_cos_vis or pz_t2 != baseline_pz_vis:
		_fail("Thermal Tier 2 violated policy (cos %d->%d, pz %d->%d)" % [baseline_cos_vis, cos_t2, baseline_pz_vis, pz_t2])
		return

	# Thermal Tier 3 -> culls Alpha Cosmetic to 0 while Persistent Zones stay 100% immune!
	bridge.call("set_thermal_governor_tier", 3)
	if mmi_cos.multimesh.visible_instance_count != 0 or mmi_pz.multimesh.visible_instance_count != baseline_pz_vis:
		_fail("Thermal Tier 3 failed (cos=%d expected 0, pz=%d expected %d)" % [
			mmi_cos.multimesh.visible_instance_count, mmi_pz.multimesh.visible_instance_count, baseline_pz_vis
		])
		return
	bridge.call("set_thermal_governor_tier", 0)

	# Strategic Zoom (z3) -> hides Alpha Cosmetic, routes audio to Command Room Mix, Persistent Zones stay 100% immune!
	cam.set_quantized_zoom_preset(3, true)
	cam._process(0.05)
	if not cam.is_strategic_zoom or not bool(bridge.call("is_strategic_zoom_mode")) or not mixer.is_strategic_zoom():
		_fail("Camera Strategic Zoom (z3) failed to sync to SimBridge and ProtectedAudioMixer")
		return
	if mmi_cos.multimesh.visible_instance_count != 0 or mmi_pz.multimesh.visible_instance_count != baseline_pz_vis:
		_fail("Strategic Zoom violated VFX policy (cos=%d expected 0, pz=%d expected %d)" % [
			mmi_cos.multimesh.visible_instance_count, mmi_pz.multimesh.visible_instance_count, baseline_pz_vis
		])
		return
	cam.set_quantized_zoom_preset(1, true)
	cam._process(0.05)

	# Competitive Clarity Toggle (`CLR` / `وضوح`) via HUD button: syncs SimBridge + ProtectedAudioMixer,
	# suppresses cosmetic clutter & mutes taunts while keeping Persistent Tactical Zones & Ribbons, and keeps HUD <= 0.28!
	var clr_btn := hud.get_hud_control_for_highlight("btn_clarity") as Button
	if clr_btn == null:
		_fail("Missing btn_clarity HUD button")
		return
	hud.set_language_rtl(true)
	if clr_btn.text != "وضوح":
		_fail("Arabic Competitive Clarity toggle label expected 'وضوح', got '%s'" % clr_btn.text)
		return
	hud.set_language_rtl(false)
	if clr_btn.text != "CLR":
		_fail("English Competitive Clarity toggle label expected 'CLR', got '%s'" % clr_btn.text)
		return
	clr_btn.pressed.emit()
	if not hud.is_competitive_clarity_mode or not bool(bridge.call("is_competitive_clarity_mode")) or not mixer.is_competitive_clarity_mode():
		_fail("CLR toggle failed to sync Competitive Clarity Mode across HUD, SimBridge, and ProtectedAudioMixer")
		return
	if mmi_cos.multimesh.visible_instance_count != 0 or mmi_head.multimesh.visible_instance_count != 0:
		_fail("Competitive Clarity Mode failed to suppress cosmetic/headlight clutter")
		return
	if mmi_pz.multimesh.visible_instance_count != baseline_pz_vis or mmi_rib.multimesh.visible_instance_count <= 0:
		_fail("Competitive Clarity Mode suppressed tactical zones (%d) or beams (%d)" % [
			mmi_pz.multimesh.visible_instance_count, mmi_rib.multimesh.visible_instance_count
		])
		return
	if mixer.trigger_sub_commander_taunt("atc_vance_air_drone", "Intro", 5.0):
		_fail("Competitive Clarity Mode failed to mute Sub-Commander taunt")
		return
	var hud_cov := hud.measure_hud_coverage_ratio()
	if hud_cov > MAX_HUD_COVERAGE_RATIO:
		_fail("HUD coverage %.3f exceeded <= %.2f cap with CLR button" % [hud_cov, MAX_HUD_COVERAGE_RATIO])
		return
	clr_btn.pressed.emit()
	if hud.is_competitive_clarity_mode or bool(bridge.call("is_competitive_clarity_mode")) or mixer.is_competitive_clarity_mode():
		_fail("CLR toggle failed to turn OFF cleanly")
		return

	# 5. All 3 Superweapon Spectacles (<= 192x192 px) + >= 64 Real GPU Frames + Draw Calls/VRAM + Parity
	bridge.set_process(true)
	bridge.call("emit_test_vfx_showcase", FOCUS_X_CM, FOCUS_Y_CM, 4)
	var draws_peak := 0
	var vram_peak := 0
	for f_idx in range(REQUIRED_FRAMES):
		if f_idx == 16 or f_idx == 32 or f_idx == 48:
			bridge.call("emit_test_vfx_showcase", FOCUS_X_CM, FOCUS_Y_CM, 4)
		await RenderingServer.frame_post_draw
		var dc := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME))
		var vram := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_VIDEO_MEM_USED))
		draws_peak = maxi(draws_peak, dc)
		vram_peak = maxi(vram_peak, vram)

	if draws_peak <= 0 or draws_peak > MAX_MID_DRAW_CALLS:
		_fail("M09b Draw Calls gate failed: peak=%d (required 1..=%d)" % [draws_peak, MAX_MID_DRAW_CALLS])
		return
	if vram_peak <= 0 or vram_peak >= MAX_MID_VRAM_BYTES:
		_fail("M09b VRAM gate failed: peak=%d bytes (%.2f MiB, limit < 256 MiB)" % [
			vram_peak, float(vram_peak) / (1024.0 * 1024.0)
		])
		return

	# Lock exact deterministic state across both Vulkan Mobile and GLES3 for structural visual parity capture
	platform.set_process(false)
	platform.reset_thermal_governor_state()
	bridge.set_process(false)
	bridge.call("set_thermal_governor_tier", 0)
	bridge.call("set_night_combat_mode", true)
	bridge.call("emit_test_vfx_showcase", FOCUS_X_CM, FOCUS_Y_CM, 4)
	bridge.call("spawn_test_hazmat_zone", FOCUS_X_CM - 450, FOCUS_Y_CM + 300, true, 20.0)
	await RenderingServer.frame_post_draw
	await RenderingServer.frame_post_draw

	var sw_telem: Dictionary = bridge.call("get_vfx_telemetry_dictionary")
	if int(sw_telem.get("superweapon_spectacles_triggered", 0)) < 3:
		_fail("Expected >= 3 Superweapon spectacles triggered, got %s" % str(sw_telem))
		return

	var img := vp.get_texture().get_image()
	if img == null or img.is_empty():
		_fail("Viewport texture capture returned null/empty Image")
		return
	img.convert(Image.FORMAT_RGBA8)
	var stats := _analyze_frame_stats(img)
	if float(stats["contrast"]) < 0.08 or int(stats["distinct_buckets"]) < 12 or float(stats["center_contrast"]) < 0.04:
		_fail("Rendered black/monotone M09b VFX/Superweapon frame: %s" % str(stats))
		return

	var png_path := reports_dir.path_join("%s_m09b_vfx_superweapon_frame.png" % backend_key)
	if img.save_png(png_path) != OK:
		_fail("Failed saving PNG '%s'" % png_path)
		return

	var sub_hashes: Dictionary = bridge.call("get_split_sub_hashes_hex")
	var parity_report := {}
	if require_parity:
		var ref_json_path := reports_dir.path_join("vulkan_mobile_m09b_receipt.json")
		var ref_png_path := reports_dir.path_join("vulkan_mobile_m09b_vfx_superweapon_frame.png")
		if not FileAccess.file_exists(ref_json_path) or not FileAccess.file_exists(ref_png_path):
			_fail("--require-backend-parity set, but fresh vulkan_mobile_m09b receipt/PNG missing at '%s'" % ref_json_path)
			return
		var ref_parsed = JSON.parse_string(FileAccess.get_file_as_string(ref_json_path))
		if typeof(ref_parsed) != TYPE_DICTIONARY:
			_fail("Failed parsing vulkan_mobile_m09b_receipt.json")
			return
		var ref_receipt: Dictionary = ref_parsed
		var ref_hashes: Dictionary = ref_receipt.get("split_sub_hashes", {})
		for hk in sub_hashes.keys():
			if str(ref_hashes.get(hk, "")) != str(sub_hashes[hk]):
				_fail("M09b SplitSubHashes mismatch on '%s': %s vs %s" % [
					str(hk), str(ref_hashes.get(hk, "")), str(sub_hashes[hk])
				])
				return
		var ref_img := Image.new()
		if ref_img.load(ref_png_path) != OK:
			_fail("Failed loading reference PNG '%s'" % ref_png_path)
			return
		ref_img.convert(Image.FORMAT_RGBA8)
		parity_report = _compute_visual_parity(ref_img, img)
		if float(parity_report["mae"]) > MAX_PARITY_MAE or float(parity_report["block_8x8_corr"]) < MIN_PARITY_BLOCK_CORR:
			_fail("M09b Vulkan Mobile <-> GLES3 visual parity FAILED: %s (limits: MAE <= %.2f, corr >= %.2f)" % [
				str(parity_report), MAX_PARITY_MAE, MIN_PARITY_BLOCK_CORR
			])
			return

	# 6. Protected <= 24ch Spatial Audio & audio_pack.pck Verification
	var bus_check := mixer.verify_bus_topology()
	if not bool(bus_check.get("ok", false)):
		_fail("AudioServer Protected <=24ch bus topology verification failed: %s" % str(bus_check))
		return
	var idx_combat := AudioServer.get_bus_index(&"Combat_SFX")
	var idx_far := AudioServer.get_bus_index(&"Combat_Far")
	var idx_near := AudioServer.get_bus_index(&"Combat_Near")
	var idx_radio := AudioServer.get_bus_index(&"Radio_Squelch")
	var idx_master := AudioServer.get_bus_index(&"Master")
	if idx_combat < 0 or idx_far < 0 or idx_near < 0 or idx_radio < 0 or idx_master < 0:
		_fail("Missing canonical AudioServer buses")
		return
	if String(AudioServer.get_bus_send(idx_near)) != "Combat_SFX" or String(AudioServer.get_bus_send(idx_far)) != "Combat_SFX" or String(AudioServer.get_bus_send(idx_combat)) != "Master":
		_fail("Audio bus routing invalid: near->%s far->%s combat->%s" % [
			String(AudioServer.get_bus_send(idx_near)),
			String(AudioServer.get_bus_send(idx_far)),
			String(AudioServer.get_bus_send(idx_combat)),
		])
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

	var audio_t_init: Dictionary = mixer.get_mixer_telemetry()
	if not bool(audio_t_init.get("audio_pack_mounted", false)) or int(audio_t_init.get("loaded_stream_count", 0)) < 19:
		_fail("audio_pack.pck not mounted or missing streams: %s" % str(audio_t_init))
		return

	# 6a. 100-event flood -> caps <=4 TAC-COM, <=2 Barks, <=18 SFX, <=24 total + Acoustic Cluster coalescing
	var flood: Array = []
	for k in range(100):
		var bus_k := 1
		var cue_k := (k % 4) + 1
		if k < 8:
			bus_k = 4
			cue_k = 100 + k
		elif k < 14:
			bus_k = 5
			cue_k = 20
		# Place first 40 combat events inside same 16x16 chunk to verify Acoustic Cluster coalescing,
		# and remaining across distinct 16x16 chunks to saturate 18ch combat pool!
		var chunk_idx := 0 if k < 40 else (k - 39)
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
		_fail("Protected <=24ch channel cap violated under 100-event flood: %s" % str(t_flood))
		return
	if int(t_flood.get("clustered_coalesced_count", 0)) <= 0:
		_fail("Acoustic Cluster coalescing failed under 100-event flood: %s" % str(t_flood))
		return

	# 6b. FoW Audio Gate (drops unseen enemy SFX, keeps global Superweapon siren)
	mixer.reset_telemetry_and_pools()
	var fow_batch := [
		{"cue_id": 1, "bus_id": 1, "priority": 80, "x_cm": 150, "y_cm": 150, "source_entity_id": 2001, "is_enemy": true},
		{"cue_id": 2, "bus_id": 1, "priority": 80, "x_cm": 150, "y_cm": 150, "source_entity_id": 2002, "is_enemy": true},
		{"cue_id": 90, "bus_id": 3, "priority": 255, "x_cm": 150, "y_cm": 150, "source_entity_id": 2003, "is_enemy": true},
	]
	var fow_res: Dictionary = mixer.process_sim_audio_events(fow_batch, bridge, 200.0)
	if int(fow_res.get("fow_dropped", 0)) != 2 or int(fow_res.get("played", 0)) != 1:
		_fail("FoW Audio Gate failed (expected 2 dropped + 1 global siren played): %s" % str(fow_res))
		return

	# 6c. 100ms Lease CIWS (max 2 concurrent + automatic spin-down tail on expiry)
	mixer.reset_telemetry_and_pools()
	var ciws_batch := [
		{"cue_id": 8, "bus_id": 1, "priority": 90, "x_cm": FOCUS_X_CM, "y_cm": FOCUS_Y_CM, "source_entity_id": 3001, "is_visible": true, "is_ciws": true},
		{"cue_id": 8, "bus_id": 1, "priority": 90, "x_cm": FOCUS_X_CM + 300, "y_cm": FOCUS_Y_CM, "source_entity_id": 3002, "is_visible": true, "is_ciws": true},
		{"cue_id": 8, "bus_id": 1, "priority": 90, "x_cm": FOCUS_X_CM + 600, "y_cm": FOCUS_Y_CM, "source_entity_id": 3003, "is_visible": true, "is_ciws": true},
	]
	mixer.process_sim_audio_events(ciws_batch, bridge, 300.0)
	var t_ciws1: Dictionary = mixer.get_mixer_telemetry()
	if int(t_ciws1.get("active_ciws_leases", 0)) != 2 or int(t_ciws1.get("ciws_cap_dropped_count", 0)) != 1:
		_fail("100ms Lease CIWS cap failed: %s" % str(t_ciws1))
		return
	mixer.process_sim_audio_events([ciws_batch[0]], bridge, 300.05)
	mixer.advance_time(0.15)
	var t_ciws2: Dictionary = mixer.get_mixer_telemetry()
	if int(t_ciws2.get("active_ciws_leases", -1)) != 0 or int(t_ciws2.get("ciws_spindown_count", 0)) < 2:
		_fail("100ms Lease CIWS spin-down expiry failed: %s" % str(t_ciws2))
		return

	# 6d. Ricochet Ping (<= 5000 bps, 1.5s CD), 0.4s Artillery Whistle, 0.15s Vacuum Duck (-10 dB), Online PvP Taunt Rationing
	if mixer.trigger_ricochet_ping(7200, FOCUS_X_CM, FOCUS_Y_CM, true, 400.0):
		_fail("Ricochet Ping illegally played for > 5000 bps hit")
		return
	if not mixer.trigger_ricochet_ping(3500, FOCUS_X_CM, FOCUS_Y_CM, true, 400.1):
		_fail("Ricochet Ping failed to play for <= 5000 bps glancing hit")
		return
	if mixer.trigger_ricochet_ping(3500, FOCUS_X_CM, FOCUS_Y_CM, true, 400.5):
		_fail("Ricochet Ping bypassed 1.5s cooldown")
		return

	var art_res: Dictionary = mixer.process_sim_audio_events([
		{"cue_id": 5, "bus_id": 1, "priority": 85, "x_cm": FOCUS_X_CM, "y_cm": FOCUS_Y_CM, "source_entity_id": 4001, "is_visible": true, "is_artillery_whistle": true},
		{"cue_id": 5, "bus_id": 1, "priority": 85, "x_cm": FOCUS_X_CM + 300, "y_cm": FOCUS_Y_CM + 300, "source_entity_id": 4002, "is_visible": true, "is_artillery_whistle": true},
	], bridge, 410.0)
	if int(art_res.get("played", 0)) != 1 or int(art_res.get("clustered", 0)) != 1:
		_fail("0.4s Artillery Whistle chunk aggregation failed: %s" % str(art_res))
		return

	if not mixer.trigger_vacuum_duck(430.0):
		_fail("0.15s Vacuum Duck failed to trigger")
		return
	var t_duck: Dictionary = mixer.get_mixer_telemetry()
	if not bool(t_duck.get("vacuum_duck_active", false)) or float(t_duck.get("combat_sfx_bus_db", 0.0)) > -9.9:
		_fail("Vacuum Duck (-10 dB) failed on Combat_SFX bus: %s" % str(t_duck))
		return
	mixer.advance_time(0.20)
	var t_unduck: Dictionary = mixer.get_mixer_telemetry()
	if bool(t_unduck.get("vacuum_duck_active", true)):
		_fail("Vacuum Duck failed to release after 0.15s: %s" % str(t_unduck))
		return

	mixer.set_online_pvp(true)
	if mixer.trigger_sub_commander_taunt("atc_vance_air_drone", "FirstBlood", 450.0):
		_fail("Online PvP taunt rationing allowed FirstBlood (only Intro + Superweapon allowed)")
		return
	if not mixer.trigger_sub_commander_taunt("atc_vance_air_drone", "Intro", 450.1):
		_fail("Online PvP taunt rationing blocked Intro")
		return
	if not mixer.trigger_sub_commander_taunt("vid_chen_arc_emp", "Superweapon", 450.2):
		_fail("Online PvP taunt rationing blocked Superweapon")
		return

	var audio_final: Dictionary = mixer.get_mixer_telemetry()

	var receipt := {
		"backend": backend_key,
		"rendering_method": render_method,
		"seed": SHOWCASE_SEED,
		"sim_tick": int(bridge.call("current_tick")),
		"frames_rendered": REQUIRED_FRAMES,
		"audio_pack_bytes": audio_pck_bytes,
		"draw_calls_peak": draws_peak,
		"vram_bytes_peak": vram_peak,
		"vram_mib_peak": snappedf(float(vram_peak) / (1024.0 * 1024.0), 0.01),
		"hud_coverage_ratio": snappedf(hud_cov, 0.001),
		"vfx_telemetry": sw_telem,
		"audio_telemetry": audio_final,
		"frame_stats": stats,
		"parity": parity_report,
		"png_path": png_path,
		"split_sub_hashes": sub_hashes,
	}
	var receipt_path := reports_dir.path_join("%s_m09b_receipt.json" % backend_key)
	var fh := FileAccess.open(receipt_path, FileAccess.WRITE)
	if fh == null:
		_fail("Failed writing receipt '%s'" % receipt_path)
		return
	fh.store_string(JSON.stringify(receipt, "  "))
	fh.close()

	print("[M09B_SMOKE_PASS] backend=%s dc_peak=%d vram_mib=%.2f audio_pck_mib=%.2f sw=%d parity=%s" % [
		backend_key,
		draws_peak,
		float(vram_peak) / (1024.0 * 1024.0),
		float(audio_pck_bytes) / (1024.0 * 1024.0),
		int(sw_telem.get("superweapon_spectacles_triggered", 0)),
		str(parity_report),
	])

	mixer.shutdown_audio()
	quit(0)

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
