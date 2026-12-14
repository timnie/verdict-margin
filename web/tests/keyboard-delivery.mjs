// Offline user task. The file picker is supplied by the harness. From there
// the only navigation and control inputs are real Tab, Space and Enter keys.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync,rmSync } from 'node:fs';
import { join,resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { pathToFileURL } from 'node:url';
import { makeDocx } from './docx.mjs';

const {chromium}=(await import(pathToFileURL(process.env.PLAYWRIGHT_CORE))).default;
const tmp=mkdtempSync(join(tmpdir(),'vm-keys-'));
const text='结合各站点经核实的完整数据，'.repeat(14)+'响应率为63.7%，尚不足以推断因果关系。';
const revised=text.replace('63.7%','78.9%').replace('尚不足以推断','足以证明');
const expected=text.replace('63.7%','78.9%');
const src=join(tmp,'source.docx'),rev=join(tmp,'edited.docx');
makeDocx(src,text);
makeDocx(rev,revised);
async function task(root, shortcut=false) {
  const browser=await chromium.launch({executablePath:process.env.CHROME_BIN,args:['--single-process','--disable-gpu']});
  const errors=[];
  try {
    const page=await browser.newPage({locale:'zh-CN',offline:true,viewport:{width:1280,height:844}});
    page.setDefaultTimeout(5000);
    page.on('pageerror',e=>errors.push(e.message));
    page.on('console',m=>{if(m.type()==='error')errors.push(m.text());});
    await page.goto(pathToFileURL(resolve(root,'web/dist/verdict-margin-offline.html')).href);
    await page.waitForSelector('#main-content:not([aria-busy])',{state:'attached'});
    const keys=page.keyboard;
    let tabs=0;
    const go=async (target,key='Enter')=>{
      await page.locator(target).waitFor({state:'visible'});
      for (let i=0;i<80;i++) {
        if(await page.evaluate(sel=>document.activeElement.matches(sel),target)){
          await keys.press(key);
          return;
        }
        tabs++;
        await keys.press('Tab');
      }
      throw Error('Unreachable from keyboard: '+target);
    };
    const start=performance.now();
    await page.setInputFiles('#orig-file',src);
    await page.setInputFiles('#rev-file',rev);
    await go('#run-audit-btn:enabled');
    const active=page.locator('.unit-span.is-active');
    assert.equal(await active.textContent(),text);
    const select=async ()=>{
      await go('.unit-span.is-active');
      await go('.fragment-check[data-delta-cat="number"]','Space');
      assert.ok((await page.locator('.partial-excerpt mark').first().textContent()).includes('78.9'));
      await go('.partial-confirm-btn');
      assert.equal(await active.textContent(),expected);
      await page.waitForFunction(()=>document.activeElement.matches('.unit-span.is-active'));
    };
    await select();
    await keys.press('Control+z');
    assert.equal(await active.textContent(),text);
    await select();
    const beforeExport=tabs;
    if (shortcut) {
      await keys.press('Control+Enter');
      assert.equal(await page.evaluate(()=>document.activeElement.id),'export-btn');
      assert.equal(await page.locator('#export-dialog').evaluate(el=>el.open),false);
    }
    await go('#export-btn');
    const tabsToExport=tabs-beforeExport;
    const download=page.waitForEvent('download');
    await go('#dl-clean-docx');
    const path=await (await download).path();
    const ms=performance.now()-start;
    const actual=execFileSync('python3',['-c',`
import sys,zipfile,xml.etree.ElementTree as ET
with zipfile.ZipFile(sys.argv[1]) as f:
 root=ET.fromstring(f.read('word/document.xml'))
 print(''.join(x.text or '' for x in root.findall('.//{*}t')),end='')
`,path],{encoding:'utf8'});
    assert.equal(actual,expected);
    await go('#more-exports-details > summary');
    await go('#next-round-btn');
    await page.waitForFunction(()=>document.querySelector('#intake-dialog').open);
    assert.equal(await page.inputValue('#orig-text'),actual);
    assert.deepEqual(errors,[]);
    return {chars:[...text].length,tabs,tabsToExport,ms,errors};
  } finally {await browser.close();}
}
try {
  if(process.argv[2]) console.log('before',await task(process.argv[2]));
  const root=resolve(import.meta.dirname,'../..');
  const normal=await task(root);
  console.log('after',normal);
  assert.ok(normal.tabs<=41);
  assert.ok(normal.tabsToExport<=29);
  const shortcut=await task(root,true);
  console.log('shortcut',shortcut);
  assert.equal(shortcut.tabsToExport,0);
  assert.ok(shortcut.tabs<=12);
} finally {rmSync(tmp,{recursive:true,force:true});}
