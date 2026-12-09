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

/** 0 → "today", 1 → "1 day", 400 → "1 year". */
export function formatAge(days: number | null): string {
  if (days === null) return "–";
  if (days === 0) return "today";
  if (days < 60) return `${days} day${days === 1 ? "" : "s"}`;
  if (days < 730) return `${Math.floor(days / 30)} months`;
  return `${Math.floor(days / 365)} years`;
}

/** Errors from `invoke` can be strings or Error objects. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
