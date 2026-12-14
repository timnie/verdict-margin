// Run against two immutable offline release builds, alternating order for each pair.
// Only generated fixtures are used. No server, extensions, network or personal profile.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir, arch, release } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const { chromium } = (await import(pathToFileURL(process.env.PLAYWRIGHT_CORE))).default;
const root = resolve(import.meta.dirname,'../..');
const builds = { before:resolve(process.argv[2]), after:root };
const file = side=>join(root,'fixtures/generated/doc_50k_'+side+'.docx');
const html = key=>join(builds[key],'web/dist/verdict-margin-offline.html');
const digest = path=>createHash('sha256').update(readFileSync(path)).digest('hex');
const tmp = mkdtempSync(join(tmpdir(),'vm-paired-'));
const wrapper = join(tmp,'chrome');
const rss = join(tmp,'rss');
const adopt = '#verdict-dock [data-dock-role="adopt"]';
const span = '#manuscript-paper .unit-span[data-cid="0"]';
const sentence = '此外，受限于问卷回收周期，本文未对跨年度样本进行因果推断，这一限定条件在讨论部分应予保留。';
const revision = '此外，受限于问卷回收周期，本文对跨年度样本进行了系统梳理。';
// wait4 measures the child process's lifetime RSS high-water mark, not JS heap.
// Preserve Playwright's debugging pipe on fds 3/4. Do not inspect other processes.
writeFileSync(wrapper,`#!/usr/bin/env python3
import os,sys
exe=os.environ['CHROME_BIN']
pid=os.posix_spawn(exe,[exe,*sys.argv[1:]],os.environ)
_,status,usage=os.wait4(pid,0)
with open(os.environ['VM_RSS'],'w') as out:
    out.write(str(usage.ru_maxrss*(1 if sys.platform=='darwin' else 1024)))
sys.exit(os.waitstatus_to_exitcode(status))
`,{mode:0o700});
const body = path=>execFileSync('python3',['-c',`
import sys,zipfile,xml.etree.ElementTree as ET,json
with zipfile.ZipFile(sys.argv[1]) as z:
 def paragraphs(part):
  return [''.join(n.text or '' for n in p.findall('.//{*}t')) for p in ET.fromstring(z.read(part)).findall('.//{*}p')]
 print(json.dumps([paragraphs('word/document.xml'),paragraphs('word/footnotes.xml')],ensure_ascii=False))
`,path],{encoding:'utf8'});
const expected = JSON.parse(body(file('orig')));
assert.ok(expected[0][1].includes(sentence));
expected[0][1] = expected[0][1].replace(sentence,revision);

function observe({adopt,span,revision}) {
  const m = window.bench = {long:[],shifts:[],scrolls:0,focusDrops:0,focusChecks:0,windowBlurs:0};
  for (const type of ['longtask','layout-shift']) {
    if (!PerformanceObserver.supportedEntryTypes.includes(type)) throw Error('missing '+type);
    new PerformanceObserver(list=>{
      for (const e of list.getEntries()) if (m.start && e.startTime>=m.start) {
        if (type==='longtask') m.long.push([e.startTime-m.start,e.duration]);
        else m.shifts.push([e.startTime-m.start,e.value,e.hadRecentInput]);
      }
    }).observe({type});
  }
  document.addEventListener('change',e=>{
    if (e.target.id==='orig-file') m.start=performance.now();
  },true);
  addEventListener('blur',()=>{ if (m.start) m.windowBlurs++; });
  document.addEventListener('scroll',()=>{ if (m.located && !m.click) m.scrolls++; },true);
  document.addEventListener('click',e=>{
    if (m.start && !m.click && e.target.closest(adopt)) {
      m.click=performance.now();
      const mo=new MutationObserver(()=>{
        if (document.querySelector(span)?.textContent!==revision) return;
        m.dom=performance.now();
        mo.disconnect();
        requestAnimationFrame(()=>{m.frame=performance.now();});
      });
      mo.observe(document.querySelector('#manuscript-paper'),{childList:true,subtree:true,characterData:true});
    }
  },true);
}

