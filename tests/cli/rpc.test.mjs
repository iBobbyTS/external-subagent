import assert from 'node:assert/strict';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { AGENT_PROBE_TRANSPORT_TIMEOUT_MS, SPAWN_TRANSPORT_TIMEOUT_MS, callDaemon, daemonTransportTimeoutMs, MAX_RESULT_CHUNK_BYTES, projectDaemonResult, waitTransportTimeoutMs } from '../../cli/rpc.mjs';

test('wait transport timeout covers maximum wait without sleeping', () => {
  assert.equal(waitTransportTimeoutMs(0), 5000);
  assert.equal(waitTransportTimeoutMs(), 295000);
  assert.equal(waitTransportTimeoutMs(299), 304000);
  assert.equal(waitTransportTimeoutMs(600), 605000);
  assert.throws(() => waitTransportTimeoutMs(601), /wait_time/);
});

test('spawn transport timeout is 150s with margin over daemon bound', () => {
  assert.equal(SPAWN_TRANSPORT_TIMEOUT_MS, 150_000);
  assert.equal(daemonTransportTimeoutMs('spawn'), 150_000);
  assert.equal(daemonTransportTimeoutMs('create'), 150_000);
});

test('probe transport timeout covers local, two runtime deadlines, and cleanup', () => {
  assert.equal(daemonTransportTimeoutMs('agent-probe'), AGENT_PROBE_TRANSPORT_TIMEOUT_MS);
  assert.equal(daemonTransportTimeoutMs('agent-models'), AGENT_PROBE_TRANSPORT_TIMEOUT_MS);
  assert.ok(AGENT_PROBE_TRANSPORT_TIMEOUT_MS >= 187000);
});
import { CliError } from '../../cli/errors.mjs';
import { DAEMON_HELP } from '../../cli/main.mjs';

// Windows has no filesystem Unix-domain sockets: these fixtures bind *.sock
// paths, while the product's win32 transport is the named pipe
// \\.\pipe\external-subagent-daemon (covered by the Rust pipe tests).
const win32Sockets = process.platform === 'win32'
  ? 'win32 cannot bind a filesystem *.sock fixture; the product uses \\\\.\\pipe\\external-subagent-daemon'
  : false;

test('CLI help documents JSON list scope instead of nonexistent flags', () => {
  assert.match(DAEMON_HELP, /list JSON requires repository \(workspace is an alias\)/u);
  assert.doesNotMatch(DAEMON_HELP, /--repository|--workspace/u);
});

test('CLI sends daemon RPC and preserves success result', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `zcode-cli-rpc-${process.pid}-${Date.now()}.sock`);
  let clientEnded = false;
  const server = net.createServer((socket) => {
    let body = '';
    socket.on('end', () => { clientEnded = true; });
    socket.on('data', (chunk) => {
      body += chunk;
      if (!body.includes('\n')) return;
      const request = JSON.parse(body);
      assert.equal(Object.hasOwn(request, 'version'), false, 'requests carry no custom protocol version');
      assert.equal(request.method, 'task_wait');
      assert.equal(request.params.agent_id, '10000001');
      socket.end(JSON.stringify({
        request_id: request.request_id,
        outcome: 'success',
        result: {
          kind: 'task_wait',
          task: { agent_id: '10000001', status: 'running' },
          pending_requests: [{ request_id: 'read-1', kind: 'permission', tool_name: 'Read', operation: 'read', summary: 'target input.txt' }],
          activity: { latest_text_tail: '', latest_text_truncated: false, tool_calls_last_60s: 0, telemetry_status: 'degraded', diagnostics: [{ source: 'zcode_session', reason: 'malformed', impact: { scope: 'known', dimensions: ['tools'] }, discriminator: 'tool.updated', count: 1, last_observed_at: 1700000000123 }], diagnostics_truncated: false },
          result: null,
          timed_out: false,
        },
      }) + '\n');
    });
  });
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    const result = await callDaemon(socketPath, 'wait', { agent_id: 10000001, wait_time: 0 });
    assert.equal(clientEnded, false, 'sending a request must not half-close the RPC socket');
    assert.deepEqual(result.task, { agent_id: 10000001, status: 'running' });
    assert.equal(result.result, null);
    assert.equal(result.pending_requests[0].tool_name, 'Read');
    assert.equal(Object.hasOwn(result.activity, 'latest_reasoning'), false);
    assert.equal(result.activity.telemetry_status, 'degraded');
    assert.deepEqual(result.activity.diagnostics, [{ source: 'zcode_session', reason: 'malformed', impact: { scope: 'known', dimensions: ['tools'] }, discriminator: 'tool.updated', count: 1, last_observed_at: 1700000000123 }]);
    assert.equal(result.activity.diagnostics_truncated, false);
    assert.equal(result.timed_out, false);
    assert.equal(result.kind, undefined);
  }
  finally { await new Promise((resolve) => server.close(resolve)); }
});

