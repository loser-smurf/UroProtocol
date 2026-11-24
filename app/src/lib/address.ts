// One short form for an address everywhere on the page: the first and the last 4 characters.
// The full user-friendly testnet form (non-bounceable, test-only: "0Q…") stays in the title,
// the aria-label and the clipboard.

/** "0QAn6h…1NqkK2" -> "0QAn…qkK2"; anything of 9 characters or fewer is shown whole. */
export function shortAddress(address: string): string {
    const a = address.trim();
    return a.length > 9 ? `${a.slice(0, 4)}…${a.slice(-4)}` : a;
}
