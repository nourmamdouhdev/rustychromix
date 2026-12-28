// node licenses.mjs <output> [extra "Title=path" ...]: collects the licenses of everything in the program.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const [output, ...extra] = process.argv.slice(2);
const cargo = (...args) => execFileSync('cargo', args, { encoding: 'utf8', maxBuffer: 1 << 28 });
const target = 'x86_64-pc-windows-gnu';
const used = new Set(cargo('tree', '--edges', 'normal', '--target', target, '--prefix', 'none', '--format', '{p}')
  .split(/\r?\n/).map(line => line.split(' ').slice(0, 2).join(' ')).filter(Boolean));
const packages = JSON.parse(cargo('metadata', '--format-version', '1', '--filter-platform', target)).packages
  .filter(p => p.source && used.has(`${p.name} v${p.version}`));

const texts = new Map();
const add = (text, name) => { const key = text.replace(/\r/g, '').trim(); texts.set(key, [...(texts.get(key) || []), name]); };
const missing = [];
function plain(file) {
  const text = fs.readFileSync(file, 'utf8');
  if (!file.endsWith('.html')) return text;
  return text.replace(/<style[\s\S]*?<\/style>/g, '').replace(/<[^>]+>/g, '').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, '&').replace(/\n\s*\n\s*\n+/g, '\n\n');
}
for (const p of packages) {
  const dir = path.dirname(p.manifest_path);
  const files = fs.readdirSync(dir).filter(f => /^(licen[sc]e|copying|copyright|notice|unlicense)/i.test(f) && fs.statSync(path.join(dir, f)).isFile());
  const name = `${p.name} ${p.version} (${p.license}) ${p.repository || ''}`.trim();
  if (!files.length) missing.push(name);
  for (const f of files) add(fs.readFileSync(path.join(dir, f), 'utf8'), name);
}
for (const item of extra) { const at = item.indexOf('='); add(plain(item.slice(at + 1)), item.slice(0, at)); }

const line = '='.repeat(78);
let text = `Rustychromix contains the following third-party software.\n
The source code of adblock (MPL-2.0) is available at https://github.com/brave/adblock-rust
and https://crates.io/crates/adblock. It is used unmodified.\n`;
if (missing.length) text += `\nThese packages name their license but ship no license file; the standard text of that license applies:\n${missing.map(m => '  ' + m).join('\n')}\n`;
for (const [body, names] of texts) text += `\n${line}\n${names.join('\n')}\n${line}\n\n${body}\n`;
fs.writeFileSync(output, text.replace(/\n/g, '\r\n'));
console.log(`${packages.length} packages, ${missing.length} without a license file, ${Math.round(text.length / 1024)} KB`);
