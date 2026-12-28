import { useEffect, useRef, useState } from "react";
import { X } from "lucide-react";
import type {
  AutoMatchMode,
  AutoProfileRule,
  OutputTarget,
  SoundProfile,
  SpeakerConnection,
} from "../api/types";
import type { I18nKey } from "../i18n";
import { getProfileDisplayName } from "../lib/profileDisplay";

interface AutoRuleDialogProps {
  t: (key: I18nKey) => string;
  open: boolean;
  initialRule: AutoProfileRule | null;
  profiles: SoundProfile[];
  speakerConnection?: SpeakerConnection;
  onSave: (rule: AutoProfileRule) => void;
  onClose: () => void;
}

function profileLabel(t: (k: I18nKey) => string, p: SoundProfile): string {
  return getProfileDisplayName(t, p);
}

export function AutoRuleDialog({
  t,
  open,
  initialRule,
  profiles,
  speakerConnection,
  onSave,
  onClose,
}: AutoRuleDialogProps) {
  const dialogRef = useRef<HTMLDialogElement>(null);
  const [exeName, setExeName] = useState("");
  const [name, setName] = useState("");
  const [matchMode, setMatchMode] = useState<AutoMatchMode>("foreground_window");
  const [profileId, setProfileId] = useState<string>("");
  const [output, setOutput] = useState<string>("");
  const [directMode, setDirectMode] = useState<string>("");
  const [error, setError] = useState<string | null>(null);

  const profilesRef = useRef(profiles);
  profilesRef.current = profiles;

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open) {
      setExeName(initialRule?.exeName ?? "");
      setName(initialRule?.name ?? "");
      setMatchMode(initialRule?.matchMode ?? "foreground_window");
      const rawPid = initialRule?.profileId ?? "";
      setProfileId(rawPid && profilesRef.current.some((p) => p.id === rawPid) ? rawPid : "");
      setOutput(initialRule?.output ?? "");
      setDirectMode(
        initialRule?.directMode === true
          ? "on"
          : initialRule?.directMode === false
            ? "off"
            : ""
      );
      setError(null);
      if (!dialog.open) dialog.showModal();
    } else if (dialog.open) {
      dialog.close();
    }
  }, [open, initialRule]);

  useEffect(() => {
    if (!open) return;
    setProfileId((curr) => (curr && !profiles.some((p) => p.id === curr) ? "" : curr));
  }, [open, profiles]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog || "closedBy" in HTMLDialogElement.prototype) return;
    const onClick = (event: MouseEvent) => {
      if (event.target !== dialog) return;
      const r = dialog.getBoundingClientRect();
      const inside =
        event.clientY >= r.top &&
        event.clientY <= r.bottom &&
        event.clientX >= r.left &&
        event.clientX <= r.right;
      if (!inside) dialog.close();
    };
    dialog.addEventListener("click", onClick);
    return () => dialog.removeEventListener("click", onClick);
  }, []);

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const cleanedExe = exeName.trim().replace(/^"|"$/g, "");
    if (!cleanedExe) {
      setError(t("auto.ruleErrorEmptyExe"));
      return;
    }
    if (!profileId && !output && !directMode) {
      setError(t("auto.ruleErrorNoAction"));
      return;
    }
    onSave({
      id: initialRule?.id ?? "",
      name: name.trim(),
      exeName: cleanedExe,
      enabled: initialRule?.enabled ?? true,
      matchMode,
      profileId: profileId || null,
      output: output ? (output as OutputTarget) : null,
      directMode: directMode === "on" ? true : directMode === "off" ? false : null,
    });
    onClose();
  };

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="auto-rule-dialog-title"
      onClose={onClose}
      {...({ closedby: "any" } as Record<string, string>)}
      className="m-auto w-[min(28rem,calc(100vw-2rem))] rounded-xl bg-panel border border-hairline p-0 text-ink backdrop:bg-black/45 backdrop:backdrop-blur-xs animate-surface-enter"
    >
      <form onSubmit={handleSubmit} className="flex flex-col">
        <div className="flex items-center justify-between gap-3 px-4 py-3 border-b border-subtle">
          <h2 id="auto-rule-dialog-title" className="text-[0.9375rem] font-semibold text-ink m-0">
            {initialRule ? t("auto.editRule") : t("auto.addRule")}
          </h2>
          <button
            type="button"
            aria-label={t("auto.cancel")}
            onClick={onClose}
            className="w-7 h-7 inline-flex items-center justify-center rounded-md text-ink-muted hover:text-ink hover:bg-selection cursor-pointer pressable"
          >
            <X className="w-4 h-4" strokeWidth={1.75} />
          </button>
        </div>

        <div className="px-4 py-3 flex flex-col gap-3">
          <label className="flex flex-col gap-1">
            <span className="text-[0.75rem] font-medium text-ink">{t("auto.fieldExe")}</span>
            <input
              type="text"
              autoFocus
              value={exeName}
              onChange={(e) => {
                setExeName(e.target.value);
                setError(null);
              }}
              placeholder={t("auto.fieldExePlaceholder")}
              className="min-h-8 px-2.5 rounded-md border border-control bg-panel text-[0.8125rem] font-mono text-ink placeholder:text-ink-muted"
            />
          </label>

          <label className="flex flex-col gap-1">
            <span className="text-[0.75rem] font-medium text-ink">{t("auto.fieldName")}</span>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={t("auto.fieldNamePlaceholder")}
              className="min-h-8 px-2.5 rounded-md border border-control bg-panel text-[0.8125rem] text-ink placeholder:text-ink-muted"
            />
          </label>

          <label className="flex flex-col gap-1">
            <span className="text-[0.75rem] font-medium text-ink">{t("auto.fieldMatchMode")}</span>
            <select
              value={matchMode}
              onChange={(e) => setMatchMode(e.target.value as AutoMatchMode)}
              className="min-h-8 px-2 rounded-md border border-control bg-panel text-[0.8125rem] text-ink"
            >
              <option value="foreground_window">{t("auto.match.foreground_window")}</option>
              <option value="running_process">{t("auto.match.running_process")}</option>
            </select>
          </label>

          <div className="grid grid-cols-3 gap-2.5">
            <label className="flex flex-col gap-1">
              <span className="text-[0.75rem] font-medium text-ink">{t("auto.fieldProfile")}</span>
              <select
                value={profileId}
                onChange={(e) => {
                  setProfileId(e.target.value);
                  setError(null);
                }}
                className="min-h-8 px-2 rounded-md border border-control bg-panel text-[0.75rem] text-ink"
              >
                <option value="">{t("auto.noChange")}</option>
                {profiles.map((p) => (
                  <option key={p.id} value={p.id}>
                    {profileLabel(t, p)}
                  </option>
                ))}
              </select>
            </label>

            <label className="flex flex-col gap-1">
              <span className="text-[0.75rem] font-medium text-ink">{t("auto.fieldOutput")}</span>
              <select
                value={output}
                onChange={(e) => {
                  setOutput(e.target.value);
                  setError(null);
                }}
                className="min-h-8 px-2 rounded-md border border-control bg-panel text-[0.75rem] text-ink"
              >
                <option value="">{t("auto.noChange")}</option>
                <option value="headphones">{t("dock.headphones")}</option>
                <option value="speakers">{t("dock.speakers")}</option>
              </select>
            </label>

            <label className="flex flex-col gap-1">
              <span className="text-[0.75rem] font-medium text-ink">{t("auto.fieldDirect")}</span>
              <select
                value={directMode}
                onChange={(e) => {
                  setDirectMode(e.target.value);
                  setError(null);
                }}
                className="min-h-8 px-2 rounded-md border border-control bg-panel text-[0.75rem] text-ink"
              >
                <option value="">{t("auto.noChange")}</option>
                <option value="on">{t("auto.on")}</option>
                <option value="off">{t("auto.off")}</option>
              </select>
            </label>
          </div>

          {output === "speakers" && directMode === "on" && speakerConnection === "optical" && (
            <div
              role="status"
              className="px-2.5 py-2 rounded-[8px] border border-[var(--status-warn-border)] bg-[var(--status-warn-bg)] text-[0.6875rem] text-[var(--status-warn-text)]"
            >
              {t("auto.opticalDirectConflictHint")}
            </div>
          )}

          {error && (
            <div role="alert" className="text-[0.75rem] text-[var(--status-error)]">
              {error}
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 px-4 py-3 border-t border-subtle bg-paper rounded-b-xl">
          <button
            type="button"
            onClick={onClose}
            className="min-h-8 px-3 rounded-md border border-hairline bg-panel text-ink text-[0.75rem] font-medium hover:bg-selection cursor-pointer pressable"
          >
            {t("auto.cancel")}
          </button>
          <button
            type="submit"
            className="min-h-8 px-3.5 rounded-md bg-ink text-panel text-[0.75rem] font-medium cursor-pointer pressable"
          >
            {t("auto.save")}
          </button>
        </div>
      </form>
    </dialog>
  );
}
