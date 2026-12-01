class_name IronHorizonTouchInputFsm
extends Node

## Normative Collision-Free Touch & Desktop Mouse/Keyboard Input FSM (v4.2 SPEC.md §3.2):
## - Strict Orthographic Picking Priority via IronHorizonSimBridge:
##     1. Direct Unit / Elevated Airframe Hit-Box > 2. Aircraft Ground-Projected Disc > 3. Structure Footprint
## - Tap < 250ms: Context-smart select/move/attack + Double-Tap same-type select in viewport.
## - Drag > 10dp: Inertial Camera Pan (or 0ms Lasso when Lasso pill is active).
## - Long-Press >= 260ms: Lasso if no selection; 6-Slice Radial Wheel if units selected.
##   CRITICAL INVARIANT: Once in RADIAL_WHEEL, ANY drag > 24dp (even 120dp+) ONLY highlights & commits
##   a Radial sector on release and NEVER morphs into DRAW_FORMATION!
## - Isolated DRAW_FORMATION: ONLY via left-thumb Form hold-pill + drag OR 2-finger parallel drag.
## - Emits 1.0s fading command confirmation lines through IronHorizonSimBridge MultiMesh pool.

signal selection_changed(unit_ids: PackedInt32Array, primary_entity_id: int)
signal radial_wheel_updated(active: bool, center_px: Vector2, active_slice: int, slice_labels: PackedStringArray)
signal lasso_rect_updated(active: bool, rect_px: Rect2)
signal build_mode_changed(active: bool, prototype_id: String)
signal mode_pills_changed(lasso_active: bool, form_held: bool, attack_move_armed: bool)

enum FsmState {
	IDLE = 0,
	PENDING_PRESS = 1,
	PAN_CAMERA = 2,
	LASSO_BOX = 3,
	RADIAL_WHEEL = 4,
	DRAW_FORMATION = 5,
	BUILD_PLACEMENT = 6,
}

# Canonical wire_protocol CommandOpcode values (`crates/wire_protocol/src/lib.rs`)
const OPCODE_MOVE: int = 1
const OPCODE_ATTACK_MOVE: int = 2
const OPCODE_ATTACK_ENTITY: int = 3
const OPCODE_ATTACK_GHOST_FOOTPRINT: int = 4
const OPCODE_ATTACK_GROUND: int = 5
const OPCODE_DRAW_FORMATION: int = 6
const OPCODE_STOP: int = 7
const OPCODE_RETREAT_TO_REPAIR: int = 9
const OPCODE_DEPLOY_OR_PACK_MCR: int = 15
const OPCODE_PLACE_SCAFFOLD: int = 16
const OPCODE_ENQUEUE_OR_CANCEL_UNIT: int = 19
const OPCODE_SET_RALLY_POINT: int = 20
const OPCODE_TACTICAL_PING: int = 25
const OPCODE_PAUSE_PRODUCTION: int = 28

const TAP_MAX_MS: int = 250
const LONG_PRESS_MS: int = 260
const DRAG_THRESHOLD_DP: float = 10.0
const RADIAL_COMMIT_MIN_DP: float = 24.0
const DOUBLE_TAP_WINDOW_MS: int = 320
const DOUBLE_TAP_RADIUS_DP: float = 40.0

const RADIAL_SLICE_LABELS: PackedStringArray = [
	"Attack-Move",
	"Move",
	"Retreat",
	"Attack-Ground",
	"Stop",
	"Ping",
]

var sim_bridge: Node = null
var camera_controller: IronHorizonCameraController = null
var local_player_slot: int = 0

var state: FsmState = FsmState.IDLE
var selected_unit_ids: PackedInt32Array = PackedInt32Array()
var inspected_entity_id: int = 0
var battalions: Array[PackedInt32Array] = [
	PackedInt32Array(),
	PackedInt32Array(),
	PackedInt32Array(),
	PackedInt32Array(),
]

# Left-thumb mode pills & build mode
var lasso_pill_active: bool = false
var form_pill_held: bool = false
var attack_move_armed: bool = false
var build_prototype_id: String = ""
var build_footprint_tiles: Vector2i = Vector2i(2, 2)

