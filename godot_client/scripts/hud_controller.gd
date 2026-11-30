class_name IronHorizonHudController
extends CanvasLayer

## Normative Collapsible Responsive HUD (v4.2 SPEC.md §3.3 & §8.2):
## - Open Viewport >= 72% (HUD panels <= 28% of viewport area)
## - All interactive buttons >= 48x48dp touch targets
## - Full AR RTL / EN LTR decoupled from Left/Right HUD Handedness
## - Bound live to PlayerHudTelemetry (Cash, 2-tier Power, Unit Cap, XP Powers, Superweapons[8],
##   Stalemate Warning, Match Outcome, Selected Entity), production_queues[32], tactical_pings[16], radar_blips[600]
## - North-Up Minimap + 60 FPS Frustum Rect with texture uploads strictly throttled to sensor cadence (4-10 Hz — ZERO 60 FPS re-uploads!)
## - p95 Frame-Time Governor (60 / 45 / 30 FPS tiers)

const MINIMAP_UPLOAD_INTERVAL_SEC: float = 0.20 # 5 Hz sensor-rate cap (strictly inside 4-10 Hz)
const P95_WINDOW_FRAMES: int = 120

const LABELS_EN: Dictionary = {
	"cash": "CREDITS",
	"power": "POWER",
	"cap": "CAP",
	"xp": "XP",
	"drawer_open": "CMD",
	"drawer_close": "HIDE",
	"lasso": "LASSO",
	"form": "FORM",
	"deselect": "X",
	"train_inf": "INF",
	"train_tank": "MBT",
	"build_pwr": "PWR",
	"pause_q": "PAUSE",
	"rally": "RALLY",
	"ping": "PING",
	"mcr": "MCR",
	"low_power": "LOW POWER — RADAR OFFLINE",
	"blackout": "BLACKOUT — SYSTEMS DOWN",
	"stalemate": "STALEMATE DRAW IN",
	"victory": "VICTORY",
	"defeat": "DEFEAT",
	"draw": "DRAW / NO CONTEST",
}

const LABELS_AR: Dictionary = {
	"cash": "رصيد",
	"power": "طاقة",
	"cap": "وحدات",
	"xp": "خبرة",
	"drawer_open": "أوامر",
	"drawer_close": "إخفاء",
	"lasso": "تحديد",
	"form": "تشكيل",
	"deselect": "إلغاء",
	"train_inf": "مشاة",
	"train_tank": "دبابة",
	"build_pwr": "محطة",
	"pause_q": "إيقاف",
	"rally": "تجمع",
	"ping": "إشارة",
	"mcr": "قيادة",
	"low_power": "طاقة منخفضة — الرادار متوقف",
	"blackout": "انقطاع كامل للطاقة",
	"stalemate": "تعادل تلقائي خلال",
	"victory": "انتصار",
	"defeat": "هزيمة",
	"draw": "تعادل",
}

var sim_bridge: Node = null
var camera_controller: IronHorizonCameraController = null
var touch_fsm: IronHorizonTouchInputFsm = null
var local_player_slot: int = 0

var is_arabic_rtl: bool = false
var is_left_handed: bool = false
var drawer_expanded: bool = true

# UI Root & Panels (tracked for exact viewport coverage measurement)
var _root_ctrl: Control = null
var _top_bar: PanelContainer = null
var _minimap_panel: PanelContainer = null
var _left_pill_bar: PanelContainer = null
var _context_drawer: PanelContainer = null
var _banner_panel: PanelContainer = null
var _radial_overlay: Control = null
var _lasso_overlay: Control = null

# Dynamic Labels & Widgets
var _lbl_cash: Label = null
var _lbl_power: Label = null
var _lbl_cap: Label = null
var _lbl_xp: Label = null
var _lbl_sw: Label = null
var _lbl_fps: Label = null
var _lbl_banner: Label = null
var _btn_compass: Button = null
var _btn_lang: Button = null
var _btn_hand: Button = null
var _btn_drawer_toggle: Button = null
var _btn_lasso: Button = null
var _btn_form: Button = null
var _lbl_selected: Label = null
var _lbl_queues: Label = null
var _lbl_pings: Label = null

# Minimap sensor-rate throttled texture + 60 FPS frustum overlay
var _minimap_rect: TextureRect = null
var _minimap_frustum_overlay: Control = null
var _minimap_tex: ImageTexture = null
var _minimap_w: int = 0
var _minimap_h: int = 0
var _minimap_upload_accum_sec: float = 0.0
var _last_minimap_sim_tick: int = -1
var minimap_texture_upload_count: int = 0
var hud_frame_count: int = 0

