extends Node
class_name TouchInputFsm

## IRON HORIZON: Exact Collision-Free Touch / Mouse FSM (SPEC.md Section 6.1)
## Zero Radial-vs-Formation overlap:
## - Tap (<250ms, <=10dp): Context-smart (Select/Move/Attack) + Double-Tap same-type select
## - Drag (>10dp before 250ms): Inertial Camera Pan (or 0ms Lasso when Lasso pill active)
## - Long-Press (>=260ms, <=10dp, configurable 240-380ms):
##     No selection -> Lasso box
##     With selection -> 6-Slice Radial Wheel committing on release at ANY drag >24dp
##                       (NEVER morphs into DrawFormation!)
## - DrawFormation strictly isolated:
##     Left-thumb Form hold-pill + right-thumb swipe, OR 2-finger parallel drag with selection.

enum State {
	IDLE,
	PRESS_PENDING,
	CAMERA_PAN,
	LASSO_SELECT,
	RADIAL_WHEEL,
	DRAW_FORMATION,
	BUILD_PLACEMENT,
}

const RADIAL_SLICES := [
	"Attack-Move",
	"Retreat-to-Repair",
	"Attack-Ground",
	"Stance",
	"+ Waypoint",
	"Ability / Evacuate",
]

const TAP_MAX_MS := 250.0
const DOUBLE_TAP_MAX_MS := 300.0
const DRAG_SLOP_DP := 10.0
const RADIAL_COMMIT_RADIUS_DP := 24.0

signal selection_changed(unit_ids: PackedInt32Array)
signal radial_wheel_updated(visible: bool, center_px: Vector2, active_slice: int)
signal radial_action_committed(slice_index: int, slice_name: String, world_pos: Vector3)
signal formation_committed(start_world: Vector3, end_world: Vector3)
signal lasso_rect_updated(visible: bool, rect_px: Rect2)

@export var long_press_ms := 260.0 # Configurable 240-380ms
@export var dp_scale := 1.0

var sim_bridge: Node = null
var camera_controller: CameraController = null

var state: State = State.IDLE
var selected_units := PackedInt32Array()
var lasso_pill_active := false
var form_pill_held := false
var pending_build_def_id := ""

# Active single-finger / primary touch tracking
var _primary_id := -1
var _press_start_px := Vector2.ZERO
var _last_px := Vector2.ZERO
var _press_elapsed_ms := 0.0
var _active_radial_slice := -1
var _radial_world_anchor := Vector3.ZERO
var _formation_start_world := Vector3.ZERO
var _formation_end_world := Vector3.ZERO
var _last_tap_ms := -1000.0
var _last_tap_entity_id := 0
var _clock_ms := 0.0

# 2-finger tracking for isolated DrawFormation vs Camera Pinch/Yaw
var _touches := {}
var _two_finger_start := {}

# Telemetry for automated adversarial testing
var last_committed_action := ""
var radial_commit_count := 0
var formation_commit_count := 0


func configure(bridge_node: Node, cam_ctrl: CameraController) -> void:
	sim_bridge = bridge_node
	camera_controller = cam_ctrl


func set_long_press_ms(ms: float) -> void:
	long_press_ms = clampf(ms, 240.0, 380.0)


func set_selected_units(unit_ids: PackedInt32Array) -> void:
	selected_units = unit_ids
	if sim_bridge != null and sim_bridge.has_method("set_selected_units"):
		sim_bridge.set_selected_units(selected_units)
	selection_changed.emit(selected_units)


func begin_build_placement(def_id: String) -> void:
	pending_build_def_id = def_id
	state = State.BUILD_PLACEMENT


func cancel_build_placement() -> void:
	pending_build_def_id = ""
	if state == State.BUILD_PLACEMENT:
		state = State.IDLE
	if sim_bridge != null and sim_bridge.has_method("set_build_ghost_preview"):
		sim_bridge.set_build_ghost_preview("", 0, 0, false)


func _process(delta: float) -> void:
	sim_advance_ms(delta * 1000.0)


func sim_advance_ms(delta_ms: float) -> void:
	_clock_ms += delta_ms
	if state == State.PRESS_PENDING:
		_press_elapsed_ms += delta_ms
		var dist_dp := _last_px.distance_to(_press_start_px) / maxf(dp_scale, 0.5)
		if _press_elapsed_ms >= long_press_ms and dist_dp <= DRAG_SLOP_DP:
			if selected_units.is_empty():
				state = State.LASSO_SELECT
				lasso_rect_updated.emit(true, Rect2(_press_start_px, Vector2.ZERO))
			else:
				state = State.RADIAL_WHEEL
				_active_radial_slice = -1
				_radial_world_anchor = _screen_to_ground(_press_start_px)
				radial_wheel_updated.emit(true, _press_start_px, -1)


