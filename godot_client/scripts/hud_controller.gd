class_name IronHorizonHudController
extends CanvasLayer

## Normative Collapsible Responsive HUD (v4.2 SPEC.md §3.3 & §8.2):
## - Open Viewport >= 72% (HUD panels <= 28% of viewport area)
## - All interactive buttons >= 48x48dp touch targets
## - Full AR RTL / EN LTR decoupled from Left/Right HUD Handedness
## - Categorized, 100% data-driven Production/Command Drawer powered by IronHorizonEntityCatalog
## - Unified dark-steel faction-accented styling via IronHorizonUiTheme
## - Integrated IronHorizonEntityInfoCard (hidden by default; opened via (i), hover, long-press, or selected-entity panel)
## - Bound live to PlayerHudTelemetry, production_queues[32], tactical_pings[16], radar_blips[600]
## - North-Up Minimap + 60 FPS Frustum Rect with texture uploads strictly throttled to sensor cadence (4-10 Hz)
## - p95 Frame-Time Governor (60 / 45 / 30 FPS tiers)

const MINIMAP_UPLOAD_INTERVAL_SEC: float = 0.20 # 5 Hz sensor-rate cap (strictly inside 4-10 Hz)
const P95_WINDOW_FRAMES: int = 120

const DRAWER_TABS: PackedStringArray = [
	"buildings",
	"defenses",
	"infantry",
	"vehicles",
	"air_naval",
	"commands",
]

const DRAWER_TAB_I18N_KEYS: Dictionary = {
	"buildings": "cat_buildings",
	"defenses": "cat_defenses",
	"infantry": "cat_infantry",
	"vehicles": "cat_vehicles",
	"air_naval": "cat_air_naval",
	"commands": "cat_commands",
}

const LEGACY_ROLE_BY_CONTROL_ID: Dictionary = {
	"btn_pwr": "pwr",
	"btn_ref": "ref",
	"btn_bks": "bks",
	"btn_fac": "fac",
	"btn_tur": "tur",
	"btn_inf": "inf",
	"btn_mbt": "mbt",
}

const LABELS_EN: Dictionary = {
	"cash": "CREDITS",
	"power": "POWER",
	"cap": "CAP",
	"xp": "XP",
	"missions": "MSN",
	"codex": "CDX",
	"map": "MAP",
	"clarity": "CLR",
	"drawer_open": "CMD",
	"drawer_close": "HIDE",
	"lasso": "LASSO",
	"form": "FORM",
	"deselect": "X",
	"pause_q": "PAUSE",
	"rally": "RALLY",
	"ping": "PING",
	"mcr": "MCR",
	"atk_move": "A-MV",
	"queue": "Q",
	"paused": "PAUSED",
	"pings": "PINGS",
	"blips": "BLIPS",
	"tick": "T",
	"vis": "VIS",
	"low_power": "LOW POWER — RADAR OFFLINE",
	"blackout": "BLACKOUT — SYSTEMS DOWN",
	"stalemate": "STALEMATE DRAW IN",
	"victory": "VICTORY",
	"defeat": "DEFEAT",
	"draw": "DRAW / NO CONTEST",
	"cat_buildings": "Bldgs",
	"cat_defenses": "Def",
	"cat_infantry": "Inf",
	"cat_vehicles": "Veh",
	"cat_air_naval": "Air/Sea",
	"cat_commands": "Cmd",
	"menu_settings": "Settings",
	"menu_language": "Language",
	"menu_handedness": "Handedness",
	"menu_clarity": "Visual Clarity",
	"menu_compass": "Compass",
	"power_ok": "OK",
	"power_low": "LOW",
	"power_blackout": "OUT",
	"superweapon_ready": "SW READY",
	"locked": "Locked",
	"insufficient_funds": "No Funds",
	"insufficient_power": "Low Power",
}

const LABELS_AR: Dictionary = {
	"cash": "رصيد",
	"power": "طاقة",
	"cap": "وحدات",
	"xp": "خبرة",
	"missions": "مهمات",
	"codex": "موسوعة",
	"map": "خريطة",
	"clarity": "وضوح",
	"drawer_open": "أوامر",
	"drawer_close": "إخفاء",
	"lasso": "تحديد",
	"form": "تشكيل",
	"deselect": "إلغاء",
	"pause_q": "إيقاف",
	"rally": "تجمع",
	"ping": "إشارة",
	"mcr": "قيادة",
	"atk_move": "هجوم",
	"queue": "طابور",
	"paused": "متوقف",
	"pings": "إشارات",
	"blips": "أهداف",
	"tick": "د",
	"vis": "مرئي",
	"low_power": "طاقة منخفضة — الرادار متوقف",
	"blackout": "انقطاع كامل للطاقة",
	"stalemate": "تعادل تلقائي خلال",
	"victory": "انتصار",
	"defeat": "هزيمة",
	"draw": "تعادل",
	"cat_buildings": "المباني",
	"cat_defenses": "الدفاعات",
	"cat_infantry": "المشاة",
	"cat_vehicles": "المركبات",
	"cat_air_naval": "جوي وبحري",
	"cat_commands": "الأوامر",
	"menu_settings": "الإعدادات",
	"menu_language": "اللغة",
	"menu_handedness": "جهة التحكم",
	"menu_clarity": "وضوح القتال",
	"menu_compass": "البوصلة",
	"power_ok": "مستقرة",
	"power_low": "منخفضة",
	"power_blackout": "انقطاع",
	"superweapon_ready": "سلاح جاهز",
	"locked": "مغلق",
	"insufficient_funds": "رصيد غير كافٍ",
	"insufficient_power": "طاقة منخفضة",
}

const FACTION_PROTO_MAP: Dictionary = {
	"atc": {
		"hq": "atc_command_hq",
		"mcr": "atc_command_mcr",
		"pwr": "atc_fusion_plant",
		"ref": "atc_supply_refinery",
		"bks": "atc_infantry_barracks",
		"fac": "atc_war_factory",
		"tur": "atc_laser_ciws_turret",
		"inf": "atc_sentinel_squad",
		"mbt": "atc_vanguard_mbt",
	},
	"vid": {
		"hq": "vid_command_hq",
		"mcr": "vid_command_mcr",
		"pwr": "vid_reactor_core",
		"ref": "vid_supply_refinery",
		"bks": "vid_infantry_barracks",
		"fac": "vid_war_factory",
		"tur": "vid_autocannon_bunker",
		"inf": "vid_shock_guards",
		"mbt": "vid_ursus_mbt",
	},
	"hfs": {
		"hq": "hfs_command_hq",
		"mcr": "hfs_command_mcr",
		"pwr": "hfs_modular_generator",
		"ref": "hfs_supply_refinery",
		"bks": "hfs_infantry_barracks",
		"fac": "hfs_war_factory",
		"tur": "hfs_ciws_flak_turret",
		"inf": "hfs_raider_cell",
		"mbt": "hfs_hyena_salvage_tank",
	},
}

var sim_bridge: Node = null
var camera_controller: IronHorizonCameraController = null
var touch_fsm: IronHorizonTouchInputFsm = null
var platform_services: IronHorizonPlatformServices = null
var protected_audio_mixer: IronHorizonProtectedAudioMixer = null
var local_player_slot: int = 0

var is_arabic_rtl: bool = false
var is_left_handed: bool = false
var is_competitive_clarity_mode: bool = false
var drawer_expanded: bool = true

# Shared Catalog & Theme
var _catalog: IronHorizonEntityCatalog = null
var _built_drawer_faction: String = ""
var _built_drawer_rtl: bool = false
var _active_drawer_tab: String = "buildings"
var _last_owned_check_tick: int = -999
var _cached_owned_ids: PackedStringArray = PackedStringArray()
var _proto_hash_to_id: Dictionary = {}
var _selected_entity_proto: String = ""
var _compass_snap_index: int = 0

# UI Root & Panels (tracked for exact viewport coverage measurement)
var _root_ctrl: Control = null
var _panel_style: StyleBoxFlat = null
var _top_bar: PanelContainer = null
var _top_row: HBoxContainer = null
var _telemetry_group: PanelContainer = null
var _telemetry_row: HBoxContainer = null
var _power_meter_wrap: HBoxContainer = null
var _power_bar_bg: ColorRect = null
var _power_bar_fill: ColorRect = null
var _lbl_power_state: Label = null
var _nav_group: HBoxContainer = null
var _settings_popover: PanelContainer = null
var _settings_vbox: VBoxContainer = null

var _minimap_panel: PanelContainer = null
var _minimap_wrap: Control = null
var _left_pill_bar: PanelContainer = null
var _pill_row: HBoxContainer = null
var _context_drawer: PanelContainer = null
var _drawer_col: VBoxContainer = null
var _selected_panel_btn: Button = null
var _selected_info_badge: Label = null
var _drawer_meta_row: HBoxContainer = null
var _drawer_tab_row: HBoxContainer = null
var _drawer_scroll: ScrollContainer = null
var _drawer_tab_buttons: Dictionary = {} # tab_id -> Button
var _drawer_tab_grids: Dictionary = {} # tab_id -> GridContainer
var _entity_buttons_by_id: Dictionary = {} # entity_id -> Button
var _entity_tab_by_id: Dictionary = {} # entity_id -> tab_id
var _control_tab_by_id: Dictionary = {} # control_id -> tab_id
var _cmd_buttons: Array[Button] = []
var _cmd_btn_keys: Array[String] = []

var _banner_panel: PanelContainer = null
var _radial_overlay: Control = null
var _lasso_overlay: Control = null

var _top_labels: Array[Label] = []
var _drawer_labels: Array[Label] = []
var _top_buttons: Array[Button] = []
var _settings_buttons: Array[Button] = []
var _pill_buttons: Array[Button] = []

var _ui_scale: float = 1.0
var _last_target_ui_scale: float = 1.0
var _safe_insets_px: Vector4i = Vector4i.ZERO
var _safe_insets_canvas: Vector4 = Vector4.ZERO
var _last_layout_vp_size: Vector2 = Vector2.ZERO
var _debug_safe_area_override_px: Vector4i = Vector4i(-1, -1, -1, -1)
var _debug_dpi_override: float = -1.0
var _debug_mobile_override: int = -1

# Dynamic Labels & Widgets
var _lbl_cash: Label = null
var _lbl_power: Label = null
var _lbl_cap: Label = null
var _lbl_xp: Label = null
var _lbl_sw: Label = null
var _lbl_fps: Label = null
var _lbl_banner: Label = null
var _btn_missions: Button = null
var _btn_codex: Button = null
var _btn_map: Button = null
var _btn_settings: Button = null
var _btn_compass: Button = null
var _btn_clarity: Button = null
var _btn_lang: Button = null
var _btn_hand: Button = null
var _btn_drawer_toggle: Button = null
var _btn_lasso: Button = null
var _btn_form: Button = null
var _btn_deselect: Button = null
var _controls_by_id: Dictionary = {}
var _scenario_overlay: IronHorizonScenarioHudOverlay = null
var _info_card: IronHorizonEntityInfoCard = null
var _codex_ctrl: IronHorizonCodexController = null
var _i18n_en: Dictionary = {}
var _i18n_ar: Dictionary = {}
var _i18n_loaded_from_bridge: bool = false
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
	_ensure_catalog_loaded(false)
	_ensure_i18n_loaded(false)
	_build_hud_tree()
	var vp := get_viewport()
	if vp != null and not vp.size_changed.is_connected(_on_viewport_size_changed):
		vp.size_changed.connect(_on_viewport_size_changed)
	_apply_language_and_handedness()
	call_deferred("_sync_responsive_layout_if_changed")

