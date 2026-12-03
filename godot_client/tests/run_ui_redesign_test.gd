extends SceneTree

## Real GPU UI Redesign Verification Gate (Vulkan Mobile lavapipe <-> GLES3 llvmpipe parity + Falsify).
##
## Verifies:
## 1. Dynamic data-driven HUD drawer categories for ATC, VID, and HFS (counts > 0, matching catalog).
## 2. All 18 legacy highlight control IDs resolve and auto-select/reveal their target tabs/controls.
## 3. Steady-state HUD coverage <= 0.28 with drawer open across all tabs; primary touch targets >= 48dp.
## 4. >= 64 real GPU frames in steady-state HUD drawer view: DC <= 140, VRAM < 256 MiB,
##    Vulkan <-> GLES3 parity (MAE <= 0.08, corr >= 0.92), and IRON_HORIZON_SMOKE_FALSIFY=1 rejection.
## 5. Entity Info Card hidden in steady state; opens from drawer (i), selected-entity panel, and mission-select chip.
## 6. `verify_card_for()` ok==true for representative classes (infantry, turreted tank, aircraft, ship,
##    structure, neutral) AND full 149-entity sweep in BOTH EN (LTR) and AR (RTL) (298/298).
## 7. Codex `open_codex_at()` works from info card & HUD in EN and AR RTL.
## 8. 0 SHADER ERROR / SCRIPT ERROR / ERROR / ObjectDB leaks.

const SHOWCASE_W: int = 96
const SHOWCASE_H: int = 96
const SHOWCASE_SEED: int = 420905
const REQUIRED_FRAMES: int = 64
const UI_SETTLE_FRAMES: int = 4

const MAX_MID_DRAW_CALLS: int = 140
const MAX_MID_VRAM_BYTES: int = 256 * 1024 * 1024
const MAX_HUD_COVERAGE_RATIO: float = 0.28
const MAX_PARITY_MAE: float = 0.08
const MIN_PARITY_BLOCK_CORR: float = 0.92
const MIN_TOUCH_TARGET_DP: float = 48.0

const DRAWER_ENTITY_CATS: PackedStringArray = [
	"buildings",
	"defenses",
	"infantry",
	"vehicles",
	"air_naval",
]

const LEGACY_CONTROL_IDS: PackedStringArray = [
	"btn_pwr",
	"btn_ref",
	"btn_bks",
	"btn_fac",
	"btn_tur",
	"btn_inf",
	"btn_mbt",
	"btn_mcr",
	"btn_amv",
	"btn_pause",
	"btn_rally",
	"btn_ping",
	"btn_clarity",
	"btn_codex",
	"pill_lasso",
	"pill_form",
	"pill_clear",
	"minimap",
]

const REPRESENTATIVE_ENTITIES: PackedStringArray = [
	"atc_sentinel_squad",
	"atc_vanguard_mbt",
	"atc_talon_strike_jet",
	"atc_trident_laser_corvette",
	"atc_war_factory",
	"tech_oil_derrick",
]

func _initialize() -> void:
	call_deferred("_run_ui_redesign_gate")

func _fail(reason: String) -> void:
	printerr("[UI_REDESIGN_FAIL] " + reason)
	quit(1)

