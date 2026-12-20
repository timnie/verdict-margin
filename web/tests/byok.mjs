// Comprehensive BYOK multi-provider, wire-protocol, resilience, model discovery,
// and storage-isolation test suite against a real local node:http mock server.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import {
  clearSniperStorage,
  detectSniperProtocol,
  extractSniperReply,
  fetchSniperModels,
  isAzureEndpoint,
  isReasoningModel,
  loadPresetConfig,
  loadSniperConfig,
  resolveSniperEndpoint,
  runDirectSniper,
  saveSniperConfig,
  SNIPER_PRESET_ORDER,
  SNIPER_PRESETS,
  SniperError,
  stripThinkBlocks,
  testSniperConnection,
} from '../src/sniper.ts';

function makeMemoryStorage() {
  const map = new Map();
  return {
    get length() { return map.size; },
    key(i) { return [...map.keys()][i] ?? null; },
    getItem(k) { return map.has(k) ? map.get(k) : null; },
    setItem(k, v) { map.set(String(k), String(v)); },
    removeItem(k) { map.delete(k); },
    clear() { map.clear(); },
  };
}

globalThis.localStorage = makeMemoryStorage();
globalThis.sessionStorage = makeMemoryStorage();

// 1. Curated preset catalog completeness
assert.equal(SNIPER_PRESET_ORDER.length, 18, 'expected 18 curated presets');
for (const id of [
  'openai', 'anthropic', 'gemini', 'openrouter', 'xai', 'groq', 'mistral', 'together',
  'deepseek', 'qwen', 'volcengine', 'moonshot', 'zhipu', 'siliconflow',
  'azure', 'ollama', 'lmstudio', 'custom',
]) {
  assert.ok(SNIPER_PRESETS[id], `missing preset ${id}`);
  if (id !== 'custom') {
    assert.ok(SNIPER_PRESETS[id].models.length > 0, `preset ${id} should have curated models`);
  }
}

// 2. Smart Base URL normalization & protocol auto-detection
assert.equal(
  resolveSniperEndpoint('https://api.openai.com', 'gpt-4o-mini', 'auto', 'openai').url,
  'https://api.openai.com/v1/chat/completions',
);
assert.equal(
  resolveSniperEndpoint('https://api.openai.com/v1', 'gpt-4o-mini', 'auto', 'openai').url,
  'https://api.openai.com/v1/chat/completions',
);
assert.equal(
  resolveSniperEndpoint('https://my-relay.example/v1/', 'gpt-4o-mini', 'auto', 'custom').url,
  'https://my-relay.example/v1/chat/completions',
);
assert.equal(
  resolveSniperEndpoint('https://api.openai.com/v1/chat/completions', 'gpt-4o-mini', 'auto', 'openai').url,
  'https://api.openai.com/v1/chat/completions',
);
{
  const lm = resolveSniperEndpoint('http://127.0.0.1:1234/v1', 'local-model', 'auto', 'lmstudio');
  assert.equal(lm.url, 'http://127.0.0.1:1234/v1/chat/completions');
  assert.equal(lm.isLocal, true);
}
{
  const ol = resolveSniperEndpoint('http://127.0.0.1:11434', 'qwen2.5:7b', 'auto', 'ollama');
  assert.equal(ol.url, 'http://127.0.0.1:11434/v1/chat/completions');
  assert.equal(ol.isLocal, true);
}
{
  const verb = resolveSniperEndpoint('https://relay.example/custom-path?k=1#', 'foo', 'auto', 'custom');
  assert.equal(verb.url, 'https://relay.example/custom-path?k=1');
  assert.equal(verb.verbatim, true);
}
{
  const ant = resolveSniperEndpoint('https://api.anthropic.com', 'claude-sonnet-4-6', 'auto', 'custom');
  assert.equal(ant.protocol, 'anthropic');
  assert.equal(ant.url, 'https://api.anthropic.com/v1/messages');
  assert.equal(detectSniperProtocol('https://relay.example/v1/messages'), 'anthropic');
}
{
  const resp = resolveSniperEndpoint('https://api.openai.com/v1/responses', 'gpt-4.1', 'auto', 'custom');
  assert.equal(resp.protocol, 'openai-responses');
  assert.equal(resp.url, 'https://api.openai.com/v1/responses');
  const switched = resolveSniperEndpoint('https://api.openai.com/v1/chat/completions', 'gpt-4.1', 'openai-responses', 'openai');
  assert.equal(switched.url, 'https://api.openai.com/v1/responses');
}
{
  const gemNative = resolveSniperEndpoint('https://generativelanguage.googleapis.com', 'gemini-2.5-flash', 'auto', 'gemini');
  assert.equal(gemNative.protocol, 'gemini-native');
  assert.equal(gemNative.url, 'https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent');
  const gemOai = resolveSniperEndpoint('https://generativelanguage.googleapis.com/v1beta/openai', 'gemini-2.5-flash', 'auto', 'gemini');
  assert.equal(gemOai.protocol, 'openai-chat');
  assert.equal(gemOai.url, 'https://generativelanguage.googleapis.com/v1beta/openai/chat/completions');
  const gemForcedOai = resolveSniperEndpoint('https://generativelanguage.googleapis.com', 'gemini-2.5-flash', 'openai-chat', 'gemini');
  assert.equal(gemForcedOai.url, 'https://generativelanguage.googleapis.com/v1beta/openai/chat/completions');
}
{
  const az = resolveSniperEndpoint('https://my-org.openai.azure.com', 'gpt-4o-mini', 'auto', 'custom');
  assert.equal(az.isAzure, true);
  assert.equal(isAzureEndpoint('https://my-org.openai.azure.com'), true);
  assert.equal(az.url, 'https://my-org.openai.azure.com/openai/deployments/gpt-4o-mini/chat/completions?api-version=2024-10-21');
  const azVer = resolveSniperEndpoint(
    'https://my-org.openai.azure.com/openai/deployments/prod/chat/completions?api-version=2024-06-01',
    'prod',
    'auto',
    'azure',
  );
  assert.equal(azVer.url, 'https://my-org.openai.azure.com/openai/deployments/prod/chat/completions?api-version=2024-06-01');
}

