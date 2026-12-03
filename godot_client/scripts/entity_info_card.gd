class_name IronHorizonEntityInfoCard
extends PanelContainer

## Data-Driven Tactical Entity Info Card (Popover / Inspector).
##
## - Hidden by default (zero impact on steady-state HUD coverage).
## - 100% driven by `IronHorizonEntityCatalog` & `IronHorizonUiTheme` (zero hardcoded unit tables).
## - Renders Nearest-Neighbor hull + turret portrait, identity, economy, combat stats,
##   weapons/DPS, traits, prerequisites (unmet highlighted red), live 7x8 counter chips,
##   translated counter tip, and "View in Codex" action.
## - Supports one-tap outside dismiss, Close button, desktop hover (`attach_hover_info`),
##   and mobile long-press (`attach_long_press_info`).

signal view_in_codex_requested(entity_id: String)
signal card_closed

var _catalog: IronHorizonEntityCatalog = null
var _ui_built: bool = false
var _is_arabic_rtl: bool = false
var _ui_scale: float = 1.0
var _safe_insets: Vector4 = Vector4.ZERO

var _displayed_entity_id: String = ""
var _last_anchor_rect: Rect2 = Rect2()
var _last_context: Dictionary = {}
var _pinned_open: bool = false
var _last_portrait_layers: Dictionary = {}

# Shared timers for hover & long-press (zero per-control node leaks)
var _hover_timer: Timer = null
var _hover_target_ctrl: Control = null
var _hover_entity_id: String = ""
var _hover_ctx_provider: Callable = Callable()

var _long_press_timer: Timer = null
var _long_press_ctrl: Control = null
var _long_press_entity_id: String = ""
var _long_press_ctx_provider: Callable = Callable()
var _long_press_start_pos: Vector2 = Vector2.ZERO

# UI Widgets
var _root_vbox: VBoxContainer = null
var _header_row: HBoxContainer = null
var _lbl_card_title: Label = null
var _btn_close: Button = null

var _top_row: HBoxContainer = null
var _portrait_frame: PanelContainer = null
var _portrait_box: Control = null
var _portrait_hull_rect: TextureRect = null
var _portrait_turret_rect: TextureRect = null

var _identity_col: VBoxContainer = null
var _lbl_name: Label = null
var _lbl_badges: Label = null
var _lbl_role: Label = null

var _body_scroll: ScrollContainer = null
var _body_vbox: VBoxContainer = null

var _stats_row: HBoxContainer = null
var _econ_panel: PanelContainer = null
var _lbl_econ_hdr: Label = null
var _lbl_economy: Label = null
var _combat_panel: PanelContainer = null
var _lbl_combat_hdr: Label = null
var _lbl_combat: Label = null

var _armament_panel: PanelContainer = null
var _lbl_armament_hdr: Label = null
var _lbl_armament: Label = null

var _traits_panel: PanelContainer = null
var _lbl_traits_hdr: Label = null
var _lbl_traits: Label = null

var _prereqs_panel: PanelContainer = null
var _lbl_prereqs_hdr: Label = null
var _prereqs_flow: HFlowContainer = null

var _counters_panel: PanelContainer = null
var _lbl_strong_hdr: Label = null
var _strong_flow: HFlowContainer = null
var _lbl_weak_hdr: Label = null
var _weak_flow: HFlowContainer = null

var _tip_panel: PanelContainer = null
var _lbl_tip_hdr: Label = null
var _lbl_counter_tip: Label = null

var _footer_row: HBoxContainer = null
var _btn_view_codex: Button = null


func _init() -> void:
	visible = false
	mouse_filter = Control.MOUSE_FILTER_STOP
	layout_direction = Control.LAYOUT_DIRECTION_LTR


func _ready() -> void:
	visible = false
	mouse_filter = Control.MOUSE_FILTER_STOP
	layout_direction = Control.LAYOUT_DIRECTION_LTR
	_ensure_ui_built()


func set_catalog(catalog: IronHorizonEntityCatalog) -> void:
	_catalog = catalog


func _get_catalog() -> IronHorizonEntityCatalog:
	if _catalog == null:
		_catalog = IronHorizonEntityCatalog.get_shared()
	_catalog.ensure_loaded()
	return _catalog


func show_for(entity_id: String, anchor_rect: Rect2 = Rect2(), context: Dictionary = {}) -> void:
	_ensure_ui_built()
	var cat := _get_catalog()
	if not cat.has_entity(entity_id):
		return

	if context.has("rtl"):
		_is_arabic_rtl = bool(context["rtl"])

	_displayed_entity_id = entity_id
	_last_anchor_rect = anchor_rect
	_last_context = context.duplicate(true)
	_pinned_open = not bool(context.get("_hover_preview", false))

	_position_card(anchor_rect)
	_populate_card(entity_id, _last_context)
	visible = true
	_position_card(anchor_rect)
	call_deferred("_position_card", anchor_rect)


func hide_card() -> void:
	var was_open := visible
	visible = false
	_pinned_open = false
	if _portrait_hull_rect != null:
		_portrait_hull_rect.texture = null
	if _portrait_turret_rect != null:
		_portrait_turret_rect.texture = null
		_portrait_turret_rect.visible = false
	_last_portrait_layers.clear()
	if _hover_timer != null:
		_hover_timer.stop()
	if _long_press_timer != null:
		_long_press_timer.stop()
	if was_open:
		card_closed.emit()


func is_card_open() -> bool:
	return visible


