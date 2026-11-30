#!/usr/bin/env node
"use strict";

const { spawn, execSync } = require("child_process");
const fs = require("fs");
const https = require("https");
const os = require("os");
const path = require("path");

const rootDir = path.resolve(__dirname, "..");
const pkg = JSON.parse(
  fs.readFileSync(path.join(rootDir, "package.json"), "utf8")
);
const VERSION = pkg.version || "0.2.2";
const isWin = process.platform === "win32";
const isMac = process.platform === "darwin";

function getAssetName() {
  if (isWin) return "memo-windows-x64.exe";
  if (isMac) {
    return process.arch === "arm64" ? "memo-macos-arm64" : "memo-macos-x64";
  }
  return "memo-linux-x64";
}

function getDataDir() {
  if (isWin) {
    return path.join(process.env.APPDATA || os.homedir(), "memo");
  }
  if (isMac) {
    return path.join(os.homedir(), "Library", "Application Support", "memo");
  }
  return path.join(
    process.env.XDG_DATA_HOME || path.join(os.homedir(), ".local", "share"),
    "memo"
  );
}

function getCacheExePath() {
  const asset = getAssetName();
  if (isWin) {
    const base = process.env.LOCALAPPDATA || path.join(os.homedir(), ".memo");
    return path.join(base, "Memo", "bin", `v${VERSION}`, asset);
  }
  return path.join(os.homedir(), ".memo", "bin", `v${VERSION}`, asset);
}

const prebuiltExe = path.join(rootDir, "prebuilds", getAssetName());
const cargoReleaseExe = path.join(
  rootDir,
  "target",
  "release",
  isWin ? "memo.exe" : "memo"
);
const cachedExe = getCacheExePath();

function ensureExecutableMode(filePath) {
  if (!isWin) {
    try {
      fs.chmodSync(filePath, 0o755);
    } catch {
      // ignore on read-only mounts
    }
  }
}

function resolveBinary() {
  if (fs.existsSync(prebuiltExe)) {
    ensureExecutableMode(prebuiltExe);
    return { path: prebuiltExe, source: "bundled npm prebuild" };
  }
  if (fs.existsSync(cargoReleaseExe)) {
    ensureExecutableMode(cargoReleaseExe);
    return { path: cargoReleaseExe, source: "local cargo release" };
  }
  if (fs.existsSync(cachedExe)) {
    ensureExecutableMode(cachedExe);
    return { path: cachedExe, source: "cached release binary" };
  }
  return null;
}

// Process names Memo can run under (cargo build, npm prebuild, or .app bundle)
const UNIX_NAMES = new Set(["memo", "memo-macos-arm64", "memo-macos-x64", "memo-linux-x64"]);
const WIN_NAMES = ["memo.exe", "memo-windows-x64.exe"];

