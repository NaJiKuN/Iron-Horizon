extends Node3D
class_name MainMatchController

## IRON HORIZON: Thin Main Match Scene Controller
## Wires IronHorizonSimBridge (C++20 GDExtension), CameraController, TouchInputFsm, and HudController.
## Zero per-unit GDScript loops!

@onready var sim_bridge: Node = $IronHorizonSimBridge
@onready var platform_services: PlatformServices = $PlatformServices
@onready var sun_light: DirectionalLight3D = $DirectionalLight3D
@onready var camera_controller: CameraController = $CameraRig
@onready var touch_fsm: TouchInputFsm = $TouchInputFsm
@onready var hud_controller: HudController = $HudCanvasLayer


func _ready() -> void:
	if sim_bridge == null:
		push_error("MainMatchController: IronHorizonSimBridge node missing!")
		return
	var data_dir := ProjectSettings.globalize_path("res://").path_join("../data")
	var ok: bool = sim_bridge.initialize_vertical_slice_match(data_dir, 0)
	if not ok:
		push_error("MainMatchController: initialize_vertical_slice_match failed!")
		return

	touch_fsm.configure(sim_bridge, camera_controller)
	hud_controller.configure(sim_bridge, camera_controller, touch_fsm)
	camera_controller.strategic_zoom_changed.connect(func(active: bool):
		sim_bridge.set_strategic_zoom_active(active)
	)
	if platform_services != null and sun_light != null:
		platform_services.quality_tier_changed.connect(func(_tier: int, _scale: float, shadow_dist: float, _vfx_scale: float):
			sun_light.directional_shadow_max_distance = shadow_dist
		)
	camera_controller.jump_to_world_xz(72.0, 72.0)


func _process(delta: float) -> void:
	if platform_services != null:
		platform_services.record_frame_delta(delta)
	if sim_bridge != null and sim_bridge.is_initialized():
		sim_bridge.step_frame(delta, camera_controller.camera_node)