func get_displayed_entity_id() -> String:
	return _displayed_entity_id


func set_language_rtl(rtl: bool) -> void:
	_is_arabic_rtl = rtl
	_ensure_ui_built()
	_apply_rtl_and_scale()
	if not _displayed_entity_id.is_empty():
		_populate_card(_displayed_entity_id, _last_context)


func sync_layout_metrics(rtl: bool, ui_scale: float, safe_insets: Vector4) -> void:
	_is_arabic_rtl = rtl
	_ui_scale = clampf(ui_scale, 0.85, 2.0)
	_safe_insets = safe_insets
	_ensure_ui_built()
	_apply_rtl_and_scale()
	if visible:
		if not _displayed_entity_id.is_empty():
			_populate_card(_displayed_entity_id, _last_context)
		_position_card(_last_anchor_rect)


func attach_hover_info(
	control: Control,
	entity_id: String,
	context_provider: Callable = Callable()
) -> void:
	if control == null or entity_id.is_empty():
		return
	_ensure_timers()
	var captured_ctrl := control
	var captured_id := entity_id
	var captured_ctx := context_provider

	control.mouse_entered.connect(func() -> void:
		if _pinned_open and visible:
			return
		_hover_target_ctrl = captured_ctrl
		_hover_entity_id = captured_id
		_hover_ctx_provider = captured_ctx
		_hover_timer.start(0.28)
	)
	control.mouse_exited.connect(func() -> void:
		if _hover_target_ctrl == captured_ctrl:
			_hover_timer.stop()
			_hover_target_ctrl = null
			if visible and not _pinned_open:
				var mpos := get_viewport().get_mouse_position() if get_viewport() != null else Vector2(-9999, -9999)
				if not get_global_rect().has_point(mpos):
					hide_card()
	)


func attach_long_press_info(
	control: Control,
	entity_id: String,
	seconds: float = 0.45,
	context_provider: Callable = Callable()
) -> void:
	if control == null or entity_id.is_empty():
		return
	_ensure_timers()
	var captured_ctrl := control
	var captured_id := entity_id
	var captured_sec := maxf(0.15, seconds)
	var captured_ctx := context_provider

	control.gui_input.connect(func(event: InputEvent) -> void:
		if event is InputEventMouseButton:
			var mb := event as InputEventMouseButton
			if mb.button_index == MOUSE_BUTTON_LEFT:
				if mb.pressed:
					_long_press_ctrl = captured_ctrl
					_long_press_entity_id = captured_id
					_long_press_ctx_provider = captured_ctx
					_long_press_start_pos = mb.position
					_long_press_timer.start(captured_sec)
				else:
					if _long_press_ctrl == captured_ctrl:
						_long_press_timer.stop()
						_long_press_ctrl = null
		elif event is InputEventScreenTouch:
			var st := event as InputEventScreenTouch
			if st.pressed:
				_long_press_ctrl = captured_ctrl
				_long_press_entity_id = captured_id
				_long_press_ctx_provider = captured_ctx
				_long_press_start_pos = st.position
				_long_press_timer.start(captured_sec)
			else:
				if _long_press_ctrl == captured_ctrl:
					_long_press_timer.stop()
					_long_press_ctrl = null
		elif event is InputEventScreenDrag:
			var sd := event as InputEventScreenDrag
			if _long_press_ctrl == captured_ctrl and sd.position.distance_to(_long_press_start_pos) > 18.0:
				_long_press_timer.stop()
				_long_press_ctrl = null
	)


func _input(event: InputEvent) -> void:
	if not visible:
		return
	if event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.pressed and mb.button_index == MOUSE_BUTTON_LEFT:
			if not get_global_rect().has_point(mb.global_position):
				hide_card()
	elif event is InputEventScreenTouch:
		var st := event as InputEventScreenTouch
		if st.pressed:
			if not get_global_rect().has_point(st.position):
				hide_card()


