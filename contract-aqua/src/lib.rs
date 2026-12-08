//! LumosCore Aquarius route (2026-12-08, RAZA "Yes, build it": USDGLO and TESOURO, whose real liquidity is in Aquarius pools).
//!
//! The same promise as the SushiSwap route (contract CBX6KRT7...): one transaction, one signature, and the LumosCore platform
//! fee is paid in the SAME invocation as the swap, so a swap can never go through without its fee.
//!
//! The swap itself is Aquarius's own router, `swap_chained` (router CBQDHNBF...): a chain of pools, each hop
//! (the pool's sorted token pair, the pool index, the token that comes out). Aquarius always pays the result to the `user` it is
//! given, so the fee is taken on the side the fee collector can receive (XLM or USDC):
//!   fee_on_output = false : fee off the INPUT, user -> collector, then the rest is swapped (buying with XLM/USDC)
//!   fee_on_output = true  : the whole input is swapped, the output lands with the user, and this call then moves the fee
//!                           from the user's output to the collector (selling into XLM/USDC). The user's one signature covers
//!                           both transfers, and the minimum the user asked for is checked AFTER the fee.
//!
//! Nothing here can be changed after deploy: router and collector are fixed in the constructor, there is no admin, no upgrade,
//! and the contract never holds a token.
#![no_std]

use soroban_sdk::{
    contract, contractclient, contracterror, contractimpl, contracttype, panic_with_error, symbol_short, token, Address,
    BytesN, Env, Vec,
};

#[contractclient(name = "AquaRouterClient")]
pub trait AquaRouter {
    fn swap_chained(
        env: Env,
        user: Address,
        swaps_chain: Vec<(Vec<Address>, BytesN<32>, Address)>,
        token_in: Address,
        in_amount: u128,
        out_min: u128,
    ) -> u128;
}

#[contracttype]
#[derive(Clone)]
enum Key {
    Router,
    Collector,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    BadAmount = 1,
    BadPath = 2,
    BadFeeRate = 3,
    FeeTooSmall = 4,
    BelowMinimum = 5,
    Expired = 6,
}

/// Platform fee bounds in basis points: 0.1% (LUMOS holders) to 1%. LumosCore charges 0.2% / 0.1%.
const MIN_FEE_BPS: u32 = 10;
const MAX_FEE_BPS: u32 = 100;

#[contract]
pub struct LumosAquaRoute;

#[contractimpl]
impl LumosAquaRoute {
    pub fn __constructor(env: Env, router: Address, collector: Address) {
        env.storage().instance().set(&Key::Router, &router);
        env.storage().instance().set(&Key::Collector, &collector);
    }

    pub fn router(env: Env) -> Address {
        env.storage().instance().get(&Key::Router).unwrap()
    }

    pub fn collector(env: Env) -> Address {
        env.storage().instance().get(&Key::Collector).unwrap()
    }

    /// Swap `amount_in` of `token_in` along `hops` through Aquarius, paying the LumosCore fee in the same call.
    /// `min_out` is what the USER must end up with (after the fee when it is taken from the output).
    /// Returns the amount the user received.
    pub fn swap(
        env: Env,
        user: Address,
        hops: Vec<(Vec<Address>, BytesN<32>, Address)>,
        token_in: Address,
        amount_in: i128,
        min_out: i128,
        deadline: u64,
        fee_bps: u32,
        fee_on_output: bool,
    ) -> i128 {
        user.require_auth();
        if amount_in <= 0 || min_out < 0 {
            panic_with_error!(&env, Error::BadAmount);
        }
        if hops.len() < 1 || hops.len() > 4 {
            panic_with_error!(&env, Error::BadPath);
        }
        if fee_bps < MIN_FEE_BPS || fee_bps > MAX_FEE_BPS {
            panic_with_error!(&env, Error::BadFeeRate);
        }
        if env.ledger().timestamp() > deadline {
            panic_with_error!(&env, Error::Expired);
        }
        let router = AquaRouterClient::new(&env, &Self::router(env.clone()));
        let collector = Self::collector(env.clone());
        let token_out = hops.get(hops.len() - 1).unwrap().2;
        if token_out == token_in {
            panic_with_error!(&env, Error::BadPath);
        }

        let (fee, received) = if !fee_on_output {
            // Fee off the input, straight from the user to the collector; the rest is swapped for the user.
            let fee = amount_in * fee_bps as i128 / 10_000;
            if fee <= 0 {
                panic_with_error!(&env, Error::FeeTooSmall);
            }
            token::Client::new(&env, &token_in).transfer(&user, &collector, &fee);
            let out = router.swap_chained(&user, &hops, &token_in, &((amount_in - fee) as u128), &(min_out as u128)) as i128;
            if out < min_out {
                panic_with_error!(&env, Error::BelowMinimum);
            }
            (fee, out)
        } else {
            // Whole input swapped; the output lands with the user; the fee then moves from that output to the collector.
            // The floor handed to the router is the user's minimum grossed up for the fee, and it is checked again after.
            let gross_min = if min_out == 0 { 0 } else { min_out * 10_000 / (10_000 - fee_bps as i128) };
            let out = router.swap_chained(&user, &hops, &token_in, &(amount_in as u128), &(gross_min as u128)) as i128;
            let fee = out * fee_bps as i128 / 10_000;
            if fee <= 0 {
                panic_with_error!(&env, Error::FeeTooSmall);
            }
            let net = out - fee;
            if net < min_out {
                panic_with_error!(&env, Error::BelowMinimum);
            }
            token::Client::new(&env, &token_out).transfer(&user, &collector, &fee);
            (fee, net)
        };

        // lx_swap: who, (amount_in, fee, received, fee_on_output) -- the same event the SushiSwap route emits.
        env.events().publish(
            (symbol_short!("lx_swap"), user, token_in, token_out),
            (amount_in, fee, received, fee_on_output),
        );
        received
    }
}

#[cfg(test)]
mod test;
#[cfg(test)]
mod test_mainnet;
