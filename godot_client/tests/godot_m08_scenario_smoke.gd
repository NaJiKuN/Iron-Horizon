extends SceneTree

## Real GPU M08 ScenarioRunner, Campaign/Challenge Mission Select (EN + AR RTL),
## Tutorial Highlight Ring, TAC-COM Banner, Objectives Tracker, and 7-Scenario Boot Smoke Harness.
##
## Run via:
##   1) Vulkan Mobile (Mesa lavapipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" godot --audio-driver Dummy --rendering-method mobile --path godot_client -s res://tests/godot_m08_scenario_smoke.gd
##   2) GLES3 Fallback (Mesa llvmpipe):
##      xvfb-run -a -s "-screen 0 2400x1080x24" env LIBGL_ALWAYS_SOFTWARE=1 godot --audio-driver Dummy --rendering-driver opengl3 --rendering-method gl_compatibility --path godot_client -s res://tests/godot_m08_scenario_smoke.gd

const REQUIRED_FRAMES: int = 64
const MAX_MID_DRAW_CALLS: int = 140
const MAX_MID_VRAM_BYTES: int = 256 * 1024 * 1024
const MAX_HUD_COVERAGE_RATIO: float = 0.28
const SAMPLE_GRID_COLS: int = 40
const SAMPLE_GRID_ROWS: int = 22

const EXPECTED_SCENARIOS: PackedStringArray = [
	"tutorial_00",
	"camp_atc_01",
	"camp_vid_01",
	"camp_hfs_01",
	"chal_air_bastion",
	"chal_iron_juggernaut",
	"chal_swarm_frontier",
]

func _initialize() -> void:
	call_deferred("_run_m08_scenario_smoke")

func _fail(reason: String) -> void:
	printerr("[M08_SMOKE_FAIL] " + reason)
	quit(1)