func verify_card_for(entity_id: String, rtl: bool) -> Dictionary:
	_ensure_ui_built()
	var cat := _get_catalog()
	var missing: Array[String] = []
	if not cat.has_entity(entity_id):
		missing.append("unknown_entity:" + entity_id)
		return {"ok": false, "missing": missing, "entity_id": entity_id, "rtl": rtl}

	var prev_visible := visible
	var prev_rtl := _is_arabic_rtl
	var prev_id := _displayed_entity_id
	var prev_ctx := _last_context.duplicate(true)

	_is_arabic_rtl = rtl
	_apply_rtl_and_scale()
	_populate_card(entity_id, {"owned_ids": PackedStringArray()})

	# 1. Portrait
	if not bool(_last_portrait_layers.get("ok", false)) or _portrait_hull_rect == null or _portrait_hull_rect.texture == null:
		missing.append("portrait")
	# 2. Identity
	if _lbl_name == null or _lbl_name.text.strip_edges().is_empty():
		missing.append("name")
	if _lbl_badges == null or _lbl_badges.text.strip_edges().is_empty():
		missing.append("badges")
	if _lbl_role == null or _lbl_role.text.strip_edges().is_empty():
		missing.append("role")
	# 3. Economy & Combat
	if _lbl_economy == null or _lbl_economy.text.strip_edges().is_empty():
		missing.append("economy_stats")
	if _lbl_combat == null or _lbl_combat.text.strip_edges().is_empty():
		missing.append("combat_stats")
	# 4. Armament & Traits
	if _lbl_armament == null or _lbl_armament.text.strip_edges().is_empty():
		missing.append("armament")
	if _lbl_traits == null or _lbl_traits.text.strip_edges().is_empty():
		missing.append("traits")
	# 5. Prerequisites (verify unmet highlighting if entity has prereqs)
	if _prereqs_flow == null or _prereqs_flow.get_child_count() == 0:
		missing.append("prerequisites")
	else:
		var ent := cat.get_entity(entity_id)
		var prereqs: Array = ent.get("prerequisites", [])
		if not prereqs.is_empty():
			var found_unmet := false
			for ch in _prereqs_flow.get_children():
				if ch.has_meta("prereq_met") and not bool(ch.get_meta("prereq_met")):
					found_unmet = true
					break
			if not found_unmet:
				missing.append("prereq_unmet_highlight")
	# 6. Counter matchups
	if _strong_flow == null or _strong_flow.get_child_count() == 0:
		missing.append("strong_vs")
	if _weak_flow == null or _weak_flow.get_child_count() == 0:
		missing.append("weak_vs")
	# 7. Counter tip
	if _lbl_counter_tip == null or _lbl_counter_tip.text.strip_edges().is_empty():
		missing.append("counter_tip")
	# 8. View in Codex & Close buttons
	if _btn_view_codex == null or _btn_view_codex.text.strip_edges().is_empty() or _btn_view_codex.custom_minimum_size.y < 48.0:
		missing.append("view_in_codex_button")
	if _btn_close == null or _btn_close.text.strip_edges().is_empty() or _btn_close.custom_minimum_size.x < 48.0 or _btn_close.custom_minimum_size.y < 48.0:
		missing.append("close_button")

	# Restore previous caller state (release portrait textures if card remains hidden)
	_is_arabic_rtl = prev_rtl
	_displayed_entity_id = prev_id
	_last_context = prev_ctx
	_apply_rtl_and_scale()
	if prev_visible and not prev_id.is_empty():
		_populate_card(prev_id, prev_ctx)
	else:
		if _portrait_hull_rect != null:
			_portrait_hull_rect.texture = null
		if _portrait_turret_rect != null:
			_portrait_turret_rect.texture = null
			_portrait_turret_rect.visible = false
		_last_portrait_layers.clear()
	visible = prev_visible

	return {
		"ok": missing.is_empty(),
		"missing": missing,
		"entity_id": entity_id,
		"rtl": rtl,
	}


# --- UI Construction & Population ---

func _ensure_timers() -> void:
	if _hover_timer == null:
		_hover_timer = Timer.new()
		_hover_timer.name = "HoverInfoTimer"
		_hover_timer.one_shot = true
		_hover_timer.timeout.connect(_on_hover_timeout)
		add_child(_hover_timer)
	if _long_press_timer == null:
		_long_press_timer = Timer.new()
		_long_press_timer.name = "LongPressInfoTimer"
		_long_press_timer.one_shot = true
		_long_press_timer.timeout.connect(_on_long_press_timeout)
		add_child(_long_press_timer)


func _on_hover_timeout() -> void:
	if _hover_target_ctrl == null or not is_instance_valid(_hover_target_ctrl):
		return
	var ctx: Dictionary = {}
	if _hover_ctx_provider.is_valid():
		var res: Variant = _hover_ctx_provider.call()
		if typeof(res) == TYPE_DICTIONARY:
			ctx = (res as Dictionary).duplicate(true)
	ctx["_hover_preview"] = true
	show_for(_hover_entity_id, _hover_target_ctrl.get_global_rect(), ctx)


func _on_long_press_timeout() -> void:
	if _long_press_ctrl == null or not is_instance_valid(_long_press_ctrl):
		return
	var ctx: Dictionary = {}
	if _long_press_ctx_provider.is_valid():
		var res: Variant = _long_press_ctx_provider.call()
		if typeof(res) == TYPE_DICTIONARY:
			ctx = (res as Dictionary).duplicate(true)
	show_for(_long_press_entity_id, _long_press_ctrl.get_global_rect(), ctx)


