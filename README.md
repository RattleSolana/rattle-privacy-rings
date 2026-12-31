# Rattle Ring

A ring for private SOL and USDC payments on Solana, built on Helius's
[Privacy Rings](https://github.com/helius-labs/privacy-rings). Its on-chain
program is written in [Rattle](https://github.com/RattleSolana/rattlec), and
the rules it goes by are proved with Z3 on every build.

**It runs on devnet, with test money only, and nobody outside has audited it.**

This repository is the part that everyone's privacy depends on alike: the
program, what is proved about it, and what you need to check both. The wallet
app and the relayers that people use it with aren't here, and aren't open
source. [spec.md](spec.md) says what that means for what you can check.

## See it work

Three transactions on devnet, made by one of our tests, seconds apart:

1. [A deposit of 0.1 SOL](https://explorer.solana.com/tx/T7oTukTnq23qiuSNR2KJCG6L5TypigFrCwFsqy6Lt2nGcymrmsGU21SiqcqxSmxsh9brD1ZDvtjRUxmsP9WFjf5?cluster=devnet).
   Public: who and how much.
2. [A private payment](https://explorer.solana.com/tx/3DnpDwDxCb8Wc6LV5wS1cykyzt11GPgnUkgdePxho8dh3kBaA52hyfygjWjX2FCFcZL8brwZE6DBjpxv7AScc6u2?cluster=devnet).
   A relayer's account pays the fee. Neither the payer, nor who was paid, nor
   the amount is in it.
3. [A withdrawal of 0.03 SOL](https://explorer.solana.com/tx/3tcVfWubukM27SV5sP7PhhVuzE1urcu4UqDuFnVYi1UAr7WPMMwaRFLPG7K63fQhcufH3jr91oapyv9mVR8Aug7Z?cluster=devnet).
   Public: where to and how much.

They also show the limit of any such ring: when hardly anyone else uses it, you
can guess that the three belong together. It takes many users to hide among.

## What the program does

Helius's pool holds the money and checks the zero-knowledge proofs. It acts for
a ring only when the ring's own program signs. Ours signs only what looks the
same for everyone: every byte that could mark a person must have one fixed
value, and every account must be the one it should be. It has no admin and no
auditor key, so there is nobody who can look inside or stop one person.

* `src/policy.rt`: the rules, with the contracts that Z3 proves for all inputs.
* `src/lib.rt`: walks over the bytes and accounts, asks the rules about each,
  and calls the pool.
* `model/`: a model of how our wallet decides, with proofs that nobody is paid
  twice and no money goes missing in it.
* `tests/`: the compiled program in Solana's VM, with the pool's real program
  as it was on devnet.
* `checks/mutate.py`: puts hundreds of small mistakes into the code, one at a
  time. A proof or a test must notice each.

## Check it yourself

You need Rust, Python 3 and [Z3](https://github.com/Z3Prover/z3) 5.5.0 (for
example `pip install z3-solver==5.5.0.0`), and Rattle at the version that we
use:

```sh
cargo install --locked --git https://github.com/RattleSolana/Rattler --rev f8efa5cf93b88e2f101c328a4d9b0b86a7c4cf69 rattle-cli
```

Then:

```sh
./verify.sh                    # all of it, some 10 minutes on 4 cores
./verify.sh proofs vm devnet   # without the planted mistakes: much shorter
```

`devnet` compares the program that runs on devnet with the one you just built,
byte for byte.

| On devnet | |
|---|---|
| Program | `xws2BnwGLjXQtPvA2Ehd31s9cdFNAJ25C2STyJf1gdF` |
| Upgrade key | `2C3XifNE98rw6bCWnkpCaYHLXVyVunHkGHNjDpgvL36V`. One key, for now |
| SHA-256 of the build | `b37d8d83b606552950b577feb3d84ba460d68be160960659111dda85fa68821b` |

## Before real money

Helius must switch the ring on, an outside audit must be done, and several
people must hold the upgrade key. Whoever controls Helius's pool could take or
freeze what is in it. More in [spec.md](spec.md).

## Licence

[Apache 2.0](LICENSE). [NOTICE](NOTICE) lists what isn't ours. Our wallet and
relayer aren't part of this and have terms of their own.
