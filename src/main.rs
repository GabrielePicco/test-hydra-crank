//! End-to-end devnet smoke test for Hydra: schedule a crank against
//! Magicblock's `anchor-counter` program (852a53...) to run `increment`
//! every ~5 seconds, 5 times.
//!
//! Flow: derive the crank PDA, build `Create` + a `SystemProgram::Transfer`
//! topup in one transaction, send it, and print the PDAs so you can watch
//! triggers land via `solana logs -u d 852a53...`.

use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{anyhow, Context, Result};
use hydra_api::instruction::{self as hydra_ix, CreateArgs, SchedMeta};
use solana_client::rpc_client::RpcClient;
use solana_commitment_config::CommitmentConfig;
use solana_keypair::Keypair;
use solana_message::Message;
use solana_pubkey::{pubkey, Pubkey};
use solana_signer::Signer;
use solana_system_interface::instruction as system_ix;
use solana_transaction::Transaction;

/// Magicblock's `anchor-counter` deployed on devnet.
const COUNTER_PROGRAM_ID: Pubkey = pubkey!("852a53jomx7dGmkpbFPGXNJymRxywo3WsH1vusNASJRr");

/// The `Counter` account in `anchor-counter`.
const COUNTER_PDA: Pubkey = pubkey!("5RgeA5P8bRaynJovch3zQURfJxXL3QK2JYg1YamSvyLb");

/// Anchor 8-byte discriminator for `increment` (sha256("global:increment")[..8]).
const INCREMENT_DISCRIMINATOR: [u8; 8] = [0x0b, 0x12, 0x68, 0x09, 0x68, 0xae, 0x3b, 0x21];

/// Devnet slots are ~400ms, so ~12 slots ≈ 5s.
const INTERVAL_SLOTS: u64 = 12;

/// How many times the crank should fire before going exhausted.
const RUNS: u64 = 5;

/// Per-trigger cranker reward in Hydra is 2 × base fee = 10_000 lamports.
/// We fund `RUNS` of them plus a small buffer on top of the rent floor.
const PER_TRIGGER_REWARD: u64 = 10_000;

fn main() -> Result<()> {
    let rpc = RpcClient::new_with_commitment(
        "https://api.devnet.solana.com".to_string(),
        CommitmentConfig::confirmed(),
    );

    let payer = load_default_keypair()?;
    println!("payer: {}", payer.pubkey());

    let balance = rpc.get_balance(&payer.pubkey())?;
    println!("payer balance: {} lamports", balance);
    if balance < 20_000_000 {
        return Err(anyhow!(
            "payer has <0.02 SOL on devnet; airdrop first: solana airdrop 1 -u d"
        ));
    }

    // Unique 32-byte seed — timestamp packed into the low bytes is enough to
    // avoid PDA collisions across runs during testing.
    let seed = fresh_seed();
    let (crank_pda, _bump) = hydra_ix::find_crank_pda(&seed);

    // The only account the scheduled `increment` touches: the counter PDA,
    // writable, not a signer (Hydra rejects any signer flag on scheduled ixs).
    let counter_pda = COUNTER_PDA;

    println!("hydra crank PDA:    {}", crank_pda);
    println!("counter PDA:        {}", counter_pda);
    println!("seed (hex):         {}", hex(&seed));

    // `increment` has no args — instruction data is just the discriminator.
    let scheduled_data = INCREMENT_DISCRIMINATOR.to_vec();

    // First trigger fires one interval from now; without this the schedule
    // starts at slot 0, which the cranker would immediately burn through
    // back-to-back until `remaining` hits zero.
    let current_slot = rpc.get_slot()?;

    let create_ix = hydra_ix::create(
        payer.pubkey(),
        crank_pda,
        &CreateArgs {
            seed,
            authority: payer.pubkey().to_bytes(),
            start_slot: current_slot,
            interval_slots: INTERVAL_SLOTS,
            remaining: RUNS,
            priority_tip: 0,
            // Hydra's Trigger uses ~500 CU; leaves ~5_500 CU for the
            // counter's increment — plenty. Tight limit keeps the tx's
            // block-budget reservation small under cranker contention.
            cu_limit: 7_000,
            scheduled_program_id: COUNTER_PROGRAM_ID,
            scheduled_metas: &[SchedMeta::writable(counter_pda)],
            scheduled_data: &scheduled_data,
        },
    );

    // Create only funds the account to rent-exempt. Top up enough lamports for
    // all 50 triggers (reward × runs + buffer) via a plain system transfer —
    // Hydra's on-chain TopUp ix is currently disabled.
    let topup_lamports = PER_TRIGGER_REWARD
        .saturating_mul(RUNS)
        .saturating_add(50_000);
    let topup_ix = system_ix::transfer(&payer.pubkey(), &crank_pda, topup_lamports);

    let blockhash = rpc.get_latest_blockhash()?;
    let msg = Message::new(&[create_ix, topup_ix], Some(&payer.pubkey()));
    let tx = Transaction::new(&[&payer], msg, blockhash);

    println!("\nsending tx...");
    let sig = rpc
        .send_and_confirm_transaction(&tx)
        .context("send_and_confirm_transaction failed")?;

    println!("confirmed: {}", sig);
    println!(
        "\nwatch it fire:\n  solana logs -u d {}\n  solana account -u d {}",
        COUNTER_PROGRAM_ID, counter_pda,
    );

    Ok(())
}

fn load_default_keypair() -> Result<Keypair> {
    let path: PathBuf = dirs_home()?.join(".config/solana/id.json");
    let bytes = fs::read_to_string(&path)
        .with_context(|| format!("read keypair at {}", path.display()))?;
    let arr: Vec<u8> = serde_json::from_str(&bytes)
        .with_context(|| format!("parse keypair json at {}", path.display()))?;
    Keypair::try_from(arr.as_slice()).map_err(|e| anyhow!("invalid keypair bytes: {e}"))
}

fn dirs_home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("$HOME not set"))
}

fn fresh_seed() -> [u8; 32] {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut seed = [0u8; 32];
    seed[..16].copy_from_slice(&nanos.to_le_bytes());
    seed
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for byte in b {
        s.push_str(&format!("{:02x}", byte));
    }
    s
}
