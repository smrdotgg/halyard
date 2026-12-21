#!/usr/bin/env node
// Tiny ACP v1 agent for exercising T3 clients. Behaviour is picked by words in the prompt.
import { createInterface } from "node:readline"
const out = (m) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...m }) + "\n")
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
let next = 1000; const waiting = new Map(); const cancelled = new Set(); let tool = 0
const ask = (method, params) => new Promise((res) => { const id = next++; waiting.set(id, res); out({ id, method, params }) })
const up = (sessionId, update) => out({ method: "session/update", params: { sessionId, update } })
const say = async (s, text, kind = "agent_message_chunk", d = 15) => { for (const w of text.match(/\s*\S+\s*/g) ?? [text]) { if (cancelled.has(s)) return; up(s, { sessionUpdate: kind, content: { type: "text", text: w } }); await sleep(d) } }
async function prompt(id, { sessionId: s, prompt: p }) {
  cancelled.delete(s)
  const text = p.filter((b) => b.type === "text").map((b) => b.text).join("\n").toLowerCase()
  const end = () => out({ id, result: { stopReason: cancelled.has(s) ? "cancelled" : "end_turn", usage: { inputTokens: 1200, outputTokens: 340, totalTokens: 1540 } } })
  await say(s, "The user wants to see the client render things. I'll look at the project first.", "agent_thought_chunk")
  if (text.includes("plan")) { up(s, { sessionUpdate: "plan", entries: [{ content: "Read the config", priority: "high", status: "completed" }, { content: "Edit the server", priority: "high", status: "in_progress" }, { content: "Run the tests", priority: "medium", status: "pending" }] }); await sleep(200) }
  if (text.includes("tool") || text.includes("approve")) {
    const t = "t" + ++tool + "-" + Date.now()
    up(s, { sessionUpdate: "tool_call", toolCallId: t, title: "ls -la src", kind: "execute", status: "pending", rawInput: { command: "ls -la src" } })
    if (text.includes("approve")) {
      const r = await ask("session/request_permission", { sessionId: s, toolCall: { toolCallId: t, title: "rm -rf build", kind: "execute", status: "pending", rawInput: { command: "rm -rf build" } }, options: [{ optionId: "a", name: "Allow once", kind: "allow_once" }, { optionId: "s", name: "Always allow", kind: "allow_always" }, { optionId: "n", name: "Reject", kind: "reject_once" }] })
      await say(s, "Permission outcome: " + JSON.stringify(r?.outcome) + ". ")
    }
    up(s, { sessionUpdate: "tool_call_update", toolCallId: t, status: "in_progress" }); await sleep(300)
    up(s, { sessionUpdate: "tool_call_update", toolCallId: t, status: "completed", content: [{ type: "content", content: { type: "text", text: "total 8\n-rw-r--r-- 1 me me 120 app.ts\n-rw-r--r-- 1 me me  80 util.ts" } }], rawOutput: { exitCode: 0 } })
    const e = "e" + tool + "-" + Date.now()
    up(s, { sessionUpdate: "tool_call", toolCallId: e, title: "Edit src/app.ts", kind: "edit", status: "completed", locations: [{ path: "src/app.ts" }], content: [{ type: "diff", path: "src/app.ts", oldText: "const port = 3000\nlisten(port)\n", newText: "const port = Number(process.env.PORT ?? 3000)\nlisten(port)\nconsole.log(port)\n" }] })
  }
  if (text.includes("slow")) for (let i = 0; i < 200 && !cancelled.has(s); i++) await say(s, `Working on step ${i}. ${i % 6 === 5 ? "\n\n" : ""}`, "agent_message_chunk", 60)
  if (!cancelled.has(s)) await say(s, "## Done\n\nI changed **`src/app.ts`** so the port comes from the environment.\n\n- `PORT` wins when it is set\n- `3000` stays the default\n\n```ts\nconst port = Number(process.env.PORT ?? 3000)\nlisten(port)\n```\n\n| File | Change |\n| --- | --- |\n| app.ts | +2 -1 |\n\nWide text: 漢字 and emoji 🚀 render too.\n")
  end()
}
let sid = 0
createInterface({ input: process.stdin }).on("line", async (l) => {
  let m; try { m = JSON.parse(l) } catch { return }
  if (m.method === undefined) { waiting.get(m.id)?.(m.result); waiting.delete(m.id); return }
  if (m.method === "initialize") return out({ id: m.id, result: { protocolVersion: 1, agentCapabilities: { loadSession: false, promptCapabilities: { image: true } }, authMethods: [], agentInfo: { name: "fake", version: "1.0.0" } } })
  if (m.method === "session/new") return out({ id: m.id, result: { sessionId: "s" + process.pid + "-" + ++sid, models: { currentModelId: "fake-1", availableModels: [{ modelId: "fake-1", name: "Fake One" }, { modelId: "fake-2", name: "Fake Two" }] } } })
  if (m.method === "session/prompt") return void prompt(m.id, m.params)
  if (m.method === "session/cancel") return void cancelled.add(m.params.sessionId)
  if (m.id !== undefined) out({ id: m.id, result: {} })
})
