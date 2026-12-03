class_name IronHorizonCodexController
extends Control

## Data-Driven 2D Tactical Codex (Refactored onto IronHorizonEntityCatalog & IronHorizonUiTheme).
##
## - ZERO duplicated data loaders or hardcoded unit tables: delegates all JSON loading,
##   `extends` inheritance, i18n, balance matrix, and LUT portrait extraction to
##   `IronHorizonEntityCatalog`.
## - Unified tactical dark-steel aesthetic via `IronHorizonUiTheme`.
## - Supports `open_codex_at(entity_id)` and exposes `get_info_card()` with
##   `view_in_codex_requested` wired directly to `open_codex_at`.
## - Full `EN (LTR)` and `AR (RTL)` mirroring (`HORIZONTAL_ALIGNMENT_LEFT` inside
##   `LAYOUT_DIRECTION_RTL`), clickable Tech Tree cross-links, dynamic `7x8` counter
##   matchups, and `>= 48x48` touch targets.

var hud_owner: Node = null
var sim_bridge: Node = null

var _catalog: IronHorizonEntityCatalog = null
var _info_card: IronHorizonEntityInfoCard = null
var _ui_built: bool = false

var _is_arabic_rtl: bool = false
var _is_left_handed: bool = false
var _ui_scale: float = 1.0
var _safe_insets_canvas: Vector4 = Vector4.ZERO

var _active_tab: String = "units"
var _faction_filter: String = "all"
var _search_text: String = ""
var _selected_entity_id: String = ""

var _current_portrait_info: Dictionary = {
	"entity_id": "",
	"atlas_id": "",
	"frame_idx": -1,
	"rect": Rect2i(),
	"has_turret": false,
	"ok": false,
}
var _matrix_cell_count: int = 0

# UI Widgets
var _backdrop: ColorRect = null
var _modal_panel: PanelContainer = null
var _modal_vbox: VBoxContainer = null
var _header_row: HBoxContainer = null
var _nav_row: HBoxContainer = null
var _title_lbl: Label = null
var _btn_lang: Button = null
var _btn_close: Button = null

var _faction_btns: Dictionary = {}
var _tab_btns: Dictionary = {}

var _split_body: HBoxContainer = null
var _left_pane: VBoxContainer = null
var _search_input: LineEdit = null
var _list_scroll: ScrollContainer = null
var _list_vbox: VBoxContainer = null
var _list_buttons: Dictionary = {}
var _built_list_sig: String = ""
var _built_matrix_rtl: int = -1

var _detail_scroll: ScrollContainer = null
var _detail_vbox: VBoxContainer = null
var _portrait_card: PanelContainer = null
var _portrait_row: HBoxContainer = null
var _portrait_frame: PanelContainer = null
var _portrait_canvas: Control = null
var _portrait_hull_rect: TextureRect = null
var _portrait_turret_rect: TextureRect = null
var _identity_col: VBoxContainer = null
var _lbl_entity_name: Label = null
var _lbl_entity_badges: Label = null
var _lbl_entity_role: Label = null
var _lbl_entity_tip: Label = null

var _stats_card: PanelContainer = null
var _stats_header_lbl: Label = null
var _stats_body_lbl: Label = null

var _tech_card: PanelContainer = null
var _tech_header_lbl: Label = null
var _tech_links_vbox: VBoxContainer = null

var _counter_card: PanelContainer = null
var _counter_header_lbl: Label = null
var _counter_body_lbl: Label = null

var _matrix_scroll: ScrollContainer = null
var _matrix_vbox: VBoxContainer = null
var _matrix_title_lbl: Label = null
var _matrix_subtitle_lbl: Label = null
var _matrix_grid: GridContainer = null
var _matrix_info_lbl: Label = null


func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_STOP
	_ensure_ui_built()
	var vp := get_viewport()
	if vp != null and not vp.size_changed.is_connected(_on_viewport_size_changed):
		vp.size_changed.connect(_on_viewport_size_changed)
	reload_data_if_needed()
	_refresh_all_views()


func bind_owner(owner_hud: Node, bridge: Node) -> void:
	hud_owner = owner_hud
	sim_bridge = bridge
	reload_data_if_needed()
	_refresh_all_views()


func _get_catalog() -> IronHorizonEntityCatalog:
	if _catalog == null:
		_catalog = IronHorizonEntityCatalog.get_shared(sim_bridge)
	else:
		_catalog.ensure_loaded(sim_bridge)
	return _catalog


func reload_data_if_needed() -> bool:
	var cat := _get_catalog()
	var ok := cat.ensure_loaded(sim_bridge)
	if _info_card != null:
		_info_card.set_catalog(cat)
	if _selected_entity_id.is_empty():
		var units := cat.list_ids("unit")
		if units.size() > 0:
			_selected_entity_id = units[0]
	return ok


func get_info_card() -> IronHorizonEntityInfoCard:
	_ensure_ui_built()
	return _info_card


func sync_layout_metrics(
	arabic_rtl: bool,
	left_handed: bool,
	ui_scale: float,
	safe_insets_canvas: Vector4
) -> void:
	_is_arabic_rtl = arabic_rtl
	_is_left_handed = left_handed
	_ui_scale = clampf(ui_scale, 0.85, 2.0)
	_safe_insets_canvas = safe_insets_canvas
	if _info_card != null:
		_info_card.sync_layout_metrics(arabic_rtl, _ui_scale, safe_insets_canvas)
	_apply_layout_and_theme()
	_refresh_all_views()


func set_language_rtl(arabic_rtl: bool) -> void:
	if _info_card != null:
		_info_card.set_language_rtl(arabic_rtl)
	if _is_arabic_rtl == arabic_rtl and _ui_built:
		_apply_layout_and_theme()
		return
	_is_arabic_rtl = arabic_rtl
	_apply_layout_and_theme()
	_refresh_all_views()


func open_codex(initial_tab: String = "units") -> void:
	_ensure_ui_built()
	reload_data_if_needed()
	visible = true
	switch_tab(initial_tab)
	_apply_layout_and_theme()
	_refresh_all_views()


func open_codex_at(entity_id: String) -> void:
	_ensure_ui_built()
	reload_data_if_needed()
	visible = true
	if not select_entity(entity_id):
		switch_tab("units")
	_apply_layout_and_theme()
	_refresh_all_views()


func close_codex() -> void:
	visible = false
	if _portrait_hull_rect != null:
		_portrait_hull_rect.texture = null
	if _portrait_turret_rect != null:
		_portrait_turret_rect.texture = null
		_portrait_turret_rect.visible = false
	if _info_card != null:
		_info_card.hide_card()
	if _catalog != null:
		_catalog.clear_portrait_caches()


func is_codex_open() -> bool:
	return visible


func switch_tab(tab_name: String) -> void:
	var norm := tab_name.to_lower()
	if norm != "units" and norm != "structures" and norm != "matrix":
		norm = "units"
	_active_tab = norm
	_ensure_ui_built()
	reload_data_if_needed()
	var cat := _get_catalog()

	if _active_tab == "units":
		var sel_ent := cat.get_entity(_selected_entity_id)
		if sel_ent.is_empty() or str(sel_ent.get("entity_kind", "")) != "unit":
			var filtered := _get_filtered_ids("unit")
			if filtered.size() > 0:
				_selected_entity_id = filtered[0]
			else:
				var all_u := cat.list_ids("unit")
				if all_u.size() > 0:
					_selected_entity_id = all_u[0]
	elif _active_tab == "structures":
		var sel_ent := cat.get_entity(_selected_entity_id)
		if sel_ent.is_empty() or str(sel_ent.get("entity_kind", "")) != "structure":
			var filtered := _get_filtered_ids("structure")
			if filtered.size() > 0:
				_selected_entity_id = filtered[0]
			else:
				var all_s := cat.list_ids("structure")
				if all_s.size() > 0:
					_selected_entity_id = all_s[0]

	_refresh_all_views()


