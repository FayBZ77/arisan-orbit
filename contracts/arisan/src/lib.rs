//! ArisanOrbit — rotating savings circles (arisan / ROSCA) escrowed on Stellar.
//!
//! A circle is a fixed group of members. Every round each member contributes
//! the same amount of a Stellar token (native XLM via its SAC, or any SEP-41
//! token) into this contract. Once everyone has paid, the whole pot is paid
//! out to that round's winner; the winner rotates through the member list, so
//! after `members.len()` rounds every member has received the pot exactly once.
//!
//! Safety properties:
//! - Contributions are escrowed by the contract, never held by the organizer.
//! - A member can contribute at most once per round; only listed members can pay.
//! - Payout is permissionless but only possible when the round is fully funded,
//!   and it always goes to the predetermined rotating winner.
//! - If a round is not fully funded by its deadline, anyone can trigger a full
//!   refund of that round's contributions and the circle is cancelled — funds
//!   can never be stuck because one member disappeared.

#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token, Address, Env, Vec,
};

/// Maximum members per circle (keeps payout/refund loops bounded).
const MAX_MEMBERS: u32 = 50;
/// Round length bounds: 1 hour to 30 days (below TTL horizon).
const MIN_ROUND_SECS: u64 = 3_600;
const MAX_ROUND_SECS: u64 = 2_592_000;
/// ~30 days of ledgers (5s/ledger) — storage rent horizon extended on writes.
const TTL_EXTEND_TO: u32 = 518_400;
const TTL_THRESHOLD: u32 = 100_000;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    CircleNotFound = 1,
    InvalidContribution = 2,
    InvalidMemberCount = 3,
    DuplicateMember = 4,
    OrganizerNotMember = 5,
    InvalidRoundDuration = 6,
    NotMember = 7,
    AlreadyPaid = 8,
    RoundNotFullyFunded = 9,
    RoundFullyFunded = 10,
    DeadlineNotReached = 11,
    CircleNotActive = 12,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Status {
    Active,
    Completed,
    Cancelled,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Circle {
    pub organizer: Address,
    pub token: Address,
    /// Amount each member contributes per round (token base units).
    pub contribution: i128,
    pub members: Vec<Address>,
    /// Current round, 0-based. Winner of round `r` is `members[r]`.
    pub round: u32,
    /// Unix timestamp after which an under-funded round can be refunded.
    pub deadline: u64,
    pub round_secs: u64,
    pub status: Status,
}

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    NextId,
    Circle(u64),
    /// (circle_id, round, member) -> has contributed this round
    Paid(u64, u32, Address),
}

#[contractevent]
pub struct CircleCreated {
    #[topic]
    pub circle_id: u64,
    pub organizer: Address,
}

#[contractevent]
pub struct Contributed {
    #[topic]
    pub circle_id: u64,
    #[topic]
    pub round: u32,
    pub member: Address,
}

#[contractevent]
pub struct PaidOut {
    #[topic]
    pub circle_id: u64,
    pub winner: Address,
    pub pot: i128,
}

#[contractevent]
pub struct Refunded {
    #[topic]
    pub circle_id: u64,
    pub count: u32,
}

#[contract]
pub struct ArisanContract;

#[contractimpl]
impl ArisanContract {
    /// Create a new circle. The organizer must be one of the members.
    /// Returns the new circle id.
    pub fn create_circle(
        env: Env,
        organizer: Address,
        token: Address,
        contribution: i128,
        members: Vec<Address>,
        round_secs: u64,
    ) -> Result<u64, Error> {
        organizer.require_auth();
        if contribution <= 0 || contribution > i128::MAX / members.len() as i128 {
            return Err(Error::InvalidContribution);
        }
        let n = members.len();
        if n < 2 || n > MAX_MEMBERS {
            return Err(Error::InvalidMemberCount);
        }
        if !(MIN_ROUND_SECS..=MAX_ROUND_SECS).contains(&round_secs) {
            return Err(Error::InvalidRoundDuration);
        }
        let mut organizer_is_member = false;
        for i in 0..n {
            if members.get(i).unwrap() == organizer {
                organizer_is_member = true;
            }
            for j in (i + 1)..n {
                if members.get(i).unwrap() == members.get(j).unwrap() {
                    return Err(Error::DuplicateMember);
                }
            }
        }
        if !organizer_is_member {
            return Err(Error::OrganizerNotMember);
        }

        let id: u64 = env.storage().instance().get(&DataKey::NextId).unwrap_or(0);
        let circle = Circle {
            organizer: organizer.clone(),
            token,
            contribution,
            members,
            round: 0,
            deadline: env.ledger().timestamp().checked_add(round_secs).ok_or(Error::InvalidRoundDuration)?,
            round_secs,
            status: Status::Active,
        };
        env.storage()
            .persistent()
            .set(&DataKey::Circle(id), &circle);
        env.storage()
            .persistent()
            .extend_ttl(&DataKey::Circle(id), TTL_THRESHOLD, TTL_EXTEND_TO);
        env.storage().instance().set(&DataKey::NextId, &(id + 1));
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);

