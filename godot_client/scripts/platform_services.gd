extends Node
class_name PlatformServices

## IRON HORIZON: Platform Services & Thermal/p95 Governor (M04)
## Bridges optional Godot v2 Kotlin Android Plugin ("IronHorizonAndroidPlugin") with
## zero-error Desktop / Quick-Export / API 26-28 fallback.
##
## Invariants (SPEC.md Section 2):
## - Thermal + p95 Governor uses 5.0s step-down / 15.0s step-up hysteresis.
## - Scales 3D render_scale (1.0 -> 0.85 -> 0.75), shadow_distance, and cosmetic VFX budget
##   (1.0x crisp HUD unaffected).
## - On Android API 26-28 (getCurrentThermalStatus() == -1) or Desktop without singleton,
##   transparently activates the rolling p95 frame-time governor.
## - Play Integrity falls back to a clearly tagged dev-only mock nonce on Desktop
##   (rejected by production servers under Fail-Closed attestation).

signal quality_tier_changed(tier: int, render_scale: float, shadow_distance: float, vfx_budget_scale: float)
signal integrity_token_ready(token: String, is_dev_mock: bool)
signal integrity_token_failed(code: int, message: String)

const PLUGIN_SINGLETON_NAME := "IronHorizonAndroidPlugin"

const TIER_HIGH := 0
const TIER_BALANCED := 1
const TIER_THERMAL_SAFE := 2

const STEP_DOWN_HOLD_SEC := 5.0
const STEP_UP_HOLD_SEC := 15.0

# p95 frame-time thresholds (milliseconds) for 45-60 FPS Vulkan Mobile budgets
const P95_STEP_DOWN_BALANCED_MS := 22.5
const P95_STEP_DOWN_SAFE_MS := 28.0
const P95_STEP_UP_RECOVERY_MS := 16.5

const P95_WINDOW_SAMPLES := 60
const THERMAL_POLL_INTERVAL_SEC := 1.0

var _android_plugin: Object = null
var _using_native_plugin := false
var _thermal_source := "p95_fallback" # "native_thermal" or "p95_fallback"

var current_quality_tier: int = TIER_HIGH
var current_render_scale: float = 1.0
var current_shadow_distance: float = 180.0
var current_vfx_budget_scale: float = 1.0

var _down_pressure_sec: float = 0.0
var _up_recovery_sec: float = 0.0
var _poll_accum_sec: float = 0.0
var _last_native_thermal_status: int = -1
var _last_p95_ms: float = 16.67

# Fixed-size ring buffer (zero per-frame heap growth after init)
var _frame_ms_ring := PackedFloat32Array()
var _frame_ring_write_idx: int = 0
var _frame_ring_count: int = 0
var _sort_scratch := PackedFloat32Array()

var _tier_change_count: int = 0


func _ready() -> void:
	_init_ring_buffers()
	_bind_native_singleton_if_present()


func _init_ring_buffers() -> void:
	if _frame_ms_ring.size() != P95_WINDOW_SAMPLES:
		_frame_ms_ring.resize(P95_WINDOW_SAMPLES)
		_sort_scratch.resize(P95_WINDOW_SAMPLES)
	_frame_ring_write_idx = 0
	_frame_ring_count = 0


func _bind_native_singleton_if_present() -> void:
	if Engine.has_singleton(PLUGIN_SINGLETON_NAME):
		var singleton: Object = Engine.get_singleton(PLUGIN_SINGLETON_NAME)
		_attach_plugin_object(singleton)
	else:
		_android_plugin = null
		_using_native_plugin = false
		_thermal_source = "p95_fallback"


func _attach_plugin_object(plugin_obj: Object) -> void:
	_android_plugin = plugin_obj
	_using_native_plugin = (_android_plugin != null)
	if _using_native_plugin:
		if _android_plugin.has_signal("integrity_token_ready"):
			var ready_cb := Callable(self, "_on_native_integrity_token_ready")
			if not _android_plugin.is_connected("integrity_token_ready", ready_cb):
				_android_plugin.connect("integrity_token_ready", ready_cb)
		if _android_plugin.has_signal("integrity_token_failed"):
			var fail_cb := Callable(self, "_on_native_integrity_token_failed")
			if not _android_plugin.is_connected("integrity_token_failed", fail_cb):
				_android_plugin.connect("integrity_token_failed", fail_cb)
		_poll_native_thermal_now()
	else:
		_thermal_source = "p95_fallback"