# Cached HUD Telemetry
var latest_telemetry: Dictionary = {}
var _radial_active: bool = false
var _radial_center_px: Vector2 = Vector2.ZERO
var _radial_slice: int = -1
var _lasso_active: bool = false
var _lasso_rect_px: Rect2 = Rect2()

# p95 Frame-Time Governor
var _frame_times_ms: PackedFloat32Array = PackedFloat32Array()
var _frame_time_cursor: int = 0
var _frame_time_samples: int = 0
var p95_frame_ms: float = 16.67
var governor_fps_cap: int = 60

func _ready() -> void:
	layer = 10
	_frame_times_ms.resize(P95_WINDOW_FRAMES)
	_build_hud_tree()
	_apply_language_and_handedness()

func bind_systems(bridge: Node, cam: IronHorizonCameraController, fsm: IronHorizonTouchInputFsm, player_slot: int = 0) -> void:
	sim_bridge = bridge
	camera_controller = cam
	touch_fsm = fsm
	local_player_slot = player_slot

	if touch_fsm != null:
		if not touch_fsm.radial_wheel_updated.is_connected(_on_radial_wheel_updated):
			touch_fsm.radial_wheel_updated.connect(_on_radial_wheel_updated)
		if not touch_fsm.lasso_rect_updated.is_connected(_on_lasso_rect_updated):
			touch_fsm.lasso_rect_updated.connect(_on_lasso_rect_updated)
		if not touch_fsm.mode_pills_changed.is_connected(_on_mode_pills_changed):
			touch_fsm.mode_pills_changed.connect(_on_mode_pills_changed)

	if camera_controller != null:
		if not camera_controller.snap_quarter_turn_changed.is_connected(_on_camera_snap_changed):
			camera_controller.snap_quarter_turn_changed.connect(_on_camera_snap_changed)

	_refresh_telemetry_and_ui(true)

func _process(delta: float) -> void:
	hud_frame_count += 1
	_update_p95_governor(delta * 1000.0)

	if sim_bridge == null:
		return

	_minimap_upload_accum_sec += delta
	var cur_tick: int = int(sim_bridge.call("current_tick"))
	var should_upload_minimap := (
		_minimap_tex == null
		or (_minimap_upload_accum_sec >= MINIMAP_UPLOAD_INTERVAL_SEC and cur_tick != _last_minimap_sim_tick)
	)
	_refresh_telemetry_and_ui(should_upload_minimap)

	# 60 FPS Frustum Rect redraw ONLY (zero texture re-upload!)
	if _minimap_frustum_overlay != null:
		_minimap_frustum_overlay.queue_redraw()

