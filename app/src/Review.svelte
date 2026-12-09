<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import type { Item, Safety } from "./lib/api";
  import { formatAge, formatSize, RECENT_DAYS, SAFETY_HELP } from "./lib/format";

  interface Props {
    items: Item[];
    initialCategory: string | null;
    scanning: boolean;
    onClean: (items: Item[]) => void;
  }
  let { items, initialCategory, scanning, onClean }: Props = $props();

  const selected = new SvelteSet<number>();
  // Starts at the category whose "Review" was clicked; the sidebar changes it later.
  // svelte-ignore state_referenced_locally
  let category = $state<string | null>(initialCategory);
  let showSafety = $state<Record<Safety, boolean>>({ safe: true, caution: true, danger: true });
  let olderThanDays = $state(0);
  let minSizeMb = $state(0);
  let search = $state("");
  let rowLimit = $state(300);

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

  // Items that were cleaned disappear from `items`, so they drop out of the selection too.
  const selectedItems = $derived(items.filter((i) => selected.has(i.id)));
  const selectedSize = $derived(selectedItems.reduce((sum, i) => sum + i.size, 0));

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
</script>

<div class="review-view">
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

    {#if visible.length === 0}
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
    <span>{selectedItems.length} selected · <strong>{formatSize(selectedSize)}</strong></span>
    <button
      class="primary"
      disabled={selectedItems.length === 0 || scanning}
      onclick={() => onClean(selectedItems)}
    >
      Clean…
    </button>
  </footer>
</div>
