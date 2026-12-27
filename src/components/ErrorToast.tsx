import { X } from "lucide-react";
import type { CommandError } from "../api/types";
import type { I18nKey } from "../i18n";

interface ErrorToastProps {
  t: (key: I18nKey) => string;
  error: CommandError;
  onDismiss: () => void;
}

export function ErrorToast({ t, error, onDismiss }: ErrorToastProps) {
  return (
    <div
      role="status"
      aria-live="polite"
      className="absolute bottom-4 right-4 z-50 max-w-[min(28rem,calc(100%-2rem))] flex items-start gap-2.5 px-3 py-2 rounded-lg border border-hairline bg-panel shadow-sm animate-surface-enter"
    >
      <span
        aria-hidden="true"
        className="w-2 h-2 mt-[0.3125rem] rounded-full shrink-0"
        style={{ backgroundColor: "var(--status-error)" }}
      />
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 min-w-0 flex-1">
        <span className="text-[0.75rem] font-medium text-ink min-w-[min(100%,8rem)] flex-1 break-words">
          {error.message}
        </span>
        <span className="px-1.5 py-0.5 text-[0.625rem] font-mono rounded bg-paper border border-hairline text-ink-muted shrink-0 max-w-full break-all">
          {error.code}
        </span>
      </div>
      <button
        type="button"
        onClick={onDismiss}
        aria-label={t("toast.dismiss")}
        className="w-6 h-6 inline-flex items-center justify-center rounded text-ink-muted hover:text-ink hover:bg-selection cursor-pointer shrink-0 pressable"
      >
        <X className="w-3.5 h-3.5" strokeWidth={1.75} />
      </button>
    </div>
  );
}
