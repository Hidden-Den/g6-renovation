import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import {
  DEFAULT_BUILTIN_PROFILES,
  DEFAULT_HEADPHONES_QUICK_IDS,
  DEFAULT_SPEAKERS_QUICK_IDS,
  g6Api,
  isTauriRuntime,
  normalizeCommandError,
} from "./api/g6";
import type {
  AppStateSnapshot,
  AutoEqEntry,
  AutoProfileRule,
  ChannelLayout,
  CloseBehavior,
  CommandError,
  CrossfeedMode,
  DacFilter,
  DecoderMode,
  DspAbSlot,
  HotkeyBindings,
  InputKind,
  MicSwitch,
  NavTab,
  OutputTarget,
  PeqBand,
  SbImportCandidate,
  SbImportScanResult,
  SbxEffect,
  SmartVolumeMode,
  SpeakerConnection,
  SpdifOutMode,
} from "./api/types";
import { AutoRuleDialog } from "./components/AutoRuleDialog";
import { CommandPalette, type PaletteAction } from "./components/CommandPalette";
import { ConflictBanner } from "./components/ConflictBanner";
import { ErrorToast } from "./components/ErrorToast";
import { PresetCatalogDialog, type CatalogTab } from "./components/PresetCatalogDialog";
import { Sidebar } from "./components/Sidebar";
import { Titlebar } from "./components/Titlebar";
import { detectInitialLocale, saveLocale, translate, type I18nKey, type Locale } from "./i18n";
import type { ChainPillAction } from "./lib/signalChain";
import { applyThemeMode, loadThemeMode, type ThemeMode } from "./lib/theme";
import {
  applyZoomValue,
  readInitialZoom,
  ZOOM_STEP_BUTTON,
  ZOOM_STEP_WHEEL,
} from "./lib/zoom";
import { AutoProfilesView } from "./views/AutoProfilesView";
import { DeviceView } from "./views/DeviceView";
import { MixerView } from "./views/MixerView";
import { OutputView } from "./views/OutputView";
import { SettingsView } from "./views/SettingsView";
import { SoundView, type EqViewMode } from "./views/SoundView";

const SIDEBAR_STORAGE_KEY = "app_sidebar_width";
const SIDEBAR_DEFAULT = 264;
const SIDEBAR_MIN = 252;
const SIDEBAR_MAX = 340;

function clampSidebarWidth(w: number): number {
  const maxAllowed =
    typeof window !== "undefined"
      ? Math.max(
          SIDEBAR_MIN,
          Math.min(SIDEBAR_MAX, window.innerWidth - 740, Math.floor(window.innerWidth * 0.38))
        )
      : SIDEBAR_MAX;
  return Math.round(Math.min(maxAllowed, Math.max(SIDEBAR_MIN, w)));
}

function readInitialSidebarWidth(): number {
  try {
    const raw = parseFloat(localStorage.getItem(SIDEBAR_STORAGE_KEY) || "");
    if (Number.isFinite(raw)) return clampSidebarWidth(raw);
  } catch {
    // ignore storage errors
  }
  return SIDEBAR_DEFAULT;
}

function readInitialTab(): NavTab {
  if (typeof window !== "undefined") {
    const tab = new URLSearchParams(window.location.search).get("tab");
    if (
      tab === "output" ||
      tab === "sound" ||
      tab === "mixer" ||
      tab === "device" ||
      tab === "auto" ||
      tab === "settings"
    ) {
      return tab;
    }
  }
  return "output";
}

const INITIAL_STATE: AppStateSnapshot = {
  hid: {
    connection: "disconnected",
    firmware: null,
    serial: null,
    output: "headphones",
    directMode: false,
    spdifMode: "off",
    dacFilter: "fast_min",
    sbxActive: false,
    scoutActive: false,
    dsp: {
      sbx: {
        surroundEnabled: false,
        surroundLevel: 0,
        crystalizerEnabled: false,
        crystalizerLevel: 0,
        bassEnabled: false,
        bassLevel: 0,
        bassXover: 80,
        smartVolumeEnabled: false,
        smartVolumeLevel: 0,
        smartVolumeMode: "normal",
        dialogPlusEnabled: false,
        dialogPlusLevel: 0,
      },
      eq: {
        enabled: false,
        preamp: 0,
        bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
      },
    },
    decoderMode: "normal",
    lighting: {
      enabled: false,
      mode: "off",
      color: { r: 255, g: 255, b: 255 },
    },
    voice: {
      noiseReductionEnabled: false,
      noiseReductionLevel: 0,
      smartVolumeEnabled: false,
      aecEnabled: false,
      micBoostDb: 0,
      voiceClarityActive: false,
    },
  },
  audio: {
    endpointFound: false,
    endpointName: null,
    volume: 50,
    muted: false,
    balance: 0,
    format: "pcm24_48",
    channelLayout: "stereo",
    sampleRate: 48000,
    bitsPerSample: 24,
    channels: 2,
    supportedFormats: [],
    supportedChannelLayouts: ["stereo", "surround51", "surround71"],
    inputs: [
      { kind: "external_mic", status: "unavailable", endpointName: null, volume: 0, muted: false },
      { kind: "line_in", status: "unavailable", endpointName: null, volume: 0, muted: false },
      { kind: "spdif_in", status: "unavailable", endpointName: null, volume: 0, muted: false },
      { kind: "mic_monitoring", status: "unavailable", endpointName: null, volume: 0, muted: false },
    ],
    micMuted: false,
    micControlAvailable: false,
    isDefaultPlayback: true,
    lastFormatError: null,
  },
  outputMemory: {
    headphones: { volume: 30, muted: false },
    speakers: { volume: 40, muted: false },
    closeBehavior: "hide_to_tray",
    destroyOnClose: false,
    balance: 0,
    notificationsEnabled: true,
    speakerConnection: "line_out",
    softwareDsp: {
      enabled: false,
      peqEnabled: false,
      peq: {
        preamp: 0,
        bands: [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000].map((freqHz) => ({
          filterType: "PK" as const,
          freqHz,
          gainDb: 0,
          q: 1.41,
        })),
      },
      headphonesPeq: {
        enabled: false,
        peq: {
          preamp: 0,
          bands: [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000].map((freqHz) => ({
            filterType: "PK" as const,
            freqHz,
            gainDb: 0,
            q: 1.41,
          })),
        },
      },
      speakersPeq: {
        enabled: false,
        peq: {
          preamp: 0,
          bands: [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000].map((freqHz) => ({
            filterType: "PK" as const,
            freqHz,
            gainDb: 0,
            q: 1.41,
          })),
        },
      },
      crossfeed: "off",
      opticalVolumeEnabled: false,
      opticalVolumeDb: 0,
      opticalVolumeMuted: false,
    },
  },
  sbCommandRunning: false,
  profiles: DEFAULT_BUILTIN_PROFILES,
  activeProfileId: null,
  headphonesProfileId: null,
  speakersProfileId: null,
  headphonesQuickIds: DEFAULT_HEADPHONES_QUICK_IDS,
  speakersQuickIds: DEFAULT_SPEAKERS_QUICK_IDS,
  deletedBuiltinCount: 0,
  autoprofiles: {
    enabled: true,
    rules: [],
    hotkeys: {
      toggleOutput: "Ctrl+Alt+O",
      toggleDirect: "Ctrl+Alt+D",
      toggleMicMute: "Ctrl+Alt+M",
    },
  },
  autostartEnabled: false,
  hotkeyErrors: [],
  softwareDspStatus: {
    apoInstalled: false,
    apoConnected: false,
    configPath: "C:\\Program Files\\EqualizerAPO\\config\\config.txt",
    activeDspPath: "",
    backupExists: false,
    opticalVolumeActive: false,
    lastWriteError: null,
    crossfeedBypassReason: null,
  },
};

