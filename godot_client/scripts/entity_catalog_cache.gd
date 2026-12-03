class_name IronHorizonEntityCatalog
extends RefCounted

## Shared Data-Driven Entity Catalog, i18n Cache & LUT Portrait Extractor.
##
## - Single source of truth for HUD, Entity Info Card, Mission Select, and 2D Tactical Codex.
## - ZERO hardcoded unit/structure stat tables: dynamically parses `data/factions/{atc,vid,hfs}.json`,
##   `data/neutral_and_sub_entities.json`, `data/balance_matrix.json`, `data/asset_manifest.json`,
##   and `data/i18n/{en,ar}.json`.
## - Resolves `"extends"` unit inheritance & `"extends_visual_hull"` asset inheritance.
## - Extracts crisp `Nearest-Neighbor` portraits from `pixel_pack.pck` (or `res://` `.ctex`)
##   via the `2048x2 FORMAT_RGBA8 FrameRect LUT` without ever calling `Image.decompress()`.

const FACTION_CODES: PackedStringArray = ["atc", "vid", "hfs"]
const PIXEL_PACK_RES_PATH: String = "res://android/build/pad_pixel_pack/src/main/assets/pixel_pack.pck"

const STRONG_VS_THRESHOLD_BPS: int = 12000
const WEAK_VS_THRESHOLD_BPS: int = 12500

const FALLBACK_UI_EN: Dictionary = {
	"codex_btn": "CDX",
	"codex_title": "TACTICAL FIELD CODEX",
	"tab_units": "UNITS",
	"tab_structures": "STRUCTURES",
	"tab_matrix": "7x8 MATRIX",
	"filter_all": "ALL",
	"search_placeholder": "Search units, structures, traits...",
	"stats_header": "COMBAT SPECIFICATIONS",
	"stats_hp": "HP",
	"stats_cost": "Cost",
	"stats_build_time": "Build Time",
	"stats_power": "Power",
	"stats_speed": "Speed",
	"stats_sight": "Sight / Detect",
	"stats_armor": "Armor Class",
	"stats_domain": "Domain",
	"stats_tier": "Tech Tier",
	"stats_weapons": "Armament",
	"stats_traits": "Tactical Traits",
	"tech_header": "TECH TREE & LINKS",
	"tech_produced_by": "Produced By",
	"tech_prereqs": "Prerequisites",
	"tech_extends": "Variant Of",
	"tech_unlocks": "Produces / Unlocks",
	"counter_header": "COUNTER ANALYSIS",
	"counter_strong_vs": "Effective Against",
	"counter_weak_vs": "Vulnerable To",
	"counter_tip_label": "Field Doctrine",
	"matrix_title": "7x8 ARMOR & DAMAGE MATRIX",
	"matrix_subtitle": "Damage multipliers (% of base weapon damage) across all 8 weapon classes and 7 armor classes.",
	"close_codex": "CLOSE",
	"domain_ground": "Ground",
	"domain_amphibious": "Amphibious",
	"domain_naval": "Naval",
	"domain_air": "Air",
	"HQ_badge": "HQ",
	"cat_buildings": "Buildings",
	"cat_defenses": "Defenses",
	"cat_infantry": "Infantry",
	"cat_vehicles": "Vehicles",
	"cat_air_naval": "Air & Naval",
	"cat_commands": "Commands",
	"menu_settings": "Settings",
	"menu_language": "Language",
	"menu_handedness": "Handedness",
	"menu_clarity": "Visual Clarity",
	"menu_compass": "Compass",
	"power_ok": "Power OK",
	"power_low": "Low Power",
	"power_blackout": "Blackout",
	"superweapon_ready": "Superweapon Ready",
	"queue_label": "Queue",
	"locked": "Locked",
	"insufficient_funds": "Insufficient Funds",
	"insufficient_power": "Low Power",
	"requires": "Requires",
	"card_title": "Unit & Structure Intel",
	"card_identity": "Identity",
	"card_economy": "Economy",
	"card_combat": "Combat Stats",
	"card_armament": "Armament",
	"card_traits": "Tactical Traits",
	"card_tech": "Tech Tree",
	"card_prereqs": "Prerequisites",
	"card_unmet": "Unmet",
	"card_met": "Met",
	"card_strong_vs": "Strong vs (>=120%)",
	"card_weak_vs": "Weak vs (>=125%)",
	"card_counter_tip": "Counter Tip",
	"card_view_codex": "View in Codex",
	"card_close": "Close",
	"card_info_hint": "Tap (i) or hold for intel",
	"stat_dps": "DPS",
	"stat_range": "Range",
	"stat_targets_ground": "Ground",
	"stat_targets_air": "Air",
	"stat_shield": "Shield",
	"stat_squad": "Squad",
	"stat_detect": "Stealth Detect",
	"stat_footprint": "Footprint",
	"stat_build_radius": "Build Radius",
	"card_none": "None",
	"card_variants": "Variants",
	"card_superweapon": "Superweapon",
	"card_ability": "Active Ability",
	"card_sub_commander": "Sub-Commander",
	"card_base_tier_no_prereqs": "Tier 1 — No prerequisites",
	"card_neutral": "Neutral",
	"mission_faction": "Faction",
	"mission_map": "Map",
	"mission_objectives": "Objectives",
	"mission_key_units": "Key Units",
	"mission_tap_for_info": "Tap a unit for intel",
}

