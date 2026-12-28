import { useEffect, useMemo, useRef, useState } from "react";
import { AlertTriangle, Volume2, VolumeX } from "lucide-react";
import type { AppStateSnapshot, OutputTarget } from "../api/types";
import type { I18nKey } from "../i18n";
import { computeSignalChainSummary } from "../lib/signalChain";

interface HardwareDockProps {
  t: (key: I18nKey) => string;
  state: AppStateSnapshot;
  busy: boolean;
  onSetOutput: (target: OutputTarget) => void;
  onSetDirectMode: (enabled: boolean) => void;
  onSetVolume: (volume: number) => void;
  onSetMute: (muted: boolean) => void;
  onSetOpticalVolume: (db: number, muted?: boolean) => void;
}

export function HardwareDock({
  t,
  state,
  busy,
  onSetOutput,
  onSetDirectMode,
  onSetVolume,
  onSetMute,
  onSetOpticalVolume,
}: HardwareDockProps) {
  const { hid, audio } = state;
  const optDsp = state.outputMemory.softwareDsp;
  const [localVol, setLocalVol] = useState(audio.volume);
  const [localOptDb, setLocalOptDb] = useState(optDsp.opticalVolumeDb);
  const draggingRef = useRef(false);
  const unmutingRef = useRef(false);
  const holdUntilRef = useRef(0);
  const throttleRef = useRef<number | null>(null);
  const pendingVolRef = useRef<number | null>(null);
  const chain = useMemo(() => computeSignalChainSummary(state), [state]);

  useEffect(() => {
    if (!audio.muted && !optDsp.opticalVolumeMuted) {
      unmutingRef.current = false;
    }
  }, [audio.muted, optDsp.opticalVolumeMuted]);

  useEffect(() => {
    if (!draggingRef.current && Date.now() > holdUntilRef.current) {
      setLocalVol(audio.volume);
    }
  }, [audio.volume]);

  useEffect(() => {
    if (!draggingRef.current && Date.now() > holdUntilRef.current) {
      setLocalOptDb(optDsp.opticalVolumeDb);
    }
  }, [optDsp.opticalVolumeDb]);

  useEffect(() => {
    return () => {
      if (throttleRef.current !== null) {
        window.clearTimeout(throttleRef.current);
      }
    };
  }, []);

  const scheduleVolumeSend = (val: number) => {
    pendingVolRef.current = val;
    if (throttleRef.current === null) {
      throttleRef.current = window.setTimeout(() => {
        throttleRef.current = null;
        if (pendingVolRef.current !== null) {
          const next = pendingVolRef.current;
          pendingVolRef.current = null;
          onSetVolume(next);
        }
      }, 35);
    }
  };

  const clearPendingVolumeTimer = () => {
    if (throttleRef.current !== null) {
      window.clearTimeout(throttleRef.current);
      throttleRef.current = null;
    }
    pendingVolRef.current = null;
  };

  const handleSliderChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const next = Number(e.target.value);
    holdUntilRef.current = Date.now() + 250;
    setLocalVol(next);
    if (audio.muted && next > 0 && !unmutingRef.current) {
      unmutingRef.current = true;
      clearPendingVolumeTimer();
      void Promise.resolve(onSetMute(false)).finally(() => {
        unmutingRef.current = false;
      });
    }
    scheduleVolumeSend(next);
  };

  const handleSliderCommit = () => {
    draggingRef.current = false;
    holdUntilRef.current = Date.now() + 250;
    if (throttleRef.current !== null) {
      window.clearTimeout(throttleRef.current);
      throttleRef.current = null;
    }
    if (pendingVolRef.current !== null) {
      const next = pendingVolRef.current;
      pendingVolRef.current = null;
      onSetVolume(next);
    }
  };

  const hidUnavailable = hid.connection !== "connected" || busy;
  const audioUnavailable = !audio.endpointFound;
  const opticalActive =
    hid.output === "speakers" &&
    (state.outputMemory.speakerConnection === "optical" || hid.spdifMode === "direct");
  const opticalApoActive = opticalActive && state.softwareDspStatus.opticalVolumeActive;
  const volumeUnavailable = opticalApoActive ? busy : audioUnavailable || opticalActive;
  const displayMuted = opticalApoActive ? optDsp.opticalVolumeMuted : audio.muted;

  const scheduleOptDbSend = (val: number) => {
    pendingVolRef.current = val;
    if (throttleRef.current === null) {
      throttleRef.current = window.setTimeout(() => {
        throttleRef.current = null;
        if (pendingVolRef.current !== null) {
          const next = pendingVolRef.current;
          pendingVolRef.current = null;
          onSetOpticalVolume(next, undefined);
        }
      }, 35);
    }
  };

  useEffect(() => {
    if (volumeUnavailable) {
      draggingRef.current = false;
      pendingVolRef.current = null;
      if (throttleRef.current !== null) {
        window.clearTimeout(throttleRef.current);
        throttleRef.current = null;
      }
      setLocalVol(audio.volume);
      setLocalOptDb(optDsp.opticalVolumeDb);
    }
  }, [volumeUnavailable, audio.volume, optDsp.opticalVolumeDb]);

  const statusDotClass =
    hid.connection === "connected"
      ? "bg-[var(--status-success)]"
      : hid.connection === "reconnecting"
        ? "bg-[var(--status-warn)] animate-pulse"
        : "bg-ink-faint";

  const statusLabel =
    hid.connection === "connected"
      ? t("dock.connected")
      : hid.connection === "reconnecting"
        ? t("dock.reconnecting")
        : t("dock.disconnected");

  return (
    <section
      aria-label={statusLabel}
      className="bg-paper border border-hairline rounded-[10px] p-2.5 flex flex-col gap-2.5 shrink-0"
    >
      <div className="flex items-center gap-1.5 min-w-0">
        <span className={`w-2 h-2 rounded-full shrink-0 ${statusDotClass}`} aria-hidden="true" />
        <span className="text-[0.75rem] font-semibold text-ink min-w-0 flex-1 truncate">{statusLabel}</span>
      </div>

      <div
        role="group"
        aria-label={t("dock.output")}
        className="grid grid-cols-2 p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5"
      >
        <button
          type="button"
          disabled={hidUnavailable}
          aria-pressed={hid.output === "headphones"}
          onClick={() => onSetOutput("headphones")}
          className={`min-h-7 px-1.5 py-1 rounded-[6px] text-[0.75rem] font-medium truncate cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
            hid.output === "headphones"
              ? "bg-ink text-panel"
              : "bg-transparent text-ink-muted hover:text-ink"
          }`}
        >
          {t("dock.headphones")}
        </button>
        <button
          type="button"
          disabled={hidUnavailable}
          aria-pressed={hid.output === "speakers"}
          onClick={() => onSetOutput("speakers")}
          className={`min-h-7 px-1.5 py-1 rounded-[6px] text-[0.75rem] font-medium truncate cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
            hid.output === "speakers"
              ? "bg-ink text-panel"
              : "bg-transparent text-ink-muted hover:text-ink"
          }`}
        >
          {t("dock.speakers")}
        </button>
      </div>

      <div
        className={`flex items-center justify-between gap-2 min-h-7 ${
          opticalActive && !hid.directMode ? "opacity-55" : ""
        }`}
      >
        <label
          htmlFor="dock-direct-mode"
          title={opticalActive && !hid.directMode ? t("dock.directOpticalHint") : undefined}
          className="text-[0.75rem] font-medium text-ink-soft truncate cursor-pointer"
        >
          {t("dock.directMode")}
        </label>
        <button
          id="dock-direct-mode"
          type="button"
          role="switch"
          aria-checked={hid.directMode}
          disabled={hidUnavailable || (opticalActive && !hid.directMode)}
          title={opticalActive && !hid.directMode ? t("dock.directOpticalHint") : undefined}
          onClick={() => onSetDirectMode(!hid.directMode)}
          className={`w-[2.125rem] h-5 rounded-full border relative shrink-0 cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed transition-colors duration-150 ${
            hid.directMode
              ? "bg-ink border-ink"
              : "bg-transparent border-control"
          }`}
        >
          <span
            aria-hidden="true"
            className={`block w-3.5 h-3.5 rounded-full transition-transform duration-150 ${
              hid.directMode
                ? "translate-x-[1rem] bg-panel"
                : "translate-x-[0.125rem] bg-ink-muted"
            }`}
          />
        </button>
      </div>

      <div className={`flex items-center gap-2 min-h-7 ${opticalActive && !opticalApoActive ? "opacity-45" : ""}`}>
        <button
          type="button"
          disabled={volumeUnavailable}
          aria-disabled={opticalActive && !opticalApoActive ? "true" : undefined}
          title={opticalActive && !opticalApoActive ? t("dock.opticalVolumeHint") : undefined}
          onClick={() =>
            opticalApoActive
              ? onSetOpticalVolume(localOptDb, !optDsp.opticalVolumeMuted)
              : onSetMute(!audio.muted)
          }
          aria-label={displayMuted ? t("dock.unmute") : t("dock.mute")}
          aria-pressed={displayMuted}
          className={`w-6 h-6 inline-flex items-center justify-center rounded-md shrink-0 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed pressable ${
            displayMuted
              ? "bg-ink text-panel"
              : "text-ink-muted hover:text-ink hover:bg-selection"
          }`}
        >
          {displayMuted ? (
            <VolumeX className="w-3.5 h-3.5" strokeWidth={1.75} />
          ) : (
            <Volume2 className="w-3.5 h-3.5" strokeWidth={1.75} />
          )}
        </button>

        {opticalApoActive ? (
          <input
            type="range"
            min={-60}
            max={0}
            step={1}
            value={localOptDb}
            disabled={volumeUnavailable}
            aria-label={t("dock.volume")}
            aria-valuetext={`${localOptDb} dB`}
            onPointerDown={() => {
              draggingRef.current = true;
            }}
            onPointerUp={() => {
              draggingRef.current = false;
              holdUntilRef.current = Date.now() + 250;
              if (throttleRef.current !== null) {
                window.clearTimeout(throttleRef.current);
                throttleRef.current = null;
              }
              if (pendingVolRef.current !== null) {
                const next = pendingVolRef.current;
                pendingVolRef.current = null;
                onSetOpticalVolume(next, undefined);
              }
            }}
            onPointerCancel={() => {
              draggingRef.current = false;
              clearPendingVolumeTimer();
              setLocalOptDb(optDsp.opticalVolumeDb);
            }}
            onBlur={() => {
              draggingRef.current = false;
              if (throttleRef.current !== null) {
                window.clearTimeout(throttleRef.current);
                throttleRef.current = null;
              }
              if (pendingVolRef.current !== null) {
                const next = pendingVolRef.current;
                pendingVolRef.current = null;
                onSetOpticalVolume(next, undefined);
              }
            }}
            onChange={(e) => {
              const next = Number(e.target.value);
              holdUntilRef.current = Date.now() + 250;
              setLocalOptDb(next);
              if (optDsp.opticalVolumeMuted && next > -60 && !unmutingRef.current) {
                unmutingRef.current = true;
                clearPendingVolumeTimer();
                void Promise.resolve(onSetOpticalVolume(next, false)).finally(() => {
                  unmutingRef.current = false;
                });
              } else {
                scheduleOptDbSend(next);
              }
            }}
            style={
              {
                "--slider-pct": `${displayMuted ? 0 : ((localOptDb + 60) / 60) * 100}%`,
              } as React.CSSProperties
            }
            className={`g6-slider min-w-0 flex-1 ${displayMuted ? "opacity-60" : ""}`}
          />
        ) : (
          <input
            type="range"
            min={0}
            max={100}
            step={1}
            value={localVol}
            disabled={volumeUnavailable}
            aria-disabled={opticalActive ? "true" : undefined}
            title={opticalActive ? t("dock.opticalVolumeHint") : undefined}
            aria-label={t("dock.volume")}
            onPointerDown={() => {
              draggingRef.current = true;
            }}
            onPointerUp={handleSliderCommit}
            onPointerCancel={() => {
              draggingRef.current = false;
              clearPendingVolumeTimer();
              setLocalVol(audio.volume);
            }}
            onBlur={handleSliderCommit}
            onChange={handleSliderChange}
            style={
              { "--slider-pct": `${opticalActive || audio.muted ? 0 : localVol}%` } as React.CSSProperties
            }
            className={`g6-slider min-w-0 flex-1 ${audio.muted ? "opacity-60" : ""}`}
          />
        )}

        <span
          className={`text-[0.75rem] tabular-nums shrink-0 text-right ${
            opticalApoActive ? "min-w-[3.25rem]" : "min-w-[2.25rem]"
          } ${
            (opticalApoActive ? displayMuted : !opticalActive && audio.muted)
              ? "text-ink-faint line-through"
              : "text-ink-soft"
          }`}
        >
          {opticalApoActive
            ? `${Math.round(localOptDb)} dB`
            : opticalActive
              ? "—"
              : `${localVol}%`}
        </span>
      </div>

      {opticalActive && (
        <p className="text-[0.6875rem] text-ink-muted leading-[1.3] m-0">
          {opticalApoActive ? t("dock.opticalApoHint") : t("dock.opticalVolumeHint")}
        </p>
      )}

      {(chain.silenceIssues.length > 0 || chain.pills.length > 0) && (
        <div className="flex items-center justify-between gap-1.5 pt-2 border-t border-subtle min-w-0">
          {chain.silenceIssues.length > 0 ? (
            <span className="inline-flex items-center gap-1 text-[0.6875rem] font-medium text-[var(--status-warn-text)] truncate">
              <AlertTriangle className="w-3 h-3 shrink-0" strokeWidth={1.75} />
              <span className="truncate">{t("dock.silenceAlert")}</span>
            </span>
          ) : (
            <span className="text-[0.625rem] text-ink-muted truncate">
              {chain.pills.map((p) => t(p.labelKey)).slice(0, 3).join(" · ")}
            </span>
          )}
        </div>
      )}
    </section>
  );
}
