import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AppStateSnapshot,
  AudioFormatOption,
  AudioFormatPreset,
  AutoEqEntry,
  AutoProfileRule,
  ChannelLayout,
  CloseBehavior,
  CommandError,
  CrossfeedMode,
  DacFilter,
  DecoderMode,
  EqState,
  HotkeyBindings,
  InputKind,
  LightingMode,
  MicSwitch,
  OutputTarget,
  PeqBand,
  SbImportCandidate,
  SbImportScanResult,
  SbxEffect,
  SbxState,
  SmartVolumeMode,
  SoundProfile,
  SpeakerConnection,
  SpdifOutMode,
  TxtEqImportPreview,
} from "./types";
import { MOCK_AUTOEQ_CATALOG } from "../lib/autoeqMock";
import {
  clampPeqBand,
  computeAutoPreampDb,
  computePeqAutoPreampDb,
  flatPeqPreset,
  geq10ToPeq,
  padPeqBands,
  parseAutoEqTxtClient,
} from "../lib/eqMath";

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

function mkSbx(
  surr: number | null,
  cryst: number | null,
  bass: [number, number] | null,
  svm: [number, SmartVolumeMode] | null,
  dlg: number | null
): SbxState {
  return {
    surroundEnabled: surr !== null,
    surroundLevel: surr ?? 20,
    crystalizerEnabled: cryst !== null,
    crystalizerLevel: cryst ?? 30,
    bassEnabled: bass !== null,
    bassLevel: bass ? bass[0] : 20,
    bassXover: bass ? bass[1] : 80,
    smartVolumeEnabled: svm !== null,
    smartVolumeLevel: svm ? svm[0] : 0,
    smartVolumeMode: svm ? svm[1] : "normal",
    dialogPlusEnabled: dlg !== null,
    dialogPlusLevel: dlg ?? 0,
  };
}

const FLAT_SBX = mkSbx(null, null, null, null, null);
const HD560S_ENTRY = MOCK_AUTOEQ_CATALOG.find((e) => e.id === "sennheiser-hd-560s")!;

export const DEFAULT_HEADPHONES_QUICK_IDS = ["music", "gaming", "movie", "monitor-flat"];
export const DEFAULT_SPEAKERS_QUICK_IDS = ["music", "movie", "gaming", "night-mode"];

