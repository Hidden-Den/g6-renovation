import { RefreshCw } from "lucide-react";
import type { AppStateSnapshot } from "../api/types";
import type { I18nKey } from "../i18n";

interface DeviceViewProps {
  t: (key: I18nKey) => string;
  state: AppStateSnapshot;
  busy: boolean;
  onRefresh: () => void;
}

export function DeviceView({ t, state, busy, onRefresh }: DeviceViewProps) {
  const { hid, audio } = state;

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

  return (
    <section aria-labelledby="device-heading" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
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

      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-1">
        {rows.map((row, i) => (
          <div
            key={row.label}
            className={`flex flex-wrap items-center justify-between gap-3 py-3 ${
              i < rows.length - 1 ? "border-b border-subtle" : ""
            }`}
          >
            <span className="text-[0.8125rem] font-medium text-ink">{row.label}</span>
            <span className="text-[0.75rem] text-ink-soft tabular-nums break-all text-right">
              {row.value}
            </span>
          </div>
        ))}
      </div>

      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-3 flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <div className="text-[0.8125rem] font-medium text-ink">{t("device.m3NoteTitle")}</div>
          <div className="text-[0.6875rem] text-ink-muted mt-0.5">{t("device.m3NoteDesc")}</div>
        </div>
        <span className="px-2 py-0.5 text-[0.6875rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
          {t("common.badgeM3")}
        </span>
      </div>
    </section>
  );
}