func _refresh_telemetry_and_ui(allow_minimap_upload: bool) -> void:
	if sim_bridge == null:
		return
	latest_telemetry = sim_bridge.call("get_hud_telemetry")
	var tr: Dictionary = LABELS_AR if is_arabic_rtl else LABELS_EN

	var cash := int(latest_telemetry.get("cash", 0))
	var pwr_prod := int(latest_telemetry.get("power_produced", 0))
	var pwr_cons := int(latest_telemetry.get("power_consumed", 0))
	var pwr_state := int(latest_telemetry.get("power_state", 0))
	var ent_cnt := int(latest_telemetry.get("entity_count", 0))
	var ent_cap := int(latest_telemetry.get("entity_cap", 200))
	var xp_pts := int(latest_telemetry.get("commander_xp_points", 0))
	var sw_count := int(latest_telemetry.get("active_superweapon_count", 0))
	var sw_ticks := int(latest_telemetry.get("superweapon_remaining_ticks", 0))
	var stalemate_ticks := int(latest_telemetry.get("stalemate_warning_ticks", 0))
	var outcome := int(latest_telemetry.get("match_outcome", 0))

	_lbl_cash.text = "%s: %d" % [tr["cash"], cash]
	_lbl_power.text = "%s: %d/%d" % [tr["power"], pwr_prod, pwr_cons]
	if pwr_state == 0:
		_lbl_power.modulate = Color(0.32, 0.96, 0.56, 1.0)
	elif pwr_state == 1:
		_lbl_power.modulate = Color(1.0, 0.78, 0.22, 1.0)
	else:
		_lbl_power.modulate = Color(1.0, 0.28, 0.24, 1.0)

	_lbl_cap.text = "%s: %d/%d" % [tr["cap"], ent_cnt, ent_cap]
	_lbl_xp.text = "%s: %d" % [tr["xp"], xp_pts]
	if sw_count > 0:
		_lbl_sw.text = "SW:%d (%ds)" % [sw_count, int(sw_ticks / 20)]
		_lbl_sw.visible = true
	else:
		_lbl_sw.visible = false
	_lbl_fps.text = "%dHz p95:%.1fms" % [governor_fps_cap, p95_frame_ms]

	# Banner: Match Outcome > Stalemate Warning > 2-tier Power Alert
	if outcome == 1:
		_banner_panel.visible = true
		_lbl_banner.text = tr["victory"]
	elif outcome == 2:
		_banner_panel.visible = true
		_lbl_banner.text = tr["defeat"]
	elif outcome == 3:
		_banner_panel.visible = true
		_lbl_banner.text = tr["draw"]
	elif stalemate_ticks > 0:
		_banner_panel.visible = true
		_lbl_banner.text = "%s %ds" % [tr["stalemate"], int(stalemate_ticks / 20)]
	elif pwr_state == 2:
		_banner_panel.visible = true
		_lbl_banner.text = tr["blackout"]
	elif pwr_state == 1:
		_banner_panel.visible = true
		_lbl_banner.text = tr["low_power"]
	else:
		_banner_panel.visible = false

	# Selected Entity Inspector
	var sel: Dictionary = latest_telemetry.get("selected_entity", {})
	var sel_id := int(sel.get("entity_id", 0))
	if sel_id > 0:
		var proto := str(sel.get("prototype_id", "unit"))
		var hp_c := int(sel.get("hp_current", 0))
		var hp_m := maxi(1, int(sel.get("hp_max", 1)))
		var vet := int(sel.get("veterancy_rank", 0))
		var sq_a := int(sel.get("squad_alive", 0))
		var sq_m := int(sel.get("squad_max", 0))
		_lbl_selected.text = "#%d %s | HP %d/%d | V%d | SQ %d/%d" % [sel_id, proto, hp_c, hp_m, vet, sq_a, sq_m]
	else:
		_lbl_selected.text = "ATC vs VID | T:%d | VIS:%d" % [
			int(latest_telemetry.get("tick", 0)),
			int(latest_telemetry.get("visible_entity_count", 0))
		]

	# Production Queues (`production_queues[32]`)
	var queues: Array = latest_telemetry.get("production_queues", [])
	if queues.size() > 0:
		var q0: Dictionary = queues[0]
		var pct := int(int(q0.get("progress_bps", 0)) / 100)
		var paused_str := " [PAUSED]" if bool(q0.get("is_paused", false)) else ""
		_lbl_queues.text = "Q:%d | x%d %d%%%s" % [queues.size(), int(q0.get("queued_count", 0)), pct, paused_str]
	else:
		_lbl_queues.text = "Q:0"

	# Tactical Pings (`tactical_pings[16]`)
	var pings: Array = latest_telemetry.get("tactical_pings", [])
	_lbl_pings.text = "PINGS:%d | BLIPS:%d" % [
		pings.size(),
		(latest_telemetry.get("radar_blips", PackedInt32Array()) as PackedInt32Array).size()
	]

	# Minimap Border Power Color & Sensor-Rate Upload (4-10 Hz strictly!)
	if pwr_state == 0:
		_minimap_panel.self_modulate = Color(0.16, 0.24, 0.34, 0.94)
	elif pwr_state == 1:
		_minimap_panel.self_modulate = Color(0.76, 0.52, 0.12, 0.95)
	else:
		_minimap_panel.self_modulate = Color(0.72, 0.16, 0.14, 0.95)

	if allow_minimap_upload:
		_upload_minimap_texture_sensor_rate()

func _upload_minimap_texture_sensor_rate() -> void:
	if sim_bridge == null or _minimap_rect == null:
		return
	var map_sz: Vector2i = sim_bridge.call("get_map_size_tiles")
	if map_sz.x <= 0 or map_sz.y <= 0:
		return
	var rgba: PackedByteArray = sim_bridge.call("compose_minimap_rgba")
	if rgba.size() != map_sz.x * map_sz.y * 4:
		return
	var img := Image.create_from_data(map_sz.x, map_sz.y, false, Image.FORMAT_RGBA8, rgba)
	if _minimap_tex == null or _minimap_w != map_sz.x or _minimap_h != map_sz.y:
		_minimap_w = map_sz.x
		_minimap_h = map_sz.y
		_minimap_tex = ImageTexture.create_from_image(img)
		_minimap_rect.texture = _minimap_tex
	else:
		_minimap_tex.update(img)
	_minimap_upload_accum_sec = 0.0
	_last_minimap_sim_tick = int(sim_bridge.call("current_tick"))
	minimap_texture_upload_count += 1