const FALLBACK_UI_AR: Dictionary = {
	"codex_btn": "موسوعة",
	"codex_title": "الموسوعة التكتيكية الميدانية",
	"tab_units": "الوحدات",
	"tab_structures": "المنشآت",
	"tab_matrix": "مصفوفة 7×8",
	"filter_all": "الكل",
	"search_placeholder": "ابحث عن الوحدات أو المنشآت أو السمات...",
	"stats_header": "المواصفات القتالية",
	"stats_hp": "الصحة",
	"stats_cost": "التكلفة",
	"stats_build_time": "زمن البناء",
	"stats_power": "الطاقة",
	"stats_speed": "السرعة",
	"stats_sight": "الرؤية / الكشف",
	"stats_armor": "فئة الدرع",
	"stats_domain": "النطاق",
	"stats_tier": "المستوى التقني",
	"stats_weapons": "التسليح",
	"stats_traits": "السمات التكتيكية",
	"tech_header": "شجرة التقنية والروابط",
	"tech_produced_by": "يُنتَج في",
	"tech_prereqs": "المتطلبات",
	"tech_extends": "نسخة مطوّرة من",
	"tech_unlocks": "يُنتِج / يفتح",
	"counter_header": "تحليل المواجهة المضادة",
	"counter_strong_vs": "فعّال ضد",
	"counter_weak_vs": "ضعيف أمام",
	"counter_tip_label": "التوجيه الميداني",
	"matrix_title": "مصفوفة الدروع والأضرار 7×8",
	"matrix_subtitle": "مضاعفات الضرر (٪ من ضرر السلاح الأساسي) لجميع فئات الأسلحة الثماني وفئات الدروع السبع.",
	"close_codex": "إغلاق",
	"domain_ground": "بري",
	"domain_amphibious": "برمائي",
	"domain_naval": "بحري",
	"domain_air": "جوي",
	"HQ_badge": "مقر",
	"cat_buildings": "المباني",
	"cat_defenses": "الدفاعات",
	"cat_infantry": "المشاة",
	"cat_vehicles": "المركبات",
	"cat_air_naval": "جوي وبحري",
	"cat_commands": "الأوامر",
	"menu_settings": "الإعدادات",
	"menu_language": "اللغة",
	"menu_handedness": "تبديل اليد",
	"menu_clarity": "الوضوح البصري",
	"menu_compass": "البوصلة",
	"power_ok": "الطاقة مستقرة",
	"power_low": "طاقة منخفضة",
	"power_blackout": "انقطاع الطاقة",
	"superweapon_ready": "السلاح الخارق جاهز",
	"queue_label": "الطابور",
	"locked": "مغلق",
	"insufficient_funds": "رصيد غير كافٍ",
	"insufficient_power": "طاقة غير كافية",
	"requires": "يتطلب",
	"card_title": "معلومات الوحدة والمنشأة",
	"card_identity": "الهوية",
	"card_economy": "الاقتصاد",
	"card_combat": "القدرات القتالية",
	"card_armament": "التسليح",
	"card_traits": "السمات التكتيكية",
	"card_tech": "شجرة التقنية",
	"card_prereqs": "المتطلبات",
	"card_unmet": "غير مستوفى",
	"card_met": "مستوفى",
	"card_strong_vs": "فعّال ضد (>=120%)",
	"card_weak_vs": "ضعيف أمام (>=125%)",
	"card_counter_tip": "نصيحة تكتيكية",
	"card_view_codex": "عرض في الموسوعة",
	"card_close": "إغلاق",
	"card_info_hint": "اضغط (i) أو مطولاً للتفاصيل",
	"stat_dps": "ضرر/ث",
	"stat_range": "المدى",
	"stat_targets_ground": "أرضي",
	"stat_targets_air": "جوي",
	"stat_shield": "درع",
	"stat_squad": "الفرقة",
	"stat_detect": "كشف التخفي",
	"stat_footprint": "المساحة",
	"stat_build_radius": "نطاق البناء",
	"card_none": "لا يوجد",
	"card_variants": "النسخ المطوّرة",
	"card_superweapon": "سلاح خارق",
	"card_ability": "قدرة نشطة",
	"card_sub_commander": "قائد فرعي",
	"card_base_tier_no_prereqs": "المستوى 1 — بدون متطلبات",
	"card_neutral": "محايد",
	"mission_faction": "الفصيل",
	"mission_map": "الخريطة",
	"mission_objectives": "الأهداف",
	"mission_key_units": "الوحدات الرئيسية",
	"mission_tap_for_info": "اضغط على وحدة للتفاصيل",
}

const FALLBACK_FACTIONS_EN: Dictionary = {
	"atc": {"name": "Aegis Tactical Coalition", "short": "ATC", "summary": "Precision Helion beams, CIWS defense, and high-altitude airpower."},
	"vid": {"name": "Vanguard Iron Directorate", "short": "VID", "summary": "Heavy glacis armor, Arc-Rail cannons, and thermobaric siege firepower."},
	"hfs": {"name": "Horizon Frontier Syndicate", "short": "HFS", "summary": "Subterranean TBM ambushes, FPV drone swarms, and salvage mobility."},
}