func set_faction_filter(faction_code: String) -> void:
	var norm := faction_code.to_lower()
	if norm != "all" and norm != "atc" and norm != "vid" and norm != "hfs":
		norm = "all"
	_faction_filter = norm
	reload_data_if_needed()
	if _active_tab == "units" or _active_tab == "structures":
		var kind := "unit" if _active_tab == "units" else "structure"
		var filtered := _get_filtered_ids(kind)
		if filtered.size() > 0 and not filtered.has(_selected_entity_id):
			_selected_entity_id = filtered[0]
	_refresh_all_views()


func select_entity(entity_id: String) -> bool:
	reload_data_if_needed()
	var cat := _get_catalog()
	if not cat.has_entity(entity_id):
		return false
	var ent := cat.get_entity(entity_id)
	var kind := str(ent.get("entity_kind", "unit"))
	if kind == "structure":
		_active_tab = "structures"
	else:
		_active_tab = "units"
	var ent_faction := str(ent.get("faction_id", ""))
	if _faction_filter != "all" and _faction_filter != ent_faction:
		_faction_filter = "all"
	if not _search_text.is_empty() and not _entity_matches_search(entity_id, ent):
		_search_text = ""
		if _search_input != null:
			_search_input.text = ""
	_selected_entity_id = entity_id
	_refresh_all_views()
	return true


func get_codex_unit_ids() -> PackedStringArray:
	reload_data_if_needed()
	return _get_catalog().list_ids("unit")


func get_codex_structure_ids() -> PackedStringArray:
	reload_data_if_needed()
	return _get_catalog().list_ids("structure")


func get_current_portrait_info() -> Dictionary:
	return _current_portrait_info.duplicate(true)


func verify_all_entries_both_locales() -> Dictionary:
	_ensure_ui_built()
	var loaded := reload_data_if_needed()
	var cat := _get_catalog()
	var all_units := cat.list_ids("unit")
	var all_structs := cat.list_ids("structure")
	var armor_classes := cat.get_armor_classes()
	var damage_types := cat.get_damage_types()

	var errors: Array[String] = []
	if not loaded:
		errors.append("reload_data_if_needed() failed (units=%d, structures=%d)" % [all_units.size(), all_structs.size()])
	if all_units.size() != 87:
		errors.append("Expected 87 units, got %d" % all_units.size())
	if all_structs.size() != 48:
		errors.append("Expected 48 structures, got %d" % all_structs.size())
	if armor_classes.size() != 7 or damage_types.size() != 8:
		errors.append("Expected 7x8 balance matrix, got %dx%d" % [armor_classes.size(), damage_types.size()])

	var prev_visible := visible
	var prev_rtl := _is_arabic_rtl
	var prev_tab := _active_tab
	var prev_faction := _faction_filter
	var prev_search := _search_text
	var prev_selected := _selected_entity_id

	var verified_units := 0
	var verified_structures := 0
	var verified_matrix_cells := 0

	for rtl_mode in [false, true]:
		var locale_tag := "AR" if rtl_mode else "EN"
		set_language_rtl(rtl_mode)
		switch_tab("matrix")
		if _matrix_cell_count != 56:
			errors.append("[%s] Expected 56 matrix cells, got %d" % [locale_tag, _matrix_cell_count])
		elif not rtl_mode:
			verified_matrix_cells = _matrix_cell_count

		for uid in all_units:
			if not select_entity(uid):
				errors.append("[%s] select_entity failed for unit '%s'" % [locale_tag, uid])
				continue
			_validate_selected_entry_in_locale(uid, "unit", locale_tag, rtl_mode, errors)
			if not rtl_mode:
				verified_units += 1

		for sid in all_structs:
			if not select_entity(sid):
				errors.append("[%s] select_entity failed for structure '%s'" % [locale_tag, sid])
				continue
			_validate_selected_entry_in_locale(sid, "structure", locale_tag, rtl_mode, errors)
			if not rtl_mode:
				verified_structures += 1

	# Restore caller's state cleanly
	_is_arabic_rtl = prev_rtl
	_faction_filter = prev_faction
	_search_text = prev_search
	if _search_input != null:
		_search_input.text = prev_search
	_selected_entity_id = prev_selected
	_active_tab = prev_tab
	visible = prev_visible
	_apply_layout_and_theme()
	if prev_visible:
		_refresh_all_views()
	else:
		if _portrait_hull_rect != null:
			_portrait_hull_rect.texture = null
		if _portrait_turret_rect != null:
			_portrait_turret_rect.texture = null
			_portrait_turret_rect.visible = false
		cat.clear_portrait_caches()

	return {
		"ok": errors.is_empty() and verified_units == 87 and verified_structures == 48 and verified_matrix_cells == 56,
		"verified_units": verified_units,
		"verified_structures": verified_structures,
		"verified_matrix_cells": verified_matrix_cells,
		"errors": errors,
	}


func _validate_selected_entry_in_locale(
	eid: String,
	kind: String,
	locale_tag: String,
	is_ar: bool,
	errors: Array[String]
) -> void:
	var cat := _get_catalog()
	var ent := cat.get_entity(eid)
	var pinfo := get_current_portrait_info()
	if not bool(pinfo.get("ok", false)):
		errors.append("[%s] Portrait failed for %s '%s': %s" % [locale_tag, kind, eid, str(pinfo)])
	var fidx := int(pinfo.get("frame_idx", -1))
	var prect: Rect2i = pinfo.get("rect", Rect2i())
	if fidx < 0 or fidx > 2047 or prect.size.x <= 0 or prect.size.y <= 0:
		errors.append("[%s] Invalid LUT rect/idx for '%s': idx=%d rect=%s" % [locale_tag, eid, fidx, str(prect)])

	var loc_name := cat.get_name_for(eid, is_ar)
	var loc_role := cat.get_role_for(eid, is_ar)
	var loc_tip := cat.get_counter_tip(eid, is_ar)
	if loc_name.is_empty() or loc_role.is_empty() or loc_tip.is_empty():
		errors.append("[%s] Empty localized metadata for '%s'" % [locale_tag, eid])

	if int(ent.get("max_hp", 0)) <= 0:
		errors.append("[%s] Non-positive max_hp for '%s'" % [locale_tag, eid])
	var ac := str(ent.get("armor_class", ""))
	if not cat.get_armor_classes().has(ac):
		errors.append("[%s] Unknown armor_class '%s' on '%s'" % [locale_tag, ac, eid])
	var dmg_mat := cat.get_damage_matrix_bps()
	for w in ent.get("weapons", []):
		if typeof(w) == TYPE_DICTIONARY:
			var dt := str((w as Dictionary).get("damage_type", ""))
			if not dmg_mat.has(dt):
				errors.append("[%s] Unknown damage_type '%s' on '%s'" % [locale_tag, dt, eid])

	for prod_id in ent.get("produced_by", []):
		if not cat.has_entity(str(prod_id)):
			errors.append("[%s] Broken produced_by link '%s' on '%s'" % [locale_tag, str(prod_id), eid])
	for pre_id in ent.get("prerequisites", []):
		if not cat.has_entity(str(pre_id)):
			errors.append("[%s] Broken prerequisite link '%s' on '%s'" % [locale_tag, str(pre_id), eid])
	var ext_id := str(ent.get("extends", ""))
	if not ext_id.is_empty() and not cat.has_entity(ext_id):
		errors.append("[%s] Broken extends link '%s' on '%s'" % [locale_tag, ext_id, eid])
	var excl_sc := str(ent.get("exclusive_sub_commander", ""))
	if not excl_sc.is_empty() and not cat.has_sub_commander(excl_sc):
		errors.append("[%s] Broken sub_commander link '%s' on '%s'" % [locale_tag, excl_sc, eid])


