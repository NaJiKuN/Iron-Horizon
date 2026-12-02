class_name IronHorizonCodexController
extends Control

## Data-Driven 2D Tactical Codex (M09c — Pillar 2).
##
## - ZERO hardcoded unit/structure tables: dynamically parses `data/factions/{atc,vid,hfs}.json`,
##   `data/balance_matrix.json`, `data/asset_manifest.json`, and `data/i18n/{en,ar}.json`.
## - Resolves `"extends"` unit inheritance & `"extends_visual_hull"` asset inheritance.
## - Extracts crisp `Nearest-Neighbor` pixel portraits from `pixel_pack.pck` (or `res://` `.ctex`)
##   via the `2048x2 FORMAT_RGBA8 FrameRect LUT` (`0` blur, `0` extra atlas re-uploads,
##   layered hull + turret `AtlasTexture`s).
## - Supports full `EN (LTR)` and `AR (RTL)` mirroring, clickable Tech Tree cross-links,
##   dynamic `7x8` counter matchups, and `>= 48x48` touch targets.

const FACTION_CODES: PackedStringArray = ["atc", "vid", "hfs"]
const PIXEL_PACK_RES_PATH: String = "res://android/build/pad_pixel_pack/src/main/assets/pixel_pack.pck"

const FACTION_COLORS: Dictionary = {
	"all": Color(0.58, 0.68, 0.80, 1.0),
	"atc": Color(0.22, 0.74, 0.97, 1.0),
	"vid": Color(0.98, 0.45, 0.09, 1.0),
	"hfs": Color(0.92, 0.70, 0.03, 1.0),
}

const FALLBACK_UI_EN: Dictionary = {
	"codex_btn": "CDX",
	"codex_title": "TACTICAL CODEX",
	"tab_units": "UNITS",
	"tab_structures": "STRUCTURES",
	"tab_matrix": "7x8 MATRIX",
	"filter_all": "ALL",
	"search_placeholder": "Filter by name, ID, or trait...",
	"stats_header": "COMBAT & ECONOMY TELEMETRY",
	"stats_hp": "HP",
	"stats_cost": "COST",
	"stats_build_time": "BUILD",
	"stats_power": "POWER",
	"stats_speed": "SPEED",
	"stats_sight": "SIGHT",
	"stats_armor": "ARMOR",
	"stats_domain": "DOMAIN",
	"stats_tier": "TIER",
	"stats_weapons": "WEAPONS",
	"stats_traits": "TRAITS",
	"tech_header": "TECH TREE & PRODUCTION LINKS",
	"tech_produced_by": "PRODUCED BY",
	"tech_prereqs": "PREREQUISITES",
	"tech_extends": "EXTENDS HULL",
	"tech_unlocks": "PRODUCES / UNLOCKS",
	"counter_header": "7x8 COUNTER MATCHUPS",
	"counter_strong_vs": "STRONG VS (>=120%)",
	"counter_weak_vs": "VULNERABLE TO (>=125%)",
	"counter_tip_label": "TACTICAL TIP",
	"matrix_title": "7x8 DAMAGE vs ARMOR COUNTER MATRIX",
	"matrix_subtitle": "Multipliers in % (100% = 10000 bps). Green >= 125% advantage | Red <= 65% resisted.",
	"close_codex": "X",
	"domain_ground": "Ground",
	"domain_amphibious": "Amphibious",
	"domain_naval": "Naval",
	"domain_air": "Air",
	"HQ_badge": "HQ",
}

const FALLBACK_UI_AR: Dictionary = {
	"codex_btn": "موسوعة",
	"codex_title": "الموسوعة التكتيكية",
	"tab_units": "الوحدات",
	"tab_structures": "المنشآت",
	"tab_matrix": "مصفوفة 7×8",
	"filter_all": "الكل",
	"search_placeholder": "ابحث بالاسم أو المعرّف...",
	"stats_header": "البيانات القتالية والاقتصادية",
	"stats_hp": "الصحة",
	"stats_cost": "التكلفة",
	"stats_build_time": "البناء",
	"stats_power": "الطاقة",
	"stats_speed": "السرعة",
	"stats_sight": "الرؤية",
	"stats_armor": "الدرع",
	"stats_domain": "النطاق",
	"stats_tier": "المستوى",
	"stats_weapons": "الأسلحة",
	"stats_traits": "السمات",
	"tech_header": "شجرة التقنية والروابط",
	"tech_produced_by": "يُنتج في",
	"tech_prereqs": "المتطلبات",
	"tech_extends": "يعتمد على",
	"tech_unlocks": "يُنتج / يفتح",
	"counter_header": "تحليل المواجهات 7×8",
	"counter_strong_vs": "قوي ضد (>=120%)",
	"counter_weak_vs": "ضعيف أمام (>=125%)",
	"counter_tip_label": "نصيحة تكتيكية",
	"matrix_title": "مصفوفة الضرر مقابل الدروع (7×8)",
	"matrix_subtitle": "المضاعفات بالنسبة المئوية. أخضر >= 125% تفوق | أحمر <= 65% مقاومة عالية.",
	"close_codex": "إغلاق",
	"domain_ground": "بري",
	"domain_amphibious": "برمائي",
	"domain_naval": "بحري",
	"domain_air": "جوي",
	"HQ_badge": "مقر",
}

const FALLBACK_FACTIONS_EN: Dictionary = {
	"atc": {"name": "Aegis Tactical Coalition", "short": "ATC", "summary": "Precision Helion beams, CIWS defense, and high-altitude airpower."},
	"vid": {"name": "Vanguard Iron Directorate", "short": "VID", "summary": "Heavy glacis armor, Arc-Rail cannons, and thermobaric siege firepower."},
	"hfs": {"name": "Horizon Frontier Syndicate", "short": "HFS", "summary": "Subterranean TBM ambushes, FPV drone swarms, and salvage mobility."},
}

const FALLBACK_FACTIONS_AR: Dictionary = {
	"atc": {"name": "تحالف الدرع التكتيكي", "short": "ATC", "summary": "أشعة هيليون الدقيقة، دفاع جوي متقدم، وسيادة جوية."},
	"vid": {"name": "مديرية الحديد الطليعية", "short": "VID", "summary": "دروع ثقيلة، مدافع قوسية، وقصف حراري ساحق."},
	"hfs": {"name": "اتحاد آفاق الحدود", "short": "HFS", "summary": "أنفاق حفر هجومية، أسراب مسيّرات، ومناورة سريعة."},
}

const FALLBACK_ARMOR_EN: Dictionary = {
	"Infantry_Unarmored": {"name": "Infantry", "summary": "Squad-based foot soldiers; use rubble and garrisons for cover."},
	"Light_Vehicle_Drone": {"name": "Light Vehicle", "summary": "Fast APCs, rovers, and recon hulls; weak to autocannons and AP."},
	"Heavy_Armor": {"name": "Heavy Armor", "summary": "MBTs and tier-3 colossi; weak on side/rear flanks and to top-attack ATGMs."},
	"Aircraft_Light_Air": {"name": "Aircraft", "summary": "Low/high altitude gunships and jets; countered by SAMs and CIWS."},
	"Naval_Hull": {"name": "Naval Hull", "summary": "Surface warships; vulnerable to AP shells, ATGMs, and Helion beams."},
	"Structure_Light": {"name": "Light Structure", "summary": "Power plants, refineries, and support hubs."},
	"Structure_Reinforced": {"name": "Reinforced Structure", "summary": "Command HQs, bunkers, and turrets; vulnerable to siege artillery."},
}

const FALLBACK_ARMOR_AR: Dictionary = {
	"Infantry_Unarmored": {"name": "مشاة خفيفة", "summary": "فرق مشاة سريعة؛ تستفيد من الأنقاض والمباني المدنية."},
	"Light_Vehicle_Drone": {"name": "مركبة خفيفة", "summary": "ناقلات وعربات استطلاع؛ ضعيفة أمام المدافع الآلية."},
	"Heavy_Armor": {"name": "درع ثقيل", "summary": "دبابات قتالية وعملاقة؛ حساسة للالتفاف والصواريخ العلوية."},
	"Aircraft_Light_Air": {"name": "طيران", "summary": "مروحيات ومقاتلات؛ تُصد بصواريخ الدفاع الجوي."},
	"Naval_Hull": {"name": "هيكل بحري", "summary": "سفن قتالية وحاملات؛ تتأثر بالصواريخ والطاقة."},
	"Structure_Light": {"name": "منشأة خفيفة", "summary": "محطات طاقة ومصافٍ ومراكز دعم."},
	"Structure_Reinforced": {"name": "منشأة محصّنة", "summary": "مقرات قيادة وتحصينات؛ ضعيفة أمام مدفعية الحصار."},
}

