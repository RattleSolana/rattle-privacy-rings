//! What the compiled ring lets through, against the devnet pool's own code.
mod common;
use common::*;
use solana_address::Address;
use solana_instruction::{AccountMeta, Instruction};
use solana_signer::Signer;

const NOT_FORWARDED: u32 = 6000;
const WRONG_LENGTH: u32 = 6001;
const WRONG_ACCOUNTS: u32 = 6002;
const WRONG_POOL: u32 = 6003;
const WRONG_RING_AUTH: u32 = 6004;
const MARKED: u32 = 6005;
const WRONG_FLAGS: u32 = 6006;
const WRONG_SYSTEM: u32 = 6007;
const WRONG_TREE: u32 = 6008;
const PAYS_THE_PAYER: u32 = 6009;

#[test]
fn config_is_created_once_with_no_authority() {
    let mut t = T::new();
    let mut theirs = t.create_ix();
    theirs.data[33..65].copy_from_slice(t.payer.pubkey().as_ref());
    assert!(t.send(theirs, &[]).refused_with(MARKED));
    let mut other = t.create_ix();
    other.data[1] ^= 1;
    assert!(t.send(other, &[]).refused_with(MARKED));

    let ix = t.create_ix();
    let done = t.send(ix.clone(), &[]);
    assert!(done.reached_pool && done.error.is_none(), "{done:?} {}", harness::last_failure());
    let config = t.svm.get_account(&t.ring_auth()).unwrap();
    assert_eq!(config.owner, key(SPP));
    assert_eq!(&config.data[1..33], &[0; 32], "no authority");
    assert_eq!(&config.data[33..65], t.id.as_ref());
    assert!(t.send(ix, &[]).error.is_some(), "a second config");
}

#[test]
fn a_deposit_settles_in_the_real_pool() {
    let mut t = T::new();
    let ix = t.create_ix();
    assert!(t.send(ix, &[]).error.is_none());
    let vault = t.svm.get_balance(&key(SOL_VAULT)).unwrap();
    let tree = t.svm.get_account(&key(TREE)).unwrap().data;
    let ix = t.deposit_ix(5_000_000);
    let done = t.send(ix, &[]);
    assert!(done.error.is_none(), "{}", harness::last_failure());
    assert_eq!(t.svm.get_balance(&key(SOL_VAULT)).unwrap(), vault + 5_000_000);
    assert_ne!(t.svm.get_account(&key(TREE)).unwrap().data, tree, "the note was appended");
}

#[derive(Clone, Copy, PartialEq)]
enum Byte {
    Fixed,
    Free,
    Below(u8),
}
use Byte::*;

/// Gives each byte every value in turn. `at` says which it may have; with any
/// other the ring must stop before it calls the pool.
fn each_byte(t: &mut T, ix: &Instruction, what: impl Fn(usize) -> Byte) {
    assert!(t.send(ix.clone(), &[]).reached_pool);
    for at in 0..ix.data.len() {
        let kind = what(at);
        for value in 0..=255u8 {
            // Free bytes get a few values: there are many, and all are alike.
            if value == ix.data[at] || kind == Free && !(value == ix.data[at] ^ 1 || value == ix.data[at] ^ 0x80 || value == 255) {
                continue;
            }
            let mut other = ix.clone();
            other.data[at] = value;
            let out = t.send(other, &[]);
            let allowed = match kind {
                Fixed => false,
                Free => true,
                Below(n) => value < n,
            };
            assert_eq!(out.reached_pool, allowed, "byte {at} = {value}: {out:?}");
            assert!(allowed || out.error.is_some());
        }
    }
}

