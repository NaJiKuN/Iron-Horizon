class_name IronHorizonMainMatch
extends Node3D

## Thin scene coordinator wiring IronHorizonSimBridge, IronHorizonCameraController,
## IronHorizonTouchInputFsm, and IronHorizonHudController with ZERO per-unit GDScript loops.

@export var auto_boot_on_ready: bool = true
@export var default_map_tiles: Vector2i = Vector2i(64, 64)
@export var default_seed: int = 420303

@onready var platform_services: IronHorizonPlatformServices = $PlatformServices
@onready var sim_bridge: Node = $SimBridge
@onready var camera_rig: IronHorizonCameraController = $CameraRig
@onready var touch_fsm: IronHorizonTouchInputFsm = $TouchInputFsm
@onready var hud_layer: IronHorizonHudController = $HudLayer

var is_booted: bool = false

func _ready() -> void:
	if auto_boot_on_ready and not is_booted:
		boot_match(default_map_tiles.x, default_map_tiles.y, default_seed)

func boot_match(map_w: int, map_h: int, seed_val: int) -> bool:
	if sim_bridge == null:
		return false
	var ok: bool = bool(sim_bridge.call("boot_vertical_slice", map_w, map_h, seed_val))
	if not ok:
		return false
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
	var spawn_cm := Vector2i(
		int(meta.get("first_spawn_x_cm", 4200)),
		int(meta.get("first_spawn_y_cm", 4800))
	)
	return _bind_post_boot(w, h, spawn_cm)

func _bind_post_boot(map_w: int, map_h: int, focus_cm: Vector2i) -> bool:
	is_booted = true

	if camera_rig != null:
		camera_rig.configure_map_bounds(map_w, map_h, focus_cm)
		camera_rig.set_quantized_zoom_preset(1, true)
		if not camera_rig.snap_quarter_turn_changed.is_connected(_on_camera_snap_changed):
			camera_rig.snap_quarter_turn_changed.connect(_on_camera_snap_changed)
		_sync_camera_culling_to_bridge()

	if touch_fsm != null:
		touch_fsm.bind_systems(sim_bridge, camera_rig, 0)
	if hud_layer != null:
		hud_layer.bind_systems(sim_bridge, camera_rig, touch_fsm, 0, platform_services)
	return true

func _process(_delta: float) -> void:
	if is_booted:
		_sync_camera_culling_to_bridge()

func _on_camera_snap_changed(_snap_idx: int, _az_cdeg: int) -> void:
	_sync_camera_culling_to_bridge()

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
