import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AppStateSnapshot,
  AudioFormatOption,
  AudioFormatPreset,
  AutoProfileRule,
  ChannelLayout,
  CommandError,
  DacFilter,
  DecoderMode,
  HotkeyBindings,
  InputKind,
  LightingMode,
  MicSwitch,
  OutputTarget,
  SbImportCandidate,
  SbImportScanResult,
  SbxEffect,
  SmartVolumeMode,
  SoundProfile,
  SpeakerConnection,
  SpdifOutMode,
} from "./types";

export const EVENT_STATE_CHANGED = "g6-state-changed";
export const EVENT_CHANNEL_TEST_STEP = "g6-channel-test-step";

const DSP_MAX_SAMPLE_RATE = 96000;
const OPTICAL_MAX_SAMPLE_RATE = 96000;
const OPTICAL_MAX_BITS = 24;
const MOCK_STEREO_RATES = [384000, 192000, 96000, 88200, 48000, 44100];
const MOCK_SURROUND_RATES = [96000, 88200, 48000, 44100];
const MOCK_BITS = [32, 24, 16];
const CHANNEL_STEP_LABELS = ["fl", "fr", "fc", "lfe", "bl", "br", "sl", "sr"];

function buildFormatOptions(rates: number[]): AudioFormatOption[] {
  const out: AudioFormatOption[] = [];
  for (const bitsPerSample of MOCK_BITS) {
    for (const sampleRate of rates) {
      out.push({ sampleRate, bitsPerSample });
    }
  }
  return out;
}

function mockCapabilitiesForMode(
  layout: ChannelLayout,
  directMode: boolean,
  opticalActive = false
): { layouts: ChannelLayout[]; formats: AudioFormatOption[] } {
  if (opticalActive) {
    return {
      layouts: ["stereo"],
      formats: buildFormatOptions(MOCK_STEREO_RATES).filter(
        (f) => f.bitsPerSample <= OPTICAL_MAX_BITS && f.sampleRate <= OPTICAL_MAX_SAMPLE_RATE
      ),
    };
  }
  if (directMode) {
    return {
      layouts: ["stereo"],
      formats: buildFormatOptions(MOCK_STEREO_RATES),
    };
  }
  const rates = layout === "stereo" ? MOCK_SURROUND_RATES : MOCK_SURROUND_RATES;
  return {
    layouts: ["stereo", "surround51", "surround71"],
    formats: buildFormatOptions(rates).filter((f) => f.sampleRate <= DSP_MAX_SAMPLE_RATE),
  };
}

function mockPickCompatible(
  formats: AudioFormatOption[],
  preferredBits: number,
  preferredRate: number
): AudioFormatOption {
  const exact = formats.find(
    (f) => f.bitsPerSample === preferredBits && f.sampleRate === preferredRate
  );
  if (exact) return exact;
  const sameBits = formats.filter((f) => f.bitsPerSample === preferredBits);
  if (sameBits.length > 0) {
    const le = sameBits
      .filter((f) => f.sampleRate <= preferredRate)
      .sort((a, b) => b.sampleRate - a.sampleRate)[0];
    return le ?? sameBits.sort((a, b) => b.sampleRate - a.sampleRate)[0];
  }
  const anyLe = formats
    .filter((f) => f.sampleRate <= preferredRate)
    .sort((a, b) => b.sampleRate - a.sampleRate || b.bitsPerSample - a.bitsPerSample)[0];
  return anyLe ?? formats[0];
}