test('CLI preserves daemon error code, message, and active agent id', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `zcode-cli-rpc-error-${process.pid}-${Date.now()}.sock`);
  const server = net.createServer((socket) => { socket.once('data', (chunk) => { const request = JSON.parse(chunk); socket.end(JSON.stringify({ request_id: request.request_id, outcome: 'error', error: { code: 'not_found', message: 'task was not found', active_agent_id: 10000002, native_error: { truncated: false, total_bytes: 42, limit_bytes: 1048576, original: { message: 'native original', code: 'rate_limit' } } } }) + '\n'); }); });
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try { await assert.rejects(() => callDaemon(socketPath, 'result', { agent_id: 10000002 }), (error) => error instanceof CliError && error.code === 'not_found' && error.agentId === 10000002 && error.nativeError?.original?.message === 'native original' && error.nativeError?.limit_bytes === 1048576); }
  finally { await new Promise((resolve) => server.close(resolve)); }
});

test('CLI rejects daemon responses for a different request id', { skip: win32Sockets }, async () => {
  for (const [index, response] of [
    { request_id: 'other-request', outcome: 'success', result: {} },
    { request_id: null, outcome: 'success', result: {} },
  ].entries()) {
    const socketPath = path.join(os.tmpdir(), `zcode-cli-rpc-protocol-${process.pid}-${Date.now()}-${index}.sock`);
    const server = net.createServer((socket) => { socket.once('data', () => socket.end(JSON.stringify(response) + '\n')); });
    await new Promise((resolve) => server.listen(socketPath, resolve));
    try { await assert.rejects(() => callDaemon(socketPath, 'result', { agent_id: 10000001 }), (error) => error instanceof CliError && error.code === 'PROTOCOL_ERROR'); }
    finally { await new Promise((resolve) => server.close(resolve)); }
  }
});

test('CLI rejects obsolete protocol fields before connecting', () => {
  assert.throws(() => callDaemon(path.join(os.tmpdir(), 'x'), 'wait', { agent_id: 10000001, after_revision: 0 }), /after_revision/);
  assert.throws(() => callDaemon(path.join(os.tmpdir(), 'x'), 'send', { agent_id: 10000001, mode: 'invalid', content: 'x' }), /mode/);
  assert.throws(() => callDaemon(path.join(os.tmpdir(), 'x'), 'respond', { agent_id: 10000001, request_id: 'r', decision: 'deny', reason: 'because' }), /reason/);
});

test('CLI rejects the removed wait capability handshake before connecting', () => {
  assert.throws(() => callDaemon(path.join(os.tmpdir(), 'x'), 'wait', { agent_id: 10000001, supports_answer: true }), /supports_answer/u);
});

