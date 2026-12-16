// Mace plugin for OpenCode (ADR-0008). Server part: registers a `mace_status`
// tool that queries the local Mace authority endpoint and a session hook that
// injects marker context. Requires `mace authority serve`.
import { Plugin } from "@opencode/plugin"
import { spawn, spawnSync } from "node:child_process"
import { createHash } from "node:crypto"
import * as net from "node:net"
import * as fs from "node:fs"
import * as path from "node:path"

// `process.cwd()` is the OpenCode server's working directory, which is not
// necessarily the project directory when a background server is reused.
// `ctx.location.directory` is the project location; setup stores it here.
let projectDirectory = process.cwd()

// Most recent OpenCode session seen by this plugin; used to arm the native
// `/goal` when the tool context does not carry a session id (#468).
let lastSessionID: string | undefined

// Plugin ctx APIs may return an Effect instead of a Promise on effect-style
// runtimes; run it through the runtime's own Effect module when present.
async function runMaybeEffect(value: any): Promise<any> {
  if (value && typeof value === "object" && typeof value.pipe === "function" && value[Symbol.for("effect/Effect")]) {
    const { Effect } = await import("effect")
    return await Effect.runPromise(value)
  }
  return value
}

// Arm the harness-native `/goal` continuation loop for this session (#468).
// `session.command` executes the same command the TUI slash runs, so the
// goal plugin owns kickoff/judge/continuation while Mace owns the Marker.
async function armNativeGoal(ctx: any, sessionID: string | undefined, objective: string): Promise<string> {
  const command = ctx?.session?.command
  if (typeof command !== "function") return "native goal: unsupported (session.command unavailable)"
  if (!sessionID) return "native goal: skipped (session id unknown)"
  try {
    await runMaybeEffect(command.call(ctx.session, { sessionID, name: "goal", text: objective }))
    return "native goal: armed"
  } catch (e: any) {
    const msg = String(e?.message ?? e)
    // An already-active goal is the idempotent case, not a failure: report
    // the native status so the caller can correlate rather than retry.
    try {
      await runMaybeEffect(command.call(ctx.session, { sessionID, name: "goal", text: "" }))
    } catch (statusErr: any) {
      return `native goal: arm failed (${msg}); status probe: ${String(statusErr?.message ?? statusErr)}`
    }
    return `native goal: arm rejected (${msg}); a goal is already set on this session`
  }
}

function endpointPath(): string {
  if (process.env.MACE_ENDPOINT) return process.env.MACE_ENDPOINT
  if (process.env.MACE_STATE_DIR) return path.join(process.env.MACE_STATE_DIR, "authority.json")
  return path.join(projectDirectory, ".mace", "authority.json")
}

function readEndpoint(): { port: number } | null {
  try {
    const info = JSON.parse(fs.readFileSync(endpointPath(), "utf8"))
    return typeof info.port === "number" ? info : null
  } catch {
    return null
  }
}

// On-demand authority bootstrap. The Rust hook path calls `daemon::ensure`;
// the opencode plugin spawns `mace authority ensure` detached so a fresh
// project reaches first-use behaviour without blocking hook/tool budgets.
const ENSURE_THROTTLE_MS = 5000
// Readiness wait after triggering a detached ensure: cold authority spawn
// (db init + serve publish) can take longer than a hook budget, so the
// first RPC after bootstrap polls for the endpoint instead of failing.
const ENSURE_WAIT_MIN_MS = 8000
const ENSURE_WAIT_MAX_MS = 15000
// `mace plugin install` replaces the empty literal with the absolute path of
// the installing binary, so the plugin still finds Mace when the harness
// server has a different PATH (or a broken shim) than the installing shell.
const MACE_BIN_DEFAULT = "" // MACE_BIN_DEFAULT
let lastEnsureMs = 0

function autostartDisabled(): boolean {
  const v = process.env.MACE_AUTHORITY_AUTOSTART
  return v === "0" || v?.toLowerCase() === "false"
}