func bind_systems(
	bridge: Node,
	cam: IronHorizonCameraController,
	fsm: IronHorizonTouchInputFsm,
	player_slot: int = 0,
	platform: IronHorizonPlatformServices = null,
	audio_mixer: IronHorizonProtectedAudioMixer = null
) -> void:
	sim_bridge = bridge
	camera_controller = cam
	touch_fsm = fsm
	local_player_slot = player_slot
	if platform != null:
		platform_services = platform
	elif platform_services == null and get_parent() != null:
		platform_services = get_parent().get_node_or_null("PlatformServices") as IronHorizonPlatformServices
	if audio_mixer != null:
		protected_audio_mixer = audio_mixer
	elif protected_audio_mixer == null and get_parent() != null:
		protected_audio_mixer = get_parent().get_node_or_null("ProtectedAudioMixer") as IronHorizonProtectedAudioMixer
	set_competitive_clarity_mode(is_competitive_clarity_mode)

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

	_ensure_catalog_loaded(true)
	_ensure_i18n_loaded(true)
	if _info_card != null:
		_info_card.set_catalog(_catalog)
	_last_owned_check_tick = -999
	_clear_catalog_portrait_caches()
	_rebuild_drawer_for_active_faction(true)
	_apply_language_and_handedness()
	if _scenario_overlay != null:
		_scenario_overlay.bind_owner(self, sim_bridge)
	if _codex_ctrl != null:
		_codex_ctrl.bind_owner(self, sim_bridge)
		_codex_ctrl.sync_layout_metrics(is_arabic_rtl, is_left_handed, _ui_scale, _safe_insets_canvas)
	_refresh_telemetry_and_ui(true)

func _process(delta: float) -> void:
	hud_frame_count += 1
	_update_p95_governor(delta * 1000.0)
	if hud_frame_count <= 5 or (hud_frame_count % 30) == 0:
		_sync_responsive_layout_if_changed()

	if sim_bridge == null:
		return

	if _scenario_overlay != null:
		_scenario_overlay.update_from_bridge(delta)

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
	var active_fc := _active_faction_code()
	if active_fc != _built_drawer_faction:
		_rebuild_drawer_for_active_faction(true)
		_apply_faction_theme(active_fc)

	latest_telemetry = sim_bridge.call("get_hud_telemetry")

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

	_lbl_cash.text = "%s: %d" % [_tr_ui("cash"), cash]
	_lbl_power.text = "%s: %d/%d" % [_tr_ui("power"), pwr_prod, pwr_cons]
	var pwr_col := IronHorizonUiTheme.COLOR_SUCCESS
	var pwr_state_key := "power_ok"
	if pwr_state == 1:
		pwr_col = IronHorizonUiTheme.COLOR_WARNING
		pwr_state_key = "power_low"
	elif pwr_state >= 2:
		pwr_col = IronHorizonUiTheme.COLOR_DANGER
		pwr_state_key = "power_blackout"
	_lbl_power.modulate = pwr_col
	if _lbl_power_state != null:
		_lbl_power_state.text = _tr_ui(pwr_state_key)
		_lbl_power_state.modulate = pwr_col
	if _power_bar_fill != null and _power_bar_bg != null:
		var ratio := 1.0 if pwr_cons <= 0 else clampf(float(pwr_prod) / float(maxi(1, pwr_cons)), 0.0, 1.0)
		_power_bar_fill.color = pwr_col
		_power_bar_fill.anchor_right = ratio

	_lbl_cap.text = "%s: %d/%d" % [_tr_ui("cap"), ent_cnt, ent_cap]
	_lbl_xp.text = "%s: %d" % [_tr_ui("xp"), xp_pts]
	if sw_count > 0:
		if sw_ticks <= 0:
			_lbl_sw.text = _tr_ui("superweapon_ready")
		else:
			_lbl_sw.text = "SW:%d (%ds)" % [sw_count, int(sw_ticks / 20)]
		_lbl_sw.visible = true
	else:
		_lbl_sw.visible = false
	_lbl_fps.text = "%dHz %.1fms" % [governor_fps_cap, p95_frame_ms]

	# Banner: Match Outcome > Stalemate Warning > 2-tier Power Alert
	if outcome == 1:
		_banner_panel.visible = true
		_lbl_banner.text = _tr_ui("victory")
	elif outcome == 2:
		_banner_panel.visible = true
		_lbl_banner.text = _tr_ui("defeat")
	elif outcome == 3:
		_banner_panel.visible = true
		_lbl_banner.text = _tr_ui("draw")
	elif stalemate_ticks > 0:
		_banner_panel.visible = true
		_lbl_banner.text = "%s %ds" % [_tr_ui("stalemate"), int(stalemate_ticks / 20)]
	elif pwr_state == 2:
		_banner_panel.visible = true
		_lbl_banner.text = _tr_ui("blackout")
	elif pwr_state == 1:
		_banner_panel.visible = true
		_lbl_banner.text = _tr_ui("low_power")
	else:
		_banner_panel.visible = false

	# Selected Entity Inspector (localized via catalog / data/i18n/{en,ar}.json)
	var sel: Dictionary = latest_telemetry.get("selected_entity", {})
	var sel_id := int(sel.get("entity_id", 0))
	if sel_id > 0:
		var proto := str(sel.get("prototype_id", "unit"))
		_selected_entity_proto = proto
		var disp_name := _tr_entity_name(proto)
		var hp_c := int(sel.get("hp_current", 0))
		var hp_m := maxi(1, int(sel.get("hp_max", 1)))
		var vet := int(sel.get("veterancy_rank", 0))
		var sq_a := int(sel.get("squad_alive", 0))
		var sq_m := int(sel.get("squad_max", 0))
		_lbl_selected.text = "#%d %s | HP %d/%d | V%d | SQ %d/%d" % [sel_id, disp_name, hp_c, hp_m, vet, sq_a, sq_m]
		if _selected_info_badge != null:
			_selected_info_badge.visible = true
	else:
		_selected_entity_proto = ""
		var map_lbl := _resolve_current_map_badge()
		_lbl_selected.text = "%s | %s:%d | %s:%d" % [
			map_lbl,
			_tr_ui("tick"),
			int(latest_telemetry.get("tick", 0)),
			_tr_ui("vis"),
			int(latest_telemetry.get("visible_entity_count", 0))
		]
		if _selected_info_badge != null:
			_selected_info_badge.visible = false

	# Production Queues (`production_queues[32]`)
	var queues: Array = latest_telemetry.get("production_queues", [])
	if queues.size() > 0:
		var q0: Dictionary = queues[0]
		var pct := int(int(q0.get("progress_bps", 0)) / 100)
		var paused_str := (" [%s]" % _tr_ui("paused")) if bool(q0.get("is_paused", false)) else ""
		_lbl_queues.text = "%s:%d | x%d %d%%%s" % [_tr_ui("queue"), queues.size(), int(q0.get("queued_count", 0)), pct, paused_str]
	else:
		_lbl_queues.text = "%s:0" % _tr_ui("queue")

	# Tactical Pings (`tactical_pings[16]`)
	var pings: Array = latest_telemetry.get("tactical_pings", [])
	_lbl_pings.text = "%s:%d | %s:%d" % [
		_tr_ui("pings"),
		pings.size(),
		_tr_ui("blips"),
		(latest_telemetry.get("radar_blips", PackedInt32Array()) as PackedInt32Array).size()
	]

	# Update dynamic entity button states (queue badges, prerequisites, funds, power)
	_refresh_drawer_entity_states(cash, pwr_prod - pwr_cons, pwr_state, queues)

	# Minimap Border Power Color & Sensor-Rate Upload (4-10 Hz strictly!)
	if pwr_state == 0:
		_minimap_panel.self_modulate = Color(1.0, 1.0, 1.0, 1.0)
	elif pwr_state == 1:
		_minimap_panel.self_modulate = Color(1.0, 0.82, 0.42, 1.0)
	else:
		_minimap_panel.self_modulate = Color(1.0, 0.42, 0.38, 1.0)

	if allow_minimap_upload:
		_upload_minimap_texture_sensor_rate()

func _refresh_drawer_entity_states(cash: int, net_power: int, pwr_state: int, queues: Array) -> void:
	if _catalog == null or _entity_buttons_by_id.is_empty():
		return
	var cur_tick := int(latest_telemetry.get("tick", 0))
	if abs(cur_tick - _last_owned_check_tick) >= 10 or _last_owned_check_tick < 0:
		_last_owned_check_tick = cur_tick
		_refresh_cached_owned_structures()

	var queue_counts_by_id: Dictionary = {}
	for q_raw in queues:
		if typeof(q_raw) != TYPE_DICTIONARY:
			continue
		var q: Dictionary = q_raw
		var q_hash := int(q.get("prototype_hash_id", 0))
		if q_hash != 0 and _proto_hash_to_id.has(q_hash):
			var eid := str(_proto_hash_to_id[q_hash])
			queue_counts_by_id[eid] = int(queue_counts_by_id.get(eid, 0)) + maxi(1, int(q.get("queued_count", 1)))

	var active_fc := _active_faction_code()
	var locked_str := _tr_ui("locked")
	var low_pwr_str := _tr_ui("insufficient_power")

	# Update only buttons in the currently active tab to stay ultra-lightweight
	var active_grid := _drawer_tab_grids.get(_active_drawer_tab, null) as GridContainer
	if active_grid == null or _active_drawer_tab == "commands":
		return
	for ch in active_grid.get_children():
		var btn := ch as Button
		if btn == null or not btn.has_meta("entity_id"):
			continue
		var eid := str(btn.get_meta("entity_id", ""))
		if eid.is_empty():
			continue
		var ent := _catalog.get_entity(eid)
		var cost := int(ent.get("cost_credits", ent.get("cost", 0)))
		var power_delta := int(ent.get("power_delta", ent.get("power", 0)))
		var q_cnt := int(queue_counts_by_id.get(eid, 0))

		var prereq_unmet := false
		var prereqs := _catalog.get_prereq_status(eid, _cached_owned_ids)
		for p_raw in prereqs:
			if typeof(p_raw) == TYPE_DICTIONARY and not bool((p_raw as Dictionary).get("met", true)):
				prereq_unmet = true
				break

		# For trainable units, also check if any producer in produced_by is owned
		if not prereq_unmet and str(ent.get("entity_kind", "")) == "unit":
			var producers: Array = ent.get("produced_by", [])
			if not producers.is_empty():
				var has_producer := false
				for prod_raw in producers:
					if _cached_owned_ids.has(str(prod_raw)):
						has_producer = true
						break
				if not has_producer:
					prereq_unmet = true

		var btn_state := "normal"
		var badge_txt := ""
		if prereq_unmet:
			btn_state = "locked"
			badge_txt = locked_str
		elif cash < cost:
			btn_state = "insufficient"
		elif power_delta < 0 and (pwr_state >= 2 or (net_power + power_delta) < 0):
			btn_state = "insufficient"
			badge_txt = low_pwr_str

		IronHorizonUiTheme.update_entity_button_state(btn, active_fc, btn_state, q_cnt, badge_txt)