func _run_m08_scenario_smoke() -> void:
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
	root.add_child(match_root)

	var bridge := match_root.sim_bridge
	var cam := match_root.camera_rig
	var hud := match_root.hud_layer
	if bridge == null or cam == null or hud == null:
		_fail("Missing SimBridge, CameraRig, or HudLayer on main_match.tscn")
		return
	if bridge.has_method("dump_dev_frame_inspection_json"):
		_fail("FORBIDDEN: default = [] staged libsim_bridge_gdext.so leaked dump_dev_frame_inspection_json!")
		return

	# Default auto_boot_on_ready must stay on vertical_slice (run_smoke_test.gd contract)
	if bool(bridge.call("is_scenario_active")):
		_fail("Default auto-boot unexpectedly entered scenario mode instead of vertical_slice")
		return

	var overlay := hud.get_scenario_overlay()
	if overlay == null:
		_fail("Missing IronHorizonScenarioHudOverlay on HudLayer")
		return

	# 1. Verify list_scenarios_metadata() has all 7 scenarios & Mission Select Menu works in AR RTL + EN
	var catalog: Array = bridge.call("list_scenarios_metadata")
	if catalog.size() != 7:
		_fail("Expected 7 scenarios in list_scenarios_metadata(), got %d" % catalog.size())
		return
	var seen_ids: Dictionary = {}
	for entry_raw in catalog:
		var entry: Dictionary = entry_raw
		seen_ids[str(entry.get("scenario_id", ""))] = true
	for req_id in EXPECTED_SCENARIOS:
		if not seen_ids.has(req_id):
			_fail("Missing expected scenario '%s' from list_scenarios_metadata()" % req_id)
			return

	hud.open_mission_select()
	if not overlay.is_mission_select_open():
		_fail("Mission Select modal failed to open")
		return

	# Verify Arabic RTL localization in Mission Select modal
	hud.set_language_rtl(true)
	for _fa in range(4):
		await RenderingServer.frame_post_draw
	if not overlay._mission_modal_title.text.contains("الحملة"):
		_fail("Mission Select modal missing Arabic RTL title, got '%s'" % overlay._mission_modal_title.text)
		return
	var ar_menu_png := reports_dir.path_join("%s_m08_mission_select_ar.png" % backend_key)
	var ar_img := vp.get_texture().get_image()
	if ar_img == null or ar_img.is_empty():
		_fail("Failed capturing AR Mission Select screenshot")
		return
	ar_img.convert(Image.FORMAT_RGBA8)
	if ar_img.save_png(ar_menu_png) != OK:
		_fail("Failed saving '%s'" % ar_menu_png)
		return

	# Switch back to EN LTR & select tutorial_00
	hud.set_language_rtl(false)
	overlay.select_mission_by_id("tutorial_00")
	for _fe in range(4):
		await RenderingServer.frame_post_draw
	var modal_rect: Rect2 = overlay._mission_modal_panel.get_global_rect()
	if modal_rect.size.x < 600.0 or modal_rect.size.y < 380.0 or modal_rect.position.x < 100.0 or modal_rect.position.y < 40.0:
		_fail("Mission Select modal poorly sized or not centered: %s" % str(modal_rect))
		return
	var en_menu_png := reports_dir.path_join("%s_m08_mission_select_en.png" % backend_key)
	var en_img := vp.get_texture().get_image()
	if en_img == null or en_img.is_empty():
		_fail("Failed capturing EN Mission Select screenshot")
		return
	en_img.convert(Image.FORMAT_RGBA8)
	if en_img.save_png(en_menu_png) != OK:
		_fail("Failed saving '%s'" % en_menu_png)
		return

	# 2. Launch tutorial_00 directly from the Mission Select modal
	if not overlay.launch_selected_mission():
		_fail("launch_selected_mission() failed for tutorial_00")
		return
	if overlay.is_mission_select_open():
		_fail("Mission Select modal remained open after launching scenario")
		return
	if not bool(bridge.call("is_scenario_active")) or str(bridge.call("active_scenario_id")) != "tutorial_00":
		_fail("tutorial_00 failed to register as active scenario")
		return

	bridge.call("set_auto_step_enabled", false)
	cam.set_quantized_zoom_preset(1, true)
	match_root._sync_camera_culling_to_bridge()

	# Step to tick 10 so tutorial_00 opening trigger fires (btn_mcr highlight + TACCOM_TUT_00_DEPLOY_MCR)
	bridge.call("step_simulation_ticks", 10)
	# Retire Vulkan Mobile frames-in-flight command buffers from the previous match before sampling steady-state VRAM.
	for _retire in range(3):
		await RenderingServer.frame_post_draw

	var draws_peak := 0
	var vram_peak := 0
	for _f in range(REQUIRED_FRAMES):
		await RenderingServer.frame_post_draw
		var dc := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME))
		var vram := int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_VIDEO_MEM_USED))
		draws_peak = maxi(draws_peak, dc)
		vram_peak = maxi(vram_peak, vram)

	if draws_peak <= 0 or draws_peak > MAX_MID_DRAW_CALLS:
		_fail("tutorial_00 Draw Calls out of budget: peak=%d (must be 1..=%d)" % [draws_peak, MAX_MID_DRAW_CALLS])
		return
	if vram_peak <= 0 or vram_peak >= MAX_MID_VRAM_BYTES:
		_fail("tutorial_00 VRAM out of budget: peak=%d bytes (%.2f MiB, limit < 256 MiB)" % [
			vram_peak, float(vram_peak) / (1024.0 * 1024.0)
		])
		return

	var sh: Dictionary = bridge.call("get_scenario_hud_dictionary")
	if not bool(sh.get("active", false)):
		_fail("get_scenario_hud_dictionary reports active=false during tutorial_00")
		return
	if str(sh.get("highlight_control_id", "")) != "btn_mcr":
		_fail("Expected tutorial_00 tick 10 highlight_control_id='btn_mcr', got '%s'" % str(sh.get("highlight_control_id", "")))
		return
	if str(sh.get("last_tac_com_cue_key", "")) != "TACCOM_TUT_00_DEPLOY_MCR":
		_fail("Expected tutorial_00 cue 'TACCOM_TUT_00_DEPLOY_MCR', got '%s'" % str(sh.get("last_tac_com_cue_key", "")))
		return
	if not overlay._objectives_panel.visible:
		_fail("ScenarioObjectivesPanel not visible during tutorial_00")
		return
	var obj_rect: Rect2 = overlay._objectives_panel.get_global_rect()
	if obj_rect.size.x < 180.0 or obj_rect.size.y < 36.0 or obj_rect.position.x < 1200.0 or obj_rect.end.x > 2400.0:
		_fail("ScenarioObjectivesPanel layout rect invalid: %s" % str(obj_rect))
		return
	if not overlay._taccom_banner.visible:
		_fail("ScenarioTacComBanner not visible after PlayTacComCue")
		return
	var tac_rect: Rect2 = overlay._taccom_banner.get_global_rect()
	if tac_rect.size.x < 300.0 or tac_rect.size.y > 120.0 or tac_rect.position.x < 300.0:
		_fail("ScenarioTacComBanner layout rect invalid (vertical strip?): %s" % str(tac_rect))
		return
	if overlay._highlight_ring.mouse_filter != Control.MOUSE_FILTER_IGNORE:
		_fail("TutorialHighlightRing MUST use MOUSE_FILTER_IGNORE so clicks pass through!")
		return
	if not overlay._highlight_ring.active:
		_fail("TutorialHighlightRing not active on btn_mcr")
		return
	var btn_mcr_ctrl := hud.get_hud_control_for_highlight("btn_mcr")
	if btn_mcr_ctrl == null or not overlay._highlight_ring.target_rect.encloses(btn_mcr_ctrl.get_global_rect()):
		_fail("TutorialHighlightRing rect %s does not enclose btn_mcr rect %s" % [
			str(overlay._highlight_ring.target_rect),
			str(btn_mcr_ctrl.get_global_rect() if btn_mcr_ctrl != null else Rect2()),
		])
		return

	var cov := hud.measure_hud_coverage_ratio()
	if cov > MAX_HUD_COVERAGE_RATIO:
		_fail("Scenario HUD coverage %.3f exceeded <= %.2f cap" % [cov, MAX_HUD_COVERAGE_RATIO])
		return

	var tut_img := vp.get_texture().get_image()
	if tut_img == null or tut_img.is_empty():
		_fail("Failed capturing tutorial_00 live frame")
		return
	tut_img.convert(Image.FORMAT_RGBA8)
	var stats := _analyze_frame_stats(tut_img)
	if float(stats["contrast"]) < 0.08 or int(stats["distinct_buckets"]) < 12 or float(stats["center_contrast"]) < 0.04:
		_fail("tutorial_00 rendered black/monotone scene: %s" % str(stats))
		return
	var tut_png := reports_dir.path_join("%s_m08_tutorial_live.png" % backend_key)
	if tut_img.save_png(tut_png) != OK:
		_fail("Failed saving '%s'" % tut_png)
		return

	# 3. Execute live Deploy MCR command -> verify objective completion & highlight advances to btn_pwr
	var mcr_id := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_command_mcr"))
	if mcr_id <= 0:
		_fail("Missing atc_command_mcr in tutorial_00")
		return
	bridge.call("submit_command", 0, 15, 0, mcr_id, 0, 0, 0, 0, 0, PackedInt32Array([mcr_id]))
	bridge.call("step_simulation_ticks", 35)
	for _f2 in range(4):
		await RenderingServer.frame_post_draw
	var sh_after: Dictionary = bridge.call("get_scenario_hud_dictionary")
	if str(sh_after.get("highlight_control_id", "")) != "btn_pwr":
		_fail("Expected highlight to advance to 'btn_pwr' after MCR deploy, got '%s'" % str(sh_after.get("highlight_control_id", "")))
		return
	var objs_after: Array = sh_after.get("objectives", [])
	if objs_after.size() < 2 or int((objs_after[0] as Dictionary).get("state", 0)) != 2 or int((objs_after[1] as Dictionary).get("state", 0)) != 1:
		_fail("Expected obj_deploy_mcr=Completed(2) & obj_build_power=Active(1), got %s" % str(objs_after))
		return

	# 4. Boot and step all remaining 6 scenarios cleanly via main_match.boot_scenario()
	var booted_scenarios: Array[Dictionary] = [
		{
			"scenario_id": "tutorial_00",
			"draw_calls_peak": draws_peak,
			"vram_bytes_peak": vram_peak,
			"hud_coverage": snappedf(cov, 0.001),
		}
	]
	for sid in EXPECTED_SCENARIOS:
		if sid == "tutorial_00":
			continue
		if not match_root.boot_scenario(sid):
			_fail("main_match.boot_scenario('%s') failed" % sid)
			return
		bridge.call("set_auto_step_enabled", false)
		cam.set_quantized_zoom_preset(1, true)
		match_root._sync_camera_culling_to_bridge()
		if str(bridge.call("active_scenario_id")) != sid:
			_fail("active_scenario_id mismatch after boot '%s': got '%s'" % [sid, str(bridge.call("active_scenario_id"))])
			return
		bridge.call("step_simulation_ticks", 16)
		for _retire2 in range(3):
			await RenderingServer.frame_post_draw
		var s_dc_peak := 0
		var s_vram_peak := 0
		for _fs in range(4):
			await RenderingServer.frame_post_draw
			s_dc_peak = maxi(s_dc_peak, int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME)))
			s_vram_peak = maxi(s_vram_peak, int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_VIDEO_MEM_USED)))
		if s_dc_peak <= 0 or s_dc_peak > MAX_MID_DRAW_CALLS:
			_fail("Scenario '%s' Draw Calls out of budget: %d" % [sid, s_dc_peak])
			return
		if s_vram_peak <= 0 or s_vram_peak >= MAX_MID_VRAM_BYTES:
			_fail("Scenario '%s' VRAM out of budget: %d bytes" % [sid, s_vram_peak])
			return
		var s_cov := hud.measure_hud_coverage_ratio()
		if s_cov > MAX_HUD_COVERAGE_RATIO:
			_fail("Scenario '%s' HUD coverage %.3f > %.2f" % [sid, s_cov, MAX_HUD_COVERAGE_RATIO])
			return
		var s_hud: Dictionary = bridge.call("get_scenario_hud_dictionary")
		if not bool(s_hud.get("active", false)) or int(s_hud.get("objective_count", 0)) <= 0:
			_fail("Scenario '%s' scenario_hud inactive or empty: %s" % [sid, str(s_hud)])
			return
		booted_scenarios.append({
			"scenario_id": sid,
			"draw_calls_peak": s_dc_peak,
			"vram_bytes_peak": s_vram_peak,
			"hud_coverage": snappedf(s_cov, 0.001),
			"highlight_control_id": str(s_hud.get("highlight_control_id", "")),
			"last_tac_com_cue_key": str(s_hud.get("last_tac_com_cue_key", "")),
		})

	var receipt := {
		"backend": backend_key,
		"rendering_method": render_method,
		"viewport": [vp.size.x, vp.size.y],
		"tutorial_stats": stats,
		"tutorial_png": tut_png,
		"mission_select_ar_png": ar_menu_png,
		"mission_select_en_png": en_menu_png,
		"scenarios_verified": booted_scenarios,
	}
	var receipt_path := reports_dir.path_join("%s_m08_scenario_receipt.json" % backend_key)
	var fh := FileAccess.open(receipt_path, FileAccess.WRITE)
	if fh == null:
		_fail("Failed writing receipt '%s'" % receipt_path)
		return
	fh.store_string(JSON.stringify(receipt, "  "))
	fh.close()

	print("[M08_SMOKE_PASS] backend=%s scenarios=%d tut_dc=%d tut_vram_mib=%.2f tut_cov=%.3f" % [
		backend_key,
		booted_scenarios.size(),
		draws_peak,
		float(vram_peak) / (1024.0 * 1024.0),
		cov,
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
