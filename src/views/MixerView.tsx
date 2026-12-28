import { useEffect, useRef, useState } from "react";
import { Mic, MicOff, Volume2, VolumeX } from "lucide-react";
import type { AppStateSnapshot, InputKind, MicSwitch } from "../api/types";
import type { I18nKey } from "../i18n";

interface MixerViewProps {
  t: (key: I18nKey) => string;
  state: AppStateSnapshot;
  busy: boolean;
  onSetBalance: (balance: number) => Promise<void> | void;
  onSetInputLevel: (kind: InputKind, volume?: number, muted?: boolean) => Promise<void> | void;
  onToggleMicMute: () => void;
  onSetVoiceSwitch: (sw: MicSwitch, enabled: boolean) => void;
  onSetNoiseReductionLevel: (level: number) => Promise<void> | void;
  onSetMicBoost: (db: number) => void;
}

const MIC_BOOST_STEPS = [0, 10, 20, 30] as const;

function MonoSwitch({
  id,
  checked,
  disabled,
  onChange,
}: {
  id: string;
  checked: boolean;
  disabled?: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <button
      id={id}
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`w-[2.125rem] h-5 rounded-full border relative shrink-0 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed transition-colors duration-150 ${
        checked ? "bg-ink border-ink" : "bg-transparent border-control"
      }`}
    >
      <span
        aria-hidden="true"
        className={`block w-3.5 h-3.5 rounded-full transition-transform duration-150 ${
          checked
            ? "translate-x-[1rem] bg-panel"
            : "translate-x-[0.125rem] bg-ink-muted"
        }`}
      />
    </button>
  );
}

