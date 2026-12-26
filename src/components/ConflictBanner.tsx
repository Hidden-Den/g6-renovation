import { RefreshCw, X } from "lucide-react";
import type { I18nKey } from "../i18n";

interface ConflictBannerProps {
  t: (key: I18nKey) => string;
  onRecheck: () => void;
  onDismiss: () => void;
}

export function ConflictBanner({ t, onRecheck, onDismiss }: ConflictBannerProps) {
  return (
    <div
      role="status"
      className="flex flex-wrap items-center justify-between gap-3 px-3 py-2.5 rounded-[10px] border text-[0.75rem]"
      style={{
        backgroundColor: "var(--status-warn-bg)",
        borderColor: "var(--status-warn-border)",
      }}
    >
      <div className="flex items-start gap-2 min-w-0 flex-1">
        <span
          aria-hidden="true"
          className="w-2 h-2 rounded-full mt-1 shrink-0"
          style={{ backgroundColor: "var(--status-warn)" }}
        />
        <div className="min-w-0">
          <div className="font-semibold text-ink">{t("banner.sbConflictTitle")}</div>
          <div className="text-ink-muted text-[0.6875rem] mt-0.5">
            {t("banner.sbConflictDesc")}
          </div>
        </div>
      </div>

      <div className="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          onClick={onRecheck}
          className="inline-flex items-center gap-1.5 min-h-7 px-2.5 py-1 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer pressable"
        >
          <RefreshCw className="w-3 h-3 shrink-0" strokeWidth={1.75} />
          <span>{t("banner.recheck")}</span>
        </button>
        <button
          type="button"
          onClick={onDismiss}
          aria-label={t("banner.dismiss")}
          className="w-7 h-7 inline-flex items-center justify-center rounded-md text-ink-muted hover:text-ink hover:bg-selection cursor-pointer pressable"
        >
          <X className="w-3.5 h-3.5" strokeWidth={1.75} />
        </button>
      </div>
    </div>
  );
}