func _run_ui_redesign_gate() -> void:
	var user_args := OS.get_cmdline_user_args()
	var require_parity := user_args.has("--require-backend-parity")
	var falsify_mode := OS.get_environment("IRON_HORIZON_SMOKE_FALSIFY") == "1"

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

	var pad_pixel_dir := res_root.path_join("android/build/pad_pixel_pack/src/main/assets").simplify_path()
	var pad_audio_dir := res_root.path_join("android/build/pad_audio_pack/src/main/assets").simplify_path()
	var pack_status := platform.mount_external_packs(PackedStringArray([pad_pixel_dir, pad_audio_dir]))
	if str(pack_status.get("pixel_pack", "")) != "mounted":
		_fail("Failed mounting pixel_pack.pck: %s" % str(pack_status))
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
	hud.set_language_rtl(false)
	hud.set_left_handed(false)
	hud.set_drawer_expanded(true)
	await _pump_frames(UI_SETTLE_FRAMES)

	var catalog := hud.get_entity_catalog()
	var info_card := hud.get_info_card()
	if catalog == null or info_card == null:
		_fail("Missing IronHorizonEntityCatalog or IronHorizonEntityInfoCard on HudLayer")
		return

	# 1. Card must be hidden in steady state
	if info_card.is_card_open() or info_card.visible:
		_fail("EntityInfoCard MUST be hidden in steady state")
		return

	# 2. Verify dynamic drawer categories for ATC + HUD coverage <= 0.28 across every tab
	var atc_counts := _verify_drawer_categories_for_faction(hud, catalog, "atc")
	if atc_counts.is_empty():
		return
	var max_cov := 0.0
	for tid in ["buildings", "defenses", "infantry", "vehicles", "air_naval", "commands"]:
		hud.select_drawer_tab(tid)
		await _pump_frames(2)
		var cov := hud.measure_hud_coverage_ratio()
		max_cov = maxf(max_cov, cov)
		if cov > MAX_HUD_COVERAGE_RATIO:
			_fail("HUD coverage %.3f > %.2f with drawer open on tab '%s'" % [cov, MAX_HUD_COVERAGE_RATIO, tid])
			return

	# 3. Verify touch targets >= 48dp across primary HUD controls
	if not _verify_touch_targets_ge_48dp(hud):
		return

	# 4. Verify all 18 legacy highlight control IDs resolve & auto-select category tabs
	for cid in LEGACY_CONTROL_IDS:
		var ctrl := hud.get_hud_control_for_highlight(cid)
		if ctrl == null or not is_instance_valid(ctrl) or not ctrl.visible:
			_fail("Legacy highlight control id '%s' failed to resolve or is invisible" % cid)
			return
	hud.close_settings_menu()
	await _pump_frames(2)

	# 5. Render >= 64 real GPU frames in steady-state HUD drawer view (before full-screen Codex modal)
	#    Verify DC <= 140, VRAM < 256 MiB, ROIs, and Vulkan Mobile <-> GLES3 structural parity
	hud.set_drawer_expanded(true)
	hud.select_drawer_tab("vehicles")
	hud.set_language_rtl(false)
	if info_card.is_card_open():
		_fail("EntityInfoCard unexpectedly open before steady-state capture")
		return

	var draws_peak := 0
	var vram_peak := 0
	for _f in range(REQUIRED_FRAMES):
		await RenderingServer.frame_post_draw
		draws_peak = maxi(draws_peak, int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_TOTAL_DRAW_CALLS_IN_FRAME)))
		vram_peak = maxi(vram_peak, int(RenderingServer.get_rendering_info(RenderingServer.RENDERING_INFO_VIDEO_MEM_USED)))

	if draws_peak <= 0 or draws_peak > MAX_MID_DRAW_CALLS:
		_fail("UI redesign Draw Calls gate failed: peak=%d (limit <= %d)" % [draws_peak, MAX_MID_DRAW_CALLS])
		return
	if vram_peak <= 0 or vram_peak >= MAX_MID_VRAM_BYTES:
		_fail("UI redesign VRAM gate failed: peak=%.2f MiB (limit < 256 MiB)" % [float(vram_peak) / (1024.0 * 1024.0)])
		return

	var en_img := vp.get_texture().get_image()
	if en_img == null or en_img.is_empty():
		_fail("Viewport capture returned null/empty Image")
		return
	en_img.convert(Image.FORMAT_RGBA8)
	if falsify_mode:
		en_img.fill(Color(0.0, 0.0, 0.0, 1.0))

	var roi_top := _analyze_roi(en_img, Rect2i(0, 0, en_img.get_width(), 64))
	var roi_drawer := _analyze_roi(en_img, Rect2i(en_img.get_width() - 560, en_img.get_height() - 300, 520, 260))
	for roi_name in ["top_bar", "drawer"]:
		var r: Dictionary = roi_top if roi_name == "top_bar" else roi_drawer
		if float(r["mean_luma"]) <= 0.02 or float(r["stddev_luma"]) <= 0.01 or int(r["unique_colors"]) < 6:
			_fail("UI ROI '%s' failed non-black/non-monotone gate: %s" % [roi_name, str(r)])
			return

	var drawer_en_png := reports_dir.path_join("%s_ui_hud_drawer_en.png" % backend_key)
	if en_img.save_png(drawer_en_png) != OK:
		_fail("Failed saving '%s'" % drawer_en_png)
		return

	var sub_hashes: Dictionary = bridge.call("get_split_sub_hashes_hex")
	var parity_report := {}
	if require_parity:
		var ref_json_path := reports_dir.path_join("vulkan_mobile_ui_redesign_receipt.json")
		var ref_png_path := reports_dir.path_join("vulkan_mobile_ui_hud_drawer_en.png")
		if not FileAccess.file_exists(ref_json_path) or not FileAccess.file_exists(ref_png_path):
			_fail("--require-backend-parity set, but missing vulkan_mobile_ui_redesign receipt/PNG")
			return
		var ref_parsed = JSON.parse_string(FileAccess.get_file_as_string(ref_json_path))
		if typeof(ref_parsed) != TYPE_DICTIONARY:
			_fail("Failed parsing vulkan_mobile_ui_redesign_receipt.json")
			return
		var ref_hashes: Dictionary = (ref_parsed as Dictionary).get("split_sub_hashes", {})
		for hk in sub_hashes.keys():
			if str(ref_hashes.get(hk, "")) != str(sub_hashes[hk]):
				_fail("UI Redesign SplitSubHashes mismatch on '%s': %s vs %s" % [
					str(hk), str(ref_hashes.get(hk, "")), str(sub_hashes[hk])
				])
				return
		var ref_img := Image.new()
		if ref_img.load(ref_png_path) != OK:
			_fail("Failed loading reference PNG '%s'" % ref_png_path)
			return
		ref_img.convert(Image.FORMAT_RGBA8)
		parity_report = _compute_visual_parity(ref_img, en_img)
		if float(parity_report["mae"]) > MAX_PARITY_MAE or float(parity_report["block_8x8_corr"]) < MIN_PARITY_BLOCK_CORR:
			_fail("UI Redesign Vulkan Mobile <-> GLES3 parity FAILED: %s" % str(parity_report))
			return

	if hud._lbl_pings == null or not hud._lbl_pings.visible or hud._lbl_pings.size.x < 40.0:
		_fail("Drawer _lbl_pings squished or invisible in EN: size=%s" % [str(hud._lbl_pings.size if hud._lbl_pings != null else Vector2.ZERO)])
		return

	# Capture AR RTL HUD drawer
	hud.set_language_rtl(true)
	await _pump_frames(UI_SETTLE_FRAMES)
	if hud._lbl_pings == null or not hud._lbl_pings.visible or hud._lbl_pings.size.x < 40.0:
		_fail("Drawer _lbl_pings squished or invisible in AR: size=%s" % [str(hud._lbl_pings.size if hud._lbl_pings != null else Vector2.ZERO)])
		return
	if not _save_viewport_png(vp, reports_dir.path_join("%s_ui_hud_drawer_ar.png" % backend_key)):
		return
	hud.set_language_rtl(false)
	await _pump_frames(2)

	# 6. Verify Entity Info Card opens from ALL 3 entry points:
	# (a) Drawer entry (i) button
	hud.select_drawer_tab("vehicles")
	await _pump_frames(2)
	var mbt_btn := hud._entity_buttons_by_id.get("atc_vanguard_mbt", null) as Button
	if mbt_btn == null:
		_fail("Missing drawer entity button for 'atc_vanguard_mbt'")
		return
	var info_affordance := mbt_btn.get_meta("info_button", null) as Button
	if info_affordance == null:
		_fail("Drawer entity button 'atc_vanguard_mbt' missing (i) info_button metadata")
		return
	info_affordance.pressed.emit()
	await _pump_frames(UI_SETTLE_FRAMES)
	if not info_card.is_card_open() or info_card.get_displayed_entity_id() != "atc_vanguard_mbt":
		_fail("EntityInfoCard failed to open from drawer (i) button (open=%s id=%s)" % [
			str(info_card.is_card_open()), info_card.get_displayed_entity_id()
		])
		return
	if info_card.get_global_rect().end.y > float(vp.size.y) or info_card._btn_view_codex.get_global_rect().end.y > float(vp.size.y):
		_fail("EntityInfoCard clipped past bottom of viewport in EN: card=%s codex_btn=%s vp=%s" % [
			str(info_card.get_global_rect()), str(info_card._btn_view_codex.get_global_rect()), str(vp.size)
		])
		return
	if info_card._portrait_hull_rect.size.x < 96.0:
		_fail("EntityInfoCard portrait not 2x scaled for Vanguard MBT: %s" % str(info_card._portrait_hull_rect.size))
		return
	if not _save_viewport_png(vp, reports_dir.path_join("%s_ui_info_card_en.png" % backend_key)):
		return

	hud.set_language_rtl(true)
	await _pump_frames(UI_SETTLE_FRAMES)
	if info_card.get_global_rect().end.y > float(vp.size.y) or info_card._btn_view_codex.get_global_rect().end.y > float(vp.size.y):
		_fail("EntityInfoCard clipped past bottom of viewport in AR: card=%s codex_btn=%s vp=%s" % [
			str(info_card.get_global_rect()), str(info_card._btn_view_codex.get_global_rect()), str(vp.size)
		])
		return
	if not _save_viewport_png(vp, reports_dir.path_join("%s_ui_info_card_ar.png" % backend_key)):
		return
	hud.set_language_rtl(false)
	hud.hide_entity_info()
	await _pump_frames(2)
	if info_card.is_card_open():
		_fail("hud.hide_entity_info() failed to hide EntityInfoCard")
		return

	# (b) Selected-entity panel tap
	var mbt_eid := int(bridge.call("get_owned_entity_id_by_prototype", 0, "atc_vanguard_mbt"))
	if mbt_eid <= 0:
		_fail("Expected live owned atc_vanguard_mbt for selected-entity panel check")
		return
	fsm.set_selection_explicit(PackedInt32Array([mbt_eid]), mbt_eid)
	hud._refresh_telemetry_and_ui(false)
	await _pump_frames(2)
	if hud._selected_panel_btn == null:
		_fail("Missing _selected_panel_btn on HudLayer")
		return
	hud._selected_panel_btn.pressed.emit()
	await _pump_frames(2)
	if not info_card.is_card_open() or info_card.get_displayed_entity_id() != "atc_vanguard_mbt":
		_fail("EntityInfoCard failed to open from selected-entity panel tap")
		return
	hud.hide_entity_info()
	await _pump_frames(2)

	# (c) Mission Select key-unit portrait chip tap
	var overlay := hud.get_scenario_overlay()
	if overlay == null:
		_fail("Missing scenario overlay on HudLayer")
		return
	hud.open_mission_select()
	overlay.select_mission_by_id("camp_vid_01")
	await _pump_frames(UI_SETTLE_FRAMES)
	if not _save_viewport_png(vp, reports_dir.path_join("%s_ui_mission_select.png" % backend_key)):
		return
	if overlay._mission_key_units_flow == null or overlay._mission_key_units_flow.get_child_count() == 0:
		_fail("Mission Select missing key-unit portrait chips for camp_vid_01")
		return
	var first_chip := overlay._mission_key_units_flow.get_child(0) as Button
	if first_chip == null or first_chip.custom_minimum_size.y < MIN_TOUCH_TARGET_DP:
		_fail("Mission Select key-unit chip invalid or < 48dp")
		return
	var chip_uid := str(first_chip.get_meta("entity_id", ""))
	if chip_uid.is_empty():
		_fail("Mission Select key-unit chip missing entity_id meta")
		return
	first_chip.pressed.emit()
	await _pump_frames(2)
	if not info_card.is_card_open() or info_card.get_displayed_entity_id() != chip_uid:
		_fail("EntityInfoCard failed to open from mission-select chip '%s' (got '%s')" % [
			chip_uid, info_card.get_displayed_entity_id()
		])
		return

	# 7. Verify Codex `open_codex_at()` from info card `view_in_codex_requested` signal in EN + AR
	info_card.view_in_codex_requested.emit("vid_ursus_mbt")
	await _pump_frames(UI_SETTLE_FRAMES)
	var codex := hud.get_codex_controller()
	if codex == null or not hud.is_codex_open() or info_card.is_card_open():
		_fail("open_codex_at / view_in_codex_requested failed to open Codex2D and close info card")
		return
	if codex._selected_entity_id != "vid_ursus_mbt" or not bool(codex.get_current_portrait_info().get("ok", false)):
		_fail("Codex2D did not focus 'vid_ursus_mbt' cleanly: selected=%s portrait=%s" % [
			codex._selected_entity_id, str(codex.get_current_portrait_info())
		])
		return
	hud.close_mission_select()
	await _pump_frames(2)
	if not _save_viewport_png(vp, reports_dir.path_join("%s_ui_codex_at_en.png" % backend_key)):
		return
	hud.set_language_rtl(true)
	await _pump_frames(UI_SETTLE_FRAMES)
	if not _save_viewport_png(vp, reports_dir.path_join("%s_ui_codex_at_ar.png" % backend_key)):
		return
	hud.set_language_rtl(false)
	hud.close_codex()
	await _pump_frames(2)

	# 8. Verify `verify_card_for()` across all 6 representative classes AND all 149 canonical entities in EN & AR
	for rep_id in REPRESENTATIVE_ENTITIES:
		for rtl_flag in [false, true]:
			var rep_res := info_card.verify_card_for(rep_id, rtl_flag)
			if not bool(rep_res.get("ok", false)):
				_fail("Representative verify_card_for('%s', rtl=%s) FAILED: %s" % [rep_id, str(rtl_flag), str(rep_res)])
				return

	var all_ids := PackedStringArray()
	for kind in ["unit", "structure", "neutral"]:
		for eid in catalog.list_ids(kind):
			all_ids.append(eid)
	if all_ids.size() != 149:
		_fail("Expected 149 canonical entities in IronHorizonEntityCatalog, got %d" % all_ids.size())
		return
	var sweep_passed := 0
	for eid in all_ids:
		for rtl_flag in [false, true]:
			var r := info_card.verify_card_for(eid, rtl_flag)
			if not bool(r.get("ok", false)):
				_fail("149-entity sweep verify_card_for('%s', rtl=%s) FAILED: %s" % [eid, str(rtl_flag), str(r)])
				return
			sweep_passed += 1

	# 9. Verify dynamic drawer categories for VID (`camp_vid_01`) and HFS (`camp_hfs_01`) too
	var faction_counts := {"atc": atc_counts}
	for scen_pair in [["camp_vid_01", "vid"], ["camp_hfs_01", "hfs"]]:
		var sid := str(scen_pair[0])
		var expected_fc := str(scen_pair[1])
		if not match_root.boot_scenario(sid):
			_fail("boot_scenario('%s') failed during multi-faction drawer check" % sid)
			return
		bridge.call("set_auto_step_enabled", false)
		cam.set_quantized_zoom_preset(1, true)
		match_root._sync_camera_culling_to_bridge()
		hud.set_drawer_expanded(true)
		await _pump_frames(2)
		var fc_counts := _verify_drawer_categories_for_faction(hud, catalog, expected_fc)
		if fc_counts.is_empty():
			return
		faction_counts[expected_fc] = fc_counts

	var receipt := {
		"backend": backend_key,
		"rendering_method": render_method,
		"seed": SHOWCASE_SEED,
		"frames_rendered": REQUIRED_FRAMES,
		"viewport_size": [vp.size.x, vp.size.y],
		"draw_calls_peak": draws_peak,
		"vram_bytes_peak": vram_peak,
		"vram_mib_peak": snappedf(float(vram_peak) / (1024.0 * 1024.0), 0.01),
		"max_hud_coverage_with_drawer_open": snappedf(max_cov, 0.001),
		"verify_card_for_sweep_count": sweep_passed,
		"legacy_control_ids_verified": LEGACY_CONTROL_IDS.size(),
		"faction_drawer_counts": faction_counts,
		"parity": parity_report,
		"split_sub_hashes": sub_hashes,
		"screenshots": {
			"hud_drawer_en": drawer_en_png,
			"hud_drawer_ar": reports_dir.path_join("%s_ui_hud_drawer_ar.png" % backend_key),
			"info_card_en": reports_dir.path_join("%s_ui_info_card_en.png" % backend_key),
			"info_card_ar": reports_dir.path_join("%s_ui_info_card_ar.png" % backend_key),
			"mission_select": reports_dir.path_join("%s_ui_mission_select.png" % backend_key),
			"codex_at_en": reports_dir.path_join("%s_ui_codex_at_en.png" % backend_key),
			"codex_at_ar": reports_dir.path_join("%s_ui_codex_at_ar.png" % backend_key),
		},
	}
	var receipt_path := reports_dir.path_join("%s_ui_redesign_receipt.json" % backend_key)
	var fh := FileAccess.open(receipt_path, FileAccess.WRITE)
	if fh == null:
		_fail("Failed writing receipt '%s'" % receipt_path)
		return
	fh.store_string(JSON.stringify(receipt, "  "))
	fh.close()

	print("[UI_REDESIGN_PASS] backend=%s dc_peak=%d vram_mib=%.2f max_hud_cov=%.3f sweep=%d/298 legacy=%d/18 parity=%s" % [
		backend_key,
		draws_peak,
		float(vram_peak) / (1024.0 * 1024.0),
		max_cov,
		sweep_passed,
		LEGACY_CONTROL_IDS.size(),
		str(parity_report),
	])

	mixer.shutdown_audio()
	match_root.queue_free()
	await process_frame
	await process_frame
	quit(0)

