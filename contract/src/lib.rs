//! LumosCore Soroban route (2026-12-08, RAZA "Yes, start it").
//!
//! One transaction, one signature: the LumosCore platform fee is paid and the swap is made through SushiSwap's
//! Stellar router in the SAME invocation, so a swap can never go through without its fee (the reason Smart Swap
//! was switched off on 2026-09-04: the fee lived in a separate step that could be skipped).
//!
//! The fee is always taken on the side the fee collector can receive (XLM or USDC -- a classic account needs a
//! trustline for anything else, and the collector should not need one per Soroban token):
//!   fee_on_output = false : fee comes off the INPUT (buying with XLM/USDC)
//!   fee_on_output = true  : the swap pays this contract, which sends the fee to the collector and the rest to the
//!                           user (selling into XLM/USDC)
//!
//! Nothing here can be changed after deploy: router and collector are fixed in the constructor, there is no admin,
//! no upgrade, and the contract keeps no balance between calls.
#![no_std]

use soroban_sdk::{
    contract, contractclient, contracterror, contractimpl, contracttype, panic_with_error, symbol_short, token,
    Address, Env, Vec,
};

/// SushiSwap's ExactInputParams, field for field (read from the router's own contract spec).
#[contracttype]
#[derive(Clone)]
pub struct ExactInputParams {
    pub amount_in: i128,
    pub amount_out_minimum: i128,
    pub deadline: u64,
    pub fees: Vec<u32>,
    pub path: Vec<Address>,
    pub recipient: Address,
    pub sender: Address,
}

#[contractclient(name = "RouterClient")]
pub trait SushiRouter {
    fn swap_exact_input(env: Env, params: ExactInputParams) -> i128;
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
pub struct LumosRoute;

#[contractimpl]
impl LumosRoute {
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

    /// Swap `amount_in` of path[0] for path[last] through SushiSwap, paying the LumosCore fee in the same call.
    /// `min_out` is what the USER must receive (after the fee when it is taken from the output).
    /// Returns the amount the user received.
    pub fn swap(
        env: Env,
        user: Address,
        path: Vec<Address>,
        fees: Vec<u32>,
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
        if path.len() < 2 || fees.len() != path.len() - 1 {
            panic_with_error!(&env, Error::BadPath);
        }
        if fee_bps < MIN_FEE_BPS || fee_bps > MAX_FEE_BPS {
            panic_with_error!(&env, Error::BadFeeRate);
        }
        if env.ledger().timestamp() > deadline {
            panic_with_error!(&env, Error::Expired);
        }
        let router = RouterClient::new(&env, &Self::router(env.clone()));
        let collector = Self::collector(env.clone());
        let token_in = path.get(0).unwrap();
        let token_out = path.get(path.len() - 1).unwrap();
        let me = env.current_contract_address();

        let (fee, received) = if !fee_on_output {
            // Fee off the input, straight from the user to the collector; the rest is swapped user -> user.
            let fee = amount_in * fee_bps as i128 / 10_000;
            if fee <= 0 {
                panic_with_error!(&env, Error::FeeTooSmall);
            }
            token::Client::new(&env, &token_in).transfer(&user, &collector, &fee);
            let out = router.swap_exact_input(&ExactInputParams {
                amount_in: amount_in - fee,
                amount_out_minimum: min_out,
                deadline,
                fees,
                path,
                recipient: user.clone(),
                sender: user.clone(),
            });
            (fee, out)
        } else {
            // Fee off the output: the router pays this contract, which forwards the fee and the rest in this call.
            // The floor handed to the router is the user's minimum grossed up for the fee, and it is checked again
            // after the split, so the user can never receive less than min_out.
            let gross_min = if min_out == 0 { 0 } else { min_out * 10_000 / (10_000 - fee_bps as i128) };
            let out = router.swap_exact_input(&ExactInputParams {
                amount_in,
                amount_out_minimum: gross_min,
                deadline,
                fees,
                path,
                recipient: me.clone(),
                sender: user.clone(),
            });
            let fee = out * fee_bps as i128 / 10_000;
            if fee <= 0 {
                panic_with_error!(&env, Error::FeeTooSmall);
            }
            let net = out - fee;
            if net < min_out {
                panic_with_error!(&env, Error::BelowMinimum);
            }
            let t = token::Client::new(&env, &token_out);
            t.transfer(&me, &collector, &fee);
            t.transfer(&me, &user, &net);
            (fee, net)
        };

        // lx_swap: who, (amount_in, fee, received, fee_on_output) -- what LumosCore's activity feed reads.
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