func _refresh_cached_owned_structures() -> void:
	_cached_owned_ids = PackedStringArray()
	if sim_bridge == null or _catalog == null:
		return
	var fc := _active_faction_code()
	var struct_ids := _catalog.list_ids("structure", fc)
	for sid in struct_ids:
		var eid := int(sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, sid))
		if eid > 0:
			_cached_owned_ids.append(sid)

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
	_rebuild_drawer_for_active_faction(false)
	_apply_language_and_handedness()
	if _info_card != null:
		_info_card.set_language_rtl(arabic_rtl)

func set_left_handed(left_handed: bool) -> void:
	is_left_handed = left_handed
	_apply_language_and_handedness()

func set_competitive_clarity_mode(enabled: bool) -> void:
	is_competitive_clarity_mode = enabled
	if sim_bridge != null and sim_bridge.has_method("set_competitive_clarity_mode"):
		sim_bridge.call("set_competitive_clarity_mode", enabled)
	if protected_audio_mixer != null:
		protected_audio_mixer.set_competitive_clarity_mode(enabled)
	_update_clarity_button_visual()

func _update_clarity_button_visual() -> void:
	if _btn_clarity != null:
		var fc := _active_faction_code()
		_btn_clarity.text = _tr_ui("clarity")
		IronHorizonUiTheme.apply_button(_btn_clarity, fc, "active" if is_competitive_clarity_mode else "normal")

func set_drawer_expanded(expanded: bool) -> void:
	drawer_expanded = expanded
	if _context_drawer != null:
		_context_drawer.visible = expanded
	_apply_language_and_handedness()

func select_drawer_tab(tab_id: String) -> void:
	if not DRAWER_TABS.has(tab_id):
		return
	_active_drawer_tab = tab_id
	var fc := _active_faction_code()
	for tid in DRAWER_TABS:
		var grid := _drawer_tab_grids.get(tid, null) as Control
		if grid != null:
			grid.visible = (tid == _active_drawer_tab)
		var tbtn := _drawer_tab_buttons.get(tid, null) as Button
		if tbtn != null:
			_apply_compact_tab_style(tbtn, fc, tid == _active_drawer_tab)
	if _drawer_scroll != null:
		_drawer_scroll.scroll_vertical = 0
	if sim_bridge != null and not latest_telemetry.is_empty():
		var cash := int(latest_telemetry.get("cash", 0))
		var pwr_prod := int(latest_telemetry.get("power_produced", 0))
		var pwr_cons := int(latest_telemetry.get("power_consumed", 0))
		var pwr_state := int(latest_telemetry.get("power_state", 0))
		var queues: Array = latest_telemetry.get("production_queues", [])
		_refresh_drawer_entity_states(cash, pwr_prod - pwr_cons, pwr_state, queues)

func get_active_drawer_tab() -> String:
	return _active_drawer_tab

func get_drawer_tab_entity_ids(tab_id: String) -> PackedStringArray:
	_ensure_catalog_loaded(false)
	if _catalog == null or tab_id == "commands":
		return PackedStringArray()
	return _catalog.list_buildable(_active_faction_code(), tab_id)

func open_settings_menu() -> void:
	if _settings_popover == null:
		return
	_settings_popover.visible = true
	_position_settings_popover()

func close_settings_menu() -> void:
	if _settings_popover != null:
		_settings_popover.visible = false

func is_settings_menu_open() -> bool:
	return _settings_popover != null and _settings_popover.visible

func show_entity_info(entity_id: String, anchor_rect: Rect2 = Rect2()) -> void:
	if _info_card == null or entity_id.is_empty():
		return
	_ensure_catalog_loaded(false)
	_info_card.set_catalog(_catalog)
	_info_card.sync_layout_metrics(is_arabic_rtl, _ui_scale, _safe_insets_canvas)
	_info_card.show_for(entity_id, anchor_rect, _build_info_context())

func hide_entity_info() -> void:
	if _info_card != null:
		_info_card.hide_card()

func get_info_card() -> IronHorizonEntityInfoCard:
	return _info_card

func get_entity_catalog() -> IronHorizonEntityCatalog:
	_ensure_catalog_loaded(false)
	return _catalog

## Returns exact fraction of viewport area covered by visible steady-state HUD panels (MUST be <= 0.28 -> >= 72% open viewport!).
func measure_hud_coverage_ratio() -> float:
	var vp := get_viewport().get_visible_rect().size
	var vp_area := maxf(1.0, vp.x * vp.y)
	var covered := 0.0
	var panels: Array[Control] = [_top_bar, _minimap_panel, _left_pill_bar, _context_drawer, _banner_panel]
	for panel in panels:
		if panel != null and panel.visible:
			var r: Rect2 = panel.get_global_rect()
			covered += maxf(0.0, r.size.x * r.size.y)
	if _scenario_overlay != null:
		for sr in _scenario_overlay.get_gameplay_panel_rects():
			covered += maxf(0.0, sr.size.x * sr.size.y)
	return covered / vp_area

func open_mission_select() -> void:
	close_settings_menu()
	if _scenario_overlay != null:
		_scenario_overlay.open_mission_select()

func close_mission_select() -> void:
	if _scenario_overlay != null:
		_scenario_overlay.close_mission_select()
	_clear_catalog_portrait_caches()

func get_scenario_overlay() -> IronHorizonScenarioHudOverlay:
	return _scenario_overlay

func open_codex(initial_tab: String = "units") -> void:
	close_settings_menu()
	hide_entity_info()
	if _codex_ctrl != null:
		_codex_ctrl.sync_layout_metrics(is_arabic_rtl, is_left_handed, _ui_scale, _safe_insets_canvas)
		_codex_ctrl.open_codex(initial_tab)

func open_codex_at(entity_id: String) -> void:
	close_settings_menu()
	hide_entity_info()
	close_mission_select()
	if _codex_ctrl == null:
		return
	_codex_ctrl.sync_layout_metrics(is_arabic_rtl, is_left_handed, _ui_scale, _safe_insets_canvas)
	if _codex_ctrl.has_method("open_codex_at"):
		_codex_ctrl.call("open_codex_at", entity_id)
	else:
		var tab := "units"
		if _catalog != null:
			var ent := _catalog.get_entity(entity_id)
			if str(ent.get("entity_kind", "")) == "structure":
				tab = "structures"
		_codex_ctrl.open_codex(tab)
		if _codex_ctrl.has_method("select_entity"):
			_codex_ctrl.call("select_entity", entity_id)

func close_codex() -> void:
	if _codex_ctrl != null:
		_codex_ctrl.close_codex()
	_clear_catalog_portrait_caches()

func is_codex_open() -> bool:
	return _codex_ctrl != null and _codex_ctrl.is_codex_open()

func get_codex_controller() -> IronHorizonCodexController:
	return _codex_ctrl

func get_i18n_dict(arabic_rtl: bool) -> Dictionary:
	_ensure_i18n_loaded(false)
	return _i18n_ar if arabic_rtl else _i18n_en

func _ensure_catalog_loaded(prefer_bridge: bool) -> void:
	if _catalog == null:
		_catalog = IronHorizonEntityCatalog.get_shared(sim_bridge if prefer_bridge else null)
	_catalog.ensure_loaded(sim_bridge if prefer_bridge else null)

func _clear_catalog_portrait_caches() -> void:
	if _catalog != null and _catalog.has_method("clear_portrait_caches"):
		_catalog.call("clear_portrait_caches")

func _ensure_i18n_loaded(prefer_bridge: bool) -> void:
	if _i18n_loaded_from_bridge and not _i18n_en.is_empty() and not _i18n_ar.is_empty():
		return
	if not prefer_bridge and not _i18n_en.is_empty() and not _i18n_ar.is_empty():
		return
	var en_doc := _load_i18n_json("data/i18n/en.json")
	if not en_doc.is_empty():
		_i18n_en = en_doc
	var ar_doc := _load_i18n_json("data/i18n/ar.json")
	if not ar_doc.is_empty():
		_i18n_ar = ar_doc
	if sim_bridge != null and sim_bridge.has_method("get_embedded_data_json") and not _i18n_en.is_empty() and not _i18n_ar.is_empty():
		_i18n_loaded_from_bridge = true

func _load_i18n_json(rel_path: String) -> Dictionary:
	var raw := ""
	if sim_bridge != null and sim_bridge.has_method("get_embedded_data_json"):
		raw = str(sim_bridge.call("get_embedded_data_json", rel_path))
	if raw.is_empty():
		var res_root := ProjectSettings.globalize_path("res://")
		var disk_path := res_root.path_join("../" + rel_path).simplify_path()
		if FileAccess.file_exists(disk_path):
			raw = FileAccess.get_file_as_string(disk_path)
	if raw.is_empty():
		return {}
	var parsed: Variant = JSON.parse_string(raw)
	if typeof(parsed) == TYPE_DICTIONARY:
		return parsed as Dictionary
	return {}

func _tr_ui(key: String) -> String:
	var loc: Dictionary = _i18n_ar if is_arabic_rtl else _i18n_en
	var ui_tbl: Variant = loc.get("ui", null)
	if typeof(ui_tbl) == TYPE_DICTIONARY and (ui_tbl as Dictionary).has(key):
		return str((ui_tbl as Dictionary)[key])
	if _catalog != null:
		var cat_txt := _catalog.get_text(key, is_arabic_rtl)
		if not cat_txt.is_empty() and cat_txt != key:
			return cat_txt
	var fb: Dictionary = LABELS_AR if is_arabic_rtl else LABELS_EN
	return str(fb.get(key, key))

func _tr_entity_name(proto_id: String) -> String:
	if _catalog != null and _catalog.has_entity(proto_id):
		return _catalog.get_name_for(proto_id, is_arabic_rtl)
	var loc: Dictionary = _i18n_ar if is_arabic_rtl else _i18n_en
	var ents: Variant = loc.get("entities", null)
	if typeof(ents) == TYPE_DICTIONARY and (ents as Dictionary).has(proto_id):
		var rec: Variant = (ents as Dictionary)[proto_id]
		if typeof(rec) == TYPE_DICTIONARY:
			var n := str((rec as Dictionary).get("name", ""))
			if not n.is_empty():
				return n
	return proto_id

func _tr_map_name(map_id: String) -> String:
	var loc: Dictionary = _i18n_ar if is_arabic_rtl else _i18n_en
	var maps_tbl: Variant = loc.get("maps", null)
	if typeof(maps_tbl) == TYPE_DICTIONARY and (maps_tbl as Dictionary).has(map_id):
		var rec: Variant = (maps_tbl as Dictionary)[map_id]
		if typeof(rec) == TYPE_DICTIONARY:
			var n := str((rec as Dictionary).get("name", ""))
			if not n.is_empty():
				return n
	return ""

func get_hud_control_for_highlight(control_id: String) -> Control:
	if _control_tab_by_id.has(control_id):
		var target_tab := str(_control_tab_by_id[control_id])
		if not drawer_expanded:
			set_drawer_expanded(true)
		if _active_drawer_tab != target_tab:
			select_drawer_tab(target_tab)
		var ctrl := _controls_by_id.get(control_id, null) as Control
		if ctrl != null and _drawer_scroll != null:
			_drawer_scroll.ensure_control_visible(ctrl)
		return ctrl
	if control_id == "btn_clarity" and _settings_popover != null and not _settings_popover.visible:
		open_settings_menu()
	if _controls_by_id.has(control_id):
		return _controls_by_id[control_id] as Control
	return null

