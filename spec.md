# What it does, what is proved, and who must be trusted

"The pool" is Helius's program `ring1GaLCuJnkUMVkX2JeZLTTX17wKsV4fZmPVzXANW`.

## The program's rules

All of them are functions in `src/policy.rt` with contracts that Z3 proves on
every build. `src/lib.rt` holds no positions of its own: it asks the policy.

| Id | Rule | Tested by |
|---|---|---|
| R-1 | Only create-config, deposit and transact are ever signed. Never the pool's authority instruction (21), which moves notes without their owner, nor pause or change of owner (9, 10). | `only_three_instructions_are_signed` |
| R-2 | The config is for this program and has no authority. | `config_is_created_once_with_no_authority` |
| R-3 | Every output has the same tag (the ring's id), scheme and length, so payment, change and padding look alike. | `a_transfer_has_no_byte_that_could_name_someone` |
| R-4 | Every transfer uses the anonymous circuit, 2 notes in, 4 out. | `a_transfer_has_no_byte_that_could_name_someone` |
| R-5 | No custom expiry, extra hash, message or published owner. | `what_helius_sdk_writes_by_default_is_refused` |
| R-6 | Nobody but the payer that the instruction names signs it, no account has an unusual writable flag, and a withdrawal goes neither to that payer nor to a token account it owns. | `no_account_flag_can_be_chosen`, `a_withdrawal_never_goes_to_the_fee_payer` |
| R-7 | A deposit has the ring's tag, no ring data and one ciphertext length. | `a_deposit_has_no_byte_that_could_name_the_recipient` |
| R-8 | Length and account count are exact, the pool is the real one, and the ring signs only as its own `ring_auth`. | `lengths_and_accounts_are_exact`, `the_ring_signs_only_to_the_real_pool_as_itself` |
| R-9 | Only the pool's first tree is used, so nobody can mark a note by where it is. | `only_the_pools_first_tree_is_used` |

The bytes a sender may choose are those that must be random or are public
anyway: one-time key (its first byte is fixed), salt, commitments, nullifiers,
ciphertexts, proof, root indexes, and a public deposit or withdrawal amount. The
program can't tell a careless wallet from a careful one there: a wallet could
use its one-time key twice, or put a name in a ciphertext.

## Proved, tested, claimed, trusted

**Proved by Z3, for all inputs:**

* The contracts of `src/policy.rt`, 126 obligations. Among them: any two
  accepted transactions of a kind agree in every byte that isn't free, in every
  account's role and in every flag. Nothing is assumed.
* The contracts of `model/src/rules.rt`, 56 obligations, about a model of our
  wallet. An order that may have happened is never replaced by one that could
  happen as well, an order counts as paid only when its outputs are in the
  tree, and the notes picked cover the payment. The model covers one step at a
  time. It takes as given that the pool spends a note once, and that the wallet
  asks it before each step.

**Tested, not proved:** the loops, memory reads and the call in `src/lib.rt`,
and the compiled bytecode. The tests run in Solana's VM with the pool's real
program and change every byte and account. That the offsets agree with Helius's
own types is tested too. `checks/mutations.allow` lists the planted mistakes
that make no difference, with the reasons.

**Outside this repository:** that our wallet decides as the model
does, and keeps to what is said about wallets and relayers below. We test that,
but the code isn't public.

**Trusted:**

* **Helius's pool.** Whoever holds the pool's upgrade key could
  replace it with a program that pays them. Other Helius keys can pause the
  pool or a ring and raise what a transfer costs. The circuits, their setup and
  the encryption are Helius's too.
* **Whoever can upgrade this program.** They couldn't take notes, which need
  their owner's secret as well, but could freeze them or drop the privacy
  rules. Today that is one key.
* **Rattle's compiler and Z3,** for what is proved.

## What each party can learn

| Party | Learns |
|---|---|
| Anyone, from the chain | Each deposit's account and amount, and each withdrawal's amount and destination. That a private payment happened, when, and which relayer sent it. Not who paid whom inside the ring, or how much. Equal amounts in and out can be matched |
| The relayer that sends a payment | The payer's network address, the time, and a withdrawal's public side. Not who is paid privately, or how much |
| The relayer that gives the wallet its history | The wallet's network address and when it is open, and by its questions roughly when it pays. If it lies, it can find out more, above all about a wallet that was just restored from its words |
| One relayer that does both, or two that work together | Both of these, and that they belong together |
| The relayer's indexer, for most of them Helius's | The same requests, from the relayer's network address |
| The wallet's Solana server | The network address, when the wallet is open, and what its public account does |
| Someone who is paid | Their amount and the transaction. Not who else was paid, or from the chain who paid |

**Privacy depends on the number of users.** With few of them, payments are
easier to link.

A relayer needs no trust with money. It can refuse or delay a payment, but not
change it: the proof covers the recipient, the amount and the fee.

Found a mistake that could hurt someone? Please tell us in private, not in an
issue: "Report a vulnerability", under this repository's "Security" tab.
