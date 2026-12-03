// Mace plugin for OpenCode (ADR-0008). Server part: registers a `mace_status`
// tool that queries the local Mace authority endpoint and a session hook that
// injects marker context. Requires `mace authority serve`.
import { Plugin } from "@opencode/plugin"
import * as net from "node:net"
import * as fs from "node:fs"
import * as path from "node:path"
import * as os from "node:os"
import { randomUUID, createHash } from "node:crypto"

const PROTOCOL_VERSION = 1

function endpointPath(): string {
  if (process.env.MACE_ENDPOINT) return process.env.MACE_ENDPOINT
  if (process.env.MACE_STATE_DIR) return path.join(process.env.MACE_STATE_DIR, "authority.json")
  return path.join(process.cwd(), ".mace", "authority.json")
}

function readEndpoint(): { port: number } | null {
  try {
    const info = JSON.parse(fs.readFileSync(endpointPath(), "utf8"))
    return typeof info.port === "number" ? info : null
  } catch {
    return null
  }
}

// TD 12.3: state-changing methods are journaled by operation_id and the
// authority rejects them without one. Mirrors `journaled_method` in
// mace-runtime authority.rs; keep in sync when methods are added.
const JOURNALED_METHODS = new Set([
  "delivery.submit",
  "delivery.transition",
  "delivery.complete",
  "invocation.request",
  "execution.prepare",
  "execution.start",
  "execution.quiesce",
  "execution.cancel",
  "execution.grant",
  "host.attach",
  "artifact.verify",
  "advisory.request",
  "evidence.record",
  "events.ack",
  "admin.marker.create",
  "admin.marker.stop",
  "admin.marker.event",
  "admin.marker.advise",
  "admin.marker.commit",
  "admin.session.bind",
  "admin.participant.register",
  "admin.target.register",
])

function rpc(method: string, params: unknown, timeoutMs = 5000): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const ep = readEndpoint()
    if (!ep) return reject(new Error("mace authority endpoint not found"))
    const sock = net.connect({ host: "127.0.0.1", port: ep.port })
    const id = crypto.randomUUID()
    const msg: any = { jsonrpc: "2.0", id, method, params }
    if (JOURNALED_METHODS.has(method)) msg.operation_id = randomUUID()
    let buf = ""
    const timer = setTimeout(() => {
      sock.destroy()
      reject(new Error("mace rpc timeout"))
    }, timeoutMs)
    sock.on("connect", () => {
      sock.write(JSON.stringify(msg) + "\n")
    })
    sock.on("data", (chunk) => {
      buf += chunk.toString()
      const nl = buf.indexOf("\n")
      if (nl < 0) return
      clearTimeout(timer)
      sock.end()
      try {
        const msg = JSON.parse(buf.slice(0, nl))
        if (msg.error) reject(new Error(`${msg.error.code}: ${msg.error.message}`))
        else resolve(msg.result)
      } catch (e) {
        reject(e)
      }
    })
    sock.on("error", (e) => {
      clearTimeout(timer)
      reject(e)
    })
  })
}

// Session-context budget, mirroring `mace hook` (hook.rs): the harness may
// discard late hook output, so every authority call shares one deadline.
const CONTEXT_BUDGET_MS = 8000
// Per-RPC cap for context queries: one slow authority response must not
// consume the whole budget.
const CONTEXT_RPC_CAP_MS = 3000
// Per-RPC cap for acknowledgements: tighter because acks run after the
// context is composed and only have the leftover budget.
const ACK_RPC_CAP_MS = 2000

// Deadline-bounded best-effort query: never waits past `deadline`, and never
// past `capMs` for a single call. Resolves null on timeout/error/expired
// budget so callers can degrade instead of blocking the hook.
function boundedRpc(method: string, params: unknown, deadline: number, capMs: number): Promise<any> {
  const remaining = deadline - Date.now()
  if (remaining <= 0) return Promise.resolve(null)
  return rpc(method, params, Math.min(remaining, capMs)).catch(() => null)
}