func _active_faction_code() -> String:
	if sim_bridge != null and sim_bridge.has_method("active_player_faction"):
		var f := str(sim_bridge.call("active_player_faction")).to_lower()
		if FACTION_PROTO_MAP.has(f):
			return f
	return "atc"

func _resolve_faction_proto(role: String) -> String:
	var fc := _active_faction_code()
	var table: Dictionary = FACTION_PROTO_MAP.get(fc, FACTION_PROTO_MAP["atc"])
	return str(table.get(role, ""))

func _build_info_context() -> Dictionary:
	return {
		"rtl": is_arabic_rtl,
		"owned_ids": _cached_owned_ids,
		"credits": int(latest_telemetry.get("cash", 0)),
		"power": int(latest_telemetry.get("power_produced", 0)) - int(latest_telemetry.get("power_consumed", 0)),
		"faction": _active_faction_code(),
	}

func get_p95_frame_ms() -> float:
	return p95_frame_ms

func get_governor_fps_cap() -> int:
	return governor_fps_cap

func get_ui_scale() -> float:
	return _ui_scale

func get_applied_safe_insets_canvas() -> Vector4:
	return _safe_insets_canvas

func set_debug_responsive_overrides(
	safe_insets_px: Vector4i = Vector4i(-1, -1, -1, -1),
	dpi_override: float = -1.0,
	mobile_override: int = -1
) -> void:
	_debug_safe_area_override_px = safe_insets_px
	_debug_dpi_override = dpi_override
	_debug_mobile_override = mobile_override
	_apply_language_and_handedness()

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
		elif p95_frame_ms <= 18.0:
			governor_fps_cap = 60
		elif governor_fps_cap == 30:
			governor_fps_cap = 45

func _build_hud_tree() -> void:
	var fc := _active_faction_code()
	_root_ctrl = Control.new()
	_root_ctrl.name = "HudRoot"
	_root_ctrl.set_anchors_preset(Control.PRESET_FULL_RECT)
	_root_ctrl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(_root_ctrl)

	_panel_style = IronHorizonUiTheme.panel_style("panel", fc)

	_top_labels.clear()
	_drawer_labels.clear()
	_top_buttons.clear()
	_settings_buttons.clear()
	_pill_buttons.clear()
	_cmd_buttons.clear()
	_cmd_btn_keys.clear()

	# 1. Top Slim Status Bar (Visually separated Telemetry Group + Navigation/Tools Group)
	_top_bar = PanelContainer.new()
	_top_bar.name = "TopStatusBar"
	_top_bar.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("header", fc))
	_top_bar.anchor_left = 0.0
	_top_bar.anchor_right = 1.0
	_top_bar.anchor_top = 0.0
	_top_bar.anchor_bottom = 0.0
	_top_bar.offset_bottom = 60.0
	_root_ctrl.add_child(_top_bar)

	_top_row = HBoxContainer.new()
	_top_row.add_theme_constant_override("separation", 10)
	_top_bar.add_child(_top_row)

	# 1a. Telemetry Group
	_telemetry_group = PanelContainer.new()
	_telemetry_group.name = "TelemetryGroup"
	_telemetry_group.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("chip", fc))
	_telemetry_group.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	_top_row.add_child(_telemetry_group)

	_telemetry_row = HBoxContainer.new()
	_telemetry_row.add_theme_constant_override("separation", 12)
	_telemetry_group.add_child(_telemetry_row)

	_lbl_cash = _make_status_label("CREDITS: 5000", IronHorizonUiTheme.COLOR_TEXT_COST)
	_lbl_power = _make_status_label("POWER: 0/0", IronHorizonUiTheme.COLOR_SUCCESS)
	_lbl_cap = _make_status_label("CAP: 0/200", IronHorizonUiTheme.COLOR_TEXT_PRIMARY)
	_lbl_xp = _make_status_label("XP: 0", IronHorizonUiTheme.faction_color("atc"))
	_lbl_sw = _make_status_label("", IronHorizonUiTheme.COLOR_DANGER)
	_lbl_sw.visible = false
	_lbl_fps = _make_status_label("60Hz", IronHorizonUiTheme.COLOR_TEXT_MUTED)

	_telemetry_row.add_child(_lbl_cash)
	_top_labels.append(_lbl_cash)

	# Power meter sub-group (Label + bar + OK/LOW/OUT badge)
	_power_meter_wrap = HBoxContainer.new()
	_power_meter_wrap.name = "PowerMeterGroup"
	_power_meter_wrap.add_theme_constant_override("separation", 6)
	_telemetry_row.add_child(_power_meter_wrap)
	_power_meter_wrap.add_child(_lbl_power)
	_top_labels.append(_lbl_power)

	_power_bar_bg = ColorRect.new()
	_power_bar_bg.name = "PowerBarBg"
	_power_bar_bg.color = Color(0.14, 0.18, 0.24, 0.95)
	_power_bar_bg.custom_minimum_size = Vector2(36.0, 10.0)
	_power_bar_bg.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	_power_meter_wrap.add_child(_power_bar_bg)

	_power_bar_fill = ColorRect.new()
	_power_bar_fill.name = "PowerBarFill"
	_power_bar_fill.color = IronHorizonUiTheme.COLOR_SUCCESS
	_power_bar_fill.anchor_left = 0.0
	_power_bar_fill.anchor_top = 0.0
	_power_bar_fill.anchor_right = 1.0
	_power_bar_fill.anchor_bottom = 1.0
	_power_bar_bg.add_child(_power_bar_fill)

	_lbl_power_state = _make_status_label("OK", IronHorizonUiTheme.COLOR_SUCCESS)
	_power_meter_wrap.add_child(_lbl_power_state)
	_top_labels.append(_lbl_power_state)

	for lbl in [_lbl_cap, _lbl_xp, _lbl_sw]:
		_telemetry_row.add_child(lbl)
		_top_labels.append(lbl)
	_top_labels.append(_lbl_fps)

	var spacer := Control.new()
	spacer.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_top_row.add_child(spacer)
	_top_row.add_child(_lbl_fps)

	# 1b. Navigation & Tools Group (Missions, Codex, Map, Settings, Drawer Toggle)
	_nav_group = HBoxContainer.new()
	_nav_group.name = "NavToolsGroup"
	_nav_group.add_theme_constant_override("separation", 6)
	_top_row.add_child(_nav_group)

	_btn_missions = _make_touch_button("MSN", func():
		open_mission_select()
	, fc)
	_btn_codex = _make_touch_button("CDX", func():
		if is_codex_open():
			close_codex()
		else:
			open_codex()
	, fc)
	_btn_map = _make_touch_button("MAP:SLICE", func():
		var p := get_parent()
		if p != null and p.has_method("cycle_next_map"):
			p.call("cycle_next_map")
	, fc)
	_btn_settings = _make_touch_button("Settings", func():
		if is_settings_menu_open():
			close_settings_menu()
		else:
			open_settings_menu()
	, fc)
	_btn_drawer_toggle = _make_touch_button("HIDE", func():
		set_drawer_expanded(!drawer_expanded)
	, fc)
	for b in [_btn_missions, _btn_codex, _btn_map, _btn_settings, _btn_drawer_toggle]:
		_nav_group.add_child(b)
		_top_buttons.append(b)

	# 1c. Compact Settings Popover (folds Language, Handedness, Clarity, Compass; hidden by default)
	_settings_popover = PanelContainer.new()
	_settings_popover.name = "SettingsPopover"
	_settings_popover.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("modal", fc))
	_settings_popover.visible = false
	_settings_popover.z_index = 20
	_root_ctrl.add_child(_settings_popover)

	_settings_vbox = VBoxContainer.new()
	_settings_vbox.add_theme_constant_override("separation", 6)
	_settings_popover.add_child(_settings_vbox)

	_btn_lang = _make_touch_button("Language: EN", func():
		set_language_rtl(!is_arabic_rtl)
	, fc)
	_btn_hand = _make_touch_button("Handedness: RH", func():
		set_left_handed(!is_left_handed)
	, fc)
	_btn_clarity = _make_touch_button("Visual Clarity", func():
		set_competitive_clarity_mode(!is_competitive_clarity_mode)
	, fc)
	_btn_compass = _make_touch_button("Compass: N", func():
		if camera_controller != null:
			camera_controller.reset_north_up_compass()
	, fc)
	for sb in [_btn_lang, _btn_hand, _btn_clarity, _btn_compass]:
		sb.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		sb.alignment = HORIZONTAL_ALIGNMENT_LEFT
		_settings_vbox.add_child(sb)
		_settings_buttons.append(sb)

	_controls_by_id["btn_missions"] = _btn_missions
	_controls_by_id["btn_codex"] = _btn_codex
	_controls_by_id["btn_map"] = _btn_map
	_controls_by_id["btn_settings"] = _btn_settings
	_controls_by_id["btn_clarity"] = _btn_clarity
	_controls_by_id["btn_lang"] = _btn_lang
	_controls_by_id["btn_hand"] = _btn_hand
	_controls_by_id["btn_compass"] = _btn_compass

	# 2. Alert / Stalemate / Outcome Banner (collapsed by default)
	_banner_panel = PanelContainer.new()
	_banner_panel.name = "AlertBanner"
	_banner_panel.add_theme_stylebox_override("panel", _panel_style)
	_banner_panel.anchor_left = 0.32
	_banner_panel.anchor_right = 0.68
	_banner_panel.anchor_top = 0.0
	_banner_panel.anchor_bottom = 0.0
	_banner_panel.offset_top = 66.0
	_banner_panel.offset_bottom = 104.0
	_banner_panel.visible = false
	_root_ctrl.add_child(_banner_panel)

	_lbl_banner = _make_status_label("", IronHorizonUiTheme.COLOR_WARNING)
	_lbl_banner.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_banner_panel.add_child(_lbl_banner)
	_top_labels.append(_lbl_banner)

	# 3. North-Up Minimap Panel (`224x224` pixel-crisp nearest + 60 FPS Frustum overlay)
	_minimap_panel = PanelContainer.new()
	_minimap_panel.name = "MinimapPanel"
	_minimap_panel.add_theme_stylebox_override("panel", _panel_style)
	_minimap_panel.custom_minimum_size = Vector2(228.0, 228.0)
	_root_ctrl.add_child(_minimap_panel)

	_minimap_wrap = Control.new()
	_minimap_wrap.custom_minimum_size = Vector2(216.0, 216.0)
	_minimap_wrap.clip_contents = true
	_minimap_wrap.gui_input.connect(_on_minimap_gui_input)
	_minimap_panel.add_child(_minimap_wrap)

	_minimap_rect = TextureRect.new()
	_minimap_rect.set_anchors_preset(Control.PRESET_FULL_RECT)
	_minimap_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	_minimap_rect.stretch_mode = TextureRect.STRETCH_SCALE
	_minimap_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_minimap_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_minimap_wrap.add_child(_minimap_rect)

	_minimap_frustum_overlay = _MinimapFrustumDrawer.new()
	_minimap_frustum_overlay.set_anchors_preset(Control.PRESET_FULL_RECT)
	_minimap_frustum_overlay.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_minimap_frustum_overlay.hud_owner = self
	_minimap_wrap.add_child(_minimap_frustum_overlay)

	# 4. Left-Thumb Pill Bar (`Lasso`, `Form`, `X` Deselect, `B1..B4` Battalions — all >= 48x48dp)
	_left_pill_bar = PanelContainer.new()
	_left_pill_bar.name = "ThumbPillBar"
	_left_pill_bar.add_theme_stylebox_override("panel", _panel_style)
	_root_ctrl.add_child(_left_pill_bar)

	_pill_row = HBoxContainer.new()
	_pill_row.add_theme_constant_override("separation", 6)
	_left_pill_bar.add_child(_pill_row)

	_btn_lasso = _make_touch_button("LASSO", func():
		if touch_fsm != null:
			touch_fsm.set_lasso_pill_active(!touch_fsm.lasso_pill_active)
	, fc)
	_btn_form = _make_touch_button("FORM", func():
		pass
	, fc)
	_btn_form.button_down.connect(func():
		if touch_fsm != null:
			touch_fsm.set_form_pill_held(true)
	)
	_btn_form.button_up.connect(func():
		if touch_fsm != null:
			touch_fsm.set_form_pill_held(false)
	)
	_btn_deselect = _make_touch_button("X", func():
		if touch_fsm != null:
			touch_fsm.clear_selection()
	, fc)
	for pb in [_btn_lasso, _btn_form, _btn_deselect]:
		_pill_row.add_child(pb)
		_pill_buttons.append(pb)

	for b_idx in range(4):
		var captured_idx := b_idx
		var b_btn := _make_touch_button("B%d" % (captured_idx + 1), func():
			if touch_fsm != null:
				touch_fsm.recall_battalion(captured_idx)
		, fc)
		_pill_row.add_child(b_btn)
		_pill_buttons.append(b_btn)

	# 5. Collapsible Categorized Production & Command Drawer
	_context_drawer = PanelContainer.new()
	_context_drawer.name = "ContextCommandDrawer"
	_context_drawer.add_theme_stylebox_override("panel", _panel_style)
	_context_drawer.custom_minimum_size = Vector2(488.0, 228.0)
	_root_ctrl.add_child(_context_drawer)

	_drawer_col = VBoxContainer.new()
	_drawer_col.add_theme_constant_override("separation", 4)
	_drawer_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_drawer_col.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_context_drawer.add_child(_drawer_col)

	# 5a. Selected-Entity Tappable Inspector Bar
	_selected_panel_btn = Button.new()
	_selected_panel_btn.name = "SelectedEntityPanel"
	_selected_panel_btn.text = ""
	_selected_panel_btn.custom_minimum_size = Vector2(120.0, 28.0)
	_selected_panel_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_selected_panel_btn.clip_contents = true
	IronHorizonUiTheme.apply_button(_selected_panel_btn, fc, "normal")
	_selected_panel_btn.pressed.connect(func():
		if not _selected_entity_proto.is_empty():
			show_entity_info(_selected_entity_proto, _selected_panel_btn.get_global_rect())
	)
	_drawer_col.add_child(_selected_panel_btn)

	var sel_margin := MarginContainer.new()
	sel_margin.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	sel_margin.mouse_filter = Control.MOUSE_FILTER_IGNORE
	sel_margin.add_theme_constant_override("margin_left", 6)
	sel_margin.add_theme_constant_override("margin_right", 6)
	sel_margin.add_theme_constant_override("margin_top", 2)
	sel_margin.add_theme_constant_override("margin_bottom", 2)
	_selected_panel_btn.add_child(sel_margin)

	var sel_row := HBoxContainer.new()
	sel_row.name = "SelectedEntityRow"
	sel_row.mouse_filter = Control.MOUSE_FILTER_IGNORE
	sel_row.add_theme_constant_override("separation", 6)
	sel_margin.add_child(sel_row)

	_lbl_selected = _make_status_label("SLICE", IronHorizonUiTheme.COLOR_TEXT_PRIMARY)
	_lbl_selected.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_lbl_selected.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	_lbl_selected.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_lbl_selected.mouse_filter = Control.MOUSE_FILTER_IGNORE
	sel_row.add_child(_lbl_selected)
	_drawer_labels.append(_lbl_selected)

	_selected_info_badge = _make_status_label("(i)", IronHorizonUiTheme.faction_color(fc).lerp(Color.WHITE, 0.35))
	_selected_info_badge.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_selected_info_badge.visible = false
	sel_row.add_child(_selected_info_badge)
	_drawer_labels.append(_selected_info_badge)

	# Compact Queue + Pings status row
	_drawer_meta_row = HBoxContainer.new()
	_drawer_meta_row.add_theme_constant_override("separation", 8)
	_drawer_col.add_child(_drawer_meta_row)

	_lbl_queues = _make_status_label("Q:0", IronHorizonUiTheme.COLOR_SUCCESS)
	_lbl_queues.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_lbl_queues.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	_lbl_queues.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_drawer_meta_row.add_child(_lbl_queues)
	_drawer_labels.append(_lbl_queues)

	_lbl_pings = _make_status_label("PINGS:0 | BLIPS:0", IronHorizonUiTheme.COLOR_TEXT_COST)
	_lbl_pings.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_drawer_meta_row.add_child(_lbl_pings)
	_drawer_labels.append(_lbl_pings)

	# 5b. Category Tabs (Buildings / Defenses / Infantry / Vehicles / Air & Naval / Commands)
	_drawer_tab_row = HBoxContainer.new()
	_drawer_tab_row.name = "DrawerCategoryTabs"
	_drawer_tab_row.add_theme_constant_override("separation", 3)
	_drawer_tab_row.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_drawer_col.add_child(_drawer_tab_row)

	_drawer_tab_buttons.clear()
	for tid in DRAWER_TABS:
		var captured_tid := tid
		var tab_btn := Button.new()
		tab_btn.name = "Tab_" + tid
		tab_btn.text = _tr_ui(str(DRAWER_TAB_I18N_KEYS[tid]))
		tab_btn.custom_minimum_size = Vector2(48.0, 48.0)
		tab_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		tab_btn.clip_text = true
		tab_btn.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		tab_btn.focus_mode = Control.FOCUS_NONE
		_apply_compact_tab_style(tab_btn, fc, tid == _active_drawer_tab)
		tab_btn.pressed.connect(func():
			select_drawer_tab(captured_tid)
		)
		_drawer_tab_row.add_child(tab_btn)
		_drawer_tab_buttons[tid] = tab_btn

	# 5c. Scrollable Production / Command Grid Area
	_drawer_scroll = ScrollContainer.new()
	_drawer_scroll.name = "DrawerScroll"
	_drawer_scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_drawer_scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_drawer_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_drawer_scroll.vertical_scroll_mode = ScrollContainer.SCROLL_MODE_AUTO
	_drawer_col.add_child(_drawer_scroll)

	var scroll_stack := VBoxContainer.new()
	scroll_stack.name = "DrawerTabStack"
	scroll_stack.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	scroll_stack.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_drawer_scroll.add_child(scroll_stack)

	_drawer_tab_grids.clear()
	for tid in DRAWER_TABS:
		var grid := GridContainer.new()
		grid.name = "Grid_" + tid
		grid.columns = 3 if tid == "commands" else 2
		grid.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		grid.add_theme_constant_override("h_separation", 4)
		grid.add_theme_constant_override("v_separation", 4)
		grid.visible = (tid == _active_drawer_tab)
		scroll_stack.add_child(grid)
		_drawer_tab_grids[tid] = grid

	_controls_by_id["pill_lasso"] = _btn_lasso
	_controls_by_id["pill_form"] = _btn_form
	_controls_by_id["pill_clear"] = _btn_deselect
	_controls_by_id["minimap"] = _minimap_panel

	# 6. 6-Slice Radial Wheel & Lasso Overlays
	_radial_overlay = _RadialAndLassoOverlay.new()
	_radial_overlay.set_anchors_preset(Control.PRESET_FULL_RECT)
	_radial_overlay.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_radial_overlay.hud_owner = self
	_root_ctrl.add_child(_radial_overlay)

	# 7. M08 Scenario Objectives, Highlight Ring, TAC-COM Banner & Mission Select Modal
	_scenario_overlay = IronHorizonScenarioHudOverlay.new()
	_scenario_overlay.name = "ScenarioHudOverlay"
	_root_ctrl.add_child(_scenario_overlay)

	# 8. Data-Driven Entity Info Card (hidden by default; sits above HUD & Mission Select)
	_info_card = IronHorizonEntityInfoCard.new()
	_info_card.name = "EntityInfoCard"
	_info_card.set_catalog(_catalog)
	_info_card.view_in_codex_requested.connect(_on_info_card_view_in_codex)
	_root_ctrl.add_child(_info_card)

	# 9. M09c Data-Driven 2D Tactical Codex (hidden by default so gameplay HUD <= 0.28)
	var codex_scene := load("res://scenes/codex_2d.tscn") as PackedScene
	if codex_scene != null:
		_codex_ctrl = codex_scene.instantiate() as IronHorizonCodexController
		if _codex_ctrl != null:
			_codex_ctrl.name = "Codex2D"
			_codex_ctrl.visible = false
			_root_ctrl.add_child(_codex_ctrl)

	# Build initial drawer entries for the active faction
	_rebuild_drawer_for_active_faction(true)

