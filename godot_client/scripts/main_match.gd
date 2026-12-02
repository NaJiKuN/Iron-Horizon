class_name IronHorizonMainMatch
extends Node3D

## Thin scene coordinator wiring IronHorizonSimBridge, IronHorizonCameraController,
## IronHorizonTouchInputFsm, and IronHorizonHudController with ZERO per-unit GDScript loops.

const MAP_CYCLE_ENTRIES: Array[Dictionary] = [
	{"id": "vertical_slice", "label_en": "SLICE", "label_ar": "شريحة", "path": "", "preset": "1v1", "seed": 420303},
	{"id": "official_metro_crossing", "label_en": "METRO", "label_ar": "مترو", "path": "res://../data/maps/official_metro_crossing.json", "preset": "1v1", "seed": 420601},
	{"id": "official_scorched_wadi", "label_en": "WADI", "label_ar": "وادي", "path": "res://../data/maps/official_scorched_wadi.json", "preset": "1v1", "seed": 420602},
	{"id": "official_highland_hydro_dam", "label_en": "DAM", "label_ar": "سد", "path": "res://../data/maps/official_highland_hydro_dam.json", "preset": "1v1", "seed": 420603},
	{"id": "official_archipelago_strait", "label_en": "STRAIT", "label_ar": "مضيق", "path": "res://../data/maps/official_archipelago_strait.json", "preset": "2v2", "seed": 420604},
]

@export var auto_boot_on_ready: bool = true
@export var default_map_tiles: Vector2i = Vector2i(64, 64)
@export var default_seed: int = 420303

@onready var platform_services: IronHorizonPlatformServices = $PlatformServices
@onready var sim_bridge: Node = $SimBridge
@onready var protected_audio_mixer: IronHorizonProtectedAudioMixer = $ProtectedAudioMixer
@onready var camera_rig: IronHorizonCameraController = $CameraRig
@onready var touch_fsm: IronHorizonTouchInputFsm = $TouchInputFsm
@onready var hud_layer: IronHorizonHudController = $HudLayer

var is_booted: bool = false
var current_map_cycle_index: int = 0

func _ready() -> void:
	if platform_services != null and not platform_services.thermal_tier_changed.is_connected(_on_thermal_tier_changed):
		platform_services.thermal_tier_changed.connect(_on_thermal_tier_changed)
	if auto_boot_on_ready and not is_booted:
		boot_match(default_map_tiles.x, default_map_tiles.y, default_seed)

func boot_match(map_w: int, map_h: int, seed_val: int) -> bool:
	if sim_bridge == null:
		return false
	var ok: bool = bool(sim_bridge.call("boot_vertical_slice", map_w, map_h, seed_val))
	if not ok:
		return false
	current_map_cycle_index = 0
	return _bind_post_boot(map_w, map_h, Vector2i(4200, 4800))

func boot_official_map(
	map_json_path: String,
	preset_name: String,
	seed_val: int,
	ai_enabled: bool = true
) -> bool:
	if sim_bridge == null:
		return false
	var ok: bool = bool(
		sim_bridge.call("boot_official_map", map_json_path, preset_name, seed_val, ai_enabled)
	)
	if not ok:
		return false
	var w: int = int(sim_bridge.call("map_width"))
	var h: int = int(sim_bridge.call("map_height"))
	var meta: Dictionary = sim_bridge.call("get_official_map_metadata")
	var loaded_id := str(meta.get("map_id", ""))
	for i in range(MAP_CYCLE_ENTRIES.size()):
		if str(MAP_CYCLE_ENTRIES[i]["id"]) == loaded_id:
			current_map_cycle_index = i
			break
	var spawn_cm := Vector2i(
		int(meta.get("first_spawn_x_cm", 4200)),
		int(meta.get("first_spawn_y_cm", 4800))
	)
	return _bind_post_boot(w, h, spawn_cm)

func boot_full_roster_showcase(
	map_w: int = 96,
	map_h: int = 96,
	seed_val: int = 420701,
	sub_cmdr_slot0: String = "atc_sterling_helion_def",
	sub_cmdr_slot1: String = "vid_chen_arc_emp",
	sub_cmdr_slot2: String = "hfs_nyx_ew_chameleon"
) -> bool:
	if sim_bridge == null:
		return false
	var ok: bool = bool(
		sim_bridge.call(
			"boot_full_roster_showcase",
			map_w,
			map_h,
			seed_val,
			sub_cmdr_slot0,
			sub_cmdr_slot1,
			sub_cmdr_slot2
		)
	)
	if not ok:
		return false
	var w: int = int(sim_bridge.call("map_width"))
	var h: int = int(sim_bridge.call("map_height"))
	var meta: Dictionary = sim_bridge.call("get_official_map_metadata")
	var spawn_cm := Vector2i(
		int(meta.get("first_spawn_x_cm", 7800)),
		int(meta.get("first_spawn_y_cm", 6600))
	)
	return _bind_post_boot(w, h, spawn_cm)

func boot_600_combat_stress_showcase(
	map_w: int = 96,
	map_h: int = 96,
	seed_val: int = 420903
) -> bool:
	if sim_bridge == null:
		return false
	var ok: bool = bool(
		sim_bridge.call("boot_600_combat_stress_showcase", map_w, map_h, seed_val)
	)
	if not ok:
		return false
	var w: int = int(sim_bridge.call("map_width"))
	var h: int = int(sim_bridge.call("map_height"))
	var meta: Dictionary = sim_bridge.call("get_official_map_metadata")
	var spawn_cm := Vector2i(
		int(meta.get("first_spawn_x_cm", 14400)),
		int(meta.get("first_spawn_y_cm", 13800))
	)
	return _bind_post_boot(w, h, spawn_cm)

