<script lang="ts">
  import type { DiskView, HistoryView, Item, ScanProgress, ScanRequest } from "./lib/api";
  import { CATEGORIES, lookOf } from "./lib/categories";
  import { formatDuration, formatSize, RECENT_DAYS } from "./lib/format";

  interface Props {
    items: Item[];
    scanned: boolean;
    scanning: boolean;
    progress: ScanProgress | null;
    scanMs: number | null;
    disk: DiskView | null;
    history: HistoryView | null;
    canRescan: boolean;
    onScan: (request: ScanRequest) => void;
    onChooseFolder: () => void;
    onRescan: () => void;
    onReview: (category: string | null) => void;
    onCleanAll: (items: Item[]) => void;
  }
  let {
    items,
    scanned,
    scanning,
    progress,
    scanMs,
    disk,
    history,
    canRescan,
    onScan,
    onChooseFolder,
    onRescan,
    onReview,
    onCleanAll,
  }: Props = $props();

  const cleanable = $derived(items.filter((i) => !i.reportOnly));
  const total = $derived(cleanable.reduce((sum, i) => sum + i.size, 0));
  const projectCount = $derived(new Set(cleanable.filter((i) => i.kind === "project").map(projectOf)).size);
  const cacheCount = $derived(cleanable.filter((i) => i.kind === "global").length);
  const largest = $derived(cleanable.reduce((max, i) => Math.max(max, i.size), 0));

  // "Clean all" only takes what is safe and not touched recently.
  const quickClean = $derived(
    cleanable.filter((i) => i.safety === "safe" && (i.ageDays === null || i.ageDays >= RECENT_DAYS)),
  );
  const quickSize = $derived(quickClean.reduce((sum, i) => sum + i.size, 0));

  const cards = $derived.by(() => {
    const byName = new Map<string, { size: number; projects: Set<string>; caches: number }>();
    for (const item of cleanable) {
      const entry = byName.get(item.category) ?? { size: 0, projects: new Set(), caches: 0 };
      entry.size += item.size;
      if (item.kind === "project") entry.projects.add(projectOf(item));
      else entry.caches += 1;
      byName.set(item.category, entry);
    }
    const names = new Set([...CATEGORIES.map((c) => c.name), ...byName.keys()]);
    const list = [...names].map((name) => {
      const entry = byName.get(name);
      return {
        look: lookOf(name),
        size: entry?.size ?? 0,
        projects: entry?.projects.size ?? 0,
        caches: entry?.caches ?? 0,
      };
    });
    return list.sort((a, b) => b.size - a.size);
  });
  const biggestCard = $derived(Math.max(1, ...cards.map((c) => c.size)));

  /** The project folder an item belongs to: its path without the last part. */
  function projectOf(item: Item): string {
    return item.path.replace(/[\\/][^\\/]+[\\/]?$/, "");
  }

  function countText(projects: number, caches: number): string {
    const parts: string[] = [];
    if (projects > 0) parts.push(`${projects} project${projects === 1 ? "" : "s"}`);
    if (caches > 0) parts.push(`${caches} cache${caches === 1 ? "" : "s"}`);
    return parts.length > 0 ? parts.join(" · ") : "Nothing found";
  }
</script>

<div class="overview">
  <section class="hero">
    {#if scanning}
      <div class="ring" aria-hidden="true"></div>
      <div class="hero-number">{formatSize(progress?.foundSize ?? 0)}</div>
      <p class="hero-sub">found so far{progress && progress.found > 0 ? ` in ${progress.found} places` : ""}</p>
      <p class="muted small path-line">{progress?.message ?? "Starting…"}</p>
    {:else if !scanned}
      <h1>Find the caches your projects left behind</h1>
      <p class="hero-sub">
        node_modules, build folders, package caches, editor caches and AI model downloads.
        Nothing is deleted without a preview, and nothing leaves this computer.
      </p>
      <div class="hero-actions">
        <button class="primary big" onclick={() => onScan({ paths: [], global: true, all: true })}>
          Scan everything
        </button>
        <button class="big" onclick={() => onScan({ paths: [], global: true, all: false })}>Global caches</button>
        <button class="big" onclick={onChooseFolder}>Choose folder…</button>
      </div>
      <p class="muted small">"Scan everything" checks every local disk and can take a few minutes.</p>
    {:else}
      <div class="hero-number">{formatSize(total)}</div>
      <p class="hero-sub">
        recoverable across <strong>{projectCount}</strong> project{projectCount === 1 ? "" : "s"}
        and <strong>{cacheCount}</strong> cache{cacheCount === 1 ? "" : "s"}
      </p>
      <span class="pill"><span class="dot"></span>Scan complete{scanMs !== null ? ` · ${formatDuration(scanMs)}` : ""}</span>
    {/if}

    {#if history || scanned}
      <div class="stats">
        {#if history}
          <span title="Freed by Cachevane so far, from the local log">
            <span class="stat-icon">🗑</span><strong>{formatSize(history.freed)}</strong> freed
          </span>
          <span class="sep">•</span>
          <span><span class="stat-icon">⚡</span><strong>{history.cleaned}</strong> cleanups</span>
        {/if}
        {#if scanned && !scanning}
          <span class="sep">•</span>
          <span><strong>{cleanable.length}</strong> items</span>
          <span class="sep">•</span>
          <span><strong>{formatSize(largest)}</strong> largest</span>
        {/if}
      </div>
    {/if}

    {#if disk && !scanning}
      <div class="disk">
        <div class="disk-bar">
          <div style="width: {((disk.total - disk.free) / disk.total) * 100}%"></div>
        </div>
        <div class="disk-legend">
          <span>{formatSize(disk.total - disk.free)} used</span>
          <span>{formatSize(disk.free)} free</span>
        </div>
      </div>
    {/if}
  </section>

  {#if scanned}
    <section class="cards">
      {#each cards as card (card.look.name)}
        <div class="card" class:empty={card.size === 0} style="--c: {card.look.color}">
          <span class="mono" aria-hidden="true">{card.look.mono}</span>
          <div class="card-name">{card.look.name}</div>
          <div class="card-size">{formatSize(card.size)}</div>
          <div class="card-foot">
            <span class="muted">{countText(card.projects, card.caches)}</span>
            {#if card.size > 0}
              <button class="review" onclick={() => onReview(card.look.name)}>Review</button>
            {/if}
          </div>
          <div class="card-bar"><div style="width: {(card.size / biggestCard) * 100}%"></div></div>
        </div>
      {/each}
    </section>

    <div class="dock">
      <button
        class="clean-all"
        disabled={quickClean.length === 0 || scanning}
        title="Cleans every safe item that was not changed in the last {RECENT_DAYS} days. You see a preview first."
        onclick={() => onCleanAll(quickClean)}
      >
        <span aria-hidden="true">🗑</span> Clean All <span class="badge-size">{formatSize(quickSize)}</span>
      </button>
      <div class="dock-links">
        <button class="link" onclick={() => onReview(null)}>Review everything</button>
        {#if canRescan}
          <span class="sep">•</span>
          <button class="link" onclick={onRescan} disabled={scanning}>↻ Scan again</button>
        {/if}
        <span class="sep">•</span>
        <button class="link" onclick={() => onScan({ paths: [], global: true, all: true })} disabled={scanning}>
          Scan everything
        </button>
        <span class="sep">•</span>
        <button class="link" onclick={onChooseFolder} disabled={scanning}>Choose folder…</button>
      </div>
    </div>
  {/if}
</div>