        CircleCreated {
            circle_id: id,
            organizer,
        }
        .publish(&env);
        Ok(id)
    }

    /// Contribute this round's share. Caller must be a listed member and
    /// authorizes the token transfer into escrow.
    pub fn contribute(env: Env, circle_id: u64, member: Address) -> Result<(), Error> {
        member.require_auth();
        let circle = Self::load(&env, circle_id)?;
        if circle.status != Status::Active {
            return Err(Error::CircleNotActive);
        }
        if !circle.members.contains(&member) {
            return Err(Error::NotMember);
        }
        if env.ledger().timestamp() > circle.deadline {
            return Err(Error::DeadlineNotReached);
        }
        let paid_key = DataKey::Paid(circle_id, circle.round, member.clone());
        if env.storage().persistent().has(&paid_key) {
            return Err(Error::AlreadyPaid);
        }
        // Effects before interaction (reentrant-token safety); a trapping
        // transfer rolls the whole tx back, including this flag.
        env.storage().persistent().set(&paid_key, &true);
        env.storage().persistent().extend_ttl(
            &DataKey::Circle(circle_id), TTL_THRESHOLD, TTL_EXTEND_TO);
        env.storage().instance().extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);

        token::Client::new(&env, &circle.token).transfer(
            &member,
            &env.current_contract_address(),
            &circle.contribution,
        );
        env.storage()
            .persistent()
            .extend_ttl(&paid_key, TTL_THRESHOLD, TTL_EXTEND_TO);
        Contributed {
            circle_id,
            round: circle.round,
            member,
        }
        .publish(&env);
        Ok(())
    }

    /// Pay the full pot to this round's rotating winner. Permissionless:
    /// anyone may trigger it once every member has contributed.
    /// Returns the winner address.
    pub fn payout(env: Env, circle_id: u64) -> Result<Address, Error> {
        let mut circle = Self::load(&env, circle_id)?;
        if circle.status != Status::Active {
            return Err(Error::CircleNotActive);
        }
        if Self::paid_count_internal(&env, circle_id, &circle) != circle.members.len() {
            return Err(Error::RoundNotFullyFunded);
        }
        let winner = circle.members.get(circle.round).unwrap();
        let pot = circle.contribution * circle.members.len() as i128;

        // Effects before interaction: advance state first.
        circle.round += 1;
        if circle.round >= circle.members.len() {
            circle.status = Status::Completed;
        } else {
            circle.deadline = env.ledger().timestamp().saturating_add(circle.round_secs);
        }
        Self::save(&env, circle_id, &circle);

        token::Client::new(&env, &circle.token).transfer(
            &env.current_contract_address(),
            &winner,
            &pot,
        );
        PaidOut {
            circle_id,
            winner: winner.clone(),
            pot,
        }
        .publish(&env);
        Ok(winner)
    }

    /// Refund every contribution of the current round and cancel the circle.
    /// Only possible after the round deadline when the round is under-funded,
    /// so a vanished member can never lock everyone else's money.
    /// Returns how many members were refunded.
    pub fn refund_expired(env: Env, circle_id: u64) -> Result<u32, Error> {
        let mut circle = Self::load(&env, circle_id)?;
        if circle.status != Status::Active {
            return Err(Error::CircleNotActive);
        }
        if env.ledger().timestamp() <= circle.deadline {
            return Err(Error::DeadlineNotReached);
        }
        if Self::paid_count_internal(&env, circle_id, &circle) == circle.members.len() {
            // Fully funded rounds must pay out, not refund.
            return Err(Error::RoundFullyFunded);
        }

        circle.status = Status::Cancelled;
        Self::save(&env, circle_id, &circle);

        let client = token::Client::new(&env, &circle.token);
        let mut refunded = 0u32;
        for member in circle.members.iter() {
            let paid_key = DataKey::Paid(circle_id, circle.round, member.clone());
            if env.storage().persistent().has(&paid_key) {
                client.transfer(
                    &env.current_contract_address(),
                    &member,
                    &circle.contribution,
                );
                refunded += 1;
            }
        }
        Refunded {
            circle_id,
            count: refunded,
        }
        .publish(&env);
        Ok(refunded)
    }

    // ---- views ----

    pub fn get_circle(env: Env, circle_id: u64) -> Result<Circle, Error> {
        Self::load(&env, circle_id)
    }

    pub fn circle_count(env: Env) -> u64 {
        env.storage().instance().get(&DataKey::NextId).unwrap_or(0)
    }

    pub fn has_paid(env: Env, circle_id: u64, member: Address) -> Result<bool, Error> {
        let circle = Self::load(&env, circle_id)?;
        Ok(env
            .storage()
            .persistent()
            .has(&DataKey::Paid(circle_id, circle.round, member)))
    }

    pub fn paid_count(env: Env, circle_id: u64) -> Result<u32, Error> {
        let circle = Self::load(&env, circle_id)?;
        Ok(Self::paid_count_internal(&env, circle_id, &circle))
    }

    /// Winner of the current round, or None once the circle is finished.
    pub fn current_winner(env: Env, circle_id: u64) -> Result<Option<Address>, Error> {
        let circle = Self::load(&env, circle_id)?;
        if circle.status != Status::Active {
            return Ok(None);
        }
        Ok(circle.members.get(circle.round))
    }

    // ---- internal ----

    fn load(env: &Env, circle_id: u64) -> Result<Circle, Error> {
        env.storage()
            .persistent()
            .get(&DataKey::Circle(circle_id))
            .ok_or(Error::CircleNotFound)
    }

    fn save(env: &Env, circle_id: u64, circle: &Circle) {
        env.storage()
            .persistent()
            .set(&DataKey::Circle(circle_id), circle);
        env.storage().persistent().extend_ttl(
            &DataKey::Circle(circle_id),
            TTL_THRESHOLD,
            TTL_EXTEND_TO,
        );
    }

    fn paid_count_internal(env: &Env, circle_id: u64, circle: &Circle) -> u32 {
        let mut count = 0u32;
        for member in circle.members.iter() {
            if env
                .storage()
                .persistent()
                .has(&DataKey::Paid(circle_id, circle.round, member))
            {
                count += 1;
            }
        }
        count
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use soroban_sdk::{testutils::Address as _, testutils::Ledger as _, vec, Address, Env};

    struct Setup {
        env: Env,
        client: ArisanContractClient<'static>,
        token: Address,
        members: Vec<Address>,
    }

    fn setup(n_members: u32, balance: i128) -> Setup {
        let env = Env::default();
        env.mock_all_auths();
        let contract_id = env.register(ArisanContract, ());
        let client = ArisanContractClient::new(&env, &contract_id);

        let token_admin = Address::generate(&env);
        let sac = env.register_stellar_asset_contract_v2(token_admin);
        let token = sac.address();
        let asset = token::StellarAssetClient::new(&env, &token);

        let mut members = Vec::new(&env);
        for _ in 0..n_members {
            let m = Address::generate(&env);
            asset.mint(&m, &balance);
            members.push_back(m);
        }
        Setup {
            env,
            client,
            token,
            members,
        }
    }

    fn balance(s: &Setup, who: &Address) -> i128 {
        token::Client::new(&s.env, &s.token).balance(who)
    }

    #[test]
    fn full_rotation_pays_everyone_once() {
        let s = setup(3, 1_000);
        let id = s.client.create_circle(
            &s.members.get(0).unwrap(),
            &s.token,
            &100,
            &s.members,
            &86_400,
        );
        assert_eq!(id, 0);
        assert_eq!(s.client.circle_count(), 1);

        for round in 0..3u32 {
            assert_eq!(
                s.client.current_winner(&id),
                Some(s.members.get(round).unwrap())
            );
            for m in s.members.iter() {
                s.client.contribute(&id, &m);
            }
            assert_eq!(s.client.paid_count(&id), 3);
            let winner = s.client.payout(&id);
            assert_eq!(winner, s.members.get(round).unwrap());
        }

        let circle = s.client.get_circle(&id);
        assert_eq!(circle.status, Status::Completed);
        assert_eq!(s.client.current_winner(&id), None);
        // Everyone paid 300 total and received 300 once: back to start.
        for m in s.members.iter() {
            assert_eq!(balance(&s, &m), 1_000);
        }
    }

    #[test]
    fn rejects_double_pay_non_member_and_early_payout() {
        let s = setup(2, 1_000);
        let id = s.client.create_circle(
            &s.members.get(0).unwrap(),
            &s.token,
            &100,
            &s.members,
            &86_400,
        );
        let m0 = s.members.get(0).unwrap();
        s.client.contribute(&id, &m0);
        assert!(s.client.has_paid(&id, &m0));

        assert_eq!(
            s.client.try_contribute(&id, &m0),
            Err(Ok(Error::AlreadyPaid))
        );
        let outsider = Address::generate(&s.env);
        assert_eq!(
            s.client.try_contribute(&id, &outsider),
            Err(Ok(Error::NotMember))
        );
        assert_eq!(
            s.client.try_payout(&id),
            Err(Ok(Error::RoundNotFullyFunded))
        );
        assert_eq!(s.client.try_get_circle(&99), Err(Ok(Error::CircleNotFound)));
    }

    #[test]
    fn expired_underfunded_round_refunds_everyone() {
        let s = setup(3, 1_000);
        let id = s.client.create_circle(
            &s.members.get(0).unwrap(),
            &s.token,
            &100,
            &s.members,
            &3_600,
        );
        s.client.contribute(&id, &s.members.get(0).unwrap());
        s.client.contribute(&id, &s.members.get(1).unwrap());
        // member 2 never pays
        assert_eq!(
            s.client.try_refund_expired(&id),
            Err(Ok(Error::DeadlineNotReached))
        );

        s.env.ledger().with_mut(|l| l.timestamp += 3_601);
        let refunded = s.client.refund_expired(&id);
        assert_eq!(refunded, 2);
        assert_eq!(s.client.get_circle(&id).status, Status::Cancelled);
        for m in s.members.iter() {
            assert_eq!(balance(&s, &m), 1_000);
        }
        // Cancelled circle rejects further actions.
        assert_eq!(
            s.client.try_contribute(&id, &s.members.get(2).unwrap()),
            Err(Ok(Error::CircleNotActive))
        );
    }

    #[test]
    fn fully_funded_round_cannot_be_refunded() {
        let s = setup(2, 1_000);
        let id = s.client.create_circle(
            &s.members.get(0).unwrap(),
            &s.token,
            &100,
            &s.members,
            &3_600,
        );
        for m in s.members.iter() {
            s.client.contribute(&id, &m);
        }
        s.env.ledger().with_mut(|l| l.timestamp += 7_200);
        assert_eq!(
            s.client.try_refund_expired(&id),
            Err(Ok(Error::RoundFullyFunded))
        );
        // Payout still works after the deadline.
        assert_eq!(s.client.payout(&id), s.members.get(0).unwrap());
    }

    #[test]
    fn contribute_after_deadline_rejected() {
        let s = setup(2, 1_000);
        let id = s.client.create_circle(
            &s.members.get(0).unwrap(), &s.token, &100, &s.members, &3_600);
        s.env.ledger().with_mut(|l| l.timestamp += 3_601);
        assert_eq!(
            s.client.try_contribute(&id, &s.members.get(0).unwrap()),
            Err(Ok(Error::DeadlineNotReached)));
    }

    #[test]
    fn create_validation() {
        let s = setup(2, 1_000);
        let m0 = s.members.get(0).unwrap();
        let m1 = s.members.get(1).unwrap();

        assert_eq!(
            s.client
                .try_create_circle(&m0, &s.token, &0, &s.members, &3_600),
            Err(Ok(Error::InvalidContribution))
        );
        assert_eq!(
            s.client
                .try_create_circle(&m0, &s.token, &100, &vec![&s.env, m0.clone()], &3_600),
            Err(Ok(Error::InvalidMemberCount))
        );
        assert_eq!(
            s.client.try_create_circle(
                &m0,
                &s.token,
                &100,
                &vec![&s.env, m0.clone(), m0.clone()],
                &3_600
            ),
            Err(Ok(Error::DuplicateMember))
        );
        let outsider = Address::generate(&s.env);
        assert_eq!(
            s.client
                .try_create_circle(&outsider, &s.token, &100, &s.members, &3_600),
            Err(Ok(Error::OrganizerNotMember))
        );
        assert_eq!(
            s.client
                .try_create_circle(&m0, &s.token, &100, &vec![&s.env, m0.clone(), m1], &0),
            Err(Ok(Error::InvalidRoundDuration))
        );
    }
}
