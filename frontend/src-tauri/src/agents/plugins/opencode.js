// Made by Meetily for "Answer coding agents by voice". Its settings replace and remove this file, so do not change it.
// It tells Meetily what the sessions of this terminal wait for, and brings the answer back. Without Meetily it is silent.
// For OpenCode 2: https://opencode.ai/docs/build/plugins/cli/
import { spawn } from "node:child_process"

const COMMAND = []

export default {
  id: "meetily",
  setup(context) {
    const { data, ui, client } = context
    /** What waits for an answer, with its hook. A hook that is stopped takes its card away. */
    const waiting = new Map()

    const end = (id) => {
      const hook = waiting.get(id)
      waiting.delete(id)
      hook?.kill()
    }

    const ask = (id, sessionID, input, answer = () => {}) => {
      end(id)
      const cwd = data.session.get(sessionID)?.location.directory ?? process.cwd()
      const hook = spawn(COMMAND[0], COMMAND.slice(1), { stdio: ["pipe", "pipe", "ignore"] })
      waiting.set(id, hook)
      let output = ""
      hook.stdout.setEncoding("utf8").on("data", (part) => { output += part })
      // Meetily is gone
      hook.on("error", () => {})
      hook.stdin.on("error", () => {})
      hook.on("close", async () => {
        // Something else was faster, such as an answer in the terminal
        if (waiting.get(id) !== hook) return
        waiting.delete(id)
        // An answer that comes too late is refused, and the session is as it was
        try { if (output.trim()) await answer(JSON.parse(output)) } catch {}
      })
      hook.stdin.end(JSON.stringify({ session_id: sessionID, cwd, ...input }))
    }

    /** All terminals hear of all sessions, but only one of them has this one open. */
    const isHere = (sessionID) => {
      const route = ui.router.current()
      const open = ui.tabs?.enabled() ? ui.tabs.list().map((tab) => tab.sessionID) : []
      if (route.type === "session") open.push(route.sessionID)
      const root = data.session.root(sessionID)
      return open.some((other) => data.session.root(other) === root)
    }

    /** Its report wakes the session again, so that one has not finished. A helper of a helper reports only to that one. */
    const hasRunningHelper = (sessionID) =>
      data.session.family(sessionID).some((other) => data.session.get(other)?.parentID === sessionID && data.session.status(other) === "running")

    const lastMessage = async (sessionID) => {
      await data.session.message.sync(sessionID)
      const message = data.session.message.list(sessionID).findLast(({ type }) => type === "assistant")
      return message?.content.filter(({ type }) => type === "text").map(({ text }) => text).join("\n") ?? ""
    }

    const finished = async (sessionID) => {
      if (data.session.get(sessionID)?.parentID || hasRunningHelper(sessionID) || !isHere(sessionID)) return
      end(sessionID)
      waiting.set(sessionID, undefined)
      const text = await lastMessage(sessionID).catch(() => "")
      // It goes on already
      if (!waiting.has(sessionID)) return
      ask(sessionID, sessionID, { hook_event_name: "Stop", last_assistant_message: text }, (answer) =>
        client.session.prompt({ sessionID, text: answer.text }))
    }

    const failed = (sessionID, error) => {
      if (data.session.get(sessionID)?.parentID || !isHere(sessionID)) return
      ask(sessionID, sessionID, { hook_event_name: "StopFailure", error_details: error?.message })
    }

    const permission = async (request) => {
      if (!isHere(request.sessionID)) return
      waiting.set(request.id, undefined)
      const { source } = request
      let input = {}
      if (source) {
        await data.session.message.sync(request.sessionID).catch(() => {})
        const message = data.session.message.get(request.sessionID, source.messageID)
        const state = message?.content?.find((part) => part.type === "tool" && part.id === source.id)?.state
        // Nobody can decide about what is not known
        if (typeof state?.input !== "object") return waiting.delete(request.id)
        input = { ...state.input }
      }
      if (!waiting.has(request.id)) return
      const about = { "asks for": request.resources, "said by a rule": request.message, "more about it": request.metadata }
      // A tool of somebody else can have a field with such a name, and nothing may hide it
      if (Object.keys(about).some((name) => name in input)) return waiting.delete(request.id)
      // What OpenCode would save for its answer "always": https://opencode.ai/docs/permissions/#approvals. It saves it for
      // the project, and until 2.4.2 all folders without a repository are one: then nobody could see what it allows.
      const project = data.session.get(request.sessionID)?.projectID
      const suggestions = request.save?.length && project && project !== "global" ? [{ type: "save", action: request.action, resources: request.save }] : undefined
      ask(request.id, request.sessionID, { hook_event_name: "PermissionRequest", tool_name: request.action, tool_input: { ...input, ...about }, permission_suggestions: suggestions },
        ({ decision, message }) => client.permission.reply({ sessionID: request.sessionID, requestID: request.id, decision, message }))
    }

    const question = (form, location) => {
      // Others ask for passwords or numbers, for example
      if (form.metadata?.kind !== "question" || !isHere(form.sessionID)) return
      const questions = form.fields.map((field) => ({
        question: field.description ?? field.title ?? "",
        options: (field.options ?? []).map(({ label, description = "" }) => ({ label, description })),
        multiSelect: field.type === "multiselect",
      }))
      ask(form.id, form.sessionID, { hook_event_name: "PreToolUse", tool_name: "question", tool_input: { questions } }, ({ answers }) => {
        // Every answer can also be in own words
        const answer = Object.fromEntries(form.fields.map(({ key, type }, index) => [key, type === "multiselect" ? [answers[index]] : answers[index]]))
        return data.session.form.reply({ sessionID: form.sessionID, formID: form.id, answer }, location)
      })
    }

    const stops = [
      data.on("session.execution.started", (event) => end(event.data.sessionID)),
      data.on("session.execution.succeeded", (event) => void finished(event.data.sessionID)),
      data.on("session.execution.failed", (event) => failed(event.data.sessionID, event.data.error)),
      data.on("permission.asked", (event) => void permission(event.data)),
      data.on("permission.replied", (event) => end(event.data.requestID)),
      data.on("form.created", (event) => question(event.data.form, event.location)),
      data.on("form.replied", (event) => end(event.data.id)),
      data.on("form.cancelled", (event) => end(event.data.id)),
    ]
    const endAll = () => [...waiting.keys()].forEach(end)
    process.once("exit", endAll)
    return () => {
      stops.forEach((stop) => stop())
      process.off("exit", endAll)
      endAll()
    }
  },
}
