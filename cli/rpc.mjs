import net from 'node:net';
import crypto from 'node:crypto';
import fs from 'node:fs';
import { CliError } from './errors.mjs';

export const MAX_FRAME_BYTES = 512 * 1024;
export const MAX_RESPONSE_FRAME_BYTES = 2 * 1024 * 1024;
export const MAX_RESULT_CHUNK_BYTES = 256 * 1024;
export const AGENT_PROBE_TRANSPORT_TIMEOUT_MS = 200_000;
export const SPAWN_TRANSPORT_TIMEOUT_MS = 150_000;
export const MIN_TASK_ID = 10_000_000;
export const MAX_TASK_ID = 99_999_999;

// Daemon RpcErrorCode values serialize snake_case on the wire
// ("unknown_method", "validation"), while CLI error codes are
// SCREAMING_SNAKE. callDaemon preserves the raw daemon code verbatim —
// diagnose compares 'not_found' directly — so upgrade-surface consumers
// canonicalize through this mapping before matching or recording codes.
export function canonicalDaemonCode(code) {
  return typeof code === 'string' && code.length > 0 ? code.toUpperCase() : 'DAEMON_ERROR';
}

function taskId(value) {
  if (!Number.isInteger(value) || value < MIN_TASK_ID || value > MAX_TASK_ID) {
    throw new CliError('INVALID_ARGUMENT', 'agent_id must be an integer between 10000000 and 99999999', 2);
  }
  return value;
}

function daemonTaskId(value) { return String(taskId(value)); }

export function waitTransportTimeoutMs(waitTime = 290) {
  if (!Number.isInteger(waitTime) || waitTime < 0 || waitTime > 600) {
    throw new CliError('INVALID_ARGUMENT', 'wait_time must be an integer between 0 and 600', 2);
  }
  return waitTime * 1000 + 5000;
}

export function daemonTransportTimeoutMs(command, params = {}) {
  if (command === 'wait') return waitTransportTimeoutMs(params.wait_time);
  if (command === 'agent-probe' || command === 'agent-models' || command === 'status-refresh') return AGENT_PROBE_TRANSPORT_TIMEOUT_MS;
  if (command === 'create' || command === 'spawn') return SPAWN_TRANSPORT_TIMEOUT_MS;
  return 6000;
}

function publicTaskId(value) {
  const id = Number(value);
  if (!Number.isSafeInteger(id) || String(id) !== String(value) || id < MIN_TASK_ID || id > MAX_TASK_ID) {
    throw new CliError('PROTOCOL_ERROR', 'daemon returned an invalid agent_id');
  }
  return id;
}

function readJsonInput(args) {
  const inline = args.find((arg) => arg.startsWith('--json='));
  if (inline) return JSON.parse(inline.slice('--json='.length));
  const index = args.indexOf('--json');
  if (index >= 0 && args[index + 1] && !args[index + 1].startsWith('--')) return JSON.parse(args[index + 1]);
  if (index >= 0 || !process.stdin.isTTY) {
    const input = fs.readFileSync(0, 'utf8').trim();
    if (input) return JSON.parse(input);
  }
  return {};
}

function requestId() { return `cli-${process.pid}-${crypto.randomUUID()}`; }

function manifest(input) {
  const allowed = new Set(['profile', 'subagent', 'repository', 'permission_mode', 'prompt', 'model', 'effort', 'developer_instructions', 'write_manifest']);
  for (const key of Object.keys(input)) {
    if (!allowed.has(key)) throw new CliError('INVALID_ARGUMENT', `spawn contains unsupported field: ${key}`, 2);
  }
  if (input.profile !== undefined && (typeof input.profile !== 'string' || input.profile.length === 0)) throw new CliError('INVALID_ARGUMENT', 'profile must be a non-empty string', 2);
  if (input.subagent !== undefined && (typeof input.subagent !== 'string' || input.subagent.length === 0)) throw new CliError('INVALID_ARGUMENT', 'subagent must be a non-empty string', 2);
  if (input.model !== undefined && (typeof input.model !== 'string' || input.model.length === 0)) throw new CliError('INVALID_ARGUMENT', 'model must be a non-empty string', 2);
  if (input.effort !== undefined && (typeof input.effort !== 'string' || input.effort.length === 0)) throw new CliError('INVALID_ARGUMENT', 'effort must be a non-empty string', 2);
  if (input.developer_instructions !== undefined && (typeof input.developer_instructions !== 'string')) throw new CliError('INVALID_ARGUMENT', 'developer_instructions must be a string', 2);
  if (typeof input.repository !== 'string' || input.repository.length === 0 || typeof input.prompt !== 'string' || input.prompt.length === 0) throw new CliError('INVALID_ARGUMENT', 'create requires non-empty repository and prompt strings', 2);
  if (input.permission_mode !== undefined && (typeof input.permission_mode !== 'string' || input.permission_mode.length === 0)) throw new CliError('INVALID_ARGUMENT', 'permission_mode must be a non-empty string', 2);
  if (input.write_manifest !== undefined && (!Array.isArray(input.write_manifest) || input.write_manifest.some((value) => typeof value !== 'string' || value.length === 0))) throw new CliError('INVALID_ARGUMENT', 'write_manifest must contain non-empty strings', 2);
  if (input.profile !== undefined) {
    return {
      schema: 'zcode-general-task/v1', agent_id: requestId(), repository: input.repository,
      ...(input.permission_mode !== undefined ? { permission_mode: input.permission_mode } : {}),
      prompt: input.prompt,
      write_manifest: input.write_manifest || [],
    };
  }
  return {
    schema: 'zcode-general-task/v1', agent_id: requestId(), repository: input.repository,
    permission_mode: input.permission_mode || 'build', prompt: input.prompt,
    write_manifest: input.write_manifest || [],
  };
}

