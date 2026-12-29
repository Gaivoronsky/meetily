// Made by Meetily for "Answer coding agents by voice". Its settings replace and remove this file, so do not change it.
// It tells Meetily that a session has finished, has failed or waits for the user. It takes no answer, and nothing in
// DeepSeek Harness waits for it: these events only report. Without Meetily it is silent. For the preview of December 2026:
// https://github.com/deepseek-ai/deepseek-harness/blob/master/docs/subsystems/core.md#agent-events
import { spawn } from "node:child_process"

const COMMAND = []
/** Milliseconds. The next message in the queue, the report of a helper or another plugin can go on with the session by themselves. */
const QUIET = 1000

export default {
  name: "meetily",
  apply(ctx) {
    /** What is told or will be, with its timer or its hook. A hook that is stopped takes its card away. */
    const told = new Map()
    /** The turn of each session that works */
    const turns = new Map()
    /** Helpers that work, with the session that gets their report */
    const helpers = new Map()

    const end = (id) => {
      const { timer, hook } = told.get(id) ?? {}
      told.delete(id)
      clearTimeout(timer)
      hook?.kill()
    }

    const tell = (id, session, input) => {
      end(id)
      // Nobody sits in front of a session without the page, such as one of `dsh headless`, or far away from it
      if (!ctx.get("webServer") || process.env.SSH_CONNECTION || process.env.SSH_TTY) return
      const entry = {}
      entry.timer = setTimeout(() => {
        // An error here would end DeepSeek Harness
        try {
          // The program around the page has a window of its own, and this profile. Its command for the terminal has not:
          // https://github.com/deepseek-ai/deepseek-harness/blob/master/apps/desktop/README.md#terminal-command
          const page = ctx.get("profileContext")?.name !== "desktop"
          const hook = spawn(COMMAND[0], COMMAND.slice(1), { stdio: ["pipe", "ignore", "ignore"] })
          entry.hook = hook
          // Meetily is gone
          hook.on("error", () => {})
          hook.stdin.on("error", () => {})
          hook.on("close", () => { if (told.get(id) === entry) told.delete(id) })
          hook.stdin.end(JSON.stringify({ session_id: session.id, cwd: session.header.cwd, page, ...input }))
          hook.unref()
        } catch {}
      }, QUIET)
      told.set(id, entry)
    }

    const finished = (session, { reason, text }) => {
      if (reason?.kind === "error") return tell(session.id, session, { hook_event_name: "StopFailure", error_details: reason.error?.message })
      // Not what the user has stopped, and the report of a helper wakes the session again
      if (reason?.kind !== "completed" && reason?.kind !== "max-tokens" || [...helpers.values()].includes(session.id)) return
      tell(session.id, session, { hook_event_name: "Stop", last_assistant_message: text })
    }

    ctx.on("agent/status", ({ agent: { session }, status }) => {
      end(session.id)
      const turn = turns.get(session.id)
      turns.delete(session.id)
      if (session.header.origin === "subagent") {
        if (status === "running") helpers.set(session.id, session.header.parentSession)
        else helpers.delete(session.id)
      } else if (status === "idle" && turn) finished(session, turn)
    })
    // Helpers that are other programs have no status
    ctx.on("subagent/start", ({ local, runId, parentSessionId }) => { if (!local) helpers.set(runId, parentSessionId) })
    ctx.on("subagent/end", ({ runId }) => { helpers.delete(runId) })

    ctx.on("session/event", ({ id }, { type, data }) => {
      if (type === "turn/start") turns.set(id, { text: "" })
      const turn = turns.get(id)
      if (!turn) return
      if (type === "turn/end") turn.reason = data.reason
      if (type === "assistant/message") {
        turn.text = data.message.content.filter(({ type }) => type === "text").map(({ text }) => text).join("\n").trim() || turn.text
      }
      // What it is going to wait for. The event for that says only that it waits. In the page the model usually writes a
      // program, and only the calls of that one have their input as it is:
      // https://github.com/deepseek-ai/deepseek-harness/blob/master/docs/persistence-catalog.md#toolptc-dispatch-start--log-only
      const isQuestion = data?.name === "ask_user_question"
      if (isQuestion && (type === "tool/call" || type === "tool/ptc-dispatch-start")) {
        try {
          const input = type === "tool/call" ? JSON.parse(data.arguments) : data.arguments
          turn.asks = { hook_event_name: "PreToolUse", tool_name: data.name, tool_input: input }
        } catch {}
      }
      if (type === "approval/asked") {
        const message = [`It needs your permission to use ${data.toolName}.`, data.reason].filter(Boolean).join("\n")
        turn.asks = { hook_event_name: "Notification", notification_type: "ui_prompt", message }
      }
      // Over, perhaps without a wait: the call can fail, and a permission can be refused by a rule
      if (type === "step/end" || type === "approval/decided" || isQuestion && type === "tool/ptc-dispatch") turn.asks = undefined
    })
    ctx.on("agent/paused", ({ agent: { session }, id }) => {
      const turn = turns.get(session.id)
      tell(id, session, turn?.asks ?? { hook_event_name: "Notification", notification_type: "ui_prompt" })
      if (turn) turn.asks = undefined
    })
    ctx.on("agent/resumed", ({ id }) => end(id))

    ctx.effect(() => () => [...told.keys()].forEach(end))
  },
}
