// Turns a checkout of rustyfiles (MIT, github.com/gelenmedya/rustyfiles) into the tree MoonFiles
// grows on: its names, its files, its ids in Windows, its translations. Everything it does is
// mechanical, so a new version of rustyfiles comes in without conflicts over names:
//
//   git fetch upstream
//   git worktree add ../moonfiles-upstream renamed        the branch that holds only renamed upstream
//   cd ../moonfiles-upstream
//   git merge -s ours --no-commit upstream/main && git read-tree -um upstream/main
//   node <moonfiles>/scripts/rebrand.mjs . && git add -A && git commit
//   cd ../moonfiles && git merge renamed
//
// What it never touches: LICENSE (the copyright stays Özer Güzel's) and addresses of upstream.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';

const ROOT = resolve(process.argv[2] ?? '.');
const at = p => join(ROOT, p);
const git = (...a) => execFileSync('git', ['-C', ROOT, ...a], { encoding: 'utf8', maxBuffer: 1 << 28 });

/* ---- what a Windows file manager in a family of apps does not carry along ---- */
const DROP = [
  'macos', 'crates/rf-mac', 'crates/rf-launcher', 'packaging', 'docs/forum', 'docs/readme', 'docs/themes', 'themes/zed',
  'addons.json', 'CONTRIBUTING.md', 'SECURITY.md', 'PRIVACY.md', 'AGENTS.md', 'CLAUDE.md',
  '.github/FUNDING.yml', '.github/CODEOWNERS', '.github/ISSUE_TEMPLATE', '.github/pull_request_template.md', '.github/workflows',
  'tools/make_icon.py', 'tools/make_wordmark.py', 'tools/splash', 'tools/hybrid-bench.ps1', 'scripts/install.ps1', 'scripts/msix-pack.ps1', 'scripts/vpk-sign.ps1', 'scripts/zed_themes.py',
  'README.md', 'README.tr.md', ...['de', 'es', 'fr', 'gu', 'hi', 'ja', 'ml', 'pt-BR', 'ru', 'zh-CN', 'zh-TW'].map(l => `README.${l}.md`),
];
for (const d of DROP) rmSync(at(d), { recursive: true, force: true });

/* ---- names ---- */
/** [as it was, shown, as part of a path or a name in code] */
const NAMES = [
  ['rustyfiles', 'MoonFiles', 'moonfiles'],
  ['inalterm', 'MoonTerm', 'moonterm'],
];
const PLAIN = [
  ['RUSTYFILES', 'MOONFILES'], ['RustyFiles', 'MoonFiles'], ['Rustyfiles', 'Moonfiles'],
  ['DirectLook', 'Peek'], ['directlook', 'peek'], ['DIRECTLOOK', 'PEEK'],
  ['HyperGlass', 'MoonGlass'], ['hyperglass', 'moonglass'],
  ['HyperDownload', 'MoonGet'], ['Hyperdownload', 'Moonget'], ['hyperdownload', 'moonget'], ['HYPERDOWNLOAD', 'MOONGET'],
  ['HyperTask', 'MoonTask'], ['Hypertask', 'Moontask'], ['hypertask', 'moontask'], ['HYPERTASK', 'MOONTASK'],
  ['Inalterm', 'Moonterm'], ['INALTERM', 'MOONTERM'],
  ['Gelen Medya', 'FoolMoon'],
];
/** Ids Windows or another program keeps for the app, so that both can be on one PC. */
const IDS = [
  ['velopack.rustyfiles', 'FoolMoon.MoonFiles'],
  ['com.rustyfiles', 'app.foolmoon'],
];
// upstream's own places on the web, kept as they are: they are credits and links, not names of ours
const KEEP = /(?:github\.com|githubusercontent\.com|api\.github\.com\/repos)\/gelenmedya\/[\w.-]+|gelenmedya\/[\w.-]+|(?:[\w-]+\.)*rustyfiles\.com(?:\/[\w./-]*)?|discord\.gg\/rustyfiles/gi;