// 3. Reasoning model detection & <think> stripping
for (const m of ['o1', 'o3-mini', 'o4-mini', 'gpt-5', 'gpt-5-mini', 'deepseek-reasoner', 'deepseek-ai/DeepSeek-R1', 'qwq-plus', 'claude-3-7-sonnet-thinking']) {
  assert.equal(isReasoningModel(m), true, `expected ${m} to be reasoning model`);
}
for (const m of ['gpt-4o-mini', 'gpt-4.1', 'claude-sonnet-4-6', 'deepseek-chat', 'gemini-2.5-flash']) {
  assert.equal(isReasoningModel(m), false, `expected ${m} NOT to be reasoning model`);
}
assert.equal(
  stripThinkBlocks('  <think>step 1\nstep 2</think>\n[VM-BATCH:abc]\n#0 | faithful'),
  '[VM-BATCH:abc]\n#0 | faithful',
);
assert.equal(
  extractSniperReply({
    choices: [{ message: { content: [{ type: 'reasoning', text: 'secret' }, { type: 'text', text: '<think>hmm</think>#0 | faithful' }] } }],
  }, 'openai-chat'),
  '#0 | faithful',
);

// 4. Local mock HTTP server testing all wire protocols, retries, discovery & diagnostics
let retry429Count = 0;
let retry503Count = 0;
let always429Count = 0;
let compat400Attempts = 0;
let lastCompatBodies = [];
let ollamaTagsFail = false;