# Pointer tracking (dp normalized via DisplayServer DPI or 1.0 desktop fallback)
var _active_touches: Dictionary = {}
var _primary_touch_id: int = -1
var _press_start_ms: int = 0
var _press_start_px: Vector2 = Vector2.ZERO
var _last_pos_px: Vector2 = Vector2.ZERO
var _last_move_ms: int = 0
var _last_velocity_px_sec: Vector2 = Vector2.ZERO
var _active_radial_slice: int = -1
var _formation_start_cm: Vector2i = Vector2i.ZERO
var _formation_end_cm: Vector2i = Vector2i.ZERO

var _last_tap_ms: int = 0
var _last_tap_px: Vector2 = Vector2.ZERO
var _last_tap_entity_id: int = 0

# Mouse desktop state
var _left_mouse_down: bool = false
var _middle_mouse_down: bool = false
var _left_mouse_start_px: Vector2 = Vector2.ZERO
var _left_mouse_dragging: bool = false

# Diagnostic counter used by automated smoke tests
var last_committed_action: String = ""
var draw_formation_trigger_count: int = 0
var radial_commit_count: int = 0

func bind_systems(bridge: Node, cam: IronHorizonCameraController, player_slot: int = 0) -> void:
	sim_bridge = bridge
	camera_controller = cam
	local_player_slot = player_slot

func set_lasso_pill_active(active: bool) -> void:
	lasso_pill_active = active
	if active:
		form_pill_held = false
	mode_pills_changed.emit(lasso_pill_active, form_pill_held, attack_move_armed)

func set_form_pill_held(held: bool) -> void:
	form_pill_held = held
	if held:
		lasso_pill_active = false
	mode_pills_changed.emit(lasso_pill_active, form_pill_held, attack_move_armed)

func toggle_attack_move_armed() -> void:
	attack_move_armed = !attack_move_armed
	mode_pills_changed.emit(lasso_pill_active, form_pill_held, attack_move_armed)

func enter_build_placement(proto_id: String, footprint: Vector2i = Vector2i(2, 2)) -> void:
	build_prototype_id = proto_id
	build_footprint_tiles = footprint
	state = FsmState.BUILD_PLACEMENT
	build_mode_changed.emit(true, proto_id)

func cancel_build_placement() -> void:
	build_prototype_id = ""
	if state == FsmState.BUILD_PLACEMENT:
		state = FsmState.IDLE
	if sim_bridge != null and sim_bridge.has_method("set_build_and_range_preview"):
		sim_bridge.call("set_build_and_range_preview", Vector4(-1000.0, -1000.0, 0.0, 0.0), 0, Vector4(-1000.0, -1000.0, 0.0, 0.0))
	build_mode_changed.emit(false, "")

func clear_selection() -> void:
	selected_unit_ids = PackedInt32Array()
	inspected_entity_id = 0
	attack_move_armed = false
	cancel_build_placement()
	_sync_selection_to_bridge()

func set_selection_explicit(unit_ids: PackedInt32Array, primary_id: int = 0) -> void:
	selected_unit_ids = unit_ids
	if primary_id > 0:
		inspected_entity_id = primary_id
	elif unit_ids.size() > 0:
		inspected_entity_id = unit_ids[0]
	else:
		inspected_entity_id = 0
	_sync_selection_to_bridge()

func assign_battalion(slot_idx: int) -> void:
	var idx := clampi(slot_idx, 0, 3)
	battalions[idx] = selected_unit_ids.duplicate()

func recall_battalion(slot_idx: int) -> void:
	var idx := clampi(slot_idx, 0, 3)
	if battalions[idx].size() > 0:
		set_selection_explicit(battalions[idx], battalions[idx][0])

func get_dp_scale() -> float:
	var dpi := float(DisplayServer.screen_get_dpi())
	if dpi <= 1.0:
		return 1.0
	return clampf(dpi / 160.0, 1.0, 3.0)

func _px_to_dp(px_delta: Vector2) -> float:
	return px_delta.length() / get_dp_scale()