const FALLBACK_DAMAGE_EN: Dictionary = {
	"SmallArms_MG": {"name": "Small Arms MG", "counter_tip": "High vs infantry; heavily resisted by armor."},
	"AutoCannon_CIWS": {"name": "Autocannon / CIWS", "counter_tip": "Shreds light vehicles, drones, and gunships."},
	"AT_Kinetic_AP": {"name": "AT Kinetic AP", "counter_tip": "Core anti-tank and anti-ship armor piercing."},
	"ATGM_TopAttack": {"name": "ATGM Top-Attack", "counter_tip": "Bypasses thick front glacis against heavy armor."},
	"Flak_SAM_AA": {"name": "Flak / SAM AA", "counter_tip": "Dedicated anti-aircraft missile and flak fire."},
	"Artillery_HE_Siege": {"name": "Artillery HE Siege", "counter_tip": "Long-range anti-structure and anti-infantry bombardment."},
	"Thermobaric_Hazmat": {"name": "Thermobaric / Hazmat", "counter_tip": "Clears cover and infantry; area denial hazard."},
	"Helion_Arc_Energy": {"name": "Helion / Arc Energy", "counter_tip": "High energy damage vs heavy armor and structures."},
}

const FALLBACK_DAMAGE_AR: Dictionary = {
	"SmallArms_MG": {"name": "أسلحة خفيفة", "counter_tip": "فعّالة ضد المشاة وضعيفة ضد الدروع."},
	"AutoCannon_CIWS": {"name": "مدفع آلي / CIWS", "counter_tip": "يمزق المركبات الخفيفة والمسيّرات والمروحيات."},
	"AT_Kinetic_AP": {"name": "قذيفة خارقة للدروع", "counter_tip": "مضادة للدبابات الثقيلة والسفن."},
	"ATGM_TopAttack": {"name": "صاروخ موجه علوي", "counter_tip": "يخترق الدروع الثقيلة من الأعلى."},
	"Flak_SAM_AA": {"name": "دفاع جوي / سام", "counter_tip": "مضاد مخصص للطائرات والمسيّرات."},
	"Artillery_HE_Siege": {"name": "مدفعية حصار", "counter_tip": "قصف بعيد المدى للمنشآت وتجمعات المشاة."},
	"Thermobaric_Hazmat": {"name": "حراري / كيميائي", "counter_tip": "يمحو التغطية ويفتك بالمشاة والتحصينات."},
	"Helion_Arc_Energy": {"name": "طاقة هيليون / قوسية", "counter_tip": "ضرر طاقي عالٍ ضد الدروع الثقيلة والمنشآت."},
}

static var _s_pixel_pack_mounted: bool = false

var hud_owner: Node = null
var sim_bridge: Node = null

var _data_loaded: bool = false
var _ui_built: bool = false

var _is_arabic_rtl: bool = false
var _is_left_handed: bool = false
var _ui_scale: float = 1.0
var _safe_insets_canvas: Vector4 = Vector4.ZERO

var _active_tab: String = "units"
var _faction_filter: String = "all"
var _search_text: String = ""
var _selected_entity_id: String = ""

# Dynamically parsed data tables (ZERO hardcoded unit/structure stats!)
var _entities_by_id: Dictionary = {}
var _all_unit_ids: PackedStringArray = PackedStringArray()
var _all_structure_ids: PackedStringArray = PackedStringArray()
var _factions_by_id: Dictionary = {}
var _sub_commanders_by_id: Dictionary = {}
var _exclusive_to_sub_cmdr: Dictionary = {}
var _produces_by_struct: Dictionary = {}
var _unlocks_by_struct: Dictionary = {}
var _variants_by_parent: Dictionary = {}

var _balance_matrix: Dictionary = {}
var _armor_classes: Array[String] = []
var _damage_types: Array[String] = []
var _damage_matrix_bps: Dictionary = {}

var _manifest_atlases: Dictionary = {}
var _manifest_entities: Dictionary = {}
var _atlas_cache: Dictionary = {}

var _i18n_en: Dictionary = {}
var _i18n_ar: Dictionary = {}

var _current_portrait_info: Dictionary = {
	"entity_id": "",
	"atlas_id": "",
	"frame_idx": -1,
	"rect": Rect2i(),
	"has_turret": false,
	"ok": false,
}
var _matrix_cell_count: int = 0

# UI Styles & Widgets
var _modal_style: StyleBoxFlat = null
var _card_style: StyleBoxFlat = null
var _portrait_bg_style: StyleBoxFlat = null
var _btn_normal_style: StyleBoxFlat = null
var _btn_active_style: StyleBoxFlat = null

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
var _portrait_hull_tex: AtlasTexture = null
var _portrait_turret_tex: AtlasTexture = null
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

func reload_data_if_needed() -> bool:
	if _data_loaded and _all_unit_ids.size() == 87 and _all_structure_ids.size() == 48:
		return true
	_ensure_pixel_pack_mounted()

	_entities_by_id.clear()
	_all_unit_ids = PackedStringArray()
	_all_structure_ids = PackedStringArray()
	_factions_by_id.clear()
	_sub_commanders_by_id.clear()
	_exclusive_to_sub_cmdr.clear()
	_produces_by_struct.clear()
	_unlocks_by_struct.clear()
	_variants_by_parent.clear()

	# 1. Load i18n JSONs if present (fallback dicts cover pre-merge isolated tests)
	_i18n_en = _parse_json_dict("data/i18n/en.json")
	_i18n_ar = _parse_json_dict("data/i18n/ar.json")

	# 2. Load balance_matrix.json
	_balance_matrix = _parse_json_dict("data/balance_matrix.json")
	_armor_classes.clear()
	for ac in _balance_matrix.get("armor_classes", []):
		_armor_classes.append(str(ac))
	_damage_matrix_bps = _balance_matrix.get("damage_matrix_bps", {})
	_damage_types.clear()
	for dt_key in _damage_matrix_bps.keys():
		_damage_types.append(str(dt_key))

	# 3. Load asset_manifest.json
	var am_doc := _parse_json_dict("data/asset_manifest.json")
	_manifest_atlases = am_doc.get("atlases", {})
	_manifest_entities = am_doc.get("entities", {})
	_atlas_cache.clear()

	# 4. Load & resolve all 3 faction JSONs (`87` units + `48` structures)
	for fc in FACTION_CODES:
		var rel := "data/factions/%s.json" % fc
		var doc := _parse_json_dict(rel)
		var factions_arr: Array = doc.get("factions", [])
		for f_entry in factions_arr:
			if typeof(f_entry) != TYPE_DICTIONARY:
				continue
			var f_dict: Dictionary = f_entry
			var fid := str(f_dict.get("faction_id", fc))
			_factions_by_id[fid] = f_dict

			for sc in f_dict.get("sub_commanders", []):
				if typeof(sc) != TYPE_DICTIONARY:
					continue
				var sc_dict: Dictionary = sc
				var sc_id := str(sc_dict.get("id", ""))
				if not sc_id.is_empty():
					sc_dict["faction_id"] = fid
					_sub_commanders_by_id[sc_id] = sc_dict
					var excl := str(sc_dict.get("exclusive_prototype", ""))
					if not excl.is_empty():
						_exclusive_to_sub_cmdr[excl] = sc_id

			for s_raw in f_dict.get("structures", []):
				if typeof(s_raw) != TYPE_DICTIONARY:
					continue
				var s_dict: Dictionary = (s_raw as Dictionary).duplicate(true)
				var sid := str(s_dict.get("id", ""))
				if sid.is_empty():
					continue
				s_dict["faction_id"] = fid
				s_dict["entity_kind"] = "structure"
				_entities_by_id[sid] = s_dict
				_all_structure_ids.append(sid)

			# First pass for units: raw map for `"extends"` resolution
			var raw_units_map: Dictionary = {}
			var ordered_unit_ids: Array[String] = []
			for u_raw in f_dict.get("units", []):
				if typeof(u_raw) != TYPE_DICTIONARY:
					continue
				var u_dict: Dictionary = u_raw
				var uid := str(u_dict.get("id", ""))
				if not uid.is_empty():
					raw_units_map[uid] = u_dict
					ordered_unit_ids.append(uid)

			for uid in ordered_unit_ids:
				var resolved := _resolve_unit_inheritance(uid, raw_units_map)
				resolved["faction_id"] = fid
				resolved["entity_kind"] = "unit"
				var excl_sc := str(_exclusive_to_sub_cmdr.get(uid, ""))
				if not excl_sc.is_empty():
					resolved["exclusive_sub_commander"] = excl_sc
				_entities_by_id[uid] = resolved
				_all_unit_ids.append(uid)

	# 5. Build reverse Tech Tree links (`Produces`, `Unlocks`, `Variants`)
	for eid in _entities_by_id.keys():
		var ent: Dictionary = _entities_by_id[eid]
		for prod_id_var in ent.get("produced_by", []):
			var prod_id := str(prod_id_var)
			if not _produces_by_struct.has(prod_id):
				_produces_by_struct[prod_id] = []
			(_produces_by_struct[prod_id] as Array).append(eid)
		for pre_id_var in ent.get("prerequisites", []):
			var pre_id := str(pre_id_var)
			if not _unlocks_by_struct.has(pre_id):
				_unlocks_by_struct[pre_id] = []
			(_unlocks_by_struct[pre_id] as Array).append(eid)
		var parent_unit := str(ent.get("extends", ""))
		if not parent_unit.is_empty():
			if not _variants_by_parent.has(parent_unit):
				_variants_by_parent[parent_unit] = []
			(_variants_by_parent[parent_unit] as Array).append(eid)

	_data_loaded = _all_unit_ids.size() == 87 and _all_structure_ids.size() == 48 and not _armor_classes.is_empty() and not _damage_types.is_empty()
	if _selected_entity_id.is_empty() and _all_unit_ids.size() > 0:
		_selected_entity_id = _all_unit_ids[0]
	return _data_loaded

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
	_apply_layout_and_theme()
	_refresh_all_views()