#[test]
fn a_transfer_has_no_byte_that_could_name_someone() {
    for (settle, w) in [(Settle::None, 0), (Settle::Sol, 9), (Settle::Spl, 10)] {
        let mut t = T::new();
        let ix = t.create_ix();
        assert!(t.send(ix, &[]).error.is_none());
        let ix = t.transact_ix(settle);
        assert_eq!(ix.data.len(), 949 + w);
        each_byte(&mut t, &ix, |at| {
            // The one-time key, whose first byte is a constant, and the salt.
            // Then the withdrawal's public amount.
            match at {
                9 => return Fixed,
                41 => return Below(128),
                10..58 => return Free,
                _ if w > 0 && (60..59 + w).contains(&at) => return Free,
                _ => {}
            }
            let Some(at) = at.checked_sub(w) else { return Fixed };
            let free = [551..583, 588..652, 685..877]; // private tx hash, the proof's commitment, the proof
            match at {
                62..=549 if (at - 62) % 122 < 32 || (at - 62) % 122 >= 74 => Free, // commitment, ciphertext
                878..=943 if (at - 878) % 33 < 32 => Free, // nullifier, but not its tree
                945 | 947 => Free, // root indexes
                946 => Below(2),
                _ if free.iter().any(|f| f.contains(&at)) => Free,
                _ => Fixed,
            }
        });
    }
}

#[test]
fn a_deposit_has_no_byte_that_could_name_the_recipient() {
    for token in [false, true] {
        let mut t = T::new();
        let ix = t.create_ix();
        assert!(t.send(ix, &[]).error.is_none());
        let ix = t.deposit_of(token, 5_000_000);
        each_byte(&mut t, &ix, |at| {
            if token && at == 3 {
                return Free;
            }
            // Commitment and amount, ephemeral key and salt, ciphertext.
            match at - if at > 3 { token as usize } else { 0 } {
                37..=76 | 110..=140 | 142..=157 | 160.. => Free,
                141 => Below(128),
                _ => Fixed,
            }
        });
    }
}

#[test]
fn the_config_has_no_byte_to_choose() {
    let mut t = T::new();
    let ix = t.create_ix();
    each_byte_of_create(&mut t, &ix);
}

fn each_byte_of_create(t: &mut T, ix: &Instruction) {
    for at in 0..ix.data.len() {
        for value in (0..=255u8).filter(|v| *v != ix.data[at]) {
            let mut other = ix.clone();
            other.data[at] = value;
            assert!(!t.send(other, &[]).reached_pool, "byte {at} = {value}");
        }
    }
}

fn all_shapes(t: &T) -> Vec<Instruction> {
    vec![t.create_ix(), t.deposit_of(false, 1), t.deposit_of(true, 1), t.transact_ix(Settle::None), t.transact_ix(Settle::Sol), t.transact_ix(Settle::Spl)]
}

/// Which accounts sign and are written is public, so it must be
/// the same for everyone.
#[test]
fn no_account_flag_can_be_chosen() {
    let mut t = T::new();
    let other = harness::keypair();
    for (shape, ix) in all_shapes(&t).into_iter().enumerate() {
        assert!(t.send(ix.clone(), &[]).reached_pool, "{shape}");
        for i in 0..ix.accounts.len() {
            let mut flipped = ix.clone();
            flipped.accounts[i].is_writable ^= true;
            let payer = flipped.accounts[i].pubkey == t.payer.pubkey();
            // The fee payer is always written, whatever an instruction says.
            // The system program never is: Solana drops the flag.
            let system = flipped.accounts[i].pubkey == Address::default();
            // An account listed twice has one flag: written if either says so.
            let twice = ix.accounts.iter().filter(|a| a.pubkey == ix.accounts[i].pubkey).count() == 2;
            assert!(!twice || flipped.accounts[i].pubkey == key(TREE));
            if twice {
                flipped.accounts.iter_mut().filter(|a| a.pubkey == key(TREE)).for_each(|a| a.is_writable = false);
            }
            let out = t.send(flipped, &[]);
            assert_eq!(out.refused_with(WRONG_FLAGS), !payer && !system, "shape {shape}, account {i}: {out:?}");
            let mut signed = ix.clone();
            if !payer {
                signed.accounts[i] = AccountMeta { pubkey: other.pubkey(), is_signer: true, ..signed.accounts[i] };
                assert!(t.send(signed, &[&other]).refused_with(WRONG_FLAGS), "shape {shape}, account {i} signs");
            }
        }
    }
}

