class_name IronHorizonProtectedAudioMixer
extends Node

## Protected <= 24ch Spatial Audio Mixer for IRON HORIZON: TACTICAL COMMAND (v4.2).
##
## Strictly enforces:
## - Fixed pre-allocated AudioStreamPlayer pools at _ready() (ZERO mid-match node creation):
##     * 4ch TAC_COM / Radio_Squelch (Bus 1/2)
##     * 2ch Unit_Barks (Bus 3, 3.5s cooldown)
##     * 18ch Combat_Near / Combat_Far -> Combat_SFX (Bus 4/5/6, fast-attack AudioEffectCompressor)
##     * Total protected channels <= 24 (+ adaptive 3-state Music bus)
## - Zero per-unit GDScript loops: consumes ONLY bounded <= 128 SimAudioEvent array per tick.
## - Acoustic Cluster Aggregation (16x16-tile chunk / 60ms window)
## - Command Room Mix (Strategic Zoom z3 -> Combat_Far + attenuation)
## - Strict FoW Audio Gate (drops enemy SFX outside Visual, except global Superweapon sirens & visible impacts)
## - 100ms Lease CIWS Loops (max 2 concurrent -> automatic ciws_spindown_tail on expiry)
## - Ricochet Ping (<= 5000 bps, 1.5s cooldown)
## - 0.4s Aggregated Artillery Whistle (max 1 per 16x16 chunk inside Visual)
## - 0.15s Pre-Detonation Vacuum Duck (-10 dB on Combat_SFX & Music, 10s cooldown)
## - 9 Sub-Commander Taunt Rationing (6 offline triggers >= 25s CD; Online PvP = Intro+Superweapon only;
##   muted via mute_taunts OR automatically when competitive_clarity_mode == true)

signal audio_pack_status_changed(mounted: bool, loaded_streams: int)

const BUS_MASTER: StringName = &"Master"
const BUS_TAC_COM: StringName = &"TAC_COM"
const BUS_RADIO_SQUELCH: StringName = &"Radio_Squelch"
const BUS_UNIT_BARKS: StringName = &"Unit_Barks"
const BUS_COMBAT_SFX: StringName = &"Combat_SFX"
const BUS_COMBAT_NEAR: StringName = &"Combat_Near"
const BUS_COMBAT_FAR: StringName = &"Combat_Far"
const BUS_MUSIC: StringName = &"Music"

const MAX_TAC_COM_CHANNELS: int = 4
const MAX_BARK_CHANNELS: int = 2
const MAX_COMBAT_SFX_CHANNELS: int = 18
const MAX_PROTECTED_CHANNELS: int = 24
const MAX_SIM_AUDIO_EVENTS_PER_TICK: int = 128
const MAX_CIWS_LEASES: int = 2

const BARK_COOLDOWN_SEC: float = 3.5
const CIWS_LEASE_DURATION_SEC: float = 0.100
const RICOCHET_MAX_BPS: int = 5000
const RICOCHET_COOLDOWN_SEC: float = 1.5
const ARTILLERY_WHISTLE_WINDOW_SEC: float = 0.40
const ACOUSTIC_CLUSTER_WINDOW_SEC: float = 0.060
const ACOUSTIC_CLUSTER_TILE_SIZE_CM: int = 4800 # 16 tiles * 300 cm/tile
const NEAR_FAR_THRESHOLD_CM: int = 4500 # 15 tiles from camera focus
const VACUUM_DUCK_DURATION_SEC: float = 0.15
const VACUUM_DUCK_COOLDOWN_SEC: float = 10.0
const VACUUM_DUCK_DB: float = -10.0
const TAC_COM_DUCK_DB: float = -4.0
const COMMAND_ROOM_COMBAT_ATTEN_DB: float = -4.5
const MUSIC_BASE_DB: float = -4.0
const TAUNT_COOLDOWN_SEC: float = 25.0
const COMBAT_PITCH_MIN: float = 0.95
const COMBAT_PITCH_MAX: float = 1.05
const DEFAULT_SAMPLE_RATE_HZ: int = 22050

const MASTER_HPF_CUTOFF_HZ: float = 80.0
const MASTER_LIMITER_CEILING_DB: float = -0.3
const RADIO_BPF_CUTOFF_HZ: float = 1400.0
const COMBAT_COMPRESSOR_ATTACK_US: float = 350.0
const COMBAT_COMPRESSOR_RATIO: float = 6.0
const COMBAT_COMPRESSOR_THRESHOLD_DB: float = -12.0
const COMBAT_FAR_LPF_CUTOFF_HZ: float = 2200.0

const SIM_BUS_COMBAT: int = 1
const SIM_BUS_POWER: int = 2
const SIM_BUS_SUPERWEAPON: int = 3
const SIM_BUS_TAC_COM: int = 4
const SIM_BUS_BARK: int = 5

const CUE_AUTOCANNON: int = 1
const CUE_TANK_CANNON: int = 2
const CUE_HELION_BEAM: int = 3
const CUE_ARC_RAIL: int = 4
const CUE_ARTILLERY_WHISTLE: int = 5
const CUE_EXPLOSION_NEAR: int = 6
const CUE_EXPLOSION_FAR: int = 7
const CUE_CIWS_LOOP: int = 8
const CUE_CIWS_SPINDOWN: int = 9
const CUE_RICOCHET_PING: int = 10
const CUE_EMP_SHOCKWAVE: int = 11
const CUE_VACUUM_DUCK: int = 12
const CUE_UNIT_BARK: int = 20
const CUE_SUB_CMDR_TAUNT: int = 30
const CUE_GENERAL_POWER_BASE: int = 50
const CUE_SUPERWEAPON_SIREN: int = 90
const CUE_SUPERWEAPON_DETONATION: int = 91
const CUE_TAC_COM_BASE: int = 100

const CANONICAL_CUE_IDS: Array[String] = [
	"autocannon_burst",
	"tank_cannon_fire",
	"helion_beam_pulse",
	"arc_rail_zap",
	"artillery_whistle_04s",
	"explosion_near",
	"explosion_far",
	"ciws_loop_100ms",
	"ciws_spindown_tail",
	"ricochet_ping",
	"emp_shockwave",
	"superweapon_siren",
	"tac_com_squelch_chime",
	"unit_bark_confirm",
	"sub_commander_taunt_chime",
	"vacuum_duck_whoosh",
	"music_peace_loop",
	"music_tension_loop",
	"music_combat_loop",
]

const SUB_COMMANDERS: Array[String] = [
	"atc_vance_air_drone",
	"atc_sterling_helion_def",
	"atc_kael_specops",
	"vid_kozlov_heavy_air",
	"vid_morozova_thermo_siege",
	"vid_chen_arc_emp",
	"hfs_rook_tunnel_swarm",
	"hfs_nyx_ew_chameleon",
	"hfs_kestrel_breach_hazmat",
]

const OFFLINE_TAUNT_TRIGGERS: Array[String] = [
	"Intro",
	"FirstBlood",
	"Expansion",
	"TechTier3",
	"Superweapon",
	"LowHP",
]

const ONLINE_PVP_TAUNT_TRIGGERS: Array[String] = [
	"Intro",
	"Superweapon",
]