function readInitialEqMode(): EqViewMode {
  if (typeof window !== "undefined") {
    return new URLSearchParams(window.location.search).get("peq") === "1" ? "peq" : "hardware";
  }
  return "hardware";
}

function readInitialCatalogState(): { open: boolean; tab: CatalogTab } {
  if (typeof window !== "undefined") {
    const params = new URLSearchParams(window.location.search);
    if (params.get("import") === "1") return { open: true, tab: "sb" };
    const cat = params.get("catalog");
    if (cat === "curated" || cat === "autoeq" || cat === "sb" || cat === "txt") {
      return { open: true, tab: cat };
    }
    if (cat === "1") return { open: true, tab: "curated" };
  }
  return { open: false, tab: "curated" };
}

function readInitialRuleModalOpen(): boolean {
  if (typeof window !== "undefined") {
    return new URLSearchParams(window.location.search).get("rule_modal") === "1";
  }
  return false;
}

function readInitialDemoError(): CommandError | null {
  if (!isTauriRuntime() && typeof window !== "undefined") {
    if (new URLSearchParams(window.location.search).get("demo_error") === "1") {
      return {
        code: "ERR_SPDIF_UNSUPPORTED",
        message: "S/PDIF Stereo Mix is not supported over MI_04 HID",
      };
    }
  }
  return null;
}