func set_language_rtl(arabic_rtl: bool) -> void:
	is_arabic_rtl = arabic_rtl
	_apply_language_and_handedness()

func set_left_handed(left_handed: bool) -> void:
	is_left_handed = left_handed
	_apply_language_and_handedness()

func set_drawer_expanded(expanded: bool) -> void:
	drawer_expanded = expanded
	if _context_drawer != null:
		_context_drawer.visible = expanded
	_apply_language_and_handedness()

## Returns exact fraction of viewport area covered by visible HUD panels (MUST be <= 0.28 -> >= 72% open viewport!).
func measure_hud_coverage_ratio() -> float:
	var vp := get_viewport().get_visible_rect().size
	var vp_area := maxf(1.0, vp.x * vp.y)
	var covered := 0.0
	var panels: Array[Control] = [_top_bar, _minimap_panel, _left_pill_bar, _context_drawer, _banner_panel]
	for panel in panels:
		if panel != null and panel.visible:
			var r: Rect2 = panel.get_global_rect()
			covered += maxf(0.0, r.size.x * r.size.y)
	return covered / vp_area

func get_p95_frame_ms() -> float:
	return p95_frame_ms

func get_governor_fps_cap() -> int:
	return governor_fps_cap

func _update_p95_governor(dt_ms: float) -> void:
	_frame_times_ms[_frame_time_cursor] = clampf(dt_ms, 1.0, 250.0)
	_frame_time_cursor = (_frame_time_cursor + 1) % P95_WINDOW_FRAMES
	_frame_time_samples = mini(_frame_time_samples + 1, P95_WINDOW_FRAMES)
	if _frame_time_samples >= 30 and (hud_frame_count % 30) == 0:
		var sorted: Array[float] = []
		sorted.resize(_frame_time_samples)
		for i in range(_frame_time_samples):
			sorted[i] = _frame_times_ms[i]
		sorted.sort()
		var idx := clampi(int(floor(float(_frame_time_samples) * 0.95)), 0, _frame_time_samples - 1)
		p95_frame_ms = sorted[idx]
		if p95_frame_ms > 28.0:
			governor_fps_cap = 30
		elif p95_frame_ms > 19.5:
			governor_fps_cap = 45
		elif p95_frame_ms < 15.0:
			governor_fps_cap = 60

