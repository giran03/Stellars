#!/usr/bin/env node
// Refreshes src-tauri/data/game_exes.txt from Discord's public detectable games API.
// Preserves all existing entries and filters out generic names, runtimes, launchers, and anti-cheat stubs.

import fs from "node:fs";
import path from "node:path";

const API_URL = "https://discord.com/api/v10/applications/detectable";
const LIST_PATH = path.resolve(import.meta.dirname, "../src-tauri/data/game_exes.txt");

const EXCLUDED_EXACT = new Set([
  "autorun.exe",
  "build.exe",
  "castle.exe",
  "chrome.exe",
  "client.exe",
  "discord.exe",
  "dosbox.exe",
  "engine.exe",
  "fate.exe",
  "fm.exe",
  "game.exe",
  "java.exe",
  "javaw.exe",
  "launcher.exe",
  "leagueclientux.exe",
  "main.exe",
  "metro.exe",
  "nw.exe",
  "pcm64.exe",
  "run.exe",
  "setup.exe",
  "start.exe",
  "udk.exe",
  "vlc.exe",
]);

const EXCLUDED_PATTERNS = [
  /^[<>]/,
  /anticheat/i,
  /_eac(_eos)?\.exe$/i,
  /bootstrapper\.exe$/i,
  /launcher\.exe$/i,
  /unins\d*\.exe$/i,
  /setup\.exe$/i,
  /crashreport/i,
  /helper\.exe$/i,
  /-release\.exe$/i,
];

function normalizeExe(rawName) {
  if (!rawName || typeof rawName !== "string") return null;
  const leaf = rawName.replaceAll("\\", "/").split("/").pop().trim().toLowerCase();
  if (!leaf.endsWith(".exe") || leaf.length <= 4) return null;
  if (EXCLUDED_EXACT.has(leaf)) return null;
  if (EXCLUDED_PATTERNS.some((re) => re.test(leaf))) return null;
  return leaf;
}

const rawExisting = fs.readFileSync(LIST_PATH, "utf8");
const eol = rawExisting.includes("\r\n") ? "\r\n" : "\n";
const existing = new Set(
  rawExisting
    .split(/\r?\n/)
    .map((line) => line.trim().toLowerCase())
    .filter(Boolean)
);

const res = await fetch(API_URL, { signal: AbortSignal.timeout(30_000) });
if (!res.ok) {
  throw new Error(`Discord API returned ${res.status} ${res.statusText}`);
}
const apps = await res.json();
if (!Array.isArray(apps)) {
  throw new Error("Unexpected Discord API payload (expected array)");
}

const added = [];
for (const app of apps) {
  if (!Array.isArray(app.executables)) continue;
  for (const exe of app.executables) {
    if (exe?.os !== "win32") continue;
    const leaf = normalizeExe(exe.name);
    if (leaf && !existing.has(leaf)) {
      existing.add(leaf);
      added.push(leaf);
    }
  }
}

added.sort();
console.log(`Discord apps: ${apps.length}, added: ${added.length}, total: ${existing.size}`);
if (added.length === 0) {
  process.exit(0);
}

console.log("New entries:");
for (const name of added) console.log(`  + ${name}`);

const sorted = Array.from(existing).sort();
fs.writeFileSync(LIST_PATH, `${sorted.join(eol)}${eol}`, "utf8");
