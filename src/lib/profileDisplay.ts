import type { SoundProfile } from "../api/types";
import type { I18nKey } from "../i18n";

const BUILTIN_PROFILE_KEYS: Record<string, I18nKey> = {
  music: "sound.profile.music",
  gaming: "sound.profile.gaming",
  movie: "sound.profile.movie",
  "hd560s-harman": "sound.profile.hd560s-harman",
  "hd560s-warm": "sound.profile.hd560s-warm",
  "speakers-21-balanced": "sound.profile.speakers-21-balanced",
  "speakers-21-cinema": "sound.profile.speakers-21-cinema",
  "speakers-21-night": "sound.profile.speakers-21-night",
  "open-back": "sound.profile.open-back",
  "closed-back": "sound.profile.closed-back",
  iem: "sound.profile.iem",
  "monitor-flat": "sound.profile.monitor-flat",
  "vocal-acoustic": "sound.profile.vocal-acoustic",
  electronic: "sound.profile.electronic",
  "hiphop-bass": "sound.profile.hiphop-bass",
  "rock-metal": "sound.profile.rock-metal",
  "jazz-classical": "sound.profile.jazz-classical",
  "night-mode": "sound.profile.night-mode",
};

export function getProfileDisplayName(
  t: (key: I18nKey) => string,
  profile: Pick<SoundProfile, "id" | "name">
): string {
  const key = BUILTIN_PROFILE_KEYS[profile.id];
  return key ? t(key) : profile.name;
}
