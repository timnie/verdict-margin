// Local replay with synthetic Word files. Record only when a destination is supplied.
import assert from 'node:assert/strict';
import { mkdtempSync,rmSync,mkdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join,resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { makeDocx } from './docx.mjs';
import {orig,rev} from './focus-pair.mjs';
const {chromium}=(await import(pathToFileURL(process.env.PLAYWRIGHT_CORE))).default;
const temp=mkdtempSync(join(tmpdir(),'vm-review-'));
const root=resolve(process.argv[2]||resolve(import.meta.dirname,'../..'));
const record=process.argv[3];
makeDocx(join(temp,'研究原稿.docx'),orig);
makeDocx(join(temp,'修订稿.docx'),rev);
async function run(touch,reduced,focus=!touch){
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:['--single-process','--disable-gpu']});
  try {
    const viewport=touch?{width:390,height:844}:{width:1280,height:844};
    const page=await browser.newPage({locale:'zh-CN',offline:true,viewport,colorScheme:process.env.DARK?'dark':'light',hasTouch:touch,isMobile:touch,
      reducedMotion:reduced?'reduce':'no-preference',recordVideo:record?{dir:temp,size:viewport}:undefined});
    page.setDefaultTimeout(4000);
    const errors=[];
    page.on('pageerror',e=>errors.push(e.message));
    page.on('console',m=>{if(m.type()==='error')errors.push(m.text());});
    const wait=ms=>page.waitForTimeout(record?ms:Math.min(340,ms));
    const active=page.locator('.unit-span.is-active');
    const number=touch?'.proof-delta-item[data-delta-cat="number"]':'.fragment-check[data-delta-cat="number"]';
    const confirm=touch?'.proof-confirm-btn':'.partial-confirm-btn';
    const measure=async name=>{
      await wait(410);
      const state=await page.evaluate(()=>{
        const top=s=>Math.round(document.querySelector(s)?.getBoundingClientRect().top??-1);
        const current=document.querySelector('.unit-span.is-active');
        const inline=document.querySelector('.inline-proof-strip');
        const region=inline ?? document.querySelector('#evidence-stage');
        const status=region.querySelector('.proof-status');
        const marks=sel=>Array.from(current.querySelectorAll(sel),m=>m.textContent);
        return {text:current.textContent,focus:document.activeElement.className,
          selected:current===document.activeElement && current.ariaCurrent==='true',
          original:marks('.proof-original'),applied:marks('.proof-preview-mark'),
          sidebarOpen:!!document.querySelector('.partial-adopt-details[open]'),
          visibleStatus:!!status && getComputedStyle(status).clipPath==='none',
          next:inline?!!region.querySelector('.proof-next'):!!document.querySelector('.index-row:not(.is-active):not([hidden])'),
          controls:document.querySelectorAll('#manuscript-paper button, .reading-modes').length,
          fits:region.getBoundingClientRect().bottom<=innerHeight && current.getBoundingClientRect().top>=46,
          overflow:document.documentElement.scrollWidth>innerWidth+1,
          bar:top('#paper-margin-active'),active:top('.unit-span.is-active'),controlsTop:Math.round(region.getBoundingClientRect().top),following:top('.unit-span[data-cid="1"]'),
          status:document.querySelector('#progress-stat').textContent,delta:status?.textContent};
      });
      console.log(name,JSON.stringify(state));
      if(record)await page.screenshot({path:join(record,name+'.png')});
      await wait(640);
      return state;
    };
    const click=async sel=>{
      const el=page.locator(sel);
      if(touch)return el.tap();
      if(!record)return el.click();
      await el.scrollIntoViewIfNeeded();
      const b=await el.boundingBox();
      await page.mouse.move(b.x+b.width/2,b.y+b.height/2,{steps:25});
      await wait(280);
      await el.click();
    };
    await page.goto(pathToFileURL(resolve(root,'web/dist/verdict-margin-offline.html')).href);
    await page.waitForSelector('#main-content:not([aria-busy])',{state:'attached'});
    if(record) {
      mkdirSync(record,{recursive:true});
      // A cursor for headless recordings. No app nodes, layout or events modified.
      await page.evaluate(()=>{
        const pointer=document.createElement('div');
        pointer.style.cssText='position:fixed;pointer-events:none;z-index:2147483647;left:-3px;top:-2px;width:20px;height:25px;filter:drop-shadow(0 1px 2px #3335);display:none';
        pointer.innerHTML='<svg viewBox="0 0 20 25"><path d="M2 2V21L7 16L11 24L15 22L11 14L18 14Z" fill="#18191a" stroke="white" stroke-width="1.6"/></svg>';
        document.body.append(pointer);
        addEventListener('pointermove',e=>{pointer.style.display='block';pointer.style.transform='translate('+e.clientX+'px,'+e.clientY+'px)'});
      });
    }
    await page.setInputFiles('#orig-file',join(temp,'研究原稿.docx'));
    await page.setInputFiles('#rev-file',join(temp,'修订稿.docx'));
    await click('#run-audit-btn:enabled');
    await active.waitFor();
    assert.equal(await active.textContent(),orig[2]);
    await wait(850);
    if(focus) {
      if(touch) {
        await click('#settings-menu-btn');
        await click('#settings-focus-wrap');
        assert.equal(await page.locator('#settings-popover').isVisible(),false);
      } else await page.keyboard.press('t');
      await page.locator('.is-focus-mode').waitFor();
    }
    const initial=await measure('scan');
    if(!touch)await click('.partial-adopt-details summary');
    await click(number);
    const preview=await measure('preview');
    assert.equal(preview.text,orig[2]);
    await click(confirm);
    const done=await measure('partial');
    assert.equal(done.text,orig[2].replace('63.7','78.9'));
    await click(touch?'.proof-undo':'#undo-btn');
    const restored=await measure('undo');
    assert.equal(restored.text,orig[2]);
    if(touch) await click('.proof-next');
    else await page.keyboard.press('j');
    const next=await measure('next');
    assert.equal(next.text,orig[4]);
    if (record) {
      // Replay the same keyboard route even on builds without an inline
      // next button for a single change. Touch uses the current controls.
      if (touch) await click('.proof-next');
      else await page.keyboard.press('j');
      const third=await measure('third');
      assert.equal(third.text,orig[5]);
      assert.match(third.focus,/unit-span is-active/);
      if (!touch) {
        await page.keyboard.press('k');
        assert.equal((await measure('back')).text,orig[4]);
      }
    }
    if (!record) {
      if (focus) {
        for(const stage of [initial,done,restored,next]) {
          assert.ok(stage.selected && stage.fits && !stage.overflow && !stage.visibleStatus, JSON.stringify(stage));
          assert.ok(stage.next);
        }
        for(const stage of [preview,done,restored]) {
          assert.ok(Math.abs(stage.active-initial.active)<=2 && Math.abs(stage.following-initial.following)<=2);
          assert.ok(stage.fits && !stage.overflow);
        }
        assert.deepEqual(initial.original,['63.7%','尚不足以推断']);
        assert.deepEqual(preview.original,initial.original);
        assert.deepEqual(done.applied,['78.9%']);
        assert.deepEqual(done.original,['尚不足以推断']);
        assert.equal(done.sidebarOpen,false);
        assert.deepEqual(restored.original,initial.original);
        assert.deepEqual(next.original,['低']);
        if (touch) await click('.proof-next');
        else await page.keyboard.press('j');
        assert.equal(await active.textContent(),orig[5]);
        assert.equal(await active.evaluate(el=>document.activeElement===el),true);
        await page.keyboard.press('k');
        assert.equal(await active.textContent(),orig[4]);
      }
      assert.match(done.delta,/已采纳 78.9%.*1 个片段待审/);
      assert.match(restored.delta,/已撤销，恢复 63.7%.*2 个片段待审/);
      assert.match(restored.focus,/unit-span is-active/);
      assert.match(next.focus,/unit-span is-active/);
      for (const stage of [initial,preview,done,restored,next]) assert.ok(Math.abs(stage.bar-stage.active)<=2,JSON.stringify(stage));
      if (!touch) {
        for (const stage of [preview,done,restored]) assert.ok(Math.abs(stage.following-initial.following)<=2);
        await page.keyboard.press('k');
        for(const stage of [initial,preview,done,restored,next])assert.equal(stage.controls,0);
        await click('.partial-adopt-details summary');
        await click(number);
        await click(confirm);
        // Tab returns to the right pane. Both directions must still
        // reach both fragments, without a second set of manuscript buttons.
        const stops=[number,'.part-choice:first-child .part-edit','.fragment-check[data-delta-cat="causal"]'];
        for (const selector of stops) {
          await page.keyboard.press('Tab');
          assert.ok(await page.locator(selector).evaluate(el=>el===document.activeElement),selector);
        }
        for (const selector of stops.slice(0,-1).reverse()) {
          await page.keyboard.press('Shift+Tab');
          assert.ok(await page.locator(selector).evaluate(el=>el===document.activeElement),selector);
        }
        assert.equal(await active.textContent(),done.text);
        await page.keyboard.press('Escape');
        assert.ok(await active.evaluate(el=>el===document.activeElement));
        await page.keyboard.press('Control+z');
        assert.equal(await active.textContent(),orig[2]);
        assert.ok(await active.evaluate(el=>el===document.activeElement));
        await page.keyboard.press('Tab');
        await page.keyboard.press('Space');
        await page.keyboard.press('Enter');
        assert.equal(await active.textContent(),done.text);
        await click('#undo-btn');
        assert.equal(await active.textContent(),orig[2]);
        await page.keyboard.press('j');
        assert.equal(await active.textContent(),orig[4]);
      }
      if (reduced) assert.equal(await page.locator('#paper-margin-active').evaluate(el=>getComputedStyle(el).transitionDuration),'0s');
    }
    assert.deepEqual(errors,[]);
    if(focus)assert.equal(await page.locator('.is-focus-mode').count(),1);
    console.log({touch,reduced,focus,jump:Math.abs(preview.following-done.following),errors});
    await page.close();
    if(record)await page.video().saveAs(join(record,'review.webm'));
  } finally {await browser.close();}
}
try {
  if(record && process.argv[4]==='touch') await run(true,true,true);
  else await run(false,false);
  if(!record){ await run(true,true); await run(true,true,true); }
}finally{rmSync(temp,{recursive:true,force:true});}
