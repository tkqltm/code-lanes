"""가짜 AI 도구의 몸. tests/setup_e2e.rs 만 부른다.

진짜 도구가 설정 파일에 하는 일 가운데 설치 · 지우기가 조심해야 하는 것을 그대로 따라 한다.
시험 자리($FAKE_ROOT) 밖에는 아무것도 쓰지 않는다. $FAKE_FAIL 에 `도구:동작` 이 있으면 아무것도 안 하고 1,
$FAKE_CRASH 에 있으면 파일을 쓴 뒤 부른 쪽(code-lanes)을 죽인다.
"""

import json
import os
import signal
import sys

ROOT = os.path.realpath(os.environ["FAKE_ROOT"])
HOME = os.environ["HOME"]


def inside(path):
    """시험 자리 밖이면 쓰지 않고 끝낸다(진짜 설정을 건드리지 않게)."""
    if not os.path.realpath(path).startswith(ROOT + os.sep):
        sys.exit(97)
    return path


def read(path):
    try:
        with open(path, "rb") as f:
            return f.read().decode("utf-8")
    except FileNotFoundError:
        return None


def write(path, text, new_mode=None):
    """제자리에 쓴다(링크는 그대로, 있던 파일의 권한도 그대로)."""
    inside(path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    existed = os.path.exists(path)
    with open(path, "wb") as f:
        f.write(text.encode("utf-8"))
    if new_mode is not None and not existed:
        os.chmod(path, new_mode)


def load(path):
    text = read(path)
    return json.loads(text.lstrip("\ufeff")) if text and text.strip() else {}


def done(key, args):
    """파일을 고친 뒤 — 시킨 때에는 code-lanes 를 죽인다."""
    if key in os.environ.get("FAKE_CRASH", "").split():
        os.kill(os.getppid(), signal.SIGKILL)
    sys.exit(0)


def option(args, name):
    return args[args.index(name) + 1] if name in args else None


# ---- Claude: 전역 파일 · 같은 이름 add 는 실패 · project 는 지금 폴더의 .mcp.json ----


def claude_file(scope):
    if scope == "project":
        return os.path.join(os.getcwd(), ".mcp.json")
    moved = os.environ.get("CLAUDE_CONFIG_DIR")
    folder = moved or os.path.join(HOME, ".claude")
    config = os.path.join(folder, ".config.json")
    if os.path.isfile(config):
        return config
    return os.path.join(moved or HOME, ".claude.json")


def claude(verb, args):
    path = claude_file(option(args, "--scope"))
    data = load(path)
    servers = data.get("mcpServers", {})
    if verb == "add":
        if "code-lanes" in servers:
            print("MCP server code-lanes already exists", file=sys.stderr)
            sys.exit(1)
        command = args[args.index("--") + 1 :]
        data.setdefault("mcpServers", {})["code-lanes"] = {"type": "stdio", "command": command[0], "args": command[1:], "env": {}}
    else:
        if "code-lanes" not in servers:
            sys.exit(1)
        del servers["code-lanes"]
    write(path, json.dumps(data, indent=2, ensure_ascii=False), 0o600)


# ---- Codex: TOML 덩이를 덧붙임 · 0600 · CRLF 를 LF 로 · BOM 지움 · 같은 이름은 표와 하위 표를 갈아 끼움 ----


def codex_file():
    return os.path.join(os.environ.get("CODEX_HOME") or os.path.join(HOME, ".codex"), "config.toml")


def ours(line):
    head = line.strip()
    return head.startswith("[mcp_servers.code-lanes]") or head.startswith("[mcp_servers.code-lanes.")


def without_code_lanes(text):
    """(우리 표를 뺀 글, 있었는가). add 가 앞에 넣은 빈 줄 하나도 함께 뺀다."""
    kept, skipping, found = [], False, False
    for line in text.splitlines(keepends=True):
        if line.strip().startswith("["):
            skipping = ours(line)
            if skipping and not found:
                found = True
                if kept and not kept[-1].strip():
                    kept.pop()
        if not skipping:
            kept.append(line)
    return "".join(kept), found


def codex(verb, args):
    path = codex_file()
    text = read(path)
    if verb == "get":
        sys.exit(0 if text and without_code_lanes(text)[1] else 1)
    if verb == "add":
        body = (text or "").lstrip("\ufeff").replace("\r\n", "\n")
        if body and not body.endswith("\n"):
            body += "\n"
        body = without_code_lanes(body)[0]
        command = args[args.index("--") + 1 :]
        table = "[mcp_servers.code-lanes]\ncommand = %s\nargs = %s\n" % (json.dumps(command[0]), json.dumps(command[1:]))
        pairs = [args[i + 1].split("=", 1) for i, a in enumerate(args[: args.index("--")]) if a == "--env"]
        if pairs:
            table += "\n[mcp_servers.code-lanes.env]\n" + "".join("%s = %s\n" % (k, json.dumps(v)) for k, v in pairs)
        write(path, body + ("\n" if body else "") + table)
    else:
        rest, found = without_code_lanes(text or "")
        if not found:
            sys.exit(0)
        write(path, rest)
    os.chmod(path, 0o600)


# ---- Gemini: 2칸으로 다시 쓰고 끝 줄바꿈 없음 · 새 파일로 이름 바꿈 · mcpServers 의 $ 를 펼침 ----


def expand(value):
    if isinstance(value, str):
        return os.path.expandvars(value)
    if isinstance(value, list):
        return [expand(v) for v in value]
    if isinstance(value, dict):
        return {k: expand(v) for k, v in value.items()}
    return value


def gemini(verb, args):
    if option(args, "--scope") == "project":
        base = os.getcwd()
    else:
        base = os.environ.get("GEMINI_CLI_HOME") or HOME
    path = os.path.join(base, ".gemini", "settings.json")
    data = load(path)
    if verb == "remove" and "code-lanes" not in data.get("mcpServers", {}):
        sys.exit(0)
    servers = expand(data.get("mcpServers", {}))
    if verb == "add":
        at = args.index("code-lanes")
        servers["code-lanes"] = {"command": args[at + 1], "args": args[at + 2 :]}
    else:
        del servers["code-lanes"]
    data["mcpServers"] = servers
    inside(path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    os.umask(0o022)
    with open(path + ".new", "w", encoding="utf-8") as f:
        f.write(json.dumps(data, indent=2, ensure_ascii=False))
    os.replace(path + ".new", path)


# ---- OpenCode: 1.x 는 늘 전역 · 2.x 는 --global 이 없으면 지금 폴더. 빼기 명령은 없다 ----


def version():
    return os.environ.get("FAKE_OPENCODE_VERSION", "1.19.6")


def opencode(verb, args):
    major = int(version().split(".")[0])
    config = os.path.join(os.environ.get("XDG_CONFIG_HOME") or os.path.join(HOME, ".config"), "opencode")
    folder = config if major == 1 or "--global" in args else os.getcwd()
    path = os.path.join(folder, "opencode.json")
    if not os.path.exists(path) and major == 1:
        path = os.path.join(folder, "opencode.jsonc")
    text = read(path)
    data = json.loads(text) if text else {}
    # 1.x 는 없으면 `$schema` 를 맨 앞에 넣는다(있던 파일에도). 2.x 는 안 넣는다(12-15 직접)
    if major == 1 and "$schema" not in data:
        data = {"$schema": "https://opencode.ai/config.json", **data}
    holder = data.setdefault("mcp", {})
    if major > 1:
        holder = holder.setdefault("servers", {})
    holder["code-lanes"] = {"type": "local", "command": args[args.index("--") + 1 :]}
    write(path, json.dumps(data, indent=2) + ("\n" if text else ""))


def main():
    tool, args = sys.argv[1], sys.argv[2:]
    if args == ["--version"]:
        print(version())
        return
    verb = args[1]
    key = "%s:%s" % (tool, verb)
    if key in os.environ.get("FAKE_FAIL", "").split():
        sys.exit(1)
    {"claude": claude, "codex": codex, "gemini": gemini, "opencode": opencode}[tool](verb, args)
    done(key, args)


if __name__ == "__main__":
    main()
