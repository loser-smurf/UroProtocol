// Note files: saved by the browser's download, read back with a file picker. The note is never
// put in the URL or in any request; the browser keeps it only encrypted (vault.ts, FE4).

import { NETWORK } from './network';

/** Saves the note as a file. The file name carries no secret (only the network and the pool). */
export function downloadNote(note: string, denominationLabel: string): void {
    const blob = new Blob([`${note}\n`], { type: 'text/plain' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `uroprotocol-${NETWORK}-${denominationLabel.replace(/\s+/g, '')}.note`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** The note from a picked file (first line). */
export async function readNote(file: File): Promise<string> {
    if (file.size > 4096) throw new Error('this is not a note file');
    const text = await file.text();
    const line = text.split(/\r?\n/)[0]?.trim() ?? '';
    if (!line.startsWith('tonpool-v1-')) throw new Error('this is not a note file');
    return line;
}

export function tonAmount(nanoton: string): string {
    const n = BigInt(nanoton);
    const whole = n / 1_000_000_000n;
    const frac = (n % 1_000_000_000n).toString().padStart(9, '0').replace(/0+$/, '');
    return frac ? `${whole}.${frac}` : `${whole}`;
}
