export type SniperProtocol = 'auto' | 'openai-chat' | 'openai-responses' | 'anthropic' | 'gemini-native';
export type ResolvedProtocol = Exclude<SniperProtocol, 'auto'>;
export type SniperPresetGroup = 'cloud' | 'cn' | 'local';
export type SniperPreset =
  | 'openai' | 'anthropic' | 'gemini' | 'openrouter' | 'xai' | 'groq' | 'mistral' | 'together'
  | 'deepseek' | 'qwen' | 'volcengine' | 'moonshot' | 'zhipu' | 'siliconflow'
  | 'azure' | 'ollama' | 'lmstudio' | 'custom';

export interface SniperPresetSpec {
  id: SniperPreset;
  label: string;
  group: SniperPresetGroup;
  endpoint: string;
  endpointPlaceholder: string;
  model: string;
  models: readonly string[];
  defaultProtocol: SniperProtocol;
  keyOptional?: boolean;
}

export interface SniperConfig {
  preset: SniperPreset;
  endpoint: string;
  model: string;
  apiKey: string;
  protocol: SniperProtocol;
  sessionOnlyKey: boolean;
}

export interface ResolvedEndpoint {
  url: string;
  protocol: ResolvedProtocol;
  verbatim: boolean;
  isAzure: boolean;
  isLocal: boolean;
  host: string;
}

export type SniperErrorCode =
  | 'config' | 'cors_network' | 'auth' | 'not_found' | 'rate_limit'
  | 'timeout' | 'empty_blocked' | 'http' | 'aborted';

export class SniperError extends Error {
  readonly code: SniperErrorCode;
  readonly status?: number;
  readonly isLocal?: boolean;
  readonly preset?: SniperPreset;
  readonly detail?: string;

  constructor(
    code: SniperErrorCode,
    message: string,
    opts?: { status?: number; isLocal?: boolean; preset?: SniperPreset; detail?: string },
  ) {
    super(message);
    this.name = 'SniperError';
    this.code = code;
    this.status = opts?.status;
    this.isLocal = opts?.isLocal;
    this.preset = opts?.preset;
    this.detail = opts?.detail;
  }
}

export interface SniperRunOptions {
  maxTokens?: number;
  timeoutMs?: number;
  maxRetries?: number;
  retryBaseMs?: number;
  retryMaxMs?: number;
}

export interface SniperModelsResult {
  models: string[];
  live: boolean;
  error?: SniperError;
}

export interface SniperTestResult {
  ok: boolean;
  latencyMs: number;
  protocol: ResolvedProtocol;
  resolvedUrl: string;
  detail: string;
  errorCode?: SniperErrorCode;
}

export const SNIPER_PRESET_ORDER: readonly SniperPreset[] = [
  // Cloud Global
  'openai', 'anthropic', 'gemini', 'openrouter', 'xai', 'groq', 'mistral', 'together',
  // Cloud CN / Bilingual
  'deepseek', 'qwen', 'volcengine', 'moonshot', 'zhipu', 'siliconflow',
  // Enterprise & Local
  'azure', 'ollama', 'lmstudio', 'custom',
] as const;