var _pools_initialized: bool = false
var _bus_layout_verified: bool = false
var _audio_pack_mounted: bool = false

var _tac_com_players: Array[AudioStreamPlayer] = []
var _tac_com_busy_until: PackedFloat64Array = PackedFloat64Array()
var _tac_com_priorities: PackedInt32Array = PackedInt32Array()

var _bark_players: Array[AudioStreamPlayer] = []
var _bark_busy_until: PackedFloat64Array = PackedFloat64Array()

var _combat_players: Array[AudioStreamPlayer] = []
var _combat_busy_until: PackedFloat64Array = PackedFloat64Array()
var _combat_priorities: PackedInt32Array = PackedInt32Array()

var _music_player: AudioStreamPlayer = null
var _music_state: String = "Peace"
var _music_faction: String = "atc"

var _streams: Dictionary = {}
var _cue_durations_sec: Dictionary = {}

var _sim_bridge: Node = null
var _camera_rig: Node = null
var _camera_focus_cm: Vector2i = Vector2i(9600, 9600)

var _clock_sec: float = 0.0
var _pitch_rng_state: int = 0x51A7_9001
var _last_polled_sim_tick: int = -1

var _is_strategic_zoom: bool = false
var _is_online_pvp: bool = false
var _mute_taunts: bool = false
var _competitive_clarity_mode: bool = false

var _last_bark_sec: float = -100.0
var _last_ricochet_sec: float = -100.0
var _last_vacuum_duck_sec: float = -100.0
var _vacuum_duck_until_sec: float = -1.0

var _cluster_last_trigger: Dictionary = {} # key -> {"time": float, "count": int}
var _artillery_chunk_last_sec: Dictionary = {} # chunk_key -> float
var _ciws_leases: Dictionary = {} # lease_key -> {"player_idx": int, "expires_at": float, "x_cm": int, "y_cm": int}
var _taunt_last_sec_by_cmdr: Dictionary = {} # sub_commander_id -> float

# Telemetry counters
var _peak_active_tac_com: int = 0
var _peak_active_barks: int = 0
var _peak_active_combat_sfx: int = 0
var _peak_total_active_protected_channels: int = 0

var _played_count: int = 0
var _fow_dropped_count: int = 0
var _clustered_coalesced_count: int = 0
var _dropped_by_cap_count: int = 0
var _command_room_routed_count: int = 0
var _ciws_renewed_count: int = 0
var _ciws_cap_dropped_count: int = 0
var _ciws_spindown_count: int = 0
var _ricochet_played_count: int = 0
var _ricochet_rejected_bps_count: int = 0
var _ricochet_cooldown_dropped_count: int = 0
var _artillery_whistle_played_count: int = 0
var _artillery_whistle_coalesced_count: int = 0
var _vacuum_duck_count: int = 0
var _vacuum_duck_cooldown_dropped_count: int = 0
var _taunt_played_count: int = 0
var _taunt_rationed_dropped_count: int = 0
var _taunt_cooldown_dropped_count: int = 0
var _taunt_muted_dropped_count: int = 0

func _ready() -> void:
	ensure_initialized()

func _exit_tree() -> void:
	shutdown_audio()

func shutdown_audio() -> void:
	for p in _tac_com_players:
		if is_instance_valid(p):
			p.stop()
			p.stream = null
	for p in _bark_players:
		if is_instance_valid(p):
			p.stop()
			p.stream = null
	for p in _combat_players:
		if is_instance_valid(p):
			p.stop()
			p.stream = null
	if _music_player != null and is_instance_valid(_music_player):
		_music_player.stop()
		_music_player.stream = null
	_streams.clear()

func ensure_initialized() -> void:
	ensure_audio_bus_layout()
	_allocate_fixed_player_pools()
	if _streams.is_empty():
		load_baked_streams()

func bind_systems(sim_bridge_node: Node, camera_node: Node = null) -> void:
	ensure_initialized()
	_sim_bridge = sim_bridge_node
	_camera_rig = camera_node

func _process(delta: float) -> void:
	if not _pools_initialized:
		return
	step_mixer(delta)

func step_mixer(
	delta_sec: float,
	sim_bridge_override: Node = null,
	is_strategic_override: Variant = null
) -> void:
	ensure_initialized()
	if sim_bridge_override != null:
		_sim_bridge = sim_bridge_override
	if is_strategic_override != null:
		_is_strategic_zoom = bool(is_strategic_override)
	elif _camera_rig != null:
		var strat_val = _camera_rig.get("is_strategic_zoom")
		if typeof(strat_val) == TYPE_BOOL:
			_is_strategic_zoom = bool(strat_val)
		var focus_val = _camera_rig.get("focus_ground_m")
		if typeof(focus_val) == TYPE_VECTOR3:
			var v3: Vector3 = focus_val
			_camera_focus_cm = Vector2i(int(round(v3.x * 100.0)), int(round(v3.z * 100.0)))

	advance_time(delta_sec)

	if _sim_bridge != null and _sim_bridge.has_method("get_recent_audio_events_array"):
		var should_poll := true
		if sim_bridge_override == null and _sim_bridge.has_method("current_tick"):
			var cur_tick := int(_sim_bridge.call("current_tick"))
			if cur_tick == _last_polled_sim_tick:
				should_poll = false
			else:
				_last_polled_sim_tick = cur_tick
		if should_poll:
			var raw_events = _sim_bridge.call("get_recent_audio_events_array")
			if typeof(raw_events) == TYPE_ARRAY and not (raw_events as Array).is_empty():
				process_sim_audio_events(raw_events as Array, _sim_bridge, _clock_sec)

func advance_time(delta_sec: float) -> void:
	ensure_initialized()
	if delta_sec > 0.0:
		_clock_sec += delta_sec
	_expire_ciws_leases()
	_update_bus_ducking()
	_sample_peak_channels()