func _process(delta: float) -> void:
	# Desktop WASD / Arrow camera pan parity
	if camera_controller != null:
		var pan_dir := Vector2.ZERO
		if Input.is_key_pressed(KEY_W) or Input.is_key_pressed(KEY_UP):
			pan_dir.y += 1.0
		if Input.is_key_pressed(KEY_S) or Input.is_key_pressed(KEY_DOWN):
			pan_dir.y -= 1.0
		if Input.is_key_pressed(KEY_A) or Input.is_key_pressed(KEY_LEFT):
			pan_dir.x += 1.0
		if Input.is_key_pressed(KEY_D) or Input.is_key_pressed(KEY_RIGHT):
			pan_dir.x -= 1.0
		if pan_dir.length_squared() > 0.01:
			camera_controller.pan_screen_pixels(pan_dir.normalized() * 680.0 * delta)

	# Check long-press threshold (>= 260ms) while finger held still in PENDING_PRESS
	if state == FsmState.PENDING_PRESS and _primary_touch_id >= 0:
		var elapsed_ms := Time.get_ticks_msec() - _press_start_ms
		if elapsed_ms >= LONG_PRESS_MS:
			_transition_pending_to_long_press()

func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventScreenTouch:
		_handle_screen_touch(event as InputEventScreenTouch)
	elif event is InputEventScreenDrag:
		_handle_screen_drag(event as InputEventScreenDrag)
	elif event is InputEventMouseButton:
		_handle_mouse_button(event as InputEventMouseButton)
	elif event is InputEventMouseMotion:
		_handle_mouse_motion(event as InputEventMouseMotion)
	elif event is InputEventKey:
		_handle_key(event as InputEventKey)

func _handle_screen_touch(ev: InputEventScreenTouch) -> void:
	var now_ms := Time.get_ticks_msec()
	if ev.pressed:
		_active_touches[ev.index] = ev.position
		if _active_touches.size() == 2 and selected_unit_ids.size() > 0 and state != FsmState.RADIAL_WHEEL:
			# 2-finger parallel drag with selection -> isolated DRAW_FORMATION
			var pts := _active_touches.values()
			var p0: Vector2 = pts[0]
			var p1: Vector2 = pts[1]
			var mid: Vector2 = (p0 + p1) * 0.5
			_begin_draw_formation(mid)
			return
		if _primary_touch_id < 0:
			_primary_touch_id = ev.index
			simulate_touch_press(ev.position, now_ms)
	else:
		_active_touches.erase(ev.index)
		if ev.index == _primary_touch_id:
			simulate_touch_release(ev.position, now_ms)
			_primary_touch_id = -1
		elif state == FsmState.DRAW_FORMATION and _active_touches.is_empty():
			_commit_draw_formation()

func _handle_screen_drag(ev: InputEventScreenDrag) -> void:
	var now_ms := Time.get_ticks_msec()
	_active_touches[ev.index] = ev.position
	if state == FsmState.DRAW_FORMATION and _active_touches.size() == 2:
		var pts := _active_touches.values()
		var p0: Vector2 = pts[0]
		var p1: Vector2 = pts[1]
		var mid: Vector2 = (p0 + p1) * 0.5
		_update_draw_formation(mid)
		return
	if ev.index == _primary_touch_id:
		simulate_touch_move(ev.position, now_ms)

## Deterministic entrypoint used by both live touch input AND automated M03c FSM unit assertions.
func simulate_touch_press(pos_px: Vector2, now_ms: int) -> void:
	_press_start_ms = now_ms
	_press_start_px = pos_px
	_last_pos_px = pos_px
	_last_move_ms = now_ms
	_last_velocity_px_sec = Vector2.ZERO
	_active_radial_slice = -1

	if state == FsmState.BUILD_PLACEMENT:
		_commit_build_at_screen(pos_px)
		return

	if form_pill_held and selected_unit_ids.size() > 0:
		_begin_draw_formation(pos_px)
		return

	if lasso_pill_active:
		state = FsmState.LASSO_BOX
		lasso_rect_updated.emit(true, Rect2(pos_px, Vector2.ZERO))
		return

	state = FsmState.PENDING_PRESS

