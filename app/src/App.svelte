<script lang="ts">
  import { onMount } from "svelte";
  import { SvelteSet } from "svelte/reactivity";
  import { open } from "@tauri-apps/plugin-dialog";
  import * as api from "./lib/api";
  import type { Item, Safety, ScanProgress } from "./lib/api";
  import { errorText, formatAge, formatDuration, formatSize, RECENT_DAYS, SAFETY_HELP } from "./lib/format";
  import CleanDialog from "./CleanDialog.svelte";
  import wordmarkDark from "./assets/wordmark-dark.png";
  import wordmarkLight from "./assets/wordmark-light.png";

  // ---- state ------------------------------------------------------------
  let items = $state<Item[]>([]);
  let generation = $state(0);
  let scanned = $state(false);
  let scanning = $state(false);
  let progress = $state<ScanProgress | null>(null);
  let problem = $state<string | null>(null);
  let notes = $state<string[]>([]);
  let ruleCount = $state(0);
  let scanMs = $state<number | null>(null);

  const selected = new SvelteSet<number>();
  let category = $state<string | null>(null);
  let showSafety = $state<Record<Safety, boolean>>({ safe: true, caution: true, danger: true });
  let olderThanDays = $state(0);
  let minSizeMb = $state(0);
  let search = $state("");
  let rowLimit = $state(300);
  let dialogOpen = $state(false);
  let theme = $state<"light" | "dark">(
    (localStorage.getItem("theme") as "light" | "dark" | null) ??
      (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light"),
  );

  // ---- derived values ---------------------------------------------------
  const categories = $derived.by(() => {
    const totals = new Map<string, number>();
    for (const item of items) {
      if (item.reportOnly) continue;
      totals.set(item.category, (totals.get(item.category) ?? 0) + item.size);
    }
    return [...totals.entries()].sort((a, b) => b[1] - a[1]);
  });

  const cleanableTotal = $derived(
    items.filter((i) => !i.reportOnly).reduce((sum, i) => sum + i.size, 0),
  );

  const visible = $derived.by(() => {
    const needle = search.trim().toLowerCase();
    return items.filter((item) => {
      if (category && item.category !== category) return false;
      if (!showSafety[item.safety]) return false;
      if (minSizeMb > 0 && item.size < minSizeMb * 1024 * 1024) return false;
      if (olderThanDays > 0 && (item.ageDays === null || item.ageDays < olderThanDays)) {
        return false;
      }
      if (needle && !`${item.name} ${item.path}`.toLowerCase().includes(needle)) return false;
      return true;
    });
  });

  const selectedItems = $derived(items.filter((i) => selected.has(i.id)));
  const selectedSize = $derived(selectedItems.reduce((sum, i) => sum + i.size, 0));

  // ---- effects ----------------------------------------------------------
  $effect(() => {
    document.documentElement.dataset.theme = theme;
    localStorage.setItem("theme", theme);
  });

  onMount(() => {
    api
      .loadRules()
      .then((info) => {
        ruleCount = info.count;
        notes = info.warnings.map((w) => `Rule file problem: ${w}`);
      })
      .catch((e) => (problem = errorText(e)));

    const stop = api.onScanProgress((p) => (progress = p));
    return () => {
      stop.then((unlisten) => unlisten());
    };
  });

  // ---- actions ----------------------------------------------------------
  async function runScan(request: api.ScanRequest) {
    scanning = true;
    problem = null;
    progress = null;
    selected.clear();
    try {
      const result = await api.scan(request);
      items = result.items;
      generation = result.generation;
      scanMs = result.elapsedMs;
      scanned = true;
      rowLimit = 300;
      const extra: string[] = [];
      if (result.trackedSkipped > 0) {
        extra.push(`${result.trackedSkipped} matches skipped because git tracks files in them.`);
      }
      if (result.errors > 0) extra.push(`${result.errors} folders could not be read.`);
      notes = extra;
    } catch (e) {
      problem = errorText(e);
    } finally {
      scanning = false;
    }
  }

  async function scanFolder() {
    const folder = await open({ directory: true, multiple: false, title: "Choose a folder to scan" });
    if (typeof folder === "string") await runScan({ paths: [folder], global: false, all: false });
  }

  function toggle(item: Item) {
    if (item.reportOnly) return;
    if (selected.has(item.id)) selected.delete(item.id);
    else selected.add(item.id);
  }

  function selectAllSafe() {
    for (const item of visible) {
      if (item.safety === "safe" && !item.reportOnly) selected.add(item.id);
    }
  }

  function onCleaned(cleanedIds: number[]) {
    const gone = new Set(cleanedIds);
    items = items.filter((i) => !gone.has(i.id));
    for (const id of cleanedIds) selected.delete(id);
  }
</script>

<div class="app">
  <header>
    <div class="brand">
      <img src={theme === "dark" ? wordmarkLight : wordmarkDark} alt="Cachevane" height="22" />
      <span class="muted">{ruleCount} rules · offline</span>
    </div>
    <div class="total">
      {#if scanned}
        <span class="big">{formatSize(cleanableTotal)}</span>
        <span class="muted">can be cleaned</span>
        {#if scanMs !== null}<span class="muted small">· scanned in {formatDuration(scanMs)}</span>{/if}
      {/if}
    </div>
    <div class="actions">
      <button onclick={() => runScan({ paths: [], global: true, all: true })} disabled={scanning} class="primary">
        Scan everything
      </button>
      <button onclick={() => runScan({ paths: [], global: true, all: false })} disabled={scanning}>
        Global caches
      </button>
      <button onclick={scanFolder} disabled={scanning}>Choose folder…</button>
      <button
        class="icon"
        title="Switch theme"
        onclick={() => (theme = theme === "dark" ? "light" : "dark")}
      >
        {theme === "dark" ? "☀" : "☾"}
      </button>
    </div>
  </header>

  {#if scanning}
    <div class="banner progress">
      <span class="spinner"></span>
      {progress?.message ?? "Starting…"}
      {#if progress && progress.found > 0}
        <span class="muted">· {progress.found} found, {formatSize(progress.foundSize)}</span>
      {/if}
    </div>
  {/if}
  {#if problem}
    <div class="banner error">{problem}</div>
  {/if}
  {#each notes as note (note)}
    <div class="banner note">{note}</div>
  {/each}

  <aside>
    <button class="category" class:active={category === null} onclick={() => (category = null)}>
      <span>All</span><span class="muted">{formatSize(cleanableTotal)}</span>
    </button>
    {#each categories as [name, size] (name)}
      <button class="category" class:active={category === name} onclick={() => (category = name)}>
        <span>{name}</span><span class="muted">{formatSize(size)}</span>
      </button>
    {/each}
  </aside>

  <main>
    <div class="filters">
      {#each ["safe", "caution", "danger"] as const as level (level)}
        <label class="chip {level}" title={SAFETY_HELP[level]}>
          <input type="checkbox" bind:checked={showSafety[level]} />
          {level}
        </label>
      {/each}
      <label title="Hide items that changed recently">
        Unused for
        <input type="number" min="0" bind:value={olderThanDays} /> days
      </label>
      <label>
        Bigger than
        <input type="number" min="0" bind:value={minSizeMb} /> MB
      </label>
      <input class="search" type="search" placeholder="Search name or path" bind:value={search} />
    </div>
    <div class="legend">
      {#each ["safe", "caution", "danger"] as const as level (level)}
        <span><span class="badge {level}">{level}</span> {SAFETY_HELP[level]}</span>
      {/each}
    </div>

    {#if !scanned && !scanning}
      <div class="empty">
        <h2>Find the caches your projects left behind</h2>
        <p class="muted">
          Cachevane looks for node_modules, build folders, package caches, editor caches and AI model
          downloads. Nothing is deleted without a preview, and nothing leaves this computer.
        </p>
        <p class="muted">"Scan everything" checks every local disk and can take a few minutes.</p>
      </div>
    {:else if scanned && visible.length === 0}
      <div class="empty"><p class="muted">Nothing matches.</p></div>
    {:else}
      <div class="table">
        <div class="row head" aria-hidden="true">
          <span></span>
          <span class="size">Size</span>
          <span>Safety</span>
          <span>What it is</span>
          <span>Last changed</span>
          <span>Location</span>
        </div>
        {#each visible.slice(0, rowLimit) as item (item.id)}
          <div
            class="row"
            class:checked={selected.has(item.id)}
            class:disabled={item.reportOnly}
            role="checkbox"
            aria-checked={selected.has(item.id)}
            tabindex="0"
            onclick={() => toggle(item)}
            onkeydown={(e) => (e.key === " " || e.key === "Enter") && (e.preventDefault(), toggle(item))}
          >
            <input type="checkbox" checked={selected.has(item.id)} disabled={item.reportOnly} tabindex="-1" />
            <span class="size">{formatSize(item.size)}</span>
            <span class="badge {item.safety}" title={SAFETY_HELP[item.safety]}>{item.safety}</span>
            <span class="what">
              <span class="name">
                {item.name}
                {#if item.entryCount > 0}<span class="muted"> · {item.entryCount} files</span>{/if}
                {#if !item.verified}<span class="flag" title="This rule has not been checked on a real machine yet">unverified</span>{/if}
                {#if item.reportOnly}<span class="flag">report only</span>{/if}
              </span>
              <span class="desc muted">{item.description}</span>
            </span>
            <span class="age">
              <span class="muted">{formatAge(item.ageDays)}</span>
              {#if item.ageDays !== null && item.ageDays < RECENT_DAYS && !item.reportOnly}
                <span
                  class="recent"
                  title="Changed in the last {RECENT_DAYS} days. You may still be using it; deleting it now means rebuilding or downloading it again."
                >recently used</span>
              {/if}
            </span>
            <span class="path muted" title={item.path}>{item.path}</span>
          </div>
        {/each}
        {#if visible.length > rowLimit}
          <button class="more" onclick={() => (rowLimit += 300)}>
            Show more ({visible.length - rowLimit} left)
          </button>
        {/if}
      </div>
    {/if}
  </main>

  <footer>
    <button onclick={selectAllSafe} disabled={visible.length === 0}>Select all safe</button>
    <button onclick={() => selected.clear()} disabled={selected.size === 0}>Clear</button>
    <span class="spacer"></span>
    <span>{selected.size} selected · <strong>{formatSize(selectedSize)}</strong></span>
    <button class="primary" disabled={selected.size === 0 || scanning} onclick={() => (dialogOpen = true)}>
      Clean…
    </button>
  </footer>
</div>

{#if dialogOpen}
  <CleanDialog
    {generation}
    items={selectedItems}
    onClose={() => (dialogOpen = false)}
    {onCleaned}
  />
{/if}
