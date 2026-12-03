class_name IronHorizonScenarioHudOverlay
extends Control

## M08 Non-Blocking Scenario HUD Overlay & Campaign/Challenge Mission Select Modal.
## Consumes RenderFrameBuffer::scenario_hud (via IronHorizonSimBridge::get_scenario_hud_dictionary)
## and PlayerHudTelemetry::match_outcome with ZERO per-unit GDScript loops.
## Unified dark-steel tactical styling via IronHorizonUiTheme & data-driven key-unit chips via IronHorizonEntityCatalog.

const LOC_EN: Dictionary = {
	"missions_title": "CAMPAIGN & TACTICAL CHALLENGES",
	"cat_tutorial": "TUTORIAL",
	"cat_campaign": "CAMPAIGN OPERATIONS",
	"cat_challenge": "TACTICAL CHALLENGES",
	"launch": "LAUNCH",
	"close": "CLOSE",
	"objectives": "OBJECTIVES",
	"bonus": "BONUS",
	"active": "ACTIVE",
	"completed": "DONE",
	"failed": "FAIL",
	"taccom": "TAC-COM",
	"victory_title": "MISSION VICTORY",
	"defeat_title": "MISSION DEFEAT",
	"draw_title": "MISSION ENDED",
	"restart": "RESTART",
	"mission_select": "MISSIONS",
	"dismiss": "DISMISS",
	"radial_hint": "LONG-PRESS SELECTION",
	"map_label": "MAP",
	"faction_label": "FACTION",
	"obj_count_label": "OBJ",
	"mission_faction": "Faction",
	"mission_map": "Map",
	"mission_objectives": "Objectives",
	"mission_key_units": "Key Units",
	"mission_tap_for_info": "Tap a unit for intel",
	# Scenario Titles & Briefings (All 7 Scenarios)
	"SCEN_TUTORIAL_00_TITLE": "00. Iron Horizon Boot Camp",
	"SCEN_TUTORIAL_00_BRIEFING": "Deploy your MCR, establish Power & Refinery, train Sentinel & Vanguard forces, form up, and neutralize the HFS outpost.",
	"SCEN_CAMP_ATC_01_TITLE": "OP 01: Operation Glass Lance",
	"SCEN_CAMP_ATC_01_BRIEFING": "Repair the damaged west river crossing with Field Sappers, advance Helion armor across the metro river, and destroy the VID HQ.",
	"SCEN_CAMP_VID_01_TITLE": "OP 02: Operation Iron Deluge",
	"SCEN_CAMP_VID_01_BRIEFING": "Lead VID heavy armor through the alpine pass, breach the west hydro dam to flood the basin, and crush the ATC garrison.",
	"SCEN_CAMP_HFS_01_TITLE": "OP 03: Operation Deep Vein",
	"SCEN_CAMP_HFS_01_BRIEFING": "Use subterranean TBM tunnels across the northern ridge, hit salvage targets with Chameleon & Breacher units, and topple ATC HQ.",
	"SCEN_CHAL_AIR_BASTION_TITLE": "CHAL 01: Sky Bastion",
	"SCEN_CHAL_AIR_BASTION_BRIEFING": "Hold the metro sector against Commander Vance's Strike Jet & Drone swarms using SAM/CIWS/EMCON air defense.",
	"SCEN_CHAL_IRON_JUGGERNAUT_TITLE": "CHAL 02: Iron Juggernaut",
	"SCEN_CHAL_IRON_JUGGERNAUT_BRIEFING": "Stop Marshal Kozlov's Korsar Air-Cruiser and Goliath Colossus spearhead in the highlands and destroy his base.",
	"SCEN_CHAL_SWARM_FRONTIER_TITLE": "CHAL 03: Swarm Frontier",
	"SCEN_CHAL_SWARM_FRONTIER_BRIEFING": "Defend the scorched wadi against Sub-Commander Rook's forward TBM ambushes and Hornet FPV swarms.",
	# Objectives
	"SCEN_TUT_00_OBJ_DEPLOY_MCR": "Deploy MCR into HQ",
	"SCEN_TUT_00_OBJ_BUILD_POWER": "Build Fusion Plant",
	"SCEN_TUT_00_OBJ_BUILD_REFINERY": "Build Supply Refinery",
	"SCEN_TUT_00_OBJ_TRAIN_INFANTRY": "Build Barracks & Train 2x Sentinel",
	"SCEN_TUT_00_OBJ_TRAIN_VANGUARDS": "Build War Factory & 2x Vanguard",
	"SCEN_TUT_00_OBJ_STAGE_ASSAULT": "Form Up & Advance East",
	"SCEN_TUT_00_OBJ_DESTROY_OUTPOST": "Destroy HFS Outpost",
	"SCEN_CAMP_ATC_01_OBJ_BRIDGE": "Repair West River Bridge",
	"SCEN_CAMP_ATC_01_OBJ_CROSS": "Cross Bridge to South Bank",
	"SCEN_CAMP_ATC_01_OBJ_DOCTRINE": "Research Optic Overdrive",
	"SCEN_CAMP_ATC_01_OBJ_HQ": "Destroy VID Command HQ",
	"SCEN_CAMP_VID_01_OBJ_DAM": "Breach West Hydro Dam",
	"SCEN_CAMP_VID_01_OBJ_GARRISON": "Crush ATC Garrison & HQ",
	"SCEN_CAMP_HFS_01_OBJ_TBM": "Stage TBM Ambush at North Ridge",
	"SCEN_CAMP_HFS_01_OBJ_SALVAGE": "Build $7,500 War Chest",
	"SCEN_CAMP_HFS_01_OBJ_HQ": "Destroy ATC Command HQ",
	"SCEN_CHAL_AIR_BASTION_OBJ_HQ": "Defeat Vance Command HQ",
	"SCEN_CHAL_AIR_BASTION_OBJ_POWER": "Hold Normal Power Grid",
	"SCEN_CHAL_IRON_JUGGERNAUT_OBJ_HQ": "Defeat Kozlov Command HQ",
	"SCEN_CHAL_IRON_JUGGERNAUT_OBJ_KORSAR": "Down the Korsar Air-Cruiser",
	"SCEN_CHAL_SWARM_FRONTIER_OBJ_HQ": "Defeat Rook Command HQ",
	"SCEN_CHAL_SWARM_FRONTIER_OBJ_WAVE": "Survive Forward TBM Wave",
	# TAC-COM Cues
	"TACCOM_TUT_00_DEPLOY_MCR": "TAC-COM: Select MCR and tap MCR to deploy HQ.",
	"TACCOM_TUT_00_BUILD_POWER": "TAC-COM: HQ online. Build a Fusion Plant (PWR).",
	"TACCOM_TUT_00_BUILD_REFINERY": "TAC-COM: Power steady. Place a Supply Refinery (REF).",
	"TACCOM_TUT_00_BUILD_BARRACKS": "TAC-COM: Construct an Infantry Barracks (BKS).",
	"TACCOM_TUT_00_TRAIN_INFANTRY": "TAC-COM: Train 2x Sentinel Squads (INF).",
	"TACCOM_TUT_00_BUILD_FACTORY": "TAC-COM: Construct a War Factory (FAC).",
	"TACCOM_TUT_00_TRAIN_VANGUARDS": "TAC-COM: Roll out 2x Vanguard MBTs (MBT).",
	"TACCOM_TUT_00_DRAW_FORMATION": "TAC-COM: Hold FORM and drag to arrange your line.",
	"TACCOM_TUT_00_ATTACK_MOVE": "TAC-COM: Tap A-MV and advance toward the enemy ridge.",
	"TACCOM_TUT_00_RADIAL_POWER": "TAC-COM: Long-press selected units for the Radial Wheel.",
	"TACCOM_TUT_00_VICTORY": "TAC-COM: Outpost neutralized. Boot Camp complete!",
	"TACCOM_ATC_01_BRIDGE_DOWN": "TAC-COM: West bridge demolished! Move Sappers to repair.",
	"TACCOM_ATC_01_BRIDGE_SECURED": "TAC-COM: West bridge intact! Push armor across the river.",
	"TACCOM_ATC_01_PUSH_SOUTH": "TAC-COM: Bridgehead secure. Precision Strike authorized!",
	"TACCOM_ATC_01_OPTIC_ONLINE": "TAC-COM: Optic Overdrive online across all Helion units.",
	"TACCOM_VID_01_DAM_ASSAULT": "TAC-COM: West hydro dam ahead. Breach it to flood the valley!",
	"TACCOM_VID_01_DELUGE_UNLEASHED": "TAC-COM: Hydro dam breached! Press the assault!",
	"TACCOM_HFS_01_BORE_READY": "TAC-COM: TBM tunnel route plotted across the northern ridge.",
	"TACCOM_HFS_01_AMBUSH_SPRUNG": "TAC-COM: Ambush sprung! Strike before ATC reinforces.",
	"TACCOM_CHAL_AIR_BASTION_WARN": "TAC-COM: Enemy air wing inbound! Bolster AA defenses.",
	"TACCOM_CHAL_AIR_WAVE": "TAC-COM: Vance strike wave detected on radar!",
	"TACCOM_CHAL_IRON_JUGGERNAUT_ALERT": "TAC-COM: Korsar Air-Cruiser sighted! Mine drop ready.",
	"TACCOM_CHAL_KORSAR_DESTROYED": "TAC-COM: Korsar down! Push Kozlov's forward base.",
	"TACCOM_CHAL_SWARM_DETECTED": "TAC-COM: Subterranean tremors detected! Watch the minimap.",
	"TACCOM_CHAL_SWARM_BREACH": "TAC-COM: TBM breach! Repel the FPV swarm!",
}