## Test-only injection helper (used by run_smoke_test.gd to verify API 26-28 -1 thermal fallback).
func inject_plugin_for_test(plugin_obj: Object) -> void:
	_init_ring_buffers()
	_down_pressure_sec = 0.0
	_up_recovery_sec = 0.0
	_poll_accum_sec = 0.0
	_attach_plugin_object(plugin_obj)


func is_using_native_plugin() -> bool:
	return _using_native_plugin


func get_thermal_source() -> String:
	return _thermal_source


func get_last_p95_ms() -> float:
	return _last_p95_ms


func get_tier_change_count() -> int:
	return _tier_change_count


func reset_governor_state() -> void:
	_init_ring_buffers()
	current_quality_tier = TIER_HIGH
	_apply_tier_parameters(TIER_HIGH, false)
	_down_pressure_sec = 0.0
	_up_recovery_sec = 0.0
	_poll_accum_sec = 0.0
	_last_p95_ms = 16.67
	_tier_change_count = 0


## Call once per rendered frame from MainMatchController._process(delta).
## Uses fixed pre-allocated buffers (zero per-unit loops, zero per-frame allocations).
func record_frame_delta(delta_sec: float) -> void:
	if _frame_ms_ring.size() != P95_WINDOW_SAMPLES:
		_init_ring_buffers()

	var clamped_delta := clampf(delta_sec, 0.001, 0.250)
	var frame_ms := clamped_delta * 1000.0
	_frame_ms_ring[_frame_ring_write_idx] = frame_ms
	_frame_ring_write_idx = (_frame_ring_write_idx + 1) % P95_WINDOW_SAMPLES
	if _frame_ring_count < P95_WINDOW_SAMPLES:
		_frame_ring_count += 1

	_poll_accum_sec += clamped_delta
	if _poll_accum_sec >= THERMAL_POLL_INTERVAL_SEC:
		_poll_accum_sec = 0.0
		if _using_native_plugin:
			_poll_native_thermal_now()

	_last_p95_ms = _compute_p95_ms()
	var desired_tier := _evaluate_desired_tier()
	_update_hysteresis(desired_tier, clamped_delta)


func _poll_native_thermal_now() -> void:
	if not _using_native_plugin or _android_plugin == null:
		_last_native_thermal_status = -1
		_thermal_source = "p95_fallback"
		return
	if _android_plugin.has_method("getCurrentThermalStatus"):
		var raw_status: int = int(_android_plugin.call("getCurrentThermalStatus"))
		_last_native_thermal_status = raw_status
		if raw_status < 0:
			# API 26-28 or unavailable PowerManager -> transparent p95 fallback!
			_thermal_source = "p95_fallback"
		else:
			_thermal_source = "native_thermal"
	else:
		_last_native_thermal_status = -1
		_thermal_source = "p95_fallback"


func _evaluate_desired_tier() -> int:
	if _thermal_source == "native_thermal" and _last_native_thermal_status >= 0:
		# Android PowerManager.THERMAL_STATUS_*:
		# 0=NONE, 1=LIGHT, 2=MODERATE -> 0/1; 3=SEVERE -> 1; >=4=CRITICAL/EMERGENCY/SHUTDOWN -> 2
		if _last_native_thermal_status >= 4:
			return TIER_THERMAL_SAFE
		if _last_native_thermal_status >= 3:
			return TIER_BALANCED
		return TIER_HIGH

	# p95 Frame-Time Thermal Governor (Desktop, Quick-Export, or API 26-28 -1 fallback)
	if _last_p95_ms >= P95_STEP_DOWN_SAFE_MS:
		return TIER_THERMAL_SAFE
	if _last_p95_ms >= P95_STEP_DOWN_BALANCED_MS:
		return TIER_BALANCED
	if _last_p95_ms <= P95_STEP_UP_RECOVERY_MS:
		return TIER_HIGH
	return current_quality_tier


func _update_hysteresis(desired_tier: int, delta_sec: float) -> void:
	if desired_tier > current_quality_tier:
		# Thermal/frame pressure: require sustained 5.0s before stepping down quality.
		_up_recovery_sec = 0.0
		_down_pressure_sec += delta_sec
		if _down_pressure_sec >= STEP_DOWN_HOLD_SEC:
			_down_pressure_sec = 0.0
			var next_tier := mini(current_quality_tier + 1, TIER_THERMAL_SAFE)
			_apply_tier_parameters(next_tier, true)
	elif desired_tier < current_quality_tier:
		# Recovery window: require sustained 15.0s before stepping back up quality.
		_down_pressure_sec = 0.0
		_up_recovery_sec += delta_sec
		if _up_recovery_sec >= STEP_UP_HOLD_SEC:
			_up_recovery_sec = 0.0
			var next_tier := maxi(current_quality_tier - 1, TIER_HIGH)
			_apply_tier_parameters(next_tier, true)
	else:
		# Stable inside hysteresis band: decay timers cleanly so transient spikes never accumulate.
		_down_pressure_sec = 0.0
		_up_recovery_sec = 0.0