## Ensures the runtime AudioServer matches `godot_client/audio/default_bus_layout.tres` 100%.
func ensure_audio_bus_layout() -> bool:
	var check := verify_bus_topology()
	if bool(check.get("ok", false)):
		_bus_layout_verified = true
		return true

	# Reconstruct canonical 8-bus hierarchy deterministically in-place.
	while AudioServer.bus_count > 1:
		AudioServer.remove_bus(AudioServer.bus_count - 1)
	while AudioServer.get_bus_effect_count(0) > 0:
		AudioServer.remove_bus_effect(0, AudioServer.get_bus_effect_count(0) - 1)

	AudioServer.set_bus_name(0, BUS_MASTER)
	AudioServer.set_bus_volume_db(0, 0.0)
	var master_hpf := AudioEffectHighPassFilter.new()
	master_hpf.resource_name = "MasterHPF80Hz"
	master_hpf.cutoff_hz = MASTER_HPF_CUTOFF_HZ
	master_hpf.resonance = 0.7
	AudioServer.add_bus_effect(0, master_hpf, 0)

	var master_lim := AudioEffectLimiter.new()
	master_lim.resource_name = "MasterLimiter"
	master_lim.ceiling_db = MASTER_LIMITER_CEILING_DB
	master_lim.threshold_db = -1.0
	master_lim.soft_clip_db = 2.0
	AudioServer.add_bus_effect(0, master_lim, 1)

	# [1] TAC_COM -> Master
	var idx_tac := AudioServer.bus_count
	AudioServer.add_bus(idx_tac)
	AudioServer.set_bus_name(idx_tac, BUS_TAC_COM)
	AudioServer.set_bus_send(idx_tac, BUS_MASTER)

	# [2] Radio_Squelch -> TAC_COM (BandPass + Overdrive DSP)
	var idx_radio := AudioServer.bus_count
	AudioServer.add_bus(idx_radio)
	AudioServer.set_bus_name(idx_radio, BUS_RADIO_SQUELCH)
	AudioServer.set_bus_send(idx_radio, BUS_TAC_COM)
	var radio_bpf := AudioEffectBandPassFilter.new()
	radio_bpf.resource_name = "RadioSquelchBPF"
	radio_bpf.cutoff_hz = RADIO_BPF_CUTOFF_HZ
	radio_bpf.resonance = 0.75
	AudioServer.add_bus_effect(idx_radio, radio_bpf, 0)
	var radio_od := AudioEffectDistortion.new()
	radio_od.resource_name = "RadioSquelchOverdrive"
	radio_od.mode = AudioEffectDistortion.MODE_OVERDRIVE
	radio_od.pre_gain = 1.5
	radio_od.drive = 0.22
	radio_od.post_gain = -1.5
	AudioServer.add_bus_effect(idx_radio, radio_od, 1)

	# [3] Unit_Barks -> Master
	var idx_barks := AudioServer.bus_count
	AudioServer.add_bus(idx_barks)
	AudioServer.set_bus_name(idx_barks, BUS_UNIT_BARKS)
	AudioServer.set_bus_send(idx_barks, BUS_MASTER)

	# [4] Combat_SFX -> Master (fast-attack AudioEffectCompressor upstream of ducking & Master)
	var idx_combat := AudioServer.bus_count
	AudioServer.add_bus(idx_combat)
	AudioServer.set_bus_name(idx_combat, BUS_COMBAT_SFX)
	AudioServer.set_bus_send(idx_combat, BUS_MASTER)
	var comp := AudioEffectCompressor.new()
	comp.resource_name = "CombatSFXFastCompressor"
	comp.threshold = COMBAT_COMPRESSOR_THRESHOLD_DB
	comp.ratio = COMBAT_COMPRESSOR_RATIO
	comp.gain = 0.0
	comp.attack_us = COMBAT_COMPRESSOR_ATTACK_US
	comp.release_ms = 120.0
	comp.mix = 1.0
	AudioServer.add_bus_effect(idx_combat, comp, 0)

	# [5] Combat_Near -> Combat_SFX
	var idx_near := AudioServer.bus_count
	AudioServer.add_bus(idx_near)
	AudioServer.set_bus_name(idx_near, BUS_COMBAT_NEAR)
	AudioServer.set_bus_send(idx_near, BUS_COMBAT_SFX)

	# [6] Combat_Far -> Combat_SFX (2.2 kHz LowPass)
	var idx_far := AudioServer.bus_count
	AudioServer.add_bus(idx_far)
	AudioServer.set_bus_name(idx_far, BUS_COMBAT_FAR)
	AudioServer.set_bus_send(idx_far, BUS_COMBAT_SFX)
	var far_lpf := AudioEffectLowPassFilter.new()
	far_lpf.resource_name = "CombatFarLPF2200Hz"
	far_lpf.cutoff_hz = COMBAT_FAR_LPF_CUTOFF_HZ
	far_lpf.resonance = 0.5
	AudioServer.add_bus_effect(idx_far, far_lpf, 0)

	# [7] Music -> Master
	var idx_music := AudioServer.bus_count
	AudioServer.add_bus(idx_music)
	AudioServer.set_bus_name(idx_music, BUS_MUSIC)
	AudioServer.set_bus_send(idx_music, BUS_MASTER)
	AudioServer.set_bus_volume_db(idx_music, MUSIC_BASE_DB)

	var post_check := verify_bus_topology()
	_bus_layout_verified = bool(post_check.get("ok", false))
	return _bus_layout_verified

func verify_bus_topology() -> Dictionary:
	var errors: Array[String] = []
	var expected_sends := {
		"Master": "",
		"TAC_COM": "Master",
		"Radio_Squelch": "TAC_COM",
		"Unit_Barks": "Master",
		"Combat_SFX": "Master",
		"Combat_Near": "Combat_SFX",
		"Combat_Far": "Combat_SFX",
		"Music": "Master",
	}

	for bus_name in expected_sends.keys():
		var idx := AudioServer.get_bus_index(bus_name)
		if idx < 0:
			errors.append("missing bus '%s'" % bus_name)
			continue
		var want_send := str(expected_sends[bus_name])
		if bus_name != "Master" and String(AudioServer.get_bus_send(idx)) != want_send:
			errors.append(
				"bus '%s' send='%s', expected '%s'" % [
					bus_name,
					String(AudioServer.get_bus_send(idx)),
					want_send,
				]
			)

	# Master: 80 Hz HPF + Limiter <= -0.3 dB
	var idx_master := AudioServer.get_bus_index(BUS_MASTER)
	if idx_master >= 0:
		var has_hpf := false
		var has_lim := false
		for ei in range(AudioServer.get_bus_effect_count(idx_master)):
			var fx := AudioServer.get_bus_effect(idx_master, ei)
			if fx is AudioEffectHighPassFilter and (fx as AudioEffectHighPassFilter).cutoff_hz <= 90.0:
				has_hpf = true
			elif fx is AudioEffectLimiter and (fx as AudioEffectLimiter).ceiling_db <= -0.29:
				has_lim = true
		if not has_hpf:
			errors.append("Master missing 80 Hz AudioEffectHighPassFilter")
		if not has_lim:
			errors.append("Master missing <= -0.3 dB AudioEffectLimiter")

	# Radio_Squelch: BandPass + Overdrive
	var idx_radio := AudioServer.get_bus_index(BUS_RADIO_SQUELCH)
	if idx_radio >= 0:
		var has_bpf := false
		var has_od := false
		for ei in range(AudioServer.get_bus_effect_count(idx_radio)):
			var fx := AudioServer.get_bus_effect(idx_radio, ei)
			if fx is AudioEffectBandPassFilter:
				has_bpf = true
			elif fx is AudioEffectDistortion:
				has_od = true
		if not has_bpf or not has_od:
			errors.append("Radio_Squelch missing BandPassFilter or Overdrive Distortion")

	# Combat_SFX: fast-attack AudioEffectCompressor (attack_us <= 500, ratio >= 4.0)
	var idx_combat := AudioServer.get_bus_index(BUS_COMBAT_SFX)
	var combat_comp_attack_us: float = -1.0
	var combat_comp_ratio: float = 0.0
	if idx_combat >= 0:
		var has_fast_comp := false
		for ei in range(AudioServer.get_bus_effect_count(idx_combat)):
			var fx := AudioServer.get_bus_effect(idx_combat, ei)
			if fx is AudioEffectCompressor:
				var comp := fx as AudioEffectCompressor
				combat_comp_attack_us = comp.attack_us
				combat_comp_ratio = comp.ratio
				if comp.attack_us <= 500.0 and comp.ratio >= 4.0:
					has_fast_comp = true
		if not has_fast_comp:
			errors.append("Combat_SFX missing fast-attack AudioEffectCompressor (attack_us<=500, ratio>=4)")

	# Combat_Far: 2.2 kHz LPF
	var idx_far := AudioServer.get_bus_index(BUS_COMBAT_FAR)
	if idx_far >= 0:
		var has_lpf := false
		for ei in range(AudioServer.get_bus_effect_count(idx_far)):
			var fx := AudioServer.get_bus_effect(idx_far, ei)
			if fx is AudioEffectLowPassFilter and absf((fx as AudioEffectLowPassFilter).cutoff_hz - COMBAT_FAR_LPF_CUTOFF_HZ) <= 50.0:
				has_lpf = true
		if not has_lpf:
			errors.append("Combat_Far missing 2.2 kHz AudioEffectLowPassFilter")

	return {
		"ok": errors.is_empty(),
		"errors": errors,
		"bus_count": AudioServer.bus_count,
		"combat_compressor_attack_us": combat_comp_attack_us,
		"combat_compressor_ratio": combat_comp_ratio,
	}