# --- UI Construction & Layout ---

func _ensure_ui_built() -> void:
	if _ui_built:
		return
	_ui_built = true

	_backdrop = get_node_or_null("Backdrop") as ColorRect
	if _backdrop == null:
		_backdrop = ColorRect.new()
		_backdrop.name = "Backdrop"
		_backdrop.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
		_backdrop.color = Color(0.025, 0.042, 0.068, 0.84)
		add_child(_backdrop)
	_backdrop.mouse_filter = Control.MOUSE_FILTER_STOP

	_modal_panel = get_node_or_null("ModalPanel") as PanelContainer
	if _modal_panel == null:
		_modal_panel = PanelContainer.new()
		_modal_panel.name = "ModalPanel"
		_modal_panel.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
		add_child(_modal_panel)
	_modal_panel.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("modal", "atc"))
	_modal_panel.mouse_filter = Control.MOUSE_FILTER_STOP

	_modal_vbox = _modal_panel.get_node_or_null("ModalVBox") as VBoxContainer
	if _modal_vbox == null:
		_modal_vbox = VBoxContainer.new()
		_modal_vbox.name = "ModalVBox"
		_modal_vbox.add_theme_constant_override("separation", 8)
		_modal_panel.add_child(_modal_vbox)
	for child in _modal_vbox.get_children():
		child.queue_free()

	# 1. Header Row (Title + Language Toggle + Close)
	_header_row = HBoxContainer.new()
	_header_row.name = "HeaderRow"
	_header_row.add_theme_constant_override("separation", 10)
	_modal_vbox.add_child(_header_row)

	_title_lbl = Label.new()
	_title_lbl.text = "TACTICAL FIELD CODEX"
	_title_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_title_lbl.modulate = IronHorizonUiTheme.COLOR_TEXT_PRIMARY
	_title_lbl.add_theme_font_size_override("font_size", IronHorizonUiTheme.title_font_size(_ui_scale))
	_header_row.add_child(_title_lbl)

	_btn_lang = _make_codex_button("EN", func(): _on_lang_toggle_pressed())
	_btn_close = _make_codex_button("X", func(): close_codex())
	_header_row.add_child(_btn_lang)
	_header_row.add_child(_btn_close)

	# 2. Navigation & Faction Filter Row
	_nav_row = HBoxContainer.new()
	_nav_row.name = "NavRow"
	_nav_row.add_theme_constant_override("separation", 8)
	_modal_vbox.add_child(_nav_row)

	for fc in ["all", "atc", "vid", "hfs"]:
		var captured_fc: String = fc
		var f_btn := _make_codex_button(fc.to_upper(), func(): set_faction_filter(captured_fc))
		_nav_row.add_child(f_btn)
		_faction_btns[fc] = f_btn

	var nav_spacer := Control.new()
	nav_spacer.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_nav_row.add_child(nav_spacer)

	for tab_id in ["units", "structures", "matrix"]:
		var captured_tab: String = tab_id
		var t_btn := _make_codex_button(tab_id.to_upper(), func(): switch_tab(captured_tab))
		_nav_row.add_child(t_btn)
		_tab_btns[tab_id] = t_btn

	# 3. Split Body (Entity List + Rich Detail Pane)
	_split_body = HBoxContainer.new()
	_split_body.name = "SplitBody"
	_split_body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_split_body.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_split_body.add_theme_constant_override("separation", 12)
	_modal_vbox.add_child(_split_body)

	_left_pane = VBoxContainer.new()
	_left_pane.name = "EntityListPane"
	_left_pane.custom_minimum_size = Vector2(360.0, 0.0)
	_left_pane.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_left_pane.add_theme_constant_override("separation", 8)
	_split_body.add_child(_left_pane)

	_search_input = LineEdit.new()
	_search_input.custom_minimum_size = Vector2(0.0, 48.0)
	_search_input.placeholder_text = "Filter..."
	_search_input.add_theme_stylebox_override("normal", IronHorizonUiTheme.panel_style("chip"))
	_search_input.text_changed.connect(func(new_text: String):
		_search_text = new_text.strip_edges()
		_rebuild_entity_list()
	)
	_left_pane.add_child(_search_input)

	_list_scroll = ScrollContainer.new()
	_list_scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_list_scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_left_pane.add_child(_list_scroll)

	_list_vbox = VBoxContainer.new()
	_list_vbox.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_list_vbox.add_theme_constant_override("separation", 6)
	_list_scroll.add_child(_list_vbox)

	_detail_scroll = ScrollContainer.new()
	_detail_scroll.name = "DetailScroll"
	_detail_scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_detail_scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_split_body.add_child(_detail_scroll)

	_detail_vbox = VBoxContainer.new()
	_detail_vbox.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_detail_vbox.add_theme_constant_override("separation", 10)
	_detail_scroll.add_child(_detail_vbox)

	# 3a. Portrait & Identity Card
	_portrait_card = PanelContainer.new()
	_portrait_card.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("card"))
	_detail_vbox.add_child(_portrait_card)

	_portrait_row = HBoxContainer.new()
	_portrait_row.add_theme_constant_override("separation", 14)
	_portrait_card.add_child(_portrait_row)

	_portrait_frame = PanelContainer.new()
	_portrait_frame.custom_minimum_size = Vector2(232.0, 204.0)
	_portrait_frame.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("portrait", "atc"))
	_portrait_row.add_child(_portrait_frame)

	_portrait_canvas = Control.new()
	_portrait_canvas.custom_minimum_size = Vector2(220.0, 192.0)
	_portrait_canvas.clip_contents = true
	_portrait_frame.add_child(_portrait_canvas)

	_portrait_hull_rect = TextureRect.new()
	_portrait_hull_rect.name = "PortraitHull"
	_portrait_hull_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_portrait_hull_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_portrait_canvas.add_child(_portrait_hull_rect)

	_portrait_turret_rect = TextureRect.new()
	_portrait_turret_rect.name = "PortraitTurret"
	_portrait_turret_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_portrait_turret_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_portrait_turret_rect.visible = false
	_portrait_canvas.add_child(_portrait_turret_rect)

	_identity_col = VBoxContainer.new()
	_identity_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_identity_col.add_theme_constant_override("separation", 6)
	_portrait_row.add_child(_identity_col)

	_lbl_entity_name = Label.new()
	_lbl_entity_name.add_theme_font_size_override("font_size", 22)
	_lbl_entity_name.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_identity_col.add_child(_lbl_entity_name)

	_lbl_entity_badges = Label.new()
	_lbl_entity_badges.add_theme_font_size_override("font_size", 14)
	_lbl_entity_badges.modulate = IronHorizonUiTheme.COLOR_TEXT_MUTED
	_lbl_entity_badges.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_identity_col.add_child(_lbl_entity_badges)

	_lbl_entity_role = Label.new()
	_lbl_entity_role.add_theme_font_size_override("font_size", 15)
	_lbl_entity_role.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_identity_col.add_child(_lbl_entity_role)

	_lbl_entity_tip = Label.new()
	_lbl_entity_tip.add_theme_font_size_override("font_size", 14)
	_lbl_entity_tip.modulate = IronHorizonUiTheme.COLOR_TEXT_COST
	_lbl_entity_tip.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_identity_col.add_child(_lbl_entity_tip)

	# 3b. Stats Card
	_stats_card = PanelContainer.new()
	_stats_card.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("card"))
	_detail_vbox.add_child(_stats_card)
	var stats_col := VBoxContainer.new()
	stats_col.add_theme_constant_override("separation", 6)
	_stats_card.add_child(stats_col)
	_stats_header_lbl = Label.new()
	_stats_header_lbl.add_theme_font_size_override("font_size", 16)
	_stats_header_lbl.modulate = Color(0.42, 0.82, 1.0, 1.0)
	stats_col.add_child(_stats_header_lbl)
	_stats_body_lbl = Label.new()
	_stats_body_lbl.add_theme_font_size_override("font_size", 14)
	_stats_body_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	stats_col.add_child(_stats_body_lbl)

	# 3c. Tech Tree Links Card
	_tech_card = PanelContainer.new()
	_tech_card.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("card"))
	_detail_vbox.add_child(_tech_card)
	var tech_col := VBoxContainer.new()
	tech_col.add_theme_constant_override("separation", 6)
	_tech_card.add_child(tech_col)
	_tech_header_lbl = Label.new()
	_tech_header_lbl.add_theme_font_size_override("font_size", 16)
	_tech_header_lbl.modulate = IronHorizonUiTheme.COLOR_SUCCESS
	tech_col.add_child(_tech_header_lbl)
	_tech_links_vbox = VBoxContainer.new()
	_tech_links_vbox.add_theme_constant_override("separation", 6)
	tech_col.add_child(_tech_links_vbox)

	# 3d. Dynamic Counter Matchups Card
	_counter_card = PanelContainer.new()
	_counter_card.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("card"))
	_detail_vbox.add_child(_counter_card)
	var counter_col := VBoxContainer.new()
	counter_col.add_theme_constant_override("separation", 6)
	_counter_card.add_child(counter_col)
	_counter_header_lbl = Label.new()
	_counter_header_lbl.add_theme_font_size_override("font_size", 16)
	_counter_header_lbl.modulate = IronHorizonUiTheme.COLOR_WARNING
	counter_col.add_child(_counter_header_lbl)
	_counter_body_lbl = Label.new()
	_counter_body_lbl.add_theme_font_size_override("font_size", 14)
	_counter_body_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	counter_col.add_child(_counter_body_lbl)

	# 4. 7x8 Counter Matrix View
	_matrix_scroll = ScrollContainer.new()
	_matrix_scroll.name = "MatrixScroll"
	_matrix_scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_matrix_scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_matrix_scroll.visible = false
	_modal_vbox.add_child(_matrix_scroll)

	_matrix_vbox = VBoxContainer.new()
	_matrix_vbox.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_matrix_vbox.add_theme_constant_override("separation", 10)
	_matrix_scroll.add_child(_matrix_vbox)

	_matrix_title_lbl = Label.new()
	_matrix_title_lbl.add_theme_font_size_override("font_size", 20)
	_matrix_title_lbl.modulate = Color(0.42, 0.82, 1.0, 1.0)
	_matrix_vbox.add_child(_matrix_title_lbl)

	_matrix_subtitle_lbl = Label.new()
	_matrix_subtitle_lbl.add_theme_font_size_override("font_size", 14)
	_matrix_subtitle_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_matrix_vbox.add_child(_matrix_subtitle_lbl)

	_matrix_grid = GridContainer.new()
	_matrix_grid.columns = 8
	_matrix_grid.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_matrix_grid.add_theme_constant_override("h_separation", 6)
	_matrix_grid.add_theme_constant_override("v_separation", 6)
	_matrix_vbox.add_child(_matrix_grid)

	_matrix_info_lbl = Label.new()
	_matrix_info_lbl.add_theme_font_size_override("font_size", 14)
	_matrix_info_lbl.modulate = IronHorizonUiTheme.COLOR_TEXT_PRIMARY
	_matrix_info_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_matrix_vbox.add_child(_matrix_info_lbl)

	# 5. Embedded Entity Info Card (wired to open_codex_at)
	_info_card = IronHorizonEntityInfoCard.new()
	_info_card.name = "CodexInfoCard"
	_info_card.view_in_codex_requested.connect(open_codex_at)
	add_child(_info_card)


