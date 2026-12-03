class_name IronHorizonUiTheme
extends RefCounted

## Tactical Command UI Theme & Reusable Widget Factory.
##
## - Dark-steel bevelled military aesthetic with faction accents:
##   ATC = cyan, VID = amber/orange, HFS = industrial gold.
## - Strict Nearest-Neighbor pixel portraits (hull + turret layered).
## - Enforces >= 48x48dp touch targets and Godot 4.4.1 RTL safety
##   (`HORIZONTAL_ALIGNMENT_LEFT` inside `LAYOUT_DIRECTION_RTL`).

const COLOR_BG_DEEP: Color = Color(0.045, 0.068, 0.102, 0.96)
const COLOR_BG_PANEL: Color = Color(0.068, 0.098, 0.145, 0.94)
const COLOR_BG_HEADER: Color = Color(0.088, 0.128, 0.188, 0.97)
const COLOR_BG_CARD: Color = Color(0.082, 0.118, 0.175, 0.95)
const COLOR_BG_CHIP: Color = Color(0.110, 0.155, 0.225, 0.92)
const COLOR_BG_PORTRAIT: Color = Color(0.038, 0.058, 0.090, 1.0)

const COLOR_BORDER_STEEL: Color = Color(0.24, 0.36, 0.50, 0.88)
const COLOR_TEXT_PRIMARY: Color = Color(0.92, 0.96, 1.00, 1.0)
const COLOR_TEXT_MUTED: Color = Color(0.66, 0.76, 0.88, 1.0)
const COLOR_TEXT_COST: Color = Color(0.98, 0.84, 0.36, 1.0)
const COLOR_SUCCESS: Color = Color(0.32, 0.88, 0.52, 1.0)
const COLOR_WARNING: Color = Color(0.98, 0.74, 0.24, 1.0)
const COLOR_DANGER: Color = Color(0.96, 0.34, 0.30, 1.0)

const FACTION_PALETTE: Dictionary = {
	"atc": Color(0.22, 0.74, 0.97, 1.0),
	"vid": Color(0.98, 0.45, 0.09, 1.0),
	"hfs": Color(0.92, 0.70, 0.03, 1.0),
	"neutral": Color(0.58, 0.68, 0.80, 1.0),
	"all": Color(0.58, 0.68, 0.80, 1.0),
}


static func faction_color(code: String) -> Color:
	var norm := code.to_lower()
	return FACTION_PALETTE.get(norm, FACTION_PALETTE["neutral"]) as Color


static func title_font_size(ui_scale: float = 1.0) -> int:
	return int(round(20.0 * lerpf(1.0, clampf(ui_scale, 0.85, 2.0), 0.50)))


static func header_font_size(ui_scale: float = 1.0) -> int:
	return int(round(16.0 * lerpf(1.0, clampf(ui_scale, 0.85, 2.0), 0.50)))


static func body_font_size(ui_scale: float = 1.0) -> int:
	return int(round(14.0 * lerpf(1.0, clampf(ui_scale, 0.85, 2.0), 0.50)))


static func small_font_size(ui_scale: float = 1.0) -> int:
	return int(round(12.0 * lerpf(1.0, clampf(ui_scale, 0.85, 2.0), 0.45)))


