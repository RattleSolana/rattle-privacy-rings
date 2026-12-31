//! The policy's offsets are proved to agree with the numbers in its own
//! contracts. Here they are checked against Helius's types: every field the
//! ring says is fixed is changed through the type, and must be refused, and
//! every field it says is free is changed the same way, and must pass.
mod common;
use common::*;
use solana_instruction::Instruction;
use spr_event::MessageData;
use spr_interface::instruction::instruction_data::transact::{
    AnonymousRingEddsaProofData, CircuitId, InterfaceTransfer, OwnerTag, TransactIxData, TreeContext, NO_UTXO_ROOT,
};
use spr_interface::instruction::{DepositAssetKind, RingDepositIxData};

type Change<T> = (&'static str, Box<dyn Fn(&mut T)>);

fn change<T>(name: &'static str, f: impl Fn(&mut T) + 'static) -> Change<T> {
    (name, Box::new(f))
}

fn read_transact(ix: &Instruction) -> TransactIxData {
    TransactIxData::deserialize(&ix.data[1..]).unwrap()
}

fn with(ix: &Instruction, body: Vec<u8>) -> Instruction {
    Instruction { data: [&ix.data[..1], &body].concat(), ..ix.clone() }
}

#[test]
fn a_transfer_as_helius_writes_it() {
    let mut t = T::new();
    let ix = t.create_ix();
    assert!(t.send(ix, &[]).error.is_none());
    for settle in [Settle::None, Settle::Sol, Settle::Spl] {
        let ix = t.transact_ix(settle);
        let real = read_transact(&ix);
        assert_eq!(with(&ix, real.serialize().unwrap()).data, ix.data, "our bytes are what Helius's type writes");
        // The fields are where they should be, by their values.
        assert_eq!((real.expiry_unix_ts, real.tx_viewing_pk[0], real.salt), (u64::MAX, 4, [32; 16]));
        assert_eq!((real.outputs.len(), real.inputs.len(), real.tree_contexts.len()), (4, 2, 1));

        let fixed: Vec<Change<TransactIxData>> = vec![
            change("expiry", |d: &mut TransactIxData| d.expiry_unix_ts = 1_900_000_000),
            change("viewing key's tag", |d: &mut TransactIxData| d.tx_viewing_pk[0] = 2),
            change("viewing key's top bit", |d: &mut TransactIxData| d.tx_viewing_pk[32] |= 0x80),
            change("a deposit inside", |d: &mut TransactIxData| d.interface_transfers = vec![InterfaceTransfer::SolDeposit { amount: 5 }]),
            change("a token deposit inside", |d: &mut TransactIxData| d.interface_transfers = vec![InterfaceTransfer::SplDeposit { amount: 5, spl_interface_bump: 1 }]),
            change("two withdrawals", |d: &mut TransactIxData| d.interface_transfers = vec![InterfaceTransfer::SolWithdrawal { amount: 5 }; 2]),
            change("data hash", |d: &mut TransactIxData| d.data_hash = Some([1; 32])),
            change("ring data hash", |d: &mut TransactIxData| d.ring_data_hash = Some([0; 32])),
            change("a missing output", |d: &mut TransactIxData| { d.outputs.pop(); }),
            change("another output", |d: &mut TransactIxData| d.outputs.push(d.outputs[0].clone())),
            change("an owner's tag", |d: &mut TransactIxData| d.outputs[3].owner_tag = OwnerTag::Inline([9; 32])),
            change("a tag by account", |d: &mut TransactIxData| d.outputs[2].owner_tag = OwnerTag::Account(0)),
            change("an output with no data", |d: &mut TransactIxData| d.outputs[1].data = None),
            change("a longer output", |d: &mut TransactIxData| d.outputs[0].data.as_mut().unwrap().push(0)),
            change("a shorter output", |d: &mut TransactIxData| { d.outputs[0].data.as_mut().unwrap().pop(); }),
            change("an output's encoding", |d: &mut TransactIxData| d.outputs[0].data.as_mut().unwrap()[0] = 0),
            change("an output's inner length", |d: &mut TransactIxData| d.outputs[0].data.as_mut().unwrap()[1] = 48),
            change("an output's scheme", |d: &mut TransactIxData| d.outputs[0].data.as_mut().unwrap()[5] = 4),
            change("a message", |d: &mut TransactIxData| d.messages = vec![MessageData { view_tag: [1; 32], data: vec![] }]),
            change("another circuit", |d: &mut TransactIxData| d.circuit = CircuitId::ConfidentialRingEddsa(2, 4, 3)),
            change("the circuit's inputs", |d: &mut TransactIxData| set_shape(d, 1, 4, 3)),
            change("the circuit's outputs", |d: &mut TransactIxData| set_shape(d, 2, 3, 3)),
            change("the circuit's slots", |d: &mut TransactIxData| set_shape(d, 2, 4, 2)),
            change("a published owner", |d: &mut TransactIxData| {
                let CircuitId::AnonymousRingEddsa(_, _, _, proof) = &mut d.circuit else { panic!() };
                proof.default_owner_tag = Some([7; 32]);
            }),
            change("one input", |d: &mut TransactIxData| { d.inputs.pop(); }),
            change("three inputs", |d: &mut TransactIxData| d.inputs.push(d.inputs[0])),
            change("an input's tree", |d: &mut TransactIxData| d.inputs[1].tree_index = 1),
            change("two trees", |d: &mut TransactIxData| d.tree_contexts.push(d.tree_contexts[0])),
            change("no note root", |d: &mut TransactIxData| d.tree_contexts[0].utxo_tree_root_index = NO_UTXO_ROOT),
            change("a root that can't be", |d: &mut TransactIxData| d.tree_contexts[0].utxo_tree_root_index = 512),
            change("a nullifier root that can't be", |d: &mut TransactIxData| d.tree_contexts[0].nullifier_tree_root_index = 256),
        ];
        for (name, f) in fixed {
            let mut d = real.clone();
            f(&mut d);
            let out = t.send(with(&ix, d.serialize().unwrap()), &[]);
            assert!(!out.reached_pool, "{settle:?}: {name}");
        }

        let free: Vec<Change<TransactIxData>> = vec![
            change("viewing key", |d: &mut TransactIxData| d.tx_viewing_pk[1..].copy_from_slice(&[0x7e; 32])),
            change("salt", |d: &mut TransactIxData| d.salt = [0xfe; 16]),
            change("commitments", |d: &mut TransactIxData| d.outputs.iter_mut().for_each(|o| o.utxo_hash = [0xfe; 32])),
            change("ciphertexts", |d: &mut TransactIxData| d.outputs.iter_mut().for_each(|o| o.data.as_mut().unwrap()[6..].fill(0xfe))),
            change("private hash", |d: &mut TransactIxData| d.private_tx_hash = [0xfe; 32]),
            change("proof", |d: &mut TransactIxData| (d.proof.a, d.proof.b, d.proof.c) = ([0xfe; 32], [0xfe; 128], [0xfe; 32])),
            change("nullifiers", |d: &mut TransactIxData| d.inputs.iter_mut().for_each(|i| i.nullifier_hash = [0xfe; 32])),
            change("roots", |d: &mut TransactIxData| d.tree_contexts[0] = TreeContext { utxo_tree_root_index: 499, nullifier_tree_root_index: 99 }),
        ];
        for (name, f) in free {
            let mut d = real.clone();
            f(&mut d);
            let changed = with(&ix, d.serialize().unwrap());
            assert_ne!(changed.data, ix.data, "{name}");
            assert!(t.send(changed, &[]).reached_pool, "{settle:?}: {name}");
        }
    }
}

fn set_shape(d: &mut TransactIxData, inputs: u8, outputs: u8, slots: u8) {
    let CircuitId::AnonymousRingEddsa(_, _, _, AnonymousRingEddsaProofData { bsb22_commitment, default_owner_tag }) = d.circuit else { panic!() };
    d.circuit = CircuitId::AnonymousRingEddsa(inputs, outputs, slots, AnonymousRingEddsaProofData { bsb22_commitment, default_owner_tag });
}

#[test]
fn a_deposit_as_helius_writes_it() {
    let mut t = T::new();
    let ix = t.create_ix();
    assert!(t.send(ix, &[]).error.is_none());
    for token in [false, true] {
        let ix = t.deposit_of(token, 5_000_000);
        let real = RingDepositIxData::deserialize(&ix.data[1..]).unwrap();
        assert_eq!(with(&ix, real.serialize().unwrap()).data, ix.data);
        assert_eq!((real.deposits[0].amount, real.deposits[0].view_tag), (5_000_000, t.id.to_bytes()));
        let fixed: Vec<Change<RingDepositIxData>> = vec![
            change("two assets", |d: &mut RingDepositIxData| d.assets.push(DepositAssetKind::Sol)),
            change("two deposits", |d: &mut RingDepositIxData| d.deposits.push(d.deposits[0].clone())),
            change("another asset", |d: &mut RingDepositIxData| d.deposits[0].asset_index = 1),
            change("the recipient's tag", |d: &mut RingDepositIxData| d.deposits[0].view_tag = [9; 32]),
            change("ring data", |d: &mut RingDepositIxData| d.deposits[0].ring_data_hash[31] = 1),
            change("the key's tag", |d: &mut RingDepositIxData| d.deposits[0].encrypted.tx_viewing_pk[0] = 2),
            change("the key's top bit", |d: &mut RingDepositIxData| d.deposits[0].encrypted.tx_viewing_pk[32] |= 0x80),
            change("a longer ciphertext", |d: &mut RingDepositIxData| d.deposits[0].encrypted.ciphertext.push(0)),
            change("a shorter ciphertext", |d: &mut RingDepositIxData| { d.deposits[0].encrypted.ciphertext.pop(); }),
        ];
        for (name, f) in fixed {
            let mut d = real.clone();
            f(&mut d);
            assert!(!t.send(with(&ix, d.serialize().unwrap()), &[]).reached_pool, "{token}: {name}");
        }
        let mut d = real.clone();
        let entry = &mut d.deposits[0];
        (entry.owner_utxo_hash, entry.amount, entry.encrypted.salt) = ([0xfe; 32], 7, [0xfe; 16]);
        entry.encrypted.tx_viewing_pk[1..].fill(0x7e);
        entry.encrypted.ciphertext.fill(0xfe);
        assert!(t.send(with(&ix, d.serialize().unwrap()), &[]).reached_pool);
    }
}