func _on_viewport_size_changed() -> void:
	_apply_layout_and_theme()


func _on_lang_toggle_pressed() -> void:
	var next_rtl := not _is_arabic_rtl
	if hud_owner != null and hud_owner.has_method("set_language_rtl"):
		hud_owner.call("set_language_rtl", next_rtl)
	if _is_arabic_rtl != next_rtl:
		set_language_rtl(next_rtl)


func _apply_layout_and_theme() -> void:
	if not _ui_built or _modal_panel == null:
		return

	var vp_sz := get_viewport().get_visible_rect().size if get_viewport() != null else Vector2(1920.0, 1080.0)
	if vp_sz.x <= 1.0 or vp_sz.y <= 1.0:
		vp_sz = Vector2(1920.0, 1080.0)

	var margin := roundf(18.0 * lerpf(1.0, _ui_scale, 0.45))
	# Keep outer ModalPanel LTR so safe-area insets are never mirrored on RTL.
	_modal_panel.layout_direction = Control.LAYOUT_DIRECTION_LTR
	_modal_panel.offset_left = _safe_insets_canvas.x + margin
	_modal_panel.offset_top = _safe_insets_canvas.y + margin
	_modal_panel.offset_right = -_safe_insets_canvas.z - margin
	_modal_panel.offset_bottom = -_safe_insets_canvas.w - margin

	var dir := Control.LAYOUT_DIRECTION_RTL if _is_arabic_rtl else Control.LAYOUT_DIRECTION_LTR
	# Godot 4 mirrors HORIZONTAL_ALIGNMENT_LEFT (inline-start) to physical RIGHT under LAYOUT_DIRECTION_RTL.
	var h_align := HORIZONTAL_ALIGNMENT_LEFT

	for ctrl in [
		_modal_vbox, _header_row, _nav_row, _split_body, _left_pane, _list_vbox,
		_detail_vbox, _portrait_row, _identity_col, _tech_links_vbox, _matrix_vbox, _matrix_grid
	]:
		if ctrl != null:
			ctrl.layout_direction = dir

	for lbl in [
		_title_lbl, _lbl_entity_name, _lbl_entity_badges, _lbl_entity_role,
		_lbl_entity_tip, _stats_header_lbl, _stats_body_lbl, _tech_header_lbl,
		_counter_header_lbl, _counter_body_lbl, _matrix_title_lbl,
		_matrix_subtitle_lbl, _matrix_info_lbl
	]:
		if lbl != null:
			lbl.horizontal_alignment = h_align

	if _search_input != null:
		_search_input.alignment = h_align

	var btn_h := maxf(48.0, roundf(48.0 * lerpf(1.0, _ui_scale, 0.50)))
	var btn_font_px := IronHorizonUiTheme.body_font_size(_ui_scale)
	var list_w := clampf(vp_sz.x * 0.28, 300.0, 440.0)
	if _left_pane != null:
		_left_pane.custom_minimum_size = Vector2(list_w, 0.0)

	for b in [_btn_lang, _btn_close]:
		if b != null:
			b.custom_minimum_size = Vector2(maxf(64.0, btn_h), btn_h)
			b.add_theme_font_size_override("font_size", btn_font_px)
	for fb in _faction_btns.values():
		var b := fb as Button
		if b != null:
			b.custom_minimum_size = Vector2(maxf(72.0, btn_h), btn_h)
			b.add_theme_font_size_override("font_size", btn_font_px)
	for tb in _tab_btns.values():
		var b := tb as Button
		if b != null:
			b.custom_minimum_size = Vector2(maxf(120.0, btn_h), btn_h)
			b.add_theme_font_size_override("font_size", btn_font_px)


