// Runs inside a page with an open manuscript containing a review candidate.
export async function verifyClipboard() {
  const byId = id => document.getElementById(id);
  const check = (ok, why) => { if (!ok) throw new Error(why); };
  const mock = value => Object.defineProperty(navigator, 'clipboard', {configurable:true,value});
  const tick = () => new Promise(resolve => setTimeout(resolve, 40));
  let reads = 0;
  const readText = async () => { reads++; return ''; };
  const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
  const progress = byId('progress-stat').textContent;
  let contract;
  try {
    for (const [open,id] of [['rulebook-btn','rb-contract-btn'],['export-btn','export-contract-btn'],['sniper-btn','sniper-copy-btn']]) {
      byId(open).click();
      const btn = byId(id), dlg = btn.closest('dialog');
      check(dlg.open,id+' dialog');
      const details = btn.closest('details');
      if (details) details.open = true;
      const label = btn.textContent;
      let payload;
      for (const mode of ['missing','throw','reject']) {
        mock(mode==='missing' ? undefined : {readText,writeText(text) {
          payload = text;
          if (mode==='throw') throw new Error('blocked');
          return Promise.reject(new DOMException('denied','NotAllowedError'));
        }});
        btn.click();
        await tick();
        window.dispatchEvent(new Event('focus'));
        await tick();
        const field = dlg.querySelector('.copy-fallback textarea');
        check(btn.textContent===label && !btn.disabled && !btn.classList.contains('is-copied'),id+' false success');
        check(field?.readOnly && field.value && field.selectionStart===0 && field.selectionEnd===field.value.length,id+' selection');
        check(!payload || field.value===payload,id+' truncated');
        const rect = field.getBoundingClientRect();
        check(rect.width>0 && rect.left>=0 && rect.right<=innerWidth && dlg.scrollWidth<=dlg.clientWidth+1,id+' clipped '+JSON.stringify(rect));
        check(reads===0 && progress===byId('progress-stat').textContent,id+' advanced');
      }
      if (id==='sniper-copy-btn') check(payload===byId('sniper-preview-body').textContent,'preview mismatch');
      else { contract ??= payload; check(contract===payload,'contract mismatch'); }
      let resolveWrite, copied;
      mock({readText,writeText(text) { copied=text; return new Promise(r=>{ resolveWrite=r; }); }});
      btn.click();
      window.dispatchEvent(new Event('focus'));
      check(reads===0 && btn.textContent===label && btn.disabled,id+' premature success');
      resolveWrite();
      await tick();
      check(copied===payload && btn.classList.contains('is-copied') && !dlg.querySelector('.copy-fallback'),id+' retry');
      window.dispatchEvent(new Event('focus'));
      await tick();
      check(reads===(id==='sniper-copy-btn'?1:0),id+' waiting state');
      mock({readText,writeText: async () => { throw new Error('denied again'); }});
      btn.click();
      await tick();
      const prior = reads;
      window.dispatchEvent(new Event('focus'));
      await tick();
      check(prior===reads && btn.textContent===label,id+' previous success leaked');
      mock({readText,writeText: () => new Promise(r=>{ resolveWrite=r; })});
      btn.click();
      dlg.close();
      await tick();
      byId(open).click();
      resolveWrite();
      await tick();
      check(!btn.disabled && btn.textContent===label && !dlg.querySelector('.copy-fallback'),id+' stale completion');
      dlg.close();
      await tick();
    }
  } finally {
    if (original) Object.defineProperty(navigator,'clipboard',original);
    else delete navigator.clipboard;
  }
}
