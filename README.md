# LumosCore Soroban route contracts

The two Soroban contracts behind **Smart Swap** on [LumosCore](https://lumoscore.com). When a Soroban pool pays more than
Stellar's built-in exchange, LumosCore routes the swap through one of these contracts.

| Contract | Routes through | Mainnet address |
|---|---|---|
| `contract/` | SushiSwap | [`CBX6KRT74ZPSIJFNTOX2RWKVIGMWYDUE6ZNMHRZVEYSUIGDCT2IM4KYA`](https://stellar.expert/explorer/public/contract/CBX6KRT74ZPSIJFNTOX2RWKVIGMWYDUE6ZNMHRZVEYSUIGDCT2IM4KYA) |
| `contract-aqua/` | Aquarius | [`CD3GFAWOOD7H2I7HQYUSEVK4O57P2D4NP3FRWDXERJUNCTYL5LEX62RR`](https://stellar.expert/explorer/public/contract/CD3GFAWOOD7H2I7HQYUSEVK4O57P2D4NP3FRWDXERJUNCTYL5LEX62RR) |

## What a swap does

One `swap` call, signed once by the user, in one transaction:

1. takes the LumosCore trading fee (on the input when buying, on the output when selling),
2. swaps through the SushiSwap or Aquarius router,
3. checks the user received at least the minimum they saw on screen.

If the minimum is not met, the whole call reverts: nothing is swapped and no fee is taken. Tokens go from the user's
wallet, through the pool, back to the user's wallet within that transaction. Nothing is held by the contract.

## What the contracts cannot do

- **No admin key** and **no upgrade function**: the code at these addresses cannot be changed.
- The **fee address is fixed** at deployment (the constructor) and cannot be changed afterwards.
- The **fee is capped at 1%** in the contract itself. LumosCore charges 0.2% (0.1% for holders of 250,000 LUMOS).

Each contract has one function that does anything, `swap`, and two read-only functions, `router` and `collector`.

## Layout

- `contract/`, `contract-aqua/`: contract source (`soroban-sdk` 23) and tests. `test_mainnet.rs` replays real mainnet ledger
  state (`fixtures/`, `test_snapshots/`) so the swaps are tested against the actual pools.
- `replay30/`: the Aquarius router needs protocol 29+, so its mainnet replay runs here on `soroban-sdk` 30.
- `deploy/`, `deploy-aqua/`: the browser pages used to deploy each contract from a wallet.

## Build

```
cd contract        # or contract-aqua
stellar contract build
```

The deployed WASM was optimised with `wasm-opt` (binaryen).

## License

[MIT](LICENSE) © 2026 LumosCore OÜ
