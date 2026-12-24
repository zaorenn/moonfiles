// Gathers what the installer puts on a PC:  node scripts/payload.mjs <folder with the built programs> <out folder>
import { copyFileSync, existsSync, mkdirSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';

const [from, out] = process.argv.slice(2);
if (!from || !out) { console.error('usage: node scripts/payload.mjs <built> <out>'); process.exit(2); }
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
for (const f of ['moonfiles.exe', 'peek.exe', 'moonfiles_core.dll', 'moonfiles_dialog.dll', 'moonfiles-shellguard.exe', 'moonfiles-elevated.exe']) {
  if (!existsSync(join(from, f))) { console.error(`${f} is not in ${from}: cargo build --release --workspace`); process.exit(1); }
  copyFileSync(join(from, f), join(out, f));
}
copyFileSync('LICENSE', join(out, 'LICENSE.txt'));
copyFileSync('NOTICE', join(out, 'NOTICE.txt'));
execFileSync(process.execPath, ['crates/foolmoon-core/kit/notices.mjs', 'rf-body,rf-door,rf-dialog,rf-shellguard,rf-elevate', join(out, 'THIRD-PARTY-NOTICES.txt'), '--own', 'docs/notices.txt', '--allow', 'MPL-2.0'], { stdio: 'inherit' });