function ensureAuthority(force = false): void {
  const now = Date.now()
  if (!force && readEndpoint() !== null) return
  if (now - lastEnsureMs < ENSURE_THROTTLE_MS) return
  lastEnsureMs = now
  if (autostartDisabled()) return
  const candidates = [
    process.env.MACE_BIN,
    MACE_BIN_DEFAULT,
    "mace",
    process.platform === "win32" ? "mace.exe" : undefined,
  ].filter((v): v is string => !!v)
  // Detached `mace authority ensure`: it waits for readiness internally
  // (READY_TIMEOUT) without blocking the plugin event loop, so hook and
  // tool callers stay inside their budgets. spawn() reports ENOENT via an
  // async error event, so candidates are tried in order.
  const tryNext = (i: number) => {
    if (i >= candidates.length) return
    let child
    try {
      child = spawn(candidates[i], ["authority", "ensure"], {
        cwd: projectDirectory,
        env: process.env,
        stdio: "ignore",
        windowsHide: true,
        detached: true,
      })
    } catch {
      tryNext(i + 1)
      return
    }
    child.on("error", () => tryNext(i + 1))
    child.on("spawn", () => child.unref())
  }
  tryNext(0)
}

// Run the mace CLI with the same binary-candidate order as ensureAuthority.
// Returns the first candidate that spawns at all; a broken shim surfaces as
// a non-zero status the caller can report.
function maceCli(args: string[]): { status: number | null; stdout: string; stderr: string } {
  const candidates = [
    process.env.MACE_BIN,
    MACE_BIN_DEFAULT,
    "mace",
    process.platform === "win32" ? "mace.exe" : undefined,
  ].filter((v): v is string => !!v)
  for (const bin of new Set(candidates)) {
    const r = spawnSync(bin, args, {
      cwd: projectDirectory,
      env: process.env,
      timeout: 30000,
      encoding: "utf8",
      windowsHide: true,
    })
    if (!r.error) {
      return { status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "" }
    }
  }
  return { status: null, stdout: "", stderr: "mace binary not found" }
}

function isConnectFailure(err: unknown): boolean {
  const code = (err as NodeJS.ErrnoException | undefined)?.code
  return code === "ECONNREFUSED" || code === "ENOENT" || code === "EHOSTUNREACH"
}

// Poll the endpoint until the freshly spawned authority accepts TCP
// connections (or the budget expires). The endpoint file is re-read each
// tick because a respawn may publish a new port.
function waitForAuthority(budgetMs: number): Promise<void> {
  const deadline = Date.now() + budgetMs
  return new Promise((resolve) => {
    const tick = () => {
      const ep = readEndpoint()
      if (ep) {
        const s = net.connect({ host: "127.0.0.1", port: ep.port })
        const retry = () => {
          s.destroy()
          if (Date.now() >= deadline) resolve()
          else setTimeout(tick, 200)
        }
        s.setTimeout(400, retry)
        s.on("connect", () => {
          s.destroy()
          resolve()
        })
        s.on("error", retry)
      } else if (Date.now() >= deadline) {
        resolve()
      } else {
        setTimeout(tick, 200)
      }
    }
    tick()
  })
}

function rpc(method: string, params: unknown, timeoutMs = 5000): Promise<unknown> {
  ensureAuthority()
  return attempt(method, params, timeoutMs).catch((e) => {
    if (isConnectFailure(e)) {
      // Stale endpoint or no listener: detached ensure is already running
      // (or starts now); wait for readiness, then retry once.
      ensureAuthority(true)
      const budget = Math.min(
        Math.max(timeoutMs, ENSURE_WAIT_MIN_MS),
        ENSURE_WAIT_MAX_MS,
      )
      return waitForAuthority(budget).then(() =>
        attempt(method, params, timeoutMs),
      )
    }
    throw e
  })
}