const LOC_AR: Dictionary = {
	"missions_title": "الحملة والتحديات التكتيكية",
	"cat_tutorial": "تدريب",
	"cat_campaign": "عمليات الحملة",
	"cat_challenge": "التحديات التكتيكية",
	"launch": "تشغيل",
	"close": "إغلاق",
	"objectives": "الأهداف",
	"bonus": "إضافي",
	"active": "نشط",
	"completed": "مكتمل",
	"failed": "فشل",
	"taccom": "اتصال قيادي",
	"victory_title": "انتصار المهمة",
	"defeat_title": "هزيمة المهمة",
	"draw_title": "انتهاء المهمة",
	"restart": "إعادة المهمة",
	"mission_select": "المهمات",
	"dismiss": "إخفاء",
	"radial_hint": "اضغط مطولاً على الوحدة",
	"map_label": "الخريطة",
	"faction_label": "الفصيل",
	"obj_count_label": "الأهداف",
	"mission_faction": "الفصيل",
	"mission_map": "الخريطة",
	"mission_objectives": "الأهداف",
	"mission_key_units": "الوحدات الرئيسية",
	"mission_tap_for_info": "اضغط على وحدة للمعلومات",
	# Scenario Titles & Briefings (All 7 Scenarios)
	"SCEN_TUTORIAL_00_TITLE": "00. معسكر تدريب أفق الحديد",
	"SCEN_TUTORIAL_00_BRIEFING": "انشر مركبة القيادة، ابنِ محطة الطاقة والمصفاة، درّب المشاة والدبابات، شكّل الصفوف ودمّر موقع العدو.",
	"SCEN_CAMP_ATC_01_TITLE": "عملية 01: الرمح الزجاجي",
	"SCEN_CAMP_ATC_01_BRIEFING": "أصلح الجسر الغربي بواسطة مهندسي الميدان، واعبر بدبابات هيليون لتدمير مقر القيادة المعادي.",
	"SCEN_CAMP_VID_01_TITLE": "عملية 02: الطوفان الحديدي",
	"SCEN_CAMP_VID_01_BRIEFING": "قد المدرعات الثقيلة عبر الممر الجبلي، فجّر السد المائي الغربي لإغراق الحوض، واسحق حامية التحالف.",
	"SCEN_CAMP_HFS_01_TITLE": "عملية 03: العرق العميق",
	"SCEN_CAMP_HFS_01_BRIEFING": "استخدم أنفاق الحفر عبر التلال الشمالية، نفّذ غارة بالتمويه والمركبات المخترقة، وأسقط مقر العدو.",
	"SCEN_CHAL_AIR_BASTION_TITLE": "تحدي 01: حصن السماء",
	"SCEN_CHAL_AIR_BASTION_BRIEFING": "دافع عن قطاع المترو ضد أسراب المقاتلات والطائرات المسيّرة باستخدام صواريخ الدفاع الجوي.",
	"SCEN_CHAL_IRON_JUGGERNAUT_TITLE": "تحدي 02: العملاق الحديدي",
	"SCEN_CHAL_IRON_JUGGERNAUT_BRIEFING": "أوقف الطراد الجوي كورسار ودبابات جالوت الثقيلة في المرتفعات ودمّر قاعدة كوزلوف.",
	"SCEN_CHAL_SWARM_FRONTIER_TITLE": "تحدي 03: حدود السرب",
	"SCEN_CHAL_SWARM_FRONTIER_BRIEFING": "احمِ الوادي المحترق من كمائن الحفر تحت الأرض وأسراب الطائرات الانتحارية المسيرة.",
	# Objectives
	"SCEN_TUT_00_OBJ_DEPLOY_MCR": "انشر مركبة القيادة إلى مقر",
	"SCEN_TUT_00_OBJ_BUILD_POWER": "ابنِ محطة الانصهار",
	"SCEN_TUT_00_OBJ_BUILD_REFINERY": "ابنِ مصفاة الإمداد",
	"SCEN_TUT_00_OBJ_TRAIN_INFANTRY": "ابنِ الثكنة ودرّب فرقتي مشاة",
	"SCEN_TUT_00_OBJ_TRAIN_VANGUARDS": "ابنِ المصنع وأنتج دبابتين",
	"SCEN_TUT_00_OBJ_STAGE_ASSAULT": "شكّل الوحدات وتقدّم شرقاً",
	"SCEN_TUT_00_OBJ_DESTROY_OUTPOST": "دمّر موقع الجبهة المعادي",
	"SCEN_CAMP_ATC_01_OBJ_BRIDGE": "أصلح الجسر الغربي",
	"SCEN_CAMP_ATC_01_OBJ_CROSS": "اعبر الجسر إلى الضفة الجنوبية",
	"SCEN_CAMP_ATC_01_OBJ_DOCTRINE": "طوّر عقيدة زيادة البصريات",
	"SCEN_CAMP_ATC_01_OBJ_HQ": "دمّر مقر قيادة العدو",
	"SCEN_CAMP_VID_01_OBJ_DAM": "فجّر السد المائي الغربي",
	"SCEN_CAMP_VID_01_OBJ_GARRISON": "اسحق الحامية ومقر العدو",
	"SCEN_CAMP_HFS_01_OBJ_TBM": "نفّذ كمين النفق شمالاً",
	"SCEN_CAMP_HFS_01_OBJ_SALVAGE": "اجمع رصيد 7500 وحدة",
	"SCEN_CAMP_HFS_01_OBJ_HQ": "دمّر مقر قيادة العدو",
	"SCEN_CHAL_AIR_BASTION_OBJ_HQ": "اهزم مقر فانس",
	"SCEN_CHAL_AIR_BASTION_OBJ_POWER": "حافظ على استقرار الطاقة",
	"SCEN_CHAL_IRON_JUGGERNAUT_OBJ_HQ": "اهزم مقر كوزلوف",
	"SCEN_CHAL_IRON_JUGGERNAUT_OBJ_KORSAR": "أسقط الطراد الجوي كورسار",
	"SCEN_CHAL_SWARM_FRONTIER_OBJ_HQ": "اهزم مقر روك",
	"SCEN_CHAL_SWARM_FRONTIER_OBJ_WAVE": "اصمد أمام موجة الأنفاق",
	# TAC-COM Cues
	"TACCOM_TUT_00_DEPLOY_MCR": "القيادة: اختر مركبة القيادة واضغط زر النشر.",
	"TACCOM_TUT_00_BUILD_POWER": "القيادة: تم بناء المقر. شيّد محطة طاقة.",
	"TACCOM_TUT_00_BUILD_REFINERY": "القيادة: الطاقة مستقرة. ضع مصفاة إمداد.",
	"TACCOM_TUT_00_BUILD_BARRACKS": "القيادة: شيّد ثكنة المشاة.",
	"TACCOM_TUT_00_TRAIN_INFANTRY": "القيادة: درّب فرقتي مشاة حراس.",
	"TACCOM_TUT_00_BUILD_FACTORY": "القيادة: شيّد مصنع المركبات الثقيلة.",
	"TACCOM_TUT_00_TRAIN_VANGUARDS": "القيادة: أنتج دبابتين قتاليتين.",
	"TACCOM_TUT_00_DRAW_FORMATION": "القيادة: اضغط زر التشكيل واسحب لصف وحداتك.",
	"TACCOM_TUT_00_ATTACK_MOVE": "القيادة: اضغط هجوم وتقدّم نحو التل الشرقي.",
	"TACCOM_TUT_00_RADIAL_POWER": "القيادة: اضغط مطولاً على الوحدة لعجلة الأوامر.",
	"TACCOM_TUT_00_VICTORY": "القيادة: تم القضاء على الموقع المعادي. اكتمل التدريب!",
	"TACCOM_ATC_01_BRIDGE_DOWN": "القيادة: الجسر الغربي مدمّر! أرسل المهندسين للإصلاح.",
	"TACCOM_ATC_01_BRIDGE_SECURED": "القيادة: تم تأمين الجسر! تقدّم بالمدرعات جنوباً.",
	"TACCOM_ATC_01_PUSH_SOUTH": "القيادة: تم تأمين رأس الجسر. الضربة الجوية متاحة!",
	"TACCOM_ATC_01_OPTIC_ONLINE": "القيادة: عقيدة زيادة البصريات جاهزة للجميع.",
	"TACCOM_VID_01_DAM_ASSAULT": "القيادة: السد المائي أمامنا. فجّره لإغراق الوادي!",
	"TACCOM_VID_01_DELUGE_UNLEASHED": "القيادة: انهار السد! واصل الهجوم الآن!",
	"TACCOM_HFS_01_BORE_READY": "القيادة: مسار الحفر تحت الأرض جاهز عبر التلال.",
	"TACCOM_HFS_01_AMBUSH_SPRUNG": "القيادة: بدأ الكمين! اضرب قبل وصول التعزيزات.",
	"TACCOM_CHAL_AIR_BASTION_WARN": "القيادة: طيران معادٍ قادم! عزّز الدفاع الجوي.",
	"TACCOM_CHAL_AIR_WAVE": "القيادة: الرادار يرصد موجة جوية معادية!",
	"TACCOM_CHAL_IRON_JUGGERNAUT_ALERT": "القيادة: رصد الطراد الجوي كورسار! الألغام جاهزة.",
	"TACCOM_CHAL_KORSAR_DESTROYED": "القيادة: سقط الطراد الجوي! اهجم على قاعدة كوزلوف.",
	"TACCOM_CHAL_SWARM_DETECTED": "القيادة: اهتزازات تحت الأرض! راقب الخريطة المصغرة.",
	"TACCOM_CHAL_SWARM_BREACH": "القيادة: خرق من الأنفاق! صدّ أسراب المسيّرات!",
}

