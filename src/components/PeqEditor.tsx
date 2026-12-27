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
  onChangePreamp: (db: number) => void;
  onChangeBand: (index: number, band: PeqBand) => void;
}

const FILTER_TYPES: PeqFilterType[] = ["PK", "LSC", "HSC"];

function formatSignedDb(db: number): string {
  const val = Math.round(db * 10) / 10;
  const clean = Math.abs(val) < 0.05 ? 0 : val;
  return `${clean > 0 ? "+" : ""}${clean.toFixed(1)} dB`;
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
  const preampPct = ((Math.max(-12, Math.min(12, peq.preamp)) + 12) / 24) * 100;

  const updateBandField = (index: number, patch: Partial<PeqBand>) => {
    const current = peq.bands[index];
    if (!current) return;
    onChangeBand(index, clampPeqBand({ ...current, ...patch }));
  };

  return (
    <div
      className={`flex flex-col gap-2.5 transition-opacity duration-150 ${
        !enabled ? "opacity-55" : ""
      }`}
    >
      <PeqCurveChart
        peq={peq}
        enabled={enabled}
        disabled={disabled}
        ariaLabel={t("sound.peqCurveLabel")}
        clippingHint={t("sound.eqClippingHint")}
        onChangeBandGain={(idx, gainDb) => updateBandField(idx, { gainDb })}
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
          value={peq.preamp}
          disabled={disabled}
          aria-label={t("sound.eqPreamp")}
          aria-valuetext={formatSignedDb(peq.preamp)}
          onChange={(e) => onChangePreamp(Number(e.target.value))}
          style={{ "--slider-pct": `${preampPct}%` } as React.CSSProperties}
          className="g6-slider flex-1 min-w-[6rem]"
        />
        <span className="text-[0.6875rem] text-ink tabular-nums shrink-0 min-w-[4rem] text-right">
          {formatSignedDb(peq.preamp)}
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

      <div className="g6-scroll max-h-[14.5rem] overflow-y-auto rounded-[8px] border border-hairline bg-panel divide-y divide-subtle">
        {peq.bands.slice(0, 10).map((band, idx) => (
          <div
            key={idx}
            className="flex flex-wrap items-center gap-1.5 px-2 py-1.5 min-w-0"
          >
            <span className="w-4 text-[0.625rem] font-medium text-ink-muted tabular-nums shrink-0">
              {idx + 1}
            </span>

            <select
              value={band.filterType}
              disabled={disabled}
              aria-label={`${t("sound.peqBand")} ${idx + 1} ${t("sound.peqType")}`}
              onChange={(e) =>
                updateBandField(idx, { filterType: e.target.value as PeqFilterType })
              }
              className="min-h-6 px-1 rounded border border-control bg-paper text-[0.6875rem] font-medium text-ink shrink-0 cursor-pointer disabled:opacity-45"
            >
              {FILTER_TYPES.map((ft) => (
                <option key={ft} value={ft}>
                  {ft}
                </option>
              ))}
            </select>

            <label className="inline-flex items-center gap-1 min-w-0">
              <input
                type="number"
                min={20}
                max={20000}
                step={1}
                value={band.freqHz}
                disabled={disabled}
                aria-label={`${t("sound.peqBand")} ${idx + 1} ${t("sound.peqFreq")}`}
                onChange={(e) => {
                  const n = Number(e.target.value);
                  if (Number.isFinite(n)) updateBandField(idx, { freqHz: n });
                }}
                className="w-[3.75rem] min-h-6 px-1.5 rounded border border-control bg-paper text-[0.6875rem] text-ink tabular-nums disabled:opacity-45"
              />
              <span className="text-[0.625rem] text-ink-muted shrink-0">{t("sound.peqHz")}</span>
            </label>

            <label className="inline-flex items-center gap-1 min-w-0">
              <input
                type="number"
                min={-12}
                max={12}
                step={0.1}
                value={band.gainDb}
                disabled={disabled}
                aria-label={`${t("sound.peqBand")} ${idx + 1} ${t("sound.peqGain")}`}
                onChange={(e) => {
                  const n = Number(e.target.value);
                  if (Number.isFinite(n)) updateBandField(idx, { gainDb: n });
                }}
                className="w-[3.25rem] min-h-6 px-1.5 rounded border border-control bg-paper text-[0.6875rem] text-ink tabular-nums disabled:opacity-45"
              />
              <span className="text-[0.625rem] text-ink-muted shrink-0">{t("sound.peqDb")}</span>
            </label>

            <label className="inline-flex items-center gap-1 min-w-0 ml-auto">
              <span className="text-[0.625rem] text-ink-muted shrink-0">{t("sound.peqQ")}</span>
              <input
                type="number"
                min={0.1}
                max={10}
                step={0.01}
                value={band.q}
                disabled={disabled}
                aria-label={`${t("sound.peqBand")} ${idx + 1} ${t("sound.peqQ")}`}
                onChange={(e) => {
                  const n = Number(e.target.value);
                  if (Number.isFinite(n)) updateBandField(idx, { q: n });
                }}
                className="w-[3.25rem] min-h-6 px-1.5 rounded border border-control bg-paper text-[0.6875rem] text-ink tabular-nums disabled:opacity-45"
              />
            </label>
          </div>
        ))}
      </div>
    </div>
  );
}
