class_name IronHorizonCameraController
extends Node3D

## Normative True 2:1 Dimetric Orthographic Camera (v4.2 SPEC.md §3.1):
## - Locked 30.00 deg Pitch (-30.0 deg around local X; NEVER 35.264 deg!)
## - Locked 45.00 deg Azimuth (+45.0 deg + 90.0 deg * snap_index around world Y)
## - Sole canonical 48x24 px tile diamond -> S = 16 / sqrt(2) ~= 11.3137085 px/m
## - Exact 24 px integer elevation tier via Y_g = (z_cm / 100.0) * (sqrt(6.0) / 3.0)

signal zoom_tier_changed(zoom_scale: float, is_strategic_zoom: bool)
signal snap_quarter_turn_changed(snap_index: int, azimuth_cdeg: int)

const CANONICAL_PITCH_DEG: float = -30.0
const CANONICAL_BASE_YAW_DEG: float = 45.0
const PIXELS_PER_WORLD_METER: float = 11.313708498984761 # 16.0 / sqrt(2.0)
const CAMERA_BOOM_DISTANCE_M: float = 180.0

const ZOOM_TACTICAL_CLOSE: float = 1.5     # 0.75x ortho world span (closer magnification)
const ZOOM_STANDARD_CRISP: float = 1.0     # 1.0x canonical 1:1 pixel-crisp 48x24 tile diamond
const ZOOM_TACTICAL_WIDE: float = 0.666667 # 1.5x wider tactical overview
const ZOOM_STRATEGIC_OVERVIEW: float = 0.35

const STRATEGIC_TRANSITION_SPAN_MULT: float = 1.85
const ZOOM_SPAN_PRESETS: Array[float] = [0.75, 1.0, 1.5, 2.5]

@export var map_width_tiles: int = 128
@export var map_height_tiles: int = 128
@export var pan_damping: float = 10.0
@export var zoom_lerp_speed: float = 12.0

var camera_3d: Camera3D = null
var focus_ground_m: Vector3 = Vector3(48.0, 0.0, 48.0)
var pan_velocity_m: Vector2 = Vector2.ZERO
var target_span_multiplier: float = 1.0
var current_span_multiplier: float = 1.0
var snap_quarter_turn: int = 0 # 0 = 45 deg, 1 = 135 deg, 2 = 225 deg, 3 = 315 deg
var is_strategic_zoom: bool = false

func _ready() -> void:
	_ensure_camera_node()
	_apply_camera_transform(true)

func _ensure_camera_node() -> void:
	if camera_3d == null:
		camera_3d = get_node_or_null("Camera3D") as Camera3D
	if camera_3d == null:
		camera_3d = Camera3D.new()
		camera_3d.name = "Camera3D"
		add_child(camera_3d)
	camera_3d.projection = Camera3D.PROJECTION_ORTHOGONAL
	camera_3d.near = 0.5
	camera_3d.far = 600.0
	camera_3d.keep_aspect = Camera3D.KEEP_HEIGHT
	camera_3d.current = true

func configure_map_bounds(width_tiles: int, height_tiles: int, initial_focus_cm: Vector2i) -> void:
	map_width_tiles = maxi(16, width_tiles)
	map_height_tiles = maxi(16, height_tiles)
	focus_ground_m = Vector3(
		float(initial_focus_cm.x) * 0.01,
		0.0,
		float(initial_focus_cm.y) * 0.01
	)
	_clamp_focus_to_map()
	_apply_camera_transform(true)

func _process(delta: float) -> void:
	if pan_velocity_m.length_squared() > 0.0001:
		focus_ground_m.x += pan_velocity_m.x * delta
		focus_ground_m.z += pan_velocity_m.y * delta
		pan_velocity_m = pan_velocity_m.lerp(Vector2.ZERO, clampf(pan_damping * delta, 0.0, 1.0))
		_clamp_focus_to_map()

	if absf(current_span_multiplier - target_span_multiplier) > 0.0005:
		current_span_multiplier = lerpf(
			current_span_multiplier,
			target_span_multiplier,
			clampf(zoom_lerp_speed * delta, 0.0, 1.0)
		)
	else:
		current_span_multiplier = target_span_multiplier

	var now_strategic := current_span_multiplier >= STRATEGIC_TRANSITION_SPAN_MULT
	if now_strategic != is_strategic_zoom:
		is_strategic_zoom = now_strategic
		zoom_tier_changed.emit(current_span_multiplier, is_strategic_zoom)

	_apply_camera_transform(false)

func pan_screen_pixels(screen_delta_px: Vector2, inertia_velocity_px_per_sec: Vector2 = Vector2.ZERO) -> void:
	var meters_per_px := current_span_multiplier / PIXELS_PER_WORLD_METER
	var right_xz := get_ground_right_xz()
	var up_ground_xz := get_ground_up_xz()
	# Dragging finger right moves viewport left (world under finger stays anchored).
	var world_delta_xz := (-right_xz * screen_delta_px.x + up_ground_xz * screen_delta_px.y) * meters_per_px
	focus_ground_m.x += world_delta_xz.x
	focus_ground_m.z += world_delta_xz.y
	_clamp_focus_to_map()

	if inertia_velocity_px_per_sec.length_squared() > 1.0:
		pan_velocity_m = (-right_xz * inertia_velocity_px_per_sec.x + up_ground_xz * inertia_velocity_px_per_sec.y) * meters_per_px