func _rebuild_drawer_for_active_faction(force: bool = false) -> void:
	if _drawer_tab_grids.is_empty():
		return
	var fc := _active_faction_code()
	if not force and fc == _built_drawer_faction and is_arabic_rtl == _built_drawer_rtl:
		return
	var faction_changed := (fc != _built_drawer_faction)
	_built_drawer_faction = fc
	_built_drawer_rtl = is_arabic_rtl

	_ensure_catalog_loaded(sim_bridge != null)
	_entity_buttons_by_id.clear()
	_entity_tab_by_id.clear()
	_control_tab_by_id.clear()
	_proto_hash_to_id.clear()
	_cmd_buttons.clear()
	_cmd_btn_keys.clear()

	# Clear existing grid children (free immediately so old faction portrait TextureRects drop refs)
	for tid in DRAWER_TABS:
		var grid := _drawer_tab_grids.get(tid, null) as GridContainer
		if grid != null:
			for ch in grid.get_children():
				grid.remove_child(ch)
				ch.free()

	if faction_changed:
		_clear_catalog_portrait_caches()

	var btn_min := Vector2(
		roundf(180.0 * lerpf(1.0, _ui_scale, 0.48)),
		roundf(52.0 * lerpf(1.0, _ui_scale, 0.50))
	)
	var ctx_provider := Callable(self, "_build_info_context")

	# Populate the 5 data-driven production tabs from IronHorizonEntityCatalog
	for tid_raw in ["buildings", "defenses", "infantry", "vehicles", "air_naval"]:
		var tid := str(tid_raw)
		var grid := _drawer_tab_grids.get(tid, null) as GridContainer
		if grid == null or _catalog == null:
			continue
		var ids := _catalog.list_buildable(fc, tid)
		for eid in ids:
			var captured_eid: String = str(eid)
			var captured_tid: String = tid
			if sim_bridge != null and sim_bridge.has_method("lookup_prototype_hash"):
				var ph := int(sim_bridge.call("lookup_prototype_hash", eid))
				if ph != 0:
					_proto_hash_to_id[ph] = eid
			var opts := {
				"faction": fc,
				"state": "normal",
				"queue_count": 0,
				"show_info_button": true,
				"compact": true,
				"ui_scale": _ui_scale,
				"min_size": btn_min,
				"on_pressed": func():
					_on_entity_production_pressed(captured_eid, captured_tid),
			}
			var btn := IronHorizonUiTheme.make_entity_button(eid, _catalog, is_arabic_rtl, opts)
			btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			var info_btn := btn.get_meta("info_button", null) as Button
			if info_btn != null:
				info_btn.pressed.connect(func():
					show_entity_info(captured_eid, btn.get_global_rect())
				)
			if _info_card != null:
				_info_card.attach_hover_info(btn, captured_eid, ctx_provider)
				_info_card.attach_long_press_info(btn, captured_eid, 0.45, ctx_provider)
			grid.add_child(btn)
			_entity_buttons_by_id[eid] = btn
			_entity_tab_by_id[eid] = tid

	# Map legacy tutorial/scenario highlight IDs dynamically to the active faction's entity buttons
	for legacy_id in LEGACY_ROLE_BY_CONTROL_ID.keys():
		var role := str(LEGACY_ROLE_BY_CONTROL_ID[legacy_id])
		var proto_id := _resolve_faction_proto(role)
		if _entity_buttons_by_id.has(proto_id):
			_controls_by_id[legacy_id] = _entity_buttons_by_id[proto_id]
			_control_tab_by_id[legacy_id] = str(_entity_tab_by_id.get(proto_id, "buildings"))

	# Populate the Commands & Powers tab (preserving btn_mcr, btn_amv, btn_pause, btn_rally, btn_ping)
	var cmd_grid := _drawer_tab_grids.get("commands", null) as GridContainer
	if cmd_grid != null:
		_add_command_tab_button(cmd_grid, "mcr", _tr_ui("mcr"), func():
			if sim_bridge != null:
				var mcr_id: int = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, _resolve_faction_proto("mcr"))
				if mcr_id <= 0:
					mcr_id = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, _resolve_faction_proto("hq"))
				if mcr_id > 0:
					sim_bridge.call("submit_command", local_player_slot, 15, 0, mcr_id, 0, 0, 0, 0, 0, PackedInt32Array([mcr_id]))
		, "btn_mcr", fc)

		_add_command_tab_button(cmd_grid, "atk_move", _tr_ui("atk_move"), func():
			if touch_fsm != null:
				touch_fsm.toggle_attack_move_armed()
		, "btn_amv", fc)

		_add_command_tab_button(cmd_grid, "pause_q", _tr_ui("pause_q"), func():
			if sim_bridge == null:
				return
			var bks_id: int = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, _resolve_faction_proto("bks"))
			var wf_id: int = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, _resolve_faction_proto("fac"))
			var prod_id := bks_id if bks_id > 0 else wf_id
			if prod_id > 0:
				sim_bridge.call("submit_command", local_player_slot, 28, 0, prod_id, 0, 0, 0, 0, 0, PackedInt32Array())
		, "btn_pause", fc)

		_add_command_tab_button(cmd_grid, "rally", _tr_ui("rally"), func():
			if sim_bridge != null and camera_controller != null:
				var prod_id: int = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, _resolve_faction_proto("fac"))
				if prod_id <= 0:
					prod_id = sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, _resolve_faction_proto("bks"))
				if prod_id > 0:
					var fx := int(round(camera_controller.focus_ground_m.x * 100.0))
					var fy := int(round(camera_controller.focus_ground_m.z * 100.0))
					sim_bridge.call("submit_command", local_player_slot, 20, 0, prod_id, 0, fx, fy, 0, 0, PackedInt32Array())
		, "btn_rally", fc)

		_add_command_tab_button(cmd_grid, "ping", _tr_ui("ping"), func():
			if sim_bridge != null and camera_controller != null:
				var fx := int(round(camera_controller.focus_ground_m.x * 100.0))
				var fy := int(round(camera_controller.focus_ground_m.z * 100.0))
				sim_bridge.call("submit_command", local_player_slot, 25, 0, 0, 0, fx, fy, 0, 0, PackedInt32Array())
		, "btn_ping", fc)

	select_drawer_tab(_active_drawer_tab)

