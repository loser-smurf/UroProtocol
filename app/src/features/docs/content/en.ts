// Docs content in English: the same modules, diagrams and order as ru.ts. Amounts are in Gram at
// today's network prices.
import type { Module } from './types';

export const en: Module[] = [
    {
        title: 'Introduction',
        lead: 'A service that moves Gram so that **nobody can link** where the money came from and where it went. It runs on the **test network** only: test coins only.',
        diagrams: [
            {
                kind: 'flow',
                title: 'The path of the money',
                steps: [
                    {
                        icon: '👛',
                        title: 'Your wallet',
                        text: 'Sends the deposit. In return you get a **note**.',
                        color: 4,
                    },
                    { icon: '🏦', title: 'The pool', text: "Mixes everyone's deposits. There is no admin.", color: 3 },
                    {
                        icon: '📬',
                        title: 'A new address',
                        text: 'Receives the money by the note. No visible link to your wallet.',
                        color: 6,
                    },
                ],
                labels: ['deposit', 'withdraw with the note'],
            },
        ],
        cards: [
            {
                icon: '⚠️',
                title: 'Test network only',
                text: [
                    'The keys of the circuit are test keys: anyone can forge a proof. **Never** put real money in.',
                    'An MPC ceremony comes before any launch on the main network.',
                ],
                color: 1,
            },
        ],
    },
    {
        title: 'The idea: a shared pool',
        lead: 'Everyone puts in the same amount and takes it out to any address. So nobody can tell whose coin went where.',
        diagrams: [
            {
                kind: 'flow',
                steps: [
                    { icon: '🏦', title: 'A shared pool', text: 'Many people put in **the same** amount.', color: 5 },
                    {
                        icon: '🎫',
                        title: 'The note',
                        text: 'A secret receipt for one amount. Whoever holds it can take it out.',
                        color: 1,
                    },
                    {
                        icon: '🧾',
                        title: 'The proof',
                        text: '"I hold the receipt of one of the deposits" — without saying which.',
                        color: 4,
                    },
                ],
            },
        ],
        cards: [
            {
                icon: '🏦',
                title: 'The pool',
                text: [
                    'Many people put **the same** amount into it, for example 1 Gram each.',
                    'Later anyone holding a receipt can take the amount out **to any address**.',
                    'The coins are identical, so nobody knows **whose** coin left.',
                ],
                color: 5,
            },
            {
                icon: '🎫',
                title: 'The note: a secret receipt',
                text: [
                    'Made when you deposit and kept **in your browser, encrypted**. The file is a backup copy.',
                    '**Lose the note and the money is lost.** Whoever sees the note can take the money.',
                ],
                color: 1,
            },
            {
                icon: '🧾',
                title: 'A proof instead of an ID',
                text: [
                    'Your device builds a **mathematical proof** by itself.',
                    'The pool checks it and pays **without learning** which deposit is yours. A receipt works once.',
                ],
                color: 4,
            },
        ],
    },
    {
        title: 'Deposit',
        lead: 'Five steps. The note is kept in the browser; the file is optional.',
        diagrams: [
            {
                kind: 'flow',
                numbered: true,
                steps: [
                    { title: 'Pick a pool', text: '1 · 10 · 50 · 100 · 1000 Gram', color: 4 },
                    { title: 'Create the note', text: 'Kept in the browser, **encrypted**.', color: 4 },
                    { title: 'Send', text: 'For the 1 Gram pool: **≈ 1.2272 Gram**.', color: 4 },
                    { title: 'Change', text: '**≈ 0.07** comes back within seconds.', color: 4 },
                    { title: 'Wait', text: 'Better **a day or more**.', color: 4 },
                ],
            },
        ],
        cards: [
            {
                icon: '💾',
                title: 'Download the note file',
                text: [
                    'The "download file" button makes a copy that will not disappear.',
                    'Without the file, clearing site data, a private window or losing the device = **losing the deposit**.',
                ],
                color: 3,
            },
            {
                icon: '⏳',
                title: 'Why wait',
                text: [
                    'Deposit and withdraw right away, and timing alone links the two.',
                    'The more people deposit after you, the harder you are to find.',
                ],
                color: 4,
            },
        ],
    },
    {
        title: 'Withdraw',
        lead: 'The proof is made on your device. The note is never sent anywhere.',
        diagrams: [
            {
                kind: 'flow',
                numbered: true,
                steps: [
                    { title: 'Pick the note', text: 'From the browser or from the file.', color: 6 },
                    { title: 'A new address', text: 'Better a **new, empty** wallet.', color: 6 },
                    { title: 'How to send', text: '**Through a relayer** — no wallet needed.', color: 6 },
                    { title: 'The proof', text: 'A couple of seconds on the device.', color: 6 },
                    { title: 'Done', text: 'Through a relayer you get **0.95 Gram**.', color: 6 },
                ],
            },
        ],
        cards: [
            {
                icon: '🚚',
                title: 'Through a relayer',
                text: [
                    'The relayer sends the withdrawal **at its own cost** and takes a fee from the amount.',
                    'It cannot change the recipient: the recipient is bound into the proof.',
                ],
                color: 5,
            },
            {
                icon: '👛',
                title: 'With your own wallet',
                text: [
                    'You get **1 Gram**; the wallet pays ≈ 0.04 to send.',
                    'But your wallet shows on chain — **worse for privacy**.',
                ],
                color: 2,
            },
            {
                icon: '🧹',
                title: 'After the withdrawal',
                text: [
                    'The note is **deleted from the browser** by itself: a kept note links the deposit and the withdrawal.',
                ],
                color: 4,
            },
        ],
    },
    {
        title: 'Why nobody can tell who paid whom',
        lead: 'The chain shows who deposited and which addresses received. It does not show who sent to which.',
        diagrams: [
            {
                kind: 'mix',
                left: [
                    { icon: '👩', title: 'Anna', text: 'deposits 1 Gram', color: 3 },
                    { icon: '👨', title: 'Boris', text: 'deposits 1 Gram', color: 3 },
                    { icon: '🧑', title: 'Vika', text: 'deposits 1 Gram', color: 3 },
                    { icon: '👴', title: 'Gosha', text: 'deposits 1 Gram', color: 3 },
                ],
                center: { icon: '🏦', title: 'Pool of 1 Gram', text: '4 identical coins', color: 3 },
                right: [
                    { icon: '📬', title: 'Address A', text: 'got 0.95', color: 6 },
                    { icon: '📬', title: 'Address B', text: 'got 0.95', color: 6 },
                    { icon: '📬', title: 'Address C', text: 'got 0.95', color: 6 },
                    { icon: '📬', title: 'Address D', text: 'got 0.95', color: 6 },
                ],
                hidden: 'who went where?',
            },
        ],
        cards: [
            {
                icon: '👥',
                title: 'The more people, the better',
                text: [
                    'Anna could have received at any of the 4 addresses.',
                    'With 1000 people in the pool — at any of 1000.',
                ],
                color: 3,
            },
        ],
    },
    {
        title: 'Rules',
        lead: 'The safe path from deposit to withdrawal.',
        diagrams: [
            {
                kind: 'flow',
                numbered: true,
                steps: [
                    { title: 'Deposit', text: 'From any wallet.', color: 4 },
                    { icon: '⏳', title: 'Wait', text: 'A day or more.', color: 3 },
                    { icon: '🧅', title: 'Tor / VPN', text: 'So your IP is not seen.', color: 5 },
                    { icon: '🚚', title: 'Relayer', text: 'Your wallet takes no part.', color: 6 },
                    { icon: '📬', title: 'A new address', text: 'Not linked to the deposit.', color: 4 },
                ],
            },
        ],
        cards: [
            {
                icon: '⏳',
                title: 'Do not rush',
                text: ['Deposit and withdraw at once → easy to link by time.'],
                color: 1,
            },
            {
                icon: '🆕',
                title: 'A new address',
                text: ['Do not withdraw to the deposit wallet or anything linked to it.'],
                color: 1,
            },
            {
                icon: '👥',
                title: 'More people',
                text: ['3 deposits in the pool — a 1 in 3 guess finds you.'],
                color: 1,
            },
            {
                icon: '💰',
                title: 'Ordinary amounts',
                text: ['An odd amount next to the deposit also helps link you.'],
                color: 1,
            },
            { icon: '🧅', title: 'Tor / VPN', text: ['Services see your IP. For full privacy, use Tor.'], color: 1 },
        ],
    },
    {
        title: 'Who sees what',
        lead: 'Each party sees only part of the picture. Nobody sees all of it.',
        diagrams: [
            {
                kind: 'fan',
                from: { icon: '🙂', title: 'You', text: 'Deposit and withdraw.', color: 4 },
                to: [
                    {
                        icon: '⛓',
                        title: 'The chain',
                        text: 'Sees the deposit and the withdrawal, but **not the link**.',
                        color: 6,
                    },
                    {
                        icon: '🚚',
                        title: 'The relayer',
                        text: 'Sees your IP and the time, **not the note**.',
                        color: 5,
                    },
                    {
                        icon: '🗂',
                        title: 'History server',
                        text: 'Sees that you downloaded the **whole** list.',
                        color: 5,
                    },
                    { icon: '🔐', title: 'The note', text: 'Held **by you only**.', color: 1 },
                ],
                labels: ['deposit and withdrawal', 'IP and time', 'IP', 'only yours'],
                horizontal: true,
            },
        ],
        cards: [
            {
                icon: '👀',
                title: 'Who sees what',
                table: {
                    head: ['Who', 'Sees', 'Does not see'],
                    rows: [
                        [
                            'Everyone on chain',
                            'that you deposited and that address X received money',
                            'that it is the same person',
                        ],
                        ['The relayer', 'your IP and the time', 'your note and your deposit'],
                        ['History server', 'that you downloaded the list of all deposits', 'which one is yours'],
                        ['**Only you**', 'your note', '—'],
                    ],
                },
                color: 2,
            },
        ],
    },
    {
        title: 'Fees',
        lead: 'Where each part of the amount goes. The network fee is the same for every pool.',
        diagrams: [
            {
                kind: 'fan',
                title: 'A deposit into the 1 Gram pool',
                from: { icon: '👛', title: 'You send', text: '**1.2272 Gram**', color: 4 },
                to: [
                    { icon: '🏦', title: '1.0000 — into the pool', text: 'Yours by the note.', color: 3 },
                    { icon: '⛽', title: '≈ 0.14 — to the network', text: "For the pool's 5 steps.", color: 5 },
                    { icon: '🏠', title: '0.01 — storage', text: 'Only the first 100 deposits.', color: 5 },
                    { icon: '🔙', title: '≈ 0.07 — change', text: 'Comes straight back to you.', color: 4 },
                ],
            },
            {
                kind: 'fan',
                title: 'A withdrawal through a relayer',
                from: { icon: '🏦', title: 'From the pool', text: '**1 Gram**', color: 3 },
                to: [
                    { icon: '📬', title: '0.95 — to the recipient', text: 'To the new address.', color: 6 },
                    { icon: '🚚', title: '0.05 — to the relayer', text: 'For sending the withdrawal.', color: 5 },
                ],
            },
        ],
        cards: [
            {
                icon: '⛽',
                title: 'Network fee',
                text: ['The network charges for every action. This money goes to the **TON network**, not to us.'],
                color: 5,
            },
            {
                icon: '🔙',
                title: 'Why there is change',
                text: ['The pool takes **a margin** so a deposit never gets stuck, and returns the rest at once.'],
                color: 5,
            },
            {
                icon: '🏠',
                title: 'Storage 0.01',
                text: [
                    'Rent for data on the network. The first 100 deposits pay for ≈ 100 years; after that the 0.01 comes back.',
                ],
                color: 5,
            },
            {
                icon: '🚚',
                title: 'Relayer fee',
                text: ['0.3 % of the amount, at least 0.05. If the network gets dearer, it rises a little.'],
                color: 5,
            },
            {
                icon: '🎭',
                title: 'Everyone pays the same',
                text: [
                    'Different amounts would give people away. A wrong amount is **returned** (minus the network fee).',
                ],
                color: 5,
            },
            {
                icon: '🔐',
                title: 'Nobody keeps any of it',
                text: ['The pool **has no owner**. Money leaves only by a note.'],
                color: 5,
            },
        ],
    },
    {
        title: 'Example: 100 Gram',
        lead: 'The whole path for the 100 Gram pool, withdrawing through a relayer.',
        diagrams: [
            {
                kind: 'flow',
                numbered: true,
                steps: [
                    { title: 'You send', text: '**100.2272**', color: 4 },
                    { title: 'Change', text: '**≈ 0.0736** back', color: 4 },
                    { title: 'In the pool', text: '**100** by the note', color: 4 },
                    { title: 'Relayer', text: 'fee **0.3**', color: 4 },
                    { title: 'You receive', text: '**99.7 Gram**', color: 4 },
                ],
            },
        ],
        cards: [
            {
                icon: '🧮',
                title: 'Total for 100 Gram',
                table: {
                    head: ['', 'Through a relayer', 'With your own wallet'],
                    rows: [
                        ['Sent', '100.2272', '100.2272'],
                        ['Change', '− 0.0736', '− 0.0736'],
                        ['For the withdrawal', '0.3 from the amount', '≈ 0.04 from the wallet'],
                        ['Received', '**99.7**', '**100**'],
                        ['Cost', '**≈ 0.45**', '**≈ 0.19**, but your wallet shows'],
                    ],
                },
                color: 4,
            },
            {
                icon: '⚖️',
                title: 'All pools',
                table: {
                    head: ['Pool', 'Deposit', 'Relayer', 'Cost', '%'],
                    rows: [
                        ['1', '1.2272', '0.05', '≈ 0.20', '≈ 20 %'],
                        ['10', '10.2272', '0.05', '≈ 0.20', '≈ 2 %'],
                        ['50', '50.2272', '0.15', '≈ 0.30', '≈ 0.6 %'],
                        ['100', '100.2272', '0.30', '≈ 0.45', '≈ 0.45 %'],
                        ['1000', '1000.2272', '3.00', '≈ 3.15', '≈ 0.32 %'],
                    ],
                },
                color: 4,
            },
        ],
    },
    {
        title: 'Where the note lives',
        lead: 'The note never goes to our servers.',
        diagrams: [
            {
                kind: 'flow',
                steps: [
                    { icon: '🔐', title: 'In this browser', text: '**Encrypted**. The key cannot be read.', color: 4 },
                    { icon: '💾', title: 'The file', text: 'A copy that **will not disappear**.', color: 3 },
                    { icon: '🧹', title: 'After the withdrawal', text: 'The note is **deleted by itself**.', color: 6 },
                ],
                labels: ['backup copy', 'after the withdrawal'],
            },
        ],
        cards: [
            {
                icon: '⚠️',
                title: 'Whoever gets the device',
                text: [
                    'Can withdraw the stored notes and see which deposits are yours.',
                    'Delete notes you no longer need with the ✕ button on the Withdraw tab.',
                ],
                color: 1,
            },
            {
                icon: '💾',
                title: 'Without the file',
                text: ['Clearing site data, a private window or a new device = **losing the deposit**.'],
                color: 3,
            },
        ],
    },
];
