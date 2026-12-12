# Runs without a controller: it never opens one and never starts a DualSenseHub.
extends SceneTree

var failures := 0
var checks := 0


func check(ok: bool, what: String) -> void:
	checks += 1
	if ok:
		print("  ok    ", what)
	else:
		failures += 1
		print("  FAIL  ", what)


func peak(frames: PackedVector2Array) -> Vector2:
	var p := Vector2.ZERO
	for f in frames:
		p.x = maxf(p.x, absf(f.x))
		p.y = maxf(p.y, absf(f.y))
	return p


func rms(frames: PackedVector2Array) -> Vector2:
	var s := Vector2.ZERO
	for f in frames:
		s += Vector2(f.x * f.x, f.y * f.y)
	return Vector2(sqrt(s.x / maxf(frames.size(), 1)), sqrt(s.y / maxf(frames.size(), 1)))


func _init() -> void:
	print("(ERROR lines below are expected: they come from the negative tests)")
	test_classes()
	test_constants()
	test_triggers()
	test_effects()
	test_footsteps()
	test_ducking()
	test_tone_and_pcm()
	test_spatial()
	test_hub_idle()
	print("%d checks, %d failed" % [checks, failures])
	quit(1 if failures > 0 else 0)


func test_classes() -> void:
	print("classes")
	for c in ["DualSense", "DualSenseHaptics", "DualSenseVoice", "DualSenseHub", "DualSenseOfflineEngine"]:
		check(ClassDB.class_exists(c), "%s is registered" % c)
	check(ClassDB.is_parent_class("DualSenseHub", "Node"), "DualSenseHub is a Node")
	check(ClassDB.is_parent_class("DualSense", "RefCounted"), "DualSense is a RefCounted")
	for s in ["controller_connected", "controller_reconnected", "controller_disconnected", "open_failed"]:
		check(ClassDB.class_has_signal("DualSenseHub", s), "signal %s" % s)
	for m in ["is_connected", "get_left_stick", "get_r2", "set_trigger", "play_effect", "with_ducking", "play_effect_at", "play_wav", "play_pcm", "set_haptics_gain"]:
		check(ClassDB.class_has_method("DualSense", m), "DualSense.%s" % m)


func test_constants() -> void:
	print("constants")
	check(ClassDB.class_get_integer_constant("DualSense", "BUTTON_CROSS") == 2, "BUTTON_CROSS is bit 1")
	check(ClassDB.class_get_integer_constant("DualSense", "BUTTON_R2") == 128, "BUTTON_R2 is bit 7")
	check(ClassDB.class_get_integer_constant("DualSense", "TRIGGER_RIGHT") == 1, "TRIGGER_RIGHT")
	check(ClassDB.class_get_integer_constant("DualSense", "FOOT_RIGHT") == 1, "FOOT_RIGHT")
	var seen := {}
	var distinct := true
	for c in ClassDB.class_get_integer_constant_list("DualSense", true):
		if c.begins_with("BUTTON_"):
			var v := ClassDB.class_get_integer_constant("DualSense", c)
			if seen.has(v) or v & (v - 1) != 0:
				distinct = false
			seen[v] = true
	check(seen.size() == 23 and distinct, "23 distinct single-bit button masks")


