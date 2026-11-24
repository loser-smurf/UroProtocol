// A test-only TON Connect wallet injected into the page (never shipped in public/wallets.json).
import type { Page } from '@playwright/test';

export interface SentMessage {
    address: string;
    amount: string;
    payload: string;
}

/** `embedded`: the page runs inside this wallet's own browser (as in a phone wallet app). */
export async function injectWallet(
    page: Page,
    raw: string,
    send?: (m: SentMessage) => Promise<void>,
    embedded = false,
) {
    await page.exposeBinding('__e2eSend', async (_src, msg: SentMessage) => {
        if (!send) throw new Error('this test wallet sends nothing');
        await send(msg);
    });
    // Test-only entry: added to the wallets list by the test, never shipped in public/wallets.json.
    await page.route('**/wallets.json', async (route) => {
        const list = await (await route.fetch()).json();
        list.push({
            app_name: 'uroe2e',
            name: 'E2E test wallet',
            image: './icon.png',
            about_url: 'http://127.0.0.1:4173',
            bridge: [{ type: 'js', key: 'uroe2e' }],
            platforms: ['chrome'],
            features: [{ name: 'SendTransaction', maxMessages: 4 }],
        });
        await route.fulfill({ json: list });
    });
    await page.addInitScript(
        ({ raw, embedded }) => {
            const device = {
                platform: 'browser',
                appName: 'uroe2e',
                appVersion: '1',
                maxProtocolVersion: 2,
                features: ['SendTransaction', { name: 'SendTransaction', maxMessages: 4 }],
            };
            const connectEvent = {
                event: 'connect',
                id: 1,
                payload: {
                    items: [{ name: 'ton_addr', address: raw, network: '-3', publicKey: '', walletStateInit: '' }],
                    device,
                },
            };
            let connected = false;
            (window as unknown as Record<string, unknown>).uroe2e = {
                tonconnect: {
                    deviceInfo: device,
                    walletInfo: {
                        name: 'E2E test wallet',
                        app_name: 'uroe2e',
                        image: './icon.png',
                        about_url: '',
                        platforms: ['chrome'],
                    },
                    protocolVersion: 2,
                    isWalletBrowser: embedded,
                    connect: async () => {
                        connected = true;
                        return connectEvent;
                    },
                    restoreConnection: async () =>
                        connected
                            ? connectEvent
                            : { event: 'connect_error', id: 1, payload: { code: 0, message: 'no' } },
                    send: async (req: { method: string; params: string[]; id: string }) => {
                        if (req.method === 'sendTransaction') {
                            const tx = JSON.parse(req.params[0]!) as {
                                messages: { address: string; amount: string; payload: string }[];
                            };
                            for (const m of tx.messages)
                                await (window as unknown as { __e2eSend: (m: unknown) => Promise<void> }).__e2eSend(m);
                            return { id: req.id, result: 'te6cckEBAQEAAgAAAEysuc0=' };
                        }
                        return { id: req.id, result: {} };
                    },
                    listen: () => () => {},
                    disconnect: async () => {
                        connected = false;
                    },
                },
            };
        },
        { raw, embedded },
    );
}
