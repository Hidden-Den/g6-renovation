export const ZOOM_STORAGE_KEY = "app_ui_zoom";
export const ZOOM_MIN = 0.7;
export const ZOOM_MAX = 2.0;
export const ZOOM_STEP_BUTTON = 0.1;
export const ZOOM_STEP_WHEEL = 0.05;

export function clampZoom(value: number): number {
  if (!Number.isFinite(value)) return 1.0;
  return Math.round(Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, value)) * 100) / 100;
}

export function readInitialZoom(): number {
  try {
    if (typeof window !== "undefined") {
      const param = new URLSearchParams(window.location.search).get("zoom");
      if (param) {
        const numeric = Number(param);
        if (Number.isFinite(numeric)) {
          return clampZoom(numeric > 10 ? numeric / 100 : numeric);
        }
      }
    }
    const raw = localStorage.getItem(ZOOM_STORAGE_KEY);
    if (raw) {
      return clampZoom(parseFloat(raw));
    }
  } catch {
    // ignore storage errors
  }
  return 1.0;
}

export function applyZoomValue(zoom: number, persist = true): number {
  const clamped = clampZoom(zoom);
  if (typeof document !== "undefined") {
    document.documentElement.style.setProperty("--app-zoom", String(clamped));
  }
  if (persist) {
    try {
      localStorage.setItem(ZOOM_STORAGE_KEY, String(clamped));
    } catch {
      // ignore storage errors
    }
  }
  return clamped;
}