func test_triggers() -> void:
	print("triggers")
	var weapon := {"mode": "weapon", "start": 4, "end": 6, "strength": 6}
	check(DualSense.trigger_error(weapon) == "", "weapon is valid")
	var block := DualSense.encode_trigger(weapon)
	check(block.size() == 11 and block[0] == 0x25, "weapon encodes to an 11-byte block with mode 0x25")
	check(DualSense.trigger_error({"mode": "off"}) == "", "off is valid")
	check(DualSense.trigger_error({"mode": "pistol"}) == "", "pistol preset is valid")
	check(DualSense.trigger_error({"mode": "automatic", "rpm": 900}) == "", "automatic preset with rpm")
	check(DualSense.trigger_error({"mode": "multi_feedback", "strengths": [0, 1, 2, 3, 4, 5, 6, 7, 8, 8]}) == "", "multi_feedback")
	check(DualSense.trigger_error({"mode": "raw", "bytes": PackedByteArray([5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])}) == "", "raw")
	var bad := {
		"missing mode": {"start": 4},
		"unknown mode": {"mode": "laser"},
		"missing key": {"mode": "weapon", "start": 4, "end": 6},
		"unknown key": {"mode": "weapon", "start": 4, "end": 6, "strength": 6, "power": 1},
		"out of range": {"mode": "weapon", "start": 1, "end": 6, "strength": 6},
		"break before start": {"mode": "weapon", "start": 6, "end": 4, "strength": 6},
		"negative": {"mode": "feedback", "start": -1, "strength": 3},
		"fractional": {"mode": "feedback", "start": 1.5, "strength": 3},
		"wrong type": {"mode": "feedback", "start": "x", "strength": 3},
		"short array": {"mode": "multi_feedback", "strengths": [1, 2]},
		"mode not a string": {"mode": 5},
	}
	for name in bad:
		var msg := DualSense.trigger_error(bad[name])
		check(msg != "", "rejects %s: %s" % [name, msg])
	check(DualSense.encode_trigger({"mode": "weapon"}).is_empty(), "encode_trigger of an invalid effect is empty")


func test_effects() -> void:
	print("effects through the offline engine")
	var names := DualSense.effect_names()
	check(names.size() == 18, "18 library effects")
	for name in names:
		var eng := DualSenseOfflineEngine.new()
		var voice := eng.play_effect(name)
		check(voice != null, "%s starts" % name)
		if voice == null:
			continue
		var continuous := DualSense.effect_is_continuous(name)
		var frames := eng.render_until_idle(8.0, 3000)
		var p := peak(frames)
		check(maxf(p.x, p.y) > 0.01, "%s renders signal (peak %.2f)" % [name, maxf(p.x, p.y)])
		if continuous:
			check(voice.is_playing() and frames.size() == 24000, "%s plays until stopped" % name)
			voice.stop(0.05)
			eng.render_until_idle(1.0, 3000)
			check(not voice.is_playing(), "%s stops with a fade" % name)
		else:
			check(not voice.is_playing() and frames.size() < 24000, "%s finishes (%.2f s)" % [name, frames.size() / 3000.0])
	var eng := DualSenseOfflineEngine.new()
	check(eng.play_effect("no_such_effect") == null, "unknown effect returns null")
	eng.set_gain(0.0)
	eng.play_effect("explosion")
	check(maxf(peak(eng.render(0.5, 3000)).x, 0.0) == 0.0, "master gain 0 silences the mix")


func test_footsteps() -> void:
	print("footsteps")
	var surfaces := [DualSense.SURFACE_ICE, DualSense.SURFACE_GLASS, DualSense.SURFACE_LEAVES, DualSense.SURFACE_DRY_SOIL]
	check(surfaces == [9, 10, 11, 12], "new surfaces follow mud")
	for surface in surfaces:
		var step := DualSenseOfflineEngine.new()
		step.play_effect("footstep", PackedFloat32Array([surface]))
		check(peak(step.render_until_idle(1.0)).x > 0.01, "surface %d makes contact" % surface)
	var level := {}
	for foot in [DualSense.FOOT_LEFT, DualSense.FOOT_RIGHT]:
		var eng := DualSenseOfflineEngine.new()
		eng.play_effect("footstep", PackedFloat32Array([DualSense.SURFACE_GRAVEL, foot, 1.0]))
		level[foot] = rms(eng.render_until_idle(2.0, 3000))
	check(level[DualSense.FOOT_RIGHT].y > level[DualSense.FOOT_RIGHT].x, "right footstep is louder on the right (%s)" % level[DualSense.FOOT_RIGHT])
	check(level[DualSense.FOOT_LEFT].x > level[DualSense.FOOT_LEFT].y, "left footstep is louder on the left (%s)" % level[DualSense.FOOT_LEFT])
	var light := DualSenseOfflineEngine.new()
	light.play_effect("footstep", PackedFloat32Array([0, 1, 0.1]))
	var heavy := DualSenseOfflineEngine.new()
	heavy.play_effect("footstep", PackedFloat32Array([0, 1, 1.0]))
	check(rms(heavy.render_until_idle(2.0)).y > rms(light.render_until_idle(2.0)).y, "weight scales footstep strength")


