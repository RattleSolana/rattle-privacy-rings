#!/usr/bin/env bash
# Checks the program and says how each check went. Exits 0 only if all pass.
#
#   ./verify.sh               all of them
#   ./verify.sh proofs vm     only these
#
#   proofs     Z3 proves every contract, and two builds are the same program,
#              which is the one in checks/versions
#   vm         the program in Solana's VM, with the pool's real program
#   mutations  a proof or a test notices small mistakes in the code
#   devnet     the program on devnet is the one built here
set -euo pipefail
cd "$(dirname "$0")"; export ROOT=$PWD
pin() { grep "^$1 " checks/versions | cut -d' ' -f"$2"; }

proofs() (
  [ "$(z3 --version | cut -d' ' -f3)" = "$(pin z3 2)" ] || { echo "this is another Z3 than $(pin z3 2)"; exit 1; }
  for project in . model; do
    cd "$ROOT/$project"; want=$(grep "^proofs $project " "$ROOT/checks/versions" | cut -d' ' -f3)
    out=$(rattle build 2>&1) || { echo "$out"; exit 1; }; echo "$out"
    got=$(sed -nE 's/^([0-9]+) source obligations checked with Z3 .*/\1/p' <<<"$out")
    [ "$got" = "$want" ] || { echo "$project: $got proved, expected $want"; exit 1; }
  done
  cd "$ROOT"; touch src/*.rt
  for _ in 1 2; do
    rattle build --quiet
    is=$(python3 -I -c 'import hashlib; print(hashlib.sha256(open("target/deploy/rattle-ring.so", "rb").read()).hexdigest())')
    [ "$is" = "$(pin program 2)" ] || { echo "this build is $is, and the program is $(pin program 2)"; exit 1; }
    touch src/*.rt
  done
)
vm() ( rattle build --quiet; cd tests; cargo test --locked --release )
mutations() (
  python3 checks/mutate.py prove . policy.rt
  python3 checks/mutate.py prove model rules.rt
  rattle build --quiet
  bins=$(cd tests && cargo test --locked --release --no-run --message-format=json --test policy --test layout 2>/dev/null |
    python3 -I -c 'import json,sys; [print(m["executable"]) for m in map(json.loads, sys.stdin) if m.get("executable")]')
  VM_TESTS=$(python3 -I -c 'import os,sys; print(*[os.path.relpath(b, sys.argv[1]) for b in sys.argv[2:]])' "$ROOT" $bins) python3 checks/mutate.py vm . lib.rt
)
devnet() ( rattle verify "$(pin live 2)" --cluster devnet )

# Each check runs in a bash of its own: inside an `if`, bash would go on after
# a step that failed.
if [ "${1:-}" = --one ]; then "$2"; exit; fi

failed=0
names=${*:-proofs vm mutations devnet}
for name in $names; do
  case $name in proofs | vm | mutations | devnet) ;; *) echo "no check called $name"; exit 2 ;; esac
  start=$SECONDS; mkdir -p target
  if bash verify.sh --one $name >"target/$name.log" 2>&1; then echo "PASS  $name  $((SECONDS - start)) s"; else
    echo "FAIL  $name  $((SECONDS - start)) s"; tail -n 12 "target/$name.log" | sed 's/^/        /'; failed=1
  fi
done
exit $failed
