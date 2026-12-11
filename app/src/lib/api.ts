// Typed wrappers around the Rust commands in src-tauri/src/commands.rs.
// The UI never sends paths to delete, only ids of items the backend found.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Safety = "safe" | "caution" | "danger";

export interface Item {
  id: number;
  ruleId: string;
  name: string;
  category: string;
  safety: Safety;
  kind: "project" | "global";
  description: string;
  verified: boolean;
  reportOnly: boolean;
  entryCount: number;
  path: string;
  size: number;
  ageDays: number | null;
}

export interface ScanResponse {
  generation: number;
  items: Item[];
  errors: number;
  trackedSkipped: number;
  elapsedMs: number;
  disk: DiskView | null;
}

export interface DiskView {
  total: number;
  free: number;
}

export interface HistoryView {
  freed: number;
  cleaned: number;
}

export interface ScanProgress {
  message: string;
  found: number;
  foundSize: number;
}

export interface RulesInfo {
  count: number;
  warnings: string[];
}

export interface CleanChoices {
  preferTrash: boolean;
  skipCommands: boolean;
}

export interface PreviewRow {
  id: number;
  how: "permanent" | "trash" | "command" | "blocked";
  command: string | null;
  blockedBy: string[];
}

export interface Outcome {
  id: number;
  name: string;
  path: string;
  freed: number;
  how: string;
  skipped: string | null;
  errors: string[];
}

export interface CleanReport {
  outcomes: Outcome[];
  freed: number;
  elapsedMs: number;
  logPath: string | null;
  disks: DiskChange[];
}

export interface DiskChange {
  name: string;
  total: number;
  freeBefore: number;
  freeAfter: number;
}

export interface CleanProgress {
  done: number;
  total: number;
  freed: number;
  current: string;
}

export interface ScanRequest {
  paths: string[];
  global: boolean;
  all: boolean;
}

export const loadRules = () => invoke<RulesInfo>("load_rules");

export const history = () => invoke<HistoryView>("history");

export const scan = (request: ScanRequest) => invoke<ScanResponse>("scan", { request });

export const preview = (generation: number, ids: number[], choices: CleanChoices) =>
  invoke<PreviewRow[]>("preview", { generation, ids, choices });

export const clean = (
  generation: number,
  ids: number[],
  choices: CleanChoices,
  confirmDanger: boolean,
) => invoke<CleanReport>("clean", { generation, ids, choices, confirmDanger });

export const onCleanProgress = (handler: (progress: CleanProgress) => void): Promise<UnlistenFn> =>
  listen<CleanProgress>("clean-progress", (event) => handler(event.payload));

export const onScanProgress = (handler: (progress: ScanProgress) => void): Promise<UnlistenFn> =>
  listen<ScanProgress>("scan-progress", (event) => handler(event.payload));