export const SNIPER_PRESETS: Record<SniperPreset, SniperPresetSpec> = {
  openai: {
    id: 'openai', label: 'OpenAI', group: 'cloud',
    endpoint: 'https://api.openai.com/v1',
    endpointPlaceholder: 'https://api.openai.com/v1',
    model: 'gpt-4o-mini',
    models: ['gpt-4o-mini', 'gpt-4.1-mini', 'gpt-4.1', 'o4-mini', 'gpt-5-mini', 'gpt-5'],
    defaultProtocol: 'auto',
  },
  anthropic: {
    id: 'anthropic', label: 'Anthropic Claude', group: 'cloud',
    endpoint: 'https://api.anthropic.com/v1',
    endpointPlaceholder: 'https://api.anthropic.com/v1',
    model: 'claude-sonnet-4-6',
    models: ['claude-sonnet-4-6', 'claude-haiku-4-5', 'claude-opus-4-6', 'claude-sonnet-4-5'],
    defaultProtocol: 'auto',
  },
  gemini: {
    id: 'gemini', label: 'Google Gemini', group: 'cloud',
    endpoint: 'https://generativelanguage.googleapis.com',
    endpointPlaceholder: 'https://generativelanguage.googleapis.com',
    model: 'gemini-2.5-flash',
    models: ['gemini-2.5-flash', 'gemini-2.5-pro', 'gemini-2.5-flash-lite', 'gemini-2.0-flash'],
    defaultProtocol: 'auto',
  },
  openrouter: {
    id: 'openrouter', label: 'OpenRouter', group: 'cloud',
    endpoint: 'https://openrouter.ai/api/v1',
    endpointPlaceholder: 'https://openrouter.ai/api/v1',
    model: 'anthropic/claude-sonnet-4.6',
    models: ['anthropic/claude-sonnet-4.6', 'openai/gpt-4o-mini', 'google/gemini-2.5-flash', 'deepseek/deepseek-chat-v3-0324'],
    defaultProtocol: 'auto',
  },
  xai: {
    id: 'xai', label: 'xAI Grok', group: 'cloud',
    endpoint: 'https://api.x.ai/v1',
    endpointPlaceholder: 'https://api.x.ai/v1',
    model: 'grok-3-mini',
    models: ['grok-3-mini', 'grok-3', 'grok-4'],
    defaultProtocol: 'auto',
  },
  groq: {
    id: 'groq', label: 'Groq', group: 'cloud',
    endpoint: 'https://api.groq.com/openai/v1',
    endpointPlaceholder: 'https://api.groq.com/openai/v1',
    model: 'llama-3.3-70b-versatile',
    models: ['llama-3.3-70b-versatile', 'qwen/qwen3-32b', 'openai/gpt-oss-120b'],
    defaultProtocol: 'auto',
  },
  mistral: {
    id: 'mistral', label: 'Mistral', group: 'cloud',
    endpoint: 'https://api.mistral.ai/v1',
    endpointPlaceholder: 'https://api.mistral.ai/v1',
    model: 'mistral-small-latest',
    models: ['mistral-small-latest', 'mistral-large-latest', 'magistral-medium-latest'],
    defaultProtocol: 'auto',
  },
  together: {
    id: 'together', label: 'Together AI', group: 'cloud',
    endpoint: 'https://api.together.xyz/v1',
    endpointPlaceholder: 'https://api.together.xyz/v1',
    model: 'Qwen/Qwen2.5-72B-Instruct-Turbo',
    models: ['Qwen/Qwen2.5-72B-Instruct-Turbo', 'deepseek-ai/DeepSeek-V3', 'meta-llama/Llama-3.3-70B-Instruct-Turbo'],
    defaultProtocol: 'auto',
  },
  deepseek: {
    id: 'deepseek', label: 'DeepSeek', group: 'cn',
    endpoint: 'https://api.deepseek.com/v1',
    endpointPlaceholder: 'https://api.deepseek.com/v1',
    model: 'deepseek-chat',
    models: ['deepseek-chat', 'deepseek-reasoner'],
    defaultProtocol: 'auto',
  },
  qwen: {
    id: 'qwen', label: 'Alibaba DashScope / Qwen', group: 'cn',
    endpoint: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
    endpointPlaceholder: 'https://dashscope.aliyuncs.com/compatible-mode/v1',
    model: 'qwen-plus',
    models: ['qwen-plus', 'qwen-max', 'qwen-turbo', 'qwq-plus', 'qwen3-235b-a22b'],
    defaultProtocol: 'auto',
  },
  volcengine: {
    id: 'volcengine', label: 'Volcengine Ark / Doubao', group: 'cn',
    endpoint: 'https://ark.cn-beijing.volces.com/api/v3',
    endpointPlaceholder: 'https://ark.cn-beijing.volces.com/api/v3',
    model: 'doubao-1-5-pro-32k-250115',
    models: ['doubao-1-5-pro-32k-250115', 'doubao-seed-1-6-250615', 'deepseek-r1-250528'],
    defaultProtocol: 'auto',
  },
  moonshot: {
    id: 'moonshot', label: 'Moonshot / Kimi', group: 'cn',
    endpoint: 'https://api.moonshot.cn/v1',
    endpointPlaceholder: 'https://api.moonshot.cn/v1',
    model: 'kimi-k2-0711-preview',
    models: ['kimi-k2-0711-preview', 'moonshot-v1-32k', 'moonshot-v1-8k'],
    defaultProtocol: 'auto',
  },
  zhipu: {
    id: 'zhipu', label: 'Zhipu GLM', group: 'cn',
    endpoint: 'https://open.bigmodel.cn/api/paas/v4',
    endpointPlaceholder: 'https://open.bigmodel.cn/api/paas/v4',
    model: 'glm-4.5',
    models: ['glm-4.5', 'glm-4.5-air', 'glm-4-plus', 'glm-z1-air'],
    defaultProtocol: 'auto',
  },
  siliconflow: {
    id: 'siliconflow', label: 'SiliconFlow', group: 'cn',
    endpoint: 'https://api.siliconflow.cn/v1',
    endpointPlaceholder: 'https://api.siliconflow.cn/v1',
    model: 'Qwen/Qwen3-32B',
    models: ['Qwen/Qwen3-32B', 'deepseek-ai/DeepSeek-V3', 'deepseek-ai/DeepSeek-R1'],
    defaultProtocol: 'auto',
  },
  azure: {
    id: 'azure', label: 'Azure OpenAI', group: 'local',
    endpoint: '',
    endpointPlaceholder: 'https://your-resource.openai.azure.com',
    model: 'gpt-4o-mini',
    models: ['gpt-4o-mini', 'gpt-4.1', 'o4-mini'],
    defaultProtocol: 'auto',
  },
  ollama: {
    id: 'ollama', label: 'Ollama (127.0.0.1:11434)', group: 'local',
    endpoint: 'http://127.0.0.1:11434',
    endpointPlaceholder: 'http://127.0.0.1:11434',
    model: 'qwen2.5:7b',
    models: ['qwen2.5:7b', 'qwen3:8b', 'deepseek-r1:8b', 'llama3.2:latest'],
    defaultProtocol: 'auto',
    keyOptional: true,
  },
  lmstudio: {
    id: 'lmstudio', label: 'LM Studio (127.0.0.1:1234)', group: 'local',
    endpoint: 'http://127.0.0.1:1234/v1',
    endpointPlaceholder: 'http://127.0.0.1:1234/v1',
    model: 'local-model',
    models: ['local-model'],
    defaultProtocol: 'auto',
    keyOptional: true,
  },
  custom: {
    id: 'custom', label: 'Custom / Relay', group: 'local',
    endpoint: '',
    endpointPlaceholder: 'https://relay.example/v1',
    model: '',
    models: [],
    defaultProtocol: 'auto',
    keyOptional: true,
  },
};

const STORAGE_KEY = 'ad-sniper-cfg';
const SESSION_KEYS_KEY = 'ad-sniper-session-keys';
const DEFAULT_AZURE_API_VERSION = '2024-10-21';
const RETRYABLE_STATUSES = new Set([429, 502, 503, 529]);

interface SavedProfile {
  endpoint: string;
  model: string;
  protocol: SniperProtocol;
  apiKey?: string;
}

interface PersistedStoreV2 {
  v: 2;
  activePreset: SniperPreset;
  sessionOnlyKey: boolean;
  profiles: Partial<Record<SniperPreset, SavedProfile>>;
}

const VALID_PROTOCOLS = new Set<SniperProtocol>([
  'auto', 'openai-chat', 'openai-responses', 'anthropic', 'gemini-native',
]);

export function isPresetId(val: unknown): val is SniperPreset {
  return typeof val === 'string' && Object.prototype.hasOwnProperty.call(SNIPER_PRESETS, val);
}

export function isProtocolId(val: unknown): val is SniperProtocol {
  return typeof val === 'string' && VALID_PROTOCOLS.has(val as SniperProtocol);
}