func set_language_rtl(arabic_rtl: bool) -> void:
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

func close_codex() -> void:
	visible = false

func is_codex_open() -> bool:
	return visible

func switch_tab(tab_name: String) -> void:
	var norm := tab_name.to_lower()
	if norm != "units" and norm != "structures" and norm != "matrix":
		norm = "units"
	_active_tab = norm
	_ensure_ui_built()
	reload_data_if_needed()

	if _active_tab == "units":
		var sel_ent: Dictionary = _entities_by_id.get(_selected_entity_id, {})
		if sel_ent.is_empty() or str(sel_ent.get("entity_kind", "")) != "unit":
			var filtered := _get_filtered_ids("unit")
			if filtered.size() > 0:
				_selected_entity_id = filtered[0]
			elif _all_unit_ids.size() > 0:
				_selected_entity_id = _all_unit_ids[0]
	elif _active_tab == "structures":
		var sel_ent: Dictionary = _entities_by_id.get(_selected_entity_id, {})
		if sel_ent.is_empty() or str(sel_ent.get("entity_kind", "")) != "structure":
			var filtered := _get_filtered_ids("structure")
			if filtered.size() > 0:
				_selected_entity_id = filtered[0]
			elif _all_structure_ids.size() > 0:
				_selected_entity_id = _all_structure_ids[0]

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
	if not _entities_by_id.has(entity_id):
		return false
	var ent: Dictionary = _entities_by_id[entity_id]
	var kind := str(ent.get("entity_kind", "unit"))
	_active_tab = "units" if kind == "unit" else "structures"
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
	return _all_unit_ids

func get_codex_structure_ids() -> PackedStringArray:
	reload_data_if_needed()
	return _all_structure_ids

func get_current_portrait_info() -> Dictionary:
	return _current_portrait_info.duplicate(true)

func verify_all_entries_both_locales() -> Dictionary:
	_ensure_ui_built()
	var loaded := reload_data_if_needed()
	var errors: Array[String] = []
	if not loaded:
		errors.append("reload_data_if_needed() failed (units=%d, structures=%d)" % [_all_unit_ids.size(), _all_structure_ids.size()])
	if _all_unit_ids.size() != 87:
		errors.append("Expected 87 units, got %d" % _all_unit_ids.size())
	if _all_structure_ids.size() != 48:
		errors.append("Expected 48 structures, got %d" % _all_structure_ids.size())
	if _armor_classes.size() != 7 or _damage_types.size() != 8:
		errors.append("Expected 7x8 balance matrix, got %dx%d" % [_armor_classes.size(), _damage_types.size()])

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

		for uid in _all_unit_ids:
			if not select_entity(uid):
				errors.append("[%s] select_entity failed for unit '%s'" % [locale_tag, uid])
				continue
			_validate_selected_entry_in_locale(uid, "unit", locale_tag, rtl_mode, errors)
			if not rtl_mode:
				verified_units += 1

		for sid in _all_structure_ids:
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
	_refresh_all_views()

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
	var ent: Dictionary = _entities_by_id.get(eid, {})
	var pinfo := get_current_portrait_info()
	if not bool(pinfo.get("ok", false)):
		errors.append("[%s] Portrait failed for %s '%s': %s" % [locale_tag, kind, eid, str(pinfo)])
	var fidx := int(pinfo.get("frame_idx", -1))
	var prect: Rect2i = pinfo.get("rect", Rect2i())
	if fidx < 0 or fidx > 2047 or prect.size.x <= 0 or prect.size.y <= 0:
		errors.append("[%s] Invalid LUT rect/idx for '%s': idx=%d rect=%s" % [locale_tag, eid, fidx, str(prect)])

	var loc_name := _get_entity_text(eid, "name", is_ar)
	var loc_role := _get_entity_text(eid, "role", is_ar)
	var loc_tip := _get_entity_text(eid, "counter_tip", is_ar)
	if loc_name.is_empty() or loc_role.is_empty() or loc_tip.is_empty():
		errors.append("[%s] Empty localized metadata for '%s'" % [locale_tag, eid])

	if int(ent.get("max_hp", 0)) <= 0:
		errors.append("[%s] Non-positive max_hp for '%s'" % [locale_tag, eid])
	var ac := str(ent.get("armor_class", ""))
	if not _armor_classes.has(ac):
		errors.append("[%s] Unknown armor_class '%s' on '%s'" % [locale_tag, ac, eid])
	for w in ent.get("weapons", []):
		if typeof(w) == TYPE_DICTIONARY:
			var dt := str((w as Dictionary).get("damage_type", ""))
			if not _damage_matrix_bps.has(dt):
				errors.append("[%s] Unknown damage_type '%s' on '%s'" % [locale_tag, dt, eid])

	for prod_id in ent.get("produced_by", []):
		if not _entities_by_id.has(str(prod_id)):
			errors.append("[%s] Broken produced_by link '%s' on '%s'" % [locale_tag, str(prod_id), eid])
	for pre_id in ent.get("prerequisites", []):
		if not _entities_by_id.has(str(pre_id)):
			errors.append("[%s] Broken prerequisite link '%s' on '%s'" % [locale_tag, str(pre_id), eid])
	var ext_id := str(ent.get("extends", ""))
	if not ext_id.is_empty() and not _entities_by_id.has(ext_id):
		errors.append("[%s] Broken extends link '%s' on '%s'" % [locale_tag, ext_id, eid])
	var excl_sc := str(ent.get("exclusive_sub_commander", ""))
	if not excl_sc.is_empty() and not _sub_commanders_by_id.has(excl_sc):
		errors.append("[%s] Broken sub_commander link '%s' on '%s'" % [locale_tag, excl_sc, eid])

func _ensure_pixel_pack_mounted() -> void:
	if _s_pixel_pack_mounted:
		return
	var pck_abs := ProjectSettings.globalize_path(PIXEL_PACK_RES_PATH).simplify_path()
	if FileAccess.file_exists(pck_abs):
		var ok := ProjectSettings.load_resource_pack(pck_abs, true)
		if ok:
			_s_pixel_pack_mounted = true

func _read_project_json_text(rel_path: String) -> String:
	if sim_bridge != null and sim_bridge.has_method("get_embedded_data_json"):
		var embedded := str(sim_bridge.call("get_embedded_data_json", rel_path))
		if not embedded.is_empty():
			return embedded
	var res_root := ProjectSettings.globalize_path("res://")
	var fs_path := res_root.path_join("../" + rel_path).simplify_path()
	if FileAccess.file_exists(fs_path):
		return FileAccess.get_file_as_string(fs_path)
	var res_path := "res://" + rel_path
	if FileAccess.file_exists(res_path):
		return FileAccess.get_file_as_string(res_path)
	return ""

func _parse_json_dict(rel_path: String) -> Dictionary:
	var raw := _read_project_json_text(rel_path)
	if raw.is_empty():
		return {}
	var parsed = JSON.parse_string(raw)
	if typeof(parsed) == TYPE_DICTIONARY:
		return parsed as Dictionary
	return {}

func _resolve_unit_inheritance(uid: String, raw_map: Dictionary, depth: int = 0) -> Dictionary:
	var raw: Dictionary = raw_map.get(uid, {})
	if raw.is_empty() or depth > 8:
		return raw.duplicate(true)
	var parent_id := str(raw.get("extends", ""))
	if parent_id.is_empty() or not raw_map.has(parent_id):
		return raw.duplicate(true)
	var base := _resolve_unit_inheritance(parent_id, raw_map, depth + 1)
	for k in raw.keys():
		var val = raw[k]
		if typeof(val) == TYPE_DICTIONARY or typeof(val) == TYPE_ARRAY:
			base[k] = val.duplicate(true)
		else:
			base[k] = val
	base["id"] = uid
	base["extends"] = parent_id
	return base