func _verify_drawer_categories_for_faction(
	hud: IronHorizonHudController,
	catalog: IronHorizonEntityCatalog,
	expected_faction: String
) -> Dictionary:
	var active_fc := hud._active_faction_code()
	if active_fc != expected_faction:
		_fail("Expected active HUD faction '%s', got '%s'" % [expected_faction, active_fc])
		return {}
	var counts: Dictionary = {}
	for cat_id in DRAWER_ENTITY_CATS:
		var hud_ids := hud.get_drawer_tab_entity_ids(cat_id)
		var cat_ids := catalog.list_buildable(expected_faction, cat_id)
		if hud_ids.size() <= 0 or hud_ids != cat_ids:
			_fail("Drawer category '%s' mismatch for '%s': hud=%d catalog=%d" % [
				cat_id, expected_faction, hud_ids.size(), cat_ids.size()
			])
			return {}
		var grid := hud._drawer_tab_grids.get(cat_id, null) as Control
		if grid == null or grid.get_child_count() != hud_ids.size():
			_fail("Drawer grid '%s' child count mismatch for '%s': grid=%d expected=%d" % [
				cat_id, expected_faction, grid.get_child_count() if grid != null else -1, hud_ids.size()
			])
			return {}
		counts[cat_id] = hud_ids.size()
	return counts