const FALLBACK_FACTIONS_AR: Dictionary = {
	"atc": {"name": "تحالف إيجيس التكتيكي", "short": "ATC", "summary": "أشعة هيليون الدقيقة، دفاع جوي متقدم، وسيادة جوية."},
	"vid": {"name": "إدارة الطليعة الحديدية", "short": "VID", "summary": "دروع ثقيلة، مدافع قوسية، وقصف حراري ساحق."},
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

static var _s_shared: IronHorizonEntityCatalog = null
static var _s_pixel_pack_mounted: bool = false

var _bridge_ref: Node = null
var _loaded: bool = false

var _entities_by_id: Dictionary = {}
var _all_unit_ids: PackedStringArray = PackedStringArray()
var _all_structure_ids: PackedStringArray = PackedStringArray()
var _all_neutral_ids: PackedStringArray = PackedStringArray()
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
var _atlas_cache: Dictionary = {} # atlas_id -> { "diffuse_ref": WeakRef, "lut_img": Image }
var _portrait_cache: Dictionary = {} # cache_key -> WeakRef(Texture2D)
var _portrait_meta_cache: Dictionary = {} # entity_id -> CPU-only LUT rect/pivot metadata (0 VRAM)

var _i18n_en: Dictionary = {}
var _i18n_ar: Dictionary = {}


static func get_shared(bridge: Node = null) -> IronHorizonEntityCatalog:
	if _s_shared == null:
		_s_shared = IronHorizonEntityCatalog.new()
	_s_shared.ensure_loaded(bridge)
	return _s_shared


static func reset_shared_for_tests() -> void:
	_s_shared = null


func ensure_loaded(bridge: Node = null) -> bool:
	if bridge != null and is_instance_valid(bridge):
		_bridge_ref = bridge
	if _loaded and _all_unit_ids.size() == 87 and _all_structure_ids.size() == 48:
		return true

	_ensure_pixel_pack_mounted()

	_entities_by_id.clear()
	_all_unit_ids = PackedStringArray()
	_all_structure_ids = PackedStringArray()
	_all_neutral_ids = PackedStringArray()
	_factions_by_id.clear()
	_sub_commanders_by_id.clear()
	_exclusive_to_sub_cmdr.clear()
	_produces_by_struct.clear()
	_unlocks_by_struct.clear()
	_variants_by_parent.clear()
	_atlas_cache.clear()
	_portrait_cache.clear()
	_portrait_meta_cache.clear()

	# 1. Localization JSONs
	_i18n_en = _parse_json_dict("data/i18n/en.json")
	_i18n_ar = _parse_json_dict("data/i18n/ar.json")

	# 2. Balance Matrix
	_balance_matrix = _parse_json_dict("data/balance_matrix.json")
	_armor_classes.clear()
	for ac in _balance_matrix.get("armor_classes", []):
		_armor_classes.append(str(ac))
	_damage_matrix_bps = _balance_matrix.get("damage_matrix_bps", {})
	_damage_types.clear()
	for dt_key in _damage_matrix_bps.keys():
		_damage_types.append(str(dt_key))

	# 3. Asset Manifest
	var am_doc := _parse_json_dict("data/asset_manifest.json")
	_manifest_atlases = am_doc.get("atlases", {})
	_manifest_entities = am_doc.get("entities", {})

	# 4. Canonical 3 Factions (48 structures + 87 units with extends resolution)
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
				var sc_dict: Dictionary = (sc as Dictionary).duplicate(true)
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
				var s_dict: Dictionary = _normalize_entity_dict((s_raw as Dictionary).duplicate(true), fid, "structure")
				var sid := str(s_dict.get("id", ""))
				if sid.is_empty():
					continue
				_entities_by_id[sid] = s_dict
				_all_structure_ids.append(sid)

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
				var normalized := _normalize_entity_dict(resolved, fid, "unit")
				var excl_sc := str(_exclusive_to_sub_cmdr.get(uid, ""))
				if not excl_sc.is_empty():
					normalized["exclusive_sub_commander"] = excl_sc
				_entities_by_id[uid] = normalized
				_all_unit_ids.append(uid)

	# 5. Neutral & Sub-Entities (14 entities -> completes 149/149 canonical registry)
	var neutral_doc := _parse_json_dict("data/neutral_and_sub_entities.json")
	for n_raw in neutral_doc.get("entities", []):
		if typeof(n_raw) != TYPE_DICTIONARY:
			continue
		var n_dict := _normalize_entity_dict((n_raw as Dictionary).duplicate(true), "neutral", "neutral")
		var nid := str(n_dict.get("id", ""))
		if nid.is_empty():
			continue
		_entities_by_id[nid] = n_dict
		_all_neutral_ids.append(nid)

	# 6. Build reverse Tech Tree links (Produces, Unlocks, Variants)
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

	_loaded = (
		_all_unit_ids.size() == 87
		and _all_structure_ids.size() == 48
		and not _armor_classes.is_empty()
		and not _damage_types.is_empty()
	)
	return _loaded


func _normalize_entity_dict(d: Dictionary, faction_id: String, entity_kind: String) -> Dictionary:
	d["faction_id"] = faction_id
	d["entity_kind"] = entity_kind
	var max_hp := int(d.get("max_hp", 0))
	var cost_credits := int(d.get("cost_credits", 0))
	var build_ticks := int(d.get("build_ticks", 0))
	var power_output := int(d.get("power_output", 0))
	var power_draw := int(d.get("power_draw", 0))
	var speed_cm := int(d.get("speed_cm_per_sec", 0))
	var sight_cm := int(d.get("sight_radius_cm", 0))
	var tech_tier := int(d.get("tech_tier", 1))
	var domain_str := str(d.get("domain", "Ground"))

	# Canonical shorthand aliases alongside raw JSON field names
	d["hp"] = max_hp
	d["cost"] = cost_credits
	d["build_ticks"] = build_ticks
	d["power"] = power_output - power_draw
	d["power_output"] = power_output
	d["power_draw"] = power_draw
	d["speed"] = speed_cm
	d["sight"] = sight_cm
	d["tier"] = tech_tier
	d["tech_tier"] = tech_tier
	d["domain"] = domain_str
	if not d.has("weapons"):
		d["weapons"] = []
	if not d.has("traits"):
		d["traits"] = []
	if not d.has("prerequisites"):
		d["prerequisites"] = []
	if not d.has("produced_by"):
		d["produced_by"] = []
	if not d.has("extends"):
		d["extends"] = ""
	return d


func has_entity(id: String) -> bool:
	ensure_loaded()
	return _entities_by_id.has(id)


func list_ids(kind: String, faction: String = "all") -> PackedStringArray:
	ensure_loaded()
	var norm_kind := kind.to_lower()
	var norm_faction := faction.to_lower()
	var source: PackedStringArray
	if norm_kind == "unit" or norm_kind == "units":
		source = _all_unit_ids
	elif norm_kind == "structure" or norm_kind == "structures":
		source = _all_structure_ids
	elif norm_kind == "neutral":
		source = _all_neutral_ids
	else:
		source = PackedStringArray()
		for sid in _all_structure_ids:
			source.append(sid)
		for uid in _all_unit_ids:
			source.append(uid)
		for nid in _all_neutral_ids:
			source.append(nid)

	if norm_faction == "all" or norm_faction.is_empty():
		return source.duplicate()

	var out := PackedStringArray()
	for eid in source:
		var ent: Dictionary = _entities_by_id.get(eid, {})
		if str(ent.get("faction_id", "")).to_lower() == norm_faction:
			out.append(eid)
	return out


func get_category(id: String) -> String:
	ensure_loaded()
	var ent: Dictionary = _entities_by_id.get(id, {})
	if ent.is_empty():
		return "other"
	var kind := str(ent.get("entity_kind", ""))
	if kind == "structure":
		if bool(ent.get("is_hq", false)):
			return "hq"
		var build_line := str(ent.get("build_line", ""))
		if (
			build_line == "Defenses_And_Strategic"
			or bool(ent.get("is_energy_defense", false))
			or bool(ent.get("is_tactical_dome", false))
			or bool(ent.get("is_superweapon", false))
		):
			return "defenses"
		var weapons: Array = ent.get("weapons", [])
		if not weapons.is_empty():
			return "defenses"
		return "buildings"

	if kind == "unit":
		var pcat := str(ent.get("production_category", "")).to_lower()
		var dom := str(ent.get("domain", "Ground")).to_lower()
		var ac := str(ent.get("armor_class", "")).to_lower()
		if pcat == "infantry" or ac.contains("infantry"):
			return "infantry"
		if pcat == "air" or pcat == "naval" or dom == "air" or dom == "naval":
			return "air_naval"
		if pcat == "vehicles" or dom == "ground" or dom == "amphibious":
			return "vehicles"
		return "other"

	return "other"


func list_buildable(faction: String, category: String) -> PackedStringArray:
	ensure_loaded()
	var norm_faction := faction.to_lower()
	var norm_cat := category.to_lower()
	var candidates: Array[Dictionary] = []

	var pool: PackedStringArray
	if norm_cat == "buildings" or norm_cat == "defenses" or norm_cat == "hq":
		pool = list_ids("structure", norm_faction)
	elif norm_cat == "infantry" or norm_cat == "vehicles" or norm_cat == "air_naval":
		pool = list_ids("unit", norm_faction)
	else:
		pool = list_ids("all", norm_faction)

	for eid in pool:
		var ent: Dictionary = _entities_by_id.get(eid, {})
		if ent.is_empty():
			continue
		if str(ent.get("entity_kind", "")) == "neutral":
			continue
		if get_category(eid) != norm_cat:
			continue
		if int(ent.get("cost_credits", 0)) <= 0 and norm_cat != "hq":
			continue
		candidates.append({
			"id": eid,
			"tier": int(ent.get("tech_tier", 1)),
			"cost": int(ent.get("cost_credits", 0)),
		})

	candidates.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		var ta := int(a["tier"])
		var tb := int(b["tier"])
		if ta != tb:
			return ta < tb
		var ca := int(a["cost"])
		var cb := int(b["cost"])
		if ca != cb:
			return ca < cb
		return str(a["id"]) < str(b["id"])
	)

	var out := PackedStringArray()
	for item in candidates:
		out.append(str(item["id"]))
	return out


