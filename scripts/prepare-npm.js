#!/usr/bin/env node
"use strict";

const { execSync } = require("child_process");
const fs = require("fs");
const https = require("https");
const path = require("path");

const rootDir = path.resolve(__dirname, "..");
const pkg = JSON.parse(
  fs.readFileSync(path.join(rootDir, "package.json"), "utf8")
);
const VERSION = pkg.version || "0.2.2";
const prebuildsDir = path.join(rootDir, "prebuilds");
const ALL_ASSETS = [
  "memo-windows-x64.exe",
  "memo-macos-arm64",
  "memo-macos-x64",
  "memo-linux-x64",
];

function downloadAsset(url, dest, redirects = 5) {
  return new Promise((resolve, reject) => {
    https
      .get(url, { headers: { "User-Agent": "memo-npm-packager" }, timeout: 15000 }, (res) => {
        if (
          res.statusCode >= 300 &&
          res.statusCode < 400 &&
          res.headers.location &&
          redirects > 0
        ) {
          res.resume();
          return resolve(downloadAsset(res.headers.location, dest, redirects - 1));
        }
        if (res.statusCode !== 200) {
          res.resume();
          return reject(new Error(`HTTP ${res.statusCode}`));
        }
        const tmp = `${dest}.tmp`;
        const out = fs.createWriteStream(tmp);
        res.pipe(out);
        out.on("finish", () => {
          out.close(() => {
            if (!dest.endsWith(".exe")) {
              fs.chmodSync(tmp, 0o755);
            }
            fs.renameSync(tmp, dest);
            resolve();
          });
        });
        out.on("error", (e) => {
          fs.unlink(tmp, () => reject(e));
        });
      })
      .on("error", reject);
  });
}

function cargoEnv() {
  const cargoBin = path.join(
    process.env.HOME || process.env.USERPROFILE || "",
    ".cargo",
    "bin"
  );
  return {
    ...process.env,
    PATH: `${cargoBin}${path.delimiter}${process.env.PATH || ""}`,
  };
}

async function main() {
  fs.mkdirSync(prebuildsDir, { recursive: true });

  // If CI already staged all prebuilds from dist/, just ensure permissions & report
  const alreadyPresent = ALL_ASSETS.every((a) =>
    fs.existsSync(path.join(prebuildsDir, a))
  );

  if (!alreadyPresent && fs.existsSync(path.join(rootDir, "Cargo.toml"))) {
    const env = cargoEnv();
    console.log("[prepare-npm] Building local release binary...");
    execSync("cargo build --release", { cwd: rootDir, stdio: "inherit", env });

    if (process.platform === "darwin") {
      const hostAsset =
        process.arch === "arm64" ? "memo-macos-arm64" : "memo-macos-x64";
      fs.copyFileSync(
        path.join(rootDir, "target", "release", "memo"),
        path.join(prebuildsDir, hostAsset)
      );
      fs.chmodSync(path.join(prebuildsDir, hostAsset), 0o755);

      // Also cross-compile the other macOS architecture if rustup target is available
      const otherTarget =
        process.arch === "arm64"
          ? "x86_64-apple-darwin"
          : "aarch64-apple-darwin";
      const otherAsset =
        process.arch === "arm64" ? "memo-macos-x64" : "memo-macos-arm64";
      try {
        console.log(`[prepare-npm] Building ${otherTarget} (${otherAsset})...`);
        execSync(`rustup target add ${otherTarget}`, {
          cwd: rootDir,
          stdio: "inherit",
          env,
        });
        execSync(`cargo build --release --target ${otherTarget}`, {
          cwd: rootDir,
          stdio: "inherit",
          env,
        });
        fs.copyFileSync(
          path.join(rootDir, "target", otherTarget, "release", "memo"),
          path.join(prebuildsDir, otherAsset)
        );
        fs.chmodSync(path.join(prebuildsDir, otherAsset), 0o755);
      } catch (err) {
        console.warn(`[prepare-npm] Cross-build skipped for ${otherAsset}: ${err.message}`);
      }
    } else if (process.platform === "win32") {
      fs.copyFileSync(
        path.join(rootDir, "target", "release", "memo.exe"),
        path.join(prebuildsDir, "memo-windows-x64.exe")
      );
    } else {
      const dest = path.join(prebuildsDir, "memo-linux-x64");
      fs.copyFileSync(path.join(rootDir, "target", "release", "memo"), dest);
      fs.chmodSync(dest, 0o755);
    }

    // Backfill remaining OS binaries from GitHub Releases (versioned tag first, then latest)
    for (const asset of ALL_ASSETS) {
      const dest = path.join(prebuildsDir, asset);
      if (!fs.existsSync(dest)) {
        const versionedUrl = `https://github.com/onursercanyilmaz/memo/releases/download/v${VERSION}/${asset}`;
        const latestUrl = `https://github.com/onursercanyilmaz/memo/releases/latest/download/${asset}`;
        try {
          console.log(`[prepare-npm] Fetching ${asset} from GitHub Releases...`);
          try {
            await downloadAsset(versionedUrl, dest);
          } catch {
            await downloadAsset(latestUrl, dest);
          }
        } catch (err) {
          console.warn(`[prepare-npm] Could not fetch ${asset}: ${err.message}`);
        }
      }
    }
  }

  console.log("[prepare-npm] Staged prebuilds for npm package:");
  for (const asset of ALL_ASSETS) {
    const p = path.join(prebuildsDir, asset);
    if (fs.existsSync(p)) {
      if (!asset.endsWith(".exe")) fs.chmodSync(p, 0o755);
      const mb = (fs.statSync(p).size / (1024 * 1024)).toFixed(2);
      console.log(`  ✓ ${asset} (${mb} MB)`);
    } else {
      console.log(`  - ${asset} (not present, CLI will download on demand)`);
    }
  }
}

main();
