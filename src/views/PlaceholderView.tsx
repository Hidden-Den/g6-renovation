import type { I18nKey } from "../i18n";

interface PlaceholderViewProps {
  t: (key: I18nKey) => string;
  titleKey: I18nKey;
  subtitleKey: I18nKey;
  cardTitleKey: I18nKey;
  cardDescKey: I18nKey;
  badgeKey: I18nKey;
  showDirectBanner?: boolean;
}

export function PlaceholderView({
  t,
  titleKey,
  subtitleKey,
  cardTitleKey,
  cardDescKey,
  badgeKey,
  showDirectBanner,
}: PlaceholderViewProps) {
  return (
    <section className="flex flex-col gap-4">
      <div>
        <h1 className="text-[1.25rem] font-semibold text-ink leading-[1.2] m-0">{t(titleKey)}</h1>
        <p className="text-[0.75rem] text-ink-muted mt-1 mb-0">{t(subtitleKey)}</p>
      </div>

      {showDirectBanner && (
        <div className="flex items-center gap-2 px-3 py-2 rounded-[8px] border border-hairline bg-paper text-[0.75rem] text-ink-soft">
          <span
            aria-hidden="true"
            className="w-2 h-2 rounded-full shrink-0 bg-[var(--status-success)]"
          />
          <span>{t("sound.directActive")}</span>
        </div>
      )}

      <div className="bg-paper border border-hairline rounded-[10px] px-4 py-3.5 flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <div className="text-[0.8125rem] font-medium text-ink">{t(cardTitleKey)}</div>
          <div className="text-[0.6875rem] text-ink-muted mt-0.5">{t(cardDescKey)}</div>
        </div>
        <span className="px-2 py-0.5 text-[0.6875rem] font-medium rounded border border-hairline bg-panel text-ink-muted shrink-0">
          {t(badgeKey)}
        </span>
      </div>
    </section>
  );
}