async function markerSummary(deadline: number): Promise<string> {
  const res: any = await boundedRpc("admin.marker.list", {}, deadline, CONTEXT_RPC_CAP_MS)
  if (res === null) {
    return "Mace authority unreachable (is `mace authority serve` running?)."
  }
  const ids: string[] = res?.markers ?? []
  if (ids.length === 0) return "Mace: no markers registered."
  let active = 0, unowned = 0, other = 0
  for (const id of ids.slice(0, 50)) {
    if (Date.now() >= deadline) break
    const m: any = await boundedRpc("admin.marker.get", { marker_id: id }, deadline, CONTEXT_RPC_CAP_MS)
    if (m) {
      const s = m?.marker?.status
      if (s === "active") active++
      else if (s === "unowned") unowned++
      else other++
    }
  }
  return `Mace authority: ${ids.length} marker(s) — active=${active} unowned=${unowned} other=${other}.`
}

// Participant-aware delivery notify (ADR-0009): surfaces actionable
// deliveries into the session context. Acknowledgement is a separate step
// (`ackShown`) so the context text is composed before any transition runs.
async function deliveryNotify(deadline: number): Promise<{ text: string | null; shown: any[] }> {
  const pid = process.env.MACE_PARTICIPANT_ID
  if (!pid) return { text: null, shown: [] }
  const res: any = await boundedRpc("delivery.list", { participant_id: pid }, deadline, CONTEXT_RPC_CAP_MS)
  if (res === null) return { text: null, shown: [] }
  const deliveries: any[] = res?.deliveries ?? []
  const actionable = deliveries.filter(
    (d) => d.state !== "consumed" && d.state !== "failed",
  )
  if (actionable.length === 0) return { text: null, shown: [] }
  // Auto-correlation (#164): deliveries this participant originated let us
  // label incoming native_reply records with the delivery they answer.
  const mine = new Set<string>()
  const orig: any = await boundedRpc("delivery.list", { originator: pid }, deadline, CONTEXT_RPC_CAP_MS)
  for (const d of orig?.deliveries ?? []) {
    if (d?.delivery_id) mine.add(d.delivery_id)
  }
  // Surface unacknowledged deliveries first so a backlog cannot starve
  // unseen host_accepted records.
  const ordered = [...actionable].sort(
    (a, b) => (a.state === "host_accepted" ? 0 : 1) - (b.state === "host_accepted" ? 0 : 1),
  )
  const shownItems = ordered.slice(0, 10)
  const shown = shownItems
    .map((d) => {
      const label = `${d.delivery_id}(${d.mode},${d.payload_ref})`
      return d.reply_to && mine.has(d.reply_to)
        ? `${label} [reply to your ${d.reply_to}]`
        : label
    })
    .join(", ")
  const more = actionable.length > shownItems.length ? ` +${actionable.length - shownItems.length} more` : ""
  const text = `Mace deliveries for ${pid}: ${actionable.length} actionable — ${shown}${more}. Reply via mace_complete; wait via mace_await.`
  return { text, shown: shownItems }
}

// Reports `native_accepted` for the deliveries actually shown in the emitted
// context (ADR-0009: the binding, not the agent, drives the native-side
// transition). Runs after the context is composed and shares the same
// deadline: each transition gets at most ACK_RPC_CAP_MS and whatever budget
// remains, and nothing runs once the deadline is exhausted. Deliveries not
// reached stay `host_accepted` and resurface on the next hook/tool event.
async function ackShown(shown: any[], deadline: number): Promise<void> {
  for (const d of shown) {
    if (Date.now() >= deadline) break
    if (d.state !== "host_accepted" || !d.delivery_id) continue
    await boundedRpc("delivery.transition", {
      delivery_id: d.delivery_id,
      event: { event: "native_accepted" },
      actor: "opencode-plugin:notify",
    }, deadline, ACK_RPC_CAP_MS)
  }
}

// Last delivery returned by mace_await, kept for automatic reply_to
// correlation on native_reply sends that omit the argument (#110).
let lastAwaited: { id: string; originator?: string } | null = null

async function sessionContext(deadline: number): Promise<{ text: string; shown: any[] }> {
  const parts = [await markerSummary(deadline)]
  const dn = await deliveryNotify(deadline)
  if (dn.text) parts.push(dn.text)
  return { text: parts.join(" "), shown: dn.shown }
}

