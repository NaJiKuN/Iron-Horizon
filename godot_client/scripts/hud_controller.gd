extends CanvasLayer
class_name HudController

## IRON HORIZON: Collapsible Mobile-First HUD (SPEC.md Section 6.1)
## - Keeps >=72% open viewport (HUD coverage <= 28%)
## - North-Up Minimap + Frustum + 2-Tier Power visual feedback
## - 4 Battalion badges, Sub-Type filter, X Deselect, 48dp touch targets
## - Decoupled AR RTL / EN LTR text direction vs HUD Handedness (Left/Right drawer)
## - p95 Frame-Time Governor (5s step-down / 15s step-up hysteresis)

const MIN_TOUCH_DP := 48.0
const GOVERNOR_STEP_DOWN_SEC := 5.0
const GOVERNOR_STEP_UP_SEC := 15.0
const TARGET_FRAME_MS := 18.5

var sim_bridge: Node = null
var camera_controller: CameraController = null
var touch_fsm: TouchInputFsm = null

var is_rtl_language := false
var is_left_handed_hud := false
var drawer_expanded := false

# p95 Frame-Time Governor state (Desktop / API 26-28 fallback)
var _frame_ms_ring := PackedFloat32Array()
var _frame_ring_idx := 0
var _over_budget_sec := 0.0
var _under_budget_sec := 0.0
var quality_tier := 0 # 0 = 1.0x scale, 1 = 0.85x scale, 2 = 0.75x scale

# Root HUD panel references for exact viewport coverage verification
var _top_bar: PanelContainer
var _minimap_panel: PanelContainer
var _left_thumb_rail: PanelContainer
var _context_drawer: PanelContainer
var _cash_label: Label
var _power_label: Label
var _power_status_badge: Label
var _minimap_tex_rect: TextureRect
var _minimap_border: StyleBoxFlat
var _compass_btn: Button
var _drawer_toggle_btn: Button
var _drawer_grid: GridContainer
var _battalion_labels: Array[Button] = []
var _radial_label: Label


func _ready() -> void:
	_frame_ms_ring.resize(60)
	for i in range(60):
		_frame_ms_ring[i] = 16.6
	_build_hud_layout()


func configure(bridge_node: Node, cam_ctrl: CameraController, fsm: TouchInputFsm) -> void:
	sim_bridge = bridge_node
	camera_controller = cam_ctrl
	touch_fsm = fsm
	if touch_fsm != null:
		touch_fsm.radial_wheel_updated.connect(_on_radial_wheel_updated)
	if camera_controller != null:
		camera_controller.compass_yaw_changed.connect(_on_compass_yaw_changed)
	if sim_bridge != null and sim_bridge.has_method("get_fow_texture"):
		var tex = sim_bridge.get_fow_texture()
		if tex != null and _minimap_tex_rect != null:
			_minimap_tex_rect.texture = tex