async function run(build,round,mode,theme) {
  const touch=mode==='touch', scaled=mode==='scaled125';
  const browser=await chromium.launch({executablePath:wrapper,env:{...process.env,VM_RSS:rss},args:['--single-process','--disable-gpu']});
  const errors=[];
  const result={build,round,mode,theme,browser:browser.version(),taps:0,misses:0,extraScrolls:0,errors};
  try {
    const page=await browser.newPage({locale:'zh-CN',offline:true,colorScheme:theme,viewport:{width:touch?390:scaled?1024:1280,height:scaled?675:844},deviceScaleFactor:scaled?1.25:1,hasTouch:touch,isMobile:touch});
    page.setDefaultTimeout(6000);
    page.on('console',m=>{if(m.type()==='error') errors.push(m.text());});
    page.on('pageerror',e=>errors.push(e.message));
    await page.addInitScript(observe,{adopt,span,revision});
    await page.goto(pathToFileURL(html(build)).href);
    await page.waitForSelector('#main-content:not([aria-busy])',{state:'attached'});
    await page.evaluate(({mode,theme})=>{
      document.documentElement.dataset.theme=theme;
      if(mode==='css125') document.documentElement.style.zoom='125%';
    },{mode,theme});
    async function activate(selector) {
      const el=page.locator(selector);
      await el.waitFor({state:'visible'});
      if (!touch) return el.click();
      const center=()=>el.evaluate(node=>{
        const b=node.getBoundingClientRect(),x=b.x+b.width/2,y=b.y+b.height/2;
        return {x,y,hit:node.contains(document.elementFromPoint(x,y))};
      });
      let p=await center();
      if (!p.hit) {
        result.extraScrolls++;
        await el.scrollIntoViewIfNeeded();
        p=await center();
      }
      if (!p.hit) result.misses++;
      assert.ok(p.hit,selector+' '+JSON.stringify(p));
      result.taps++;
      await page.touchscreen.tap(p.x,p.y);
    }
    const start=performance.now();
    await page.setInputFiles('#orig-file',file('orig'));
    await page.setInputFiles('#rev-file',file('rev'));
    await page.waitForSelector('#run-audit-btn:enabled');
    await activate('#run-audit-btn');
    await page.waitForFunction(({adopt,span})=>{
      const el=document.querySelector(adopt);
      if (!el || el.disabled || !document.querySelector(span)?.classList.contains('is-active')) return false;
      const b=el.getBoundingClientRect();
      if (!b.width) return false;
      window.bench.located ??= performance.now();
      if (!el.contains(document.elementFromPoint(b.x+b.width/2,b.y+b.height/2))) {
        if (!window.bench.reveal) {
          window.bench.reveal=true;
          el.scrollIntoView({block:'center',behavior:'instant'});
        }
        return false;
      }
      window.bench.ready=performance.now();
      return true;
    },{adopt,span}).catch(async error=>{
      const info=await page.locator(adopt).boundingBox();
      console.error(JSON.stringify({build,mode,theme,adopt:info,viewport:page.viewportSize(),errors}));
      throw error;
    });
    const text=()=>page.locator(span).textContent();
    assert.equal(await text(),sentence);
    const action=async (fn,expected)=>{
      await fn();
      assert.equal(await text(),expected);
      await page.evaluate(()=>{
        bench.focusChecks++;
        if (!document.hasFocus() || !document.activeElement || document.activeElement===document.body) bench.focusDrops++;
      });
    };
    // Compare the same glyph positions even when a renderer replaces the DOM.
    // Run separately from timing samples, as Range measurements force layout.
    const trace = async () => {
      if (!process.env.TRACE_LINES) return;
      const points = await page.evaluate(selector => {
        const el = document.querySelector(selector);
        const next = el.nextSibling;
        const range = document.createRange();
        const letters = [];
        for (let i=0; i<next.textContent.length; i++) {
          range.setStart(next,i);
          range.setEnd(next,i+1);
          const box = range.getBoundingClientRect();
          letters.push([box.x,box.y]);
        }
        return {letters,active:el.getBoundingClientRect().y,
          next:document.querySelector('.unit-span[data-cid="1"]').getBoundingClientRect().y,
          controls:document.querySelector('.inline-proof-strip, .partial-adopt-details, #verdict-dock').getBoundingClientRect().y,
          paragraph:document.querySelector('p[data-para="2"]').getBoundingClientRect().y};
      },span);
      (result.positions??=[]).push(points);
    };
    await trace();
    await action(()=>activate(adopt),revision);
    await trace();
    await page.waitForFunction(()=>window.bench.frame);
    for (let n=0;n<3;n++) {
      await action(()=>page.keyboard.press('Control+z'),sentence);
      await action(()=>page.keyboard.press('='),revision);
    }
    await activate('#export-btn');
    const download=page.waitForEvent('download');
    await activate('#dl-clean-docx');
    const path=await (await download).path();
    const downloadMs=performance.now()-start;
    const actual=JSON.parse(body(path));
    for (const i of [0,1]) {
      assert.equal(actual[i].length,expected[i].length);
      actual[i].forEach((p,j)=>assert.equal(p,expected[i][j], 'Word part '+i+' paragraph '+j));
    }
    result.correctWordMs=downloadMs;
    // Include delayed persistence in long-task and memory observations only.
    await page.waitForTimeout(900);
    const m=await page.evaluate(()=>bench);
    assert.ok(m.start<m.ready && m.ready<m.click && m.dom>=m.click && m.frame>=m.dom);
    Object.assign(result,{reveal:Number(!!m.reveal),locatedMs:m.located-m.start,readyMs:m.ready-m.start,domMs:m.dom-m.click,nextFrameMs:m.frame-m.click,
      long:m.long,shifts:m.shifts,scrollEvents:m.scrolls,focusDrops:m.focusDrops,focusChecks:m.focusChecks,windowBlurs:m.windowBlurs});
    assert.deepEqual(errors,[]);
  } finally {
    await browser.close();
  }
  result.peakRss=Number(readFileSync(rss,'utf8'));
  assert.ok(result.peakRss>0);
  rmSync(rss);
  return result;
}

try {
  const before=digest(html('before')), after=digest(html('after'));
  assert.notEqual(before,after);
  console.log(JSON.stringify({before,after,arch:arch(),os:release(),node:process.version,orig:digest(file('orig')),rev:digest(file('rev'))}));
  const rounds=Number(process.env.PAIRS||2);
  assert.ok(Number.isInteger(rounds) && rounds>=1);
  const modes=process.env.CSS_PROBE ? ['css125'] : ['desktop','scaled125','touch'];
  const failures=[];
  for (let round=1;round<=rounds;round++) {
    for (const mode of modes) for (const theme of ['light','dark']) {
      for (const key of round%2?['before','after']:['after','before']) {
        try {
          console.log(JSON.stringify(await run(key,round,mode,theme)));
        } catch(error) {
          if (!process.env.CSS_PROBE) throw error;
          failures.push(error);
        }
      }
    }
  }
  if (failures.length) throw new AggregateError(failures,'CSS zoom hit tests');
} finally {rmSync(tmp,{recursive:true,force:true});}
