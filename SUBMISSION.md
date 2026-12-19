# DoraHacks submission draft — Stellar Hacks: Full Orbit

Deadline: **29 Dec 2026, 20:00 UTC** · Submit at https://dorahacks.io/hackathon/stellar-hacks-full-orbit
Status: DRAFT — not submitted yet. Submit with Arief DoraHacks account (Fachri instruction 2026-12-20: pake arief aja).

---

## Project name

```
ArisanOrbit — rotating savings circles escrowed on Stellar
```

## One-liner / tagline

```
Arisan (ROSCA) without a custodian: contributions escrow in a Soroban contract, the pot pays out to a predetermined rotating winner, and an under-funded round refunds everyone.
```

## Description (paste-ready)

```
Arisan is how millions of people in Indonesia — and ROSCA groups across Africa, Latin America and Asia — already save together: a fixed group contributes the same amount every round, and each round one member takes the whole pot, rotating until everyone has had a turn. The weak point has always been trust: one organizer holds everyone's money, and one member who disappears mid-cycle can break the circle.

ArisanOrbit moves the pot into a Soroban smart contract on Stellar:

- No custodian. Contributions go straight into contract escrow, never to the organizer.
- Predetermined rotation. The winner of round r is members[r] — fixed at creation, visible to everyone, impossible to rig after the fact.
- Permissionless payout. Once a round is fully funded, anyone can trigger the payout; it can only go to that round's winner.
- No stuck funds. If a round isn't fully funded by its deadline, anyone can trigger a full refund of that round and cancel the circle. A vanished member can't lock everyone else's money.
- Any Stellar token. Native XLM via its SAC, or any SEP-41 token — e.g. a stablecoin circle for a group that wants dollar pots.

What's built and verified:
- Soroban contract (Rust, soroban-sdk 30) with typed errors, events, bounded member count (2–50), duplicate/organizer validation, and storage TTL extension.
- 6 unit tests passing: full 3-member rotation (everyone nets zero), double-pay / non-member / early-payout rejection, expired under-funded round refunds everyone, fully-funded round cannot be refunded, contribute-after-deadline rejection, creation validation.
- Live on Stellar testnet: contract CBZYJVQVMJ3PSYN6AQLT4DUV64EKF2IHWXW2VLZ5LYMEGDGJPTTAKMBG. Demo circle #0 ran all 3 rounds on-chain (3 members × 1 XLM): 9 contributions + 3 payouts, winners rotating A → B → C exactly as predetermined. All transaction hashes are listed in DEPLOYMENT.md in the repo.
- One-command reproduction: stellar contract build && npm install && npm run demo (creates Friendbot-funded throwaway accounts, deploys, runs a full circle, prints tx hashes). No real funds needed.
- Dependency-free static frontend showing the live testnet circle members and balances from Horizon.

Honest limitations: member order is the payout order (no bidding for early slots yet); an under-funded round refunds and cancels rather than continuing without the missing member; mainnet/stablecoin use would need audit and legal review for pooled savings products.

Why Stellar: near-zero fees make small weekly contributions viable, 5-second finality makes payout instant at the gathering, and Soroban escrow removes the single point of trust that breaks real-world arisan groups.
```

## Links to fill in the form

- GitHub repo: https://github.com/FayBZ77/arisan-orbit
- Contract ID (testnet): `CBZYJVQVMJ3PSYN6AQLT4DUV64EKF2IHWXW2VLZ5LYMEGDGJPTTAKMBG`
- Explorer: https://stellar.expert/explorer/testnet/contract/CBZYJVQVMJ3PSYN6AQLT4DUV64EKF2IHWXW2VLZ5LYMEGDGJPTTAKMBG
- Demo video: optional — not recorded yet (screen-record `npm run demo` + frontend if wanted)

## Checklist before submitting

- [x] Repo public, README renders, no secrets in history (`.demo-keys.json` gitignored)
- [ ] DoraHacks account (Arief) + register for the hackathon
- [ ] Paste description, add repo + contract links
- [ ] Optional: 60–90s demo video
- [ ] Submit before 29 Dec 2026 20:00 UTC
- [ ] If placed top 10: ID + selfie check (Didit) + W-8BEN within 14 days, prize in XLM