func get_entity(id: String) -> Dictionary:
	ensure_loaded()
	if not _entities_by_id.has(id):
		return {}
	return (_entities_by_id[id] as Dictionary).duplicate(true)


func clear_portrait_caches() -> void:
	_portrait_cache.clear()
	_atlas_cache.clear()


func get_portrait(id: String, composite_turret: bool = true) -> Texture2D:
	ensure_loaded()
	var cache_key := "%s|%d" % [id, 1 if composite_turret else 0]
	if _portrait_cache.has(cache_key):
		var cached_ref := _portrait_cache[cache_key] as WeakRef
		if cached_ref != null:
			var cached_tex := cached_ref.get_ref() as Texture2D
			if cached_tex != null:
				return cached_tex

	var layers := get_portrait_layers(id)
	if not bool(layers.get("ok", false)):
		return null

	var hull_tex := layers.get("hull_tex") as Texture2D
	var has_turret := bool(layers.get("has_turret", false))

	# If uncompressed ImageTexture diffuse is available and turret compositing is requested,
	# composite hull + turret into a crisp RGBA8 ImageTexture (never calling Image.decompress!).
	if composite_turret and has_turret:
		var atlas_id := str(layers.get("atlas_id", ""))
		var atlas_res := _get_atlas_resources(atlas_id)
		var diffuse_tex := atlas_res.get("diffuse_tex") as Texture2D
		if diffuse_tex is ImageTexture:
			var src_img := diffuse_tex.get_image()
			if src_img != null and not src_img.is_empty() and not src_img.is_compressed():
				var composited := _composite_uncompressed_portrait(src_img, layers)
				if composited != null:
					_portrait_cache[cache_key] = weakref(composited)
					return composited

	if hull_tex != null:
		_portrait_cache[cache_key] = weakref(hull_tex)
	return hull_tex