func set_quantized_zoom_preset(preset_index: int, immediate: bool = false) -> void:
	var idx := clampi(preset_index, 0, ZOOM_SPAN_PRESETS.size() - 1)
	target_span_multiplier = ZOOM_SPAN_PRESETS[idx]
	if immediate:
		var prev_strategic := is_strategic_zoom
		current_span_multiplier = target_span_multiplier
		is_strategic_zoom = current_span_multiplier >= STRATEGIC_TRANSITION_SPAN_MULT
		_apply_camera_transform(true)
		if is_strategic_zoom != prev_strategic:
			zoom_tier_changed.emit(current_span_multiplier, is_strategic_zoom)

func step_zoom(direction: int) -> void:
	var best_idx := 1
	var best_dist := 999.0
	for i in range(ZOOM_SPAN_PRESETS.size()):
		var d := absf(ZOOM_SPAN_PRESETS[i] - target_span_multiplier)
		if d < best_dist:
			best_dist = d
			best_idx = i
	set_quantized_zoom_preset(clampi(best_idx + direction, 0, ZOOM_SPAN_PRESETS.size() - 1), false)

func rotate_snap_90(step_quarter_turns: int) -> void:
	snap_quarter_turn = posmod(snap_quarter_turn + step_quarter_turns, 4)
	_apply_camera_transform(true)
	snap_quarter_turn_changed.emit(snap_quarter_turn, get_camera_azimuth_cdeg())

func reset_north_up_compass() -> void:
	if snap_quarter_turn != 0:
		snap_quarter_turn = 0
		_apply_camera_transform(true)
		snap_quarter_turn_changed.emit(snap_quarter_turn, get_camera_azimuth_cdeg())

func get_camera_azimuth_cdeg() -> int:
	# Canonical snap 0 = +4500 cdeg, snap 1 = +13500, snap 2 = -13500, snap 3 = -4500.
	match snap_quarter_turn:
		0:
			return 4500
		1:
			return 13500
		2:
			return -13500
		_:
			return -4500

func get_ground_right_xz() -> Vector2:
	var yaw_rad := deg_to_rad(CANONICAL_BASE_YAW_DEG + 90.0 * float(snap_quarter_turn))
	return Vector2(cos(yaw_rad), -sin(yaw_rad))

func get_ground_up_xz() -> Vector2:
	# Screen +Y is downward; moving screen-up moves toward -X_g / -Z_g scaled by 1 / sin(30 deg) = 2.0.
	var yaw_rad := deg_to_rad(CANONICAL_BASE_YAW_DEG + 90.0 * float(snap_quarter_turn))
	return Vector2(-sin(yaw_rad), -cos(yaw_rad)) * 2.0

func screen_to_ray(screen_px: Vector2) -> Dictionary:
	_ensure_camera_node()
	return {
		"origin": camera_3d.project_ray_origin(screen_px),
		"dir": camera_3d.project_ray_normal(screen_px)
	}

func jump_to_world_cm(x_cm: int, y_cm: int) -> void:
	pan_velocity_m = Vector2.ZERO
	focus_ground_m.x = float(x_cm) * 0.01
	focus_ground_m.z = float(y_cm) * 0.01
	_clamp_focus_to_map()
	_apply_camera_transform(true)

func get_frustum_ground_bounds_cm() -> Rect2i:
	_ensure_camera_node()
	var vp_size := get_viewport().get_visible_rect().size
	if vp_size.x <= 1.0 or vp_size.y <= 1.0:
		vp_size = Vector2(1920.0, 1080.0)
	var half_h_m := camera_3d.size * 0.5
	var half_w_m := half_h_m * (vp_size.x / vp_size.y)
	var span_ground_x := half_w_m * 1.41421356
	var span_ground_z := half_h_m * 2.0
	var min_x_cm := int((focus_ground_m.x - span_ground_x) * 100.0)
	var min_y_cm := int((focus_ground_m.z - span_ground_z) * 100.0)
	var w_cm := int(span_ground_x * 200.0)
	var h_cm := int(span_ground_z * 200.0)
	return Rect2i(min_x_cm, min_y_cm, maxi(300, w_cm), maxi(300, h_cm))

func _clamp_focus_to_map() -> void:
	var max_x_m := float(map_width_tiles) * 3.0
	var max_z_m := float(map_height_tiles) * 3.0
	focus_ground_m.x = clampf(focus_ground_m.x, 0.0, max_x_m)
	focus_ground_m.z = clampf(focus_ground_m.z, 0.0, max_z_m)

func _apply_camera_transform(_snap_pixels: bool) -> void:
	_ensure_camera_node()
	var vp_rect := get_viewport().get_visible_rect()
	var vp_h := vp_rect.size.y if vp_rect.size.y > 1.0 else 1080.0
	# Exact orthographic vertical world height: H_m = (vp_height_px * span_mult) / S.
	camera_3d.size = (vp_h * current_span_multiplier) / PIXELS_PER_WORLD_METER

	var yaw_deg := CANONICAL_BASE_YAW_DEG + 90.0 * float(snap_quarter_turn)
	var basis_cam := Basis.from_euler(
		Vector3(deg_to_rad(CANONICAL_PITCH_DEG), deg_to_rad(yaw_deg), 0.0),
		EULER_ORDER_YXZ
	)
	var cam_back_dir := basis_cam.z.normalized()
	camera_3d.global_basis = basis_cam
	camera_3d.global_position = focus_ground_m + cam_back_dir * CAMERA_BOOM_DISTANCE_M