func _allocate_fixed_player_pools() -> void:
	if _pools_initialized:
		return
	_pools_initialized = true

	_tac_com_busy_until.resize(MAX_TAC_COM_CHANNELS)
	_tac_com_priorities.resize(MAX_TAC_COM_CHANNELS)
	for i in range(MAX_TAC_COM_CHANNELS):
		var p := AudioStreamPlayer.new()
		p.name = "TacComCh%d" % i
		p.bus = BUS_RADIO_SQUELCH
		add_child(p)
		_tac_com_players.append(p)
		_tac_com_busy_until[i] = -1.0
		_tac_com_priorities[i] = 0

	_bark_busy_until.resize(MAX_BARK_CHANNELS)
	for i in range(MAX_BARK_CHANNELS):
		var p := AudioStreamPlayer.new()
		p.name = "UnitBarkCh%d" % i
		p.bus = BUS_UNIT_BARKS
		add_child(p)
		_bark_players.append(p)
		_bark_busy_until[i] = -1.0

	_combat_busy_until.resize(MAX_COMBAT_SFX_CHANNELS)
	_combat_priorities.resize(MAX_COMBAT_SFX_CHANNELS)
	for i in range(MAX_COMBAT_SFX_CHANNELS):
		var p := AudioStreamPlayer.new()
		p.name = "CombatSfxCh%d" % i
		p.bus = BUS_COMBAT_NEAR
		add_child(p)
		_combat_players.append(p)
		_combat_busy_until[i] = -1.0
		_combat_priorities[i] = 0

	_music_player = AudioStreamPlayer.new()
	_music_player.name = "AdaptiveMusicPlayer"
	_music_player.bus = BUS_MUSIC
	add_child(_music_player)

func mount_audio_pack(pack_path: String = "") -> bool:
	var candidate := pack_path
	if candidate.is_empty():
		var res_root := ProjectSettings.globalize_path("res://")
		var pad_pck := res_root.path_join("android/build/pad_audio_pack/src/main/assets/audio_pack.pck").simplify_path()
		if FileAccess.file_exists(pad_pck):
			candidate = pad_pck
	if not candidate.is_empty() and FileAccess.file_exists(candidate):
		var ok := ProjectSettings.load_resource_pack(candidate, true)
		_audio_pack_mounted = ok
	var loaded := load_baked_streams()
	audio_pack_status_changed.emit(_audio_pack_mounted, loaded)
	return _audio_pack_mounted

func load_baked_streams() -> int:
	_streams.clear()
	_cue_durations_sec.clear()

	for cue_name in CANONICAL_CUE_IDS:
		var stream: AudioStream = null
		var studio_ogg := "res://assets_baked/audio_packs/studio/%s.ogg" % cue_name
		var wav_res := "res://assets_baked/audio_packs/%s.wav" % cue_name
		if ResourceLoader.exists(studio_ogg):
			stream = ResourceLoader.load(studio_ogg) as AudioStream
		elif ResourceLoader.exists(wav_res):
			stream = ResourceLoader.load(wav_res) as AudioStream
		if stream == null:
			stream = _build_procedural_fallback_wav(cue_name)
		if stream != null:
			_streams[cue_name] = stream
			var dur := stream.get_length()
			_cue_durations_sec[cue_name] = dur if dur > 0.0 else 0.30
	return _streams.size()

func _build_procedural_fallback_wav(cue_name: String) -> AudioStreamWAV:
	var wav := AudioStreamWAV.new()
	wav.format = AudioStreamWAV.FORMAT_16_BITS
	wav.mix_rate = DEFAULT_SAMPLE_RATE_HZ
	wav.stereo = false
	var is_loop := cue_name == "ciws_loop_100ms" or cue_name.begins_with("music_")
	wav.loop_mode = AudioStreamWAV.LOOP_FORWARD if is_loop else AudioStreamWAV.LOOP_DISABLED

	var dur_sec := 0.25
	var base_freq := 440.0
	if cue_name == "ciws_loop_100ms":
		dur_sec = 0.10
		base_freq = 150.0
	elif cue_name == "artillery_whistle_04s":
		dur_sec = 0.40
		base_freq = 1200.0
	elif cue_name == "superweapon_siren":
		dur_sec = 0.80
		base_freq = 640.0
	elif cue_name.begins_with("music_"):
		dur_sec = 1.0
		base_freq = 110.0
	elif cue_name == "ricochet_ping":
		dur_sec = 0.22
		base_freq = 2400.0
	elif cue_name == "vacuum_duck_whoosh":
		dur_sec = 0.15
		base_freq = 90.0

	var n_samples := maxi(64, int(round(dur_sec * float(DEFAULT_SAMPLE_RATE_HZ))))
	var buf := PackedByteArray()
	buf.resize(n_samples * 2)
	for i in range(n_samples):
		var t := float(i) / float(DEFAULT_SAMPLE_RATE_HZ)
		var env := 1.0 if is_loop else (1.0 - (float(i) / float(n_samples)))
		var val := sin(TAU * base_freq * t) * env * 0.65
		var s := clampi(int(round(val * 32767.0)), -32767, 32767)
		buf[i * 2] = s & 0xFF
		buf[i * 2 + 1] = (s >> 8) & 0xFF
	wav.data = buf
	if is_loop:
		wav.loop_begin = 0
		wav.loop_end = n_samples
	return wav

func set_strategic_zoom(enabled: bool) -> void:
	_is_strategic_zoom = enabled
	_update_bus_ducking()

func is_strategic_zoom() -> bool:
	return _is_strategic_zoom

func set_camera_focus_cm(x_cm: int, y_cm: int) -> void:
	_camera_focus_cm = Vector2i(x_cm, y_cm)

func set_online_pvp(enabled: bool) -> void:
	_is_online_pvp = enabled

func is_online_pvp() -> bool:
	return _is_online_pvp

func set_mute_taunts(muted: bool) -> void:
	_mute_taunts = muted

func is_mute_taunts() -> bool:
	return _mute_taunts

func set_competitive_clarity_mode(enabled: bool) -> void:
	_competitive_clarity_mode = enabled