func boot_scenario(scenario_id_or_path: String) -> bool:
	if sim_bridge == null:
		return false
	var ok: bool = bool(sim_bridge.call("boot_scenario", scenario_id_or_path))
	if not ok:
		return false
	var w: int = int(sim_bridge.call("map_width"))
	var h: int = int(sim_bridge.call("map_height"))
	var meta: Dictionary = sim_bridge.call("get_official_map_metadata")
	var loaded_id := str(meta.get("map_id", ""))
	for i in range(MAP_CYCLE_ENTRIES.size()):
		if str(MAP_CYCLE_ENTRIES[i]["id"]) == loaded_id:
			current_map_cycle_index = i
			break
	var spawn_cm := Vector2i(
		int(meta.get("first_spawn_x_cm", 4200)),
		int(meta.get("first_spawn_y_cm", 4800))
	)
	return _bind_post_boot(w, h, spawn_cm)

func cycle_next_map() -> bool:
	var next_idx := (current_map_cycle_index + 1) % MAP_CYCLE_ENTRIES.size()
	var entry: Dictionary = MAP_CYCLE_ENTRIES[next_idx]
	if next_idx == 0:
		return boot_match(default_map_tiles.x, default_map_tiles.y, int(entry["seed"]))
	return boot_official_map(
		str(entry["path"]),
		str(entry["preset"]),
		int(entry["seed"]),
		true
	)

func get_current_map_label(arabic: bool = false) -> String:
	var idx := clampi(current_map_cycle_index, 0, MAP_CYCLE_ENTRIES.size() - 1)
	var entry: Dictionary = MAP_CYCLE_ENTRIES[idx]
	return str(entry["label_ar"] if arabic else entry["label_en"])

func _bind_post_boot(map_w: int, map_h: int, focus_cm: Vector2i) -> bool:
	is_booted = true

	if camera_rig != null:
		camera_rig.configure_map_bounds(map_w, map_h, focus_cm)
		camera_rig.set_quantized_zoom_preset(1, true)
		if not camera_rig.snap_quarter_turn_changed.is_connected(_on_camera_snap_changed):
			camera_rig.snap_quarter_turn_changed.connect(_on_camera_snap_changed)
		if not camera_rig.zoom_tier_changed.is_connected(_on_camera_zoom_tier_changed):
			camera_rig.zoom_tier_changed.connect(_on_camera_zoom_tier_changed)
		_sync_camera_culling_to_bridge()

	if protected_audio_mixer == null:
		protected_audio_mixer = get_node_or_null("ProtectedAudioMixer") as IronHorizonProtectedAudioMixer
	if protected_audio_mixer != null:
		var pack_path := ""
		if platform_services != null:
			pack_path = str(platform_services.get_mounted_packs_status().get("audio_pack_path", ""))
		protected_audio_mixer.mount_audio_pack(pack_path)
		protected_audio_mixer.bind_systems(sim_bridge, camera_rig)
		if camera_rig != null:
			protected_audio_mixer.set_strategic_zoom(camera_rig.is_strategic_zoom)
	if sim_bridge != null and camera_rig != null and sim_bridge.has_method("set_strategic_zoom_mode"):
		sim_bridge.call("set_strategic_zoom_mode", camera_rig.is_strategic_zoom)
	if sim_bridge != null and platform_services != null and sim_bridge.has_method("set_thermal_governor_tier"):
		sim_bridge.call("set_thermal_governor_tier", platform_services.get_quality_tier())

	if touch_fsm != null:
		touch_fsm.bind_systems(sim_bridge, camera_rig, 0)
	if hud_layer != null:
		hud_layer.bind_systems(sim_bridge, camera_rig, touch_fsm, 0, platform_services, protected_audio_mixer)
	return true

func _process(_delta: float) -> void:
	if is_booted:
		_sync_camera_culling_to_bridge()

func _on_camera_snap_changed(_snap_idx: int, _az_cdeg: int) -> void:
	_sync_camera_culling_to_bridge()

func _on_camera_zoom_tier_changed(_zoom_scale: float, is_strategic: bool) -> void:
	if sim_bridge != null and sim_bridge.has_method("set_strategic_zoom_mode"):
		sim_bridge.call("set_strategic_zoom_mode", is_strategic)
	if protected_audio_mixer != null:
		protected_audio_mixer.set_strategic_zoom(is_strategic)

func _on_thermal_tier_changed(new_tier: int, _source: String) -> void:
	if sim_bridge != null and sim_bridge.has_method("set_thermal_governor_tier"):
		sim_bridge.call("set_thermal_governor_tier", new_tier)

func _sync_camera_culling_to_bridge() -> void:
	if sim_bridge == null or camera_rig == null:
		return
	var bounds := camera_rig.get_frustum_ground_bounds_cm()
	sim_bridge.call(
		"set_camera_view_state",
		camera_rig.snap_quarter_turn,
		camera_rig.get_camera_azimuth_cdeg(),
		float(bounds.position.x) * 0.01 - 24.0,
		float(bounds.position.y) * 0.01 - 24.0,
		float(bounds.position.x + bounds.size.x) * 0.01 + 24.0,
		float(bounds.position.y + bounds.size.y) * 0.01 + 24.0
	)
