// Pools this client offers (12.3, spec §30: 1, 10, 50, 100 and 1000 TON). Each one is accepted only
// at the address computed in WASM from the embedded pool code and its denomination (FE5).
import { TONCENTER_MAINNET, TONCENTER_TESTNET } from '../../csp.config.ts';
import { NETWORK } from './network';

export interface PoolChoice {
    /** Nanoton per deposit and withdrawal. */
    denomination: string;
    label: string;
}

export const POOLS: PoolChoice[] = [
    { denomination: '1000000000', label: '1 TON' },
    { denomination: '10000000000', label: '10 TON' },
    { denomination: '50000000000', label: '50 TON' },
    { denomination: '100000000000', label: '100 TON' },
    { denomination: '1000000000000', label: '1000 TON' },
];
/** Largest gas and storage part of a deposit the client accepts (same bound as the CLI). */
export const MAX_DEPOSIT_GAS = 500_000_000n;

export const TONCENTER_API = `${NETWORK === 'mainnet' ? TONCENTER_MAINNET : TONCENTER_TESTNET}/api/v2`;
/** The indexer and the relayers of this build serve the testnet pools only (mainnet has neither
 * yet: its pages read the full history from toncenter and withdraw from the user's wallet). */
export const INDEXER_URL: string = NETWORK === 'testnet' ? __INDEXER__ : '';
/** Relayers of this build (13.5); the CSP allows exactly these. */
export const RELAYERS: string[] = NETWORK === 'testnet' ? __RELAYERS__ : [];
/** Anonymity rules shared with the CLI (poolsync::client). */
export const SMALL_SET = 20;

/** About how much of a deposit's gas part comes back to the wallet a few seconds later (the
 * measured insertion leaves about 0.0736 TON unused; spec §30). Shown as an estimate only. */
export const DEPOSIT_REFUND_ABOUT = 73_600_000n;

/** The privacy indicator on Deposit: under LOW deposits low, from GOOD on good, medium between.
 * Only for the user's eye; the withdraw warning keeps SMALL_SET, shared with the CLI. */
export const PRIVACY_LOW = 10;
export const PRIVACY_GOOD = 50;

/** Explorer for links the user may open (navigation, not fetched by the page). */
export const EXPLORER = NETWORK === 'mainnet' ? 'https://tonviewer.com' : 'https://testnet.tonviewer.com';
/** Testnet faucet bot (shown on testnet only). */
export const FAUCET = 'https://t.me/testgiver_ton_bot';
/** How often the trackers re-sync the pool while waiting (toncenter allows ~1 request/s). */
export const TRACK_INTERVAL_MS = 15_000;
