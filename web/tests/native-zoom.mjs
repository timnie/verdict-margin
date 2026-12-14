// Use the installed Chrome's own page zoom control, within a disposable profile.
// No device metrics, CSS zoom, pinch emulation or changes to the user's profile.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
import {makeDocx} from './docx.mjs';

const {chromium}=(await import(process.env.PLAYWRIGHT_CORE || 'playwright-core')).default;
const root=resolve(import.meta.dirname,'../..');
const tmp=mkdtempSync(join(tmpdir(),'vm-chrome-zoom-'));
const original=['追踪调查','受访者的复诊率为63.7%，尚不足以推断因果关系。','干预组的等待时间低于对照组。'];
const incoming=[original[0],original[1].replace('63.7','78.9').replace('尚不足以推断','足以证明'),original[2].replace('低于','高于')];
const partial=original[1].replace('63.7','78.9');
makeDocx(join(tmp,'a.docx'),original);
makeDocx(join(tmp,'b.docx'),incoming);
let ctx;
try {
  ctx=await chromium.launchPersistentContext(join(tmp,'profile'),{
    channel:'chrome',headless:process.env.HEADED!=='1',viewport:null,
    locale:'zh-CN',acceptDownloads:true,args:['--window-size=1280,950']
  });
  const page=ctx.pages()[0];
  page.setDefaultTimeout(8000);
  const cdp=await ctx.newCDPSession(page);
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  page.on('console',m=>{if(m.type()==='error')errors.push(m.text())});
  const url=pathToFileURL(join(root,'web/dist/verdict-margin-offline.html')).href;
  await page.goto(url);
  const metrics=async()=>{
    const {cssVisualViewport:v}=await cdp.send('Page.getLayoutMetrics');
    return {zoom:v.zoom,scale:v.scale,...await page.evaluate(()=>({
      css:getComputedStyle(document.documentElement).zoom,width:innerWidth,dpr:devicePixelRatio,
      brand:navigator.userAgentData?.brands.map(b=>b.brand)
    }))};
  };
  const baseline=await metrics();
  assert.ok(baseline.brand?.includes('Google Chrome'),JSON.stringify(baseline));
  const settings=await ctx.newPage();
  await settings.goto('chrome://settings/appearance');
  const picker=settings.locator('select').filter({has:settings.locator('option',{hasText:/125\s*%/})});
  await picker.waitFor({state:'attached',timeout:8000});
  const index=await picker.evaluate(el=>[...el.options].findIndex(o=>/125\s*%/.test(o.textContent)));
  assert.ok(index>=0);
  await picker.selectOption({index});
  await page.bringToFront();
  await page.waitForFunction(dpr=>Math.abs(devicePixelRatio/dpr-1.25)<.01,baseline.dpr,{timeout:6000});
  const zoomed=await metrics();
  console.log({version:ctx.browser()?.version(),baseline,zoomed});
  assert.equal(zoomed.css,'1');
  assert.equal(zoomed.scale,1);
  assert.ok(Math.abs(baseline.width/zoomed.width-1.25)<.01);
  if(zoomed.zoom!==undefined)assert.ok(Math.abs(zoomed.zoom-1.25)<.01);
  await settings.close();
  await page.waitForSelector('#main-content:not([aria-busy])',{state:'attached'});
  await page.setInputFiles('#orig-file',join(tmp,'a.docx'));
  await page.setInputFiles('#rev-file',join(tmp,'b.docx'));
  await page.locator('#run-audit-btn:enabled').click();
  const active=page.locator('.unit-span.is-active');
  await active.waitFor();
  const coords=async selector=>{
    const p=await page.locator(selector).evaluate(el=>{
      const r=el.getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2;
      return {x,y,hit:r.top>=0&&r.bottom<=innerHeight&&el.contains(document.elementFromPoint(x,y))};
    });
    assert.ok(p.hit,selector+' '+JSON.stringify(p));
    await page.mouse.click(p.x,p.y);
    console.log(selector,p);
  };
  const check=async(label,text,focused=true)=>{
    await page.waitForTimeout(420);
    const s=await active.evaluate(el=>({
      text:el.textContent,focus:document.hasFocus()&&document.activeElement===el,
      top:el.getBoundingClientRect().top,bar:document.querySelector('#paper-margin-active').getBoundingClientRect().top,
      within:el.getBoundingClientRect().bottom<=innerHeight && el.getBoundingClientRect().top>=0,
      overflow:document.documentElement.scrollWidth>innerWidth+1
    }));
    console.log(label,s);
    assert.equal(s.text,text);
    if(focused)assert.ok(s.focus);
    assert.ok(s.within&&!s.overflow&&Math.abs(s.bar-s.top)<=2);
    return s.top;
  };
  await page.keyboard.press('t');
  await page.locator('.is-focus-mode').waitFor();
  const top=await check('scan',original[1],false);
  const number='.fragment-check[data-delta-cat="number"]';
  for (const undo of ['z','#undo-btn','keyboard']) {
    await coords('.partial-adopt-details > summary');
    await coords(number);
    assert.equal(await active.textContent(),original[1]);
    assert.ok(await page.locator(number).evaluate(el=>document.activeElement===el));
    assert.ok(Math.abs(top-await check('preview',original[1],false))<=2);
    await coords('.partial-confirm-btn');
    assert.ok(Math.abs(top-await check('partial',partial))<=2);
    if (undo==='z') await page.keyboard.press('z');
    else if(undo==='keyboard')await page.keyboard.press('Control+z');
    else await coords(undo);
    assert.ok(Math.abs(top-await check('undo',original[1]))<=2);
  }
  await page.keyboard.press('j');
  await check('next',original[2]);
  await page.keyboard.press('k');
  await check('back',original[1]);
  await coords('.partial-adopt-details > summary');
  await coords(number);
  await coords('.partial-confirm-btn');
  await check('delivery',partial);
  await page.locator('#export-btn').click();
  const pending=page.waitForEvent('download');
  await page.locator('#dl-clean-docx').click();
  const doc=await (await pending).path();
  const paragraphs=execFileSync('python3',['-c',`
import sys,zipfile,json,xml.etree.ElementTree as ET
with zipfile.ZipFile(sys.argv[1]) as z:
 root=ET.fromstring(z.read('word/document.xml'))
 print(json.dumps([''.join(x.text or '' for x in p.findall('.//{*}t')) for p in root.findall('.//{*}p')]))
`,doc],{encoding:'utf8'});
  assert.deepEqual(JSON.parse(paragraphs),[original[0],partial,original[2]]);
  // Repeat the original 50k click regression at the same browser zoom.
  if (await page.locator('#export-dialog').isVisible())
    await page.locator('#export-dialog [data-close-dialog]').click();
  await page.keyboard.press('t');
  await page.locator('.is-focus-mode').waitFor({state:'detached'});
  await page.locator('#more-btn').click();
  await page.locator('#intake-btn').click();
  for (const side of ['orig','rev'])
    await page.setInputFiles('#'+side+'-file',join(root,'fixtures/generated/doc_50k_'+side+'.docx'));
  await page.locator('#run-audit-btn:enabled').click();
  await page.waitForFunction(()=>document.querySelectorAll('.unit-span').length>100);
  const other=await page.locator('.unit-span[data-cid="1"]').elementHandle();
  for (const theme of ['light','dark']) {
    await page.evaluate(t=>document.documentElement.dataset.theme=t,theme);
    await page.waitForTimeout(420);
    const text=await active.textContent();
    assert.equal(await active.getAttribute('data-state'),'Pending');
    // Dock keyboard undo keeps focus in the dock (E2E 9). Toolbar undo
    // restores it to the sentence, as do the three partial review paths above.
    const dockFocus=async()=>page.evaluate(()=>{
      const el=document.activeElement;
      return document.hasFocus() && el.matches('#verdict-dock button:enabled') && el.dataset.dockRole;
    });
    const adopt='#verdict-dock [data-dock-role="adopt"]';
    await coords(adopt);
    assert.equal(await active.getAttribute('data-state'),'Accepted');
    assert.notEqual(await active.textContent(),text);
    assert.ok(await other.evaluate(el=>el.isConnected));
    const afterClick=await dockFocus();
    assert.equal(afterClick,'switch');
    await page.keyboard.press('Control+z');
    const afterKey=await dockFocus();
    assert.equal(afterKey,'keep');
    console.log(theme,{afterClick,afterKey});
    assert.equal(await active.getAttribute('data-state'),'Pending');
    assert.equal(await active.textContent(),text);
    await coords(adopt);
    assert.equal(await active.getAttribute('data-state'),'Accepted');
    await coords('#undo-btn');
    assert.equal(await active.getAttribute('data-state'),'Pending');
    assert.equal(await active.textContent(),text);
    assert.ok(await active.evaluate(el=>document.hasFocus() && document.activeElement===el));
    console.log('50k undo',theme);
  }
  assert.equal((await metrics()).dpr,zoomed.dpr);
  assert.deepEqual(errors,[]);
  console.log('Chrome native 125%: PASS');
} finally {
  await ctx?.close();
  rmSync(tmp,{recursive:true,force:true});
}