static func panel_style(kind: String = "panel", faction: String = "") -> StyleBoxFlat:
	var sb := StyleBoxFlat.new()
	var accent := faction_color(faction) if not faction.is_empty() else COLOR_BORDER_STEEL
	var norm := kind.to_lower()

	match norm:
		"modal":
			sb.bg_color = COLOR_BG_DEEP
			sb.border_color = accent.lerp(Color.WHITE, 0.12)
			sb.border_width_top = 3
			sb.border_width_left = 2
			sb.border_width_right = 2
			sb.border_width_bottom = 2
			sb.corner_radius_top_left = 6
			sb.corner_radius_top_right = 2
			sb.corner_radius_bottom_right = 6
			sb.corner_radius_bottom_left = 2
			sb.set_content_margin_all(12)
		"header":
			sb.bg_color = COLOR_BG_HEADER
			sb.border_color = accent
			sb.border_width_top = 2
			sb.border_width_bottom = 2
			sb.border_width_left = 1
			sb.border_width_right = 1
			sb.corner_radius_top_left = 4
			sb.corner_radius_top_right = 2
			sb.corner_radius_bottom_right = 4
			sb.corner_radius_bottom_left = 2
			sb.content_margin_left = 10
			sb.content_margin_right = 10
			sb.content_margin_top = 6
			sb.content_margin_bottom = 6
		"card":
			sb.bg_color = COLOR_BG_CARD
			sb.border_color = accent.lerp(COLOR_BORDER_STEEL, 0.45)
			sb.border_width_top = 2
			sb.border_width_left = 2
			sb.border_width_right = 1
			sb.border_width_bottom = 1
			sb.corner_radius_top_left = 5
			sb.corner_radius_top_right = 2
			sb.corner_radius_bottom_right = 5
			sb.corner_radius_bottom_left = 2
			sb.set_content_margin_all(10)
		"chip":
			sb.bg_color = COLOR_BG_CHIP
			sb.border_color = accent.lerp(COLOR_BORDER_STEEL, 0.35)
			sb.set_border_width_all(1)
			sb.set_corner_radius_all(3)
			sb.content_margin_left = 8
			sb.content_margin_right = 8
			sb.content_margin_top = 4
			sb.content_margin_bottom = 4
		"portrait":
			sb.bg_color = COLOR_BG_PORTRAIT.lerp(accent, 0.08)
			sb.border_color = accent.lerp(Color.WHITE, 0.15)
			sb.border_width_top = 2
			sb.border_width_left = 2
			sb.border_width_right = 2
			sb.border_width_bottom = 2
			sb.corner_radius_top_left = 4
			sb.corner_radius_top_right = 2
			sb.corner_radius_bottom_right = 4
			sb.corner_radius_bottom_left = 2
			sb.set_content_margin_all(4)
		_:
			# "panel" default
			sb.bg_color = COLOR_BG_PANEL
			sb.border_color = accent.lerp(COLOR_BORDER_STEEL, 0.40)
			sb.border_width_top = 2
			sb.border_width_left = 1
			sb.border_width_right = 1
			sb.border_width_bottom = 2
			sb.corner_radius_top_left = 4
			sb.corner_radius_top_right = 2
			sb.corner_radius_bottom_right = 4
			sb.corner_radius_bottom_left = 2
			sb.set_content_margin_all(8)
	return sb


static func button_styles(faction: String = "") -> Dictionary:
	var accent := faction_color(faction) if not faction.is_empty() else Color(0.32, 0.68, 0.92, 1.0)
	return {
		"normal": _make_btn_style(
			Color(0.105, 0.148, 0.215, 0.95),
			accent.lerp(COLOR_BORDER_STEEL, 0.55),
			1, 2
		),
		"hover": _make_btn_style(
			Color(0.145, 0.205, 0.295, 0.98),
			accent.lerp(Color.WHITE, 0.20),
			2, 2
		),
		"pressed": _make_btn_style(
			accent.lerp(Color(0.06, 0.09, 0.14, 1.0), 0.72),
			accent.lerp(Color.WHITE, 0.35),
			2, 2
		),
		"active": _make_btn_style(
			accent.lerp(Color(0.08, 0.12, 0.18, 0.98), 0.74),
			accent.lerp(Color.WHITE, 0.25),
			2, 3
		),
		"disabled": _make_btn_style(
			Color(0.075, 0.095, 0.128, 0.78),
			Color(0.20, 0.24, 0.30, 0.65),
			1, 1
		),
		"locked": _make_btn_style(
			Color(0.085, 0.088, 0.115, 0.86),
			Color(0.38, 0.26, 0.28, 0.80),
			1, 1
		),
		"insufficient": _make_btn_style(
			Color(0.155, 0.088, 0.095, 0.92),
			COLOR_DANGER.lerp(Color(0.55, 0.20, 0.20, 1.0), 0.35),
			1, 2
		),
	}


static func _make_btn_style(bg: Color, border: Color, side_w: int, top_w: int) -> StyleBoxFlat:
	var sb := StyleBoxFlat.new()
	sb.bg_color = bg
	sb.border_color = border
	sb.border_width_top = top_w
	sb.border_width_left = side_w
	sb.border_width_right = side_w
	sb.border_width_bottom = side_w
	sb.corner_radius_top_left = 4
	sb.corner_radius_top_right = 2
	sb.corner_radius_bottom_right = 4
	sb.corner_radius_bottom_left = 2
	sb.content_margin_left = 8
	sb.content_margin_right = 8
	sb.content_margin_top = 6
	sb.content_margin_bottom = 6
	return sb


