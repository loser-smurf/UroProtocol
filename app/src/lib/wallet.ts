// TON Connect (12.2): the SDK only, our own UI. Analytics off, the wallets list from our own
// origin (no config.ton.org), on the page's network only. The bridge of the chosen wallet still sees the IP,
// the wallet address and the transaction to sign (FE7, question 61).
import TonConnect, {
    CHAIN,
    isWalletInfoCurrentlyEmbedded,
    isWalletInfoCurrentlyInjected,
    isWalletInfoRemote,
    type Wallet,
    type WalletInfo,
    type WalletInfoRemote,
} from '@tonconnect/sdk';
import { NETWORK } from './network';

const here = (path: string) => new URL(path, window.location.href).href;

export const connector = new TonConnect({
    manifestUrl: here('./tonconnect-manifest.json'),
    walletsListSource: here('./wallets.json'),
    analytics: { mode: 'off' },
    // Keep the bridge connection open while the tab is hidden: on a desktop the user approves in
    // another tab or on the phone, and the wallet's answer must not be missed.
    disableAutoPauseConnection: true,
});
// The wallet must be on the page's network (spec §1b).
const CHAIN_ID = NETWORK === 'mainnet' ? CHAIN.MAINNET : CHAIN.TESTNET;
connector.setConnectionNetwork(CHAIN_ID);

export type { Wallet, WalletInfo, WalletInfoRemote };

/** What this browser can use. A phone app cannot be detected from a page; a wallet that has
 * put its bridge into the page (an extension, or the wallet's own in-app browser) can. */
export interface WalletChoices {
    /** The page runs inside this wallet's in-app browser: use only it. */
    embedded: WalletInfo | null;
    /** Wallets present in this browser right now (extensions). */
    injected: WalletInfo[];
    /** Wallets reached by a link or a QR code through their bridge. */
    remote: WalletInfoRemote[];
}

export async function walletChoices(): Promise<WalletChoices> {
    const all = await connector.getWallets();
    return {
        embedded: all.find(isWalletInfoCurrentlyEmbedded) ?? null,
        injected: all.filter(isWalletInfoCurrentlyInjected),
        remote: all.filter(isWalletInfoRemote),
    };
}

/** One `tc://` link that any TON Connect wallet opens (the QR code, or "open the wallet" on a
 * phone, where the system picks the installed wallet). The answer may come through any of the
 * listed bridges, so each of them is contacted (FE7). */
export function connectAnyLink(remote: WalletInfoRemote[]): string {
    const bridges = [...new Set(remote.map((w) => w.bridgeUrl))].map((bridgeUrl) => ({ bridgeUrl }));
    if (bridges.length === 0) throw new Error('no wallet bridge in the wallets list');
    return connector.connect(bridges);
}

/** Starts a connection with one wallet: an injected one is asked directly, a remote one gives
 * its own link. */
export function connect(w: WalletInfo): string | null {
    if (isWalletInfoCurrentlyInjected(w)) {
        connector.connect({ jsBridgeKey: w.jsBridgeKey });
        return null;
    }
    if (isWalletInfoRemote(w)) {
        return connector.connect({ universalLink: w.universalLink, bridgeUrl: w.bridgeUrl }) as string;
    }
    throw new Error('this wallet cannot be used from this browser');
}

/** Sends one message from the connected wallet. */
export async function send(address: string, amount: string, payload: string): Promise<void> {
    const w = connector.wallet;
    if (!w) throw new Error('connect a wallet first');
    if (w.account.chain !== CHAIN_ID) throw new Error(`the wallet is not on ${NETWORK}`);
    await connector.sendTransaction({
        validUntil: Math.floor(Date.now() / 1000) + 300,
        network: CHAIN_ID,
        messages: [{ address, amount, payload }],
    });
}