func _build_hud_tree() -> void:
	_root_ctrl = Control.new()
	_root_ctrl.name = "HudRoot"
	_root_ctrl.set_anchors_preset(Control.PRESET_FULL_RECT)
	_root_ctrl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(_root_ctrl)

	var panel_style := StyleBoxFlat.new()
	panel_style.bg_color = Color(0.08, 0.11, 0.16, 0.88)
	panel_style.border_color = Color(0.24, 0.56, 0.82, 0.92)
	panel_style.set_border_width_all(2)
	panel_style.set_corner_radius_all(4)
	panel_style.set_content_margin_all(6)

	# 1. Top Slim Status Bar (`height = 56 px`, all buttons >= 48x48)
	_top_bar = PanelContainer.new()
	_top_bar.name = "TopStatusBar"
	_top_bar.add_theme_stylebox_override("panel", panel_style)
	_top_bar.anchor_left = 0.0
	_top_bar.anchor_right = 1.0
	_top_bar.anchor_top = 0.0
	_top_bar.anchor_bottom = 0.0
	_top_bar.offset_bottom = 60.0
	_root_ctrl.add_child(_top_bar)

	var top_row := HBoxContainer.new()
	top_row.add_theme_constant_override("separation", 12)
	_top_bar.add_child(top_row)

	_lbl_cash = _make_status_label("CREDITS: 5000", Color(0.96, 0.84, 0.28, 1.0))
	_lbl_power = _make_status_label("POWER: 0/0", Color(0.32, 0.96, 0.56, 1.0))
	_lbl_cap = _make_status_label("CAP: 0/200", Color(0.84, 0.92, 1.0, 1.0))
	_lbl_xp = _make_status_label("XP: 0", Color(0.42, 0.82, 1.0, 1.0))
	_lbl_sw = _make_status_label("", Color(1.0, 0.36, 0.28, 1.0))
	_lbl_sw.visible = false
	_lbl_fps = _make_status_label("60Hz", Color(0.68, 0.78, 0.88, 1.0))
	for lbl in [_lbl_cash, _lbl_power, _lbl_cap, _lbl_xp, _lbl_sw]:
		top_row.add_child(lbl)

	var spacer := Control.new()
	spacer.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	top_row.add_child(spacer)
	top_row.add_child(_lbl_fps)

	_btn_compass = _make_touch_button("N", func():
		if camera_controller != null:
			camera_controller.reset_north_up_compass()
	)
	_btn_lang = _make_touch_button("EN", func():
		set_language_rtl(!is_arabic_rtl)
	)
	_btn_hand = _make_touch_button("RH", func():
		set_left_handed(!is_left_handed)
	)
	_btn_drawer_toggle = _make_touch_button("HIDE", func():
		set_drawer_expanded(!drawer_expanded)
	)
	for b in [_btn_compass, _btn_lang, _btn_hand, _btn_drawer_toggle]:
		top_row.add_child(b)

	# 2. Alert / Stalemate / Outcome Banner (collapsed by default)
	_banner_panel = PanelContainer.new()
	_banner_panel.name = "AlertBanner"
	_banner_panel.add_theme_stylebox_override("panel", panel_style)
	_banner_panel.anchor_left = 0.32
	_banner_panel.anchor_right = 0.68
	_banner_panel.anchor_top = 0.0
	_banner_panel.anchor_bottom = 0.0
	_banner_panel.offset_top = 66.0
	_banner_panel.offset_bottom = 104.0
	_banner_panel.visible = false
	_root_ctrl.add_child(_banner_panel)

	_lbl_banner = _make_status_label("", Color(1.0, 0.82, 0.24, 1.0))
	_lbl_banner.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_banner_panel.add_child(_lbl_banner)

	# 3. North-Up Minimap Panel (`224x224` pixel-crisp nearest + 60 FPS Frustum overlay)
	_minimap_panel = PanelContainer.new()
	_minimap_panel.name = "MinimapPanel"
	_minimap_panel.add_theme_stylebox_override("panel", panel_style)
	_minimap_panel.custom_minimum_size = Vector2(228.0, 228.0)
	_root_ctrl.add_child(_minimap_panel)

	var mm_wrap := Control.new()
	mm_wrap.custom_minimum_size = Vector2(216.0, 216.0)
	mm_wrap.gui_input.connect(_on_minimap_gui_input)
	_minimap_panel.add_child(mm_wrap)

	_minimap_rect = TextureRect.new()
	_minimap_rect.set_anchors_preset(Control.PRESET_FULL_RECT)
	_minimap_rect.stretch_mode = TextureRect.STRETCH_SCALE
	_minimap_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_minimap_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	mm_wrap.add_child(_minimap_rect)

	_minimap_frustum_overlay = _MinimapFrustumDrawer.new()
	_minimap_frustum_overlay.set_anchors_preset(Control.PRESET_FULL_RECT)
	_minimap_frustum_overlay.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_minimap_frustum_overlay.hud_owner = self
	mm_wrap.add_child(_minimap_frustum_overlay)

	# 4. Left-Thumb Pill Bar (`Lasso`, `Form`, `X` Deselect, `B1..B4` Battalions — all >= 48x48dp)
	_left_pill_bar = PanelContainer.new()
	_left_pill_bar.name = "ThumbPillBar"
	_left_pill_bar.add_theme_stylebox_override("panel", panel_style)
	_root_ctrl.add_child(_left_pill_bar)

	var pill_row := HBoxContainer.new()
	pill_row.add_theme_constant_override("separation", 6)
	_left_pill_bar.add_child(pill_row)

	_btn_lasso = _make_touch_button("LASSO", func():
		if touch_fsm != null:
			touch_fsm.set_lasso_pill_active(!touch_fsm.lasso_pill_active)
	)
	_btn_form = _make_touch_button("FORM", func():
		pass
	)
	_btn_form.button_down.connect(func():
		if touch_fsm != null:
			touch_fsm.set_form_pill_held(true)
	)
	_btn_form.button_up.connect(func():
		if touch_fsm != null:
			touch_fsm.set_form_pill_held(false)
	)
	var btn_deselect := _make_touch_button("X", func():
		if touch_fsm != null:
			touch_fsm.clear_selection()
	)
	pill_row.add_child(_btn_lasso)
	pill_row.add_child(_btn_form)
	pill_row.add_child(btn_deselect)

	for b_idx in range(4):
		var captured_idx := b_idx
		var b_btn := _make_touch_button("B%d" % (captured_idx + 1), func():
			if touch_fsm != null:
				touch_fsm.recall_battalion(captured_idx)
		)
		pill_row.add_child(b_btn)

	# 5. Collapsible Context Command Drawer (`<= 380x220` compact tactical drawer)
	_context_drawer = PanelContainer.new()
	_context_drawer.name = "ContextCommandDrawer"
	_context_drawer.add_theme_stylebox_override("panel", panel_style)
	_context_drawer.custom_minimum_size = Vector2(380.0, 212.0)
	_root_ctrl.add_child(_context_drawer)

	var drawer_col := VBoxContainer.new()
	drawer_col.add_theme_constant_override("separation", 6)
	_context_drawer.add_child(drawer_col)

	_lbl_selected = _make_status_label("ATC vs VID", Color(0.88, 0.96, 1.0, 1.0))
	_lbl_queues = _make_status_label("Q:0", Color(0.46, 0.94, 0.72, 1.0))
	_lbl_pings = _make_status_label("PINGS:0 | BLIPS:0", Color(0.92, 0.80, 0.42, 1.0))
	drawer_col.add_child(_lbl_selected)
	drawer_col.add_child(_lbl_queues)
	drawer_col.add_child(_lbl_pings)

	var cmd_grid := GridContainer.new()
	cmd_grid.columns = 4
	cmd_grid.add_theme_constant_override("h_separation", 6)
	cmd_grid.add_theme_constant_override("v_separation", 6)
	drawer_col.add_child(cmd_grid)

	cmd_grid.add_child(_make_touch_button("PWR", func():
		if touch_fsm != null:
			touch_fsm.enter_build_placement("atc_fusion_plant", Vector2i(2, 2))
	))
	cmd_grid.add_child(_make_touch_button("INF", func():
		_enqueue_from_owned_producer("atc_infantry_barracks", "atc_sentinel_squad")
	))
	cmd_grid.add_child(_make_touch_button("MBT", func():
		_enqueue_from_owned_producer("atc_war_factory", "atc_vanguard_mbt")
	))
	cmd_grid.add_child(_make_touch_button("PAUSE", func():
		_pause_owned_producer("atc_infantry_barracks")
	))
	cmd_grid.add_child(_make_touch_button("RALLY", func():
		if sim_bridge != null and camera_controller != null:
			var prod_id: int = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, "atc_war_factory")
			if prod_id > 0:
				sim_bridge.call("submit_command", local_player_slot, 20, 0, prod_id, 0, 5400, 6600, 0, 0, PackedInt32Array())
	))
	cmd_grid.add_child(_make_touch_button("PING", func():
		if sim_bridge != null and camera_controller != null:
			var fx := int(round(camera_controller.focus_ground_m.x * 100.0))
			var fy := int(round(camera_controller.focus_ground_m.z * 100.0))
			sim_bridge.call("submit_command", local_player_slot, 25, 0, 0, 0, fx, fy, 0, 0, PackedInt32Array())
	))
	cmd_grid.add_child(_make_touch_button("MCR", func():
		if sim_bridge != null:
			var mcr_id: int = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, "atc_command_mcr")
			if mcr_id > 0:
				sim_bridge.call("submit_command", local_player_slot, 15, 0, mcr_id, 0, 0, 0, 0, 0, PackedInt32Array([mcr_id]))
	))
	cmd_grid.add_child(_make_touch_button("A-MV", func():
		if touch_fsm != null:
			touch_fsm.toggle_attack_move_armed()
	))

	# 6. 6-Slice Radial Wheel & Lasso Overlays
	_radial_overlay = _RadialAndLassoOverlay.new()
	_radial_overlay.set_anchors_preset(Control.PRESET_FULL_RECT)
	_radial_overlay.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_radial_overlay.hud_owner = self
	_root_ctrl.add_child(_radial_overlay)