export function MixerView({
  t,
  state,
  busy,
  onSetBalance,
  onSetInputLevel,
  onToggleMicMute,
  onSetVoiceSwitch,
  onSetNoiseReductionLevel,
  onSetMicBoost,
}: MixerViewProps) {
  const { hid, audio } = state;
  const { voice } = hid;
  const hidUnavailable = hid.connection !== "connected" || busy;
  const opticalActive =
    hid.output === "speakers" &&
    (state.outputMemory.speakerConnection === "optical" || hid.spdifMode === "direct");
  const balanceUnavailable = !audio.endpointFound || opticalActive;
  const externalMicActive = audio.inputs.some(
    (inp) => inp.kind === "external_mic" && inp.status === "active"
  );

  const [balanceDraft, setBalanceDraft] = useState(audio.balance);
  const [nrDraft, setNrDraft] = useState(voice.noiseReductionLevel);
  const [inputDrafts, setInputDrafts] = useState<Partial<Record<InputKind, number>>>({});
  const draggingRef = useRef<Set<string>>(new Set());
  const timersRef = useRef<Map<string, number>>(new Map());
  const pendingRef = useRef<Map<string, number>>(new Map());

  useEffect(() => {
    if (balanceUnavailable) {
      draggingRef.current.delete("balance");
      const existing = timersRef.current.get("balance");
      if (existing !== undefined) {
        window.clearTimeout(existing);
        timersRef.current.delete("balance");
      }
      pendingRef.current.delete("balance");
      setBalanceDraft(audio.balance);
    }
  }, [balanceUnavailable, audio.balance]);

  useEffect(() => {
    if (!draggingRef.current.has("balance") && !pendingRef.current.has("balance")) {
      setBalanceDraft(audio.balance);
    }
  }, [audio.balance]);

  useEffect(() => {
    if (!draggingRef.current.has("nr") && !pendingRef.current.has("nr")) {
      setNrDraft(voice.noiseReductionLevel);
    }
  }, [voice.noiseReductionLevel]);

  useEffect(() => {
    setInputDrafts((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const inp of audio.inputs) {
        if (
          !draggingRef.current.has(inp.kind) &&
          !pendingRef.current.has(inp.kind) &&
          inp.kind in next
        ) {
          delete next[inp.kind];
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, [audio.inputs]);

  useEffect(() => {
    const timers = timersRef.current;
    return () => {
      timers.forEach((id) => window.clearTimeout(id));
      timers.clear();
    };
  }, []);

  const cancelTimer = (key: string) => {
    const existing = timersRef.current.get(key);
    if (existing !== undefined) {
      window.clearTimeout(existing);
      timersRef.current.delete(key);
    }
  };

  const runTracked = (key: string, fn: () => Promise<void> | void) => {
    const seq = (pendingRef.current.get(key) ?? 0) + 1;
    pendingRef.current.set(key, seq);
    void Promise.resolve(fn()).finally(() => {
      if (pendingRef.current.get(key) === seq) {
        pendingRef.current.delete(key);
        if (!draggingRef.current.has(key) && key !== "balance" && key !== "nr") {
          clearInputDraft(key as InputKind);
        }
      }
    });
  };

  const schedule = (key: string, fn: () => Promise<void> | void) => {
    cancelTimer(key);
    timersRef.current.set(
      key,
      window.setTimeout(() => {
        timersRef.current.delete(key);
        runTracked(key, fn);
      }, 35)
    );
  };

  const clearInputDraft = (kind: InputKind) => {
    setInputDrafts((prev) => {
      if (!(kind in prev)) return prev;
      const next = { ...prev };
      delete next[kind];
      return next;
    });
  };

  const formatBalance = (val: number) => {
    if (val === 0) return "0";
    return val < 0
      ? `${t("mixer.balanceLeft")} ${Math.abs(val)}`
      : `${t("mixer.balanceRight")} ${val}`;
  };

  const balancePct = ((balanceDraft + 100) / 200) * 100;
  const balanceStart = Math.min(50, balancePct);
  const balanceEnd = Math.max(50, balancePct);

  const inputLabel = (kind: InputKind) => t(`mixer.input.${kind}` as I18nKey);
  const statusLabel = (status: string) => t(`mixer.status.${status}` as I18nKey);

  return (
    <section aria-labelledby="mixer-heading" className="flex flex-col gap-4">
      <div>
        <h1 id="mixer-heading" className="text-[1.25rem] font-semibold text-ink leading-[1.2] m-0">
          {t("mixer.title")}
        </h1>
        <p className="text-[0.75rem] text-ink-muted mt-1 mb-0">{t("mixer.subtitle")}</p>
      </div>

      {/* Card 1: L/R Balance & Capture / Monitoring Inputs (NO playback master volume duplicate) */}
      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-1 flex flex-col">
        {/* L / R Balance */}
        <div className="grid grid-cols-[12rem_minmax(0,1fr)_auto] items-center gap-3 py-3 border-b border-subtle">
          <label htmlFor="mixer-balance" className="text-[0.8125rem] font-medium text-ink min-w-0 truncate">
            {t("mixer.balance")}
          </label>
          <div className="relative flex items-center min-w-0">
            <span
              aria-hidden="true"
              className="pointer-events-none absolute left-1/2 -translate-x-1/2 w-px h-3 bg-control"
            />
            <input
              id="mixer-balance"
              type="range"
              min={-100}
              max={100}
              step={1}
              value={balanceDraft}
              disabled={balanceUnavailable}
              aria-disabled={opticalActive ? "true" : undefined}
              title={opticalActive ? t("dock.opticalVolumeHint") : undefined}
              aria-valuetext={formatBalance(balanceDraft)}
              onPointerDown={() => draggingRef.current.add("balance")}
              onChange={(e) => {
                const next = Number(e.target.value);
                setBalanceDraft(next);
                schedule("balance", () => onSetBalance(next));
              }}
              onPointerUp={() => {
                draggingRef.current.delete("balance");
                cancelTimer("balance");
                runTracked("balance", () => onSetBalance(balanceDraft));
              }}
              onPointerCancel={() => {
                draggingRef.current.delete("balance");
                cancelTimer("balance");
              }}
              onBlur={() => {
                draggingRef.current.delete("balance");
                cancelTimer("balance");
              }}
              style={
                {
                  "--slider-start": `${balanceStart}%`,
                  "--slider-end": `${balanceEnd}%`,
                } as React.CSSProperties
              }
              className="g6-slider g6-slider-center w-full"
            />
          </div>
          <div className="flex items-center gap-2 shrink-0 justify-end">
            <span className="text-[0.75rem] text-ink-soft tabular-nums min-w-[2.5rem] text-right">
              {formatBalance(balanceDraft)}
            </span>
            {balanceDraft !== 0 && (
              <button
                type="button"
                disabled={balanceUnavailable}
                aria-disabled={opticalActive ? "true" : undefined}
                title={opticalActive ? t("dock.opticalVolumeHint") : undefined}
                onClick={() => {
                  cancelTimer("balance");
                  setBalanceDraft(0);
                  onSetBalance(0);
                }}
                className="min-h-6 px-2 py-0.5 rounded border border-hairline bg-panel text-[0.6875rem] font-medium text-ink-muted hover:text-ink hover:bg-selection cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed pressable"
              >
                {t("mixer.balanceCenter")}
              </button>
            )}
          </div>
        </div>

        {/* Inputs & Mic Monitoring */}
        {audio.inputs.map((inp, idx) => {
          const isLast = idx === audio.inputs.length - 1;
          const active = inp.status === "active";
          const val = inputDrafts[inp.kind] ?? inp.volume;
          const label = inputLabel(inp.kind);

          return (
            <div
              key={inp.kind}
              className={`grid grid-cols-[12rem_minmax(0,1fr)_auto] items-center gap-3 py-3 ${
                !isLast ? "border-b border-subtle" : ""
              }`}
            >
              <div className="min-w-0">
                <div className="text-[0.8125rem] font-medium text-ink truncate">{label}</div>
                {inp.endpointName && (
                  <div className="text-[0.6875rem] text-ink-muted truncate mt-0.5">
                    {inp.endpointName}
                  </div>
                )}
              </div>

              {active ? (
                <>
                  <div className="flex items-center gap-2 min-w-0">
                    <button
                      type="button"
                      aria-label={inp.muted ? t("mixer.inputUnmute") : t("mixer.inputMute")}
                      aria-pressed={inp.muted}
                      onClick={() => onSetInputLevel(inp.kind, undefined, !inp.muted)}
                      className={`w-7 h-7 inline-flex items-center justify-center rounded-md shrink-0 cursor-pointer pressable ${
                        inp.muted
                          ? "bg-ink text-panel"
                          : "text-ink-muted hover:text-ink hover:bg-selection"
                      }`}
                    >
                      {inp.muted ? (
                        <VolumeX className="w-3.5 h-3.5" strokeWidth={1.75} />
                      ) : (
                        <Volume2 className="w-3.5 h-3.5" strokeWidth={1.75} />
                      )}
                    </button>
                    <input
                      type="range"
                      min={0}
                      max={100}
                      step={1}
                      value={val}
                      aria-label={label}
                      aria-valuetext={`${val}%`}
                      onPointerDown={() => draggingRef.current.add(inp.kind)}
                      onChange={(e) => {
                        const next = Number(e.target.value);
                        setInputDrafts((prev) => ({ ...prev, [inp.kind]: next }));
                        schedule(inp.kind, () => onSetInputLevel(inp.kind, next, undefined));
                      }}
                      onPointerUp={() => {
                        draggingRef.current.delete(inp.kind);
                        cancelTimer(inp.kind);
                        runTracked(inp.kind, () => onSetInputLevel(inp.kind, val, undefined));
                      }}
                      onPointerCancel={() => {
                        draggingRef.current.delete(inp.kind);
                        cancelTimer(inp.kind);
                        clearInputDraft(inp.kind);
                      }}
                      onBlur={() => {
                        draggingRef.current.delete(inp.kind);
                        cancelTimer(inp.kind);
                        clearInputDraft(inp.kind);
                      }}
                      style={{ "--slider-pct": `${inp.muted ? 0 : val}%` } as React.CSSProperties}
                      className={`g6-slider flex-1 min-w-0 ${inp.muted ? "opacity-60" : ""}`}
                    />
                  </div>
                  <span className="text-[0.75rem] text-ink-soft tabular-nums min-w-[2.5rem] text-right shrink-0">
                    {`${val}%`}
                  </span>
                </>
              ) : (
                <div className="col-span-2 flex items-center justify-end">
                  <span className="px-2 py-0.5 text-[0.6875rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
                    {statusLabel(inp.status)}
                  </span>
                </div>
              )}
            </div>
          );
        })}

        {/* Active hotkey mic mute quick row (hidden when external_mic slider row is already active) */}
        {audio.micControlAvailable && !externalMicActive && (
          <div className="flex items-center justify-between gap-4 py-3 border-t border-subtle">
            <div className="text-[0.8125rem] font-medium text-ink">
              {t("mixer.micMuteLabel")}
            </div>
            <button
              type="button"
              aria-pressed={audio.micMuted}
              onClick={onToggleMicMute}
              className={`inline-flex items-center gap-1.5 min-h-7 px-2.5 py-1 rounded-md border text-[0.75rem] font-medium cursor-pointer pressable ${
                audio.micMuted
                  ? "bg-ink text-panel border-ink"
                  : "bg-panel text-ink border-hairline hover:bg-selection"
              }`}
            >
              {audio.micMuted ? (
                <MicOff className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
              ) : (
                <Mic className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
              )}
              <span>{audio.micMuted ? t("mixer.micMuted") : t("mixer.micActive")}</span>
            </button>
          </div>
        )}
      </div>

      {/* Card 2: CrystalVoice */}
      <div
        className={`bg-paper border border-hairline rounded-[10px] px-4 py-1 flex flex-col transition-opacity duration-150 ${
          hid.directMode ? "opacity-55" : ""
        }`}
      >
        <div className="flex items-center justify-between gap-2 py-2.5 border-b border-subtle">
          <h2 className="text-[0.875rem] font-semibold text-ink m-0">{t("mixer.voiceTitle")}</h2>
          {hid.directMode && (
            <span className="px-2 py-0.5 text-[0.6875rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
              {t("mixer.voiceDirectBypass")}
            </span>
          )}
        </div>

        {/* Noise Reduction + Level */}
        <div className="flex flex-col gap-2 py-3 border-b border-subtle">
          <div className="flex items-center justify-between gap-3">
            <label htmlFor="cv-nr" className="text-[0.8125rem] font-medium text-ink cursor-pointer">
              {t("mixer.noiseReduction")}
            </label>
            <MonoSwitch
              id="cv-nr"
              checked={voice.noiseReductionEnabled}
              disabled={hidUnavailable || hid.directMode}
              onChange={(next) => onSetVoiceSwitch("noise_reduction", next)}
            />
          </div>
          <div className="flex items-center gap-3">
            <input
              type="range"
              min={0}
              max={100}
              step={1}
              value={nrDraft}
              disabled={hidUnavailable || hid.directMode || !voice.noiseReductionEnabled}
              aria-label={t("mixer.noiseReduction")}
              aria-valuetext={`${nrDraft}%`}
              onPointerDown={() => draggingRef.current.add("nr")}
              onChange={(e) => {
                const next = Number(e.target.value);
                setNrDraft(next);
                schedule("nr", () => onSetNoiseReductionLevel(next));
              }}
              onPointerUp={() => {
                draggingRef.current.delete("nr");
                cancelTimer("nr");
                runTracked("nr", () => onSetNoiseReductionLevel(nrDraft));
              }}
              onPointerCancel={() => {
                draggingRef.current.delete("nr");
                cancelTimer("nr");
              }}
              onBlur={() => {
                draggingRef.current.delete("nr");
                cancelTimer("nr");
              }}
              style={
                {
                  "--slider-pct": `${voice.noiseReductionEnabled ? nrDraft : 0}%`,
                } as React.CSSProperties
              }
              className={`g6-slider flex-1 min-w-0 ${!voice.noiseReductionEnabled ? "opacity-55" : ""}`}
            />
            <span className="text-[0.75rem] text-ink-soft tabular-nums min-w-[2.5rem] text-right shrink-0">
              {`${nrDraft}%`}
            </span>
          </div>
        </div>

        {/* Smart Volume */}
        <div className="flex items-center justify-between gap-3 py-3 border-b border-subtle">
          <label htmlFor="cv-svm" className="text-[0.8125rem] font-medium text-ink cursor-pointer">
            {t("mixer.smartVolume")}
          </label>
          <MonoSwitch
            id="cv-svm"
            checked={voice.smartVolumeEnabled}
            disabled={hidUnavailable || hid.directMode}
            onChange={(next) => onSetVoiceSwitch("smart_volume", next)}
          />
        </div>

        {/* Acoustic Echo Cancellation */}
        <div className="flex items-center justify-between gap-3 py-3 border-b border-subtle">
          <label htmlFor="cv-aec" className="text-[0.8125rem] font-medium text-ink cursor-pointer">
            {t("mixer.aec")}
          </label>
          <MonoSwitch
            id="cv-aec"
            checked={voice.aecEnabled}
            disabled={hidUnavailable || hid.directMode}
            onChange={(next) => onSetVoiceSwitch("echo_cancellation", next)}
          />
        </div>

        {/* Mic Boost (0 / 10 / 20 / 30 dB) */}
        <div className="flex items-center justify-between gap-4 py-3">
          <div className="min-w-0 flex-1">
            <div className="text-[0.8125rem] font-medium text-ink">{t("mixer.micBoost")}</div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">{t("mixer.micBoostDesc")}</div>
          </div>
          <div
            role="group"
            aria-label={t("mixer.micBoost")}
            className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5 shrink-0"
          >
            {MIC_BOOST_STEPS.map((db) => {
              const active = voice.micBoostDb === db;
              return (
                <button
                  key={db}
                  type="button"
                  disabled={hidUnavailable || hid.directMode}
                  aria-pressed={active}
                  onClick={() => onSetMicBoost(db)}
                  className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium tabular-nums whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
                    active ? "bg-ink text-panel" : "bg-transparent text-ink-muted hover:text-ink"
                  }`}
                >
                  {`${db} dB`}
                </button>
              );
            })}
          </div>
        </div>
      </div>
    </section>
  );
}