func _ensure_ui_built() -> void:
	if _ui_built:
		return
	_ui_built = true
	_ensure_timers()

	add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("modal", "atc"))
	custom_minimum_size = Vector2(460.0, 420.0)
	size = Vector2(540.0, 780.0)
	clip_contents = true
	z_index = 60

	_root_vbox = VBoxContainer.new()
	_root_vbox.name = "CardRootVBox"
	_root_vbox.add_theme_constant_override("separation", 8)
	add_child(_root_vbox)

	# 1. Header
	_header_row = HBoxContainer.new()
	_header_row.name = "HeaderRow"
	_header_row.add_theme_constant_override("separation", 8)
	_root_vbox.add_child(_header_row)

	_lbl_card_title = Label.new()
	_lbl_card_title.name = "CardTitle"
	_lbl_card_title.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_lbl_card_title.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_lbl_card_title.modulate = IronHorizonUiTheme.COLOR_TEXT_MUTED
	_header_row.add_child(_lbl_card_title)

	_btn_close = Button.new()
	_btn_close.name = "BtnCloseCard"
	_btn_close.custom_minimum_size = Vector2(56.0, 48.0)
	_btn_close.pressed.connect(hide_card)
	IronHorizonUiTheme.apply_button(_btn_close, "", "normal")
	_header_row.add_child(_btn_close)

	# 2. Top Identity Row (Portrait + Name/Badges/Role)
	_top_row = HBoxContainer.new()
	_top_row.name = "TopIdentityRow"
	_top_row.add_theme_constant_override("separation", 12)
	_root_vbox.add_child(_top_row)

	_portrait_frame = PanelContainer.new()
	_portrait_frame.name = "PortraitFrame"
	_portrait_frame.custom_minimum_size = Vector2(152.0, 144.0)
	_portrait_frame.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("portrait", "atc"))
	_top_row.add_child(_portrait_frame)

	_portrait_box = Control.new()
	_portrait_box.name = "PortraitBox"
	_portrait_box.custom_minimum_size = Vector2(140.0, 132.0)
	_portrait_box.clip_contents = true
	_portrait_frame.add_child(_portrait_box)

	_portrait_hull_rect = TextureRect.new()
	_portrait_hull_rect.name = "PortraitHull"
	_portrait_hull_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_portrait_hull_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_portrait_box.add_child(_portrait_hull_rect)

	_portrait_turret_rect = TextureRect.new()
	_portrait_turret_rect.name = "PortraitTurret"
	_portrait_turret_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_portrait_turret_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_portrait_turret_rect.visible = false
	_portrait_box.add_child(_portrait_turret_rect)

	_identity_col = VBoxContainer.new()
	_identity_col.name = "IdentityCol"
	_identity_col.custom_minimum_size = Vector2(280.0, 0.0)
	_identity_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_identity_col.add_theme_constant_override("separation", 4)
	_top_row.add_child(_identity_col)

	_lbl_name = Label.new()
	_lbl_name.name = "EntityName"
	_lbl_name.custom_minimum_size = Vector2(260.0, 0.0)
	_lbl_name.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_lbl_name.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_identity_col.add_child(_lbl_name)

	_lbl_badges = Label.new()
	_lbl_badges.name = "EntityBadges"
	_lbl_badges.custom_minimum_size = Vector2(260.0, 0.0)
	_lbl_badges.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_lbl_badges.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_lbl_badges.modulate = IronHorizonUiTheme.COLOR_TEXT_MUTED
	_identity_col.add_child(_lbl_badges)

	_lbl_role = Label.new()
	_lbl_role.name = "EntityRole"
	_lbl_role.custom_minimum_size = Vector2(260.0, 0.0)
	_lbl_role.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_lbl_role.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_lbl_role.modulate = IronHorizonUiTheme.COLOR_TEXT_PRIMARY
	_identity_col.add_child(_lbl_role)

	# 3. Scrollable Details Body
	_body_scroll = ScrollContainer.new()
	_body_scroll.name = "CardBodyScroll"
	_body_scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_body_scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_body_scroll.horizontal_scroll_mode = ScrollContainer.SCROLL_MODE_DISABLED
	_root_vbox.add_child(_body_scroll)

	_body_vbox = VBoxContainer.new()
	_body_vbox.name = "CardBodyVBox"
	_body_vbox.custom_minimum_size = Vector2(400.0, 0.0)
	_body_vbox.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_body_vbox.add_theme_constant_override("separation", 8)
	_body_scroll.add_child(_body_vbox)

	# 3a. Economy & Combat side-by-side
	_stats_row = HBoxContainer.new()
	_stats_row.name = "StatsRow"
	_stats_row.add_theme_constant_override("separation", 8)
	_body_vbox.add_child(_stats_row)

	var econ_pair := _make_section_card("EconomyCard")
	_econ_panel = econ_pair["panel"]
	_econ_panel.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_lbl_econ_hdr = econ_pair["header"]
	_lbl_economy = econ_pair["body"]
	_stats_row.add_child(_econ_panel)

	var combat_pair := _make_section_card("CombatCard")
	_combat_panel = combat_pair["panel"]
	_combat_panel.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_lbl_combat_hdr = combat_pair["header"]
	_lbl_combat = combat_pair["body"]
	_stats_row.add_child(_combat_panel)

	# 3b. Armament
	var arm_pair := _make_section_card("ArmamentCard")
	_armament_panel = arm_pair["panel"]
	_lbl_armament_hdr = arm_pair["header"]
	_lbl_armament = arm_pair["body"]
	_body_vbox.add_child(_armament_panel)

	# 3c. Traits
	var tr_pair := _make_section_card("TraitsCard")
	_traits_panel = tr_pair["panel"]
	_lbl_traits_hdr = tr_pair["header"]
	_lbl_traits = tr_pair["body"]
	_body_vbox.add_child(_traits_panel)

	# 3d. Prerequisites & Tech Links
	_prereqs_panel = PanelContainer.new()
	_prereqs_panel.name = "PrereqsCard"
	_prereqs_panel.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("card"))
	_body_vbox.add_child(_prereqs_panel)
	var prereq_vbox := VBoxContainer.new()
	prereq_vbox.add_theme_constant_override("separation", 4)
	_prereqs_panel.add_child(prereq_vbox)
	_lbl_prereqs_hdr = Label.new()
	_lbl_prereqs_hdr.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_lbl_prereqs_hdr.modulate = IronHorizonUiTheme.COLOR_SUCCESS
	prereq_vbox.add_child(_lbl_prereqs_hdr)
	_prereqs_flow = HFlowContainer.new()
	_prereqs_flow.add_theme_constant_override("h_separation", 6)
	_prereqs_flow.add_theme_constant_override("v_separation", 4)
	prereq_vbox.add_child(_prereqs_flow)

	# 3e. Strong vs / Weak vs Counters
	_counters_panel = PanelContainer.new()
	_counters_panel.name = "CountersCard"
	_counters_panel.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("card"))
	_body_vbox.add_child(_counters_panel)
	var counters_vbox := VBoxContainer.new()
	counters_vbox.add_theme_constant_override("separation", 4)
	_counters_panel.add_child(counters_vbox)

	_lbl_strong_hdr = Label.new()
	_lbl_strong_hdr.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_lbl_strong_hdr.modulate = IronHorizonUiTheme.COLOR_SUCCESS
	counters_vbox.add_child(_lbl_strong_hdr)
	_strong_flow = HFlowContainer.new()
	_strong_flow.add_theme_constant_override("h_separation", 6)
	_strong_flow.add_theme_constant_override("v_separation", 4)
	counters_vbox.add_child(_strong_flow)

	_lbl_weak_hdr = Label.new()
	_lbl_weak_hdr.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_lbl_weak_hdr.modulate = IronHorizonUiTheme.COLOR_DANGER
	counters_vbox.add_child(_lbl_weak_hdr)
	_weak_flow = HFlowContainer.new()
	_weak_flow.add_theme_constant_override("h_separation", 6)
	_weak_flow.add_theme_constant_override("v_separation", 4)
	counters_vbox.add_child(_weak_flow)

	# 3f. Counter Tip
	var tip_pair := _make_section_card("CounterTipCard")
	_tip_panel = tip_pair["panel"]
	_lbl_tip_hdr = tip_pair["header"]
	_lbl_tip_hdr.modulate = IronHorizonUiTheme.COLOR_WARNING
	_lbl_counter_tip = tip_pair["body"]
	_lbl_counter_tip.modulate = Color(0.96, 0.90, 0.72, 1.0)
	_body_vbox.add_child(_tip_panel)

	# 4. Footer Row (View in Codex)
	_footer_row = HBoxContainer.new()
	_footer_row.name = "FooterRow"
	_footer_row.add_theme_constant_override("separation", 8)
	_root_vbox.add_child(_footer_row)

	_btn_view_codex = Button.new()
	_btn_view_codex.name = "BtnViewInCodex"
	_btn_view_codex.custom_minimum_size = Vector2(180.0, 48.0)
	_btn_view_codex.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_btn_view_codex.pressed.connect(func() -> void:
		var eid := _displayed_entity_id
		hide_card()
		if not eid.is_empty():
			view_in_codex_requested.emit(eid)
	)
	IronHorizonUiTheme.apply_button(_btn_view_codex, "atc", "active")
	_footer_row.add_child(_btn_view_codex)

	_apply_rtl_and_scale()


