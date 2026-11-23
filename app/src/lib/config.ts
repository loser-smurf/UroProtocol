// Pools this client offers (12.3: choice of denomination). Each one is accepted only at the
// address computed in WASM from the embedded pool code and these parameters (FE5).
import { TONCENTER } from '../../csp.config.ts';

export interface PoolChoice {
    /** Nanoton per deposit and withdrawal. */
    denomination: string;
    /** Nanoton added to each deposit (gas + storage share; the unspent part comes back). */
    depositFee: string;
    label: string;
}

export const POOLS: PoolChoice[] = [{ denomination: '1000000000', depositFee: '300000000', label: '1 TON' }];

export const TONCENTER_API = `${TONCENTER}/api/v2`;
export const INDEXER_URL: string = __INDEXER__;
/** Relayers of this build (13.5); the CSP allows exactly these. */
export const RELAYERS: string[] = __RELAYERS__;
/** TON Connect chain id of testnet. */
export const TESTNET_CHAIN = '-3';
/** Anonymity rules shared with the CLI (poolsync::client). */
export const SMALL_SET = 20;

/** Explorer for links the user may open (navigation, not fetched by the page). */
export const EXPLORER = 'https://testnet.tonviewer.com';
/** Testnet faucet bot. */
export const FAUCET = 'https://t.me/testgiver_ton_bot';
/** How often the trackers re-sync the pool while waiting (toncenter allows ~1 request/s). */
export const TRACK_INTERVAL_MS = 15_000;