function getRunningPids() {
  try {
    if (isWin) {
      const out = execSync("tasklist /FO CSV /NH", {
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
      });
      const pids = [];
      for (const line of out.split(/\r?\n/)) {
        const cols = line.split('","').map((c) => c.replace(/"/g, ""));
        if (cols.length > 1 && WIN_NAMES.includes(cols[0].toLowerCase())) {
          pids.push(parseInt(cols[1], 10));
        }
      }
      return pids;
    }
    const out = execSync("ps -axo pid=,comm=", {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    });
    const pids = [];
    for (const line of out.split("\n")) {
      const m = line.trim().match(/^(\d+)\s+(.+)$/);
      if (m && UNIX_NAMES.has(path.basename(m[2])) && parseInt(m[1], 10) !== process.pid) {
        pids.push(parseInt(m[1], 10));
      }
    }
    return pids;
  } catch {
    return [];
  }
}

function getRunningPid() {
  const pids = getRunningPids();
  return pids.length ? pids[0] : null;
}

function stopRunningInstance() {
  const pids = getRunningPids();
  for (const pid of pids) {
    try {
      process.kill(pid);
    } catch {
      // already exited
    }
  }
  return pids.length > 0;
}

function downloadFile(url, dest, redirectsLeft = 5) {
  return new Promise((resolve, reject) => {
    https
      .get(
        url,
        { headers: { "User-Agent": `memo-clipboard/${VERSION}` } },
        (res) => {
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
          const tmpDest = `${dest}.tmp-${process.pid}`;
          const file = fs.createWriteStream(tmpDest);
          res.pipe(file);
          file.on("finish", () => {
            file.close(() => {
              try {
                if (!isWin) fs.chmodSync(tmpDest, 0o755);
                fs.renameSync(tmpDest, dest);
                resolve();
              } catch (e) {
                reject(e);
              }
            });
          });
          file.on("error", (err) => {
            fs.unlink(tmpDest, () => reject(err));
          });
        }
      )
      .on("error", reject);
  });
}

function checkNpmUpdate() {
  return new Promise((resolve) => {
    try {
      const req = https.get(
        "https://registry.npmjs.org/memo-clipboard/latest",
        { timeout: 1800 },
        (res) => {
          if (res.statusCode !== 200) {
            res.resume();
            return resolve();
          }
          let raw = "";
          res.on("data", (c) => (raw += c));
          res.on("end", () => {
            try {
              const latest = JSON.parse(raw)?.version;
              if (latest && latest !== "0.0.0-stage" && latest !== VERSION) {
                const a = latest.split(".").map((n) => parseInt(n, 10) || 0);
                const b = VERSION.split(".").map((n) => parseInt(n, 10) || 0);
                const newer =
                  a[0] > b[0] ||
                  (a[0] === b[0] && a[1] > b[1]) ||
                  (a[0] === b[0] && a[1] === b[1] && a[2] > b[2]);
                if (newer) {
                  console.log(
                    `> Update available: ${VERSION} -> ${latest} (run: npm i -g memo-clipboard@latest)`
                  );
                }
              }
            } catch {
              // ignore parse errors
            }
            resolve();
          });
        }
      );
      req.on("error", () => resolve());
      req.on("timeout", () => {
        req.destroy();
        resolve();
      });
    } catch {
      resolve();
    }
  });
}

function printHelp() {
  console.log(`
Memo v${VERSION} — Ultra-lightweight native Rust clipboard manager

Usage:
  memo [options]
  npx memo-clipboard [options]

Options:
  -f, --foreground   Run attached to the current terminal (shows live logs)
      --restart      Restart Memo if an instance is already running
      --stop         Stop the running Memo background instance
      --status       Show process status, binary source, and database path
      --doctor       Run environment & platform capability diagnostics
      --reinstall    Download a fresh native binary from GitHub Releases
  -v, --version      Print version and target platform
  -h, --help         Show this help message
`);
}

function runDoctor() {
  const resolved = resolveBinary();
  const dataDir = getDataDir();
  const dbFile = path.join(dataDir, "memo.db");
  const pid = getRunningPid();

  console.log(`Memo Doctor (v${VERSION})`);
  console.log(`  Platform     : ${process.platform}-${process.arch}`);
  console.log(`  Expected Bin : ${getAssetName()}`);
  console.log(
    `  Binary Path  : ${resolved ? `${resolved.path} (${resolved.source})` : "not installed yet"}`
  );
  console.log(`  Process      : ${pid ? `running (PID ${pid})` : "stopped"}`);
  console.log(
    `  Database     : ${dbFile} (${fs.existsSync(dbFile) ? `${(fs.statSync(dbFile).size / 1024).toFixed(1)} KB` : "will be created on first launch"})`
  );

  if (isMac) {
    console.log(
      "  macOS Note   : Grant Accessibility in System Settings -> Privacy & Security for automatic Cmd+V paste."
    );
  } else if (!isWin) {
    let hasXdotool = false;
    let hasWtype = false;
    try {
      execSync("command -v xdotool", { stdio: "ignore" });
      hasXdotool = true;
    } catch {}
    try {
      execSync("command -v wtype", { stdio: "ignore" });
      hasWtype = true;
    } catch {}
    console.log(
      `  Auto-Paste   : xdotool=${hasXdotool ? "yes" : "no"}, wtype=${hasWtype ? "yes" : "no"}`
    );
  }
}

async function ensureBinary(forceDownload = false) {
  if (!forceDownload) {
    const existing = resolveBinary();
    if (existing) return existing;

    if (fs.existsSync(path.join(rootDir, "Cargo.toml"))) {
      console.log("> Building Memo release binary with cargo...");
      try {
        execSync("cargo build --release", { cwd: rootDir, stdio: "inherit" });
        const built = resolveBinary();
        if (built) return built;
      } catch {
        // fall through to GitHub Releases download
      }
    }
  }

  const asset = getAssetName();
  const versionedUrl = `https://github.com/onursercanyilmaz/memo/releases/download/v${VERSION}/${asset}`;
  const latestUrl = `https://github.com/onursercanyilmaz/memo/releases/latest/download/${asset}`;

  console.log(`> Downloading ${asset} (v${VERSION}) from GitHub Releases...`);
  try {
    await downloadFile(versionedUrl, cachedExe);
  } catch {
    await downloadFile(latestUrl, cachedExe);
  }
  console.log(`> Saved native binary to ${cachedExe}`);
  return { path: cachedExe, source: "downloaded release binary" };
}

async function main() {
  const args = process.argv.slice(2);

  if (args.includes("-h") || args.includes("--help")) {
    printHelp();
    return;
  }

  if (args.includes("-v") || args.includes("--version")) {
    console.log(`memo-clipboard v${VERSION} (${process.platform}-${process.arch})`);
    return;
  }

  if (args.includes("--doctor")) {
    runDoctor();
    return;
  }

  if (args.includes("--status")) {
    const pid = getRunningPid();
    const resolved = resolveBinary();
    const dbFile = path.join(getDataDir(), "memo.db");
    console.log(
      pid ? `> Memo is running (PID ${pid})` : "> Memo is not currently running"
    );
    if (resolved) {
      console.log(`> Binary: ${resolved.path} (${resolved.source})`);
    }
    console.log(`> Data directory: ${getDataDir()}`);
    if (fs.existsSync(dbFile)) {
      console.log(
        `> Database size: ${(fs.statSync(dbFile).size / 1024).toFixed(1)} KB`
      );
    }
    return;
  }

  if (args.includes("--stop")) {
    const stopped = stopRunningInstance();
    console.log(
      stopped ? "> Stopped running Memo instance." : "> Memo was not running."
    );
    return;
  }

  const forceReinstall = args.includes("--reinstall");
  const foreground = args.includes("-f") || args.includes("--foreground");
  const restart = args.includes("--restart");

  let binInfo;
  try {
    binInfo = await ensureBinary(forceReinstall);
  } catch (err) {
    console.error(`[memo] Failed to obtain native binary: ${err.message}`);
    console.error(
      "[memo] Download manually from: https://github.com/onursercanyilmaz/memo/releases"
    );
    process.exit(1);
  }

  const existingPid = getRunningPid();
  if (existingPid && !restart && !foreground) {
    console.log(`> Memo v${VERSION} is already running (PID ${existingPid})`);
    console.log(`> Data directory: ${getDataDir()}`);
    console.log(`> Tip: Press Ctrl + Shift + V to toggle Memo, or pass --restart`);
    await checkNpmUpdate();
    return;
  }

  if (existingPid && restart) {
    stopRunningInstance();
    await new Promise((r) => setTimeout(r, 400));
  }

  const passArgs = args.filter(
    (a) =>
      ![
        "-f",
        "--foreground",
        "--restart",
        "--reinstall",
      ].includes(a)
  );

  if (foreground) {
    console.log(`> Starting Memo v${VERSION} in foreground (${binInfo.source})...`);
    const child = spawn(binInfo.path, passArgs, { stdio: "inherit" });
    child.on("exit", (code) => process.exit(code ?? 0));
    return;
  }

  const child = spawn(binInfo.path, passArgs, {
    detached: true,
    stdio: "ignore",
  });
  child.unref();

  console.log(`> Memo v${VERSION} started (PID ${child.pid})`);
  console.log(`> Binary: ${binInfo.path} (${binInfo.source})`);
  console.log(`> Data directory: ${getDataDir()}`);
  console.log(`> Toggle shortcut: Ctrl + Shift + V (customizable in Settings)`);

  await checkNpmUpdate();
}

main();
