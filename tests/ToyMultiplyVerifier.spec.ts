// INSECURE toy pipeline test: fixed-seed setup in circuits/toy-multiply. Never reuse these keys.
//
// Path under test: arkworks proof (Rust) -> export-ton-verifier (Tolk) -> @ton/sandbox.
import { Blockchain, SandboxContract, TreasuryContract } from '@ton/sandbox';
import { toNano, Transaction } from '@ton/core';
import '@ton/test-utils';
import { Verifier } from '../wrappers/ToyMultiplyVerifier';
import { compileTolk, loadJson } from './helpers/compileTolk';

type ProofJson = { pi_a: string; pi_b: string; pi_c: string; public: string[] };

// BLS12-381 scalar field order r.
const BLS_R = 0x73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001n;

// Exit codes declared by the generated verifier (VerifierErrors).
const ERR_INVALID_INPUTS = 258;
const ERR_WRONG_PROOF = 260;
const ERR_NOT_ENOUGH_VALUE = 261;

function gasUsed(tx: Transaction): bigint {
    const d = tx.description;
    if (d.type !== 'generic' || d.computePhase.type !== 'vm') throw new Error('no vm compute phase');
    return d.computePhase.gasUsed;
}

describe('Toy a*b=c verifier (INSECURE setup)', () => {
    const fixture = loadJson<ProofJson>('circuits/toy-multiply/artifacts/proof.json');
    const proof = {
        pi_a: Buffer.from(fixture.pi_a, 'hex'),
        pi_b: Buffer.from(fixture.pi_b, 'hex'),
        pi_c: Buffer.from(fixture.pi_c, 'hex'),
        pubInputs: fixture.public.map(BigInt),
    };

    let blockchain: Blockchain;
    let sender: SandboxContract<TreasuryContract>;
    let verifier: SandboxContract<Verifier>;

    beforeAll(async () => {
        const { tolkVersion } = await compileTolk('contracts/toy_multiply_verifier.tolk');
        console.log(`Tolk compiler ${tolkVersion}`);
    });

    beforeEach(async () => {
        const { code } = await compileTolk('contracts/toy_multiply_verifier.tolk');
        blockchain = await Blockchain.create();
        sender = await blockchain.treasury('sender');
        verifier = blockchain.openContract(Verifier.createFromConfig({}, code));
        const deploy = await verifier.sendDeploy(sender.getSender(), toNano('0.05'));
        expect(deploy.transactions).toHaveTransaction({
            from: sender.address,
            to: verifier.address,
            deploy: true,
            success: true,
        });
    });

    it('fixture has the expected public input c = 33', () => {
        expect(proof.pubInputs).toEqual([33n]);
    });

    it('getter accepts the real proof', async () => {
        expect(await verifier.getVerify(proof)).toBe(true);
    });

    it('getter rejects the real proof with a different public input', async () => {
        expect(await verifier.getVerify({ ...proof, pubInputs: [34n] })).toBe(false);
    });

    it('internal message with the real proof succeeds', async () => {
        const res = await verifier.sendVerify(sender.getSender(), { ...proof, value: toNano('0.1') });
        expect(res.transactions).toHaveTransaction({ from: sender.address, to: verifier.address, success: true });
        const tx = res.transactions.find((t) => t.inMessage?.info.dest?.toString() === verifier.address.toString())!;
        console.log(`verify (1 public input) gasUsed = ${gasUsed(tx)}`);
    });

    it('internal message with a forged public input fails with WrongProof', async () => {
        const res = await verifier.sendVerify(sender.getSender(), { ...proof, pubInputs: [34n], value: toNano('0.1') });
        expect(res.transactions).toHaveTransaction({ to: verifier.address, success: false, exitCode: ERR_WRONG_PROOF });
    });

    it('swapped proof points (valid curve points, wrong proof) fail with WrongProof', async () => {
        const res = await verifier.sendVerify(sender.getSender(), {
            ...proof,
            pi_a: proof.pi_c,
            pi_c: proof.pi_a,
            value: toNano('0.1'),
        });
        expect(res.transactions).toHaveTransaction({ to: verifier.address, success: false, exitCode: ERR_WRONG_PROOF });
    });

    it('truncated pi_a fails with InvalidInputs', async () => {
        const res = await verifier.sendVerify(sender.getSender(), {
            ...proof,
            pi_a: proof.pi_a.subarray(0, 47),
            value: toNano('0.1'),
        });
        expect(res.transactions).toHaveTransaction({
            to: verifier.address,
            success: false,
            exitCode: ERR_INVALID_INPUTS,
        });
    });

    it('public input aliased by +r fails with InvalidInputs', async () => {
        const res = await verifier.sendVerify(sender.getSender(), {
            ...proof,
            pubInputs: [33n + BLS_R],
            value: toNano('0.1'),
        });
        expect(res.transactions).toHaveTransaction({
            to: verifier.address,
            success: false,
            exitCode: ERR_INVALID_INPUTS,
        });
    });

    it('too little value fails with NotEnoughValue', async () => {
        const res = await verifier.sendVerify(sender.getSender(), { ...proof, value: toNano('0.01') });
        expect(res.transactions).toHaveTransaction({
            to: verifier.address,
            success: false,
            exitCode: ERR_NOT_ENOUGH_VALUE,
        });
    });
});