export function App() {
  const [locale, setLocaleState] = useState<Locale>(detectInitialLocale);
  const [theme, setThemeState] = useState<ThemeMode>(loadThemeMode);
  const [zoom, setZoomState] = useState<number>(readInitialZoom);
  const [zoomToast, setZoomToast] = useState<number | null>(null);
  const [activeTab, setActiveTab] = useState<NavTab>(readInitialTab);
  const [state, setState] = useState<AppStateSnapshot>(
    () => g6Api.getInitialStateSync() ?? INITIAL_STATE
  );
  const [busyCount, setBusyCount] = useState(0);
  const busy = busyCount > 0;
  const busyCountRef = useRef(0);
  const beginBusy = useCallback(() => {
    busyCountRef.current += 1;
    setBusyCount(busyCountRef.current);
  }, []);
  const endBusy = useCallback(() => {
    busyCountRef.current = Math.max(0, busyCountRef.current - 1);
    setBusyCount(busyCountRef.current);
  }, []);
  const [draftResetToken, setDraftResetToken] = useState(0);
  const bumpDraftReset = useCallback(() => {
    setDraftResetToken((n) => n + 1);
  }, []);
  const [testingChannels, setTestingChannels] = useState(false);
  const [testingChannel, setTestingChannel] = useState<string | null>(null);
  const [bannerDismissed, setBannerDismissed] = useState(false);
  const [errorToast, setErrorToast] = useState<CommandError | null>(readInitialDemoError);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const initialCatalog = useMemo(() => readInitialCatalogState(), []);
  const [catalogOpen, setCatalogOpen] = useState<boolean>(initialCatalog.open);
  const [catalogTab, setCatalogTab] = useState<CatalogTab>(initialCatalog.tab);
  const [eqMode, setEqMode] = useState<EqViewMode>(readInitialEqMode);
  const explicitEqModeParam = useMemo(() => {
    if (typeof window === "undefined") return false;
    return new URLSearchParams(window.location.search).has("peq");
  }, []);
  const prevHwBypassedRef = useRef<boolean | null>(null);
  const [autoeqCatalog, setAutoeqCatalog] = useState<AutoEqEntry[]>([]);
  const [abSlots, setAbSlots] = useState<
    Record<OutputTarget, { slot: "a" | "b"; a: DspAbSlot | null; b: DspAbSlot | null }>
  >({
    headphones: { slot: "a", a: null, b: null },
    speakers: { slot: "a", a: null, b: null },
  });
  const abSlotsRef = useRef(abSlots);
  abSlotsRef.current = abSlots;
  const activeAbSlot = abSlots[state.hid.output].slot;
  const [importLoading, setImportLoading] = useState(false);
  const [importing, setImporting] = useState(false);
  const [importScan, setImportScan] = useState<SbImportScanResult | null>(null);
  const [ruleDialogOpen, setRuleDialogOpen] = useState<boolean>(readInitialRuleModalOpen);
  const [editingRule, setEditingRule] = useState<AutoProfileRule | null>(null);

  // Resizable sidebar + cursor-tracking edge glow
  const [sidebarWidth, setSidebarWidth] = useState<number>(readInitialSidebarWidth);
  const [edgeActive, setEdgeActive] = useState(false);
  const splitShellRef = useRef<HTMLDivElement>(null);
  const dragStartRef = useRef<{ x: number; w: number } | null>(null);
  const zoomToastTimerRef = useRef<number | null>(null);
  const volumeSeqRef = useRef(0);
  const opticalVolSeqRef = useRef(0);
  const dspSeqMapRef = useRef<Map<string, number>>(new Map());
  const balanceSeqRef = useRef(0);
  const nrSeqRef = useRef(0);
  const inputSeqRef = useRef<Record<string, number>>({});
  const lightingColorSeqRef = useRef(0);
  const prevSubscribeKeyRef = useRef<string | null>(null);
  const prevProfileIdRef = useRef<string | null>(null);

  const t = useCallback((key: I18nKey) => translate(locale, key), [locale]);

  const setLocale = useCallback((next: Locale) => {
    setLocaleState(next);
    saveLocale(next);
  }, []);

  const setTheme = useCallback((next: ThemeMode) => {
    setThemeState(next);
    applyThemeMode(next, true);
  }, []);

  const updateZoom = useCallback((nextValue: number, showBadge = true) => {
    const applied = applyZoomValue(nextValue, true);
    setZoomState(applied);
    if (showBadge) {
      setZoomToast(Math.round(applied * 100));
      if (zoomToastTimerRef.current !== null) {
        window.clearTimeout(zoomToastTimerRef.current);
      }
      zoomToastTimerRef.current = window.setTimeout(() => setZoomToast(null), 1200);
    }
  }, []);

  useEffect(() => {
    saveLocale(locale);
  }, [locale]);

  useEffect(() => {
    applyThemeMode(theme, false);
    const mq = window.matchMedia?.("(prefers-color-scheme: dark)");
    const onChange = () => {
      if (theme === "system") applyThemeMode("system", false);
    };
    mq?.addEventListener?.("change", onChange);
    return () => mq?.removeEventListener?.("change", onChange);
  }, [theme]);

  useEffect(() => {
    applyZoomValue(zoom, false);
    if (!isTauriRuntime()) return;
    let cancelled = false;
    const syncMinSize = async () => {
      try {
        const win = getCurrentWindow();
        if (await win.isMaximized()) return;
        if (cancelled) return;
        const availW = Math.max(1020, (window.screen?.availWidth ?? 1920) - 32);
        const availH = Math.max(660, (window.screen?.availHeight ?? 1080) - 48);
        const minW = Math.min(availW, Math.round(1020 * Math.max(1, zoom)));
        const minH = Math.min(availH, Math.round(660 * Math.max(1, zoom)));
        await win.setMinSize(new LogicalSize(minW, minH));
      } catch {
        // ignore in non-Tauri or unsupported environments
      }
    };
    void syncMinSize();
    return () => {
      cancelled = true;
    };
  }, [zoom]);

  // Global keyboard shortcuts: zoom (Ctrl +/-/0) & Ctrl+K command palette
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return;
      if (e.code === "KeyK" || e.key === "k" || e.key === "K") {
        e.preventDefault();
        setPaletteOpen((prev) => !prev);
      } else if (e.key === "=" || e.key === "+") {
        e.preventDefault();
        updateZoom(zoom + ZOOM_STEP_BUTTON);
      } else if (e.key === "-") {
        e.preventDefault();
        updateZoom(zoom - ZOOM_STEP_BUTTON);
      } else if (e.key === "0") {
        e.preventDefault();
        updateZoom(1.0);
      }
    };
    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        updateZoom(zoom + (e.deltaY < 0 ? ZOOM_STEP_WHEEL : -ZOOM_STEP_WHEEL));
      }
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("wheel", onWheel);
    };
  }, [zoom, updateZoom]);

  // Keep sidebar clamped when window narrows
  useEffect(() => {
    const onResize = () => setSidebarWidth((w) => clampSidebarWidth(w));
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  // Hydrate initial state & subscribe to backend push events
  useEffect(() => {
    let active = true;
    let unlisten: (() => void) | undefined;
    void g6Api
      .getState()
      .then((snap) => {
        if (active) setState(snap);
      })
      .catch((err) => {
        if (active) setErrorToast(normalizeCommandError(err));
      });
    void g6Api.subscribe((snap) => {
      if (active) {
        const key = `${snap.hid.output}|${snap.hid.directMode}|${snap.hid.spdifMode}`;
        const routeChanged =
          prevSubscribeKeyRef.current !== null && prevSubscribeKeyRef.current !== key;
        const profileSwitchedToOther =
          prevProfileIdRef.current !== snap.activeProfileId &&
          snap.activeProfileId !== null;
        if (routeChanged || profileSwitchedToOther) {
          bumpDraftReset();
        }
        prevSubscribeKeyRef.current = key;
        prevProfileIdRef.current = snap.activeProfileId;
        setState(snap);
        if (!snap.sbCommandRunning) setBannerDismissed(false);
      }
    }).then((fn) => {
      if (active) unlisten = fn;
      else fn();
    });
    let unlistenStep: (() => void) | undefined;
    void g6Api
      .subscribeChannelTestStep((ch) => {
        if (active) setTestingChannel(ch);
      })
      .then((fn) => {
        if (active) unlistenStep = fn;
        else fn();
      });
    return () => {
      active = false;
      unlisten?.();
      unlistenStep?.();
    };
  }, []);

  const runAction = useCallback(
    async (fn: () => Promise<AppStateSnapshot>, resetDrafts = false) => {
      beginBusy();
      try {
        const next = await fn();
        setState(next);
        if (resetDrafts) bumpDraftReset();
        setErrorToast(null);
      } catch (err) {
        setErrorToast(normalizeCommandError(err));
      } finally {
        endBusy();
      }
    },
    [beginBusy, endBusy, bumpDraftReset]
  );

  // Bidirectional EQ tab auto-switch on Direct Mode / S/PDIF Direct transitions.
  useEffect(() => {
    const hwBypassed =
      state.hid.directMode ||
      (state.hid.output === "speakers" && state.hid.spdifMode === "direct");
    const apoReady =
      state.softwareDspStatus.apoConnected && state.outputMemory.softwareDsp.enabled;
    const hwEqLive =
      state.hid.connection === "connected" &&
      !hwBypassed &&
      !state.hid.scoutActive &&
      state.hid.dsp.eq.enabled;
    const peqLive = apoReady && state.outputMemory.softwareDsp.peqEnabled;
    const prev = prevHwBypassedRef.current;
    prevHwBypassedRef.current = hwBypassed;
    if (prev === null) {
      if (hwBypassed && apoReady && !explicitEqModeParam) {
        setEqMode("peq");
      }
      return;
    }
    if (!prev && hwBypassed && apoReady) {
      setEqMode("peq");
    } else if (prev && !hwBypassed && !peqLive && hwEqLive) {
      setEqMode("hardware");
    }
  }, [
    state.hid.connection,
    state.hid.directMode,
    state.hid.output,
    state.hid.spdifMode,
    state.hid.scoutActive,
    state.hid.dsp.eq.enabled,
    state.softwareDspStatus.apoConnected,
    state.outputMemory.softwareDsp.enabled,
    state.outputMemory.softwareDsp.peqEnabled,
    explicitEqModeParam,
  ]);

  const handleSetOutput = useCallback(
    (target: OutputTarget) => void runAction(() => g6Api.setOutput(target), true),
    [runAction]
  );

  const handleSetDirectMode = useCallback(
    (enabled: boolean) => void runAction(() => g6Api.setDirectMode(enabled), true),
    [runAction]
  );

  const handleSetVolume = useCallback((volume: number): Promise<void> => {
    const seq = ++volumeSeqRef.current;
    return g6Api
      .setVolume(volume)
      .then((next) => {
        if (seq === volumeSeqRef.current) {
          setState(next);
        }
      })
      .catch((err) => setErrorToast(normalizeCommandError(err)));
  }, []);

  const handleSetMute = useCallback((muted: boolean): Promise<void> => {
    const seq = ++volumeSeqRef.current;
    return g6Api
      .setMute(muted)
      .then((next) => {
        if (seq === volumeSeqRef.current) {
          setState(next);
        }
      })
      .catch((err) => setErrorToast(normalizeCommandError(err)));
  }, []);

  const handleSetDacFilter = useCallback(
    (filter: DacFilter) => void runAction(() => g6Api.setDacFilter(filter)),
    [runAction]
  );

  const handleSetAudioFormat = useCallback(
    (sampleRate: number, bitsPerSample: number) =>
      void runAction(() => g6Api.setAudioFormat(sampleRate, bitsPerSample)),
    [runAction]
  );

  const handleSetChannelLayout = useCallback(
    (layout: ChannelLayout) => void runAction(() => g6Api.setChannelLayout(layout)),
    [runAction]
  );

  const handleSetSpdifMode = useCallback(
    (mode: SpdifOutMode) => void runAction(() => g6Api.setSpdifMode(mode), true),
    [runAction]
  );

  const handleSetSpeakerConnection = useCallback(
    (connection: SpeakerConnection) =>
      void runAction(() => g6Api.setSpeakerConnection(connection), true),
    [runAction]
  );

  const handleSetG6DefaultPlayback = useCallback(
    () => void runAction(() => g6Api.setG6DefaultPlayback()),
    [runAction]
  );

  const handlePlayChannelTest = useCallback(() => {
    setTestingChannels(true);
    setTestingChannel(null);
    void g6Api
      .playChannelTest()
      .catch((err) => setErrorToast(normalizeCommandError(err)))
      .finally(() => {
        setTestingChannels(false);
        setTestingChannel(null);
      });
  }, []);

  const handleSetCloseBehavior = useCallback(
    (behavior: CloseBehavior) => void runAction(() => g6Api.setCloseBehavior(behavior)),
    [runAction]
  );

  const handleSetBalance = useCallback((balance: number): Promise<void> => {
    const seq = ++balanceSeqRef.current;
    return g6Api
      .setBalance(balance)
      .then((next) => {
        if (seq === balanceSeqRef.current) setState(next);
      })
      .catch((err) => setErrorToast(normalizeCommandError(err)));
  }, []);

  const handleSetInputLevel = useCallback(
    (kind: InputKind, volume?: number, muted?: boolean): Promise<void> => {
      const seq = (inputSeqRef.current[kind] ?? 0) + 1;
      inputSeqRef.current[kind] = seq;
      return g6Api
        .setInputLevel(kind, volume, muted)
        .then((next) => {
          if (seq === inputSeqRef.current[kind]) setState(next);
        })
        .catch((err) => setErrorToast(normalizeCommandError(err)));
    },
    []
  );

  const handleToggleMicMute = useCallback(() => {
    void g6Api
      .toggleMicMute()
      .then((next) => setState(next))
      .catch((err) => setErrorToast(normalizeCommandError(err)));
  }, []);

  const handleSetVoiceSwitch = useCallback(
    (sw: MicSwitch, enabled: boolean) => void runAction(() => g6Api.setVoiceSwitch(sw, enabled)),
    [runAction]
  );

  const handleSetNoiseReductionLevel = useCallback((level: number): Promise<void> => {
    const seq = ++nrSeqRef.current;
    return g6Api
      .setNoiseReductionLevel(level)
      .then((next) => {
        if (seq === nrSeqRef.current) setState(next);
      })
      .catch((err) => setErrorToast(normalizeCommandError(err)));
  }, []);

  const handleSetMicBoost = useCallback(
    (db: number) => void runAction(() => g6Api.setMicBoost(db)),
    [runAction]
  );

  const handleSetDecoderMode = useCallback(
    (mode: DecoderMode) => void runAction(() => g6Api.setDecoderMode(mode)),
    [runAction]
  );

  const handleSetLightingEnabled = useCallback(
    (enabled: boolean) => void runAction(() => g6Api.setLightingEnabled(enabled)),
    [runAction]
  );

  const handleSetLightingColor = useCallback((hex: string) => {
    const seq = ++lightingColorSeqRef.current;
    void g6Api
      .setLightingColor(hex)
      .then((next) => {
        if (seq === lightingColorSeqRef.current) setState(next);
      })
      .catch((err) => setErrorToast(normalizeCommandError(err)));
  }, []);

  const handleSetAutoprofilesEnabled = useCallback(
    (enabled: boolean) => void runAction(() => g6Api.setAutoprofilesEnabled(enabled)),
    [runAction]
  );

  const handleUpsertRule = useCallback(
    (rule: AutoProfileRule) => void runAction(() => g6Api.upsertAutoprofileRule(rule)),
    [runAction]
  );

  const handleDeleteRule = useCallback(
    (ruleId: string) => void runAction(() => g6Api.deleteAutoprofileRule(ruleId)),
    [runAction]
  );

  const handleMoveRule = useCallback(
    (ruleId: string, delta: number) => void runAction(() => g6Api.moveAutoprofileRule(ruleId, delta)),
    [runAction]
  );

  const handleSetHotkeys = useCallback(
    (bindings: HotkeyBindings) => void runAction(() => g6Api.setHotkeys(bindings)),
    [runAction]
  );

  const handleSetAutostart = useCallback(
    (enabled: boolean) => void runAction(() => g6Api.setAutostart(enabled)),
    [runAction]
  );

  const handleSetNotificationsEnabled = useCallback(
    (enabled: boolean) => void runAction(() => g6Api.setNotificationsEnabled(enabled)),
    [runAction]
  );

  const handleOpenLogs = useCallback(() => {
    void g6Api.openLogsFolder().catch((err) => setErrorToast(normalizeCommandError(err)));
  }, []);

  const handleCopyReport = useCallback(async (): Promise<boolean> => {
    let text: string;
    try {
      text = await g6Api.getDiagnosticReport();
    } catch {
      return false;
    }
    if (navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(text);
        return true;
      } catch {
        // Fall through to execCommand fallback
      }
    }
    try {
      const prevFocus = document.activeElement as HTMLElement | null;
      const area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.cssText = "position:fixed;top:0;opacity:0";
      document.body.append(area);
      area.select();
      const ok = document.execCommand("copy");
      area.remove();
      prevFocus?.focus?.({ preventScroll: true });
      return ok;
    } catch {
      return false;
    }
  }, []);

  const handleExportLogs = useCallback(async (): Promise<string | null> => {
    try {
      const saved = await g6Api.exportLogsBundle();
      return saved;
    } catch (err) {
      setErrorToast(normalizeCommandError(err));
      return null;
    }
  }, []);

  const handleResetAllDefaults = useCallback(async (): Promise<boolean> => {
    beginBusy();
    try {
      const next = await g6Api.resetAllToDefaults();
      setState(next);
      setTheme("system");
      updateZoom(1.0, false);
      setSidebarWidth(SIDEBAR_DEFAULT);
      try {
        localStorage.removeItem(SIDEBAR_STORAGE_KEY);
      } catch {
        // ignore storage errors
      }
      setEqMode("hardware");
      bumpDraftReset();
      setAbSlots({
        headphones: { slot: "a", a: null, b: null },
        speakers: { slot: "a", a: null, b: null },
      });
      setBannerDismissed(false);
      setErrorToast(null);
      return true;
    } catch (err) {
      setErrorToast(normalizeCommandError(err));
      return false;
    } finally {
      endBusy();
    }
  }, [beginBusy, endBusy, bumpDraftReset, setTheme, updateZoom]);

  const handleRefresh = useCallback(() => {
    setBannerDismissed(false);
    void runAction(() => g6Api.refreshState());
  }, [runAction]);

  const runDspQuiet = useCallback(
    (key: string, fn: () => Promise<AppStateSnapshot>): Promise<void> => {
      const seq = (dspSeqMapRef.current.get(key) ?? 0) + 1;
      dspSeqMapRef.current.set(key, seq);
      return fn()
        .then((next) => {
          if (dspSeqMapRef.current.get(key) === seq) {
            setState(next);
          }
        })
        .catch((err) => setErrorToast(normalizeCommandError(err)));
    },
    []
  );

  const handleSetSbxMaster = useCallback(
    (enabled: boolean) => runDspQuiet("sbx_master", () => g6Api.setSbxMaster(enabled)),
    [runDspQuiet]
  );

  const handleSetScoutMode = useCallback(
    (enabled: boolean) => runDspQuiet("scout", () => g6Api.setScoutMode(enabled)),
    [runDspQuiet]
  );

  const handleSetSbxEffect = useCallback(
    (effect: SbxEffect, enabled?: boolean, level?: number) =>
      runDspQuiet(`sbx_${effect}`, () => g6Api.setSbxEffect(effect, enabled, level)),
    [runDspQuiet]
  );

  const handleSetSmartVolumeMode = useCallback(
    (mode: SmartVolumeMode) =>
      runDspQuiet("smart_vol_mode", () => g6Api.setSmartVolumeMode(mode)),
    [runDspQuiet]
  );

  const handleSetBassXover = useCallback(
    (hz: number) => runDspQuiet("bass_xover", () => g6Api.setBassXover(hz)),
    [runDspQuiet]
  );

  const handleSetEqEnabled = useCallback(
    (enabled: boolean) => runDspQuiet("eq_enabled", () => g6Api.setEqEnabled(enabled)),
    [runDspQuiet]
  );

  const handleSetEqPreamp = useCallback(
    (db: number) => runDspQuiet("eq_preamp", () => g6Api.setEqPreamp(db)),
    [runDspQuiet]
  );

  const handleSetEqBand = useCallback(
    (bandIndex: number, db: number) =>
      runDspQuiet(`eq_band_${bandIndex}`, () => g6Api.setEqBand(bandIndex, db)),
    [runDspQuiet]
  );

  const handleResetEqFlat = useCallback(
    () => runDspQuiet("eq_reset", () => g6Api.resetEqFlat()),
    [runDspQuiet]
  );

  const handleAutoPreamp = useCallback(
    () => runDspQuiet("eq_auto_preamp", () => g6Api.autoPreamp()),
    [runDspQuiet]
  );

  const handleSwitchAbSlot = useCallback(
    (nextSlot: "a" | "b") => {
      const output = state.hid.output;
      const entry = abSlotsRef.current[output];
      if (entry.slot === nextSlot) return;
      const currentSw = state.outputMemory.softwareDsp;
      const currentSnap: DspAbSlot = {
        sbxMaster: state.hid.sbxActive,
        scoutMode: state.hid.scoutActive,
        sbx: structuredClone(state.hid.dsp.sbx),
        eq: structuredClone(state.hid.dsp.eq),
        profileId: state.activeProfileId,
        peqEnabled: currentSw.peqEnabled,
        peq: structuredClone(currentSw.peq),
      };
      const target = entry[nextSlot];
      if (!target) {
        const updated = {
          ...abSlotsRef.current,
          [output]: {
            ...entry,
            slot: nextSlot,
            [entry.slot]: currentSnap,
            [nextSlot]: structuredClone(currentSnap),
          },
        };
        abSlotsRef.current = updated;
        setAbSlots(updated);
        bumpDraftReset();
        return;
      }
      const prevSlot = entry.slot;
      const hwCanApply =
        state.hid.connection === "connected" &&
        !state.hid.directMode &&
        !(state.hid.output === "speakers" && state.hid.spdifMode === "direct");
      const apoReady =
        state.softwareDspStatus.apoConnected && state.outputMemory.softwareDsp.enabled;
      beginBusy();
      void (async () => {
        let next = state;
        if (hwCanApply) {
          next = await g6Api.applyDspSnapshot(
            target.sbxMaster,
            target.scoutMode,
            target.sbx,
            target.eq,
            target.profileId
          );
        }
        if (apoReady && target.peq !== undefined && target.peqEnabled !== undefined) {
          next = await g6Api.setSoftwarePeqEnabled(target.peqEnabled);
          next = await g6Api.setSoftwarePeqPreamp(target.peq.preamp);
          for (let i = 0; i < target.peq.bands.length; i++) {
            next = await g6Api.setSoftwarePeqBand(i, target.peq.bands[i]);
          }
        }
        setState(next);
        bumpDraftReset();
        setErrorToast(null);
        const updated = {
          ...abSlotsRef.current,
          [output]: {
            ...abSlotsRef.current[output],
            slot: nextSlot,
            [prevSlot]: currentSnap,
          },
        };
        abSlotsRef.current = updated;
        setAbSlots(updated);
      })()
        .catch((err) => setErrorToast(normalizeCommandError(err)))
        .finally(() => endBusy());
    },
    [
      state,
      beginBusy,
      endBusy,
      bumpDraftReset,
    ]
  );

  const handleApplyProfile = useCallback(
    (profileId: string) => void runAction(() => g6Api.applyProfile(profileId), true),
    [runAction]
  );

  const handleSaveCustomProfile = useCallback(
    (name: string) => void runAction(() => g6Api.saveCustomProfile(name)),
    [runAction]
  );

  const handleDeleteProfile = useCallback(
    (profileId: string) => void runAction(() => g6Api.deleteProfile(profileId)),
    [runAction]
  );

  const handleRenameProfile = useCallback(
    (profileId: string, name: string) =>
      void runAction(() => g6Api.renameProfile(profileId, name)),
    [runAction]
  );

  const handleTogglePinProfile = useCallback(
    (output: OutputTarget, profileId: string, pinned: boolean) =>
      void runAction(() => g6Api.setProfilePinned(output, profileId, pinned)),
    [runAction]
  );

  const handleApplyAndPinProfile = useCallback(
    (output: OutputTarget, profileId: string) =>
      void runAction(async () => {
        const list =
          output === "speakers" ? state.speakersQuickIds : state.headphonesQuickIds;
        if (!list.includes(profileId)) {
          await g6Api.setProfilePinned(output, profileId, true);
        }
        return g6Api.applyProfile(profileId);
      }),
    [runAction, state.speakersQuickIds, state.headphonesQuickIds]
  );

  const handleReorderQuickProfiles = useCallback(
    (output: OutputTarget, profileIds: string[]) =>
      void runAction(() => g6Api.reorderQuickProfiles(output, profileIds)),
    [runAction]
  );

  const handleRestoreBuiltinProfiles = useCallback(
    () => void runAction(() => g6Api.restoreBuiltinProfiles()),
    [runAction]
  );

  const handleScanImports = useCallback((customDir?: string) => {
    setImportLoading(true);
    void g6Api
      .scanSbCommandImports(customDir)
      .then((res) => setImportScan(res))
      .catch((err) => setErrorToast(normalizeCommandError(err)))
      .finally(() => setImportLoading(false));
  }, []);

  const handleOpenCatalog = useCallback(
    (tab: CatalogTab) => {
      setCatalogTab(tab);
      setCatalogOpen(true);
      if (tab === "sb" || importScan === null) {
        handleScanImports();
      }
      if (autoeqCatalog.length === 0) {
        void g6Api
          .getAutoeqCatalog()
          .then((list) => setAutoeqCatalog(list))
          .catch((err) => setErrorToast(normalizeCommandError(err)));
      }
    },
    [handleScanImports, importScan, autoeqCatalog.length]
  );

  const handleImportItems = useCallback((items: SbImportCandidate[]) => {
    if (items.length === 0) return;
    setImporting(true);
    void g6Api
      .importSbCommandItems(items)
      .then((next) => {
        setState(next);
        setCatalogOpen(false);
        setErrorToast(null);
      })
      .catch((err) => setErrorToast(normalizeCommandError(err)))
      .finally(() => setImporting(false));
  }, []);

  const handleImportAutoeq = useCallback(
    (entryId: string, applyNow: boolean) =>
      void runAction(() => g6Api.importAutoeqProfile(entryId, applyNow)),
    [runAction]
  );

  const handlePreviewTxt = useCallback(
    (name: string, content: string) => g6Api.previewEqTxt(name, content),
    []
  );

  const handleImportTxt = useCallback(
    (name: string, content: string, applyNow: boolean) =>
      void runAction(() => g6Api.importEqTxt(name, content, applyNow)),
    [runAction]
  );

  const handleRefreshApo = useCallback(
    () => void runAction(() => g6Api.refreshSoftwareDspStatus()),
    [runAction]
  );
  const handleConnectApo = useCallback(
    () => void runAction(() => g6Api.connectEqualizerApo()),
    [runAction]
  );
  const handleDisconnectApo = useCallback(
    () => void runAction(() => g6Api.disconnectEqualizerApo()),
    [runAction]
  );
  const handleOpenApoSite = useCallback(() => {
    void g6Api.openEqualizerApoSite().catch((err) => setErrorToast(normalizeCommandError(err)));
  }, []);
  const handleSetSoftwareDspEnabled = useCallback(
    (enabled: boolean) => void runDspQuiet("sw_enabled", () => g6Api.setSoftwareDspEnabled(enabled)),
    [runDspQuiet]
  );
  const handleSetSoftwarePeqEnabled = useCallback(
    (enabled: boolean) =>
      void runDspQuiet("sw_peq_enabled", () => g6Api.setSoftwarePeqEnabled(enabled)),
    [runDspQuiet]
  );
  const handleSetSoftwarePeqPreamp = useCallback(
    (db: number): Promise<void> =>
      runDspQuiet("sw_peq_preamp", () => g6Api.setSoftwarePeqPreamp(db)),
    [runDspQuiet]
  );
  const handleSetSoftwarePeqBand = useCallback(
    (bandIndex: number, band: PeqBand): Promise<void> =>
      runDspQuiet(`sw_peq_band_${bandIndex}`, () => g6Api.setSoftwarePeqBand(bandIndex, band)),
    [runDspQuiet]
  );
  const handleAutoSoftwarePeqPreamp = useCallback(
    () => void runDspQuiet("sw_peq_auto", () => g6Api.autoSoftwarePeqPreamp()),
    [runDspQuiet]
  );
  const handleResetSoftwarePeqFlat = useCallback(
    () => void runDspQuiet("sw_peq_reset", () => g6Api.resetSoftwarePeqFlat()),
    [runDspQuiet]
  );
  const handleLoadSoftwarePeqFromProfile = useCallback(
    (profileId: string) =>
      void runDspQuiet("sw_peq_load", () => g6Api.loadSoftwarePeqFromProfile(profileId)),
    [runDspQuiet]
  );
  const handleSetCrossfeed = useCallback(
    (mode: CrossfeedMode) => void runDspQuiet("sw_crossfeed", () => g6Api.setCrossfeedMode(mode)),
    [runDspQuiet]
  );
  const handleSetOpticalVolumeEnabled = useCallback(
    (enabled: boolean) =>
      void runDspQuiet("sw_opt_vol_enabled", () => g6Api.setOpticalVolumeEnabled(enabled)),
    [runDspQuiet]
  );
  const handleSetOpticalVolume = useCallback((db: number, muted?: boolean): Promise<void> => {
    const seq = ++opticalVolSeqRef.current;
    return g6Api
      .setOpticalVolumeLevel(db, muted)
      .then((next) => {
        if (seq === opticalVolSeqRef.current) setState(next);
      })
      .catch((err) => setErrorToast(normalizeCommandError(err)));
  }, []);

  const handleChainAction = useCallback(
    (action: ChainPillAction) => {
      switch (action) {
        case "disable_direct":
          handleSetDirectMode(false);
          break;
        case "disable_spdif_direct":
          handleSetSpdifMode("off");
          break;
        case "disable_scout":
          void handleSetScoutMode(false);
          break;
        case "disable_sbx_master":
          void handleSetSbxMaster(false);
          break;
        case "disable_hw_eq":
          void handleSetEqEnabled(false);
          break;
        case "disable_sw_peq":
          handleSetSoftwarePeqEnabled(false);
          break;
        case "disable_crossfeed":
          handleSetCrossfeed("off");
          break;
        case "reset_balance":
          void handleSetBalance(0);
          break;
      }
    },
    [
      handleSetDirectMode,
      handleSetSpdifMode,
      handleSetScoutMode,
      handleSetSbxMaster,
      handleSetEqEnabled,
      handleSetSoftwarePeqEnabled,
      handleSetCrossfeed,
      handleSetBalance,
    ]
  );

  const handleSilenceUnmute = useCallback(() => {
    if (state.audio.muted) {
      void handleSetMute(false);
    }
    if (
      state.softwareDspStatus.opticalVolumeActive &&
      state.outputMemory.softwareDsp.opticalVolumeMuted
    ) {
      void handleSetOpticalVolume(state.outputMemory.softwareDsp.opticalVolumeDb, false);
    }
  }, [
    state.audio.muted,
    state.softwareDspStatus.opticalVolumeActive,
    state.outputMemory.softwareDsp.opticalVolumeMuted,
    state.outputMemory.softwareDsp.opticalVolumeDb,
    handleSetMute,
    handleSetOpticalVolume,
  ]);

  useEffect(() => {
    if (catalogOpen && importScan === null && !importLoading) {
      handleScanImports();
    }
    if (catalogOpen && autoeqCatalog.length === 0) {
      void g6Api
        .getAutoeqCatalog()
        .then((list) => setAutoeqCatalog(list))
        .catch(() => {});
    }
  }, [catalogOpen, importScan, importLoading, handleScanImports, autoeqCatalog.length]);

  // Split resizer handlers
  const setGlowY = (clientY: number) => {
    const shell = splitShellRef.current;
    if (!shell) return;
    const rect = shell.getBoundingClientRect();
    shell.style.setProperty("--edge-glow-y", `${clientY - rect.top}px`);
  };

  const handleResizePointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    dragStartRef.current = { x: e.clientX, w: sidebarWidth };
    document.body.style.userSelect = "none";
    e.currentTarget.setPointerCapture(e.pointerId);
    setEdgeActive(true);
    setGlowY(e.clientY);
  };

  const handleResizePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    setGlowY(e.clientY);
    if (dragStartRef.current) {
      const next = clampSidebarWidth(dragStartRef.current.w + (e.clientX - dragStartRef.current.x));
      setSidebarWidth(next);
    }
  };

  const handleResizePointerEnd = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragStartRef.current) return;
    const next = clampSidebarWidth(dragStartRef.current.w + (e.clientX - dragStartRef.current.x));
    setSidebarWidth(next);
    try {
      localStorage.setItem(SIDEBAR_STORAGE_KEY, String(next));
    } catch {
      // ignore storage errors
    }
    dragStartRef.current = null;
    document.body.style.userSelect = "";
    if (!e.currentTarget.matches(":hover")) {
      setEdgeActive(false);
    }
  };

  const handleResizeKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    e.preventDefault();
    const step = e.shiftKey ? 24 : 12;
    const next = clampSidebarWidth(sidebarWidth + (e.key === "ArrowRight" ? step : -step));
    setSidebarWidth(next);
    try {
      localStorage.setItem(SIDEBAR_STORAGE_KEY, String(next));
    } catch {
      // ignore
    }
  };

  const paletteActions: PaletteAction[] = useMemo(() => {
    const opticalActive =
      state.hid.output === "speakers" &&
      (state.outputMemory.speakerConnection === "optical" || state.hid.spdifMode === "direct");
    const spdifDirectBypass =
      state.hid.output === "speakers" && state.hid.spdifMode === "direct";
    const hidReady = state.hid.connection === "connected" && !busy;
    const apoReady =
      state.softwareDspStatus.apoConnected && state.outputMemory.softwareDsp.enabled;
    return [
      { id: "tab-output", label: t("nav.output"), run: () => setActiveTab("output") },
      { id: "tab-sound", label: t("nav.sound"), run: () => setActiveTab("sound") },
      { id: "tab-mixer", label: t("nav.mixer"), run: () => setActiveTab("mixer") },
      { id: "tab-device", label: t("nav.device"), run: () => setActiveTab("device") },
      { id: "tab-auto", label: t("nav.auto"), run: () => setActiveTab("auto") },
      { id: "tab-settings", label: t("nav.settings"), run: () => setActiveTab("settings") },
      ...(hidReady
        ? [
            {
              id: "act-output",
              label: t("palette.switchOutput"),
              run: () =>
                handleSetOutput(state.hid.output === "headphones" ? "speakers" : "headphones"),
            },
          ]
        : []),
      ...(hidReady && !(opticalActive && !state.hid.directMode)
        ? [
            {
              id: "act-direct",
              label: t("palette.toggleDirect"),
              run: () => handleSetDirectMode(!state.hid.directMode),
            },
          ]
        : []),
      ...(hidReady && !state.hid.directMode && !spdifDirectBypass
        ? [
            {
              id: "act-scout",
              label: t("palette.toggleScout"),
              run: () => handleSetScoutMode(!state.hid.scoutActive),
            },
          ]
        : []),
      {
        id: "act-catalog",
        label: t("palette.openCatalog"),
        run: () => {
          setActiveTab("sound");
          handleOpenCatalog("curated");
        },
      },
      {
        id: "act-import",
        label: t("palette.openImport"),
        run: () => {
          setActiveTab("sound");
          handleOpenCatalog("sb");
        },
      },
      ...(eqMode === "peq" && apoReady && !busy
        ? [
            {
              id: "act-auto-preamp",
              label: t("palette.autoPreamp"),
              run: () => handleAutoSoftwarePeqPreamp(),
            },
          ]
        : eqMode === "hardware" &&
            hidReady &&
            !state.hid.directMode &&
            !spdifDirectBypass &&
            !state.hid.scoutActive
          ? [
              {
                id: "act-auto-preamp",
                label: t("palette.autoPreamp"),
                run: () => handleAutoPreamp(),
              },
            ]
          : []),
      {
        id: "act-eq-mode",
        label: t("palette.toggleEqMode"),
        run: () => {
          setActiveTab("sound");
          setEqMode((prev) => (prev === "hardware" ? "peq" : "hardware"));
        },
      },
      ...(state.softwareDspStatus.opticalVolumeActive
        ? [
            {
              id: "act-mute",
              label: t("palette.toggleMute"),
              run: () =>
                handleSetOpticalVolume(
                  state.outputMemory.softwareDsp.opticalVolumeDb,
                  !state.outputMemory.softwareDsp.opticalVolumeMuted
                ),
            },
          ]
        : state.audio.endpointFound && !opticalActive
          ? [
              {
                id: "act-mute",
                label: t("palette.toggleMute"),
                run: () => handleSetMute(!state.audio.muted),
              },
            ]
          : []),
      {
        id: "act-theme",
        label: t("palette.toggleTheme"),
        run: () => setTheme(theme === "dark" ? "light" : "dark"),
      },
      {
        id: "act-lang",
        label: t("palette.toggleLanguage"),
        run: () => setLocale(locale === "ru" ? "en" : "ru"),
      },
    ];
  }, [
      t,
      state.hid.connection,
      state.hid.output,
      state.hid.directMode,
      state.hid.spdifMode,
      state.hid.scoutActive,
      state.outputMemory.speakerConnection,
      state.audio.endpointFound,
      state.audio.muted,
      state.softwareDspStatus.opticalVolumeActive,
      state.softwareDspStatus.apoConnected,
      state.outputMemory.softwareDsp.enabled,
      state.outputMemory.softwareDsp.opticalVolumeDb,
      state.outputMemory.softwareDsp.opticalVolumeMuted,
      busy,
      eqMode,
      theme,
      locale,
      handleSetOutput,
      handleSetDirectMode,
      handleSetScoutMode,
      handleOpenCatalog,
      handleAutoPreamp,
      handleAutoSoftwarePeqPreamp,
      handleSetMute,
      handleSetOpticalVolume,
      setTheme,
      setLocale,
    ]);

  const zoomPct = Math.round(zoom * 100);

  return (
    <div className="h-screen w-screen flex flex-col bg-window text-ink overflow-hidden">
      <Titlebar
        t={t}
        zoomPct={zoomPct}
        showZoomControl={activeTab !== "settings"}
        onResetZoom={() => updateZoom(1.0)}
        onOpenPalette={() => setPaletteOpen(true)}
      />

      <div className="flex flex-1 min-h-0 p-2 pl-0 gap-0">
        <Sidebar
          t={t}
          width={sidebarWidth}
          activeTab={activeTab}
          onSelectTab={setActiveTab}
          state={state}
          busy={busy}
          onSetOutput={handleSetOutput}
          onSetDirectMode={handleSetDirectMode}
          onSetVolume={handleSetVolume}
          onSetMute={handleSetMute}
          onSetOpticalVolume={handleSetOpticalVolume}
        />

        <div
          ref={splitShellRef}
          className="split-panel-shell"
          data-edge-active={edgeActive ? "true" : "false"}
        >
          <main className="split-panel">
            <div className="g6-scroll flex-1 min-h-0 overflow-y-auto px-5 py-4 flex flex-col gap-4">
              {state.sbCommandRunning && !bannerDismissed && (
                <ConflictBanner
                  t={t}
                  onRecheck={handleRefresh}
                  onDismiss={() => setBannerDismissed(true)}
                />
              )}

              {activeTab === "output" && (
                <OutputView
                  t={t}
                  state={state}
                  busy={busy}
                  testingChannels={testingChannels}
                  testingChannel={testingChannel}
                  onSetDacFilter={handleSetDacFilter}
                  onSetAudioFormat={handleSetAudioFormat}
                  onSetChannelLayout={handleSetChannelLayout}
                  onPlayChannelTest={handlePlayChannelTest}
                  onSetSpeakerConnection={handleSetSpeakerConnection}
                  onSetSpdifMode={handleSetSpdifMode}
                  onSetG6DefaultPlayback={handleSetG6DefaultPlayback}
                />
              )}

              {activeTab === "sound" && (
                <SoundView
                  t={t}
                  state={state}
                  busy={busy}
                  eqMode={eqMode}
                  draftResetToken={draftResetToken}
                  onSetEqMode={setEqMode}
                  onChainAction={handleChainAction}
                  onMakeDefault={handleSetG6DefaultPlayback}
                  onUnmute={handleSilenceUnmute}
                  onDisableDirect={() => handleSetDirectMode(false)}
                  abSlot={activeAbSlot}
                  onSwitchAbSlot={handleSwitchAbSlot}
                  onSetSbxMaster={handleSetSbxMaster}
                  onSetScoutMode={handleSetScoutMode}
                  onSetSbxEffect={handleSetSbxEffect}
                  onSetSmartVolumeMode={handleSetSmartVolumeMode}
                  onSetBassXover={handleSetBassXover}
                  onSetEqEnabled={handleSetEqEnabled}
                  onSetEqPreamp={handleSetEqPreamp}
                  onSetEqBand={handleSetEqBand}
                  onAutoPreamp={handleAutoPreamp}
                  onResetEqFlat={handleResetEqFlat}
                  onApplyProfile={handleApplyProfile}
                  onSaveCustomProfile={handleSaveCustomProfile}
                  onDeleteProfile={handleDeleteProfile}
                  onRenameProfile={handleRenameProfile}
                  onReorderQuickProfiles={handleReorderQuickProfiles}
                  onOpenCatalog={handleOpenCatalog}
                  onRefreshApo={handleRefreshApo}
                  onConnectApo={handleConnectApo}
                  onDisconnectApo={handleDisconnectApo}
                  onOpenApoSite={handleOpenApoSite}
                  onSetSoftwareDspEnabled={handleSetSoftwareDspEnabled}
                  onSetSoftwarePeqEnabled={handleSetSoftwarePeqEnabled}
                  onSetSoftwarePeqPreamp={handleSetSoftwarePeqPreamp}
                  onSetSoftwarePeqBand={handleSetSoftwarePeqBand}
                  onAutoSoftwarePeqPreamp={handleAutoSoftwarePeqPreamp}
                  onResetSoftwarePeqFlat={handleResetSoftwarePeqFlat}
                  onLoadSoftwarePeqFromProfile={handleLoadSoftwarePeqFromProfile}
                  onSetCrossfeed={handleSetCrossfeed}
                  onSetOpticalVolumeEnabled={handleSetOpticalVolumeEnabled}
                />
              )}

              {activeTab === "mixer" && (
                <MixerView
                  t={t}
                  state={state}
                  busy={busy}
                  onSetBalance={handleSetBalance}
                  onSetInputLevel={handleSetInputLevel}
                  onToggleMicMute={handleToggleMicMute}
                  onSetVoiceSwitch={handleSetVoiceSwitch}
                  onSetNoiseReductionLevel={handleSetNoiseReductionLevel}
                  onSetMicBoost={handleSetMicBoost}
                />
              )}

              {activeTab === "device" && (
                <DeviceView
                  t={t}
                  state={state}
                  busy={busy}
                  onRefresh={handleRefresh}
                  onSetDecoderMode={handleSetDecoderMode}
                  onSetLightingEnabled={handleSetLightingEnabled}
                  onSetLightingColor={handleSetLightingColor}
                />
              )}

              {activeTab === "auto" && (
                <AutoProfilesView
                  t={t}
                  state={state}
                  onSetEnabled={handleSetAutoprofilesEnabled}
                  onAddRule={() => {
                    setEditingRule(null);
                    setRuleDialogOpen(true);
                  }}
                  onEditRule={(rule) => {
                    setEditingRule(rule);
                    setRuleDialogOpen(true);
                  }}
                  onToggleRule={(rule, enabled) => handleUpsertRule({ ...rule, enabled })}
                  onDeleteRule={handleDeleteRule}
                  onMoveRule={handleMoveRule}
                  onSetHotkeys={handleSetHotkeys}
                />
              )}

              {activeTab === "settings" && (
                <SettingsView
                  t={t}
                  theme={theme}
                  onSetTheme={setTheme}
                  locale={locale}
                  onSetLocale={setLocale}
                  zoom={zoom}
                  onZoomIn={() => updateZoom(zoom + ZOOM_STEP_BUTTON)}
                  onZoomOut={() => updateZoom(zoom - ZOOM_STEP_BUTTON)}
                  onZoomReset={() => updateZoom(1.0)}
                  closeBehavior={state.outputMemory.closeBehavior}
                  onSetCloseBehavior={handleSetCloseBehavior}
                  autostartEnabled={state.autostartEnabled}
                  onSetAutostart={handleSetAutostart}
                  notificationsEnabled={state.outputMemory.notificationsEnabled}
                  onSetNotificationsEnabled={handleSetNotificationsEnabled}
                  onOpenLogs={handleOpenLogs}
                  onCopyReport={handleCopyReport}
                  onExportLogs={handleExportLogs}
                  busy={busy}
                  onResetAll={handleResetAllDefaults}
                />
              )}
            </div>
          </main>

          <div className="split-edge-glow" aria-hidden="true">
            <div className="split-edge-glow-beam" />
          </div>

          <div
            role="separator"
            aria-orientation="vertical"
            aria-label={t("dock.resizeSidebar")}
            aria-valuemin={SIDEBAR_MIN}
            aria-valuemax={SIDEBAR_MAX}
            aria-valuenow={sidebarWidth}
            tabIndex={0}
            onPointerEnter={(e) => {
              setGlowY(e.clientY);
              setEdgeActive(true);
            }}
            onPointerMove={handleResizePointerMove}
            onPointerLeave={() => {
              if (!dragStartRef.current) setEdgeActive(false);
            }}
            onPointerDown={handleResizePointerDown}
            onPointerUp={handleResizePointerEnd}
            onPointerCancel={handleResizePointerEnd}
            onDoubleClick={() => {
              setSidebarWidth(SIDEBAR_DEFAULT);
              try {
                localStorage.setItem(SIDEBAR_STORAGE_KEY, String(SIDEBAR_DEFAULT));
              } catch {
                // ignore
              }
            }}
            onKeyDown={handleResizeKeyDown}
            className="split-resize-handle"
          />

          {errorToast && (
            <ErrorToast t={t} error={errorToast} onDismiss={() => setErrorToast(null)} />
          )}
        </div>
      </div>

      {zoomToast !== null && (
        <div
          role="status"
          aria-live="polite"
          className="fixed bottom-4 left-1/2 -translate-x-1/2 z-50 px-2.5 py-1 rounded-md bg-ink text-panel text-[0.75rem] font-medium tabular-nums animate-surface-enter pointer-events-none"
        >
          {zoomPct}%
        </div>
      )}

      <CommandPalette
        t={t}
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        actions={paletteActions}
      />

      <PresetCatalogDialog
        t={t}
        open={catalogOpen}
        initialTab={catalogTab}
        hidConnected={state.hid.connection === "connected"}
        busy={busy}
        profiles={state.profiles}
        activeProfileId={state.activeProfileId}
        currentOutput={state.hid.output}
        quickProfileIds={
          state.hid.output === "speakers"
            ? state.speakersQuickIds
            : state.headphonesQuickIds
        }
        deletedBuiltinCount={state.deletedBuiltinCount}
        autoeqCatalog={autoeqCatalog}
        sbLoading={importLoading}
        sbImporting={importing}
        sbScanResult={importScan}
        onScanSb={handleScanImports}
        onImportSb={handleImportItems}
        onApplyProfile={handleApplyProfile}
        onApplyAndPinProfile={handleApplyAndPinProfile}
        onDeleteProfile={handleDeleteProfile}
        onRenameProfile={handleRenameProfile}
        onTogglePinProfile={handleTogglePinProfile}
        onRestoreBuiltinProfiles={handleRestoreBuiltinProfiles}
        onImportAutoeq={handleImportAutoeq}
        onPreviewTxt={handlePreviewTxt}
        onImportTxt={handleImportTxt}
        onClose={() => setCatalogOpen(false)}
      />

      <AutoRuleDialog
        t={t}
        open={ruleDialogOpen}
        initialRule={editingRule}
        profiles={state.profiles}
        speakerConnection={state.outputMemory.speakerConnection}
        onSave={handleUpsertRule}
        onClose={() => {
          setRuleDialogOpen(false);
          setEditingRule(null);
        }}
      />
    </div>
  );
}