func simulate_touch_move(pos_px: Vector2, now_ms: int) -> void:
	var dt_ms := maxi(1, now_ms - _last_move_ms)
	var step_px := pos_px - _last_pos_px
	_last_velocity_px_sec = step_px * (1000.0 / float(dt_ms))
	_last_pos_px = pos_px
	_last_move_ms = now_ms

	var total_dp := _px_to_dp(pos_px - _press_start_px)

	match state:
		FsmState.PENDING_PRESS:
			if now_ms - _press_start_ms >= LONG_PRESS_MS and total_dp < DRAG_THRESHOLD_DP:
				_transition_pending_to_long_press()
			elif total_dp >= DRAG_THRESHOLD_DP:
				if form_pill_held and selected_unit_ids.size() > 0:
					_begin_draw_formation(_press_start_px)
					_update_draw_formation(pos_px)
				else:
					state = FsmState.PAN_CAMERA
					if camera_controller != null:
						camera_controller.pan_screen_pixels(step_px, Vector2.ZERO)

		FsmState.PAN_CAMERA:
			if camera_controller != null:
				camera_controller.pan_screen_pixels(step_px, Vector2.ZERO)

		FsmState.LASSO_BOX:
			var rect := _make_rect_from_points(_press_start_px, pos_px)
			lasso_rect_updated.emit(true, rect)

		FsmState.RADIAL_WHEEL:
			# CRITICAL INVARIANT: NEVER morph into DRAW_FORMATION regardless of drag distance (>24dp, 120dp, etc.)!
			if total_dp >= RADIAL_COMMIT_MIN_DP:
				_active_radial_slice = _compute_radial_slice(_press_start_px, pos_px)
			else:
				_active_radial_slice = -1
			radial_wheel_updated.emit(true, _press_start_px, _active_radial_slice, RADIAL_SLICE_LABELS)

		FsmState.DRAW_FORMATION:
			_update_draw_formation(pos_px)

		_:
			pass

func simulate_touch_release(pos_px: Vector2, now_ms: int) -> Dictionary:
	var result := {
		"previous_state": int(state),
		"committed_action": "",
		"radial_slice": -1,
		"triggered_draw_formation": false,
	}

	var elapsed_ms := now_ms - _press_start_ms
	var total_dp := _px_to_dp(pos_px - _press_start_px)

	match state:
		FsmState.PENDING_PRESS:
			if elapsed_ms < TAP_MAX_MS and total_dp < DRAG_THRESHOLD_DP:
				_execute_context_smart_tap(pos_px, now_ms)
				result["committed_action"] = last_committed_action
			elif elapsed_ms >= LONG_PRESS_MS:
				_transition_pending_to_long_press()
				if state == FsmState.RADIAL_WHEEL and total_dp >= RADIAL_COMMIT_MIN_DP:
					_active_radial_slice = _compute_radial_slice(_press_start_px, pos_px)
					var act := _commit_radial_slice(_active_radial_slice, _press_start_px)
					result["committed_action"] = act
					result["radial_slice"] = _active_radial_slice
				radial_wheel_updated.emit(false, Vector2.ZERO, -1, RADIAL_SLICE_LABELS)
				state = FsmState.IDLE
			else:
				state = FsmState.IDLE

		FsmState.PAN_CAMERA:
			if camera_controller != null:
				camera_controller.pan_screen_pixels(Vector2.ZERO, _last_velocity_px_sec)
			state = FsmState.IDLE

		FsmState.LASSO_BOX:
			var rect := _make_rect_from_points(_press_start_px, pos_px)
			lasso_rect_updated.emit(false, Rect2())
			_commit_lasso_rect(rect)
			result["committed_action"] = "lasso_select"
			state = FsmState.IDLE

		FsmState.RADIAL_WHEEL:
			if total_dp >= RADIAL_COMMIT_MIN_DP:
				_active_radial_slice = _compute_radial_slice(_press_start_px, pos_px)
				var act := _commit_radial_slice(_active_radial_slice, _press_start_px)
				result["committed_action"] = act
				result["radial_slice"] = _active_radial_slice
			radial_wheel_updated.emit(false, Vector2.ZERO, -1, RADIAL_SLICE_LABELS)
			state = FsmState.IDLE

		FsmState.DRAW_FORMATION:
			_commit_draw_formation()
			result["committed_action"] = "draw_formation"
			result["triggered_draw_formation"] = true
			state = FsmState.IDLE

		_:
			state = FsmState.IDLE

	return result

