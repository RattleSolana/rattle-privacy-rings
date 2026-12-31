#!/usr/bin/env python3
"""Changes every number and operator in the Rattle sources, one at a time, and
says which changes nothing noticed.

  mutate.py prove <project> <file.rt>   a proof or the compiler must fail
  mutate.py vm    <project> <file.rt>   else a test in Solana's VM must fail

Contracts are left alone: they are what the code is held to. A change that
makes no difference to what the program does is listed, with the reason, in
checks/mutations.allow. A line there that no longer matches fails the check.

Functions whose one contract is `ensures always { result }` are theorems about
the others. They are left alone too: they aren't run, and a weaker theorem is
still true, so changing one says nothing about the code.
"""
import concurrent.futures as cf, os, re, shutil, subprocess, sys, tempfile

SWAPS = {"<": ["<="], "<=": ["<"], ">": [">="], ">=": [">"], "==": ["!="], "!=": ["=="], "&&": ["||"], "||": ["&&"],
         "+": ["-"], "-": ["+"], "*": ["+"], "%": ["/"], "true": ["false"], "false": ["true"]}
TOKEN = re.compile(r"0x[0-9a-fA-F_]+|\b\d[\d_]*\b|&&|\|\||<=|>=|==|!=|->|\+=|<|>|\+|-|\*|%|\btrue\b|\bfalse\b|!")


def code_spans(text):
    """Parts that are code: no comments, contracts, strings, or signatures."""
    skip = [m.span() for m in re.finditer(r"//[^\n]*|b?\"(?:\\.|[^\"\\])*\"|#!?\[[^\]]*\]", text)]
    for m in re.finditer(r"\b(ensures|requires)\b[^{]*\{", text):
        depth, i = 1, m.end()
        while depth:
            depth += {"{": 1, "}": -1}.get(text[i], 0)
            i += 1
        skip.append((m.start(), i))
    for m in re.finditer(r"\bfn \w+\([^)]*\) -> bool\s+ensures always \{ result \}\s*\{", text):
        depth, i = 1, m.end()
        while depth:
            depth += {"{": 1, "}": -1}.get(text[i], 0)
            i += 1
        skip.append((m.start(), i))
    skip += [m.span() for m in re.finditer(r"\bfn \w+\([^)]*\)(?:\s*->\s*\w+)?", text)]
    return skip


def mutants(text):
    skip = code_spans(text)
    for m in TOKEN.finditer(text):
        if any(a <= m.start() < b for a, b in skip):
            continue
        t = m.group()
        if t in ("->", "+=") or t == "*" and text[m.end()].isspace() is False:
            continue
        if t == "!":
            new = [""]
        elif t[0].isdigit():
            n = int(t.replace("_", ""), 0)
            new = [str(n + 1)] + ([str(n - 1)] if n else [])
        else:
            new = SWAPS[t]
        for n in new:
            line = text.count("\n", 0, m.start()) + 1
            start = text.rfind("\n", 0, m.start()) + 1
            yield line, m.start() - start, t, n, text[:m.start()] + n + text[m.end():]


# Mistakes that no change of one number or operator makes.
BY_HAND = {"src/lib.rt": [
    ("if !cpi::is_program(a, pool_id()) {", "if !a.executable {"),
    ("if a.data_len >= policy::token_owner_at() + 32", "if a.data_len >= policy::token_owner_at() + 32 && a.data_len <= 176"),
    ("if a.data_len >= policy::token_owner_at() + 32", "if a.data_len >= policy::token_owner_at() + 32 && load_u8(a as u64 + 44) == 0xd7"),
]}


def by_hand(text, name):
    for old, new in BY_HAND.get(name, []):
        if text.count(old) != 1:
            sys.exit(f"no longer fits {name}: {old}")
        yield text.count("\n", 0, text.index(old)) + 1, 0, old, new, text.replace(old, new)


def allowed(path, name):
    rules = []
    for line in open(path):
        if line.strip() and not line.startswith("#"):
            file, code, change, why = [p.strip() for p in line.split(" ;; ")]
            if file == name:
                rules.append((code, change, why))
    return rules


def main():
    mode, project, name = sys.argv[1:4]
    root = os.environ.get("ROOT") or os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    source = os.path.join(root, project, "src", name)
    text = open(source).read()
    rules = allowed(os.path.join(root, "checks", "mutations.allow"), os.path.normpath(os.path.join(project, name)))
    work = tempfile.mkdtemp(prefix="mutate-")
    tests = [os.path.join(root, t) for t in os.environ.get("VM_TESTS", "").split()]

    def survives(job):
        i, (line, col, old, new, mutated) = job
        d = os.path.join(work, str(i))
        shutil.copytree(os.path.join(root, project, "src"), os.path.join(d, "src"))
        shutil.copy(os.path.join(root, project, "Rattle.toml"), d)
        open(os.path.join(d, "src", name), "w").write(mutated)
        try:
            built = subprocess.run(["rattle", "build", "--quiet"], cwd=d, capture_output=True, timeout=300)
            if built.returncode:
                return None
            if mode == "vm":
                so = [f for f in os.listdir(os.path.join(d, "target/deploy")) if f.endswith(".so")][0]
                env = dict(os.environ, RATTLE_PROGRAM=os.path.join(d, "target/deploy", so))
                for test in tests:
                    for only in (["--skip", "no_byte"], ["no_byte"]):
                        try:
                            if subprocess.run([test, *only], cwd=os.path.join(root, "tests"), env=env, capture_output=True, timeout=600).returncode:
                                return None
                        except subprocess.TimeoutExpired:
                            return None
            return line, col, old, new
        finally:
            shutil.rmtree(d, ignore_errors=True)

    # A test that fails anyway notices nothing.
    if not survives(("whole", (0, 0, "", "", text))):
        sys.exit(f"{project}/src/{name} must pass first as it is")
    jobs = list(enumerate([*mutants(text), *by_hand(text, os.path.normpath(os.path.join(project, "src", name)))]))
    with cf.ThreadPoolExecutor(os.cpu_count()) as pool:
        alive = [s for s in pool.map(survives, jobs) if s]
    shutil.rmtree(work, ignore_errors=True)
    lines, used, bad = text.split("\n"), set(), 0
    for line, col, old, new in alive:
        code = lines[line - 1].strip()
        hit = [i for i, (c, change, _) in enumerate(rules) if c == code and change in (f"{old} -> {new}", "any")]
        used.update(hit)
        if not hit:
            bad += 1
            print(f"NOT NOTICED {project}/src/{name}:{line}:{col + 1}: {old} -> {new or 'nothing'}\n    {code}")
    for i, (code, change, _) in enumerate(rules):
        if i not in used:
            bad += 1
            print(f"NO LONGER NEEDED in mutations.allow: {code} ;; {change}")
    print(f"{project}/src/{name}: {len(jobs)} changes, {len(jobs) - len(alive)} noticed, {len(alive)} make no difference and are explained" if not bad else f"{project}/src/{name}: {len(jobs)} changes, {bad} problems")
    sys.exit(bad > 0)


main()