var hud_owner: IronHorizonHudController = null
var sim_bridge: Node = null
var _catalog: IronHorizonEntityCatalog = null

var _arabic_rtl: bool = false
var _left_handed: bool = false
var _ui_scale: float = 1.0
var _safe_insets_canvas: Vector4 = Vector4.ZERO
var _top_bar_h: float = 60.0

var _panel_style: StyleBoxFlat = null
var _modal_style: StyleBoxFlat = null

# Gameplay steady-state widgets (counted inside <= 0.28 viewport coverage)
var _objectives_panel: PanelContainer = null
var _objectives_col: VBoxContainer = null
var _objectives_header: Label = null
var _objectives_rows: VBoxContainer = null

var _taccom_banner: PanelContainer = null
var _taccom_lbl: Label = null
var _last_seen_cue_tick: int = -1
var _last_seen_cue_key: String = ""
var _taccom_remaining_sec: float = 0.0

# Non-blocking tutorial highlight ring (MOUSE_FILTER_IGNORE)
var _highlight_ring: _TutorialHighlightRing = null
var _current_highlight_id: String = "none"

# Campaign / Challenge Mission Select Modal
var _mission_modal_backdrop: ColorRect = null
var _mission_modal_panel: PanelContainer = null
var _mission_modal_vbox: VBoxContainer = null
var _mission_modal_title: Label = null
var _mission_list_col: VBoxContainer = null
var _mission_detail_panel: PanelContainer = null
var _mission_briefing_faction_badge: Label = null
var _mission_briefing_title: Label = null
var _mission_briefing_meta: Label = null
var _mission_briefing_body: Label = null
var _mission_key_units_hdr: Label = null
var _mission_key_units_hint: Label = null
var _mission_key_units_flow: HFlowContainer = null
var _btn_launch_mission: Button = null
var _btn_close_missions: Button = null
var _mission_catalog: Array[Dictionary] = []
var _mission_card_panels: Array[PanelContainer] = []
var _mission_select_buttons: Array[Button] = []
var _scenario_key_units_cache: Dictionary = {} # scenario_id -> PackedStringArray
var _selected_scenario_id: String = "tutorial_00"

# Mission Victory / Defeat Summary Modal
var _outcome_backdrop: ColorRect = null
var _outcome_panel: PanelContainer = null
var _outcome_vbox: VBoxContainer = null
var _outcome_title_lbl: Label = null
var _outcome_summary_lbl: Label = null
var _outcome_objs_col: VBoxContainer = null
var _btn_outcome_restart: Button = null
var _btn_outcome_missions: Button = null
var _btn_outcome_dismiss: Button = null
var _outcome_dismissed: bool = false
var _last_scenario_id: String = ""
var _last_match_outcome: int = 0
var _last_objectives_sig: String = ""
var _last_outcome_sig: String = ""
var _i18n_en: Dictionary = {}
var _i18n_ar: Dictionary = {}

var latest_scenario_hud: Dictionary = {}

func _ready() -> void:
	set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	mouse_filter = Control.MOUSE_FILTER_IGNORE
	_ensure_i18n_loaded()
	_build_ui()

func bind_owner(owner: IronHorizonHudController, bridge: Node) -> void:
	hud_owner = owner
	sim_bridge = bridge
	if hud_owner != null and hud_owner.has_method("get_entity_catalog"):
		_catalog = hud_owner.get_entity_catalog()
	else:
		_catalog = IronHorizonEntityCatalog.get_shared(bridge)
		_catalog.ensure_loaded(bridge)
	_ensure_i18n_loaded()
	_refresh_mission_catalog()

func sync_layout_metrics(
	arabic_rtl: bool,
	left_handed: bool,
	ui_scale: float,
	safe_insets_canvas: Vector4,
	top_bar_h: float
) -> void:
	_arabic_rtl = arabic_rtl
	_left_handed = left_handed
	_ui_scale = ui_scale
	_safe_insets_canvas = safe_insets_canvas
	_top_bar_h = top_bar_h
	_apply_layout_and_localization()

func open_mission_select() -> void:
	_refresh_mission_catalog()
	if _mission_modal_backdrop != null:
		_mission_modal_backdrop.visible = true
	_apply_layout_and_localization()

func close_mission_select() -> void:
	if _mission_modal_backdrop != null:
		_mission_modal_backdrop.visible = false
	# Release off-faction portrait TextureRects so inactive faction atlases can be freed from VRAM
	if _mission_list_col != null:
		for ch in _mission_list_col.get_children():
			_mission_list_col.remove_child(ch)
			ch.free()
	_mission_card_panels.clear()
	_mission_select_buttons.clear()
	if _mission_key_units_flow != null:
		for ch in _mission_key_units_flow.get_children():
			_mission_key_units_flow.remove_child(ch)
			ch.free()
	if hud_owner != null and hud_owner.has_method("_clear_catalog_portrait_caches"):
		hud_owner.call("_clear_catalog_portrait_caches")

func is_mission_select_open() -> bool:
	return _mission_modal_backdrop != null and _mission_modal_backdrop.visible

func is_outcome_modal_open() -> bool:
	return _outcome_backdrop != null and _outcome_backdrop.visible

func get_mission_catalog() -> Array[Dictionary]:
	return _mission_catalog

func get_key_units_for_scenario(scenario_id: String) -> PackedStringArray:
	if _scenario_key_units_cache.has(scenario_id):
		return _scenario_key_units_cache[scenario_id] as PackedStringArray
	return PackedStringArray()

func select_mission_by_id(scenario_id: String) -> void:
	_selected_scenario_id = scenario_id
	_update_mission_briefing_panel()

func launch_selected_mission() -> bool:
	if _selected_scenario_id.is_empty():
		return false
	close_mission_select()
	if hud_owner != null:
		hud_owner.hide_entity_info()
	_outcome_dismissed = false
	_last_seen_cue_tick = -1
	_last_seen_cue_key = ""
	_taccom_remaining_sec = 0.0
	if hud_owner != null and hud_owner.get_parent() != null:
		var match_node := hud_owner.get_parent()
		if match_node.has_method("boot_scenario"):
			return bool(match_node.call("boot_scenario", _selected_scenario_id))
	if sim_bridge != null:
		return bool(sim_bridge.call("boot_scenario", _selected_scenario_id))
	return false