func _make_section_card(node_name: String) -> Dictionary:
	var panel := PanelContainer.new()
	panel.name = node_name
	panel.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("card"))
	var vbox := VBoxContainer.new()
	vbox.add_theme_constant_override("separation", 4)
	panel.add_child(vbox)

	var hdr := Label.new()
	hdr.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	hdr.modulate = Color(0.48, 0.84, 1.0, 1.0)
	vbox.add_child(hdr)

	var body := Label.new()
	body.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	body.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	body.modulate = IronHorizonUiTheme.COLOR_TEXT_PRIMARY
	vbox.add_child(body)

	return {"panel": panel, "vbox": vbox, "header": hdr, "body": body}


func _apply_rtl_and_scale() -> void:
	if not _ui_built:
		return
	var dir := Control.LAYOUT_DIRECTION_RTL if _is_arabic_rtl else Control.LAYOUT_DIRECTION_LTR
	# Outer PanelContainer stays LTR so global positioning / safe-area insets are never mirrored.
	layout_direction = Control.LAYOUT_DIRECTION_LTR

	for ctrl in [
		_root_vbox, _header_row, _top_row, _identity_col, _body_vbox,
		_stats_row, _prereqs_flow, _strong_flow, _weak_flow, _footer_row,
	]:
		if ctrl != null:
			ctrl.layout_direction = dir

	var title_px := IronHorizonUiTheme.title_font_size(_ui_scale)
	var hdr_px := IronHorizonUiTheme.header_font_size(_ui_scale)
	var body_px := IronHorizonUiTheme.body_font_size(_ui_scale)
	var small_px := IronHorizonUiTheme.small_font_size(_ui_scale)

	if _lbl_name != null:
		_lbl_name.add_theme_font_size_override("font_size", title_px)
	if _lbl_card_title != null:
		_lbl_card_title.add_theme_font_size_override("font_size", small_px)
	for h in [
		_lbl_econ_hdr, _lbl_combat_hdr, _lbl_armament_hdr, _lbl_traits_hdr,
		_lbl_prereqs_hdr, _lbl_strong_hdr, _lbl_weak_hdr, _lbl_tip_hdr,
	]:
		if h != null:
			h.add_theme_font_size_override("font_size", maxi(13, hdr_px - 2))
			h.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	for b in [
		_lbl_badges, _lbl_role, _lbl_economy, _lbl_combat,
		_lbl_armament, _lbl_traits, _lbl_counter_tip,
	]:
		if b != null:
			b.add_theme_font_size_override("font_size", maxi(12, body_px - 1))
			b.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT

	var btn_h := maxf(48.0, roundf(48.0 * lerpf(1.0, _ui_scale, 0.35)))
	if _btn_close != null:
		_btn_close.custom_minimum_size = Vector2(maxf(64.0, btn_h), btn_h)
		_btn_close.add_theme_font_size_override("font_size", body_px)
	if _btn_view_codex != null:
		_btn_view_codex.custom_minimum_size = Vector2(180.0, btn_h)
		_btn_view_codex.add_theme_font_size_override("font_size", body_px)


