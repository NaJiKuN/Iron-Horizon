class_name IronHorizonPlatformServices
extends Node

## Platform bridge for IRON HORIZON: TACTICAL COMMAND (v4.2).
##
## - Mounts external PAD install-time resource packs (`pixel_pack.pck`, `audio_pack.pck`)
##   via `ProjectSettings.load_resource_pack(...)`, falling back cleanly to Desktop /
##   direct-APK bundled assets or `GreyboxPixelAtlasFactory`.
## - Bridges `IronHorizonAndroidPlugin` (Thermal API SDK >= 29, Play Integrity, Device Tier Hints)
##   with strict 5.0s step-down / 15.0s step-up thermal hysteresis and seamless Desktop fallback.

signal thermal_tier_changed(new_tier: int, source: String)
signal integrity_token_ready(token: String)
signal integrity_token_failed(code: int, message: String)
signal resource_packs_mounted(status: Dictionary)

const ANDROID_PLUGIN_NAME: String = "IronHorizonAndroidPlugin"

const QUALITY_TIER_HIGH: int = 0
const QUALITY_TIER_MEDIUM: int = 1
const QUALITY_TIER_LOW: int = 2
const QUALITY_TIER_CRITICAL: int = 3

const THERMAL_STEP_DOWN_HOLD_SEC: float = 5.0
const THERMAL_STEP_UP_HOLD_SEC: float = 15.0
const THERMAL_POLL_INTERVAL_SEC: float = 0.5
const FRAME_TIME_WINDOW_SIZE: int = 120

var _android_plugin: Object = null
var _using_native_plugin: bool = false
var _quality_tier: int = QUALITY_TIER_HIGH
var _step_down_hold_sec: float = 0.0
var _step_up_hold_sec: float = 0.0
var _poll_accum_sec: float = 0.0
var _last_thermal_source: String = "p95_fallback"
var _last_raw_thermal_status: int = -1

var _frame_times_ms: PackedFloat32Array = PackedFloat32Array()
var _frame_cursor: int = 0
var _frame_samples: int = 0
var _last_p95_ms: float = 16.6

var _mounted_packs: Dictionary = {
	"pixel_pack": "uninitialized",
	"audio_pack": "uninitialized",
	"pixel_pack_path": "",
	"audio_pack_path": "",
}

func _ready() -> void:
	_frame_times_ms.resize(FRAME_TIME_WINDOW_SIZE)
	_bind_android_plugin()
	mount_external_packs()

func _bind_android_plugin(override_plugin: Object = null) -> void:
	if override_plugin != null:
		_android_plugin = override_plugin
		_using_native_plugin = true
	elif Engine.has_singleton(ANDROID_PLUGIN_NAME):
		_android_plugin = Engine.get_singleton(ANDROID_PLUGIN_NAME)
		_using_native_plugin = _android_plugin != null
	else:
		_android_plugin = null
		_using_native_plugin = false

	if _using_native_plugin and _android_plugin != null:
		if _android_plugin.has_signal("integrity_token_ready"):
			var cb_ok := Callable(self, "_on_native_integrity_ready")
			if not _android_plugin.is_connected("integrity_token_ready", cb_ok):
				_android_plugin.connect("integrity_token_ready", cb_ok)
		if _android_plugin.has_signal("integrity_token_failed"):
			var cb_err := Callable(self, "_on_native_integrity_failed")
			if not _android_plugin.is_connected("integrity_token_failed", cb_err):
				_android_plugin.connect("integrity_token_failed", cb_err)

func is_native_android_plugin_active() -> bool:
	return _using_native_plugin

func get_active_renderer_backend() -> String:
	var method := RenderingServer.get_current_rendering_method()
	if method == "gl_compatibility":
		return "gles3"
	if method == "mobile" or method == "forward_plus":
		return "vulkan_mobile"
	return method

func get_quality_tier() -> int:
	return _quality_tier

func get_last_thermal_source() -> String:
	return _last_thermal_source

func get_last_p95_ms() -> float:
	return _last_p95_ms

func get_mounted_packs_status() -> Dictionary:
	return _mounted_packs.duplicate(true)

func mount_external_packs(extra_search_dirs: PackedStringArray = PackedStringArray()) -> Dictionary:
	var pixel_path := _resolve_pack_file("pad_pixel_pack", "pixel_pack.pck", extra_search_dirs)
	var audio_path := _resolve_pack_file("pad_audio_pack", "audio_pack.pck", extra_search_dirs)

	if not pixel_path.is_empty():
		var loaded_px := ProjectSettings.load_resource_pack(pixel_path, true)
		_mounted_packs["pixel_pack"] = "mounted" if loaded_px else "mount_failed_fallback_greybox"
		_mounted_packs["pixel_pack_path"] = pixel_path
	else:
		_mounted_packs["pixel_pack"] = "fallback_greybox"
		_mounted_packs["pixel_pack_path"] = ""

	if not audio_path.is_empty():
		var loaded_au := ProjectSettings.load_resource_pack(audio_path, true)
		_mounted_packs["audio_pack"] = "mounted" if loaded_au else "mount_failed_fallback_procedural"
		_mounted_packs["audio_pack_path"] = audio_path
	else:
		_mounted_packs["audio_pack"] = "fallback_procedural"
		_mounted_packs["audio_pack_path"] = ""

	resource_packs_mounted.emit(_mounted_packs.duplicate(true))
	return _mounted_packs.duplicate(true)