func get_gameplay_panel_rects() -> Array[Rect2]:
	var rects: Array[Rect2] = []
	if _objectives_panel != null and _objectives_panel.visible:
		rects.append(_objectives_panel.get_global_rect())
	if _taccom_banner != null and _taccom_banner.visible:
		rects.append(_taccom_banner.get_global_rect())
	return rects

func update_from_bridge(delta: float) -> void:
	if sim_bridge == null:
		_set_scenario_inactive()
		return
	var sh: Dictionary = sim_bridge.call("get_scenario_hud_dictionary")
	latest_scenario_hud = sh
	var is_active := bool(sh.get("active", false))
	if not is_active:
		_set_scenario_inactive()
		return

	var sid := str(sh.get("scenario_id", ""))
	if sid != _last_scenario_id:
		_last_scenario_id = sid
		_outcome_dismissed = false
		_last_seen_cue_tick = -1
		_last_seen_cue_key = ""
		_taccom_remaining_sec = 0.0

	# 1. Objectives Tracker (compact, strictly non-hidden objectives so HUD stays <= 0.28)
	_populate_objectives_panel(sh)

	# 2. TAC-COM Cue Banner
	var cue_key := str(sh.get("last_tac_com_cue_key", ""))
	var cue_tick := int(sh.get("last_tac_com_cue_tick", 0))
	if not cue_key.is_empty() and (cue_tick != _last_seen_cue_tick or cue_key != _last_seen_cue_key):
		_last_seen_cue_tick = cue_tick
		_last_seen_cue_key = cue_key
		_taccom_remaining_sec = 10.0
	if _taccom_remaining_sec > 0.0 and not cue_key.is_empty():
		_taccom_remaining_sec = maxf(0.0, _taccom_remaining_sec - clampf(delta, 0.0, 0.05))
		_taccom_lbl.text = _loc(cue_key)
		_taccom_banner.visible = _taccom_remaining_sec > 0.0
	else:
		_taccom_banner.visible = false

	# 3. Glowing non-blocking Tutorial Highlight Ring
	_current_highlight_id = str(sh.get("highlight_control_id", "none"))
	_update_highlight_ring()

	# 4. Victory / Defeat Summary Modal
	var outcome := int(sh.get("match_outcome", 0))
	if outcome == 0:
		_outcome_dismissed = false
	if outcome != _last_match_outcome:
		_last_match_outcome = outcome
		if outcome != 0:
			_outcome_dismissed = false
	if outcome != 0 and not _outcome_dismissed:
		_populate_outcome_modal(sh, outcome)
		_outcome_backdrop.visible = true
	else:
		_outcome_backdrop.visible = false

func _set_scenario_inactive() -> void:
	_last_scenario_id = ""
	_last_match_outcome = 0
	_last_objectives_sig = ""
	_last_outcome_sig = ""
	_current_highlight_id = "none"
	if _objectives_panel != null:
		_objectives_panel.visible = false
	if _taccom_banner != null:
		_taccom_banner.visible = false
	if _highlight_ring != null:
		_highlight_ring.set_target(Rect2(), false, "")
	if _outcome_backdrop != null:
		_outcome_backdrop.visible = false

