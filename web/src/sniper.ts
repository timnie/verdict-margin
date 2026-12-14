export type SniperPreset = 'deepseek' | 'openai' | 'gemini' | 'ollama' | 'custom';
interface SniperConfig { preset: SniperPreset; endpoint: string; model: string; apiKey: string; }

export const SNIPER_PRESETS: Record<Exclude<SniperPreset, 'custom'>, { endpoint: string; model: string }> = {
  deepseek: { endpoint: 'https://api.deepseek.com/v1/chat/completions', model: 'deepseek-chat' },
  openai: { endpoint: 'https://api.openai.com/v1/chat/completions', model: 'gpt-4o-mini' },
  gemini: { endpoint: 'https://generativelanguage.googleapis.com/v1beta/openai/chat/completions', model: 'gemini-2.5-flash' },
  ollama: { endpoint: 'http://127.0.0.1:11434/v1/chat/completions', model: 'qwen2.5:7b' },
};

const KEY = 'ad-sniper-cfg';

export function loadSniperConfig(): SniperConfig {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? 'null') as Partial<SniperConfig> | null;
    if (raw?.endpoint && raw.model) {
      return { preset: raw.preset ?? 'deepseek', endpoint: raw.endpoint, model: raw.model, apiKey: raw.apiKey ?? '' };
    }
  } catch {}
  return { preset: 'deepseek', ...SNIPER_PRESETS.deepseek, apiKey: '' };
}

export function saveSniperConfig(cfg: SniperConfig): void {
  try { localStorage.setItem(KEY, JSON.stringify(cfg)); } catch {}
}

export async function runDirectSniper(cfg: SniperConfig, prompt: string, signal?: AbortSignal): Promise<string> {
  const isAnthropic = cfg.endpoint.includes('anthropic.com');
  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  if (isAnthropic) {
    headers['x-api-key'] = cfg.apiKey;
    headers['anthropic-version'] = '2023-06-01';
    headers['anthropic-dangerous-direct-browser-access'] = 'true';
  } else if (cfg.apiKey.trim()) {
    headers.Authorization = `Bearer ${cfg.apiKey.trim()}`;
  }
  const body = isAnthropic
    ? { model: cfg.model, max_tokens: 2048, messages: [{ role: 'user', content: prompt }] }
    : { model: cfg.model, temperature: 0, messages: [{ role: 'user', content: prompt }] };
  const timeout = new AbortController();
  const timer = window.setTimeout(() => timeout.abort(), 45_000);
  const onAbort = (): void => timeout.abort();
  signal?.addEventListener('abort', onAbort, { once: true });
  try {
    const res = await fetch(cfg.endpoint, { method: 'POST', headers, body: JSON.stringify(body), signal: timeout.signal });
    if (!res.ok) throw new Error(`HTTP ${res.status}: ${(await res.text()).slice(0, 120)}`);
    const data = await res.json();
    const content = isAnthropic ? data?.content?.[0]?.text : data?.choices?.[0]?.message?.content;
    if (typeof content !== 'string' || !content.trim()) throw new Error('empty model reply');
    return content;
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener('abort', onAbort);
  }
}
