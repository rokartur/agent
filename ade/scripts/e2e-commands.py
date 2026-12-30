#!/usr/bin/env python3
"""Writes ade/src/e2e/commands.rs: the host's commands by name, for the end to end tests' `invoke`.

    python3 ade/scripts/e2e-commands.py

The names are in ade/src/e2e/commands.txt, one path under ade/host/src a line. Each function's parameters are read from
its source: the app, its state and the calling window come from the running app, the others from the call's arguments.
"""
import pathlib
import re

ADE = pathlib.Path(__file__).resolve().parent.parent
HOST = ADE / "host/src"


def parameters(text: str) -> list[str]:
    text = re.sub(r"//[^\n]*", "", text)
    parts, depth, start = [], 0, 0
    for at, char in enumerate(text):
        if char in "<([{":
            depth += 1
        elif char in ">)]}" and text[at - 1] != "-":
            depth -= 1
        elif char == "," and depth == 0:
            parts.append(text[start:at])
            start = at + 1
    return [part.strip() for part in [*parts, text[start:]] if part.strip()]


def find(path: str):
    *module, name = path.split("::")
    folder = HOST.joinpath(*module)
    candidates = [folder.with_suffix(".rs"), folder / "mod.rs", HOST / f"{'_'.join(module)}.rs", *sorted(folder.rglob("*.rs"))] if module else [HOST / "lib.rs"]
    head = re.compile(r"^pub (async )?fn " + name + r"(?:<[^>]*>)?\(", re.M)
    for file in candidates:
        if not file.is_file():
            continue
        text = file.read_text()
        found = head.search(text)
        if not found:
            continue
        depth, end = 1, found.end()
        while depth:
            depth += {"(": 1, ")": -1}.get(text[end], 0)
            end += 1
        gated = re.search(r"#\[cfg\(([^\n]*)\)\]\n(?:#\[[^\n]*\]\n|///[^\n]*\n)*$", text[: found.start()])
        returns = text[end : text.index("{", end)]
        inner = file.relative_to(HOST).with_suffix("").parts
        inner = [part for part in inner if part not in ("mod", "lib")]
        return bool(found[1]), parameters(text[found.end() : end - 1]), returns, gated and gated[1], "::".join([*inner, name])
    return None


def main() -> None:
    arms, missing = [], []
    for path in (ADE / "src/e2e/commands.txt").read_text().split():
        found = find(path)
        if not found:
            missing.append(path)
            continue
        is_async, params, returns, gate, _ = found
        given = []
        for param in params:
            param = re.sub(r"^(?:\s*(?://[^\n]*|#\[[^\n]*\])\n)*", "", param).strip()
            if ":" not in param:
                raise SystemExit(f"{path}: cannot read {param!r} of {params}")
            name, kind = (part.strip() for part in param.removeprefix("mut ").split(":", 1))
            name = name.removeprefix("mut ").lstrip("_")
            if re.fullmatch(r"&?(crate::shell::)?AppHandle", kind):
                given.append("&app" if kind[0] == "&" else "app.clone()")
            elif re.match(r"(?:crate::shell::)?State<", kind):
                given.append("app.state()")
            elif re.fullmatch(r"&?(crate::shell::)?Window", kind):
                given.append("&window" if kind[0] == "&" else "window")
            elif kind == "Channel<DictationEvent>":
                given.append("super::heard(&args)")
            elif re.match(r"(?:\w+::)*Channel<", kind):
                # No test reads one: it listens to the window that has the channel.
                given.append("Channel::new(|_| true)")
            else:
                camel = re.sub(r"_(\w)", lambda match: match[1].upper(), name)
                owned = {"&str": "::<String>", "&[": "::<Vec<_>>"}.get(kind if kind == "&str" else kind[:2], "")
                value = f'arg{owned}(&args, "{camel}")?'
                given.append(f"&{value}" if kind[0] == "&" else value)
        call = f"ade_host::{path}({', '.join(given)})" + (".await" if is_async else "")
        call = f"answer({call}.map_err(|error| error.to_string())?)" if "Result<" in returns.split("where")[0] else f"answer({call})"
        gate = f"        #[cfg({gate})]\n" if gate else ""
        arms.append(f'{gate}        "{path.split("::")[-1]}" => {call},\n')
    (ADE / "src/e2e/commands.rs").write_text(
        "// Written by scripts/e2e-commands.py from commands.txt: do not edit.\n"
        "use ade_host::shell::{AppHandle, Channel};\nuse serde_json::Value;\n\nuse super::{answer, arg};\n\n"
        "#[rustfmt::skip]\n#[allow(unused_variables)]\n"
        "pub async fn invoke(app: AppHandle, label: &str, command: &str, args: Value) -> Result<Value, String> {\n"
        "    let window = app.caller(label);\n    match command {\n" + "".join(arms) + '        _ => Err(format!("no command {command}")),\n    }\n}\n'
    )
    print(f"{len(arms)} commands" + (f"; not in the host: {', '.join(missing)}" if missing else ""))


main()