func _build_hud_layout() -> void:
	# 1. Compact Top Telemetry Bar (340 x 48)
	_top_bar = PanelContainer.new()
	_top_bar.name = "TopTelemetryBar"
	_top_bar.position = Vector2(12, 8)
	_top_bar.size = Vector2(360, MIN_TOUCH_DP)
	add_child(_top_bar)

	var top_hbox := HBoxContainer.new()
	top_hbox.add_theme_constant_override("separation", 12)
	_top_bar.add_child(top_hbox)

	_cash_label = Label.new()
	_cash_label.text = "$5000"
	top_hbox.add_child(_cash_label)

	_power_label = Label.new()
	_power_label.text = "PWR 120/90"
	top_hbox.add_child(_power_label)

	_power_status_badge = Label.new()
	_power_status_badge.text = "ONLINE"
	top_hbox.add_child(_power_status_badge)

	_compass_btn = Button.new()
	_compass_btn.text = "N"
	_compass_btn.custom_minimum_size = Vector2(MIN_TOUCH_DP, MIN_TOUCH_DP)
	_compass_btn.pressed.connect(func():
		if camera_controller != null:
			camera_controller.reset_compass_north()
	)
	top_hbox.add_child(_compass_btn)

	# 2. North-Up Minimap Panel (top-right, 168 x 168) with 2-Tier Power Border
	_minimap_panel = PanelContainer.new()
	_minimap_panel.name = "MinimapPanel"
	_minimap_panel.position = Vector2(1100, 8)
	_minimap_panel.size = Vector2(168, 168)
	_minimap_border = StyleBoxFlat.new()
	_minimap_border.bg_color = Color(0.05, 0.08, 0.11, 0.92)
	_minimap_border.border_color = Color(0.18, 0.65, 0.85, 0.95)
	_minimap_border.set_border_width_all(3)
	_minimap_panel.add_theme_stylebox_override("panel", _minimap_border)
	add_child(_minimap_panel)

	_minimap_tex_rect = TextureRect.new()
	_minimap_tex_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	_minimap_tex_rect.stretch_mode = TextureRect.STRETCH_SCALE
	_minimap_panel.add_child(_minimap_tex_rect)

	# 3. Left-Thumb Tactile Rail (Lasso, Form, 4 Battalion Badges, X Deselect — all >=48dp)
	_left_thumb_rail = PanelContainer.new()
	_left_thumb_rail.name = "LeftThumbRail"
	_left_thumb_rail.position = Vector2(12, 340)
	_left_thumb_rail.size = Vector2(64, 368)
	add_child(_left_thumb_rail)

	var rail_vbox := VBoxContainer.new()
	rail_vbox.add_theme_constant_override("separation", 4)
	_left_thumb_rail.add_child(rail_vbox)

	var lasso_btn := Button.new()
	lasso_btn.text = "LAS"
	lasso_btn.toggle_mode = true
	lasso_btn.custom_minimum_size = Vector2(MIN_TOUCH_DP, MIN_TOUCH_DP)
	lasso_btn.toggled.connect(func(on: bool):
		if touch_fsm != null:
			touch_fsm.lasso_pill_active = on
	)
	rail_vbox.add_child(lasso_btn)

	var form_btn := Button.new()
	form_btn.text = "FRM"
	form_btn.custom_minimum_size = Vector2(MIN_TOUCH_DP, MIN_TOUCH_DP)
	form_btn.button_down.connect(func():
		if touch_fsm != null:
			touch_fsm.form_pill_held = true
	)
	form_btn.button_up.connect(func():
		if touch_fsm != null:
			touch_fsm.form_pill_held = false
	)
	rail_vbox.add_child(form_btn)

	for b_idx in range(4):
		var b_btn := Button.new()
		b_btn.text = "B" + str(b_idx + 1)
		b_btn.custom_minimum_size = Vector2(MIN_TOUCH_DP, MIN_TOUCH_DP)
		rail_vbox.add_child(b_btn)
		_battalion_labels.append(b_btn)

	var deselect_btn := Button.new()
	deselect_btn.text = "X"
	deselect_btn.custom_minimum_size = Vector2(MIN_TOUCH_DP, MIN_TOUCH_DP)
	deselect_btn.pressed.connect(func():
		if touch_fsm != null:
			touch_fsm.set_selected_units(PackedInt32Array())
	)
	rail_vbox.add_child(deselect_btn)

	# 4. Collapsible Bottom-Right Context Drawer (collapsed 220x56, expanded 260x220 -> always <=28% viewport!)
	_context_drawer = PanelContainer.new()
	_context_drawer.name = "ContextDrawer"
	_context_drawer.position = Vector2(1048, 652)
	_context_drawer.size = Vector2(220, 56)
	add_child(_context_drawer)

	var drawer_vbox := VBoxContainer.new()
	_context_drawer.add_child(drawer_vbox)

	_drawer_toggle_btn = Button.new()
	_drawer_toggle_btn.text = "CMD / BUILD"
	_drawer_toggle_btn.custom_minimum_size = Vector2(MIN_TOUCH_DP, MIN_TOUCH_DP)
	_drawer_toggle_btn.pressed.connect(toggle_context_drawer)
	drawer_vbox.add_child(_drawer_toggle_btn)

	_drawer_grid = GridContainer.new()
	_drawer_grid.columns = 2
	_drawer_grid.visible = false
	drawer_vbox.add_child(_drawer_grid)

	var actions := [
		["PWR", func(): _start_build("atc_power_plant")],
		["CIWS", func(): _start_build("atc_point_defense_ciws")],
		["MBT", func(): _enqueue("atc_vanguard_mbt")],
		["INF", func(): _enqueue("atc_sentinel_squad")],
	]
	for act in actions:
		var btn := Button.new()
		btn.text = act[0]
		btn.custom_minimum_size = Vector2(MIN_TOUCH_DP, MIN_TOUCH_DP)
		btn.pressed.connect(act[1])
		_drawer_grid.add_child(btn)

	# Non-blocking floating radial indicator label (hidden when idle)
	_radial_label = Label.new()
	_radial_label.visible = false
	add_child(_radial_label)


func toggle_context_drawer() -> void:
	set_drawer_expanded(not drawer_expanded)


func set_drawer_expanded(expanded: bool) -> void:
	drawer_expanded = expanded
	_drawer_grid.visible = expanded
	var vp_size := _effective_viewport_size()
	var w := 260.0 if expanded else 220.0
	var h := 210.0 if expanded else 56.0
	var x := 12.0 if is_left_handed_hud else (vp_size.x - w - 12.0)
	_context_drawer.position = Vector2(x, vp_size.y - h - 12.0)
	_context_drawer.size = Vector2(w, h)


func set_language_rtl(rtl: bool) -> void:
	# Strictly decoupled from HUD Handedness (SPEC.md Section 6.1)
	is_rtl_language = rtl
	var dir := Control.LAYOUT_DIRECTION_RTL if rtl else Control.LAYOUT_DIRECTION_LTR
	_top_bar.layout_direction = dir
	_context_drawer.layout_direction = dir