func is_competitive_clarity_mode() -> bool:
	return _competitive_clarity_mode

func set_music_state(state_name: String, faction_id: String = "atc") -> bool:
	ensure_initialized()
	var normalized := state_name
	if normalized != "Peace" and normalized != "Tension" and normalized != "Combat":
		return false
	_music_state = normalized
	_music_faction = faction_id if not faction_id.is_empty() else "atc"

	var cue_name := "music_peace_loop"
	if normalized == "Tension":
		cue_name = "music_tension_loop"
	elif normalized == "Combat":
		cue_name = "music_combat_loop"

	var stream := _streams.get(cue_name, null) as AudioStream
	if stream == null or _music_player == null:
		return false
	if _music_player.stream != stream or not _music_player.playing:
		_music_player.stream = stream
		if _music_player.is_inside_tree():
			_music_player.play()
	return true

func update_adaptive_music_from_intensity(active_combat_events: int, superweapon_active: bool) -> String:
	var target := "Peace"
	if superweapon_active or active_combat_events >= 6:
		target = "Combat"
	elif active_combat_events >= 1:
		target = "Tension"
	if target != _music_state:
		set_music_state(target, _music_faction)
	return _music_state

## Consumes ONLY the bounded <= 128 SimAudioEvent array per tick (zero per-unit GDScript loops).
func process_sim_audio_events(
	events: Array,
	viewer_visibility_source: Variant = null,
	now_sec_override: float = -1.0
) -> Dictionary:
	ensure_initialized()
	var now := _resolve_now_sec(now_sec_override)
	var limit := mini(events.size(), MAX_SIM_AUDIO_EVENTS_PER_TICK)
	var batch_played := 0
	var batch_fow_dropped := 0
	var batch_clustered := 0
	var batch_cap_dropped := 0

	for i in range(limit):
		var item = events[i]
		if typeof(item) != TYPE_DICTIONARY:
			continue
		var ev: Dictionary = item
		var cue_id := int(ev.get("cue_id", 1))
		var bus_id := int(ev.get("bus_id", SIM_BUS_COMBAT))
		var priority := int(ev.get("priority", 64))
		var x_cm := int(ev.get("x_cm", _camera_focus_cm.x))
		var y_cm := int(ev.get("y_cm", _camera_focus_cm.y))
		var source_entity_id := int(ev.get("source_entity_id", 0))
		var is_enemy := bool(ev.get("is_enemy", false))

		var is_superweapon_global := (
			bus_id == SIM_BUS_SUPERWEAPON
			or cue_id == CUE_SUPERWEAPON_SIREN
			or priority == 255
		)
		var is_visible := _evaluate_fow_visibility(ev, x_cm, y_cm, viewer_visibility_source)

		# Strict FoW Audio Gate: drop unseen enemy/world SFX, EXCEPT global Superweapon sirens & visible impacts!
		if not is_superweapon_global and not is_visible:
			_fow_dropped_count += 1
			batch_fow_dropped += 1
			continue
		if is_enemy and not is_visible and not is_superweapon_global:
			_fow_dropped_count += 1
			batch_fow_dropped += 1
			continue

		# 1. Pre-detonation 0.15s Vacuum Duck (-10 dB on Combat_SFX & Music, 10s CD)
		if cue_id == CUE_VACUUM_DUCK or cue_id == CUE_SUPERWEAPON_DETONATION or bool(ev.get("is_pre_detonation", false)):
			trigger_vacuum_duck(now)
			if cue_id == CUE_VACUUM_DUCK:
				continue

		# 2. 100ms Lease CIWS Loops (max 2 concurrent; renews without consuming new slot)
		if cue_id == CUE_CIWS_LOOP or bool(ev.get("is_ciws", false)):
			if _handle_ciws_lease(source_entity_id, x_cm, y_cm, priority, now):
				batch_played += 1
			else:
				batch_cap_dropped += 1
			continue

		# 3. Ricochet Ping (<= 5000 bps glancing hits, 1.5s CD)
		if cue_id == CUE_RICOCHET_PING or ev.has("damage_ratio_bps"):
			var bps := int(ev.get("damage_ratio_bps", RICOCHET_MAX_BPS))
			if cue_id == CUE_RICOCHET_PING or bps <= RICOCHET_MAX_BPS:
				if trigger_ricochet_ping(bps, x_cm, y_cm, is_visible, now):
					batch_played += 1
				continue

		# 4. 0.4s Aggregated Artillery Whistle (max 1 per 16x16 chunk inside Visual)
		if cue_id == CUE_ARTILLERY_WHISTLE or bool(ev.get("is_artillery_whistle", false)):
			if _handle_artillery_whistle(x_cm, y_cm, priority, now):
				batch_played += 1
			else:
				batch_clustered += 1
			continue

		# 5. Sub-Commander Taunt Rationing
		if cue_id == CUE_SUB_CMDR_TAUNT or ev.has("taunt_trigger"):
			var cmdr_id := str(ev.get("sub_commander_id", SUB_COMMANDERS[0]))
			var trig := str(ev.get("taunt_trigger", "Intro"))
			if trigger_sub_commander_taunt(cmdr_id, trig, now):
				batch_played += 1
			continue

		# 6. Unit Barks (2ch cap, 3.5s CD)
		if bus_id == SIM_BUS_BARK or (cue_id >= CUE_UNIT_BARK and cue_id < CUE_SUB_CMDR_TAUNT):
			if play_unit_bark("unit_bark_confirm", now):
				batch_played += 1
			else:
				batch_cap_dropped += 1
			continue

		# 7. Superweapon Siren & TAC-COM Alerts (4ch cap, Radio_Squelch / TAC_COM)
		if is_superweapon_global or bus_id == SIM_BUS_TAC_COM or cue_id >= CUE_TAC_COM_BASE:
			var tac_cue := "superweapon_siren" if (bus_id == SIM_BUS_SUPERWEAPON or cue_id == CUE_SUPERWEAPON_SIREN or cue_id == CUE_SUPERWEAPON_DETONATION) else "tac_com_squelch_chime"
			var target_bus := BUS_TAC_COM if tac_cue == "superweapon_siren" else BUS_RADIO_SQUELCH
			if _play_tac_com_cue(tac_cue, target_bus, priority, now):
				batch_played += 1
			else:
				batch_cap_dropped += 1
			continue

		# 8. Standard Combat SFX with Acoustic Cluster Aggregation (16x16 chunk / 60ms)
		var cue_name := _resolve_combat_cue_name(cue_id, x_cm, y_cm)
		var chunk := _world_cm_to_chunk(x_cm, y_cm)
		var cluster_key := "%d:%d:%s" % [chunk.x, chunk.y, cue_name]
		var prev_entry = _cluster_last_trigger.get(cluster_key, null)
		if prev_entry != null:
			var prev_dict: Dictionary = prev_entry
			if (now - float(prev_dict.get("time", -10.0))) < ACOUSTIC_CLUSTER_WINDOW_SEC:
				prev_dict["count"] = int(prev_dict.get("count", 1)) + 1
				_cluster_last_trigger[cluster_key] = prev_dict
				_clustered_coalesced_count += 1
				batch_clustered += 1
				continue

		_cluster_last_trigger[cluster_key] = {"time": now, "count": 1}
		if _play_combat_cue(cue_name, x_cm, y_cm, priority, now, false):
			batch_played += 1
		else:
			batch_cap_dropped += 1

	_expire_ciws_leases()
	_update_bus_ducking()
	_sample_peak_channels()

	return {
		"processed": limit,
		"played": batch_played,
		"fow_dropped": batch_fow_dropped,
		"clustered": batch_clustered,
		"cap_dropped": batch_cap_dropped,
	}