func _populate_card(entity_id: String, context: Dictionary) -> void:
	var cat := _get_catalog()
	var ent := cat.get_entity(entity_id)
	if ent.is_empty():
		return

	var fid := str(ent.get("faction_id", "neutral"))
	var fcol := IronHorizonUiTheme.faction_color(fid)
	add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("modal", fid))
	_portrait_frame.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("portrait", fid))
	IronHorizonUiTheme.apply_button(_btn_view_codex, fid, "active")

	# Header
	_lbl_card_title.text = cat.get_text("card_title", _is_arabic_rtl)
	_btn_close.text = cat.get_text("card_close", _is_arabic_rtl)
	_btn_view_codex.text = cat.get_text("card_view_codex", _is_arabic_rtl)

	# Portrait (hull + turret Nearest-Neighbor)
	_last_portrait_layers = cat.get_portrait_layers(entity_id)
	IronHorizonUiTheme.apply_portrait_layers(
		_portrait_box.custom_minimum_size,
		_portrait_hull_rect,
		_portrait_turret_rect,
		_last_portrait_layers,
		4
	)

	# Identity
	_lbl_name.text = cat.get_name_for(entity_id, _is_arabic_rtl)
	_lbl_name.modulate = fcol.lerp(Color.WHITE, 0.30)

	var tier := int(ent.get("tech_tier", 1))
	var domain_str := cat.get_domain_name(str(ent.get("domain", "Ground")), _is_arabic_rtl)
	var ac_name := cat.get_armor_name(str(ent.get("armor_class", "")), _is_arabic_rtl)
	var badges: Array[String] = [
		cat.get_faction_short(fid, _is_arabic_rtl),
		"T%d" % tier,
		domain_str,
		ac_name,
	]
	if bool(ent.get("is_hq", false)):
		badges.append(cat.get_text("HQ_badge", _is_arabic_rtl))
	if bool(ent.get("is_superweapon", false)):
		badges.append(cat.get_text("card_superweapon", _is_arabic_rtl))
	_lbl_badges.text = "  |  ".join(badges)
	_lbl_role.text = cat.get_role_for(entity_id, _is_arabic_rtl)

	# Economy Stats
	_lbl_econ_hdr.text = cat.get_text("card_economy", _is_arabic_rtl)
	var econ_lines: Array[String] = []
	var cost := int(ent.get("cost_credits", 0))
	var b_ticks := int(ent.get("build_ticks", 0))
	var b_sec := float(b_ticks) / 20.0
	econ_lines.append("%s: $%d" % [cat.get_text("stats_cost", _is_arabic_rtl), cost])
	econ_lines.append("%s: %.1fs (%dt)" % [cat.get_text("stats_build_time", _is_arabic_rtl), b_sec, b_ticks])
	var kind := str(ent.get("entity_kind", "unit"))
	if kind == "structure":
		var p_net := int(ent.get("power", 0))
		var p_str := ("+%d" % p_net) if p_net >= 0 else ("%d" % p_net)
		econ_lines.append("%s: %s" % [cat.get_text("stats_power", _is_arabic_rtl), p_str])
		var fp: Array = ent.get("footprint_tiles", [1, 1])
		if fp.size() >= 2:
			econ_lines.append("%s: %dx%d" % [cat.get_text("stat_footprint", _is_arabic_rtl), int(fp[0]), int(fp[1])])
	elif kind == "neutral":
		var inc := int(ent.get("income_credits_per_sec", 0))
		if inc > 0:
			econ_lines.append("+$%d/s" % inc)
		var sup_home := int(ent.get("supply_home_credits", 0))
		var sup_rich := int(ent.get("supply_rich_credits", 0))
		if sup_home > 0 or sup_rich > 0:
			econ_lines.append("$%d" % maxi(sup_home, sup_rich))
	else:
		var squad := int(ent.get("squad_max", 1))
		econ_lines.append("%s: %d" % [cat.get_text("stat_squad", _is_arabic_rtl), squad])
	_lbl_economy.text = "\n".join(econ_lines)

	# Combat Stats
	_lbl_combat_hdr.text = cat.get_text("card_combat", _is_arabic_rtl)
	var combat_lines: Array[String] = []
	var hp := int(ent.get("max_hp", 0))
	var shield := int(ent.get("max_shield", 0))
	var hp_str := "%d" % hp
	if shield > 0:
		hp_str += " (+%d %s)" % [shield, cat.get_text("stat_shield", _is_arabic_rtl)]
	combat_lines.append("%s: %s" % [cat.get_text("stats_hp", _is_arabic_rtl), hp_str])
	combat_lines.append("%s: %s" % [cat.get_text("stats_armor", _is_arabic_rtl), ac_name])
	var spd := int(ent.get("speed_cm_per_sec", 0))
	if spd > 0:
		combat_lines.append("%s: %.1f m/s" % [cat.get_text("stats_speed", _is_arabic_rtl), float(spd) / 100.0])
	var sight := int(ent.get("sight_radius_cm", 0))
	var det := int(ent.get("stealth_detect_radius_cm", 0))
	var sight_line := "%s: %.0fm" % [cat.get_text("stats_sight", _is_arabic_rtl), float(sight) / 100.0]
	if det > 0:
		sight_line += " | %s: %.0fm" % [cat.get_text("stat_detect", _is_arabic_rtl), float(det) / 100.0]
	combat_lines.append(sight_line)
	_lbl_combat.text = "\n".join(combat_lines)

	# Armament
	_lbl_armament_hdr.text = cat.get_text("card_armament", _is_arabic_rtl)
	var arm_lines: Array[String] = []
	for w_var in ent.get("weapons", []):
		if typeof(w_var) != TYPE_DICTIONARY:
			continue
		var w: Dictionary = w_var
		var dt := str(w.get("damage_type", ""))
		var dmg := int(w.get("damage_hp", 0))
		var cd := maxi(1, int(w.get("cooldown_ticks", 20)))
		var rng := int(w.get("range_cm", 0))
		var dps := float(dmg) * 20.0 / float(cd)
		var tgts: Array[String] = []
		if bool(w.get("can_target_ground", false)):
			tgts.append(cat.get_text("stat_targets_ground", _is_arabic_rtl))
		if bool(w.get("can_target_low_alt", false)) or bool(w.get("can_target_high_alt", false)):
			tgts.append(cat.get_text("stat_targets_air", _is_arabic_rtl))
		var extras: Array[String] = []
		if bool(w.get("is_ciws", false)):
			extras.append("CIWS")
		if bool(w.get("clears_cover", false)):
			extras.append("ClearsCover")
		if int(w.get("emp_pulse_disable_ticks", 0)) > 0:
			extras.append("EMP")
		var extra_txt := (" [" + ", ".join(extras) + "]") if not extras.is_empty() else ""
		arm_lines.append("%s — %d dmg (%.1f %s) | %s %.0fm | %s%s" % [
			cat.get_damage_name(dt, _is_arabic_rtl),
			dmg,
			dps,
			cat.get_text("stat_dps", _is_arabic_rtl),
			cat.get_text("stat_range", _is_arabic_rtl),
			float(rng) / 100.0,
			"/".join(tgts),
			extra_txt,
		])
	if ent.has("superweapon_spec") and typeof(ent["superweapon_spec"]) == TYPE_DICTIONARY:
		var sw: Dictionary = ent["superweapon_spec"]
		arm_lines.append("%s: %s (%d dmg, %.0fs)" % [
			cat.get_text("card_superweapon", _is_arabic_rtl),
			cat.get_damage_name(str(sw.get("damage_type", "")), _is_arabic_rtl),
			int(sw.get("impact_damage_hp", 0)),
			float(int(sw.get("countdown_ticks", 0))) / 20.0,
		])
	if ent.has("active_ability") and typeof(ent["active_ability"]) == TYPE_DICTIONARY:
		var ab: Dictionary = ent["active_ability"]
		arm_lines.append("%s: %s (%.0fs)" % [
			cat.get_text("card_ability", _is_arabic_rtl),
			str(ab.get("id", "")),
			float(int(ab.get("cooldown_ticks", 0))) / 20.0,
		])
	_lbl_armament.text = "\n".join(arm_lines) if not arm_lines.is_empty() else cat.get_text("card_none", _is_arabic_rtl)

	# Traits
	_lbl_traits_hdr.text = cat.get_text("card_traits", _is_arabic_rtl)
	var traits_arr: Array[String] = []
	for t in ent.get("traits", []):
		traits_arr.append(str(t))
	_lbl_traits.text = ", ".join(traits_arr) if not traits_arr.is_empty() else cat.get_text("card_none", _is_arabic_rtl)

	# Prerequisites & Tech Links (with unmet red highlight)
	_lbl_prereqs_hdr.text = cat.get_text("card_prereqs", _is_arabic_rtl)
	_clear_children(_prereqs_flow)
	var owned_ids := _extract_owned_ids(context)
	var prereq_items := cat.get_prereq_status(entity_id, owned_ids)
	if prereq_items.is_empty():
		var none_chip := _make_chip(cat.get_text("card_base_tier_no_prereqs", _is_arabic_rtl), IronHorizonUiTheme.COLOR_TEXT_MUTED, IronHorizonUiTheme.COLOR_BORDER_STEEL)
		_prereqs_flow.add_child(none_chip)
	else:
		for item_var in prereq_items:
			var item: Dictionary = item_var
			var pre_id := str(item["id"])
			var met := bool(item["met"])
			var status_txt := cat.get_text("card_met", _is_arabic_rtl) if met else cat.get_text("card_unmet", _is_arabic_rtl)
			var pre_name := cat.get_name_for(pre_id, _is_arabic_rtl)
			var txt_col := IronHorizonUiTheme.COLOR_SUCCESS if met else IronHorizonUiTheme.COLOR_DANGER
			var bdr_col := IronHorizonUiTheme.COLOR_SUCCESS if met else IronHorizonUiTheme.COLOR_DANGER
			var chip := _make_chip("%s (%s)" % [pre_name, status_txt], txt_col, bdr_col)
			chip.set_meta("prereq_id", pre_id)
			chip.set_meta("prereq_met", met)
			_prereqs_flow.add_child(chip)

	# Counter Matchups (Strong vs >=120%, Weak vs >=125%)
	_lbl_strong_hdr.text = cat.get_text("card_strong_vs", _is_arabic_rtl)
	_lbl_weak_hdr.text = cat.get_text("card_weak_vs", _is_arabic_rtl)
	_clear_children(_strong_flow)
	_clear_children(_weak_flow)
	var profile := cat.get_counter_profile(entity_id)
	var strong_arr: Array = profile.get("strong_vs", [])
	if strong_arr.is_empty():
		_strong_flow.add_child(_make_chip(cat.get_text("card_none", _is_arabic_rtl), IronHorizonUiTheme.COLOR_TEXT_MUTED, IronHorizonUiTheme.COLOR_BORDER_STEEL))
	else:
		for s_item_var in strong_arr:
			var s_item: Dictionary = s_item_var
			var ac := str(s_item["armor_class"])
			var pct := int(s_item["pct"])
			_strong_flow.add_child(_make_chip(
				"%s %d%%" % [cat.get_armor_name(ac, _is_arabic_rtl), pct],
				IronHorizonUiTheme.COLOR_SUCCESS,
				IronHorizonUiTheme.COLOR_SUCCESS
			))

	var weak_arr: Array = profile.get("weak_vs", [])
	if weak_arr.is_empty():
		_weak_flow.add_child(_make_chip(cat.get_text("card_none", _is_arabic_rtl), IronHorizonUiTheme.COLOR_TEXT_MUTED, IronHorizonUiTheme.COLOR_BORDER_STEEL))
	else:
		for w_item_var in weak_arr:
			var w_item: Dictionary = w_item_var
			var dt := str(w_item["damage_type"])
			var pct := int(w_item["pct"])
			_weak_flow.add_child(_make_chip(
				"%s %d%%" % [cat.get_damage_name(dt, _is_arabic_rtl), pct],
				IronHorizonUiTheme.COLOR_DANGER,
				IronHorizonUiTheme.COLOR_DANGER
			))

	# Counter Tip
	_lbl_tip_hdr.text = cat.get_text("card_counter_tip", _is_arabic_rtl)
	_lbl_counter_tip.text = cat.get_counter_tip(entity_id, _is_arabic_rtl)


