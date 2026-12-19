import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

export function makeDocx(dest, bodyText, footnoteText = null, styledParagraph = -1) {
  const dir = mkdtempSync(join(tmpdir(), 'vm-docx-'));
  try {
    const ct = `<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>${footnoteText ? '<Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/>' : ''}</Types>`;
    const rels = `<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>`;
    const paragraphs = (Array.isArray(bodyText) ? bodyText : [bodyText]).map((text, index) =>
      `<w:p><w:r>${index === styledParagraph ? '<w:rPr><w:i/></w:rPr>' : ''}<w:t>${text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;')}</w:t></w:r></w:p>`).join('');
    const doc = `<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${paragraphs}</w:body></w:document>`;
    execFileSync('mkdir', ['-p', join(dir, '_rels'), join(dir, 'word')]);
    writeFileSync(join(dir, '[Content_Types].xml'), ct);
    writeFileSync(join(dir, '_rels', '.rels'), rels);
    writeFileSync(join(dir, 'word', 'document.xml'), doc);
    if (footnoteText) {
      const fn = `<?xml version="1.0" encoding="UTF-8"?><w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:footnote w:id="1"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t>${footnoteText}</w:t></w:r></w:p></w:footnote></w:footnotes>`;
      writeFileSync(join(dir, 'word', 'footnotes.xml'), fn);
    }
    execFileSync('zip', ['-q', '-r', dest, '.'], { cwd: dir });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