function words(s) {
  for (const [a, b] of IDS) s = s.replaceAll(a, b);
  for (const [a, shown, code] of NAMES) {
    s = s.replace(new RegExp(a, 'g'), (m, i) => {
      const before = s[i - 1] ?? ' ', after = s.slice(i + m.length, i + m.length + 2);
      if (/[\w\\/.$%:{-]/.test(before) && !(before === ':' && s[i - 2] !== ':')) return code;
      if (/^[\w\\/-]/.test(after) || /^\.[a-z]/.test(after) || /^:[:a-z]/.test(after)) return code;
      // "rustyfiles" alone between quotes: compared with something in small letters, or shown
      if (before === '"' && after[0] === '"' && /(?:contains|starts_with|ends_with|strip_prefix|strip_suffix|find)\($|==\s*$/.test(s.slice(Math.max(0, i - 24), i - 1))) return code;
      return shown;
    });
  }
  for (const [a, b] of PLAIN) s = s.replaceAll(a, b);
  return s;
}
export function rename(s, code) {
  const kept = [];
  s = s.replace(KEEP, m => `\u0001${kept.push(m) - 1}\u0002`);
  s = words(s);
  // what Cargo, the linker and Windows know a program by is written small
  if (code) s = s.replace(/(name = "|link-arg-bin=|\.rc", "|InternalName", ")MoonFiles/g, "$1moonfiles");
  return s.replace(/\u0001(\d+)\u0002/g, (_, n) => kept[n]);
}

const files = git('ls-files').split('\n').filter(f => f && existsSync(at(f)));
const text = /\.(rs|toml|rc|ps1|py|md|json|svg|html|hlsl|wgsl|manifest|xml|txt)$/i;
const skip = /^(vendor\/|LICENSE|Cargo\.lock|scripts\/rebrand\.mjs|crates\/rf-app\/locales\/|.*OFL\.txt$|themes\/[^/]+\/LICENSE)/;
let changed = 0;
for (const f of files) {
  if (!text.test(f) || skip.test(f)) continue;
  const old = readFileSync(at(f), 'utf8');
  if (old.includes('�') && !/\.rs$/.test(f)) continue;
  const now = rename(old, /(Cargo\.toml|build\.rs|\.rc)$/.test(f));
  if (now !== old) { writeFileSync(at(f), now); changed++; }
}

/* ---- translations: a text is found by the FNV-1a of its Turkish source, so a new source is a new id ---- */
const fnv = s => { let h = 0x811c9dc5; for (const b of Buffer.from(s, 'utf8')) h = Math.imul(h ^ b, 0x01000193) >>> 0; return h.toString(16).padStart(8, '0'); };
const src = at('crates/rf-app/locales/_source.json');
const list = JSON.parse(readFileSync(src, 'utf8')), moved = new Map();
for (const e of list) {
  if (fnv(e.key) !== e.id) throw new Error(`the id of "${e.key}" is not its FNV-1a: ${e.id}`);
  const key = rename(e.key), id = fnv(key);
  if (id !== e.id) moved.set(e.id, id);
  Object.assign(e, { id, key, tr: rename(e.tr), en: rename(e.en) });
}
const indent = raw => raw.match(/^[[{]\r?\n( +)/)?.[1].length ?? 1;
const keepForm = (p, v) => { const raw = readFileSync(p, 'utf8'); writeFileSync(p, JSON.stringify(v, null, indent(raw)) + (raw.endsWith('\n') ? '\n' : '')); };
keepForm(src, list);
for (const f of files.filter(f => /^crates\/rf-app\/locales\/(?!_)[^/]+\.json$/.test(f))) {
  const was = JSON.parse(readFileSync(at(f), 'utf8')), now = {};
  for (const [id, t] of Object.entries(was)) now[moved.get(id) ?? id] = typeof t === 'string' ? rename(t) : t;
  keepForm(at(f), now);
}

/* ---- files ---- */
for (const f of files) {
  const to = f.split('/').map(p => p.replace(/rustyfiles/g, 'moonfiles').replace(/directlook/g, 'peek').replace(/hyperdownload/g, 'moonget').replace(/hypertask/g, 'moontask').replace(/inalterm/g, 'moonterm')).join('/');
  if (to !== f && existsSync(at(f)) && !skip.test(f)) { renameSync(at(f), join(dirname(at(f)), to.split('/').pop())); }
}

console.log(`${changed} files speak of MoonFiles, ${moved.size} texts have a new id, ${DROP.length} places dropped`);