func _ensure_ui_built() -> void:
	if _ui_built:
		return
	_ui_built = true

	_modal_style = StyleBoxFlat.new()
	_modal_style.bg_color = Color(0.07, 0.10, 0.15, 0.96)
	_modal_style.border_color = Color(0.24, 0.56, 0.82, 0.95)
	_modal_style.set_border_width_all(2)
	_modal_style.set_corner_radius_all(6)
	_modal_style.set_content_margin_all(12)

	_card_style = StyleBoxFlat.new()
	_card_style.bg_color = Color(0.10, 0.14, 0.21, 0.92)
	_card_style.border_color = Color(0.22, 0.42, 0.62, 0.85)
	_card_style.set_border_width_all(1)
	_card_style.set_corner_radius_all(4)
	_card_style.set_content_margin_all(10)

	_portrait_bg_style = StyleBoxFlat.new()
	_portrait_bg_style.bg_color = Color(0.05, 0.08, 0.12, 1.0)
	_portrait_bg_style.border_color = Color(0.28, 0.58, 0.84, 0.90)
	_portrait_bg_style.set_border_width_all(2)
	_portrait_bg_style.set_corner_radius_all(4)
	_portrait_bg_style.set_content_margin_all(4)

	_btn_normal_style = StyleBoxFlat.new()
	_btn_normal_style.bg_color = Color(0.13, 0.18, 0.26, 0.95)
	_btn_normal_style.border_color = Color(0.28, 0.44, 0.62, 0.85)
	_btn_normal_style.set_border_width_all(1)
	_btn_normal_style.set_corner_radius_all(4)
	_btn_normal_style.set_content_margin_all(8)

	_btn_active_style = StyleBoxFlat.new()
	_btn_active_style.bg_color = Color(0.16, 0.34, 0.50, 0.98)
	_btn_active_style.border_color = Color(0.36, 0.78, 0.98, 1.0)
	_btn_active_style.set_border_width_all(2)
	_btn_active_style.set_corner_radius_all(4)
	_btn_active_style.set_content_margin_all(8)

	_backdrop = get_node_or_null("Backdrop") as ColorRect
	if _backdrop == null:
		_backdrop = ColorRect.new()
		_backdrop.name = "Backdrop"
		_backdrop.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
		_backdrop.color = Color(0.03, 0.05, 0.08, 0.80)
		add_child(_backdrop)
	_backdrop.mouse_filter = Control.MOUSE_FILTER_STOP

	_modal_panel = get_node_or_null("ModalPanel") as PanelContainer
	if _modal_panel == null:
		_modal_panel = PanelContainer.new()
		_modal_panel.name = "ModalPanel"
		_modal_panel.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
		add_child(_modal_panel)
	_modal_panel.add_theme_stylebox_override("panel", _modal_style)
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
	_title_lbl.text = "TACTICAL CODEX"
	_title_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_title_lbl.modulate = Color(0.90, 0.96, 1.0, 1.0)
	_title_lbl.add_theme_font_size_override("font_size", 22)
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
	_portrait_card.add_theme_stylebox_override("panel", _card_style)
	_detail_vbox.add_child(_portrait_card)

	_portrait_row = HBoxContainer.new()
	_portrait_row.add_theme_constant_override("separation", 14)
	_portrait_card.add_child(_portrait_row)

	_portrait_frame = PanelContainer.new()
	_portrait_frame.custom_minimum_size = Vector2(232.0, 204.0)
	_portrait_frame.add_theme_stylebox_override("panel", _portrait_bg_style)
	_portrait_row.add_child(_portrait_frame)

	_portrait_canvas = Control.new()
	_portrait_canvas.custom_minimum_size = Vector2(220.0, 192.0)
	_portrait_canvas.clip_contents = true
	_portrait_frame.add_child(_portrait_canvas)

	_portrait_hull_tex = AtlasTexture.new()
	_portrait_turret_tex = AtlasTexture.new()

	_portrait_hull_rect = TextureRect.new()
	_portrait_hull_rect.name = "PortraitHull"
	_portrait_hull_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_portrait_hull_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	_portrait_hull_rect.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
	_portrait_hull_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_portrait_canvas.add_child(_portrait_hull_rect)

	_portrait_turret_rect = TextureRect.new()
	_portrait_turret_rect.name = "PortraitTurret"
	_portrait_turret_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_portrait_turret_rect.expand_mode = TextureRect.EXPAND_IGNORE_SIZE
	_portrait_turret_rect.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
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
	_lbl_entity_badges.modulate = Color(0.68, 0.84, 0.98, 1.0)
	_lbl_entity_badges.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_identity_col.add_child(_lbl_entity_badges)

	_lbl_entity_role = Label.new()
	_lbl_entity_role.add_theme_font_size_override("font_size", 15)
	_lbl_entity_role.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_identity_col.add_child(_lbl_entity_role)

	_lbl_entity_tip = Label.new()
	_lbl_entity_tip.add_theme_font_size_override("font_size", 14)
	_lbl_entity_tip.modulate = Color(0.95, 0.85, 0.52, 1.0)
	_lbl_entity_tip.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_identity_col.add_child(_lbl_entity_tip)

	# 3b. Stats Card
	_stats_card = PanelContainer.new()
	_stats_card.add_theme_stylebox_override("panel", _card_style)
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
	_tech_card.add_theme_stylebox_override("panel", _card_style)
	_detail_vbox.add_child(_tech_card)
	var tech_col := VBoxContainer.new()
	tech_col.add_theme_constant_override("separation", 6)
	_tech_card.add_child(tech_col)
	_tech_header_lbl = Label.new()
	_tech_header_lbl.add_theme_font_size_override("font_size", 16)
	_tech_header_lbl.modulate = Color(0.42, 0.94, 0.72, 1.0)
	tech_col.add_child(_tech_header_lbl)
	_tech_links_vbox = VBoxContainer.new()
	_tech_links_vbox.add_theme_constant_override("separation", 6)
	tech_col.add_child(_tech_links_vbox)

	# 3d. Dynamic Counter Matchups Card
	_counter_card = PanelContainer.new()
	_counter_card.add_theme_stylebox_override("panel", _card_style)
	_detail_vbox.add_child(_counter_card)
	var counter_col := VBoxContainer.new()
	counter_col.add_theme_constant_override("separation", 6)
	_counter_card.add_child(counter_col)
	_counter_header_lbl = Label.new()
	_counter_header_lbl.add_theme_font_size_override("font_size", 16)
	_counter_header_lbl.modulate = Color(0.98, 0.78, 0.34, 1.0)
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
	_matrix_info_lbl.modulate = Color(0.86, 0.92, 1.0, 1.0)
	_matrix_info_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_matrix_vbox.add_child(_matrix_info_lbl)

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
	var btn_font_px := int(round(14.0 * lerpf(1.0, _ui_scale, 0.55)))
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
	if _title_lbl != null:
		_title_lbl.text = _tr_ui("codex_title")
	if _btn_lang != null:
		_btn_lang.text = "AR (RTL)" if _is_arabic_rtl else "EN (LTR)"
	if _btn_close != null:
		_btn_close.text = _tr_ui("close_codex")
	if _search_input != null:
		_search_input.placeholder_text = _tr_ui("search_placeholder")

	for fc in _faction_btns.keys():
		var btn := _faction_btns[fc] as Button
		if btn == null:
			continue
		if fc == "all":
			btn.text = _tr_ui("filter_all")
		else:
			btn.text = _tr_faction_short(fc)
		var active: bool = (_faction_filter == fc)
		btn.add_theme_stylebox_override("normal", _btn_active_style if active else _btn_normal_style)
		btn.modulate = FACTION_COLORS.get(fc, Color.WHITE) if active else Color(0.85, 0.90, 0.96, 1.0)

	var u_cnt := _all_unit_ids.size()
	var s_cnt := _all_structure_ids.size()
	var tab_labels := {
		"units": "%s [%d]" % [_tr_ui("tab_units"), u_cnt],
		"structures": "%s [%d]" % [_tr_ui("tab_structures"), s_cnt],
		"matrix": _tr_ui("tab_matrix"),
	}
	for tid in _tab_btns.keys():
		var btn := _tab_btns[tid] as Button
		if btn == null:
			continue
		btn.text = str(tab_labels.get(tid, tid))
		var active: bool = (_active_tab == tid)
		btn.add_theme_stylebox_override("normal", _btn_active_style if active else _btn_normal_style)
		btn.modulate = Color(0.45, 0.92, 1.0, 1.0) if active else Color(0.85, 0.90, 0.96, 1.0)

func _get_filtered_ids(kind: String) -> PackedStringArray:
	var source := _all_unit_ids if kind == "unit" else _all_structure_ids
	var out := PackedStringArray()
	for eid in source:
		var ent: Dictionary = _entities_by_id.get(eid, {})
		if _faction_filter != "all" and str(ent.get("faction_id", "")) != _faction_filter:
			continue
		if not _search_text.is_empty() and not _entity_matches_search(eid, ent):
			continue
		out.append(eid)
	return out

