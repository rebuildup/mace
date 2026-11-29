// Mace plugin for OpenCode (ADR-0008). Server part: registers a `mace_status`
// tool that queries the local Mace authority endpoint and a session hook that
// injects marker context. Requires `mace authority serve`.
import { Plugin } from "@opencode/plugin"
import * as net from "node:net"
import * as fs from "node:fs"
import * as path from "node:path"
import * as os from "node:os"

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

function rpc(method: string, params: unknown, timeoutMs = 5000): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const ep = readEndpoint()
    if (!ep) return reject(new Error("mace authority endpoint not found"))
    const sock = net.connect({ host: "127.0.0.1", port: ep.port })
    const id = crypto.randomUUID()
    let buf = ""
    const timer = setTimeout(() => {
      sock.destroy()
      reject(new Error("mace rpc timeout"))
    }, timeoutMs)
    sock.on("connect", () => {
      sock.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n")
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

async function markerSummary(): Promise<string> {
  try {
    const res: any = await rpc("admin.marker.list", {})
    const ids: string[] = res?.markers ?? []
    if (ids.length === 0) return "Mace: no markers registered."
    let active = 0, unowned = 0, other = 0
    for (const id of ids.slice(0, 50)) {
      try {
        const m: any = await rpc("admin.marker.get", { marker_id: id })
        const s = m?.marker?.status
        if (s === "active") active++
        else if (s === "unowned") unowned++
        else other++
      } catch { /* skip */ }
    }
    return `Mace authority: ${ids.length} marker(s) — active=${active} unowned=${unowned} other=${other}.`
  } catch {
    return "Mace authority unreachable (is `mace authority serve` running?)."
  }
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
        async execute() {
          const summary = await markerSummary()
          let streams = ""
          try {
            const s: any = await rpc("streams.list", {})
            streams = ` Streams: ${(s?.streams ?? []).map((x: any) => `${x.stream_id}(${x.kind},latest=${x.latest_seq})`).join(", ") || "none"}.`
          } catch { /* ignore */ }
          return { output: summary + streams }
        },
      })
    })
    // Inject marker context on session events where the hook API exposes it.
    try {
      const hooks = (ctx as any).hook
      if (hooks?.session?.start) {
        hooks.session.start(async () => ({ context: await markerSummary() }))
      }
    } catch { /* hook API shape may differ by version; tool still works */ }
    return () => {}
  },
})
