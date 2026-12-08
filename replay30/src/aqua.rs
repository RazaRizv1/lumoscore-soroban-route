//! Replays REAL swaps against a copy of mainnet state (fixtures/mainnet.txt, made by research/snap-aqua.js from the footprints
//! of real Aquarius swap_chained simulations): the real router, the real XLM/USDC, USDGLO/USDC and USDC/TESOURO pools, the
//! real token contracts, real holders' trustlines and LumosCore's real fee collector.
extern crate std;
use soroban_sdk::{token, Address, Vec};
mod opt { soroban_sdk::contractimport!(file = "../contract-aqua/lumoscore_aqua_route.opt.wasm"); }
use soroban_sdk::testutils::{Ledger as _, LedgerInfo};
use soroban_sdk::xdr::{LedgerEntry, LedgerKey, Limits, ReadXdr};
use soroban_sdk::{vec, BytesN, Env, String as SStr};
use std::boxed::Box;
use std::vec::Vec as SVec;

const ROUTER: &str = "CBQDHNBFBZYE4MKPWBSJOPIYLW4SFSXAXUTSXJN76GNKYVYPCKWC6QUK";
const XLM: &str = "CAS3J7GYLGXMF6TDJBBYYSE3HQ6BBSMLNUQ34T6TZMYMW2EVH34XOWMA";
const USDC: &str = "CCW67TSZV3SSS2HXMBQ5JFGCKJNXKZM7UQUWUZPUTHXSTZLEO7SJMI75";
const USDGLO: &str = "CB226ZOEYXTBPD3QEGABTJYSKZVBP2PASEISLG3SBMTN5CE4QZUVZ3CE";
const TESOURO: &str = "CD6M4R2322BYCY2LNWM74PEBQAQ63SA3DUJLI3L4225U4ZVCLMSCBCIS";
const G: &str = "GAIN2HU2ITUZPLGNWSH7JXXROL7MYIWDYXCUQDMQVJXFBEBPETSZYHNF";   // a real USDGLO holder
const U: &str = "GAUUNG3AOJOEGHVKCT2RY6MJNSUXANY22R76Z742AXK4CKLXENYT2XW3";   // a real TESOURO holder
const COLLECTOR: &str = "GAMZFXIJD5E3PNRFCG6VPXCJNUOZAP5BY2P3MU3ZXXUSVM2UY5P6LJKD";
const P_XLM_USDC: &str = "24f9c991c44acf33fff5f44031c40385d235dc212d7379e824ba3db1c35371f3";
const P_USDGLO: &str = "89f53ae8d7a4975014593f28298a15235b0a3e052de630c7a936a1c6566d3205";
const P_TESOURO: &str = "9ac7a9cde23ac2ada11105eeaa42e43c2ea8332ca0aa8f41f58d7160274d718e";

