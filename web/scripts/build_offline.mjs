import { execFileSync } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const WEB = resolve(import.meta.dirname, '..');
const TMP_DIST = join(WEB, 'dist-offline');
const OUT_DIR = join(WEB, 'dist');
const OUT_FILE = join(OUT_DIR, 'verdict-margin-offline.html');

execFileSync(join(WEB, 'node_modules', '.bin', 'vite'), ['build'], {
  cwd: WEB,
  stdio: 'inherit',
  env: { ...process.env, AD_OFFLINE: '1' },
});

try {
  const html = readFileSync(join(TMP_DIST, 'index.html'), 'utf8');
  const assetsDir = join(TMP_DIST, 'assets');
  const assets = readdirSync(assetsDir);
  const cssFile = assets.find((f) => f.endsWith('.css'));
  const jsFile = assets.find((f) => f.endsWith('.js'));
  if (!jsFile) throw new Error(`Missing built offline JS asset in ${assetsDir}`);

  const js = readFileSync(join(assetsDir, jsFile), 'utf8').replaceAll('</script', '<\\/script');
  const wasmB64 = readFileSync(join(WEB, 'src', 'wasm', 'ad_wasm_bg.wasm')).toString('base64');

  let packed = html
    .replace(/<script[^>]+src="[^"]+"[^>]*><\/script>/, '')
    .replace(/\s*<link[^>]+rel="manifest"[^>]*>/g, '');
  if (cssFile) {
    const css = readFileSync(join(assetsDir, cssFile), 'utf8').replaceAll('</style', '<\\/style');
    packed = packed.replace(/<link[^>]+rel="stylesheet"[^>]*>/, () => `<style>${css}</style>`);
  } else {
    const mainHtml = readFileSync(join(OUT_DIR, 'index.html'), 'utf8');
    const styleMatch = mainHtml.match(/<style>[\s\S]*?<\/style>/);
    if (styleMatch) packed = packed.replace('</head>', () => `${styleMatch[0]}\n</head>`);
  }
  packed = packed.replace('</body>', () => `<script>window.__AD_WASM_B64="${wasmB64}";</script>\n<script>${js}</script>\n</body>`);

  if (!packed.includes('window.__AD_WASM_B64=')) throw new Error('Failed to inline JS/WASM into offline HTML');
  mkdirSync(OUT_DIR, { recursive: true });
  writeFileSync(OUT_FILE, packed);
  console.log(`Built single-file offline bundle: ${OUT_FILE} (${(Buffer.byteLength(packed) / 1024).toFixed(1)} kB)`);
} finally {
  rmSync(TMP_DIST, { recursive: true, force: true });
}