const srv = createServer(async (req, res) => {
  const u = new URL(req.url || '/', 'http://127.0.0.1');
  const chunks = [];
  for await (const c of req) chunks.push(c);
  const rawBody = Buffer.concat(chunks).toString('utf8');
  let jsonBody = {};
  try { if (rawBody) jsonBody = JSON.parse(rawBody); } catch {}

  const sendJson = (status, obj, extraHeaders = {}) => {
    res.writeHead(status, { 'content-type': 'application/json', ...extraHeaders });
    res.end(JSON.stringify(obj));
  };

  // OpenAI Chat & OpenRouter
  if (req.method === 'POST' && u.pathname === '/v1/chat/completions') {
    if (jsonBody.model === 'auth-fail') return sendJson(401, { error: { message: 'Invalid API key' } });
    if (jsonBody.model === 'not-found') return sendJson(404, { error: { message: 'Model not found' } });
    if (jsonBody.model === 'empty-reply') return sendJson(200, { choices: [{ message: { content: '<think>only thoughts</think>' } }] });
    if (jsonBody.model === 'slow-model') {
      await new Promise((r) => setTimeout(r, 400));
      return sendJson(200, { choices: [{ message: { content: 'too late' } }] });
    }
    if (jsonBody.model === 'retry-429') {
      retry429Count += 1;
      if (retry429Count === 1) return sendJson(429, { error: { message: 'Rate limited' } }, { 'Retry-After': '0.03' });
      return sendJson(200, { choices: [{ message: { content: 'recovered-429' } }] });
    }
    if (jsonBody.model === 'retry-503') {
      retry503Count += 1;
      if (retry503Count === 1) return sendJson(503, { error: { message: 'Overloaded' } });
      if (retry503Count === 2) return sendJson(529, { error: { message: 'Busy' } });
      return sendJson(200, { choices: [{ message: { content: 'recovered-503-529' } }] });
    }
    if (jsonBody.model === 'always-429') {
      always429Count += 1;
      return sendJson(429, { error: { message: 'Quota exceeded' } }, { 'Retry-After': '0.01' });
    }
    if (jsonBody.model === 'always-429-wait') {
      return sendJson(429, { error: { message: 'Wait' } }, { 'Retry-After': '5' });
    }
    if (jsonBody.model === 'compat-400-model') {
      compat400Attempts += 1;
      lastCompatBodies.push(jsonBody);
      if ('temperature' in jsonBody || 'max_tokens' in jsonBody) {
        return sendJson(400, {
          error: { message: "Unsupported parameter: 'temperature' and 'max_tokens' are not supported; use 'max_completion_tokens'" },
        });
      }
      return sendJson(200, { choices: [{ message: { content: 'compat-retried-ok' } }] });
    }
    if (jsonBody.model === 'o4-mini') {
      assert.equal('temperature' in jsonBody, false, 'reasoning model must omit temperature');
      assert.ok(typeof jsonBody.max_completion_tokens === 'number', 'reasoning model must use max_completion_tokens');
      assert.equal('max_tokens' in jsonBody, false, 'reasoning model must not send max_tokens');
      return sendJson(200, { choices: [{ message: { content: '<think>reasoning</think>o4-ok' } }] });
    }
    if (req.headers['x-title'] === 'Verdict Margin') {
      return sendJson(200, {
        choices: [{ message: { content: [{ type: 'text', text: 'openrouter-parts-ok' }] } }],
      });
    }
    assert.equal(req.headers.authorization, 'Bearer sk-openai-test');
    return sendJson(200, { choices: [{ message: { content: 'openai-chat-ok' } }] });
  }

  // OpenAI Responses API
  if (req.method === 'POST' && u.pathname === '/v1/responses') {
    assert.equal(req.headers.authorization, 'Bearer sk-resp-test');
    assert.equal(typeof jsonBody.input, 'string');
    if (jsonBody.model === 'gpt-5-mini') {
      assert.equal('temperature' in jsonBody, false);
      assert.ok(typeof jsonBody.max_output_tokens === 'number');
      return sendJson(200, {
        output: [
          { type: 'reasoning', summary: [{ type: 'summary_text', text: 'internal' }] },
          { type: 'message', content: [{ type: 'output_text', text: 'responses-blocks-ok' }] },
        ],
      });
    }
    return sendJson(200, { output_text: 'responses-direct-ok' });
  }

  // Anthropic Messages API (with leading thinking block!)
  if (req.method === 'POST' && u.pathname === '/v1/messages') {
    assert.equal(req.headers['x-api-key'], 'sk-ant-test');
    assert.equal(req.headers['anthropic-version'], '2023-06-01');
    assert.equal(req.headers['anthropic-dangerous-direct-browser-access'], 'true');
    assert.equal(req.headers.authorization, undefined);
    return sendJson(200, {
      content: [
        { type: 'thinking', thinking: 'Let me analyze carefully...' },
        { type: 'text', text: '[VM-BATCH:123456]' },
        { type: 'text', text: '#0 | faithful' },
      ],
    });
  }

  // Gemini Native API (with thought: true part & safety block!)
  if (req.method === 'POST' && /^\/v1beta\/models\/[^:]+:generateContent$/.test(u.pathname)) {
    assert.equal(req.headers['x-goog-api-key'], 'AIza-test');
    assert.equal(req.headers.authorization, undefined);
    if (u.pathname.includes('gemini-blocked')) {
      return sendJson(200, { candidates: [{ finishReason: 'SAFETY', content: { parts: [] } }] });
    }
    return sendJson(200, {
      candidates: [{
        finishReason: 'STOP',
        content: {
          parts: [
            { thought: true, text: 'hidden chain of thought' },
            { text: 'gemini-native-ok' },
          ],
        },
      }],
    });
  }

  // Azure OpenAI
  if (req.method === 'POST' && u.pathname === '/openai/deployments/az-dep/chat/completions') {
    assert.equal(req.headers['api-key'], 'az-secret');
    assert.equal(req.headers.authorization, undefined, 'Azure must use api-key header, not Bearer');
    assert.equal(u.searchParams.get('api-version'), '2024-10-21');
    return sendJson(200, { choices: [{ message: { content: 'azure-ok' } }] });
  }

  // Model discovery endpoints
  if (req.method === 'GET' && u.pathname === '/v1/models') {
    if (req.headers['x-api-key'] === 'sk-ant-test') {
      assert.equal(req.headers['anthropic-version'], '2023-06-01');
      return sendJson(200, { data: [{ id: 'claude-sonnet-4-6' }, { id: 'claude-haiku-4-5' }, { id: 'claude-sonnet-4-6' }] });
    }
    return sendJson(200, { data: [{ id: 'gpt-4.1' }, { id: 'gpt-4o-mini' }, { id: 'gpt-4.1' }] });
  }
  if (req.method === 'GET' && u.pathname === '/api/tags') {
    if (ollamaTagsFail) return sendJson(500, { error: 'tags disabled' });
    return sendJson(200, { models: [{ name: 'qwen3:8b' }, { name: 'llama3.2:latest' }] });
  }
  if (req.method === 'GET' && u.pathname === '/v1beta/models') {
    assert.equal(req.headers['x-goog-api-key'], 'AIza-test');
    return sendJson(200, {
      models: [
        { name: 'models/gemini-2.5-pro', supportedGenerationMethods: ['generateContent'] },
        { name: 'models/embedding-001', supportedGenerationMethods: ['embedContent'] },
        { name: 'models/gemini-2.5-flash', supportedGenerationMethods: ['generateContent'] },
      ],
    });
  }

  sendJson(404, { error: { message: `Unhandled ${req.method} ${u.pathname}` } });
});