func test_ducking() -> void:
	var eng := DualSenseOfflineEngine.new()
	eng.play_pcm(PackedVector2Array([Vector2(0.5, 0)]), 3000, true)
	var kick := eng.play_pcm(PackedVector2Array([Vector2(0, 0.25)]), 3000)
	kick.set_priority(1)
	kick.set_ducking(0.5, 0.0, 0.0)
	var frames := eng.render(0.01, 3000)
	check(frames[0] == Vector2(0.25, 0.25) and frames[1] == Vector2(0.5, 0), "kick ducks the bed and releases it")
	var kicks := eng.with_ducking(1, 0.5, 0.0, 0.0)
	kicks.play_pcm(PackedVector2Array([Vector2(0, 0.25)]), 3000)
	frames = eng.render(0.01, 3000)
	check(frames[0] == Vector2(0.25, 0.25) and frames[1] == Vector2(0.5, 0), "duck from the first frame")


func test_tone_and_pcm() -> void:
	print("tone and pcm")
	var eng := DualSenseOfflineEngine.new()
	var v := eng.play_tone(60.0, 0.2, 0.8, -1.0)
	check(v != null, "play_tone returns a voice")
	var frames := eng.render_until_idle(1.0, 3000)
	check(absf(frames.size() - 600) <= 32, "0.2 s tone renders ~600 frames at 3 kHz (%d)" % frames.size())
	check(peak(frames).x > 0.5 and peak(frames).y < 0.01, "pan -1 plays on the left only")
	check(eng.play_tone(-5.0, 1.0) == null, "bad tone arguments return null")
	var pcm := PackedVector2Array()
	for i in 300:
		pcm.append(Vector2(sin(i * 0.2), 0.0))
	var eng2 := DualSenseOfflineEngine.new()
	check(eng2.play_pcm(pcm, 3000) != null, "play_pcm returns a voice")
	var out := eng2.render_until_idle(1.0, 3000)
	check(out.size() >= 290 and out.size() <= 320 and peak(out).x > 0.5 and peak(out).y == 0.0, "pcm plays back on the left channel")
	check(eng2.play_pcm(PackedVector2Array(), 3000) == null, "empty pcm returns null")
	check(eng2.play_wav(PackedByteArray([1, 2, 3])) == null, "garbage WAV returns null")


func test_spatial() -> void:
	print("spatial")
	var listener := Transform3D.IDENTITY
	var eng := DualSenseOfflineEngine.new()
	var v := eng.play_effect("explosion")
	v.set_position(Vector3(20, 0, 0), listener, 5.0, 80.0)
	var right := rms(eng.render(1.0, 3000))
	check(right.y > right.x * 3.0, "source on the right is felt on the right (%s)" % right)
	var eng2 := DualSenseOfflineEngine.new()
	var v2 := eng2.play_effect("explosion")
	v2.set_position(Vector3(200, 0, 0), listener, 5.0, 80.0)
	check(maxf(peak(eng2.render(1.0, 3000)).y, 0.0) < 0.001, "source beyond far is silent")
	var v3 := eng2.play_effect("explosion")
	v3.set_position(Vector3(0, 0, -2), listener, 5.0, 80.0)
	var near := rms(eng2.render(0.5, 3000))
	check(near.x > 0.01 and near.y > 0.01 and near.x < near.y * 2.5 and near.y < near.x * 2.5, "source ahead and near plays on both grips (%s)" % near)


func test_hub_idle() -> void:
	print("hub (not started)")
	var hub := DualSenseHub.new()
	hub.auto_start = false
	root.add_child(hub)
	check(not hub.is_running(), "hub with auto_start off does not run")
	check(hub.get_controllers().is_empty(), "no controllers")
	check(hub.has_signal("controller_connected"), "instance has the signals")
	root.remove_child(hub)
	hub.free()
	check(true, "hub freed cleanly")