func _build_ui() -> void:
	_panel_style = IronHorizonUiTheme.panel_style("panel", "atc")
	_modal_style = IronHorizonUiTheme.panel_style("modal", "atc")

	# 1. Compact Objectives Tracker (non-blocking top-right in RH, top-left in LH)
	_objectives_panel = PanelContainer.new()
	_objectives_panel.name = "ScenarioObjectivesPanel"
	_objectives_panel.add_theme_stylebox_override("panel", _panel_style)
	_objectives_panel.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_objectives_panel.visible = false
	add_child(_objectives_panel)

	_objectives_col = VBoxContainer.new()
	_objectives_col.add_theme_constant_override("separation", 3)
	_objectives_col.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_objectives_panel.add_child(_objectives_col)

	_objectives_header = Label.new()
	_objectives_header.text = "OBJECTIVES"
	_objectives_header.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_objectives_header.modulate = IronHorizonUiTheme.faction_color("atc")
	_objectives_header.add_theme_font_size_override("font_size", 13)
	_objectives_header.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_objectives_col.add_child(_objectives_header)

	_objectives_rows = VBoxContainer.new()
	_objectives_rows.add_theme_constant_override("separation", 2)
	_objectives_rows.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_objectives_col.add_child(_objectives_rows)

	# 2. Compact Non-Blocking TAC-COM Banner
	_taccom_banner = PanelContainer.new()
	_taccom_banner.name = "ScenarioTacComBanner"
	_taccom_banner.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("header", "atc"))
	_taccom_banner.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_taccom_banner.visible = false
	add_child(_taccom_banner)

	_taccom_lbl = Label.new()
	_taccom_lbl.text = ""
	_taccom_lbl.modulate = IronHorizonUiTheme.COLOR_TEXT_COST
	_taccom_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_taccom_lbl.vertical_alignment = VERTICAL_ALIGNMENT_CENTER
	_taccom_lbl.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
	_taccom_lbl.add_theme_font_size_override("font_size", 13)
	_taccom_lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
	_taccom_banner.add_child(_taccom_lbl)

	# 3. Non-blocking Glowing Tutorial Highlight Ring (MOUSE_FILTER_IGNORE)
	_highlight_ring = _TutorialHighlightRing.new()
	_highlight_ring.name = "TutorialHighlightRing"
	_highlight_ring.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	_highlight_ring.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(_highlight_ring)

	# 4. Campaign & Tactical Challenges Mission Select Modal
	_mission_modal_backdrop = ColorRect.new()
	_mission_modal_backdrop.name = "MissionSelectBackdrop"
	_mission_modal_backdrop.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	_mission_modal_backdrop.color = Color(0.02, 0.04, 0.07, 0.76)
	_mission_modal_backdrop.visible = false
	add_child(_mission_modal_backdrop)

	var mission_center := CenterContainer.new()
	mission_center.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	_mission_modal_backdrop.add_child(mission_center)

	_mission_modal_panel = PanelContainer.new()
	_mission_modal_panel.name = "MissionSelectPanel"
	_mission_modal_panel.add_theme_stylebox_override("panel", _modal_style)
	_mission_modal_panel.custom_minimum_size = Vector2(820.0, 500.0)
	mission_center.add_child(_mission_modal_panel)

	_mission_modal_vbox = VBoxContainer.new()
	_mission_modal_vbox.add_theme_constant_override("separation", 10)
	_mission_modal_panel.add_child(_mission_modal_vbox)

	var top_hdr := HBoxContainer.new()
	top_hdr.add_theme_constant_override("separation", 10)
	_mission_modal_vbox.add_child(top_hdr)

	_mission_modal_title = Label.new()
	_mission_modal_title.text = _loc("missions_title")
	_mission_modal_title.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_mission_modal_title.modulate = IronHorizonUiTheme.faction_color("atc").lerp(Color.WHITE, 0.20)
	_mission_modal_title.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_mission_modal_title.add_theme_font_size_override("font_size", IronHorizonUiTheme.title_font_size(1.0))
	top_hdr.add_child(_mission_modal_title)

	_btn_close_missions = _make_modal_button(_loc("close"), func():
		close_mission_select()
	, "atc", "normal")
	top_hdr.add_child(_btn_close_missions)

	var split := HBoxContainer.new()
	split.size_flags_vertical = Control.SIZE_EXPAND_FILL
	split.add_theme_constant_override("separation", 12)
	_mission_modal_vbox.add_child(split)

	var scroll := ScrollContainer.new()
	scroll.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	scroll.size_flags_vertical = Control.SIZE_EXPAND_FILL
	scroll.custom_minimum_size = Vector2(400.0, 340.0)
	split.add_child(scroll)

	_mission_list_col = VBoxContainer.new()
	_mission_list_col.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_mission_list_col.add_theme_constant_override("separation", 8)
	scroll.add_child(_mission_list_col)

	_mission_detail_panel = PanelContainer.new()
	_mission_detail_panel.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("card", "atc"))
	_mission_detail_panel.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	_mission_detail_panel.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_mission_detail_panel.custom_minimum_size = Vector2(340.0, 340.0)
	split.add_child(_mission_detail_panel)

	var detail_col := VBoxContainer.new()
	detail_col.add_theme_constant_override("separation", 8)
	_mission_detail_panel.add_child(detail_col)

	_mission_briefing_faction_badge = Label.new()
	_mission_briefing_faction_badge.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_mission_briefing_faction_badge.add_theme_font_size_override("font_size", IronHorizonUiTheme.small_font_size(1.0))
	detail_col.add_child(_mission_briefing_faction_badge)

	_mission_briefing_title = Label.new()
	_mission_briefing_title.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_mission_briefing_title.modulate = IronHorizonUiTheme.COLOR_TEXT_COST
	_mission_briefing_title.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_mission_briefing_title.add_theme_font_size_override("font_size", IronHorizonUiTheme.header_font_size(1.1))
	detail_col.add_child(_mission_briefing_title)

	_mission_briefing_meta = Label.new()
	_mission_briefing_meta.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_mission_briefing_meta.modulate = IronHorizonUiTheme.COLOR_TEXT_MUTED
	_mission_briefing_meta.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_mission_briefing_meta.add_theme_font_size_override("font_size", IronHorizonUiTheme.body_font_size(1.0))
	detail_col.add_child(_mission_briefing_meta)

	_mission_briefing_body = Label.new()
	_mission_briefing_body.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_mission_briefing_body.modulate = IronHorizonUiTheme.COLOR_TEXT_PRIMARY
	_mission_briefing_body.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_mission_briefing_body.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_mission_briefing_body.add_theme_font_size_override("font_size", IronHorizonUiTheme.body_font_size(1.0))
	detail_col.add_child(_mission_briefing_body)

	var ku_hdr_row := HBoxContainer.new()
	ku_hdr_row.add_theme_constant_override("separation", 8)
	detail_col.add_child(ku_hdr_row)

	_mission_key_units_hdr = Label.new()
	_mission_key_units_hdr.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_mission_key_units_hdr.text = _loc("mission_key_units")
	_mission_key_units_hdr.modulate = IronHorizonUiTheme.faction_color("atc")
	_mission_key_units_hdr.add_theme_font_size_override("font_size", IronHorizonUiTheme.small_font_size(1.05))
	ku_hdr_row.add_child(_mission_key_units_hdr)

	_mission_key_units_hint = Label.new()
	_mission_key_units_hint.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
	_mission_key_units_hint.text = _loc("mission_tap_for_info")
	_mission_key_units_hint.modulate = IronHorizonUiTheme.COLOR_TEXT_MUTED
	_mission_key_units_hint.add_theme_font_size_override("font_size", IronHorizonUiTheme.small_font_size(0.95))
	ku_hdr_row.add_child(_mission_key_units_hint)

	_mission_key_units_flow = HFlowContainer.new()
	_mission_key_units_flow.name = "MissionKeyUnitsFlow"
	_mission_key_units_flow.add_theme_constant_override("h_separation", 6)
	_mission_key_units_flow.add_theme_constant_override("v_separation", 6)
	detail_col.add_child(_mission_key_units_flow)

	_btn_launch_mission = _make_modal_button(_loc("launch"), func():
		launch_selected_mission()
	, "atc", "active")
	detail_col.add_child(_btn_launch_mission)

	# 5. Mission Victory / Defeat Summary Modal
	_outcome_backdrop = ColorRect.new()
	_outcome_backdrop.name = "MissionOutcomeBackdrop"
	_outcome_backdrop.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	_outcome_backdrop.color = Color(0.02, 0.04, 0.07, 0.72)
	_outcome_backdrop.visible = false
	add_child(_outcome_backdrop)

	var outcome_center := CenterContainer.new()
	outcome_center.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	_outcome_backdrop.add_child(outcome_center)

	_outcome_panel = PanelContainer.new()
	_outcome_panel.name = "MissionOutcomePanel"
	_outcome_panel.add_theme_stylebox_override("panel", _modal_style)
	_outcome_panel.custom_minimum_size = Vector2(520.0, 320.0)
	outcome_center.add_child(_outcome_panel)

	_outcome_vbox = VBoxContainer.new()
	_outcome_vbox.add_theme_constant_override("separation", 10)
	_outcome_panel.add_child(_outcome_vbox)

	_outcome_title_lbl = Label.new()
	_outcome_title_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_outcome_title_lbl.add_theme_font_size_override("font_size", 24)
	_outcome_vbox.add_child(_outcome_title_lbl)

	_outcome_summary_lbl = Label.new()
	_outcome_summary_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	_outcome_summary_lbl.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	_outcome_summary_lbl.add_theme_font_size_override("font_size", 15)
	_outcome_vbox.add_child(_outcome_summary_lbl)

	_outcome_objs_col = VBoxContainer.new()
	_outcome_objs_col.add_theme_constant_override("separation", 4)
	_outcome_objs_col.size_flags_vertical = Control.SIZE_EXPAND_FILL
	_outcome_vbox.add_child(_outcome_objs_col)

	var out_btn_row := HBoxContainer.new()
	out_btn_row.add_theme_constant_override("separation", 10)
	out_btn_row.alignment = BoxContainer.ALIGNMENT_CENTER
	_outcome_vbox.add_child(out_btn_row)

	_btn_outcome_restart = _make_modal_button(_loc("restart"), func():
		var sid := _last_scenario_id
		if not sid.is_empty():
			_selected_scenario_id = sid
			launch_selected_mission()
	, "atc", "active")
	_btn_outcome_missions = _make_modal_button(_loc("mission_select"), func():
		_outcome_dismissed = true
		_outcome_backdrop.visible = false
		open_mission_select()
	, "atc", "normal")
	_btn_outcome_dismiss = _make_modal_button(_loc("dismiss"), func():
		_outcome_dismissed = true
		_outcome_backdrop.visible = false
	, "atc", "normal")
	for ob in [_btn_outcome_restart, _btn_outcome_missions, _btn_outcome_dismiss]:
		out_btn_row.add_child(ob)

func _refresh_mission_catalog() -> void:
	if sim_bridge == null:
		return
	var raw_arr: Array = sim_bridge.call("list_scenarios_metadata")
	_mission_catalog.clear()
	_scenario_key_units_cache.clear()
	for item in raw_arr:
		if typeof(item) == TYPE_DICTIONARY:
			var m: Dictionary = item
			_mission_catalog.append(m)
			var sid := str(m.get("scenario_id", ""))
			var slug := str(m.get("slug", sid))
			var fc := str(m.get("player_faction", "atc")).to_lower()
			_scenario_key_units_cache[sid] = _extract_key_units_for_scenario(slug, fc)
	_rebuild_mission_list_cards()
	if _mission_catalog.size() > 0:
		var found := false
		for m in _mission_catalog:
			if str(m.get("scenario_id", "")) == _selected_scenario_id:
				found = true
				break
		if not found:
			_selected_scenario_id = str(_mission_catalog[0].get("scenario_id", "tutorial_00"))
		_update_mission_briefing_panel()

func _extract_key_units_for_scenario(slug: String, faction_code: String) -> PackedStringArray:
	var result := PackedStringArray()
	var seen: Dictionary = {}
	if _catalog == null:
		_catalog = IronHorizonEntityCatalog.get_shared(sim_bridge)
		_catalog.ensure_loaded(sim_bridge)

	# 1. Read player slot 0's starting units/structures directly from scenario JSON (100% data-driven)
	var doc := _load_json_file("data/scenarios/" + slug + ".json")
	if not doc.is_empty():
		var players: Variant = doc.get("players", null)
		if typeof(players) == TYPE_ARRAY:
			for p_raw in (players as Array):
				if typeof(p_raw) != TYPE_DICTIONARY:
					continue
				var p: Dictionary = p_raw
				if int(p.get("slot", -1)) != 0:
					continue
				var s_units: Variant = p.get("starting_units", null)
				if typeof(s_units) == TYPE_ARRAY:
					for u_raw in (s_units as Array):
						if typeof(u_raw) == TYPE_DICTIONARY:
							var uid := str((u_raw as Dictionary).get("unit_id", ""))
							if not uid.is_empty() and not seen.has(uid) and _catalog.has_entity(uid):
								seen[uid] = true
								result.append(uid)
								if result.size() >= 4:
									return result
				break

	# 2. Fill remaining slots (up to 4) from the player's faction buildable units in catalog
	if _catalog != null:
		for cat in ["vehicles", "infantry", "air_naval"]:
			var ids := _catalog.list_buildable(faction_code, cat)
			for eid in ids:
				if not seen.has(eid):
					seen[eid] = true
					result.append(eid)
					if result.size() >= 4:
						return result
	return result