function attempt(method: string, params: unknown, timeoutMs: number): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const ep = readEndpoint()
    if (!ep) {
      const err = new Error("mace authority endpoint not found") as NodeJS.ErrnoException
      err.code = "ENOENT"
      return reject(err)
    }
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
  // Surface unacknowledged deliveries first so a backlog cannot starve
  // unseen host_accepted records.
  const ordered = [...actionable].sort(
    (a, b) => (a.state === "host_accepted" ? 0 : 1) - (b.state === "host_accepted" ? 0 : 1),
  )
  const shownItems = ordered.slice(0, 10)
  const shown = shownItems
    .map((d) => `${d.delivery_id}(${d.mode},${d.payload_ref})`)
    .join(", ")
  const more = actionable.length > 10 ? ` +${actionable.length - 10} more` : ""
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

function sessionIdentity(sessionRef: unknown): string | null {
  if (typeof sessionRef !== "string" || sessionRef.trim().length === 0) return null
  const pid = process.env.MACE_PARTICIPANT_ID
  return pid?.trim()
    ? `Mace session opencode/${sessionRef} (participant ${pid}).`
    : `Mace session opencode/${sessionRef}; participant unidentified — if your task names a participant UUID, bind it with \`mace participant current --participant <uuid>\`.`
}

async function sessionContext(deadline: number, sessionRef?: unknown): Promise<{ text: string; shown: any[] }> {
  const parts = [await markerSummary(deadline)]
  const dn = await deliveryNotify(deadline)
  if (dn.text) parts.push(dn.text)
  const identity = sessionIdentity(sessionRef)
  if (identity) parts.unshift(identity)
  return { text: parts.join(" "), shown: dn.shown }
}

// Process-table row reduced to what session identity proofs need.
// Mirrors ProcInfo in crates/mace-cli/src/hook/session_pointer.rs.
type ProcRow = { pid: number; ppid: number; command: string; started: string }

// One snapshot of the process table: pid -> row. Empty where the
// platform cannot provide one; such pointers never match a caller.
function processSnapshot(): Map<number, ProcRow> {
  const map = new Map<number, ProcRow>()
  try {
    if (process.platform === "win32") {
      const script = `Get-CimInstance Win32_Process | ForEach-Object { [pscustomobject]@{ pid=[uint32]$_.ProcessId; ppid=[uint32]$_.ParentProcessId; started=$_.CreationDate.ToString('o'); command=($_.CommandLine ?? $_.Name ?? '') } } | ConvertTo-Json -Compress`
      for (const shell of ["powershell", "pwsh"]) {
        const r = spawnSync(shell, ["-NoProfile", "-NonInteractive", "-Command", script], {
          encoding: "utf8",
          timeout: 8000,
          maxBuffer: 64 * 1024 * 1024,
        })
        if (r.status === 0 && r.stdout) {
          const rows = JSON.parse(r.stdout)
          for (const row of Array.isArray(rows) ? rows : [rows]) {
            const pid = Number(row.pid)
            if (Number.isInteger(pid) && pid > 0) {
              map.set(pid, {
                pid,
                ppid: Number(row.ppid) || 0,
                command: String(row.command ?? ""),
                started: String(row.started ?? ""),
              })
            }
          }
          if (map.size > 0) return map
        }
      }
      return map
    }
    const r = spawnSync("ps", ["-eo", "pid=,ppid=,lstart=,command="], {
      encoding: "utf8",
      timeout: 5000,
    })
    if (r.status !== 0 || !r.stdout) return map
    for (const line of r.stdout.split("\n")) {
      const cols = line.trim().split(/\s+/)
      if (cols.length < 8) continue
      const pid = Number(cols[0])
      const ppid = Number(cols[1])
      if (!Number.isInteger(pid) || !Number.isInteger(ppid)) continue
      // lstart is five fields: weekday month day hh:mm:ss year.
      const started = cols.slice(2, 7).join(" ")
      map.set(pid, { pid, ppid, command: cols.slice(7).join(" "), started })
    }
  } catch { /* process table unavailable */ }
  return map
}

