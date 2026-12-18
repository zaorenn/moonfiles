// Builds the bridge core (crates/rf-nearby-mobile → libmoonbridge.so) for the phone and puts it where Gradle packs it.
// Needs the Android NDK (SDK Manager > NDK) and the Rust targets: rustup target add aarch64-linux-android x86_64-linux-android
// Run: node android/build-core.mjs [--emulator-only]
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, "..");
const sdk = process.env.ANDROID_HOME || process.env.ANDROID_SDK_ROOT || join(process.env.LOCALAPPDATA || "", "Android", "Sdk");
const ndkRoot = process.env.NDK_HOME || (() => {
  const d = join(sdk, "ndk");
  if (!existsSync(d)) return null;
  const v = readdirSync(d).sort((a, b) => a.localeCompare(b, undefined, { numeric: true })).pop();
  return v ? join(d, v) : null;
})();
if (!ndkRoot) {
  console.error("No Android NDK: install it in Android Studio's SDK Manager (SDK Tools > NDK), or set NDK_HOME.");
  process.exit(1);
}
const host = process.platform === "win32" ? "windows-x86_64" : process.platform === "darwin" ? "darwin-x86_64" : "linux-x86_64";
const bin = join(ndkRoot, "toolchains", "llvm", "prebuilt", host, "bin");
const api = 26;
const ext = process.platform === "win32" ? ".cmd" : "";
const all = [
  { target: "aarch64-linux-android", abi: "arm64-v8a", clang: "aarch64-linux-android" },
  { target: "x86_64-linux-android", abi: "x86_64", clang: "x86_64-linux-android" },
];
const targets = process.argv.includes("--emulator-only") ? all.filter((t) => t.abi === "x86_64") : all;
const targetDir = process.env.CARGO_TARGET_DIR || join(repo, "target");

for (const t of targets) {
  const cc = join(bin, `${t.clang}${api}-clang${ext}`);
  const up = t.target.toUpperCase().replace(/-/g, "_");
  const env = {
    ...process.env,
    [`CC_${t.target.replace(/-/g, "_")}`]: cc,
    [`AR_${t.target.replace(/-/g, "_")}`]: join(bin, `llvm-ar${process.platform === "win32" ? ".exe" : ""}`),
    [`CARGO_TARGET_${up}_LINKER`]: cc,
  };
  console.log(`building ${t.target}…`);
  execFileSync("cargo", ["build", "--release", "-p", "rf-nearby-mobile", "--target", t.target], { cwd: repo, env, stdio: "inherit" });
  const out = join(here, "app", "src", "main", "jniLibs", t.abi);
  mkdirSync(out, { recursive: true });
  copyFileSync(join(targetDir, t.target, "release", "libmoonbridge.so"), join(out, "libmoonbridge.so"));
  console.log(`  → ${join(out, "libmoonbridge.so")}`);
}