func _rebuild_mission_list_cards() -> void:
	if _mission_list_col == null:
		return
	for ch in _mission_list_col.get_children():
		ch.queue_free()
	_mission_card_panels.clear()
	_mission_select_buttons.clear()

	var categories := ["tutorial", "campaign", "challenge"]
	var cat_keys := {
		"tutorial": "cat_tutorial",
		"campaign": "cat_campaign",
		"challenge": "cat_challenge",
	}
	for cat in categories:
		var cat_lbl := Label.new()
		cat_lbl.text = _loc(str(cat_keys[cat]))
		cat_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
		cat_lbl.modulate = IronHorizonUiTheme.faction_color("atc")
		cat_lbl.add_theme_font_size_override("font_size", IronHorizonUiTheme.small_font_size(1.1))
		_mission_list_col.add_child(cat_lbl)

		for m in _mission_catalog:
			if str(m.get("category", "")) != cat:
				continue
			var sid := str(m.get("scenario_id", ""))
			var tkey := str(m.get("title_key", sid))
			var fc := str(m.get("player_faction", "atc")).to_lower()
			var map_id := str(m.get("map_id", ""))
			var obj_cnt := int(m.get("objective_count", 0))
			var is_sel := (sid == _selected_scenario_id)

			var card := PanelContainer.new()
			card.name = "MissionCard_" + sid
			card.set_meta("scenario_id", sid)
			card.set_meta("faction_code", fc)
			card.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("header" if is_sel else "card", fc))
			_mission_list_col.add_child(card)
			_mission_card_panels.append(card)

			var card_vbox := VBoxContainer.new()
			card_vbox.add_theme_constant_override("separation", 4)
			card.add_child(card_vbox)

			# Main selectable mission header button (>= 48dp height)
			var btn := _make_modal_button(_loc(tkey), select_mission_by_id.bind(sid), fc, "active" if is_sel else "normal")
			btn.alignment = HORIZONTAL_ALIGNMENT_LEFT
			btn.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			btn.set_meta("scenario_id", sid)
			btn.set_meta("title_key", tkey)
			btn.set_meta("faction_code", fc)
			card_vbox.add_child(btn)
			_mission_select_buttons.append(btn)

			# Metadata + Faction Badge + Key Unit Portrait Chips row
			var meta_row := HBoxContainer.new()
			meta_row.add_theme_constant_override("separation", 6)
			card_vbox.add_child(meta_row)

			var fbadge := Label.new()
			fbadge.text = "[%s]" % fc.to_upper()
			fbadge.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
			fbadge.modulate = IronHorizonUiTheme.faction_color(fc)
			fbadge.add_theme_font_size_override("font_size", IronHorizonUiTheme.small_font_size(0.95))
			meta_row.add_child(fbadge)

			var meta_lbl := Label.new()
			meta_lbl.text = "%s  |  %s: %d" % [_loc_map_name(map_id), _loc("mission_objectives"), obj_cnt]
			meta_lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
			meta_lbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
			meta_lbl.clip_text = true
			meta_lbl.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
			meta_lbl.modulate = IronHorizonUiTheme.COLOR_TEXT_MUTED
			meta_lbl.add_theme_font_size_override("font_size", IronHorizonUiTheme.small_font_size(0.95))
			meta_row.add_child(meta_lbl)

			# Small clickable key-unit portrait chips
			var key_units := get_key_units_for_scenario(sid)
			if not key_units.is_empty():
				var chips_row := HBoxContainer.new()
				chips_row.name = "KeyUnitChips_" + sid
				chips_row.add_theme_constant_override("separation", 4)
				card_vbox.add_child(chips_row)
				for uid in key_units:
					var chip := _make_unit_portrait_chip(uid, fc, true)
					chips_row.add_child(chip)

func _make_unit_portrait_chip(entity_id: String, faction_code: String, mini_chip: bool) -> Button:
	var btn := Button.new()
	btn.name = "UnitChip_" + entity_id
	btn.text = ""
	btn.focus_mode = Control.FOCUS_NONE
	btn.clip_contents = true
	btn.set_meta("entity_id", entity_id)
	btn.custom_minimum_size = Vector2(48.0, 48.0) if mini_chip else Vector2(138.0, 48.0)
	IronHorizonUiTheme.apply_button(btn, faction_code, "normal")

	var margin := MarginContainer.new()
	margin.set_anchors_and_offsets_preset(Control.PRESET_FULL_RECT)
	margin.mouse_filter = Control.MOUSE_FILTER_IGNORE
	margin.add_theme_constant_override("margin_left", 4)
	margin.add_theme_constant_override("margin_right", 4)
	margin.add_theme_constant_override("margin_top", 4)
	margin.add_theme_constant_override("margin_bottom", 4)
	btn.add_child(margin)

	var row := HBoxContainer.new()
	row.mouse_filter = Control.MOUSE_FILTER_IGNORE
	row.add_theme_constant_override("separation", 6)
	row.alignment = BoxContainer.ALIGNMENT_CENTER if mini_chip else BoxContainer.ALIGNMENT_BEGIN
	margin.add_child(row)

	var p_sz := Vector2(34.0, 34.0) if mini_chip else Vector2(36.0, 36.0)
	var pbox := Control.new()
	pbox.custom_minimum_size = p_sz
	pbox.size = p_sz
	pbox.clip_contents = true
	pbox.mouse_filter = Control.MOUSE_FILTER_IGNORE
	pbox.size_flags_vertical = Control.SIZE_SHRINK_CENTER
	row.add_child(pbox)

	var hull_rect := TextureRect.new()
	hull_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	pbox.add_child(hull_rect)
	var turret_rect := TextureRect.new()
	turret_rect.mouse_filter = Control.MOUSE_FILTER_IGNORE
	turret_rect.visible = false
	pbox.add_child(turret_rect)

	if _catalog != null:
		var layers := _catalog.get_portrait_layers(entity_id)
		IronHorizonUiTheme.apply_portrait_layers(p_sz, hull_rect, turret_rect, layers, 2)

	if not mini_chip:
		var nlbl := Label.new()
		nlbl.text = _catalog.get_name_for(entity_id, _arabic_rtl) if _catalog != null else entity_id
		nlbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
		nlbl.clip_text = true
		nlbl.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		nlbl.size_flags_horizontal = Control.SIZE_EXPAND_FILL
		nlbl.size_flags_vertical = Control.SIZE_SHRINK_CENTER
		nlbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
		nlbl.add_theme_font_size_override("font_size", IronHorizonUiTheme.small_font_size(1.0))
		nlbl.modulate = IronHorizonUiTheme.COLOR_TEXT_PRIMARY
		row.add_child(nlbl)

	var captured_uid := entity_id
	btn.pressed.connect(func():
		if hud_owner != null:
			hud_owner.show_entity_info(captured_uid, btn.get_global_rect())
	)
	return btn

func _update_mission_briefing_panel() -> void:
	var selected_entry: Dictionary = {}
	for m in _mission_catalog:
		if str(m.get("scenario_id", "")) == _selected_scenario_id:
			selected_entry = m
			break
	if selected_entry.is_empty() and _mission_catalog.size() > 0:
		selected_entry = _mission_catalog[0]
		_selected_scenario_id = str(selected_entry.get("scenario_id", ""))

	for card in _mission_card_panels:
		var c_sid := str(card.get_meta("scenario_id", ""))
		var c_fc := str(card.get_meta("faction_code", "atc"))
		card.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("header" if c_sid == _selected_scenario_id else "card", c_fc))

	for btn in _mission_select_buttons:
		var b_sid := str(btn.get_meta("scenario_id", ""))
		var b_tkey := str(btn.get_meta("title_key", b_sid))
		var b_fc := str(btn.get_meta("faction_code", "atc"))
		btn.text = _loc(b_tkey)
		btn.alignment = HORIZONTAL_ALIGNMENT_LEFT
		IronHorizonUiTheme.apply_button(btn, b_fc, "active" if b_sid == _selected_scenario_id else "normal")

	if selected_entry.is_empty():
		return
	var title_k := str(selected_entry.get("title_key", ""))
	var brief_k := str(selected_entry.get("briefing_key", ""))
	var map_id := str(selected_entry.get("map_id", ""))
	var faction_code := str(selected_entry.get("player_faction", "atc")).to_lower()
	var faction_disp := _loc_faction_name(faction_code)
	var map_disp := _loc_map_name(map_id)
	var obj_cnt := int(selected_entry.get("objective_count", 0))

	if _mission_detail_panel != null:
		_mission_detail_panel.add_theme_stylebox_override("panel", IronHorizonUiTheme.panel_style("card", faction_code))
	if _mission_briefing_faction_badge != null:
		_mission_briefing_faction_badge.text = "%s: %s" % [_loc("mission_faction"), faction_disp]
		_mission_briefing_faction_badge.modulate = IronHorizonUiTheme.faction_color(faction_code)
	_mission_briefing_title.text = _loc(title_k)
	_mission_briefing_meta.text = "%s: %s  |  %s: %d" % [
		_loc("mission_map"),
		map_disp,
		_loc("mission_objectives"),
		obj_cnt,
	]
	_mission_briefing_body.text = _loc(brief_k)
	if _btn_launch_mission != null:
		IronHorizonUiTheme.apply_button(_btn_launch_mission, faction_code, "active")

	# Populate detailed key-unit portrait chips
	if _mission_key_units_flow != null:
		for ch in _mission_key_units_flow.get_children():
			ch.queue_free()
		var key_units := get_key_units_for_scenario(_selected_scenario_id)
		for uid in key_units:
			var chip := _make_unit_portrait_chip(uid, faction_code, false)
			_mission_key_units_flow.add_child(chip)