func set_hud_handedness(left_handed: bool) -> void:
	is_left_handed_hud = left_handed
	var vp_size := _effective_viewport_size()
	if left_handed:
		_left_thumb_rail.position = Vector2(vp_size.x - 76.0, 340.0)
		_minimap_panel.position = Vector2(12.0, 8.0)
		_top_bar.position = Vector2(vp_size.x - 372.0, 8.0)
	else:
		_left_thumb_rail.position = Vector2(12.0, 340.0)
		_minimap_panel.position = Vector2(vp_size.x - 180.0, 8.0)
		_top_bar.position = Vector2(12.0, 8.0)
	set_drawer_expanded(drawer_expanded)


func _start_build(def_id: String) -> void:
	if touch_fsm != null:
		touch_fsm.begin_build_placement(def_id)


func _enqueue(def_id: String) -> void:
	if sim_bridge != null:
		sim_bridge.issue_enqueue_unit(def_id, 1)


func _on_radial_wheel_updated(vis: bool, center_px: Vector2, active_slice: int) -> void:
	_radial_label.visible = vis
	if vis:
		_radial_label.position = center_px + Vector2(-48, -36)
		if active_slice >= 0 and active_slice < TouchInputFsm.RADIAL_SLICES.size():
			_radial_label.text = "[RADIAL] " + TouchInputFsm.RADIAL_SLICES[active_slice]
		else:
			_radial_label.text = "[RADIAL] Hold & Drag >24dp"


func _on_compass_yaw_changed(yaw_deg: float) -> void:
	_compass_btn.text = "N" if absf(yaw_deg) < 2.0 else str(int(round(yaw_deg))) + "°"


func _process(delta: float) -> void:
	_update_frame_time_governor(delta)
	_refresh_telemetry()


func _refresh_telemetry() -> void:
	if sim_bridge == null or not sim_bridge.is_initialized():
		return
	var tel: Dictionary = sim_bridge.get_hud_telemetry()
	_cash_label.text = "$" + str(tel.get("cash", 0))
	var p_prod: int = tel.get("power_produced", 0)
	var p_cons: int = tel.get("power_consumed", 0)
	var p_state: int = tel.get("power_state", 0)
	_power_label.text = "PWR " + str(p_prod) + "/" + str(p_cons)
	match p_state:
		0:
			_power_status_badge.text = "ONLINE"
			_minimap_border.border_color = Color(0.18, 0.65, 0.85, 0.95)
		1:
			# Low Power: Radar shuts off, amber warning border while Visual minimap stays interactive
			_power_status_badge.text = "LOW PWR (NO RADAR)"
			_minimap_border.border_color = Color(0.95, 0.62, 0.08, 1.0)
		_:
			# Total Blackout: Crimson alert border
			_power_status_badge.text = "BLACKOUT"
			_minimap_border.border_color = Color(0.95, 0.14, 0.14, 1.0)


func _update_frame_time_governor(delta: float) -> void:
	var frame_ms := delta * 1000.0
	_frame_ms_ring[_frame_ring_idx] = frame_ms
	_frame_ring_idx = (_frame_ring_idx + 1) % _frame_ms_ring.size()

	var sorted := _frame_ms_ring.duplicate()
	sorted.sort()
	var p95_ms := sorted[int(sorted.size() * 0.95)]

	if p95_ms > TARGET_FRAME_MS:
		_over_budget_sec += delta
		_under_budget_sec = 0.0
		if _over_budget_sec >= GOVERNOR_STEP_DOWN_SEC and quality_tier < 2:
			quality_tier += 1
			_over_budget_sec = 0.0
			_apply_quality_tier()
	else:
		_under_budget_sec += delta
		_over_budget_sec = 0.0
		if _under_budget_sec >= GOVERNOR_STEP_UP_SEC and quality_tier > 0:
			quality_tier -= 1
			_under_budget_sec = 0.0
			_apply_quality_tier()


func _apply_quality_tier() -> void:
	if sim_bridge != null and sim_bridge.has_method("set_visual_quality_tier"):
		sim_bridge.set_visual_quality_tier(quality_tier)
	var vp := get_viewport()
	if vp != null:
		var scales := [1.0, 0.85, 0.75]
		vp.scaling_3d_scale = scales[clampi(quality_tier, 0, 2)]


func _effective_viewport_size() -> Vector2:
	var vp := get_viewport()
	if vp != null:
		var sz := vp.get_visible_rect().size
		if sz.x > 0.0 and sz.y > 0.0:
			return sz
	return Vector2(1280.0, 720.0)


func compute_hud_coverage_ratio() -> float:
	var vp_size := _effective_viewport_size()
	var vp_area := maxf(vp_size.x * vp_size.y, 1.0)
	var covered := 0.0
	for panel in [_top_bar, _minimap_panel, _left_thumb_rail, _context_drawer]:
		if panel != null and panel.visible:
			covered += panel.size.x * panel.size.y
	return covered / vp_area
