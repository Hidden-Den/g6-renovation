import { useEffect, useMemo, useRef, useState } from "react";
import type { I18nKey } from "../i18n";

export interface PaletteAction {
  id: string;
  label: string;
  shortcut?: string;
  run: () => void;
}

interface CommandPaletteProps {
  t: (key: I18nKey) => string;
  open: boolean;
  onClose: () => void;
  actions: PaletteAction[];
}

export function CommandPalette({ t, open, onClose, actions }: CommandPaletteProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return actions;
    return actions.filter((a) => a.label.toLowerCase().includes(q));
  }, [actions, query]);

  useEffect(() => {
    setSelectedIndex(0);
  }, [query, open]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open) {
      setQuery("");
      if (!dialog.open) {
        dialog.showModal();
      }
      inputRef.current?.focus();
    } else if (dialog.open) {
      dialog.close();
    }
  }, [open]);

  const handleBackdropClick = (e: React.PointerEvent<HTMLDialogElement>) => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    const r = dialog.getBoundingClientRect();
    const outside =
      e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    if (outside) {
      onClose();
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setSelectedIndex((i) => (filtered.length > 0 ? (i + 1) % filtered.length : 0));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setSelectedIndex((i) =>
        filtered.length > 0 ? (i - 1 + filtered.length) % filtered.length : 0
      );
    } else if (e.key === "Enter" && filtered[selectedIndex]) {
      e.preventDefault();
      filtered[selectedIndex].run();
      onClose();
    }
  };

  return (
    <dialog
      ref={dialogRef}
      aria-label={t("titlebar.commandPalette")}
      onClose={onClose}
      onPointerDown={handleBackdropClick}
      onKeyDown={handleKeyDown}
      {...({ closedby: "any" } as Record<string, string>)}
      className="m-auto w-[min(32rem,calc(100vw-2rem))] rounded-xl bg-panel border border-hairline p-0 text-ink backdrop:bg-black/40 backdrop:backdrop-blur-xs animate-surface-enter"
    >
      <div className="flex items-center min-h-11 px-3 border-b border-subtle gap-2 transition-colors focus-within:border-ink">
        <input
          ref={inputRef}
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t("palette.placeholder")}
          className="palette-input w-full min-w-0 text-[0.8125rem] bg-transparent border-0 outline-none text-ink placeholder:text-ink-muted"
        />
        <kbd className="shrink-0 px-1.5 py-0.5 text-[0.625rem] font-mono rounded border border-hairline text-ink-muted">
          Esc
        </kbd>
      </div>
      <div className="g6-scroll max-h-72 overflow-y-auto p-1.5 flex flex-col gap-0.5">
        {filtered.length === 0 ? (
          <div className="px-3 py-6 text-center text-[0.75rem] text-ink-muted">
            {t("palette.empty")}
          </div>
        ) : (
          filtered.map((action, idx) => {
            const active = idx === selectedIndex;
            return (
              <button
                key={action.id}
                type="button"
                onMouseEnter={() => setSelectedIndex(idx)}
                onClick={() => {
                  action.run();
                  onClose();
                }}
                className={`w-full flex items-center justify-between gap-2 min-h-8 px-2.5 py-1.5 rounded-lg text-[0.75rem] font-medium cursor-pointer pressable ${
                  active ? "bg-ink text-panel" : "text-ink hover:bg-paper"
                }`}
              >
                <span className="truncate">{action.label}</span>
                {action.shortcut && (
                  <kbd
                    className={`shrink-0 text-[0.625rem] font-mono ${
                      active ? "opacity-80" : "text-ink-muted"
                    }`}
                  >
                    {action.shortcut}
                  </kbd>
                )}
              </button>
            );
          })
        )}
      </div>
    </dialog>
  );
}