await new Promise((done) => srv.listen(0, '127.0.0.1', done));
const base = `http://127.0.0.1:${srv.address().port}`;

try {
  // OpenAI Chat
  assert.equal(
    await runDirectSniper({
      preset: 'openai', endpoint: base, model: 'gpt-4o-mini', apiKey: 'sk-openai-test', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello'),
    'openai-chat-ok',
  );

  // OpenRouter header + multi-part content array
  assert.equal(
    await runDirectSniper({
      preset: 'openrouter', endpoint: `${base}/v1/`, model: 'anthropic/claude-sonnet-4.6', apiKey: 'sk-or', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello'),
    'openrouter-parts-ok',
  );

  // OpenAI Responses (direct output_text + multi-block output)
  assert.equal(
    await runDirectSniper({
      preset: 'openai', endpoint: `${base}/v1/responses`, model: 'gpt-4.1', apiKey: 'sk-resp-test', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello'),
    'responses-direct-ok',
  );
  assert.equal(
    await runDirectSniper({
      preset: 'openai', endpoint: `${base}/v1`, model: 'gpt-5-mini', apiKey: 'sk-resp-test', protocol: 'openai-responses', sessionOnlyKey: false,
    }, 'hello'),
    'responses-blocks-ok',
  );

  // Anthropic Messages with leading thinking block
  assert.equal(
    await runDirectSniper({
      preset: 'anthropic', endpoint: base, model: 'claude-sonnet-4-6', apiKey: 'sk-ant-test', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello'),
    '[VM-BATCH:123456]\n#0 | faithful',
  );

  // Gemini Native with thought: true part skipped
  assert.equal(
    await runDirectSniper({
      preset: 'gemini', endpoint: base, model: 'gemini-2.5-flash', apiKey: 'AIza-test', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello'),
    'gemini-native-ok',
  );

  // Gemini Native SAFETY block -> empty_blocked
  await assert.rejects(
    runDirectSniper({
      preset: 'gemini', endpoint: base, model: 'gemini-blocked', apiKey: 'AIza-test', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello'),
    (e) => e instanceof SniperError && e.code === 'empty_blocked',
  );

  // Azure OpenAI (api-key header + api-version)
  assert.equal(
    await runDirectSniper({
      preset: 'azure', endpoint: base, model: 'az-dep', apiKey: 'az-secret', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello'),
    'azure-ok',
  );

  // Reasoning model auto-omits temperature & strips <think>
  assert.equal(
    await runDirectSniper({
      preset: 'openai', endpoint: base, model: 'o4-mini', apiKey: 'sk-openai-test', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello'),
    'o4-ok',
  );

  // Unknown custom model returns HTTP 400 complaining about temperature/max_tokens -> auto-retry once
  assert.equal(
    await runDirectSniper({
      preset: 'custom', endpoint: `${base}/v1`, model: 'compat-400-model', apiKey: 'sk-x', protocol: 'openai-chat', sessionOnlyKey: false,
    }, 'hello'),
    'compat-retried-ok',
  );
  assert.equal(compat400Attempts, 2);
  assert.equal('temperature' in lastCompatBodies[0], true);
  assert.equal('temperature' in lastCompatBodies[1], false);
  assert.equal('max_completion_tokens' in lastCompatBodies[1], true);

  // 429 Retry-After recovery
  assert.equal(
    await runDirectSniper({
      preset: 'openai', endpoint: base, model: 'retry-429', apiKey: 'sk-openai-test', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello', undefined, { retryBaseMs: 20, retryMaxMs: 200 }),
    'recovered-429',
  );
  assert.equal(retry429Count, 2);

  // 503 + 529 exponential backoff recovery (2 retries = 3 attempts)
  assert.equal(
    await runDirectSniper({
      preset: 'openai', endpoint: base, model: 'retry-503', apiKey: 'sk-openai-test', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello', undefined, { retryBaseMs: 15, retryMaxMs: 100 }),
    'recovered-503-529',
  );
  assert.equal(retry503Count, 3);

  // Exhausted 429 retries -> rate_limit error after 3 attempts
  await assert.rejects(
    runDirectSniper({
      preset: 'openai', endpoint: base, model: 'always-429', apiKey: 'sk-openai-test', protocol: 'auto', sessionOnlyKey: false,
    }, 'hello', undefined, { retryBaseMs: 10, retryMaxMs: 50 }),
    (e) => e instanceof SniperError && e.code === 'rate_limit',
  );
  assert.equal(always429Count, 3);

  // AbortSignal cancels during retry backoff
  const abortCtl = new AbortController();
  const abortPromise = runDirectSniper({
    preset: 'openai', endpoint: base, model: 'always-429-wait', apiKey: 'sk-openai-test', protocol: 'auto', sessionOnlyKey: false,
  }, 'hello', abortCtl.signal, { retryBaseMs: 2000, retryMaxMs: 2000 });
  setTimeout(() => abortCtl.abort(), 30);
  await assert.rejects(abortPromise, (e) => e instanceof SniperError && e.code === 'aborted');

  // Typed error diagnostics: 401 auth, invalid non-ASCII key -> auth (never misclassified as CORS), 404 not_found, timeout, empty_blocked, cors_network
  await assert.rejects(
    runDirectSniper({ preset: 'openai', endpoint: base, model: 'auth-fail', apiKey: 'bad', protocol: 'auto', sessionOnlyKey: false }, 'hi'),
    (e) => e instanceof SniperError && e.code === 'auth' && e.status === 401,
  );
  await assert.rejects(
    runDirectSniper({ preset: 'openai', endpoint: base, model: 'gpt-4o-mini', apiKey: 'sk-proj-••••', protocol: 'auto', sessionOnlyKey: false }, 'hi'),
    (e) => e instanceof SniperError && e.code === 'auth',
  );
  await assert.rejects(
    runDirectSniper({ preset: 'openai', endpoint: base, model: 'not-found', apiKey: 'sk', protocol: 'auto', sessionOnlyKey: false }, 'hi'),
    (e) => e instanceof SniperError && e.code === 'not_found' && e.status === 404,
  );
  await assert.rejects(
    runDirectSniper({ preset: 'openai', endpoint: base, model: 'empty-reply', apiKey: 'sk', protocol: 'auto', sessionOnlyKey: false }, 'hi'),
    (e) => e instanceof SniperError && e.code === 'empty_blocked',
  );
  await assert.rejects(
    runDirectSniper({ preset: 'openai', endpoint: base, model: 'slow-model', apiKey: 'sk', protocol: 'auto', sessionOnlyKey: false }, 'hi', undefined, { timeoutMs: 80 }),
    (e) => e instanceof SniperError && e.code === 'timeout',
  );
  await assert.rejects(
    runDirectSniper({ preset: 'ollama', endpoint: 'http://127.0.0.1:1', model: 'qwen2.5:7b', apiKey: '', protocol: 'auto', sessionOnlyKey: false }, 'hi', undefined, { timeoutMs: 1000 }),
    (e) => e instanceof SniperError && e.code === 'cors_network' && e.isLocal === true && e.preset === 'ollama',
  );

  // Live Model Discovery: OpenAI /v1/models, Anthropic /v1/models, Ollama /api/tags + fallback, Gemini /v1beta/models
  {
    const oaiModels = await fetchSniperModels({ preset: 'openai', endpoint: base, model: '', apiKey: 'sk-openai-test', protocol: 'auto', sessionOnlyKey: false });
    assert.equal(oaiModels.live, true);
    assert.deepEqual(oaiModels.models, ['gpt-4.1', 'gpt-4o-mini']);

    const antModels = await fetchSniperModels({ preset: 'anthropic', endpoint: base, model: '', apiKey: 'sk-ant-test', protocol: 'auto', sessionOnlyKey: false });
    assert.equal(antModels.live, true);
    assert.deepEqual(antModels.models, ['claude-haiku-4-5', 'claude-sonnet-4-6']);

    const olModels = await fetchSniperModels({ preset: 'ollama', endpoint: base, model: '', apiKey: '', protocol: 'auto', sessionOnlyKey: false });
    assert.equal(olModels.live, true);
    assert.deepEqual(olModels.models, ['llama3.2:latest', 'qwen3:8b']);

    ollamaTagsFail = true;
    const olFallback = await fetchSniperModels({ preset: 'ollama', endpoint: base, model: '', apiKey: '', protocol: 'auto', sessionOnlyKey: false });
    ollamaTagsFail = false;
    assert.equal(olFallback.live, true);
    assert.deepEqual(olFallback.models, ['gpt-4.1', 'gpt-4o-mini']);

    const gemModels = await fetchSniperModels({ preset: 'gemini', endpoint: base, model: '', apiKey: 'AIza-test', protocol: 'auto', sessionOnlyKey: false });
    assert.equal(gemModels.live, true);
    assert.deepEqual(gemModels.models, ['gemini-2.5-flash', 'gemini-2.5-pro']);

    const offlineFallback = await fetchSniperModels({ preset: 'deepseek', endpoint: 'http://127.0.0.1:1', model: '', apiKey: '', protocol: 'auto', sessionOnlyKey: false }, undefined, { timeoutMs: 500 });
    assert.equal(offlineFallback.live, false);
    assert.deepEqual(offlineFallback.models, [...SNIPER_PRESETS.deepseek.models]);
  }

  // Connection Test (`testSniperConnection`)
  {
    const pass = await testSniperConnection({
      preset: 'openai', endpoint: base, model: 'gpt-4o-mini', apiKey: 'sk-openai-test', protocol: 'auto', sessionOnlyKey: false,
    });
    assert.equal(pass.ok, true);
    assert.ok(pass.latencyMs >= 1);
    assert.equal(pass.protocol, 'openai-chat');
    assert.equal(pass.resolvedUrl, `${base}/v1/chat/completions`);

    const fail = await testSniperConnection({
      preset: 'openai', endpoint: base, model: 'auth-fail', apiKey: 'bad', protocol: 'auto', sessionOnlyKey: false,
    });
    assert.equal(fail.ok, false);
    assert.equal(fail.errorCode, 'auth');
  }
} finally {
  srv.close();
}

// 5. Storage: Legacy v1 migration, per-preset profiles, and Session-Only Key scrubbing
{
  clearSniperStorage();
  // Legacy v1 migration
  localStorage.setItem('ad-sniper-cfg', JSON.stringify({
    preset: 'gemini',
    endpoint: 'https://generativelanguage.googleapis.com/v1beta/openai/chat/completions',
    model: 'gemini-2.5-flash',
    apiKey: 'sk-legacy-key',
  }));
  const migrated = loadSniperConfig();
  assert.equal(migrated.preset, 'gemini');
  assert.equal(migrated.apiKey, 'sk-legacy-key');
  assert.equal(migrated.sessionOnlyKey, false);
  assert.equal(detectSniperProtocol(migrated.endpoint, migrated.preset, migrated.protocol), 'openai-chat');

  // Per-preset isolation: saving openai then anthropic preserves both independently
  saveSniperConfig({
    preset: 'openai', endpoint: 'https://api.openai.com/v1', model: 'gpt-4.1', apiKey: 'sk-oai-secret', protocol: 'openai-responses', sessionOnlyKey: false,
  });
  saveSniperConfig({
    preset: 'anthropic', endpoint: 'https://api.anthropic.com/v1', model: 'claude-sonnet-4-6', apiKey: 'sk-ant-secret', protocol: 'anthropic', sessionOnlyKey: false,
  });
  const oaiReload = loadPresetConfig('openai');
  assert.equal(oaiReload.model, 'gpt-4.1');
  assert.equal(oaiReload.apiKey, 'sk-oai-secret');
  assert.equal(oaiReload.protocol, 'openai-responses');

  // Session-only key toggle MUST scrub ALL API keys from localStorage immediately!
  saveSniperConfig({ ...oaiReload, sessionOnlyKey: true });
  const rawLocal = localStorage.getItem('ad-sniper-cfg') ?? '';
  assert.equal(rawLocal.includes('sk-oai-secret'), false, 'localStorage must not retain active preset key in session-only mode');
  assert.equal(rawLocal.includes('sk-ant-secret'), false, 'localStorage must scrub OTHER preset keys in session-only mode');
  assert.equal(rawLocal.includes('sk-legacy-key'), false, 'localStorage must scrub migrated keys in session-only mode');
  assert.equal(loadPresetConfig('openai').apiKey, 'sk-oai-secret', 'active session must still read key from sessionStorage');
  assert.equal(loadPresetConfig('anthropic').apiKey, 'sk-ant-secret', 'other preset key must survive in sessionStorage during same session');

  // Simulate new browser session (sessionStorage cleared)
  sessionStorage.clear();
  const freshSessionOai = loadPresetConfig('openai');
  assert.equal(freshSessionOai.model, 'gpt-4.1', 'non-secret profile fields survive across sessions');
  assert.equal(freshSessionOai.apiKey, '', 'API key is gone after session ends');

  clearSniperStorage();
  assert.equal(localStorage.getItem('ad-sniper-cfg'), null);
  assert.equal(sessionStorage.getItem('ad-sniper-session-keys'), null);
}

console.log('Verdict Margin BYOK suite: PASS (18 presets, URL normalization + # verbatim, OpenAI Chat/Responses, Anthropic thinking blocks, Gemini Native thought skip + safety block, Azure api-key, reasoning compat + HTTP 400 retry, 429/503/529 Retry-After + AbortSignal, typed diagnostics, /models + /api/tags + /v1beta/models discovery, connection test, v1 migration + per-preset + session-only key scrubbing)');
