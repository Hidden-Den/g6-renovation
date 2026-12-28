import { useEffect, useRef, useState } from "react";
import { RefreshCw } from "lucide-react";
import type { AppStateSnapshot, DecoderMode, RgbColor } from "../api/types";
import type { I18nKey } from "../i18n";

interface DeviceViewProps {
  t: (key: I18nKey) => string;
  state: AppStateSnapshot;
  busy: boolean;
  onRefresh: () => void;
  onSetDecoderMode: (mode: DecoderMode) => void;
  onSetLightingEnabled: (enabled: boolean) => void;
  onSetLightingColor: (hex: string) => void;
}

const DECODER_MODES: { id: DecoderMode; labelKey: I18nKey }[] = [
  { id: "full", labelKey: "device.decoder.full" },
  { id: "normal", labelKey: "device.decoder.normal" },
  { id: "night", labelKey: "device.decoder.night" },
];

const COLOR_SWATCHES = ["#FFFFFF", "#00FF88", "#38BDF8", "#F59E0B", "#EF4444"];

function rgbToHex(c: RgbColor): string {
  const h = (n: number) => n.toString(16).padStart(2, "0").toUpperCase();
  return `#${h(c.r)}${h(c.g)}${h(c.b)}`;
}

export function DeviceView({
  t,
  state,
  busy,
  onRefresh,
  onSetDecoderMode,
  onSetLightingEnabled,
  onSetLightingColor,
}: DeviceViewProps) {
  const { hid, audio } = state;
  const hidUnavailable = hid.connection !== "connected" || busy;
  const currentHex = rgbToHex(hid.lighting.color);
  const [hexDraft, setHexDraft] = useState(currentHex);
  const colorTimerRef = useRef<number | null>(null);
  const hexFocusedRef = useRef(false);

  useEffect(() => {
    if (!hexFocusedRef.current) {
      setHexDraft(currentHex);
    }
  }, [currentHex]);

  useEffect(() => {
    return () => {
      if (colorTimerRef.current !== null) window.clearTimeout(colorTimerRef.current);
    };
  }, []);

  const rows: { label: string; value: string }[] = [
    { label: t("device.model"), value: "Sound BlasterX G6" },
    { label: t("device.usbId"), value: "041E:3256" },
    {
      label: t("device.hidInterface"),
      value:
        hid.connection === "connected"
          ? "MI_04 · 0xFF00"
          : hid.connection === "reconnecting"
            ? t("dock.reconnecting")
            : t("dock.disconnected"),
    },
    { label: t("device.firmware"), value: hid.firmware ?? t("device.unknown") },
    { label: t("device.serial"), value: hid.serial ?? t("device.unknown") },
    {
      label: t("device.audioEndpoint"),
      value: audio.endpointName ?? t("device.unknown"),
    },
  ];

  const commitHex = (raw: string) => {
    const clean = raw.trim().replace(/^#/, "");
    if (/^[0-9a-fA-F]{6}$/.test(clean)) {
      if (colorTimerRef.current !== null) {
        window.clearTimeout(colorTimerRef.current);
        colorTimerRef.current = null;
      }
      const normalized = `#${clean.toUpperCase()}`;
      setHexDraft(normalized);
      onSetLightingColor(normalized);
    } else {
      setHexDraft(currentHex);
    }
  };

  const scheduleColor = (raw: string) => {
    const clean = raw.trim().replace(/^#/, "");
    if (!/^[0-9a-fA-F]{6}$/.test(clean)) return;
    const normalized = `#${clean.toUpperCase()}`;
    setHexDraft(normalized);
    if (colorTimerRef.current !== null) window.clearTimeout(colorTimerRef.current);
    colorTimerRef.current = window.setTimeout(() => {
      colorTimerRef.current = null;
      onSetLightingColor(normalized);
    }, 80);
  };

  return (
    <section aria-labelledby="device-heading" className="flex flex-col gap-4">
      <div className="flex items-start justify-between gap-4">
        <div className="min-w-0 flex-1">
          <h1 id="device-heading" className="text-[1.25rem] font-semibold text-ink leading-[1.2] m-0">
            {t("device.title")}
          </h1>
          <p className="text-[0.75rem] text-ink-muted mt-1 mb-0">{t("device.subtitle")}</p>
        </div>

        <button
          type="button"
          disabled={busy}
          onClick={onRefresh}
          className="inline-flex items-center gap-1.5 min-h-8 px-3 py-1 rounded-md border border-hairline bg-paper text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer disabled:opacity-50 pressable shrink-0"
        >
          <RefreshCw className="w-3.5 h-3.5 shrink-0" strokeWidth={1.75} />
          <span>{t("device.refresh")}</span>
        </button>
      </div>

      {/* Hardware Controls: Dolby Decoder & X-Logo Lighting */}
      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-1 flex flex-col">
        <div
          className={`flex items-center justify-between gap-4 py-3 border-b border-subtle transition-opacity duration-150 ${
            hid.directMode ? "opacity-55" : ""
          }`}
        >
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <span className="text-[0.8125rem] font-medium text-ink">{t("device.decoder")}</span>
              {hid.directMode && (
                <span className="px-1.5 py-0.5 text-[0.625rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
                  {t("device.decoderDirectBypass")}
                </span>
              )}
            </div>
            <div className="text-[0.6875rem] text-ink-muted mt-0.5">{t("device.decoderDesc")}</div>
          </div>
          <div
            role="group"
            aria-label={t("device.decoder")}
            className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5 shrink-0"
          >
            {DECODER_MODES.map((m) => {
              const active = hid.decoderMode === m.id;
              return (
                <button
                  key={m.id}
                  type="button"
                  disabled={hidUnavailable || hid.directMode}
                  aria-pressed={active}
                  onClick={() => onSetDecoderMode(m.id)}
                  className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
                    active ? "bg-ink text-panel" : "bg-transparent text-ink-muted hover:text-ink"
                  }`}
                >
                  {t(m.labelKey)}
                </button>
              );
            })}
          </div>
        </div>

        <div className="flex flex-col gap-3 py-3">
          <div className="flex items-center justify-between gap-4">
            <div className="min-w-0 flex-1">
              <label
                htmlFor="device-lighting-switch"
                className="text-[0.8125rem] font-medium text-ink cursor-pointer"
              >
                {t("device.lighting")}
              </label>
              <div className="text-[0.6875rem] text-ink-muted mt-0.5">
                {t("device.lightingDesc")}
              </div>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              <div
                role="group"
                aria-label={t("device.lightingMode")}
                className="inline-flex p-0.5 rounded-[8px] bg-window border border-hairline gap-0.5"
              >
                <button
                  type="button"
                  disabled={hidUnavailable}
                  aria-pressed={hid.lighting.enabled}
                  onClick={() => {
                    if (!hid.lighting.enabled) onSetLightingEnabled(true);
                  }}
                  className={`min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap cursor-pointer disabled:opacity-50 disabled:cursor-not-allowed pressable ${
                    hid.lighting.enabled
                      ? "bg-ink text-panel"
                      : "bg-transparent text-ink-muted hover:text-ink"
                  }`}
                >
                  {t("device.lighting.static")}
                </button>
                <button
                  type="button"
                  disabled
                  aria-disabled="true"
                  title={t("device.lightingUnsupported")}
                  className="min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap bg-transparent text-ink-faint cursor-not-allowed"
                >
                  {t("device.lighting.pulsate")}
                </button>
                <button
                  type="button"
                  disabled
                  aria-disabled="true"
                  title={t("device.lightingUnsupported")}
                  className="min-h-7 px-2.5 py-1 rounded-[6px] text-[0.75rem] font-medium whitespace-nowrap bg-transparent text-ink-faint cursor-not-allowed"
                >
                  {t("device.lighting.cycle")}
                </button>
              </div>

              <button
                id="device-lighting-switch"
                type="button"
                role="switch"
                aria-checked={hid.lighting.enabled}
                disabled={hidUnavailable}
                onClick={() => onSetLightingEnabled(!hid.lighting.enabled)}
                className={`w-[2.125rem] h-5 rounded-full border relative shrink-0 cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed transition-colors duration-150 ${
                  hid.lighting.enabled ? "bg-ink border-ink" : "bg-transparent border-control"
                }`}
              >
                <span
                  aria-hidden="true"
                  className={`block w-3.5 h-3.5 rounded-full transition-transform duration-150 ${
                    hid.lighting.enabled
                      ? "translate-x-[1rem] bg-panel"
                      : "translate-x-[0.125rem] bg-ink-muted"
                  }`}
                />
              </button>
            </div>
          </div>

          <div
            className={`flex items-center justify-between gap-4 transition-opacity ${
              !hid.lighting.enabled ? "opacity-50" : ""
            }`}
          >
            <span className="text-[0.75rem] text-ink-muted shrink-0">{t("device.lightingColor")}</span>
            <div className="flex items-center gap-2 shrink-0">
              {COLOR_SWATCHES.map((swatch) => {
                const selected = currentHex.toUpperCase() === swatch;
                return (
                  <button
                    key={swatch}
                    type="button"
                    disabled={hidUnavailable || !hid.lighting.enabled}
                    aria-label={swatch}
                    aria-pressed={selected}
                    onClick={() => {
                      if (colorTimerRef.current !== null) {
                        window.clearTimeout(colorTimerRef.current);
                        colorTimerRef.current = null;
                      }
                      onSetLightingColor(swatch);
                    }}
                    style={{ backgroundColor: swatch }}
                    className={`w-5 h-5 rounded-full border cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed pressable ${
                      selected ? "ring-2 ring-ink ring-offset-2 ring-offset-paper border-ink" : "border-control"
                    }`}
                  />
                );
              })}

              <input
                type="color"
                value={/^#[0-9a-fA-F]{6}$/.test(hexDraft) ? hexDraft.toLowerCase() : currentHex.toLowerCase()}
                disabled={hidUnavailable || !hid.lighting.enabled}
                aria-label={t("device.lightingColor")}
                onChange={(e) => scheduleColor(e.target.value)}
                onBlur={(e) => commitHex(e.target.value)}
                className="w-7 h-7 p-0 rounded border border-control bg-transparent cursor-pointer disabled:opacity-45 disabled:cursor-not-allowed"
              />

              <input
                type="text"
                value={hexDraft}
                disabled={hidUnavailable || !hid.lighting.enabled}
                aria-label={t("device.lightingHex")}
                maxLength={7}
                onFocus={() => {
                  hexFocusedRef.current = true;
                }}
                onChange={(e) => setHexDraft(e.target.value.toUpperCase())}
                onBlur={() => {
                  hexFocusedRef.current = false;
                  commitHex(hexDraft);
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    hexFocusedRef.current = false;
                    commitHex(hexDraft);
                  }
                }}
                className="w-[5.25rem] min-h-7 px-2 rounded-md border border-control bg-panel text-[0.75rem] font-mono text-ink tabular-nums disabled:opacity-45 disabled:cursor-not-allowed"
              />
            </div>
          </div>
        </div>
      </div>

      {/* Info & Diagnostics */}
      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-1">
        <div className="py-2.5 border-b border-subtle">
          <h2 className="text-[0.875rem] font-semibold text-ink m-0">{t("device.infoTitle")}</h2>
        </div>
        {rows.map((row, i) => (
          <div
            key={row.label}
            className={`flex items-center justify-between gap-4 py-3 ${
              i < rows.length - 1 ? "border-b border-subtle" : ""
            }`}
          >
            <span className="text-[0.8125rem] font-medium text-ink shrink-0">{row.label}</span>
            <span className="text-[0.75rem] text-ink-soft tabular-nums truncate min-w-0 text-right">
              {row.value}
            </span>
          </div>
        ))}
      </div>
    </section>
  );
}
