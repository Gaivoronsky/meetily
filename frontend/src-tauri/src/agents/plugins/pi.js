// Made by Meetily for "Answer coding agents by voice". Its settings replace and remove this file, so do not change it.
// It tells Meetily when Pi has finished, and brings the next message back. Without Meetily it is silent.
// For Pi 0.84.4 or later: https://pi.dev/docs/latest/extensions
import { spawn } from "node:child_process"

const COMMAND = []

export default function (pi) {
  /** The hook that waits for the next message. If it is stopped, its card goes. */
  let waiting

  const end = () => {
    const hook = waiting
    waiting = undefined
    hook?.kill()
  }

  const tell = (ctx, input) => {
    // Nobody sits in front of the other ways to run it
    if (ctx.mode !== "tui") return
    end()
    const hook = spawn(COMMAND[0], COMMAND.slice(1), { stdio: ["pipe", "pipe", "ignore"] })
    waiting = hook
    let output = ""
    hook.stdout.setEncoding("utf8").on("data", (part) => { output += part })
    // Meetily is gone
    hook.on("error", () => {})
    hook.stdin.on("error", () => {})
    hook.on("close", () => {
      // The user was faster in the terminal
      if (waiting !== hook) return
      waiting = undefined
      // An error here would end Pi
      try { if (output.trim()) pi.sendUserMessage(JSON.parse(output).text) } catch {}
    })
    hook.stdin.end(JSON.stringify({ session_id: ctx.sessionManager.getSessionId(), cwd: ctx.cwd, ...input }))
  }

  // Pi waits for this function, so it must not wait for the answer
  pi.on("agent_settled", (event, ctx) => {
    const last = ctx.sessionManager.getBranch().findLast((entry) => entry.type === "message" && entry.message.role === "assistant")?.message
    if (event.aborted || last?.stopReason === "aborted") return
    if (last?.stopReason === "error") return tell(ctx, { hook_event_name: "StopFailure", error_details: last.errorMessage })
    const text = (last?.content ?? []).filter(({ type }) => type === "text").map(({ text }) => text).join("\n")
    tell(ctx, { hook_event_name: "Stop", last_assistant_message: text })
  })
  // The question of another extension, which only the terminal can answer
  pi.on("ui_prompt_start", (event, ctx) => tell(ctx, { hook_event_name: "Notification", notification_type: "ui_prompt", message: event.title }))
  pi.on("agent_start", end)
  pi.on("session_shutdown", end)
}
