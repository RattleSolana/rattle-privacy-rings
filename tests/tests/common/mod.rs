//! The ring in litesvm beside SPP's program and accounts as they are on
//! devnet (tests/fixtures), and SPP's instructions written out by hand from
//! its wire format, so a test can break any byte.

#![allow(dead_code)]

use base64::Engine;
use litesvm::LiteSVM;
use solana_account::Account;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_keypair::Keypair;
use solana_message::Message;
use solana_signer::Signer;
use solana_transaction::Transaction;

pub const CONFIG: &str = "EienwBSpsbAetT3RAAMzVA9rB5RHgCF7yTH7FFST6AK5";
pub const TREE: &str = "777pvSGe5LaBd9nCczvE2FXEauiwtfGJ5XRpjKyniGor";
pub const SOL_VAULT: &str = "CiNmas621VuyofiDSrEPfTXHKrdZuB6jMKECyNiMpLXE";
pub const SPP: &str = "ring1GaLCuJnkUMVkX2JeZLTTX17wKsV4fZmPVzXANW";

pub fn key(s: &str) -> Address {
    s.parse().unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Settle {
    None,
    Sol,
    Spl,
}

/// How an instruction ended: whether the ring called SPP, and the error.
#[derive(Debug)]
pub struct Outcome {
    pub reached_pool: bool,
    pub error: Option<String>,
    /// Compute units the ring used itself, without the pool's.
    pub own_units: u64,
}

impl Outcome {
    pub fn refused_with(&self, code: u32) -> bool {
        !self.reached_pool && self.error.as_ref().is_some_and(|e| e.contains(&format!("Custom({code})")))
    }
}

pub struct T {
    pub svm: LiteSVM,
    pub id: Address,
    pub payer: Keypair,
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

impl T {
    pub fn new() -> T {
        let mut svm = LiteSVM::new().with_mainnet_features();
        let id = harness::address();
        harness::add_program(&mut svm, id);
        svm.add_program(key(SPP), &fixture("spp_devnet.so")).unwrap();
        for at in [CONFIG, TREE] {
            let v: serde_json::Value = serde_json::from_slice(&fixture(&format!("{at}.json"))).unwrap();
            let a = &v["account"];
            let data = base64::engine::general_purpose::STANDARD.decode(a["data"][0].as_str().unwrap()).unwrap();
            let account = Account { lamports: a["lamports"].as_u64().unwrap(), data, owner: key(SPP), executable: false, rent_epoch: u64::MAX };
            svm.set_account(key(at), account).unwrap();
        }
        // Past every slot the devnet tree has recorded.
        harness::warp(&mut svm, 600_000_000);
        svm.airdrop(&key(SOL_VAULT), 10_000_000_000).unwrap();
        let payer = harness::keypair();
        svm.airdrop(&payer.pubkey(), 1_000_000_000_000).unwrap();
        T { svm, id, payer }
    }

    pub fn ring_auth(&self) -> Address {
        Address::find_program_address(&[b"ring_auth"], &self.id).0
    }

    pub fn send(&mut self, ix: Instruction, signers: &[&Keypair]) -> Outcome {
        self.svm.expire_blockhash();
        let mut limit = vec![2u8];
        limit.extend_from_slice(&1_400_000u32.to_le_bytes());
        let budget = Instruction { program_id: key("ComputeBudget111111111111111111111111111111"), accounts: vec![], data: limit };
        let payer = self.payer.insecure_clone();
        let mut all = vec![&payer];
        all.extend_from_slice(signers);
        let tx = Transaction::new(&all, Message::new(&[budget, ix], Some(&payer.pubkey())), self.svm.latest_blockhash());
        let (logs, error) = match harness::send(&mut self.svm, tx) {
            Ok(m) => (m.logs, None),
            Err(e) => (e.meta.logs, Some(format!("{:?}", e.err))),
        };
        let used = |program: &str| logs.iter().filter_map(|l| l.strip_prefix(&format!("Program {program} consumed "))?.split(' ').next()?.parse::<u64>().ok()).sum::<u64>();
        let own_units = used(&self.id.to_string()).saturating_sub(used(SPP));
        Outcome { own_units, reached_pool: logs.iter().any(|l| l.contains(&format!("Program {SPP} invoke [2]"))), error }
    }

    pub fn create_ix(&self) -> Instruction {
        let mut data = vec![8];
        data.extend_from_slice(self.id.as_ref());
        data.extend_from_slice(&[0; 32]);
        Instruction {
            program_id: self.id,
            accounts: vec![
                AccountMeta::new(self.payer.pubkey(), true),
                AccountMeta::new_readonly(key(CONFIG), false),
                AccountMeta::new(self.ring_auth(), false),
                AccountMeta::new_readonly(Address::default(), false),
                AccountMeta::new_readonly(key(SPP), false),
            ],
            data,
        }
    }

    pub fn deposit_ix(&self, amount: u64) -> Instruction {
        self.deposit_of(false, amount)
    }

    pub fn deposit_of(&self, token: bool, amount: u64) -> Instruction {
        let mut d = vec![18, 1, token as u8];
        if token {
            d.push(254); // the vault's bump
        }
        d.extend_from_slice(&[1, 0]);
        d.extend_from_slice(self.id.as_ref());
        d.extend_from_slice(&small_field(7)); // owner_utxo_hash
        d.extend_from_slice(&amount.to_le_bytes());
        d.extend_from_slice(&[0; 32]); // ring data hash
        d.push(4);
        d.extend_from_slice(&[5; 32]); // ephemeral key
        d.extend_from_slice(&[6; 16]); // salt
        d.extend_from_slice(&32u16.to_le_bytes());
        d.extend_from_slice(&[9; 32]); // ciphertext
        assert_eq!(d.len(), 192 + token as usize);
        let mut accounts = vec![
            AccountMeta::new(key(TREE), false),
            AccountMeta::new(self.payer.pubkey(), true),
            AccountMeta::new_readonly(self.ring_auth(), false),
            AccountMeta::new_readonly(key(SPP), false),
        ];
        if token {
            // Token program, mint, the depositor's account, the vault.
            accounts.extend([AccountMeta::new_readonly(fresh(106), false), AccountMeta::new_readonly(fresh(103), false), AccountMeta::new(fresh(105), false), AccountMeta::new(fresh(104), false)]);
        } else {
            accounts.extend([AccountMeta::new_readonly(Address::default(), false), AccountMeta::new(key(SOL_VAULT), false)]);
        }
        Instruction { program_id: self.id, accounts, data: d }
    }

    pub fn transact_ix(&self, settle: Settle) -> Instruction {
        let nullifiers = [small_field(21), small_field(22)];
        let mut accounts = vec![
            AccountMeta::new(self.payer.pubkey(), true),
            AccountMeta::new(key(TREE), false),
            AccountMeta::new_readonly(key(SPP), false),
            AccountMeta::new_readonly(Address::default(), false),
            AccountMeta::new_readonly(self.ring_auth(), false),
            AccountMeta::new(key(TREE), false),
        ];
        for n in &nullifiers {
            let at = Address::find_program_address(&[b"nullifier", key(TREE).as_ref(), n], &key(SPP)).0;
            accounts.push(AccountMeta::new(at, false));
        }
        match settle {
            Settle::None => {}
            Settle::Sol => accounts.extend([AccountMeta::new(key(SOL_VAULT), false), AccountMeta::new(fresh(101), false)]),
            Settle::Spl => accounts.extend([
                AccountMeta::new_readonly(fresh(102), false),
                AccountMeta::new_readonly(fresh(103), false),
                AccountMeta::new(fresh(104), false),
                AccountMeta::new(fresh(105), false),
                AccountMeta::new_readonly(fresh(106), false),
            ]),
        }
        Instruction { program_id: self.id, accounts, data: transact_data(&self.id, settle, &nullifiers) }
    }
}

pub fn fresh(n: u8) -> Address {
    Address::new_from_array([n; 32])
}

/// 32 bytes below the field's modulus.
pub fn small_field(n: u8) -> [u8; 32] {
    let mut f = [n; 32];
    f[0] = 0;
    f
}

pub fn transact_data(ring: &Address, settle: Settle, nullifiers: &[[u8; 32]; 2]) -> Vec<u8> {
    let mut d = vec![19];
    d.extend_from_slice(&u64::MAX.to_le_bytes());
    d.push(4);
    d.extend_from_slice(&[31; 32]); // ephemeral key
    d.extend_from_slice(&[32; 16]); // salt
    match settle {
        Settle::None => d.push(0),
        Settle::Sol => {
            d.extend_from_slice(&[1, 1]);
            d.extend_from_slice(&1_000_000u64.to_le_bytes());
        }
        Settle::Spl => {
            d.extend_from_slice(&[1, 3]);
            d.extend_from_slice(&1_000_000u64.to_le_bytes());
            d.push(255);
        }
    }
    d.extend_from_slice(&[0, 0, 4]);
    for i in 0..4 {
        d.extend_from_slice(&small_field(40 + i)); // utxo hash
        d.push(0);
        d.extend_from_slice(ring.as_ref());
        d.push(1);
        d.extend_from_slice(&54u16.to_le_bytes());
        d.push(1);
        d.extend_from_slice(&49u32.to_le_bytes());
        d.push(1);
        d.extend_from_slice(&[50 + i; 48]); // ciphertext
    }
    d.push(0); // messages
    d.extend_from_slice(&small_field(60)); // private tx hash
    d.extend_from_slice(&3u16.to_le_bytes());
    d.extend_from_slice(&[2, 4, 3]);
    d.extend_from_slice(&[61; 64]); // commitment
    d.extend_from_slice(&[0; 33]); // no published owner
    d.extend_from_slice(&[62; 192]); // proof
    d.push(2);
    for n in nullifiers {
        d.extend_from_slice(n);
        d.push(0);
    }
    d.push(1);
    d.extend_from_slice(&[0; 4]); // roots
    d
}
