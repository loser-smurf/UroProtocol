// TON Connect (12.2): the SDK only, our own UI. Analytics off, the wallets list from our own
// origin (no config.ton.org), testnet only. The bridge of the chosen wallet still sees the IP,
// the wallet address and the transaction to sign (FE7, question 61).
import TonConnect, {
    CHAIN,
    isWalletInfoCurrentlyInjected,
    isWalletInfoRemote,
    type Wallet,
    type WalletInfo,
} from '@tonconnect/sdk';

const here = (path: string) => new URL(path, window.location.href).href;

export const connector = new TonConnect({
    manifestUrl: here('./tonconnect-manifest.json'),
    walletsListSource: here('./wallets.json'),
    analytics: { mode: 'off' },
    // Keep the bridge connection open while the tab is hidden: on a desktop the user approves in
    // another tab or on the phone, and the wallet's answer must not be missed.
    disableAutoPauseConnection: true,
});
connector.setConnectionNetwork(CHAIN.TESTNET);

export type { Wallet, WalletInfo };

export async function wallets(): Promise<WalletInfo[]> {
    return connector.getWallets();
}

/** Starts a connection. A remote wallet gives a link to open (no QR: no extra dependency). */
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
    if (w.account.chain !== CHAIN.TESTNET) throw new Error('the wallet is not on testnet');
    await connector.sendTransaction({
        validUntil: Math.floor(Date.now() / 1000) + 300,
        network: CHAIN.TESTNET,
        messages: [{ address, amount, payload }],
    });
}
