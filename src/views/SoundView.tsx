import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Download, Library, Pencil, Plus, RotateCcw, Sparkles, Trash2 } from "lucide-react";
import type {
  AppStateSnapshot,
  CrossfeedMode,
  OutputTarget,
  PeqBand,
  SbxEffect,
  SmartVolumeMode,
  SoundProfile,
} from "../api/types";
import type { CatalogTab } from "../components/PresetCatalogDialog";
import { ActiveSignalChain } from "../components/ActiveSignalChain";
import { EqCurveChart } from "../components/EqCurveChart";
import { PeqEditor } from "../components/PeqEditor";
import { SoftwareDspPanel } from "../components/SoftwareDspPanel";
import type { I18nKey } from "../i18n";
import { isDoubleEqRisk } from "../lib/eqMath";
import { getProfileDisplayName } from "../lib/profileDisplay";
import { computeSignalChainSummary, type ChainPillAction } from "../lib/signalChain";

export type EqViewMode = "hardware" | "peq";

interface SoundViewProps {
  t: (key: I18nKey) => string;
  state: AppStateSnapshot;
  busy: boolean;
  eqMode: EqViewMode;
  draftResetToken: number;
  onSetEqMode: (mode: EqViewMode) => void;
  onChainAction: (action: ChainPillAction) => void;
  onMakeDefault: () => void;
  onUnmute: () => void;
  onDisableDirect: () => void;
  abSlot: "a" | "b";
  onSwitchAbSlot: (slot: "a" | "b") => void;
  onSetSbxMaster: (enabled: boolean) => void;
  onSetScoutMode: (enabled: boolean) => void;
  onSetSbxEffect: (effect: SbxEffect, enabled?: boolean, level?: number) => Promise<void> | void;
  onSetSmartVolumeMode: (mode: SmartVolumeMode) => void;
  onSetBassXover: (hz: number) => Promise<void> | void;
  onSetEqEnabled: (enabled: boolean) => void;
  onSetEqPreamp: (db: number) => Promise<void> | void;
  onSetEqBand: (bandIndex: number, db: number) => Promise<void> | void;
  onAutoPreamp: () => void;
  onResetEqFlat: () => void;
  onApplyProfile: (profileId: string) => void;
  onSaveCustomProfile: (name: string) => void;
  onDeleteProfile: (profileId: string) => void;
  onRenameProfile: (profileId: string, name: string) => void;
  onReorderQuickProfiles: (output: OutputTarget, profileIds: string[]) => void;
  onOpenCatalog: (tab: CatalogTab) => void;
  onRefreshApo: () => void;
  onConnectApo: () => void;
  onDisconnectApo: () => void;
  onOpenApoSite: () => void;
  onSetSoftwareDspEnabled: (enabled: boolean) => void;
  onSetSoftwarePeqEnabled: (enabled: boolean) => void;
  onSetSoftwarePeqPreamp: (db: number) => void;
  onSetSoftwarePeqBand: (bandIndex: number, band: PeqBand) => void;
  onAutoSoftwarePeqPreamp: () => void;
  onResetSoftwarePeqFlat: () => void;
  onLoadSoftwarePeqFromProfile: (profileId: string) => void;
  onSetCrossfeed: (mode: CrossfeedMode) => void;
  onSetOpticalVolumeEnabled: (enabled: boolean) => void;
}

const EQ_BAND_LABELS = [
  { short: "31", full: "31 Hz" },
  { short: "62", full: "62 Hz" },
  { short: "125", full: "125 Hz" },
  { short: "250", full: "250 Hz" },
  { short: "500", full: "500 Hz" },
  { short: "1k", full: "1 kHz" },
  { short: "2k", full: "2 kHz" },
  { short: "4k", full: "4 kHz" },
  { short: "8k", full: "8 kHz" },
  { short: "16k", full: "16 kHz" },
];

const SMART_VOL_MODES: { id: SmartVolumeMode; labelKey: I18nKey }[] = [
  { id: "normal", labelKey: "sound.sbx.smartMode.normal" },
  { id: "loud", labelKey: "sound.sbx.smartMode.loud" },
  { id: "night", labelKey: "sound.sbx.smartMode.night" },
];

function formatDbShort(db: number): string {
  const rounded = Math.round(db * 2) / 2;
  if (Math.abs(rounded) < 0.05) return "0";
  const str = Number.isInteger(rounded) ? `${rounded}` : rounded.toFixed(1);
  return rounded > 0 ? `+${str}` : str;
}

function formatDbFull(db: number): string {
  const rounded = Math.round(db * 2) / 2;
  const sign = rounded > 0 ? "+" : "";
  return `${sign}${rounded.toFixed(1)} dB`;
}

function eqFillStyle(db: number): React.CSSProperties {
  const pct = ((Math.max(-12, Math.min(12, db)) + 12) / 24) * 100;
  const start = Math.min(50, pct);
  const end = Math.max(50, pct);
  return {
    "--eq-fill-start": `${start}%`,
    "--eq-fill-end": `${end}%`,
  } as React.CSSProperties;
}

function MonoSwitch({
  id,
  checked,
  disabled,
  ariaLabel,
  onChange,
  compact = false,
}: {
  id?: string;
  checked: boolean;
  disabled?: boolean;
  ariaLabel?: string;
  onChange: (next: boolean) => void;
  compact?: boolean;
}) {
  return (
    <button
      id={id}
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={ariaLabel}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`${
        compact ? "w-7 h-4" : "w-[2.125rem] h-5"
      } rounded-full border relative shrink-0 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed transition-colors duration-150 ${
        checked ? "bg-ink border-ink" : "bg-transparent border-control"
      }`}
    >
      <span
        aria-hidden="true"
        className={`block ${
          compact ? "w-2.5 h-2.5" : "w-3.5 h-3.5"
        } rounded-full transition-transform duration-150 ${
          checked
            ? compact
              ? "translate-x-[0.8125rem] bg-panel"
              : "translate-x-[1rem] bg-panel"
            : "translate-x-[0.125rem] bg-ink-muted"
        }`}
      />
    </button>
  );
}

function profileDisplayName(t: (k: I18nKey) => string, profile: SoundProfile): string {
  return getProfileDisplayName(t, profile);
}

