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
      className={`flex flex-col gap-2 transition-opacity duration-150 ${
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
          className="g6-slider flex-1 min-w-[5rem]"
        />
        <span className="text-[0.6875rem] text-ink tabular-nums shrink-0 min-w-[3.75rem] text-right">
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
          {peq.bands.slice(0, 10).map((band, idx) => (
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
                className="w-full min-w-0 min-h-6 px-1 rounded border border-control bg-paper text-[0.6875rem] text-ink tabular-nums disabled:opacity-45"
              />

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
                className="w-full min-w-0 min-h-6 px-1 rounded border border-control bg-paper text-[0.6875rem] text-ink tabular-nums disabled:opacity-45"
              />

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
                className="w-full min-w-0 min-h-6 px-1 rounded border border-control bg-paper text-[0.6875rem] text-ink tabular-nums disabled:opacity-45"
              />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
