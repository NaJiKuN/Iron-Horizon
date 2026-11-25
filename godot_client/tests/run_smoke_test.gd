extends SceneTree

## IRON HORIZON: M03 Automated Adversarial Godot 4.4.1 Headless Smoke Test
## Run via: godot --headless --path godot_client -s tests/run_smoke_test.gd
##
## Proves ALL M03 Acceptance Gates:
## 1. IronHorizonSimBridge GDExtension loads cleanly & all 5 Vulkan Mobile shaders compile with 0 errors.
## 2. Full ATC vs VID command pipeline: PlaceScaffold, EnqueueUnit, SetRallyPoint, Move,
##    AttackMove, DrawFormation, AttackGround, and DeployOrPackMcr.
## 3. Zero mid-match multimesh_allocate_data calls, visible_draw_calls <= 220, smooth 60 FPS FoW updates.
## 4. AssetManifest hot-swap loads >= 1 real .glb alongside GreyboxAssetFactory procedural meshes.
## 5. TouchFSM adversarial test: releasing Radial Wheel drag at 120dp commits Radial action and
##    NEVER triggers DrawFormation; isolated Form pill + swipe DOES trigger DrawFormation.
## 6. HUD coverage <= 28% (>= 72% open viewport) in both collapsed and expanded states + RTL/handedness.

var _failures: Array[String] = []


func _assert_true(cond: bool, msg: String) -> void:
	if not cond:
		_failures.append(msg)
		push_error("[M03_SMOKE FAIL] " + msg)


func _initialize() -> void:
	call_deferred("_run_all_checks")


