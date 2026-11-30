#!/usr/bin/env node
"use strict";

const { spawn, execSync } = require("child_process");
const fs = require("fs");
const path = require("path");

const rootDir = path.resolve(__dirname, "..");
const releaseExe = path.join(rootDir, "target", "release", "memo.exe");
const installedExe = path.join(
  process.env.LOCALAPPDATA || "",
  "Memo",
  "memo.exe"
);

function findExecutable() {
  if (fs.existsSync(releaseExe)) return releaseExe;
  if (fs.existsSync(installedExe)) return installedExe;
  return null;
}

let exePath = findExecutable();

if (!exePath) {
  console.log("[memo] Release binary not found. Building with cargo...");
  try {
    execSync("cargo build --release", { cwd: rootDir, stdio: "inherit" });
    exePath = findExecutable();
  } catch (err) {
    console.error("[memo] Failed to build memo.exe. Ensure Rust is installed.");
    process.exit(1);
  }
}

const child = spawn(exePath, process.argv.slice(2), {
  detached: true,
  stdio: "ignore",
});
child.unref();