export const DEFAULT_BUILTIN_PROFILES: SoundProfile[] = [
  {
    id: "speakers-21-balanced",
    name: "Колонки 2.1 · Чистый баланс",
    builtin: true,
    category: "gear",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(null, 20, null, null, 15),
    eq: { enabled: true, preamp: -2, bands: [-1.5, -2.5, -3, -0.5, 0, 0.5, 1, 1, 1.5, 2] },
    recommendedOutput: "speakers",
    source: "curated",
  },
  {
    id: "speakers-21-cinema",
    name: "Колонки 2.1 · Кино и бас",
    builtin: true,
    category: "gear",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(35, 30, [20, 70], [25, "normal"], 55),
    eq: { enabled: true, preamp: -2.5, bands: [2.5, 1, -2.5, -0.5, 0, 0.5, 1.5, 1.5, 1, 0.5] },
    recommendedOutput: "speakers",
    source: "curated",
  },
  {
    id: "speakers-21-night",
    name: "Колонки 2.1 · Ночной",
    builtin: true,
    category: "gear",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(null, 15, null, [55, "night"], 65),
    eq: { enabled: true, preamp: -2, bands: [-5, -4.5, -3, -0.5, 0.5, 1.5, 2, 1.5, 0, -1] },
    recommendedOutput: "speakers",
    source: "curated",
  },
  {
    id: "open-back",
    name: "Открытые наушники",
    builtin: true,
    category: "gear",
    sbxMaster: false,
    scoutMode: false,
    sbx: structuredClone(FLAT_SBX),
    eq: { enabled: true, preamp: -3.5, bands: [3.5, 3, 1, 0, 0, 0, 0.5, -1, 0.5, 1.5] },
    recommendedOutput: "headphones",
    source: "curated",
  },
  {
    id: "closed-back",
    name: "Закрытые наушники",
    builtin: true,
    category: "gear",
    sbxMaster: false,
    scoutMode: false,
    sbx: structuredClone(FLAT_SBX),
    eq: { enabled: true, preamp: -2, bands: [0.5, -0.5, -2.5, -1.5, 0, 1, 2, 1.5, 0, 1] },
    recommendedOutput: "headphones",
    source: "curated",
  },
  {
    id: "iem",
    name: "IEM",
    builtin: true,
    category: "gear",
    sbxMaster: false,
    scoutMode: false,
    sbx: structuredClone(FLAT_SBX),
    eq: { enabled: true, preamp: -1.5, bands: [1.5, 1, -1, -0.5, 0, 0.5, 1, -1, 0.5, 1] },
    recommendedOutput: "headphones",
    source: "curated",
  },
  {
    id: "monitor-flat",
    name: "Монитор · Flat",
    builtin: true,
    category: "gear",
    sbxMaster: false,
    scoutMode: false,
    sbx: structuredClone(FLAT_SBX),
    eq: { enabled: true, preamp: 0, bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
    recommendedOutput: null,
    source: "curated",
  },
  {
    id: "music",
    name: "Музыка",
    builtin: true,
    category: "genres",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(null, 30, null, null, null),
    eq: { enabled: true, preamp: -1.5, bands: [1, 0.5, 0, 0, 0, 0.5, 1, 1.5, 1, 0.5] },
    source: "curated",
  },
  {
    id: "vocal-acoustic",
    name: "Вокал и акустика",
    builtin: true,
    category: "genres",
    sbxMaster: false,
    scoutMode: false,
    sbx: structuredClone(FLAT_SBX),
    eq: { enabled: true, preamp: -2.5, bands: [-1, -0.5, 0, 0.5, 1.5, 2.5, 2, 1, 1.5, 1] },
    source: "curated",
  },
  {
    id: "electronic",
    name: "Электроника",
    builtin: true,
    category: "genres",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(15, 35, [25, 80], null, null),
    eq: { enabled: true, preamp: -4, bands: [4, 3.5, 1.5, -1, -0.5, 0, 1, 2, 3, 2.5] },
    source: "curated",
  },
  {
    id: "hiphop-bass",
    name: "Хип-хоп и бас",
    builtin: true,
    category: "genres",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(null, 25, [30, 85], null, 20),
    eq: { enabled: true, preamp: -5, bands: [5, 4.5, 2, -1, -1, 0, 1, 1.5, 1.5, 1] },
    source: "curated",
  },
  {
    id: "rock-metal",
    name: "Рок и метал",
    builtin: true,
    category: "genres",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(null, 30, [15, 80], null, null),
    eq: { enabled: true, preamp: -3, bands: [2.5, 2, 0.5, -1.5, -1, 0.5, 2.5, 3, 2, 1.5] },
    source: "curated",
  },
  {
    id: "jazz-classical",
    name: "Джаз и классика",
    builtin: true,
    category: "genres",
    sbxMaster: false,
    scoutMode: false,
    sbx: structuredClone(FLAT_SBX),
    eq: { enabled: true, preamp: -2, bands: [1.5, 1, 0.5, 0, 0, 0.5, 1, 1, 1.5, 2] },
    source: "curated",
  },
  {
    id: "gaming",
    name: "Игры · FPS шаги",
    builtin: true,
    category: "gaming_cinema",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(34, 50, [20, 80], [15, "normal"], 40),
    eq: { enabled: true, preamp: -3, bands: [1, 0.5, 0, -1, 0, 1, 2, 3, 2, 1] },
    source: "curated",
  },
  {
    id: "movie",
    name: "Кино · IMAX",
    builtin: true,
    category: "gaming_cinema",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(65, 50, [35, 80], [40, "night"], 70),
    eq: { enabled: true, preamp: -1.5, bands: [1.5, 1, 0.5, 0, 0, 0.5, 1.5, 1, 0.5, 0] },
    source: "curated",
  },
  {
    id: "night-mode",
    name: "Ночной режим",
    builtin: true,
    category: "gaming_cinema",
    sbxMaster: true,
    scoutMode: false,
    sbx: mkSbx(null, 15, null, [60, "night"], 65),
    eq: { enabled: true, preamp: -2, bands: [-4, -3.5, -2, 0, 0.5, 1.5, 2, 1, -0.5, -1.5] },
    source: "curated",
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
  private deletedBuiltinIds = new Set<string>();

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
    const apoParam = params.get("apo");
    const opticalParam = params.get("optical") === "1";
    const optVolParam = params.get("opt_vol") === "1";
    const doubleEqParam = params.get("double_eq") === "1";
    const apoInstalled = apoParam === "ready" || apoParam === "connected" || doubleEqParam;
    const apoConnected = apoParam === "connected" || doubleEqParam;

    const initialProfile = structuredClone(
      DEFAULT_BUILTIN_PROFILES.find((p) => p.id === "music") ?? DEFAULT_BUILTIN_PROFILES[0]
    );
    const defaultPeq = doubleEqParam
      ? padPeqBands(structuredClone(HD560S_ENTRY.parametricEq))
      : flatPeqPreset();
    const initialPeqEnabled = doubleEqParam;

    this.state = {
      hid: {
        connection: disconnected ? "disconnected" : "connected",
        firmware: disconnected ? null : "2.1.250903.1324",
        serial: disconnected ? null : "2E006F435BX",
        output: opticalParam ? "speakers" : "headphones",
        directMode: doubleEqParam ? false : directMode,
        spdifMode: "off",
        dacFilter: "fast_min",
        sbxActive: initialProfile.sbxMaster,
        scoutActive: scoutMode,
        dsp: {
          sbx: initialProfile.sbx,
          eq: doubleEqParam
            ? { ...initialProfile.eq, enabled: true }
            : initialProfile.eq,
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
        isDefaultPlayback: true,
        lastFormatError: null,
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
        closeBehavior: "hide_to_tray",
        destroyOnClose: false,
        balance: 0,
        notificationsEnabled: true,
        speakerConnection: opticalParam ? "optical" : "line_out",
        restoreDirectOnHeadphones: false,
        softwareDsp: {
          enabled: apoConnected,
          peqEnabled: initialPeqEnabled,
          peq: defaultPeq,
          headphonesPeq: {
            enabled: initialPeqEnabled,
            peq: structuredClone(defaultPeq),
          },
          speakersPeq: {
            enabled: false,
            peq: flatPeqPreset(),
          },
          crossfeed: "off",
          opticalVolumeEnabled: optVolParam,
          opticalVolumeDb: optVolParam ? -14 : 0,
          opticalVolumeMuted: false,
        },
      },
      sbCommandRunning: sbConflict,
      profiles: structuredClone(DEFAULT_BUILTIN_PROFILES),
      activeProfileId: "music",
      headphonesProfileId: "music",
      speakersProfileId: "music",
      headphonesQuickIds: [...DEFAULT_HEADPHONES_QUICK_IDS],
      speakersQuickIds: [...DEFAULT_SPEAKERS_QUICK_IDS],
      deletedBuiltinCount: 0,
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
      softwareDspStatus: {
        apoInstalled,
        apoConnected,
        configPath: "C:\\Program Files\\EqualizerAPO\\config\\config.txt",
        activeDspPath: "C:\\Program Files\\EqualizerAPO\\config\\g6-renovation-dsp.txt",
        backupExists: apoConnected,
        opticalVolumeActive: apoConnected && opticalParam && optVolParam,
        lastWriteError: null,
        crossfeedBypassReason: null,
      },
      ...initial,
    };
    this.reconcileSoftwareDspStatus();
  }

  private reconcileSoftwareDspStatus(): void {
    const opticalActive = this.isOpticalActive();
    const dsp = this.state.outputMemory.softwareDsp;
    this.syncActivePeqMirror(this.state.hid.output);
    const sbxSurrLive =
      !this.state.hid.directMode &&
      !this.state.hid.scoutActive &&
      this.state.hid.sbxActive &&
      this.state.hid.dsp.sbx.surroundEnabled;
    this.state.softwareDspStatus.crossfeedBypassReason =
      this.state.hid.output === "speakers"
        ? "speakers"
        : this.state.audio.channels > 2
          ? "surround_layout"
          : sbxSurrLive
            ? "sbx_surround"
            : null;
    this.state.softwareDspStatus.opticalVolumeActive =
      this.state.softwareDspStatus.apoConnected &&
      dsp.enabled &&
      dsp.opticalVolumeEnabled &&
      opticalActive;
  }

  private ensureDspEditable(blockScout = false): void {
    if (this.state.hid.connection !== "connected") {
      throw {
        code: "ERR_HID_NOT_FOUND",
        message: "G6 control interface MI_04 not found",
      } satisfies CommandError;
    }
    if (this.state.hid.directMode) {
      throw {
        code: "ERR_DIRECT_MODE_ACTIVE",
        message: "Direct Mode is active — SBX, EQ, and Scout Mode are bypassed",
      } satisfies CommandError;
    }
    if (this.state.hid.output === "speakers" && this.state.hid.spdifMode === "direct") {
      throw {
        code: "ERR_SPDIF_DIRECT_ACTIVE",
        message: "S/PDIF Direct is active — hardware DSP is bypassed on optical out",
      } satisfies CommandError;
    }
    if (blockScout && this.state.hid.scoutActive) {
      throw {
        code: "ERR_SCOUT_MODE_ACTIVE",
        message: "Scout Mode temporarily suspends HW EQ and Surround",
      } satisfies CommandError;
    }
  }

  private reconcileEqMutualExclusion(): void {
    const out = this.state.hid.output;
    const hwBypassed =
      this.state.hid.directMode ||
      (out === "speakers" && this.state.hid.spdifMode === "direct");
    const apoReady =
      this.state.softwareDspStatus.apoConnected &&
      this.state.outputMemory.softwareDsp.enabled;
    const slot = this.getPeqSlot(out);
    if (!hwBypassed && apoReady && slot.enabled && this.state.hid.dsp.eq.enabled) {
      slot.enabled = false;
      this.syncActivePeqMirror(out);
    }
  }

  private getPeqSlot(output: OutputTarget) {
    const dsp = this.state.outputMemory.softwareDsp;
    if (output === "headphones") {
      if (!dsp.headphonesPeq) {
        dsp.headphonesPeq = {
          enabled: dsp.peqEnabled,
          peq: padPeqBands(structuredClone(dsp.peq)),
        };
      }
      return dsp.headphonesPeq;
    }
    if (!dsp.speakersPeq) {
      dsp.speakersPeq = {
        enabled: false,
        peq: flatPeqPreset(),
      };
    }
    return dsp.speakersPeq;
  }

  private syncActivePeqMirror(output: OutputTarget): void {
    const dsp = this.state.outputMemory.softwareDsp;
    const slot = this.getPeqSlot(output);
    dsp.peqEnabled = slot.enabled;
    dsp.peq = structuredClone(slot.peq);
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

  private perOutputDspMemory: Partial<Record<OutputTarget, { sbxMaster: boolean; scoutMode: boolean; sbx: SbxState; eq: EqState }>> = {};

  private clearActiveProfileForCurrentOutput(): void {
    this.state.activeProfileId = null;
    if (this.state.hid.output === "headphones") this.state.headphonesProfileId = null;
    else this.state.speakersProfileId = null;
  }

  private setActiveProfileForOutput(output: OutputTarget, id: string | null): void {
    this.state.activeProfileId = id;
    if (output === "headphones") this.state.headphonesProfileId = id;
    else this.state.speakersProfileId = id;
  }

  async setOutput(target: OutputTarget): Promise<AppStateSnapshot> {
    const prev = this.state.hid.output;
    if (prev !== target) {
      this.state.outputMemory[prev] = {
        volume: this.state.audio.volume,
        muted: this.state.audio.muted,
      };
      if (!this.state.hid.directMode) {
        this.perOutputDspMemory[prev] = {
          sbxMaster: this.state.hid.sbxActive,
          scoutMode: this.state.hid.scoutActive,
          sbx: structuredClone(this.state.hid.dsp.sbx),
          eq: structuredClone(this.state.hid.dsp.eq),
        };
      }
      const targetOptical =
        target === "speakers" &&
        (this.state.outputMemory.speakerConnection === "optical" ||
          this.state.hid.spdifMode === "direct");
      if (targetOptical && this.state.hid.directMode) {
        this.state.hid.directMode = false;
        if (prev === "headphones") {
          this.state.outputMemory.restoreDirectOnHeadphones = true;
        }
      }
      const restored = this.state.outputMemory[target];
      this.state.hid.output = target;
      if (
        target === "headphones" &&
        this.state.outputMemory.restoreDirectOnHeadphones &&
        !this.state.hid.directMode
      ) {
        this.state.outputMemory.restoreDirectOnHeadphones = false;
        this.state.hid.directMode = true;
      }
      this.state.audio.volume = restored.volume;
      this.state.audio.muted = restored.muted;
      const nextProfId =
        target === "headphones"
          ? this.state.headphonesProfileId
          : this.state.speakersProfileId;
      this.state.activeProfileId = nextProfId;
      const nextProf = nextProfId
        ? this.state.profiles.find((p) => p.id === nextProfId)
        : undefined;
      const nextSnap = nextProf
        ? {
            sbxMaster: nextProf.sbxMaster,
            scoutMode: nextProf.scoutMode,
            sbx: nextProf.sbx,
            eq: nextProf.eq,
          }
        : this.perOutputDspMemory[target];
      if (nextSnap) {
        this.state.hid.sbxActive = nextSnap.sbxMaster;
        this.state.hid.scoutActive = nextSnap.scoutMode;
        this.state.hid.dsp = {
          sbx: structuredClone(nextSnap.sbx),
          eq: structuredClone(nextSnap.eq),
        };
      }
      this.reconcileAudio();
      this.reconcileEqMutualExclusion();
      this.reconcileSoftwareDspStatus();
    }
    return this.emit();
  }

  async setDirectMode(enabled: boolean): Promise<AppStateSnapshot> {
    if (enabled && this.isOpticalActive()) {
      throw {
        code: "ERR_DIRECT_OPTICAL_CONFLICT",
        message: "Direct Mode is unavailable on Optical S/PDIF speakers",
      } satisfies CommandError;
    }
    this.state.hid.connection = "reconnecting";
    this.emit();
    await new Promise((r) => setTimeout(r, 120));
    this.state.hid.directMode = enabled;
    if (!enabled && this.state.hid.output === "headphones") {
      this.state.outputMemory.restoreDirectOnHeadphones = false;
    }
    this.reconcileAudio();
    if (!enabled) {
      this.reconcileEqMutualExclusion();
    }
    this.reconcileSoftwareDspStatus();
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
    if (mode === "direct" && this.state.hid.directMode) {
      this.state.hid.directMode = false;
    }
    this.state.hid.spdifMode = mode;
    if (mode === "direct") {
      this.state.outputMemory.speakerConnection = "optical";
    }
    this.reconcileAudio();
    if (mode === "off") {
      this.reconcileEqMutualExclusion();
    }
    this.reconcileSoftwareDspStatus();
    this.state.hid.connection = "connected";
    return this.emit();
  }

  async setSpeakerConnection(connection: SpeakerConnection): Promise<AppStateSnapshot> {
    this.state.outputMemory.speakerConnection = connection;
    if (connection === "line_out") {
      this.state.outputMemory.restoreDirectOnHeadphones = false;
      if (this.state.hid.spdifMode === "direct") {
        this.state.hid.spdifMode = "off";
      }
    }
    if (
      connection === "optical" &&
      this.state.hid.output === "speakers" &&
      this.state.hid.directMode
    ) {
      this.state.hid.directMode = false;
    }
    this.reconcileAudio();
    if (connection === "line_out") {
      this.reconcileEqMutualExclusion();
    }
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async setG6DefaultPlayback(): Promise<AppStateSnapshot> {
    this.state.audio.isDefaultPlayback = true;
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

  async setCloseBehavior(behavior: CloseBehavior): Promise<AppStateSnapshot> {
    this.state.outputMemory.closeBehavior = behavior;
    this.state.outputMemory.destroyOnClose = behavior === "unload_ui";
    return this.emit();
  }

  async setSbxMaster(enabled: boolean): Promise<AppStateSnapshot> {
    this.ensureDspEditable(false);
    if (enabled && this.state.hid.scoutActive) {
      this.state.hid.scoutActive = false;
    }
    this.state.hid.sbxActive = enabled;
    this.clearActiveProfileForCurrentOutput();
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async setScoutMode(enabled: boolean): Promise<AppStateSnapshot> {
    this.ensureDspEditable(false);
    this.state.hid.scoutActive = enabled;
    this.clearActiveProfileForCurrentOutput();
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async setSbxEffect(
    effect: SbxEffect,
    enabled?: boolean,
    level?: number
  ): Promise<AppStateSnapshot> {
    this.ensureDspEditable(effect === "surround");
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
    this.clearActiveProfileForCurrentOutput();
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async setSmartVolumeMode(mode: SmartVolumeMode): Promise<AppStateSnapshot> {
    this.ensureDspEditable(false);
    this.state.hid.dsp.sbx.smartVolumeMode = mode;
    this.clearActiveProfileForCurrentOutput();
    return this.emit();
  }

  async setBassXover(hz: number): Promise<AppStateSnapshot> {
    this.ensureDspEditable(false);
    this.state.hid.dsp.sbx.bassXover = Math.max(10, Math.min(300, Math.round(hz)));
    this.clearActiveProfileForCurrentOutput();
    return this.emit();
  }

  async setEqEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    this.ensureDspEditable(true);
    this.state.hid.dsp.eq.enabled = enabled;
    if (enabled) {
      const output = this.state.hid.output;
      this.getPeqSlot(output).enabled = false;
      this.syncActivePeqMirror(output);
    }
    this.clearActiveProfileForCurrentOutput();
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async setEqPreamp(db: number): Promise<AppStateSnapshot> {
    this.ensureDspEditable(true);
    this.state.hid.dsp.eq.preamp = clampDb(db);
    this.clearActiveProfileForCurrentOutput();
    return this.emit();
  }

  async setEqBand(bandIndex: number, db: number): Promise<AppStateSnapshot> {
    this.ensureDspEditable(true);
    if (bandIndex >= 0 && bandIndex < 10) {
      this.state.hid.dsp.eq.bands[bandIndex] = clampDb(db);
      this.clearActiveProfileForCurrentOutput();
    }
    return this.emit();
  }

  async resetEqFlat(): Promise<AppStateSnapshot> {
    this.ensureDspEditable(true);
    this.state.hid.dsp.eq.preamp = 0;
    this.state.hid.dsp.eq.bands = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    this.clearActiveProfileForCurrentOutput();
    return this.emit();
  }

  async autoPreamp(): Promise<AppStateSnapshot> {
    this.ensureDspEditable(true);
    this.state.hid.dsp.eq.preamp = computeAutoPreampDb(this.state.hid.dsp.eq.bands);
    this.clearActiveProfileForCurrentOutput();
    return this.emit();
  }

  async applyDspSnapshot(
    sbxMaster: boolean,
    scoutMode: boolean,
    sbx: SbxState,
    eq: EqState,
    profileId: string | null
  ): Promise<AppStateSnapshot> {
    const validId = profileId && this.state.profiles.some((p) => p.id === profileId) ? profileId : null;
    this.state.hid.sbxActive = sbxMaster;
    this.state.hid.scoutActive = scoutMode;
    this.state.hid.dsp = {
      sbx: structuredClone(sbx),
      eq: structuredClone(eq),
    };
    this.setActiveProfileForOutput(this.state.hid.output, validId);
    this.perOutputDspMemory[this.state.hid.output] = {
      sbxMaster,
      scoutMode,
      sbx: structuredClone(sbx),
      eq: structuredClone(eq),
    };
    return this.emit();
  }

  async applyProfile(profileId: string): Promise<AppStateSnapshot> {
    const prof = this.state.profiles.find((p) => p.id === profileId);
    if (!prof) {
      throw { code: "ERR_PROFILE_NOT_FOUND", message: "Profile not found" } satisfies CommandError;
    }
    this.setActiveProfileForOutput(this.state.hid.output, prof.id);
    this.state.hid.sbxActive = prof.sbxMaster;
    this.state.hid.scoutActive = prof.scoutMode;
    this.state.hid.dsp = {
      sbx: structuredClone(prof.sbx),
      eq: structuredClone(prof.eq),
    };
    this.perOutputDspMemory[this.state.hid.output] = {
      sbxMaster: prof.sbxMaster,
      scoutMode: prof.scoutMode,
      sbx: structuredClone(prof.sbx),
      eq: structuredClone(prof.eq),
    };
    const output = this.state.hid.output;
    const hwBypassed =
      this.state.hid.directMode ||
      (output === "speakers" && this.state.hid.spdifMode === "direct");
    const apoReady =
      this.state.softwareDspStatus.apoConnected &&
      this.state.outputMemory.softwareDsp.enabled;
    const slot = this.getPeqSlot(output);
    if (hwBypassed) {
      if (apoReady) {
        if (prof.parametricEq) {
          slot.peq = padPeqBands(structuredClone(prof.parametricEq));
          slot.enabled = true;
        } else {
          slot.peq = geq10ToPeq(prof.eq);
          slot.enabled = prof.eq.enabled;
        }
      } else if (prof.parametricEq) {
        slot.peq = padPeqBands(structuredClone(prof.parametricEq));
      }
    } else if (prof.parametricEq) {
      slot.peq = padPeqBands(structuredClone(prof.parametricEq));
      slot.enabled = apoReady;
      if (apoReady) {
        this.state.hid.dsp.eq.enabled = false;
      }
    } else {
      slot.enabled = false;
    }
    this.syncActivePeqMirror(output);
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async saveCustomProfile(name: string): Promise<AppStateSnapshot> {
    const trimmed = name.trim();
    if (!trimmed) {
      throw { code: "ERR_PROFILE_SAVE", message: "Profile name cannot be empty" } satisfies CommandError;
    }
    const lower = trimmed.toLowerCase();
    if (this.state.profiles.some((p) => p.name.trim().toLowerCase() === lower)) {
      throw {
        code: "ERR_PROFILE_SAVE",
        message: "A profile with this name already exists",
      } satisfies CommandError;
    }
    const slot = this.getPeqSlot(this.state.hid.output);
    const id = `custom-${Date.now()}`;
    this.state.profiles.push({
      id,
      name: trimmed,
      builtin: false,
      category: "custom",
      sbxMaster: this.state.hid.sbxActive,
      scoutMode: this.state.hid.scoutActive,
      sbx: structuredClone(this.state.hid.dsp.sbx),
      eq: structuredClone(this.state.hid.dsp.eq),
      parametricEq: slot.enabled ? structuredClone(slot.peq) : null,
      source: "user",
    });
    this.setActiveProfileForOutput(this.state.hid.output, id);
    const listKey =
      this.state.hid.output === "speakers" ? "speakersQuickIds" : "headphonesQuickIds";
    if (!this.state[listKey].includes(id)) {
      this.state[listKey].push(id);
    }
    return this.emit();
  }

  async deleteProfile(profileId: string): Promise<AppStateSnapshot> {
    const idx = this.state.profiles.findIndex((p) => p.id === profileId);
    if (idx < 0) {
      throw { code: "ERR_PROFILE_DELETE", message: "Profile not found" } satisfies CommandError;
    }
    const [removed] = this.state.profiles.splice(idx, 1);
    if (removed.builtin) {
      this.deletedBuiltinIds.add(removed.id);
      this.state.deletedBuiltinCount = this.deletedBuiltinIds.size;
    }
    this.state.headphonesQuickIds = this.state.headphonesQuickIds.filter((id) => id !== profileId);
    this.state.speakersQuickIds = this.state.speakersQuickIds.filter((id) => id !== profileId);
    if (this.state.activeProfileId === profileId) {
      this.state.activeProfileId = null;
    }
    if (this.state.headphonesProfileId === profileId) {
      this.state.headphonesProfileId = null;
    }
    if (this.state.speakersProfileId === profileId) {
      this.state.speakersProfileId = null;
    }
    return this.emit();
  }

  async renameProfile(profileId: string, name: string): Promise<AppStateSnapshot> {
    const trimmed = name.trim();
    if (!trimmed) {
      throw { code: "ERR_PROFILE_RENAME", message: "Profile name cannot be empty" } satisfies CommandError;
    }
    if (trimmed.length > 64) {
      throw { code: "ERR_PROFILE_RENAME", message: "Profile name is too long" } satisfies CommandError;
    }
    const lower = trimmed.toLowerCase();
    if (
      this.state.profiles.some(
        (p) => p.id !== profileId && p.name.trim().toLowerCase() === lower
      )
    ) {
      throw {
        code: "ERR_PROFILE_RENAME",
        message: "A profile with this name already exists",
      } satisfies CommandError;
    }
    const target = this.state.profiles.find((p) => p.id === profileId);
    if (!target) {
      throw { code: "ERR_PROFILE_RENAME", message: "Profile not found" } satisfies CommandError;
    }
    target.name = trimmed;
    target.customName = true;
    return this.emit();
  }

  async setProfilePinned(
    output: OutputTarget,
    profileId: string,
    pinned: boolean
  ): Promise<AppStateSnapshot> {
    if (!this.state.profiles.some((p) => p.id === profileId)) {
      throw { code: "ERR_PROFILE_PIN", message: "Profile not found" } satisfies CommandError;
    }
    const listKey = output === "speakers" ? "speakersQuickIds" : "headphonesQuickIds";
    const list = this.state[listKey];
    if (pinned) {
      if (!list.includes(profileId)) list.push(profileId);
    } else {
      this.state[listKey] = list.filter((id) => id !== profileId);
    }
    return this.emit();
  }

  async reorderQuickProfiles(
    output: OutputTarget,
    profileIds: string[]
  ): Promise<AppStateSnapshot> {
    const seen = new Set<string>();
    const next: string[] = [];
    for (const id of profileIds) {
      if (!this.state.profiles.some((p) => p.id === id)) {
        throw { code: "ERR_PROFILE_REORDER", message: "Profile not found" } satisfies CommandError;
      }
      if (!seen.has(id)) {
        seen.add(id);
        next.push(id);
      }
    }
    const listKey = output === "speakers" ? "speakersQuickIds" : "headphonesQuickIds";
    this.state[listKey] = next;
    return this.emit();
  }

  async restoreBuiltinProfiles(): Promise<AppStateSnapshot> {
    this.deletedBuiltinIds.clear();
    this.state.deletedBuiltinCount = 0;
    for (const builtin of DEFAULT_BUILTIN_PROFILES) {
      if (!this.state.profiles.some((p) => p.id === builtin.id)) {
        this.state.profiles.push(structuredClone(builtin));
      }
    }
    return this.emit();
  }

  async getAutoeqCatalog(): Promise<AutoEqEntry[]> {
    return structuredClone(MOCK_AUTOEQ_CATALOG);
  }

  async importAutoeqProfile(entryId: string, applyNow: boolean): Promise<AppStateSnapshot> {
    const entry = MOCK_AUTOEQ_CATALOG.find((e) => e.id === entryId);
    if (!entry) {
      throw { code: "ERR_AUTOEQ_NOT_FOUND", message: "AutoEQ model not found" } satisfies CommandError;
    }
    const finalName = resolveImportName(
      this.state.profiles.map((p) => p.name),
      entry.name
    );
    const id = `autoeq-${entry.id}-${this.state.profiles.length + 1}`;
    this.state.profiles.push({
      id,
      name: finalName,
      builtin: false,
      category: "gear",
      sbxMaster: false,
      scoutMode: false,
      sbx: structuredClone(FLAT_SBX),
      eq: structuredClone(entry.eq),
      parametricEq: structuredClone(entry.parametricEq),
      recommendedOutput: "headphones",
      source: entry.source,
    });
    const listKey =
      this.state.hid.output === "speakers" ? "speakersQuickIds" : "headphonesQuickIds";
    if (!this.state[listKey].includes(id)) {
      this.state[listKey].push(id);
    }
    if (applyNow) {
      return this.applyProfile(id);
    }
    return this.emit();
  }

  async previewEqTxt(name: string, content: string): Promise<TxtEqImportPreview> {
    try {
      return parseAutoEqTxtClient(name, content);
    } catch (e) {
      throw {
        code: "ERR_TXT_IMPORT",
        message: e instanceof Error ? e.message : String(e),
      } satisfies CommandError;
    }
  }

  async importEqTxt(name: string, content: string, applyNow: boolean): Promise<AppStateSnapshot> {
    const preview = await this.previewEqTxt(name, content);
    const finalName = resolveImportName(
      this.state.profiles.map((p) => p.name),
      preview.name
    );
    const id = `txt-${this.state.profiles.length + 1}`;
    this.state.profiles.push({
      id,
      name: finalName,
      builtin: false,
      category: "custom",
      sbxMaster: false,
      scoutMode: false,
      sbx: structuredClone(FLAT_SBX),
      eq: structuredClone(preview.eq),
      parametricEq: preview.parametricEq ? structuredClone(preview.parametricEq) : null,
      recommendedOutput: "headphones",
      source: "txt_import",
    });
    const listKey =
      this.state.hid.output === "speakers" ? "speakersQuickIds" : "headphonesQuickIds";
    if (!this.state[listKey].includes(id)) {
      this.state[listKey].push(id);
    }
    if (applyNow) {
      return this.applyProfile(id);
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
    const listKey =
      this.state.hid.output === "speakers" ? "speakersQuickIds" : "headphonesQuickIds";
    for (const item of items) {
      const existing = this.state.profiles.map((p) => p.name);
      const finalName = resolveImportName(existing, item.name);
      const id = `import-${this.state.profiles.length + 1}`;
      this.state.profiles.push({
        id,
        name: finalName,
        builtin: false,
        category: "custom",
        sbxMaster: item.kind === "sbx_profile" ? (item.sbxMaster ?? true) : false,
        scoutMode: item.kind === "sbx_profile" ? (item.scoutMode ?? false) : false,
        sbx: item.sbx ? structuredClone(item.sbx) : structuredClone(DEFAULT_BUILTIN_PROFILES[0].sbx),
        eq: item.eq
          ? structuredClone(item.eq)
          : { enabled: false, preamp: 0, bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
        source: "sb_command",
      });
      if (!this.state[listKey].includes(id)) {
        this.state[listKey].push(id);
      }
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

  async refreshSoftwareDspStatus(): Promise<AppStateSnapshot> {
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async connectEqualizerApo(): Promise<AppStateSnapshot> {
    if (!this.state.softwareDspStatus.apoInstalled) {
      throw {
        code: "ERR_APO_NOT_FOUND",
        message: "Equalizer APO config.txt not found",
      } satisfies CommandError;
    }
    this.state.softwareDspStatus.apoConnected = true;
    this.state.softwareDspStatus.backupExists = true;
    this.state.outputMemory.softwareDsp.enabled = true;
    if (this.getPeqSlot(this.state.hid.output).enabled && !this.state.hid.directMode) {
      this.state.hid.dsp.eq.enabled = false;
    }
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async disconnectEqualizerApo(): Promise<AppStateSnapshot> {
    this.state.softwareDspStatus.apoConnected = false;
    this.state.outputMemory.softwareDsp.enabled = false;
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async openEqualizerApoSite(): Promise<void> {}

  async setSoftwareDspEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.outputMemory.softwareDsp.enabled = enabled;
    if (enabled && this.state.softwareDspStatus.apoConnected) {
      if (this.getPeqSlot(this.state.hid.output).enabled && !this.state.hid.directMode) {
        this.state.hid.dsp.eq.enabled = false;
      }
    }
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async setSoftwarePeqEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    const output = this.state.hid.output;
    this.getPeqSlot(output).enabled = enabled;
    const apoReady =
      this.state.softwareDspStatus.apoConnected &&
      this.state.outputMemory.softwareDsp.enabled;
    if (enabled && apoReady && !this.state.hid.directMode) {
      this.state.hid.dsp.eq.enabled = false;
    }
    this.syncActivePeqMirror(output);
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async setSoftwarePeqPreamp(db: number): Promise<AppStateSnapshot> {
    const clean = Number.isFinite(db) ? Math.round(Math.max(-12, Math.min(12, db)) * 10) / 10 : 0;
    const output = this.state.hid.output;
    this.getPeqSlot(output).peq.preamp = clean === 0 ? 0 : clean;
    this.syncActivePeqMirror(output);
    return this.emit();
  }

  async setSoftwarePeqBand(bandIndex: number, band: PeqBand): Promise<AppStateSnapshot> {
    if (bandIndex >= 0 && bandIndex < 10) {
      const output = this.state.hid.output;
      const slot = this.getPeqSlot(output);
      slot.peq = padPeqBands(slot.peq);
      slot.peq.bands[bandIndex] = clampPeqBand(band);
      this.syncActivePeqMirror(output);
    }
    return this.emit();
  }

  async resetSoftwarePeqFlat(): Promise<AppStateSnapshot> {
    const output = this.state.hid.output;
    const slot = this.getPeqSlot(output);
    const peq = padPeqBands(slot.peq);
    peq.preamp = 0;
    peq.bands = peq.bands.map((b) => ({ ...b, gainDb: 0 }));
    slot.peq = peq;
    this.syncActivePeqMirror(output);
    return this.emit();
  }

  async autoSoftwarePeqPreamp(): Promise<AppStateSnapshot> {
    const output = this.state.hid.output;
    const slot = this.getPeqSlot(output);
    slot.peq.preamp = computePeqAutoPreampDb(slot.peq);
    this.syncActivePeqMirror(output);
    return this.emit();
  }

  async loadSoftwarePeqFromProfile(profileId: string): Promise<AppStateSnapshot> {
    const prof = this.state.profiles.find((p) => p.id === profileId);
    if (!prof || !prof.parametricEq) {
      throw {
        code: "ERR_PROFILE_NO_PEQ",
        message: "Selected profile does not contain parametric EQ data",
      } satisfies CommandError;
    }
    const output = this.state.hid.output;
    this.getPeqSlot(output).peq = padPeqBands(structuredClone(prof.parametricEq));
    this.syncActivePeqMirror(output);
    return this.emit();
  }

  async resetAllToDefaults(): Promise<AppStateSnapshot> {
    this.deletedBuiltinIds.clear();
    this.perOutputDspMemory = {};
    this.state.deletedBuiltinCount = 0;
    this.state.profiles = structuredClone(DEFAULT_BUILTIN_PROFILES);
    this.state.activeProfileId = null;
    this.state.headphonesProfileId = null;
    this.state.speakersProfileId = null;
    this.state.headphonesQuickIds = [...DEFAULT_HEADPHONES_QUICK_IDS];
    this.state.speakersQuickIds = [...DEFAULT_SPEAKERS_QUICK_IDS];
    this.state.hid.directMode = false;
    this.state.hid.spdifMode = "off";
    this.state.hid.dacFilter = "fast_min";
    this.state.hid.decoderMode = "normal";
    this.state.hid.sbxActive = false;
    this.state.hid.scoutActive = false;
    this.state.hid.dsp = {
      sbx: structuredClone(FLAT_SBX),
      eq: { enabled: false, preamp: 0, bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
    };
    this.state.audio.balance = 0;
    const preservedSpeakerConnection = this.state.outputMemory.speakerConnection;
    const flatPeq = flatPeqPreset();
    this.state.outputMemory = {
      headphones: { volume: 30, muted: false },
      speakers: { volume: 40, muted: false },
      closeBehavior: "hide_to_tray",
      destroyOnClose: false,
      balance: 0,
      notificationsEnabled: true,
      speakerConnection: preservedSpeakerConnection,
      restoreDirectOnHeadphones: false,
      softwareDsp: {
        enabled: false,
        peqEnabled: false,
        peq: flatPeq,
        headphonesPeq: {
          enabled: false,
          peq: structuredClone(flatPeq),
        },
        speakersPeq: {
          enabled: false,
          peq: flatPeqPreset(),
        },
        crossfeed: "off",
        opticalVolumeEnabled: false,
        opticalVolumeDb: 0,
        opticalVolumeMuted: false,
      },
    };
    this.state.autoprofiles = {
      enabled: true,
      rules: [],
      hotkeys: {
        toggleOutput: "Ctrl+Alt+O",
        toggleDirect: "Ctrl+Alt+D",
        toggleMicMute: "Ctrl+Alt+M",
      },
    };
    this.state.hotkeyErrors = [];
    this.reconcileAudio();
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async setCrossfeedMode(mode: CrossfeedMode): Promise<AppStateSnapshot> {
    this.state.outputMemory.softwareDsp.crossfeed = mode;
    return this.emit();
  }

  async setOpticalVolumeEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    this.state.outputMemory.softwareDsp.opticalVolumeEnabled = enabled;
    this.reconcileSoftwareDspStatus();
    return this.emit();
  }

  async setOpticalVolumeLevel(db: number, muted?: boolean): Promise<AppStateSnapshot> {
    const clean = Number.isFinite(db) ? Math.round(Math.max(-60, Math.min(0, db)) * 10) / 10 : 0;
    this.state.outputMemory.softwareDsp.opticalVolumeDb = clean === 0 ? 0 : clean;
    if (muted !== undefined) {
      this.state.outputMemory.softwareDsp.opticalVolumeMuted = muted;
    }
    this.reconcileSoftwareDspStatus();
    return this.emit();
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
  async setG6DefaultPlayback(): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_g6_default_playback")
      : mockBackend.setG6DefaultPlayback();
  },
  async playChannelTest(): Promise<void> {
    return isTauriRuntime() ? invoke("play_channel_test") : mockBackend.playChannelTest();
  },
  async setCloseBehavior(behavior: CloseBehavior): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_close_behavior", { behavior })
      : mockBackend.setCloseBehavior(behavior);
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
  async autoPreamp(): Promise<AppStateSnapshot> {
    return isTauriRuntime() ? invoke("auto_preamp") : mockBackend.autoPreamp();
  },
  async applyDspSnapshot(
    sbxMaster: boolean,
    scoutMode: boolean,
    sbx: SbxState,
    eq: EqState,
    profileId: string | null
  ): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("apply_dsp_snapshot", {
          sbxMaster,
          scoutMode,
          sbx,
          eq,
          profileId,
        })
      : mockBackend.applyDspSnapshot(sbxMaster, scoutMode, sbx, eq, profileId);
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
  async renameProfile(profileId: string, name: string): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("rename_profile", { profileId, name })
      : mockBackend.renameProfile(profileId, name);
  },
  async setProfilePinned(
    output: OutputTarget,
    profileId: string,
    pinned: boolean
  ): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_profile_pinned", { output, profileId, pinned })
      : mockBackend.setProfilePinned(output, profileId, pinned);
  },
  async reorderQuickProfiles(
    output: OutputTarget,
    profileIds: string[]
  ): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("reorder_quick_profiles", { output, profileIds })
      : mockBackend.reorderQuickProfiles(output, profileIds);
  },
  async restoreBuiltinProfiles(): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("restore_builtin_profiles")
      : mockBackend.restoreBuiltinProfiles();
  },
  async getAutoeqCatalog(): Promise<AutoEqEntry[]> {
    return isTauriRuntime() ? invoke("get_autoeq_catalog") : mockBackend.getAutoeqCatalog();
  },
  async importAutoeqProfile(entryId: string, applyNow: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("import_autoeq_profile", { entryId, applyNow })
      : mockBackend.importAutoeqProfile(entryId, applyNow);
  },
  async previewEqTxt(name: string, content: string): Promise<TxtEqImportPreview> {
    return isTauriRuntime()
      ? invoke("preview_eq_txt", { name, content })
      : mockBackend.previewEqTxt(name, content);
  },
  async importEqTxt(name: string, content: string, applyNow: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("import_eq_txt", { name, content, applyNow })
      : mockBackend.importEqTxt(name, content, applyNow);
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
  async refreshSoftwareDspStatus(): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("refresh_software_dsp_status")
      : mockBackend.refreshSoftwareDspStatus();
  },
  async connectEqualizerApo(): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("connect_equalizer_apo")
      : mockBackend.connectEqualizerApo();
  },
  async disconnectEqualizerApo(): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("disconnect_equalizer_apo")
      : mockBackend.disconnectEqualizerApo();
  },
  async openEqualizerApoSite(): Promise<void> {
    return isTauriRuntime()
      ? invoke("open_equalizer_apo_site")
      : mockBackend.openEqualizerApoSite();
  },
  async setSoftwareDspEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_software_dsp_enabled", { enabled })
      : mockBackend.setSoftwareDspEnabled(enabled);
  },
  async setSoftwarePeqEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_software_peq_enabled", { enabled })
      : mockBackend.setSoftwarePeqEnabled(enabled);
  },
  async setSoftwarePeqPreamp(db: number): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_software_peq_preamp", { db })
      : mockBackend.setSoftwarePeqPreamp(db);
  },
  async setSoftwarePeqBand(bandIndex: number, band: PeqBand): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_software_peq_band", { bandIndex, band })
      : mockBackend.setSoftwarePeqBand(bandIndex, band);
  },
  async resetSoftwarePeqFlat(): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("reset_software_peq_flat")
      : mockBackend.resetSoftwarePeqFlat();
  },
  async autoSoftwarePeqPreamp(): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("auto_software_peq_preamp")
      : mockBackend.autoSoftwarePeqPreamp();
  },
  async loadSoftwarePeqFromProfile(profileId: string): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("load_software_peq_from_profile", { profileId })
      : mockBackend.loadSoftwarePeqFromProfile(profileId);
  },
  async setCrossfeedMode(mode: CrossfeedMode): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_crossfeed_mode", { mode })
      : mockBackend.setCrossfeedMode(mode);
  },
  async setOpticalVolumeEnabled(enabled: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_optical_volume_enabled", { enabled })
      : mockBackend.setOpticalVolumeEnabled(enabled);
  },
  async setOpticalVolumeLevel(db: number, muted?: boolean): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("set_optical_volume_level", { db, muted: muted ?? null })
      : mockBackend.setOpticalVolumeLevel(db, muted);
  },
  async resetAllToDefaults(): Promise<AppStateSnapshot> {
    return isTauriRuntime()
      ? invoke("reset_all_to_defaults")
      : mockBackend.resetAllToDefaults();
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