static func apply_button(btn: Button, faction: String = "", state: String = "normal") -> void:
	if btn == null:
		return
	var styles := button_styles(faction)
	var norm_state := state.to_lower()
	var normal_sb: StyleBoxFlat = styles.get(norm_state, styles["normal"]) as StyleBoxFlat
	btn.add_theme_stylebox_override("normal", normal_sb)
	btn.add_theme_stylebox_override("hover", styles["hover"] if norm_state == "normal" or norm_state == "active" else normal_sb)
	btn.add_theme_stylebox_override("pressed", styles["pressed"] if norm_state == "normal" or norm_state == "active" else normal_sb)
	btn.add_theme_stylebox_override("disabled", styles["disabled"])
	btn.add_theme_stylebox_override("focus", StyleBoxEmpty.new())
	btn.focus_mode = Control.FOCUS_NONE

	match norm_state:
		"active":
			btn.add_theme_color_override("font_color", Color.WHITE)
		"disabled", "locked":
			btn.add_theme_color_override("font_color", Color(0.58, 0.62, 0.70, 0.90))
		"insufficient":
			btn.add_theme_color_override("font_color", Color(1.0, 0.72, 0.68, 1.0))
		_:
			btn.add_theme_color_override("font_color", COLOR_TEXT_PRIMARY)


static func apply_portrait_layers(
	box_size: Vector2,
	hull_rect: TextureRect,
	turret_rect: TextureRect,
	layers: Dictionary,
	max_zoom: int = 5
) -> void:
	if hull_rect == null:
		return
	if not bool(layers.get("ok", false)):
		hull_rect.texture = null
		if turret_rect != null:
			turret_rect.texture = null
			turret_rect.visible = false
		return

	var hull_tex := layers.get("hull_tex") as Texture2D
	var h_rect: Rect2i = layers.get("rect", Rect2i())
	var has_turret := bool(layers.get("has_turret", false))
	var t_rect: Rect2i = layers.get("turret_rect", Rect2i())

	hull_rect.texture = hull_tex
	hull_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	hull_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	hull_rect.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED

	var max_w := maxi(h_rect.size.x, t_rect.size.x if has_turret else 1)
	var max_h := maxi(h_rect.size.y, t_rect.size.y if has_turret else 1)
	var zoom := clampi(
		mini(int(floor(box_size.x / float(maxi(1, max_w)))), int(floor(box_size.y / float(maxi(1, max_h))))),
		1,
		maxi(1, max_zoom)
	)
	var draw_scale := float(zoom)
	if float(max_w) > box_size.x or float(max_h) > box_size.y:
		draw_scale = minf(box_size.x / float(maxi(1, max_w)), box_size.y / float(maxi(1, max_h)))

	var hull_draw_sz := Vector2(float(h_rect.size.x) * draw_scale, float(h_rect.size.y) * draw_scale)
	var hull_pos := (box_size - hull_draw_sz) * 0.5
	hull_rect.position = hull_pos
	hull_rect.size = hull_draw_sz

	if turret_rect != null:
		if has_turret and layers.get("turret_tex") != null:
			var h_piv_x := int(layers.get("piv_x", 0))
			var h_piv_y := int(layers.get("piv_y", 0))
			var t_piv_x := int(layers.get("turret_piv_x", 0))
			var t_piv_y := int(layers.get("turret_piv_y", 0))
			turret_rect.texture = layers.get("turret_tex") as Texture2D
			turret_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
			turret_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
			turret_rect.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
			turret_rect.visible = true

			var hull_pivot_in_box := hull_pos + Vector2(
				(float(h_rect.size.x) * 0.5 + float(h_piv_x)) * draw_scale,
				(float(h_rect.size.y) * 0.5 + float(h_piv_y)) * draw_scale
			)
			var tur_pivot_local := Vector2(
				(float(t_rect.size.x) * 0.5 + float(t_piv_x)) * draw_scale,
				(float(t_rect.size.y) * 0.5 + float(t_piv_y)) * draw_scale
			)
			turret_rect.position = hull_pivot_in_box - tur_pivot_local
			turret_rect.size = Vector2(float(t_rect.size.x) * draw_scale, float(t_rect.size.y) * draw_scale)
		else:
			turret_rect.visible = false
			turret_rect.texture = null