test('CLI forwards wait message_id when declared', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `zcode-cli-wait-receipt-${process.pid}-${Date.now()}.sock`);
  const server = net.createServer((socket) => { socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    assert.deepEqual(request.params, { agent_id: '10000001', wait_time: 0, message_id: 'message-1' });
    socket.end(JSON.stringify({
      request_id: request.request_id,
      outcome: 'success',
      result: {
        kind: 'task_wait',
        task: { agent_id: '10000001', status: 'running' },
        pending_requests: [],
        activity: { latest_text_tail: '', latest_text_truncated: false, tool_calls_last_60s: 0, telemetry_status: 'healthy' },
        result: null, timed_out: true,
        message_receipt: { message_id: 'message-1', state: 'queued', failure_code: null },
      },
    }) + '\n');
  }); });
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    const result = await callDaemon(socketPath, 'wait', { agent_id: 10000001, wait_time: 0, message_id: 'message-1' });
    assert.deepEqual(result.message_receipt, { message_id: 'message-1', state: 'queued', failure_code: null });
    assert.equal(Object.hasOwn(result, 'pending_requests'), false);
    assert.equal(result.timed_out, true);
    assert.equal(result.result, null);
    assert.equal(result.activity.telemetry_status, 'healthy');
  } finally { await new Promise((resolve) => server.close(resolve)); }
});

test('CLI omits send message_id for daemon generation and projects the returned id', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `zcode-cli-send-${process.pid}-${Date.now()}.sock`);
  let observedParams;
  const server = net.createServer((socket) => { socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    observedParams = request.params;
    socket.end(JSON.stringify({ request_id: request.request_id, outcome: 'success', result: { kind: 'message', message_id: 'subagent-message-generated', disposition: 'queued', task: { agent_id: '10000001', phase: 'RUNNING', outcome: null, reason_code: null, stop_requested: false, close_requested: false, closed: false, reaped: false } } }) + '\n');
  }); });
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    const result = await callDaemon(socketPath, 'send', { agent_id: 10000001, mode: 'queue', content: 'continue' });
    assert.deepEqual(observedParams, { agent_id: '10000001', mode: 'queue', content: 'continue' });
    assert.deepEqual(result, { message_id: 'subagent-message-generated', disposition: 'queued' });
  } finally { await new Promise((resolve) => server.close(resolve)); }
});

test('CLI rejects list without repository or workspace scope before connecting', async () => {
  assert.throws(() => callDaemon(path.join(os.tmpdir(), `missing-zcode-list-${process.pid}.sock`), 'list', {}), (error) => error instanceof CliError && error.code === 'INVALID_ARGUMENT');
});

test('CLI maps workspace list scope to daemon repository scope', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `zcode-cli-rpc-list-${process.pid}-${Date.now()}.sock`);
  const server = net.createServer((socket) => { socket.once('data', (chunk) => { const request = JSON.parse(chunk); assert.equal(request.params.repository, '/workspace'); socket.end(JSON.stringify({ request_id: request.request_id, outcome: 'success', result: { tasks: [] } }) + '\n'); }); });
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try { await callDaemon(socketPath, 'list', { workspace: '/workspace' }); }
  finally { await new Promise((resolve) => server.close(resolve)); }
});

test('CLI passes list agent filter and returns only persisted subagent with each header', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `external-cli-list-identity-${process.pid}-${Date.now()}.sock`);
  const identity = {
    subagent: 'zcode', config_revision: 7, adapter_version: '0.1.0', model: null, model_source: 'native',
    effort: null, workspace_path: '/workspace', permission_mode: 'build',
  };
  const server = net.createServer((socket) => socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    assert.equal(request.method, 'task_list');
    assert.equal(request.params.subagent, 'future-provider');
    socket.end(`${JSON.stringify({ request_id: request.request_id, outcome: 'success', result: {
      kind: 'task_listed', next_cursor: 'page-2', tasks: [
        { agent_id: '10000001', status: 'running', session_id: 'session-123', input_identity: identity },
        { agent_id: '10000002', status: 'closed', session_id: null, input_identity: null },
      ],
    } })}\n`);
  }));
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    const result = await callDaemon(socketPath, 'list', { subagent: 'future-provider', repository: '/workspace' });
    assert.deepEqual(result, {
      tasks: [
        { agent_id: 10000001, status: 'running', subagent: 'zcode' },
        { agent_id: 10000002, status: 'closed', subagent: null },
      ],
      next_cursor: 'page-2',
    });
  } finally { await new Promise((resolve) => server.close(resolve)); }
});