export function SoundView({
  t,
  state,
  busy,
  eqMode,
  draftResetToken,
  onSetEqMode,
  onChainAction,
  onMakeDefault,
  onUnmute,
  onDisableDirect,
  abSlot,
  onSwitchAbSlot,
  onSetSbxMaster,
  onSetScoutMode,
  onSetSbxEffect,
  onSetSmartVolumeMode,
  onSetBassXover,
  onSetEqEnabled,
  onSetEqPreamp,
  onSetEqBand,
  onAutoPreamp,
  onResetEqFlat,
  onApplyProfile,
  onSaveCustomProfile,
  onDeleteProfile,
  onRenameProfile,
  onReorderQuickProfiles,
  onOpenCatalog,
  onRefreshApo,
  onConnectApo,
  onDisconnectApo,
  onOpenApoSite,
  onSetSoftwareDspEnabled,
  onSetSoftwarePeqEnabled,
  onSetSoftwarePeqPreamp,
  onSetSoftwarePeqBand,
  onAutoSoftwarePeqPreamp,
  onResetSoftwarePeqFlat,
  onLoadSoftwarePeqFromProfile,
  onSetCrossfeed,
  onSetOpticalVolumeEnabled,
}: SoundViewProps) {
  const { hid, profiles, activeProfileId, softwareDspStatus } = state;
  const softwareDsp = state.outputMemory.softwareDsp;
  const doubleEqRisk = isDoubleEqRisk(state);
  const { sbx, eq } = hid.dsp;
  const hidUnavailable = hid.connection !== "connected" || busy;
  const directBypass = hid.directMode;
  const spdifDirectBypass =
    !directBypass && hid.output === "speakers" && hid.spdifMode === "direct";
  const opticalActive =
    hid.output === "speakers" &&
    (state.outputMemory.speakerConnection === "optical" || hid.spdifMode === "direct");
  const scoutConflict = hid.scoutActive && !directBypass;
  const apoReady = softwareDspStatus.apoConnected && softwareDsp.enabled;
  const hwEqLive =
    hid.connection === "connected" &&
    !directBypass &&
    !spdifDirectBypass &&
    !scoutConflict &&
    eq.enabled;
  const peqLive = apoReady && softwareDsp.peqEnabled;
  const peqDisabled = busy || !apoReady;
  const peqControlsDisabled = peqDisabled || !softwareDsp.peqEnabled;
  const sbxMasterDisabled = hidUnavailable || directBypass || spdifDirectBypass;
  const sbxSubDisabled = sbxMasterDisabled || !hid.sbxActive;
  const hwEqSwitchDisabled = hidUnavailable || directBypass || spdifDirectBypass || scoutConflict;
  const hwEqControlsDisabled = hwEqSwitchDisabled || !eq.enabled;
  const abDisabled = busy || (!apoReady && (hidUnavailable || directBypass || spdifDirectBypass));
  const chainSummary = useMemo(() => computeSignalChainSummary(state), [state]);

  // Optimistic local slider values + 35ms per-key throttle for 60fps dragging
  const [drafts, setDrafts] = useState<Record<string, number>>({});
  const timersRef = useRef<Map<string, number>>(new Map());
  const pendingRef = useRef<Map<string, () => Promise<void> | void>>(new Map());
  const draftGenRef = useRef<Map<string, number>>(new Map());
  const draggingKeysRef = useRef<Set<string>>(new Set());
  const inFlightRef = useRef<Map<string, number>>(new Map());

  // Inline custom profile save / rename / delete confirmation state
  const [savingProfile, setSavingProfile] = useState(false);
  const [profileName, setProfileName] = useState("");
  const [renamingProfileId, setRenamingProfileId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [confirmDeleteActive, setConfirmDeleteActive] = useState(false);
  const [focusedEqLabel, setFocusedEqLabel] = useState<string | null>(null);
  const [liveAnnouncement, setLiveAnnouncement] = useState("");
  const [dropMarkerStyle, setDropMarkerStyle] = useState<{ left: number; top: number; height: number } | null>(null);
  const [draggingChipId, setDraggingChipId] = useState<string | null>(null);
  const chipStripRef = useRef<HTMLDivElement>(null);
  const dragChipRef = useRef<{
    id: string;
    pointerId: number;
    startX: number;
    dragging: boolean;
    dropIndex: number | null;
    target: HTMLButtonElement;
  } | null>(null);
  const suppressClickIdRef = useRef<string | null>(null);

  useEffect(() => {
    const timers = timersRef.current;
    return () => {
      timers.forEach((id) => window.clearTimeout(id));
      timers.clear();
    };
  }, []);

  const clearAllDrafts = useCallback(() => {
    timersRef.current.forEach((id) => window.clearTimeout(id));
    timersRef.current.clear();
    pendingRef.current.clear();
    draggingKeysRef.current.clear();
    inFlightRef.current.clear();
    draftGenRef.current.forEach((gen, k) => draftGenRef.current.set(k, gen + 1));
    setDrafts({});
  }, []);

  const prevResetTokenRef = useRef(draftResetToken);
  useEffect(() => {
    if (prevResetTokenRef.current !== draftResetToken) {
      prevResetTokenRef.current = draftResetToken;
      clearAllDrafts();
    }
  }, [draftResetToken, clearAllDrafts]);

  const flushKey = useCallback((key: string, send: () => Promise<void> | void, gen: number) => {
    inFlightRef.current.set(key, (inFlightRef.current.get(key) ?? 0) + 1);
    void Promise.resolve(send()).finally(() => {
      const remaining = Math.max(0, (inFlightRef.current.get(key) ?? 1) - 1);
      if (remaining === 0) inFlightRef.current.delete(key);
      else inFlightRef.current.set(key, remaining);
      if (
        remaining === 0 &&
        draftGenRef.current.get(key) === gen &&
        !draggingKeysRef.current.has(key)
      ) {
        setDrafts((prev) => {
          if (!(key in prev)) return prev;
          const next = { ...prev };
          delete next[key];
          return next;
        });
      }
    });
  }, []);

  const scheduleSlider = useCallback(
    (key: string, value: number, send: () => Promise<void> | void) => {
      const nextGen = (draftGenRef.current.get(key) ?? 0) + 1;
      draftGenRef.current.set(key, nextGen);
      setDrafts((prev) => ({ ...prev, [key]: value }));
      pendingRef.current.set(key, send);
      if (!timersRef.current.has(key)) {
        const id = window.setTimeout(() => {
          timersRef.current.delete(key);
          const fn = pendingRef.current.get(key);
          pendingRef.current.delete(key);
          const gen = draftGenRef.current.get(key) ?? nextGen;
          if (fn) flushKey(key, fn, gen);
        }, 35);
        timersRef.current.set(key, id);
      }
    },
    [flushKey]
  );

  const commitSlider = useCallback(
    (key: string) => {
      draggingKeysRef.current.delete(key);
      const existing = timersRef.current.get(key);
      if (existing !== undefined) {
        window.clearTimeout(existing);
        timersRef.current.delete(key);
      }
      const fn = pendingRef.current.get(key);
      pendingRef.current.delete(key);
      const gen = draftGenRef.current.get(key) ?? 0;
      if (fn) {
        flushKey(key, fn, gen);
      } else if ((inFlightRef.current.get(key) ?? 0) === 0) {
        setDrafts((prev) => {
          if (!(key in prev)) return prev;
          const next = { ...prev };
          delete next[key];
          return next;
        });
      }
    },
    [flushKey]
  );

  const getVal = (key: string, fallback: number) => (key in drafts ? drafts[key] : fallback);

  const activeProfile = profiles.find((p) => p.id === activeProfileId) ?? null;
  const renamingProfile = renamingProfileId
    ? profiles.find((p) => p.id === renamingProfileId) ?? null
    : null;

  useEffect(() => {
    setConfirmDeleteActive(false);
  }, [activeProfileId, hid.output]);

  useEffect(() => {
    setRenamingProfileId(null);
    setRenameDraft("");
  }, [hid.output]);

  useEffect(() => {
    if (renamingProfileId && !profiles.some((p) => p.id === renamingProfileId)) {
      setRenamingProfileId(null);
      setRenameDraft("");
    }
  }, [profiles, renamingProfileId]);

  const pinnedIds = useMemo(
    () => (hid.output === "speakers" ? state.speakersQuickIds : state.headphonesQuickIds),
    [hid.output, state.speakersQuickIds, state.headphonesQuickIds]
  );

  const quickProfiles = useMemo(() => {
    const picked: SoundProfile[] = [];
    for (const id of pinnedIds) {
      const found = profiles.find((p) => p.id === id);
      if (found) picked.push(found);
    }
    if (activeProfile && !picked.some((p) => p.id === activeProfile.id)) {
      picked.push(activeProfile);
    }
    return picked;
  }, [pinnedIds, profiles, activeProfile]);

  const endChipDrag = useCallback((wasCancelledByEscape = false) => {
    const active = dragChipRef.current;
    if (wasCancelledByEscape && active?.dragging) {
      suppressClickIdRef.current = active.id;
      try {
        if (active.target.hasPointerCapture(active.pointerId)) {
          active.target.releasePointerCapture(active.pointerId);
        }
      } catch {
        // ignore release errors in synthetic environments
      }
    }
    document.documentElement.classList.remove("g6-dragging-cursor");
    dragChipRef.current = null;
    setDraggingChipId(null);
    setDropMarkerStyle(null);
  }, []);

  useEffect(() => {
    const onEscape = (e: KeyboardEvent) => {
      if (e.key === "Escape" && dragChipRef.current) {
        endChipDrag(true);
      }
    };
    window.addEventListener("keydown", onEscape);
    return () => {
      window.removeEventListener("keydown", onEscape);
      document.documentElement.classList.remove("g6-dragging-cursor");
    };
  }, [endChipDrag]);

  const computeDropSlot = useCallback((clientX: number, draggedId: string) => {
    const strip = chipStripRef.current;
    if (!strip) return null;
    const buttons = Array.from(
      strip.querySelectorAll<HTMLButtonElement>("button[data-profile-chip-id]")
    );
    if (buttons.length < 2) return null;
    const stripRect = strip.getBoundingClientRect();
    const clampedX = Math.max(stripRect.left, Math.min(stripRect.right, clientX));

    let insertIdx = buttons.length;
    for (let i = 0; i < buttons.length; i++) {
      const r = buttons[i].getBoundingClientRect();
      const mid = (r.left + r.right) / 2;
      if (clampedX < mid) {
        insertIdx = i;
        break;
      }
    }
    const draggedIdx = buttons.findIndex((b) => b.dataset.profileChipId === draggedId);
    if (draggedIdx < 0 || insertIdx === draggedIdx || insertIdx === draggedIdx + 1) {
      return { insertIdx, marker: null };
    }
    let markerLeft: number;
    if (insertIdx === 0) {
      markerLeft = buttons[0].getBoundingClientRect().left - 2;
    } else if (insertIdx >= buttons.length) {
      markerLeft = buttons[buttons.length - 1].getBoundingClientRect().right + 1;
    } else {
      const prevRect = buttons[insertIdx - 1].getBoundingClientRect();
      const nextRect = buttons[insertIdx].getBoundingClientRect();
      markerLeft = (prevRect.right + nextRect.left) / 2 - 1;
    }
    return {
      insertIdx,
      marker: {
        left: markerLeft,
        top: stripRect.top + 3,
        height: Math.max(16, stripRect.height - 6),
      },
    };
  }, []);

  const commitReorder = useCallback(
    (fromId: string, insertIdx: number) => {
      const currentIds = pinnedIds.filter((id) => profiles.some((p) => p.id === id));
      const fromIdx = currentIds.indexOf(fromId);
      if (fromIdx < 0) return;
      const clampedInsert = Math.min(currentIds.length, Math.max(0, insertIdx));
      const targetIdx = clampedInsert > fromIdx ? clampedInsert - 1 : clampedInsert;
      if (targetIdx === fromIdx) return;
      const next = [...currentIds];
      const [moved] = next.splice(fromIdx, 1);
      next.splice(targetIdx, 0, moved);
      onReorderQuickProfiles(hid.output, next);
      const movedProf = profiles.find((p) => p.id === fromId);
      const label = movedProf ? profileDisplayName(t, movedProf) : fromId;
      setLiveAnnouncement(`${label} · ${t("sound.profileReordered")} ${targetIdx + 1}`);
    },
    [pinnedIds, onReorderQuickProfiles, hid.output, profiles, t]
  );

  const handleChipKeyDown = (e: React.KeyboardEvent<HTMLButtonElement>, profId: string) => {
    if (!e.altKey || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
    const ids = pinnedIds.filter((id) => profiles.some((p) => p.id === id));
    const idx = ids.indexOf(profId);
    if (idx < 0) return;
    e.preventDefault();
    const nextIdx = e.key === "ArrowLeft" ? idx - 1 : idx + 1;
    if (nextIdx < 0 || nextIdx >= ids.length) return;
    const next = [...ids];
    const [moved] = next.splice(idx, 1);
    next.splice(nextIdx, 0, moved);
    onReorderQuickProfiles(hid.output, next);
    const movedProf = profiles.find((p) => p.id === profId);
    const label = movedProf ? profileDisplayName(t, movedProf) : profId;
    setLiveAnnouncement(`${label} · ${t("sound.profileReordered")} ${nextIdx + 1}`);
  };

  const startRename = (prof: SoundProfile) => {
    setSavingProfile(false);
    setConfirmDeleteActive(false);
    setRenamingProfileId(prof.id);
    setRenameDraft(profileDisplayName(t, prof));
  };

  const submitRename = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = renameDraft.trim();
    if (!trimmed || !renamingProfileId) return;
    onRenameProfile(renamingProfileId, trimmed);
    setRenamingProfileId(null);
    setRenameDraft("");
  };

  const liveBands = EQ_BAND_LABELS.map((_, idx) => getVal(`eq_band_${idx}`, eq.bands[idx] ?? 0));
  const subtitleText = `${
    hid.output === "speakers" ? t("sound.subtitleSpeakers") : t("sound.subtitleHeadphones")
  } · ${activeProfile ? profileDisplayName(t, activeProfile) : t("sound.manualTuning")}`;

  const submitSaveProfile = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = profileName.trim();
    if (!trimmed) return;
    onSaveCustomProfile(trimmed);
    setProfileName("");
    setSavingProfile(false);
  };

  const sbxRows: {
    effect: SbxEffect;
    labelKey: I18nKey;
    enabled: boolean;
    level: number;
    scoutSuspended?: boolean;
  }[] = [
    {
      effect: "surround",
      labelKey: "sound.sbx.surround",
      enabled: sbx.surroundEnabled,
      level: sbx.surroundLevel,
      scoutSuspended: scoutConflict,
    },
    {
      effect: "crystalizer",
      labelKey: "sound.sbx.crystalizer",
      enabled: sbx.crystalizerEnabled,
      level: sbx.crystalizerLevel,
    },
    {
      effect: "bass",
      labelKey: "sound.sbx.bass",
      enabled: sbx.bassEnabled,
      level: sbx.bassLevel,
    },
    {
      effect: "smart_volume",
      labelKey: "sound.sbx.smartVolume",
      enabled: sbx.smartVolumeEnabled,
      level: sbx.smartVolumeLevel,
    },
    {
      effect: "dialog_plus",
      labelKey: "sound.sbx.dialogPlus",
      enabled: sbx.dialogPlusEnabled,
      level: sbx.dialogPlusLevel,
    },
  ];

  const bassXover = getVal("bass_xover", sbx.bassXover);
  const preampVal = getVal("eq_preamp", eq.preamp);

  return (
    <section aria-labelledby="sound-heading" className="flex flex-col gap-3.5 min-w-0">
      <div aria-live="polite" className="sr-only">
        {liveAnnouncement}
      </div>
      {dropMarkerStyle && (
        <div
          aria-hidden="true"
          className="g6-chip-drop-marker"
          style={{
            left: `${dropMarkerStyle.left}px`,
            top: `${dropMarkerStyle.top}px`,
            height: `${dropMarkerStyle.height}px`,
          }}
        />
      )}

      {/* Header */}
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <h1 id="sound-heading" className="text-[1.25rem] font-semibold text-ink leading-[1.2] m-0">
            {t("sound.title")}
          </h1>
          <p className="text-[0.75rem] text-ink-muted mt-1 mb-0 truncate">{subtitleText}</p>
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => onOpenCatalog("curated")}
            className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer shrink-0 pressable"
          >
            <Library className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
            <span>{t("sound.catalogButton")}</span>
          </button>
          <button
            type="button"
            onClick={() => onOpenCatalog("sb")}
            className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer shrink-0 pressable"
          >
            <Download className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
            <span>{t("sound.importShort")}</span>
          </button>
        </div>
      </div>

      {/* Active Signal Chain & Silence Diagnostics */}
      <ActiveSignalChain
        t={t}
        summary={chainSummary}
        busy={busy}
        onAction={onChainAction}
        onAutoPreamp={() => {
          clearAllDrafts();
          if (eqMode === "peq") onAutoSoftwarePeqPreamp();
          else onAutoPreamp();
        }}
        onMakeDefault={onMakeDefault}
        onUnmute={onUnmute}
        onDisableDirect={onDisableDirect}
      />

      {/* Direct Mode bypass banner (no duplicate Direct Mode toggle here) */}
      {directBypass && (
        <div
          role="status"
          className="flex items-start gap-2.5 px-3 py-2.5 rounded-[10px] border border-hairline bg-paper text-[0.75rem]"
        >
          <span
            aria-hidden="true"
            className="w-2 h-2 mt-1 rounded-full shrink-0 bg-[var(--status-success)]"
          />
          <div className="min-w-0">
            <div className="font-medium text-ink">{t("sound.directActive")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">
              {apoReady ? t("sound.directApoNote") : t("sound.directProfileNote")}
            </div>
          </div>
        </div>
      )}

      {/* S/PDIF Direct warning banner (optical out only; DSP controls stay active for analog Line-Out) */}
      {spdifDirectBypass && (
        <div
          role="status"
          className="flex items-start gap-2.5 px-3 py-2.5 rounded-[10px] border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.75rem] text-[var(--status-warn-text)]"
        >
          <span
            aria-hidden="true"
            className="w-2 h-2 mt-1 rounded-full shrink-0 bg-[var(--status-warn)]"
          />
          <div className="min-w-0">
            <div className="font-medium">{t("sound.spdifDirectActive")}</div>
            <div className="text-[0.6875rem] opacity-85 mt-0.5">
              {t("sound.spdifDirectNote")}
            </div>
          </div>
        </div>
      )}

      {/* Profiles & Scout Mode toolbar */}
      <div className="flex items-center justify-between gap-2 min-w-0">
        <div className="flex items-center gap-1 min-w-0 flex-1">
          <div
            ref={chipStripRef}
            role="group"
            aria-label={t("sound.profiles")}
            title={t("sound.profileDragHint")}
            className="relative g6-scroll inline-flex items-center p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5 min-w-0 max-w-full overflow-x-auto"
          >
            {quickProfiles.map((prof) => {
              const active = activeProfileId === prof.id;
              const isPinned = pinnedIds.includes(prof.id);
              const isDragging = draggingChipId === prof.id;
              return (
                <button
                  key={prof.id}
                  type="button"
                  data-profile-chip-id={prof.id}
                  disabled={hidUnavailable}
                  aria-pressed={active}
                  onPointerDown={(e) => {
                    if (e.button !== 0 || hidUnavailable || !isPinned) return;
                    suppressClickIdRef.current = null;
                    dragChipRef.current = {
                      id: prof.id,
                      pointerId: e.pointerId,
                      startX: e.clientX,
                      dragging: false,
                      dropIndex: null,
                      target: e.currentTarget,
                    };
                    e.currentTarget.setPointerCapture(e.pointerId);
                  }}
                  onPointerMove={(e) => {
                    const st = dragChipRef.current;
                    if (!st || st.pointerId !== e.pointerId || st.id !== prof.id) return;
                    if (!st.dragging && Math.abs(e.clientX - st.startX) >= 10) {
                      st.dragging = true;
                      setDraggingChipId(prof.id);
                      document.documentElement.classList.add("g6-dragging-cursor");
                    }
                    if (!st.dragging) return;
                    const slot = computeDropSlot(e.clientX, prof.id);
                    if (slot) {
                      st.dropIndex = slot.insertIdx;
                      setDropMarkerStyle(slot.marker);
                    }
                  }}
                  onPointerUp={(e) => {
                    const st = dragChipRef.current;
                    if (!st || st.pointerId !== e.pointerId) return;
                    if (st.dragging) {
                      suppressClickIdRef.current = prof.id;
                      if (st.dropIndex !== null) {
                        commitReorder(st.id, st.dropIndex);
                      }
                    }
                    endChipDrag();
                  }}
                  onPointerCancel={() => {
                    if (dragChipRef.current) endChipDrag();
                  }}
                  onLostPointerCapture={() => {
                    if (dragChipRef.current) endChipDrag();
                  }}
                  onDoubleClick={() => startRename(prof)}
                  onKeyDown={(e) => handleChipKeyDown(e, prof.id)}
                  onClick={() => {
                    if (suppressClickIdRef.current === prof.id) {
                      suppressClickIdRef.current = null;
                      return;
                    }
                    clearAllDrafts();
                    onApplyProfile(prof.id);
                  }}
                  className={`min-h-7 px-2 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap shrink-0 select-none cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
                    active
                      ? "bg-ink text-panel"
                      : "bg-transparent text-ink-muted hover:text-ink"
                  } ${isDragging ? "opacity-55 scale-[0.98]" : ""}`}
                >
                  {profileDisplayName(t, prof)}
                </button>
              );
            })}
          </div>

          {renamingProfile ? (
            <form
              onSubmit={submitRename}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  e.preventDefault();
                  e.stopPropagation();
                  setRenamingProfileId(null);
                  setRenameDraft("");
                }
              }}
              className="inline-flex items-center gap-1 shrink-0"
            >
              <input
                type="text"
                value={renameDraft}
                onChange={(e) => setRenameDraft(e.target.value)}
                placeholder={t("sound.profileNamePlaceholder")}
                aria-label={t("sound.profileRename")}
                autoFocus
                className="w-32 min-h-7 px-2 rounded-md border border-control bg-panel text-[0.75rem] text-ink"
              />
              <button
                type="submit"
                disabled={!renameDraft.trim()}
                className="min-h-7 px-2 rounded-md bg-ink text-panel text-[0.6875rem] font-medium cursor-pointer disabled:opacity-45 pressable"
              >
                {t("sound.profileRenameConfirm")}
              </button>
              <button
                type="button"
                onClick={() => {
                  setRenamingProfileId(null);
                  setRenameDraft("");
                }}
                className="min-h-7 px-2 rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink text-[0.6875rem] font-medium cursor-pointer pressable"
              >
                {t("sound.profileCancel")}
              </button>
            </form>
          ) : activeProfile && confirmDeleteActive ? (
            <div className="inline-flex items-center gap-1 shrink-0">
              <span className="text-[0.6875rem] text-ink-muted">{t("sound.profileConfirmDelete")}</span>
              <button
                type="button"
                onClick={() => {
                  setConfirmDeleteActive(false);
                  onDeleteProfile(activeProfile.id);
                }}
                className="min-h-7 px-2 rounded-md bg-[var(--status-error)] text-white text-[0.6875rem] font-medium cursor-pointer pressable"
              >
                {t("sound.profileConfirmDeleteYes")}
              </button>
              <button
                type="button"
                onClick={() => setConfirmDeleteActive(false)}
                className="min-h-7 px-2 rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink text-[0.6875rem] font-medium cursor-pointer pressable"
              >
                {t("sound.profileCancel")}
              </button>
            </div>
          ) : (
            <>
              {activeProfile && (
                <>
                  <button
                    type="button"
                    aria-label={t("sound.profileRename")}
                    title={t("sound.profileRename")}
                    onClick={() => startRename(activeProfile)}
                    className="w-7 h-7 inline-flex items-center justify-center rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink hover:bg-selection cursor-pointer shrink-0 pressable"
                  >
                    <Pencil className="w-3.5 h-3.5" strokeWidth={1.75} />
                  </button>
                  <button
                    type="button"
                    aria-label={t("sound.profileDelete")}
                    title={t("sound.profileDelete")}
                    onClick={() => setConfirmDeleteActive(true)}
                    className="w-7 h-7 inline-flex items-center justify-center rounded-md border border-hairline bg-panel text-ink-muted hover:text-[var(--status-error)] hover:bg-selection cursor-pointer shrink-0 pressable"
                  >
                    <Trash2 className="w-3.5 h-3.5" strokeWidth={1.75} />
                  </button>
                </>
              )}

              {savingProfile ? (
                <form
                  onSubmit={submitSaveProfile}
                  onKeyDown={(e) => {
                    if (e.key === "Escape") {
                      e.preventDefault();
                      e.stopPropagation();
                      setSavingProfile(false);
                      setProfileName("");
                    }
                  }}
                  className="inline-flex items-center gap-1.5 shrink-0"
                >
                  <input
                    type="text"
                    value={profileName}
                    onChange={(e) => setProfileName(e.target.value)}
                    placeholder={t("sound.profileNamePlaceholder")}
                    aria-label={t("sound.profileNamePlaceholder")}
                    autoFocus
                    className="w-32 min-h-7 px-2 rounded-md border border-control bg-panel text-[0.75rem] text-ink placeholder:text-ink-muted"
                  />
                  <button
                    type="submit"
                    disabled={!profileName.trim()}
                    className="min-h-7 px-2.5 rounded-md bg-ink text-panel text-[0.6875rem] font-medium cursor-pointer disabled:opacity-45 pressable"
                  >
                    {t("sound.profileConfirmSave")}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setSavingProfile(false);
                      setProfileName("");
                    }}
                    className="min-h-7 px-2 rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink text-[0.6875rem] font-medium cursor-pointer pressable"
                  >
                    {t("sound.profileCancel")}
                  </button>
                </form>
              ) : (
                <button
                  type="button"
                  onClick={() => setSavingProfile(true)}
                  className="inline-flex items-center gap-1 min-h-7 px-2.5 py-1 rounded-md border border-hairline bg-panel text-ink-muted hover:text-ink hover:bg-selection text-[0.6875rem] font-medium cursor-pointer shrink-0 pressable"
                >
                  <Plus className="w-3 h-3 shrink-0" />
                  <span>{t("sound.profileSave")}</span>
                </button>
              )}
            </>
          )}
        </div>

        <div className="flex items-center gap-2.5 shrink-0">
          <div
            role="group"
            aria-label={t("sound.abLabel")}
            className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5"
          >
            {(["a", "b"] as const).map((slot) => {
              const active = abSlot === slot;
              return (
                <button
                  key={slot}
                  type="button"
                  disabled={abDisabled}
                  aria-pressed={active}
                  onClick={() => {
                    if (slot !== abSlot) {
                      clearAllDrafts();
                      onSwitchAbSlot(slot);
                    }
                  }}
                  className={`min-h-6 min-w-7 px-2 py-0.5 rounded-[6px] text-[0.75rem] font-semibold cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed pressable ${
                    active
                      ? "bg-ink text-panel"
                      : "bg-transparent text-ink-muted hover:text-ink"
                  }`}
                >
                  {slot === "a" ? t("sound.abSlotA") : t("sound.abSlotB")}
                </button>
              );
            })}
          </div>

          <div className="flex items-center gap-2 shrink-0">
            <label
              htmlFor="sound-scout-mode"
              className="text-[0.75rem] font-medium text-ink-soft cursor-pointer"
            >
              {t("sound.scoutMode")}
            </label>
            <MonoSwitch
              id="sound-scout-mode"
              checked={hid.scoutActive}
              disabled={sbxMasterDisabled}
              onChange={onSetScoutMode}
            />
          </div>
        </div>
      </div>

      {/* Scout Mode firmware-exclusive honest status banner */}
      {scoutConflict && (
        <div
          role="status"
          className="flex items-center gap-2 px-3 py-2 rounded-[8px] border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.75rem] text-[var(--status-warn-text)]"
        >
          <span
            aria-hidden="true"
            className="w-2 h-2 rounded-full shrink-0 bg-[var(--status-warn)]"
          />
          <span>{t("sound.scoutActiveBanner")}</span>
        </div>
      )}

      {/* Simultaneous SBX + EQ Grid (PEQ stays crisp over Direct Mode) */}
      <div
        data-bypassed={directBypass ? "true" : "false"}
        className="grid grid-cols-2 gap-3 min-w-0"
      >
        {/* Card 1: SBX Acoustic Engine */}
        <div
          className={`bg-paper border border-hairline rounded-[10px] p-3.5 flex flex-col gap-3 min-w-0 transition-opacity duration-150 ${
            directBypass ? "opacity-50" : ""
          }`}
        >
          <div className="flex items-center justify-between gap-2 pb-1 border-b border-subtle">
            <label
              htmlFor="sbx-master-switch"
              className="text-[0.8125rem] font-semibold text-ink cursor-pointer"
            >
              {t("sound.sbxTitle")}
            </label>
            <MonoSwitch
              id="sbx-master-switch"
              checked={hid.sbxActive}
              disabled={sbxMasterDisabled}
              onChange={onSetSbxMaster}
            />
          </div>

          <div
            className={`flex flex-col gap-2.5 transition-opacity duration-150 ${
              !directBypass && !hid.sbxActive ? "opacity-60" : ""
            }`}
          >
            {sbxRows.map((row) => {
              const sliderKey = `sbx_${row.effect}`;
              const val = getVal(sliderKey, row.level);
              const label = t(row.labelKey);
              const rowSwitchDisabled = sbxSubDisabled || Boolean(row.scoutSuspended);
              const rowSliderDisabled = rowSwitchDisabled || !row.enabled;

              return (
                <div
                  key={row.effect}
                  data-scout-suspended={row.scoutSuspended ? "true" : "false"}
                  className={`flex flex-col gap-1 ${!directBypass && row.scoutSuspended ? "opacity-50" : ""}`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2 min-w-0">
                      <MonoSwitch
                        compact
                        checked={row.enabled}
                        disabled={rowSwitchDisabled}
                        ariaLabel={label}
                        onChange={(next) => onSetSbxEffect(row.effect, next, undefined)}
                      />
                      <span className="text-[0.75rem] font-medium text-ink truncate">{label}</span>
                      {row.scoutSuspended && (
                        <span className="px-1.5 py-0.25 text-[0.625rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
                          {t("sound.scoutPaused")}
                        </span>
                      )}
                    </div>
                    <span className="text-[0.75rem] text-ink-soft tabular-nums shrink-0">
                      {`${val}%`}
                    </span>
                  </div>

                  <input
                    type="range"
                    min={0}
                    max={100}
                    step={1}
                    value={val}
                    disabled={rowSliderDisabled}
                    aria-label={label}
                    aria-valuetext={`${val}%`}
                    onPointerDown={() => draggingKeysRef.current.add(sliderKey)}
                    onChange={(e) => {
                      const next = Number(e.target.value);
                      scheduleSlider(sliderKey, next, () =>
                        onSetSbxEffect(row.effect, undefined, next)
                      );
                    }}
                    onPointerUp={() => commitSlider(sliderKey)}
                    onPointerCancel={() => commitSlider(sliderKey)}
                    onBlur={() => commitSlider(sliderKey)}
                    style={{ "--slider-pct": `${row.enabled ? val : 0}%` } as React.CSSProperties}
                    className={`g6-slider ${!directBypass && !row.enabled ? "opacity-75" : ""}`}
                  />

                  {/* Bass Crossover sub-control */}
                  {row.effect === "bass" && (
                    <div className="flex items-center gap-2 pl-9 pt-0.5">
                      <span className="text-[0.6875rem] text-ink-muted shrink-0">
                        {t("sound.sbx.bassXover")}
                      </span>
                      <input
                        type="range"
                        min={10}
                        max={300}
                        step={5}
                        value={bassXover}
                        disabled={rowSliderDisabled}
                        aria-label={t("sound.sbx.bassXover")}
                        aria-valuetext={`${bassXover} Hz`}
                        onPointerDown={() => draggingKeysRef.current.add("bass_xover")}
                        onChange={(e) => {
                          const next = Number(e.target.value);
                          scheduleSlider("bass_xover", next, () => onSetBassXover(next));
                        }}
                        onPointerUp={() => commitSlider("bass_xover")}
                        onPointerCancel={() => commitSlider("bass_xover")}
                        onBlur={() => commitSlider("bass_xover")}
                        style={
                          {
                            "--slider-pct": `${((bassXover - 10) / 290) * 100}%`,
                          } as React.CSSProperties
                        }
                        className="g6-slider flex-1 min-w-0"
                      />
                      <span className="text-[0.6875rem] text-ink-muted tabular-nums shrink-0 min-w-[3.25rem] text-right">
                        {`${bassXover} Hz`}
                      </span>
                    </div>
                  )}

                  {/* Smart Volume Mode sub-control */}
                  {row.effect === "smart_volume" && (
                    <div className="flex items-center justify-end pl-9 pt-0.5">
                      <div
                        role="group"
                        aria-label={t("sound.sbx.smartMode")}
                        className="inline-flex p-0.5 rounded-[7px] bg-window border border-hairline gap-0.5"
                      >
                        {SMART_VOL_MODES.map((m) => {
                          const active = sbx.smartVolumeMode === m.id;
                          return (
                            <button
                              key={m.id}
                              type="button"
                              disabled={rowSliderDisabled}
                              aria-pressed={active}
                              onClick={() => onSetSmartVolumeMode(m.id)}
                              className={`min-h-6 px-2 py-0.5 rounded-[5px] text-[0.6875rem] font-medium cursor-pointer disabled:opacity-45 pressable ${
                                active
                                  ? "bg-ink text-panel"
                                  : "bg-transparent text-ink-muted hover:text-ink"
                              }`}
                            >
                              {t(m.labelKey)}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>

        {/* Card 2: Hardware 10-Band EQ / Software Parametric EQ */}
        <div
          data-scout-suspended={eqMode === "hardware" && scoutConflict ? "true" : "false"}
          className={`bg-paper border border-hairline rounded-[10px] p-3.5 flex flex-col gap-3 min-w-0 transition-opacity duration-150 ${
            eqMode === "hardware" && directBypass ? "opacity-45" : ""
          }`}
        >
          <div className="flex flex-col gap-2 pb-1.5 border-b border-subtle">
            <div className="flex items-center justify-between gap-2 min-w-0">
              <div className="flex items-center gap-2 min-w-0">
                <label
                  htmlFor="eq-master-switch"
                  className="text-[0.8125rem] font-semibold text-ink cursor-pointer truncate"
                >
                  {t("sound.eqTitle")}
                </label>
                {eqMode === "hardware" && (directBypass || spdifDirectBypass) ? (
                  <span className="px-1.5 py-0.25 text-[0.625rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
                    {t("sound.eqBypassedBadge")}
                  </span>
                ) : eqMode === "peq" && !apoReady ? (
                  <span className="px-1.5 py-0.25 text-[0.625rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
                    {softwareDspStatus.apoConnected
                      ? t("sound.peqApoPaused")
                      : t("sound.peqApoDisconnected")}
                  </span>
                ) : eqMode === "hardware" && scoutConflict ? (
                  <span className="px-1.5 py-0.25 text-[0.625rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
                    {t("sound.scoutPaused")}
                  </span>
                ) : (
                  eqMode === "hardware" &&
                  focusedEqLabel && (
                    <span className="text-[0.6875rem] text-ink-muted tabular-nums truncate">
                      {focusedEqLabel}
                    </span>
                  )
                )}
              </div>
              <MonoSwitch
                id="eq-master-switch"
                checked={eqMode === "peq" ? softwareDsp.peqEnabled : eq.enabled}
                disabled={eqMode === "hardware" ? hwEqSwitchDisabled : peqDisabled}
                onChange={eqMode === "peq" ? onSetSoftwarePeqEnabled : onSetEqEnabled}
              />
            </div>

            <div className="flex flex-wrap items-center justify-between gap-1.5 min-w-0">
              <div
                role="group"
                aria-label={t("sound.eqModeLabel")}
                className="inline-flex p-0.5 rounded-[7px] bg-window border border-hairline gap-0.5 shrink-0"
              >
                {(["hardware", "peq"] as const).map((m) => {
                  const active = eqMode === m;
                  const live = m === "hardware" ? hwEqLive : peqLive;
                  return (
                    <button
                      key={m}
                      type="button"
                      aria-pressed={active}
                      onClick={() => onSetEqMode(m)}
                      className={`inline-flex items-center gap-1.5 min-h-6 px-2 py-0.5 rounded-[5px] text-[0.6875rem] font-medium whitespace-nowrap cursor-pointer pressable ${
                        active
                          ? "bg-ink text-panel"
                          : "bg-transparent text-ink-muted hover:text-ink"
                      }`}
                    >
                      <span
                        aria-hidden="true"
                        className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                          live ? "bg-[var(--status-success)]" : "bg-transparent"
                        }`}
                      />
                      <span>
                        {m === "hardware" ? t("sound.eqMode.hardware") : t("sound.eqMode.peq")}
                      </span>
                    </button>
                  );
                })}
              </div>

              <div className="flex items-center gap-1 shrink-0">
                <button
                  type="button"
                  disabled={eqMode === "hardware" ? hwEqControlsDisabled : peqControlsDisabled}
                  onClick={() => {
                    clearAllDrafts();
                    if (eqMode === "peq") onAutoSoftwarePeqPreamp();
                    else onAutoPreamp();
                  }}
                  className="inline-flex items-center gap-1 min-h-6 px-1.5 py-0.5 rounded border border-hairline bg-panel text-[0.6875rem] font-medium text-ink-muted hover:text-ink hover:bg-selection cursor-pointer disabled:opacity-45 whitespace-nowrap pressable"
                >
                  <Sparkles className="w-3 h-3 shrink-0" />
                  <span>{t("sound.eqAutoPreamp")}</span>
                </button>
                <button
                  type="button"
                  disabled={eqMode === "hardware" ? hwEqControlsDisabled : peqControlsDisabled}
                  onClick={() => {
                    clearAllDrafts();
                    if (eqMode === "peq") onResetSoftwarePeqFlat();
                    else onResetEqFlat();
                  }}
                  className="inline-flex items-center gap-1 min-h-6 px-1.5 py-0.5 rounded border border-hairline bg-panel text-[0.6875rem] font-medium text-ink-muted hover:text-ink hover:bg-selection cursor-pointer disabled:opacity-45 whitespace-nowrap pressable"
                >
                  <RotateCcw className="w-3 h-3 shrink-0" />
                  <span>{t("sound.eqReset")}</span>
                </button>
              </div>
            </div>
          </div>

          {doubleEqRisk && (
            <div
              role="status"
              className="flex flex-wrap items-center justify-between gap-2 px-2.5 py-2 rounded-[8px] border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.6875rem] text-[var(--status-warn-text)]"
            >
              <div className="min-w-0">
                <div className="font-medium">{t("sound.doubleEqTitle")}</div>
                <div className="opacity-85">{t("sound.doubleEqDesc")}</div>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  disabled={hidUnavailable}
                  onClick={() => onSetEqEnabled(false)}
                  className="min-h-6 px-2 py-0.5 rounded border border-[var(--status-warn-border)] bg-panel text-ink font-medium cursor-pointer shrink-0 disabled:opacity-45 pressable"
                >
                  {t("sound.doubleEqDisableHw")}
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => onSetSoftwarePeqEnabled(false)}
                  className="min-h-6 px-2 py-0.5 rounded border border-[var(--status-warn-border)] bg-panel text-ink font-medium cursor-pointer shrink-0 disabled:opacity-45 pressable"
                >
                  {t("sound.doubleEqDisableSw")}
                </button>
              </div>
            </div>
          )}

          {eqMode === "peq" ? (
            <div className="flex flex-col gap-2 min-w-0">
              <div className="flex items-center justify-between gap-2">
                <span className="px-1.5 py-0.5 text-[0.625rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
                  {hid.output === "speakers"
                    ? t("sound.peqOutputHintSpk")
                    : t("sound.peqOutputHintHp")}
                </span>
              </div>
              {!apoReady && (
                <div className="px-2.5 py-1.5 rounded-[8px] border border-hairline bg-panel text-[0.6875rem] text-ink-muted">
                  {t("sound.peqApoHint")}
                </div>
              )}
              <div className={!apoReady || !softwareDsp.peqEnabled ? "opacity-45" : ""}>
                <PeqEditor
                  key={`${hid.output}-${draftResetToken}`}
                  t={t}
                  peq={softwareDsp.peq}
                  enabled={softwareDsp.peqEnabled}
                  disabled={peqControlsDisabled}
                  canLoadFromProfile={Boolean(activeProfile?.parametricEq)}
                  onLoadFromProfile={() => {
                    if (activeProfile) onLoadSoftwarePeqFromProfile(activeProfile.id);
                  }}
                  onChangePreamp={onSetSoftwarePeqPreamp}
                  onChangeBand={onSetSoftwarePeqBand}
                />
              </div>
            </div>
          ) : (
            <div
              className={`flex-1 flex flex-col justify-center gap-2 transition-opacity duration-150 ${
                !eq.enabled || scoutConflict || spdifDirectBypass ? "opacity-45" : ""
              }`}
            >
            <EqCurveChart
              bands={liveBands}
              preamp={preampVal}
              enabled={eq.enabled}
              disabled={hwEqControlsDisabled}
              ariaLabel={t("sound.eqCurveLabel")}
              clippingHint={t("sound.eqClippingHint")}
              onChangeBand={(idx, db) => {
                const key = `eq_band_${idx}`;
                draggingKeysRef.current.add(key);
                const band = EQ_BAND_LABELS[idx];
                if (band) setFocusedEqLabel(`${band.full} · ${formatDbFull(db)}`);
                scheduleSlider(key, db, () => onSetEqBand(idx, db));
              }}
              onCommitBand={(idx) => commitSlider(`eq_band_${idx}`)}
              onHoverBand={(idx) => {
                if (idx === null) {
                  setFocusedEqLabel(null);
                  return;
                }
                const band = EQ_BAND_LABELS[idx];
                if (band) {
                  setFocusedEqLabel(`${band.full} · ${formatDbFull(liveBands[idx] ?? 0)}`);
                }
              }}
            />

            <div className="relative">
              <div
                aria-hidden="true"
                className="pointer-events-none absolute inset-x-0 top-1/2 border-t border-dashed border-hairline"
              />
              <div className="relative grid grid-cols-11 gap-0.5 items-end min-w-0 py-1">
                {/* Preamp column */}
                <div className="flex flex-col items-center gap-1.5 min-w-0 border-r border-subtle pr-0.5">
                  <span className="text-[0.625rem] text-ink-soft tabular-nums leading-none">
                    {formatDbShort(preampVal)}
                  </span>
                  <input
                    type="range"
                    min={-12}
                    max={12}
                    step={0.5}
                    value={preampVal}
                    disabled={hwEqControlsDisabled}
                    aria-label={t("sound.eqPreamp")}
                    aria-valuetext={formatDbFull(preampVal)}
                    onPointerDown={() => draggingKeysRef.current.add("eq_preamp")}
                    onFocus={() => setFocusedEqLabel(`${t("sound.eqPreamp")} · ${formatDbFull(preampVal)}`)}
                    onChange={(e) => {
                      const next = Number(e.target.value);
                      setFocusedEqLabel(`${t("sound.eqPreamp")} · ${formatDbFull(next)}`);
                      scheduleSlider("eq_preamp", next, () => onSetEqPreamp(next));
                    }}
                    onPointerUp={() => commitSlider("eq_preamp")}
                    onPointerCancel={() => commitSlider("eq_preamp")}
                    onBlur={() => {
                      commitSlider("eq_preamp");
                      setFocusedEqLabel(null);
                    }}
                    style={eqFillStyle(preampVal)}
                    className="g6-eq-slider"
                  />
                  <span className="text-[0.625rem] font-medium text-ink-muted tabular-nums leading-none">
                    {t("sound.eqPreShort")}
                  </span>
                </div>

                {/* 10 Hardware Bands: 31 Hz – 16 kHz */}
                {EQ_BAND_LABELS.map((band, idx) => {
                  const key = `eq_band_${idx}`;
                  const val = getVal(key, eq.bands[idx] ?? 0);
                  return (
                    <div key={band.short} className="flex flex-col items-center gap-1.5 min-w-0">
                      <span className="text-[0.625rem] text-ink-soft tabular-nums leading-none">
                        {formatDbShort(val)}
                      </span>
                      <input
                        type="range"
                        min={-12}
                        max={12}
                        step={0.5}
                        value={val}
                        disabled={hwEqControlsDisabled}
                        aria-label={band.full}
                        aria-valuetext={formatDbFull(val)}
                        onPointerDown={() => draggingKeysRef.current.add(key)}
                        onFocus={() => setFocusedEqLabel(`${band.full} · ${formatDbFull(val)}`)}
                        onChange={(e) => {
                          const next = Number(e.target.value);
                          setFocusedEqLabel(`${band.full} · ${formatDbFull(next)}`);
                          scheduleSlider(key, next, () => onSetEqBand(idx, next));
                        }}
                        onPointerUp={() => commitSlider(key)}
                        onPointerCancel={() => commitSlider(key)}
                        onBlur={() => {
                          commitSlider(key);
                          setFocusedEqLabel(null);
                        }}
                        style={eqFillStyle(val)}
                        className="g6-eq-slider"
                      />
                      <span className="text-[0.625rem] text-ink-muted tabular-nums leading-none">
                        {band.short}
                      </span>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>
          )}
        </div>
      </div>

      {/* Equalizer APO Software DSP panel */}
      <SoftwareDspPanel
        t={t}
        settings={softwareDsp}
        status={softwareDspStatus}
        output={hid.output}
        opticalActive={opticalActive}
        sampleRate={state.audio.sampleRate}
        bitsPerSample={state.audio.bitsPerSample}
        directMode={directBypass}
        busy={busy}
        onRefresh={onRefreshApo}
        onConnect={onConnectApo}
        onDisconnect={onDisconnectApo}
        onOpenSite={onOpenApoSite}
        onSetEnabled={onSetSoftwareDspEnabled}
        onSetCrossfeed={onSetCrossfeed}
        onSetOpticalVolumeEnabled={onSetOpticalVolumeEnabled}
      />
    </section>
  );
}
