# test-hydra-crank

Devnet smoke test for [Hydra](https://github.com/magicblock-labs/hydra): schedules a crank that calls `increment` on
Magicblock's `anchor-counter` program (`852a53jomx7dGmkpbFPGXNJymRxywo3WsH1vusNASJRr`)
every ~5 seconds for 5 runs.

## Prerequisites

- Solana keypair at `~/.config/solana/id.json` with ≥ 0.02 SOL on devnet
  (`solana airdrop 1 -u d` if needed).

## Run

```sh
cargo run --bin test-crank
```

The binary prints the crank PDA, counter PDA, and tx signature. Watch triggers
land with:

```sh
solana logs -u d 852a53jomx7dGmkpbFPGXNJymRxywo3WsH1vusNASJRr
solana account -u d 5RgeA5P8bRaynJovch3zQURfJxXL3QK2JYg1YamSvyLb
```

## Frontend

Live counter UI: https://counter-example.magicblock.app/

## Cancel a crank

Refund the PDA's lamports to the authority:

```sh
cargo run --bin close-crank -- <CRANK_PDA>
```