fn unhex(s: &str) -> SVec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn mainnet_env() -> Env {
    let txt = include_str!("../../contract-aqua/fixtures/mainnet.txt");
    let mut lines = txt.lines();
    let hdr: SVec<u64> = lines.next().unwrap().split(' ').map(|x| x.parse().unwrap()).collect();
    let mut snap = soroban_ledger_snapshot::LedgerSnapshot::default();
    snap.protocol_version = 30;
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

fn idx(env: &Env, h: &str) -> BytesN<32> {
    let b = unhex(h);
    let mut a = [0u8; 32];
    a.copy_from_slice(&b);
    BytesN::from_array(env, &a)
}

/// one hop: the pool's pair in address order (what the router wants), the pool index, the token that comes out
fn hop(env: &Env, x: &str, y: &str, pool: &str, out: &str) -> (Vec<Address>, BytesN<32>, Address) {
    let (lo, hi) = if x < y { (x, y) } else { (y, x) };
    (vec![env, addr(env, lo), addr(env, hi)], idx(env, pool), addr(env, out))
}

fn run(use_wasm: bool) {
    let env = mainnet_env();
    let (router, coll) = (addr(&env, ROUTER), addr(&env, COLLECTOR));
    let (xlm, usdc, glo, tes) = (addr(&env, XLM), addr(&env, USDC), addr(&env, USDGLO), addr(&env, TESOURO));
    let (g, u) = (addr(&env, G), addr(&env, U));
    let id = if use_wasm {
        env.register(opt::WASM, (router.clone(), coll.clone()))
    } else {
        env.register(opt::WASM, (router.clone(), coll.clone()))
    };
    let c = opt::Client::new(&env, &id);
    let bal = |t: &Address, w: &Address| token::Client::new(&env, t).balance(w);
    let dl = env.ledger().timestamp() + 600;

    // BUY USDGLO with 100 XLM (XLM -> USDC -> USDGLO), fee 0.2% in XLM off the input.
    let h1 = vec![&env, hop(&env, XLM, USDC, P_XLM_USDC, USDC), hop(&env, USDGLO, USDC, P_USDGLO, USDGLO)];
    let (gx, gg, cx) = (bal(&xlm, &g), bal(&glo, &g), bal(&xlm, &coll));
    let got = c.swap(&g, &h1, &xlm, &1_000_000_000, &100_000_000, &dl, &20, &false);
    std::println!("BUY  100 XLM -> {} USDGLO", got as f64 / 1e7);
    assert_eq!(bal(&xlm, &coll) - cx, 2_000_000);   // 0.2 XLM
    assert_eq!(gx - bal(&xlm, &g), 1_000_000_000);
    assert_eq!(bal(&glo, &g) - gg, got);

    // SELL 10 USDGLO -> XLM, fee 0.1% in XLM off the output.
    let h2 = vec![&env, hop(&env, USDGLO, USDC, P_USDGLO, USDC), hop(&env, XLM, USDC, P_XLM_USDC, XLM)];
    let (gx, gg, cx) = (bal(&xlm, &g), bal(&glo, &g), bal(&xlm, &coll));
    let got = c.swap(&g, &h2, &glo, &100_000_000, &700_000_000, &dl, &10, &true);
    let fee = bal(&xlm, &coll) - cx;
    std::println!("SELL 10 USDGLO -> {} XLM, fee {} XLM", got as f64 / 1e7, fee as f64 / 1e7);
    assert_eq!(gg - bal(&glo, &g), 100_000_000);
    assert_eq!(bal(&xlm, &g) - gx, got);
    assert!(fee > 0 && fee == (got + fee) * 10 / 10_000);

    // SELL 10 USDGLO -> USDC, fee in USDC.
    let h3 = vec![&env, hop(&env, USDGLO, USDC, P_USDGLO, USDC)];
    let (gu, cu) = (bal(&usdc, &g), bal(&usdc, &coll));
    let got = c.swap(&g, &h3, &glo, &100_000_000, &99_000_000, &dl, &20, &true);
    std::println!("SELL 10 USDGLO -> {} USDC, fee {} USDC", got as f64 / 1e7, (bal(&usdc, &coll) - cu) as f64 / 1e7);
    assert_eq!(bal(&usdc, &g) - gu, got);

    // BUY TESOURO with 100 XLM, then SELL 40 TESOURO -> USDC.
    let h4 = vec![&env, hop(&env, XLM, USDC, P_XLM_USDC, USDC), hop(&env, USDC, TESOURO, P_TESOURO, TESOURO)];
    let ut = bal(&tes, &u);
    let got = c.swap(&u, &h4, &xlm, &1_000_000_000, &0, &dl, &20, &false);
    std::println!("BUY  100 XLM -> {} TESOURO", got as f64 / 1e7);
    assert_eq!(bal(&tes, &u) - ut, got);
    let h5 = vec![&env, hop(&env, USDC, TESOURO, P_TESOURO, USDC)];
    let (uu, cu) = (bal(&usdc, &u), bal(&usdc, &coll));
    let got = c.swap(&u, &h5, &tes, &400_000_000, &0, &dl, &20, &true);
    std::println!("SELL 40 TESOURO -> {} USDC, fee {} USDC", got as f64 / 1e7, (bal(&usdc, &coll) - cu) as f64 / 1e7);
    assert_eq!(bal(&usdc, &u) - uu, got);

    // A minimum the pool cannot meet: refused, nothing moves.
    let before = bal(&glo, &g);
    assert!(c.try_swap(&g, &h3, &glo, &100_000_000, &100_500_000, &dl, &20, &true).is_err());
    assert_eq!(bal(&glo, &g), before);
    // the contract never holds anything
    for t in [&xlm, &usdc, &glo, &tes] { assert_eq!(bal(t, &id), 0); }
}

#[test]
fn real_mainnet_pools_native() { run(false); }

#[test]
fn real_mainnet_pools_uploaded_wasm() { run(true); }