export default Plugin.define({
  id: "mace",
  async setup(ctx) {
    // Custom tool: agents can query Mace state explicitly.
    await ctx.tool.transform((editor) => {
      editor.add({
        name: "mace_status",
        description: "Query the local Mace authority for marker/coordination state.",
        input: { type: "object", properties: {} },
        output: { type: "string" },
        async execute() {
          const deadline = Date.now() + CONTEXT_BUDGET_MS
          const { text, shown } = await sessionContext(deadline)
          let streams = ""
          try {
            const s: any = await rpc("streams.list", {})
            streams = ` Streams: ${(s?.streams ?? []).map((x: any) => `${x.stream_id}(${x.kind},latest=${x.latest_seq})`).join(", ") || "none"}.`
          } catch { /* ignore */ }
          // The tool output is the emission: acknowledge the shown
          // deliveries only after it is composed, bounded by the same
          // deadline (mirrors `mace hook` emit-then-ack).
          void ackShown(shown, deadline).catch(() => {})
          return { output: text + streams }
        },
      })
    })

    // Native wait: server-side long-poll via delivery.await (ADR-0009).
    // The tool blocks inside execute; the agent does not need to poll.
    await ctx.tool.transform((editor) => {
      editor.add({
        name: "mace_await",
        description: "Wait for a Mace delivery addressed to a participant. Blocks server-side until a delivery arrives or the timeout elapses, then returns the delivery JSON or null.",
        input: {
          type: "object",
          properties: {
            participant_id: { type: "string", description: "Receiver participant UUID" },
            delivery_id: { type: "string", description: "Optional: wait for one specific delivery (e.g. originator result wait with states consumed)" },
            states: { type: "string", description: "Optional comma-separated states to wait for (default: non-terminal)" },
            timeout_ms: { type: "number", description: "Max wait in milliseconds (default 120000, max 300000)" },
          },
          required: [],
        },
        output: { type: "string" },
        async execute(args: any) {
          // Search scope (arg ?? session participant) is separate from the
          // binding identity used for auto-ack: only the env participant may
          // acknowledge, so awaiting someone else's inbox stays read-only.
          const self = process.env.MACE_PARTICIPANT_ID
          const scope = args?.participant_id ?? self
          const timeout = Math.min(args?.timeout_ms ?? 120000, 300000)
          try {
            const params: any = { timeout_ms: timeout }
            // Inbox waits default to the session participant; a specific
            // delivery_id wait stays unscoped so any record can be awaited.
            if (scope && !args?.delivery_id) params.participant_id = scope
            if (args?.delivery_id) params.delivery_id = args.delivery_id
            if (args?.states) params.states = String(args.states).split(",").map((s: string) => s.trim())
            const res: any = await rpc("delivery.await", params, timeout + 15000)
            if (res?.timed_out) return { output: "null" }
            const delivery = res?.delivery ?? null
            if (delivery?.delivery_id) {
              lastAwaited = { id: delivery.delivery_id, originator: delivery.originator }
            }
            // Binding-side notify: the delivery reached this harness, so
            // report native_accepted (host_accepted -> delivered). Only
            // deliveries addressed to this participant are acknowledged —
            // an unscoped await can return another participant's record
            // and acknowledging it would steal the delivery. UUIDs compare
            // case-insensitively (the authority normalizes to lowercase).
            const addressedToSelf = !!self &&
              delivery?.address?.kind === "participant" &&
              delivery?.address?.participant_id?.toLowerCase() === self.toLowerCase()
            if (delivery?.delivery_id && delivery?.state === "host_accepted" && addressedToSelf) {
              // Awaited so a follow-up mace_complete sees `delivered`.
              await rpc("delivery.transition", {
                delivery_id: delivery.delivery_id,
                event: { event: "native_accepted" },
                actor: "opencode-plugin:mace_await",
              }, 5000).catch(() => {})
            }
            return { output: JSON.stringify(delivery) }
          } catch (e: any) {
            return { output: `mace_await error: ${e?.message ?? e}` }
          }
        },
      })
    })

    // Result return: complete a delivered delivery with a result reference.
    await ctx.tool.transform((editor) => {
      editor.add({
        name: "mace_complete",
        description: "Complete a Mace delivery with a result reference (CAS ref or inline locator). Drives the delivery to consumed and records result_ref/result_digest.",
        input: {
          type: "object",
          properties: {
            delivery_id: { type: "string", description: "Delivery UUID to complete" },
            result_ref: { type: "string", description: "Result reference (e.g. reply:answer=42)" },
            result_digest: { type: "string", description: "Optional digest of the result payload" },
          },
          required: ["delivery_id"],
        },
        output: { type: "string" },
        async execute(args: any) {
          try {
            const params: any = { delivery_id: args?.delivery_id }
            if (args?.result_ref) params.result_ref = args.result_ref
            if (args?.result_digest) params.result_digest = args.result_digest
            const res: any = await rpc("delivery.complete", params, 10000)
            return { output: JSON.stringify(res ?? null) }
          } catch (e: any) {
            return { output: `mace_complete error: ${e?.message ?? e}` }
          }
        },
      })
    })
    // Native submit: send a delivery without leaving the plugin tool surface
    // (#156). Mirrors `mace delivery send`: resolves the marker's current
    // generation, generates fresh ids, defaults originator to
    // MACE_PARTICIPANT_ID, and supports native_reply via reply_to.
    await ctx.tool.transform((editor) => {
      editor.add({
        name: "mace_send",
        description: "Send a Mace delivery to a participant (or reply to one with mode native_reply). Returns the submit result JSON with delivery_id and state.",
        input: {
          type: "object",
          properties: {
            marker_id: { type: "string", description: "Marker UUID the delivery is attributed to" },
            participant_id: { type: "string", description: "Addressed participant UUID" },
            payload_ref: { type: "string", description: "Payload reference (path or URI describing the work order)" },
            mode: { type: "string", description: "Delivery mode: normal|native_reply (default normal)" },
            reply_to: { type: "string", description: "Delivery UUID this replies to (optional; auto-filled from the last mace_await result when omitted)" },
          },
          required: ["marker_id", "participant_id", "payload_ref"],
        },
        output: { type: "string" },
        async execute(args: any) {
          try {
            const markerId = String(args?.marker_id ?? "")
            const pid = String(args?.participant_id ?? "")
            const payloadRef = String(args?.payload_ref ?? "")
            const mode = String(args?.mode ?? "normal")
            const mg: any = await rpc("admin.marker.get", { marker_id: markerId })
            const generation = mg?.marker?.current_generation
            if (generation == null) return { output: `mace_send error: marker ${markerId} not found or has no generation` }
            const delivery: any = {
              delivery_id: randomUUID(),
              marker_id: markerId,
              execution_id: randomUUID(),
              expected_generation: generation,
              address: { kind: "participant", participant_id: pid },
              mode,
              payload_ref: payloadRef,
              payload_digest: "sha256:" + createHash("sha256").update(payloadRef).digest("hex"),
            }
            const from = process.env.MACE_PARTICIPANT_ID
            if (from) delivery.originator = from
            if (args?.reply_to) {
              delivery.reply_to = String(args.reply_to)
            } else if (mode === "native_reply" && lastAwaited) {
              // Auto-correlation (#110): attach the most recent awaited
              // delivery when its originator matches the addressee.
              if (!lastAwaited.originator || lastAwaited.originator === pid) {
                delivery.reply_to = lastAwaited.id
              }
              lastAwaited = null
            }
            const res: any = await rpc("delivery.submit", { delivery }, 10000)
            return { output: JSON.stringify(res ?? null) }
          } catch (e: any) {
            return { output: `mace_send error: ${e?.message ?? e}` }
          }
        },
      })
    })
    // Inject marker context on session events where the hook API exposes it.
    try {
      const hooks = (ctx as any).hook
      if (hooks?.session?.start) {
        hooks.session.start(async () => {
          const deadline = Date.now() + CONTEXT_BUDGET_MS
          const { text, shown } = await sessionContext(deadline)
          // Returning the context is the emission: acknowledge the shown
          // deliveries only after it is composed, bounded by the same
          // deadline (mirrors `mace hook` emit-then-ack).
          void ackShown(shown, deadline).catch(() => {})
          return { context: text }
        })
      }
    } catch { /* hook API shape may differ by version; tool still works */ }
    return () => {}
  },
})