func _populate_objectives_panel(sh: Dictionary) -> void:
	if _objectives_rows == null or _objectives_panel == null:
		return
	var objs: Array = sh.get("objectives", [])
	var sig := "%s|%s|%.2f|" % [_last_scenario_id, "ar" if _arabic_rtl else "en", _ui_scale]
	for obj_raw in objs:
		if typeof(obj_raw) != TYPE_DICTIONARY:
			continue
		var obj: Dictionary = obj_raw
		sig += "%s:%d:%d:%d;" % [
			str(obj.get("objective_id", "")),
			int(obj.get("state", 0)),
			int(obj.get("progress_current", 0)),
			int(obj.get("progress_target", 1)),
		]
	if sig == _last_objectives_sig:
		return
	_last_objectives_sig = sig

	for ch in _objectives_rows.get_children():
		ch.queue_free()

	var shown := 0
	var font_px := int(round(12.0 * lerpf(1.0, _ui_scale, 0.50)))
	for obj_raw in objs:
		if typeof(obj_raw) != TYPE_DICTIONARY:
			continue
		var obj: Dictionary = obj_raw
		var st := int(obj.get("state", 0))
		if st == 0:
			continue # Hidden objectives stay hidden until activated by ScenarioRunner!
		if shown >= 4:
			break
		var is_bonus := bool(obj.get("is_bonus", false))
		var p_cur := int(obj.get("progress_current", 0))
		var p_tgt := maxi(1, int(obj.get("progress_target", 1)))
		var tkey := str(obj.get("title_key", obj.get("objective_id", "OBJ")))
		var badge := "▶"
		var col := IronHorizonUiTheme.COLOR_TEXT_PRIMARY
		if st == 2:
			badge = "✓"
			col = IronHorizonUiTheme.COLOR_SUCCESS
		elif st == 3:
			badge = "✗"
			col = IronHorizonUiTheme.COLOR_DANGER
		var prefix := ("[%s] " % _loc("bonus")) if is_bonus else ""
		var prog := (" (%d/%d)" % [p_cur, p_tgt]) if p_tgt > 1 else ""
		var lbl := Label.new()
		lbl.text = "%s %s%s%s" % [badge, prefix, _loc(tkey), prog]
		lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
		lbl.modulate = col
		lbl.add_theme_font_size_override("font_size", font_px)
		lbl.text_overrun_behavior = TextServer.OVERRUN_TRIM_ELLIPSIS
		lbl.mouse_filter = Control.MOUSE_FILTER_IGNORE
		_objectives_rows.add_child(lbl)
		shown += 1

	_objectives_header.text = _loc("objectives")
	_objectives_panel.visible = shown > 0
	call_deferred("_apply_gameplay_overlay_rects")

func _populate_outcome_modal(sh: Dictionary, outcome: int) -> void:
	if _outcome_objs_col == null:
		return
	var objs: Array = sh.get("objectives", [])
	var osig := "%s|%d|%s|" % [_last_scenario_id, outcome, "ar" if _arabic_rtl else "en"]
	for obj_raw in objs:
		if typeof(obj_raw) == TYPE_DICTIONARY:
			var obj: Dictionary = obj_raw
			osig += "%s:%d;" % [str(obj.get("objective_id", "")), int(obj.get("state", 0))]
	if osig == _last_outcome_sig:
		return
	_last_outcome_sig = osig

	for ch in _outcome_objs_col.get_children():
		ch.queue_free()

	if outcome == 1:
		_outcome_title_lbl.text = _loc("victory_title")
		_outcome_title_lbl.modulate = IronHorizonUiTheme.COLOR_SUCCESS
	elif outcome == 2:
		_outcome_title_lbl.text = _loc("defeat_title")
		_outcome_title_lbl.modulate = IronHorizonUiTheme.COLOR_DANGER
	else:
		_outcome_title_lbl.text = _loc("draw_title")
		_outcome_title_lbl.modulate = IronHorizonUiTheme.COLOR_WARNING

	var tkey := str(sh.get("title_key", ""))
	_outcome_summary_lbl.text = _loc(tkey) if not tkey.is_empty() else _last_scenario_id

	for obj_raw in objs:
		if typeof(obj_raw) != TYPE_DICTIONARY:
			continue
		var obj: Dictionary = obj_raw
		var st := int(obj.get("state", 0))
		var is_bonus := bool(obj.get("is_bonus", false))
		var otkey := str(obj.get("title_key", obj.get("objective_id", "")))
		var badge := "✓" if st == 2 else ("✗" if st == 3 else "•")
		var col := IronHorizonUiTheme.COLOR_SUCCESS if st == 2 else (IronHorizonUiTheme.COLOR_DANGER if st == 3 else IronHorizonUiTheme.COLOR_TEXT_MUTED)
		var prefix := ("[%s] " % _loc("bonus")) if is_bonus else ""
		var lbl := Label.new()
		lbl.text = "%s %s%s" % [badge, prefix, _loc(otkey)]
		lbl.modulate = col
		lbl.horizontal_alignment = HORIZONTAL_ALIGNMENT_LEFT
		lbl.add_theme_font_size_override("font_size", 15)
		_outcome_objs_col.add_child(lbl)

func _update_highlight_ring() -> void:
	if _highlight_ring == null:
		return
	if _current_highlight_id.is_empty() or _current_highlight_id == "none":
		_highlight_ring.set_target(Rect2(), false, "")
		return
	if _current_highlight_id == "radial_wheel":
		var vp_sz := get_viewport().get_visible_rect().size
		var box := Rect2(vp_sz.x * 0.5 - 64.0, vp_sz.y * 0.50 - 64.0, 128.0, 128.0)
		_highlight_ring.set_target(box, true, _loc("radial_hint"))
		return
	if hud_owner != null and hud_owner.has_method("get_hud_control_for_highlight"):
		var target_ctrl: Control = hud_owner.call("get_hud_control_for_highlight", _current_highlight_id)
		if target_ctrl != null and target_ctrl.is_visible_in_tree():
			var r := target_ctrl.get_global_rect().grow(4.0)
			_highlight_ring.set_target(r, false, "")
			return
	_highlight_ring.set_target(Rect2(), false, "")

func _apply_layout_and_localization() -> void:
	var dir := Control.LAYOUT_DIRECTION_RTL if _arabic_rtl else Control.LAYOUT_DIRECTION_LTR
	if _objectives_panel != null:
		_objectives_panel.layout_direction = Control.LAYOUT_DIRECTION_LTR
	if _objectives_col != null:
		_objectives_col.layout_direction = dir
	if _taccom_banner != null:
		_taccom_banner.layout_direction = Control.LAYOUT_DIRECTION_LTR
	if _taccom_lbl != null:
		_taccom_lbl.layout_direction = dir
	if _mission_modal_panel != null:
		_mission_modal_panel.layout_direction = dir
	if _outcome_panel != null:
		_outcome_panel.layout_direction = dir

	if _mission_modal_title != null:
		_mission_modal_title.text = _loc("missions_title")
	if _mission_key_units_hdr != null:
		_mission_key_units_hdr.text = _loc("mission_key_units")
	if _mission_key_units_hint != null:
		_mission_key_units_hint.text = _loc("mission_tap_for_info")
	if _btn_launch_mission != null:
		_btn_launch_mission.text = _loc("launch")
	if _btn_close_missions != null:
		_btn_close_missions.text = _loc("close")
	if _btn_outcome_restart != null:
		_btn_outcome_restart.text = _loc("restart")
	if _btn_outcome_missions != null:
		_btn_outcome_missions.text = _loc("mission_select")
	if _btn_outcome_dismiss != null:
		_btn_outcome_dismiss.text = _loc("dismiss")

	if _mission_modal_backdrop != null and _mission_modal_backdrop.visible:
		_rebuild_mission_list_cards()
		_update_mission_briefing_panel()
	_last_objectives_sig = ""
	_last_outcome_sig = ""
	if not latest_scenario_hud.is_empty() and bool(latest_scenario_hud.get("active", false)):
		_populate_objectives_panel(latest_scenario_hud)

	_apply_gameplay_overlay_rects()
	_apply_modal_rects()

