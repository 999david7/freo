#!/usr/bin/env python3
"""Counts the productive lines of the SolidWork kernel (method: docs/KERNEL_STATUS.md).

    python3 tools/kernel_loc.py                 table per area
    python3 tools/kernel_loc.py --files         table per file as well
    python3 tools/kernel_loc.py --dead          list the unused items that are not counted
    python3 tools/kernel_loc.py --write         update the generated block in docs/KERNEL_STATUS.md
    python3 tools/kernel_loc.py --root DIR      count another checkout with the same method

A line counts when it holds code after comments are removed. Test code (`#[cfg(test)]`) and
everything rustc's dead-code analysis cannot reach from the shipped programs is left out.
"""
import argparse, json, os, re, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
PROGRAMS = ["src/main.rs", "src/bin/solidwork-cli.rs", "src/bin/solidwork-mcp.rs"]
IDENT = re.compile(r"[A-Za-z_0-9]")


def mask(src):
    """The source with comments and the contents of literals blanked, and with comments only
    blanked. Both keep every line break, so line numbers stay valid."""
    code, text = list(src), list(src)
    i, n = 0, len(src)

    def blank(buf, a, b):
        for k in range(a, b):
            if buf[k] != "\n":
                buf[k] = " "

    while i < n:
        c = src[i]
        if src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            blank(code, i, j), blank(text, i, j)
            i = j
        elif src.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if src.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif src.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            blank(code, i, j), blank(text, i, j)
            i = j
        elif c in "rb" and (i == 0 or not IDENT.match(src[i - 1])) and (m := re.compile(r'b?r(#*)"').match(src, i)):
            end = src.find('"' + m.group(1), m.end())
            j = n if end < 0 else end + 1 + len(m.group(1))
            blank(code, i, j)
            i = j
        elif c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            blank(code, i, min(j + 1, n))
            i = j + 1
        elif c == "'" and (m := re.compile(r"'(\\(u\{[^}]*\}|x..|.)|[^\\'])'", re.S).match(src, i)):
            blank(code, i, m.end())
            i = m.end()
        else:
            i += 1
    return "".join(code), "".join(text)


def item_end(code, pos):
    """Offset just past the item, field or variant that starts at `pos`."""
    depth = 0
    for k in range(pos, len(code)):
        c = code[k]
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
            if depth < 0:
                return k
            if depth == 0 and c == "}":
                return k + 1
        elif depth == 0 and c in ";,":
            return k + 1
    return len(code)


def test_lines(code):
    """Lines of `#[cfg(test)]` items, and the modules such an item declares in another file."""
    lines, modules = set(), []
    for m in re.finditer(r"#\[cfg\(test\)\]", code):
        end = item_end(code, m.end() + len(re.match(r"(\s*#\[[^\]]*\])*", code[m.end():]).group(0)))
        lines.update(range(code.count("\n", 0, m.start()) + 1, code.count("\n", 0, end) + 2))
        if d := re.match(r"\s*mod\s+(\w+)\s*;", code[m.end():end]):
            modules.append(d.group(1))
    return lines, modules


def unused(root):
    """{file: [(first line, last line, message)]} from rustc's dead-code analysis.

    The library exports everything, so rustc cannot tell what nobody calls. A generated crate
    holds the library's modules and the shipped programs as private modules of one binary;
    there, whatever `main` does not reach is reported."""
    pkg = os.path.join(root, "target", "kernel-usage")
    os.makedirs(os.path.join(pkg, "src"), exist_ok=True)
    manifest = open(os.path.join(root, "Cargo.toml")).read()
    manifest = re.sub(r'(?m)^\[lib\]\nname = "freo"\n', "", manifest)
    manifest = manifest.replace('default-run = "solidwork"\n', "autobins = false\nbuild = false\n", 1)
    manifest = re.sub(r"(?ms)^\[build-dependencies\]\n.*?(?=^\[|^#)", "", manifest)
    manifest = manifest.replace('name = "solidwork"', 'name = "kernel-usage"', 1)
    manifest = re.sub(r'(?m)^members = .*$', "members = [\".\"]", manifest)
    manifest = manifest.replace('path = "vendor/', f'path = "{root}/vendor/')
    manifest = manifest.replace("[lints]", '[[bin]]\nname = "kernel-usage"\npath = "src/main.rs"\n\n[lints]', 1)
    write(os.path.join(pkg, "Cargo.toml"), manifest)
    write(os.path.join(pkg, "Cargo.lock"), open(os.path.join(root, "Cargo.lock")).read(), only_new=True)
    main = ["extern crate self as freo;"]
    for name in re.findall(r"(?m)^pub mod (\w+);", open(os.path.join(root, "src/lib.rs")).read()):
        path = next(p for p in (f"{root}/src/{name}.rs", f"{root}/src/{name}/mod.rs") if os.path.exists(p))
        main.append(f'#[path = "{path}"]\nmod {name};')
    calls = []
    for k, prog in enumerate(p for p in PROGRAMS if os.path.exists(os.path.join(root, p))):
        text = open(os.path.join(root, prog)).read()
        text = re.sub(r"(?m)^#!\[.*\]$", "", text)
        text = re.sub(r"(?m)^fn main\(\)", "pub fn main()", text)
        sub = os.path.join(root, os.path.splitext(prog)[0])
        text = re.sub(r'(?m)^#\[path = "[^"]*"\]\n(?=mod )', "", text)
        text = re.sub(r"(?m)^mod (\w+);", lambda m: f'#[path = "{sub}/{m.group(1)}.rs"]\nmod {m.group(1)};', text)
        write(os.path.join(pkg, "src", f"program{k}.rs"), text)
        main.append(f"mod program{k};")
        calls.append(f"    let _ = program{k}::main();")
    write(os.path.join(pkg, "src", "main.rs"), "\n".join(main) + "\n\nfn main() {\n" + "\n".join(calls) + "\n}\n")
    env = dict(os.environ, CARGO_TARGET_DIR=os.path.join(pkg, "target"))
    run = subprocess.run(
        ["cargo", "rustc", "--profile", "check", "--message-format", "json", "--manifest-path",
         os.path.join(pkg, "Cargo.toml"), "--", "--force-warn", "dead_code"],
        capture_output=True, text=True, env=env, cwd=pkg)
    if run.returncode:
        errors = [m["message"]["rendered"] for m in map(json.loads, run.stdout.splitlines())
                  if m.get("reason") == "compiler-message" and m["message"]["level"] == "error"]
        sys.exit("the usage check does not build:\n" + ("\n".join(errors) or run.stderr[-4000:]))
    found = {}
    for line in run.stdout.splitlines():
        msg = json.loads(line)
        if msg.get("reason") != "compiler-message":
            continue
        msg = msg["message"]
        if (msg.get("code") or {}).get("code") != "dead_code":
            continue
        for span in msg["spans"]:
            if span["is_primary"]:
                path = os.path.realpath(os.path.join(pkg, span["file_name"]))
                name = span["text"][0]["text"][span["column_start"] - 1:span["column_end"] - 1]
                found.setdefault(path, []).append((span["line_start"], span["column_start"], name, msg["message"]))
    return found


