// The WebAssembly decoder against the conformance files: timelines, captions, entries, draw lists, next change,
// and rejection of invalid files. (Pixels are not checked here: browsers draw with their own scaling.)
//   node bindings/js/build.js && node bindings/js/conformance.js
const fs = require('fs'), path = require('path');
const STLR = require('./dist/stlr.js');
const root = path.join(__dirname, '..', '..', 'conformance', 'files');

// first difference between two JSON values; numbers within 1e-9 are equal
function diff(a, b, at = '') {
  if (typeof a === 'number' && typeof b === 'number') return Math.abs(a - b) <= 1e-9 ? null : `${at}: ${a} vs ${b}`;
  if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) return `${at}: length ${a.length} vs ${b.length}`;
    for (let i = 0; i < a.length; i++) { const d = diff(a[i], b[i], `${at}[${i}]`); if (d) return d; }
    return null;
  }
  if (a && b && typeof a === 'object' && typeof b === 'object') {
    const ka = Object.keys(a).sort(), kb = Object.keys(b).sort();
    if (ka.join() !== kb.join()) return `${at}: keys ${ka} vs ${kb}`;
    for (const k of ka) { const d = diff(a[k], b[k], `${at}.${k}`); if (d) return d; }
    return null;
  }
  return a === b ? null : `${at}: ${JSON.stringify(a)} vs ${JSON.stringify(b)}`;
}

(async () => {
  let failed = 0, checks = 0;
  const check = (name, d) => { checks++; if (d) { failed++; console.log(`FAIL ${name}: ${d}`); } };
  // a failed load is not cached: the next call can still load the module
  const bad = await STLR.load(new Uint8Array([0, 1, 2, 3])).then(() => 'bad bytes loaded', () => null);
  check('load retry', bad || (await STLR.load().then(() => null, (e) => `retry failed: ${e.message}`)));
  const valid = path.join(root, 'valid');
  for (const f of fs.readdirSync(valid).filter((f) => f.endsWith('.json')).sort()) {
    const name = f.slice(0, -5), want = JSON.parse(fs.readFileSync(path.join(valid, f), 'utf8'));
    let d;
    try { d = await STLR.Decoder.open(fs.readFileSync(path.join(valid, name + '.stlr'))); }
    catch (e) { check(name, 'does not open: ' + e.message); continue; }
    check(name + ' timeline', diff(d.timeline, want.timeline));
    check(name + ' captions', diff(d.captions, want.captions));
    check(name + ' entries', diff(d.entries.map((e) => [e.id, e.kind, e.len]), want.entries.map((e) => [e.id, e.kind.trim(), e.length])));
    check(name + ' version', diff([d.version, d.tier], [want.version, want.tier]));
    for (const fr of want.frames) {
      check(`${name} frame at ${fr.t}`, diff(d.frame(fr.t), fr.frame));
      check(`${name} next change after ${fr.t}`, diff(d.nextChange(fr.t), fr.next_change));
    }
    for (const e of d.entries.filter((e) => e.id !== 0)) check(`${name} entry ${e.id}`, d.entry(e.id).length === e.len ? null : 'wrong length');
    d.close();
  }
  for (const c of JSON.parse(fs.readFileSync(path.join(root, 'invalid.json'), 'utf8')).filter((c) => c.stage === 'open')) {
    let opened = false;
    try { (await STLR.Decoder.open(fs.readFileSync(path.join(root, c.file)))).close(); opened = true; } catch (e) { /* rejected */ }
    check(c.file, opened ? 'opened, but must be rejected: ' + c.why : null);
  }
  console.log(`${failed ? failed + ' FAILED' : 'OK'}: ${checks} checks of the WebAssembly decoder against conformance/files`);
  process.exitCode = failed ? 1 : 0;
})();