func _add_command_tab_button(
	grid: GridContainer,
	label_key: String,
	label_text: String,
	on_pressed: Callable,
	control_id: String,
	faction: String
) -> void:
	var c_btn := _make_touch_button(label_text, on_pressed, faction)
	c_btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	grid.add_child(c_btn)
	_cmd_buttons.append(c_btn)
	_cmd_btn_keys.append(label_key)
	if not control_id.is_empty():
		_controls_by_id[control_id] = c_btn
		_control_tab_by_id[control_id] = "commands"

func _on_entity_production_pressed(entity_id: String, category_id: String) -> void:
	if _catalog == null:
		return
	var ent := _catalog.get_entity(entity_id)
	if category_id == "buildings" or category_id == "defenses":
		if touch_fsm != null:
			var fp_x := int(ent.get("footprint_w_tiles", 2))
			var fp_y := int(ent.get("footprint_h_tiles", 2))
			if ent.has("footprint_tiles") and typeof(ent["footprint_tiles"]) == TYPE_ARRAY:
				var arr: Array = ent["footprint_tiles"]
				if arr.size() >= 2:
					fp_x = int(arr[0])
					fp_y = int(arr[1])
			touch_fsm.enter_build_placement(entity_id, Vector2i(maxi(1, fp_x), maxi(1, fp_y)))
	else:
		if sim_bridge == null:
			return
		var producers: Array = ent.get("produced_by", [])
		for prod_raw in producers:
			var prod_proto := str(prod_raw)
			var prod_id := int(sim_bridge.call("get_owned_entity_id_by_prototype", local_player_slot, prod_proto))
			if prod_id > 0:
				_enqueue_from_owned_producer(prod_proto, entity_id)
				return
		# Fallback to first listed producer if any
		if not producers.is_empty():
			_enqueue_from_owned_producer(str(producers[0]), entity_id)

func _on_info_card_view_in_codex(entity_id: String) -> void:
	open_codex_at(entity_id)

func _apply_faction_theme(fc: String) -> void:
	_panel_style = IronHorizonUiTheme.panel_style("panel", fc)
	if _top_bar != null:
		_top_bar.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("header", fc))
	if _telemetry_group != null:
		_telemetry_group.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("chip", fc))
	if _settings_popover != null:
		_settings_popover.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("modal", fc))
	for p in [_banner_panel, _minimap_panel, _left_pill_bar, _context_drawer]:
		if p != null:
			p.add_theme_stylebox_override("panel", _panel_style)
	if _selected_panel_btn != null:
		IronHorizonUiTheme.apply_button(_selected_panel_btn, fc, "normal")
	if _selected_info_badge != null:
		_selected_info_badge.modulate = IronHorizonUiTheme.faction_color(fc).lerp(Color.WHITE, 0.35)
	for tb in _top_buttons:
		IronHorizonUiTheme.apply_button(tb, fc, "normal")
	for sb in _settings_buttons:
		IronHorizonUiTheme.apply_button(sb, fc, "normal")
	_update_clarity_button_visual()
	for pb in _pill_buttons:
		IronHorizonUiTheme.apply_button(pb, fc, "normal")
	for cb in _cmd_buttons:
		IronHorizonUiTheme.apply_button(cb, fc, "normal")
	for tid in DRAWER_TABS:
		var tbtn := _drawer_tab_buttons.get(tid, null) as Button
		if tbtn != null:
			_apply_compact_tab_style(tbtn, fc, tid == _active_drawer_tab)

func _on_viewport_size_changed() -> void:
	_apply_language_and_handedness()

func _sync_responsive_layout_if_changed() -> void:
	if _root_ctrl == null:
		return
	var vp_sz := get_viewport().get_visible_rect().size
	if vp_sz.x <= 1.0 or vp_sz.y <= 1.0:
		return
	var safe_px := _query_safe_area_insets_px()
	var insets_canvas := _insets_px_to_canvas(vp_sz, safe_px)
	var scale := _compute_responsive_ui_scale(vp_sz, insets_canvas.x, insets_canvas.z)
	var top_overflow := _top_bar != null and _top_bar.size.x > 10.0 and _top_bar.get_combined_minimum_size().x > _top_bar.size.x + 1.0
	if vp_sz != _last_layout_vp_size or safe_px != _safe_insets_px or absf(scale - _last_target_ui_scale) > 0.01 or top_overflow:
		_apply_language_and_handedness()

func _query_safe_area_insets_px() -> Vector4i:
	if _debug_safe_area_override_px.x >= 0:
		return Vector4i(
			maxi(0, _debug_safe_area_override_px.x),
			maxi(0, _debug_safe_area_override_px.y),
			maxi(0, _debug_safe_area_override_px.z),
			maxi(0, _debug_safe_area_override_px.w)
		)
	if platform_services != null:
		return platform_services.get_safe_area_insets_px()
	var safe_rect := DisplayServer.get_display_safe_area()
	var win_size := DisplayServer.window_get_size()
	if win_size.x <= 0 or win_size.y <= 0 or safe_rect.size.x <= 0 or safe_rect.size.y <= 0:
		return Vector4i.ZERO
	return Vector4i(
		clampi(safe_rect.position.x, 0, int(float(win_size.x) * 0.25)),
		clampi(safe_rect.position.y, 0, int(float(win_size.y) * 0.25)),
		clampi(win_size.x - (safe_rect.position.x + safe_rect.size.x), 0, int(float(win_size.x) * 0.25)),
		clampi(win_size.y - (safe_rect.position.y + safe_rect.size.y), 0, int(float(win_size.y) * 0.25))
	)

func _effective_window_size_for_vp(vp_sz: Vector2) -> Vector2:
	var win_sz := Vector2(DisplayServer.window_get_size())
	if win_sz.x <= 1.0 or win_sz.y <= 1.0:
		return vp_sz
	if absf((win_sz.x / win_sz.y) - (vp_sz.x / vp_sz.y)) > 0.2:
		return vp_sz
	return win_sz

func _insets_px_to_canvas(vp_sz: Vector2, safe_px: Vector4i) -> Vector4:
	var win_sz := _effective_window_size_for_vp(vp_sz)
	var scale_x := vp_sz.x / maxf(1.0, win_sz.x)
	var scale_y := vp_sz.y / maxf(1.0, win_sz.y)
	return Vector4(
		clampf(float(safe_px.x) * scale_x, 0.0, vp_sz.x * 0.25),
		clampf(float(safe_px.y) * scale_y, 0.0, vp_sz.y * 0.25),
		clampf(float(safe_px.z) * scale_x, 0.0, vp_sz.x * 0.25),
		clampf(float(safe_px.w) * scale_y, 0.0, vp_sz.y * 0.25)
	)

