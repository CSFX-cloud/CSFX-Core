<script lang="ts">
    import { Select } from "$lib/components/ui/select";
    type Props = { offset: number; total: number; pageSize: number; sizes?: number[]; noun?: string; onpage: (offset: number) => void; onsize: (size: number) => void };

    const EDGE_PAGES = 1;
    const NEIGHBOR_PAGES = 1;

    let { offset, total, pageSize, sizes = [25, 50, 100], noun = "events", onpage, onsize }: Props = $props();

    const pageCount = $derived(Math.max(1, Math.ceil(total / pageSize)));
    const current = $derived(Math.floor(offset / pageSize) + 1);
    const last = $derived(Math.min(total, offset + pageSize));
    const pages = $derived(visiblePages(current, pageCount));

    function visiblePages(active: number, count: number): (number | null)[] {
        const keep = new Set([...Array.from({ length: EDGE_PAGES }, (_, index) => index + 1), ...Array.from({ length: EDGE_PAGES }, (_, index) => count - index)]);
        for (let page = active - NEIGHBOR_PAGES; page <= active + NEIGHBOR_PAGES; page++) keep.add(page);
        const ordered = [...keep].filter((page) => page >= 1 && page <= count).sort((a, b) => a - b);
        return ordered.flatMap((page, index) => (index > 0 && page - ordered[index - 1] > 1 ? [null, page] : [page]));
    }
</script>

<nav class="cx-pager" aria-label="Pagination">
    <span>{total === 0 ? 0 : offset + 1}-{last} of {total.toLocaleString()} {noun}</span>
    <div class="cx-pager__controls">
        <div class="cx-pager__size">
            <span>Rows per page</span>
            <Select class="cx-control" aria-label="Rows per page" value={String(pageSize)} options={sizes.map((size) => ({ value: String(size), label: String(size) }))} onchange={(size) => onsize(Number(size))} />
        </div>
        <button type="button" disabled={current === 1} onclick={() => onpage(Math.max(0, offset - pageSize))}>Previous</button>
        {#each pages as page, index (page ?? `gap-${index}`)}
            {#if page === null}
                <span class="cx-pager__gap" aria-hidden="true">...</span>
            {:else}
                <button type="button" aria-current={page === current ? "page" : undefined} onclick={() => onpage((page - 1) * pageSize)}>{page}</button>
            {/if}
        {/each}
        <button type="button" disabled={current === pageCount} onclick={() => onpage(offset + pageSize)}>Next</button>
    </div>
</nav>