// Ancestor rows of this plugin host process including the host itself,
// nearest first — the same "session host and its ancestors" set the Rust
// hook records from its parent chain (#432). Empty when the platform
// cannot provide a process table; such pointers never match a caller.
function ancestorProcs(): ProcRow[] {
  const snap = processSnapshot()
  const chain: ProcRow[] = []
  const seen = new Set<number>()
  let cur = snap.get(process.pid)
  let guard = 0
  while (cur && cur.ppid > 0 && !seen.has(cur.ppid) && guard < 32) {
    const parent = snap.get(cur.ppid)
    if (!parent) break
    chain.push(parent)
    seen.add(parent.pid)
    cur = parent
    guard++
  }
  // Include the host itself first: for opencode the plugin host may BE
  // the session process (in-process plugin), matching the Rust hook's
  // parent-chain convention only when the host is not the harness.
  const self = snap.get(process.pid)
  return self ? [self, ...chain] : chain
}

// The session host among the plugin's own process ancestry: nearest
// command-line match for "opencode". When sessions share one server
// process every pointer records the same host and callers resolve
// Ambiguous — the safe refusal (#432).
function sessionHost(procs: ProcRow[]): ProcRow | undefined {
  return procs.find((p) => p.command.toLowerCase().includes("opencode"))
}

// Session pointer files let `mace participant current` discover this
// session's coordinates even when MACE_PARTICIPANT_ID is sanitized out of
// the agent's shell (#399). Mirrors crates/mace-cli/src/session_pointer.rs.
function writeSessionPointer(sessionRef: string): void {
  try {
    const dir = path.dirname(endpointPath())
    const safe = (s: string) => s.replace(/[^A-Za-z0-9._-]/g, "_").slice(0, 48)
    const hash = createHash("sha256")
      .update(`opencode\0${sessionRef}`)
      .digest("hex")
      .slice(0, 8)
    const procs = ancestorProcs()
    const host = sessionHost(procs)
    const pointer = {
      session_namespace: "opencode",
      session_ref: sessionRef,
      ...(process.env.MACE_PARTICIPANT_ID
        ? { participant_id: process.env.MACE_PARTICIPANT_ID }
        : {}),
      ...(procs.length > 0 ? { ancestor_pids: procs.map((p) => p.pid) } : {}),
      ...(host ? { session_pid: host.pid, session_started: host.started } : {}),
      updated_at: Math.floor(Date.now() / 1000),
    }
    fs.mkdirSync(dir, { recursive: true })
    fs.writeFileSync(
      path.join(dir, `session-opencode-${safe(sessionRef)}-${hash}.json`),
      JSON.stringify(pointer),
    )
  } catch { /* pointer files are a discovery aid, never block the hook */ }
}

async function autoBindNativeSession(sessionRef: unknown): Promise<void> {
  if (typeof sessionRef !== "string" || sessionRef.trim().length === 0) return
  lastSessionID = sessionRef
  writeSessionPointer(sessionRef)
  const participantID = process.env.MACE_PARTICIPANT_ID
  if (!participantID || participantID.trim().length === 0) return
  await rpc("admin.session.auto_bind", {
    session_namespace: "opencode",
    session_ref: sessionRef,
    participant_id: participantID,
  }, 3000)
}

