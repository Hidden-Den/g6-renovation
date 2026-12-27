interface AppBrandMarkProps {
  className?: string;
}

/** Approved Ink & Paper "Acoustic Pulse" brand mark adapting to Light/Dark CSS tokens. */
export function AppBrandMark({ className = "w-5 h-5 shrink-0" }: AppBrandMarkProps) {
  return (
    <svg
      viewBox="0 0 128 128"
      fill="none"
      aria-hidden="true"
      data-testid="app-brand-mark"
      className={className}
      xmlns="http://www.w3.org/2000/svg"
    >
      <rect
        x="4.5"
        y="4.5"
        width="119"
        height="119"
        rx="27.5"
        fill="var(--icon-tile-bg)"
        stroke="var(--icon-tile-border)"
        strokeWidth="4"
      />
      <rect x="22" y="53" width="11" height="22" rx="5.5" fill="var(--icon-glyph)" />
      <rect x="40" y="38" width="11" height="52" rx="5.5" fill="var(--icon-glyph)" />
      <rect x="58.5" y="24" width="11" height="80" rx="5.5" fill="var(--icon-glyph)" />
      <rect x="77" y="38" width="11" height="52" rx="5.5" fill="var(--icon-glyph)" />
      <rect x="95" y="53" width="11" height="22" rx="5.5" fill="var(--icon-glyph)" />
    </svg>
  );
}
