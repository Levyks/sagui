"""How each agent worked, from its transcript: python effort.py <task>=<transcript.jsonl> ..."""
import collections, json, re, sys

for arg in sys.argv[1:]:
    task, path = arg.split("=", 1)
    tools, files, images, outside, out = collections.Counter(), collections.Counter(), 0, set(), 0
    for line in open(path, encoding="utf8", errors="replace"):
        try:
            message = json.loads(line).get("message") or {}
        except json.JSONDecodeError:
            continue
        if message.get("role") != "assistant" or not isinstance(message.get("content"), list):
            continue
        for part in message["content"]:
            if part.get("type") != "tool_use":
                continue
            tools[part["name"]] += 1
            text = json.dumps(part["input"]).replace("\\\\", "/")
            images += part["name"] == "Read" and ".png" in text
            for f in re.findall(r"(?:docs/[\w.-]+\.md|README\.md|examples/[\w/]+\.rs|crates/[\w/-]+\.rs)", text):
                files[f] += 1
            for p in re.findall(r"[A-Za-z]:/[^\s\"'|;)*]+|/c/[^\s\"'|;)*]+", text):
                if "scratchpad/bench" not in p:
                    outside.add(p)
    kinds = collections.Counter("docs" if f.startswith(("docs", "README")) else "examples" if "example" in f else "source" for f in files)
    print(json.dumps({"task": task, "tools": dict(tools), "pictures": images, "read": dict(kinds), "outside": sorted(outside)[:5]}))
    print("   ", ", ".join(f for f, _ in files.most_common(14)))