function formatPresetFromRaw(sampleRate: number, bitsPerSample: number): AudioFormatPreset {
  if (sampleRate === 384000 && bitsPerSample === 32) return "pcm32_384";
  if (sampleRate === 96000 && bitsPerSample === 24) return "pcm24_96";
  return "pcm24_48";
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function normalizeCommandError(err: unknown): CommandError {
  if (typeof err === "object" && err !== null && "code" in err && "message" in err) {
    const e = err as { code: unknown; message: unknown };
    return {
      code: String(e.code),
      message: String(e.message),
    };
  }
  return {
    code: "ERR_UNKNOWN",
    message: err instanceof Error ? err.message : String(err),
  };
}

export const DEFAULT_BUILTIN_PROFILES: SoundProfile[] = [
  {
    id: "music",
    name: "Музыка",
    builtin: true,
    sbxMaster: true,
    scoutMode: false,
    sbx: {
      surroundEnabled: false,
      surroundLevel: 20,
      crystalizerEnabled: true,
      crystalizerLevel: 30,
      bassEnabled: false,
      bassLevel: 20,
      bassXover: 80,
      smartVolumeEnabled: false,
      smartVolumeLevel: 0,
      smartVolumeMode: "normal",
      dialogPlusEnabled: false,
      dialogPlusLevel: 0,
    },
    eq: {
      enabled: true,
      preamp: 0,
      bands: [1, 0.5, 0, 0, 0, 0.5, 1, 1.5, 1, 0.5],
    },
  },
  {
    id: "gaming",
    name: "Игры",
    builtin: true,
    sbxMaster: true,
    scoutMode: false,
    sbx: {
      surroundEnabled: true,
      surroundLevel: 34,
      crystalizerEnabled: true,
      crystalizerLevel: 50,
      bassEnabled: true,
      bassLevel: 20,
      bassXover: 80,
      smartVolumeEnabled: true,
      smartVolumeLevel: 15,
      smartVolumeMode: "normal",
      dialogPlusEnabled: true,
      dialogPlusLevel: 40,
    },
    eq: {
      enabled: true,
      preamp: 0,
      bands: [1, 0.5, 0, -1, 0, 1, 2, 3, 2, 1],
    },
  },
  {
    id: "movie",
    name: "Кино",
    builtin: true,
    sbxMaster: true,
    scoutMode: false,
    sbx: {
      surroundEnabled: true,
      surroundLevel: 65,
      crystalizerEnabled: true,
      crystalizerLevel: 50,
      bassEnabled: true,
      bassLevel: 35,
      bassXover: 80,
      smartVolumeEnabled: true,
      smartVolumeLevel: 40,
      smartVolumeMode: "night",
      dialogPlusEnabled: true,
      dialogPlusLevel: 70,
    },
    eq: {
      enabled: true,
      preamp: 0,
      bands: [1.5, 1, 0.5, 0, 0, 0.5, 1.5, 1, 0.5, 0],
    },
  },
];

const MOCK_SB_IMPORTS: SbImportCandidate[] = [
  {
    id: "sbx:custom-user",
    kind: "sbx_profile",
    name: "Новый профиль",
    isCustom: true,
    sourcePath: "C:\\Users\\user\\AppData\\Local\\Creative\\...\\Product\\G6\\Profiles\\custom.json",
    sbxMaster: true,
    scoutMode: false,
    sbx: {
      surroundEnabled: true,
      surroundLevel: 45,
      crystalizerEnabled: true,
      crystalizerLevel: 35,
      bassEnabled: true,
      bassLevel: 25,
      bassXover: 90,
      smartVolumeEnabled: false,
      smartVolumeLevel: 0,
      smartVolumeMode: "normal",
      dialogPlusEnabled: false,
      dialogPlusLevel: 0,
    },
    eq: null,
  },
  {
    id: "sbx:Music",
    kind: "sbx_profile",
    name: "Музыка",
    isCustom: false,
    sourcePath: "C:\\Users\\user\\AppData\\Local\\Creative\\...\\Product\\G6\\Profiles\\Music.json",
    sbxMaster: true,
    scoutMode: false,
    sbx: {
      surroundEnabled: true,
      surroundLevel: 50,
      crystalizerEnabled: false,
      crystalizerLevel: 50,
      bassEnabled: false,
      bassLevel: 50,
      bassXover: 80,
      smartVolumeEnabled: false,
      smartVolumeLevel: 74,
      smartVolumeMode: "normal",
      dialogPlusEnabled: false,
      dialogPlusLevel: 50,
    },
    eq: null,
  },
  {
    id: "sbx:ApexLegend",
    kind: "sbx_profile",
    name: "Apex Legend",
    isCustom: false,
    sourcePath: "C:\\Users\\user\\AppData\\Local\\Creative\\...\\Product\\G6\\Profiles\\ApexLegend.json",
    sbxMaster: true,
    scoutMode: false,
    sbx: {
      surroundEnabled: true,
      surroundLevel: 20,
      crystalizerEnabled: true,
      crystalizerLevel: 30,
      bassEnabled: false,
      bassLevel: 50,
      bassXover: 80,
      smartVolumeEnabled: false,
      smartVolumeLevel: 74,
      smartVolumeMode: "normal",
      dialogPlusEnabled: false,
      dialogPlusLevel: 50,
    },
    eq: null,
  },
  {
    id: "eq:Acoustic",
    kind: "eq_preset",
    name: "Acoustic",
    isCustom: false,
    sourcePath: "C:\\Users\\user\\AppData\\Local\\Creative\\...\\Product\\G6\\Presets\\EQ\\Acoustic.json",
    sbxMaster: null,
    scoutMode: null,
    sbx: null,
    eq: {
      enabled: true,
      preamp: 0,
      bands: [0, 0, 2, 0, 0, 2.5, 2, 2, 2, 3],
    },
  },
  {
    id: "eq:FootstepEnhancer",
    kind: "eq_preset",
    name: "Footstep Enhancer",
    isCustom: false,
    sourcePath: "C:\\Users\\user\\AppData\\Local\\Creative\\...\\Product\\G6\\Presets\\EQ\\FootstepEnhancer.json",
    sbxMaster: null,
    scoutMode: null,
    sbx: null,
    eq: {
      enabled: true,
      preamp: 0,
      bands: [-2, -1, 0, 1, 2, 3, 4, 3.5, 2, 1],
    },
  },
];

function clampDb(db: number): number {
  if (!Number.isFinite(db)) return 0;
  return Math.round(Math.max(-12, Math.min(12, db)) * 2) / 2;
}

function resolveImportName(existing: string[], desired: string): string {
  const taken = new Set(existing.map((s) => s.trim().toLowerCase()));
  const base = desired.trim() || "Profile";
  if (!taken.has(base.toLowerCase())) return base;
  const first = `${base} · Импорт`;
  if (!taken.has(first.toLowerCase())) return first;
  let n = 2;
  while (taken.has(`${base} · Импорт ${n}`.toLowerCase())) {
    n += 1;
  }
  return `${base} · Импорт ${n}`;
}

/** Realistic in-memory backend for Vite browser preview, Visual QA, and Vitest. */
export class MockG6Backend {
  private state: AppStateSnapshot;
  private listeners = new Set<(snap: AppStateSnapshot) => void>();
  private channelTestListeners = new Set<(ch: string | null) => void>();

  constructor(initial?: Partial<AppStateSnapshot>) {
    const params =
      typeof window !== "undefined"
        ? new URLSearchParams(window.location.search)
        : new URLSearchParams();
    const sbConflict = params.get("sb_conflict") === "1";
    const directMode = params.get("direct") === "1";
    const scoutMode = params.get("scout") === "1";
    const disconnected = params.get("disconnected") === "1";
    const inactiveInputs = params.get("inactive_inputs") === "1";
    const emptyRules = params.get("empty_rules") === "1";

    const gaming = structuredClone(DEFAULT_BUILTIN_PROFILES[1]);

    this.state = {
      hid: {
        connection: disconnected ? "disconnected" : "connected",
        firmware: disconnected ? null : "2.1.250903.1324",
        serial: disconnected ? null : "2E006F435BX",
        output: "headphones",
        directMode,
        spdifMode: "off",
        dacFilter: "fast_min",
        sbxActive: true,
        scoutActive: scoutMode,
        dsp: {
          sbx: gaming.sbx,
          eq: gaming.eq,
        },
        decoderMode: "full",
        lighting: {
          enabled: true,
          mode: "static",
          color: { r: 0x00, g: 0xFF, b: 0x88 },
        },
        voice: {
          noiseReductionEnabled: true,
          noiseReductionLevel: 60,
          smartVolumeEnabled: false,
          aecEnabled: false,
          micBoostDb: 20,
          voiceClarityActive: true,
        },
      },
      audio: {
        endpointFound: !disconnected,
        endpointName: disconnected ? null : "Sound BlasterX G6",
        volume: 68,
        muted: false,
        balance: 0,
        format: directMode ? "pcm32_384" : "pcm24_96",
        channelLayout: "stereo",
        sampleRate: directMode ? 384000 : 96000,
        bitsPerSample: directMode ? 32 : 24,
        channels: 2,
        supportedFormats: mockCapabilitiesForMode("stereo", directMode).formats,
        supportedChannelLayouts: mockCapabilitiesForMode("stereo", directMode).layouts,
        inputs: [
          {
            kind: "external_mic",
            status: inactiveInputs ? "disabled" : "active",
            endpointName: inactiveInputs ? "Внешний микрофон · G6" : "External Mic · Sound BlasterX G6",
            volume: 82,
            muted: false,
          },
          {
            kind: "line_in",
            status: inactiveInputs ? "unplugged" : "active",
            endpointName: "Line-In · Sound BlasterX G6",
            volume: 50,
            muted: false,
          },
          {
            kind: "spdif_in",
            status: inactiveInputs ? "disabled" : "active",
            endpointName: "S/PDIF-In · Sound BlasterX G6",
            volume: 60,
            muted: false,
          },
          {
            kind: "mic_monitoring",
            status: "unavailable",
            endpointName: null,
            volume: 0,
            muted: false,
          },
        ],
        micMuted: false,
        micControlAvailable: !disconnected && !inactiveInputs,
      },
      outputMemory: {
        headphones: { volume: 68, muted: false },
        speakers: { volume: 42, muted: false },
        destroyOnClose: true,
        balance: 0,
        notificationsEnabled: true,
        speakerConnection: "line_out",
      },
      sbCommandRunning: sbConflict,
      profiles: structuredClone(DEFAULT_BUILTIN_PROFILES),
      activeProfileId: "gaming",
      autoprofiles: {
        enabled: true,
        rules: emptyRules
          ? []
          : [
              {
                id: "rule-cs2",
                name: "CS2",
                exeName: "cs2.exe",
                enabled: true,
                matchMode: "foreground_window",
                profileId: "gaming",
                output: "headphones",
                directMode: false,
              },
              {
                id: "rule-spotify",
                name: "Spotify",
                exeName: "spotify.exe",
                enabled: true,
                matchMode: "foreground_window",
                profileId: null,
                output: "headphones",
                directMode: true,
              },
              {
                id: "rule-vlc",
                name: "VLC",
                exeName: "vlc.exe",
                enabled: true,
                matchMode: "running_process",
                profileId: "movie",
                output: "speakers",
                directMode: null,
              },
            ],
        hotkeys: {
          toggleOutput: "Ctrl+Alt+O",
          toggleDirect: "Ctrl+Alt+D",
          toggleMicMute: "Ctrl+Alt+M",
        },
      },
      autostartEnabled: true,
      hotkeyErrors: [],
      ...initial,
    };
  }

  private emit(): AppStateSnapshot {
    const clone = structuredClone(this.state);
    this.listeners.forEach((fn) => fn(clone));
    return clone;
  }

  subscribe(fn: (snap: AppStateSnapshot) => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  subscribeChannelTestStep(fn: (ch: string | null) => void): () => void {
    this.channelTestListeners.add(fn);
    return () => this.channelTestListeners.delete(fn);
  }

  private emitChannelTestStep(ch: string | null): void {
    this.channelTestListeners.forEach((fn) => fn(ch));
  }

  getStateSync(): AppStateSnapshot {
    return structuredClone(this.state);
  }

  async getState(): Promise<AppStateSnapshot> {
    return structuredClone(this.state);
  }

  async refreshState(): Promise<AppStateSnapshot> {
    return this.emit();
  }

  private isOpticalActive(): boolean {
    return (
      this.state.hid.output === "speakers" &&
      (this.state.outputMemory.speakerConnection === "optical" ||
        this.state.hid.spdifMode === "direct")
    );
  }

  private reconcileAudio(): void {
    const directMode = this.state.hid.directMode;
    const opticalActive = this.isOpticalActive();
    const nextLayout: ChannelLayout =
      directMode || opticalActive ? "stereo" : this.state.audio.channelLayout;
    const caps = mockCapabilitiesForMode(nextLayout, directMode, opticalActive);
    this.state.audio.channelLayout = nextLayout;
    this.state.audio.channels =
      nextLayout === "surround71" ? 8 : nextLayout === "surround51" ? 6 : 2;
    this.state.audio.supportedChannelLayouts = caps.layouts;
    this.state.audio.supportedFormats = caps.formats;
    const maxPrefBits = opticalActive
      ? Math.min(this.state.audio.bitsPerSample, OPTICAL_MAX_BITS)
      : this.state.audio.bitsPerSample;
    const maxPrefRate = opticalActive
      ? Math.min(this.state.audio.sampleRate, OPTICAL_MAX_SAMPLE_RATE)
      : !directMode && this.state.audio.sampleRate > DSP_MAX_SAMPLE_RATE
        ? DSP_MAX_SAMPLE_RATE
        : this.state.audio.sampleRate;
    const chosen = mockPickCompatible(caps.formats, maxPrefBits, maxPrefRate);
    if (chosen) {
      this.state.audio.sampleRate = chosen.sampleRate;
      this.state.audio.bitsPerSample = chosen.bitsPerSample;
      this.state.audio.format = formatPresetFromRaw(chosen.sampleRate, chosen.bitsPerSample);
    }
  }

  async setOutput(target: OutputTarget): Promise<AppStateSnapshot> {
    const prev = this.state.hid.output;
    if (prev !== target) {
      this.state.outputMemory[prev] = {
        volume: this.state.audio.volume,
        muted: this.state.audio.muted,
      };
      const restored = this.state.outputMemory[target];
      this.state.hid.output = target;
      this.state.audio.volume = restored.volume;
      this.state.audio.muted = restored.muted;
      this.reconcileAudio();
    }
    return this.emit();
  }

  async setDirectMode(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.hid.connection = "reconnecting";
    this.emit();
    await new Promise((r) => setTimeout(r, 120));
    this.state.hid.directMode = enabled;
    this.reconcileAudio();
    this.state.hid.connection = "connected";
    return this.emit();
  }

  async setVolume(volume: number): Promise<AppStateSnapshot> {
    const clamped = Math.max(0, Math.min(100, Math.round(volume)));
    this.state.audio.volume = clamped;
    this.state.outputMemory[this.state.hid.output].volume = clamped;
    return this.emit();
  }

  async setMute(muted: boolean): Promise<AppStateSnapshot> {
    this.state.audio.muted = muted;
    this.state.outputMemory[this.state.hid.output].muted = muted;
    return this.emit();
  }

  async setDacFilter(filter: DacFilter): Promise<AppStateSnapshot> {
    this.state.hid.dacFilter = filter;
    return this.emit();
  }

  async setSpdifMode(mode: SpdifOutMode): Promise<AppStateSnapshot> {
    if (mode === "stereo_mix") {
      throw {
        code: "ERR_SPDIF_UNSUPPORTED",
        message: "S/PDIF Stereo Mix is not supported over MI_04 HID",
      } satisfies CommandError;
    }
    this.state.hid.connection = "reconnecting";
    this.emit();
    await new Promise((r) => setTimeout(r, 120));
    this.state.hid.spdifMode = mode;
    if (mode === "direct") {
      this.state.outputMemory.speakerConnection = "optical";
    }
    this.reconcileAudio();
    this.state.hid.connection = "connected";
    return this.emit();
  }

  async setSpeakerConnection(connection: SpeakerConnection): Promise<AppStateSnapshot> {
    this.state.outputMemory.speakerConnection = connection;
    if (connection === "line_out" && this.state.hid.spdifMode === "direct") {
      this.state.hid.spdifMode = "off";
    }
    this.reconcileAudio();
    return this.emit();
  }

  async setAudioFormat(sampleRate: number, bitsPerSample: number): Promise<AppStateSnapshot> {
    const allowed = this.state.audio.supportedFormats.some(
      (f) => f.sampleRate === sampleRate && f.bitsPerSample === bitsPerSample
    );
    if (!allowed) {
      throw {
        code: "ERR_AUDIO_FORMAT",
        message: "Selected audio format is not supported by the device",
      } satisfies CommandError;
    }
    this.state.audio.sampleRate = sampleRate;
    this.state.audio.bitsPerSample = bitsPerSample;
    this.state.audio.format = formatPresetFromRaw(sampleRate, bitsPerSample);
    return this.emit();
  }

  async setChannelLayout(layout: ChannelLayout): Promise<AppStateSnapshot> {
    const opticalActive = this.isOpticalActive();
    if ((this.state.hid.directMode || opticalActive) && layout !== "stereo") {
      throw {
        code: "ERR_AUDIO_FORMAT",
        message: "Selected audio format is not supported by the device",
      } satisfies CommandError;
    }
    const caps = mockCapabilitiesForMode(layout, this.state.hid.directMode, opticalActive);
    const chosen = mockPickCompatible(
      caps.formats,
      this.state.audio.bitsPerSample,
      this.state.audio.sampleRate
    );
    this.state.audio.channelLayout = layout;
    this.state.audio.channels = layout === "surround71" ? 8 : layout === "surround51" ? 6 : 2;
    this.state.audio.supportedChannelLayouts = caps.layouts;
    this.state.audio.supportedFormats = caps.formats;
    if (chosen) {
      this.state.audio.sampleRate = chosen.sampleRate;
      this.state.audio.bitsPerSample = chosen.bitsPerSample;
      this.state.audio.format = formatPresetFromRaw(chosen.sampleRate, chosen.bitsPerSample);
    }
    return this.emit();
  }

  async playChannelTest(): Promise<void> {
    if (this.state.audio.muted) {
      throw {
        code: "ERR_AUDIO_MUTED",
        message: "Audio output is muted",
      } satisfies CommandError;
    }
    try {
      const chCount = this.state.audio.channels;
      for (let i = 0; i < chCount; i += 1) {
        this.emitChannelTestStep(CHANNEL_STEP_LABELS[i] ?? null);
        await new Promise((r) => setTimeout(r, 120));
      }
    } finally {
      this.emitChannelTestStep(null);
    }
  }

  async setDestroyOnClose(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.outputMemory.destroyOnClose = enabled;
    return this.emit();
  }

  async setSbxMaster(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.hid.sbxActive = enabled;
    this.state.activeProfileId = null;
    return this.emit();
  }

  async setScoutMode(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.hid.scoutActive = enabled;
    this.state.activeProfileId = null;
    return this.emit();
  }

  async setSbxEffect(
    effect: SbxEffect,
    enabled?: boolean,
    level?: number
  ): Promise<AppStateSnapshot> {
    const sbx = this.state.hid.dsp.sbx;
    const clamped = level !== undefined ? Math.max(0, Math.min(100, Math.round(level))) : undefined;
    if (effect === "surround") {
      if (enabled !== undefined) sbx.surroundEnabled = enabled;
      if (clamped !== undefined) sbx.surroundLevel = clamped;
    } else if (effect === "crystalizer") {
      if (enabled !== undefined) sbx.crystalizerEnabled = enabled;
      if (clamped !== undefined) sbx.crystalizerLevel = clamped;
    } else if (effect === "bass") {
      if (enabled !== undefined) sbx.bassEnabled = enabled;
      if (clamped !== undefined) sbx.bassLevel = clamped;
    } else if (effect === "smart_volume") {
      if (enabled !== undefined) sbx.smartVolumeEnabled = enabled;
      if (clamped !== undefined) sbx.smartVolumeLevel = clamped;
    } else if (effect === "dialog_plus") {
      if (enabled !== undefined) sbx.dialogPlusEnabled = enabled;
      if (clamped !== undefined) sbx.dialogPlusLevel = clamped;
    }
    this.state.activeProfileId = null;
    return this.emit();
  }

  async setSmartVolumeMode(mode: SmartVolumeMode): Promise<AppStateSnapshot> {
    this.state.hid.dsp.sbx.smartVolumeMode = mode;
    this.state.activeProfileId = null;
    return this.emit();
  }

  async setBassXover(hz: number): Promise<AppStateSnapshot> {
    this.state.hid.dsp.sbx.bassXover = Math.max(10, Math.min(300, Math.round(hz)));
    this.state.activeProfileId = null;
    return this.emit();
  }

  async setEqEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.hid.dsp.eq.enabled = enabled;
    this.state.activeProfileId = null;
    return this.emit();
  }

  async setEqPreamp(db: number): Promise<AppStateSnapshot> {
    this.state.hid.dsp.eq.preamp = clampDb(db);
    this.state.activeProfileId = null;
    return this.emit();
  }

  async setEqBand(bandIndex: number, db: number): Promise<AppStateSnapshot> {
    if (bandIndex >= 0 && bandIndex < 10) {
      this.state.hid.dsp.eq.bands[bandIndex] = clampDb(db);
      this.state.activeProfileId = null;
    }
    return this.emit();
  }

  async resetEqFlat(): Promise<AppStateSnapshot> {
    this.state.hid.dsp.eq.preamp = 0;
    this.state.hid.dsp.eq.bands = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    this.state.activeProfileId = null;
    return this.emit();
  }

  async applyProfile(profileId: string): Promise<AppStateSnapshot> {
    const prof = this.state.profiles.find((p) => p.id === profileId);
    if (!prof) {
      throw { code: "ERR_PROFILE_NOT_FOUND", message: "Profile not found" } satisfies CommandError;
    }
    // Preserves Direct Mode bypass silently without toggling Direct Mode off
    this.state.activeProfileId = prof.id;
    this.state.hid.sbxActive = prof.sbxMaster;
    this.state.hid.scoutActive = prof.scoutMode;
    this.state.hid.dsp = {
      sbx: structuredClone(prof.sbx),
      eq: structuredClone(prof.eq),
    };
    return this.emit();
  }

  async saveCustomProfile(name: string): Promise<AppStateSnapshot> {
    const trimmed = name.trim();
    if (!trimmed) {
      throw { code: "ERR_PROFILE_SAVE", message: "Profile name cannot be empty" } satisfies CommandError;
    }
    const id = `custom-${Date.now()}`;
    this.state.profiles.push({
      id,
      name: trimmed,
      builtin: false,
      sbxMaster: this.state.hid.sbxActive,
      scoutMode: this.state.hid.scoutActive,
      sbx: structuredClone(this.state.hid.dsp.sbx),
      eq: structuredClone(this.state.hid.dsp.eq),
    });
    this.state.activeProfileId = id;
    return this.emit();
  }

  async deleteProfile(profileId: string): Promise<AppStateSnapshot> {
    const idx = this.state.profiles.findIndex((p) => p.id === profileId && !p.builtin);
    if (idx < 0) {
      throw { code: "ERR_PROFILE_DELETE", message: "Cannot delete profile" } satisfies CommandError;
    }
    this.state.profiles.splice(idx, 1);
    if (this.state.activeProfileId === profileId) {
      this.state.activeProfileId = null;
    }
    return this.emit();
  }

  async scanSbCommandImports(_customDir?: string): Promise<SbImportScanResult> {
    return {
      sourceDir: "C:\\Users\\user\\AppData\\Local\\Creative\\4683F7F1\\Product\\G6",
      items: structuredClone(MOCK_SB_IMPORTS),
      skippedFiles: 0,
    };
  }

  async importSbCommandItems(items: SbImportCandidate[]): Promise<AppStateSnapshot> {
    for (const item of items) {
      const existing = [
        ...this.state.profiles.map((p) => p.name),
        "Музыка",
        "Music",
        "Игры",
        "Gaming",
        "Кино",
        "Movie",
      ];
      const finalName = resolveImportName(existing, item.name);
      this.state.profiles.push({
        id: `import-${this.state.profiles.length + 1}`,
        name: finalName,
        builtin: false,
        sbxMaster: item.kind === "sbx_profile" ? (item.sbxMaster ?? true) : false,
        scoutMode: item.kind === "sbx_profile" ? (item.scoutMode ?? false) : false,
        sbx: item.sbx ? structuredClone(item.sbx) : structuredClone(DEFAULT_BUILTIN_PROFILES[0].sbx),
        eq: item.eq
          ? structuredClone(item.eq)
          : { enabled: false, preamp: 0, bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
      });
    }
    return this.emit();
  }

  async setBalance(balance: number): Promise<AppStateSnapshot> {
    const clamped = Math.max(-100, Math.min(100, Math.round(balance)));
    this.state.audio.balance = clamped;
    this.state.outputMemory.balance = clamped;
    return this.emit();
  }

  async setInputLevel(
    kind: InputKind,
    volume?: number,
    muted?: boolean
  ): Promise<AppStateSnapshot> {
    const slot = this.state.audio.inputs.find((i) => i.kind === kind);
    if (slot && slot.status === "active") {
      if (volume !== undefined) slot.volume = Math.max(0, Math.min(100, Math.round(volume)));
      if (muted !== undefined) slot.muted = muted;
      if (kind === "external_mic" && muted !== undefined) {
        this.state.audio.micMuted = muted;
      }
    }
    return this.emit();
  }

  async toggleMicMute(): Promise<AppStateSnapshot> {
    this.state.audio.micMuted = !this.state.audio.micMuted;
    const extMic = this.state.audio.inputs.find((i) => i.kind === "external_mic");
    if (extMic && extMic.status === "active") {
      extMic.muted = this.state.audio.micMuted;
    }
    return this.emit();
  }

  async setVoiceSwitch(sw: MicSwitch, enabled: boolean): Promise<AppStateSnapshot> {
    if (sw === "noise_reduction") this.state.hid.voice.noiseReductionEnabled = enabled;
    else if (sw === "smart_volume") this.state.hid.voice.smartVolumeEnabled = enabled;
    else if (sw === "echo_cancellation") this.state.hid.voice.aecEnabled = enabled;
    return this.emit();
  }

  async setNoiseReductionLevel(level: number): Promise<AppStateSnapshot> {
    this.state.hid.voice.noiseReductionLevel = Math.max(0, Math.min(100, Math.round(level)));
    return this.emit();
  }

  async setMicBoost(db: number): Promise<AppStateSnapshot> {
    if (![0, 10, 20, 30].includes(db)) {
      throw { code: "ERR_INVALID_PARAM", message: "Invalid mic boost step" } satisfies CommandError;
    }
    this.state.hid.voice.micBoostDb = db;
    return this.emit();
  }

  async setDecoderMode(mode: DecoderMode): Promise<AppStateSnapshot> {
    this.state.hid.decoderMode = mode;
    return this.emit();
  }

  async setLightingEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.hid.lighting.enabled = enabled;
    this.state.hid.lighting.mode = enabled ? "static" : "off";
    return this.emit();
  }

  async setLightingColor(hex: string): Promise<AppStateSnapshot> {
    const clean = hex.trim().replace(/^#/, "");
    if (!/^[0-9a-fA-F]{6}$/.test(clean)) {
      throw { code: "ERR_INVALID_COLOR", message: "Invalid RGB hex" } satisfies CommandError;
    }
    this.state.hid.lighting.enabled = true;
    this.state.hid.lighting.mode = "static";
    this.state.hid.lighting.color = {
      r: parseInt(clean.slice(0, 2), 16),
      g: parseInt(clean.slice(2, 4), 16),
      b: parseInt(clean.slice(4, 6), 16),
    };
    return this.emit();
  }

  async setLightingMode(mode: LightingMode): Promise<AppStateSnapshot> {
    if (mode === "pulsate" || mode === "cycle") {
      throw {
        code: "ERR_LIGHTING_UNSUPPORTED",
        message: "Pulsate and Cycle modes are not supported over MI_04 HID",
      } satisfies CommandError;
    }
    return this.setLightingEnabled(mode === "static");
  }

  async setAutoprofilesEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.autoprofiles.enabled = enabled;
    return this.emit();
  }

  async upsertAutoprofileRule(rule: AutoProfileRule): Promise<AppStateSnapshot> {
    const normExe = rule.exeName.trim().replace(/^"|"$/g, "").split(/[\\/]/).pop()?.toLowerCase() ?? "";
    if (!normExe) {
      throw { code: "ERR_RULE_INVALID", message: "Executable name cannot be empty" } satisfies CommandError;
    }
    const exeName = normExe.endsWith(".exe") ? normExe : `${normExe}.exe`;
    const normalized: AutoProfileRule = {
      ...rule,
      id: rule.id || `rule-${Date.now()}`,
      name: rule.name.trim() || exeName.replace(/\.exe$/i, ""),
      exeName,
    };
    const idx = this.state.autoprofiles.rules.findIndex((r) => r.id === normalized.id);
    if (idx >= 0) this.state.autoprofiles.rules[idx] = normalized;
    else this.state.autoprofiles.rules.push(normalized);
    return this.emit();
  }

  async deleteAutoprofileRule(ruleId: string): Promise<AppStateSnapshot> {
    this.state.autoprofiles.rules = this.state.autoprofiles.rules.filter((r) => r.id !== ruleId);
    return this.emit();
  }

  async moveAutoprofileRule(ruleId: string, delta: number): Promise<AppStateSnapshot> {
    const rules = this.state.autoprofiles.rules;
    const idx = rules.findIndex((r) => r.id === ruleId);
    if (idx < 0) return this.emit();
    const target = Math.max(0, Math.min(rules.length - 1, idx + delta));
    if (target !== idx) {
      const [item] = rules.splice(idx, 1);
      rules.splice(target, 0, item);
    }
    return this.emit();
  }

  async setHotkeys(bindings: HotkeyBindings): Promise<AppStateSnapshot> {
    this.state.autoprofiles.hotkeys = { ...bindings };
    this.state.hotkeyErrors = [];
    return this.emit();
  }

  async setAutostart(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.autostartEnabled = enabled;
    return this.emit();
  }

  async setNotificationsEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.outputMemory.notificationsEnabled = enabled;
    return this.emit();
  }

  async openLogsFolder(): Promise<void> {}

  async getDiagnosticReport(): Promise<string> {
    return [
      "G6 Renovation Diagnostic Report",
      `firmware: ${this.state.hid.firmware ?? "unknown"}`,
      `output: ${this.state.hid.output}`,
      `direct_mode: ${this.state.hid.directMode}`,
      `decoder_mode: ${this.state.hid.decoderMode}`,
      `balance: ${this.state.audio.balance}`,
      `autoprofile_rules: ${this.state.autoprofiles.rules.length}`,
    ].join("\n");
  }

  async exportLogsBundle(): Promise<string> {
    return "C:\\Users\\user\\Downloads\\g6-renovation-logs-preview.txt";
  }
}