test('CLI spawn wire forwards effort beside the manifest without leaking it inside', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `external-cli-spawn-effort-${process.pid}-${Date.now()}.sock`);
  const seen = [];
  const server = net.createServer((socket) => socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    seen.push(request);
    socket.end(JSON.stringify({ request_id: request.request_id, outcome: 'success', result: { kind: 'general_submitted', task: { agent_id: '10000001', status: 'running', session_id: 'session-123', input_identity: null } } }) + '\n');
  }));
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    const res1 = await callDaemon(socketPath, 'spawn', { subagent: 'zcode', repository: '/workspace', prompt: 'hi', effort: 'high' });
    assert.deepEqual(res1, { agent_id: 10000001, status: 'running', session_id: 'session-123' });
    await callDaemon(socketPath, 'spawn', { subagent: 'zcode', repository: '/workspace', prompt: 'hi' });
  } finally { await new Promise((resolve) => server.close(resolve)); }
  assert.equal(seen[0].method, 'submit_general');
  assert.equal(seen[0].params.effort, 'high');
  assert.equal(Object.hasOwn(seen[0].params.manifest, 'effort'), false);
  assert.equal(seen[1].params.effort, undefined);
  assert.equal(Object.hasOwn(seen[1].params, 'effort'), false);
  assert.throws(() => callDaemon(path.join(os.tmpdir(), `missing-spawn-effort-${process.pid}.sock`), 'spawn', { repository: '/r', prompt: 'hi', effort: null }), (error) => error instanceof CliError && error.code === 'INVALID_ARGUMENT');
});

test('CLI spawn wire forwards developer_instructions beside the manifest without leaking it inside', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `external-cli-spawn-di-${process.pid}-${Date.now()}.sock`);
  const seen = [];
  const server = net.createServer((socket) => socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    seen.push(request);
    socket.end(JSON.stringify({ request_id: request.request_id, outcome: 'success', result: { kind: 'general_submitted', task: { agent_id: '10000001', status: 'running', session_id: 'session-123', input_identity: null } } }) + '\n');
  }));
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    const res1 = await callDaemon(socketPath, 'spawn', { subagent: 'zcode', repository: '/workspace', prompt: 'hi', developer_instructions: 'Be concise' });
    assert.deepEqual(res1, { agent_id: 10000001, status: 'running', session_id: 'session-123' });
    // A whitespace-only value stays on the wire verbatim: the daemon owns the
    // trimmed-empty → not-provided normalization (single source of truth).
    await callDaemon(socketPath, 'spawn', { subagent: 'zcode', repository: '/workspace', prompt: 'hi', developer_instructions: '  ' });
    await callDaemon(socketPath, 'spawn', { subagent: 'zcode', repository: '/workspace', prompt: 'hi' });
  } finally { await new Promise((resolve) => server.close(resolve)); }
  assert.equal(seen[0].method, 'submit_general');
  assert.equal(seen[0].params.developer_instructions, 'Be concise');
  assert.equal(Object.hasOwn(seen[0].params.manifest, 'developer_instructions'), false);
  assert.equal(seen[1].params.developer_instructions, '  ');
  assert.equal(seen[2].params.developer_instructions, undefined);
  assert.equal(Object.hasOwn(seen[2].params, 'developer_instructions'), false);
  assert.throws(() => callDaemon(path.join(os.tmpdir(), `missing-spawn-di-${process.pid}.sock`), 'spawn', { repository: '/r', prompt: 'hi', developer_instructions: null }), (error) => error instanceof CliError && error.code === 'INVALID_ARGUMENT');
});