export default Plugin.define({
  id: "mace",
  async setup(ctx) {
    const eventController = new AbortController()
    // V2 plugins run inside the server; resolve the project from the plugin
    // location rather than the server process cwd.
    const location = (ctx as any).location
    const directory = location?.directory ?? location?.project?.directory
    if (typeof directory === "string" && directory.length > 0) {
      projectDirectory = directory
    }

    // OpenCode publishes session.created when a session starts. Context hooks
    // below also bind on the first model request in case setup subscribed
    // after an existing session was created.
    const events = (ctx as any).event
    if (events?.subscribe) {
      void (async () => {
        for await (const event of events.subscribe({
          types: ["session.created"],
          signal: eventController.signal,
        })) {
          try {
            await autoBindNativeSession(event?.data?.sessionID)
          } catch { /* session attribution must not block OpenCode */ }
        }
      })().catch(() => {})
    }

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
    // Goal entry (#375): `mace goal start` orchestrates several RPCs plus a
    // brief file write, so the tool delegates to the CLI binary rather than
    // re-implementing the bootstrap in-process. On success it also arms the
    // harness-native `/goal` via `session.command` (#468): the native goal
    // plugin owns the continuation loop, Mace owns coordination.
    await ctx.tool.transform((editor) => {
      editor.add({
        name: "mace_goal",
        description: "Start a Mace goal: creates the Marker + ObjectiveAnchor, claims bearer for this session, delivers the goal brief, and arms the native /goal continuation loop. Idempotent — repeating the same goal returns the existing marker.",
        input: {
          type: "object",
          properties: {
            goal: { type: "string", description: "Goal text from the user" },
            acceptance_refs: { type: "array", items: { type: "string" }, description: "Optional acceptance refs (repeatable --acceptance)" },
          },
          required: ["goal"],
        },
        output: { type: "string" },
        async execute(args: any, toolCtx?: any) {
          const goalText = String(args?.goal ?? "")
          const cliArgs = ["goal", "start", "--goal", goalText]
          for (const a of args?.acceptance_refs ?? []) cliArgs.push("--acceptance", String(a))
          const r = maceCli(cliArgs)
          let out = `${r.stdout ?? ""}${r.stderr ? `\nstderr: ${r.stderr}` : ""}`.trim()
          if (r.status === 0) {
            out += `\n${await armNativeGoal(ctx, toolCtx?.sessionID ?? lastSessionID, goalText)}`
          }
          return { output: out || `mace goal start exited ${r.status}` }
        },
      })
    })

    // The context hook is the supported V2 session boundary. It runs before
    // model dispatch and supplies the native session ID for an idempotent
    // binding if the session.created event was missed during plugin startup.
    let contextHookRegistered = false
    try {
      const sessions = (ctx as any).session
      if (sessions?.hook) {
        await sessions.hook("context", async (event: any) => {
          try {
            if (typeof event?.sessionID === "string") lastSessionID = event.sessionID
            await autoBindNativeSession(event?.sessionID)
          } catch { /* session attribution must not block OpenCode */ }
          const deadline = Date.now() + CONTEXT_BUDGET_MS
          const { text, shown } = await sessionContext(deadline, event?.sessionID)
          if (text) event.system.push({ type: "text", text })
          // Returning the updated system context is the emission: acknowledge
          // only deliveries actually included in the model request.
          void ackShown(shown, deadline).catch(() => {})
        })
        contextHookRegistered = true
      }
    } catch { /* older plugin runtimes may not expose session hooks */ }

    // Compatibility with plugin runtimes that expose the historical hook.
    try {
      const hooks = (ctx as any).hook
      if (!contextHookRegistered && hooks?.session?.start) {
        hooks.session.start(async (event: any) => {
          try {
            await autoBindNativeSession(event?.sessionID ?? event?.sessionId)
          } catch { /* session attribution must not block OpenCode */ }
          const deadline = Date.now() + CONTEXT_BUDGET_MS
          const { text, shown } = await sessionContext(deadline, event?.sessionID ?? event?.sessionId)
          // Returning the context is the emission: acknowledge the shown
          // deliveries only after it is composed, bounded by the same
          // deadline (mirrors `mace hook` emit-then-ack).
          void ackShown(shown, deadline).catch(() => {})
          return { context: text }
        })
      }
    } catch { /* hook API shape may differ by version; tool still works */ }
    return () => eventController.abort()
  },
})
