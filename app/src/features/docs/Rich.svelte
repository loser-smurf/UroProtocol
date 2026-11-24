<script lang="ts">
    import { inline } from './markdown';
    let { text }: { text: string } = $props();
    const spans = $derived(inline(text));
</script>

{#each spans as s, i (i)}{#if s.code}<code>{s.text}</code>{:else if s.bold}<strong>{s.text}</strong>{:else}{s.text}{/if}{/each}
