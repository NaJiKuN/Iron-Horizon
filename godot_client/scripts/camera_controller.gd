extends Node3D
class_name CameraController

## IRON HORIZON: 45-82 deg Zoom-Coupled Tactical Camera Controller
## Thin GDScript only: Dominant-Intent 2-finger pinch/yaw lock (>18 deg),
## 48dp auto-compass reset, Strategic Zoom NATO icon transition, desktop parity.

signal strategic_zoom_changed(is_strategic: bool)
signal compass_yaw_changed(yaw_deg: float)

const MIN_ZOOM_M := 22.0
const MAX_ZOOM_M := 145.0
const STRATEGIC_ZOOM_THRESHOLD_M := 98.0
const MIN_PITCH_DEG := 45.0
const MAX_PITCH_DEG := 82.0
const YAW_LOCK_THRESHOLD_DEG := 18.0
const MAP_MIN_M := 6.0
const MAP_MAX_M := 378.0

@export var camera_node: Camera3D

var focus_pos := Vector3(72.0, 0.0, 72.0)
var zoom_dist_m := 48.0
var yaw_deg := 0.0
var pan_velocity := Vector2.ZERO
var is_strategic_zoom := false

# Dominant-Intent 2-finger gesture lock: 0=None, 1=PinchZoom, 2=YawRotate
var _gesture_lock_mode := 0
var _accum_yaw_deg := 0.0


func _ready() -> void:
	if camera_node == null:
		camera_node = get_node_or_null("Camera3D") as Camera3D
	_apply_camera_transform()


func _process(delta: float) -> void:
	var dt := clampf(delta, 0.0, 0.1)
	_handle_keyboard_pan(dt)
	if pan_velocity.length_squared() > 0.01:
		apply_world_pan(pan_velocity * dt)
		pan_velocity = pan_velocity.lerp(Vector2.ZERO, minf(1.0, dt * 8.5))
	_apply_camera_transform()


func _handle_keyboard_pan(dt: float) -> void:
	var move := Vector2.ZERO
	if Input.is_key_pressed(KEY_W) or Input.is_key_pressed(KEY_UP):
		move.y -= 1.0
	if Input.is_key_pressed(KEY_S) or Input.is_key_pressed(KEY_DOWN):
		move.y += 1.0
	if Input.is_key_pressed(KEY_A) or Input.is_key_pressed(KEY_LEFT):
		move.x -= 1.0
	if Input.is_key_pressed(KEY_D) or Input.is_key_pressed(KEY_RIGHT):
		move.x += 1.0
	if move.length_squared() > 0.0:
		var speed := lerpf(38.0, 125.0, get_zoom_ratio())
		apply_screen_pan(move.normalized() * speed * dt)


func get_zoom_ratio() -> float:
	return clampf((zoom_dist_m - MIN_ZOOM_M) / (MAX_ZOOM_M - MIN_ZOOM_M), 0.0, 1.0)


func get_pitch_deg() -> float:
	return lerpf(MIN_PITCH_DEG, MAX_PITCH_DEG, get_zoom_ratio())


func apply_screen_pan(delta_xz: Vector2) -> void:
	var yaw_rad := deg_to_rad(yaw_deg)
	var cos_y := cos(yaw_rad)
	var sin_y := sin(yaw_rad)
	var wx := delta_xz.x * cos_y - delta_xz.y * sin_y
	var wz := delta_xz.x * sin_y + delta_xz.y * cos_y
	apply_world_pan(Vector2(wx, wz))


func apply_world_pan(delta_world_xz: Vector2) -> void:
	focus_pos.x = clampf(focus_pos.x + delta_world_xz.x, MAP_MIN_M, MAP_MAX_M)
	focus_pos.z = clampf(focus_pos.z + delta_world_xz.y, MAP_MIN_M, MAP_MAX_M)


func set_inertial_velocity(vel_world_xz: Vector2) -> void:
	pan_velocity = vel_world_xz


func apply_zoom_delta(delta_m: float) -> void:
	zoom_dist_m = clampf(zoom_dist_m + delta_m, MIN_ZOOM_M, MAX_ZOOM_M)
	var now_strat := zoom_dist_m >= STRATEGIC_ZOOM_THRESHOLD_M
	if now_strat != is_strategic_zoom:
		is_strategic_zoom = now_strat
		strategic_zoom_changed.emit(is_strategic_zoom)


func begin_two_finger_camera_gesture() -> void:
	_gesture_lock_mode = 0
	_accum_yaw_deg = 0.0


func update_two_finger_pinch_or_yaw(pinch_delta_px: float, angle_delta_deg: float) -> void:
	_accum_yaw_deg += angle_delta_deg
	if _gesture_lock_mode == 0:
		if absf(_accum_yaw_deg) >= YAW_LOCK_THRESHOLD_DEG:
			_gesture_lock_mode = 2
		elif absf(pinch_delta_px) >= 12.0:
			_gesture_lock_mode = 1

	if _gesture_lock_mode == 2:
		yaw_deg = wrapf(yaw_deg + angle_delta_deg, -180.0, 180.0)
		compass_yaw_changed.emit(yaw_deg)
	elif _gesture_lock_mode == 1:
		apply_zoom_delta(-pinch_delta_px * 0.22)


func reset_compass_north() -> void:
	yaw_deg = 0.0
	compass_yaw_changed.emit(yaw_deg)
	_apply_camera_transform()


func jump_to_world_xz(world_x: float, world_z: float) -> void:
	focus_pos.x = clampf(world_x, MAP_MIN_M, MAP_MAX_M)
	focus_pos.z = clampf(world_z, MAP_MIN_M, MAP_MAX_M)
	pan_velocity = Vector2.ZERO
	_apply_camera_transform()


func _apply_camera_transform() -> void:
	if camera_node == null:
		return
	var pitch_rad := deg_to_rad(get_pitch_deg())
	var yaw_rad := deg_to_rad(yaw_deg)
	var horiz := cos(pitch_rad) * zoom_dist_m
	var vert := sin(pitch_rad) * zoom_dist_m
	var offset := Vector3(sin(yaw_rad) * horiz, vert, cos(yaw_rad) * horiz)
	camera_node.global_position = focus_pos + offset
	camera_node.look_at(focus_pos, Vector3.UP)