func _refresh_all_views() -> void:
	if not _ui_built:
		return
	_refresh_chrome_texts()
	if _split_body != null:
		_split_body.visible = (_active_tab != "matrix")
	if _matrix_scroll != null:
		_matrix_scroll.visible = (_active_tab == "matrix")
	if _active_tab == "matrix":
		var want_rtl := 1 if _is_arabic_rtl else 0
		if _built_matrix_rtl != want_rtl or _matrix_cell_count != 56:
			_rebuild_matrix_grid()
			_built_matrix_rtl = want_rtl
	else:
		var sig := "%s|%s|%s|%s" % [_active_tab, _faction_filter, _search_text, str(_is_arabic_rtl)]
		if _built_list_sig != sig:
			_rebuild_entity_list()
			_built_list_sig = sig
		else:
			_update_list_selection_highlight()
		_refresh_selected_entity_details()


func _refresh_chrome_texts() -> void:
	var cat := _get_catalog()
	if _title_lbl != null:
		_title_lbl.text = cat.get_text("codex_title", _is_arabic_rtl)
	if _btn_lang != null:
		_btn_lang.text = "AR (RTL)" if _is_arabic_rtl else "EN (LTR)"
	if _btn_close != null:
		_btn_close.text = cat.get_text("close_codex", _is_arabic_rtl)
	if _search_input != null:
		_search_input.placeholder_text = cat.get_text("search_placeholder", _is_arabic_rtl)

	for fc in _faction_btns.keys():
		var btn := _faction_btns[fc] as Button
		if btn == null:
			continue
		if fc == "all":
			btn.text = cat.get_text("filter_all", _is_arabic_rtl)
		else:
			btn.text = cat.get_faction_short(fc, _is_arabic_rtl)
		var active: bool = (_faction_filter == fc)
		IronHorizonUiTheme.apply_button(btn, fc, "active" if active else "normal")
		btn.modulate = IronHorizonUiTheme.faction_color(fc) if active else Color(0.85, 0.90, 0.96, 1.0)

	var u_cnt := cat.list_ids("unit").size()
	var s_cnt := cat.list_ids("structure").size()
	var tab_labels := {
		"units": "%s [%d]" % [cat.get_text("tab_units", _is_arabic_rtl), u_cnt],
		"structures": "%s [%d]" % [cat.get_text("tab_structures", _is_arabic_rtl), s_cnt],
		"matrix": cat.get_text("tab_matrix", _is_arabic_rtl),
	}
	for tid in _tab_btns.keys():
		var btn := _tab_btns[tid] as Button
		if btn == null:
			continue
		btn.text = str(tab_labels.get(tid, tid))
		var active: bool = (_active_tab == tid)
		IronHorizonUiTheme.apply_button(btn, "atc", "active" if active else "normal")


func _get_filtered_ids(kind: String) -> PackedStringArray:
	var cat := _get_catalog()
	var source := cat.list_ids(kind, _faction_filter)
	if _search_text.is_empty():
		return source
	var out := PackedStringArray()
	for eid in source:
		var ent := cat.get_entity(eid)
		if _entity_matches_search(eid, ent):
			out.append(eid)
	return out


func _entity_matches_search(eid: String, ent: Dictionary) -> bool:
	var cat := _get_catalog()
	var q := _search_text.to_lower()
	if eid.to_lower().contains(q):
		return true
	var n_en := cat.get_name_for(eid, false).to_lower()
	var n_ar := cat.get_name_for(eid, true).to_lower()
	var r_cur := cat.get_role_for(eid, _is_arabic_rtl).to_lower()
	if n_en.contains(q) or n_ar.contains(q) or r_cur.contains(q):
		return true
	for t in ent.get("traits", []):
		if str(t).to_lower().contains(q):
			return true
	return false


func _rebuild_entity_list() -> void:
	if _list_vbox == null:
		return
	for ch in _list_vbox.get_children():
		_list_vbox.remove_child(ch)
		ch.queue_free()
	_list_buttons.clear()

	var cat := _get_catalog()
	var kind := "unit" if _active_tab == "units" else "structure"
	var ids := _get_filtered_ids(kind)
	var btn_h := maxf(48.0, roundf(48.0 * lerpf(1.0, _ui_scale, 0.45)))

	for eid in ids:
		var ent := cat.get_entity(eid)
		var fid := str(ent.get("faction_id", "atc"))
		var tier := int(ent.get("tech_tier", 1))
		var cost := int(ent.get("cost_credits", 0))
		var ename := cat.get_name_for(eid, _is_arabic_rtl)
		var tag := "[%s T%d $%d]" % [cat.get_faction_short(fid, _is_arabic_rtl), tier, cost]
		var captured_id: String = eid
		var btn := _make_codex_button("%s %s" % [tag, ename], func(): select_entity(captured_id))
		btn.custom_minimum_size = Vector2(0.0, btn_h)
		btn.alignment = HORIZONTAL_ALIGNMENT_LEFT
		btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		var is_sel := (eid == _selected_entity_id)
		IronHorizonUiTheme.apply_button(btn, fid, "active" if is_sel else "normal")
		var fcol := IronHorizonUiTheme.faction_color(fid)
		btn.modulate = Color.WHITE if is_sel else fcol.lerp(Color.WHITE, 0.55)
		_list_vbox.add_child(btn)
		_list_buttons[eid] = btn


func _update_list_selection_highlight() -> void:
	var cat := _get_catalog()
	for eid_var in _list_buttons.keys():
		var eid := str(eid_var)
		var btn := _list_buttons[eid_var] as Button
		if btn == null:
			continue
		var ent := cat.get_entity(eid)
		var fid := str(ent.get("faction_id", "atc"))
		var is_sel := (eid == _selected_entity_id)
		IronHorizonUiTheme.apply_button(btn, fid, "active" if is_sel else "normal")
		var fcol := IronHorizonUiTheme.faction_color(fid)
		btn.modulate = Color.WHITE if is_sel else fcol.lerp(Color.WHITE, 0.55)