func play_unit_bark(cue_name: String = "unit_bark_confirm", now_sec_override: float = -1.0) -> bool:
	ensure_initialized()
	var now := _resolve_now_sec(now_sec_override)
	if (now - _last_bark_sec) < BARK_COOLDOWN_SEC:
		return false

	var slot := _find_free_slot(_bark_players, _bark_busy_until, now)
	if slot < 0:
		_dropped_by_cap_count += 1
		return false

	var stream := _streams.get(cue_name, _streams.get("unit_bark_confirm", null)) as AudioStream
	if stream == null:
		return false

	var dur := float(_cue_durations_sec.get(cue_name, 0.25))
	var p := _bark_players[slot]
	if p.playing:
		p.stop()
	p.bus = BUS_UNIT_BARKS
	p.stream = stream
	p.pitch_scale = 1.0
	p.volume_db = 0.0
	_bark_busy_until[slot] = now + dur
	if p.is_inside_tree():
		p.play()
	_last_bark_sec = now
	_played_count += 1
	_sample_peak_channels()
	return true

func trigger_ricochet_ping(
	damage_ratio_bps: int,
	x_cm: int = 0,
	y_cm: int = 0,
	is_visible: bool = true,
	now_sec_override: float = -1.0
) -> bool:
	ensure_initialized()
	var now := _resolve_now_sec(now_sec_override)
	if not is_visible:
		_fow_dropped_count += 1
		return false
	if damage_ratio_bps > RICOCHET_MAX_BPS:
		_ricochet_rejected_bps_count += 1
		return false
	if (now - _last_ricochet_sec) < RICOCHET_COOLDOWN_SEC:
		_ricochet_cooldown_dropped_count += 1
		return false

	if _play_combat_cue("ricochet_ping", x_cm, y_cm, 96, now, false):
		_last_ricochet_sec = now
		_ricochet_played_count += 1
		return true
	return false

func trigger_vacuum_duck(now_sec_override: float = -1.0) -> bool:
	ensure_initialized()
	var now := _resolve_now_sec(now_sec_override)
	if (now - _last_vacuum_duck_sec) < VACUUM_DUCK_COOLDOWN_SEC:
		_vacuum_duck_cooldown_dropped_count += 1
		return false

	_last_vacuum_duck_sec = now
	_vacuum_duck_until_sec = now + VACUUM_DUCK_DURATION_SEC
	_vacuum_duck_count += 1
	_update_bus_ducking()
	_play_combat_cue("vacuum_duck_whoosh", _camera_focus_cm.x, _camera_focus_cm.y, 240, now, false)
	return true

func trigger_sub_commander_taunt(
	sub_commander_id: String,
	trigger_name: String,
	now_sec_override: float = -1.0
) -> bool:
	ensure_initialized()
	var now := _resolve_now_sec(now_sec_override)

	if _competitive_clarity_mode or _mute_taunts:
		_taunt_muted_dropped_count += 1
		return false

	if not OFFLINE_TAUNT_TRIGGERS.has(trigger_name):
		_taunt_rationed_dropped_count += 1
		return false

	if _is_online_pvp and not ONLINE_PVP_TAUNT_TRIGGERS.has(trigger_name):
		_taunt_rationed_dropped_count += 1
		return false

	var cmdr_key := sub_commander_id if SUB_COMMANDERS.has(sub_commander_id) else SUB_COMMANDERS[0]
	var last_t := float(_taunt_last_sec_by_cmdr.get(cmdr_key, -1000.0))
	if (now - last_t) < TAUNT_COOLDOWN_SEC:
		_taunt_cooldown_dropped_count += 1
		return false

	if _play_tac_com_cue("sub_commander_taunt_chime", BUS_RADIO_SQUELCH, 190, now):
		_taunt_last_sec_by_cmdr[cmdr_key] = now
		_taunt_played_count += 1
		return true
	return false

func _handle_ciws_lease(
	source_entity_id: int,
	x_cm: int,
	y_cm: int,
	priority: int,
	now: float
) -> bool:
	_expire_ciws_leases()
	var chunk := _world_cm_to_chunk(x_cm, y_cm)
	var lease_key := source_entity_id if source_entity_id != 0 else ((chunk.x * 1024 + chunk.y) | 0x40000000)

	if _ciws_leases.has(lease_key):
		var rec: Dictionary = _ciws_leases[lease_key]
		rec["expires_at"] = now + CIWS_LEASE_DURATION_SEC
		var pidx := int(rec.get("player_idx", -1))
		if pidx >= 0 and pidx < _combat_busy_until.size():
			_combat_busy_until[pidx] = now + CIWS_LEASE_DURATION_SEC
		_ciws_leases[lease_key] = rec
		_ciws_renewed_count += 1
		return true

	if _ciws_leases.size() >= MAX_CIWS_LEASES:
		_ciws_cap_dropped_count += 1
		_dropped_by_cap_count += 1
		return false

	var slot := _find_free_slot(_combat_players, _combat_busy_until, now)
	if slot < 0:
		_dropped_by_cap_count += 1
		return false

	var stream := _streams.get("ciws_loop_100ms", null) as AudioStream
	if stream == null:
		return false

	var route_bus := _choose_combat_bus(x_cm, y_cm)
	var p := _combat_players[slot]
	if p.playing:
		p.stop()
	p.bus = route_bus
	p.stream = stream
	p.pitch_scale = _next_combat_pitch()
	p.volume_db = 0.0
	_combat_busy_until[slot] = now + CIWS_LEASE_DURATION_SEC
	_combat_priorities[slot] = priority
	if p.is_inside_tree():
		p.play()

	_ciws_leases[lease_key] = {
		"player_idx": slot,
		"expires_at": now + CIWS_LEASE_DURATION_SEC,
		"x_cm": x_cm,
		"y_cm": y_cm,
	}
	_played_count += 1
	_sample_peak_channels()
	return true

func _expire_ciws_leases() -> void:
	if _ciws_leases.is_empty():
		return
	var expired_keys: Array = []
	for k in _ciws_leases.keys():
		var rec: Dictionary = _ciws_leases[k]
		if _clock_sec >= float(rec.get("expires_at", 0.0)):
			expired_keys.append(k)

	for k in expired_keys:
		var rec: Dictionary = _ciws_leases[k]
		_ciws_leases.erase(k)
		var pidx := int(rec.get("player_idx", -1))
		if pidx >= 0 and pidx < _combat_players.size():
			var p := _combat_players[pidx]
			if p.playing:
				p.stop()
			_combat_busy_until[pidx] = -1.0
			_combat_priorities[pidx] = 0
		# Automatically trigger ciws_spindown_tail when a lease expires without renewal.
		var x_cm := int(rec.get("x_cm", _camera_focus_cm.x))
		var y_cm := int(rec.get("y_cm", _camera_focus_cm.y))
		_ciws_spindown_count += 1
		_play_combat_cue("ciws_spindown_tail", x_cm, y_cm, 80, _clock_sec, false)