function rejectUnknownFields(command, input, allowed) {
  for (const key of Object.keys(input)) {
    if (!allowed.has(key)) throw new CliError('INVALID_ARGUMENT', `${command} contains unsupported field: ${key}`, 2);
  }
}

function methodFor(command, input) {
  switch (command) {
    case 'status': return { method: 'system_status' };
    case 'active':
      rejectUnknownFields('active', input, new Set());
      return { method: 'task_active' };
    case 'status-refresh':
      rejectUnknownFields('status-refresh', input, new Set(['probe']));
      return { method: 'system_status_refresh', params: { probe: input.probe === true } };
    case 'drain': return { method: 'daemon_begin_drain', ...(input.cancel_active === true ? { params: { cancel_active: true } } : {}) };
    case 'drain-status': return { method: 'daemon_drain_status' };
    case 'drain-abort': return { method: 'daemon_abort_drain' };
    case 'activate-ready': return { method: 'daemon_activate_ready' };
    case 'agent-probe': return { method: 'agent_probe', params: input };
    case 'agent-models': return { method: 'agent_models', params: input };
    case 'create': case 'spawn': return {
      method: 'submit_general',
      params: {
        ...(input.profile !== undefined ? { profile: input.profile } : {}),
        ...(input.subagent !== undefined ? { subagent: input.subagent } : {}),
        ...(input.model !== undefined ? { model: input.model } : {}),
        ...(input.effort !== undefined ? { effort: input.effort } : {}),
        ...(input.developer_instructions !== undefined ? { developer_instructions: input.developer_instructions } : {}),
        manifest: manifest(input),
      },
    };
    case 'wait': {
      if (input.wait_mode !== undefined && !['all', 'any'].includes(input.wait_mode)) {
        throw new CliError('INVALID_ARGUMENT', 'wait_mode must be all or any', 2);
      }
      rejectUnknownFields('wait', input, new Set(['agent_id', 'wait_time', 'message_id', 'wait_mode']));
      // agent_id accepts a scalar (historical shape) or a list of ids; the
      // daemon's untagged WaitTarget mirrors the caller's form.
      if (Array.isArray(input.agent_id)) {
        if (input.agent_id.length === 0) {
          throw new CliError('INVALID_ARGUMENT', 'wait agent_id list must contain at least one id', 2);
        }
        if (input.agent_id.length > 16) {
          throw new CliError('INVALID_ARGUMENT', 'wait agent_id list supports at most 16 ids', 2);
        }
        if (input.message_id !== undefined && input.message_id !== null) {
          throw new CliError('INVALID_ARGUMENT', 'wait message_id is only supported with a single agent_id', 2);
        }
        return {
          method: 'task_wait',
          params: {
            agent_id: input.agent_id.map((id) => daemonTaskId(id)),
            wait_time: input.wait_time ?? 290,
            ...(input.wait_mode !== undefined ? { wait_mode: input.wait_mode } : {}),
          },
        };
      }
      return {
        method: 'task_wait',
        params: {
          agent_id: daemonTaskId(input.agent_id),
          wait_time: input.wait_time ?? 290,
          ...(input.wait_mode !== undefined ? { wait_mode: input.wait_mode } : {}),
          ...(input.message_id ? { message_id: input.message_id } : {}),
        },
      };
    }
    case 'list': {
      const allowed = new Set(['subagent', 'repository', 'workspace', 'phase', 'outcome', 'cursor', 'limit']);
      for (const key of Object.keys(input)) {
        if (!allowed.has(key)) throw new CliError('INVALID_ARGUMENT', `list contains unsupported field: ${key}`, 2);
      }
      if (input.subagent === null || (input.subagent !== undefined && (typeof input.subagent !== 'string' || input.subagent.length === 0))) {
        throw new CliError('INVALID_ARGUMENT', 'list subagent must be omitted or a non-empty string', 2);
      }
      const repository = input.repository ?? input.workspace;
      if (!repository) throw new CliError('INVALID_ARGUMENT', 'list requires repository or workspace scope', 2);
      return { method: 'task_list', params: {
        ...(input.subagent !== undefined ? { subagent: input.subagent } : {}),
        repository,
        phase: input.phase ?? null,
        outcome: input.outcome ?? null,
        cursor: input.cursor ?? null,
        limit: input.limit ?? 100,
      } };
    }
    case 'send': {
      rejectUnknownFields('send', input, new Set(['agent_id', 'message_id', 'mode', 'content']));
      if (!['queue', 'steer'].includes(input.mode)) throw new CliError('VALIDATION', 'send mode must be queue or steer', 2);
      return { method: 'task_message', params: {
        mode: input.mode,
        agent_id: daemonTaskId(input.agent_id),
        ...(input.message_id ? { message_id: input.message_id } : {}),
        content: input.content,
      } };
    }
    case 'respond': {
      rejectUnknownFields('respond', input, new Set(['agent_id', 'request_id', 'decision', 'content']));
      return { method: 'task_respond', params: { agent_id: daemonTaskId(input.agent_id), request_id: input.request_id, decision: input.decision, content: input.content ?? null } };
    }
    case 'cancel': return { method: 'task_cancel', params: { agent_id: daemonTaskId(input.agent_id) } };
    case 'result': {
      rejectUnknownFields('result', input, new Set(['agent_id', 'offset', 'limit']));
      return { method: 'task_result', params: {
        agent_id: daemonTaskId(input.agent_id),
        offset: input.offset ?? 0,
        limit: input.limit ?? MAX_RESULT_CHUNK_BYTES,
      } };
    }
    case 'close': return { method: 'task_close', params: { agent_id: daemonTaskId(input.agent_id) } };
    case 'observe': return { method: 'task_observe', params: { agent_id: daemonTaskId(input.agent_id) } };
    default: throw new CliError('UNKNOWN_COMMAND', `unsupported daemon command: ${command}`, 2);
  }
}

