// Type definitions for ds5-native (browser package).

export declare const Effect: Readonly<{
  footstep: 0;
  impact: 1;
  hit: 2;
  explosion: 3;
  gunshot: 4;
  automaticFire: 5;
  reload: 6;
  dryFire: 7;
  rain: 8;
  wind: 9;
  thunder: 10;
  earthquake: 11;
  engine: 12;
  road: 13;
  heartbeat: 14;
  uiTick: 15;
  uiConfirm: 16;
  uiError: 17;
  oscillator: 18;
}>;
export type EffectName = keyof typeof Effect;

export declare const Surface: Readonly<{
  concrete: 0;
  wood: 1;
  metal: 2;
  grass: 3;
  gravel: 4;
  sand: 5;
  snow: 6;
  water: 7;
  mud: 8;
  ice: 9;
  glass: 10;
  leaves: 11;
  drySoil: 12;
}>;

export declare const Gun: Readonly<{ pistol: 0; rifle: 1; shotgun: 2; smg: 3; sniper: 4 }>;

export declare const Wave: Readonly<{ sine: 0; square: 1; triangle: 2; saw: 3; noise: 4 }>;

export declare const Button: Readonly<{
  square: number;
  cross: number;
  circle: number;
  triangle: number;
  l1: number;
  r1: number;
  l2: number;
  r2: number;
  create: number;
  options: number;
  l3: number;
  r3: number;
  ps: number;
  touchpad: number;
  mute: number;
  up: number;
  right: number;
  down: number;
  left: number;
  edgeFnLeft: number;
  edgeFnRight: number;
  edgePaddleLeft: number;
  edgePaddleRight: number;
}>;

/** A loaded WebAssembly engine; load once and share. */
export declare class Engine {
  private constructor();
  /** "major.minor.patch" */
  version(): string;
  lastError(): string;
}

/** Loads the engine; by default fetches the .wasm file next to the module. */
export declare function load(source?: string | URL | BufferSource): Promise<Engine>;

/** A playing sound or effect. */
export declare class Voice {
  private constructor();
  setGain(gain: number): this;
  /** -1 left grip only, 0 both, 1 right grip only. */
  setPan(pan: number): this;
  /** Higher priorities duck lower ones. Integer from -2147483648 to 2147483647, default 0. */
  setPriority(priority: number): this;
  /** Reduce lower-priority voices by amount (0 off, 1 mute). Ramp times in seconds. */
  setDucking(amount: number, attack: number, release: number): this;
  /** Live parameter 0..3 read by continuous effects. */
  setParam(index: 0 | 1 | 2 | 3, value: number): this;
  stop(fadeSeconds?: number): void;
  readonly playing: boolean;
  /** Releases the handle; the sound keeps playing. */
  release(): void;
}

export interface ToneOptions {
  wave?: keyof typeof Wave | number;
  /** Start frequency, Hz. */
  freq?: number;
  /** End frequency, Hz (glides exponentially). */
  freqEnd?: number;
  /** Seconds. */
  attack?: number;
  /** Seconds at full level. */
  hold?: number;
  /** Seconds of exponential decay. */
  decay?: number;
  /** 0..1 */
  gain?: number;
  /** -1..1 */
  pan?: number;
}

export declare class Haptics {
  private constructor();
  /** Sets initial priority (-2147483648..2147483647), amount (0..1) and ramp times in seconds
   * for all voices started through this view of the same mixer. */
  withDucking(priority: number, amount: number, attack: number, release: number): Haptics;
  /**
   * Plays a library effect. Arguments by effect:
   * footstep [surface, foot (0 left, 1 right), weight 0..1]; impact/hit/explosion [strength];
   * gunshot [gun]; automaticFire [gun, rpm]; rain [intensity]; wind [strength];
   * engine [rpm]; road [speed m/s, joint spacing m]; heartbeat [bpm];
   * oscillator [wave, Hz] (param 0 Hz, param 1 level).
   */
  play(effect: EffectName | number, args?: number[]): Voice;
  tone(options?: ToneOptions): Voice;
  /** Interleaved stereo frames (left, right) at `rate` Hz. */
  pcm(frames: Float32Array, rate: number, loop?: boolean): Voice;
  /** A WAV file; 4-channel files use channels 3-4. */
  wav(data: ArrayBuffer | Uint8Array, loop?: boolean): Voice;
  stopAll(): void;
  set masterGain(gain: number);
  readonly activeVoices: number;
}

export interface Touch {
  active: boolean;
  id: number;
  /** 0..1919 */
  x: number;
  /** 0..1079 */
  y: number;
}

export interface Input {
  leftStick: { x: number; y: number };
  rightStick: { x: number; y: number };
  /** 0..1 */
  l2: number;
  /** 0..1 */
  r2: number;
  /** false for reduced Bluetooth reports */
  full: boolean;
  /** Bits from `Button`. */
  buttons: number;
  /** Degrees per second: pitch, yaw, roll. */
  gyro: [number, number, number];
  /** g: x, y, z. */
  accel: [number, number, number];
  accelRaw: [number, number, number];
  /** 3 ticks per microsecond, wraps. */
  sensorTimestamp: number;
  touches: [Touch, Touch];
  /** 0..100 */
  battery: number;
  charging: "discharging" | "charging" | "full" | "error" | "unknown";
  headphones: boolean;
  externalMic: boolean;
  micMuted: boolean;
}

