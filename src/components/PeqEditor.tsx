import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ParametricEqPreset, PeqBand, PeqFilterType } from "../api/types";
import type { I18nKey } from "../i18n";
import { clampPeqBand } from "../lib/eqMath";
import { PeqCurveChart } from "./EqCurveChart";

interface PeqEditorProps {
  t: (key: I18nKey) => string;
  peq: ParametricEqPreset;
  enabled: boolean;
  disabled: boolean;
  canLoadFromProfile: boolean;
  onLoadFromProfile: () => void;
  onChangePreamp: (db: number) => Promise<void> | void;
  onChangeBand: (index: number, band: PeqBand) => Promise<void> | void;
}

const FILTER_TYPES: PeqFilterType[] = ["PK", "LSC", "HSC"];

function formatSignedDb(db: number): string {
  const val = Math.round(db * 10) / 10;
  const clean = Math.abs(val) < 0.05 ? 0 : val;
  return `${clean > 0 ? "+" : ""}${clean.toFixed(1)} dB`;
}

function CommittedNumberInput({
  value,
  min,
  max,
  step,
  disabled,
  ariaLabel,
  onCommit,
}: {
  value: number;
  min: number;
  max: number;
  step: number;
  disabled: boolean;
  ariaLabel: string;
  onCommit: (next: number) => void;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const skipBlurRef = useRef(false);

  const commitDraft = (raw: string | null) => {
    setDraft(null);
    if (raw === null) return;
    const trimmed = raw.trim().replace(",", ".");
    if (!trimmed) return;
    const parsed = Number(trimmed);
    if (!Number.isFinite(parsed)) return;
    onCommit(parsed);
  };

  return (
    <input
      type="number"
      min={min}
      max={max}
      step={step}
      value={draft ?? String(value)}
      disabled={disabled}
      aria-label={ariaLabel}
      onFocus={() => {
        skipBlurRef.current = false;
        setDraft(String(value));
      }}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={() => {
        if (skipBlurRef.current) {
          skipBlurRef.current = false;
          return;
        }
        commitDraft(draft);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          skipBlurRef.current = true;
          commitDraft(draft);
          e.currentTarget.blur();
        } else if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          skipBlurRef.current = true;
          setDraft(null);
          e.currentTarget.blur();
        }
      }}
      className="w-full min-w-0 min-h-6 px-1 rounded border border-control bg-paper text-[0.6875rem] text-ink tabular-nums disabled:opacity-45"
    />
  );
}

