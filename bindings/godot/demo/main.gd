# Left stick: footsteps (pace follows the stick, the lightbar follows its direction).
# R2: adaptive weapon trigger; pulling through the break fires a gunshot.
# Cross: next surface. Circle: stop all haptics.
extends Control

const SURFACES := ["concrete", "wood", "metal", "grass", "gravel", "sand", "snow", "water", "mud", "ice", "glass", "leaves", "dry soil"]

@onready var hub: DualSenseHub = $Hub
@onready var label: Label = $Label

var pad: DualSense
var surface := DualSense.SURFACE_CONCRETE
var foot := DualSense.FOOT_LEFT
var step_timer := 0.0
var trigger_armed := true
var last_buttons := 0


func _ready() -> void:
	hub.controller_connected.connect(_on_connected)
	hub.controller_reconnected.connect(_on_connected)
	hub.controller_disconnected.connect(func(_p): label.text = "Controller disconnected")
	hub.open_failed.connect(func(message): label.text = "Could not open: " + message)


func _on_connected(new_pad: DualSense) -> void:
	pad = new_pad
	# Output survives reconnection, but set it again so a fresh handle starts in a known state.
	pad.set_trigger(DualSense.TRIGGER_RIGHT, {"mode": "weapon", "start": 4, "end": 6, "strength": 6})
	pad.set_player_number(1)


func _process(delta: float) -> void:
	if pad == null or not pad.is_connected():
		return

	var stick := pad.get_left_stick()
	var pace := stick.length()
	if pace > 0.2:
		step_timer -= delta
		if step_timer <= 0.0:
			pad.play_effect("footstep", PackedFloat32Array([surface, foot, remap(pace, 0.2, 1.0, 0.4, 1.0)]))
			foot = DualSense.FOOT_RIGHT if foot == DualSense.FOOT_LEFT else DualSense.FOOT_LEFT
			step_timer = lerpf(0.55, 0.28, pace)
		pad.set_lightbar(Color.from_hsv(fposmod(stick.angle() / TAU, 1.0), 1.0, 1.0))
	else:
		step_timer = 0.0
		pad.set_lightbar(Color(0.1, 0.1, 0.4))

	# The weapon effect breaks around 60% travel; fire once per pull.
	var r2 := pad.get_r2()
	if trigger_armed and r2 > 0.75:
		trigger_armed = false
		pad.play_effect("gunshot", PackedFloat32Array([DualSense.GUN_RIFLE]))
	elif r2 < 0.3:
		trigger_armed = true

	var buttons := pad.get_buttons()
	var pressed := buttons & ~last_buttons
	last_buttons = buttons
	if pressed & DualSense.BUTTON_CROSS:
		surface = (surface + 1) % SURFACES.size()
	if pressed & DualSense.BUTTON_CIRCLE:
		pad.stop_all_haptics()

	label.text = "%s over %s, haptics via %s\nstick %s  R2 %.2f  surface: %s (Cross to change)" % [
		pad.get_model(),
		"Bluetooth" if pad.get_transport() == DualSense.TRANSPORT_BLUETOOTH else "USB",
		pad.get_haptics_path(),
		stick.snappedf(0.01),
		r2,
		SURFACES[surface],
	]