func _apply_gameplay_overlay_rects() -> void:
	var vp_sz := get_viewport().get_visible_rect().size
	if vp_sz.x <= 1.0 or vp_sz.y <= 1.0:
		return
	var inset_l := _safe_insets_canvas.x
	var inset_t := _safe_insets_canvas.y
	var inset_r := _safe_insets_canvas.z
	var margin_x := roundf(10.0 * lerpf(1.0, _ui_scale, 0.30))
	var top_y := inset_t + _top_bar_h + roundf(8.0 * lerpf(1.0, _ui_scale, 0.30))

	if _objectives_panel != null:
		var obj_w := roundf(224.0 * lerpf(1.0, _ui_scale, 0.45))
		var obj_min_h := maxf(roundf(44.0 * lerpf(1.0, _ui_scale, 0.40)), _objectives_panel.get_combined_minimum_size().y)
		# Keep objectives panel on the opposite top edge from the minimap (`RH`: Top-Right, `LH`: Top-Left).
		_objectives_panel.anchor_left = 0.0
		_objectives_panel.anchor_right = 0.0
		_objectives_panel.anchor_top = 0.0
		_objectives_panel.anchor_bottom = 0.0
		if not _left_handed:
			_objectives_panel.offset_left = vp_sz.x - margin_x - inset_r - obj_w
			_objectives_panel.offset_right = vp_sz.x - margin_x - inset_r
		else:
			_objectives_panel.offset_left = margin_x + inset_l
			_objectives_panel.offset_right = margin_x + inset_l + obj_w
		_objectives_panel.offset_top = top_y
		_objectives_panel.offset_bottom = top_y + obj_min_h

	if _taccom_banner != null:
		var tac_w := clampf(vp_sz.x * 0.38, 420.0, 760.0)
		var tac_x0 := (vp_sz.x - tac_w) * 0.5
		var tac_h := roundf(34.0 * lerpf(1.0, _ui_scale, 0.40))
		_taccom_banner.anchor_left = 0.0
		_taccom_banner.anchor_right = 0.0
		_taccom_banner.anchor_top = 0.0
		_taccom_banner.anchor_bottom = 0.0
		_taccom_banner.offset_left = tac_x0
		_taccom_banner.offset_right = tac_x0 + tac_w
		_taccom_banner.offset_top = top_y
		_taccom_banner.offset_bottom = top_y + tac_h

func _apply_modal_rects() -> void:
	var vp_sz := get_viewport().get_visible_rect().size
	if vp_sz.x <= 1.0 or vp_sz.y <= 1.0:
		return
	if _mission_modal_panel != null:
		var mw := clampf(vp_sz.x * 0.74, 680.0, 1140.0)
		var mh := clampf(vp_sz.y * 0.78, 440.0, 720.0)
		_mission_modal_panel.custom_minimum_size = Vector2(mw, mh)

	if _outcome_panel != null:
		var ow := clampf(vp_sz.x * 0.46, 460.0, 680.0)
		var oh := clampf(vp_sz.y * 0.48, 300.0, 440.0)
		_outcome_panel.custom_minimum_size = Vector2(ow, oh)

func _ensure_i18n_loaded() -> void:
	if hud_owner != null and hud_owner.has_method("get_i18n_dict"):
		var en_d: Variant = hud_owner.call("get_i18n_dict", false)
		var ar_d: Variant = hud_owner.call("get_i18n_dict", true)
		if typeof(en_d) == TYPE_DICTIONARY and not (en_d as Dictionary).is_empty():
			_i18n_en = en_d as Dictionary
		if typeof(ar_d) == TYPE_DICTIONARY and not (ar_d as Dictionary).is_empty():
			_i18n_ar = ar_d as Dictionary
	if _i18n_en.is_empty():
		_i18n_en = _load_json_file("data/i18n/en.json")
	if _i18n_ar.is_empty():
		_i18n_ar = _load_json_file("data/i18n/ar.json")

func _load_json_file(rel_path: String) -> Dictionary:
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

func _loc_faction_name(faction_code: String) -> String:
	var loc: Dictionary = _i18n_ar if _arabic_rtl else _i18n_en
	var facs: Variant = loc.get("factions", null)
	if typeof(facs) == TYPE_DICTIONARY and (facs as Dictionary).has(faction_code):
		var rec: Variant = (facs as Dictionary)[faction_code]
		if typeof(rec) == TYPE_DICTIONARY:
			var short_name := str((rec as Dictionary).get("short", ""))
			var full_name := str((rec as Dictionary).get("name", ""))
			if not short_name.is_empty() and not full_name.is_empty():
				return "%s (%s)" % [short_name, full_name]
	return faction_code.to_upper()

func _loc_map_name(map_id: String) -> String:
	var loc: Dictionary = _i18n_ar if _arabic_rtl else _i18n_en
	var maps_tbl: Variant = loc.get("maps", null)
	if typeof(maps_tbl) == TYPE_DICTIONARY and (maps_tbl as Dictionary).has(map_id):
		var rec: Variant = (maps_tbl as Dictionary)[map_id]
		if typeof(rec) == TYPE_DICTIONARY:
			var n := str((rec as Dictionary).get("name", ""))
			if not n.is_empty():
				return n
	return map_id.replace("official_", "").to_upper()

func _loc(key: String) -> String:
	var loc: Dictionary = _i18n_ar if _arabic_rtl else _i18n_en
	var scen_tbl: Variant = loc.get("scenarios", null)
	if typeof(scen_tbl) == TYPE_DICTIONARY and (scen_tbl as Dictionary).has(key):
		return str((scen_tbl as Dictionary)[key])
	var ui_tbl: Variant = loc.get("ui", null)
	if typeof(ui_tbl) == TYPE_DICTIONARY and (ui_tbl as Dictionary).has(key):
		return str((ui_tbl as Dictionary)[key])
	var table: Dictionary = LOC_AR if _arabic_rtl else LOC_EN
	if table.has(key):
		return str(table[key])
	return key

static func _make_modal_button(text: String, on_pressed: Callable, faction: String = "atc", state: String = "normal") -> Button:
	var btn := Button.new()
	btn.text = text
	btn.custom_minimum_size = Vector2(96.0, 48.0) # Strict >= 48dp touch target
	btn.focus_mode = Control.FOCUS_NONE
	btn.add_theme_font_size_override("font_size", 15)
	IronHorizonUiTheme.apply_button(btn, faction, state)
	btn.pressed.connect(on_pressed)
	return btn

class _TutorialHighlightRing extends Control:
	var target_rect: Rect2 = Rect2()
	var active: bool = false
	var hint_text: String = ""

	func set_target(r: Rect2, is_active_flag_or_hint: bool, hint: String) -> void:
		var has_rect := r.size.x > 1.0 and r.size.y > 1.0
		target_rect = r
		active = has_rect or is_active_flag_or_hint
		hint_text = hint
		queue_redraw()

	func _process(_delta: float) -> void:
		if active:
			queue_redraw()

	func _draw() -> void:
		if not active or target_rect.size.x <= 1.0 or target_rect.size.y <= 1.0:
			return
		var pulse := 0.55 + 0.45 * sin(float(Time.get_ticks_msec()) * 0.008)
		var gold := Color(1.0, 0.84, 0.18, 0.88 * pulse + 0.12)
		var cyan := Color(0.28, 0.92, 1.0, 0.72 * pulse + 0.15)
		draw_rect(target_rect, Color(1.0, 0.84, 0.18, 0.10 * pulse), true)
		draw_rect(target_rect, gold, false, 3.5)
		draw_rect(target_rect.grow(3.0), cyan, false, 2.0)
		if not hint_text.is_empty():
			var font := ThemeDB.fallback_font
			if font != null:
				draw_string(font, Vector2(target_rect.position.x, target_rect.end.y + 20.0), hint_text, HORIZONTAL_ALIGNMENT_CENTER, target_rect.size.x, 14, gold)