export function PeqEditor({
  t,
  peq,
  enabled,
  disabled,
  canLoadFromProfile,
  onLoadFromProfile,
  onChangePreamp,
  onChangeBand,
}: PeqEditorProps) {
  const [draftPreamp, setDraftPreamp] = useState<number | null>(null);
  const [draftBands, setDraftBands] = useState<Record<number, PeqBand>>({});
  const latestBandsRef = useRef<Record<number, PeqBand>>({});
  const timersRef = useRef<Map<string, number>>(new Map());
  const pendingRef = useRef<Map<string, () => Promise<void> | void>>(new Map());
  const inFlightRef = useRef<Map<string, number>>(new Map());
  const genRef = useRef<Map<string, number>>(new Map());

  useEffect(() => {
    const timers = timersRef.current;
    return () => {
      timers.forEach((id) => window.clearTimeout(id));
      timers.clear();
    };
  }, []);

  const runTracked = useCallback(
    (key: string, fn: () => Promise<void> | void, gen: number, clearDraft: () => void) => {
      inFlightRef.current.set(key, (inFlightRef.current.get(key) ?? 0) + 1);
      void Promise.resolve(fn()).finally(() => {
        const rem = Math.max(0, (inFlightRef.current.get(key) ?? 1) - 1);
        if (rem === 0) inFlightRef.current.delete(key);
        else inFlightRef.current.set(key, rem);
        if (rem === 0 && (genRef.current.get(key) ?? 0) === gen) {
          clearDraft();
        }
      });
    },
    []
  );

  const scheduleKey = useCallback(
    (key: string, fn: () => Promise<void> | void, clearDraft: () => void) => {
      const gen = (genRef.current.get(key) ?? 0) + 1;
      genRef.current.set(key, gen);
      pendingRef.current.set(key, fn);
      if (!timersRef.current.has(key)) {
        const id = window.setTimeout(() => {
          timersRef.current.delete(key);
          const latest = pendingRef.current.get(key);
          pendingRef.current.delete(key);
          const curGen = genRef.current.get(key) ?? gen;
          if (latest) runTracked(key, latest, curGen, clearDraft);
        }, 35);
        timersRef.current.set(key, id);
      }
    },
    [runTracked]
  );

  const flushKey = useCallback(
    (key: string, clearDraft: () => void) => {
      const timer = timersRef.current.get(key);
      if (timer !== undefined) {
        window.clearTimeout(timer);
        timersRef.current.delete(key);
      }
      const latest = pendingRef.current.get(key);
      pendingRef.current.delete(key);
      const gen = genRef.current.get(key) ?? 0;
      if (latest) {
        runTracked(key, latest, gen, clearDraft);
      } else if ((inFlightRef.current.get(key) ?? 0) === 0) {
        clearDraft();
      }
    },
    [runTracked]
  );

  const livePeq = useMemo<ParametricEqPreset>(() => {
    const bands = peq.bands.slice(0, 10).map((b, idx) => draftBands[idx] ?? b);
    return {
      preamp: draftPreamp ?? peq.preamp,
      bands,
    };
  }, [peq, draftPreamp, draftBands]);

  const preampPct = ((Math.max(-12, Math.min(12, livePeq.preamp)) + 12) / 24) * 100;

  const clearBandDraft = useCallback((index: number) => {
    delete latestBandsRef.current[index];
    setDraftBands((prev) => {
      if (!(index in prev)) return prev;
      const next = { ...prev };
      delete next[index];
      return next;
    });
  }, []);

  const updateBandField = (index: number, patch: Partial<PeqBand>, immediate = true) => {
    const current = latestBandsRef.current[index] ?? draftBands[index] ?? peq.bands[index];
    if (!current) return;
    const clamped = clampPeqBand({ ...current, ...patch });
    latestBandsRef.current[index] = clamped;
    setDraftBands((prev) => ({ ...prev, [index]: clamped }));
    const key = `peq_band_${index}`;
    if (immediate) {
      const timer = timersRef.current.get(key);
      if (timer !== undefined) {
        window.clearTimeout(timer);
        timersRef.current.delete(key);
      }
      pendingRef.current.delete(key);
      const gen = (genRef.current.get(key) ?? 0) + 1;
      genRef.current.set(key, gen);
      runTracked(key, () => onChangeBand(index, clamped), gen, () => clearBandDraft(index));
    } else {
      scheduleKey(
        key,
        () => onChangeBand(index, clamped),
        () => clearBandDraft(index)
      );
    }
  };

  return (
    <div
      className={`flex flex-col gap-2 transition-opacity duration-150 ${
        !enabled ? "opacity-55" : ""
      }`}
    >
      <PeqCurveChart
        peq={livePeq}
        enabled={enabled}
        disabled={disabled}
        ariaLabel={t("sound.peqCurveLabel")}
        clippingHint={t("sound.eqClippingHint")}
        onChangeBandGain={(idx, gainDb) => updateBandField(idx, { gainDb }, false)}
        onCommitBandGain={(idx) => flushKey(`peq_band_${idx}`, () => clearBandDraft(idx))}
      />

      <div className="flex flex-wrap items-center gap-2">
        <label
          htmlFor="peq-preamp-slider"
          className="text-[0.6875rem] font-medium text-ink-soft shrink-0"
        >
          {t("sound.eqPreamp")}
        </label>
        <input
          id="peq-preamp-slider"
          type="range"
          min={-12}
          max={12}
          step={0.1}
          value={livePeq.preamp}
          disabled={disabled}
          aria-label={t("sound.eqPreamp")}
          aria-valuetext={formatSignedDb(livePeq.preamp)}
          onChange={(e) => {
            const next = Number(e.target.value);
            setDraftPreamp(next);
            scheduleKey(
              "peq_preamp",
              () => onChangePreamp(next),
              () => setDraftPreamp(null)
            );
          }}
          onPointerUp={() => flushKey("peq_preamp", () => setDraftPreamp(null))}
          onPointerCancel={() => flushKey("peq_preamp", () => setDraftPreamp(null))}
          onBlur={() => flushKey("peq_preamp", () => setDraftPreamp(null))}
          style={{ "--slider-pct": `${preampPct}%` } as React.CSSProperties}
          className="g6-slider flex-1 min-w-[5rem]"
        />
        <span className="text-[0.6875rem] text-ink tabular-nums shrink-0 min-w-[3.75rem] text-right">
          {formatSignedDb(livePeq.preamp)}
        </span>
        {canLoadFromProfile && (
          <button
            type="button"
            disabled={disabled}
            onClick={onLoadFromProfile}
            className="min-h-6 px-2 py-0.5 rounded border border-hairline bg-panel text-[0.6875rem] font-medium text-ink-muted hover:text-ink hover:bg-selection cursor-pointer disabled:opacity-45 shrink-0 pressable"
          >
            {t("sound.peqLoadProfile")}
          </button>
        )}
      </div>

      <div className="rounded-[8px] border border-hairline bg-panel overflow-hidden">
        <div
          aria-hidden="true"
          className="grid grid-cols-[1.125rem_3.25rem_minmax(0,1.25fr)_minmax(0,1fr)_minmax(0,0.9fr)] gap-1 px-2 py-1 border-b border-subtle bg-paper text-[0.625rem] font-medium text-ink-muted"
        >
          <span>#</span>
          <span>{t("sound.peqType")}</span>
          <span>{t("sound.peqHz")}</span>
          <span>{t("sound.peqDb")}</span>
          <span>{t("sound.peqQ")}</span>
        </div>

        <div className="g6-scroll max-h-[12.75rem] overflow-y-auto divide-y divide-subtle">
          {livePeq.bands.map((band, idx) => (
            <div
              key={idx}
              className="grid grid-cols-[1.125rem_3.25rem_minmax(0,1.25fr)_minmax(0,1fr)_minmax(0,0.9fr)] gap-1 items-center px-2 py-1 min-w-0"
            >
              <span className="text-[0.625rem] font-medium text-ink-muted tabular-nums">
                {idx + 1}
              </span>

              <select
                value={band.filterType}
                disabled={disabled}
                aria-label={`${t("sound.peqBand")} ${idx + 1} ${t("sound.peqType")}`}
                onChange={(e) =>
                  updateBandField(idx, { filterType: e.target.value as PeqFilterType })
                }
                className="w-full min-w-0 min-h-6 px-0.5 rounded border border-control bg-paper text-[0.6875rem] font-medium text-ink cursor-pointer disabled:opacity-45"
              >
                {FILTER_TYPES.map((ft) => (
                  <option key={ft} value={ft}>
                    {ft}
                  </option>
                ))}
              </select>

              <CommittedNumberInput
                min={20}
                max={20000}
                step={1}
                value={band.freqHz}
                disabled={disabled}
                ariaLabel={`${t("sound.peqBand")} ${idx + 1} ${t("sound.peqFreq")}`}
                onCommit={(freqHz) => updateBandField(idx, { freqHz })}
              />

              <CommittedNumberInput
                min={-12}
                max={12}
                step={0.1}
                value={band.gainDb}
                disabled={disabled}
                ariaLabel={`${t("sound.peqBand")} ${idx + 1} ${t("sound.peqGain")}`}
                onCommit={(gainDb) => updateBandField(idx, { gainDb })}
              />

              <CommittedNumberInput
                min={0.1}
                max={10}
                step={0.01}
                value={band.q}
                disabled={disabled}
                ariaLabel={`${t("sound.peqBand")} ${idx + 1} ${t("sound.peqQ")}`}
                onCommit={(q) => updateBandField(idx, { q })}
              />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