func _refresh_selected_entity_details() -> void:
	var cat := _get_catalog()
	if _selected_entity_id.is_empty() or not cat.has_entity(_selected_entity_id):
		return
	var eid := _selected_entity_id
	var ent := cat.get_entity(eid)
	var fid := str(ent.get("faction_id", "atc"))

	_portrait_frame.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("portrait", fid))
	_update_portrait_display(eid)
	_populate_identity_header(eid, ent)
	_populate_stats_card(ent)
	_populate_tech_links_card(eid, ent)
	_populate_counter_card(eid, ent)


func _update_portrait_display(entity_id: String) -> void:
	var cat := _get_catalog()
	var layers := cat.get_portrait_layers(entity_id)
	IronHorizonUiTheme.apply_portrait_layers(
		_portrait_canvas.custom_minimum_size,
		_portrait_hull_rect,
		_portrait_turret_rect,
		layers,
		5
	)
	_current_portrait_info = {
		"entity_id": entity_id,
		"atlas_id": str(layers.get("atlas_id", "")),
		"frame_idx": int(layers.get("frame_idx", -1)),
		"rect": layers.get("rect", Rect2i()),
		"has_turret": bool(layers.get("has_turret", false)),
		"turret_frame_idx": int(layers.get("turret_frame_idx", -1)),
		"turret_rect": layers.get("turret_rect", Rect2i()),
		"ok": bool(layers.get("ok", false)),
	}


func _populate_identity_header(eid: String, ent: Dictionary) -> void:
	var cat := _get_catalog()
	var fid := str(ent.get("faction_id", "atc"))
	var tier := int(ent.get("tech_tier", 1))
	var domain_str := cat.get_domain_name(str(ent.get("domain", "Ground")), _is_arabic_rtl)
	var ac_name := cat.get_armor_name(str(ent.get("armor_class", "")), _is_arabic_rtl)

	_lbl_entity_name.text = cat.get_name_for(eid, _is_arabic_rtl)
	_lbl_entity_name.modulate = IronHorizonUiTheme.faction_color(fid).lerp(Color.WHITE, 0.35)

	var badges: Array[String] = [
		eid,
		cat.get_faction_short(fid, _is_arabic_rtl),
		"T%d" % tier,
		domain_str,
		ac_name,
	]
	if bool(ent.get("is_hq", false)):
		badges.append(cat.get_text("HQ_badge", _is_arabic_rtl))
	if bool(ent.get("is_superweapon", false)):
		badges.append(cat.get_text("card_superweapon", _is_arabic_rtl))
	var excl_sc := str(ent.get("exclusive_sub_commander", ""))
	if not excl_sc.is_empty():
		badges.append("%s: %s" % [
			cat.get_text("card_sub_commander", _is_arabic_rtl),
			cat.get_sub_commander_name(excl_sc, _is_arabic_rtl),
		])
	_lbl_entity_badges.text = "  |  ".join(badges)
	_lbl_entity_role.text = cat.get_role_for(eid, _is_arabic_rtl)
	_lbl_entity_tip.text = "%s: %s" % [
		cat.get_text("counter_tip_label", _is_arabic_rtl),
		cat.get_counter_tip(eid, _is_arabic_rtl),
	]


func _populate_stats_card(ent: Dictionary) -> void:
	var cat := _get_catalog()
	_stats_header_lbl.text = cat.get_text("stats_header", _is_arabic_rtl)
	var lines: Array[String] = []
	var hp := int(ent.get("max_hp", 0))
	var shield := int(ent.get("max_shield", 0))
	var hp_text := "%d" % hp
	if shield > 0:
		hp_text += " (+%d %s)" % [shield, cat.get_text("stat_shield", _is_arabic_rtl)]

	var cost := int(ent.get("cost_credits", 0))
	var b_ticks := int(ent.get("build_ticks", 0))
	var b_sec := float(b_ticks) / 20.0

	lines.append("%s: %s   |   %s: $%d   |   %s: %dt (%.1fs)" % [
		cat.get_text("stats_hp", _is_arabic_rtl), hp_text,
		cat.get_text("stats_cost", _is_arabic_rtl), cost,
		cat.get_text("stats_build_time", _is_arabic_rtl), b_ticks, b_sec,
	])

	var kind := str(ent.get("entity_kind", "unit"))
	if kind == "structure":
		var p_net := int(ent.get("power", 0))
		var p_str := ("+%d" % p_net) if p_net >= 0 else ("%d" % p_net)
		var fp: Array = ent.get("footprint_tiles", [1, 1])
		var fp_str := "%dx%d" % [int(fp[0]), int(fp[1])] if fp.size() >= 2 else "1x1"
		var sight := int(ent.get("sight_radius_cm", 0))
		lines.append("%s: %s   |   %s: %s   |   %s: %d cm (%.0fm)" % [
			cat.get_text("stats_power", _is_arabic_rtl), p_str,
			cat.get_text("stats_armor", _is_arabic_rtl), cat.get_armor_name(str(ent.get("armor_class", "")), _is_arabic_rtl),
			cat.get_text("stats_sight", _is_arabic_rtl), sight, float(sight) / 100.0,
		])
		lines.append("%s: %s   |   %s: T%d   |   %s: %dt" % [
			cat.get_text("stat_footprint", _is_arabic_rtl), fp_str,
			cat.get_text("stats_tier", _is_arabic_rtl), int(ent.get("tech_tier", 1)),
			cat.get_text("stat_build_radius", _is_arabic_rtl), int(ent.get("build_radius_tiles", 0)),
		])
	else:
		var spd := int(ent.get("speed_cm_per_sec", 0))
		var sight := int(ent.get("sight_radius_cm", 0))
		var stealth_det := int(ent.get("stealth_detect_radius_cm", 0))
		var squad := int(ent.get("squad_max", 1))
		lines.append("%s: %d cm/s (%.1f m/s)   |   %s: %d cm (%.0fm)   |   %s: %d" % [
			cat.get_text("stats_speed", _is_arabic_rtl), spd, float(spd) / 100.0,
			cat.get_text("stats_sight", _is_arabic_rtl), sight, float(sight) / 100.0,
			cat.get_text("stat_squad", _is_arabic_rtl), squad,
		])
		var extra_det := ("   |   %s: %dcm" % [cat.get_text("stat_detect", _is_arabic_rtl), stealth_det]) if stealth_det > 0 else ""
		lines.append("%s: %s   |   %s: %s (%s)%s" % [
			cat.get_text("stats_armor", _is_arabic_rtl), cat.get_armor_name(str(ent.get("armor_class", "")), _is_arabic_rtl),
			cat.get_text("stats_domain", _is_arabic_rtl), cat.get_domain_name(str(ent.get("domain", "Ground")), _is_arabic_rtl),
			str(ent.get("altitude_band", "Surface")),
			extra_det,
		])

	var weapons: Array = ent.get("weapons", [])
	if not weapons.is_empty():
		var w_parts: Array[String] = []
		for w_var in weapons:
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
				tgts.append("GND")
			if bool(w.get("can_target_low_alt", false)):
				tgts.append("LOW")
			if bool(w.get("can_target_high_alt", false)):
				tgts.append("HIGH")
			var flags := ""
			if bool(w.get("is_ciws", false)):
				flags += " [CIWS]"
			if bool(w.get("clears_cover", false)):
				flags += " [ClearsCover]"
			if int(w.get("emp_pulse_disable_ticks", 0)) > 0:
				flags += " [EMP %dt]" % int(w.get("emp_pulse_disable_ticks", 0))
			w_parts.append("%s: %d dmg / %dt (%.1f %s) @ %dcm [%s]%s" % [
				cat.get_damage_name(dt, _is_arabic_rtl), dmg, cd, dps,
				cat.get_text("stat_dps", _is_arabic_rtl), rng, ",".join(tgts), flags
			])
		lines.append("%s: %s" % [cat.get_text("stats_weapons", _is_arabic_rtl), " ; ".join(w_parts)])
	else:
		lines.append("%s: —" % cat.get_text("stats_weapons", _is_arabic_rtl))

	if ent.has("superweapon_spec") and typeof(ent["superweapon_spec"]) == TYPE_DICTIONARY:
		var sw: Dictionary = ent["superweapon_spec"]
		lines.append("%s: %s | %s | %d | r=%dcm | cd=%dt (%.0fs)" % [
			cat.get_text("card_superweapon", _is_arabic_rtl),
			str(sw.get("pattern", "")),
			cat.get_damage_name(str(sw.get("damage_type", "")), _is_arabic_rtl),
			int(sw.get("impact_damage_hp", 0)),
			int(sw.get("radius_cm", 0)),
			int(sw.get("countdown_ticks", 0)),
			float(int(sw.get("countdown_ticks", 0))) / 20.0,
		])

	if ent.has("active_ability") and typeof(ent["active_ability"]) == TYPE_DICTIONARY:
		var ab: Dictionary = ent["active_ability"]
		lines.append("%s: %s | cd=%dt | r=%dcm | dmg=%d" % [
			cat.get_text("card_ability", _is_arabic_rtl),
			str(ab.get("id", "")),
			int(ab.get("cooldown_ticks", 0)),
			int(ab.get("range_cm", 0)),
			int(ab.get("damage_hp", 0)),
		])

	var traits: Array = ent.get("traits", [])
	var t_strs: Array[String] = []
	for t in traits:
		t_strs.append(str(t))
	lines.append("%s: %s" % [cat.get_text("stats_traits", _is_arabic_rtl), ", ".join(t_strs) if not t_strs.is_empty() else "—"])

	_stats_body_lbl.text = "\n".join(lines)