func _resolve_pack_file(pack_module: String, pck_filename: String, extra_search_dirs: PackedStringArray) -> String:
	var candidates := PackedStringArray()

	if _using_native_plugin and _android_plugin != null and _android_plugin.has_method("getAssetPackAssetsPath"):
		var pad_dir: String = str(_android_plugin.call("getAssetPackAssetsPath", pack_module))
		if not pad_dir.is_empty():
			candidates.append(pad_dir.path_join(pck_filename))

	for dir_path in extra_search_dirs:
		if not dir_path.is_empty():
			candidates.append(dir_path.path_join(pck_filename))

	var exe_dir := OS.get_executable_path().get_base_dir()
	if not exe_dir.is_empty():
		candidates.append(exe_dir.path_join(pck_filename))
		candidates.append(exe_dir.path_join("packs").path_join(pck_filename))

	candidates.append(ProjectSettings.globalize_path("user://packs").path_join(pck_filename))
	candidates.append(ProjectSettings.globalize_path("res://assets_baked").path_join(pck_filename))

	for candidate in candidates:
		if FileAccess.file_exists(candidate):
			return candidate
	return ""

func _process(delta: float) -> void:
	if _frame_times_ms.size() == FRAME_TIME_WINDOW_SIZE:
		_frame_times_ms[_frame_cursor] = delta * 1000.0
		_frame_cursor = (_frame_cursor + 1) % FRAME_TIME_WINDOW_SIZE
		_frame_samples = mini(_frame_samples + 1, FRAME_TIME_WINDOW_SIZE)

	_poll_accum_sec += delta
	if _poll_accum_sec >= THERMAL_POLL_INTERVAL_SEC:
		var dt := _poll_accum_sec
		_poll_accum_sec = 0.0
		step_thermal_governor(dt)

func _compute_p95_frame_ms() -> float:
	if _frame_samples <= 0:
		return 16.6
	var sorted := PackedFloat32Array()
	sorted.resize(_frame_samples)
	for i in range(_frame_samples):
		sorted[i] = _frame_times_ms[i]
	sorted.sort()
	var idx := clampi(int(floor(float(_frame_samples - 1) * 0.95)), 0, _frame_samples - 1)
	return float(sorted[idx])

func step_thermal_governor(dt_sec: float, forced_thermal_status: int = -2, forced_p95_ms: float = -1.0) -> int:
	var target_tier := QUALITY_TIER_HIGH
	var raw_thermal := -1

	if forced_thermal_status != -2:
		raw_thermal = forced_thermal_status
	elif _using_native_plugin and _android_plugin != null and _android_plugin.has_method("getCurrentThermalStatus"):
		raw_thermal = int(_android_plugin.call("getCurrentThermalStatus"))

	_last_raw_thermal_status = raw_thermal

	if raw_thermal >= 0:
		_last_thermal_source = "android_thermal_api"
		target_tier = _map_android_thermal_to_tier(raw_thermal)
	else:
		_last_thermal_source = "p95_fallback"
		_last_p95_ms = forced_p95_ms if forced_p95_ms >= 0.0 else _compute_p95_frame_ms()
		target_tier = _map_p95_to_tier(_last_p95_ms)

	# Asymmetric hysteresis: 5.0s sustained pressure to step DOWN visual quality,
	# 15.0s sustained cool headroom to step UP visual quality.
	if target_tier > _quality_tier:
		_step_up_hold_sec = 0.0
		_step_down_hold_sec += dt_sec
		if _step_down_hold_sec >= THERMAL_STEP_DOWN_HOLD_SEC:
			_quality_tier = mini(_quality_tier + 1, target_tier)
			_step_down_hold_sec = 0.0
			thermal_tier_changed.emit(_quality_tier, _last_thermal_source)
	elif target_tier < _quality_tier:
		_step_down_hold_sec = 0.0
		_step_up_hold_sec += dt_sec
		if _step_up_hold_sec >= THERMAL_STEP_UP_HOLD_SEC:
			_quality_tier = maxi(_quality_tier - 1, target_tier)
			_step_up_hold_sec = 0.0
			thermal_tier_changed.emit(_quality_tier, _last_thermal_source)
	else:
		_step_down_hold_sec = 0.0
		_step_up_hold_sec = 0.0

	return _quality_tier

func reset_thermal_governor_state() -> void:
	_quality_tier = QUALITY_TIER_HIGH
	_step_down_hold_sec = 0.0
	_step_up_hold_sec = 0.0

static func _map_android_thermal_to_tier(status: int) -> int:
	# Android PowerManager.THERMAL_STATUS_*: 0=NONE, 1=LIGHT, 2=MODERATE, 3=SEVERE, 4+=CRITICAL/EMERGENCY/SHUTDOWN
	if status <= 1:
		return QUALITY_TIER_HIGH
	if status == 2:
		return QUALITY_TIER_MEDIUM
	if status == 3:
		return QUALITY_TIER_LOW
	return QUALITY_TIER_CRITICAL