test('CLI applies documented list and result defaults before connecting', { skip: win32Sockets }, async () => {
  for (const [command, input, expected] of [
    ['list', { repository: '/workspace' }, { phase: null, outcome: null, cursor: null, limit: 100 }],
    ['result', { agent_id: 10000001 }, { offset: 0, limit: MAX_RESULT_CHUNK_BYTES }],
  ]) {
    const socketPath = path.join(os.tmpdir(), `zcode-cli-rpc-default-${command}-${process.pid}-${Date.now()}.sock`);
    const server = net.createServer((socket) => { socket.once('data', (chunk) => {
      const request = JSON.parse(chunk);
      for (const [name, value] of Object.entries(expected)) assert.deepEqual(request.params[name], value);
      const result = command === 'list'
        ? { kind: 'task_listed', tasks: [], next_cursor: null }
        : { kind: 'task_result', task: { agent_id: '10000001', status: 'running', session_id: null, input_identity: null }, result: null };
      socket.end(JSON.stringify({ request_id: request.request_id, outcome: 'success', result }) + '\n');
    }); });
    await new Promise((resolve) => server.listen(socketPath, resolve));
    try { await callDaemon(socketPath, command, input); }
    finally { await new Promise((resolve) => server.close(resolve)); }
  }
});

test('CLI observe uses the shared read-only daemon snapshot without adding fields', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `zcode-cli-rpc-observe-${process.pid}-${Date.now()}.sock`);
  const observation = {
    agent_id: 10000001,
    tools: [],
    reasoning: { text: '', truncated: false },
    coverage: { tool_history_complete: false, reasoning_complete: false, dropped_events: 0 },
  };
  const server = net.createServer((socket) => { socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    assert.equal(request.method, 'task_observe');
    assert.deepEqual(request.params, { agent_id: '10000001' });
    socket.end(`${JSON.stringify({ request_id: request.request_id, outcome: 'success', result: { kind: 'task_observed', observation } })}\n`);
  }); });
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    assert.deepEqual(await callDaemon(socketPath, 'observe', { agent_id: 10000001 }), { ...observation, agent_id: 10000001 });
  } finally { await new Promise((resolve) => server.close(resolve)); }
});

test('CLI public projection removes private RPC fields and result digest', () => {
  const task = { agent_id: '10000001', status: 'completed', session_id: null, input_identity: null };
  const projected = projectDaemonResult('result', {
    kind: 'task_result',
    task,
    instruction: null,
    result: { outcome: 'COMPLETED', final_text: 'ok', partial: false, result_sha256: 'private', offset: 0, total_bytes: 2, next_offset: null, complete: true },
  });
  assert.deepEqual(Object.keys(projected).sort(), ['result', 'task']);
  assert.deepEqual(projected.task, { agent_id: 10000001, status: 'completed', session_id: null, input_identity: null });
  // A legacy daemon frame may still carry the retired digest or the retired
  // completeness flag; the projection must not forward either.
  assert.deepEqual(projected.result, { outcome: 'COMPLETED', final_text: 'ok', partial: false, next_offset: null });
});

test('CLI result retains task identity, failure details and any daemon advisory', () => {
  const task = { agent_id: '10000001', status: 'failed', session_id: 'session-123', input_identity: { subagent: 'zcode', model: 'foo' } };
  const result = { outcome: 'FAILED', final_text: 'bad model', partial: true, next_offset: null, reason_code: 'MODEL_REJECTED', failure_message: 'unknown model: foo' };
  const instruction = 'Check runtime versions.';
  const projected = projectDaemonResult('result', { task, result: { ...result, offset: 0, total_bytes: 9 }, instruction });
  assert.deepEqual(projected, { task: { ...task, agent_id: 10000001 }, result, instruction });
});

test('CLI wait and result retain offsets on both ends of a multi-page result', () => {
  const task = { agent_id: '10000001', status: 'completed' };
  const base = { outcome: 'COMPLETED', partial: false, total_bytes: 6 };
  for (const page of [
    { ...base, final_text: '你', offset: 0, next_offset: 3 },
    { ...base, final_text: '好', offset: 3, next_offset: null },
  ]) {
    const body = { task, activity: { telemetry_status: 'healthy' }, timed_out: false, result: { ...page, reason_code: null, failure_message: null } };
    assert.deepEqual(projectDaemonResult('result', body).result, page);
    assert.deepEqual(projectDaemonResult('wait', body).result, page);
  }
});