func _handle_artillery_whistle(x_cm: int, y_cm: int, priority: int, now: float) -> bool:
	var chunk := _world_cm_to_chunk(x_cm, y_cm)
	var chunk_key := "%d:%d" % [chunk.x, chunk.y]
	var last_t := float(_artillery_chunk_last_sec.get(chunk_key, -100.0))
	if (now - last_t) < ARTILLERY_WHISTLE_WINDOW_SEC:
		_artillery_whistle_coalesced_count += 1
		_clustered_coalesced_count += 1
		return false

	if _play_combat_cue("artillery_whistle_04s", x_cm, y_cm, priority, now, false):
		_artillery_chunk_last_sec[chunk_key] = now
		_artillery_whistle_played_count += 1
		return true
	return false

func _play_tac_com_cue(cue_name: String, bus_name: StringName, priority: int, now: float) -> bool:
	var slot := _find_free_slot(_tac_com_players, _tac_com_busy_until, now)
	if slot < 0 and priority >= 255:
		# Critical Superweapon siren may steal lowest-priority slot without exceeding 4ch cap.
		var best_steal := -1
		var lowest_prio := 255
		for i in range(_tac_com_players.size()):
			if _tac_com_priorities[i] < lowest_prio:
				lowest_prio = _tac_com_priorities[i]
				best_steal = i
		slot = best_steal
	if slot < 0:
		_dropped_by_cap_count += 1
		return false

	var stream := _streams.get(cue_name, _streams.get("tac_com_squelch_chime", null)) as AudioStream
	if stream == null:
		return false

	var dur := float(_cue_durations_sec.get(cue_name, 0.30))
	var p := _tac_com_players[slot]
	if p.playing:
		p.stop()
	p.bus = bus_name
	p.stream = stream
	p.pitch_scale = 1.0
	p.volume_db = 0.0
	_tac_com_busy_until[slot] = now + dur
	_tac_com_priorities[slot] = priority
	if p.is_inside_tree():
		p.play()
	_played_count += 1
	_update_bus_ducking()
	_sample_peak_channels()
	return true

func _play_combat_cue(
	cue_name: String,
	x_cm: int,
	y_cm: int,
	priority: int,
	now: float,
	force_far: bool
) -> bool:
	var slot := _find_free_slot(_combat_players, _combat_busy_until, now)
	if slot < 0:
		_dropped_by_cap_count += 1
		return false

	var stream := _streams.get(cue_name, _streams.get("autocannon_burst", null)) as AudioStream
	if stream == null:
		return false

	var dur := float(_cue_durations_sec.get(cue_name, 0.30))
	var bus := BUS_COMBAT_FAR if force_far else _choose_combat_bus(x_cm, y_cm)
	if _is_strategic_zoom:
		_command_room_routed_count += 1

	var p := _combat_players[slot]
	if p.playing:
		p.stop()
	p.bus = bus
	p.stream = stream
	p.pitch_scale = _next_combat_pitch()
	p.volume_db = 0.0
	_combat_busy_until[slot] = now + dur
	_combat_priorities[slot] = priority
	if p.is_inside_tree():
		p.play()
	_played_count += 1
	_sample_peak_channels()
	return true

func _choose_combat_bus(x_cm: int, y_cm: int) -> StringName:
	if _is_strategic_zoom:
		return BUS_COMBAT_FAR
	var dx := x_cm - _camera_focus_cm.x
	var dy := y_cm - _camera_focus_cm.y
	if (dx * dx + dy * dy) > (NEAR_FAR_THRESHOLD_CM * NEAR_FAR_THRESHOLD_CM):
		return BUS_COMBAT_FAR
	return BUS_COMBAT_NEAR

func _resolve_combat_cue_name(cue_id: int, x_cm: int, y_cm: int) -> String:
	match cue_id:
		CUE_AUTOCANNON:
			return "autocannon_burst"
		CUE_TANK_CANNON:
			return "tank_cannon_fire"
		CUE_HELION_BEAM:
			return "helion_beam_pulse"
		CUE_ARC_RAIL:
			return "arc_rail_zap"
		CUE_ARTILLERY_WHISTLE:
			return "artillery_whistle_04s"
		CUE_EXPLOSION_NEAR:
			return "explosion_near"
		CUE_EXPLOSION_FAR:
			return "explosion_far"
		CUE_CIWS_LOOP:
			return "ciws_loop_100ms"
		CUE_CIWS_SPINDOWN:
			return "ciws_spindown_tail"
		CUE_RICOCHET_PING:
			return "ricochet_ping"
		CUE_EMP_SHOCKWAVE:
			return "emp_shockwave"
		_:
			if cue_id >= CUE_GENERAL_POWER_BASE and cue_id < CUE_SUPERWEAPON_SIREN:
				return "helion_beam_pulse"
			if _choose_combat_bus(x_cm, y_cm) == BUS_COMBAT_FAR:
				return "explosion_far"
			return "autocannon_burst"

func _evaluate_fow_visibility(
	ev: Dictionary,
	x_cm: int,
	y_cm: int,
	viewer_visibility_source: Variant
) -> bool:
	if ev.has("is_visible"):
		return bool(ev["is_visible"])
	if viewer_visibility_source == null:
		return true
	if typeof(viewer_visibility_source) == TYPE_CALLABLE:
		var fn: Callable = viewer_visibility_source
		return bool(fn.call(x_cm, y_cm))
	if typeof(viewer_visibility_source) == TYPE_OBJECT:
		var obj := viewer_visibility_source as Object
		if obj != null and obj.has_method("is_world_cm_visible_to_viewer"):
			return bool(obj.call("is_world_cm_visible_to_viewer", x_cm, y_cm))
	return true

func _update_bus_ducking() -> void:
	var vacuum_active := _clock_sec < _vacuum_duck_until_sec
	var tac_active := _count_active(_tac_com_players, _tac_com_busy_until) > 0

	var combat_db := COMMAND_ROOM_COMBAT_ATTEN_DB if _is_strategic_zoom else 0.0
	var music_db := MUSIC_BASE_DB

	if tac_active:
		combat_db = minf(combat_db, TAC_COM_DUCK_DB)
		music_db += TAC_COM_DUCK_DB

	if vacuum_active:
		combat_db = minf(combat_db, VACUUM_DUCK_DB)
		music_db = minf(music_db, MUSIC_BASE_DB + VACUUM_DUCK_DB)

	var idx_combat := AudioServer.get_bus_index(BUS_COMBAT_SFX)
	if idx_combat >= 0:
		AudioServer.set_bus_volume_db(idx_combat, combat_db)

	var idx_music := AudioServer.get_bus_index(BUS_MUSIC)
	if idx_music >= 0:
		AudioServer.set_bus_volume_db(idx_music, music_db)

func _find_free_slot(
	players: Array[AudioStreamPlayer],
	busy_until: PackedFloat64Array,
	now: float
) -> int:
	for i in range(players.size()):
		if now >= busy_until[i] and not players[i].playing:
			return i
	for i in range(players.size()):
		if now >= busy_until[i]:
			return i
	return -1