func _populate_tech_links_card(eid: String, ent: Dictionary) -> void:
	var cat := _get_catalog()
	_tech_header_lbl.text = cat.get_text("tech_header", _is_arabic_rtl)
	for ch in _tech_links_vbox.get_children():
		_tech_links_vbox.remove_child(ch)
		ch.queue_free()

	var prod_ids: Array = ent.get("produced_by", [])
	if not prod_ids.is_empty():
		_add_link_row(cat.get_text("tech_produced_by", _is_arabic_rtl), prod_ids)

	var pre_ids: Array = ent.get("prerequisites", [])
	if not pre_ids.is_empty():
		_add_link_row(cat.get_text("tech_prereqs", _is_arabic_rtl), pre_ids)

	var ext_id := str(ent.get("extends", ""))
	if not ext_id.is_empty():
		_add_link_row(cat.get_text("tech_extends", _is_arabic_rtl), [ext_id])

	var produces := cat.get_produces(eid)
	var unlocks := cat.get_unlocks(eid)
	var combined_unlocks: Array = []
	for p in produces:
		if not combined_unlocks.has(p):
			combined_unlocks.append(p)
	for u in unlocks:
		if not combined_unlocks.has(u):
			combined_unlocks.append(u)
	if not combined_unlocks.is_empty():
		_add_link_row(cat.get_text("tech_unlocks", _is_arabic_rtl), combined_unlocks)

	var variants := cat.get_variants(eid)
	if not variants.is_empty():
		_add_link_row(cat.get_text("card_variants", _is_arabic_rtl), variants)

	var excl_sc := str(ent.get("exclusive_sub_commander", ""))
	if not excl_sc.is_empty():
		var sc_lbl := Label.new()
		sc_lbl.add_theme_font_size_override("font_size", 14)
		sc_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
		sc_lbl.modulate = IronHorizonUiTheme.COLOR_WARNING
		sc_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		sc_lbl.text = "%s: %s — %s" % [
			cat.get_text("card_sub_commander", _is_arabic_rtl),
			cat.get_sub_commander_name(excl_sc, _is_arabic_rtl),
			cat.get_sub_commander_summary(excl_sc, _is_arabic_rtl),
		]
		_tech_links_vbox.add_child(sc_lbl)

	if _tech_links_vbox.get_child_count() == 0:
		var none_lbl := Label.new()
		none_lbl.add_theme_font_size_override("font_size", 14)
		none_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
		none_lbl.text = cat.get_text("card_base_tier_no_prereqs", _is_arabic_rtl)
		_tech_links_vbox.add_child(none_lbl)


func _add_link_row(label_title: String, target_ids: Array) -> void:
	var cat := _get_catalog()
	var row := HFlowContainer.new()
	row.layout_direction = Control.LAYOUT_DIRECTION_RTL if _is_arabic_rtl else Control.LAYOUT_DIRECTION_LTR
	row.add_theme_constant_override("h_separation", 8)
	row.add_theme_constant_override("v_separation", 6)
	_tech_links_vbox.add_child(row)

	var hdr := Label.new()
	hdr.text = "%s:" % label_title
	hdr.custom_minimum_size = Vector2(0.0, 48.0)
	hdr.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	hdr.add_theme_font_size_override("font_size", 14)
	hdr.modulate = IronHorizonUiTheme.COLOR_TEXT_MUTED
	row.add_child(hdr)

	for raw_tid in target_ids:
		var tid := str(raw_tid)
		if not cat.has_entity(tid):
			continue
		var tname := cat.get_name_for(tid, _is_arabic_rtl)
		var captured_tid: String = tid
		var link_btn := _make_codex_button(tname, func(): select_entity(captured_tid))
		link_btn.custom_minimum_size = Vector2(maxf(108.0, link_btn.custom_minimum_size.x), 48.0)
		IronHorizonUiTheme.apply_button(link_btn, "atc", "normal")
		link_btn.modulate = Color(0.54, 0.94, 0.80, 1.0)
		row.add_child(link_btn)


