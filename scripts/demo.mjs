#!/usr/bin/env node
// ArisanOrbit end-to-end demo on Stellar TESTNET.
//
// Generates 3 throwaway accounts, funds them via Friendbot, uploads +
// deploys the contract WASM, then runs one full 3-member arisan circle in
// native XLM: 3 rounds x (3 contributions + 1 payout). Prints every tx
// hash and writes DEPLOYMENT.md. No real funds involved.
//
// Prereq: build the WASM first:  stellar contract build
//         (or: cargo build --target wasm32v1-none --release -p arisan)
// Usage:  npm install && npm run demo
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { createHash, randomBytes } from "node:crypto";
import * as StellarSdk from "@stellar/stellar-sdk";

const RPC_URL = process.env.STELLAR_RPC_URL ?? "https://soroban-testnet.stellar.org";
const PASSPHRASE = StellarSdk.Networks.TESTNET;
// Native XLM Stellar Asset Contract on testnet
const XLM_SAC = "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC";
const CONTRIBUTION = 10_000_000n; // 1 XLM in stroops
const WASM_PATH =
  process.env.WASM_PATH ?? "target/wasm32v1-none/release/arisan.wasm";

const server = new StellarSdk.rpc.Server(RPC_URL);
const hashes = [];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function friendbot(pub) {
  const res = await fetch(`https://friendbot.stellar.org/?addr=${pub}`);
  const j = await res.json();
  if (!j.successful) throw new Error(`friendbot failed for ${pub}: ${JSON.stringify(j)}`);
  return j.hash;
}

// Build, simulate/prepare, sign (tx + Soroban auth entries), submit, poll.
async function submit(signer, operation, label) {
  const account = await server.getAccount(signer.publicKey());
  const tx = new StellarSdk.TransactionBuilder(account, {
    fee: "1000000",
    networkPassphrase: PASSPHRASE,
  })
    .addOperation(operation)
    .setTimeout(120)
    .build();
  const prepared = await server.prepareTransaction(tx);

  // Sign any address-credential auth entries belonging to the signer
  // (e.g. the token transfer inside contribute()).
  const latest = await server.getLatestLedger();
  for (const op of prepared.operations) {
    if (op.auth) {
      for (let i = 0; i < op.auth.length; i++) {
        try {
          op.auth[i] = await StellarSdk.authorizeEntry(
            op.auth[i],
            signer,
            latest.sequence + 100,
            PASSPHRASE,
            signer.publicKey(),
          );
        } catch {
          // Entry belongs to another address (or source-account creds):
          // leave it untouched; simulation only emits entries we can sign
          // in this single-signer demo.
        }
      }
    }
  }
  prepared.sign(signer);

  const sent = await server.sendTransaction(prepared);
  if (sent.status === "ERROR") {
    throw new Error(`${label}: send failed ${JSON.stringify(sent.errorResult)}`);
  }
  let got = await server.getTransaction(sent.hash);
  while (got.status === "NOT_FOUND") {
    await sleep(1500);
    got = await server.getTransaction(sent.hash);
  }
  if (got.status !== "SUCCESS") {
    throw new Error(`${label}: tx ${sent.hash} status ${got.status}`);
  }
  const value = got.returnValue ? StellarSdk.scValToNative(got.returnValue) : null;
  console.log(`${label}: tx=${sent.hash} -> ${JSON.stringify(value, (_, v) => (typeof v === "bigint" ? v.toString() : v))}`);
  hashes.push({ label, hash: sent.hash });
  return value;
}

const invoke = (contractId, fn, args) =>
  StellarSdk.Operation.invokeContractFunction({
    contract: contractId,
    function: fn,
    args,
  });
const addr = (a) => new StellarSdk.Address(a).toScVal();
const u64 = (n) => StellarSdk.nativeToScVal(n, { type: "u64" });
const i128 = (n) => StellarSdk.nativeToScVal(n, { type: "i128" });

async function main() {
  const members = existsSync(".demo-keys.json")
    ? JSON.parse(readFileSync(".demo-keys.json", "utf8")).map((s) =>
        StellarSdk.Keypair.fromSecret(s),
      )
    : ["A", "B", "C"].map(() => StellarSdk.Keypair.random());
  console.log("members:", members.map((m) => m.publicKey()).join(", "));
  for (const m of members) {
    try {
      await server.getAccount(m.publicKey());
      console.log("funded already", m.publicKey());
    } catch {
      console.log("friendbot", m.publicKey(), await friendbot(m.publicKey()));
    }
  }
  // Throwaway testnet secrets, kept locally (gitignored) so the demo
  // accounts can be inspected/reused; they hold testnet XLM only.
  writeFileSync(
    ".demo-keys.json",
    JSON.stringify(members.map((m) => m.secret()), null, 2),
    { mode: 0o600 },
  );

  const wasm = readFileSync(WASM_PATH);
  console.log(`wasm: ${WASM_PATH} (${wasm.length} bytes)`);
  const deployer = members[0];
  await submit(
    deployer,
    StellarSdk.Operation.uploadContractWasm({ wasm }),
    "upload-wasm",
  );
  const wasmHash = createHash("sha256").update(wasm).digest();
  const contractId = await submit(
    deployer,
    StellarSdk.Operation.createCustomContract({
      address: new StellarSdk.Address(deployer.publicKey()),
      wasmHash,
      salt: randomBytes(32),
    }),
    "deploy",
  );
  console.log("CONTRACT_ID=" + contractId);

  const circleId = await submit(
    deployer,
    invoke(contractId, "create_circle", [
      addr(deployer.publicKey()),
      addr(XLM_SAC),
      i128(CONTRIBUTION),
      StellarSdk.nativeToScVal(members.map((m) => new StellarSdk.Address(m.publicKey()))),
      u64(86_400n),
    ]),
    "create_circle",
  );
  console.log("CIRCLE_ID=" + circleId);

  for (let round = 0; round < 3; round++) {
    for (const m of members) {
      await submit(
        m,
        invoke(contractId, "contribute", [u64(BigInt(circleId)), addr(m.publicKey())]),
        `round${round}-contribute-${m.publicKey().slice(0, 6)}`,
      );
    }
    const winner = await submit(
      deployer,
      invoke(contractId, "payout", [u64(BigInt(circleId))]),
      `round${round}-payout`,
    );
    console.log(`round ${round} winner=${winner} expected=${members[round].publicKey()}`);
    if (winner !== members[round].publicKey()) throw new Error("winner mismatch!");
  }

  const md = `# ArisanOrbit — testnet deployment

- Network: Stellar testnet
- Contract ID: \`${contractId}\`
- Circle ID: ${circleId} (3 members, 1 XLM/round, native XLM SAC \`${XLM_SAC}\`, status: Completed)
- Members: ${members.map((m) => `\`${m.publicKey()}\``).join(", ")}
- Explorer: https://stellar.expert/explorer/testnet/contract/${contractId}
- Reproduce: \`stellar contract build && npm install && npm run demo\`

## Transactions

${hashes.map((h) => `- ${h.label}: [\`${h.hash}\`](https://stellar.expert/explorer/testnet/tx/${h.hash})`).join("\n")}
`;
  writeFileSync("DEPLOYMENT.md", md);
  console.log("\nwrote DEPLOYMENT.md\nDONE contract=" + contractId + " circle=" + circleId);
}

main().catch((e) => {
  console.error(e);
  process.exit(1);
});