func get_portrait_layers(id: String) -> Dictionary:
	ensure_loaded()
	var meta: Dictionary
	if _portrait_meta_cache.has(id):
		meta = _portrait_meta_cache[id] as Dictionary
	else:
		meta = _build_portrait_meta(id)
		if bool(meta.get("ok", false)):
			_portrait_meta_cache[id] = meta

	if not bool(meta.get("ok", false)):
		return {
			"entity_id": id,
			"atlas_id": str(meta.get("atlas_id", "")),
			"frame_idx": int(meta.get("frame_idx", -1)),
			"rect": Rect2i(),
			"piv_x": 0,
			"piv_y": 0,
			"hull_tex": null,
			"has_turret": false,
			"turret_frame_idx": -1,
			"turret_rect": Rect2i(),
			"turret_piv_x": 0,
			"turret_piv_y": 0,
			"turret_tex": null,
			"ok": false,
		}

	var atlas_id := str(meta["atlas_id"])
	var atlas_res := _get_atlas_resources(atlas_id)
	var diffuse_tex := atlas_res.get("diffuse_tex") as Texture2D
	if diffuse_tex == null:
		return {
			"entity_id": id,
			"atlas_id": atlas_id,
			"frame_idx": int(meta["frame_idx"]),
			"rect": Rect2i(),
			"piv_x": 0,
			"piv_y": 0,
			"hull_tex": null,
			"has_turret": false,
			"turret_frame_idx": -1,
			"turret_rect": Rect2i(),
			"turret_piv_x": 0,
			"turret_piv_y": 0,
			"turret_tex": null,
			"ok": false,
		}

	var hull_rect: Rect2i = meta["rect"]
	var hull_atlas := AtlasTexture.new()
	hull_atlas.atlas = diffuse_tex
	hull_atlas.region = Rect2(
		float(hull_rect.position.x),
		float(hull_rect.position.y),
		float(hull_rect.size.x),
		float(hull_rect.size.y)
	)
	hull_atlas.filter_clip = true

	var has_turret := bool(meta["has_turret"])
	var turret_rect: Rect2i = meta["turret_rect"]
	var turret_atlas: AtlasTexture = null
	if has_turret and turret_rect.size.x > 0 and turret_rect.size.y > 0:
		turret_atlas = AtlasTexture.new()
		turret_atlas.atlas = diffuse_tex
		turret_atlas.region = Rect2(
			float(turret_rect.position.x),
			float(turret_rect.position.y),
			float(turret_rect.size.x),
			float(turret_rect.size.y)
		)
		turret_atlas.filter_clip = true
	else:
		has_turret = false

	return {
		"entity_id": id,
		"atlas_id": atlas_id,
		"frame_idx": int(meta["frame_idx"]),
		"rect": hull_rect,
		"piv_x": int(meta["piv_x"]),
		"piv_y": int(meta["piv_y"]),
		"hull_tex": hull_atlas,
		"has_turret": has_turret,
		"turret_frame_idx": int(meta["turret_frame_idx"]) if has_turret else -1,
		"turret_rect": turret_rect,
		"turret_piv_x": int(meta["turret_piv_x"]),
		"turret_piv_y": int(meta["turret_piv_y"]),
		"turret_tex": turret_atlas,
		"ok": true,
	}


func _build_portrait_meta(id: String) -> Dictionary:
	var vis := _resolve_entity_visual_frames(id)
	if not bool(vis.get("ok", false)):
		return {"ok": false, "atlas_id": "", "frame_idx": -1}

	var atlas_id := str(vis["atlas_id"])
	var frame_idx := int(vis["frame_idx"])
	var has_turret := bool(vis["has_turret"])
	var turret_frame_idx := int(vis["turret_frame_idx"])

	var lut_img := _get_lut_image(atlas_id)
	var hull_lut := _decode_frame_rect_lut_entry(lut_img, frame_idx)
	if not bool(hull_lut.get("ok", false)):
		return {"ok": false, "atlas_id": atlas_id, "frame_idx": frame_idx}

	var turret_rect := Rect2i()
	var turret_piv_x := 0
	var turret_piv_y := 0
	if has_turret:
		var turret_lut := _decode_frame_rect_lut_entry(lut_img, turret_frame_idx)
		if bool(turret_lut.get("ok", false)):
			turret_rect = turret_lut["rect"]
			turret_piv_x = int(turret_lut["piv_x"])
			turret_piv_y = int(turret_lut["piv_y"])
		else:
			has_turret = false
			turret_frame_idx = -1

	return {
		"ok": true,
		"atlas_id": atlas_id,
		"frame_idx": frame_idx,
		"rect": hull_lut["rect"],
		"piv_x": int(hull_lut["piv_x"]),
		"piv_y": int(hull_lut["piv_y"]),
		"has_turret": has_turret,
		"turret_frame_idx": turret_frame_idx,
		"turret_rect": turret_rect,
		"turret_piv_x": turret_piv_x,
		"turret_piv_y": turret_piv_y,
	}


