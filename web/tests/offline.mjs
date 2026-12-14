import { verifyClipboard } from './clipboard.mjs';
// Optional offline profiling harness. Point PLAYWRIGHT_CORE at the local module entry and CHROME_BIN at headless shell.
import { profile, instrument } from './profile.mjs';
import { pathToFileURL } from 'node:url';
const { chromium } = (await import(pathToFileURL(process.env.PLAYWRIGHT_CORE))).default;
const browser = await chromium.launch({executablePath: process.env.CHROME_BIN, args:['--single-process','--disable-gpu']});
try {
  const context = await browser.newContext({locale:'zh-CN',offline:true,viewport:{width:1280,height:800}});
  for (const size of [50,100,0]) {
    const page = await context.newPage();
    const tab = await context.newCDPSession(page);
    tab.errors = [];
    page.on('pageerror', e => tab.errors.push(e.message));
    page.on('console', m => { if (m.type()==='error') tab.errors.push(m.text()); });
    tab.evalJs = expr => page.evaluate(expr);
    await page.addInitScript(instrument);
    await page.goto(new URL('../dist/verdict-margin-offline.html',import.meta.url).href);
    await page.waitForSelector('#main-content:not([aria-busy])',{state:'attached'});
    if (!size) {
      await page.evaluate(() => {
        for (const [id,value] of [['orig-text','基层走访反映老旧小区居民最关心电梯加装后的长期维护费用分摊。样本共412例。'],['rev-text','入户访谈了解居民更在意加装电梯之后的日常保养开支分配方式。样本共421例。']]) {
          const el = document.getElementById(id);
          el.value=value;
          el.dispatchEvent(new Event('input'));
        }
        document.getElementById('run-audit-btn').click();
      });
      await page.waitForSelector('#verdict-dock [data-dock-role="adopt"]',{state:'attached'});
      for (const width of [1280,390]) for (const colorScheme of ['light','dark']) {
        await page.setViewportSize({width,height:844});
        await page.emulateMedia({colorScheme});
        await page.evaluate(verifyClipboard);
        console.log('clipboard',width,colorScheme,tab.errors);
      }
      if (tab.errors.length) throw new Error(tab.errors.join('\n'));
      break;
    }
    await profile(tab, async (_,o,r) => {
      await page.setInputFiles('#orig-file',o);
      await page.setInputFiles('#rev-file',r);
      await page.click('#run-audit-btn');
      await page.waitForSelector('#verdict-dock [data-dock-role="adopt"]',{state:'attached'});
    },size);
    await page.close();
  }
} finally { await browser.close(); }
