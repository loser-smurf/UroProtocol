<script lang="ts">
    // A QR code drawn as one SVG path (no image, no inline style: fits the CSP). Encoding by
    // qrcode-generator, error correction M, a 4-module quiet zone.
    import qrcode from 'qrcode-generator';

    let { text, label, testid }: { text: string; label: string; testid?: string } = $props();

    const code = $derived(build(text));

    function build(t: string): { size: number; d: string } {
        const qr = qrcode(0, 'M');
        qr.addData(t);
        qr.make();
        const n = qr.getModuleCount();
        let d = '';
        for (let r = 0; r < n; r++) for (let c = 0; c < n; c++) if (qr.isDark(r, c)) d += `M${c + 4} ${r + 4}h1v1h-1z`;
        return { size: n + 8, d };
    }
</script>

<svg
    class="qr"
    viewBox={`0 0 ${code.size} ${code.size}`}
    role="img"
    aria-label={label}
    shape-rendering="crispEdges"
    data-testid={testid}
>
    <rect width={code.size} height={code.size} fill="#ffffff" />
    <path d={code.d} fill="#231744" />
</svg>

<style>
    .qr {
        display: block;
        width: min(260px, 100%);
        height: auto;
        margin: 0 auto;
        border-radius: 16px;
        border: 1px solid var(--line);
    }
</style>
