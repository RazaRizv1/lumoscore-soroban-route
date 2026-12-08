extern crate std;
use super::*;
use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, vec, BytesN, Env};

/// A stand-in for Aquarius's router: pulls in_amount of token_in from `user`, pays `user` RATE_NUM/RATE_DEN of it in the last
/// hop's token (from its own stock), refuses below out_min -- the same contract the real one keeps.
#[contract]
pub struct MockRouter;
const RATE_NUM: i128 = 99;
const RATE_DEN: i128 = 100;
#[contractimpl]
impl MockRouter {
    pub fn swap_chained(
        env: Env,
        user: Address,
        swaps_chain: Vec<(Vec<Address>, BytesN<32>, Address)>,
        token_in: Address,
        in_amount: u128,
        out_min: u128,
    ) -> u128 {
        user.require_auth();
        let me = env.current_contract_address();
        let tout = swaps_chain.get(swaps_chain.len() - 1).unwrap().2;
        token::Client::new(&env, &token_in).transfer(&user, &me, &(in_amount as i128));
        let out = in_amount as i128 * RATE_NUM / RATE_DEN;
        if (out as u128) < out_min {
            panic!("router: below minimum");
        }
        token::Client::new(&env, &tout).transfer(&me, &user, &out);
        out as u128
    }
}

struct Setup<'a> {
    env: Env,
    route: LumosAquaRouteClient<'a>,
    user: Address,
    collector: Address,
    a: Address,
    b: Address,
}

fn setup<'a>() -> Setup<'a> {
    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let user = Address::generate(&env);
    let collector = Address::generate(&env);
    let a = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let b = env.register_stellar_asset_contract_v2(admin.clone()).address();
    let router = env.register(MockRouter, ());
    StellarAssetClient::new(&env, &a).mint(&user, &1_000_000_000);
    StellarAssetClient::new(&env, &b).mint(&router, &1_000_000_000);
    StellarAssetClient::new(&env, &b).mint(&user, &1_000_000_000);
    StellarAssetClient::new(&env, &a).mint(&router, &1_000_000_000);
    let id = env.register(LumosAquaRoute, (router.clone(), collector.clone()));
    let route = LumosAquaRouteClient::new(&env, &id);
    Setup { env, route, user, collector, a, b }
}

fn hops(s: &Setup, out: &Address) -> Vec<(Vec<Address>, BytesN<32>, Address)> {
    let pair = vec![&s.env, s.a.clone(), s.b.clone()];
    vec![&s.env, (pair, BytesN::from_array(&s.env, &[7u8; 32]), out.clone())]
}

fn bal(s: &Setup, t: &Address, who: &Address) -> i128 {
    token::Client::new(&s.env, t).balance(who)
}

#[test]
fn fee_on_input_pays_collector_and_swaps_the_rest() {
    let s = setup();
    let h = hops(&s, &s.b);
    let (a0, b0) = (bal(&s, &s.a, &s.user), bal(&s, &s.b, &s.user));
    let got = s.route.swap(&s.user, &h, &s.a, &1_000_000, &0, &u64::MAX, &20, &false);
    assert_eq!(bal(&s, &s.a, &s.collector), 2_000);
    assert_eq!(got, (1_000_000 - 2_000) * 99 / 100);
    assert_eq!(a0 - bal(&s, &s.a, &s.user), 1_000_000);
    assert_eq!(bal(&s, &s.b, &s.user) - b0, got);
}

#[test]
fn fee_on_output_comes_off_what_the_user_received() {
    let s = setup();
    let h = hops(&s, &s.b);
    let b0 = bal(&s, &s.b, &s.user);
    let gross = 1_000_000 * 99 / 100;
    let got = s.route.swap(&s.user, &h, &s.a, &1_000_000, &0, &u64::MAX, &10, &true);
    let fee = gross * 10 / 10_000;
    assert_eq!(bal(&s, &s.b, &s.collector), fee);
    assert_eq!(got, gross - fee);
    assert_eq!(bal(&s, &s.b, &s.user) - b0, gross - fee);
    assert_eq!(bal(&s, &s.a, &s.route.address), 0);
    assert_eq!(bal(&s, &s.b, &s.route.address), 0);
}

#[test]
fn user_minimum_holds_after_the_fee() {
    let s = setup();
    let h = hops(&s, &s.b);
    let gross = 1_000_000 * 99 / 100;
    let net = gross - gross * 20 / 10_000;
    assert_eq!(s.route.swap(&s.user, &h, &s.a, &1_000_000, &net, &u64::MAX, &20, &true), net);
    assert!(s.route.try_swap(&s.user, &h, &s.a, &1_000_000, &(net + 1), &u64::MAX, &20, &true).is_err());
    let net_in = (1_000_000 - 2_000) * 99 / 100;
    assert!(s.route.try_swap(&s.user, &h, &s.a, &1_000_000, &(net_in + 1), &u64::MAX, &20, &false).is_err());
}

#[test]
fn refuses_bad_fee_rates_amounts_paths_and_expired_deadlines() {
    let s = setup();
    let h = hops(&s, &s.b);
    assert!(s.route.try_swap(&s.user, &h, &s.a, &1_000_000, &0, &u64::MAX, &5, &false).is_err());
    assert!(s.route.try_swap(&s.user, &h, &s.a, &1_000_000, &0, &u64::MAX, &101, &false).is_err());
    assert!(s.route.try_swap(&s.user, &h, &s.a, &0, &0, &u64::MAX, &20, &false).is_err());
    assert!(s.route.try_swap(&s.user, &h, &s.a, &100, &0, &u64::MAX, &20, &false).is_err());
    let empty: Vec<(Vec<Address>, BytesN<32>, Address)> = Vec::new(&s.env);
    assert!(s.route.try_swap(&s.user, &empty, &s.a, &1_000_000, &0, &u64::MAX, &20, &false).is_err());
    let back = hops(&s, &s.a);   // ends in the token it starts with
    assert!(s.route.try_swap(&s.user, &back, &s.a, &1_000_000, &0, &u64::MAX, &20, &false).is_err());
}

#[test]
fn router_and_collector_are_fixed() {
    let s = setup();
    assert_eq!(s.route.collector(), s.collector);
}

/// The SHRUNK wasm that actually gets uploaded, run inside the real Soroban VM against the same mock router.
mod opt {
    soroban_sdk::contractimport!(file = "lumoscore_aqua_route.opt.wasm");
}
pub(crate) fn opt_wasm() -> &'static [u8] { opt::WASM }

#[test]
fn shrunk_wasm_behaves_the_same() {
    let s = setup();
    let router = s.route.router();
    let id = s.env.register(opt::WASM, (router, s.collector.clone()));
    let c = opt::Client::new(&s.env, &id);
    let h = hops(&s, &s.b);
    let got = c.swap(&s.user, &h, &s.a, &1_000_000, &0, &u64::MAX, &20, &false);
    assert_eq!(got, 998_000 * 99 / 100);
    let gross = 1_000_000 * 99 / 100;
    let got2 = c.swap(&s.user, &h, &s.a, &1_000_000, &0, &u64::MAX, &10, &true);
    assert_eq!(got2, gross - gross * 10 / 10_000);
    assert!(c.try_swap(&s.user, &h, &s.a, &1_000_000, &(got2 + 1), &u64::MAX, &10, &true).is_err());
}