export function isLocalHost(hostname: string): boolean {
  const h = hostname.toLowerCase().replace(/^\[|\]$/g, '');
  return h === '127.0.0.1' || h === 'localhost' || h === '::1' || h === '0.0.0.0' || h.endsWith('.local');
}

export function isAzureEndpoint(rawUrl: string, preset?: SniperPreset): boolean {
  if (preset === 'azure') return true;
  const clean = rawUrl.trim().replace(/#$/, '');
  if (!clean) return false;
  try {
    const u = new URL(clean);
    const host = u.hostname.toLowerCase();
    return host.endsWith('.openai.azure.com')
      || host.endsWith('.cognitiveservices.azure.com')
      || /\/openai\/deployments\//i.test(u.pathname);
  } catch {
    return false;
  }
}

export function isReasoningModel(model: string): boolean {
  const tail = model.trim().split('/').pop() ?? '';
  if (!tail) return false;
  return /^(o1|o3|o4)([-\s._:]|$)/i.test(tail)
    || /^gpt-5([-\s._:]|$)/i.test(tail)
    || /^deepseek-(reasoner|r1)([-\s._:]|$)/i.test(tail)
    || /^qwq([-\s._:]|$)/i.test(tail)
    || /^glm-z1([-\s._:]|$)/i.test(tail)
    || /^magistral([-\s._:]|$)/i.test(tail)
    || /thinking/i.test(tail);
}

export function detectSniperProtocol(
  rawUrl: string,
  preset: SniperPreset = 'custom',
  protocol: SniperProtocol = 'auto',
): ResolvedProtocol {
  if (protocol !== 'auto') return protocol;
  const clean = rawUrl.trim().replace(/#$/, '');
  if (clean) {
    try {
      const u = new URL(clean);
      const host = u.hostname.toLowerCase();
      const path = u.pathname.toLowerCase();
      if (/:(stream)?generatecontent\b/i.test(path)) return 'gemini-native';
      if (/\/messages\/?$/i.test(path)) return 'anthropic';
      if (/\/responses\/?$/i.test(path)) return 'openai-responses';
      if (/\/chat\/completions\/?$/i.test(path) || /\/openai(\/|$)/i.test(path)) return 'openai-chat';
      if (host.includes('anthropic.com')) return 'anthropic';
      if (host === 'generativelanguage.googleapis.com') return 'gemini-native';
    } catch {
      // fall through to preset hint
    }
  }
  if (preset === 'anthropic') return 'anthropic';
  if (preset === 'gemini') return 'gemini-native';
  return 'openai-chat';
}

export function resolveSniperEndpoint(
  rawEndpoint: string,
  model: string,
  protocol: SniperProtocol = 'auto',
  preset: SniperPreset = 'custom',
): ResolvedEndpoint {
  const trimmed = rawEndpoint.trim();
  const verbatim = trimmed.endsWith('#');
  const clean = verbatim ? trimmed.slice(0, -1).trim() : trimmed;
  const resolvedProtocol = detectSniperProtocol(clean, preset, protocol);
  if (!clean) {
    return { url: '', protocol: resolvedProtocol, verbatim, isAzure: preset === 'azure', isLocal: false, host: '' };
  }
  const u = new URL(clean);
  const host = u.host || u.hostname;
  const isLocal = isLocalHost(u.hostname);
  const isAzure = isAzureEndpoint(clean, preset);
  if (verbatim) {
    return { url: u.toString(), protocol: resolvedProtocol, verbatim: true, isAzure, isLocal, host };
  }

  const normPath = u.pathname.replace(/\/+$/, '');
  const isGoogleGeminiHost = u.hostname.toLowerCase() === 'generativelanguage.googleapis.com';

  if (resolvedProtocol === 'openai-chat') {
    if (/\/chat\/completions$/i.test(normPath)) {
      u.pathname = normPath;
    } else if (isAzure) {
      if (/\/openai\/deployments\/[^/]+$/i.test(normPath)) {
        u.pathname = `${normPath}/chat/completions`;
      } else if (!normPath || normPath === '/openai') {
        const dep = encodeURIComponent(model.trim() || 'gpt-4o-mini');
        u.pathname = `/openai/deployments/${dep}/chat/completions`;
      } else {
        u.pathname = `${normPath}/chat/completions`;
      }
    } else if (isGoogleGeminiHost && (!normPath || normPath === '/v1beta' || normPath === '/v1')) {
      u.pathname = `${normPath || '/v1beta'}/openai/chat/completions`;
    } else if (/\/(responses|messages)$/i.test(normPath)) {
      u.pathname = normPath.replace(/\/(responses|messages)$/i, '/chat/completions');
    } else if (!normPath) {
      u.pathname = '/v1/chat/completions';
    } else {
      u.pathname = `${normPath}/chat/completions`;
    }
    if (isAzure && !u.searchParams.has('api-version')) {
      u.searchParams.set('api-version', DEFAULT_AZURE_API_VERSION);
    }
  } else if (resolvedProtocol === 'openai-responses') {
    if (/\/responses$/i.test(normPath)) {
      u.pathname = normPath;
    } else if (/\/chat\/completions$/i.test(normPath)) {
      u.pathname = normPath.replace(/\/chat\/completions$/i, '/responses');
    } else if (/\/messages$/i.test(normPath)) {
      u.pathname = normPath.replace(/\/messages$/i, '/responses');
    } else if (isAzure && (!normPath || normPath === '/openai')) {
      u.pathname = '/openai/v1/responses';
    } else if (!normPath) {
      u.pathname = '/v1/responses';
    } else {
      u.pathname = `${normPath}/responses`;
    }
  } else if (resolvedProtocol === 'anthropic') {
    if (/\/messages$/i.test(normPath)) {
      u.pathname = normPath;
    } else if (/\/chat\/completions$/i.test(normPath)) {
      u.pathname = normPath.replace(/\/chat\/completions$/i, '/messages');
    } else if (/\/responses$/i.test(normPath)) {
      u.pathname = normPath.replace(/\/responses$/i, '/messages');
    } else if (!normPath) {
      u.pathname = '/v1/messages';
    } else {
      u.pathname = `${normPath}/messages`;
    }
  } else {
    // gemini-native
    if (/:(stream)?generateContent$/i.test(normPath)) {
      u.pathname = normPath;
    } else {
      const m = encodeURIComponent((model.trim() || 'gemini-2.5-flash').replace(/^models\//, ''));
      if (!normPath) {
        u.pathname = `/v1beta/models/${m}:generateContent`;
      } else if (/\/v1(beta|alpha)?\/openai(\/chat\/completions)?$/i.test(normPath)) {
        const ver = normPath.replace(/\/openai(\/chat\/completions)?$/i, '');
        u.pathname = `${ver}/models/${m}:generateContent`;
      } else if (/\/v1(beta|alpha)?$/i.test(normPath)) {
        u.pathname = `${normPath}/models/${m}:generateContent`;
      } else if (/\/models$/i.test(normPath)) {
        u.pathname = `${normPath}/${m}:generateContent`;
      } else {
        u.pathname = `${normPath}/v1beta/models/${m}:generateContent`;
      }
    }
  }

  return { url: u.toString(), protocol: resolvedProtocol, verbatim: false, isAzure, isLocal, host };
}

export function stripThinkBlocks(text: string): string {
  return text.replace(/^\s*(?:<(?:think|thought)>[\s\S]*?<\/(?:think|thought)>\s*)+/i, '').trim();
}

function extractOpenAiChatText(data: Record<string, unknown>): string {
  const choices = data.choices as Array<Record<string, unknown>> | undefined;
  const first = choices?.[0];
  const msg = first?.message as Record<string, unknown> | undefined;
  const content = msg?.content;
  if (typeof content === 'string') return content;
  if (Array.isArray(content)) {
    const parts: string[] = [];
    for (const part of content) {
      if (typeof part === 'string') { parts.push(part); continue; }
      if (!part || typeof part !== 'object') continue;
      const p = part as Record<string, unknown>;
      const type = typeof p.type === 'string' ? p.type.toLowerCase() : '';
      if (type === 'thinking' || type === 'reasoning' || type === 'redacted_thinking') continue;
      if (typeof p.text === 'string') parts.push(p.text);
    }
    if (parts.length > 0) return parts.join('');
  }
  if (typeof first?.text === 'string') return first.text;
  const ollamaMsg = data.message as Record<string, unknown> | undefined;
  if (typeof ollamaMsg?.content === 'string') return ollamaMsg.content;
  return '';
}

function extractOpenAiResponsesText(data: Record<string, unknown>): string {
  if (typeof data.output_text === 'string' && data.output_text.trim()) return data.output_text;
  const output = data.output;
  if (!Array.isArray(output)) return '';
  const blocks: string[] = [];
  for (const item of output) {
    if (!item || typeof item !== 'object') continue;
    const rec = item as Record<string, unknown>;
    if (rec.type === 'reasoning') continue;
    if (Array.isArray(rec.content)) {
      for (const part of rec.content) {
        if (!part || typeof part !== 'object') continue;
        const p = part as Record<string, unknown>;
        if ((p.type === 'output_text' || p.type === 'text') && typeof p.text === 'string') {
          blocks.push(p.text);
        }
      }
    } else if (typeof rec.text === 'string') {
      blocks.push(rec.text);
    }
  }
  return blocks.join('\n');
}

function extractAnthropicText(data: Record<string, unknown>): string {
  const content = data.content;
  if (!Array.isArray(content)) return '';
  const blocks: string[] = [];
  for (const block of content) {
    if (!block || typeof block !== 'object') continue;
    const b = block as Record<string, unknown>;
    if (b.type === 'text' && typeof b.text === 'string') blocks.push(b.text);
  }
  return blocks.join('\n');
}

function extractGeminiText(data: Record<string, unknown>): string {
  const promptFeedback = data.promptFeedback as Record<string, unknown> | undefined;
  if (typeof promptFeedback?.blockReason === 'string' && promptFeedback.blockReason) {
    throw new SniperError('empty_blocked', `Blocked: ${promptFeedback.blockReason}`, { detail: promptFeedback.blockReason });
  }
  const candidates = data.candidates as Array<Record<string, unknown>> | undefined;
  const first = candidates?.[0];
  if (!first) return '';
  const content = first.content as Record<string, unknown> | undefined;
  const parts = content?.parts;
  const texts: string[] = [];
  if (Array.isArray(parts)) {
    for (const part of parts) {
      if (!part || typeof part !== 'object') continue;
      const p = part as Record<string, unknown>;
      if (p.thought === true) continue;
      if (typeof p.text === 'string') texts.push(p.text);
    }
  }
  const joined = texts.join('');
  if (!joined.trim()) {
    const finish = typeof first.finishReason === 'string' ? first.finishReason : '';
    if (finish === 'SAFETY' || finish === 'PROHIBITED_CONTENT' || finish === 'BLOCKLIST' || finish === 'RECITATION') {
      throw new SniperError('empty_blocked', `Blocked: ${finish}`, { detail: finish });
    }
  }
  return joined;
}

export function extractSniperReply(data: unknown, protocol: ResolvedProtocol): string {
  if (!data || typeof data !== 'object') return '';
  const rec = data as Record<string, unknown>;
  const order: ResolvedProtocol[] = [
    protocol,
    ...(['openai-chat', 'openai-responses', 'anthropic', 'gemini-native'] as ResolvedProtocol[]).filter((p) => p !== protocol),
  ];
  for (const proto of order) {
    const raw = proto === 'openai-chat'
      ? extractOpenAiChatText(rec)
      : proto === 'openai-responses'
        ? extractOpenAiResponsesText(rec)
        : proto === 'anthropic'
          ? extractAnthropicText(rec)
          : extractGeminiText(rec);
    const cleaned = stripThinkBlocks(raw);
    if (cleaned) return cleaned;
  }
  return '';
}

function safeStorage(kind: 'local' | 'session'): Storage | null {
  try {
    const s = kind === 'local' ? globalThis.localStorage : globalThis.sessionStorage;
    return s ?? null;
  } catch {
    return null;
  }
}

function readSessionKeys(): Partial<Record<SniperPreset, string>> {
  try {
    const raw = JSON.parse(safeStorage('session')?.getItem(SESSION_KEYS_KEY) ?? 'null');
    if (raw && typeof raw === 'object') return raw as Partial<Record<SniperPreset, string>>;
  } catch {}
  return {};
}

function writeSessionKeys(keys: Partial<Record<SniperPreset, string>>): void {
  try {
    const store = safeStorage('session');
    if (!store) return;
    if (Object.keys(keys).length === 0) store.removeItem(SESSION_KEYS_KEY);
    else store.setItem(SESSION_KEYS_KEY, JSON.stringify(keys));
  } catch {}
}

function readStoreV2(): PersistedStoreV2 {
  const empty: PersistedStoreV2 = { v: 2, activePreset: 'deepseek', sessionOnlyKey: false, profiles: {} };
  try {
    const raw = JSON.parse(safeStorage('local')?.getItem(STORAGE_KEY) ?? 'null') as Record<string, unknown> | null;
    if (!raw || typeof raw !== 'object') return empty;
    if (raw.v === 2) {
      const activePreset = isPresetId(raw.activePreset) ? raw.activePreset : 'deepseek';
      const sessionOnlyKey = raw.sessionOnlyKey === true;
      const profiles: Partial<Record<SniperPreset, SavedProfile>> = {};
      if (raw.profiles && typeof raw.profiles === 'object') {
        for (const [k, v] of Object.entries(raw.profiles as Record<string, unknown>)) {
          if (!isPresetId(k) || !v || typeof v !== 'object') continue;
          const p = v as Record<string, unknown>;
          profiles[k] = {
            endpoint: typeof p.endpoint === 'string' ? p.endpoint : SNIPER_PRESETS[k].endpoint,
            model: typeof p.model === 'string' ? p.model : SNIPER_PRESETS[k].model,
            protocol: isProtocolId(p.protocol) ? p.protocol : SNIPER_PRESETS[k].defaultProtocol,
            ...(typeof p.apiKey === 'string' && !sessionOnlyKey ? { apiKey: p.apiKey } : {}),
          };
        }
      }
      return { v: 2, activePreset, sessionOnlyKey, profiles };
    }
    // Legacy v1 migration: { preset, endpoint, model, apiKey }
    if (typeof raw.endpoint === 'string' || typeof raw.model === 'string') {
      const preset = isPresetId(raw.preset) ? raw.preset : 'custom';
      return {
        v: 2,
        activePreset: preset,
        sessionOnlyKey: false,
        profiles: {
          [preset]: {
            endpoint: typeof raw.endpoint === 'string' ? raw.endpoint : SNIPER_PRESETS[preset].endpoint,
            model: typeof raw.model === 'string' ? raw.model : SNIPER_PRESETS[preset].model,
            protocol: 'auto',
            apiKey: typeof raw.apiKey === 'string' ? raw.apiKey : '',
          },
        },
      };
    }
  } catch {}
  return empty;
}

export function loadPresetConfig(preset: SniperPreset): SniperConfig {
  const store = readStoreV2();
  const spec = SNIPER_PRESETS[preset];
  const saved = store.profiles[preset];
  const sessionKeys = readSessionKeys();
  const apiKey = store.sessionOnlyKey
    ? (sessionKeys[preset] ?? '')
    : (saved?.apiKey ?? sessionKeys[preset] ?? '');
  return {
    preset,
    endpoint: saved?.endpoint ?? spec.endpoint,
    model: saved?.model ?? spec.model,
    protocol: saved?.protocol ?? spec.defaultProtocol,
    apiKey,
    sessionOnlyKey: store.sessionOnlyKey,
  };
}

export function loadSniperConfig(): SniperConfig {
  const store = readStoreV2();
  return loadPresetConfig(store.activePreset);
}

export function saveSniperConfig(cfg: SniperConfig): void {
  const store = readStoreV2();
  const sessionKeys = readSessionKeys();
  const sessionOnlyKey = Boolean(cfg.sessionOnlyKey);

  if (sessionOnlyKey) {
    // Move any previously persisted localStorage keys into sessionStorage, then scrub localStorage completely
    for (const [k, prof] of Object.entries(store.profiles) as Array<[SniperPreset, SavedProfile]>) {
      if (prof.apiKey && !sessionKeys[k]) sessionKeys[k] = prof.apiKey;
      delete prof.apiKey;
    }
    if (cfg.apiKey) sessionKeys[cfg.preset] = cfg.apiKey;
    else delete sessionKeys[cfg.preset];
    writeSessionKeys(sessionKeys);
    store.profiles[cfg.preset] = {
      endpoint: cfg.endpoint,
      model: cfg.model,
      protocol: cfg.protocol,
    };
  } else {
    // Migrate session keys back to local profiles if switching off session-only
    for (const [k, keyVal] of Object.entries(sessionKeys) as Array<[SniperPreset, string]>) {
      if (keyVal && store.profiles[k] && !store.profiles[k]!.apiKey) {
        store.profiles[k]!.apiKey = keyVal;
      }
    }
    writeSessionKeys({});
    store.profiles[cfg.preset] = {
      endpoint: cfg.endpoint,
      model: cfg.model,
      protocol: cfg.protocol,
      apiKey: cfg.apiKey,
    };
  }

  store.activePreset = cfg.preset;
  store.sessionOnlyKey = sessionOnlyKey;
  try {
    safeStorage('local')?.setItem(STORAGE_KEY, JSON.stringify(store));
  } catch {}
}

export function clearSniperStorage(): void {
  try { safeStorage('local')?.removeItem(STORAGE_KEY); } catch {}
  try { safeStorage('session')?.removeItem(SESSION_KEYS_KEY); } catch {}
}

function buildHeaders(cfg: SniperConfig, resolved: ResolvedEndpoint): Record<string, string> {
  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  const key = cfg.apiKey.trim();
  if (key && /[^\x21-\x7e]/.test(key)) {
    throw new SniperError('auth', 'API key contains invalid non-ASCII or whitespace characters', {
      isLocal: resolved.isLocal,
      preset: cfg.preset,
      detail: 'Invalid API key characters',
    });
  }
  if (resolved.protocol === 'anthropic') {
    if (key) headers['x-api-key'] = key;
    headers['anthropic-version'] = '2023-06-01';
    headers['anthropic-dangerous-direct-browser-access'] = 'true';
  } else if (resolved.protocol === 'gemini-native') {
    if (key) headers['x-goog-api-key'] = key;
  } else if (resolved.isAzure) {
    if (key) headers['api-key'] = key;
  } else if (key) {
    headers.Authorization = `Bearer ${key}`;
  }

  if (cfg.preset === 'openrouter' || resolved.host.toLowerCase().includes('openrouter.ai')) {
    headers['X-Title'] = 'Verdict Margin';
  }
  return headers;
}

function buildRequestBody(
  protocol: ResolvedProtocol,
  model: string,
  prompt: string,
  maxTokens: number,
  reasoning: boolean,
): Record<string, unknown> {
  if (protocol === 'anthropic') {
    const body: Record<string, unknown> = {
      model,
      max_tokens: maxTokens,
      messages: [{ role: 'user', content: prompt }],
    };
    if (!reasoning) body.temperature = 0;
    return body;
  }
  if (protocol === 'gemini-native') {
    const generationConfig: Record<string, unknown> = { maxOutputTokens: maxTokens };
    if (!reasoning) generationConfig.temperature = 0;
    return {
      contents: [{ role: 'user', parts: [{ text: prompt }] }],
      generationConfig,
    };
  }
  if (protocol === 'openai-responses') {
    const body: Record<string, unknown> = {
      model,
      input: prompt,
      max_output_tokens: maxTokens,
    };
    if (!reasoning) body.temperature = 0;
    return body;
  }
  // openai-chat
  if (reasoning) {
    return {
      model,
      max_completion_tokens: maxTokens,
      messages: [{ role: 'user', content: prompt }],
    };
  }
  return {
    model,
    temperature: 0,
    max_tokens: maxTokens,
    messages: [{ role: 'user', content: prompt }],
  };
}

function buildCompatFallbackBody(
  protocol: ResolvedProtocol,
  prev: Record<string, unknown>,
  errorText: string,
): Record<string, unknown> | null {
  const err = errorText.toLowerCase();
  const mentionsTemp = /\btemperature\b/.test(err);
  const mentionsMaxTokens = /\bmax_tokens\b/.test(err);
  const mentionsMaxComp = /\bmax_completion_tokens\b/.test(err);
  const mentionsMaxOut = /\bmax_output_tokens\b|\bmaxoutputtokens\b/.test(err);
  if (!mentionsTemp && !mentionsMaxTokens && !mentionsMaxComp && !mentionsMaxOut) return null;

  const next: Record<string, unknown> = structuredClone(prev);
  let changed = false;

  if (protocol === 'gemini-native') {
    const gc = (next.generationConfig ?? {}) as Record<string, unknown>;
    if (mentionsTemp && 'temperature' in gc) { delete gc.temperature; changed = true; }
    if (mentionsMaxOut && 'maxOutputTokens' in gc) { delete gc.maxOutputTokens; changed = true; }
    if (changed) next.generationConfig = gc;
    return changed ? next : null;
  }

  if (mentionsTemp && 'temperature' in next) {
    delete next.temperature;
    changed = true;
  }
  if (protocol === 'openai-chat') {
    if ((mentionsMaxTokens || mentionsMaxComp) && 'max_tokens' in next) {
      next.max_completion_tokens = next.max_tokens;
      delete next.max_tokens;
      changed = true;
    } else if (mentionsMaxComp && 'max_completion_tokens' in next) {
      next.max_tokens = next.max_completion_tokens;
      delete next.max_completion_tokens;
      changed = true;
    }
  } else if (protocol === 'openai-responses' && mentionsMaxOut && 'max_output_tokens' in next) {
    delete next.max_output_tokens;
    changed = true;
  }
  return changed ? next : null;
}

function extractErrorDetail(rawText: string): string {
  const trimmed = rawText.trim();
  if (!trimmed) return '';
  try {
    const parsed = JSON.parse(trimmed) as Record<string, unknown>;
    const err = parsed.error as Record<string, unknown> | string | undefined;
    if (typeof err === 'string' && err.trim()) return err.trim().slice(0, 180);
    if (err && typeof err === 'object' && typeof err.message === 'string' && err.message.trim()) {
      return err.message.trim().slice(0, 180);
    }
    if (typeof parsed.message === 'string' && parsed.message.trim()) return parsed.message.trim().slice(0, 180);
  } catch {}
  return trimmed.replace(/\s+/g, ' ').slice(0, 180);
}

function parseRetryAfterMs(headerVal: string | null, retryMaxMs: number): number | null {
  if (!headerVal) return null;
  const trimmed = headerVal.trim();
  if (!trimmed) return null;
  const secs = Number(trimmed);
  if (Number.isFinite(secs) && secs >= 0) {
    return Math.min(Math.round(secs * 1000), retryMaxMs);
  }
  const dateMs = Date.parse(trimmed);
  if (Number.isFinite(dateMs)) {
    return Math.min(Math.max(0, dateMs - Date.now()), retryMaxMs);
  }
  return null;
}

function abortableSleep(ms: number, signal?: AbortSignal): Promise<void> {
  if (ms <= 0) return Promise.resolve();
  return new Promise((resolve, reject) => {
    if (signal?.aborted) {
      reject(new SniperError('aborted', 'Request aborted'));
      return;
    }
    const onAbort = (): void => {
      globalThis.clearTimeout(timer);
      reject(new SniperError('aborted', 'Request aborted'));
    };
    const timer = globalThis.setTimeout(() => {
      signal?.removeEventListener('abort', onAbort);
      resolve();
    }, ms);
    signal?.addEventListener('abort', onAbort, { once: true });
  });
}

function classifyHttpError(
  status: number,
  detail: string,
  resolved: ResolvedEndpoint,
  preset: SniperPreset,
): SniperError {
  const meta = { status, isLocal: resolved.isLocal, preset, detail };
  if (status === 401 || status === 403) return new SniperError('auth', `HTTP ${status}: ${detail}`, meta);
  if (status === 404) return new SniperError('not_found', `HTTP 404: ${detail}`, meta);
  if (status === 429) return new SniperError('rate_limit', `HTTP 429: ${detail}`, meta);
  return new SniperError('http', `HTTP ${status}${detail ? `: ${detail}` : ''}`, meta);
}

async function fetchWithTimeout(
  url: string,
  init: RequestInit,
  timeoutMs: number,
  signal?: AbortSignal,
  meta?: { isLocal: boolean; preset: SniperPreset },
): Promise<Response> {
  if (signal?.aborted) throw new SniperError('aborted', 'Request aborted');
  const timeoutCtl = new AbortController();
  let timedOut = false;
  const timer = globalThis.setTimeout(() => { timedOut = true; timeoutCtl.abort(); }, timeoutMs);
  const onAbort = (): void => timeoutCtl.abort();
  signal?.addEventListener('abort', onAbort, { once: true });
  try {
    return await fetch(url, { ...init, signal: timeoutCtl.signal });
  } catch (err) {
    if (signal?.aborted) throw new SniperError('aborted', 'Request aborted');
    if (timedOut) throw new SniperError('timeout', `Timed out after ${timeoutMs}ms`, meta);
    throw new SniperError('cors_network', err instanceof Error ? err.message : String(err), {
      ...meta,
      detail: err instanceof Error ? err.message : String(err),
    });
  } finally {
    globalThis.clearTimeout(timer);
    signal?.removeEventListener('abort', onAbort);
  }
}

export async function runDirectSniper(
  cfg: SniperConfig,
  prompt: string,
  signal?: AbortSignal,
  opts?: SniperRunOptions,
): Promise<string> {
  let resolved: ResolvedEndpoint;
  try {
    resolved = resolveSniperEndpoint(cfg.endpoint, cfg.model, cfg.protocol, cfg.preset);
  } catch {
    throw new SniperError('config', 'Invalid endpoint URL', { preset: cfg.preset });
  }
  if (!resolved.url) throw new SniperError('config', 'Missing endpoint URL', { preset: cfg.preset });
  const model = cfg.model.trim();
  if (!model) throw new SniperError('config', 'Missing model name', { preset: cfg.preset });

  const reasoning = isReasoningModel(model);
  const maxTokens = opts?.maxTokens ?? (reasoning ? 4096 : 2048);
  const timeoutMs = opts?.timeoutMs ?? 45_000;
  const maxRetries = opts?.maxRetries ?? 2;
  const retryBaseMs = opts?.retryBaseMs ?? 600;
  const retryMaxMs = opts?.retryMaxMs ?? 5_000;

  const headers = buildHeaders(cfg, resolved);
  let bodyObj = buildRequestBody(resolved.protocol, model, prompt, maxTokens, reasoning);
  let didCompatFallback = false;

  for (let attempt = 0; ; attempt += 1) {
    const res = await fetchWithTimeout(
      resolved.url,
      { method: 'POST', headers, body: JSON.stringify(bodyObj) },
      timeoutMs,
      signal,
      { isLocal: resolved.isLocal, preset: cfg.preset },
    );

    if (res.ok) {
      let data: unknown;
      try {
        data = await res.json();
      } catch {
        throw new SniperError('empty_blocked', 'Invalid JSON response', { isLocal: resolved.isLocal, preset: cfg.preset });
      }
      const reply = extractSniperReply(data, resolved.protocol);
      if (!reply) {
        throw new SniperError('empty_blocked', 'Empty model reply', { isLocal: resolved.isLocal, preset: cfg.preset });
      }
      return reply;
    }

    const rawErr = await res.text().catch(() => '');
    const detail = extractErrorDetail(rawErr);

    if (res.status === 400 && !didCompatFallback) {
      const compat = buildCompatFallbackBody(resolved.protocol, bodyObj, rawErr);
      if (compat) {
        didCompatFallback = true;
        bodyObj = compat;
        attempt -= 1;
        continue;
      }
    }

    if (RETRYABLE_STATUSES.has(res.status) && attempt < maxRetries) {
      const retryAfter = parseRetryAfterMs(res.headers.get('retry-after'), retryMaxMs);
      const backoff = Math.min(retryBaseMs * (2 ** attempt), retryMaxMs);
      const delayMs = retryAfter !== null ? retryAfter : backoff;
      await abortableSleep(delayMs, signal);
      continue;
    }

    throw classifyHttpError(res.status, detail, resolved, cfg.preset);
  }
}

function dedupeSortModels(items: string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of items) {
    const m = raw.trim().replace(/^models\//, '');
    if (!m || seen.has(m)) continue;
    seen.add(m);
    out.push(m);
  }
  return out.sort((a, b) => a.localeCompare(b));
}

function buildModelsUrl(cfg: SniperConfig, resolved: ResolvedEndpoint): { primary: string; fallback?: string; kind: 'ollama' | 'gemini' | 'openai' } {
  const u = new URL(resolved.url);
  if (cfg.preset === 'ollama' || u.port === '11434') {
    return {
      primary: `${u.origin}/api/tags`,
      fallback: `${u.origin}/v1/models`,
      kind: 'ollama',
    };
  }
  if (resolved.protocol === 'gemini-native') {
    const verMatch = u.pathname.match(/^(.*?\/v1(?:beta|alpha)?)(?:\/|$)/i);
    const basePath = verMatch ? verMatch[1] : '/v1beta';
    return { primary: `${u.origin}${basePath}/models`, kind: 'gemini' };
  }
  if (resolved.isAzure) {
    const apiVer = u.searchParams.get('api-version') || DEFAULT_AZURE_API_VERSION;
    return { primary: `${u.origin}/openai/models?api-version=${encodeURIComponent(apiVer)}`, kind: 'openai' };
  }
  const stripped = u.pathname
    .replace(/\/chat\/completions\/?$/i, '')
    .replace(/\/responses\/?$/i, '')
    .replace(/\/messages\/?$/i, '')
    .replace(/\/+$/, '');
  const basePath = stripped || '/v1';
  return { primary: `${u.origin}${basePath}/models`, kind: 'openai' };
}

function parseModelsPayload(data: unknown, kind: 'ollama' | 'gemini' | 'openai'): string[] {
  if (!data || typeof data !== 'object') return [];
  const rec = data as Record<string, unknown>;
  if (kind === 'ollama' && Array.isArray(rec.models)) {
    return dedupeSortModels(
      rec.models.map((m) => (m && typeof m === 'object' && typeof (m as Record<string, unknown>).name === 'string'
        ? (m as Record<string, unknown>).name as string : '')),
    );
  }
  if (kind === 'gemini' && Array.isArray(rec.models)) {
    const names: string[] = [];
    for (const m of rec.models) {
      if (!m || typeof m !== 'object') continue;
      const item = m as Record<string, unknown>;
      const methods = item.supportedGenerationMethods;
      if (Array.isArray(methods) && !methods.includes('generateContent')) continue;
      if (typeof item.name === 'string') names.push(item.name);
    }
    return dedupeSortModels(names);
  }
  const list = Array.isArray(rec.data) ? rec.data : Array.isArray(data) ? data : Array.isArray(rec.models) ? rec.models : [];
  const ids: string[] = [];
  for (const item of list) {
    if (typeof item === 'string') { ids.push(item); continue; }
    if (!item || typeof item !== 'object') continue;
    const obj = item as Record<string, unknown>;
    if (typeof obj.id === 'string') ids.push(obj.id);
    else if (typeof obj.name === 'string') ids.push(obj.name);
  }
  return dedupeSortModels(ids);
}

export async function fetchSniperModels(
  cfg: SniperConfig,
  signal?: AbortSignal,
  opts?: { timeoutMs?: number },
): Promise<SniperModelsResult> {
  const fallback = [...SNIPER_PRESETS[cfg.preset].models];
  let resolved: ResolvedEndpoint;
  try {
    resolved = resolveSniperEndpoint(cfg.endpoint, cfg.model || 'probe', cfg.protocol, cfg.preset);
  } catch {
    return { models: fallback, live: false, error: new SniperError('config', 'Invalid endpoint URL', { preset: cfg.preset }) };
  }
  if (!resolved.url) {
    return { models: fallback, live: false, error: new SniperError('config', 'Missing endpoint URL', { preset: cfg.preset }) };
  }

  const timeoutMs = opts?.timeoutMs ?? 12_000;
  let headers: Record<string, string>;
  try {
    headers = buildHeaders(cfg, resolved);
  } catch (err) {
    const sniperErr = err instanceof SniperError
      ? err
      : new SniperError('auth', err instanceof Error ? err.message : String(err), { isLocal: resolved.isLocal, preset: cfg.preset });
    return { models: fallback, live: false, error: sniperErr };
  }
  delete headers['Content-Type'];
  const target = buildModelsUrl(cfg, resolved);

  const tryFetch = async (url: string, kind: 'ollama' | 'gemini' | 'openai'): Promise<string[]> => {
    const res = await fetchWithTimeout(
      url,
      { method: 'GET', headers },
      timeoutMs,
      signal,
      { isLocal: resolved.isLocal, preset: cfg.preset },
    );
    if (!res.ok) {
      const detail = extractErrorDetail(await res.text().catch(() => ''));
      throw classifyHttpError(res.status, detail, resolved, cfg.preset);
    }
    return parseModelsPayload(await res.json(), kind);
  };

  try {
    const models = await tryFetch(target.primary, target.kind);
    if (models.length > 0) return { models, live: true };
    if (target.fallback) {
      const fb = await tryFetch(target.fallback, 'openai');
      if (fb.length > 0) return { models: fb, live: true };
    }
    return { models: fallback, live: false };
  } catch (err) {
    if (target.fallback && !(err instanceof SniperError && err.code === 'aborted')) {
      try {
        const fb = await tryFetch(target.fallback, 'openai');
        if (fb.length > 0) return { models: fb, live: true };
      } catch {}
    }
    const sniperErr = err instanceof SniperError
      ? err
      : new SniperError('cors_network', err instanceof Error ? err.message : String(err), { isLocal: resolved.isLocal, preset: cfg.preset });
    return { models: fallback, live: false, error: sniperErr };
  }
}

export async function testSniperConnection(
  cfg: SniperConfig,
  signal?: AbortSignal,
  opts?: SniperRunOptions,
): Promise<SniperTestResult> {
  const started = performance.now();
  let resolved: ResolvedEndpoint;
  try {
    resolved = resolveSniperEndpoint(cfg.endpoint, cfg.model, cfg.protocol, cfg.preset);
  } catch {
    return {
      ok: false,
      latencyMs: Math.max(1, Math.round(performance.now() - started)),
      protocol: detectSniperProtocol(cfg.endpoint, cfg.preset, cfg.protocol),
      resolvedUrl: '',
      detail: 'Invalid endpoint URL',
      errorCode: 'config',
    };
  }
  const reasoning = isReasoningModel(cfg.model);
  try {
    const reply = await runDirectSniper(cfg, 'Reply with OK.', signal, {
      maxTokens: opts?.maxTokens ?? (reasoning ? 64 : 16),
      timeoutMs: opts?.timeoutMs ?? 15_000,
      maxRetries: opts?.maxRetries ?? 0,
      retryBaseMs: opts?.retryBaseMs,
      retryMaxMs: opts?.retryMaxMs,
    });
    return {
      ok: true,
      latencyMs: Math.max(1, Math.round(performance.now() - started)),
      protocol: resolved.protocol,
      resolvedUrl: resolved.url,
      detail: reply.slice(0, 60),
    };
  } catch (err) {
    const se = err instanceof SniperError
      ? err
      : new SniperError('cors_network', err instanceof Error ? err.message : String(err));
    return {
      ok: false,
      latencyMs: Math.max(1, Math.round(performance.now() - started)),
      protocol: resolved.protocol,
      resolvedUrl: resolved.url,
      detail: se.detail || se.message,
      errorCode: se.code,
    };
  }
}