func _composite_uncompressed_portrait(src_img: Image, layers: Dictionary) -> Texture2D:
	var hull_rect: Rect2i = layers["rect"]
	var turret_rect: Rect2i = layers["turret_rect"]
	var h_piv_x := int(layers["piv_x"])
	var h_piv_y := int(layers["piv_y"])
	var t_piv_x := int(layers["turret_piv_x"])
	var t_piv_y := int(layers["turret_piv_y"])

	var canvas_w := maxi(hull_rect.size.x, turret_rect.size.x)
	var canvas_h := maxi(hull_rect.size.y, turret_rect.size.y)
	var out_img := Image.create(canvas_w, canvas_h, false, Image.FORMAT_RGBA8)
	out_img.fill(Color(0.0, 0.0, 0.0, 0.0))

	var hull_dst := Vector2i((canvas_w - hull_rect.size.x) / 2, (canvas_h - hull_rect.size.y) / 2)
	out_img.blend_rect(src_img, hull_rect, hull_dst)

	var hull_pivot_x := hull_dst.x + (hull_rect.size.x / 2) + h_piv_x
	var hull_pivot_y := hull_dst.y + (hull_rect.size.y / 2) + h_piv_y
	var tur_dst := Vector2i(
		hull_pivot_x - (turret_rect.size.x / 2) - t_piv_x,
		hull_pivot_y - (turret_rect.size.y / 2) - t_piv_y
	)
	out_img.blend_rect(src_img, turret_rect, tur_dst)
	return ImageTexture.create_from_image(out_img)


func get_name_for(id: String, rtl: bool) -> String:
	ensure_loaded()
	return _get_entity_text(id, "name", rtl)


func get_role_for(id: String, rtl: bool) -> String:
	ensure_loaded()
	return _get_entity_text(id, "role", rtl)


func get_counter_tip(id: String, rtl: bool) -> String:
	ensure_loaded()
	return _get_entity_text(id, "counter_tip", rtl)


func get_text(key: String, rtl: bool) -> String:
	ensure_loaded()
	var loc: Dictionary = _i18n_ar if rtl else _i18n_en
	var ui_tbl: Dictionary = loc.get("ui", {})
	if ui_tbl.has(key):
		return str(ui_tbl[key])
	var fb := FALLBACK_UI_AR if rtl else FALLBACK_UI_EN
	return str(fb.get(key, key))


func get_counter_profile(id: String) -> Dictionary:
	ensure_loaded()
	var ent: Dictionary = _entities_by_id.get(id, {})
	if ent.is_empty():
		return {"strong_vs": [], "weak_vs": []}

	var strong_by_ac: Dictionary = {}
	var weapons: Array = ent.get("weapons", [])
	for w_var in weapons:
		if typeof(w_var) != TYPE_DICTIONARY:
			continue
		var dt := str((w_var as Dictionary).get("damage_type", ""))
		_accumulate_strong_vs(dt, strong_by_ac)

	if ent.has("superweapon_spec") and typeof(ent["superweapon_spec"]) == TYPE_DICTIONARY:
		var sw_dt := str((ent["superweapon_spec"] as Dictionary).get("damage_type", ""))
		_accumulate_strong_vs(sw_dt, strong_by_ac)

	var strong_vs: Array[Dictionary] = []
	for ac in _armor_classes:
		if strong_by_ac.has(ac):
			strong_vs.append(strong_by_ac[ac] as Dictionary)
	strong_vs.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		return int(a["bps"]) > int(b["bps"])
	)

	var weak_vs: Array[Dictionary] = []
	var own_ac := str(ent.get("armor_class", ""))
	var ac_idx := _armor_classes.find(own_ac)
	if ac_idx >= 0:
		for dt in _damage_types:
			var row_arr: Array = _damage_matrix_bps.get(dt, [])
			if ac_idx < row_arr.size():
				var bps := int(row_arr[ac_idx])
				if bps >= WEAK_VS_THRESHOLD_BPS:
					weak_vs.append({
						"damage_type": dt,
						"pct": int(bps / 100),
						"bps": bps,
					})
	weak_vs.sort_custom(func(a: Dictionary, b: Dictionary) -> bool:
		return int(a["bps"]) > int(b["bps"])
	)

	return {
		"strong_vs": strong_vs,
		"weak_vs": weak_vs,
	}


func _accumulate_strong_vs(dt: String, out_by_ac: Dictionary) -> void:
	if dt.is_empty():
		return
	var row_arr: Array = _damage_matrix_bps.get(dt, [])
	for col_idx in range(mini(_armor_classes.size(), row_arr.size())):
		var bps := int(row_arr[col_idx])
		if bps >= STRONG_VS_THRESHOLD_BPS:
			var ac := _armor_classes[col_idx]
			if not out_by_ac.has(ac) or bps > int((out_by_ac[ac] as Dictionary)["bps"]):
				out_by_ac[ac] = {
					"armor_class": ac,
					"damage_type": dt,
					"pct": int(bps / 100),
					"bps": bps,
				}


func get_prereq_status(id: String, owned_ids: PackedStringArray = PackedStringArray()) -> Array:
	ensure_loaded()
	var ent: Dictionary = _entities_by_id.get(id, {})
	var out: Array = []
	if ent.is_empty():
		return out
	for pre_var in ent.get("prerequisites", []):
		var pre_id := str(pre_var)
		if pre_id.is_empty():
			continue
		out.append({
			"id": pre_id,
			"met": owned_ids.has(pre_id),
		})
	return out