test('CLI wait omits activity only for a healthy, unqualified completion', () => {
  const task = { agent_id: '10000001', status: 'completed' };
  const result = { outcome: 'completed', partial: false, final_text: 'ok', offset: 0, total_bytes: 2, next_offset: null };
  const activity = { telemetry_status: 'healthy', diagnostics: [], diagnostics_truncated: false, latest_text_tail: 'done' };
  const wait = (resultFields, activityFields) => projectDaemonResult('wait', {
    task, result: { ...result, ...resultFields }, activity: { ...activity, ...activityFields },
    timed_out: false, pending_requests: [], message_receipt: null,
  });
  assert.deepEqual(wait({}, { model_activity: { phase: 'completed' } }), {
    task: { agent_id: 10000001, status: 'completed' }, timed_out: false,
    result: { outcome: 'completed', partial: false, final_text: 'ok', next_offset: null },
  });
  for (const fields of [
    { outcome: 'FAILED' }, { partial: true }, { reason_code: 'REASON' }, { failure_message: 'details' },
  ]) {
    const projected = wait(fields, {});
    assert.deepEqual(projected.activity, activity, JSON.stringify(fields));
    assert.deepEqual(projected.result, { outcome: result.outcome, partial: false, final_text: result.final_text, next_offset: null, ...fields });
  }
  for (const fields of [
    { telemetry_status: 'degraded' }, { telemetry_status: 'unavailable' }, { telemetry_status: undefined },
    { diagnostics: [{ reason: 'malformed' }] }, { diagnostics_truncated: true },
    ...['started', 'failed', 'retry_scheduled', 'stream_stalled'].map((phase) => ({ model_activity: { phase } })),
  ]) {
    assert.deepEqual(wait({}, fields).activity, { ...activity, ...fields }, JSON.stringify(fields));
  }
});

test('CLI rejects the removed result question paging before connecting', () => {
  assert.throws(
    () => callDaemon(path.join(os.tmpdir(), 'x'), 'result', { agent_id: 10000001, request_id: 'question-1' }),
    (error) => error.code === 'INVALID_ARGUMENT' && /unsupported field/.test(error.message),
  );
  assert.throws(
    () => callDaemon(path.join(os.tmpdir(), 'x'), 'result', { agent_id: 10000001, bogus: true }),
    (error) => error.code === 'INVALID_ARGUMENT' && /unsupported field/.test(error.message),
  );
});

test('CLI reports unavailable daemon socket', async () => {
  await assert.rejects(() => callDaemon(path.join(os.tmpdir(), `missing-zcode-${process.pid}.sock`), 'cancel', { agent_id: 10000001 }), (error) => error.code === 'SOCKET_UNAVAILABLE');
});

test('CLI accepts a response exactly at the 2MiB frame cap and rejects one byte over', { skip: win32Sockets }, async () => {
  const responseFor = (request, targetBytes) => {
    const response = { request_id: request.request_id, outcome: 'success', result: { tasks: [] }, padding: '' };
    const base = Buffer.byteLength(JSON.stringify(response), 'utf8');
    response.padding = 'x'.repeat(Math.max(0, targetBytes - base));
    while (Buffer.byteLength(JSON.stringify(response), 'utf8') < targetBytes) response.padding += 'x';
    while (Buffer.byteLength(JSON.stringify(response), 'utf8') > targetBytes) response.padding = response.padding.slice(0, -1);
    return JSON.stringify(response) + '\n';
  };
  for (const [targetBytes, expectedError] of [[2 * 1024 * 1024 - 1, false], [2 * 1024 * 1024, true]]) {
    const socketPath = path.join(os.tmpdir(), `zcode-cli-rpc-cap-${process.pid}-${targetBytes}.sock`);
    const server = net.createServer((socket) => {
      let body = '';
      socket.on('data', (chunk) => { body += chunk; if (body.includes('\n')) socket.end(responseFor(JSON.parse(body), targetBytes)); });
    });
    await new Promise((resolve) => server.listen(socketPath, resolve));
    try {
      const call = callDaemon(socketPath, 'list', { repository: '/workspace' });
      if (expectedError) await assert.rejects(call, (error) => error instanceof CliError && error.code === 'OVERSIZED');
      else await call;
    } finally { await new Promise((resolve) => server.close(resolve)); }
  }
});