func _count_active(players: Array[AudioStreamPlayer], busy_until: PackedFloat64Array) -> int:
	var count := 0
	for i in range(players.size()):
		if _clock_sec < busy_until[i] or players[i].playing:
			count += 1
	return count

func _sample_peak_channels() -> void:
	var a_tac := _count_active(_tac_com_players, _tac_com_busy_until)
	var a_bark := _count_active(_bark_players, _bark_busy_until)
	var a_sfx := _count_active(_combat_players, _combat_busy_until)
	var total := a_tac + a_bark + a_sfx
	_peak_active_tac_com = maxi(_peak_active_tac_com, a_tac)
	_peak_active_barks = maxi(_peak_active_barks, a_bark)
	_peak_active_combat_sfx = maxi(_peak_active_combat_sfx, a_sfx)
	_peak_total_active_protected_channels = maxi(_peak_total_active_protected_channels, total)

func _world_cm_to_chunk(x_cm: int, y_cm: int) -> Vector2i:
	return Vector2i(
		floori(float(x_cm) / float(ACOUSTIC_CLUSTER_TILE_SIZE_CM)),
		floori(float(y_cm) / float(ACOUSTIC_CLUSTER_TILE_SIZE_CM))
	)

func _resolve_now_sec(now_sec_override: float) -> float:
	if now_sec_override >= 0.0:
		if now_sec_override > _clock_sec:
			_clock_sec = now_sec_override
		return now_sec_override
	return _clock_sec

func _next_combat_pitch() -> float:
	_pitch_rng_state = ((_pitch_rng_state * 1103515245) + 12345) & 0x7FFFFFFF
	var u := float(_pitch_rng_state % 10001) / 10000.0
	return lerpf(COMBAT_PITCH_MIN, COMBAT_PITCH_MAX, u)

func reset_telemetry_and_pools() -> void:
	ensure_initialized()
	for i in range(_tac_com_players.size()):
		_tac_com_players[i].stop()
		_tac_com_busy_until[i] = -1.0
		_tac_com_priorities[i] = 0
	for i in range(_bark_players.size()):
		_bark_players[i].stop()
		_bark_busy_until[i] = -1.0
	for i in range(_combat_players.size()):
		_combat_players[i].stop()
		_combat_busy_until[i] = -1.0
		_combat_priorities[i] = 0
	_ciws_leases.clear()
	_cluster_last_trigger.clear()
	_artillery_chunk_last_sec.clear()
	_taunt_last_sec_by_cmdr.clear()
	_last_polled_sim_tick = -1
	_last_bark_sec = -100.0
	_last_ricochet_sec = -100.0
	_last_vacuum_duck_sec = -100.0
	_vacuum_duck_until_sec = -1.0
	_peak_active_tac_com = 0
	_peak_active_barks = 0
	_peak_active_combat_sfx = 0
	_peak_total_active_protected_channels = 0
	_played_count = 0
	_fow_dropped_count = 0
	_clustered_coalesced_count = 0
	_dropped_by_cap_count = 0
	_command_room_routed_count = 0
	_ciws_renewed_count = 0
	_ciws_cap_dropped_count = 0
	_ciws_spindown_count = 0
	_ricochet_played_count = 0
	_ricochet_rejected_bps_count = 0
	_ricochet_cooldown_dropped_count = 0
	_artillery_whistle_played_count = 0
	_artillery_whistle_coalesced_count = 0
	_vacuum_duck_count = 0
	_vacuum_duck_cooldown_dropped_count = 0
	_taunt_played_count = 0
	_taunt_rationed_dropped_count = 0
	_taunt_cooldown_dropped_count = 0
	_taunt_muted_dropped_count = 0
	_update_bus_ducking()

func get_mixer_telemetry() -> Dictionary:
	var a_tac := _count_active(_tac_com_players, _tac_com_busy_until)
	var a_bark := _count_active(_bark_players, _bark_busy_until)
	var a_sfx := _count_active(_combat_players, _combat_busy_until)
	var idx_combat := AudioServer.get_bus_index(BUS_COMBAT_SFX)
	var idx_music := AudioServer.get_bus_index(BUS_MUSIC)
	var combat_db := AudioServer.get_bus_volume_db(idx_combat) if idx_combat >= 0 else 0.0
	var music_db := AudioServer.get_bus_volume_db(idx_music) if idx_music >= 0 else 0.0
	return {
		"active_tac_com": a_tac,
		"active_barks": a_bark,
		"active_combat_sfx": a_sfx,
		"total_active_protected_channels": a_tac + a_bark + a_sfx,
		"pool_tac_com_cap": _tac_com_players.size(),
		"pool_bark_cap": _bark_players.size(),
		"pool_combat_sfx_cap": _combat_players.size(),
		"pool_total_cap": _tac_com_players.size() + _bark_players.size() + _combat_players.size(),
		"peak_active_tac_com": _peak_active_tac_com,
		"peak_active_barks": _peak_active_barks,
		"peak_active_combat_sfx": _peak_active_combat_sfx,
		"peak_total_active_protected_channels": _peak_total_active_protected_channels,
		"played_count": _played_count,
		"fow_dropped_count": _fow_dropped_count,
		"clustered_coalesced_count": _clustered_coalesced_count,
		"dropped_by_cap_count": _dropped_by_cap_count,
		"command_room_mix_active": _is_strategic_zoom,
		"command_room_routed_count": _command_room_routed_count,
		"active_ciws_leases": _ciws_leases.size(),
		"ciws_renewed_count": _ciws_renewed_count,
		"ciws_cap_dropped_count": _ciws_cap_dropped_count,
		"ciws_spindown_count": _ciws_spindown_count,
		"ricochet_played_count": _ricochet_played_count,
		"ricochet_rejected_bps_count": _ricochet_rejected_bps_count,
		"ricochet_cooldown_dropped_count": _ricochet_cooldown_dropped_count,
		"artillery_whistle_played_count": _artillery_whistle_played_count,
		"artillery_whistle_coalesced_count": _artillery_whistle_coalesced_count,
		"vacuum_duck_active": _clock_sec < _vacuum_duck_until_sec,
		"vacuum_duck_count": _vacuum_duck_count,
		"vacuum_duck_cooldown_dropped_count": _vacuum_duck_cooldown_dropped_count,
		"combat_sfx_bus_db": combat_db,
		"music_bus_db": music_db,
		"taunt_played_count": _taunt_played_count,
		"taunt_rationed_dropped_count": _taunt_rationed_dropped_count,
		"taunt_cooldown_dropped_count": _taunt_cooldown_dropped_count,
		"taunt_muted_dropped_count": _taunt_muted_dropped_count,
		"music_state": _music_state,
		"music_faction": _music_faction,
		"music_playing": _music_player != null and _music_player.playing,
		"loaded_stream_count": _streams.size(),
		"audio_pack_mounted": _audio_pack_mounted,
		"bus_topology_ok": _bus_layout_verified,
		"is_online_pvp": _is_online_pvp,
		"mute_taunts": _mute_taunts,
		"competitive_clarity_mode": _competitive_clarity_mode,
		"clock_sec": _clock_sec,
	}