# --- Additional Shared Lookups for Codex, Info Card, HUD & Mission Select ---

func get_armor_classes() -> Array[String]:
	ensure_loaded()
	return _armor_classes.duplicate()


func get_damage_types() -> Array[String]:
	ensure_loaded()
	return _damage_types.duplicate()


func get_damage_matrix_bps() -> Dictionary:
	ensure_loaded()
	return _damage_matrix_bps


func get_balance_matrix() -> Dictionary:
	ensure_loaded()
	return _balance_matrix


func get_produces(struct_id: String) -> Array:
	ensure_loaded()
	return (_produces_by_struct.get(struct_id, []) as Array).duplicate()


func get_unlocks(struct_id: String) -> Array:
	ensure_loaded()
	return (_unlocks_by_struct.get(struct_id, []) as Array).duplicate()


func get_variants(parent_id: String) -> Array:
	ensure_loaded()
	return (_variants_by_parent.get(parent_id, []) as Array).duplicate()


func has_sub_commander(sc_id: String) -> bool:
	ensure_loaded()
	return _sub_commanders_by_id.has(sc_id)


func get_faction_short(fid: String, rtl: bool) -> String:
	ensure_loaded()
	if fid == "neutral" or fid.is_empty():
		return get_text("card_neutral", rtl)
	var loc: Dictionary = _i18n_ar if rtl else _i18n_en
	var f_tbl: Dictionary = loc.get("factions", {})
	if f_tbl.has(fid) and typeof(f_tbl[fid]) == TYPE_DICTIONARY:
		return str((f_tbl[fid] as Dictionary).get("short", fid.to_upper()))
	var fb := FALLBACK_FACTIONS_AR if rtl else FALLBACK_FACTIONS_EN
	if fb.has(fid):
		return str((fb[fid] as Dictionary).get("short", fid.to_upper()))
	return fid.to_upper()


func get_faction_name(fid: String, rtl: bool) -> String:
	ensure_loaded()
	if fid == "neutral" or fid.is_empty():
		return get_text("card_neutral", rtl)
	var loc: Dictionary = _i18n_ar if rtl else _i18n_en
	var f_tbl: Dictionary = loc.get("factions", {})
	if f_tbl.has(fid) and typeof(f_tbl[fid]) == TYPE_DICTIONARY:
		return str((f_tbl[fid] as Dictionary).get("name", fid.to_upper()))
	var fb := FALLBACK_FACTIONS_AR if rtl else FALLBACK_FACTIONS_EN
	if fb.has(fid):
		return str((fb[fid] as Dictionary).get("name", fid.to_upper()))
	return fid.to_upper()


func get_domain_name(dom: String, rtl: bool) -> String:
	var key := "domain_" + dom.to_lower()
	return get_text(key, rtl)


func get_armor_name(ac: String, rtl: bool) -> String:
	ensure_loaded()
	var loc: Dictionary = _i18n_ar if rtl else _i18n_en
	var tbl: Dictionary = loc.get("armor_classes", {})
	if tbl.has(ac) and typeof(tbl[ac]) == TYPE_DICTIONARY:
		return str((tbl[ac] as Dictionary).get("name", ac))
	var fb := FALLBACK_ARMOR_AR if rtl else FALLBACK_ARMOR_EN
	if fb.has(ac):
		return str((fb[ac] as Dictionary).get("name", ac))
	return ac


func get_armor_summary(ac: String, rtl: bool) -> String:
	ensure_loaded()
	var loc: Dictionary = _i18n_ar if rtl else _i18n_en
	var tbl: Dictionary = loc.get("armor_classes", {})
	if tbl.has(ac) and typeof(tbl[ac]) == TYPE_DICTIONARY:
		return str((tbl[ac] as Dictionary).get("summary", ac))
	var fb := FALLBACK_ARMOR_AR if rtl else FALLBACK_ARMOR_EN
	if fb.has(ac):
		return str((fb[ac] as Dictionary).get("summary", ac))
	return ac


func get_damage_name(dt: String, rtl: bool) -> String:
	ensure_loaded()
	var loc: Dictionary = _i18n_ar if rtl else _i18n_en
	var tbl: Dictionary = loc.get("damage_types", {})
	if tbl.has(dt) and typeof(tbl[dt]) == TYPE_DICTIONARY:
		return str((tbl[dt] as Dictionary).get("name", dt))
	var fb := FALLBACK_DAMAGE_AR if rtl else FALLBACK_DAMAGE_EN
	if fb.has(dt):
		return str((fb[dt] as Dictionary).get("name", dt))
	return dt


func get_damage_tip(dt: String, rtl: bool) -> String:
	ensure_loaded()
	var loc: Dictionary = _i18n_ar if rtl else _i18n_en
	var tbl: Dictionary = loc.get("damage_types", {})
	if tbl.has(dt) and typeof(tbl[dt]) == TYPE_DICTIONARY:
		return str((tbl[dt] as Dictionary).get("counter_tip", dt))
	var fb := FALLBACK_DAMAGE_AR if rtl else FALLBACK_DAMAGE_EN
	if fb.has(dt):
		return str((fb[dt] as Dictionary).get("counter_tip", dt))
	return dt


