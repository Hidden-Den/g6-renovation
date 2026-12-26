import ru from "./ru.json";
import en from "./en.json";

export type Locale = "ru" | "en";
export type I18nKey = keyof typeof ru;

const STORAGE_KEY = "g6_lang";

const dictionaries: Record<Locale, Record<I18nKey, string>> = {
  ru,
  en,
};

export function detectInitialLocale(): Locale {
  try {
    if (typeof window !== "undefined") {
      const urlParam = new URLSearchParams(window.location.search).get("lang");
      if (urlParam === "ru" || urlParam === "en") return urlParam;
    }
    const stored = localStorage.getItem(STORAGE_KEY);
    if (stored === "ru" || stored === "en") return stored;
  } catch {
    // ignore storage errors
  }
  if (typeof navigator !== "undefined" && navigator.language.toLowerCase().startsWith("ru")) {
    return "ru";
  }
  return "en";
}

export function saveLocale(locale: Locale): void {
  try {
    localStorage.setItem(STORAGE_KEY, locale);
  } catch {
    // ignore storage errors
  }
  if (typeof document !== "undefined") {
    document.documentElement.lang = locale;
  }
}

export function translate(locale: Locale, key: I18nKey): string {
  return dictionaries[locale][key] ?? dictionaries.en[key] ?? key;
}

export { ru, en };
