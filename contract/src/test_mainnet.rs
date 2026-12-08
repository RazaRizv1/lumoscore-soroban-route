//! Replays REAL swaps against a copy of mainnet state (fixtures/mainnet.txt, captured by research/snap.js from the
//! footprint of a real SushiSwap USDC<->USDE simulation): the real router, the real USDE/USDC 0.05% pool, the real
//! USDC/USDE token contracts, a real holder's trustlines and LumosCore's real fee collector.
extern crate std;
use super::*;
use soroban_sdk::testutils::{Ledger as _, LedgerInfo};
use soroban_sdk::xdr::{LedgerEntry, LedgerKey, Limits, ReadXdr};
use soroban_sdk::{Env, String as SStr};
use std::boxed::Box;
use std::vec::Vec as SVec;

const ROUTER: &str = "CDMIM23WOUL5CZBKX3GOA3V5R5AMVIMTCP52KCDQORWELAPLJ27WZCHL";
const USDE: &str = "CCNOV6XVI2O5BSTA3232GIRUQULDEBV7IWGKM6QKI6II5OIIQTU24JJN";
const USDC: &str = "CCW67TSZV3SSS2HXMBQ5JFGCKJNXKZM7UQUWUZPUTHXSTZLEO7SJMI75";
const USER: &str = "GCH4BFTPPV5UMTUHEP5A3JGKRZCIISDR3ICOZ3HNZ2AOD6MQCGDMG2H3";
const COLLECTOR: &str = "GAMZFXIJD5E3PNRFCG6VPXCJNUOZAP5BY2P3MU3ZXXUSVM2UY5P6LJKD";

fn unhex(s: &str) -> SVec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn mainnet_env() -> Env {
    let txt = include_str!("../fixtures/mainnet.txt");
    let mut lines = txt.lines();
    let hdr: SVec<u64> = lines.next().unwrap().split(' ').map(|x| x.parse().unwrap()).collect();
    let mut snap = soroban_ledger_snapshot::LedgerSnapshot::default();
    snap.protocol_version = 23;
    snap.sequence_number = hdr[0] as u32;
    snap.timestamp = hdr[1];
    snap.base_reserve = 5_000_000;
    snap.min_persistent_entry_ttl = 120_960;
    snap.min_temp_entry_ttl = 17_280;
    snap.max_entry_ttl = 3_110_400;
    for l in lines {
        let p: SVec<&str> = l.split(' ').collect();
        if p.len() < 3 { continue; }
        let k = LedgerKey::from_xdr(unhex(p[0]), Limits::none()).unwrap();
        let e = LedgerEntry::from_xdr(unhex(p[1]), Limits::none()).unwrap();
        let ttl = if p[2] == "-" { None } else { Some(p[2].parse::<u32>().unwrap()) };
        snap.ledger_entries.push((Box::new(k), (Box::new(e), ttl)));
    }
    let env = Env::from_ledger_snapshot(snap);
    let li: LedgerInfo = env.ledger().get();
    env.ledger().set(li);
    env.mock_all_auths();
    env.cost_estimate().budget().reset_unlimited();
    env
}

fn addr(env: &Env, s: &str) -> Address { Address::from_string(&SStr::from_str(env, s)) }

fn run(use_wasm: bool) {
    let env = mainnet_env();
    let (router, usde, usdc, user, coll) =
        (addr(&env, ROUTER), addr(&env, USDE), addr(&env, USDC), addr(&env, USER), addr(&env, COLLECTOR));
    let id = if use_wasm {
        env.register(super::test::opt_wasm(), (router.clone(), coll.clone()))
    } else {
        env.register(LumosRoute, (router.clone(), coll.clone()))
    };
    let c = LumosRouteClient::new(&env, &id);
    let bal = |t: &Address, w: &Address| token::Client::new(&env, t).balance(w);
    let now = env.ledger().timestamp() + 600;
    let mut fees = soroban_sdk::Vec::new(&env);
    fees.push_back(500u32);

    // BUY: 10 USDC -> USDE, fee 0.2% off the input (USDC to the collector).
    let mut p = soroban_sdk::Vec::new(&env);
    p.push_back(usdc.clone());
    p.push_back(usde.clone());
    let (u0, e0, c0) = (bal(&usdc, &user), bal(&usde, &user), bal(&usdc, &coll));
    let got = c.swap(&user, &p, &fees, &100_000_000, &99_000_000, &now, &20, &false);
    std::println!("BUY 10 USDC -> {} USDE (direct router quote for 9.98 USDC would be ~9.975)", got as f64 / 1e7);
    assert_eq!(bal(&usdc, &coll) - c0, 200_000); // 0.02 USDC
    assert_eq!(u0 - bal(&usdc, &user), 100_000_000);
    assert_eq!(bal(&usde, &user) - e0, got);
    assert!(got > 99_000_000);

    // SELL: 10 USDE -> USDC, fee 0.1% off the output (USDC to the collector), nothing stays in the contract.
    let mut q = soroban_sdk::Vec::new(&env);
    q.push_back(usde.clone());
    q.push_back(usdc.clone());
    let (u1, c1) = (bal(&usdc, &user), bal(&usdc, &coll));
    let got2 = c.swap(&user, &q, &fees, &100_000_000, &99_000_000, &now, &10, &true);
    let fee2 = bal(&usdc, &coll) - c1;
    std::println!("SELL 10 USDE -> {} USDC to user, {} USDC fee", got2 as f64 / 1e7, fee2 as f64 / 1e7);
    assert_eq!(bal(&usdc, &user) - u1, got2);
    assert!(fee2 > 0 && fee2 == (got2 + fee2) * 10 / 10_000);
    assert_eq!(bal(&usdc, &id), 0);
    assert_eq!(bal(&usde, &id), 0);

    // A minimum the pool cannot meet: refused, balances untouched.
    let before = bal(&usdc, &user);
    assert!(c.try_swap(&user, &q, &fees, &100_000_000, &100_500_000, &now, &10, &true).is_err());
    assert_eq!(bal(&usdc, &user), before);
}

#[test]
fn real_mainnet_pool_native() { run(false); }

#[test]
fn real_mainnet_pool_uploaded_wasm() { run(true); }