func _apply_language_and_handedness() -> void:
	if _root_ctrl == null:
		return
	var dir := Control.LAYOUT_DIRECTION_RTL if is_arabic_rtl else Control.LAYOUT_DIRECTION_LTR
	_top_bar.layout_direction = dir
	_context_drawer.layout_direction = dir
	_left_pill_bar.layout_direction = dir
	_btn_lang.text = "AR" if is_arabic_rtl else "EN"
	_btn_hand.text = "LH" if is_left_handed else "RH"
	var tr: Dictionary = LABELS_AR if is_arabic_rtl else LABELS_EN
	_btn_drawer_toggle.text = tr["drawer_close"] if drawer_expanded else tr["drawer_open"]

	# Decoupled Handedness anchoring (`Right-Handed`: Minimap Top-Left, Pills Bottom-Left, Drawer Bottom-Right)
	if not is_left_handed:
		_minimap_panel.anchor_left = 0.0
		_minimap_panel.anchor_right = 0.0
		_minimap_panel.anchor_top = 0.0
		_minimap_panel.anchor_bottom = 0.0
		_minimap_panel.offset_left = 10.0
		_minimap_panel.offset_top = 68.0
		_minimap_panel.offset_right = 238.0
		_minimap_panel.offset_bottom = 296.0

		_left_pill_bar.anchor_left = 0.0
		_left_pill_bar.anchor_right = 0.0
		_left_pill_bar.anchor_top = 1.0
		_left_pill_bar.anchor_bottom = 1.0
		_left_pill_bar.offset_left = 10.0
		_left_pill_bar.offset_top = -68.0
		_left_pill_bar.offset_right = 396.0
		_left_pill_bar.offset_bottom = -8.0

		_context_drawer.anchor_left = 1.0
		_context_drawer.anchor_right = 1.0
		_context_drawer.anchor_top = 1.0
		_context_drawer.anchor_bottom = 1.0
		_context_drawer.offset_left = -394.0
		_context_drawer.offset_top = -224.0
		_context_drawer.offset_right = -10.0
		_context_drawer.offset_bottom = -8.0
	else:
		_minimap_panel.anchor_left = 1.0
		_minimap_panel.anchor_right = 1.0
		_minimap_panel.anchor_top = 0.0
		_minimap_panel.anchor_bottom = 0.0
		_minimap_panel.offset_left = -238.0
		_minimap_panel.offset_top = 68.0
		_minimap_panel.offset_right = -10.0
		_minimap_panel.offset_bottom = 296.0

		_left_pill_bar.anchor_left = 1.0
		_left_pill_bar.anchor_right = 1.0
		_left_pill_bar.anchor_top = 1.0
		_left_pill_bar.anchor_bottom = 1.0
		_left_pill_bar.offset_left = -396.0
		_left_pill_bar.offset_top = -68.0
		_left_pill_bar.offset_right = -10.0
		_left_pill_bar.offset_bottom = -8.0

		_context_drawer.anchor_left = 0.0
		_context_drawer.anchor_right = 0.0
		_context_drawer.anchor_top = 1.0
		_context_drawer.anchor_bottom = 1.0
		_context_drawer.offset_left = 10.0
		_context_drawer.offset_top = -224.0
		_context_drawer.offset_right = 394.0
		_context_drawer.offset_bottom = -8.0