// Only result carries the full task identity. Other commands project the
// lifecycle header plus any command-specific fields from the daemon view.
function publicTask(task) {
  return {
    ...publicTaskHeader(task),
    session_id: task.session_id ?? null,
    input_identity: task.input_identity ?? null,
  };
}

function publicTaskHeader(task) {
  return {
    agent_id: publicTaskId(task.agent_id),
    status: task.status,
  };
}

function publicResult(result) {
  if (result == null) return null;
  const singlePage = result.offset === 0 && result.next_offset === null;
  return {
    outcome: result.outcome,
    final_text: result.final_text,
    partial: result.partial,
    ...(!singlePage && { offset: result.offset, total_bytes: result.total_bytes }),
    next_offset: result.next_offset ?? null,
    ...(result.reason_code != null && { reason_code: result.reason_code }),
    ...(result.failure_message != null && { failure_message: result.failure_message }),
  };
}

function canOmitActivity(result, activity) {
  return (result?.outcome === 'COMPLETED' || result?.outcome === 'completed')
    && result.partial === false
    && result.reason_code == null && result.failure_message == null
    && activity?.telemetry_status === 'healthy'
    && (activity.diagnostics == null || activity.diagnostics.length === 0)
    && activity.diagnostics_truncated !== true
    && (activity.model_activity == null || activity.model_activity.phase === 'completed');
}

// One per-agent wait body: identical in scalar and list mode.
function publicWaitBody(body) {
  const { task, result, activity, pending_requests, message_receipt, kind: _kind, ...rest } = body;
  return {
    ...rest,
    task: publicTaskHeader(task),
    ...(pending_requests?.length && { pending_requests }),
    ...(message_receipt != null && { message_receipt }),
    ...(!canOmitActivity(result, activity) && { activity }),
    result: publicResult(result),
  };
}