func _transition_pending_to_long_press() -> void:
	if selected_unit_ids.size() > 0:
		state = FsmState.RADIAL_WHEEL
		_active_radial_slice = -1
		radial_wheel_updated.emit(true, _press_start_px, -1, RADIAL_SLICE_LABELS)
	else:
		state = FsmState.LASSO_BOX
		lasso_rect_updated.emit(true, Rect2(_press_start_px, Vector2.ZERO))

func _compute_radial_slice(center_px: Vector2, cur_px: Vector2) -> int:
	var delta := cur_px - center_px
	var angle := atan2(delta.y, delta.x)
	if angle < 0.0:
		angle += TAU
	return clampi(int(floor(angle / (TAU / 6.0))), 0, 5)

func _commit_radial_slice(slice_idx: int, screen_px: Vector2) -> String:
	radial_commit_count += 1
	var target_cm := screen_to_ground_cm(screen_px)
	match slice_idx:
		0:
			_issue_order_with_confirmation(OPCODE_ATTACK_MOVE, 0, 0, target_cm.x, target_cm.y, 0, 0, 1)
			last_committed_action = "radial_attack_move"
		1:
			_issue_order_with_confirmation(OPCODE_MOVE, 0, 0, target_cm.x, target_cm.y, 0, 0, 0)
			last_committed_action = "radial_move"
		2:
			_issue_order_with_confirmation(OPCODE_RETREAT_TO_REPAIR, 0, 0, target_cm.x, target_cm.y, 0, 0, 3)
			last_committed_action = "radial_retreat"
		3:
			_issue_order_with_confirmation(OPCODE_ATTACK_GROUND, 0, 0, target_cm.x, target_cm.y, 0, 0, 2)
			last_committed_action = "radial_attack_ground"
		4:
			_issue_order_with_confirmation(OPCODE_STOP, 0, 0, 0, 0, 0, 0, 0)
			last_committed_action = "radial_stop"
		_:
			if sim_bridge != null:
				sim_bridge.call("submit_command", local_player_slot, OPCODE_TACTICAL_PING, 0, 0, 0, target_cm.x, target_cm.y, 0, 0, PackedInt32Array())
			last_committed_action = "radial_ping"
	return last_committed_action

func _execute_context_smart_tap(screen_px: Vector2, now_ms: int) -> void:
	if sim_bridge == null or camera_controller == null:
		return
	var ray := camera_controller.screen_to_ray(screen_px)
	var picked: Dictionary = sim_bridge.call("pick_entity_detailed_at_ray", ray["origin"], ray["dir"])
	var eid := int(picked.get("entity_id", 0))

	if eid > 0:
		var owner_slot := int(picked.get("owner_slot", -1))
		if owner_slot == local_player_slot:
			var is_double := (
				eid == _last_tap_entity_id
				and (now_ms - _last_tap_ms) <= DOUBLE_TAP_WINDOW_MS
				and _px_to_dp(screen_px - _last_tap_px) <= DOUBLE_TAP_RADIUS_DP
			)
			_last_tap_ms = now_ms
			_last_tap_px = screen_px
			_last_tap_entity_id = eid

			if is_double:
				var bounds := camera_controller.get_frustum_ground_bounds_cm()
				var same_ids: PackedInt32Array = sim_bridge.call(
					"query_same_type_entities_in_view",
					eid,
					local_player_slot,
					bounds.position.x,
					bounds.position.y,
					bounds.position.x + bounds.size.x,
					bounds.position.y + bounds.size.y
				)
				if same_ids.size() > 0:
					set_selection_explicit(same_ids, eid)
					last_committed_action = "double_tap_type_select"
					return
			set_selection_explicit(PackedInt32Array([eid]), eid)
			last_committed_action = "select_friendly"
			return

		# Enemy or neutral target picked while units are selected -> AttackEntity or AttackGhostFootprint
		if selected_unit_ids.size() > 0:
			var is_ghost := bool(picked.get("is_frozen_ghost", false))
			var tx := int(picked.get("pos_x_cm", 0))
			var ty := int(picked.get("pos_y_cm", 0))
			var op := OPCODE_ATTACK_GHOST_FOOTPRINT if is_ghost else OPCODE_ATTACK_ENTITY
			_issue_order_with_confirmation(op, 0, eid, tx, ty, 0, 0, 2)
			last_committed_action = "attack_target"
			return

	# Empty ground tapped -> Move / AttackMove if units selected
	if selected_unit_ids.size() > 0:
		var ground_cm := screen_to_ground_cm(screen_px)
		if attack_move_armed:
			attack_move_armed = false
			mode_pills_changed.emit(lasso_pill_active, form_pill_held, attack_move_armed)
			_issue_order_with_confirmation(OPCODE_ATTACK_MOVE, 0, 0, ground_cm.x, ground_cm.y, 0, 0, 1)
			last_committed_action = "attack_move"
		else:
			_issue_order_with_confirmation(OPCODE_MOVE, 0, 0, ground_cm.x, ground_cm.y, 0, 0, 0)
			last_committed_action = "move"