static func _map_p95_to_tier(p95_ms: float) -> int:
	if p95_ms > 36.0:
		return QUALITY_TIER_CRITICAL
	if p95_ms > 28.0:
		return QUALITY_TIER_LOW
	if p95_ms > 20.0:
		return QUALITY_TIER_MEDIUM
	return QUALITY_TIER_HIGH

func request_play_integrity_token(nonce: String) -> void:
	var clean_nonce := nonce.strip_edges()
	if clean_nonce.is_empty():
		integrity_token_failed.emit(-1, "empty_nonce")
		return

	if _using_native_plugin and _android_plugin != null and _android_plugin.has_method("requestPlayIntegrityToken"):
		_android_plugin.call("requestPlayIntegrityToken", clean_nonce)
	else:
		# Dev-only desktop/non-Gradle fallback token (explicitly rejected by production servers
		# unless built with opt-in `dev_mock_attestation` feature).
		integrity_token_ready.emit("DEV_MOCK_NONCE:" + clean_nonce)

func get_safe_area_insets_px() -> Vector4i:
	var ds := _query_display_server_safe_area_px()
	var pl_left := 0
	var pl_top := 0
	var pl_right := 0
	var pl_bottom := 0
	if _using_native_plugin and _android_plugin != null:
		if _android_plugin.has_method("getSafeAreaInsets"):
			var raw_arr: Variant = _android_plugin.call("getSafeAreaInsets")
			if raw_arr is PackedInt32Array or raw_arr is Array:
				if raw_arr.size() >= 4:
					pl_left = maxi(0, int(raw_arr[0]))
					pl_top = maxi(0, int(raw_arr[1]))
					pl_right = maxi(0, int(raw_arr[2]))
					pl_bottom = maxi(0, int(raw_arr[3]))
		elif _android_plugin.has_method("getDeviceTierHints"):
			var raw_dict: Variant = _android_plugin.call("getDeviceTierHints")
			if typeof(raw_dict) == TYPE_DICTIONARY:
				pl_left = maxi(0, int(raw_dict.get("safe_area_left", 0)))
				pl_top = maxi(0, int(raw_dict.get("safe_area_top", 0)))
				pl_right = maxi(0, int(raw_dict.get("safe_area_right", 0)))
				pl_bottom = maxi(0, int(raw_dict.get("safe_area_bottom", 0)))
	return Vector4i(
		maxi(ds.x, pl_left),
		maxi(ds.y, pl_top),
		maxi(ds.z, pl_right),
		maxi(ds.w, pl_bottom)
	)

func _query_display_server_safe_area_px() -> Vector4i:
	var safe_rect := DisplayServer.get_display_safe_area()
	var win_size := DisplayServer.window_get_size()
	if win_size.x <= 0 or win_size.y <= 0 or safe_rect.size.x <= 0 or safe_rect.size.y <= 0:
		return Vector4i.ZERO
	return Vector4i(
		clampi(safe_rect.position.x, 0, int(float(win_size.x) * 0.25)),
		clampi(safe_rect.position.y, 0, int(float(win_size.y) * 0.25)),
		clampi(win_size.x - (safe_rect.position.x + safe_rect.size.x), 0, int(float(win_size.x) * 0.25)),
		clampi(win_size.y - (safe_rect.position.y + safe_rect.size.y), 0, int(float(win_size.y) * 0.25))
	)

func get_device_tier_hints() -> Dictionary:
	var renderer := get_active_renderer_backend()
	var ds := _query_display_server_safe_area_px()

	if _using_native_plugin and _android_plugin != null and _android_plugin.has_method("getDeviceTierHints"):
		var raw: Variant = _android_plugin.call("getDeviceTierHints")
		if typeof(raw) == TYPE_DICTIONARY:
			var hints: Dictionary = raw.duplicate()
			hints["safe_area_left"] = maxi(int(hints.get("safe_area_left", 0)), ds.x)
			hints["safe_area_top"] = maxi(int(hints.get("safe_area_top", 0)), ds.y)
			hints["safe_area_right"] = maxi(int(hints.get("safe_area_right", 0)), ds.z)
			hints["safe_area_bottom"] = maxi(int(hints.get("safe_area_bottom", 0)), ds.w)
			hints["renderer_backend"] = renderer
			hints["native_plugin"] = true
			return hints

	return {
		"total_ram_mb": 4096,
		"cpu_cores": OS.get_processor_count(),
		"vulkan_api_version": 0x00401000 if renderer == "vulkan_mobile" else 0,
		"sdk_int": 0,
		"safe_area_left": ds.x,
		"safe_area_top": ds.y,
		"safe_area_right": ds.z,
		"safe_area_bottom": ds.w,
		"renderer_backend": renderer,
		"native_plugin": false,
	}

func _on_native_integrity_ready(token: String) -> void:
	integrity_token_ready.emit(token)

func _on_native_integrity_failed(code: int, message: String) -> void:
	integrity_token_failed.emit(code, message)
