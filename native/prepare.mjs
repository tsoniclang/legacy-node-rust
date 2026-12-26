import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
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
mkdirSync(output, { recursive: true });
execFileSync("tar", ["-xzf", archive, "-C", output, "--strip-components=1", name + "/lib", name + "/COPYING"]);
