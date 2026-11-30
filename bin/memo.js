#!/usr/bin/env node
"use strict";

const { spawn, execSync } = require("child_process");
const fs = require("fs");
const https = require("https");
const os = require("os");
const path = require("path");

const rootDir = path.resolve(__dirname, "..");
const isWin = process.platform === "win32";
const isMac = process.platform === "darwin";

function getAssetName() {
  if (isWin) return "memo-windows-x64.exe";
  if (isMac) return process.arch === "arm64" ? "memo-macos-arm64" : "memo-macos-x64";
  return "memo-linux-x64";
}

function getInstallPath() {
  if (isWin) {
    return path.join(process.env.LOCALAPPDATA || rootDir, "Memo", "memo.exe");
  }
  return path.join(os.homedir(), ".local", "bin", "memo");
}

const releaseExe = path.join(
  rootDir,
  "target",
  "release",
  isWin ? "memo.exe" : "memo"
);
const installedExe = getInstallPath();
const RELEASE_URL = `https://github.com/onursercanyilmaz/memo/releases/latest/download/${getAssetName()}`;

function findExecutable() {
  if (fs.existsSync(releaseExe)) return releaseExe;
  if (fs.existsSync(installedExe)) return installedExe;
  return null;
}

function downloadFile(url, dest, redirectsLeft = 5) {
  return new Promise((resolve, reject) => {
    https
      .get(url, { headers: { "User-Agent": "memo-clipboard-cli" } }, (res) => {
        if (
          res.statusCode >= 300 &&
          res.statusCode < 400 &&
          res.headers.location &&
          redirectsLeft > 0
        ) {
          res.resume();
          return resolve(
            downloadFile(res.headers.location, dest, redirectsLeft - 1)
          );
        }
        if (res.statusCode !== 200) {
          res.resume();
          return reject(new Error(`HTTP ${res.statusCode}`));
        }
        fs.mkdirSync(path.dirname(dest), { recursive: true });
        const file = fs.createWriteStream(dest);
        res.pipe(file);
        file.on("finish", () => {
          file.close(() => {
            if (!isWin) {
              fs.chmodSync(dest, 0o755);
            }
            resolve();
          });
        });
        file.on("error", (err) => {
          fs.unlink(dest, () => reject(err));
        });
      })
      .on("error", reject);
  });
}

async function main() {
  let exePath = findExecutable();

  if (!exePath && fs.existsSync(path.join(rootDir, "Cargo.toml"))) {
    console.log("[memo] Building release binary with cargo...");
    try {
      execSync("cargo build --release", { cwd: rootDir, stdio: "inherit" });
      exePath = findExecutable();
    } catch {
      // Fall back to downloading from GitHub Releases
    }
  }

  if (!exePath) {
    console.log(`[memo] Downloading ${getAssetName()} from GitHub Releases...`);
    try {
      await downloadFile(RELEASE_URL, installedExe);
      exePath = installedExe;
      console.log(`[memo] Installed to ${installedExe}`);
    } catch (err) {
      console.error(`[memo] Failed to download binary: ${err.message}`);
      console.error(
        "[memo] Download manually from: https://github.com/onursercanyilmaz/memo/releases"
      );
      process.exit(1);
    }
  }

  const child = spawn(exePath, process.argv.slice(2), {
    detached: true,
    stdio: "ignore",
  });
  child.unref();
}

main();