func _run_all_checks() -> void:
	print("=== IRON HORIZON M03 GODOT 4.4.1 HEADLESS SMOKE TEST ===")

	# 1. Load MainMatch scene (instantiates IronHorizonSimBridge, CameraRig, TouchInputFsm, HudCanvasLayer)
	var packed: PackedScene = load("res://scenes/main_match.tscn")
	_assert_true(packed != null, "Failed to load res://scenes/main_match.tscn")
	if packed == null:
		_finish()
		return

	var main_scene := packed.instantiate()
	root.add_child(main_scene)

	# Allow _ready() to settle
	await process_frame

	var bridge: Node = main_scene.get_node_or_null("IronHorizonSimBridge")
	var cam_ctrl: CameraController = main_scene.get_node_or_null("CameraRig") as CameraController
	var fsm: TouchInputFsm = main_scene.get_node_or_null("TouchInputFsm") as TouchInputFsm
	var hud: HudController = main_scene.get_node_or_null("HudCanvasLayer") as HudController

	_assert_true(bridge != null, "IronHorizonSimBridge missing from MainMatch")
	_assert_true(bridge != null and bridge.is_initialized(), "IronHorizonSimBridge failed to initialize match")
	_assert_true(bridge.get_shader_error_count() == 0, "Shader compilation/load errors detected: " + str(bridge.get_shader_error_count()))

	# Explicitly verify all 5 shader files load & have valid code
	var shader_paths := [
		"res://shaders/unit_pbr_partmask.gdshader",
		"res://shaders/infantry_vat_pbr.gdshader",
		"res://shaders/terrain_fow_splat.gdshader",
		"res://shaders/water_flood_fow.gdshader",
		"res://shaders/tactical_ground_overlay.gdshader",
	]
	for sp in shader_paths:
		var sh: Shader = load(sp)
		_assert_true(sh != null and not sh.code.is_empty(), "Shader failed to load: " + sp)

	# 2. Verify AssetManifest hot-swap (>=1 real .glb + GreyboxAssetFactory fallback stand-ins)
	var glb_count: int = bridge.get_glb_hot_swapped_count()
	var greybox_count: int = bridge.get_greybox_mesh_count()
	_assert_true(glb_count >= 1, "Expected >=1 real .glb hot-swapped via AssetManifest, got " + str(glb_count))
	_assert_true(greybox_count >= 10, "Expected GreyboxAssetFactory stand-ins alongside .glb, got " + str(greybox_count))

	var initial_mm_allocs: int = bridge.get_multimesh_alloc_count()
	_assert_true(initial_mm_allocs > 0, "Expected pre-allocated MultiMeshes at match init")

	# 3. Verify Zero per-unit Node3D or PhysicsServer3D children in scene tree
	var node3d_children := 0
	for child in main_scene.get_children():
		if child is Node3D:
			node3d_children += 1
	_assert_true(node3d_children <= 3, "Unexpected extra Node3D children (possible per-unit Node3D leak): " + str(node3d_children))

	# 4. Execute full ATC vs VID command pipeline via IronHorizonSimBridge
	var atc_units: PackedInt32Array = bridge.get_player_entity_ids(0, true)
	_assert_true(atc_units.size() >= 6, "Expected >=6 ATC starting mobile units, got " + str(atc_units.size()))

	var mcr_id := 0
	var combat_units := PackedInt32Array()
	for uid in atc_units:
		var def_id: String = bridge.get_entity_def_id(uid)
		if def_id == "atc_command_mcr":
			mcr_id = uid
		elif def_id == "atc_vanguard_mbt" or def_id == "atc_sentinel_squad" or def_id == "atc_hound_ew_rover":
			combat_units.append(uid)

	_assert_true(mcr_id > 0, "Expected starting atc_command_mcr for DeployOrPackMcr test")
	_assert_true(combat_units.size() >= 4, "Expected >=4 combat units for tactical commands")

	var first_unit_pos_before: Vector3 = bridge.get_entity_world_pos(combat_units[0])
	var tel_before: Dictionary = bridge.get_hud_telemetry()
	var cash_before: int = tel_before.get("cash", 0)
	var fow_uploads_before: int = bridge.get_fow_upload_count()

	# (a) PlaceScaffold (within HQ 12-tile build radius on NW plateau)
	bridge.issue_place_scaffold("atc_power_plant", 18, 10, 0)
	# (b) EnqueueUnit (War Factory + Barracks)
	bridge.issue_enqueue_unit("atc_vanguard_mbt", 1)
	bridge.issue_enqueue_unit("atc_sentinel_squad", 1)
	# (c) SetRallyPoint (Vehicle category = 1)
	bridge.issue_set_rally_point(1, false, 120.0, 120.0)
	# (d) Move
	bridge.issue_move(combat_units, 138.0, 132.0, false)
	# (e) DeployOrPackMcr (transforms atc_command_mcr -> atc_command_hq over 54 ticks!)
	bridge.issue_deploy_or_pack_mcr(mcr_id)

	# Simulate 20 frames at 60 FPS (step_frame exercises 20 Hz accumulator + 60 FPS FoW lerp)
	var observed_partial_fow_lerp := false
	for _f in range(24):
		bridge.step_frame(1.0 / 60.0, cam_ctrl.camera_node)
		var fl: float = bridge.get_fow_lerp()
		if fl > 0.01 and fl < 0.99:
			observed_partial_fow_lerp = true

	# (f) DrawFormation
	bridge.issue_draw_formation(combat_units, 144.0, 135.0, 165.0, 150.0)
	# (g) AttackMove toward VID center
	bridge.issue_attack_move(combat_units, 210.0, 210.0, false)
	# (h) AttackGround on central crossing
	bridge.issue_attack_ground(PackedInt32Array([combat_units[0]]), 192.0, 192.0)

	# Step 60 deterministic ticks so MCR finishes 54-tick deploy, scaffold progresses, units move & FoW uploads
	bridge.step_fixed_ticks(60, cam_ctrl.camera_node)

	var first_unit_pos_after: Vector3 = bridge.get_entity_world_pos(combat_units[0])
	var moved_dist := first_unit_pos_before.distance_to(first_unit_pos_after)
	_assert_true(moved_dist > 1.5, "Units did not advance after Move/DrawFormation/AttackMove commands (dist=" + str(moved_dist) + "m)")

	var tel_after: Dictionary = bridge.get_hud_telemetry()
	var cash_after: int = tel_after.get("cash", 0)
	_assert_true(cash_after < cash_before, "Cash did not decrease after PlaceScaffold/EnqueueUnit (before=" + str(cash_before) + ", after=" + str(cash_after) + ")")

	# Verify DeployOrPackMcr transformed the MCR into a deployed Command HQ!
	var atc_all_after: PackedInt32Array = bridge.get_player_entity_ids(0, false)
	var hq_count := 0
	for eid in atc_all_after:
		if bridge.get_entity_def_id(eid) == "atc_command_hq":
			hq_count += 1
	_assert_true(hq_count >= 2, "DeployOrPackMcr did not produce a second deployed atc_command_hq (hq_count=" + str(hq_count) + ")")

	# Verify FoW smooth 60 FPS updates & zero mid-match MultiMesh allocations
	var fow_uploads_after: int = bridge.get_fow_upload_count()
	_assert_true(fow_uploads_after > fow_uploads_before, "FoW R8 double-buffered uploads did not advance")
	_assert_true(observed_partial_fow_lerp, "FoW 60 FPS temporal lerp did not smoothly interpolate between uploads")
	_assert_true(bridge.get_mid_match_multimesh_allocs() == 0, "Forbidden mid-match multimesh_allocate_data detected!")
	_assert_true(bridge.get_multimesh_alloc_count() == initial_mm_allocs, "MultiMesh allocation count changed mid-match!")

	# Verify visible_draw_calls <= 220 (Mid-tier Vulkan Mobile budget)
	var draw_calls: int = bridge.get_visible_draw_calls()
	_assert_true(draw_calls > 0 and draw_calls <= 220, "visible_draw_calls out of budget (<=220): " + str(draw_calls))

	# 5. Adversarial TouchFSM Test: Radial Wheel release at 120dp MUST commit Radial action and NEVER trigger DrawFormation!
	fsm.set_selected_units(combat_units)
	fsm.radial_commit_count = 0
	fsm.formation_commit_count = 0
	fsm.form_pill_held = false
	fsm.lasso_pill_active = false

	# Press & hold >= 260ms within <=10dp to enter RADIAL_WHEEL
	var origin_px := Vector2(640.0, 360.0)
	fsm.sim_touch_down(1, origin_px)
	fsm.sim_advance_ms(280.0)
	_assert_true(fsm.state == TouchInputFsm.State.RADIAL_WHEEL, "Long-press with selection did not enter RADIAL_WHEEL")

	# Drag 120dp outward (well beyond 24dp commit radius) and release!
	var drag_120dp_px := origin_px + Vector2(120.0, 10.0)
	fsm.sim_touch_move(1, drag_120dp_px)
	_assert_true(fsm.state == TouchInputFsm.State.RADIAL_WHEEL, "Dragging 120dp illegally exited RADIAL_WHEEL!")
	fsm.sim_touch_up(1, drag_120dp_px)

	_assert_true(fsm.radial_commit_count == 1, "Radial Wheel release at 120dp did not commit radial order (count=" + str(fsm.radial_commit_count) + ")")
	_assert_true(fsm.formation_commit_count == 0, "CRITICAL REGRESSION: Radial Wheel 120dp drag illegally triggered DrawFormation!")
	var radial_120dp_action := fsm.last_committed_action
	_assert_true(radial_120dp_action.begins_with("Radial:"), "Unexpected action committed on Radial release: " + radial_120dp_action)

	# Verify isolated DrawFormation works ONLY via Form hold-pill + swipe
	fsm.form_pill_held = true
	fsm.sim_touch_down(2, Vector2(500.0, 400.0))
	fsm.sim_touch_move(2, Vector2(680.0, 420.0))
	fsm.sim_touch_up(2, Vector2(680.0, 420.0))
	fsm.form_pill_held = false
	_assert_true(fsm.formation_commit_count == 1, "Isolated Form pill + swipe failed to commit DrawFormation")

	# 6. Verify HUD coverage <= 28% (>= 72% open viewport) in both collapsed & expanded states + decoupled RTL/handedness
	hud.set_drawer_expanded(false)
	var cov_collapsed: float = hud.compute_hud_coverage_ratio()
	hud.set_drawer_expanded(true)
	var cov_expanded: float = hud.compute_hud_coverage_ratio()
	hud.set_language_rtl(true)
	hud.set_hud_handedness(false)
	_assert_true(hud.is_rtl_language and not hud.is_left_handed_hud, "RTL language and HUD handedness were not decoupled")
	_assert_true(cov_collapsed <= 0.28, "HUD coverage collapsed exceeded 28%: " + str(cov_collapsed * 100.0) + "%")
	_assert_true(cov_expanded <= 0.28, "HUD coverage expanded exceeded 28%: " + str(cov_expanded * 100.0) + "%")

	# 7. M04 Adversarial PlatformServices Verification:
	#    (a) Desktop fallback works with 0 errors without IronHorizonAndroidPlugin singleton
	#    (b) 5s step-down / 15s step-up thermal hysteresis prevents rapid oscillation
	#    (c) Android API 26-28 (-1 thermal status) falls back cleanly to p95 governor
	var plat: PlatformServices = main_scene.get_node_or_null("PlatformServices") as PlatformServices
	_assert_true(plat != null, "PlatformServices node missing from MainMatch")
	var mock_token_received := ""
	var mock_token_flag := false
	if plat != null:
		_assert_true(not plat.is_using_native_plugin(), "Expected Desktop fallback (no Android singleton)")
		_assert_true(plat.get_thermal_source() == "p95_fallback", "Expected p95_fallback thermal source on Desktop")
		var hints: Dictionary = plat.get_device_tier_hints()
		_assert_true(int(hints.get("cpu_cores", 0)) >= 1, "PlatformServices device hints missing cpu_cores")

		var token_state := {"token": "", "is_mock": false}
		plat.integrity_token_ready.connect(func(tok: String, is_mock: bool):
			token_state["token"] = tok
			token_state["is_mock"] = is_mock
		)
		plat.request_integrity_token("ih_m04_test_nonce_1234567890")
		mock_token_received = str(token_state["token"])
		mock_token_flag = bool(token_state["is_mock"])
		_assert_true(mock_token_flag and mock_token_received == "DEV_MOCK_NONCE:ih_m04_test_nonce_1234567890",
			"Desktop Play Integrity fallback failed to emit tagged dev-only mock nonce")

		# (b) Hysteresis anti-oscillation test: alternating 2s hot / 2s cool must NEVER flip tier!
		plat.reset_governor_state()
		for _cycle in range(4):
			# 2.0s of 26ms frames (above 22.5ms threshold, but < 5.0s hold)
			for _i in range(80):
				plat.record_frame_delta(0.025)
			# 2.0s of 14ms frames (cool recovery, resets down-timer)
			for _i in range(145):
				plat.record_frame_delta(0.014)
		_assert_true(plat.current_quality_tier == PlatformServices.TIER_HIGH and plat.get_tier_change_count() == 0,
			"Thermal hysteresis oscillated on transient <5s spikes! tier=" + str(plat.current_quality_tier) + " changes=" + str(plat.get_tier_change_count()))

		# Sustained >5.0s hot frames (25ms each -> 210 frames = 5.25s) MUST step down TIER_HIGH -> TIER_BALANCED (0.85x)
		for _i in range(210):
			plat.record_frame_delta(0.025)
		_assert_true(plat.current_quality_tier == PlatformServices.TIER_BALANCED and is_equal_approx(plat.current_render_scale, 0.85),
			"Sustained >5s p95 pressure failed to step down to TIER_BALANCED (tier=" + str(plat.current_quality_tier) + ")")

		# Sustained 10.0s cool frames (14ms each -> 715 frames = 10.01s, < 15.0s hold) MUST NOT step up yet!
		for _i in range(715):
			plat.record_frame_delta(0.014)
		_assert_true(plat.current_quality_tier == PlatformServices.TIER_BALANCED,
			"Thermal governor stepped up too early before 15s hysteresis hold!")

		# Additional 6.0s cool frames (total > 15s cool) MUST step back up TIER_BALANCED -> TIER_HIGH (1.0x)
		for _i in range(430):
			plat.record_frame_delta(0.014)
		_assert_true(plat.current_quality_tier == PlatformServices.TIER_HIGH and is_equal_approx(plat.current_render_scale, 1.0),
			"Sustained >15s cool recovery failed to restore TIER_HIGH (tier=" + str(plat.current_quality_tier) + ")")

		# (c) Simulated Android API 26-28 native plugin returning -1 for getCurrentThermalStatus()
		var api26_stub := _Api26ThermalStub.new()
		plat.inject_plugin_for_test(api26_stub)
		plat.reset_governor_state()
		_assert_true(plat.is_using_native_plugin(), "Expected test API 26 plugin to attach")
		_assert_true(plat.get_thermal_source() == "p95_fallback",
			"API 26-28 -1 thermal return did NOT fall back to p95_fallback (got=" + plat.get_thermal_source() + ")")
		# Feed 5.25s of 25ms frames and confirm p95 fallback steps down even with native plugin present!
		for _i in range(210):
			plat.record_frame_delta(0.025)
		_assert_true(plat.get_thermal_source() == "p95_fallback" and plat.current_quality_tier == PlatformServices.TIER_BALANCED,
			"API 26-28 -1 fallback failed to drive p95 step-down to TIER_BALANCED")
		plat.inject_plugin_for_test(null)

	print("[M03_SMOKE_METRICS] tick=", bridge.get_current_tick(),
		" world_hash=", bridge.get_world_hash_hex(),
		" visible_entities=", bridge.get_visible_entity_count(),
		" visible_draw_calls=", draw_calls,
		" glb_hot_swapped=", glb_count,
		" greybox_meshes=", greybox_count,
		" mm_allocs_init=", initial_mm_allocs,
		" mm_allocs_mid=", bridge.get_mid_match_multimesh_allocs(),
		" fow_uploads=", fow_uploads_after,
		" hud_cov_collapsed_pct=", snappedf(cov_collapsed * 100.0, 0.01),
		" hud_cov_expanded_pct=", snappedf(cov_expanded * 100.0, 0.01),
		" radial_120dp_action=", radial_120dp_action,
		" m04_plat_fallback=ok")

	main_scene.queue_free()
	await process_frame
	_finish()


class _Api26ThermalStub extends RefCounted:
	func getCurrentThermalStatus() -> int:
		return -1


func _finish() -> void:
	if _failures.is_empty():
		print("[M03_SMOKE] ALL CHECKS PASSED (0 failures).")
		quit(0)
	else:
		print("[M03_SMOKE] FAILED with ", _failures.size(), " failure(s):")
		for f in _failures:
			print("  - ", f)
		quit(1)