def write(path, text, only_new=False):
    if os.path.exists(path) and (only_new or open(path).read() == text):
        return
    with open(path, "w") as f:
        f.write(text)


def count(path, dead):
    src = open(path, encoding="utf-8").read()
    code, text = mask(src)
    lines = text.split("\n")
    tests, _ = test_lines(code)
    starts = [0]
    for l in code.split("\n"):
        starts.append(starts[-1] + len(l) + 1)
    unused_lines, items = set(), []
    for line, col, name, message in dead:
        if line in tests:
            continue
        end = code.count("\n", 0, item_end(code, starts[line - 1] + col - 1)) + 1
        unused_lines.update(range(line, end + 1))
        items.append((line, name, end - line + 1, message))
    has_code = {k + 1 for k, l in enumerate(lines) if l.strip()}
    return {
        "productive": len(has_code - tests - unused_lines),
        "unused": len((has_code & unused_lines) - tests),
        "test": len(has_code & tests),
        "tests": len(re.findall(r"#\[test\]", code)),
        "physical": src.count("\n"),
        "items": items,
    }


def expand(root, patterns):
    files = []
    for p in patterns:
        full = os.path.join(root, p)
        if os.path.isdir(full):
            for d, _, names in os.walk(full):
                files += [os.path.join(d, n) for n in names if n.endswith(".rs")]
        elif os.path.exists(full):
            files.append(full)
    return sorted(files)


def num(n):
    return f"{n:,}".replace(",", ".")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--root", default=os.path.dirname(HERE))
    ap.add_argument("--files", action="store_true")
    ap.add_argument("--dead", action="store_true")
    ap.add_argument("--write", action="store_true")
    args = ap.parse_args()
    root = os.path.realpath(args.root)
    spec = json.load(open(os.path.join(HERE, "kernel_areas.json")))
    dead = unused(root)
    seen, rows, total = {}, [], {"productive": 0, "unused": 0, "test": 0, "tests": 0, "physical": 0}
    for area in spec["areas"]:
        files = expand(root, area["files"])
        part = dict.fromkeys(total, 0)
        for f in files:
            if f in seen:
                sys.exit(f"{f} is in two areas: {seen[f]} and {area['name']}")
            seen[f] = area["name"]
            r = count(f, dead.get(f, []))
            rel = os.path.relpath(f, root)
            for k in part:
                part[k] += r[k]
                total[k] += r[k]
            if args.files:
                print(f"{r['productive']:>7} {r['unused']:>6} unused {r['test']:>6} test  {rel}")
            if args.dead:
                for line, name, size, message in r["items"]:
                    print(f"{rel}:{line}: {name} ({size} lines): {message}")
        rows.append((area, part))
    missing = [f for f in expand(root, ["src/kernel"]) if f not in seen]
    if missing:
        sys.exit("kernel files without an area: " + ", ".join(os.path.relpath(f, root) for f in missing))
    out = ["| Bereich | Produktive Zeilen | Fertig implementiert | Getestet | Offene Arbeit |", "|---|---:|---|---|---|"]
    for area, p in rows:
        tested = f"{p['tests']} Modultests" + (f"; {area['tests']}" if area.get("tests") else "")
        out.append(f"| {area['name']} | {num(p['productive'])} | {area['done']} | {tested} | {area['open']} |")
    out.append(f"| **Summe** | **{num(total['productive'])}** | | {total['tests']} Modultests | Ziel {num(spec['target'])} ({100 * total['productive'] / spec['target']:.1f} %) |")
    out += ["", f"Nicht gezählt: {num(total['unused'])} Zeilen unbenutzter Code, {num(total['test'])} Zeilen Testcode in denselben Dateien. Physische Zeilen der Dateien: {num(total['physical'])}."]
    table = "\n".join(out)
    if args.write:
        doc = os.path.join(root, "docs", "KERNEL_STATUS.md")
        text = open(doc, encoding="utf-8").read()
        begin, end = "<!-- kernel_loc:begin -->", "<!-- kernel_loc:end -->"
        head, rest = text.split(begin)
        write(doc, head + begin + "\n" + table + "\n" + end + rest.split(end)[1])
    print(table)


if __name__ == "__main__":
    main()
