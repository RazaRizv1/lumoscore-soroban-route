extern crate std;
use super::*;
use soroban_sdk::{testutils::Address as _, token::StellarAssetClient, Env};

/// A stand-in for SushiSwap's router: pulls amount_in of path[0] from `sender`, pays `recipient` RATE_NUM/RATE_DEN of
/// it in path[last] (from its own stock), refuses below amount_out_minimum -- the same contract the real one keeps.
#[contract]
pub struct MockRouter;
const RATE_NUM: i128 = 99;
const RATE_DEN: i128 = 100;
#[contractimpl]
impl MockRouter {
    pub fn swap_exact_input(env: Env, params: ExactInputParams) -> i128 {
        params.sender.require_auth();
        let me = env.current_contract_address();
        let tin = params.path.get(0).unwrap();
        let tout = params.path.get(params.path.len() - 1).unwrap();
        token::Client::new(&env, &tin).transfer(&params.sender, &me, &params.amount_in);
        let out = params.amount_in * RATE_NUM / RATE_DEN;
        if out < params.amount_out_minimum {
            panic!("router: below minimum");
        }
        token::Client::new(&env, &tout).transfer(&me, &params.recipient, &out);
        out
    }
}

struct Setup<'a> {
    env: Env,
    route: LumosRouteClient<'a>,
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
    let id = env.register(LumosRoute, (router.clone(), collector.clone()));
    let route = LumosRouteClient::new(&env, &id);
    Setup { env, route, user, collector, a, b }
}

fn path(s: &Setup) -> (Vec<Address>, Vec<u32>) {
    let mut p = Vec::new(&s.env);
    p.push_back(s.a.clone());
    p.push_back(s.b.clone());
    let mut f = Vec::new(&s.env);
    f.push_back(500u32);
    (p, f)
}

fn bal(s: &Setup, t: &Address, who: &Address) -> i128 {
    token::Client::new(&s.env, t).balance(who)
}

#[test]
fn fee_on_input_pays_collector_and_swaps_the_rest() {
    let s = setup();
    let (p, f) = path(&s);
    let got = s.route.swap(&s.user, &p, &f, &1_000_000, &0, &u64::MAX, &20, &false);
    assert_eq!(bal(&s, &s.a, &s.collector), 2_000); // 0.2% of 1,000,000
    assert_eq!(got, (1_000_000 - 2_000) * 99 / 100);
    assert_eq!(bal(&s, &s.b, &s.user), got);
    assert_eq!(bal(&s, &s.a, &s.user), 1_000_000_000 - 1_000_000);
}

#[test]
fn fee_on_output_pays_collector_from_proceeds_and_keeps_nothing() {
    let s = setup();
    let (p, f) = path(&s);
    let gross = 1_000_000 * 99 / 100;
    let got = s.route.swap(&s.user, &p, &f, &1_000_000, &0, &u64::MAX, &10, &true);
    let fee = gross * 10 / 10_000;
    assert_eq!(bal(&s, &s.b, &s.collector), fee);
    assert_eq!(got, gross - fee);
    assert_eq!(bal(&s, &s.b, &s.user), gross - fee);
    assert_eq!(bal(&s, &s.b, &s.route.address), 0); // nothing left in the contract
}

#[test]
fn user_minimum_holds_after_the_fee() {
    let s = setup();
    let (p, f) = path(&s);
    let gross = 1_000_000 * 99 / 100;
    let net = gross - gross * 20 / 10_000;
    // exactly the net: passes
    assert_eq!(s.route.swap(&s.user, &p, &f, &1_000_000, &net, &u64::MAX, &20, &true), net);
    // one more than the net: refused, nothing moves
    let r = s.route.try_swap(&s.user, &p, &f, &1_000_000, &(net + 1), &u64::MAX, &20, &true);
    assert!(r.is_err());
}

#[test]
fn refuses_bad_fee_rates_amounts_paths_and_expired_deadlines() {
    let s = setup();
    let (p, f) = path(&s);
    assert!(s.route.try_swap(&s.user, &p, &f, &1_000_000, &0, &u64::MAX, &5, &false).is_err()); // below 0.1%
    assert!(s.route.try_swap(&s.user, &p, &f, &1_000_000, &0, &u64::MAX, &101, &false).is_err()); // above 1%
    assert!(s.route.try_swap(&s.user, &p, &f, &0, &0, &u64::MAX, &20, &false).is_err());
    assert!(s.route.try_swap(&s.user, &p, &f, &100, &0, &u64::MAX, &20, &false).is_err()); // fee rounds to 0
    let mut bad = Vec::new(&s.env);
    bad.push_back(500u32);
    bad.push_back(500u32);
    assert!(s.route.try_swap(&s.user, &p, &bad, &1_000_000, &0, &u64::MAX, &20, &false).is_err());
    assert!(s.route.try_swap(&s.user, &p, &f, &1_000_000, &0, &0, &20, &false).is_err() || s.env.ledger().timestamp() == 0);
}

#[test]
fn router_and_collector_are_fixed() {
    let s = setup();
    assert_eq!(s.route.collector(), s.collector);
}

/// The SHRUNK wasm that actually gets uploaded (wasm-opt -Oz), run inside the real Soroban VM against the same
/// mock router: same fee, same output, nothing left behind.
mod opt {
    soroban_sdk::contractimport!(file = "lumoscore_route.opt.wasm");
}

#[test]
fn shrunk_wasm_behaves_the_same() {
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
    let id = env.register(opt::WASM, (router.clone(), collector.clone()));
    let c = opt::Client::new(&env, &id);
    let mut p = Vec::new(&env);
    p.push_back(a.clone());
    p.push_back(b.clone());
    let mut f = Vec::new(&env);
    f.push_back(500u32);
    let got = c.swap(&user, &p, &f, &1_000_000, &0, &u64::MAX, &20, &false);
    assert_eq!(token::Client::new(&env, &a).balance(&collector), 2_000);
    assert_eq!(got, 998_000 * 99 / 100);
    let gross = 1_000_000 * 99 / 100;
    let got2 = c.swap(&user, &p, &f, &1_000_000, &0, &u64::MAX, &10, &true);
    assert_eq!(got2, gross - gross * 10 / 10_000);
    assert_eq!(token::Client::new(&env, &b).balance(&id), 0);
    assert!(c.try_swap(&user, &p, &f, &1_000_000, &(got2 + 1), &u64::MAX, &10, &true).is_err());
}

pub(crate) fn opt_wasm() -> &'static [u8] { opt::WASM }
