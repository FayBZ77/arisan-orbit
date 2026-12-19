# ArisanOrbit 🪐

**Rotating savings circles (arisan / ROSCA) escrowed on Stellar.**

Arisan is how millions of people in Indonesia — and ROSCA groups across
Africa, Latin America and Asia — already save together: a fixed group
contributes the same amount every round, and each round one member takes
the whole pot, rotating until everyone has had a turn. The weak point has
always been trust: one organizer holds everyone's money, and one member
who disappears mid-cycle can break the circle.

ArisanOrbit moves the pot into a Soroban smart contract:

- **No custodian.** Contributions go straight into contract escrow, never
  to the organizer.
- **Predetermined rotation.** The winner of round *r* is `members[r]` —
  fixed at creation, visible to everyone, impossible to rig after the fact.
- **Permissionless payout.** Once a round is fully funded, *anyone* can
  trigger the payout; it can only go to that round's winner.
- **No stuck funds.** If a round isn't fully funded by its deadline,
  anyone can trigger a full refund of that round and cancel the circle.
  A vanished member can't lock everyone else's money.
- **Any Stellar token.** Native XLM (via its SAC) or any SEP-41 token —
  e.g. a stablecoin circle for a savings group that wants dollar pots.

Built for **Stellar Hacks: Full Orbit** (Dec 2026).

## How it works

```
create_circle(organizer, token, contribution, members[], round_secs)
  └─ round 0: every member ──contribute()──▶ escrow ──payout()──▶ members[0]
  └─ round 1: every member ──contribute()──▶ escrow ──payout()──▶ members[1]
  └─ ... until every member has received the pot once → Completed
  └─ under-funded past deadline ──refund_expired()──▶ everyone refunded, Cancelled
```

Contract API (`contracts/arisan/src/lib.rs`):

| Function | Who | What |
|---|---|---|
| `create_circle(organizer, token, contribution, members, round_secs) -> u64` | organizer (must be a member) | Create a circle, 2–50 unique members |
| `contribute(circle_id, member)` | each member, once per round | Transfer this round's share into escrow |
| `payout(circle_id) -> Address` | anyone | Pay the pot to the rotating winner (round must be fully funded) |
| `refund_expired(circle_id) -> u32` | anyone | Refund an under-funded round after its deadline, cancel circle |
| `get_circle / paid_count / has_paid / current_winner / circle_count` | anyone | Views |

## Testnet deployment

<!-- DEPLOYMENT:START -->
- Contract: [`CBZYJVQVMJ3PSYN6AQLT4DUV64EKF2IHWXW2VLZ5LYMEGDGJPTTAKMBG`](https://stellar.expert/explorer/testnet/contract/CBZYJVQVMJ3PSYN6AQLT4DUV64EKF2IHWXW2VLZ5LYMEGDGJPTTAKMBG)
- Demo circle #0: 3 members × 1 XLM/round, 3 rounds, status **Completed** —
  every member received the 3 XLM pot exactly once.
- Full transaction list (deploy, create, 9 contributions, 3 payouts):
  see [`DEPLOYMENT.md`](DEPLOYMENT.md).
<!-- DEPLOYMENT:END -->

## How to run

Prerequisites: Rust stable, [`stellar` CLI](https://developers.stellar.org/docs/tools/cli)
v30+, `wasm32v1-none` target (`rustup target add wasm32v1-none`), Node ≥18 + npm.
Optional env vars: `STELLAR_RPC_URL` (default testnet RPC), `WASM_PATH`
(default `target/wasm32v1-none/release/arisan.wasm`). No secrets needed.

```bash
# 1. Unit tests (full rotation, double-pay, refund, validation)
cargo test

# 2. Build the contract WASM
stellar contract build

# 3. End-to-end on testnet: creates + funds 3 throwaway accounts,
#    deploys, runs a full 3-member circle in native XLM, prints tx hashes
npm install && npm run demo
```

The demo needs no real funds — testnet accounts are funded by Friendbot.
Throwaway testnet secrets are kept in `.demo-keys.json` (gitignored) so
re-runs reuse the same accounts; delete that file when done.

## Frontend

`frontend/index.html` is a static page (Stellar SDK loaded from CDN, no
backend, no build step): open it in a browser (or serve the folder) to see
the live testnet circle state read directly from Soroban RPC plus member
balances from Horizon.

## Honest limitations

- Member order = payout order; there is no bidding/auction for early slots
  (some arisan variants auction the pot — a natural v2).
- No late fees or partial-round continuation: an under-funded round
  refunds and cancels rather than carrying on without the missing member.
- The demo uses native XLM on testnet; mainnet/stablecoin use needs the
  usual audit + legal review for pooled savings products.
- Supported tokens: native XLM / honest SAC or SEP-41 tokens only.
  Fee-on-transfer, rebasing, pausable or blacklist tokens are NOT supported:
  a winner whose trustline is closed/frozen can block that round's payout
  (pull-payment claims are the planned v2 fix). Always verify the token
  address, member list and round length before contributing — members do
  not consent on-chain at creation, the organizer sets payout order, and
  an early winner can still default in later rounds (inherent ROSCA risk;
  refunds only cover the current round).

## License

MIT