static func make_entity_button(
	entity_id: String,
	catalog: IronHorizonEntityCatalog,
	rtl: bool,
	opts: Dictionary = {}
) -> Button:
	var ent: Dictionary = catalog.get_entity(entity_id) if catalog != null else {}
	var fid := str(opts.get("faction", ent.get("faction_id", "atc")))
	var state := str(opts.get("state", "normal"))
	var queue_count := int(opts.get("queue_count", 0))
	var ui_scale := clampf(float(opts.get("ui_scale", 1.0)), 0.85, 2.0)
	var compact := bool(opts.get("compact", false))
	var show_info := bool(opts.get("show_info_button", true))

	var btn := Button.new()
	btn.name = "EntityBtn_" + entity_id
	btn.text = ""
	btn.clip_contents = true
	var default_min := Vector2(96.0, 56.0) if compact else Vector2(148.0, 62.0)
	var requested_min: Vector2 = opts.get("min_size", default_min * lerpf(1.0, ui_scale, 0.35))
	btn.custom_minimum_size = Vector2(maxf(48.0, requested_min.x), maxf(48.0, requested_min.y))
	apply_button(btn, fid, state)

	btn.set_meta("entity_id", entity_id)
	btn.set_meta("faction_id", fid)

	var dir := Control.LAYOUT_DIRECTION_RTL if rtl else Control.LAYOUT_DIRECTION_LTR
	var margin := MarginContainer.new()
	margin.name = "ContentMargin"
	margin.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	margin.mouse_filter = Control.MOUSE_FILTER_IGNORE
	margin.layout_direction = dir
	margin.add_theme_constant_override("margin_left", 4)
	margin.add_theme_constant_override("margin_right", 4)
	margin.add_theme_constant_override("margin_top", 3)
	margin.add_theme_constant_override("margin_bottom", 3)
	btn.add_child(margin)

	var row := HBoxContainer.new()
	row.name = "ContentRow"
	row.mouse_filter = Control.MOUSE_FILTER_IGNORE
	row.layout_direction = dir
	row.add_theme_constant_override("separation", 6)
	margin.add_child(row)

	# Portrait Box (hull + turret Nearest-Neighbor)
	var portrait_sz := Vector2(36.0, 36.0) if compact else Vector2(44.0, 44.0)
	var portrait_box := Control.new()
	portrait_box.name = "PortraitBox"
	portrait_box.custom_minimum_size = portrait_sz
	portrait_box.size = portrait_sz
	portrait_box.clip_contents = true
	portrait_box.mouse_filter = Control.MOUSE_FILTER_IGNORE
	portrait_box.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	row.add_child(portrait_box)

	var hull_rect := TextureRect.new()
	hull_rect.name = "PortraitHull"
	hull_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	portrait_box.add_child(hull_rect)

	var turret_rect := TextureRect.new()
	turret_rect.name = "PortraitTurret"
	turret_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	turret_rect.visible = false
	portrait_box.add_child(turret_rect)

	if catalog != null:
		var layers := catalog.get_portrait_layers(entity_id)
		apply_portrait_layers(portrait_sz, hull_rect, turret_rect, layers, 2)

	# Text Column (Short Localized Name + Cost Chip)
	var text_col := VBoxContainer.new()
	text_col.name = "TextCol"
	text_col.mouse_filter = Control.MOUSE_FILTER_IGNORE
	text_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	text_col.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	text_col.layout_direction = dir
	text_col.add_theme_constant_override("separation", 1)
	row.add_child(text_col)

	var name_lbl := Label.new()
	name_lbl.name = "NameLabel"
	name_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	name_lbl.text = catalog.get_name_for(entity_id, rtl) if catalog != null else entity_id
	name_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	name_lbl.clip_text = true
	name_lbl.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	name_lbl.add_theme_font_size_override("font_size", small_font_size(ui_scale))
	name_lbl.modulate = COLOR_TEXT_PRIMARY
	text_col.add_child(name_lbl)

	var meta_row := HBoxContainer.new()
	meta_row.name = "MetaRow"
	meta_row.mouse_filter = Control.MOUSE_FILTER_IGNORE
	meta_row.layout_direction = dir
	meta_row.add_theme_constant_override("separation", 4)
	text_col.add_child(meta_row)

	var cost := int(ent.get("cost_credits", ent.get("cost", 0)))
	var cost_lbl := Label.new()
	cost_lbl.name = "CostLabel"
	cost_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	cost_lbl.text = "$%d" % cost if cost > 0 else "—"
	cost_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	cost_lbl.add_theme_font_size_override("font_size", maxi(10, small_font_size(ui_scale) - 1))
	cost_lbl.modulate = COLOR_DANGER if state == "insufficient" else COLOR_TEXT_COST
	meta_row.add_child(cost_lbl)

	var queue_lbl := Label.new()
	queue_lbl.name = "QueueBadge"
	queue_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	queue_lbl.text = "x%d" % queue_count if queue_count > 0 else ""
	queue_lbl.visible = queue_count > 0
	queue_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	queue_lbl.add_theme_font_size_override("font_size", maxi(10, small_font_size(ui_scale) - 1))
	queue_lbl.modulate = faction_color(fid).lerp(Color.WHITE, 0.35)
	meta_row.add_child(queue_lbl)

	var state_lbl := Label.new()
	state_lbl.name = "StateBadge"
	state_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	state_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	state_lbl.add_theme_font_size_override("font_size", maxi(9, small_font_size(ui_scale) - 2))
	state_lbl.visible = false
	if state == "locked":
		state_lbl.text = catalog.get_text("locked", rtl) if catalog != null else "LOCK"
		state_lbl.modulate = COLOR_WARNING
		state_lbl.visible = true
	meta_row.add_child(state_lbl)

	# Small (i) Info Affordance
	if show_info:
		var info_btn := Button.new()
		info_btn.name = "InfoAffordance"
		info_btn.text = "i"
		info_btn.focus_mode = Control.FOCUS_NONE
		info_btn.custom_minimum_size = Vector2(26.0, 26.0)
		info_btn.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		info_btn.add_theme_font_size_override("font_size", 11)
		info_btn.add_theme_stylebox_override("normal", panel_style("chip", fid))
		info_btn.add_theme_stylebox_override("hover", panel_style("header", fid))
		info_btn.add_theme_stylebox_override("pressed", panel_style("header", fid))
		info_btn.add_theme_color_override("font_color", faction_color(fid).lerp(Color.WHITE, 0.40))
		row.add_child(info_btn)
		btn.set_meta("info_button", info_btn)
		var on_info_cb: Variant = opts.get("on_info_pressed", Callable())
		if on_info_cb is Callable and (on_info_cb as Callable).is_valid():
			info_btn.pressed.connect(on_info_cb as Callable)

	var on_pressed_cb: Variant = opts.get("on_pressed", Callable())
	if on_pressed_cb is Callable and (on_pressed_cb as Callable).is_valid():
		btn.pressed.connect(on_pressed_cb as Callable)

	btn.set_meta("cost_label", cost_lbl)
	btn.set_meta("queue_badge", queue_lbl)
	btn.set_meta("state_badge", state_lbl)
	return btn


static func update_entity_button_state(
	btn: Button,
	faction: String,
	state: String,
	queue_count: int = 0,
	locked_text: String = ""
) -> void:
	if btn == null:
		return
	apply_button(btn, faction, state)
	var cost_lbl := btn.get_meta("cost_label", null) as Label
	if cost_lbl != null:
		cost_lbl.modulate = COLOR_DANGER if state == "insufficient" else COLOR_TEXT_COST
	var queue_lbl := btn.get_meta("queue_badge", null) as Label
	if queue_lbl != null:
		queue_lbl.text = "x%d" % queue_count if queue_count > 0 else ""
		queue_lbl.visible = queue_count > 0
	var state_lbl := btn.get_meta("state_badge", null) as Label
	if state_lbl != null:
		if state == "locked":
			if not locked_text.is_empty():
				state_lbl.text = locked_text
			state_lbl.modulate = COLOR_WARNING
			state_lbl.visible = true
		else:
			state_lbl.visible = false