/// Relayers pay for compute, and ask for 400,000 units in all.
#[test]
fn the_checks_are_cheap() {
    let mut t = T::new();
    for (shape, ix) in all_shapes(&t).into_iter().enumerate() {
        let used = t.send(ix, &[]).own_units;
        println!("shape {shape}: {used} units");
        assert!((1..70_000).contains(&used), "shape {shape} takes {used}");
    }
}

/// In a second tree, someone's money could be marked by being
/// the only money there.
#[test]
fn only_the_pools_first_tree_is_used() {
    let mut t = T::new();
    for (shape, ix) in all_shapes(&t).into_iter().enumerate() {
        for i in (0..ix.accounts.len()).filter(|i| ix.accounts[*i].pubkey == key(TREE)) {
            let mut other = ix.clone();
            // The pool's own tree 1, were it ever opened.
            other.accounts[i].pubkey = Address::find_program_address(&[b"tree", &1u16.to_le_bytes()], &key(SPP)).0;
            assert!(t.send(other, &[]).refused_with(WRONG_TREE), "shape {shape}, account {i}");
        }
    }
}

#[test]
fn only_three_instructions_are_signed() {
    let mut t = T::new();
    for tag in 0..=255u8 {
        let mut ix = t.transact_ix(Settle::None);
        ix.data[0] = tag;
        let out = t.send(ix, &[]);
        if [8, 18, 19].contains(&tag) {
            assert!(!out.refused_with(NOT_FORWARDED), "{tag}");
        } else {
            assert!(out.refused_with(NOT_FORWARDED), "{tag}: {out:?}");
        }
    }
}

#[test]
fn lengths_and_accounts_are_exact() {
    let mut t = T::new();
    for ix in all_shapes(&t) {
        for len in 0..ix.data.len() {
            let mut short = ix.clone();
            short.data.truncate(len);
            let out = t.send(short, &[]);
            let expected = match (ix.data[0], len) {
                (_, 0) => NOT_FORWARDED,
                // What is left has the length of another shape.
                (18, 192) | (19, 949 | 958) => WRONG_ACCOUNTS,
                _ => WRONG_LENGTH,
            };
            assert!(out.refused_with(expected), "{len} bytes: {out:?}");
        }
        let mut long = ix.clone();
        long.data.push(0);
        let out = t.send(long, &[]);
        // One byte more makes a SOL deposit's length a token's, and a SOL
        // withdrawal's a token withdrawal's. Those have other accounts.
        assert!(out.refused_with(WRONG_LENGTH) || out.refused_with(WRONG_ACCOUNTS));
        let mut fewer = ix.clone();
        fewer.accounts.pop();
        assert!(t.send(fewer, &[]).refused_with(WRONG_ACCOUNTS));
        let mut more = ix.clone();
        more.accounts.push(AccountMeta::new_readonly(Default::default(), false));
        assert!(t.send(more, &[]).refused_with(WRONG_ACCOUNTS));
    }
}