test('CLI rejects a chunked response that exceeds the cap before newline', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `zcode-cli-rpc-chunked-${process.pid}-${Date.now()}.sock`);
  const server = net.createServer((socket) => socket.once('data', () => {
    socket.write(Buffer.alloc(1024 * 1024, 0x78));
    setImmediate(() => socket.end(Buffer.alloc(1024 * 1024 + 1, 0x78)));
  }));
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try { await assert.rejects(() => callDaemon(socketPath, 'list', { repository: '/workspace' }), (error) => error instanceof CliError && error.code === 'OVERSIZED'); }
  finally { await new Promise((resolve) => server.close(resolve)); }
});

test('CLI preserves a maximum control and Unicode result page', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `zcode-cli-rpc-result-${process.pid}-${Date.now()}.sock`);
  const expected = '\u0001'.repeat(100000) + '你好🙂';
  const server = net.createServer((socket) => socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    socket.end(JSON.stringify({ request_id: request.request_id, outcome: 'success', result: { kind: 'task_result', task: { agent_id: '10000001', status: 'completed', session_id: null, input_identity: null }, result: { outcome: 'COMPLETED', final_text: expected, partial: false, offset: 0, total_bytes: Buffer.byteLength(expected), next_offset: null, complete: true } } }) + '\n');
  }));
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try { const result = await callDaemon(socketPath, 'result', { agent_id: 10000001, limit: 100000 }); assert.equal(result.result.final_text, expected); }
  finally { await new Promise((resolve) => server.close(resolve)); }
});

test('send mode is required and rejects invalid values before connecting', () => {
  for (const mode of [undefined, null, 'invalid', 0, {}]) {
    assert.throws(() => callDaemon('/no-such-socket', 'send', { agent_id: 10000001, mode, content: 'x' }),
      (error) => error instanceof CliError && error.code === 'VALIDATION');
  }
});

test('send forwards both modes and preserves each disposition', { skip: win32Sockets }, async () => {
  for (const [mode, disposition] of [['queue', 'delivered'], ['queue', 'queued'], ['steer', 'delivered']]) {
    const socketPath = path.join(os.tmpdir(), `es-send-mode-${process.pid}-${Date.now()}.sock`);
    const server = net.createServer((socket) => socket.once('data', (chunk) => {
      const request = JSON.parse(chunk);
      assert.equal(request.params.mode, mode);
      socket.end(JSON.stringify({ request_id: request.request_id, outcome: 'success', result: { kind: 'message', message_id: 'mode-message', disposition } }) + '\n');
    }));
    await new Promise((resolve) => server.listen(socketPath, resolve));
    try {
      assert.deepEqual(await callDaemon(socketPath, 'send', { agent_id: 10000001, mode, content: 'x' }), { message_id: 'mode-message', disposition });
    } finally { await new Promise((resolve) => server.close(resolve)); }
  }
});

test('CLI preserves the steer_unsupported daemon error code', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `es-send-unsupported-${process.pid}-${Date.now()}.sock`);
  const server = net.createServer((socket) => socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    assert.equal(request.params.mode, 'steer');
    socket.end(JSON.stringify({ request_id: request.request_id, outcome: 'error', error: { code: 'steer_unsupported', message: 'steer_unsupported' } }) + '\n');
  }));
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    await assert.rejects(callDaemon(socketPath, 'send', { agent_id: 10000001, mode: 'steer', content: 'x' }),
      (error) => error instanceof CliError && error.code === 'steer_unsupported');
  } finally { await new Promise((resolve) => server.close(resolve)); }
});