func _entity_matches_search(eid: String, ent: Dictionary) -> bool:
	var q := _search_text.to_lower()
	if eid.to_lower().contains(q):
		return true
	var n_en := _get_entity_text(eid, "name", false).to_lower()
	var n_ar := _get_entity_text(eid, "name", true).to_lower()
	var r_cur := _get_entity_text(eid, "role", _is_arabic_rtl).to_lower()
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

	var kind := "unit" if _active_tab == "units" else "structure"
	var ids := _get_filtered_ids(kind)
	var btn_h := maxf(48.0, roundf(48.0 * lerpf(1.0, _ui_scale, 0.45)))
	var h_align := HORIZONTAL_ALIGNMENT_LEFT

	for eid in ids:
		var ent: Dictionary = _entities_by_id[eid]
		var fid := str(ent.get("faction_id", "atc"))
		var tier := int(ent.get("tech_tier", 1))
		var cost := int(ent.get("cost_credits", 0))
		var ename := _get_entity_text(eid, "name", _is_arabic_rtl)
		var tag := "[%s T%d $%d]" % [_tr_faction_short(fid), tier, cost]
		var captured_id: String = eid
		var btn := _make_codex_button("%s %s" % [tag, ename], func(): select_entity(captured_id))
		btn.custom_minimum_size = Vector2(0.0, btn_h)
		btn.alignment = h_align
		btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		var is_sel := (eid == _selected_entity_id)
		btn.add_theme_stylebox_override("normal", _btn_active_style if is_sel else _btn_normal_style)
		var fcol: Color = FACTION_COLORS.get(fid, Color.WHITE)
		btn.modulate = Color(1.0, 1.0, 1.0, 1.0) if is_sel else fcol.lerp(Color.WHITE, 0.55)
		_list_vbox.add_child(btn)
		_list_buttons[eid] = btn

func _update_list_selection_highlight() -> void:
	for eid_var in _list_buttons.keys():
		var eid := str(eid_var)
		var btn := _list_buttons[eid_var] as Button
		if btn == null:
			continue
		var ent: Dictionary = _entities_by_id.get(eid, {})
		var fid := str(ent.get("faction_id", "atc"))
		var is_sel := (eid == _selected_entity_id)
		btn.add_theme_stylebox_override("normal", _btn_active_style if is_sel else _btn_normal_style)
		var fcol: Color = FACTION_COLORS.get(fid, Color.WHITE)
		btn.modulate = Color(1.0, 1.0, 1.0, 1.0) if is_sel else fcol.lerp(Color.WHITE, 0.55)

func _refresh_selected_entity_details() -> void:
	if _selected_entity_id.is_empty() or not _entities_by_id.has(_selected_entity_id):
		return
	var eid := _selected_entity_id
	var ent: Dictionary = _entities_by_id[eid]

	_update_portrait_display(eid)
	_populate_identity_header(eid, ent)
	_populate_stats_card(ent)
	_populate_tech_links_card(eid, ent)
	_populate_counter_card(ent)

func _get_atlas_resources(atlas_id: String) -> Dictionary:
	if _atlas_cache.has(atlas_id):
		return _atlas_cache[atlas_id] as Dictionary
	var rec: Dictionary = _manifest_atlases.get(atlas_id, {})
	if rec.is_empty():
		return {}
	var diffuse_path := str(rec.get("diffuse_path", ""))
	var lut_path := str(rec.get("frame_rect_lut_path", ""))

	# Load via ResourceLoader first (`pixel_pack.pck` or `.ctex` — NEVER decompress diffuse Texture2D!)
	var diffuse_tex: Texture2D = null
	if not diffuse_path.is_empty() and ResourceLoader.exists(diffuse_path):
		diffuse_tex = ResourceLoader.load(diffuse_path) as Texture2D
	if diffuse_tex == null and not diffuse_path.is_empty():
		var d_abs := ProjectSettings.globalize_path(diffuse_path)
		if FileAccess.file_exists(d_abs):
			var d_img := Image.load_from_file(d_abs)
			if d_img != null and not d_img.is_empty():
				diffuse_tex = ImageTexture.create_from_image(d_img)

	var lut_img: Image = null
	if not lut_path.is_empty() and ResourceLoader.exists(lut_path):
		var lut_tex := ResourceLoader.load(lut_path) as Texture2D
		if lut_tex != null:
			lut_img = lut_tex.get_image()
	if lut_img == null and not lut_path.is_empty():
		var l_abs := ProjectSettings.globalize_path(lut_path)
		if FileAccess.file_exists(l_abs):
			lut_img = Image.load_from_file(l_abs)

	var entry := {
		"diffuse_tex": diffuse_tex,
		"lut_img": lut_img,
	}
	_atlas_cache[atlas_id] = entry
	return entry

func _decode_frame_rect_lut_entry(lut_img: Image, frame_idx: int) -> Dictionary:
	if lut_img == null or frame_idx < 0 or frame_idx >= 2048:
		return {"ok": false}
	if lut_img.get_width() < 2048 or lut_img.get_height() < 2:
		return {"ok": false}
	var p0: Color = lut_img.get_pixel(frame_idx, 0)
	var p1: Color = lut_img.get_pixel(frame_idx, 1)
	var x_lo: int = int(round(p0.r * 255.0))
	var x_hi: int = int(round(p0.g * 255.0))
	var y_lo: int = int(round(p0.b * 255.0))
	var y_hi: int = int(round(p0.a * 255.0))
	var x_px: int = x_lo | (x_hi << 8)
	var y_px: int = y_lo | (y_hi << 8)
	var w_px: int = int(round(p1.r * 255.0))
	var h_px: int = int(round(p1.g * 255.0))
	var piv_x: int = int(round(p1.b * 255.0)) - 128
	var piv_y: int = int(round(p1.a * 255.0)) - 128
	return {
		"ok": w_px > 0 and h_px > 0,
		"rect": Rect2i(x_px, y_px, w_px, h_px),
		"piv_x": piv_x,
		"piv_y": piv_y,
	}

func _resolve_entity_visual_frames(entity_id: String) -> Dictionary:
	var rec: Dictionary = _manifest_entities.get(entity_id, {})
	if rec.is_empty():
		return {"ok": false}
	var atlas_id := str(rec.get("atlas_id", ""))
	var profile: Dictionary = rec.get("greybox_pixel_profile", {})
	var is_infantry := bool(rec.get("infantry_paper_doll", profile.get("infantry_paper_doll", false)))
	var hull_dirs := int(rec.get("hull_directions", 1))

	var base_idx := -1
	if rec.has("base_frame_idx"):
		base_idx = int(rec["base_frame_idx"])
	elif rec.has("extends_visual_hull"):
		var parent_id := str(rec["extends_visual_hull"])
		var parent_rec: Dictionary = _manifest_entities.get(parent_id, {})
		if parent_rec.has("base_frame_idx"):
			base_idx = int(parent_rec["base_frame_idx"])
		if atlas_id.is_empty():
			atlas_id = str(parent_rec.get("atlas_id", ""))
	if base_idx < 0:
		return {"ok": false}

	var hull_offset := 0
	if is_infantry:
		hull_offset = 8 if hull_dirs >= 8 else 0 # Idle clip 0, SE dir 2
	elif hull_dirs > 2:
		hull_offset = 2 # Canonical South-East +45 deg showcase angle
	var frame_idx := base_idx + hull_offset

	var turret_dirs := int(rec.get("turret_directions", 0))
	var turret_size := int(rec.get("turret_frame_size_px", 0))
	var has_turret := turret_dirs > 0 and turret_size > 0 and rec.has("turret_base_frame_idx")
	var turret_frame_idx := -1
	if has_turret:
		var t_base := int(rec.get("turret_base_frame_idx", 0))
		turret_frame_idx = t_base + (2 if 2 < turret_dirs else 0)

	return {
		"ok": true,
		"atlas_id": atlas_id,
		"frame_idx": frame_idx,
		"has_turret": has_turret,
		"turret_frame_idx": turret_frame_idx,
	}