#[test]
fn the_ring_signs_only_to_the_real_pool_as_itself() {
    let mut t = T::new();
    let (auth, system) = (t.ring_auth(), Address::default());
    for ix in all_shapes(&t) {
        for (real, code) in [(key(SPP), WRONG_POOL), (auth, WRONG_RING_AUTH), (system, WRONG_SYSTEM)] {
            let Some(at) = ix.accounts.iter().position(|a| a.pubkey == real) else { continue };
            let mut wrong = ix.clone();
            wrong.accounts[at].pubkey = harness::address();
            assert!(t.send(wrong.clone(), &[]).refused_with(code), "{code}");
            // A program that is there and can be called: it could pass the
            // ring's signature on to the real pool, past all of its rules.
            wrong.accounts[at].pubkey = key("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
            assert!(t.send(wrong, &[]).refused_with(code), "{code}, a real program");
        }
    }
}

/// Keys are compared to the last byte.
#[test]
fn a_key_that_is_nearly_right_is_wrong() {
    let mut t = T::new();
    for ix in all_shapes(&t) {
        for (real, code) in [(key(SPP), WRONG_POOL), (Address::default(), WRONG_SYSTEM), (key(TREE), WRONG_TREE)] {
            let Some(at) = ix.accounts.iter().position(|a| a.pubkey == real) else { continue };
            for byte in 0..32 {
                let mut near = real.to_bytes();
                near[byte] ^= 1;
                let mut wrong = ix.clone();
                wrong.accounts[at].pubkey = Address::new_from_array(near);
                assert!(t.send(wrong, &[]).refused_with(code), "{code}, byte {byte}");
            }
        }
    }
}

/// Accounts are read one after another, so each one's length matters to
/// those after it.
#[test]
fn accounts_of_any_length_are_read_right() {
    let mut t = T::new();
    let ix = t.transact_ix(Settle::Spl);
    let payer = t.payer.pubkey();
    for len in (0..=16).chain(56..=72).chain(160..=183).chain([300, 1000]) {
        // (Newer tokens have longer accounts, of another program.)
        for (owner, refused, program) in [(payer, len >= 64, "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), (harness::address(), false, "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), (payer, len >= 64, "TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb")] {
            let mut data = vec![7; len];
            if let Some(at) = data.get_mut(32..64) {
                at.copy_from_slice(owner.as_ref());
            }
            let account = solana_account::Account { lamports: 10_000_000, data, owner: key(program), executable: false, rent_epoch: u64::MAX };
            // The recipient's, and one read before every other check of keys.
            t.svm.set_account(ix.accounts[11].pubkey, account.clone()).unwrap();
            t.svm.set_account(ix.accounts[9].pubkey, account).unwrap();
            let out = t.send(ix.clone(), &[]);
            assert_eq!((out.reached_pool, out.refused_with(PAYS_THE_PAYER)), (!refused, refused), "{len}: {out:?}");
        }
    }
}

/// A withdrawal to the fee payer links the two in public, whether to its own
/// account or to a token account it owns.
#[test]
fn a_withdrawal_never_goes_to_the_fee_payer() {
    let mut t = T::new();
    let mut ix = t.transact_ix(Settle::Sol);
    ix.accounts[9].pubkey = t.payer.pubkey();
    assert!(t.send(ix, &[]).refused_with(WRONG_FLAGS));

    let ix = t.transact_ix(Settle::Spl);
    let account = |owner: Address| {
        let mut data = vec![0; 165];
        data[..32].copy_from_slice(fresh(103).as_ref());
        data[32..64].copy_from_slice(owner.as_ref());
        data[108] = 1;
        solana_account::Account { lamports: 2_039_280, data, owner: key("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"), executable: false, rent_epoch: u64::MAX }
    };
    let payer = t.payer.pubkey();
    t.svm.set_account(ix.accounts[11].pubkey, account(payer)).unwrap();
    assert!(t.send(ix.clone(), &[]).refused_with(PAYS_THE_PAYER));
    t.svm.set_account(ix.accounts[11].pubkey, account(harness::address())).unwrap();
    assert!(t.send(ix, &[]).reached_pool);
}

#[test]
fn what_helius_sdk_writes_by_default_is_refused() {
    let mut t = T::new();
    let mut tagged = t.transact_ix(Settle::None);
    tagged.data[95..127].copy_from_slice(harness::address().as_ref());
    assert!(t.send(tagged, &[]).refused_with(MARKED));
    let mut scheme = t.transact_ix(Settle::None);
    scheme.data[62 + 73] = 4; // ring-confidential: a readable viewing key
    assert!(t.send(scheme, &[]).refused_with(MARKED));
    let mut deposit = t.deposit_ix(1);
    deposit.data[5..37].copy_from_slice(harness::address().as_ref());
    assert!(t.send(deposit, &[]).refused_with(MARKED));
    let mut public_deposit = t.transact_ix(Settle::Sol);
    public_deposit.data[59] = 0;
    assert!(t.send(public_deposit, &[]).refused_with(MARKED));
}