func _apply_tier_parameters(tier: int, emit_change: bool) -> void:
	var changed := (tier != current_quality_tier)
	current_quality_tier = tier
	match tier:
		TIER_HIGH:
			current_render_scale = 1.0
			current_shadow_distance = 180.0
			current_vfx_budget_scale = 1.0
		TIER_BALANCED:
			current_render_scale = 0.85
			current_shadow_distance = 120.0
			current_vfx_budget_scale = 0.65
		_:
			current_render_scale = 0.75
			current_shadow_distance = 80.0
			current_vfx_budget_scale = 0.35

	var vp := get_viewport()
	if vp != null:
		vp.scaling_3d_scale = current_render_scale

	if changed and emit_change:
		_tier_change_count += 1
		quality_tier_changed.emit(
			current_quality_tier,
			current_render_scale,
			current_shadow_distance,
			current_vfx_budget_scale
		)


func _compute_p95_ms() -> float:
	if _frame_ring_count <= 0:
		return 16.67
	# Simple insertion sort into scratch buffer (<= 60 elements, zero heap allocations).
	for i in range(_frame_ring_count):
		var val: float = _frame_ms_ring[i]
		var j := i - 1
		while j >= 0 and _sort_scratch[j] > val:
			_sort_scratch[j + 1] = _sort_scratch[j]
			j -= 1
		_sort_scratch[j + 1] = val
	var p95_idx := int(floor(float(_frame_ring_count - 1) * 0.95))
	return _sort_scratch[clampi(p95_idx, 0, _frame_ring_count - 1)]


## Requests Play Integrity attestation token.
## On Android with IronHorizonAndroidPlugin: calls native asynchronous Play Integrity API.
## On Desktop / Quick-Export: emits a dev-only mock nonce (rejected by production servers).
func request_integrity_token(nonce: String) -> void:
	var trimmed := nonce.strip_edges()
	if trimmed.length() < 16:
		integrity_token_failed.emit(-1002, "Nonce must be at least 16 characters.")
		return

	if _using_native_plugin and _android_plugin != null and _android_plugin.has_method("requestPlayIntegrityToken"):
		_android_plugin.call("requestPlayIntegrityToken", trimmed)
		return

	# Dev-only fallback token: production Go relay rejects this unless compiled with //go:build dev_mock_attestation.
	var mock_token := "DEV_MOCK_NONCE:" + trimmed
	integrity_token_ready.emit(mock_token, true)


func _on_native_integrity_token_ready(token: String) -> void:
	integrity_token_ready.emit(token, false)


func _on_native_integrity_token_failed(code: int, message: String) -> void:
	integrity_token_failed.emit(code, message)


func get_device_tier_hints() -> Dictionary:
	if _using_native_plugin and _android_plugin != null and _android_plugin.has_method("getDeviceTierHints"):
		var native_hints: Variant = _android_plugin.call("getDeviceTierHints")
		if native_hints is Dictionary:
			return native_hints

	var safe_rect := DisplayServer.get_display_safe_area()
	var win_size := DisplayServer.window_get_size()
	var inset_left := maxi(0, safe_rect.position.x)
	var inset_top := maxi(0, safe_rect.position.y)
	var inset_right := maxi(0, win_size.x - (safe_rect.position.x + safe_rect.size.x))
	var inset_bottom := maxi(0, win_size.y - (safe_rect.position.y + safe_rect.size.y))

	return {
		"total_ram_mb": 8192,
		"available_ram_mb": 4096,
		"cpu_cores": OS.get_processor_count(),
		"vulkan_api_version": 0x401000,
		"vulkan_major": 1,
		"vulkan_minor": 1,
		"sdk_int": 0,
		"supports_thermal_api": false,
		"safe_inset_left": inset_left,
		"safe_inset_top": inset_top,
		"safe_inset_right": inset_right,
		"safe_inset_bottom": inset_bottom,
		"recommended_tier": "high",
	}