export function projectDaemonResult(command, result) {
  switch (command) {
    case 'status': case 'status-refresh': return result.status;
    case 'drain': case 'drain-status': case 'drain-abort': case 'activate-ready': return result;
    case 'agent-probe': return { evidence: result.evidence, status: result.status };
    case 'agent-models': return result.catalog ?? result;
    case 'create': case 'spawn':
      return { ...publicTaskHeader(result.task), session_id: result.task.session_id ?? null };
    case 'wait': {
      // List-mode response: kind=task_wait_many with a FLAT keyed object —
      // one key per distinct id carrying the wait body, plus an `error` key
      // collecting duplicated/unknown ids. Rekey by public numeric id.
      if (result.kind === 'task_wait_many') {
        const projected = {};
        const { error, kind: _kind, ...bodies } = result;
        for (const [id, body] of Object.entries(bodies)) {
          projected[publicTaskId(id)] = publicWaitBody(body);
        }
        if (error && typeof error === 'object') {
          const errorProjected = {};
          for (const [id, marker] of Object.entries(error)) {
            errorProjected[publicTaskId(id)] = marker;
          }
          projected.error = errorProjected;
        }
        return projected;
      }
      return publicWaitBody(result);
    }
    case 'list': return {
      tasks: result.tasks.map((task) => ({ ...publicTaskHeader(task), subagent: task.input_identity?.subagent ?? null })),
      next_cursor: result.next_cursor ?? null,
    };
    case 'active': return {
      tasks: result.tasks.map(({ agent_id, phase, subagent, session_id }) => ({ agent_id: publicTaskId(agent_id), phase, subagent, session_id })),
      truncated: result.truncated,
    };
    case 'send': return { message_id: result.message_id, disposition: result.disposition };
    case 'respond': return { ...result.outcome, policy_reason_code: result.outcome.policy_reason_code ?? null };
    case 'cancel': case 'close': return { task: publicTaskHeader(result.task) };
    case 'result': return {
      task: publicTask(result.task),
      result: publicResult(result.result),
      ...(result.instruction != null && { instruction: result.instruction }),
    };
    case 'observe': return { ...result.observation, agent_id: publicTaskId(result.observation.agent_id) };
    default: throw new CliError('PROTOCOL_ERROR', `daemon returned an unsupported result for ${command}`);
  }
}

export function callDaemon(socketPath, command, input, timeoutMs) {
  const { method, params } = methodFor(command, input);
  const effectiveTimeoutMs = timeoutMs ?? daemonTransportTimeoutMs(command, params);
  const request_id = requestId();
  const request = JSON.stringify({ request_id, method, params }) + '\n';
  if (Buffer.byteLength(request, 'utf8') > MAX_FRAME_BYTES) {
    throw new CliError('OVERSIZED', 'encoded RPC request exceeds frame cap', 2);
  }
  return new Promise((resolve, reject) => {
    const socket = net.createConnection(socketPath); let data = ''; let dataBytes = 0; let settled = false;
    const finish = (fn, value) => { if (!settled) { settled = true; socket.destroy(); fn(value); } };
    const timer = setTimeout(() => finish(reject, new CliError('SOCKET_UNAVAILABLE', `daemon socket unavailable: ${socketPath}`)), effectiveTimeoutMs);
    socket.setEncoding('utf8');
    // Keep the client write side open while the daemon processes the request.
    // A half-close is interpreted by the daemon as peer disconnect, which
    // would incorrectly interrupt long-polling wait requests.
    socket.on('connect', () => socket.write(request));
    socket.on('data', (chunk) => {
      dataBytes += Buffer.byteLength(chunk, 'utf8');
      if (dataBytes > MAX_RESPONSE_FRAME_BYTES) {
        finish(reject, new CliError('OVERSIZED', 'encoded RPC response exceeds frame cap', 2));
        return;
      }
      data += chunk;
      const newline = data.indexOf('\n');
      if (newline < 0) return;
      const line = data.slice(0, newline);
      if (!line) return;
      clearTimeout(timer);
      try {
        const response = JSON.parse(line);
        if (response.request_id !== request_id) finish(reject, new CliError('PROTOCOL_ERROR', 'daemon returned an RPC response for a different request'));
        else if (response.outcome === 'error') { const daemon = response.error || {}; const error = new CliError(daemon.code || 'DAEMON_ERROR', daemon.message || 'daemon request failed'); error.agentId = daemon.active_agent_id == null ? undefined : publicTaskId(daemon.active_agent_id); error.nativeError = daemon.native_error; error.daemonResponded = true; finish(reject, error); }
        else if (response.outcome === 'success') {
          try {
            const projected = projectDaemonResult(command, response.result);
            Object.defineProperty(projected, '__request_id', { value: request_id, enumerable: false });
            finish(resolve, projected);
          }
          catch (error) { finish(reject, error instanceof CliError ? error : new CliError('PROTOCOL_ERROR', 'daemon returned an invalid public result')); }
        }
        else finish(reject, new CliError('PROTOCOL_ERROR', 'daemon returned an invalid RPC response'));
      } catch { finish(reject, new CliError('PROTOCOL_ERROR', 'daemon returned invalid JSON')); }
    });
    socket.on('error', () => { clearTimeout(timer); finish(reject, new CliError('SOCKET_UNAVAILABLE', `daemon socket unavailable: ${socketPath}`)); });
    socket.on('close', () => { clearTimeout(timer); if (!settled) finish(reject, new CliError('SOCKET_UNAVAILABLE', 'daemon closed the RPC connection')); });
  });
}

export function parseDaemonInput(args) { try { return readJsonInput(args); } catch (error) { throw new CliError('INVALID_JSON', error.message, 2); } }