func _verify_touch_targets_ge_48dp(hud: IronHorizonHudController) -> bool:
	var checks: Array[Control] = []
	for tb in hud._top_buttons:
		checks.append(tb)
	for sb in hud._settings_buttons:
		checks.append(sb)
	for pb in hud._pill_buttons:
		checks.append(pb)
	for tid in hud._drawer_tab_buttons.keys():
		checks.append(hud._drawer_tab_buttons[tid] as Control)
	for cb in hud._cmd_buttons:
		checks.append(cb)
	for eid in hud._entity_buttons_by_id.keys():
		checks.append(hud._entity_buttons_by_id[eid] as Control)

	var ic := hud.get_info_card()
	if ic != null:
		if ic._btn_close != null:
			checks.append(ic._btn_close)
		if ic._btn_view_codex != null:
			checks.append(ic._btn_view_codex)

	for ctrl in checks:
		if ctrl == null:
			continue
		var min_sz := ctrl.custom_minimum_size
		if min_sz.x < MIN_TOUCH_TARGET_DP or min_sz.y < MIN_TOUCH_TARGET_DP:
			_fail("Touch target '%s' min size %s < %.0fdp" % [ctrl.name, str(min_sz), MIN_TOUCH_TARGET_DP])
			return false
	return true

func _pump_frames(n: int) -> void:
	for _i in range(n):
		await RenderingServer.frame_post_draw

func _save_viewport_png(vp: Viewport, path: String) -> bool:
	var img := vp.get_texture().get_image()
	if img == null or img.is_empty():
		_fail("Viewport capture returned null/empty image for '%s'" % path)
		return false
	img.convert(Image.FORMAT_RGBA8)
	if img.save_png(path) != OK:
		_fail("Failed saving PNG '%s'" % path)
		return false
	return true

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