func _make_chip(text: String, text_col: Color, border_col: Color) -> PanelContainer:
	var pc := PanelContainer.new()
	var sb := IronHorizonUiTheme.panel_style("chip")
	sb.border_color = border_col
	sb.bg_color = border_col.lerp(IronHorizonUiTheme.COLOR_BG_DEEP, 0.82)
	pc.add_theme_stylebox_override("panel", sb)

	var lbl := Label.new()
	lbl.text = text
	lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	lbl.modulate = text_col.lerp(Color.WHITE, 0.25)
	lbl.add_theme_font_size_override("font_size", IronHorizonUiTheme.small_font_size(_ui_scale))
	pc.add_child(lbl)
	return pc


func _extract_owned_ids(context: Dictionary) -> PackedStringArray:
	var raw: Variant = context.get("owned_ids", PackedStringArray())
	if raw is PackedStringArray:
		return raw as PackedStringArray
	var out := PackedStringArray()
	if raw is Array:
		for item in raw:
			out.append(str(item))
	return out


func _clear_children(parent_node: Node) -> void:
	if parent_node == null:
		return
	for ch in parent_node.get_children():
		parent_node.remove_child(ch)
		ch.queue_free()


func _position_card(anchor_rect: Rect2) -> void:
	var vp := get_viewport()
	var vp_sz := vp.get_visible_rect().size if vp != null else Vector2(1920.0, 1080.0)
	if vp_sz.x <= 1.0 or vp_sz.y <= 1.0:
		vp_sz = Vector2(1920.0, 1080.0)

	var margin := 16.0
	var min_x := _safe_insets.x + margin
	var min_y := _safe_insets.y + margin
	var max_x := vp_sz.x - _safe_insets.z - margin
	var max_y := vp_sz.y - _safe_insets.w - margin
	var avail_w := maxf(360.0, max_x - min_x)
	var avail_h := maxf(360.0, max_y - min_y)

	var card_w := clampf(540.0 * lerpf(1.0, _ui_scale, 0.30), 440.0, minf(640.0, avail_w))
	var card_h := clampf(780.0 * lerpf(1.0, _ui_scale, 0.25), 420.0, minf(840.0, avail_h))

	var pos := Vector2.ZERO
	if anchor_rect.size.x <= 1.0 or anchor_rect.size.y <= 1.0:
		pos = Vector2(
			clampf((vp_sz.x - card_w) * 0.5, min_x, maxf(min_x, max_x - card_w)),
			clampf((vp_sz.y - card_h) * 0.5, min_y, maxf(min_y, max_y - card_h))
		)
	else:
		# Prefer placing beside anchor_rect without overlapping it, then clamp inside safe viewport
		var target_x := anchor_rect.position.x - card_w - 12.0
		if target_x < min_x:
			target_x = anchor_rect.end.x + 12.0
		if target_x + card_w > max_x:
			target_x = max_x - card_w
		var target_y := anchor_rect.position.y + (anchor_rect.size.y - card_h) * 0.5
		pos = Vector2(
			clampf(target_x, min_x, maxf(min_x, max_x - card_w)),
			clampf(target_y, min_y, maxf(min_y, max_y - card_h))
		)

	anchor_left = 0.0
	anchor_top = 0.0
	anchor_right = 0.0
	anchor_bottom = 0.0
	clip_contents = true
	custom_minimum_size = Vector2(card_w, minf(card_h, 420.0))
	size = Vector2(card_w, card_h)
	update_minimum_size()
	offset_left = pos.x
	offset_top = pos.y
	offset_right = pos.x + card_w
	offset_bottom = pos.y + card_h
	position = pos
	size = Vector2(card_w, card_h)