func _begin_draw_formation(start_px: Vector2) -> void:
	state = FsmState.DRAW_FORMATION
	_formation_start_cm = screen_to_ground_cm(start_px)
	_formation_end_cm = _formation_start_cm
	_update_formation_preview_markers()

func _update_draw_formation(cur_px: Vector2) -> void:
	_formation_end_cm = screen_to_ground_cm(cur_px)
	_update_formation_preview_markers()

func _update_formation_preview_markers() -> void:
	if sim_bridge == null or selected_unit_ids.is_empty():
		return
	var count := mini(selected_unit_ids.size(), 24)
	var slots := PackedInt32Array()
	slots.resize(count * 2)
	for i in range(count):
		var t := 0.5 if count <= 1 else float(i) / float(count - 1)
		slots[i * 2] = int(round(lerpf(float(_formation_start_cm.x), float(_formation_end_cm.x), t)))
		slots[i * 2 + 1] = int(round(lerpf(float(_formation_start_cm.y), float(_formation_end_cm.y), t)))
	sim_bridge.call("set_formation_preview_slots", slots)

func _commit_draw_formation() -> void:
	draw_formation_trigger_count += 1
	if sim_bridge != null:
		sim_bridge.call("set_formation_preview_slots", PackedInt32Array())
		if selected_unit_ids.size() > 0:
			_issue_order_with_confirmation(
				OPCODE_DRAW_FORMATION,
				0,
				0,
				_formation_start_cm.x,
				_formation_start_cm.y,
				_formation_end_cm.x,
				_formation_end_cm.y,
				0
			)
	last_committed_action = "draw_formation"

func _commit_lasso_rect(rect_px: Rect2) -> void:
	if sim_bridge == null or camera_controller == null:
		return
	var c0 := screen_to_ground_cm(rect_px.position)
	var c1 := screen_to_ground_cm(rect_px.position + Vector2(rect_px.size.x, 0.0))
	var c2 := screen_to_ground_cm(rect_px.position + Vector2(0.0, rect_px.size.y))
	var c3 := screen_to_ground_cm(rect_px.end)
	var min_x := mini(mini(c0.x, c1.x), mini(c2.x, c3.x))
	var max_x := maxi(maxi(c0.x, c1.x), maxi(c2.x, c3.x))
	var min_y := mini(mini(c0.y, c1.y), mini(c2.y, c3.y))
	var max_y := maxi(maxi(c0.y, c1.y), maxi(c2.y, c3.y))
	var picked_ids: PackedInt32Array = sim_bridge.call(
		"query_entities_in_world_box_cm",
		min_x,
		min_y,
		max_x,
		max_y,
		local_player_slot
	)
	if picked_ids.size() > 0:
		set_selection_explicit(picked_ids, picked_ids[0])