func _populate_counter_card(eid: String, _ent: Dictionary) -> void:
	var cat := _get_catalog()
	_counter_header_lbl.text = cat.get_text("counter_header", _is_arabic_rtl)
	var profile := cat.get_counter_profile(eid)

	var strong_list: Array[String] = []
	for s_var in profile.get("strong_vs", []):
		var s: Dictionary = s_var
		strong_list.append("%s (%s %d%%)" % [
			cat.get_armor_name(str(s["armor_class"]), _is_arabic_rtl),
			cat.get_damage_name(str(s["damage_type"]), _is_arabic_rtl),
			int(s["pct"]),
		])

	var weak_list: Array[String] = []
	for w_var in profile.get("weak_vs", []):
		var w: Dictionary = w_var
		weak_list.append("%s (%d%%)" % [
			cat.get_damage_name(str(w["damage_type"]), _is_arabic_rtl),
			int(w["pct"]),
		])

	var bal := cat.get_balance_matrix()
	var dir_armor: Dictionary = bal.get("directional_armor_bps", {})
	var cover_bps: Dictionary = bal.get("cover_state_bps", {})
	var emp_ticks: Dictionary = bal.get("emp_rules_ticks", {})

	var strong_txt := ", ".join(strong_list) if not strong_list.is_empty() else cat.get_text("card_none", _is_arabic_rtl)
	var weak_txt := ", ".join(weak_list) if not weak_list.is_empty() else cat.get_text("card_none", _is_arabic_rtl)

	var dir_fmt := "%s: %s %d%% | %s %d%% | %s %d%% | %s %d%% | %s -%d%% | EMP %d-%dt" % [
		"الدروع الاتجاهية" if _is_arabic_rtl else "Directional Armor",
		"أمام" if _is_arabic_rtl else "Front", int(dir_armor.get("front", 10000)) / 100,
		"جانب" if _is_arabic_rtl else "Side", int(dir_armor.get("side", 12500)) / 100,
		"خلف" if _is_arabic_rtl else "Rear", int(dir_armor.get("rear", 15000)) / 100,
		"علوي" if _is_arabic_rtl else "Top", int(dir_armor.get("top_attack", 12500)) / 100,
		"تقليل الأنقاض" if _is_arabic_rtl else "Rubble DR", int(cover_bps.get("rubble_dr", 3500)) / 100,
		int(emp_ticks.get("disable_min_ticks", 50)),
		int(emp_ticks.get("disable_max_ticks", 80)),
	]
	var lines: Array[String] = [
		"%s: %s" % [cat.get_text("counter_strong_vs", _is_arabic_rtl), strong_txt],
		"%s: %s" % [cat.get_text("counter_weak_vs", _is_arabic_rtl), weak_txt],
		dir_fmt,
	]
	_counter_body_lbl.text = "\n".join(lines)


func _rebuild_matrix_grid() -> void:
	if _matrix_grid == null:
		return
	for ch in _matrix_grid.get_children():
		_matrix_grid.remove_child(ch)
		ch.queue_free()
	_matrix_cell_count = 0

	var cat := _get_catalog()
	var bal := cat.get_balance_matrix()
	var armor_classes := cat.get_armor_classes()
	var damage_types := cat.get_damage_types()
	var damage_matrix_bps := cat.get_damage_matrix_bps()

	if _matrix_title_lbl != null:
		_matrix_title_lbl.text = cat.get_text("matrix_title", _is_arabic_rtl)
	if _matrix_subtitle_lbl != null:
		var dir_armor: Dictionary = bal.get("directional_armor_bps", {})
		var emp_ticks: Dictionary = bal.get("emp_rules_ticks", {})
		var dir_fmt := "[%s %d%% / %s %d%% / %s %d%% / %s %d%% | EMP %d-%dt]" % [
			"أمام" if _is_arabic_rtl else "Front", int(dir_armor.get("front", 10000)) / 100,
			"جانب" if _is_arabic_rtl else "Side", int(dir_armor.get("side", 12500)) / 100,
			"خلف" if _is_arabic_rtl else "Rear", int(dir_armor.get("rear", 15000)) / 100,
			"علوي" if _is_arabic_rtl else "Top", int(dir_armor.get("top_attack", 12500)) / 100,
			int(emp_ticks.get("disable_min_ticks", 50)),
			int(emp_ticks.get("disable_max_ticks", 80)),
		]
		_matrix_subtitle_lbl.text = "%s  %s" % [cat.get_text("matrix_subtitle", _is_arabic_rtl), dir_fmt]
	if _matrix_info_lbl != null:
		_matrix_info_lbl.text = ""

	_matrix_grid.columns = armor_classes.size() + 1

	var corner := _make_matrix_header_cell("DMG \\ ARMOR" if not _is_arabic_rtl else "الضرر \\ الدرع")
	_matrix_grid.add_child(corner)

	for ac in armor_classes:
		var captured_ac: String = ac
		var hdr := _make_matrix_header_cell(cat.get_armor_name(ac, _is_arabic_rtl), func():
			if _matrix_info_lbl != null:
				_matrix_info_lbl.text = "%s — %s" % [
					cat.get_armor_name(captured_ac, _is_arabic_rtl),
					cat.get_armor_summary(captured_ac, _is_arabic_rtl),
				]
		)
		_matrix_grid.add_child(hdr)

	for dt in damage_types:
		var captured_dt: String = dt
		var row_hdr := _make_matrix_header_cell(cat.get_damage_name(dt, _is_arabic_rtl), func():
			if _matrix_info_lbl != null:
				_matrix_info_lbl.text = "%s — %s" % [
					cat.get_damage_name(captured_dt, _is_arabic_rtl),
					cat.get_damage_tip(captured_dt, _is_arabic_rtl),
				]
		)
		_matrix_grid.add_child(row_hdr)

		var row_arr: Array = damage_matrix_bps.get(dt, [])
		for col_idx in range(armor_classes.size()):
			var bps := int(row_arr[col_idx]) if col_idx < row_arr.size() else 10000
			var cell := _make_matrix_value_cell(bps)
			_matrix_grid.add_child(cell)
			_matrix_cell_count += 1


func _make_matrix_header_cell(title: String, on_click: Callable = Callable()) -> Button:
	var btn := Button.new()
	btn.text = title
	btn.custom_minimum_size = Vector2(120.0, 48.0)
	btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	btn.focus_mode = Control.FOCUS_NONE
	btn.add_theme_font_size_override("font_size", 13)
	btn.add_theme_stylebox_override("normal", IronHorizonUiTheme.panel_style("card"))
	btn.modulate = Color(0.84, 0.94, 1.0, 1.0)
	if on_click.is_valid():
		btn.pressed.connect(on_click)
	return btn


func _make_matrix_value_cell(bps: int) -> PanelContainer:
	var pct := int(bps / 100)
	var panel := PanelContainer.new()
	panel.custom_minimum_size = Vector2(88.0, 48.0)
	panel.size_flags_horizontal = Control.SIZE_EXPAND_FILL

	var sb := IronHorizonUiTheme.panel_style("chip")
	var col_txt := Color(0.88, 0.92, 0.98, 1.0)
	if bps >= 12500:
		sb.bg_color = Color(0.14, 0.38, 0.22, 0.94)
		sb.border_color = IronHorizonUiTheme.COLOR_SUCCESS
		col_txt = Color(0.68, 1.0, 0.78, 1.0)
	elif bps <= 6500:
		sb.bg_color = Color(0.42, 0.14, 0.14, 0.94)
		sb.border_color = IronHorizonUiTheme.COLOR_DANGER
		col_txt = Color(1.0, 0.74, 0.68, 1.0)
	panel.add_theme_stylebox_override("panel", sb)

	var lbl := Label.new()
	lbl.text = "%d%%" % pct
	lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	lbl.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	lbl.modulate = col_txt
	lbl.add_theme_font_size_override("font_size", 14)
	panel.add_child(lbl)
	return panel


func _make_codex_button(text: String, on_pressed: Callable) -> Button:
	var btn := Button.new()
	btn.text = text
	btn.custom_minimum_size = Vector2(48.0, 48.0)
	IronHorizonUiTheme.apply_button(btn, "", "normal")
	btn.add_theme_font_size_override("font_size", 14)
	btn.pressed.connect(on_pressed)
	return btn
