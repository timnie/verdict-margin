import { defineConfig, type Plugin } from 'vite';

const offline = process.env.AD_OFFLINE === '1';

function inlineCssAndPreloadWasm(): Plugin {
  return {
    name: 'inline-css-and-preload-wasm',
    enforce: 'post',
    apply: 'build',
    generateBundle(_, bundle) {
      const htmlAsset = bundle['index.html'];
      if (!htmlAsset || htmlAsset.type !== 'asset' || typeof htmlAsset.source !== 'string') return;
      let html = htmlAsset.source;

      const cssKey = Object.keys(bundle).find((k) => k.endsWith('.css'));
      if (cssKey) {
        const cssAsset = bundle[cssKey];
        if (cssAsset?.type === 'asset' && typeof cssAsset.source === 'string') {
          const cssText = cssAsset.source.replaceAll('</style', '<\\/style');
          html = html.replace(/<link[^>]+rel="stylesheet"[^>]*>/, () => `<style>${cssText}</style>`);
          delete bundle[cssKey];
        }
      }

      const wasmKey = Object.keys(bundle).find((k) => k.endsWith('.wasm'));
      if (wasmKey) {
        const preloadTag = `<link rel="preload" href="./${wasmKey}" as="fetch" type="application/wasm" crossorigin>`;
        html = html.replace('</head>', () => `  ${preloadTag}\n</head>`);
      }

      htmlAsset.source = html;
    },
  };
}

export default defineConfig({
  base: './',
  plugins: offline ? [] : [inlineCssAndPreloadWasm()],
  server: {
    fs: {
      allow: ['..'],
    },
  },
  build: {
    target: 'es2022',
    ...(offline ? {
      outDir: 'dist-offline',
      assetsInlineLimit: 0,
      rollupOptions: {
        output: {
          format: 'iife',
          inlineDynamicImports: true,
        },
      },
    } : {}),
  },
});