const mockBackend = new MockG6Backend();

export const g6Api = {
  getInitialStateSync(): AppStateSnapshot | null {
    return isTauriRuntime() ? null : mockBackend.getStateSync();
  },
  async getState(): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("get_app_state") : mockBackend.getState();
  },
  async refreshState(): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("refresh_state") : mockBackend.refreshState();
  },
  async setOutput(target: OutputTarget): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_output", { target }) : mockBackend.setOutput(target);
  },
  async setDirectMode(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_direct_mode", { enabled })
      : mockBackend.setDirectMode(enabled);
  },
  async setVolume(volume: number): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_volume", { volume }) : mockBackend.setVolume(volume);
  },
  async setMute(muted: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_mute", { muted }) : mockBackend.setMute(muted);
  },
  async setDacFilter(filter: DacFilter): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_dac_filter", { filter })
      : mockBackend.setDacFilter(filter);
  },
  async setSpdifMode(mode: SpdifOutMode): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_spdif_mode", { mode }) : mockBackend.setSpdifMode(mode);
  },
  async setSpeakerConnection(connection: SpeakerConnection): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_speaker_connection", { connection })
      : mockBackend.setSpeakerConnection(connection);
  },
  async setAudioFormat(sampleRate: number, bitsPerSample: number): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_audio_format", { sampleRate, bitsPerSample })
      : mockBackend.setAudioFormat(sampleRate, bitsPerSample);
  },
  async setChannelLayout(layout: ChannelLayout): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_channel_layout", { layout })
      : mockBackend.setChannelLayout(layout);
  },
  async playChannelTest(): Promise<void> {
    return isTauriRuntime() ? invoke("play_channel_test") : mockBackend.playChannelTest();
  },
  async setDestroyOnClose(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_destroy_on_close", { enabled })
      : mockBackend.setDestroyOnClose(enabled);
  },
  async setSbxMaster(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_sbx_master", { enabled })
      : mockBackend.setSbxMaster(enabled);
  },
  async setScoutMode(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_scout_mode", { enabled })
      : mockBackend.setScoutMode(enabled);
  },
  async setSbxEffect(
    effect: SbxEffect,
    enabled?: boolean,
    level?: number
  ): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_sbx_effect", { effect, enabled: enabled ?? null, level: level ?? null })
      : mockBackend.setSbxEffect(effect, enabled, level);
  },
  async setSmartVolumeMode(mode: SmartVolumeMode): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_smart_volume_mode", { mode })
      : mockBackend.setSmartVolumeMode(mode);
  },
  async setBassXover(hz: number): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_bass_xover", { hz }) : mockBackend.setBassXover(hz);
  },
  async setEqEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_eq_enabled", { enabled })
      : mockBackend.setEqEnabled(enabled);
  },
  async setEqPreamp(db: number): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_eq_preamp", { db }) : mockBackend.setEqPreamp(db);
  },
  async setEqBand(bandIndex: number, db: number): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_eq_band", { bandIndex, db })
      : mockBackend.setEqBand(bandIndex, db);
  },
  async resetEqFlat(): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("reset_eq_flat") : mockBackend.resetEqFlat();
  },
  async applyProfile(profileId: string): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("apply_profile", { profileId })
      : mockBackend.applyProfile(profileId);
  },
  async saveCustomProfile(name: string): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("save_custom_profile", { name })
      : mockBackend.saveCustomProfile(name);
  },
  async deleteProfile(profileId: string): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("delete_profile", { profileId })
      : mockBackend.deleteProfile(profileId);
  },
  async scanSbCommandImports(customDir?: string): Promise<SbImportScanResult> {
    return isTauriRuntime()
      ? invoke("scan_sb_command_imports", { customDir: customDir ?? null })
      : mockBackend.scanSbCommandImports(customDir);
  },
  async importSbCommandItems(items: SbImportCandidate[]): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("import_sb_command_items", { items })
      : mockBackend.importSbCommandItems(items);
  },
  async setBalance(balance: number): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_balance", { balance }) : mockBackend.setBalance(balance);
  },
  async setInputLevel(
    kind: InputKind,
    volume?: number,
    muted?: boolean
  ): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_input_level", { kind, volume: volume ?? null, muted: muted ?? null })
      : mockBackend.setInputLevel(kind, volume, muted);
  },
  async toggleMicMute(): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("toggle_mic_mute") : mockBackend.toggleMicMute();
  },
  async setVoiceSwitch(sw: MicSwitch, enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_voice_switch", { sw, enabled })
      : mockBackend.setVoiceSwitch(sw, enabled);
  },
  async setNoiseReductionLevel(level: number): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_noise_reduction_level", { level })
      : mockBackend.setNoiseReductionLevel(level);
  },
  async setMicBoost(db: number): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("set_mic_boost", { db }) : mockBackend.setMicBoost(db);
  },
  async setDecoderMode(mode: DecoderMode): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_decoder_mode", { mode })
      : mockBackend.setDecoderMode(mode);
  },
  async setLightingEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_lighting_enabled", { enabled })
      : mockBackend.setLightingEnabled(enabled);
  },
  async setLightingColor(hex: string): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_lighting_color", { hex })
      : mockBackend.setLightingColor(hex);
  },
  async setLightingMode(mode: LightingMode): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_lighting_mode", { mode })
      : mockBackend.setLightingMode(mode);
  },
  async setAutoprofilesEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_autoprofiles_enabled", { enabled })
      : mockBackend.setAutoprofilesEnabled(enabled);
  },
  async upsertAutoprofileRule(rule: AutoProfileRule): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("upsert_autoprofile_rule", { rule })
      : mockBackend.upsertAutoprofileRule(rule);
  },
  async deleteAutoprofileRule(ruleId: string): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("delete_autoprofile_rule", { ruleId })
      : mockBackend.deleteAutoprofileRule(ruleId);
  },
  async moveAutoprofileRule(ruleId: string, delta: number): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("move_autoprofile_rule", { ruleId, delta })
      : mockBackend.moveAutoprofileRule(ruleId, delta);
  },
  async setHotkeys(bindings: HotkeyBindings): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_hotkeys", { bindings })
      : mockBackend.setHotkeys(bindings);
  },
  async setAutostart(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_autostart", { enabled })
      : mockBackend.setAutostart(enabled);
  },
  async setNotificationsEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_notifications_enabled", { enabled })
      : mockBackend.setNotificationsEnabled(enabled);
  },
  async openLogsFolder(): Promise<void> {
    return isTauriRuntime() ? invoke("open_logs_folder") : mockBackend.openLogsFolder();
  },
  async getDiagnosticReport(): Promise<string> {
    return isTauriRuntime()
      ? invoke("get_diagnostic_report")
      : mockBackend.getDiagnosticReport();
  },
  async exportLogsBundle(): Promise<string> {
    return isTauriRuntime() ? invoke("export_logs_bundle") : mockBackend.exportLogsBundle();
  },
  async subscribe(onChange: (snap: AppStateSnapshot) => void): Promise<() => void> {
    if (isTauriRuntime()) {
      const unlisten = await listen<AppStateSnapshot>(EVENT_STATE_CHANGED, (event) => {
        onChange(event.payload);
      });
      return unlisten;
    }
    return mockBackend.subscribe(onChange);
  },
  async subscribeChannelTestStep(
    onStep: (channel: string | null) => void
  ): Promise<() => void> {
    if (isTauriRuntime()) {
      const unlisten = await listen<string | null>(EVENT_CHANNEL_TEST_STEP, (event) => {
        onStep(event.payload ?? null);
      });
      return unlisten;
    }
    return mockBackend.subscribeChannelTestStep(onStep);
  },
};
