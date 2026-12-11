<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import * as api from "./lib/api";
  import type { DiskView, HistoryView, Item, ScanProgress, ScanRequest } from "./lib/api";
  import { errorText } from "./lib/format";
  import Overview from "./Overview.svelte";
  import Review from "./Review.svelte";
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
  let lastScanAt = $state<number | null>(null);
  let lastRequest = $state<ScanRequest | null>(null);
  let disk = $state<DiskView | null>(null);
  let history = $state<HistoryView | null>(null);
  let now = $state(Date.now());

  let view = $state<"overview" | "review">("overview");
  let reviewCategory = $state<string | null>(null);
  let toClean = $state<Item[] | null>(null);
  let theme = $state<"light" | "dark">(
    (localStorage.getItem("theme") as "light" | "dark" | null) ??
      (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light"),
  );

  const lastScanText = $derived.by(() => {
    if (lastScanAt === null) return "Not scanned yet";
    const minutes = Math.floor((now - lastScanAt) / 60000);
    if (minutes < 1) return "Last scan: just now";
    if (minutes < 60) return `Last scan: ${minutes} min ago`;
    return `Last scan: ${Math.floor(minutes / 60)} h ago`;
  });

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
    refreshHistory();

    const stop = api.onScanProgress((p) => (progress = p));
    const clock = setInterval(() => (now = Date.now()), 30_000);
    return () => {
      clearInterval(clock);
      stop.then((unlisten) => unlisten());
    };
  });

  // ---- actions ----------------------------------------------------------
  function refreshHistory() {
    api
      .history()
      .then((h) => (history = h))
      .catch(() => (history = null));
  }

  async function runScan(request: ScanRequest) {
    scanning = true;
    problem = null;
    progress = null;
    view = "overview";
    try {
      const result = await api.scan(request);
      items = result.items;
      generation = result.generation;
      scanMs = result.elapsedMs;
      disk = result.disk;
      lastScanAt = Date.now();
      now = Date.now();
      lastRequest = request;
      scanned = true;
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

  async function chooseFolder() {
    const folder = await open({ directory: true, multiple: false, title: "Choose a folder to scan" });
    if (typeof folder === "string") await runScan({ paths: [folder], global: false, all: false });
  }

  function review(category: string | null) {
    reviewCategory = category;
    view = "review";
  }

  function onCleaned(cleanedIds: number[], diskGained: number) {
    const gone = new Set(cleanedIds);
    items = items.filter((i) => !gone.has(i.id));
    // Keep the overview's disk bar current without scanning again.
    if (disk) disk = { ...disk, free: Math.min(disk.total, disk.free + diskGained) };
    refreshHistory();
  }
</script>

<div class="app">
  <header class="topbar">
    <div class="topbar-left">
      {#if view === "review"}
        <button class="link back" onclick={() => (view = "overview")}>← Overview</button>
      {:else}
        <img src={theme === "dark" ? wordmarkLight : wordmarkDark} alt="Cachevane" height="18" />
      {/if}
    </div>
    <div class="status">
      <span class="dot" class:busy={scanning}></span>
      {scanning ? "Scanning…" : "Ready"}
      <span class="sep">•</span>
      <span class="muted">{lastScanText}</span>
      <span class="sep">•</span>
      <span class="muted" title="Cachevane never connects to the network">{ruleCount} rules · offline</span>
    </div>
    <div class="topbar-right">
      <button
        class="icon"
        title="Switch theme"
        onclick={() => (theme = theme === "dark" ? "light" : "dark")}
      >
        {theme === "dark" ? "☀" : "☾"}
      </button>
    </div>
  </header>

  {#if problem}
    <div class="banner error">{problem}</div>
  {/if}
  {#each notes as note (note)}
    <div class="banner note">{note}</div>
  {/each}

  <div class="content">
    {#if view === "overview"}
      <Overview
        {items}
        {scanned}
        {scanning}
        {progress}
        {scanMs}
        {disk}
        {history}
        canRescan={lastRequest !== null}
        onScan={runScan}
        onChooseFolder={chooseFolder}
        onRescan={() => lastRequest && runScan(lastRequest)}
        onReview={review}
        onCleanAll={(list) => (toClean = list)}
      />
    {:else}
      <Review {items} initialCategory={reviewCategory} {scanning} onClean={(list) => (toClean = list)} />
    {/if}
  </div>
</div>

{#if toClean}
  <CleanDialog {generation} items={toClean} onClose={() => (toClean = null)} {onCleaned} />
{/if}
