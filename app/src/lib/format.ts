// Small display helpers.

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** 1536 → "1.5 KB". Same rules as the Rust `format_size`. */
export function formatSize(bytes: number): string {
  let size = bytes;
  let unit = 0;
  while (size >= 1024 && unit < UNITS.length - 1) {
    size /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${size.toFixed(1)} ${UNITS[unit]}`;
}

/** 850 → "0.9 s", 75000 → "1 min 15 s". */
export function formatDuration(ms: number): string {
  const secs = ms / 1000;
  if (secs < 60) return `${secs.toFixed(1)} s`;
  const whole = Math.floor(secs);
  return `${Math.floor(whole / 60)} min ${whole % 60} s`;
}

/** How long ago something last changed: "today", "3 days ago", "2 years ago". */
export function formatAge(days: number | null): string {
  if (days === null) return "–";
  if (days === 0) return "today";
  if (days === 1) return "yesterday";
  if (days < 60) return `${days} days ago`;
  if (days < 730) return `${Math.floor(days / 30)} months ago`;
  return `${Math.floor(days / 365)} years ago`;
}

/** Items changed this recently may still be in use. */
export const RECENT_DAYS = 7;

/** What each safety level means, in plain words. */
export const SAFETY_HELP = {
  safe: "Comes back by itself or with one command (npm install, cargo build …).",
  caution: "Has to be downloaded or rebuilt again, which can take a long time.",
  danger: "May hold your own data, such as chat history. Always moved to the trash.",
} as const;

/** Errors from `invoke` can be strings or Error objects. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