func _commit_build_at_screen(screen_px: Vector2) -> void:
	if sim_bridge == null or build_prototype_id.is_empty():
		cancel_build_placement()
		return
	var g_cm := screen_to_ground_cm(screen_px)
	var tile_x := maxi(1, int(floor(float(g_cm.x) / 300.0)))
	var tile_y := maxi(1, int(floor(float(g_cm.y) / 300.0)))
	var proto_hash: int = sim_bridge.call("lookup_prototype_hash", build_prototype_id)
	sim_bridge.call(
		"submit_command",
		local_player_slot,
		OPCODE_PLACE_SCAFFOLD,
		0,
		proto_hash,
		0,
		tile_x * 300 + 150,
		tile_y * 300 + 150,
		0,
		0,
		PackedInt32Array()
	)
	last_committed_action = "place_scaffold"
	cancel_build_placement()

func _issue_order_with_confirmation(
	opcode: int,
	primary_id: int,
	target_entity_id: int,
	target_x_cm: int,
	target_y_cm: int,
	aux_x_cm: int,
	aux_y_cm: int,
	order_kind: int
) -> void:
	if sim_bridge == null:
		return
	sim_bridge.call(
		"submit_command",
		local_player_slot,
		opcode,
		0,
		primary_id,
		target_entity_id,
		target_x_cm,
		target_y_cm,
		aux_x_cm,
		aux_y_cm,
		selected_unit_ids
	)
	if selected_unit_ids.size() > 0 and (target_x_cm != 0 or target_y_cm != 0):
		var centroid: Vector2i = sim_bridge.call("get_selection_centroid_cm", selected_unit_ids)
		if centroid != Vector2i.ZERO:
			sim_bridge.call(
				"add_command_confirmation_line",
				centroid.x,
				centroid.y,
				target_x_cm,
				target_y_cm,
				order_kind
			)

func _sync_selection_to_bridge() -> void:
	if sim_bridge != null:
		sim_bridge.call("set_selected_entities", selected_unit_ids, inspected_entity_id)
	selection_changed.emit(selected_unit_ids, inspected_entity_id)

func screen_to_ground_cm(screen_px: Vector2) -> Vector2i:
	if camera_controller == null:
		return Vector2i.ZERO
	var ray := camera_controller.screen_to_ray(screen_px)
	var origin: Vector3 = ray["origin"]
	var dir: Vector3 = ray["dir"]
	if sim_bridge != null and sim_bridge.has_method("raycast_terrain_cm"):
		return sim_bridge.call("raycast_terrain_cm", origin, dir)
	if absf(dir.y) < 0.0001:
		return Vector2i(int(round(origin.x * 100.0)), int(round(origin.z * 100.0)))
	var t := -origin.y / dir.y
	var hit := origin + dir * t
	return Vector2i(int(round(hit.x * 100.0)), int(round(hit.z * 100.0)))

# --- Desktop Mouse & Keyboard Full Parity ---