func _compute_responsive_ui_scale(vp_sz: Vector2, inset_l: float = 0.0, inset_r: float = 0.0) -> float:
	if vp_sz.x <= 1.0 or vp_sz.y <= 1.0:
		return 1.0
	var win_sz := _effective_window_size_for_vp(vp_sz)
	var dpi := _debug_dpi_override if _debug_dpi_override > 0.0 else float(DisplayServer.screen_get_dpi())
	var is_mobile := (
		(_debug_mobile_override == 1)
		or (_debug_mobile_override < 0 and (OS.has_feature("android") or OS.has_feature("mobile")))
	)
	if dpi <= 1.0:
		dpi = 320.0 if is_mobile else 96.0

	var canvas_per_dp := (vp_sz.y / win_sz.y) * (dpi / 160.0)
	var aspect := vp_sz.x / vp_sz.y
	var ui_s := 1.0
	if is_mobile or dpi >= 180.0:
		ui_s = clampf(canvas_per_dp * 0.72, 1.45, 1.82)
		if aspect >= 1.95:
			ui_s = maxf(ui_s, 1.68)
	elif aspect >= 1.95 and win_sz.y <= 1200.0 and dpi >= 130.0:
		ui_s = 1.55
	ui_s = clampf(ui_s, 1.0, 1.82)

	# Keep combined visible HUD + alert banner (+ scenario tracker/taccom when active) <= 0.255 (well under <= 0.28 cap).
	var scen_active := sim_bridge != null and bool(sim_bridge.call("is_scenario_active"))
	var vp_area := maxf(1.0, vp_sz.x * vp_sz.y)
	var top_w := maxf(100.0, vp_sz.x - inset_l - inset_r)
	for _attempt in range(6):
		var pad_px := roundf(6.0 * lerpf(1.0, ui_s, 0.50))
		var est_top_h := maxf(
			roundf(60.0 * lerpf(1.0, ui_s, 0.55)),
			roundf(48.0 * lerpf(1.0, ui_s, 0.65)) + pad_px * 2.0 + 4.0
		)
		var est_mm := roundf(212.0 * lerpf(1.0, ui_s, 0.48)) + pad_px * 2.0
		var est_pill_w := roundf(386.0 * lerpf(1.0, ui_s, 0.80))
		var est_pill_h := maxf(
			roundf(60.0 * lerpf(1.0, ui_s, 0.70)),
			roundf(48.0 * lerpf(1.0, ui_s, 0.72)) + pad_px * 2.0 + 4.0
		)
		var est_drw_w := roundf(488.0 * lerpf(1.0, ui_s, 0.62))
		var est_drw_h := roundf(228.0 * lerpf(1.0, ui_s, 0.52))
		var est_banner := (0.36 * vp_sz.x) * roundf(38.0 * lerpf(1.0, ui_s, 0.52))
		var est_scen := 0.0
		if scen_active:
			var est_obj_area := roundf(218.0 * lerpf(1.0, ui_s, 0.45)) * roundf(76.0 * lerpf(1.0, ui_s, 0.40))
			var est_tac_area := (0.30 * vp_sz.x) * roundf(32.0 * lerpf(1.0, ui_s, 0.40))
			est_scen = est_obj_area + est_tac_area
		var est_ratio := (top_w * est_top_h + est_mm * est_mm + est_pill_w * est_pill_h + est_drw_w * est_drw_h + est_banner + est_scen) / vp_area
		if est_ratio <= 0.255 or ui_s <= 1.01:
			break
		ui_s = maxf(1.0, ui_s * 0.90)
	return ui_s

func _apply_scaled_theme_metrics(ui_s: float, top_sep_scale: float = 1.0) -> void:
	var top_font_px := int(round(15.0 * lerpf(1.0, ui_s, 0.92)))
	var drawer_font_px := int(round(13.0 * lerpf(1.0, ui_s, 0.62)))
	var btn_font_px := int(round(14.0 * lerpf(1.0, ui_s, 0.78)))
	var tab_font_px := int(round(11.0 * lerpf(1.0, ui_s, 0.50)))
	var top_btn_sz := roundf(48.0 * lerpf(1.0, ui_s, 0.62))
	var pill_btn_sz := Vector2(roundf(48.0 * lerpf(1.0, ui_s, 0.80)), roundf(48.0 * lerpf(1.0, ui_s, 0.72)))
	var tab_btn_h := roundf(48.0 * lerpf(1.0, ui_s, 0.36))
	var cmd_btn_min := Vector2(roundf(48.0 * lerpf(1.0, ui_s, 0.70)), roundf(48.0 * lerpf(1.0, ui_s, 0.58)))
	var ent_btn_min := Vector2(roundf(180.0 * lerpf(1.0, ui_s, 0.48)), roundf(52.0 * lerpf(1.0, ui_s, 0.50)))
	var pad_px := int(round(6.0 * lerpf(1.0, ui_s, 0.50)))

	if _panel_style != null:
		_panel_style.set_content_margin_all(pad_px)
	if _top_row != null:
		_top_row.add_theme_constant_override("separation", maxi(4, int(round(10.0 * lerpf(1.0, ui_s, 0.55) * top_sep_scale))))
	if _telemetry_row != null:
		_telemetry_row.add_theme_constant_override("separation", maxi(6, int(round(12.0 * lerpf(1.0, ui_s, 0.55) * top_sep_scale))))
	if _pill_row != null:
		_pill_row.add_theme_constant_override("separation", int(round(6.0 * lerpf(1.0, ui_s, 0.55))))
	if _drawer_col != null:
		_drawer_col.add_theme_constant_override("separation", int(round(4.0 * lerpf(1.0, ui_s, 0.45))))

	for lbl in _top_labels:
		lbl.add_theme_font_size_override("font_size", top_font_px)
	if _lbl_power_state != null:
		_lbl_power_state.add_theme_font_size_override("font_size", maxi(11, top_font_px - 3))
	for dl in _drawer_labels:
		dl.add_theme_font_size_override("font_size", drawer_font_px)
	for tb in _top_buttons:
		tb.custom_minimum_size = Vector2(top_btn_sz, top_btn_sz)
		tb.add_theme_font_size_override("font_size", btn_font_px)
	for sb in _settings_buttons:
		sb.custom_minimum_size = Vector2(roundf(180.0 * lerpf(1.0, ui_s, 0.50)), top_btn_sz)
		sb.add_theme_font_size_override("font_size", btn_font_px)
	for pb in _pill_buttons:
		pb.custom_minimum_size = pill_btn_sz
		pb.add_theme_font_size_override("font_size", btn_font_px)
	for tid in DRAWER_TABS:
		var tbtn := _drawer_tab_buttons.get(tid, null) as Button
		if tbtn != null:
			tbtn.custom_minimum_size = Vector2(48.0, tab_btn_h)
			tbtn.add_theme_font_size_override("font_size", tab_font_px)
	for cb in _cmd_buttons:
		cb.custom_minimum_size = cmd_btn_min
		cb.add_theme_font_size_override("font_size", btn_font_px)
	for eid in _entity_buttons_by_id.keys():
		var ebtn := _entity_buttons_by_id[eid] as Button
		if ebtn != null:
			ebtn.custom_minimum_size = ent_btn_min

	var mm_inner := roundf(212.0 * lerpf(1.0, ui_s, 0.48))
	var mm_outer := mm_inner + float(pad_px * 2)
	if _minimap_wrap != null:
		_minimap_wrap.custom_minimum_size = Vector2(mm_inner, mm_inner)
	_minimap_panel.custom_minimum_size = Vector2(mm_outer, mm_outer)

	var target_drawer_w := roundf(488.0 * lerpf(1.0, ui_s, 0.62))
	var target_drawer_h := roundf(228.0 * lerpf(1.0, ui_s, 0.52))
	_context_drawer.custom_minimum_size = Vector2(target_drawer_w, target_drawer_h)