func sim_touch_down(touch_id: int, pos_px: Vector2) -> void:
	_touches[touch_id] = pos_px

	if state == State.BUILD_PLACEMENT:
		var wp := _screen_to_ground(pos_px)
		if sim_bridge != null and not pending_build_def_id.is_empty():
			var tx := int(floor(wp.x / 3.0))
			var ty := int(floor(wp.z / 3.0))
			sim_bridge.issue_place_scaffold(pending_build_def_id, tx, ty, 0)
		cancel_build_placement()
		return

	if _touches.size() == 2:
		_two_finger_start = _touches.duplicate()
		if not selected_units.is_empty():
			state = State.DRAW_FORMATION
			var pts: Array = _touches.values()
			var mid: Vector2 = (pts[0] + pts[1]) * 0.5
			_formation_start_world = _screen_to_ground(mid)
			_formation_end_world = _formation_start_world
		elif camera_controller != null:
			camera_controller.begin_two_finger_camera_gesture()
		return

	_primary_id = touch_id
	_press_start_px = pos_px
	_last_px = pos_px
	_press_elapsed_ms = 0.0

	if form_pill_held and not selected_units.is_empty():
		state = State.DRAW_FORMATION
		_formation_start_world = _screen_to_ground(pos_px)
		_formation_end_world = _formation_start_world
		return

	if lasso_pill_active:
		state = State.LASSO_SELECT
		lasso_rect_updated.emit(true, Rect2(pos_px, Vector2.ZERO))
		return

	state = State.PRESS_PENDING


func sim_touch_move(touch_id: int, pos_px: Vector2) -> void:
	var prev_px: Vector2 = _touches.get(touch_id, pos_px)
	_touches[touch_id] = pos_px

	if _touches.size() == 2 and state == State.DRAW_FORMATION:
		var pts: Array = _touches.values()
		var mid: Vector2 = (pts[0] + pts[1]) * 0.5
		_formation_end_world = _screen_to_ground(mid)
		if sim_bridge != null and sim_bridge.has_method("set_formation_preview"):
			sim_bridge.set_formation_preview(
				_formation_start_world.x, _formation_start_world.z,
				_formation_end_world.x, _formation_end_world.z,
				selected_units.size()
			)
		return

	if touch_id != _primary_id:
		return
	_last_px = pos_px
	var delta_px := pos_px - prev_px
	var drag_dp := pos_px.distance_to(_press_start_px) / maxf(dp_scale, 0.5)

	match state:
		State.PRESS_PENDING:
			if drag_dp > DRAG_SLOP_DP:
				state = State.CAMERA_PAN
		State.CAMERA_PAN:
			if camera_controller != null:
				var pan_scale := lerpf(0.06, 0.18, camera_controller.get_zoom_ratio())
				camera_controller.apply_screen_pan(Vector2(-delta_px.x, -delta_px.y) * pan_scale)
		State.LASSO_SELECT:
			var r := Rect2(_press_start_px, pos_px - _press_start_px).abs()
			lasso_rect_updated.emit(true, r)
		State.RADIAL_WHEEL:
			# CRITICAL INVARIANT: Dragging arbitrarily far (e.g. 120dp) while in RADIAL_WHEEL
			# updates the 6-slice sector ONLY and NEVER transitions to DRAW_FORMATION!
			if drag_dp > RADIAL_COMMIT_RADIUS_DP:
				var d := pos_px - _press_start_px
				var ang := wrapf(atan2(d.y, d.x), 0.0, TAU)
				_active_radial_slice = clampi(int(floor(ang / (TAU / 6.0))), 0, 5)
			else:
				_active_radial_slice = -1
			radial_wheel_updated.emit(true, _press_start_px, _active_radial_slice)
		State.DRAW_FORMATION:
			_formation_end_world = _screen_to_ground(pos_px)
			if sim_bridge != null and sim_bridge.has_method("set_formation_preview"):
				sim_bridge.set_formation_preview(
					_formation_start_world.x, _formation_start_world.z,
					_formation_end_world.x, _formation_end_world.z,
					selected_units.size()
				)