func _enqueue_from_owned_producer(producer_proto: String, unit_proto: String) -> void:
	if sim_bridge == null:
		return
	var prod_id: int = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, producer_proto)
	var unit_hash: int = sim_bridge.call("lookup_prototype_hash", unit_proto)
	if prod_id > 0 and unit_hash > 0:
		sim_bridge.call("submit_command", local_player_slot, 19, 0, unit_hash, prod_id, 0, 0, 0, 0, PackedInt32Array())

func _pause_owned_producer(producer_proto: String) -> void:
	if sim_bridge == null:
		return
	var prod_id: int = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, producer_proto)
	if prod_id > 0:
		sim_bridge.call("submit_command", local_player_slot, 28, 0, prod_id, 0, 0, 0, 0, 0, PackedInt32Array())

func _on_minimap_gui_input(ev: InputEvent) -> void:
	if camera_controller == null or _minimap_w <= 0 or _minimap_h <= 0:
		return
	var pressed := false
	var pos := Vector2.ZERO
	if ev is InputEventMouseButton and (ev as InputEventMouseButton).pressed:
		pressed = true
		pos = (ev as InputEventMouseButton).position
	elif ev is InputEventMouseMotion and ((ev as InputEventMouseMotion).button_mask & MOUSE_BUTTON_MASK_LEFT) != 0:
		pressed = true
		pos = (ev as InputEventMouseMotion).position
	elif ev is InputEventScreenTouch and (ev as InputEventScreenTouch).pressed:
		pressed = true
		pos = (ev as InputEventScreenTouch).position
	if pressed:
		var sz := _minimap_rect.size
		if sz.x > 1.0 and sz.y > 1.0:
			var u := clampf(pos.x / sz.x, 0.0, 1.0)
			var v := clampf(pos.y / sz.y, 0.0, 1.0)
			camera_controller.jump_to_world_cm(int(u * float(_minimap_w) * 300.0), int(v * float(_minimap_h) * 300.0))