export type TriggerEffect =
  | { mode: "off" }
  | { mode: "feedback"; start: number; strength: number }
  | { mode: "weapon"; start: number; end: number; strength: number }
  | { mode: "vibration"; start: number; amplitude: number; frequency: number }
  | { mode: "multiFeedback"; zones: number[] }
  | { mode: "slope"; start: number; end: number; startStrength: number; endStrength: number }
  | { mode: "multiVibration"; frequency: number; zones: number[] }
  | { mode: "bow"; start: number; end: number; strength: number; snap: number }
  | {
      mode: "galloping";
      start: number;
      end: number;
      firstFoot: number;
      secondFoot: number;
      frequency: number;
    }
  | {
      mode: "machine";
      start: number;
      end: number;
      amplitudeA: number;
      amplitudeB: number;
      frequency: number;
      period: number;
    };

export interface Stats {
  inputReports: number;
  outputReports: number;
  hapticBlocks: number;
  lateTicks: number;
  errors: number;
}

type InputReportListener = (
  event: Event & { readonly reportId: number; readonly data: DataView },
) => void;

/** The parts of WebHID's HIDDevice used here (compatible with @types/w3c-web-hid). */
export interface HIDDeviceLike {
  readonly opened: boolean;
  readonly vendorId: number;
  readonly productId: number;
  readonly productName: string;
  readonly collections: readonly {
    readonly outputReports: readonly { readonly reportId: number }[];
  }[];
  open(): Promise<void>;
  close(): Promise<void>;
  receiveFeatureReport(reportId: number): Promise<DataView>;
  sendReport(reportId: number, data: Uint8Array): Promise<void>;
  addEventListener(type: "inputreport", listener: InputReportListener): void;
  removeEventListener(type: "inputreport", listener: InputReportListener): void;
}

/** A DualSense over WebHID. Dispatches an "input" event for every input report. */
export declare class DualSense extends EventTarget {
  private constructor();
  /** WebHID filters for every supported controller, for `navigator.hid.requestDevice`. */
  static readonly filters: { vendorId: number; productId: number }[];
  /** Shows the device picker; call from a user gesture. Resolves to null if cancelled. */
  static request(engine: Engine): Promise<DualSense | null>;
  /** Previously authorized controllers that opened successfully. */
  static known(engine: Engine): Promise<DualSense[]>;
  static open(engine: Engine, device: HIDDeviceLike): Promise<DualSense>;
  readonly device: HIDDeviceLike;
  readonly transport: "usb" | "bluetooth";
  readonly firmware?: string;
  readonly haptics: Haptics;
  readonly stats: Stats;
  readonly input: Input;
  setLightbar(r: number, g: number, b: number): void;
  setPlayerLeds(mask: number, instant?: boolean): void;
  setMuteLed(mode: "off" | "on" | "pulse"): void;
  setRumble(low: number, high: number): void;
  setTrigger(which: "left" | "right", effect: TriggerEffect): void;
  /** The haptics block last sent to the grips: 32 frames, interleaved left/right. */
  lastBlock(out?: Float32Array): Float32Array;
  /**
   * Sends every queued change now instead of on the next timer, for `pagehide` and error
   * handlers. Resolves when the controller has the reports; failed sends count in `stats.errors`.
   */
  flush(): Promise<void>;
  /**
   * Sends what is still queued, then frees this session. By default also closes the underlying
   * HID device, after those reports are sent.
   */
  close(options?: { keepDeviceOpen?: boolean }): Promise<void>;
}

/** A stand-in controller with no hardware: same API, input set by the page. */
export declare class VirtualDualSense extends EventTarget {
  constructor(engine: Engine);
  readonly transport: "virtual";
  readonly haptics: Haptics;
  readonly stats: Stats;
  readonly input: Input;
  /** Merges into the current input and dispatches "input". */
  setInput(partial: Partial<Input>): void;
  lastBlock(out?: Float32Array): Float32Array;
  setLightbar(r: number, g: number, b: number): void;
  setPlayerLeds(mask: number, instant?: boolean): void;
  setMuteLed(mode: "off" | "on" | "pulse"): void;
  setRumble(low: number, high: number): void;
  setTrigger(which: "left" | "right", effect: TriggerEffect): void;
  /** Takes every queued change now, as `DualSense.flush` sends them. */
  flush(): Promise<void>;
  close(): Promise<void>;
}

/** Renders haptics without a controller. */
export declare class OfflineEngine {
  constructor(engine: Engine);
  readonly haptics: Haptics;
  /** Interleaved stereo frames. */
  render(frames: number, rate: number): Float32Array;
  free(): void;
}