func _handle_mouse_button(ev: InputEventMouseButton) -> void:
	var now_ms := Time.get_ticks_msec()
	if ev.button_index == MOUSE_BUTTON_WHEEL_UP and ev.pressed and camera_controller != null:
		camera_controller.step_zoom(-1)
		return
	if ev.button_index == MOUSE_BUTTON_WHEEL_DOWN and ev.pressed and camera_controller != null:
		camera_controller.step_zoom(1)
		return
	if ev.button_index == MOUSE_BUTTON_MIDDLE:
		_middle_mouse_down = ev.pressed
		return

	if ev.button_index == MOUSE_BUTTON_LEFT:
		if ev.pressed:
			if state == FsmState.BUILD_PLACEMENT:
				_commit_build_at_screen(ev.position)
				return
			if form_pill_held and selected_unit_ids.size() > 0:
				_begin_draw_formation(ev.position)
				return
			_left_mouse_down = true
			_left_mouse_start_px = ev.position
			_left_mouse_dragging = false
		else:
			if state == FsmState.DRAW_FORMATION:
				_commit_draw_formation()
				state = FsmState.IDLE
				return
			if _left_mouse_down:
				_left_mouse_down = false
				if _left_mouse_dragging:
					var rect := _make_rect_from_points(_left_mouse_start_px, ev.position)
					lasso_rect_updated.emit(false, Rect2())
					_commit_lasso_rect(rect)
				else:
					_execute_context_smart_tap(ev.position, now_ms)
				_left_mouse_dragging = false
	elif ev.button_index == MOUSE_BUTTON_RIGHT and ev.pressed:
		if state == FsmState.BUILD_PLACEMENT:
			cancel_build_placement()
			return
		if selected_unit_ids.size() > 0:
			var g_cm := screen_to_ground_cm(ev.position)
			if sim_bridge != null and camera_controller != null:
				var ray := camera_controller.screen_to_ray(ev.position)
				var picked: Dictionary = sim_bridge.call("pick_entity_detailed_at_ray", ray["origin"], ray["dir"])
				var eid := int(picked.get("entity_id", 0))
				if eid > 0 and int(picked.get("owner_slot", -1)) != local_player_slot:
					var op := OPCODE_ATTACK_GHOST_FOOTPRINT if bool(picked.get("is_frozen_ghost", false)) else OPCODE_ATTACK_ENTITY
					_issue_order_with_confirmation(op, 0, eid, int(picked.get("pos_x_cm", g_cm.x)), int(picked.get("pos_y_cm", g_cm.y)), 0, 0, 2)
					return
			_issue_order_with_confirmation(OPCODE_MOVE, 0, 0, g_cm.x, g_cm.y, 0, 0, 0)

func _handle_mouse_motion(ev: InputEventMouseMotion) -> void:
	if _middle_mouse_down and camera_controller != null:
		camera_controller.pan_screen_pixels(ev.relative)
		return
	if state == FsmState.BUILD_PLACEMENT and sim_bridge != null:
		var g_cm := screen_to_ground_cm(ev.position)
		var min_x: float = floorf(float(g_cm.x) / 300.0) * 3.0
		var min_z: float = floorf(float(g_cm.y) / 300.0) * 3.0
		sim_bridge.call(
			"set_build_and_range_preview",
			Vector4(min_x, min_z, float(build_footprint_tiles.x) * 3.0, float(build_footprint_tiles.y) * 3.0),
			1,
			Vector4(min_x, min_z, 36.0, 0.0)
		)
		return
	if state == FsmState.DRAW_FORMATION:
		_update_draw_formation(ev.position)
		return
	if _left_mouse_down:
		if _px_to_dp(ev.position - _left_mouse_start_px) >= DRAG_THRESHOLD_DP:
			_left_mouse_dragging = true
			lasso_rect_updated.emit(true, _make_rect_from_points(_left_mouse_start_px, ev.position))

func _handle_key(ev: InputEventKey) -> void:
	if ev.keycode == KEY_F:
		set_form_pill_held(ev.pressed)
		return
	if not ev.pressed or ev.echo:
		return
	match ev.keycode:
		KEY_Q:
			if camera_controller != null:
				camera_controller.rotate_snap_90(-1)
		KEY_E:
			if camera_controller != null:
				camera_controller.rotate_snap_90(1)
		KEY_A:
			toggle_attack_move_armed()
		KEY_S:
			if selected_unit_ids.size() > 0:
				_issue_order_with_confirmation(OPCODE_STOP, 0, 0, 0, 0, 0, 0, 0)
		KEY_ESCAPE:
			clear_selection()
		KEY_1:
			if ev.ctrl_pressed:
				assign_battalion(0)
			else:
				recall_battalion(0)
		KEY_2:
			if ev.ctrl_pressed:
				assign_battalion(1)
			else:
				recall_battalion(1)
		KEY_3:
			if ev.ctrl_pressed:
				assign_battalion(2)
			else:
				recall_battalion(2)
		KEY_4:
			if ev.ctrl_pressed:
				assign_battalion(3)
			else:
				recall_battalion(3)
		_:
			pass

static func _make_rect_from_points(a: Vector2, b: Vector2) -> Rect2:
	var top_left := Vector2(minf(a.x, b.x), minf(a.y, b.y))
	var size := Vector2(absf(b.x - a.x), absf(b.y - a.y))
	return Rect2(top_left, size)
