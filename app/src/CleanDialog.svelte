<script lang="ts">
  import * as api from "./lib/api";
  import { onMount } from "svelte";
  import type { CleanProgress, CleanReport, Item, PreviewRow } from "./lib/api";
  import { errorText, formatDuration, formatSize } from "./lib/format";

  interface Props {
    generation: number;
    items: Item[];
    onClose: () => void;
    /** `diskGained`: bytes the disks really gained (measured, not estimated). */
    onCleaned: (ids: number[], diskGained: number) => void;
  }
  let { generation, items, onClose, onCleaned }: Props = $props();

  // The word the user must type to clean items that may hold their data.
  const CONFIRM_WORD = "delete";

  let preferTrash = $state(false);
  let skipCommands = $state(false);
  let rows = $state<PreviewRow[]>([]);
  let typed = $state("");
  let busy = $state(false);
  let problem = $state<string | null>(null);
  let report = $state<CleanReport | null>(null);
  let progress = $state<CleanProgress | null>(null);

  onMount(() => {
    const stop = api.onCleanProgress((p) => (progress = p));
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });

  const byId = $derived(new Map(items.map((i) => [i.id, i])));
  const ready = $derived(rows.filter((r) => r.how !== "blocked"));
  const blocked = $derived(rows.filter((r) => r.how === "blocked"));
  const dangerItems = $derived(
    ready.map((r) => byId.get(r.id)).filter((i): i is Item => i?.safety === "danger"),
  );
  const freesNow = $derived(sizeOf(ready.filter((r) => r.how !== "trash")));
  const toTrash = $derived(sizeOf(ready.filter((r) => r.how === "trash")));
  const canClean = $derived(
    !busy && ready.length > 0 && (dangerItems.length === 0 || typed.trim() === CONFIRM_WORD),
  );

  function percent(part: number, whole: number): number {
    return whole > 0 ? (part / whole) * 100 : 0;
  }

  function sizeOf(list: PreviewRow[]): number {
    return list.reduce((sum, r) => sum + (byId.get(r.id)?.size ?? 0), 0);
  }

  // Ask the backend how each item would be cleaned, again whenever an option changes.
  $effect(() => {
    const choices = { preferTrash, skipCommands };
    const ids = items.map((i) => i.id);
    api
      .preview(generation, ids, choices)
      .then((result) => (rows = result))
      .catch((e) => (problem = errorText(e)));
  });

  function describe(row: PreviewRow): string {
    switch (row.how) {
      case "blocked":
        return `Close ${row.blockedBy.join(", ")} first`;
      case "command":
        return `Run \`${row.command}\``;
      case "trash":
        return "Move to trash";
      default:
        return "Delete permanently";
    }
  }

  async function runClean() {
    busy = true;
    problem = null;
    try {
      report = await api.clean(
        generation,
        ready.map((r) => r.id),
        { preferTrash, skipCommands },
        dangerItems.length > 0 && typed.trim() === CONFIRM_WORD,
      );
      const done = report.outcomes.filter((o) => !o.skipped && o.errors.length === 0);
      const diskGained = report.disks.reduce(
        (sum, d) => sum + Math.max(0, d.freeAfter - d.freeBefore),
        0,
      );
      onCleaned(done.map((o) => o.id), diskGained);
    } catch (e) {
      problem = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="overlay" role="presentation" onclick={(e) => e.target === e.currentTarget && !busy && onClose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="dialog-title">
    {#if report}
      <h2 id="dialog-title">
        Freed {formatSize(report.freed)}
        <span class="muted small">in {formatDuration(report.elapsedMs)}</span>
      </h2>
      {#if report.disks.length > 0}
        <div class="disk-changes">
          {#each report.disks as disk (disk.name)}
            {@const gained = Math.max(0, disk.freeAfter - disk.freeBefore)}
            <div>
              <div class="disk-change-head">
                <strong>{disk.name}</strong>
                <span class="muted">
                  {formatSize(disk.freeBefore)} → {formatSize(disk.freeAfter)} free
                </span>
                <strong class="gain">+{formatSize(gained)}</strong>
              </div>
              <div class="disk-bar compare" title="Before: {formatSize(disk.freeBefore)} free">
                <div class="used" style="width: {percent(disk.total - disk.freeAfter, disk.total)}%"></div>
                {#if gained > 0}
                  <div class="freed" style="width: {percent(gained, disk.total)}%"></div>
                {/if}
              </div>
            </div>
          {/each}
          <div class="disk-key muted small">
            <span><i class="used"></i>Used now</span>
            <span><i class="freed"></i>Freed by this clean</span>
          </div>
        </div>
      {/if}
      <div class="list">
        {#each report.outcomes as outcome (outcome.id)}
          <div class="line">
            <span class="size">{outcome.skipped ? "–" : formatSize(outcome.freed)}</span>
            <span>
              <strong>{outcome.name}</strong>
              <span class="muted">{outcome.skipped ?? outcome.how}</span>
              <div class="path muted">{outcome.path}</div>
              {#each outcome.errors as error, index (index)}
                <div class="error-text">{error}</div>
              {/each}
            </span>
          </div>
        {/each}
      </div>
      {#if report.outcomes.some((o) => o.how === "moved to trash" && o.freed > 0)}
        <p class="muted">Items in the trash still use disk space until you empty it.</p>
      {/if}
      {#if report.logPath}<p class="muted small">Log: {report.logPath}</p>{/if}
      <div class="buttons">
        <button class="primary" onclick={onClose}>Close</button>
      </div>
    {:else}
      <h2 id="dialog-title">Clean {items.length} items?</h2>

      <div class="list">
        {#each rows as row (row.id)}
          {@const item = byId.get(row.id)}
          {#if item}
            <div class="line" class:blocked={row.how === "blocked"}>
              <span class="size">{formatSize(item.size)}</span>
              <span>
                <strong>{item.name}</strong>
                <span class="badge {item.safety}">{item.safety}</span>
                <span class="muted">{describe(row)}</span>
                <div class="path muted">{item.path}</div>
              </span>
            </div>
          {/if}
        {/each}
      </div>

      <div class="summary">
        <div>Frees right away: <strong>{formatSize(freesNow)}</strong></div>
        {#if toTrash > 0}
          <div>Moved to the trash: <strong>{formatSize(toTrash)}</strong>
            <span class="muted">(space is freed when you empty the trash)</span></div>
        {/if}
        {#if blocked.length > 0}
          <div class="muted">{blocked.length} items are skipped until their apps are closed.</div>
        {/if}
      </div>

      <label class="option">
        <input type="checkbox" bind:checked={preferTrash} />
        Move everything to the trash instead of deleting permanently
        <span class="muted">(slower, and space is freed only when the trash is emptied)</span>
      </label>
      <label class="option">
        <input type="checkbox" bind:checked={skipCommands} />
        Skip tool commands (npm cache clean, composer clear-cache …) and delete the folders directly
      </label>

      {#if dangerItems.length > 0}
        <div class="danger-box">
          <strong>These may contain your own data.</strong> They will be moved to the trash.
          <ul>
            {#each dangerItems as item (item.id)}
              <li><strong>{item.name}</strong> – {item.description}</li>
            {/each}
          </ul>
          <label>
            Type <code>{CONFIRM_WORD}</code> to include them:
            <input type="text" bind:value={typed} autocomplete="off" spellcheck="false" />
          </label>
        </div>
      {/if}

      {#if problem}<div class="error-text">{problem}</div>{/if}

      {#if busy && progress}
        <div class="clean-progress">
          <div class="bar"><div style="width: {(progress.done / progress.total) * 100}%"></div></div>
          <div class="muted small">
            {progress.done} of {progress.total} done · {formatSize(progress.freed)} freed
          </div>
          <div class="path muted">{progress.current}</div>
        </div>
      {/if}

      <div class="buttons">
        <button onclick={onClose} disabled={busy}>Cancel</button>
        <button class="primary" onclick={runClean} disabled={!canClean}>
          {busy ? "Cleaning…" : `Clean ${ready.length} items`}
        </button>
      </div>
    {/if}
  </div>
</div>