func _apply_language_and_handedness() -> void:
	if _root_ctrl == null:
		return
	var vp_sz := get_viewport().get_visible_rect().size
	if vp_sz.x <= 1.0 or vp_sz.y <= 1.0:
		vp_sz = Vector2(1920.0, 1080.0)
	_last_layout_vp_size = vp_sz

	_safe_insets_px = _query_safe_area_insets_px()
	var insets_c := _insets_px_to_canvas(vp_sz, _safe_insets_px)
	var inset_l := insets_c.x
	var inset_t := insets_c.y
	var inset_r := insets_c.z
	var inset_b := insets_c.w
	_safe_insets_canvas = insets_c

	var ui_s := _compute_responsive_ui_scale(vp_sz, inset_l, inset_r)
	_last_target_ui_scale = ui_s
	_ui_scale = ui_s

	# Keep outer anchored PanelContainers strictly LTR so Godot never mirrors anchors/cutout insets on RTL;
	# apply RTL solely to inner layout containers (with HORIZONTAL_ALIGNMENT_LEFT on labels/buttons to avoid double-flip).
	var dir := Control.LAYOUT_DIRECTION_RTL if is_arabic_rtl else Control.LAYOUT_DIRECTION_LTR
	_top_bar.layout_direction = Control.LAYOUT_DIRECTION_LTR
	_banner_panel.layout_direction = Control.LAYOUT_DIRECTION_LTR
	_minimap_panel.layout_direction = Control.LAYOUT_DIRECTION_LTR
	_left_pill_bar.layout_direction = Control.LAYOUT_DIRECTION_LTR
	_context_drawer.layout_direction = Control.LAYOUT_DIRECTION_LTR
	if _settings_popover != null:
		_settings_popover.layout_direction = Control.LAYOUT_DIRECTION_LTR
	if _top_row != null:
		_top_row.layout_direction = dir
	if _telemetry_row != null:
		_telemetry_row.layout_direction = dir
	if _nav_group != null:
		_nav_group.layout_direction = dir
	if _settings_vbox != null:
		_settings_vbox.layout_direction = dir
	if _pill_row != null:
		_pill_row.layout_direction = dir
	if _drawer_col != null:
		_drawer_col.layout_direction = dir
	if _drawer_meta_row != null:
		_drawer_meta_row.layout_direction = dir
	if _drawer_tab_row != null:
		_drawer_tab_row.layout_direction = dir
	for tid in DRAWER_TABS:
		var grid := _drawer_tab_grids.get(tid, null) as Control
		if grid != null:
			grid.layout_direction = dir
	if _lbl_banner != null:
		_lbl_banner.layout_direction = dir

	# Update localized button texts
	if _btn_missions != null:
		_btn_missions.text = _tr_ui("missions")
	if _btn_codex != null:
		_btn_codex.text = _tr_ui("codex")
	if _btn_map != null:
		_btn_map.text = "%s:%s" % [_tr_ui("map"), _resolve_current_map_badge()]
	if _btn_settings != null:
		_btn_settings.text = _tr_ui("menu_settings")
	if _btn_drawer_toggle != null:
		_btn_drawer_toggle.text = _tr_ui("drawer_close") if drawer_expanded else _tr_ui("drawer_open")

	if _btn_lang != null:
		_btn_lang.text = "%s: %s" % [_tr_ui("menu_language"), "AR" if is_arabic_rtl else "EN"]
	if _btn_hand != null:
		_btn_hand.text = "%s: %s" % [_tr_ui("menu_handedness"), "LH" if is_left_handed else "RH"]
	if _btn_clarity != null:
		_btn_clarity.text = _tr_ui("clarity")
		_update_clarity_button_visual()
	if _btn_compass != null:
		const COMPASS_LABELS := ["N", "E", "S", "W"]
		_btn_compass.text = "%s: %s" % [_tr_ui("menu_compass"), COMPASS_LABELS[_compass_snap_index & 3]]

	if _btn_lasso != null:
		_btn_lasso.text = _tr_ui("lasso")
	if _btn_form != null:
		_btn_form.text = _tr_ui("form")
	if _btn_deselect != null:
		_btn_deselect.text = _tr_ui("deselect")

	for tid in DRAWER_TABS:
		var tbtn := _drawer_tab_buttons.get(tid, null) as Button
		if tbtn != null:
			tbtn.text = _tr_ui(str(DRAWER_TAB_I18N_KEYS[tid]))
	for i in range(mini(_cmd_buttons.size(), _cmd_btn_keys.size())):
		_cmd_buttons[i].text = _tr_ui(_cmd_btn_keys[i])

	_apply_scaled_theme_metrics(ui_s)
	var available_top_w := maxf(320.0, vp_sz.x - inset_l - inset_r)
	if _top_bar.get_combined_minimum_size().x > available_top_w:
		_apply_scaled_theme_metrics(ui_s, 0.5)
		if _top_bar.get_combined_minimum_size().x > available_top_w and ui_s > 1.0:
			var fit_s := maxf(1.0, ui_s * (available_top_w / maxf(1.0, _top_bar.get_combined_minimum_size().x)))
			_apply_scaled_theme_metrics(fit_s, 0.5)
			ui_s = fit_s
			_ui_scale = ui_s

	var pad_px := int(round(6.0 * lerpf(1.0, ui_s, 0.50)))
	var mm_inner := roundf(212.0 * lerpf(1.0, ui_s, 0.48))
	var mm_outer := mm_inner + float(pad_px * 2)
	var target_drawer_w := roundf(488.0 * lerpf(1.0, ui_s, 0.62))
	var target_drawer_h := roundf(228.0 * lerpf(1.0, ui_s, 0.52))

	var top_bar_h := maxf(roundf(60.0 * lerpf(1.0, ui_s, 0.55)), _top_bar.get_combined_minimum_size().y)
	_top_bar.offset_left = inset_l
	_top_bar.offset_right = -inset_r
	_top_bar.offset_top = inset_t
	_top_bar.offset_bottom = inset_t + top_bar_h

	var banner_h := maxf(roundf(38.0 * lerpf(1.0, ui_s, 0.52)), _banner_panel.get_combined_minimum_size().y)
	_banner_panel.offset_top = inset_t + top_bar_h + 6.0
	_banner_panel.offset_bottom = inset_t + top_bar_h + 6.0 + banner_h

	var margin_x := roundf(10.0 * lerpf(1.0, ui_s, 0.30))
	var margin_top := roundf(8.0 * lerpf(1.0, ui_s, 0.30))
	var margin_bottom := roundf(8.0 * lerpf(1.0, ui_s, 0.30))

	var mm_sz := Vector2(
		maxf(mm_outer, _minimap_panel.get_combined_minimum_size().x),
		maxf(mm_outer, _minimap_panel.get_combined_minimum_size().y)
	)
	var pill_min := _left_pill_bar.get_combined_minimum_size()
	var pill_sz := Vector2(
		maxf(roundf(386.0 * lerpf(1.0, ui_s, 0.80)), pill_min.x),
		maxf(roundf(60.0 * lerpf(1.0, ui_s, 0.70)), pill_min.y)
	)
	var drawer_min := _context_drawer.get_combined_minimum_size()
	var drawer_sz := Vector2(
		maxf(target_drawer_w, drawer_min.x),
		maxf(target_drawer_h, minf(drawer_min.y, target_drawer_h + 12.0))
	)

	var top_anchor_y := inset_t + top_bar_h + margin_top

	# Decoupled Handedness anchoring (`Right-Handed`: Minimap Top-Left, Pills Bottom-Left, Drawer Bottom-Right)
	if not is_left_handed:
		_minimap_panel.anchor_left = 0.0
		_minimap_panel.anchor_right = 0.0
		_minimap_panel.anchor_top = 0.0
		_minimap_panel.anchor_bottom = 0.0
		_minimap_panel.offset_left = margin_x + inset_l
		_minimap_panel.offset_top = top_anchor_y
		_minimap_panel.offset_right = margin_x + inset_l + mm_sz.x
		_minimap_panel.offset_bottom = top_anchor_y + mm_sz.y

		_left_pill_bar.anchor_left = 0.0
		_left_pill_bar.anchor_right = 0.0
		_left_pill_bar.anchor_top = 1.0
		_left_pill_bar.anchor_bottom = 1.0
		_left_pill_bar.offset_left = margin_x + inset_l
		_left_pill_bar.offset_top = -margin_bottom - inset_b - pill_sz.y
		_left_pill_bar.offset_right = margin_x + inset_l + pill_sz.x
		_left_pill_bar.offset_bottom = -margin_bottom - inset_b

		_context_drawer.anchor_left = 1.0
		_context_drawer.anchor_right = 1.0
		_context_drawer.anchor_top = 1.0
		_context_drawer.anchor_bottom = 1.0
		_context_drawer.offset_left = -margin_x - inset_r - drawer_sz.x
		_context_drawer.offset_top = -margin_bottom - inset_b - drawer_sz.y
		_context_drawer.offset_right = -margin_x - inset_r
		_context_drawer.offset_bottom = -margin_bottom - inset_b
	else:
		_minimap_panel.anchor_left = 1.0
		_minimap_panel.anchor_right = 1.0
		_minimap_panel.anchor_top = 0.0
		_minimap_panel.anchor_bottom = 0.0
		_minimap_panel.offset_left = -margin_x - inset_r - mm_sz.x
		_minimap_panel.offset_top = top_anchor_y
		_minimap_panel.offset_right = -margin_x - inset_r
		_minimap_panel.offset_bottom = top_anchor_y + mm_sz.y

		_left_pill_bar.anchor_left = 1.0
		_left_pill_bar.anchor_right = 1.0
		_left_pill_bar.anchor_top = 1.0
		_left_pill_bar.anchor_bottom = 1.0
		_left_pill_bar.offset_left = -margin_x - inset_r - pill_sz.x
		_left_pill_bar.offset_top = -margin_bottom - inset_b - pill_sz.y
		_left_pill_bar.offset_right = -margin_x - inset_r
		_left_pill_bar.offset_bottom = -margin_bottom - inset_b

		_context_drawer.anchor_left = 0.0
		_context_drawer.anchor_right = 0.0
		_context_drawer.anchor_top = 1.0
		_context_drawer.anchor_bottom = 1.0
		_context_drawer.offset_left = margin_x + inset_l
		_context_drawer.offset_top = -margin_bottom - inset_b - drawer_sz.y
		_context_drawer.offset_right = margin_x + inset_l + drawer_sz.x
		_context_drawer.offset_bottom = -margin_bottom - inset_b

	if _settings_popover != null and _settings_popover.visible:
		_position_settings_popover()
	if _minimap_frustum_overlay != null:
		_minimap_frustum_overlay.queue_redraw()
	if _scenario_overlay != null:
		_scenario_overlay.sync_layout_metrics(is_arabic_rtl, is_left_handed, ui_s, _safe_insets_canvas, top_bar_h)
	if _info_card != null:
		_info_card.sync_layout_metrics(is_arabic_rtl, ui_s, _safe_insets_canvas)
	if _codex_ctrl != null:
		_codex_ctrl.sync_layout_metrics(is_arabic_rtl, is_left_handed, ui_s, _safe_insets_canvas)
	if sim_bridge != null:
		_refresh_telemetry_and_ui(false)

func _position_settings_popover() -> void:
	if _settings_popover == null or _btn_settings == null:
		return
	var vp_sz := get_viewport().get_visible_rect().size
	if vp_sz.x <= 1.0 or vp_sz.y <= 1.0:
		return
	var pop_sz := _settings_popover.get_combined_minimum_size()
	var btn_rect := _btn_settings.get_global_rect()
	var x0 := clampf(
		btn_rect.end.x - pop_sz.x if not is_arabic_rtl else btn_rect.position.x,
		_safe_insets_canvas.x + 8.0,
		maxf(_safe_insets_canvas.x + 8.0, vp_sz.x - _safe_insets_canvas.z - pop_sz.x - 8.0)
	)
	var y0 := maxf(_top_bar.offset_bottom + 6.0, btn_rect.end.y + 6.0)
	_settings_popover.anchor_left = 0.0
	_settings_popover.anchor_top = 0.0
	_settings_popover.anchor_right = 0.0
	_settings_popover.anchor_bottom = 0.0
	_settings_popover.offset_left = x0
	_settings_popover.offset_top = y0
	_settings_popover.offset_right = x0 + pop_sz.x
	_settings_popover.offset_bottom = y0 + pop_sz.y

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
	var fc := _active_faction_code()
	if _btn_lasso != null:
		IronHorizonUiTheme.apply_button(_btn_lasso, fc, "active" if lasso_active else "normal")
	if _btn_form != null:
		IronHorizonUiTheme.apply_button(_btn_form, fc, "active" if form_held else "normal")

func _on_camera_snap_changed(snap_index: int, _az_cdeg: int) -> void:
	_compass_snap_index = snap_index & 3
	if _btn_compass != null:
		const COMPASS_LABELS := ["N", "E", "S", "W"]
		_btn_compass.text = "%s: %s" % [_tr_ui("menu_compass"), COMPASS_LABELS[_compass_snap_index]]

func _resolve_current_map_badge() -> String:
	var p := get_parent()
	if p != null and p.has_method("get_current_map_label"):
		return str(p.call("get_current_map_label", is_arabic_rtl))
	if sim_bridge != null:
		var meta: Dictionary = sim_bridge.call("get_official_map_metadata")
		var mid := str(meta.get("map_id", ""))
		if mid == "official_metro_crossing":
			return "مترو" if is_arabic_rtl else "METRO"
		if mid == "official_scorched_wadi":
			return "وادي" if is_arabic_rtl else "WADI"
		if mid == "official_highland_hydro_dam":
			return "سد" if is_arabic_rtl else "DAM"
		if mid == "official_archipelago_strait":
			return "مضيق" if is_arabic_rtl else "STRAIT"
	return "شريحة" if is_arabic_rtl else "SLICE"

static func _make_status_label(text: String, col: Color) -> Label:
	var lbl := Label.new()
	lbl.text = text
	lbl.modulate = col
	lbl.add_theme_font_size_override("font_size", 15)
	return lbl

static func _apply_compact_tab_style(btn: Button, faction: String, is_active: bool) -> void:
	IronHorizonUiTheme.apply_button(btn, faction, "active" if is_active else "normal")
	for st_name in ["normal", "hover", "pressed"]:
		var sb := btn.get_theme_stylebox(st_name)
		if sb is StyleBoxFlat:
			var dup := (sb as StyleBoxFlat).duplicate() as StyleBoxFlat
			dup.content_margin_left = 3
			dup.content_margin_right = 3
			dup.content_margin_top = 4
			dup.content_margin_bottom = 4
			btn.add_theme_stylebox_override(st_name, dup)

static func _make_touch_button(text: String, on_pressed: Callable, faction: String = "atc") -> Button:
	var btn := Button.new()
	btn.text = text
	btn.custom_minimum_size = Vector2(48.0, 48.0) # Strict >= 48dp minimum touch target
	btn.focus_mode = Control.FOCUS_NONE
	IronHorizonUiTheme.apply_button(btn, faction, "normal")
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