test('wait list mode sends an id array and projects keyed waits', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `es-wait-many-${process.pid}-${Date.now()}.sock`);
  const server = net.createServer((socket) => socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    assert.equal(request.method, 'task_wait');
    assert.deepEqual(request.params.agent_id, ['10000001', '10000002']);
    assert.equal(request.params.wait_time, 0);
    assert.equal('message_id' in request.params, false);
    const flat = {
      kind: 'task_wait_many',
      '10000001': {
        task: { agent_id: '10000001', status: 'terminal' },
        pending_requests: [],
        activity: { latest_text_tail: '', latest_text_truncated: false, tool_calls_last_60s: 0, telemetry_status: 'healthy' },
        result: { outcome: 'COMPLETED', final_text: 'done', partial: false, offset: 0, total_bytes: 4, next_offset: null, reason_code: null, failure_message: null },
        timed_out: false,
        message_receipt: null,
      },
      error: { '10000002': 'duplicated' },
    };
    socket.end(JSON.stringify({
      request_id: request.request_id,
      outcome: 'success',
      result: flat,
    }) + '\n');
  }));
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    const result = await callDaemon(socketPath, 'wait', { agent_id: [10000001, 10000002], wait_time: 0 });
    assert.deepEqual(Object.keys(result).sort(), ['10000001', 'error']);
    assert.deepEqual(result['10000001'].task, { agent_id: 10000001, status: 'terminal' });
    assert.equal(result['10000001'].result.final_text, 'done');
    assert.deepEqual(result.error, { '10000002': 'duplicated' });
  } finally { await new Promise((resolve) => server.close(resolve)); }
});

test('wait list mode rejects malformed id lists before connecting', () => {
  assert.throws(() => callDaemon(path.join(os.tmpdir(), 'x'), 'wait', { agent_id: [], wait_time: 0 }), /at least one/u);
  assert.throws(() => callDaemon(path.join(os.tmpdir(), 'x'), 'wait', { agent_id: [10000001, 10000002, 10000003, 10000004, 10000005, 10000006, 10000007, 10000008, 10000009, 10000010, 10000011, 10000012, 10000013, 10000014, 10000015, 10000016, 10000017], wait_time: 0 }), /at most 16/u);
  assert.throws(() => callDaemon(path.join(os.tmpdir(), 'x'), 'wait', { agent_id: [10000001], message_id: 'm-1' }), /message_id/u);
  assert.throws(() => callDaemon(path.join(os.tmpdir(), 'x'), 'wait', { agent_id: [10000001, 123], wait_time: 0 }), /agent_id/u);
});

test('wait any mode sends its explicit policy and projects keyed waits', { skip: win32Sockets }, async () => {
  const socketPath = path.join(os.tmpdir(), `es-wait-many-${process.pid}-${Date.now()}.sock`);
  const server = net.createServer((socket) => socket.once('data', (chunk) => {
    const request = JSON.parse(chunk);
    assert.equal(request.method, 'task_wait');
      assert.equal(request.params.wait_mode, 'any');
    assert.deepEqual(request.params.agent_id, ['10000001', '10000002']);
    assert.equal(request.params.wait_time, 0);
    assert.equal('message_id' in request.params, false);
    const flat = {
      kind: 'task_wait_many',
      '10000001': {
        task: { agent_id: '10000001', status: 'terminal' },
        pending_requests: [],
        activity: { latest_text_tail: '', latest_text_truncated: false, tool_calls_last_60s: 0, telemetry_status: 'healthy' },
        result: { outcome: 'COMPLETED', final_text: 'done', partial: false, offset: 0, total_bytes: 4, next_offset: null, reason_code: null, failure_message: null },
        timed_out: false,
        message_receipt: null,
      },
      error: { '10000002': 'duplicated' },
    };
    socket.end(JSON.stringify({
      request_id: request.request_id,
      outcome: 'success',
      result: flat,
    }) + '\n');
  }));
  await new Promise((resolve) => server.listen(socketPath, resolve));
  try {
    const result = await callDaemon(socketPath, 'wait', { agent_id: [10000001, 10000002], wait_time: 0, wait_mode: 'any' });
    assert.deepEqual(Object.keys(result).sort(), ['10000001', 'error']);
    assert.deepEqual(result['10000001'].task, { agent_id: 10000001, status: 'terminal' });
    assert.equal(result['10000001'].result.final_text, 'done');
    assert.deepEqual(result.error, { '10000002': 'duplicated' });
  } finally { await new Promise((resolve) => server.close(resolve)); }
});
