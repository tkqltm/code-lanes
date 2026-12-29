// code-lanes for OpenCode (1.x and 2.x). Written by `code-lanes setup`, removed by `code-lanes uninstall`.
// Shows each search or read to `code-lanes-hook assist` and appends its short hint to the tool result.
// It never blocks a tool unless the hook answers {"deny": ...} (strict mode).
import { spawn } from "node:child_process"
import { resolve } from "node:path"

const HOOK = "__CODE_LANES_HOOK__"
const LIMIT_MS = 250
const NAMES = { __proto__: null, bash: "Bash", shell: "Bash", grep: "Grep", glob: "Glob", read: "Read" }
const SEARCHES = ["Bash", "Grep", "Glob"]

// The hook input in the Claude Code shape, or null for tools code-lanes does not watch.
function shape(event, tool, args, directory, session) {
  // code-lanes's own MCP tools keep their OpenCode name (code-lanes_find): the hook knows the session used the map by it.
  const name = NAMES[tool] || (typeof tool === "string" && /^code[-_]lanes_/.test(tool) ? tool : null)
  if (!name || !directory) return null
  const a = args || {}
  const cwd = typeof a.workdir === "string" ? resolve(directory, a.workdir) : directory
  const input = {}
  if (name === "Bash") input.command = a.command
  if (name === "Grep" || name === "Glob") {
    input.pattern = a.pattern
    if (a.path) input.path = resolve(cwd, a.path)
  }
  if (name === "Read") {
    const file = a.filePath ?? a.path
    if (file) input.file_path = resolve(cwd, file)
  }
  return { hook_event_name: event, session_id: session, cwd, tool_name: name, tool_input: input }
}

// Ask code-lanes-hook. Any problem means "say nothing".
function ask(input) {
  return new Promise((done) => {
    let text = ""
    try {
      const child = spawn(HOOK, ["assist", "--agent", "opencode", "--managed"], { stdio: ["pipe", "pipe", "ignore"] })
      const timer = setTimeout(() => {
        child.kill("SIGKILL")
        done({})
      }, LIMIT_MS)
      child.on("error", () => {
        clearTimeout(timer)
        done({})
      })
      child.stdout.on("data", (chunk) => (text += chunk))
      child.on("close", () => {
        clearTimeout(timer)
        try {
          done(JSON.parse(text) || {})
        } catch {
          done({})
        }
      })
      child.stdin.on("error", () => {})
      child.stdin.end(JSON.stringify(input))
    } catch {
      done({})
    }
  })
}

async function answer(event, tool, args, directory, session) {
  try {
    const input = shape(event, tool, args, directory, session)
    if (!input || (event === "PreToolUse" && !SEARCHES.includes(input.tool_name))) return {}
    return await ask(input)
  } catch {
    return {}
  }
}

function append(holder, hint) {
  if (!holder || typeof hint !== "string" || !hint) return
  if (Array.isArray(holder.content)) holder.content.push({ type: "text", text: hint })
  else if (typeof holder.output === "string") holder.output += "\n\n" + hint
}

export default {
  id: "code-lanes",

  // OpenCode 2.x (1.x also calls this, without ctx.tool)
  async setup(ctx) {
    if (!ctx.tool) return
    const directory = async (sessionID) => {
      let timer
      try {
        const session = await Promise.race([ctx.session.get({ sessionID }), new Promise((r) => (timer = setTimeout(r, LIMIT_MS)))])
        return session?.location?.directory ?? ctx.location?.directory
      } catch {
        return ctx.location?.directory
      } finally {
        clearTimeout(timer)
      }
    }
    await ctx.tool.hook("execute.before", async (event) => {
      const got = await answer("PreToolUse", event.tool, event.input, await directory(event.sessionID), event.sessionID)
      if (got.deny) throw new Error(got.deny)
    })
    await ctx.tool.hook("execute.after", async (event) => {
      try {
        const got = await answer("PostToolUse", event.tool, event.input, await directory(event.sessionID), event.sessionID)
        append(event.result, got.hint)
      } catch {}
    })
  },

  // OpenCode 1.x
  async server(input) {
    return {
      "tool.execute.before": async (call, out) => {
        const got = await answer("PreToolUse", call.tool, out?.args, input.directory, call.sessionID)
        if (got.deny) throw new Error(got.deny)
      },
      "tool.execute.after": async (call, out) => {
        try {
          const got = await answer("PostToolUse", call.tool, call.args, input.directory, call.sessionID)
          append(out, got.hint)
        } catch {}
      },
    }
  },
}