func _on_radial_wheel_updated(active: bool, center_px: Vector2, active_slice: int, _labels: PackedStringArray) -> void:
	_radial_active = active
	_radial_center_px = center_px
	_radial_slice = active_slice
	if _radial_overlay != null:
		_radial_overlay.queue_redraw()

func _on_lasso_rect_updated(active: bool, rect_px: Rect2) -> void:
	_lasso_active = active
	_lasso_rect_px = rect_px
	if _radial_overlay != null:
		_radial_overlay.queue_redraw()

func _on_mode_pills_changed(lasso_active: bool, form_held: bool, _attack_move: bool) -> void:
	if _btn_lasso != null:
		_btn_lasso.modulate = Color(0.32, 0.96, 0.62, 1.0) if lasso_active else Color(1.0, 1.0, 1.0, 1.0)
	if _btn_form != null:
		_btn_form.modulate = Color(0.28, 0.88, 1.0, 1.0) if form_held else Color(1.0, 1.0, 1.0, 1.0)

func _on_camera_snap_changed(snap_index: int, _az_cdeg: int) -> void:
	if _btn_compass != null:
		const COMPASS_LABELS := ["N", "E", "S", "W"]
		_btn_compass.text = COMPASS_LABELS[snap_index & 3]

static func _make_status_label(text: String, col: Color) -> Label:
	var lbl := Label.new()
	lbl.text = text
	lbl.modulate = col
	lbl.add_theme_font_size_override("font_size", 15)
	return lbl

static func _make_touch_button(text: String, on_pressed: Callable) -> Button:
	var btn := Button.new()
	btn.text = text
	btn.custom_minimum_size = Vector2(48.0, 48.0) # Strict >= 48dp minimum touch target
	btn.focus_mode = Control.FOCUS_NONE
	btn.pressed.connect(on_pressed)
	return btn

class _MinimapFrustumDrawer extends Control:
	var hud_owner: IronHorizonHudController = null

	func _draw() -> void:
		if hud_owner == null or hud_owner.camera_controller == null:
			return
		var mw := float(maxi(1, hud_owner._minimap_w)) * 300.0
		var mh := float(maxi(1, hud_owner._minimap_h)) * 300.0
		var bounds := hud_owner.camera_controller.get_frustum_ground_bounds_cm()
		var x0 := clampf(float(bounds.position.x) / mw, 0.0, 1.0) * size.x
		var y0 := clampf(float(bounds.position.y) / mh, 0.0, 1.0) * size.y
		var w := clampf(float(bounds.size.x) / mw, 0.04, 1.0) * size.x
		var h := clampf(float(bounds.size.y) / mh, 0.04, 1.0) * size.y
		draw_rect(Rect2(x0, y0, minf(w, size.x - x0), minf(h, size.y - y0)), Color(1.0, 0.96, 0.42, 0.95), false, 2.0)

class _RadialAndLassoOverlay extends Control:
	var hud_owner: IronHorizonHudController = null

	func _draw() -> void:
		if hud_owner == null:
			return
		if hud_owner._lasso_active:
			draw_rect(hud_owner._lasso_rect_px, Color(0.24, 0.88, 0.62, 0.16), true)
			draw_rect(hud_owner._lasso_rect_px, Color(0.28, 0.96, 0.68, 0.92), false, 2.0)
		if hud_owner._radial_active:
			var c := hud_owner._radial_center_px
			draw_arc(c, 74.0, 0.0, TAU, 36, Color(0.22, 0.78, 0.98, 0.90), 3.0)
			for i in range(6):
				var ang := float(i) * (TAU / 6.0)
				draw_line(c + Vector2.from_angle(ang) * 24.0, c + Vector2.from_angle(ang) * 74.0, Color(0.75, 0.88, 1.0, 0.65), 1.5)
				if i == hud_owner._radial_slice:
					var mid_ang := ang + (TAU / 12.0)
					draw_circle(c + Vector2.from_angle(mid_ang) * 50.0, 14.0, Color(1.0, 0.74, 0.20, 0.88))
