export type ThemeMode = "light" | "dark" | "system";

const STORAGE_KEY = "g6_theme";

export function loadThemeMode(): ThemeMode {
  try {
    if (typeof window !== "undefined") {
      const param = new URLSearchParams(window.location.search).get("theme");
      if (param === "light" || param === "dark" || param === "system") {
        return param;
      }
    }
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored === "light" || stored === "dark") return stored;
  } catch {
    // ignore storage errors
  }
  return "system";
}

export function applyThemeMode(mode: ThemeMode, persist = true): void {
  if (typeof document !== "undefined") {
    const meta = document.querySelector<HTMLMetaElement>('meta[name="color-scheme"]');
    if (mode === "light" || mode === "dark") {
      document.documentElement.setAttribute("data-theme", mode);
      meta?.setAttribute("content", mode);
    } else {
      document.documentElement.removeAttribute("data-theme");
      meta?.setAttribute("content", "light dark");
    }
  }
  if (persist) {
    try {
      if (mode === "system") {
        localStorage.removeItem(STORAGE_KEY);
      } else {
        localStorage.setItem(STORAGE_KEY, mode);
      }
    } catch {
      // ignore storage errors
    }
  }
}