func get_sub_commander_name(sc_id: String, rtl: bool) -> String:
	ensure_loaded()
	var loc: Dictionary = _i18n_ar if rtl else _i18n_en
	var tbl: Dictionary = loc.get("sub_commanders", {})
	if tbl.has(sc_id) and typeof(tbl[sc_id]) == TYPE_DICTIONARY:
		return str((tbl[sc_id] as Dictionary).get("name", sc_id))
	return _humanize_id(sc_id, rtl)


func get_sub_commander_summary(sc_id: String, rtl: bool) -> String:
	ensure_loaded()
	var loc: Dictionary = _i18n_ar if rtl else _i18n_en
	var tbl: Dictionary = loc.get("sub_commanders", {})
	if tbl.has(sc_id) and typeof(tbl[sc_id]) == TYPE_DICTIONARY:
		return str((tbl[sc_id] as Dictionary).get("summary", ""))
	return ("قائد فرعي تكتيكي (%s)" % sc_id) if rtl else ("Sub-Commander Specialization (%s)" % sc_id)


# --- Internal Helpers ---

func _ensure_pixel_pack_mounted() -> void:
	if _s_pixel_pack_mounted:
		return
	if ResourceLoader.exists("res://assets_baked/pixel_packs/atc_units_diffuse.png"):
		_s_pixel_pack_mounted = true
		return
	var pck_abs := ProjectSettings.globalize_path(PIXEL_PACK_RES_PATH).simplify_path()
	if FileAccess.file_exists(pck_abs):
		var ok := ProjectSettings.load_resource_pack(pck_abs, true)
		if ok:
			_s_pixel_pack_mounted = true


func _read_project_json_text(rel_path: String) -> String:
	if _bridge_ref != null and is_instance_valid(_bridge_ref) and _bridge_ref.has_method("get_embedded_data_json"):
		var embedded := str(_bridge_ref.call("get_embedded_data_json", rel_path))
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


func _get_lut_image(atlas_id: String) -> Image:
	if _atlas_cache.has(atlas_id):
		var cached_img := (_atlas_cache[atlas_id] as Dictionary).get("lut_img") as Image
		if cached_img != null and not cached_img.is_empty():
			return cached_img
	var rec: Dictionary = _manifest_atlases.get(atlas_id, {})
	if rec.is_empty():
		return null
	var lut_path := str(rec.get("frame_rect_lut_path", ""))
	var lut_img: Image = null
	if not lut_path.is_empty():
		var l_abs := ProjectSettings.globalize_path(lut_path)
		if FileAccess.file_exists(l_abs):
			lut_img = Image.load_from_file(l_abs)
	if lut_img == null and not lut_path.is_empty() and ResourceLoader.exists(lut_path):
		var lut_tex := ResourceLoader.load(lut_path) as Texture2D
		if lut_tex != null:
			lut_img = lut_tex.get_image()
			# lut_tex goes out of scope immediately — never retained as a GPU texture
	if not _atlas_cache.has(atlas_id):
		_atlas_cache[atlas_id] = {"diffuse_ref": null, "lut_img": lut_img}
	else:
		(_atlas_cache[atlas_id] as Dictionary)["lut_img"] = lut_img
	return lut_img


func _get_atlas_resources(atlas_id: String) -> Dictionary:
	var rec: Dictionary = _manifest_atlases.get(atlas_id, {})
	if rec.is_empty():
		return {}

	var diffuse_tex: Texture2D = null
	var lut_img: Image = null
	if _atlas_cache.has(atlas_id):
		var cached: Dictionary = _atlas_cache[atlas_id] as Dictionary
		var dref := cached.get("diffuse_ref") as WeakRef
		if dref != null:
			diffuse_tex = dref.get_ref() as Texture2D
		lut_img = cached.get("lut_img") as Image

	if diffuse_tex == null:
		var diffuse_path := str(rec.get("diffuse_path", ""))
		# Load via ResourceLoader first (`pixel_pack.pck` or `.ctex` — NEVER decompress diffuse Texture2D!)
		if not diffuse_path.is_empty() and ResourceLoader.exists(diffuse_path):
			diffuse_tex = ResourceLoader.load(diffuse_path) as Texture2D
		if diffuse_tex == null and not diffuse_path.is_empty():
			var d_abs := ProjectSettings.globalize_path(diffuse_path)
			if FileAccess.file_exists(d_abs):
				var d_img := Image.load_from_file(d_abs)
				if d_img != null and not d_img.is_empty():
					diffuse_tex = ImageTexture.create_from_image(d_img)

	if lut_img == null:
		lut_img = _get_lut_image(atlas_id)

	_atlas_cache[atlas_id] = {
		"diffuse_ref": weakref(diffuse_tex) if diffuse_tex != null else null,
		"lut_img": lut_img,
	}
	return {
		"diffuse_tex": diffuse_tex,
		"lut_img": lut_img,
	}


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


func _get_entity_text(eid: String, field: String, is_ar: bool) -> String:
	var loc: Dictionary = _i18n_ar if is_ar else _i18n_en
	var ents_tbl: Dictionary = loc.get("entities", {})
	if ents_tbl.has(eid) and typeof(ents_tbl[eid]) == TYPE_DICTIONARY:
		var val := str((ents_tbl[eid] as Dictionary).get(field, ""))
		if not val.is_empty():
			return val
	var ent: Dictionary = _entities_by_id.get(eid, {})
	if field == "name":
		return _humanize_id(eid, is_ar)
	if field == "role":
		var tier := int(ent.get("tech_tier", 1))
		var dom := str(ent.get("domain", "Ground"))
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