func _update_portrait_display(entity_id: String) -> void:
	var vis := _resolve_entity_visual_frames(entity_id)
	if not bool(vis.get("ok", false)):
		_current_portrait_info = {
			"entity_id": entity_id,
			"atlas_id": "",
			"frame_idx": -1,
			"rect": Rect2i(),
			"has_turret": false,
			"ok": false,
		}
		if _portrait_hull_rect != null:
			_portrait_hull_rect.texture = null
		if _portrait_turret_rect != null:
			_portrait_turret_rect.visible = false
		return

	var atlas_id := str(vis["atlas_id"])
	var frame_idx := int(vis["frame_idx"])
	var has_turret := bool(vis["has_turret"])
	var turret_frame_idx := int(vis["turret_frame_idx"])

	var atlas_res := _get_atlas_resources(atlas_id)
	var diffuse_tex := atlas_res.get("diffuse_tex") as Texture2D
	var lut_img := atlas_res.get("lut_img") as Image
	var hull_lut := _decode_frame_rect_lut_entry(lut_img, frame_idx)
	if diffuse_tex == null or not bool(hull_lut.get("ok", false)):
		_current_portrait_info = {
			"entity_id": entity_id,
			"atlas_id": atlas_id,
			"frame_idx": frame_idx,
			"rect": Rect2i(),
			"has_turret": has_turret,
			"ok": false,
		}
		return

	var hull_rect: Rect2i = hull_lut["rect"]
	var h_piv_x := int(hull_lut["piv_x"])
	var h_piv_y := int(hull_lut["piv_y"])

	var turret_lut := {"ok": false}
	var turret_rect := Rect2i()
	if has_turret:
		turret_lut = _decode_frame_rect_lut_entry(lut_img, turret_frame_idx)
		if bool(turret_lut.get("ok", false)):
			turret_rect = turret_lut["rect"]
		else:
			has_turret = false

	_portrait_hull_tex.atlas = diffuse_tex
	_portrait_hull_tex.region = Rect2(
		float(hull_rect.position.x),
		float(hull_rect.position.y),
		float(hull_rect.size.x),
		float(hull_rect.size.y)
	)
	_portrait_hull_rect.texture = _portrait_hull_tex
	_portrait_hull_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
	_portrait_hull_rect.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED

	var box := _portrait_canvas.custom_minimum_size
	var max_w := maxi(hull_rect.size.x, turret_rect.size.x if has_turret else 1)
	var max_h := maxi(hull_rect.size.y, turret_rect.size.y if has_turret else 1)
	var zoom := clampi(mini(int(floor(box.x / float(max_w))), int(floor(box.y / float(max_h)))), 1, 5)
	var hull_draw_sz := Vector2(float(hull_rect.size.x * zoom), float(hull_rect.size.y * zoom))
	var hull_pos := (box - hull_draw_sz) * 0.5
	_portrait_hull_rect.position = hull_pos
	_portrait_hull_rect.size = hull_draw_sz

	if has_turret:
		_portrait_turret_tex.atlas = diffuse_tex
		_portrait_turret_tex.region = Rect2(
			float(turret_rect.position.x),
			float(turret_rect.position.y),
			float(turret_rect.size.x),
			float(turret_rect.size.y)
		)
		_portrait_turret_rect.texture = _portrait_turret_tex
		_portrait_turret_rect.texture_filter = CanvasItem.TEXTURE_FILTER_NEAREST
		_portrait_turret_rect.stretch_mode = TextureRect.STRETCH_KEEP_ASPECT_CENTERED
		_portrait_turret_rect.visible = true

		var t_piv_x := int(turret_lut["piv_x"])
		var t_piv_y := int(turret_lut["piv_y"])
		var hull_pivot_in_box := hull_pos + Vector2(
			(float(hull_rect.size.x) * 0.5 + float(h_piv_x)) * float(zoom),
			(float(hull_rect.size.y) * 0.5 + float(h_piv_y)) * float(zoom)
		)
		var tur_pivot_local := Vector2(
			(float(turret_rect.size.x) * 0.5 + float(t_piv_x)) * float(zoom),
			(float(turret_rect.size.y) * 0.5 + float(t_piv_y)) * float(zoom)
		)
		_portrait_turret_rect.position = hull_pivot_in_box - tur_pivot_local
		_portrait_turret_rect.size = Vector2(float(turret_rect.size.x * zoom), float(turret_rect.size.y * zoom))
	else:
		_portrait_turret_rect.visible = false
		_portrait_turret_rect.texture = null

	_current_portrait_info = {
		"entity_id": entity_id,
		"atlas_id": atlas_id,
		"frame_idx": frame_idx,
		"rect": hull_rect,
		"has_turret": has_turret,
		"turret_frame_idx": turret_frame_idx if has_turret else -1,
		"turret_rect": turret_rect,
		"ok": true,
	}

func _populate_identity_header(eid: String, ent: Dictionary) -> void:
	var fid := str(ent.get("faction_id", "atc"))
	var tier := int(ent.get("tech_tier", 1))
	var domain_str := _tr_domain(str(ent.get("domain", "Ground")))
	var ac_name := _tr_armor_name(str(ent.get("armor_class", "")))

	_lbl_entity_name.text = _get_entity_text(eid, "name", _is_arabic_rtl)
	_lbl_entity_name.modulate = (FACTION_COLORS.get(fid, Color.WHITE) as Color).lerp(Color.WHITE, 0.35)

	var badges: Array[String] = [
		eid,
		_tr_faction_short(fid),
		"T%d" % tier,
		domain_str,
		ac_name,
	]
	if bool(ent.get("is_hq", false)):
		badges.append(_tr_ui("HQ_badge"))
	if bool(ent.get("is_superweapon", false)):
		badges.append("SUPERWEAPON" if not _is_arabic_rtl else "سلاح خارق")
	var excl_sc := str(ent.get("exclusive_sub_commander", ""))
	if not excl_sc.is_empty():
		badges.append("%s: %s" % [
			"Sub-Cmdr" if not _is_arabic_rtl else "قائد فرعي",
			_tr_sub_commander_name(excl_sc),
		])
	_lbl_entity_badges.text = "  |  ".join(badges)
	_lbl_entity_role.text = _get_entity_text(eid, "role", _is_arabic_rtl)
	_lbl_entity_tip.text = "%s: %s" % [_tr_ui("counter_tip_label"), _get_entity_text(eid, "counter_tip", _is_arabic_rtl)]