func sim_touch_up(touch_id: int, pos_px: Vector2) -> void:
	_touches.erase(touch_id)
	if touch_id != _primary_id and state != State.DRAW_FORMATION:
		return

	var drag_dp := pos_px.distance_to(_press_start_px) / maxf(dp_scale, 0.5)

	match state:
		State.PRESS_PENDING:
			if _press_elapsed_ms < TAP_MAX_MS and drag_dp <= DRAG_SLOP_DP:
				_handle_context_smart_tap(pos_px)
		State.LASSO_SELECT:
			var r := Rect2(_press_start_px, pos_px - _press_start_px).abs()
			lasso_rect_updated.emit(false, Rect2())
			if sim_bridge != null and camera_controller != null:
				var boxed: PackedInt32Array = sim_bridge.box_select_friendly(
					r.position, r.position + r.size, camera_controller.camera_node
				)
				set_selected_units(boxed)
		State.RADIAL_WHEEL:
			radial_wheel_updated.emit(false, _press_start_px, -1)
			if drag_dp > RADIAL_COMMIT_RADIUS_DP and _active_radial_slice >= 0:
				_commit_radial_slice(_active_radial_slice, _radial_world_anchor)
		State.DRAW_FORMATION:
			if sim_bridge != null:
				sim_bridge.clear_formation_preview()
				if not selected_units.is_empty():
					sim_bridge.issue_draw_formation(
						selected_units,
						_formation_start_world.x, _formation_start_world.z,
						_formation_end_world.x, _formation_end_world.z
					)
			formation_commit_count += 1
			last_committed_action = "DrawFormation"
			formation_committed.emit(_formation_start_world, _formation_end_world)
		_:
			pass

	state = State.IDLE
	_primary_id = -1
	_active_radial_slice = -1


func _commit_radial_slice(slice_idx: int, world_pos: Vector3) -> void:
	var slice_name: String = RADIAL_SLICES[clampi(slice_idx, 0, RADIAL_SLICES.size() - 1)]
	radial_commit_count += 1
	last_committed_action = "Radial:" + slice_name
	if sim_bridge != null and not selected_units.is_empty():
		match slice_idx:
			0:
				sim_bridge.issue_attack_move(selected_units, world_pos.x, world_pos.z, false)
			1:
				sim_bridge.issue_retreat_to_repair(selected_units)
			2:
				sim_bridge.issue_attack_ground(selected_units, world_pos.x, world_pos.z)
			3:
				sim_bridge.issue_set_stance(selected_units, 1)
			4:
				sim_bridge.issue_move(selected_units, world_pos.x, world_pos.z, true)
			5:
				sim_bridge.issue_stop(selected_units)
	radial_action_committed.emit(slice_idx, slice_name, world_pos)


func _handle_context_smart_tap(pos_px: Vector2) -> void:
	if sim_bridge == null or camera_controller == null or camera_controller.camera_node == null:
		return
	var cam := camera_controller.camera_node
	var origin := cam.project_ray_origin(pos_px)
	var dir := cam.project_ray_normal(pos_px)
	var picked_id: int = sim_bridge.pick_entity_at_ray(origin, dir)
	if picked_id > 0:
		var is_double := (_clock_ms - _last_tap_ms) <= DOUBLE_TAP_MAX_MS and picked_id == _last_tap_entity_id
		_last_tap_ms = _clock_ms
		_last_tap_entity_id = picked_id
		if is_double:
			var same_type: PackedInt32Array = sim_bridge.select_same_type_on_screen(picked_id, cam)
			if not same_type.is_empty():
				set_selected_units(same_type)
				return
		set_selected_units(PackedInt32Array([picked_id]))
	elif not selected_units.is_empty():
		var wp: Vector3 = sim_bridge.pick_ground_point(origin, dir)
		sim_bridge.issue_move(selected_units, wp.x, wp.z, false)


func _screen_to_ground(pos_px: Vector2) -> Vector3:
	if sim_bridge != null and camera_controller != null and camera_controller.camera_node != null:
		var cam := camera_controller.camera_node
		return sim_bridge.pick_ground_point(
			cam.project_ray_origin(pos_px),
			cam.project_ray_normal(pos_px)
		)
	return Vector3(pos_px.x * 0.25, 0.0, pos_px.y * 0.25)


func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventScreenTouch:
		var st := event as InputEventScreenTouch
		if st.pressed:
			sim_touch_down(st.index, st.position)
		else:
			sim_touch_up(st.index, st.position)
	elif event is InputEventScreenDrag:
		var sd := event as InputEventScreenDrag
		sim_touch_move(sd.index, sd.position)
	elif event is InputEventMouseButton:
		var mb := event as InputEventMouseButton
		if mb.button_index == MOUSE_BUTTON_WHEEL_UP and mb.pressed and camera_controller != null:
			camera_controller.apply_zoom_delta(-8.0)
		elif mb.button_index == MOUSE_BUTTON_WHEEL_DOWN and mb.pressed and camera_controller != null:
			camera_controller.apply_zoom_delta(8.0)
		elif mb.button_index == MOUSE_BUTTON_LEFT:
			if mb.pressed:
				sim_touch_down(0, mb.position)
			else:
				sim_touch_up(0, mb.position)
		elif mb.button_index == MOUSE_BUTTON_RIGHT and mb.pressed and not selected_units.is_empty():
			var wp := _screen_to_ground(mb.position)
			if sim_bridge != null:
				sim_bridge.issue_attack_move(selected_units, wp.x, wp.z, Input.is_key_pressed(KEY_SHIFT))
	elif event is InputEventMouseMotion:
		var mm := event as InputEventMouseMotion
		if _primary_id == 0:
			sim_touch_move(0, mm.position)
