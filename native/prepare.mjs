import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, renameSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const version = "1.72.0";
const expected = "443b05d6cae9ffe934257d350c6fb93a68d0a082503f09030a08f4b32d798dcd";
const name = "nghttp2-" + version;
const cache = join(root, ".temp/native");
const archive = join(cache, name + ".tar.gz");
const url = "https://github.com/nghttp2/nghttp2/releases/download/v" + version + "/" + name + ".tar.gz";
mkdirSync(cache, { recursive: true });
if (!existsSync(archive)) {
    execFileSync("curl", ["--fail", "--location", "--proto", "=https", "-o", archive, url]);
}
if (createHash("sha256").update(readFileSync(archive)).digest("hex") !== expected) {
    throw new Error("Source checksum differs for " + url);
}
const output = join(root, "native/nghttp2");
const staging = mkdtempSync(join(cache, "prepare-"));
const prepared = join(staging, "source");
const previous = join(staging, "previous");
mkdirSync(prepared);
execFileSync("tar", ["-xzf", archive, "-C", prepared, "--strip-components=1", name + "/lib", name + "/COPYING"]);
for (const file of ["lib/includes/nghttp2/nghttp2.h", "COPYING"]) {
    const info = lstatSync(join(prepared, file));
    if (!info.isFile() || !info.size) throw new Error("Incomplete nghttp2 source: " + file);
}
if (existsSync(output)) renameSync(output, previous);
try {
    renameSync(prepared, output);
} catch (error) {
    if (existsSync(previous)) renameSync(previous, output);
    throw error;
}