func _populate_stats_card(ent: Dictionary) -> void:
	_stats_header_lbl.text = _tr_ui("stats_header")
	var lines: Array[String] = []
	var hp := int(ent.get("max_hp", 0))
	var shield := int(ent.get("max_shield", 0))
	var hp_text := "%d" % hp
	if shield > 0:
		hp_text += " (+%d %s)" % [shield, "Shield" if not _is_arabic_rtl else "درع"]

	var cost := int(ent.get("cost_credits", 0))
	var b_ticks := int(ent.get("build_ticks", 0))
	var b_sec := float(b_ticks) / 20.0

	lines.append("%s: %s   |   %s: $%d   |   %s: %dt (%.1fs)" % [
		_tr_ui("stats_hp"), hp_text,
		_tr_ui("stats_cost"), cost,
		_tr_ui("stats_build_time"), b_ticks, b_sec,
	])

	var kind := str(ent.get("entity_kind", "unit"))
	if kind == "structure":
		var p_out := int(ent.get("power_output", 0))
		var p_draw := int(ent.get("power_draw", 0))
		var p_net := p_out - p_draw
		var p_str := ("+%d" % p_net) if p_net >= 0 else ("%d" % p_net)
		var fp: Array = ent.get("footprint_tiles", [1, 1])
		var fp_str := "%dx%d" % [int(fp[0]), int(fp[1])] if fp.size() >= 2 else "1x1"
		var sight := int(ent.get("sight_radius_cm", 0))
		lines.append("%s: %s   |   %s: %s   |   %s: %d cm (%.0fm)" % [
			_tr_ui("stats_power"), p_str,
			_tr_ui("stats_armor"), _tr_armor_name(str(ent.get("armor_class", ""))),
			_tr_ui("stats_sight"), sight, float(sight) / 100.0,
		])
		lines.append("%s: %s   |   %s: T%d   |   %s: %dt" % [
			"المساحة" if _is_arabic_rtl else "Footprint", fp_str,
			_tr_ui("stats_tier"), int(ent.get("tech_tier", 1)),
			"نطاق البناء" if _is_arabic_rtl else "Build Radius", int(ent.get("build_radius_tiles", 0)),
		])
	else:
		var spd := int(ent.get("speed_cm_per_sec", 0))
		var sight := int(ent.get("sight_radius_cm", 0))
		var stealth_det := int(ent.get("stealth_detect_radius_cm", 0))
		var squad := int(ent.get("squad_max", 1))
		lines.append("%s: %d cm/s (%.1f m/s)   |   %s: %d cm (%.0fm)   |   %s: %d" % [
			_tr_ui("stats_speed"), spd, float(spd) / 100.0,
			_tr_ui("stats_sight"), sight, float(sight) / 100.0,
			"الفرقة" if _is_arabic_rtl else "Squad", squad,
		])
		var extra_det := ("   |   %s: %dcm" % ["كشف التخفي" if _is_arabic_rtl else "Detect", stealth_det]) if stealth_det > 0 else ""
		lines.append("%s: %s   |   %s: %s (%s)%s" % [
			_tr_ui("stats_armor"), _tr_armor_name(str(ent.get("armor_class", ""))),
			_tr_ui("stats_domain"), _tr_domain(str(ent.get("domain", "Ground"))), str(ent.get("altitude_band", "Surface")),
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
			w_parts.append("%s: %d dmg / %dt (%.1f DPS) @ %dcm [%s]%s" % [
				_tr_damage_name(dt), dmg, cd, dps, rng, ",".join(tgts), flags
			])
		lines.append("%s: %s" % [_tr_ui("stats_weapons"), " ; ".join(w_parts)])
	else:
		lines.append("%s: —" % _tr_ui("stats_weapons"))

	if ent.has("superweapon_spec") and typeof(ent["superweapon_spec"]) == TYPE_DICTIONARY:
		var sw: Dictionary = ent["superweapon_spec"]
		lines.append("%s: %s | %s | %d %s | r=%dcm | cd=%dt (%.0fs)" % [
			"سلاح خارق" if _is_arabic_rtl else "Superweapon",
			str(sw.get("pattern", "")),
			_tr_damage_name(str(sw.get("damage_type", ""))),
			int(sw.get("impact_damage_hp", 0)),
			"ضرر" if _is_arabic_rtl else "dmg",
			int(sw.get("radius_cm", 0)),
			int(sw.get("countdown_ticks", 0)),
			float(int(sw.get("countdown_ticks", 0))) / 20.0,
		])

	if ent.has("active_ability") and typeof(ent["active_ability"]) == TYPE_DICTIONARY:
		var ab: Dictionary = ent["active_ability"]
		lines.append("%s: %s | cd=%dt | r=%dcm | %s=%d" % [
			"قدرة نشطة" if _is_arabic_rtl else "Ability",
			str(ab.get("id", "")),
			int(ab.get("cooldown_ticks", 0)),
			int(ab.get("range_cm", 0)),
			"ضرر" if _is_arabic_rtl else "dmg",
			int(ab.get("damage_hp", 0)),
		])

	var traits: Array = ent.get("traits", [])
	var t_strs: Array[String] = []
	for t in traits:
		t_strs.append(str(t))
	lines.append("%s: %s" % [_tr_ui("stats_traits"), ", ".join(t_strs) if not t_strs.is_empty() else "—"])

	_stats_body_lbl.text = "\n".join(lines)

func _populate_tech_links_card(eid: String, ent: Dictionary) -> void:
	_tech_header_lbl.text = _tr_ui("tech_header")
	for ch in _tech_links_vbox.get_children():
		_tech_links_vbox.remove_child(ch)
		ch.queue_free()

	var prod_ids: Array = ent.get("produced_by", [])
	if not prod_ids.is_empty():
		_add_link_row(_tr_ui("tech_produced_by"), prod_ids)

	var pre_ids: Array = ent.get("prerequisites", [])
	if not pre_ids.is_empty():
		_add_link_row(_tr_ui("tech_prereqs"), pre_ids)

	var ext_id := str(ent.get("extends", ""))
	if not ext_id.is_empty():
		_add_link_row(_tr_ui("tech_extends"), [ext_id])

	var produces: Array = _produces_by_struct.get(eid, [])
	var unlocks: Array = _unlocks_by_struct.get(eid, [])
	var combined_unlocks: Array = []
	for p in produces:
		if not combined_unlocks.has(p):
			combined_unlocks.append(p)
	for u in unlocks:
		if not combined_unlocks.has(u):
			combined_unlocks.append(u)
	if not combined_unlocks.is_empty():
		_add_link_row(_tr_ui("tech_unlocks"), combined_unlocks)

	var variants: Array = _variants_by_parent.get(eid, [])
	if not variants.is_empty():
		_add_link_row("Variants" if not _is_arabic_rtl else "النسخ المطوّرة", variants)

	var excl_sc := str(ent.get("exclusive_sub_commander", ""))
	if not excl_sc.is_empty():
		var sc_lbl := Label.new()
		sc_lbl.add_theme_font_size_override("font_size", 14)
		sc_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
		sc_lbl.modulate = Color(0.98, 0.80, 0.34, 1.0)
		sc_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
		sc_lbl.text = "%s: %s — %s" % [
			"Exclusive Sub-Commander" if not _is_arabic_rtl else "حصري للقائد الفرعي",
			_tr_sub_commander_name(excl_sc),
			_tr_sub_commander_summary(excl_sc),
		]
		_tech_links_vbox.add_child(sc_lbl)

	if _tech_links_vbox.get_child_count() == 0:
		var none_lbl := Label.new()
		none_lbl.add_theme_font_size_override("font_size", 14)
		none_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
		none_lbl.text = "Base Tech Tier 1 — No prerequisites." if not _is_arabic_rtl else "المستوى الأساسي 1 — بدون متطلبات مسبقة."
		_tech_links_vbox.add_child(none_lbl)

func _add_link_row(label_title: String, target_ids: Array) -> void:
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
	hdr.modulate = Color(0.76, 0.88, 0.98, 1.0)
	row.add_child(hdr)

	for raw_tid in target_ids:
		var tid := str(raw_tid)
		if not _entities_by_id.has(tid):
			continue
		var tname := _get_entity_text(tid, "name", _is_arabic_rtl)
		var captured_tid: String = tid
		var link_btn := _make_codex_button(tname, func(): select_entity(captured_tid))
		link_btn.custom_minimum_size = Vector2(maxf(108.0, link_btn.custom_minimum_size.x), 48.0)
		link_btn.add_theme_stylebox_override("normal", _btn_normal_style)
		link_btn.modulate = Color(0.54, 0.94, 0.80, 1.0)
		row.add_child(link_btn)

func _populate_counter_card(ent: Dictionary) -> void:
	_counter_header_lbl.text = _tr_ui("counter_header")
	var strong_list: Array[String] = []
	var seen_strong: Dictionary = {}

	var weapons: Array = ent.get("weapons", [])
	for w_var in weapons:
		if typeof(w_var) != TYPE_DICTIONARY:
			continue
		var dt := str((w_var as Dictionary).get("damage_type", ""))
		var row_arr: Array = _damage_matrix_bps.get(dt, [])
		for col_idx in range(mini(_armor_classes.size(), row_arr.size())):
			var bps := int(row_arr[col_idx])
			if bps >= 12000:
				var ac := _armor_classes[col_idx]
				var key := "%s:%s" % [dt, ac]
				if not seen_strong.has(key):
					seen_strong[key] = true
					strong_list.append("%s (%s %d%%)" % [_tr_armor_name(ac), _tr_damage_name(dt), int(bps / 100)])

	if ent.has("superweapon_spec") and typeof(ent["superweapon_spec"]) == TYPE_DICTIONARY:
		var sw_dt := str((ent["superweapon_spec"] as Dictionary).get("damage_type", ""))
		var sw_row: Array = _damage_matrix_bps.get(sw_dt, [])
		for col_idx in range(mini(_armor_classes.size(), sw_row.size())):
			var bps := int(sw_row[col_idx])
			if bps >= 12000:
				var ac := _armor_classes[col_idx]
				strong_list.append("%s (%s %d%%)" % [_tr_armor_name(ac), _tr_damage_name(sw_dt), int(bps / 100)])

	var weak_list: Array[String] = []
	var own_ac := str(ent.get("armor_class", ""))
	var ac_idx := _armor_classes.find(own_ac)
	if ac_idx >= 0:
		for dt in _damage_types:
			var row_arr: Array = _damage_matrix_bps.get(dt, [])
			if ac_idx < row_arr.size():
				var bps := int(row_arr[ac_idx])
				if bps >= 12500:
					weak_list.append("%s (%d%%)" % [_tr_damage_name(dt), int(bps / 100)])

	var dir_armor: Dictionary = _balance_matrix.get("directional_armor_bps", {})
	var cover_bps: Dictionary = _balance_matrix.get("cover_state_bps", {})
	var emp_ticks: Dictionary = _balance_matrix.get("emp_rules_ticks", {})

	var strong_txt := ", ".join(strong_list) if not strong_list.is_empty() else ("None (>=120%)" if not _is_arabic_rtl else "لا يوجد (>=120%)")
	var weak_txt := ", ".join(weak_list) if not weak_list.is_empty() else ("None (>=125%)" if not _is_arabic_rtl else "لا يوجد (>=125%)")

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
		"%s: %s" % [_tr_ui("counter_strong_vs"), strong_txt],
		"%s: %s" % [_tr_ui("counter_weak_vs"), weak_txt],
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

	if _matrix_title_lbl != null:
		_matrix_title_lbl.text = _tr_ui("matrix_title")
	if _matrix_subtitle_lbl != null:
		var dir_armor: Dictionary = _balance_matrix.get("directional_armor_bps", {})
		var emp_ticks: Dictionary = _balance_matrix.get("emp_rules_ticks", {})
		var dir_fmt := "[%s %d%% / %s %d%% / %s %d%% / %s %d%% | EMP %d-%dt]" % [
			"أمام" if _is_arabic_rtl else "Front", int(dir_armor.get("front", 10000)) / 100,
			"جانب" if _is_arabic_rtl else "Side", int(dir_armor.get("side", 12500)) / 100,
			"خلف" if _is_arabic_rtl else "Rear", int(dir_armor.get("rear", 15000)) / 100,
			"علوي" if _is_arabic_rtl else "Top", int(dir_armor.get("top_attack", 12500)) / 100,
			int(emp_ticks.get("disable_min_ticks", 50)),
			int(emp_ticks.get("disable_max_ticks", 80)),
		]
		_matrix_subtitle_lbl.text = "%s  %s" % [_tr_ui("matrix_subtitle"), dir_fmt]
	if _matrix_info_lbl != null:
		_matrix_info_lbl.text = ""

	_matrix_grid.columns = _armor_classes.size() + 1

	# Top-left corner cell
	var corner := _make_matrix_header_cell("DMG \\ ARMOR" if not _is_arabic_rtl else "الضرر \\ الدرع", "")
	_matrix_grid.add_child(corner)

	# 7 Armor Class Column Headers
	for ac in _armor_classes:
		var captured_ac: String = ac
		var hdr := _make_matrix_header_cell(_tr_armor_name(ac), _tr_armor_summary(ac), func():
			if _matrix_info_lbl != null:
				_matrix_info_lbl.text = "%s — %s" % [_tr_armor_name(captured_ac), _tr_armor_summary(captured_ac)]
		)
		_matrix_grid.add_child(hdr)

	# 8 Damage Type Rows x 7 Armor Class Cells = 56 data cells
	for dt in _damage_types:
		var captured_dt: String = dt
		var row_hdr := _make_matrix_header_cell(_tr_damage_name(dt), _tr_damage_tip(dt), func():
			if _matrix_info_lbl != null:
				_matrix_info_lbl.text = "%s — %s" % [_tr_damage_name(captured_dt), _tr_damage_tip(captured_dt)]
		)
		_matrix_grid.add_child(row_hdr)

		var row_arr: Array = _damage_matrix_bps.get(dt, [])
		for col_idx in range(_armor_classes.size()):
			var bps := int(row_arr[col_idx]) if col_idx < row_arr.size() else 10000
			var cell := _make_matrix_value_cell(bps)
			_matrix_grid.add_child(cell)
			_matrix_cell_count += 1

func _make_matrix_header_cell(title: String, _tip: String, on_click: Callable = Callable()) -> Button:
	var btn := Button.new()
	btn.text = title
	btn.custom_minimum_size = Vector2(120.0, 48.0)
	btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	btn.focus_mode = Control.FOCUS_NONE
	btn.add_theme_font_size_override("font_size", 13)
	btn.add_theme_stylebox_override("normal", _card_style)
	btn.modulate = Color(0.84, 0.94, 1.0, 1.0)
	if on_click.is_valid():
		btn.pressed.connect(on_click)
	return btn

func _make_matrix_value_cell(bps: int) -> PanelContainer:
	var pct := int(bps / 100)
	var panel := PanelContainer.new()
	panel.custom_minimum_size = Vector2(88.0, 48.0)
	panel.size_flags_horizontal = Control.SIZE_EXPAND_FILL

	var sb := StyleBoxFlat.new()
	sb.set_border_width_all(1)
	sb.set_corner_radius_all(3)
	sb.set_content_margin_all(4)
	var col_txt := Color(0.88, 0.92, 0.98, 1.0)
	if bps >= 12500:
		sb.bg_color = Color(0.14, 0.38, 0.22, 0.94)
		sb.border_color = Color(0.28, 0.84, 0.46, 0.95)
		col_txt = Color(0.68, 1.0, 0.78, 1.0)
	elif bps <= 6500:
		sb.bg_color = Color(0.42, 0.14, 0.14, 0.94)
		sb.border_color = Color(0.86, 0.34, 0.30, 0.95)
		col_txt = Color(1.0, 0.74, 0.68, 1.0)
	else:
		sb.bg_color = Color(0.13, 0.18, 0.25, 0.90)
		sb.border_color = Color(0.26, 0.38, 0.52, 0.80)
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
	btn.focus_mode = Control.FOCUS_NONE
	btn.add_theme_stylebox_override("normal", _btn_normal_style)
	btn.add_theme_font_size_override("font_size", 14)
	btn.pressed.connect(on_pressed)
	return btn

# --- Localization Lookups (Prefer data/i18n/{en,ar}.json, clean fallback if unmerged) ---

func _active_i18n(is_ar: bool) -> Dictionary:
	return _i18n_ar if is_ar else _i18n_en

func _tr_ui(key: String) -> String:
	var loc: Dictionary = _active_i18n(_is_arabic_rtl)
	var ui_tbl: Dictionary = loc.get("ui", {})
	if ui_tbl.has(key):
		return str(ui_tbl[key])
	var fb := FALLBACK_UI_AR if _is_arabic_rtl else FALLBACK_UI_EN
	return str(fb.get(key, key))

func _tr_faction_short(fid: String) -> String:
	var loc: Dictionary = _active_i18n(_is_arabic_rtl)
	var f_tbl: Dictionary = loc.get("factions", {})
	if f_tbl.has(fid) and typeof(f_tbl[fid]) == TYPE_DICTIONARY:
		return str((f_tbl[fid] as Dictionary).get("short", fid.to_upper()))
	var fb := FALLBACK_FACTIONS_AR if _is_arabic_rtl else FALLBACK_FACTIONS_EN
	if fb.has(fid):
		return str((fb[fid] as Dictionary).get("short", fid.to_upper()))
	return fid.to_upper()

func _tr_domain(dom: String) -> String:
	var key := "domain_" + dom.to_lower()
	return _tr_ui(key)

func _tr_armor_name(ac: String) -> String:
	var loc: Dictionary = _active_i18n(_is_arabic_rtl)
	var tbl: Dictionary = loc.get("armor_classes", {})
	if tbl.has(ac) and typeof(tbl[ac]) == TYPE_DICTIONARY:
		return str((tbl[ac] as Dictionary).get("name", ac))
	var fb := FALLBACK_ARMOR_AR if _is_arabic_rtl else FALLBACK_ARMOR_EN
	if fb.has(ac):
		return str((fb[ac] as Dictionary).get("name", ac))
	return ac

func _tr_armor_summary(ac: String) -> String:
	var loc: Dictionary = _active_i18n(_is_arabic_rtl)
	var tbl: Dictionary = loc.get("armor_classes", {})
	if tbl.has(ac) and typeof(tbl[ac]) == TYPE_DICTIONARY:
		return str((tbl[ac] as Dictionary).get("summary", ac))
	var fb := FALLBACK_ARMOR_AR if _is_arabic_rtl else FALLBACK_ARMOR_EN
	if fb.has(ac):
		return str((fb[ac] as Dictionary).get("summary", ac))
	return ac

func _tr_damage_name(dt: String) -> String:
	var loc: Dictionary = _active_i18n(_is_arabic_rtl)
	var tbl: Dictionary = loc.get("damage_types", {})
	if tbl.has(dt) and typeof(tbl[dt]) == TYPE_DICTIONARY:
		return str((tbl[dt] as Dictionary).get("name", dt))
	var fb := FALLBACK_DAMAGE_AR if _is_arabic_rtl else FALLBACK_DAMAGE_EN
	if fb.has(dt):
		return str((fb[dt] as Dictionary).get("name", dt))
	return dt

func _tr_damage_tip(dt: String) -> String:
	var loc: Dictionary = _active_i18n(_is_arabic_rtl)
	var tbl: Dictionary = loc.get("damage_types", {})
	if tbl.has(dt) and typeof(tbl[dt]) == TYPE_DICTIONARY:
		return str((tbl[dt] as Dictionary).get("counter_tip", dt))
	var fb := FALLBACK_DAMAGE_AR if _is_arabic_rtl else FALLBACK_DAMAGE_EN
	if fb.has(dt):
		return str((fb[dt] as Dictionary).get("counter_tip", dt))
	return dt

func _tr_sub_commander_name(sc_id: String) -> String:
	var loc: Dictionary = _active_i18n(_is_arabic_rtl)
	var tbl: Dictionary = loc.get("sub_commanders", {})
	if tbl.has(sc_id) and typeof(tbl[sc_id]) == TYPE_DICTIONARY:
		return str((tbl[sc_id] as Dictionary).get("name", sc_id))
	return _humanize_id(sc_id, _is_arabic_rtl)

func _tr_sub_commander_summary(sc_id: String) -> String:
	var loc: Dictionary = _active_i18n(_is_arabic_rtl)
	var tbl: Dictionary = loc.get("sub_commanders", {})
	if tbl.has(sc_id) and typeof(tbl[sc_id]) == TYPE_DICTIONARY:
		return str((tbl[sc_id] as Dictionary).get("summary", ""))
	return ("قائد فرعي تكتيكي (%s)" % sc_id) if _is_arabic_rtl else ("Sub-Commander Specialization (%s)" % sc_id)

func _get_entity_text(eid: String, field: String, is_ar: bool) -> String:
	var loc: Dictionary = _active_i18n(is_ar)
	var ents_tbl: Dictionary = loc.get("entities", {})
	if ents_tbl.has(eid) and typeof(ents_tbl[eid]) == TYPE_DICTIONARY:
		var val := str((ents_tbl[eid] as Dictionary).get(field, ""))
		if not val.is_empty():
			return val
	# Clean dynamic fallback when data/i18n/{en,ar}.json is not yet merged in worktree
	var ent: Dictionary = _entities_by_id.get(eid, {})
	if field == "name":
		return _humanize_id(eid, is_ar)
	if field == "role":
		var tier := int(ent.get("tech_tier", 1))
		var dom := str(ent.get("domain", "Structure" if str(ent.get("entity_kind", "")) == "structure" else "Ground"))
		var ac := str(ent.get("armor_class", ""))
		return ("وحدة/منشأة تكتيكية — المستوى %d (%s / %s)" % [tier, dom, ac]) if is_ar else ("Tier %d %s (%s)" % [tier, dom, ac])
	if field == "counter_tip":
		var ac := str(ent.get("armor_class", ""))
		return ("استخدم الأسلحة المناسبة ضد فئة الدرع %s." % ac) if is_ar else ("Match weapons against %s armor class." % ac)
	return eid

static func _humanize_id(raw_id: String, is_ar: bool) -> String:
	var parts := raw_id.split("_")
	var words: Array[String] = []
	for i in range(parts.size()):
		var p := parts[i]
		if i == 0 and (p == "atc" or p == "vid" or p == "hfs"):
			words.append(p.to_upper())
		else:
			words.append(p.capitalize())
	var joined := " ".join(words)
	return ("بطاقة " + joined) if is_ar else joined
